//! An app's pictures, step by step, for another Rust program's own frame (LLP 1231 D2).
//!
//! Enable `frames` on the `exact-linux` dependency from `host/linux`. No window, display
//! server or GPU is needed. The caller moves the clock, so the same steps give the same
//! bytes.
//!
//! ```
//! use exact_linux::frames::{Frames, Size};
//! use std::time::Duration;
//!
//! let source = r#"component App
//!   view
//!     box width=120 height=40 background-color="red"
//! "#;
//! let app = contract::compile(source).map_err(|error| error.to_string())?;
//! let mut frames = Frames::open(app, Size { width: 1920, height: 1080, scale: 1.0 })?;
//! frames.advance(Duration::from_millis(20))?;
//! let frame = frames.frame();
//! assert_eq!(frame.pixels[..4], [0, 0, 255, 255]);
//! assert_eq!(frame.pixels[frame.stride - 4..frame.stride], [0; 4]);
//! assert!(frames.frame().damage.is_none());
//! # Ok::<(), String>(())
//! ```

use super::{Calls, Host, Http, Pictures, WindowFacts};
use crate::frame::{Frame as Picture, Grid};
pub use crate::{Held, Rect};
use exact_engine_api::{Engine as _, Verdict};
pub use exact_plan::{Plan, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

type Engine = exact_core_engine::CoreEngine;

mod admit;
mod labels;
mod motion;

/// The picture's size in its own pixels, and how many of them make a layout pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

/// What the app can read about the place and the person. The program answers for both.
#[derive(Clone, Debug, PartialEq)]
pub struct Surroundings {
    /// The date and time now. They go on with [`Frames::advance`].
    pub time: SystemTime,
    /// Minutes east of UTC.
    pub utc_offset: i16,
    /// An IANA name, such as `Europe/Paris`.
    pub time_zone: String,
    pub dark: bool,
    /// Show the end of each transition and finite animation at once, and play no endless one.
    pub reduced_motion: bool,
}

impl Default for Surroundings {
    /// The start of 1970 in UTC, light and with motion.
    fn default() -> Self {
        Self {
            time: SystemTime::UNIX_EPOCH,
            utc_offset: 0,
            time_zone: "UTC".into(),
            dark: false,
            reduced_motion: false,
        }
    }
}

impl Surroundings {
    /// Tell an engine whose clock is at `at`.
    fn tell(&self, engine: &mut Engine, at: Duration) -> Result<(), String> {
        let window = WindowFacts {
            full: false,
            dark: self.dark,
            reduced: self.reduced_motion,
            pointers: 0,
            screen: 0,
            page: [0.; 2],
        };
        let previous = engine.viewport_sample().preferences;
        let change = window.news(previous);
        if let Some(next) = change {
            let told = engine.resize_preferences(next);
            if !matches!(told, Verdict::Accepted | Verdict::Idle) {
                let why = engine.resize_refusal();
                let why = why.map_or(String::new(), |why| {
                    format!(": {}. {}", why.detail, why.fix)
                });
                return Err(format!("the app refused the scheme or the motion{why}"));
            }
        }
        let since = |early: SystemTime, late: SystemTime| {
            let time = late.duration_since(early).ok()?;
            Some(time.as_nanos() as f64 / 1e6)
        };
        let zero = SystemTime::UNIX_EPOCH;
        let now = since(zero, self.time)
            .or_else(|| Some(-since(self.time, zero)?))
            .unwrap_or_default();
        let told = engine.update_host_facts(|facts| {
            facts.epoch_at_zero = now - at.as_nanos() as f64 / 1e6;
            facts.utc_offset = self.utc_offset.into();
            facts.time_zone.clone_from(&self.time_zone);
        });
        if told != Verdict::Accepted {
            if change.is_some()
                && !matches!(
                    engine.resize_preferences(previous),
                    Verdict::Accepted | Verdict::Idle
                )
            {
                return Err("the app refused the time and could not restore its preferences. Reopen the frame session".into());
            }
            return Err("the app refused the time".into());
        }
        Ok(())
    }
}

/// The picture as the last step left it.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    /// The bytes in a row.
    pub stride: usize,
    /// Premultiplied blue, green, red and alpha, from the top left.
    pub pixels: &'a [u8],
    /// What changed since the last call, or `None` when nothing did.
    pub damage: Option<Rect>,
}

/// One session of an app, drawn into memory. It shares no state with another one.
pub struct Frames<C: Calls = (), H: Http = ()> {
    host: Host<C, H>,
    labels: labels::Labels,
    motion: Option<motion::Motion>,
    /// Where the session's clock is, and the milliseconds that it reads there.
    at: Duration,
    clock: Rc<Cell<f64>>,
    opened: Instant,
    spare: Vec<u32>,
    damage: Option<Rect>,
    links: Rc<RefCell<Vec<String>>>,
}

impl Frames {
    /// Open an app that asks the program for nothing.
    pub fn open(app: Plan, size: Size) -> Result<Self, String> {
        Self::open_with(app, (), (), size)
    }
}

impl<C: Calls, H: Http> Frames<C, H> {
    /// Open an app whose calls and requests the program answers.
    pub fn open_with(app: Plan, calls: C, http: H, size: Size) -> Result<Self, String> {
        Self::open_in(app, calls, http, size, &Surroundings::default())
    }

    /// Open an app that finds these surroundings from its first task on.
    pub fn open_in(
        mut app: Plan,
        calls: C,
        http: H,
        size: Size,
        around: &Surroundings,
    ) -> Result<Self, String> {
        let layout = size.layout()?;
        admit::scrollers(&mut app)?;
        admit::admit(&app)?;
        let motion = motion::Motion::of(&app)?;
        let font = crate::shaped::Font {
            row: 0.,
            edges: 0.,
            slider: 0.,
            round: true,
            theme: None,
        };
        let grid = Grid::new(layout, (size.width, size.height));
        let labels = labels::Labels::new(font.measurer(), grid)?;
        let platform = Box::new(font.for_plan(&app));
        let links = super::Links {
            // GTK is the host that draws its own text and moves boxes itself, as a frame does.
            native: Some(&exact_core_plan::native_tables::NativeTables::GTK),
            ..exact_core_link::dynamic_window(super::StyleColumn::Neutral, true)
        };
        let mut told = Ok(());
        let start = (1, "/", |engine: &mut Engine| {
            told = around.tell(engine, Duration::ZERO);
        });
        let mut host = Host::start_measured(app, start, calls, http, layout, links, platform)?;
        told?;
        host.clear_ground();
        let links = Rc::<RefCell<Vec<String>>>::default();
        let pressed = links.clone();
        host.on_browse(move |address| pressed.borrow_mut().push(address.into()));
        host.set_dark(around.dark);
        host.settle()?;
        let clock = Rc::new(Cell::new(0.));
        let read = clock.clone();
        host.lend_clock(Box::new(move || read.get()))?;
        let mut frames = Self {
            host,
            labels,
            motion,
            at: Duration::ZERO,
            clock,
            opened: Instant::now(),
            spare: Vec::new(),
            damage: None,
            links,
        };
        if let Some(motion) = &mut frames.motion {
            motion.still(around.reduced_motion);
        }
        frames.paint()?;
        Ok(frames)
    }

    /// Change what surrounds the app without advancing the session's clock.
    /// If the app refuses the time or preferences, it keeps the previous surroundings.
    pub fn surround(&mut self, around: &Surroundings) -> Result<(), String> {
        around.tell(&mut self.host.engine, self.at)?;
        self.host.set_dark(around.dark);
        if let Some(motion) = &mut self.motion {
            motion.still(around.reduced_motion);
        }
        self.poll()
    }

    /// Move the session's clock on by exactly this time. Timers run at their own times on
    /// the way, and transitions and keyframes follow the clock.
    pub fn advance(&mut self, by: Duration) -> Result<(), String> {
        self.at += by;
        // One division keeps whole milliseconds whole, so a timer due at `end` runs.
        let end = self.at.as_nanos() as f64 / 1e6;
        let mut turns = 0;
        while let Some(due) = self.host.deadline().filter(|&due| due <= end) {
            let now = self.clock.get();
            turns = if due > now { 0 } else { turns + 1 };
            if turns > 1000 {
                return Err(format!(
                    "a timer due at {due} ms asks again without waiting"
                ));
            }
            self.seek(due.max(now))?;
            self.host.wake(self.clock.get())?;
            self.paint()?;
        }
        self.seek(end)?;
        self.paint()
    }

    fn seek(&mut self, now_ms: f64) -> Result<(), String> {
        self.clock.set(now_ms);
        self.motion.as_mut().map_or(Ok(()), |m| m.advance(now_ms))
    }

    /// The current picture. Its damage covers every step since the last call.
    pub fn frame(&mut self) -> Frame<'_> {
        let damage = self.damage.take();
        let shown = &self.host.presented().expect("opening paints").frame;
        Frame {
            width: shown.width,
            height: shown.height,
            stride: shown.width as usize * 4,
            pixels: bytemuck::cast_slice(&shown.pixels),
            damage,
        }
    }

    /// Press and release the pointer at a pixel of the picture.
    pub fn press(&mut self, x: i32, y: i32) -> Result<(), String> {
        let (x, y) = self.labels.grid.logical(x, y);
        self.host.pointer_down_at(x, y, self.opened + self.at)?;
        self.paint()?;
        self.host.pointer_up(x, y)?;
        self.paint()
    }

    /// Scroll what is under a pixel of the picture by this many pixels, down when above zero.
    /// The innermost box there that can move that way moves, as for the wheel of a mouse.
    pub fn scroll(&mut self, x: i32, y: i32, by: f32) -> Result<(), String> {
        let (_, scale) = self.labels.grid.scale();
        let (x, y) = self.labels.grid.logical(x, y);
        self.host.wheel(x, y, by / scale)?;
        self.paint()
    }

    /// Press a key by its `KeyboardEvent.key` name, such as `Tab`, `Enter` or `a`.
    pub fn key(&mut self, name: &str, held: Held) -> Result<(), String> {
        self.host.stroke(name, held, false)?;
        self.paint()
    }

    /// Take the addresses of the links to other sites that were pressed since the last call,
    /// in order, for the program to open. A link to one of the app's routes goes there in the
    /// frame. An address begins with `http:`, `https:`, `mailto:` or `tel:`.
    pub fn take_links(&mut self) -> Vec<String> {
        self.links.take()
    }

    /// Go to one of the app's routes.
    pub fn open_path(&mut self, path: &str) -> Result<(), String> {
        (self.host.engine.open(path)).map_err(|why| format!("{path}: {why:?}"))?;
        self.poll()
    }

    /// Run a root action by its name.
    pub fn act(&mut self, action: &str, arguments: &[Value]) -> Result<(), String> {
        self.host.engine.act_by_name(action, arguments)?;
        self.poll()
    }

    /// Take the answers that have arrived for the app's calls and requests, and ask again
    /// for its pictures.
    pub fn poll(&mut self) -> Result<(), String> {
        self.host.settle()?;
        self.paint()
    }

    /// Supply the app's images by their `src`.
    pub fn pictures(&mut self, pictures: Pictures) -> Result<(), String> {
        self.host.smooth_pictures_with(pictures);
        self.paint()
    }

    /// Draw until the picture shows the session. Presenting one revision can release the next.
    fn paint(&mut self) -> Result<(), String> {
        for _ in 0..64 {
            let moved = match &mut self.motion {
                Some(motion) => motion.follow(&self.host, self.labels.grid.scale())?,
                None => false,
            };
            if !moved && !self.host.stale() {
                return Ok(());
            }
            let spare = std::mem::take(&mut self.spare);
            let motion = self.motion.as_ref();
            let effect = |id| motion.map_or_else(Default::default, |m| m.effect(id));
            let painted = self.host.stage_native(spare, &mut self.labels, effect);
            if let Some(why) = self.labels.failure.take() {
                return Err(why);
            }
            let changed = match self.host.presented() {
                Some(old) => difference(&old.frame, &painted.frame),
                None => Some(painted.frame.bounds()),
            };
            self.damage = match (self.damage, changed) {
                (Some(before), Some(now)) => Some(before.span(now)),
                (before, now) => before.or(now),
            };
            self.spare = self.host.present_recycling(painted)?;
        }
        Err("the app changed after each of 64 pictures of one moment".into())
    }
}

impl Size {
    /// The size that the app is laid out at.
    fn layout(self) -> Result<(u32, u32), String> {
        let sides = [self.width, self.height];
        if !(self.scale.is_finite() && self.scale > 0.) {
            return Err("give the frame a scale above zero".into());
        }
        let layout = sides.map(|side| (side as f32 / self.scale).round());
        let fits = |side| (1. ..=16384.).contains(&side);
        if !sides.into_iter().all(|side| fits(side as f32)) || !layout.into_iter().all(fits) {
            return Err("use 1 to 16384 pixels for each side, before and after the scale".into());
        }
        Ok((layout[0] as u32, layout[1] as u32))
    }
}

/// The smallest rectangle outside which two pictures of one size agree.
fn difference(old: &Picture, new: &Picture) -> Option<Rect> {
    let width = new.width as usize;
    let rows = || old.pixels.chunks(width).zip(new.pixels.chunks(width));
    let top = rows().position(|(a, b)| a != b)?;
    let bottom = rows().rposition(|(a, b)| a != b)? + 1;
    let (mut left, mut right) = (width, 0);
    for (a, b) in rows().take(bottom).skip(top) {
        let differs = |x: &usize| a[*x] != b[*x];
        left = (0..left).find(differs).unwrap_or(left);
        right = (right..width).rev().find(differs).map_or(right, |x| x + 1);
    }
    let [x, y, w, h] = [left, top, right - left, bottom - top].map(|n| n as i32);
    Some(Rect::new(x, y, w, h))
}
