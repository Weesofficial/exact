use super::{viewport, wire::Mirror};
use exact_android::{FixedMeasure, Session};
use exact_engine_api::SafeAreaInsets;
#[cfg(feature = "app-modules")]
use exact_engine_api::Verdict;
use std::path::PathBuf;

#[test]
fn android_account_refreshes_after_sign_in_and_sign_out() {
    use exact_plan::Value;
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/account/app.contract");
    let plan = contract::compile_path(&source).unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        71,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let mut tick = 0;
    for (press, operation, subject) in [
        ("", "", ""),
        ("login", "exactSignIn", "reader"),
        ("logout", "exactSignOut", ""),
        ("login", "exactSignIn", "another"),
        ("", "invalid_grant", ""),
    ] {
        let press_time = tick + 1;
        let mut answer = |session: &mut Session, operation: &str, subject: &str| {
            let (ticket, activation) = super::wire::local_call(
                &session.take_local_calls(),
                "exact/account",
                operation,
                Value::list(vec![]),
            );
            assert_eq!(activation != 0, operation != "exactAccount");
            let row = plan
                .sources
                .iter()
                .find(|r| plan.str(r.name) == operation)
                .unwrap();
            let value = Value::record(
                plan.type_(row.ty)
                    .fields
                    .iter()
                    .map(|field| match plan.str(plan.field(field).name) {
                        "state" => Value::str(if subject.is_empty() {
                            "signed-out"
                        } else {
                            "signed-in"
                        }),
                        "subject" => Value::str(subject),
                        "ok" => Value::Bool(true),
                        "code" => Value::str("ok"),
                        _ => panic!(),
                    })
                    .collect(),
            );
            tick += 10;
            assert!(session.complete_local_call(ticket, Some(value.to_bytes()), tick));
            assert!(!session.complete_local_call(ticket, None, tick));
        };
        if operation == "invalid_grant" {
            session.account_signed_out(press_time);
        } else if !press.is_empty() {
            let node = mirror.by_test_id(press).unwrap();
            assert!(session.press(
                mirror.revision,
                node,
                mirror.nodes[&node].generation,
                press_time
            ));
            answer(&mut session, operation, "");
        }
        // The mutation's `then` action runs before the account resource refreshes.
        let immediate = session.take_http_requests();
        assert_eq!(immediate.len(), usize::from(press == "login"));
        answer(&mut session, "exactAccount", subject);
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let gated = session.take_http_requests();
        assert_eq!(gated.len(), usize::from(!subject.is_empty()));
        for request in immediate.into_iter().chain(gated) {
            assert!(request.headers.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("Authorization") && v == "\0auth.access_token"
            }));
            assert!(session.complete_http(
                request.id,
                200,
                vec![("Cache-Control".into(), "max-age=3600".into())],
                br#"{"name":"reader"}"#.to_vec(),
                tick
            ));
            if let Some(delta) = session.take_and_acknowledge_delta() {
                mirror.apply(&delta);
            }
        }
        let state = mirror.by_test_id("state").unwrap();
        assert_eq!(
            mirror.nodes[&state].text,
            if subject.is_empty() {
                "signed-out"
            } else {
                "signed-in"
            }
        );
    }
}

#[test]
fn overlapping_account_replies_each_renew_the_seal_before_their_actions() {
    use exact_plan::Value;
    let source = include_str!("../fixtures/account/app.contract")
        .replace(
            "ended as shape Outcome",
            r#"ended as shape Outcome then fetchProfile
  mutation prior as shape Profile
  action read:
    send prior = profile()"#,
        )
        .replace(
            "    column:",
            r#"    column:
      button "Read" press=read testId="read""#,
        );
    let bytes = super::compile_module_app(include_str!("../fixtures/account/app.json"), &source);
    let host = exact_android::window::AndroidApp::from_bytes(&bytes).unwrap();
    for logout_first in [false, true] {
        let mut app = AccountWindow::open(&host, None);
        let ticket = |app: &mut AccountWindow, operation| {
            super::wire::local_call(
                &app.session.take_local_calls(),
                "exact/account",
                operation,
                Value::list(vec![]),
            )
            .0
        };
        let signed_out = |app: &mut AccountWindow| {
            let read = ticket(app, "exactAccount");
            let state = Value::record(vec![Value::str(""), Value::str("signed-out")]);
            assert!(app
                .session
                .complete_local_call(read, Some(state.to_bytes()), 12));
            app.draw();
        };
        signed_out(&mut app);
        app.press("login");
        let login = ticket(&mut app, "exactSignIn");
        app.press("logout");
        let logout = ticket(&mut app, "exactSignOut");
        let replies = if logout_first {
            [(logout, "signed_out"), (login, "cancelled")]
        } else {
            [(login, "signed_in"), (logout, "signed_out")]
        };
        for (id, code) in replies {
            // Leave a request under the previous seal waiting for dispatch.
            app.press("read");
            let result = Value::record(vec![Value::Bool(code != "cancelled"), Value::str(code)]);
            assert!(app
                .session
                .complete_local_call(id, Some(result.to_bytes()), 12));
            let requests = app.session.take_http_requests();
            assert_eq!(requests.len(), 2, "{code}");
            assert!(
                requests[0].headers.iter().any(|(_, v)| v.contains('\u{1}')),
                "earlier request still authorized after {code}"
            );
            assert!(
                requests[1]
                    .headers
                    .iter()
                    .any(|(_, v)| v == "\0auth.access_token"),
                "action after {code}"
            );
            for request in requests {
                assert!(app.session.fail_http(request.id, 12));
            }
            signed_out(&mut app);
        }
    }
}

/// A window of an app with an account, and what the activity saves for it.
struct AccountWindow {
    session: Session,
    mirror: Mirror,
}

impl AccountWindow {
    const SOURCE: &str = r#"type Account = { state: string }
component App:
  resource account = exactAccount() as shape Account
  state selection = "" restore
  action choose:
    selection = "A"
  action refresh:
    refresh account
  view:
    column:
      text `selected ${selection}` testId="selected"
      button account.state testId="choose" press=choose
      button "Refresh" testId="refresh" press=refresh
"#;

    fn open(app: &exact_android::window::AndroidApp, saved: Option<&[u8]>) -> Self {
        let bars = SafeAreaInsets::default();
        let (window, measure) = (viewport(), FixedMeasure);
        let session = Session::new_in_app(
            app,
            1,
            true,
            false,
            "/",
            saved,
            window,
            bars,
            measure,
            || {},
        );
        let mut window = Self {
            session: session.unwrap(),
            mirror: Mirror::default(),
        };
        window.draw();
        window
    }

    fn draw(&mut self) {
        // A turn can change nothing on the screen.
        if let Some(delta) = self.session.take_and_acknowledge_delta() {
            self.mirror.apply(&delta);
        }
    }

    fn press(&mut self, id: &str) {
        let node = self.mirror.by_test_id(id).unwrap();
        let generation = self.mirror.nodes[&node].generation;
        assert!(self
            .session
            .press(self.mirror.revision, node, generation, 12));
        self.draw();
    }

    /// Answer the waiting `exactAccount`, as the generated Kotlin does, and return the selection.
    fn answer(&mut self, subject: &str) -> String {
        use exact_plan::Value;
        let calls = self.session.take_local_calls();
        let none = Value::list(vec![]);
        let (ticket, _) = super::wire::local_call(&calls, "exact/account", "exactAccount", none);
        let state = ["signed-in", "signed-out"][usize::from(subject.is_empty())];
        let mut bytes = Value::str(subject).to_bytes();
        bytes.extend(Value::record(vec![Value::str(state)]).to_bytes());
        assert!(self.session.complete_local_call(ticket, Some(bytes), 10));
        self.draw();
        self.selected()
    }

    /// The account changes while the window is open.
    fn change(&mut self, subject: &str) -> String {
        self.press("refresh");
        self.answer(subject)
    }

    fn selected(&self) -> String {
        let node = self.mirror.by_test_id("selected").unwrap();
        self.mirror.nodes[&node].text.clone()
    }
}

/// The host keeps a login for the life of the activity, so a recreated one starts signed out.
#[test]
fn a_restored_value_waits_for_the_account_that_chose_it() {
    for routes in ["", "routes nav:\n  home \"/\"\n"] {
        let source = format!("{routes}{}", AccountWindow::SOURCE);
        let plan = contract::compile(&source).unwrap().encode();
        let app = exact_android::window::AndroidApp::from_bytes(&plan).unwrap();
        let open = |saved: &[u8]| {
            let mut window = AccountWindow::open(&app, Some(saved));
            assert_eq!(window.session.last_error(), "");
            assert_eq!(window.answer(""), "selected ");
            window
        };

        let mut first = AccountWindow::open(&app, None);
        first.answer("");
        first.press("choose");
        let nobody = first.session.export_nav_snapshot();
        assert_eq!(nobody.is_some(), !routes.is_empty());
        assert_eq!(first.change("ann"), "selected ", "chosen while signed out");
        first.press("choose");
        let saved = first.session.export_nav_snapshot().unwrap();
        assert_eq!(first.change("bob"), "selected ");
        let bobs = first.session.export_nav_snapshot().unwrap();
        assert_eq!(open(&bobs).change("ann"), "selected ");

        // The activity can go again before anyone signs in.
        let saved = open(&saved).session.export_nav_snapshot().unwrap();
        let mut again = open(&saved);
        assert_eq!(again.change("ann"), "selected A");
        assert_eq!(again.change(""), "selected ");
        assert_eq!(
            again.change("ann"),
            "selected ",
            "a sign-out ends the value"
        );

        let mut other = open(&saved);
        assert_eq!(other.change("bob"), "selected ");
        assert_eq!(other.change("ann"), "selected ", "bob's sign-in drops it");
    }
}

#[cfg(feature = "app-modules")]
#[test]
fn local_stream_preserves_one_lease_until_resource_stop_and_rejects_stale_samples() {
    use exact_plan::Value;
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/native-calls-demo/app.contract");
    let plan = contract::compile_path(&source).unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        73,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let toggle = mirror.by_test_id("stream").unwrap();
    assert!(session.press(
        mirror.revision,
        toggle,
        mirror.nodes[&toggle].generation,
        10
    ));
    let frame = session.take_local_calls();
    let ticket = u64::from_le_bytes(frame[4..12].try_into().unwrap());
    assert_eq!(
        u64::from_le_bytes(frame[12..20].try_into().unwrap()),
        0,
        "a resource remains unactivated when a press reveals it"
    );
    let first = Value::from("First").to_bytes();
    assert_eq!(session.publish_local_sample(ticket, 1, &[], 11), None);
    assert_eq!(
        session.publish_local_sample(ticket, 1, &Value::Bool(true).to_bytes(), 11),
        None
    );
    assert_eq!(session.publish_local_sample(ticket, 2, &first, 12), None);
    assert_eq!(
        session.publish_local_sample(ticket, 1, &first, 13),
        Some(Verdict::Accepted)
    );
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let node = mirror.by_test_id("sample").unwrap();
    assert_eq!(mirror.nodes[&node].text, "First");
    assert_eq!(session.publish_local_sample(ticket, 1, &first, 14), None);
    assert_eq!(
        session.publish_local_sample(ticket, 2, &Value::from("Second").to_bytes(), 15),
        Some(Verdict::Accepted)
    );
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    assert_eq!(mirror.nodes[&node].text, "Second");
    assert!(session.press(
        mirror.revision,
        toggle,
        mirror.nodes[&toggle].generation,
        20
    ));
    let revoke = session.take_local_calls();
    assert_eq!(
        i64::from_le_bytes(revoke[4..12].try_into().unwrap()),
        -(ticket as i64)
    );
    assert_eq!(session.publish_local_sample(ticket, 3, &first, 21), None);
    assert!(!session.complete_local_call(ticket, Some(first), 30));
}

#[cfg(feature = "app-modules")]
#[test]
fn a_sample_starts_its_wait_on_arrival_and_shows_the_timer_that_closes_its_stream() {
    use super::wire::local_call;
    use exact_plan::Value;

    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/native-calls-demo/app.contract");
    let source = r#"use samples, read from "local/counter"
component App:
  state open = true
  state status = "weighing"
  resource last = samples() when open as shape string else empty()
  mutation receipt as shape string
  task hold when last == "loaded":
    after(2000, held)
  task limit mount:
    after(4500, close)
  action held:
    status = "held"
  action close:
    open = false
    status = "closed"
    send receipt = read(label=last)
  view:
    text status testId="status"
"#;
    let plan = contract::compile_path_source(&path, source).unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        77,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    session.set_test_clock_ms(0.);
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let (ticket, _) = local_call(
        &session.take_local_calls(),
        "local/counter",
        "samples",
        Value::list(vec![]),
    );
    let publish = |session: &mut Session, sequence, at: f64, value: &str| {
        session.set_test_clock_ms(at);
        let bytes = Value::str(value).to_bytes();
        session.publish_local_sample(ticket, sequence, &bytes, at as u64)
    };
    assert_eq!(
        publish(&mut session, 1, 1000., "loaded"),
        Some(Verdict::Accepted)
    );
    assert_eq!(session.next_deadline().unwrap().at_ms, 3000.);
    assert_eq!(
        publish(&mut session, 2, 2000., "empty"),
        Some(Verdict::Accepted)
    );

    // The closing timer cancels the stream and starts a request without a user gesture.
    assert_eq!(
        publish(&mut session, 3, 4600., "loaded"),
        Some(Verdict::Cancelled)
    );
    let calls = session.take_local_calls();
    assert_eq!(&calls[..4], &8u32.to_le_bytes());
    assert_eq!(&calls[4..12], &(-(ticket as i64)).to_le_bytes());
    let (_, activation) = local_call(
        &calls[12..],
        "local/counter",
        "read",
        Value::list(vec![Value::record(vec![Value::str("empty")])]),
    );
    assert_eq!(activation, 0);
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let status = mirror.by_test_id("status").unwrap();
    assert_eq!(mirror.nodes[&status].text, "closed");
    assert!(session.next_deadline().is_none());
    assert_eq!(publish(&mut session, 3, 4700., "loaded"), None);
}

#[test]
fn local_presentation_activation_belongs_to_one_accepted_input() {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/native-calls-demo/app.contract");
    presents(&source, &std::fs::read_to_string(&source).unwrap());
}

#[cfg(exact_dialogs)]
#[test]
fn a_page_or_alert_press_activates_only_its_own_call() {
    use exact_plan::Value;
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/native-calls-demo/app.contract");
    let source = r#"use read, openPicker from "local/counter"
component App:
  mutation choice as shape string
  mutation reminder as shape string
  mutation cancellation as shape string
  mutation notice as shape string
  task alarm mount:
    after(50, remind)
  action remind:
    send reminder = read(label="timer")
  action open:
    send choice = openPicker()
  action cancelled:
    send cancellation = read(label="cancel")
  action closed:
    send notice = read(label="close")
  view:
    column:
      button "Open" testId="open" press=open
      button "Ask" testId="ask" commandfor="choice" command="show-modal"
      dialog id="choice" role="alertdialog" aria-label="Choose a picture?" closedby="any" cancel=cancelled close=closed:
        button "Open" press=open commandfor="choice" command="close"
"#;
    let plan = contract::compile_path_source(&path, source)
        .unwrap()
        .encode();
    for case in ["alert", "page", "dismiss"] {
        let mut session = Session::boot(
            &plan,
            76,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        session.set_test_clock_ms(0.);
        let mut mirror = Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        if case != "page" {
            let ask = mirror.by_test_id("ask").unwrap();
            assert!(session.press(mirror.revision, ask, mirror.nodes[&ask].generation, 10));
            mirror.apply(&session.take_and_acknowledge_delta().unwrap());
            assert!(session.take_local_calls().is_empty());
        }
        let alert = &mirror.dialogs.as_ref().unwrap().dialogs[0];
        let action = &alert.actions[0];
        let tap = |s: &mut Session, generation, time| {
            s.activate_dialog_action(mirror.revision, action.node, generation, time)
        };
        if case == "alert" {
            assert!(action.enabled);
            assert!(!tap(&mut session, action.generation + 1, 11));
            assert!(session.take_local_calls().is_empty());
        }
        // The engine runs the timer just before it delivers this input.
        session.set_test_clock_ms(51.);
        if case == "page" {
            let open = mirror.by_test_id("open").unwrap();
            assert!(session.press(mirror.revision, open, mirror.nodes[&open].generation, 51));
        } else if case == "alert" {
            assert!(tap(&mut session, action.generation, 51));
        } else {
            assert!(session.dismiss_dialog(alert.node, alert.generation, true, 51));
        }
        let calls = session.take_local_calls();
        let mut rest = calls.as_slice();
        let mut next = |op, args| {
            let len = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
            let (frame, tail) = rest.split_at(4 + len);
            rest = tail;
            super::wire::local_call(frame, "local/counter", op, args).1
        };
        let label = |s: &str| Value::list(vec![Value::record(vec![Value::str(s)])]);
        assert_eq!(next("read", label("timer")), 0, "timer during {case}");
        if case == "dismiss" {
            assert_eq!(next("read", label("cancel")), 0);
        } else {
            assert_ne!(next("openPicker", Value::list(vec![])), 0, "{case} press");
        }
        if case != "page" {
            assert_eq!(next("read", label("close")), 0, "close after {case}");
        }
        assert!(rest.is_empty());
        assert!(!tap(&mut session, action.generation, 52));
        assert!(!session.press(mirror.revision, action.node, action.generation, 53));
        assert!(session.take_local_calls().is_empty());
    }
}

/// A switch that asks for a permission needs the tap as much as a button.
#[cfg(exact_android_toggles)]
#[test]
fn a_toggle_may_present_as_a_button_may() {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/native-calls-demo/app.contract");
    let button = r#"button "Open" testId="open" press=open"#;
    let toggle =
        r#"input type="checkbox" aria-label="Open" testId="open" checked=running change=open"#;
    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains(button));
    let text = text.replace("action open:", "action open(on: bool):");
    presents(&source, &text.replace(button, toggle));
}

fn presents(source: &std::path::Path, text: &str) {
    let plan = contract::compile_path_source(source, text).unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        75,
        viewport(),
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let open = mirror.by_test_id("open").unwrap();
    let generation = mirror.nodes[&open].generation;
    assert!(!session.press(mirror.revision, open, generation + 1, 15));
    assert!(session.take_local_calls().is_empty());
    assert!(session.press(mirror.revision, open, generation, 20));
    let frame = session.take_local_calls();
    assert_ne!(u64::from_le_bytes(frame[12..20].try_into().unwrap()), 0);
    let ticket = u64::from_le_bytes(frame[4..12].try_into().unwrap());
    assert!(session.complete_local_call(
        ticket,
        Some(exact_plan::Value::from("done").to_bytes()),
        30
    ));
    assert!(!session.complete_local_call(ticket, None, 38));
}

/// The record that a press sends must match the one the generated Kotlin binding reads.
#[test]
fn clipboard_buttons_send_the_format_and_the_preview_flag() {
    use exact_plan::Value;
    let app = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/clipboard/tests/sensitive/app.contract");
    let plan = contract::compile_path_for_build(&app, Default::default(), Some("android"))
        .unwrap()
        .compiled
        .0
        .unwrap()
        .0;
    for (button, name, fields) in [
        (
            "total",
            "writeHtml",
            vec![
                Value::NONE,
                Value::str("<b>Total</b> 42<script>alert(1)</script>"),
                Value::NONE, // localOnly
                Value::NONE,
                Value::some(Value::str("Total 42")),
            ],
        ),
        (
            "code",
            "writeText",
            vec![
                Value::NONE,
                Value::NONE, // localOnly
                Value::some(Value::Bool(true)),
                Value::str("Secret 314159"),
            ],
        ),
    ] {
        let mut session = Session::boot(
            &plan.encode(),
            77,
            viewport(),
            SafeAreaInsets::default(),
            FixedMeasure,
        )
        .unwrap();
        let mut mirror = Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let node = mirror.by_test_id(button).unwrap();
        assert!(session.press(mirror.revision, node, mirror.nodes[&node].generation, 10));
        super::wire::local_call(
            &session.take_local_calls(),
            "local/@exact/clipboard",
            name,
            Value::list(vec![Value::record(fields)]),
        );
    }
}

/// Kotlin answers with null for a call that failed, and with no bytes for one that it clears.
/// A failure that has a code of its own reaches the app with it, and with what the module says about it.
#[cfg(exact_android_open_url)]
#[test]
fn a_failed_call_reaches_the_app() {
    use std::ffi::c_void;
    use std::ptr::null;
    extern "C" {
        fn Java_exact_android_LocalCalls_complete(
            env: *const c_void,
            class: *const c_void,
            session: i64,
            id: i64,
            reply: *const c_void,
            failure: i32,
            now: i64,
        ) -> u8;
    }
    // A `byte[]` is a `Vec` here. The table has the three JNI functions that read one.
    extern "C" fn length(_env: *const c_void, array: &Vec<u8>) -> i32 {
        array.len() as i32
    }
    extern "C" fn elements(_env: *const c_void, array: &Vec<u8>, _copied: *const u8) -> *const u8 {
        array.as_ptr()
    }
    extern "C" fn release(_env: *const c_void, _array: &Vec<u8>, _data: *const u8, _mode: i32) {}
    let mut functions = [null::<c_void>(); 193];
    functions[171] = length as *const c_void;
    functions[184] = elements as *const c_void;
    functions[192] = release as *const c_void;
    let table = functions.as_ptr();
    let env = (&raw const table).cast::<c_void>();
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/native-calls-demo/app.contract");
    let greeting = r#"text (greeting ?? "Waiting")"#;
    let problem = r#"text (match failure(greeting) { case some(f) => `${f.code}: ${f.message}`, case none => "none" }) testId="problem""#;
    let text = std::fs::read_to_string(&source).unwrap();
    assert!(text.contains(greeting));
    let plan = contract::compile_path_source(&source, &text.replace(greeting, problem)).unwrap();
    let generic = "error: Android module operation failed";
    for (failure, reply, shown) in [
        (0, None, generic),
        (1, None, "targetGone: View command target is gone"),
        (2, None, "TooLarge: The call is too large for Android to pass on"),
        (3, None, "PermissionDenied: The app has no permission for this call. The person can allow it in Settings"),
        (4, Some("Unavailable Try the café later"), "Unavailable: Try the café later"),
        (4, Some("Busy "), "Busy: Android module operation failed"),
        (4, None, generic),
    ] {
        let inset = SafeAreaInsets::default();
        let mut session =
            Session::boot(&plan.encode(), 77, viewport(), inset, FixedMeasure).unwrap();
        let mut mirror = Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let open = mirror.by_test_id("open").unwrap();
        assert!(session.press(mirror.revision, open, mirror.nodes[&open].generation, 10));
        let frame = session.take_local_calls();
        let ticket = i64::from_le_bytes(frame[4..12].try_into().unwrap());
        let handle = &raw mut session as i64;
        let none = null();
        let reply = reply.map(|text| text.as_bytes().to_vec());
        let array = reply.as_ref().map_or(none, |bytes| (&raw const *bytes).cast());
        // SAFETY: the handle is a live session, and `env` has the functions that read `array`.
        let accepted = unsafe {
            Java_exact_android_LocalCalls_complete(env, none, handle, ticket, array, failure, 20)
        };
        assert_eq!(accepted, 1);
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let problem = mirror.by_test_id("problem").unwrap();
        assert_eq!(mirror.nodes[&problem].text, shown);
    }
}

#[cfg(feature = "app-modules")]
#[test]
fn an_answer_makes_room_for_the_next_of_some_thousand_calls() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/native-calls-demo/app.contract");
    let source = r#"use read from "local/counter"
component App:
  mutation answer as shape string parallel
  state n = 0
  action count:
    send answer = read(label="next")
    n = n + 1
  view:
    column:
      button "Read" press=count testId="count"
      text `Read ${n}` testId="reads"
"#;
    let plan = contract::compile_path_source(&path, source).unwrap();
    let inset = SafeAreaInsets::default();
    let mut session = Session::boot(&plan.encode(), 79, viewport(), inset, FixedMeasure).unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let count = mirror.by_test_id("count").unwrap();
    let answer = exact_plan::Value::from("done").to_bytes();
    let mut waiting = std::collections::VecDeque::new();
    for n in 0..3064 {
        if n >= 64 {
            let ticket = waiting.pop_front().unwrap();
            assert!(session.complete_local_call(ticket, Some(answer.clone()), n));
        }
        assert!(session.press(mirror.revision, count, mirror.nodes[&count].generation, n));
        let call = session.take_local_calls();
        waiting.push_back(u64::from_le_bytes(call[4..12].try_into().unwrap()));
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    }
    let reads = mirror.by_test_id("reads").unwrap();
    assert_eq!(mirror.nodes[&reads].text, "Read 3064");
    assert!(!session.press(
        mirror.revision,
        count,
        mirror.nodes[&count].generation,
        3064
    ));
}

#[cfg(feature = "app-modules")]
#[test]
fn a_second_reader_takes_the_latest_sample_and_starts_no_call() {
    use super::wire::local_call;
    use exact_plan::{builder::PlanBuilder, SourcesId, Value};

    let source = r#"
component App:
  state open = true
  state joined = false
  resource first = weight() when open as shape string else empty()
  resource second = weight() when joined as shape string else empty()
  action join:
    joined = true
  action close:
    open = false
  view:
    column:
      text `${first} and ${second}` testId="both"
      button "Join" press=join testId="join"
      button "Close" press=close testId="close"
"#;
    let mut plan = PlanBuilder::from_plan(contract::compile(source).unwrap());
    let stream = r#"{"stream":{"kind":"latest-value"}}"#;
    let name = ("scale", "local/scale");
    plan.module(SourcesId(0), name, "weight", false, true, "", "", stream);
    let plan = plan.finish().unwrap();
    let inset = SafeAreaInsets::default();
    let mut session = Session::boot(&plan.encode(), 78, viewport(), inset, FixedMeasure).unwrap();
    let mut mirror = Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let (ticket, _) = local_call(
        &session.take_local_calls(),
        "local/scale",
        "weight",
        Value::list(vec![]),
    );
    // The reader that opened the call leaves after the second sample. The other keeps the call.
    for (sequence, value, landed, press, shown) in [
        (1, "heavy", "heavy and ", "join", "heavy and heavy"),
        (2, "light", "light and light", "close", " and light"),
    ] {
        let bytes = Value::str(value).to_bytes();
        let verdict = session.publish_local_sample(ticket, sequence, &bytes, 10);
        assert_eq!(verdict, Some(Verdict::Accepted));
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let both = mirror.by_test_id("both").unwrap();
        assert_eq!(mirror.nodes[&both].text, landed);
        let button = mirror.by_test_id(press).unwrap();
        let generation = mirror.nodes[&button].generation;
        assert!(session.press(mirror.revision, button, generation, 11));
        assert!(session.take_local_calls().is_empty());
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let both = mirror.by_test_id("both").unwrap();
        assert_eq!(mirror.nodes[&both].text, shown);
    }
    let bytes = Value::str("gone").to_bytes();
    let verdict = session.publish_local_sample(ticket, 3, &bytes, 12);
    assert_eq!(verdict, Some(Verdict::Accepted));
}

/// A press that replaces its button with a spinner does not leave the screen. Removing the
/// panel around both does.
#[cfg(feature = "app-modules")]
#[test]
fn a_call_reports_the_screen_that_asked_going_away() {
    use exact_plan::{builder::PlanBuilder, SourcesId, Value};

    let source = r#"
component App:
  state asked = false
  state shown = true
  mutation passed as shape string
  action ask:
    asked = true
    send passed = prompt()
  action leave:
    shown = false
  view:
    column:
      if shown:
        column testId="panel":
          if asked:
            text "Waiting"
          else:
            button "Ask" press=ask testId="ask"
      button "Leave" press=leave testId="leave"
      text (passed ?? "nothing") testId="passed"
"#;
    let mut plan = PlanBuilder::from_plan(contract::compile(source).unwrap());
    let name = ("guard", "local/guard");
    plan.module(SourcesId(0), name, "prompt", false, false, "", "", "");
    let plan = plan.finish().unwrap().encode();
    for reply in [vec![], Value::from("late").to_bytes()] {
        let inset = SafeAreaInsets::default();
        let mut session = Session::boot(&plan, 79, viewport(), inset, FixedMeasure).unwrap();
        let mut mirror = Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let mut press = |session: &mut Session, id: &str, now: u64| {
            let node = mirror.by_test_id(id).unwrap();
            let generation = mirror.nodes[&node].generation;
            assert!(session.press(mirror.revision, node, generation, now));
            mirror.apply(&session.take_and_acknowledge_delta().unwrap());
            session.take_local_calls()
        };
        let frame = press(&mut session, "ask", 10);
        let ticket = u64::from_le_bytes(frame[4..12].try_into().unwrap());
        assert!(
            session.take_local_calls().is_empty(),
            "a spinner ended the call"
        );
        let mut gone = 16u32.to_le_bytes().to_vec();
        gone.extend_from_slice(&(-(ticket as i64)).to_le_bytes());
        gone.extend_from_slice(&1u64.to_le_bytes());
        assert_eq!(press(&mut session, "leave", 20), gone);
        assert!(session.take_local_calls().is_empty(), "told twice");
        // The host clears a call that presents. Any other call still has its answer.
        let clears = reply.is_empty();
        assert!(session.complete_local_call(ticket, Some(reply), 30));
        if let Some(delta) = session.take_and_acknowledge_delta() {
            mirror.apply(&delta);
        }
        let passed = mirror.by_test_id("passed").unwrap();
        let expected = if clears { "nothing" } else { "late" };
        assert_eq!(mirror.nodes[&passed].text, expected);
    }
}
