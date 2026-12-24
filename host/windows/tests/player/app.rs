use super::*;
use exact_windows::{AudioEvent, Display, Held, Input};

impl Playlist {
    fn choose(paths: &[PathBuf], confirm: impl FnOnce() -> bool) -> Result<Option<Self>, String> {
        Self::select(paths, |_| panic!("unexpected review"), confirm)
    }

    fn open(paths: &[PathBuf]) -> Result<Self, String> {
        Self::choose(paths, || false)?.ok_or_else(|| "Selection too large".into())
    }
}

#[test]
fn seeded_expand_keeps_the_paused_picture_and_restores_the_playing_row() {
    let root = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..20)
        .map(|i| {
            let path = root.path().join(format!("Scene {i}.mp4"));
            std::fs::write(&path, [0; 8]).unwrap();
            path
        })
        .collect();
    let queue = Playlist::open(&paths).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let key = |app: &mut Display<Playlist>, key, control| {
        let held = Held {
            control,
            ..Held::default()
        };
        app.dispatch(Input::Stroke(key, held, false), show).unwrap();
    };
    let current =
        |app: &Display<Playlist>| app.host.companion().audio.values().next().unwrap().clone();
    app.dispatch(Input::Expose, show).unwrap();
    key(&mut app, "MediaTrackPrevious", false);
    click(&mut app, "play-19");
    key(&mut app, "MediaPause", false);
    let clip = current(&app);
    assert!(clip.paused);
    app.host
        .audio_event(&clip, AudioEvent::DurationChange(63.))
        .unwrap();
    app.host
        .audio_event(&clip, AudioEvent::TimeUpdate(9.))
        .unwrap();
    app.host.pictures_with(Box::new(|_| {
        Some(display::Picture {
            width: 16,
            height: 9,
            pixels: vec![0xb825caff; 16 * 9],
        })
    }));
    app.dispatch(Input::Tick, show).unwrap();
    let area = |app: &Display<Playlist>| {
        app.host
            .presented()
            .unwrap()
            .frame
            .pixels
            .iter()
            .filter(|&&p| p == 0xffb825ca)
            .count()
    };
    let visible = |app: &Display<Playlist>, name: &str| {
        let node = app.host.find(name).expect(name);
        assert!(
            app.host.presented().unwrap().controls.iter().any(|c| {
                c.node == node
                    && c.rect.h > 0
                    && c.rect.y >= c.clip.y
                    && c.rect.y + c.rect.h <= c.clip.y + c.clip.h
            }),
            "{name} clipped"
        );
    };
    let small = area(&app);
    assert!(small > 50_000);
    key(&mut app, "e", true);
    assert!(area(&app) > 2 * small);
    assert!(app.host.find("play-19").is_none());
    for name in ["expand", "timeline", "volume", "toggle", "next", "repeat"] {
        visible(&app, name);
    }
    assert_eq!(app.host.focus(), app.host.find("expand"));
    app.dispatch(Input::Resize((960, 720), 96), show).unwrap();
    assert!(area(&app) > 5 * small);
    assert_eq!(current(&app), clip);
    assert_eq!(app.host.text("time").as_deref(), Some("0:09 / 1:03"));
    key(&mut app, "Escape", false);
    assert_eq!(area(&app), small);
    visible(&app, "play-19");
    assert_eq!(current(&app), clip);
    click(&mut app, "expand");
    assert!(app.host.find("play-19").is_none());
    key(&mut app, "MediaTrackNext", false);
    visible(&app, "play-0");
    assert_ne!(current(&app).source, clip.source);
    assert_eq!(area(&app), small);
}

#[test]
fn seeded_automation_invokes_the_displayed_button_in_its_own_window() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Private title.wav");
    std::fs::write(&path, [0; 8]).unwrap();
    let open = || {
        let queue = Playlist::open(std::slice::from_ref(&path)).unwrap();
        Display::with_calls(plan().unwrap(), queue, (1280, 960), 192, || {}).unwrap()
    };
    let mut app = open();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    let buttons = app.targets().watch_buttons();
    assert!(buttons.current().is_empty());
    app.dispatch(Input::Expose, show).unwrap();
    let first = buttons.current();
    let speed = first
        .iter()
        .find(|b| b.name == "Change speed. Normal")
        .unwrap();
    assert!(speed.enabled);
    assert!(speed.bounds.w >= 215);
    assert!(first.iter().any(|b| b.name == "Play"));
    assert!(first.iter().any(|b| b.name == "Play Private title · WAV"));
    assert!(first.iter().all(|b| !b.name.contains(['/', '\\'])));
    let id = speed.id;
    let mut other = open();
    other.dispatch(Input::Expose, show).unwrap();
    other.deliver(buttons.invoke(id).unwrap(), show).unwrap();
    let track =
        |app: &Display<Playlist>| app.host.companion().audio.values().next().unwrap().clone();
    let rate = |app: &Display<Playlist>| app.host.companion().audio_rate[&track(app).node];
    assert_eq!(rate(&other), 1.);
    app.deliver(buttons.focus(id).unwrap(), show).unwrap();
    assert!(buttons.current().iter().any(|b| b.id == id && b.focused));
    let old = buttons.invoke(id).unwrap();
    app.deliver(buttons.invoke(id).unwrap(), show).unwrap();
    assert!(track(&app).paused);
    assert_eq!(rate(&app), 1.25);
    assert!(buttons
        .current()
        .iter()
        .any(|b| b.id == id && b.name == "Change speed. 1.25 times"));
    app.deliver(old, show).unwrap();
    assert_eq!(rate(&app), 1.25);
    app.host
        .audio_event(&track(&app), AudioEvent::DurationChange(15.))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    let current = buttons.current();
    let jump = current
        .iter()
        .find(|b| b.name.contains("Go to mark"))
        .unwrap();
    assert!(!jump.enabled);
    assert!(buttons.invoke(jump.id).is_none());
    let back = current
        .iter()
        .find(|b| b.name == "Back ten seconds")
        .unwrap()
        .id;
    click_at_scale(&mut app, "toggle", 2);
    let pending = buttons.invoke(back).unwrap();
    app.host
        .audio_event(&track(&app), AudioEvent::Ended)
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert!(buttons.invoke(back).is_none());
    app.deliver(pending, show).unwrap();
    assert!(track(&app).paused);
    drop(buttons);
    let attached = app.targets().watch_buttons();
    assert!(attached.current().is_empty());
    app.dispatch(Input::Expose, show).unwrap();
    assert!(!attached.current().is_empty());
}

#[test]
fn seeded_speed_follows_the_queue_without_playing_or_seeking() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["Voice.wav", "Film.mp4"].map(|name| root.path().join(name));
    for path in &paths {
        std::fs::write(path, [0; 8]).unwrap();
    }
    let queue = Playlist::open(&paths).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    app.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
    let setting = |app: &Display<Playlist>| {
        let companion = app.host.companion();
        let track = companion.audio.values().next().unwrap();
        (track.clone(), companion.audio_rate[&track.node])
    };
    assert!(app.host.find("speed").is_some());
    let (track, rate) = setting(&app);
    assert!(track.paused);
    assert_eq!(rate, 1.);
    click(&mut app, "speed");
    assert_eq!(setting(&app), (track, 1.25));
    click(&mut app, "play-1");
    let (clip, rate) = setting(&app);
    assert_eq!(rate, 1.25);
    assert!(!clip.paused);
    app.host
        .audio_event(&clip, AudioEvent::TimeUpdate(19.))
        .unwrap();
    app.dispatch(Input::Tick, |f, _| Ok(f)).unwrap();
    click(&mut app, "expand");
    for speed in [1.5, 2., 0.75, 1., 1.25] {
        click(&mut app, "speed");
        assert_eq!(setting(&app), (clip.clone(), speed));
    }
    app.host
        .audio_event(&clip, AudioEvent::RateChanged)
        .unwrap();
    app.dispatch(Input::Tick, |f, _| Ok(f)).unwrap();
    let shortcut = |shift| {
        Input::Stroke(
            "k",
            Held {
                control: true,
                shift,
                ..Held::default()
            },
            false,
        )
    };
    app.dispatch(shortcut(false), |f, _| Ok(f)).unwrap();
    assert_eq!(setting(&app), (clip.clone(), 1.5));
    app.host
        .audio_event(&clip, AudioEvent::RateRefused)
        .unwrap();
    app.dispatch(Input::Tick, |f, _| Ok(f)).unwrap();
    assert_eq!(setting(&app), (clip.clone(), 1.25));
    assert_eq!(app.host.text("time").as_deref(), Some("0:19 / –:––"));
    click(&mut app, "expand");
    click(&mut app, "play-0");
    let (audio, rate) = setting(&app);
    assert_eq!(rate, 1.5);
    app.dispatch(shortcut(true), |f, _| Ok(f)).unwrap();
    assert_eq!(setting(&app), (audio, 1.));
}

#[test]
fn seeded_volume_survives_mute_and_track_changes_without_seeking() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["Night.wav", "Day.mp4"].map(|name| root.path().join(name));
    for path in &paths {
        std::fs::write(path, [0; 8]).unwrap();
    }
    let queue = Playlist::open(&paths).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    let playback = |app: &Display<Playlist>| {
        let companion = app.host.companion();
        let track = companion.audio.values().next().unwrap();
        (track.clone(), companion.audio_volume[&track.node])
    };
    let (audio, level) = playback(&app);
    assert_eq!(level, 1.);
    let (x, y) = center(&app, "volume");
    for event in [Input::Down(x, y), Input::Up(x, y)] {
        app.dispatch(event, show).unwrap();
    }
    assert_eq!(playback(&app), (audio.clone(), 0.5));
    let mute = Input::Stroke(
        "m",
        Held {
            control: true,
            ..Held::default()
        },
        false,
    );
    app.dispatch(mute, show).unwrap();
    assert_eq!(playback(&app), (audio, 0.));
    app.dispatch(Input::Stroke("PageDown", Held::default(), false), show)
        .unwrap();
    assert_eq!(app.host.text("percent").as_deref(), Some("40%"));
    click(&mut app, "play-1");
    let (clip, level) = playback(&app);
    assert!(!clip.paused);
    assert_eq!(level, 0.);
    app.host
        .audio_event(&clip, AudioEvent::TimeUpdate(12.))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    click(&mut app, "mute");
    assert_eq!(playback(&app), (clip, 0.4));
    assert_eq!(app.host.text("time").as_deref(), Some("0:12 / –:––"));
}

#[test]
fn seeded_mark_tracks_the_requested_second_and_the_original_track() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["Pier.mp4", "Pier.wav", "Bay.wav"].map(|name| {
        let path = root.path().join(name);
        std::fs::write(&path, [0; 8]).unwrap();
        path
    });
    let queue = Playlist::open(&paths).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let key = |app: &mut Display<Playlist>, key| {
        let held = Held {
            control: true,
            ..Held::default()
        };
        app.dispatch(Input::Stroke(key, held, false), show).unwrap();
    };
    let current =
        |app: &Display<Playlist>| app.host.companion().audio.values().next().unwrap().clone();
    let update = |app: &mut Display<Playlist>, event| {
        app.host.audio_event(&current(app), event).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
    };
    let (tx, rx) = std::sync::mpsc::channel();
    app.host
        .on_media_seek(move |track, seconds| tx.send((track.node, seconds)).unwrap());
    app.dispatch(Input::Expose, show).unwrap();
    key(&mut app, "b");
    key(&mut app, "j");
    assert!(rx.try_recv().is_err());
    click(&mut app, "toggle");
    update(&mut app, AudioEvent::DurationChange(64.));
    update(&mut app, AudioEvent::TimeUpdate(9.));
    let video = current(&app);
    key(&mut app, "j");
    assert!(rx.try_recv().is_err());
    click(&mut app, "mark");
    update(&mut app, AudioEvent::TimeUpdate(18.));
    key(&mut app, "h");
    key(&mut app, "j");
    assert_eq!(rx.try_recv().unwrap(), (video.node, 9.));
    assert!(!current(&app).paused);
    click(&mut app, "ahead10");
    key(&mut app, "b");
    assert_eq!(app.host.text("time").as_deref(), Some("0:19 / 1:04"));
    update(&mut app, AudioEvent::TimeUpdate(8.));
    assert_eq!(rx.try_recv().unwrap(), (video.node, 19.));
    update(&mut app, AudioEvent::TimeUpdate(19.));
    click(&mut app, "restore-order");
    click(&mut app, "next");
    update(&mut app, AudioEvent::DurationChange(60.));
    key(&mut app, "j");
    assert!(rx.try_recv().is_err(), "same title on another track");
    app.dispatch(Input::Stroke("MediaPause", Held::default(), false), show)
        .unwrap();
    key(&mut app, "b");
    key(&mut app, "j");
    assert_eq!(rx.try_recv().unwrap(), (current(&app).node, 0.));
    update(&mut app, AudioEvent::TimeUpdate(0.));
    for _ in 0..20 {
        click(&mut app, "ahead10");
    }
    click(&mut app, "back10");
    assert_eq!(app.host.text("time").as_deref(), Some("0:49 / 1:00"));
    assert_eq!(rx.try_recv().unwrap(), (current(&app).node, 10.));
    assert!(rx.try_recv().is_err());
    update(&mut app, AudioEvent::TimeUpdate(10.));
    assert_eq!(rx.try_recv().unwrap(), (current(&app).node, 49.));
    assert!(current(&app).paused);
    click(&mut app, "previous");
    update(&mut app, AudioEvent::DurationChange(64.));
    app.dispatch(Input::Resize((1280, 960), 192), show).unwrap();
    click_at_scale(&mut app, "expand", 2);
    assert!(app.host.find("tracks").is_none());
    click_at_scale(&mut app, "go-to-mark", 2);
    assert_eq!(rx.try_recv().unwrap(), (current(&app).node, 19.));
    assert!(current(&app).paused);
    update(&mut app, AudioEvent::Error);
    key(&mut app, "j");
    assert!(rx.try_recv().is_err());
}

fn together<C: Sources, const N: usize>(app: &mut Display<C>, keys: [Input; N]) {
    let targets = app.targets();
    let mut messages = keys.map(|key| targets.capture(key)).into_iter();
    let mut pending = None;
    let event = app
        .sample(messages.next().unwrap(), &mut pending, || messages.next())
        .unwrap();
    for message in [event].into_iter().chain(pending).chain(messages) {
        app.deliver(message, |f, _| Ok(f)).unwrap();
    }
}

#[test]
fn seeded_horizontal_steps_stop_before_a_new_owner_or_intervening_message() {
    struct App;
    impl Calls for App {
        fn call(&mut self, _: &str, _: &[Value], answer: Answer) {
            answer.give(Err("Unavailable".into()));
        }
    }
    impl Sources for App {
        const ROOT_HORIZONTAL: bool = true;
        const NAMES: &'static [&'static str] = &["read"];
    }
    let source = r#"component App:
  state count = 0
  resource record = read(count) when count == 5 as shape string
  action move(key: string):
    if key == "ArrowRight":
      let step = count + 1
      count = step
      preventDefault()
  action activate:
    count = count + 10
  view:
    column keydown=move:
      text `${count}` testId="count"
      button "First" press=activate
      button "Other" id="other" press=activate
"#;
    let right = Input::Stroke("ArrowRight", Held::default(), false);
    let tab = Input::Stroke("Tab", Held::default(), false);
    let change = |step| source.replace("preventDefault()", step);
    let focus = change("if step == 2:\n        focus(\"other\")\n      preventDefault()");
    let admit = |text: &str| {
        Display::with_calls(contract::compile(text).unwrap(), App, (320, 240), 96, || {})
    };
    let modal = format!("{}      dialog id=\"confirm\" aria-label=\"Confirm\":\n        button \"OK\" press=activate\n",
        change("showModal(\"confirm\")\n      preventDefault()"));
    assert!(admit(&modal).err().unwrap().contains("showModal"));
    let nested = source.replace("id=", "keydown=move id=");
    assert!(admit(&nested).err().unwrap().contains("permanent root"));
    let open = |text: &str| {
        let mut app = admit(text).unwrap();
        app.dispatch(Input::Expose, |f, _| Ok(f)).unwrap();
        app
    };
    let shortcut = format!("{source}      if count == 2:\n        button \"New\" press=activate aria-keyshortcuts=\"ArrowRight\"\n");
    let remount = source.replace(
        "button \"First\"",
        "for i in [count] key=(i == 2 ? 1 : 0):\n        button \"First\"",
    );
    for (reason, text, focused, expected) in [
        ("stable", source.to_owned(), true, "3"),
        ("acquire", focus.clone(), false, "2"),
        ("transfer", focus, true, "2"),
        (
            "request",
            source.replace("count == 5", "count == 2"),
            false,
            "2",
        ),
        (
            "default",
            change("if step != 2:\n        preventDefault()"),
            true,
            "2",
        ),
        ("shortcut", shortcut, false, "2"),
        ("remount", remount, true, "2"),
    ] {
        let mut app = open(&text);
        if focused {
            app.dispatch(tab, |f, _| Ok(f)).unwrap();
        }
        together(&mut app, [right; 3]);
        assert_eq!(
            app.host.text("count").as_deref(),
            Some(expected),
            "{reason}"
        );
    }
    let mut app = open(source);
    for (i, barrier) in [
        Input::Tick,
        tab,
        Input::Down(0, 0),
        Input::Stroke("Enter", Held::default(), false),
    ]
    .into_iter()
    .enumerate()
    {
        together(&mut app, [right, barrier, right]);
        assert_eq!(app.host.text("count").unwrap(), (i + 1).to_string());
    }
}

#[test]
fn seeded_quick_skips_use_the_displayed_position_and_leave_slider_arrows_alone() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("Cut.wav");
    std::fs::write(&file, [0; 8]).unwrap();
    let queue = Playlist::open(&[file]).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    let track = app.host.companion().audio.values().next().unwrap().clone();
    let send = |app: &mut Display<Playlist>, event| {
        app.host.audio_event(&track, event).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
    };
    send(&mut app, AudioEvent::DurationChange(120.));
    let (tx, rx) = std::sync::mpsc::channel();
    app.host.on_media_seek(move |_, s| tx.send(s).unwrap());
    let right = Input::Stroke("ArrowRight", Held::default(), false);
    let left = Input::Stroke("ArrowLeft", Held::default(), false);
    for (held, repeat) in [
        (Held::default(), true),
        (
            Held {
                shift: true,
                ..Held::default()
            },
            false,
        ),
    ] {
        app.dispatch(Input::Stroke("ArrowRight", held, repeat), show)
            .unwrap();
    }
    assert!(rx.try_recv().is_err());
    // The fifth press only belongs to the old frame.
    together(&mut app, [right; 5]);
    assert_eq!(app.host.text("time").as_deref(), Some("0:40 / 2:00"));
    assert_eq!(rx.try_recv().unwrap(), 10.);
    assert!(rx.try_recv().is_err());
    send(&mut app, AudioEvent::TimeUpdate(10.));
    assert_eq!(rx.try_recv().unwrap(), 40.);
    send(&mut app, AudioEvent::TimeUpdate(40.));
    together(&mut app, [left; 2]);
    assert_eq!(app.host.text("time").as_deref(), Some("0:20 / 2:00"));
    assert_eq!(rx.try_recv().unwrap(), 30.);
    send(&mut app, AudioEvent::TimeUpdate(30.));
    assert_eq!(rx.try_recv().unwrap(), 20.);
    send(&mut app, AudioEvent::TimeUpdate(20.));
    together(&mut app, [right, left, left, left]);
    assert_eq!(app.host.text("time").as_deref(), Some("0:00 / 2:00"));
    assert_eq!(rx.try_recv().unwrap(), 30.);
    send(&mut app, AudioEvent::TimeUpdate(30.));
    assert_eq!(rx.try_recv().unwrap(), 0.);
    send(&mut app, AudioEvent::TimeUpdate(0.));
    click(&mut app, "volume");
    together(&mut app, [right; 2]);
    assert_eq!(app.host.text("percent").as_deref(), Some("51%"));
    assert!(rx.try_recv().is_err());
    click(&mut app, "timeline");
    assert_eq!(rx.try_recv().unwrap(), 60.);
    send(&mut app, AudioEvent::TimeUpdate(60.));
    together(&mut app, [right; 2]);
    assert_eq!(rx.try_recv().unwrap(), 61.);
    assert_eq!(app.host.companion().audio[&track.node], track);
}

#[test]
fn seeded_video_frames_belong_to_the_active_clip() {
    use display::Picture;
    let root = tempfile::tempdir().unwrap();
    let paths = ["Intro.wav", "Harbor.MP4", "Outro.mp3"].map(|name| root.path().join(name));
    for path in &paths {
        std::fs::write(path, [0; 8]).unwrap();
    }
    let queue = Playlist::open(&paths).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let track = |app: &Display<Playlist>| {
        let tracks = &app.host.companion().audio;
        assert_eq!(tracks.len(), 1);
        tracks.values().next().unwrap().clone()
    };
    app.dispatch(Input::Expose, show).unwrap();
    app.dispatch(Input::Stroke(" ", Held::default(), false), show)
        .unwrap();
    let first = track(&app);
    app.host.audio_event(&first, AudioEvent::Ended).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    let clip = track(&app);
    assert_eq!(app.host.find("video"), Some(clip.node));
    assert!(!clip.paused);
    assert_eq!(app.host.title(), Some("Harbor — Player"));
    assert!(app.host.find("back10").is_none());
    app.host
        .audio_event(&clip, AudioEvent::DurationChange(63.1))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    app.host
        .audio_event(&clip, AudioEvent::TimeUpdate(9.9))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(app.host.text("time").as_deref(), Some("0:09 / 1:03"));
    assert!(app.host.find("back10").is_some());
    assert!(app.host.find("ahead10").is_some());
    let seeks = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = seeks.clone();
    app.host.on_media_seek(move |track, seconds| {
        seen.borrow_mut().push((track.node, seconds));
    });
    for key in ["ArrowLeft", "ArrowLeft", "ArrowRight"] {
        app.dispatch(Input::Stroke(key, Held::default(), false), show)
            .unwrap();
    }
    assert_eq!(app.host.text("time").as_deref(), Some("0:10 / 1:03"));
    assert_eq!(*seeks.borrow(), [(clip.node, 0.)]);
    let landed = |app: &mut Display<Playlist>, seconds| {
        app.host
            .audio_event(&clip, AudioEvent::TimeUpdate(seconds))
            .unwrap();
        app.dispatch(Input::Tick, show).unwrap();
    };
    landed(&mut app, 0.);
    assert_eq!(*seeks.borrow(), [(clip.node, 0.), (clip.node, 10.)]);
    landed(&mut app, 9.);
    assert_eq!(app.host.text("time").as_deref(), Some("0:09 / 1:03"));
    let source = clip.source.clone();
    app.host.pictures_with(Box::new(move |key| {
        assert_eq!(key, source);
        Some(Picture {
            width: 2,
            height: 1,
            pixels: vec![0xb825caff; 2],
        })
    }));
    let painted = |app: &Display<Playlist>| {
        app.host
            .presented()
            .unwrap()
            .frame
            .pixels
            .contains(&0xffb825ca)
    };
    app.dispatch(Input::Tick, show).unwrap();
    assert!(painted(&app));
    app.dispatch(Input::Stroke(" ", Held::default(), false), show)
        .unwrap();
    assert!(track(&app).paused);
    assert!(painted(&app));
    let (x, y) = center(&app, "timeline");
    let stroke = |app: &mut Display<Playlist>, key| {
        app.dispatch(Input::Stroke(key, Held::default(), false), show)
            .unwrap();
    };
    seeks.borrow_mut().clear();
    for event in [Input::Down(x, y), Input::Drag(x + 100), Input::Drag(x)] {
        app.dispatch(event, show).unwrap();
    }
    assert!(seeks.borrow().is_empty());
    app.dispatch(Input::Up(x, y), show).unwrap();
    let paused = track(&app);
    assert!(paused.paused);
    assert_eq!(*seeks.borrow(), [(clip.node, 32.)]);
    for _ in 0..20 {
        stroke(&mut app, "ArrowRight");
    }
    assert_eq!(seeks.borrow().len(), 1);
    app.host
        .audio_event(&paused, AudioEvent::TimeUpdate(31.))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(*seeks.borrow(), [(clip.node, 32.), (clip.node, 52.)]);
    app.host
        .audio_event(&paused, AudioEvent::TimeUpdate(51.))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(app.host.text("time").as_deref(), Some("0:51 / 1:03"));
    assert_eq!(seeks.borrow().len(), 2);
    app.dispatch(Input::Stroke(" ", Held::default(), false), show)
        .unwrap();
    app.dispatch(Input::Down(x, y), show).unwrap();
    app.host.audio_event(&clip, AudioEvent::Ended).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    app.dispatch(Input::Up(x, y), show).unwrap();
    assert_eq!(seeks.borrow().len(), 2);
    assert!(!painted(&app));
    assert_eq!(app.host.title(), Some("Outro — Player"));
    assert!(app.host.find("back10").is_none());
    assert_eq!(app.host.text("time").as_deref(), Some("0:00 / –:––"));
    app.host.audio_event(&clip, AudioEvent::Error).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert!(!track(&app).paused);
    assert!(!painted(&app));
}

#[test]
fn seeded_player_advances_and_rejects_a_late_end() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["Night.wav", "海.mp3"].map(|name| root.path().join(name));
    for path in &paths {
        std::fs::write(path, [0; 8]).unwrap();
    }
    let queue = Playlist::open(&paths).unwrap();

    assert!(exact_windows::Program::admit(plan().unwrap(), "/").is_err());
    let mut app = Display::with_calls(plan().unwrap(), queue, (680, 510), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    let track = |app: &Display<Playlist>| {
        let tracks = &app.host.companion().audio;
        assert_eq!(tracks.len(), 1);
        tracks.values().next().unwrap().clone()
    };
    let stroke = |app: &mut Display<Playlist>, key, held| {
        app.dispatch(Input::Stroke(key, held, false), show).unwrap();
    };
    assert_eq!(app.host.text("title").as_deref(), Some("Night"));
    assert_eq!(app.host.title(), Some("Night — Player"));
    assert_eq!(app.host.text("time").as_deref(), Some("0:00 / –:––"));
    assert!(track(&app).paused);
    stroke(&mut app, " ", Held::default());
    let first = track(&app);
    assert!(!first.paused);
    let time = |app: &Display<Playlist>| app.host.text("time").unwrap();
    for event in [
        AudioEvent::TimeUpdate(601.7),
        AudioEvent::TimeUpdate(-1.0),
        AudioEvent::TimeUpdate(f64::NAN),
        AudioEvent::DurationChange(f64::INFINITY),
    ] {
        app.host.audio_event(&first, event).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
    }
    assert_eq!(time(&app), "10:01 / –:––");
    app.host
        .audio_event(&first, AudioEvent::DurationChange(659.8))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(time(&app), "10:01 / 11:00");
    assert_eq!(track(&app), first);
    app.host.audio_event(&first, AudioEvent::Ended).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    let last = track(&app);
    assert_ne!(last.source, first.source);
    app.host
        .audio_event(&first, AudioEvent::TimeUpdate(32.0))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(time(&app), "0:00 / –:––");
    app.host
        .audio_event(&last, AudioEvent::TimeUpdate(7.0))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(time(&app), "0:07 / –:––");
    assert!(!last.paused);
    app.host.audio_event(&first, AudioEvent::Ended).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert!(!track(&app).paused);
    assert_eq!(app.host.text("title").as_deref(), Some("海"));
    assert_eq!(app.host.title(), Some("海 — Player"));
    app.host.audio_event(&last, AudioEvent::Error).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(time(&app), "0:00 / –:––");
    assert!(track(&app).paused);
    assert_eq!(
        app.host.text("status").as_deref(),
        Some("Cannot play this track")
    );
    stroke(&mut app, " ", Held::default());
    assert!(!track(&app).paused);
    app.host
        .audio_event(&last, AudioEvent::DurationChange(12.0))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    app.host.audio_event(&last, AudioEvent::Ended).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert!(track(&app).paused);
    assert_eq!(time(&app), "0:12 / 0:12");
    assert_eq!(app.host.text("status").as_deref(), Some("Finished"));
    stroke(&mut app, "MediaPlay", Held::default());
    assert_eq!(time(&app), "0:00 / –:––");
    assert!(!track(&app).paused);
    stroke(&mut app, "MediaPause", Held::default());
    stroke(
        &mut app,
        "ArrowLeft",
        Held {
            control: true,
            ..Held::default()
        },
    );
    assert_eq!(track(&app).source, first.source);
    assert!(track(&app).paused);
    stroke(
        &mut app,
        "ArrowRight",
        Held {
            control: true,
            ..Held::default()
        },
    );
    assert_eq!(track(&app).source, last.source);
}

#[test]
fn seeded_playlist_can_only_order_the_files_that_were_chosen() {
    let root = tempfile::tempdir().unwrap();
    let file = |name: &str| root.path().join(name);
    let [list, intro, clip, other] = ["Mix.M3U8", "Intro.wav", "夜 空.MP4", "other.mp3"].map(file);
    for path in [&intro, &clip, &other] {
        std::fs::write(path, [0; 8]).unwrap();
    }
    let chosen = [intro.clone(), list.clone(), clip.clone()];
    std::fs::write(&list, "\u{feff}夜 空.MP4\r\nIntro.wav\r\n").unwrap();
    let queue = Playlist::open(&chosen).unwrap();
    assert_eq!(queue.rows.len(), 2);
    assert_eq!(queue.rows[0].1, "夜 空");
    assert_eq!(queue.rows[1].1, "Intro");
    for name in ["#EXTINF.wav", "A%20B.wav", " Intro.wav"] {
        let selected = file(name);
        std::fs::write(&selected, [0; 8]).unwrap();
        std::fs::write(&list, name).unwrap();
        assert!(Playlist::open(&[list.clone(), selected]).is_err());
    }
    std::fs::write(&list, "夜 空.MP4\nIntro.wav").unwrap();
    assert!(Playlist::open(&[list.clone(), intro.clone()]).is_err());
    for extra in [&list, &intro, &other] {
        let mut paths = chosen.to_vec();
        paths.push(extra.clone());
        assert!(Playlist::open(&paths).is_err());
    }
    for body in [
        "Intro.wav",
        "Intro.wav\nIntro.wav",
        "Intro.wav\nother.mp3",
        "../Intro.wav\n夜 空.MP4",
        "\\\\host\\Intro.wav\n夜 空.MP4",
        "https://example.org/Intro.wav\n夜 空.MP4",
        "#EXTM3U\nIntro.wav\n夜 空.MP4",
        "Intro.wav\n\n夜 空.MP4",
        "intro.wav\n夜 空.MP4",
        "Intro.wav\0\n夜 空.MP4",
    ] {
        std::fs::write(&list, body).unwrap();
        assert!(Playlist::open(&chosen).is_err(), "{body}");
    }
    std::fs::write(&list, [255]).unwrap();
    assert!(Playlist::open(&chosen).is_err());
    std::fs::write(&list, vec![b' '; 65537]).unwrap();
    assert!(Playlist::open(&chosen).err().unwrap().contains("64 KiB"));
}

#[test]
fn seeded_review_has_no_media_and_requires_explicit_acceptance() {
    let body: String = (1..=32).map(|n| format!("Track {n}.mp3\n")).collect();
    assert!(PlaylistNames::parse(&(body.clone() + "Extra.wav")).is_none());
    for key in ["Escape", "o"] {
        let review = Review(PlaylistNames::parse(&body).unwrap());
        assert!(review.media().is_none());
        assert!(review.playlist_names().is_none());
        let mut app =
            Display::with_calls(review_plan().unwrap(), review, (640, 480), 96, || {}).unwrap();
        let show = |frame, _| Ok(frame);
        app.dispatch(Input::Expose, show).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
        assert_eq!(app.host.text("count").as_deref(), Some("32 tracks"));
        assert_eq!(app.host.text("name-0").as_deref(), Some("Track 1.mp3"));
        app.dispatch(Input::Stroke("End", Held::default(), false), show)
            .unwrap();
        assert_eq!(app.host.text("name-31").as_deref(), Some("Track 32.mp3"));
        assert_eq!(app.host.root_string("accepted"), Some(""));
        let held = Held {
            control: key == "o",
            ..Held::default()
        };
        app.dispatch(Input::Stroke(key, held, false), show).unwrap();
        assert_eq!(
            app.host.root_string("accepted"),
            Some(if key == "o" { "choose" } else { "" })
        );
    }
}

#[test]
fn seeded_review_binds_the_order_to_the_shown_list_and_bytes_to_selected_files() {
    let root = tempfile::tempdir().unwrap();
    let music = root.path().join("Music");
    std::fs::create_dir(&music).unwrap();
    let list = root.path().join("Ferry.M3U8");
    let original = "\u{feff}夜 空.MP4\r\nIntro.wav\r\n";
    std::fs::write(&list, original).unwrap();
    let paths = std::slice::from_ref(&list);
    let choose = |names: PlaylistNames| {
        assert_eq!(names.names(), &["夜 空.MP4", "Intro.wav"]);
        std::fs::write(&list, "Intro.wav\n夜 空.MP4\n").unwrap();
        Ok(vec![music.join("Intro.wav"), music.join("夜 空.MP4")])
    };
    for (name, first) in [("夜 空.MP4", 7), ("Intro.wav", 8)] {
        std::fs::write(root.path().join(name), [0]).unwrap();
        std::fs::write(music.join(name), [first]).unwrap();
    }
    let queue = Playlist::select(paths, choose, || panic!("unexpected disk prompt"))
        .unwrap()
        .unwrap();
    let files = match queue.media().unwrap() {
        MediaFiles::Snapshots(files) => files,
        #[cfg(windows)]
        _ => panic!("expected small snapshots"),
    };
    for (row, expected) in queue.rows.iter().zip([7, 8]) {
        assert_eq!(files[&row.0].bytes.as_ref(), &[expected]);
    }
    assert_eq!(queue.names.unwrap().names(), &["夜 空.MP4", "Intro.wav"]);
    assert!(Playlist::select(paths, |_| Ok(vec![]), || panic!())
        .unwrap()
        .is_none());
    for picks in [
        vec!["Intro.wav"],
        vec!["Intro.wav", "夜 空.MP4", "Other.wav"],
        vec!["Intro.wav", "intro.wav"],
        vec!["Intro.wav", "夜 空.mp4"],
    ] {
        let picked = picks.iter().map(|name| music.join(name)).collect();
        let err = Playlist::select(paths, |_| Ok(picked), || panic!())
            .err()
            .unwrap();
        assert!(err.contains("filename"), "{err}");
    }
    for body in [
        "",
        "../Intro.wav",
        "#EXTM3U\nIntro.wav",
        "Intro.wav\nINTRO.WAV",
        "https://example.org/Intro.wav",
        "other.txt",
        "Intro.wav\n\n夜 空.MP4",
    ] {
        std::fs::write(&list, body).unwrap();
        assert!(Playlist::select(paths, |_| panic!("invalid review"), || panic!()).is_err());
    }
}

#[test]
fn seeded_playlist_document_does_not_take_a_track_slot() {
    let root = tempfile::tempdir().unwrap();
    let list = root.path().join("Mix.m3u8");
    let mut paths = vec![list.clone()];
    let mut names = Vec::new();
    for i in 0..=32 {
        let name = format!("{i}.mp3");
        let path = root.path().join(&name);
        std::fs::write(&path, [0; 8]).unwrap();
        paths.push(path);
        names.push(name);
        if i >= 31 {
            std::fs::write(&list, names.join("\n")).unwrap();
            assert_eq!(Playlist::open(&paths).is_ok(), i == 31);
        }
    }
}

#[test]
fn seeded_snapshots_refuse_unbounded_or_unselected_tracks() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("test.wav");
    std::fs::write(&file, b"original").unwrap();
    let paths = std::slice::from_ref(&file);
    let queue = Playlist::open(paths).unwrap();
    std::fs::write(&file, b"changed").unwrap();
    let files = match queue.media().unwrap() {
        MediaFiles::Snapshots(files) => files,
        #[cfg(windows)]
        _ => panic!("a small file must remain a snapshot"),
    };
    assert!(files.get("test.wav").is_none());
    assert_eq!(files.values().next().unwrap().bytes.as_ref(), b"original");
    std::fs::File::create(&file)
        .unwrap()
        .set_len(MAX_BYTES + 1)
        .unwrap();
    assert!(Playlist::open(paths).is_err());
    assert!(Playlist::open(&[]).is_err());
    assert!(Playlist::open(&vec![file.clone(); MAX_TRACKS + 1]).is_err());
    assert!(Playlist::open(&[root.path().to_owned()]).is_err());
}

mod commands;
mod turn;

fn center(app: &Display<Playlist>, name: &str) -> (i32, i32) {
    let node = app.host.find(name).expect(name);
    let rect = app
        .host
        .presented()
        .unwrap()
        .controls
        .iter()
        .find(|c| c.node == node)
        .unwrap()
        .rect;
    (rect.x + rect.w / 2, rect.y + rect.h / 2)
}

fn click(app: &mut Display<Playlist>, name: &str) {
    click_at_scale(app, name, 1);
}

fn click_at_scale(app: &mut Display<Playlist>, name: &str, scale: i32) {
    let (x, y) = center(app, name);
    let (x, y) = (x * scale, y * scale);
    for event in [Input::Down(x, y), Input::Up(x, y)] {
        app.dispatch(event, |frame, _| Ok(frame)).unwrap();
    }
}

#[test]
fn seeded_save_playlist_exports_only_the_selected_filenames_in_live_order() {
    let root = tempfile::tempdir().unwrap();
    let [a, b, c] = ["夜 空.MP4", "Second.wav", "Third.mp3"].map(|name| {
        let file = root.path().join(name);
        std::fs::write(&file, [0; 8]).unwrap();
        file
    });
    let open = |paths: &[PathBuf]| {
        let mut app = Display::with_calls(
            plan().unwrap(),
            Playlist::open(paths).unwrap(),
            (640, 600),
            96,
            || {},
        )
        .unwrap();
        app.dispatch(Input::Expose, |f, _| Ok(f)).unwrap();
        app
    };
    let mut app = open(&[a.clone(), b.clone(), c.clone()]);
    let (tx, rx) = std::sync::mpsc::channel();
    app.host.on_text_export(move |name, text| {
        assert_eq!(name, "Playlist.m3u8");
        tx.send(text.to_owned()).unwrap();
    });
    click(&mut app, "queue-2");
    assert!(rx.try_recv().is_err());
    click(&mut app, "save-playlist");
    let text = rx.try_recv().unwrap();
    assert_eq!(text, "夜 空.MP4\nThird.mp3\nSecond.wav\n");
    assert!(rx.try_recv().is_err());
    assert!(app.host.find("video").is_some());
    let path = root.path().join("Saved.m3u8");
    std::fs::write(&path, text).unwrap();
    let mut again = open(&[b.clone(), path, c, a]);
    click(&mut again, "next");
    assert_eq!(again.host.title(), Some("Third — Player"));
    let mut repeated = open(&[b.clone(), b.clone(), b]);
    click(&mut repeated, "shuffle");
    assert!(repeated.host.find("save-playlist").is_none());
    assert!(repeated.host.find("save-limit").is_some());
    assert_eq!(center(&repeated, "repeat").0, center(&app, "repeat").0);
    click(&mut repeated, "next");
    assert_eq!(repeated.host.title(), Some("Second — Player"));
}

#[test]
fn seeded_repeat_retires_the_finished_load_even_with_one_track() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["Intro.wav", "Harbor.mp4"].map(|name| {
        let file = root.path().join(name);
        std::fs::write(&file, [0; 8]).unwrap();
        file
    });
    for count in [1, 2] {
        let queue = Playlist::open(&paths[..count]).unwrap();
        let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
        let show = |frame, _| Ok(frame);
        let track =
            |app: &Display<Playlist>| app.host.companion().audio.values().next().unwrap().clone();
        let send = |app: &mut Display<Playlist>, event| {
            app.host.audio_event(&track(app), event).unwrap();
            app.dispatch(Input::Tick, show).unwrap();
        };
        app.dispatch(Input::Expose, show).unwrap();
        click(&mut app, "repeat");
        assert!(track(&app).paused);
        click(&mut app, "toggle");
        let first = track(&app);
        if count == 2 {
            send(&mut app, AudioEvent::Ended);
            assert_ne!(track(&app).source, first.source);
        }
        send(&mut app, AudioEvent::Ended);
        let wrapped = track(&app);
        assert_eq!(wrapped.source, first.source);
        assert!(!wrapped.paused);
        assert_ne!(wrapped, first);
        click(&mut app, "next");
        if count == 2 {
            click(&mut app, "expand");
        }
        let before = track(&app);
        send(&mut app, AudioEvent::TimeUpdate(5.));
        let ctrl = Held {
            control: true,
            ..Held::default()
        };
        for repeat in [false, true] {
            app.dispatch(Input::Stroke("r", ctrl, repeat), show)
                .unwrap();
        }
        assert_eq!(track(&app), before);
        assert_eq!(app.host.text("time").as_deref(), Some("0:05 / –:––"));
        send(&mut app, AudioEvent::Ended);
        let after = track(&app);
        assert_eq!(app.host.find("play-0").is_none(), count == 2);
        assert_eq!(after.source, before.source);
        assert_ne!(after, before);
        assert!(!after.paused);
        assert_eq!(app.host.text("time").as_deref(), Some("0:00 / –:––"));
        app.host.audio_event(&before, AudioEvent::Error).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
        assert_eq!(track(&app), after);
        send(&mut app, AudioEvent::Error);
        assert!(track(&app).paused);
        click(&mut app, "repeat");
        click(&mut app, "toggle");
        send(&mut app, AudioEvent::Ended);
        assert_eq!(app.host.text("status").as_deref(), Some("Finished"));
        assert!(track(&app).paused);
    }
}

#[test]
fn seeded_move_changes_the_saved_queue_without_restarting_the_track() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["Tide.wav", "Tide.mp3", "Rain.wav"].map(|name| {
        let path = root.path().join(name);
        std::fs::write(&path, [0; 8]).unwrap();
        path
    });
    let queue = Playlist::open(&paths).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 600), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    click(&mut app, "toggle");
    let playing = app.host.companion().audio.values().next().unwrap().clone();
    app.host
        .audio_event(&playing, AudioEvent::TimeUpdate(19.))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    app.host
        .on_text_export(move |_, text| tx.send(text.to_owned()).unwrap());
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    let step = |key| Input::Stroke(key, ctrl, false);
    click(&mut app, "play-0");
    app.dispatch(step("ArrowDown"), show).unwrap();
    app.dispatch(Input::Stroke("Tab", Held::default(), false), show)
        .unwrap();
    for ignored in [
        step("ArrowUp"),
        Input::Stroke("ArrowDown", ctrl, true),
        Input::Stroke(
            "ArrowDown",
            Held {
                shift: true,
                ..ctrl
            },
            false,
        ),
    ] {
        app.dispatch(ignored, show).unwrap();
        assert_eq!(app.host.focus(), Some(app.host.find("move-0").unwrap()));
    }
    let old = app.targets().capture(step("ArrowDown"));
    app.dispatch(step("ArrowDown"), show).unwrap();
    assert_eq!(app.host.focus(), app.host.find("move-1"));
    app.deliver(old, show).unwrap();
    click(&mut app, "save-playlist");
    assert_eq!(rx.try_recv().unwrap(), "Tide.mp3\nTide.wav\nRain.wav\n");
    click(&mut app, "move-1");
    app.dispatch(step("ArrowDown"), show).unwrap();
    app.dispatch(step("ArrowDown"), show).unwrap();
    assert_eq!(app.host.focus(), app.host.find("move-2"));
    app.dispatch(step("ArrowUp"), show).unwrap();
    assert_eq!(app.host.focus(), app.host.find("move-1"));
    assert_eq!(app.host.text("time").as_deref(), Some("0:19 / –:––"));
    app.host.audio_event(&playing, AudioEvent::Ended).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(app.host.title(), Some("Rain — Player"));
}

#[test]
fn seeded_shuffle_uses_the_seed_and_step_on_the_full_queue() {
    let root = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..MAX_TRACKS)
        .map(|i| {
            let path = root.path().join(format!("Scene {i:02}.wav"));
            std::fs::write(&path, [0; 8]).unwrap();
            path
        })
        .collect();
    let orders = |seed| {
        let mut queue = Playlist::open(&paths).unwrap();
        queue.seed = seed;
        let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        app.host
            .on_text_export(move |_, text| tx.send(text.to_owned()).unwrap());
        app.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        let mut result = Vec::new();
        for _ in 0..3 {
            click(&mut app, "shuffle");
            click(&mut app, "save-playlist");
            let text = rx.try_recv().unwrap();
            let mut names: Vec<_> = text.lines().collect();
            assert_eq!(names[0], "Scene 00.wav");
            names.sort_unstable();
            assert_eq!(
                names,
                paths
                    .iter()
                    .map(|path| path.file_name().unwrap().to_str().unwrap())
                    .collect::<Vec<_>>()
            );
            assert!(!result.contains(&text));
            result.push(text);
            click(&mut app, "restore-order");
        }
        result
    };
    let first = orders(0);
    assert_eq!(first, orders(0));
    assert_ne!(first[0], orders(u32::MAX)[0]);
}

#[test]
fn seeded_undo_a_shuffle_keeps_the_live_track_and_retires_a_held_save() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["Ferry.wav", "Rain.wav", "Ferry.mp3"].map(|name| {
        let path = root.path().join(name);
        std::fs::write(&path, [0; 8]).unwrap();
        path
    });
    let queue = Playlist::open(&paths).unwrap();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let (tx, rx) = std::sync::mpsc::channel();
    app.host
        .on_text_export(move |_, text| tx.send(text.to_owned()).unwrap());
    let export = |app: &mut Display<Playlist>| {
        click(app, "save-playlist");
        rx.try_recv().unwrap()
    };
    let key = |app: &mut Display<Playlist>, key| {
        let ctrl = Held {
            control: true,
            ..Held::default()
        };
        app.dispatch(Input::Stroke(key, ctrl, false), show).unwrap();
    };
    app.dispatch(Input::Expose, show).unwrap();
    let original = export(&mut app);
    let shuffle = center(&app, "shuffle");
    click(&mut app, "queue-2");
    assert_eq!(center(&app, "shuffle"), shuffle);
    let edited = export(&mut app);
    assert_ne!(edited, original);
    let (x, y) = center(&app, "save-playlist");
    app.dispatch(Input::Down(x, y), show).unwrap();
    key(&mut app, "h");
    app.dispatch(Input::Up(x, y), show).unwrap();
    assert!(rx.try_recv().is_err(), "held Save survived shuffle");
    let shuffled = export(&mut app);
    assert_ne!(shuffled, edited);
    click(&mut app, "next");
    click(&mut app, "toggle");
    let audio =
        |app: &Display<Playlist>| app.host.companion().audio.values().next().unwrap().clone();
    let playing = audio(&app);
    app.host
        .audio_event(&playing, AudioEvent::TimeUpdate(45.))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();

    let (x, y) = center(&app, "save-playlist");
    app.dispatch(Input::Down(x, y), show).unwrap();
    key(&mut app, "z");
    app.dispatch(Input::Up(x, y), show).unwrap();
    assert!(rx.try_recv().is_err(), "held Save survived undo");
    assert_eq!(export(&mut app), edited);
    click(&mut app, "undo-order");
    assert_eq!(export(&mut app), original);
    key(&mut app, "y");
    assert_eq!(export(&mut app), edited);
    click(&mut app, "redo-order");
    assert_eq!(export(&mut app), shuffled);
    assert_eq!(audio(&app).source, playing.source);
    assert!(!audio(&app).paused);
    assert_eq!(app.host.text("time").as_deref(), Some("0:45 / –:––"));
    key(&mut app, "z");
    click(&mut app, "restore-order");
    key(&mut app, "y");
    assert_eq!(export(&mut app), original);
    key(&mut app, "z");
    assert_eq!(export(&mut app), edited);
    key(&mut app, "h");
    let oldest = export(&mut app);
    for _ in 0..32 {
        key(&mut app, "h");
    }
    for _ in 0..32 {
        key(&mut app, "z");
    }
    assert_eq!(export(&mut app), oldest);
    key(&mut app, "z");
    assert_eq!(export(&mut app), oldest);
}

#[test]
fn seeded_shuffle_advances_the_same_load_and_restores_the_opening_order_by_id() {
    let root = tempfile::tempdir().unwrap();
    let names = ["Harbor.wav", "Rain.wav", "Harbor.mp3"];
    let paths = names.map(|name| {
        let path = root.path().join(name);
        std::fs::write(&path, [0; 8]).unwrap();
        path
    });
    let queue = Playlist::open(&paths).unwrap();
    let next = queue.rows[2].0.clone();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let current =
        |app: &Display<Playlist>| app.host.companion().audio.values().next().unwrap().clone();
    let (tx, rx) = std::sync::mpsc::channel();
    app.host
        .on_text_export(move |_, text| tx.send(text.to_owned()).unwrap());
    app.dispatch(Input::Expose, show).unwrap();
    click(&mut app, "toggle");
    let playing = current(&app);
    app.host
        .audio_event(&playing, AudioEvent::TimeUpdate(18.))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    app.dispatch(Input::Stroke("h", ctrl, false), show).unwrap();
    app.dispatch(Input::Stroke("h", ctrl, true), show).unwrap();
    assert_eq!(app.host.text("time").as_deref(), Some("0:18 / –:––"));
    assert_eq!(current(&app).source, playing.source);
    assert!(!current(&app).paused);
    click(&mut app, "save-playlist");
    assert_eq!(rx.try_recv().unwrap(), "Harbor.wav\nHarbor.mp3\nRain.wav\n");
    app.host.audio_event(&playing, AudioEvent::Ended).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(current(&app).source, next);
    click(&mut app, "toggle");
    click(&mut app, "shuffle");
    assert!(current(&app).paused);
    assert_eq!(current(&app).source, next);
    click(&mut app, "restore-order");
    assert_eq!(current(&app).source, next);
    assert!(current(&app).paused);
    click(&mut app, "save-playlist");
    assert_eq!(rx.try_recv().unwrap(), names.join("\n") + "\n");
}

#[test]
fn seeded_play_next_keeps_the_current_load_and_uses_track_identity() {
    let root = tempfile::tempdir().unwrap();
    let paths = ["Intro.wav", "Harbor.wav", "Outro.wav", "Harbor.mp3"].map(|name| {
        let file = root.path().join(name);
        std::fs::write(&file, [0; 8]).unwrap();
        file
    });
    let queue = Playlist::open(&paths).unwrap();
    let last = queue.rows[3].0.clone();
    let mut app = Display::with_calls(plan().unwrap(), queue, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    let key = |app: &mut Display<Playlist>, name| {
        app.dispatch(Input::Stroke(name, Held::default(), false), show)
            .unwrap();
    };
    let track =
        |app: &Display<Playlist>| app.host.companion().audio.values().next().unwrap().clone();
    key(&mut app, "MediaPlay");
    let first = track(&app);
    app.host
        .audio_event(&first, AudioEvent::TimeUpdate(45.))
        .unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    click(&mut app, "queue-3");
    assert_eq!(track(&app).source, first.source);
    assert!(!track(&app).paused);
    assert_eq!(app.host.text("time").as_deref(), Some("0:45 / –:––"));
    assert!(app.host.find("queue-1").is_none());
    app.host.audio_event(&first, AudioEvent::Ended).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(track(&app).source, last);
    assert!(!track(&app).paused);
    key(&mut app, "MediaPause");
    click(&mut app, "queue-0");
    assert_eq!(track(&app).source, last);
    assert!(track(&app).paused);
    key(&mut app, "MediaTrackNext");
    assert_eq!(track(&app).source, first.source);
    key(&mut app, "MediaTrackPrevious");
    assert_eq!(track(&app).source, last);
    click(&mut app, "restore-order");
    assert!(app.host.find("restore-order").is_none());
    assert_eq!(track(&app).source, last);
    assert!(track(&app).paused);
    key(&mut app, "MediaTrackPrevious");
    assert_eq!(app.host.title(), Some("Outro — Player"));
}

#[test]
fn hourly_seeded_media_keys_and_auto_advance_reveal_the_playing_row() {
    let root = tempfile::tempdir().unwrap();
    let paths: Vec<_> = (0..32)
        .map(|n| {
            let path = root.path().join(format!("Part {n}.wav"));
            std::fs::write(&path, [0; 8]).unwrap();
            path
        })
        .collect();
    let mut app = Display::with_calls(
        plan().unwrap(),
        Playlist::open(&paths).unwrap(),
        (640, 480),
        96,
        || {},
    )
    .unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    let key = |app: &mut Display<Playlist>, name| {
        app.dispatch(Input::Stroke(name, Held::default(), false), show)
            .unwrap();
    };
    let current = |app: &Display<Playlist>, index, paused| {
        assert_eq!(app.host.text("title"), Some(format!("Part {index}")));
        let node = app
            .host
            .find(&format!("play-{index}"))
            .expect("current track mounted");
        assert!(
            app.host.presented().unwrap().controls.iter().any(|c| {
                c.node == node && c.rect.y >= c.clip.y && c.rect.y + c.rect.h <= c.clip.y + c.clip.h
            }),
            "track {index} outside viewport"
        );
        let track = app.host.companion().audio.values().next().unwrap().clone();
        assert_eq!(track.paused, paused);
        track
    };
    current(&app, 0, true);
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    click(&mut app, "move-0");
    let down = (1..32).map(|i| ("ArrowDown", i));
    let up = (0..31).rev().map(|i| ("ArrowUp", i));
    for (key, index) in down.chain(up) {
        app.dispatch(Input::Stroke(key, ctrl, false), show).unwrap();
        let grip = app
            .host
            .find(&format!("move-{index}"))
            .expect("grip on moved row");
        assert_eq!(app.host.focus(), Some(grip), "move to {index}");
        assert!(
            app.host
                .presented()
                .unwrap()
                .controls
                .iter()
                .any(|c| { c.node == grip && c.rect.intersect(c.clip) == c.rect }),
            "grip outside viewport at {index}"
        );
        assert_eq!(app.host.title(), Some("Part 0 — Player"));
    }
    app.dispatch(Input::Stroke("ArrowLeft", ctrl, false), show)
        .unwrap();
    current(&app, 31, true);
    key(&mut app, "MediaTrackNext");
    current(&app, 0, true);
    for _ in 0..2 {
        key(&mut app, "MediaPlay");
        current(&app, 0, false);
    }
    for _ in 0..2 {
        key(&mut app, "MediaPause");
        current(&app, 0, true);
    }
    key(&mut app, "MediaPlayPause");
    let mut track = current(&app, 0, false);
    for index in 1..32 {
        app.host.audio_event(&track, AudioEvent::Ended).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
        track = current(&app, index, false);
    }
    key(&mut app, "MediaTrackPrevious");
    current(&app, 30, false);
    key(&mut app, "MediaPlayPause");
    current(&app, 30, true);
}

#[cfg(windows)]
mod stream;
