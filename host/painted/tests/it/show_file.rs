//! `showFile(path, title=)` (LLP 1069.012, expo/exact#2221) on the painted host:
//! Linux refuses `unavailable`, Android shell emits `Request::ShowFile` on the wire
//! and journals answers, desktop carriers hook `set_file_viewer`, and agent mode holds
//! for `tap @t closed`.

use exact_painted::{presenter::PainterChoice, Presenter};
use exact_plan::Value;
use exact_runner::{DataError, DataSource};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Default)]
struct ReadGrant;

impl DataSource for ReadGrant {
    fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(name.into()))
    }
    fn grants(&self) -> &str {
        "fs.read app:/cache\n"
    }
}

const APP: &str = r#"component App
  action open
    showFile("app:/cache/plan.pdf", title="Plan.pdf")
  view
    button press=open testId="open"
      text "Open"
"#;

fn boot() -> Presenter<ReadGrant> {
    let (p, error) = Presenter::boot_with(
        &contract::compile(APP).unwrap().encode(),
        ReadGrant,
        (400.0, 600.0),
        1.,
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/caltrain")),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    p
}

fn press_open(p: &mut Presenter<ReadGrant>) {
    let key = p.host().kernel().find_by_test_id("open")[0];
    let id = p.host().kernel().node_by_key(key).unwrap().id;
    p.tap(id).unwrap();
    p.run_commands(|| ReadGrant);
}

#[test]
fn linux_refuses_unavailable_and_desktop_viewer_handles_show_file() {
    // Plain Linux host (no shell, no file viewer): refused unavailable.
    let mut linux = boot();
    press_open(&mut linux);
    let logs = exact_runner::agent::logs(linux.host().runner(), 0);
    assert!(logs.contains("showFile: refused: unavailable"), "{logs}");

    // Desktop carrier (e.g., Windows) with `set_file_viewer`: invokes viewer and journals outcome.
    let mut win = boot();
    let seen: Rc<RefCell<Vec<(String, String)>>> = Rc::default();
    let seen_cb = seen.clone();
    win.set_file_viewer(move |path, title, _roots, grants| {
        assert!(grants.contains("fs.read app:/cache"), "{grants}");
        seen_cb
            .borrow_mut()
            .push((path.to_string(), title.to_string()));
        Ok(())
    });
    press_open(&mut win);
    assert_eq!(
        *seen.borrow(),
        vec![("app:/cache/plan.pdf".to_string(), "Plan.pdf".to_string())]
    );
    let logs = exact_runner::agent::logs(win.host().runner(), 0);
    assert!(logs.contains("showFile: opened"), "{logs}");

    // Viewer error is journaled as refusal.
    win.set_file_viewer(|_, _, _, _| Err("blocked extension".into()));
    press_open(&mut win);
    let logs = exact_runner::agent::logs(win.host().runner(), 0);
    assert!(
        logs.contains("showFile: refused: blocked extension"),
        "{logs}"
    );
}

#[test]
fn android_shell_queues_request_and_journals_answer() {
    let mut android = boot();
    android.serve_requests();
    // Drain any initial boot requests.
    let _ = android.take_requests();
    press_open(&mut android);
    let words = android.take_requests().expect("queued showFile request");
    // Wire format: [kind=26, id, body_len, path_str..., title_str...]
    assert!(words.len() >= 3 && words[0] == 26, "words={words:?}");
    let id = words[1] as u32;
    assert!(android.answer_request(id, Some("opened")));
    let logs = exact_runner::agent::logs(android.host().runner(), 0);
    assert!(logs.contains("showFile: opened"), "{logs}");

    // Missing-file or no-app refusal from Android shell.
    press_open(&mut android);
    let words = android.take_requests().expect("second showFile request");
    let id = words[1] as u32;
    assert!(android.answer_request(id, Some("no app can open this file type")));
    let logs = exact_runner::agent::logs(android.host().runner(), 0);
    assert!(
        logs.contains("showFile: refused: no app can open this file type"),
        "{logs}"
    );
}
