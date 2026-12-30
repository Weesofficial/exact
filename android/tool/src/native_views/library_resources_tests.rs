use super::*;

#[test]
#[ignore = "requires the Android SDK, aapt2 and javac"]
fn seeded_aapt2_links_resources_once_and_rejects_conflicting_definitions() {
    if ran_apart("native_views::sdk_tests::library_resources::seeded_aapt2_links_resources_once_and_rejects_conflicting_definitions", "dev.exact.sdk") {
        return;
    }
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let out = tmp.path().join("stage");
    aar(
        &root,
        "one",
        "example.first",
        "res/values/strings.xml",
        r#"<resources><string name="title">One</string></resources>"#,
        "",
    );
    aar(
        &root,
        "two",
        "example.second",
        "res/values/strings.xml",
        r#"<resources><string name="title">Two</string></resources>"#,
        "",
    );
    let err = stage_android_native_views(&plan, &root, &out).unwrap_err();
    assert!(
        err.contains("local/one") && err.contains("local/two") && err.contains("title"),
        "{err}"
    );
    assert!(!out.exists());
    fs::copy(
        root.join("modules/one/android/widgets.aar"),
        root.join("modules/two/android/widgets.aar"),
    )
    .unwrap();
    fs::rename(
        root.join("modules/one/android/widgets.aar"),
        root.join("modules/one/android/common.aar"),
    )
    .unwrap();
    aar(
        &root,
        "one",
        "example.third",
        "res/layout/card.xml res/raw/info res/raw/registry.binarypb res/raw/vertex_shader.glsl",
        r#"<TextView xmlns:android="http://schemas.android.com/apk/res/android" android:text="@string/title"/>"#,
        "",
    );
    stage_android_native_views(&plan, &root, &out).unwrap();
    assert!(out.join("resources.zip").is_file());
    let ids = fs::read_to_string(out.join("resource-ids.txt")).unwrap();
    assert_eq!(ids.matches("string/title").count(), 1, "{ids}");
    assert_eq!(ids.matches("raw/vertex_shader").count(), 1, "{ids}");
    let files = fs::read_to_string(out.join("ExactResources.json")).unwrap();
    let inventory: serde_json::Value = serde_json::from_str(&files).unwrap();
    for file in [
        "res/layout/card.xml",
        "res/raw/info",
        "res/raw/registry.binarypb",
        "res/raw/vertex_shader.glsl",
        "resources.arsc",
    ] {
        assert!(inventory["files"][file].is_string(), "{file}: {files}");
    }
    run(
        &out,
        "python3",
        &[
            "-I",
            "-c",
            r#"
import glob,zipfile
entries = [name for jar in glob.glob("*.jar") for name in zipfile.ZipFile(jar).namelist()]
assert "example/first/R$string.class" in entries and "example/third/R$layout.class" in entries, entries
"#,
        ],
    );

    // A newly selected SDK can renumber a symbol in an otherwise unchanged SDK.
    // Its public R constant and the final link's stable-id file must move together.
    let title_id = |stage: &std::path::Path| {
        let ids = fs::read_to_string(stage.join("resource-ids.txt")).unwrap();
        let symbol = ids
            .lines()
            .find(|row| row.contains(":string/title "))
            .unwrap();
        let id = u32::from_str_radix(symbol.split_once("0x").unwrap().1, 16).unwrap();
        let result = std::process::Command::new("javap")
            .current_dir(stage)
            .args([
                "-constants",
                "-classpath",
                "resources.jar",
                "example.first.R$string",
            ])
            .output()
            .unwrap();
        let fields = String::from_utf8(result.stdout).unwrap();
        assert!(
            result.status.success() && fields.contains(&format!("title = {id};")),
            "{fields}"
        );
        id
    };
    let old = title_id(&out);
    aar(
        &root,
        "two",
        "example.second",
        "res/values/strings.xml",
        r#"<resources><string name="alphabet">Earlier</string></resources>"#,
        "",
    );
    let shifted = tmp.path().join("shifted");
    stage_android_native_views(&plan, &root, &shifted).unwrap();
    assert_ne!(old, title_id(&shifted));
    assert_ne!(
        files,
        fs::read_to_string(shifted.join("ExactResources.json")).unwrap()
    );

    // A channel's sound joins the libraries' resources, stored as the final link stores it.
    fs::write(root.join("app.json"), r#"{"app":{"id":"dev.exact.sdk","name":"SDK"},"packages":["local/one","local/two","@exact/notifications"],
"link":["local/one","local/two"],"grants":["notifications.deliver"],"permissions":{"android.permission.POST_NOTIFICATIONS":"Tells you about an alarm."},
"host":{"android":{"notificationChannels":[{"id":"alarms","name":"Alarms","sound":"assets/alarm.wav"}]}}}"#).unwrap();
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("assets/alarm.wav"), [0; 4096]).unwrap();
    fs::write(
        root.join("app.contract"),
        r#"use scheduleLocal from "@exact/notifications"
component App:
  resource volume = ask("speaker") as shape string else empty()
  action remind:
    scheduleLocal(id="a", title="Look", channelId="alarms")
  view:
    button volume press=remind
"#,
    )
    .unwrap();
    let ringing = tmp.path().join("ringing");
    let entry = root.join("app.contract");
    let build = contract::compile_path_for_build(&entry, Default::default(), Some("android"));
    let plan = build.unwrap().compiled.0.unwrap().0;
    stage_android_native_views(&plan, &root, &ringing).unwrap();
    let files = fs::read_to_string(ringing.join("ExactResources.json")).unwrap();
    let inventory: serde_json::Value = serde_json::from_str(&files).unwrap();
    let sound = inventory["files"]["res/raw/exact_sound_423c13f0ca66593d.wav"].as_str();
    assert!(
        sound.is_some_and(|entry| entry.starts_with("0:")),
        "{files}"
    );

    // So does the network security configuration of an app that may send plain HTTP.
    let module = super::super::network::tests::module(&["net.fetch local-network"]);
    let sending = tmp.path().join("sending");
    super::super::stage_hybrid(&plan, &root, &sending, Some(&module)).unwrap();
    let files = fs::read_to_string(sending.join("ExactResources.json")).unwrap();
    assert!(files.contains(super::super::network::FILE), "{files}");
    let manifest = fs::read_to_string(sending.join("AndroidManifest.xml")).unwrap();
    assert!(manifest.contains("@xml/exact_network"), "{manifest}");
}

#[test]
#[ignore = "requires the Android SDK, aapt2 and javac"]
fn seeded_library_resources_link_as_in_a_gradle_build() {
    if ran_apart(
        "native_views::sdk_tests::library_resources::seeded_library_resources_link_as_in_a_gradle_build",
        "dev.exact.sdk",
    ) {
        return;
    }
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let turn = r#"<animated-vector xmlns:aapt="http://schemas.android.com/aapt"
      xmlns:android="http://schemas.android.com/apk/res/android"><aapt:attr name="android:drawable">
      <vector android:width="1dp" android:height="1dp" android:viewportWidth="1" android:viewportHeight="1"/>
    </aapt:attr></animated-vector>"#;
    aar(
        &root,
        "one",
        "example.turn",
        "res/drawable/turn.xml",
        turn,
        "",
    );
    let libraries = root.join("modules/one/android");
    fs::rename(libraries.join("widgets.aar"), libraries.join("turn.aar")).unwrap();
    aar(
        &root,
        "one",
        "example.form",
        "res/layout/form.xml",
        "<example.form.Field/>",
        "",
    );
    fs::rename(libraries.join("widgets.aar"), libraries.join("form.aar")).unwrap();
    let library = |owner, namespace, attributes: &str| {
        let values = format!(
            r#"<resources><string name="search">Search</string><declare-styleable name="Search">{attributes}</declare-styleable></resources>"#
        );
        aar(
            &root,
            owner,
            namespace,
            "res/values/values.xml",
            &values,
            "",
        );
    };
    library(
        "one",
        "example.first",
        r#"<attr name="android:hint"/><attr name="icon" format="reference"/>"#,
    );
    library(
        "two",
        "example.second",
        r#"<attr name="icon"/><attr name="caption" format="string"/>"#,
    );
    let out = tmp.path().join("stage");
    stage_android_native_views(&plan, &root, &out).unwrap();
    let files = fs::read_to_string(out.join("ExactResources.json")).unwrap();
    assert!(files.contains("res/drawable/$turn__0.xml"), "{files}");
    let rules = fs::read_to_string(out.join("layouts.pro")).unwrap();
    assert!(
        rules.contains("-keep class example.form.Field { <init>("),
        "{rules}"
    );
    for class in ["example.first.R$styleable", "example.second.R$styleable"] {
        let result = std::process::Command::new("javap")
            .current_dir(&out)
            .args(["-constants", "-classpath", "resources.jar", class])
            .output()
            .unwrap();
        let fields = String::from_utf8(result.stdout).unwrap();
        for attribute in ["android_hint", "caption", "icon"] {
            assert!(
                fields.contains(&format!(" Search_{attribute} = ")),
                "{fields}"
            );
        }
    }

    library(
        "two",
        "example.second",
        r#"<attr name="icon" format="color"/>"#,
    );
    let error = stage_android_native_views(&plan, &root, &tmp.path().join("refused")).unwrap_err();
    assert!(error.contains("attr/icon"), "{error}");
}

#[test]
#[ignore = "requires the Android SDK, aapt2 and javac"]
fn seeded_a_service_and_the_app_name_the_files_of_a_library() {
    if ran_apart(
        "native_views::sdk_tests::library_resources::seeded_a_service_and_the_app_name_the_files_of_a_library",
        "dev.exact.sdk",
    ) {
        return;
    }
    use crate::native_views::car::{verify, FILE};
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let service = r#"<service android:name="exact.local.one.Assist" android:exported="true"
        android:permission="android.permission.BIND_ACCESSIBILITY_SERVICE">
        <meta-data android:name="android.accessibilityservice" android:resource="@xml/assist"/></service>"#;
    let car = r#"<meta-data android:name="com.google.android.gms.car.application" android:resource="@xml/automotive_app_desc"/>"#;
    declare_components(&root, service, &[service, car].concat());
    let application = format!(
        r#"<application xmlns:android="http://schemas.android.com/apk/res/android">{car}</application>"#
    );
    let library = |files: &str| {
        let xml = r#"<automotiveApp><uses name="notification"/></automotiveApp>"#;
        aar(&root, "one", "example.files", files, xml, &application);
    };
    let out = tmp.path().join("stage");
    library(FILE);
    let error = stage_android_native_views(&plan, &root, &out).unwrap_err();
    assert!(error.contains("xml/assist"), "{error}");

    library(&format!("{FILE} res/xml/assist.xml"));
    stage_android_native_views(&plan, &root, &out).unwrap();
    let ids = fs::read_to_string(out.join("resource-ids.txt")).unwrap();
    let package = crate::hybrid_verify::normalize_package("dev.exact.sdk").unwrap();
    let tree = linked_manifest(&out, &package);
    for name in ["assist", "automotive_app_desc"] {
        let (_, id) = ids.split_once(&format!(":xml/{name} = ")).unwrap();
        let named = format!("resource(0x01010025)=@{}", id.lines().next().unwrap());
        assert_eq!(tree.matches(&named).count(), 1, "{ids}{tree}");
    }

    // The APK check takes the library's descriptor, and only without the service of app.json.
    let manifest = crate::hybrid_verify::app_manifest(&root).unwrap();
    let read = || unreachable!("only the descriptor of carAppService is read");
    verify(&tree, true, true, Some(&manifest), read).unwrap();
    verify(&tree, true, true, None, read).unwrap();
    assert!(verify(&tree, true, false, None, read).is_err());
    let config = root.join("app.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    for (key, declaration) in [
        (
            "mediaBrowserService",
            serde_json::json!({"name":"exact.local.one.Radio"}),
        ),
        (
            "carAppService",
            serde_json::json!({"name": "exact.local.one.Car", "category": "POI", "minCarApiLevel": 1}),
        ),
    ] {
        json["host"]["android"] = serde_json::json!({(key): declaration});
        fs::write(&config, json.to_string()).unwrap();
        let manifest = crate::hybrid_verify::app_manifest(&root).unwrap();
        assert!(verify(&tree, true, true, Some(&manifest), read).is_err());
        let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
        assert!(error.contains("declares it too"), "{error}");
    }
}

#[test]
#[ignore = "requires the Android SDK, aapt2 and javac"]
fn seeded_application_xml_alone_binds_the_apk_manifest() {
    if ran_apart(
        "native_views::sdk_tests::library_resources::seeded_application_xml_alone_binds_the_apk_manifest",
        "dev.exact.sdk",
    ) {
        return;
    }
    use crate::hybrid_verify::{component_tree, normalize_package};
    use crate::native_views::check_release_class;
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let out = tmp.path().join("stage");
    let metadata = r#"<meta-data android:name="example.settings" android:resource="@xml/a"/>"#;
    declare_components(&root, "", metadata);
    let application = format!(
        r#"<application xmlns:android="http://schemas.android.com/apk/res/android">{metadata}</application>"#
    );
    aar(
        &root,
        "one",
        "example.files",
        "res/xml/a.xml res/xml/b.xml",
        "<settings/>",
        &application,
    );
    stage_android_native_views(&plan, &root, &out).unwrap();
    let package = normalize_package("dev.exact.sdk").unwrap();
    let tree = linked_manifest(&out, &package);
    let release = fs::read(out.join("ExactModules.json")).unwrap();
    let resources = fs::read(out.join("ExactResources.json")).unwrap();
    let services = Default::default();
    let receipt = fs::read(out.join("ExactKeep.json")).ok();
    let source = fs::read_to_string(out.join("release.kt")).unwrap();
    let marker = source.split_once("internal class ").unwrap().1.trim();
    let classes = [format!("exact.android.app.{marker}")].into();
    let check = |tree| {
        check_release_class(
            &classes,
            Some(&release),
            Some(&resources),
            None,
            component_tree(tree).0,
            &services,
            receipt.as_deref(),
        )
    };
    check(&tree).unwrap();
    let file = out.join("AndroidManifest.xml");
    let manifest = fs::read_to_string(&file).unwrap();
    fs::write(file, manifest.replace("@xml/a", "@xml/b")).unwrap();
    let changed = linked_manifest(&out, &package);
    assert_ne!(tree, changed);
    assert!(check(&changed).unwrap_err().contains("DEX disagrees"));
}
