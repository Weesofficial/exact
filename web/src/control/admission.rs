//! Admission to ordered early input: a document whose every control and gesture target is
//! plain (LLP 1172.011.000 §9). The verdict is a function of the authored plan alone.
use crate::control_emission::choose;
use crate::{active, plan::Plan, projection::props};
use exact_core_eval::{lower as lower_eval, run as eval_run, Scope, Step, Trap};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{
    ArmsId, BindingKind, Code, EventKind, HandlersRow, NodesId, NodesRow, Opcode, RegionKind,
    SlotsId, Stdlib, Value,
};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::{rc::Rc, sync::Arc};

#[derive(Deserialize)]
struct Rule<'a> {
    #[serde(borrow)]
    when: Vec<&'a str>,
    class: &'a str,
    #[serde(default)]
    awaited: bool,
    #[serde(borrow, default)]
    clause: Option<&'a str>,
}

#[derive(Clone, Copy, serde::Serialize)]
pub(crate) struct Decision {
    pub class: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awaited: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clause: Option<&'static str>,
}

/// The terminal's lines from a publisher without the admitted writer, one for each class of the
/// documents it reports a decision for. Such a publisher says what it is.
pub(crate) fn notes<'a>(decisions: impl Iterator<Item = (&'a str, &'a Decision)>) -> String {
    let mut rows = BTreeMap::<_, Vec<_>>::new();
    for (file, decision) in decisions {
        if decision.clause == Some(WRITER_ABSENT) {
            rows.entry(decision.class).or_default().push(file);
        }
    }
    let mut text = String::new();
    for (class, files) in rows {
        let files = super::large_presses::listed(files, 3);
        text.push_str(&format!(
            "\nnote: {ROW} in {files} ({class}: {WRITER_ABSENT}): published without ordered early input; {REBUILD}"
        ));
    }
    text
}

#[derive(Clone, Copy)]
enum Source {
    Node(usize),
    Binding(usize, BindingKind, u16),
    Handler(usize, EventKind),
    Region(usize),
    Slot(u32),
    Action(u32),
}

impl Source {
    fn binding(site: usize, binding: &exact_plan::BindingsRow) -> Self {
        Self::Binding(site, binding.kind, binding.id)
    }

    fn range(
        self,
        plan: &Plan,
        map: &contract::SourceMap,
        app: &std::path::Path,
    ) -> Option<exact_diag::Range> {
        let node = |site| map.node(site).map(|(path, (span, _))| (path, span));
        let at = match self {
            Self::Node(site) => node(site),
            Self::Binding(site, kind, id) => {
                map.binding_source(site, kind, id).or_else(|| node(site))
            }
            Self::Handler(site, event) => map.handler_source(site, event).or_else(|| node(site)),
            Self::Region(region) => map.region(region).map(|(path, (span, _))| (path, span)),
            Self::Slot(slot) => map.declared(plan.str(plan.slots[slot as usize].name)),
            Self::Action(action) => map.declared(plan.str(plan.actions[action as usize].name)),
        }?;
        crate::provenance::span(map, at, app).ok()
    }
}

pub(crate) struct Admission {
    source: Option<Source>,
    pub decision: Decision,
    /// Whether the document has a control with state or a reader, or a gesture target.
    pub interactive: bool,
    pub fields: BTreeMap<usize, u32>,
    pub frozen: BTreeMap<usize, u32>,
}

impl Admission {
    pub(super) fn location(
        &self,
        plan: &Plan,
        map: &contract::SourceMap,
        app: &std::path::Path,
    ) -> Option<exact_diag::Range> {
        self.source?.range(plan, map, app)
    }
}

/// Where the document's source gives a node its press.
pub(super) fn press_range(
    plan: &Plan,
    site: usize,
    map: &contract::SourceMap,
    app: &std::path::Path,
) -> Option<exact_diag::Range> {
    Source::Handler(site, EventKind::Press).range(plan, map, app)
}

/// The document's one verdict. Every wrapper over the authored plan computes the same
/// verdict, because `classify` reads only the plan; a wrapper over an altered copy of the
/// plan is handed the document's verdict by `hand` before anything reads it.
pub(crate) fn for_plan<'a>(plan: &'a Plan) -> &'a Admission {
    verdict(plan)
}

fn verdict<'a>(plan: &'a Plan) -> &'a Arc<Admission> {
    plan.facts.early_input.get_or_init(|| {
        #[cfg(test)]
        crate::census::record_visit(&plan.facts.publication_work.input_verdicts);
        Arc::new(classify(plan))
    })
}

/// Gives a wrapper that publishes part of `document` from an altered plan the document's
/// verdict: a split cold region, the route-lowered wrapper, each route's projection and the
/// workers that emit parts of its view.
pub(crate) fn hand(document: &Plan, wrapper: &Plan) {
    let handed = wrapper.facts.early_input.set(Arc::clone(verdict(document)));
    debug_assert!(handed.is_ok(), "a wrapper classified its own part");
}

/// Whether the publisher gives this document the reference publisher's control bodies and
/// no recorder.
pub(crate) fn outside(plan: &Plan) -> bool {
    for_plan(plan).decision.awaited.is_some()
}

/// A publisher built with `EXACT_CONTROL_WRITER_ABSENT` set is this publisher without the
/// admitted writer: it admits no document, so every page takes the path of a page outside
/// admission, and each entry of the admitted writer refuses to run. A page outside
/// admission pays nothing for the admitted writer exactly when both publishers give it the
/// same bytes; the control sequences hold every such page to that.
const ABSENT: bool = option_env!("EXACT_CONTROL_WRITER_ABSENT").is_some();

/// What such a publisher says of itself: on the first line of its result, as the clause of
/// every document's decision, and where an entry of the admitted writer refuses to run.
const WRITER_ABSENT: &str = "this publisher was built without the admitted control writer";
const REBUILD: &str = "publish with a publisher built without EXACT_CONTROL_WRITER_ABSENT.";

/// The first statement of each entry of the admitted writer: its recorder, its drain and
/// its bodies. No page outside admission reaches one.
pub(crate) fn writer() {
    assert!(!ABSENT, "{WRITER_ABSENT}");
}

/// Whether this publisher was built without the admitted writer, as what it says of itself.
pub(crate) fn absent() -> Option<&'static str> {
    ABSENT.then_some(WRITER_ABSENT)
}

/// Heads a result with what a publisher without the admitted writer says of itself, so no
/// publication from such a build passes for the ordinary publisher's: the first line of the
/// plain output and the result's first key. A refused operation's result stays null.
pub(crate) fn mark(text: &mut String, result: &mut serde_json::Value, absent: Option<&str>) {
    if let Some(absent) = absent {
        text.insert_str(0, &format!("{absent}\n"));
        if !result.is_null() {
            result["admitted_control_writer"] = format!("absent: {absent}").into();
        }
    }
}

/// A rule's decision. A publisher without the admitted writer admits no document and gives
/// every decision that one clause, so every document's note names the build.
fn decide(rule: &Rule<'static>, absent: Option<&'static str>) -> Decision {
    Decision {
        class: rule.class,
        awaited: (rule.awaited || absent.is_some()).then_some(AWAITED),
        clause: absent.or(rule.clause),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Text,
    Choice,
}

/// A text field, one of the four discrete controls, or a control of a kind not recognised.
/// A native button is a gesture target, not a control.
fn control(plan: &Plan, site: usize, node: &NodesRow) -> Option<Option<Kind>> {
    if node.node_type == NodeType::TextInput as u8 {
        return Some(Some(Kind::Text));
    }
    (node.node_type == NodeType::Control as u8).then_some(())?;
    match props::direct(plan, site, PropId::Type) {
        Some("button") => None,
        Some("checkbox" | "switch" | "range" | "select" | "date" | "time") => {
            Some(Some(Kind::Choice))
        }
        _ => Some(None),
    }
}

fn model(plan: &Plan, site: usize) -> Vec<exact_plan::BindingsRow> {
    [PropId::Checked, PropId::Value]
        .into_iter()
        .filter_map(|prop| props::binding(plan, site, prop))
        .filter(|b| !exact_plan::bytecode::is_literal(plan, plan.code(b.expr)))
        .collect()
}

fn bound_slot(plan: &Plan, site: usize, binding: &exact_plan::BindingsRow) -> Option<u32> {
    // Only a numeric range binds its HTML value through the scalar string conversion.
    let (slot, converted) = crate::bindings::stops::slot_text(plan, binding.expr)?;
    (!converted || props::direct(plan, site, PropId::Type) == Some("range")).then_some(slot)
}

/// The reader is exactly "store the argument in this slot": one parameter, no authored
/// argument, one write, and a body of the load, the store and the return.
fn stores_argument(plan: &Plan, handler: &HandlersRow, slot: u32) -> bool {
    let action = plan.action(handler.action);
    handler.args.len == 0
        && action.params.len == 1
        && action
            .writes
            .iter()
            .map(|w| plan.write(w).slot.0)
            .eq([slot])
        && crate::plan::pair(plan, action.body).is_some_and(|[load, store]| {
            load.op == Opcode::LoadParam
                && load.args[0] == 0
                && store.op == Opcode::StoreSlot
                && store.args[0] == u64::from(slot)
        })
}

/// Every expression the web reads for a node: its attributes, its styles and its drawing arguments.
fn codes(plan: &Plan, node: &NodesRow) -> Vec<(exact_plan::BindingsRow, Code)> {
    let mut bindings = crate::plan::bindings(plan, node).peekable();
    let first = bindings.peek().copied();
    let mut codes: Vec<_> = bindings
        .filter(|b| !props::inert_binding(b))
        .map(|b| (b, b.expr))
        .collect();
    if let (Some(surface), Some(first)) = (node.surface, first) {
        for arg in plan.surfaces[surface.0 as usize].args.iter() {
            codes.push((first, plan.surface_args[arg.0 as usize].expr));
        }
    }
    codes
}

/// Evaluates pure `When`/`Match` guard expressions at initial root state `S_0` for routed
/// cold documents so controls and gesture targets inside provably unmounted cold-absent
/// branches (e.g. a closed modal) are excluded from `owners` and `judged`.
struct ColdS0<'a> {
    plan: &'a Plan<'a>,
    slots: Vec<Option<Value>>,
    derives: RefCell<Vec<Option<Value>>>,
}

struct S0Scope<'a>(&'a ColdS0<'a>);

impl Scope for S0Scope<'_> {
    fn slot(&mut self, slot: SlotsId, pc: usize) -> Result<Value, Trap> {
        self.0
            .slots
            .get(slot.0 as usize)
            .and_then(Clone::clone)
            .ok_or(Trap::Malformed { pc })
    }
    fn derive(&mut self, index: u32, pc: usize) -> Result<Value, Trap> {
        if let Some(val) = self.0.derives.borrow()[index as usize].clone() {
            return Ok(val);
        }
        let d = &self.0.plan.derives[index as usize];
        if d.owner.is_some() || d.unsettled {
            return Err(Trap::Malformed { pc });
        }
        let val = self.0.eval(d.body).ok_or(Trap::Malformed { pc })?;
        self.0.derives.borrow_mut()[index as usize] = Some(val.clone());
        Ok(val)
    }
    fn executable(&self, id: u32) -> Option<Rc<[Step]>> {
        let body = self.0.plan.derives.get(id as usize)?.body;
        lower_eval(self.0.plan.code(body)).ok().map(Rc::from)
    }
    fn cut(&self, _region: Option<u32>) -> Option<u16> {
        Some(0)
    }
}

impl<'a> ColdS0<'a> {
    fn new(plan: &'a Plan<'a>) -> Option<Self> {
        (plan.facts.route_arms.is_some() && plan.resources.is_empty()).then_some(())?;
        let mut s0 = Self {
            plan,
            slots: vec![None; plan.slots.len()],
            derives: RefCell::new(vec![None; plan.derives.len()]),
        };
        for (i, s) in plan.slots.iter().enumerate() {
            if plan.router == Some(SlotsId(i as u32)) || s.owner.is_some() || s.persist {
                continue;
            }
            if plan.any_instruction(vec![s.init], |ins| {
                matches!(ins.op, Opcode::LoadSlot | Opcode::LoadDerive)
                    || active::reads_request_state(ins.op)
            }) {
                continue;
            }
            if let Ok(steps) = lower_eval(plan.code(s.init)) {
                s0.slots[i] = eval_run(&steps, plan, &mut S0Scope(&s0)).ok();
            }
        }
        Some(s0)
    }

    fn pure_s0(&self, code: Code) -> bool {
        active::walk(self.plan, vec![code])
            .iter()
            .all(|ins| match ins.op {
                Opcode::LoadSlot => self
                    .slots
                    .get(ins.args[0] as usize)
                    .is_some_and(Option::is_some),
                Opcode::LoadParam | Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound => {
                    false
                }
                Opcode::LoadDerive => self
                    .plan
                    .derives
                    .get(ins.args[0] as usize)
                    .is_some_and(|d| d.owner.is_none() && !d.unsettled),
                Opcode::Call => !Stdlib::from_wire(ins.args[0] as u8).is_some_and(|f| {
                    active::reads_host_or_url(f)
                        || matches!(f, Stdlib::Top | Stdlib::Stack | Stdlib::Depth)
                }),
                op => !active::reads_request_state(op),
            })
    }

    fn eval(&self, code: Code) -> Option<Value> {
        self.pure_s0(code).then_some(())?;
        let steps = lower_eval(self.plan.code(code)).ok()?;
        eval_run(&steps, self.plan, &mut S0Scope(self)).ok()
    }

    fn absent(&self, arm: Option<ArmsId>) -> bool {
        self.plan.arm_path(arm).any(|(arm, id)| {
            let region = self.plan.region(id);
            if self.plan.route_arm(id.0).is_some()
                || !matches!(region.kind, RegionKind::When | RegionKind::Match)
            {
                return false;
            }
            let Some(index) = region.arms.iter().position(|a| a == arm) else {
                return false;
            };
            // Arm zero is the true or some branch. Test the opposite arm.
            match (region.kind, self.eval(region.subject)) {
                (RegionKind::When, Some(Value::Bool(cond))) => index == usize::from(cond),
                (RegionKind::Match, Some(Value::Option(value))) => {
                    index == usize::from(value.is_some())
                }
                _ => false,
            }
        })
    }
}

fn classify(plan: &Plan) -> Admission {
    let mut facts = BTreeMap::new();
    let routed = plan.router.is_some();
    let reads = |code: Code| active::access(plan, code, Opcode::LoadSlot);
    let cold_s0 = ColdS0::new(plan);
    let in_doc = |parent: Option<NodesId>, arm: Option<ArmsId>| {
        (plan.facts.route_arms.is_none() || crate::regions::included(plan, parent, arm))
            && !cold_s0.as_ref().is_some_and(|s0| s0.absent(arm))
    };
    // Each control: its one binding to state is its value or checked, loading directly a
    // root slot that no other control binds.
    let mut owners = BTreeMap::new();
    let mut judged = BTreeMap::new();
    let mut sites = Vec::new();
    let mut live = BTreeSet::new();
    // An action triggered only on another route or by a mutation reply
    // cannot run during cold adoption and drain.
    let mut deferred: BTreeSet<_> = plan.eventless_actions().map(|a| a.0).collect();
    for (site, node) in plan.nodes.iter().enumerate() {
        let actions = node.handlers.iter().map(|id| plan.handler(id).action.0);
        if !in_doc(node.parent, node.arm) {
            deferred.extend(actions);
            continue;
        }
        live.extend(actions);
        sites.push(site);
        let Some(kind) = control(plan, site, &node) else {
            continue;
        };
        let bound = model(plan, site);
        let event = [EventKind::Input, EventKind::Change]
            .into_iter()
            .find(|&event| plan.events(&node).any(|e| e == event));
        let reader = event.is_some();
        let reader_at = event.map_or(Source::Node(site), |event| Source::Handler(site, event));
        let bound_at = bound
            .first()
            .map_or(reader_at, |binding| Source::binding(site, binding));
        // An open change offer is retired at a persisted pagehide without delivery, so a
        // text field read only by `change` can lose a draft across a kept history entry.
        if kind == Some(Kind::Text) && event == Some(EventKind::Change) {
            facts.entry("change-only").or_insert(reader_at);
        }
        if bound.is_empty() && !reader {
            // A literal or unbound control nobody reads holds no state of the app.
            if kind.is_none() && !node.handlers.is_empty() {
                facts.entry("indirect").or_insert(Source::Node(site));
            }
            judged.insert(site, None);
            continue;
        }
        if reader {
            facts
                .entry(choose(kind == Some(Kind::Text), "text", "choice"))
                .or_insert(reader_at);
        }
        let slot = match (kind, bound.as_slice()) {
            (Some(_), [binding]) => bound_slot(plan, site, binding).filter(|slot| {
                let slot = &plan.slots[*slot as usize];
                slot.owner.is_none() && !slot.persist
            }),
            _ => None,
        };
        let Some(slot) = slot else {
            facts.entry("indirect").or_insert(bound_at);
            judged.insert(site, None);
            continue;
        };
        if plan.repeated(node.arm) {
            facts.entry("repeated").or_insert(bound_at);
        }
        if owners.insert(slot, site).is_some() {
            facts.entry("shared").or_insert(bound_at);
        }
        if !reader {
            // A bound control nobody reads has no reader that stores its argument.
            facts.entry("reader").or_insert(bound_at);
        }
        judged.insert(site, Some(slot));
    }
    // Each control's reader stores its argument in the control's slot and does nothing
    // else, and nothing but that reader, on that control, assigns the slot.
    let mut own = BTreeMap::new();
    for (&slot, &site) in &owners {
        for id in plan.node(NodesId(site as u32)).handlers.iter() {
            let handler = plan.handler(id);
            if !matches!(handler.event, EventKind::Input | EventKind::Change) {
                continue;
            }
            if !stores_argument(plan, &handler, slot) {
                facts
                    .entry("reader")
                    .or_insert(Source::Action(handler.action.0));
            }
            if own
                .insert(handler.action.0, (slot, site))
                .is_some_and(|other| other != (slot, site))
            {
                facts
                    .entry("foreign")
                    .or_insert(Source::Handler(site, handler.event));
            }
        }
    }
    let async_elsewhere: Vec<_> = plan
        .timers
        .iter()
        .map(|t| t.action)
        .chain(plan.external_actions())
        .map(|a| a.0)
        .collect();
    live.extend(async_elsewhere.iter().copied());
    for (action, row) in plan.actions.iter().enumerate() {
        let aid = action as u32;
        if deferred.contains(&aid) && !live.contains(&aid) {
            continue;
        }
        let assigned = row.writes.iter().map(|w| plan.write(w).slot.0);
        let reader = own.get(&aid);
        if assigned
            .filter(|slot| owners.contains_key(slot))
            .any(|slot| reader.is_none_or(|(own, _)| *own != slot))
        {
            facts.entry("foreign").or_insert(Source::Action(aid));
        }
    }
    if let Some(action) = async_elsewhere
        .iter()
        .find(|action| own.contains_key(action))
    {
        facts.entry("foreign").or_insert(Source::Action(*action));
    }
    if let Some(m) = plan
        .mutations
        .iter()
        .find(|m| owners.contains_key(&m.slot.0))
    {
        facts.entry("foreign").or_insert(Source::Slot(m.slot.0));
    }
    // Each gesture: a press is on a button or, on a routed page, a discrete control; its
    // action reads controls' slots directly; the slots it assigns change during a replay.
    let mut read = BTreeSet::new();
    let mut replayed: BTreeSet<u32> = owners.keys().copied().collect();
    let mut recorded = false;
    for &site in &sites {
        let node = plan.node(NodesId(site as u32));
        for id in node.handlers.iter() {
            let handler = plan.handler(id);
            if own.get(&handler.action.0).is_some_and(|(_, owner)| {
                *owner != site || !matches!(handler.event, EventKind::Input | EventKind::Change)
            }) {
                facts
                    .entry("foreign")
                    .or_insert(Source::Handler(site, handler.event));
            }
            if !matches!(
                handler.event,
                EventKind::Press
                    | EventKind::Submit
                    | EventKind::Key
                    | EventKind::Keycapture
                    | EventKind::Keyup
            ) {
                continue;
            }
            judged.entry(site).or_default();
            if handler.event == EventKind::Press {
                let button = crate::projection::nodes::plan_element(plan, &node)
                    .is_ok_and(|(tag, _)| tag == "button");
                let discrete = routed && control(plan, site, &node) == Some(Some(Kind::Choice));
                if !button && !discrete {
                    facts
                        .entry("other-target")
                        .or_insert(Source::Handler(site, handler.event));
                }
            }
            if matches!(handler.event, EventKind::Press | EventKind::Submit) {
                recorded = true;
                let action = plan.action(handler.action);
                replayed.extend(action.writes.iter().map(|w| plan.write(w).slot.0));
            }
            for code in active::handler_codes(plan, &handler) {
                if !owners.is_empty()
                    && !facts.contains_key("derived")
                    && active::access(plan, code, Opcode::LoadDerive)
                        .iter()
                        .any(|&id| {
                            reads(plan.derives[id as usize].body)
                                .iter()
                                .any(|s| owners.contains_key(s))
                        })
                {
                    facts.insert("derived", Source::Handler(site, handler.event));
                }
                read.extend(reads(code));
            }
        }
    }
    if let Some(&source) = facts.get("choice").filter(|_| !recorded) {
        facts.insert("unrecorded", source);
    }
    // Nothing else about a control or a gesture target reads state a replay changes: a
    // slot a control binds, or one a recorded press or submit assigns.
    let changes = |code: Code| reads(code).iter().any(|slot| replayed.contains(slot));
    if let Some(slot) = plan.router.filter(|slot| replayed.contains(&slot.0)) {
        // The route decides which panes are present and can act.
        facts
            .entry("dependent-presence")
            .or_insert(Source::Slot(slot.0));
    }
    let changed_binding = |site| {
        codes(plan, &plan.node(NodesId(site as u32)))
            .into_iter()
            .find(|(_, code)| changes(*code))
            .map(|(binding, _)| Source::binding(site, &binding))
    };
    let ancestors = |parent, arm| {
        let start = crate::mode::dom_parent(plan, parent, arm);
        crate::mode::ancestry(plan, start).map(|id| id.0 as usize)
    };
    let inside_control = |parent, arm| ancestors(parent, arm).any(|id| judged.contains_key(&id));
    for site in sites {
        let node = plan.node(NodesId(site as u32));
        let Some(&slot) = judged.get(&site) else {
            // An option or other child of a control or gesture target.
            if inside_control(node.parent, node.arm) {
                if let Some(source) = changed_binding(site) {
                    facts.entry("dependent-children").or_insert(source);
                }
            }
            continue;
        };
        for (binding, code) in codes(plan, &node) {
            // The model binding, and a row the compiler implies from it, load the control's
            // own slot.
            let own = slot.is_some()
                && code == binding.expr
                && binding.kind == BindingKind::Prop
                && bound_slot(plan, site, &binding) == slot
                && (!binding.written
                    || [PropId::Checked as u16, PropId::Value as u16].contains(&binding.id));
            if !own && changes(code) {
                facts
                    .entry("dependent-attribute")
                    .or_insert(Source::binding(site, &binding));
            }
        }
        // Report the first affected ancestor in plan order.
        let regions = plan.arm_path(node.arm).map(|(_, region)| region.0 as usize);
        if let Some(region) = regions
            .filter(|&id| {
                let region = &plan.regions[id];
                changes(region.subject) || changes(region.key)
            })
            .min()
        {
            facts
                .entry("dependent-presence")
                .or_insert(Source::Region(region));
        }
        let elements: BTreeSet<_> = ancestors(node.parent, node.arm).collect();
        if let Some(source) = elements.into_iter().find_map(changed_binding) {
            facts.entry("dependent-ancestor").or_insert(source);
        }
    }
    for (index, region) in plan.regions.iter().enumerate() {
        if !in_doc(region.parent, region.arm) {
            continue;
        }
        if (changes(region.subject) || changes(region.key))
            && inside_control(region.parent, region.arm)
        {
            facts
                .entry("dependent-children")
                .or_insert(Source::Region(index));
        }
    }
    let rules: Vec<Rule<'static>> = serde_json::from_str(include_str!("admission.json")).unwrap();
    let rule = rules
        .into_iter()
        .find(|r| r.when.iter().all(|fact| facts.contains_key(fact)))
        .expect("the empty condition covers every plan");
    let decision = decide(&rule, absent());
    let mut fields = BTreeMap::new();
    // A native click toggles a discrete control before its change reader receives the value.
    let mut frozen = BTreeMap::new();
    if decision.awaited.is_none() {
        for (&slot, &site) in &owners {
            if read.contains(&slot) {
                fields.insert(site, slot);
                let node = plan.node(NodesId(site as u32));
                if routed && plan.events(&node).any(|e| e == EventKind::Press) {
                    frozen.insert(site, slot);
                }
            }
        }
    }
    Admission {
        source: rule
            .when
            .first()
            .and_then(|fact| facts.get(fact))
            .copied()
            .filter(|_| rule.awaited && absent().is_none()),
        frozen,
        interactive: !judged.is_empty(),
        decision,
        fields,
    }
}

/// The row of a document outside admission.
const ROW: &str = "early-control-interference";
const AWAITED: &str = "early-control-interference: the page delivers no ordered early input.";

#[cfg(test)]
#[path = "admission_tests.rs"]
mod tests;
