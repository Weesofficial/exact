use super::*;
use alloc::rc::Weak;
use core::any::Any;
use exact_plan::SlotsId;

// Only a plan with conditional mutations links the observer index.
// Reserve one entry per declaration before the first turn.
pub(super) struct Observers<const N: usize>([Vec<(usize, Weak<str>)>; N]);

impl<const N: usize> Observers<N> {
    pub(super) fn remove(&mut self, index: usize) {
        self.0[0].retain(|(i, _)| *i != index);
    }

    pub(super) fn new(rows: impl Iterator + Clone) -> Self {
        Self(core::array::from_fn(|_| {
            Vec::with_capacity(rows.clone().count())
        }))
    }
}

impl<const N: usize> Default for Observers<N> {
    fn default() -> Self {
        Self::new(core::iter::empty::<()>())
    }
}

pub struct MutationEffects {
    pub flags: Vec<(usize, bool, Option<Failure>)>,
    pub value: Option<(SlotsId, Value)>,
    pub refresh: Vec<usize>,
    prepared: Box<dyn Any>,
}

impl MutationEffects {
    pub(crate) fn from_changes<const OWNERS: usize, const F: usize>(
        mut changes: MutationChanges<F>,
    ) -> Self {
        Self {
            flags: changes.flags::<OWNERS>().collect(),
            value: changes.value.take(),
            // Preparation needs every occurrence after demand combines equal targets.
            refresh: changes.refresh.clone(),
            prepared: Box::new(changes),
        }
    }
}

type Project =
    fn(&[Resource], usize, usize, usize, Option<&BTreeMap<usize, Question>>) -> Option<Value>;

struct OwnerLinks {
    entries: fn(&dyn Book) -> &[(usize, Weak<str>)],
    update: fn(&mut dyn Book, usize, Option<Weak<str>>, f64),
}

/// The borrowed view keeps optional operations out of the book's vtable.
pub struct ResourceRows<'a> {
    pub(crate) rows: &'a [Resource],
    owners: Option<&'static OwnerLinks>,
    project: Option<Project>,
}

impl<'a> ResourceRows<'a> {
    pub fn stand_ins(&self) -> impl Iterator<Item = &'a Value> {
        self.rows.iter().map(|row| &row.placeholder)
    }
}

impl dyn Book {
    pub fn observers(&self) -> Option<&[(usize, Weak<str>)]> {
        Some((self.resources().owners?.entries)(self))
    }

    pub fn observe(&mut self, index: usize, address: Weak<str>) {
        (self.resources().owners.unwrap().update)(self, index, Some(address), 0.);
    }

    pub fn detach(&mut self, index: usize, now: f64) {
        (self.resources().owners.unwrap().update)(self, index, None, now);
    }

    /// Newly committed compiled answers, in declaration order.
    pub fn take_baked(&self) -> impl Iterator<Item = (usize, &[Value])> {
        self.resources()
            .rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let baked = row.baked.as_ref()?;
                baked
                    .ready
                    .replace(false)
                    .then_some((i, baked.args.as_slice()))
            })
    }

    pub fn stand_in(&self, index: usize) -> &Value {
        &self.resources().rows[index].placeholder
    }

    pub fn page_budget(&self, cap: Capability) -> Option<(u64, usize)> {
        let Target::Resource(index) = self.target(cap)? else {
            return None;
        };
        Some(self.resources().rows[index].pages()?.remaining())
    }

    pub fn page_answer(
        &self,
        index: usize,
        plan: &Plan,
        run: Run,
        scope: &mut dyn Scope,
        answer: Answer,
    ) -> Result<Question, Trap> {
        self.resources()
            .rows
            .get(index)
            .and_then(Resource::pages)
            .ok_or(Trap::Malformed { pc: 0 })?
            .answer(plan, run, scope, answer)
    }

    pub fn page_projections(&self, index: usize) -> Option<&projection::Cache> {
        Some(&self.resources().rows.get(index)?.pages()?.projection)
    }

    #[cfg(debug_assertions)]
    pub fn page_materialized(&self, index: usize) -> Option<bool> {
        let pages = self.resources().rows.get(index)?.pages()?;
        Some(pages.aggregate.get().is_some())
    }

    pub fn projected(
        &self,
        cell: usize,
        derive: usize,
        questions: Option<&BTreeMap<usize, Question>>,
    ) -> Option<Value> {
        let rows = self.resources();
        (rows.project?)(
            rows.rows,
            self.cell(0, ResourcePart::Value),
            cell,
            derive,
            questions,
        )
    }
}

// The selected Data type and its object-safe interface share every signature and cfg.
macro_rules! book {
    (
        $(const $param:ident: $kind:ty,)*
        $(
            $(#[$attr:meta])*
            fn $name:ident $(<$lt:lifetime>)? ($($args:tt)*) $(-> $ret:ty)? $body:block
        )*
    ) => {
        /// The implementation is named only by a selected source link. Prepared
        /// work crosses back into the same book after the core seals the turn.
        pub trait Book: Any {
            $(
                $(#[$attr])*
                fn $name $(<$lt>)? ($($args)*) $(-> $ret)?;
            )*
        }

        impl<$(const $param: $kind),*> Book for Data<$($param),*> {
            $(
                $(#[$attr])*
                fn $name $(<$lt>)? ($($args)*) $(-> $ret)? $body
            )*
        }
    };
}

book! {
    const SENDS: bool,
    const CALLS: bool,
    const MEMBERS: bool,
    const PAGINATED: bool,
    const F: usize,
    const W: usize,
    const OWNERS: usize,

    #[cfg(debug_assertions)]
    fn retained_work(&self) -> String {
        format!(
            "tickets {} {:?} retired {:?} pending {:?} sent {} mutations {:?} due {:?} writers {:?}",
            self.next,
            self.live.iter().collect::<BTreeMap<_, _>>(),
            self.retired.list(),
            self.pending_failures,
            self.sent,
            self.mutations,
            self.due(),
            self.refresh_writers
        )
    }

    #[cfg(debug_assertions)]
    fn member_work(&self, family: usize) -> Option<(usize, usize)> {
        Some(self.resources.get(family)?.family()?.live.work())
    }

    fn resources(&self) -> ResourceRows<'_> {
        ResourceRows {
            rows: &self.resources,
            owners: if OWNERS == 0 {
                None
            } else {
                Some(&OwnerLinks {
                    entries: |book| {
                        let data = (book as &dyn Any).downcast_ref::<Self>().unwrap();
                        &data.observers.0[0]
                    },
                    update: |book, index, address, now| {
                        let data = (book as &mut dyn Any).downcast_mut::<Self>().unwrap();
                        if let Some(address) = address {
                            let entries = &mut data.observers.0[0];
                            if data.mutations[index].needs_observer()
                                && !entries.iter().any(|(i, _)| *i == index)
                            {
                                entries.push((index, address));
                            }
                        } else {
                            data.observers.remove(index);
                            let mut row = core::mem::take(&mut data.mutations[index]);
                            row.detach();
                            data.install_row(index, row, now);
                        }
                    },
                })
            },
            project: if PAGINATED {
                Some(projection::read)
            } else {
                None
            },
        }
    }

    fn sampled_rows(&self) -> &[usize] {
        self.viewport.as_ref().map_or(&[], |view| &view.rows)
    }

    fn viewport_sample_mut(&mut self) -> Option<&mut viewport::Sample> {
        Some(&mut self.viewport.as_mut()?.sample)
    }

    fn surface_rows(&self) -> &[usize] {
        self.terminal_surface
            .as_ref()
            .map_or(&[], |surf| &surf.rows)
    }

    fn replace_terminal_surface(
        &mut self,
        sample: terminal_surface::Sample,
    ) -> Option<terminal_surface::Sample> {
        let surf = self.terminal_surface.as_mut()?;
        (surf.sample != sample).then(|| core::mem::replace(&mut surf.sample, sample))
    }

    fn host_fact_rows(&self) -> &[usize] {
        self.host_facts.as_ref().map_or(&[], |h| &h.rows)
    }

    fn replace_window_page(
        &mut self,
        page: Option<exact_plan::page::Page>,
    ) -> Option<exact_plan::page::Page> {
        let facts = &mut self.host_facts.as_mut()?.sample;
        core::mem::replace(&mut facts.window_page, page)
    }

    fn host_facts(&self) -> Option<&host_facts::HostFacts> {
        self.host_facts.as_ref().map(|h| &h.sample)
    }

    #[cfg(any(not(exact_core_product), exact_localized))]
    fn replace_resolved_locale(&mut self, tag: String) -> Option<String> {
        let sample = &mut self.host_facts.as_mut()?.sample;
        Some(core::mem::replace(&mut sample.resolved_locale, tag))
    }

    fn replace_host_facts(
        &mut self,
        facts: host_facts::HostFacts,
    ) -> Option<host_facts::HostFacts> {
        let host = self.host_facts.as_mut()?;
        // Preferences have already selected resolvedLocale. Keep the latest list
        // for the next host update without refreshing resources for it alone.
        #[cfg(any(not(exact_core_product), exact_localized))]
        if host.sample.preferred_languages != facts.preferred_languages {
            let mut next = facts;
            let before = core::mem::take(&mut host.sample.preferred_languages);
            let after = core::mem::take(&mut next.preferred_languages);
            let changed = host.sample != next;
            host.sample.preferred_languages = before;
            next.preferred_languages = after;
            let old = core::mem::replace(&mut host.sample, next);
            return changed.then_some(old);
        }
        (host.sample != facts).then(|| core::mem::replace(&mut host.sample, facts))
    }

    #[cfg(not(exact_core_no_std))]
    fn enable_accounts(&mut self) -> String {
        let acc = self
            .account
            .get_or_insert_with(|| Box::new(AccountState::fresh()));
        acc.seal.clone()
    }

    #[cfg(not(exact_core_no_std))]
    fn account_seal(&self) -> Option<&str> {
        self.account.as_deref().map(|a| a.seal.as_str())
    }

    #[cfg(not(exact_core_no_std))]
    fn note_account_answer(&mut self, resource: usize, value: &Value) {
        if let Some(acc) = self.account.as_deref_mut() {
            if self
                .resources
                .get(resource)
                .is_some_and(|r| r.sample == SampleKind::Account)
            {
                acc.cached = Some(value.clone());
            }
        }
    }

    fn due(&self) -> Option<(f64, Due)> {
        let mutation = SENDS
            .then(|| self.due.first().map(|(at, due)| (f64::from_bits(at), due)))
            .flatten();
        let poll = self.polls.as_ref().and_then(|p| p.due());
        #[cfg(exact_live_reads)]
        let feed = self.feeds.due();
        #[cfg(not(exact_live_reads))]
        let feed = None;
        [mutation, poll, feed]
            .into_iter()
            .flatten()
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
    }

    fn step_poll(
        &mut self,
        index: usize,
        plan: &Plan,
        now_ms: f64,
        nominal: f64,
        live: bool,
        cutoff: f64,
    ) -> Option<usize> {
        self.polls
            .as_mut()?
            .step(index, plan, now_ms, nominal, live, cutoff)
    }

    fn reschedule_poll(&mut self, index: usize, nominal: f64, done: f64, cutoff: f64) {
        if let Some(polls) = self.polls.as_mut() {
            polls.reschedule_live(index, nominal, done, cutoff);
        }
    }

    /// The request that asks feed `index` again, with the arguments its answer has.
    #[cfg(exact_live_reads)]
    fn feed_work(&self, plan: &Plan, index: usize) -> Option<Work> {
        let row = &self.resources[index];
        #[cfg(not(exact_core_no_std))]
        let seal = self.account.as_deref().map(|a| a.seal.as_str());
        #[cfg(exact_core_no_std)]
        let seal: Option<&str> = None;
        match row.request(plan, row.held.asked.clone()?, None, true, seal) {
            Question::Ask { work, .. } => Some(work),
            _ => None,
        }
    }

    /// Send `work` for feed `index` without touching what the screen shows. `turn` cancels
    /// the ask this one replaces, if any, and issues the new one.
    #[cfg(exact_live_reads)]
    fn ask_feed(
        &mut self,
        index: usize,
        work: Work,
        turn: &mut dyn FnMut(Option<CapabilityRecord>) -> Result<CapabilityRecord, CoreVerdict>,
    ) -> Result<(), CoreVerdict> {
        let next = self.next.checked_add(1).ok_or(CoreVerdict::ResourceExhausted)?;
        let old = self.resources[index].held.active;
        if let Some(old) = old {
            (self.retired.reserve_for(old.ticket)).map_err(|_| CoreVerdict::ResourceExhausted)?;
        }
        let record = turn(old.map(|cap| cap.record))?;
        if let Some(Capability { ticket, .. }) = old {
            self.live.remove(&ticket);
            self.retired.insert(ticket);
            self.cancelled.push(ticket);
            self.events.cancelled.push(ticket);
        }
        let cap = Capability { ticket: self.next, record };
        self.next = next;
        self.resources[index].held.active = Some(cap);
        self.live.insert(cap.ticket, (cap, Target::Resource(index)));
        self.push_work(cap, work);
        self.feeds.asked(index);
        Ok(())
    }

    #[cfg(exact_live_reads)]
    fn feed_hearing(&self, index: usize, body: Option<&[u8]>) -> Option<feeds::Hearing> {
        self.feeds.hearing(index, body)
    }

    #[cfg(exact_live_reads)]
    fn feed_hides(&self, index: usize, same: bool) -> bool {
        self.feeds.hides(index, same)
    }

    #[cfg(exact_live_reads)]
    fn feed_heard(&mut self, index: usize, heard: feeds::Heard<'_>, now: f64) {
        // Settling the reply can close the resource or ask it something else.
        let held = &self.resources[index].held;
        if held.asked.is_some() && held.active.is_none() {
            self.feeds.heard(index, heard, now);
        }
    }

    #[cfg(exact_live_reads)]
    fn hide_feeds(&mut self, hidden: bool, now: f64) -> bool {
        let rows = &self.resources;
        self.feeds.set_hidden(hidden, |i| rows[i].held.active.is_some(), now)
    }

    fn set_follow(&mut self, index: usize, armed: bool, now: f64) {
        if SENDS {
            let mut row = core::mem::take(&mut self.mutations[index]);
            row.follow = armed;
            self.install_row(index, row, now);
        }
    }

    fn next_failure(&self, index: usize) -> Option<&Value> {
        self.mutations[index].next_failure()
    }

    fn finish_follow(&mut self, index: usize, now: f64) {
        Data::finish_follow(self, index, now);
    }

    fn defer(&mut self, index: usize, deferred: bool) -> bool {
        if !SENDS {
            return false;
        }
        let row = &mut self.mutations[index];
        if row.deferred == deferred || (deferred && row.armed.is_none()) {
            return false;
        }
        row.deferred = deferred;
        self.due
            .set(index, (!deferred).then_some(row.armed).flatten());
        true
    }

    fn waiting(&self, index: usize) -> usize {
        if SENDS {
            self.mutations[index].waiting.len()
        } else {
            0
        }
    }

    fn binding(&self, index: usize) -> usize {
        self.resources[index].binding
    }

    fn bind(&mut self, index: usize, binding: usize) {
        self.resources[index].binding = binding;
    }

    fn cell(&self, index: usize, part: ResourcePart) -> usize {
        if PAGINATED && part as usize >= 4 {
            let ordinal = self.resources[index].pages().expect("page cell").ordinal;
            return pages::cell(self.local_slots, self.resources.len(), ordinal, part);
        }
        self.local_slots + index * 4 + part as usize
    }

    fn is_current(&self, index: usize) -> bool {
        let row = &self.resources[index];
        if PAGINATED {
            if let Some(pages) = row.pages() {
                return pages.current();
            }
        }
        if MEMBERS {
            if let Some(family) = row.family() {
                return family.live.current();
            }
        }
        row.held.is_current_asked(row.context)
    }

    fn question_current(&self, index: usize, question: &Question) -> bool {
        let row = &self.resources[index];
        match question {
            Question::Sample(_) | Question::Baked { .. } => true,
            Question::Close | Question::Unmount(_) => false,
            Question::Family(update) | Question::Pages(update) => update.current,
            Question::Reuse { args }
            | Question::Rejected { args, .. }
            | Question::Ask { args, .. } => row.held.is_current(args, row.context),
        }
    }

    fn failure_readers(&self) -> &[usize] {
        &self.failure_readers
    }

    #[cfg(not(exact_core_no_std))]
    fn failure_message(&self, index: usize) -> Option<&str> {
        self.resources.get(index)?.held.failure.as_deref()
    }

    fn cause<'a>(&'a self, resource: usize, question: &'a Question) -> Option<&'a Failure> {
        match question {
            Question::Rejected { cause, .. } => Some(cause),
            Question::Pages(update) if PAGINATED => update.get::<pages::Change>()?.cause(),
            Question::Family(update) if MEMBERS => {
                update.cause(&self.resources[resource].family()?.live)
            }
            _ => None,
        }
    }

    fn ask(
        &self,
        index: usize,
        plan: &Plan,
        run: Run,
        scope: &mut dyn Scope,
        demand: Demand,
        prior: Option<&Question>,
        layout: Option<Value>,
    ) -> Result<Option<Question>, Trap> {
        let res = &self.resources[index];
        let sample = layout.or_else(|| match res.sample {
            SampleKind::None => None,
            SampleKind::Viewport => self
                .viewport
                .as_ref()
                .and_then(|v| (v.project)(plan, res.ty, &v.sample)),
            SampleKind::TerminalSurface => self
                .terminal_surface
                .as_ref()
                .and_then(|s| (s.project)(plan, res.ty, &s.sample)),
            SampleKind::HostFact => self
                .host_facts
                .as_ref()
                .and_then(|h| (h.project)(plan, &plan.resources[index], &h.sample)),
            SampleKind::Poll(entry) => self.polls.as_ref().map(|p| p.entries[entry].value.clone()),
            #[cfg(not(exact_core_no_std))]
            SampleKind::Account => self.account.as_deref().and_then(|a| a.cached.clone()),
            #[cfg(exact_core_no_std)]
            SampleKind::Account => None,
        });
        #[cfg(not(exact_core_no_std))]
        let seal = self.account.as_deref().map(|a| a.seal.as_str());
        #[cfg(exact_core_no_std)]
        let seal: Option<&str> = None;
        res.ask::<MEMBERS, PAGINATED>(plan, run, scope, demand, prior, sample, seal)
    }

    fn state(&self, cap: Capability) -> TicketState {
        if self.target(cap).is_some() {
            TicketState::Live
        } else if usize::try_from(cap.ticket).is_ok_and(|ticket| self.retired.contains(ticket)) {
            TicketState::Cancelled
        } else if cap.ticket > 0 && cap.ticket < self.next {
            TicketState::Consumed
        } else {
            TicketState::Unknown
        }
    }

    /// The target of a live capability, from its issuing record.
    fn target(&self, cap: Capability) -> Option<Target> {
        Data::target(self, cap)
    }

    fn is_http(&self, target: Target) -> bool {
        match target {
            Target::Resource(index) | Target::Member { family: index, .. } => {
                self.resources[index].fetch.is_some()
            }
            Target::Mutation { fetch, .. } => fetch.is_some(),
        }
    }

    /// The canonical asked arguments currently held for root resource `index`, if any.
    fn resource_asked(&self, index: usize) -> Option<&[Value]> {
        self.resources.get(index)?.held.asked.as_deref()
    }

    /// The type a reply to this target settles: the resource's or the mutation's.
    fn reply_type(&self, plan: &Plan, target: Target) -> TypesId {
        match target {
            Target::Resource(index) | Target::Member { family: index, .. } => {
                self.resources[index].ty
            }
            Target::Mutation { index, .. } => plan.mutations[index].ty,
        }
    }

    /// The reply to `target`, decoded against `held`, the value a resource holds.
    fn decode(&self, plan: &Plan, target: Target, body: &[u8], held: Option<&Value>) -> Answer {
        let value = match target {
            Target::Resource(index) | Target::Member { family: index, .. } => {
                self.resources[index].decode::<PAGINATED>(plan, body, held)?
            }
            Target::Mutation { index, fetch, .. } => {
                let fetch = fetch.ok_or_else(Failure::unspecified)?;
                self.fetch_link.and_then(|link| {
                    (link.reply)(
                        plan,
                        &plan.fetches[fetch],
                        plan.mutations[index].ty,
                        body,
                        None,
                    )
                })
            }
        };
        value.ok_or_else(|| self.body_failure(plan, target, body))
    }

    fn member_answer(
        &self,
        family: usize,
        id: usize,
        answer: Answer,
        prior: Option<Question>,
    ) -> Question {
        assert!(MEMBERS, "selected member delivery");
        let f = self.resources[family].family().expect("live member");
        let mut land = match prior {
            Some(Question::Family(change)) => change
                .payload
                .downcast::<members::Land>()
                .expect("member reply"),
            None => Box::new(members::Land::new(&f.live)),
            _ => unreachable!("member answers precede reasks"),
        };
        land.add(&f.live, id, answer, self.resources[family].context);
        ListChange::reply(land)
    }

    fn indexed_changes(
        &self,
        plan: &Plan,
        region: u32,
        questions: &BTreeMap<usize, Question>,
    ) -> Option<BTreeMap<usize, Value>> {
        if !MEMBERS {
            return None;
        }
        let family = members::indexed_family(plan, region)?;
        let Question::Family(change) = questions.get(&family)? else {
            return None;
        };
        let live = &self.resources[family].family()?.live;
        Some(change.get::<members::Land>()?.positions(live))
    }

    fn aggregate<'a>(&'a self, family: usize, question: Option<&'a Question>) -> Option<&'a Value> {
        if PAGINATED {
            if let Some(pages) = self.resources[family].pages() {
                return Some(pages.aggregate(question));
            }
        }
        if !MEMBERS {
            return None;
        }
        let live = &self.resources[family].family()?.live;
        Some(match question {
            Some(Question::Family(change)) => change.aggregate(live),
            _ => live.aggregate(),
        })
    }

    fn member_call_write(&mut self, index: usize, out: &mut String) -> bool {
        W != 0
            && self.resources[index]
                .family()
                .is_some_and(|family| self.writes.call_write(index, &family.live, out))
    }

    fn member_value(&self, family: usize, id: usize) -> Option<&Value> {
        if !MEMBERS {
            return None;
        }
        let f = self.resources.get(family)?.family()?;
        Some(f.live.value(id))
    }

    fn body_failure(&self, plan: &Plan, target: Target, body: &[u8]) -> Failure {
        let Some(diagnostic) = self.fetch_link.and_then(|link| link.failure) else {
            return Failure::unspecified();
        };
        let row = match target {
            Target::Resource(i) | Target::Member { family: i, .. } => {
                self.resources[i].fetch.as_ref().map(|(r, _)| r)
            }
            Target::Mutation { fetch, .. } => fetch.and_then(|i| plan.fetches.get(i)),
        };
        row.map_or_else(Failure::unspecified, |r| {
            (diagnostic.decode)(plan, r, self.reply_type(plan, target), body)
        })
    }

    fn take_calls(&mut self) -> Vec<Issued> {
        core::mem::take(&mut self.issued)
    }

    fn take_http(&mut self) -> Vec<IssuedHttp> {
        core::mem::take(&mut self.http)
    }

    fn take_cancelled(&mut self) -> Vec<u64> {
        core::mem::take(&mut self.cancelled)
    }

    fn take_events(&mut self) -> Events {
        core::mem::take(&mut self.events)
    }

    fn reserve_failure(&mut self) -> Result<(), CoreFault> {
        Ok(self.pending_failures.try_reserve(1)?)
    }

    fn pending_failures(&self) -> &[(Target, u64, Failure)] {
        &self.pending_failures
    }

    fn settled_failures(&mut self) {
        self.pending_failures.clear();
    }

    fn spent(
        &mut self,
        cap: Capability,
        refused: Option<Failure>,
        outcome: Result<(), Option<&str>>,
    ) {
        let Some((_, target)) = self.live.remove(&cap.ticket) else {
            return;
        };
        match target {
            Target::Resource(index) => {
                if let Some(cause) = refused {
                    self.pending_failures.push((target, 0, cause));
                } else if !PAGINATED || self.resources[index].pages().is_none() {
                    let held = &mut self.resources[index].held;
                    if outcome.is_ok() {
                        held.answered = held.asked.clone();
                    }
                    #[cfg(not(exact_core_no_std))]
                    {
                        held.failure = outcome.err().flatten().map(Into::into);
                    }
                }
                self.resources[index].held.active = None;
                self.resources[index].held.in_flight_http = None;
            }
            Target::Member { .. } => {
                if let Some(cause) = refused {
                    self.pending_failures.push((target, 0, cause));
                }
            }
            Target::Mutation { index, .. } => {
                if let Some(cause) = refused {
                    let seq = self.mutations[index].take_sequence(cap).unwrap_or(0);
                    self.pending_failures.push((target, seq, cause));
                }
            }
        }
    }

    fn mutations(
        &self,
        plan: &Plan,
        sends: Vec<Send>,
        writes: &mut Vec<(SlotsId, Value)>,
        head: Option<usize>,
        landed: Option<(Capability, Answer)>,
    ) -> Result<Option<MutationEffects>, CoreFault> {
        if !SENDS {
            return Ok(None);
        }
        let mut assigned = Vec::new();
        if !self.mutation_by_slot.is_empty() {
            assigned.extend(
                writes
                    .iter()
                    .filter_map(|(id, _)| self.mutation_by_slot.get(id).copied()),
            );
            assigned.sort_unstable();
            assigned.dedup();
        }
        if assigned.is_empty()
            && head.is_none()
            && sends.is_empty()
            && landed.is_none()
            && !self
                .pending_failures
                .iter()
                .any(|(t, _, _)| matches!(t, Target::Mutation { .. }))
        {
            return Ok(None);
        }
        let changes = Data::mutations(self, plan, sends, assigned, writes, head, landed)?;
        Ok(Some(MutationEffects::from_changes::<OWNERS, F>(changes)))
    }

    fn prepare<'a>(
        &mut self,
        plan: &Plan,
        turn: &mut Turn<'_>,
        questions: BTreeMap<usize, Question>,
        mutations: Option<MutationEffects>,
        reads: &dyn Fn(usize) -> Option<RootReads<'a>>,
    ) -> Result<Box<dyn Any>, CoreFault> {
        let bits = match mutations {
            Some(m) => *m.prepared.downcast().map_err(|_| CoreFault::InvalidPlan)?,
            None => MutationChanges::default(),
        };
        Ok(Box::new(Data::prepare(
            self, plan, turn, questions, bits, reads,
        )?))
    }

    fn install(&mut self, prepared: Box<dyn Any>, now: f64) {
        Data::install(
            self,
            *prepared
                .downcast::<Prepared<F>>()
                .expect("same source work book"),
            now,
        );
    }

    #[cfg(not(exact_core_no_std))]
    fn canonical_encode(&self, omit_cached: bool, out: &mut Vec<u8>) -> BTreeMap<u64, u64> {
        let mut ticket_map = BTreeMap::new();
        out.extend_from_slice(&(self.resources.len() as u64).to_le_bytes());
        for row in &self.resources {
            out.push(u8::from(row.held.closed));
            out.push(u8::from(row.held.unmounted));
            if !omit_cached {
                for args in [&row.held.asked, &row.held.answered] {
                    push_opt_bytes(out, args.as_deref().map(encode_list).as_deref());
                }
            }
            out.push(u8::from(row.held.active.is_some()));
            if let Some(cap) = row.held.active {
                push_ticket(&mut ticket_map, cap.ticket(), out);
            }
            push_opt_bytes(out, row.held.failure.as_deref().map(str::as_bytes));
            if let Some(pages) = PAGINATED.then(|| row.pages()).flatten() {
                out.push(2);
                pages.canonical_encode(omit_cached, out);
            } else if let Some(set) = MEMBERS.then(|| row.family()).flatten() {
                out.push(1);
                set.live.canonical_encode(omit_cached, &mut ticket_map, out);
            } else {
                out.push(0);
            }
        }
        out.extend_from_slice(&(self.mutations.len() as u64).to_le_bytes());
        for mutation in &self.mutations {
            mutation.canonical_encode::<OWNERS>(&mut ticket_map, out);
        }
        let mut live_keys: Vec<_> = self.live.keys().copied().collect();
        live_keys.sort_unstable();
        for ticket in live_keys {
            let next = ticket_map.len() as u64;
            ticket_map.entry(ticket).or_insert(next);
        }
        out.extend_from_slice(&(self.pending_failures.len() as u64).to_le_bytes());
        for (target, _, failure) in &self.pending_failures {
            let (tag, a, b) = match *target {
                Target::Resource(i) => (1u8, i as u64, None),
                Target::Member { family, id } => (2, family as u64, Some(id as u64)),
                Target::Mutation { index, .. } => (3, index as u64, None),
            };
            out.push(tag);
            out.extend_from_slice(&a.to_le_bytes());
            if let Some(b) = b {
                out.extend_from_slice(&b.to_le_bytes());
            }
            push_bytes(out, &failure.report().unwrap_or(&Value::NONE).to_bytes());
        }
        let due = self.due();
        out.push(u8::from(due.is_some()));
        if let Some((at, due)) = due {
            out.extend_from_slice(&at.to_bits().to_le_bytes());
            let (tag, idx) = match due {
                Due::Then(i) => (1u8, i as u64),
                Due::Completion(i, _) => (6, i as u64),
                Due::Queue(i) => (2, i as u64),
                Due::Timer(i) => (3, i as u64),
                Due::Poll(i) => (4, i as u64),
                Due::LiveTime => (5, 0),
                #[cfg(exact_live_reads)]
                Due::Feed(i) => (7, i as u64),
            };
            out.push(tag);
            out.extend_from_slice(&idx.to_le_bytes());
        }
        ticket_map
    }
}
