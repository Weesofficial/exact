use super::*;
use serde_json::json;

pub(super) fn plist(identifier: &str, high_refresh: bool, multiple_scenes: bool) -> String {
    let opts = publication::plist_options(
        identifier,
        "Hello",
        high_refresh,
        multiple_scenes,
        Vec::new(),
        &contract::Manifest::default(),
    )
    .unwrap();
    exact_apple_stamp::plist::render_info_plist(&opts)
}

#[test]
fn host_floor_comes_from_minos_not_the_sdk() {
    use dev_host::linked_minimum;
    for version in ["16.0", "17.0", "18.2.1"] {
        let build = format!("  cmd LC_BUILD_VERSION\n    minos {version}\n      sdk 27.3");
        assert_eq!(linked_minimum(&build).unwrap(), version);
    }
    for invalid in ["sdk 27.3", "minos unknown", "minos 16.0\nminos 17.0"] {
        assert!(linked_minimum(invalid).is_err());
    }
}

#[test]
fn only_hosts_a_person_runs_link_live_transport() {
    use prebuilt::Recipe;
    use ResidentKind::*;
    let template = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let notes = contract::compile_path(&root().join("apps/notes/app.contract")).unwrap();
    assert!(transport::should_link(true, false, &notes));
    assert!(!transport::should_link(false, false, &notes));
    let pack = Recipe::LIVE;
    assert_ne!(pack.cache_recipe(), Recipe::new(Core).cache_recipe());
    assert!(pack.cache_recipe().contains(pack.rust_features().unwrap()));
    assert!(!transport::should_link(true, false, &template));
    for (recipe, live) in [
        (pack, true),
        (Recipe::new(Core), false),
        (Recipe::new(Calls), false),
        (Recipe::new(Canvas), false),
        (Recipe::new(CanvasCalls), false),
    ] {
        assert_eq!(transport::should_link(recipe.live, true, &template), live);
        let rust = recipe.rust_flags(true, None);
        assert_eq!(rust.contains("exact_app_http"), live);
        assert_eq!(rust.contains("exact_root_settings"), live);
        let flags: Vec<_> = recipe.swift_defines().collect();
        assert_eq!(flags.windows(2).any(|w| w == ["-D", "TRANSPORT"]), live);
    }
    let mut links = String::new();
    swift_hooks::SwiftHooks {
        resident: true,
        ..Default::default()
    }
    .emit(&mut links);
    assert!(links.contains("if argument(\"--host-socket\") != nil { return false }"));
}

#[test]
fn manifest_launch_link_defaults_and_refuses_wrong_values() {
    for (manifest, expected) in [
        (json!({}), true),
        (json!({"apple": {}}), true),
        (json!({"apple": {"launchLink": true}}), true),
        (json!({"apple": {"launchLink": false}}), false),
    ] {
        assert_eq!(launch_link(&manifest).unwrap(), expected);
    }
    for value in [json!(null), json!("false"), json!(0), json!([]), json!({})] {
        let error = launch_link(&json!({"apple": {"launchLink": value}}))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("apple.launchLink must be true or false; use false to opt out"),
            "{error}"
        );
    }
    for value in [json!(null), json!(false), json!("off"), json!([])] {
        assert!(launch_link(&json!({"apple": value}))
            .unwrap_err()
            .to_string()
            .contains("apple must be an object"));
    }
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../app.schema.json")).unwrap();
    assert_eq!(
        schema["properties"]["apple"]["properties"]["launchLink"]["type"],
        "boolean"
    );
    assert_eq!(
        schema["properties"]["apple"]["properties"]["launchLink"]["default"],
        true
    );
}

#[test]
fn wrong_manifest_value_refuses_before_compilation() {
    let directory = root().join(format!("target/launch-link/invalid-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("app.json"), json!({"app": {"id": "org.exact.invalid", "name": "Invalid"}, "apple": {"launchLink": "false"}}).to_string()).unwrap();
    let error = build_app_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "hello",
        &directory.join("missing.contract"),
    )
    .unwrap_err();
    fs::remove_dir_all(directory).unwrap();
    let message = error.to_string();
    assert!(
        message.contains("/apple/launchLink")
            && message.contains("Write a value of type \"boolean\"."),
        "{error}"
    );
}

fn prepare_simulator(source: &Path) -> Failure {
    build_preparing(Options::release(true), source, |_| {
        Err("reached prebuild".into())
    })
    .unwrap_err()
}

fn assert_missing_extension(source: &Path, key: &str, extension: &str) {
    let refusal = prepare_simulator(source);
    assert_eq!(refusal.class(), exact_diag::Class::Finding, "{refusal}");
    let message = refusal.to_string();
    assert!(message.contains(extension), "{message}");
    assert!(
        message.contains(&format!("Remove `{key}` from app.json")),
        "{message}"
    );
    let core = build_app_core_from(Options::release(true), "sample", source).unwrap_err();
    assert_eq!(core.class(), exact_diag::Class::Finding, "{core}");
    assert_eq!(core.to_string(), message);
}

#[test]
fn seeded_widgets_stop_standalone_ios_builds_before_prebuild() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(
        &source,
        r#"component App:
  view:
    text "Ready"

type SummaryProps = { note: string }
component Summary:
  props:
    note: string
  view:
    text note
"#,
    )
    .unwrap();
    let write_widgets = |widgets: serde_json::Value| {
        let app =
            json!({"app": {"id": "org.example.sample", "name": "Sample"}, "widgets": widgets});
        fs::write(dir.path().join("app.json"), app.to_string()).unwrap();
    };
    write_widgets(json!([]));
    assert_eq!(prepare_simulator(&source).to_string(), "reached prebuild");

    let mut widget = json!({
        "kind": "sample", "families": ["systemSmall"], "component": "Summary",
        "props": "SummaryProps", "refresh": "refreshSummary", "preview": {"note": "Sample"}
    });
    write_widgets(json!([widget]));
    assert_missing_extension(&source, "widgets", "WidgetKit extension");

    widget.as_object_mut().unwrap().remove("refresh");
    write_widgets(json!([widget]));
    let invalid = build_app_core_from(Options::release(true), "sample", &source).unwrap_err();
    assert_eq!(invalid.class(), exact_diag::Class::Finding, "{invalid}");
    assert!(
        invalid.to_string().contains("/widgets/0/refresh"),
        "{invalid}"
    );
}

#[test]
fn seeded_ios_share_target_requires_a_routable_text_field() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(
        &source,
        r#"routes nav:
  home "/" Home
  share "/share" Share
component App:
  view:
    main:
      outlet
component Home:
  view:
    text "Ready"
component Share:
  view:
    text searchParam(top(nav), "draft")
"#,
    )
    .unwrap();
    let path = dir.path().join("app.json");
    let mut app =
        json!({"app": {"id": "com.example.sample", "name": "Sample"}, "host": {"ios": {}}});
    fs::write(&path, app.to_string()).unwrap();
    assert_eq!(prepare_simulator(&source).to_string(), "reached prebuild");

    app["share_target"] = json!({
        "action": "/share", "method": "POST", "enctype": "multipart/form-data",
        "params": {"text": "text"}
    });
    fs::write(&path, app.to_string()).unwrap();
    assert_missing_extension(&source, "share_target", "share extension");

    app["share_target"] = json!({"action": "/share", "params": {"text": "draft"}});
    fs::write(&path, app.to_string()).unwrap();
    assert_eq!(prepare_simulator(&source).to_string(), "reached prebuild");
    app["worlds"] = json!({"world": "exact-game-plant-life"});
    fs::write(&path, app.to_string()).unwrap();
    assert_missing_extension(&source, "share_target", "worlds");
    app.as_object_mut().unwrap().remove("worlds");
    for params in [
        json!({"text": "unknown"}),
        json!({"text": "draft", "url": "link"}),
        json!({"title": "draft"}),
    ] {
        app["share_target"]["params"] = params;
        fs::write(&path, app.to_string()).unwrap();
        assert_missing_extension(&source, "share_target", "share extension");
    }

    app["share_target"]
        .as_object_mut()
        .unwrap()
        .remove("params");
    fs::write(path, app.to_string()).unwrap();
    let invalid = build_app_core_from(Options::release(true), "sample", &source).unwrap_err();
    assert_eq!(invalid.class(), exact_diag::Class::Finding, "{invalid}");
    assert!(
        invalid.to_string().contains("/share_target/params"),
        "{invalid}"
    );
}

#[test]
fn unsigned_share_product_separates_app_and_extension_grants() {
    use exact_apple_stamp::{plist::Entitlements, SdkTarget};

    let temp = tempfile::tempdir().unwrap();
    let out = temp.path();
    let bundle = out.join("Sample.app");
    let executable = bundle.join("Sample");
    let extension = "PlugIns/ExactShare.appex";
    fs::create_dir_all(bundle.join(extension)).unwrap();
    for file in [
        &executable,
        &bundle.join("Info.plist"),
        &out.join("link.map"),
    ] {
        fs::write(file, "sample").unwrap();
    }
    let id = "org.example.receiver";
    let mut manifest = contract::Manifest::default();
    manifest.json = json!({"share_target":{"action":"/","params":{"text":"body"}}});
    let mut app = Entitlements::new(&manifest, id, SdkTarget::Device, true, true, true);
    app.enable_push(true);
    app.enable_apple_sign_in();
    app.associated_domains.push("applinks:example.org".into());
    let opts = publication::plist_options(id, "Sample", false, false, vec![], &manifest).unwrap();
    let info = share_target::info(&opts, &app);
    assert_eq!(info["CFBundleIdentifier"], "org.example.receiver.share");
    assert_eq!(info["ExactShareGroup"], "group.org.example.receiver.share");
    assert_eq!(
        info["NSExtension"]["NSExtensionPointIdentifier"],
        "com.apple.share-services"
    );
    let product =
        publication::record_product(out, bundle, executable, id.into(), Some(app.clone())).unwrap();
    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("product.json")).unwrap()).unwrap();
    let signing = &receipt["signing_inputs"];
    let mut expected = Entitlements::new(
        &Default::default(),
        "org.example.receiver.share",
        SdkTarget::Device,
        true,
        false,
        false,
    );
    let plain = expected.clone();
    expected.application_groups = vec!["group.org.example.receiver.share".into()];
    assert_eq!(signing["entitlements"], json!(app));
    assert_eq!(signing["extensions"], json!({extension:expected}));
    let artifacts = publication::outcome(&product).unwrap().artifacts;
    for (file, grants) in [
        ("entitlements.plist", app),
        ("share-entitlements.plist", expected),
    ] {
        assert_eq!(
            fs::read_to_string(out.join(file)).unwrap(),
            grants.plist(false)
        );
        assert!(
            artifacts.iter().any(|a| Path::new(&a.path).ends_with(file)),
            "{file}"
        );
    }
    publication::prepare_bundle(&product.bundle).unwrap();
    assert!(!product.bundle.join(extension).exists());
    assert!(share_target::signing_inputs(out, &plain)
        .unwrap()
        .is_empty());
    assert!(!out.join("share-entitlements.plist").exists());
}

#[test]
fn two_finger_input_requires_a_declared_world_before_prebuild() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    let entry = "component App:\n  view:\n    text \"Ready\"\n";
    fs::write(&source, entry).unwrap();
    let plan = contract::compile(entry).unwrap();
    let mut app = json!({
        "app": {"id": "org.exact.game", "name": "Game"},
        "worlds": {},
        "apple": {"twoFingerWorlds": ["world"]}
    });
    let path = dir.path().join("app.json");
    fs::write(&path, app.to_string()).unwrap();
    let errors = crate::admit_ios_plan(&plan, dir.path(), false).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].key.as_deref(), Some("apple.twoFingerWorlds"));
    let build = prepare_simulator(&source).outcome();
    let [finding] = build.findings.as_slice() else {
        panic!("{:?}", build.findings);
    };
    assert_eq!(finding.id, "check.finding");
    assert_eq!(finding.actual, errors[0].key);
    assert_eq!(finding.range, errors[0].range);
    assert_eq!(finding.message, errors[0].message);
    let range = finding.range.as_ref().unwrap();
    assert_eq!(range.file, "app.json");
    assert_eq!(&app.to_string()[range.start..range.end], r#""world""#);

    app["worlds"]["world"] = json!("exact-game-plant-life");
    fs::write(path, app.to_string()).unwrap();
    crate::admit_ios_plan(&plan, dir.path(), false).unwrap();
    assert_eq!(check_worlds(dir.path(), &app).unwrap().1, ["world"]);
}

#[test]
fn worlds_manifest_plist_and_swift_hooks_add_zero_cost_to_hello() {
    // Missing or empty worlds map succeeds with empty map.
    assert!(worlds(&json!({})).unwrap().is_empty());
    assert!(worlds(&json!({"worlds": {}})).unwrap().is_empty());

    // Valid worlds map parses surface -> crate cleanly.
    let parsed = worlds(&json!({"worlds": {"world": "exact-game-plant-life"}})).unwrap();
    assert_eq!(
        parsed.get("world").map(String::as_str),
        Some("exact-game-plant-life")
    );

    // Invalid worlds declarations refuse with actionable errors.
    for bad in [
        json!({"worlds": []}),
        json!({"worlds": {"world": ""}}),
        json!({"worlds": {"world": 42}}),
        json!({"worlds": {"": "exact-game-plant-life"}}),
    ] {
        assert!(worlds(&bad).is_err(), "expected refusal for {bad}");
    }

    // Schema documents the optional worlds object.
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../app.schema.json")).unwrap();
    assert_eq!(schema["properties"]["worlds"]["type"], "object");

    // Info.plist emits CADisableMinimumFrameDurationOnPhone ONLY when high_refresh is true.
    let hello_plist = plist("org.exact.hello", false, false);
    assert!(!hello_plist.contains("CADisableMinimumFrameDurationOnPhone"));
    let world_plist = plist("org.exact.plant-life", true, false);
    assert!(world_plist.contains("<key>CADisableMinimumFrameDurationOnPhone</key><true/>"));

    // Info.plist registers a unique per-app URL scheme before the fallback `exact3` scheme
    // so external launchers do not route to a different installed exact3 app.
    assert!(hello_plist.contains("<string>exact3-hello</string><string>exact3</string>"));
    assert!(world_plist.contains("<string>exact3-plant-life</string><string>exact3</string>"));
    assert_eq!(
        publication::app_url_scheme("org.exact.skeleton.tier2-text-tier2.release"),
        "exact3-tier2-text-tier2-release"
    );

    // SwiftHooks emits inline nil for hello (zero codegen), SceneCanvas for 2D canvas,
    // and WorldView for world apps.
    let emit = |hooks: swift_hooks::SwiftHooks| {
        let mut out = String::new();
        hooks.emit(&mut out);
        out
    };
    let hello_hooks = emit(swift_hooks::SwiftHooks::default());
    assert!(hello_hooks.contains("func canvasViewType() -> UIView.Type? { nil }"));
    let canvas_hooks = emit(swift_hooks::SwiftHooks {
        canvas: true,
        ..swift_hooks::SwiftHooks::default()
    });
    assert!(canvas_hooks.contains("func canvasViewType() -> UIView.Type? { SceneCanvas.self }"));
    let world_hooks = emit(swift_hooks::SwiftHooks {
        canvas: true,
        worlds: true,
        ..swift_hooks::SwiftHooks::default()
    });
    assert!(world_hooks.contains("func canvasViewType() -> UIView.Type? { WorldView.self }"));

    // LLP 1212.003 D2 / P9: UIApplicationSupportsMultipleScenes flips true ONLY on multi-window plans.
    assert!(hello_plist.contains("<key>UIApplicationSupportsMultipleScenes</key><false/>"));
    let multi_plist = plist("org.exact.notes", false, true);
    assert!(multi_plist.contains("<key>UIApplicationSupportsMultipleScenes</key><true/>"));

    let hello_plan = contract::compile("component App\n  view\n    text \"Hello\"\n").unwrap();
    assert!(!publication::supports_multiple_scenes(&hello_plan));
    let multi_plan = contract::compile(
        "routes nav\n  home \"/\" Home\n    note \"/notes/:id: uint\" Note window=reuse\n  notfound NotFound\ncomponent App\n  view\n    main\n      outlet\ncomponent Home\n  view\n    text \"Home\"\ncomponent Note\n  props\n    id: number\n  view\n    text `${id}`\ncomponent NotFound\n  props\n    url: string\n  view\n    text url\n",
    )
    .unwrap();
    assert!(publication::supports_multiple_scenes(&multi_plan));
    let mut split_hooks = swift_hooks::SwiftHooks::default();
    split_hooks.configure_window_hosts(&multi_plan, true, true, false, false, false);
    let emitted = emit(split_hooks);
    assert!(emitted.contains("exact_session_create_in_app"));
    assert!(emitted.contains("WeakSessionBox"));
    assert!(emitted.contains("exactDropSessionBox"));
    assert!(!hello_hooks.contains("exact_app_create"));
    assert!(!hello_hooks.contains("ensureSplitHost"));
    assert!(!hello_hooks.contains("ensureWindowHost"));
}

#[test]
fn only_a_plan_that_can_request_a_uikit_scene_supports_several() {
    let supports = |routed: bool, main: &str, child: &str| {
        let routes = if routed {
            "routes nav\n  home \"/\"\n    note \"/note\"\n"
        } else {
            ""
        };
        let source = format!(
            "{routes}component App\n  state place = \"_blank\"\n  action open()\n    {}\n  action follow(url: string)\n    place = url\n  view\n    main {main}\n      {child}\n",
            if child.starts_with("button") { "openWindow(\"/note\")" } else { "place = \"\"" },
        );
        let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{source}\n{e:?}"));
        publication::supports_multiple_scenes(&plan)
    };
    for (child, expected) in [
        // The text of a call is not a call.
        (r#"text "openWindow""#, false),
        (r#"button "Open" press=open"#, true),
        (r#"link "Note" href="/note""#, false),
        (r#"link "Note" href="/note" target="""#, false),
        (r#"link "Note" href="/note" target="_self""#, false),
        (r#"link "Note" href="/note" target="_TOP""#, false),
        // UIKit opens a named target in place.
        (r#"link "Note" href="/note" target="editor""#, false),
        (r#"link "Note" href="/note" target="_BLANK""#, true),
        (r#"link "Note" href="/note" window="reuse""#, true),
        (r#"link "Note" href="/note" target=place"#, true),
        (r#"link "Note" href=place target="_blank""#, true),
        // UIKit hands an external link to the system.
        (
            r#"link "Site" href="https://example.org/" target="_blank""#,
            false,
        ),
        (
            r#"link "Site" href="//example.org/" target="_blank""#,
            false,
        ),
    ] {
        assert_eq!(supports(true, "", child), expected, "{child}");
    }
    let blank = r#"link "Note" href="/note" target="_blank""#;
    assert!(!supports(
        true,
        "navigationKey=`${top(nav).id}` navigate=follow",
        blank
    ));
    // An app without routes has no second screen to open.
    assert!(!supports(false, "", blank));
}

#[test]
fn the_navigation_root_handles_links_in_shared_components() {
    for (handler, opens) in [("navigate=follow", false), ("", true)] {
        let source = format!(
            r#"routes nav
  home "/"
  note "/note"
component App
  action follow(url: string)
    nav = push(nav, url)
  view
    main navigationKey=`${{top(nav).id}}` {handler}
      ReadNote()
      ReadNote()
component ReadNote
  view
    link "Read" href="/note" target="_blank"
"#
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(plan.component_uses.len(), 2);
        assert_eq!(publication::supports_multiple_scenes(&plan), opens);
    }
}

fn linked_plist(json: serde_json::Value) -> Result<String> {
    let manifest = contract::Manifest {
        json,
        ..contract::Manifest::default()
    };
    let opts = publication::plist_options(
        "org.exact.hello",
        "Hello",
        false,
        false,
        Vec::new(),
        &manifest,
    )?;
    Ok(exact_apple_stamp::plist::render_info_plist(&opts))
}

#[test]
fn seeded_linked_device_family_controls_ipad_orientations() {
    let render = |family| {
        linked_plist(json!({
            "orientation": "portrait", "host": {"ios": {"deviceFamily": [family]}}
        }))
        .unwrap()
    };
    let phone = render("iphone");
    assert!(phone.contains("<key>UIDeviceFamily</key><array><integer>1</integer></array>"));
    assert!(!phone.contains("UISupportedInterfaceOrientations~ipad"));
    let tablet = render("ipad");
    assert!(tablet.contains("<key>UIDeviceFamily</key><array><integer>2</integer></array>"));
    assert!(tablet.contains("UISupportedInterfaceOrientations~ipad"));
}

#[test]
fn seeded_linked_local_networking_respects_explicit_transport_settings() {
    let render = |ios| linked_plist(json!({"host": {"ios": ios}})).unwrap();
    let usage =
        "<key>NSLocalNetworkUsageDescription</key><string>Sync music &amp; photos.</string>";
    let local =
        "<key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>";
    let plain = render(json!({}));
    assert!(plain.contains(
        "<key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>"
    ));
    assert!(!plain.contains("NSAppTransportSecurity"));
    assert!(!plain.contains("NSLocalNetworkUsageDescription"));
    let implied = render(json!({"localNetworking": "Sync music & photos."}));
    assert!(implied.contains(usage) && implied.contains(local));
    let explicit = render(json!({"appTransportSecurity": {"allowsLocalNetworking": true}}));
    assert!(explicit.contains(local));
    assert!(!explicit.contains("NSLocalNetworkUsageDescription"));
    let disabled = render(json!({
        "localNetworking": "Sync music & photos.",
        "appTransportSecurity": {"allowsLocalNetworking": false}
    }));
    assert!(disabled.contains(usage));
    assert!(!disabled.contains("NSAppTransportSecurity"));
    let overridden = render(json!({
        "localNetworking": "Sync music & photos.",
        "appTransportSecurity": {"allowsArbitraryLoads": true}
    }));
    assert!(overridden.contains(usage));
    assert!(!overridden.contains("NSAllowsLocalNetworking"));
    assert!(overridden.contains("<key>NSAllowsArbitraryLoads</key><true/>"));
}

#[test]
fn seeded_linked_local_networking_refuses_invalid_plist_text() {
    let error = linked_plist(json!({"host": {"ios": {"localNetworking": "Bad\u{1}"}}}))
        .unwrap_err()
        .to_string();
    assert!(error.contains("host.ios.localNetworking") && error.contains("U+0001"));
}

#[test]
fn declared_ios_url_schemes_open_the_app_after_its_own() {
    let render = |json| linked_plist(json).unwrap();
    // An app that declares no scheme of its own keeps exactly the Info.plist it had.
    let plain = plist("org.exact.hello", false, false);
    assert_eq!(render(json!({})), plain);
    // open_url.schemes names other apps' schemes to open, never schemes this app answers.
    // The opener reads them back from LSApplicationQueriesSchemes, as in a stamped host.
    let opens = render(json!({"open_url": {"schemes": ["vscode"]}}));
    let queried = "<key>LSApplicationQueriesSchemes</key><array><string>vscode</string></array>\n";
    assert_eq!(opens.replace(queried, ""), plain);
    assert!(opens.contains(queried), "{opens}");
    let declared = render(json!({"host": {"ios": {"urlSchemes": [
        "pocketlab-exact", "EXACT3", "exact3-hello", "Pocketlab-Exact", "lab.v2"
    ]}}}));
    assert!(
        declared.contains(
            "<key>CFBundleURLSchemes</key><array><string>exact3-hello</string><string>exact3</string><string>pocketlab-exact</string><string>lab.v2</string></array>"
        ),
        "{declared}"
    );
    assert_eq!(declared.matches("CFBundleURLTypes").count(), 1);
}

/// Compare the record with the evaluator's actual match arms or membership index.
pub(super) fn check_expression_record(links: &str, bodies: &[Vec<u8>]) {
    let (source, admits) = links.split_once("fn admits_body").unwrap();
    if let Some(line) = admits.lines().find(|s| s.contains("bodies::contains")) {
        let keys = bodies.iter().map(Vec::as_slice).collect();
        let index = exact_core::vm::bodies::encode(&keys).unwrap();
        let lookup = format!(
            "exact_core::vm::bodies::contains::<{}>(&{:?}, b\"{}\", wire)",
            index.hashed,
            index.directory,
            index.data.escape_ascii()
        );
        assert_eq!(line.trim(), lookup);
        return;
    }
    assert!(admits.contains("linked(wire).is_some()"));
    let indexed = source.contains("static BODIES:");
    let mut arms = source
        .lines()
        .map(str::trim)
        .filter(|line| line.ends_with("&[") && !line.starts_with("static "));
    for key in bodies {
        let arm = if indexed {
            format!("(b\"{}\", &[", key.escape_ascii())
        } else if key.len() > 256 {
            format!("_ if wire == b\"{}\" => Some(&[", key.escape_ascii())
        } else {
            format!("{key:?} => Some(&[")
        };
        assert_eq!(arms.next(), Some(arm.as_str()));
    }
    assert_eq!(arms.next(), None);
}

#[test]
fn expression_record_matches_generated_links() {
    use exact_plan::{builder::PlanBuilder, TypeKind, Value};
    let check = |plan: &exact_plan::Plan| {
        let links = exact_core_link::emit_uikit(plan, false, false, false, false).unwrap();
        let keys = delivery::linked_bodies(plan, false).unwrap();
        check_expression_record(&links, &keys);
        keys.len()
    };
    let text = contract::compile("component App:\n  view:\n    text \"hi\"\n").unwrap();
    assert_eq!(check(&text), 0);
    let mut builder = PlanBuilder::from_plan(text);
    let number = builder.primitive(TypeKind::Number);
    for i in 0..4097 {
        let value = builder.constant(&Value::Number(i as f64));
        builder.derive(&format!("n{i}"), number, value);
    }
    let mut plan = builder.finish().unwrap();
    assert_eq!(check(&plan), 4098);
    plan.derives.truncate(300);
    assert_eq!(check(&plan), 301);
    plan.derives.truncate(2);
    assert_eq!(check(&plan), 3);
}
