//! Features that need a link of their own instead of the shared host.
use super::*;

fn check_source_signing(dir: &Path, mac_error: &str) {
    let refused = mobile(
        dir,
        "build ios --sdk device --sign-identity me --provisioning-profile missing",
        false,
    );
    let expected = if cfg!(target_os = "macos") {
        mac_error
    } else if cfg!(windows) {
        "macOS"
    } else {
        "codesign"
    };
    assert!(
        refused["findings"][0]["message"]
            .as_str()
            .unwrap()
            .contains(expected),
        "{refused}"
    );
}

fn frame_health_app(dir: &Path, mode: &str) {
    fs::write(
        dir.join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    let manifest = serde_json::json!({
        "app": {"id": "org.example.health", "name": "Health"},
        "host": {"ios": {"minimumOS": "18.0"}},
        "frame_health": {"mode": mode}
    });
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
}

#[test]
fn standalone_refusal_redacts_signing_inputs() {
    let root = TempDir::new().unwrap();
    let dir = root.path();
    frame_health_app(dir, "core");
    let out = mobile(
        dir,
        "build ios --sdk device --bundle-id org.example.other --sign-identity private-id \
         --provisioning-profile private.mobileprovision --device private-device",
        false,
    );
    let json = out.to_string();
    for value in ["private-id", "private.mobileprovision", "private-device"] {
        assert!(!json.contains(value), "{out}");
    }
    let finding = &out["findings"][0];
    assert_eq!(finding["id"], "check.finding", "{out}");
    assert_eq!(
        finding["fixes"][0]["action"]["argv"],
        out["receipt"]["argv"]
    );
    assert_eq!(out["next"][0]["argv"], out["receipt"]["argv"]);
}

#[cfg(windows)]
#[test]
fn windows_frame_health_requires_a_mac_for_the_build_only() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    frame_health_app(dir, "core");
    let build = mobile(dir, "build ios --profile Direct", false);
    assert_eq!(build["findings"][0]["id"], "build.host-unavailable");
    let plan = mobile(dir, "build ios --profile Direct --plan", false);
    assert_eq!(plan["exit_code"], 0, "{plan}");
    assert_eq!(plan["result"]["state"], "blocked");
    assert_eq!(
        plan["result"]["blockers"][0],
        build["findings"][0]["message"]
    );

    fs::write(dir.join("app.contract"), "component").unwrap();
    let invalid = mobile(dir, "build ios --plan", false);
    assert_eq!(invalid["exit_code"], 1, "{invalid}");
}

#[test]
fn frame_health_selects_a_standalone_link_only_for_core() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    for mode in ["core", "off"] {
        frame_health_app(dir, mode);
        let build = exact_cli::run(
            &["build", "ios", "--plan", "--sdk", "simulator"].map(String::from),
            dir,
        );
        assert!(build.findings.is_empty(), "{:?}", build.findings);
        assert_eq!(build.result["stampable"], mode == "off");
        if mode == "core" {
            assert_eq!(build.result["build_mode"], "local-xcode");
            let dmg = mobile(dir, "build ios --sdk simulator --dmg", false);
            assert_eq!(dmg["exit_code"], 1, "{dmg}");
            assert_eq!(
                dmg["findings"][0]["fixes"][0]["action"]["argv"],
                dmg["receipt"]["argv"]
            );
            for command in [
                "check --strict",
                "check ios --host-pack pack",
                "check ios --release --profile app-store",
                "build ios --release --profile app-store --plan",
                "build ios --release --profile app-drop --plan",
            ] {
                let args = command
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                let out = exact_cli::run(&args, dir);
                assert!(
                    out.findings
                        .iter()
                        .any(|f| f.message.contains("frame_health")
                            && f.message.contains("standalone iOS")
                            && f.message.contains("off")
                            && f.message.contains("--sign-identity")),
                    "{args:?}: {:?}",
                    out.findings
                );
            }
            check_source_signing(dir, "profile file");
            let err =
                exact_apple_tool::build::resident::Resident::preflight("health", dir).unwrap_err();
            assert!(err.outcome().findings[0].message.contains("frame_health"));
        }
    }
}

#[test]
fn a_strict_standalone_build_refuses_its_options_before_the_warnings_of_the_app() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    frame_health_app(dir, "core");
    fs::write(
        dir.join("app.contract"),
        "component App:\n  view:\n    button \"One\"\n",
    )
    .unwrap();
    for (option, said) in [
        ("--dmg", "app.json identity"),
        ("--version 2", "app.json identity"),
        ("--sdk watch", "watch"),
        ("", "[lower-idle-button]"),
    ] {
        let sdk = if option.contains("sdk") {
            ""
        } else {
            "--sdk simulator"
        };
        let build = mobile(
            dir,
            &format!("build ios --plan --strict {sdk} {option}"),
            false,
        );
        assert_eq!(build["exit_code"], 1, "{option}: {build}");
        let [refused] = &build["findings"].as_array().unwrap()[..] else {
            panic!("{option}: {build}");
        };
        assert!(
            refused["message"].as_str().unwrap().contains(said),
            "{build}"
        );
    }
}

#[test]
fn an_account_collection_needs_a_standalone_ios_link() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let notes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes/release");
    for name in ["app.contract", "app.json"] {
        fs::copy(notes.join(name), dir.join(name)).unwrap();
    }
    let plan = |args: &str| mobile(dir, &format!("build ios --plan {args}"), false);
    for sdk in ["simulator", "device --unsigned"] {
        let build = plan(&format!("--sdk {sdk}"));
        assert_eq!(build["exit_code"], 0, "{build}");
        assert_eq!(build["result"]["build_mode"], "local-xcode");
        assert_eq!(build["findings"], serde_json::json!([]));
    }
    // A plain check also serves a store build, so it asks for no standalone link.
    let checked = mobile(dir, "check ios --sdk device", false);
    assert_eq!(checked["exit_code"], 0, "{checked}");
    // No prebuilt host links sign-in, so naming one is refused before a build.
    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    for verb in ["check", "build"] {
        let args = format!("{verb} ios --host-pack pack --sdk simulator");
        let packed = mobile(dir, &args, false);
        assert_eq!(packed["exit_code"], 1, "{packed}");
        let message = packed["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains("auth needs a standalone iOS"), "{message}");
    }

    // The app can carry a watch app, which gets no state from it.
    let manifest = fs::read_to_string(dir.join("app.json")).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let watch = "component Wrist\n  view\n    text \"Notes\"\n";
    fs::write(dir.join("watch.contract"), watch).unwrap();
    manifest["watch"] = serde_json::json!({"source": "watch.contract", "component": "Wrist"});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let build = plan("--sdk simulator");
    assert_eq!(build["exit_code"], 0, "{build}");
    let mut synced = manifest.clone();
    synced["watch"]["sync"] = serde_json::json!({"state": ["selected"]});
    fs::write(dir.join("app.json"), synced.to_string()).unwrap();
    for refused in [mobile(dir, "check ios", false), plan("--sdk simulator")] {
        assert_eq!(refused["exit_code"], 1, "{refused}");
        let message = refused["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains("remove watch.sync"), "{message}");
    }
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();

    // Without its account partition the app is refused as `exact check ios` refuses it.
    let source = fs::read_to_string(dir.join("app.contract")).unwrap();
    let shared = source.replace("  partition account keep-sealed\n", "");
    assert_ne!(shared, source);
    fs::write(dir.join("app.contract"), shared).unwrap();
    let refused = plan("--sdk simulator");
    assert_eq!(refused["exit_code"], 1, "{refused}");
    let message = refused["findings"][0]["message"].as_str().unwrap();
    assert!(message.contains("account"), "{message}");
}

#[test]
fn a_websocket_source_needs_its_grant_and_a_filled_header() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let check = |url: &str, header: &str, grant: &str| {
        let source = format!(
            r#"source updates() -> string:
  url "{url}/updates"
{header}component App:
  resource value = updates() as shape string else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    text `${{count}} ${{value}}`
"#
        );
        fs::write(dir.join("app.contract"), source).unwrap();
        let manifest = serde_json::json!({
            "app": {"id": "dev.exact.live", "name": "Live"},
            "grants": [grant],
            "event_streams": {"value": {"on_event": "record"}}
        });
        fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
        ["check ios", "check macos"].map(|command| mobile(dir, command, false))
    };
    let (feed, grant) = ("wss://feed.example", "net.websocket wss://feed.example");
    let token = "  header \"Authorization\" \"Bearer key\"\n";
    // `exact check` admits what a development build opens.
    let (local, local_grant) = ("ws://127.0.0.1", "net.websocket ws://127.0.0.1");
    for (url, grant) in [(feed, grant), (local, local_grant)] {
        for run in check(url, token, grant) {
            assert_eq!(run["exit_code"], 0, "{run}");
        }
    }
    let secret = "  header \"Authorization\" \"Bearer {secret:feed.key}\"\n";
    for (url, header, grant, why) in [
        (
            feed,
            "",
            "net.fetch https://feed.example",
            "Add `net.websocket wss://feed.example`",
        ),
        (
            "ws://feed.example",
            "",
            "net.websocket ws://feed.example",
            "needs wss://",
        ),
        (
            feed,
            secret,
            grant,
            "cannot fill the kept secret `feed.key`",
        ),
    ] {
        for run in check(url, header, grant) {
            assert_eq!(run["exit_code"], 1, "{run}");
            assert!(run["findings"].to_string().contains(why), "{run}");
        }
    }
}

#[test]
fn an_event_stream_needs_a_standalone_app_without_a_sign_in_or_a_world() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let source = r#"source updates() -> string:
  url "https://example.test/updates"
component App:
  resource value = updates() as shape string else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    text `${count} ${value}`
"#;
    fs::write(dir.join("app.contract"), source).unwrap();
    let write = |key: &str, value: serde_json::Value| {
        let mut manifest = serde_json::json!({
            "app": {"id": "dev.exact.live", "name": "Live"},
            "event_streams": {"value": {"on_event": "record"}}
        });
        if !key.is_empty() {
            manifest[key] = value;
        }
        fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    };
    write("", serde_json::Value::Null);
    for command in [
        "check ios",
        "check macos",
        "build ios --plan --sdk simulator",
    ] {
        let run = mobile(dir, command, false);
        assert_eq!(run["exit_code"], 0, "{command}: {run}");
    }
    let refused = |command: &str, why: &str| {
        let run = mobile(dir, command, false);
        assert_eq!(run["exit_code"], 1, "{command}: {run}");
        assert!(
            run["findings"].to_string().contains(why),
            "{command}: {run}"
        );
    };
    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    for verb in ["check", "build"] {
        let command = format!("{verb} ios --host-pack pack --sdk simulator");
        refused(&command, "event_streams needs a standalone iOS");
    }
    let notes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes/release/app.json");
    let notes: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(notes).unwrap()).unwrap();
    for (key, value) in [
        ("auth", notes["auth"].clone()),
        (
            "worlds",
            serde_json::json!({"world": "exact-game-plant-life"}),
        ),
    ] {
        write(key, value);
        for host in ["ios", "macos"] {
            refused(
                &format!("check {host}"),
                "event_streams needs a standalone app",
            );
        }
    }
}

#[test]
fn a_module_launch_links_with_the_sdk_unless_it_needs_background_tasks() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apple/tool/tests/fixtures");
    let probe = fixtures.join("track-probe");
    let sleep = fixtures.join("sleep-probe");
    for sdk in ["simulator", "device --unsigned"] {
        let build = mobile(&sleep, &format!("build ios --plan --sdk {sdk}"), false);
        assert_eq!(build["result"]["state"], "prepared", "{build}");
    }
    for app in [&sleep, &probe] {
        let checked = mobile(app, "check ios --sdk device", false);
        assert_eq!(checked["exit_code"], 0, "{checked}");
    }
    let pack = TempDir::new().unwrap();
    make_host_pack(pack.path(), SdkTarget::Simulator);
    let args = format!(
        "build ios --plan --host-pack {} --sdk simulator",
        pack.path().display()
    );
    let packed = mobile(&probe, &args, false);
    assert_eq!(packed["result"]["module_link"], true, "{packed}");
    let spotlight = mobile(
        &fixtures.join("spotlight"),
        &args.replace(" --plan", ""),
        false,
    );
    assert_eq!(spotlight["exit_code"], 1, "{spotlight}");
    let message = spotlight["findings"][0]["message"].as_str().unwrap();
    assert!(
        message.contains("app.spotlight needs a standalone iOS"),
        "{message}"
    );
}

#[test]
fn a_short_health_purpose_warns_in_the_check_and_the_build() {
    let probe =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../apple/tool/tests/fixtures/sleep-probe");
    let field = "apple.permissions.NSHealthShareUsageDescription";
    for (purpose, warns) in [("Shows sleep.", true), ("Shows how long you slept.", false)] {
        let app = TempDir::new().unwrap();
        fs::create_dir_all(app.path().join("modules/sleep/ios")).unwrap();
        for file in [
            "app.contract",
            "app.ts",
            "modules/sleep/module.contract",
            "modules/sleep/ios/Sleep.swift",
        ] {
            fs::copy(probe.join(file), app.path().join(file)).unwrap();
        }
        let manifest = fs::read(probe.join("app.json")).unwrap();
        let mut manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        manifest["apple"]["permissions"]["NSHealthShareUsageDescription"] = purpose.into();
        fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
        for command in ["check ios", "build ios --plan --sdk simulator"] {
            let out = mobile(app.path(), command, false);
            assert_eq!(out["exit_code"], 0, "{command}: {out}");
            let findings = out["findings"].as_array().unwrap();
            let warned: Vec<_> = findings.iter().filter(|f| f["actual"] == field).collect();
            assert_eq!(warned.len(), usize::from(warns), "{command}: {out}");
            for warning in warned {
                assert_eq!(warning["id"], "check.warning");
                assert!(warning["message"]
                    .as_str()
                    .unwrap()
                    .contains("full sentence"));
            }
        }
    }
}

#[test]
fn sleep_probe_confirms_a_silent_access_request() {
    let probe =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../apple/tool/tests/fixtures/sleep-probe");
    let run = exact_cli::run(&["test", "--target", "ios"].map(String::from), &probe);
    assert_eq!(run.exit_code, 0, "{:?}", run.findings);
    assert_eq!(run.result["tests"].as_array().unwrap().len(), 1);
}

#[test]
fn an_app_with_its_own_widget_bundle_needs_a_standalone_ios_link() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apple/tool/tests/fixtures");
    let shelf = fixtures.join("widget-bundle");
    let expected = serde_json::json!({
        "org.example.shelf": ["group.org.example.shelf"],
        "org.example.shelf.widgets": ["group.org.example.shelf"]
    });
    let checked = mobile(&shelf, "check ios", false);
    assert_eq!(checked["result"]["app_groups"], expected, "{checked}");
    for sdk in ["simulator", "device --unsigned"] {
        let build = mobile(&shelf, &format!("build ios --plan --sdk {sdk}"), false);
        assert_eq!(build["result"]["app_groups"], expected, "{build}");
        assert_eq!(build["result"]["state"], "prepared", "{build}");
    }
    let pack = TempDir::new().unwrap();
    make_host_pack(pack.path(), SdkTarget::Simulator);
    let args = format!(
        "build ios --host-pack {} --sdk simulator",
        pack.path().display()
    );
    let packed = mobile(&shelf, &args, false);
    let message = packed["findings"][0]["message"].as_str().unwrap();
    let expected = "host.ios.widgetBundle needs a standalone iOS";
    assert!(message.contains(expected), "{message}");
    #[cfg(not(windows))]
    {
        let signed = mobile(
            &shelf,
            "build ios --sign-identity me --provisioning-profile app --provisioning-profile widgets",
            false,
        );
        let why = signed["findings"][0]["message"].as_str().unwrap();
        assert!(
            why.contains("--sdk device --sign-identity") && why.contains("--provisioning-profile"),
            "{why}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn signed_extensions_check_the_destination_and_profiles_before_building_providers() {
    let shelf =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../apple/tool/tests/fixtures/widget-bundle");
    let dir = TempDir::new().unwrap();
    let app = dir.path().join("app");
    exact_session::copy_app(&shelf, &app).unwrap();
    let parent = dir.path().join("new");
    let mut args = "build ios --sdk device --sign-identity me --provisioning-profile app --provisioning-profile widgets --out"
        .split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    args.push(parent.join("signed").display().to_string());
    let refused = exact_cli::run(&args, &app);
    let why = &refused.findings[0].message;
    assert!(why.contains("profile file"), "{why}");
    assert!(
        !parent.exists(),
        "created the output parent before checking the profiles"
    );
    assert!(!app.join(".exact/build/ios/work").exists());
}

#[test]
fn a_text_share_needs_a_standalone_ios_link_and_a_readable_parameter() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let source = dir.join("app.contract");
    let original = r#"routes nav:
  home "/"
  share "/share"
  box "/box/:id" render=build pages=["saved"]
  notfound
component App:
  view:
    main:
      text searchParam(top(nav), "score")
"#;
    fs::write(&source, original).unwrap();
    let mut manifest = serde_json::json!({
        "app": {"id": "org.example.league", "name": "League"},
        "share_target": {"action": "/share", "method": "GET", "params": {"text": "score"}}
    });
    let run = |cmd: &str| {
        let args = cmd
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>();
        exact_cli::run(&args, dir)
    };
    let refuses = |cmd: &str, remedy: &str| {
        let out = run(cmd);
        assert!(
            out.findings
                .iter()
                .any(|f| f.message.contains("share_target") && f.message.contains(remedy)),
            "{cmd}: {:?}",
            out.findings
        );
    };
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let cmd = "build ios --plan --sdk simulator";
    let out = run(cmd);
    assert_eq!(
        out.result["build_mode"], "local-xcode",
        "{:?}",
        out.findings
    );
    let release = run("build ios --release --unsigned --plan");
    assert!(release.result["entitlements"]
        .as_str()
        .unwrap()
        .contains("<string>group.org.example.league.share</string>"));
    refuses("check ios --host-pack pack", "standalone");
    for host in ["android", "macos", "windows", "linux"] {
        refuses(&format!("check {host}"), "Remove");
        refuses(&format!("build {host} --plan"), "Remove");
    }
    for profile in ["app-store", "app-drop"] {
        let release = run(&format!("build ios --release --profile {profile} --plan"));
        assert_eq!(release.result["state"], "blocked", "{:?}", release.findings);
        assert_eq!(release.result["profile"], profile);
    }
    assert!(run("check --strict").findings.is_empty());
    assert!(
        exact_apple_tool::build::resident::Resident::preflight("share", dir)
            .unwrap_err()
            .to_string()
            .contains("share_target")
    );
    let mut claimed = manifest.clone();
    claimed["share_target"]["claim"] = "acknowledged".into();
    fs::write(dir.join("app.json"), claimed.to_string()).unwrap();
    for host in ["android", "macos", "windows", "linux", "web"] {
        refuses(&format!("check {host}"), "share_target.claim");
    }
    for command in ["check", "check ios", cmd] {
        refuses(command, "shareId");
    }
    fs::write(
        &source,
        format!("{original}      text searchParam(top(nav), \"shareId\")\n"),
    )
    .unwrap();
    refuses("check ios", "Swift");
    claimed["share_target"]["params"]["text"] = "shareId".into();
    fs::write(dir.join("app.json"), claimed.to_string()).unwrap();
    refuses("check ios", "reserved");
    claimed["share_target"]["params"]["text"] = "score".into();
    claimed["share_target"]["handle"] = "submitShared".into();
    fs::write(dir.join("app.json"), claimed.to_string()).unwrap();
    refuses(cmd, "share_target.handle");
    fs::write(&source, original).unwrap();

    let mut handled = manifest.clone();
    handled["share_target"]["handle"] = "submitShared".into();
    fs::write(dir.join("app.json"), handled.to_string()).unwrap();
    for command in ["check", "check --strict", "check ios", cmd, "check web"] {
        refuses(command, "share_target.handle");
    }
    refuses("build web", "share_target.handle");
    for host in ["android", "macos", "windows", "linux"] {
        refuses(&format!("check {host}"), "share_target.handle");
        refuses(&format!("build {host} --plan"), "share_target.handle");
    }
    fs::write(
        dir.join("share.ts"),
        "export function submitShared() {return false}",
    )
    .unwrap();
    assert_eq!(run(cmd).result["build_mode"], "local-xcode");
    refuses("check ios", "share.ts");
    refuses("check --strict", "share.ts");
    #[cfg(target_os = "macos")]
    {
        let refused = run("build ios --sdk device --sign-identity me --provisioning-profile app --provisioning-profile share --out .exact/build/ios/device/sub");
        let why = &refused.findings[0].message;
        assert!(why.contains("--out"), "{why}");
        assert!(!dir.join(".exact/build/ios/device").exists());
    }
    manifest["worlds"] = serde_json::json!({"world": "exact-game-plant-life"});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for command in ["check ios", cmd] {
        refuses(command, "worlds");
    }
    manifest.as_object_mut().unwrap().remove("worlds");
    fs::create_dir(dir.join("data")).unwrap();
    fs::write(dir.join("data/Cargo.toml"), "").unwrap();
    fs::write(
        &source,
        format!("{original}      canvas surface=rectangle(2) width=12 height=12\n"),
    )
    .unwrap();
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for command in ["check ios", cmd] {
        refuses(command, "Canvas");
    }
    fs::write(source, original).unwrap();
    manifest["share_target"]["params"]["text"] = "unread".into();
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for command in ["check ios", cmd] {
        refuses(command, "searchParam");
    }
    manifest["share_target"] =
        serde_json::json!({"action": "/box/missing", "params": {"text": "score"}});
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    refuses("check ios", "action");
}

#[test]
fn a_macos_app_that_keeps_secrets_needs_an_identity() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    fs::write(
        dir.join("app.contract"),
        "component App:\n  resource kept = load() as shape string else empty()\n  view:\n    text kept\n",
    )
    .unwrap();
    let module = r#"import { read } from "exact:secrets"
export const grants = "secret.keep totp.entries"
export async function load(): Promise<string> { return (await read("totp.entries")) ?? "" }
"#;
    fs::write(dir.join("app.ts"), module).unwrap();
    // macOS makes up an identifier from the folder name, which another app can share.
    for command in ["check macos", "build macos --plan"] {
        let refused = mobile(dir, command, false);
        assert_eq!(refused["exit_code"], 1, "{command}: {refused}");
        let message = refused["findings"][0]["message"].as_str().unwrap();
        assert!(
            message.contains("because macOS keeps each secret"),
            "{command}: {message}"
        );
    }
    let manifest = r#"{"app": {"id": "org.example.vault", "name": "Vault"}}"#;
    fs::write(dir.join("app.json"), manifest).unwrap();
    // The check goes on to compile `app.ts`, which this test gives no tools for.
    let checked = mobile(dir, "check macos", false);
    let findings = checked["findings"].as_array().unwrap();
    assert!(
        findings
            .iter()
            .all(|f| !f["message"].as_str().unwrap().contains("app identity")),
        "{checked}"
    );
}

#[test]
fn an_app_that_keeps_secrets_needs_a_standalone_ios_link() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    fs::write(
        dir.join("app.contract"),
        "component App:\n  resource kept = load() as shape string else empty()\n  view:\n    text kept\n",
    )
    .unwrap();
    let module = |import: &str| {
        let text =
            format!("{import}\nexport async function load(): Promise<string> {{ return \"\" }}\n");
        fs::write(dir.join("app.ts"), text).unwrap();
    };
    let keep = r#"import { read } from "exact:secrets"
export const grants = "secret.keep totp.entries"
void read"#;
    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    module(keep);
    // Two apps without an identity would share one Keychain service.
    for command in [
        "check ios",
        "build ios --sdk simulator --plan",
        "build ios --sdk simulator",
        "build ios --release --unsigned --plan",
    ] {
        let refused = mobile(dir, command, false);
        assert_eq!(refused["exit_code"], 1, "{command}: {refused}");
        let message = refused["findings"][0]["message"].as_str().unwrap();
        let line = r#"`{ "app": { "id": "com.example.app""#;
        assert!(message.contains(line), "{command}: {message}");
    }
    let manifest = r#"{"app": {"id": "org.example.vault", "name": "Vault"}}"#;
    fs::write(dir.join("app.json"), manifest).unwrap();
    for sdk in ["simulator", "device --unsigned"] {
        let checked = mobile(dir, &format!("check ios --sdk {sdk}"), false);
        assert_eq!(checked["exit_code"], 0, "{checked}");
        let build = mobile(dir, &format!("build ios --plan --sdk {sdk}"), false);
        assert_eq!(build["exit_code"], 0, "{build}");
        assert_eq!(build["result"]["build_mode"], "local-xcode");
    }
    // This fixture has no TypeScript tools. The link needs them before it can derive the grants.
    check_source_signing(dir, "contract-ts-tools-missing");
    let expected = "exact:secrets needs a standalone iOS";
    for command in [
        "check ios --host-pack pack --sdk simulator",
        "check ios --profile app-drop",
        "check ios --profile app-store",
        "build ios --host-pack pack --sdk simulator",
        "build ios --host-pack pack --sdk simulator --plan",
        "build ios --allow-unpinned-host-pack --sdk simulator",
        "build ios --profile app-drop --sdk device --unsigned",
    ] {
        let refused = mobile(dir, command, false);
        assert_eq!(refused["exit_code"], 1, "{command}: {refused}");
        let message = refused["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains(expected), "{command}: {message}");
    }
    let installed = Command::new(exact_bin())
        .current_dir(dir)
        .env("EXACT_TOOLCHAIN_ROOT", dir)
        .args(["check", "ios", "--json"])
        .output()
        .unwrap();
    let refused: serde_json::Value = serde_json::from_slice(&installed.stdout).unwrap();
    let message = refused["findings"][0]["message"].as_str().unwrap();
    assert!(message.contains(expected), "{refused}");
    // A device build has to say who signs it, and the check says so too.
    for verb in ["check", "build"] {
        let refused = mobile(dir, &format!("{verb} ios --sdk device"), false);
        let message = refused["findings"][0]["message"].as_str().unwrap();
        assert!(message.contains("--unsigned"), "{verb}: {refused}");
    }
    let group = |release: &serde_json::Value| {
        let signed = release["result"]["entitlements"].as_str().unwrap();
        signed.contains("<key>keychain-access-groups</key>")
            && signed.contains("$(AppIdentifierPrefix)org.example.vault")
    };
    let plan = "build ios --release --unsigned --plan";
    let release = mobile(dir, plan, false);
    assert!(group(&release), "{release}");
    module("");
    let release = mobile(dir, plan, false);
    let signed = release["result"]["entitlements"].as_str().unwrap();
    assert!(!signed.contains("keychain-access-groups"), "{release}");
}

#[test]
fn a_precompiled_module_is_held_to_its_grants_before_the_link() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let manifest = serde_json::json!({
        "app": {"id": "org.example.vault", "name": "Vault"},
        "auth": {
            "kind": "oauth2-pkce", "issuer": "https://id.example.test",
            "authorizationEndpoint": "https://id.example.test/authorize",
            "tokenEndpoint": "https://id.example.test/token", "clientId": "vault",
            "scopes": ["openid"], "callback": "org.example.vault:/oauth", "secret": "auth.session"
        }
    });
    let source = "component App:\n  resource kept = load() as shape string else empty()\n  view:\n    text kept\n";
    fs::write(dir.join("app.contract"), source).unwrap();
    let commands = [
        "check ios",
        "check ios --release",
        "build ios --sdk simulator --plan",
        "build ios --release --unsigned --plan",
    ];
    for (grant, reason) in [
        ("secret.keep totp.entries", None),
        (
            "secret.keep auth.session",
            Some("reserved by app.json auth.secret"),
        ),
        ("secret.keep totp.entries user-presence", None),
        (
            "secret.keep totp.entries user-presence optional",
            Some("`optional` in the `user-presence` policy of `totp.entries`"),
        ),
        ("secret.hold totp.entries", Some("held for one launch")),
    ] {
        let mut app = manifest.clone();
        if !grant.ends_with("auth.session") {
            app.as_object_mut().unwrap().remove("auth");
        }
        fs::write(dir.join("app.json"), app.to_string()).unwrap();
        let code = "export function load() { return ''; }";
        let module = exact_js_ibex_compile::compile_module("app.bundle.mjs", code).unwrap();
        let bytes = module.with_secret_grants(&[grant.to_owned()]).bytes;
        fs::write(dir.join("app.ibc"), bytes).unwrap();
        for command in commands {
            let out = mobile(dir, command, false);
            let message = out["findings"][0]["message"].as_str().unwrap_or_default();
            if reason.is_some() && command.contains("--release") {
                assert!(message.contains("app.ibc"), "{command}: {out}");
                assert!(out["findings"][0]["range"].is_null(), "{command}: {out}");
            }
            match reason {
                None => assert_eq!(out["exit_code"], 0, "{command}: {out}"),
                Some(reason) => assert!(
                    out["exit_code"] == 1 && message.contains(reason),
                    "{command}, {grant}: {out}"
                ),
            }
        }
    }
}

/// A missing profile stops signing. A missing SDK stops the other links before compilation.
#[cfg(target_os = "macos")]
#[test]
fn a_build_from_a_checkout_links_an_app_that_no_prebuilt_host_holds() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    fs::create_dir_all(app.path().join("assets")).unwrap();
    fs::write(app.path().join("assets/a.m4a"), "sound").unwrap();
    let source = "component App:\n  view:\n    audio \"assets/a.m4a\" paused=true\n";
    fs::write(app.path().join("app.contract"), source).unwrap();
    let run = |args: &[&str]| {
        let mut command = Command::new(exact_bin());
        if !args.contains(&"--sign-identity") {
            command.env("DEVELOPER_DIR", app.path());
        }
        let output = command
            .current_dir(app.path())
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .args(["build", "ios", "--json"])
            .args(args)
            .output()
            .unwrap();
        let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        envelope["findings"][0].clone()
    };
    for sdk in [&["--sdk", "device"][..], &[]] {
        let unsigned = run(&[sdk, &["--unsigned"]].concat());
        assert!(
            unsigned["message"]
                .as_str()
                .unwrap()
                .contains("--sdk iphoneos"),
            "{sdk:?}: {unsigned}"
        );
        let signed = run(&[
            sdk,
            &["--sign-identity", "me", "--provisioning-profile", "missing"],
        ]
        .concat());
        assert!(
            signed["message"].as_str().unwrap().contains("profile file"),
            "{sdk:?}: {signed}"
        );
    }
    let sim = run(&["--sdk", "simulator"]);
    assert!(
        sim["message"]
            .as_str()
            .unwrap()
            .contains("--sdk iphonesimulator"),
        "{sim}"
    );
    for args in [
        &["--profile", "app-drop", "--unsigned"][..],
        &["--sdk", "simulator", "--host-pack", "missing"],
    ] {
        let finding = run(args);
        assert_eq!(finding["id"], "build.stamp-refused", "{args:?}: {finding}");
    }
}

#[test]
fn a_host_pack_that_cannot_hold_an_app_names_the_whole_build() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    make_app(dir);
    make_host_pack(&dir.join("pack"), SdkTarget::Device);
    make_host_pack(&dir.join("sim"), SdkTarget::Simulator);
    let held = mobile(dir, "check ios --host-pack pack", false);
    assert_eq!(held["findings"], serde_json::json!([]), "{held}");

    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::write(dir.join("assets/a.m4a"), "sound").unwrap();
    let source = "component App:\n  view:\n    column:\n      text \"Tape\"\n      audio \"assets/a.m4a\" paused=true\n";
    fs::write(dir.join("app.contract"), source).unwrap();
    // An app that uses no host pack is not told of one.
    let alone = mobile(dir, "check ios", false);
    assert_eq!(alone["findings"], serde_json::json!([]), "{alone}");
    let missing = mobile(dir, "check ios --host-pack missing", false);
    assert_eq!(missing["findings"][0]["id"], "check.finding", "{missing}");
    let device = ["python3", "-B", "toolchain/mobile_worker.py", "ios-payload"];
    // Only a checkout on a Mac can link the app, and its own CLI does so without building a tool.
    let simulator = match cfg!(target_os = "macos") {
        true => ["exact", "build", "ios", "--sdk"],
        false => ["cargo", "run", "--locked", "-p"],
    };
    for (command, whole) in [
        ("check ios --host-pack pack", device),
        ("check ios --host-pack sim --sdk simulator", simulator),
        #[cfg(not(windows))]
        (
            "build ios --profile app-drop --unsigned --host-pack pack",
            device,
        ),
    ] {
        let refused = mobile(dir, command, false);
        assert_eq!(refused["exit_code"], 1, "{command}: {refused}");
        let finding = &refused["findings"][0];
        let message = finding["message"].as_str().unwrap();
        assert!(message.contains("audio"), "{command}: {message}");
        let argv = finding["fixes"][0]["action"]["argv"].as_array().unwrap();
        assert_eq!(argv[..4], whole, "{command}");
    }
}

#[test]
fn a_swift_provider_beside_a_rust_drawing_needs_a_standalone_link() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    fs::create_dir_all(dir.join("modules/ping/ios")).unwrap();
    fs::write(dir.join("modules/ping/ios/Ping.swift"), "").unwrap();
    fs::write(
        dir.join("modules/ping/module.contract"),
        "module:\n  read ping() -> string\n",
    )
    .unwrap();
    let manifest = serde_json::json!({
        "app": {"id": "dev.exact.meter", "name": "Meter"},
        "packages": ["local/ping"],
        "surfaces": {"meter": "meter_view::Meter"}
    });
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    fs::write(
        dir.join("app.contract"),
        r#"use ping from "local/ping"
component App:
  resource answer = ping() as shape string
  view:
    column:
      canvas surface=meter() width=40 height=32
      text answer
"#,
    )
    .unwrap();
    check_source_signing(dir, "profile file");
    for command in [
        "build ios --plan --sdk simulator --host-pack pack",
        "check ios --sdk simulator --host-pack pack",
        "build ios --sdk simulator --host-pack pack",
    ] {
        let plan = mobile(dir, command, false);
        assert_eq!(plan["exit_code"], 1, "{plan}");
        let why = plan["findings"][0]["message"].as_str().unwrap();
        assert!(
            why.contains("standalone iOS")
                && why.contains("Swift")
                && why.contains("surfaces")
                && why.contains("--sdk device --unsigned")
                && why.contains("--sign-identity"),
            "{why}"
        );
    }
}

#[test]
fn account_streams_require_both_auth_and_an_account_partition() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let source = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
source updates() -> string:
  url "https://example.test/updates"
component App:
  resource value = updates() as shape string else empty()
  state count = 0
  action record:
    count = count + 1
  view:
    column:
      text `${count} ${value}`
      list virtualized=true height=384 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.id
"#;
    fs::write(dir.join("app.contract"), source).unwrap();

    let notes: serde_json::Value =
        serde_json::from_str(include_str!("../../../apps/notes/release/app.json")).unwrap();
    for auth in [serde_json::Value::Null, notes["auth"].clone()] {
        let manifest = serde_json::json!({
            "app": {"id": "dev.exact.live", "name": "Live"},
            "auth": auth,
            "event_streams": {"value": {"on_event": "record"}}
        });
        fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
        for (command, why) in [
            ("check ios", "requires an account partition"),
            (
                "build ios --plan --sdk simulator",
                "requires an account partition",
            ),
            ("check macos", "event_streams needs"),
            ("build macos --plan", "event_streams needs"),
        ] {
            let run = mobile(dir, command, false);
            let why = if auth.is_null() {
                "auth must be an object"
            } else {
                why
            };
            assert_eq!(run["exit_code"], 1, "{command}: {run}");
            assert!(
                run["findings"].to_string().contains(why),
                "{command}: {run}"
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_data_drawer_plans_a_local_link_without_running_cargo() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let fixture = exact_apple_tool::root().join("apple/tool/tests/canvas/workspace");
    for name in ["app.contract", "app.json"] {
        fs::copy(fixture.join(name), dir.join(name)).unwrap();
    }
    fs::create_dir(dir.join("data")).unwrap();
    fs::copy(fixture.join("data/Cargo.toml"), dir.join("data/Cargo.toml")).unwrap();
    let plan = |args: &[&str]| {
        let output = Command::new(exact_bin())
            .current_dir(dir)
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .env_remove("EXACT_REMOTE_IOS_HOST")
            .env("DEVELOPER_DIR", dir)
            .env("PATH", "")
            .args(["build", "ios", "--sdk", "simulator", "--plan", "--json"])
            .args(args)
            .output()
            .unwrap();
        let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{response}");
        assert!(!dir.join(".exact").exists());
        response["result"].clone()
    };
    let needs_drawer = |result: serde_json::Value| {
        let reasons = result["native_reasons"].as_array().unwrap();
        assert!(reasons.iter().any(|r| r["kind"] == "canvas_surface"));
    };
    needs_drawer(plan(&[]));
    fs::create_dir_all(dir.join("Platforms/iPhoneOS.platform/Developer/SDKs/iPhoneOS.sdk"))
        .unwrap();
    let ready = plan(&[]);
    assert_eq!(ready["state"], "prepared", "{ready}");
    assert_eq!(ready["build_mode"], "local-xcode");
    assert_eq!(ready["stampable"], false);

    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    needs_drawer(plan(&["--host-pack", "pack"]));
}

fn shortcut_app(dir: &Path, mode: &str) -> serde_json::Value {
    fs::write(
        dir.join("app.contract"),
        r#"routes nav:
  home "/"
  review "/review"

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      text "Cards"
"#,
    )
    .unwrap();
    serde_json::json!({
        "app":{"id":"org.example.cards","name":"Cards"},
        "shortcuts":[{"name":"Review","url":"/review"}],
        "host":{"ios":{"minimumOS":"18.0"}},
        "frame_health":{"mode":mode}
    })
}

#[test]
fn ios_plans_include_manifest_shortcuts() {
    let app = TempDir::new().unwrap();
    for mode in ["off", "core"] {
        let doc = shortcut_app(app.path(), mode);
        fs::write(app.path().join("app.json"), doc.to_string()).unwrap();
        let plan = mobile(app.path(), "build ios --plan --sdk simulator", false);
        assert_eq!(
            plan["result"]["info_plist"]["UIApplicationShortcutItems"][0]
                ["UIApplicationShortcutItemTitle"],
            "Review",
            "{plan}"
        );
    }
}

#[test]
fn ios_refuses_to_append_shortcuts_to_a_non_array() {
    let app = TempDir::new().unwrap();
    let mut manifest = shortcut_app(app.path(), "off");
    manifest["host"]["ios"]["infoPlist"] = serde_json::json!({"UIApplicationShortcutItems":"bad"});
    fs::write(app.path().join("app.json"), manifest.to_string()).unwrap();
    for cmd in ["check ios", "build ios --plan"] {
        let result = mobile(app.path(), cmd, false);
        assert_ne!(result["exit_code"], 0, "{result}");
        assert!(
            result["findings"]
                .to_string()
                .contains("Use an array for host.ios.infoPlist.UIApplicationShortcutItems"),
            "{result}"
        );
    }
}

#[test]
fn frame_counts_ship_and_name_the_systems_that_answer_zero() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    frame_health_app(dir, "off");
    fs::write(
        dir.join("app.contract"),
        r#"type Frames = { updates: number, late: number }
component App:
  resource frames = exactFrames() as shape Frames
  action read:
    refresh frames
  view:
    button `${frames.late} of ${frames.updates}` press=read
"#,
    )
    .unwrap();
    for host in ["ios", "android", "macos", "web", "windows", "linux"] {
        let mut args = vec!["check", host];
        if host == "ios" {
            args.extend(["--release", "--profile", "app-store"]);
        }
        let out = exact_cli::run(&args.into_iter().map(String::from).collect::<Vec<_>>(), dir);
        let notes = out
            .findings
            .iter()
            .filter(|f| f.message.contains("exactFrames()"))
            .collect::<Vec<_>>();
        assert_eq!(notes.len(), 1, "{host}: {:?}", out.findings);
        assert!(
            notes[0].message.contains("0") && notes[0].id == "check.warning",
            "{host}: {:?}",
            out.findings
        );
        assert!(
            out.findings
                .iter()
                .all(|f| f.severity != exact_diag::Severity::Error),
            "{host}: {:?}",
            out.findings
        );
    }
    make_host_pack(&dir.join("pack"), SdkTarget::Simulator);
    let check = mobile(dir, "check ios --host-pack pack --sdk simulator", false);
    assert_eq!(check["exit_code"], 1, "{check}");
    let findings = check["findings"].as_array().unwrap();
    let error = findings.iter().find(|f| f["severity"] == "error").unwrap();
    assert_eq!(
        error["message"],
        "`exactFrames()` needs a window counter. Build from source without a host pack."
    );
    let plan = mobile(
        dir,
        "build ios --plan --host-pack pack --sdk simulator",
        false,
    );
    assert_eq!(plan["result"]["stampable"], false, "{plan}");
    assert_eq!(
        plan["result"]["native_reasons"][0]["detail"],
        "Build from source to link the window counter for `exactFrames()`."
    );
    let source = fs::read_to_string(dir.join("app.contract")).unwrap();
    let remote = source.replace(
        "component App:",
        r#"source title() -> string:
  url "https://read.example/title"
component App:
  resource name = title()"#,
    );
    fs::write(dir.join("app.contract"), remote).unwrap();
    for host in ["linux", "web"] {
        let args = ["check", host, "--strict"].map(String::from);
        let out = exact_cli::run(&args, dir);
        assert!(out.findings.is_empty(), "{host}: {:?}", out.findings);
    }
}

#[test]
fn compiled_extensions_require_a_standalone_build_and_the_selected_product() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    fs::write(
        dir.join("app.contract"),
        "component App:\n  view:\n    text \"Editor\"\n",
    )
    .unwrap();
    let mut manifest = serde_json::json!({
        "app":{"name":"Editor","id":"org.example.editor"},
        "host":{"ios":{"extensions":[{"simulator":"sim/Keyboard.appex","device":"ios/Keyboard.appex"}]}}
    });
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for (args, why) in [
        ("check ios", "sim/Keyboard.appex"),
        (
            "build ios --sdk device --sign-identity me --provisioning-profile app",
            "ios/Keyboard.appex",
        ),
        ("build ios --sdk device", "For a standalone build use"),
        (
            "build ios --sdk simulator --unsigned --plan",
            "For a standalone build use",
        ),
        ("build ios --unsigned --plan", "For a standalone build use"),
        (
            "check ios --release --profile app-store",
            "host.ios.extensions needs a standalone iOS build with the direct profile",
        ),
        (
            "build ios --release --profile app-store --plan",
            "host.ios.extensions needs a standalone iOS build with the direct profile",
        ),
        (
            "build ios --sdk device --unsigned --plan",
            "ios/Keyboard.appex",
        ),
        (
            "build ios --host-pack pack --plan",
            "host.ios.extensions needs a standalone",
        ),
    ] {
        let result = mobile(dir, args, false);
        assert_eq!(result["exit_code"], 1, "{result}");
        assert!(
            result["findings"][0]["message"]
                .as_str()
                .unwrap()
                .contains(why),
            "{result}"
        );
    }
    let product = dir.join("ios/Keyboard.appex");
    fs::create_dir_all(&product).unwrap();
    fs::write(
        product.join("Info.plist"),
        r#"<plist version="1.0"><dict>
        <key>CFBundleIdentifier</key><string>org.example.editor.keyboard</string>
        <key>CFBundleExecutable</key><string>Keyboard</string>
        <key>NSExtension</key><dict>
            <key>NSExtensionPointIdentifier</key><string>com.apple.keyboard-service</string>
        </dict>
    </dict></plist>"#,
    )
    .unwrap();
    let binary = product.join("Keyboard");
    fs::write(&binary, host_executable(SdkTarget::Device, false)).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o644)).unwrap();
        let result = mobile(dir, "check ios --sdk device", false);
        assert!(
            result["findings"][0]["message"]
                .as_str()
                .unwrap()
                .contains("execute permission"),
            "{result}"
        );
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
    }
    for args in [
        "check ios --sdk device --release",
        "build ios --sdk device --unsigned --release --plan",
    ] {
        let result = mobile(dir, args, false);
        assert_eq!(result["exit_code"], 0, "{args}: {result}");
    }
    manifest["host"]["ios"]["appGroups"] = serde_json::json!(["group.example.editor"]);
    manifest["host"]["ios"]["widgetBundle"] = "Widgets".into();
    fs::create_dir(dir.join("Widgets")).unwrap();
    fs::write(dir.join("Widgets/Editor.swift"), "import WidgetKit").unwrap();
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    for args in [
        "check ios --sdk device",
        "build ios --sdk device --unsigned --plan",
    ] {
        let result = mobile(dir, args, false);
        assert_eq!(
            result["result"]["app_groups"],
            serde_json::json!({
                "org.example.editor": ["group.example.editor"],
                "org.example.editor.widgets": ["group.example.editor"],
                "org.example.editor.keyboard": []
            }),
            "{args}: {result}"
        );
    }
    fs::write(
        dir.join("watch.contract"),
        "component Wrist\n  view\n    text \"Notes\"\n",
    )
    .unwrap();
    manifest["watch"] = serde_json::json!({
        "source":"watch.contract", "component":"Wrist", "bundleIdSuffix":"keyboard"
    });
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let result = mobile(dir, "build ios --sdk device --unsigned --plan", false);
    assert!(
        result["findings"][0]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("Another bundle uses org.example.editor.keyboard"),
        "{result}"
    );
    manifest.as_object_mut().unwrap().remove("watch");
    let first = "ios/Café.appex";
    let second = "other/Cafe\u{301}.appex";
    fs::rename(product, dir.join(first)).unwrap();
    fs::create_dir_all(dir.join(second)).unwrap();
    let entries = &mut manifest["host"]["ios"]["extensions"];
    entries[0]["device"] = serde_json::json!(first);
    entries
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"device":second,"simulator":"other/Keyboard.appex"}));
    fs::write(dir.join("app.json"), manifest.to_string()).unwrap();
    let result = mobile(dir, "check ios --sdk device", false);
    assert!(
        result["findings"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Another extension uses PlugIns/"),
        "{result}"
    );
}
