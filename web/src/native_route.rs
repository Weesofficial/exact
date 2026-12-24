//! A native document is proved from a cold SSR snapshot and navigate action probe.
use crate::plan::Plan;
use exact_core_engine::DevStyleSnapshot;
use exact_core_eval::{lower as lower_eval, run as eval_run, Scope, Step, Trap};
use exact_kernel_style::PropId;
use exact_plan::{EventKind, Opcode, RenderPolicy, SlotsId, StrId, Value};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Proof {
    Static,
    NotCandidate,
    Refused(Reason),
}

impl Proof {
    pub(crate) fn is_static(&self) -> bool {
        matches!(self, Self::Static)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct NodeLocation {
    pub(crate) node: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) column: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SlotReason {
    Owner,
    Persist,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LinkEffect {
    Request,
    Command,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Reason {
    Resource {
        resource: String,
    },
    Mutation {
        mutation: String,
    },
    Slot {
        slot: String,
        why: SlotReason,
    },
    Timer {
        #[serde(skip_serializing_if = "Option::is_none")]
        task: Option<String>,
    },
    PendingRequest {
        #[serde(skip_serializing_if = "Option::is_none")]
        resource: Option<String>,
    },
    StateBinding {
        #[serde(flatten)]
        location: NodeLocation,
        slot: String,
    },
    UrlInputBinding {
        #[serde(flatten)]
        location: NodeLocation,
        input: &'static str,
    },
    Handler {
        #[serde(flatten)]
        location: NodeLocation,
        action: String,
    },
    LinkEffect {
        target: String,
        effect: LinkEffect,
    },
    LinkSlotWrite {
        target: String,
        slot: String,
    },
    LinkFailed {
        target: String,
    },
    BootFailed,
    UnmappedNode,
    Unproved {
        why: &'static str,
    },
}

/// What region splitting did to each document's script: the query shells it wrote, by the
/// document each came from, and the documents left with none.
#[derive(Default)]
pub(crate) struct SplitOutcome {
    pub shells: Vec<(String, String)>,
    pub stripped: BTreeSet<String>,
    /// The cold documents that carry a region boot, whose policies are read once each is final.
    pub scripted: Vec<String>,
    pub verified_template_modules: bool,
}

pub(crate) struct RouteRecord {
    url: String,
    file: String,
    proof: Option<Proof>,
    skip_why: Option<&'static str>,
    activation_script: bool,
    shape_script: bool,
    fixed_script: bool,
}

impl RouteRecord {
    pub(crate) fn new(
        url: String,
        file: String,
        proof: Option<Proof>,
        route_draws: bool,
        window_mode: bool,
        page: &crate::projection::Page,
        has_viewport_script: bool,
    ) -> Self {
        let skip_why = proof.is_none().then_some(()).and_then(|()| {
            route_draws
                .then_some("route draws")
                .or_else(|| window_mode.then_some("window mode"))
        });
        Self {
            url,
            file,
            proof,
            skip_why,
            activation_script: !page.activation.is_empty(),
            shape_script: !page.shape_data.is_empty(),
            fixed_script: page.has_inline_script
                || !page.request_head.html.is_empty()
                || page.host_head.contains("<script")
                || has_viewport_script,
        }
    }
}

fn candidate_route(plan: &Plan, url: &str) -> Option<usize> {
    plan.router?;
    let selected = plan
        .route_pattern(url)
        .or_else(|| plan.route_index().fallback())?;
    let row = &plan.routes[selected];
    (crate::static_pages::is_static_pages_route(plan, row)
        || row.render == RenderPolicy::Build && !plan.str(row.pattern).contains(':'))
    .then_some(selected)
}

fn is_candidate(plan: &Plan, url: &str) -> bool {
    candidate_route(plan, url).is_some()
}

fn node_location(site: exact_plan::NodesId, map: &contract::SourceMap, app: &Path) -> NodeLocation {
    let span = map.node(site.0 as usize);
    NodeLocation {
        node: site.0,
        file: span
            .as_ref()
            .and_then(|(path, _)| path.strip_prefix(app).ok())
            .map(|p| p.to_string_lossy().into_owned()),
        line: span.as_ref().map(|(_, (first, _))| first.line),
        column: span.map(|(_, (first, _))| first.col),
    }
}

fn authored_name(name: &str) -> String {
    // A leading # belongs to a synthetic slot such as #locale.
    name.split_once('#')
        .filter(|(base, _)| !base.is_empty())
        .map_or(name, |(base, _)| base)
        .into()
}

fn persist_tainted_slots(plan: &Plan) -> BTreeSet<u32> {
    let mut tainted: BTreeSet<u32> = plan
        .slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.persist)
        .map(|(i, _)| i as u32)
        .collect();
    if tainted.is_empty() {
        return tainted;
    }
    loop {
        let before = tainted.len();
        for (i, slot) in plan.slots.iter().enumerate() {
            if !tainted.contains(&(i as u32))
                && crate::active::access(plan, slot.init, Opcode::LoadSlot)
                    .iter()
                    .any(|id| tainted.contains(id))
            {
                tainted.insert(i as u32);
            }
        }
        if tainted.len() == before {
            break;
        }
    }
    tainted
}

fn expr_may_change_post_boot(
    plan: &Plan,
    code: exact_plan::Code,
    persisted: &BTreeSet<u32>,
    written: &BTreeSet<u32>,
) -> bool {
    #[cfg(test)]
    plan.facts
        .publication_work
        .native_route_timer_checks
        .update(|n| n + 1);
    plan.any_instruction(vec![code], |i| {
        let id = i.args[0] as u32;
        if i.op != Opcode::LoadSlot || plan.router == Some(exact_plan::SlotsId(id)) {
            return crate::active::reads_request_state(i.op);
        }
        let slot = &plan.slots[id as usize];
        slot.owner.is_some()
            || slot.persist
            || persisted.contains(&id)
            || written.contains(&id)
            || plan.mutations.iter().any(|m| m.slot.0 == id)
    }) || crate::url_inputs::reads(plan, code, false).is_some()
}

#[derive(Clone, Default)]
struct Written {
    actions: BTreeSet<u32>,
    slots: BTreeSet<u32>,
    mutations: BTreeSet<u32>,
}

/// Route-invariant inputs of `prove`, computed once per plan.
pub(crate) struct Invariants {
    persisted: BTreeSet<u32>,
    boot: Written,
    persist_refusal: Option<Reason>,
}

/// Extend `written` with the actions in `pending`, the mutations they send and
/// the timers that can then fire, until nothing new is reached.
fn extend_written(
    plan: &Plan,
    persisted: &BTreeSet<u32>,
    mut written: Written,
    pending: impl IntoIterator<Item = u32>,
) -> Written {
    let mut pending: Vec<u32> = pending
        .into_iter()
        .filter(|&id| written.actions.insert(id))
        .collect();
    loop {
        while let Some(aid) = pending.pop() {
            #[cfg(test)]
            plan.facts
                .publication_work
                .native_route_actions
                .update(|n| n + 1);
            let action = &plan.actions[aid as usize];
            for w in action.writes.iter() {
                written.slots.insert(plan.write(w).slot.0);
            }
            for ins in crate::active::walk(plan, vec![action.body]) {
                if ins.op != Opcode::Send {
                    continue;
                }
                let mid = ins.args[0] as u32;
                if !written.mutations.insert(mid) {
                    continue;
                }
                let mutation = &plan.mutations[mid as usize];
                written.slots.insert(mutation.slot.0);
                for id in plan.mutation_arms(mid as usize) {
                    if written.actions.insert(id.0) {
                        pending.push(id.0);
                    }
                }
            }
        }
        for t in plan.timers.iter() {
            if !written.actions.contains(&t.action.0)
                && (t.gate.len == 0
                    || expr_may_change_post_boot(plan, t.gate, persisted, &written.slots)
                    || (t.change
                        && expr_may_change_post_boot(plan, t.key, persisted, &written.slots)))
            {
                written.actions.insert(t.action.0);
                pending.push(t.action.0);
            }
        }
        if pending.is_empty() {
            return written;
        }
    }
}

fn invariants<'a>(plan: &'a Plan) -> &'a Invariants {
    plan.facts.view.native_route.get_or_init(|| {
        #[cfg(test)]
        plan.facts
            .publication_work
            .native_route_invariants
            .update(|n| n + 1);
        let persisted = persist_tainted_slots(plan);
        let boot_actions = plan.external_actions().map(|a| a.0);
        let mut written = Written::default();
        if let Some(locale) = plan.locale.filter(|_| crate::texts::enabled(plan)) {
            written.slots.insert(locale.0);
        }
        let boot = extend_written(plan, &persisted, written, boot_actions);
        let resources = plan.all_resource_inputs();
        let timers = plan.timers.indices().flat_map(|i| plan.timer_inputs(i));
        let persist_refusal = (!persisted.is_empty())
            .then(|| {
                resources
                    .chain(timers)
                    .flat_map(|code| crate::active::access(plan, code, Opcode::LoadSlot))
                    .find(|id| persisted.contains(id))
            })
            .flatten()
            .map(|slot| Reason::Slot {
                slot: authored_name(plan.str(plan.slots[slot as usize].name)),
                why: SlotReason::Persist,
            });
        Invariants {
            persisted,
            boot,
            persist_refusal,
        }
    })
}

fn check_expr_reason(
    plan: &Plan,
    code: exact_plan::Code,
    arm: Option<exact_plan::ArmsId>,
    persisted: &BTreeSet<u32>,
    written: &BTreeSet<u32>,
    location: Option<NodeLocation>,
) -> Option<Reason> {
    let mut visiting = BTreeSet::new();
    check_expr_reason_inner(plan, code, arm, persisted, written, location, &mut visiting)
}

fn check_expr_reason_inner(
    plan: &Plan,
    code: exact_plan::Code,
    arm: Option<exact_plan::ArmsId>,
    persisted: &BTreeSet<u32>,
    written: &BTreeSet<u32>,
    location: Option<NodeLocation>,
    visiting: &mut BTreeSet<u32>,
) -> Option<Reason> {
    // A resource refusal takes precedence even if a mutation is read first.
    let reads = crate::active::walk(plan, vec![code]);
    if let Some(i) = reads.iter().find(|i| crate::active::reads_resource(i.op)) {
        return Some(Reason::Resource {
            resource: authored_name(plan.str(plan.resources[i.args[0] as usize].name)),
        });
    }
    if let Some(i) = reads.iter().find(|i| crate::active::reads_mutation(i.op)) {
        return Some(Reason::Mutation {
            mutation: authored_name(plan.str(plan.mutations[i.args[0] as usize].name)),
        });
    }
    for slot in crate::active::access(plan, code, Opcode::LoadSlot)
        .into_iter()
        .filter(|&id| plan.router != Some(exact_plan::SlotsId(id)))
    {
        if let Some(mutation) = plan.mutations.iter().find(|m| m.slot.0 == slot) {
            return Some(Reason::Mutation {
                mutation: authored_name(plan.str(mutation.name)),
            });
        }
        let row = &plan.slots[slot as usize];
        if row.owner.is_some() || row.persist || persisted.contains(&slot) {
            return Some(Reason::Slot {
                slot: authored_name(plan.str(row.name)),
                why: if row.owner.is_some() {
                    SlotReason::Owner
                } else {
                    SlotReason::Persist
                },
            });
        }
        if written.contains(&slot) {
            return Some(match location {
                Some(location) => Reason::StateBinding {
                    location,
                    slot: authored_name(plan.str(row.name)),
                },
                None => Reason::Unproved {
                    why: "dynamic region or guard state",
                },
            });
        }
        if visiting.insert(slot) {
            if let Some(reason) = check_expr_reason_inner(
                plan,
                row.init,
                None,
                persisted,
                written,
                location.clone(),
                visiting,
            ) {
                return Some(reason);
            }
        }
    }
    if let Some(input) = crate::url_inputs::reads_in(plan, code, arm, false) {
        return Some(match location {
            Some(location) => Reason::UrlInputBinding { location, input },
            None => Reason::Unproved {
                why: "dynamic region or guard url input",
            },
        });
    }
    None
}

fn active_timer_task(plan: &Plan, snap: &DevStyleSnapshot) -> Option<Option<String>> {
    let mut best: Option<(f64, String)> = None;
    for timer in plan.timers.iter() {
        if timer.change {
            continue;
        }
        let gate_ok =
            timer.gate.len == 0 || matches!(snap.eval_root(timer.gate), Ok(Value::Bool(true)));
        if !gate_ok {
            continue;
        }
        let due = f64::from(timer.interval_ms);
        let name = authored_name(plan.str(timer.name));
        if best.as_ref().is_none_or(|(b, _)| due < *b) {
            best = Some((due, name));
        }
    }
    best.map(|(_, name)| Some(name))
}

struct NavigateProbe<'a> {
    plan: &'a exact_plan::Plan,
    routes: Option<&'a exact_core_route::Routes>,
    slots: Vec<Value>,
    param: Value,
    sent: bool,
    commanded: bool,
}

impl Scope for NavigateProbe<'_> {
    fn routes(&self) -> Option<&exact_core_route::Routes> {
        self.routes
    }
    fn slot(&mut self, slot: SlotsId, pc: usize) -> Result<Value, Trap> {
        self.slots
            .get(slot.0 as usize)
            .cloned()
            .ok_or(Trap::Malformed { pc })
    }
    fn store(&mut self, slot: SlotsId, value: Value, pc: usize) -> Result<(), Trap> {
        let Some(cell) = self.slots.get_mut(slot.0 as usize) else {
            return Err(Trap::WriteNotDeclared { pc, slot: slot.0 });
        };
        *cell = value;
        Ok(())
    }
    fn derive(&mut self, index: u32, pc: usize) -> Result<Value, Trap> {
        let body = self
            .plan
            .derives
            .get(index as usize)
            .ok_or(Trap::Malformed { pc })?
            .body;
        let steps = lower_eval(self.plan.code(body)).map_err(|_| Trap::Malformed { pc })?;
        eval_run(&steps, self.plan, self)
    }
    fn executable(&self, id: u32) -> Option<std::rc::Rc<[Step]>> {
        let body = self.plan.derives.get(id as usize)?.body;
        lower_eval(self.plan.code(body)).ok().map(std::rc::Rc::from)
    }
    fn cut(&self, _region: Option<u32>) -> Option<u16> {
        Some(0)
    }
    fn param(&self, index: u16, pc: usize) -> Result<Value, Trap> {
        if index == 0 {
            Ok(self.param.clone())
        } else {
            Err(Trap::BadParam { pc, index })
        }
    }
    fn send(
        &mut self,
        _index: usize,
        _source: StrId,
        _args: Vec<Value>,
        _pc: usize,
    ) -> Result<(), Trap> {
        self.sent = true;
        Ok(())
    }
    fn command(&mut self, _name: StrId, _args: Vec<Value>, _pc: usize) -> Result<(), Trap> {
        self.commanded = true;
        Ok(())
    }
}

pub(crate) fn prove(
    plan: &Plan,
    map: &contract::SourceMap,
    app: &Path,
    url: &str,
    booted: Option<&DevStyleSnapshot>,
) -> Proof {
    let Some(selected_route) = candidate_route(plan, url) else {
        return Proof::NotCandidate;
    };
    if plan
        .redirects
        .iter()
        .any(|rd| plan.str(rd.from_pattern) == url)
    {
        return Proof::Refused(Reason::Unproved {
            why: "route redirect",
        });
    }
    let Invariants {
        persisted,
        boot,
        persist_refusal,
    } = invariants(plan);
    for guard in plan
        .route_guards
        .iter()
        .filter(|g| g.route.0 as usize == selected_route)
    {
        if let Some(reason) =
            check_expr_reason(plan, guard.predicate, None, persisted, &boot.slots, None)
        {
            return Proof::Refused(reason);
        }
    }
    if let Some(reason) = persist_refusal {
        return Proof::Refused(reason.clone());
    }
    let owned_runner;
    let runner = match booted {
        Some(existing) => existing,
        None => match plan.boot(url) {
            Ok(r) => {
                owned_runner = r;
                &owned_runner
            }
            Err(_) => return Proof::Refused(Reason::BootFailed),
        },
    };
    if let Some(task) = active_timer_task(plan, &runner) {
        return Proof::Refused(Reason::Timer { task });
    }
    for r in &plan.resources {
        let active = r.gate.is_empty()
            || r.gate
                .iter()
                .all(|id| !matches!(runner.eval_root(plan.arg(id).expr), Ok(Value::Bool(false))));
        if active {
            return Proof::Refused(Reason::PendingRequest {
                resource: Some(authored_name(plan.str(r.name))),
            });
        }
    }
    let (mut owners, mut targets) = (BTreeMap::new(), BTreeSet::new());
    let (mut visible_sites, mut active_arms) = (BTreeSet::new(), BTreeSet::new());
    let list = crate::routes::split::selected(plan)
        .then(|| crate::routes::split::cold_root(plan, runner))
        .flatten();
    let visible_nodes = runner.visible_views(|id, props| {
        list.as_deref().is_some_and(|key| {
            props.str(PropId::NavigationKey) == Some(key)
                && runner.view_site(id).is_some_and(|site| {
                    crate::routes::split::width(plan, site.0 as usize).is_some()
                })
        })
    });
    for &id in &visible_nodes {
        let Some(site) = runner.view_site(id) else {
            return Proof::Refused(Reason::UnmappedNode);
        };
        visible_sites.insert(site);
        if let Some(arm) = plan.node(site).arm {
            active_arms.insert(arm);
        }
    }
    let mut handlers = visible_sites
        .iter()
        .flat_map(|&site| plan.node(site).handlers.iter())
        .map(|id| plan.handler(id))
        .filter(|h| h.event != EventKind::Navigate && !boot.actions.contains(&h.action.0))
        .map(|h| h.action.0)
        .peekable();
    let extended = handlers
        .peek()
        .is_some()
        .then(|| extend_written(plan, persisted, boot.clone(), handlers).slots);
    let written = extended.as_ref().unwrap_or(&boot.slots);
    for id in visible_nodes {
        let site = runner.view_site(id).unwrap();
        let row = plan.node(site);
        let node = runner.view_node(id).unwrap();
        if crate::list_window::pitch(plan, site).is_some_and(|w| !w.complete(runner.collection(id)))
        {
            return Proof::Refused(Reason::Unproved {
                why: "virtualized list",
            });
        }
        let arm = row.arm;
        for binding in crate::plan::bindings(plan, &row) {
            if let Some(reason) = check_expr_reason(
                plan,
                binding.expr,
                arm,
                persisted,
                written,
                Some(node_location(site, map, app)),
            ) {
                return Proof::Refused(reason);
            }
        }
        for handler in row.handlers.iter().map(|h| plan.handler(h)) {
            if handler.event == EventKind::Navigate {
                owners.entry(site.0).or_insert(handler.action);
            } else if !crate::snapshot::navigation(
                plan,
                site,
                node.props.str(PropId::Href).is_some(),
            ) {
                return Proof::Refused(Reason::Handler {
                    location: node_location(site, map, app),
                    action: authored_name(plan.str(plan.action(handler.action).name)),
                });
            }
        }
        if let Some(target) = crate::routes::local_target(plan, node.props.str(PropId::Href)) {
            targets.insert(target.to_string());
        }
    }
    for region in &plan.regions {
        if region
            .parent
            .is_none_or(|parent| visible_sites.contains(&parent))
            && region.arm.is_none_or(|arm| active_arms.contains(&arm))
        {
            let location = region.parent.map(|site| node_location(site, map, app));
            let arm = region.arm;
            for code in [region.subject, region.key] {
                if let Some(reason) =
                    check_expr_reason(plan, code, arm, persisted, written, location.clone())
                {
                    return Proof::Refused(reason);
                }
            }
        }
    }
    let initial_slots: Vec<Value> = plan
        .slots
        .iter()
        .map(|s| {
            runner
                .slot(plan.str(s.name))
                .cloned()
                .unwrap_or(Value::Unit)
        })
        .collect();
    let routes = plan.evaluation_router().ok().flatten();
    for action in owners.into_values() {
        let action = plan.action(action);
        let Ok(steps) = lower_eval(plan.code(action.body)) else {
            return Proof::Refused(Reason::BootFailed);
        };
        for target in &targets {
            let mut probe = NavigateProbe {
                plan,
                routes: routes.as_deref(),
                slots: initial_slots.clone(),
                param: Value::str(target),
                sent: false,
                commanded: false,
            };
            if eval_run(&steps, plan, &mut probe).is_err() {
                return Proof::Refused(Reason::LinkFailed {
                    target: target.clone(),
                });
            }
            if probe.sent || probe.commanded {
                return Proof::Refused(Reason::LinkEffect {
                    target: target.clone(),
                    effect: if probe.sent {
                        LinkEffect::Request
                    } else {
                        LinkEffect::Command
                    },
                });
            }
            if let Some((i, _)) = initial_slots.iter().enumerate().find(|(i, value)| {
                plan.router != Some(SlotsId(*i as u32)) && probe.slots.get(*i) != Some(*value)
            }) {
                return Proof::Refused(Reason::LinkSlotWrite {
                    target: target.clone(),
                    slot: authored_name(plan.str(plan.slots[i].name)),
                });
            }
        }
    }
    Proof::Static
}

pub(crate) fn settle_reasons(
    plan: &Plan,
    map: &contract::SourceMap,
    app: &Path,
    records: Vec<RouteRecord>,
    split: &SplitOutcome,
    tab_scripted: &BTreeSet<String>,
    literal_regions: bool,
) -> BTreeMap<String, Reason> {
    let mut reasons = BTreeMap::new();
    for record in records {
        if !is_candidate(plan, &record.url) {
            continue;
        }
        let stripped = split.stripped.contains(&record.file);
        let file_scripted = record.fixed_script
            || tab_scripted.contains(&record.file)
            || (record.activation_script && !stripped)
            || (record.shape_script && !(literal_regions && stripped));
        let mut targets = Vec::new();
        if file_scripted {
            targets.push(record.file.clone());
        }
        for (source, shell) in &split.shells {
            if *source == record.file {
                targets.push(shell.clone());
            }
        }
        if targets.is_empty() {
            continue;
        }
        let reason = match record.proof {
            Some(Proof::Refused(reason)) => reason,
            Some(Proof::Static) => Reason::Unproved {
                why: if tab_scripted.contains(&record.file) {
                    "tab keys helper script"
                } else {
                    "document helper script"
                },
            },
            Some(Proof::NotCandidate) => continue,
            None => {
                if let Some(why) = record.skip_why {
                    Reason::Unproved { why }
                } else {
                    match prove(plan, map, app, &record.url, None) {
                        Proof::Refused(reason) => reason,
                        Proof::Static => Reason::Unproved {
                            why: "scalar publisher kept script",
                        },
                        Proof::NotCandidate => continue,
                    }
                }
            }
        };
        for target in targets {
            reasons.insert(target, reason.clone());
        }
    }
    reasons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_classifies_static_routes_without_decoding_pages_again() {
        let entry = Path::new("../apps/web-fixture/static-blog/app.contract");
        let (raw, _) = contract::compile_path_mapped(entry).unwrap();
        let plan = Plan::new(&raw);
        plan.route_table();
        // Keep the checked route table but remove the encoded list to catch a second decode.
        let mut booted = raw.clone();
        booted.routes[1].pages_args.len = 0;
        let projected = Plan::for_projection(&plan, &booted);
        assert!(crate::static_pages::has_static_pages(&projected));
        assert!(is_candidate(&projected, "/articles/layout-solvers"));
    }

    #[test]
    fn persisted_slot_and_parameterized_build_route_report_exact_outcomes() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("app.contract");
        std::fs::write(
            &entry,
            "routes nav\n  a \"/\" render=build\n  item \"/items/:id\"\n  notfound render=build\ncomponent Routes\n  state prefs = 0 persist\n  view\n    column\n      if top(nav).name == \"a\"\n        text \"Static\"\n      if top(nav).name == \"item\"\n        text `${prefs}`\n",
        )
        .unwrap();
        let (mut raw, map) = contract::compile_path_mapped(&entry).unwrap();
        // Parameterized route stays non-candidate even if marked RenderPolicy::Build.
        raw.routes[1].render = RenderPolicy::Build;
        let plan = Plan::new(&raw);
        assert_eq!(
            prove(&plan, &map, dir.path(), "/items/1", None),
            Proof::NotCandidate
        );
        assert_eq!(prove(&plan, &map, dir.path(), "/", None), Proof::Static);
        assert!(!is_candidate(&plan, "/items/1"));
        assert!(is_candidate(&plan, "/"));

        // When the static route visibly reads a persisted slot, it refuses with Slot::Persist.
        let reading = dir.path().join("reading.contract");
        std::fs::write(
            &reading,
            "routes nav\n  a \"/\" render=build\n  notfound render=build\ncomponent Routes\n  state prefs = 0 persist\n  view\n    column\n      if top(nav).name == \"a\"\n        if prefs > 0\n          text \"Returning\"\n        text \"Static\"\n",
        )
        .unwrap();
        let (raw_reading, map_reading) = contract::compile_path_mapped(&reading).unwrap();
        let plan_reading = Plan::new(&raw_reading);
        assert_eq!(
            prove(&plan_reading, &map_reading, dir.path(), "/", None),
            Proof::Refused(Reason::Slot {
                slot: "prefs".into(),
                why: SlotReason::Persist,
            })
        );
    }

    #[test]
    fn prove_checks_route_candidacy_and_per_route_resources() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("app.contract");
        std::fs::write(
            &entry,
            "type Item = {\n  title: string,\n}\nsource readItem() -> Item:\n  url \"https://example.test/item\"\nroutes nav:\n  home \"/\"\n  about \"/about\" render=build\ncomponent Routes:\n  resource item = readItem() when top(nav).name == \"home\" as shape Item else empty()\n  view:\n    column:\n      if top(nav).name == \"home\":\n        text item.title\n      if top(nav).name == \"about\":\n        text \"About\"\n",
        )
        .unwrap();
        let (raw, map) = contract::compile_path_mapped(&entry).unwrap();
        let plan = Plan::new(&raw);
        for (url, expected) in [
            ("/", Proof::NotCandidate),
            ("/unmatched", Proof::NotCandidate),
            ("/about", Proof::Static),
        ] {
            assert_eq!(is_candidate(&plan, url), expected == Proof::Static, "{url}");
            assert_eq!(prove(&plan, &map, dir.path(), url, None), expected, "{url}");
        }
    }
}
