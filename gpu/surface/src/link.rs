use crate::steps::Steps;
use crate::{Input, Key, Modifiers, Refusal, Rows};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The most messages that wait for the app at once.
pub const MAX_MESSAGES: usize = 64;
/// The most bytes that they hold together.
pub const MAX_MESSAGE_BYTES: usize = 65_536;

/// The app has not taken the messages before this one, and there is no room for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;
impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "At most {MAX_MESSAGES} messages and {MAX_MESSAGE_BYTES} bytes wait for the app. Send this one later."
        )
    }
}
impl std::error::Error for Full {}
impl From<Full> for Refusal {
    fn from(full: Full) -> Self {
        full.to_string().into()
    }
}

/// Receives the rows of a surface texture while the frame thread holds the reply.
#[cfg(feature = "capture")]
pub type Capture = Box<dyn FnOnce(u32, u32, &[u8]) + Send>;

/// A key or an edit that waits for the frame thread.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    Key {
        code: String,
        key: String,
        down: bool,
        modifiers: Modifiers,
    },
    #[cfg(feature = "edits")]
    Edit(crate::Edit),
}
impl From<Key<'_>> for Typed {
    fn from(key: Key<'_>) -> Self {
        Self::Key {
            code: key.code.into(),
            key: key.key.into(),
            down: key.down,
            modifiers: key.modifiers,
        }
    }
}
impl Typed {
    pub fn input(&self) -> Input<'_> {
        match self {
            &Self::Key {
                ref code,
                ref key,
                down,
                modifiers,
            } => Input::Key(Key {
                key,
                modifiers,
                ..Key::new(code, down)
            }),
            #[cfg(feature = "edits")]
            Self::Edit(edit) => Input::Edit(edit),
        }
    }
    #[cfg(feature = "edits")]
    fn edit_bytes(&self) -> usize {
        match self {
            Self::Edit(crate::Edit::Compose { text, .. } | crate::Edit::Commit(text)) => text.len(),
            _ => 0,
        }
    }
}

/// What a mount's host and its frame thread pass each other. Neither waits for the other.
#[doc(hidden)]
#[derive(Clone)]
pub struct Link {
    passed: Arc<Mutex<Passed>>,
    /// Tells the host that a message waits.
    tell: Arc<dyn Fn() + Send + Sync>,
}
#[cfg(any(windows, test, feature = "test-files"))]
type Open = dyn Fn(&str) -> Result<std::fs::File, Refusal> + Send + Sync;

#[derive(Default)]
struct Passed {
    #[cfg(any(windows, test, feature = "test-files"))]
    open: Option<Arc<Open>>,
    #[cfg(feature = "capture")]
    captures: Vec<Capture>,
    #[cfg(feature = "capture")]
    captures_paused: bool,
    /// The newest arguments, as [`Args::read`](crate::Args::read) takes them.
    args: Option<Vec<u8>>,
    /// Whether the frame thread has yet to take them.
    fresh: bool,
    messages: VecDeque<String>,
    bytes: usize,
    steps: Steps,
    typed: Vec<Typed>,
    /// The codes of the keys that are down.
    held: Vec<String>,
    #[cfg(feature = "text-cursor")]
    cursor: Option<[f32; 3]>,
    described: Option<Rows>,
    read: bool,
    /// Whether the last reader has stopped since the last frame.
    stopped: bool,
}
impl Link {
    pub fn new(tell: Arc<dyn Fn() + Send + Sync>) -> Self {
        let passed = Arc::default();
        Self { passed, tell }
    }
    #[cfg(any(windows, test, feature = "test-files"))]
    pub fn set_file_opener(
        &self,
        open: impl Fn(&str) -> Result<std::fs::File, Refusal> + Send + Sync + 'static,
    ) {
        self.passed().open = Some(Arc::new(open));
    }
    #[cfg(any(windows, test, feature = "test-files"))]
    pub(crate) fn open_granted_file(&self, name: &str) -> Result<std::fs::File, Refusal> {
        let open = self
            .passed()
            .open
            .clone()
            .ok_or("Open app files in a mounted Windows canvas.")?;
        open(name)
    }
    fn passed(&self) -> MutexGuard<'_, Passed> {
        self.passed.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Keeps the newest arguments, and answers whether they differ from the ones before.
    pub fn set_args(&self, args: &[u8]) -> bool {
        let mut passed = self.passed();
        let differ = passed.args.as_deref() != Some(args);
        if differ {
            passed.args = Some(args.into());
            passed.fresh = true;
        }
        differ
    }
    /// The arguments that came since the last call.
    pub fn take_args(&self) -> Option<Vec<u8>> {
        let mut passed = self.passed();
        std::mem::take(&mut passed.fresh).then(|| passed.args.clone())?
    }
    #[cfg(feature = "capture")]
    pub fn capture(&self, receive: Capture) {
        let mut passed = self.passed();
        if !passed.captures_paused {
            passed.captures.push(receive);
        }
    }
    /// A paused mount gets no frame to take requests. Drop them outside the lock
    /// because a receiver may call back into the host on cancellation.
    #[cfg(feature = "capture")]
    pub fn pause_captures(&self, paused: bool) {
        let mut passed = self.passed();
        passed.captures_paused = paused;
        if paused {
            let cancelled = std::mem::take(&mut passed.captures);
            drop(passed);
            drop(cancelled);
        }
    }
    #[cfg(feature = "capture")]
    pub fn take_captures(&self) -> Vec<Capture> {
        std::mem::take(&mut self.passed().captures)
    }
    /// Adds a contact, hover, wheel or pinch step to those that wait. It takes no place in the
    /// mount's queue.
    pub fn step(&self, step: Input<'_>) {
        self.passed().steps.add(step);
    }
    pub fn take_steps(&self) -> Vec<Input<'static>> {
        self.passed().steps.take()
    }
    /// Adds a key to those that wait, and answers whether the surface hears it. A press leaves the
    /// last slot free, and the release of a press that waits or was taken always finds room.
    pub fn key(&self, key: Key<'_>) -> bool {
        let mut passed = self.passed();
        let held = passed.held.iter().position(|code| code == key.code);
        match held {
            Some(at) if !key.down => drop(passed.held.swap_remove(at)),
            None if !key.down => return false,
            _ if passed.typed.len() >= MAX_MESSAGES - 1 => return held.is_some(),
            Some(_) => {}
            None => passed.held.push(key.code.into()),
        }
        passed.typed.push(key.into());
        true
    }
    /// End the responder's presses in typing order, even if the frame has yet to take them.
    pub fn release_keys(&self) -> bool {
        let mut passed = self.passed();
        let any = !passed.held.is_empty();
        while let Some(code) = passed.held.pop() {
            passed.typed.push(Typed::Key {
                code,
                key: String::new(),
                down: false,
                modifiers: Modifiers::default(),
            });
        }
        any
    }

    /// Keys and edits wait in order. A cancel always finds room, for when the editor leaves, and
    /// one after another adds nothing.
    #[cfg(feature = "edits")]
    pub fn edit(&self, edit: crate::Edit) -> bool {
        let mut passed = self.passed();
        let edit = Typed::Edit(edit);
        let cancel = edit == Typed::Edit(crate::Edit::Commit(String::new()));
        if cancel && passed.typed.last() == Some(&edit) {
            return true;
        }
        let waiting: usize = passed.typed.iter().map(Typed::edit_bytes).sum();
        if !cancel && passed.typed.len() >= MAX_MESSAGES - 1
            || edit.edit_bytes() > MAX_MESSAGE_BYTES - waiting
        {
            return false;
        }
        passed.typed.push(edit);
        true
    }

    /// Takes the keys and edits that wait. While the surface is `away`, a press and what follows it
    /// go on waiting: the host sent them after the focus or the window that is still on its way.
    pub fn take_typed(&self, away: bool) -> Vec<Typed> {
        let typed = &mut self.passed().typed;
        let press = |typed: &Typed| matches!(typed, Typed::Key { down: true, .. });
        let end = typed.iter().position(|typed| away && press(typed));
        let end = end.unwrap_or(typed.len());
        typed.drain(..end).collect()
    }

    #[cfg(feature = "text-cursor")]
    pub(crate) fn set_text_cursor(&self, [x, y]: [f32; 2], height: f32) {
        let cursor = [x, y, height];
        if height > 0.0
            && cursor.into_iter().all(f32::is_finite)
            && self.passed().cursor.replace(cursor) != Some(cursor)
        {
            (self.tell)();
        }
    }

    #[cfg(feature = "text-cursor")]
    pub fn text_cursor(&self) -> Option<[f32; 3]> {
        self.passed().cursor
    }

    pub(crate) fn describe(&self, rows: Rows) {
        let rows = rows.cut();
        let mut passed = self.passed();
        // A service can stop while a frame is drawing.
        if rows.height > 0.0 && !passed.read {
            return;
        }
        passed.described = Some(rows);
        drop(passed);
        (self.tell)();
    }
    /// The text that the surface described last, if it is a new one.
    pub fn take_description(&self) -> Option<String> {
        self.take_rows().map(|rows| rows.text)
    }
    /// The same text with its line and selection information.
    pub fn take_rows(&self) -> Option<Rows> {
        self.passed().described.take()
    }
    /// A change in whether a service reads the canvas asks the host for a draw.
    pub fn read(&self, read: bool) -> bool {
        let mut passed = self.passed();
        if !read
            && passed
                .described
                .as_ref()
                .is_some_and(|rows| rows.height > 0.0)
        {
            passed.described = None;
        }
        passed.stopped |= !read;
        std::mem::replace(&mut passed.read, read) != read
    }
    /// What the next frame says after one that said `seen`. A reader that stopped and started
    /// between two frames is new, so one frame says that nobody reads.
    pub(crate) fn is_read(&self, seen: bool) -> bool {
        let passed = self.passed();
        passed.read && !(seen && passed.stopped)
    }
    /// The same, for the frame that is drawn now.
    pub(crate) fn take_read(&self, seen: bool) -> bool {
        let mut passed = self.passed();
        let stopped = std::mem::take(&mut passed.stopped);
        passed.read && !(seen && stopped)
    }
    pub(crate) fn send(&self, text: String) -> Result<(), Full> {
        let mut passed = self.passed();
        let bytes = passed.bytes + text.len();
        if passed.messages.len() == MAX_MESSAGES || bytes > MAX_MESSAGE_BYTES {
            return Err(Full);
        }
        passed.bytes = bytes;
        passed.messages.push_back(text);
        drop(passed);
        (self.tell)();
        Ok(())
    }
    pub fn has_message(&self) -> bool {
        !self.passed().messages.is_empty()
    }
    /// The oldest message that waits.
    pub fn take_message(&self) -> Option<String> {
        let mut passed = self.passed();
        let text = passed.messages.pop_front()?;
        passed.bytes -= text.len();
        Some(text)
    }
}

#[cfg(all(test, feature = "text-cursor"))]
#[test]
fn only_a_new_insertion_point_wakes_the_host() {
    let (tell, heard) = std::sync::mpsc::channel();
    let link = Link::new(Arc::new(move || tell.send(()).unwrap()));
    assert_eq!(link.text_cursor(), None);
    for (at, height) in [
        ([2., 3.], 14.),
        ([2., 3.], 14.),
        ([2., 3.], 18.),
        ([f32::NAN, 3.], 14.),
        ([1., 2.], 0.),
    ] {
        link.set_text_cursor(at, height);
    }
    assert_eq!(heard.try_iter().count(), 2);
    assert_eq!(link.text_cursor(), Some([2., 3., 18.]));
}
