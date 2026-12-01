//! A drag out of the app (LLP 1094.000): `draggable` and `dataTransfer=`
//! lower to props the host holds before the gesture (D1, D3), and the runner
//! rewrites a commit's files and `url` to what the host carries, clearing a
//! prop left with nothing and journaling each refusal as the prop is
//! written (D2).

use crate::source::{boxed, Source};
use exact_kernel::{Kernel, PropId};
use exact_plan::Value;
use exact_runner::page::Platform;
use exact_runner::{DataError, DataSource, Event, Runner};
use std::path::Path;

struct Grants(&'static str);

impl DataSource for Grants {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
    fn grants(&self) -> &str {
        self.0
    }
}

fn boot(platform: Platform, grants: &'static str) -> Runner<Source> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../corpus/drag-out.contract");
    boot_source(&std::fs::read_to_string(path).unwrap(), platform, grants)
}

fn boot_source(src: &str, platform: Platform, grants: &'static str) -> Runner<Source> {
    boot_on(src, platform, grants, Kernel::with_monospace())
}

/// A runner with no kernel, as a render on the server boots one (`host/render`).
fn boot_detached(platform: Platform, grants: &'static str) -> Runner<Source> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../corpus/drag-out.contract");
    boot_on(
        &std::fs::read_to_string(path).unwrap(),
        platform,
        grants,
        Kernel::detached(),
    )
}

fn boot_on(src: &str, platform: Platform, grants: &'static str, kernel: Kernel) -> Runner<Source> {
    let plan = contract::compile(src).unwrap();
    let plan = contract::bake(plan, boxed(Grants(grants))).unwrap();
    platform.boot(|| {
        Runner::boot(plan, boxed(Grants(grants)), kernel, Default::default(), "/").unwrap()
    })
}

fn view(r: &Runner<Source>, test_id: &str) -> u32 {
    let key = r.kernel().find_by_test_id(test_id)[0];
    r.kernel().node_by_key(key).unwrap().id
}

/// `(draggable, text, url, files)` of a node, as the host reads them.
fn drag(r: &Runner<Source>, test_id: &str) -> (Option<bool>, String, String, String) {
    let key = r.kernel().find_by_test_id(test_id)[0];
    let props = r.kernel().node_by_key(key).unwrap().props;
    let text = |p| props.str(p).unwrap_or_default().to_string();
    (
        props.bool(PropId::Draggable),
        text(PropId::DataTransferText),
        text(PropId::DataTransferUrl),
        text(PropId::DataTransferFiles),
    )
}

/// The prop a node holds, or none where the runner cleared it.
fn held(r: &Runner<Source>, test_id: &str, prop: PropId) -> Option<String> {
    let key = r.kernel().find_by_test_id(test_id)[0];
    let props = r.kernel().node_by_key(key).unwrap().props;
    props.str(prop).map(str::to_string)
}

/// The journal's drag refusals, without their clock stamps.
fn refusals(r: &Runner<Source>) -> Vec<String> {
    r.journal()
        .filter_map(|l| l.find("drag: refused").map(|at| l[at..].to_string()))
        .collect()
}

#[test]
fn each_argument_binds_its_prop_and_a_bound_draggable_follows_state() {
    let mut r = boot(Platform::Ios, "fs.read app:/data\n");
    let card = drag(&r, "card-1016");
    assert_eq!(
        card,
        (Some(true), "".into(), "".into(), "assets/1016.jpg".into())
    );
    assert_eq!(
        held(&r, "card-1016", PropId::DataTransferNames).as_deref(),
        Some("Mount Fuji.jpg"),
        "named by the card's title, the photo's suffix added (D14)"
    );
    let row = (
        "Mount Fuji".to_string(),
        "https://example.com/landmarks/1016".to_string(),
    );
    assert_eq!(
        drag(&r, "row"),
        (Some(true), row.0.clone(), row.1.clone(), "".into())
    );
    assert_eq!(drag(&r, "export").3, "app:/data/export.pdf");
    r.dispatch(view(&r, "edit"), Event::Press).unwrap();
    assert_eq!(drag(&r, "row"), (Some(false), row.0, row.1, "".into()));
    assert!(refusals(&r).is_empty(), "{:?}", refusals(&r));
    let plan = contract::compile(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../corpus/drag-out.contract"),
        )
        .unwrap(),
    )
    .unwrap();
    let still = contract::compile("component A\n  view\n    text \"a\"\n").unwrap();
    use exact_runner::uses::{uses, Capability};
    assert!(uses(&plan).has(Capability::DragOut) && !uses(&still).has(Capability::DragOut));
}

/// `DataTransfer(…)` has no value of its own (D1): a component that reads a prop in two of its arguments, a
/// collection's photos and their names, binds the prop within each argument, as each is its own binding, and
/// its drag carries both.
#[test]
fn a_component_reading_a_prop_in_two_arguments_drags_both() {
    let src = "component App\n  view\n    Pair(ids=[\"1016\", \"1017\"])\ncomponent Pair\n  props\n    ids: string[]\n  view\n    box testId=\"pair\" draggable=true dataTransfer=DataTransfer(files=ids.map((i) => `assets/${i}.jpg`), names=ids.map((i) => `Landmark ${i}`))\n      text \"Pair\"\n";
    let r = boot_source(src, Platform::Ios, "");
    assert_eq!(drag(&r, "pair").3, "assets/1016.jpg\nassets/1017.jpg");
    assert_eq!(
        held(&r, "pair", PropId::DataTransferNames).as_deref(),
        Some("Landmark 1016.jpg\nLandmark 1017.jpg")
    );
    assert!(refusals(&r).is_empty(), "{:?}", refusals(&r));
}

#[test]
fn the_runner_admits_files_by_the_grants_and_the_host_reach_and_journals_a_refusal_as_it_writes_the_prop(
) {
    // No grant covers the export: refused on every host, the shipped file kept, the emptied prop cleared.
    let mut r = boot(Platform::Macos, "");
    assert_eq!(held(&r, "export", PropId::DataTransferFiles), None);
    assert_eq!(drag(&r, "card-1016").3, "assets/1016.jpg");
    assert_eq!(
        refusals(&r),
        ["drag: refused: app:/data/export.pdf is outside the app's fs.read grants"]
    );
    // A commit that leaves the export's files alone journals nothing again.
    r.dispatch(view(&r, "edit"), Event::Press).unwrap();
    assert_eq!(refusals(&r).len(), 1);
    // The browser cannot read an `app:/` file inside `dragstart`, granted or not.
    let web = boot(Platform::Web, "fs.read app:/data\n");
    assert_eq!(drag(&web, "export").3, "");
    assert_eq!(
        refusals(&web),
        ["drag: refused: app:/data/export.pdf: an app:/ file cannot be dragged on the web"]
    );
    // A render with no kernel builds no prop op, so nothing journals the refusal, and its document carries what a commit admits.
    let mut detached = boot_detached(Platform::Web, "fs.read app:/data\n");
    let doc = detached.document_tree().unwrap();
    let export = doc
        .nodes()
        .iter()
        .find(|n| n.props.str(PropId::TestId) == Some("export"))
        .unwrap();
    assert_eq!(export.props.str(PropId::DataTransferFiles), None);
    assert_eq!(export.props.str(PropId::DataTransferText), Some("Export"));
    assert!(refusals(&detached).is_empty());
    // A host with no drag admits what the rule admits, so `tree` shows the declaration.
    let linux = boot(Platform::Linux, "fs.read app:/data\n");
    assert_eq!(drag(&linux, "export").3, "app:/data/export.pdf");
}

#[test]
fn bound_entries_and_urls_are_refused_by_the_same_rules() {
    // A template of literals is a constant the compiler folds, admitted as a bound value is.
    let src = "component A\n  state files = [\"assets/a.jpg\", \"img/x.jpg\", \"app:/data/../x.pdf\"]\n  state link = \"/card/1\"\n  view\n    column\n      column draggable=true dataTransfer=DataTransfer(files=files, url=link) testId=\"odd\"\n        text \"a\"\n      column draggable=true dataTransfer=DataTransfer(url=`https://${\"example.com\"}/a b`) testId=\"folded\"\n        text \"b\"\n";
    let mut r = boot_source(src, Platform::Ios, "fs.read app:/data\n");
    // A render with no kernel folds the same admitted files and URL into its document.
    let (odd, folded) = (view(&r, "odd"), view(&r, "folded"));
    let doc = r.document_tree().unwrap();
    let odd = &doc.node(odd).unwrap().props;
    assert_eq!(odd.str(PropId::DataTransferFiles), Some("assets/a.jpg"));
    assert_eq!(odd.str(PropId::DataTransferUrl), None);
    assert_eq!(
        doc.node(folded).unwrap().props.str(PropId::DataTransferUrl),
        None
    );
    assert_eq!(
        held(&r, "odd", PropId::DataTransferFiles).as_deref(),
        Some("assets/a.jpg")
    );
    assert_eq!(held(&r, "odd", PropId::DataTransferUrl), None);
    assert_eq!(held(&r, "folded", PropId::DataTransferUrl), None);
    assert_eq!(
        refusals(&r),
        [
            "drag: refused: img/x.jpg is neither a shipped assets/ file nor an app:/ path",
            "drag: refused: app:/data/../x.pdf is not a plain app:/ path",
            "drag: refused: url is not an absolute http: or https: URL: another app cannot open this app's path",
            "drag: refused: url is not an absolute http: or https: URL: it holds a space, a tab, a line break or another control character; write a space as `%20` and remove the rest",
        ]
    );
}

#[test]
fn each_refusal_names_what_to_write_instead() {
    let node = |attrs: &str| {
        format!("component A\n  state n = 0\n  state dx = 0\n  action go\n    n = 1\n  action moved(x: number, y: number)\n    dx = x\n  view\n    column {attrs}\n      text \"a\"\n")
    };
    let refused = |src: &str| contract::compile(src).err().map(|e| (e.id, e.message));
    for (attrs, id, says) in [
        (
            "draggable=true dataTransfer=DataTransfer(title=\"a\")",
            "type-data-transfer",
            "has no argument `title`",
        ),
        (
            "draggable=true dataTransfer=DataTransfer()",
            "type-data-transfer",
            "needs `text=`, `url=` or `files=`",
        ),
        (
            "draggable=true dataTransfer=DataTransfer(files=[])",
            "type-data-transfer",
            "`files=[]` carries nothing",
        ),
        (
            "draggable=true dataTransfer=DataTransfer(url=\"/card/1\")",
            "type-data-transfer",
            "another app cannot open this app's path",
        ),
        (
            "draggable=true dataTransfer=DataTransfer(url=\"https://:443/\")",
            "type-data-transfer",
            "it names no host; write the host after `https://`",
        ),
        (
            "draggable=true dataTransfer=DataTransfer(files=[\"https://example.com/a.jpg\"])",
            "type-data-transfer",
            "a remote image's address goes in `url=`",
        ),
        (
            "draggable=true dataTransfer=\"a\"",
            "type-data-transfer",
            "`dataTransfer` takes",
        ),
        (
            "draggable=true dataTransfer=DataTransfer(files=[(true ? \"assets/a.jpg\" : \"#b\")])",
            "type-data-transfer",
            "a picture of an element is `share`'s",
        ),
        (
            "draggable=true dataTransfer=DataTransfer(text=\"a\") drag=go",
            "lower-handler-later",
            "Exact does not expose a drag's continuous motion at its source",
        ),
        (
            "dragend=go",
            "lower-drag-event-source",
            "`dragend` is heard where a drag begins, on a node that declares `draggable`",
        ),
        (
            "draggable=false dragstart=go",
            "lower-drag-event-source",
            "has `draggable=false`, so it never drags",
        ),
    ] {
        let (got, message) = refused(&node(attrs)).unwrap_or_default();
        assert!(
            got == id && message.contains(says),
            "{attrs}: {got} {message}"
        );
    }
    let input =
        "component A\n  view\n    input draggable=true dataTransfer=DataTransfer(text=\"a\")\n";
    let (id, message) = refused(input).unwrap();
    assert_eq!(id, "lower-attr-tag");
    assert!(
        message.contains("a text field drags its own selected text"),
        "{message}"
    );
    assert!(refused(&node("draggable=false")).is_none());
    // LLP 1094.000 D16: a drag's start and end are heard where it begins, by a literal or a bound `draggable`
    for attrs in [
        "draggable=true dataTransfer=DataTransfer(text=\"a\") dragstart=go dragend=go",
        "draggable=(n == 0) dataTransfer=DataTransfer(text=\"a\") dragstart=go",
    ] {
        assert!(refused(&node(attrs)).is_none(), "{attrs}");
    }
    let field = "component A\n  state n = 0\n  action go\n    n = 1\n  view\n    input draggable=true dataTransfer=DataTransfer(text=\"a\") dragstart=go\n";
    assert_eq!(
        refused(field).unwrap_or_default().0,
        "lower-attr-tag",
        "an ineligible tag is refused as before"
    );
    // `draggable=false` drags nothing, so a gesture beside it claims nothing.
    assert!(refused(&node("draggable=false pan=moved")).is_none());
    let within = |body: &str| format!("component A\n  view\n    {body}\n");
    for (body, id, says) in [
        ("scroll draggable=true dataTransfer=DataTransfer(text=\"a\")\n      text \"a\"", "lower-attr-tag", "a scroller's drags scroll it"),
        ("text\n      text \"a\"\n      image \"assets/a.png\" draggable=true dataTransfer=DataTransfer(text=\"a\")", "lower-attr-tag", "a run of text is part of its paragraph"),
        ("list appearance=\"auto\"\n      section\n        header\n          link href=\"/a\" draggable=true dataTransfer=DataTransfer(text=\"a\")\n            text \"a\"\n        column\n          text \"r\"", "lower-draggable-grouped", "nothing inside them drags out"),
    ] {
        let (got, message) = refused(&within(body)).unwrap_or_default();
        assert!(got == id && message.contains(says), "{body}: {got} {message}");
    }
    // A component is inlined before a grouped list's sections are read: the first component is the root.
    let component = "component A\n  view\n    list appearance=\"auto\"\n      section\n        column\n          Row()\ncomponent Row\n  view\n    link href=\"/a\" draggable=true dataTransfer=DataTransfer(text=\"a\")\n      text \"a\"\n";
    assert_eq!(
        refused(component).unwrap_or_default().0,
        "lower-draggable-grouped"
    );
    assert!(refused(&within("list appearance=\"auto\"\n      section\n        column\n          link href=\"/a\" draggable=false\n            text \"a\"")).is_none());
    // A literal shipped file the app does not ship, checked against its assets.
    let dir = std::env::temp_dir().join(format!("exact-contract-drag-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(dir.join("assets/here.jpg"), b"x").unwrap();
    let files = "draggable=true dataTransfer=DataTransfer(files=[\"assets/here.jpg\", \"assets/gone.jpg\"])";
    std::fs::write(dir.join("app.contract"), node(files)).unwrap();
    let e = contract::compile_path(&dir.join("app.contract")).unwrap_err();
    assert_eq!((e.id.as_str(), e.message.as_str()), ("lower-draggable-unreadable", "`assets/gone.jpg` is not a file this app ships. Name a file under `assets/`, as an `image` would"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// LLP 1077 D20: a lift's outline is `auto` or a clip path's shape, and nothing shapes a lift where the
/// platform's cell or a paragraph's lines lift instead (LLP 1094.000 D4).
#[test]
fn a_lift_shape_is_refused_by_name_and_where_nothing_lifts_by_it() {
    let refused = |src: &str| contract::compile(src).err().map(|e| (e.id, e.message));
    let within = |body: &str| format!("component A\n  view\n    {body}\n");
    let shaped = "column -exact-lift-shape=\"inset(-12px round 20px)\" -exact-lift-background=\"transparent\" draggable=true dataTransfer=DataTransfer(text=\"a\")\n      text \"a\"";
    assert!(refused(&within(shaped)).is_none());
    for (value, says) in [
        ("none", "a lift always has an outline"),
        ("url(#clip)", "names an SVG clip path"),
        ("square", "expected auto, or one of `clip-path`'s shapes"),
    ] {
        let (got, message) = refused(&within(&format!(
            "column -exact-lift-shape=\"{value}\"\n      text \"a\""
        )))
        .unwrap_or_default();
        assert!(message.contains(says), "{value}: {got} {message}");
    }
    let section = |row: &str| {
        format!("list appearance=\"auto\"\n      section\n        column\n          {row}\n            text \"r\"")
    };
    for body in [
        section("column -exact-lift-shape=\"inset(-8px)\""),
        section("column -exact-lift-background=\"red\""),
    ] {
        assert_eq!(
            refused(&within(&body)).unwrap_or_default().0,
            "lower-lift-grouped",
            "{body}"
        );
    }
    let classed = format!(
        "style Lifted\n  -exact-lift-shape=\"inset(-8px round 12px)\"\n\n{}",
        within(&section("column class=Lifted"))
    );
    let (got, message) = refused(&classed).unwrap_or_default();
    assert!(
        got == "lower-lift-grouped" && message.contains("the platform's own cells"),
        "a class that sets it is refused too: {got} {message}"
    );
    let run = within("text\n      text \"a\"\n      text \"b\" -exact-lift-shape=\"inset(-4px)\"");
    let (got, message) = refused(&run).unwrap_or_default();
    assert!(
        got == "lower-attr-tag" && message.contains("a run lifts by its lines"),
        "{got} {message}"
    );
}

#[test]
fn expect_drag_reads_each_form_and_names_them_when_it_cannot() {
    let src = "test \"drag\"\n  expect drag \"card\" has \"image/jpeg\" name \"1016-thumb.jpg\"\n  expect drag \"row\" has \"text/plain\" == \"Mount Fuji\"\n  expect drag \"card\" missing \"text/plain\"\n  expect drag \"off\" none\n";
    let json = contract::tests_json(&contract::tests(src).unwrap());
    for want in [
        r#"{"op":"expect-drag","target":"card","present":true,"kind":"image/jpeg","name":"1016-thumb.jpg","line":2}"#,
        r#"{"op":"expect-drag","target":"row","present":true,"kind":"text/plain","value":"Mount Fuji","line":3}"#,
        r#"{"op":"expect-drag","target":"card","present":false,"kind":"text/plain","line":4}"#,
        r#"{"op":"expect-drag","target":"off","present":false,"line":5}"#,
    ] {
        assert!(json.contains(want), "{want}\n{json}");
    }
    for (bad, id) in [
        ("\"card\"", "syntax-expected-step"),
        ("\"card\" carries \"text/plain\"", "syntax-expected-step"),
        ("card none", "syntax-expected-string"),
    ] {
        let error = contract::tests(&format!("test \"drag\"\n  expect drag {bad}\n")).unwrap_err();
        assert_eq!(error.id, id, "{bad}");
    }
    // `missing` takes no value: what follows is not a step.
    assert!(contract::tests(
        "test \"drag\"\n  expect drag \"card\" missing \"text/plain\" == \"a\"\n"
    )
    .is_err());
}

#[test]
fn scroll_into_view_commits_admit_drag_data_on_action_and_materialized_rows() {
    let src = r#"component App
  state badUrl = "https://example.com/ok"
  state badFiles = ["assets/ok.jpg"]
  state items = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35]
  action poisonAndSeek
    badUrl = "javascript:alert(1)"
    badFiles = ["Info.plist", "app:/secret/key.txt"]
    scrollIntoView("feed", 30, block="start")
  view
    column height=400 width=300
      column draggable=true dataTransfer=DataTransfer(url=badUrl, files=badFiles) testId="outside"
        text "outside"
      list id="feed" virtualized=true height=200 width=300 estimated-item-height=50 testId="feed"
        for i in items key=i
          column height=50 draggable=true dataTransfer=DataTransfer(url=(i >= 30 ? "file:///etc/passwd" : "https://example.com/ok"), files=(i >= 30 ? ["Info.plist", "assets/ok.jpg"] : ["assets/ok.jpg"])) testId=`row-${i}`
            text `${i}`
"#;
    let mut r = boot_source(src, Platform::Macos, "");
    assert_eq!(
        held(&r, "outside", PropId::DataTransferUrl).as_deref(),
        Some("https://example.com/ok")
    );
    r.act("poisonAndSeek", vec![]).unwrap();
    assert_eq!(held(&r, "outside", PropId::DataTransferUrl), None);
    assert_eq!(held(&r, "outside", PropId::DataTransferFiles), None);
    assert_eq!(held(&r, "row-30", PropId::DataTransferUrl), None);
    assert_eq!(
        held(&r, "row-30", PropId::DataTransferFiles).as_deref(),
        Some("assets/ok.jpg")
    );
    let logged = refusals(&r);
    assert!(
        logged.iter().any(|l| l.contains("Info.plist")),
        "{logged:?}"
    );
    assert!(
        logged.iter().any(|l| l.contains("app:/secret/key.txt")),
        "{logged:?}"
    );
    assert!(
        logged
            .iter()
            .any(|l| l.contains("not an absolute http: or https: URL")),
        "{logged:?}"
    );

    // Direct scroll_into_view_at materializing row 35 also admits drag props.
    let feed = view(&r, "feed");
    r.scroll_into_view_at(feed, "35", "start", "nearest")
        .unwrap();
    assert_eq!(held(&r, "row-35", PropId::DataTransferUrl), None);
    assert_eq!(
        held(&r, "row-35", PropId::DataTransferFiles).as_deref(),
        Some("assets/ok.jpg")
    );
}
