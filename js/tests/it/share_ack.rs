//! Hermes integration tests for global `acknowledgeShare(id)` (LLP 1133.024 D3).
#![cfg(exact_js_engine)]

use exact_js::Module;
use exact_plan::Value;
use exact_runner::{Answer, DataSource, Outcome, Response, Store};

const HBC: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/share-ack.hbc"));
const APP: &str = "test.share_ack";

fn loaded() -> Module {
    let plan = contract::compile(
        "component App\n  mutation out as shape string\n  action a(id: string)\n    send out = ack(id)\n  action b\n    send out = ackNonString()\n  view\n    text \"ok\"\n",
    )
    .unwrap();
    let mut m = Module::loaded(HBC.to_vec(), APP, "").expect("share-ack fixture loads");
    m.set_budget_ms(f64::INFINITY);
    m.bind(&plan);
    m
}

fn json_of(answer: Answer) -> serde_json::Value {
    match answer {
        Answer::Now(v) => serde_json::from_str(v.as_str().expect("string")).unwrap(),
        Answer::Later(r) => panic!("expected Answer::Now, got request {}", r.url),
    }
}

#[test]
fn acknowledge_share_rejects_invalid_ids_synchronously_with_type_error() {
    let mut m = loaded();
    let mut store = Store::new("", vec![]);

    for bad in ["", "not-a-uuid", "../550e8400-e29b-41d4-a716-446655440000"] {
        let out = json_of(m.answer(&mut store, "ack", &[Value::str(bad)]).unwrap());
        assert_eq!(out["ok"], false, "bad={bad:?}: {out}");
        assert_eq!(out["name"], "TypeError", "bad={bad:?}: {out}");
        assert_eq!(out["status"], 400, "bad={bad:?}: {out}");
    }

    let non_string = json_of(m.answer(&mut store, "ackNonString", &[]).unwrap());
    assert_eq!(non_string["ok"], false);
    assert_eq!(non_string["name"], "TypeError");
    assert_eq!(non_string["status"], 400);
}

#[test]
fn acknowledge_share_emits_request_and_maps_status_codes_to_typed_errors() {
    let mut m = loaded();
    let mut store = Store::new("", vec![]);
    let upper = "550E8400-E29B-41D4-A716-446655440000";
    let canonical = upper.to_lowercase();

    // 200 -> resolves to undefined
    let Answer::Later(req) = m.answer(&mut store, "ack", &[Value::str(upper)]).unwrap() else {
        panic!("expected exact-share-ack: request");
    };
    assert!(
        req.is_share_ack(),
        "expected share-ack request: {}",
        req.url
    );
    let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
    assert_eq!(body["id"], canonical);

    let ok = json_of(
        m.parse(
            &mut store,
            "ack",
            &[Value::str(upper)],
            Outcome::Response(Response {
                status: 200,
                headers: vec![],
                body: vec![],
            }),
        )
        .unwrap(),
    );
    assert_eq!(ok["ok"], true);
    assert_eq!(ok["value"], "undefined");

    // 400 / 404 / 409 / 501 / 502 error mappings
    for (status, expected_name) in [
        (400u16, "TypeError"),
        (404, "NotFoundError"),
        (409, "InvalidStateError"),
        (501, "NotSupportedError"),
        (502, "OperationError"),
    ] {
        let Answer::Later(req) = m
            .answer(&mut store, "ack", &[Value::str(&canonical)])
            .unwrap()
        else {
            panic!("expected exact-share-ack: request for status {status}");
        };
        assert!(req.is_share_ack());
        let err = json_of(
            m.parse(
                &mut store,
                "ack",
                &[Value::str(&canonical)],
                Outcome::Response(Response {
                    status,
                    headers: vec![],
                    body: format!("detail-{status}").into_bytes(),
                }),
            )
            .unwrap(),
        );
        assert_eq!(err["ok"], false, "status={status}: {err}");
        assert_eq!(err["name"], expected_name, "status={status}: {err}");
        assert_eq!(err["status"], status, "status={status}: {err}");
        assert_eq!(err["message"], format!("detail-{status}"));
    }
}
