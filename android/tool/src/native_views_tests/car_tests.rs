//! What the build writes for car screens and watch updates and which callers reach the app.
use super::tools;
use crate::link_fixture::ran_apart;
use crate::native_views::sdk_tests::linked_manifest;
use std::fs;
use std::path::{Path, PathBuf};

const SERVICE: &str = "package com.example.charge

import androidx.car.app.Session
import dev.exact.car.PoiCarAppService

var sessions = 0

class ChargeCarService : PoiCarAppService() {
    override fun onCreateSession(): Session {
        sessions += 1
        return Session()
    }
}
";

fn app(root: &Path) -> exact_plan::Plan {
    let android = root.join("modules/stations/android");
    fs::create_dir_all(&android).unwrap();
    fs::write(
        root.join("modules/stations/module.contract"),
        "module:\n  async read() -> string\n",
    )
    .unwrap();
    fs::write(
        android.join("Stations.kt"),
        "package exact.local.stations\n",
    )
    .unwrap();
    fs::write(android.join("ChargeCarService.kt"), SERVICE).unwrap();
    fs::write(
        root.join("app.contract"),
        "component App:\n  view:\n    text \"Charge\"\n",
    )
    .unwrap();
    declare(root, "POI");
    contract::compile_path(&root.join("app.contract")).unwrap()
}

/// Write app.json with a service of `category`, or without one.
fn declare(root: &Path, category: &str) {
    let service = if category.is_empty() {
        String::new()
    } else {
        format!(
            r#","host":{{"android":{{"carAppService":{{"name":"com.example.charge.ChargeCarService","category":"{category}","minCarApiLevel":2}}}}}}"#
        )
    };
    let json = format!(
        r#"{{"app":{{"id":"com.example.charge","name":"Charge"}},"packages":["local/stations"],"link":["local/stations"]{service}}}"#
    );
    fs::write(root.join("app.json"), json).unwrap();
}

/// Put a library with this class beside the Kotlin of the module.
fn library(root: &Path, jar: &[u8]) {
    let manifest = br#"<manifest package="androidx.car.app"/>"#;
    let aar = crate::hybrid_fixture::zip(
        &[
            ("AndroidManifest.xml", manifest, 0),
            ("classes.jar", jar, 0),
        ],
        false,
        None,
    );
    fs::write(root.join("modules/stations/android/car.aar"), aar).unwrap();
}

#[test]
fn a_car_service_needs_its_library_and_keeps_other_components_closed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let plan = app(root);
    let check = || crate::check_manifests(&plan, root, 29);
    let error = check().unwrap_err();
    assert!(
        error.contains("com.example.charge.ChargeCarService")
            && error.contains("androidx.car.app:app-projected"),
        "{error}"
    );
    // Before Gradle runs, the lockfile names the library.
    let sdk = root.join("modules/stations/android/SDK");
    fs::create_dir(&sdk).unwrap();
    fs::write(sdk.join("build.gradle"), "").unwrap();
    for (row, found) in [
        (
            "androidx.car.app:app-testing:1.7.0=releaseRuntimeClasspath",
            false,
        ),
        ("androidx.car.app:app:1.7.0=runtimeClasspath", true),
        (
            "# androidx.car.app:app:1.7.0=releaseRuntimeClasspath",
            false,
        ),
        ("androidx.car.app:app:1.7.0=testRuntimeClasspath", false),
        (
            "androidx.car.app:app:1.7.0=debugRuntimeClasspath,releaseRuntimeClasspath",
            true,
        ),
    ] {
        fs::write(sdk.join("gradle.lockfile"), row).unwrap();
        assert_eq!(check().is_ok(), found, "{row}");
    }

    // Neither the module nor the app can open another service.
    let open = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application><service android:name="exact.local.stations.Other" android:exported="true"/></application></manifest>"#;
    for folder in ["modules/stations/android", "android"] {
        fs::create_dir_all(root.join(folder)).unwrap();
        let file = root.join(folder).join("AndroidManifest.xml");
        fs::write(&file, open).unwrap();
        let error = check().unwrap_err();
        assert!(
            error.contains("exact.local.stations.Other")
                && error.contains("exported without a permission"),
            "{error}"
        );
        fs::remove_file(file).unwrap();
    }
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn a_car_service_answers_only_car_hosts() {
    if ran_apart(
        "native_views_tests::car_tests::a_car_service_answers_only_car_hosts",
        "com.example.charge",
    ) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/native_views_tests/car");
    let jdk = tools::Jdk::resolve(&["java", "javac"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let compile = |sources: &[PathBuf], classpath: &[&Path], out: &Path| {
        let output = kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(std::env::join_paths(classpath).unwrap())
            .args(sources)
            .arg("-d")
            .arg(out)
            .output()
            .unwrap();
        let said = tools::diagnostic(&output.stderr);
        if output.status.success() {
            Ok(())
        } else {
            Err(said)
        }
    };
    let sources = |names: &[&str]| -> Vec<_> { names.iter().map(|n| fixtures.join(n)).collect() };

    let doubles = dir.join("doubles");
    let files = [
        "Android.kt",
        "MediaBrowser.kt",
        "MediaBrowserService.kt",
        "MediaSession.kt",
        "Content.kt",
        "Packages.kt",
        "Os.kt",
        "Log.kt",
        "Validator.kt",
        "UidVerifier.kt",
    ];
    compile(&sources(&files), &[&stdlib], &doubles).unwrap();
    let output = jdk
        .command("javac")
        .args(["-d", "doubles", "-cp", "doubles"])
        .args(sources(&[
            "CarAppService.java",
            "Session.java",
            "WearableListenerService.java",
        ]))
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        tools::diagnostic(&output.stderr)
    );
    let class = |name: &str| fs::read(doubles.join(name)).unwrap();
    let root = dir.join("wear");
    let plan = app(&root);
    watch(&root, "/sync");
    let file = root.join("app.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    json["host"]["android"]["carAppService"] = serde_json::json!({
        "name":"com.example.charge.ChargeCarService","category":"POI","minCarApiLevel":2
    });
    fs::write(file, json.to_string()).unwrap();
    // Stage both services from one archive so both onBind methods must open.
    let names = [
        "com/google/android/gms/wearable/WearableListenerService",
        "com/google/android/gms/wearable/WearableListenerService$1",
        "androidx/car/app/CarAppService",
        "androidx/car/app/CarAppService$1",
        "androidx/car/app/Session",
    ]
    .map(|name| {
        let entry = format!("{name}.class");
        let bytes = class(&entry);
        (entry, bytes)
    });
    let entries = names
        .each_ref()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice(), 0));
    library(&root, &crate::hybrid_fixture::zip(&entries, false, None));
    let wear = dir.join("listener");
    crate::stage_android_native_views(&plan, &root, &wear).unwrap();
    let tree = linked_manifest(&wear, "com.example.charge");
    let manifest = crate::hybrid_verify::app_manifest(&root).unwrap();
    let verify = |tree: &str| crate::native_views::wear::verify(tree, Some(&manifest));
    verify(&tree).unwrap();
    crate::native_views::wear::verify(&tree, None).unwrap();
    assert!(verify("").is_err());
    assert!(verify(&tree.repeat(2)).is_err());
    for (from, to) in [
        ("com.example.charge.Watch", "com.example.charge.Other"),
        (
            "com.google.android.gms.wearable.DATA_CHANGED",
            "other.action",
        ),
        ("exported(0x01010010)=true", "exported(0x01010010)=false"),
        (r#""wear""#, r#""other""#),
        (r#""*""#, r#""node""#),
        ("/sync", "/other"),
    ] {
        assert!(tree.contains(from), "{tree}");
        assert!(verify(&tree.replace(from, to)).is_err(), "{from}");
    }
    let staged_jar = |folder: &Path| {
        fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| {
                p.extension().is_some_and(|e| e == "jar") && p.file_stem().unwrap().len() == 64
            })
            .unwrap()
    };
    let jar = staged_jar(&wear);
    assert!(fs::read_to_string(wear.join("release.kt"))
        .unwrap()
        .contains("listOf<dev.exact.wear.WearDataService>"));
    let build_watch = |watch: PathBuf, out: &Path| {
        compile(
            &[
                wear.join("WearDataService.kt"),
                wear.join("PoiCarAppService.kt"),
                wear.join("CarHosts.kt"),
                root.join("modules/stations/android/ChargeCarService.kt"),
                wear.join("release.kt"),
                watch,
            ],
            &[&jar, &doubles, &stdlib],
            out,
        )
    };
    for (name, source, words) in [
        (
            "direct",
            "class Watch : com.google.android.gms.wearable.WearableListenerService()",
            &["Watch", "WearDataService"][..],
        ),
        (
            "overrides",
            r#"class Watch : dev.exact.wear.WearDataService() {
            override fun onBind(intent: android.content.Intent) = null
            override fun onUnbind(intent: android.content.Intent) = false
            override fun onCreate() {}
            override fun onStartCommand(intent: android.content.Intent?, flags: Int, startId: Int) = 0
        }"#,
            &["final", "onBind", "onUnbind", "onCreate", "onStartCommand"][..],
        ),
    ] {
        let file = dir.join(format!("{name}.kt"));
        fs::write(&file, format!("package com.example.charge\n{source}")).unwrap();
        let error = build_watch(file, &dir.join(name)).unwrap_err();
        assert!(words.iter().all(|word| error.contains(word)), "{error}");
    }
    let out = dir.join("events");
    build_watch(fixtures.join("Watch.kt"), &out).unwrap();
    let result = jdk
        .command("java")
        .arg("-cp")
        .arg(std::env::join_paths([&out, &jar, &doubles, &stdlib]).unwrap())
        .arg("com.example.charge.WatchKt")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        tools::diagnostic(&result.stderr)
    );
    declare(&root, "");
    let undeclared = crate::hybrid_verify::app_manifest(&root).unwrap();
    assert!(crate::native_views::wear::verify(&tree, Some(&undeclared)).is_err());
    let plain = dir.join("no-listener");
    crate::stage_android_native_views(&plan, &root, &plain).unwrap();
    assert!(!plain.join("WearDataService.kt").exists());
    assert!(!fs::read_to_string(plain.join("AndroidManifest.xml"))
        .unwrap()
        .contains("DATA_CHANGED"));

    let entries = ["CarAppService", "CarAppService$1", "Session"].map(|name| {
        let entry = format!("androidx/car/app/{name}.class");
        let bytes = class(&entry);
        (entry, bytes)
    });
    let entries = entries
        .each_ref()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice(), 0));
    let jar = crate::hybrid_fixture::zip(&entries, false, None);

    let root = dir.join("app");
    let plan = app(&root);
    library(&root, &jar);
    crate::check_manifests(&plan, &root, 29).unwrap();
    let stage = |name: &str| {
        let out = dir.join(name);
        crate::stage_android_native_views(&plan, &root, &out).unwrap();
        let xml = fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
        (out, xml)
    };
    let (staged, xml) = stage("staged");
    let tree = linked_manifest(&staged, "com.example.charge");
    check_packaged_service(&staged, &tree, &root);

    let file = root.join("app.json");
    for screens in [true, false] {
        if !screens {
            declare(&root, "");
        }
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        json["host"]["android"]["mediaBrowserService"] =
            serde_json::json!({"name":"com.example.charge.Radio"});
        fs::write(&file, json.to_string()).unwrap();
        fs::write(
            root.join("modules/stations/android/Radio.kt"),
            include_str!("car/Radio.kt"),
        )
        .unwrap();
        let (out, _) = stage(if screens { "both" } else { "catalog" });
        assert!(fs::read_to_string(out.join("release.kt"))
            .unwrap()
            .contains("listOf<dev.exact.media.CatalogService>"));
        let tree = linked_manifest(&out, "com.example.charge");
        let manifest = crate::hybrid_verify::app_manifest(&root).unwrap();
        let (table, xml) = car_resources(&out);
        let read = || Ok((table.clone(), xml.clone()));
        let check =
            |tree: &str| crate::native_views::car::verify(tree, true, false, Some(&manifest), read);
        check(&tree).unwrap();
        crate::native_views::car::verify(&tree, true, false, None, read).unwrap();
        for (from, to) in [
            ("com.example.charge.Radio", "com.example.charge.Other"),
            ("android.media.browse.MediaBrowserService", "other.action"),
            ("exported(0x01010010)=true", "exported(0x01010010)=false"),
        ] {
            assert!(check(&tree.replace(from, to)).is_err(), "{from}");
        }
        assert!(
            crate::native_views::car::verify(&tree, true, false, Some(&manifest), || Ok((
                table,
                xml.replace("media", "other")
            )))
            .is_err()
        );
    }
    let catalog = dir.join("catalog");
    let build_radio = |source: &str, name: &str| {
        let radio = dir.join("Radio.kt");
        fs::write(&radio, source).unwrap();
        compile(
            &[
                catalog.join("CatalogService.kt"),
                catalog.join("CarHosts.kt"),
                catalog.join("release.kt"),
                radio,
            ],
            &[&tools::android_jar(36, true), &stdlib],
            &dir.join(name),
        )
    };
    let radio = include_str!("car/Radio.kt");
    build_radio(radio, "valid-radio").unwrap();
    let direct = r#"package com.example.charge
import android.media.browse.MediaBrowser.MediaItem
import android.service.media.MediaBrowserService as CatalogService
class Radio : CatalogService() {
    override fun onGetRoot(name: String, uid: Int, hints: android.os.Bundle?) = null
    override fun onLoadChildren(id: String, result: Result<MutableList<MediaItem>>) {}
}"#;
    let error = build_radio(direct, "bare-radio").unwrap_err();
    assert!(
        error.contains("release.kt") && error.contains("CatalogService") && error.contains("Radio"),
        "{error}"
    );
    let bypass = radio.replace("    override fun createSession", "    override fun onGetRoot(name: String, uid: Int, hints: android.os.Bundle?) = null\n    override fun createSession");
    let error = build_radio(&bypass, "override-radio").unwrap_err();
    assert!(
        error.contains("onGetRoot") && error.contains("final"),
        "{error}"
    );

    // Without the key, the manifest differs in these rows alone.
    declare(&root, "");
    let undeclared = crate::hybrid_verify::app_manifest(&root).unwrap();
    assert!(crate::native_views::car::verify(
        &tree,
        true,
        false,
        Some(&undeclared),
        || unreachable!()
    )
    .is_err());
    let (plain, without) = stage("plain");
    let rows = [
        r#"<uses-permission android:name="androidx.car.app.MAP_TEMPLATES" />
    "#,
        r#"<service android:name="com.example.charge.ChargeCarService" android:exported="true"><intent-filter><action android:name="androidx.car.app.CarAppService"/><category android:name="androidx.car.app.category.POI"/></intent-filter></service>"#,
        r#"<meta-data android:name="com.google.android.gms.car.application" android:resource="@xml/automotive_app_desc"/><meta-data android:name="androidx.car.app.minCarApiLevel" android:value="2"/>
"#,
    ];
    let rest = rows.iter().fold(xml, |xml, row| {
        assert_eq!(xml.matches(row).count(), 1, "{row}\n{xml}");
        xml.replace(row, "")
    });
    assert_eq!(rest, without);
    for name in ["PoiCarAppService.kt", "CarHosts.kt", "CatalogService.kt"] {
        assert!(!plain.join(name).exists());
    }
    for (category, permission) in [
        ("NAVIGATION", Some("androidx.car.app.NAVIGATION_TEMPLATES")),
        ("WEATHER", None),
    ] {
        declare(&root, category);
        let (_, xml) = stage(category);
        assert!(xml.contains(&format!("androidx.car.app.category.{category}")));
        assert_eq!(xml.contains("_TEMPLATES"), permission.is_some(), "{xml}");
        assert!(permission.is_none_or(|name| xml.contains(name)), "{xml}");
    }

    // The staged library comes first, with the `onBind` that the base class overrides.
    let library = staged_jar(&staged);
    let classpath = [library.as_path(), &doubles, &stdlib];
    let build = |service: &str, out: &str| {
        let file = dir.join(format!("{out}.kt"));
        fs::write(&file, service).unwrap();
        let mut files = sources(&["Main.kt"]);
        files.extend([
            staged.join("PoiCarAppService.kt"),
            staged.join("CarHosts.kt"),
            dir.join("catalog/CatalogService.kt"),
            staged.join("release.kt"),
            file,
        ]);
        compile(&files, &classpath, &dir.join(out))
    };
    let validator = SERVICE.replace(
        "    override fun onCreateSession",
        "    override fun createHostValidator() = androidx.car.app.validation.HostValidator.ALLOW_ALL_HOSTS_VALIDATOR\n    override fun onCreateSession",
    );
    let bare = SERVICE.replace(
        "class ChargeCarService : PoiCarAppService()",
        "abstract class Unused : PoiCarAppService()\nclass ChargeCarService : androidx.car.app.CarAppService()",
    ).replace(
        "    override fun onCreateSession",
        "    override fun createHostValidator() = androidx.car.app.validation.HostValidator.ALLOW_ALL_HOSTS_VALIDATOR\n    override fun onCreateSession",
    );
    std::thread::scope(|scope| {
        let build = &build;
        let main = scope.spawn(move || build(SERVICE, "main").unwrap());
        for (service, out, words) in [
            (&validator, "validator", ["createHostValidator", "final"]),
            (&bare, "bare", ["ChargeCarService", "PoiCarAppService"]),
        ] {
            scope.spawn(move || {
                let error = build(service, out).unwrap_err();
                assert!(words.iter().all(|word| error.contains(word)), "{error}");
            });
        }
        main.join().unwrap();
    });
    let mut run = jdk.command("java");
    let main = dir.join("main");
    run.arg("-cp")
        .arg(std::env::join_paths([&main, &library, &doubles, &stdlib]).unwrap());
    let output = run.arg("MainKt").output().unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(
        said.contains("car passed"),
        "{said}{}",
        tools::diagnostic(&output.stderr)
    );
}

#[test]
fn an_unusable_car_library_names_the_class_without_a_traceback() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("app");
    let root = folder.as_path();
    let plan = app(root);
    let class = "androidx/car/app/CarAppService.class";
    let data = crate::native_views::sdk_tests::class_file("androidx/car/app/CarAppService");
    for (bytes, reason) in [(&data[..], "public onBind"), (&data[..10], "truncated")] {
        library(
            root,
            &crate::hybrid_fixture::zip(&[(class, bytes, 0)], false, None),
        );
        if bytes.len() == data.len() {
            declare(root, "");
            crate::check_manifests(&plan, root, 29).unwrap();
            declare(root, "POI");
        }
        for error in [
            crate::check_manifests(&plan, root, 29).unwrap_err(),
            crate::stage_android_native_views(&plan, root, &dir.path().join("out")).unwrap_err(),
        ] {
            assert!(
                error.contains(class) && error.contains(reason) && !error.contains("Traceback"),
                "{error}"
            );
        }
    }
}

/// Check the rows and the resource that aapt2 linked, including their agreement with app.json.
fn check_packaged_service(staged: &Path, tree: &str, root: &Path) {
    use crate::native_views::car::verify;
    let (table, xml) = car_resources(staged);
    let read = || Ok((table.clone(), xml.clone()));
    let manifest = crate::hybrid_verify::app_manifest(root).unwrap();
    let expected = Some(&manifest);
    verify(tree, true, false, expected, read).unwrap();
    verify(tree, true, false, None, read).unwrap();
    let weather = tree
        .replace("category.POI", "category.WEATHER")
        .replace("MAP_TEMPLATES", "OTHER");
    verify(&weather, true, false, None, read).unwrap();
    assert!(verify(
        &weather.replace("WEATHER", "CHARGING"),
        true,
        false,
        None,
        read
    )
    .is_err());
    assert!(verify(tree, false, false, expected, read).is_err());
    for (from, to) in [
        ("ChargeCarService", "OtherService"),
        ("androidx.car.app.CarAppService", "other.action"),
        ("exported(0x01010010)=true", "exported(0x01010010)=false"),
        ("category.POI", "category.WEATHER"),
        ("MAP_TEMPLATES", "NAVIGATION_TEMPLATES"),
        ("value(0x01010024)=2", "value(0x01010024)=3"),
        ("resource(0x01010025)=@0x7f", "resource(0x01010025)=@0x70"),
    ] {
        assert!(
            verify(&tree.replace(from, to), true, false, expected, read).is_err(),
            "{from}"
        );
    }
    let other = xml.replace("template", "media");
    assert!(verify(tree, true, false, expected, || Ok((table, other))).is_err());
}

fn watch(root: &Path, path: &str) {
    declare(root, "");
    let file = root.join("app.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    json["host"] = serde_json::json!({"android":{"wearableListenerService":{
        "name":"com.example.charge.Watch", "path":path
    }}});
    fs::write(file, json.to_string()).unwrap();
}

#[test]
fn wear_requires_a_literal_path_and_a_runtime_library() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let plan = app(root);
    let check = || crate::check_manifests(&plan, root, 29);
    for path in ["sync", "/sync\"", "/sync*", "/sync&more"] {
        watch(root, path);
        let error = check().unwrap_err();
        assert!(
            error.contains("wearableListenerService") && error.contains("path"),
            "{error}"
        );
    }
    watch(root, "/sync");
    let error = check().unwrap_err();
    assert!(error.contains("play-services-wearable"), "{error}");
    let sdk = root.join("modules/stations/android/SDK");
    fs::create_dir(&sdk).unwrap();
    fs::write(sdk.join("build.gradle"), "").unwrap();
    let lock = sdk.join("gradle.lockfile");
    for (config, accepted) in [
        ("testRuntimeClasspath", false),
        ("releaseRuntimeClasspath", true),
    ] {
        fs::write(
            &lock,
            format!("com.google.android.gms:play-services-wearable:19.0.0={config}"),
        )
        .unwrap();
        assert_eq!(check().is_ok(), accepted);
    }
}

#[test]
fn wear_uses_the_selected_manifest() {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let plan = app(root);
    declare(root, "");
    let shells = root.join(".shells");
    fs::create_dir(&shells).unwrap();
    fs::copy(root.join("app.json"), shells.join("app.json")).unwrap();
    watch(root, "/sync");
    assert!(crate::check_manifests(&plan, root, 29)
        .unwrap_err()
        .contains("play-services-wearable"));
    let digest = Sha256::digest(fs::read(root.join("app.json")).unwrap());
    fs::write(shells.join("app-source.sha256"), format!("{digest:x}")).unwrap();
    crate::check_manifests(&plan, root, 29).unwrap();
}

#[test]
fn wear_needs_a_linked_module() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("app");
    let root = folder.as_path();
    app(root);
    watch(root, "/sync");
    let file = root.join("app.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("link");
    fs::write(file, json.to_string()).unwrap();
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    for error in [
        crate::check_manifests(&plan, root, 29).unwrap_err(),
        crate::stage_android_native_views(&plan, root, &dir.path().join("out")).unwrap_err(),
    ] {
        assert!(error.contains("Import a call or a view"), "{error}");
    }
}

#[test]
fn wear_rejects_a_listener_without_on_bind() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("app");
    let root = folder.as_path();
    let plan = app(root);
    watch(root, "/sync");
    let name = "com/google/android/gms/wearable/WearableListenerService";
    let bytes = crate::native_views::sdk_tests::class_file(name);
    library(
        root,
        &crate::hybrid_fixture::zip(&[(&format!("{name}.class"), &bytes, 0)], false, None),
    );
    for error in [
        crate::check_manifests(&plan, root, 29).unwrap_err(),
        crate::stage_android_native_views(&plan, root, &dir.path().join("out")).unwrap_err(),
    ] {
        assert!(
            error.contains(name) && error.contains("public onBind"),
            "{error}"
        );
    }
}

fn radio(root: &Path) -> exact_plan::Plan {
    let plan = app(root);
    declare(root, "");
    let file = root.join("app.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    json["host"] =
        serde_json::json!({"android":{"mediaBrowserService":{"name":"com.example.charge.Radio"}}});
    fs::write(file, json.to_string()).unwrap();
    fs::write(
        root.join("modules/stations/android/Radio.kt"),
        include_str!("car/Radio.kt"),
    )
    .unwrap();
    plan
}

#[test]
fn media_browser_uses_the_selected_manifest() {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    radio(root);
    let file = root.join("app.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("link");
    let browser = json.to_string();
    json.as_object_mut().unwrap().remove("host");
    let plain = json.to_string();
    fs::write(&file, &plain).unwrap();
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    let shells = root.join(".shells");
    fs::create_dir(&shells).unwrap();
    for (authored, selected, expected) in [(&browser, &plain, false), (&plain, &browser, true)] {
        fs::write(&file, authored).unwrap();
        fs::write(shells.join("app.json"), selected).unwrap();
        let digest = Sha256::digest(authored);
        fs::write(shells.join("app-source.sha256"), format!("{digest:x}")).unwrap();
        let result = crate::check_manifests(&plan, root, 29);
        if expected {
            assert!(result
                .unwrap_err()
                .contains("links no local Android module"));
        } else {
            result.unwrap();
        }
    }
}

#[test]
fn media_browser_accepts_an_explicit_constructor() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let plan = radio(root);
    fs::write(
        root.join("modules/stations/android/Radio.kt"),
        include_str!("car/Radio.kt").replace("class Radio", "class Radio constructor()"),
    )
    .unwrap();
    crate::check_manifests(&plan, root, 29).unwrap();
}

#[test]
fn media_browser_action_belongs_to_the_generated_service() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let plan = radio(root);
    fs::create_dir(root.join("android")).unwrap();
    for attributes in [
        r#"android:exported="false""#,
        r#"android:exported="true" android:permission="sdk.BIND""#,
    ] {
        let xml = format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application><service android:name="exact.local.stations.Other" {attributes}><intent-filter><action android:name="android.media.browse.MediaBrowserService"/></intent-filter></service></application></manifest>"#
        );
        for folder in ["modules/stations/android", "android"] {
            fs::write(root.join(folder).join("AndroidManifest.xml"), &xml).unwrap();
        }
        let error = crate::check_manifests(&plan, root, 29).unwrap_err();
        assert!(
            error.contains("host.android.mediaBrowserService"),
            "{error}"
        );
    }
}

fn car_resources(staged: &Path) -> (String, String) {
    use crate::native_views::car::FILE;
    let dump = |args: &[&str]| {
        let result = std::process::Command::new(std::env::var_os("EXACT_AAPT2").unwrap())
            .current_dir(staged)
            .arg("dump")
            .args(args)
            .arg("app.apk")
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        String::from_utf8(result.stdout).unwrap()
    };
    let table = dump(&["resources"]);
    let xml = dump(&["xmltree", "--file", FILE]);
    (table, xml)
}
