use exact_apple_tool::{build, simulator::Simulator, Result};
use std::fs;

#[path = "../navigation_forms/observer.rs"]
mod observer;

#[test]
#[ignore = "presses Home and restores the floating video on an owned iPad simulator"]
fn home_floats_only_a_playing_video_that_opts_in() -> Result<()> {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::create_dir(dir.join("assets")).unwrap();
    fs::write(
        dir.join("assets/clip.mp4"),
        include_bytes!("../../../../host/macos/tests/mail/clip.mp4"),
    )
    .unwrap();
    fs::write(dir.join("app.json"), r#"{"app":{"id":"org.exact.film","name":"Film"},"host":{"ios":{"deviceFamily":["ipad"],"backgroundModes":["audio"]}}}"#).unwrap();
    let source = dir.join("app.contract");
    fs::write(&source, include_str!("home.contract")).unwrap();
    let product = build::build_simulator_app("video-home", &source)?;
    let device = Simulator::pad("video-home")?;
    observer::install(&device.id, &product.bundle)?;
    let out = build::product_directory("ui-tests").join("video-home");
    let log = observer::observe(&device.id, &out, include_str!("Home.swift"), "Test Case")?;
    assert!(log
        .lines()
        .any(|line| line.contains("testHome") && line.contains("passed")));
    Ok(())
}
