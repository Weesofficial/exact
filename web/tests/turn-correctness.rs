use exact_static_web::ColdEntries;
use std::path::{Path, PathBuf};

#[path = "support/blur_redirects.rs"]
mod blur_redirects;
use blur_redirects::change_before_blur;
#[path = "support/script_bytes.rs"]
mod script_bytes;
use script_bytes::{inline_script_sizes, script_failures};

const MANIFEST: (&str, &str) = ("app.json", include_str!("../../apps/hello/app.json"));

fn publish(name: &str, source: &str, development: bool) -> exact_op::Envelope {
    publish_with(name, source, development, |_| {})
}

fn publish_with(
    name: &str,
    source: &str,
    development: bool,
    inspect: impl FnOnce(&Path),
) -> exact_op::Envelope {
    publish_files(
        name,
        source,
        development,
        &[MANIFEST],
        ColdEntries::Automatic,
        inspect,
    )
}

fn publish_files(
    name: &str,
    source: &str,
    development: bool,
    files: &[(&str, &str)],
    entries: ColdEntries,
    inspect: impl FnOnce(&Path),
) -> exact_op::Envelope {
    let dest = std::env::var_os("EXACT_TURN_CASES").map(PathBuf::from);
    // Moving a complete site into the browser fixtures requires the same volume.
    let temp = if let Some(dir) = &dest {
        std::fs::create_dir_all(dir).unwrap();
        tempfile::tempdir_in(dir)
    } else {
        tempfile::tempdir()
    }
    .unwrap();
    for (file, contents) in files {
        std::fs::write(temp.path().join(file), contents).unwrap();
    }
    std::fs::write(temp.path().join("app.contract"), source).unwrap();
    let out = temp.path().join("site");
    let build = exact_static_web::Build {
        app: temp.path().into(),
        out: out.clone(),
        development,
        fragment: None,
    };
    let result = exact_static_web::build_with_cold_entries(&build, entries);
    assert_eq!(result.exit_code, 0, "{name}: {:?}", result.findings);
    inspect(&out);
    if let Some(dest) = dest {
        std::fs::copy(out.join("index.html"), dest.join(format!("{name}.html"))).unwrap();
        let regions = out.join("regions");
        if name.starts_with("member-request-")
            || name.starts_with("blur-") && (regions.is_dir() || out.join("assets").is_dir())
            || !development && name.starts_with("member-selector-") && regions.is_dir()
        {
            std::fs::rename(&out, dest.join(name)).unwrap();
        } else if regions.is_dir() {
            // A stand-alone document still needs its external scripts.
            let site = dest.join(name);
            std::fs::create_dir(&site).unwrap();
            std::fs::rename(regions, site.join("regions")).unwrap();
        }
    }
    result
}

#[test]
fn controlled_event_paths_publish() {
    publish(
        "controls",
        include_str!("fixtures/turn-controls.contract"),
        true,
    );
}

#[test]
#[ignore = "driven by the Chromium publication scope check"]
fn covered_request_direct_entries_publish() {
    assert!(std::env::var_os("EXACT_TURN_CASES").is_some());
    for (mode, development) in [("release", false), ("dev", true)] {
        publish(
            &format!("member-request-direct-{mode}"),
            include_str!("fixtures/covered-request.contract"),
            development,
        );
    }
}

#[test]
fn covered_members_defer_baked_stack_views() {
    let tabs = include_str!("fixtures/covered-request.contract");
    let stack = stack_visit_loop(tabs);
    let value = replace_fixture(
        tabs,
        "      text top(nav).name testId=\"route\"",
        "      text top(nav).name testId=\"route\"\n      text `${nav.tabs.length}` testId=\"tabs\"",
    );
    let frame = replace_fixture(
        tabs,
        "text `${count}` testId=\"count\"",
        "text `${count} ${visit.name}` testId=\"count\"",
    );
    for (name, source, split) in [
        ("cold-tab-view", tabs, true),
        ("cold-stack-view", &stack, true),
        ("cold-router-value", &value, false),
        ("cold-frame-value", &frame, false),
    ] {
        for (mode, dev) in [("release", false), ("dev", true)] {
            let name = format!("member-request-{name}-{mode}");
            publish_with(&name, source, dev, |out| {
                let start = script_bytes::activation::document(out, "index.html");
                assert_eq!(start.contains("regionState={"), split && !dev, "{name}");
            });
        }
    }
}

#[test]
fn native_controls_admit_publication() {
    for node in [
        "select value=draft input=edit aria-label=\"Choice\"\n      option \"A\" value=\"a\"\n      option \"B\" value=\"b\"",
        "input type=\"checkbox\" checked=checked input=keep aria-label=\"Check\"",
    ] {
        let source = format!("component App\n  state draft = \"a\"\n  state checked = false\n  action edit(value: string)\n    draft = \"a\"\n  action keep(value: bool)\n    checked = false\n  view\n    {node}\n");
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("app.json"), include_str!("../../apps/hello/app.json")).unwrap();
        std::fs::write(temp.path().join("app.contract"), source).unwrap();
        let result = exact_static_web::build(&exact_static_web::Build {app:temp.path().into(),out:temp.path().join("site"),development:true,fragment:None});
        println!("CONTROL_ADMISSION={node}: {:?}", result.findings.iter().map(|d| &d.message).collect::<Vec<_>>());
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    }
}

#[test]
fn stateless_instance_cache_fixture_publishes() {
    publish(
        "lifetime",
        include_str!("fixtures/turn-lifetime.contract"),
        true,
    );
}

#[test]
fn enclosed_navigation_fixture_publishes() {
    publish(
        "enclosed",
        include_str!("../../apps/web-fixture/navigation-shell/app.contract"),
        true,
    );
}

#[test]
fn refused_preparation_fixture_publishes() {
    publish(
        "refusal",
        include_str!("fixtures/turn-refusal.contract"),
        true,
    );
}

#[test]
fn covered_owner_fixture_publishes() {
    covered_publications("covered", include_str!("fixtures/turn-covered.contract"));
}

#[test]
fn covered_conditional_owner_fixture_publishes() {
    let source = include_str!("fixtures/turn-covered.contract");
    let from = "for id in (shown ? [0, 1] : [1]) key=id:\n                Editor(id=id)";
    assert_eq!(source.matches(from).count(), 1);
    covered_publications("covered-arm", &source.replace(from, "for id in [0, 1] key=id:\n                if id != 0 || shown:\n                  Editor(id=id)"));
}

/// Expanding a styled view must keep the split and leave no sheet tokens in its modules.
#[test]
fn literal_regions_survive_css_expansion() {
    let source = concat!(
        include_str!("commit-windows/handoff-literal/app.contract"),
        "      text \"End\" height=1800\n      for entry in [\"One\", \"Two\"] key=entry:\n        text entry\n",
    );
    let site = publish_with("literal-css", source, false, |out| {
        for module in std::fs::read_dir(out.join("regions")).expect("split literal routes") {
            let script = std::fs::read(module.unwrap().path()).unwrap();
            assert!(!script.contains(&0x1d));
        }
    });
    assert!(site.result["regions"]["templates"]["detail"].is_string());
}

/// The app places the box, and the page still scrolls there.
#[test]
fn a_page_with_its_own_scroll_box_has_no_literal_regions() {
    let source = include_str!("commit-windows/handoff-literal/app.contract");
    for (own, split) in [
        ("", true),
        (" overflow-y=\"auto\" scroll-restoration=\"manual\"", false),
    ] {
        let source = format!("{source}      column height=40{own}:\n        text \"Own\"\n");
        let site = publish_with("literal-own-box", &source, false, |_| ());
        let detail = &site.result["regions"]["templates"]["detail"];
        assert_eq!(detail.is_string(), split, "{detail}");
    }
}

#[test]
fn release_literal_fixture_publishes() {
    publish(
        "release-literal",
        include_str!("fixtures/turn-release.contract"),
        false,
    );
}

#[test]
fn numeric_derive_style_fixture_publishes() {
    let source = include_str!("root-styles.contract");
    let from = "width=(step == 0 ? 20 : 40)";
    assert_eq!(source.matches(from).count(), 1);
    let source = source.replace(from, "width=size");
    let from = "  derive ink";
    assert_eq!(source.matches(from).count(), 1);
    let source = source.replace(from, "  derive size = step == 0 ? 20 : 40\n  derive ink");
    publish("numeric-style", &source, false);
}

#[test]
fn nested_focus_commit_fixture_publishes() {
    publish("focus", include_str!("fixtures/turn-focus.contract"), true);
}

const FORWARDED_FIELD: &str = r#"
component Wrapper(onExit: action(), keyName: string):
  view:
    column:
      Trigger(onExit=onExit, keyName=keyName)

component Trigger(onExit: action(), keyName: string):
  view:
    column:
      input blur=onExit aria-label="Redirect" testId=keyName
"#;

#[test]
fn route_blur_fixtures_publish() {
    covered_publications(
        "blur-static",
        r#"routes nav:
  home "/" render=build
  about "/about" render=build
  notfound render=build
component App:
  state count = 0
  action leave:
    count = count + 1
    setScheme("light")
  view:
    column:
      input blur=leave aria-label="Name" testId="name"
      text `${count}` testId="count"
"#,
    );
    let source = include_str!("fixtures/turn-blur.contract");
    covered_publications("blur", source);
    let whole = replace_fixture(source, "    showModal(\"notice\")\n", "");
    let whole = replace_fixture(
        &whole,
        "  action pushDetail:",
        "  state saved = nav\n  action pushDetail:\n    saved = nav",
    );
    let whole = replace_fixture(
        &whole,
        "    nav = select(nav, \"other\")",
        "    nav = saved",
    );
    let whole = replace_fixture(
        &whole,
        "    detail \"/detail\"",
        "    detail \"/detail\"\n    later \"/later\"",
    );
    let whole = replace_fixture(
        &whole,
        "  action previous:",
        "  action later:\n    nav = push(nav, \"/later\")\n  action previous:",
    );
    let whole = replace_fixture(
        &whole,
        "      text top(nav).url",
        r#"      button press=later testId="later":
        text "Later"
      text top(nav).url"#,
    );
    covered_publications("blur-whole", &whole);
    let private = replace_fixture(source, "    showModal(\"notice\")\n", "");
    let private = replace_fixture(
        &private,
        "      text top(nav).url",
        r#"      input type="password" aria-label="Password"
      for key in ["private-key"] key=key:
        button press=pushDetail testId="inside":
          text "Detail"
      text top(nav).url"#,
    );
    publish("blur-private-release", &private, false);
    blur_redirects::painted_leaves(source);
    let viewport = replace_fixture(
        source,
        "component App:",
        "type Window = { width: number }\ncomponent App:\n  resource viewport = exactViewport() as shape Window",
    );
    let viewport = replace_fixture(
        &viewport,
        "      text top(nav).url",
        "      text `${viewport.width}` testId=\"width\"\n      text top(nav).url",
    );
    covered_publications("blur-viewport", &viewport);
    let redirect = "    nav = select(nav, \"other\")\n";
    let fragment = replace_fixture(source, redirect, "    nav = go(nav, \"/#summary\")\n");
    let fragment = replace_fixture(
        &fragment,
        "            text e.name",
        "            text e.fragment testId=`fragment-${e.name}`\n            text e.name",
    );
    covered_publications("blur-frag", &fragment);
    blur_redirects::publish_redirects(source, redirect);
    let effects = "    send reply = storeDraft(\"redirect\")\n    showModal(\"notice\")\n";
    assert_eq!(source.matches(redirect).count(), 1);
    assert_eq!(source.matches(effects).count(), 1);
    let dialog = replace_fixture(
        &source.replace(redirect, ""),
        "  action receive:",
        "  action showOther:\n    showModal(\"second\")\n  action receive:",
    );
    let dialog = replace_fixture(
        &dialog,
        r#"      dialog id="notice""#,
        r#"      button press=showOther testId="second-open":
        text "Open second"
      dialog id="second" aria-label="Second" testId="second":
        input focus=receive autofocus=true aria-label="Ordinary" testId="second-field"
      dialog id="notice""#,
    );
    covered_publications("blur-dialog", &dialog);
    let button = replace_fixture(&dialog, "    showModal(\"notice\")\n", "");
    covered_publications("blur-button", &button);
    // Two uses keep the callback in the component frame instead of inlining it.
    let forwarded = replace_fixture(
        &dialog,
        r#"      input blur=redirect aria-label="Redirect" testId="modal-blur""#,
        r#"      Wrapper(onExit=redirect, keyName="modal-blur")
      Wrapper(onExit=receive, keyName="quiet-blur")"#,
    ) + FORWARDED_FIELD;
    covered_publications("blur-forwarded", &forwarded);
    let (plain, _) = source
        .split_once("      for t in nav.tabs key=t.name:")
        .unwrap();
    publish("blur-plain", plain, true);
    publish_with("blur-plain-release", plain, false, |out| {
        let modules = std::fs::read_dir(out.join("regions")).unwrap();
        for module in modules {
            let path = module.unwrap().path();
            let source = std::fs::read_to_string(&path).unwrap();
            for unused in [
                "turn.receive=",
                "turn.waits",
                "function regionWait(",
                "/*split-blur{*/",
            ] {
                assert!(!source.contains(unused), "{unused} in {}", path.display());
            }
        }
    });
    covered_publications("blur-edit", &change_before_blur(source));
    covered_publications("blur-plain-edit", &change_before_blur(plain));
    let (_, editor) = source.split_once("component Editor:").unwrap();
    let instances = format!(
        "{plain}      for id in [0, 1] key=id:\n        Editor(id=id)\ncomponent Editor:{editor}"
    );
    covered_publications("blur-instance", &instances);
    let pop = source
        .replace(redirect, "    nav = back(nav)\n")
        .replace(effects, "");
    covered_publications("blur-pop", &pop);
    let shell = replace_fixture(
        source,
        "  action pushDetail:",
        "  action follow(url: string):\n    nav = go(nav, url)\n  action pushDetail:",
    );
    let shell = replace_fixture(
        &shell,
        "main navigationKey=",
        "main navigate=follow navigationKey=",
    );
    let mut manifest: serde_json::Value = serde_json::from_str(MANIFEST.1).unwrap();
    manifest["web_routes"] = serde_json::json!({"client_shell": true});
    covered_files("blur-shell", &shell, &[("app.json", &manifest.to_string())]);
    let link = replace_fixture(
        &source.replace(redirect, "    nav = back(nav)\n"),
        "      text top(nav).url",
        r#"      link href="/detail" testId="link":
        text "Follow"
      text top(nav).url"#,
    );
    covered_publications("blur-link", &link);
    let timed = replace_fixture(
        &source.replace(effects, ""),
        "  state blurred = 0",
        "  state blurred = 0\n  state ticks = 0",
    );
    let timed = replace_fixture(
        &timed,
        "  view:\n    main",
        "  action count:\n    ticks = ticks + 1\n  task countLater when blurred > 0:\n    after(300, count)\n  view:\n    main",
    );
    let timed = replace_fixture(
        &timed,
        "      text top(nav).url",
        "      text `${ticks}` testId=\"ticks\"\n      text top(nav).url",
    );
    covered_publications("blur-timer", &timed);
    let computed = replace_fixture(&timed, "after(300, count)", "after(blurred * 300, count)");
    covered_publications("blur-delay", &computed);
    let scheme = replace_fixture(source, effects, "    setScheme(\"dark\")\n");
    let scheme = replace_fixture(
        &scheme,
        "  action pushDetail:\n",
        "  action pushDetail:\n    setScheme(\"light\")\n",
    );
    let scheme = replace_fixture(
        &scheme,
        "      input blur=redirect",
        "      input blur=receive aria-label=\"Keep\" testId=\"keep-blur\"\n      input blur=redirect",
    );
    covered_publications("blur-scheme", &scheme);
    let mode = replace_fixture(source, effects, "    setMode(\"density\", \"roomy\")\n");
    let mode = replace_fixture(
        &mode,
        "      text top(nav).url",
        r#"      column gap="space" testId="reader":
        text "Spacing"
      text top(nav).url"#,
    );
    let design = include_str!("fixtures/mode-viewport/app.forma");
    covered_files("blur-mode", &mode, &[MANIFEST, ("app.forma", design)]);
    let axes = replace_fixture(
        &mode,
        "  action pushDetail:\n",
        "  action pushDetail:\n    setMode(\"tone\", \"strong\")\n",
    );
    let axes = replace_fixture(
        &axes,
        "      text top(nav).url",
        r#"      column -exact-mode=(blurred == 1 ? "density=compact" : "density=roomy") gap="space" testId="pin"
      text top(nav).url"#,
    );
    let tone = replace_fixture(design, "axes\n", "axes\n  tone = soft | strong\n");
    covered_files("blur-mode-axes", &axes, &[MANIFEST, ("app.forma", &tone)]);
    let module = replace_fixture(
        source,
        "  state blurred = 0",
        r#"  state blurred = 0
  state wanted = false
  state query = "answer"
  resource result = message(query) when wanted as shape string else empty()
  action changeQuery:
    query = "latest"
  action cancelQuery:
    wanted = false"#,
    );
    let module = replace_fixture(
        &module,
        "  action pushDetail:\n",
        "  action pushDetail:\n    wanted = true\n",
    );
    let module = replace_fixture(
        &module,
        "      text top(nav).url",
        r#"      input blur=changeQuery aria-label="Change" testId="change-blur"
      input blur=cancelQuery aria-label="Cancel" testId="cancel-blur"
      text result testId="answer"
      text top(nav).url"#,
    );
    let message = r#"export async function message(key: string): Promise<string> { return key + " received"; }"#;
    covered_files("blur-module", &module, &[MANIFEST, ("app.ts", message)]);
    let persisted = replace_fixture(
        source,
        "  state blurred = 0",
        "  state pushed = 0 persist\n  state blurred = 0 persist",
    );
    let persisted = replace_fixture(
        &persisted,
        "    nav = push(nav,",
        "    pushed = pushed + 1\n    nav = push(nav,",
    );
    let persisted = replace_fixture(
        &persisted,
        "      text top(nav).url",
        "      text `${pushed}` testId=\"pushed\"\n      text top(nav).url",
    );
    covered_publications("blur-persist", &persisted);
}

#[test]
fn split_routes_follow_field_action_arguments() {
    let storefront = include_str!("fixtures/storefront/app.contract");
    let fields = replace_fixture(
        storefront,
        r#"    column navigationKey="main" navigate=goTo:"#,
        r#"    column navigationKey="main" navigate=goTo:
      text top(nav).url testId="route"
      Wrapper(onExit=leave, keyName="first")
      Wrapper(onExit=leave, keyName="second")"#,
    ) + FORWARDED_FIELD;
    for (case, action, split) in [
        ("control", "zero = 1", true),
        ("redir", r#"nav = go(nav, "/")"#, false),
        ("nested", r#"nav = go(nav, "/catering")"#, false),
    ] {
        let source = replace_fixture(
            &fields,
            "  view:\n    column navigationKey=\"main\"",
            &format!("  state zero = 0\n  action leave:\n    {action}\n  view:\n    column navigationKey=\"main\""),
        );
        publish_with(&format!("blur-tx-{case}"), &source, false, |out| {
            let home = std::fs::read_to_string(out.join("index.html")).unwrap();
            assert_eq!(home.contains("verifiedRegion"), split, "{case}");
        });
    }
}

#[test]
fn deferred_navigation_blur_fixture_publishes() {
    blur_redirects::deferred_fields(include_str!("fixtures/storefront/app.contract"));
}

#[test]
fn signed_zero_cache_fixture_publishes() {
    publish("zero", include_str!("fixtures/turn-zero.contract"), true);
}

#[test]
fn signed_zero_slot_fixture_publishes() {
    publish(
        "zero-slot",
        include_str!("fixtures/turn-zero-slot.contract"),
        true,
    );
}

#[test]
fn covered_nested_owner_fixture_publishes() {
    let source = include_str!("fixtures/turn-covered.contract");
    let from =
        "              for id in (shown ? [0, 1] : [1]) key=id:\n                Editor(id=id)";
    assert_eq!(source.matches(from).count(), 1);
    covered_publications("covered-nested", &source.replace(from, "              column:\n                for id in (shown ? [0, 1] : [1]) key=id:\n                  Editor(id=id)"));
}

fn covered_publications(name: &str, source: &str) {
    covered_files(name, source, &[MANIFEST]);
}

fn covered_files(name: &str, source: &str, files: &[(&str, &str)]) {
    for (suffix, dev) in [("", true), ("-release", false)] {
        publish_files(
            &format!("{name}{suffix}"),
            source,
            dev,
            files,
            ColdEntries::Automatic,
            |_| {},
        );
    }
}

#[test]
fn covered_members_cache_miss_fixture_publishes() {
    let source = replace_fixture(
        include_str!("fixtures/covered-routed.contract"),
        "  state detailGate = true",
        "  state detailGate = true\n  state opened = false\n  action openPane:\n    opened = true",
    );
    let source = replace_fixture(
        &source,
        r#"      text `${count}` testId="count""#,
        r#"      button press=openPane testId="open-pane":
        text "Open pane"
      text `${range(limit).length}`
      text `${count}` testId="count""#,
    );
    let source = replace_fixture(
        &source,
        "          if visit.name != \"\":\n            column navigationKey=`${visit.id}`",
        r#"          if visit.name != "detail" || opened:
            column navigationKey=`${visit.id}` testId=`pane-${visit.name}`"#,
    );
    let source = replace_fixture(
        &source,
        "                text `${count}`\n                Detail(",
        "                Detail(",
    );
    let source = replace_fixture(
        &source,
        r#"    input value=draft input=edit testId=`draft-${id}` aria-label="Row draft""#,
        r#"    column height=76 overflow-y="auto" testId=`draft-scroll-${id}`:
      column height=176 flex-shrink=0:
        input value=draft input=edit testId=`draft-${id}` aria-label="Row draft"
        input testId=`draft-local-${id}` aria-label="Local draft"
        input type="checkbox" testId=`draft-check-${id}` aria-label="Mark draft""#,
    );
    let failing = replace_fixture(
        &source,
        "  state opened = false",
        "  state opened = false
  state checkFailure = true
  derive resourceState = failed(rows) ? \"failed\" : \"ready\"
  action recover:
    checkFailure = false",
    );
    let failing = replace_fixture(
        &failing,
        "                column testId=\"home-list\"",
        "                text resourceState testId=\"resource-state\"
                column testId=\"home-list\"",
    );
    let failing = replace_fixture(
        &failing,
        "                Detail(gate=detailGate, limit=limit)
",
        "                Detail(gate=detailGate, limit=limit)
      button press=recover testId=\"recover\":
        text \"Recover\"
      text `${range((checkFailure && (failed(rows) || rows.length > 8)) ? -1 : 0).length}`
",
    );
    for (development, mode) in [(false, "release"), (true, "dev")] {
        publish(
            &format!("member-routed-cache-miss-{mode}"),
            &source,
            development,
        );
        publish(
            &format!("member-routed-failed-{mode}"),
            &failing,
            development,
        );
    }
}

#[test]
fn covered_members_literal_outlet_needs_no_journal() {
    let source = r#"routes nav:
  tab home "/"
  tab other "/other"
  notfound

source feed(request: number) -> number[]:
  url "https://covered.example/rows/{request}"

component App:
  resource rows = feed(0) as shape number[] else empty()
  state count = 0
  action increment:
    count = count + 1
  action other:
    nav = select(nav, "other")
  view:
    main navigationKey="one" navigationBack="back":
      column navigationKey="one":
        button press=other:
          text "Other"
        button press=increment:
          text `${count}`
        for row in rows key=row:
          text `${row}`
"#;
    let mismatched = replace_fixture(
        source,
        r#"column navigationKey="one""#,
        r#"column navigationKey="two""#,
    );
    for development in [false, true] {
        for (name, source, covered) in [
            ("literal-outlet", source, false),
            ("covered-literal-outlet", mismatched.as_str(), true),
        ] {
            publish_with(name, source, development, |out| {
                let document = script_bytes::activation::document(out, "index.html");
                assert!(
                    document.contains("function kept("),
                    "the binding graph must be selected"
                );
                assert_eq!(document.contains("function cacheTrack("), covered, "{name}");
            });
        }
    }
}

#[test]
fn covered_members_fixture_publishes() {
    let source = include_str!("fixtures/covered-members.contract");
    let viewport = window_members(&stack_members(source));
    let scroller = replace_fixture(
        source,
        "column testId=\"rows\"",
        "column height=240 overflow-y=\"auto\" testId=\"rows\"",
    );
    let equal = replace_fixture(
        source,
        "for row in members key=",
        "for row in rows.slice(0, 1) key=",
    );
    let equal = replace_fixture(
        &equal,
        "      text `${rows.length}` testId=\"loaded\"",
        "      text `${rows.length}` testId=\"loaded\"\n      text (pending(rows) ? \"pending\" : \"ready\") testId=\"status\"",
    );
    let equal = replace_fixture(
        &equal,
        "              text `${count}`",
        "              text `${count}`\n              text (pending(rows) ? \"pending\" : \"ready\")",
    );
    let editor = |source: &str, at: &str| {
        let rows =
            format!("{at}button press=pressRow testId=`row-${{row}}`:\n{at}  text `Row ${{row}}`");
        let source = replace_fixture(
            source,
            &rows,
            &format!(
                "{at}column:\n{at}  button press=pressRow testId=`row-${{row}}`:\n{at}    text `Row ${{row}}`\n{at}  Editor(id=row)"
            ),
        );
        format!(
            "{source}\ncomponent Editor:\n  props:\n    id: number\n  state draft = \"\"\n  action edit(value: string):\n    draft = value\n  view:\n    input value=draft input=edit testId=`draft-${{id}}` aria-label=\"Draft\"\n"
        )
    };
    let resource_editor = editor(source, "                    ");
    let window_editor = editor(&viewport, "                  ");
    let shared = include_str!("fixtures/covered-shared.contract");
    let routed = include_str!("fixtures/covered-routed.contract");
    let routed_counts = replace_fixture(
        routed,
        "  state detailGate = true\n",
        "  state detailGate = true\n  state homeKey = \"\"\n  action homeRekey:\n    homeKey = \"changed\"\n",
    );
    let routed_counts = replace_fixture(
        &routed_counts,
        "      button press=gate testId=\"gate\":\n",
        "      button press=homeRekey testId=\"home-rekey\":\n        text \"Change Home keys\"\n      button press=gate testId=\"gate\":\n",
    );
    let routed_counts = replace_fixture(
        &replace_fixture(
            &routed_counts,
            "for label in [\"Browse\", \"Recent\"] key=label",
            "for label in [\"Browse\", \"Recent\"] key=(label + homeKey)",
        ),
        "for label in [\"Saved\"] key=label",
        "for label in [\"Saved\"] key=(label + homeKey)",
    );
    let deep = |source: &str, layers: &[&str]| {
        let lines = source.lines().collect::<Vec<_>>();
        let start = lines
            .iter()
            .position(|line| *line == "              if visit.name == \"collection\":")
            .unwrap();
        let end = start
            + lines[start + 1..]
                .iter()
                .take_while(|line| line.starts_with("                "))
                .count()
            + 1;
        let mut result = lines[..start].join("\n") + "\n";
        for (depth, layer) in layers.iter().enumerate() {
            result.push_str(&format!("{}{layer}:\n", " ".repeat(14 + 2 * depth)));
        }
        for line in &lines[start..end] {
            result.push_str(&format!("{}{line}\n", " ".repeat(2 * layers.len())));
        }
        result + &lines[end..].join("\n") + "\n"
    };
    let stack = window_members(&stack_visit_loop(&deep(
        &replace_fixture(
            &replace_fixture(
                routed,
                "  tab home \"/\"\n  tab collection \"/collection\"\n  tab detail \"/detail\"\n  notfound",
                "  home \"/\" render=build:\n    collection \"/collection\" render=build\n    detail \"/detail\" render=build\n  notfound render=build",
            ),
            "    nav = select(nav, name)",
            "    nav = name == \"home\" ? back(nav) : name == \"detail\" ? push(nav, \"/detail\") : push(nav, \"/collection\")",
        ),
        &["if shown"],
    )));
    let panels = replace_fixture(
        &replace_fixture(
            routed,
            "component App:\n",
            "type Panel = {\n  id: number,\n  name: string,\n}\n\ncomponent App:\n  state panels = [Panel(id=1, name=\"home\"), Panel(id=2, name=\"collection\"), Panel(id=3, name=\"detail\")]\n",
        ),
        "      for tab in nav.tabs key=tab.name:\n        for visit in tab.stack key=visit.id",
        "      if shown:\n        for visit in panels key=visit.id",
    );
    let shared_stack = replace_fixture(
        shared,
        "  tab home \"/\"\n  tab collection \"/collection\"\n  tab detail \"/detail\"",
        "  home \"/\" render=build:\n    collection \"/collection\" render=build\n    detail \"/detail\" render=build",
    );
    let shared_stack = replace_fixture(
        &shared_stack,
        "    nav = select(nav, name)",
        "    nav = name == \"detail\" ? push(nav, \"/detail\") : top(nav).name == \"detail\" ? back(nav) : push(nav, \"/collection\")",
    );
    let shared_window = window_members(&stack_visit_loop(&shared_stack));
    let shared_scroller = replace_fixture(
        shared,
        "column testId=\"rows\"",
        "column height=240 overflow-y=\"auto\" testId=\"rows\"",
    );
    let draft_controls = |source: &str| {
        let source = replace_fixture(
            source,
            r#"    input value=draft input=edit testId=`draft-${id}` aria-label="Row draft""#,
            r#"    column height=76 overflow-y="auto" testId=`draft-scroll-${id}`:
      column height=176 flex-shrink=0:
        input value=draft input=edit testId=`draft-${id}` aria-label="Row draft"
        input testId=`draft-local-${id}` aria-label="Local draft"
        input type="checkbox" testId=`draft-check-${id}` aria-label="Mark draft""#,
        );
        let source = replace_fixture(
            &source,
            "text \"version(site,key,true)\"",
            "text \"/*cache.accept*/\"",
        );
        replace_fixture(
            &source,
            "      text `${count}` testId=\"count\"",
            "      text `${range(limit).length}`
      text `${count}` testId=\"count\"",
        )
    };
    let shared_equal = replace_fixture(
        shared,
        "for row in members key=",
        "for row in rows.slice(0, 1) key=",
    );
    let shared_equal = shared_equal.replace(
        "              text draft\n",
        "              text draft\n              text `${pending(rows)}`\n",
    );
    let mut failures = Vec::new();
    let small_selector = member_selector(3, false);
    let large_selector = member_selector(12, false);
    let request = include_str!("fixtures/covered-request.contract");
    let request_group = replace_fixture(
        request,
        "                if visit.name == \"detail\"",
        "                if copy == 0",
    );
    let mut ratchet: RedoScriptRatchet =
        toml::from_str(include_str!("../ratchets/route_redo_scripts.toml")).unwrap();
    let mut document_failures = Vec::new();
    let mut check = |name: &str, source: &str, development, digest| {
        publish_with(name, source, development, |out| {
            failures.extend(ratchet.check(name, out, "index.html"));
            if digest {
                failures.extend(covered_fallback_digest(name, out));
            }
        })
    };
    for development in [false, true] {
        let mode = if development { "dev" } else { "release" };
        if std::env::var_os("EXACT_TURN_CASES").is_some() {
            for (name, fixture) in [
                ("routed", routed.to_owned()),
                ("shared", shared.to_owned()),
                ("deep-tab", deep(routed, &["if shown"])),
                ("deep-stack", stack.clone()),
                (
                    "deep-tabs-twice",
                    deep(routed, &["for copy in [0] key=copy", "if shown"]),
                ),
                ("shared-scroller", shared_scroller.clone()),
                ("shared-window", shared_window.clone()),
            ] {
                publish(
                    &format!("member-draft-{name}-{mode}"),
                    &draft_controls(&fixture),
                    development,
                );
            }
            let leaf = replace_fixture(
                &replace_fixture(
                    routed,
                    "                if draft == \"hint\":\n                  text \"Hint\"\n",
                    "",
                ),
                "  action refuse:\n    limit = -1",
                "  action refuse:\n    draft = \"refused text\"",
            );
            let leaf = replace_fixture(
                &leaf,
                "              if visit.name == \"collection\":\n                text draft",
                "              if visit.name == \"collection\":\n                text draft testId=\"pane-draft\"",
            );
            publish(
                &format!("member-draft-leaf-{mode}"),
                &draft_controls(&leaf),
                development,
            );
        }
        for (name, fixture) in [
            ("member-deep-tab", deep(routed, &["if shown"])),
            ("member-deep-stack", stack.clone()),
            (
                "member-deep-tabs-twice",
                deep(routed, &["for copy in [0] key=copy", "if shown"]),
            ),
            (
                "member-deep-second-test",
                deep(routed, &["if visit.name == \"collection\"", "if shown"]),
            ),
            ("member-ordinary-panels", panels.clone()),
        ] {
            check(&format!("{name}-{mode}"), &fixture, development, true);
        }
        for (name, fixture) in [
            ("members", source),
            ("member-window", &viewport),
            ("member-scroller", &scroller),
            ("member-equal", &equal),
            ("member-routed-count", &routed_counts),
            ("member-retire-window", &window_editor),
            ("member-retire-resource", &resource_editor),
            ("member-request", request),
            ("member-request-group", &request_group),
        ] {
            check(&format!("{name}-{mode}"), fixture, development, false);
        }
        let owned = include_str!("fixtures/covered-owned-version.contract");
        for rows in [8, 64] {
            check(
                &format!("member-owned-version-{rows}-{mode}"),
                &replace_fixture(owned, "range(8)", &format!("range({rows})")),
                development,
                false,
            );
        }
        // Brotli document ceilings include mount admission and refusal settlement, and
        // the single control writer the bound search field links (LLP 1172.011.000 §7).
        for (name, source, release, dev) in [
            ("member-shared", shared, 13448, 21321),
            ("member-shared-window", &shared_window, 15367, 23390),
            ("member-shared-scroller", &shared_scroller, 14453, 22303), // Task placement adds 12 Brotli bytes.
            // Only the held field listens for its release: +5 development.
            ("member-shared-equal", &shared_equal, 13443, 21327),
            (
                "member-routed",
                routed,
                13530, // Visit slots retain their accepted values and roll back edited cells.
                21404,
            ),
            ("member-selector-3", &small_selector, 10367, 17753),
            ("member-selector-12", &large_selector, 11081, 19032),
        ] {
            let site = check(&format!("{name}-{mode}"), source, development, false);
            let document = site.result["files"]
                .as_array()
                .unwrap()
                .iter()
                .find(|file| file["file"] == "index.html")
                .unwrap();
            if name == "member-routed" && !development {
                let raw = document["raw"].as_u64().unwrap();
                if raw > 55_782 {
                    document_failures.push(format!("{name}-{mode}: {raw} raw B exceeds 55782 B"));
                }
            }
            let actual = document["brotli"].as_u64().unwrap();
            let ceiling = if development { dev } else { release };
            if actual > ceiling {
                document_failures.push(format!(
                    "{name}-{mode}: {actual} B Brotli exceeds {ceiling} B"
                ));
            }
        }
        for gates in [1, 16] {
            check(
                &format!("member-gates-{gates}-{mode}"),
                &gated_members(gates),
                development,
                false,
            );
        }
    }
    member_vector_fixtures_publish(|name, source, development| {
        check(name, source, development, false);
    });

    for (app, documents) in [
        ("notes", &["404.html", "routes/1.html"][..]),
        (
            "web-fixture/turn-startup/8",
            &[
                "404.html",
                "cart/index.html",
                "collection/index.html",
                "index.html",
                "search/index.html",
            ][..],
        ),
    ] {
        for (development, profile) in [(true, "dev"), (false, "release")] {
            let site = tempfile::tempdir().unwrap();
            let out = site.path().join("site");
            let result = exact_static_web::build(&exact_static_web::Build {
                app: Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../apps")
                    .join(app),
                out: out.clone(),
                development,
                fragment: None,
            });
            assert_eq!(result.exit_code, 0, "{app}: {:?}", result.findings);
            for file in documents {
                failures.extend(ratchet.check(&format!("{app}/{file}-{profile}"), &out, file));
            }
        }
    }
    failures.extend(document_failures);
    for name in ratchet
        .route_redo_scripts
        .base
        .keys()
        .chain(ratchet.route_redo_scripts.development_ceilings.keys())
        .chain(ratchet.route_redo_scripts.release_ceilings.keys())
    {
        failures.push(format!("{name} has a script limit without a publication"));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[derive(serde::Deserialize)]
struct RedoScriptRatchet {
    route_redo_scripts: ScriptLimits,
}

#[derive(serde::Deserialize)]
struct ScriptLimits {
    base: std::collections::BTreeMap<String, Vec<u64>>,
    development_ceilings: std::collections::BTreeMap<String, Vec<u64>>,
    release_ceilings: std::collections::BTreeMap<String, Vec<u64>>,
}

impl RedoScriptRatchet {
    fn check(&mut self, name: &str, root: &Path, file: &str) -> Vec<String> {
        let limits = &mut self.route_redo_scripts;
        let Some(base) = limits.base.remove(name) else {
            return vec![format!("{name} has no script baseline")];
        };
        let ceiling = limits
            .development_ceilings
            .remove(name)
            .or_else(|| limits.release_ceilings.remove(name))
            .unwrap_or_else(|| base.iter().map(|bytes| bytes + 130).collect());
        let sizes = inline_script_sizes(root, file);
        if matches!(
            name,
            "member-selector-12-release" | "member-selector-distinct-16-release"
        ) {
            let html = std::fs::read_to_string(root.join(file)).unwrap();
            assert!(
                split_boot(&html),
                "{name} needs one import map and one boot"
            );
        }
        script_failures(name, &sizes, &ceiling)
    }
}

fn split_boot(html: &str) -> bool {
    let tags = html
        .split("<script")
        .skip(1)
        .map(|tag| tag.split('>').next().unwrap());
    tags.eq([r#" type="importmap""#, ""])
}

#[test]
fn seeded_covered_member_script_ceiling_refuses_growth() {
    assert!(!split_boot("<script>a()</script><script>b()</script>"));
    assert!(script_failures("member", &[25, 39], &[25, 40]).is_empty());
    assert!(script_failures("member", &[25], &[25, 40]).is_empty());
    assert_eq!(
        script_failures("member", &[600, 300], &[424, 13412]),
        vec!["member: script 1 uses 600 B Brotli, limit 424 B"]
    );
    assert_eq!(
        script_failures("member", &[25, 41], &[25, 40]),
        vec!["member: script 2 uses 41 B Brotli, limit 40 B"]
    );
    assert_eq!(
        script_failures("member", &[25, 40, 1], &[25, 40]),
        vec!["member: 3 scripts exceed the 2 recorded"]
    );
}

fn member_vector_fixtures_publish(mut publish: impl FnMut(&str, &str, bool)) {
    let request = include_str!("fixtures/covered-request.contract");
    let request = replace_fixture(
        request,
        "  state enabled = true",
        "  state enabled = true\n  state detailGate = true\n  state extra = true",
    );
    let request = replace_fixture(
        &request,
        "    enabled = !enabled",
        "    detailGate = !detailGate\n  action flipExtra:\n    extra = !extra",
    );
    let request = replace_fixture(
        &request,
        "          column navigationKey=`${visit.id}`:",
        "          column navigationKey=`${visit.id}`:\n            text `${extra}`",
    );
    let request = replace_fixture(
        &request,
        "            if visit.name == \"detail\":\n              if enabled",
        "            if visit.name == \"detail\":\n              if detailGate",
    );
    let request = replace_fixture(
        &request,
        "              if enabled",
        "              text `${visit.id}` testId=\"home-id\"\n              if enabled",
    );
    let request = replace_fixture(
        &request,
        "              if detailGate",
        "              text `${visit.id}` testId=\"detail-id\"\n              if detailGate",
    );
    let extra = replace_fixture(&request,
        "            if top(nav).name == \"detail\":\n              for copy in [0] key=copy:\n                if visit.name == \"detail\"",
        "            if visit.name == \"home\":\n              if top(nav).name == \"detail\":\n                if extra");
    let extra = replace_fixture(&extra, "              input input=edit", "              button press=flipExtra testId=\"flip-extra\":\n                text \"Flip extra\"\n              input input=edit");
    let array = replace_fixture(&member_selector(2, true), "component App:\n",
        "source feed(request: number) -> number[]:\n  url \"https://covered.example/rows/{request}\"\n\ncomponent App:\n  resource rows = feed(0) as shape number[] else empty()\n");
    let array = replace_fixture(
        &array,
        "    main navigationKey=`${top(nav).id}`:\n",
        "    main navigationKey=`${top(nav).id}`:\n      text `${rows.length}` testId=\"loaded\"\n",
    );
    let array = replace_fixture(
        &array,
        "              if enabled:\n                for row in [0] key=row",
        "              if enabled:\n                for row in rows key=row",
    );
    for development in [false, true] {
        let mode = if development { "dev" } else { "release" };
        for (fixture, source) in [
            (
                "member-replace",
                include_str!("fixtures/covered-replace.contract"),
            ),
            ("member-request-distinct", &request),
            ("member-request-extra", &extra),
            ("member-selector-distinct-2", &member_selector(2, true)),
            ("member-selector-distinct-16", &member_selector(16, true)),
            ("member-selector-array", &array),
        ] {
            publish(&format!("{fixture}-{mode}"), source, development);
        }
    }
}

fn covered_fallback_digest(name: &str, root: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let filename = format!("{name}.html");
    let expected = include_str!("fixtures/covered-fallback.sha256")
        .lines()
        .filter_map(|line| line.split_once("  "))
        .find_map(|(digest, file)| (file == filename).then_some(digest))
        .unwrap();
    let html = script_bytes::activation::document(root, "index.html");
    let actual = format!("{:x}", Sha256::digest(html));
    (actual != expected).then(|| {
        format!(
            "{name}: digest {actual} differs from the recorded membership publication {expected}"
        )
    })
}

#[test]
fn distinct_member_version_references_are_linear() {
    let mut failures = Vec::new();
    for development in [false, true] {
        for gates in [1, 3, 4, 5, 6, 12] {
            let start = std::time::Instant::now();
            publish_with(
                &format!("distinct-member-version-{gates}-{development}"),
                &member_selector(gates, true),
                development,
                |out| {
                    let html = script_bytes::activation::document(out, "index.html");
                    // A large route table can move the reader into an imported region.
                    let mut scripts = String::new();
                    for import in html.split("import(\"regions/").skip(1) {
                        let (file, _) = import.split_once('"').unwrap();
                        scripts.push_str(
                            &std::fs::read_to_string(out.join("regions").join(file)).unwrap(),
                        );
                    }
                    scripts.push_str(&html);
                    let readers: Vec<_> = scripts
                        .match_indices("function j")
                        .filter_map(|(start, tail)| {
                            let body = &scripts[start + tail.len()..];
                            let (reader, _) = body.split_once('}')?;
                            let params = reader.split_once("){")?.0;
                            (params.ends_with(",m") || params.ends_with(",m,w,n,t"))
                                .then_some(&scripts[start..start + tail.len() + reader.len() + 1])
                        })
                        .collect();
                    let [reader] = readers.as_slice() else {
                        panic!("expected one member reader")
                    };
                    let count = gate_references(reader);
                    let bound = 2 * gates;
                    let brotli = brotlic::BrotliEncoderOptions::new()
                        .quality(brotlic::Quality::best())
                        .build()
                        .unwrap();
                    let br = std::io::copy(
                        &mut brotlic::CompressorReader::with_encoder(brotli, reader.as_bytes()),
                        &mut std::io::sink(),
                    )
                    .unwrap();
                    eprintln!("READER dev={development} gates={gates} raw={} br={br} refs={count} ms={:.2}",
                    reader.len(), start.elapsed().as_secs_f64() * 1000.);
                    let selectors = reader.matches("[1]===").count();
                    let expected_selectors = if gates > 1 { gates } else { 0 };
                    if count > bound || count < gates || selectors != expected_selectors {
                        failures.push(format!(
                            "dev={development} gates={gates} has {count} references and {selectors} selectors, expected {gates}..={bound} references and {expected_selectors} selectors"
                        ));
                    }
                    if gates > 1 && !distinct_narrow_gates(reader, gates) {
                        failures.push(format!(
                            "dev={development} gates={gates} has the wrong covered inputs"
                        ));
                    }
                    if gates == 12 {
                        // Seed the old excess work by reading the whole gate vector once per arm.
                        let vector = (1..=gates)
                            .map(|i| format!("s{i}"))
                            .collect::<Vec<_>>()
                            .join(",");
                        let (head, body) = reader.split_once("return ").unwrap();
                        let body = body.strip_suffix('}').unwrap();
                        let quadratic = format!(
                            "{head}return ({}{body})}}",
                            format!("[{vector}],").repeat(gates)
                        );
                        assert_eq!(gate_references(&quadratic) - count, gates * gates);
                        assert!(gate_references(&quadratic) > bound);
                        let mut repeated = reader.to_string();
                        for gate in 1..gates {
                            let from = format!("[1]===\"arm{gate:02}\"?m?[s{}", gate + 1);
                            let to = format!("[1]===\"arm{gate:02}\"?m?[s1");
                            assert_eq!(repeated.matches(&from).count(), 1);
                            repeated = repeated.replace(&from, &to);
                        }
                        assert_eq!(gate_references(&repeated), count);
                        assert!(distinct_narrow_gates(reader, gates));
                        assert!(!distinct_narrow_gates(&repeated, gates));
                        eprintln!("READER_SEED dev={development}: repeated covered slots refused with {count} references");
                    }
                },
            );
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn distinct_narrow_gates(reader: &str, gates: usize) -> bool {
    let matches = |name: &str, gate: usize| {
        let arm = format!("[1]===\"{name}\"?m?[s{gate}");
        reader
            .match_indices(&arm)
            .any(|(at, _)| matches!(reader.as_bytes().get(at + arm.len()), Some(b',' | b']')))
    };
    matches("zhome", 1) && (1..gates).all(|gate| matches(&format!("arm{gate:02}"), gate + 1))
}

fn gate_references(reader: &str) -> usize {
    reader
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|word| word.strip_prefix('s')?.parse::<usize>().ok())
        .filter(|&slot| slot != 0)
        .count()
}

fn member_selector(arms: usize, distinct: bool) -> String {
    use std::fmt::Write;
    let mut source = String::from("routes nav:\n  tab zhome \"/\"");
    source.push_str(if arms > 1 { ":\n" } else { "\n" });
    for arm in 1..arms {
        writeln!(source, "    arm{arm:02} \"/arm{arm:02}\"").unwrap();
    }
    source.push_str(
        r#"  tab away "/away"
  notfound

component App:
  state count = 0
  state enabled = true
"#,
    );
    if distinct {
        for gate in 1..arms {
            writeln!(source, "  state enabled{gate} = true").unwrap();
        }
    }
    source.push_str(
        r#"  action visit(path: string):
    nav = push(nav, path)
  action cover:
    nav = select(nav, "away")
  action increment:
    count = count + 1
  action toggle:
    enabled = !enabled
"#,
    );
    if distinct {
        for gate in 1..arms {
            writeln!(
                source,
                "  action toggle{gate}:\n    enabled{gate} = !enabled{gate}"
            )
            .unwrap();
        }
    }
    source.push_str(
        r#"  view:
    main navigationKey=`${top(nav).id}`:
      button press=cover testId="away":
        text "Cover"
      button press=increment testId="increment":
        text "Increment"
      button press=toggle testId="toggle":
        text "Toggle"
      text `${count}` testId="count"
"#,
    );
    for arm in 1..arms {
        writeln!(
            source,
            "      button press=visit(\"/arm{arm:02}\") testId=\"go-{arm}\":\n        text \"Open\""
        )
        .unwrap();
        if distinct {
            writeln!(
                source,
                "      button press=toggle{arm} testId=\"toggle-{arm}\":\n        text \"Toggle {arm}\""
            )
            .unwrap();
        }
    }
    source.push_str("      for tab in nav.tabs key=tab.name:\n        for visit in tab.stack key=visit.id:\n          column navigationKey=`${visit.id}`:\n");
    for arm in (1..arms).chain([0]) {
        let name = if arm == 0 {
            "zhome".into()
        } else {
            format!("arm{arm:02}")
        };
        let gate = if distinct && arm != 0 {
            format!("enabled{arm}")
        } else {
            "enabled".into()
        };
        writeln!(
            source,
            r#"            if visit.name == "{name}":
              text `${{count}}`
              if {gate}:
                for row in [0] key=row:
                  text "{name}" testId=`visit-${{visit.id}}`"#
        )
        .unwrap();
    }
    source
}

fn stack_members(source: &str) -> String {
    let stack = replace_fixture(
        source,
        "  tab home \"/\"\n  tab search \"/search\"",
        "  home \"/\" render=build:\n    search \"/search\" render=build",
    );
    let stack = replace_fixture(
        &stack,
        "    nav = select(nav, name)",
        "    nav = name == \"home\" ? back(nav) : push(nav, \"/search\")",
    );
    stack_visit_loop(&stack)
}

fn stack_visit_loop(source: &str) -> String {
    let tabs =
        "      for tab in nav.tabs key=tab.name:\n        for visit in tab.stack key=visit.id:\n";
    assert_eq!(source.matches(tabs).count(), 1);
    let (root, views) = source.split_once(tabs).unwrap();
    let end = views
        .lines()
        .take_while(|line| line.starts_with("          "))
        .map(|line| line.len() + 1)
        .sum();
    let (visits, rest) = views.split_at(end);
    let visits = visits
        .lines()
        .map(|line| &line[2..])
        .collect::<Vec<_>>()
        .join("\n");
    format!("{root}      for visit in stack(nav) key=visit.id:\n{visits}\n{rest}")
}

fn window_members(source: &str) -> String {
    let viewport = replace_fixture(
        source,
        "component App:\n",
        "type Window = {\n  height: number,\n}\n\ncomponent App:\n  resource window = exactViewport() as shape Window\n",
    );
    let viewport = replace_fixture(
        &viewport,
        "for row in members key=",
        "for row in members.slice(0, window.height >= 600 ? 8 : 1) key=",
    );
    replace_fixture(
        &viewport,
        "      text `${rows.length}` testId=\"loaded\"",
        "      text `${rows.length}` testId=\"loaded\"\n      text (window.height >= 600 ? \"tall\" : \"short\") testId=\"height\"",
    )
}

fn gated_members(gates: usize) -> String {
    let mut source = include_str!("fixtures/covered-gates.contract").to_owned();
    for i in 0..gates {
        source = replace_fixture(
            &source,
            "  state count = 0",
            &format!("  state gate{i} = true\n  state count = 0"),
        );
        source.push_str(&format!(
            "                if gate{i}:\n                  for id in [0] key=id:\n                    button press=increment testId=`row-${{id + {i}}}`:\n                      text `${{id}}`\n"
        ));
    }
    source
}

fn replace_fixture(source: &str, from: &str, to: &str) -> String {
    assert_eq!(source.matches(from).count(), 1, "{from}");
    source.replace(from, to)
}
