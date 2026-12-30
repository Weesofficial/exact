//! Which videos a GTK window plays, and what an app hears about the others (LLP 1042).
use exact_linux_api::{describe, videos};

const HEAD: &str = "component App:
  state from = 0
  state to = 2.5
  state again = true
  state second = 0
  action next:
    from = 2.5
    to = 8.1
    again = false
  action skip:
    fastSeek(\"clip\", 3)
  action failed(why: string):
    again = why == \"\"
  action tick(t: number):
    second = t
  view:
    column:
";

fn check(view: &str) -> Result<Vec<String>, String> {
    let root = tempfile::tempdir().unwrap();
    let assets = root.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    for file in ["character.mp4", "a.mp4", "a.webm", "b.mov", "C.MP4"] {
        std::fs::write(assets.join(file), "clip").unwrap();
    }
    let plan = contract::compile(&format!("{HEAD}      {view}\n")).unwrap();
    describe(root.path(), &plan, false)?;
    Ok(videos::files(&plan).into_iter().collect())
}

#[test]
fn seeded_a_window_plays_parts_of_its_own_files() {
    let parts = r#"video "assets/character.mp4" id="clip" testId="clip" muted=true autoplay=true startTime=from endTime=to loop=again ended=next play=skip playing=tick pause=skip error=failed timeupdate=tick durationchange=tick controls=false volume=0.5 currentTime=1 aria-label="Wave" width=240 height=320 object-fit="cover" border-radius=12"#;
    assert_eq!(check(parts).unwrap(), ["assets/character.mp4"]);
    let two = r#"video (again ? "assets/a.webm" : "assets/b.mov") paused=true width=20 height=20"#;
    assert_eq!(check(two).unwrap(), ["assets/a.webm", "assets/b.mov"]);
    let camera = r#"video "assets/C.MP4" width=20 height=20"#;
    assert_eq!(check(camera).unwrap(), ["assets/C.MP4"]);
}

#[test]
fn seeded_a_window_plays_a_stream_and_starts_it_sharp() {
    for view in [
        r#"video "https://example.com/a.mp4" width=20 height=20"#,
        r#"video "https://example.com/clip/master.m3u8" -exact-video-start="best" width=20 height=20"#,
        r#"video "http://127.0.0.1:8080/master.m3u8" -exact-video-start="best" width=20 height=20"#,
        r#"video "http://[::1]:8080/master.m3u8" -exact-video-start="best" width=20 height=20"#,
        r#"video "https://example.com/clip/Master.M3U8?key=1" -exact-video-start="best" startTime=from endTime=to loop=again width=20 height=20"#,
    ] {
        assert!(check(view).unwrap().is_empty(), "{view}");
    }
    let mixed = r#"video (again ? "https://example.com/a.m3u8" : "assets/a.mp4") -exact-video-start="best" width=20 height=20"#;
    assert_eq!(check(mixed).unwrap(), ["assets/a.mp4"]);
}

#[test]
fn seeded_a_video_that_a_window_cannot_play_is_refused_with_its_repair() {
    for (view, repair) in [
        (r#"video "http://example.com/a.mp4""#, "https address"),
        (
            r#"video "assets/a.mp4" -exact-video-start="best""#,
            "Remove `-exact-video-start`",
        ),
        (
            r#"video "https://example.com/a.mp4" -exact-video-start="best""#,
            "Remove `-exact-video-start`",
        ),
        (r#"video "assets/../a.mp4""#, "app's own files"),
        (r#"video "assets/a.ogv""#, "app's own files"),
        (r#"video `assets/${second}.mp4`"#, "Give it a literal `src`"),
        (r#"video "assets/c.mp4""#, "no file `assets/c.mp4`"),
        (
            r#"video (again ? "assets/a.mp4" : "assets/c.mp4")"#,
            "no file `assets/c.mp4`",
        ),
        (r#"video "assets/a.mp4" controls=true"#, "Remove `controls`"),
        (r#"video "assets/a.mp4" poster="assets/a.png""#, "poster"),
        (r#"video "assets/a.mp4" playbackRate=2"#, "playbackRate"),
        (r#"audio "assets/a.mp3""#, "audio"),
    ] {
        let refused = check(view).unwrap_err().to_lowercase();
        assert!(
            refused.contains(&repair.to_lowercase()),
            "{view}: {refused}"
        );
    }
}
