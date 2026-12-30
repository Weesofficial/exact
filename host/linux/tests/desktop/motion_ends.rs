//! Actions that await a motion, with the worker of the window on its own thread.
use super::*;
use std::thread::JoinHandle;
use std::time::Duration;

/// `Go` changes the card and awaits it, and `Undo` changes it back. `Await` changes something else
/// and awaits the card.
const AWAITED: &str = r##"keyframes leave:
  to opacity=0
keyframes pulse:
  50% opacity=0.5

component App:
  state away = false
  state ended = 0
  state marks = 0
  state busy = false
  state waits = 0
  action go:
    away = true
    motion("card", then=count)
  action undo:
    away = false
  action count:
    ended = ended + 1
  action mark:
    marks = marks + 1
  action start:
    busy = true
  action await:
    waits = waits + 1
    motion("card", then=count)
  view:
    column width=400 height=300:
      button "Go" testId="go" press=go
      button "Undo" testId="undo" press=undo
      button "Mark" testId="mark" press=mark
      button "Start" testId="start" press=start
      button "Await" testId="await" press=await
      text `Ended ${ended}`
      text `Marks ${marks}`
      text `Waits ${waits}`
      CARD
"##;

const MOVES: &str = r#"column(id="card", width=100, height=40, opacity=(away ? 0 : 1), translate=(away ? "100px 0" : "0 0"), STYLE)"#;
const LEAVES: &str = r#"if !away:
        column id="card" width=100 height=40 -exact-exit-animation="leave 1s linear""#;

struct Live {
    state: WindowState,
    player: Rc<Player>,
    input: mpsc::Sender<Action>,
    frames: futures_channel::mpsc::UnboundedReceiver<Result<Frame, String>>,
    worker: Option<JoinHandle<Result<(), String>>>,
    targets: HashMap<&'static str, Target>,
    marks: usize,
}

impl Live {
    fn open(card: &str) -> Self {
        let source = AWAITED.replace("CARD", card);
        let plan = contract::compile(&source).unwrap();
        let mut options = Options::default();
        options.play(&plan);
        assert!(options.motion_ends);
        let (input, events) = mpsc::channel();
        let (sent, frames) = unbounded();
        let (named, names) = mpsc::channel();
        let channels = Channels {
            whole: false,
            opening: None,
            open_web: Box::new(|_| panic!("unexpected web link")),
            scale: 1,
            drain_on_close: options.drain_on_close,
            #[cfg(feature = "event-streams")]
            streams: String::new(),
            settings: options.settings,
            seen: Default::default(),
            turns: None,
            entry: Default::default(),
            #[cfg(feature = "commands")]
            commands: false,
            #[cfg(feature = "commands")]
            port: None,
            input: input.clone(),
            events,
            frames: sent,
        };
        let worker = std::thread::spawn(move || {
            let host = boot(&source);
            let ids = ["go", "undo", "mark", "start", "await"];
            let targets = ids.map(|id| (id, super::super::target(&host, id)));
            named.send(HashMap::from(targets)).unwrap();
            drive::<true, _>(
                host,
                Interactions::default(),
                HashMap::new(),
                api::Images::default(),
                16.,
                Instant::now(),
                channels,
                #[cfg(feature = "signed-live")]
                None,
            )
        });
        let mut state = super::super::semantics::button_window(input.clone());
        let player = player(&state.window, Some(input.clone()));
        player.held.set(true);
        state.motion = Some(Box::new(player.clone()));
        let mut live = Self {
            state,
            player,
            input,
            frames,
            worker: Some(worker),
            targets: names.recv().unwrap(),
            marks: 0,
        };
        live.next();
        live.state.window.present();
        composition::wait_for_editor_frame(&live.state.window);
        live
    }

    /// Show the next frame, and return its texts.
    fn next(&mut self) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let Ok(frame) = self.frames.try_recv() else {
                assert!(Instant::now() < deadline, "the worker sent no frame");
                glib::MainContext::default().iteration(false);
                std::thread::sleep(Duration::from_millis(1));
                continue;
            };
            let frame = frame.unwrap();
            if !frame.motions.is_empty() {
                self.state.motion.as_ref().unwrap().follow(frame.motions);
                continue;
            }
            let id = frame.receipt.id;
            let texts = frame.controls.iter().map(|c| c.title.to_string()).collect();
            self.state.present(frame).unwrap();
            self.input.send(Action::Presented(id)).unwrap();
            return texts;
        }
    }

    fn press(&mut self, id: &str) {
        self.input.send(Action::Press(self.targets[id])).unwrap();
        // The frame after the change comes once the player follows what the change started.
        self.ended();
    }

    /// How often the awaiting action has run, once the worker has handled all that came before.
    fn ended(&mut self) -> usize {
        self.marks += 1;
        let mark = Action::Press(self.targets["mark"]);
        self.input.send(mark).unwrap();
        let marked = format!("Marks {}", self.marks);
        loop {
            let texts = self.next();
            if texts.contains(&marked) {
                let ended = texts.iter().find_map(|t| t.strip_prefix("Ended "));
                return ended.unwrap().parse().unwrap();
            }
        }
    }

    #[track_caller]
    fn expect<const N: usize>(&mut self, course: [(f64, usize); N]) {
        for (now, ended) in course {
            self.player.step(now);
            assert_eq!(self.ended(), ended, "at {now}");
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.input.send(Action::End);
        let ended = self.worker.take().unwrap().join();
        self.state.window.destroy();
        if !std::thread::panicking() {
            ended.unwrap().unwrap();
        }
    }
}

fn moves(style: &str) -> Live {
    Live::open(&MOVES.replace("STYLE", style))
}

const FADE_AND_SLIDE: &str = r#"transition="opacity 1s linear, translate 2s linear""#;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_action_runs_once_after_the_last_motion_that_it_awaits() {
    let mut live = moves(FADE_AND_SLIDE);
    live.press("go");
    live.expect([(10., 0), (11.5, 0), (12., 1), (20., 1)]);
    // A spring ends when it is at rest.
    let mut live = moves(r#"transition="translate -exact-spring(180, 12, 1)""#);
    live.press("go");
    live.expect([(10., 0), (10.3, 0), (30., 1), (40., 1)]);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_action_runs_on_the_next_turn_when_nothing_plays() {
    let mut live = moves("border-width=0");
    live.press("go");
    assert_eq!(live.ended(), 1);
    // The second press changes nothing.
    let mut live = moves(FADE_AND_SLIDE);
    live.press("go");
    live.expect([(10., 0), (12., 1)]);
    live.press("go");
    assert_eq!(live.ended(), 2);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_undo_cancels_the_action_that_awaits_the_motion() {
    let mut live = moves(FADE_AND_SLIDE);
    live.press("go");
    live.expect([(10., 0), (10.5, 0)]);
    live.press("undo");
    live.expect([(11., 0), (30., 0)]);
    live.press("go");
    live.expect([(40., 0), (42., 1)]);
    // An undo that the window has not shown yet cancels it too.
    live.press("undo");
    live.expect([(50., 1), (60., 1)]);
    live.press("go");
    live.expect([(70., 1), (71., 1)]);
    let undo = Action::Press(live.targets["undo"]);
    live.input.send(undo).unwrap();
    live.expect([(72., 1), (90., 1)]);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_action_runs_after_the_exit_of_a_removed_element() {
    let mut live = Live::open(LEAVES);
    live.press("go");
    live.expect([(10., 0), (10.5, 0), (11., 1), (20., 1)]);
    // An element that returns takes the exit back.
    live.press("undo");
    live.press("go");
    live.expect([(30., 1), (30.5, 1)]);
    live.press("undo");
    live.expect([(40., 1)]);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_action_waits_only_for_what_its_own_update_starts() {
    let pulse = r#"animation=(busy ? "pulse 9s linear" : "none")"#;
    let mut live = moves(&format!("{FADE_AND_SLIDE}, {pulse}"));
    live.press("start");
    live.expect([(10., 0)]);
    live.press("go");
    live.expect([(11., 0), (12.5, 0), (13., 1), (30., 1)]);
    // Another action can await the element while it still moves.
    let mut live = moves(FADE_AND_SLIDE);
    live.press("go");
    live.expect([(10., 0)]);
    live.press("await");
    live.expect([(10.5, 1), (12., 2)]);
    // As in a browser, new timing does not start a running animation again. The action that awaits
    // it runs at its new end, and another action has nothing to wait for.
    let timing = r#"animation=(away ? (busy ? "pulse 4s linear" : "pulse 2s linear") : "none")"#;
    let mut live = moves(timing);
    live.press("go");
    live.expect([(10., 0), (11., 0)]);
    live.press("start");
    live.expect([(12.5, 0)]);
    live.press("await");
    live.expect([(13., 1), (14., 2), (30., 2)]);
    // An endless animation never ends, so no action waits for it.
    let endless = r#"animation=(away ? "pulse 1s linear infinite" : "none")"#;
    let mut live = moves(endless);
    live.press("go");
    assert_eq!(live.ended(), 1);
}

/// The box around the card hides, and the card starts its own transition because of that.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_action_awaits_the_visibility_that_its_update_changes_around_the_element() {
    let card = |panel: &str, card: &str| {
        Live::open(&format!(
            r#"column width=100 height=40 visibility=(away ? "hidden" : "visible") {panel}:
        column id="card" width=50 height=40 transition="visibility 0s 1s" {card}"#
        ))
    };
    // The window places the card before the box around it.
    let mut live = card("", r#"position="fixed" z-index=-1"#);
    live.press("go");
    live.expect([(10., 0), (10.5, 0), (11., 1), (20., 1)]);
    live.press("undo");
    live.expect([(30., 1), (32., 1)]);
    // The card starts at the end of the delay around it, and no update has started that.
    let mut live = card(r#"transition="visibility 0s 1s""#, "");
    live.press("go");
    live.expect([(10., 1), (11., 1), (11.5, 1)]);
    live.press("await");
    live.expect([(11.6, 2)]);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_action_runs_at_once_with_animations_off() {
    let settings = gtk4::Settings::default().unwrap();
    // Turning them off ends what plays.
    let mut live = moves(FADE_AND_SLIDE);
    live.press("go");
    live.expect([(10., 0), (10.5, 0)]);
    settings.set_gtk_enable_animations(false);
    assert_eq!(live.ended(), 1);
    for card in [&MOVES.replace("STYLE", FADE_AND_SLIDE), LEAVES] {
        let mut live = Live::open(card);
        live.press("go");
        assert_eq!(live.ended(), 1);
    }
    settings.set_gtk_enable_animations(true);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn the_clock_of_the_window_ends_what_an_action_awaits() {
    let turn = r#"animation=(away ? "pulse 200ms linear" : "none")"#;
    for card in [
        &MOVES.replace("STYLE", turn),
        &LEAVES.replace("1s", "200ms"),
    ] {
        let mut live = Live::open(card);
        live.player.held.set(false);
        live.press("go");
        while !live.next().iter().any(|text| text == "Ended 1") {}
    }
}
