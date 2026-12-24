//! `lower-field-invisible`: a text field UIKit draws as nothing, for iOS alone.

use std::path::Path;

const ID: &str = "lower-field-invisible";
const PLAIN: &str = "input value=name input=typeName aria-label=\"Name\"";

/// An app whose root is a `column` holding `view`.
fn app(view: &str) -> String {
    let view: String = view.lines().map(|l| format!("      {l}\n")).collect();
    format!("enum Side = Left | Right\n\nstyle Boxed\n  border=\"1px solid gray\"\n\nstyle Roomy\n  padding=8\n\ncomponent App\n  state name = \"\"\n  state on = false\n  state old: string? = none\n  state side = Side.Left\n  action typeName(v: string)\n    name = v.trim()\n  action clear\n    name = \"\"\n    on = !on\n  view\n    column\n{view}")
}

fn messages(source: &str, host: Option<&str>) -> Vec<String> {
    messages_at(Path::new("app.contract"), source, host)
}

fn messages_at(path: &Path, source: &str, host: Option<&str>) -> Vec<String> {
    let report = contract::CompileSession::new().check_path_source_for_target(path, source, host);
    assert!(report.ok, "{source}\n{:?}", report.diagnostics);
    report
        .diagnostics
        .iter()
        .filter(|d| d.error.id == ID)
        .map(|d| d.error.message.clone())
        .collect()
}

fn warned(view: &str) -> bool {
    !messages(&app(view), Some("ios")).is_empty()
}

fn inside(container: &str) -> String {
    // A container that ends in spaces has written its field's indent.
    let nested = container.ends_with(' ');
    format!("{container}{}  {PLAIN}", if nested { "" } else { "\n" })
}

#[test]
fn a_blank_field_is_named_once_with_its_fix_for_ios_alone() {
    // A component used twice is one line of source.
    let source = format!(
        "{}\ncomponent Entry\n  view\n    input aria-label=\"Code\"\n",
        app(&format!("{PLAIN}\nEntry()\nEntry()\ntextarea aria-labelledby=\"title\"\ntext \"Notes\" id=\"title\""))
    );
    let ios = messages(&source, Some("ios"));
    assert_eq!(ios.len(), 3, "{ios:?}");
    assert_eq!(ios[0], "on iOS, nothing shows where the `input` \"Name\" is until it has focus or text: UIKit draws no border, background or label for a plain text field. Add `placeholder=\"Name\"`, or draw its box with a background, border or shadow");
    assert!(ios[1].contains("the `input` \"Code\""), "{ios:?}");
    assert!(ios[2].contains("this `textarea`"), "{ios:?}");
    for host in [
        None,
        Some("web"),
        Some("macos"),
        Some("android"),
        Some("linux"),
        Some("windows"),
    ] {
        assert_eq!(messages(&source, host), [""; 0], "{host:?}");
    }
    let fixed = PLAIN.replace("aria-label", "placeholder=\"Name\" aria-label");
    assert!(!warned(&fixed));
}

#[test]
fn what_a_field_shows_of_its_own_is_quiet() {
    for shown in [
        "placeholder=(on ? \"Name\" : \"\")",
        "type=\"search\"",
        "type=(on ? \"search\" : \"text\")",
        "background-color=\"white\"",
        "background-image=\"linear-gradient(red, blue)\"",
        "border-bottom=\"1px solid gray\"",
        "border-style=\"solid\"",
        "box-shadow=\"0px 1px 2px black\"",
        "class=Boxed",
        "class=(on ? Boxed : Roomy)",
        "background-color=(on ? \"white\" : \"transparent\")",
        "position=\"absolute\"",
        "opacity=0",
        "display=\"flex\"",
        "visibility=\"hidden\"",
    ] {
        assert!(!warned(&format!("{PLAIN} {shown}")), "{shown}");
    }
    for blank in [
        "placeholder=\"\"",
        "type=\"email\"",
        "appearance=\"none\"",
        "background-color=\"transparent\"",
        "border=\"none\"",
        "border=\"0px solid gray\"",
        "border=\"0\"",
        "border-radius=8",
        "border-width=1",
        "border-color=\"gray\"",
        "border-style=\"hidden\"",
        "box-shadow=\"none\"",
        "class=Roomy",
    ] {
        assert!(warned(&format!("{PLAIN} {blank}")), "{blank}");
    }
}

#[test]
fn text_a_field_may_start_with_is_quiet() {
    let with = |from: &str, to: &str| {
        let source = app(PLAIN);
        assert!(source.contains(from), "{from}");
        !messages(&source.replace(from, to), Some("ios")).is_empty()
    };
    let bound = app(&PLAIN.replace("value=name input=typeName", "bind=name"));
    let setter = "  action typeName(v: string)\n    name = v.trim()\n";
    assert!(!messages(&bound.replace(setter, ""), Some("ios")).is_empty());
    assert!(with("value=name input=typeName ", ""));
    assert!(with("value=name", "value=\"\""));
    assert!(!with("value=name", "value=\"Ada\""));
    assert!(!with("value=name", "value=`${name}`"));
    assert!(!with("state name = \"\"", "state name = \"Ada\""));
    assert!(!with("state name = \"\"", "state name = \"\" persist"));
    // Another action fills it, as one that opens an editor does.
    for fill in [
        "name = \"Ada\"",
        "if on\n      name = \"Ada\"",
        "if on\n      on = false\n    else\n      name = \"Ada\"",
        "typeName(\"Ada\")",
        "match old:\n      some(text):\n        name = text\n      none:\n        on = !on",
        "match old:\n      some(text):\n        on = !on\n      none:\n        name = \"Ada\"",
        "match side:\n      Left:\n        name = \"Ada\"\n      Right:\n        on = !on",
    ] {
        assert!(!with("name = \"\"\n    on = !on", fill), "{fill}");
    }
}

#[test]
fn a_container_that_shows_the_field_is_quiet_and_a_page_is_not() {
    for container in [
        "row background-color=\"white\"",
        "column border=\"1px solid gray\"",
        "column box-shadow=\"0px 1px 2px black\" flex=1",
        "row class=Boxed",
        "row toolbarPlacement=\"window\" role=\"toolbar\"",
        "row\n  view flex=1 background-color=\"white\"\n  ",
        "list listStyle=\"inset-grouped\"\n  section\n    row\n    ",
        "row backgroundMaterial=\"regular\"",
        "dialog role=\"alertdialog\" aria-label=\"Rename\"",
    ] {
        assert!(!warned(&inside(container)), "{container}");
    }
    for line in ["hr", "view height=1 background-color=\"gray\""] {
        assert!(!warned(&format!("{PLAIN}\n{line}")), "{line}");
        assert!(!warned(&format!("{line}\n{PLAIN}")), "{line}");
        assert!(!warned(&format!("{}\n{line}", inside("row"))), "{line}");
        assert!(warned(&format!("{line}\ntext \"Name\"\n{PLAIN}")), "{line}");
    }
    for neighbour in [
        "view height=1",
        "row background-color=\"white\"\n  text \"Name\"",
    ] {
        assert!(warned(&format!("{PLAIN}\n{neighbour}")), "{neighbour}");
    }
    for page in [
        "row",
        "list listStyle=\"none\"",
        "column background-color=\"transparent\"",
        "column flex=1 background-color=\"white\"",
        "column position=\"absolute\" inset=0 background-color=\"white\"",
        "column navigationKey=\"name\" background-color=\"white\"",
        "column min-height=\"100%\" background-color=\"white\"",
    ] {
        assert!(warned(&inside(page)), "{page}");
    }
    let root = app(PLAIN).replace(
        "    column\n",
        "    column background-color=\"white\" padding=16\n",
    );
    assert_eq!(messages(&root, Some("ios")).len(), 1);
}

#[test]
fn a_field_or_container_a_hatch_styles_is_quiet() {
    let dir = std::env::temp_dir().join(format!("exact-plain-field-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = r#"{"name":"F","app":{"id":"com.example.f","name":"F"},"hatches":["entry"]}"#;
    std::fs::write(dir.join("app.json"), manifest).unwrap();
    let found = [
        PLAIN.to_owned(),
        format!("{PLAIN} hatch=\"entry\""),
        inside("column hatch=\"entry\""),
    ]
    .map(|view| messages_at(&dir.join("app.contract"), &app(&view), Some("ios")).len());
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(found, [1, 0, 0]);
}
