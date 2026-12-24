use super::*;
use crate::{Due, PAGINATED, SCHEDULED, TIMERS};
use exact_core_data::{
    cell, Answer, Book, Capability, Events, Failure, Issued, IssuedHttp, MutationEffects, Question,
    RootReads, TicketState, PAGE_CELLS,
};
use exact_core_eval::ResourcePart::{self, Current, Failed, Pending};

// The graph retains the dependency cell when its decoded payload is released.
// Only an expression read pins a second decode (LLP 1027 D11).
#[derive(Default)]
pub(super) struct Baked {
    pub(super) cell: usize,
    decoded: core::cell::OnceCell<Value>,
    pub(super) kept: core::cell::Cell<bool>,
}

impl Baked {
    fn decode(state: &State, index: usize) -> Value {
        let plan = state.plan.as_ref().expect("mounted plan");
        Value::from_bytes(plan.bytes(plan.resources[index].initial)).expect("validated at mount")
    }

    pub(super) fn read(&self, state: &State, index: usize, expression: bool) -> &Value {
        if expression {
            self.kept.set(true);
        }
        self.decoded.get_or_init(|| Self::decode(state, index))
    }

    fn matches(&self, state: &State, index: usize, value: &Value) -> bool {
        let decoded;
        let base = match self.decoded.get() {
            Some(cached) => cached,
            None => {
                decoded = Self::decode(state, index);
                &decoded
            }
        };
        exact_core_eval::equivalent(base, value)
    }

    fn release(&mut self, slot: &mut Value) {
        if self.kept.get() {
            return;
        }
        let value = self.decoded.get().unwrap_or(slot);
        let sole = match value {
            Value::List(items) | Value::Record(items) => {
                exact_plan::Items::strong_count(items) == 1
            }
            Value::Option(Some(inner)) => alloc::rc::Rc::strong_count(inner) == 1,
            _ => value.str_strong_count() == Some(1),
        };
        if sole {
            self.decoded.take();
            *slot = Value::Unit;
        }
    }
}

impl State {
    pub(super) fn released_baked(&self, i: usize) -> Option<&Baked> {
        self.baked
            .get(&i)
            .filter(|b| matches!(self.graph.slots[b.cell].value, Value::Unit))
    }

    // An equal write, including a revert in the same turn, keeps the cell empty.
    pub(super) fn resource_write(&self, i: usize, value: Value) -> Value {
        match self.released_baked(i) {
            Some(b) if b.matches(self, i, &value) => Value::Unit,
            _ => value,
        }
    }

    pub(super) fn resource_cell(&self, i: usize) -> &Value {
        if let Some(baked) = self.released_baked(i) {
            return baked.read(self, i, false);
        }
        let index = self.data.as_ref().unwrap().cell(i, ResourcePart::Value);
        &self.graph.slots[index].value
    }
}

pub(super) fn root_reads<'a>(
    graph: &'a Bindings<Value, (), Destination>,
    candidate: Option<&'a Candidate<Value>>,
    index: usize,
) -> Option<RootReads<'a>> {
    let binding = graph.bindings.get(index)?;
    let derive = match binding.target {
        Destination::Derive(slot, _, id) => Some((slot.0 as usize, id.0 as usize)),
        Destination::Resource(_) => None,
        _ => return None,
    };
    let cells = candidate.map_or(&binding.reads, |c| c.reads(graph, index));
    let clock = graph.clock_source();
    Some(RootReads {
        cells,
        derive,
        after_alias: derive.is_some() && graph.slots.len() < clock && cells.contains(&(clock - 1)),
    })
}

pub(super) fn failure_readers(plan: &Plan) -> Vec<usize> {
    let mut readers = BTreeSet::new();
    plan.each_code(&mut |row| {
        crate::code::Scan::default().walk(&plan.code_at(row), |step| {
            if step.op == Opcode::FailureResource {
                readers.insert(step.args[0] as usize);
            }
        });
    });
    readers.into_iter().collect()
}

impl State {
    // Failure readers occupy the last resource cells before the mutation rows.
    pub(super) fn failure_cell(&self, index: usize) -> Option<usize> {
        let readers = self.data.as_ref()?.failure_readers();
        let offset = readers.binary_search(&index).ok()?;
        Some(self.mutation_start - readers.len() + offset)
    }
}

pub(super) fn sources<const SELECT: u32>(
    state: &mut State,
    core: &mut CoreSession,
    pages: usize,
    mutations: usize,
) -> Result<(), String> {
    let mut source = |value| {
        state
            .graph
            .source(core, value)
            .map_err(|e| format!("{e:?}"))
    };
    if let Some(data) = &state.data {
        for stand_in in data.resources().stand_ins() {
            source(stand_in.clone())?;
            for _ in [Pending, Failed, Current] {
                source(Value::Bool(false))?;
            }
        }
        if SELECT & PAGINATED != 0 {
            for _ in 0..pages {
                for _ in 1..PAGE_CELLS {
                    source(Value::Bool(false))?;
                }
                source(Value::NONE)?;
            }
        }
        for _ in data.failure_readers() {
            source(Value::NONE)?;
        }
    }
    for _ in 0..mutations {
        source(Value::Bool(false))?;
        source(Value::NONE)?;
    }
    Ok(())
}

pub(super) fn mutation_cell(start: usize, index: usize, failed: bool) -> usize {
    start + index * 2 + usize::from(failed)
}

pub(super) fn ask(
    plan: &Plan,
    state: &State,
    resource: usize,
    scope: &mut dyn Scope,
    demand: Demand,
    prior: Option<&Question>,
    edits: Option<visits::Edits<'_>>,
) -> Result<Option<Question>, Trap> {
    let data = state.data.as_ref().ok_or(Trap::Malformed { pc: 0 })?;
    let run = state.run.ok_or(Trap::Malformed { pc: 0 })?;
    let ask = |scope: &mut dyn Scope| {
        data.ask(
            resource,
            plan,
            run,
            scope,
            demand,
            prior,
            state.geometry.as_ref().and_then(|g| g.answer(resource)),
        )
    };
    if let Some(frame) = state.visit_inputs {
        let start = plan
            .visit_inputs
            .partition_point(|v| (v.resource.0 as usize) < resource);
        let rows = &plan.visit_inputs[start..];
        let count = rows.partition_point(|v| v.resource.0 as usize == resource);
        if count > 0 {
            return ask(&mut *frame(
                plan,
                &rows[..count],
                scope,
                edits,
                &state.bodies,
                run,
            ));
        }
    }
    ask(scope)
}

fn tail_flags<const SELECT: u32>(question: &Question) -> Option<[Value; PAGE_CELLS]> {
    if SELECT & PAGINATED != 0 {
        question.page_flags()
    } else {
        None
    }
}

pub(super) fn boot_question<const SELECT: u32>(
    plan: &Plan,
    state: &mut State,
    changes: &BTreeMap<usize, Value>,
    questions: &mut BTreeMap<usize, Question>,
    resource: usize,
) -> Result<(), String> {
    let mut scope = Image::<true>::new(state, changes);
    scope.questions = Some(questions);
    let question = ask(
        plan,
        state,
        resource,
        &mut scope,
        Demand::Observe,
        None,
        None,
    )
    .map_err(|e| format!("resource {resource}: {e:?}"))?;
    let reads = scope.reads;
    if let Some(question) = question {
        if let Question::Sample(value) | Question::Baked { value, .. } | Question::Unmount(value) =
            &question
        {
            state.graph.slots[cell(plan, resource, ResourcePart::Value)].value = value.clone();
        }
        let data = state.data.as_ref().expect("selected resource");
        state.graph.slots[cell(plan, resource, Pending)].value = Value::Bool(question.pending());
        state.graph.slots[cell(plan, resource, Failed)].value = Value::Bool(question.failed());
        state.graph.slots[cell(plan, resource, Current)].value =
            Value::Bool(data.question_current(resource, &question));
        if let Some(flags) = tail_flags::<SELECT>(&question) {
            let start = data.cell(resource, ResourcePart::HasMore);
            for (offset, value) in flags.into_iter().enumerate() {
                state.graph.slots[start + offset].value = value;
            }
        }
        if let Some(index) = state.failure_cell(resource) {
            state.graph.slots[index].value = Failure::option(data.cause(resource, &question));
        }
        if !state.route_guards.is_empty()
            && matches!(
                question,
                Question::Sample(_) | Question::Baked { .. } | Question::Rejected { .. }
            )
        {
            state.settled_guard_resources.insert(resource);
        }
        questions.insert(resource, question);
    }
    state
        .data
        .as_mut()
        .expect("selected resources")
        .bind(resource, state.graph.bindings.len());
    state.graph.subscribe(Binding {
        target: Destination::Resource(resource),
        body: (),
        reads,
    });
    Ok(())
}

/// Writes and subscriptions for one settlement, held until the turn commits.
pub(super) struct Staging<'a> {
    pub plan: &'a Plan,
    pub state: &'a State,
    pub candidate: Candidate<Value>,
    pub affected: BTreeSet<usize>,
    pub questions: BTreeMap<usize, Question>,
}

impl Staging<'_> {
    pub fn stage(
        &mut self,
        turn: &mut Turn<'_>,
        index: usize,
        value: Value,
    ) -> Result<(), CoreFault> {
        self.candidate.stage(
            &self.state.graph,
            turn,
            index,
            value,
            &mut self.affected,
            exact_core_eval::equivalent,
        )
    }

    pub fn mutations(
        &mut self,
        turn: &mut Turn<'_>,
        mutations: &MutationEffects,
    ) -> Result<(), CoreFault> {
        for (index, pending, failure) in &mutations.flags {
            for (is_failed, value) in [
                (false, Value::Bool(*pending)),
                (true, Failure::option(failure.as_ref())),
            ] {
                let cell = mutation_cell(self.state.mutation_start, *index, is_failed);
                self.stage(turn, cell, value)?;
            }
        }
        Ok(())
    }

    fn flags(
        &mut self,
        turn: &mut Turn<'_>,
        resource: usize,
        pending: bool,
        failed: bool,
        current: bool,
    ) -> Result<(), CoreFault> {
        for (part, value) in [(Pending, pending), (Failed, failed), (Current, current)] {
            self.stage(turn, cell(self.plan, resource, part), Value::Bool(value))?;
        }
        Ok(())
    }

    pub fn value(
        &mut self,
        turn: &mut Turn<'_>,
        resource: usize,
        value: Value,
    ) -> Result<(), CoreFault> {
        let next = self.state.resource_write(resource, value);
        self.stage(turn, cell(self.plan, resource, ResourcePart::Value), next)
    }

    pub fn question<const SELECT: u32>(
        &mut self,
        turn: &mut Turn<'_>,
        resource: usize,
        question: Question,
    ) -> Result<(), CoreFault> {
        let data = self.state.data.as_ref().ok_or(CoreFault::InvalidPlan)?;
        let current = data.question_current(resource, &question);
        self.flags(
            turn,
            resource,
            question.pending(),
            question.failed(),
            current,
        )?;
        if let Some(flags) = tail_flags::<SELECT>(&question) {
            let start = data.cell(resource, ResourcePart::HasMore);
            for (offset, value) in flags.into_iter().enumerate() {
                self.stage(turn, start + offset, value)?;
            }
        }
        if let Some(index) = self.state.failure_cell(resource) {
            let cause = Failure::option(data.cause(resource, &question));
            self.stage(turn, index, cause)?;
        }
        let value = match &question {
            Question::Sample(v) | Question::Baked { value: v, .. } | Question::Unmount(v) => {
                Some(v.clone())
            }
            Question::Ask { args, .. } if !data.is_current(resource) => self
                .state
                .kept_seed
                .as_deref()
                .and_then(|kept| kept.match_resource(self.plan, resource, args)),
            _ => None,
        };
        if let Some(value) = value {
            self.value(turn, resource, value)?;
        }
        if question.list_changed() {
            let index = cell(self.plan, resource, ResourcePart::Value);
            let lengths = if const { SELECT & PAGINATED != 0 } {
                question.page_lengths()
            } else {
                None
            };
            if let Some(lengths) = lengths {
                // An empty append and an equal-length refresh also replace
                // the page chain. Each landing owns a fresh set of lengths.
                self.candidate.stage(
                    &self.state.graph,
                    turn,
                    index,
                    lengths,
                    &mut self.affected,
                    exact_core_eval::same,
                )?;
            } else {
                let changed = self.state.graph.slots[index].value != Value::Bool(true);
                self.stage(turn, index, Value::Bool(changed))?;
            }
        }
        self.questions.insert(resource, question);
        Ok(())
    }

    pub fn reply(
        &mut self,
        turn: &mut Turn<'_>,
        resource: usize,
        answer: Answer,
    ) -> Result<(), CoreFault> {
        let current = answer.is_ok()
            || self
                .state
                .data
                .as_ref()
                .is_some_and(|d| d.is_current(resource));
        self.flags(turn, resource, false, answer.is_err(), current)?;
        if let Some(index) = self.state.failure_cell(resource) {
            let cause = Failure::option(answer.as_ref().err());
            self.stage(turn, index, cause)?;
        }
        if let Ok(value) = answer {
            self.value(turn, resource, value)?;
        }
        Ok(())
    }
}

/// The committed writes at the carrier boundary. A continuation is a second turn and can
/// refuse after the mutation result has committed.
#[derive(Debug)]
pub struct Delivered {
    /// Whether the answer itself committed, before any follow-up turns.
    pub answer_committed: bool,
    pub writes: Vec<SlotsId>,
    pub refused: Option<(Option<ActionsId>, ActionError)>,
}

impl<const SELECT: u32> Session<true, SELECT> {
    #[cfg(debug_assertions)]
    #[doc(hidden)]
    pub fn retained_work(&self) -> Option<String> {
        self.data().map(|d| d.retained_work())
    }

    /// Member record reads and reply writes at this family, including projections.
    #[cfg(debug_assertions)]
    pub fn member_work(&self, family: usize) -> Option<(usize, usize)> {
        self.data()?.member_work(family)
    }

    /// Record the full array for a successful member call while no member is failed.
    pub fn member_call_write(&mut self, family: usize, out: &mut String) -> bool {
        self.data_mut()
            .is_some_and(|data| data.member_call_write(family, out))
    }

    /// The canonical asked arguments currently held for root resource `index`, if any.
    pub fn resource_asked(&self, index: usize) -> Option<&[Value]> {
        self.data()?.resource_asked(index)
    }
    pub fn work_state(&self, cap: Capability) -> TicketState {
        self.data().map_or(TicketState::Unknown, |d| d.state(cap))
    }

    pub fn take_calls(&mut self) -> Vec<Issued> {
        self.data_mut().map_or_else(Vec::new, |d| d.take_calls())
    }

    pub fn take_http(&mut self) -> Vec<IssuedHttp> {
        self.data_mut().map_or_else(Vec::new, |d| d.take_http())
    }

    /// The target of a live capability, from its issuing record.
    pub fn work_target(&self, cap: Capability) -> Option<exact_core_data::Target> {
        self.data()?.target(cap)
    }

    /// Resolve the source and any single resource in the issuing session.
    /// A later design publication can number its strings differently.
    pub fn work_source(&self, target: crate::WorkTarget) -> (&str, Option<usize>) {
        use crate::WorkTarget;
        let (source, resource) = match target {
            WorkTarget::Resource(index) => (self.plan.resources[index].source, Some(index)),
            WorkTarget::Member { family, .. } => (self.plan.resources[family].source, None),
            WorkTarget::Mutation { source, .. } => (source, None),
        };
        (self.plan.str(source), resource)
    }

    pub fn is_http(&self, cap: Capability) -> bool {
        self.data()
            .zip(self.work_target(cap))
            .is_some_and(|(d, t)| d.is_http(t))
    }

    pub fn take_cancelled(&mut self) -> Vec<u64> {
        self.data_mut()
            .map_or_else(Vec::new, |d| d.take_cancelled())
    }

    /// The result type from the issuing record of a live app call.
    pub fn call_type(&self, cap: Capability) -> Option<exact_plan::TypesId> {
        let data = self.data()?;
        let target = data.target(cap)?;
        (!data.is_http(target)).then(|| data.reply_type(&self.plan, target))
    }

    /// A live module call can fill only the space left by the retained pages.
    #[inline]
    pub fn call_page_budget(&self, cap: Capability) -> Option<(u64, usize)> {
        (SELECT & PAGINATED != 0).then(|| self.data()?.page_budget(cap))?
    }

    /// Waiting sends exclude the in-flight head.
    pub fn queued(&self, index: usize) -> usize {
        self.data()
            .filter(|_| index < self.plan.mutations.len())
            .map_or(0, |d| d.waiting(index))
    }

    /// Settle the answer at the delivery clock. Schedulers observe its committed work
    /// through `due` and can run it separately.
    pub fn settle_answer(
        &mut self,
        cap: Capability,
        value: Option<Value>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let receipt =
            self.settle_reply(cap, value.ok_or_else(Failure::unspecified), |_, _| Ok(()))?;
        receipt.refused.map_or(Ok(receipt.writes), |(_, e)| Err(e))
    }

    /// Land the reply at the sampled delivery time. A refused reservation leaves both
    /// the clock and the capability available for retry.
    pub fn deliver_at(
        &mut self,
        cap: Capability,
        value: Option<Value>,
        now: Option<f64>,
    ) -> Result<Delivered, ActionError> {
        self.deliver_answer_at(cap, value.ok_or_else(Failure::unspecified), now)
    }

    pub fn deliver_answer_at(
        &mut self,
        cap: Capability,
        value: Answer,
        now: Option<f64>,
    ) -> Result<Delivered, ActionError> {
        if SELECT & SCHEDULED != 0 && self.state.as_ref().is_some_and(|s| s.schedule) {
            return scheduled::deliver(self, cap, value, now);
        }
        self.deliver_answer_unlanded(cap, value, now)
    }

    /// Settle a reply without automatically draining `Due::Then` / `Due::Queue` continuations
    /// (used by explicit-landing differential harnesses).
    pub fn deliver_answer_unlanded(
        &mut self,
        cap: Capability,
        value: Answer,
        now: Option<f64>,
    ) -> Result<Delivered, ActionError> {
        self.sampled(now, ActionError::MissingRouter, |s| {
            s.settle_reply(cap, value, |_, _| Ok(()))
        })
    }

    /// A delivery's outcome. A host recording writes on a refused continuation also reads
    /// the committed answer from `deliver_at`.
    pub fn settle_work(
        &mut self,
        cap: Capability,
        value: Option<Value>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let receipt = self.deliver_at(cap, value, None)?;
        receipt.refused.map_or(Ok(receipt.writes), |(_, e)| Err(e))
    }

    /// Recompute readers of app-source overlays without spending a work capability.
    #[cfg(not(exact_core_no_std))]
    pub fn overlay_resources(
        &mut self,
        values: Vec<(usize, Value)>,
    ) -> Result<Vec<SlotsId>, ActionError> {
        self.settle_with_reply(
            &Context::default(),
            |_, _| Ok(ActionIntents::default()),
            |_, _| Ok(()),
            None,
            false,
            values,
            #[cfg(feature = "app-modules")]
            None,
        )
    }

    /// Commit one subscription value without spending the resource's end token.
    /// The book still owns cancellation when its gate closes or arguments change.
    #[cfg(feature = "app-modules")]
    pub fn publish_module_value(
        &mut self,
        cap: Capability,
        value: Value,
    ) -> Result<Vec<SlotsId>, ActionError> {
        let Some(crate::WorkTarget::Resource(index)) = self.work_target(cap) else {
            return Err(ActionError::MissingRouter);
        };
        let row = &self.plan.resources[index];
        if !matches!(self.work_state(cap), TicketState::Live)
            || !self
                .plan
                .module_named(self.plan.str(row.source))
                .is_some_and(|m| m.live && self.plan.str(m.package).starts_with("local/"))
            || !value.conforms(&self.plan, row.ty)
        {
            return Err(ActionError::MissingRouter);
        }
        self.settle_with_reply(
            &Context::default(),
            |_, _| Ok(ActionIntents::default()),
            |_, _| Ok(()),
            None,
            false,
            [],
            Some((index, value)),
        )
    }

    pub(super) fn settle_reply(
        &mut self,
        cap: Capability,
        mut value: Answer,
        before_settlement: impl FnOnce(&mut Turn<'_>, &State) -> Result<(), CoreFault>,
    ) -> Result<Delivered, ActionError> {
        let (before, landed) = self.show(cap, &mut value);
        let result = self.settle_with_reply(
            &Context::default(),
            |_, _| Ok(ActionIntents::default()),
            before_settlement,
            Some((cap, value)),
            landed,
            [],
            #[cfg(feature = "app-modules")]
            None,
        );
        match result {
            Ok(writes) => Ok(Delivered {
                writes,
                refused: None,
                answer_committed: true,
            }),
            Err(error) => {
                if self.core.outcomes().len() == before
                    || !matches!(self.work_state(cap), TicketState::Consumed)
                {
                    return Err(error);
                }
                // A second refusal leaves the spent ticket's failure pending for a later turn.
                let Ok(writes) = self.settle(
                    &Context::default(),
                    |_, _| Ok(ActionIntents::default()),
                    |_, _| Ok(()),
                ) else {
                    return Err(error);
                };
                Ok(Delivered {
                    writes,
                    refused: Some((None, error)),
                    answer_committed: false,
                })
            }
        }
    }
}

impl<const DATA: bool, const SELECT: u32> Session<DATA, SELECT> {
    pub(super) fn data(&self) -> Option<&dyn Book> {
        DATA.then(|| self.state.as_ref()?.data.as_deref()).flatten()
    }
    pub(super) fn data_mut(&mut self) -> Option<&mut dyn Book> {
        DATA.then(|| self.state.as_mut()?.data.as_deref_mut())
            .flatten()
    }
    /// Whether root resource `index` currently holds a live-confirmed answer (`current(r)`).
    pub fn is_resource_current(&self, index: usize) -> bool {
        self.data().is_some_and(|d| d.is_current(index))
    }

    pub fn resource_value(&self, index: usize) -> Option<&Value> {
        if !DATA {
            return None;
        }
        let state = self.state.as_ref()?;
        self.plan.resources.get(index)?;
        if let Some(value) = state.data.as_ref()?.aggregate(index, None) {
            return Some(value);
        }
        Some(state.resource_cell(index))
    }

    /// Let the carrier adopt each newly settled compiled value once. Call after
    /// dropping the prior projection so its references do not block release.
    pub fn visit_baked(&mut self, mut adopt: impl FnMut(&str, &[Value], &Value)) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let Some(data) = state.data.as_ref() else {
            return;
        };
        for (i, args) in data.take_baked() {
            adopt(
                self.plan.str(self.plan.resources[i].source),
                args,
                state.resource_cell(i),
            );
            state.baked.entry(i).or_insert_with(|| Baked {
                cell: data.cell(i, ResourcePart::Value),
                ..Default::default()
            });
        }
        for baked in state.baked.values_mut() {
            baked.release(&mut state.graph.slots[baked.cell].value);
        }
    }

    pub fn due(&self) -> Option<(f64, Due)> {
        self.due_for_clock(false)
    }

    /// A live update wait joins an outstanding publication. A virtual clock
    /// has no presenter and observes the timer's nominal beat.
    pub fn due_for_clock(&self, live: bool) -> Option<(f64, Due)> {
        let live_time = self
            .state
            .as_ref()?
            .live_times
            .as_deref()
            .and_then(|lt| lt.due())
            .map(|at| (at, Due::LiveTime));
        [self.task_due(live), live_time]
            .into_iter()
            .flatten()
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
    }

    /// First deadline that can run application work during a seek.
    pub fn task_due(&self, live: bool) -> Option<(f64, Due)> {
        let state = self.state.as_ref()?;
        let data = self.data().and_then(|d| d.due());
        let timer = if const { SELECT & TIMERS != 0 } {
            let pending = live && self.core.awaiting_presentation();
            let root = timers::due(&state.timers, &self.plan, pending);
            // An instance's timer is due as its row: the step runs the earliest instance.
            let instance = timers::instance_due(&state.instance_timers, &self.plan, pending);
            [root, instance]
                .into_iter()
                .flatten()
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
                .map(|(at, i)| (at, Due::Timer(i)))
        } else {
            None
        };
        [data, timer]
            .into_iter()
            .flatten()
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
    }

    /// Visit each eligible item through the cutoff. Returns `false` if the per-advance
    /// timer fire limit was exhausted before all due items ran.
    pub fn visit_due(
        &mut self,
        through: f64,
        visit: impl FnMut(&mut Self, f64, Due) -> bool,
    ) -> bool {
        self.visit_clock_due(through, true, false, visit)
    }

    /// Cap total fires for a live clock or consecutive fires at one timestamp for a seek.
    /// Recheck publication after each action. Even a timer in this batch
    /// can create a new update before the next timer is considered.
    pub fn visit_clock_due(
        &mut self,
        through: f64,
        limit_total: bool,
        live: bool,
        mut visit: impl FnMut(&mut Self, f64, Due) -> bool,
    ) -> bool {
        Self::visit_clock_batch_on(
            self,
            |s| s,
            through,
            limit_total,
            live,
            0,
            |session, at, due, _| visit(session, at, due),
        )
    }

    /// A host can shorten the cutoff to finish the current deadline, then
    /// resume with the fires already charged to the same advance.
    /// Lend the caller its entire engine between firings so it can present
    /// each turn and deliver the layout observations the next action reads.
    pub fn visit_clock_batch_on<T>(
        owner: &mut T,
        session: impl Fn(&mut T) -> &mut Self,
        mut through: f64,
        limit_total: bool,
        live: bool,
        mut fires: usize,
        mut visit: impl FnMut(&mut T, f64, Due, &mut f64) -> bool,
    ) -> bool {
        let mut deferred = Vec::new();
        let mut last_at = None;
        let mut exhausted = false;
        while let Some((at, due)) = session(owner)
            .due_for_clock(live)
            .filter(|(at, _)| *at <= through)
        {
            if !limit_total && last_at != Some(at.to_bits()) {
                fires = 0;
                last_at = Some(at.to_bits());
            }
            if fires >= crate::TIMER_FIRE_LIMIT {
                exhausted = true;
                break;
            }
            fires += 1;
            if !visit(owner, at, due, &mut through) {
                match due {
                    Due::Queue(i) | Due::Then(i) | Due::Completion(i, _) if DATA => {
                        if session(owner).defer_due_mutation(i, true) {
                            deferred.push(i);
                        }
                    }
                    _ => break,
                }
            }
        }
        for i in deferred {
            session(owner).defer_due_mutation(i, false);
        }
        !exhausted
    }

    /// Mark a mutation's queued head as deferred (stalled) or ready again.
    pub fn defer_due_mutation(&mut self, index: usize, deferred: bool) -> bool {
        self.data_mut()
            .is_some_and(|book| book.defer(index, deferred))
    }

    /// Snapshot of root slots, derives, and resources used to detect whether a
    /// standing commit changed state since a stalled queue head refused.
    pub fn queue_stall_basis(&self) -> Vec<Value> {
        let mut basis = Vec::with_capacity(
            self.plan.slots.len()
                + self.plan.derives.len()
                + if DATA { self.plan.resources.len() } else { 0 },
        );
        basis.extend(
            self.plan
                .slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.owner.is_none())
                .filter_map(|(i, _)| self.slot(SlotsId(i as u32)).cloned()),
        );
        basis.extend(
            (0..self.plan.derives.len())
                .filter_map(|i| self.derive(exact_plan::DerivesId(i as u32)).cloned()),
        );
        if DATA {
            basis.extend(
                (0..self.plan.resources.len()).filter_map(|i| self.resource_value(i).cloned()),
            );
        }
        basis
    }

    /// Run the first due action, queue head, or timer in its own transaction.
    pub fn run_due(&mut self) -> Result<Vec<SlotsId>, ActionError> {
        self.run_due_at(false, self.now_ms)
    }

    /// Run the first due action, queue head, or timer with explicit live-clock parameters.
    pub fn run_due_at(&mut self, live: bool, cutoff: f64) -> Result<Vec<SlotsId>, ActionError> {
        let Some((at, due)) = self.due_for_clock(live) else {
            return Ok(vec![]);
        };
        match due {
            Due::LiveTime => self.tick_live_times(),
            Due::Timer(index) if const { SELECT & TIMERS != 0 } => {
                timers::step(self, index, live, cutoff)
            }
            Due::Poll(index) if DATA => {
                let (old_key, resource) = {
                    let state = self.state.as_mut().ok_or(ActionError::MissingRouter)?;
                    let old_key = state.change_key;
                    let resource = state
                        .data
                        .as_mut()
                        .and_then(|d| d.step_poll(index, &self.plan, self.now_ms, at, live, cutoff))
                        .ok_or(ActionError::MissingRouter)?;
                    state.change_key = Some(at);
                    (old_key, resource)
                };
                let res = self.settle_intents(super::turns::refresh_rows(&[resource]));
                if let Some(state) = self.state.as_mut() {
                    state.change_key = old_key;
                }
                res
            }
            #[cfg(exact_live_reads)]
            Due::Feed(index) if DATA => self.ask_feed(index),
            due if DATA
                && SELECT & SCHEDULED != 0
                && self.state.as_ref().is_some_and(|s| s.schedule) =>
            {
                scheduled::step(self, at, due)
            }
            _ => Err(ActionError::Core(CoreVerdict::Refused(
                exact_core::RefusalCause::Fault(CoreFault::InvalidPlan),
            ))),
        }
    }

    /// Drained work events for turn records; empty on products without data links.
    pub fn work_events(&mut self) -> Events {
        self.data_mut()
            .map_or_else(Events::default, |d| d.take_events())
    }
}

#[test]
fn equal_resource_writes_leave_the_baked_value_released() {
    use exact_plan::{builder::PlanBuilder, ResourcesId};
    let source =
        "component App\n  resource label = read() as shape string\n  view\n    text \"Ready\"\n";
    let mut builder = PlanBuilder::from_plan(contract::compile(source).unwrap());
    let value = Value::str(&"hello".repeat(512));
    builder.set_resource_initial(ResourcesId(0), &value);
    builder.set_resource_initial_args(ResourcesId(0), &[]);
    let mut session = crate::boot(
        &builder.finish().unwrap(),
        7,
        Constraints::new(20480, 40960),
    )
    .unwrap();
    session.visit_baked(|_, _, v| assert_eq!(v, &value));
    let state = session.state.as_ref().unwrap();
    let baked = state.released_baked(0).unwrap();
    assert_eq!(state.resource_write(0, value.clone()), Value::Unit);
    assert!(baked.decoded.get().is_none());
    assert_eq!(state.resource_cell(0), &value);
}
