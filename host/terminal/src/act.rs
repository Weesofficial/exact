//! The person's acts at the terminal (LLP 1123 D6). The interactive loop runs each key, click,
//! wheel turn and paste it reads as an act: every dispatch the act makes carries its mark, and
//! its end renews the session's budget of geometry corrections once its dispatches have landed.
//! A list's `reachstart` and `reachend` that the act's scroll reaches are its dispatches too.
//! What the act's handling runs that is not the person's carries no mark: the timers due before
//! it, a followed link's navigation and an image's `load` or `error`. A change of the terminal's
//! size is a native change, which renews the budget once its layout has settled and marks
//! nothing. A drive, a print and a test make no act and leave the budget
//! off, so there the geometry facts keep the chain rule.

use crate::host::Host;
use exact_runner::{DataSource, Event};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

impl<D: DataSource> Host<D> {
    /// The loop marks the person's acts: the session keeps one budget of geometry corrections,
    /// which only an identified independent input renews. The interactive boot calls it before
    /// its first layout.
    pub fn mark_inputs(&mut self) {
        self.runner.mark_inputs(true);
    }

    /// Run `f`, the host's handling of one input the person made, as their act, then end it.
    pub fn person<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let was = std::mem::replace(&mut self.act, true);
        let out = f(self);
        self.act = was;
        if !was {
            self.end_act();
        }
        out
    }

    /// The terminal changed size, which only the person does: the change renews the budget
    /// once its layout has settled, and lends what it starts no lineage (LLP 1123 D6).
    pub fn resized(&mut self, cols: usize, rows: usize) {
        self.resize(cols, rows);
        self.end_act();
    }

    /// Run `f`, work within the person's act that is not theirs: its dispatches carry no mark,
    /// and it ends no act.
    pub(crate) fn outside_act<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let act = std::mem::take(&mut self.act);
        let out = f(self);
        self.act = act;
        out
    }

    /// End the act through the timed dispatch, behind everything it dispatched, then compare
    /// the geometry facts at the layout the act left once the end has landed.
    fn end_act(&mut self) {
        let Some(&root) = self.runner.roots().first() else {
            return;
        };
        let now = self.input_now();
        let ended = Arc::new(AtomicBool::new(false));
        let landed = Arc::clone(&ended);
        self.collections_end_act();
        let mut advanced =
            self.runner
                .dispatch_at_with_receipt(root, Event::ActEnd, now, move |_| {
                    landed.store(true, Ordering::Relaxed)
                });
        self.ending = Some(ended);
        // Due work that yields for its receipts to be applied holds the end behind it, a
        // refusal among it included: apply each batch and advance to the same cutoff again,
        // admitting no presentation wait before the end
        loop {
            if !advanced.receipts.is_empty() {
                self.after_commit();
            }
            if self.ended_act() || !advanced.needs_apply {
                return;
            }
            advanced = self.runner.advance_timed(now);
        }
    }

    /// Compare the geometry facts once an act's end has landed, wherever it landed: the
    /// renewal delivers what is owed, at the same layout count where the act laid out nothing,
    /// and lays out again only for what that publishes. Whether no act's end is pending.
    pub(crate) fn ended_act(&mut self) -> bool {
        match &self.ending {
            Some(ended) if ended.load(Ordering::Relaxed) => self.ending = None,
            Some(_) => return false,
            None => return true,
        }
        if self.refreshed_geometry() {
            self.after_commit();
        }
        true
    }
}

#[cfg(test)]
#[path = "act_tests.rs"]
mod tests;
