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
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(app.join("app.json")).unwrap()).unwrap();
    manifest["host"]["ios"]["infoPlist"] = serde_json::json!({"CFBundleIdentifier":"other"});
    for (modes, keys) in [
        (vec!["audio"], vec!["host.ios.infoPlist"]),
        (
            vec!["audio", "voip"],
            vec!["host.ios.backgroundModes", "host.ios.infoPlist"],
        ),
    ] {
        manifest["host"]["ios"]["backgroundModes"] = serde_json::json!(modes);
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let errors = crate::admit_ios_plan(&plan, app, false).unwrap_err();
        let named: Vec<_> = errors.iter().filter_map(|e| e.key.as_deref()).collect();
        assert_eq!(named, keys, "{errors:?}");
    }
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
    assert_eq!(errors.len(), 2, "{errors:?}");
    for (error, named) in errors.iter().zip(["voip", "audio_session"]) {
        assert_eq!(error.key.as_deref(), Some("host.ios.backgroundModes"));
        assert!(error.message.contains(named), "{error:?}");
    }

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
        ("currentTime=1", true),
        ("preload=\"none\"", true),
        ("play=finish pause=finish ended=finish error=failed", true),
        ("timeupdate=tick durationchange=tick", true),
        ("playing=tick", true),
        ("playing=finish", true),
        ("waiting=finish", true),
        ("ratechange=finish", false),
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
        if props == "ratechange=finish" {
            assert!(!exact_core_plan::native_tables::uses_player_events(&plan));
        }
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
        ] {
            let admission = portable.admit_on(host, &plan, |_, _| {}).unwrap();
            assert_eq!(
                admission.missing.contains_key("node.Audio"),
                host == exact_core_plan::AdmissionHost::Portable || !accepted,
                "{props}: {:?}", admission.missing
            );
        }
    }
    for event in [
        "play=finish",
        "pause=finish",
        "ended=finish",
        "seeked=finish",
        "error=failed",
        "timeupdate=tick",
        "durationchange=tick",
        "ratechange=tick",
        "ratechange=finish",
        "playing=tick",
    ] {
        let plan = contract::compile(&format!(
            "component App\n  state off = false\n  action finish\n    off = true\n  action tick(t: number)\n    off = t > 0\n  action failed(message: string)\n    off = message != \"\"\n  view\n    video \"assets/clip.mp4\" {event}\n"
        ))
        .unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        own.select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap();
        let playback = own.config.playback;
        assert!(
            exact_core_plan::native_tables::uses_player_events(&plan),
            "{event}"
        );
        assert!(playback.video_reports && !playback.audio_reports, "{event}");
        assert_eq!(playback.video_seeked, event == "seeked=finish");
        assert_eq!(playback.video_ticks, event == "timeupdate=tick");
        assert!(!playback.audio_ticks);
        crate::admit_ios_plan(&plan, dir.path(), false).unwrap();
        exact_core_link::admit_ios(&plan, false).unwrap();
    }
    let mixed = contract::compile(
        "component App\n  state off = false\n  action finish\n    off = true\n  view\n    column\n      audio \"assets/song.mp3\" seeked=finish\n      video \"assets/clip.mp4\" pause=finish\n",
    )
    .unwrap();
    let audio = mixed
        .nodes
        .iter()
        .find(|n| exact_core_plan::native_tables::is_audio(&mixed, n))
        .unwrap();
    assert!(!exact_core_plan::native_tables::hears_player(
        &mixed, &audio
    ));
    let playback = crate::admit::playback(&mixed, &serde_json::Value::Null, true).unwrap();
    assert!(playback.video_reports && !playback.video_seeked);
    assert!(crate::admit_ios_plan(&mixed, dir.path(), false).is_err());
    let stray = contract::compile("component App\n  state off = false\n  action finish\n    off = true\n  view\n    column pause=finish\n      video \"assets/clip.mp4\" pause=finish\n").unwrap();
    let refusals = crate::admit_ios_plan(&stray, dir.path(), false).unwrap_err();
    assert_eq!(refusals[0].key.as_deref(), Some("handlers.player-target"));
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
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].message.contains("backgroundModes"));
}

#[test]
fn fast_seek_moves_an_audio_and_a_video() {
    let dir = tempfile::tempdir().unwrap();
    let check = |target: &str, leaves: &str| {
        let plan = contract::compile(&format!(
            r#"component App:
  state playhead = 75
  state other = "song"
  state last = ""
  action tick(t: number):
    playhead = t
  action back:
    last = "clip"
    let next = max(0, playhead - 15)
    fastSeek({target}, (other == "clip" && next > 1) ? next : 0)
    playhead = next
  view:
    column:
      {leaves}
      button "Back 15 seconds" press=back
"#
        ))
        .unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        let build = own.select_app_providers(&plan, &serde_json::Value::Null, true);
        let check = crate::admit_ios_plan(&plan, dir.path(), false);
        assert_eq!(build.is_ok(), check.is_ok(), "{build:?} {check:?}");
        check.map(|_| own.config.playback)
    };
    let song = r#"audio "song.mp3" id="song" timeupdate=tick"#;
    let both = format!("{song}\n      video \"clip.mp4\" id=\"clip\"");
    for (target, leaves) in [("\"song\"", song), ("other", &both), ("\"clip\"", &both)] {
        let playback = check(target, leaves).unwrap();
        assert!(playback.audio_reports && playback.audio_ticks && !playback.video_ticks);
        assert_eq!(playback.video_seek, leaves == both);
    }
    let silent = check("\"song\"", r#"audio "song.mp3" id="song""#).unwrap();
    assert!(silent.audio_reports && !silent.audio_ticks);
    let video = check("\"clip\"", r#"video "clip.mp4" id="clip""#).unwrap();
    assert!(video.video_seek && !video.audio_reports);
    let errors = check("other", "text \"Silent\"").unwrap_err();
    let key = errors[0].key.as_deref();
    assert_eq!(key, Some("command.fastSeek"), "{errors:?}");
}

#[test]
fn a_resident_host_refuses_to_move_or_float_a_video_or_report_its_playback() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.seek","name":"Seek"}}"#,
    )
    .unwrap();
    let source = app.join("app.contract");
    for (command, event, refusal) in [
        ("fastSeek(\"clip\", 3)", "", "to move a video with fastSeek"),
        (
            "paused = true",
            "pause=back",
            "to receive playback events from a video",
        ),
        (
            "paused = true",
            "startTime=2",
            "Remove `startTime` and `endTime` from the video",
        ),
        (
            "exitPictureInPicture()",
            "",
            "to float a video above other apps",
        ),
        ("paused = false", "", ""),
    ] {
        let text = format!("component App\n  state paused = true\n  action back\n    {command}\n  view\n    column\n      video \"assets/clip.mp4\" id=\"clip\" paused=paused {event}\n      button \"Back\" press=back\n");
        fs::write(&source, text).unwrap();
        let (plan, map) = contract::compile_path_mapped(&source).unwrap();
        let result = super::super::resident::admit(&plan, &map, app, app, None, false);
        let error = result.err().map(|error| error.to_string());
        assert_eq!(error.is_some(), !refusal.is_empty(), "{error:?}");
        assert!(error.is_none_or(|e| e.contains(refusal)), "{refusal}");
    }
}

#[test]
fn a_video_floats_with_the_audio_mode_and_only_then_links_its_window() {
    let dir = tempfile::tempdir().unwrap();
    let id = serde_json::json!({"id":"org.exact.film","name":"Film"});
    let plain = serde_json::json!({ "app": id });
    let audio = serde_json::json!({"app":id,"host":{"ios":{"backgroundModes":["audio"]}}});
    let home = "canStartPictureInPictureAutomaticallyFromInline";
    let check = |manifest: &serde_json::Value, command: &str, video: &str| {
        let plan = contract::compile(&format!("component App\n  state off = true\n  action go\n    {command}\n  action entered\n    off = true\n  view\n    column\n      {video}\n      button \"Go\" press=go\n")).unwrap();
        fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
        crate::admit_ios_plan(&plan, dir.path(), false).map_err(|errors| {
            assert_eq!(errors.len(), 1, "{errors:?}");
            format!("{:?}: {}", errors[0].key, errors[0].message)
        })?;
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.select_app_providers(&plan, manifest, true).unwrap();
        let (mut sources, mut plist) = (Vec::new(), Default::default());
        swift_link::select_opt_in_hosts(&plan, dir.path(), false, false, false, &mut sources, &own)
            .unwrap();
        own.apply_plist(&mut plist);
        let picture = own.config.playback.picture;
        let linked = sources
            .iter()
            .any(|s| s.ends_with("video/VideoPicture.swift"));
        let archive = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        let engine = args.iter().any(|a| a.contains("exact_video_picture"));
        assert_eq!([linked, engine], [picture; 2]);
        let automatic = sources
            .iter()
            .any(|s| s.ends_with("video/VideoAutomatic.swift"));
        assert_eq!(automatic, video.contains(home) && picture);
        assert_eq!(!plist.background_modes.is_empty(), picture);
        Ok::<bool, String>(picture)
    };
    let video = r#"video "clip.mp4" id="clip""#;
    let request = r#"requestPictureInPicture("clip")"#;
    let entered = format!("{video} enterpictureinpicture=entered");
    let never = format!("{video} {home}=false");
    assert_eq!(check(&plain, "off = false", &never), Ok(false));
    for (command, leaf) in [
        (request, video),
        ("off = false", &format!("{video} {home}=true")),
        ("off = false", &format!("{video} {home}=off")),
        ("exitPictureInPicture()", video),
        ("off = false", &entered),
    ] {
        assert_eq!(check(&audio, command, leaf), Ok(true), "{command}");
        let refused = check(&plain, command, leaf).unwrap_err();
        assert!(
            refused.contains("host.ios.backgroundModes")
                && refused.contains(r#""backgroundModes": ["audio"]"#),
            "{refused}"
        );
    }
    for (attributes, button) in [
        ("controls=true", true),
        ("controls=true disablepictureinpicture=false", true),
        ("controls=true disablepictureinpicture=off", true),
    ] {
        let leaf = format!("{video} {attributes}");
        assert_eq!(check(&audio, "off = false", &leaf), Ok(button));
        assert_eq!(check(&plain, "off = false", &leaf), Ok(false));
    }
    let silent = format!("{video} controls=true disablepictureinpicture=true");
    assert_eq!(check(&plain, "off = false", &silent), Ok(false));
    assert!(check(&audio, "off = false", &silent).is_err());
    let window = r#"requestPictureInPicture("clip", presentation="window")"#;
    for (command, leaf, repair) in [
        (request, r#"text "Film""#, "the id of a video"),
        (window, video, "Remove the image window options"),
        (
            "off = false",
            r#"image "a.png" enterpictureinpicture=entered"#,
            "handlers.picture-target",
        ),
    ] {
        let refused = check(&audio, command, leaf).unwrap_err();
        assert!(refused.contains(repair), "{refused}");
    }
}

/// An app with one element that reads `playbackLevel` of an id.
fn level_app(app: &std::path::Path, element: &str, id: &str) -> exact_plan::Plan {
    use exact_module_schema::local::media::PACKAGE_ID;
    let entry = app.join("app.contract");
    let source = format!(
        r#"use playbackLevel from "{PACKAGE_ID}"
component App
  state chosen = "note"
  resource level = playbackLevel(id={id}) as shape number
  action other
    chosen = "song"
  view
    column
      {element}
      button `${{level}}` press=other
"#
    );
    fs::write(&entry, source).unwrap();
    let manifest =
        format!(r#"{{"app":{{"id":"org.exact.note","name":"Note"}},"packages":["{PACKAGE_ID}"]}}"#);
    fs::write(app.join("app.json"), manifest).unwrap();
    match contract::compile_path_ported_for_target(&entry, "ios").unwrap() {
        contract::PortCompiled::Ordinary(plan, _) => plan,
        _ => panic!("expected an ordinary app"),
    }
}

#[test]
fn a_level_names_a_sound_of_the_app() {
    let app = tempfile::tempdir().unwrap();
    let audio = r#"audio "assets/song.mp3""#;
    let (note, chosen) = (format!("{audio} id=\"note\""), format!("{audio} id=chosen"));
    for (element, id, heard) in [
        (&*note, r#""note""#, true),
        (&note, "chosen", true),
        (&chosen, r#""note""#, true),
        (&note, r#""song""#, false),
        (audio, r#""note""#, false),
        (audio, "chosen", false),
        (r#"video "assets/clip.mp4" id="note""#, r#""note""#, false),
        (r#"text "Note" id="note""#, r#""note""#, false),
    ] {
        let plan = level_app(app.path(), element, id);
        let refusals = crate::admit_ios_plan(&plan, app.path(), false).err();
        let messages: Vec<_> = refusals.iter().flatten().map(|r| &*r.message).collect();
        let expected = ["playbackLevel needs a sound. Pass the id of an audio."];
        assert_eq!(messages, expected[usize::from(heard)..], "{element} {id}");
    }
    let plan = level_app(app.path(), &note, r#""note""#);
    let refusals = crate::admit_ios_plan(&plan, app.path(), true).unwrap_err();
    assert!(
        refusals
            .iter()
            .any(|r| r.message.contains("playbackLevel from")
                && r.message.contains("requires a standalone UIKit app")),
        "{refusals:?}"
    );
}

#[test]
fn only_audio_products_link_the_audio_row_and_player() {
    let dir = tempfile::tempdir().unwrap();
    let hello = contract::compile_path(&root().join("apps/hello/app.contract")).unwrap();
    let audio =
        contract::compile("component App\n  view\n    audio \"assets/song.mp3\"\n").unwrap();
    let video =
        contract::compile("component App\n  view\n    video \"assets/demo.mp4\"\n").unwrap();
    let best = contract::compile(
        "component App\n  view\n    video \"https://example.com/master.m3u8\" -exact-video-start=\"best\"\n",
    ).unwrap();
    let poster = contract::compile(
        r#"component App
  view
    video "assets/demo.mp4" poster="assets/cover.jpg"
"#,
    )
    .unwrap();
    let heard = contract::compile("component App\n  state off = true\n  action halted\n    off = true\n  view\n    audio \"assets/song.mp3\" pause=halted\n").unwrap();
    let placed =
        contract::compile("component App\n  view\n    audio \"assets/song.mp3\" currentTime=75\n")
            .unwrap();
    let measured = level_app(
        dir.path(),
        "audio \"assets/song.mp3\" id=\"note\"",
        "\"note\"",
    );
    let sought = contract::compile("component App\n  action back\n    fastSeek(\"clip\", 3)\n  view\n    column\n      video \"assets/demo.mp4\" id=\"clip\"\n      button \"Back\" press=back\n").unwrap();
    let timed_audio = contract::compile(
        "component App\n  view\n    audio \"assets/song.mp3\" startTime=12.4 endTime=13.05\n",
    )
    .unwrap();
    let part = contract::compile(
        "component App\n  view\n    video \"assets/demo.mp4\" startTime=2 endTime=3.5\n",
    )
    .unwrap();
    let watched = contract::compile("component App\n  state off = true\n  action halted\n    off = true\n  view\n    video \"assets/demo.mp4\" paused=off pause=halted\n").unwrap();
    let mixed = contract::compile("component App\n  view\n    column\n      audio \"assets/song.mp3\"\n      video \"assets/demo.mp4\" controls=true\n").unwrap();
    let mixed_part = contract::compile("component App\n  view\n    column\n      audio \"assets/song.mp3\"\n      video \"assets/demo.mp4\" endTime=3.5\n").unwrap();
    for (plan, sound, picture, events) in [
        (&hello, false, false, false),
        (&audio, true, false, false),
        (&heard, true, false, true),
        (&placed, true, false, true),
        (&timed_audio, true, false, true),
        (&measured, true, false, false),
        (&video, false, true, false),
        (&best, false, true, false),
        (&poster, false, true, false),
        (&sought, false, true, false),
        (&part, false, true, false),
        (&watched, false, true, false),
        (&mixed, true, true, false),
        (&mixed_part, true, true, false),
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
        let playback = own.config.playback;
        let drives = playback.video_seek || playback.video_reports;
        let unlinked = core_archive_recipe("out", &archive, None).is_err();
        let cut = std::ptr::eq(plan, &part) || std::ptr::eq(plan, &mixed_part);
        let covered = std::ptr::eq(plan, &poster);
        let start = std::ptr::eq(plan, &best);
        assert_eq!(unlinked, sound || drives || cut || covered || start);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert_eq!(args.iter().any(|a| a.contains("'exact_audio'")), sound);
        assert_eq!(
            args.iter().any(|a| a.contains("exact_video_poster")),
            covered
        );
        assert_eq!(args.iter().any(|a| a.contains("exact_video_start")), start);
        let sentence = std::ptr::eq(plan, &timed_audio);
        assert_eq!(
            args.iter().any(|a| a.contains("'exact_video_part'")),
            cut || sentence
        );
        assert_eq!(swift.contains("audioPart = true"), sentence);
        let reports = args.iter().any(|a| a.contains("exact_audio_reports"));
        assert_eq!(reports, events || drives);
        let level = std::ptr::eq(plan, &measured);
        let read = args.iter().any(|a| a.contains("'exact_audio_level'"));
        assert_eq!(read, level);
        assert_eq!(swift.contains("audioLevel = true"), level);
        assert_eq!(swift.contains("audioReports = true"), events);
        assert!(!swift.contains("Ticks = true"));
        assert!(!args.iter().any(|a| a.contains("exact_video_policy")));
        assert_eq!(swift.contains("enum MediaPlayback"), sound || picture);
        for (file, linked) in [
            ("Audio", sound),
            ("AudioReports", events),
            ("AudioLevel", level),
            ("VideoResolution", picture),
            ("VideoStart", start),
            ("VideoSeek", playback.video_seek),
            ("VideoPart", cut),
            ("VideoPoster", covered),
            ("VideoPosterUIKit", covered),
            ("VideoReports", playback.video_reports),
            ("VideoReportsUIKit", playback.video_reports),
        ] {
            let path = format!("video/{file}.swift");
            assert_eq!(sources.iter().any(|s| s.ends_with(&path)), linked, "{path}");
        }
        let hears = events || playback.video_reports;
        assert_eq!(hosts.needs_shown_input(false), hears);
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
    let lesson =
        compile(r#"audio "clip.mp3" currentTime=0 waiting=toggle playing=toggle"#).unwrap();
    for (json, remote) in [(&manifest, true), (&mix, false), (&foreground, false)] {
        let playback = check(&lesson, json, true).config.playback;
        assert!(playback.audio_buffering && playback.audio_reports && !playback.audio_ticks);
        assert_eq!(playback.remote_seek, remote);
    }
    let links = exact_core_link::dynamic(StyleColumn::Web);
    for leaf in [r#"video "clip.mp4""#, "column"] {
        let plan = compile(&format!("{leaf} waiting=toggle")).unwrap();
        assert!(exact_core_link::admit_ios(&plan, false).is_err());
        assert!(!exact_core_plan::native_tables::uses_player_events(&plan));
        for host in [AdmissionHost::AndroidCanvas, AdmissionHost::AppKit] {
            let missing = links.admit_on(host, &plan, |_, _| {}).unwrap().missing;
            assert_eq!(missing.len(), 1, "{leaf}: {missing:?}");
            let key = if host == AdmissionHost::AppKit {
                "handlers.audio-target"
            } else {
                "handlers.event.waiting"
            };
            assert!(missing.contains_key(key));
        }
        let errors = crate::admit_ios_plan(&plan, dir.path(), true).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].key.as_deref(), Some("handlers.audio-target"));
    }
    let check_playback = |selected: &Selected, background: bool, mix: bool| {
        use exact_apple_stamp::plist::{render_info_plist, PlistOptions};
        assert!(!selected.config.playback.remote_seek);
        let swift = selected.config.playback.swift();
        assert!(swift.contains(&format!("background = {background}")));
        assert!(swift.contains(&format!("mix = {mix}")));
        assert_eq!(swift.contains("import MediaPlayer"), background && !mix);
        if background {
            assert!(swift.contains("videoPolicy = true"), "{swift}");
        }
        let mut opts = PlistOptions::minimal("org.exact.clip", "Clip");
        selected.apply_plist(&mut opts);
        let plist = render_info_plist(&opts);
        assert_eq!(plist.contains("<key>UIBackgroundModes</key>"), background);
        assert_eq!(plist.contains("<string>audio</string>"), background);
    };
    let audio = compile(r#"audio "clip.mp3" metadata=MediaMetadata(title="Story", artist="Reader", album="", artwork="")"#).unwrap();
    check_playback(&check(&audio, &manifest, true), true, false);
    check_playback(&check(&audio, &mix, true), true, true);
    let cover = compile(r#"audio "clip.mp3" metadata=MediaMetadata(title="Story", artist="Reader", album="", artwork="assets/a.png")"#).unwrap();
    for (plan, json, loads) in [
        (&audio, &manifest, false),
        (&cover, &manifest, true),
        (&cover, &mix, false),
    ] {
        let swift = check(plan, json, true).config.playback.swift();
        assert_eq!(swift.contains("import ImageIO"), loads);
    }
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
        for host in [AdmissionHost::AppKit, AdmissionHost::Portable] {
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
