//! Resource and derive settlement, split from the runner's commit shell.

use super::{DataError, DataSource, ResourceState, Runner, RunnerError, Target};
use crate::held::Held;
use crate::request::{Answer, Request};
use crate::vm::{self, Env, Trap};
use exact_plan::{ResourcesRow, TypeKind, Value};

/// What the published derives were computed against: an input equal to
/// its value here has not changed since the last successful settlement.
#[derive(Clone)]
pub(super) struct Settled {
    slots: Vec<Value>,
    now_ms: f64,
    pending_res: Vec<bool>,
    current_res: Vec<bool>,
    failed_res: Vec<Option<crate::failure::Failure>>,
    pending_mut: Vec<bool>,
    failed_mut: Vec<Option<crate::failure::Failure>>,
    store_readers: Vec<bool>,
    pub(super) resource_args: Vec<Vec<Value>>,
}

/// Which derives and resources this pass has settled, and which of them
/// differ from what was published last — in value or in store provenance,
/// which travels on even when the value does not change.
struct Progress<'a> {
    derives: &'a [Option<Value>],
    derive_changed: &'a [bool],
    resources: &'a [bool],
    resource_changed: &'a [bool],
    pending_res: &'a [bool],
    current_res: &'a [bool],
}

enum RequestEffect {
    None,
    Answered,
    Later {
        args: Vec<Value>,
        requests: Vec<Request>,
        forced: bool,
    },
    /// Refused by a turn over its budget: held to be asked again
    /// (`overrun.rs`), as an ask in flight.
    Wait {
        args: Vec<Value>,
        reasks: usize,
        forced: bool,
        why: String,
    },
}

impl<D: DataSource> Runner<D> {
    /// What a resource shows while its source hasn't answered and nothing
    /// is kept (LLP 1048.003 D6): its declared placeholder row's value this
    /// pass, or a list's or an option's empty value.
    fn placeholder(
        &self,
        i: usize,
        row: &ResourcesRow,
        resources: &[Option<Held>],
    ) -> Option<Value> {
        match row.placeholder {
            Some(p) => resources[p.0 as usize]
                .as_ref()
                .map(|h| h.get(&self.plan).clone()),
            // @ref LLP 1054.000.002 D1/D3 — a declared `else empty(…)`, or
            // the type's zero.
            None if row.placeholder_value.len > 0 => {
                Value::from_bytes(self.plan.bytes(row.placeholder_value)).ok()
            }
            // A declared `else source()` row must answer now: no zero hides
            // one that answers later (its owner is refused, by name).
            None if self.is_placeholder_row(i) => None,
            None => zero(&self.plan, row.ty),
        }
    }

    /// A store reader whose build-time answer, the bake's empty store's,
    /// is passed over for its declared placeholder: before its source is
    /// ready, at a launch whose store held granted secrets the bake never
    /// saw (LLP 1027 D4, approved 2026-10-10). Without an `else` it stands.
    fn secrets_unseen(&self, i: usize, row: &ResourcesRow, resources: &[Option<Held>]) -> bool {
        !self.source_ready(self.plan.str(row.source))
            && self.resources[i].store_reader
            && row.placeholder.map_or(row.placeholder_value.len > 0, |p| {
                resources[p.0 as usize].is_some()
            })
            && self.store.opened_with_secrets()
    }

    /// Whether resource `i` is another's `else` row (LLP 1048.003 D6).
    pub(super) fn is_placeholder_row(&self, i: usize) -> bool {
        self.resource_rows()
            .any(|r| r.placeholder.is_some_and(|p| p.0 as usize == i))
    }

    /// A resource whose source answers later with nothing to show: no
    /// answer kept for its arguments and no placeholder (LLP 1048.003 D6).
    fn unanswerable(&self, i: usize) -> RunnerError {
        let name = self.plan.str(self.resource_row(i).name);
        let owner = self
            .resource_rows()
            .find(|r| r.placeholder.is_some_and(|p| p.0 as usize == i));
        let (resource, message) = match owner {
            Some(owner) => (
                self.plan.str(owner.name),
                "its placeholder answers later; a placeholder answers now".to_string(),
            ),
            None => (
                name,
                format!("answers later, with nothing kept for these arguments: declare a placeholder, `resource {name} = … else source()`"),
            ),
        };
        RunnerError::Data {
            resource: resource.to_string(),
            error: DataError::Unavailable(message),
        }
    }

    pub(super) fn check_shape(&self, i: usize, value: &Value) -> Result<(), RunnerError> {
        let row = self.resource_row(i);
        #[cfg(test)]
        tests::SHAPE_CHECKS.with(|count| count.set(count.get() + 1));
        if self.conforms(value, row.ty) {
            Ok(())
        } else {
            Err(self.shape(self.plan.str(row.name).to_string(), value, row.ty))
        }
    }

    /// Settle derives and resources in plan order, retrying pending inputs until
    /// all settle or a cycle refuses the commit. At boot a resource can take a
    /// compiled answer whose arguments match (LLP 1038 D5).
    pub(super) fn settle(&mut self, boot: bool) -> Result<(), RunnerError> {
        self.settle_with_read(boot, None)
    }

    pub(super) fn settle_with_read(
        &mut self,
        boot: bool,
        ordinary: Option<usize>,
    ) -> Result<(), RunnerError> {
        let mut effects = Vec::new();
        let result = self.settle_pass(boot, ordinary, &mut effects);
        if result.is_err() {
            // A refused pass hands nothing out: the `Later` answers it
            // collected are dropped, and their sources forget the calls
            // (LLP 1027.002 D3, the cleanup of rolled-back calls).
            for effect in effects {
                if let RequestEffect::Later { requests, .. } = effect {
                    for request in &requests {
                        self.discard_request(request);
                    }
                }
            }
        }
        result
    }

    /// Whether every input `reads` names has settled in this pass to the
    /// value it had when the published values were computed.
    fn unchanged(&self, reads: &crate::instance::DepReads, now: &Progress<'_>) -> bool {
        use crate::instance::Input;
        let Some(base) = self
            .settled
            .as_ref()
            .filter(|_| !self.full && !reads.opaque)
        else {
            return false;
        };
        self.sites.deps().inputs(reads).all(|input| match input {
            Input::Slot(k) => crate::compare::equivalent(&base.slots[k], &self.slots[k]),
            Input::Derive(j) => now.derives[j].is_some() && !now.derive_changed[j],
            Input::Resource(r) => {
                now.resources[r]
                    && !now.resource_changed[r]
                    && base.store_readers[r] == self.resources[r].store_reader
            }
            // `current(x)` reads this input too (LLP 1161.001).
            Input::PendingResource(r) => {
                now.resources[r]
                    && base.pending_res[r] == now.pending_res[r]
                    && base.current_res.get(r) == now.current_res.get(r)
            }
            Input::FailedResource(r) => {
                now.resources[r]
                    && base.failed_res[r]
                        == crate::failure::state(
                            crate::vm::Column::rows(&self.resources, |row| &row.failed_args),
                            crate::vm::Column::rows(&self.resources, |row| &row.failed_why),
                            r,
                        )
            }
            Input::PendingMutation(m) => {
                base.pending_mut[m] == self.pending_mut[m]
                    && base.failed_mut[m] == self.failed_mut[m]
            }
            Input::Clock => base.now_ms.to_bits() == self.now_ms.to_bits(),
        })
    }

    fn settle_pass(
        &mut self,
        boot: bool,
        ordinary: Option<usize>,
        effects: &mut Vec<RequestEffect>,
    ) -> Result<(), RunnerError> {
        // Store provenance as the derives below will see it.
        let store_readers =
            crate::vm::Column::rows(&self.resources, |row| &row.store_reader).to_vec();
        // LLP 1016: what an action asked to re-request, the requests this
        // pass hands the host, and the pending flags as they will be —
        // published with the rest only when the pass succeeds.
        let mut force = std::mem::take(&mut self.refresh_next);
        // A later store pass must keep the first ask's refresh policy and overrun streak.
        let refreshing = force.clone();
        // Work on a copy of the committed resource states; publish only when
        // the whole pass succeeds, so a failure leaves every cache as it was.
        let mut states: Vec<Option<ResourceState>> =
            self.resources.iter().map(|row| row.state.clone()).collect();
        effects.clear();
        effects.resize_with(states.len(), || RequestEffect::None);
        // Which resources took their compiled value in this settlement: each
        // source is told once it is published (LLP 1027 D11).
        let mut adopted = vec![false; states.len()];
        let mut resource_args = vec![Vec::new(); states.len()];
        // What `current(x)` reads in this pass, set as each resource settles.
        let mut current_res = vec![false; states.len()];
        // Over a list (`each.rs`): each family's members in its list's
        // order, and the members whose elements left.
        let mut lists = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        let mut leaving = Vec::new();
        let mut passes = 0usize;
        loop {
            passes += 1;
            if passes > self.resources.len() + 1 {
                return Err(RunnerError::Cycle);
            }
            let mut derives: Vec<Option<Value>> = vec![None; self.plan.derives.len()];
            let mut derive_store_dependent = vec![false; self.plan.derives.len()];
            let mut resources: Vec<Option<Held>> = vec![None; self.resources.len()];
            let mut pending_res =
                crate::vm::Column::rows(&self.resources, |row| &row.pending).to_vec();
            let mut awaiting =
                crate::vm::Column::rows(&self.resources, |row| &row.awaiting).to_vec();
            for (i, effect) in effects.iter().enumerate() {
                match effect {
                    RequestEffect::None => {}
                    RequestEffect::Answered => {
                        pending_res[i] = false;
                        awaiting[i] = false;
                    }
                    // Asked in an earlier pass: no longer a stand-in
                    // waiting for its source, as that pass recorded.
                    RequestEffect::Later { .. } | RequestEffect::Wait { .. } => {
                        pending_res[i] = true;
                        awaiting[i] = false;
                    }
                }
            }
            let mut settled_res = vec![false; states.len()];
            let mut derive_changed = vec![false; self.plan.derives.len()];
            let mut resource_changed = vec![false; states.len()];
            loop {
                let mut progress = false;
                let mut all = true;
                for i in 0..self.plan.derives.len() {
                    if self.plan.derives[i].unsettled || derives[i].is_some() {
                        continue;
                    }
                    // Unchanged inputs, unchanged value: no evaluation.
                    let now = Progress {
                        derives: &derives,
                        derive_changed: &derive_changed,
                        resources: &settled_res,
                        resource_changed: &resource_changed,
                        pending_res: &pending_res,
                        current_res: &current_res,
                    };
                    if self.derives[i].is_some()
                        && self.unchanged(&self.sites.deps().derives[i], &now)
                    {
                        derives[i] = self.derives[i].clone();
                        derive_store_dependent[i] = self.derive_store_dependent[i];
                        progress = true;
                        continue;
                    }
                    let code = self.plan.derives[i].body;
                    self.derives_evaluated += 1;
                    let result = {
                        let env = Env {
                            plan: &self.plan,
                            strings: &self.strings,
                            router: self.router.as_deref(),
                            lists: self.links.lists,
                            format: self.links.format,
                            geometry: None,
                            slots: &self.slots,
                            derives: &derives,
                            resources: (&resources).into(),
                            params: &[],
                            frames: &[],
                            now_ms: self.now_ms,
                            pending_resources: (&pending_res).into(),
                            current_resources: (&current_res).into(),
                            failed_resources: crate::vm::Column::rows(&self.resources, |row| {
                                &row.failed_args
                            }),
                            failed_why: crate::vm::Column::rows(&self.resources, |row| {
                                &row.failed_why
                            }),
                            pending_mutations: &self.pending_mut,
                            failed_mutations: &self.failed_mut,
                            store_dependent_derives: &derive_store_dependent,
                            store_dependent_resources: crate::vm::Column::rows(
                                &self.resources,
                                |row| &row.store_reader,
                            ),
                        };
                        vm::eval(self.plan.code(code), &env, &[])
                    };
                    match result {
                        Ok(o) => {
                            if !self.conforms(&o.value, self.plan.derives[i].ty) {
                                if o.value.typed(&self.plan, self.plan.derives[i].ty) {
                                    return Err(RunnerError::NonFiniteValue {
                                        name: self.plan.str(self.plan.derives[i].name).to_string(),
                                    });
                                }
                                return Err(RunnerError::DeriveType {
                                    derive: self.plan.str(self.plan.derives[i].name).to_string(),
                                });
                            }
                            // Provenance is part of what a reader inherits.
                            derive_changed[i] =
                                self.derive_store_dependent.get(i) != Some(&o.store_dependent);
                            derive_store_dependent[i] = o.store_dependent;
                            // An equivalent result keeps the previous object,
                            // so identity survives for every memo downstream.
                            derives[i] = Some(match &self.derives[i] {
                                Some(old) if crate::compare::equivalent(old, &o.value) => {
                                    old.clone()
                                }
                                _ => {
                                    derive_changed[i] = true;
                                    o.value
                                }
                            });
                            progress = true;
                        }
                        Err(Trap::Pending { .. }) => all = false,
                        Err(t) => {
                            return Err(RunnerError::from(t).evaluated(|| {
                                format!("derive {:?}", self.plan.str(self.plan.derives[i].name))
                            }))
                        }
                    }
                }
                for i in 0..self.resources.len() {
                    if settled_res[i] {
                        continue;
                    }
                    // @ref LLP 1035.005.004 D2 — what an instance owns
                    // settles in its own row (`owned.rs`).
                    if self.settles_to_nothing(i) {
                        if self.owned_row(i).is_some() || self.plan.resources[i].owner.is_some() {
                            states[i] = None;
                            self.resources[i].store_reader = false;
                        }
                        settled_res[i] = true;
                        current_res[i] = false;
                        progress = true;
                        continue;
                    }
                    // A member settles once its family has read its list, and
                    // only while its element is listed.
                    if let Some((family, gone)) = self.member(i).map(|m| (m.family, m.gone)) {
                        let listed = match lists.get(&family) {
                            _ if gone => false,
                            None => {
                                all = false;
                                continue;
                            }
                            Some(order) => order.contains(&i),
                        };
                        if !listed {
                            // Leaving: let go when this settlement stands.
                            states[i] = None;
                            self.resources[i].store_reader = false;
                            settled_res[i] = true;
                            current_res[i] =
                                self.is_current(i, states[i].as_ref(), &resource_args[i]);
                            progress = true;
                            continue;
                        }
                    }
                    if self.is_family(i) {
                        if let Some(order) = lists.get(&i) {
                            if order.iter().any(|&m| !settled_res[m]) {
                                all = false;
                                continue;
                            }
                            let order = order.clone();
                            let (value, pending) = self.gather(i, &order, &resources, &pending_res);
                            pending_res[i] = pending;
                            let fresh = Held::new(value);
                            let shown = match &self.resources[i].value {
                                Some(old) if Held::equivalent(old, &fresh) => old.clone(),
                                _ => fresh,
                            };
                            resource_changed[i] = !matches!(
                                &self.resources[i].value,
                                Some(old) if Held::same(old, &shown)
                            );
                            let answer = Value::list(
                                order
                                    .iter()
                                    .map(|&m| {
                                        states[m]
                                            .as_ref()
                                            .expect("settled")
                                            .value
                                            .get(&self.plan)
                                            .clone()
                                    })
                                    .collect(),
                            );
                            resources[i] = Some(shown);
                            states[i] = Some(ResourceState {
                                inspection_generation: 0,
                                args: Vec::new(),
                                value: Held::new(answer),
                                store_revision: self.store.revision(),
                                placeholder: false,
                                kept_seed: false,
                                from_page: false,
                                origin: 0,
                                answered_for: None,
                                asleep: false,
                                slept: false,
                            });
                            settled_res[i] = true;
                            // A family is current when every listed member is (LLP 1161.001).
                            let all = order.iter().all(|&m| current_res[m]);
                            current_res[i] = self.settle_list_current(i, &order, all);
                            progress = true;
                            continue;
                        }
                        let elements = {
                            let env = Env {
                                plan: &self.plan,
                                strings: &self.strings,
                                router: self.router.as_deref(),
                                lists: self.links.lists,
                                format: self.links.format,
                                geometry: None,
                                slots: &self.slots,
                                derives: &derives,
                                resources: (&resources).into(),
                                params: &[],
                                frames: &[],
                                now_ms: self.now_ms,
                                pending_resources: (&pending_res).into(),
                                current_resources: (&current_res).into(),
                                failed_resources: crate::vm::Column::rows(&self.resources, |row| {
                                    &row.failed_args
                                }),
                                failed_why: crate::vm::Column::rows(&self.resources, |row| {
                                    &row.failed_why
                                }),
                                pending_mutations: &self.pending_mut,
                                failed_mutations: &self.failed_mut,
                                store_dependent_derives: &derive_store_dependent,
                                store_dependent_resources: crate::vm::Column::rows(
                                    &self.resources,
                                    |row| &row.store_reader,
                                ),
                            };
                            match self.elements(i, &env) {
                                Ok(elements) => elements,
                                Err(RunnerError::Trap(Trap::Pending { .. })) => {
                                    all = false;
                                    continue;
                                }
                                Err(error) => return Err(error),
                            }
                        };
                        let (order, gone, added) = self.join(i, elements);
                        let n = self.resources.len();
                        states.resize(n, None);
                        effects.resize_with(n, || RequestEffect::None);
                        adopted.resize(n, false);
                        resource_args.resize(n, Vec::new());
                        resources.resize(n, None);
                        pending_res.resize(n, false);
                        awaiting.resize(n, false);
                        settled_res.resize(n, false);
                        resource_changed.resize(n, false);
                        current_res.resize(n, false);
                        // A row a new member took may have settled empty in
                        // this pass already, while it was a left element's.
                        for m in added {
                            states[m] = None;
                            resources[m] = None;
                            pending_res[m] = false;
                            awaiting[m] = false;
                            settled_res[m] = false;
                            resource_changed[m] = false;
                        }
                        // A refresh of the list refreshes each element.
                        if force.contains(&i) {
                            force.retain(|f| *f != i);
                            force.extend(order.iter().filter(|m| !refreshing.contains(m)));
                        }
                        for m in gone {
                            if !leaving.contains(&m) {
                                leaving.push(m);
                            }
                        }
                        lists.insert(i, order);
                        all = false;
                        progress = true;
                        continue;
                    }
                    let row = self.resource_row(i).clone();
                    let ready = self.source_ready(self.plan.str(row.source));
                    // @ref LLP 1161.002 D2 — a closed gate asks nothing.
                    // An instance's request has the gate its frames read.
                    let want = self.owned_row(i).map(|o| o.want.clone());
                    // A launch instance's request takes the bake's answer as
                    // the root's does at boot; a later instance's asks (D8).
                    let launch = self.owned_row(i).map_or(boot, |o| o.launch);
                    let open = match row.gate.iter().next() {
                        _ if want.is_some() => want.as_ref().is_some_and(|w| w.open),
                        None => true,
                        Some(gate) => {
                            let code = self.plan.arg(gate).expr;
                            let result = {
                                let env = Env {
                                    plan: &self.plan,
                                    strings: &self.strings,
                                    router: self.router.as_deref(),
                                    lists: self.links.lists,
                                    format: self.links.format,
                                    geometry: None,
                                    slots: &self.slots,
                                    derives: &derives,
                                    resources: (&resources).into(),
                                    params: &[],
                                    frames: &[],
                                    now_ms: self.now_ms,
                                    pending_resources: (&pending_res).into(),
                                    current_resources: (&current_res).into(),
                                    failed_resources: crate::vm::Column::rows(
                                        &self.resources,
                                        |row| &row.failed_args,
                                    ),
                                    failed_why: crate::vm::Column::rows(&self.resources, |row| {
                                        &row.failed_why
                                    }),
                                    pending_mutations: &self.pending_mut,
                                    failed_mutations: &self.failed_mut,
                                    store_dependent_derives: &derive_store_dependent,
                                    store_dependent_resources: crate::vm::Column::rows(
                                        &self.resources,
                                        |row| &row.store_reader,
                                    ),
                                };
                                vm::eval(self.plan.code(code), &env, &[])
                            };
                            match result {
                                Ok(o) => o.value == Value::Bool(true),
                                Err(Trap::Pending { .. }) => {
                                    all = false;
                                    continue;
                                }
                                Err(t) => {
                                    return Err(RunnerError::from(t).evaluated(|| {
                                        let name = self.plan.str(self.resource_row(i).name);
                                        format!("resource {name:?} gate")
                                    }))
                                }
                            }
                        }
                    };
                    if !open {
                        // Idle: a request in flight is let go when this
                        // settlement stands, except an upload's, which goes on;
                        // the value stays and stops being an answer. A refresh
                        // or a store change asks nothing of it and is not
                        // remembered: waking asks it anyway (LLP 1161.002 D2).
                        self.resources[i].landing_read = false;
                        force.retain(|f| *f != i);
                        self.reconciling.retain(|r| *r != i);
                        let upload = self.uploading(i);
                        // Replace an earlier pass's effect: `Answered` has the
                        // commit let a request in flight go, and none leaves an
                        // upload's ticket. A `Later` was never handed out.
                        let idle = if upload {
                            RequestEffect::None
                        } else {
                            RequestEffect::Answered
                        };
                        if let RequestEffect::Later { requests, .. } =
                            std::mem::replace(&mut effects[i], idle)
                        {
                            for request in &requests {
                                self.discard_request(request);
                            }
                        }
                        pending_res[i] = upload;
                        self.resources[i].failed_args = None;
                        awaiting[i] = false;
                        if let Some(waiting) = &mut self.resources[i].waiting {
                            waiting.slept = true;
                        }
                        // A new instance sleeps on the page's answer at the
                        // arguments it wants, while the boot holds the page's
                        // answers, as a declared resource does (LLP
                        // 1035.005.004 D8). Its ask is dropped: a closed gate
                        // asks nothing.
                        let paged = (want.as_ref())
                            .filter(|_| states[i].is_none())
                            .and_then(|w| self.seed_member(i, &w.args, &mut Vec::new()));
                        self.forget_deferred(i);
                        let state = match states[i].take().or(paged) {
                            Some(s) => s.sleeping(),
                            None => {
                                let Some(v) = self.placeholder(i, &row, &resources) else {
                                    all = false;
                                    continue;
                                };
                                ResourceState {
                                    inspection_generation: 0,
                                    args: Vec::new(),
                                    value: Held::new(v),
                                    store_revision: self.store.revision(),
                                    placeholder: true,
                                    kept_seed: false,
                                    from_page: false,
                                    origin: 0,
                                    answered_for: None,
                                    asleep: true,
                                    slept: true,
                                }
                            }
                        };
                        let args = state.answered_args().to_vec();
                        let shown = self.shown(i, &args, &state.value, state.origin);
                        resource_changed[i] = !matches!(
                            &self.resources[i].value,
                            Some(old) if Held::same(old, &shown)
                        );
                        resources[i] = Some(shown);
                        resource_args[i] = state.args.clone();
                        states[i] = Some(state);
                        settled_res[i] = true;
                        current_res[i] = false;
                        progress = true;
                        continue;
                    }
                    // Waking asks again, forced: no request is kept across
                    // idleness (LLP 1161.002 D3).
                    let waking = states[i].as_ref().is_some_and(|s| s.asleep);
                    if waking && !force.contains(&i) {
                        force.push(i);
                    }
                    let mut args = Vec::with_capacity(row.args.len as usize);
                    let mut pending = false;
                    let mut store_dependent = false;
                    let now = Progress {
                        derives: &derives,
                        derive_changed: &derive_changed,
                        resources: &settled_res,
                        resource_changed: &resource_changed,
                        pending_res: &pending_res,
                        current_res: &current_res,
                    };
                    let kept_args = self
                        .settled
                        .as_ref()
                        .filter(|_| self.member(i).is_none() && want.is_none() && !waking)
                        .filter(|_| self.unchanged(&self.sites.deps().resource_args[i], &now))
                        .map(|s| s.resource_args[i].clone())
                        // A `late` row the last settlement left alone, before
                        // its slots existed, kept no arguments to reuse.
                        .filter(|a| a.len() == row.args.len as usize);
                    let evaluated = kept_args.is_none() && want.is_none();
                    for (k, a) in row.args.iter().filter(|_| evaluated).enumerate() {
                        let code = self.plan.arg(a).expr;
                        let result = {
                            let env = Env {
                                plan: &self.plan,
                                strings: &self.strings,
                                router: self.router.as_deref(),
                                lists: self.links.lists,
                                format: self.links.format,
                                geometry: None,
                                slots: &self.slots,
                                derives: &derives,
                                resources: (&resources).into(),
                                params: self.member_params(i),
                                frames: &[],
                                now_ms: self.now_ms,
                                pending_resources: (&pending_res).into(),
                                current_resources: (&current_res).into(),
                                failed_resources: crate::vm::Column::rows(&self.resources, |row| {
                                    &row.failed_args
                                }),
                                failed_why: crate::vm::Column::rows(&self.resources, |row| {
                                    &row.failed_why
                                }),
                                pending_mutations: &self.pending_mut,
                                failed_mutations: &self.failed_mut,
                                store_dependent_derives: &derive_store_dependent,
                                store_dependent_resources: crate::vm::Column::rows(
                                    &self.resources,
                                    |row| &row.store_reader,
                                ),
                            };
                            vm::eval(self.plan.code(code), &env, &[])
                        };
                        match result {
                            Ok(o) => {
                                store_dependent |= o.store_dependent;
                                args.push(o.value);
                            }
                            Err(Trap::Pending { .. }) => {
                                pending = true;
                                break;
                            }
                            Err(t) => {
                                return Err(RunnerError::from(t).evaluated(|| {
                                    format!(
                                        "resource {:?} argument {}",
                                        self.plan.str(row.name),
                                        k + 1
                                    )
                                }))
                            }
                        }
                    }
                    if pending {
                        all = false;
                        continue;
                    }
                    // @ref LLP 1048.003 D6 — a placeholder row settles first,
                    // so a source that answers later has something to show.
                    if row.placeholder.is_some_and(|p| !settled_res[p.0 as usize]) {
                        all = false;
                        continue;
                    }
                    if let Some(kept) = kept_args {
                        args = kept;
                    }
                    if let Some(want) = want {
                        args = want.args;
                    }
                    resource_args[i] = args.clone();
                    // @ref LLP 1048.000 D6 — give an element that a boot from
                    // a page makes the page's answer at its arguments, and
                    // what it read, to which its arguments' provenance below
                    // adds, as to a declared resource's.
                    if states[i].is_none() {
                        states[i] = self.seed_member(i, &args, &mut force);
                    }
                    // Store provenance follows the values used to form a
                    // resource query, including through derives. Such a
                    // resource is device data just like a direct reader.
                    self.resources[i].store_reader |= store_dependent;
                    let forced = force.contains(&i);
                    let refreshed = ordinary != Some(i) && (forced || refreshing.contains(&i));
                    self.forget_refused(i, &args);
                    // Invalid arguments take the query's refusal path, which fails
                    // reconciliation without undoing the write's end.
                    let valid_args =
                        super::query::check_arguments(self.plan.str(row.name), &args).is_ok();
                    // A stand-in a refused activation failed holds for a kept
                    // seed's identifying arguments, whatever its context.
                    // NaN must keep its validation failure across unrelated commits.
                    let identity = &args[..self.identity_len(i)];
                    let stale = self.resources[i].stale;
                    let failed_for = |f: &Vec<Value>| {
                        crate::compare::unchanged_arguments(f, &args)
                            || (stale && crate::compare::unchanged_arguments(f, identity))
                    };
                    // @ref LLP 1016.000 D10 — an upload is asked once for its
                    // arguments: in flight, ended or failed, nothing asks it
                    // again at them, not a store write it read nor a refresh.
                    let mark = self.upload_at(i, &args).filter(|_| valid_args).cloned();
                    // An upload's failure stands through a refresh.
                    let upload_failed = matches!(mark, Some(super::UploadEnd::Failed(_)))
                        && self.resources[i]
                            .failed_args
                            .as_ref()
                            .is_some_and(failed_for);
                    if forced && !upload_failed
                        || self.resources[i]
                            .failed_args
                            .as_ref()
                            .is_some_and(|f| !failed_for(f))
                    {
                        self.resources[i].failed_args = None;
                    }
                    let failed = self.resources[i]
                        .failed_args
                        .as_ref()
                        .is_some_and(failed_for);
                    // A ticket kept for other arguments (LLP 1054.000.000 D3) takes these, joined.
                    if let Some(super::UploadEnd::Sent(t)) = &mark {
                        self.keep_upload_context(i, *t, &args);
                    }
                    // @ref LLP 1027.005 D3/D4 — only a persisted boot seed, or an entry waiting
                    // for its identity, ignores context, and only for known, equal identifying
                    // arguments (`kept_wait`). A refused commit restores `states` and the row.
                    let kept = self.admit_kept(i, &args, valid_args, ready, &mut states);
                    let (kept_seed, hold, kept_slept) = (kept.kept_seed, kept.hold, kept.slept);
                    if kept.admitted_early {
                        pending_res[i] = false;
                        awaiting[i] = false;
                    }
                    // The value may still answer older arguments while a
                    // request is in flight. Reuse follows the current ask;
                    // the standing value keeps its own provenance.
                    let asked_args = match &effects[i] {
                        RequestEffect::Later { args, .. } | RequestEffect::Wait { args, .. } => {
                            Some(args)
                        }
                        RequestEffect::Answered => None,
                        RequestEffect::None => self
                            .pending
                            .iter()
                            .find(|p| p.target == Target::Resource(i))
                            .map(|p| &p.args),
                    };
                    // A store-reading resource is reusable only at the exact
                    // store revision it observed. `answer` and `parse` both
                    // write through Store, so this is the one dirtying point.
                    // Host facts always come from this candidate, never a baked
                    // or carried delivery answer (LLP 1030 D7).
                    let upload = mark.is_some() || self.uploading(i);
                    let reuse = states[i]
                        .as_ref()
                        .filter(|_| valid_args || failed)
                        .filter(|_| !hold)
                        .filter(|s| {
                            kept_seed
                                || failed
                                || (asked_args.unwrap_or(&s.args) == &args
                                && !exact_plan::runner_owned_source(self.plan.str(row.source))
                                && (upload
                                    || !forced
                                        && (!self.asks_on_store_change(i)
                                            || s.store_revision == self.store.revision()
                                            || self.asks_again_after_reply(i)))
                                // @ref LLP 1054.000.002 D4 — a placeholder stands
                                // in only while its answer is on the way.
                                && (!s.placeholder || pending_res[i] || awaiting[i]))
                        })
                        // A compiled answer a launch holding secrets passes
                        // over (LLP 1027 D4) is never reused, failed or not,
                        // even one that came to read the store at equal
                        // arguments.
                        .filter(|s| {
                            !(s.value.is_compiled() && self.secrets_unseen(i, &row, &resources))
                        })
                        .or_else(|| {
                            states[i]
                                .as_ref()
                                .filter(|_| self.resources[i].landing_read)
                        })
                        .map(|s| s.value.clone());
                    // A child its ask would let go, or arguments refused for
                    // one, keeps what shows, and a refresh is spent (LLP
                    // 1133.007 D13).
                    let reuse = match reuse {
                        Some(v) => Some(v),
                        None => (states[i].as_ref())
                            .filter(|_| valid_args && ready)
                            .map(|state| state.value.clone())
                            .filter(|_| self.keeps_resource(i, &args, forced))
                            .inspect(|_| force.retain(|f| *f != i)),
                    };
                    // A refresh an upload stood through is spent, not carried.
                    if reuse.is_some() && forced && upload {
                        force.retain(|f| *f != i);
                    }
                    let mut value_args = if reuse.is_some() {
                        states[i].as_ref().expect("reused").args.clone()
                    } else {
                        args.clone()
                    };
                    // When the standing answer was asked; a fresh one's is now.
                    let mut origin = states[i].as_ref().map_or(0, |s| s.origin);
                    let mut generation = states[i].as_ref().map_or(0, |s| s.inspection_generation);
                    let mut answered_for = if reuse.is_some() {
                        states[i].as_ref().expect("reused").answered_for.clone()
                    } else {
                        None
                    };
                    // Whether what shows is a stand-in, not an answer (D4).
                    let mut placeholder =
                        reuse.is_some() && states[i].as_ref().is_some_and(|s| s.placeholder);
                    // A reused answer already passed this immutable plan's shape check.
                    let reused = reuse.is_some();
                    let mut checked = false;
                    let compiled = std::mem::replace(&mut adopted[i], false);
                    let value = match reuse {
                        Some(v) => v,
                        None if valid_args
                            && (launch || !ready && self.owned_row(i).is_none())
                            && !(hold && ready && states[i].is_some())
                            && !self.answers_unready(self.plan.str(row.source))
                            && row.initial.len > 0
                            && !self.secrets_unseen(i, &row, &resources)
                            && (!ready
                                || (!forced
                                    && Value::from_bytes(self.plan.bytes(row.initial_args))
                                        .map_err(RunnerError::Plan)?
                                        == Value::list(args.clone())
                                    && (!self.resources[i].store_reader
                                        || self.resources[i].stale))) =>
                        {
                            // Keep deferred placeholders until activation, even
                            // when timers or a deep launch change arguments after
                            // boot (LLP 1038 D5, LLP 1027 D4). The bake's answer
                            // is the first frame, not the answer: data_ready asks
                            // the current arguments once the executor can answer,
                            // as the web asks its module at launch (LLP 1048.003
                            // D6, 2026-10-04; feed F24). An `else` row is the
                            // bake's for every launch and is never asked again
                            // (each was a worker turn, c318ed04), unless forced.
                            if !ready
                                && (forced
                                    || self.resources[i].store_reader
                                    || !self.is_placeholder_row(i))
                            {
                                self.resources[i].stale = true;
                                self.note_deferred(i, &args);
                            }
                            adopted[i] = true;
                            origin = 0;
                            generation = 0;
                            if let Ok(Value::List(baked)) =
                                Value::from_bytes(self.plan.bytes(row.initial_args))
                            {
                                answered_for = (baked[..] != args[..]).then(|| baked.to_vec());
                            }
                            // Shown for the bake's arguments, not these (state
                            // a launch restored changed them), it is a stand-in
                            // like a placeholder: pending until `data_ready`
                            // asks the source (LLP 1048.003 D6, 2026-10-27).
                            awaiting[i] = answered_for.is_some() && self.resources[i].stale;
                            Held::compiled(
                                Value::from_bytes(self.plan.bytes(row.initial))
                                    .map_err(RunnerError::Plan)?,
                                row.initial,
                            )
                        }
                        // @ref LLP 1048.003 D6 — the source can't answer yet
                        // (its module isn't loaded) and nothing is compiled,
                        // or what is was passed over (`secrets_unseen`, LLP
                        // 1027 D4): the placeholder shows, pending;
                        // `data_ready` asks.
                        None if valid_args
                            && !ready
                            && !self.answers_unready(self.plan.str(row.source))
                            && self.placeholder(i, &row, &resources).is_some() =>
                        {
                            self.resources[i].stale = true;
                            self.note_deferred(i, &args);
                            pending_res[i] = true;
                            awaiting[i] = true;
                            placeholder = true;
                            origin = 0;
                            generation = 0;
                            Held::new(self.placeholder(i, &row, &resources).expect("checked"))
                        }
                        None => {
                            awaiting[i] = false;
                            // A resource that consults the store is the device's,
                            // not the build's: bake gives it no compiled value
                            // (LLP 1018 D4).
                            let obs_before = self.store.observations();
                            // Asked again in a later pass: an earlier
                            // `Later` answer was never handed out.
                            if let RequestEffect::Later { requests, .. } =
                                std::mem::replace(&mut effects[i], RequestEffect::None)
                            {
                                for request in &requests {
                                    self.discard_request(request);
                                }
                            }
                            pending_res[i] = self.resources[i].pending;
                            self.store.take_topics();
                            let reconciling = self.reconciling.contains(&i);
                            self.reconciling.retain(|r| *r != i);
                            self.inspect_request(i);
                            // An upload's arguments answer as it ended (D10).
                            let ledger = self.ledger_answer(i, mark.as_ref());
                            self.note_activation_ask(i, &args);
                            let asked = match ledger.unwrap_or_else(|| self.query_caused(i, &args))
                            {
                                Ok(Answer::Now(v)) => {
                                    checked = true;
                                    self.shaped_answer(i, v)
                                }
                                other => other,
                            };
                            self.note_ask(i);
                            let answer = match asked {
                                // A Rust module's seam that could not carry
                                // the call (an answer over its bound, a trap)
                                // fails the resource, as a failed reply does:
                                // the value it had stands and `failed` says
                                // so; so does any refusal of the ask that
                                // reconciles after a write ended, which never
                                // refuses publishing the end. A source's own
                                // refusal otherwise still refuses the commit.
                                // (a turn over its budget is asked again below, not failed)
                                Err(e @ (RunnerError::Data { .. } | RunnerError::Shape { .. }))
                                    if !super::overrun::is_overrun(&e)
                                        && (reconciling
                                            || matches!(
                                                e,
                                                RunnerError::Data {
                                                    error: DataError::Interface(_),
                                                    ..
                                                }
                                            ))
                                        && !exact_plan::runner_owned_source(
                                            self.plan.str(row.source),
                                        )
                                        && states[i].is_some() =>
                                {
                                    let failure = crate::failure::Failure::of(&e);
                                    self.count_failure(i);
                                    self.source_alert(
                                        super::lines::failed_now(
                                            self.plan.str(row.name),
                                            &failure.message,
                                        ),
                                        failure.is_overrun(),
                                    );
                                    self.resources[i].failed_args = Some(args.clone());
                                    self.resources[i].failed_why = Some(failure);
                                    force.retain(|forced| *forced != i);
                                    // Its newest ask is answered, by a failure: no
                                    // answer is on the way (LLP 1054.000.002 D4)
                                    effects[i] = RequestEffect::Answered;
                                    awaiting[i] = false;
                                    pending_res[i] = false;
                                    let state = states[i].clone().expect("checked");
                                    let shown = self.shown(
                                        i,
                                        state.answered_args(),
                                        &state.value,
                                        state.origin,
                                    );
                                    resource_changed[i] = !matches!(
                                        &self.resources[i].value,
                                        Some(old) if Held::same(old, &shown)
                                    );
                                    // The failed ask watched what it read, as an
                                    // answer does, so a change there (a permission
                                    // granted) asks it again; the shown value's
                                    // topics stay with it.
                                    for topic in self.store.take_topics() {
                                        if !self.resources[i].watching.contains(&topic) {
                                            self.resources[i].watching.push(topic);
                                        }
                                    }
                                    // A failed ask that read the store makes a store
                                    // reader too, so a reply's write asks it again
                                    // (LLP 1146 §2.3).
                                    self.note_reads(i, obs_before);
                                    resources[i] = Some(shown);
                                    settled_res[i] = true;
                                    current_res[i] =
                                        self.is_current(i, states[i].as_ref(), &resource_args[i]);
                                    progress = true;
                                    continue;
                                }
                                answer => answer,
                            };
                            force.retain(|forced| *forced != i);
                            self.note_reads(i, obs_before);
                            // What a fresh answer watches replaces what the
                            // last one did; its reply's parse may add more.
                            self.resources[i].watching = self.store.take_topics();
                            match answer {
                                Err(RunnerError::Data {
                                    resource,
                                    error: DataError::DeferredAtBake { message, warning },
                                }) => {
                                    if warning {
                                        let warning = format!(
                                            "warning [deferred-at-bake] resource `{resource}`: {message}; \
                                             keeping its placeholder until launch, where this option is refused"
                                        );
                                        if !self.bake_warnings.contains(&warning) {
                                            self.bake_warnings.push(warning);
                                        }
                                    }
                                    // A bake has no request to dispatch: activation
                                    // asks this source again, including refused options.
                                    let Some(value) = self.placeholder(i, &row, &resources) else {
                                        return Err(self.unanswerable(i));
                                    };
                                    self.resources[i].stale = true;
                                    self.note_deferred(i, &args);
                                    pending_res[i] = true;
                                    awaiting[i] = true;
                                    placeholder = true;
                                    origin = 0;
                                    generation = 0;
                                    Held::new(value)
                                }
                                // @ref LLP 1027.000 D3 — a TypeScript answer's
                                // failure belongs to its resource, not its input.
                                Err(RunnerError::Data {
                                    resource,
                                    error: DataError::Failed(code, why, reason),
                                }) => {
                                    let kept = if let Some(state) = &states[i] {
                                        placeholder = state.placeholder;
                                        value_args = state.args.clone();
                                        answered_for = state.answered_for.clone();
                                        Some(state.value.clone())
                                    } else {
                                        placeholder = true;
                                        self.placeholder(i, &row, &resources).map(Held::new)
                                    };
                                    let Some(kept) = kept else {
                                        return Err(RunnerError::Data {
                                            resource,
                                            error: DataError::Failed(code, why, reason),
                                        });
                                    };
                                    effects[i] = RequestEffect::Answered;
                                    pending_res[i] = false;
                                    self.count_failure(i);
                                    self.alert(super::lines::failed_now(&resource, &why));
                                    self.resources[i].failed_args = Some(args.clone());
                                    self.resources[i].failed_why =
                                        Some(crate::failure::Failure::source(code, why, reason));
                                    kept
                                }
                                // A turn over its budget (`overrun.rs`): the
                                // resource keeps what it shows and is held to be
                                // asked again, an ask in flight; its streak
                                // spent, it fails as any refusal does. The
                                // asking commit stands (LLP 1027.000 D3).
                                Err(e)
                                    if super::overrun::is_overrun(&e)
                                        && !self.streaming(i)
                                        && (states[i].is_some()
                                            || self.placeholder(i, &row, &resources).is_some()) =>
                                {
                                    let why = crate::failure::Failure::of(&e);
                                    let kept = if let Some(state) = &states[i] {
                                        placeholder = state.placeholder;
                                        value_args = state.args.clone();
                                        answered_for = state.answered_for.clone();
                                        state.value.clone()
                                    } else {
                                        placeholder = true;
                                        Held::new(
                                            self.placeholder(i, &row, &resources).expect("checked"),
                                        )
                                    };
                                    let reasks =
                                        self.overrun_reasks(Target::Resource(i), &args, refreshed);
                                    if super::overrun::reask_after(reasks).is_some() {
                                        effects[i] = RequestEffect::Wait {
                                            args: args.clone(),
                                            reasks,
                                            forced: refreshed,
                                            why: why.message,
                                        };
                                        pending_res[i] = true;
                                    } else {
                                        effects[i] = RequestEffect::Answered;
                                        pending_res[i] = false;
                                        self.count_failure(i);
                                        self.source_alert(
                                            super::lines::failed_now(
                                                self.plan.str(row.name),
                                                &why.message,
                                            ),
                                            why.is_overrun(),
                                        );
                                        self.resources[i].failed_args = Some(args.clone());
                                        self.resources[i].failed_why = Some(why);
                                    }
                                    kept
                                }
                                Err(error) => return Err(error),
                                Ok(Answer::Now(v)) => {
                                    generation = self.inspected_request(i);
                                    if pending_res[i] || self.streaming(i) {
                                        // Newer arguments answered now: the older
                                        // request's reply is no longer wanted.
                                        effects[i] = RequestEffect::Answered;
                                        pending_res[i] = false;
                                    }
                                    self.revalidated(i, states[i].as_ref(), &v);
                                    self.resources[i].stale = false;
                                    self.note_answered(i);
                                    self.keep_answer(i, &args, &v);
                                    origin = self.writes.tick();
                                    Held::new(v)
                                }
                                Ok(Answer::Later(request)) => {
                                    let requests = self
                                        .requests_for(Target::Resource(i), request)
                                        .map_err(|error| RunnerError::Data {
                                            resource: self.target_name(Target::Resource(i)),
                                            error,
                                        })?;
                                    // The host will run it. Meanwhile the resource
                                    // keeps the value it had — its last answer, or
                                    // its compiled boot value (LLP 1016 D3).
                                    placeholder = states[i].as_ref().is_some_and(|s| s.placeholder);
                                    if let Some(state) = &states[i] {
                                        value_args = state.args.clone();
                                        answered_for = state.answered_for.clone();
                                    }
                                    let kept =
                                        states[i].as_ref().map(|s| s.value.clone()).or_else(|| {
                                            (row.initial.len > 0
                                                && Value::from_bytes(
                                                    self.plan.bytes(row.initial_args),
                                                )
                                                .ok()
                                                    == Some(Value::list(args.clone())))
                                            .then(|| {
                                                Value::from_bytes(self.plan.bytes(row.initial))
                                                    .ok()
                                                    .map(|v| Held::compiled(v, row.initial))
                                            })
                                            .flatten()
                                        });
                                    // @ref LLP 1048.003 D6 — nothing kept for these
                                    // arguments: the placeholder shows, pending.
                                    let kept = kept.or_else(|| {
                                        placeholder = true;
                                        self.placeholder(i, &row, &resources).map(Held::new)
                                    });
                                    let Some(kept) = kept else {
                                        return Err(self.unanswerable(i));
                                    };
                                    effects[i] = RequestEffect::Later {
                                        args: args.clone(),
                                        requests,
                                        forced: refreshed,
                                    };
                                    pending_res[i] = true;
                                    kept
                                }
                            }
                        }
                    };
                    let value = if reused {
                        adopted[i] = compiled;
                        value
                    } else {
                        if !checked {
                            self.check_shape(i, value.get(&self.plan))?;
                        }
                        // A fresh answer equal to the last keeps its object,
                        // unless that would lose the compiled mark (a refused
                        // kept seed equal to the compiled fallback is still a
                        // fallback to an identity that reads it, kept.rs), or
                        // give a placeholder one (`secrets_unseen`).
                        match &states[i] {
                            Some(s)
                                if Held::equivalent(&s.value, &value)
                                    && (s.value.is_compiled() || !value.is_compiled())
                                    && !(placeholder && s.value.is_compiled()) =>
                            {
                                s.value.clone()
                            }
                            _ => value,
                        }
                    };
                    // What derives and views read: the answer, with the
                    // writes that affect it laid over it.
                    let shown = self.shown(
                        i,
                        answered_for.as_deref().unwrap_or(&value_args),
                        &value,
                        origin,
                    );
                    resource_changed[i] = !matches!(
                        &self.resources[i].value,
                        Some(old) if Held::same(old, &shown)
                    );
                    resources[i] = Some(shown);
                    // A value kept across idleness stays no answer until a
                    // fresh one, asked since, replaces it (LLP 1161.001 D1).
                    let was = states[i]
                        .as_ref()
                        .map_or((kept_slept, 0), |s| (s.slept, s.origin));
                    let slept = was.0 && was.1 == origin && !placeholder;
                    // The page's answer stands while its origin does, as no stand-in
                    let from_page = states[i]
                        .as_ref()
                        .is_some_and(|s| s.from_page && s.origin == origin)
                        && !placeholder
                        && !value.is_compiled();
                    states[i] = Some(ResourceState {
                        inspection_generation: generation,
                        args: value_args,
                        value,
                        store_revision: self.store.revision(),
                        placeholder,
                        kept_seed,
                        from_page,
                        origin,
                        answered_for,
                        asleep: false,
                        slept,
                    });
                    self.inspected_success(i, generation);
                    settled_res[i] = true;
                    current_res[i] = self.is_current(i, states[i].as_ref(), &resource_args[i]);
                    progress = true;
                }
                if all && settled_res.iter().all(|s| *s) {
                    break;
                }
                if !progress {
                    return Err(RunnerError::Cycle);
                }
            }

            let revision = self.store.revision();
            // A resource later in plan order may have written after an
            // earlier reader settled. Repeat against the tentative states;
            // the writer's state already carries the new revision, so it
            // does not refresh itself, and only live readers can ask again
            // (LLP 1161.002 D2).
            let stale_store_reader = states.iter().enumerate().any(|(i, state)| {
                self.asks_on_store_change(i)
                    && !self.settles_to_nothing(i)
                    && !self.asks_again_after_reply(i)
                    && state
                        .as_ref()
                        .is_none_or(|state| !state.asleep && state.store_revision != revision)
            });
            if stale_store_reader {
                continue;
            }

            self.settled = Some(Settled {
                slots: self.slots.clone(),
                now_ms: self.now_ms,
                pending_res,
                current_res: current_res.clone(),
                failed_res: crate::failure::states(
                    crate::vm::Column::rows(&self.resources, |row| &row.failed_args),
                    crate::vm::Column::rows(&self.resources, |row| &row.failed_why),
                ),
                pending_mut: self.pending_mut.clone(),
                failed_mut: self.failed_mut.clone(),
                store_readers,
                resource_args,
            });
            self.derive_store_dependent = derive_store_dependent;
            self.derives = derives;
            for (((row, value), state), awaiting) in self
                .resources
                .iter_mut()
                .zip(resources)
                .zip(states)
                .zip(awaiting)
            {
                row.value = value;
                row.state = state;
                row.awaiting = awaiting;
            }
            self.adopt(&adopted);
            self.let_go_members(&leaving);
            for (i, effect) in effects.iter().enumerate() {
                if matches!(effect, RequestEffect::Answered) {
                    self.forget(Target::Resource(i));
                }
            }
            for (i, effect) in std::mem::take(effects).into_iter().enumerate() {
                let source = self.plan.str(self.resource_row(i).source).to_string();
                match effect {
                    RequestEffect::Later {
                        args,
                        requests,
                        forced,
                    } => self.enqueue_requests(Target::Resource(i), source, args, requests, forced),
                    RequestEffect::Wait {
                        args,
                        reasks,
                        forced,
                        why,
                    } => self.hold_reask(i, source, args, reasks, forced, &why),
                    RequestEffect::None | RequestEffect::Answered => {}
                }
            }
            // The flags follow the tickets and what awaits its source.
            self.sync_pending_flags();
            // A forced resource not asked in this settlement (an argument
            // still pending, a source not ready) is forced at the next one
            // that can ask it (LLP 1054.000.000 D2).
            self.refresh_next = force;
            return Ok(());
        }
    }

    /// Hand each source the compiled value its resource just took, with the
    /// arguments the bake answered it for (LLP 1027 D11): the one decoded
    /// copy, shared.
    fn adopt(&mut self, adopted: &[bool]) {
        for (i, _) in adopted.iter().enumerate().filter(|(_, a)| **a) {
            let row = self.resource_row(i);
            let (Ok(Value::List(args)), Some(state)) = (
                Value::from_bytes(self.plan.bytes(row.initial_args)),
                self.resources[i].state.as_ref(),
            ) else {
                continue;
            };
            self.data.adopt(
                self.plan.str(row.source),
                &args,
                state.value.get(&self.plan),
            );
        }
    }
}

/// `ty`'s zero (LLP 1054.000.002 D1): `0`, `""`, `false`, `()`, `none`, `[]`,
/// and a record's fields' zeros in order — the compiler's
/// `contract_types::placeholder::zero`, over the plan's tables.
pub(crate) fn zero(plan: &exact_plan::Plan, ty: exact_plan::TypesId) -> Option<Value> {
    let row = plan.types.get(ty.0 as usize)?;
    Some(match row.kind {
        TypeKind::Number => Value::Number(0.0),
        TypeKind::String => Value::str(
            row.fields
                .iter()
                .next()
                .map_or("", |f| plan.str(plan.field(f).name)),
        ),
        TypeKind::Bool => Value::Bool(false),
        TypeKind::Unit => Value::Unit,
        TypeKind::Option => Value::NONE,
        TypeKind::List => Value::list(Vec::new()),
        TypeKind::Record => Value::record(
            plan.fields
                .get(row.fields.start as usize..(row.fields.start + row.fields.len) as usize)?
                .iter()
                .map(|f| zero(plan, f.ty))
                .collect::<Option<Vec<_>>>()?,
        ),
    })
}

#[cfg(test)]
#[path = "settlement_tests.rs"]
mod tests;
