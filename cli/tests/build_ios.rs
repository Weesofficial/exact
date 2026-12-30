//! End-to-end CLI tests for `exact build ios [--plan] [--unsigned]` including
//! stdout envelope purity, stderr NDJSON step events, and zero-download `--plan`
//! (`LLP 1242` D3, D4, D6).

use exact_apple_stamp::host_manifest::{sha256_hex, HostPackManifest, HOST_MANIFEST_REL_PATH};
use exact_apple_stamp::SdkTarget;
use exact_toolchain_api::{Target, TARGET};
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

const COMMIT: &str = "cccccccccccccccccccccccccccccccccccccccc";

fn exact_bin() -> &'static str {
    env!("CARGO_BIN_EXE_exact")
}

fn make_app(dir: &Path) {
    make_app_with_domains(dir, &["applinks:example.org"]);
}

fn make_app_with_domains(dir: &Path, domains: &[&str]) {
    fs::write(
        dir.join("app.contract"),
        "component Hello\n  view\n    text \"Hello world\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("app.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "name": "Hello",
            "short_name": "Hello",
            "app": { "id": "com.exact.hello", "name": "Hello", "version": "1.2.0" },
            "host": { "ios": { "minimumOS": "17.0", "deviceFamily": ["iphone", "ipad"], "associatedDomains": domains } },
            "deploy": { "store": { "ios": "0" } }
        }))
        .unwrap(),
    )
    .unwrap();
}

/// The signer needs space for a load command before the first section and a
/// trailing `__LINKEDIT` segment for the signature.
fn macho_segment(
    name: &[u8],
    address: u64,
    offset: u64,
    filesize: u64,
    protection: u32,
    sections: u32,
) -> Vec<u8> {
    let mut segment = Vec::new();
    segment.extend(0x19u32.to_le_bytes());
    segment.extend((72 + 80 * sections).to_le_bytes());
    segment.extend(name);
    segment.resize(segment.len() + 16 - name.len(), 0);
    segment.extend(address.to_le_bytes());
    segment.extend(0x4000u64.to_le_bytes());
    segment.extend(offset.to_le_bytes());
    segment.extend(filesize.to_le_bytes());
    segment.extend(7u32.to_le_bytes());
    segment.extend(protection.to_le_bytes());
    segment.extend(sections.to_le_bytes());
    segment.extend(0u32.to_le_bytes());
    segment
}

fn host_executable(sdk: SdkTarget, signed: bool) -> Vec<u8> {
    const TEXT_OFFSET: usize = 512;
    const CODE: [u8; 4] = [0x1f, 0x20, 0x03, 0xd5];
    let code = CODE.len() * 16;
    let size = TEXT_OFFSET + code;
    let mut bytes = Vec::new();
    let platform = match sdk {
        SdkTarget::Device => 2,
        SdkTarget::Simulator => 7,
    };
    let mut commands = vec![0x32u32, 24, platform, 0, 0, 0];
    if signed {
        commands.extend([0x1d, 16, 0, 0]);
    }
    let size_of_commands = 224 + 4 * commands.len() as u32;
    for value in [
        0xfeedfacfu32,
        0x0100_000c,
        0,
        2,
        3 + u32::from(signed),
        size_of_commands,
        0,
        0,
    ] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(macho_segment(
        b"__TEXT",
        0x1_0000_0000,
        0,
        size as u64,
        5,
        1,
    ));
    bytes.extend(b"__text");
    bytes.resize(bytes.len() + 10, 0);
    bytes.extend(b"__TEXT");
    bytes.resize(bytes.len() + 10, 0);
    bytes.extend((0x1_0000_0000u64 + TEXT_OFFSET as u64).to_le_bytes());
    bytes.extend((code as u64).to_le_bytes());
    for value in [TEXT_OFFSET as u32, 2, 0, 0, 0x8000_0400, 0, 0, 0] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(macho_segment(
        b"__LINKEDIT",
        0x1_0000_4000,
        size as u64,
        0,
        1,
        0,
    ));
    bytes.extend(commands.into_iter().flat_map(u32::to_le_bytes));
    bytes.resize(TEXT_OFFSET, 0);
    for _ in 0..16 {
        bytes.extend(CODE);
    }
    bytes
}

fn make_host_pack(dir: &Path, sdk: SdkTarget) {
    let exec_bytes = host_executable(sdk, false);
    let mut manifest = HostPackManifest::default_for(sdk);
    manifest.commit = COMMIT.into();
    let template = &mut manifest.hosts[0];
    let bundle_dir = dir.join(&template.bundle_dir);
    fs::create_dir_all(&bundle_dir).unwrap();
    let exec_path = bundle_dir.join(&template.executable_name);
    fs::write(&exec_path, &exec_bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exec_path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    template.executable_sha256 = sha256_hex(&exec_bytes);
    template.host_bytes = exec_bytes.len() as u64;
    let path = dir.join(HOST_MANIFEST_REL_PATH);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
}

#[test]
fn build_ios_plan_classifies_in_process_without_download_or_checkout() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    let output = Command::new(exact_bin())
        .current_dir(app.path())
        .env_remove("EXACT_TOOLCHAIN_ROOT")
        .env_remove("EXACT_TOOLCHAIN_ORIGIN")
        .env_remove("EXACT_REMOTE_IOS_HOST")
        .args(["build", "ios", "--plan", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let env: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(env["verdict"], "pass");
    assert_eq!(env["result"]["flavor"], "development");
    assert_eq!(env["result"]["stampable"], true);
    assert_eq!(env["result"]["module_link"], false);
    let mode = match Target::parse(TARGET).unwrap() {
        Target::LinuxX64 | Target::MacArm64 => serde_json::json!("local-stamp"),
        Target::LinuxArm64 | Target::WindowsX64 | Target::WindowsArm64 => serde_json::Value::Null,
    };
    assert_eq!(env["result"].get("build_mode"), Some(&mode));
    assert_eq!(env["result"]["host"]["host_id"], "dev-device");
    assert_eq!(env["result"]["host"]["engine"], "core");
    assert!(env["result"]["entitlements"]
        .as_str()
        .unwrap()
        .contains("<key>get-task-allow</key>"));
}

#[test]
fn seeded_local_plan_requires_a_usable_host_template() {
    let app = TempDir::new().unwrap();
    let pack = TempDir::new().unwrap();
    make_app(app.path());
    make_host_pack(pack.path(), SdkTarget::Device);
    let plan = || {
        let output = Command::new(exact_bin())
            .current_dir(app.path())
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .args(["build", "ios", "--plan", "--json", "--host-pack"])
            .arg(pack.path())
            .output()
            .unwrap();
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let path = pack.path().join(HOST_MANIFEST_REL_PATH);
    let mut manifest: HostPackManifest = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let host = &mut manifest.hosts[0];
    let mut plain = host.clone();
    let mut bytes = host_executable(SdkTarget::Device, false);
    let section = 32 + 72; // mach_header_64 and segment_command_64
    bytes[section..section + 16].copy_from_slice(b"__entitlements\0\0");
    fs::write(pack.path().join(&host.bundle_dir).join("Hello"), &bytes).unwrap();
    host.executable_sha256 = sha256_hex(&bytes);
    plain.id = "clean".into();
    plain.bundle_dir = "apple/clean/Hello.app".into();
    let bundle = pack.path().join(&plain.bundle_dir);
    fs::create_dir_all(&bundle).unwrap();
    fs::write(
        bundle.join("Hello"),
        host_executable(SdkTarget::Device, false),
    )
    .unwrap();
    manifest.hosts.push(plain);
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert_eq!(plan()["result"]["host"]["host_id"], "clean");
    fs::write(bundle.join("hidden"), &bytes).unwrap();
    assert!(plan()["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("hidden"));
    assert!(!app.path().join(".exact/build").exists());
}

#[test]
fn build_ios_plan_identifies_an_invalid_toolchain_root() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    let output = Command::new(exact_bin())
        .current_dir(app.path())
        .env("EXACT_TOOLCHAIN_ROOT", app.path())
        .args(["build", "ios", "--plan", "--json"])
        .output()
        .unwrap();
    let env: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(3), "{env}");
    let finding = &env["findings"][0];
    assert_eq!(finding["id"], "build.host-unavailable");
    let message = finding["message"].as_str().unwrap();
    assert!(message.contains("manifest.json") && message.contains("unset EXACT_TOOLCHAIN_ROOT"));
}

#[cfg(target_os = "macos")]
#[test]
fn a_simulator_build_without_a_host_pack_names_dev_ios() {
    let app = tempfile::tempdir().unwrap();
    make_app(app.path());
    let refusal = |args: &[&str]| {
        let output = Command::new(exact_bin())
            .current_dir(app.path())
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .args(["build", "ios", "--json"])
            .args(args)
            .output()
            .unwrap();
        let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let finding = envelope["findings"][0].clone();
        assert_eq!(finding["id"], "build.stamp-refused", "{envelope}");
        finding
    };
    let dev = serde_json::json!(["exact", "dev", "ios"]);
    let simulator = refusal(&["--sdk", "simulator"]);
    assert_eq!(simulator["fixes"][0]["action"]["argv"], dev);
    assert!(simulator["message"]
        .as_str()
        .unwrap()
        .contains("exact dev ios"));
    // `exact dev ios` neither builds for a device nor repairs a pack that was named.
    for args in [
        ["--unsigned", "--sdk", "device"].as_slice(),
        &["--sdk", "simulator", "--host-pack", "missing"],
    ] {
        assert_ne!(refusal(args)["fixes"][0]["action"]["argv"], dev);
    }
}

#[test]
fn build_ios_unsigned_emits_pure_stdout_envelope_and_stderr_ndjson_events() {
    let app = TempDir::new().unwrap();
    let pack = TempDir::new().unwrap();
    let out = TempDir::new().unwrap();
    make_app(app.path());
    make_host_pack(pack.path(), SdkTarget::Device);

    let output = Command::new(exact_bin())
        .current_dir(app.path())
        .env("PATH", "")
        .env("EXACT_IOS_SIGNER", "missing-signer")
        .env_remove("EXACT_TOOLCHAIN_ROOT")
        .env_remove("EXACT_TOOLCHAIN_ORIGIN")
        .args([
            "build",
            "ios",
            "--unsigned",
            "--host-pack",
            pack.path().to_str().unwrap(),
            "--out",
            out.path().to_str().unwrap(),
            "--bundle-id",
            "com.example.stamped",
            "--version",
            "3.0.1",
            "--build-number",
            "99",
            "--json",
        ])
        .output()
        .unwrap();
    if cfg!(windows) {
        let env: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(env["findings"][0]["id"], "build.host-unavailable");
        assert!(env["findings"][0]["message"]
            .as_str()
            .unwrap()
            .contains("macOS with Xcode"));
        assert!(output.stderr.is_empty());
        assert!(std::fs::read_dir(out.path()).unwrap().next().is_none());
        return;
    }
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    // stdout MUST be strictly one valid JSON envelope.
    let env: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(env["verdict"], "pass");
    assert_eq!(env["result"]["signed"], false);
    assert_eq!(env["result"]["distributable"], false);
    assert_eq!(env["result"]["flavor"], "development");
    let bundle = Path::new(env["result"]["bundle"].as_str().unwrap());
    let executable = &HostPackManifest::default_for(SdkTarget::Device).hosts[0].executable_name;
    assert_eq!(
        fs::read(bundle.join(executable)).unwrap(),
        host_executable(SdkTarget::Device, false)
    );
    for name in [
        "entitlements.plist",
        "product.json",
        "embedded.mobileprovision",
    ] {
        assert!(!bundle.join(name).exists(), "{name}");
    }
    let product = fs::read(env["result"]["product_path"].as_str().unwrap()).unwrap();
    let product: serde_json::Value = serde_json::from_slice(&product).unwrap();
    assert_eq!(product["signed"], false);
    let inputs = &product["signing_inputs"];
    assert_eq!(inputs["nested_code"], serde_json::json!([]));
    assert!(inputs["entitlements"]
        .get("keychain-access-groups")
        .is_none());
    assert!(Path::new(env["result"]["entitlements_path"].as_str().unwrap()).is_file());
    assert!(Path::new(env["result"]["cohort_path"].as_str().unwrap()).is_file());
    assert!(Path::new(env["result"]["build_record_path"].as_str().unwrap()).is_file());

    let events = build_events(&output.stderr);
    assert!(
        events.len() >= 8,
        "expected >= 8 start/done build.step events, got {events:?}"
    );
    assert!(events.iter().any(|e| e["step"] == "bundle-assembly"
        && e["phase"] == "done"
        && e["elapsed_ms"].is_u64()));
}

fn build_events(stderr: &[u8]) -> Vec<serde_json::Value> {
    let stderr = std::str::from_utf8(stderr).unwrap();
    let events: Vec<serde_json::Value> = stderr
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid NDJSON event on stderr"))
        .collect();
    assert!(events.iter().all(|e| e["event"] == "build.step"));
    events
}

#[test]
fn build_ios_release_unsigned_is_always_refused() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    let output = Command::new(exact_bin())
        .current_dir(app.path())
        .args(["build", "ios", "--release", "--unsigned", "--json"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let env: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(env["verdict"], "findings");
    assert_eq!(
        env["findings"][0]["id"],
        "build.release-requires-catalogue-link"
    );
}

fn clipboard_app() -> TempDir {
    let app = TempDir::new().unwrap();
    let settings = serde_json::json!({
        "app": {"name":"Diary", "id":"org.example.diary", "version":"2.3.4", "buildNumber":"17"},
        "grants": ["clipboard.write"],
        "protocol_handlers": [{"protocol":"diary","url":"/open?source=%s"}],
        "host": {"ios": {"associatedDomains":["applinks:example.org"]}}
    });
    fs::write(app.path().join("app.json"), settings.to_string()).unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"routes nav:
  home "/"
  open "/open" ?source: string = ""
component App:
  action copy:
    copyText("Diary")
  view:
    button "Copy" press=copy
"#,
    )
    .unwrap();
    app
}

#[test]
fn seeded_clipboard_link_requires_the_grant_and_a_supported_plan() {
    let app = clipboard_app();
    let plan = |sdk| {
        let args = format!("build ios --sdk {sdk} --plan");
        mobile(app.path(), &args, false)["result"].take()
    };
    for sdk in ["simulator", "device"] {
        let result = plan(sdk);
        assert_eq!(result["stampable"], false);
        assert_eq!(result["module_link"], true, "{result}");
        assert_eq!(result["grants"], serde_json::json!(["clipboard.write"]));
    }
    let modules = app.path().join("modules");
    fs::create_dir_all(modules.join("undeclared")).unwrap();
    assert_eq!(plan("simulator")["module_link"], false);
    fs::remove_dir_all(modules).unwrap();
    let manifest = app.path().join("app.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    settings["grants"] = serde_json::json!([]);
    fs::write(manifest, settings.to_string()).unwrap();
    let refused = plan("simulator");
    assert_eq!(refused["module_link"], false);
    assert!(refused["native_reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason["kind"] == "clipboard_writer_invalid"));
}

#[test]
fn release_plan_derives_metadata_without_opening_a_development_pack() {
    let app = clipboard_app();
    let plan = |extra: &[&str]| {
        let output = Command::new(exact_bin())
            .current_dir(app.path())
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .args([
                "build",
                "ios",
                "--release",
                "--plan",
                "--json",
                "--host-pack",
                "missing",
            ])
            .args(extra)
            .output()
            .unwrap();
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let env = plan(&[]);
    assert_eq!(env["verdict"], "pass", "{env}");
    let result = &env["result"];
    assert_eq!(result["stampable"], false);
    assert_eq!(result["distributable"], false);
    assert_eq!(
        result["native_reasons"][0]["kind"],
        "release_requires_catalogue_link"
    );
    assert_eq!(result["native_reasons"].as_array().unwrap().len(), 1);
    assert_eq!(result["grants"], serde_json::json!(["clipboard.write"]));
    assert_eq!(result.get("host"), Some(&serde_json::Value::Null));
    assert_eq!(result.get("symbol_archive"), Some(&serde_json::Value::Null));
    let entitlements = result["entitlements"].as_str().unwrap();
    assert!(entitlements.contains("<string>applinks:example.org</string>"));
    assert!(!entitlements.contains("get-task-allow"));
    let invalid = plan(&["--version", "broken"]);
    assert_eq!(invalid["verdict"], "findings");
    assert!(invalid["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("CFBundleShortVersionString"));
}

fn mobile(app: &Path, args: &str, sdk: bool) -> serde_json::Value {
    mobile_with_text(app, args, sdk).0
}

fn mobile_with_text(app: &Path, args: &str, sdk: bool) -> (serde_json::Value, String) {
    let mut command = Command::new(exact_bin());
    command
        .current_dir(app)
        .env("HOME", app)
        .env("EXACT_TS_TOOLS_DIR", app)
        .env_remove("EXACT_TEST_ACTOR_START")
        .env("PATH", "")
        .env_remove("EXACT_TOOLCHAIN_ROOT")
        .env("EXACT_TOOLCHAIN_ORIGIN", "http://127.0.0.1:1")
        .env_remove("EXACT_REMOTE_IOS_HOST")
        .env_remove("ANDROID_SDK_ROOT")
        .env_remove("ANDROID_HOME")
        .args(args.split_whitespace());
    if sdk {
        command.env("ANDROID_HOME", app);
    }
    let plain = command.output().unwrap();
    let out = command.arg("--json").output().unwrap();
    assert_eq!(plain.status.code(), out.status.code());
    let env: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        out.status.code().unwrap(),
        env["exit_code"],
        "{args}: {env}"
    );
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&plain.stdout),
        String::from_utf8_lossy(&plain.stderr)
    );
    assert!(!text.contains("exact-symbols-"), "{text}");
    if env["result"]["state"] == "blocked" {
        assert!(text.contains("blocked"), "{text}");
    }
    assert_eq!(env["artifacts"], serde_json::json!([]), "{args}: {env}");
    assert!(!app.join(".exact").exists());
    assert!(!app.join("output").exists());
    (env, text)
}

#[cfg(windows)]
#[test]
fn windows_remote_ios_requires_a_worker() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    let run = |host: &str, args: &str| {
        let output = Command::new(exact_bin())
            .current_dir(app.path())
            .env("EXACT_REMOTE_IOS_HOST", host)
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .env("PATH", "")
            .args(args.split_whitespace())
            .arg("--json")
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["exit_code"], output.status.code().unwrap());
        assert_eq!(report["artifacts"], serde_json::json!([]));
        assert!(!app.path().join(".exact").exists());
        report
    };
    let host = "unprobed.invalid";
    let setup = run(host, "setup --check");
    assert_eq!(setup["result"]["targets"]["ios"]["ready"], false, "{setup}");
    assert!(run("  ", "build ios --plan")["result"]["build_mode"].is_null());
    let plan = run(host, "build ios --plan");
    assert_eq!(
        plan["result"]["blockers"][0],
        setup["result"]["targets"]["ios"]["remedy"]
    );
    assert_eq!(plan["result"]["build_mode"], "remote-prebuilt-ios-host");
    assert_eq!(plan["result"]["state"], "blocked");
    let signed = run(host, "build ios --sdk device --profile app-drop");
    assert_eq!(
        signed["findings"][0]["message"],
        plan["result"]["blockers"][0]
    );
    let inspect = "exact build ios --plan --json --sdk device --profile app-drop";
    assert_eq!(
        signed["findings"][0]["fixes"][0]["action"]["argv"],
        serde_json::json!(inspect.split_whitespace().collect::<Vec<_>>())
    );
    let release = run("", "build ios --release --plan");
    assert!(
        release["result"]["blockers"]
            .as_array()
            .unwrap()
            .contains(&plan["result"]["blockers"][0]),
        "{release}"
    );
    let refused = run(host, "build ios --unsigned");
    assert_eq!(refused["findings"][0]["id"], "build.host-unavailable");
    assert_eq!(
        refused["findings"][0]["message"],
        plan["result"]["blockers"][0]
    );
    let direct = run(host, "build ios --release --profile direct --plan");
    assert_eq!(direct["result"]["state"], "blocked");
    assert!(
        direct["result"]["blockers"][0]
            .as_str()
            .unwrap()
            .contains("macOS with Xcode"),
        "{direct}"
    );
}

fn ios_destination(app_id: &str) -> serde_json::Value {
    serde_json::json!({
        "appId":app_id,"ascAppId":"123456","appleTeamId":"ABCDEFGHIJ",
        "projectId":"11111111-1111-4111-8111-111111111111","slug":"hello",
        "profileUUID":"22222222-2222-4222-8222-222222222222","certificateSHA256":"a".repeat(64),
    })
}

#[cfg(unix)]
#[path = "build_ios/app_drop.rs"]
mod app_drop;
#[path = "build_ios/archive.rs"]
mod archive;

#[test]
fn app_drop_release_points_native_previews_to_the_payload_guide() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    fs::write(app.path().join("delivery.json"), "{}").unwrap();
    let preview = mobile(app.path(), "build ios --profile app-drop --plan", false);
    assert_eq!(preview["result"]["stampable"], false);
    let release = mobile(app.path(), "build ios --profile app-drop --release", false);
    let finding = &release["findings"][0];
    assert_eq!(finding["id"], "build.release-requires-catalogue-link");
    let message = finding["message"].as_str().unwrap();
    assert!(message.contains("toolchain/guides/store.md"), "{message}");
    assert!(message.contains("ios-payload"), "{message}");
}

#[test]
fn mobile_plans_admit_the_source_without_running_a_builder() {
    let dir = TempDir::new().unwrap();
    let app = dir.path();
    make_app(app);
    for (host, profile, format) in [
        ("ios", "app-store", "ipa"),
        ("android", "play", "aab"),
        ("android", "direct", "apk"),
    ] {
        let cmd = format!("build {host} --release --profile {profile} --plan --out output");
        let env = mobile(app, &cmd, false);
        assert_eq!(env["verdict"], "pass", "{cmd}: {env}");
        let r = &env["result"];
        assert_eq!(r["state"], "blocked");
        assert_eq!(r["format"], format);
        assert_eq!(r["distributable"], false);
        assert!(r["blockers"].as_array().unwrap().len() >= 1);
        assert!(r["symbol_archive"].is_null());
        if profile == "app-store" || profile == "play" {
            let refusal = mobile(
                app,
                &format!("build {host} --release --profile {profile} --out output"),
                false,
            );
            let finding = &refusal["findings"][0];
            assert_eq!(finding["id"], "build.producer-unavailable", "{refusal}");
            assert_eq!(finding["message"], r["blockers"][0]);
            let repair = format!("exact build {host} --plan --json --release --profile {profile}");
            let argv: Vec<_> = repair.split_whitespace().collect();
            assert_eq!(
                finding["fixes"][0]["action"]["argv"],
                serde_json::json!(argv)
            );
            if host == "ios" {
                assert!(finding["message"]
                    .as_str()
                    .unwrap()
                    .contains("prepared device archive"));
            }
        }
    }
    let device = mobile(app, "build ios --profile app-drop --plan", false);
    assert_eq!(device["verdict"], "pass", "{device}");
    assert_eq!(device["result"]["profile"], "app-drop");
    assert_eq!(device["result"]["distributable"], false);
    let apk = mobile(app, "build android --profile app-drop --plan", true);
    assert_eq!(apk["verdict"], "pass", "{apk}");
    assert_eq!(apk["result"]["profile"], "app-drop");
    assert_eq!(apk["result"]["format"], "apk");
    assert_eq!(apk["result"]["distributable"], false);
    for args in [
        "ios --profile app-drop --sdk simulator",
        "ios --release --profile play",
        "android --release --profile app-store",
        "ios --profile app-store",
        "android --profile play",
        "ios --release --sdk simulator",
        "android --release --sdk device",
        "android --release --profile typo",
    ] {
        let env = mobile(app, &format!("build {args} --plan"), true);
        assert_ne!(env["verdict"], "pass", "{args}");
        assert_ne!(env["exit_code"], 4);
    }
    fs::write(
        app.join("app.contract"),
        "component Bad:\n  view:\n    text missingName\n",
    )
    .unwrap();
    for host in ["ios", "android"] {
        let check = mobile(app, &format!("check {host} app.contract"), false);
        assert_ne!(check["verdict"], "pass");
        for mode in ["--release --plan", "--release"] {
            let env = mobile(app, &format!("build {host} {mode}"), false);
            assert_eq!(env["findings"], check["findings"]);
        }
    }
}

#[path = "../../apple/stamp/tests/stamp_tests/admission.rs"]
mod admission;

#[test]
fn seeded_catalogue_and_stamper_agree_on_every_template_row() {
    admission::check(|_| true);
}

#[path = "build_ios/controls.rs"]
mod controls;

#[path = "build_ios/data_actor.rs"]
mod data_actor;
#[cfg(target_os = "macos")]
#[path = "build_ios/dev.rs"]
mod dev;

#[path = "build_ios/protocol.rs"]
mod protocol;
#[path = "build_ios/refused.rs"]
mod refused;
#[path = "build_ios/release.rs"]
mod release;

#[cfg(target_os = "macos")]
#[path = "build_ios/icons.rs"]
mod icons;

#[path = "build_ios/signing.rs"]
mod signing;
#[path = "build_ios/standalone.rs"]
mod standalone;

#[test]
#[cfg(not(windows))]
fn only_a_successful_stamp_warns_about_a_missing_split_presenter() {
    let app = TempDir::new().unwrap();
    let pack = TempDir::new().unwrap();
    make_app(app.path());
    make_host_pack(pack.path(), SdkTarget::Device);
    let path = pack.path().join(HOST_MANIFEST_REL_PATH);
    let mut manifest: HostPackManifest = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest.hosts[0].split_presenter = false;
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let split = include_str!("fixtures/split.contract");
    for (plan, reader) in [(true, false), (false, true), (false, false)] {
        let source = if reader {
            split.replace(
                r#"text "Detail""#,
                r#"text `${splitCollapsed(nav, "home")}`"#,
            )
        } else {
            split.to_owned()
        };
        fs::write(app.path().join("app.contract"), source).unwrap();
        let output = Command::new(exact_bin())
            .current_dir(app.path())
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .args([
                "build",
                "ios",
                "--json",
                if plan { "--plan" } else { "--unsigned" },
                "--host-pack",
            ])
            .arg(pack.path())
            .output()
            .unwrap();
        let log = String::from_utf8(output.stderr).unwrap();
        let result = String::from_utf8(output.stdout).unwrap();
        assert_eq!(output.status.success(), !reader, "{result} {log}");
        if reader {
            assert!(result.contains("splitCollapsed"), "{result}");
        }
        assert_eq!(log.contains("pack-dev-device"), !plan && !reader, "{log}");
    }
}

#[test]
fn ios_app_groups_follow_the_planned_bundle_id() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    make_app(dir);
    let mut manifest = serde_json::json!({
        "app":{"id":"org.example.editor","name":"Editor"},
        "host":{"ios":{"minimumOS":"17.0","appGroups":["group.example.editor"]}}
    });
    let write = |doc: &serde_json::Value| fs::write(dir.join("app.json"), doc.to_string()).unwrap();
    write(&manifest);
    let (plan, text) =
        mobile_with_text(dir, "build ios --plan --bundle-id org.example.other", false);
    assert_eq!(
        plan["result"]["app_groups"],
        serde_json::json!({"org.example.other":["group.example.editor"]}),
        "{plan}"
    );
    assert!(
        text.lines()
            .any(|line| line == "App Groups for org.example.other  group.example.editor"),
        "{text}"
    );

    fs::write(
        dir.join("watch.contract"),
        "component Wrist\n  view\n    text \"Notes\"\n",
    )
    .unwrap();
    manifest["watch"] =
        serde_json::json!({"source":"watch.contract","component":"Wrist","bundleIdSuffix":"wrist"});
    write(&manifest);
    for args in [
        "check ios",
        "build ios --plan",
        "build ios --release --plan --profile app-store",
    ] {
        let (report, text) = mobile_with_text(dir, args, false);
        assert_eq!(
            report["result"]["app_groups"],
            serde_json::json!({
                "org.example.editor":["group.example.editor"], "org.example.editor.wrist":[]
            }),
            "{args}: {report}"
        );
        let lines: Vec<_> = text
            .lines()
            .filter(|line| line.starts_with("App Groups for "))
            .collect();
        assert_eq!(
            lines,
            [
                "App Groups for org.example.editor  group.example.editor",
                "App Groups for org.example.editor.wrist  none"
            ],
            "{args}: {text}"
        );
    }
}

#[test]
fn ios_app_groups_start_on_the_first_line_with_a_warning() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    fs::write(
        app.path().join("app.json"),
        r#"{
        "app":{"id":"org.example.editor","name":"Editor"},
        "host":{"ios":{"minimumOS":"17.0","appGroups":["group.example.editor"]}},
        "file_handlers":[{"action":"/read","accept":{"application/epub+zip":[".epub"]}}]
    }"#,
    )
    .unwrap();
    let (report, text) = mobile_with_text(app.path(), "check ios", false);
    assert_eq!(report["findings"][0]["id"], "check.warning", "{report}");
    assert!(
        text.starts_with("App Groups for org.example.editor  group.example.editor"),
        "{text:?}"
    );
}
