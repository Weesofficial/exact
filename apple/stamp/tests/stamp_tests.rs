//! W1 seeded refusal, portability, plist, and empirical LLP 1172.010 Q1 corpus tests
//! for `exact-apple-stamp` (`LLP 1242` D2–D4, D6).

use exact_apple_stamp::classify::{classify, ClassifyRequest, DevelopmentHost, PlanClassification};
use exact_apple_stamp::host_manifest::{
    current_kernel_schema_digest, HostPackManifest, HostTemplate, PlanFormatContract,
    RequiredPrivacyApi, SdkMetadata, HOST_MANIFEST_REL_PATH, HOST_MANIFEST_SCHEMA_VERSION,
};
use exact_apple_stamp::plist::{
    render_info_plist, validate_apple_version, validate_bundle_id, xml_escape, PlistOptions,
};
use exact_apple_stamp::stamp::{stamp, StampRequest};
use exact_apple_stamp::{SdkTarget, StepPhase};
use exact_module_schema::closure::{ArtifactKind, ArtifactSurfaceSet};
use exact_toolchain_api::{HostBuildMode, HostEnvironment, Target};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

#[path = "stamp_tests/admission.rs"]
mod admission;
#[path = "stamp_tests/delivery.rs"]
mod delivery;
#[path = "stamp_tests/fields.rs"]
mod fields;
#[path = "stamp_tests/fresh_entry.rs"]
mod fresh_entry;
#[path = "stamp_tests/materials.rs"]
mod materials;
#[path = "stamp_tests/popovers.rs"]
mod popovers;
#[path = "stamp_tests/rotation.rs"]
mod rotation;
#[path = "stamp_tests/signing.rs"]
mod signing;
#[path = "stamp_tests/svg_images.rs"]
mod svg_images;

const APPS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps");
const COMMIT_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const COMMIT_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn write_hello_app(dir: &Path, app_json: serde_json::Value) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("app.contract"),
        "component Hello:\n  view:\n    text \"Hello world\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("app.json"),
        serde_json::to_vec_pretty(&app_json).unwrap(),
    )
    .unwrap();
}

#[test]
fn seeded_world_and_canvas_block_stamping_independently() {
    let app = TempDir::new().unwrap();
    for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
        let host = HostPackManifest::default_for(sdk);
        let request = ClassifyRequest {
            app_dir: app.path(),
            overrides: Default::default(),
            sdk,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            development_host: Some(DevelopmentHost {
                manifest: &host,
                part_pin: None,
            }),
        };
        for (worlds, declared) in [
            (serde_json::json!({}), false),
            (serde_json::json!({"world": "chronobounce"}), true),
            (serde_json::json!({"world": "exact-game-plant-life"}), true),
        ] {
            write_hello_app(
                app.path(),
                serde_json::json!({
                    "app": {"id": "org.example.game", "name": "Game"}, "worlds": worlds
                }),
            );
            let plain = classify(&request).unwrap();
            assert_eq!(plain.stampable, !declared, "{sdk:?} {worlds}");
            assert!(!plain.module_link);
            fs::write(
                app.path().join("app.contract"),
                "component Game:\n  view:\n    canvas surface=world() width=100 height=100\n",
            )
            .unwrap();
            let canvas = classify(&request).unwrap();
            assert!(!canvas.stampable && !canvas.module_link);
            for (plan, has_canvas) in [(plain, false), (canvas, true)] {
                let reasons = plan.native_reasons;
                assert_eq!(
                    reasons.iter().any(|r| r.kind == "canvas_surface"),
                    has_canvas
                );
                let world = reasons.iter().find(|r| r.key.as_deref() == Some("/worlds"));
                assert_eq!(
                    world.map(|r| (r.kind.as_str(), r.path.as_deref())),
                    declared.then_some(("world_unlinked", Some("app.json"))),
                    "{sdk:?} {worlds} {reasons:?}"
                );
            }
        }
    }
}

fn build_host_pack(dir: &Path, sdk: SdkTarget, commit: &str, engine: &str) -> HostPackManifest {
    let host_id = match sdk {
        SdkTarget::Device => "dev-device",
        SdkTarget::Simulator => "dev-sim",
    };
    let bundle_rel = format!("apple/{host_id}/Hello.app");
    let bundle_dir = dir.join(&bundle_rel);
    fs::create_dir_all(&bundle_dir).unwrap();
    let exec_bytes = &admission::executable(sdk, &["__text"], false);
    let exec_path = bundle_dir.join("Hello");
    fs::write(&exec_path, exec_bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exec_path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(bundle_dir.join("PkgInfo"), b"APPL????").unwrap();
    let ledger_rel = format!("apple/{host_id}/ledger.json");
    let mut base_ledger = BTreeMap::new();
    base_ledger.insert("swift:ExactHello".to_string(), 120_000u64);
    fs::write(
        dir.join(&ledger_rel),
        serde_json::to_vec_pretty(&base_ledger).unwrap(),
    )
    .unwrap();

    let manifest = HostPackManifest {
        schema_version: HOST_MANIFEST_SCHEMA_VERSION,
        commit: commit.into(),
        target: sdk.artifact_target().into(),
        plan_format_version: exact_plan::FORMAT_VERSION,
        plan_format_contract: PlanFormatContract::current(),
        kernel_schema_digest: current_kernel_schema_digest(),
        sdk: SdkMetadata::default_for(sdk),
        hosts: vec![HostTemplate {
            id: host_id.into(),
            flavor: "development".into(),
            engine: engine.into(),
            style_column: "web".into(),
            bundle_dir: bundle_rel,
            executable_name: "Hello".into(),
            executable_sha256: format!("{:x}", Sha256::digest(exec_bytes)),
            host_bytes: exec_bytes.len() as u64,
            core_admission_digest: (engine == "core")
                .then(|| exact_apple_stamp::manifest_impact::CORE_ADMISSION_DIGEST.to_string()),
            materials: false,
            scroll_policy: false,
            view_margins: false,
            system_bars: false,
            gesture_bridge: false,
            svg_vectors: false,
            images: false,
            custom_fonts: false,
            surface_set: ArtifactSurfaceSet {
                artifact_kind: ArtifactKind::MainExecutable,
                artifact_id: host_id.into(),
                entries: BTreeSet::new(),
                surface_digest: format!("{:x}", Sha256::digest(b"[]")),
            },
            required_privacy_apis: vec![RequiredPrivacyApi {
                category: "NSPrivacyAccessedAPICategorySystemBootTime".into(),
                reasons: vec!["35F9.1".into()],
            }],
            ledger_path: Some(ledger_rel),
            symbols_id: Some(format!("exact-symbols-{host_id}-{commit}.tar.zst")),
        }],
    };
    let manifest_path = dir.join(HOST_MANIFEST_REL_PATH);
    fs::create_dir_all(manifest_path.parent().unwrap()).unwrap();
    fs::write(manifest_path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    manifest
}

#[test]
fn seeded_unknown_manifest_key_fails_closed_at_every_scope() {
    let manifest = HostPackManifest::default_for(SdkTarget::Device);
    let cases = [
        (
            serde_json::json!({
                "name": "Hello",
                "app": { "id": "com.exact.hello", "name": "Hello" },
                "unexpected_top_key": true
            }),
            "/unexpected_top_key",
        ),
        (
            serde_json::json!({
                "name": "Hello",
                "app": { "id": "com.exact.hello", "name": "Hello", "rogue": 1 }
            }),
            "/app/rogue",
        ),
        (
            serde_json::json!({
                "name": "Hello",
                "app": { "id": "com.exact.hello", "name": "Hello" },
                "host": { "ios": { "rogueIosFlag": true } }
            }),
            "/host/ios/rogueIosFlag",
        ),
        (
            serde_json::json!({
                "name": "Hello",
                "app": { "id": "com.exact.hello", "name": "Hello" },
                "host": { "plan9": {} }
            }),
            "/host/plan9",
        ),
    ];

    for (app_json, want_pointer) in cases {
        let tmp = TempDir::new().unwrap();
        write_hello_app(tmp.path(), app_json);
        let result = classify(&ClassifyRequest {
            app_dir: tmp.path(),
            overrides: Default::default(),
            sdk: SdkTarget::Device,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            development_host: Some(DevelopmentHost {
                manifest: &manifest,
                part_pin: None,
            }),
        });
        let res = match result {
            Ok(classified) => classified,
            Err(err) => {
                assert_eq!(err.code, "stamp.manifest-invalid");
                assert!(err.message.contains(want_pointer), "{err}");
                continue;
            }
        };
        assert!(
            !res.stampable,
            "unknown key {want_pointer} must fail closed"
        );
        assert!(
            res.native_reasons
                .iter()
                .any(|r| r.kind == "unknown_manifest_key" && r.key.as_deref() == Some(want_pointer)),
            "expected unknown_manifest_key at {want_pointer}, got {:?}",
            res.native_reasons
        );
    }
}

#[test]
fn seeded_native_blockers_and_raw_plist_entitlements_refused() {
    let manifest = HostPackManifest::default_for(SdkTarget::Device);
    let cases = [
        (
            serde_json::json!({
                "name": "Hello",
                "app": { "id": "com.exact.hello", "name": "Hello" },
                "deploy": { "store": { "ios": "A" } }
            }),
            "ota_store_requires_native_binary",
        ),
        (
            serde_json::json!({
                "name": "Hello",
                "app": { "id": "com.exact.hello", "name": "Hello" },
                "link": ["sqlite"]
            }),
            "sqlite_unlinked",
        ),
        (
            serde_json::json!({
                "name": "Hello",
                "app": { "id": "com.exact.hello", "name": "Hello" },
                "host": { "ios": { "infoPlist": { "Foo": "Bar" } } }
            }),
            "raw_plist_or_entitlements_refused",
        ),
        (
            serde_json::json!({
                "name": "Hello",
                "app": { "id": "com.exact.hello", "name": "Hello" },
                "host": { "ios": { "entitlements": { "aps-environment": "development" } } }
            }),
            "raw_plist_or_entitlements_refused",
        ),
        (
            serde_json::json!({
                "name": "Hello",
                "app": { "id": "com.exact.hello", "name": "Hello" },
                "typescript": { "placement": "main" }
            }),
            "ibex_runtime_unlinked",
        ),
    ];

    for (app_json, want_kind) in cases {
        let tmp = TempDir::new().unwrap();
        write_hello_app(tmp.path(), app_json);
        let res = classify_template(tmp.path(), SdkTarget::Device, &manifest);
        assert!(!res.stampable, "expected {want_kind} to block stamping");
        assert!(
            res.native_reasons.iter().any(|r| r.kind == want_kind),
            "expected {want_kind}, got {:?}",
            res.native_reasons
        );
    }
}

#[test]
fn page_status_in_a_dataset_keeps_gesture_keys_distinct_from_values() {
    for (attribute, expected) in [
        (r#"data-title="exact-gesture""#, false),
        (r#"gesture="detents(translate, 0, 300)""#, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  resource feed = catalog(cursor)
    pages cursor: string
    next page => some(page)
    limit 3
    as shape string
  view:
    column data-more=(hasMore(feed) ? "yes" : "no") {attribute}:
      text "Feed"
"#
        ))
        .unwrap();
        assert_eq!(
            exact_apple_stamp::gesture::needs_gesture_bridge(&plan),
            expected
        );
    }
}

#[test]
fn plan_grants_include_only_reachable_clipboard_writes() {
    let source = r#"component App:
  action copy:
    copyText("Diary")
  view:
    button "Copy" press=copy
"#;
    for (source, required) in [
        (source.to_owned(), true),
        (source.replace(" press=copy", ""), false),
    ] {
        let plan = contract::compile(&source).unwrap();
        let grants = exact_apple_stamp::plist::derive_plan_grants(&plan);
        assert_eq!(grants.contains("clipboard.write"), required);
    }
}

fn classify_template(
    app_dir: &Path,
    sdk: SdkTarget,
    manifest: &HostPackManifest,
) -> PlanClassification {
    classify(&ClassifyRequest {
        app_dir,
        overrides: Default::default(),
        sdk,
        host_target: Target::LinuxX64,
        host_env: HostEnvironment::default(),
        development_host: Some(DevelopmentHost {
            manifest,
            part_pin: None,
        }),
    })
    .unwrap()
}

#[test]
fn seeded_module_link_reports_missing_readers_on_current_and_older_hosts() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"org.example.copy","name":"Copy"},"grants":["clipboard.write"]}),
    );
    let check = |view: &str, missing: Option<&str>| {
        let source = format!(
            r#"component App:
  action copy:
    copyText("Diary")
  action move(dx: number, dy: number):
    copyText("Diary")
  view:
    {view}
"#
        );
        fs::write(app.path().join("app.contract"), source).unwrap();
        for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
            let mut host = HostPackManifest::default_for(sdk);
            for current in [true, false] {
                host.hosts[0].gesture_bridge = current;
                host.hosts[0].materials = current;
                host.hosts[0].images = current;
                host.hosts[0].custom_fonts = current;
                let result = classify_template(app.path(), sdk, &host);
                assert!(!result.stampable);
                assert_eq!(
                    result.module_link,
                    missing.is_none(),
                    "{sdk:?} {current} {view}"
                );
                let mut gaps = result
                    .native_reasons
                    .iter()
                    .filter(|r| r.detail.contains("module SDK"));
                let gap = gaps.next();
                assert_eq!(
                    gap.map(|r| r.kind.as_str()),
                    missing,
                    "{:?}",
                    result.native_reasons
                );
                assert!(gap.is_none_or(|r| r.detail.contains("source")));
                assert!(gaps.next().is_none());
            }
        }
    };
    let button = r#"button "Copy" press=copy"#;
    let gesture = Some("gesture_bridge_unsupported");
    let fonts = Some("custom_fonts_unsupported");
    check(button, None);
    check(
        r#"button "Copy" press=copy backgroundMaterial="glass""#,
        Some("material_unsupported"),
    );
    check(
        r#"view gesture="swipe(both, knee=28, commit=56)" swiperight=copy"#,
        gesture,
    );
    check("view pan=move", gesture);
    check(
        r#"column:
      button "Copy" press=copy
      Card(active=false)
component Card:
  props:
    active: bool
  action roll:
    haptic("success")
  view:
    if active:
      view gesture="swipe(both, knee=28, commit=56)" swiperight=roll
    else:
      text "Static""#,
        gesture,
    );
    check(
        r#"column:
      button "Copy" press=copy
      image "assets/sample.png" aria-label="Die""#,
        Some("images_unsupported"),
    );
    check(
        r#"button "Copy" press=copy font-family="DejaVu Sans""#,
        fonts,
    );
    fs::create_dir_all(app.path().join("assets/fonts")).unwrap();
    fs::write(app.path().join("assets/fonts/Local.ttf"), b"font").unwrap();
    check(button, fonts);
}

#[test]
fn loaded_scroll_policies_require_a_capable_template() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"com.example.ports","name":"Ports"}}),
    );
    let scroll = "scroll_policy";
    let margins = "view_margins";
    let bars = "system_bars";
    for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
        let current = HostPackManifest::default_for(sdk);
        for missing in [None, Some(scroll), Some(margins), Some(bars)] {
            let mut data = serde_json::to_value(&current).unwrap();
            if let Some(key) = missing {
                data["hosts"][0].as_object_mut().unwrap().remove(key);
            }
            let manifest = &serde_json::from_value(data).unwrap();
            for (required, declaration) in [
                ("", ""),
                ("", r#"status-bar-animation="fade""#),
                (bars, r#"status-bar-style="auto""#),
                (bars, "system-bars-hidden=false"),
                (scroll, r#"-exact-scroll-content-inset="12px 0 -3px""#),
                (scroll, r#"-exact-scroll-inset-adjustment="never""#),
                (scroll, r#"-exact-scroll-indicator-adjustment="none""#),
                (
                    scroll,
                    r#"-exact-scroll-vertical-indicator-insets="1px 2px""#,
                ),
                (
                    scroll,
                    r#"-exact-scroll-horizontal-indicator-insets="3px 4px""#,
                ),
                (margins, r#"-exact-layout-margins="12""#),
                (margins, r#"-exact-directional-layout-margins="0 30 0 5""#),
                (
                    margins,
                    r#"-exact-preserves-superview-layout-margins="true""#,
                ),
                (
                    margins,
                    r#"-exact-insets-layout-margins-from-safe-area="false""#,
                ),
                (
                    margins,
                    r#"-exact-respects-system-minimum-layout-margins="false""#,
                ),
            ] {
                let source = format!("component App\n  view\n    scroll height=200 {declaration}\n      text \"Row\"\n");
                fs::write(app.path().join("app.contract"), source).unwrap();
                let result = classify_template(app.path(), sdk, manifest);
                let accepted = missing != Some(required);
                assert_eq!(
                    result.stampable, accepted,
                    "{sdk:?} {declaration} {:?}",
                    result.native_reasons
                );
                assert_eq!(
                    result
                        .native_reasons
                        .iter()
                        .any(|r| r.kind == format!("{required}_unlinked")),
                    !accepted
                );
            }
        }
    }
}

#[test]
fn development_hosts_refuse_unlinked_features() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"com.example.list","name":"List"}}),
    );
    for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
        let manifest = HostPackManifest::default_for(sdk);
        fs::write(
            app.path().join("app.contract"),
            include_str!("../../../host/linux/tests/split.contract"),
        )
        .unwrap();
        let split = classify_template(app.path(), sdk, &manifest);
        assert!(!split.stampable, "{sdk:?}");
        assert!(split
            .native_reasons
            .iter()
            .any(|r| r.kind == "split_reader_unlinked" && r.detail.contains("splitCollapsed")));
        for (start, extra, refusal) in [
            ("start", "", None),
            ("end", "", Some("list_placement_unlinked")),
            (
                "start",
                r#"orientationlock="current""#,
                Some("orientationlock_unlinked"),
            ),
            ("start", r#"wakelock="screen""#, Some("wakelock_unlinked")),
        ] {
            let source = format!(
                r#"component App
  view
    list virtualized=true listStyle="none" height=200 scroll-start="{start}" scrollFollowEnd=true {extra}
      for i in range(40) key=i
        row height=40
          text `Row ${{i}}`
"#
            );
            fs::write(app.path().join("app.contract"), source).unwrap();
            let result = classify_template(app.path(), sdk, &manifest);
            assert_eq!(
                result.stampable,
                refusal.is_none(),
                "{sdk:?} {:?}",
                result.native_reasons
            );
            if let Some(expected) = refusal {
                assert!(
                    result.native_reasons.iter().any(|r| r.kind == expected),
                    "{sdk:?} {:?}",
                    result.native_reasons
                );
            }
        }
        fs::write(
            app.path().join("app.contract"),
            "component App\n  view\n    audio \"app:/assets/song.mp3\" paused=true\n",
        )
        .unwrap();
        let audio = classify_template(app.path(), sdk, &manifest);
        assert!(!audio.stampable);
        assert!(audio
            .native_reasons
            .iter()
            .any(|r| r.kind == "audio_unlinked"));
    }
}

#[test]
fn seeded_legacy_templates_refuse_gestures_but_allow_haptic_cues() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"com.example.test","name":"Test"}}),
    );
    let source = app.path().join("app.contract");
    let reorder = r#"component App
  state rows = ["a", "b"]
  action moved(item: string, before: option<string>)
    rows = rows
  view
    list id="items" virtualized=true height=200 reorderdrop=moved
      for n in rows key=n
        column reorderFor="items" height=40
          text n
"#;
    for (sdk, engine) in [
        (SdkTarget::Simulator, "interim"),
        (SdkTarget::Device, "core"),
    ] {
        let pack = TempDir::new().unwrap();
        let out = TempDir::new().unwrap();
        let manifest = build_host_pack(pack.path(), sdk, COMMIT_A, engine);
        let req = StampRequest {
            app_dir: app.path(),
            out_dir: out.path(),
            host_pack_dir: pack.path(),
            sdk,
            host_target: Target::MacArm64,
            host_env: HostEnvironment::default(),
            expected_commit: Some(COMMIT_A),
            allow_unpinned_host_pack: false,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        };
        let classify_app = || {
            classify(&ClassifyRequest {
                app_dir: app.path(),
                overrides: Default::default(),
                sdk,
                host_target: req.host_target,
                host_env: HostEnvironment::default(),
                development_host: Some(DevelopmentHost {
                    manifest: &manifest,
                    part_pin: None,
                }),
            })
            .unwrap()
        };
        fs::write(&source, "component App\n  action tap\n    haptic(\"success\")\n  view\n    button \"exact-gesture\" press=tap\n").unwrap();
        assert!(classify_app().stampable);
        let product = stamp(&req, |_| {}).unwrap();
        let plan = product.bundle_path.join("hello.plan");
        let before = fs::read(&plan).unwrap();
        for text in [
            "component App\n  view\n    column gesture=\"detents(translate, 0, 300)\"\n      text \"Sheet\"\n",
            r#"component App
  state sheetPx = 140
  action resize(height: number, velocity: number)
    sheetPx = height
  view
    column id="sheet" height=sheetPx
      column heightDragFor="sheet" heightrelease=resize
        text "Resize"
"#,
            r#"component App
  state shown = 0
  action geometry(w: number, h: number, pw: number, ph: number)
    shown = w
  action release(x: number, y: number, scale: number, vx: number, vy: number, vs: number)
    shown = scale
  view
    column overflow="hidden"
      column id="photo" width="100%" height="100%" box-sizing="border-box"
        column transformDragFor="photo" transformgeometry=geometry transformrelease=release
          text "Move"
"#,
            r#"component App:
  state x = 0
  action shift(dx: number, dy: number):
    x = x + dx
  view:
    view pan=shift
"#,
            reorder,
        ] {
            fs::write(&source, text).unwrap();
            let result = classify_app();
            assert!(!result.stampable, "{sdk:?} lacks a gesture bridge");
            assert!(result.native_reasons.iter().any(|r| r.kind == "gesture_bridge_unsupported"));
            let error = stamp(&req, |_| {}).unwrap_err();
            assert_eq!(error.code, "stamp.not-stampable");
            assert_eq!(fs::read(&plan).unwrap(), before);
        }
    }
}

#[test]
fn seeded_release_flavor_always_refuses_stamping_on_minimal_app() {
    let tmp = TempDir::new().unwrap();
    write_hello_app(
        tmp.path(),
        serde_json::json!({
            "name": "Hello",
            "app": { "id": "com.exact.hello", "name": "Hello" }
        }),
    );
    let manifest = HostPackManifest::default_for(SdkTarget::Device);
    let dev = classify_template(tmp.path(), SdkTarget::Device, &manifest);
    assert!(dev.stampable);
    assert_eq!(dev.build_mode, Some(HostBuildMode::LocalStampPrebuiltHost));

    let rel = classify(&ClassifyRequest {
        app_dir: tmp.path(),
        overrides: Default::default(),
        sdk: SdkTarget::Device,
        host_target: Target::LinuxX64,
        host_env: HostEnvironment::default(),
        development_host: None,
    })
    .unwrap();
    assert!(!rel.stampable);
    assert!(rel
        .native_reasons
        .iter()
        .any(|r| r.kind == "release_requires_catalogue_link"));
    assert_eq!(rel.build_mode, None);
}

#[test]
fn seeded_host_abi_digest_and_commit_mismatches_are_refused() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({
            "name": "Hello",
            "app": { "id": "com.exact.hello", "name": "Hello" }
        }),
    );

    // 1. Mismatched kernel_schema_digest is NEVER bypassable.
    let pack = TempDir::new().unwrap();
    let mut m = build_host_pack(pack.path(), SdkTarget::Device, COMMIT_A, "core");
    m.kernel_schema_digest = "0000000000000000".into();
    fs::write(
        pack.path().join(HOST_MANIFEST_REL_PATH),
        serde_json::to_vec_pretty(&m).unwrap(),
    )
    .unwrap();
    let out = TempDir::new().unwrap();
    let err = stamp(
        &StampRequest {
            app_dir: app.path(),
            host_pack_dir: pack.path(),
            out_dir: out.path(),
            sdk: SdkTarget::Device,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            expected_commit: Some(COMMIT_A),
            allow_unpinned_host_pack: true,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        },
        |_| {},
    )
    .unwrap_err();
    assert_eq!(err.code, "stamp.abi-mismatch");

    // 2. Mismatched executable_sha256 is NEVER bypassable.
    let pack = TempDir::new().unwrap();
    build_host_pack(pack.path(), SdkTarget::Device, COMMIT_A, "core");
    fs::write(
        pack.path().join("apple/dev-device/Hello.app/Hello"),
        b"tampered",
    )
    .unwrap();
    let err = stamp(
        &StampRequest {
            app_dir: app.path(),
            host_pack_dir: pack.path(),
            out_dir: out.path(),
            sdk: SdkTarget::Device,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            expected_commit: Some(COMMIT_A),
            allow_unpinned_host_pack: true,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        },
        |_| {},
    )
    .unwrap_err();
    assert_eq!(err.code, "stamp.executable-digest-mismatch");

    // 3. Mismatched commit refused by default, allowed with --allow-unpinned-host-pack.
    let pack = TempDir::new().unwrap();
    build_host_pack(pack.path(), SdkTarget::Device, COMMIT_A, "core");
    let err = stamp(
        &StampRequest {
            app_dir: app.path(),
            host_pack_dir: pack.path(),
            out_dir: out.path(),
            sdk: SdkTarget::Device,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            expected_commit: Some(COMMIT_B),
            allow_unpinned_host_pack: false,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        },
        |_| {},
    )
    .unwrap_err();
    assert_eq!(err.code, "stamp.commit-mismatch");

    let unpinned = stamp(
        &StampRequest {
            app_dir: app.path(),
            host_pack_dir: pack.path(),
            out_dir: out.path(),
            sdk: SdkTarget::Device,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            expected_commit: Some(COMMIT_B),
            allow_unpinned_host_pack: true,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        },
        |_| {},
    )
    .unwrap();
    assert!(unpinned.product.unpinned_host_pack);
    assert!(unpinned.cohort.unpinned_host_pack);

    // 4. _CodeSignature inside host template is refused.
    let pack = TempDir::new().unwrap();
    build_host_pack(pack.path(), SdkTarget::Device, COMMIT_A, "core");
    fs::create_dir_all(
        pack.path()
            .join("apple/dev-device/Hello.app/_CodeSignature"),
    )
    .unwrap();
    fs::write(
        pack.path()
            .join("apple/dev-device/Hello.app/_CodeSignature/CodeResources"),
        b"<plist/>",
    )
    .unwrap();
    let err = stamp(
        &StampRequest {
            app_dir: app.path(),
            host_pack_dir: pack.path(),
            out_dir: out.path(),
            sdk: SdkTarget::Device,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            expected_commit: Some(COMMIT_A),
            allow_unpinned_host_pack: false,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        },
        |_| {},
    )
    .unwrap_err();
    assert_eq!(err.code, "stamp.signed-template-refused");

    // 5. Format-7 PlanFormatContract rejects plans needing an unadmitted optional table.
    let base_only_contract = PlanFormatContract::for_admitted_mask(exact_plan::table_id::BASE_MASK);
    let routed_plan = contract::compile(
        "routes nav:\n  home \"/\" Home\n  item \"/item/:id: uint\" Item\ncomponent App:\n  view:\n    column:\n      outlet\ncomponent Home:\n  view:\n    text \"home\"\ncomponent Item(id: number):\n  view:\n    text `${id}`\n",
    )
    .unwrap();
    let err = base_only_contract.admits_plan(&routed_plan).unwrap_err();
    assert_eq!(err.code, "stamp.abi-mismatch");
    assert!(err.message.contains("route_params"), "{err}");
    assert!(PlanFormatContract::current()
        .admits_plan(&routed_plan)
        .is_ok());
}

#[test]
fn seeded_xml_escaping_and_bundle_identity_validation() {
    assert_eq!(
        xml_escape("A & B <C> \"D\" 'E'"),
        "A &amp; B &lt;C&gt; &quot;D&quot; &apos;E&apos;"
    );
    assert!(validate_bundle_id("com.example.my-app").is_ok());
    assert!(validate_bundle_id("singlelabel").is_err());
    assert!(validate_bundle_id("com.example.bad id").is_err());
    assert!(validate_apple_version("CFBundleShortVersionString", "1.2.3").is_ok());
    assert!(validate_apple_version("CFBundleShortVersionString", "1.2.3.4").is_err());
    assert!(validate_apple_version("CFBundleVersion", "1a").is_err());

    let mut opts = PlistOptions::minimal("com.example.amp", "Alder & Spindle <Dev>");
    opts.display_name = Some("Alder & Spindle".into());
    let xml = render_info_plist(&opts);
    assert!(!xml.contains("INAlternativeAppNames"));
    assert!(xml.contains("Alder &amp; Spindle &lt;Dev&gt;"));
    assert!(xml.contains("<key>CFBundleDisplayName</key><string>Alder &amp; Spindle</string>"));
}

#[test]
fn seeded_protocol_routes_register_each_scheme_once_and_carry_their_templates() {
    let app = contract::Manifest {
        json: serde_json::json!({"host":{"ios":{"urlSchemes":["PocketLab-Exact"]}}}),
        ..contract::Manifest::default()
    };
    let plain = PlistOptions::minimal("com.example.lab", "Lab").with_url_schemes(&app);
    let unchanged = plain.clone().with_protocol_routes(BTreeMap::new());
    assert_eq!(render_info_plist(&unchanged), render_info_plist(&plain));
    assert!(!render_info_plist(&plain).contains("ExactProtocolRoutes"));
    let routes = BTreeMap::from([
        ("pocketlab-exact".to_owned(), "/open?u=%s".to_owned()),
        ("scan".to_owned(), "/scan?from=lab&u=%s".to_owned()),
    ]);
    let mut options = plain.with_protocol_routes(routes);
    options.add_url_scheme("EXACT3");
    let xml = render_info_plist(&options);
    assert!(
        xml.contains("<key>CFBundleURLSchemes</key><array><string>exact3</string><string>PocketLab-Exact</string><string>scan</string></array>"),
        "{xml}"
    );
    assert!(
        xml.contains("<key>ExactProtocolRoutes</key><dict><key>pocketlab-exact</key><string>/open?u=%s</string><key>scan</key><string>/scan?from=lab&amp;u=%s</string></dict>\n"),
        "{xml}"
    );
}

#[test]
fn seeded_status_bar_follows_the_manifest_across_builds() {
    let mut app = contract::Manifest::default();
    for hidden in [None, Some(true), Some(false)] {
        if let Some(value) = hidden {
            app.json = serde_json::json!({"host":{"ios":{"statusBarHidden":value}}});
        }
        let options =
            PlistOptions::minimal("com.example.gallery", "Gallery").with_app_preferences(&app);
        let plist = render_info_plist(&options);
        if hidden == Some(true) {
            assert!(plist.contains("<key>UIStatusBarHidden</key><true/>"));
            assert!(plist.contains("<key>UIViewControllerBasedStatusBarAppearance</key><false/>"));
        } else {
            assert!(!plist.contains("UIStatusBarHidden"));
            assert!(!plist.contains("UIViewControllerBasedStatusBarAppearance"));
        }
    }
}

#[test]
fn manifest_orientation_keeps_phone_and_tablet_policies_distinct() {
    let portrait = "UIInterfaceOrientationPortrait";
    let upside_down = "UIInterfaceOrientationPortraitUpsideDown";
    let left = "UIInterfaceOrientationLandscapeLeft";
    let right = "UIInterfaceOrientationLandscapeRight";
    let all = [portrait, upside_down, left, right];
    let xml_array = |key: &str, values: &[&str]| {
        let values = values
            .iter()
            .map(|v| format!("<string>{v}</string>"))
            .collect::<String>();
        format!("<key>{key}</key><array>{values}</array>")
    };
    for (word, phone) in [
        ("any", &all[..]),
        ("natural", &[portrait][..]),
        ("portrait", &[portrait, upside_down]),
        ("landscape", &[left, right]),
        ("portrait-primary", &[portrait]),
        ("portrait-secondary", &[upside_down]),
        ("landscape-primary", &[right]),
        ("landscape-secondary", &[left]),
    ] {
        let mut manifest = contract::Manifest::default();
        manifest.json["orientation"] = word.into();
        let mut options =
            PlistOptions::minimal("com.example.rotate", "Rotate").with_app_preferences(&manifest);
        let phone_key = "UISupportedInterfaceOrientations";
        let ipad_key = "UISupportedInterfaceOrientations~ipad";
        let plist = render_info_plist(&options);
        assert!(
            plist.contains(&xml_array(phone_key, phone)),
            "{word}: {plist}"
        );
        if phone != all {
            assert!(
                plist.contains(&xml_array(ipad_key, &all)),
                "{word}: {plist}"
            );
        }
        options.device_family = vec![1];
        assert!(!render_info_plist(&options).contains(ipad_key));
    }
    let defaults = PlistOptions::minimal("com.example.rotate", "Rotate")
        .with_app_preferences(&contract::Manifest::default());
    assert!(!render_info_plist(&defaults).contains("UISupportedInterfaceOrientations"));
}

#[test]
fn seeded_minimum_os_respects_the_host_floor_and_manifest() {
    use exact_apple_stamp::plist::minimum_os;
    let dir = TempDir::new().unwrap();
    let mut app = contract::Manifest::read(dir.path()).unwrap();
    assert_eq!(minimum_os(&app, None).unwrap(), "17.0");
    assert_eq!(minimum_os(&app, Some("16.6")).unwrap(), "16.6");
    app.json["host"] = serde_json::json!({"ios": {"minimumOS": "16.10"}});
    assert_eq!(minimum_os(&app, Some("16.6")).unwrap(), "16.10");
    assert_eq!(
        minimum_os(&app, Some("17.0")).unwrap_err().code,
        "stamp.minimum-os-too-low"
    );
    app.json["host"]["ios"]["minimumOS"] = 17.into();
    assert_eq!(
        minimum_os(&app, None).unwrap_err().code,
        "stamp.invalid-version"
    );
}

#[test]
fn checkout_free_unsigned_stamp_emits_bundle_receipts_and_live_step_events() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({
            "name": "Alder & Spindle",
            "short_name": "Alder & Spindle",
            "orientation": "portrait",
            "userInterfaceStyle": "dark",
            "categories": ["productivity"],
            "open_url": { "schemes": ["sms"] },
            "app": {
                "id": "com.example.alder",
                "name": "Alder & Spindle",
                "version": "2.4.0",
                "buildNumber": "17"
            },
            "host": {
                "ios": {
                    "bundleId": "com.example.alder.ios",
                    "alternativeNames": [
                        { "name": "Alder & Ink", "pronunciationHint": "all-der" },
                        { "name": "Notebook" }
                    ],
                    "minimumOS": "17.0",
                    "deviceFamily": ["iphone"],
                    "statusBarHidden": true,
                    "localNetworking": "Sync with a server at home.",
                    "appTransportSecurity": { "allowsLocalNetworking": true }
                }
            },
            "deploy": { "store": { "ios": "0" } }
        }),
    );
    fs::write(
        app.path().join("app.forma"),
        "forma probe\n\ntheme\n  AccentColor = light-dark(#c8102e, #ff453a)\n",
    )
    .unwrap();
    fs::create_dir_all(app.path().join("assets")).unwrap();
    fs::write(app.path().join("assets/readme.txt"), b"bundled").unwrap();

    let pack = TempDir::new().unwrap();
    build_host_pack(pack.path(), SdkTarget::Device, COMMIT_A, "core");
    let out = TempDir::new().unwrap();

    let mut events = Vec::new();
    let res = stamp(
        &StampRequest {
            app_dir: app.path(),
            host_pack_dir: pack.path(),
            out_dir: out.path(),
            sdk: SdkTarget::Device,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            expected_commit: Some(COMMIT_A),
            allow_unpinned_host_pack: false,
            bundle_id_override: Some("com.example.alder.preview"),
            version_override: Some("2.5.0"),
            build_number_override: Some("42"),
            part_pin: None,
        },
        |ev| events.push(ev),
    )
    .unwrap();

    assert_eq!(res.bundle_path.file_name().unwrap(), "AlderSpindle.app");
    assert!(!res.bundle_path.join("_CodeSignature").exists());
    assert!(!res.product.signed);
    assert!(!res.product.distributable);
    assert_eq!(res.product.flavor, "development");
    assert_eq!(res.cohort.flavor, "development");
    assert!(!res.cohort.distributable);
    assert_eq!(res.product.identifier, "com.example.alder.preview");
    assert_eq!(res.product.version, "2.5.0");
    assert_eq!(res.product.build_number, "42");
    assert!(res.bundle_path.join("hello.plan").is_file());
    assert!(res.bundle_path.join("hello.sites").is_file());
    assert!(res.bundle_path.join("assets/readme.txt").is_file());
    assert!(res.bundle_path.join("PrivacyInfo.xcprivacy").is_file());
    assert!(res.bundle_path.join("exact-cohort.json").is_file());
    assert!(fs::read_to_string(&res.entitlements_path)
        .unwrap()
        .contains("<key>get-task-allow</key>"));
    assert!(res.product_path.is_file());
    assert!(res.build_record_path.is_file());

    let plist = fs::read_to_string(res.bundle_path.join("Info.plist")).unwrap();
    assert!(plist.contains(&format!(
        "<key>ExactAccentColor</key><array><integer>{}</integer><integer>{}</integer></array>",
        0xc8102eff_u32, 0xff453aff_u32
    )));
    assert!(plist
        .contains("<key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array>"));
    assert!(
        plist.contains("<key>CFBundleIdentifier</key><string>com.example.alder.preview</string>")
    );
    assert!(plist.contains("<key>CFBundleShortVersionString</key><string>2.5.0</string>"));
    assert!(plist.contains("<key>CFBundleVersion</key><string>42</string>"));
    assert!(plist.contains("<key>CFBundleDisplayName</key><string>Alder &amp; Spindle</string>"));
    assert!(plist.contains("<key>UIDeviceFamily</key><array><integer>1</integer></array>"));
    assert!(plist.contains(
        "<key>NSLocalNetworkUsageDescription</key><string>Sync with a server at home.</string>"
    ));
    assert!(plist.contains("<key>NSAllowsLocalNetworking</key><true/>"));
    assert!(plist.contains(concat!(
        "<key>UISupportedInterfaceOrientations</key><array>",
        "<string>UIInterfaceOrientationPortrait</string>",
        "<string>UIInterfaceOrientationPortraitUpsideDown</string></array>"
    )));
    let expected_names = concat!(
        "<key>INAlternativeAppNames</key><array>",
        "<dict><key>INAlternativeAppName</key><string>Alder &amp; Ink</string>",
        "<key>INAlternativeAppNamePronunciationHint</key><string>all-der</string></dict>",
        "<dict><key>INAlternativeAppName</key><string>Notebook</string></dict></array>"
    );
    assert!(plist.contains(expected_names));
    assert!(plist.contains("<key>UIStatusBarHidden</key><true/>"));
    assert!(plist.contains("<key>LSRequiresIPhoneOS</key><true/>"));
    assert!(plist.contains("<key>DTSDKName</key><string>iphoneos18.0</string>"));
    assert!(plist.contains("<key>UIUserInterfaceStyle</key><string>Dark</string>"));
    assert!(plist.contains(
        "<key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>"
    ));
    assert!(
        plist.contains("<key>LSApplicationQueriesSchemes</key><array><string>sms</string></array>")
    );
    assert!(!plist.contains("ExactTestIdentifiers"));
    assert!(!plist.contains("ExactDialogFeatures"));
    assert!(!plist.contains("ExactAuthoredInert"));
    assert!(!plist.contains("ExactFieldSubmit"));

    let privacy = fs::read_to_string(res.bundle_path.join("PrivacyInfo.xcprivacy")).unwrap();
    assert!(privacy.contains("NSPrivacyAccessedAPICategorySystemBootTime"));
    assert!(privacy.contains("35F9.1"));

    // Verify per-step timings and start/done progress events.
    assert_eq!(res.build_record.steps.len(), 4);
    for step in &res.build_record.steps {
        assert!(
            step.elapsed_ms().is_some(),
            "step {} missing elapsed_ms",
            step.name
        );
    }
    let starts = events
        .iter()
        .filter(|e| e.phase == StepPhase::Start)
        .count();
    let dones = events.iter().filter(|e| e.phase == StepPhase::Done).count();
    assert_eq!(starts, 4);
    assert_eq!(dones, 4);
    assert!(!res.bundle_path.join("vectors.bin").exists());

    // On dev-sim (interim host with VectorCatalogue), a zero-SVG plan writes the valid
    // 4-byte little-endian count=0 header (`[0, 0, 0, 0]`) instead of a 0-byte truncated file.
    let sim_pack = TempDir::new().unwrap();
    let sim_out = TempDir::new().unwrap();
    build_host_pack(sim_pack.path(), SdkTarget::Simulator, COMMIT_A, "interim");
    let sim_res = stamp(
        &StampRequest {
            app_dir: app.path(),
            host_pack_dir: sim_pack.path(),
            out_dir: sim_out.path(),
            sdk: SdkTarget::Simulator,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            expected_commit: Some(COMMIT_A),
            allow_unpinned_host_pack: false,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(
        fs::read(sim_res.bundle_path.join("vectors.bin")).unwrap(),
        0u32.to_le_bytes()
    );
    let plist = fs::read_to_string(sim_res.bundle_path.join("Info.plist")).unwrap();
    assert_eq!(sim_res.product.identifier, "com.example.alder.ios");
    assert!(plist.contains(
        "<key>CFBundleSupportedPlatforms</key><array><string>iPhoneSimulator</string></array>"
    ));
    assert!(!fs::read_to_string(&sim_res.entitlements_path)
        .unwrap()
        .contains("get-task-allow"));
}

/// Classify an app of this repository against the development host of `sdk`.
fn classify_app(
    app: &str,
    sdk: SdkTarget,
) -> Result<PlanClassification, exact_apple_stamp::StampError> {
    classify(&ClassifyRequest {
        app_dir: &Path::new(APPS).join(app),
        overrides: Default::default(),
        sdk,
        host_target: match sdk {
            SdkTarget::Device => Target::LinuxX64,
            SdkTarget::Simulator => Target::MacArm64,
        },
        host_env: HostEnvironment::default(),
        development_host: Some(DevelopmentHost {
            manifest: &HostPackManifest::default_for(sdk),
            part_pin: None,
        }),
    })
}

#[test]
fn hello_is_stampable_on_the_development_host_of_each_sdk() {
    for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
        assert!(classify_app("hello", sdk).unwrap().stampable, "{sdk:?}");
    }
}

#[test]
#[ignore = "compiles every app twice; the hourly unit apple-stamp-corpus runs it"]
fn empirical_q1_corpus_count_across_workspace_apps() {
    let mut apps: Vec<String> = fs::read_dir(APPS)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.path().join("app.contract").is_file())
        .map(|entry| entry.file_name().into_string().unwrap())
        .collect();
    apps.sort();

    for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
        let mut stampable = Vec::new();
        let mut blockers: BTreeMap<String, usize> = BTreeMap::new();
        for app in &apps {
            match classify_app(app, sdk) {
                Ok(answer) if answer.stampable => stampable.push(app.as_str()),
                Ok(answer) => {
                    for reason in answer.native_reasons {
                        *blockers.entry(reason.kind).or_default() += 1;
                    }
                }
                Err(refusal) => *blockers.entry(refusal.code.to_string()).or_default() += 1,
            }
        }
        println!(
            "Q1 corpus, {sdk:?}: {}/{} apps stampable: {stampable:?}; blockers: {blockers:?}",
            stampable.len(),
            apps.len()
        );
        assert!(stampable.contains(&"hello"), "{sdk:?}: {stampable:?}");
    }
}

#[test]
fn collect_bundled_fonts_enforces_component_symlink_confinement() {
    use std::os::unix::fs::symlink;

    let app_dir = TempDir::new().unwrap();
    let external = TempDir::new().unwrap();
    fs::create_dir_all(external.path().join("fonts")).unwrap();
    fs::write(external.path().join("fonts/Escaped.ttf"), b"fake-ttf").unwrap();
    fs::write(external.path().join("EscapedFace.otf"), b"fake-otf").unwrap();

    // Case 1: `assets` itself is a symlink pointing outside `app_dir`.
    symlink(external.path(), app_dir.path().join("assets")).unwrap();
    let plan = contract::compile(
        r#"component App
  view
    text "Hello"
"#,
    )
    .unwrap();
    let found = exact_apple_stamp::plist::collect_bundled_fonts(app_dir.path(), &plan);
    assert!(
        found.is_empty(),
        "symlinked assets dir must be rejected: {found:?}"
    );

    // Case 2: real `assets/fonts` with an internal regular font AND a symlinked subdir.
    let app_dir2 = TempDir::new().unwrap();
    fs::create_dir_all(app_dir2.path().join("assets/fonts")).unwrap();
    fs::write(app_dir2.path().join("assets/fonts/Local.ttf"), b"ok-ttf").unwrap();
    symlink(
        external.path().join("fonts"),
        app_dir2.path().join("assets/fonts/linked"),
    )
    .unwrap();
    let found2 = exact_apple_stamp::plist::collect_bundled_fonts(app_dir2.path(), &plan);
    assert_eq!(found2, vec!["assets/fonts/Local.ttf".to_owned()]);

    // Case 3: `plan.faces` referencing a path traversing a symlinked directory must be rejected.
    let app_dir3 = TempDir::new().unwrap();
    symlink(external.path(), app_dir3.path().join("assets")).unwrap();
    let mut plan_face = plan.clone();
    let src_id = exact_plan::StrId(plan_face.strings.len() as u32);
    plan_face.strings.push("assets/EscapedFace.otf");
    plan_face.faces.push(exact_plan::FacesRow {
        source: src_id,
        weight: 400,
        weight_max: 400,
        stretch_min: 100,
        stretch_max: 100,
        italic: false,
    });
    let found3 = exact_apple_stamp::plist::collect_bundled_fonts(app_dir3.path(), &plan_face);
    assert!(
        found3.is_empty(),
        "plan.faces through symlinked parent dir must be rejected: {found3:?}"
    );
}

#[test]
fn seeded_unused_local_packages_leave_the_template_unchanged() {
    let app = TempDir::new().unwrap();
    let meta = serde_json::json!({"app":{"id":"com.example.scan","name":"Scan"}});
    write_hello_app(app.path(), meta.clone());
    let manifest = HostPackManifest::default_for(SdkTarget::Device);
    let inspect = || classify_template(app.path(), SdkTarget::Device, &manifest);
    let before = inspect();
    assert!(before.stampable && !before.module_link);
    let mut listed = meta.clone();
    listed["packages"] = serde_json::json!([]);
    write_hello_app(app.path(), listed.clone());
    assert_eq!(inspect(), before);
    write_hello_app(app.path(), meta);
    let package = app.path().join("modules/barcode");
    fs::create_dir_all(package.join("apple")).unwrap();
    fs::write(
        package.join("module.contract"),
        "module:\n  async read() -> string\n",
    )
    .unwrap();
    fs::write(
        package.join("apple/Barcode.swift"),
        "#error(\"unused provider\")",
    )
    .unwrap();
    assert!(!inspect().stampable);
    listed["packages"] = serde_json::json!(["local/barcode"]);
    write_hello_app(app.path(), listed.clone());
    assert_eq!(inspect(), before);
    let lock = app.path().join("modules/Package.resolved");
    fs::write(&lock, "{}").unwrap();
    assert_eq!(inspect(), before);
    fs::remove_file(lock).unwrap();
    let other = app.path().join("modules/other");
    fs::create_dir(&other).unwrap();
    assert!(!inspect().stampable);
    fs::remove_dir(other).unwrap();
    let extra = app.path().join("modules/Extra.swift");
    fs::write(&extra, "// unrelated native input").unwrap();
    assert!(!inspect().stampable);
    fs::remove_file(extra).unwrap();
    listed["link"] = serde_json::json!(["local/barcode"]);
    write_hello_app(app.path(), listed);
    assert!(!inspect().stampable);
}

#[test]
fn seeded_shared_hosts_require_a_standalone_link_for_intersect() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"com.example.rows","name":"Rows"}}),
    );
    for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
        let manifest = HostPackManifest::default_for(sdk);
        for (binding, observed) in [("", false), ("intersect=seen", true)] {
            let source = format!(
                r#"component App:
  state visible = false
  action seen(e: IntersectionObserverEntry):
    visible = e.isIntersecting
  view:
    column height=40 {binding}:
      text "Row"
"#
            );
            fs::write(app.path().join("app.contract"), source).unwrap();
            let result = classify_template(app.path(), sdk, &manifest);
            assert_eq!(result.stampable, !observed, "{:?}", result.native_reasons);
            assert_eq!(
                result
                    .native_reasons
                    .iter()
                    .any(|r| r.kind == "intersect_unlinked"),
                observed
            );
        }
    }
}
