//! `showFile(path, title=)` (LLP 1069.012, expo/exact#2221): compiler type checks,
//! bytecode lowering, `Capability::Share` linking, runner `fs.read` & path validation,
//! agent holds (`tap @t closed|cancel`), JSON `exact_command` bridge, and wake refusal.

use crate::source::{boxed, Source};
use exact_kernel::Kernel;
use exact_plan::Value;
use exact_runner::show_file::{arm, Arm, ShowFile};
use exact_runner::uses::{uses, Capability};
use exact_runner::{DataError, DataSource, Event, Runner};

#[derive(Default)]
struct FileGrant;

impl DataSource for FileGrant {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
    fn grants(&self) -> &str {
        "fs.read app:/cache\nfs.read app:/data/allowed\n"
    }
}

const APP: &str = r#"component App
  state maybeTitle = some("Optional Title")
  action openDefault
    showFile("app:/cache/sent/plan.pdf")
  action openTitled
    showFile("app:/cache/sent/plan.pdf", title="Q4 Plan.pdf")
  action openOpt
    showFile("app:/data/allowed/notes.txt", title=maybeTitle)
  action openSecret
    showFile("app:/data/secret/key.txt")
  view
    column
      button press=openDefault testId="open-default"
        text "Default"
      button press=openTitled testId="open-titled"
        text "Titled"
      button press=openOpt testId="open-opt"
        text "Optional"
      button press=openSecret testId="open-secret"
        text "Secret"
"#;

fn boot() -> Runner<Source> {
    let plan = contract::compile(APP).unwrap();
    let plan = contract::bake(plan, boxed(FileGrant)).unwrap();
    Runner::boot(
        plan,
        boxed(FileGrant),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

fn press(r: &mut Runner<Source>, test_id: &str) -> u32 {
    let key = r.kernel().find_by_test_id(test_id)[0];
    let id = r.kernel().node_by_key(key).unwrap().id;
    r.dispatch(id, Event::Press).unwrap();
    id
}

#[test]
fn lowers_path_and_optional_title_with_source_and_links_share_capability() {
    let plan = contract::compile(APP).unwrap();
    assert!(
        uses(&plan).has(Capability::Share),
        "showFile must link Capability::Share"
    );

    let mut r = boot();
    let p1 = press(&mut r, "open-default");
    let c1 = r.take_commands().pop().unwrap();
    assert_eq!(c1.name, "showFile");
    assert_eq!(
        c1.args,
        vec![Value::str("app:/cache/sent/plan.pdf"), Value::Option(None)]
    );
    assert_eq!(c1.source, Some(p1));

    let p2 = press(&mut r, "open-titled");
    let c2 = r.take_commands().pop().unwrap();
    assert_eq!(
        c2.args,
        vec![
            Value::str("app:/cache/sent/plan.pdf"),
            Value::str("Q4 Plan.pdf"),
        ]
    );
    assert_eq!(c2.source, Some(p2));

    press(&mut r, "open-opt");
    let c3 = r.take_commands().pop().unwrap();
    assert_eq!(
        c3.args,
        vec![
            Value::str("app:/data/allowed/notes.txt"),
            Value::Option(Some(std::rc::Rc::new(Value::str("Optional Title")))),
        ]
    );
}

#[test]
fn refuses_invalid_compile_time_arguments() {
    let cases = [
        ("missing path", "showFile()"),
        ("extra positional", r#"showFile("app:/cache/a.pdf", "A")"#),
        ("unknown named", r#"showFile("app:/cache/a.pdf", name="A")"#),
        (
            "duplicate title",
            r#"showFile("app:/cache/a.pdf", title="A", title="B")"#,
        ),
        ("non-string path", "showFile(123)"),
        (
            "non-string title",
            r#"showFile("app:/cache/a.pdf", title=42)"#,
        ),
    ];
    for (label, call) in cases {
        let src = format!("component App\n  action go\n    {call}\n  view\n    button press=go\n      text \"go\"\n");
        let err = contract::compile(&src).expect_err(&format!("{label} must fail"));
        assert_eq!(
            err.id, "type-show-file-argument",
            "{label}: {}",
            err.message
        );
    }
}

#[test]
fn runner_arm_and_agent_hold_enforce_grants_and_journal_outcomes() {
    let mut r = boot();

    // Missing fs.read grant is refused into journal even in agent mode.
    let res = arm(
        &mut r,
        ShowFile::from_args(&[Value::str("app:/data/secret/key.txt"), Value::Option(None)]),
        None,
        true,
        true,
    );
    assert!(matches!(res, Arm::Refused(ref m) if m.contains("fs.read")));

    // Non-app:/ path and traversal are refused.
    assert!(matches!(
        arm(
            &mut r,
            ShowFile::from_args(&[Value::str("/etc/passwd"), Value::Option(None)]),
            None,
            false,
            true,
        ),
        Arm::Refused(_)
    ));
    assert!(matches!(
        arm(
            &mut r,
            ShowFile::from_args(&[Value::str("app:/cache/../secret.txt"), Value::Option(None)]),
            None,
            false,
            true,
        ),
        Arm::Refused(_)
    ));

    // Unavailable host (Linux/Terminal/tvOS) outside agent refuses `unavailable`.
    assert_eq!(
        arm(
            &mut r,
            ShowFile::from_args(&[Value::str("app:/cache/sent/plan.pdf"), Value::Option(None)]),
            None,
            false,
            false,
        ),
        Arm::Refused("unavailable".into())
    );

    // Agent mode holds with basename fallback title and answers `closed` / `cancel`.
    let ticket = match arm(
        &mut r,
        ShowFile::from_args(&[Value::str("app:/cache/sent/plan.pdf"), Value::Option(None)]),
        Some(7),
        true,
        false,
    ) {
        Arm::Held(t) => t,
        other => panic!("expected Held, got {other:?}"),
    };
    let hold = r
        .device_holds()
        .into_iter()
        .find(|h| h.ticket == ticket)
        .expect("hold present");
    assert_eq!(hold.capability, "showFile");
    assert_eq!(
        hold.args,
        r#"{"path":"app:/cache/sent/plan.pdf","title":"plan.pdf","anchor":7}"#
    );

    // `type` is rejected; `tap @t closed` journals `showFile: closed`.
    let (bad, _) = exact_runner::agent::answer(
        &mut r,
        &format!(r#"{{"op":"type","ticket":{ticket},"text":"foo"}}"#),
    )
    .unwrap();
    assert!(bad.contains("error"), "{bad}");

    let (ok, _) = exact_runner::agent::answer(
        &mut r,
        &format!(r#"{{"op":"tap","ticket":{ticket},"choice":"closed"}}"#),
    )
    .unwrap();
    assert!(ok.contains(r#""answered":"closed""#), "{ok}");
    assert!(
        exact_runner::agent::logs(&r, 0).contains("showFile: closed"),
        "logs: {}",
        exact_runner::agent::logs(&r, 0)
    );

    // JSON command bridge (`exact_command`) supports present + agent-present (`--touch platform`).
    let reply = exact_runner::commands::request(
        &mut r,
        r#"{"command":"showFile","path":"app:/cache/sent/plan.pdf","title":"Plan","agent":false}"#,
    );
    assert_eq!(
        reply,
        r#"{"present":true,"path":"app:/cache/sent/plan.pdf","title":"Plan"}"#
    );

    let cancel_reply = exact_runner::commands::request(
        &mut r,
        r#"{"command":"showFile","path":"app:/cache/sent/plan.pdf","agent":true,"present":true}"#,
    );
    assert!(
        cancel_reply.contains(r#""present":true"#) && cancel_reply.contains(r#""ticket":"#),
        "{cancel_reply}"
    );
    let parsed: serde_json::Value = serde_json::from_str(&cancel_reply).unwrap();
    let t2 = parsed["ticket"].as_u64().unwrap();
    let (dismissed, _) = exact_runner::agent::answer(
        &mut r,
        &format!(r#"{{"op":"tap","ticket":{t2},"choice":"cancel"}}"#),
    )
    .unwrap();
    assert!(dismissed.contains(r#""answered":"cancel""#), "{dismissed}");
    assert!(exact_runner::agent::logs(&r, 0).contains("showFile: dismissed"));
}
