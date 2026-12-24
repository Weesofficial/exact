use super::{check_simulator_probe, fs, repo_root};

#[test]
fn foreground_audio_loops_pauses_and_releases_on_retirement() {
    let (view, _) = include_str!("../../../video/Audio.swift")
        .split_once("extension SessionView {")
        .unwrap();
    let files = include_str!("../../../image-pipeline/ExactAppFiles.swift");
    let probe = include_str!("../AudioPlayback.swift");
    let policy = exact_apple_tool::admit::Playback::default().swift();
    check_simulator_probe(
        &format!("{policy}{view}\n{files}\n{probe}"),
        "audio playback passed",
    );
}

#[test]
#[ignore = "links two release products with the iOS Simulator SDK"]
fn foreground_audio_symbols_are_absent_from_hello() {
    use exact_apple_tool::build::{build_app_core_from, Options};
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(
        &source,
        "component App\n  view\n    audio \"app:/assets/quiet.wav\" paused=true\n",
    )
    .unwrap();
    let hello = repo_root().join("apps/hello/app.contract");
    for (app, entry, selected) in [
        ("audio-control", hello, false),
        ("audio-player", source, true),
    ] {
        let options = Options {
            simulator: true,
            development: false,
            reference: false,
        };
        let product = build_app_core_from(options, app, &entry).unwrap();
        let symbols =
            fs::read_to_string(product.bundle.parent().unwrap().join("symbols.txt")).unwrap();
        for token in ["SceneAudioView", "OBJC_CLASS_$_AVPlayer", "ExactAppFiles"] {
            assert_eq!(symbols.contains(token), selected, "{app}: {token}");
        }
        assert!(!symbols.contains("SceneVideoView"));
    }
}

#[test]
fn only_audible_players_continue_and_a_system_pause_survives_foregrounding() {
    let policy = exact_apple_tool::admit::Playback {
        audio: true,
        video_policy: true,
        background: true,
        exclusive: true,
    }
    .swift();
    let files = include_str!("../../../image-pipeline/ExactAppFiles.swift");
    let audio = include_str!("../../../video/Audio.swift")
        .split_once("extension SessionView {")
        .unwrap()
        .0;
    let video = include_str!("../../../video/VideoView.swift")
        .split_once("extension SessionView {")
        .unwrap()
        .0;
    let controls = include_str!("../../../video/PlaybackControls.swift");
    let clip = include_bytes!("../../../../host/macos/tests/mail/clip.mp4");
    let probe =
        include_str!("../BackgroundPlayback.swift").replace("CLIP_BYTES", &format!("{clip:?}"));
    let host = format!("{policy}{files}\n{audio}\n{video}\n{controls}")
        .replace(".setActive(true)", ".recordActivation()");
    check_simulator_probe(&format!("{host}\n{probe}"), "background playback passed");
}
