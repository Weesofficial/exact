//! Arguments and input to a mounted surface and messages from it, by a session (LLP 1009).
use exact_apple_world::{surface, AppleWindow, Sides, WorldRow, WorldSession};
use exact_game_host::ViewFacts;
use exact_gpu_surface::{
    Arg, Args, Cx, Font, Glyphs, Gpu, Input, Modifiers, Next, Phase, Pipeline, Pointer, Refusal,
    Rows, Surface, View, Wheel,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Sends each size that it hears, and ends at 0.
struct Echo;
impl Surface for Echo {
    const ARGS: &'static [Arg] = &[Arg::number("size")];
    const PIPELINES: &'static [Pipeline] = &[];
    fn new(_cx: &mut Cx) -> Result<Self, Refusal> {
        Ok(Self)
    }
    fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        Ok(())
    }
    fn args(&mut self, args: &Args, cx: &mut Cx) -> Result<(), Refusal> {
        let size = args.number("size")?;
        cx.send(size.to_string())?;
        match size {
            0.0 => Err("no room".into()),
            _ => Ok(()),
        }
    }
    fn draw(&mut self, view: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        if view.read {
            gpu.describe(Rows {
                text: "📁abc".into(),
                selected: Some(4..7),
                height: 10.0,
                top: -1.5,
            });
        }
        Ok(Next::Rest)
    }
}

const ROW: WorldRow = WorldRow {
    surface: "echo",
    make: |_args, _kept, _at, sides| surface::make::<Echo>("echo", sides),
    saves: false,
};

/// Keeps the frame thread of an [`Ear`] busy.
static BUSY: Mutex<()> = Mutex::new(());

/// Sends what it hears.
struct Ear;
impl Surface for Ear {
    const PIPELINES: &'static [Pipeline] = &[];
    fn new(_cx: &mut Cx) -> Result<Self, Refusal> {
        Ok(Self)
    }
    fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        Ok(())
    }
    fn input(&mut self, input: Input<'_>, cx: &mut Cx) {
        let heard = match input {
            Input::Pointer(p) if p.kind != exact_gpu_surface::PointerKind::Unknown => {
                format!("{:?} {:?}", p.phase, p.kind)
            }
            Input::Pointer(pointer) => format!("{:?}", pointer.phase),
            Input::Wheel(w) if w.modifiers.control => "zoom".into(),
            Input::Wheel(wheel) => format!("wheel {}", wheel.delta[1]),
            Input::Key(key) if !key.key.is_empty() => format!(
                "{} {} {:?} {:?} {} {}",
                key.code,
                key.key,
                key.text(),
                key.modifiers,
                key.down,
                key.repeat
            ),
            Input::Edit(edit) => {
                cx.waker().set_text_cursor([20., 40.], 18.);
                format!("{edit:?}")
            }
            Input::Key(key) => key.code.into(),
            _ => "busy".into(),
        };
        cx.send(heard).unwrap();
        if matches!(input, Input::Message(_)) {
            drop(BUSY.lock());
        }
    }
    fn draw(&mut self, _view: &View, _gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        Ok(Next::Rest)
    }
}

const EAR: WorldRow = WorldRow {
    surface: "ear",
    make: |_args, _kept, _at, sides| surface::make::<Ear>("ear", sides),
    saves: false,
};

/// Sends the pixels of an "a" in the app's font.
#[cfg(target_vendor = "apple")]
struct Letter;
#[cfg(target_vendor = "apple")]
impl Surface for Letter {
    const PIPELINES: &'static [Pipeline] = &[];
    fn new(cx: &mut Cx) -> Result<Self, Refusal> {
        let font = Font {
            family: "Term",
            weight: 400,
            italic: false,
            size: 16.0,
        };
        let drawn = cx.glyphs().rasterize("a", &font);
        cx.send(format!("{drawn:?}"))?;
        Ok(Self)
    }
    fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        Ok(())
    }
    fn draw(&mut self, _view: &View, _gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        Ok(Next::Rest)
    }
}

#[cfg(target_vendor = "apple")]
#[test]
fn a_surface_draws_in_the_font_that_the_app_declares() {
    fn row<const DECLARED: bool>() -> String {
        const FACES: &[surface::Face] = &[surface::Face {
            family: "Term",
            source: concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../layout/corpus/data/flow-square.ttf"
            ),
            weights: [400; 2],
            italic: false,
        }];
        let session = mounted(&WorldRow {
            surface: "letter",
            make: |_args, _kept, _at, mut sides| {
                sides.fonts = if DECLARED { FACES } else { &[] };
                surface::make::<Letter>("letter", sides)
            },
            saves: false,
        });
        wait("letter", || session.take_message())
    }
    let mut own = exact_game_os_text::SystemGlyphs::new(&[]);
    let font = Font {
        family: "system-ui",
        weight: 400,
        italic: false,
        size: 16.0,
    };
    let system = format!("{:?}", own.rasterize("a", &font));
    assert_eq!(row::<false>(), system);
    assert_ne!(row::<true>(), system);
}

fn mounted(row: &WorldRow) -> WorldSession {
    let facts = ViewFacts {
        points: [8.0; 2],
        scale: 1.0,
        safe: [0.0; 4],
    };
    let sides = Sides::new(Arc::new(|| {}));
    WorldSession::start_row_with(row, AppleWindow::Headless, facts, sides, None).unwrap()
}
/// Passes `size` as an engine writes it.
fn pass(session: &WorldSession, size: f64) {
    let mut bytes = vec![];
    for field in [&b"size"[..], b"number", &size.to_le_bytes()] {
        bytes.extend((field.len() as u32).to_le_bytes());
        bytes.extend(field);
    }
    session.set_args(&bytes);
}
/// Turns the wheel by `y` points.
fn roll(session: &WorldSession, y: f32) {
    session.gesture(Input::Wheel(Wheel {
        at: [1.0; 2],
        delta: [0.0, y],
        precise: true,
        phase: None,
        momentum: false,
        modifiers: Modifiers::default(),
    }));
}
fn wait<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(found) = found() {
            return found;
        }
        assert!(Instant::now() < end, "no {what} in 10 s");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn arguments_that_did_not_change_are_not_passed_again() {
    let session = mounted(&ROW);
    for (size, sent) in [(1.0, "1"), (2.0, "2")] {
        pass(&session, size);
        assert_eq!(wait("message", || session.take_message()), sent);
        pass(&session, size);
    }
    assert_eq!(session.refusal(), None);
}

#[test]
fn two_surfaces_of_one_name_are_apart() {
    let [first, second] = [mounted(&ROW), mounted(&ROW)];
    pass(&first, 1.0);
    pass(&second, 2.0);
    assert_eq!(wait("message", || first.take_message()), "1");
    assert_eq!(wait("message", || second.take_message()), "2");
    drop(first);
    pass(&second, 3.0);
    assert_eq!(wait("message", || second.take_message()), "3");
}

#[test]
fn a_surface_ends_after_its_last_message_is_taken() {
    let session = mounted(&ROW);
    pass(&session, 0.0);
    assert_eq!(wait("refusal", || session.refusal()).0, "no room");
    assert!(!session.ended());
    assert_eq!(session.take_message().as_deref(), Some("0"));
    wait("end", || session.ended().then_some(()));
}

#[test]
fn a_wheel_step_wakes_a_surface_at_rest() {
    let session = mounted(&EAR);
    for y in ["1", "2", "3"] {
        roll(&session, y.parse().unwrap());
        let heard = wait("message", || session.take_message());
        assert_eq!(heard, format!("wheel {y}"));
    }
}

#[test]
fn a_busy_surface_hears_one_wheel_step_and_the_end_of_a_touch() {
    let session = mounted(&EAR);
    let held = BUSY.lock().unwrap();
    wait("ready mount", || session.post_message("hold").ok());
    let next = || wait("message", || session.take_message());
    assert_eq!(next(), "busy");
    for _ in 0..200 {
        roll(&session, 2.0);
    }
    let point = |phase| session.point(Pointer::new(phase, [1.0; 2]), 0.0);
    assert!(session.action("KeyA", true, 0.0) && point(Phase::Down));
    let moves = (0..200).filter(|_| point(Phase::Move)).count();
    assert!((1..200).contains(&moves), "{moves} moves found room");
    assert!(session.action("KeyA", false, 0.0) && point(Phase::Cancel));
    drop(held);
    assert_eq!([next(), next(), next()], ["wheel 400", "KeyA", "Down"]);
    for _ in 0..moves {
        assert_eq!(next(), "Move");
    }
    assert_eq!([next(), next()], ["KeyA", "Cancel"]);
}

#[test]
fn a_reader_wakes_a_surface_at_rest() {
    let session = mounted(&ROW);
    pass(&session, 1.0);
    wait("arguments", || session.take_message());
    assert!(session.take_description().is_none());
    session.read(true);
    let rows = wait("rows", || session.take_description());
    assert_eq!(rows.text, "📁abc");
    assert_eq!(rows.selected, Some(4..7));
    assert_eq!((rows.height, rows.top), (10.0, -1.5));
}

#[test]
fn a_canvas_hears_text_and_shortcuts() {
    use exact_apple_world::ffi::*;
    // SAFETY: This mount has no layer or callbacks. All buffers live through the call.
    let handle = unsafe {
        mount_in(
            &[EAR],
            Some("ear"),
            None,
            std::ptr::null_mut(),
            [8; 2],
            1.,
            0,
            None,
            None,
        )
    };
    let next = || {
        let mut bytes = vec![0; 65536];
        let mut len = 0;
        wait("input", || unsafe {
            exact_world_take_message(handle, bytes.as_mut_ptr(), bytes.len(), &mut len)
                .then(|| String::from_utf8(bytes[..len].to_vec()).unwrap())
        })
    };
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let control = Modifiers {
        control: true,
        ..Default::default()
    };
    let option = Modifiers {
        alt: true,
        ..Default::default()
    };
    let command = Modifiers {
        meta: true,
        ..Default::default()
    };
    let none = Modifiers::default();
    for (code, usage, flags, chars, plain, key, typed, held) in [
        (c"Digit1", 30, 1, c"!", c"1", "!", Some("!"), shift),
        (c"KeyE", 8, 4, c"", c"e", "Dead", None, option),
        (c"KeyC", 6, 2, c"\x03", c"c", "c", None, control),
        (c"KeyE", 8, 0, c"é", c"e", "é", Some("é"), none),
        (c"KeyO", 18, 4, c"ø", c"o", "ø", Some("ø"), none),
        (c"KeyC", 6, 8, c"c", c"c", "c", None, command),
        (c"Tab", 43, 1, c"\x19", c"\t", "Tab", None, shift),
        (c"CapsLock", 0x39, 0, c"", c"", "CapsLock", None, none),
        (c"F1", 0x3a, 0, c"\u{f704}", c"", "F1", None, none),
        (c"F12", 0x45, 0, c"", c"", "F12", None, none),
        (c"F13", 0x68, 0, c"", c"", "F13", None, none),
        (c"F20", 0x6f, 0, c"", c"", "F20", None, none),
        (c"Insert", 0x49, 0, c"\u{f727}", c"", "Insert", None, none),
        (c"Home", 0x4a, 0, c"\u{f729}", c"", "Home", None, none),
        (c"PageUp", 0x4b, 0, c"", c"", "PageUp", None, none),
        (c"Delete", 0x4c, 0, c"\x7f", c"", "Delete", None, none),
        (c"End", 0x4d, 0, c"", c"", "End", None, none),
        (c"PageDown", 0x4e, 0, c"", c"", "PageDown", None, none),
        (c"NumLock", 0x53, 0, c"", c"", "Clear", None, none),
        (c"NumpadEnter", 0x58, 0, c"\r", c"", "Enter", None, none),
        (c"NumpadAdd", 0x57, 0, c"+", c"+", "+", Some("+"), none),
        (c"Numpad0", 0x62, 0, c"0", c"0", "0", Some("0"), none),
        (c"NumpadDecimal", 0x63, 0, c",", c",", ",", Some(","), none),
        (c"KeyA", 4, 0, c"\u{f700}", c"a", "Unidentified", None, none),
        (c"KeyK", 14, 5, c"", c"K", "", Some(""), shift),
        (
            c"Digit1",
            30,
            5,
            c"!",
            c"!",
            "!",
            None,
            Modifiers { alt: true, ..shift },
        ),
        (c"Digit1", 30, 5, c"⁄", c"!", "⁄", Some("⁄"), shift),
        (c"KeyE", 8, 4, c"", c"e", "Dead", None, option),
        (c"KeyE", 8, 0, c"é", c"e", "é", Some("é"), none),
        (c"IntlHash", 0x32, 0, c"#", c"#", "#", Some("#"), none),
        (c"F21", 0x70, 0, c"", c"", "F21", None, none),
        (c"F24", 0x73, 0, c"", c"", "F24", None, none),
        (
            c"Space",
            44,
            4,
            c"\u{a0}",
            c" ",
            "\u{a0}",
            Some("\u{a0}"),
            none,
        ),
        (c"Space", 44, 4, c" ", c" ", " ", None, option),
        (c"KeyA", 4, 2, c"", c"", "Unidentified", None, control),
        (c"KeyA", 4, 0, c"\x1f", c"", "Unidentified", None, none),
        (c"AltLeft", 226, 4, c"", c"", "Alt", None, option),
    ] {
        for (name, hid) in [(code, 0), (c"", usage)] {
            for (down, repeat) in [(true, false), (true, true), (false, false)] {
                assert!(unsafe {
                    exact_world_surface_key(
                        handle,
                        name.as_ptr(),
                        hid,
                        down,
                        flags,
                        chars.as_ptr(),
                        plain.as_ptr(),
                    )
                });
                let typed = if down { typed } else { None };
                let code = code.to_str().unwrap();
                assert_eq!(
                    next(),
                    format!("{code} {key} {typed:?} {held:?} {down} {repeat}")
                );
            }
        }
    }
    let press = |down| unsafe {
        exact_world_surface_key(
            handle,
            c"KeyA".as_ptr(),
            0,
            down,
            0,
            c"a".as_ptr(),
            c"a".as_ptr(),
        )
    };
    let text = |s: &str, start, end| unsafe {
        exact_world_surface_text(handle, s.as_ptr(), s.len(), start, end)
    };
    assert!(!press(false));
    assert!(text("あ🦀", 0, 3));
    assert!(text("に𐐀ん", 1, 3));
    assert!(press(true));
    assert!(text("日本", 0, 0));
    assert!(press(false));
    assert!(unsafe { exact_world_surface_delete(handle, false) });
    assert!(unsafe { exact_world_surface_delete(handle, true) });
    assert!(text("", 0, 0));
    assert_eq!(next(), r#"Compose { text: "あ🦀", marked: [0, 3] }"#);
    assert_eq!(next(), r#"Compose { text: "に𐐀ん", marked: [1, 3] }"#);
    assert!(!text("あ", 0, 2));
    assert!(!text("あ", 1, 0));
    assert_eq!(next(), format!("KeyA a Some(\"a\") {none:?} true false"));
    assert_eq!(next(), r#"Commit("日本")"#);
    assert_eq!(next(), format!("KeyA a None {none:?} false false"));
    for (before, after) in [(1, 0), (0, 1)] {
        assert_eq!(
            next(),
            format!("Delete {{ before: {before}, after: {after}, code_points: true }}")
        );
    }
    assert_eq!(next(), r#"Commit("")"#);
    assert!(!text(&"x".repeat(65537), 0, 0));
    let mut cursor = [0.; 3];
    assert!(unsafe { exact_world_surface_cursor(handle, cursor.as_mut_ptr()) });
    assert_eq!(cursor, [20., 40., 18.]);
    for _ in 0..2 {
        assert!(press(true));
        assert_eq!(next(), format!("KeyA a Some(\"a\") {none:?} true false"));
        unsafe { exact_world_release_keys(handle) };
        assert!(!press(false));
        assert_eq!(next(), format!("KeyA a None {none:?} false false"));
    }
    unsafe { exact_world_wheel(handle, 255, false, false, 0., 0., 0., 1., 2) };
    assert_eq!(next(), "zoom");
    for (kind, name) in [(1, "Mouse"), (2, "Touch"), (3, "Pen")] {
        for (phase, step) in [(0, "Down"), (2, "Up")] {
            assert!(unsafe { exact_world_point(handle, phase, 0, kind, 0, 0, 0., 0., 0.) });
            assert_eq!(next(), format!("{step} {name}"));
        }
    }
    unsafe { exact_world_close(handle) };
}

#[test]
fn a_release_after_focus_loss_or_hiding_passes_on() {
    use exact_apple_world::ffi::*;
    for loss in ["focus", "hide", "suspend"] {
        // SAFETY: The headless mount and the strings live through each call.
        unsafe {
            let handle = mount_in(
                &[EAR],
                Some("ear"),
                None,
                std::ptr::null_mut(),
                [8; 2],
                1.,
                0,
                None,
                None,
            );
            let key = |down| {
                exact_world_surface_key(
                    handle,
                    c"KeyA".as_ptr(),
                    0,
                    down,
                    0,
                    c"a".as_ptr(),
                    c"a".as_ptr(),
                )
            };
            wait("ready", || {
                exact_world_gamepad_ready(handle, &mut false).then_some(())
            });
            assert!(key(true));
            match loss {
                "focus" => assert!(exact_world_set_focus(handle, false)),
                "hide" => exact_world_set_visible(handle, false),
                _ => exact_world_set_suspended(handle, true),
            }
            let consumed = key(false);
            exact_world_close(handle);
            assert!(!consumed, "{loss}");
        }
    }
}
