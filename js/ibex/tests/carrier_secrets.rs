//! An app's `exact:secrets` import, bound under the `secret.keep` lines its bytecode carries:
//! reads only while an export runs, changes only in an action's `send`, and stale changes
//! refused (LLP 1172.009.000 D1–D3).
use exact_engine_api::{reply_authority::ReplyEpoch, Call, CapabilityInfo, Reply};
use exact_js_api::{EngineConfig, JsEngine};
use exact_js_ibex::capsec_secrets::SecretStore;
use exact_js_ibex::carrier::LocalCall;
use exact_js_ibex::IbexAppCarrier;
use exact_plan::asm::Asm;
use exact_plan::builder::PlanBuilder;
use exact_plan::{TypeKind, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// A store that counts its operations and can be changed by another writer.
#[derive(Default)]
pub(super) struct Store {
    pub(super) items: Mutex<BTreeMap<String, String>>,
    pub(super) operations: Mutex<usize>,
    /// Set the item to this before the next write, as another session would.
    racer: Mutex<Option<String>>,
    pub(super) unavailable: Mutex<bool>,
    /// Whether the store applies presence policies, and if so whether an unlock is there.
    presence: Mutex<Option<bool>>,
    /// The policy words each protected name was declared with.
    protected: Mutex<BTreeMap<String, String>>,
}

impl Store {
    fn operation(&self) -> Result<(), String> {
        *self.operations.lock().unwrap() += 1;
        if *self.unavailable.lock().unwrap() {
            return Err("secret EUNAVAILABLE_LOCKED: before first unlock".into());
        }
        Ok(())
    }
}

impl SecretStore for Store {
    fn read(&self, name: &str) -> Result<Option<String>, String> {
        self.operation()?;
        let protected = self.protected.lock().unwrap().contains_key(name);
        if protected && *self.presence.lock().unwrap() != Some(true) {
            return Err("secret EPRESENCE: no unlock".into());
        }
        Ok(self.items.lock().unwrap().get(name).cloned())
    }

    fn protect(&self, name: &str, words: &str) -> bool {
        let applies = self.presence.lock().unwrap().is_some();
        if applies {
            let mut protected = self.protected.lock().unwrap();
            protected.insert(name.into(), words.into());
        }
        applies
    }

    fn write(
        &self,
        name: &str,
        seen: Option<Option<&str>>,
        value: Option<&str>,
    ) -> Result<bool, String> {
        self.operation()?;
        let mut items = self.items.lock().unwrap();
        if let Some(raced) = self.racer.lock().unwrap().take() {
            items.insert(name.into(), raced);
        }
        if seen.is_some_and(|seen| seen != items.get(name).map(String::as_str)) {
            return Ok(false);
        }
        match value {
            Some(value) => items.insert(name.into(), value.into()),
            None => items.remove(name),
        };
        Ok(true)
    }
}

/// `count` is a resource; `add`, `clear`, `huge`, `other` and `guarded` are operations an
/// action sends; `sneak` is not. A top-level read runs while the module loads.
const SOURCE: &str = r#"import { read, write, remove } from "exact:secrets";
function why(e) { return e.code === "CAP_DENIED" ? "denied" : (e.code || e.message); }
let loaded = "unread";
read("totp.entries").then(v => { loaded = "read:" + v; }, e => { loaded = why(e); });
async function count() {
    const v = await read("totp.entries");
    return loaded + "|" + (v === null ? "none" : String(JSON.parse(v).length));
}
async function add(entry) {
    try {
        const v = await read("totp.entries");
        const list = v === null ? [] : JSON.parse(v);
        list.push(entry);
        await write("totp.entries", JSON.stringify(list));
        return "added:" + list.length;
    } catch (e) { return why(e); }
}
async function clear() {
    try { await remove("totp.entries"); return "cleared"; } catch (e) { return why(e); }
}
async function huge() {
    try { await write("totp.entries", "é".repeat(32769)); return "written"; } catch (e) { return why(e); }
}
async function other() {
    try { await read("session"); return "read"; } catch (e) { return why(e); }
}
async function guarded() {
    try { await read("vault.key"); return "read"; } catch (e) { return why(e); }
}
async function sneak() {
    const key = "JBSWY3DPEHPK3PXP";
    try { await write("totp.entries", key); return "written"; } catch (e) { return why(e) + " " + key; }
}
export { count, add, clear, huge, other, guarded, sneak };"#;

const EXPORTS: [&str; 7] = ["count", "add", "clear", "huge", "other", "guarded", "sneak"];

fn module(lines: &[&str]) -> (exact_plan::Plan, Vec<u8>) {
    let mut b = PlanBuilder::new(0, 0);
    let text = b.primitive(TypeKind::String);
    for name in EXPORTS {
        let args: &[_] = if name == "add" { &[text] } else { &[] };
        b.source(name, args, text);
    }
    let maybe = b.option(text);
    let none = b.constant(&Value::Option(None));
    let entry = b.str("entry");
    for name in ["add", "clear", "huge", "other", "guarded"] {
        let slot = b.slot(name, maybe, none);
        let target = b.mutation(name, slot, text);
        let source = b.str(name);
        let mut send = Asm::new();
        let arity = if name == "add" {
            send.op(exact_plan::Opcode::Str, &[exact_plan::asm::Arg::Str(entry)]);
            1
        } else {
            0
        };
        send.send(target, source, arity);
        let send = b.code(send);
        b.action(name, &[], &[], send);
    }
    let plan = b.finish().unwrap();
    let range = SOURCE.rfind("export {").unwrap()..SOURCE.len();
    let bindings = EXPORTS.map(|n| (n.to_owned(), n.to_owned()));
    let input = exact_js_ibex_compile::BundleInput::admit(SOURCE, range.clone(), &bindings)
        .unwrap()
        .with_secrets();
    let module =
        exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range)).unwrap();
    let lines: Vec<String> = lines.iter().map(|g| g.to_string()).collect();
    (plan, module.with_secret_grants(&lines).bytes)
}

fn carrier() -> (IbexAppCarrier, Arc<Store>) {
    carrier_over(Store::default())
}

fn carrier_over(store: Store) -> (IbexAppCarrier, Arc<Store>) {
    let (plan, bytes) = module(&[
        "secret.keep totp.entries",
        "secret.keep vault.key user-presence apple.accessible=whenUnlockedThisDeviceOnly",
    ]);
    let store = Arc::new(store);
    let carrier = IbexAppCarrier::from_plan(plan, bytes, EngineConfig::default())
        .unwrap()
        .with_secret_store(store.clone())
        .unwrap();
    (carrier, store)
}

fn issued(target: &str, source: &str, args: Vec<Value>) -> Call<CapabilityInfo> {
    Call {
        capability: ReplyEpoch::default().issue_for_owner(1, 2, 3).0,
        target: target.into(),
        source: source.into(),
        args: Value::list(args).to_bytes(),
    }
}

fn call(carrier: &mut IbexAppCarrier, target: &str, source: &str, args: Vec<Value>) -> String {
    let call = issued(target, source, args);
    let Reply::Called(Ok(reply)) = carrier.answer(&call, call.capability.kind()) else {
        panic!("{source} gave no value");
    };
    Value::from_bytes(&reply)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

fn send(carrier: &mut IbexAppCarrier, source: &str) -> String {
    let args = if source == "add" {
        vec![Value::str("entry")]
    } else {
        Vec::new()
    };
    call(carrier, source, source, args)
}

/// A host gives a call that may send `exact:http` requests to its HTTP worker. Keeping a secret
/// sends nothing, so an action's send stays with the carrier that answers it.
#[test]
fn a_module_that_only_keeps_secrets_sends_no_request() {
    let (carrier, _) = carrier();
    let sent = issued("add", "add", vec![Value::str("entry")]);
    assert!(!carrier.sends(&sent, sent.capability.kind()));
}

#[test]
fn module_evaluation_reads_nothing_and_a_send_changes_the_store() {
    let (mut carrier, store) = carrier();
    assert_eq!(call(&mut carrier, "count", "count", vec![]), "denied|none");
    assert_eq!(send(&mut carrier, "add"), "added:1");
    assert_eq!(send(&mut carrier, "add"), "added:2");
    assert_eq!(call(&mut carrier, "count", "count", vec![]), "denied|2");
    assert_eq!(
        store.items.lock().unwrap()["totp.entries"],
        r#"["entry","entry"]"#
    );
    assert_eq!(send(&mut carrier, "clear"), "cleared");
    assert_eq!(call(&mut carrier, "count", "count", vec![]), "denied|none");
}

#[test]
fn an_export_no_action_sends_changes_nothing() {
    let (mut carrier, store) = carrier();
    // The answer holds the value, which a denied write does not record.
    let denied = "denied JBSWY3DPEHPK3PXP";
    assert_eq!(call(&mut carrier, "count", "sneak", vec![]), denied);
    assert_eq!(call(&mut carrier, "add", "sneak", vec![]), denied);
    assert_eq!(call(&mut carrier, "count", "huge", vec![]), "denied");
    assert_eq!(send(&mut carrier, "add"), "added:1");
    let before = *store.operations.lock().unwrap();
    assert_eq!(
        call(&mut carrier, "count", "add", vec![Value::str("x")]),
        "denied"
    );
    assert_eq!(
        *store.operations.lock().unwrap(),
        before + 1,
        "only the read reached the store"
    );
    assert_eq!(store.items.lock().unwrap()["totp.entries"], r#"["entry"]"#);
}

#[test]
fn undeclared_protected_and_oversized_calls_never_reach_the_store() {
    let (mut carrier, store) = carrier();
    assert_eq!(send(&mut carrier, "other"), "denied");
    assert_eq!(send(&mut carrier, "guarded"), "PresenceRequired");
    assert_eq!(send(&mut carrier, "huge"), "TooLarge");
    assert_eq!(*store.operations.lock().unwrap(), 0);
}

#[test]
fn a_store_that_applies_presence_decides_with_its_unlock() {
    let store = Store {
        presence: Mutex::new(Some(false)),
        ..Store::default()
    };
    let (mut carrier, store) = carrier_over(store);
    assert_eq!(send(&mut carrier, "guarded"), "PresenceRequired");
    assert_eq!(
        store.protected.lock().unwrap()["vault.key"],
        "user-presence apple.accessible=whenUnlockedThisDeviceOnly",
        "the store gets the policy and its words"
    );
    assert!(!store.protected.lock().unwrap().contains_key("totp.entries"));
    *store.presence.lock().unwrap() = Some(true);
    assert_eq!(send(&mut carrier, "guarded"), "read");
    assert_eq!(send(&mut carrier, "add"), "added:1");
}

#[test]
fn a_change_after_the_read_is_refused_and_kept() {
    let (mut carrier, store) = carrier();
    assert_eq!(send(&mut carrier, "add"), "added:1");
    *store.racer.lock().unwrap() = Some("[1,2,3]".into());
    assert_eq!(send(&mut carrier, "add"), "ECHANGED");
    assert_eq!(store.items.lock().unwrap()["totp.entries"], "[1,2,3]");
    assert_eq!(send(&mut carrier, "add"), "added:4");
}

#[test]
fn an_unavailable_store_rejects_without_a_value() {
    let (mut carrier, store) = carrier();
    assert_eq!(send(&mut carrier, "add"), "added:1");
    *store.unavailable.lock().unwrap() = true;
    assert_eq!(send(&mut carrier, "add"), "SecretUnavailable");
    *store.unavailable.lock().unwrap() = false;
    assert_eq!(call(&mut carrier, "count", "count", vec![]), "denied|1");
}

#[test]
fn a_host_without_a_store_refuses_the_module() {
    let (plan, bytes) = module(&["secret.keep totp.entries"]);
    let mut carrier = IbexAppCarrier::from_plan(plan, bytes, EngineConfig::default()).unwrap();
    let call = issued("count", "count", vec![]);
    let Reply::Called(Err(failure)) = carrier.answer(&call, call.capability.kind()) else {
        panic!("the module loaded");
    };
    assert!(
        format!("{failure:?}").contains("cannot load `exact:secrets`"),
        "{failure:?}"
    );
}

/// `edit(kind)` reads the entries, waits for a local operation, and then changes them or
/// returns what it read. `slip` throws what it wrote before its first `await`. `note(kind)`
/// writes a key, waits, and logs the key before or after the wait or writes again. `spill`
/// logs what it wrote and throws an error that does not hold it.
const WAITING: &str = r#"import { read, write } from "exact:secrets";
let finish;
async function edit(kind) {
    const kept = await read("totp.entries");
    __exact_turn_host("local/probe#wait", "{}");
    await new Promise(resolve => { finish = resolve; });
    if (kind === "leak") return kept;
    try { await write("totp.entries", kind); return "written"; } catch (e) { return e.code; }
}
function slip(key) { write("totp.entries", key); throw Error("no room for " + key); }
async function spill(key) {
    await write("totp.entries", key);
    console.log("kept", key);
    throw Error("no room");
}
async function note(kind) {
    const key = ["JBSWY3DP", "EHPK3PXP"].join("");
    const wrote = write("totp.entries", key);
    if (kind === "early") console.log("kept", key);
    __exact_turn_host("local/probe#wait", "{}");
    await new Promise(resolve => { finish = resolve; });
    await wrote;
    if (kind === "late") console.log("kept", key);
    try { if (kind === "again") await write("totp.entries", "[]"); } catch (e) { return e.code; }
    return "noted";
}
function __exactLocalPump() {
    if (!__exact_turn_host("poll", "")) return false;
    finish();
    return true;
}
export { edit, slip, spill, note, __exactLocalPump };"#;

fn waiting_carrier() -> (IbexAppCarrier, Arc<Store>) {
    let mut b = PlanBuilder::new(0, 0);
    let text = b.primitive(TypeKind::String);
    let maybe = b.option(text);
    let none = b.constant(&Value::Option(None));
    for name in ["edit", "slip", "spill", "note"] {
        b.source(name, &[text], text);
        let slot = b.slot(name, maybe, none);
        let target = b.mutation(name, slot, text);
        let source = b.str(name);
        let mut send = Asm::new();
        send.op(
            exact_plan::Opcode::Str,
            &[exact_plan::asm::Arg::Str(source)],
        );
        send.send(target, source, 1);
        let send = b.code(send);
        b.action(name, &[], &[], send);
    }
    let wait = b.source("wait", &[], text);
    let probe = ("probe", "local/probe");
    b.module(wait, probe, "wait", true, false, "", "", "");
    let range = WAITING.rfind("export {").unwrap()..WAITING.len();
    let names = ["edit", "slip", "spill", "note", "__exactLocalPump"];
    let names = names.map(|n| (n.to_owned(), n.to_owned()));
    let input = exact_js_ibex_compile::BundleInput::admit(WAITING, range.clone(), &names)
        .unwrap()
        .with_secrets();
    let bytes = exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(range))
        .unwrap()
        .with_secret_grants(&["secret.keep totp.entries".into()])
        .bytes;
    let store = Arc::new(Store::default());
    let carrier = IbexAppCarrier::from_plan(b.finish().unwrap(), bytes, EngineConfig::default())
        .unwrap()
        .with_secret_store(store.clone())
        .unwrap();
    (carrier, store)
}

fn start(carrier: &IbexAppCarrier, source: &str, arg: &str) -> LocalCall {
    let call = issued(source, source, vec![Value::str(arg)]);
    carrier.start_local_answer(&call, call.capability.kind())
}

/// Answer the call's one request and give its text, or the message of its failure.
fn finish(mut call: LocalCall) -> Result<String, String> {
    let requests = call.take_requests();
    let Ok([request]) = <[_; 1]>::try_from(requests) else {
        panic!("no request: {:?}", call.take_reply());
    };
    let done = Ok(Value::str("done").to_bytes());
    call.complete(request.id, done).unwrap();
    text(call.take_reply().unwrap())
}

fn text(reply: Reply) -> Result<String, String> {
    match reply {
        Reply::Called(Ok(bytes)) => Ok(Value::from_bytes(&bytes)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()),
        Reply::Called(Err(failure)) => Err(failure.message),
        other => panic!("{other:?}"),
    }
}

#[test]
fn calls_that_wait_together_keep_their_own_reads() {
    let (carrier, store) = waiting_carrier();
    let seed = r#"["JBSWY3DPEHPK3PXP"]"#;
    store
        .items
        .lock()
        .unwrap()
        .insert("totp.entries".into(), seed.into());
    let leak = start(&carrier, "edit", "leak");
    let stale = start(&carrier, "edit", "[1]");
    let first = start(&carrier, "edit", "[2]");
    assert_eq!(finish(first), Ok("written".into()));
    assert_eq!(finish(stale), Ok("ECHANGED".into()));
    assert_eq!(store.items.lock().unwrap()["totp.entries"], "[2]");
    let why = finish(leak).unwrap_err();
    assert!(
        why.contains("the answer") && !why.contains("JBSWY3DP"),
        "{why}"
    );
}

/// A fault escapes line breaks and control characters, each in its own way.
#[test]
fn a_thrown_value_is_screened_whatever_its_text_escapes() {
    let (mut carrier, _) = waiting_carrier();
    for key in [
        "JBSWY3DPEHPK3PXP",
        "-----BEGIN KEY-----\nJBSWY3DP\r\n-----END KEY-----",
        "it's \"JBSWY3DP\" \\ here",
        "JBSWY3DP\u{2028}\u{2029}EHPK3PXP",
        "JBSWY3DP\0\u{8}\u{c}\u{1b}\u{7f}\u{85}EHPK3PXP",
    ] {
        let local = start(&carrier, "slip", key).take_reply().unwrap();
        let call = issued("slip", "slip", vec![Value::str(key)]);
        let whole = carrier.answer(&call, call.capability.kind());
        for reply in [local, whole] {
            let why = text(reply).unwrap_err();
            assert!(
                why.contains("a failure detail") && !why.contains("JBSWY3DP"),
                "{key:?}: {why}"
            );
        }
    }
}

#[test]
fn a_local_call_that_logs_a_kept_value_is_refused() {
    let (carrier, _) = waiting_carrier();
    for kind in ["early", "late"] {
        let why = finish(start(&carrier, "note", kind)).unwrap_err();
        assert!(
            why.contains("a console line") && !why.contains("JBSWY3DP"),
            "{kind}: {why}"
        );
    }
    drop(start(&carrier, "note", "early"));
    let next = start(&carrier, "note", "quiet");
    assert_eq!(finish(next), Ok("noted".into()));
}

/// The failure is all a failed call delivers. Its lines reach neither the fault nor the next
/// call's record, so they are not searched.
#[test]
fn a_failed_call_drops_the_console_lines_that_hold_a_kept_value() {
    let (mut carrier, _) = waiting_carrier();
    let key = "JBSWY3DPEHPK3PXP";
    let local = start(&carrier, "spill", key).take_reply().unwrap();
    let call = issued("spill", "spill", vec![Value::str(key)]);
    let whole = carrier.answer(&call, call.capability.kind());
    for reply in [local, whole] {
        let why = text(reply).unwrap_err();
        assert!(why.contains("no room") && !why.contains(key), "{why}");
    }
    let source = r#"export const next = () => { console.log("next"); return "ok"; };"#;
    let module = exact_js_ibex_compile::compile_module("next.ts", source).unwrap();
    let next = carrier
        .engine_mut()
        .call_stateless(&module, "next", &[], None)
        .unwrap();
    assert_eq!(next.console_lines, ["[log] next"]);
}

#[test]
fn a_change_after_a_write_is_refused_and_kept() {
    let (carrier, store) = waiting_carrier();
    let call = start(&carrier, "note", "again");
    let other = r#"["other"]"#;
    let mut items = store.items.lock().unwrap();
    items.insert("totp.entries".into(), other.into());
    drop(items);
    assert_eq!(finish(call), Ok("ECHANGED".into()));
    assert_eq!(store.items.lock().unwrap()["totp.entries"], other);
    let alone = start(&carrier, "note", "again");
    assert_eq!(finish(alone), Ok("noted".into()));
}

#[test]
fn a_wakes_http_authority_does_not_authorize_secret_writes() {
    use exact_js_ibex::JsHttpTransport;
    use exact_service_http::{CarrierError, HttpRequest, HttpResponse, HttpTransport};
    use std::net::IpAddr;

    struct Offline;
    impl HttpTransport for Offline {
        fn resolve_ips(&self, _: &str) -> Result<Vec<IpAddr>, String> {
            panic!("no request")
        }

        fn send_hop(
            &self,
            _: &HttpRequest,
            _: IpAddr,
            _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
        ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
            panic!("no request")
        }
    }
    impl JsHttpTransport for Offline {}

    let (carrier, store) = carrier();
    let mut wake = carrier.with_wake_http("add", Arc::new(Offline)).unwrap();
    let args = Value::list(vec![Value::str("entry")]).to_bytes();
    assert_eq!(
        wake.call_reply("add", &args),
        Reply::Called(Ok(Value::str("denied").to_bytes()))
    );
    assert_eq!(
        *store.operations.lock().unwrap(),
        1,
        "only the read reached the store"
    );
    assert!(store.items.lock().unwrap().is_empty());
}

#[test]
fn an_update_requires_the_installed_secrets_binding() {
    let (_, bytes) = module(&["secret.keep totp.entries"]);
    let bytes = bytes.as_slice();
    IbexAppCarrier::verify_update_load::<false, false>(bytes).unwrap_err();
    IbexAppCarrier::verify_update_load::<true, false>(bytes).unwrap_err();
    IbexAppCarrier::verify_update_load::<false, true>(bytes).unwrap();
    IbexAppCarrier::verify_update_load::<true, true>(bytes).unwrap();
}
