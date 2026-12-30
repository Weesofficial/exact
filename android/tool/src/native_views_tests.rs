//! Android provider staging and signed carrier selection (LLP 1172.008.003 D2–D3).

use crate::hybrid_verify::{
    parse_verify_hybrid_args, verify_hybrid_with, HybridExpectation, HybridVerifyOptions,
};
use crate::hybrid_verify_tests::{build_zip, minimal_dex, MockTools};
use crate::link_fixture::{link_process, links, passed};
use crate::native_views::{sdk_tests::linked_manifest, stage_android_native_views};
use crate::native_views_library_tests::build_for_java;
use crate::tests::elf;
use crate::PAGE;
use std::ffi::OsString;

mod car_tests;
mod provider_dex_tests;
mod verify_tests;

fn compile_app(
    manifest_json: &str,
    source: &str,
) -> (tempfile::TempDir, exact_plan::Plan, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(app.join("app.json"), manifest_json).unwrap();
    std::fs::write(app.join("app.contract"), source).unwrap();
    let bytes = contract::compile_path(&app.join("app.contract"))
        .expect("compile contract")
        .encode();
    let plan = exact_plan::Plan::decode(&bytes).expect("decode plan");
    (dir, plan, bytes)
}

#[test]
fn target_sdk_stages_a_plain_manifest_and_guards_discovery() {
    let config = serde_json::json!({
        "app":{"id":"com.exact.test","name":"Test"},
        "host":{"android":{"targetSdkVersion":37}}
    });
    let (dir, plan, _) = compile_app(
        &config.to_string(),
        "component App:\n  view:\n    text \"Hello\"\n",
    );
    let app = dir.path().join("app");
    let out = dir.path().join("staged");
    stage_android_native_views(&plan, &app, &out).unwrap();
    let xml = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(xml.contains(r#"android:targetSdkVersion="37""#), "{xml}");

    let opts = HybridVerifyOptions {
        app_dir: Some(app.clone()),
        unstripped_android: Some("android.so".into()),
        ..Default::default()
    };
    let expected = crate::hybrid_verify::resolve_expectations(&opts).unwrap();
    let apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            (
                "classes.dex",
                &minimal_dex("Lexact/android/ExactActivity;"),
                0,
            ),
            (
                "assets/app.plan",
                crate::hybrid_verify_tests::minimal_plan_bytes(),
                0,
            ),
            ("lib/arm64-v8a/libexact_android.so", &elf(PAGE), 0),
        ],
        true,
    );
    let mut tools = MockTools::plain(&expected.package, false);
    let error = verify_hybrid_with(&apk, &opts, &expected, &tools).unwrap_err();
    assert!(error.contains("targetSdk must be 37"), "{error}");
    tools.badge = tools
        .badge
        .replace("targetSdkVersion:'36'", "targetSdkVersion:'37'");
    verify_hybrid_with(&apk, &opts, &expected, &tools).unwrap();

    let mut invalid = config;
    for packages in [
        serde_json::json!(["@exact/local-network"]),
        serde_json::json!({"@exact/local-network":{}}),
    ] {
        invalid["packages"] = packages;
        std::fs::write(app.join("app.json"), invalid.to_string()).unwrap();
        let why = contract::Manifest::read(&app).unwrap_err();
        assert!(
            why.contains("host.android.targetSdkVersion")
                && why.contains("@exact/local-network")
                && why.contains("36"),
            "{why}"
        );
    }
    invalid["packages"] = serde_json::json!([]);
    for value in [
        serde_json::json!(35),
        serde_json::json!(38),
        serde_json::json!("37"),
        serde_json::json!(37.0),
    ] {
        invalid["host"]["android"]["targetSdkVersion"] = value;
        std::fs::write(app.join("app.json"), invalid.to_string()).unwrap();
        assert!(contract::Manifest::read(&app)
            .unwrap_err()
            .contains("targetSdkVersion"));
    }
}

#[test]
fn source_link_stages_the_custom_tab_only_when_reached() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("staged");
    let stage = |app: &std::path::Path| {
        let (plan, _) = contract::compile_path_for_build(
            &app.join("app.contract"),
            Default::default(),
            Some("android"),
        )
        .unwrap()
        .compiled
        .0
        .unwrap();
        stage_android_native_views(&plan, app, &out).unwrap()
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert_eq!(stage(&root.join("apps/hello")), 0);
    assert!(!out.exists());
    let reader = root.join("modules/packages/in-app-browser/tests/reader");
    let unbound = contract::compile_path(&reader.join("app.contract")).unwrap();
    let refused = stage_android_native_views(&unbound, &reader, &out).unwrap_err();
    assert!(
        refused.contains("openBrowser") && !out.exists(),
        "{refused}"
    );
    assert_eq!(stage(&reader), 1);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(manifest.contains("android.support.customtabs.action.CustomTabsService"));
    assert!(manifest.contains("android.intent.action.VIEW"));
    assert!(manifest.contains(r#"android:scheme="https""#));
    assert!(manifest.contains(r#"android:scheme="http""#));
    assert!(read("calls.kt").contains("local/@exact/in-app-browser/openBrowser"));
}

pub(crate) fn multi_class_dex(descriptors: &[&str]) -> Vec<u8> {
    let n = descriptors.len() as u32;
    let string_ids_off = 0x70usize;
    let type_ids_off = string_ids_off + descriptors.len() * 4;
    let class_defs_off = type_ids_off + descriptors.len() * 4;
    let mut data_off = class_defs_off + descriptors.len() * 32;
    let mut string_offsets = Vec::with_capacity(descriptors.len());
    let mut strings_blob = Vec::new();
    for desc in descriptors {
        string_offsets.push(data_off as u32);
        strings_blob.push(desc.len() as u8);
        strings_blob.extend_from_slice(desc.as_bytes());
        strings_blob.push(0);
        data_off += 1 + desc.len() + 1;
    }
    let mut dex = vec![0u8; data_off.max(256)];
    dex[..8].copy_from_slice(b"dex\n039\0");
    let dex_len = dex.len() as u32;
    dex[0x20..0x24].copy_from_slice(&dex_len.to_le_bytes());
    dex[0x24..0x28].copy_from_slice(&0x70u32.to_le_bytes());
    dex[0x28..0x2c].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    dex[0x38..0x3c].copy_from_slice(&n.to_le_bytes());
    dex[0x3c..0x40].copy_from_slice(&(string_ids_off as u32).to_le_bytes());
    dex[0x40..0x44].copy_from_slice(&n.to_le_bytes());
    dex[0x44..0x48].copy_from_slice(&(type_ids_off as u32).to_le_bytes());
    dex[0x60..0x64].copy_from_slice(&n.to_le_bytes());
    dex[0x64..0x68].copy_from_slice(&(class_defs_off as u32).to_le_bytes());
    for (i, off) in string_offsets.iter().enumerate() {
        let s = string_ids_off + i * 4;
        dex[s..s + 4].copy_from_slice(&off.to_le_bytes());
        let t = type_ids_off + i * 4;
        dex[t..t + 4].copy_from_slice(&(i as u32).to_le_bytes());
        let c = class_defs_off + i * 32;
        dex[c..c + 4].copy_from_slice(&(i as u32).to_le_bytes());
    }
    let blob_start = class_defs_off + descriptors.len() * 32;
    dex[blob_start..blob_start + strings_blob.len()].copy_from_slice(&strings_blob);
    dex
}

#[test]
fn resolves_two_namespaces_without_parsing_kotlin_and_only_grants_selected_permissions() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("app");
    for slug in ["one", "two"] {
        let dir = app.join("modules").join(slug);
        std::fs::create_dir_all(dir.join("android")).unwrap();
        std::fs::write(dir.join("module.contract"),
            "type Undone = { left: number }\nmodule:\n  async read(z: string, a: number) -> unit\n  async unused() -> number\n  async verify(key: Id<Meter>) -> Id<Meter>\n  present open() -> string\n  stream live: string lossless(3)\n  stream newest: string latest-value\n  stream find(z: string, a: number): string latest-value\n  view meter-box:\n    prop label: string\n    command select(key: Id<Meter>) once\n    command undo() -> Undone once\n").unwrap();
        std::fs::write(
            dir.join("android/Meter.kt"),
            format!(
                "package exact.local.{slug}\n// fun exactModule( ... Kotlin checks the signature\n"
            ),
        )
        .unwrap();
    }
    let manifest =
        r#"{"app":{"id":"dev.exact.meters","name":"Meters"},"packages":["local/one","local/two"]}"#;
    std::fs::write(app.join("app.json"), manifest).unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use read as left, meter-box as meter-left from "local/one"
use read as right, meter-box as meter-right from "local/two"
component App:
  action sample:
    left(a=1,z="left")
    right(a=2,z="right")
  view:
    column:
      meter-left label="a" height=40
      meter-right label="b" height=40
      button "Read" press=sample
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let out = tmp.path().join("staged");
    let plain = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    assert_eq!(stage_android_native_views(&plain, &app, &out).unwrap(), 0);
    assert!(!out.exists());
    assert!(stage_android_native_views(&plan, &app, &app.join("nested")).is_err());

    let fragment = app.join("modules/two/android/AndroidManifest.xml");
    std::fs::write(&fragment, r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><uses-permission android:name="android.permission.CAMERA"/></manifest>"#).unwrap();
    assert!(stage_android_native_views(&plan, &app, &out)
        .unwrap_err()
        .contains("android.permissions"));
    assert!(!out.exists());
    let mut approved: serde_json::Value = serde_json::from_str(manifest).unwrap();
    approved["android"] = serde_json::json!({"permissions":["android.permission.CAMERA"]});
    std::fs::write(app.join("app.json"), approved.to_string()).unwrap();
    // The app also requests the permission. Only the second module may prompt for it.
    std::fs::create_dir(app.join("android")).unwrap();
    std::fs::copy(&fragment, app.join("android/AndroidManifest.xml")).unwrap();
    assert_eq!(stage_android_native_views(&plan, &app, &out).unwrap(), 2);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    for slug in ["one", "two"] {
        let source = read(&format!("provider_{slug}/Meter.kt"));
        assert!(source.starts_with(&format!("package exact.local.{slug}\n")));
        assert!(read("nv_entry.kt").contains(&format!("local-s3-{slug}-meter-box")));
        assert!(read("calls.kt").contains(&format!("exact.local.{slug}.invokeExact")));
    }
    let record: exact_module_schema::local::Release =
        serde_json::from_str(&read("ExactModules.json")).unwrap();
    assert_eq!(record.implementations.len(), 2);
    let body = read("bindings_0.kt");
    assert!(body.find("args.number()").unwrap() < body.find("args.text()").unwrap());
    assert!(body.contains("`read`(context, a0, a1)"));
    assert!(read("calls.kt").contains(r#""local/one/open" -> setOf<String>()"#));
    assert!(read("calls.kt")
        .contains(r#""local/two/open" -> setOf<String>("android.permission.CAMERA")"#));
    assert!(body.contains("`unused`(context)"));
    let verify = body.split_once("\"verify\" -> {").unwrap().1;
    assert!(body.contains("value class ExactId_Meter(val value: String)"));
    assert!(verify.contains("val a0: ExactId_Meter = ExactId_Meter(args.text())"));
    assert!(verify.contains("val value: ExactId_Meter = exact.local.one.`verify`(context, a0)"));
    assert!(verify.contains("out.text(value.value)"));
    // A view reads the arguments of a command by name, as strings.
    let select = body.split_once("\"meter-box.select\" -> {").unwrap().1;
    assert!(select.contains("val a0: String = args.text()"));
    assert!(
        select.contains(r#""select", mapOf("key" to a0)).let {}"#),
        "{select}"
    );
    let undo = body.split_once("\"meter-box.undo\" -> {").unwrap().1;
    assert!(undo.contains(r#""undo", mapOf()) as `Undone`"#), "{undo}");
    assert!(body.contains("`live`(context) { sample: String ->"));
    // The arguments arrive in the order of their names and leave in the declared order.
    let find = body.split_once("\"find\" -> {").unwrap().1;
    assert!(find.contains("args.start(2)"));
    assert!(
        find.find("val a1: Double = args.number()").unwrap()
            < find.find("val a0: String = args.text()").unwrap()
    );
    assert!(find.contains("`find`(context, a0, a1) { sample: String ->"));
    // The Android build looks for this call to keep the sharing of streams.
    assert!(body.contains("emit(out.finish(), true)"));
    assert!(body.contains("emit(out.finish(), false)"));
    assert!(read("AndroidManifest.xml").contains("android.permission.CAMERA"));
    assert!(stage_android_native_views(&plan, &app, &out).is_err());
    assert_eq!(read("bindings_0.kt"), body);
    std::fs::write(
        fragment,
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
            <application>
                <service android:name="example.RecorderService"/>
                <receiver/>
            </application>
        </manifest>"#,
    )
    .unwrap();
    let bad = tmp.path().join("bad");
    let report = stage_android_native_views(&plan, &app, &bad).unwrap_err();
    assert_eq!(crate::check_manifests(&plan, &app, 29).unwrap_err(), report);
    for child in ["service example.RecorderService", "receiver"] {
        assert!(
            report
                .lines()
                .any(|line| line.contains("local/two -> AndroidManifest.xml")
                    && line.contains(child)
                    && line.contains("LLP 1172.008.003 D2–D3")),
            "{report}"
        );
    }
    assert!(!bad.exists());
}

mod manifest_tests;
#[path = "native_views/protocol_tests.rs"]
mod protocol;
mod view_reach_tests;

#[test]
fn android_bearer_skips_launch_even_without_an_account_gate() {
    let app = include_str!("../../hybrid/tests/fixtures/account/app.json");
    let source = r#"type Account = { state: string }
source profile() -> string:
  url "https://example.org/me"
  header "Authorization" "Bearer {secret:auth.access_token}"
source news() -> string:
  url "https://example.org/news"
component App:
  resource account = exactAccount() as shape Account
  resource me = profile() as shape string
  resource headline = news() as shape string
  view:
    text (account.state + me + headline)
"#;
    let (dir, _, _) = compile_app(app, source);
    let root = dir.path().join("app");
    let plan = android_plan(&root);
    let bytes = plan.encode();
    let launch = exact_loader::exls::encode_for_plan(&bytes).unwrap();
    let rows = exact_loader::exls::decode(&launch, Some(&bytes), false)
        .unwrap()
        .pre_url_rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].url, "https://example.org/news");
    assert!(!rows[0]
        .headers
        .iter()
        .any(|(_, value)| value.contains("{secret:")));
    assert!(exact_plan::launch_set::LaunchSet::<String>::derive(&plan)
        .refused
        .iter()
        .any(|(name, why, _)| name == "me" && *why == "names a secret"));
}

#[test]
fn android_bearer_hosts_must_work_on_the_phone() {
    let app = include_str!("../../hybrid/tests/fixtures/account/app.json");
    let source = include_str!("../../hybrid/tests/fixtures/account/app.contract");
    let (dir, _, _) = compile_app(app, source);
    let root = dir.path().join("app");
    let path = root.join("app.contract");
    for (host, api, allowed) in [
        ("xn--bcher-kva.example", "xn--bcher-kva.example:443", true),
        ("[2001:db8::1]", "[2001:DB8::1]", true),
        ("127.0.0.1:8080", "127.0.0.1:8080", true),
        ("bücher.example", "xn--bcher-kva.example", false),
        ("xn--bcher-kva.example", "bücher.example", false),
        ("[2001:db8::1]", "[2001:0db8:0:0:0:0:0:1]", false),
        ("api_example.org", "api_example.org", false),
        ("example.org", "%65xample.org", false),
        ("a.123b", "a.123b", false),
    ] {
        std::fs::write(root.join("app.json"), app.replace("example.org", host)).unwrap();
        std::fs::write(&path, source.replace("example.org", api)).unwrap();
        let result = contract::compile_path_for_build(&path, Default::default(), Some("android"))
            .unwrap()
            .compiled
            .0;
        if allowed {
            result.unwrap();
        } else {
            assert!(
                result.is_err_and(|errors| errors.iter().any(|e| e.id == "target-secret-header")),
                "{host} -> {api}"
            );
        }
    }
}

#[test]
fn android_bearer_requires_the_declared_origin_and_header() {
    let app = include_str!("../../hybrid/tests/fixtures/account/app.json");
    let source = include_str!("../../hybrid/tests/fixtures/account/app.contract");
    let (dir, _, _) = compile_app(app, source);
    let root = dir.path().join("app");
    android_plan(&root);
    let path = root.join("app.contract");
    for (from, to) in [
        ("example.org/me", "example.org:444/me"),
        ("example.org/me", "example.org.other.test/me"),
        ("Authorization", "X-Other"),
        ("Bearer ", "Basic "),
    ] {
        std::fs::write(&path, source.replace(from, to)).unwrap();
        let errors = contract::compile_path_for_build(&path, Default::default(), Some("android"))
            .unwrap()
            .compiled
            .0
            .err()
            .expect("refuse the header");
        assert!(
            errors.iter().any(|e| e.id == "target-secret-header"),
            "{errors:?}"
        );
    }
}

#[test]
fn android_bearer_refuses_a_source_shared_with_a_stream() {
    let app = include_str!("../../hybrid/tests/fixtures/account/app.json").replacen(
        '{',
        r#"{"event_streams":{"event":{"on_event":"record"}},"#,
        1,
    );
    let source = r#"
type Account = { subject: string, state: string }
source changes(reader: string) -> string:
  url "https://example.org/{reader}"
  header "Authorization" "Bearer {secret:auth.access_token}"
component App:
  resource account = exactAccount() as shape Account
  resource event = changes(account.subject) when account.state == "signed-in" as shape string else empty()
  resource current = changes("today") as shape string
  state last = ""
  action record:
    last = event
  view:
    text (last + current)
"#;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    std::fs::write(dir.path().join("app.json"), app).unwrap();
    std::fs::write(&path, source).unwrap();
    let errors = contract::compile_path_for_build(&path, Default::default(), Some("android"))
        .unwrap()
        .compiled
        .0
        .err()
        .expect("refuse the shared header");
    assert!(
        errors.iter().any(|e| e.id == "target-secret-header"),
        "{errors:?}"
    );
}

#[test]
fn account_plan_stages_a_browser_session_and_checks_the_provider() {
    let app = include_str!("../../hybrid/tests/fixtures/account/app.json");
    let source = include_str!("../../hybrid/tests/fixtures/account/app.contract");
    let (dir, plan, _) = compile_app(app, source);
    let root = dir.path().join("app");
    let out = dir.path().join("out");
    stage_android_native_views(&plan, &root, &out).unwrap();
    let calls = std::fs::read_to_string(out.join("calls.kt")).unwrap();
    assert!(calls.contains("exactSignIn") && calls.contains("exactAccount"));
    assert!(calls.contains("resource=https%3A%2F%2Fexample.org%2Fbooks"));
    // Only an app with `restore` states tells the session whose they are.
    let subject = "\"exactAccount\" -> {\n                out.text(result.subject)\n";
    assert!(!calls.contains(subject));
    let restores = source.replacen(
        "component App:\n",
        "component App:\n  state tab = 0 restore\n",
        1,
    );
    let (kept, plan, _) = compile_app(app, &restores);
    let staged = kept.path().join("out");
    stage_android_native_views(&plan, &kept.path().join("app"), &staged).unwrap();
    let calls_kept = std::fs::read_to_string(staged.join("calls.kt")).unwrap();
    assert!(calls_kept.contains(subject), "{calls_kept}");
    let provider = std::fs::read_to_string(out.join("Account.kt")).unwrap();
    assert!(provider.contains("invalid_userinfo") && provider.contains("userinfo_unavailable"));
    std::fs::write(
        root.join("app.json"),
        app.replace("https://example.org/books", "http://127.0.0.1:8080/api"),
    )
    .unwrap();
    let error = stage_android_native_views(&plan, &root, &dir.path().join("loopback")).unwrap_err();
    assert!(
        error.contains("auth.resource") && error.contains("HTTPS"),
        "{error}"
    );
    let mut missing: serde_json::Value = serde_json::from_str(app).unwrap();
    missing["auth"]
        .as_object_mut()
        .unwrap()
        .remove("userInfoEndpoint");
    std::fs::write(root.join("app.json"), missing.to_string()).unwrap();
    let error = stage_android_native_views(&plan, &root, &dir.path().join("bad")).unwrap_err();
    assert!(error.contains("userInfoEndpoint"), "{error}");
}

fn android_plan(app: &std::path::Path) -> exact_plan::Plan {
    let compile = contract::compile_path_for_build(
        &app.join("app.contract"),
        Default::default(),
        Some("android"),
    )
    .unwrap();
    compile.compiled.0.unwrap().0
}

fn stage_package(app: &std::path::Path, out: &std::path::Path) {
    stage_android_native_views(&android_plan(app), app, out).unwrap();
}

#[test]
fn only_a_hinge_reader_stages_the_sensor() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (app, reads) in [
        ("apps/hello", false),
        ("modules/packages/sensors/tests/page", true),
    ] {
        let out = dir.path().join(if reads { "page" } else { "hello" });
        stage_package(&root.join(app), &out);
        assert_eq!(out.join("Hinge.kt").is_file(), reads);
    }
}

#[test]
fn manifest_check_refuses_a_stale_hinge_schema() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/sensors/tests/page");
    let mut plan = android_plan(&app);
    crate::check_manifests(&plan, &app, 29).unwrap();
    let row = &mut plan.modules[0];
    row.request = row.declared;
    let error = crate::check_manifests(&plan, &app, 29).unwrap_err();
    assert!(error.contains("Recompile local/@exact/sensors"), "{error}");
}

#[test]
fn offline_refuses_local_network_discovery() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/local-network/tests/speakers");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("speakers");
    let refusal =
        crate::native_views::stage_or_check(&android_plan(&app), &app, Some(&out), None, true)
            .unwrap_err();
    assert!(
        refusal.contains("@exact/local-network") && refusal.contains("--offline"),
        "{refusal}"
    );
}

#[test]
fn recording_level_uses_the_packaged_recorder_and_no_camera() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/media/tests/meter");
    let out = dir.path().join("meter");
    stage_package(&app, &out);
    assert!(out.join("RecordingLevel.kt").is_file());
    let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(manifest.contains("android.permission.RECORD_AUDIO"));
    assert!(!manifest.contains("android.permission.CAMERA"));

    let voice = dir.path().join("voice");
    std::fs::create_dir(&voice).unwrap();
    std::fs::copy(app.join("app.json"), voice.join("app.json")).unwrap();
    std::fs::write(
        voice.join("app.contract"),
        r#"use startAudioRecording from "@exact/media"
component App:
  action record:
    startAudioRecording()
  view:
    button "Record" press=record
"#,
    )
    .unwrap();
    let plain = dir.path().join("plain");
    crate::native_views::stage_or_check(&android_plan(&voice), &voice, Some(&plain), None, true)
        .unwrap();
    let manifest = std::fs::read_to_string(plain.join("AndroidManifest.xml")).unwrap();
    assert!(manifest.contains("android.permission.RECORD_AUDIO"));
    assert!(!manifest.contains("android.permission.INTERNET"));
    assert!(!manifest.contains("android.permission.ACCESS_NETWORK_STATE"));
    assert!(plain.join("RecordingProvider.kt").is_file());
    assert!(!plain.join("RecordingLevel.kt").exists());
}

#[path = "../../hybrid/tests/jvm/tools.rs"]
mod tools;

#[path = "native_views/app_icon_tests.rs"]
mod app_icon;
#[path = "native_views/maps_tests.rs"]
mod maps;
#[path = "native_views/media_tests.rs"]
mod media;
#[path = "native_views/passkeys_tests.rs"]
mod passkeys;
#[path = "native_views/provider_tests.rs"]
mod providers;
#[path = "native_views/scanner_tests.rs"]
mod scanner;

#[test]
fn location_asks_for_the_approximate_permission_it_explains() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/location/tests/nearby");
    let out = dir.path().join("nearby");
    stage_package(&app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(manifest.contains("android.permission.ACCESS_COARSE_LOCATION"));
    assert!(!manifest.contains("android.permission.ACCESS_FINE_LOCATION"));
    assert!(read("calls.kt").contains(
        r#""local/@exact/location/getCurrentPosition" -> setOf("android.permission.ACCESS_COARSE_LOCATION")"#
    ));

    let copy = dir.path().join("unexplained");
    std::fs::create_dir(&copy).unwrap();
    let config = std::fs::read_to_string(app.join("app.json")).unwrap();
    std::fs::write(
        copy.join("app.json"),
        config.replace("Shows what is near you.", " "),
    )
    .unwrap();
    let error = stage_android_native_views(&android_plan(&app), &copy, &dir.path().join("bad"))
        .unwrap_err();
    assert!(
        error.contains("Explain android.permission.ACCESS_COARSE_LOCATION"),
        "{error}"
    );
}

#[test]
fn local_auth_links_the_framework_prompt_with_its_permission() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/local-auth/tests/unlock");
    let out = dir.path().join("unlock");
    stage_package(&app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    assert!(read("AndroidManifest.xml").contains("android.permission.USE_BIOMETRIC"));
    assert!(!read("LocalAuth.kt").contains("androidx."));
    // Only the prompt holds the screen, and it asks for no runtime permission.
    let calls = read("calls.kt");
    assert!(calls.contains(r#""local/@exact/local-auth/authenticate" -> setOf<String>()"#));
    assert!(!calls.contains(r#"local-auth/canAuthenticate""#));
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn local_auth_through_generated_calls() {
    run_generated_calls("local-auth", "unlock", "exact.android.LocalAuthTestKt");
}

#[test]
fn a_kotlin_record_is_constructed_in_its_declared_order_and_read_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/android-runtime/tests/notes");
    let out = dir.path().join("notes");
    stage_package(&app, &out);
    let source = std::fs::read_dir(&out)
        .unwrap()
        .filter_map(|file| std::fs::read_to_string(file.unwrap().path()).ok())
        .find(|text| text.contains("class `Reading`"))
        .unwrap();
    for code in [
        "data class `Reading`(val `zone`: String, val `at`: Double, val `exact`: Boolean)",
        "`Reading`(`at` = args.number(), `exact` = args.boolean(), `zone` = args.text())",
    ] {
        assert!(source.contains(code), "{code}\n{source}");
    }
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn recording_level_through_generated_calls() {
    run_generated_calls("media", "meter", "exact.android.RecordingTestKt");
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn network_changes_through_generated_calls() {
    run_generated_calls("device", "reconnect", "exact.android.DeviceTestKt");
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn exit_reasons_through_generated_calls() {
    let main = "exact.android.exits.ExitTestKt";
    run_with_doubles("device", "exits", main, &["exits-android"]);
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn a_pinned_widget_through_generated_calls() {
    run_with_doubles("device", "pin", "exact.android.PinTestKt", &["pin-android"]);
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn location_through_generated_calls() {
    run_generated_calls("location", "nearby", "exact.android.LocationTestKt");
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn nearby_services_through_generated_calls() {
    run_generated_calls(
        "local-network",
        "speakers",
        "exact.android.LocalNetworkTestKt",
    );
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn hinge_changes_through_generated_calls() {
    run_generated_calls("sensors", "page", "exact.android.HingeTestKt");
}

/// Writes the types that the host's calls take from the activity.
fn activity_types(dir: &std::path::Path) -> std::path::PathBuf {
    let host = dir.join("Host.kt");
    std::fs::write(
        &host,
        "package exact.android
internal typealias CommandTargets = Map<Pair<String, String>, Pair<Any, (String, Map<String, Any?>) -> Any?>>
internal interface OwnerGate { fun post(block: Runnable): Boolean }
",
    )
    .unwrap();
    host
}

/// `host-products.sh` lists the host classes that an app's modules compile against.
#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn generated_calls_compile_against_the_listed_host_classes() {
    let script = include_str!("../../hybrid/host-products.sh");
    let start = script.find("mkdir -p \"$nv_stage/api/").unwrap();
    let end = script[start..].find("(cd \"$nv_stage/api\"").unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = tempfile::tempdir().unwrap();
    let jdk = tools::Jdk::resolve(&["java"]);
    let empty = dir.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let host = compile_generated_calls(&jdk, &empty, &[activity_types(dir.path())]);
    let mut list = std::process::Command::new("sh");
    list.args(["-euc", &script[start..start + end]])
        .env("stage", dir.path())
        .env("nv_stage", dir.path());
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let calls = [
        "location/tests/nearby",
        "media/tests/clip",
        "media/tests/still",
        "photos/tests/choose",
        "photos/tests/find",
        "sensors/tests/page",
    ]
    .map(|app| {
        let staged = dir.path().join(app.replace('/', "-"));
        stage_package(&root.join("../../modules/packages").join(app), &staged);
        let mut calls = kotlinc();
        calls
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(
                std::env::join_paths([
                    &tools::android_jar(36, true),
                    &stdlib,
                    &dir.path().join("api"),
                ])
                .unwrap(),
            )
            .arg("-d")
            .arg(staged.join("classes"))
            .arg(&staged);
        calls
    });
    for mut command in [host, list].into_iter().chain(calls) {
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            tools::diagnostic(&output.stderr)
        );
    }
}

#[test]
#[ignore = "requires the Android SDK, Kotlin, Java 17 or newer and R8_JAR"]
fn only_an_app_that_asks_links_the_permission_request() {
    let r8 = std::env::var("R8_JAR").unwrap();
    let packages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/packages");
    let rules =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../hybrid/app/proguard-rules.pro");
    let jdk = tools::Jdk::resolve(&["java"]);
    // `unlock` opens the system's prompt, which needs no permission request.
    for (app, asks) in [
        ("local-auth/tests/unlock", false),
        ("location/tests/nearby", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staged");
        stage_package(&packages.join(app), &staged);
        let host = activity_types(dir.path());
        // The activity calls the kept methods.
        std::fs::write(
            dir.path().join("host.pro"),
            "-keepclassmembers class exact.android.LocalCalls { <init>(...); *** *Calls(...); *** permissionResult(...); }",
        )
        .unwrap();
        let compile = compile_generated_calls(&jdk, &staged, &[host]);
        let mut pack = jdk.command("jar");
        pack.args(["cf", "calls.jar", "-C", "classes", "."]);
        let mut shrink = jdk.command("java");
        shrink
            .args(["-cp", &r8, "com.android.tools.r8.R8", "--release"])
            .args(["--min-api", "29", "--pg-conf", "host.pro", "--pg-conf"])
            .arg(&rules)
            .arg("--lib")
            .arg(tools::android_jar(36, true))
            .args(["--output", ".", "calls.jar"])
            .arg(tools::kotlin(&jdk).1);
        for mut command in [compile, pack, shrink] {
            let output = command.current_dir(dir.path()).output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                tools::diagnostic(&output.stderr)
            );
        }
        let dex = std::fs::read(dir.path().join("classes.dex")).unwrap();
        let request = b"Undeclared Android permission";
        let linked = dex.windows(request.len()).any(|text| text == request);
        assert_eq!(linked, asks, "{app}");
    }
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn contacts_through_generated_calls() {
    run_generated_calls("contacts", "invite", "exact.android.ContactsTestKt");
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn clipboard_through_generated_calls() {
    run_generated_calls("clipboard", "paste", "exact.android.ReadTextTestKt");
    let doubles = ["android-write"];
    run_with_doubles(
        "clipboard",
        "sensitive",
        "exact.android.WriteTestKt",
        &doubles,
    );
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn clipboard_pictures_through_generated_calls() {
    if ran_with_kotlin("native_views_tests::clipboard_pictures_through_generated_calls") {
        return;
    }
    let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/clipboard/tests");
    let dir = tempfile::tempdir().unwrap();
    // Only an app that copies pictures has the provider, and the record that ties the APK to it.
    for (app, copies) in [("sensitive", false), ("picture", true), ("image", true)] {
        let staged = dir.path().join(app);
        stage_package(&apps.join(app), &staged);
        let manifest = std::fs::read_to_string(staged.join("AndroidManifest.xml")).unwrap();
        assert_eq!(manifest.contains("ClipboardPictures"), copies, "{manifest}");
        for file in ["WritePng.kt", "ExactModules.json", "component-digest"] {
            assert_eq!(staged.join(file).is_file(), copies, "{app}: {file}");
        }
    }
    let png = ["android-png", "android-write/Framework.kt"];
    for (app, main, doubles) in [
        ("picture", "exact.android.WritePngTestKt", &png[..]),
        (
            "paste-picture",
            "exact.android.ReadImageTestKt",
            &[
                "android-paste",
                "android-image/Graphics.kt",
                "android-png/Activity.kt",
                "android-png/Assets.kt",
                "android-png/Content.kt",
                "android-png/Cursor.kt",
                "android-png/Files.kt",
                "android-png/Uri.kt",
                png[1],
            ],
        ),
        (
            "image",
            "exact.android.WriteImageTestKt",
            &["android-image", png[0], png[1]],
        ),
    ] {
        run_with_doubles("clipboard", app, main, doubles);
    }
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn reminders_through_generated_calls() {
    run_generated_calls("notifications", "ring", "exact.android.ReminderTestKt");
}

#[test]
#[ignore = "requires Gradle, Android SDK, Kotlin and Java 17 or newer"]
fn passkeys_through_generated_calls() {
    if ran_with_kotlin("native_views_tests::passkeys_through_generated_calls") {
        return;
    }
    run_generated_calls("passkeys", "account", "exact.android.PasskeysTestKt");
}

#[test]
#[ignore = "requires Gradle, Android SDK, Kotlin and Java 17 or newer"]
fn passkeys_signal_through_generated_calls() {
    if ran_with_kotlin("native_views_tests::passkeys_signal_through_generated_calls") {
        return;
    }
    run_generated_calls("passkeys", "details", "exact.android.DetailsTestKt");
}

#[path = "native_views/sign_in_tests.rs"]
mod sign_in;

#[path = "native_views/language_model_tests.rs"]
mod language_model;
#[path = "native_views/push_answer_tests.rs"]
mod push_answers;

/// `ran_apart` for a test whose app also links libraries against the host's Kotlin.
fn ran_with_kotlin(test: &str) -> bool {
    let apart = !links();
    if apart {
        let jdk = tools::Jdk::resolve(&["java"]);
        let mut process = link_process(test, "dev.exact.alarm");
        process.env("KOTLIN_STDLIB", tools::kotlin(&jdk).1);
        assert!(passed(&mut process), "{test}");
    }
    apart
}

#[test]
#[ignore = "requires the Android SDK and aapt2"]
fn apps_that_link_at_once_keep_their_own_packages() {
    let settings = || {
        let all = std::env::vars_os();
        all.filter(|(name, _)| name.to_string_lossy().starts_with("EXACT_"))
            .collect::<Vec<_>>()
    };
    let before = settings();
    let test = "native_views::sdk_tests::seeded_aapt2_component_preview_uses_the_final_package_and_approved_rtl";
    let packages = ["org.example.first", "org.example.second", "unqualified"];
    let start = std::sync::Barrier::new(packages.len());
    let ended = std::thread::scope(|scope| {
        packages
            .map(|package| {
                let mut process = link_process(test, package);
                let start = &start;
                scope.spawn(move || {
                    start.wait();
                    passed(&mut process)
                })
            })
            .map(|run| run.join().unwrap())
    });
    // A package needs a dot, so the last one fails.
    assert_eq!(ended, [true, true, false]);
    assert_eq!(settings(), before);
}

#[test]
#[ignore = "requires the Android SDK, Gradle, Kotlin and Java 17 or newer"]
fn push_through_generated_calls() {
    if ran_with_kotlin("native_views_tests::push_through_generated_calls") {
        return;
    }
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/notifications/tests");
    let sample = fixtures.join("alarm");
    let mut config = crate::hybrid_verify::app_config(&sample).unwrap();
    let doubles = [fixtures.join("android"), fixtures.join("firebase")];
    for quiet in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("alarm");
        let app = dir.path().join("app");
        std::fs::create_dir(&app).unwrap();
        for name in ["app.contract", "google-services.json"] {
            std::fs::copy(sample.join(name), app.join(name)).unwrap();
        }
        if quiet {
            config["quiet_push_when_shown"] = true.into();
        }
        std::fs::write(app.join("app.json"), config.to_string()).unwrap();
        stage_package(&app, &staged);
        assert_eq!(staged.join("quiet-push").exists(), quiet);
        run_staged(&staged, "exact.android.PushTestKt", &doubles);
    }
}

#[test]
#[ignore = "requires the Android SDK, Gradle, Kotlin and Java 17 or newer"]
fn timed_reminders_through_generated_calls() {
    if ran_with_kotlin("native_views_tests::timed_reminders_through_generated_calls") {
        return;
    }
    let main = "exact.android.TimedReminderTestKt";
    run_with_doubles("notifications", "timed", main, &["android", "alarms"]);

    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/notifications/tests/timed");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("staged");
    stage_package(&app, &out);
    let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(manifest.contains("android.permission.RECEIVE_BOOT_COMPLETED"));
    let (_, receiver) = manifest
        .split_once("exact.modules.exact_notifications.ReminderReceiver")
        .expect(&manifest);
    let (receiver, _) = receiver.split_once("</receiver>").unwrap();
    for action in ["BOOT_COMPLETED", "TIMEZONE_CHANGED", "TIME_SET"] {
        let row = format!("\"android.intent.action.{action}\"");
        assert!(receiver.contains(&row), "{row} is not in {receiver}");
    }

    // Only an app that asks for exact alarms gets the permission.
    let exact = "android.permission.USE_EXACT_ALARM";
    assert!(!manifest.contains(exact), "{manifest}");
    let asks = dir.path().join("asks");
    std::fs::create_dir(&asks).unwrap();
    std::fs::copy(app.join("app.contract"), asks.join("app.contract")).unwrap();
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(app.join("app.json")).unwrap()).unwrap();
    json["permissions"][exact] = "Rings when your timer ends.".into();
    json.as_object_mut().unwrap().remove("host");
    std::fs::write(asks.join("app.json"), json.to_string()).unwrap();
    let out = dir.path().join("asks-staged");
    stage_package(&asks, &out);
    let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(manifest.contains(exact), "{manifest}");
}

#[test]
#[ignore = "requires the Android SDK, Gradle and Java 17 or newer"]
fn firebase_shows_the_notification_icon_of_the_app() {
    if ran_with_kotlin("native_views_tests::firebase_shows_the_notification_icon_of_the_app") {
        return;
    }
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/notifications/tests/alarm");
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    std::fs::create_dir_all(app.join("assets")).unwrap();
    for file in ["app.contract", "google-services.json"] {
        std::fs::copy(fixture.join(file), app.join(file)).unwrap();
    }
    let settings = std::fs::read_to_string(fixture.join("app.json")).unwrap();
    let stage = |name: &str, icon: &str| {
        let row = format!(r#""host": {{"android": {{{icon}"#);
        let json = settings.replace(r#""host": {"android": {"#, &row);
        std::fs::write(app.join("app.json"), json).unwrap();
        let out = dir.path().join(name);
        stage_android_native_views(&android_plan(&fixture), &app, &out).map(|_| out)
    };
    let error = stage("missing", r#""notificationIcon": "assets/bell.xml","#).unwrap_err();
    assert!(error.contains("the notification icon \"assets/bell.xml\" cannot be read"));

    std::fs::write(
        app.join("assets/bell.xml"),
        r##"<vector xmlns:android="http://schemas.android.com/apk/res/android" android:width="24dp" android:height="24dp"
  android:viewportWidth="24" android:viewportHeight="24"><path android:fillColor="#fff" android:pathData="M4 4h16v16z"/></vector>"##,
    )
    .unwrap();
    let name = "com.google.firebase.messaging.default_notification_icon";
    let plain = linked_manifest(&stage("plain", "").unwrap(), "dev.exact.alarm");
    assert!(!plain.contains(name), "{plain}");
    let out = stage("icon", r#""notificationIcon": "assets/bell.xml","#).unwrap();
    let tree = linked_manifest(&out, "dev.exact.alarm");
    let aapt = std::env::var("EXACT_AAPT2").unwrap();
    let mut dump = std::process::Command::new(aapt);
    let dump = dump.args(["dump", "resources"]).arg(out.join("app.apk"));
    let resources = String::from_utf8(dump.output().unwrap().stdout).unwrap();
    let mut ids = resources.lines().filter_map(|line| {
        let row = line.trim().strip_prefix("resource ")?;
        row.strip_suffix(" drawable/exact_notification_icon")
    });
    let id = ids.next().expect(&resources);
    let (_, row) = tree.split_once(name).expect(&tree);
    let value = row.lines().nth(1).unwrap();
    assert!(
        value.contains(&format!("resource(0x01010025)=@{id}")),
        "{value}"
    );
}

#[test]
#[ignore = "requires the Android SDK, Gradle and Java 17 or newer"]
fn only_an_iframe_with_a_tab_setting_links_webkit() {
    if ran_with_kotlin("native_views_tests::only_an_iframe_with_a_tab_setting_links_webkit") {
        return;
    }
    for (setting, linked) in [
        (r#"sandbox="allow-scripts""#, false),
        (r#"partition="persist:work""#, true),
    ] {
        let source =
            format!("component App\n  view\n    iframe src=\"https://example.com/\" {setting}\n");
        let (dir, plan, _) =
            compile_app(r#"{"app":{"id":"dev.exact.alarm","name":"Tab"}}"#, &source);
        let out = dir.path().join("staged");
        stage_android_native_views(&plan, &dir.path().join("app"), &out).unwrap();
        let holds = std::fs::read_dir(&out).into_iter().flatten().any(|file| {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            let name = b"androidx/webkit/ProfileStore.class";
            bytes.windows(name.len()).any(|at| at == name)
        });
        assert_eq!(holds, linked, "{setting}");
    }
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn rust_through_generated_calls() {
    run_generated_calls("../android-runtime", "notes", "exact.android.RustTestKt");
    a_swapped_id_does_not_compile();
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn supabase_through_generated_calls() {
    let dir = tempfile::tempdir().unwrap();
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../hybrid/tests");
    let staged = dir.path().join("supabase");
    stage_package(&tests.join("fixtures/supabase"), &staged);
    let provider = staged.join("provider_supabase/Provider.kt");
    let source = std::fs::read_to_string(&provider).unwrap();
    let named = source
        .replace("replace-with-project-ref", "project")
        .replace("replace-with-publishable-key", "sb_publishable_test");
    assert_ne!(source, named);
    std::fs::write(&provider, named).unwrap();
    let jvm = tests.join("jvm");
    let doubles = [jvm.join("SupabaseTest.kt"), jvm.join("supabase")];
    run_staged(&staged, "exact.local.supabase.SupabaseTest", &doubles);
}

fn a_swapped_id_does_not_compile() {
    let dir = tempfile::tempdir().unwrap();
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/android-runtime/tests");
    let staged = dir.path().join("notes");
    stage_package(&tests.join("notes"), &staged);
    let provider = staged.join("provider_clock/Clock.kt");
    let source = std::fs::read_to_string(&provider).unwrap();
    let swapped = source.replace("Moved(card, destination,", "Moved(destination, card,");
    assert_ne!(source, swapped);
    std::fs::write(&provider, swapped).unwrap();
    let jdk = tools::Jdk::resolve(&["java"]);
    let output = compile_generated_calls(&jdk, &staged, &[tests.join("android")])
        .output()
        .unwrap();
    let reason = String::from_utf8_lossy(&output.stderr);
    let mismatch = "actual type is 'ExactId_Deck', but 'ExactId_Card' was expected";
    assert!(reason.contains(mismatch), "{reason}");
}

fn run_generated_calls(package: &str, app: &str, main: &str) {
    run_with_doubles(package, app, main, &["android"]);
}

/// Compiles an app's staged modules with the doubles beside it, then runs `main` in the Java VM.
fn run_with_doubles(package: &str, app: &str, main: &str, doubles: &[&str]) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixtures = root
        .join("../../modules/packages")
        .join(package)
        .join("tests");
    let staged = dir.path().join(app.replace('/', "-"));
    let app = fixtures.join(app);
    stage_package(&app, &staged);
    build_for_java(&android_plan(&app), &app, dir.path());
    let doubles: Vec<_> = doubles.iter().map(|name| fixtures.join(name)).collect();
    run_staged(&staged, main, &doubles);
}

fn staged_jars(staged: &std::path::Path) -> impl Iterator<Item = std::path::PathBuf> {
    std::fs::read_dir(staged)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jar"))
}

fn run_staged(staged: &std::path::Path, main: &str, doubles: &[std::path::PathBuf]) {
    let jdk = tools::Jdk::resolve(&["java"]);
    let sdk = tools::android_jar(36, true);
    let stdlib = tools::kotlin(&jdk).1;
    let dir = staged.parent().unwrap();
    let compile = compile_generated_calls(&jdk, staged, doubles);
    let mut run = jdk.command("java");
    run.current_dir(dir)
        .arg("-Djava.library.path=libraries")
        .args(doubles.first().map(|double| {
            let mut fixtures = std::ffi::OsString::from("-Dfixtures=");
            fixtures.push(double.parent().unwrap());
            fixtures
        }))
        .arg("-cp")
        .arg(
            std::env::join_paths(
                [dir.join("classes"), stdlib, sdk]
                    .into_iter()
                    .chain(staged_jars(staged)),
            )
            .unwrap(),
        )
        .arg(main);
    for mut command in [compile, run] {
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            tools::diagnostic(&output.stderr)
        );
    }
}

/// Compiles staged modules with the host's interfaces and `doubles` into `classes` beside them.
fn compile_generated_calls(
    jdk: &tools::Jdk,
    staged: &std::path::Path,
    doubles: &[std::path::PathBuf],
) -> std::process::Command {
    let host = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../hybrid/app/src/main/java/exact/android");
    let (kotlinc, stdlib) = tools::kotlin(jdk);
    let mut compile = kotlinc();
    compile
        .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
        .arg(
            std::env::join_paths(
                [tools::android_jar(36, true), stdlib]
                    .into_iter()
                    .chain(staged_jars(staged)),
            )
            .unwrap(),
        )
        .arg("-d")
        .arg(staged.with_file_name("classes"))
        .arg(staged)
        .arg(host.join("nativeviews/ExactNativeApi.kt"))
        .arg(host.join("localcalls/ExactLocalCalls.kt"))
        .args(doubles);
    compile
}

#[test]
#[ignore = "requires Android SDK and Kotlin"]
fn the_account_of_an_app_with_restore_states_compiles() {
    let app = include_str!("../../hybrid/tests/fixtures/account/app.json");
    let source = include_str!("../../hybrid/tests/fixtures/account/app.contract");
    let source = source.replacen("App:\n", "App:\n  state tab = 0 restore\n", 1);
    let (dir, plan, _) = compile_app(app, &source);
    let staged = dir.path().join("staged");
    stage_android_native_views(&plan, &dir.path().join("app"), &staged).unwrap();
    let test = dir.path().join("Authorization.kt");
    std::fs::write(
        &test,
        r#"package exact.android.app
fun main() {
    val entry = Class.forName("exact.android.app.GeneratedLocalCalls")
        .getDeclaredConstructor().newInstance() as exact.android.ExactOperationEntry
    val account = entry.javaClass.getDeclaredField("account").apply { isAccessible = true }.get(entry)
    val field = Account::class.java.getDeclaredField("login").apply { isAccessible = true }
    field.set(account, Login("reader", "test"))
    val url = "https://example.org/me"
    check(entry.authorization("auth.access_token", url)?.value() == "Bearer test")
    check(entry.authorization("other", url) == null)
    check(entry.authorization("auth.access_token", "https://other.example/me") == null)
    val login = Login("reader", "test", 100)
    val resource = "https://example.org/books"
    check(login.allows(resource, "https://EXAMPLE.org:443/me"))
    check(login.value(99) == "Bearer test")
    check(login.value(100) == null)
    check(Login().value(1) == null)
    for (url in listOf("https://example.org:444/", "http://example.org/",
        "https://example.org@other.test/", "https://example.org.other.test/", "invalid")) {
        check(!login.allows(resource, url))
    }
}
"#,
    )
    .unwrap();
    run_staged(
        &staged,
        "exact.android.app.AuthorizationKt",
        &[
            activity_types(dir.path()),
            test,
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../hybrid/tests/jvm/streams/SystemClock.kt"),
        ],
    );
}

#[test]
#[ignore = "requires Android SDK and Kotlin"]
fn fit_caption_keeps_whole_lines() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/reference/docs/patterns/dashboard/chart");
    let staged = dir.path().join("chart");
    stage_package(&app, &staged);
    std::fs::write(
        staged.join("Choices.kt"),
        r#"
package exact.local.fit_caption

fun main() {
    val choices = listOf(listOf("24", "Week"), listOf("24"))
    fun choose(width: Int) = caption(choices, width) { it.length * 10f }
    check(choose(40) == "24\nWeek")
    check(choose(39) == "24")
    check(choose(8) == "24")
    check(ink(true) == android.graphics.Color.WHITE)
    check(ink(false) == android.graphics.Color.BLACK)
}
"#,
    )
    .unwrap();
    run_staged(
        &staged,
        "exact.local.fit_caption.ChoicesKt",
        &[activity_types(dir.path())],
    );
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn bluetooth_virtual_sensor() {
    run_generated_calls(
        "bluetooth",
        "strap",
        "exact.modules.exact_bluetooth.SensorKt",
    );
}

#[test]
fn bluetooth_only_requests_location_on_old_android() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (app, used) in [
        ("modules/packages/bluetooth/tests/strap", true),
        ("apps/hello", false),
    ] {
        let out = dir.path().join(if used { "strap" } else { "hello" });
        stage_package(&root.join(app), &out);
        assert_eq!(out.join("Bluetooth.kt").is_file(), used);
        assert_eq!(out.join("Central.kt").is_file(), used);
        if used {
            let xml = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
            assert!(xml.contains(r#"android.permission.BLUETOOTH_SCAN" android:usesPermissionFlags="neverForLocation""#),"{xml}");
            assert!(xml.contains("android.permission.BLUETOOTH_CONNECT"));
            for name in exact_module_schema::local::bluetooth::LEGACY {
                assert!(
                    xml.contains(&format!(r#"{name}" android:maxSdkVersion="30""#)),
                    "{xml}"
                );
            }
        }
    }
}

#[test]
fn bluetooth_location_explanation_follows_the_minimum_sdk() {
    let dir = tempfile::tempdir().unwrap();
    let app = &dir.path().join("app");
    std::fs::create_dir(app).unwrap();
    let strap = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/bluetooth/tests/strap");
    let mut config: serde_json::Value =
        serde_json::from_slice(&std::fs::read(strap.join("app.json")).unwrap()).unwrap();
    let location = "android.permission.ACCESS_FINE_LOCATION";
    config["permissions"]
        .as_object_mut()
        .unwrap()
        .remove(location);
    std::fs::copy(strap.join("app.contract"), app.join("app.contract")).unwrap();
    let plan = android_plan(&strap);
    for minimum in [30, 31] {
        config["host"]["android"]["minSdkVersion"] = minimum.into();
        std::fs::write(app.join("app.json"), config.to_string()).unwrap();
        let preflight = contract::preflight(app, Some("android"));
        let check = crate::check_manifests(&plan, app, minimum);
        let out = dir.path().join("staged");
        let stage = stage_android_native_views(&plan, app, &out);
        if minimum == 30 {
            assert!(preflight.unwrap_err()[0].remedy.contains(location));
            assert!(check.unwrap_err().contains(location));
            assert!(stage.unwrap_err().contains(location));
        } else {
            preflight.unwrap();
            check.unwrap();
            stage.unwrap();
            for file in ["AndroidManifest.xml", "calls.kt"] {
                let text = std::fs::read_to_string(out.join(file)).unwrap();
                assert!(text.contains("android.permission.BLUETOOTH_SCAN"));
                assert!(!text.contains(location));
            }
        }
    }
}

#[test]
#[ignore = "requires Gradle and the Android SDK"]
fn only_a_face_reader_links_the_detector() {
    if ran_with_kotlin("native_views_tests::only_a_face_reader_links_the_detector") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (app, reads) in [
        ("modules/packages/vision/tests/visitor", true),
        ("apps/hello", false),
    ] {
        let out = dir.path().join(if reads { "visitor" } else { "hello" });
        crate::native_views::stage_or_check(
            &android_plan(&root.join(app)),
            &root.join(app),
            Some(&out),
            None,
            true,
        )
        .unwrap();
        if reads {
            let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
            assert!(manifest.contains("face.internal.FaceRegistrar"));
            assert!(!manifest.contains("android.permission.INTERNET"));
            let source = std::fs::read_to_string(out.join("Faces.kt")).unwrap();
            assert!(source.contains(r#"listOf<String>("app:/data")"#));
        }
        assert_eq!(out.join("Faces.kt").is_file(), reads);
        assert_eq!(out.join("jni/libface_detector_v2_jni.so").is_file(), reads);
    }
}

#[test]
fn face_reader_pins_only_the_folders_it_can_read() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/vision/tests/visitor");
    let plan = android_plan(&fixture);
    let app = tempfile::tempdir().unwrap();
    let manifest = std::fs::read_to_string(fixture.join("app.json")).unwrap();
    let record = |grant: &str| {
        std::fs::write(
            app.path().join("app.json"),
            manifest.replace("fs.read app:/data", grant),
        )
        .unwrap();
        crate::native_views::push::record(app.path(), &plan)
            .unwrap()
            .unwrap()
    };
    let installed = record("fs.read app:/data");
    assert_ne!(installed, record("fs.read app:/tmp"));
    for (grant, prefix) in [
        ("app:/", "app:"),
        ("app:/data/visitor.jpg", "app:/data/visitor.jpg"),
    ] {
        assert_ne!(installed, record(&format!("fs.read {grant}")));
        let grants = exact_module_schema::local::vision::folders(app.path()).unwrap();
        assert_eq!(grants, [prefix.to_owned()].into());
    }
    assert_eq!(record("fs.write app:/tmp"), record("fs.write app:/data"));
}
