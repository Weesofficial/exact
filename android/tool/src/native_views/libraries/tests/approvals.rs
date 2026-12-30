//! Services, the app's own permission and AIDL files, which published libraries declare in parts.

use super::{approved, class_file, read, resource_app, stage_android_native_views, Libraries};

/// The element that a refusal prints for the app's manifest.
fn printed(error: &str) -> String {
    let xml = |line: &&str| line.starts_with('<');
    error.lines().filter(xml).collect()
}

#[test]
fn an_app_keeps_what_its_manifest_says_beside_a_standard_package() {
    let start = r#"<provider android:name="sdk.Start" android:authorities="${applicationId}.start" android:exported="false"/>"#;
    let wake = r#"<receiver android:name="sdk.Wake" android:exported="false"/>"#;
    let post = r#"<service android:name="exact.modules.sdk.Post" android:exported="false"/>"#;
    let mode =
        |value: &str| format!(r#"<meta-data android:name="sdk.mode" android:value="{value}"/>"#);
    let removed =
        |tag: &str, name: &str| format!(r#"<{tag} android:name="{name}" tools:node="remove"/>"#);
    let find = |parts: &str| {
        let part = |name| format!(r#"<meta-data android:name="sdk.{name}" android:value="find"/>"#);
        let parts: String = parts.split(' ').map(part).collect();
        format!(r#"<service android:name="sdk.Find" android:exported="false">{parts}</service>"#)
    };
    let package = [
        &removed("provider", "sdk.Start"),
        wake,
        post,
        &find("One Two"),
        &mode("package"),
    ]
    .concat();
    let library = [start, wake, &find("One Two")].concat();
    let merged = |app: &str, module: &str| {
        let (mut libs, mut reviewed) = (Libraries::default(), Libraries::default());
        read(&mut libs, "", app);
        read(&mut libs, "sdk.module", module);
        read(&mut reviewed, "", &package);
        let keys = libs.approvals.adopt(reviewed.approvals);
        read(&mut libs, "sdk.library", &library);
        libs.approvals.complete(keys);
        libs.check("example.app").unwrap();
        let base = crate::hybrid_verify::hybrid_manifest(29, crate::TARGET_SDK);
        exact_module_schema::android::assemble_android_manifest(&base, &libs.approvals.selected)
            .unwrap()
    };
    let names = [
        "sdk.Start",
        "sdk.Wake",
        "sdk.Post",
        "sdk.Find",
        "sdk.One",
        "sdk.Two",
        "sdk.Own",
        "sdk.Spare",
        "\"package\"",
        "\"app\"",
    ];
    let has = |xml: &str| names.map(|name| xml.matches(name).count());
    assert_eq!(has(&merged("", "")), [0, 1, 1, 1, 1, 1, 0, 0, 1, 0]);
    assert_eq!(has(&merged(start, "")), [1, 1, 1, 1, 1, 1, 0, 0, 1, 0]);
    let one_package =
        removed("provider", "sdk.Start").replace("/>", r#" tools:selector="sdk.library"/>"#);
    assert_eq!(has(&merged(&one_package, "")), has(&merged("", "")));
    // Its own module links the provider that the package removes and a part of the package's service.
    let app = [
        start,
        &removed("receiver", "sdk.Wake"),
        &find("One Own Spare"),
        &mode("app"),
    ]
    .concat();
    let both = merged(&app, &format!("{start}{}", find("One Own")));
    assert_eq!(has(&both), [1, 0, 1, 1, 1, 1, 1, 0, 0, 1]);
}

#[test]
fn seeded_a_refusal_prints_one_service_for_the_parts_of_its_libraries() {
    let part = |attributes: &str, key: &str| {
        format!(
            r#"<service android:name="sdk.Discovery" {attributes} android:exported="false">
                <meta-data android:name="{key}" android:value="sdk.Registrar"/></service>"#
        )
    };
    let messages = format!(
        r#"<service android:name="sdk.Messages" android:directBootAware="true" android:exported="false">
            <intent-filter><action android:name="sdk.WAKE"/></intent-filter>
            <intent-filter android:priority="-500"><action android:name="sdk.MESSAGE"/></intent-filter>
        </service>{}"#,
        part("", "sdk.parts:sdk.MessagesRegistrar")
    );
    let common = part(
        r#"android:directBootAware="true" tools:targetApi="n""#,
        "sdk.parts:sdk.CommonRegistrar",
    );
    let jobs = r#"<service android:name="sdk.Discovery" android:exported="false"/>
        <service android:name="sdk.Messages" android:exported="false"/>
        <service android:name="sdk.Job" android:exported="false" android:permission="sdk.BIND"/>"#;
    let inputs = [
        ("messages", messages.as_str()),
        ("common", &common),
        ("jobs", jobs),
    ];
    let error = approved("", &inputs).unwrap_err();
    let heading = "Approve application/service sdk.Discovery from common, jobs, messages with this element in android/AndroidManifest.xml";
    assert!(error.contains(heading), "{error}");
    let approval = printed(&error);
    let merged = approved(&approval, &inputs).unwrap();
    for text in [
        r#"<service android:name="sdk.Discovery" android:directBootAware="true" android:exported="false">"#,
        r#"<service android:name="sdk.Messages" android:directBootAware="true" android:exported="false"><intent-filter android:priority="-500">"#,
        r#"<service android:name="sdk.Job" android:exported="false" android:permission="sdk.BIND">"#,
        "sdk.parts:sdk.CommonRegistrar",
        "sdk.parts:sdk.MessagesRegistrar",
    ] {
        assert_eq!(merged.matches(text).count(), 1, "{text} in {merged}");
    }
    let wake = r#"<intent-filter><action android:name="sdk.WAKE"/></intent-filter>"#;
    let filter = r#"<intent-filter android:priority"#;
    let reordered = approval
        .replace(wake, "")
        .replace(filter, &format!("{wake}{filter}"));
    assert_ne!(reordered, approval);
    assert_eq!(approved(&reordered, &inputs).unwrap(), merged);
    let fewer = approved(&approval, &inputs[1..]).unwrap();
    assert!(fewer.contains("CommonRegistrar") && !fewer.contains("MessagesRegistrar"));
    assert!(!fewer.contains("sdk.MESSAGE"), "{fewer}");
    let jobs = approved(&approval, &inputs[2..]).unwrap();
    assert!(!jobs.contains("Registrar"), "{jobs}");

    for (value, changed) in [
        ("sdk.CommonRegistrar", "sdk.OtherRegistrar"),
        ("sdk.Registrar", "sdk.Other"),
        ("-500", "500"),
        ("sdk.MESSAGE", "sdk.OTHER"),
        (r#"directBootAware="true""#, r#"directBootAware="false""#),
        ("sdk.BIND", "sdk.OPEN"),
        (r#" android:permission="sdk.BIND""#, ""),
    ] {
        let changed = approval.replace(value, changed);
        let error = approved(&changed, &inputs).unwrap_err();
        assert!(error.contains("Approve application/service"), "{error}");
    }
    let remove =
        r#"<service android:name="sdk.Discovery" tools:node="remove" tools:selector="common"/>"#;
    let removed = approved(remove, &inputs[1..2]).unwrap();
    assert!(!removed.contains("sdk.Discovery"));
}

#[test]
fn seeded_a_refusal_prints_what_a_library_declares_now() {
    let receiver = |key: &str| {
        format!(
            r#"<receiver android:name="sdk.Boot" android:exported="false">
                <meta-data android:name="{key}" android:value="1"/></receiver>"#
        )
    };
    let after = receiver("sdk.after");
    let inputs = [("boot", after.as_str())];
    let error = approved(&receiver("sdk.before"), &inputs).unwrap_err();
    let merged = approved(&printed(&error), &inputs).unwrap();
    assert!(!merged.contains("sdk.before"), "{merged}");
}

#[test]
fn seeded_an_exported_component_needs_a_permission() {
    let provider = r#"<provider android:name="sdk.Init" android:authorities="${applicationId}.init"
        android:directBootAware="true" android:exported="false" android:initOrder="100"/>"#;
    approved(provider, &[("sdk", provider)]).unwrap();
    for (value, changed) in [("100", "first"), ("=\"true\"", "=\"yes\"")] {
        let changed = provider.replace(value, changed);
        assert!(approved(&changed, &[("sdk", &changed)]).is_err(), "{value}");
    }
    for tag in ["service", "receiver"] {
        let private = format!(r#"<{tag} android:name="sdk.Alarm" android:exported="false"/>"#);
        approved(&private, &[("sdk", &private)]).unwrap();
        assert!(approved("", &[("sdk", &private)]).is_err());
        let open = private.replace("false", "true");
        let error = approved(&open, &[("sdk", &open)]).unwrap_err();
        assert!(error.contains("exported without a permission"), "{error}");
        // The library's own element stays refused, but the app can do without it.
        let remove = open.replace(r#"android:exported="true""#, r#"tools:node="remove""#);
        assert!(!approved(&remove, &[("sdk", &open)])
            .unwrap()
            .contains("sdk.Alarm"));
        let guarded = open.replace("/>", r#" android:permission="sdk.BIND"/>"#);
        approved(&guarded, &[("sdk", &guarded)]).unwrap();
    }
}

#[test]
fn seeded_a_component_keeps_what_published_libraries_write() {
    let library = r#"<service android:name="sdk.Jobs$Service" android:enabled="@bool/sdk_jobs"
        android:exported="false" tools:ignore="MissingClass,Instantiatable" tools:node="merge">
        <meta-data android:name="sdk.Jobs$Service.PROVIDER" android:value="sdk.Config$Provider"/></service>"#;
    let error = approved("", &[("sdk", library)]).unwrap_err();
    let merged = approved(&printed(&error), &[("sdk", library)]).unwrap();
    let service = r#"<service android:name="sdk.Jobs$Service" android:enabled="@bool/sdk_jobs" android:exported="false"><meta-data android:name="sdk.Jobs$Service.PROVIDER" android:value="sdk.Config$Provider"/></service>"#;
    assert!(merged.contains(service), "{merged}");
    for (value, changed) in [
        ("sdk.Jobs$Service\"", "sdk.Jobs$\""),
        ("sdk.Jobs$Service\"", "${applicationId}.Jobs\""),
        ("@bool/sdk_jobs", "@string/sdk_jobs"),
        ("@bool/", "@bool/${"),
        (r#"exported="false""#, r#"exported="@bool/sdk_jobs""#),
        (r#"node="merge""#, r#"node="replace""#),
    ] {
        let changed = library.replace(value, changed);
        let error = approved(&changed, &[("sdk", &changed)]).unwrap_err();
        assert!(
            error.contains("unsupported Android contribution"),
            "{error}"
        );
    }
}

#[test]
fn seeded_an_attribute_without_effect_needs_no_approval_and_the_others_do() {
    // As in the manifests of Credential Manager, Google sign-in, Play Core and AndroidX Lifecycle.
    let library = r#"<activity android:name="sdk.Hidden" android:enabled="true" android:exported="false"
            android:configChanges="orientation|screenSize" android:fitsSystemWindows="true" android:theme="@style/Theme.Hidden"/>
        <activity android:name="sdk.SignIn" android:excludeFromRecents="true" android:exported="false"/>
        <activity android:name="sdk.Dialog" android:exported="false" android:stateNotNeeded="true"/>
        <provider android:name="sdk.Lifecycle" android:authorities="${applicationId}.lifecycle"
            android:exported="false" android:multiprocess="true"/>
        <service android:name="sdk.Revocation" android:enabled="true" android:exported="true"
            android:permission="sdk.REVOKE" android:visibleToInstantApps="true"/>"#;
    let error = approved("", &[("sdk", library)]).unwrap_err();
    assert_eq!(error.matches("Approve application/").count(), 5, "{error}");
    let approval = printed(&error);
    let merged = approved(&approval, &[("sdk", library)]).unwrap();
    assert_eq!(merged, approved(library, &[("sdk", library)]).unwrap());
    let hidden = r#"<activity android:name="sdk.Hidden" android:configChanges="orientation|screenSize" android:exported="false" android:theme="@style/Theme.Hidden">"#;
    assert!(merged.contains(hidden), "{merged}");
    for attribute in [
        r#" android:excludeFromRecents="true""#,
        r#" android:stateNotNeeded="true""#,
        r#" android:multiprocess="true""#,
        r#" android:visibleToInstantApps="true""#,
    ] {
        assert_eq!(merged.matches(attribute).count(), 1, "{merged}");
        let without = approval.replace(attribute, "");
        let error = approved(&without, &[("sdk", library)]).unwrap_err();
        assert!(error.contains(attribute), "{error}");
        let invalid = library.replace(attribute, &attribute.replace("true", "@bool/sdk"));
        let error = approved(&invalid, &[("sdk", &invalid)]).unwrap_err();
        assert!(error.contains("unsupported"), "{error}");
    }
    for (valid, invalid) in [
        (
            r#"fitsSystemWindows="true""#,
            r#"fitsSystemWindows="maybe""#,
        ),
        (r#"configChanges="orientation"#, r#"launchMode="singleTop"#),
    ] {
        let invalid = library.replace(valid, invalid);
        let error = approved(&invalid, &[("sdk", &invalid)]).unwrap_err();
        assert!(error.contains("unsupported"), "{error}");
    }
    let mode = library.replace(
        "configChanges=\"orientation|screenSize",
        "launchMode=\"singleTop",
    );
    let merged = approved(&mode, &[("sdk", &mode)]).unwrap();
    assert!(merged.contains(r#"launchMode="singleTop""#), "{merged}");
    // A component that the library turns off stays off.
    let off = library.replace(r#"enabled="true""#, r#"enabled="false""#);
    assert!(approved(&approval, &[("sdk", &off)]).is_err());
}

#[test]
fn seeded_only_a_component_of_a_module_changes_the_release_class() {
    use crate::native_views::libraries::release_source;
    use exact_module_schema::BundleContribution::AndroidComponent;
    let selected = |element: &str, name: &str| {
        let component = exact_module_schema::android::Component {
            element: element.into(),
            name: name.into(),
            attributes: Default::default(),
            metadata: Default::default(),
            properties: Default::default(),
            filters: Vec::new(),
        };
        release_source("Marker", &[AndroidComponent(component)])
    };
    let plain = "package exact.android.app\n\ninternal class Marker\n";
    assert_eq!(selected("service", "sdk.Messages"), plain);
    assert_eq!(selected("provider", "sdk.Files"), plain);
    // Quoted, since a slug can be a word of Kotlin.
    assert!(selected("service", "exact.local.when.Track$Service")
        .contains("listOf<android.app.Service>(`exact`.`local`.`when`.`Track`.`Service`())"));
    // The compiler refuses a provider that a package names and does not have.
    assert!(
        selected("provider", "exact.modules.clip.Pictures").contains(
            "listOf<android.content.ContentProvider>(`exact`.`modules`.`clip`.`Pictures`())"
        )
    );
}

#[test]
fn seeded_one_approval_admits_a_permission_that_only_the_app_can_hold() {
    // Permissions stand beside the application element that `approved` writes.
    let root = |xml: &str| format!("</application>{xml}<application>");
    let library = root(
        r#"<permission android:name="${applicationId}.PRIVATE" android:protectionLevel="signature"/>
        <uses-permission android:name="${applicationId}.PRIVATE"/>"#,
    );
    let error = approved("", &[("sdk", &library)]).unwrap_err();
    assert_eq!(error.matches("Approve permission").count(), 1, "{error}");
    let merged = approved(&root(&printed(&error)), &[("sdk", &library)]).unwrap();
    for text in [
        r#"<permission android:name="${applicationId}.PRIVATE" android:protectionLevel="signature">"#,
        r#"<uses-permission android:name="${applicationId}.PRIVATE"/>"#,
    ] {
        assert_eq!(merged.matches(text).count(), 1, "{merged}");
    }
    assert_eq!(merged, approved(&library, &[("sdk", &library)]).unwrap());
    for (value, changed) in [
        ("signature", "normal"),
        ("${applicationId}", "com.other"),
        (".PRIVATE", ""),
    ] {
        let changed = library.replace(value, changed);
        assert!(approved(&changed, &[("sdk", &changed)]).is_err(), "{value}");
    }
}

#[test]
fn seeded_the_app_approves_the_class_that_makes_its_components() {
    let open = |attributes: &str| format!("</application><application {attributes}>");
    let library = open(r#"android:appComponentFactory="sdk.Factory""#);
    let error = approved("", &[("sdk", &library)]).unwrap_err();
    assert!(
        error.contains(r#"android:appComponentFactory="sdk.Factory""#),
        "{error}"
    );
    let merged = approved(&library, &[("sdk", &library)]).unwrap();
    assert!(merged.contains(r#"<application android:appComponentFactory="sdk.Factory""#));
    for other in [
        r#"android:appComponentFactory="sdk.Other""#,
        r#"android:appComponentFactory="exact.android.ExactActivity""#,
        r#"android:debuggable="true""#,
    ] {
        let other = open(other);
        assert!(approved(&other, &[("sdk", &library)]).is_err());
    }
}

#[test]
fn seeded_the_app_approves_a_shared_library_of_the_device() {
    let optional =
        r#"<uses-library android:name="androidx.window.extensions" android:required="false"/>"#;
    let required = r#"<uses-library android:name="sdk.scanner"/>"#;
    let inputs = [
        ("window", optional),
        ("panes", optional),
        ("scan", required),
    ];
    let error = approved("", &inputs).unwrap_err();
    let heading = "Approve application/uses-library androidx.window.extensions from panes, window with this element";
    assert!(error.contains(heading), "{error}");
    let approval = printed(&error);
    let merged = approved(&approval, &inputs).unwrap();
    for text in [
        r#"<uses-library android:name="androidx.window.extensions" android:required="false">"#,
        r#"<uses-library android:name="sdk.scanner" android:required="true">"#,
    ] {
        assert_eq!(merged.matches(text).count(), 1, "{merged}");
    }
    // A required library limits the devices that can install the app.
    let changed = approval.replace(r#"required="true""#, r#"required="false""#);
    let error = approved(&changed, &inputs).unwrap_err();
    assert!(
        error.contains("Approve application/uses-library sdk.scanner"),
        "{error}"
    );
    let remove = r#"<uses-library android:name="sdk.scanner" tools:node="remove"/>"#;
    let removed = approved(remove, &inputs[2..]).unwrap();
    assert!(!removed.contains("sdk.scanner"), "{removed}");
}

#[test]
fn seeded_window_extensions_are_declared_once_with_a_library_that_declares_them() {
    let (tmp, _) = resource_app();
    let app = tmp.path().join("app");
    let source = "type V = { devicePosture: string }\nroutes nav:\n  home \"/\"\n  open \"/open\" ?url: string = \"\"\ncomponent App:\n  resource v = exactViewport() as shape V\n  view:\n    text \"SDK\"\n";
    std::fs::write(app.join("app.contract"), source).unwrap();
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let manifest = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application>
        <uses-library android:name="androidx.window.extensions" android:required="false"/></application></manifest>"#;
    let aar = crate::hybrid_fixture::zip(
        &[("AndroidManifest.xml", manifest.as_bytes(), 0)],
        false,
        None,
    );
    std::fs::write(app.join("modules/one/android/window.aar"), aar).unwrap();
    std::fs::create_dir(app.join("android")).unwrap();
    std::fs::write(app.join("android/AndroidManifest.xml"), manifest).unwrap();
    let out = tmp.path().join("stage");
    stage_android_native_views(&plan, &app, &out).unwrap();
    let merged = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert_eq!(
        merged.matches("androidx.window.extensions").count(),
        1,
        "{merged}"
    );
}

#[test]
fn seeded_an_aidl_file_may_only_name_compiled_classes() {
    use crate::hybrid_fixture::zip;
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let path = root.join("modules/one/android/lib.aar");
    let [event, part] = ["sdk/Event", "sdk/Event$Part"].map(class_file);
    let jar = zip(
        &[
            ("sdk/Event.class", &event, 0),
            ("sdk/Event$Part.class", &part, 0),
        ],
        false,
        None,
    );
    let check = |aidl: &str| {
        let aar = zip(
            &[
                ("AndroidManifest.xml", b"<manifest/>", 0),
                ("aidl/sdk/Event.aidl", aidl.as_bytes(), 8),
                // Neither changes what the library does.
                ("baseline-prof.txt", b"HSPLsdk/Event;-><init>()V", 8),
                ("inspector.jar", b"inspector", 0),
                ("classes.jar", &jar, 0),
            ],
            false,
            None,
        );
        std::fs::write(&path, aar).unwrap();
        crate::check_manifests(&plan, &root, 29)
    };
    check("package sdk;\n\nparcelable Event;\n").unwrap();
    check("/* No interface here. */\npackage sdk; // sdk\n@JavaOnlyStableParcelable parcelable Event;\nparcelable Event.Part;").unwrap();
    let unsupported = "unsupported Android library contribution";
    for (aidl, reason) in [
        ("package sdk; interface Event { void send(); }", unsupported),
        (
            "package sdk; parcelable Event; interface Sender {}",
            unsupported,
        ),
        ("package sdk; parcelable Event { int id; }", unsupported),
        ("parcelable Event;", unsupported),
        (
            "package sdk; parcelable Event; parcelable Absent;",
            "no class sdk.Absent in this archive",
        ),
    ] {
        let error = check(aidl).unwrap_err();
        let entry = format!("lib.aar!/aidl/sdk/Event.aidl: {reason}");
        assert!(error.contains(&entry), "{error}");
    }
}

#[test]
fn seeded_the_app_approves_why_a_service_has_a_special_use() {
    let subtype = |value: &str| {
        format!(
            r#"<property android:name="android.app.PROPERTY_SPECIAL_USE_FGS_SUBTYPE" android:value="{value}"/>"#
        )
    };
    let service = |types: &str, children: &str| {
        format!(
            r#"<service android:name="sdk.Track" android:exported="false" android:foregroundServiceType="{types}">{children}</service>"#
        )
    };
    let reason = subtype("Keeps the user's &quot;ride&quot; &amp; map, &lt;live&gt;: 5% – é");
    let library = service("location|specialUse", &reason);
    // The refusal prints the approval, and the app keeps the one text of its two libraries.
    let error = approved("", &[("sdk", &library)]).unwrap_err();
    let merged = approved(&printed(&error), &[("sdk", &library), ("jobs", &library)]).unwrap();
    assert_eq!(merged.matches(&library).count(), 1, "{merged}");

    let other = service("location|specialUse", &subtype("Another use"));
    let silent = service("location|specialUse", "");
    // The app can add the type and the text to a service that its library declares without them.
    let plain = r#"<service android:name="sdk.Track" android:exported="false"/>"#;
    for libraries in [
        &[("jobs", plain)][..],
        &[("jobs", silent.as_str())],
        &[("jobs", plain), ("sdk", &library), ("copy", &library)],
    ] {
        let merged = approved(&library, libraries).unwrap();
        assert_eq!(merged.matches(&library).count(), 1, "{merged}");
        assert_eq!(merged.matches("sdk.Track").count(), 1, "{merged}");
    }
    // A type that the library declares cannot get another one beside it.
    let location = service("location", "");
    for (app, second) in [
        (&library, &location),
        (&other, &library),
        (&silent, &library),
        // Two libraries that disagree cannot share one approval.
        (&library, &other),
    ] {
        let error = approved(app, &[("sdk", &library), ("jobs", second)]).unwrap_err();
        assert!(
            error.contains("Approve application/service sdk.Track"),
            "{error}"
        );
    }

    let mut refused = vec![
        service("location", &reason),
        service("specialUse", &reason.repeat(2)),
        service(
            "specialUse",
            &reason.replace("/>", "><meta-data/></property>"),
        ),
        service("specialUse", &reason.replace("value=", "resource=")),
        library.replace(
            r#" android:foregroundServiceType="location|specialUse""#,
            "",
        ),
    ];
    for value in [
        "",
        "@string/reason",
        " ?reason",
        r"two\nlines",
        "two&#10;lines",
        "${reason}",
        "EXACT_APP_NAME",
    ] {
        refused.push(service("specialUse", &subtype(value)));
    }
    for xml in refused {
        let error = approved(&xml, &[("sdk", &xml)]).unwrap_err();
        let problem = "SUBTYPE needs one literal value and the service type specialUse.";
        assert_eq!(error.matches(problem).count(), 2, "{xml}: {error}");
    }
    for child in [
        r#"<property android:name="sdk.other" android:value="1"/>"#,
        r#"<layout android:name="sdk.other"/>"#,
    ] {
        let xml = service("specialUse", child);
        let error = approved(&xml, &[("sdk", &xml)]).unwrap_err();
        let tag = &child[1..child.find(' ').unwrap()];
        let problem = format!("Its child {tag} sdk.other is not supported.");
        assert!(error.contains(&problem), "{error}");
    }
}

#[test]
fn seeded_a_library_can_write_the_merge_that_is_the_default() {
    let window = |rest: &str| format!(r#"<uses-library android:name="sdk.window" {rest}/>"#);
    let optional = window(r#"android:required="false""#);
    let merged = |app: &str, second: &str| {
        let first = window(r#"android:required="false" tools:node="merge" tools:ignore="All""#);
        approved(app, &[("one", &first), ("two", second)])
    };
    let xml = merged(&optional, &optional).unwrap();
    assert_eq!(xml.matches("sdk.window").count(), 1, "{xml}");
    assert!(xml.contains(r#"android:name="sdk.window" android:required="false""#));
    assert!(!xml.contains("tools:"), "{xml}");
    // The app cannot require what its libraries leave optional.
    let error = merged(&window(""), &optional).unwrap_err();
    assert!(error.contains("Approve application/uses-library sdk.window from one, two"));
    for directive in [
        r#"node="remove""#,
        r#"node="replace""#,
        r#"replace="android:required""#,
        r#"later="1""#,
    ] {
        let second = window(&format!(r#"android:required="false" tools:{directive}"#));
        let error = merged(&optional, &second).unwrap_err();
        let entry = format!("two: unsupported Android contribution application/uses-library sdk.window. Its tools:{directive} is not supported.");
        assert!(error.contains(&entry), "{error}");
    }
    let mode = r#"<meta-data android:name="sdk.mode" android:value="1" tools:node="merge"/>"#;
    approved(mode, &[("sdk", mode)]).unwrap();

    // The same directives on the parts of a component change nothing either.
    let viewer = |note: &str| {
        format!(
            r#"<service android:name="sdk.Track" android:exported="false" android:foregroundServiceType="specialUse"><property {note} android:name="android.app.PROPERTY_SPECIAL_USE_FGS_SUBTYPE" android:value="Tracks"/></service>
            <activity android:name="sdk.View" android:exported="true"><intent-filter {note}><action {note} android:name="android.intent.action.VIEW"/><category {note} android:name="android.intent.category.DEFAULT"/><data {note} android:scheme="sdk" android:host="open"/></intent-filter></activity>"#
        )
    };
    let noted = viewer(r#"tools:node="merge" tools:ignore="All" tools:targetApi="34""#);
    let xml = approved(&viewer(""), &[("sdk", &noted)]).unwrap();
    assert!(xml.contains(r#"android:scheme="sdk" android:host="open""#));
    assert!(!xml.contains("tools:"), "{xml}");
    let replaced = viewer(r#"tools:node="replace""#);
    let error = approved(&viewer(""), &[("sdk", &replaced)]).unwrap_err();
    for child in ["property android.app.PROPERTY", "intent-filter"] {
        assert!(error.contains(child), "{error}");
    }
}

#[test]
fn storage_read_preserves_the_api_32_limit() {
    use std::fs;
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let config = root.join("app.json");
    let module = root.join("modules/one/android/AndroidManifest.xml");
    let app = root.join("android/AndroidManifest.xml");
    let read = "android.permission.READ_EXTERNAL_STORAGE";
    let cap = r#"android:maxSdkVersion="32""#;
    let bare = format!(
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><uses-permission android:name="{read}"/></manifest>"#
    );
    let capped = bare.replace("/>", &format!(" {cap}/>"));
    fs::write(&module, &capped).unwrap();
    let check = || crate::check_manifests(&plan, &root, 29);
    let error = check().unwrap_err();
    assert!(error.contains("app.json android.permissions"), "{error}");

    let mut settings: serde_json::Value =
        serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    settings["android"]["permissions"] = serde_json::json!([read]);
    fs::write(config, settings.to_string()).unwrap();
    let stage = |label| {
        let out = tmp.path().join(label);
        stage_android_native_views(&plan, &root, &out).unwrap();
        fs::read_to_string(out.join("AndroidManifest.xml")).unwrap()
    };
    let one_capped_read = |xml: String| {
        assert_eq!(xml.matches(read).count(), 1, "{xml}");
        assert!(
            xml.contains(&format!(r#"android:name="{read}" {cap}"#)),
            "{xml}"
        );
    };
    one_capped_read(stage("module"));
    fs::create_dir(root.join("android")).unwrap();
    fs::write(&app, &bare).unwrap();
    one_capped_read(stage("bare-app"));
    fs::write(&module, &bare).unwrap();
    let xml = stage("uncapped");
    assert!(
        xml.contains(read) && !xml.contains("maxSdkVersion"),
        "{xml}"
    );
    fs::write(&app, &capped).unwrap();
    one_capped_read(stage("bare-module"));
    fs::write(&module, &capped).unwrap();
    one_capped_read(stage("both"));

    for invalid in [
        capped.replace(read, "android.permission.CAMERA"),
        capped.replace("32", "33"),
        capped.replace("/>", r#" android:usesPermissionFlags="neverForLocation"/>"#),
        capped.replace("/>", r#" android:extra="1"/>"#),
    ] {
        fs::write(&app, invalid).unwrap();
        let error = check().unwrap_err();
        assert!(
            error.contains("unsupported Android contribution"),
            "{error}"
        );
    }
}

#[test]
fn bluetooth_scan_requires_the_apps_assertion_and_permission() {
    use std::fs;
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let config = root.join("app.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    let scan = "android.permission.BLUETOOTH_SCAN";
    let plain = format!(
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><uses-permission android:name="{scan}"/></manifest>"#
    );
    let assertion = r#"android:usesPermissionFlags="neverForLocation""#;
    let flagged = plain.replace("/>", &format!(" {assertion}/>"));
    let module = root.join("modules/one/android/AndroidManifest.xml");
    let app = root.join("android/AndroidManifest.xml");
    fs::create_dir(root.join("android")).unwrap();
    fs::write(&module, &plain).unwrap();
    fs::write(&app, &flagged).unwrap();
    let check = || crate::check_manifests(&plan, &root, 29);
    let error = check().unwrap_err();
    assert!(error.contains("app.json android.permissions"), "{error}");

    settings["android"]["permissions"] = serde_json::json!([scan]);
    fs::write(config, settings.to_string()).unwrap();
    for (label, request) in [("bare", &plain), ("matching", &flagged)] {
        fs::write(&module, request).unwrap();
        check().unwrap();
        let out = tmp.path().join(label);
        stage_android_native_views(&plan, &root, &out).unwrap();
        let xml = fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
        assert_eq!(xml.matches(scan).count(), 1, "{xml}");
        assert_eq!(xml.matches(assertion).count(), 1, "{xml}");
    }
    fs::remove_file(&app).unwrap();
    let error = check().unwrap_err();
    assert!(error.contains("android/AndroidManifest.xml"), "{error}");
    fs::write(&module, &plain).unwrap();
    let out = tmp.path().join("ordinary");
    stage_android_native_views(&plan, &root, &out).unwrap();
    let xml = fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(
        xml.contains(scan) && !xml.contains("usesPermissionFlags"),
        "{xml}"
    );

    for invalid in [
        flagged.replace(scan, "android.permission.BLUETOOTH_CONNECT"),
        flagged.replace("neverForLocation", "neverForLocation|other"),
        flagged.replace("/>", r#" android:maxSdkVersion="31"/>"#),
    ] {
        fs::write(&app, invalid).unwrap();
        let error = check().unwrap_err();
        assert!(
            error.contains("unsupported Android contribution"),
            "{error}"
        );
    }
}

#[test]
fn a_refused_component_names_its_attribute_and_a_tile_has_a_name_and_an_icon() {
    let tile = r#"<service android:name="sdk.BackTile" android:exported="true"
            android:icon="@android:drawable/ic_menu_revert" android:label="Back &amp; forth"
            android:permission="android.permission.BIND_QUICK_SETTINGS_TILE">
        <intent-filter><action android:name="android.service.quicksettings.action.QS_TILE"/></intent-filter></service>"#;
    let error = approved("", &[("sdk", tile)]).unwrap_err();
    let merged = approved(&printed(&error), &[("sdk", tile)]).unwrap();
    assert_eq!(merged, approved(tile, &[("sdk", tile)]).unwrap());
    for kept in [
        r#"android:icon="@android:drawable/ic_menu_revert""#,
        r#"android:label="Back &amp; forth""#,
    ] {
        assert!(merged.contains(kept), "{merged}");
    }
    let icon = "@android:drawable/ic_menu_revert";
    for (from, to) in [
        ("Back &amp; forth", "@string/back"),
        (icon, "@drawable/back"),
        (icon, "@mipmap/back"),
    ] {
        let other = tile.replace(from, to);
        assert!(approved(&other, &[("sdk", &other)]).unwrap().contains(to));
    }
    for (from, to, named) in [
        (
            "Back &amp; forth",
            "@style/a",
            r#"android:label="@style/a""#,
        ),
        (icon, "back.png", r#"android:icon="back.png""#),
        ("android:icon", "android:banner", "android:banner="),
        ("android:icon", "icon", "icon="),
    ] {
        let other = tile.replace(from, to);
        let error = approved(&other, &[("sdk", &other)]).unwrap_err();
        assert!(
            error.contains(&format!("BackTile. Its {named}")) && error.contains("is not supported"),
            "{error}"
        );
    }
    let provider = r#"<provider android:name="sdk.Files" android:authorities="sdk.files"
        android:exported="false" android:label="Files"/>"#;
    let error = approved(provider, &[("sdk", provider)]).unwrap_err();
    assert!(
        error.contains(r#"Its android:label="Files" is not supported"#),
        "{error}"
    );
}

#[test]
fn an_unknown_generated_service_has_no_permission_exception() {
    let mut libraries = Libraries::default();
    libraries.declare(exact_module_schema::android::Component {
        element: "service".into(),
        name: "example.Other".into(),
        attributes: [("exported".into(), "true".into())].into(),
        metadata: Default::default(),
        properties: Default::default(),
        filters: vec![r#"<intent-filter><action android:name="android.media.browse.MediaBrowserService"/><action android:name="example.Other"/></intent-filter>"#.into()],
    });
    assert!(libraries
        .check("example.app")
        .unwrap_err()
        .contains("example.Other"));
}

#[test]
fn seeded_the_app_approves_an_xml_file_that_a_library_names() {
    let file = r#"<meta-data android:name="sdk.settings" android:resource="@xml/sdk_settings"/>"#;
    let mode = r#"<meta-data android:name="sdk.mode" android:value="quiet"/>"#;
    let within = |tag: &str, children: &str| match tag {
        "application" => children.to_owned(),
        _ => {
            format!(r#"<{tag} android:name="sdk.Part" android:exported="false">{children}</{tag}>"#)
        }
    };
    for (tag, problem) in [
        (
            "application",
            "unsupported Android contribution application/meta-data",
        ),
        (
            "service",
            "Its child meta-data sdk.settings is not supported.",
        ),
    ] {
        let short = within(tag, &file.replace("sdk_settings", "a"));
        assert!(approved(&short, &[("sdk", &short)])
            .unwrap()
            .contains(&short));
        let library = within(tag, file);
        let merged = approved(&library, &[("sdk", &library)]).unwrap();
        assert_eq!(merged.matches(&library).count(), 1, "{merged}");
        assert!(!approved(&library, &[]).unwrap().contains(file));
        for app in [
            String::new(),
            library.replace("sdk_settings", "other"),
            library.replace("resource=", "value="),
        ] {
            let error = approved(&app, &[("sdk", &library)]).unwrap_err();
            assert!(error.contains("Approve application/"), "{error}");
        }
        for refused in [
            file.replace("sdk_settings", ""),
            file.replace("sdk_settings", "1invalid"),
            file.replace("sdk_settings", "settings.xml"),
            file.replace("@xml/", "@raw/"),
            file.replace("@xml/", "@string/"),
            file.replace("@xml/", "@android:xml/"),
            file.replace("@xml/", "@xml/${"),
            file.replace("/>", r#" android:value="1"/>"#),
            file.replace("/>", "><meta-data/></meta-data>"),
        ] {
            let xml = within(tag, &refused);
            let error = approved(&xml, &[("sdk", &xml)]).unwrap_err();
            assert_eq!(error.matches(problem).count(), 2, "{xml}: {error}");
        }
    }

    // Each library can declare its part of a service, and a name stands for one entry.
    let service = |children: &str| within("service", children);
    let library = service(&[mode, file].concat());
    let parts = [("mode", &*service(mode)), ("sdk", &*service(file))];
    assert!(approved(&library, &parts).unwrap().contains(&library));
    let number = mode.replace("sdk.mode", "sdk.settings");
    for twice in [[file, file], [file, &number], [&number, file]] {
        let xml = service(&twice.concat());
        assert!(approved(&xml, &[("sdk", &xml)]).is_err(), "{xml}");
    }
    let (literal, named) = (within("receiver", mode), within("receiver", file));
    approved(&literal, &[("sdk", &literal)]).unwrap();
    assert!(approved(&named, &[("sdk", &named)]).is_err());
}

#[test]
fn seeded_locked_xml_archive_must_match_the_gradle_digest() {
    use crate::hybrid_fixture::zip;
    use sha2::{Digest, Sha256};
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    fs::create_dir_all(work.join("SDK/gradle")).unwrap();
    let aar = zip(
        &[
            (
                "AndroidManifest.xml",
                br#"<manifest package="example.settings"/>"#,
                0,
            ),
            ("res/xml/assist.xml", b"<settings/>", 0),
        ],
        false,
        None,
    );
    fs::write(work.join("settings.aar"), &aar).unwrap();
    fs::write(work.join("product.jar"), zip(&[], false, None)).unwrap();
    fs::write(work.join("graph.json"), r#"{"product":"product.jar","edges":{},"dependencies":[{"module":"example:settings","version":"1","file":"settings.aar","via":"settings"}]}"#).unwrap();
    let pom = format!("{:x}", Sha256::digest("<project/>"));
    let stage = |hash: String| {
        fs::write(
            work.join("SDK/gradle/verification-metadata.xml"),
            format!(
                r#"<verification-metadata>
<configuration><verify-metadata>true</verify-metadata></configuration>
<components><component group="example" name="settings" version="1">
<artifact name="settings.pom"><sha256 value="{pom}"/></artifact>
<artifact name="settings.aar"><sha256 value="{hash}"/></artifact>
</component></components></verification-metadata>"#
            ),
        )
        .unwrap();
        std::process::Command::new("python3")
            .current_dir(&work)
            .args(["-I", "-c", super::super::STAGE])
            .arg(&work)
            .args([super::super::KOTLIN, "", "false"])
            .env_remove("KOTLIN_STDLIB")
            .output()
            .unwrap()
    };
    let ok = stage(format!("{:x}", Sha256::digest(&aar)));
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(result["refusals"], serde_json::json!([]));
    let bad = stage("0".repeat(64));
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("expected locked SHA-256"));
}
