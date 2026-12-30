use super::{examples, run, Scratch};

#[path = "web_tests/agreement.rs"]
mod agreement;
#[path = "web_tests/function_requests.rs"]
mod function_requests;
#[path = "web_tests/gestures.rs"]
mod gestures;
#[path = "web_tests/pages.rs"]
mod pages;
#[path = "web_tests/reach.rs"]
mod reach;
#[path = "web_tests/replies.rs"]
mod replies;
#[path = "web_tests/routes.rs"]
mod routes;
#[path = "web_tests/streams.rs"]
mod streams;
#[path = "web_tests/waits.rs"]
mod waits;
#[path = "web_tests/web_only.rs"]
mod web_only;

const MANIFEST: &str =
    r#"{"app":{"id":"example.test","name":"Test"},"grants":["net.fetch https://api.example.com"]}"#;

#[test]
fn fullscreen_commands_and_changes_name_their_supported_hosts() {
    let app = br#"component App:
  state full = false
  action changed(active: bool):
    full = active
  action toggle:
    if full:
      exitFullscreen()
    else:
      requestFullscreen("player")
  view:
    column id="player" fullscreenchange=changed:
      button "Toggle" press=toggle
"#;
    let files: super::Files = &[
        ("app.contract", app),
        (
            "app.json",
            br#"{"app":{"id":"org.example.player","name":"Player"}}"#,
        ),
    ];
    for host in ["ios", "android", "linux", "macos", "web"] {
        let (out, _) = run(&format!("exact check {host}"), files);
        assert_eq!(
            out.exit_code == 0,
            host == "web",
            "{host}: {:?}",
            out.findings
        );
        for name in ["requestFullscreen", "exitFullscreen", "fullscreenchange"] {
            let window = matches!(host, "linux" | "macos") && name == "exitFullscreen";
            let supported = host == "web" || window;
            let refusal = out.findings.iter().find(|f| f.message.contains(name));
            assert_eq!(
                refusal.is_none(),
                supported,
                "{host}: {name} {:?}",
                out.findings
            );
            if let Some(f) = refusal {
                assert!(f.message.contains("Remove"), "{host}: {f:?}");
            }
        }
    }
}

#[test]
fn only_ios_says_which_element_voiceover_is_on() {
    let app = br#"component App:
  state held = false
  action visit(within: bool):
    held = within
  view:
    column:
      row role="group" aria-label="Pages" accessibilityfocuschange=visit:
        button "Previous" press=visit(false)
      text (held ? "Shown" : "Hidden")
"#;
    let files: super::Files = &[
        ("app.contract", app),
        (
            "app.json",
            br#"{"app":{"id":"org.example.reader","name":"Reader"}}"#,
        ),
    ];
    for host in ["ios", "android", "linux", "windows", "macos", "web"] {
        let (out, _) = run(&format!("exact check {host}"), files);
        assert_eq!(
            out.exit_code == 0,
            host == "ios",
            "{host}: {:?}",
            out.findings
        );
        let remedy = out.findings.iter().any(|f| {
            let hint = f.expected.as_deref().unwrap_or_default();
            let diagnostic = format!("{} {hint}", f.message).to_lowercase();
            diagnostic.contains("accessibilityfocuschange")
                && diagnostic.contains("keep the controls on screen")
        });
        assert_eq!(remedy, host != "ios", "{host}: {:?}", out.findings);
    }
}

#[test]
fn the_page_and_the_desktop_window_take_the_full_screen() {
    let app = br#"type Window = { fullscreen: bool }
component App:
  resource view = exactViewport() as shape Window
  action toggle:
    if view.fullscreen:
      exitFullscreen()
    else:
      requestFullscreen()
  view:
    button "Toggle" press=toggle
"#;
    let files: super::Files = &[
        ("app.contract", app),
        (
            "app.json",
            br#"{"app":{"id":"org.example.viewer","name":"Viewer"}}"#,
        ),
    ];
    for host in ["ios", "android", "linux", "windows", "macos", "web"] {
        let (out, _) = run(&format!("exact check {host}"), files);
        let supported = !matches!(host, "ios" | "android");
        assert_eq!(out.exit_code == 0, supported, "{host}: {:?}", out.findings);
        for name in ["requestFullscreen", "exitFullscreen"] {
            let mut messages = out.findings.iter().map(|f| &f.message);
            let refused = messages
                .any(|m| m.contains(name) && m.contains("Only the web, macOS, Linux and Windows"));
            assert_eq!(refused, !supported, "{host}: {name} {:?}", out.findings);
        }
    }
}

#[test]
fn web_tests_preflight_the_whole_case_before_launch() {
    let suite = br#"test "point" on web
  tap "go"
  tap "go" mediasession "play"
  clock settle
test "fault"
  clock +5 real
test "device" on ios
  back
test "above"
  pick "go" "../../../../../../../../../../etc/hosts"
test "elsewhere"
  tap "go" drop file "/etc/hosts"
test "late" on web
  resize 390x844
  prefer pointer coarse
test "burst"
  burst
    tap "go"
    emit "go" done with 1
test "mouse"
  tap "go" drag 0 9 mouse into keyboard
test "import"
  pick "go" error
test "draw"
  tap "pad" drag 0 10 release 20 30
"#;
    let (out, _) = run(
        "exact test web screen.test.contract",
        &[("app.contract", b"broken"), ("screen.test.contract", suite)],
    );
    assert_eq!(out.exit_code, 1, "{out:?}");
    let refused = [
        (3, "tap"),
        (6, "clock"),
        (7, "ios"),
        (10, "../etc/hosts"),
        (12, "/etc/hosts"),
        (15, "Move it to the launch lines"),
        (19, "without a host, from a file of its own"),
        (21, "needs a finger"),
        (23, "has no `error` action on the web"),
        (25, "without a host"),
    ];
    assert_eq!(out.findings.len(), refused.len());
    for (i, (line, reason)) in refused.into_iter().enumerate() {
        let row = &out.result["tests"][i];
        let finding = &out.findings[i];
        assert_eq!(finding.id, "verify.incomplete");
        let range = finding.range.as_ref().unwrap();
        assert_eq!(range.file, "screen.test.contract");
        assert_eq!(range.line, line);
        let why = row["unknown"].as_str().unwrap();
        assert!(
            why.contains(reason) && why.contains(&format!(":{line}:")),
            "{why}"
        );
        assert!(finding.message.contains(why));
        assert_eq!(row["inputs"], serde_json::json!([]));
        assert!(row["checkpoint"].is_null());
    }
}

#[test]
fn burst_needs_the_hostless_reply_schedule() {
    let suite = br#"test "edit"
  burst
    tap "go"
    type "go" "next"
"#;
    let files: super::Files = &[("app.contract", b"broken"), ("app.test.contract", suite)];
    for command in [
        "exact check ios app.test.contract",
        "exact check windows app.test.contract",
    ] {
        let (out, _) = run(command, files);
        let refusal = out
            .findings
            .iter()
            .find(|f| f.message.contains("`burst`"))
            .unwrap_or_else(|| panic!("{command}: {out:?}"));
        assert!(
            refusal.message.contains("run `exact test` without a host."),
            "{refusal:?}"
        );
        assert_eq!(refusal.range.as_ref().unwrap().line, 2);
    }
}

#[test]
fn a_separate_drag_release_requires_a_hostless_test() {
    let suite = br#"test "draw"
  tap "pad" drag 0 10 release 20 30
"#;
    for host in ["web", "ios"] {
        let (out, _) = run(
            &format!("exact check {host} app.test.contract"),
            &[("app.test.contract", suite)],
        );
        assert!(
            out.findings.iter().any(|f| f.message.contains("release")
                && f.message.contains("without a host")
                && f.range.as_ref().is_some_and(|r| r.line == 2)),
            "{out:?}"
        );
    }
}

#[test]
fn host_checks_report_a_burst_beside_an_unrelated_syntax_error() {
    let suite = br#"test "edit"
  burst
    tap "go"
test "invalid"
  notACommand "go"
"#;
    for host in ["web", "ios"] {
        let (out, _) = run(
            &format!("exact check {host} app.test.contract"),
            &[("app.test.contract", suite)],
        );
        let burst = (host != "web").then_some((2, "do not support `burst`"));
        let reasons: Vec<_> = burst.into_iter().chain([(5, "notACommand")]).collect();
        assert_eq!(out.result["errors"], reasons.len(), "{out:?}");
        for (line, reason) in reasons {
            assert!(
                out.findings.iter().any(|f| f.message.contains(reason)
                    && f.range.as_ref().is_some_and(|r| r.line == line)),
                "{out:?}"
            );
        }
    }
}

#[test]
fn only_an_explicit_web_host_selects_browser_tests() {
    let suite = b"test \"browser\" on web\n  back\n";
    for (line, root) in [("exact test", ""), ("exact test ./web", "web/")] {
        let (out, _) = run(
            line,
            &[
                (&format!("{root}app.contract"), b"broken"),
                (&format!("{root}app.test.contract"), suite),
            ],
        );
        assert_eq!(
            out.result["tests"][0]["unknown"],
            "requires a host from web"
        );
    }
    let (out, _) = run("exact test android", &[]);
    assert_eq!(out.findings[0].id, "cli.host-unsupported");
}

#[test]
fn ios_tests_refuse_other_hosts_and_unsupported_steps_before_building() {
    let suite = br#"test "browser" on web
  back
test "keys" on ios
  tap "add"
  tap "add" hover
test "diagonal"
  tap "list" drag 10 -20
test "draw"
  tap "pad" drag 0 10 release 20 30
"#;
    let files: super::Files = &[("app.contract", b"broken"), ("app.test.contract", suite)];
    let (out, _) = run("exact test ios --json", files);
    if !cfg!(target_os = "macos") {
        assert_eq!(out.findings[0].id, "cli.host-unsupported");
        assert!(out.findings[0].message.contains("macOS"));
        return;
    }
    assert_eq!(out.exit_code, 1, "{out:?}");
    for (i, line, why) in [
        (0, 1, "requires a host from web"),
        (1, 5, "hover"),
        (2, 7, "drag"),
        (3, 9, "without a host"),
    ] {
        let row = &out.result["tests"][i];
        assert!(row["unknown"].as_str().unwrap().contains(why));
        assert_eq!(out.findings[i].range.as_ref().unwrap().line, line);
        assert_eq!(row["inputs"], serde_json::json!([]));
        assert!(row["checkpoint"].is_null());
    }
    let (mixed, _) = run("exact test ios --target ios", files);
    assert_eq!(mixed.exit_code, 2);
    assert!(mixed.findings[0].message.contains("leave out `--target`"));
}

#[test]
fn ios_checks_allow_existing_contract_tests_outside_the_simulator_subset() {
    let inline = br#"component App:
  view:
    text "Title"
test "settle" on ios
  clock settle
"#;
    let shared = br#"test "shared"
  clock settle
test "browser" on web
  clock settle
"#;
    let files: super::Files = &[
        ("app.contract", inline),
        ("app.test.contract", shared),
        (
            "nav.test.contract",
            include_bytes!(
                "../../../contract/cli/tests/fixtures/duo-lab/safe-areas/nav-toolbar.test.contract"
            ),
        ),
    ];
    for name in ["app.contract", "app.test.contract", "nav.test.contract"] {
        let (out, _) = run(&format!("exact check ios {name}"), files);
        assert_eq!(out.exit_code, 0, "{name}: {:?}", out.findings);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn ios_tests_locate_one_compile_error_for_the_whole_app() {
    let suite = br#"test "one" on ios
  back
test "two" on ios
  back
"#;
    let files: super::Files = &[
        (
            "app.contract",
            b"component App:\n  view:\n    text missingValue\n",
        ),
        ("app.test.contract", suite),
    ];
    let (out, _) = run("exact test ios --json", files);
    let errors: Vec<_> = out
        .findings
        .iter()
        .filter(|f| f.message.contains("missingValue"))
        .collect();
    assert_eq!(errors.len(), 1, "{out:?}");
    let range = errors[0].range.as_ref().unwrap();
    assert_eq!((range.file.as_str(), range.line), ("app.contract", 3));
}

#[test]
#[ignore = "uses a real browser and its same-origin history"]
fn standalone_web_tests_use_the_selected_root_and_browser_inputs() {
    let tests = examples::authored_tests();
    let file = format!(
        r#"use Badge from "../shared/Badge.contract"
routes nav:
  tab home "/":
    detail "/detail"
  tab other "/other"
component Card:
  state query = "start"
  action change(value: string):
    query = value
  action go:
    nav = push(nav, "/detail")
  view:
    column:
      Badge()
      input value=query input=change aria-label="Search" testId="search"
      text query testId="echo"
      text top(nav).name testId="title"
      button "Go" press=go testId="go"
{}
test "no previous entry"
  at "/detail"
  expect text "badge" == "Hello"
  back
  expect text "title" == "home"
"#,
        tests.opening
    );
    let files = [
        ("app.contract", b"broken".as_slice()),
        ("components/Card.contract", file.as_bytes()),
        (
            "shared/Badge.contract",
            b"component Badge:\n  view:\n    text \"Hello\" testId=\"badge\"\n",
        ),
    ];
    // A parent route on the hostless stack need not be a browser history entry.
    let (hostless, _) = run("exact test components/Card.contract", &files);
    let direct = &hostless.result["tests"][2];
    assert_eq!(
        direct["inputs"],
        serde_json::json!(["open /detail", "back"])
    );
    assert_eq!(direct["failures"], serde_json::json!([]));
    assert!(direct.get("unknown").is_none(), "{direct}");
    let (out, _) = run("exact test web components/Card.contract", &files);
    let rows = &out.result["tests"];
    assert_eq!(out.exit_code, 1, "{out:?}");
    assert_eq!(out.findings.len(), 1, "{out:?}");
    assert_eq!(
        rows[0]["inputs"],
        serde_json::json!(["open /", "type search", "press go", "back"])
    );
    assert_eq!(rows[1]["inputs"], serde_json::json!(["open /other"]));
    assert_eq!(rows[2]["inputs"], serde_json::json!(["open /detail"]));
    assert!(rows[2]["failures"][0]
        .as_str()
        .unwrap()
        .contains("browser history"));
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_launch_settings_and_storage_are_per_case() {
    let app = br#"type Screen = { width: number, height: number, prefersColorScheme: string, prefersReducedMotion: bool }
type Clock = { epochAtZero: number, utcOffset: number, timeZone: string, locale: string }
component App:
  resource screen = exactViewport() as shape Screen
  resource wall = exactTime() as shape Clock
  state draft = "new" persist
  action change:
    draft = "edited"
  view:
    column:
      text `${screen.width}x${screen.height} ${screen.prefersColorScheme} ${screen.prefersReducedMotion ? "still" : "moving"}` testId="size"
      text `${wall.epochAtZero} ${wall.utcOffset} ${wall.timeZone}` testId="clock"
      text `${wall.locale} ${t("greeting")}` testId="locale"
      text draft testId="draft"
      button "Edit" testId="edit" press=change
"#;
    let suite = r#"test "phone":
  size 390x844
  prefer prefers-color-scheme dark
  prefer prefers-reduced-motion reduce
  epoch "2026-03-08T06:59:59Z"
  time-zone "America/New_York"
  stored draft "saved"
  before data
  expect text "size" == "390x844 dark still"
  expect text "clock" == "1772953199000 -300 America/New_York"
  expect text "draft" == "saved"
  tap "edit"
  expect text "draft" == "edited"
test "fresh":
  expect text "draft" == "new"
test "language":
  locale "fr-FR"
  expect text "locale" == "fr-FR Bonjour"
test "wrong viewport":
  size 420x500
  prefer prefers-color-scheme light
  prefer prefers-reduced-motion no-preference
  expect text "size" == "390x844 dark still"
test "wrong clock":
  epoch 1
  expect text "clock" == "0 0 UTC"
test "wrong language":
  locale "de-DE"
  expect text "locale" == "fr-FR Bonjour"
test "wrong draft":
  stored draft "second"
  expect text "draft" == "saved"
test "invalid draft":
  stored draft 1
  expect text "draft" == "new"
test "zone spelling":
  time-zone "Asia/Kolkata"
  expect text "clock" == "0 330 Asia/Kolkata"
test "invalid zone":
  time-zone "Invalid/City"
  expect text "clock" == "0 0 UTC"
"#;
    let files: super::Files = &[
        (
            "app.json",
            br#"{"app":{"id":"example.test","name":"Test"}}"#,
        ),
        ("app.contract", app),
        ("app.test.contract", suite.as_bytes()),
        ("strings/en.json", br#"{"greeting":"Hello"}"#),
        ("strings/fr.json", br#"{"greeting":"Bonjour"}"#),
    ];
    for command in ["exact test web", "exact test"] {
        let (out, _) = run(command, files);
        assert_eq!(out.result["tests"].as_array().unwrap().len(), 10);
        let mut lines = Vec::new();
        for f in &out.findings {
            assert_eq!(f.id, "verify.false", "{command}: {f:?}");
            lines.push(f.range.as_ref().unwrap().line);
        }
        assert_eq!(
            lines,
            [23, 26, 29, 32, 34, 40],
            "{command}: {:?}",
            out.findings
        );
    }
}

/// The lines that a suite marks `// wrong`, as findings.
fn wrong_lines(suite: &str) -> Vec<(&'static str, usize)> {
    // A committed suite names the line of a failure in the title of its test.
    let named = |line: &str| {
        let (line, _) = line.strip_prefix("test \"fails at ")?.split_once(':')?;
        line.parse().ok()
    };
    (1..)
        .zip(suite.lines())
        .filter_map(|(n, line)| line.contains("// wrong").then_some(n).or(named(line)))
        .map(|line| ("verify.false", line))
        .collect()
}

/// Both commands report the lines marked `// wrong`, and no others. Returns their messages,
/// and those of the warnings.
fn only_the_wrong_lines_fail(manifest: &str, app: &str, module: &str, suite: &str) -> Vec<String> {
    wrong_lines_fail(BOTH, manifest, app, module, suite)
}

const BOTH: &[&str] = &["exact test", "exact test web"];

fn wrong_lines_fail(
    commands: &[&str],
    manifest: &str,
    app: &str,
    module: &str,
    suite: &str,
) -> Vec<String> {
    let mut files = vec![
        ("app.json", manifest.as_bytes()),
        ("app.contract", app.as_bytes()),
        ("app.ts", module.as_bytes()),
        ("app.test.contract", suite.as_bytes()),
    ];
    if manifest.contains("local/item-code") {
        files.extend([
            (
                "modules/item-code/module.contract",
                &include_bytes!("../../../apps/shop/modules/item-code/module.contract")[..],
            ),
            (
                "modules/item-code/web/index.mjs",
                &include_bytes!("../../../apps/shop/modules/item-code/web/index.mjs")[..],
            ),
        ]);
    }
    let wrong = wrong_lines(suite);
    let mut messages = Vec::new();
    for command in commands {
        let (out, _) = run(command, &files);
        let lines: Vec<_> = (out.findings.iter())
            .filter(|f| f.severity == exact_diag::Severity::Error)
            .map(|f| (f.id.as_str(), f.range.as_ref().unwrap().line))
            .collect();
        assert_eq!(lines, wrong, "{command}: {:#?}", out.findings);
        messages.extend(out.findings.into_iter().map(|f| f.message));
    }
    messages
}

#[path = "clock.rs"]
mod clock;

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_frame_tasks_match_the_hostless_driver() {
    let app = r#"component App:
  state on = false
  state shown = false
  state frames = 0
  state beats = 0
  state order = ""
  state at = 0
  task roll when on:
    every(frame, step)
  task late when on:
    after(50, mark)
  task beat when on:
    every(25, tick)
  action step:
    if frames < 4:
      order = order + "f"
    frames = frames + 1
    at = performanceNow()
  action mark:
    order = order + "m"
  action tick:
    beats = beats + 1
  action flip:
    on = !on
  action show:
    shown = !shown
  view:
    column:
      button "Go" testId="go" press=flip
      button "Show" testId="show" press=show
      text `${frames}` testId="frames"
      if shown:
        Dial()
component Dial:
  state turns = 0
  task turn mount:
    every(frame, step)
  action step:
    turns = turns + 1
  view:
    text `${turns}` testId="turns"
"#;
    // Each check waits for real frames of the browser.
    let suite = r#"test "frames follow the clock":
  clock +10
  tap "go"
  expect state frames == 0
  expect text "frames" == "0"
  clock +16
  expect state frames == 0
  clock +1
  expect state frames == 1
  expect text "frames" == "1"
  clock +83
  expect state frames == 6
  expect state beats == 4
  expect state at == 110
  expect state order == "fffmf"
  tap "go"
  clock +1000
  expect state frames == 6
  tap "go"
  clock +1000
  expect state frames == 66
  expect state frames == 67 // wrong
test "another task keeps its own time after a frame":
  clock +10
  tap "go"
  clock +25
  expect state frames == 1
  expect state beats == 1
test "a child counts from its mount":
  clock +7
  tap "show"
  clock +16.6
  expect text "turns" == "0"
  clock +0.1
  expect text "turns" == "1"
  clock +983.3
  expect text "turns" == "60"
test "a frame is no deadline that settles":
  tap "go"
  clock settle
  expect state frames == 0
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_refused_and_nested_turns_match_the_hostless_driver() {
    let app = r#"type Item = { title: string }
source load() -> Item:
  url "https://api.example.com/item"
component App:
  state top = 1e308
  state broken = false
  state draft = ""
  resource item = load() as shape Item else empty(title="Loading")
  mutation marked as shape string
  mutation titled as shape string
  mutation noted as shape string
  derive score = (failed(item) || broken) ? top + top : 1
  task fault mount:
    after(300, damage)
  action damage:
    broken = true
  action edit(value: string):
    draft = value
  action keep:
    send marked = stamp("kept")
    send titled = label("kept")
    focus("next")
  action enter:
    send noted = stamp("entered")
  view:
    column:
      text `${score}` testId="score"
      input id="next" value=draft input=edit focus=enter aria-label="Next" testId="next"
      button "Keep" testId="keep" press=keep
      button "Dimmed" testId="dimmed" press=keep aria-disabled=true
"#;
    let suite = r#"test "one refused turn":
  answer fetch "https://api.example.com/item" with 200 {"title":"Tea"}
  clock +300 // wrong: the app cannot show the timer's change
test "the same refusal twice":
  fail fetch "https://api.example.com/item" as decode times 1
  expect tree has "score"
  clock +300 // wrong
test "a send that moves the focus":
  tap "keep"
  expect sent label times == 1
  expect sent stamp times == 2
  expect sent stamp.0 == "entered"
test "aria-disabled":
  expect enabled "dimmed"
  expect disabled "dimmed" // wrong
"#;
    let module = "export function stamp(note: string): string { return note }
export function label(note: string): string { return note }";
    only_the_wrong_lines_fail(MANIFEST, app, module, suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_remembered_layouts_match_the_hostless_driver() {
    let app = r#"routes nav:
  first "/":
    second "/next"
component App:
  action show:
    nav = push(nav, "/next")
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "first":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            column position="absolute" top=47 left=8 right=8 height=44 aria-hidden=true pointer-events="none" testId="guide"
            text "A long line that is cut" width=80 height=20 white-space="nowrap" overflow="hidden" text-overflow="ellipsis" testId="label"
            button "Show" press=show margin-top=100 testId="show"
        else:
          column navigationKey=`${e.id}` position="absolute" inset=0:
            row position="absolute" top=57 left=8 right=8 height=36 testId="toolbar"
"#;
    let suite = r#"test "navigation":
  remember layout "guide" as safe
  tap "show"
  expect layout "toolbar" right <= layout safe right
  expect layout "toolbar" top == layout safe top + 10
  expect layout "toolbar" top == layout safe top // wrong
test "resize and reload":
  size 390x844
  remember layout "guide" as narrow
  resize 600x844
  reload
  expect layout narrow width == 374
  expect layout "guide" right == layout narrow right + 210
  expect layout "guide" right == layout narrow right // wrong
test "a text whose baseline a browser does not report":
  remember layout "label" as words
  expect layout words width == 80
test "not mounted":
  remember layout "toolbar" as bar // wrong
test "covered":
  tap "show"
  remember layout "guide" as safe // wrong
test "a check of a covered box":
  tap "show"
  expect layout "guide" top == 47 // wrong
"#;
    // The list of a split has its own mark for a covered page.
    let split = app.replacen("inset=0:", "inset=0 navigationSplit=280:", 1);
    for app in [app, &split] {
        let messages = only_the_wrong_lines_fail(MANIFEST, app, "", suite);
        let covered = |m: &&String| m.contains(r#""guide" is covered by another route"#);
        assert_eq!(messages.iter().filter(covered).count(), 4, "{messages:#?}");
    }
    // A wide browser window shows the list beside its detail.
    let beside = br#"test "beside":
  size 1000x844
  tap "show"
  remember layout "guide" as safe
  expect layout safe right == 272
  expect layout "guide" right == layout safe right
  expect layout "toolbar" left >= layout safe right
"#;
    let (out, _) = run(
        "exact test web",
        &[
            ("app.json", MANIFEST.as_bytes()),
            ("app.contract", split.as_bytes()),
            ("app.test.contract", beside),
        ],
    );
    assert_eq!(out.exit_code, 0, "{:#?}", out.findings);
}

#[test]
#[ignore = "browser paint and a real app module"]
fn seeded_web_dark_paint_and_before_data() {
    let app = br##"component App:
  resource greeting = load() as shape string else empty()
  state reference = false
  action compare:
    reference = true
  view:
    column:
      box width=40 height=40 testId="tile" background-color=(reference ? "#000000" : "light-dark(#ffffff, #000000)")
      button "Compare" testId="compare" press=compare
      text (pending(greeting) ? "waiting" : greeting) testId="status"
"##;
    let suite = br#"test "dark":
  prefer prefers-color-scheme dark
  before data
  expect text "status" == "waiting"
  remember screenshot "tile" at 4 4 size 8 8 as dark
  tap "compare"
  expect screenshot "tile" at 4 4 size 8 8 matches dark
  expect layout "status" baseline >= layout "status" top + 5
  expect layout "status" baseline <= layout "status" bottom
  remember layout "status" as words
  expect layout words baseline == layout "status" baseline
test "light":
  prefer prefers-color-scheme light
  expect text "status" == "ready"
  remember screenshot "tile" at 4 4 size 8 8 as light
  tap "compare"
  expect screenshot "tile" at 4 4 size 8 8 matches light
"#;
    let (out, _) = run(
        "exact test web",
        &[
            (
                "app.json",
                br#"{"app":{"id":"example.test","name":"Test"}}"#,
            ),
            ("app.contract", app),
            (
                "app.ts",
                br#"export function load(): string { return "ready" }"#,
            ),
            ("app.test.contract", suite),
        ],
    );
    assert_eq!(out.findings.len(), 1, "{out:?}");
    assert_eq!(out.findings[0].range.as_ref().unwrap().line, 17);
    assert!(out.findings[0].message.contains("crop pixel"), "{out:?}");
}

#[test]
#[ignore = "launches a browser"]
fn a_test_opens_for_a_finger_or_a_mouse() {
    let app = r#"type Screen = { pointer: enum<"fine","coarse","none">, hover: string, anyPointer: string[], anyHover: string }
component App:
  resource screen = exactViewport() as shape Screen
  state taps = 0
  action press:
    taps = taps + 1
  view:
    column:
      text `${screen.pointer} ${screen.hover}` testId="screen"
      text `${screen.anyPointer.join(",")} ${screen.anyHover}` testId="any"
      button `Taps ${taps}` press=press height=(screen.pointer == "coarse" ? 48 : 20) testId="go"
"#;
    let suite = r#"test "finger":
  prefer pointer coarse
  expect text "screen" == "coarse none"
  expect text "any" == "coarse none"
  expect layout "go" height == 48
  tap "go"
  reload
  tap "go"
  expect text "go" == "Taps 1"
  expect text "screen" == "coarse none"
  expect text "screen" == "fine hover" // wrong
test "mouse":
  prefer pointer fine
  expect text "screen" == "fine hover"
  expect text "any" == "fine hover"
  expect layout "go" height == 20
  expect layout "go" height == 48 // wrong
test "no preference":
  expect text "screen" == "fine hover"
  expect text "screen" == "coarse none" // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

#[test]
#[ignore = "real browser and translated route guard"]
fn seeded_web_language_is_there_for_the_first_guard() {
    let suite = br#"test "french":
  locale "fr-FR"
  expect text "route" == "home"
  expect text "greeting" == "Bonjour"
  expect text "resolved" == "fr"
test "base":
  at "/other"
  expect text "greeting" == "Hello"
"#;
    // With and without a clock, the page keeps the language in a different place.
    let clock = "  resource wall = exactTime() as shape Clock\n";
    let field = "wall.resolvedLocale";
    for (clock, field) in [(clock, field), ("", "t(\"tag\")")] {
        let app = format!(
            r#"type Clock = {{ resolvedLocale: string }}
routes nav:
  home "/":
    when t("greeting") == "Bonjour" else redirect other
  other "/other"
component App:
{clock}  view:
    column:
      text top(nav).name testId="route"
      text t("greeting") testId="greeting"
      text {field} testId="resolved"
"#
        );
        let files: super::Files = &[
            (
                "app.json",
                br#"{"app":{"id":"example.test","name":"Test"}}"#,
            ),
            ("app.contract", app.as_bytes()),
            ("app.test.contract", suite),
            ("strings/en.json", br#"{"greeting":"Hello","tag":"en"}"#),
            ("strings/fr.json", br#"{"greeting":"Bonjour","tag":"fr"}"#),
        ];
        for command in ["exact test", "exact test web"] {
            let (out, _) = run(command, files);
            assert_eq!(out.exit_code, 0, "{command} {field}: {:?}", out.findings);
        }
    }
}

#[test]
fn web_tests_refuse_every_other_step_before_launch() {
    use contract_syntax::Step;
    use std::collections::BTreeSet;

    // ExpectPerf must follow Perf. A refusal names the enclosing block.
    let refused = r#"tap "id" drag 10 0 during "tree"
tap "@browser" dismissed
prefer visibility-state hidden
stored secret "auth.token" "fixture-canary"
expect stored secret "auth.token" none
fail secret "auth.token" as unavailable
emit "id" done with 1
release emit first
answer socket "wss://a.test/" with [at 0 "a"]
expect sent "wss://a.test/" times == 1
request POST "/a" {}
fresh
seed 1
authorize cancel
clock +5 real
clock held
clock until state x == 1 within 5
rotate portrait
fold 130
keyboard height 100
await keyboard overlap
screenshot "file.png"
expect drag "id" has "text/plain" == "A"
close
expect mediasession title == "Song"
expect mediasession has "play"
expect sound has "note"
expect wakelock held
tap midi "keys" 90 00 08
perf
    tap "id"
  expect perf built "id" <= 1
tap "id" mediasession "play"
tap "id" mediasession "play" expect refusal
"#;
    let mut suite = String::new();
    for (n, line) in refused.lines().enumerate() {
        if !line.starts_with(' ') {
            suite.push_str(&format!("test \"case {n}\"\n  "));
        }
        suite.push_str(line);
        suite.push('\n');
    }
    let tests = contract::tests(&suite).unwrap();
    let mut kinds = BTreeSet::from([
        "At",
        "Size",
        "Epoch",
        "TimeZone",
        "Locale",
        "Stored",
        "BeforeData",
        "AnswerEvents",
        "AnswerFetch",
        "FailFetch",
        "PassFetch",
        "AnswerCall",
        "FailCall",
        "DeferSend",
        "ReleaseSend",
        "DeferFetch",
        "ReleaseFetch",
        "DeferCall",
        "ReleaseCall",
        "ExpectFetch",
        "ExpectRequest",
        "ExpectNoRequests",
        "Back",
        "ExpectText",
        "ExpectTree",
        "ExpectState",
        "ExpectSent",
        "ExpectLayout",
        "RememberLayout",
        "ExpectName",
        "ExpectFocused",
        "ExpectDisabled",
        "ExpectRefusal",
        "ExpectNoFailures",
        "Reload",
        "Resize",
        "ScreenshotRegion",
        "Scroll",
        "Tap",
        "Type",
        "TypeRefusal",
        "Key",
        "Clipboard",
        "Pick",
        "Burst",
    ]);
    kinds.extend(tests.iter().flat_map(|t| t.steps.iter().map(Step::kind)));
    assert_eq!(kinds, Step::KINDS.iter().copied().collect());
    let (out, _) = run(
        "exact test web",
        &[
            ("app.contract", b"broken"),
            ("app.test.contract", suite.as_bytes()),
        ],
    );
    assert_eq!(out.findings.len(), tests.len());
    for (case, finding) in tests.iter().zip(out.findings) {
        assert_eq!(finding.id, "verify.incomplete");
        if let Some((word, _)) = case.steps[0].secret_step() {
            assert!(finding.message.contains(word));
            assert!(!finding.message.contains("fixture-canary"));
        }
        let hostless = [
            "emit \"id\" done with 1",
            "release emit first",
            "answer socket \"wss://a.test/\"",
            "expect sent \"wss://a.test/\"",
            "expect sound",
        ];
        if matches!(
            case.steps[0],
            Step::Emit { .. }
                | Step::ReleaseEmit { .. }
                | Step::AnswerSocket { .. }
                | Step::ExpectSocket { .. }
                | Step::ExpectSound { .. }
        ) {
            assert!(hostless.iter().any(|words| finding.message.contains(words)));
            assert!(finding.message.contains("`exact test` without a host"));
        }
        assert_eq!(
            finding.range.unwrap().line,
            case.steps[0].span().line as usize
        );
        assert!(
            finding.message.contains("web tests do not support"),
            "{}",
            finding.message
        );
    }
}

#[test]
fn the_grammar_reference_separates_the_steps_exact_test_cannot_run() {
    let examples = examples::authored_tests();
    let hostless = examples.hostless.len();
    let mut cases = examples.hostless;
    cases.extend(examples.unsupported);
    let suite = cases.concat();
    let app = br#"use Reading, handwriting-pad from "local/handwriting"
component App:
  state draft = "" persist
  resource meals = loadMeals() as shape string else empty()
  action ink(count: number):
    draft = `${count}`
  action recognize(result: Reading):
    draft = result.text
  view:
    column:
      text(meals)
      handwriting-pad(request=1, strokes=ink, recognized=recognize, testId="pad")
"#;
    let dir = Scratch::new(&[
        ("app.contract", app),
        (
            "app.json",
            include_bytes!("../../../session/tests/fixtures/handwriting/app.json"),
        ),
        (
            "modules/handwriting/module.contract",
            include_bytes!(
                "../../../session/tests/fixtures/handwriting/modules/handwriting/module.contract"
            ),
        ),
        (
            "app.ts",
            br#"export const grants = "secret.keep auth.token";"#,
        ),
        ("app.test.contract", suite.as_bytes()),
    ]);
    // A request example must never reach the developer's test server.
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_exact"))
        .args(["test", "--json"])
        .current_dir(&dir.0)
        .env_remove("EXACT_TEST_SERVER")
        .env_remove("EXACT_TEST_PERSONAS")
        .output()
        .unwrap();
    let out: serde_json::Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|e| panic!("{e}: {output:?}"));
    let tests = out["result"]["tests"]
        .as_array()
        .unwrap_or_else(|| panic!("{out}"));
    assert_eq!(tests.len(), cases.len());
    for (index, (source, test)) in cases.iter().zip(tests).enumerate() {
        // A supported step can still fail, for example when its target is absent.
        let refused = test["unknown"]
            .as_str()
            .is_some_and(|s| s.contains("requires a host"))
            || test["failures"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f.as_str().unwrap().contains("the hostless test cannot"));
        assert_eq!(refused, index >= hostless, "{source}{test}");
    }
}

#[test]
fn screenshots_are_local_to_a_case_and_need_a_presenter() {
    let save = r#"remember screenshot "stage" at 96 88 size 120 40 as typed"#;
    let check = r#"expect screenshot "stage" at 96 88 size 120 40 matches typed"#;
    let case = format!("test \"put\"\n  {save}\n  {check} within 2\n");
    let (out, _) = run(
        "exact test",
        &[
            ("app.contract", b"broken"),
            ("app.test.contract", case.as_bytes()),
        ],
    );
    let row = &out.result["tests"][0];
    assert_eq!(out.findings[0].id, "verify.incomplete", "{out:?}");
    assert!(row["unknown"].as_str().unwrap().contains("exact test web"));
    assert_eq!(row["inputs"], serde_json::json!([]));
    let steps: serde_json::Value =
        serde_json::from_str(&contract::tests_json(&contract::tests(&case).unwrap())).unwrap();
    assert_eq!(
        steps[0]["steps"],
        serde_json::json!([
            {"op":"remember-screenshot","target":"stage","rect":[96,88,120,40],"name":"typed","line":2},
            {"op":"expect-screenshot","target":"stage","rect":[96,88,120,40],"name":"typed","within":2,"line":3}
        ])
    );
    for bad in [
        format!("{case}test \"next\"\n  {check}\n"),
        case.replace(check, save).replace(" within 2", ""),
        case.replace("96 88", "-1 88"),
        case.replace("120 40", "120 0"),
        case.replace("within 2", "within 256"),
        case.replace("within 2", "within 1.5"),
        case.replacen("120 40", "40 120", 1),
    ] {
        assert!(contract::tests(&bad).is_err(), "{bad}");
    }
}

#[test]
fn check_names_the_host_for_an_inline_screenshot_test() {
    let source = r#"component App:
  view:
    box testId="stage" width=20 height=20
test "read":
  remember screenshot "stage" at 0 0 size 1 1 as original
  expect screenshot "stage" at 0 0 size 1 1 matches original
"#;
    let manifest = br#"{"name":"Stage","app":{"id":"test.stage","name":"Stage"}}"#;
    let check = |host, text: &str| {
        run(
            host,
            &[("app.contract", text.as_bytes()), ("app.json", manifest)],
        )
        .0
    };
    let out = check("exact check ios", source);
    assert_eq!(out.exit_code, 1, "{out:?}");
    assert!(out.findings[0].message.contains("exact test web"));
    assert_eq!(out.findings[0].range.as_ref().unwrap().line, 5);
    assert_eq!(check("exact check web", source).exit_code, 0);
    let app = Scratch::new(&[("app.contract", source.as_bytes()), ("app.json", manifest)]);
    let build =
        |host| contract::compile_path_ported_for_target(&app.0.join("app.contract"), host).err();
    let errors = build("ios").expect("native publication must agree with admission");
    assert_eq!(errors[0].id, "screenshot-target");
    // `exact test windows` compares them.
    assert_eq!(check("exact check windows", source).exit_code, 0);
    assert!(build("windows").is_none());
    let web = source.replace("\"read\":", "\"read\" on web:");
    assert_eq!(check("exact check ios", &web).exit_code, 0);
}

#[test]
fn widget_attributes_are_checked_by_host_and_named_in_refusals() {
    let check = |host: &str, app: &[u8]| {
        let manifest = br#"{"app":{"id":"org.example.widgets","name":"Widgets"}}"#;
        run(
            &format!("exact check {host}"),
            &[("app.contract", app), ("app.json", manifest)],
        )
        .0
    };
    let app = br#"component App:
  view:
    column:
      row role="tablist" aria-multiselectable=true aria-label="Views"
      table aria-rowcount=80 aria-colcount=5:
        tr aria-rowindex=2:
          td aria-colindex=2:
            text "Record"
      button "On" role="checkbox" aria-readonly=true
      button "Choice" role="radio" aria-setsize=-1 aria-posinset=2 aria-roledescription="dial"
"#;
    for host in ["web", "ios", "macos", "android", "linux"] {
        let out = check(host, app);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    for (role, silent) in [("option", true), ("treeitem", false)] {
        let source = format!(
            "component App:\n  view:\n    row role=\"{role}\" aria-label=\"Cherry\" aria-posinset=3 aria-setsize=200\n"
        );
        let out = check("macos", source.as_bytes());
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        let warned = |name: &str| out.findings.iter().any(|f| f.message.contains(name));
        assert_eq!(warned("aria-posinset"), silent, "{role}");
        assert!(warned("aria-setsize"), "{role}");
    }
    for (role, name, value) in [
        ("listbox", "multiselectable", "false"),
        ("checkbox", "readonly", "true"),
        ("radio", "posinset", "3"),
        ("radio", "setsize", "-1"),
        ("table", "rowcount", "0"),
        ("table", "colcount", "1"),
        ("row", "rowindex", "2"),
        ("row", "colindex", "1"),
        ("group", "roledescription", r#""carousel""#),
    ] {
        let attr = format!("aria-{name}");
        let source = format!("component App:\n  view:\n    box role=\"{role}\" aria-label=\"Probe\" {attr}={value}\n");
        let out = check("windows", source.as_bytes());
        assert_ne!(out.exit_code, 0, "windows accepted {attr}");
        let mut messages = out.findings.iter().map(|f| &f.message);
        assert!(
            messages.any(|m| m.contains(&attr) && m.contains("Remove")),
            "{:?}",
            out.findings
        );
    }
}

#[test]
fn stored_secrets_check_names_and_require_the_hostless_driver() {
    let source = br#"test "workspace":
  stored secret "app.session" "fixture-canary"
  open "/"
  expect stored secret "app.session" none
"#;
    let files: super::Files = &[
        ("app.test.contract", source),
        (
            "app.ts",
            br#"export const grants = "secret.keep app.session";"#,
        ),
    ];
    let (checked, _) = run("exact check app.test.contract", files);
    assert_eq!(checked.result["ok"], true, "{checked:?}");
    let (unknown, _) = run("exact check app.test.contract", &files[..1]);
    let undeclared = unknown.findings.iter();
    let undeclared = undeclared.filter(|f| f.message.contains("secret.keep app.session"));
    assert_eq!(undeclared.count(), 2, "{unknown:?}");
    for host in ["ios", "android", "web"] {
        let (out, _) = run(&format!("exact check {host} app.test.contract"), files);
        for word in ["stored secret", "expect stored secret"] {
            assert!(
                out.findings
                    .iter()
                    .any(|f| f.message.contains(&format!("`{word}`"))
                        && f.message.contains("exact test")),
                "{out:?}"
            );
        }
        assert!(!format!("{out:?}").contains("fixture-canary"));
    }
}

#[test]
fn check_accepts_a_test_file_beside_its_app() {
    let check = |suite: &[u8]| {
        run(
            "exact check app.test.contract",
            &[
                (
                    "app.contract",
                    b"component App\n  view\n    text \"Ready\" testId=\"status\"\n",
                ),
                ("app.test.contract", suite),
            ],
        )
        .0
    };
    let out = check(b"test \"ready\"\n  expect text \"status\" == \"Ready\"\n");
    assert_eq!(out.exit_code, 0, "{out:?}");
    assert_eq!(out.result["ok"], true);
    let property = check(b"always \"whole\":\n  expect state count whole\n");
    assert_eq!(property.exit_code, 0, "{property:?}");
    for empty in [&b""[..], b"// No tests yet.\n"] {
        let out = check(empty);
        assert_eq!(out.exit_code, 1, "{out:?}");
        assert!(out.findings[0].message.contains("a test or a property"));
    }
    let broken = check(b"test \"ready\"\n  tapp \"status\"\n");
    assert_eq!(broken.exit_code, 1);
    assert_eq!(broken.findings.len(), 1);
    assert!(broken.findings[0].message.contains("syntax-expected-step"));
}

#[test]
fn host_checks_refuse_a_failed_call() {
    let suite = br#"test "payment"
  fail call "pay" as error "card_declined" times 1
  fail call "refund" as unavailable times 1
"#;
    let files: super::Files = &[("app.contract", b"broken"), ("app.test.contract", suite)];
    for host in ["ios", "android", "macos", "linux", "windows"] {
        let (out, _) = run(&format!("exact check {host} app.test.contract"), files);
        assert_eq!(out.findings.len(), 2, "{out:?}");
        for (line, refusal) in (2..).zip(&out.findings) {
            assert_eq!(refusal.range.as_ref().unwrap().line, line);
            for expected in [host, "fail call", "exact test"] {
                assert!(refusal.message.contains(expected), "{out:?}");
            }
        }
    }
}
