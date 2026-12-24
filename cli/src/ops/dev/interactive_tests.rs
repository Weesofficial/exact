use super::*;

#[test]
fn ios_once_reports_the_stamped_target_and_discards_the_bundle() {
    let app = tempfile::tempdir().unwrap();
    let sim = HumanSimulator {
        udid: "probe".into(),
        name: "iPhone".into(),
        runtime: "SimRuntime.iOS-18-0".into(),
        state: "Shutdown".into(),
        device_type: "iPhone".into(),
    };
    let mut output = None;
    let outcome = stamp_ios_once(app.path(), &sim, true, |dir| {
        output = Some(dir.to_owned());
        fs::create_dir(dir.join("Hello.app"))?;
        assert_eq!(interactive::read_remembered(app.path()), None);
        Ok(())
    });
    assert!(!output.unwrap().exists());
    assert_eq!(
        interactive::read_remembered(app.path()).as_deref(),
        Some("probe")
    );
    assert_eq!(Verdict::of(&outcome.findings, false).exit_code(), 0);
    assert_eq!(
        outcome.result,
        json!({
            "host": "ios", "url": null, "interactive": false, "rebuilds": 1,
            "simulator": {"name": "iPhone", "runtime": "SimRuntime.iOS-18-0", "udid": "probe"}
        })
    );
    assert!(outcome
        .text
        .contains("iOS build passed for iPhone (iOS 18.0, probe)"));
}

#[test]
fn ios_preflight_warns_when_the_resident_omits_a_split() {
    let temp = tempfile::Builder::new()
        .prefix("Split Preview ")
        .tempdir()
        .unwrap();
    let dir = temp.path();
    let entry = dir.join("app.contract");
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"org.example.inbox","name":"Inbox"}}"#,
    )
    .unwrap();
    let split = r#"routes nav:
  home "/" split List width=290 minWidth=700 empty=Detail:
    item "/item" Detail
component App:
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      outlet
component List:
  view:
    link "Open" href="/item"
component Detail:
  view:
    text "Detail"
"#;
    let mut ios = IosRunner::new(dir.to_owned());
    let mut preview = |source: &str| -> exact_apple_tool::Result<String> {
        fs::write(&entry, source)?;
        let mut warnings = Vec::new();
        ios.preflight(&mut warnings)?;
        Ok(String::from_utf8(warnings).unwrap())
    };
    let plain = split.replace(" split List width=290 minWidth=700 empty=Detail", " List");
    assert!(preview(&plain).unwrap().is_empty());
    let message = preview(split).unwrap();
    assert!(
        message.contains("split presenter") && message.contains("one column"),
        "{message}"
    );
    let path = exact_diag::render_argv(&[entry.display().to_string()]);
    let command =
        format!("cargo run --locked -p exact-apple-tool -- build simulator --app {path} core");
    assert!(message.lines().any(|line| line == command), "{message}");
    assert!(preview(split).unwrap().is_empty());
    assert!(preview(&plain).unwrap().is_empty());
    assert_eq!(preview(split).unwrap(), message);

    let reader = split.replace(
        r#"text "Detail""#,
        r#"text `${splitCollapsed(nav, "home")}`"#,
    );
    let err = preview(&reader).unwrap_err();
    assert!(err.to_string().contains("splitCollapsed"), "{err}");
}

#[test]
fn interactive_ios_admits_an_http_source() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let app = dir.join("app.contract");
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"org.example.weather","name":"Weather"}}"#,
    )
    .unwrap();
    fs::write(
        &app,
        r#"type Current = {
  temperature: number,
}
source weather() -> Current:
  url "https://example.org/current"
component App:
  resource now = weather() as shape Current
  view:
    text (pending(now) ? "pending" : "ready")
"#,
    )
    .unwrap();

    Resident::preflight(DEV_SESSION, dir).unwrap();
    let host =
        |dir: &Path| Resident::preflight_interactive(DEV_SESSION, dir).map(|preview| preview.host);
    assert!(matches!(host(dir).unwrap(), InteractiveHost::Resident));

    let swift = meter();
    let entry = swift.path().join("app.contract");
    let weather = fs::read_to_string(&app).unwrap();
    let (source, _) = weather.split_once("  view:").unwrap();
    let body = fs::read_to_string(&entry)
        .unwrap()
        .replace("component App:\n", source)
        .replace("\"Read\"", "(pending(now) ? \"Wait\" : \"Read\")");
    fs::write(&entry, &body).unwrap();
    // The simulator module SDK links neither a transport nor a runtime for app.ts.
    let error = host(swift.path()).unwrap_err().to_string();
    assert!(error.contains("HTTP source `weather`"), "{error}");
    assert!(error.contains("build simulator"), "{error}");
    assert!(!error.contains("example.org"), "{error}");
    fs::write(&entry, body.replace("weather() as", "shout() as")).unwrap();
    let error = host(swift.path()).unwrap_err().to_string();
    assert!(
        error.contains("`app.ts`") && error.contains("its own Swift"),
        "{error}"
    );
}

fn ios_error(dir: &Path) -> String {
    Resident::preflight(DEV_SESSION, dir)
        .unwrap_err()
        .to_string()
}

fn meter() -> tempfile::TempDir {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.meter","name":"Meter Trial"},"host":{"ios":{"bundleId":"org.example.iosmeter"}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"use read from "local/meter"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "Read" press=start
"#,
    )
    .unwrap();
    add_module(app.path(), "meter");
    app
}

fn add_module(dir: &Path, name: &str) {
    let created = crate::run(&["module".into(), "new".into(), name.into()], dir);
    assert_eq!(created.exit_code, 0, "{:?}", created.findings);
}

#[test]
fn seeded_ios_swift_provider_ignores_other_targets() {
    let app = meter();
    let dir = app.path();
    let entry = dir.join("app.contract");
    let error = ios_error(dir);
    assert!(
        error.contains("modules/meter/ios/Meter.swift") && !error.contains("macos"),
        "{error}"
    );
    let module = dir.join("modules/meter");
    fs::rename(module.join("ios"), module.join("apple")).unwrap();
    let shared = ios_error(dir);
    assert!(
        shared.contains("modules/meter/apple/Meter.swift"),
        "{shared}"
    );
    fs::remove_dir_all(module.join("apple")).unwrap();
    let missing = ios_error(dir);
    assert!(missing.contains("modules/meter/ios/"), "{missing}");
    fs::write(entry, "component App:\n  view:\n    text \"Ready\"").unwrap();
    Resident::preflight_interactive(DEV_SESSION, dir).unwrap();
    fs::remove_dir_all(module.join("macos")).unwrap();
    Resident::preflight_interactive(DEV_SESSION, dir).unwrap();
}

#[test]
fn seeded_ios_swift_provider_order() {
    let app = meter();
    let dir = app.path();
    add_module(dir, "alpha");
    let entry = dir.join("app.contract");
    assert!(ios_error(dir).contains("modules/meter/ios/Meter.swift"));
    fs::write(
        entry,
        r#"use read from "local/meter"
use read as second from "local/alpha"
component App:
  mutation answer as shape string
  mutation other as shape string
  action start:
    send answer = read()
    send other = second()
  view:
    button "Read" press=start
"#,
    )
    .unwrap();
    let error = ios_error(dir);
    assert!(error.contains("modules/alpha/ios/Alpha.swift"), "{error}");
}

fn swift_refusal(dir: &Path) -> exact_op::Envelope {
    let args = [
        "dev",
        "ios",
        "--port",
        "0",
        "--json",
        "--sim",
        "no-such-device",
    ];
    let refusal = crate::run(&args.map(String::from), dir);
    assert_eq!(refusal.exit_code, 3);
    let finding = &refusal.findings[0];
    assert_eq!(finding.id, "dev.refused");
    assert_eq!(
        finding.actual.as_deref(),
        Some("modules/meter/ios/Meter.swift")
    );
    refusal
}

#[cfg(not(target_os = "macos"))]
#[test]
fn seeded_ios_swift_commands_reach_the_simulator_link_plan() {
    let app = meter();
    let dir = app.path();
    let refusal = swift_refusal(dir);
    let [build, install, launch] = refusal.next.as_slice() else {
        panic!("{:?}", refusal.next);
    };
    let text = crate::render::envelope(&refusal);
    for command in &refusal.next {
        assert!(
            text.contains(&exact_diag::render_argv(&command.argv)),
            "{text}"
        );
    }
    assert_eq!(build.argv[0], "exact");
    let mut args = build.argv[1..].to_vec();
    let (_, request) = crate::parse::parse(&crate::grammar(), &args, dir).unwrap();
    assert!(!request.flag("plan"));
    args.push("--plan".into());
    let plan = crate::run(&args, dir);
    assert_eq!(plan.exit_code, 0, "{:?}", plan.findings);
    assert_eq!(plan.result["sdk"], "simulator");
    assert_eq!(plan.result["profile"], "direct");
    assert_eq!(plan.result["module_link"], true);
    assert_eq!(
        exact_diag::render_argv(&install.argv),
        "xcrun simctl install booted .exact/build/ios/simulator/MeterTrial.app"
    );
    assert_eq!(
        exact_diag::render_argv(&launch.argv),
        "xcrun simctl launch booted org.example.iosmeter"
    );
}

#[test]
fn seeded_ios_swift_blocked_link_offers_only_the_plan() {
    let app = meter();
    let dir = app.path();
    let entry = dir.join("app.contract");
    let source = fs::read_to_string(&entry).unwrap();
    let with_image =
        "    column:\n      image \"https://example.com/icon.png\" alt=\"icon\"\n      button";
    fs::write(entry, source.replace("    button", with_image)).unwrap();
    let refusal = swift_refusal(dir);
    assert!(refusal.findings[0].message.contains("image"));
    let [inspect] = refusal.next.as_slice() else {
        panic!("{:?}", refusal.next);
    };
    assert!(inspect.argv.iter().any(|arg| arg == "--plan"));
    let plan = crate::run(&inspect.argv[1..], dir);
    assert_eq!(plan.exit_code, 0, "{:?}", plan.findings);
    assert_eq!(plan.result["module_link"], false);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires an installed simulator part and a disposable EXACT_SIM"]
fn seeded_ios_module_reloads() {
    use std::os::unix::fs::PermissionsExt;

    let Some(tools) = std::env::var_os("EXACT_TEST_SIM_TOOLS") else {
        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("xcrun");
        fs::write(
            &probe,
            r#"#!/bin/sh
if [ "$3" = --show-sdk-build-version ] && [ -f "$EXACT_TEST_SIM_TOOLS/updated" ]; then
  echo updated
else
  exec /usr/bin/xcrun "$@"
fi
"#,
        )
        .unwrap();
        fs::set_permissions(probe, fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("/usr/bin/codesign", dir.path().join("codesign")).unwrap();
        let test = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--nocapture",
                "--exact",
                thread::current().name().unwrap(),
            ])
            .env("EXACT_TEST_SIM_TOOLS", dir.path())
            .env("EXACT_APPLE_TOOLS", dir.path())
            .env("EXACT_SHOW_SIMULATOR", "0")
            .output()
            .unwrap();
        let log = String::from_utf8(test.stderr).unwrap();
        assert!(test.status.success(), "{log}");
        assert_eq!(
            log.matches("reusing the linked simulator executable")
                .count(),
            1,
            "{log}"
        );
        for input in [
            "modules/meter/ios/Meter.swift",
            "iOS deployment target",
            "simulator entitlements",
            "SDK build",
        ] {
            assert!(
                log.contains(&format!("relinking because {input} changed")),
                "{log}"
            );
        }
        assert!(!log.contains("build.step"), "{log}");
        return;
    };
    let sim = std::env::var("EXACT_SIM").unwrap();
    let app = meter();
    let root = app.path();
    let mut runner = IosRunner::new(root.to_owned());
    runner.launch(Some(&sim), false, &mut None).unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        fs::read_to_string(&entry)
            .unwrap()
            .replace("Read", "Read again"),
    )
    .unwrap();
    runner.reload().unwrap();
    let pid = runner.launched_pid.unwrap();
    let bundle = runner.current_dir.clone().unwrap();
    let swift = root.join("modules/meter/ios/Meter.swift");
    let source = fs::read_to_string(&swift).unwrap();
    fs::write(&swift, "let invalid =").unwrap();
    let error = runner.reload().unwrap_err().to_string();
    assert!(error.contains(&format!("{}:", swift.display())), "{error}");
    assert_eq!(runner.launched_pid, Some(pid));
    assert!(pid_alive(pid) && bundle.join("exact-cohort.json").is_file());
    fs::write(&swift, source.replace("\"ready\"", "\"changed\"")).unwrap();
    runner.reload().unwrap();
    let manifest = root.join("app.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    value["host"]["ios"]["minimumOS"] = json!("18.0");
    fs::write(&manifest, value.to_string()).unwrap();
    runner.reload().unwrap();
    value["app"]["id"] = json!("org.example.other");
    fs::write(&manifest, value.to_string()).unwrap();
    runner.reload().unwrap();
    fs::write(Path::new(&tools).join("updated"), "").unwrap();
    runner.reload().unwrap();
    let resources = swift.parent().unwrap().join("Resources");
    fs::create_dir_all(resources.join("Example.bundle")).unwrap();
    runner.reload().unwrap();
    fs::remove_dir_all(resources).unwrap();
    runner.reload().unwrap();
}
