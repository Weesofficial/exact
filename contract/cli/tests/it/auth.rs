//! `openAuthSession` (LLP 1069.006) through the runner, as every host's arm
//! asks it: the grants refuse (403), Linux has no browser (501), the agent
//! holds the request by its own ticket and answers it with a checked
//! callback URL or `cancel`, a second target's sheet is 409, and a
//! superseded session is forgotten for the host to cancel. Loopback
//! sessions (LLP 1133.005 D9) wait side by side, one per address, and take
//! only a callback with exactly one `code` or `error`.

use crate::source::{boxed, Source};
use exact_kernel::Kernel;
use exact_plan::Value;
use exact_runner::auth::{self, Arm, Browser};
use exact_runner::{agent, Answer, DataError, DataSource, Event, Outcome, Runner, Store};

const GRANTS: &str =
    "auth.session https://as.test\nauth.callback app.test:/cb\nauth.callback app.test://host/cb\nauth.callback https://app.test/cb\nauth.callback https://app.test/.exact/auth/callback\nauth.callback https://app.test/site/.exact/auth/callback\nauth.callback https://app.test/%2Eexact/auth/callback\nauth.callback https://app.test/site/%2eexact/auth%2Fcallback\nauth.callback http://127.0.0.1/cb\nauth.callback http://[::1]/cb";

struct Signer;

impl DataSource for Signer {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
    fn answer(&mut self, _: &mut Store, source: &str, args: &[Value]) -> Result<Answer, DataError> {
        let callback = args
            .first()
            .and_then(|v| v.as_str())
            .unwrap_or("app.test:/cb");
        let url = if source == "other" {
            "https://as.test/b"
        } else {
            "https://as.test/a?client_id=c&request_uri=r&login_hint=h"
        };
        Ok(Answer::Later(exact_data::auth::open_auth_session(
            url,
            callback,
            args.get(1).and_then(|v| v.as_str()).unwrap_or("s1"),
            false,
        )))
    }
    fn parse(
        &mut self,
        _: &mut Store,
        _: &str,
        _: &[Value],
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        let text = match exact_data::auth::reply(&outcome) {
            Ok(url) => format!("200 {}", url.len()),
            Err((status, message)) => format!("{status} {message}"),
        };
        Ok(Answer::Now(Value::record(vec![Value::str(&text)])))
    }
    fn grants(&self) -> &str {
        GRANTS
    }
}

const APP: &str = "shape R\n  text: string\ncomponent App\n  state cb = \"app.test:/cb\"\n  mutation signed as shape R\n  mutation other as shape R\n  mutation third as shape R\n  action go\n    send signed = signIn(cb)\n  action bad\n    send signed = signIn(\"app.test:/elsewhere\")\n  action two\n    send other = other(cb)\n  action loopA\n    send signed = signIn(\"http://127.0.0.1:4401/cb\")\n  action loopB\n    send other = other(\"http://127.0.0.1:4402/cb\")\n  action loopSame\n    send other = other(\"http://127.0.0.1:4401/cb\")\n  action loopSix\n    send third = signIn(\"http://[::1]:4401/cb\")\n  view\n    column\n      button press=go testId=\"go\"\n        text \"go\"\n      button press=bad testId=\"bad\"\n        text \"bad\"\n      button press=two testId=\"two\"\n        text \"two\"\n      button press=loopA testId=\"loop-a\"\n        text \"loop a\"\n      button press=loopB testId=\"loop-b\"\n        text \"loop b\"\n      button press=loopSame testId=\"loop-same\"\n        text \"loop same\"\n      button press=loopSix testId=\"loop-six\"\n        text \"loop six\"\n      match signed\n        case some(s)\n          text s.text testId=\"out\"\n        case none\n          text \"\" testId=\"out\"\n";

fn boot() -> Runner<Source> {
    Runner::boot(
        contract::compile(APP).unwrap(),
        boxed(Signer),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

fn press(r: &mut Runner<Source>, id: &str) -> exact_runner::RequestOut {
    let key = r.kernel().find_by_test_id(id)[0];
    let node = r.kernel().node_by_key(key).unwrap().id;
    r.dispatch(node, Event::Press).unwrap();
    r.take_requests()
        .into_iter()
        .find(|o| o.request.is_auth())
        .expect("an auth request")
}

fn deliver(r: &mut Runner<Source>) -> String {
    let (ticket, outcome) = r.take_request_refusal(true).expect("a settled answer");
    r.fulfill(ticket, outcome).unwrap();
    let key = r.kernel().find_by_test_id("out")[0];
    r.kernel()
        .node_by_key(key)
        .unwrap()
        .props
        .str(exact_kernel::PropId::Text)
        .unwrap_or("")
        .to_string()
}

#[test]
fn grants_and_hosts_refuse_before_anything_opens() {
    let mut r = boot();
    let out = press(&mut r, "bad");
    assert_eq!(
        auth::arm(&mut r, &out, false, Browser::Native, None),
        Arm::Settled
    );
    assert_eq!(
        deliver(&mut r),
        "403 outside the app's grants (auth.callback app.test:/elsewhere)"
    );
    let out = press(&mut r, "go");
    assert_eq!(
        auth::arm(&mut r, &out, false, Browser::None, None),
        Arm::Settled
    );
    assert_eq!(deliver(&mut r), "501 no system browser on this host");
    // Under the agent a host with no browser holds it too (LLP 1146 D4).
    let out = press(&mut r, "go");
    assert_eq!(
        auth::arm(&mut r, &out, true, Browser::None, None),
        Arm::Held
    );
}

#[test]
fn the_agent_answers_a_hold_by_its_ticket_checked_as_a_host_checks() {
    let mut r = boot();
    let out = press(&mut r, "go");
    assert_eq!(
        auth::arm(&mut r, &out, true, Browser::Native, None),
        Arm::Held
    );
    assert!(!r.has_pending(), "a hold is not I/O: no clock waits on it");
    let state = agent::handle(&r, r#"{"op":"state"}"#);
    assert!(state.contains(r#""capability":"auth","args":{"origin":"https://as.test","path":"/a","params":["client_id","request_uri","login_hint"],"client_id":"c","request_uri":"r","callback":"app.test:/cb","state":"s1""#), "{state}");
    assert!(!state.contains("\"h\""), "no other parameter's value");
    let t = out.ticket;
    let wrong =
        format!(r#"{{"op":"type","ticket":{t},"text":"app.test:/cb?code=secret&state=s2"}}"#);
    let (reply, _) = agent::answer(&mut r, &wrong).unwrap();
    assert!(
        reply.contains("state is not the request's") && !reply.contains("secret"),
        "{reply}"
    );
    let right = format!(
        r#"{{"op":"type","ticket":{t},"text":"app.test:/cb?code=secret&state=s1&iss=https%3A%2F%2Fas.test"}}"#
    );
    let (reply, _) = agent::answer(&mut r, &right).unwrap();
    assert!(
        reply.contains(r#""delivery":"substituted""#) && !reply.contains("secret"),
        "{reply}"
    );
    assert_eq!(deliver(&mut r), "200 59");
    assert!(r.journal().all(|l| !l.contains("secret")));
    // Cancel is 499.
    let out = press(&mut r, "go");
    auth::arm(&mut r, &out, true, Browser::Native, None);
    agent::answer(
        &mut r,
        &format!(
            r#"{{"op":"tap","ticket":{},"choice":"cancel"}}"#,
            out.ticket
        ),
    )
    .unwrap();
    assert_eq!(deliver(&mut r), "499 cancelled");
}

#[test]
fn one_sheet_per_window_and_supersession_forgets_the_old_one() {
    let mut r = boot();
    let first = press(&mut r, "go");
    assert!(matches!(
        auth::arm(&mut r, &first, false, Browser::Native, None),
        Arm::Present(_)
    ));
    // Another target's sheet while this one is open: 409.
    let other = press(&mut r, "two");
    assert_eq!(
        auth::arm(&mut r, &other, false, Browser::Native, None),
        Arm::Settled
    );
    let (ticket, outcome) = r.take_request_refusal(true).unwrap();
    assert_eq!(
        (ticket, exact_data::auth::reply(&outcome).unwrap_err().0),
        (other.ticket, 409)
    );
    // A second press of the same target supersedes: the host cancels the first.
    let second = press(&mut r, "go");
    assert_eq!(auth::forgotten(&mut r), vec![first.ticket]);
    assert!(matches!(
        auth::arm(&mut r, &second, false, Browser::Native, None),
        Arm::Present(_)
    ));
    // A late completion of the first is dropped; the second's is checked.
    auth::complete(&mut r, first.ticket, Ok("app.test:/cb?state=s1"));
    auth::complete(&mut r, second.ticket, Ok("app.test:/cb?code=c&state=s1"));
    assert_eq!(deliver(&mut r), "200 28");
}

/// The settled answer's ticket and status, taken without the view.
fn settled(r: &mut Runner<Source>) -> (u64, u16) {
    let (ticket, outcome) = r.take_request_refusal(true).expect("a settled answer");
    let status = exact_data::auth::reply(&outcome).map_or_else(|(s, _)| s, |_| 200);
    r.fulfill(ticket, outcome).unwrap();
    (ticket, status)
}

/// Loopback sign-ins wait at once, each on its own host and port, and
/// complete independently; a callback with the right `state` and no `code`
/// or `error` is refused and the hold stays; another on an address in use
/// is 502; a sheet beside a loopback sign-in opens (LLP 1133.005 D9).
#[test]
fn loopback_sessions_wait_side_by_side_and_take_only_a_code_or_an_error() {
    let mut r = boot();
    let a = press(&mut r, "loop-a");
    assert_eq!(
        auth::arm(&mut r, &a, true, Browser::Native, None),
        Arm::Held
    );
    let b = press(&mut r, "loop-b");
    assert_eq!(
        auth::arm(&mut r, &b, true, Browser::Native, None),
        Arm::Held
    );
    let typed = |r: &mut Runner<Source>, t: u64, url: &str| {
        let json = format!(r#"{{"op":"type","ticket":{t},"text":"{url}"}}"#);
        agent::answer(r, &json).unwrap().0
    };
    // `[::1]:4401` binds beside `127.0.0.1:4401`, so it waits too.
    let six = press(&mut r, "loop-six");
    assert_eq!(
        auth::arm(&mut r, &six, true, Browser::Native, None),
        Arm::Held
    );
    let reply = typed(&mut r, six.ticket, "http://[::1]:4401/cb?code=c&state=s1");
    assert!(reply.contains("substituted"), "{reply}");
    assert_eq!(settled(&mut r), (six.ticket, 200));
    let stray = typed(&mut r, a.ticket, "http://127.0.0.1:4401/cb?state=s1");
    assert!(stray.contains("exactly one code or error"), "{stray}");
    let both = typed(
        &mut r,
        a.ticket,
        "http://127.0.0.1:4401/cb?code=c&error=e&state=s1",
    );
    assert!(both.contains("exactly one code or error"), "{both}");
    assert!(r.take_request_refusal(true).is_none(), "the hold stays");
    let reply = typed(&mut r, b.ticket, "http://127.0.0.1:4402/cb?code=c&state=s1");
    assert!(reply.contains("substituted"), "{reply}");
    assert_eq!(settled(&mut r), (b.ticket, 200));
    let denied = "http://127.0.0.1:4401/cb?error=access_denied&state=s1";
    assert!(typed(&mut r, a.ticket, denied).contains("substituted"));
    assert_eq!(settled(&mut r), (a.ticket, 200));

    // A host's receiver checks the same: its completion without a code is 502.
    let a = press(&mut r, "loop-a");
    assert!(matches!(
        auth::arm(&mut r, &a, false, Browser::Native, None),
        Arm::Present(_)
    ));
    let same = press(&mut r, "loop-same");
    assert_eq!(
        auth::arm(&mut r, &same, false, Browser::Native, None),
        Arm::Settled
    );
    assert_eq!(settled(&mut r), (same.ticket, 502));
    let sheet = press(&mut r, "two");
    assert!(matches!(
        auth::arm(&mut r, &sheet, false, Browser::Native, None),
        Arm::Present(_)
    ));
    auth::complete(&mut r, a.ticket, Ok("http://127.0.0.1:4401/cb?state=s1"));
    assert_eq!(settled(&mut r), (a.ticket, 502));
    // The web listens to nothing: a loopback callback other than the page's is 501.
    let a = press(&mut r, "loop-a");
    let page = Some("http://127.0.0.1:8080");
    assert_eq!(
        auth::arm(&mut r, &a, false, Browser::Web, page),
        Arm::Settled
    );
    assert_eq!(settled(&mut r), (a.ticket, 501));
}

/// A resource over a list (LLP 1017.000 P4c, amended 2026-11-04): one
/// loopback sign-in for each port, each held on its own address. A port
/// that joins asks; one that leaves lets only its own session go; the
/// others take their callbacks independently.
const LIST: &str = "shape R\n  text: string\ncomponent App\n  state ports = [4411, 4412, 4413]\n  resource signed = signIn(`http://127.0.0.1:${p}/cb`) for p in ports as shape R\n  action add\n    ports = ports.concat([4414])\n  action drop\n    ports = ports.filter(p => p != 4413)\n  view\n    column\n      button press=add testId=\"add\"\n        text \"add\"\n      button press=drop testId=\"drop\"\n        text \"drop\"\n      text signed.map(s => s.text).join(\",\") testId=\"out\"\n";

#[test]
fn a_resource_over_a_list_holds_a_loopback_sign_in_for_each_element() {
    let mut r = Runner::boot(
        contract::compile(LIST).unwrap(),
        boxed(Signer),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let present = |r: &mut Runner<Source>, out: &exact_runner::RequestOut| {
        assert!(matches!(
            auth::arm(r, out, false, Browser::Native, None),
            Arm::Present(_)
        ));
    };
    let mut open: Vec<exact_runner::RequestOut> = r.take_requests();
    assert_eq!(open.len(), 3, "three sign-ins wait at once");
    for out in &open {
        present(&mut r, out);
    }
    let press = |r: &mut Runner<Source>, id: &str| {
        let key = r.kernel().find_by_test_id(id)[0];
        let node = r.kernel().node_by_key(key).unwrap().id;
        r.dispatch(node, Event::Press).unwrap();
    };
    press(&mut r, "add");
    let fourth = r.take_requests();
    assert_eq!(
        fourth.len(),
        1,
        "a port that joins asks; the others are not asked again"
    );
    present(&mut r, &fourth[0]);
    open.extend(fourth);
    assert!(auth::forgotten(&mut r).is_empty(), "four wait at once");
    let callback = |port: u16| format!("http://127.0.0.1:{port}/cb?code=c&state=s1");
    // The second takes its callback while the others wait.
    auth::complete(&mut r, open[1].ticket, Ok(&callback(4412)));
    assert_eq!(settled(&mut r), (open[1].ticket, 200));
    // The third leaves: only its session is let go, for the host to cancel.
    press(&mut r, "drop");
    assert_eq!(auth::forgotten(&mut r), vec![open[2].ticket]);
    assert!(r.take_requests().is_empty(), "nobody is asked again");
    for (i, port) in [(0, 4411), (3, 4414)] {
        auth::complete(&mut r, open[i].ticket, Ok(&callback(port)));
        assert_eq!(settled(&mut r), (open[i].ticket, 200));
    }
}

/// `authorize` and `authorize cancel` parse as test steps and reach the driver
/// as its `authorize` operation; anything else after the word is refused
/// (LLP 1146 D4).
#[test]
fn authorize_steps_parse_and_reach_the_driver() {
    let tests = contract::tests("test \"sign in\"\n  authorize\n  authorize cancel\n").unwrap();
    let json = contract::tests_json(&tests);
    for want in [
        r#"{"op":"authorize","cancel":false"#,
        r#"{"op":"authorize","cancel":true"#,
    ] {
        assert!(json.contains(want), "{want}\n{json}");
    }
    let refused = contract::tests("test \"sign in\"\n  authorize now\n").unwrap_err();
    assert!(
        format!("{refused:?}").contains("takes nothing or `cancel`"),
        "{refused:?}"
    );
}

#[test]
fn android_https_returns_convex_codes_only_to_the_live_session() {
    let mut r = boot();
    let mut out = press(&mut r, "go");
    out.request.body = String::from_utf8(out.request.body)
        .unwrap()
        .replace("app.test:/cb", "https://app.test/cb")
        .into_bytes();
    assert!(matches!(
        auth::arm(&mut r, &out, false, Browser::Android, None),
        Arm::Present(_)
    ));
    assert!(!auth::receive_callback(
        &mut r,
        "https://app.test/elsewhere?state=s1"
    ));
    assert!(auth::receive_callback(
        &mut r,
        "https://app.test/cb?convexAuthCode=old&state=old"
    ));
    assert!(r.take_request_refusal(true).is_none());
    assert!(auth::receive_callback(
        &mut r,
        "https://app.test/cb?convexAuthCode=secret&state=s1"
    ));
    assert_eq!(settled(&mut r), (out.ticket, 200));
    assert!(auth::receive_callback(
        &mut r,
        "https://app.test/cb?convexAuthCode=secret&state=s1"
    ));
    assert!(r.take_request_refusal(true).is_none());
}

#[test]
fn android_delivers_fragment_callbacks_and_rejects_conflicting_states() {
    for endpoint in ["app.test:/cb", "https://app.test/cb"] {
        for (suffix, status) in [
            ("?tracking=1#state=s1&id_token=token&code=hybrid", 200),
            ("#state=s1&error=denied", 200),
            ("?state=s1#state=wrong", 502),
            ("?state=wrong#state=s1", 502),
            ("#state=s1&state=s1", 502),
        ] {
            let mut r = boot();
            let mut out = press(&mut r, "go");
            out.request.body = String::from_utf8(out.request.body)
                .unwrap()
                .replace("app.test:/cb", endpoint)
                .into_bytes();
            assert!(matches!(
                auth::arm(&mut r, &out, false, Browser::Android, None),
                Arm::Present(_)
            ));
            assert!(auth::receive_callback(
                &mut r,
                &format!("{endpoint}#state=old")
            ));
            assert!(r.take_request_refusal(true).is_none());
            let url = format!("{endpoint}{suffix}");
            assert!(auth::receive_callback(&mut r, &url));
            assert_eq!(settled(&mut r), (out.ticket, status));
        }
    }
}

#[test]
fn android_refuses_the_reserved_web_popup_callback() {
    let mut r = boot();
    for path in [
        "/.exact/auth/callback",
        "/site/.exact/auth/callback",
        "/%2Eexact/auth/callback",
        "/site/%2eexact/auth%2Fcallback",
    ] {
        let mut out = press(&mut r, "go");
        out.request.body = String::from_utf8(out.request.body)
            .unwrap()
            .replace("app.test:/cb", &format!("https://app.test{path}"))
            .into_bytes();
        assert!(matches!(
            auth::arm(&mut r, &out, false, Browser::Android, None),
            Arm::Settled
        ));
        assert_eq!(settled(&mut r), (out.ticket, 501));
    }
}

#[test]
fn android_leaves_other_endpoints_for_navigation() {
    let mut r = boot();
    for url in [
        "other.test:/page",
        "app.test:/elsewhere",
        "app.test://elsewhere/cb",
        "app.test:/cb/",
        "app.test:/%63b",
    ] {
        assert!(!auth::receive_callback(&mut r, url), "{url}");
    }
    assert!(auth::receive_callback(
        &mut r,
        "app.test:/cb?code=secret&state=s1"
    ));
    assert!(
        r.take_request_refusal(true).is_none(),
        "cold callbacks are dropped"
    );
    let out = press(&mut r, "go");
    auth::arm(&mut r, &out, false, Browser::Android, None);
    assert!(auth::receive_callback(
        &mut r,
        "app.test://host/cb?state=wrong"
    ));
    assert!(
        r.take_request_refusal(true).is_none(),
        "another declared endpoint has no live session"
    );
    assert!(auth::receive_callback(&mut r, "app.test:/cb?state=s1"));
    assert_eq!(settled(&mut r), (out.ticket, 200));
}

#[test]
fn android_settles_a_rejected_callback_with_502() {
    let mut r = boot();
    for query in [
        "state=s1&state=s1",
        "state=wrong&state=s1",
        "state=s1&code=bad code",
    ] {
        let out = press(&mut r, "go");
        assert!(matches!(
            auth::arm(&mut r, &out, false, Browser::Android, None),
            Arm::Present(_)
        ));
        assert!(auth::receive_callback(
            &mut r,
            &format!("app.test:/cb?{query}")
        ));
        assert_eq!(settled(&mut r), (out.ticket, 502));
        assert!(auth::receive_callback(
            &mut r,
            "app.test:/cb?code=secret&state=s1"
        ));
        assert!(
            r.take_request_refusal(true).is_none(),
            "a replay is dropped"
        );
    }
    let out = press(&mut r, "go");
    auth::arm(&mut r, &out, false, Browser::Android, None);
    assert!(auth::receive_callback(
        &mut r,
        "app.test:/cb?code=secret&state=s1"
    ));
    assert_eq!(settled(&mut r), (out.ticket, 200));
    assert!(r.journal().all(|line| !line.contains("secret")));
}

#[test]
fn android_rejects_userinfo_on_the_live_callback_endpoint() {
    let mut r = boot();
    let mut out = press(&mut r, "go");
    let reach = out.request.reach;
    out.request =
        exact_data::auth::open_auth_session("https://as.test/a", "app.test://host/cb", "s1", false);
    out.request.reach = reach;
    assert!(matches!(
        auth::arm(&mut r, &out, false, Browser::Android, None),
        Arm::Present(_)
    ));
    assert!(auth::receive_callback(
        &mut r,
        "app.test://secret@host/cb?state=s1"
    ));
    assert_eq!(settled(&mut r), (out.ticket, 502));
    assert!(r.journal().all(|line| !line.contains("secret")));
}

#[test]
fn android_a_stale_callback_keeps_the_retry_until_its_own_callback() {
    let mut r = boot();
    let first = press(&mut r, "go");
    auth::arm(&mut r, &first, false, Browser::Android, None);
    auth::complete(&mut r, first.ticket, Err((499, "cancelled")));
    assert_eq!(deliver(&mut r), "499 cancelled");
    let mut next = press(&mut r, "go");
    let reach = next.request.reach;
    next.request =
        exact_data::auth::open_auth_session("https://as.test/a", "app.test:/cb", "s2", false);
    next.request.reach = reach;
    auth::arm(&mut r, &next, false, Browser::Android, None);
    assert!(auth::receive_callback(
        &mut r,
        "app.test:/cb?code=old&state=s1"
    ));
    assert!(
        r.take_request_refusal(true).is_none(),
        "a stale callback leaves the retry pending"
    );
    for query in ["state=wrong", "code=secret", "state=bad state"] {
        assert!(auth::receive_callback(
            &mut r,
            &format!("app.test:/cb?{query}")
        ));
        assert!(r.take_request_refusal(true).is_none());
    }
    assert!(auth::receive_callback(
        &mut r,
        "app.test:/cb?code=new&state=s2"
    ));
    assert_eq!(settled(&mut r), (next.ticket, 200));
}

#[test]
fn android_keeps_the_substitute_refuses_loopback_and_drops_forgotten_requests() {
    let mut r = boot();
    let out = press(&mut r, "go");
    assert_eq!(
        auth::arm(&mut r, &out, true, Browser::Android, None),
        Arm::Held
    );
    let out = press(&mut r, "loop-a");
    assert_eq!(
        auth::arm(&mut r, &out, false, Browser::Android, None),
        Arm::Settled
    );
    assert_eq!(settled(&mut r), (out.ticket, 501));
    let out = press(&mut r, "go");
    auth::arm(&mut r, &out, false, Browser::Android, None);
    let replacement = press(&mut r, "go");
    assert!(auth::receive_callback(
        &mut r,
        "app.test:/cb?code=secret&state=s1"
    ));
    assert!(
        r.take_request_refusal(true).is_none(),
        "a forgotten request cannot complete"
    );
    auth::arm(&mut r, &replacement, false, Browser::Android, None);
    auth::complete(&mut r, replacement.ticket, Err((499, "cancelled")));
    assert_eq!(deliver(&mut r), "499 cancelled");
}

#[test]
fn android_same_target_sessions_deliver_by_state() {
    let mut r = Runner::boot(
        contract::compile("shape R\n  text: string\ncomponent App\n  resource signed = signIn(\"app.test:/cb\", s) for s in [\"s1\", \"s2\"] as shape R\n  view\n    text signed.map(s => s.text).join(\",\")\n").unwrap(),
        boxed(Signer), Kernel::with_monospace(), Default::default(), "/",
    ).unwrap();
    let requests = r.take_requests();
    assert_eq!(requests.len(), 2);
    for out in &requests {
        assert!(matches!(
            auth::arm(&mut r, out, false, Browser::Android, None),
            Arm::Present(_)
        ));
    }
    for out in requests.iter().rev() {
        let session =
            auth::Session::from_json(std::str::from_utf8(&out.request.body).unwrap()).unwrap();
        assert!(auth::receive_callback(
            &mut r,
            &format!("app.test:/cb?code=c&state={}", session.state)
        ));
        assert_eq!(settled(&mut r), (out.ticket, 200));
    }
}

#[test]
fn android_routes_responses_by_state_and_state_less_returns_to_the_oldest_logout() {
    let mut r = Runner::boot(
        contract::compile("shape R\n  text: string\ncomponent App\n  resource signed = signIn(\"app.test:/cb\", s) for s in [\"sign-in\", \"logout-one\", \"logout-two\"] as shape R\n  view\n    text signed.map(s => s.text).join(\",\")\n").unwrap(),
        boxed(Signer), Kernel::with_monospace(), Default::default(), "/",
    ).unwrap();
    let mut requests = r.take_requests();
    assert_eq!(requests.len(), 3);
    for (i, out) in requests.iter_mut().enumerate() {
        let mut session =
            auth::Session::from_json(std::str::from_utf8(&out.request.body).unwrap()).unwrap();
        session.logout = i > 0;
        out.request.body = session.to_json().into_bytes();
        assert!(matches!(
            auth::arm(&mut r, out, false, Browser::Android, None),
            Arm::Present(_)
        ));
    }
    assert!(auth::receive_callback(&mut r, "app.test:/cb?code=sign-in"));
    assert!(
        r.take_request_refusal(true).is_none(),
        "a state-less sign-in response completes no logout"
    );
    assert!(auth::receive_callback(
        &mut r,
        "app.test:/cb?code=sign-in&state=logout-one"
    ));
    assert_eq!(settled(&mut r), (requests[1].ticket, 502));
    assert!(auth::receive_callback(&mut r, "app.test:/cb#id_token=t"));
    assert!(
        r.take_request_refusal(true).is_none(),
        "a state-less sign-in answer in the fragment completes no logout"
    );
    assert!(auth::receive_callback(&mut r, "app.test:/cb"));
    assert_eq!(
        settled(&mut r),
        (requests[2].ticket, 200),
        "the oldest logout, while a sign-in also waits"
    );
    assert!(auth::receive_callback(
        &mut r,
        "app.test:/cb?code=c&state=sign-in"
    ));
    assert_eq!(settled(&mut r), (requests[0].ticket, 200));
}

#[test]
fn an_addressed_logout_sign_in_answer_settles_with_502_on_every_host() {
    for browser in [Browser::Native, Browser::Web, Browser::Android] {
        let endpoint = if matches!(browser, Browser::Web) {
            "https://app.test/.exact/auth/callback"
        } else {
            "app.test:/cb"
        };
        let mut r = boot();
        for part in ["?", "#"] {
            for name in ["code", "error", "id_token", "access_token"] {
                // On Android only the state addresses a logout; a state-less
                // sign-in answer selects none (the test above).
                let states: &[&str] = if matches!(browser, Browser::Android) {
                    &["&state=s1"]
                } else {
                    &["", "&state=s1"]
                };
                for state in states {
                    let mut out = press(&mut r, "go");
                    let mut session =
                        auth::Session::from_json(std::str::from_utf8(&out.request.body).unwrap())
                            .unwrap();
                    session.callback = endpoint.into();
                    session.logout = true;
                    out.request.body = session.to_json().into_bytes();
                    assert!(matches!(
                        auth::arm(&mut r, &out, false, browser, Some("https://app.test")),
                        Arm::Present(_)
                    ));
                    let url = format!("{endpoint}{part}{name}=secret{state}");
                    if matches!(browser, Browser::Android) {
                        assert!(auth::receive_callback(&mut r, &url));
                    } else {
                        auth::complete(&mut r, out.ticket, Ok(&url));
                    }
                    assert_eq!(
                        deliver(&mut r),
                        "502 the logout return carries a sign-in response"
                    );
                }
            }
        }
    }
}

#[test]
fn a_sign_in_takes_its_response_when_a_logout_shares_its_state() {
    let mut r = Runner::boot(
        contract::compile("shape R\n  text: string\ncomponent App\n  resource signed = signIn(\"app.test:/cb\", s) for s in [\"logout\", \"sign-in\"] as shape R\n  view\n    text signed.map(s => s.text).join(\",\")\n").unwrap(),
        boxed(Signer), Kernel::with_monospace(), Default::default(), "/",
    ).unwrap();
    let mut requests = r.take_requests();
    assert_eq!(requests.len(), 2);
    for (index, out) in requests.iter_mut().enumerate() {
        let mut session =
            auth::Session::from_json(std::str::from_utf8(&out.request.body).unwrap()).unwrap();
        session.state = "s1".into();
        session.logout = index == 0;
        out.request.body = session.to_json().into_bytes();
        assert!(matches!(
            auth::arm(&mut r, out, false, Browser::Android, None),
            Arm::Present(_)
        ));
    }
    assert!(auth::receive_callback(
        &mut r,
        "app.test:/cb#id_token=secret&state=s1"
    ));
    assert_eq!(settled(&mut r), (requests[1].ticket, 200));
    assert!(r.take_request_refusal(true).is_none());
    assert!(auth::receive_callback(
        &mut r,
        "app.test:/cb#access_token=secret"
    ));
    assert!(
        r.take_request_refusal(true).is_none(),
        "a state-less sign-in answer is addressed to no logout"
    );
    assert!(auth::receive_callback(&mut r, "app.test:/cb"));
    assert_eq!(settled(&mut r), (requests[0].ticket, 200));
}
