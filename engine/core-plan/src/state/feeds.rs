//! Asks of `live` sources that the screen does not wait for (LLP 1016.004).
use super::*;
use exact_core::door::{CapabilityClass, Completion};
use exact_core_data::feeds::{Heard, Hearing};
use exact_core_data::{Capability, Target};

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    /// Ask feed `index` again. Nothing on screen changes, so no settlement runs.
    pub(super) fn ask_feed(&mut self, index: usize) -> Result<Vec<SlotsId>, ActionError> {
        let data = self.state.as_mut().and_then(|s| s.data.as_deref_mut());
        let data = data.ok_or(ActionError::MissingRouter)?;
        let work = data
            .feed_work(&self.plan, index)
            .ok_or(ActionError::MissingRouter)?;
        let core = &mut self.core;
        data.ask_feed(index, work, &mut |old| {
            core.turn(|turn| {
                if let Some(old) = old {
                    turn.cancel_work(old)?;
                }
                turn.issue_work()
            })
        })
        .map_err(ActionError::Core)?;
        Ok(Vec::new())
    }

    fn feed(&self, target: Target) -> Option<(&dyn exact_core_data::Book, usize)> {
        match target {
            Target::Resource(index) => Some((self.data()?, index)),
            _ => None,
        }
    }

    /// What a reply to `target` with this body is; none when its source is not live.
    pub fn hearing(&self, target: Target, body: Option<&[u8]>) -> Option<Hearing> {
        let (data, index) = self.feed(target)?;
        data.feed_hearing(index, body)
    }

    /// Whether resource `index` already holds `answer`.
    pub fn shows(&self, index: usize, answer: &Value) -> bool {
        (self.resource_value(index)).is_some_and(|v| exact_core_eval::equivalent(v, answer))
    }

    /// Whether a reply to `target` is kept from the screen: the `same` answer again, or a
    /// failure that may pass.
    pub fn hides_reply(&self, target: Target, same: bool) -> bool {
        self.feed(target)
            .is_some_and(|(data, index)| data.feed_hides(index, same))
    }

    /// Spend `cap` at `now` and leave the resource as it is.
    pub fn pass_over(&mut self, cap: Capability, now: Option<f64>) -> Result<(), ActionError> {
        self.sampled(now, ActionError::MissingRouter, |s| {
            let completion = Completion {
                class: CapabilityClass::Resource,
                seq: None,
            };
            (s.core.deliver(cap.record(), completion, |_| Ok(()))).map_err(ActionError::Core)?;
            if let Some(data) = s.data_mut() {
                data.spent(cap, None, Err(None));
            }
            Ok(())
        })
    }

    /// Schedule the ask that follows a reply to `target`.
    pub fn heard(&mut self, target: Target, heard: Heard<'_>) {
        let now = self.now_ms;
        if let (Target::Resource(index), Some(data)) = (target, self.data_mut()) {
            data.feed_heard(index, heard, now);
        }
    }

    /// Stop asking while the page is hidden, and ask at once on its return. Answers whether
    /// the next deadline moved.
    pub fn hide_feeds(&mut self, hidden: bool) -> bool {
        let now = self.now_ms;
        self.data_mut()
            .is_some_and(|data| data.hide_feeds(hidden, now))
    }
}
