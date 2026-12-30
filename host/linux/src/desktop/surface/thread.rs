//! The thread that owns an open surface. It sleeps until the window, the app or a wake of the
//! surface asks for something.
#[path = "library.rs"]
mod library;
use library::{Again, Session, Text, Told};
pub use library::{Key, Point};

use std::{
    collections::VecDeque,
    path::Path,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

pub enum Said {
    Message(Message),
    Record(String),
    Failed(String),
}

/// Both desktop hosts keep the previous record when the page refuses a replacement.
pub fn report_record(name: &str, verdict: exact_engine_api::Verdict, mut log: impl std::io::Write) {
    if verdict != exact_engine_api::Verdict::Accepted {
        let _ = writeln!(
            log,
            "exact: surface {name}: The record does not have the shape that exactSurface reads."
        );
    }
}

pub trait Output {
    fn name(&self) -> &str;
    fn say(&self, said: Said);
    fn picture(&self, width: u32, height: u32, rgba: &[u8]);
    fn describe(&self, text: String);
}
/// The most messages that wait in either direction, and the bytes of those from the app.
const MESSAGES: usize = 64;
const MESSAGE_BYTES: usize = 65_536;
/// Beyond this many inputs a busy surface misses moves, but no press, key or message.
const INPUTS: usize = 1024;

pub const HOVER: u8 = 4;

#[derive(Debug)]
pub enum Input {
    Args(Vec<u8>),
    Message(String),
    Key(Key),
    Point(Point),
    Focus(bool),
    Show(bool),
}
impl Input {
    fn passing(&self) -> bool {
        matches!(self, Self::Point(p) if p.phase == 1 || p.phase == HOVER)
    }
}

/// The size in pixels, and the pixels of a point.
type Size = ([u32; 2], f32);

#[cfg(feature = "surface-snapshots")]
#[derive(Clone)]
pub struct Snapshot {
    pub size: [u32; 2],
    pub rgba: Arc<[u8]>,
}

#[cfg(feature = "surface-snapshots")]
#[derive(Default)]
struct Reads {
    latest: Option<Snapshot>,
    pending: VecDeque<std::sync::mpsc::Sender<Snapshot>>,
    drawing: usize,
}

#[derive(Default)]
struct State {
    #[cfg(feature = "surface-snapshots")]
    reads: Reads,
    inputs: VecDeque<(u64, Input)>,
    messages: (usize, usize),
    size: Option<Size>,
    period: u64,
    asked: bool,
    closed: bool,
    /// The window has yet to paint the last picture.
    unpainted: bool,
    /// When the surface draws again by itself. It is due while it has a turn.
    #[cfg(any(test, feature = "surface-rest"))]
    due: Option<u64>,
    /// Messages that the app has yet to hear.
    said: usize,
}

#[cfg(feature = "app-surfaces")]
pub enum FileError {
    Denied,
    Unavailable,
}
#[cfg(feature = "app-surfaces")]
pub type OpenFile = Arc<dyn Fn(&str) -> Result<std::fs::File, FileError> + Send + Sync>;

/// What the window and the surface's thread pass each other.
pub struct Inbox {
    #[cfg(feature = "app-surfaces")]
    pub open_file: Option<OpenFile>,
    origin: std::time::Instant,
    state: Mutex<State>,
    changed: Condvar,
}

/// The place of a message among those that the app has yet to hear.
struct Place(Arc<Inbox>);
impl Drop for Place {
    fn drop(&mut self) {
        self.0.change(|state| {
            // More can wait in the surface when no place was left.
            state.asked |= state.said == MESSAGES;
            state.said -= 1;
        });
    }
}

struct Turn {
    inputs: VecDeque<(u64, Input)>,
    /// Set when the surface can draw.
    draw: Option<(Size, u64)>,
}

impl Default for Inbox {
    fn default() -> Self {
        Self {
            #[cfg(feature = "app-surfaces")]
            open_file: None,
            origin: std::time::Instant::now(),
            state: Mutex::default(),
            changed: Condvar::new(),
        }
    }
}

impl Inbox {
    fn now(&self) -> u64 {
        self.origin.elapsed().as_nanos() as u64
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let value = change(&mut self.state());
        self.changed.notify_one();
        value
    }
    pub fn message(self: &Arc<Self>, text: String) -> Message {
        self.state().said += 1;
        Message {
            text,
            _place: Place(self.clone()),
        }
    }

    /// Queue after sending the arguments. A suspended or ended surface disconnects the reader.
    #[cfg(feature = "surface-snapshots")]
    pub fn snapshot(&self) -> Option<std::sync::mpsc::Receiver<Snapshot>> {
        self.change(|state| {
            if state.closed || state.size.is_none() || state.reads.pending.len() >= MESSAGES {
                return None;
            }
            let (send, recv) = std::sync::mpsc::channel();
            state.reads.pending.push_back(send);
            state.asked = true;
            Some(recv)
        })
    }

    pub fn wake(&self) {
        self.change(|state| state.asked = true);
    }
    pub fn close(&self) {
        self.change(|state| {
            state.closed = true;
            #[cfg(feature = "surface-snapshots")]
            {
                state.reads = Reads::default();
            }
            state.inputs.clear();
        });
    }
    pub fn closed(&self) -> bool {
        self.state().closed
    }
    /// Whether the window shows what the surface draws for all that it was passed, and the
    /// surface asked for no picture within the next frame.
    #[cfg(any(test, feature = "surface-rest"))]
    pub fn resting(&self) -> bool {
        let state = self.state();
        // The period is zero until the window has painted a picture.
        let soon = self.now() + state.period.max(16_666_667);
        !(state.asked || state.unpainted)
            && state.inputs.is_empty()
            && state.due.is_none_or(|due| due > soon)
    }
    pub fn push(&self, input: Input) {
        self.change(|state| {
            if state.closed {
                return;
            }
            if let Input::Message(text) = &input {
                let (count, bytes) = (state.messages.0 + 1, state.messages.1 + text.len());
                if count > MESSAGES || bytes > MESSAGE_BYTES {
                    eprintln!("exact: The surface is busy and misses a message of postMessage.");
                    return;
                }
                state.messages = (count, bytes);
            }
            if state.inputs.len() < INPUTS || !input.passing() {
                state.inputs.push_back((self.now(), input));
            }
        });
    }
    pub fn suspend(&self) {
        if self.state().size.is_some() {
            self.change(|state| {
                state.size = None;
                #[cfg(feature = "surface-snapshots")]
                {
                    state.reads.pending.clear();
                    state.reads.drawing = 0;
                }
            });
        }
    }
    pub fn resize(&self, size: Size) {
        if self.state().size != Some(size) {
            self.change(|state| (state.size, state.asked) = (Some(size), true));
        }
    }
    /// The window has painted the last picture, or will not.
    pub fn painted(&self, period: u64) {
        self.change(|state| (state.unpainted, state.period) = (false, period));
    }

    /// Sleeps until there is something to do, or until `due` when the surface can draw then.
    fn wait(&self, due: Option<u64>) -> Option<Turn> {
        let mut state = self.state();
        #[cfg(any(test, feature = "surface-rest"))]
        {
            state.due = due;
        }
        loop {
            if state.closed {
                return None;
            }
            let can = state.size.filter(|_| !state.unpainted);
            let left = due.map(|due| due.saturating_sub(self.now()));
            let draws = can.is_some() && (state.asked || left == Some(0));
            if draws || !state.inputs.is_empty() {
                let inputs = std::mem::take(&mut state.inputs);
                state.messages = (0, 0);
                #[cfg(any(test, feature = "surface-rest"))]
                {
                    state.due = Some(0);
                }
                // Whatever came in can ask for a draw.
                state.asked = can.is_none();
                // A read queued during this draw belongs to a later turn.
                #[cfg(feature = "surface-snapshots")]
                if can.is_some() {
                    state.reads.drawing = state.reads.pending.len();
                }
                let draw = can.map(|size| (size, state.period));
                return Some(Turn { inputs, draw });
            }
            state = match left.filter(|_| can.is_some()) {
                Some(left) => {
                    let wait = Duration::from_nanos(left);
                    let woken = self.changed.wait_timeout(state, wait);
                    woken.unwrap_or_else(PoisonError::into_inner).0
                }
                None => {
                    let woken = self.changed.wait(state);
                    woken.unwrap_or_else(PoisonError::into_inner)
                }
            };
        }
    }
}

#[cfg(feature = "surface-snapshots")]
impl Inbox {
    fn complete(&self, size: [u32; 2], picture: Option<Arc<[u8]>>) {
        let fresh = picture.map(|rgba| Snapshot { size, rgba });
        let mut state = self.state();
        let reads = &mut state.reads;
        if fresh.is_some() || reads.latest.as_ref().is_some_and(|last| last.size != size) {
            reads.latest = fresh;
        }
        for send in reads.pending.drain(..std::mem::take(&mut reads.drawing)) {
            if let Some(last) = &reads.latest {
                let _ = send.send(last.clone());
            }
        }
    }
}

pub struct Message {
    pub text: String,
    _place: Place,
}
#[cfg(all(test, feature = "origin"))]
impl Message {
    pub fn new(text: &str) -> Self {
        Arc::<Inbox>::default().message(text.into())
    }
}

/// Drives the app's surface until it fails or the window closes it.
///
/// # Safety
/// A successful `sha` must identify `file` as the app's library built for this interface.
pub unsafe fn run(
    file: &Path,
    sha: impl FnOnce() -> Result<(), String>,
    inbox: Arc<Inbox>,
    out: impl Output,
) {
    let ended = draw(file, sha, &inbox, &out);
    inbox.close();
    if let Err(why) = ended {
        out.say(Said::Failed(why));
    }
}

/// Draws until the window closes `inbox`, or answers why the surface ended before.
fn draw(
    file: &Path,
    sha: impl FnOnce() -> Result<(), String>,
    inbox: &Arc<Inbox>,
    out: &impl Output,
) -> Result<(), String> {
    let mut session = sha().and_then(|()| Session::open(file, out.name(), inbox.clone()))?;
    let mut due = Some(0);
    while let Some(turn) = inbox.wait(due) {
        for (at, input) in turn.inputs {
            match input {
                Input::Args(args) => session.pass(at, Text::Args, &args),
                Input::Message(text) => session.pass(at, Text::Message, text.as_bytes()),
                Input::Key(key) => session.key(at, key),
                Input::Point(point) => session.point(at, point),
                Input::Focus(focused) => session.focus(at, focused),
                Input::Show(shown) => session.show(at, shown),
            }
        }
        #[cfg(feature = "surface-snapshots")]
        let mut completed = None;
        if let Some((([w, h], scale), period)) = turn.draw {
            let began = inbox.now();
            let (picture, again) = session.frame([w, h], scale, began, period);
            #[cfg(feature = "surface-snapshots")]
            {
                completed = Some(([w, h], picture.map(Arc::<[u8]>::from)));
            }
            due = match again {
                Again::Rest => None,
                Again::At(at) => Some(at),
                // After a picture, the paint of it is the next update.
                Again::Frame if picture.is_some() => Some(0),
                Again::Frame => Some(began + period),
            };
            if let Some(rgba) = picture {
                inbox.state().unpainted = true;
                out.picture(w, h, rgba);
            }
        }
        if let Some(record) = session.take(Told::Record) {
            out.say(Said::Record(record));
        }
        if let Some(text) = session.take(Told::Description) {
            out.describe(text);
        }
        messages(inbox, |kind| session.take(kind), |said| out.say(said))?;
        #[cfg(feature = "surface-snapshots")]
        if let Some((size, picture)) = completed {
            inbox.complete(size, picture);
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn a_surface_rests_once_the_window_shows_its_last_arguments() {
    let inbox = Inbox::default();
    inbox.push(Input::Args(vec![40]));
    assert!(!inbox.resting());
    inbox.resize(([1, 1], 1.));
    assert!(inbox.wait(None).unwrap().draw.is_some());
    // The turn took the arguments and has yet to draw them.
    assert!(!inbox.resting());
    inbox.state().unpainted = true;
    inbox.state().due = None;
    assert!(!inbox.resting());
    inbox.painted(1);
    assert!(inbox.resting());
    inbox.push(Input::Args(vec![75]));
    assert!(!inbox.resting());
}

#[cfg(test)]
#[test]
fn a_surface_with_a_picture_due_within_a_frame_does_not_rest() {
    let rests = |due| {
        let inbox = Inbox::default();
        inbox.painted(16_666_667);
        // The surface's thread returns from its wait at once.
        inbox.close();
        assert!(inbox.wait(due).is_none());
        inbox.resting()
    };
    assert!(rests(None));
    assert!(rests(Some(u64::MAX)));
    for due in [0, 10_000_000] {
        assert!(!rests(Some(due)));
    }
    // One that has yet to show its first picture.
    let inbox = Inbox::default();
    inbox.close();
    assert!(inbox.wait(Some(inbox.now() + 10_000_000)).is_none());
    assert!(!inbox.resting());
}

impl Inbox {
    /// Take pending input when driving a canvas without a device.
    pub fn inputs(&self) -> Vec<Input> {
        let mut state = self.state();
        state.messages = (0, 0);
        state.inputs.drain(..).map(|(_, input)| input).collect()
    }
}

#[cfg(all(test, feature = "surface-snapshots"))]
#[test]
fn snapshot_waits_for_the_draw_after_arguments_even_with_a_picture_in_flight() {
    let inbox = Inbox::default();
    inbox.resize(([1, 1], 2.));
    assert!(inbox.wait(None).unwrap().draw.is_some());
    inbox.push(Input::Args(vec![75]));
    let read = inbox.snapshot().unwrap();
    inbox.state().unpainted = true;
    inbox.complete([1, 1], Some([40, 0, 0, 255].into()));
    assert!(matches!(
        read.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));
    let blocked = inbox.wait(None).unwrap();
    assert!(matches!(blocked.inputs[0].1, Input::Args(_)));
    assert!(blocked.draw.is_none());
    inbox.painted(1);
    assert!(inbox.wait(None).unwrap().draw.is_some());
    inbox.complete([1, 1], Some([75, 0, 0, 255].into()));
    let fresh = read.try_recv().unwrap();
    assert_eq!(&*fresh.rgba, &[75, 0, 0, 255]);
    inbox.painted(1);
    let idle = inbox.snapshot().unwrap();
    assert!(inbox.wait(None).unwrap().draw.is_some());
    inbox.complete([1, 1], None);
    assert!(Arc::ptr_eq(&fresh.rgba, &idle.try_recv().unwrap().rgba));
    let hidden = inbox.snapshot().unwrap();
    inbox.suspend();
    assert!(inbox.snapshot().is_none());
    assert!(matches!(
        hidden.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Disconnected)
    ));
}

fn messages(
    inbox: &Arc<Inbox>,
    mut take: impl FnMut(Told) -> Option<String>,
    mut say: impl FnMut(Said),
) -> Result<(), String> {
    while inbox.state().said < MESSAGES {
        let Some(text) = take(Told::Message) else {
            break;
        };
        say(Said::Message(inbox.message(text)));
    }
    take(Told::Error).map_or(Ok(()), Err)
}
#[cfg(all(test, feature = "surface-snapshots"))]
#[test]
fn failed_draw_with_full_queue_cannot_reuse_pixels() {
    let inbox = Arc::new(Inbox::default());
    inbox.resize(([1, 1], 1.));
    inbox.wait(None).unwrap();
    inbox.complete([1, 1], Some([1, 2, 3, 255].into()));
    let read = inbox.snapshot().unwrap();
    inbox.wait(None).unwrap();
    let _held: Vec<_> = (0..MESSAGES)
        .map(|_| inbox.message("queued".into()))
        .collect();
    let result = messages(
        &inbox,
        |kind| matches!(kind, Told::Error).then(|| "failed".into()),
        |_| panic!(),
    );
    if result.is_ok() {
        inbox.complete([1, 1], None);
    }
    inbox.close();
    assert!(read.try_recv().is_err());
    assert_eq!(result.unwrap_err(), "failed");
}
