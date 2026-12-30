use super::{run_checked, tools};
use std::{fs, path::Path};

pub(super) fn check(jdk: &tools::Jdk, full_classes: &Path, stub_classes: &Path) {
    for (classes, selected) in [(full_classes, true), (stub_classes, false)] {
        let host = classes.join("exact/android");
        for class in [
            "BearerHttpKt.class",
            "ExactOperationEntry.class",
            "ExactOperationEntry$Bearer.class",
            "ListMotion.class",
            "MotionProgram.class",
            "ListNative.class",
            "ProgressKt.class",
            "ToggleOwner.class",
            "ToggleHit.class",
            "KeyCanvas.class",
            "KeyFocus.class",
            "KeyHit.class",
            "KeyNative.class",
            "ShortcutOwner.class",
            "SliderOwner.class",
            "SelectionOwner.class",
            "SelectionReports.class",
            "ScrollDrags.class",
            "SwipeRows.class",
            "SnapChanges.class",
            "PinchesKt.class",
            "PointerHold.class",
            "PointerCanvas.class",
            "PointerHit.class",
            "FocusGroups.class",
            "FocusNative.class",
            "FocusPairs.class",
            "EventFactsKt.class",
        ] {
            assert_eq!(host.join(class).exists(), selected, "{class}");
        }
        for class in ["ExactCanvasView.class", "CanvasHitResult.class"] {
            let members = run_checked(
                jdk.command("javap").arg("-p").arg(host.join(class)),
                "javap of the canvas and its hit test",
            );
            for name in [" pointers;", " pointerId;", "getPointerId"] {
                assert!(!members.contains(name), "{name} in {class}");
            }
        }
        let controller = fs::read(host.join("GestureController.class")).unwrap();
        let create = b"gestureCreate";
        assert_eq!(
            controller.windows(create.len()).any(|w| w == create),
            selected
        );
        for name in [
            "ExactFrameHost.class",
            "FrameDocument.class",
            "CaretBinding.class",
            "CaretHint.class",
            "GestureController$StyleSlot.class",
            "FieldSchemeBinding.class",
            "FieldSchemeHost.class",
            "StatusHost.class",
            "StatusProjection.class",
            "ShadowHost.class",
            "BorderHost.class",
            "BorderStroke.class",
            "ImageBlurHost.class",
            "ImageFadeHost.class",
            "StandIn.class",
            "HitSlopHost.class",
            "ElementActionOwner.class",
            "AccessSetNode.class",
            "PullRefreshHost.class",
            "ZoomNode.class",
            "ScrollZoomHost.class",
            "PressHost.class",
            "PressFeedback.class",
            "KeyframesNative.class",
            "HoverHost.class",
            "HoverLayout.class",
            "HoverFeedback.class",
            "ContextNode.class",
            "ContextOwner.class",
            "ContextHold.class",
            "ChildOrder.class",
            "MaterialBackdrop.class",
            "LinkRole.class",
            "LinkRoleKt.class",
            "GrowingEditText.class",
            "AudioActivity.class",
            "HapticActivity.class",
            "HapticNative.class",
            "ScrollCanvas.class",
            "WheelStep.class",
            "OpenUrlNative.class",
            "PageNative.class",
            "FrameCountNative.class",
            "FrameCountActivity.class",
            "FrameCounter.class",
            "PlayerNative.class",
            "SchemeNative.class",
            "MotionNative.class",
            "CornerNative.class",
            "CornerInsets.class",
            "ScreenTurnNative.class",
            "TurnWatch.class",
            "PointersNative.class",
            "PointerWatch.class",
            "TurnInsets.class",
            "MotionActivity.class",
            "WindowScheme.class",
            "ExactDocumentActivity.class",
            "PictureActivity.class",
            "LaunchQueueActivity.class",
            "SharePicturesKt.class",
            "PressOwner.class",
            "CaptureActivity.class",
            "CanvasCaptures.class",
            "PictureInsets.class",
            "LaunchingApplication.class",
        ] {
            assert_eq!(host.join(name).exists(), selected, "{name} in {classes:?}");
        }
        let activity = fs::read(host.join("ExactActivity.class")).unwrap();
        for name in ["Collection.kt", "CollectionStub.kt"] {
            let expected = selected && name == "Collection.kt";
            assert_eq!(
                activity.windows(name.len()).any(|w| w == name.as_bytes()),
                expected,
                "{name}"
            );
        }
        let fields = fs::read(host.join("FieldStyleKt.class")).unwrap();
        let sync = b"syncCaret";
        assert_eq!(fields.windows(sync.len()).any(|w| w == sync), selected);
        let launcher = run_checked(
            jdk.command("javap")
                .args(["-p", "-c"])
                .arg(host.join("ExactWindowLauncherKt.class")),
            "javap ExactWindowLauncherKt",
        );
        let target = if selected {
            "ExactDocumentActivity"
        } else {
            "ExactActivity"
        };
        let (class, _) = launcher
            .lines()
            .zip(launcher.lines().skip(1))
            .find(|(_, call)| call.contains("Method android/content/Intent.\"<init>\""))
            .expect("secondary window Intent constructor");
        assert!(
            class.ends_with(&format!("// class exact/android/{target}")),
            "{class}"
        );
        // Source maps name the inline stub even when no instruction calls it.
        let activity = run_checked(
            jdk.command("javap")
                .args(["-p", "-c"])
                .arg(host.join("ExactActivity.class"))
                .arg(host.join("OwnerRepliesKt.class")),
            "javap ExactActivity",
        );
        assert!(activity.contains("Native.syncAuthFence:(JJ)Z"));
        assert_eq!(activity.contains("BearerHttpKt.dispatchBearer"), selected);
        if selected {
            let calls = run_checked(
                jdk.command("javap")
                    .arg("-p")
                    .arg(host.join("LocalCalls.class")),
                "javap account callback",
            );
            assert!(calls.contains("private final native boolean signedOut(long, long);"));
        }
        let native = if selected {
            "IbexNative.class"
        } else {
            "Native.class"
        };
        let bridge = run_checked(
            jdk.command("javap").arg("-p").arg(host.join(native)),
            "javap standalone launch",
        );
        let standalone = bridge
            .lines()
            .find(|s| s.contains("long createWithKept"))
            .unwrap();
        assert!(standalone.ends_with("TextMeasurer);"), "{standalone}");
        let preferences = if selected { "int" } else { "boolean" };
        assert!(
            standalone.contains(&format!("{preferences}, exact.android.TextMeasurer")),
            "{standalone}"
        );
        assert!(!activity.contains("HapticsStubKt."));
        assert_eq!(activity.contains("OpenUrlKt.drainActions:"), selected);
        assert!(!activity.contains("OpenUrlStubKt."));
        assert_eq!(
            activity.contains("extends exact.android.images.SourcePictureActivity"),
            selected
        );
        assert_eq!(host.join("images/SourcePictures.class").exists(), selected);
        assert_eq!(activity.contains("SourcePictures"), selected);
        assert!(!activity.contains("SourcePicturesStubKt."));
        assert!(!activity.contains("VideoPictureStubKt."));
        assert_eq!(activity.contains("Method bindAudio"), selected);
        assert!(!activity.contains("ExactAudioHostStubKt."));
        assert!(!activity.contains("java.lang.Object audio;"));
        assert_eq!(activity.contains("AppSchemeKt.takeScheme:"), selected);
        assert!(!activity.contains("AppSchemeStubKt."));
        assert!(!activity.contains("PressDetailStubKt."));
        assert!(!activity.contains("ExactExternalLinkStubKt."));
        assert_eq!(activity.contains("Method bindMotion"), selected);
        assert!(!activity.contains("java.lang.Object motion;"));
        if selected {
            let bases = run_checked(
                jdk.command("javap")
                    .args(["-p", "-c"])
                    .arg(host.join("ShortcutActivity.class"))
                    .arg(host.join("AudioActivity.class"))
                    .arg(host.join("HapticActivity.class"))
                    .arg(host.join("MotionActivity.class"))
                    .arg(host.join("OpenUrlKt.class"))
                    .arg(host.join("PlaybackLevelActivity.class"))
                    .arg(host.join("PictureActivity.class"))
                    .arg(host.join("LaunchQueueActivity.class"))
                    .arg(host.join("CaptureActivity.class")),
                "javap action and motion bridges",
            );
            assert!(bases.contains("LaunchQueueActivity extends exact.android.CaptureActivity"));
            assert!(bases.contains("CaptureActivity extends exact.android.PictureActivity"));
            assert!(bases.contains("CanvasCaptures.close:"));
            assert!(bases.contains("PictureActivity extends exact.android.PlaybackLevelActivity"));
            assert!(bases.contains("PlaybackLevelActivity extends exact.android.ShortcutActivity"));
            assert!(bases.contains("ShortcutActivity extends exact.android.AudioActivity"));
            assert!(bases.contains("AudioActivity extends exact.android.HapticActivity"));
            for (callback, on_screen) in [("onStart", "iconst_1"), ("onStop", "iconst_0")] {
                let (_, body) = bases.split_once(&format!(" {callback}();\n")).unwrap();
                let body = body.split("\n\n").next().unwrap();
                assert!(body.contains("ExactAudioHost.setOnScreen:"), "{callback}");
                assert!(body.contains(on_screen), "{callback}");
            }
            assert!(bases.contains("HapticActivity extends exact.android.SoundActivity"));
            assert!(bases.contains("MotionActivity extends exact.android.FrameCountActivity"));
            assert!(bases.contains("HapticNative.take:"));
            assert!(bases.contains("OpenUrlNative.take:"));
        }
        assert_eq!(
            activity.contains("PlayerReportsKt.playerReports:"),
            selected
        );
        assert!(!activity.contains("PlayerReportsStubKt."));
        assert_eq!(activity.contains("ExactAudioHostKt.seekAudio"), selected);
        assert!(!activity.contains("MediaSeekStubKt."));
        assert_eq!(
            activity.contains("CanvasCaptureKt.captureCanvases:"),
            selected
        );
        assert!(!activity.contains("CanvasCaptureStubKt."));
        assert!(!activity.contains("PlaybackLevelStubKt."));
        assert_eq!(activity.contains("Method exchangeOrientation"), selected);
        assert!(!activity.contains("OrientationActivityStubKt."));
        assert_eq!(activity.contains("Method bindPage"), selected);
        assert!(!activity.contains("ExactPageStubKt."));
        assert_eq!(activity.contains("Method countFrames"), selected);
        assert!(!activity.contains("FrameCountsStubKt."));
        assert!(!activity.contains("MotionPreferenceStubKt."));
        assert!(!activity.contains("WindowSchemeStubKt."));
        assert_eq!(activity.contains(".setDark:(JZJ)Z"), selected);
        assert_eq!(activity.contains("Native.setDark:(JZ)Z"), !selected);
        assert!(!activity.contains("java.lang.Object page;"));
        let provider = run_checked(
            jdk.command("javap")
                .args(["-p", "-c"])
                .arg(host.join("CanvasAccessibility.class")),
            "javap CanvasAccessibility",
        );
        assert_eq!(provider.contains("LinkRoleKt.applyLinkRole:"), selected);
        assert!(!provider.contains("LinkRoleStubKt.applyLinkRole:"));
        let scene = run_checked(
            jdk.command("javap")
                .args(["-p", "-c"])
                .arg(host.join("SceneState.class"))
                .arg(host.join("ScenePositionsKt.class"))
                .arg(host.join("GestureController.class")),
            "javap of the classes that skip transitions",
        );
        assert_eq!(
            scene.matches("MotionTransactionKt.readStill:").count(),
            if selected { 2 } else { 0 }
        );
        assert!(!scene.contains("MotionTransactionStubKt."));
        // Both hosts select the stub. No instruction may read or write its field.
        assert!(!activity.contains("Field controls:"));
        let app = fs::read(host.join("ExactApplication.class")).unwrap();
        for name in ["SettingsKt", "createApp", "getSharedPreferences"] {
            let present = app.windows(name.len()).any(|part| part == name.as_bytes());
            assert_eq!(present, selected, "{name} in {classes:?}");
        }
        let app = run_checked(
            jdk.command("javap")
                .args(["-p", "-c"])
                .arg(host.join("ExactApplication.class")),
            "javap ExactApplication",
        );
        let base = if selected {
            "exact.android.LaunchingApplication"
        } else {
            "android.app.Application"
        };
        assert!(app.contains(&format!(" extends {base} ")), "{app}");
        assert_eq!(app.contains("LaunchingApplication"), selected, "{app}");
    }
}

pub(super) fn panel(
    jdk: &tools::Jdk,
    java: &Path,
    stub_kt: &[std::path::PathBuf],
    gestures: &Path,
    android_jar: &Path,
) {
    let (kotlinc, stdlib) = tools::kotlin(jdk);
    let stub_cp = std::env::join_paths([android_jar, &stdlib]).unwrap();
    let panel_classes = gestures.with_file_name("panel-classes");
    let mut panel_kt = stub_kt.to_vec();
    panel_kt.retain(|p| !p.ends_with("LayoutMotionStub.kt") && !p.ends_with("GrowingFieldStub.kt"));
    panel_kt
        .retain(|p| !p.ends_with("RustSourcesStub.kt") && !p.ends_with("ExactPickerHostStub.kt"));
    panel_kt.push(java.join("pickers/ExactPickerHost.kt"));
    panel_kt.retain(|p| !p.ends_with("QueryFoldersStub.kt") && !p.ends_with("KeptSecretsStub.kt"));
    panel_kt.push(java.join("sources/RustSources.kt"));
    panel_kt.push(java.join("sources/QueryFolders.kt"));
    panel_kt.push(java.join("ibex/KeptSecrets.kt"));
    panel_kt.push(java.join("layout/LayoutMotion.kt"));
    panel_kt.push(java.join("fields/GrowingField.kt"));
    run_checked(
        kotlinc()
            .args(["-jvm-target", "17", "-no-stdlib", "-no-reflect", "-cp"])
            .arg(stub_cp)
            .args(&panel_kt)
            .arg("-d")
            .arg(&panel_classes),
        "kotlinc layout motion without gestures",
    );
    let linked = run_checked(
        jdk.command("javap")
            .args(["-p", "-c"])
            .arg(panel_classes.join("exact/android/ExactPickerHostKt.class"))
            .arg(panel_classes.join("exact/android/ExactActivity.class"))
            .arg(panel_classes.join("exact/android/QueryFolders.class"))
            .arg(panel_classes.join("exact/android/RustSources.class"))
            .arg(panel_classes.join("exact/android/OwnerRepliesKt.class"))
            .arg(panel_classes.join("exact/android/ExactIbexBoot.class")),
        "javap of date pickers, linked source launch and wake",
    );
    // Release builds discard the language stub before R8 sees the picker.
    assert!(
        !linked.contains("TextLanguageStubKt"),
        "date picker needs the language stub"
    );
    assert!(linked.contains("java.lang.String folder(int)"));
    assert!(linked.contains("KeptSecretsKt.installKeptSecrets:"));
    assert!(linked.contains("RustSources.wake:(JJ)Z"));
    assert!(linked.contains("RustSources.createStandalone:"));
    run_checked(
        jdk.command("java")
            .arg("-cp")
            .arg(std::env::join_paths([gestures, &panel_classes, android_jar, &stdlib]).unwrap())
            .arg("exact.android.CanvasHandoffTest$PanelField"),
        "java editor in a moving panel without gestures",
    );
}
