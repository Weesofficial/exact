//! An app drawn into another program's picture (LLP 1231 D2).
use exact_linux::frames::{Frame, Frames, Held, Plan, Rect, Size, Surroundings, Value};
use exact_linux::{Answer, Calls, Host, Picture};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

const STEP: Duration = Duration::from_millis(20);

fn compile(source: &str) -> Plan {
    contract::compile(source).unwrap_or_else(|e| panic!("{e}"))
}

const SMALL: Size = Size {
    width: 64,
    height: 48,
    scale: 1.,
};

fn sized(source: &str, width: u32, height: u32, scale: f32) -> Result<Frames, String> {
    let size = Size {
        width,
        height,
        scale,
    };
    Frames::open(compile(source), size)
}

fn open(source: &str) -> Frames {
    Frames::open(compile(source), SMALL).unwrap()
}

/// Blue, green, red and alpha.
fn pixel(frame: &Frame<'_>, x: usize, y: usize) -> [u8; 4] {
    let at = y * frame.stride + x * 4;
    frame.pixels[at..at + 4].try_into().unwrap()
}

fn area(x: i32, y: i32, w: i32, h: i32) -> Option<Rect> {
    Some(Rect::snap(x as f32, y as f32, w as f32, h as f32))
}

#[test]
fn seeded_clear_root_keeps_the_alpha_that_the_app_declares() {
    let mut frames = open(
        r##"component App
  view
    box width=20 height=10 background-color="#ff800080" translate="2px 50%"
"##,
    );
    let frame = frames.frame();
    assert_eq!((frame.width, frame.height, frame.stride), (64, 48, 256));
    assert_eq!(frame.damage, area(0, 0, 64, 48));
    // Each colour is stored times its alpha of 128.
    assert_eq!(pixel(&frame, 5, 5), [0, 64, 128, 128]);
    assert_eq!([pixel(&frame, 1, 5), pixel(&frame, 2, 4)], [[0; 4]; 2]);
    assert_eq!(pixel(&frame, 63, 47), [0; 4]);
    let text = |ink: &str| {
        format!("component App\n  view\n    text \"MMMM\" font-size=20 color=\"{ink}\"\n")
    };
    let mut labels = [text("white"), text("#ffffff80")].map(|source| open(&source));
    for (label, most) in labels.iter_mut().zip([255, 128]) {
        let frame = label.frame();
        let pixels = frame.pixels.chunks(4);
        // White ink stored times its coverage has four equal bytes.
        let odd = pixels.clone().find(|p| *p != [p[3]; 4]);
        assert_eq!(odd, None, "ink of {most}");
        assert_eq!(pixels.map(|p| p[3]).max(), Some(most));
    }
}

#[test]
fn seeded_round_corners_are_smooth_over_any_picture() {
    let view = |inside: &str| format!("component App\n  view\n{inside}");
    let plain = r#"    box width=40 height=40 border-radius=20 background-color="white"
"#;
    let clipped = r#"    box width=40 height=40 border-radius=20 overflow="hidden"
      box width=60 height=60 background-color="white"
"#;
    let mut shown = Vec::new();
    for source in [plain, clipped] {
        let mut frames = open(&view(source));
        let frame = frames.frame();
        // Laid over black and over white, the white disc has the same edge.
        let over = |x, y, under: u32| {
            let [ink, _, _, alpha] = pixel(&frame, x, y).map(u32::from);
            ink + under * (255 - alpha) / 255
        };
        for (x, y) in [(0, 0), (39, 0), (0, 39), (39, 39), (4, 4)] {
            assert_eq!([over(x, y, 0), over(x, y, 255)], [0, 255], "{x}, {y}");
        }
        assert_eq!([over(20, 20, 0), over(20, 20, 255)], [255, 255]);
        let mut area = 0.;
        let mut partial = 0;
        for (x, y) in (0..40).flat_map(|y| (0..40).map(move |x| (x, y))) {
            let [b, g, r, a] = pixel(&frame, x, y);
            assert_eq!([b, g, r], [a; 3], "{x}, {y}");
            assert_eq!(pixel(&frame, 39 - x, y), [a; 4], "{x}, {y}");
            assert_eq!(pixel(&frame, x, 39 - y), [a; 4], "{x}, {y}");
            assert_eq!(over(x, y, 255), 255, "{x}, {y}");
            let far = (x as f64 - 19.5).hypot(y as f64 - 19.5);
            assert!(a == 255 || far > 19.2, "{x}, {y} is inside with {a}");
            assert!(a == 0 || far < 20.8, "{x}, {y} is outside with {a}");
            partial += usize::from(!matches!(a, 0 | 255));
            area += f64::from(a) / 255.;
        }
        assert!(partial > 80, "{partial} partly covered pixels");
        assert!((area - 400. * std::f64::consts::PI).abs() < 1., "{area}");
        shown.push(frame.pixels.to_vec());
    }
    assert!(shown[0] == shown[1], "a clip and a box differ");
    // A turned disc is as large, and a clip in the turned box cuts as smoothly.
    for turned in [plain, clipped] {
        let turned = turned.replacen("width=40", "rotate=\"30deg\" width=40", 1);
        let mut frames = open(&view(&turned));
        let frame = frames.frame();
        assert_eq!(
            [pixel(&frame, 3, 3), pixel(&frame, 20, 20)],
            [[0; 4], [255; 4]]
        );
        let words = frame.pixels.chunks(4);
        assert!(
            words.clone().all(|p| p == [p[3]; 4]),
            "an edge has a colour"
        );
        let area = words.map(|p| f64::from(p[3]) / 255.).sum::<f64>();
        assert!((area - 400. * std::f64::consts::PI).abs() < 4., "{area}");
    }
    // The ground stays inside the border, and the border's two edges are smooth.
    let mut ring = open(&view(
        r##"    box width=40 height=40 border-radius=20 border="4px solid #0000ff" background-color="#ff0000"
"##,
    ));
    let frame = ring.frame();
    let diagonal: Vec<_> = (0..20).map(|i| pixel(&frame, i, i)).collect();
    let outer = diagonal.iter().filter(|p| !matches!(p[3], 0 | 255));
    let outer: Vec<_> = outer.collect();
    assert!(
        !outer.is_empty() && outer.iter().all(|p| p[2] == 0),
        "{diagonal:?}"
    );
    let mixed = |p: &&[u8; 4]| p[0] > 0 && p[2] > 0;
    assert!(
        diagonal.iter().any(|p| mixed(&p) && p[3] == 255),
        "{diagonal:?}"
    );
    assert_eq!(
        [pixel(&frame, 20, 1), pixel(&frame, 20, 20)],
        [[255, 0, 0, 255], [0, 0, 255, 255]]
    );
    // Where a border thins out into a corner, it covers an eighth of a pixel that the box half fills.
    let mut side = open(&view(
        r##"    box width=40 height=40 border-radius=8 border-left="1px solid #0000ff" background-color="#ff0000"
"##,
    ));
    let blue = pixel(&side.frame(), 5, 0)[0];
    assert!((25..45).contains(&blue), "{blue}");
    // The left border ends at its corner, also where a wide right one leaves the row no ground.
    // There the border covers each pixel once, so it stays half clear.
    let mut sides = open(&view(
        r##"    box width=3 height=11 border-radius=16 border="2px solid #0000ff80" border-top-width=3 border-right="8px solid #00ff0080"
"##,
    ));
    let frame = sides.frame();
    assert_eq!(
        [pixel(&frame, 1, 8), pixel(&frame, 5, 3)],
        [[128, 0, 0, 128], [0, 128, 0, 128]]
    );
    let most = frame.pixels.chunks(4).map(|p| p[3]).max();
    assert_eq!(most, Some(128));
    // The white ground of a button does not show around its black border.
    let mut button = open(
        r#"component App
  state n = 0
  action add
    n = n + 1
  view
    button "a" press=add width=40 height=30
"#,
    );
    let frame = button.frame();
    let rim = [(0, 0), (1, 0), (0, 1), (38, 29)].map(|(x, y)| pixel(&frame, x, y));
    assert!(
        rim.iter()
            .all(|p| p[..3] == [0; 3] && !matches!(p[3], 0 | 255)),
        "{rim:?}"
    );
}

const TIMED: &str = r#"component App
  state ticks = 0
  task tick mount
    every(250, step)
  action step
    ticks = ticks + 1
  view
    box width="100%" height="100%" background-color="white"
      box width=(ticks * 8) height=10 background-color="blue"
"#;

const MOVING: &str = r##"keyframes slide:
  from translate="0px 0px"
  to translate="40px 0px"
component App
  state shown = false
  task start mount
    after(200, show)
  action show
    shown = true
  view
    column
      box width=20 height=10 background-color="red" opacity=(shown ? 0.5 : 1) transition="opacity 1600ms linear"
      box width=10 height=10 background-color=(shown ? "#0000ff" : "#00ff00") transition="background-color 800ms linear"
      box width=10 height=10 background-color="black" animation="slide 2s linear infinite"
"##;

/// The pixels after `steps` steps of this length.
fn after(source: &str, step: Duration, steps: u32) -> Vec<u8> {
    let mut frames = open(source);
    for _ in 0..steps {
        frames.advance(step).unwrap();
    }
    frames.frame().pixels.to_vec()
}

#[test]
fn seeded_steps_give_the_frame_that_a_window_shows_at_that_time() {
    // Drive a session as the window's loop does: sleep to each deadline and wake it there.
    let mut window = Host::boot(compile(TIMED), "/", (), (), (64, 48)).unwrap();
    let clock = Rc::new(Cell::new(0.));
    let read = clock.clone();
    window.lend_clock(Box::new(move || read.get())).unwrap();
    window.frame().unwrap();
    while let Some(due) = window.deadline().filter(|&due| due <= 1000.) {
        clock.set(due);
        window.wake(due).unwrap();
        window.frame().unwrap();
    }
    let shown: Vec<u8> = (window.presented().unwrap().frame.pixels.iter())
        .flat_map(|word| word.to_le_bytes())
        .collect();
    let stepped = after(TIMED, STEP, 50);
    assert_eq!(
        &stepped[31 * 4..][..8],
        [255, 0, 0, 255, 255, 255, 255, 255]
    );
    assert!(stepped == shown, "the frame differs from the window's");
    // 2.03 seconds times 1000 is just below 2030 in binary.
    let late = TIMED.replace("every(250", "every(2030");
    let due = after(&late, Duration::from_millis(2030), 1);
    assert_eq!(due[..4], [255, 0, 0, 255]);
}

#[test]
fn seeded_motion_follows_the_steps_and_repeats_to_the_byte() {
    let stepped = after(MOVING, STEP, 50);
    assert!(stepped == after(MOVING, STEP, 50), "a second run differs");
    assert!(
        stepped == after(MOVING, STEP * 50, 1),
        "one long step differs"
    );
    let at = |x: usize, y: usize| &stepped[(y * 64 + x) * 4..][..4];
    // At one second the fade is halfway from 1 to 0.5, and the slide halfway along 40.
    assert_eq!(at(5, 5), [0, 0, 191, 191]);
    assert_eq!(at(5, 15), [255, 0, 0, 255]);
    // The colour is halfway from green to blue at 600 ms.
    let halfway = after(MOVING, STEP, 30);
    assert_eq!(halfway[(15 * 64 + 5) * 4..][..4], [127, 128, 0, 255]);
    assert_eq!([at(19, 25), at(20, 25)], [[0; 4], [0, 0, 0, 255]]);
    assert_eq!([at(29, 25), at(30, 25)], [[0, 0, 0, 255], [0; 4]]);
}

#[test]
fn seeded_keyframes_take_the_colour_scheme_of_their_node() {
    let source = r##"keyframes glow:
  from background-color="light-dark(#ff0000, #0000ff)"
  to background-color="light-dark(#ff0000, #0000ff)"
component App
  view
    column
      box width=10 height=10 color-scheme="dark" background-color="light-dark(#ff0000, #0000ff)"
      box width=10 height=10 color-scheme="dark" animation="glow 1s infinite"
      box width=10 height=10 animation="glow 1s infinite"
"##;
    let mut frames = open(source);
    frames.advance(STEP).unwrap();
    let frame = frames.frame();
    let [blue, red] = [[255, 0, 0, 255], [0, 0, 255, 255]];
    assert_eq!([5, 15, 25].map(|y| pixel(&frame, 5, y)), [blue, blue, red]);
}

#[test]
fn seeded_hidden_box_starts_its_motion_when_it_is_shown() {
    let source = r#"keyframes appear:
  from opacity=0
  to opacity=1
component App
  state shown = false
  action toggle
    shown = !shown
  view
    column display=(shown ? "flex" : "none")
      box width=10 height=10 background-color="black" animation="appear 1s linear both"
      box width=10 height=10 background-color="black" opacity=(shown ? 1 : 0) transition="opacity 1s linear"
"#;
    let mut frames = open(source);
    // The second time, the boxes have been shown before.
    for _ in 0..2 {
        frames.advance(STEP * 30).unwrap();
        frames.act("toggle", &[]).unwrap();
        let alphas = |frame: Frame<'_>| [5, 15].map(|y| pixel(&frame, 5, y)[3]);
        // A box that was not displayed has no earlier opacity to change from.
        assert_eq!(alphas(frames.frame()), [0, 255]);
        frames.advance(STEP * 25).unwrap();
        assert_eq!(alphas(frames.frame()), [128, 255]);
        frames.act("toggle", &[]).unwrap();
        assert_eq!(alphas(frames.frame()), [0, 0]);
    }
}

/// These minutes after the start of 1970, in a zone two hours east of UTC.
fn at_minute(minutes: u64) -> Surroundings {
    Surroundings {
        time: SystemTime::UNIX_EPOCH + Duration::from_secs(minutes * 60),
        utc_offset: 120,
        time_zone: "Africa/Cairo".into(),
        ..Default::default()
    }
}

#[test]
fn seeded_time_and_scheme_change_while_the_clock_stands() {
    let clock = |label: &str| {
        format!(
            r##"component App
  state now = 0
  resource time = exactTime()
  task tick mount
    every(60000, step)
  action step
    now = performanceNow()
  view
    column background-color="light-dark(#ffffff, #000000)" width="100%" height="100%"
      text {label} font-size=20 color="light-dark(#000000, #ffffff)"
"##
        )
    };
    let shown = |label: &str, around: &Surroundings| {
        let source = clock(&format!("\"{label}\""));
        let mut frames = Frames::open_in(compile(&source), (), (), SMALL, around).unwrap();
        frames.frame().pixels.to_vec()
    };
    let source = clock("formatTime(time.epochAtZero + now, time.timeZone, \"short\")");
    let mut around = at_minute(61);
    let mut frames = Frames::open_in(compile(&source), (), (), SMALL, &around).unwrap();
    assert!(frames.frame().pixels == shown("3:01 AM", &around));
    // The app's own minute passes.
    frames.advance(Duration::from_secs(60)).unwrap();
    assert!(frames.frame().pixels == shown("3:02 AM", &around));
    around = at_minute(125);
    frames.surround(&around).unwrap();
    assert!(frames.frame().pixels == shown("4:05 AM", &around));
    around.dark = true;
    frames.surround(&around).unwrap();
    let frame = frames.frame();
    assert_eq!(pixel(&frame, 63, 47), [0, 0, 0, 255]);
    assert!(frame.pixels == shown("4:05 AM", &around));
    frames.surround(&around).unwrap();
    assert_eq!(frames.frame().damage, None);
}

#[test]
fn seeded_reduced_motion_shows_the_end_and_selects_the_other_transition() {
    let source = r##"keyframes pulse:
  from opacity=0
  to opacity=1
type Media = { prefersReducedMotion: bool }
component App
  state away = false
  resource media = exactViewport() as shape Media
  action toggle
    away = !away
  view
    column
      box width=10 height=10 background-color="black" translate=(away ? "40px 0px" : "0px 0px") transition=(media.prefersReducedMotion ? "none" : "translate 1s linear")
      box width=10 height=10 background-color="black" translate=(away ? "40px 0px" : "0px 0px") transition="translate 1s linear"
      box width=10 height=10 background-color="black" animation="pulse 1s linear infinite"
      box width=10 height=10 background-color="black" translate="4px" animation="pulse 2s linear both"
"##;
    let mut frames = open(source);
    let left = |frame: Frame<'_>| {
        [5, 15, 25, 35].map(|y| (0..64).find(|&x| pixel(&frame, x, y)[3] == 255))
    };
    frames.act("toggle", &[]).unwrap();
    frames.advance(STEP * 25).unwrap();
    assert_eq!(left(frames.frame()), [Some(20), Some(20), None, None]);
    let mut around = Surroundings {
        reduced_motion: true,
        ..Default::default()
    };
    frames.surround(&around).unwrap();
    // The endless animation leaves its box as it is styled.
    let ended = [Some(40), Some(40), Some(0), Some(4)];
    assert_eq!(left(frames.frame()), ended);
    frames.act("toggle", &[]).unwrap();
    assert_eq!(left(frames.frame())[..2], [Some(0), Some(0)]);
    let mut early = Frames::open_in(compile(source), (), (), SMALL, &around).unwrap();
    assert_eq!(left(early.frame()), [Some(0), Some(0), Some(0), Some(4)]);
    around.reduced_motion = false;
    frames.surround(&around).unwrap();
    frames.act("toggle", &[]).unwrap();
    frames.advance(STEP * 25).unwrap();
    assert_eq!(left(frames.frame())[..2], [Some(20), Some(20)]);
}

#[test]
fn seeded_calculated_translate_reads_the_frame_and_plays_only_the_apps_changes() {
    let mut frames = open(
        r##"component App
  state away = false
  state wide = false
  action toggle
    away = !away
  action widen
    wide = true
  view
    column align-items="flex-start"
      box width=10 height=10 background-color="black" translate=(away ? "calc(100vw - 100%)" : "0px") transition="translate 1s linear"
      box width=(wide ? 20 : 10) height=10 background-color="black" translate="min(100%, 25vw)" transition="translate 1s linear"
"##,
    );
    let left = |frame: Frame<'_>| [5, 15].map(|y| (0..64).find(|&x| pixel(&frame, x, y)[3] == 255));
    assert_eq!(left(frames.frame()), [Some(0), Some(10)]);
    frames.act("widen", &[]).unwrap();
    assert_eq!(left(frames.frame()), [Some(0), Some(16)]);
    frames.act("toggle", &[]).unwrap();
    frames.advance(STEP * 25).unwrap();
    assert_eq!(left(frames.frame()), [Some(27), Some(16)]);
    frames.advance(STEP * 30).unwrap();
    assert_eq!(left(frames.frame()), [Some(54), Some(16)]);
}

#[test]
fn seeded_refused_surroundings_are_reported_and_change_nothing() {
    // Layout refuses to scroll a reversed column.
    let mut around = Surroundings {
        dark: true,
        reduced_motion: true,
        ..at_minute(1)
    };
    let refused = |reverse: &str, wide: &str, why: &str| {
        let source = format!(
            r##"type Media = {{ prefersReducedMotion: bool }}
component App
  resource media = exactViewport() as shape Media
  resource time = exactTime()
  view
    column width=20 height=20 overflow-y="auto" flex-direction=`column${{{reverse} ? "-reverse" : ""}}`
      box width=({wide} ? 16 : 10) height=10 flex-shrink=0 background-color="light-dark(#ff0000, #0000ff)"
"##
        );
        let mut frames = open(&source);
        frames.frame();
        let error = frames.surround(&around).unwrap_err();
        assert!(error.contains(why), "{error}");
        frames.poll().unwrap();
        assert_eq!(frames.frame().damage, None);
        assert!(Frames::open_in(compile(&source), (), (), SMALL, &around).is_err());
        frames
    };
    let (motion, time) = ("media.prefersReducedMotion", "time.epochAtZero > 0");
    refused(time, motion, "time");
    let mut frames = refused(motion, time, "put the reversed");
    around.reduced_motion = false;
    frames.surround(&around).unwrap();
    assert_eq!(pixel(&frames.frame(), 15, 5), [255, 0, 0, 255]);
}

const COUNTER: &str = r#"component App
  state count = 0
  action add
    count = count + 1
  action set(n: number)
    count = n
  view
    column gap=4
      button press=add appearance="none" width=30 height=10 background-color="gray" testId="add"
        text "+"
      box width=(count * 8) height=10 background-color="blue"
"#;

#[test]
fn seeded_press_shows_in_the_next_frame_and_an_idle_step_reports_no_damage() {
    let mut frames = open(COUNTER);
    assert_eq!(frames.frame().damage, area(0, 0, 64, 48));
    frames.advance(STEP).unwrap();
    assert_eq!(frames.frame().damage, None);
    frames.press(5, 5).unwrap();
    let frame = frames.frame();
    assert_eq!(frame.damage, area(0, 14, 8, 10));
    assert_eq!(pixel(&frame, 4, 18), [255, 0, 0, 255]);
    // The damage of several steps is one rectangle.
    frames.press(5, 5).unwrap();
    frames.act("set", &[Value::Number(4.)]).unwrap();
    assert_eq!(frames.frame().damage, area(8, 14, 24, 10));
    frames.press(50, 40).unwrap();
    assert_eq!(frames.frame().damage, None);
    frames.key("Tab", Held::default()).unwrap();
    frames.key("Enter", Held::default()).unwrap();
    assert_eq!(pixel(&frames.frame(), 36, 18), [255, 0, 0, 255]);
}

#[test]
fn seeded_two_apps_in_one_program_share_no_state() {
    let mut one = open(COUNTER);
    let mut two = open(COUNTER);
    let mut timed = open(TIMED);
    let before = two.frame().pixels.to_vec();
    one.press(5, 5).unwrap();
    one.advance(STEP * 50).unwrap();
    two.advance(STEP).unwrap();
    assert!(one.frame().damage.is_some());
    let frame = two.frame();
    assert_eq!(frame.damage, None);
    assert!(frame.pixels == before);
    timed.advance(STEP).unwrap();
    assert_eq!(pixel(&timed.frame(), 0, 0), [255; 4]);
}

#[test]
fn seeded_scale_draws_and_presses_in_the_frames_own_pixels() {
    let mut frames = sized(COUNTER, 128, 96, 2.).unwrap();
    frames.frame();
    // Layout pixel 29 is the button's last. The next one is outside it.
    frames.press(60, 10).unwrap();
    assert_eq!(frames.frame().damage, None);
    frames.press(59, 19).unwrap();
    assert_eq!(frames.frame().damage, area(0, 28, 16, 20));
    for (width, scale) in [(0, 1.), (64, 0.), (64, f32::NAN), (64, 1000.)] {
        assert!(sized(COUNTER, width, 48, scale).is_err());
    }
}

/// Ten rows of 12 pixels in a port of 30, with one that can be pressed.
const ROWS: &str = r##"keyframes appear:
  from opacity=0
  to opacity=1
component App
  state picks = 0
  action pick
    picks = picks + 1
  action ask
    showModal("sure")
  view
    column
      box height=6 width=64
      column width=40 height=30 overflow-y="auto" border-radius=4
        box width=40 height=60 flex-shrink=0 background-color="white"
        button press=pick appearance="none" flex-shrink=0 width=40 height=12 background-color="red" aria-label="Pick"
        box width=40 height=48 flex-shrink=0 background-color="blue"
      box width=picks height=4 background-color="black"
      dialog id="sure" width=20 height=20 background-color="lime"
        column
          button press=pick appearance="none" width=20 height=10 background-color="yellow" aria-label="Pick here"
          button appearance="none" commandfor="sure" command="close" width=20 height=10 background-color="black" animation="appear 1s linear both" aria-label="Close"
"##;

#[test]
fn seeded_scrolled_row_is_drawn_and_pressed_where_it_shows() {
    let [white, red, blue] = [[255; 4], [0, 0, 255, 255], [255, 0, 0, 255]];
    let mut frames = open(ROWS);
    assert_eq!(pixel(&frames.frame(), 20, 30), white);
    // Outside the port, and without a move, nothing scrolls.
    frames.scroll(50, 20, 40.).unwrap();
    frames.scroll(20, 20, -9.).unwrap();
    assert_eq!(frames.frame().damage, None);
    frames.scroll(20, 20, 40.).unwrap();
    let frame = frames.frame();
    // The row is 60 into the content, so it now starts 20 below the top of the port.
    assert_eq!(
        [25, 26, 35].map(|y| pixel(&frame, 20, y)),
        [white, red, red]
    );
    // It would reach 38, two pixels past the end of the port.
    assert_eq!([36, 37].map(|y| pixel(&frame, 20, y)), [[0; 4]; 2]);
    assert_eq!(pixel(&frame, 0, 35), [0; 4]);
    for (y, picked) in [(37, 0), (25, 0), (30, 1)] {
        frames.press(20, y).unwrap();
        let shown = (0..3).filter(|&x| pixel(&frames.frame(), x, 37)[3] == 255);
        assert_eq!(shown.count(), picked, "a press at {y}");
    }
    frames.scroll(20, 20, 1e6).unwrap();
    assert_eq!(pixel(&frames.frame(), 20, 35), blue);
    // The end holds the last 30 of 120 pixels. From there, 40 back shows the row at 16.
    frames.scroll(20, 20, -40.).unwrap();
    let frame = frames.frame();
    assert_eq!(
        [15, 16, 27, 28].map(|y| pixel(&frame, 20, y)),
        [white, red, red, blue]
    );
    frames.scroll(20, 20, -1e6).unwrap();
    frames.scroll(20, 20, 40.).unwrap();
    assert_eq!(
        [25, 26].map(|y| pixel(&frames.frame(), 20, y)),
        [white, red]
    );
    // A `scroll` needs no overflow of its own.
    let native = ROWS.replace(
        "column width=40 height=30 overflow-y=\"auto\"",
        "scroll width=40 height=30",
    );
    let mut native = open(&native);
    native.scroll(20, 20, 40.).unwrap();
    assert_eq!(
        [25, 26].map(|y| pixel(&native.frame(), 20, y)),
        [white, red]
    );
    let mut dense = Frames::open(
        compile(ROWS),
        Size {
            width: 128,
            height: 96,
            scale: 2.,
        },
    )
    .unwrap();
    dense.scroll(40, 40, 80.).unwrap();
    assert_eq!([51, 52].map(|y| pixel(&dense.frame(), 40, y)), [white, red]);
}

#[test]
fn seeded_wrapped_alert_title_leaves_room_for_the_body() {
    let body_top = |title: &str| {
        let source = format!(
            r#"component App
  action ask
    showModal("sure")
  view
    column
      dialog id="sure" role="alertdialog" aria-label="{title}"
        text "Body" width=200 height=20 background-color="red"
        button commandfor="sure" command="close"
          text "Cancel"
"#
        );
        let mut frames = sized(&source, 360, 280, 1.).unwrap();
        frames.act("ask", &[]).unwrap();
        let frame = frames.frame();
        (0..280)
            .find(|&y| pixel(&frame, 100, y) == [0, 0, 255, 255])
            .unwrap()
    };
    let short = body_top("Discard changes?");
    let long =
        body_top("Discard all the changes you made to this document since it was last saved?");
    assert!(long > short, "body starts at {short} and {long}");
}

#[test]
fn seeded_dialog_takes_every_press_until_it_closes() {
    let mut frames = open(ROWS);
    frames.scroll(20, 20, 40.).unwrap();
    frames.advance(STEP * 100).unwrap();
    let picks = |frames: &mut Frames| {
        frames.key("Escape", Held::default()).unwrap();
        let frame = frames.frame();
        (0..8).filter(|&x| pixel(&frame, x, 37)[3] == 255).count()
    };
    // After a press, the button that the dialog focuses is not inverted.
    frames.press(60, 45).unwrap();
    frames.act("ask", &[]).unwrap();
    // The dialog is in the middle, 22 from the left and 14 from the top.
    let frame = frames.frame();
    assert_eq!(pixel(&frame, 30, 18), [0, 255, 255, 255]);
    // Its motion starts when it opens.
    assert_eq!(pixel(&frame, 30, 28), [0, 255, 0, 255]);
    // The page shows through a wash of black at 77 of 255.
    assert_eq!(pixel(&frame, 63, 47), [0, 0, 0, 77]);
    assert_eq!(pixel(&frame, 10, 30), [0, 0, 178, 255]);
    frames.press(10, 30).unwrap();
    frames.scroll(10, 30, -40.).unwrap();
    assert_eq!(frames.frame().damage, None);
    frames.press(30, 18).unwrap();
    assert_eq!(picks(&mut frames), 1);
    assert_eq!(pixel(&frames.frame(), 63, 47), [0; 4]);
    // The covered row takes a press again.
    frames.press(10, 30).unwrap();
    assert_eq!(picks(&mut frames), 2);
    frames.act("ask", &[]).unwrap();
    frames.press(30, 28).unwrap();
    assert_eq!(pixel(&frames.frame(), 63, 47), [0; 4]);
}

#[test]
fn seeded_closedby_decides_which_presses_and_keys_close_a_dialog() {
    for (rule, after_escape, after_press) in
        [("any", 0, 0), ("closerequest", 0, 77), ("none", 77, 77)]
    {
        let source = ROWS.replace("id=\"sure\"", &format!("id=\"sure\" closedby=\"{rule}\""));
        let mut frames = open(&source);
        // How dark the page is after each way to close the dialog.
        let mut veil = |close: fn(&mut Frames)| {
            frames.act("ask", &[]).unwrap();
            close(&mut frames);
            pixel(&frames.frame(), 63, 47)[3]
        };
        let escape = veil(|frames| frames.key("Escape", Held::default()).unwrap());
        assert_eq!(escape, after_escape, "Escape, {rule}");
        assert_eq!(
            veil(|frames| frames.press(30, 18).unwrap()),
            77,
            "inside, {rule}"
        );
        assert_eq!(
            veil(|frames| frames.press(5, 45).unwrap()),
            after_press,
            "outside, {rule}"
        );
    }
}

/// The alpha of the first pixels of a row.
fn alphas(frame: &Frame<'_>, y: usize, count: usize) -> Vec<u8> {
    (0..count).map(|x| pixel(frame, x, y)[3]).collect()
}

#[test]
fn seeded_half_step_covers_half_of_the_pixels_at_both_ends() {
    let box_at = |shift: &str| {
        format!("component App\n  view\n    box width=3 height=4 background-color=\"white\" translate=\"{shift}\"\n")
    };
    let row = |shift: &str| alphas(&open(&box_at(shift)).frame(), 1, 5);
    assert_eq!(row("0px 0px"), [255, 255, 255, 0, 0]);
    assert_eq!(row("0.5px 0px"), [128, 255, 255, 128, 0]);
    assert_eq!(row("1px 0px"), [0, 255, 255, 255, 0]);
    // A pixel of a dense frame is half a layout pixel.
    let mut dense = sized(&box_at("0.25px 0.5px"), 128, 96, 2.).unwrap();
    let frame = dense.frame();
    assert_eq!(alphas(&frame, 2, 8), [128, 255, 255, 255, 255, 255, 128, 0]);
    assert_eq!(alphas(&frame, 0, 8), [0; 8]);

    // A band that is wider than the frame goes by without a gap or a jump.
    let mut band = open(
        r##"keyframes go:
  from translate="0px 0px"
  to translate="-100px 0px"
component App
  view
    box width=40 height=8 overflow="hidden"
      row width=300 height=8 animation="go 1s linear both"
        box width=130 height=8 flex-shrink=0 background-color="white"
        box width=170 height=8 flex-shrink=0 background-color="red"
"##,
    );
    band.advance(STEP * 5).unwrap();
    assert_eq!(alphas(&band.frame(), 4, 42)[38..], [255, 255, 0, 0]);
    band.advance(STEP * 45).unwrap();
    // The two colours met at 130 and have moved by 100.
    let frame = band.frame();
    assert_eq!([29, 30].map(|x| pixel(&frame, x, 4)[0]), [255, 0]);
    let mut band = open(
        r##"component App
  view
    box width=40 height=8 overflow="hidden"
      row width=300 height=8 translate="-100.5px 0px"
        box width=130 height=8 flex-shrink=0 background-color="white"
        box width=170 height=8 flex-shrink=0 background-color="red"
"##,
    );
    let frame = band.frame();
    assert_eq!([28, 29, 30].map(|x| pixel(&frame, x, 4)[0]), [255, 128, 0]);
    assert_eq!(alphas(&frame, 4, 42)[38..], [255, 255, 0, 0]);
}

#[test]
fn seeded_pose_turns_and_scales_about_the_middle() {
    let posed = |pose: &str| {
        format!(
            r##"component App
  state picks = 0
  action pick
    picks = picks + 1
  view
    box width=64 height=48 position="relative"
      button press=pick appearance="none" position="absolute" left=22 top=19 width=20 height=10 background-color="white" aria-label="Pick" {pose}
      box position="absolute" left=0 top=0 width=picks height=1 background-color="black"
"##
        )
    };
    // The first and last pixels of the rows and columns in which something shows.
    let bounds = |frame: &Frame<'_>, least: u8| {
        let shows = |x: usize, y: usize| pixel(frame, x, y)[3] >= least;
        let across: Vec<_> = (0..64).filter(|&x| (1..48).any(|y| shows(x, y))).collect();
        let down: Vec<_> = (1..48).filter(|&y| (0..64).any(|x| shows(x, y))).collect();
        [
            across[0],
            across[across.len() - 1],
            down[0],
            down[down.len() - 1],
        ]
    };
    // 20 by 10 becomes 30 by 10, and stands on its end about (32, 24).
    let mut frames = open(&posed("rotate=\"90deg\" scale=\"1.5 1\""));
    let frame = frames.frame();
    assert_eq!(bounds(&frame, 1), [27, 36, 9, 38]);
    assert_eq!(pixel(&frame, 27, 9), [255; 4]);
    // A press counts where the box shows and not where layout put it.
    for (x, y, picked) in [(24, 24, 0), (32, 10, 1), (32, 39, 1), (36, 38, 2)] {
        frames.press(x, y).unwrap();
        let shown = alphas(&frames.frame(), 0, 4);
        let shown = shown.iter().filter(|a| **a == 255).count();
        assert_eq!(shown, picked, "a press at {x}, {y}");
    }

    // Turned by 45 degrees it reaches (20 + 10) / 2 / √2 = 10.6 from its middle.
    let mut frames = open(&posed("rotate=\"45deg\""));
    let frame = frames.frame();
    assert_eq!(bounds(&frame, 1), [21, 42, 13, 34]);
    // Its slanted edges cover part of a pixel.
    let part = |word: &&[u8]| (1..255).contains(&word[3]);
    assert!(frame.pixels.chunks(4).filter(part).count() > 20);
    // The corner of those bounds is not in the box.
    for (x, y, picked) in [(41, 14, 0), (38, 30, 1)] {
        frames.press(x, y).unwrap();
        assert_eq!(alphas(&frames.frame(), 0, 1)[0] == 255, picked == 1);
    }

    let mut frames = open(&posed("scale=0"));
    assert_eq!(frames.frame().pixels.iter().max(), Some(&0));
    frames.press(32, 24).unwrap();
    assert_eq!(frames.frame().damage, None);
    // At a quarter it takes 29.5 to 34.5 and 22.75 to 25.25, each to the nearest pixel.
    let mut frames = open(&posed("scale=0.25"));
    assert_eq!(bounds(&frames.frame(), 1), [30, 34, 23, 24]);
    // Twice the size, its corners are drawn with twice the pixels.
    let mut frames = open(&posed("scale=2 border-radius=5"));
    let frame = frames.frame();
    // Only the middle of each short side reaches its edge, so the round corners cover part of it.
    assert_eq!(bounds(&frame, 200), [12, 51, 14, 33]);
    assert_eq!(pixel(&frame, 13, 15), [0; 4]);
}

#[test]
fn seeded_boxes_in_a_turned_box_turn_with_it() {
    let mut frames = open(
        r##"keyframes spin:
  from rotate="0deg" scale=1
  to rotate="180deg" scale=2
component App
  state picks = 0
  action pick
    picks = picks + 1
  view
    box width=64 height=48 position="relative"
      box position="absolute" left=22 top=14 width=20 height=20 overflow="hidden" animation="spin 1s linear both"
        button press=pick appearance="none" width=10 height=10 background-color="white" aria-label="Pick" rotate="90deg" translate="-5px 0px"
      box position="absolute" left=0 top=0 width=picks height=1 background-color="black"
"##,
    );
    // The clip of the outer box keeps the right half of the button.
    assert_eq!(
        [21, 22, 26, 27].map(|x| pixel(&frames.frame(), x, 20)[3]),
        [0, 255, 255, 0]
    );
    frames.advance(STEP * 50).unwrap();
    // Twice the size and upside down about (32, 24), the button is at the lower right.
    let frame = frames.frame();
    assert_eq!(
        [41, 42, 51, 52].map(|x| pixel(&frame, x, 40)[3]),
        [0, 255, 255, 0]
    );
    assert_eq!(
        [23, 24, 43, 44].map(|y| pixel(&frame, 45, y)[3]),
        [0, 255, 255, 0]
    );
    frames.press(24, 18).unwrap();
    frames.press(53, 40).unwrap();
    assert_eq!(pixel(&frames.frame(), 0, 0), [0; 4]);
    frames.press(45, 30).unwrap();
    assert_eq!(alphas(&frames.frame(), 0, 2), [255, 0]);
}

#[test]
fn seeded_corner_that_a_turned_box_cuts_off_takes_no_input() {
    // Turned by 45 degrees about (32, 24), the box ends at 28.3 from there along each axis.
    let mut port = open(
        r##"component App
  view
    box width=64 height=48
      column width=40 height=40 translate="12px 4px" rotate="45deg" overflow-y="auto"
        box width=40 height=60 flex-shrink=0 background-color="white"
        box width=40 height=60 flex-shrink=0 background-color="red"
"##,
    );
    assert_eq!(pixel(&port.frame(), 8, 2), [0; 4]);
    port.scroll(8, 2, 60.).unwrap();
    assert_eq!(port.frame().damage, None);
    port.scroll(32, 24, 60.).unwrap();
    assert_eq!(pixel(&port.frame(), 32, 24), [0, 0, 255, 255]);

    let mut cut = open(
        r##"component App
  state picks = 0
  action pick
    picks = picks + 1
  view
    box width=64 height=48 position="relative"
      box position="absolute" left=12 top=4 width=40 height=40 rotate="45deg" overflow="hidden"
        button press=pick appearance="none" width=40 height=40 background-color="white" rotate="45deg" scale=2 aria-label="Pick"
      box position="absolute" left=0 top=0 width=picks height=1 background-color="black"
"##,
    );
    assert_eq!(pixel(&cut.frame(), 8, 2), [0; 4]);
    cut.press(8, 2).unwrap();
    assert_eq!(cut.frame().damage, None);
    cut.press(32, 24).unwrap();
    assert_eq!(alphas(&cut.frame(), 0, 2), [255, 0]);
}

#[test]
fn seeded_far_and_huge_poses_draw_what_the_frame_can_show() {
    for (pose, covered) in [
        ("translate=\"-3e9px 1e9px\"", 0),
        ("scale=0.000001", 0),
        ("scale=100000", 64 * 48),
        ("scale=1000 rotate=\"33deg\"", 64 * 48),
    ] {
        let source = format!(
            r##"component App
  view
    box width=64 height=48 background-color="white" {pose}
      box width=64 height=48 background-color="red" {pose}
        text "hi" font-size=9 {pose}
"##
        );
        let mut frames = open(&source);
        let shown = frames.frame().pixels.chunks(4).filter(|p| p[3] != 0);
        assert_eq!(shown.count(), covered, "{pose}");
    }
    // Upright and at its coarsest, what this frame can show is still too large to draw.
    let tiny = "component App\n  view\n    box width=64 height=48 background-color=\"white\" rotate=\"45deg\" scale=0.000062\n";
    let mut frames = sized(tiny, 16384, 64, 1.).unwrap();
    assert_eq!(frames.frame().pixels.iter().max(), Some(&0));
}

const ROUTED: &str = r#"routes nav:
  home "/"
  score "/score"
component App
  view
    box width=10 height=10 background-color=(top(nav).name == "score" ? "red" : "blue")
"#;

#[test]
fn seeded_path_opens_a_route() {
    let mut frames = open(ROUTED);
    assert_eq!(pixel(&frames.frame(), 5, 5), [255, 0, 0, 255]);
    frames.open_path("/score").unwrap();
    assert_eq!(pixel(&frames.frame(), 5, 5), [0, 0, 255, 255]);
    assert!(frames.open_path("/missing").is_err());
}

#[test]
fn seeded_pictures_fill_the_images_that_ask_for_them() {
    let mut frames =
        open("component App\n  view\n    image \"badge\" width=8 height=8 aria-label=\"Badge\"\n");
    assert_eq!(pixel(&frames.frame(), 4, 4), [0; 4]);
    let badge = |source: &str| {
        (source == "badge").then(|| Picture {
            width: 1,
            height: 1,
            pixels: vec![0xff0000ff],
        })
    };
    frames.pictures(Box::new(badge)).unwrap();
    let frame = frames.frame();
    assert_eq!(frame.damage, area(0, 0, 8, 8));
    assert_eq!(pixel(&frame, 4, 4), [0, 0, 255, 255]);
}

/// Keeps the app's one call until the test answers it.
struct Kept(Rc<Cell<Option<Answer>>>);

impl Calls for Kept {
    fn call(&mut self, source: &str, _: &[Value], answer: Answer) {
        assert_eq!(source, "score");
        self.0.set(Some(answer));
    }
}

#[test]
fn seeded_poll_shows_an_answer_from_another_thread() {
    let source = r#"type Score = { points: number }
component App
  resource now = score() as shape Score else empty()
  view
    box width=(pending(now) ? 0 : now.points) height=10 background-color="blue"
"#;
    let kept = Rc::new(Cell::new(None));
    let calls = Kept(kept.clone());
    let mut frames = Frames::open_with(compile(source), calls, (), SMALL).unwrap();
    assert_eq!(pixel(&frames.frame(), 5, 5), [0; 4]);
    let answer = kept.take().expect("opening asks for the score");
    let reply = move || answer.give(Ok(Value::record(vec![Value::Number(20.)])));
    std::thread::spawn(reply).join().unwrap();
    assert_eq!(frames.frame().damage, None);
    frames.poll().unwrap();
    assert_eq!(frames.frame().damage, area(0, 0, 20, 10));
}

#[test]
fn seeded_app_that_a_frame_cannot_show_is_refused_by_name() {
    for (view, named) in [
        ("box rotate=\"x 45deg\"", "rotate"),
        ("box scale=2 transform-origin=\"0 0\"", "transform-origin"),
        ("list height=10", "list"),
        ("box overflow-x=\"auto\"", "overflow-x"),
        ("input value=\"a\" aria-label=\"Name\"", "input"),
        ("box popover=\"auto\" id=\"menu\"", "popover"),
        ("text \"a\" transition=\"color 1s\"", "transition: color"),
        ("box transition=\"border-color 1s\"", "border-color"),
        ("box transition=\"all 1s\"", "transition: all"),
        ("dialog id=\"d\" scale=2", "a dialog takes no"),
        ("dialog id=\"d\" translate=\"0px 8px\"", "a dialog takes no"),
    ] {
        let source = format!("component App\n  view\n    {view}\n");
        let error = open_error(&source);
        assert!(error.to_lowercase().contains(named), "{view}: {error}");
    }
    let page = "type Page = { hasFocus: bool }\ncomponent App\n  resource page = exactPage() as shape Page\n  view\n    box\n";
    let error = open_error(page);
    assert!(error.contains("exactPage"), "{error}");
    for (stop, named) in [
        ("color=\"red\"", "@keyframes turn moves color"),
        (
            "transform=\"skewX(20deg)\"",
            "@keyframes turn moves transform",
        ),
    ] {
        let error = open_error(&format!(
            "keyframes turn:\n  to {stop}\ncomponent App\n  view\n    box animation=\"turn 1s\"\n"
        ));
        assert!(error.contains(named), "{error}");
    }
    let chosen = "component App\n  state on = false\n  view\n    text \"a\" transition=(on ? \"none\" : \"color 1s\")\n";
    let error = open_error(chosen);
    assert!(error.contains("transition: color"), "{error}");
    let ended = "component App\n  action end\n    close()\n  view\n    button \"End\" press=end\n";
    let error = open_error(ended);
    assert!(error.contains("close()"), "{error}");
    let kept = "component App\n  state score = 0 persist\n  view\n    text `${score}`\n";
    let error = open_error(kept);
    assert!(error.contains("persist"), "{error}");
    for (read, named) in [
        ("langOf(\"tile\").length", "langOf"),
        ("elementsFromPoint(1, 1).length", "elementsFromPoint"),
        (
            "(match elementFromPoint(1, 1) { case some(id) => 1, case none => 0 })",
            "elementFromPoint",
        ),
    ] {
        let error = open_error(&format!(
            "component App\n  state size = 7\n  action seek(n: number)\n    size = {read} + n\n  view\n    box id=\"tile\" width=size\n"
        ));
        let expected = format!("remove {named}(). Frames cannot answer it");
        assert!(error.contains(&expected), "{error}");
    }
    let error = open_error(
        "component App\n  state size = 7\n  action grown()\n    size = 9\n  action grow()\n    size = 8\n    motion(\"tile\", then=grown)\n  view\n    button \"Grow\" id=\"tile\" width=size press=grow\n",
    );
    let expected = "remove motion(). Frames cannot answer it";
    assert!(error.contains(expected), "{error}");
    let turned = "type Turn = { orientationAngle: number }\ncomponent App\n  resource at = exactViewport() as shape Turn\n  view\n    text `${at.orientationAngle}`\n";
    let error = open_error(turned);
    assert!(error.contains("A frame has no display"), "{error}");
}

fn open_error(source: &str) -> String {
    Frames::open(compile(source), SMALL)
        .err()
        .unwrap_or_else(|| panic!("opened {source}"))
}

#[test]
fn seeded_pressed_link_to_another_site_is_the_callers_to_open() {
    let source = r#"routes nav:
  home "/"
  next "/next"
component App
  view
    column width="100%" height="100%" background-color=(top(nav).name == "next" ? "red" : "white")
      link "Site" href="https://a.example/x?y=1" width=30 height=10
      link "Next" href="/next" width=30 height=10
      link "File" href="file:///etc/passwd" width=30 height=10
"#;
    let mut frames = open(source);
    let site = ["https://a.example/x?y=1"];
    assert_eq!(frames.take_links(), [""; 0]);
    for _ in 0..2 {
        frames.press(5, 5).unwrap();
        assert_eq!(frames.take_links(), site);
        frames.advance(STEP).unwrap();
        frames.poll().unwrap();
        assert_eq!(frames.take_links(), [""; 0]);
    }
    // Presses between two calls wait in their order.
    frames.press(5, 5).unwrap();
    frames.press(5, 5).unwrap();
    assert_eq!(frames.take_links(), [site[0]; 2]);
    let mut keys = open(source);
    keys.key("Tab", Held::default()).unwrap();
    keys.key("Enter", Held::default()).unwrap();
    assert_eq!(keys.take_links(), site);
    frames.press(5, 25).unwrap();
    assert_eq!(frames.take_links(), [""; 0]);
    frames.press(5, 15).unwrap();
    assert_eq!(frames.take_links(), [""; 0]);
    assert_eq!(pixel(&frames.frame(), 60, 40), [0, 0, 255, 255]);
}

/// How many pixels are reddish, greenish, bluish and nearly black. A line can be spread over two rows.
fn inks(frame: &Frame<'_>, width: usize, height: usize) -> [usize; 4] {
    let mut counts = [0; 4];
    for at in 0..width * height {
        let [b, g, r, _] = pixel(frame, at % width, at / width).map(i32::from);
        let more = |ink: i32, others: [i32; 2]| others.iter().all(|other| ink > other + 60);
        let found = [
            more(r, [g, b]),
            more(g, [r, b]),
            more(b, [r, g]),
            r.max(g).max(b) < 100,
        ];
        if let Some(ink) = found.iter().position(|found| *found) {
            counts[ink] += 1;
        }
    }
    counts
}

#[test]
fn seeded_lines_of_a_text_have_the_colour_of_the_box_that_draws_them() {
    let shown = |text: &str| {
        let source = format!(
            "component App\n  state dark = false\n  view\n    column width=200 height=120 background-color=\"#ffffff\" color=\"#000000\" font-size=20\n{text}"
        );
        let mut frames = sized(&source, 200, 120, 1.).unwrap();
        frames.advance(STEP).unwrap();
        inks(&frames.frame(), 200, 120)
    };
    // Three lines of black letters with both lines.
    let [red, green, blue, black] = shown(
        "      text \"One two three four five six seven eight\" width=150 text-decoration=\"underline #00ff00\"\n",
    );
    assert!(green > 200 && black > 200, "{green} {black}");
    assert_eq!([red, blue], [0; 2]);
    let both = "      text width=150 text-decoration=\"underline #00ff00\":\n        text \"One two three four five six seven eight\" text-decoration=\"line-through #ff0000\"\n";
    let [red, green, blue, black] = shown(both);
    assert!(
        red > 200 && green > 200 && black > 200,
        "{red} {green} {black}"
    );
    assert_eq!(blue, 0);
    // A link keeps the line of its own, in the colour of its letters.
    let link = "      text text-decoration=\"underline #00ff00\":\n        text \"Read \"\n        text \"terms\" color=\"#0000ff\" text-decoration=\"underline\"\n";
    let [red, green, blue, _] = shown(link);
    let [_, all, _, _] = shown(&link.replace(" text-decoration=\"underline\"", ""));
    assert!(
        blue > 40 && green > 30 && all > green + 30,
        "{blue} {green} {all}"
    );
    assert_eq!(red, 0);
    // A pair of colours follows the scheme.
    let paired = |scheme: &str| {
        shown(&format!("      text \"Sale\" color-scheme=\"{scheme}\" text-decoration=\"light-dark(#ff0000, #0000ff) underline\"\n"))
    };
    let ([red, _, none, _], [no, _, blue, _]) = (paired("light"), paired("dark"));
    assert!(red > 30 && blue > 30, "{red} {blue}");
    assert_eq!([none, no], [0; 2]);
}

#[test]
fn a_line_has_its_token_in_the_mode_of_the_box_that_draws_it() {
    let dir = tempfile::tempdir().unwrap();
    let design = "forma lines\n\naxes\n  tone = calm | loud\n\ntheme\n  line = #ff0000\n    when tone=loud: #0000ff\n";
    std::fs::write(dir.path().join("app.forma"), design).unwrap();
    let shown = |outer: &str, inner: &str| {
        let source = format!(
            "component App:\n  view:\n    column width=200 height=40 background-color=\"#ffffff\" color=\"#000000\" font-size=20:\n      text text-decoration=\"underline line\"{outer}:\n        text \"Sale\"{inner}\n"
        );
        let app = dir.path().join("app.contract");
        std::fs::write(&app, source).unwrap();
        let size = Size {
            width: 200,
            height: 40,
            scale: 1.,
        };
        let mut frames = Frames::open(contract::compile_path(&app).unwrap(), size).unwrap();
        frames.advance(STEP).unwrap();
        inks(&frames.frame(), 200, 40)
    };
    let loud = " -exact-mode=\"tone=loud\"";
    for (outer, inner, has_blue) in [("", "", false), ("", loud, false), (loud, "", true)] {
        let [red, _, blue, _] = shown(outer, inner);
        let (drawn, other) = if has_blue { (blue, red) } else { (red, blue) };
        assert!(
            drawn > 30 && other == 0,
            "{outer:?} {inner:?}: {red} {blue}"
        );
    }
}

#[test]
fn seeded_new_text_can_reach_into_the_clip() {
    let mut app = open(
        r#"component App
  state long = false
  action toggle
    long = !long
  view
    box width=60 height=40 overflow="hidden" position="relative"
      text (long ? "MMMMMMM" : "i") position="absolute" left=-50 width=180 height=1 font-size=20 color="white"
"#,
    );
    let has_ink = |frame: Frame<'_>| frame.pixels[frame.stride..].iter().any(|&b| b != 0);
    assert!(!has_ink(app.frame()));
    app.act("toggle", &[]).unwrap();
    assert!(has_ink(app.frame()));
    app.act("toggle", &[]).unwrap();
    assert!(!has_ink(app.frame()));
}

#[test]
fn seeded_clipped_text_is_drawn_once_it_scrolls_into_view() {
    let mut app = open(
        r#"component App
  view
    column width=60 height=40 overflow-y="scroll"
      box width=60 height=60 flex-shrink=0
      text "MMM" height=40 flex-shrink=0 font-size=20 color="white"
"#,
    );
    let has_ink = |frame: Frame<'_>| frame.pixels.iter().any(|&b| b != 0);
    assert!(!has_ink(app.frame()));
    for (by, shown) in [(2., false), (58., true), (-60., false)] {
        app.scroll(20, 20, by).unwrap();
        assert_eq!(has_ink(app.frame()), shown, "after {by}");
    }
}
