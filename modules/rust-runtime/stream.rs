//! The values that a provider's stream sends to the page (LLP 1271.008 D8). The host on Linux and
//! Windows compiles this file, and the build compiles it into an app's own provider for Android
//! and Windows (LLP 1172.008.003 D3), so it uses only `std`. `super::Json` is the value that each
//! one sends.
use super::Json;
use std::{
    collections::VecDeque,
    marker::PhantomData,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
};

#[derive(Default)]
struct State {
    waiting: VecDeque<Json>,
    /// How many values `take` has given, and the last of them.
    taken: u64,
    last: Option<Json>,
    ended: bool,
    closed: bool,
    hooks: Vec<Hook>,
}

/// What a sender does when the page closes the stream.
pub type Hook = Box<dyn FnOnce() + Send>;

/// What a stream's senders and the page share.
pub struct Line {
    state: Mutex<State>,
    changed: Condvar,
    capacity: usize,
    lossless: bool,
}

impl Line {
    pub fn new(capacity: u32, lossless: bool) -> Self {
        Self {
            state: Mutex::default(),
            changed: Condvar::new(),
            capacity: capacity.max(1) as usize,
            lossless,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        let woken = self.changed.wait(state);
        woken.unwrap_or_else(PoisonError::into_inner)
    }

    /// Add a value by the policy of the stream. True if none waited before, and none once the page
    /// has closed the stream.
    pub fn send(&self, value: Json) -> Option<bool> {
        self.enqueue(value, true)
    }

    /// End a lossless stream on overflow when the producer cannot wait for the page.
    pub fn enqueue(&self, value: Json, wait: bool) -> Option<bool> {
        let mut state = self.state();
        while self.lossless && !state.closed && !state.ended && state.waiting.len() == self.capacity
        {
            if !wait {
                state.ended = true;
                self.changed.notify_all();
                return None;
            }
            state = self.wait(state);
        }
        if state.closed || state.ended {
            return None;
        }
        let first = state.waiting.is_empty();
        if state.waiting.len() == self.capacity {
            state.waiting.pop_front();
        }
        state.waiting.push_back(value);
        drop(state);
        if first {
            self.changed.notify_all();
        }
        Some(first)
    }

    pub fn closed(&self) -> bool {
        self.state().closed
    }

    /// Run `hook` when the page closes the stream, or now if it has.
    pub fn on_close(&self, hook: Hook) {
        let mut state = self.state();
        if !state.closed {
            state.hooks.push(hook);
            return;
        }
        drop(state);
        hook();
    }

    /// The waiting values, and the number of the first since the stream began.
    pub fn take(&self) -> (u64, VecDeque<Json>) {
        let mut state = self.state();
        let first = state.taken + 1;
        let values = std::mem::take(&mut state.waiting);
        state.taken += values.len() as u64;
        if let Some(last) = values.back() {
            state.last = Some(last.clone());
        }
        drop(state);
        self.changed.notify_all();
        (first, values)
    }

    /// Wait for one value. None once the stream has closed, or has ended and every value is taken.
    pub fn next(&self) -> Option<Json> {
        let mut state = self.state();
        while state.waiting.is_empty() && !state.ended && !state.closed {
            state = self.wait(state);
        }
        let value = state.waiting.pop_front();
        drop(state);
        self.changed.notify_all();
        value
    }

    /// One value if any waits, for a reader that asks for each.
    pub fn pop(&self) -> Option<Json> {
        let value = self.state().waiting.pop_front()?;
        self.changed.notify_all();
        Some(value)
    }

    /// The page reads no more. Call it without a lock that a hook can need, such as the session's:
    /// a hook can drop a sender.
    pub fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        state.waiting.clear();
        let hooks = std::mem::take(&mut state.hooks);
        drop(state);
        self.changed.notify_all();
        for hook in hooks {
            let _ = catch_unwind(AssertUnwindSafe(hook));
        }
    }

    /// No sender is left, so no hook has a reader to hear of. Gives the last value of all.
    pub fn end(&self) -> Option<Json> {
        let mut state = self.state();
        state.ended = true;
        let last = state.waiting.back().cloned().or_else(|| state.last.take());
        let hooks = std::mem::take(&mut state.hooks);
        drop(state);
        self.changed.notify_all();
        drop(hooks);
        last
    }
}

/// The host's side of the senders. The last sender drops it, which ends the stream.
pub trait Output: Send + Sync {
    /// False once the page has closed the stream.
    fn send(&self, value: Json) -> bool;
    fn closed(&self) -> bool;
    fn on_close(&self, hook: Hook);
}

/// Sends the values of one stream to the page. Keep it in the provider or move it to a thread.
/// The stream ends when its last clone is dropped.
pub type Sender<T> = TypedSender<T, dyn Output>;

pub struct TypedSender<T, O: Output + ?Sized> {
    pub(super) output: Arc<O>,
    values: PhantomData<fn(T)>,
}

impl<T, O: Output + ?Sized> Clone for TypedSender<T, O> {
    fn clone(&self) -> Self {
        Self::new(self.output.clone())
    }
}

impl<T, O: Output + ?Sized> TypedSender<T, O> {
    pub(crate) fn new(output: Arc<O>) -> Self {
        let values = PhantomData;
        Self { output, values }
    }

    /// Give the page a value. In a `lossless` stream this waits while the page has as many
    /// values to take as `module.contract` allows. In any other the oldest one gives way.
    /// It fails once the page has closed the stream.
    pub fn send(&self, value: T) -> Result<(), String>
    where
        T: Into<Json>,
    {
        match self.output.send(value.into()) {
            true => Ok(()),
            false => Err("the page no longer reads this stream".into()),
        }
    }

    /// Whether the page has closed the stream.
    pub fn closed(&self) -> bool {
        self.output.closed()
    }

    /// Run `hook` when the page closes the stream, or now if it has. Use it to wake a thread that
    /// waits for something else, and return soon: the page waits.
    pub fn on_close(&self, hook: impl FnOnce() + Send + 'static) {
        self.output.on_close(Box::new(hook));
    }
}
