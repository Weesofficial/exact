//! An `if` on `exactPage().platform` in a build for one host (LLP 1258.003 D4).

use super::android::run_app;
use super::{finding, finding_sites, run, Files};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};

#[path = "listed_assets.rs"]
mod listed_assets;
#[path = "platform_files.rs"]
mod platform_files;

const HOSTS: [&str; 4] = ["android", "ios", "macos", "web"];

/// The page's declaration and an app with `body` in its column.
fn app(declarations: &str, body: &str) -> String {
    let body: String = body.lines().map(|line| format!("      {line}\n")).collect();
    format!(
        "type Page = {{ platform: string }}

component App:
  resource page = exactPage() as shape Page
{declarations}  view:
    column:
{body}"
    )
}

/// A look that only the web draws, beside a control that Android cannot draw.
const GUARDED: &str = r##"if page.platform == "web":
  button "Web" appearance="none" class=Hot press=load
if page.platform == "ios":
  input type="color" value="#336699" aria-label="Tint"
text `${loads}`"##;

const GUARDED_NAMES: &str = "  state loads = 0
  state busy = false
  action load:
    loads = loads + 1
";

const HOT: &str = "
style Hot:
  color=\"#008800\"
  :hover:
    color=\"#00aa00\"
  :focus-visible:
    color=\"#00cc00\"
";

#[test]
fn a_host_admits_its_own_arms_and_no_others() {
    let guarded = app(GUARDED_NAMES, GUARDED) + HOT;
    let color = "host.android.unpresented-control.color";
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
        "exact check ios",
        "exact check macos",
        "exact check web",
    ] {
        let out = run_app(command, &guarded);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
    // The same control where Android shows it is refused where it is written.
    let reachable = guarded.replace("== \"ios\"", "!= \"ios\"");
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, &reachable);
        assert_eq!(out.exit_code, 1, "{command}");
        assert_eq!(finding_sites(&out, color)[0], ("app.contract", 14));
    }
    // A condition that can change keeps both arms, and so does the check without a host.
    let changing = guarded.replace("== \"ios\"", "== \"ios\" || busy");
    let out = run_app("exact check android", &changing);
    assert!(finding(&out, color).is_some(), "{:?}", out.findings);
}

#[test]
fn a_refusal_and_why_name_the_input_that_keeps_an_arm() {
    let source = app(
        "  state busy = false\n",
        r##"if page.platform == "ios":
  input type="color" value="#336699" aria-label="Known"
if page.platform == "ios" || busy:
  input type="color" value="#336699" aria-label="Open"
Tint(native=page.platform == "ios")"##,
    ) + r##"
component Tint:
  props:
    native: bool
  view:
    if native:
      input type="color" value="#336699" aria-label="Passed"
"##;
    let reasons = [(10, "`busy` is known"), (18, "`native` is a prop")];
    let out = run_app("exact check android", &source);
    let refused = finding(&out, "host.android.unpresented-control.color").unwrap();
    let refused_at = refused.range.as_ref().map(|r| r.line);
    assert_eq!(refused_at, Some(11), "the arm for iOS alone is left out");
    let notes = refused
        .related
        .iter()
        .filter(|r| r.note.contains("because"));
    let notes: Vec<_> = notes.map(|r| (r.range.line, r.note.as_str())).collect();
    assert_eq!(notes.len(), 2, "{refused:?}");
    for ((line, note), (at, reason)) in notes.iter().zip(reasons) {
        assert!(*line == at && note.contains(reason), "{notes:?}");
    }

    let out = run_app("exact why android/platform", &source);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let undecided = out.result["why"]["platform"]["undecided"]
        .as_array()
        .unwrap();
    assert_eq!(undecided.len(), 2, "{undecided:?}");
    for (condition, (line, reason)) in undecided.iter().zip(reasons) {
        assert_eq!(condition["input"]["line"], line, "{condition}");
        assert!(condition["reason"].as_str().unwrap().starts_with(reason));
    }
    // iOS shows the second arm whatever `busy` is.
    let out = run_app("exact why ios/platform", &source);
    let undecided = &out.result["why"]["platform"]["undecided"];
    assert_eq!(undecided.as_array().unwrap().len(), 1, "{undecided}");

    // `exact check` has no tvOS.
    for (host, check) in [("ios", "exact check ios"), ("tvos", "exact check")] {
        let out = run_app(&format!("exact why {host}/platform"), "component");
        let action = &serde_json::to_value(&out.findings[0].fixes[0]).unwrap()["action"];
        let words: Vec<_> = check.split(' ').collect();
        assert_eq!(action["argv"], serde_json::json!(words), "{host}");
    }
}

#[test]
fn a_fault_in_the_arm_of_another_host_is_refused_as_without_a_host() {
    let scroll = "scroll:\n    text \"Body\"";
    for (fault, id) in [
        ("text (", "syntax-"),
        ("text missing", "type-unknown-name"),
        ("text \"x\" class=Missing", "lower-unknown-class"),
        ("text \"x\" flex=page.platform", "lower-attr-type"),
        ("column \"bad\"", "lower-positional"),
        ("text \"one\" \"two\"", "lower-positional"),
        (scroll, "lower-scroll-unbounded"),
    ] {
        for arm in ["ios", "web"] {
            let source = app(
                "",
                &format!("if page.platform == \"{arm}\":\n  {fault}\nelse:\n  text \"Other\""),
            );
            let refused = |command: &str| {
                let out = run_app(command, &source);
                assert_eq!(out.exit_code, 1, "{command}: {source}");
                let found = out.findings.iter().map(|f| {
                    let at = f.range.as_ref().map(|r| (r.start, r.end));
                    (f.message.clone(), at)
                });
                found.collect::<Vec<_>>()
            };
            let whole = refused("exact check");
            assert!(whole[0].0.contains(&format!("[{id}")), "{whole:?}");
            for host in HOSTS {
                assert_eq!(refused(&format!("exact check {host}")), whole, "{source}");
            }
        }
    }
    let svg = "svg width=20 height=20:\n    line x1=1 y1=1 x2=10 y2=10 stroke=\"black\"";
    for arm in ["ios", "web"] {
        let source = app("", &format!("if page.platform == \"{arm}\":\n  {svg}"));
        for host in HOSTS {
            let out = run_app(&format!("exact check {host}"), &source);
            assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        }
    }
}

#[test]
fn an_attribute_takes_the_value_for_its_host() {
    let moving = app(
        "  state shown = false\n  derive tip = page.platform == \"ios\" ? some(\"Tip\") : none\n  action toggle:\n    shown = !shown\n",
        r#"button "Show" press=toggle
column opacity=(shown ? 1 : 0.5) transition=(page.platform == "ios" ? "opacity 400ms ease-out" : "none"):
  text (match tip { case some(tip) => tip, case none => "Row" })"#,
    );
    let motion = "style-binding.computed";
    for host in HOSTS {
        let out = run_app(&format!("exact check {host}"), &moving);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    // A transition that Android would have to compute is refused, and so is a value no host reads.
    let computed = moving
        .replace(
            "state shown = false\n",
            "state shown = false\n  state time = 400\n",
        )
        .replace(": \"none\"):", ": `opacity ${time}ms`):");
    let out = run_app("exact check android", &computed);
    assert!(finding(&out, motion).is_some(), "{:?}", out.findings);
    let faulty = moving.replace("400ms", "400mm");
    let places = HOSTS.map(|host| {
        let out = run_app(&format!("exact check {host}"), &faulty);
        assert_eq!(out.exit_code, 1, "{host}");
        let range = out.findings[0].range.as_ref().unwrap();
        (out.findings[0].message.clone(), range.start)
    });
    assert!(places.iter().all(|place| *place == places[0]), "{places:?}");
}

#[test]
fn a_value_that_needs_the_other_one_for_its_type_leaves_the_rest_decided() {
    let source = app(
        "  state shown = true
  state busy = false
  derive tip = shown ? (page.platform == \"ios\" ? some(\"Tip\") : none) : none
  action load:
    busy = false
",
        "if page.platform == \"ios\":
  scroll height=120 refresh=load refreshing=busy:
    text \"Pull\"
column gap=(page.platform == \"ios\" ? 8 : none) class=(page.platform == \"web\" ? Glass : none):
  text (tip ?? \"Row\")
column style=[Big, (page.platform == \"web\" ? Glass : none)]:
  text \"Bar\"",
    )
        + "\nstyle Big:\n  font-size=20\n\nstyle Glass:\n  backdrop-filter=\"blur(8px)\"\n";
    for host in HOSTS {
        let out = run_app(&format!("exact check {host}"), &source);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    // Android cannot draw the style where it can appear there.
    for (decided, open) in [
        ("class=(page.platform == \"web\"", "class=(shown"),
        ("[Big, (page.platform == \"web\"", "[Big, (shown"),
    ] {
        let out = run_app("exact check android", &source.replace(decided, open));
        assert_eq!(out.exit_code, 1, "{open}");
    }
}

#[test]
fn a_check_gives_the_warnings_that_only_its_host_has() {
    // UIKit draws a plain text field as nothing until it has focus or text. Every host warns about
    // the column and the steps of `cells`, once, however the path of the app is written.
    let entry = app(
        "  state name = \"\"
  state n = 2
  derive cells = range(n).map(i => range(n).map(j => i + j).length)
",
        "column width=\"100%\" padding=8:\n  Entry()\n  text `${cells.length}`\nif page.platform != \"ios\":\n  input bind=name aria-label=\"Phone\"",
    );
    let entry = format!("use Entry from \"./parts/Entry.contract\"\n{entry}");
    let field = "component Entry:
  state code = \"\"
  view:
    input bind=code aria-label=\"Code\"
";
    let manifest = br#"{"app":{"id":"org.exact.test","name":"Test"}}"#;
    let files: super::Files = &[
        ("app.contract", entry.as_bytes()),
        ("parts/Entry.contract", field.as_bytes()),
        ("app.json", manifest),
    ];
    for host in HOSTS {
        let (out, _) = run(&format!("exact check {host} parts/../app.contract"), files);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        let lines = out.findings.iter().map(|f| f.range.as_ref().unwrap().line);
        let expected: &[_] = if host == "ios" { &[11, 8, 4] } else { &[11, 8] };
        assert!(
            lines.eq(expected.iter().copied()),
            "{host}: {:?}",
            out.findings
        );
    }
}

#[test]
fn toolbar_and_grid_keys_follow_the_host() {
    let id = "[lower-role-keys]";
    let names = "  state heard = \"\"\n  action hear(key: string):\n    heard = key\n";
    let toolbar = "row role=ROLE:\n  button \"Bold\"\n  button \"Italic\"\ntext heard";
    let grid =
        "column role=ROLE:\n  row role=\"row\":\n    button \"1\" role=\"gridcell\"\ntext heard";
    let interactive = grid
        .replace("ROLE", r#""grid""#)
        .replace("row role", "row press=hear(\"row\") role");
    let out = run_app("exact check ios", &app(names, &interactive));
    assert!(
        finding(&out, "host.ios.unpresented-role.row").is_some(),
        "{:?}",
        out.findings
    );
    for (role, body) in [("toolbar", toolbar), ("grid", grid)] {
        let source = |value: &str| app(names, &body.replace("ROLE", value));
        let written = format!("\"{role}\"");
        for host in HOSTS {
            let out = run_app(&format!("exact check {host}"), &source(&written));
            let warned = finding(&out, id);
            match (host, role) {
                ("web" | "macos" | "linux" | "android", _) | ("ios", "grid") => {
                    assert_eq!(out.exit_code, 0, "{host} {role}: {:?}", out.findings);
                    assert!(warned.is_none(), "{host} {role}: {warned:?}");
                }
                // UIKit presents a toolbar only in a native bar.
                ("ios", "toolbar") => assert_eq!(out.exit_code, 1, "{role}: {:?}", out.findings),
                _ => {
                    // An app that built with a warning before still builds.
                    assert_eq!(out.exit_code, 0, "{host} {role}: {:?}", out.findings);
                    let message = &warned.expect(host).message;
                    let hosts = if role == "grid" {
                        "the web, macOS, Linux, Android and iOS"
                    } else {
                        "the web, macOS, Linux and Android"
                    };
                    let named = format!("Only {hosts} give `role={written}` one Tab stop");
                    assert!(message.contains(&named), "{message}");
                }
            }
            // The two remedies of the warning.
            let platform = format!("(page.platform == \"{host}\" ? \"group\" : {written})");
            let out = run_app(&format!("exact check {host}"), &source(&platform));
            assert!(
                finding(&out, id).is_none(),
                "{host} {role}: {:?}",
                out.findings
            );
            let keyed = source(&format!("{written} keydown=hear"));
            let out = run_app(&format!("exact check {host}"), &keyed);
            assert!(
                finding(&out, id).is_none(),
                "{host} {role}: {:?}",
                out.findings
            );
            // The keys of a text field in the group are its own.
            let typed = body.replace("text heard", "").replace("ROLE", &written);
            let typed = typed.trim_end().to_owned() + "\n  input aria-label=\"Find\" keydown=hear";
            let out = run_app(&format!("exact check {host}"), &app(names, &typed));
            assert_eq!(
                finding(&out, id).is_some(),
                !matches!(host, "web" | "macos" | "linux" | "android" | "ios"),
                "{host} {role}: {:?}",
                out.findings
            );
            // Only a toolbar can be a native bar.
            let placed = source(&format!("{written} toolbarPlacement=\"bottom\""));
            let out = run_app(&format!("exact check {host}"), &placed);
            assert_eq!(
                finding(&out, id).is_some(),
                role == "grid" && !matches!(host, "web" | "macos" | "linux" | "android" | "ios"),
                "{host} {role}: {:?}",
                out.findings
            );
            // An arm of another host is not this one's.
            let arm = format!(
                "if page.platform == \"web\":\n  {}",
                body.replace("ROLE", &written).replace('\n', "\n  ")
            );
            let out = run_app(&format!("exact check {host}"), &app(names, &arm));
            assert!(
                finding(&out, id).is_none(),
                "{host} {role}: {:?}",
                out.findings
            );
        }
    }
}

#[test]
fn a_check_says_where_a_shared_element_does_not_move() {
    let source = "component App:
  state open = false
  action flip:
    open = !open
  view:
    main:
      button \"Flip\" press=flip
      if open:
        box sharedElement=\"card\" height=200
      else:
        box sharedElement=\"card\" height=100
";
    for host in ["android", "ios", "macos"] {
        let out = run_app(&format!("exact check {host}"), source);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        let found: Vec<_> = out
            .findings
            .iter()
            .map(|f| (&*f.id, f.range.as_ref().unwrap().line, f.related.len()))
            .collect();
        let expected: &[_] = if host == "android" {
            &[]
        } else {
            &[("check.warning", 9, 1)]
        };
        assert_eq!(found, expected, "{host}: {:?}", out.findings);
        if host != "android" {
            for (element, instead) in [
                (
                    "text \"Find\"",
                    "give both texts the same name and an `-exact-layout-transition`",
                ),
                (
                    "image \"https://example.com/p.png\" aria-label=\"Photo\" width=100",
                    "give both images the same name and an `-exact-layout-transition`",
                ),
            ] {
                let moving = source.replace(
                    "box shared",
                    &format!(r#"{element} -exact-layout-transition="300ms ease" shared"#),
                );
                let checked = run_app(&format!("exact check {host}"), &moving);
                assert_eq!(checked.exit_code, 0);
                assert!(checked.findings.is_empty(), "{:?}", checked.findings);
                for timing in ["none", "0s"] {
                    let still = moving.replace("300ms ease", timing);
                    let out = run_app(&format!("exact check {host}"), &still);
                    assert_eq!(out.exit_code, 0);
                    assert_eq!(out.findings.len(), 1, "{host} {timing}: {:?}", out.findings);
                    assert_eq!(out.findings[0].id, "check.warning");
                }
                let source = source.replace("box shared", &format!("{element} shared"));
                let told = run_app(&format!("exact check {host}"), &source).findings;
                assert!(format!("{told:?}").contains(instead), "{told:?}");
                assert!(
                    !format!("{:?}", out.findings).contains(instead),
                    "{:?}",
                    out.findings
                );
            }
        }
    }
    let web = run_app("exact check web", source);
    assert_eq!(web.exit_code, 1, "{:?}", web.findings);
    let why = "The web moves a `sharedElement` only while pages slide";
    assert!(
        web.findings.iter().any(|f| f.message.contains(why)),
        "{:?}",
        web.findings
    );
    let screens = "routes nav
  home \"/\"
  card \"/card\"
component App:
  action show:
    nav = push(nav, path(\"card\"))
  action close:
    nav = back(nav)
  view:
    main navigationBack=\"back\" width=\"100%\" height=\"100%\":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` position=\"absolute\" inset=0:
          if e.name == \"home\":
            button \"Open\" press=show sharedElement=\"card\" height=100
          else:
            button \"Close\" press=close sharedElement=\"card\" height=200
";
    for (host, warned) in [("ios", 0), ("macos", 2)] {
        let out = run_app(&format!("exact check {host}"), screens);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        let about = |f: &&_| format!("{f:?}").contains("sharedElement");
        let places: usize = (out.findings.iter().filter(about))
            .map(|f| 1 + f.related.len())
            .sum();
        assert_eq!(places, warned, "{host}: {:?}", out.findings);
    }
}

#[test]
fn a_shared_component_takes_the_platform_that_the_root_provides() {
    let rows = "
component Rows(press: action):
  inject:
    picks: bool
  view:
    if picks:
      input type=\"color\" value=\"#336699\" aria-label=\"Tint\"
    button \"Load\" press=press
";
    let provided = |value: &str| {
        let body = "Rows(press=load)\ntext `${loads}`";
        let names = format!("{GUARDED_NAMES}  provide:\n    picks = {value}\n");
        app(&names, body) + rows
    };
    for host in HOSTS {
        let source = provided("page.platform == \"ios\"");
        let out = run_app(&format!("exact check {host}"), &source);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    let out = run_app("exact check android", &provided("loads > 0"));
    assert!(finding(&out, "host.android.unpresented-control.color").is_some());
}

#[test]
fn an_arm_that_is_left_out_still_settles_types() {
    let source = app(
        "  state query = none
  state notes = []
  state recent: string[3] = []
  state busy = false
  action search(value):
    query = some(value)
  action add(note):
    notes = [note]
  action keep(rows):
    recent = rows
  action load:
    busy = false
",
        "if page.platform == \"web\":
  input aria-label=\"Search\" change=search
  button \"Add\" press=add(\"a\")
  button \"Keep\" press=keep(recent)
if page.platform == \"ios\":
  scroll height=120 refresh=load refreshing=busy:
    text \"Pull\"",
    );
    // A routed root has the router before its own states.
    let routed = format!("routes nav:\n  home \"/\"\n\n{source}");
    for source in [source, routed] {
        for host in HOSTS {
            let out = run_app(&format!("exact check {host}"), &source);
            assert_eq!(out.exit_code, 0, "{host}: {:?}\n{source}", out.findings);
        }
    }
}

#[test]
fn a_local_id_can_belong_to_an_arm_that_is_left_out() {
    let field = app(
        &format!("  derive fieldID = localId(\"field\")\n{GUARDED_NAMES}"),
        &format!("{GUARDED}\nif page.platform == \"web\":\n  input id=fieldID aria-label=\"Name\""),
    ) + HOT;
    for host in HOSTS {
        let out = run_app(&format!("exact check {host}"), &field);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn a_name_for_an_element_of_an_arm_that_is_left_out_keeps_both_arms() {
    let source = "routes nav:
  home \"/\"

type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      for screen in stack(nav) key=screen.id:
        column navigationKey=screen.id.toString() navigationScroll=\"body\" height=\"100%\":
          header:
            h1 \"Home\"
          if page.platform == \"ios\":
            scroll id=\"body\" flex=1 min-height=0:
              text \"Rows\"
          else:
            text \"Rows\"
";
    for host in HOSTS {
        let out = run_app(&format!("exact check {host}"), source);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

/// Android cannot leave out the iOS arm, whose scroller the route names. Its other refusal would be
/// of a line that it never runs.
#[test]
fn a_host_that_needs_an_arm_of_another_names_the_reason_first() {
    let source = "routes nav:
  home \"/\"

type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  action follow(url: string):
    nav = go(nav, url)
  action all:
    if page.platform != \"android\":
      setRangeText(\"field\", \"Hello\")
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      for screen in stack(nav) key=screen.id:
        column navigationKey=screen.id.toString() navigationScroll=\"body\" height=\"100%\":
          input id=\"field\" aria-label=\"Name\" placeholder=\"Name\"
          button \"All\" press=all
          if page.platform == \"ios\":
            scroll id=\"body\" flex=1 min-height=0:
              text \"Rows\"
          else:
            text \"Rows\"
";
    let out = run_app("exact check android", source);
    let [finding] = &out.findings[..] else {
        panic!("{:?}", out.findings);
    };
    assert!(finding.message.contains("body"), "{finding:?}");
    assert_eq!(finding.range.as_ref().unwrap().line, 16, "{finding:?}");
}

#[test]
fn the_declared_platforms_include_the_target_even_if_no_read_is_left() {
    let source = app("", "if page.platform == \"web\":\n  text \"Web\"")
        .replace("platform: string", "platform: enum<\"web\", \"ios\">");
    for (host, code) in [("web", 0), ("ios", 0), ("android", 1)] {
        let out = run_app(&format!("exact check {host}"), &source);
        assert_eq!(out.exit_code, code, "{host}: {:?}", out.findings);
    }
}

#[test]
fn a_native_host_tells_how_to_repair_a_timer_with_a_tolerance() {
    let source = "component App:
  state n = 0
  action tick:
    n = n + 1
  task clock mount:
    every(1000ms, tick, tolerance=400)
  view:
    text `${n}`
";
    for host in ["ios", "macos", "android"] {
        let out = run_app(&format!("exact check {host}"), source);
        let [finding] = &out.findings[..] else {
            panic!("{host}: {:?}", out.findings);
        };
        assert!(
            finding.message.contains("Remove `tolerance=`"),
            "{finding:?}"
        );
        let source = source.replace(", tolerance=400", "");
        let out = run_app(&format!("exact check {host}"), &source);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

/// The files of the site that `source` publishes, or what the publisher prints as it refuses.
fn publish(source: &str) -> Result<BTreeMap<OsString, Vec<u8>>, String> {
    let dir = tempfile::tempdir().unwrap();
    let site = dir.path().join("site");
    let manifest = r#"{"app":{"id":"org.exact.test","name":"Test"}}"#;
    std::fs::write(dir.path().join("app.json"), manifest).unwrap();
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let built = std::process::Command::new(env!("CARGO_BIN_EXE_exact"))
        .args(["--static-web", "build"])
        .arg(dir.path())
        .arg("--out")
        .arg(&site)
        .output()
        .unwrap();
    if !built.status.success() {
        let printed = [built.stdout, built.stderr].concat();
        return Err(String::from_utf8(printed).unwrap());
    }
    let files = std::fs::read_dir(&site).unwrap().map(|entry| {
        let path = entry.unwrap().path();
        let bytes = std::fs::read(&path).unwrap();
        (path.file_name().unwrap().to_owned(), bytes)
    });
    Ok(files.collect())
}

#[test]
fn a_page_leaves_out_an_alert_button_that_only_other_hosts_take() {
    let alert = |condition: &str| {
        app(
            "  state busy = false\n  action toggle:\n    busy = !busy\n",
            &format!(
                r#"button "Busy" aria-pressed=busy press=toggle
dialog id="d" role="alertdialog" aria-label="Test":
  text "Message"
  if {condition}:
    button "OK" commandfor="d" command="close" -exact-return-presses="default"
  else:
    button "OK" commandfor="d" command="close""#
            ),
        )
    };
    let page = |source: &str| publish(source).unwrap_or_else(|why| panic!("{source}\n{why}"));
    let direct = page(&alert("page.platform != \"web\""));
    let compound = [
        "page.platform == \"ios\" || page.platform == \"macos\"",
        "page.platform == \"ios\" && busy",
        "!(page.platform == \"web\" || busy)",
    ];
    for condition in compound {
        let source = alert(condition);
        let out = run_app("exact check web", &source);
        assert_eq!(out.exit_code, 0, "{condition}: {:?}", out.findings);
        assert!(page(&source) == direct, "{condition}");
    }
    // The page still evaluates the left operand, but the iOS arm is empty on the web.
    let guarded = alert("busy && page.platform == \"ios\"");
    let out = run_app("exact check web", &guarded);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let kept = page(&guarded);
    let without = guarded.replace(
        " -exact-return-presses=\"default\"",
        " testId=\"unreachable\"",
    );
    assert!(kept == page(&without));
    let bytes = |site: &BTreeMap<_, Vec<u8>>| site.values().map(Vec::len).sum::<usize>();
    assert!(bytes(&direct) < bytes(&kept));

    // The button is refused where the page can show it.
    let refusal = "`web` does not support `-exact-return-presses=\"default\"`. Remove it or use an explicit confirmation control.";
    for condition in [
        "page.platform == \"web\"",
        "busy && page.platform == \"web\"",
    ] {
        let source = alert(condition);
        let out = run_app("exact check web", &source);
        assert_eq!(out.exit_code, 1, "{condition}");
        assert!(
            out.findings[0].message.contains(refusal),
            "{:?}",
            out.findings
        );
        let printed = publish(&source).unwrap_err();
        assert!(printed.contains(refusal), "{printed}");
    }
}

#[test]
fn a_published_page_is_the_page_written_for_the_web() {
    let frame = "
component Frame:
  slot
  resource page = exactPage() as shape Page
  view:
    column gap=(page.platform == \"web\" ? 12 : 4):
      if page.platform == \"web\":
        column testId=\"wide\":
          children
      else:
        row testId=\"narrow\":
          children

component Counter:
  state count = 0
  action add:
    count = count + 1
  view:
    button `Count ${count}` press=add

component Title:
  inject:
    web: bool
  view:
    if web:
      h1 \"Tools\"
    else:
      text \"Tools for phones\"
";
    let live = "
if page.onLine:
  text \"Online\"
Title()
Frame():
  Counter()";
    let provides = "  provide:\n    web = page.platform == \"web\"\n";
    let names = GUARDED_NAMES.to_owned() + provides;
    let guarded = app(&names, &(GUARDED.to_owned() + live)) + HOT + frame;
    let guarded = guarded.replace("{ platform: string }", "{ platform: string, onLine: bool }");
    let web = guarded
        .replace(
            "      if page.platform == \"web\":\n        button",
            "      button",
        )
        .replace("      if page.platform == \"ios\":\n", "")
        .replace(
            "        input type=\"color\" value=\"#336699\" aria-label=\"Tint\"\n",
            "",
        )
        .replace(
            "      if page.platform == \"web\":\n        column testId=\"wide\":\n          children\n      else:\n        row testId=\"narrow\":\n          children\n",
            "      column testId=\"wide\":\n        children\n",
        )
        .replace("(page.platform == \"web\" ? 12 : 4)", "12")
        .replace(provides, "")
        .replace("  inject:\n    web: bool\n", "")
        .replace(
            "    if web:\n      h1 \"Tools\"\n    else:\n      text \"Tools for phones\"\n",
            "    h1 \"Tools\"\n",
        );
    assert!(
        !web.contains("page.platform") && !web.contains("inject"),
        "{web}"
    );
    let (guarded, web) = (publish(&guarded).unwrap(), publish(&web).unwrap());
    let html = String::from_utf8_lossy(&guarded[OsStr::new("index.html")]);
    assert!(html.contains("wide") && !html.contains("narrow"), "{html}");
    assert!(guarded == web, "{html}");
}

#[test]
fn a_host_without_a_swipe_cue_refuses_haptic_and_says_what_it_does() {
    let source = |choice: &str| {
        format!(
            r#"component App:
  state result = ""
  action grade:
    result = "Good"
  view:
    column gesture="swipe(right, haptic={choice})" swiperight=grade:
      text result
"#
        )
    };
    let key = "prop.gesture.haptic";
    let check = |host: &str, source: &str| {
        run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes())],
        )
        .0
    };
    let out = check("linux", &source("both"));
    assert_eq!(finding_sites(&out, key), [("app.contract", 6)]);
    let hint = finding(&out, key).unwrap().expected.as_deref().unwrap();
    assert!(
        hint.contains("write `haptic=none`. A swipe on this host plays no cue."),
        "{hint}"
    );
    assert!(finding(&check("linux", &source("none")), key).is_none());
    let card = include_str!("../../../apps/apple-gestures/review/app.contract");
    for host in ["ios", "macos", "android"] {
        let out = check(host, card);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn a_native_host_names_the_overflow_that_a_state_cannot_choose() {
    let app = |other: &str| {
        format!("component App:\n  state open = false\n  view:\n    list:\n      section:\n        row:\n          view height=20 overflow=(open ? \"{other}\" : \"hidden\"):\n            text \"Milk\"\n")
    };
    for command in [
        "exact check ios",
        "exact check macos",
        "exact check android",
    ] {
        let out = run_app(command, &app("visible"));
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
        for scrolls in ["auto", "scroll"] {
            let out = run_app(command, &app(scrolls));
            let refused = finding(&out, "style-binding.computed").unwrap();
            let fix = format!(
                "Take `{scrolls}` out of the choice and put content that scrolls in a `scroll`."
            );
            assert!(refused.message.contains(&fix), "{command}: {refused:?}");
        }
        // What scrolls already needs no other scroll around it.
        let scroll =
            app("auto").replace("view height=20 overflow=", "scroll height=20 overflow-x=");
        let refused = finding(&run_app(command, &scroll), "style-binding.computed")
            .unwrap()
            .message
            .clone();
        assert!(!refused.contains("in a `scroll`"), "{command}: {refused}");
    }
}

#[test]
fn a_native_host_names_a_grid_template_that_changes_and_what_to_write() {
    let wide = "type Page = { width: number }\n\ncomponent App:\n  resource page = exactViewport() as shape Page\n  derive wide = page.width > 700\n  view:\n    column:\n";
    let grid = |tracks: &str| {
        format!("{wide}      view display=\"grid\" grid-template-columns={tracks}:\n        text \"Milk\"\n")
    };
    let media = "component App:\n  view:\n    column class=Shelf:\n      text \"Milk\"\n\nstyle Shelf:\n  display=\"grid\"\n  @media (min-width: 700px):\n    grid-template-columns=\"1fr 1fr\"\n";
    for command in [
        "exact check ios",
        "exact check macos",
        "exact check android",
        "exact check linux",
    ] {
        for source in [&grid(r#"(wide ? "1fr 1fr" : "1fr")"#), media] {
            let out = run_app(command, source);
            let refused = finding(&out, "style-binding.computed").unwrap();
            for part in [
                "a computed `grid-template-columns`",
                "repeat(auto-fill, minmax(160px, 1fr))",
                "under an `if`",
                "not in `@media`",
            ] {
                assert!(refused.message.contains(part), "{command}: {refused:?}");
            }
        }
        // Another attribute gets the general repair.
        let display = grid(r#""1fr""#).replace("\"grid\"", "(wide ? \"grid\" : \"flex\")");
        let out = run_app(command, &display);
        let refused = finding(&out, "style-binding.computed").unwrap();
        let general = "a computed `display` (`style-binding.computed`, 1 occurrence); fix: Write a literal value here, or put an element for each value under an `if`.";
        assert!(refused.message.ends_with(general), "{command}: {refused:?}");
        // The repairs that the messages name.
        let state = grid(r#"(open ? "1fr 1fr" : "1fr")"#)
            .replace("  view:", "  state open = false\n  view:");
        let branch = format!("{wide}      if wide:\n        view display=\"grid\" grid-template-columns=\"1fr 1fr\":\n          text \"Milk\"\n      else:\n        text \"Milk\"\n");
        for source in [
            grid(r#""repeat(auto-fill, minmax(160px, 1fr))""#),
            state,
            branch,
        ] {
            let out = run_app(command, &source);
            assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
        }
    }
}

#[test]
fn an_apple_host_offers_both_players_for_a_player_event() {
    let source = |tag: &str| {
        format!(
            r#"component App:
  state over = false
  action finish:
    over = true
  view:
    column{}:
      {tag} "app:/assets/clip" aria-label="Clip"{}
      text (over ? "Over" : "Playing")
"#,
            if tag == "text" { " ended=finish" } else { "" },
            if tag == "text" { "" } else { " ended=finish" },
        )
    };
    let app = br#"{"app":{"id":"org.example.player","name":"Player"}}"#;
    let check = |host: &str, tag: &str| {
        let source = source(tag);
        let files: Files = &[("app.contract", source.as_bytes()), ("app.json", app)];
        run(&format!("exact check {host}"), files).0
    };
    for host in ["macos", "ios"] {
        let out = check(host, "text");
        let refused = finding(&out, "handlers.player-target").unwrap();
        let repair = "Put this handler on a `video` or an `audio`.";
        assert!(refused.message.ends_with(repair), "{host}: {refused:?}");
        for player in ["video", "audio"] {
            let out = check(host, player);
            assert_eq!(out.exit_code, 0, "{host} {player}: {:?}", out.findings);
        }
    }
}

#[test]
fn an_apple_host_names_the_property_it_cannot_transition() {
    let app = |transition: &str, style: &str| {
        format!(
            r#"component App:
  state open = false
  action flip:
    open = !open
  view:
    column width=50 height=50 {style} transition="{transition}":
      button "Flip" press=flip
"#
        )
    };
    let moved = r#"translate=(open ? "20px 0px" : "0px 0px")"#;
    for host in ["ios", "macos"] {
        let check = |transition, style| {
            let source = app(transition, style);
            run(
                &format!("exact check {host}"),
                &[("app.contract", source.as_bytes())],
            )
            .0
        };
        for (transition, named) in [
            (
                "opacity 1s, color 1s, box-shadow 1s",
                "transition `box-shadow`, `color`. ",
            ),
            ("opacity 200ms steps(3)", "Use a literal transition"),
        ] {
            let out = check(transition, "");
            let message = &finding(&out, "value.style.transition").unwrap().message;
            assert!(message.contains(named), "{host}: {message}");
        }
        for (transition, style) in [
            (
                "transform 300ms",
                r#"transform=(open ? "skewX(8deg)" : "none")"#,
            ),
            ("translate 200ms linear", moved),
            ("scale 200ms linear", "scale=(open ? 1.2 : 1)"),
            ("rotate 200ms linear", r#"rotate=(open ? "20deg" : "0deg")"#),
        ] {
            let out = check(transition, style);
            assert_eq!(out.exit_code, 0, "{host} {transition}: {:?}", out.findings);
        }
    }
}

#[test]
fn an_ios_menu_reads_the_image_alternative() {
    let source = r#"component App:
  state n = 0
  action add:
    n = n + 1
  view:
    column:
      button "Open" popovertarget="more"
      column id="more" popover="auto" role="menu":
        button popovertarget="more" popovertargetaction="hide" press=add:
          image "symbol:sf/folder" alt="Folder"
          text "Archive"
          text "Personal"
      text `${n}`
"#;
    let files: Files = &[("app.contract", source.as_bytes())];
    for host in ["ios", "macos"] {
        let (out, _) = run(&format!("exact check {host}"), files);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        assert!(out.findings.is_empty(), "{host}: {:?}", out.findings);
    }
    for host in ["linux", "windows"] {
        let (out, _) = run(&format!("exact check {host}"), files);
        assert!(
            out.findings
                .iter()
                .any(|f| f.message.contains("symbol:sf/folder")
                    && f.message.contains("portable symbol")),
            "{host}: {:?}",
            out.findings
        );
    }
}

#[test]
fn a_refused_command_shows_how_to_leave_it_out_for_the_host() {
    let app = |edit: &str| {
        let source = format!(
            r#"type Page = {{ platform: string }}

component App:
  resource page = exactPage() as shape Page
  action add:
{edit}
  view:
    column:
      input id="note" aria-label="Note"
      button "Add" press=add
"#
        );
        run_app("exact check android", &source)
    };
    let out = app(r#"    setRangeText("note", "Hello")"#);
    let hint = finding(&out, "command.setRangeText").unwrap();
    let hint = hint.expected.as_deref().unwrap();
    let condition = r#"if page.platform != "android":"#;
    for part in [
        condition,
        "resource page = exactPage() as shape Page",
        "type Page = { platform: string }",
    ] {
        assert!(hint.contains(&format!("`{part}`")), "{hint}");
    }
    let edit = format!("    {condition}\n      setRangeText(\"note\", \"Hello\")");
    let out = app(&edit);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let out = app(r#"    selectText("note")"#);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

/// `width` and `height` keep the refusal from being about the whole viewport.
#[test]
fn graphical_hosts_say_how_the_screen_is_turned() {
    for field in ["orientationType: string", "orientationAngle: number"] {
        let source = |fields: &str| {
            format!("type Screen = {{ {fields} }}\ncomponent App:\n  resource v = exactViewport() as shape Screen\n  view:\n    text `${{v.width}}`\n")
        };
        let turned = source(&format!("width: number, height: number, {field}"));
        let sized = source("width: number, height: number");
        for host in ["web", "android", "ios", "macos", "linux", "windows"] {
            let check = |source: &str| {
                let files: Files = &[
                    ("app.contract", source.as_bytes()),
                    (
                        "app.json",
                        br#"{"app":{"id":"org.exact.turn","name":"Turn"}}"#,
                    ),
                ];
                run(&format!("exact check {host}"), files).0
            };
            assert_eq!(check(&sized).exit_code, 0, "{host}");
            let out = check(&turned);
            assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        }
    }
}

#[test]
fn apple_collections_refuse_unlinked_screen_readers_by_name() {
    let plain = br#"{"app":{"id":"org.example.notes","name":"Notes"}}"#;
    let account = include_bytes!("../../../contract/tests/fixtures/account/app.json");
    for (manifest, partition, resource) in [
        (plain.as_slice(), "", ""),
        (
            account.as_slice(),
            "  partition account keep-sealed\n",
            "  resource account = exactAccount() as shape Account\n",
        ),
    ] {
        for (field, ty) in [
            ("width", "number"),
            ("orientationType", "string"),
            ("liquidGlassAvailable", "bool"),
            ("orientationAngle", "number"),
        ] {
            let source = format!(
                r#"type Note = {{ id: string, title: string }}
type Account = {{ state: string, subject: string, error: string }}
type Screen = {{ {field}: {ty} }}
collection notes: Note key id origin:
  order (title)
{partition}component App:
{resource}  resource screen = exactViewport() as shape Screen
  view:
    column:
      text `${{screen.{field}}}`
      list virtualized=true height=384 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#
            );
            for host in ["ios", "macos"] {
                let files: Files = &[("app.contract", source.as_bytes()), ("app.json", manifest)];
                let out = run(&format!("exact check {host}"), files).0;
                if field == "width" {
                    assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
                } else {
                    assert!(
                        out.exit_code != 0
                            && out.findings.iter().any(|f| f.message.contains(field)
                                && f.message.contains(if field == "liquidGlassAvailable" {
                                    "Remove"
                                } else {
                                    "width > height"
                                })),
                        "{host} {partition} {field}: {:?}",
                        out.findings
                    );
                }
            }
        }
    }
}

#[test]
fn seeded_reminder_destination_needs_a_host_that_delivers_it() {
    let source = br#"use scheduleLocal as post from "@exact/notifications"
component Notes:
  action remind:
    post(id="one", title="Review", tapUrl="/")
  view:
    button "Remind" press=remind
"#;
    let manifest = serde_json::json!({
        "app":{"id":"org.example.notes","name":"Notes"},
        "packages":["@exact/notifications"], "grants":["notifications.deliver"],
        "permissions":{"android.permission.POST_NOTIFICATIONS":"Show reminders"}
    })
    .to_string();
    for host in ["android", "ios", "linux", "macos", "web", "windows"] {
        let (out, _) = run(
            &format!("exact check {host}"),
            &[("app.contract", source), ("app.json", manifest.as_bytes())],
        );
        if host != "windows" {
            assert_eq!(out.exit_code, 0, "{:?}", out.findings);
            continue;
        }
        assert_ne!(out.exit_code, 0, "{host}");
        assert!(
            out.findings
                .iter()
                .any(|e| e.message.contains("@exact/notifications")),
            "{host} {:?}",
            out.findings
        );
    }
}

#[test]
fn hides_navigation_bar_is_a_boolean_on_a_header_search_on_every_host() {
    let view = r#"component App:
  state hide = false
  view:
    column:
      header:
        input type="search" aria-label="Find" hidesNavigationBar=hide
"#;
    for invalid in [
        view.replace("header:", "row:"),
        view.replace("        input", "        row:\n          input"),
        view.replace("\"search\"", "\"text\""),
        view.replace("=hide", "=1"),
    ] {
        let out = run_app("exact check ios", &invalid);
        assert_ne!(out.exit_code, 0);
        assert!(
            out.findings
                .iter()
                .any(|f| f.message.contains("hidesNavigationBar")),
            "{:?}",
            out.findings
        );
    }
    for host in ["ios", "macos", "android", "linux", "windows", "web"] {
        let out = run_app(&format!("exact check {host}"), view);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn only_ios_reports_reduced_resource_usage() {
    let source = r#"type Media = { prefersReducedResourceUsage: bool }
component App:
  resource media = exactViewport() as shape Media
  view:
    text (media.prefersReducedResourceUsage ? "Current page only" : "Prefetch next page")
"#;
    for host in ["ios", "macos", "android", "linux", "windows", "web"] {
        let out = run_app(&format!("exact check {host}"), source);
        if host == "ios" {
            assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        } else {
            assert_ne!(out.exit_code, 0, "{host}");
            assert!(
                out.findings.iter().any(|f| {
                    f.message.contains("prefersReducedResourceUsage")
                        && f.message.to_lowercase().contains("remove")
                }),
                "{host}: {:?}",
                out.findings
            );
        }
    }
}
