//! @ref LLP 1038 D2–D5, D7, D9 — the plan/value boundary of the router.
//!
//! Chunk (c)'s compiler declares these positional records, in this exact order:
//! Router { tab: string, tabs: Tab[], next: number },
//! Tab { name: string, stack: Entry[] },
//! Entry { id: number, name: string, url: string, tab: string, params: Params, fragment: string },
//! Params { one string field per distinct :name, in first-declaration order }.
//! The header slot's type leads to every shape; global type-row order is immaterial.
//! The compiler checks the route table; its types are checked once at boot.
//! No host interprets slots.

use super::{Carried, CommitReceipt, DataSource, Event, Runner, RunnerError};
use exact_kernel::{SortedSet, ViewId};
use exact_plan::{EventKind, Plan, SlotsId, Stdlib, TypeKind, TypesId, Value};
use exact_route::{Destination, Entry, Router, Tab, Table};
use router_context::{element, integer, list, primitive, record, shape};
use std::cell::RefCell;

#[path = "router_change.rs"]
mod change;
pub use change::{InputCommit, RouterChange};

/// Share bindings as `(token, visit_id)`, `(token, uuid)`, and `(uuid, file_tokens)` lists.
pub type ShareIdState = (
    Vec<(String, u64)>,
    Vec<(String, String)>,
    Vec<(String, Vec<String>)>,
);

/// The router seam (LLP 1047 D4): what the runner and its VM ask of a plan's
/// router. [`RouterContext`] is the one implementation, built by
/// [`routing`]; a host that links no router passes none, and a plan that
/// declares routes is refused before it boots (LLP 1047 D6).
pub trait Routing {
    /// The root slot the router value lives in.
    fn slot(&self) -> SlotsId;
    /// A router verb or read the VM calls; `None` on a type mismatch.
    fn call(&self, plan: &Plan, f: Stdlib, args: &[Value]) -> Option<Value>;
    /// Journal a refused intent once per commit.
    fn refuse(&self, intent: &str, message: &str);
    /// The router value a boot starts from: the carried router when the
    /// table still fits it, else a launch at `launch`.
    fn initial(&self, carried: Option<&Router>, launch: &str) -> Result<Value, RunnerError>;
    /// `value` as a router, when it is a valid one.
    fn read(&self, value: &Value) -> Option<Router>;
    /// Return to an earlier visit in the selected stack, only from its current top.
    fn back_to(&self, value: &Value, source: u64, destination: u64) -> Option<Value>;
    /// `location`'s screen as the only visit ([`exact_route::root`]); `None`
    /// when no route matches it.
    fn root(&self, value: &Value, location: &str) -> Option<Value>;
    /// What a launch at `location` makes, its visit ids continuing from
    /// `value`'s; `None` when no route matches it.
    fn relaunch(&self, value: &Value, location: &str) -> Option<Value>;
    /// What changed since the last commit, for the host (LLP 1038 D7).
    fn change(&self, value: &Value) -> Result<Option<RouterChange>, RunnerError>;
    /// Remember `value` as committed, and keep `change` for the host;
    /// `due`: work that fell due made the commit.
    fn commit(&mut self, value: Value, change: Option<RouterChange>, due: bool);
    /// Refusals journaled since the last take.
    fn take_refusals(&self) -> Vec<String>;
    /// The pending change, once.
    fn take_change(&mut self) -> Option<RouterChange>;
    /// The number of committed router assignments that returned a new value, an equal one included: a handler that
    /// leaves the router as it was counts none.
    fn revision(&self) -> u64;
    /// The visit opened as the top, or moved to another location, with that
    /// location, once: the latest commit since the last take that changed the
    /// router decides, read against the router committed before it in every
    /// tab, retained visits included.
    fn take_opened(&mut self) -> Option<(u64, String)>;
    /// The location a native host's Forward goes to, the nearest of the
    /// visits Back left (`history.rs`; LLP 1115.000 D5.5).
    fn ahead(&self) -> Option<&str>;
    /// Mark the current delivery as native Forward, even if its `go` pops visits.
    fn set_forward(&mut self, forward: bool);
    /// Whether `location` names a declared route pattern (LLP 1038 §7).
    fn matches_pattern(&self, location: &str) -> bool;
    /// Resolve an external entry against the route table's `external=` policy
    /// (LLP 1038 D8): `Ok(target)` to open (possibly redirected to a declared
    /// fallback) or `Err(reason)` when refused without a fallback.
    fn resolve_external(&self, location: &str) -> Result<String, String>;
    /// Whether the table declares one location: a single route besides
    /// `notfound`, which is then the root `/` (`Table::check`).
    fn one_location(&self) -> bool;
    /// Set or clear `sharedFiles` for `token` (LLP 1133.024 D3); `Some(prev)` if changed.
    fn share(&self, token: &str, files: Option<Value>) -> Option<Option<Value>>;
    /// Opens admission of one minted `_exact_share` launch token for the single
    /// claim navigation about to run; non-claim navigations always strip it.
    fn begin_share_claim(&self, token: &str);
    /// Closes admission of `token`, binds it to the committed visit carrying it,
    /// and returns whether the committed router retained such a visit.
    fn finish_share_claim(&self, token: &str) -> bool;
    /// Whether the committed router still retains the visit bound to `token`.
    fn has_share_visit(&self, token: &str) -> bool;
    /// Whether `uuid` is still bound to a launch token whose visit exists in the committed router.
    fn has_live_share_uuid(&self, uuid: &str) -> bool;
    /// Removes a staged `_exact_share` launch token and any binding (rollback on failed navigation).
    fn unregister_share_id_token(&self, token: &str);
    /// Binds `token -> uuid` once attachments have landed (`pending == 0`) and records
    /// `file_tokens` belonging to `uuid` so acknowledgement revokes both together.
    fn bind_share_id(&self, token: &str, uuid: &str, file_tokens: &[String]) -> bool;
    /// Rolls back a `bind_share_id` on commit failure.
    fn unbind_share_id(&self, token: &str, uuid: &str);
    /// Revokes the launch token and associated file tokens for `uuid`; returns true if anything changed.
    fn revoke_share_id(&self, uuid: &str) -> bool;
    /// This launch's claims (D3), drawn from `seed` the first time.
    fn claims(&self, seed: f64) -> std::cell::RefMut<'_, crate::share_in::Claims>;
    /// Snapshot share tokens and claim counters across a carried reload.
    fn share_state(&self) -> (Vec<(String, Value)>, Option<crate::share_in::Claims>);
    /// Restore share tokens and claim counters from a carried reload.
    fn restore_share_state(
        &self,
        shared: Vec<(String, Value)>,
        claims: Option<crate::share_in::Claims>,
    );
    /// Snapshot bound `(token, visit_id)`, `(token, uuid)`, and `(uuid, file_tokens)` across a reload.
    fn share_id_state(&self) -> ShareIdState;
    /// Restore bound `(token, visit_id)`, `(token, uuid)`, and `(uuid, file_tokens)` from a reload.
    fn restore_share_id_state(
        &self,
        visits: Vec<(String, u64)>,
        ids: Vec<(String, String)>,
        file_tokens: Vec<(String, Vec<String>)>,
    );
    /// Whether a committed change asked for a scroll to its top's fragment
    /// that no host has been told to make yet (LLP 1153 D5).
    fn fragment_due(&self) -> bool;
    /// That visit's id, fragment and activation, once.
    fn take_fragment(&mut self) -> Option<(u64, String, u64)>;
    /// Whether a verb in the commit being made navigated, by a location
    /// with a fragment, to the visit it left on top.
    fn activated(&self) -> bool;
    /// A refused commit's navigation goes with it.
    fn forget_activation(&self);
}

/// The plan's router, if it declares one (LLP 1038 D2): what a host that
/// links the router passes as `RunnerLinks.router`.
pub fn routing(plan: &Plan) -> Result<Option<Box<dyn Routing>>, RunnerError> {
    Ok(RouterContext::from_plan(plan)?.map(|r| Box::new(r) as Box<dyn Routing>))
}

/// Whether a launch at `location` lands on a route, asked before boot so a
/// command line refuses a location before anything starts (LLP 1101.003
/// D3): a declared pattern matches it, or the table declares `notfound`.
/// A plan with no router has one location, `/`, with any query.
pub fn launch_matches(plan: &Plan, location: &str) -> Result<bool, RunnerError> {
    match RouterContext::from_plan(plan)? {
        Some(router) => {
            Ok(router.matches_pattern(location) || router.table.routes.iter().any(|r| r.notfound))
        }
        None => Ok(exact_route::canonical(location).split(['?', '#']).next() == Some("/")),
    }
}

/// The checked table and shape metadata shared by the runner's VM evaluations.
/// Constructed by boot from the plan; no additional declaration authority.
pub struct RouterContext {
    slot: SlotsId,
    router_ty: TypesId,
    entry_ty: TypesId,
    param_names: Vec<String>,
    table: Table,
    committed: Option<Value>,
    revision: u64,
    pending: Option<RouterChange>,
    /// What [`Routing::take_opened`] gives
    opened: Option<(u64, String)>,
    /// The visit, fragment and activation a host scrolls to once the
    /// content settles.
    fragment: Option<(u64, String, u64)>,
    /// The activations made so far.
    activations: u64,
    /// The locations of the visits Back left, the nearest last: where a
    /// native host's Forward goes (`history.rs`).
    ahead: Vec<String>,
    forward: bool,
    /// What each `open`, `push`, `replace` or `go` to a location with a
    /// fragment returned in the commit being made, with the visit and
    /// fragment it left on top: an explicit navigation, which scrolls even
    /// to a fragment the visit already shows, where a return by `back` or
    /// `select` does not. It counts only when the router is assigned that
    /// very value (`compare::same`), never for a value merely computed
    /// (LLP 1153 D5; LLP 1038's verbs stay pure).
    navigations: RefCell<Vec<(Value, u64, String)>>,
    refusals: RefCell<Vec<String>>,
    /// The last router value a call read, checked and converted once, with
    /// the reads made of it: a binding that calls `stack(nav)` or `top(nav)`
    /// on an unchanged router gets the same object back, not a rebuilt one.
    reads: RefCell<Option<Reads>>,
    /// Each share token set this launch and its `SharedFiles` record.
    shared: RefCell<std::collections::BTreeMap<String, Value>>,
    /// Single `_exact_share` token currently admitted during a cold launch or warm claim dispatch.
    admitting_share_token: RefCell<Option<String>>,
    /// Cold-boot `_exact_share` token waiting for `initial()` to admit and bind to the launch visit.
    launch_share_id_token: RefCell<Option<String>>,
    /// Visit identity bound to each minted `_exact_share` launch token (`token -> entry.id`).
    share_visits: RefCell<std::collections::BTreeMap<String, u64>>,
    /// Bound acknowledged inbox shares: `_exact_share` token -> canonical lowercase UUID.
    share_ids: RefCell<std::collections::BTreeMap<String, String>>,
    /// File member tokens associated with each acknowledged share UUID, for revocation on ack.
    share_file_tokens: RefCell<std::collections::BTreeMap<String, Vec<String>>>,
    /// The counters this launch's shares draw tokens and names from.
    claims: RefCell<Option<crate::share_in::Claims>>,
    /// The launch was rooted (LLP 1030.004 D2): a launch or relaunch opens
    /// the location's screen alone, and only the tabs selected are retained.
    rooted: bool,
}

/// One router value, validated, and what has been read of it.
struct Reads {
    value: Value,
    router: Router,
    stack: Option<Value>,
    top: Option<Value>,
}

/// Each tab's root visit, in tab order (`RouterChange::roots`).
fn roots(r: &Router) -> Vec<u64> {
    r.tabs
        .iter()
        .filter_map(|t| t.stack.first())
        .map(|e| e.id)
        .collect()
}

fn invalid(message: impl Into<String>) -> RunnerError {
    RunnerError::Router(message.into())
}

impl RouterContext {
    /// The top's route pattern (`/post/:id`), its bound parameters in table
    /// order (navigation metrics group by both), and its chain's addresses.
    fn route_facts(&self, top: &Entry) -> (String, Vec<(String, String)>, Vec<Destination>) {
        let pattern = self
            .table
            .routes
            .iter()
            .find(|route| route.name == top.name)
            .map(|route| route.pattern.clone())
            .unwrap_or_default();
        let params = self
            .table
            .param_names()
            .into_iter()
            .filter_map(|n| {
                top.params
                    .get(n)
                    .filter(|v| !v.is_empty())
                    .map(|v| (n.to_string(), v.clone()))
            })
            .collect();
        (pattern, params, self.table.chain(&top.url))
    }

    pub(super) fn from_plan(plan: &Plan) -> Result<Option<Self>, RunnerError> {
        let Some(slot) = plan.router else {
            return Ok(None);
        };
        let table = Self::table_from_plan(plan);
        // The compiler checked this table (`exact_route::Table::check`, in
        // `contract/types`) before it wrote the plan, as it checked the rest.
        let router_ty = plan.slot(slot).ty;
        let fields = shape(plan, router_ty, "Router", &["tab", "tabs", "next"])?;
        primitive(plan, fields[0], TypeKind::String)?;
        primitive(plan, fields[2], TypeKind::Number)?;
        let tab_ty = element(plan, fields[1])?;
        let fields = shape(plan, tab_ty, "Tab", &["name", "stack"])?;
        primitive(plan, fields[0], TypeKind::String)?;
        let entry_ty = element(plan, fields[1])?;
        let fields = shape(
            plan,
            entry_ty,
            "Entry",
            &["id", "name", "url", "tab", "params", "fragment"],
        )?;
        primitive(plan, fields[0], TypeKind::Number)?;
        for field in fields[1..4].iter().chain(&fields[5..]) {
            primitive(plan, *field, TypeKind::String)?;
        }
        let names = table.param_names();
        let params = shape(plan, fields[4], "Params", &names)?;
        for ty in params {
            primitive(plan, ty, TypeKind::String)?;
        }
        let param_names = names.into_iter().map(str::to_owned).collect();
        Ok(Some(Self {
            slot,
            router_ty,
            entry_ty,
            param_names,
            table,
            committed: None,
            revision: 0,
            pending: None,
            opened: None,
            fragment: None,
            activations: 0,
            ahead: Vec::new(),
            forward: false,
            navigations: RefCell::new(Vec::new()),
            refusals: RefCell::new(Vec::new()),
            reads: RefCell::new(None),
            // A cold share's tokens arrive with the boot's other facts.
            shared: RefCell::new(
                crate::time::launch_shared()
                    .into_iter()
                    .map(|(token, files)| (token, files.value()))
                    .collect(),
            ),
            admitting_share_token: RefCell::new(None),
            launch_share_id_token: RefCell::new(
                crate::time::launch_share_id_tokens().into_iter().next(),
            ),
            share_visits: RefCell::new(std::collections::BTreeMap::new()),
            share_ids: RefCell::new(crate::time::launch_share_ids().into_iter().collect()),
            share_file_tokens: RefCell::new(std::collections::BTreeMap::new()),
            claims: RefCell::new(crate::time::launch_claims()),
            rooted: crate::time::launch_rooted(),
        }))
    }

    fn entry(&self, value: &Value) -> Option<Entry> {
        let v = record(value)?;
        if v.len() != 6 {
            return None;
        }
        let params = record(&v[4])?;
        if params.len() != self.param_names.len() {
            return None;
        }
        Some(Entry {
            id: integer(&v[0])?,
            name: v[1].as_str()?.into(),
            url: v[2].as_str()?.into(),
            tab: v[3].as_str()?.into(),
            params: self
                .param_names
                .iter()
                .zip(params)
                .map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
                .collect::<Option<_>>()?,
            fragment: v[5].as_str()?.into(),
        })
    }

    fn router(&self, value: &Value) -> Option<Router> {
        #[cfg(test)]
        tests::DECODES.set(tests::DECODES.get() + 1);
        let v = record(value)?;
        if v.len() != 3 {
            return None;
        }
        let tabs = list(&v[1])?
            .iter()
            .map(|tab| {
                let t = record(tab)?;
                if t.len() != 2 {
                    return None;
                }
                Some(Tab {
                    name: t[0].as_str()?.into(),
                    stack: list(&t[1])?
                        .iter()
                        .map(|entry| self.entry(entry))
                        .collect::<Option<_>>()?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let r = Router {
            tab: v[0].as_str()?.into(),
            tabs,
            next: integer(&v[2])?,
        };
        // A shape-correct forged value must preserve identities, a total top,
        // and the canonical URL/name/params round trip for every retained entry.
        let mut ids = SortedSet::new();
        let mut tabs = SortedSet::new();
        if exact_route::top(&r).is_none()
            || r.tabs.iter().any(|t| {
                !tabs.insert(&t.name)
                    || t.stack.is_empty()
                    || t.stack.iter().any(|e| {
                        e.tab != t.name
                            || e.id >= r.next
                            || !ids.insert(e.id)
                            || exact_route::canonical(&e.url) != e.url
                            || self
                                .table
                                .matches(&e.url)
                                .is_none_or(|m| m.name != e.name || m.params != e.params)
                    })
            })
        {
            return None;
        }
        Some(r)
    }

    fn entry_value(&self, e: &Entry) -> Value {
        Value::record(vec![
            Value::Number(e.id as f64),
            Value::str(&e.name),
            Value::str(&e.url),
            Value::str(&e.tab),
            Value::record(
                self.param_names
                    .iter()
                    .map(|n| Value::str(e.params.get(n).map_or("", String::as_str)))
                    .collect(),
            ),
            Value::str(&e.fragment),
        ])
    }

    fn value(&self, r: &Router) -> Value {
        Value::record(vec![
            Value::str(&r.tab),
            Value::list(
                r.tabs
                    .iter()
                    .map(|t| {
                        Value::record(vec![
                            Value::str(&t.name),
                            Value::list(t.stack.iter().map(|e| self.entry_value(e)).collect()),
                        ])
                    })
                    .collect(),
            ),
            Value::Number(r.next as f64),
        ])
    }
}

impl Routing for RouterContext {
    fn slot(&self) -> SlotsId {
        self.slot
    }

    fn share(&self, token: &str, files: Option<Value>) -> Option<Option<Value>> {
        let mut s = self.shared.borrow_mut();
        if s.get(token) == files.as_ref() {
            return None;
        }
        Some(match files {
            Some(v) => s.insert(token.into(), v),
            None => s.remove(token),
        })
    }

    fn begin_share_claim(&self, token: &str) {
        *self.admitting_share_token.borrow_mut() = Some(token.into());
    }

    fn finish_share_claim(&self, token: &str) -> bool {
        if self.admitting_share_token.borrow().as_deref() == Some(token) {
            *self.admitting_share_token.borrow_mut() = None;
        }
        let visit_id = self
            .committed
            .as_ref()
            .and_then(|v| self.router(v))
            .and_then(|r| Self::find_share_visit(&r, token));
        match visit_id {
            Some(id) => {
                self.share_visits.borrow_mut().insert(token.into(), id);
                true
            }
            None => {
                self.share_visits.borrow_mut().remove(token);
                if let Some(uuid) = self.share_ids.borrow_mut().remove(token) {
                    self.share_file_tokens.borrow_mut().remove(&uuid);
                }
                false
            }
        }
    }

    fn has_share_visit(&self, token: &str) -> bool {
        let Some(bound_id) = self.share_visits.borrow().get(token).copied() else {
            return false;
        };
        let Some(r) = self.committed.as_ref().and_then(|v| self.router(v)) else {
            return false;
        };
        r.tabs.iter().flat_map(|t| &t.stack).any(|e| {
            e.id == bound_id
                && exact_route::search_param(e, crate::share_in::SHARE_ID_PARAM) == token
        })
    }

    fn has_live_share_uuid(&self, uuid: &str) -> bool {
        self.has_live_share_uuid_ctx(uuid)
    }

    fn unregister_share_id_token(&self, token: &str) {
        if self.admitting_share_token.borrow().as_deref() == Some(token) {
            *self.admitting_share_token.borrow_mut() = None;
        }
        self.share_visits.borrow_mut().remove(token);
        if let Some(uuid) = self.share_ids.borrow_mut().remove(token) {
            self.share_file_tokens.borrow_mut().remove(&uuid);
        }
    }

    fn bind_share_id(&self, token: &str, uuid: &str, file_tokens: &[String]) -> bool {
        if !file_tokens.is_empty() {
            let mut map = self.share_file_tokens.borrow_mut();
            let entry = map.entry(uuid.into()).or_default();
            for ft in file_tokens {
                if !entry.contains(ft) {
                    entry.push(ft.clone());
                }
            }
        }
        let mut ids = self.share_ids.borrow_mut();
        if ids.get(token).map(String::as_str) == Some(uuid) {
            return false;
        }
        ids.insert(token.into(), uuid.into());
        true
    }

    fn unbind_share_id(&self, token: &str, uuid: &str) {
        let mut ids = self.share_ids.borrow_mut();
        if ids.get(token).map(String::as_str) == Some(uuid) {
            ids.remove(token);
        }
    }

    fn revoke_share_id(&self, uuid: &str) -> bool {
        let mut changed = false;
        let matching: Vec<String> = self
            .share_ids
            .borrow()
            .iter()
            .filter_map(|(k, v)| (v == uuid).then_some(k.clone()))
            .collect();
        if !matching.is_empty() {
            let mut ids = self.share_ids.borrow_mut();
            let mut visits = self.share_visits.borrow_mut();
            for token in matching {
                ids.remove(&token);
                visits.remove(&token);
                changed = true;
            }
        }
        if let Some(file_tokens) = self.share_file_tokens.borrow_mut().remove(uuid) {
            let mut shared = self.shared.borrow_mut();
            for token in file_tokens {
                if shared.remove(&token).is_some() {
                    changed = true;
                }
            }
        }
        changed
    }

    fn claims(&self, seed: f64) -> std::cell::RefMut<'_, crate::share_in::Claims> {
        std::cell::RefMut::map(self.claims.borrow_mut(), |c| {
            c.get_or_insert_with(|| crate::share_in::Claims::new(seed))
        })
    }

    fn share_state(&self) -> (Vec<(String, Value)>, Option<crate::share_in::Claims>) {
        (
            self.shared
                .borrow()
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            self.claims.borrow().clone(),
        )
    }

    fn restore_share_state(
        &self,
        shared: Vec<(String, Value)>,
        claims: Option<crate::share_in::Claims>,
    ) {
        let mut s = self.shared.borrow_mut();
        for (k, v) in shared {
            s.insert(k, v);
        }
        if let Some(c) = claims {
            *self.claims.borrow_mut() = Some(c);
        }
    }

    fn share_id_state(&self) -> ShareIdState {
        (
            self.share_visits
                .borrow()
                .iter()
                .map(|(k, v)| (k.clone(), *v))
                .collect(),
            self.share_ids
                .borrow()
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            self.share_file_tokens
                .borrow()
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        )
    }

    fn restore_share_id_state(
        &self,
        visits: Vec<(String, u64)>,
        ids: Vec<(String, String)>,
        file_tokens: Vec<(String, Vec<String>)>,
    ) {
        let mut v = self.share_visits.borrow_mut();
        for (token, visit_id) in visits {
            v.insert(token, visit_id);
        }
        let mut m = self.share_ids.borrow_mut();
        for (token, uuid) in ids {
            m.insert(token, uuid);
        }
        let mut f = self.share_file_tokens.borrow_mut();
        for (uuid, list) in file_tokens {
            let entry = f.entry(uuid).or_default();
            for ft in list {
                if !entry.contains(&ft) {
                    entry.push(ft);
                }
            }
        }
    }

    fn call(&self, plan: &Plan, f: Stdlib, args: &[Value]) -> Option<Value> {
        self.call_verb(plan, f, args)
    }

    fn refuse(&self, intent: &str, message: &str) {
        self.refuse_once(intent, message);
    }

    fn initial(&self, carried: Option<&Router>, launch: &str) -> Result<Value, RunnerError> {
        let cold_token = self.launch_share_id_token.borrow_mut().take();
        let launch_with_cold = |loc: &str| -> Result<Router, RunnerError> {
            if let Some(ref token) = cold_token {
                *self.admitting_share_token.borrow_mut() = Some(token.clone());
            }
            let result = self.launch(loc);
            *self.admitting_share_token.borrow_mut() = None;
            if let (Ok(ref r), Some(ref token)) = (&result, &cold_token) {
                if let Some(id) = Self::find_share_visit(r, token) {
                    self.share_visits.borrow_mut().insert(token.clone(), id);
                }
            }
            result
        };
        let (r, was_carried) =
            match carried {
                Some(old)
                    if self.carries_tabs(old)
                        && old.tabs.iter().flat_map(|t| &t.stack).all(|e| {
                            self.table.matches(&e.url).is_some_and(|m| m.name == e.name)
                        }) =>
                {
                    // Params may have been reordered/renamed by a table edit.
                    let mut kept = old.clone();
                    for e in kept.tabs.iter_mut().flat_map(|t| &mut t.stack) {
                        let visits = self.share_visits.borrow();
                        let sanitized = exact_route::canonical(
                            &crate::share_in::sanitize_share_id_param(&e.url, |token| {
                                visits.get(token).copied() == Some(e.id)
                            }),
                        );
                        drop(visits);
                        if sanitized != e.url {
                            e.url = sanitized;
                        }
                        e.params = self.table.matches(&e.url).expect("checked").params;
                    }
                    (kept, true)
                }
                Some(old) => {
                    let top = exact_route::top(old);
                    let carried_tok = top.and_then(|e| {
                        let t = exact_route::search_param(e, crate::share_in::SHARE_ID_PARAM);
                        (!t.is_empty() && self.share_visits.borrow().get(&t).copied() == Some(e.id))
                            .then_some(t)
                    });
                    if let Some(ref t) = carried_tok {
                        *self.admitting_share_token.borrow_mut() = Some(t.clone());
                    }
                    let res = launch_with_cold(top.map_or(launch, |e| &e.url));
                    *self.admitting_share_token.borrow_mut() = None;
                    let r = res?;
                    if let Some(t) = carried_tok {
                        if let Some(id) = Self::find_share_visit(&r, &t) {
                            self.share_visits.borrow_mut().insert(t, id);
                        }
                    }
                    (r, false)
                }
                None => (launch_with_cold(launch)?, false),
            };
        let value = self.value(&r);
        // Launched from the table, it is valid by construction; carried across
        // a reload, it is checked against the table it meets.
        let router = if was_carried {
            self.router(&value)
                .ok_or_else(|| invalid("invalid router value at boot"))?
        } else {
            r
        };
        if carried.is_some() {
            self.prune_unreachable_shares(&router);
        }
        // The view reads it at once, and the first commit publishes it: both
        // are served from what was just built.
        *self.reads.borrow_mut() = Some(Reads {
            value: value.clone(),
            router,
            stack: None,
            top: None,
        });
        Ok(value)
    }

    fn read(&self, value: &Value) -> Option<Router> {
        self.router(value)
    }

    fn back_to(&self, value: &Value, source: u64, destination: u64) -> Option<Value> {
        let mut router = self.router(value)?;
        let tab = router.tabs.iter_mut().find(|tab| tab.name == router.tab)?;
        if tab.stack.last()?.id != source {
            return None;
        }
        let at = tab.stack.iter().position(|entry| entry.id == destination)?;
        if at + 1 == tab.stack.len() {
            return None;
        }
        tab.stack.truncate(at + 1);
        Some(self.value(&router))
    }

    fn root(&self, value: &Value, location: &str) -> Option<Value> {
        let loc = self.sanitize_location(location);
        match exact_route::root(&self.table, self.router(value)?, &loc) {
            (r, None) => Some(self.value(&r)),
            (_, Some(refusal)) => {
                self.refuse_once("root", &refusal.message);
                None
            }
        }
    }

    fn relaunch(&self, value: &Value, location: &str) -> Option<Value> {
        self.relaunch_external(value, location)
    }

    fn resolve_external(&self, location: &str) -> Result<String, String> {
        self.resolve_external_loc("external", location)
    }

    fn change(&self, value: &Value) -> Result<Option<RouterChange>, RunnerError> {
        // A committed value was validated, so it holds no NaN: the same
        // object is an equal one.
        if self
            .committed
            .as_ref()
            .is_some_and(|c| crate::compare::same(c, value) || c == value)
        {
            return Ok(None);
        }
        // A value the reads hold was validated (or built valid) when read.
        let read = self
            .reads
            .borrow()
            .as_ref()
            .filter(|reads| crate::compare::same(&reads.value, value))
            .map(|reads| reads.router.clone());
        let r = match read {
            Some(r) => r,
            None => self
                .router(value)
                .ok_or_else(|| invalid("invalid router value"))?,
        };
        let top = exact_route::top(&r).ok_or_else(|| invalid("router has no top"))?;
        let ids: SortedSet<_> = r.tabs.iter().flat_map(|t| &t.stack).map(|e| e.id).collect();
        let before: Vec<Entry> = self
            .committed
            .as_ref()
            .and_then(|v| self.router(v))
            .into_iter()
            .flat_map(|r| r.tabs)
            .flat_map(|t| t.stack)
            .collect();
        // @ref LLP 1153 D5, D5.1 — a new visit with a fragment, a fragment
        // that changed, a navigation to the top's fragment, or the top at
        // another path (a new page in the same visit) scrolls; a visit
        // returned to, or given only a new query, keeps its place.
        let scroll = self.activates(value, top)
            || match before.iter().find(|e| e.id == top.id) {
                Some(old) => {
                    old.fragment != top.fragment
                        || old.url.split('?').next() != top.url.split('?').next()
                }
                None => !top.fragment.is_empty(),
            };
        let removed = before
            .iter()
            .filter(|e| !ids.contains(&e.id))
            .map(|e| e.id)
            .collect();
        let (pattern, params, chain) = self.route_facts(top);
        Ok(Some(RouterChange {
            top: top.id,
            url: top.url.clone(),
            fragment: top.fragment.clone(),
            scroll,
            activation: 0,
            removed,
            visits: r
                .tabs
                .iter()
                .flat_map(|t| &t.stack)
                .map(|e| (e.id, e.url.clone()))
                .collect(),
            roots: roots(&r),
            tab: r.tab.clone(),
            chain,
            pattern,
            params,
            due: false,
        }))
    }

    fn commit(&mut self, value: Value, change: Option<RouterChange>, due: bool) {
        // A fresh but equal value can still consume Forward or activate a
        // fragment. Only the already committed object needs no work.
        if change.is_none()
            && self.navigations.borrow().is_empty()
            && self
                .committed
                .as_ref()
                .is_some_and(|old| crate::compare::same(old, &value))
        {
            self.forward = false;
            return;
        }
        // A navigation to the fragment the top already shows changes no
        // value, and scrolls again, as a browser's link to it does: it is
        // published as a change of its own, so a host arms it as any other.
        let change = change.or_else(|| {
            let r = self.router(&value)?;
            let top = exact_route::top(&r)?;
            let (pattern, params, chain) = self.route_facts(top);
            self.activates(&value, top).then(|| RouterChange {
                top: top.id,
                url: top.url.clone(),
                fragment: top.fragment.clone(),
                scroll: true,
                activation: 0,
                removed: Vec::new(),
                visits: (r.tabs.iter().flat_map(|t| &t.stack))
                    .map(|e| (e.id, e.url.clone()))
                    .collect(),
                roots: roots(&r),
                tab: r.tab.clone(),
                chain,
                pattern,
                params,
                due: false,
            })
        });
        self.navigations.borrow_mut().clear();
        if let Some(after) = self.router(&value) {
            let before = self.committed.as_ref().and_then(|v| self.router(v));
            // Record the top as opened, or moved, when the router committed
            // before this held no visit of its id at its location in any tab
            if let Some(change) = &change {
                let mut held = before.iter().flat_map(|r| &r.tabs).flat_map(|t| &t.stack);
                let opened = held
                    .find(|e| e.id == change.top)
                    .is_none_or(|old| old.url != change.url);
                self.opened = opened.then(|| (change.top, change.url.clone()));
            }
            // A successful verb returns a fresh value, even `go` to the
            // current location. An ignored handler leaves the same object.
            let forward = std::mem::take(&mut self.forward)
                && self
                    .committed
                    .as_ref()
                    .is_some_and(|old| !crate::compare::same(old, &value));
            super::history::step(before.as_ref(), &after, &mut self.ahead, forward);
        }
        // A successful assignment may keep every visit and location unchanged.
        let old = self.committed.as_ref();
        self.revision += u64::from(old.is_none_or(|old| !crate::compare::same(old, &value)));
        self.committed = Some(value);
        if let Some(mut change) = change {
            change.due = due;
            if let Some(pending) = self.pending.take() {
                // A clock seek may commit more than once before a host drains
                // effects. Keep every removed id and the latest selected top,
                // and its scroll while it shows the same fragment.
                let mut removed = pending.removed;
                for id in change.removed {
                    if !removed.contains(&id) {
                        removed.push(id);
                    }
                }
                change.removed = removed;
                if !change.scroll
                    && pending.scroll
                    && pending.top == change.top
                    && pending.fragment == change.fragment
                {
                    change.scroll = true;
                    change.activation = pending.activation;
                }
            }
            if change.scroll && change.activation == 0 {
                self.activations += 1;
                change.activation = self.activations;
            }
            if change.scroll {
                self.fragment = Some((change.top, change.fragment.clone(), change.activation));
            } else if self
                .fragment
                .as_ref()
                .is_some_and(|(id, ..)| *id != change.top)
            {
                self.fragment = None;
            }
            self.pending = Some(change);
        }
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn fragment_due(&self) -> bool {
        self.fragment.is_some()
    }

    fn take_fragment(&mut self) -> Option<(u64, String, u64)> {
        self.fragment.take()
    }

    fn activated(&self) -> bool {
        !self.navigations.borrow().is_empty()
    }

    fn forget_activation(&self) {
        self.navigations.borrow_mut().clear();
    }

    fn take_refusals(&self) -> Vec<String> {
        std::mem::take(&mut *self.refusals.borrow_mut())
    }

    fn ahead(&self) -> Option<&str> {
        self.ahead.last().map(String::as_str)
    }

    fn set_forward(&mut self, forward: bool) {
        self.forward = forward;
    }

    fn take_change(&mut self) -> Option<RouterChange> {
        self.pending.take()
    }

    fn take_opened(&mut self) -> Option<(u64, String)> {
        self.opened.take()
    }

    fn matches_pattern(&self, location: &str) -> bool {
        self.table.matches_pattern(location).is_some()
    }

    fn one_location(&self) -> bool {
        self.table.routes.iter().filter(|r| !r.notfound).count() == 1
    }
}

impl<D: DataSource> Runner<D> {
    pub(super) fn init_slots(
        &mut self,
        carried: Option<&Carried>,
        launch: &str,
    ) -> Result<(), RunnerError> {
        // A launch fact the kernel keeps for every commit (LLP 1060.000 D3).
        self.kernel
            .set_natural_text(crate::time::launch_natural_text());
        self.slots = vec![Value::Unit; self.plan.slots.len()];
        // The router may be a later slot: fill it before *any* initializer.
        if let Some(context) = &self.router {
            let slot = context.slot();
            let name = self.plan.str(self.plan.slot(slot).name);
            let old = carried
                .and_then(|c| c.router.as_ref())
                .filter(|(n, _)| n == name)
                .map(|(_, old)| old);
            self.slots[slot.0 as usize] = context.initial(old, launch)?;
        }
        // @ref LLP 1060 D4 — the locale slot is the last one lowered, and an
        // initializer may call `t`: it is filled first.
        // The format slot reads it, and is filled next (LLP 1054.000.003 D6).
        let locale = self.plan.locale.map(|s| s.0 as usize);
        let format = self.plan.format.map(|s| s.0 as usize);
        let rest = (0..self.plan.slots.len()).filter(|i| Some(*i) != locale && Some(*i) != format);
        for i in locale.into_iter().chain(format).chain(rest) {
            let row = &self.plan.slots[i];
            if row.owner.is_some() || row.late || self.plan.router == Some(SlotsId(i as u32)) {
                continue;
            }
            self.init_slot(i, carried)?;
            // The language the app chose (`setLocale`), else where the
            // viewer is, known at launch (`launching_with`): the locale
            // `set_place` writes, before any initializer calls `t`.
            if Some(i) == locale {
                let chosen = self.chosen_locale();
                if chosen.is_some() || crate::time::launch_place().is_some() {
                    let requested = chosen.unwrap_or_else(|| self.place.locale.clone());
                    if let Some(resolved) = self.plan.resolve_locale(&requested) {
                        self.slots[i] = Value::str(resolved);
                    }
                }
            }
            if let (Some(i), Some(locale)) = (format.filter(|f| *f == i), locale) {
                self.slots[i] = Value::str(&self.format_locale_of(locale));
            }
        }
        Ok(())
    }

    /// The root slots of children used outside every region, initialized
    /// as the root instance first renders: after boot settlement, so an
    /// initializer may read derives and resources (LLP 1017 P4c). A carried
    /// value still wins, as for any root slot.
    pub(super) fn init_late_slots(&mut self, carried: Option<&Carried>) -> Result<(), RunnerError> {
        for i in 0..self.plan.slots.len() {
            if self.plan.slots[i].late {
                self.init_slot(i, carried)?;
            }
        }
        Ok(())
    }

    fn init_slot(&mut self, i: usize, carried: Option<&Carried>) -> Result<(), RunnerError> {
        let row = &self.plan.slots[i];
        let name = self.plan.str(row.name);
        let kept = carried
            .and_then(|c| c.slots.iter().find(|(n, _)| n == name))
            .map(|(_, v)| v.clone())
            .filter(|v| v.conforms(&self.plan, row.ty));
        let carried = kept.is_some();
        let v = match kept {
            Some(v) => v,
            None => self
                .eval(row.init, &[], &[])
                .map_err(|e| e.evaluated(|| crate::RunnerError::state_initializer(name)))?,
        };
        if !v.conforms(&self.plan, row.ty) {
            return Err(RunnerError::slot_type(&self.plan, &v, row.ty, name));
        }
        // A persisted slot takes the store's value over its initializer's
        // (LLP 1116 D5); a carried value is this session's and wins.
        self.slots[i] = if carried {
            v
        } else {
            self.restore_persisted(i, v)
        };
        Ok(())
    }

    pub(super) fn carry_router(&self) -> Option<(String, Router)> {
        let context = self.router.as_ref()?;
        let slot = context.slot();
        Some((
            self.plan.str(self.plan.slot(slot).name).into(),
            context.read(&self.slots[slot.0 as usize])?,
        ))
    }

    pub(super) fn router_change(&self) -> Result<Option<RouterChange>, RunnerError> {
        let Some(context) = &self.router else {
            return Ok(None);
        };
        context.change(&self.slots[context.slot().0 as usize])
    }

    pub(super) fn commit_router(&mut self, change: Option<RouterChange>) {
        if let Some(context) = &mut self.router {
            let value = self.slots[context.slot().0 as usize].clone();
            context.commit(value, change, self.clock.due);
        }
        self.log_router_refusals();
    }

    /// The host's scroll to the selected visit's fragment, as the command
    /// `scrollToFragment(visit, fragment, activation)`, once the content it
    /// waits for has arrived: the data source is ready and no request is in
    /// flight, a mutation's included and a held one not (`has_pending`; LLP
    /// 1153 D5, LLP 1113). The host finds the element in that visit's route
    /// and holds it in place while pictures load. An author's own
    /// `scrollIntoView` before then wins.
    pub(super) fn fragment_command(&mut self) {
        if !self.router.as_ref().is_some_and(|r| r.fragment_due()) {
            return;
        }
        let authored = self.commands.iter().any(|c| c.name == "scrollIntoView");
        if !authored && (!self.data_source_ready() || self.has_pending()) {
            return;
        }
        let Some((visit, fragment, activation)) =
            self.router.as_mut().and_then(|r| r.take_fragment())
        else {
            return;
        };
        if authored {
            self.log(format!(
                "fragment #{fragment}: the app's own scrollIntoView took its place"
            ));
            return;
        }
        let args = vec![
            Value::Number(visit as f64),
            Value::str(&fragment),
            Value::Number(activation as f64),
        ];
        let lineage = self.issued_with_lineage();
        (self.commands).push(super::Command::own("scrollToFragment", args, lineage));
    }

    /// A refused commit's navigation intent goes with it (LLP 1153 D5).
    pub(super) fn conclude_router(&self, refused: bool) {
        if let Some(router) = self.router.as_deref().filter(|_| refused) {
            router.forget_activation();
        }
    }

    pub(super) fn log_router_refusals(&mut self) {
        let lines = self
            .router
            .as_ref()
            .map(|r| r.take_refusals())
            .unwrap_or_default();
        for line in lines {
            self.log(line);
        }
    }

    /// Take the navigation change published by successful commits, including boot.
    /// @ref LLP 1038 D7 — drained beside commands; kernel receipts stay unchanged.
    /// Multiple commits before a take retain the latest top/url and every removed
    /// id in first-removal order. Unchanged or refused commits leave it alone.
    /// Returns `None` after a take until navigation changes again, or without a router.
    pub fn take_router_change(&mut self) -> Option<RouterChange> {
        self.router.as_mut()?.take_change()
    }

    /// The router's committed revision (`Routing::revision`).
    pub fn router_revision(&self) -> u64 {
        self.router.as_ref().map_or(0, |r| r.revision())
    }

    /// What [`Routing::take_opened`] gives, for an input's own commit (`run_held`)
    pub(super) fn take_router_opened(&mut self) -> Option<(u64, String)> {
        self.router.as_mut()?.take_opened()
    }

    /// Whether `location` names a pattern the plan's route table declares —
    /// never only its notfound fallback (LLP 1038 §7). `false` without a router.
    pub fn route_matches(&self, location: &str) -> bool {
        self.router
            .as_ref()
            .is_some_and(|r| r.matches_pattern(location))
    }

    /// Whether the router takes `location`, including its `notfound` fallback.
    /// `false` without a router.
    pub fn route_accepts(&self, location: &str) -> bool {
        self.router.is_some()
            && (self.route_matches(location) || self.plan.routes.iter().any(|r| r.notfound))
    }

    /// Resolve an external entry (universal link, custom scheme, push tap,
    /// shortcut, or agent URL open) against the route table's `external=`
    /// policy (LLP 1038 D8). Journals any refusal or redirect.
    pub fn resolve_external(&mut self, location: &str) -> Result<String, String> {
        let Some(context) = self.router.as_deref() else {
            return Ok(location.to_owned());
        };
        let result = context.resolve_external(location);
        self.log_router_refusals();
        result
    }

    /// Whether the route table declares one location besides `notfound`
    /// (which the compiler writes for most apps, LLP 1116.009 D2). A push of
    /// the location on top is no new visit (LLP 1038), so only a push of it
    /// with another query, or of a location nothing matches, puts a route
    /// above the root. `false` without a router. The Mac's toolbar shows no
    /// Back for such an app until one does (LLP 1115.000 D5.1).
    pub fn route_one_location(&self) -> bool {
        self.router.as_ref().is_some_and(|r| r.one_location())
    }

    /// The canonical location of a retained visit, or `None` when it is
    /// absent. Without its fragment: a `go` there returns to the visit as it
    /// was, where a fragment would scroll it again (LLP 1153 D5).
    pub fn visit_location(&self, id: u64) -> Option<String> {
        let (_, router) = self.carry_router()?;
        router
            .tabs
            .iter()
            .flat_map(|tab| &tab.stack)
            .find(|entry| entry.id == id)
            .map(|entry| entry.url.clone())
    }

    /// The name of the tab whose stack holds visit `id`, or `None` (no router, or no such visit).
    pub fn visit_tab(&self, id: u64) -> Option<String> {
        let (_, router) = self.carry_router()?;
        let mut tabs = router.tabs.into_iter();
        tabs.find(|tab| tab.stack.iter().any(|e| e.id == id))
            .map(|tab| tab.name)
    }

    /// The selected tab's name, or `None` (no router).
    pub fn selected_tab(&self) -> Option<String> {
        self.carry_router().map(|(_, router)| router.tab)
    }

    /// The location of the visit beneath visit `id` on the stack that holds
    /// it, or `None` (no router, no such visit, or a stack's root). A host's
    /// own Back for a route with no authored Back control delivers it to the
    /// navigation root's `navigate`, as the web's history Back does (LLP
    /// 1115 D5; LLP 1038 D11 as amended 2026-10-03).
    pub fn location_beneath(&self, id: u64) -> Option<String> {
        let (_, router) = self.carry_router()?;
        router.tabs.iter().find_map(|tab| {
            let at = tab.stack.iter().position(|e| e.id == id)?;
            at.checked_sub(1).map(|below| tab.stack[below].url.clone())
        })
    }

    /// Where the platform's own Back goes from the selected visit, or
    /// `None` (no router, or the stack's root): the location of the visit
    /// beneath the selected stack's top, without its fragment, as
    /// [`Runner::location_beneath`] gives it. A host asks it for a
    /// navigation root with no routes that hears `navigate`, whose Back
    /// steps the router's visits as a browser steps session history (LLP
    /// 1115.000 D5.5).
    pub fn location_behind(&self) -> Option<String> {
        let (_, router) = self.carry_router()?;
        let stack = exact_route::stack(&router);
        stack
            .len()
            .checked_sub(2)
            .map(|below| stack[below].url.clone())
    }

    /// The location ahead of the selected top on native hosts (`None` with
    /// nothing ahead): the nearest location Back left on the selected
    /// stack, as a browser's session history keeps it. A native host
    /// delivers it with [`Runner::host_forward`] so the commit retains its
    /// direction even when `go` shortens the stack (LLP 1115.000 D5.5).
    pub fn location_ahead(&self) -> Option<String> {
        self.router.as_deref()?.ahead().map(String::from)
    }

    /// Deliver native Forward to the root's `navigate`, or the runner's
    /// own `go` when it has no handler. The direction belongs to this
    /// delivery alone, including when the handler refuses the commit.
    pub fn host_forward(&mut self, root: ViewId) -> Result<Option<CommitReceipt>, RunnerError> {
        let Some(location) = self.location_ahead() else {
            return Ok(None);
        };
        self.find(root).ok_or(RunnerError::UnknownView(root))?;
        self.router.as_mut().unwrap().set_forward(true);
        let result = if self.handlers_of(root).contains(&EventKind::Navigate) {
            self.dispatch(root, Event::Navigate(location)).map(Some)
        } else {
            self.host_navigate(&location, true)
        };
        self.router.as_mut().unwrap().set_forward(false);
        result
    }

    /// The platform's own Back from the selected visit `id`, for a route
    /// with no authored Back control under a navigation root with no
    /// `navigate` handler (LLP 1115 D5): the router's `back`, written by the
    /// runner as one commit of its own, as the app's `nav = back(nav)`
    /// would be — journaled as `host back`, refused like any commit. `None`
    /// (nothing done) without a router, or when `id` is not the selected
    /// top or is its stack's root: a Back the app already took, or one
    /// with nowhere to go.
    pub fn host_back(&mut self, id: u64) -> Result<Option<CommitReceipt>, RunnerError> {
        let Some(context) = self.router.as_deref() else {
            return Ok(None);
        };
        let slot = context.slot().0 as usize;
        let current = self.slots[slot].clone();
        let Some(router) = context.read(&current) else {
            return Ok(None);
        };
        if exact_route::top(&router).map(|e| e.id) != Some(id) || exact_route::depth(&router) < 2 {
            return Ok(None);
        }
        let Some(next) = context.call(&self.plan, Stdlib::Back, &[current]) else {
            return Ok(None);
        };
        self.host_commit(slot, next, "host back")
    }

    /// Complete a platform Back-history jump in one commit. Both endpoints are
    /// visit identities: repeated URLs must retain the visit UIKit selected.
    /// A stale source or a destination outside the selected stack does nothing.
    pub fn host_back_to(
        &mut self,
        source: u64,
        destination: u64,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let Some(context) = self.router.as_deref() else {
            return Ok(None);
        };
        let slot = context.slot().0 as usize;
        let Some(next) = context.back_to(&self.slots[slot], source, destination) else {
            return Ok(None);
        };
        self.host_commit(slot, next, "host back to")
    }

    /// A link that targets this window from elsewhere at another location
    /// (LLP 1030.004 D2): the location's screen becomes the window's only
    /// visit, as a navigation of the whole document replaces it on the web,
    /// in one commit journaled as `host root`. The host has asked the page's
    /// `beforeunload` first. `None` (nothing done) without a router, or
    /// when no route matches `location`.
    pub fn host_root(&mut self, location: &str) -> Result<Option<CommitReceipt>, RunnerError> {
        let Some(context) = self.router.as_deref() else {
            return Ok(None);
        };
        let slot = context.slot().0 as usize;
        let next = context.root(&self.slots[slot], location);
        self.log_router_refusals();
        match next {
            Some(next) => self.host_commit(slot, next, "host root"),
            None => Ok(None),
        }
    }

    /// The launch location of an app that booted with nothing showing it
    /// (LLP 1133.017 D7: Android's boot for a wake), given by the first
    /// window to show it: the router becomes what a boot at `location`
    /// makes, every tab at its root and the location's chain on its own,
    /// with fresh visits, in one commit journaled as `host launch`. `None`
    /// (nothing done) without a router, or when no route matches `location`.
    pub fn host_launch(&mut self, location: &str) -> Result<Option<CommitReceipt>, RunnerError> {
        let Some(context) = self.router.as_deref() else {
            return Ok(None);
        };
        let slot = context.slot().0 as usize;
        let next = context.relaunch(&self.slots[slot], location);
        self.log_router_refusals();
        match next {
            Some(next) => self.host_commit(slot, next, "host launch"),
            None => Ok(None),
        }
    }

    /// The platform's own navigation to `location` under a navigation root
    /// with no `navigate` handler, such as a same-origin link to a declared
    /// route (LLP 1115.000 D4.3). Native Forward uses [`Runner::host_forward`].
    /// It is the router's `go`, written as one commit, as the app's
    /// `nav = go(nav, location)` would be — journaled as `host go`, refused
    /// like any commit. `None` (nothing done) without a router, or when
    /// `go` leaves the router as it is: no route matches `location`, or it
    /// is already the selected top.
    pub fn host_go(&mut self, location: &str) -> Result<Option<CommitReceipt>, RunnerError> {
        self.host_navigate(location, false)
    }

    fn host_navigate(
        &mut self,
        location: &str,
        forward: bool,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let Some(context) = self.router.as_deref() else {
            return Ok(None);
        };
        let slot = context.slot().0 as usize;
        let current = self.slots[slot].clone();
        let Some(router) = context.read(&current) else {
            return Ok(None);
        };
        let next = context
            .call(
                &self.plan,
                Stdlib::Go,
                &[current.clone(), Value::str(location)],
            )
            .filter(|next| {
                context.read(next).is_some_and(|r| r != router)
                    || context.activated()
                    // Forward must commit even when only its history changes.
                    || (forward && !crate::compare::same(&current, next))
            });
        self.log_router_refusals();
        match next {
            Some(next) => self.host_commit(slot, next, "host go"),
            None => Ok(None),
        }
    }

    /// One commit of the runner's own that writes the router `next`.
    /// The platform's own navigation is the person's act (LLP 1133.023 D7a).
    fn host_commit(
        &mut self,
        slot: usize,
        next: Value,
        what: &str,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        self.as_person(|r| r.host_commit_as(slot, next, what))
    }

    fn host_commit_as(
        &mut self,
        slot: usize,
        next: Value,
        what: &str,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let was_poisoned = self.poisoned;
        let checkpoint = self.checkpoint();
        let result = if self.poisoned {
            Err(RunnerError::Poisoned)
        } else {
            self.slots[slot] = next;
            self.router_change()
                .and_then(|_| self.settle(false))
                .and_then(|_| self.gate_step())
                .and_then(|_| self.update())
        };
        self.conclude(checkpoint, &result, was_poisoned);
        self.arm_then(result.is_ok());
        self.arm_next(result.is_ok());
        self.log_outcome(what, &result, was_poisoned);
        result.map(Some)
    }

    /// The evaluated arguments of a settled resource (the bake's cache key).
    /// @ref LLP 1038 D5 — written beside `resources.initial`.
    pub fn resource_args(&self, name: &str) -> Option<&[Value]> {
        let i = self
            .resource_rows()
            .position(|r| self.plan.str(r.name) == name)?;
        self.resources[i].state.as_ref().map(|r| r.args.as_slice())
    }

    /// Whether resource `name` shows a placeholder, not an answer (LLP
    /// 1054.000.002 D4): the bake compiles no value for it.
    pub fn resource_is_placeholder(&self, name: &str) -> bool {
        self.resource_rows()
            .position(|r| self.plan.str(r.name) == name)
            .and_then(|i| self.resources[i].state.as_ref())
            .is_some_and(|r| r.placeholder)
    }
}

#[path = "router_context.rs"]
mod router_context;

#[cfg(test)]
#[path = "../../tests/it/support/router.rs"]
mod test_fixture;

#[cfg(test)]
#[path = "router_tests.rs"]
mod tests;
