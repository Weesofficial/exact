use std::{fs, path::Path};

const CONTRACT: &str = include_str!("declared-split.contract");
fn app_at(dir: &Path, source: &str) {
    super::generate::write_app(dir, include_str!("history-app.json"), source);
}

fn publish(app: &Path, development: bool) -> std::path::PathBuf {
    let out = app.join(if development { "dev" } else { "release" });
    super::publish(app, &out, development);
    out
}

fn pane<'a>(html: &'a str, test_id: &str) -> &'a str {
    let test = format!("data-testid=\"{test_id}\"");
    let index = html.find(&test).expect(&test);
    let open = html[..index].rfind('<').unwrap();
    let end = index + html[index..].find('>').unwrap();
    &html[open..end]
}

fn assert_top(html: &str) {
    assert!(
        pane(html, "list").contains("data-route-top=\"false\""),
        "cold list carries the non-top fact"
    );
    assert!(
        pane(html, "pane-first").contains("data-route-top=\"true\""),
        "cold detail carries the top fact"
    );
}

#[test]
fn declared_split_has_separate_top_markup() {
    let temp = tempfile::tempdir().unwrap();
    let requested = std::env::var_os("EXACT_DECLARED_SPLIT_SITE").map(std::path::PathBuf::from);
    let directory = requested.as_deref().unwrap_or_else(|| temp.path());
    app_at(directory, CONTRACT);
    for development in [false, true] {
        let out = publish(directory, development);
        let html = fs::read_to_string(out.join("first/index.html")).unwrap();
        assert_top(&html);
        assert!(
            html.contains("[data-route-top=false]"),
            "live readers select the top fact"
        );
    }
    if requested.is_some() {
        let source = CONTRACT.replacen(
            "component App:\n",
            "component App:\n  state room = false\n  action grow:\n    room = true\n  action shrink:\n    room = false\n",
            1,
        );
        let extent = "              text \"Detail extent\" height=900 min-height=900\n";
        assert_eq!(source.matches(extent).count(), 1);
        let source = source.replacen(extent, "              if room:\n                text \"Detail extent\" height=900 min-height=900\n              else:\n                text \"Short detail\" height=210 min-height=210\n            button press=grow testId=\"grow\":\n              text \"Grow detail\"\n            button press=shrink testId=\"shrink\":\n              text \"Shrink detail\"\n", 1);
        fixture(directory, "waiting", &source);
        for rows in [8, 64] {
            for scroll in [false, true] {
                for tabs in [false, true] {
                    let name = format!("law-{rows}-{scroll}-{tabs}");
                    fixture(directory, &name, &law(rows, scroll, tabs));
                }
            }
        }
    }
}

#[test]
fn declared_split_byte_record() {
    let temp = tempfile::tempdir().unwrap();
    let requested = std::env::var_os("EXACT_DECLARED_SPLIT_PRICES").map(std::path::PathBuf::from);
    let directory = requested.as_deref().unwrap_or_else(|| temp.path());
    let modal = " navigationPresentation=\"modal\"";
    let width = " navigationSplit=280";
    assert_eq!(CONTRACT.matches(modal).count(), 1);
    assert_eq!(CONTRACT.matches(width).count(), 1);
    let comparable = CONTRACT.replacen(modal, "", 1);
    fixture(directory, "price-split", &comparable);
    fixture(
        directory,
        "price-unsplit",
        &comparable.replacen(width, "", 1),
    );

    let measured = measure(directory, "");
    if requested.is_some() {
        println!("{}", serde_json::to_string_pretty(&measured).unwrap());
    }
    let recorded = serde_json::from_str(include_str!("declared-split-bytes.json")).unwrap();
    let changes = moved_deltas(&measured, &recorded);
    assert!(
        changes.is_empty(),
        "paired split byte delta differs in {changes:?}"
    );
    assert_eq!(
        moved_deltas(&measure(directory, "route"), &recorded),
        ["development", "release"],
        "one route script byte moves both paired deltas"
    );
    assert!(
        moved_deltas(&measure(directory, "host"), &recorded).is_empty(),
        "one shared host byte preserves the paired development delta"
    );
}

fn measure(directory: &Path, seed: &str) -> serde_json::Value {
    let output = std::process::Command::new("bun")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("declared-split-bytes.mjs"))
        .arg(directory)
        .arg(seed)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn moved_deltas(measured: &serde_json::Value, recorded: &serde_json::Value) -> Vec<&'static str> {
    ["development", "release"]
        .into_iter()
        .filter(|profile| {
            measured["profiles"][profile]["delta"] != recorded["profiles"][profile]["delta"]
        })
        .collect()
}

#[test]
#[ignore = "the browser checks publish named split fixtures"]
fn declared_split_regression_publication() {
    let Ok(directory) = std::env::var("EXACT_DECLARED_SPLIT_SITE") else {
        return;
    };
    let name = std::env::var("EXACT_DECLARED_SPLIT_VARIANT").unwrap();
    let source = match name.as_str() {
        "panel-scroll" => CONTRACT.replacen(
            "            scroll height=170 overflow=\"auto\" testId=\"detail-scroll\":\n              text \"Detail extent\" height=900 min-height=900",
            "            column testId=\"disclosure\":\n              scroll height=170 overflow=\"auto\" testId=\"detail-scroll\":\n                text \"Detail extent\" height=900 min-height=900",
            1,
        ),
        "virtual-root" => LIST_PRESS
            .replacen(
                "column navigationKey=`${visit.id}` navigationSplit=280 position=\"absolute\" inset=0",
                "list virtualized=true height=360 navigationKey=`${visit.id}` navigationSplit=280",
                1,
            )
            .replacen(
                "            button press=next testId=\"next\":\n              text \"Open next\"",
                "            for item in range(8) key=item:\n              button press=next height=40:\n                text `Open next ${item}`",
                1,
            ),
        "visible-child" => CONTRACT.replacen(
            "            text \"/*split-top{*/\"",
            "            link href=\"/second\" visibility=\"visible\" position=\"absolute\" z-index=2 testId=\"visible-link\":\n              text \"Escaping link\"\n            table:\n              tbody visibility=\"collapse\" testId=\"collapsed\":\n                tr:\n                  td:\n                    text \"Collapsed\"\n            text \"/*split-top{*/\"",
            1,
        ),
        "retained-tab-8" => retained_tab(8),
        "retained-tab-64" => retained_tab(64),
        "list-wait" => CONTRACT
            .replacen("component App:\n", "component App:\n  state room = false\n  action growList:\n    room = true\n", 1)
            .replacen("              text \"List extent\" height=900 min-height=900", "              if room:\n                text \"Long list\" height=900 min-height=900\n              else:\n                text \"Short list\" height=170 min-height=170", 1)
            .replacen("            button press=second testId=\"more\":", "            button press=growList testId=\"grow-list\":\n              text \"Grow list\"\n            button press=second testId=\"more\":", 1)
            .replacen("testId=\"detail-scroll\"", "tabindex=0 testId=\"detail-scroll\"", 1),
        "modal-tabs" => MODAL_TABS.to_owned(),
        "empty-tabs" => EMPTY_TABS.to_owned(),
        "shared-root" => EMPTY_TABS.replacen("split Two ", "split One ", 1),
        // Share every arm, including the fallback, so no inline visit supplies a navigation key.
        "shared-stack" => EMPTY_TABS
            .replace(" empty=Nothing", "")
            .replace("split Two ", "split One ")
            .replace("\"/thing\" Thing", "\"/thing\" Item")
            .replace("        outlet", "          NotFound(url=\"\")\n        outlet")
            .replace("      button `${count}`", "      Card():\n        button `${count}`")
            + "\ncomponent Card:\n  slot\n  view:\n    column:\n      children\n",
        tabs @ ("authored-tabs" | "flat-tabs") => {
            let visits = r#"for visit in tab.stack key=visit.id:
            column navigationKey=`${visit.id}` position="absolute" inset=0:
              if visit.name == "one":
                One()
              if visit.name == "two":
                Two()
              if visit.name == "item":
                Item()
              if visit.name == "thing":
                Thing()
"#;
            let (panel, visits) = if tabs == "flat-tabs" {
                ("", visits.to_owned())
            } else {
                (
                    "column role=\"tabpanel\" id=`panel-${tab.name}` position=\"absolute\" inset=0 inert=(tab.name != nav.tab):\n            ",
                    visits.replace("\n", "\n  "),
                )
            };
            EMPTY_TABS
                .replace(" empty=Nothing", "")
                .replace("height=400", "width=640 height=400")
                .replacen(
                    "  state count = 0\n",
                    "  state count = 0\n  state level = 0\n  action keep(value: number):\n    level = value\n",
                    1,
                )
                .replacen(
                    "      button `${count}` testId=\"press\" press=more\n",
                    "      button `${count}` testId=\"press\" press=more\n      input type=\"range\" min=0 max=100 width=200 height=20 value=level change=keep aria-label=\"Level\"\n",
                    1,
                )
                .replacen(
                    "        outlet\n",
                    &format!("        for tab in nav.tabs key=tab.name:\n          {panel}{}\n", visits.trim_end()),
                    1,
                )
        }
        "shared-detail" => EMPTY_TABS.replacen("\"/thing\" Thing", "\"/thing\" Item", 1),
        "field-tab" | "shared-field" => {
            let (first, second) = EMPTY_TABS.split_once("component Two:\n").unwrap();
            let second = second
                .replacen("  action more:", "  state draft = \"\"\n  state name = \"style\"\n  action edit(value: string):\n    draft = value\n  action more:", 1)
                .replacen("column width=\"100%\" height=\"100%\" padding-top=40:\n      button `${count}` testId=\"press\" press=more", "input value=draft input=edit submit=more aria-label=\"Search\" id=name margin-top=40 testId=\"press\"", 1);
            let source = format!("{first}component Two:\n{second}");
            if name == "shared-field" {
                source.replace("split One ", "split Two ")
            } else {
                source
            }
        }
        "guarded-tab" => format!(
            "type Auth = {{ ok: bool }}\nsource check() -> Auth:\n  url \"https://session.example/check\"\n{}",
            EMPTY_TABS
                .replacen("routes nav:", "routes nav pending=Nothing:", 1)
                .replacen("empty=Nothing:\n    item", "empty=Nothing:\n    when auth.ok else redirect two\n    item", 1)
                .replacen("component App:\n", "component App:\n  resource auth = check() as shape Auth else empty()\n", 1)
        ),
        "root-replace" => CONTRACT
            .replacen("  action rename:", "  action replaceRoot:\n    nav = replace(nav, \"/?q=new\")\n  action rename:", 1)
            .replacen("            scroll height=170", "            button press=replaceRoot testId=\"replace-root\":\n              text \"Replace root\"\n            text searchParam(top(nav), \"q\") testId=\"root-query\"\n            scroll height=170", 1),
        "list-press" => LIST_PRESS.to_owned(),
        "viewport" => law(8, false, true).replacen(
            "component App:\n",
            "type Window = { width: number }\ncomponent App:\n  resource viewport = exactViewport() as shape Window\n",
            1,
        ).replace("text \"Other\"", "text `${viewport.width}`"),
        _ => panic!("unknown split fixture {name}"),
    };
    fixture(Path::new(&directory), &name, &source);
}

fn fixture(directory: &Path, name: &str, source: &str) {
    let app = directory.join(name);
    app_at(&app, source);
    for development in [false, true] {
        publish(&app, development);
    }
}

const LIST_PRESS: &str = r#"routes nav:
  home "/" render=build:
    detail "/detail" render=build
    next "/next" render=build
  notfound render=build
component App:
  action next:
    nav = push(nav, "/next")
  view:
    main navigationKey=`${top(nav).id}` position="relative" min-height=300:
      for visit in stack(nav) key=visit.id:
        if visit.name == "home":
          column navigationKey=`${visit.id}` navigationSplit=280 position="absolute" inset=0 testId="list":
            button press=next testId="next":
              text "Open next"
        if visit.name == "detail" || visit.name == "next":
          column navigationKey=`${visit.id}` position="absolute" inset=0 testId="detail":
            text visit.name
        if visit.name == "notfound":
          text "Missing"
"#;

const MODAL_TABS: &str = r#"routes nav:
  tab home "/" render=build:
    sheet "/sheet" render=build
  tab other "/other" render=build:
    detail "/detail" render=build
  notfound render=build
component App:
  action other:
    nav = select(nav, "other")
  action detail:
    nav = push(nav, "/detail")
  action sheet:
    nav = push(nav, "/sheet")
  view:
    main navigationKey=`${top(nav).id}` position="relative" min-height=400:
      button press=other position="relative" z-index=2 testId="tab-other":
        text "Other tab"
      for tab in nav.tabs key=tab.name:
        for visit in tab.stack key=visit.id:
          if visit.name == "home" || visit.name == "sheet":
            column navigationKey=`${visit.id}` navigationPresentation="modal" position="absolute" inset=0:
              button press=sheet testId="open-sheet":
                text "Open sheet"
          if visit.name == "other":
            column navigationKey=`${visit.id}` navigationSplit=280 position="absolute" inset=0 testId="other-list":
              button press=detail testId="open-detail":
                text "Open detail"
          if visit.name == "detail":
            column navigationKey=`${visit.id}` position="absolute" inset=0 testId="other-detail":
              text "Detail"
      if top(nav).name == "notfound":
        text "Missing"
"#;

const EMPTY_TABS: &str = r#"routes nav:
  tab one "/" split One width=240 minWidth=600 minPane=200 maxPane=400 empty=Nothing:
    item "/item" Item
  tab two "/two" split Two width=240 minWidth=600 minPane=200 maxPane=400 empty=Nothing:
    thing "/thing" Thing
  notfound NotFound
component App:
  action one:
    nav = select(nav, "one")
  action two:
    nav = select(nav, "two")
  action renew:
    nav = reset(nav, "/")
  action open:
    nav = push(nav, nav.tab == "one" ? "/item" : "/thing")
  action close:
    nav = back(nav)
  view:
    row:
      main position="relative" height=400 testId="main":
        row width=640 height=30 position="relative" z-index=3:
          button "One" press=one
          button "Two" press=two
          button "Renew" press=renew
          button "Open" press=open
          button "Back" press=close
        outlet
component One:
  state count = 0
  action more:
    count = count + 1
  view:
    column width="100%" height="100%" padding-top=40:
      button `${count}` testId="press" press=more
component Two:
  state count = 0
  action more:
    count = count + 1
  view:
    column width="100%" height="100%" padding-top=40:
      button `${count}` testId="press" press=more
component Nothing:
  view:
    text "Nothing selected"
component Item:
  view:
    text "Item"
component Thing:
  view:
    text "Thing"
component NotFound:
  props:
    url: string
  view:
    text url
"#;

fn retained_tab(rows: usize) -> String {
    law(rows, true, true)
        .replacen("first \"/first\" render=build", "first \"/first\" render=request", 1)
        .replacen("  action rename:", "  action choose(name: string):\n    nav = select(nav, name)\n  action rename:", 1)
        .replacen("role=\"tab\" aria-controls=\"panel-home\":", "role=\"tab\" aria-controls=\"panel-home\" press=choose(\"home\") testId=\"tab-home\":", 1)
        .replacen("role=\"tab\" aria-controls=\"panel-other\":", "role=\"tab\" aria-controls=\"panel-other\" press=choose(\"other\") testId=\"tab-other\":", 1)
        .replace("scroll height=170 overflow=\"auto\" testId=\"list-scroll\"", "column height=170 testId=\"list-content\"")
        .replace("testId=`retained-${item}`", "height=100 min-height=100 testId=`retained-${item}`")
}

fn law(rows: usize, scroll: bool, tabs: bool) -> String {
    let detail = "              text \"Detail extent\" height=900 min-height=900\n";
    assert_eq!(CONTRACT.matches(detail).count(), 1);
    let mut source = CONTRACT.replacen(
        detail,
        &format!("              for item in range({rows}) key=item:\n                text `${{item}}` testId=`retained-${{item}}`\n"),
        1,
    );
    if !scroll {
        assert_eq!(
            source
                .matches("scroll height=170 overflow=\"auto\"")
                .count(),
            2
        );
        source = source.replace("scroll height=170 overflow=\"auto\"", "column height=170");
    }
    if tabs {
        source = source.replacen(
            "  notfound render=build\n",
            "  tab other \"/other\" render=build\n  notfound render=build\n",
            1,
        );
        let stack = "      for visit in stack(nav) key=visit.id:\n";
        assert_eq!(source.matches(stack).count(), 1);
        let (prefix, rows) = source.split_once(stack).unwrap();
        let mut nested = String::from(prefix);
        nested.push_str("      row role=\"tablist\":\n        button role=\"tab\" aria-controls=\"panel-home\":\n          text \"Home\"\n        button role=\"tab\" aria-controls=\"panel-other\":\n          text \"Other\"\n      for tab in nav.tabs key=tab.name:\n        column role=\"tabpanel\" id=`panel-${tab.name}` position=\"absolute\" inset=0:\n          for visit in tab.stack key=visit.id:\n");
        for row in rows.lines() {
            nested.push_str("    ");
            nested.push_str(row);
            nested.push('\n');
        }
        nested.push_str("            if visit.name == \"other\":\n              column navigationKey=`${visit.id}` position=\"absolute\" inset=0 testId=\"other\":\n                text \"Other\"\n");
        source = nested;
    }
    source
}

#[test]
#[should_panic(expected = "cold list carries the non-top fact")]
fn seeded_split_covered_list_cannot_be_top() {
    let temp = tempfile::tempdir().unwrap();
    app_at(temp.path(), CONTRACT);
    let out = publish(temp.path(), false);
    let html = fs::read_to_string(out.join("first/index.html")).unwrap();
    assert_top(&html);
    let list = pane(&html, "list");
    let anchor = "data-route-top=\"false\"";
    assert_eq!(html.matches(list).count(), 1, "covered list seed: {list:?}");
    let count = list.matches(anchor).count();
    assert_eq!(count, 1, "covered list seed: {anchor:?}");
    let mutated = list.replacen(anchor, "data-route-top=\"true\"", 1);
    assert_top(&html.replacen(list, &mutated, 1));
}

#[test]
fn split_width_belongs_to_stack_root() {
    let width = " navigationSplit=280";
    let detail = " inset=0 width=\"100%\"";
    assert_eq!(CONTRACT.matches(width).count(), 1);
    assert_eq!(CONTRACT.matches(detail).count(), 1);
    let source = CONTRACT
        .replacen(width, "", 1)
        .replacen(detail, &format!("{width}{detail}"), 1);
    assert_width_refused(&source);
}

#[test]
fn split_width_on_an_unreached_pane_is_refused() {
    let source = CONTRACT
        .replacen(" navigationSplit=280", "", 1)
        .replacen(
            "        if visit.name == \"sheet\"",
            "        if visit.name == \"first\" && label == \"updated\"\n          column navigationKey=`${visit.id}` navigationSplit=280 testId=\"late-split\"\n            text \"Late split\"\n        if visit.name == \"sheet\"",
            1,
        );
    assert_width_refused(&source);
}

fn assert_width_refused(source: &str) {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    app_at(app, source);
    for development in [false, true] {
        let out = app.join("invalid");
        let result = exact_static_web::build(&super::publication(app, &out, development));
        assert_ne!(
            result.exit_code, 0,
            "a detail's width cannot select split support"
        );
        assert!(result.findings.iter().any(|finding| finding
            .message
            .contains("navigationSplit belongs on the stack's root visit pane")));
        assert!(!out.exists(), "a refused split publishes nothing");
    }
}

#[test]
fn a_static_split_publishes_its_cold_list() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let source = r#"routes nav
  home "/" render=build
    detail "/detail" render=build
  notfound render=build
component App
  view
    main navigationKey=`${top(nav).id}` position="relative" min-height=300
      for visit in stack(nav) key=visit.id
        if visit.name == "home"
          column navigationKey=`${visit.id}` navigationSplit=280 position="absolute" inset=0 testId="list"
            link href="/detail"
              text "Detail"
        if visit.name == "detail"
          column navigationKey=`${visit.id}` position="absolute" inset=0 testId="detail"
            text "Detail"
        if visit.name == "notfound"
          text "Missing"
"#;
    app_at(app, source);
    for development in [false, true] {
        let html = fs::read_to_string(publish(app, development).join("detail/index.html")).unwrap();
        assert!(pane(&html, "list").contains("data-route-list=\"280\""));
        assert!(html.contains("@media (min-width:900px)"));
    }
}

const PUSHING_LIST: &str = r#"routes nav
  tab home "/" render=build
    detail "/detail" render=build
  notfound render=build
component App
  action next
    nav = push(nav, "/detail")
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` position="relative" min-height=300
      for visit in stack(nav) key=visit.id
        if visit.name == "home"
          list virtualized=true height=240 navigationKey=`${visit.id}` testId="list"
            for item in range(3) key=item
              button press=next height=40
                text `Open detail ${item}`
        if visit.name == "detail"
          column navigationKey=`${visit.id}` testId="detail"
            button press=back
              text "Back"
        if visit.name == "notfound"
          text "Missing"
"#;

fn has_published_split(html: &str) -> (bool, bool) {
    (
        html.contains("data-route-list"),
        html.contains("@media (min-width:900px)"),
    )
}

#[test]
fn published_pushing_list_requires_a_declared_split() {
    let temp = tempfile::tempdir().unwrap();
    let anchor = " testId=\"list\"";
    assert_eq!(PUSHING_LIST.matches(anchor).count(), 1);
    for (name, declaration) in [("plain", ""), ("seed", " navigationSplit=320")] {
        let app = temp.path().join(name);
        let source = PUSHING_LIST.replacen(anchor, &format!("{declaration}{anchor}"), 1);
        app_at(&app, &source);
        for development in [false, true] {
            let out = publish(&app, development);
            let html = fs::read_to_string(out.join("detail/index.html")).unwrap();
            let split = !declaration.is_empty();
            assert_eq!(has_published_split(&html), (split, split), "{name}");
        }
    }
}

#[test]
fn cold_form_uses_the_visited_routes_width_and_first_detent() {
    let temp = tempfile::tempdir().unwrap();
    let source = CONTRACT.replace(
        r#"sheet "/sheet""#,
        r#"extra "/extra" modal sizing="form" width=640 render=build
    sheet "/sheet" modal sizing="form" width=640 detents="fit-content""#,
    );
    app_at(temp.path(), &source);
    for dev in [false, true] {
        let html = fs::read_to_string(publish(temp.path(), dev).join("sheet/index.html")).unwrap();
        let sheet = pane(&html, "sheet");
        assert!(sheet.contains(r#"data-sheet-width="640""#), "{sheet}");
        assert!(
            sheet.contains(r#"navigationdetent="fit-content""#),
            "{sheet}"
        );
        assert!(!pane(&html, "list").contains("data-sheet-width"));
        assert_eq!(html.matches("--sheet-width:640px").count(), 1);
    }
}

#[test]
fn sheet_local_insets_require_both_a_detent_and_a_reader() {
    let temp = tempfile::tempdir().unwrap();
    for detent in [false, true] {
        for reader in [false, true] {
            let name = format!("sheet-{detent}-{reader}");
            let mut source = CONTRACT.to_owned();
            if detent {
                source = source.replace(
                    r#"testId="sheet""#,
                    r#"testId="sheet" navigationDetent="medium large""#,
                );
            }
            if reader {
                source = source.replace(r#"testId="sheet-heading""#,
                    r#"testId="sheet-heading" padding-top="var(--exact-safe-area-corners-inset-top)" padding-left="var(--exact-safe-area-inset-start)""#);
            }
            fixture(temp.path(), &name, &source);
            for mode in ["dev", "release"] {
                let html =
                    fs::read_to_string(temp.path().join(&name).join(mode).join("sheet/index.html"))
                        .unwrap();
                let alias = "--exact-safe-area-corners-inset-top:var(--exact-safe-area-inset-top)";
                assert_eq!(
                    html.matches(alias).count(),
                    usize::from(reader) + usize::from(reader && detent)
                );
                assert_eq!(
                    html.contains("--exact-safe-area-inset-top:0px"),
                    reader && detent
                );
                assert!(!html.contains("--exact-safe-area-corners-inset-bottom"));
                assert_eq!(html.contains("--exact-safe-area-inset-start:calc("), reader);
                assert_eq!(
                    html.contains(
                        ":where(:root,[data-route-modal][navigationpresentation=modal],[dir=ltr]"
                    ),
                    reader && detent
                );
            }
        }
    }
}

#[test]
fn container_units_use_the_open_split_column() {
    let temp = tempfile::tempdir().unwrap();
    let requested = std::env::var_os("EXACT_DECLARED_SPLIT_SITE").map(std::path::PathBuf::from);
    let directory = requested
        .as_deref()
        .unwrap_or_else(|| temp.path())
        .join("container");
    let source=CONTRACT.replace("            scroll height=170", "            column width=\"50cqw\" height=\"calc(10cqh - env(safe-area-inset-top) / 2)\" testId=`photo-${visit.name}`\n            scroll height=170");
    app_at(&directory, &source);
    for development in [false, true] {
        let out = publish(&directory, development);
        let html = fs::read_to_string(out.join("first/index.html")).unwrap();
        assert!(html.contains("50cqw") && html.contains("10cqh"));
        assert!(
            html.contains("container-type:inline-size"),
            "use the pane as a query container"
        );
    }
}
