use super::*;
use crate::windows_host as android;
use std::cell::RefCell;
use std::process::Command;

mod interactive;

fn prepare_stage(sdk: &Sdk, stage: &Path) {
    fs::create_dir_all(stage.join("unstripped")).unwrap();
    let ndk = sdk.strip.parent().unwrap().parent().unwrap();
    fs::copy(
        ndk.join("sysroot/usr/lib/aarch64-linux-android/libc++_shared.so"),
        stage.join("unstripped/libexact_android.so"),
    )
    .unwrap();
    fs::create_dir_all(stage.join("assets")).unwrap();
    let bytes = crate::hybrid_fixture::minimal_plan_bytes();
    fs::write(stage.join(HYBRID_PLAN), bytes).unwrap();
    fs::write(stage.join(HYBRID_ADMISSION), b"{}").unwrap();
    fs::write(
        stage.join("AndroidManifest.xml"),
        r#"<manifest package="com.exact.test"><application/></manifest>"#,
    )
    .unwrap();
    assert!(Command::new(&sdk.aapt2)
        .current_dir(stage)
        .args([
            "link",
            "--manifest",
            "AndroidManifest.xml",
            "-A",
            "assets",
            "-0",
            ".plan",
            "-o",
            "unsigned.apk"
        ])
        .status()
        .unwrap()
        .success());
}

#[test]
#[ignore = "requires ANDROID_HOME, JAVA_HOME and Android build tools"]
fn align_hybrid_stores_only_selected_payloads_and_rejects_dex_gaps() {
    let scratch = tempfile::tempdir().unwrap();
    let stage = scratch.path().join("hybrid stage");
    fs::create_dir_all(stage.join("dex")).unwrap();
    let mut sdk = Sdk::for_verification(None).unwrap();
    if cfg!(unix) {
        sdk.zip = sdk.aapt2.with_file_name("aapt");
    }
    prepare_stage(&sdk, &stage);
    let bytes = crate::hybrid_fixture::minimal_plan_bytes();
    let original = fs::read(stage.join("unsigned.apk")).unwrap();
    let lib = "lib/arm64-v8a/libexact_android.so";
    for name in [
        "dex/classes.dex",
        "dex/classes2.dex",
        "unstripped/private.so",
        "dex/debug.txt",
    ] {
        fs::write(stage.join(name), [42; 4096]).unwrap();
    }
    let dir = tempfile::tempdir_in(&stage).unwrap();
    let config = r#"{"app":{"id":"com.exact.test","name":"Test","version":"2.4","buildNumber":"17"},
        "host":{"android":{"minSdkVersion":30}}}"#;
    fs::write(stage.join("app.json"), config).unwrap();
    check_resource_plan(Some(&stage), &Plan::decode(bytes).unwrap()).unwrap();
    let jar = std::mem::replace(&mut sdk.jar, stage.join("missing.jar"));
    let opts = HybridVerifyOptions {
        app_dir: Some(stage.clone()),
        ..Default::default()
    };
    let expected = resolve_expectations(&opts).unwrap();
    let error = link(&sdk, dir.path(), &expected, &opts).unwrap_err();
    assert!(
        error.starts_with("link Android resources failed"),
        "{error}"
    );
    sdk.jar = jar;
    link(&sdk, dir.path(), &expected, &opts).unwrap();
    let resources = stage.join("resources");
    let images = ["icons", "_shared", "CVS"].map(|dir| format!("assets/app_assets/{dir}/card.png"));
    for image in &images {
        let path = resources.join(image);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"replacement").unwrap();
    }
    fs::write(resources.join(HYBRID_PLAN), bytes).unwrap();
    assert!(!assemble(
        &sdk,
        Some(&stage),
        dir.path(),
        Some(&resources),
        None,
        expected.min_sdk
    )
    .unwrap());
    let apk = dir.path().join("aligned.apk");
    let badge = run(
        sdk.command(&sdk.aapt2).args(["dump", "badging"]).arg(&apk),
        "inspect SDK levels",
    )
    .unwrap();
    assert!(
        badge.contains("minSdkVersion:'30'") && badge.contains("targetSdkVersion:'36'"),
        "{badge}"
    );
    assert!(
        badge.contains("versionCode='17' versionName='2.4'"),
        "{badge}"
    );
    let list = Command::new(&sdk.zip)
        .args(["list", "-v"])
        .arg(&apk)
        .output()
        .unwrap();
    assert!(list.status.success());
    let entries = String::from_utf8(list.stdout).unwrap();
    for name in ["classes.dex", "classes2.dex", lib, "assets/app.plan"] {
        assert!(
            entries
                .lines()
                .any(|line| line.ends_with(name) && line.contains("Stored")),
            "{entries}"
        );
    }
    for image in images {
        assert!(
            entries.lines().any(|line| line.ends_with(&image)),
            "missing {image} in {entries}"
        );
    }
    assert!(!entries.contains(HYBRID_ADMISSION));
    assert!(!entries.contains("private.so") && !entries.contains("debug.txt"));
    assert!(Command::new(&sdk.zipalign)
        .args(["-c", "-P", "16", "4"])
        .arg(&apk)
        .status()
        .unwrap()
        .success());
    let signed = stage.join("signed.apk");
    fs::write(&signed, b"last good build").unwrap();
    fs::write(stage.join("app.json"), b"{").unwrap();
    let error = package_hybrid_to(Some(&stage), &stage, &signed, None, None).unwrap_err();
    assert!(error.contains("app.json"), "{error}");
    assert_eq!(fs::read(&signed).unwrap(), b"last good build");
    fs::write(stage.join("app.json"), config).unwrap();
    // Updating an archive can retain old code, even if the staged files have changed.
    for entry in ["classes.dex", "classes3.dex", lib] {
        let path = stage.join(entry);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"old code").unwrap();
        assert!(Command::new(&sdk.zip)
            .current_dir(&stage)
            .args(["add", "unsigned.apk", entry])
            .status()
            .unwrap()
            .success());
        let error = package_hybrid_to(Some(&stage), &stage, &signed, None, None).unwrap_err();
        assert!(
            error.contains("unsigned.apk") && error.contains(entry),
            "{error}"
        );
        assert_eq!(fs::read(&signed).unwrap(), b"last good build");
        fs::write(stage.join("unsigned.apk"), &original).unwrap();
    }
    fs::rename(
        stage.join("dex/classes2.dex"),
        stage.join("dex/classes3.dex"),
    )
    .unwrap();
    let error = package_hybrid_to(Some(&stage), &stage, &signed, None, None).unwrap_err();
    assert!(error.contains("contiguous"), "{error}");
    assert_eq!(fs::read(signed).unwrap(), b"last good build");
    assert_eq!(fs::read(stage.join("unsigned.apk")).unwrap(), original);
}

fn write_app(app: &Path, body: &str) {
    write_contract(app, &format!("component Hello:\n  view:\n    {body}\n"));
}

fn write_contract(app: &Path, source: &str) {
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"com.exact.hello","name":"Hello"}}"#,
    )
    .unwrap();
    fs::write(app.join("app.contract"), source).unwrap();
}

fn hello_plan(app: &Path, body: &str) -> Plan {
    write_app(app, body);
    android::compile(app, Some(app), false).unwrap()
}

const CARD: &str = r##"column display="flex" padding=8:
      text "Card" color="#123456"
      image "assets/sample.png" width=96 height=48"##;

const TITLE: &str = r#"text "Title" font="-exact-title1""#;
const ROLE: &str = r#"text "Role" color="CanvasText""#;

const PARAGRAPH: &str = r##"column padding=24 background-color="#ffffff":
      text background-color="#ffff00":
        text "Red " color="#d02020" font-size=24 font-weight=700
        text "Blue" color="#2040d0" font-size=36 font-style="italic""##;

const VISUALS: &str = r##"column padding=24 background-color="#ffffff" gap=16:
      view height=96 background-image="linear-gradient(to right, #ff0000, #0000ff)"
      text "A balanced heading for a narrow screen" width=240 font-size=24 text-wrap="balance"
      text "These words should reach both edges of the first line and wrap onto the next." width=240 font-size=18 text-align="justify"
      text "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789" width=180 font-size=18 overflow-wrap="anywhere""##;

#[test]
fn only_translucent_glass_selects_the_backdrop_renderer() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (body, expected) in [
        (r#"text "Hello""#, false),
        (r#"box backgroundMaterial="glass""#, false),
        (
            r##"box backgroundMaterial="glass" -exact-glass-tint="#345678""##,
            false,
        ),
        (
            r##"box backgroundMaterial="glass" -exact-glass-tint="#34567880""##,
            true,
        ),
        (
            r##"box backgroundMaterial="glass-clear" -exact-glass-tint="light-dark(#345678, #34567880)""##,
            true,
        ),
    ] {
        let plan = hello_plan(dir.path(), body);
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("MaterialBackdrop.kt"), expected, "{body}");
        assert_eq!(has("MaterialBackdropStub.kt"), !expected, "{body}");
    }
}

#[test]
fn seeded_source_selects_visuals_independently() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (body, gradient, tier2) in [
        (r#"text "Hello""#, false, false),
        (
            r##"view background-image="linear-gradient(#fff, #000)""##,
            true,
            false,
        ),
        (r#"text "Title" text-wrap="balance""#, false, true),
        (r#"text "Words" text-align="justify""#, false, true),
        (r#"text "Long" overflow-wrap="anywhere""#, false, true),
        (VISUALS, true, true),
    ] {
        let plan = hello_plan(dir.path(), body);
        check_resource_plan(None, &plan).unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("ExactGradientsStub.kt"), !gradient);
        assert_eq!(has("gradients/ExactGradients.kt"), gradient);
        assert_eq!(has("Tier2HostStub.kt"), !tier2);
        for name in [
            "Tier2Shaper.kt",
            "tier2/Tier2Host.kt",
            "tier2/ExglWire.kt",
            "tier2/GlyphTextRenderer.kt",
        ] {
            assert_eq!(has(name), tier2, "{body}: {name}");
        }
        for flag in ["--cfg=exact_tier2_text", "--cfg=exact_typography"] {
            assert_eq!(features.link_flags.contains(&flag), tier2, "{body}");
        }
    }
    for body in [
        format!("{PARAGRAPH}\n      text \"Title\" text-wrap=\"balance\""),
        format!("{PARAGRAPH} background-image=\"linear-gradient(#fff, #000)\""),
        r##"text "Title" background-image="linear-gradient(#fff, #000)""##.into(),
        r##"view background-image="radial-gradient(#fff, #000)""##.into(),
    ] {
        check_resource_plan(None, &hello_plan(dir.path(), &body)).unwrap_err();
    }
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_visuals_from_checkout() {
    build_source_fixture(VISUALS, "EXACT_ANDROID_VISUALS_APK");
}

const THEME: &str = r##"column background-color="Canvas" padding=16:
      text "System" font="-exact-title1" color="CanvasText"
      view background-color="AccentColor" height=64
      column accent-color="light-dark(#a92d21, #ff9b90)":
        view background-color="AccentColor" height=64
      text "123456" font-family="monospace" font-size=24 font-weight=700 font-style="italic" letter-spacing=2 color="CanvasText""##;

#[test]
fn seeded_source_build_admits_static_views_and_refuses_optional_features() {
    let dir = tempfile::tempdir().unwrap();
    let check = |body: &str| check_resource_plan(None, &hello_plan(dir.path(), body));
    check(r#"text "Edited""#).unwrap();
    check(r#"text "Edited" width=80"#).unwrap();
    check(CARD).unwrap();
    check(THEME).unwrap();
    check(PARAGRAPH).unwrap();
    for run in [
        r##"text "Highlighted" background-color="#ffff00""##,
        r#"text "Padded" padding=18"#,
        r#"text "Wide" width=120"#,
        r#"text "Tall" line-height="80px""#,
        r#"image "assets/sample.png" width=20 height=20"#,
    ] {
        let body = format!("text:\n      text \"Normal \"\n      {run}");
        assert!(
            check(&body).unwrap_err().contains("inline text run"),
            "{run}"
        );
    }
    check(r#"text "Label" color="CanvasText" color-scheme="dark""#).unwrap();
    check(r#"text "Body" line-height=24 font-size=16 font-weight=500"#).unwrap();
    for body in [
        r#"column:
      if true:
        text "Conditional""#,
        r#"image "https://example.com/card.png" width=96 height=48"#,
        r#"text line-height=80:
      text "One "
      text "Two""#,
        r#"text "$129.00" text-decoration-line="line-through""#,
    ] {
        assert!(check(body).unwrap_err().contains("host-pack"), "{body}");
    }
}

#[cfg(unix)]
#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_hello_from_checkout() {
    build_source_fixture(r#"text "Hello from source""#, "EXACT_ANDROID_TEST_APK");
}

#[cfg(unix)]
#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_card_from_checkout() {
    build_source_fixture(CARD, "EXACT_ANDROID_CARD_APK");
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_theme_from_checkout() {
    build_source_fixture(THEME, "EXACT_ANDROID_THEME_APK");
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_paragraph_from_checkout() {
    build_source_fixture(PARAGRAPH, "EXACT_ANDROID_PARAGRAPH_APK");
}

fn build_source_fixture(body: &str, export: &str) {
    let dir = tempfile::tempdir().unwrap();
    write_app(dir.path(), body);
    let apk = package_source(dir.path());
    let bytes = fs::read(&apk).unwrap();
    let zip = verify::zip_directory(Cursor::new(&bytes)).unwrap();
    let lib = zip
        .entries(&bytes, None, INVALID_ZIP)
        .map(|entry| entry.unwrap())
        .find(|entry| entry.name == HYBRID_LIB)
        .unwrap();
    let signature = b"(Ljava/lang/String;FIIZFFZFI[F[B)V\0";
    for marker in [
        b"Lexact/android/ExactGradients$Entry;".as_slice(),
        b"Lexact/android/Tier2Shaper;",
        b"Java_exact_android_Native_invalidateTier2Env",
    ] {
        assert_eq!(
            bytes.windows(marker.len()).any(|w| w == marker),
            body == VISUALS
        );
    }
    assert_eq!(
        lib.data.windows(signature.len()).any(|w| w == signature),
        body == PARAGRAPH
    );
    let span = b"Lexact/android/InlineStyle;";
    assert_eq!(
        bytes.windows(span.len()).any(|w| w == span),
        body == PARAGRAPH
    );
    for key in [
        b"assets/app_assets/sample.png".as_slice(),
        b"Lexact/android/images/ImageDiskCache;",
    ] {
        assert_eq!(bytes.windows(key.len()).any(|w| w == key), body == CARD);
    }
    export_apk(&apk, export);
}

fn package_source(app: &Path) -> PathBuf {
    let (sdk, root) = crate::hybrid_sdk(true).unwrap();
    crate::windows_host::check_source(&root.unwrap(), &sdk, Some(app)).unwrap();
    fs::create_dir(app.join("assets")).unwrap();
    fs::write(
        app.join("assets/sample.png"),
        include_bytes!("../../../../../apps/apple-images/assets/sample.png"),
    )
    .unwrap();
    let plan = android::compile(app, None, true).unwrap();
    let assets = android::stage(app, app, &plan).unwrap();
    let apk = app.join("app.apk");
    let sizes = package_hybrid_to(None, app, &apk, Some(&plan), Some(&assets)).unwrap();
    assert_eq!(sizes.plan, plan.encode().len() as u64);
    apk
}

fn export_apk(apk: &Path, export: &str) {
    if let Some(output) = std::env::var_os(export) {
        let mut file = fs::File::create_new(output).unwrap();
        std::io::copy(&mut fs::File::open(apk).unwrap(), &mut file).unwrap();
    }
}

#[test]
fn seeded_installed_recipe_checks_the_app_before_fetching_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let core = dir.path();
    let example = core.join("examples/hello");
    let recipe = core.join("android");
    let app = core.join("my-app");
    for path in [&example, &recipe, &app] {
        fs::create_dir_all(path).unwrap();
    }
    let plan = hello_plan(&example, r#"text "Hello world""#).encode();
    let archive = crate::hybrid_fixture::build_zip(&[(HYBRID_PLAN, &plan, 0)], false);
    fs::write(recipe.join("unsigned.apk"), archive).unwrap();
    android::check_installed(core, None).unwrap();

    write_app(&app, r#"text "Installed""#);
    let config = app.join("app.json");
    let mut manifest = serde_json::json!({"app":{"id":"com.example.myapp","name":"My app"}});
    fs::write(&config, manifest.to_string()).unwrap();
    let check = || android::check_installed(core, Some(&app));
    check().unwrap();
    assert!(android::compile(&app, Some(&recipe), true)
        .err()
        .unwrap()
        .contains("Restage"));
    manifest["host"]["android"]["minSdkVersion"] = 31.into();
    fs::write(&config, manifest.to_string()).unwrap();
    assert!(check().unwrap_err().contains("requires API 29"));
    write_app(&app, r#"text "Installed" font-size=24"#);
    assert!(check().unwrap_err().contains("Restage"));
}

#[test]
fn seeded_relink_keeps_program_and_rejects_stale_payloads() {
    use crate::hybrid_fixture::{build_zip, compile_android_plan_bytes};
    let app = |text: &str| {
        compile_android_plan_bytes(&format!("component App:\n  view:\n    text \"{text}\"\n"))
    };
    let grid = r#"component App:
  view:
    view display="grid" width=101 height=18:
      view width=80 height=5
      view width=70 height=5
"#;
    let flex = compile_android_plan_bytes(&grid.replace("grid", "flex"));
    let stage = build_zip(&[(HYBRID_PLAN, &flex, 0)], false);
    let changed = Plan::decode(&compile_android_plan_bytes(grid)).unwrap();
    assert!(check_plan(&stage, &changed, false)
        .unwrap_err()
        .contains("Restage"));
    let bytes = app("Before");
    let before = (HYBRID_PLAN, bytes.as_slice(), 0);
    let after = Plan::decode(&app("After")).unwrap();
    // Both ZIP counts must cover the full directory, including the last entry.
    let mut undercounted = build_zip(&[before, ("classes.dex", b"old", 0)], false);
    let counts = undercounted.len() - 14;
    undercounted[counts..counts + 4].copy_from_slice(&[1, 0, 1, 0]);
    assert_eq!(
        check_plan(&undercounted, &after, false).unwrap_err(),
        INVALID_ZIP
    );
    let clean = build_zip(&[before, (HYBRID_ADMISSION, b"{}", 0)], false);
    check_plan(&clean, &after, false).unwrap();
    assert!(check_plan(&stage, &changed, true).is_err());
    for extra in [
        "classes.dex",
        "lib/arm64-v8a/other.so",
        "assets/app.ibc",
        HYBRID_PLAN,
    ] {
        assert!(check_plan(
            &build_zip(&[before, (extra, b"old", 0)], false),
            &after,
            false
        )
        .is_err());
    }
    let other =
        compile_android_plan_bytes("component App:\n  view:\n    column:\n      text \"After\"\n");
    assert!(check_plan(&clean, &Plan::decode(&other).unwrap(), false).is_err());
}

#[test]
fn seeded_host_pack_selects_complete_dex_or_windows_jars() {
    let tmp = tempfile::tempdir().unwrap();
    let stage = tmp.path();
    assert_eq!(
        crate::check_stage(stage).unwrap_err(),
        "Missing unsigned.apk in the Android host pack."
    );
    fs::create_dir(stage.join("unstripped")).unwrap();
    for name in ["unsigned.apk", crate::STAGED_HOST] {
        fs::write(stage.join(name), b"fixture").unwrap();
    }
    fs::create_dir(stage.join("kotlin")).unwrap();
    if cfg!(windows) {
        assert!(crate::check_stage(stage)
            .unwrap_err()
            .contains("ExactActivity.kt"));
    }
    fs::write(stage.join("kotlin/ExactActivity.kt"), b"fixture").unwrap();
    if !cfg!(windows) {
        assert!(crate::check_stage(stage)
            .unwrap_err()
            .contains("dex/classes.dex"));
    }
    let app = stage.join("app-classes.jar");
    let runtime = stage.join("kotlin-stdlib.jar");
    fs::write(&app, b"classes").unwrap();
    if cfg!(windows) {
        assert!(crate::check_stage(stage)
            .unwrap_err()
            .contains("kotlin-stdlib.jar"));
    }
    fs::write(&runtime, b"runtime").unwrap();
    fs::remove_file(&app).unwrap();
    if cfg!(windows) {
        assert!(crate::check_stage(stage)
            .unwrap_err()
            .contains("app-classes.jar"));
    }
    fs::write(&app, b"classes").unwrap();
    assert_eq!(crate::check_stage(stage).is_ok(), cfg!(windows));
    fs::create_dir(stage.join("dex")).unwrap();
    fs::remove_file(stage.join(crate::STAGED_HOST)).unwrap();
    assert_eq!(
        crate::check_stage(stage).unwrap_err(),
        "Missing dex/classes.dex in the Android host pack."
    );
    fs::write(stage.join(crate::STAGED_HOST), b"fixture").unwrap();
    assert!(crate::check_stage(stage).is_err());
    fs::write(stage.join("dex/classes.dex"), b"prebuilt").unwrap();
    crate::check_stage(stage).unwrap();
    assert!(matches!(
        crate::host_code(stage).unwrap(),
        crate::HostCode::Dex
    ));
    fs::remove_file(&app).unwrap();
    fs::remove_file(&runtime).unwrap();
    crate::check_stage(stage).unwrap();
}

#[cfg(windows)]
#[test]
#[ignore = "requires ANDROID_HOME, JAVA_HOME and Android build tools"]
fn windows_prepares_dex_from_host_jars_in_private_storage() {
    let tmp = tempfile::tempdir().unwrap();
    // The Windows Java launcher can replace characters outside the system code page.
    let home = tmp.path().join("Zoë 東京");
    let stage = home.join("host pack");
    let sdk = Sdk::for_verification(None).unwrap();
    prepare_stage(&sdk, &stage);
    for (jar, class) in [
        ("app-classes.jar", "Activity"),
        ("kotlin-stdlib.jar", "Runtime"),
    ] {
        fs::write(
            stage.join(format!("{class}.java")),
            format!("class {class} {{}}"),
        )
        .unwrap();
        run(
            sdk.command(&sdk.javac)
                .current_dir(&stage)
                .args(["--release", "8"])
                .arg(format!("{class}.java")),
            "javac",
        )
        .unwrap();
        run(
            Command::new(sdk.javac.with_file_name("jar.exe"))
                .current_dir(&stage)
                .args(["cf", jar])
                .arg(format!("{class}.class")),
            "jar",
        )
        .unwrap();
    }
    let assemble_stage = |dir: &Path| {
        fs::copy(stage.join("unsigned.apk"), dir.join("unsigned.apk")).unwrap();
        assemble(&sdk, Some(&stage), &tool_path(dir)?, None, None, 30)
    };
    let scratch = tempfile::tempdir_in(&home).unwrap();
    assert!(assemble_stage(scratch.path()).unwrap());
    let bytes = fs::read(scratch.path().join("payload/classes.dex")).unwrap();
    assert!(bytes.starts_with(b"dex\n"));
    // DEX 039 alone does not distinguish API 29 from higher minimums.
    let marker = bytes
        .split(|&b| b == 0)
        .find_map(|s| {
            let start = s.windows(4).position(|w| w == b"~~D8")?;
            serde_json::from_slice::<serde_json::Value>(&s[start + 4..]).ok()
        })
        .expect("D8 compiler marker");
    assert_eq!(marker["min-api"], 30);
    for name in [b"LActivity;".as_slice(), b"LRuntime;"] {
        assert!(bytes.windows(name.len()).any(|w| w == name));
    }
    let output = home.join("app.apk");
    fs::write(&output, b"last good build").unwrap();
    fs::write(stage.join("app.json"), b"{").unwrap();
    let error = package_hybrid_to(Some(&stage), &stage, &output, None, None).unwrap_err();
    assert!(error.contains("app.json"), "{error}");
    assert_eq!(fs::read(output).unwrap(), b"last good build");
    assert!(!stage.join("dex").exists());
    fs::create_dir(stage.join("dex")).unwrap();
    let incomplete = tempfile::tempdir().unwrap();
    let error = assemble_stage(incomplete.path()).unwrap_err();
    assert!(error.contains("contiguous"), "{error}");
    fs::remove_dir(stage.join("dex")).unwrap();
    // A dangling junction must not select the JARs either.
    let target = stage.join("gone");
    fs::create_dir(&target).unwrap();
    let link = stage.join("dex");
    assert!(Command::new("cmd.exe")
        .current_dir(&stage)
        .args(["/d", "/c", "mklink", "/J", "dex", "gone"])
        .status()
        .unwrap()
        .success());
    fs::remove_dir(target).unwrap();
    assert!(matches!(
        crate::host_code(&stage).unwrap(),
        crate::HostCode::Dex
    ));
    assert!(crate::check_stage(&stage).is_err());
    fs::remove_dir(link).unwrap();
    fs::write(stage.join("app-classes.jar"), b"not a jar").unwrap();
    let other = tempfile::tempdir().unwrap();
    let error = assemble_stage(other.path()).unwrap_err();
    assert!(error.contains("compile Android host DEX"), "{error}");
}

#[test]
fn seeded_kotlin_omissions_match_the_plain_hybrid_builder() {
    let build = include_str!("../../../../hybrid/build.sh")
        .replace('\r', "")
        .replace("\\\n", " ");
    let expected: HashSet<_> = build
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("rm -f "))
        .flat_map(str::split_whitespace)
        .filter_map(|arg| {
            let path = arg.trim_matches('"');
            path.strip_prefix("$stage/classes/exact/android/")
                .unwrap_or(path)
                .strip_suffix(".class")
        })
        .collect();
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path();
    let field = src.join("FieldCommandsStub.kt");
    let list = src.join("ListRevealsStub.kt");
    let placement = src.join("PlacementStub.kt");
    for file in [&field, &list, &placement] {
        fs::write(file, []).unwrap();
    }
    let staged = Features::default().kotlin_sources(src, src).unwrap();
    assert!(staged.iter().all(|path| path.is_file()));
    let omitted = || compile_only_classes(src).collect::<HashSet<_>>();
    assert_eq!(omitted(), expected);

    fs::remove_file(placement).unwrap();
    let plain = omitted();
    assert!(plain.contains("StatusBarStubKt"));
    assert!(plain.contains("BoxShadowStubKt"));
    assert!(!plain.contains("PlacementNative"));
    assert!(!plain.contains("PlacementStub"));
    for file in [field, list] {
        fs::remove_file(&file).unwrap();
        assert!(!omitted().contains("SceneCommandsKt"));
        fs::write(file, []).unwrap();
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires ANDROID_HOME, JAVA_HOME and KOTLIN_HOME"]
fn windows_compiles_selected_kotlin_in_private_storage() {
    let sdk = Sdk::for_verification(None).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let stage = tmp.path().join("source pack");
    prepare_stage(&sdk, &stage);
    let src = stage.join("kotlin");
    fs::create_dir(&src).unwrap();
    let activity = src.join("ExactActivity.kt");
    fs::write(
        &activity,
        "package exact.android\nclass ExactActivity : android.app.Activity()",
    )
    .unwrap();
    fs::write(
        src.join("ImageEventsStub.kt"),
        "package exact.android\nconst val unused = 0",
    )
    .unwrap();
    fs::copy(
        crate::workspace()
            .unwrap()
            .join(android::KOTLIN)
            .join("PressDetailStub.kt"),
        src.join("PressDetailStub.kt"),
    )
    .unwrap();
    fs::write(src.join("Tier2HostStub.kt"), "package exact.android").unwrap();
    fs::write(src.join("Tier2Shaper.kt"), "must not compile").unwrap();
    fs::create_dir(src.join("optional")).unwrap();
    fs::write(src.join("optional/Unused.kt"), "must not compile").unwrap();
    crate::check_stage(&stage).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let compile = |dir: &Path| {
        fs::copy(stage.join("unsigned.apk"), dir.join("unsigned.apk")).unwrap();
        assemble(&sdk, Some(&stage), &tool_path(dir)?, None, None, 30)
    };
    assert!(compile(scratch.path()).unwrap());
    let dex = scratch.path().join("payload");
    let bytes = fs::read(dex.join("classes.dex")).unwrap();
    let contains = |name: &[u8]| bytes.windows(name.len()).any(|w| w == name);
    assert!(contains(b"Lexact/android/ExactActivity;"));
    assert!(contains(b"Lkotlin/Unit;"));
    assert!(!contains(b"ImageEventsStubKt"));
    assert!(!contains(b"PressDetail"));
    for path in ["classes", "app-classes.jar", "dex"] {
        assert!(!stage.join(path).exists());
    }
    fs::write(stage.join("app-classes.jar"), b"partial").unwrap();
    assert!(crate::check_stage(&stage).is_err());
    fs::remove_file(stage.join("app-classes.jar")).unwrap();
    fs::write(activity, "class {").unwrap();
    let other = tempfile::tempdir().unwrap();
    let error = compile(other.path()).unwrap_err();
    assert!(error.contains("compile Android host Kotlin"), "{error}");
}

#[test]
fn android_relink_refuses_video_and_generated_activity() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let check = |manifest: &str, node: &str, reason: &str| {
        std::fs::write(app.join("app.json"), manifest).unwrap();
        std::fs::write(
            app.join("app.contract"),
            format!("component App:\n  view:\n    {node}\n"),
        )
        .unwrap();
        let err = android::compile(app, Some(app), true).err().unwrap();
        assert!(err.contains(reason), "{err}");
    };
    let hello = r#"{"app":{"id":"com.exact.hello","name":"Hello"}}"#;
    check(
        hello,
        r#"video src="https://example.com/clip.mp4""#,
        "text or images",
    );
    check(
        &hello.replacen('{', r#"{"orientation":"portrait","#, 1),
        r#"text "Hi""#,
        "generated host providers",
    );
}

#[cfg(windows)]
#[test]
fn android_images_keep_nested_paths_and_skip_private_files() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("assets");
    for name in [
        "icons/test.PNG",
        "icons/private.txt",
        ".cache/debug.png",
        ".hidden.jpg",
        "hidden.png",
        "private/photo.jpg",
    ] {
        let path = src.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"current").unwrap();
    }
    for name in ["hidden.png", "private"] {
        assert!(std::process::Command::new("attrib.exe")
            .arg("+H")
            .arg(src.join(name))
            .status()
            .unwrap()
            .success());
    }
    let outside = tmp.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("private.png"), b"secret").unwrap();
    assert!(std::process::Command::new("cmd.exe")
        .current_dir(tmp.path())
        .args(["/d", "/c", "mklink", "/J", r"assets\linked", "outside"])
        .status()
        .unwrap()
        .success());
    if let Err(e) =
        std::os::windows::fs::symlink_file(outside.join("private.png"), src.join("link.png"))
    {
        assert_eq!(e.raw_os_error(), Some(1314), "{e}");
    }
    assert!(src.join("linked/private.png").is_file());
    let mut found = Vec::new();
    for dir in [&src, &src.join("private"), &src.join("linked")] {
        android::visit_images(dir, &mut |file| {
            found.push(file.to_owned());
            Ok(())
        })
        .unwrap();
    }
    assert_eq!(found, [src.join("icons/test.PNG")]);
}

#[test]
fn seeded_source_selects_link_flags_independently() {
    let dir = tempfile::tempdir().unwrap();
    for (body, typography, scene, colours) in [
        (r#"text "Hello""#, false, false, false),
        (CARD, true, false, false),
        (
            r#"text:
      text "Plain "
      text "runs""#,
            true,
            false,
            false,
        ),
        (TITLE, true, false, false),
        (r#"text "Code" font-family="monospace""#, true, false, false),
        (ROLE, false, false, true),
        (r#"text "Scheme" color-scheme="dark""#, false, true, false),
        (THEME, true, true, true),
    ] {
        let plan = hello_plan(dir.path(), body);
        check_resource_plan(None, &plan).unwrap();
        let features = Features::for_plan(&plan);
        let map = features.jni_map();
        assert!(!map.contains("Java_exact_android_images_ImageNative_report;"));
        assert_eq!(
            map.contains("Java_exact_android_DynamicPaletteNative_*;"),
            colours
        );
        let flags = features.link_flags;
        assert_eq!(
            flags.contains(&"--cfg=exact_typography"),
            typography,
            "{body}"
        );
        assert_eq!(
            flags.contains(&"--cfg=exact_scene_admission"),
            scene,
            "{body}"
        );
        assert_eq!(
            flags.contains(&"--cfg=exact_no_scene_colours"),
            !colours,
            "{body}"
        );
        assert_eq!(flags.contains(&"--cfg=exact_canvas_images"), body == CARD);
    }
}

#[test]
fn decorations_select_the_encoder_and_drawing_paint_together() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (body, selected) in [
        (r#"text "Price" text-decoration="line-through""#, true),
        (
            "text:\n      text \"Detail\" text-decoration=\"underline\"",
            true,
        ),
        (r#"text "Price" line-height=24"#, false),
        (r#"text "Price" text-decoration="none""#, false),
        (PARAGRAPH, false),
    ] {
        let features = Features::for_plan(&hello_plan(dir.path(), body));
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_text_decoration"),
            selected,
            "{body}"
        );
        assert_eq!(has("TextDecoration.kt"), selected, "{body}");
        assert_eq!(has("TextDecorationStub.kt"), !selected, "{body}");
    }
}

#[test]
fn caret_selects_the_scope_and_cursor_but_only_a_role_needs_the_palette() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (style, caret, dynamic) in [
        ("", false, false),
        (r##" caret-color="#123456""##, true, false),
        (r#" caret-color="AccentColor""#, true, true),
    ] {
        let body = format!(r#"input aria-label="Name"{style}"#);
        let features = Features::for_plan(&hello_plan(dir.path(), &body));
        let sources = features.kotlin_sources(&root, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("fields/Caret.kt"), caret, "{body}");
        assert_eq!(has("CaretStub.kt"), !caret, "{body}");
        assert_eq!(has("colours/ExactDynamicPalette.kt"), dynamic, "{body}");
        for flag in ["--cfg=exact_caret_color", "--cfg=exact_scene_admission"] {
            assert_eq!(features.link_flags.contains(&flag), caret, "{body}");
        }
    }
}

#[test]
fn a_link_selects_inline_geometry_only_inside_the_paragraph() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (indent, inline) in [(6, false), (8, true)] {
        let body = format!("{PARAGRAPH}\n{:indent$}text \"Next\" href=\"/next\"", "");
        let plan = hello_plan(dir.path(), &body);
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert!(has("Paragraph.kt"));
        assert!(has("links/LinkRole.kt"));
        assert!(!has("LinkRoleStub.kt"));
        for name in ["InlineControls", "VirtualHitTest"] {
            assert_eq!(has(&format!("{name}.kt")), inline, "{body}");
            assert_eq!(has(&format!("{name}Stub.kt")), !inline, "{body}");
        }
    }
}

#[test]
fn seeded_source_selects_kotlin_sources_by_plan() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let scroll = r#"scroll height=72:
      text "Row" height=144"#;
    let list = r#"list listStyle="none":
      for label in ["One", "Two"] key=label:
        text label"#;
    let overflow = r#"column height=72 overflow-y="auto":
      text "Row" height=144"#;
    let snap = r#"scroll height=72 scroll-snap-type="y mandatory":
      text "Row" height=144 scroll-snap-align="start""#;
    let rounded = r#"column border-radius=12 overflow="hidden":
      text "Row""#;
    let mixed = format!("{PARAGRAPH}\n      image \"assets/sample.png\" width=96 height=48");
    for body in [
        r#"text "Card""#,
        r#"input aria-label="Name""#,
        r#"textarea aria-label="Notes""#,
        r#"textarea aria-label="Limited notes" maxlength=0"#,
        r#"input aria-label="Code" maxlength=4"#,
        CARD,
        THEME,
        TITLE,
        ROLE,
        PARAGRAPH,
        rounded,
        scroll,
        list,
        overflow,
        snap,
        &mixed,
    ] {
        let images = body == CARD || body == mixed;
        let paragraphs = body == PARAGRAPH || body == mixed;
        let colours = matches!(body, THEME | ROLE);
        let named = matches!(body, THEME | TITLE);
        let plan = hello_plan(dir.path(), body);
        let sources = Features::for_plan(&plan)
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        let input = body.starts_with("input ");
        assert!(has("LinkRoleStub.kt"), "{body}");
        assert!(!has("links/LinkRole.kt"), "{body}");
        let limited = body.contains("maxlength=");
        assert_eq!(has("FieldLength.kt"), limited);
        assert_eq!(has("FieldLengthStub.kt"), !limited);
        assert_eq!(has("InputEditText.kt"), input);
        assert_eq!(has("InputEditTextStub.kt"), !input);
        let scrollable = [scroll, list, overflow, snap].contains(&body);
        for (name, selected) in [
            ("TapPositions", false),
            ("ScrollSnap", body == snap),
            ("WheelScroll", scrollable),
            ("SceneOverflow", scrollable),
            ("RoundedClips", body == rounded),
            ("VirtualHitTest", body == rounded),
        ] {
            assert_eq!(has(&format!("{name}.kt")), selected, "{name} for {body}");
            assert_eq!(
                has(&format!("{name}Stub.kt")),
                !selected,
                "{name} for {body}"
            );
        }
        assert_eq!(has("Paragraph.kt"), paragraphs);
        assert_eq!(has("ParagraphStub.kt"), !paragraphs);
        for name in [
            "ImageStore.kt",
            "AppFiles.kt",
            "AppImages.kt",
            "ImageDiskCache.kt",
            "ExactSymbolRenderer.kt",
            "ImageResultsStub.kt",
        ] {
            assert_eq!(has(name), images, "{name}");
        }
        for name in ["ImageStoreStub.kt", "ExactSymbolStub.kt"] {
            assert_eq!(has(name), !images, "{name}");
        }
        assert_eq!(has("ExactDynamicPalette.kt"), colours);
        assert_eq!(has("ExactDynamicPaletteStub.kt"), !colours);
        let generated = dir.path().join("WindowFont.kt");
        assert_eq!(sources.contains(&generated), named);
        assert_eq!(sources.contains(&root.join("WindowFont.kt")), !named);
        if named {
            let font = fs::read_to_string(generated).unwrap();
            let samples = exact_core_link::material_sp(&plan).unwrap();
            assert!(font.contains(&format!("intArrayOf({samples})")));
        }
        assert!(!has("ImageEvents.kt") && !has("ImageResults.kt"));
        assert!(sources.iter().all(|p| p.is_file()));
    }
}

#[test]
fn seeded_source_and_relink_require_exact_nonempty_paths_at_staging() {
    use crate::hybrid_fixture::build_zip;
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let input = app.join("assets/icons");
    fs::create_dir_all(&input).unwrap();
    let image = input.join("card.png");
    fs::write(&image, b"card").unwrap();
    fs::write(input.join("unused.png"), []).unwrap();
    fs::write(input.join("other.png"), b"unused").unwrap();
    fs::write(input.join(".hidden.png"), b"hidden").unwrap();
    let compile = |name: &str| {
        let body = format!(r#"image "assets/icons/{name}" width=96 height=48"#);
        let plan = hello_plan(app, &body);
        let pack = build_zip(&[(HYBRID_PLAN, &plan.encode(), 0)], false);
        fs::write(app.join("unsigned.apk"), pack).unwrap();
        plan
    };
    let plan = compile("card.png");
    for pack in [None, Some(app)] {
        android::compile(app, pack, true).unwrap();
    }
    let stage = android::stage(app, app, &plan).unwrap();
    let output = stage.join("assets/app_assets/icons");
    assert_eq!(fs::read(output.join("card.png")).unwrap(), b"card");
    assert_eq!(fs::read_dir(output).unwrap().count(), 1);
    fs::remove_file(&image).unwrap();
    let next = tempfile::tempdir().unwrap();
    let error = android::stage(app, next.path(), &plan).unwrap_err();
    assert!(error.contains("assets/icons/card.png"), "{error}");
    fs::write(&image, b"card").unwrap();
    for name in ["unused.png", "missing.png", "CARD.png", ".hidden.png"] {
        compile(name);
        assert!(android::compile(app, Some(app), false).is_ok());
        for pack in [None, Some(app)] {
            let reason = android::compile(app, pack, true).err().unwrap();
            assert!(reason.contains(&format!("assets/icons/{name}")), "{reason}");
        }
    }
}

thread_local! {
    static SIGNING: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn development_key(sdk: &Sdk, key: &Path, days: &str) -> Result<()> {
    SIGNING.with_borrow_mut(|calls| calls.push("keytool"));
    crate::build::development_key(sdk, key, days)
}

pub(super) fn sign_aligned(sdk: &Sdk, dir: &Path, key: &Path) -> Result<PathBuf> {
    SIGNING.with_borrow_mut(|calls| calls.push("apksigner"));
    crate::build::sign_aligned(sdk, dir, key)
}

#[test]
#[ignore = "requires the SDK, JDK and EXACT_ANDROID_HELLO_STAGE"]
fn a_stale_host_pack_version_cannot_replace_the_last_signed_apk() {
    let pack = PathBuf::from(std::env::var_os("EXACT_ANDROID_HELLO_STAGE").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    write_app(app, r#"text "Hello world""#);
    let output = app.join("signed.apk");
    let build = || package_hybrid_to(Some(&pack), app, &output, None, None);
    build().unwrap();
    let original = fs::read(&output).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"com.exact.hello","name":"Hello","version":"2"}}"#,
    )
    .unwrap();
    let error = build().unwrap_err();
    assert!(error.contains("versionCode"), "{error}");
    assert_eq!(fs::read(output).unwrap(), original);
}

#[test]
#[ignore = "requires the SDK, JDK and Hello packs at API 29 and 30"]
fn relinking_hello_requires_restage_when_the_minimum_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("Hello app");
    fs::create_dir(&app).unwrap();
    write_app(&app, r#"text "Hello world""#);
    let config = app.join("app.json");
    let default: serde_json::Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    let output = app.join("signed.apk");
    let mut stale_calls = Vec::new();
    SIGNING.take();
    for (api, name) in [
        (29, "EXACT_ANDROID_HELLO_STAGE"),
        (30, "EXACT_ANDROID_HELLO_STAGE_30"),
    ] {
        let pack = PathBuf::from(std::env::var_os(name).expect(name));
        crate::check_stage(&pack).unwrap();
        let build = |selected: u32| {
            let mut manifest = default.clone();
            if selected != 29 {
                manifest["host"]["android"]["minSdkVersion"] = selected.into();
            }
            fs::write(&config, manifest.to_string()).unwrap();
            let plan = android::compile(&app, Some(&pack), true).unwrap();
            let dir = tempfile::tempdir_in(&app).unwrap();
            let assets = android::stage(&app, dir.path(), &plan).unwrap();
            package_hybrid_to(Some(&pack), &app, &output, Some(&plan), Some(&assets))
        };
        build(api).unwrap();
        assert_eq!(SIGNING.take(), ["keytool", "apksigner"]);
        let original = fs::read(&output).unwrap();
        let changed = if api == 29 { 30 } else { 29 };
        let error = build(changed).unwrap_err();
        stale_calls.extend(SIGNING.take().into_iter().map(|tool| (api, changed, tool)));
        assert!(
            error.contains("Restage") && error.contains(&format!("API {changed}")),
            "{error}"
        );
        assert_eq!(fs::read(&output).unwrap(), original);
    }
    assert!(stale_calls.is_empty(), "{stale_calls:?}");
}

#[test]
fn only_images_missing_an_axis_select_natural_size_reporting() {
    let dir = tempfile::tempdir().unwrap();
    for (dimensions, needs_size) in [
        ("width=150 height=36", false),
        (r#"width=150 height=36 aspect-ratio="0 / 1""#, false),
        ("height=36 aspect-ratio=2", false),
        (r#"height=36 aspect-ratio="2 / 1""#, false),
        (r#"width="100%" aspect-ratio="3 / 4""#, false),
        (r#"width="100%" height=36"#, false),
        (r#"width="100%" height="52%" aspect-ratio="4 / 3""#, false),
        (r#"width="100%" height="52%""#, true),
        (r#"width=150 height="52%""#, true),
        (r#"width=150 height="calc(52% - 1px)""#, true),
        ("height=36", true),
        ("width=150", true),
        ("", true),
        (r#"width="auto" height=36"#, true),
        (r#"width="AUTO" height=36"#, true),
        (r#"height=36 aspect-ratio="AUTO""#, true),
        (r#"height=36 aspect-ratio="0 / 1""#, true),
        (r#"width=150 aspect-ratio="1 / 0""#, true),
        ("height=36 aspect-ratio=0", true),
        (r#"width=" min-content " height=36"#, true),
        (r#"height=36 aspect-ratio="Auto 2 / 1""#, true),
    ] {
        let body = format!("column:\n      image \"assets/logo.png\" {dimensions}");
        let plan = hello_plan(dir.path(), &body);
        let features = Features::for_plan(&plan);
        let root = crate::workspace().unwrap().join(android::KOTLIN);
        let files = features.kotlin_sources(&root, dir.path()).unwrap();
        assert_eq!(
            files.iter().any(|p| p.ends_with("ImageSizes.kt")),
            needs_size,
            "{dimensions}"
        );
        assert_eq!(
            files.iter().any(|p| p.ends_with("ImageSizesStub.kt")),
            !needs_size
        );
        assert_eq!(
            features
                .link_flags
                .contains(&"--cfg=exact_android_image_sizes"),
            needs_size
        );
        assert_eq!(
            features
                .jni_map()
                .contains("Java_exact_android_images_ImageNative_report;"),
            needs_size,
            "{dimensions}"
        );
    }
}

#[test]
fn percentage_images_only_follow_explicit_heights_in_normal_flow() {
    let root = r#"main height="100%""#;
    for (outer, container, measure) in [
        (root, "column flex=1", true),
        (root, r#"column position="absolute" top=0 bottom=0"#, true),
        (root, r#"column position="absolute" height="100%""#, true),
        (root, r#"dialog id="sheet" height="100%""#, true),
        (root, r#"column popover="auto" height="100%""#, true),
        (r#"row height=100 flex-wrap="wrap""#, "column", true),
        (r#"view height=100 display="grid""#, "column", true),
        (root, r#"column width="100%" aspect-ratio="4 / 3""#, true),
        (root, r#"column height=(fixed ? 100 : "auto")"#, true),
        (root, "column height=(fixed ? 100 : 150)", true),
        (root, r#"column height="calc(50% + 10px)""#, true),
        (root, r#"column height="100%""#, false),
        (root, "column height=100", false),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state fixed = false
  view:
    {outer}:
      {container}:
        image "assets/card.jpg" width="100%" height="52%"
        text "Caption"
"#,
        ))
        .unwrap();
        assert_eq!(
            Features::for_plan(&plan)
                .link_flags
                .contains(&"--cfg=exact_android_image_sizes"),
            measure,
            "{outer} / {container}"
        );
    }
}

#[test]
fn numeric_image_expressions_skip_sizing_even_inside_loops_and_components() {
    let plan = contract::compile(
        r#"component App:
  state w = 150
  state large = false
  view:
    column:
      for i in range(50) key=i:
        image "assets/logo.png" width=(i + 1) height=36
      image "assets/logo.png" width=(w + 1) height=36
      image "assets/logo.png" width=(large ? (w + 1) : (w * 2)) height=36
      image "assets/logo.png" height=36 aspect-ratio=(large ? 2 : 3)
      Logo(width=w)
component Logo(width: number):
  view:
    image "assets/logo.png" width=(width * 2) height=36
"#,
    )
    .unwrap();
    assert!(!Features::for_plan(&plan)
        .link_flags
        .contains(&"--cfg=exact_android_image_sizes"));
}

#[test]
fn image_sizing_can_become_automatic() {
    for style in [
        r#"width=(fixed ? 150 : "AUTO")"#,
        "aspect-ratio=(fixed ? 2 : 0)",
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state fixed = true
  action flip:
    fixed = !fixed
  view:
    column:
      image "assets/logo.png" {style} height=36
      button "Toggle" press=flip
"#,
        ))
        .unwrap();
        assert!(
            Features::for_plan(&plan)
                .link_flags
                .contains(&"--cfg=exact_android_image_sizes"),
            "{style}"
        );
    }
}

#[test]
fn only_a_select_ships_its_menu() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let select = r#"select aria-label="Size":
      option "Small" value="s""#;
    for (body, opens) in [(r#"text "Hello""#, false), (select, true)] {
        let sources = Features::for_plan(&hello_plan(dir.path(), body))
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("SelectMenuStub.kt"), !opens);
        assert_eq!(has("pickers/SelectMenu.kt"), opens);
    }
}

#[test]
fn only_a_field_selects_keyboard_motion() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (body, moves, scheme) in [
        (r#"text "Hello""#, false, false),
        (r#"text "Hello" color-scheme="dark""#, false, false),
        (r#"input value="" aria-label="Name""#, true, false),
        (
            r#"textarea aria-label="Note" color-scheme="dark""#,
            true,
            true,
        ),
    ] {
        let sources = Features::for_plan(&hello_plan(dir.path(), body))
            .kotlin_sources(&root, dir.path())
            .unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(has("KeyboardMotionStub.kt"), !moves);
        assert_eq!(has("keyboard/KeyboardMotion.kt"), moves);
        assert_eq!(has("FieldSchemeStub.kt"), !scheme);
        assert_eq!(has("fields/FieldScheme.kt"), scheme);
    }
}

#[test]
fn source_catalog_selects_the_clock_and_language_list() {
    let root = crate::workspace().unwrap();
    let src = root.join(android::KOTLIN);
    let dir = tempfile::tempdir().unwrap();
    let file = root.join("semantics/corpus/localized/texts.contract");
    let app = "component App:\n  view:\n    text \"Hello\"\n";
    for plan in [
        contract::compile(app).unwrap(),
        contract::compile_path_source(&file, app).unwrap(),
    ] {
        check_resource_plan(None, &plan).unwrap();
        let features = Features::for_plan(&plan);
        let sources = features.kotlin_sources(&src, dir.path()).unwrap();
        let has = |name: &str| sources.iter().any(|p| p.ends_with(name));
        let localized = plan.locale.is_some();
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_localized"),
            localized
        );
        assert_eq!(
            features.link_flags.contains(&"--cfg=exact_wall_clock"),
            localized
        );
        assert_eq!(features.jni_map().contains("WallClockNative"), localized);
        assert_eq!(has("clock/ExactWallClock.kt"), localized);
        assert_eq!(has("ExactWallClockStub.kt"), !localized);
        assert_eq!(has("clock/PreferredLanguages.kt"), localized);
    }
    assert!(compile_only_classes(&src).any(|name| name == "PreferredLanguagesStubKt"));
}
