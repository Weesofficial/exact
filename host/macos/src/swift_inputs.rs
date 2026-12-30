use super::{root, strings, Path, PathBuf, SelectedPlan, HOST_SOURCES};

pub(super) fn swift_imports(work: &Path) -> Vec<String> {
    strings(&[
        "-parse-as-library",
        "-swift-version",
        "5",
        "-import-objc-header",
        work.join("Bridge.h").to_str().unwrap(),
        "-I",
        work.to_str().unwrap(),
        "-I",
        root().join("apple/include").to_str().unwrap(),
        "-I",
        root().join("uniform/apple/include").to_str().unwrap(),
    ])
}

pub(super) fn frameworks(s: &SelectedPlan) -> Vec<String> {
    let mut names = vec!["AppKit", "CoreText", "QuartzCore", "Security"];
    names.extend((s.archive_plan.images || s.archive_plan.canvas_capture).then_some("ImageIO"));
    names.extend(s.webview.then_some("WebKit"));
    names.extend((s.audio || s.video || s.worlds).then_some("AVFoundation"));
    names.extend(s.archive_plan.sounds.then_some("AVFAudio"));
    names.extend(s.video_controls.then_some("AVKit"));
    if s.worlds || s.uniform {
        names.extend(["Metal", "MetalPerformanceShaders"]);
    }
    names.extend(s.worlds.then_some("GameController"));
    names.extend(s.uniform.then_some("Accelerate"));
    names
        .into_iter()
        .flat_map(|name| strings(&["-framework", name]))
        .collect()
}

pub(super) fn host_sources(s: &SelectedPlan, work: &Path, calls: bool) -> Vec<PathBuf> {
    let ws = root();
    let dir = ws.join("host/macos/swift");
    let mut sources: Vec<_> = HOST_SOURCES.iter().map(|f| dir.join(f)).collect();
    // Swift can ignore the AppKit version in DragLinks and TabStrip after an unversioned
    // canImport(AppKit) in Scene.swift or a package.
    sources.extend([work.join("Links.swift"), work.join("Scene.swift")]);
    sources.extend(calls.then(|| ws.join("apple/native-views/AppWorker.swift")));
    let chrome = s.has_window_registry();
    let shadow = s.box_shadow && s.native_hints;
    let menus = s.has_menu_host();
    let rules = chrome || menus || s.field || s.field_keys;
    sources.extend(rules.then(|| dir.join("WorkspaceRules.swift")));
    sources.extend(s.workspace.then(|| work.join("Workspace.swift")));
    for (enabled, name) in [
        (s.workspace, "Documents"),
        (s.document, "PackageDocument"),
        (calls, "Calls"),
        (s.scroll, "Scroll"),
        (s.scroll, "ScrollReports"),
        (s.scroll, "ListPlacement"),
        (s.scroll, "ListReader"),
        (s.scroll, "RowRecycle"),
        (s.router, "Router"),
        (s.dialogs, "Dialogs"),
        (menus, "Menus"),
        (menus && !s.menu_shortcuts, "NoMenuShortcuts"),
        (s.form_controls && s.native_hints, "FormControls"),
        (shadow, "BoxShadow"),
        (chrome, "Chrome"),
        (s.toolbar_menus(), "ToolbarMenu"),
        (s.field, "DragDrop"),
        (s.origin && s.account.is_none(), "OriginStartup"),
        (s.video, "VideoView"),
        (s.video_controls, "VideoControls"),
        (s.video_picture, "MacVideoPicture"),
        (s.video_reports, "MacVideoReports"),
        (s.worlds, "WorldView"),
        (s.field, "Field"),
        (s.field && s.recipient_fields, "Recipients"),
        (
            s.field && s.recipient_fields && s.archive_plan.field_length,
            "RecipientLength",
        ),
        (s.tier2, "GlyphText"),
        (s.uniform, "Uniform"),
        (s.uniform, "DrawnTexts"),
        (s.character_ranges, "CharacterRange"),
        (s.definitions, "Definitions"),
        (s.definitions && s.tier2, "GlyphDefinitions"),
        (s.archive_plan.images, "Images"),
        (s.vectors, "Vectors"),
        (s.transport, "TransportHost"),
        (s.clock, "Wake"),
        (s.custom_fonts, "Fonts"),
        (s.archive_plan.development, "ControlServer"),
        (s.archive_plan.development, "ControlTrace"),
    ] {
        if enabled {
            sources.push(dir.join(format!("{name}.swift")));
        }
    }
    if let Some(account) = &s.account {
        account.appkit_sources(&mut sources);
    }
    let live = |selected: bool| s.live_reads && selected;
    for (enabled, path) in [
        (
            s.form_controls && s.native_hints,
            "apple/controls/SwitchWidth.swift",
        ),
        (s.native_views, "apple/native-views/NativeViewHost.swift"),
        (s.worker_engine, "apple/worker/CoreTextMeasure.swift"),
        (s.tier2, "apple/selection/GlyphLayout.swift"),
        (s.uniform, "apple/uniform/Pages.swift"),
        (s.tier2, "apple/selection/GlyphInks.swift"),
        (
            s.tier2 && s.character_ranges,
            "apple/selection/GlyphCharacter.swift",
        ),
        (
            s.webview,
            "modules/packages/webview/swift/ExactWebView.swift",
        ),
        (
            s.archive_plan.images
                || s.archive_plan.canvas_capture
                || s.video
                || s.audio
                || s.drag_files
                || s.archive_plan.mac_show_file
                || s.archive_plan.share_files
                || s.archive_plan.app_upload
                || s.archive_plan.app_download,
            "apple/image-pipeline/ExactAppFiles.swift",
        ),
        (
            s.archive_plan.canvas_capture,
            "apple/surface/swift/CanvasCapture.swift",
        ),
        (s.audio, "apple/video/AudioPlayer.swift"),
        (
            s.archive_plan.playback.audio_level,
            "apple/video/AudioLevel.swift",
        ),
        (s.video, "apple/video/VideoResolution.swift"),
        (s.video_start, "apple/video/VideoStart.swift"),
        (s.video_poster, "apple/video/VideoPoster.swift"),
        (
            s.video_poster && s.video_controls,
            "apple/video/VideoPosterControls.swift",
        ),
        (s.video_part, "apple/video/VideoPart.swift"),
        (s.video_picture, "apple/video/VideoPicture.swift"),
        (s.video_reports, "apple/video/VideoReports.swift"),
        (s.worlds, "apple/world/swift/WorldAudio.swift"),
        (s.worlds, "apple/world/swift/WorldGamepads.swift"),
        (s.surfaces, "apple/surface/swift/SurfaceView.swift"),
        (
            s.surfaces && s.surface_editor,
            "apple/surface/swift/SurfaceDraft.swift",
        ),
        (
            s.surfaces && s.surface_editor,
            "apple/surface/swift/MouseEditor.swift",
        ),
        (s.surfaces, "apple/surface/swift/MouseInput.swift"),
        (s.surfaces, "apple/surface/swift/MouseReader.swift"),
        (
            s.vectors || s.template_icons,
            "apple/vectors/swift/VectorRecord.swift",
        ),
        (s.vector_dashes, "apple/vectors/swift/VectorDashes.swift"),
        (s.vector_loops, "apple/vectors/swift/VectorLoops.swift"),
        (s.transport, "apple/transport/Carrier.swift"),
        (s.live_reads, "apple/transport/ReplyProtocol.swift"),
        (live(s.transport), "apple/transport/CarrierProtocol.swift"),
        (
            live(s.account.is_some()),
            "apple/account-origin/swift/AccountOriginProtocol.swift",
        ),
        (
            !s.archive_plan.event_streams.is_empty(),
            exact_apple_tool::build::streams::SOURCE,
        ),
        (
            exact_apple_tool::build::streams::sockets(&s.archive_plan.event_streams),
            exact_apple_tool::build::streams::SOCKET_SOURCE,
        ),
        (s.archive_plan.app_socket, "apple/streams/ActorSocket.swift"),
    ] {
        if enabled {
            sources.push(ws.join(path));
        }
    }
    let ibex_http =
        s.archive_plan.app_http && (s.archive_plan.ibex_carrier || !s.archive_plan.app_code);
    let library_http = s.archive_plan.app_http && s.archive_plan.app_code;
    for (enabled, name) in [
        (ibex_http, "HttpSender"),
        (library_http, "LibraryHttp"),
        (s.archive_plan.app_upload, "HttpUpload"),
        (s.archive_plan.app_download, "HttpDownload"),
    ] {
        sources.extend(enabled.then(|| ws.join(format!("apple/native-views/{name}.swift"))));
    }
    if s.archive_plan.sounds {
        sources.extend(exact_apple_tool::build::sounds::SOURCES.map(|file| ws.join(file)));
    }
    sources.extend(shadow.then(|| work.join("ShadowWire.swift")));
    sources.extend(s.tier2.then(|| work.join("ExglWire.swift")));
    sources
}

#[test]
fn only_a_named_sound_can_supply_playback_levels() {
    use crate::{admit_plan, select::select_for_plan, MacosAppConfig};
    use exact_module_schema::local::media::PACKAGE_ID;
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        serde_json::json!({"app":{"id":"org.exact.note","name":"Note"},"packages":[PACKAGE_ID]})
            .to_string(),
    )
    .unwrap();
    let entry = app.join("app.contract");
    let check = |plan: &exact_plan::Plan, reads: bool| {
        let selected = select_for_plan(plan, &MacosAppConfig::defaults_for("Note"), true);
        let sources = host_sources(&selected, app, false);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("AudioLevel.swift")),
            reads
        );
        assert_eq!(
            selected
                .archive_plan
                .product_rustflags()
                .contains(&"exact_audio_level"),
            reads
        );
    };
    check(
        &contract::compile("component App:\n  view:\n    audio \"assets/note.wav\" id=\"note\"\n")
            .unwrap(),
        false,
    );
    for id in ["note", "missing"] {
        fs::write(
            &entry,
            format!(
                r#"use playbackLevel from "{PACKAGE_ID}"
component App:
  resource peak = playbackLevel(id="{id}") as shape number
  view:
    column:
      audio "assets/note.wav" id="note"
      text `${{peak}}`
"#
            ),
        )
        .unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&entry, "macos").unwrap()
        else {
            panic!("expected a standalone app")
        };
        let admission = admit_plan(&plan, app, false);
        if id == "missing" {
            assert!(admission
                .unwrap_err()
                .iter()
                .any(|r| r.message.contains("playbackLevel needs a sound")));
            continue;
        }
        admission.unwrap();
        check(&plan, true);
        let refusals = admit_plan(&plan, app, true).unwrap_err();
        assert!(
            refusals.iter().any(|r| r
                .message
                .contains("Build a standalone Mac app to read playbackLevel.")),
            "{refusals:?}"
        );
        let config = MacosAppConfig::defaults_for("Note");
        let shared = super::select::dynamic_dev_selection(&config.minimum_os);
        assert!(!host_sources(&shared, app, false)
            .iter()
            .any(|p| p.ends_with("AudioLevel.swift")));
        #[cfg(target_os = "macos")]
        super::tests::typecheck_sources(
            &config,
            select_for_plan(&plan, &config, true),
            Some(super::local::macos(&plan, app).unwrap()),
        );
    }
}

#[test]
fn only_a_poster_links_the_video_image_and_its_overlay() {
    use crate::{build::emit_links, select::select_for_plan, MacosAppConfig};

    let config = MacosAppConfig::defaults_for("Film");
    for (props, poster, overlay) in [
        ("controls=true", false, false),
        ("poster=\"assets/cover.png\"", true, false),
        ("poster=\"assets/cover.png\" controls=true", true, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    video src=\"assets/clip.mp4\" {props} width=160 height=90\n"
        )).unwrap();
        for release in [false, true] {
            let selected = select_for_plan(&plan, &config, release);
            let sources = host_sources(&selected, Path::new("."), false);
            let has = |file: &str| sources.iter().any(|p| p.ends_with(file));
            assert_eq!(has("VideoPoster.swift"), poster);
            assert_eq!(has("VideoPosterControls.swift"), overlay);
            assert_eq!(emit_links(&selected).1.contains("vid.showPoster("), poster);
        }
    }
}
