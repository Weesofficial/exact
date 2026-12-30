use super::super::{tests::LIMIT, *};
use super::{Mail, Mailbox};
use exact_module_schema::local;
use std::fs;

const MODULE: &str = "type Reading = { name: string, count: number }\n\
    module:\n  async read(name: string) -> Reading\n";
const APP: &str = r#"component App:
  mutation shown as shape string
  action go:
    send shown = label("meter")
  view:
    column:
      button "Read" press=go testId="go"
      text match shown { case some(t) => t, case none => "nothing" } testId="shown"
"#;
/// Only app.ts names the module.
const IMPORT: &str = r#"import { read } from "local/meter";
export async function label(word: string): Promise<string> { return (await read({ name: word })).name; }
"#;
/// What the build makes of such an app.ts, with a call that no declaration allows.
const BUNDLE: &str = r#"
const pending = new Map();
function invoke(op, name) {
    return new Promise((resolve, reject) => {
        pending.set(__exact_turn_host(op, JSON.stringify({ name })), [resolve, reject]);
    });
}
export async function label(word) {
    if (word === "plain") return "no module";
    if (word === "both") {
        await Promise.all([invoke("local/meter#read", "first"), invoke("local/meter#read", "second")]);
    }
    if (word === "erase") await invoke("local/meter#erase", word);
    try {
        const first = await invoke("local/meter#read", word);
        if (word === "twice") await invoke("local/meter#read", "again");
        return typeof first === "string" ? first : first.name + " " + (first.count + 1);
    } catch (e) { return "caught " + e.message; }
}
export function __exactLocalPump() {
    const text = __exact_turn_host("poll", "");
    if (!text) return false;
    const [, id, kind, body] = /^(\d+):(.)(.*)$/.exec(text);
    const [resolve, reject] = pending.get(id);
    kind === "+" ? resolve(JSON.parse(body)) : reject(new Error(body));
    return true;
}
"#;

/// Says what it runs. "held" waits for the test.
struct Meter(mpsc::Sender<String>, mpsc::Receiver<()>);

impl Service for Meter {
    fn invoke(&mut self, ctx: &Context, _: &str, args: &Fields) -> Result<Json, String> {
        let name = args["name"].as_str().unwrap();
        self.0.send(name.into()).unwrap();
        match name {
            "held" => {
                self.1.recv_timeout(LIMIT).unwrap();
                self.0.send(format!("ended {}", ctx.cancelled())).unwrap();
            }
            "broken" => return Err("no reading".into()),
            "wrong" => return Ok(true.into()),
            _ => {}
        }
        Ok(serde_json::json!({ "name": name, "count": 2 }))
    }
}

struct Driver {
    plan: Plan,
    services: Services,
    entered: mpsc::Receiver<String>,
    release: mpsc::Sender<()>,
    mail: Arc<Mailbox>,
    ready: mpsc::Receiver<()>,
}

impl Driver {
    fn new() -> Self {
        Self::with(MODULE, |_| {})
    }

    fn with(module: &str, change: impl FnOnce(&mut ModuleSchema)) -> Self {
        Self::open([module, IMPORT, BUNDLE], change, |entered, held| {
            Box::new(Meter(entered, held))
        })
    }

    fn open(
        [module, import, bundle]: [&str; 3],
        change: impl FnOnce(&mut ModuleSchema),
        service: fn(mpsc::Sender<String>, mpsc::Receiver<()>) -> Box<dyn Service>,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
        for (file, text) in [
            ("modules/meter/linux/lib.rs", "// boundary double"),
            ("modules/meter/module.contract", module),
            (
                "app.json",
                r#"{"app":{"id":"test.meter","name":"Meter"},"packages":["local/meter"]}"#,
            ),
            ("app.contract", APP),
            ("app.ts", import),
        ] {
            fs::write(root.join(file), text).unwrap();
        }
        let plan = contract::compile_path(&root.join("app.contract")).unwrap();
        let mut schema = local::load(root, "local/meter", Target::Linux).unwrap();
        change(&mut schema);
        let (entered, events) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let package = Package {
            schema,
            open: Box::new(move || service(entered, held)),
        };
        let grants = SessionGrants::default();
        let mut services =
            Services::start(&plan, vec![package], grants, None, Target::Linux).unwrap();
        let module = exact_js_ibex_compile::compile_module("app.ts", bundle).unwrap();
        services.run_script(&plan, module.bytes).unwrap();
        let mail = Arc::new(Mailbox::default());
        let (notify, ready) = mpsc::channel();
        mail.wake_with(Box::new(move || {
            let _ = notify.send(());
        }));
        Self {
            plan,
            services,
            entered: events,
            release,
            mail,
            ready,
        }
    }

    fn call(&mut self, key: u64, word: &str, activated: bool) {
        let mut answer = Answer::to(key, self.mail.clone());
        answer.activated = activated;
        self.services.call("label", &[Value::str(word)], answer);
    }

    fn reply(&self) -> (u64, Result<String, String>) {
        self.ready.recv_timeout(LIMIT).unwrap();
        let [Mail::Called(key, reply)]: [Mail; 1] =
            self.mail.take(true).try_into().ok().expect("one reply")
        else {
            panic!("expected a reply of app.ts")
        };
        let text = |bytes: Vec<u8>| {
            let value = Value::from_bytes(&bytes).unwrap();
            value.as_str().expect("a string").to_owned()
        };
        (key, reply.map(text).map_err(|e| e.message))
    }

    fn asked(&mut self, word: &str) -> Result<String, String> {
        self.call(1, word, false);
        self.reply().1
    }
}

#[test]
fn seeded_app_ts_gets_a_typed_result_an_error_and_no_undeclared_operation() {
    let mut d = Driver::new();
    assert_eq!(d.asked("echo").unwrap(), "echo 3");
    assert_eq!(d.asked("broken").unwrap(), "caught no reading");
    let wrong = d.asked("wrong").unwrap();
    assert!(wrong.contains("module reply refused"), "{wrong}");
    let undeclared = d.asked("erase").unwrap_err();
    assert!(undeclared.contains("undeclared operation"), "{undeclared}");
    let entered: Vec<_> = d.entered.try_iter().collect();
    assert_eq!(entered, ["echo", "broken", "wrong"]);
}

#[test]
fn seeded_the_screen_shows_what_app_ts_read_from_a_module() {
    let d = Driver::new();
    let mut host = crate::Host::boot(d.plan, "/", d.services, (), (480, 360)).unwrap();
    let (wake, ready) = mpsc::channel();
    host.wake_with(Box::new(move || {
        let _ = wake.send(());
    }));
    host.frame().unwrap();
    host.press(host.find("go").unwrap()).unwrap();
    ready.recv_timeout(LIMIT).unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("shown").as_deref(), Some("meter 3"));
}

#[test]
fn seeded_a_waiting_call_holds_no_other_and_ends_with_its_cancellation() {
    let mut d = Driver::new();
    d.call(1, "held", false);
    assert_eq!(d.entered.recv_timeout(LIMIT).unwrap(), "held");
    d.call(2, "plain", false);
    assert_eq!(d.reply(), (2, Ok("no module".into())));
    d.services.cancel(1);
    // Answered after the cancellation, so the package hears of it before it goes on.
    d.call(3, "plain", false);
    assert_eq!(d.reply(), (3, Ok("no module".into())));
    d.release.send(()).unwrap();
    assert_eq!(d.entered.recv_timeout(LIMIT).unwrap(), "ended true");
    assert_eq!(d.asked("echo").unwrap(), "echo 3");
    let shared = d.services.gate.shared.clone();
    assert_eq!(shared.lock().unwrap().door.pending_call_count(), 0);

    d.call(4, "held", false);
    assert_eq!(d.entered.recv_timeout(LIMIT).unwrap(), "echo");
    assert_eq!(d.entered.recv_timeout(LIMIT).unwrap(), "held");
    drop(d.services);
    d.release.send(()).unwrap();
    assert_eq!(d.entered.recv_timeout(LIMIT).unwrap(), "ended true");
    assert!(d.mail.take(true).is_empty());
}

#[test]
fn a_cancelled_call_that_still_runs_asks_nothing_more() {
    let mut d = Driver::new();
    let gate = d.services.gate.clone();
    // The thread of app.ts stops between its two requests.
    let workers = gate.workers.lock().unwrap();
    d.call(1, "both", true);
    let pending = || gate.shared.lock().unwrap().door.pending_call_count();
    let start = std::time::Instant::now();
    while pending() == 0 {
        assert!(start.elapsed() < LIMIT, "app.ts asked nothing");
        thread::yield_now();
    }
    d.services.cancel(1);
    assert_eq!(pending(), 0, "the first request outlived its call");
    drop(workers);
    d.call(2, "echo", false);
    assert_eq!(d.reply(), (2, Ok("echo 3".into())));
    let entered: Vec<_> = d.entered.try_iter().collect();
    assert_eq!(entered, ["echo"]);
}

#[test]
fn seeded_app_ts_passes_the_checks_that_contract_does() {
    let module = "module:\n  async read(name: string) -> string\n";
    let presents = |schema: &mut ModuleSchema| {
        let op = &mut schema.operations[0];
        op.affinity = ExecutionAffinity::Main;
        op.requires_foreground = true;
        op.requires_user_activation = true;
    };
    let mut denied = Driver::with(&module.replace("string\n", "bool\n"), |schema| {
        presents(schema);
        let name = "clipboard.write".into();
        let grant = exact_module_schema::GrantSpec::Capability { name };
        schema.slices[0].grants.push(grant);
    });
    let refused = denied.asked("a").unwrap();
    assert!(refused.contains("GrantDenied"), "{refused}");

    let mut d = Driver::with(module, presents);
    let (tx, rx) = mpsc::channel();
    let connect = move |notice| tx.send(notice).is_ok();
    d.services.connect(Box::new(connect));
    let refused = d.asked("a").unwrap();
    assert!(refused.contains("UserActivationRequired"), "{refused}");
    d.call(1, "a", true);
    assert!(d.reply().1.unwrap().contains("ForegroundRequired"));
    d.services.foreground.set(true);
    // The press is spent once the function has waited.
    d.call(1, "twice", true);
    let Notice::Open(editor) = rx.recv_timeout(LIMIT).unwrap() else {
        panic!("expected an editor")
    };
    assert_eq!(editor.arguments["name"], "twice");
    editor.finish(Ok("edited".into()));
    assert!(d.reply().1.unwrap().contains("UserActivationRequired"));
    assert!(rx.try_recv().is_err());

    // The window dismisses its editor when nothing can send it a notice any more.
    d.call(1, "a", true);
    let Notice::Open(editor) = rx.recv_timeout(LIMIT).unwrap() else {
        panic!("expected an editor")
    };
    drop(d.services);
    let ended = rx.recv_timeout(LIMIT).err();
    assert_eq!(ended, Some(mpsc::RecvTimeoutError::Disconnected));
    assert!(!editor.live());
}

#[cfg(feature = "clipboard-image")]
#[test]
fn a_png_reaches_the_window_as_bytes_with_its_grant_in_the_foreground() {
    use super::super::tests::{clipboard_app, picture_module};
    let (plan, schema, grants) = clipboard_app("picture");
    assert_eq!(grants.capabilities, ["clipboard.write".to_owned()].into());
    let open = |grants| {
        let package = Package::clipboard_reader(&schema).unwrap();
        let mut calls = Services::start(&plan, vec![package], grants, None, Target::Linux).unwrap();
        calls.run_script(&plan, picture_module()).unwrap();
        let (tell, notices) = mpsc::channel();
        calls.connect(Box::new(move |notice| tell.send(notice).is_ok()));
        let mail = Arc::new(Mailbox::default());
        let (notify, ready) = mpsc::channel();
        mail.wake_with(Box::new(move || {
            let _ = notify.send(());
        }));
        (calls, notices, mail, ready)
    };
    let reply = |mail: &Mailbox, ready: &mpsc::Receiver<()>| {
        ready.recv_timeout(LIMIT).unwrap();
        let Some(Mail::Called(1, Ok(bytes))) = mail.take(true).pop() else {
            panic!("expected a reply of app.ts")
        };
        let value = Value::from_bytes(&bytes).unwrap();
        value.as_str().unwrap().to_owned()
    };
    let (mut calls, notices, mail, ready) = open(grants);
    let source = plan.str(plan.sources[0].name).to_owned();
    let press = |calls: &mut Services, mail: &Arc<Mailbox>| {
        let answer = Answer::to(1, mail.clone());
        calls.call("copyPicture", &[Value::str("picture")], answer);
    };
    assert_eq!(source, "copyPicture");
    press(&mut calls, &mail);
    assert!(reply(&mail, &ready).contains("ForegroundRequired"));
    calls.foreground.set(true);
    press(&mut calls, &mail);
    let Notice::Read(request) = notices.recv_timeout(LIMIT).unwrap() else {
        panic!("expected a copy")
    };
    assert_eq!(request.operation, "writePng");
    assert!(request.bytes["png"].starts_with(b"\x89PNG"));
    assert!(request.arguments.is_empty());
    request.finish(Ok(Json::Null));
    assert_eq!(reply(&mail, &ready), "Copied");

    let gate = &calls.gate;
    let export = gate.exports.values().find(|e| e.operation == "writePng");
    let large = vec![0; exact_pkg_clipboard::MAX_CLIPBOARD_BYTES + 1];
    let args = [Value::record(vec![Value::str("@0")])];
    let answer = Answer::to(1, mail.clone());
    assert!(gate.admit(export, &args, vec![large], answer).is_none());
    let Some(Mail::Called(1, Err(refused))) = mail.take(true).pop() else {
        panic!("expected a refusal")
    };
    assert_eq!(refused.failure_code(), "PAYLOAD_TOO_LARGE");
    assert!(notices.try_recv().is_err());

    let (mut calls, _notices, mail, ready) = open(SessionGrants::default());
    calls.foreground.set(true);
    press(&mut calls, &mail);
    let refused = reply(&mail, &ready);
    assert!(refused.contains("clipboard.write"), "{refused}");
}

/// Sends a number, and four more once the test lets it. It says which ones went out and when the
/// reader left.
struct Counter(mpsc::Sender<String>, Option<mpsc::Receiver<()>>);

impl Service for Counter {
    fn invoke(&mut self, ctx: &Context, _: &str, _: &Fields) -> Result<Json, String> {
        let sender: Sender<Json> = ctx.sender()?;
        let (sent, closed) = (self.0.clone(), self.0.clone());
        let held = self.1.take().unwrap();
        sender.on_close(move || closed.send("closed".into()).unwrap());
        thread::spawn(move || {
            for number in 1..=5 {
                if number == 2 {
                    let _ = held.recv_timeout(LIMIT);
                }
                match sender.send(number.into()) {
                    Ok(()) => sent.send(number.to_string()).unwrap(),
                    Err(_) => return,
                }
            }
        });
        Ok(Json::Null)
    }
}

#[test]
fn a_stream_waits_for_app_ts_and_closes_with_the_call_that_reads_it() {
    const MODULE: &str = "module:\n  stream counts: number lossless(1)\n";
    const IMPORT: &str = r#"import { counts } from "local/meter";
export async function label(word: string): Promise<string> {
  for await (const count of counts()) return `${word} ${count}`;
  return word;
}
"#;
    // "leave" answers with the stream still open.
    const BUNDLE: &str = r#"
let resolve;
function ask(op, text) {
    return new Promise((done) => { resolve = done; ask.id = __exact_turn_host(op, text); });
}
export async function label(word) {
    const seen = [...await ask("@stream local/meter#counts", "{}")];
    const stream = ask.id;
    if (word === "leave") return "saw " + seen;
    while (true) {
        const reply = await ask("@next", stream);
        if (!reply.length) return "saw " + seen;
        seen.push(...reply);
    }
}
export function __exactLocalPump() {
    const text = __exact_turn_host("poll", "");
    if (!text) return false;
    resolve(JSON.parse(text.slice(text.indexOf(":") + 2)));
    return true;
}
"#;
    let open = || {
        Driver::open(
            [MODULE, IMPORT, BUNDLE],
            |_| {},
            |events, held| Box::new(Counter(events, Some(held))),
        )
    };
    let next = |d: &Driver| d.entered.recv_timeout(LIMIT).unwrap();

    let mut d = open();
    d.release.send(()).unwrap();
    assert_eq!(d.asked("all").unwrap(), "saw 1,2,3,4,5");
    assert_eq!([1; 5].map(|_| next(&d)).concat(), "12345");

    let mut d = open();
    assert_eq!(d.asked("leave").unwrap(), "saw 1");
    assert_eq!([next(&d), next(&d)], ["1", "closed"]);

    // The function waits for a second number when the page no longer wants its answer.
    let mut d = open();
    d.call(1, "all", false);
    assert_eq!(next(&d), "1");
    d.services.cancel(1);
    assert_eq!(next(&d), "closed");
}
