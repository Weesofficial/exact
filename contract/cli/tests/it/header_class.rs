//! Class rows and inline rows give the same header diagnostics.

use crate::navigation_bar::indent_header;
use crate::scratch::Scratch;

const HEADING: &str = r#"text "Car" role="heading""#;
const STYLES: &str = r##"style Gone
  display="none"
style Shown
  display="flex"
style AlsoShown
  display="flex"
style Kept
  appearance="none"
style Spaced
  margin-left=4
style Ink
  color="red"
style Dim
  visibility="hidden"
style Avatar
  background-color="#e3e3fe"
style SizedBadge
  background-color="#e3e3fe"
  width=32
  height=32
style AvatarBox
  width=32
  height=32
  border-radius=16
  background-color="-exact-fill"
style Padded
  padding=8
style Caption
  font-size=13
style ResponsiveMargin
  @media (min-width: 900px)
    margin-left=4
style ResponsiveOpacity
  @media (min-width: 900px)
    opacity=0.5
style HoverFill
  background-color="red"
  width=32
  height=32
  :hover
    background-color="blue"
style Glass
  appearance="auto"
  buttonStyle="glass"
"##;

fn app(header: &str) -> String {
    let header = indent_header(header, 10);
    format!(
        r#"{STYLES}routes nav
  home "/"
component App
  state on = true
  state more = false
  action go
    on = !on
  view
    main navigationKey=`${{top(nav).id}}`
      for e in stack(nav) key=e.id
        column navigationKey=`${{e.id}}`
{header}          text "Body"
"#
    )
}

type Messages = Vec<(String, String)>;

fn diagnostics(name: &str, source: &str, component: Option<&str>) -> (Messages, Messages) {
    let dir = Scratch::new(format!("exact2-header-class-{name}-{}", std::process::id()));
    std::fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"dev.test.bar","name":"Bar"},"host":{"ios":{},"macos":{}}}"#,
    )
    .unwrap();
    std::fs::write(dir.join("app.contract"), source).unwrap();
    if let Some(component) = component {
        std::fs::write(dir.join("part.contract"), component).unwrap();
    }
    let (plan, warnings) = contract::compile_path_all_warned(&dir.at("app.contract"), false);
    let errors = plan
        .err()
        .into_iter()
        .flatten()
        .map(|e| (e.id.to_string(), e.message))
        .collect();
    let warnings = warnings
        .into_iter()
        .filter(|w| w.id.starts_with("lower-header") || w.id == "header-item-left-out")
        .map(|w| (w.id.to_string(), w.message))
        .collect();
    (errors, warnings)
}

const ITEM: &str = "lower-header-item";
const LEFT_OUT: &str = "header-item-left-out";
const BAD_TEXT: &str = "this button, whose face writes on its text more than where it sits";
const BAD_FACE: &str = "this button, whose face holds more than one symbol and one text";
const MAC_FACE: &[(&str, &str)] = &[(LEFT_OUT, "a button without a supported toolbar face")];
const MAC_PROGRESS: &[(&str, &str)] = &[(LEFT_OUT, "an element other than its heading")];

fn matches_messages(actual: &Messages, expected: &[(&str, &str)]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|((id, message), (expected_id, text))| id == expected_id && message.contains(text))
}

#[test]
fn resolved_rows_give_the_same_diagnostics_as_inline_rows() {
    let titled = |parts: &str| format!("header|  {HEADING}|  {}", parts.replace('|', "|  "));
    let button = |face: &str| titled(&format!("button press=go|  {}", face.replace('|', "|  ")));
    let progress = titled("progress ROWS");
    let label = button(r#"text "Save" ROWS"#);
    let badge = button(r#"column ROWS|  text "AB""#);
    let painted = button(r#"image "symbol:add"|image "symbol:info"|text "Edit" ROWS"#);
    let own_header = format!("header display=\"flex\" ROWS|  {HEADING}|  progress");
    type Styles<'a> = &'a [(&'a str, &'a str)];
    let cases: &[(&str, &str, &str, &str, Styles<'_>, Styles<'_>)] = &[
        (
            "hidden-progress",
            &progress,
            "class=Gone",
            r#"display="none""#,
            &[],
            &[],
        ),
        (
            "kept-progress",
            &progress,
            "class=Kept",
            r#"appearance="none""#,
            &[],
            MAC_PROGRESS,
        ),
        (
            "computed-display",
            &progress,
            "class=(on ? Gone : Spaced)",
            r#"display=(on ? "none" : none) margin-left=(on ? none : 4)"#,
            &[],
            &[],
        ),
        (
            "settled-display",
            &progress,
            "class=(on ? Shown : more ? AlsoShown : Shown)",
            r#"display="flex""#,
            &[(ITEM, "this `progress`")],
            MAC_PROGRESS,
        ),
        (
            "progress-face",
            &button("progress ROWS"),
            "class=Spaced",
            "margin-left=4",
            &[(ITEM, BAD_FACE)],
            MAC_FACE,
        ),
        (
            "ink-on-title",
            &label,
            "class=Ink",
            r#"color="red""#,
            &[(ITEM, BAD_TEXT)],
            &[],
        ),
        (
            "computed-ink",
            &label,
            "class=(on ? Ink : Spaced)",
            r#"color=(on ? "red" : none) margin-left=(on ? none : 4)"#,
            &[(ITEM, BAD_TEXT)],
            &[],
        ),
        (
            "invisible-title",
            &label,
            "class=Dim",
            r#"visibility="hidden""#,
            &[(ITEM, BAD_TEXT)],
            &[],
        ),
        (
            "optional-title",
            &format!("header|  if on|    {HEADING}|  button press=go ROWS|    progress"),
            "class=Spaced",
            "margin-left=4",
            &[(ITEM, BAD_FACE)],
            MAC_FACE,
        ),
        (
            "hidden-subtitle",
            &titled(r#"text "Sub" ROWS|text "Second""#),
            "class=Gone",
            r#"display="none""#,
            &[],
            &[],
        ),
        (
            "avatar-in-title",
            &format!(r#"header|  row|    column ROWS|      text "AL"|    {HEADING}"#),
            "class=Avatar",
            r##"background-color="#e3e3fe""##,
            &[],
            &[(
                LEFT_OUT,
                "a text that is neither its heading nor the one after it",
            )],
        ),
        (
            "own-display-wins",
            &titled(r#"progress ROWS display="none""#),
            "class=Shown",
            "",
            &[],
            &[],
        ),
        (
            "own-visible-display-wins",
            &titled(r#"progress ROWS display="flex""#),
            "class=Gone",
            "",
            &[(ITEM, "this `progress`")],
            MAC_PROGRESS,
        ),
        (
            "badge",
            &badge,
            "class=SizedBadge",
            r##"background-color="#e3e3fe" width=32 height=32"##,
            &[],
            &[],
        ),
        (
            "painted-with-font",
            &painted,
            "class=Caption",
            "font-size=13",
            &[(ITEM, BAD_TEXT)],
            &[],
        ),
        (
            "painted-without-font",
            &painted,
            "class=Spaced",
            "margin-left=4",
            &[(ITEM, BAD_FACE)],
            MAC_FACE,
        ),
        (
            "hidden-header",
            &format!("header ROWS|  {HEADING}|  progress"),
            "class=Gone",
            r#"display="none""#,
            &[],
            &[],
        ),
        (
            "kept-header",
            &own_header,
            "class=Kept",
            r#"appearance="none""#,
            &[],
            &[],
        ),
        (
            "padded-header",
            &own_header,
            "class=Padded",
            "padding=8",
            &[(ITEM, "this `progress`")],
            MAC_PROGRESS,
        ),
        (
            "computed-appearance",
            &own_header,
            "class=(on ? Kept : Padded)",
            r#"appearance=(on ? "none" : none) padding=(on ? none : 8)"#,
            &[],
            &[],
        ),
        (
            "kept-readout",
            &titled(r#"row role="status" ROWS|  text "Retry" href="/retry""#),
            "class=Kept",
            r#"appearance="none""#,
            &[],
            &[],
        ),
        (
            "untitled-kept-text",
            r#"header|  text "Loading" ROWS|  button press=go aria-label="Refresh"|    progress"#,
            "class=Kept",
            r#"appearance="none""#,
            &[],
            &[("lower-header-no-bar", "holds no heading, and this text")],
        ),
        (
            "spaced-title",
            &label,
            "class=Spaced",
            "margin-left=4",
            &[],
            &[],
        ),
        (
            "avatar-face",
            &button(r#"column ROWS width=32 height=32|  text "AB""#),
            "class=Avatar",
            r##"background-color="#e3e3fe""##,
            &[],
            &[],
        ),
        (
            "class-beside-refused-title",
            &titled(
                r#"button press=go|  text "Save" ROWS|button press=go|  text "Stop" color="-exact-label""#,
            ),
            "class=Spaced",
            "margin-left=4",
            &[(ITEM, BAD_TEXT)],
            &[],
        ),
        (
            "heading-inside-item",
            &format!(
                r#"header|  button popovertarget="m"|    text "Menu" role="heading" ROWS|  column|    {HEADING}|  text "On time""#
            ),
            "class=AvatarBox",
            r#"width=32 height=32 border-radius=16 background-color="-exact-fill""#,
            &[(ITEM, BAD_TEXT)],
            &[],
        ),
        (
            "media-margin",
            &label,
            "class=ResponsiveMargin",
            "|      @media (min-width: 900px)|        margin-left=4",
            &[],
            &[],
        ),
        (
            "media-opacity",
            &label,
            "class=ResponsiveOpacity",
            "|      @media (min-width: 900px)|        opacity=0.5",
            &[(ITEM, BAD_TEXT)],
            &[],
        ),
        // The bar draws no state written on a part of a face, a fill a badge may write included.
        (
            "hover-fill",
            &badge,
            "class=HoverFill",
            r#"background-color="red" width=32 height=32|      :hover|        background-color="blue""#,
            &[(ITEM, "is a badge whose box writes more than its fill")],
            &[],
        ),
    ];
    let mut failed = Vec::new();
    for &(name, header, class, rows, errors, warnings) in cases {
        let classed = diagnostics(name, &app(&header.replace("ROWS", class)), None);
        let inline = diagnostics(
            &format!("{name}-inline"),
            &app(&header.replace("ROWS", rows)),
            None,
        );
        if classed != inline {
            failed.push(format!("{name}\nclass: {classed:#?}\ninline: {inline:#?}"));
        } else if !matches_messages(&classed.0, errors) || !matches_messages(&classed.1, warnings) {
            failed.push(format!(
                "{name}\nexpected: {errors:?}, {warnings:?}\nactual: {classed:#?}"
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// Back's history names a route from the heading its bar shows
/// (`lower-route-untitled`). A header a computed row may hide may show its
/// heading; one a literal `none` hides or keeps in the page shows none.
#[test]
fn a_header_a_computed_row_may_hide_still_names_its_route() {
    let src = format!(
        r#"{STYLES}routes nav
  home "/"
    next "/next"
component App
  state on = true
  view
    main navigationBack="back" navigationKey=`${{top(nav).id}}`
      for entry in stack(nav) key=entry.id
        column navigationKey="choice"
          header class=(on ? Gone : Padded)
            text "Named" role="heading"
        column navigationKey="computed"
          header display=(on ? "none" : "flex")
            text "Named" role="heading"
        column navigationKey="hidden"
          header class=Gone
            text "Named" role="heading"
        column navigationKey="shown"
          header class=Padded
            text "Named" role="heading"
        column navigationKey="blank"
          header class=Padded
            text "" role="heading" class=Spaced
        column navigationKey="computed-blank"
          header class=(on ? Gone : Padded)
            text "" role="heading"
        column navigationKey="kept"
          header class=Kept display=(on ? "none" : "flex")
            text "Named" role="heading"
"#
    );
    let (built, warnings) = contract::compile_warned(&src);
    built.unwrap();
    let unnamed: Vec<_> = warnings
        .iter()
        .filter(|w| w.id == "lower-route-untitled")
        .map(|w| src.lines().nth(w.span.line as usize - 1).unwrap().trim())
        .collect();
    assert_eq!(
        unnamed,
        [
            "column navigationKey=\"hidden\"",
            "column navigationKey=\"blank\"",
            "column navigationKey=\"computed-blank\"",
            "column navigationKey=\"kept\""
        ]
    );
}

#[test]
fn a_used_components_classes_resolve_in_its_file() {
    let component = r#"style Hid
  display="none"
style Wide
  margin-left=4
component Spinner
  view
    progress class=Hid
component Face
  view
    progress class=Wide
"#;
    for (name, parts, errors, warnings) in [
        ("used-hidden", "Spinner()", [].as_slice(), [].as_slice()),
        (
            "used-face",
            "button press=go|    Face()",
            [(ITEM, BAD_FACE)].as_slice(),
            MAC_FACE,
        ),
    ] {
        let source = format!(
            "use Spinner, Face from \"./part.contract\"\n{}",
            app(&format!("header|  {HEADING}|  {parts}"))
        );
        let (actual_errors, actual_warnings) = diagnostics(name, &source, Some(component));
        assert!(
            matches_messages(&actual_errors, errors),
            "{name}: {actual_errors:#?}"
        );
        assert!(
            matches_messages(&actual_warnings, warnings),
            "{name}: {actual_warnings:#?}"
        );
    }
}

#[test]
fn lowering_diagnoses_an_invalid_class_before_the_header_is_read() {
    for (name, choice, id) in [
        ("unknown-class", "NoSuchStyle", "lower-unknown-class"),
        ("incomplete-prop", "(on ? Glass : none)", "lower-style-prop"),
    ] {
        let header = format!(
            "header|  {HEADING}|  progress|  button press=go class={choice}|    text \"Save\""
        );
        let (errors, warnings) = diagnostics(name, &app(&header), None);
        assert!(
            matches_messages(&errors, &[(id, "")]),
            "{name}: {errors:#?}"
        );
        assert!(warnings.is_empty(), "{name}: {warnings:?}");
    }
}
