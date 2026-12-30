//! A connected feed whose search field belongs to one tab (LLP 1197 D1, D2).
#![cfg(all(feature = "reads", feature = "fields"))]

use exact_windows::{field::Face, Display, Input, Preview, Program};
use exact_windows_editor::Document;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

const FEED: &str = include_str!("feed.contract");
const ORIGIN: &str = "http://127.0.0.1:1";
const POSTS: &str = r#"[{"id":"a","title":"Tea"},{"id":"b","title":"Fern"}]"#;

/// The same field in an ordinary branch, with no tab router.
const BRANCH: &str = r#"component App:
  state open = false
  state query = ""
  action update(value: string):
    query = value
  action toggle:
    open = !open
  view:
    column:
      if open:
        column:
          input value=query input=update aria-label="Search" maxlength=20 height=36 testId="query"
      button "Search" press=toggle testId="toggle" height=32
"#;

fn open(source: &str) -> Result<Display<Preview>, String> {
    let plan = contract::compile(source).map_err(|e| e.message.clone())?;
    Display::with_calls(plan, Preview, (360, 240), 96, || {})
}

fn show(app: &mut Display<Preview>, input: Input) {
    assert!(app.dispatch(input, |frame, _| Ok(frame)).unwrap());
}

fn press(app: &mut Display<Preview>, id: &str) {
    let node = app.host.find(id).unwrap_or_else(|| panic!("no {id}"));
    app.host.press(node).unwrap();
    show(app, Input::Tick);
}

fn draft(app: &Display<Preview>) -> (Face, u64) {
    app.input_face().expect("the field is on screen")
}

#[test]
fn seeded_a_declared_read_loads_as_the_window_opens() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut peer, _) = listener.accept().unwrap();
        let mut lines = BufReader::new(&peer).lines().map(Result::unwrap);
        let first = lines.next().unwrap();
        let token = lines.take_while(|line| !line.is_empty()).find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("authorization")
                .then(|| value.trim().to_owned())
        });
        write!(
            peer,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{POSTS}",
            POSTS.len()
        )
        .unwrap();
        (first, token)
    });
    let (wake, woken) = mpsc::channel();
    let source = FEED.replace(ORIGIN, &origin).replace(
        "/posts/{kind}\"",
        "/posts/{kind}\"\n  header \"Authorization\" \"Bearer t\"",
    );
    let plan = contract::compile(&source).unwrap();
    let mut app = Display::with_calls(plan, Preview, (360, 240), 96, move || {
        let _ = wake.send(());
    })
    .unwrap();
    show(&mut app, Input::Expose);
    while app.host.find("a").is_none() {
        woken
            .recv_timeout(Duration::from_secs(10))
            .expect("the reply did not wake the window");
        show(&mut app, Input::Tick);
    }
    assert!(app.host.find("b").is_some());
    let (first, token) = server.join().unwrap();
    assert_eq!(first, "GET /posts/latest HTTP/1.1");
    assert_eq!(token.as_deref(), Some("Bearer t"));
}

#[test]
fn seeded_only_plain_reads_over_https_or_numeric_loopback_are_admitted() {
    let admit = |source: &str| Program::admit(contract::compile(source).unwrap(), "/").map(|_| ());
    let labels = FEED
        .lines()
        .filter(|line| !line.contains("input value"))
        .collect::<Vec<_>>()
        .join("\n");
    admit(&labels).unwrap();
    admit(&labels.replace(ORIGIN, "https://feed.example")).unwrap();
    let named = labels.replace(
        "/posts/{kind}\"",
        "/posts/{kind}\"\n  header \"X-Exact-Loopback-Client\" \"feed\"",
    );
    admit(&named).unwrap();
    let keyed = |value: &str| {
        let header = format!("/posts/{{kind}}\"\n  header \"X-Key\" \"{value}\"");
        labels.replace("/posts/{kind}\"", &header)
    };
    admit(&keyed("k")).unwrap();
    for source in [
        labels.replace(ORIGIN, "http://feed.example"),
        labels.replace(ORIGIN, "http://localhost:80"),
        keyed("{secret:key}"),
        named.replace(ORIGIN, "https://feed.example"),
    ] {
        let why = admit(&source).expect_err("admitted an unsupported read");
        assert!(why.contains("GET over HTTPS"), "{why}");
    }
}

#[test]
fn seeded_a_field_follows_its_tab_and_keeps_the_draft() {
    let mut app = open(FEED).unwrap();
    show(&mut app, Input::Expose);
    assert!(app.input_face().is_none());

    press(&mut app, "tab-search");
    let (face, frame) = draft(&app);
    assert_eq!(&*face.initial, "");
    let mut first = Document::new(face.field, frame, "").unwrap();
    let edit = first.replace(0..0, "Te").unwrap().unwrap();
    let late = first.replace(2..2, "a").unwrap().unwrap();
    let targets = app.targets();
    app.deliver(targets.edit(edit), |f, _| Ok(f)).unwrap();
    assert_eq!(app.host.field_text(face.field.node), "Te");

    press(&mut app, "tab-latest");
    assert!(app.input_face().is_none());
    // The retired editor's queued edit has nowhere to go, now or after a return.
    app.deliver(targets.edit(late.clone()), |f, _| Ok(f))
        .unwrap();
    press(&mut app, "tab-search");
    app.deliver(targets.edit(late), |f, _| Ok(f)).unwrap();
    let (again, frame) = draft(&app);
    assert_eq!(&*again.initial, "Te");
    assert_eq!(app.host.field_text(again.field.node), "Te");

    // The new editor counts its own revisions from one.
    let mut second = Document::new(again.field, frame, &again.initial).unwrap();
    let edit = second.replace(2..2, "am").unwrap().unwrap();
    app.deliver(targets.edit(edit), |f, _| Ok(f)).unwrap();
    assert_eq!(app.host.field_text(again.field.node), "Team");
}

#[test]
fn seeded_a_branch_checks_its_hidden_field_before_the_window_opens() {
    let mut app = open(BRANCH).unwrap();
    show(&mut app, Input::Expose);
    press(&mut app, "toggle");
    assert_eq!(draft(&app).0.max_length, Some(20));
    let mut app = open(&BRANCH.replace(" maxlength=20", "")).unwrap();
    show(&mut app, Input::Expose);
    press(&mut app, "toggle");
    assert_eq!(draft(&app).0.max_length, Some(4096));
    for (invalid, reason) in [
        (
            BRANCH.replace("maxlength=20", "maxlength=5000"),
            "maxlength",
        ),
        (BRANCH.replace(" aria-label=\"Search\"", ""), "aria-label"),
        (
            BRANCH.replace(
                "        column:\n          input",
                "        scroll height=100:\n          input",
            ),
            "scrolling",
        ),
    ] {
        let why = open(&invalid).err().unwrap_or_else(|| panic!("{invalid}"));
        assert!(why.contains(reason), "{reason}: {why}");
    }
}

#[test]
fn seeded_two_copies_of_one_field_cannot_share_the_window() {
    let twice = BRANCH.replace("if open:", "for row in (open ? [1, 2] : [1]) key=`${row}`:");
    let mut app = open(&twice).unwrap();
    show(&mut app, Input::Expose);
    app.host.press(app.host.find("toggle").unwrap()).unwrap();
    let why = app.dispatch(Input::Tick, |f, _| Ok(f)).err().unwrap();
    assert!(why.contains("too many visible inputs"), "{why}");
}

/// Each instance of a component has its own state, so a closed branch drops the draft.
#[test]
fn seeded_a_component_can_own_the_field_and_its_state() {
    let source = r#"routes nav:
  tab latest "/"
  tab search "/search"

component App:
  state open = true
  action pick(name: string):
    nav = select(nav, name)
  action toggle:
    open = !open
  view:
    column:
      for t in nav.tabs key=t.name:
        column:
          if t.name == "search" && open:
            Search()
      button "Latest" press=pick("latest") testId="tab-latest" height=32
      button "Search" press=pick("search") testId="tab-search" height=32
      button "Toggle" press=toggle testId="toggle" height=32

component Search:
  state query = ""
  action update(value: string):
    query = value
  view:
    column:
      input value=query input=update aria-label="Search" maxlength=20 height=36 testId="query"
      text query testId="echo"
"#;
    let mut app = open(source).unwrap();
    show(&mut app, Input::Expose);
    press(&mut app, "tab-search");
    let (face, frame) = draft(&app);
    let mut text = Document::new(face.field, frame, "").unwrap();
    let edit = text.replace(0..0, "Tea").unwrap().unwrap();
    let targets = app.targets();
    app.deliver(targets.edit(edit), |f, _| Ok(f)).unwrap();
    assert_eq!(app.host.text("echo").as_deref(), Some("Tea"));
    press(&mut app, "toggle");
    assert!(app.input_face().is_none());
    press(&mut app, "toggle");
    assert_eq!(&*draft(&app).0.initial, "");
}

/// Hiding with `display` keeps the node, so only the frame tells its two editors apart.
#[test]
fn seeded_an_edit_from_before_a_hide_cannot_reach_the_next_editor() {
    let source = BRANCH.replace("if open:", "column display=(open ? \"flex\" : \"none\"):");
    let mut app = open(&source).unwrap();
    show(&mut app, Input::Expose);
    press(&mut app, "toggle");
    let (face, frame) = draft(&app);
    let mut text = Document::new(face.field, frame, "").unwrap();
    let late = text.replace(0..0, "late").unwrap().unwrap();
    press(&mut app, "toggle");
    assert!(app.input_face().is_none());
    press(&mut app, "toggle");
    let (again, _) = draft(&app);
    assert_eq!(again.field, face.field);
    let targets = app.targets();
    app.deliver(targets.edit(late), |f, _| Ok(f)).unwrap();
    assert_eq!(app.host.field_text(face.field.node), "");
}
