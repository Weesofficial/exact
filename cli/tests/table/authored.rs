use super::{finding, finding_sites, run, Files};

#[test]
fn android_accepts_both_reveals_and_a_file_input_that_a_button_opens() {
    let plain = include_str!("../../../engine/core-engine/tests/fixtures/nested-reveal.contract");
    let mixed = include_str!("../../../semantics/corpus/actions/scroll-into-view.contract");
    let file = r#"component App:
  action choose:
    showPicker("docs")
  view:
    column:
      button "Attach" press=choose
      input id="docs" type="file" accept=".epub" multiple aria-label="Attach" display="none"
"#;
    let grants = br#"{"app":{"id":"example.scroll","name":"Scroll"},"grants":["clipboard.write"]}"#;
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        for app in [plain, mixed, file] {
            let (out, _) = run(
                command,
                &[("app.contract", app.as_bytes()), ("app.json", grants)],
            );
            assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        }
    }
}

#[test]
fn file_pickers_admit_an_error_action_on_a_file_input() {
    let source = br#"component App:
  state problem = ""
  action loaded(files: Picked[]):
    problem = ""
  action failedImport(message: string):
    problem = message
  view:
    column:
      input type="file" change=loaded error=failedImport aria-label="Import"
      text problem
"#;
    let manifest = br#"{"app":{"id":"example.import","name":"Import"}}"#;
    let check = |host: &str| {
        let files: Files = &[("app.contract", source), ("app.json", manifest)];
        run(&format!("exact check {host}"), files).0
    };
    for host in ["android", "ios", "linux", "macos"] {
        let out = check(host);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    let out = check("windows");
    assert!(
        out.findings
            .iter()
            .any(|f| f.message == "Windows does not operate `file` controls yet."),
        "{:?}",
        out.findings
    );
}

#[test]
fn a_host_without_folders_or_a_computed_accept_names_what_works() {
    let check = |host: &str, attribute: &str| {
        let source = format!(
            r#"component App:
  state kinds = ".zip"
  state count = 0
  action loaded(files: Picked[]):
    count = files.length
  view:
    column:
      input type="file" {attribute} change=loaded aria-label="Import"
      text `${{count}}`
"#
        );
        let files: Files = &[("app.contract", source.as_bytes())];
        run(&format!("exact check {host}"), files).0
    };
    for host in ["android", "ios", "macos"] {
        let out = check(host, "webkitdirectory=false");
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    for host in ["linux", "ios", "macos", "android", "windows"] {
        for (attribute, message) in [
            (
                "webkitdirectory=true",
                "cannot choose a folder in a file input. On Android",
            ),
            (
                "accept=kinds",
                "cannot read a computed `accept` in a file input. Remove the file input",
            ),
        ] {
            let out = check(host, attribute);
            if host == "windows" || (host == "android" && attribute == "webkitdirectory=true") {
                assert!(
                    out.findings.iter().any(|f| f.message.contains(message)),
                    "{host}: {:?}",
                    out.findings
                );
            } else {
                assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
            }
        }
    }
}

#[test]
fn only_finder_drop_targets_admit_import_errors() {
    let check = |host: &str, attributes: &str| {
        let source = format!(
            r#"component App:
  state result = ""
  action receive:
    result = "Done"
  action failed(message: string):
    result = message
  view:
    column drop=receive {attributes}:
      link href="/notes" draggable=true dataTransfer=DataTransfer(text="Tea", type="x-exact/card", data="42"):
        text "Tea"
      text result
"#
        );
        run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes())],
        )
        .0
    };
    for host in ["ios", "macos", "android", "linux"] {
        let out = check(host, r#"dropAccept="image/*, .csv""#);
        if matches!(host, "ios" | "macos") {
            assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        } else {
            assert_ne!(out.exit_code, 0, "{host}");
            assert!(
                out.findings
                    .iter()
                    .any(|f| f.message.contains("dropAccept")),
                "{host}: {:?}",
                out.findings
            );
        }
    }
    let files = r#"dropAccept="x-exact/file" error=failed"#;
    let out = check("macos", files);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    for host in ["ios", "android", "linux", "macos"] {
        let local = r#"dropAccept="x-exact/card" error=failed"#;
        let out = check(host, if host == "macos" { local } else { files });
        let refusal = finding(&out, "handlers.drop-error").expect(host);
        assert!(refusal.message.contains("Remove `error`"), "{refusal:?}");
    }
    let out = check("macos", "");
    let refusal = finding(&out, "handlers.drop-target").unwrap();
    assert!(refusal.message.contains("text/csv,.csv"), "{refusal:?}");
}

#[test]
fn android_rotation_refuses_a_field_inside_after_mounting() {
    let source = br#"component App:
  state shown = true
  view:
    column:
      view rotate="30deg" -exact-layout-transition="200ms ease"
      view rotate="30deg" -exact-layout-transition="200ms ease":
        if shown:
          input aria-label="Conditional field"
      view rotate="30deg" -exact-layout-transition="200ms ease":
        for label in ["Repeated field"] key=label:
          input aria-label=label
      view rotate="30deg" -exact-layout-transition="200ms ease":
        Editor()
      Shell():
        if shown:
          input aria-label="Slotted field"
      view rotate="0deg" -exact-layout-transition="none":
        Editor()
component Shell:
  slot
  view:
    view rotate="30deg" -exact-layout-transition="200ms ease":
      children
component Editor:
  view:
    input aria-label="Component field"
"#;
    let (out, _) = run("exact check android", &[("app.contract", source)]);
    assert_eq!(
        finding_sites(&out, "value.style.rotate"),
        [6, 9, 12, 22].map(|line| ("app.contract", line))
    );
    assert!(finding(&out, "value.style.layout_transition").is_none());
}

#[test]
fn hostless_tests_run_actions_on_an_ios_card() {
    let files: Files = &[
        (
            "app.contract",
            br##"component App:
  state status = "Ready"
  state x = 0
  action drag(dx: number, dy: number):
    x = x + dx
  action cancel:
    x = 0
  action copy:
    copyText(status)
    status = "Copied"
  view:
    column -exact-layout-transition="300ms ease":
      box width=80 height=40 pan=drag pancancel=cancel rotate="10deg" background-image="linear-gradient(#112233, #445566)"
      text status user-select="text" testId="status"
      button "Copy" press=copy testId="copy"
"##,
        ),
        (
            "app.json",
            br#"{"app":{"id":"org.example.card","name":"Card"},"grants":["clipboard.write"]}"#,
        ),
        (
            "app.test.contract",
            br#"test "copy the label":
  expect text "status" == "Ready"
  tap "copy"
  expect text "status" == "Copied"
"#,
        ),
    ];
    let without_grant = [files[0], files[2]];
    let (ungranted, _) = run("exact test app.test.contract", &without_grant);
    assert_ne!(ungranted.exit_code, 0);
    assert!(
        ungranted
            .findings
            .iter()
            .any(|f| f.message.contains("clipboard.write")),
        "{ungranted:?}"
    );
    let (checked, _) = run("exact check ios app.contract", files);
    assert_eq!(checked.exit_code, 0, "{:?}", checked.findings);
    let (out, _) = run("exact test app.test.contract", files);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    assert!(out.result["tests"][0]["checkpoint"].is_string());
}

#[test]
fn a_test_runs_beside_a_style_that_the_host_refuses() {
    let files: Files = &[
        (
            "app.contract",
            br#"component App:
  view:
    box column-count=2 width=40 height=40:
      text "Ready" testId="status"
"#,
        ),
        (
            "app.test.contract",
            br#"test "read the label":
  expect text "status" == "Ready"
"#,
        ),
    ];
    let (out, _) = run("exact check ios app.contract", files);
    assert!(out.exit_code != 0, "{out:?}");
    let named = |f: &exact_diag::Diagnostic| {
        f.message.contains("column") || f.actual.as_deref().is_some_and(|a| a.contains("column"))
    };
    assert!(out.findings.iter().any(named), "{out:?}");
    let (out, _) = run("exact test app.test.contract", files);
    assert_eq!(out.text, "1 tests, 0 failed", "{out:?}");
}

#[test]
fn standalone_copy_uses_the_compiled_apps_grant() {
    let card = br#"component Card:
  state status = "Ready"
  action copy:
    copyText(status)
    status = "Copied"
  view:
    column:
      button "Copy" press=copy testId="copy"
      text status testId="status"

test "copy the card":
  tap "copy"
  expect text "status" == "Copied"
"#;
    let granted =
        br#"{"app":{"id":"org.example.card","name":"Card"},"grants":["clipboard.write"]}"#;
    let plain = br#"{"app":{"id":"org.example.card","name":"Card"}}"#;
    for (root, nested, allowed) in [
        (granted.as_slice(), plain.as_slice(), true),
        (plain.as_slice(), granted.as_slice(), false),
    ] {
        let files: Files = &[
            (
                "app.contract",
                b"component App:\n  view:\n    text \"Home\"\n",
            ),
            ("app.json", root),
            ("screens/Card.contract", card),
            ("screens/app.json", nested),
        ];
        let (out, _) = run("exact test screens/Card.contract", files);
        assert_eq!(out.exit_code == 0, allowed, "{out:?}");
        if !allowed {
            assert!(
                out.findings
                    .iter()
                    .any(|f| f.message.contains("clipboard.write")),
                "{out:?}"
            );
        }
    }
}

#[test]
fn a_hint_of_whole_characters_passes_its_driven_test() {
    let hint = include_bytes!("../../../apps/web-fixture/expr/graphemes.contract");
    let app = br#"{"app":{"id":"org.example.hint","name":"Hint"}}"#;
    let files: Files = &[("app.contract", hint), ("app.json", app)];
    let (out, _) = run("exact test app.contract", files);
    assert_eq!(out.exit_code, 0, "{out:?}");
}

#[test]
fn check_pairs_unsupported_bindings_with_their_own_repairs() {
    let button = br#"component App:
  view:
    button "Save" id="save" -exact-control-size="small"
"#;
    let source = r#"component App:
  state size = "small"
  action edit(value: string):
    size = value
  view:
    column wakelock="screen" orientationlock="current":
      textarea aria-label="Message" field-sizing="content" resize="vertical"
      input aria-label="Size" value=size input=edit
      button "Save" -exact-control-size=size
      list virtualized=true height=100 scroll-start="end":
        for i in range(80) key=i:
          text i
"#;
    for host in ["ios", "macos", "android"] {
        let command = format!("exact check {host}");
        let (ok, _) = run(&command, &[("app.contract", button)]);
        assert_eq!(ok.exit_code, 0, "{host}: {:?}", ok.findings);
        assert!(ok.findings.is_empty(), "{host}: {:?}", ok.findings);
        let (report, _) = run(&command, &[("app.contract", source.as_bytes())]);
        assert_eq!(report.exit_code, 1, "{host}: {:?}", report.findings);
        let admitted = |key: &str| {
            for name in [key, &format!("value.{key}")] {
                assert!(finding(&report, name).is_none(), "{host} {name} {report:?}");
            }
        };
        let refused = |key: &str, spelling: &str, hint: &str| {
            let diagnostic =
                finding(&report, key).unwrap_or_else(|| panic!("{host} {key} {report:?}"));
            let range = diagnostic.range.as_ref().unwrap();
            assert_eq!(range.file, "app.contract");
            assert_eq!(&source[range.start..range.end], spelling, "{host} {key}");
            let repair = diagnostic.expected.as_deref().unwrap();
            assert!(
                repair.contains(hint) && diagnostic.message.contains(repair),
                "{host} {key} {diagnostic:?}"
            );
        };
        admitted("list.window-policy");
        admitted("prop.wakelock");
        if host != "macos" {
            admitted("prop.orientationlock");
        } else {
            refused("prop.orientationlock", "orientationlock", "orientation");
            refused("value.style.resize", "resize", "textarea");
        }
        refused(
            "value.style.field_sizing",
            "field-sizing",
            "`-exact-text-axis=\"vertical\"`. Give it `value` and an `input` handler",
        );
        assert!(
            finding(&report, "style.control_size").is_none(),
            "{host} {report:?}"
        );
        refused(
            "value.style.control_size",
            "-exact-control-size",
            "mini, small, regular, large or extra-large",
        );
    }
}

#[test]
fn native_clipboard_package_write_uses_the_app_grant() {
    let source = br#"use writeText from "@exact/clipboard"
component App:
  action copy:
    writeText(text="hi")
  view:
    button "Copy" press=copy
"#;
    for host in ["ios", "macos", "android", "linux"] {
        let manifest = br#"{"app":{"id":"org.example.notes","name":"Notes"},"packages":["@exact/clipboard"],"grants":["clipboard.write"]}"#;
        let (out, _) = run(
            &format!("exact check {host} app.contract"),
            &[("app.contract", source), ("app.json", manifest)],
        );
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        let ungranted =
            br#"{"app":{"id":"org.example.notes","name":"Notes"},"packages":["@exact/clipboard"]}"#;
        let (denied, _) = run(
            &format!("exact check {host} app.contract"),
            &[("app.contract", source), ("app.json", ungranted)],
        );
        assert_ne!(denied.exit_code, 0);
        assert!(
            denied
                .findings
                .iter()
                .any(|f| f.message.contains("clipboard.write")),
            "{host}: {:?}",
            denied.findings
        );
    }
}

#[test]
fn seeded_linux_clipboard_writer_needs_an_explicit_write_grant() {
    let source = br#"component App:
  action copy:
    copyText("lime")
  view:
    button "Copy" press=copy
"#;
    for (grant, allowed) in [("clipboard.write", true), ("clipboard.read", false)] {
        let json =
            format!(r#"{{"app":{{"id":"org.example.clip","name":"Clip"}},"grants":["{grant}"]}}"#);
        let (out, _) = run(
            "exact check linux",
            &[("app.contract", source), ("app.json", json.as_bytes())],
        );
        assert_eq!(out.exit_code == 0, allowed, "{out:?}");
        if !allowed {
            assert!(out
                .findings
                .iter()
                .any(|f| f.message.contains("clipboard.write")));
        }
    }
}

#[test]
fn ios_vector_refusals_locate_each_dynamic_operand() {
    let source = r#"component App:
  state d = "M0 0 L100 100"
  state w = 7
  state on = true
  view:
    svg width=40 height=40 viewBox="0 0 100 100":
      path fill="gray" d=d stroke-width=w stroke-opacity=(on ? 0.4 : 1) stroke-miterlimit=w
      circle cx=w cy=50 r=w fill=(on ? "red" : "blue")
"#;
    let (report, _) = run("exact check ios", &[("app.contract", source.as_bytes())]);
    let mut operands = Vec::new();
    for diagnostic in &report.findings {
        if diagnostic.actual.as_deref() != Some("host.ios.vector") {
            continue;
        }
        let range = diagnostic.range.as_ref().unwrap();
        let attr = &source[range.start..range.end];
        assert!(
            diagnostic.message.contains(&format!("dynamic {attr}")),
            "{diagnostic:?}"
        );
        assert!(diagnostic.expected.as_ref().unwrap().contains("literal"));
        operands.push(attr);
    }
    operands.sort_unstable();
    assert_eq!(operands, ["stroke-miterlimit"], "{report:?}");
    let fixed = source.replace("stroke-miterlimit=w", "stroke-miterlimit=4");
    let (accepted, _) = run("exact check ios", &[("app.contract", fixed.as_bytes())]);
    assert_eq!(accepted.exit_code, 0, "{accepted:?}");
}

#[test]
fn conditional_root_drawing_names_a_parent_that_admits_the_same_shapes() {
    let source = r#"component App:
  state on = true
  view:
    svg width=40 height=40 viewBox="0 0 100 100":
      if on:
        circle cx=50 cy=50 r=8 fill="gray"
"#;
    let check = |src: &str| run("exact check ios", &[("app.contract", src.as_bytes())]).0;
    let refused = check(source);
    let issue = finding(&refused, "regions.container").unwrap();
    let span = issue.range.as_ref().unwrap();
    assert_eq!(&source[span.start..span.end], "svg");
    assert!(issue.message.contains("column"), "{issue:?}");
    let (view, drawing) = source.split_once("    svg").unwrap();
    let inside = drawing.trim_end().replace('\n', "\n  ");
    let fixed = format!("{view}    column:\n      svg{inside}\n");
    let accepted = check(&fixed);
    assert_eq!(accepted.exit_code, 0, "{accepted:?}");
    // A second drawing with a condition, inside a group, keeps the first one admitted.
    let group = "      svg width=20 height=20:\n        g:\n          if on:\n            circle cx=5 cy=5 r=4\n";
    let nested = check(&format!("{fixed}{group}"));
    assert_eq!(nested.exit_code, 0, "{nested:?}");
}

#[test]
fn preview_offers_a_web_link_for_a_companion_query() {
    let source = br#"component App:
  action check:
    canOpenURL("reader:1", "link")
  view:
    button "Check" id="link" press=check
"#;
    let (check, _) = run("exact check --strict", &[("app.contract", source)]);
    let key = "command.canOpenURL";
    assert_eq!(finding_sites(&check, key), [("app.contract", 3)]);
    assert!(finding(&check, key)
        .and_then(|d| d.expected.as_deref())
        .is_some_and(|hint| hint.contains("web link")));
}

#[test]
fn preview_locates_only_the_refused_literal_link_properties() {
    let source = b"component App:\n  view:\n    column:\n      link href=\"/\":\n        text \"Home\"\n      link href=\"settings\":\n        text \"Settings\"\n      link href=\"details\":\n        text \"Details\"\n";
    let (check, _) = run("exact check --strict", &[("app.contract", source)]);
    let [finding] = check.findings.as_slice() else {
        panic!("{:?}", check.findings)
    };
    assert_eq!(finding.actual.as_deref(), Some("value.prop.href"));
    let ranges: Vec<_> = finding
        .range
        .iter()
        .chain(finding.related.iter().map(|r| &r.range))
        .map(|r| {
            assert_eq!(&source[r.start as usize..r.end as usize], b"href");
            (r.line, r.column)
        })
        .collect();
    assert_eq!(ranges, [(6, 12), (8, 12)]);
    let text = exact_cli::render::envelope(&check);
    for entry in [
        finding.message.as_str(),
        "app.contract:6:12",
        "app.contract:8:12",
    ] {
        assert_eq!(text.matches(entry).count(), 1, "{text}");
    }
}

#[test]
fn check_prints_each_compiler_diagnostic_once_with_its_fix() {
    for source in [
        include_str!("../../../diag/fixtures/check.warning/input/app.contract"),
        include_str!("../../../diag/fixtures/check.finding/input/app.contract"),
    ] {
        let (check, _) = run("exact check", &[("app.contract", source.as_bytes())]);
        let [finding] = check.findings.as_slice() else {
            panic!("{:?}", check.findings)
        };
        let text = exact_cli::render::envelope(&check);
        assert_eq!(text.matches(&finding.message).count(), 1, "{text}");
        assert!(text.contains(&finding.fixes[0].title), "{text}");
    }
}

#[test]
fn hostless_tests_build_imported_data_in_the_cli() {
    let files: Files = &[
        (
            "app.contract",
            br#"type Item = { title: string }
component App:
  resource item = load() as shape Item else empty(title="Loading")
  view:
    text item.title testId="status"
"#,
        ),
        (
            "app.json",
            br#"{"app":{"id":"dev.exact.items","name":"Items"}}"#,
        ),
        (
            "app.test.contract",
            br#"test "read imported item"
  clock settle
  expect text "status" == "Hill"
  expect state item.title == "Hill"
"#,
        ),
        ("app.ts", b"export { load } from './items';"),
        (
            "items.ts",
            b"import item from './item.json'; export const load = () => item;",
        ),
        ("item.json", br#"{"title":"Hill"}"#),
    ];
    let (out, _) = run("exact test app.test.contract", files);
    if exact_js_ts_build::Tools::resolve().is_err() {
        assert_ne!(out.exit_code, 0);
        let message = &out.findings[0].message;
        assert!(
            message.contains("EXACT_TS_TOOLS_DIR") && message.contains("./items"),
            "{message}"
        );
        return;
    }
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let (missing, _) = run("exact test app.test.contract", &files[..files.len() - 1]);
    assert_ne!(missing.exit_code, 0);
    assert!(
        missing.findings[0].message.contains("item.json"),
        "{missing:?}"
    );
}

#[path = "linux_planning.rs"]
mod linux_planning;
#[path = "live_rust.rs"]
mod live_rust;
pub(super) use live_rust::live_files;
use live_rust::{LIVE_APP, LIVE_QUERY};

#[test]
fn a_test_reads_that_a_forgotten_setting_is_not_kept() {
    let contract = br#"component App:
  state units = "C" persist
  state forget = 0
  action choose:
    units = "F"
  action reset:
    if units != "C":
      forget units
  action forgetAll:
    reset()
    forget = forget + 1
  view:
    column:
      text `${units} ${forget}` testId="shown"
      button "F" press=choose testId="choose"
      button "Reset" press=forgetAll testId="reset"
"#;
    let suite = r#"test "forgets":
  stored units "K"
  expect text "shown" == "K 0"
  tap "reset"
  expect text "shown" == "C 1"
  reload
  expect text "shown" == "C 0"
  tap "choose"
  reload
  expect text "shown" == "F 0"
"#;
    let (out, _) = run(
        "exact test",
        &[
            ("app.contract", contract),
            ("app.test.contract", suite.as_bytes()),
        ],
    );
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    assert_eq!(out.result["tests"].as_array().unwrap().len(), 1);
}

#[test]
fn apple_missing_view_sources_locate_each_used_tag_once() {
    let source = br#"component App:
  view:
    column:
      demo-reply width=80 height=20
      demo-marks width=80 height=20
      demo-reply width=100 height=20
"#;
    let manifest = br#"{"name":"View Check","app":{"id":"dev.example.viewcheck","name":"View Check"},"host":{"macos":{"minimumOS":"14.0"}},"modules":["demo-reply","demo-marks","demo-unused"]}"#;
    for host in ["macos", "ios"] {
        let (out, _) = run(
            &format!("exact check {host} app.contract --json"),
            &[("app.contract", source), ("app.json", manifest)],
        );
        assert_eq!(out.findings.len(), 2, "{host}: {:?}", out.findings);
        for (tag, line) in [("demo-reply", 4), ("demo-marks", 5)] {
            let finding = out
                .findings
                .iter()
                .find(|f| f.message.contains(tag))
                .unwrap();
            assert!(finding.message.contains("modules/apple/*.swift"));
            assert_eq!(finding.range.as_ref().unwrap().line, line);
        }
    }
}

#[test]
fn seeded_linux_local_activity_planning_checks_the_entire_declaration() {
    let app = include_bytes!("../../../host/linux/trials/gtk/departure/app.contract");
    let placement = include_bytes!("../../../host/linux/trials/gtk/departure/activities.contract");
    let json = include_str!("../../../host/linux/trials/gtk/departure/app.json");
    let push = json.replace("\"title\":", "\"push\": true, \"title\":");
    for command in ["exact check linux", "exact build linux --plan"] {
        if command.contains("build") && !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            continue;
        }
        let mut files: Vec<(&str, &[u8])> = vec![
            ("app.contract", app),
            ("activities.contract", placement),
            ("app.json", json.as_bytes()),
        ];
        let (out, dir) = run(command, &files);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        assert_eq!(out.result["activities"]["lifetime"], "session");
        assert!(!dir.0.join("target").exists());
        if command.contains("build") {
            assert_eq!(out.result["host"]["runner"], "exact-linux-activities");
        }
        let timed = std::str::from_utf8(app).unwrap().replace(
            "      text \"Mountain View\"",
            "      time datetime=departure.at format=\"countdown\"",
        );
        assert_ne!(timed.as_bytes(), app);
        let mut countdown = files.clone();
        countdown[0].1 = timed.as_bytes();
        let (out, _) = run(command, &countdown);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        files[2].1 = push.as_bytes();
        let (out, _) = run(command, &files);
        assert_ne!(out.exit_code, 0);
        assert!(
            out.findings.iter().any(|f| f.message.contains("push")),
            "{:?}",
            out.findings
        );
        files[2].1 = json.as_bytes();
        files.push(("app.ts", b"export function unused() {}"));
        let (out, _) = run(command, &files);
        assert_ne!(out.exit_code, 0);
    }
}

#[test]
fn seeded_linux_activity_queries_require_both_services_without_running_cargo() {
    let source = include_str!("../../../host/linux/trials/gtk/departure/app.contract");
    let placement = include_bytes!("../../../host/linux/trials/gtk/departure/activities.contract");
    let app = source
        .replace(
            "component App:",
            "component App:\n  resource train = twice(55) as shape number",
        )
        .replace("train=101", "train=train");
    let json = include_str!("../../../host/linux/trials/gtk/departure/app.json").replace(
        "\"live_activities\":",
        r#""rust":{"module":{"package":"sample-logic"}},"live_activities":"#,
    );
    let push = json.replace("\"title\":", "\"push\": true, \"title\":");
    for command in ["exact check linux", "exact build linux --plan"] {
        if command.contains("build") && !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            continue;
        }
        let mut files = live_files(app.as_bytes(), json.as_bytes());
        files.push(("activities.contract", placement));
        let (out, dir) = run(command, &files);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        assert_eq!(out.result["activities"]["lifetime"], "session");
        if command.contains("build") {
            assert_eq!(out.result["host"]["runner"], "exact-linux-activity-queries");
        }
        assert!(!dir.0.join(".exact/linux-queries").exists());
        for (index, invalid) in [(0, source), (1, push.as_str())] {
            let mut variant = files.clone();
            variant[index].1 = invalid.as_bytes();
            assert_ne!(run(command, &variant).0.exit_code, 0);
        }
        files.push(("rust/answers.json", b"[]"));
        assert_ne!(run(command, &files).0.exit_code, 0);
    }
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn seeded_linux_embedded_release_needs_no_worker() {
    let source = br#"type Release = { version: string, buildNumber: string }
component App:
  resource release = exactDelivery() as shape Release
  view:
    text `${release.version} ${release.buildNumber}`
"#;
    let files: Files = &[
        ("app.contract", source),
        (
            "app.json",
            br#"{"app":{"name":"Version","id":"org.example.version","buildNumber":"007"}}"#,
        ),
    ];
    let plan = "exact build linux --release --plan";
    for (flags, version, number) in [
        ("", env!("CARGO_PKG_VERSION"), "007"),
        ("--version 2.3 --build-number 009", "2.3", "009"),
    ] {
        let (result, dir) = run(&format!("{plan} {flags}"), files);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let host = &result.result["host"];
        assert_eq!(host["runner"], "exact-linux-facts");
        assert_eq!(host["delivery"]["version"], version);
        assert_eq!(host["delivery"]["buildNumber"], number);
        assert!(!dir.0.join("target").exists());
    }
    let missing: Files = &[
        files[0],
        (
            "app.json",
            br#"{"app":{"name":"Version","id":"org.example.version"}}"#,
        ),
    ];
    assert_ne!(run(plan, missing).0.exit_code, 0);
    assert_eq!(
        run(&format!("{plan} --build-number 0"), missing)
            .0
            .exit_code,
        0
    );
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn seeded_linux_desktop_clock_selects_time_without_queries() {
    let app = br#"{"app":{"id":"org.example.clock","name":"Clock"}}"#;
    let clock = r#"type Clock = { timeZone: string }
component App:
  resource clock = exactTime() as shape Clock
  view:
    text clock.timeZone
"#;
    let countdown = r#"component App:
  view:
    time datetime=1700000300000 format="countdown"
"#;
    for source in [clock, countdown] {
        let files: Files = &[("app.contract", source.as_bytes()), ("app.json", app)];
        let (check, _) = run("exact check linux", files);
        assert_eq!(check.exit_code, 0, "{:?}", check.findings);
        let (plan, dir) = run("exact build linux --release --plan", files);
        assert_eq!(plan.exit_code, 0, "{:?}", plan.findings);
        let host = &plan.result["host"];
        assert_eq!(host["runner"], "exact-linux-timed-facts");
        assert!(host.get("delivery").is_none());
        assert!(!dir.0.join("target").exists());
    }
    let bad = clock.replace("timeZone: string", "timeZone: number");
    let files: Files = &[("app.contract", bad.as_bytes()), ("app.json", app)];
    for cmd in ["exact check linux", "exact build linux --plan"] {
        assert_ne!(run(cmd, files).0.exit_code, 0);
    }
}

pub(super) fn drawing_sample() -> (String, String, &'static [u8]) {
    let source=include_str!("../../../host/linux/trials/gtk/departure/app.contract")
        .replace("component App:", "component App:\n  resource train = twice(55) as shape number")
        .replace("train=101", "train=train")
        .replace("      text \"Mountain View\" font-size=24","      canvas surface=chart(train, delay) width=120 height=40\n      canvas surface=deck(train) width=120 height=80");
    let placement = include_bytes!("../../../host/linux/trials/gtk/departure/activities.contract");
    let app=include_str!("../../../host/linux/trials/gtk/departure/app.json").replace(
        "\"live_activities\":",
        r#""rust":{"module":{"package":"sample-logic"}},"host":{"linux":{"drawing":{"drawers":["chart"],"projector":"deck"}}},"live_activities":"#,
    );
    (source, app, placement)
}

#[test]
fn seeded_linux_drawing_uses_the_declared_roles_without_compiling_them() {
    let (source, app, placement) = drawing_sample();
    let boot =
        super::mobile::linux_bootstrap(&mut super::mobile::common::Fixture::new()).to_string();
    let logic=b"exact_logic_abi::export!(sample_data::Queries,sample_data::Queries); exact_logic_abi::export_draw!(sample_data::Queries);";
    let projector = (
        "projector/src/lib.rs",
        b"compile_error!(\"must not run the projector during check or plan\");".as_slice(),
    );
    for command in [
        "exact check linux",
        "exact build linux --plan",
        "exact build linux --release --plan",
    ] {
        if command.contains("build") && !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            continue;
        }
        let mut files = live_files(source.as_bytes(), app.as_bytes());
        files.push(("activities.contract", placement));
        files.push(projector);
        let original = files
            .iter()
            .position(|(p, _)| *p == "logic/src/lib.rs")
            .unwrap();
        let mut missing = files.clone();
        files[original].1 = logic;
        let (out, dir) = run(command, &files);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        assert!(!dir.0.join("target").exists());
        assert!(!dir.0.join(".exact").exists());
        if command.contains("build") {
            let host = &out.result["host"];
            assert_eq!(out.result["build_mode"], "local-cargo");
            assert_eq!(host["runner"], "exact-linux-drawing-activities");
            assert_eq!(
                host["drawing"]["drawers"],
                serde_json::json!([["chart", 2]])
            );
            assert_eq!(host["drawing"]["projector"], serde_json::json!(["deck", 1]));
            assert!(host["debian_depends"]
                .as_str()
                .unwrap()
                .contains("libvulkan1"));
            assert!(!host["debian_depends"].as_str().unwrap().contains("webkit"));
            assert_eq!(out.result["signed"], false);
        }
        let menu = source.replace("this session.\"", "this session.\" contextmenu=follow");
        let mut asks = files.clone();
        asks[0].1 = menu.as_bytes();
        let (refused, _) = run(command, &asks);
        assert_ne!(refused.exit_code, 0);
        let findings = format!("{:?}", refused.findings);
        assert!(findings.contains("has no context menus"), "{findings}");
        for (field, kind) in [
            ("orientationType", "string"),
            ("orientationAngle", "number"),
        ] {
            let turned = source
                .replace(
                    "component App:\n",
                    &format!("type Turn = {{ {field}: {kind} }}\ncomponent App:\n  resource at = exactViewport() as shape Turn\n"),
                )
                .replace(
                    "text \"Tracking ends when you close this session.\"",
                    &format!("text `${{at.{field}}}`"),
                );
            let mut reads = files.clone();
            reads[0].1 = turned.as_bytes();
            let (refused, _) = run(command, &reads);
            assert_ne!(refused.exit_code, 0);
            let findings = format!("{:?}", refused.findings);
            assert!(
                findings.contains("`orientationType` or `orientationAngle`"),
                "{findings}"
            );
        }
        let sky = source.replace(
            "canvas surface=deck(train) width=120 height=80",
            "canvas surface=deck(train) width=120 height=80\n      canvas surface=sky(delay, train) width=120 height=80:\n        scroll width=120 height=80:\n          text \"Weather\"",
        );
        let art = app.replace("\"projector\":", r#""artwork":"sky","projector":"#);
        let mut wrapped = files.clone();
        wrapped[0].1 = sky.as_bytes();
        wrapped[1].1 = art.as_bytes();
        let (result, dir) = run(command, &wrapped);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        assert!(!dir.0.join("target").exists());
        if command.contains("build") {
            assert_eq!(
                result.result["host"]["drawing"]["artwork"],
                serde_json::json!(["sky", 2])
            );
        }
        let invalid_child =
            sky.replace("scroll width=120 height=80:", "column width=120 height=80:");
        let mut invalid = wrapped.clone();
        invalid[0].1 = invalid_child.as_bytes();
        assert_ne!(run(command, &invalid).0.exit_code, 0);
        for invalid in [art.replace("\"sky\"", "\"deck\""), app.clone()] {
            let mut variant = wrapped.clone();
            variant[1].1 = invalid.as_bytes();
            assert_ne!(run(command, &variant).0.exit_code, 0);
        }

        assert_ne!(run(command, &missing).0.exit_code, 0);
        missing = files.clone();
        missing.pop();
        assert_ne!(run(command, &missing).0.exit_code, 0);
        for bad in [
            app.replace("\"deck\"", "\"chart\""),
            app.replace("\"chart\"", "\"other\""),
            app.replace("\"drawers\"", "\"drawer\""),
            app.replace("\"title\":", "\"push\":true,\"title\":"),
            app.replace(
                "\"drawing\":",
                r#""updates":{"mode":"live","slots":{}},"drawing":"#,
            ),
        ] {
            let mut variant = files.clone();
            variant[1].1 = bad.as_bytes();
            assert_ne!(run(command, &variant).0.exit_code, 0, "{bad}");
        }
        let mut script = files.clone();
        script.push(("projector/build.rs", b"fn main(){}"));
        assert_ne!(run(command, &script).0.exit_code, 0);
        if !command.contains("build") || command.contains("--release") {
            let signed = app.replace("org.example.departure", "test.app").replace(
                "\"drawing\":",
                r#""updates":{"mode":"nextLaunch"},"drawing":"#,
            );
            let mut signed_files = files.clone();
            signed_files[1].1 = signed.as_bytes();
            assert_ne!(run(command, &signed_files).0.exit_code, 0);
            signed_files.push(("delivery.json", boot.as_bytes()));
            let (out, dir) = run(command, &signed_files);
            assert_eq!(out.exit_code, 0, "{:?}", out.findings);
            assert!(!dir.0.join("target").exists());
            if command.contains("build") {
                let host = &out.result["host"];
                assert_eq!(host["runner"], "exact-linux-drawing-activities");
                assert_eq!(host["updates"]["mode"], "nextLaunch");
                assert!(host["updates"]["target"].is_null());
                assert!(host["updates"]["embedded_bundle_id"].is_null());
            }
            let live = signed.replace(r#""nextLaunch""#, r#""live","slots":{}"#);
            signed_files[1].1 = live.as_bytes();
            assert_ne!(run(command, &signed_files).0.exit_code, 0);
        }
        let page = app.replace(
            r#""projector":"deck""#,
            r#""projector":"deck","page":["deck/index.html"]"#,
        );
        let mut web = files.clone();
        web[1].1 = page.as_bytes();
        let source=source.replace("  view:","  action receive(payload):\n    delay = 1\n  view:").replace("      canvas surface=chart", "      iframe src=\"/deck/index.html\" sandbox=\"allow-scripts allow-same-origin\" message=receive\n      canvas surface=chart");
        web[0].1 = source.as_bytes();
        assert_ne!(run(command, &web).0.exit_code, 0);
        web.push(("deck/index.html", b"<html>Test</html>"));
        let (out, _) = run(command, &web);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        if command.contains("build") {
            assert!(out.result["host"]["debian_depends"]
                .as_str()
                .unwrap()
                .contains("libwebkitgtk-6.0"));
        }
        if !command.contains("build") || command.contains("--release") {
            web.push(("delivery.json", boot.as_bytes()));
            assert_ne!(run(command, &web).0.exit_code, 0);
            let signed = page.replace("org.example.departure", "test.app").replace(
                "\"drawing\":",
                r#""updates":{"mode":"nextLaunch"},"drawing":"#,
            );
            web[1].1 = signed.as_bytes();
            let (out, _) = run(command, &web);
            assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        }
    }
}

#[test]
fn fmt_reports_character_columns_in_both_places() {
    for label in ["éé", "🪴"] {
        let source = format!("component App:\n  view:\n    text \"{label}\" @\n");
        let (out, _) = run("exact fmt", &[("app.contract", source.as_bytes())]);
        let range = out.findings[0].range.as_ref().unwrap();
        assert_eq!(&source[range.start..range.end], "@");
        assert_eq!(range.column, 13 + label.chars().count());
        assert!(
            out.text.starts_with(&format!("3:{} ", range.column)),
            "{out:?}"
        );
    }
}

#[test]
fn windows_links_the_reader_and_names_unserved_grants() {
    let files = live_files(LIVE_QUERY, LIVE_APP);
    let (answer, _) = run("exact check windows", &files);
    assert_eq!(answer.exit_code, 0, "{:?}", answer.findings);
    let (build, _) = run("exact build windows --plan", &files);
    assert_eq!(
        build.result["build_mode"], "local-cargo",
        "{:?}",
        build.findings
    );
    let (pack, _) = run("exact check windows --host-pack pack", &files);
    assert!(
        pack.findings
            .iter()
            .any(|d| d.message.contains("articles") && d.message.contains("--host-pack")),
        "{:?}",
        pack.findings
    );
    for (grant, allowed) in [
        ("secret.keep reader.token", true),
        ("fs.read app:/data/", true),
        ("secret.keep reader.token\nfs.read app:/data", true),
        ("fs.read app:/outside", false),
    ] {
        let source = format!("impl DataSource for Queries {{\n    fn grants(&self) -> &str {{\n        {grant:?}\n    }}\n}}\n");
        let mut files = files.clone();
        files
            .iter_mut()
            .find(|(path, _)| *path == "data/src/lib.rs")
            .unwrap()
            .1 = source.as_bytes();
        if allowed {
            let (answer, _) = run("exact check windows", &files);
            assert_eq!(answer.exit_code, 0, "{:?}", answer.findings);
            continue;
        }
        let manifest = br#"{"start_url":"/missing","app":{"id":"org.example.live","name":"Live"},"rust":{"module":{"package":"sample-logic"}}}"#;
        files
            .iter_mut()
            .find(|(path, _)| *path == "app.json")
            .unwrap()
            .1 = manifest;
        let (answer, _) = run("exact check windows", &files);
        assert_ne!(answer.exit_code, 0);
        assert!(
            answer.findings.iter().any(|d| d.message.contains(grant)),
            "{:?}",
            answer.findings
        );
        assert!(
            answer
                .findings
                .iter()
                .any(|d| d.message.contains("start_url")),
            "{:?}",
            answer.findings
        );
        assert!(!answer
            .findings
            .iter()
            .any(|d| d.message.starts_with("Export `articles`")));
    }
}
