//! When a resource over a `live` source is asked again, and what is on screen meanwhile
//! (LLP 1016.004).
use super::*;

/// From an answer that changed nothing to the next ask.
const UNCHANGED_MS: f64 = 1000.;
/// From an answer that changed something to the next ask.
const CHANGED_MS: f64 = 250.;
/// From the first failure in a row to the next ask. Each later one doubles it.
const RETRY_MS: f64 = 1000.;
const RETRY_MAX_MS: f64 = 30_000.;

/// What an ask came back with.
pub enum Heard<'a> {
    /// An answer, the bytes it was read from and whether it changed the resource.
    Answer(Option<&'a [u8]>, bool),
    /// A failure the next ask may not meet.
    Retry,
    /// A refusal the same request would meet again.
    Stop,
}

/// What a reply is before it is decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hearing {
    /// The answer to an ask the screen waits for.
    Open,
    /// The answer to an ask nobody sees.
    Quiet,
    /// The bytes already on screen.
    Unchanged,
    /// The answer to an ask that a write or a return to the screen replaced.
    Superseded,
}

/// The outstanding ask is the resource's `held.active`. With `due` also set, a newer ask
/// replaces it, and its answer is dropped.
struct Feed {
    resource: usize,
    due: Option<f64>,
    /// The outstanding ask is one the screen shows as pending.
    open: bool,
    /// The bytes of the answer on screen; none after a failure showed.
    body: Option<Box<[u8]>>,
    failures: u32,
}

#[derive(Default)]
pub(super) struct Feeds {
    rows: Vec<Feed>,
    hidden: bool,
}

impl Feeds {
    pub fn register(&mut self, resource: usize) {
        self.rows.push(Feed {
            resource,
            due: None,
            open: false,
            body: None,
            failures: 0,
        });
    }

    fn row(&mut self, resource: usize) -> Option<&mut Feed> {
        self.rows.iter_mut().find(|row| row.resource == resource)
    }

    pub fn due(&self) -> Option<(f64, Due)> {
        (self.rows.iter().filter(|_| !self.hidden))
            .filter_map(|row| Some((row.due?, Due::Feed(row.resource))))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
    }

    /// Settlement asked, answered or closed the resource. That replaces what the feed held.
    pub fn settled(&mut self, resource: usize, question: &Question, now: f64) {
        let Some(row) = self.row(resource) else {
            return;
        };
        row.open = question.pending();
        if !matches!(question, Question::Reuse { .. }) {
            // A compiled answer is as old as the build.
            row.due = matches!(question, Question::Baked { .. }).then_some(now);
            row.body = None;
            row.failures = 0;
        }
    }

    /// The feed's own ask went out.
    pub fn asked(&mut self, resource: usize) {
        if let Some(row) = self.row(resource) {
            row.due = None;
        }
    }

    /// What a reply to the outstanding ask of `resource` is; none when it is not live.
    pub fn hearing(&self, resource: usize, body: Option<&[u8]>) -> Option<Hearing> {
        let row = self.rows.iter().find(|row| row.resource == resource)?;
        Some(if row.due.is_some() {
            Hearing::Superseded
        } else if row.open {
            Hearing::Open
        } else if body.is_some() && row.body.as_deref() == body {
            Hearing::Unchanged
        } else {
            Hearing::Quiet
        })
    }

    /// Whether the reply to a quiet ask stays unseen: the answer already on screen, or the
    /// first failure in a row.
    pub fn hides(&self, resource: usize, same: bool) -> bool {
        (self.rows.iter()).any(|row| {
            let unseen = if same {
                row.body.is_some()
            } else {
                row.failures == 0
            };
            row.resource == resource && !row.open && unseen
        })
    }

    pub fn heard(&mut self, resource: usize, heard: Heard<'_>, now: f64) {
        let Some(row) = self.row(resource) else {
            return;
        };
        let open = core::mem::take(&mut row.open);
        let wait = match heard {
            Heard::Answer(body, changed) => {
                row.failures = 0;
                if let Some(body) = body.filter(|body| row.body.as_deref() != Some(body)) {
                    row.body = Some(body.into());
                }
                // The first answer to an open ask is news to the screen, not to the server.
                Some(if changed && !open {
                    CHANGED_MS
                } else {
                    UNCHANGED_MS
                })
            }
            Heard::Retry => {
                let doubled = RETRY_MS * f64::from(1u32 << row.failures.min(5));
                row.failures += 1;
                if row.failures > 1 {
                    row.body = None;
                }
                Some(doubled.min(RETRY_MAX_MS))
            }
            Heard::Stop => {
                row.body = None;
                None
            }
        };
        row.due = wait.map(|wait| now + wait);
    }

    /// A send started or settled. Every answer still out may predate it.
    pub fn wrote(&mut self, settled: bool, active: impl Fn(usize) -> bool, now: f64) {
        for row in &mut self.rows {
            if settled && (row.due.is_some() || active(row.resource)) {
                row.due = Some(now);
            } else if !settled && !row.open && active(row.resource) {
                row.due.get_or_insert(now + UNCHANGED_MS);
            }
        }
    }

    /// Stop asking while nothing is on screen, and ask at once on return. Answers whether
    /// the next deadline moved.
    pub fn set_hidden(&mut self, hidden: bool, active: impl Fn(usize) -> bool, now: f64) -> bool {
        if self.rows.is_empty() || core::mem::replace(&mut self.hidden, hidden) == hidden {
            return false;
        }
        for row in self.rows.iter_mut().filter(|_| !hidden) {
            if row.due.is_some() || !row.open && active(row.resource) {
                row.due = Some(now);
            }
        }
        true
    }
}
