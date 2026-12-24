//! Replies to resources over `live` sources (LLP 1016.004).
use super::*;
use exact_core::{door::DoorVerdict, CoreVerdict};
use exact_core_plan::{ActionError, Heard, Hearing, WorkCapability, WorkTarget};

/// A live read's reply, from its arrival until the next ask is scheduled.
pub(super) struct Reading {
    target: WorkTarget,
    /// The bytes of a 2xx answer.
    body: Option<Box<[u8]>>,
    quiet: bool,
    /// The next ask can meet a different outcome.
    passing: bool,
    changed: bool,
}

/// RFC 9110 15.5.9 and 15.6, and RFC 6585 4: the statuses a later request may not meet.
fn passing(reply: &Reply) -> bool {
    match reply {
        Reply::Response { status, .. } => {
            matches!(status, 200..=299 | 408 | 429 | 500..=599)
        }
        Reply::Failed { kind, .. } => *kind != FailureKind::Refused,
        _ => false,
    }
}

impl Reading {
    /// Read `reply` before it is decoded. `Err` is the verdict of a reply that changes nothing.
    pub fn open<const DATA: bool, const SELECT: u32>(
        session: &mut Session<DATA, SELECT>,
        cap: WorkCapability,
        target: WorkTarget,
        reply: Option<&Reply>,
        now: impl FnOnce() -> Option<f64>,
    ) -> Result<Option<Self>, Verdict> {
        let Some(reply) = reply else {
            return Ok(None);
        };
        let body = match reply {
            Reply::Response {
                status: 200..=299,
                body,
                ..
            } => Some(&body[..]),
            _ => None,
        };
        let Some(hearing) = session.hearing(target, body) else {
            return Ok(None);
        };
        if matches!(hearing, Hearing::Unchanged | Hearing::Superseded) {
            pass_over(session, cap, now())?;
            if hearing == Hearing::Unchanged {
                session.heard(target, Heard::Answer(None, false));
            }
            return Err(Verdict::Accepted);
        }
        Ok(Some(Self {
            target,
            body: body.map(Into::into),
            quiet: hearing == Hearing::Quiet,
            passing: passing(reply),
            changed: false,
        }))
    }

    /// Compare the decoded answer with what is on screen. `Err` is the verdict of a reply
    /// that stays unseen.
    pub fn decoded<const DATA: bool, const SELECT: u32>(
        &mut self,
        session: &mut Session<DATA, SELECT>,
        cap: WorkCapability,
        answer: Option<&exact_plan::Value>,
        now: impl FnOnce() -> Option<f64>,
    ) -> Result<(), Verdict> {
        if let (Some(answer), WorkTarget::Resource(index)) = (answer, self.target) {
            self.changed = !session.shows(index, answer);
        }
        let same = answer.is_some() && !self.changed;
        let unseen = same || answer.is_none() && self.passing;
        if !(self.quiet && unseen && session.hides_reply(self.target, same)) {
            return Ok(());
        }
        pass_over(session, cap, now())?;
        let heard = if same {
            Heard::Answer(self.body.as_deref(), false)
        } else {
            Heard::Retry
        };
        session.heard(self.target, heard);
        Err(Verdict::Accepted)
    }

    /// Schedule the next ask once the reply has settled.
    pub fn settled<const DATA: bool, const SELECT: u32>(
        self,
        session: &mut Session<DATA, SELECT>,
        answered: bool,
    ) {
        let heard = match (answered, self.passing) {
            (true, _) => Heard::Answer(self.body.as_deref(), self.changed),
            (false, true) => Heard::Retry,
            (false, false) => Heard::Stop,
        };
        session.heard(self.target, heard);
    }
}

fn pass_over<const DATA: bool, const SELECT: u32>(
    session: &mut Session<DATA, SELECT>,
    cap: WorkCapability,
    now: Option<f64>,
) -> Result<(), Verdict> {
    session.pass_over(cap, now).map_err(|error| match error {
        ActionError::Core(CoreVerdict::Door(DoorVerdict::Suspended)) => Verdict::Suspended,
        ActionError::Core(CoreVerdict::Door(_)) => Verdict::UnknownCapability,
        _ => Verdict::QueueFull,
    })
}
