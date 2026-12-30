//! `exact:secrets` in a session actor. One module keeps a token between calls, so a timer can
//! change the store and a value read in one turn can leave in a later one
//! (LLP 1172.009.000 D3).
use super::carrier_secrets::Store;
use exact_engine_api::Reply;
use exact_js_api::{EngineConfig, ExecutionMode};
use exact_js_ibex::actor::ActorRead;
use exact_js_ibex::{IbexActorRuntime as Actor, IbexAppCarrier as Carrier};
use exact_js_ibex_compile::{compile_bundle, BundleInput};
use exact_plan::{builder::PlanBuilder, TypeKind, Value};
use exact_service_http::{CarrierError, HttpRequest, HttpResponse, HttpTransport};
use std::net::IpAddr;
use std::sync::{mpsc, Arc};

const NAMES: &str = include_str!("../../ts-build/src/exact-actor.mjs");
const TOKEN: &str = "refresh-token-1";

const APP: &str = r#"
const NAME = "session.refresh";
const why = (error) => error.code ?? error.message;
let token, loaded, at = 0;
read(NAME).then(() => { loaded = "read"; }, (error) => { loaded = why(error); });
async function started() { return loaded; }
async function resume() {
  token = await read(NAME);
  return token === null ? "none" : "signed in";
}
async function signIn() {
  token = "refresh-token-" + ++at;
  await write(NAME, token);
  return "signed in";
}
async function renew() {
  setTimeout(signIn, 10);
  return "later";
}
async function change() {
  try { await write(NAME, "refresh-token-9"); return "written"; } catch (error) { return why(error); }
}
async function signOut() { await remove(NAME); token = null; return "signed out"; }
async function other() { try { return await read("other"); } catch (error) { return why(error); } }
async function leak() { return "it is " + token; }
async function fling() { throw Error("refused " + token); }
async function pins() {
  for (let pin = 1000; pin < 1009; pin++) await write(NAME, String(pin));
  return "kept";
}
async function drop() { Promise.reject(Error("lost " + token)); return "dropped"; }
function watch() {
  const values = ["first", token];
  return { next: async () => ({ done: false, value: values.shift() }), return: () => { at = 7; } };
}
async function count() { return String(at); }
async function exchange() {
  const url = "https://api.example.test/refresh";
  const reply = await fetch(url, { method: "POST", headers: { Authorization: await read(NAME) } });
  await write(NAME, String.fromCharCode(...new Uint8Array(reply.body)));
  return "renewed";
}
function __exactLocalPump() { return false; }
"#;

const SOURCES: [&str; 14] = [
    "started", "resume", "signIn", "renew", "change", "signOut", "other", "leak", "fling", "drop",
    "watch", "count", "exchange", "pins",
];

/// A session with an actor of its own over `store`.
struct Session(Actor, Carrier);

impl Session {
    fn over(store: &Arc<Store>) -> Self {
        Self::open(store, None)
    }

    /// With a transport, the actor can also send requests.
    fn open(store: &Arc<Store>, transport: Option<Arc<Renews>>) -> Self {
        let mut plan = PlanBuilder::new(0, 0);
        let text = plan.primitive(TypeKind::String);
        for name in SOURCES {
            plan.source(name, &[], text);
        }
        let exports = SOURCES.join(", ");
        let (names, _) = NAMES.rsplit_once("export {").unwrap();
        let fetch = match transport {
            Some(_) => "import { fetch } from \"exact:http\";",
            None => "const fetch = null;",
        };
        let source = format!(
            "import {{ read, write, remove }} from \"exact:secrets\";\n{fetch}\n{names}\
             const setTimeout = startTimeout;{APP}export {{ {exports}, __exactLocalPump }};"
        );
        let range = source.rfind("export {").unwrap()..source.len();
        let bindings: Vec<_> = (SOURCES.iter().chain(&["__exactLocalPump"]))
            .map(|name| (name.to_string(), name.to_string()))
            .collect();
        let mut input = BundleInput::admit(&source, range.clone(), &bindings)
            .unwrap()
            .with_secrets();
        if transport.is_some() {
            input = input.with_http();
        }
        let code = compile_bundle("app.bundle.mjs", &input, Some(range))
            .unwrap()
            .with_fetch_grants(&["net.fetch https://api.example.test".into()])
            .with_secret_grants(&["secret.keep session.refresh".into()])
            .confined_actor();
        let mut app =
            Carrier::from_plan(plan.finish().unwrap(), code.bytes, EngineConfig::default())
                .and_then(|app| app.with_secret_store(store.clone()))
                .unwrap();
        let mode = ExecutionMode::StatefulActor;
        let mut actor = Actor::new(EngineConfig::default(), 1, mode, []).unwrap();
        actor.drive_timers(0.);
        if let Some(transport) = transport {
            app = app.with_http_transport(transport).unwrap();
            actor.enable_http();
        }
        Self(actor, app)
    }

    fn start(&mut self, name: &str) {
        let args = Value::list(vec![]).to_bytes();
        let instance = self.0.instance();
        self.0
            .start_local_call(&instance, &self.1, name, &args)
            .unwrap();
    }

    fn call(&mut self, name: &str) -> Result<String, String> {
        self.start(name);
        match self.0.take_replies().pop() {
            Some((_, Reply::Called(Ok(bytes)))) => Ok(text(&bytes)),
            Some((_, Reply::Called(Err(failure)))) => Err(failure.message),
            other => panic!("{name}: {other:?}"),
        }
    }

    fn says(&mut self, name: &str, answer: &str) {
        assert_eq!(self.call(name).as_deref(), Ok(answer), "{name}");
    }
}

fn text(bytes: &[u8]) -> String {
    Value::from_bytes(bytes).unwrap().as_str().unwrap().into()
}

fn kept(store: &Store) -> Option<String> {
    store.items.lock().unwrap().get("session.refresh").cloned()
}

#[test]
fn a_token_outlives_its_session_until_the_sign_out() {
    let store = Arc::new(Store::default());
    let mut first = Session::over(&store);
    first.says("signIn", "signed in");
    assert_eq!(kept(&store).as_deref(), Some(TOKEN));
    // No call waits when the timer renews the token.
    first.says("renew", "later");
    first.0.drive_timers(10.);
    first.0.run_timer().unwrap();
    assert_eq!(kept(&store).as_deref(), Some("refresh-token-2"));
    first.0.retire();
    // The same window reads it after a reset, and another one after a restart.
    first.says("resume", "signed in");
    let mut second = Session::over(&store);
    second.says("resume", "signed in");
    second.says("signOut", "signed out");
    Session::over(&store).says("resume", "none");
}

#[test]
fn a_loading_module_and_an_undeclared_name_never_reach_the_store() {
    let store = Arc::new(Store::default());
    let mut session = Session::over(&store);
    session.says("started", "CAP_DENIED");
    session.says("other", "CAP_DENIED");
    assert_eq!(*store.operations.lock().unwrap(), 0);
}

#[test]
fn a_change_by_another_session_is_refused_until_the_actor_reads_it() {
    let store = Arc::new(Store::default());
    let (mut one, mut two) = (Session::over(&store), Session::over(&store));
    one.says("resume", "none");
    two.says("signIn", "signed in");
    one.says("change", "ECHANGED");
    assert_eq!(kept(&store).as_deref(), Some(TOKEN));
    one.says("resume", "signed in");
    one.says("change", "written");
}

#[test]
fn a_later_turn_cannot_give_away_what_an_earlier_one_kept() {
    let store = Arc::new(Store::default());
    let mut session = Session::over(&store);
    session.says("signIn", "signed in");
    let refused = |why: &str, boundary: &str| {
        let named = why.contains(boundary) && why.contains("`session.refresh`");
        assert!(named && !why.contains(TOKEN), "{why}");
    };
    refused(&session.call("leak").unwrap_err(), "the answer");
    refused(&session.call("fling").unwrap_err(), "a failure detail");
    session.says("drop", "dropped");
    let [(_, fault)] = &session.0.take_diagnostics()[..] else {
        panic!("one rejection has no caller")
    };
    refused(&fault.to_string(), "a failure detail");
    // The refused value ends the stream, and the iterator is closed.
    session.start("watch");
    let reads = session.0.take_reads();
    let ticket = reads[0].0.clone();
    session.0.resume_read(&ticket, false);
    let reads = session.0.take_reads();
    assert!(matches!(&reads[0].1, ActorRead::Value(bytes) if text(bytes) == "first"));
    session.0.resume_read(&ticket, false);
    assert!(session.0.take_reads().is_empty());
    let [(_, Reply::Called(Err(failure)))] = &session.0.take_replies()[..] else {
        panic!("the stream goes on")
    };
    refused(&failure.message, "the answer");
    session.says("count", "7");
}

/// A name that holds short values after a token does not make the actor forget the token.
#[test]
fn short_values_do_not_uncover_a_token() {
    let store = Arc::new(Store::default());
    let mut session = Session::over(&store);
    session.says("signIn", "signed in");
    session.says("pins", "kept");
    assert_eq!(kept(&store).as_deref(), Some("1008"));
    let why = session.call("fling").unwrap_err();
    assert!(
        why.contains("a failure detail") && !why.contains(TOKEN),
        "{why}"
    );
}

/// Answers each request with a new token and passes on the one that it carried.
struct Renews(mpsc::SyncSender<String>);

impl exact_js_ibex::JsHttpTransport for Renews {}

impl HttpTransport for Renews {
    fn resolve_ips(&self, _: &str) -> Result<Vec<IpAddr>, String> {
        Ok(vec![IpAddr::from([93, 184, 216, 34])])
    }

    fn send_hop(
        &self,
        request: &HttpRequest,
        _: IpAddr,
        _: &mut dyn FnMut(usize) -> Result<(), CarrierError>,
    ) -> Result<HttpResponse<Box<dyn std::io::Read>>, CarrierError> {
        self.0.send(request.headers[0].1.clone()).unwrap();
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: Box::new(&b"refresh-token-7"[..]),
        })
    }
}

#[test]
fn an_actor_exchanges_a_kept_token_over_http() {
    let store = Arc::new(Store::default());
    let (carried, tokens) = mpsc::sync_channel(1);
    let transport = Arc::new(Renews(carried));
    let mut session = Session::open(&store, Some(transport.clone()));
    session.says("signIn", "signed in");
    session.start("exchange");
    let request = session.0.take_fetch().unwrap();
    session.0.complete_fetch(request.send(transport));
    assert_eq!(tokens.try_recv().as_deref(), Ok(TOKEN));
    let replies = session.0.take_replies();
    let [(_, Reply::Called(Ok(answer)))] = &replies[..] else {
        panic!("{replies:?}")
    };
    assert_eq!(text(answer), "renewed");
    assert_eq!(kept(&store).as_deref(), Some("refresh-token-7"));
}
