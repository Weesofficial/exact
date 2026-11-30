//! Moving the clock: every timer, `then`, queue `next` and drop deadline due
//! by a time runs, each its own commit, on a seek clock at its own due time
//! and on a live clock as the host's clock reads when it runs (the timers
//! RFC, D1–D4).

use super::*;

mod data_timers;
mod fixture_replies;
mod inputs;
pub(in crate::runner) mod stream_fixtures;

/// A timer or collection-feedback commit and the runner clock it happened at.
#[derive(Debug, Clone)]
pub struct Timed {
    /// The runner's clock when the receipt committed, milliseconds.
    pub at_ms: f64,
    /// The commit.
    pub receipt: CommitReceipt,
}

/// What one `advance_timed` or collection feedback call did: the commits in order, each at the time
/// it committed (on a seek clock its due time); the clock afterwards — the requested time, or the
/// last time reached before a refusal or, advancing until a request, at the timer that sent it
/// (on a live clock, the last sample if later); and that refusal, if any. Commits before a refusal are
/// kept: they are in the kernel, and a host must show them.
#[derive(Debug)]
pub struct Advanced {
    /// The commits, in order.
    pub receipts: Vec<Timed>,
    /// The clock after the call, milliseconds.
    pub now_ms: f64,
    /// The refusal that stopped the advance or the collection edge action.
    pub error: Option<RunnerError>,
    /// [`Runner::advance_until_request`] stopped after a commit that sent a
    /// request, short of its cutoff or at it: the host lands the reply
    /// before it advances again.
    pub stopped_on_request: bool,
    /// Apply this batch before continuing: a keyed change action needs
    /// the preceding host layout and commands to be visible.
    pub needs_apply: bool,
}

/// How the runner's clock moves: whether the host presents frames, and the
/// host's live clock when one owns it (D1; none is a seek clock).
#[derive(Default)]
pub(super) struct Clock {
    pub(super) deadline: std::cell::RefCell<super::gates::Deadline>,
    /// The host presents frames: frame tasks fire only at `frame` (LLP 1073 D4)
    pub(super) presenting: bool,
    pub(super) native_timers: bool,
    pub(super) waits: WaitKinds,
    pub(super) admission: Option<f64>,
    pub(super) admitting: bool,
    pub(super) takeover: Option<f64>,
    frame_turn: Option<(
        f64,
        std::collections::VecDeque<(usize, owned_tasks::TaskOwner)>,
    )>,
    pub(super) sample: Option<Box<dyn FnMut() -> f64>>,
    /// The scheduling instant of the callback running, which the `then`s and
    /// queue `next`s it arms inherit (D2)
    instant: Option<f64>,
    pub(super) trace: Option<Vec<super::trace::Ran>>,
    pub(super) untraced_change: bool,
    /// When the commit running started, or the input or reply it serves
    /// arrived
    started: f64,
    /// An input or reply is running: its commits keep its arrival
    arrived: bool,
    /// Answers waiting on their own timers (`data_timers.rs`)
    data: data_timers::DataTimers,
    fixtures: Vec<fixture_replies::Delayed>,
    stream_fixtures: Vec<stream_fixtures::ActiveStreamFixture>,
    /// Wasm-handoff stream fixture credits `(prefix, method, url, count_hit, count_failure)`
    /// queued for the page's fault table (never populated on native sessions).
    stream_fixture_failures: Vec<(String, Option<String>, String, bool, bool)>,
    /// Inputs waiting on the work due by their arrival (`inputs.rs`)
    held: std::collections::VecDeque<inputs::Held>,
    /// Work that fell due is running, not an input's own action
    /// (`RouterChange::due`)
    pub(super) due: bool,
}

impl<D: DataSource> Runner<D> {
    /// Move the clock to `now_ms`, firing every timer due, in order — the
    /// commits alone, or the refusal that stopped it. Tests use this; a host
    /// uses [`Runner::advance_timed`], which keeps the commits before a
    /// refusal and the time each was made. A change task yields early for
    /// its receipt to be applied before another advance.
    pub fn advance(&mut self, now_ms: f64) -> Result<Vec<CommitReceipt>, RunnerError> {
        let a = self.advance_timed(now_ms);
        match a.error {
            Some(e) => Err(e),
            None => Ok(a.receipts.into_iter().map(|t| t.receipt).collect()),
        }
    }

    /// An input at the host's time `now_ms`: the clock moves there first,
    /// firing every timer due by then, so the action's `performanceNow()` — and a sound
    /// it schedules (LLP 1096 D3) — is the event's time, as on the JS
    /// target, not the last timer's. The commits in order, the event's last,
    /// at `now_ms`; a timer's refusal rides along, the work due after it
    /// goes on and the event still runs. When a change action yields for its
    /// receipt (`needs_apply`), the event waits: the host applies the
    /// receipts and advances again, and the event runs once what was due by
    /// `now_ms` has (`inputs.rs`).
    pub fn dispatch_at(&mut self, view: ViewId, event: Event, now_ms: f64) -> Advanced {
        self.hold_event(view, event, now_ms)
    }

    /// Native Forward at the host's time, as [`Runner::dispatch_at`] runs
    /// an event.
    pub fn host_forward_at(&mut self, root: ViewId, now_ms: f64) -> Advanced {
        self.hold_forward(root, now_ms)
    }

    /// Move the clock to `now_ms`, firing every timer due, in order, each at
    /// its own due time. A change action yields with `needs_apply`: the host
    /// applies the receipts, then advances again toward the same cutoff.
    /// A refusal stops the advance there: the commits so
    /// far are returned with their times, the clock stays at the refusing
    /// timer's due time, and the refusal rides along. Frame tasks fire their
    /// virtual frames here unless the host presents frames
    /// ([`Runner::present_frames`]; LLP 1073 D3). That is a seek clock; a
    /// live one is [`Runner::set_live_clock`]'s.
    pub fn advance_timed(&mut self, now_ms: f64) -> Advanced {
        self.advance_within(self.seek_cutoff(now_ms), false, true)
    }

    /// Give the runner the host's live clock, or `None` (the default) for a
    /// seek clock: the agent's, a test's, a replay's (the timers RFC, D1). On
    /// a live clock every commit observes `sample()`, the clock as it starts,
    /// never earlier than the last, and ends with another sample. An advance
    /// runs what is due by its cutoff in the order it was scheduled, a `then`
    /// or queue `next` a callback arms taking the callback's place (D2); a
    /// repeating timer that missed beats fires once, and its next beat is the
    /// first of its phase after its callback completes, while one its
    /// callback cancelled stays cancelled and one it rekeyed starts from that
    /// completion (D3). Virtual frames restart from the completion too.
    pub fn set_live_clock(&mut self, sample: Option<Box<dyn FnMut() -> f64>>) {
        if sample.is_none() && self.clock_live() {
            self.sample();
            self.clock.takeover = Some(self.now_ms);
        } else if sample.is_some() {
            self.clock.takeover = None;
        }
        self.clock.admission = None;
        self.clock.frame_turn = None;
        self.clock.sample = sample;
    }

    /// Whether a host's live clock owns the runner's (none is a seek clock).
    pub(super) fn clock_live(&self) -> bool {
        self.clock.sample.is_some()
    }

    /// On a live clock, move the clock to a fresh sample; a sample that is no
    /// clock time (not finite, or past [`MAX_CLOCK_MS`]) moves nothing.
    pub(super) fn sample(&mut self) {
        if let Some(t) = self.clock.sample.as_mut().map(|sample| sample()) {
            if t.is_finite() && t <= MAX_CLOCK_MS {
                self.now_ms = self.now_ms.max(t);
            }
        }
    }

    /// When a `then` or queue `next` armed now is due: with its parent
    /// callback's place, or the arrival of the commit that armed it (D2).
    pub(super) fn armed_at(&self) -> f64 {
        self.clock.instant.unwrap_or(self.clock.started)
    }

    /// Before a commit: sample the clock, and keep when it started.
    pub(super) fn start_commit(&mut self) {
        self.sample();
        if self.clock.admitting {
            self.clock.instant = Some(self.now_ms);
        }
        if !self.clock.arrived {
            self.clock.started = self.now_ms;
        }
    }

    /// Run an input or a reply that arrives now: what its commits arm takes
    /// its arrival's place (D2), and its handler's arguments observe it.
    pub(super) fn arrived<T>(&mut self, run: impl FnOnce(&mut Self) -> T) -> T {
        self.start_commit();
        let arrived = std::mem::replace(&mut self.clock.arrived, true);
        let result = run(self);
        self.clock.arrived = arrived;
        result
    }

    /// Whether the host presents frames (LLP 1073 D4): while it does, frame
    /// tasks fire only at [`Runner::frame`]; while it doesn't (the default:
    /// tests, and the agent's seekable clock), every advance fires their
    /// virtual frames. A host turns it on when its display drives the clock
    /// and off when the agent's clock takes over.
    pub fn present_frames(&mut self, on: bool) {
        self.clock.presenting = on;
    }

    /// A presented frame at `now_ms` (LLP 1073 D2, D4): timers due by then
    /// fire as [`Runner::advance_timed`] fires them, then every frame task
    /// once, at `now_ms`, in plan order; a frame missed is never caught up.
    /// Each task's virtual frames restart from `now_ms` (`super::virtual_frame`).
    /// On a live clock, timers due by the clock's sample fire, not by the
    /// presentation target `now_ms`, and frame tasks observe the clock.
    pub fn frame(&mut self, now_ms: f64) -> Advanced {
        let cutoff = if self.clock.sample.is_some() {
            self.sample();
            self.now_ms
        } else {
            now_ms
        };
        let presenting = std::mem::replace(&mut self.clock.presenting, true);
        let mut a = self.advance_timed(cutoff);
        self.clock.presenting = presenting;
        // A refused `next` is journaled and the frame goes on: its frame
        // tasks fire, and the `next` waits for a later wake (LLP 1092 D3).
        let next_refused = std::mem::take(&mut self.queues.stopped_on_next);
        if a.needs_apply || (a.error.is_some() && !next_refused) || !self.wants_frames() {
            return a;
        }
        let tail =
            self.frame_tasks_with_limit(now_ms, TIMER_FIRE_LIMIT.saturating_sub(a.receipts.len()));
        a.receipts.extend(tail.receipts);
        a.error = tail.error;
        a.now_ms = tail.now_ms;
        a
    }

    /// Run only the frame tasks, after a host has applied an admission turn.
    pub fn frame_tasks(&mut self, now_ms: f64) -> Advanced {
        self.frame_tasks_with_limit(now_ms, TIMER_FIRE_LIMIT)
    }

    /// Finish a presented frame, continuing its remaining tasks after recoverable refusals.
    /// Hosts apply the collected commits together, as they do for [`Runner::frame`].
    pub fn complete_frame_tasks(&mut self, now_ms: f64) -> Advanced {
        let mut result = self.frame_tasks(now_ms);
        while self.clock.frame_turn.is_some()
            && !self.poisoned
            && now_ms.is_finite()
            && now_ms <= MAX_CLOCK_MS
        {
            let tail = self.frame_tasks(now_ms);
            result.receipts.extend(tail.receipts);
            result.now_ms = tail.now_ms;
            result.error = result.error.or(tail.error);
        }
        result
    }

    fn frame_tasks_with_limit(&mut self, now_ms: f64, limit: usize) -> Advanced {
        let mut a = Advanced {
            receipts: Vec::new(),
            now_ms: self.now_ms,
            error: None,
            stopped_on_request: false,
            needs_apply: false,
        };
        if self.poisoned {
            a.error = Some(RunnerError::Poisoned);
            return a;
        }
        if !now_ms.is_finite() || now_ms > MAX_CLOCK_MS {
            a.error = Some(if now_ms.is_finite() {
                RunnerError::ClockOutOfRange
            } else {
                RunnerError::NonFiniteClock
            });
            return a;
        }
        if !self.clock_live() {
            self.now_ms = self.now_ms.max(now_ms);
        }
        let at = self.now_ms;
        // Snapshot armed tasks so a task armed by this frame waits for its next frame
        if self
            .clock
            .frame_turn
            .as_ref()
            .is_none_or(|(at, _)| *at != now_ms)
        {
            let mut armed: Vec<_> = (0..self.timers.len())
                .filter(|&i| self.timer_row(i).frame && self.timers[i].armed)
                .map(|i| (i, self.timers[i].owner.clone()))
                .collect();
            armed.sort_by_key(|(i, _)| (self.timers[*i].site, self.timers[*i].instance));
            self.clock.frame_turn = Some((now_ms, armed.into()));
        }
        while self
            .clock
            .frame_turn
            .as_ref()
            .is_some_and(|(_, pending)| !pending.is_empty())
        {
            if a.receipts.len() == limit {
                a.error = Some(RunnerError::TimerFireLimit {
                    limit: TIMER_FIRE_LIMIT,
                });
                a.now_ms = self.now_ms;
                return a;
            }
            let (i, owner) = self
                .clock
                .frame_turn
                .as_mut()
                .unwrap()
                .1
                .pop_front()
                .unwrap();
            if !self.timers[i].armed || !owned_tasks::same_owner(&self.timers[i].owner, &owner) {
                continue;
            }
            self.timers[i].base = at;
            self.timers[i].k = 1;
            self.timers[i].next_ms = super::virtual_frame(at, 1);
            if !self.ids.work.sites.is_empty() {
                self.ids.work.timer_firings[6] += 1;
            }
            let action = self.timer_row(i).action;
            let was_poisoned = self.poisoned;
            match self.scheduled(at, |r| r.task_action(i)) {
                Ok(receipt) => a.receipts.extend(receipt.map(|receipt| Timed {
                    at_ms: self.now_ms,
                    receipt,
                })),
                Err(e) => {
                    let what = format!(
                        "frame {} ({})",
                        i,
                        self.plan.str(self.plan.action(action).name)
                    );
                    let failed = Err(e);
                    self.log_outcome(&what, &failed, was_poisoned);
                    a.error = failed.err();
                    a.now_ms = self.now_ms;
                    return a;
                }
            }
        }
        self.clock.frame_turn = None;
        a.now_ms = self.now_ms;
        a
    }

    /// [`Runner::advance_timed`], stopping after the first timer whose
    /// commit hands the host a request: the clock stays at that timer's due
    /// time, for the host to land the reply before advancing again. The
    /// runner keeps one request per target (LLP 1016 D5), so the next tick's
    /// send would drop it. An agent's clock jump advances this way (LLP
    /// 1012); on the wall clock, replies land between ticks by themselves.
    pub fn advance_until_request(&mut self, now_ms: f64) -> Advanced {
        self.advance_within(self.seek_cutoff(now_ms), true, true)
    }

    /// The `then` of every answer already landed and due change actions, each
    /// its own commit, with the clock where it is and no elapsed timer fired:
    /// how an agent's input ends
    /// (LLP 1012 §2), so the next operation sees what the input settled —
    /// a wall-clock host runs them at once by itself (`timer_due_ms`).
    /// trivia F3, kanban F19.
    pub fn land_then(&mut self) -> Advanced {
        let (applied, error) = self.apply_announced_sources();
        let at_ms = self.now_ms;
        let mut receipts: Vec<Timed> = applied
            .into_iter()
            .map(|receipt| Timed { at_ms, receipt })
            .collect();
        if let Some(error) = error {
            return Advanced {
                receipts,
                now_ms: self.now_ms,
                error: Some(error),
                stopped_on_request: false,
                needs_apply: false,
            };
        }
        let mut a = self.advance_within(self.now_ms, false, false);
        if !receipts.is_empty() {
            receipts.append(&mut a.receipts);
            a.receipts = receipts;
        }
        a
    }

    /// [`Runner::land_then`] when the earliest work due is an answer's
    /// `then`, a queue's `next`, a change action or a transport or MIDI answer; otherwise
    /// nothing, so no timer due before it is overtaken. A host that runs
    /// timer advances without waiting for them runs this while it waits, so
    /// an answer and what its `then` does show in one frame (LLP 1016.001
    /// D3, LLP 1072.000 §4 B).
    pub fn land_then_first(&mut self) -> Advanced {
        let answer_due = self.audio_due()[2];
        let then = self
            .then_due
            .iter()
            .chain(&self.queues.next_due)
            .chain([&answer_due])
            .chain(
                self.timers
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.timer_row(*i).change)
                    .map(|(_, t)| &t.next_ms),
            )
            .copied()
            .filter(|ms| ms.is_finite())
            .reduce(f64::min);
        if then.is_none() || then != self.timer_due_ms() {
            return Advanced {
                receipts: Vec::new(),
                now_ms: self.now_ms,
                error: None,
                stopped_on_request: false,
                needs_apply: false,
            };
        }
        self.land_then()
    }

    fn seek_cutoff(&self, now_ms: f64) -> f64 {
        if self.clock.sample.is_none() && now_ms.is_finite() {
            self.clock.takeover.map_or(now_ms, |at| now_ms.max(at))
        } else {
            now_ms
        }
    }

    /// [`Self::advance_steps`] with the wakes (LLP 1133.017 D6): a wake's
    /// deadline within the advance expires it there, after the work due
    /// before it, and what the wakes can deliver is delivered after. No
    /// timer fires while a wake runs unseen.
    fn advance_within(&mut self, now_ms: f64, until_request: bool, timers: bool) -> Advanced {
        if self.clock.held.is_empty() {
            return self.advance_due(now_ms, until_request, timers, true);
        }
        let mut a = self.run_held(now_ms, until_request, timers);
        if a.error.is_some() || a.stopped_on_request || a.needs_apply {
            return a;
        }
        // An input's receipt is applied before a change action it made due.
        if !a.receipts.is_empty() && self.change_due_by(now_ms) {
            a.needs_apply = true;
            return a;
        }
        let rest = self.advance_due(now_ms, until_request, timers, true);
        a.receipts.extend(rest.receipts);
        a.now_ms = rest.now_ms;
        a.error = rest.error;
        a.stopped_on_request = rest.stopped_on_request;
        a.needs_apply = rest.needs_apply;
        a
    }

    /// Whether a change action is due by `now_ms`.
    fn change_due_by(&self, now_ms: f64) -> bool {
        (self.timers.iter().enumerate())
            .any(|(i, t)| self.timer_row(i).change && t.next_ms <= now_ms)
    }

    /// [`Self::advance_within`] with no input held, or the work due by a held
    /// input's arrival. `inputs` says whether held inputs are this call's to
    /// run: the loop that services one (`run_held`) owns the queue, and runs
    /// each input once the work due by its arrival returns.
    fn advance_due(
        &mut self,
        now_ms: f64,
        until_request: bool,
        timers: bool,
        inputs: bool,
    ) -> Advanced {
        let outer = std::mem::replace(&mut self.clock.due, true);
        let a = self.run_due(now_ms, until_request, timers, inputs);
        self.clock.due = outer;
        a
    }

    fn run_due(
        &mut self,
        now_ms: f64,
        until_request: bool,
        timers: bool,
        inputs: bool,
    ) -> Advanced {
        if self.poisoned {
            return Advanced {
                receipts: Vec::new(),
                now_ms: self.now_ms,
                error: Some(RunnerError::Poisoned),
                stopped_on_request: false,
                needs_apply: false,
            };
        }
        let unseen = self.invocation_stops_timers();
        let deadline = self
            .wake_deadline()
            .filter(|d| now_ms.is_finite() && *d <= now_ms);
        let Some(deadline) = deadline else {
            let mut a = self.advance_steps(now_ms, until_request, timers && !unseen);
            if a.error.is_none() && !a.stopped_on_request && !a.needs_apply {
                let at_ms = self.now_ms;
                let (woke, error) = self.step_invocations();
                a.receipts
                    .extend(woke.into_iter().map(|receipt| Timed { at_ms, receipt }));
                a.error = error;
            }
            return a;
        };
        let mut a = self.advance_steps(deadline.max(self.now_ms), until_request, timers && !unseen);
        if a.error.is_some() || a.stopped_on_request || a.needs_apply {
            return a;
        }
        let at_ms = self.now_ms;
        let (expired, error) = self.expire_wake();
        a.receipts
            .extend(expired.into_iter().map(|receipt| Timed { at_ms, receipt }));
        if error.is_some() {
            a.error = error;
            return a;
        }
        if !a.receipts.is_empty() && self.change_due_by(now_ms) {
            a.needs_apply = true;
            return a;
        }
        // Run what falls due after the expiry, and the held inputs only when
        // they are this call's: the loop servicing one runs them after it
        let rest = if inputs {
            self.advance_within(now_ms, until_request, timers)
        } else {
            self.run_due(now_ms, until_request, timers, false)
        };
        a.receipts.extend(rest.receipts);
        a.now_ms = rest.now_ms;
        a.error = rest.error;
        a.stopped_on_request = rest.stopped_on_request;
        a.needs_apply = rest.needs_apply;
        a
    }

    fn advance_steps(&mut self, now_ms: f64, until_request: bool, timers: bool) -> Advanced {
        let live = self.clock.sample.is_some();
        // A host that presents frames fires frame tasks at `frame`; else
        // their virtual frames are timers (LLP 1073 D3).
        let frames = !self.clock.presenting;
        let mut receipts = Vec::new();
        // Timer firings that committed nothing: they count toward the limit.
        let mut idle = 0;
        if !now_ms.is_finite() {
            return Advanced {
                receipts,
                now_ms: self.now_ms,
                error: Some(RunnerError::NonFiniteClock),
                stopped_on_request: false,
                needs_apply: false,
            };
        }
        // A live clock's cutoff may be behind what its last callback
        // observed: the work due by the cutoff still runs (D2).
        if now_ms < self.now_ms && !live {
            return Advanced {
                receipts,
                now_ms: self.now_ms,
                error: None,
                stopped_on_request: false,
                needs_apply: false,
            };
        }
        if now_ms > MAX_CLOCK_MS {
            return Advanced {
                receipts,
                now_ms: self.now_ms,
                error: Some(RunnerError::ClockOutOfRange),
                stopped_on_request: false,
                needs_apply: false,
            };
        }
        let mut landed = now_ms;
        let mut stopped_on_request = false;
        self.queues.stopped_on_next = false;
        let before = self.trace_configuration();
        // A module's value ticket that timed out by now (LLP 1133.002 §6).
        self.module_deadlines(now_ms);
        // A listed entry now due, and an app's list another session changed.
        self.listed_due(now_ms);
        self.pump_presence();
        if before.is_some() && before != self.trace_configuration() {
            self.clock.untraced_change = true;
        }
        let mut work_spent = None;
        loop {
            let modules = self.seams.modules;
            let show = modules.next_list_show(self).filter(|at| *at <= now_ms);
            // Finish what is already due through the presentation instant before its handler runs.
            let now_ms = show.map_or(now_ms, |at| at.max(self.now_ms));
            // Ties follow declaration order, then instance creation order.
            let due = self
                .timers
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    timers || (self.timer_row(*i).change && !self.invocation_stops_timers())
                })
                .filter(|(i, _)| frames || !self.timer_row(*i).frame)
                .map(|(i, _)| (i, self.timer_execution(i)))
                .filter(|(_, at)| *at <= now_ms)
                .min_by(|(ia, a), (ib, b)| {
                    a.total_cmp(b)
                        .then_with(|| {
                            (self.timer_row(*ia).wait == 4).cmp(&(self.timer_row(*ib).wait == 4))
                        })
                        .then_with(|| {
                            self.timers[*ia]
                                .next_ms
                                .total_cmp(&self.timers[*ib].next_ms)
                        })
                        .then(self.timers[*ia].site.cmp(&self.timers[*ib].site))
                        .then(self.timers[*ia].instance.cmp(&self.timers[*ib].instance))
                });
            // A sequence's end is a timer after every task (LLP 1125 D2): its
            // index is the last; its own wake (a fill, the count-in's end)
            // comes after everything due at the same time (D3).
            let wake =
                Some(self.seek_cutoff(self.audio_due()[0])).filter(|at| timers && *at <= now_ms);
            let before_wake = |at: f64| wake.is_none_or(|w| at <= w);
            // An answer's own timer (`data_timers.rs`) and parked stream fixture rows
            // (`stream_fixtures.rs`): what is due before them goes first, and so does
            // what is due with them; nothing later does, so the clock never goes back.
            let data_at = self
                .data_timer_due_ms()
                .map(|at| self.seek_cutoff(at))
                .filter(|at| timers && *at <= now_ms);
            let stream_at = self
                .stream_fixture_due_ms()
                .map(|at| self.seek_cutoff(at))
                .filter(|at| timers && *at <= now_ms);
            let next_data = match (data_at, stream_at) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            let before_data = |at: f64| next_data.is_none_or(|data| at <= data);
            let ended = Some(self.seek_cutoff(self.audio_due()[1]))
                .filter(|at| timers && *at <= now_ms && before_wake(*at) && before_data(*at))
                .filter(|at| due.is_none_or(|(_, timer)| *at < timer));
            let due = due.filter(|(_, at)| ended.is_none() && before_wake(*at));
            let timer_at = due.map(|(_, at)| at).or(ended);
            // A re-ask is a request's, not an authored timer's: it comes due
            // while timers wait on an unseen wake or call, which owns it.
            // Nor past a drop's hold deadline, which goes first, or waits
            // with the timers.
            // Every candidate is ordered by the earliest re-ask, even one a
            // hold deadline keeps from going while the hold goes first. With
            // the timers held the hold waits, and so does that re-ask, but
            // nothing else waits on it: an unseen wake's `then` would keep
            // the timers held until its expiry.
            let hold = self.reorder_deadline().filter(|at| *at <= now_ms);
            let earliest = self.reask_due(now_ms).filter(|(_, at)| {
                timer_at.is_none_or(|timer| *at <= timer) && before_wake(*at) && before_data(*at)
            });
            let reask = earliest.filter(|(_, at)| hold.is_none_or(|hold| *at < hold));
            let order = if timers { earliest } else { reask };
            let ready = |at: f64| {
                timer_at.is_none_or(|timer| at <= timer)
                    && before_wake(at)
                    && order.is_none_or(|(_, reask)| at <= reask)
                    && before_data(at)
            };
            // An answer's `then` goes before a timer due at the same time: the
            // answer landed first. A queue's `next` goes after the `then`s and
            // before the timers (LLP 1092 D3). `exactTransport`'s answer is a
            // `then` after every mutation's (LLP 1125 D3). `then`s due
            // together run in the order their mutations are declared, a
            // child's instances' by their rows (LLP 1035.005.004 D6).
            let then = self
                .then_due
                .iter()
                .enumerate()
                .filter(|(_, at)| **at <= now_ms)
                .min_by(|(ia, a), (ib, b)| {
                    let site = |m: &usize| (self.mutation_site(*m), *m);
                    a.partial_cmp(b).unwrap().then(site(ia).cmp(&site(ib)))
                })
                .map(|(m, at)| (m, *at));
            let answer = Some(self.audio_due()[2])
                .filter(|at| *at <= now_ms && then.is_none_or(|(_, then)| *at < then));
            let then_at = answer.or(then.map(|(_, at)| at));
            let next = self
                .due_next(now_ms)
                .filter(|(_, at)| ready(*at))
                .filter(|(_, at)| then_at.is_none_or(|then| *at < then));
            let answer = answer.filter(|at| ready(*at) && next.is_none());
            let then = then.filter(|(_, at)| ready(*at) && next.is_none() && answer.is_none());
            // The host's process work on the agent's clock (LLP 1133.007 §7),
            // before what the runner itself has due then: it runs, and a jump
            // stops for what it owes to land. Work that stays due once run is
            // not run again in this advance.
            let work = self.work_due().filter(|at| {
                timers
                    && *at <= now_ms
                    && ready(*at)
                    && next.is_none()
                    && then_at.is_none_or(|then| *at < then)
                    && work_spent.is_none_or(|spent| *at > spent)
            });
            if let Some(at) = work {
                self.now_ms = self.now_ms.max(at);
                self.advance_work(at);
                work_spent = Some(at);
                if until_request && self.work_owed() {
                    landed = self.now_ms;
                    stopped_on_request = true;
                    break;
                }
                continue;
            }
            if let Some(at) = answer {
                if receipts.len() == TIMER_FIRE_LIMIT {
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: Some(RunnerError::TimerFireLimit {
                            limit: TIMER_FIRE_LIMIT,
                        }),
                        stopped_on_request: false,
                        needs_apply: false,
                    };
                }
                self.now_ms = self.now_ms.max(at);
                let ticket = self.next_ticket;
                // The transport's first at one time, then `exactMIDI`'s (LLP 1125 D6).
                let audio = self.seams.audio;
                let answered = audio.answer(self, at);
                match answered {
                    Ok(receipt) => receipts.push(Timed {
                        at_ms: self.now_ms,
                        receipt,
                    }),
                    Err(e) => {
                        return Advanced {
                            receipts,
                            now_ms: self.now_ms,
                            error: Some(e),
                            stopped_on_request: false,
                            needs_apply: false,
                        }
                    }
                }
                if until_request && self.next_ticket != ticket {
                    landed = self.now_ms;
                    stopped_on_request = true;
                    break;
                }
                continue;
            }
            if let Some((m, at)) = next {
                if receipts.len() == TIMER_FIRE_LIMIT {
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: Some(RunnerError::TimerFireLimit {
                            limit: TIMER_FIRE_LIMIT,
                        }),
                        stopped_on_request: false,
                        needs_apply: false,
                    };
                }
                self.now_ms = self.now_ms.max(at);
                let ticket = self.next_ticket;
                let result = self.scheduled(at, |r| {
                    let was = r.poisoned;
                    let result = r.run_next(m);
                    r.record_ran("queue", r.mutation_row(m).name, was, &result);
                    result
                });
                match result {
                    Ok(receipt) => receipts.push(Timed {
                        at_ms: self.now_ms,
                        receipt,
                    }),
                    Err(e) => {
                        self.queues.stopped_on_next = true;
                        return Advanced {
                            receipts,
                            now_ms: self.now_ms,
                            error: Some(e),
                            stopped_on_request: false,
                            needs_apply: false,
                        };
                    }
                }
                if until_request && self.next_ticket != ticket {
                    landed = self.now_ms;
                    stopped_on_request = true;
                    break;
                }
                continue;
            }
            if let Some((m, at)) = then {
                if receipts.len() == TIMER_FIRE_LIMIT {
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: Some(RunnerError::TimerFireLimit {
                            limit: TIMER_FIRE_LIMIT,
                        }),
                        stopped_on_request: false,
                        needs_apply: false,
                    };
                }
                self.now_ms = self.now_ms.max(at);
                self.then_due[m] = f64::INFINITY;
                let action = self.mutation_row(m).then.expect("armed only with a then");
                let was_poisoned = self.poisoned;
                let ticket = self.next_ticket;
                // A child's runs in its instance's frames, with the
                // arguments read there; a gone instance's does not run
                // (LLP 1035.005.004 D6).
                // A `then` runs under its answer's cause (LLP 1133.023 D7a).
                let cause = self.then_cause(m);
                let call = match self.then_call(m) {
                    Ok(Some(call)) => Ok(call),
                    Ok(None) => continue,
                    Err(e) => Err(e),
                };
                let result = call.and_then(|(args, frames)| {
                    self.as_cause(cause, |r| {
                        r.scheduled(at, |r| r.traced_action("then", action, args, &frames))
                    })
                });
                match result {
                    Ok(receipt) => receipts.push(Timed {
                        at_ms: self.now_ms,
                        receipt,
                    }),
                    Err(e) => {
                        let what = format!(
                            "{} then {}",
                            self.mutation_name(m),
                            self.plan.str(self.plan.action(action).name)
                        );
                        let failed = Err(e);
                        self.log_outcome(&what, &failed, was_poisoned);
                        return Advanced {
                            receipts,
                            now_ms: self.now_ms,
                            error: failed.err(),
                            stopped_on_request: false,
                            needs_apply: false,
                        };
                    }
                }
                if until_request && self.next_ticket != ticket {
                    landed = self.now_ms;
                    stopped_on_request = true;
                    break;
                }
                continue;
            }
            // A drop's hold ends at its deadline (LLP 1094 D8), before a
            // timer due at the same time: the drop came first.
            if let Some(at) = self
                .reorder_deadline()
                .filter(|at| timers && *at <= now_ms && ready(*at))
            {
                self.now_ms = self.now_ms.max(at);
                // Its commit takes no checkpoint, so it samples for itself
                self.sample();
                let result = self.reorder_timeout();
                self.sample();
                match result {
                    Ok(receipt) => receipts.push(Timed {
                        at_ms: self.now_ms,
                        receipt,
                    }),
                    Err(e) => {
                        return Advanced {
                            receipts,
                            now_ms: self.now_ms,
                            error: Some(e),
                            stopped_on_request: false,
                            needs_apply: false,
                        }
                    }
                }
                continue;
            }
            // A resource a turn over its budget refused is asked again at its
            // time (`overrun.rs`), before a timer due then: its ask came first.
            if let Some((t, at)) = reask {
                if receipts.len() == TIMER_FIRE_LIMIT {
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: Some(RunnerError::TimerFireLimit {
                            limit: TIMER_FIRE_LIMIT,
                        }),
                        stopped_on_request: false,
                        needs_apply: false,
                    };
                }
                self.now_ms = self.now_ms.max(at);
                let ticket = self.next_ticket;
                match self.scheduled(at, |r| r.reask(t)) {
                    Ok(receipt) => receipts.push(Timed {
                        at_ms: self.now_ms,
                        receipt,
                    }),
                    Err(e) => {
                        return Advanced {
                            receipts,
                            now_ms: self.now_ms,
                            error: Some(e),
                            stopped_on_request: false,
                            needs_apply: false,
                        }
                    }
                }
                if until_request && self.next_ticket != ticket {
                    landed = self.now_ms;
                    stopped_on_request = true;
                    break;
                }
                continue;
            }
            if let Some(at) = ended {
                // An end that runs `ended=` is a timer's commit: past the limit it
                // stays due, as a task's timer does.
                if self.seams.audio.ends_with_action(self) && receipts.len() == TIMER_FIRE_LIMIT {
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: Some(RunnerError::TimerFireLimit {
                            limit: TIMER_FIRE_LIMIT,
                        }),
                        stopped_on_request: false,
                        needs_apply: false,
                    };
                }
                self.now_ms = if live {
                    self.now_ms.max(at)
                } else {
                    self.seek_cutoff(at)
                };
                let audio = self.seams.audio;
                let Some((action, cause)) = audio.transport_end(self) else {
                    continue;
                };
                let was_poisoned = self.poisoned;
                let ticket = self.next_ticket;
                // It runs under the cause of the commit that started the
                // sequence (LLP 1133.023 D7a).
                let ended = |r: &mut Self| r.run_action(action, Vec::new(), &[]);
                match self.scheduled(at, |r| r.as_cause(cause, ended)) {
                    Ok(receipt) => receipts.push(Timed {
                        at_ms: self.now_ms,
                        receipt,
                    }),
                    Err(e) => {
                        let what =
                            format!("ended ({})", self.plan.str(self.plan.action(action).name));
                        let failed = Err(e);
                        self.log_outcome(&what, &failed, was_poisoned);
                        return Advanced {
                            receipts,
                            now_ms: self.now_ms,
                            error: failed.err(),
                            stopped_on_request: false,
                            needs_apply: false,
                        };
                    }
                }
                if until_request && self.next_ticket != ticket {
                    landed = self.now_ms;
                    stopped_on_request = true;
                    break;
                }
                continue;
            }
            if let Some(at) =
                next_data.filter(|at| before_wake(*at) && due.is_none_or(|(_, timer)| *at < timer))
            {
                if receipts.len() == TIMER_FIRE_LIMIT {
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: Some(RunnerError::TimerFireLimit {
                            limit: TIMER_FIRE_LIMIT,
                        }),
                        stopped_on_request: false,
                        needs_apply: false,
                    };
                }
                self.now_ms = if live { self.now_ms.max(at) } else { at };
                let ticket = self.next_ticket;
                if let Err(error) = self.release_fixture_replies(at, &mut receipts) {
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: Some(error),
                        stopped_on_request: false,
                        needs_apply: false,
                    };
                }
                let stream_fired = match self.release_stream_fixtures(at, &mut receipts) {
                    Ok(fired) => fired,
                    Err(error) => {
                        return Advanced {
                            receipts,
                            now_ms: self.now_ms,
                            error: Some(error),
                            stopped_on_request: false,
                            needs_apply: false,
                        };
                    }
                };
                if !stream_fired {
                    if (self.release_data_timers(at) || self.next_ticket != ticket) && until_request
                    {
                        landed = self.now_ms;
                        stopped_on_request = true;
                        break;
                    }
                } else if self.next_ticket != ticket && until_request {
                    landed = self.now_ms;
                    stopped_on_request = true;
                    break;
                }
                continue;
            }
            let Some((i, at)) = due else {
                // Nothing else is due by the transport's own wake: no action,
                // no commit, no receipt.
                if let Some(at) = wake {
                    self.now_ms = if live {
                        self.now_ms.max(at)
                    } else {
                        self.seek_cutoff(at)
                    };
                    self.sample();
                    let (audio, now) = (self.seams.audio, self.now_ms);
                    audio.transport_wake(self, now);
                    continue;
                }
                if let Some(at) = show {
                    if receipts.len() == TIMER_FIRE_LIMIT {
                        return Advanced {
                            receipts,
                            now_ms: self.now_ms,
                            error: Some(RunnerError::TimerFireLimit {
                                limit: TIMER_FIRE_LIMIT,
                            }),
                            stopped_on_request: false,
                            needs_apply: false,
                        };
                    }
                    self.now_ms = self.now_ms.max(at);
                    let ticket = self.next_ticket;
                    match modules.show_listed(self) {
                        Ok(Some(receipt)) => receipts.push(Timed {
                            at_ms: self.now_ms,
                            receipt,
                        }),
                        Ok(None) => (),
                        Err(error) => {
                            return Advanced {
                                receipts,
                                now_ms: self.now_ms,
                                error: Some(error),
                                stopped_on_request: false,
                                needs_apply: false,
                            }
                        }
                    }
                    if until_request && self.next_ticket != ticket {
                        landed = self.now_ms;
                        stopped_on_request = true;
                        break;
                    }
                    continue;
                }
                break;
            };
            // A change action may read the host's layout or issue commands.
            // Return the preceding receipts before running it, and its own
            // receipt before any following change action.
            let change = self.timer_row(i).change;
            if change && !receipts.is_empty() {
                return Advanced {
                    receipts,
                    now_ms: self.now_ms,
                    error: None,
                    stopped_on_request: false,
                    needs_apply: true,
                };
            }
            if receipts.len() + idle >= TIMER_FIRE_LIMIT {
                return Advanced {
                    receipts,
                    now_ms: self.now_ms,
                    error: Some(RunnerError::TimerFireLimit {
                        limit: TIMER_FIRE_LIMIT,
                    }),
                    stopped_on_request: false,
                    needs_apply: false,
                };
            }
            let nominal = self.timers[i].next_ms;
            let was_poisoned = self.poisoned;
            let ticket = self.next_ticket;
            let action = self.timer_row(i).action;
            let result = self.fire_timer(i, nominal, at, if live { now_ms } else { at }, false);
            match result {
                Ok(Some(receipt)) => receipts.push(Timed {
                    at_ms: self.now_ms,
                    receipt,
                }),
                Ok(None) => idle += 1,
                Err(e) => {
                    let what = format!(
                        "timer {} ({})",
                        i,
                        self.plan.str(self.plan.action(action).name)
                    );
                    let failed = Err(e);
                    self.log_outcome(&what, &failed, was_poisoned);
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: failed.err(),
                        stopped_on_request: false,
                        needs_apply: false,
                    };
                }
            }
            if change {
                return Advanced {
                    receipts,
                    now_ms: self.now_ms,
                    error: None,
                    stopped_on_request: until_request && self.next_ticket != ticket,
                    needs_apply: true,
                };
            }
            if until_request && self.next_ticket != ticket {
                landed = self.now_ms;
                stopped_on_request = true;
                break;
            }
        }
        self.now_ms = if live {
            self.now_ms.max(landed)
        } else {
            landed
        };
        self.advance_work(self.now_ms);
        if self.live_times.due().is_some_and(|due| due <= self.now_ms) {
            match self.tick_live_times() {
                Ok(None) => {}
                Ok(Some(receipt)) => receipts.push(Timed {
                    at_ms: self.now_ms,
                    receipt,
                }),
                Err(error) => {
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: Some(error),
                        stopped_on_request: false,
                        needs_apply: false,
                    }
                }
            }
        }
        if !stopped_on_request {
            let ticket = self.next_ticket;
            match self.tick_presence() {
                Ok(receipt) => receipts.extend(receipt.map(|receipt| Timed {
                    at_ms: self.now_ms,
                    receipt,
                })),
                Err(error) => {
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: Some(error),
                        stopped_on_request: false,
                        needs_apply: false,
                    }
                }
            }
            stopped_on_request = until_request && self.next_ticket != ticket;
        }
        // A polled module source whose period passed (LLP 1133.009 D10 item
        // 7): asked once, at the clock the advance landed on.
        if !stopped_on_request {
            match self.poll() {
                Ok(polled) => receipts.extend(polled.into_iter().map(|receipt| Timed {
                    at_ms: self.now_ms,
                    receipt,
                })),
                Err(error) => {
                    return Advanced {
                        receipts,
                        now_ms: self.now_ms,
                        error: Some(error),
                        stopped_on_request: false,
                        needs_apply: false,
                    }
                }
            }
        }
        if !receipts.is_empty() {
            let line = super::lines::advanced(
                receipts.len() + idle,
                receipts.last().map_or(0, |t| t.receipt.epoch),
            );
            self.log(line);
        }
        // A font axis's frame, after the log: a presented frame each, which
        // the journal does not count.
        let error = match self.tick_text_axes() {
            Ok(receipt) => {
                receipts.extend(receipt.map(|receipt| Timed {
                    at_ms: self.now_ms,
                    receipt,
                }));
                None
            }
            Err(error) => Some(error),
        };
        Advanced {
            receipts,
            now_ms: self.now_ms,
            error,
            stopped_on_request,
            needs_apply: false,
        }
    }

    /// Run a callback scheduled at `at`; on a live clock what it arms takes
    /// its place (D2).
    pub(super) fn scheduled<T>(&mut self, at: f64, run: impl FnOnce(&mut Self) -> T) -> T {
        self.clock.instant = self.clock.sample.is_some().then_some(at);
        let result = run(self);
        self.clock.instant = None;
        result
    }
}

/// The first beat of a timer's phase (beats at `beat + k·interval`) strictly
/// after `t`, and after `beat`. The division can round the count either way,
/// so it is corrected until beat k is after `t` and beat k − 1 is not.
pub(super) fn beat_after(beat: f64, interval: f64, t: f64) -> f64 {
    let mut k = (((t - beat) / interval).floor() + 1.0).max(1.0);
    while k > 1.0 && beat + (k - 1.0) * interval > t {
        k -= 1.0;
    }
    while beat + k * interval <= t {
        k += 1.0;
    }
    beat + k * interval
}

#[cfg(test)]
mod tests {
    use super::beat_after;

    #[test]
    fn the_next_beat_is_strictly_after_the_time_whatever_the_rounding() {
        assert!(beat_after(1.1, 1.0, 4.1) > 4.1);
        assert_eq!(
            beat_after(74.19, 3.0, 884.1899999999999),
            884.19,
            "the first after, not one past it"
        );
        assert_eq!(beat_after(1000.0, 1000.0, 4500.0), 5000.0);
        assert_eq!(
            beat_after(1000.0, 1000.0, 5000.0),
            6000.0,
            "a beat at the time is not after it"
        );
        assert_eq!(
            beat_after(1000.0, 1000.0, 10.0),
            2000.0,
            "and never the beat itself"
        );
    }
}
