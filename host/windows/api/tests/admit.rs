//! The package and its admission (LLP 1271.000).
use exact_plan::Plan;
use exact_windows_api::{admit, decode, describe, encode, keeps, App, Art, Runner, WindowKind};
use sha2::{Digest, Sha256};
use std::path::Path;

#[path = "admit/events.rs"]
mod events;
#[path = "admit/fields.rs"]
mod fields;
#[path = "admit/motion.rs"]
mod motion;

fn plan(source: &str) -> Plan {
    contract::compile(source).unwrap_or_else(|e| panic!("{e}\n{source}"))
}

fn view(body: &str) -> Plan {
    plan(&format!(
        "component App:\n  view:\n    column:\n      {body}\n"
    ))
}

fn refused(plan: &Plan) -> String {
    admit(plan, &App::default())
        .err()
        .unwrap_or_default()
        .iter()
        .map(|r| r.message.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn hello() -> (exact_windows_api::App, Plan) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-text");
    let compiled = contract::compile_path_ported_for_target(&root.join("app.contract"), "windows");
    let plan = match compiled {
        Ok(contract::PortCompiled::Ordinary(plan, _)) => plan,
        Ok(_) => panic!("the app has no collection"),
        Err(errors) => panic!("{}", contract::format_compile_errors(&errors)),
    };
    (describe(&root, false).unwrap(), plan)
}

/// Only a compile for Windows judged that no request of Windows needs the page's server.
#[test]
fn a_plan_for_windows_can_keep_a_path_of_the_web_page() {
    let mut p = plan(
        r#"type Page = { platform: string }
source items() -> string:
  origin serving
  url "/items"
component App:
  resource page = exactPage() as shape Page
  resource value = items() when page.platform == "web" as shape string else empty()
  view:
    text value
"#,
    );
    assert!(refused(&p).contains("Windows cannot send `GET /items`"));
    p.bind_page_target("windows").unwrap();
    assert_eq!(refused(&p), "");
}

#[test]
fn a_grading_button_keeps_its_two_captions() {
    let p = plan(
        r#"component App:
  state next = "4 days"
  action grade:
    next = "9 days"
  view:
    button press=grade buttonStyle="bordered-prominent" flex-direction="column":
      text "Good"
      text next
"#,
    );
    assert_eq!(refused(&p), "");
}

#[test]
fn seeded_a_named_radio_needs_the_standard_program() {
    let radio = view(r#"input type="radio" name="size" aria-label="Small""#);
    assert_eq!(admit(&radio, &App::default()).unwrap(), Runner::Standard);
}

#[test]
fn seeded_a_textarea_accepts_rows() {
    let plan = view(r#"textarea rows=4 aria-label="Note""#);
    assert_eq!(admit(&plan, &App::default()).unwrap(), Runner::Standard);
}

#[test]
fn a_text_app_uses_the_smallest_program() {
    let (mut app, plan) = hello();
    assert_eq!(admit(&plan, &app).unwrap(), Runner::Plain);
    // The program that is compiled for such an app is the standard one with the renderer.
    app.uniform = true;
    assert_eq!(admit(&plan, &app).unwrap(), Runner::Standard);
}

/// The plain program never asks Windows for the person's languages.
#[test]
fn a_text_app_with_a_translation_uses_the_standard_program() {
    let folder = tempfile::tempdir().unwrap();
    let entry = folder.path().join("app.contract");
    let write = |name: &str, text: &str| std::fs::write(folder.path().join(name), text).unwrap();
    let runner = || admit(&contract::compile_path(&entry).unwrap(), &App::default()).unwrap();
    std::fs::create_dir(folder.path().join("strings")).unwrap();
    write(
        "app.contract",
        "component App:\n  view:\n    text(t(\"greeting\", name=\"Exact\"))\n",
    );
    write("strings/en.json", r#"{"greeting":"Hello, {name}"}"#);
    assert_eq!(runner(), Runner::Plain);
    write("strings/de.json", r#"{"greeting":"Hallo, {name}"}"#);
    assert_eq!(runner(), Runner::Standard);
    let page = |text: &str| format!("component App:\n  view:\n    text({text})\n");
    write(
        "app.contract",
        &page("formatNumber(1234.5, \"decimal\", 1)"),
    );
    assert_eq!(runner(), Runner::Standard);
    write("app.contract", &page("\"Hello\""));
    assert_eq!(runner(), Runner::Plain);

    // One table leaves nothing to choose, whatever its language.
    write(
        "app.json",
        r#"{"app":{"id":"org.example.hi","name":"Hi"},"strings":{"base":"de"}}"#,
    );
    std::fs::remove_file(folder.path().join("strings/en.json")).unwrap();
    write(
        "app.contract",
        &page("formatNumber(1234.5, \"decimal\", 1)"),
    );
    assert_eq!(runner(), Runner::Plain);
}

#[test]
fn a_package_round_trips() {
    let (app, plan) = hello();
    let bytes = encode(&app, &plan, &Art::default()).unwrap();
    let (read, back, _) = decode(&bytes, Runner::Plain).unwrap();
    assert_eq!((read, back.encode()), (app, plan.encode()));
}

#[test]
fn seeded_a_changed_byte_is_refused_everywhere() {
    let (app, plan) = hello();
    let bytes = encode(&app, &plan, &Art::default()).unwrap();
    for index in (0..bytes.len()).step_by(97) {
        let mut bad = bytes.clone();
        bad[index] ^= 1;
        let error = decode(&bad, Runner::Plain).unwrap_err();
        assert!(error.contains("damaged"), "{index}: {error}");
    }
}

#[test]
fn seeded_another_protocol_is_refused_before_the_plan() {
    let (app, plan) = hello();
    let mut bytes = encode(&app, &plan, &Art::default()).unwrap();
    let split = bytes[32..].iter().position(|&b| b == b'\n').unwrap() + 32;
    // Neither a wrong plan nor a wrong protocol may reach the plan decoder.
    bytes.truncate(split + 1);
    let digest = Sha256::digest(&bytes[32..]);
    bytes[..32].copy_from_slice(&digest);
    let error = decode(&bytes, Runner::Standard).unwrap_err();
    assert!(error.contains("another version"), "{error}");
}

#[test]
fn the_page_scroller_of_the_web_is_an_ordinary_scroller() {
    let page = view("scroll document height=90:\n        text \"Long\"");
    assert_eq!(refused(&page), "");
}

#[test]
fn a_container_sets_the_text_wrap_of_its_paragraphs() {
    for style in ["auto", "balance", "pretty"] {
        let page = view(&format!(
            "column text-wrap=\"{style}\":\n        text \"A short heading\""
        ));
        assert_eq!(refused(&page), "", "{style}");
    }
}

#[test]
fn a_list_of_each_style_is_accepted() {
    for style in ["plain", "grouped", "inset-grouped"] {
        let list = view(&format!(
            "list listStyle=\"{style}\" height=90:\n        section:\n          row:\n            text \"Row\""
        ));
        assert_eq!(refused(&list), "", "{style}");
    }
}

#[test]
fn only_a_slider_takes_suggestions() {
    let input = |attributes: &str| {
        view(&format!(
            "input {attributes} list=\"goals\" aria-label=\"Goal\"\n      datalist id=\"goals\":\n        option \"20\""
        ))
    };
    assert_eq!(refused(&input("type=\"range\"")), "");
    let field = "Windows does not support the property List yet.";
    assert_eq!(refused(&input("")), field);
}

/// Each construct used to be accepted without being performed.
/// A page that names the element it grows out of opens as usual here.
#[test]
fn a_page_with_a_source_is_an_ordinary_page() {
    let page = view(r#"column navigationKey="1" navigationSource="photo""#);
    assert_eq!(refused(&page), "");
}

/// Pages change at once here, so a route may say how it moves elsewhere. The rest of a dataset is
/// refused.
#[test]
fn a_route_may_say_how_it_enters_and_leaves() {
    let page = |class: &str, more: &str| {
        plan(&format!(
            r#"routes nav:
  home "/":
    more "/more"
keyframes appear:
  from opacity=0
style Fades:
  ::view-transition-new:
    animation="appear 180ms both"
  ::view-transition-old:
    animation="none"
component App:
  view:
    column navigationKey=`${{top(nav).id}}` navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}` class={class}{more}:
          text e.name
"#
        ))
    };
    let chosen = r#"(e.name == "more" ? Fades : none)"#;
    for class in ["Fades", chosen] {
        assert_eq!(refused(&page(class, "")), "");
        let more = refused(&page(class, r#" data-kind="page""#));
        assert!(more.contains("Dataset"), "{more}");
    }
}

#[test]
fn a_dialog_backdrop_does_not_admit_other_data() {
    use exact_core_plan::BindingKey;
    use exact_schema::PropId;

    let dialog = |more: &str| {
        plan(&format!(
            r##"component App:
  view:
    dialog aria-label="Edit"{more}:
      ::backdrop:
        background-color="#00000066"
        backdrop-filter="blur(4px)"
      text "Edit"
"##
        ))
    };
    assert_eq!(refused(&dialog("")), "");
    assert!(refused(&dialog(r#" data-kind="edit""#)).contains("Dataset"));

    // A saved plan may supply a second dataset after a literal backdrop.
    let mixed = dialog(r#" id="edit" data-kind="edit""#);
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(mixed);
    let veil = builder.constant(&exact_plan::Value::str(r#"{"exact-backdrop-color":"red"}"#));
    let mut saved = builder.finish().unwrap();
    let first = saved
        .bindings
        .to_mut()
        .iter_mut()
        .find(|b| b.is_prop(PropId::Id))
        .unwrap();
    first.id = PropId::Dataset as u16;
    first.expr = veil;
    let saved = Plan::decode(&saved.encode()).unwrap();
    assert!(refused(&saved).contains("Dataset"));
}

/// An app for a Mac too asks for its sidebar only there. Windows draws the row.
#[test]
fn a_sidebar_for_another_host_is_admitted() {
    let row = |role: &str, word: &str| {
        plan(&format!(
            r#"component App:
  state wide = false
  view:
    row role="{role}" toolbarPlacement=(wide ? "{word}" : ""):
      text "One"
"#
        ))
    };
    assert_eq!(refused(&row("tablist", "sidebar-adaptable")), "");
    assert!(refused(&row("toolbar", "bottom")).contains("ToolbarPlacement"));
}

#[test]
fn seeded_what_the_window_does_not_perform_is_refused() {
    for (body, reason) in [
        (
            "text \"a\" text-transform=\"uppercase\"",
            "`text-transform`",
        ),
        // Decoration reaches only the text it is written on.
        (
            "column text-decoration-line=\"underline\"",
            "`text-decoration-line` on this element",
        ),
        (
            "column border-top-style=\"dashed\" border-top-width=1",
            "`border-style-top` only as a literal `solid`, `none`",
        ),
        ("text \"a\" box-shadow=\"0 1px 2px #000\"", "`box-shadow`"),
        (
            r#"image "symbol:play-fill" -exact-symbol-effect="replace""#,
            "Remove `-exact-symbol-effect`",
        ),
        (
            r#"image "symbol:star" -exact-symbol-scale="small""#,
            "Remove `-exact-symbol-scale`",
        ),
        (r#"box translate="1px 2px 3px""#, "Remove the third length"),
        ("text \"Photo\" rotate=\"x 5deg\"", "Remove `rotate`"),
        (
            "row -exact-max-text-size=\"xxx-large\"",
            "Omit `-exact-max-text-size`",
        ),
        ("text \"a\" text-fit=\"shrink 90%\"", "Put `text-fit`"),
        (
            "button \"a\" white-space=\"nowrap\" text-fit=\"shrink 90%\"",
            "Put `text-fit`",
        ),
        ("text \"a\" font-family=\"Inter, serif\"", "generic font"),
        ("column overflow-y=\"auto\"", "`scroll` or a list"),
        (
            "input aria-label=\"Word\" -exact-smart-insert-delete=false",
            "Omit `-exact-smart-insert-delete`",
        ),
        ("input type=\"date\" aria-label=\"Day\"", "`date`"),
        ("column transition=\"opacity 1s\"", "`transition"),
    ] {
        let found = refused(&view(body));
        assert!(found.contains(reason), "{body}: {found:?}");
    }
    let family = |value: &str| {
        refused(&plan(&format!(
            r#"component App:
  state on = true
  state name = "Georgia"
  state choice: string? = none
  derive derived = on ? "serif" : "initial"
  derive held = on ? "revert" : "system-ui, Arial, sans-serif"
  derive layered = on ? "revert-layer" : "serif"
  derive listed = on ? "serif" : "system-ui, monospace"
  derive matched = match choice {{ case some(v) => "serif", case none => "monospace" }}
  derive named = on ? "Georgia" : "serif"
  action go:
    on = !on
    choice = some("a")
  view:
    button press=go:
      text "Go" font-family={value}
      text "Held" font-family="system-ui, Arial, sans-serif"
"#
        )))
    };
    for value in [
        r#"(on ? "serif" : "monospace")"#,
        r#"(name.length > 0 ? "serif" : on && name != "a" ? "monospace" : "inherit")"#,
        r#"(match choice { case some(v) => "serif", case none => on ? "ui-serif" : "monospace" })"#,
        // The first name is the font in use.
        r#""system-ui, Roboto, sans-serif""#,
        "derived",
        "held",
        "layered",
        "matched",
    ] {
        assert_eq!(family(value), "", "{value}");
    }
    for value in [
        "name",
        "named",
        // The engine drops a list that the plan does not hold.
        "listed",
        "(on ? name : \"serif\")",
        r#"(match choice { case some(v) => v, case none => "serif" })"#,
        r#"(match choice { case some(v) => "Georgia", case none => "serif" })"#,
        // The painter would draw this list in the system font.
        r#""ui-monospace, monospace""#,
    ] {
        assert!(family(value).contains("generic font"), "{value}");
    }
}

#[test]
fn seeded_pointer_events_need_the_standard_program() {
    let page = |events: &str| {
        plan(&format!(
            "component App:\n  state x = 0\n  action at(e: PointerEvent):\n    x = e.offsetX\n  view:\n    box width=80 height=80{events}\n"
        ))
    };
    let runner = |events: &str| admit(&page(events), &App::default()).unwrap();
    assert_eq!(runner(""), Runner::Plain);
    for event in ["pointerdown", "pointermove", "pointerup", "pointercancel"] {
        assert_eq!(runner(&format!(" {event}=at")), Runner::Standard, "{event}");
        for (element, why) in [
            (r#"text "Outer" {event}=at"#, None),
            (
                "text:\n      text \"Outer \"\n      text \"inner\" {event}=at",
                Some("inside another `text`"),
            ),
            (
                "text:\n      if x == 0:\n        text \"inner\" {event}=at",
                Some("inside another `text`"),
            ),
            (
                r#"input type="range" value=x aria-label="Level" {event}=at"#,
                None,
            ),
            (
                r#"input value="" aria-label="Name" {event}=at"#,
                Some("text field"),
            ),
        ] {
            let page = plan(&format!(
                "component App:\n  state x = 0\n  action at(e: PointerEvent):\n    x = e.offsetX\n  view:\n    {}\n",
                element.replace("{event}", event)
            ));
            match why {
                None => assert_eq!(admit(&page, &App::default()).unwrap(), Runner::Standard),
                Some(why) => assert!(refused(&page).contains(why), "{element}"),
            }
        }
    }
}

#[test]
fn seeded_hover_press_and_links_work_inside_a_paragraph() {
    for part in [
        "hover=over",
        "press=go role=\"button\"",
        "href=\"https://example.com\"",
    ] {
        let page = plan(&format!(
            "component App:\n  state on = false\n  action over(now: bool):\n    on = now\n  action go:\n    on = true\n  view:\n    text hover=over:\n      text \"Outer \"\n      text \"inner\" {part}\n"
        ));
        admit(&page, &App::default()).unwrap();
    }
}

#[test]
fn decimal_binding_names_the_missing_blur_and_a_working_draft() {
    let source = r#"component App:
  state speed = 1.25
  view:
    input bind=speed inputmode="decimal" aria-label="Speed"
"#;
    let why = refused(&plan(source));
    for word in ["`blur`", "`bind`", "decimal", "string", "`parseNumber`"] {
        assert!(why.contains(word), "{why}");
    }
    let draft = plan(&source.replace("1.25", r#""1.25""#));
    admit(&draft, &App::default()).unwrap();
}

#[test]
fn a_drag_of_a_list_is_refused_with_what_windows_has() {
    for event in ["scrolldragstart", "scrolldragend"] {
        let why = refused(&plan(&format!(
            "component App:\n  state held = false\n  action drag:\n    held = true\n  view:\n    list height=80 {event}=drag:\n      text \"Hello\"\n"
        )));
        assert!(
            why.contains("Scrolldrag") && why.contains("`reachend`"),
            "{why}"
        );
    }
}

#[test]
fn a_snap_change_is_refused_with_what_windows_has() {
    let why = refused(&plan(
        "component App:\n  state stops = 0\n  action settled:\n    stops = stops + 1\n  view:\n    scroll height=80 scrollsnapchange=settled:\n      text \"Hello\"\n",
    ));
    assert!(
        why.contains("`scrollsnapchange`") && why.contains("button"),
        "{why}"
    );
}

#[test]
fn a_pinch_is_refused_with_what_windows_has() {
    for event in ["pinch", "pinchrelease"] {
        let why = refused(&plan(&format!(
            "component App:\n  state size = 1\n  action zoom(scale: number, x: number, y: number):\n    size = scale\n  view:\n    column gesture=\"pinch\" {event}=zoom:\n      text `${{size}}`\n",
        )));
        assert!(
            why.contains(&format!("`{event}`")) && why.contains("buttons"),
            "{why}"
        );
    }
}

#[test]
fn local_traits_are_refused_with_alternatives() {
    let why = refused(&plan(
        r#"type Box = { horizontalSizeClass: string?, verticalSizeClass: string?, tabAccessoryEnvironment: string?, isTabBarShowingSections: bool? }
component App
  resource box = exactGeometry("review") as shape Box
  view
    column id="review"
      text (box.horizontalSizeClass ?? "compact")
"#,
    ));
    for name in [
        "horizontalSizeClass",
        "verticalSizeClass",
        "tabAccessoryEnvironment",
        "isTabBarShowingSections",
        "page shortcuts",
        "both placements",
        "exactViewport()",
    ] {
        assert!(why.contains(name), "{why}");
    }
}

#[test]
fn visible_keys_use_the_standard_window() {
    let source = r#"type Port = { visibleKeys: string[] }
type Seen = { scroll: Port? }
component App:
  state words = ["A", "B"]
  resource seen = exactGeometry("words", threshold=0.5) as shape Seen
  view:
    list id="words" virtualized=true height=80 estimated-item-height=40:
      for word in words key=word:
        text word
"#;
    assert_eq!(
        admit(&plan(source), &App::default()).unwrap(),
        Runner::Standard
    );
    // A decoded plan can bypass the compiler's check of the inner record.
    let mut extra = plan(source);
    let ty = extra.resources[0].ty;
    let scroll = extra
        .field(extra.type_(ty).fields.iter().next().unwrap())
        .ty;
    let port = extra.type_(scroll).elem.unwrap();
    extra.types[port.0 as usize].fields.len = 2;
    assert!(refused(&extra).contains("exactGeometry"));
    let mixed = source.replace("scroll: Port?", "scroll: Port?, available: bool");
    assert!(refused(&plan(&mixed)).contains("only `scroll.visibleKeys`"));
}

#[test]
fn seeded_an_iframe_shows_a_passive_document_of_the_app() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("terms.html"), "<p>Terms").unwrap();
    std::fs::write(dir.path().join("long.html"), "a".repeat(1_000_001)).unwrap();
    let frame = |frame: &str| view(&format!("iframe {frame}"));
    let app = App::default();
    let packed = |body: &str| {
        let plan = frame(body);
        assert_eq!(admit(&plan, &app).unwrap(), Runner::Web, "{body}");
        Art::collect(dir.path(), &plan)
            .map(|art| art.documents.into_values().collect::<Vec<_>>())
            .map_err(|all| all[0].message.clone())
    };
    let documents = packed(r#""terms.html" sandbox="" border-width=1"#).unwrap();
    assert_eq!(documents, [b"<p>Terms"]);
    let fits = packed(r#""terms.html" sandbox="" frame-sizing="content-height" max-height=90"#);
    assert_eq!(fits.unwrap(), [b"<p>Terms"]);
    let more = frame(r#""terms.html" sandbox="" frame-sizing="content-height" data-kind="mail""#);
    assert!(refused(&more).contains("the property Dataset"));
    // A `data:` source is in the plan.
    let data = packed(r#""data:text/html,<p>A" sandbox="" width=90 height=90"#);
    assert!(data.unwrap().is_empty());
    for (body, reason) in [
        (r#""terms.html""#, "needs sandbox=\"\""),
        (
            r#""terms.html" sandbox="allow-scripts""#,
            "with a message handler",
        ),
        (r#""http://example.com" sandbox="""#, "an HTTPS address"),
        (r#""../terms.html" sandbox="""#, "a local HTML file"),
        (r#""missing.html" sandbox="""#, "cannot read"),
        (r#""long.html" sandbox="""#, "at most 1 MB"),
    ] {
        let found = packed(body).unwrap_err();
        assert!(found.contains(reason), "{body}: {found}");
    }
    for (style, reason) in [
        ("opacity=0.5", "`opacity` on this element"),
        ("padding=4", "`padding-top` on this element"),
        ("border-radius=4", "` on this element"),
    ] {
        let found = refused(&frame(&format!(r#""terms.html" sandbox="" {style}"#)));
        assert!(found.contains(reason), "{style}: {found}");
    }
    let mut overlay = App::default();
    overlay.window.kind = WindowKind::Overlay;
    let found = admit(&frame(r#""terms.html" sandbox="""#), &overlay).unwrap_err();
    assert!(
        found[0].message.contains("a window with a frame"),
        "{found:?}"
    );
}

#[test]
fn seeded_an_iframe_shows_a_web_page_that_the_app_names() {
    let page = |frame: &str| {
        let source = format!("component App:\n  state first = true\n  state note = \"\"\n  action hear(data: string):\n    note = data\n    first = false\n  action went(e: FrameNavigation):\n    note = e.url\n  action stays:\n    preventDefault()\n  view:\n    iframe {frame} width=300 height=200\n");
        contract::compile(&source).unwrap()
    };
    let packed = |frame: &str| {
        let plan = page(frame);
        let runner = admit(&plan, &App::default()).unwrap();
        assert_eq!(runner, Runner::Web, "{frame}");
        Art::collect(Path::new(env!("CARGO_MANIFEST_DIR")), &plan)
            .map(|art| assert!(art.documents.is_empty(), "{frame}"))
            .map_err(|all| all[0].message.clone())
    };
    for frame in [
        r#""https://example.com" sandbox="""#,
        r#""https://example.com/a?b#c" sandbox="allow-scripts" load=hear("loaded")"#,
        r#""https://example.com" sandbox="" navigate=went currententrychange=went navigatesuccess=went navigateerror=went"#,
        r#"src=(first ? "https://example.com/a" : "https://example.com/b") sandbox="""#,
        r#""data:text/html,A" sandbox="" navigate=went"#,
        r#""data:text/html,A" sandbox="" navigate=stays"#,
    ] {
        packed(frame).unwrap_or_else(|e| panic!("{frame}: {e}"));
    }
    // The browser keeps cookies for the app.
    let shows = page(r#""https://example.com" sandbox="""#);
    let folder = tempfile::tempdir().unwrap();
    let mut app = describe(folder.path(), false).unwrap();
    let found = encode(&app, &shows, &Art::default()).err();
    assert!(found.as_ref().is_some_and(|e| e.contains("Set app.id")));
    app.id = "org.example.status".into();
    encode(&app, &shows, &Art::default()).unwrap();
    for (frame, reason) in [
        (r#""https://example.com""#, "with a web page needs sandbox"),
        (
            r#""https://example.com" sandbox="" frame-sizing="content-height""#,
            "only from a document of the app",
        ),
        (
            r#""https://example.com" sandbox="allow-scripts" message=hear"#,
            "Only a document of the app exchanges messages",
        ),
        (
            r#""https://example.com" sandbox="allow-scripts allow-same-origin""#,
            "with a web page needs sandbox",
        ),
        (
            r#""https://example.com" sandbox="" navigate=stays"#,
            "Remove `preventDefault()`",
        ),
        (
            r#""data:text/html,A" sandbox="" navigateerror=went"#,
            "reports `navigateerror=` only of a web page",
        ),
        (
            r#""data:text/html,A" sandbox="" currententrychange=went"#,
            "reports `currententrychange=` only of a web page",
        ),
    ] {
        let found = packed(frame).unwrap_err();
        assert!(found.contains(reason), "{frame}: {found}");
    }
}

#[test]
fn seeded_only_an_iframe_with_a_web_page_moves() {
    let plan = |call: &str, shows: &str| {
        let source = format!("component App:\n  state tab = \"tab\"\n  state address = \"\"\n  action go:\n    {call}\n  view:\n    column:\n      button \"Go\" press=go\n      {shows}\n");
        contract::compile(&source).unwrap()
    };
    let frame = |src: &str| format!("iframe {src} id=\"tab\" sandbox=\"\" width=300 height=200");
    for call in [
        "navigate(tab, address)",
        "traverseHistory(tab, -1)",
        "stopLoading(tab)",
    ] {
        let moves = plan(call, &frame(r#""https://example.com""#));
        assert_eq!(admit(&moves, &App::default()).unwrap(), Runner::Web);
        for shows in [&frame(r#""data:text/html,A""#), "text \"No page\""] {
            let found = refused(&plan(call, shows));
            assert!(found.contains("This app has none"), "{call}: {found}");
        }
    }
}

#[test]
fn seeded_an_iframe_with_scripts_needs_a_message_or_navigate_handler() {
    let page = |frame: &str| {
        let source = format!("component App:\n  state note = \"\"\n  action hear(data: string):\n    note = data\n    postMessage(data, \"page\")\n  view:\n    iframe \"data:text/html,A\" id=\"page\" {frame}\n");
        contract::compile(&source).unwrap()
    };
    let packed = |frame: &str| {
        let plan = page(frame);
        assert_eq!(
            admit(&plan, &App::default()).unwrap(),
            Runner::Web,
            "{frame}"
        );
        Art::collect(Path::new(env!("CARGO_MANIFEST_DIR")), &plan)
            .map_err(|all| all[0].message.clone())
    };
    packed(r#"sandbox="allow-scripts" message=hear close=hear("closed")"#).unwrap();
    // The app can take the links of such a document, with or without its messages.
    packed(r#"sandbox="allow-scripts" message=hear navigate=hear("gone")"#).unwrap();
    packed(r#"sandbox="allow-scripts" navigate=hear("gone")"#).unwrap();
    for (frame, reason) in [
        (r#"sandbox="" message=hear"#, "with a message handler"),
        (
            r#"sandbox="allow-scripts allow-same-origin" message=hear"#,
            "with a message handler",
        ),
        (
            r#"sandbox="" message=hear navigate=hear("gone")"#,
            "or `navigate=`",
        ),
    ] {
        let found = packed(frame).unwrap_err();
        assert!(found.contains(reason), "{frame}: {found}");
    }
}

#[test]
fn seeded_a_list_can_start_with_a_font_that_the_app_declares() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("assets")).unwrap();
    std::fs::write(folder.path().join("assets/clock.ttf"), "").unwrap();
    let entry = folder.path().join("app.contract");
    let page = |family: &str| {
        let source = format!(
            "font \"Clock\" = \"assets/clock.ttf\"\n\ncomponent App:\n  state on = true\n  action turn:\n    on = !on\n  view:\n    button press=turn:\n      text \"1:22\" font-family={family}\n"
        );
        std::fs::write(&entry, source).unwrap();
        contract::compile_path(&entry).unwrap_or_else(|e| panic!("{e}"))
    };
    for family in [
        r#""Clock""#,
        r#""clock, Georgia, serif""#,
        r#"(on ? "Clock, monospace" : "serif")"#,
    ] {
        let plan = page(family);
        assert_eq!(refused(&plan), "", "{family}");
        // Only this program has a reader for the file.
        assert_eq!(admit(&plan, &App::default()).unwrap(), Runner::Standard);
    }
    // The declared font does not come first, so the page would open in another one.
    for family in [r#""Georgia, Clock""#, r#"(on ? "Clock" : "Georgia")"#] {
        let found = refused(&page(family));
        assert!(found.contains("declares with `font`"), "{family}: {found}");
    }
}

#[test]
fn seeded_a_theme_names_only_families_that_are_drawn() {
    let page = |token: &str, style: &str| {
        let folder = tempfile::tempdir().unwrap();
        let entry = folder.path().join("app.contract");
        let source = format!("component App:\n  view:\n    text \"Title\" {style}\n");
        std::fs::write(&entry, source).unwrap();
        let design = format!("forma t\n\ntheme\n  {token}\n");
        std::fs::write(folder.path().join("app.forma"), design).unwrap();
        refused(&contract::compile_path(&entry).unwrap_or_else(|e| panic!("{e}")))
    };
    for (family, drawn) in [
        ("serif", true),
        ("system-ui, sans-serif", true),
        ("Georgia, serif", false),
        ("ui-monospace, monospace", false),
    ] {
        let found = page(
            &format!("family.title: family = {family}"),
            "font-family=\" family.title \"",
        );
        assert_eq!(found.contains("generic font"), !drawn, "{family}: {found}");
        assert_eq!(found.is_empty(), drawn, "{family}: {found}");
        // The engine refuses every `type` token here. The family must not get the blame.
        let found = page(
            &format!("type.title = 16px/1.4 {family}"),
            "font=\"type.title\"",
        );
        assert_eq!(found.contains("generic font"), !drawn, "{family}: {found}");
    }
}

#[test]
fn seeded_the_title_comes_from_one_permanent_head() {
    let page = |head: &str| {
        let source = "component App:\n  state on = true\n  action turn:\n    on = !on\n  view:\n    column:\n      HEAD\n      button press=turn:\n        text \"Go\"\n";
        refused(&plan(&source.replace("HEAD", head)))
    };
    assert_eq!(page("head title=`Mail ${on}`"), "");
    for head in [
        "head title=\"A\"\n      head title=\"B\"",
        "if on:\n        head title=\"A\"",
        "row:\n        head title=\"A\"",
        "head title=\"A\" description=\"B\"",
    ] {
        assert!(page(head).contains("one `head`"), "{head}");
    }
}

#[test]
fn seeded_an_app_name_is_always_a_safe_file_name() {
    for (name, file) in [
        ("Notes", "Notes"),
        ("a/b: c?", "a-b- c-"),
        ("Notes. ", "Notes"),
        ("...", "app"),
        ("-", "app"),
        ("--exclude=x", "exclude=x"),
        ("@list", "list"),
        ("CON", "CON-app"),
        ("aux.Tools", "aux-app.Tools"),
        ("COM¹.Tools", "COM¹-app.Tools"),
        ("Console", "Console"),
    ] {
        let app = App {
            name: name.into(),
            ..App::default()
        };
        assert_eq!(app.file_name(), file, "{name}");
    }
}

#[test]
fn seeded_a_command_is_accepted_only_in_the_forms_that_run() {
    let using = |call: &str| {
        refused(&plan(&format!(
            "component App:\n  action go:\n    {call}\n  view:\n    column:\n      button press=go testId=\"a\":\n        text \"Go\"\n      list virtualized=true id=\"rows\" height=80:\n        for i in range(9) key=i:\n          row height=20:\n            text `${{i}}`\n"
        )))
    };
    assert_eq!(using("scrollIntoView(\"a\")"), "");
    // The smallest program has no commands that reach past the page.
    let runner = |call: &str| {
        let page = format!("component App:\n  action go:\n    {call}\n  view:\n    button press=go id=\"a\":\n      text \"Go\"\n");
        admit(&plan(&page), &App::default()).unwrap()
    };
    for call in [
        "focus(\"a\")",
        "scrollBy(0, 40)",
        "scrollBy(\"a\", 0, 40)",
        "let m = scrollMetrics(\"a\")",
    ] {
        assert_eq!(runner(call), Runner::Plain, "{call}");
    }
    for call in [
        "blur()",
        "focus()",
        "close()",
        "requestFullscreen()",
        "exitFullscreen()",
    ] {
        assert_eq!(runner(call), Runner::Standard, "{call}");
    }
    let row = using("scrollIntoView(\"rows\", 4, block=\"nearest\")");
    assert_eq!(
        row,
        "Windows does not run `scrollIntoView` with these arguments yet."
    );
    let then = "scrollIntoView(\"a\", then=seen)\n  action seen(result: string):\n    focus(\"a\")";
    assert_eq!(
        using(then),
        "Windows does not run `seen` when a command names it in `then=` yet."
    );
    let element = using("requestFullscreen(\"rows\")");
    assert_eq!(
        element,
        "Windows does not run `requestFullscreen` with these arguments yet."
    );
    let motion = using("motion(transition=\"none\")");
    assert!(motion.contains("each change already shows at once"));
    let ended = using("motion(\"a\", then=seen)\n  action seen:\n    focus(\"a\")");
    assert!(
        ended.contains("do what `seen` does in this action"),
        "{ended}"
    );
    // Nobody could bring back the window of an app that does not keep running.
    let hidden = using("hideWindow()");
    assert!(hidden.contains("requires a primary window with keepRunning or a status item"));
    // Only an `iframe` loads again.
    let app = using("reload()");
    assert_eq!(
        app,
        "Windows does not run `reload` with these arguments yet."
    );
    let picker = refused(&plan(
        r#"component App:
  action choose:
    showPicker("docs")
  view:
    column:
      button "Import" press=choose
      input id="docs" type="file" aria-label="Documents"
"#,
    ));
    assert!(picker.contains("command.showPicker"), "{picker}");
    let zoom = using("setPageZoom(1.5)");
    assert_eq!(zoom, "Windows does not run the command `setPageZoom` yet.");
}

/// The plain program names few of the characters that a person types.
#[test]
fn seeded_keydown_needs_the_standard_program() {
    let page = |event: &str| {
        plan(&format!(
            "component App:\n  state last = \"\"\n  action hear(key: string):\n    last = key\n    preventDefault()\n  view:\n    column {event}=hear:\n      text last\n"
        ))
    };
    let runner = admit(&page("keydown"), &App::default()).unwrap();
    assert_eq!(runner, Runner::Standard);
    let on = |element: &str| {
        refused(&plan(&format!(
            "component App:\n  state last = \"\"\n  action hear(key: string):\n    last = key\n  view:\n    column:\n      {element}\n      text last\n"
        )))
    };
    for element in [
        "text \"A\" keydown=hear",
        "text keydown=hear:\n        text \"Link\" href=\"/link\"",
        "image \"https://example.com/a.png\" alt=\"A\" keydown=hear",
    ] {
        let message = on(element);
        assert!(message.contains("never has the focus"), "{message}");
    }
    for element in [
        "input aria-label=\"A\" keydown=hear",
        "text \"A\" href=\"\" keydown=hear",
        "text \"A\" href=\"https://example.com\" keydown=hear",
        "button \"A\" keydown=hear",
    ] {
        assert_eq!(on(element), "");
    }
    for element in [
        "text \"A\"",
        "image \"https://example.com/a.png\" alt=\"A\"",
    ] {
        assert_eq!(on(&format!("{element} tabindex=0 keydown=hear")), "");
    }
    for part in [
        "text \"A\" tabindex=0",
        "text \"A\" href=\"\" tabindex=0 keydown=hear",
    ] {
        let message = on(&format!("text:\n        {part}"));
        assert!(message.contains("no focus to a `text` inside"), "{message}");
    }
    for link in ["href=\"/\"", "press=hear(\"\") role=\"button\""] {
        let part = format!("text:\n        text \"A\" {link} tabindex=-1 keydown=hear");
        assert_eq!(on(&part), "", "{link}");
    }
    // A screen reader reads what is in these as one element.
    for around in [
        "button press=hear(\"\")",
        "link href=\"/\"",
        "row role=\"option\" press=hear(\"\")",
    ] {
        let within = |element| on(&format!("{around}:\n        text \"A\"\n        {element}"));
        for element in [
            "box tabindex=0",
            "text \"B\" tabindex=-1",
            "progress value=0.5 aria-label=\"P\" tabindex=0",
        ] {
            let message = within(element);
            assert!(
                message.contains("a part of a button"),
                "{around} {element}: {message}"
            );
        }
    }
    let choice = |select, option| {
        on(&format!(
            "select aria-label=\"Plan\" {select}:\n        option \"Team\" {option}"
        ))
    };
    let message = choice("", "tabindex=0");
    assert!(message.contains("own to an `option`"), "{message}");
    assert_eq!(choice("tabindex=0", ""), "");
    let row = "row role=\"option\" press=hear(\"\"):\n        text \"A\"\n        ";
    assert_eq!(on(&format!("{row}button \"B\" tabindex=-1")), "");
    assert_eq!(
        on("label:\n        text \"A\" tabindex=0\n        input"),
        ""
    );
    for event in ["keyup", "keycapture"] {
        let message = refused(&page(event));
        let expected = format!("deliver `{event}` yet");
        assert!(message.contains(&expected), "{message}");
    }
}

/// The runner sends these with the rules of LLP 1271.004 D3, and no others.
#[test]
fn seeded_only_json_writes_to_a_safe_address_are_accepted() {
    let request = |url: &str, options: &str| {
        plan(&format!(
            "source change(id: number) -> number:\n  url \"{url}\"\n{options}\ncomponent App:\n  mutation saved as shape number\n  action save:\n    send saved = change(1)\n  view:\n    button press=save:\n      text \"Save\"\n"
        ))
    };
    let app = App::default();
    for method in ["POST", "PATCH"] {
        let plan = request(
            "https://a.example/x",
            &format!("  method \"{method}\"\n  body json\n"),
        );
        assert_eq!(refused(&plan), "", "{method}");
        assert!(keeps(&app, &plan));
    }
    for (url, options) in [
        ("https://a.example/x", "  method \"PUT\"\n  body json\n"),
        ("https://a.example/x", "  method \"DELETE\"\n"),
        ("http://a.example/x", "  method \"POST\"\n"),
    ] {
        let found = refused(&request(url, options));
        assert!(
            found.contains("Windows cannot send"),
            "{options}: {found:?}"
        );
    }
    assert!(!keeps(&app, &hello().1));
}

/// The carrier of LLP 1231.000 D7 sends this header only to this computer.
#[test]
fn seeded_only_a_loopback_request_may_name_its_client() {
    for (method, reads) in [("GET", true), ("POST", false), ("PATCH", false)] {
        let request = |url: &str, header: &str| {
            let app = match reads {
                true => "  resource n = call() as shape number\n  view:\n    text n.toString()\n",
                false => "  mutation n as shape number\n  action save:\n    send n = call()\n  view:\n    button \"Save\" press=save\n",
            };
            refused(&plan(&format!(
                "source call() -> number:\n  url \"{url}\"\n  method \"{method}\"\n  header \"{header}\" \"mail-reader\"\ncomponent App:\n{app}"
            )))
        };
        let client = exact_linux_api::LOOPBACK_CLIENT_HEADER;
        assert_eq!(request("http://127.0.0.1:1/x", client), "", "{method}");
        for (url, header, sent) in [
            ("https://a.example/x", client, false),
            ("http://127.0.0.1:1/x", "X-Key", reads),
            ("https://a.example/x", "Authorization", reads),
        ] {
            let message = request(url, header);
            if sent {
                assert_eq!(message, "", "{method} {header}");
                continue;
            }
            assert!(
                message.contains(exact_linux_api::HEADERS_REPAIR),
                "{message}"
            );
        }
    }
}

#[test]
fn a_select_accepts_conditional_and_repeated_options() {
    let menu = |options| view(&format!("select aria-label=\"Plan\":\n        {options}"));
    assert_eq!(refused(&menu("option \"Team\"")), "");
    let changing = menu(
        "if true:\n          option \"Team\"\n        for id in [\"pro\"] key=id:\n          option id",
    );
    assert_eq!(refused(&changing), "");
}

#[test]
fn a_select_takes_headings_and_second_lines() {
    let select = "select aria-label=\"Plan\":
        optgroup label=\"Paid\":
          option value=\"team\":
            text \"Team\"
            text \"Ten people\"";
    let mut plan = view(select);
    assert_eq!(refused(&plan), "");
    // Any other text with rows is no plan of the compiler's.
    let tag = plan.strings.iter().position(|s| s == "option").unwrap();
    plan.strings.set(tag, "p");
    assert!(refused(&plan).contains("Rows"), "{}", refused(&plan));
}

#[test]
fn a_refusal_names_each_place_once() {
    let plan = plan(
        "component App:\n  view:\n    column:\n      text \"a\" box-shadow=\"0 1px 2px #000\"\n      text \"b\" box-shadow=\"none\"\n",
    );
    let refusals = admit(&plan, &App::default()).unwrap_err();
    assert_eq!(refusals.len(), 1, "{refusals:?}");
    assert_eq!(refusals[0].sites.len(), 2);
}

#[test]
fn a_window_reads_its_size_and_rejects_nonsense() {
    let dir = tempfile::tempdir().unwrap();
    let write = |window: &str| {
        let json = format!(
            r#"{{"app":{{"id":"a.b","name":"A"}},"host":{{"windows":{{"window":{window}}}}}}}"#
        );
        std::fs::write(dir.path().join("app.json"), json).unwrap();
        describe(dir.path(), false)
    };
    let app = write(r#"{"width":400,"minWidth":500}"#).unwrap();
    assert_eq!((app.window.width, app.window.min_width), (500., 500.));
    let kept = write(r#"{"keepRunning":true}"#).unwrap();
    assert!(kept.window.keep_running && !app.window.keep_running);
    let hides = plan("component App:\n  action go:\n    hideWindow()\n  view:\n    button press=go:\n      text \"Go\"\n");
    assert_eq!(admit(&hides, &kept).unwrap(), Runner::Standard);
    // A second start has to find the window, so the smallest program will not do.
    assert_eq!(admit(&hello().1, &kept).unwrap(), Runner::Standard);
    assert!(write(r#"{"keepRunning":"yes"}"#)
        .unwrap_err()
        .contains("boolean"));
    assert!(write(r#"{"width":0}"#).unwrap_err().contains("width"));
    assert!(write(r#"{"depth":3}"#).unwrap_err().contains("depth"));
}

#[test]
fn seeded_an_overlay_has_no_size_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let write = |window: &str| {
        let json = format!(
            r#"{{"app":{{"id":"a.b","name":"A"}},"host":{{"windows":{{"window":{window}}}}}}}"#
        );
        std::fs::write(dir.path().join("app.json"), json).unwrap();
        describe(dir.path(), false)
    };
    let app = write(r#"{"kind":"overlay","keepRunning":true}"#).unwrap();
    assert_eq!(app.window.kind, WindowKind::Overlay);
    // It has no taskbar button, so a second start has to find it.
    let over = write(r#"{"kind":"overlay"}"#).unwrap();
    let plan = hello().1;
    assert!(keeps(&over, &plan));
    let runner = admit(&plan, &over).unwrap();
    assert_eq!(runner, Runner::Standard);
    let art = Art::collect(dir.path(), &plan).unwrap();
    let bytes = encode(&over, &plan, &art).unwrap();
    assert_eq!(decode(&bytes, runner).unwrap().0, over);

    for size in ["width", "height", "minWidth", "minHeight"] {
        let refused = write(&format!(r#"{{"kind":"overlay","{size}":960}}"#)).unwrap_err();
        let named = format!("Remove host.windows.window.{size}.");
        assert!(refused.starts_with(&named), "{refused}");
    }
    let refused = write(r#"{"kind":"framed"}"#).unwrap_err();
    assert!(refused.contains("expected `overlay`"), "{refused}");
    // Every other app's package stays as it was.
    let framed = serde_json::to_value(write(r#"{"width":960}"#).unwrap()).unwrap();
    assert!(framed["window"].get("kind").is_none(), "{framed}");
}

#[test]
fn seeded_an_app_id_cannot_leave_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    for id in ["..", "a/b.c", "a..b", "con.app", "a.b ", "plain"] {
        let json = serde_json::json!({"app": {"id": id, "name": "A"}});
        std::fs::write(dir.path().join("app.json"), json.to_string()).unwrap();
        assert!(describe(dir.path(), false).is_err(), "{id}");
    }
}

#[test]
#[cfg(feature = "surfaces")]
fn a_canvas_needs_its_own_drawer() {
    let dir = tempfile::tempdir().unwrap();
    let app = r#"{"app": {"id": "a.b"}, "surfaces": {"meter": "meter_view::Meter"}}"#;
    std::fs::write(dir.path().join("app.json"), app).unwrap();
    let app = describe(dir.path(), false).unwrap();
    let canvas = view(r#"canvas surface=meter() width=320 height=200 aria-label="Surface""#);
    assert_eq!(admit(&canvas, &app).unwrap(), Runner::Standard);
    assert!(refused(&canvas).contains("meter"));
    let keyboard = |mode| {
        let page = plan(&format!(
            r#"component App:
  state typing = false
  view:
    canvas surface=meter() inputmode=(typing ? "{mode}" : "none") aria-label="Meter"
"#
        ));
        admit(&page, &app)
    };
    assert_eq!(keyboard("text").unwrap(), Runner::Standard);
    let errors = keyboard("email").unwrap_err();
    assert!(errors.iter().any(|r| r.message.contains("inputmode")));
    assert!(refused(&view(r#"view inputmode="text""#)).contains("InputMode"));
    let canvas = plan(
        r#"component App:
  state failure = ""
  action failed(why: string):
    failure = why
  view:
    column:
      canvas surface=meter(level=1) error=failed width=32 height=20 aria-label="Meter"
      text failure
"#,
    );
    let bytes = encode(&app, &canvas, &Art::default()).unwrap();
    let (read, _, _) = decode(&bytes, Runner::Standard).unwrap();
    assert_eq!(read.surfaces, ["meter"]);
}

#[test]
fn seeded_a_hint_is_text_that_a_button_names() {
    let page = |hint: &str| {
        view(&format!(
            "button \"Save\" interestfor=\"tip\"\n      {hint}"
        ))
    };
    let text = r#"text "Saves a copy" id="tip" popover="hint""#;
    for hint in [
        text,
        r#"text "Saves a copy" id="tip" popover="manual" role="tooltip" position-area="right""#,
        "column id=\"tip\" popover=\"hint\" width=200:\n        row:\n          text \"Save\"",
    ] {
        assert_eq!(
            admit(&page(hint), &App::default()).unwrap(),
            Runner::Standard
        );
    }
    for (hint, reason) in [
        (
            "column id=\"tip\" popover=\"hint\":\n        text \"Save\" tabindex=0",
            "`tabindex`",
        ),
        (
            "column id=\"tip\" popover=\"hint\":\n        button \"More\"",
            "Put only `text`",
        ),
        (&format!("{text} tabindex=0"), "`tabindex`"),
        (
            &format!("{text}\n      text \"Other\" id=\"other\" popover=\"hint\""),
            "only as the menu of a button",
        ),
        (
            &format!("{text}\n      button \"Icon\" -exact-menu=\"status\" popovertarget=\"tip\""),
            "only as the menu of a button",
        ),
    ] {
        let refused = refused(&page(hint));
        assert!(refused.contains(reason), "{refused}");
    }
    let computed = plan("component App:\n  state right = true\n  view:\n    column:\n      button \"Save\" interestfor=\"tip\"\n      text \"Saves a copy\" id=\"tip\" popover=\"hint\" position-area=(right ? \"right\" : \"left\")\n");
    assert!(refused(&computed).contains("a literal `position-area`"));
}

#[test]
fn seeded_the_delays_of_a_hint_are_in_the_package() {
    let folder = tempfile::tempdir().unwrap();
    let app = |tooltips: &str| {
        let json = format!(r#"{{"app":{{"id":"org.example.hint"}},"web_tooltips":{tooltips}}}"#);
        std::fs::write(folder.path().join("app.json"), json).unwrap();
        describe(folder.path(), false)
    };
    let slow = app(r#"{"focus_delay_ms":800,"placement":"below"}"#).unwrap();
    assert_eq!(slow.hints, [None, Some(800)]);
    let plan = view(
        "button \"Save\" interestfor=\"tip\"\n      text \"Saves\" id=\"tip\" popover=\"hint\"",
    );
    let bytes = encode(&slow, &plan, &Art::default()).unwrap();
    assert_eq!(decode(&bytes, Runner::Standard).unwrap().0, slow);
    let found = app(r#"{"hover_delay_ms":-1}"#).unwrap_err();
    assert!(found.contains("web_tooltips.hover_delay_ms"), "{found}");
}

#[test]
fn seeded_an_app_that_keeps_data_needs_its_own_id() {
    let plan = plan("component App:\n  state n = 0 persist\n  view:\n    text `${n}`\n");
    let folder = tempfile::tempdir().unwrap();
    let app = describe(folder.path(), false).unwrap();
    let refusals = admit(&plan, &app).unwrap_err();
    assert!(refusals[0].message.contains("app.id"), "{refusals:?}");
    assert!(admit(&hello().1, &app).is_ok());
    let app = App {
        id: "com.example.counter".into(),
        ..app
    };
    assert_eq!(admit(&plan, &app).unwrap(), Runner::Standard);
}

#[test]
fn seeded_the_app_must_start_on_a_page_it_has() {
    let (app, plan) = hello();
    let app = App {
        start: "/settings".into(),
        ..app
    };
    let refusals = admit(&plan, &app).unwrap_err();
    assert!(refusals[0].message.contains("start_url"), "{refusals:?}");
}

#[test]
fn seeded_only_a_get_or_a_post_loads_a_page() {
    let app = App {
        id: "com.example.search".into(),
        start: "/".into(),
        ..App::default()
    };
    let source = |lines: &str, body: &str| {
        plan(&format!(
            "source search(query: string) -> string:\n  url \"https://example.com/search\"\n{lines}\ncomponent App:\n{body}\n"
        ))
    };
    let read =
        "  state typed = \"cats\"\n  resource found = search(typed)\n  view:\n    text found";
    for lines in [
        "  method \"POST\"\n  body json\n  readonly\n",
        "  method \"POST\"\n  body json\n",
        "  method \"POST\"\n",
    ] {
        assert_eq!(
            admit(&source(lines, read), &app).unwrap(),
            Runner::Standard,
            "{lines}"
        );
    }
    let patch = "  method \"PATCH\"\n  body json\n";
    let refusals = admit(&source(patch, read), &app).unwrap_err();
    assert!(refusals[0].message.contains("action"), "{refusals:?}");
    let write = "  mutation found as shape string\n  action go:\n    send found = search(\"a\")\n  view:\n    button press=go:\n      text \"Go\"";
    assert_eq!(
        admit(&source(patch, write), &app).unwrap(),
        Runner::Standard
    );
}

/// A popover that is not a menu of the notification area would never open.
#[test]
fn seeded_a_status_item_is_accepted_with_its_menu_alone() {
    const PAGE: &str = r#"component App:
  action hide:
    hideWindow()
  view:
    column -exact-menu-remove="status-quit":
      button -exact-menu="status" aria-label="Tools" title="Tools" popovertarget="tools" press=hide:
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        button press=hide popovertarget="tools" popovertargetaction="hide":
          text "Hide"
        hr
"#;
    let app = App::default();
    let accepted = plan(PAGE);
    assert_eq!(admit(&accepted, &app).unwrap(), Runner::Standard);
    // A second start has to find the hidden window.
    assert!(keeps(&app, &accepted));
    for (from, to, reason) in [
        ("\"status\" aria", "\"file\" aria", "only for a button with"),
        ("-exact-menu=\"status\" ", "", "only for a button with"),
        (
            "popovertarget=\"tools\" press",
            "press",
            "opens a popover only as the menu",
        ),
        (
            "role=\"menu\"",
            "role=\"dialog\"",
            "opens a popover only as the menu",
        ),
        (
            "popovertarget=\"tools\" popovertargetaction=\"hide\"",
            "popovertarget=\"tools\"",
            "opens a popover only as the menu",
        ),
    ] {
        assert!(PAGE.contains(from), "{from}");
        let message = refused(&plan(&PAGE.replace(from, to)));
        assert!(message.contains(reason), "{to}: {message}");
    }
}

/// The plain program has no menu bar, and no program receives the Windows key.
#[test]
fn seeded_a_menu_bar_needs_the_standard_program_and_keys_that_windows_sends() {
    let app = App::default();
    let page = |attributes: &str| {
        let source = format!(
            "component App:\n  state n = 0\n  action go:\n    n = 1\n  view:\n    column -exact-menu-keys=\"close-window=none\":\n      button \"Go\" {attributes} press=go\n"
        );
        plan(&source)
    };
    for (attributes, runner) in [
        ("", Runner::Plain),
        ("-exact-menu=\"file separator\"", Runner::Standard),
        ("-exact-menu=\"menu(Tools)\"", Runner::Standard),
        ("aria-keyshortcuts=\"Meta+S Control+S\"", Runner::Standard),
        ("aria-keyshortcuts=\"Alt+ArrowLeft\"", Runner::Standard),
    ] {
        assert_eq!(admit(&page(attributes), &app).unwrap(), runner);
    }
    for keys in [
        "\"Meta+S\"",
        "\"Alt+S\"",
        "\"F10\"",
        "(n == 0 ? \"Control+S\" : \"Meta+S\")",
    ] {
        let message = refused(&page(&format!("aria-keyshortcuts={keys}")));
        assert!(message.contains("Write `Mod`"), "{message}");
    }
}

#[test]
fn only_an_app_with_a_stream_needs_the_streams_program() {
    let feed = |header: &str| {
        plan(&format!(
            "source edits() -> string:\n  url \"https://example.test/edits\"\n{header}component App:\n  resource event = edits() as shape string else empty()\n  view:\n    text event\n"
        ))
    };
    let (mut app, _) = hello();
    let header = "  header \"Authorization\" \"Bearer x\"\n";
    for header in ["", header] {
        assert_eq!(admit(&feed(header), &app).unwrap(), Runner::Standard);
    }
    app.streams = "event record - - 60000 0 0".into();
    let bytes = encode(&app, &feed(header), &Art::default()).unwrap();
    assert_eq!(decode(&bytes, Runner::Streams).unwrap().0, app);
    assert!(decode(&bytes, Runner::Web).is_err());
    // A WebSocket needs the program that opens one.
    let socket = plan(
        "source feed() -> string:\n  url \"wss://example.test/feed\"\nsource say(text: string) -> bool:\n  socket feed\n  body json\ncomponent App:\n  mutation said as shape bool\n  resource event = feed() as shape string else empty()\n  action speak:\n    send said = say(\"more\")\n  view:\n    text event\n",
    );
    assert!(refused(&socket).contains("Windows cannot send `GET wss://"));
    let mut opened = app.clone();
    opened.streams = "event record - - 60000 0 socket".into();
    let bytes = encode(&opened, &socket, &Art::default()).unwrap();
    assert!(decode(&bytes, Runner::Sockets).is_ok());
    assert!(decode(&bytes, Runner::Streams).is_err());
    let secret = header.replace("Bearer x", "Bearer {secret:token}");
    assert!(admit(&feed(&secret), &app).is_err());
    let rows = exact_linux_api::Binding {
        version: 1,
        url: "https://example.test/edits".into(),
        rows: Vec::new(),
    };
    let app = App {
        local: Some(rows),
        ..app
    };
    let refusals = format!("{:?}", admit(&feed(""), &app).unwrap_err());
    assert!(
        refusals.contains("Sample rows cannot answer a stream"),
        "{refusals}"
    );
}

#[test]
fn a_read_and_a_picture_send_their_headers() {
    let photo = |shape: &str, value: &str| {
        plan(&format!(
            "source thumb(token: string) -> {shape}:\n  url \"https://photos.example/a\"\n  header \"Authorization\" \"{value}\"\ncomponent App:\n  resource picture = thumb(\"t\")\n  view:\n    text \"Photo\"\n"
        ))
    };
    let (app, _) = hello();
    let image = photo("Image", "Bearer {token}");
    assert_eq!(admit(&image, &app).unwrap(), Runner::Standard);
    assert_eq!(refused(&photo("string", "Bearer {token}")), "");
    for shape in ["Image", "string"] {
        let secret = photo(shape, "Bearer {secret:token}");
        assert!(admit(&secret, &app).is_err());
    }
}

#[test]
fn windows_shapes_each_run_in_its_language() {
    let plan = view("text lang=\"en\":\n        text \"Read \"\n        text \"骨\" lang=\"ja\"");
    assert_eq!(refused(&plan), "");
}

#[test]
fn windows_accepts_room_between_lines() {
    for height in ["calc(1lh + 4px)", "-exact-gap(4px)"] {
        let p = view(&format!("text \"one\" line-height=\"{height}\""));
        assert_eq!(refused(&p), "");
    }
}
