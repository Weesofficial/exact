//! How the values of a provider's stream reach the session's page (LLP 1271.008 D8).
use super::{complete, from_json, Json, Session, Shape};
use crate::answer::{Mail, Mailbox};
use exact_engine_api::{CallFailure, CallFailureKind};
use exact_module_schema::StreamContract;
use exact_plan::Value;
use std::sync::{Arc, Mutex};

// `next` is for a host that has a thread for each stream.
#[allow(dead_code)]
#[path = "../../../../modules/rust-runtime/stream.rs"]
mod line;
pub(super) use line::Output as Outlet;
pub type Sender<T> = line::TypedSender<T, Output>;

/// Why a stream that ended with nothing to show has failed for the page.
pub(super) const NO_VALUE: &str = "the stream ended without a value";

/// What a stream's senders and the page share.
pub(crate) struct Line {
    values: line::Line,
    shape: Shape,
}

impl Line {
    pub fn new(policy: StreamContract, shape: Shape) -> Self {
        let (capacity, lossless) = policy.limit();
        let values = line::Line::new(capacity, lossless);
        Self { values, shape }
    }

    /// The waiting values, and the number of the first since the stream began.
    pub fn take(&self) -> (u64, Vec<Result<Value, String>>) {
        let (first, values) = self.values.take();
        let values = values.iter().map(|value| from_json(value, &self.shape));
        (first, values.collect())
    }

    /// One value if any waits, for `app.ts`, which asks for each.
    #[cfg(feature = "script-worker")]
    pub fn pop(&self) -> Option<Result<Value, String>> {
        let value = self.values.pop()?;
        Some(from_json(&value, &self.shape))
    }

    /// The page reads no more. Call it without the session's lock: a hook can drop a sender.
    pub fn close(&self) {
        self.values.close();
    }
}

/// The provider's end of a stream. The last sender dropped ends it.
pub struct Output {
    pub(super) line: Arc<Line>,
    pub(super) mailbox: Arc<Mailbox>,
    pub(super) session: Arc<Mutex<Session>>,
    pub(super) key: u64,
}

impl<T: Into<Json>> Sender<T> {
    /// A producer that cannot pause ends a full lossless stream after its queued values.
    pub fn send_or_fail(&self, value: T) -> bool {
        self.output.enqueue(value.into(), false)
    }

    /// End this read after its queued values.
    pub fn fail(self, reason: &str) {
        self.output.fail(reason);
    }
}

impl Output {
    fn fail(&self, reason: &str) {
        self.line.values.end();
        let result = self
            .session
            .lock()
            .unwrap()
            .finish(self.key, Err(reason.into()));
        if let Some((answer, Err(message))) = result {
            let code = (message == "OverflowError").then(|| message.clone());
            answer.complete(Err(CallFailure::with_source_code(
                CallFailureKind::Unavailable,
                message,
                code,
            )));
        }
    }

    fn enqueue(&self, value: Json, wait: bool) -> bool {
        let first = self.line.values.enqueue(value, wait);
        if first.is_none() && !wait && !self.line.values.closed() {
            self.fail("OverflowError");
        }
        if first == Some(true) {
            let mail = Mail::Sent(self.key, self.line.clone());
            self.mailbox.put(mail);
        }
        first.is_some()
    }
}

impl line::Output for Output {
    fn send(&self, value: Json) -> bool {
        self.enqueue(value, true)
    }

    fn closed(&self) -> bool {
        self.line.values.closed()
    }

    fn on_close(&self, hook: line::Hook) {
        self.line.values.on_close(hook)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        let last = self.line.values.end();
        let last = last.ok_or_else(|| NO_VALUE.into());
        complete(&self.session, self.key, last);
    }
}

#[cfg(test)]
pub(super) mod tests;
