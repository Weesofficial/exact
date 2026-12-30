//! The WebSockets of a worker's actor. The test is the host and the server.
use super::*;
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(10);

/// The actor echoes each message, and `count` returns how many events it heard.
const APP: &str = r#"
let events = 0, retained;
const ask = (name, ...args) => __exact_turn_host("@actor." + name, ...args);
const run = (id, data, kind) => {
  events++;
  if (kind !== "close") ask("send", id, kind + " " + data);
};
export function count(input) {
  if (input === "fill") retained = new ArrayBuffer(62 * 1024 * 1024);
  if (input === "open") ask("open", "wss://a.example.test/NAME", "v2,v1", run);
  if (input === "close") ask("close", 1, 3001, "bye");
  return events;
}
export function __exactLocalPump() { return false; }
export function plain() { return 1; }
"#;

type Event = unsafe extern "C" fn(*const c_void, u8, u16, *const u8, usize);

struct Connection {
    head: String,
    out: *const c_void,
    event: Event,
    commands: mpsc::Receiver<String>,
}
// Its context takes events from any thread.
unsafe impl Send for Connection {}

impl Connection {
    fn hear(&self, kind: u8, code: u16, text: &str) {
        unsafe { (self.event)(self.out, kind, code, text.as_ptr(), text.len()) }
    }

    fn command(&self) -> String {
        self.commands.recv_timeout(LIMIT).unwrap()
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.hear(6, 0, "");
    }
}

static CONNECTIONS: (Mutex<Vec<Connection>>, Condvar) = (Mutex::new(vec![]), Condvar::new());

unsafe extern "C" fn open(
    head: *const u8,
    len: usize,
    out: *const c_void,
    event: Event,
) -> *mut c_void {
    let (log, commands) = mpsc::channel::<String>();
    let head = String::from_utf8(slice::from_raw_parts(head, len).into()).unwrap();
    CONNECTIONS.0.lock().unwrap().push(Connection {
        head,
        out,
        event,
        commands,
    });
    CONNECTIONS.1.notify_all();
    Box::into_raw(Box::new(log)).cast()
}

unsafe extern "C" fn control(log: *mut c_void, kind: u8, code: u16, data: *const u8, len: usize) {
    let log = log.cast::<mpsc::Sender<String>>();
    let text = String::from_utf8_lossy(slice::from_raw_parts(data, len));
    let _ = (*log).send(match kind {
        0 => format!("send {text}"),
        1 => format!("send {len} bytes"),
        2 => "read".into(),
        3 => format!("close {code} {text}"),
        _ => "free".into(),
    });
    if kind == 4 {
        drop(Box::from_raw(log));
    }
}

struct Window {
    worker: Worker,
    batch: Batch,
    name: &'static str,
    woken: mpsc::Receiver<bool>,
}

impl Window {
    fn new(name: &'static str, linked: bool) -> Self {
        let grants = ["net.websocket wss://a.example.test".to_owned()];
        let code = compile_module("app.ts", &APP.replace("NAME", name)).unwrap();
        let (wake, woken) = signal();
        let mut worker = Worker::start(
            BootBytes::from(plan().as_slice()),
            code.with_fetch_grants(&grants).bytes,
            String::new(),
            wake,
            actor::Sources("count"),
        )
        .unwrap();
        if linked {
            unsafe {
                exact_actor_socket_install((&mut worker as *mut Worker).cast(), open, control)
            }
        }
        let batch = host(1, SOURCE).batch;
        Self {
            worker,
            batch,
            name,
            woken,
        }
    }

    fn count(&self, input: &str) -> f64 {
        let call = self.batch.iter().find(|call| call.source == "count");
        let mut call = call.unwrap().clone();
        call.args = Value::list(vec![Value::str(input)]).to_bytes();
        let calls = Request::Calls(vec![call], self.worker.scope.capture());
        self.worker.requests.send(calls).unwrap();
        let answers = self.worker.replies.recv_timeout(LIMIT).unwrap();
        let Reply::Called(Ok(bytes)) = &answers[0].1 else {
            panic!("{answers:?}")
        };
        Value::from_bytes(bytes).unwrap().as_number().unwrap()
    }

    fn connect(&self) -> Connection {
        self.count("open");
        opened(self.name)
    }
}

/// The connection that the app opened to the path `name`.
fn opened(name: &str) -> Connection {
    let head = format!("wss://a.example.test/{name}\nv2\nv1");
    let connections = CONNECTIONS.0.lock().unwrap();
    let mine = |all: &Vec<Connection>| all.iter().position(|one| one.head == head);
    let (mut connections, _) = CONNECTIONS
        .1
        .wait_timeout_while(connections, LIMIT, |all| mine(all).is_none())
        .unwrap();
    let at = mine(&connections).expect("the socket never opened");
    connections.remove(at)
}

#[test]
fn a_worker_gives_each_socket_event_a_turn() {
    let window = Window::new("talk", true);
    let server = window.connect();
    server.hear(0, 0, "v1");
    server.hear(1, 0, "one");
    server.hear(2, 0, "ab");
    server.hear(3, 0, "echoed");
    let commands = [(); 5].map(|()| server.command());
    let expected = [
        "send open v1",
        "send message one",
        "read",
        "send message [object ArrayBuffer]",
        "read",
    ];
    assert_eq!(commands, expected);
    assert_eq!(window.count("close"), 3.);
    assert_eq!(server.command(), "close 3001 bye");
    server.hear(4, 3001, "bye");
    assert_eq!(server.command(), "free");
    assert_eq!(window.count("read"), 4.);
    drop(window.worker);
    // Only the three calls had answers. Neither events nor send receipts wake the UI.
    for _ in 0..3 {
        assert!(!window.woken.recv_timeout(LIMIT).unwrap());
    }
    assert_eq!(
        window.woken.recv_timeout(LIMIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
}

#[test]
fn a_message_that_will_not_fit_ends_the_reads() {
    let window = Window::new("full", true);
    let server = window.connect();
    server.hear(0, 0, "v1");
    assert_eq!(server.command(), "send open v1");
    assert_eq!(window.count("fill"), 1.);
    server.hear(2, 0, &"a".repeat(1 << 20));
    assert_eq!(server.command(), "close 1009 ");
    server.hear(1, 0, "late");
    server.hear(4, 1009, "");
    assert_eq!(server.command(), "free");
    assert_eq!(window.count("read"), 3.);
}

#[test]
fn a_reset_closes_the_sockets_and_drops_the_message_that_waits() {
    let mut window = Window::new("reset", true);
    let server = window.connect();
    server.hear(0, 0, "");
    assert_eq!(server.command(), "send open ");
    // Navigation moves first, then the message arrives, and then the worker hears of the reset.
    window.worker.scope.advance(1);
    server.hear(1, 0, "late");
    let reset = Request::Reset(window.worker.scope.clone());
    window.worker.requests.send(reset).unwrap();
    // The old client would have answered before the close.
    assert_eq!(server.command(), "close 1000 ");
    assert_eq!(window.count("read"), 0.);
    server.hear(1, 0, "later");
    server.hear(4, 1000, "");
    let commands = std::iter::from_fn(|| server.commands.recv_timeout(LIMIT).ok());
    let commands: Vec<_> = commands.collect();
    assert!(!commands.iter().any(|c| c.starts_with("send")));
    assert_eq!(commands.last().unwrap(), "free");
    assert_eq!(window.count("read"), 0.);
}

#[test]
fn a_closed_window_closes_its_sockets() {
    let window = Window::new("window", true);
    let server = window.connect();
    drop(window);
    assert_eq!(server.command(), "close 1000 ");
    assert_eq!(server.command(), "free");
    server.hear(1, 0, "late");
}

#[test]
fn a_build_without_the_transport_fails_the_socket() {
    let window = Window::new("unlinked", false);
    window.count("open");
    // The failure is already in the queue. It runs `error` and `close`.
    assert_eq!(window.count("read"), 2.);
}

/// `signIn` keeps the token that `resume` reads. Both connect with it and return 1.
const SIGNED: &str = r#"import { read, write, remove } from "exact:secrets";
let token = null;
const ask = (name, ...args) => __exact_turn_host("@actor." + name, ...args);
const run = (id, data, kind) => { if (kind === "open") ask("send", id, token); };
async function count(input) {
  if (input === "signIn") await write("session.refresh", token = "refresh-token-1");
  if (input === "resume") token = await read("session.refresh");
  if (input === "signOut") { await remove("session.refresh"); token = null; }
  if (input === "leak") throw Error("refused " + token);
  if (token === null) return 0;
  ask("open", "wss://a.example.test/signed", "v2,v1", run);
  return 1;
}
function __exactLocalPump() { return false; }
function plain() { return 1; }
export { count, plain, __exactLocalPump };"#;

#[derive(Default)]
struct Kept(Mutex<BTreeMap<String, String>>);

impl exact_js_ibex::capsec_secrets::SecretStore for Kept {
    fn read(&self, name: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }

    fn write(
        &self,
        name: &str,
        _: Option<Option<&str>>,
        value: Option<&str>,
    ) -> Result<bool, String> {
        let mut kept = self.0.lock().unwrap();
        match value {
            Some(value) => kept.insert(name.into(), value.into()),
            None => kept.remove(name),
        };
        Ok(true)
    }
}

/// A session whose actor keeps its secrets in `store`, and the events of its sockets.
fn signed(store: &Arc<Kept>) -> (Host, mpsc::Receiver<Request>) {
    use exact_js_ibex_compile::{compile_bundle, BundleInput};
    let range = SIGNED.rfind("export {").unwrap()..SIGNED.len();
    let names = ["count", "plain", "__exactLocalPump"].map(|name| (name.into(), name.into()));
    let input = BundleInput::admit(SIGNED, range.clone(), &names).unwrap();
    let code = compile_bundle("app.bundle.mjs", &input.with_secrets(), Some(range))
        .unwrap()
        .with_fetch_grants(&["net.websocket wss://a.example.test".into()])
        .with_secret_grants(&["secret.keep session.refresh".into()])
        .confined_actor();
    let mut host = host(1, SOURCE);
    host.runtime.ibex =
        exact_js_ibex::IbexAppCarrier::from_bytes(&plan(), code.bytes, Default::default())
            .and_then(|app| app.with_secret_store(store.clone()));
    let (requests, events) = mpsc::channel();
    let sources = actor::Sources("count");
    let mut actor = actor::Actor::new(sources, host.scope.clone(), &[], requests).unwrap();
    actor.sockets.transport = Some(super::super::sockets::Transport { open, control });
    host.jobs.actor = actor;
    (host, events)
}

#[test]
fn a_kept_token_connects_the_next_session_until_the_sign_out() {
    let store = Arc::new(Kept::default());
    let asks = |(host, _): &mut (Host, _), input: &str| host.invoke(0, input).remove(0).1;
    let connects = |(host, events): &mut (Host, mpsc::Receiver<Request>)| {
        let server = opened("signed");
        server.hear(0, 0, "v1");
        let Ok(Request::Socket(id, event)) = events.recv_timeout(LIMIT) else {
            panic!("the socket never opened")
        };
        let (answers, _) = host.jobs.actor.socket(id, event, &host.jobs.dispatch);
        assert!(answers.is_empty());
        assert_eq!(server.command(), "send refresh-token-1");
        server
    };
    let mut first = signed(&store);
    assert_eq!(asks(&mut first, "signIn"), value(1.));
    let server = connects(&mut first);
    drop(first);
    assert_eq!(server.command(), "free");

    let mut second = signed(&store);
    assert_eq!(asks(&mut second, "resume"), value(1.));
    let _server = connects(&mut second);
    let Reply::Called(Err(refused)) = asks(&mut second, "leak") else {
        panic!("an error gave the token away")
    };
    let why = refused.message;
    assert!(
        why.contains("`session.refresh`") && !why.contains("refresh-token"),
        "{why}"
    );
    assert_eq!(asks(&mut second, "signOut"), value(0.));

    assert_eq!(asks(&mut signed(&store), "resume"), value(0.));
    assert!(store.0.lock().unwrap().is_empty());
}
