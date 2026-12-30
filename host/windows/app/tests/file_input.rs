//! Drive the painted page and replace only the system dialog (LLP 1069.002).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{files::Files, tree::Kind, Display, Held, Input};
use exact_windows_app::Standard;
use std::{path::PathBuf, sync::mpsc, time::Duration};
use support::*;

const PAGE: &str = r#"component Import:
  state photos = true
  state log = ""
  state paths = ""
  action toggle:
    photos = !photos
  action received(files: Picked[]):
    log = log + " input " + files.map(f => f.name).join("+")
  action picked(files: Picked[]):
    log = log + " change " + files.map(f => f.name + ":" + f.type + ":" + f.size.toString() + ":" + f.relativePath).join("+")
    paths = files.map(f => f.path).join("|")
  action cancelled:
    log = log + " cancel"
  action failed(message: string):
    log = log + " " + message
  view:
    column:
      input type="file" accept=(photos ? "image/*" : ".csv, text/csv") multiple input=received change=picked cancel=cancelled error=failed aria-label="Choose files" testId="files"
      button "Switch kind" press=toggle testId="switch"
      text log testId="log"
      text paths testId="paths"
"#;

fn answer(
    files: &mut Files,
    page: &mut Display<Standard>,
    choose: impl FnOnce(&str, &[(&str, &str)], bool) -> std::io::Result<Vec<PathBuf>>,
) {
    let dialog = files
        .take(&mut page.host)
        .expect("the press opened a picker")
        .unwrap();
    let (tx, rx) = mpsc::channel();
    dialog.show(choose, move || tx.send(()).unwrap());
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(!files.finish(&mut page.host).unwrap(), "unexpected alert");
    show(page);
}

#[test]
fn file_button_reads_each_filter_and_delivers_one_selection_or_cancel() {
    let mut page = open(PAGE);
    let mut files = Files::default();
    let watch = page.targets().watch();
    show(&mut page);
    let description = || {
        watch
            .tree()
            .items
            .iter()
            .find(|e| e.name == "Choose files" && e.kind == Kind::Button)
            .unwrap()
            .description
            .clone()
    };
    assert_eq!(description(), "");
    click(&mut page, "files");
    answer(&mut files, &mut page, |title, filters, multiple| {
        assert_eq!(title, "Choose files");
        assert!(multiple);
        assert_eq!(filters[0].0, "Matching files");
        let pictures: Vec<_> = filters[0].1.split(';').collect();
        assert!(pictures.contains(&"*.jpg") && pictures.contains(&"*.png"));
        assert!(!pictures.contains(&"*.csv"));
        assert_eq!(filters[1], ("All files", "*.*"));
        Ok(vec![])
    });
    assert_eq!(page.host.text("log").unwrap(), " cancel");

    click(&mut page, "switch");
    let root = tempfile::tempdir().unwrap();
    let first = root.path().join("été.csv");
    let second = root.path().join("two.CSV");
    std::fs::write(&first, "abc").unwrap();
    click(&mut page, "files");
    answer(&mut files, &mut page, |_, filters, _| {
        assert_eq!(filters, [("Matching files", "*.csv"), ("All files", "*.*")]);
        Ok(vec![first.clone(), second.clone()])
    });
    assert_eq!(page.host.text("log").unwrap(), " cancel copy-failed");
    std::fs::write(&second, "xyz12").unwrap();
    click(&mut page, "files");
    answer(&mut files, &mut page, |_, _, _| Ok(vec![first, second]));
    let log =
        " cancel copy-failed input été.csv+two.CSV change été.csv:text/csv:3:+two.CSV:text/csv:5:";
    assert_eq!(page.host.text("log").unwrap(), log);
    let paths = page.host.text("paths").unwrap();
    let (a, b) = paths.split_once('|').unwrap();
    assert_ne!(a, b);
    assert!([a, b].iter().all(|p| p.starts_with("app:/tmp/picked/")));
    click(&mut page, "files");
    answer(&mut files, &mut page, |_, _, _| Ok(vec![]));
    assert_eq!(page.host.text("log").unwrap(), format!("{log} cancel"));
    assert_eq!(page.host.text("paths").unwrap(), paths);
    assert_eq!(description(), "2 files selected");
    assert_eq!(
        page.host.field_text(page.host.find("files").unwrap()),
        "2 files selected"
    );
}

#[test]
fn a_file_chosen_after_replacement_never_reaches_the_new_button() {
    let source = PAGE
        .replace(
            "      input type=\"file\"",
            "      if photos:\n        input type=\"file\"",
        )
        .replace(" multiple input=", " input=");
    let mut page = open(&source);
    let mut files = Files::default();
    for key in ["Tab", "Enter"] {
        send(&mut page, Input::Stroke(key, Held::default(), false));
    }
    let dialog = files.take(&mut page.host).unwrap().unwrap();
    click(&mut page, "files");
    assert!(files.take(&mut page.host).unwrap().is_err());
    click(&mut page, "switch");
    assert!(page.host.find("files").is_none());
    click(&mut page, "switch");
    assert!(page.host.find("files").is_some());
    let (tx, rx) = mpsc::channel();
    dialog.show(
        |_, _, multiple| {
            assert!(!multiple);
            Ok(vec![
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")
            ])
        },
        move || tx.send(()).unwrap(),
    );
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(!files.finish(&mut page.host).unwrap());
    assert_eq!(page.host.root_string("log"), Some(""));
}

#[test]
fn a_single_file_button_reports_an_unhandled_failure_and_keeps_its_title() {
    let mut page = open(
        r#"component App:
  view:
    column:
      input type="file" aria-label="Import" aria-describedby="hint" testId="files"
      text "Plain text" id="hint"
"#,
    );
    let mut files = Files::default();
    let root = tempfile::tempdir().unwrap();
    let watch = page.targets().watch();
    let path = root.path().join("note.txt");
    std::fs::write(&path, "one").unwrap();
    click(&mut page, "files");
    answer(&mut files, &mut page, |_, filters, multiple| {
        assert_eq!(filters, [("All files", "*.*")]);
        assert!(!multiple);
        Ok(vec![path.clone()])
    });
    click(&mut page, "files");
    let dialog = files.take(&mut page.host).unwrap().unwrap();
    dialog.show(|_, _, _| Ok(vec![path.clone(), path]), || {});
    assert!(files.finish(&mut page.host).unwrap());
    assert!(!files.finish(&mut page.host).unwrap());
    let tree = watch.tree();
    let button = tree.items.iter().find(|e| e.name == "Import").unwrap();
    assert_eq!(button.description, "note.txt Plain text");
    assert_eq!(
        page.host.field_text(page.host.find("files").unwrap()),
        "note.txt"
    );
}

#[test]
fn a_file_button_takes_its_shortcut_and_keeps_enter_and_space_when_focused() {
    let mut page = open(
        r#"component App:
  state wrong = false
  action other:
    wrong = true
  view:
    column:
      input type="file" aria-label="Open" aria-keyshortcuts="F6" testId="files"
      button "Other" aria-keyshortcuts="Enter Space" press=other
"#,
    );
    let node = page.host.find("files").unwrap();
    let opened = ["F6", "Tab", "Enter", " "].map(|key| {
        send(&mut page, Input::Stroke(key, Held::default(), false));
        page.host.take_opened()
    });
    assert_eq!(opened, [Some(node), None, Some(node), Some(node)]);
}

#[test]
fn a_replacement_does_not_inherit_the_file_name() {
    let mut page = open(
        r#"component App:
  state name = "First"
  action swap:
    name = "Second"
  view:
    column:
      input type="file" id=name aria-label=name testId="files"
      button "Replace" press=swap testId="swap"
"#,
    );
    let watch = page.targets().watch();
    show(&mut page);
    let node = page.host.find("files").unwrap();
    let mut files = Files::default();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    click(&mut page, "files");
    answer(&mut files, &mut page, |_, _, _| Ok(vec![path]));
    assert_eq!(page.host.field_text(node), "Cargo.toml");
    click(&mut page, "files");
    let dialog = files.take(&mut page.host).unwrap().unwrap();
    click(&mut page, "swap");
    dialog.show(|_, _, _| Err(std::io::ErrorKind::NotFound.into()), || {});
    assert!(
        !files.finish(&mut page.host).unwrap(),
        "the previous button's error must be silent"
    );
    assert_eq!(page.host.find("files"), Some(node));
    assert_eq!(page.host.find("Second"), Some(node));
    assert_eq!(page.host.field_text(node), "");
    let tree = watch.tree();
    assert_eq!(
        tree.items
            .iter()
            .find(|e| e.name == "Second")
            .unwrap()
            .description,
        ""
    );
}
