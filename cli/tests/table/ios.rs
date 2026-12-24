use super::{finding, finding_sites, run};

fn diagnostic_sites<'a>(out: &'a super::Envelope, name: &str) -> Vec<(&'a str, usize)> {
    let error = out
        .findings
        .iter()
        .find(|f| f.message.contains(name))
        .unwrap_or_else(|| panic!("missing {name}: {:?}", out.findings));
    error
        .range
        .iter()
        .chain(error.related.iter().map(|r| &r.range))
        .map(|r| (r.file.as_str(), r.line))
        .collect()
}

#[test]
fn ios_reports_repeated_filter_elements_alongside_other_host_limits() {
    let source = br#"component App:
  state clicks = 0
  action count(event: MouseEvent):
    clicks = event.detail
  view:
    column:
      button "Count" press=count backgroundMaterial="glass"
      dialog:
        ::backdrop:
          background-color="red"
        svg:
          filter id="shadow":
            feOffset dy=clicks
            feOffset dy=2
"#;
    let (out, _) = run("exact check ios", &[("app.contract", source)]);
    assert_eq!(
        diagnostic_sites(&out, "`feOffset`"),
        [("app.contract", 13), ("app.contract", 14)]
    );
    assert_eq!(diagnostic_sites(&out, "::backdrop"), [("app.contract", 10)]);
    assert_eq!(
        diagnostic_sites(&out, "MouseEvent.detail"),
        [("app.contract", 7)]
    );
}

#[test]
fn native_checks_locate_filter_elements_across_imports() {
    let entry = br#"use Panel from "./Panel.contract"
component App:
  view:
    column:
      svg:
        filter id="shape":
          feOffset dy=1
      Panel()
"#;
    let panel = r#"component Panel:
  view:
    svg:
      filter id="shade":
        feOffset dy=2
"#;
    for (prefix, sites) in [
        ("", [("Panel.contract", 4), ("app.contract", 6)]),
        ("\n\n\n", [("app.contract", 6), ("Panel.contract", 7)]),
    ] {
        let imported = format!("{prefix}{panel}");
        let files: super::Files = &[
            ("app.contract", entry),
            ("Panel.contract", imported.as_bytes()),
        ];
        for host in ["ios", "android", "macos", "linux"] {
            let (out, _) = run(&format!("exact check {host}"), files);
            assert_eq!(diagnostic_sites(&out, "`filter`"), sites, "{host}");
            assert_eq!(
                diagnostic_sites(&out, "`feOffset`"),
                sites.map(|(file, line)| (file, line + 1)),
                "{host}"
            );
        }
    }
}

const ACCOUNT_MANIFEST: &[u8] = include_bytes!("../../../contract/tests/fixtures/account/app.json");

fn account_filter() -> String {
    include_str!("../../../contract/tests/fixtures/account/app.contract")
        .replace(
            "component Notebook:",
            "component Notebook:\n  state query = \" \"",
        )
        .replace(
            "text profile.subject",
            "text profile.subject filter=(query.trim())",
        )
}

#[test]
fn ios_locates_a_refused_filter_in_an_account_collection() {
    let manifest = ACCOUNT_MANIFEST;
    let source = account_filter();
    let files = [("app.contract", source.as_bytes()), ("app.json", manifest)];
    let (out, _) = run("exact check ios", &files);
    let error = finding(&out, "style-binding.computed").expect("filter refusal");
    let range = error.range.as_ref().unwrap();
    assert_eq!(&source[range.start..range.end], "filter");
    assert!(error.expected.as_deref().unwrap().contains("blur(4px)"));
    let mixed = source.replace("column:", "column display=query:");
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", mixed.as_bytes()), ("app.json", manifest)],
    );
    let mut errors = out
        .findings
        .iter()
        .filter(|f| f.actual.as_deref() == Some("style-binding.computed"));
    for (name, example) in [("display", "display="), ("filter", "blur(4px)")] {
        let finding = errors
            .next()
            .unwrap_or_else(|| panic!("{:?}", out.findings));
        let range = finding.range.as_ref().unwrap();
        assert_eq!(&mixed[range.start..range.end], name);
        assert!(finding.expected.as_deref().unwrap().contains(example));
        assert!(finding.message.contains(name));
        assert!(!finding.message.contains("format-7"));
    }
    assert!(errors.next().is_none());
    let mixed = source.replace(
        "filter=(query.trim())",
        "filter=(query.trim())\n        text \"Lake\" filter=\"contrast(1.5)\"",
    );
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", mixed.as_bytes()), ("app.json", manifest)],
    );
    assert_eq!(out.findings.len(), 2, "{:?}", out.findings);
    for (key, declaration) in [
        ("style-binding.computed", "filter=(query.trim())"),
        ("value.style.filter", r#"filter="contrast(1.5)""#),
    ] {
        let error = finding(&out, key).unwrap();
        let range = error.range.as_ref().unwrap();
        assert_eq!(range.start, mixed.find(declaration).unwrap());
        assert_eq!(&mixed[range.start..range.end], "filter");
        assert!(error.expected.as_deref().unwrap().contains("64px"));
    }
    let mixed = source.replace(
        "filter=(query.trim())",
        r#"filter=(query.trim())
        text "Sky" background-image=(query.trim())
        view color-scheme=(query.trim())
        button "Sync" refresh=signIn"#,
    );
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", mixed.as_bytes()), ("app.json", manifest)],
    );
    assert_eq!(out.findings.len(), 4, "{:?}", out.findings);
    for (name, key, hint) in [
        ("filter", "style-binding.computed", "blur(4px)"),
        ("background-image", "value.style.background_image", "view"),
        ("color-scheme", "style-binding.computed", "color-scheme="),
        ("refresh", "handlers.refresh-target", "scroll"),
    ] {
        let error = out
            .findings
            .iter()
            .find(|f| {
                f.range
                    .as_ref()
                    .is_some_and(|r| &mixed[r.start..r.end] == name)
            })
            .unwrap_or_else(|| panic!("{name}: {:?}", out.findings));
        assert_eq!(error.actual.as_deref(), Some(key));
        assert!(
            error.expected.as_deref().unwrap().contains(hint),
            "{error:?}"
        );
        assert!(!error.message.contains("format-7"));
    }
    let fixed = source.replace(
        "query.trim()",
        r#"query.trim().isEmpty() ? "none" : "blur(4px)""#,
    );
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", fixed.as_bytes()), ("app.json", manifest)],
    );
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn ios_locates_unsupported_overloads_styles_and_events_beside_an_account_filter() {
    use exact_apple_tool::{build, Failure};

    let source = account_filter()
        .replace(
            "column:",
            r#"column id="status" resize=measure:
      input id="query" value=query input=typeTitle aria-label="Colors" caret-color="AccentColor""#,
        )
        .replace(
            "  action signIn:",
            r#"  action measure(w: number, h: number):
    query = `${w}x${h}`
  action typeTitle(v: string):
    query = v
  action signIn:
    openURL("https://example.com/")
    openURL("https://example.com/", "status")
    setSelectionRange("query", 1, 3)
    setSelectionRange("query", 1, 3, "backward")"#,
        );
    let files = [
        ("app.contract", source.as_bytes()),
        ("app.json", ACCOUNT_MANIFEST),
    ];
    let (checked, _) = run("exact check ios", &files);
    let app = super::Scratch::new(&files);
    let options = build::Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let error = build::build_app_from(options, "account", &app.0.join("app.contract")).unwrap_err();
    let Failure::Admission(archive) = error else {
        panic!("{error:?}");
    };
    for findings in [&checked.findings, &archive] {
        assert_eq!(findings.len(), 5, "{findings:?}");
        for (key, name) in [
            ("command.openURL.reply", "openURL"),
            ("command.setSelectionRange.direction", "setSelectionRange"),
            ("style-binding.computed", "filter"),
            ("style.caret_color", "caret-color"),
            ("handlers.event.resize", "resize"),
        ] {
            let found = findings
                .iter()
                .find(|f| f.actual.as_deref() == Some(key))
                .unwrap();
            let range = found.range.as_ref().unwrap_or_else(|| panic!("{found:?}"));
            assert_eq!(range.start, source.rfind(name).unwrap());
            assert_eq!(&source[range.start..range.end], name);
            assert!(found.related.is_empty());
        }
    }
}

#[test]
fn ios_distinguishes_an_invalid_filter_from_an_unsupported_surface() {
    let source = r##"component App:
  state query = "none"
  view:
    column:
      text "Lake" filter="contrast(1.5)"
      text "Sea" background-color="light-dark(#ff0000, #000000)" filter="blur(4px)"
      view color-scheme=(query.trim())
"##;
    let (out, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    assert_eq!(out.findings.len(), 3, "{:?}", out.findings);
    let scheme = finding(&out, "style-binding.computed").unwrap();
    assert_eq!(scheme.range.as_ref().unwrap().line, 7);
    assert!(scheme
        .expected
        .as_deref()
        .unwrap()
        .contains("color-scheme="));
    for (line, hint, wrong) in [(5, "64px", "wrapper"), (6, "wrapper", "64px")] {
        let error = out
            .findings
            .iter()
            .find(|err| err.range.as_ref().is_some_and(|range| range.line == line))
            .unwrap();
        assert_eq!(error.actual.as_deref(), Some("value.style.filter"));
        let cause = if line == 5 {
            "unsupported filter value"
        } else {
            "cannot draw this foreground blur"
        };
        assert!(error.message.contains(cause), "{error:?}");
        let advice = error.expected.as_deref().unwrap();
        assert!(advice.contains(hint) && !advice.contains(wrong), "{advice}");
    }
}

#[test]
fn ios_explains_where_to_put_a_blurred_box_margin() {
    let source = "component App:\n  view:\n    column margin-top=5 filter=\"blur(3px)\"\n";
    let out = run("exact check ios", &[("app.contract", source.as_bytes())]).0;
    let error = finding(&out, "value.style.filter").unwrap();
    assert!(error.message.contains("parent"), "{error:?}");
}

#[test]
fn native_targets_report_each_unlinked_gap_at_its_authored_span() {
    let source = r#"component App:
  state n = 0
  view:
    column gap=(n == 0 ? "24px" : `calc(10vw + ${n}px)`):
      row row-gap=`calc(10vw + ${n}px)`
"#;
    let repaired = source.replace("`calc(10vw + ${n}px)`", "`${n}px`");
    for command in [
        "exact check ios",
        "exact check android",
        "exact check macos",
        "exact build ios --release --plan",
        "exact build android --release --plan",
    ] {
        let errors = run(command, &[("app.contract", source.as_bytes())])
            .0
            .findings;
        assert_eq!(errors.len(), 2, "{command}: {errors:?}");
        for (error, name) in errors.iter().zip(["gap", "row-gap"]) {
            assert!(error.message.contains(" for column-gap, row-gap.") || name == "row-gap");
            let range = error.range.as_ref().unwrap();
            assert_eq!(&source[range.start..range.end], name);
            assert_eq!(error.actual.as_deref(), Some("style-binding.computed"));
            assert!(error.expected.as_ref().unwrap().contains("pixel"));
        }
        if command.starts_with("exact check") {
            let (outcome, ..) = run(command, &[("app.contract", repaired.as_bytes())]);
            assert_eq!(outcome.exit_code, 0, "{command}");
        }
    }
}

#[test]
fn ios_locates_a_refused_filter_and_accepts_the_suggested_blur() {
    let source = r#"component App:
  state query = " "
  view:
    column:
      text "Lake" filter=(query.trim().isEmpty() ? "none" : "blur(65px)")
"#;
    let check = |src: &str| run("exact check ios", &[("app.contract", src.as_bytes())]).0;
    let key = "style-binding.computed";
    let repair = r#"filter=(query.trim().isEmpty() ? "none" : "blur(4px)")"#;
    for refused in [
        source.to_owned(),
        source.replace(r#""blur(65px)""#, "query.trim()"),
        source
            .replace(
                "  state query",
                "  state names: string[] = []\n  state query",
            )
            .replace("query.trim().isEmpty()", "names.isEmpty()")
            .replace("blur(65px)", "blur(2px)"),
    ] {
        let out = check(&refused);
        let error = finding(&out, key).unwrap();
        let range = error.range.as_ref().unwrap();
        assert_eq!(&refused[range.start..range.end], "filter");
        assert!(error.message.contains("filter"), "{error:?}");
        assert!(
            error
                .expected
                .as_deref()
                .is_some_and(|s| s.contains(repair)),
            "{error:?}"
        );
        let fixed = format!("{}{repair}\n", &refused[..range.start]);
        assert_eq!(check(&fixed).exit_code, 0);
    }
    check_filter_and_other_repair(
        &source.replace("column:", "column display=query:"),
        "display",
        "display=",
    );
    for condition in [
        r#"query.trim().isEmpty() ? "none" : query.trim()"#,
        r#"names.isEmpty() ? "none" : "blur(2px)""#,
    ] {
        let two = source.replace("  view:", "  state names: string[] = []\n  view:");
        let out = check(&format!(
            "{two}      if false:\n        text \"Peak\" filter=({condition})\n"
        ));
        assert_eq!(
            finding_sites(&out, key),
            [("app.contract", 6), ("app.contract", 8)]
        );
        assert!(finding(&out, key)
            .unwrap()
            .expected
            .as_deref()
            .unwrap()
            .contains(repair));
    }
}

#[test]
fn ios_reports_the_open_scheme_and_filter_with_their_own_repairs() {
    let source = r#"component App:
  state query = "none"
  state x = 1
  view:
    column:
      if false:
        text "Lake" color-scheme=(query.trim()) opacity=(x / 2)
        text "Peak" filter=(query.trim())
"#;
    check_filter_and_other_repair(source, "color-scheme", "color-scheme=");
}

#[test]
fn ios_keeps_a_sibling_paint_when_the_host_refuses_a_filter() {
    let source = br#"component App:
  state query = "none"
  view:
    column filter=(query.trim()):
      view color-scheme=(query.trim())
"#;
    let (out, _) = run("exact check ios", &[("app.contract", source)]);
    assert_eq!(
        finding_sites(&out, "style-binding.computed"),
        [("app.contract", 5)]
    );
    let paint = finding(&out, "style-binding.computed").unwrap();
    assert!(paint.expected.as_deref().unwrap().contains("color-scheme="));
    assert_eq!(out.findings.len(), 2, "{:?}", out.findings);
}

#[test]
fn ios_suggests_a_literal_blur_only_on_a_surface_that_can_draw_it() {
    let source = r##"component App:
  state query = "none"
  state names: string[] = []
  view:
    column:
      text "Lake" background-color="#ff0000" filter=(query.trim())
      text "Sea" filter=(query.trim())
"##;
    for condition in ["query.trim()", r#"names.isEmpty() ? "none" : "blur(2px)""#] {
        let src = source.replace("query.trim()", condition);
        let (out, _) = run("exact check ios", &[("app.contract", src.as_bytes())]);
        let key = "value.style.filter";
        assert_eq!(finding_sites(&out, key), [("app.contract", 6)]);
        let computed = "style-binding.computed";
        assert_eq!(finding_sites(&out, computed), [("app.contract", 7)]);
        let advice = |key| finding(&out, key).unwrap().expected.as_deref().unwrap();
        assert!(advice(key).contains("standalone"));
        assert!(advice(computed).contains("blur(4px)"));
    }
}

#[test]
fn ios_keeps_filter_guidance_after_extracting_a_percentage_repair() {
    let source = r#"component App:
  state wide = false
  state query = " "
  view:
    row(width=300):
      column(width=wide ? "50%" : "33.333%", height=8)
      text "Lake" filter=(query.trim())
"#;
    check_filter_and_other_repair(source, "width", "33.33%");
}

fn check_filter_and_other_repair(source: &str, other: &str, example: &str) {
    let out = run("exact check ios", &[("app.contract", source.as_bytes())]).0;
    let repairs: Vec<_> = out
        .findings
        .iter()
        .filter(|f| f.actual.as_deref() == Some("style-binding.computed"))
        .map(|f| {
            let r = f.range.as_ref().unwrap();
            (
                &source[r.start..r.end],
                f.expected.as_deref().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(repairs.len(), 2, "{:?}", out.findings);
    for (style, hint) in [(other, example), ("filter", "blur(4px)")] {
        assert!(
            repairs
                .iter()
                .any(|&(name, text)| name == style && text.contains(hint)),
            "{repairs:?}"
        );
    }
    assert!(finding(&out, "regions.style-binding.computed").is_none());
}

#[test]
fn ios_does_not_suggest_literal_values_for_an_unsupported_style() {
    let source = r##"component App:
  state tint = "#112233"
  state query = "none"
  view:
    column:
      input type="text" placeholder="Filter" aria-label="Filter" caret-color=(tint.trim())
      text "Lake" filter=(query.trim())
"##;
    let out = run("exact check ios", &[("app.contract", source.as_bytes())]).0;
    assert_eq!(out.findings.len(), 2, "{:?}", out.findings);
    assert_eq!(
        finding_sites(&out, "style.caret_color"),
        [("app.contract", 6)]
    );
    assert_eq!(
        finding_sites(&out, "style-binding.computed"),
        [("app.contract", 7)]
    );
}

#[test]
fn ios_does_not_offer_a_literal_paint_for_a_canvas_refusal() {
    let source = br#"component App:
  state query = "none"
  view:
    column:
      text "Lake" filter=(query.trim())
      canvas surface=rectangle(2) width=100 height=100
      view background-image=(query.trim())
"#;
    let (out, _) = run(
        "exact check ios",
        &[("app.contract", source), ("data/Cargo.toml", b"")],
    );
    assert_eq!(
        finding_sites(&out, "host.ios.node.3.style.background_image"),
        [("app.contract", 7)]
    );
    assert_eq!(
        finding_sites(&out, "style-binding.computed"),
        [("app.contract", 5)]
    );
    assert_eq!(out.findings.len(), 2, "{:?}", out.findings);
}

#[test]
fn ios_keeps_independent_paint_repairs_at_their_own_sites() {
    let check = |styles: &str| {
        let source = format!(
            r#"component App:
  state query = "none"
  view:
    column:
      text "Lake" filter=(query.trim())
      {styles}
"#
        );
        run("exact check ios", &[("app.contract", source.as_bytes())]).0
    };
    let computed = "style-binding.computed";
    let image = r#"background-image=(query.trim())"#;
    let scheme = "color-scheme=(query.trim())";
    for (first, second, key) in [
        (
            format!(r#"text "Sky" {image}"#),
            format!("view {image}"),
            "value.style.background_image",
        ),
        (
            "view rotate=(query.trim())".into(),
            format!("view {scheme}"),
            "value.style.rotate",
        ),
        (
            "view transform-origin=(query.trim())".into(),
            format!("view {scheme}"),
            "value.style.transform_origin",
        ),
    ] {
        let out = check(&format!("{first}\n      {second}"));
        assert_eq!(finding_sites(&out, key), [("app.contract", 6)]);
        let lines: Vec<_> = out
            .findings
            .iter()
            .filter(|f| f.actual.as_deref() == Some(computed))
            .map(|f| f.range.as_ref().unwrap().line)
            .collect();
        assert_eq!(lines, [5, 7], "{key}");
    }
    let mixed = check(&format!("view display=(query.trim())\n      view {scheme}"));
    assert_eq!(mixed.findings.len(), 3, "{:?}", mixed.findings);
    for (line, hint) in [(5, "blur(4px)"), (6, "display="), (7, "color-scheme=")] {
        let error = mixed
            .findings
            .iter()
            .find(|f| f.range.as_ref().is_some_and(|r| r.line == line))
            .unwrap_or_else(|| panic!("line {line}: {:?}", mixed.findings));
        assert_eq!(error.actual.as_deref(), Some(computed));
        assert!(
            error.expected.as_deref().unwrap().contains(hint),
            "{error:?}"
        );
        assert!(error.related.is_empty());
    }
}

#[test]
fn ios_accepts_a_shared_filter_and_marks_a_bad_arm_once() {
    let source = r#"component App:
  state term = "Lake"
  view:
    column:
      Panel(query=" ")
      Panel(query=term)
component Panel(query: string):
  view:
    text "Lake" filter=(query.trim().isEmpty() ? "none" : "blur(2px)")
"#;
    let check = |src: &str| run("exact check ios", &[("app.contract", src.as_bytes())]).0;
    let bad = check(&source.replace("blur(2px)", "blur(65px)"));
    assert_eq!(
        finding_sites(&bad, "style-binding.computed"),
        [("app.contract", 9)]
    );
    assert!(
        finding(&bad, "regions.style-binding.computed").is_none(),
        "{:?}",
        bad.findings
    );
    assert_eq!(check(source).exit_code, 0);
}

#[test]
fn two_finger_world_refusal_points_to_the_undeclared_entry() {
    let manifest = br#"{
      "app": {"id":"org.exact.game","name":"Game"},
      "worlds": {"garden":"exact-game-plant-life"},
      "apple": {"twoFingerWorlds":["garden","w\u006frld"]}
    }"#;
    let files: super::Files = &[
        ("app.json", manifest),
        (
            "app.contract",
            b"component App:\n  view:\n    text \"Ready\"\n",
        ),
    ];
    for cmd in [
        "exact check ios --strict",
        "exact build ios --plan",
        "exact build ios --release --plan",
    ] {
        let (out, _) = run(cmd, files);
        assert_eq!(out.exit_code, 1, "{cmd}: {:?}", out.findings);
        let error = finding(&out, "apple.twoFingerWorlds").unwrap();
        assert_eq!(error.id, "check.finding");
        let range = error.range.as_ref().unwrap();
        assert_eq!(range.file, "app.json");
        assert_eq!(&manifest[range.start..range.end], br#""w\u006frld""#);
    }
}

#[test]
fn ios_accepts_intersection_list_edges_and_offsets() {
    let source = r#"component App:
  state count = 10
  action loadMore:
    count = min(count + 10, 50)
  view:
    list virtualized=true height=200 estimated-item-height=44:
      for i in range(min(count, 50)) key=i:
        text `Row ${i}` height=44 intersect=loadMore
"#;
    let (web, _) = run(
        "exact check web",
        &[
            (
                "app.json",
                br#"{"app":{"id":"com.example.feed","name":"Feed"}}"#,
            ),
            ("app.contract", source.as_bytes()),
        ],
    );
    assert_eq!(web.exit_code, 0, "{:?}", web.findings);
    let (ios, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    assert_eq!(ios.exit_code, 0, "{:?}", ios.findings);
    let fixed = source
        .replace(" intersect=loadMore", "")
        .replace("list virtualized", "list reachend=loadMore virtualized");
    let offsets = r#"component App:
  state top = 0
  action moved(x: number, y: number):
    top = y
  view:
    scroll height=200 scroll=moved:
      text `Offset ${top}` height=600
"#;
    for repair in [fixed.as_str(), offsets] {
        let (ios, _) = run("exact check ios", &[("app.contract", repair.as_bytes())]);
        assert_eq!(ios.exit_code, 0, "{:?}", ios.findings);
    }
}

#[test]
fn a_filter_and_a_missing_module_keep_their_own_declarations() {
    use exact_apple_tool::{build, Failure};

    let source = r#"use PhotoAsset, pickMedia as attach from "@exact/photos"
component App:
  state query = "none"
  mutation saved as shape PhotoAsset[]
  action record:
    send saved = attach()
  action repeatRecord:
    send saved = attach()
  view:
    column:
      text "Lake" filter=(query.trim())
      button "Record" press=record
      button "Again" press=repeatRecord
"#;
    let manifest = br#"{"app":{"id":"org.exact.test","name":"Test"},"packages":["@exact/photos"]}"#;
    let app = super::Scratch::new(&[("app.contract", source.as_bytes()), ("app.json", manifest)]);
    let options = build::Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let error =
        build::build_app_from(options, "recorder", &app.0.join("app.contract")).unwrap_err();
    let Failure::Admission(findings) = error else {
        panic!("{error:?}");
    };
    for (key, name) in [
        ("style-binding.computed", "filter"),
        ("modules.send", "attach"),
        ("send.modules", "attach"),
        ("completion.modules", "attach"),
    ] {
        let mut matching = findings.iter().filter(|f| f.actual.as_deref() == Some(key));
        let first = matching
            .next()
            .unwrap_or_else(|| panic!("{key}: {findings:?}"));
        assert!(matching.next().is_none(), "{key}: {findings:?}");
        let sites: Vec<_> = first
            .range
            .iter()
            .chain(first.related.iter().map(|r| &r.range))
            .map(|r| (r.line, &source[r.start..r.end]))
            .collect();
        if name == "filter" {
            assert_eq!(sites, [(11, name)]);
        } else {
            assert_eq!(sites, [(6, name), (8, name)], "{key}");
        }
    }
}

#[test]
fn module_refusal_names_only_unlinked_calls_and_explains_the_repair() {
    let entry = br#"use PhotoAsset, pickMedia as attach from "@exact/photos"
use scheduleLocal from "@exact/notifications"
use writeText from "@exact/clipboard"
component Recorder:
  mutation saved as shape PhotoAsset[]
  action record:
    writeText(text="Recording")
    send saved = attach()
    scheduleLocal(id="meal", title="Log a meal")
  view:
    button "Record" press=record
"#;
    let manifest = br#"{
      "app": {"id": "com.example.sample", "name": "Sample"},
      "host": {"ios": {}},
      "packages": ["@exact/photos", "@exact/notifications", "@exact/clipboard"],
      "grants": ["notifications.deliver", "clipboard.write"]
    }"#;
    let (out, _) = run(
        "exact check ios",
        &[("app.json", manifest), ("app.contract", entry)],
    );
    assert_eq!(out.exit_code, 1);
    assert_eq!(finding_sites(&out, "modules.send"), [("app.contract", 8)]);
    let d = finding(&out, "modules.send").unwrap();
    assert_eq!(out.result["errors"], 1);
    let consequences: Vec<_> = d
        .consequences
        .iter()
        .map(|c| c.actual.as_deref().unwrap())
        .collect();
    assert_eq!(consequences, ["completion.modules", "send.modules"]);
    for detail in ["no linked provider", "`pickMedia` from `@exact/photos`"] {
        assert!(d.message.contains(detail), "{d:?}");
    }
    assert!(!d.message.contains("clipboard") && !d.message.contains("scheduleLocal"));
    let repair = d.expected.as_deref().unwrap();
    assert!(repair.contains("exact module new") && repair.contains("modules/<slug>/ios/"));
    let exact_diag::Action::Command { argv } = &d.fixes[0].action else {
        panic!("expected module help in {d:?}");
    };
    assert_eq!(argv, &["exact", "help", "module"]);
}

#[test]
fn names_the_refused_touch_action_and_admits_each_literal_repair() {
    let source = r#"component App:
  view:
    row touch-action="pan-left pan-y":
      text "Entry"
"#;
    let files = [("app.contract", source.as_bytes())];
    let (out, _) = run("exact check ios", &files);
    assert_eq!(out.exit_code, 1);
    let [error] = out.findings.as_slice() else {
        panic!("{:?}", out.findings)
    };
    let range = error.range.as_ref().unwrap();
    assert_eq!(
        (range.file.as_str(), range.line, range.column),
        ("app.contract", 3, 9)
    );
    assert_eq!(&source[range.start..range.end], "touch-action");
    assert_eq!(
        error.actual.as_deref(),
        Some("host.ios.node.0.style.touch_action")
    );
    assert!(
        error.message.contains(r#"touch-action="pan-left pan-y""#),
        "{error:?}"
    );
    let repair = error.expected.as_deref().unwrap();
    for value in ["auto", "none", "pan-x", "pan-y"] {
        assert!(repair.contains(value), "{repair}");
        let fixed = source.replace("pan-left pan-y", value);
        let (out, _) = run("exact check ios", &[("app.contract", fixed.as_bytes())]);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    }
    let (plan, _) = run("exact build ios --plan", &files);
    let reasons = plan.result["native_reasons"].as_array().unwrap();
    let reason = reasons
        .iter()
        .find(|r| r["kind"] == "uikit_style_unsupported")
        .unwrap();
    let detail = reason["detail"].as_str().unwrap();
    assert!(detail.contains("app.contract:3:9"), "{detail}");
    assert!(
        detail.contains(&error.message) && detail.contains(repair),
        "{detail}"
    );
}

#[test]
fn refused_touch_action_keeps_the_controls_own_error() {
    let app = br#"component App:
  view:
    input type="time" step="30" touch-action="pan-left pan-y" aria-label="Time"
"#;
    let (out, _) = run("exact check ios", &[("app.contract", app)]);
    assert!(finding(&out, "host.ios.node.0.style.touch_action").is_some());
    assert!(finding(&out, "host.ios.time-precision").is_some());
}

#[test]
fn percentage_choices_name_only_inexact_literals_and_offer_admitted_values() {
    let source = r#"component App:
  state wide = false
  view:
    row(width=300):
      column(width=wide ? "50%" : "33.333%", height=8)
"#;
    let check = |text: &str| run("exact check ios", &[("app.contract", text.as_bytes())]).0;
    let out = check(source);
    assert_eq!(out.exit_code, 1);
    let key = "style-binding.computed";
    let error = finding(&out, key).unwrap();
    let range = error.range.as_ref().unwrap();
    assert_eq!(&source[range.start..range.end], "width");
    assert_eq!(range.line, 5);
    assert!(error.message.contains("33.333%"), "{error:?}");
    assert!(!error.message.contains("50%"));
    let hint = error.expected.as_deref().unwrap();
    assert!(
        hint.contains("hundredths of a percent") && hint.contains("33.33%"),
        "{hint}"
    );
    let (plan, _) = run(
        "exact build ios --plan",
        &[("app.contract", source.as_bytes())],
    );
    let reason = &plan.result["native_reasons"][0];
    assert_eq!(reason["kind"], "core_engine_unsupported");
    assert!(
        reason["detail"].as_str().unwrap().contains(hint),
        "{reason}"
    );
    for value in ["33.33%", "33.330%", "3333e-2%"] {
        let fixed = check(&source.replace("33.333%", value));
        assert_eq!(fixed.exit_code, 0, "{value}: {:?}", fixed.findings);
    }

    let mixed = source.replace("50%", "66.667%")
        + "      column(overflow-x=wide ? \"hidden\" : \"scroll\")\n";
    let out = check(&mixed);
    let [width, overflow] = out.findings.as_slice() else {
        panic!("{:?}", out.findings);
    };
    assert_eq!(width.range.as_ref().unwrap().line, 5);
    assert!(width.related.is_empty());
    for value in ["33.333%", "66.667%", "66.67%"] {
        assert!(width.message.contains(value), "{width:?}");
    }
    assert_eq!(overflow.range.as_ref().unwrap().line, 6);
    assert_eq!(overflow.actual.as_deref(), Some(key));
    assert!(!overflow.message.contains("percent"));
    assert!(overflow.expected.is_none());
}

#[test]
fn percentage_advice_keeps_the_other_refused_choice() {
    let source = r#"component App:
  state wide = false
  view:
    column(width=wide ? "21474836.48%" : "33.333%")
"#;
    let check = |text: &str| run("exact check ios", &[("app.contract", text.as_bytes())]).0;
    let out = check(source);
    let [precision, range] = out.findings.as_slice() else {
        panic!("{:?}", out.findings);
    };
    assert_eq!(precision.actual.as_deref(), Some("style-binding.computed"));
    assert!(precision.message.contains("33.33%"));
    assert!(!precision.message.contains("21474836.48%"));
    assert_eq!(range.range, precision.range);
    let rounded = check(&source.replace("33.333%", "33.33%"));
    assert_eq!(rounded.findings.as_slice(), std::slice::from_ref(range));
}

#[test]
fn percentage_advice_names_the_authored_shorthand_once() {
    let source = r#"component App:
  state wide = false
  view:
    column(padding=wide ? "50%" : "33.333%")
"#;
    let literal = source.replace(r#"wide ? "50%" : "#, "");
    for text in [source, &literal] {
        let files = &[("app.contract", text.as_bytes())];
        let (check, _) = run("exact check ios", files);
        let [error] = check.findings.as_slice() else {
            panic!("{:?}", check.findings);
        };
        assert!(error.message.contains("1 occurrence"), "{error:?}");
        assert!(error.related.is_empty());
        if text == literal {
            let keys: Vec<_> = std::iter::once(error)
                .chain(&error.consequences)
                .map(|d| d.actual.as_deref().unwrap())
                .collect();
            assert_eq!(
                keys,
                [
                    "value.style.padding_bottom",
                    "value.style.padding_left",
                    "value.style.padding_right",
                    "value.style.padding_top"
                ]
            );
        }
        let (plan, _) = run("exact build ios --plan", files);
        let detail = plan.result["native_reasons"][0]["detail"].as_str().unwrap();
        let rendered = exact_cli::render::envelope(&check);
        for message in [rendered.as_str(), detail] {
            assert!(message.contains("`padding`"), "{message}");
            assert_eq!(message.matches("33.333%").count(), 1, "{message}");
            assert_eq!(message.matches("33.33%").count(), 1, "{message}");
        }
    }
}

#[test]
fn percentage_plan_locates_the_imported_property_in_json_and_text() {
    let files: super::Files = &[
        (
            "app.contract",
            b"use Panel from \"./Panel.contract\"\ncomponent App:\n  view:\n    Panel()\n",
        ),
        (
            "Panel.contract",
            b"component Panel:\n  view:\n    column(width=\"33.333%\")\n",
        ),
    ];
    let (plan, _) = run("exact build ios --plan --json", files);
    let reason = &plan.result["native_reasons"][0];
    assert_eq!(reason["path"], "Panel.contract", "{reason}");
    let text = exact_cli::render::envelope(&plan);
    for message in [reason["detail"].as_str().unwrap(), &text] {
        for term in ["Panel.contract:3:12", "33.333%", "33.33%"] {
            assert_eq!(message.matches(term).count(), 1, "{message}");
        }
    }
}

#[test]
fn percentage_precision_advice_excludes_out_of_range_literals() {
    let source = r#"component App:
  view:
    column:
      row max-width="1.2347e1%"
      row max-width="21474836.48%"
"#;
    let (out, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    let [precision, range] = out.findings.as_slice() else {
        panic!("{:?}", out.findings);
    };
    assert_eq!(precision.actual.as_deref(), Some("value.style.max_width"));
    assert_eq!(precision.range.as_ref().unwrap().line, 4);
    for term in ["max-width", "1.2347e1%", "12.35%"] {
        assert!(precision.message.contains(term), "{precision:?}");
    }
    assert!(precision.related.is_empty());
    assert_eq!(range.range.as_ref().unwrap().line, 5);
    assert_eq!(range.actual, precision.actual);
    assert!(range.expected.is_none());
}

#[test]
fn distinguishes_computed_touch_action_from_other_computed_styles() {
    let source = r#"component App:
  state active = false
  state custom = "visible"
  view:
    column:
      row touch-action=(active ? "auto" : "pan-left pan-y")
      row touch-action="pan-y"
"#;
    let overflow = r#"      row overflow-x=(active ? "hidden" : custom)"#;
    let mixed = format!("{source}{overflow}\n");
    let (out, _) = run("exact check ios", &[("app.contract", mixed.as_bytes())]);
    let key = "host.ios.node.1.style.touch_action";
    let refusal = finding(&out, key).unwrap();
    for choice in ["auto", "pan-left pan-y"] {
        assert!(refusal.message.contains(choice), "{refusal:?}");
    }
    assert!(refusal.expected.as_deref().unwrap().contains("literal"));
    assert_eq!(finding_sites(&out, key), [("app.contract", 6)]);
    assert_eq!(
        finding_sites(&out, "style-binding.computed"),
        [("app.contract", 8)]
    );
    assert_eq!(out.result["errors"], 2);
    let (single, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    assert_eq!(single.result["errors"], 1);
    assert!(finding(&single, key).is_some());
}

#[test]
fn ios_warns_only_for_purposes_missing_from_the_selected_providers() {
    let source = br#"use allowed from "local/where"
use scan from "local/camera"
component App:
  mutation answer as shape bool
  action locate:
    send answer = allowed()
  action capture:
    send answer = scan()
  view:
    column:
      button "Locate" press=locate
      button "Scan" press=capture
"#;
    let manifest = br#"{
      "app": {"id": "com.example.map", "name": "Map"},
      "packages": ["local/where", "local/camera"],
      "grants": ["geolocation", "media.camera"],
      "apple": {"permissions": {
        "NSCameraUsageDescription": "Scan an item.",
        "NSMicrophoneUsageDescription": "Record a note.",
        "NSLocationWhenInUseUsageDescription": "Show nearby items."
      }}
    }"#;
    let files: super::Files = &[
        ("app.contract", source),
        ("app.json", manifest),
        (
            "modules/where/module.contract",
            b"module:\n  requires geolocation\n  async allowed() -> bool\n",
        ),
        ("modules/where/ios/Where.swift", b""),
        (
            "modules/camera/module.contract",
            b"module:\n  requires media.camera\n  present scan() -> bool\n",
        ),
        ("modules/camera/ios/Camera.swift", b""),
    ];
    let microphone = "apple.permissions.NSMicrophoneUsageDescription";
    for cmd in ["exact check ios", "exact build ios --release --plan"] {
        let (out, _) = run(cmd, files);
        assert_eq!(out.exit_code, 0, "{cmd}: {:?}", out.findings);
        let [warning] = out.findings.as_slice() else {
            panic!("{cmd} expected one omitted purpose, got {:?}", out.findings);
        };
        assert_eq!(warning.id, "check.warning");
        assert_eq!(warning.actual.as_deref(), Some(microphone));
        assert!(warning.message.contains(microphone));
        assert!(warning.message.contains("Info.plist"));
    }
    assert_eq!(run("exact check ios --strict", files).0.exit_code, 1);
    assert!(run("exact check", files).0.findings.is_empty());

    let mut unused = files.to_vec();
    unused[0].1 = b"component App:\n  view:\n    text \"Items\"\n";
    let (out, _) = run("exact check ios", &unused);
    assert_eq!(out.findings.len(), 3, "{:?}", out.findings);
    assert!(finding(&out, "apple.permissions.NSCameraUsageDescription").is_some());
    let location = "apple.permissions.NSLocationWhenInUseUsageDescription";
    assert!(finding(&out, location).is_some());
    assert!(finding(&out, microphone).is_some());
}

#[test]
fn stateless_fetch_grant_is_one_warning_for_checks_and_mobile_builds() {
    let contract = b"component App:\n  resource answer = probe() as shape string else empty()\n  view:\n    text answer\n";
    let entry = br#"export function probe() { return typeof fetch; }
export const grants = "net.fetch https://api.example.test";"#;
    let files: super::Files = &[("app.contract", contract), ("app.ts", entry)];
    for cmd in [
        "exact check",
        "exact check ios",
        "exact check android",
        "exact build ios --plan",
        "exact build android --plan",
    ] {
        let (out, _) = run(cmd, files);
        assert_eq!(out.exit_code, 0, "{cmd}: {:?}", out.findings);
        let skipped = cmd == "exact check ios" && exact_js_ts_build::Tools::resolve().is_err();
        assert_eq!(
            finding(&out, "contract-ts-tools-missing").is_some(),
            skipped
        );
        assert_eq!(
            out.findings.len(),
            1 + usize::from(skipped),
            "{cmd}: {:?}",
            out.findings
        );
        assert!(out.findings.iter().all(|d| d.id == "check.warning"));
        assert_eq!(
            finding_sites(&out, "[grant-stateless-fetch]"),
            [("app.ts", 2)]
        );
    }
    let (strict, _) = run("exact build ios --plan --strict", files);
    assert_eq!(strict.exit_code, 1);
    assert_eq!(strict.findings[0].id, "check.warning");
    let plain = b"component App:\n  view:\n    text \"Ready\"\n";
    let (out, _) = run("exact check ios", &[("app.contract", plain), files[1]]);
    assert!(out.findings.is_empty(), "{:?}", out.findings);
}

#[test]
fn notifications_are_linked_on_standalone_apple_hosts_and_web() {
    let entry = br#"use scheduleLocal from "@exact/notifications"
component App:
  action remind:
    scheduleLocal(id="review", title="Read", body="Chapter 3", requestPermission=true)
  view:
    button "Notify" press=remind
"#;
    let manifest = br#"{
      "app": {"id": "dev.exact.sample", "name": "Sample"},
      "packages": ["@exact/notifications"],
      "grants": ["notifications.deliver"]
    }"#;
    for op in ["exact check ios", "exact check macos", "exact check web"] {
        let (out, _) = run(op, &[("app.json", manifest), ("app.contract", entry)]);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
}

#[test]
fn notification_permission_is_scoped_to_the_authored_case() {
    let manifest = br#"{"app":{"id":"dev.exact.read","name":"Read"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#;
    let entry = br#"use scheduleLocal from "@exact/notifications"
component App:
  action remind:
    scheduleLocal(id="review", title="Read", body="Chapter 3", requestPermission=true)
  view:
    button "Notify" press=remind testId="notify"
"#;
    let tests = br#"test "approved":
  prefer permission.notifications granted
  tap "notify"
  expect no failures
test "blocked":
  prefer permission.notifications denied
  tap "notify"
  expect no failures
test "absent":
  tap "notify"
  expect no failures
"#;
    let (out, _) = run(
        "exact test",
        &[
            ("app.json", manifest),
            ("app.contract", entry),
            ("app.test.contract", tests),
        ],
    );
    let rows = out.result["tests"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{:?}", out.findings);
    assert_eq!(rows[0]["failures"], serde_json::json!([]), "{rows:?}");
    assert!(
        rows[1]["failures"].to_string().contains("PermissionDenied"),
        "{rows:?}"
    );
    assert!(
        !rows[2]["failures"].as_array().unwrap().is_empty(),
        "{rows:?}"
    );
}

#[test]
fn scroll_behavior_refusals_name_the_declaration_and_repair() {
    let source = r#"component App:
  view:
    scroll height=100 scroll-behavior="smooth":
      text "Today"
"#;
    for host in ["macos", "android"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes())],
        );
        let error = finding(&report, "style.scroll_behavior").unwrap();
        let range = error.range.as_ref().unwrap();
        assert_eq!(&source[range.start..range.end], "scroll-behavior");
        assert!(error
            .expected
            .as_deref()
            .unwrap()
            .contains("Omit `scroll-behavior`"));
    }
}

#[test]
fn source_link_returns_a_browser_result_on_supported_hosts() {
    let entry =
        include_bytes!("../../../modules/packages/in-app-browser/tests/reader/app.contract");
    let manifest = include_bytes!("../../../modules/packages/in-app-browser/tests/reader/app.json");
    let files = [("app.json", &manifest[..]), ("app.contract", &entry[..])];
    for op in [
        "exact check ios",
        "exact check android",
        "exact check macos",
        "exact check web",
    ] {
        let (out, _) = run(op, &files);
        assert_eq!(out.exit_code, 0, "{op}: {:?}", out.findings);
    }
    let tests =
        include_bytes!("../../../modules/packages/in-app-browser/tests/reader/app.test.contract");
    let (out, _) = run(
        "exact test",
        &[files[0], files[1], ("app.test.contract", tests)],
    );
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let (out, _) = run("exact check linux", &files);
    assert!(
        finding(&out, "[contract-module-target-unsupported]").is_some(),
        "{:?}",
        out.findings
    );
    let collection = String::from_utf8_lossy(entry).replace(
        "component App:",
        "type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (title desc)
component App:",
    ) + "      list virtualized=true height=384 estimated-item-height=48:
        for n in notes:
          text n.title
";
    let mut world: serde_json::Value = serde_json::from_slice(manifest).unwrap();
    world["worlds"] = serde_json::json!({"world":"exact-game-plant-life"});
    let world = world.to_string();
    let canvas = format!(
        "{}      canvas surface=world() width=40 height=32\n",
        String::from_utf8_lossy(entry)
    );
    fn refuse(command: &str, inputs: super::Files<'_>, reason: &str) {
        let (out, _) = run(command, inputs);
        let mut errors = out
            .findings
            .iter()
            .filter(|d| d.message.contains("openBrowser"));
        let error = errors
            .next()
            .unwrap_or_else(|| panic!("{command}: {:?}", out.findings));
        assert!(
            error.message.contains(reason) && errors.next().is_none(),
            "{command}: {:?}",
            out.findings
        );
        assert_ne!(out.exit_code, 0);
    }
    for host in ["android", "ios", "macos"] {
        for command in [
            format!("exact check {host}"),
            format!("exact build {host} --plan"),
        ] {
            refuse(
                &command,
                &[files[0], ("app.contract", collection.as_bytes())],
                "collections",
            );
            if host == "android" {
                refuse(&format!("{command} --host-pack stage"), &files, "host pack");
            } else {
                refuse(
                    &command,
                    &[
                        ("app.json", world.as_bytes()),
                        ("app.contract", canvas.as_bytes()),
                    ],
                    "worlds",
                );
            }
        }
    }
    let bare = String::from_utf8_lossy(entry).replace("send reader = ", "");
    let invalid = [files[0], ("app.contract", bare.as_bytes())];
    for command in [
        "exact build macos --dmg",
        "exact build android --host-pack stage --sdk simulator",
        "exact build android --host-pack stage --release --plan",
        "exact build ios --profile play",
        "exact build ios --store-input bad",
    ] {
        let (out, _) = run(command, &invalid);
        assert_eq!(out.exit_code, 2, "{command}: {:?}", out.findings);
    }
    let (out, _) = run("exact check web", &invalid);
    assert!(finding(&out, "[contract-module-kind]")
        .unwrap()
        .message
        .contains("send"));

    for text in ["missingName", "\"Ready\""] {
        let source = format!("component App:\n  view:\n    text {text}\n");
        let unused = [files[0], ("app.contract", source.as_bytes())];
        let (out, _) = run("exact build ios --sdk device", &unused);
        assert_eq!(out.findings[0].id, "build.signing-unavailable");
        if !cfg!(windows) {
            let (out, _) = run("exact build android --host-pack stage", &unused);
            assert_eq!(out.exit_code, 2, "{:?}", out.findings);
            assert!(out.findings[0].message.contains("Windows"));
        }
    }
}

#[test]
fn compositionend_requires_an_editor_with_a_commit_signal() {
    let app = include_bytes!("../../../apple/tool/tests/fields/composition.contract");
    for host in ["ios", "macos", "android", "linux", "web"] {
        let (report, _) = run(
            &format!("exact check {host}"),
            &[
                ("app.contract", app),
                ("app.json", include_bytes!("../../../apps/hello/app.json")),
            ],
        );
        let admitted = matches!(host, "ios" | "macos" | "web" | "android");
        assert_eq!(report.exit_code, i32::from(!admitted), "{host} {report:?}");
        if !admitted {
            assert!(
                report
                    .findings
                    .iter()
                    .any(|d| d.message.contains("compositionend") && d.message.contains("submit")),
                "{host} {report:?}"
            );
        }
    }
}

#[test]
fn markdown_block_moves_need_a_web_entry() {
    let source = br#"component App:
  state body = "top\n\nbottom"
  action up:
    format("draft", "moveBlockUp")
  action down:
    format("draft", "moveBlockDown")
  view:
    column:
      textarea id="draft" aria-label="Draft" markup="markdown" bind=body
      button "Up" press=up
      button "Down" press=down
"#;
    let files = [("app.contract", &source[..])];
    for host in ["ios", "macos", "android", "linux"] {
        let (out, _) = run(&format!("exact check {host}"), &files);
        let key = "command.format";
        assert_eq!(out.findings.len(), 1, "{host} {:?}", out.findings);
        assert_eq!(
            finding_sites(&out, key),
            [("app.contract", 4), ("app.contract", 6)],
            "{host} {:?}",
            out.findings
        );
        let hint = finding(&out, key).unwrap().expected.as_deref().unwrap();
        assert!(hint.contains("web") && hint.contains("Remove"));
    }
}

#[test]
fn markdown_format_keeps_other_linux_refusals() {
    let source = r#"component App:
  action apply:
    format("draft", "bold")
  view:
    column wakelock="screen":
      textarea id="draft" aria-label="Draft" markup="markdown"
      button "Bold" press=apply
"#;
    let manifest = br#"{"app":{"id":"dev.exact.editor","name":"Editor"}}"#;
    let check = |app: &str| {
        let files = [
            ("app.contract", app.as_bytes()),
            ("app.json", &manifest[..]),
        ];
        run("exact check linux", &files).0
    };
    let out = check(source);
    let key = "command.format";
    assert_eq!(finding_sites(&out, key), [("app.contract", 3)]);
    let hint = finding(&out, key).unwrap().expected.as_deref().unwrap();
    assert!(
        hint.contains("web") && !hint.contains("moveBlock"),
        "{hint}"
    );
    assert!(
        out.findings
            .iter()
            .any(|f| f.message.contains("prop.wakelock")),
        "{out:?}"
    );

    let origin = include_str!("../../../contract/corpus/origin-collection.contract")
        .replace("    draft = v", r#"    format("draft", "moveBlockUp")"#);
    let out = check(&origin);
    let range = finding(&out, key).unwrap().range.as_ref().unwrap();
    assert_eq!(&origin[range.start..range.end], "format");
    assert_eq!(out.findings.len(), 1);
}

#[test]
fn ios_check_compiles_app_ts_for_named_sources() {
    let contract = b"component App:\n  resource answer = pick(1) as shape string else empty()\n  view:\n    text answer\n";
    let check = |cmd, entry: &[u8]| run(cmd, &[("app.contract", contract), ("app.ts", entry)]).0;
    let bad =
        b"const rows = [\"a\", \"b\"];\nexport function pick(n: number) { return rows[n]!; }\n";
    for cmd in ["exact check android", "exact check --strict"] {
        let out = check(cmd, bad);
        assert_eq!(out.exit_code, 0, "{cmd}: {:?}", out.findings);
        assert!(out.findings.is_empty(), "{cmd}: {:?}", out.findings);
    }
    let refused = check("exact check ios", bad);
    if exact_js_ts_build::Tools::resolve().is_err() {
        assert_eq!(refused.exit_code, 0, "{:?}", refused.findings);
        assert!(finding(&refused, "contract-ts-tools-missing").is_some());
        return;
    }
    assert_eq!(refused.exit_code, 1, "{:?}", refused.findings);
    let [error] = refused.findings.as_slice() else {
        panic!("{:?}", refused.findings);
    };
    assert!(
        error.message.contains("contract-ts-admission") && error.message.contains("app.ts:2:"),
        "{error:?}"
    );
    let good =
        b"const rows = [\"a\", \"b\"];\nexport function pick(n: number) { return rows.at(n)!; }\n";
    let admitted = check("exact check ios", good);
    assert_eq!(admitted.exit_code, 0, "{:?}", admitted.findings);
    assert!(admitted.findings.is_empty(), "{:?}", admitted.findings);
}
