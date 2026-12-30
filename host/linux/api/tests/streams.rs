//! What a window accepts of `event_streams` (LLP 1016.000 D11).
use exact_linux_api::{decode, describe, encode, sends_headers, SOCKETS_REPAIR, STREAMS_REPAIR};

const APP: &str = r#"source edits() -> string:
  url "https://example.test/edits"
  header "Authorization" "HEADER"
component App:
  resource event = edits() as shape string else empty()
  EXTRA
  view:
    text event
"#;

const MANIFEST: &str = r#"{"app":{"id":"org.example.feed","name":"Feed"},
  "event_streams":{"event":{"on_event":"record"}}}"#;

const ROW: &str = "event record - - 60000 0 0";

fn plan(header: &str, extra: &str) -> exact_plan::Plan {
    let source = APP.replace("HEADER", header).replace("EXTRA", extra);
    contract::compile(&source).unwrap_or_else(|e| panic!("{e}\n{source}"))
}

#[test]
fn only_a_streams_own_source_sends_headers() {
    let sends = |plan: &exact_plan::Plan| sends_headers(ROW, plan, &plan.fetches[0]);
    assert!(sends(&plan("Bearer x", "")));
    assert!(!sends(&plan("Bearer {secret:token}", "")));
    let shared = "resource again = edits() as shape string else empty()";
    assert!(!sends(&plan("Bearer x", shared)));
    let pressed = "mutation sent as shape string\n  action send:\n    send sent = edits()";
    assert!(!sends(&plan("Bearer x", pressed)));
    let mut unread = plan("Bearer x", "");
    unread.resources.clear();
    assert!(!sends_headers("", &unread, &unread.fetches[0]));
    let plan = plan("Bearer x", "");
    assert!(!sends_headers(
        "other record - - 60000 0 0",
        &plan,
        &plan.fetches[0]
    ));
}

#[test]
fn a_presenter_without_the_feature_refuses_a_stream() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("app.json"), MANIFEST).unwrap();
    let described = describe(root.path(), &plan("Bearer x", ""), false);
    if cfg!(not(feature = "event-streams")) {
        assert_eq!(described.unwrap_err(), STREAMS_REPAIR);
        return;
    }
    let mut app = described.unwrap();
    app.streams = ROW.into();
    let bytes = encode(&app, &plan("Bearer x", "")).unwrap();
    assert_eq!(decode(&bytes).unwrap().0.streams, ROW);
    // The same request without the declaration is an ordinary read.
    app.streams.clear();
    let bytes = encode(&app, &plan("Bearer x", "")).unwrap();
    assert_eq!(decode(&bytes).unwrap().0.streams, "");
}

#[test]
fn a_presenter_opens_a_websocket_only_with_its_own_feature() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("app.json"), MANIFEST).unwrap();
    let socket = APP.replace("https://", "wss://").replace(
        "component App:",
        "source say(text: string) -> bool:\n  socket edits\n  body json\ncomponent App:",
    );
    let send = "mutation said as shape bool\n  action speak:\n    send said = say(\"more\")";
    let plan = contract::compile(&socket.replace("EXTRA", send)).unwrap();
    let described = describe(root.path(), &plan, false);
    if cfg!(not(feature = "socket-streams")) {
        let repair = match cfg!(feature = "event-streams") {
            true => SOCKETS_REPAIR,
            false => STREAMS_REPAIR,
        };
        assert_eq!(described.unwrap_err(), repair);
        return;
    }
    let mut app = described.unwrap();
    app.streams = "event record - - 60000 0 socket".into();
    assert!(decode(&encode(&app, &plan).unwrap()).is_ok());
    // Nothing else opens the address or carries the message.
    app.streams = ROW.into();
    assert!(decode(&encode(&app, &plan).unwrap()).is_err());
}
