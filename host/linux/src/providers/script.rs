//! Run app.ts beside the packages that it calls, on one thread per window (LLP 1231.000 D29).
//! A call of app.ts can wait for a package while the thread runs other calls.
use super::{arrays::Typed, stream::NO_VALUE, Gate, Line};
use crate::{
    answer::{Mail, Mailbox},
    worker::QUEUE_CAPACITY,
    Answer,
};
use exact_engine_api::{CallFailure, Reply};
use exact_js_ibex::{
    carrier::{
        arrays::{framed, split},
        LocalCall, LocalRequest, CLOSE, NEXT,
    },
    IbexAppCarrier,
};
use exact_module_schema::local::provider_interface;
use exact_plan::{Plan, Value};
use std::{
    collections::BTreeMap,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};

/// The keys of the engine count up from zero. A package's answer to app.ts has one with this bit.
const FROM_SCRIPT: u64 = 1 << 63;

enum Message {
    Call(String, Vec<u8>, Answer),
    /// A package has answered.
    Replied,
    Cancelled(u64),
    Closed,
}

/// The calls that the engine still waits for, each with what it has asked of packages.
type Live = BTreeMap<u64, Vec<u64>>;

pub(super) struct Script {
    send: mpsc::Sender<Message>,
    live: Arc<Mutex<Live>>,
    gate: Arc<Gate>,
}

impl Script {
    pub fn open(plan: Plan, module: Vec<u8>, gate: Arc<Gate>) -> Result<Self, String> {
        let (send, messages) = mpsc::channel();
        let (ready, started) = mpsc::sync_channel(1);
        let live = Arc::<Mutex<Live>>::default();
        let (calls, wake, packages) = (live.clone(), send.clone(), gate.clone());
        thread::Builder::new()
            .name("exact-app".into())
            .spawn(move || {
                let opened = IbexAppCarrier::from_plan(plan, module, Default::default());
                let _ = ready.send(opened.as_ref().map(|_| ()).map_err(Clone::clone));
                let Ok(app) = opened else {
                    return;
                };
                let again = wake.clone();
                let replies = Arc::<Mailbox>::default();
                replies.wake_with(Box::new(move || {
                    let _ = wake.send(Message::Replied);
                }));
                let running = Running {
                    app: app.with_local_arrays().with_local_streams(),
                    gate: packages,
                    replies,
                    live: calls,
                    requests: 0,
                    waiting: BTreeMap::new(),
                    streams: BTreeMap::new(),
                    asked: Vec::new(),
                    again,
                    calls: BTreeMap::new(),
                };
                running.serve(&messages);
            })
            .map_err(|e| e.to_string())?;
        started
            .recv()
            .map_err(|_| "The app.ts worker stopped before startup")??;
        Ok(Self { send, live, gate })
    }

    pub fn call(&self, source: &str, args: &[Value], answer: Answer) {
        let mut live = self.live.lock().unwrap();
        if live.len() < QUEUE_CAPACITY {
            live.insert(answer.key(), Vec::new());
            let args = Value::List(args.to_vec().into()).to_bytes();
            // A thread that has ended drops the answer, which fails the call.
            let _ = self.send.send(Message::Call(source.into(), args, answer));
            return;
        }
        drop(live);
        answer.give(Err("The application worker is busy".into()));
    }

    /// The thread can be running the call, or another one, so the packages hear of it from here.
    pub fn cancel(&self, key: u64) {
        let asked = self.live.lock().unwrap().remove(&key);
        if let Some(asked) = asked {
            asked
                .into_iter()
                .for_each(|package| self.gate.cancel(package));
            let _ = self.send.send(Message::Cancelled(key));
        }
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        self.live.lock().unwrap().clear();
        let _ = self.send.send(Message::Closed);
    }
}

struct Running {
    app: IbexAppCarrier,
    gate: Arc<Gate>,
    replies: Arc<Mailbox>,
    live: Arc<Mutex<Live>>,
    requests: u64,
    calls: BTreeMap<u64, (Answer, LocalCall)>,
    /// What each package call answers.
    waiting: BTreeMap<u64, Waiting>,
    /// The streams that functions read.
    streams: BTreeMap<u64, Subscription>,
    /// The streams whose reader has asked for a value since the last turn.
    asked: Vec<u64>,
    /// Comes back to `asked` after the messages that already wait.
    again: mpsc::Sender<Message>,
}

struct Waiting {
    call: u64,
    request: u64,
    /// The operation, if its arguments and its reply have arrays beside them.
    typed: Option<Typed>,
}

/// A stream that a function reads. It takes one value for each request, so the others wait in
/// the line as `module.contract` says.
struct Subscription {
    call: u64,
    /// The request that opened the stream, which names it for the script.
    opened: u64,
    /// The request that waits for a value.
    request: Option<u64>,
    line: Option<Arc<Line>>,
    ended: Option<Result<(), CallFailure>>,
    typed: Option<Typed>,
}

impl Subscription {
    /// The reply to the request that waits, and whether it is the last.
    fn next(&self) -> Option<(Result<Vec<u8>, CallFailure>, bool)> {
        if let Some(value) = self.line.as_ref().and_then(|line| line.pop()) {
            let value = value.and_then(|value| match &self.typed {
                Some(typed) => typed.sent(&value),
                None => Ok(Value::list(vec![value]).to_bytes()),
            });
            let last = value.is_err();
            return Some((value.map_err(refused), last));
        }
        let end = self.ended.clone()?;
        Some((end.map(|()| Value::list(Vec::new()).to_bytes()), true))
    }
}

impl Running {
    fn serve(mut self, messages: &mpsc::Receiver<Message>) {
        while let Some(message) = crate::idle::after_turn(messages, Duration::from_secs(1), || {
            self.app.release_idle_vm();
        }) {
            match message {
                Message::Call(source, args, answer) => {
                    if !self.live.lock().unwrap().contains_key(&answer.key()) {
                        answer.discard();
                        continue;
                    }
                    let call = self.app.start_local_call(&source, &args);
                    let activated = answer.activated;
                    self.advance(answer, call, activated);
                }
                Message::Replied => self.resume(),
                Message::Cancelled(key) => {
                    if let Some((answer, _)) = self.calls.remove(&key) {
                        answer.discard();
                    }
                    self.waiting.retain(|_, waiting| waiting.call != key);
                    self.streams.retain(|_, stream| stream.call != key);
                }
                Message::Closed => {
                    let calls = self.calls.into_values();
                    return calls.for_each(|(answer, _)| answer.discard());
                }
            }
        }
    }

    fn resume(&mut self) {
        for mail in self.replies.take(true) {
            let (package, result) = match mail {
                Mail::Called(package, result) => (package, result),
                Mail::Sent(package, line) => {
                    if let Some(stream) = self.streams.get_mut(&package) {
                        stream.line = Some(line);
                        self.deliver(package);
                    }
                    continue;
                }
                _ => continue,
            };
            if let Some(stream) = self.streams.get_mut(&package) {
                stream.ended = Some(match result {
                    // The last value was in the line too.
                    Ok(_) => Ok(()),
                    Err(e) if e.message == NO_VALUE => Ok(()),
                    Err(e) => Err(e),
                });
                self.deliver(package);
                continue;
            }
            let Some(waiting) = self.waiting.remove(&package) else {
                continue;
            };
            let result = match waiting.typed {
                Some(typed) => result.and_then(|value| typed.reply(&value).map_err(refused)),
                None => result,
            };
            self.complete(waiting.call, waiting.request, result);
        }
        for package in std::mem::take(&mut self.asked) {
            self.deliver(package);
        }
    }

    /// Give a function the reply to one of its requests.
    fn complete(&mut self, call: u64, request: u64, result: Result<Vec<u8>, CallFailure>) {
        // The function can have answered without waiting for it.
        let Some((answer, mut call)) = self.calls.remove(&call) else {
            return;
        };
        match call.complete_reply(request, result) {
            Ok(()) => self.advance(answer, call, false),
            Err(e) => self.finish(answer, Reply::Called(Err(refused(e)))),
        }
    }

    /// Give the reader of a stream what it has asked for, if that is there.
    fn deliver(&mut self, package: u64) {
        let Some(stream) = self.streams.get_mut(&package) else {
            return;
        };
        let Some((reply, last)) = stream.request.and_then(|_| stream.next()) else {
            return;
        };
        let (call, request) = (stream.call, stream.request.take());
        if last {
            self.close(package);
        }
        self.complete(call, request.expect("a request waits"), reply);
    }

    fn close(&mut self, package: u64) {
        if self.streams.remove(&package).is_some() {
            self.gate.cancel(package);
        }
    }

    /// The reader of a stream of `call` asks for a value, or closes the stream.
    fn read(&mut self, call: u64, request: &LocalRequest) {
        let opened = split(&request.args).ok();
        let opened = opened.and_then(|(_, args)| Value::from_bytes(args).ok());
        let mut streams = self.streams.iter_mut();
        let found = streams.find(|(_, stream)| {
            let number = Value::Number(stream.opened as f64);
            stream.call == call && opened.as_ref() == Some(&number)
        });
        let Some((&package, stream)) = found else {
            return;
        };
        if request.operation == CLOSE {
            return self.close(package);
        }
        stream.request = Some(request.id);
        self.asked.push(package);
        let _ = self.again.send(Message::Replied);
    }

    /// Give the function's value, or send what it asks of packages. A press reaches the calls
    /// that the function makes before it first waits.
    fn advance(&mut self, answer: Answer, mut call: LocalCall, activated: bool) {
        if let Some(reply) = call.take_reply() {
            return self.finish(answer, reply);
        }
        let key = answer.key();
        for request in call.take_requests() {
            if matches!(&*request.operation, NEXT | CLOSE) {
                self.read(key, &request);
                continue;
            }
            self.requests += 1;
            let package = FROM_SCRIPT | self.requests;
            let mut reply = Answer::to(package, self.replies.clone());
            reply.activated = activated;
            let interface = provider_interface(&request.package);
            let export = self.gate.exports.values().find(|export| {
                export.package == interface && export.operation == request.operation
            });
            let typed = export
                .filter(|_| framed(&request.args))
                .and_then(|export| export.declared.clone())
                .map(|schema| Typed {
                    schema,
                    operation: request.operation,
                });
            let args = match &typed {
                Some(typed) => typed
                    .arguments(&request.args)
                    .map(|args| (Vec::new(), args)),
                None => split(&request.args).and_then(|(given, args)| {
                    let args = Value::from_bytes(args).map_err(|e| e.to_string())?;
                    Ok((given.into_iter().map(<[u8]>::to_vec).collect(), args))
                }),
            };
            if export.is_some_and(|export| export.stream.is_some()) {
                let stream = Subscription {
                    call: key,
                    opened: request.id,
                    request: Some(request.id),
                    line: None,
                    ended: None,
                    typed,
                };
                self.streams.insert(package, stream);
            } else {
                let waiting = Waiting {
                    call: key,
                    request: request.id,
                    typed,
                };
                self.waiting.insert(package, waiting);
            }
            let (given, args) = match args {
                Ok((given, Value::List(args))) => (given, args),
                Ok(_) => {
                    reply.give(Err("Expected a module argument list".into()));
                    continue;
                }
                Err(e) => {
                    reply.give(Err(e));
                    continue;
                }
            };
            // The lock stays until the package has the request: a cancellation finds it, or comes
            // first and stops it.
            let mut live = self.live.lock().unwrap();
            let Some(asked) = live.get_mut(&key) else {
                reply.discard();
                break;
            };
            asked.push(package);
            let admitted = self.gate.admit(export, &args, given, reply);
            drop(live);
            if let Some((package, job)) = admitted {
                self.gate.dispatch(package, job);
            }
        }
        self.calls.insert(key, (answer, call));
    }

    fn finish(&mut self, answer: Answer, reply: Reply) {
        // A function can answer before it has read a stream to its end.
        let open = self.streams.iter();
        let open = open.filter(|(_, stream)| stream.call == answer.key());
        let open: Vec<_> = open.map(|(&package, _)| package).collect();
        open.into_iter().for_each(|package| self.close(package));
        if self.live.lock().unwrap().remove(&answer.key()).is_none() {
            return answer.discard();
        }
        if let Reply::Called(result) = reply {
            answer.complete(result);
        }
    }
}

fn refused(message: String) -> CallFailure {
    CallFailure::new(exact_engine_api::CallFailureKind::Unavailable, message)
}

#[cfg(test)]
#[path = "script/tests.rs"]
mod tests;
