use super::*;

#[test]
fn seeded_background_audio_requires_a_linked_app_provider() {
    use exact_apple_stamp::plist::{render_info_plist, PlistOptions};
    use exact_module_schema::local::Release;

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let module = app.join("modules/alarm");
    fs::create_dir_all(module.join("ios")).unwrap();
    fs::write(module.join("ios/Alarm.swift"), "").unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  async ring() -> bool\n",
    )
    .unwrap();
    let source = app.join("app.contract");
    let alarm = r#"use ring from "local/alarm"
component App:
  mutation ringing as shape bool
  action start:
    send ringing = ring()
  view:
    column:
      button "Start" press=start
"#;
    fs::write(&source, alarm).unwrap();
    let write = |modes: &[&str]| {
        let manifest = serde_json::json!({
            "app":{"id":"org.example.alarm","name":"Alarm"},
            "packages":["local/alarm"],
            "host":{"ios":{"backgroundModes":modes}}
        });
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    };
    write(&[]);
    let plan = contract::compile_path(&source).unwrap();
    let build = || {
        crate::admit_ios_plan(&plan, app, false).unwrap();
        let packages = native_views::local::ios(&plan, app).unwrap();
        let mut opts = PlistOptions::minimal("org.example.alarm", "Alarm");
        packages.apply_plist(&mut opts);
        let record: Release = serde_json::from_slice(packages.receipt.as_ref().unwrap()).unwrap();
        (render_info_plist(&opts), record)
    };
    let (plain, foreground) = build();
    assert!(!plain.contains("UIBackgroundModes"));
    write(&["audio", "audio"]);
    let (xml, background) = build();
    assert!(xml.contains("<key>UIBackgroundModes</key><array><string>audio</string></array>"));
    assert!(!xml.contains("BGTaskSchedulerPermittedIdentifiers"));
    assert!(foreground.check(&background).is_err());
    assert!(!background
        .delivery_capabilities()
        .is_subset(&foreground.delivery_capabilities()));
    background.check(&foreground).unwrap();
    write(&["location", "audio"]);
    let errors = crate::admit_ios_plan(&plan, app, false).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.contains("geolocation.background-updates"));
    write(&["audio", "voip"]);
    let error = native_views::local::ios(&plan, app).err().unwrap();
    assert!(error.contains("voip") && error.contains("host.ios.backgroundModes"));
    let errors = crate::admit_ios_plan(&plan, app, false).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].key.as_deref(), Some("host.ios.backgroundModes"));
    assert_eq!(errors[0].message, error);
    fs::write(&source, format!("{alarm}      audio \"assets/song.mp3\"\n")).unwrap();
    let mixed = contract::compile_path(&source).unwrap();
    let errors = crate::admit_ios_plan(&mixed, app, false).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].key.as_deref(), Some("host.ios.backgroundModes"));

    write(&["audio"]);
    fs::write(&source, "component App:\n  view:\n    text \"Silent\"\n").unwrap();
    let unused = contract::compile_path(&source).unwrap();
    let errors = crate::admit_ios_plan(&unused, app, false).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].key.as_deref(), Some("host.ios.backgroundModes"));
    assert!(errors[0].message.contains("local/"));
    assert!(native_views::local::ios(&unused, app)
        .err()
        .unwrap()
        .contains("host.ios.backgroundModes"));
}

#[test]
fn resident_and_collection_hosts_refuse_background_audio_without_a_player_node() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let manifest = serde_json::json!({
        "app":{"id":"org.example.alarm","name":"Alarm"},
        "host":{"ios":{"backgroundModes":["audio"]}}
    });
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let source = app.join("app.contract");
    fs::write(&source, "component App:\n  view:\n    text \"Alarm\"\n").unwrap();
    let resident = resident::Resident::check("alarm", app)
        .unwrap_err()
        .to_string();
    assert!(resident.contains("host.ios.backgroundModes") && resident.contains("standalone"));

    let plan = contract::compile_path(&source).unwrap();
    let mut own = Selected::of(&BuildAction::Link);
    let message = own
        .select_app_providers(&plan, &manifest, false)
        .unwrap_err();
    assert!(message.contains("standalone") && message.contains("host.ios.backgroundModes"));
    let errors = crate::admit_ios_plan(&plan, app, true).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].key.as_deref(), Some("host.ios.backgroundModes"));
    assert_eq!(errors[0].message, message);
}

#[test]
fn foreground_audio_agrees_at_check_and_build() {
    let dir = tempfile::tempdir().unwrap();
    for (props, accepted) in [
        ("", true),
        (
            "controls=false paused=off autoplay=true muted=true loop=true volume=0.5 playbackRate=1.5",
            true,
        ),
        ("controls=true", false),
        ("controls=off", false),
        ("currentTime=1", false),
        ("preload=\"auto\"", false),
        ("ended=finish", false),
        ("play=finish", false),
        ("playing=finish", false),
        ("pause=finish", false),
        ("timeupdate=tick", false),
        ("error=failed", false),
    ] {
        let plan = contract::compile(&format!(
            r#"component App
  state off = false
  action finish
    off = true
  action tick(t: number)
    off = t > 0
  action failed(message: string)
    off = message != ""
  view
    audio "assets/song.mp3" {props}
"#
        ))
        .unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        let build = own.select_app_providers(&plan, &serde_json::Value::Null, true);
        let check = crate::admit_ios_plan(&plan, dir.path(), false);
        assert_eq!(build.is_ok(), accepted, "{props}: {build:?}");
        assert_eq!(check.is_ok(), accepted, "{props}: {check:?}");
        let links = exact_core_link::admit_ios(&plan, false);
        assert_eq!(links.is_ok(), accepted, "{props}: {links:?}");
        let portable = exact_core_link::dynamic(exact_core_plan::StyleColumn::Web);
        for host in [
            exact_core_plan::AdmissionHost::Portable,
            exact_core_plan::AdmissionHost::AppKit,
            exact_core_plan::AdmissionHost::AndroidCanvas,
        ] {
            let admission = portable.admit_on(host, &plan, |_, _| {}).unwrap();
            assert!(admission.missing.contains_key("node.Audio"));
        }
    }
    let plan =
        contract::compile("component App\n  view\n    audio \"app:/assets/song.mp3\"\n").unwrap();
    let mut own = Selected::of(&BuildAction::Link);
    assert!(own
        .select_app_providers(&plan, &serde_json::Value::Null, false)
        .is_err());
    assert!(crate::admit_ios_plan(&plan, dir.path(), true).is_err());
    for mode in [Own::Seed, Own::DynamicCore] {
        let mut shared = Selected::of(&BuildAction::LinkOwn(mode));
        assert!(shared
            .select_app_providers(&plan, &serde_json::Value::Null, true)
            .is_err());
    }
    let background = serde_json::json!({"app":{"id":"org.exact.audio","name":"Audio"},"host":{"ios":{"backgroundModes":["audio"]}}});
    std::fs::write(dir.path().join("app.json"), background.to_string()).unwrap();
    assert!(own.select_app_providers(&plan, &background, true).is_err());
    let errors = crate::admit_ios_plan(&plan, dir.path(), false).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].message.contains("backgroundModes"));
}

#[test]
fn only_audio_products_link_the_audio_row_and_player() {
    let dir = tempfile::tempdir().unwrap();
    let hello = contract::compile_path(&root().join("apps/hello/app.contract")).unwrap();
    let audio =
        contract::compile("component App\n  view\n    audio \"assets/song.mp3\"\n").unwrap();
    let video =
        contract::compile("component App\n  view\n    video \"assets/demo.mp4\"\n").unwrap();
    let mixed = contract::compile("component App\n  view\n    column\n      audio \"assets/song.mp3\"\n      video \"assets/demo.mp4\" controls=true\n").unwrap();
    for (plan, sound, picture) in [
        (&hello, false, false),
        (&audio, true, false),
        (&video, false, true),
        (&mixed, true, true),
    ] {
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.select_app_providers(plan, &serde_json::Value::Null, true)
            .unwrap();
        let mut sources = Vec::new();
        let hosts = swift_link::select_opt_in_hosts(
            plan,
            dir.path(),
            false,
            false,
            false,
            &mut sources,
            &own,
        )
        .unwrap();
        let mut swift = String::new();
        swift_hooks::SwiftHooks {
            playback: own.config.playback,
            video: hosts.video,
            ..Default::default()
        }
        .emit(&mut swift);
        let archive = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
        assert_eq!(core_archive_recipe("out", &archive, None).is_err(), sound);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert_eq!(args.iter().any(|a| a.contains("exact_audio")), sound);
        assert!(!args.iter().any(|a| a.contains("exact_video_policy")));
        assert_eq!(swift.contains("enum MediaPlayback"), sound || picture);
        assert_eq!(
            sources.iter().any(|s| s.ends_with("video/Audio.swift")),
            sound
        );
        assert_eq!(swift.contains("SceneAudioView"), sound);
        assert_eq!(swift.contains("SceneVideoView"), picture);
        let (header, _) = own.scene_headers(false, false, true, true, false);
        assert_eq!(header.contains("ExactSceneAudioPlayback"), sound);
    }
}

#[test]
fn background_playback_requires_a_standalone_player_and_a_playback_session() {
    use exact_core_plan::{AdmissionHost, StyleColumn};
    let dir = tempfile::tempdir().unwrap();
    let manifest = serde_json::json!({
        "app":{"id":"org.exact.clip","name":"Clip"}, "audio_session":"playback",
        "host":{"ios":{"backgroundModes":["audio"]}}
    });
    let policy = "audiovisualBackgroundPlaybackPolicy";
    let compile = |leaf: &str| {
        contract::compile(&format!(
            r#"component App:
  state on = false
  action toggle:
    on = !on
  view:
    column:
      {leaf}
      button "Toggle" press=toggle
"#
        ))
    };
    let video = |value| compile(&format!("video \"clip.mp4\" {policy}={value}"));
    for invalid in [
        video("\"always\""),
        video(r#"(on ? "always" : "pauses")"#),
        compile(&format!("audio \"clip.mp3\" {policy}=\"pauses\"")),
    ] {
        assert!(invalid.is_err());
    }
    let check = |plan: &exact_plan::Plan, json: &serde_json::Value, pass: bool| {
        std::fs::write(dir.path().join("app.json"), json.to_string()).unwrap();
        let mut selected = Selected::of(&BuildAction::LinkOwn(Own::Core));
        let build = selected.select_app_providers(plan, json, true);
        let admission = crate::admit_ios_plan(plan, dir.path(), false);
        assert_eq!(build.is_ok(), pass, "{build:?}");
        assert_eq!(admission.is_ok(), pass, "{admission:?}");
        if !pass {
            let message = build.unwrap_err();
            assert!(message.contains("audio_session") && message.contains("backgroundModes"));
        } else {
            // An element needs no module for the mode.
            native_views::local::ios(plan, dir.path()).unwrap();
        }
        selected
    };
    let mut ambient = manifest.clone();
    ambient["audio_session"] = "ambient".into();
    let mut foreground = manifest.clone();
    foreground["host"] = serde_json::json!({});
    let mut mix = manifest.clone();
    mix["audio_session"] = "playback-mix".into();
    let check_playback = |selected: &Selected, background: bool, mix: bool| {
        use exact_apple_stamp::plist::{render_info_plist, PlistOptions};
        let swift = selected.config.playback.swift();
        assert!(swift.contains(&format!("background = {background}")));
        assert!(swift.contains(&format!("mix = {mix}")));
        if background {
            assert!(swift.contains("videoPolicy = true"), "{swift}");
        }
        let mut opts = PlistOptions::minimal("org.exact.clip", "Clip");
        selected.apply_plist(&mut opts);
        let plist = render_info_plist(&opts);
        assert_eq!(plist.contains("<key>UIBackgroundModes</key>"), background);
        assert_eq!(plist.contains("<string>audio</string>"), background);
    };
    let audio = compile("audio \"clip.mp3\"").unwrap();
    check_playback(&check(&audio, &manifest, true), true, false);
    check_playback(&check(&audio, &mix, true), true, true);
    let both = compile(&format!(
        "audio \"clip.mp3\"\n      video \"clip.mp4\" {policy}=\"pauses\""
    ))
    .unwrap();
    check_playback(&check(&both, &manifest, true), true, false);
    check(&audio, &ambient, false);
    check(&audio, &foreground, true);
    for value in [
        "\"continuesIfPossible\"",
        "(on ? \"continuesIfPossible\" : \"pauses\")",
        "\"pauses\"",
        "\"automatic\"",
    ] {
        let plan = video(value).unwrap();
        let continues = value.contains("continuesIfPossible");
        check(&plan, &foreground, !continues);
        check(&plan, &ambient, !continues);
        check_playback(&check(&plan, &mix, true), continues, true);
        let selected = check(&plan, &manifest, true);
        check_playback(&selected, continues, false);
        let archive =
            selected.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert!(args.iter().any(|a| a.contains("exact_video_policy")));
        assert!(crate::admit_ios_plan(&plan, dir.path(), true).is_err());
        exact_core_link::admit_ios(&plan, false).unwrap();
        let links = exact_core_link::dynamic(StyleColumn::Web);
        for host in [
            AdmissionHost::AndroidCanvas,
            AdmissionHost::AppKit,
            AdmissionHost::Portable,
        ] {
            let result = links.admit_on(host, &plan, |_, _| {}).unwrap();
            assert!(
                result.missing.contains_key(&format!("prop.{policy}")),
                "{:?}",
                result.missing
            );
        }
    }
}

#[test]
fn foreground_video_keeps_mixing_with_other_apps() {
    let foreground = serde_json::json!({"audio_session":"playback"});
    for leaf in [
        "video \"clip.mp4\"",
        "audio \"song.mp3\"\n      video \"clip.mp4\"",
        r#"video "clip.mp4" audiovisualBackgroundPlaybackPolicy="pauses""#,
        r#"video "clip.mp4" audiovisualBackgroundPlaybackPolicy="automatic""#,
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    column:\n      {leaf}\n"
        ))
        .unwrap();
        let playback = crate::admit::playback(&plan, &foreground, true).unwrap();
        assert!(
            !playback.background && !playback.exclusive,
            "{leaf}: {playback:?}"
        );
    }
}

#[test]
fn only_a_fixed_unselected_arm_can_omit_the_background_mode() {
    let plan = contract::compile(
        r#"component App:
  state shown = false
  action toggle:
    shown = !shown
  view:
    column:
      if shown:
        video "clip.mp4" audiovisualBackgroundPlaybackPolicy="continuesIfPossible"
      button "Show" press=toggle
"#,
    )
    .unwrap();
    let check =
        |plan: &exact_plan::Plan| crate::admit::playback(plan, &serde_json::Value::Null, true);
    assert!(check(&plan).is_err());
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(plan);
    let ty = builder.primitive(exact_plan::TypeKind::Bool);
    let body = builder.constant(&exact_plan::Value::Bool(false));
    let guard = builder.derive("#app-data-guard-false", ty, body);
    let mut asm = exact_plan::asm::Asm::new();
    asm.load_derive(guard);
    let code = builder.code(asm);
    let mut fixed = builder.finish().unwrap();
    fixed.regions[0].subject = code;
    fixed.validate().unwrap();
    assert!(fixed
        .nodes
        .iter()
        .enumerate()
        .any(|(i, _)| crate::admit::inactive_site(&fixed, exact_plan::NodesId(i as u32))));
    assert!(!check(&fixed).unwrap().background);
}
