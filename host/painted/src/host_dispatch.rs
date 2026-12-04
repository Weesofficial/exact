//! The host's dispatches into the runner, and the person's acts (LLP 1123 D6). A shell that
//! marks its input runs each input the person makes in its window as their act
//! ([`crate::Presenter::person`]): every dispatch the act makes carries its mark, and its end
//! renews the session's budget of geometry corrections once its dispatches have landed. Only
//! such a shell turns the budget on (`Services::marking_acts`); headless, under the agent and in
//! tests nothing is marked, and the geometry facts keep the chain rule.

use super::Host;
use exact_kernel::ViewId;
use exact_runner::{DataSource, Event, Timed};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Whether the shell marks the person's acts, whether one is being made, and whether a change of
/// the person's is to end with a renewal of the budget.
#[derive(Default)]
pub(crate) struct Acts {
    marked: bool,
    open: bool,
    renewing: bool,
    /// The end of the last act or change, while the runner still holds it.
    held_end: Option<Arc<AtomicBool>>,
}

impl<D: DataSource> Host<D> {
    /// The shell marks the person's acts: the session keeps one budget of geometry corrections,
    /// which only an identified independent input renews. The boot calls it before its first
    /// delivery.
    pub(crate) fn mark_inputs(&mut self) {
        self.acts.marked = true;
        self.runner.mark_inputs(true);
    }

    /// Whether the shell marks the person's acts, which a host that replaces this one keeps.
    pub(crate) fn marks_acts(&self) -> bool {
        self.acts.marked
    }

    /// Whether a person's act may open: the shell marks them and no act or change of the person's
    /// is under way, which ends once.
    pub(crate) fn may_open_act(&self) -> bool {
        self.acts.marked && !self.acts.open && !self.acts.renewing
    }

    /// Open the person's act, which ends with a renewal.
    pub(crate) fn open_act(&mut self) {
        self.acts.open = self.acts.marked;
        self.renew_at_end(true);
    }

    /// Whether the person's act or change under way ends with a renewal of the budget, from its
    /// start until its end has landed or, for a change the presenter refuses, it is dropped.
    pub(crate) fn renew_at_end(&mut self, renewing: bool) {
        self.acts.renewing = self.acts.marked && renewing;
    }

    /// Whether the person's act or change under way, or an end the runner still holds, is to renew
    /// a spent budget: a geometry delivery before that end lands could publish nothing.
    pub(crate) fn renewal_due(&self) -> bool {
        let held = (self.acts.held_end.as_ref()).is_some_and(|e| !e.load(Ordering::Relaxed));
        (self.acts.renewing || held) && self.runner.geometry_spent()
    }

    /// The act's end the runner still holds after its advance, which lands at a later one.
    pub(crate) fn keep_held_end(&mut self, ended: Option<Arc<AtomicBool>>) {
        self.acts.held_end = ended.filter(|e| !e.load(Ordering::Relaxed));
    }

    /// Close the act and send its end through the timed dispatch, once, behind everything the
    /// runner holds: what the advance returned, and whether the end has landed. Due work that
    /// yields for its receipts to be applied holds the end behind it, a refusal among it
    /// included; the presenter applies each batch and advances again.
    pub(crate) fn close_act(
        &mut self,
        now_ms: f64,
    ) -> Option<(exact_runner::Advanced, Arc<AtomicBool>)> {
        self.acts.open = false;
        let root = *self.runner.roots().first()?;
        let ended = Arc::new(AtomicBool::new(false));
        let landed = Arc::clone(&ended);
        let mark = move |_| landed.store(true, Ordering::Relaxed);
        let advanced = (self.runner).dispatch_at_with_receipt(root, Event::ActEnd, now_ms, mark);
        Some((advanced, ended))
    }

    /// Set the act aside while the host dispatches what layout observed, which is no dispatch
    /// of the person's: whether one was open.
    pub(crate) fn suspend_act(&mut self) -> bool {
        std::mem::replace(&mut self.acts.open, false)
    }

    pub(crate) fn resume_act(&mut self, open: bool) {
        self.acts.open = open;
    }

    /// Whether the person's act is being made: a dispatch that bypasses [`Host::dispatch_at`]
    /// marks its event by this.
    pub(crate) fn in_act(&self) -> bool {
        self.acts.open
    }

    /// A real path arriving at the `open-file` field becomes the document
    /// path for an app granted `fs.read doc:/` (LLP 1069.010 D1).
    fn document_value(&self, view: ViewId, event: Event) -> Event {
        let Event::Change(exact_runner::ControlValue::Text(path)) = &event else {
            return event;
        };
        let open_file = self
            .runner
            .kernel()
            .node(view)
            .is_some_and(|n| n.props.str(exact_kernel::PropId::TestId) == Some("open-file"));
        let granted = self.runner.covers("fs.read", "doc:/");
        match open_file && granted {
            true => match exact_data::documents::open_route(path, 0) {
                Some(doc) => Event::Change(exact_runner::ControlValue::Text(doc)),
                None => event,
            },
            false => event,
        }
    }

    /// Deliver an event at the app's clock (milliseconds). A refusal is the
    /// error; the tree is untouched (as the kernel was).
    pub fn dispatch_at(&mut self, view: ViewId, event: Event, now_ms: f64) -> Option<String> {
        self.dispatch_at_with(view, event, now_ms, None)
    }

    /// [`Self::dispatch_at`], telling `committed` what the event's own dispatch committed
    /// ([`exact_runner::InputCommit`]), whether a handler runs or not. A refusal here drops it uncalled,
    /// as the runner does a held event's when it is dropped.
    pub(crate) fn dispatch_at_with(
        &mut self,
        view: ViewId,
        event: Event,
        now_ms: f64,
        committed: Option<Box<dyn FnOnce(exact_runner::InputCommit) + Send>>,
    ) -> Option<String> {
        let event = self.document_value(view, event);
        let pan = matches!(event, Event::Pan(..));
        let pan_release = matches!(event, Event::PanRelease(..));
        let press = matches!(event, Event::Press | Event::PressWith(_));
        let refused = |host: &Self, dialog| {
            let refusal = if host.neutral_dialog_invoker(view) {
                None
            } else {
                host.navigation.refusal(host.runner.kernel(), view, dialog)
            };
            refusal.filter(|_| press).map(str::to_string)
        };
        if let Some(refusal) = refused(self, false) {
            self.log(refusal.clone());
            return Some(refusal);
        }
        self.now_ms = now_ms.max(self.now_ms);
        if let Some(refusal) = refused(self, true) {
            self.log(refusal.clone());
            return Some(refusal);
        }
        let reveal = discrete_reveal_cause(&event);
        // At the event's time: an action's `performanceNow()` is the host's (LLP 1096 D3).
        // The checks above read the event as it is; the person's act marks it for the runner.
        let event = event.acted(self.acts.open);
        let this_pan = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let a = crate::traced(c"exact dispatch", || {
            if pan || pan_release {
                let flag = std::sync::Arc::clone(&self.pan_state);
                let this_pan_cb = std::sync::Arc::clone(&this_pan);
                let pending = std::sync::Arc::clone(&self.pending_pan_releases);
                if pan_release {
                    pending.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                self.runner
                    .dispatch_at_with_receipt(view, event, self.now_ms, move |ic| {
                        if pan && matches!(ic, exact_runner::InputCommit::Committed { .. }) {
                            this_pan_cb.store(true, std::sync::atomic::Ordering::Relaxed);
                            flag.fetch_or(
                                crate::host::PAN_COMMITTED,
                                std::sync::atomic::Ordering::Relaxed,
                            );
                        } else if pan_release {
                            pending.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                            flag.fetch_or(
                                crate::host::PAN_RELEASE_DONE,
                                std::sync::atomic::Ordering::Relaxed,
                            );
                        }
                        if let Some(cb) = committed {
                            cb(ic);
                        }
                    })
            } else {
                match committed {
                    Some(committed) => {
                        self.runner
                            .dispatch_at_with_receipt(view, event, self.now_ms, committed)
                    }
                    None => self.runner.dispatch_at(view, event, self.now_ms),
                }
            }
        });
        self.pan_dispatch = pan && this_pan.load(std::sync::atomic::Ordering::Relaxed);
        let err = self.commit(&a.receipts, a.error.map(|e| format!("{e:?}")));
        self.pan_dispatch = false;
        if err.is_none() && !a.receipts.is_empty() {
            if let Some(cause) = reveal {
                self.reveal_cause = Some(cause);
            }
        }
        err
    }

    /// [`Self::dispatch_at`] with nothing the clock owes run first, for a target just
    /// checked (an image's `load`); the clock then moves to the commit's, as there.
    pub(crate) fn dispatch_now(&mut self, view: ViewId, event: Event) -> Option<String> {
        let reveal = discrete_reveal_cause(&event);
        let event = self.document_value(view, event);
        let dispatched = crate::traced(c"exact dispatch", || self.runner.dispatch(view, event));
        self.now_ms = self.runner.now_ms().max(self.now_ms);
        let at_ms = self.now_ms;
        match dispatched {
            Ok(receipt) => {
                let err = self.commit(&[Timed { at_ms, receipt }], None);
                if err.is_none() {
                    if let Some(cause) = reveal {
                        self.reveal_cause = Some(cause);
                    }
                }
                err
            }
            Err(e) => self.commit(&[], Some(format!("{e:?}"))),
        }
    }
}

/// Whether `event` is one of LLP 1145 D6's discrete person inputs (press, key,
/// text input, focus change, drop) — never scroll, hover, timer, or reply.
fn discrete_reveal_cause(event: &Event) -> Option<crate::image::reveal::RevealCause> {
    use crate::image::reveal::RevealCause;
    match event {
        Event::Press
        | Event::PressWith(_)
        | Event::Dblclick
        | Event::Atompress(_)
        | Event::Contextmenu
        | Event::ContextmenuAt(_)
        | Event::Submit
        | Event::Cancel => Some(RevealCause::Press),
        Event::Key(_) | Event::Keycapture(_) | Event::Keyup(_) => Some(RevealCause::Key),
        Event::Input(_) | Event::Change(_) | Event::BeforeInput(_, _, _) => {
            Some(RevealCause::TextInput)
        }
        Event::Focus | Event::Blur | Event::Focusin { .. } | Event::Focusout { .. } => {
            Some(RevealCause::Focus)
        }
        Event::Drop(_) | Event::ReorderDrop { .. } => Some(RevealCause::Drop),
        _ => None,
    }
}
