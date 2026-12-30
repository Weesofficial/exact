use super::*;

#[test]
fn android_host_pack_requires_plain_contract_during_admission() {
    let views = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../android/hybrid/tests/fixtures/native-views-demo");
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        "component App:\n  resource greeting = greet() as shape string else empty()\n  view:\n    text greeting\n",
    )
    .unwrap();
    for (root, reason) in [
        (app.path(), "app sources"),
        (views.as_path(), "native views"),
    ] {
        let mut args = ["build", "android", "--plan"].map(String::from).to_vec();
        let check = |args: &[String]| {
            let (_, request) = crate::parse::parse(&crate::grammar(), args, root).unwrap();
            let (out, _) = crate::ops::check::check_source(&request, "app.contract", false, None);
            out.findings
        };
        let ordinary = check(&args);
        assert!(ordinary.is_empty(), "{ordinary:?}");
        args.extend(["--host-pack".into(), "stage".into()]);
        let packed = check(&args);
        assert!(
            packed.iter().any(|d| d.message.contains(reason)),
            "{reason}: {packed:?}"
        );
    }
}

#[test]
fn only_an_apk_to_give_away_is_signed_with_the_key_of_the_app() {
    let signs = |args: &[&str], store: &str| {
        let args = [&["build", "android"], args].concat();
        let args: Vec<_> = args.into_iter().map(String::from).collect();
        let (_, request) = crate::parse::parse(&crate::grammar(), &args, Path::new("app")).unwrap();
        release_keystore(&request, Some(store.into()))
    };
    let beside = Some(PathBuf::from("app/keys/own.p12"));
    assert_eq!(signs(&["--release"], "keys/own.p12"), beside);
    assert_eq!(signs(&["--profile", "app-drop"], "keys/own.p12"), beside);
    assert_eq!(signs(&["--release"], "/own.p12"), Some("/own.p12".into()));
    assert_eq!(signs(&["--release"], ""), None);
    assert_eq!(signs(&[], "keys/own.p12"), None);
    assert_eq!(signs(&["--profile", "direct"], "keys/own.p12"), None);
}

/// Replacing the file would leave its second name with the old text.
#[cfg(unix)]
#[test]
fn migration_refuses_a_file_with_a_second_hard_link() {
    let old = "shape Entry\n  id: string\n\ncomponent App\n  view\n    text \"Hi\"\n";
    let dir = tempfile::tempdir().unwrap();
    let names = ["app.contract", "other.contract"].map(|name| dir.path().join(name));
    std::fs::write(&names[0], old).unwrap();
    let migrate = || {
        let args = ["migrate", "app.contract", "--write"].map(String::from);
        crate::run(&args, dir.path())
    };
    std::fs::hard_link(&names[0], &names[1]).unwrap();
    let refused = migrate();
    assert_eq!(refused.exit_code, 1, "{refused:?}");
    assert!(refused.findings[0].message.contains("2 hard links"));
    for name in &names {
        assert_eq!(std::fs::read_to_string(name).unwrap(), old);
    }
    std::fs::remove_file(&names[1]).unwrap();
    assert_eq!(migrate().exit_code, 0);
    assert_ne!(std::fs::read_to_string(&names[0]).unwrap(), old);
}

#[test]
fn migration_locates_only_child_tasks_that_need_a_root_timer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = r#"use Clock as Face from "./clock.contract"
component Dashboard
  task refresh mount
    every(1000, update)
  action update
    let done = true
  view
    column
      Face()
      for row in [1, 2] key=row
        Face()
        Face()
      if true
        Badge()
component Badge
  task expire mount
    after(500, dismiss)
  action dismiss
    let done = true
  view
    text "task refresh mount"
"#;
    // The shape gains a closing brace before the first component in this import.
    let clock = r#"shape Time
  hour: number
component Clock
  state running = true
  task pulse when running and true
    every(1000, tick, wait=idle)
  task stop mount
    after(5000, tick, wait=idle)
  action tick
    running = false
  view
    text "Clock"
"#;
    std::fs::write(root.join("app.contract"), app).unwrap();
    std::fs::write(root.join("clock.contract"), clock).unwrap();
    std::fs::write(root.join("unrelated.contract"), app).unwrap();
    let mut steps = Vec::new();
    migration::migration_checklist(root, &mut steps).unwrap();
    let warnings: Vec<_> = steps
        .iter()
        .filter(|s| s.contains("syntax-child-request-place"))
        .collect();
    assert_eq!(warnings.len(), 2, "{steps:?}");
    for (site, child, task) in [
        ("clock.contract:5:3", "Clock", "pulse"),
        ("clock.contract:7:3", "Clock", "stop"),
    ] {
        assert!(
            warnings.iter().any(|s| s.starts_with(site)
                && s.contains(child)
                && s.contains("Dashboard")
                && s.contains(&format!("task {task} when visible"))
                && s.contains("per instance")),
            "{steps:?}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(root.join("clock.contract")).unwrap(),
        clock
    );
}

#[test]
fn a_web_bundle_measures_only_its_largest_page() {
    let temp = tempfile::tempdir().unwrap();
    for development in [false, true] {
        let options = exact_static_web::Build {
            app: Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello"),
            out: temp.path().join(development.to_string()),
            development,
            fragment: None,
        };
        let site = publish_web(&options, "test");
        let files = site.result["files"].as_array().unwrap();
        assert!(!files.is_empty());
        assert!(files.iter().all(|f| f.get("brotli").is_none()));
        let page = &site.result["largest_page"];
        let bytes = std::fs::read(options.out.join("index.html")).unwrap();
        assert_eq!(page["raw"], bytes.len());
        assert!(page["compressed"].as_u64().unwrap() < bytes.len() as u64);
        let line = "\nLargest page: index.html, ";
        assert!(site.text.contains(line), "{}", site.text);
    }
}

#[test]
fn xcode_selection_reason_fits_its_source_and_the_installed_xcode() {
    use super::xcode::xcode_selection_reason;
    use exact_apple_tool::developer_dir::{Source::*, XCODE};
    let [macos, ios] =
        [ReleasePlatform::Macos, ReleasePlatform::Ios].map(|platform| xcode_sdk(platform).unwrap());
    let tools = Path::new("/Library/Developer/CommandLineTools");
    for source in [Environment, XcodeSelect] {
        for xcode_ready in [true, false] {
            let text = xcode_selection_reason(ios, tools, source, xcode_ready);
            assert!(text.contains(&format!("selects {tools:?}.")), "{text}");
            // DEVELOPER_DIR overrides any xcode-select choice for the process.
            assert_eq!(text.contains("sudo xcode-select -s"), source == XcodeSelect);
            assert_eq!(text.contains(XCODE), xcode_ready, "{text}");
            assert_eq!(text.contains("Install Xcode"), !xcode_ready, "{text}");
        }
    }
    for (sdk, name) in [(macos, "macOS"), (ios, "iOS")] {
        let text = xcode_selection_reason(sdk, Path::new(XCODE), Default, false);
        let found = format!("none is selected and \"{XCODE}\" has no {name} SDK");
        assert!(text.contains(&found), "{text}");
        assert!(
            text.contains("Install Xcode if this Mac has none"),
            "{text}"
        );
    }
    let text = xcode_selection_reason(macos, Path::new("/tmp/a\nb"), Environment, true);
    assert!(
        !text.contains('\n') && text.contains(r#""/tmp/a\nb""#),
        "{text}"
    );
}

pub(super) fn development_driver(cwd: &Path) -> impl Fn() -> std::process::Command + 'static {
    let chain = cwd.join("test.keychain-db");
    move || {
        let mut command = std::process::Command::new("/usr/bin/python3");
        command
            .args(["-IBS", "tests/build_ios/development.py", "sign"])
            .arg(&chain);
        command
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_development_publication() {
    signing_fixture("publish");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links an iOS app, a WidgetKit extension, a share target and a compiled keyboard with Xcode"]
fn signed_extension_publication() {
    signing_fixture("link");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links an account app and a recording control with Xcode"]
fn signed_source_publication() {
    signing_fixture("source");
}

#[cfg(target_os = "macos")]
fn signing_fixture(mode: &str) {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    // Python owns the temporary keychain for the lifetime of the CLI requests.
    let mut fixture = Command::new("/usr/bin/python3")
        .args(["-IB", "tests/build_ios/development.py", mode])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let input = fixture.stdin.as_mut().unwrap();
    let manifest = HostPackManifest::default_for(SdkTarget::Device);
    writeln!(input, "{}", json!(manifest)).unwrap();
    let mut published = false;
    for request in BufReader::new(fixture.stdout.take().unwrap()).lines() {
        let (cwd, args): (PathBuf, Vec<String>) = serde_json::from_str(&request.unwrap()).unwrap();
        let result = crate::run(&args, &cwd);
        published |= result.result["signed"] == true;
        writeln!(input, "{}", json!(result)).unwrap();
    }
    assert!(fixture.wait().unwrap().success() && published);
}

#[test]
fn windows_hello_build_output_is_ignored() {
    let status = std::process::Command::new("git")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../apps/hello"))
        .args(["check-ignore", "--no-index", "--quiet"])
        .arg(Path::new(windows::DEFAULT_OUT).join("Hello.exe"))
        .status()
        .unwrap();
    assert!(
        status.success(),
        "the default Hello.exe would appear in git status"
    );
}

fn windows_hello() -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("apps/hello");
    let host = root.path().join("host/windows");
    std::fs::create_dir_all(&host).unwrap();
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(host.join("hello.rs"), "").unwrap();
    std::fs::write(
        app.join("app.json"),
        include_str!("../../../../apps/hello/app.json"),
    )
    .unwrap();
    (root, app)
}

#[test]
fn seeded_windows_publication_keeps_the_last_verified_app() {
    let (root, app) = windows_hello();
    let source = app.join("app.contract");
    let hello = include_str!("../../../../apps/hello/app.contract");
    std::fs::write(&source, hello).unwrap();
    let current = windows::input(root.path(), &app).unwrap();
    let out = app.join("out");
    let exe = out.join("Hello.exe");
    std::fs::create_dir(&out).unwrap();
    std::fs::write(&exe, b"previous").unwrap();
    let publish = |admitted: &[u8]| {
        windows::publish_exe(root.path(), &app, &out, b"candidate", &current, admitted)
    };
    assert!(publish(b"stale").is_err());
    assert_eq!(std::fs::read(&exe).unwrap(), b"previous");

    std::fs::write(&source, hello.replace("Hello world", "Changed")).unwrap();
    let error = publish(&current).err().expect("edited source");
    assert!(
        error.to_string().contains("app.contract changed"),
        "{error}"
    );
    assert_eq!(std::fs::read(&exe).unwrap(), b"previous");
    std::fs::write(&source, hello).unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::File::options()
            .read(true)
            .share_mode(1)
            .open(&exe)
            .unwrap();
        assert!(publish(&current).is_err());
        drop(held);
        assert_eq!(std::fs::read(&exe).unwrap(), b"previous");
    }
    let artifact = publish(&current).unwrap();
    assert_eq!(artifact.revision, exact_toolchain::digest(b"candidate"));
    assert_eq!(std::fs::read(&exe).unwrap(), b"candidate");
    assert_eq!(out.read_dir().unwrap().count(), 1);
}

#[test]
fn seeded_windows_inputs_reject_another_app_and_unsupported_resources() {
    let (root, app) = windows_hello();
    let input = |path: &Path| windows::input(root.path(), path);
    assert!(input(root.path()).is_err());
    let manifest = include_str!("../../../../apps/hello/app.json");
    let source = app.join("app.contract");
    std::fs::write(&source, "invalid").unwrap();
    assert!(input(&app).unwrap_err().contains("app.contract:"));
    let alert = r#"component Hello:
  state muted = false
  view:
    column:
      button commandfor="ask" command="show-modal":
        text "Ask"
      dialog id="ask" role="alertdialog" aria-labelledby="title":
        text "Delete the file?" id="title"
        input type="checkbox" bind=muted aria-label="Do not ask again"
        button commandfor="ask" command="close":
          text "Cancel"
"#;
    std::fs::write(&source, alert).unwrap();
    contract::compile(alert).unwrap();
    let refused = input(&app).unwrap_err();
    assert!(refused.contains("cannot show a checkbox"), "{refused}");
    let themed = r#"theme:
  brand="oklch(0 0 0)"
component Hello:
  view:
    text "Hello world" color="brand"
"#;
    std::fs::write(&source, themed).unwrap();
    let plan = exact_plan::Plan::decode(&input(&app).unwrap()).unwrap();
    assert_eq!(plan.str(plan.theme[0].value), "#000000ff");
    std::fs::write(source, include_str!("../../../../apps/hello/app.contract")).unwrap();
    assert!(!input(&app).unwrap().is_empty());
    let mut store: serde_json::Value = serde_json::from_str(manifest).unwrap();
    store["deploy"]["store"]["windows"] = json!("1");
    std::fs::write(app.join("app.json"), store.to_string()).unwrap();
    assert!(input(&app).unwrap_err().contains("app.json"));
    std::fs::write(app.join("app.json"), manifest).unwrap();
    std::fs::write(app.join("app.ts"), "").unwrap();
    assert!(input(&app).is_err());
}

#[test]
#[cfg(windows)]
fn seeded_windows_verifier_keeps_the_admission_remedy() {
    use std::os::windows::process::ExitStatusExt;
    use std::process::{ExitStatus, Output};

    let refusal = |stderr: &str| {
        windows::verified_plan(Output {
            status: ExitStatus::from_raw(7),
            stdout: Vec::new(),
            stderr: stderr.as_bytes().to_vec(),
        })
        .unwrap_err()
    };
    let remedy = "put one permanent head with only a title under the root view";
    assert!(refusal(&format!("Error: \"{remedy}\"\r\n")).contains(remedy));
    assert!(refusal(" \r\n").contains('7'));
}

#[test]
fn a_failed_build_quotes_the_first_compiler_error() {
    let rust = "error[E0599]: no variant named `Image` found for enum `Kind`\n   \
                --> android/hybrid/src/lib.rs:872:15\n    |\n872 |     Kind::Image => {}";
    let log = format!(
        "warning: unused import\n --> src/lib.rs:1:5\n\n{rust}\n\n\
         error: could not compile `exact-android` (lib) due to 1 previous error\n\
         warning: unused dependency\n{}",
        "  |\n".repeat(30)
    );
    assert_eq!(super::build_log::cause(&log), rust);

    let kotlin =
        "/app/Entry.kt:12:5: error: unresolved reference 'missing'.\n    missing()\n    ^^^^^^^";
    let log = format!(
        "/app/Entry.kt:3:5: warning: variable 'x' is never used\n    val x = 1\n{kotlin}\n\
         /app/Entry.kt:14:5: error: unresolved reference 'other'."
    );
    assert_eq!(super::build_log::cause(&log), kotlin);
}

#[test]
fn a_log_without_a_compiler_error_keeps_its_last_lines() {
    let log: Vec<_> = (1..=40).map(|n| format!("step {n}: 0 errors")).collect();
    assert_eq!(
        super::build_log::cause(&log.join("\n")),
        log[22..].join("\n")
    );
    assert_eq!(
        super::build_log::cause("Missing zipalign"),
        "Missing zipalign"
    );
    assert_eq!(super::build_log::cause(""), "");
}

#[test]
fn a_refused_build_names_the_app_of_an_earlier_one() {
    for (command, path) in [
        ("build android", "android/app.apk"),
        ("build ios --sdk simulator", "ios/simulator/Voice.app"),
        ("build ios --unsigned", "ios/device/Voice.app"),
        (
            "build ios --sdk device --sign-identity me --provisioning-profile app",
            "ios/device-signed/Voice.app",
        ),
        ("build ios", "ios/simulator/Health.app"),
    ] {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("app.contract"),
            "component App\n  view\n    text missing\n",
        )
        .unwrap();
        if command == "build ios" {
            std::fs::write(
                root.path().join("app.json"),
                r#"{"app":{"id":"org.example.health","name":"Health"},"frame_health":{"mode":"core"}}"#,
            )
            .unwrap();
        }
        let args = command
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        let (_, request) = crate::parse::parse(&crate::grammar(), &args, root.path()).unwrap();
        let refused = build(&request).findings;
        assert!(!refused.is_empty());
        let old = root.path().join(".exact/build").join(path);
        if old.extension().unwrap() == "app" {
            // What a build leaves that stops before the app is complete.
            std::fs::create_dir_all(&old).unwrap();
            assert_eq!(build(&request).findings, refused);
            std::fs::write(old.join("Info.plist"), "").unwrap();
        } else {
            std::fs::create_dir_all(old.parent().unwrap()).unwrap();
            std::fs::write(&old, "").unwrap();
        }
        let findings = build(&request).findings;
        assert_eq!(findings.len(), refused.len() + 1);
        let last = &findings.last().unwrap().message;
        assert_eq!(
            last,
            &format!("{} is from an earlier build.", old.display())
        );
    }
}
