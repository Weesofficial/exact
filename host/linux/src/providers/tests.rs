use super::*;
use crate::answer::{Mail, Mailbox};
use exact_module_schema::local;
use std::{fs, sync::mpsc, time::Duration};

pub(super) const LIMIT: Duration = Duration::from_secs(5);

#[cfg(any(feature = "notifications", feature = "nearby"))]
const BUS: &str = r#"<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>"#;

#[cfg(any(feature = "notifications", feature = "nearby"))]
pub(crate) fn private_session() -> bool {
    // The test owns the name of a service. Never request it on the developer's bus.
    if std::env::var_os("EXACT_PRIVATE_REMINDER_BUS").is_none() {
        // Without service folders, the bus cannot start a portal installed on this machine.
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("bus.conf");
        fs::write(&config, BUS).unwrap();
        // A provider that asks for the system bus gets this one too.
        let run = "DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS exec \"$@\"";
        let status = std::process::Command::new("dbus-run-session")
            .arg("--config-file")
            .arg(&config)
            .args(["--", "sh", "-c", run, "sh"])
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env("EXACT_PRIVATE_REMINDER_BUS", "1")
            .env("XDG_RUNTIME_DIR", dir.path())
            .env("XDG_DATA_HOME", dir.path())
            .status()
            .unwrap();
        assert!(status.success());
        return false;
    }
    true
}

fn fixture() -> (Plan, ModuleSchema) {
    answering("string", "", "value")
}

/// A module whose operation answers with `result`, which `types` can declare. The page shows
/// `shown` of it.
fn answering(result: &str, types: &str, shown: &str) -> (Plan, ModuleSchema) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let module = root.join("modules/meter");
    fs::create_dir_all(module.join("linux")).unwrap();
    fs::write(module.join("linux/lib.rs"), "// boundary double").unwrap();
    fs::write(
        module.join("module.contract"),
        format!("{types}module:\n  async read(value: string, count: number) -> {result}\n"),
    )
    .unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"test.meter","name":"Meter"},"packages":["local/meter"]}"#,
    )
    .unwrap();
    let path = root.join("app.contract");
    let names = match types {
        "" => "read as sample".into(),
        _ => format!("{result}, read as sample"),
    };
    fs::write(
        &path,
        r#"use NAMES from "local/meter"

component App:
  mutation result as shape RESULT then accept
  state status = "empty"
  action start:
    send result = sample(value="sample", count=2)
  action accept:
    match result:
      some(value):
        status = SHOWN
      none:
        status = "failed"
  view:
    column:
      button "Read" press=start testId="start"
      text status testId="status"
"#
        .replace("NAMES", &names)
        .replace("RESULT", result)
        .replace("SHOWN", shown),
    )
    .unwrap();
    let plan = contract::compile_path(&path).unwrap();
    (
        Plan::decode(&plan.encode()).unwrap(),
        local::load(root, "local/meter", Target::Linux).unwrap(),
    )
}

struct Meter(std::path::PathBuf);
impl Service for Meter {
    fn invoke(&mut self, ctx: &Context, operation: &str, args: &Fields) -> Result<Json, String> {
        assert_eq!(operation, "read");
        assert_eq!(ctx.call.session_id, 1);
        assert!(!ctx.cancelled());
        assert_eq!(ctx.app_data_dir()?, self.0);
        assert_eq!(ctx.data_dir()?, self.0.join("modules/meter"));
        assert!(!ctx.data_dir()?.exists());
        let name = args["value"].as_str().unwrap();
        Ok(format!("{} {name}", args["count"].as_f64().unwrap()).into())
    }
}

#[test]
fn seeded_call_delivers_the_qualified_export_and_its_sorted_record() {
    let (plan, schema) = fixture();
    let data = tempfile::tempdir().unwrap();
    let root = data.path().to_owned();
    let calls = Services::start(
        &plan,
        vec![Package {
            schema,
            open: Box::new(move || Box::new(Meter(root))),
        }],
        SessionGrants::default(),
        Some(data.path()),
        Target::Linux,
    )
    .unwrap();
    let mut host = crate::Host::boot(plan, "/", calls, (), (480, 360)).unwrap();
    let (wake, ready) = mpsc::channel();
    host.wake_with(Box::new(move || {
        let _ = wake.send(());
    }));
    host.frame().unwrap();
    assert_eq!(host.text("status").as_deref(), Some("empty"));
    host.press(host.find("start").unwrap()).unwrap();
    ready.recv_timeout(LIMIT).unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("status").as_deref(), Some("2 sample"));
}

#[test]
fn seeded_a_whole_number_reaches_a_package_as_an_integer() {
    let sent = |n| argument(&Value::Number(n)).unwrap();
    for n in [0, -3, 1_798_329_600_000, (1i64 << 53) - 1] {
        assert_eq!(sent(n as f64), Json::from(n));
    }
    for n in [2.5, 1e300] {
        assert_eq!(sent(n), Json::from(n));
    }
}

#[test]
fn seeded_record_reply_uses_field_name_order_and_refuses_wrong_fields() {
    let types = "type Place = { name: string, height: number? }\n\
        type Reading = { value: string, places: Place[], active: bool }\n";
    let (plan, schema) = answering("Reading", types, "value.value");
    let mut driver = Driver::with_schema(plan, schema);
    driver.send(1, "record");
    assert_eq!(
        driver.reply(1).unwrap(),
        Value::record(vec![
            Value::Bool(true),
            Value::list(vec![
                Value::record(vec![Value::some(Value::Number(3.)), Value::str("hill")]),
                Value::record(vec![Value::Option(None), Value::str("lake")]),
            ]),
            Value::str("west")
        ])
    );
    driver.send(2, "bad record");
    assert!(driver.reply(2).unwrap_err().contains("reply refused"));
    driver.send(3, "extra field");
    assert!(driver.reply(3).is_err());
}

/// Only the interleaving of the two threads can show a gap, so the race runs many times.
#[test]
fn seeded_a_call_that_meets_the_end_of_its_session_is_cancelled() {
    let (plan, schema) = fixture();
    let mail = Arc::<Mailbox>::default();
    for _ in 0..500 {
        let package = Package {
            schema: schema.clone(),
            open: Box::new(|| unreachable!()),
        };
        let grants = SessionGrants::default();
        let services = Services::start(&plan, vec![package], grants, None, Target::Linux).unwrap();
        let gate = services.gate.clone();
        let both = std::sync::Barrier::new(2);
        thread::scope(|threads| {
            let call = threads.spawn(|| {
                let args = [Value::record(vec![Value::Number(1.), Value::str("late")])];
                let export = gate.exports.values().next();
                both.wait();
                let admitted = gate.admit(export, &args, Vec::new(), Answer::to(1, mail.clone()));
                admitted.map(|(_, job)| job.context.cancelled)
            });
            both.wait();
            drop(services);
            if let Some(cancelled) = call.join().unwrap() {
                assert!(cancelled.load(Ordering::Acquire));
            }
        });
    }
}

fn presentation() -> (Plan, ModuleSchema) {
    presented(fixture())
}

fn presented((plan, mut schema): (Plan, ModuleSchema)) -> (Plan, ModuleSchema) {
    let op = &mut schema.operations[0];
    op.affinity = ExecutionAffinity::Main;
    op.requires_foreground = true;
    op.requires_user_activation = true;
    (plan, schema)
}

#[test]
fn seeded_clipboard_write_needs_a_grant_and_a_foreground_press() {
    let build = |grants| {
        let (plan, mut schema) = presented(answering("bool", "", r#"value ? "yes" : "no""#));
        schema.slices[0]
            .grants
            .push(exact_module_schema::GrantSpec::Capability {
                name: "clipboard.write".into(),
            });
        Driver::with_grants(plan, schema, grants)
    };
    let mut denied = build(SessionGrants::default());
    denied.services.foreground.set(true);
    denied.press(1);
    assert!(denied.reply(1).unwrap_err().contains("GrantDenied"));

    let mut grants = SessionGrants::default();
    grants.allow_capability("clipboard.write");
    let mut driver = build(grants);
    let (tx, rx) = mpsc::channel();
    driver
        .services
        .connect(Box::new(move |notice| tx.send(notice).is_ok()));
    driver.press(1);
    assert!(driver.reply(1).unwrap_err().contains("ForegroundRequired"));
    driver.services.foreground.set(true);
    driver.send(2, "automatic");
    assert!(driver
        .reply(2)
        .unwrap_err()
        .contains("UserActivationRequired"));
    driver.press(3);
    let Notice::Open(request) = rx.recv_timeout(LIMIT).unwrap() else {
        panic!()
    };
    assert_eq!(request.package, "local/meter");
    assert_eq!(request.access, LinuxAccess::ClipboardWrite);
    request.finish(Ok(true.into()));
    assert_eq!(driver.reply(3).unwrap(), Value::Bool(true));
}

/// An app of `modules/packages/clipboard/tests`, its provider and the grants of its calls.
#[cfg(feature = "clipboard-read")]
pub(crate) fn clipboard_app(name: &str) -> (Plan, Vec<u8>, SessionGrants) {
    let app = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/clipboard/tests")
        .join(name)
        .join("app.contract");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&app, "linux").unwrap()
    else {
        panic!()
    };
    let (bytes, grants) = clipboard_provider(app.parent().unwrap(), &plan);
    (plan, bytes, grants)
}

/// What the build makes of the `app.ts` of `modules/packages/clipboard/tests/picture`. `writePng`
/// gives its bytes beside the text of the call.
#[cfg(all(feature = "script", feature = "clipboard-image"))]
pub(crate) fn picture_module() -> Vec<u8> {
    let app = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/clipboard/tests/picture/app.ts");
    let app = std::fs::read_to_string(app).unwrap();
    let samples: Vec<_> = app
        .lines()
        .filter(|line| line.starts_with("const "))
        .collect();
    let bundle = samples.join("\n")
        + r#"
const pending = new Map();
function writePng({ png }) {
    return new Promise((resolve, reject) => {
        __exact_turn_host("@open", "");
        const args = JSON.stringify({ png: __exact_turn_host("@give", png) });
        pending.set(__exact_turn_host("{scope}/clipboard#writePng", args), [resolve, reject]);
    });
}
export async function copyPicture(sample) {
    const data = sample === "unreadable" ? unreadable : picture;
    const png = Uint8Array.from(atob(data), (byte) => byte.charCodeAt(0));
    if (sample === "invalid") png[0] = 0;
    try { await writePng({ png }); return "Copied"; }
    catch (error) { return error.code ?? error.message; }
}
export function __exactLocalPump() {
    const text = __exact_turn_host("poll", "");
    if (!text) return false;
    const [, id, kind, body] = /^(\d+):(.)(.*)$/.exec(text);
    const [resolve, reject] = pending.get(id);
    if (kind === "+") resolve(JSON.parse(body));
    else {
        const [, code, message] = kind === "!" ? /^(\S*) (.*)$/.exec(body) : [, undefined, body];
        reject(Object.assign(new Error(message), { code }));
    }
    return true;
}
"#;
    exact_js_ibex_compile::compile_module("app.ts", &bundle.replace("{scope}", "@exact"))
        .unwrap()
        .bytes
}

/// The schema and the grants of the clipboard calls of the app in `root`.
#[cfg(feature = "clipboard-read")]
pub(crate) fn clipboard_provider(root: &Path, plan: &Plan) -> (Vec<u8>, SessionGrants) {
    let (release, schemas) = local::linux_providers(root, plan, b"reader", |id| {
        (id == exact_pkg_clipboard::PACKAGE_ID).then(exact_pkg_clipboard::schema)
    })
    .unwrap();
    let [schema] = &schemas[..] else { panic!() };
    let grants = SessionGrants {
        capabilities: release.linux_capabilities(&[schema]).unwrap(),
        ..Default::default()
    };
    (serde_json::to_vec(schema).unwrap(), grants)
}

#[test]
fn a_refusal_has_the_code_of_the_other_hosts() {
    for (message, code) in [
        ("PermissionDenied: Allow notifications.", "PermissionDenied"),
        ("INVALID_IMAGE", "INVALID_IMAGE"),
        ("Unavailable: Check the session bus.", "error"),
    ] {
        let mail = Arc::new(Mailbox::default());
        Answer::to(1, mail.clone()).give(Err(message.into()));
        let Some(Mail::Called(1, Err(error))) = mail.take(true).pop() else {
            panic!("expected a refusal")
        };
        assert_eq!((error.failure_code(), &*error.message), (code, message));
    }
}

#[cfg(feature = "clipboard-rich")]
#[test]
fn rich_clipboard_writes_need_a_grant_and_the_foreground_and_kinds_neither() {
    let (plan, bytes, grants) = clipboard_app("copy");
    assert_eq!(grants.capabilities, ["clipboard.write".to_owned()].into());
    let start = |grants| {
        let package = Package::clipboard_reader(&bytes).unwrap();
        let mut calls = Services::start(&plan, vec![package], grants, None, Target::Linux).unwrap();
        let (tx, rx) = mpsc::channel();
        calls.connect(Box::new(move |notice| tx.send(notice).is_ok()));
        (calls, rx)
    };
    let link = Value::record(vec![Value::Option(None), Value::str("https://example.org")]);
    let mail = Arc::new(Mailbox::default());
    let refusal = || match mail.take(true).pop() {
        Some(Mail::Called(1, Err(error))) => error.message,
        _ => panic!("expected a refusal"),
    };
    let write = |calls: &mut Services| {
        calls.call("writeUrl", &[link.clone()], Answer::to(1, mail.clone()));
    };
    let (mut denied, _) = start(Default::default());
    denied.foreground.set(true);
    write(&mut denied);
    assert!(refusal().contains("GrantDenied"));

    let (mut calls, rx) = start(grants);
    write(&mut calls);
    assert!(refusal().contains("ForegroundRequired"));
    calls.call("clipboardKinds", &[], Answer::to(2, mail.clone()));
    let Ok(Notice::Read(mut kinds)) = rx.try_recv() else {
        panic!("the kinds were refused: {}", refusal())
    };
    assert_eq!(kinds.operation, "clipboardKinds");
    assert!(kinds.sender().is_some());
    calls.foreground.set(true);
    write(&mut calls);
    let Ok(Notice::Read(request)) = rx.try_recv() else {
        panic!("the write was refused: {}", refusal())
    };
    assert_eq!(request.arguments["url"], "https://example.org");
    assert_eq!(request.arguments["title"], Json::Null);
}

#[cfg(feature = "clipboard-read")]
#[test]
fn a_clipboard_read_needs_a_grant_and_a_foreground_press() {
    let (plan, bytes, grants) = clipboard_app("paste");
    assert_eq!(grants.capabilities, ["clipboard.read".to_owned()].into());
    let start = |grants| {
        let package = Package::clipboard_reader(&bytes).unwrap();
        let mut calls = Services::start(&plan, vec![package], grants, None, Target::Linux).unwrap();
        let (tx, rx) = mpsc::channel();
        calls.connect(Box::new(move |notice| tx.send(notice).is_ok()));
        (calls, rx)
    };
    let refused = |calls: &mut Services, activated| {
        let mail = Arc::new(Mailbox::default());
        let mut answer = Answer::to(1, mail.clone());
        answer.activated = activated;
        calls.call("readText", &[], answer);
        match mail.take(true).pop() {
            Some(Mail::Called(1, Err(error))) => error.message,
            _ => panic!("expected a refusal"),
        }
    };
    let (mut denied, _) = start(Default::default());
    denied.foreground.set(true);
    assert!(refused(&mut denied, true).contains("GrantDenied"));

    let (mut calls, rx) = start(grants);
    assert!(refused(&mut calls, true).contains("ForegroundRequired"));
    calls.foreground.set(true);
    // A timer's call has no press.
    assert!(refused(&mut calls, false).contains("UserActivationRequired"));
    assert!(rx.try_recv().is_err());

    let links = exact_linux_api::providers::links(&plan);
    let mut host =
        crate::Host::<Services, ()>::boot_product(plan, "/", calls, (), (480, 360), links).unwrap();
    host.frame().unwrap();
    for (answer, shown) in [
        (
            serde_json::json!({"text": "npm run build"}),
            "npm run build",
        ),
        (serde_json::json!({ "text": null }), "No text"),
    ] {
        host.press(host.find("paste").unwrap()).unwrap();
        let Notice::Read(request) = rx.recv_timeout(LIMIT).unwrap() else {
            panic!()
        };
        request.finish(Ok(answer));
        host.settle().unwrap();
        host.frame().unwrap();
        assert_eq!(host.text("status").as_deref(), Some(shown));
    }
}

/// An app that reads the clipboard beside a package that presents an editor.
#[cfg(feature = "clipboard-read")]
pub(crate) struct Pasting {
    pub plan: Plan,
    schemas: [ModuleSchema; 2],
    capabilities: std::collections::BTreeSet<String>,
}

#[cfg(feature = "clipboard-read")]
impl Pasting {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
        for (file, text) in [
            ("modules/meter/linux/lib.rs", "// boundary double"),
            (
                "modules/meter/module.contract",
                "module:\n  async read(value: string, count: number) -> string\n",
            ),
            (
                "app.json",
                r#"{"app":{"id":"test.paste","name":"Paste"},"packages":["CLIPBOARD","local/meter"],"grants":["clipboard.read"]}"#,
            ),
            (
                "app.contract",
                r#"use readText, ClipboardText from "CLIPBOARD"
use read from "local/meter"
component App:
  mutation pasted as shape ClipboardText
  mutation edited as shape string
  action paste:
    send pasted = readText()
  action edit:
    send edited = read(value="sample", count=2)
  view:
    column:
      button "Paste" press=paste
      button "Edit" press=edit
"#,
            ),
        ] {
            let text = text.replace("CLIPBOARD", exact_pkg_clipboard::PACKAGE_ID);
            fs::write(root.join(file), text).unwrap();
        }
        let entry = root.join("app.contract");
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, "linux").unwrap()
        else {
            panic!()
        };
        let (release, reader) = local::linux_providers(root, &plan, b"reader", |id| {
            (id == exact_pkg_clipboard::PACKAGE_ID).then(exact_pkg_clipboard::schema)
        })
        .unwrap();
        let [reader] = <[_; 1]>::try_from(reader).unwrap();
        let meter = local::load(root, "local/meter", Target::Linux).unwrap();
        let capabilities = release.linux_capabilities(&[&reader, &meter]).unwrap();
        let (plan, meter) = presented((plan, meter));
        Self {
            plan,
            schemas: [reader, meter],
            capabilities,
        }
    }

    pub fn services(&self) -> Services {
        let packages = self.schemas.iter().map(|schema| {
            let bytes = serde_json::to_vec(schema).unwrap();
            Package::linked(&bytes, || panic!("the window answers")).unwrap()
        });
        let grants = SessionGrants {
            capabilities: self.capabilities.clone(),
            ..Default::default()
        };
        Services::start(&self.plan, packages.collect(), grants, None, Target::Linux).unwrap()
    }

    pub fn press(&self, calls: &mut Services, key: u64, operation: &str, mail: &Arc<Mailbox>) {
        let mut exports = calls.gate.exports.iter();
        let (source, _) = exports.find(|(_, e)| e.operation == operation).unwrap();
        let args = Value::record(vec![Value::Number(2.), Value::str("sample")]);
        let args = if operation == "read" {
            vec![args]
        } else {
            vec![]
        };
        let mut answer = Answer::to(key, mail.clone());
        answer.activated = true;
        calls.call(&source.clone(), &args, answer);
    }
}

#[cfg(feature = "clipboard-read")]
#[test]
fn a_waiting_clipboard_read_refuses_neither_an_editor_nor_another_read() {
    let app = Pasting::new();
    let mut calls = app.services();
    let (tx, rx) = mpsc::channel();
    calls.connect(Box::new(move |notice| tx.send(notice).is_ok()));
    calls.foreground.set(true);
    let mail = Arc::new(Mailbox::default());
    let reply = || {
        let [Mail::Called(key, reply)]: [Mail; 1] =
            mail.take(true).try_into().ok().expect("one reply")
        else {
            panic!()
        };
        (key, reply.map_err(|e| e.message))
    };
    let mut read = |key| {
        app.press(&mut calls, key, "readText", &mail);
        match rx.try_recv() {
            Ok(Notice::Read(request)) => request,
            _ => panic!("read {key} was refused: {:?}", reply()),
        }
    };
    let (first, second) = (read(1), read(2));
    app.press(&mut calls, 3, "read", &mail);
    let Ok(Notice::Open(editor)) = rx.try_recv() else {
        panic!("the editor was refused: {:?}", reply())
    };
    second.finish(Ok(serde_json::json!({"text": "second"})));
    assert!(matches!(reply(), (2, Ok(_))));
    // A read that ends does not take the editor with it.
    calls.cancel(1);
    assert!(!first.live() && editor.live());
    assert!(rx.try_recv().is_err());
    app.press(&mut calls, 4, "read", &mail);
    assert!(reply().1.unwrap_err().contains("editor busy"));
    editor.finish(Ok("edited".into()));
    assert!(matches!(reply(), (3, Ok(_))));
}

#[test]
fn seeded_presentations_require_a_press_and_reserve_until_dismissal() {
    let (plan, schema) = presentation();
    let mut driver = Driver::with_schema(plan, schema);
    let (tx, rx) = mpsc::channel();
    driver
        .services
        .connect(Box::new(move |notice| tx.send(notice).is_ok()));
    driver.send(1, "automatic");
    assert!(driver
        .reply(1)
        .unwrap_err()
        .contains("UserActivationRequired"));
    driver.press(2);
    assert!(driver.reply(2).unwrap_err().contains("ForegroundRequired"));
    driver.services.foreground.set(true);
    driver.press(3);
    driver.services.cancel(3);
    let Notice::Open(old) = rx.recv_timeout(LIMIT).unwrap() else {
        panic!()
    };
    assert!(!old.live());
    assert!(matches!(rx.recv_timeout(LIMIT).unwrap(), Notice::Cancel(3)));
    driver.press(4);
    assert!(driver.reply(4).unwrap_err().contains("busy"));
    old.finish(Ok("late".into()));
    driver.press(5);
    let Notice::Open(live) = rx.recv_timeout(LIMIT).unwrap() else {
        panic!()
    };
    assert!(live.live());
    driver.services.cancel(3);
    assert!(live.live());
    live.finish(Ok("new".into()));
    assert_eq!(driver.reply(5).unwrap(), Value::str("new"));
    driver.press(6);
    let Notice::Open(gone) = rx.recv_timeout(LIMIT).unwrap() else {
        panic!()
    };
    drop(driver.services);
    assert!(!gone.live());
    gone.finish(Ok("unowned".into()));
    assert!(driver.mail.take(true).is_empty());
    assert!(driver.entered.try_recv().is_err());
}

#[cfg(feature = "clipboard")]
#[test]
fn seeded_standard_writes_belong_to_one_active_press() {
    let dir = tempfile::tempdir().unwrap();
    let entry = dir.path().join("app.contract");
    fs::write(
        &entry,
        r#"component App:
  action copy:
    copyText("first")
    copyText("second")
  view:
    button "Copy" press=copy testId="copy"
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let links = exact_linux_api::providers::links(&plan);
    let mut calls =
        Services::start(&plan, vec![], SessionGrants::default(), None, Target::Linux).unwrap();
    let focus = calls.foreground.clone();
    let (tx, rx) = mpsc::channel();
    calls.connect(Box::new(move |notice| tx.send(notice).is_ok()));
    let mut host =
        crate::Host::<Services, ()>::boot_product(plan, "/", calls, (), (480, 360), links).unwrap();
    host.frame().unwrap();
    let button = host.find("copy").unwrap();
    host.press(button).unwrap();
    assert!(rx.try_recv().is_err());
    focus.set(true);
    host.press(button).unwrap();
    for expected in ["first", "second"] {
        let Notice::Write(owner, text) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(text, expected);
        assert!(owner.upgrade().is_some());
        if expected == "second" {
            focus.set(false);
            focus.set(true);
            assert!(owner.upgrade().is_none());
        }
    }
    host.settle().unwrap();
    assert!(rx.try_recv().is_err());
}

#[test]
fn seeded_press_reaches_the_editor_and_its_answer_returns_to_contract() {
    let (plan, schema) = presentation();
    let mut calls = Services::start(
        &plan,
        vec![Package {
            schema,
            open: Box::new(|| panic!("presentations must not start a worker")),
        }],
        SessionGrants::default(),
        None,
        Target::Linux,
    )
    .unwrap();
    let (tx, rx) = mpsc::channel();
    calls.connect(Box::new(move |notice| tx.send(notice).is_ok()));
    calls.foreground.set(true);
    let mut host = crate::Host::boot(plan, "/", calls, (), (480, 360)).unwrap();
    host.frame().unwrap();
    host.press(host.find("start").unwrap()).unwrap();
    let Notice::Open(request) = rx.recv_timeout(LIMIT).unwrap() else {
        panic!()
    };
    assert_eq!(request.operation, "read");
    assert_eq!(request.arguments["value"], "sample");
    request.finish(Ok("accepted".into()));
    host.settle().unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("status").as_deref(), Some("accepted"));
}

struct Held {
    entered: mpsc::Sender<String>,
    release: mpsc::Receiver<()>,
}
impl Service for Held {
    fn invoke(&mut self, ctx: &Context, _: &str, args: &Fields) -> Result<Json, String> {
        let name = args["value"].as_str().unwrap();
        self.entered.send(name.into()).unwrap();
        match name {
            "running" => {
                self.release.recv_timeout(LIMIT).unwrap();
                assert!(ctx.cancelled());
            }
            "panic" => panic!("provider failed"),
            "invalid" => return Ok(Json::Bool(false)),
            "record" => {
                let places = serde_json::json!([{"name": "hill", "height": 3}, {"name": "lake", "height": null}]);
                return Ok(serde_json::json!({"value": "west", "places": places, "active": true}));
            }
            "extra field" => {
                return Ok(
                    serde_json::json!({"value": "west", "places": [], "active": true, "secret": "ignored"}),
                );
            }
            "bad record" => {
                let places = serde_json::json!([{"name": "hill", "height": "high"}]);
                return Ok(serde_json::json!({"value": "west", "places": places, "active": true}));
            }
            _ => {}
        }
        Ok(name.into())
    }
}

struct Driver {
    services: Services,
    source: String,
    entered: mpsc::Receiver<String>,
    release: mpsc::Sender<()>,
    mail: Arc<Mailbox>,
    ready: mpsc::Receiver<()>,
}
impl Driver {
    fn new() -> Self {
        let (plan, schema) = fixture();
        Self::with_schema(plan, schema)
    }

    fn with_schema(plan: Plan, schema: ModuleSchema) -> Self {
        Self::with_grants(plan, schema, SessionGrants::default())
    }

    fn with_grants(plan: Plan, schema: ModuleSchema, grants: SessionGrants) -> Self {
        let (entered, events) = mpsc::channel();
        let (send, release) = mpsc::channel();
        let open = Box::new(move || Box::new(Held { entered, release }) as _);
        Self {
            entered: events,
            release: send,
            ..Self::serving(plan, schema, grants, open)
        }
    }

    fn serving(
        plan: Plan,
        schema: ModuleSchema,
        grants: SessionGrants,
        open: Box<dyn FnOnce() -> Box<dyn Service> + Send>,
    ) -> Self {
        let package = Package { schema, open };
        let services = Services::start(&plan, vec![package], grants, None, Target::Linux).unwrap();
        let source = services.gate.exports.keys().next().unwrap().clone();
        let mail = Arc::new(Mailbox::default());
        let (notify, ready) = mpsc::channel();
        mail.wake_with(Box::new(move || {
            let _ = notify.send(());
        }));
        Self {
            services,
            source,
            entered: mpsc::channel().1,
            release: mpsc::channel().0,
            mail,
            ready,
        }
    }
    fn send(&mut self, id: u64, name: &str) {
        let args = Value::record(vec![Value::Number(2.), Value::str(name)]);
        self.services
            .call(&self.source, &[args], Answer::to(id, self.mail.clone()));
    }
    fn press(&mut self, id: u64) {
        let mut answer = Answer::to(id, self.mail.clone());
        answer.activated = true;
        let args = Value::record(vec![Value::Number(3.), Value::str("clicked")]);
        self.services.call(&self.source, &[args], answer);
    }
    fn reply(&self, id: u64) -> Result<Value, String> {
        self.ready.recv_timeout(LIMIT).unwrap();
        let [Mail::Called(key, reply)]: [Mail; 1] =
            self.mail.take(true).try_into().ok().expect("one reply")
        else {
            panic!("expected module reply")
        };
        assert_eq!(id, key);
        reply
            .map(|bytes| Value::from_bytes(&bytes).unwrap())
            .map_err(|e| e.message)
    }
}

/// Answers with its argument once a file of that name exists. Each call can answer later once.
pub(super) struct Later;

pub(super) const NO_LATER: &str = "this call has no later answer to give";

impl Service for Later {
    fn invoke(&mut self, ctx: &Context, _: &str, args: &Fields) -> Result<Json, String> {
        let name = args["value"].as_str().unwrap().to_owned();
        let answer = ctx.later(move |cancelled| appears(name, cancelled));
        assert_eq!(ctx.later(|_| Ok(true)), Err(NO_LATER.into()));
        answer.map(Json::from)
    }
}

/// Leaves a file with the extension `cancelled` if the call was cancelled first.
pub(super) fn appears(name: String, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
    let file = Path::new(&name);
    assert_ne!(name, "panic");
    let end = std::time::Instant::now() + LIMIT;
    while !file.exists() {
        if cancelled() {
            std::fs::write(file.with_extension("cancelled"), "").unwrap();
            return Err("cancelled".into());
        }
        assert!(std::time::Instant::now() < end, "{name} did not appear");
        thread::sleep(std::time::Duration::from_millis(10));
    }
    Ok(name)
}

/// Write a query worker to `file`: a script that gives every call the text `words`.
#[cfg(all(feature = "queries", feature = "providers"))]
pub(crate) fn query_worker(file: &Path, words: &str) {
    use std::os::unix::fs::PermissionsExt;
    let reply = exact_engine_carrier::Answered {
        key: 77,
        reply: exact_engine_api::Reply::Called(Ok(Value::str(words).to_bytes())),
    };
    let reply = serde_json::to_string(&reply).unwrap();
    let reply = reply.replace("77", "'\"$key\"'");
    let script = format!(
        r#"#!/bin/sh
while read -r call; do
    key=${{call#*'"key":'}}
    key=${{key%%,*}}
    echo 'exact-carrier {reply}'
done
"#
    );
    fs::write(file, script).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
}

#[cfg(all(feature = "queries", feature = "providers"))]
#[test]
fn a_module_and_the_query_worker_each_answer_their_own_calls() {
    use exact_engine_carrier::{Given, Need};
    struct Token;
    impl exact_engine_carrier::SourceHost for Token {
        fn give(&mut self, need: Need) -> Given {
            assert_eq!(need, Need::Read(vec!["token".into()]));
            Given::Secrets([("token".into(), "one".into())].into())
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("app.queries");
    query_worker(&file, "from the worker");
    // The worker asks for its secret before it answers.
    let script = fs::read_to_string(&file).unwrap();
    let asks = r#"    echo "exact-carrier needs [$key,{\"read\":[\"token\"]}]"
    read -r given
    echo "$given" > "$0.given"
    echo '"#;
    fs::write(&file, script.replace("    echo '", asks)).unwrap();
    let mut calls = Driver::new();
    let supervisor = calls
        .services
        .run_queries(file.clone(), Box::new(Token))
        .unwrap();
    calls.release.send(()).unwrap();
    calls.send(1, "from the module");
    assert_eq!(calls.reply(1), Ok(Value::str("from the module")));
    let answer = Answer::to(2, calls.mail.clone());
    calls.services.call("note", &[], answer);
    assert_eq!(calls.reply(2), Ok(Value::str("from the worker")));
    let given = fs::read_to_string(file.with_extension("queries.given")).unwrap();
    assert_eq!(given, "given {\"secrets\":{\"token\":\"one\"}}\n");
    drop(calls);
    supervisor.join().unwrap();
}

/// In the program itself, and from the library of a module.
#[test]
fn a_later_answer_leaves_the_module_free_and_comes_once() {
    let services: [Box<dyn FnOnce() -> Box<dyn Service> + Send>; 2] = [
        Box::new(|| Box::new(Later)),
        Box::new(|| Box::new(library::tests::Linked::open())),
    ];
    for open in services {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
        let (slow, quick, never) = (path("slow"), path("quick"), path("never"));
        std::fs::write(&quick, "").unwrap();
        let (plan, schema) = fixture();
        let mut d = Driver::serving(plan, schema, SessionGrants::default(), open);
        d.send(1, &slow);
        d.send(2, &quick);
        assert_eq!(d.reply(2), Ok(Value::str(&quick)));
        std::fs::write(&slow, "").unwrap();
        assert_eq!(d.reply(1), Ok(Value::str(&slow)));
        d.send(3, "panic");
        assert_eq!(d.reply(3), Err("provider panicked".into()));
        d.send(4, &quick);
        assert_eq!(d.reply(4), Ok(Value::str(&quick)));

        d.send(5, &never);
        d.send(6, &quick);
        assert_eq!(d.reply(6), Ok(Value::str(&quick)));
        let session = Arc::downgrade(&d.services.gate.shared);
        drop(d.services);
        // The call holds the session until it has answered.
        let end = std::time::Instant::now() + LIMIT;
        while session.strong_count() > 0 {
            assert!(std::time::Instant::now() < end, "the call goes on");
            thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(Path::new(&path("never.cancelled")).exists());
        assert!(d.mail.take(true).is_empty());
    }
}

#[test]
fn any_number_of_calls_wait_in_order_and_retired_ones_do_not_run() {
    let mut d = Driver::new();
    d.send(1, "running");
    assert_eq!(d.entered.recv_timeout(LIMIT).unwrap(), "running");
    d.services.cancel(1);
    for key in 2..=100 {
        d.send(key, "retired");
        d.services.cancel(key);
    }
    let rows: Vec<_> = (101..=200).map(|key| (key, format!("row {key}"))).collect();
    for (key, row) in &rows {
        d.send(*key, row);
    }
    d.release.send(()).unwrap();
    let mut replies = Vec::new();
    while replies.len() < rows.len() {
        d.ready.recv_timeout(LIMIT).unwrap();
        replies.extend(d.mail.take(true).into_iter().map(|mail| match mail {
            Mail::Called(key, reply) => (key, Value::from_bytes(&reply.unwrap()).unwrap()),
            _ => panic!("expected module reply"),
        }));
    }
    let expected: Vec<_> = rows
        .iter()
        .map(|(key, row)| (*key, Value::str(row)))
        .collect();
    assert_eq!(replies, expected);
    assert!(d
        .entered
        .try_iter()
        .eq(rows.into_iter().map(|(_, row)| row)));
    assert_eq!(
        d.services
            .gate
            .shared
            .lock()
            .unwrap()
            .door
            .pending_call_count(),
        0
    );
}

#[test]
fn seeded_wrong_reply_is_refused_and_a_panicking_owner_is_retired() {
    let mut d = Driver::new();
    d.send(1, "invalid");
    assert!(d.reply(1).unwrap_err().contains("reply refused"));
    assert_eq!(
        d.services
            .gate
            .shared
            .lock()
            .unwrap()
            .door
            .pending_call_count(),
        0
    );
    d.send(2, "panic");
    assert!(d.reply(2).unwrap_err().contains("panicked"));
    d.send(3, "later");
    assert!(d.reply(3).unwrap_err().contains("retired"));
    assert_eq!(
        d.entered.try_iter().collect::<Vec<_>>(),
        ["invalid", "panic"]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn seeded_view_command_is_linked_to_its_declared_view() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/lens");
    fs::create_dir_all(dir.join("linux")).unwrap();
    fs::write(dir.join("linux/lib.rs"), "").unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  view lens-finder:\n    command focus(delay: boolean) once\n",
    )
    .unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"test.lens","name":"Lens"},"packages":["local/lens"]}"#,
    )
    .unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"use { lens-finder } from "local/lens"

component App:
  action press:
    lens-finder.focus(target="finder", delay=true)
  view:
    column:
      lens-finder(id="finder", width=120, height=100)
      button "Focus" press=press testId="focus"
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let schema = local::load(root, "local/lens", Target::Linux).unwrap();
    let start = |schema| {
        Services::start(
            &plan,
            vec![Package {
                schema,
                open: Box::new(|| panic!("view commands do not call a service")),
            }],
            SessionGrants::default(),
            None,
            Target::Linux,
        )
    };
    let mut wrong = schema.clone();
    wrong.views[0].commands[0].name = "reset".into();
    assert!(start(wrong).is_err());
    let calls = start(schema).unwrap();
    let mounts = calls.mounts.clone();
    let focus = calls.foreground.clone();
    let tag = local::view_tag("local/lens", "lens-finder");
    let finder = mounts.register(&tag, "finder");
    let other = mounts.register(&tag, "other");
    let method = plan.str(plan.sources[plan.modules[0].source.0 as usize].name);
    let args = [Value::record(vec![Value::Bool(true), Value::str("finder")])];
    assert!(calls.view_command(method, &args).is_none());
    focus.set(true);
    let duplicate = mounts.register(&tag, "finder");
    assert!(calls.view_command(method, &args).is_none());
    drop(duplicate);
    let cmd = calls.view_command(method, &args).unwrap();
    assert_eq!(cmd.name, "focus");
    assert_eq!(cmd.fields["delay"], true);
    assert!(cmd.targets(&finder));
    assert!(!cmd.targets(&other));
    drop(finder);
    let replacement = mounts.register(&tag, "finder");
    assert!(!cmd.targets(&replacement));
    let cmd = calls.view_command(method, &args).unwrap();
    assert!(cmd.targets(&replacement));
    focus.set(false);
    focus.set(true);
    assert!(!cmd.targets(&replacement));

    #[cfg(all(feature = "providers", exact_native))]
    {
        let links = exact_linux_api::providers::links(&plan);
        let mut host =
            crate::Host::<Services, ()>::boot_product(plan, "/", calls, (), (480, 360), links)
                .unwrap();
        host.frame().unwrap();
        host.press(host.find("focus").unwrap()).unwrap();
        host.settle().unwrap();
        let [cmd] = host.view_commands.as_slice() else {
            panic!("expected one view command")
        };
        assert!(cmd.targets(&replacement));
        assert_eq!(cmd.fields["delay"], true);
    }
}

/// The caller of a command that answers hears from the view, or that the view was gone.
#[cfg(all(feature = "providers", exact_native))]
#[test]
fn seeded_view_command_answers_its_caller_once() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/item-entry");
    fs::create_dir_all(dir.join("linux")).unwrap();
    fs::write(dir.join("linux/lib.rs"), "").unwrap();
    fs::write(
        dir.join("module.contract"),
        "type Entry = { value: string, left: number }\nmodule:\n  view item-entry:\n    command take() -> Entry once\n",
    )
    .unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"test.entry","name":"Entry"},"packages":["local/item-entry"]}"#,
    )
    .unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"use { Entry, item-entry } from "local/item-entry"

component App:
  mutation taken as shape Entry
  action press:
    send taken = item-entry.take(target="field")
  view:
    column:
      item-entry(id="field", width=120, height=100)
      button "Take" press=press testId="take"
      match failure(taken):
        some(lost):
          text lost.code testId="failure"
        none:
          text "Sent"
      match taken:
        some(entry):
          text `${entry.value} ${entry.left}` testId="answer"
        none:
          text "Nothing"
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let schema = local::load(root, "local/item-entry", Target::Linux).unwrap();
    let package = Package {
        schema,
        open: Box::new(|| panic!("view commands do not call a service")),
    };
    let grants = SessionGrants::default();
    let calls = Services::start(&plan, vec![package], grants, None, Target::Linux).unwrap();
    let mounts = calls.mounts.clone();
    calls.foreground.set(true);
    let links = exact_linux_api::providers::links(&plan);
    let mut host =
        crate::Host::<Services, ()>::boot_product(plan, "/", calls, (), (480, 360), links).unwrap();
    host.frame().unwrap();
    let tag = local::view_tag("local/item-entry", "item-entry");
    let field = mounts.register(&tag, "field");
    let value = serde_json::json!({"value": "milk", "left": 2});
    let answers = [
        (Some(Ok(value)), None),
        (Some(Err("no entry".to_string())), Some("error")),
        (
            Some(Ok(serde_json::json!({"value": "milk"}))),
            Some("error"),
        ),
        // The view left before the command reached it.
        (None, Some("targetGone")),
    ];
    let shared = std::cell::Cell::new(false);
    let mut take = |answer: Option<Result<Json, String>>, failure: Option<&str>| {
        host.frame().unwrap();
        host.press(host.find("take").unwrap()).unwrap();
        host.settle().unwrap();
        let sent = std::mem::take(&mut host.view_commands);
        assert_eq!(sent.len(), usize::from(!shared.get()));
        for mut command in sent {
            assert!(command.targets(&field));
            if let Some(answer) = answer.clone() {
                command.finish(answer);
            }
        }
        host.settle().unwrap();
        // The host holds the next revision until this one is presented.
        host.frame().unwrap();
        assert_eq!(host.text("failure").as_deref(), failure);
        assert_eq!(host.text("answer").as_deref(), Some("milk 2"));
    };
    for (answer, failure) in answers {
        take(answer, failure);
    }
    shared.set(true);
    let duplicate = mounts.register(&tag, "field");
    take(None, Some("targetGone"));
    drop(duplicate);
}

#[test]
fn windows_picture_calls_need_a_press_only_to_read() {
    struct Pictures;
    impl Service for Pictures {
        fn invoke(&mut self, context: &Context, name: &str, args: &Fields) -> Result<Json, String> {
            if name == "readImage" {
                assert!(context.call.user_activation && context.call.foreground);
                return Ok(
                    serde_json::json!({"path":"app:/tmp/picked/one/image.png", "type":"image/png", "width":2, "height":1}),
                );
            }
            assert_eq!(name, "writeImage");
            match args["source"].as_str().unwrap() {
                "assets/badge.png" => Ok(Json::Null),
                "app:/data/bad.png" => Err("INVALID_IMAGE".into()),
                path => panic!("unexpected picture {path}"),
            }
        }
    }
    let start = |fixture: &str, grant: &str| {
        let root = contract::root::checkout()
            .join("modules/packages/clipboard/tests")
            .join(fixture);
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&root.join("app.contract"), "windows")
                .unwrap()
        else {
            panic!()
        };
        let id = local::provider_ids(&plan).next().unwrap();
        let schema =
            local::clipboard_provider(&plan, id, exact_pkg_clipboard::schema(), Target::Windows)
                .unwrap();
        let package = Package {
            schema,
            open: Box::new(|| Box::new(Pictures)),
        };
        let mut grants = SessionGrants::default();
        grants.allow_capability(grant);
        let mut services =
            Services::start(&plan, vec![package], grants, None, Target::Windows).unwrap();
        services.foreground.set(true);
        let source = services.gate.exports.keys().next().unwrap().clone();
        let mail = Arc::new(Mailbox::default());
        let (tx, rx) = mpsc::channel();
        mail.wake_with(Box::new(move || {
            let _ = tx.send(());
        }));
        move |key, activated, args: &[Value]| {
            let mut answer = Answer::to(key, mail.clone());
            answer.activated = activated;
            services.call(&source, args, answer);
            rx.recv_timeout(LIMIT).unwrap();
            let Some(Mail::Called(_, result)) = mail.take(true).pop() else {
                panic!()
            };
            result.map(|bytes| Value::from_bytes(&bytes).unwrap())
        }
    };
    let mut write = start("image", "clipboard.write");
    let mut copy = |key, path: &str| write(key, false, &[Value::record(vec![Value::str(path)])]);
    assert_eq!(
        copy(1, "app:/data/bad.png").unwrap_err().message,
        "INVALID_IMAGE"
    );
    assert_eq!(copy(2, "assets/badge.png").unwrap(), Value::Unit);

    let mut paste = start("paste-picture", "clipboard.read");
    assert!(paste(1, false, &[])
        .unwrap_err()
        .message
        .contains("UserActivationRequired"));
    assert_eq!(
        paste(2, true, &[]).unwrap(),
        Value::record(vec![
            Value::some(Value::Number(1.)),
            Value::some(Value::str("app:/tmp/picked/one/image.png")),
            Value::some(Value::str("image/png")),
            Value::some(Value::Number(2.)),
        ])
    );
}

#[test]
fn app_icon_answers_on_both_desktops_and_refuses_a_change() {
    mod fixed {
        use crate::providers as host;
        include!("../../../../modules/packages/app-icon/src/desktop.rs");
    }
    let root = contract::root::checkout().join("modules/packages/app-icon/tests/settings");
    for target in [Target::Linux, Target::Windows] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&root.join("app.contract"), target.as_str())
                .unwrap()
        else {
            panic!()
        };
        let id = local::provider_ids(&plan).next().unwrap();
        let schema = local::app_icon::desktop_provider(&plan, id).unwrap();
        let package = fixed::package(&serde_json::to_vec(&schema).unwrap()).unwrap();
        let mut calls =
            Services::start(&plan, vec![package], Default::default(), None, target).unwrap();
        calls.foreground.set(true);
        let mail = Arc::new(Mailbox::default());
        let (tx, rx) = mpsc::channel();
        mail.wake_with(Box::new(move || {
            let _ = tx.send(());
        }));
        let mut call = |key, operation, args: &[Value]| {
            let mut answer = Answer::to(key, mail.clone());
            answer.activated = key == 2;
            let source = calls
                .gate
                .exports
                .iter()
                .find(|(_, e)| e.operation == operation)
                .unwrap()
                .0
                .clone();
            calls.call(&source, args, answer);
            rx.recv_timeout(LIMIT).unwrap();
            let Some(Mail::Called(_, result)) = mail.take(true).pop() else {
                panic!()
            };
            result.map(|bytes| Value::from_bytes(&bytes).unwrap())
        };
        let read = call(1, "appIcon", &[]).unwrap();
        assert_eq!(
            read,
            Value::record(vec![
                Value::Bool(false),
                Value::Option(None),
                Value::list(vec![])
            ])
        );
        let change = Value::record(vec![Value::Option(None)]);
        assert_eq!(
            call(3, "setAppIcon", std::slice::from_ref(&change))
                .unwrap_err()
                .message,
            "Presentation needs a foreground user action"
        );
        assert!(call(2, "setAppIcon", &[change])
            .unwrap_err()
            .message
            .contains("unavailable"));
    }
}
