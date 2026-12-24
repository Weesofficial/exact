use super::generate::{self, Case};
use exact_core_engine::SsrViewId as ViewId;
use exact_core_engine::{Capability, CoreEngine, DevStyleSnapshot, HostInputs, SsrInstanceStep};
use exact_core_route::Routes;
use exact_engine_api::{
    Answered, Engine, Event, Measurement, Metrics, Platform, Question, Reply, StyledPlatform,
    Verdict, DEFAULT_VIEWPORT,
};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{
    bytecode::instructions, BindingKind, Code, EventKind, NodesId, NodesRow, Opcode, Plan,
    RegionKind, RegionsId, Stdlib, StrId, Value as Vm,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

struct MonoPlatform;
impl Platform for MonoPlatform {
    fn measure(&self, text: &str, size: f32, _: f32) -> Metrics {
        Metrics {
            width: text.chars().count() as f32 * size * 0.6,
            height: size,
            baseline: size * 0.8,
        }
    }
}
impl StyledPlatform for MonoPlatform {
    fn measure(&self, r: &Measurement<'_>) -> Metrics {
        let text: String = r.runs.iter().map(|run| run.text.as_ref()).collect();
        Platform::measure(self, &text, r.runs[0].style.font_size, f32::INFINITY)
    }
}

pub(super) fn open_engine(plan: &Plan, url: &str) -> Result<CoreEngine, String> {
    let mut engine = CoreEngine::new_origin(
        plan.clone(),
        1,
        HostInputs {
            viewport: DEFAULT_VIEWPORT,
            platform: Box::new(MonoPlatform),
            column: exact_kernel_style::style::metrics::column(),
        },
        false,
    )?;
    engine.open(url).map_err(|e| format!("{e:?}"))?;
    Ok(engine)
}

#[derive(Clone)]
struct BrowserEntry {
    tab: String,
    stack: Vec<(u64, String)>,
    router: exact_route::Router,
    kept: BTreeMap<u64, KeptRow>,
}
type KeptRow = BTreeMap<usize, String>;
type KeptControls = BTreeMap<NodesId, (usize, RegionsId)>;

fn prop(plan: &Plan, node: &NodesRow, id: PropId) -> Option<Code> {
    node.bindings
        .iter()
        .map(|b| plan.binding(b))
        .find(|b| b.kind == BindingKind::Prop && b.id == id as u16)
        .map(|b| b.expr)
}

fn ops(plan: &Plan, code: Code) -> Vec<(Opcode, u64)> {
    instructions(plan.code(code))
        .map(|i| {
            let i = i.unwrap();
            (i.op, i.args[0])
        })
        .collect()
}

fn sensitive(plan: &Plan, node: &NodesRow) -> bool {
    let property = |id, test: fn(&str) -> bool| {
        prop(plan, node, id).is_some_and(|code| match ops(plan, code).as_slice() {
            [(Opcode::Str, literal), (Opcode::Return, _)] => test(plan.str(StrId(*literal as u32))),
            _ => true,
        })
    };
    let text = node.node_type == NodeType::TextInput as u8;
    text && property(PropId::Type, |value| value.eq_ignore_ascii_case("password"))
        || (text || node.node_type == NodeType::Control as u8)
            && property(PropId::Autocomplete, |value| {
                value.split_ascii_whitespace().any(|token| {
                    let token = token.to_ascii_lowercase();
                    token.starts_with("cc-")
                        || matches!(
                            token.as_str(),
                            "off"
                                | "one-time-code"
                                | "current-password"
                                | "new-password"
                                | "transaction-currency"
                                | "transaction-amount"
                        )
                })
            })
}

fn visit_frame(plan: &Plan, slot: usize) -> Option<RegionsId> {
    let router = u64::from(plan.router?.0);
    let mut owner = plan.slots[slot].owner;
    let mut frames = vec![];
    while let Some(arm) = owner {
        let id = plan.arm(arm).region;
        let region = plan.region(id);
        frames.push(id);
        owner = region.arm;
    }
    let rows: Vec<_> = frames
        .iter()
        .enumerate()
        .filter(|(_, id)| plan.region(**id).kind == RegionKind::Each)
        .collect();
    let &[(depth, &stack), ..] = rows.as_slice() else {
        return None;
    };
    let keyed_by_first_field = |id| {
        ops(plan, plan.region(id).key)
            == [
                (Opcode::LoadItem, 0),
                (Opcode::Field, 0),
                (Opcode::Return, 0),
            ]
    };
    if !keyed_by_first_field(stack) {
        return None;
    }
    match ops(plan, plan.region(stack).subject).as_slice() {
        [(Opcode::LoadSlot, root), (Opcode::Call, verb), (Opcode::Return, _)]
            if *root == router && *verb == Stdlib::Stack as u64 && rows.len() == 1 =>
        {
            Some(stack)
        }
        [(Opcode::LoadItem, tab), (Opcode::Field, 1), (Opcode::Return, _)] => {
            let tab = *frames.get(depth + 1 + *tab as usize)?;
            (rows.len() == 2
                && *rows[1].1 == tab
                && keyed_by_first_field(tab)
                && ops(plan, plan.region(tab).subject)
                    == [
                        (Opcode::LoadSlot, router),
                        (Opcode::Field, 1),
                        (Opcode::Return, 0),
                    ])
            .then_some(stack)
        }
        _ => None,
    }
}

fn kept_controls(plan: &Plan) -> KeptControls {
    if !plan.slots.iter().any(|slot| slot.owner.is_some())
        || plan.nodes.iter().any(|node| sensitive(plan, &node))
    {
        return KeptControls::new();
    }
    plan.nodes
        .iter()
        .enumerate()
        .filter_map(|(i, node)| {
            if node.node_type != NodeType::TextInput as u8
                || !node
                    .handlers
                    .iter()
                    .any(|id| plan.handler(id).event == EventKind::Input)
            {
                return None;
            }
            let code = ops(plan, prop(plan, &node, PropId::Value)?);
            let [(Opcode::LoadSlot, slot), (Opcode::Return, _)] = code.as_slice() else {
                return None;
            };
            let slot = *slot as usize;
            Some((NodesId(i as u32), (slot, visit_frame(plan, slot)?)))
        })
        .collect()
}

#[test]
fn tabs_own_editors_follow_plan_eligibility() {
    let source = include_str!("../../../apps/web-fixture/tabs/app.contract");
    let count = |source: &str| kept_controls(&contract::compile(source).unwrap()).len();
    assert_eq!(count(source), 1);
    let input = "input aria-label=\"Draft\"";
    let draft = "Draft(active=e.id == top(nav).id)";
    assert_eq!(source.matches(input).count(), 1);
    assert_eq!(source.matches(draft).count(), 1);
    assert_eq!(
        count(&source.replacen(input, "input type=\"password\" aria-label=\"Draft\"", 1)),
        0
    );
    assert_eq!(
        count(&source.replacen(
            draft,
            &format!("for copy in [1, 2] key=copy\n                {draft}"),
            1
        )),
        0
    );
}

fn own_editors(
    snap: &DevStyleSnapshot,
    controls: &KeptControls,
) -> Vec<(u64, usize, ViewId, String)> {
    if controls.is_empty() {
        return vec![];
    }
    snap.view_sites_all()
        .into_iter()
        .filter_map(|(view, site, path)| {
            let &(slot, frame) = controls.get(&site)?;
            let visit = path
                .iter()
                .find_map(|step| match step {
                    SsrInstanceStep::Row {
                        region,
                        key: Vm::Number(key),
                    } if *region == frame => Some(*key as u64),
                    _ => None,
                })
                .expect("a visit-owned editor has a numeric visit key");
            let value = snap
                .tree()
                .node(view)?
                .props
                .str(PropId::Value)
                .unwrap_or("");
            Some((visit, slot, view, value.to_owned()))
        })
        .collect()
}

fn restore_rows(
    engine: &mut CoreEngine,
    controls: &KeptControls,
    rows: impl IntoIterator<Item = (u64, KeptRow)>,
) -> Result<(), String> {
    let snap = engine.style_snapshot()?;
    let editors: BTreeMap<_, _> = own_editors(&snap, controls)
        .into_iter()
        .map(|(visit, slot, view, value)| ((visit, slot), (snap.map_back(view), value)))
        .collect();
    for (visit, row) in rows {
        for (slot, value) in row {
            let (node, current) = editors.get(&(visit, slot)).ok_or_else(|| {
                format!("visit {visit} has no mounted editor for kept slot {slot}")
            })?;
            if *current != value {
                edit(engine, *node, &value)?;
            }
        }
    }
    Ok(())
}

pub fn admission(plan: &exact_plan::Plan, raw: &str) -> Value {
    let address = raw.split_once('#').map_or(raw, |(address, _)| address);
    match exact_core_route::web_entry_url(plan, address) {
        Ok(url) => json!({"status":200,"url":url}),
        Err(r) => {
            json!({"status":if r.reason == exact_location::Reason::UnknownRoute {404}else{400},
            "refusal":{"reason":format!("{:?}",r.reason),"detail":r.detail,"fix":r.fix}})
        }
    }
}

struct Trace {
    engine: CoreEngine,
    scene: exact_scene::Snapshot,
    routes: Routes,
    plan: Plan,
    url: String,
    visits: Vec<(u64, String)>,
    names: BTreeMap<u64, u64>,
    next: u64,
    top: u64,
    requests: Vec<Value>,
    caps: BTreeMap<u64, Capability>,
    spent: BTreeSet<u64>,
    retired: BTreeSet<u64>,
    deliveries: Vec<Value>,
    frames: Vec<Value>,
    entry: Value,
    title: String,
    history_position: usize,
    browser: Vec<BrowserEntry>,
    missing_pushes: Vec<(usize, String)>,
    kept_controls: KeptControls,
    last_router: Option<exact_route::Router>,
}

impl Trace {
    fn current_router(&self) -> exact_route::Router {
        let slot = self.plan.router.expect("routed plan");
        let val = self
            .engine
            .slot_by_name(self.plan.str(self.plan.slot(slot).name))
            .expect("router slot");
        self.routes.router(val).expect("valid router")
    }

    fn set_router(&mut self, router: &exact_route::Router) -> Result<(), String> {
        let slot = self.plan.router.expect("routed plan");
        let val = self.routes.value(router);
        let verdict = self
            .engine
            .apply_origin_writes(0, vec![(slot, val)], vec![], Vec::new);
        if verdict == Verdict::Accepted {
            Ok(())
        } else {
            Err(format!("router write refused: {verdict:?}"))
        }
    }

    fn host_go(&mut self, url: &str) -> Result<(), String> {
        let current = self.current_router();
        let (next, refusal) = exact_route::go(&self.routes.table, current, url);
        if let Some(refusal) = refusal {
            return Err(format!("host_go refused {url}: {refusal:?}"));
        }
        self.set_router(&next)
    }

    fn host_back_to(&mut self, source: u64, destination: u64) -> Result<(), String> {
        let mut router = self.current_router();
        // A browser entry can name the visit already on top.
        if source != destination && !router.traverse_back(source, destination, |_| true) {
            return Err(format!("back_to {source}->{destination} refused"));
        }
        self.set_router(&router)
    }

    fn traverse(&mut self, index: usize, notes: bool) -> Result<Option<u64>, String> {
        let entry = &self.browser[index];
        let (target, url) = entry.stack.last().unwrap();
        if entry.tab != self.browser[self.history_position].tab {
            press(&mut self.engine, &format!("tab-{}", entry.tab))?;
        }
        let router = self.current_router();
        let selected = exact_route::stack(&router);
        if let Some(visit) = selected
            .iter()
            .find(|v| self.names[&v.id] == *target && v.url == *url)
        {
            self.host_back_to(selected.last().unwrap().id, visit.id)?;
            return Ok(None);
        }
        let redo = !router
            .tabs
            .iter()
            .flat_map(|tab| &tab.stack)
            .any(|v| self.names[&v.id] == *target)
            && selected
                .iter()
                .map(|v| (self.names[&v.id], v.url.as_str()))
                .eq(entry.stack[..entry.stack.len() - 1]
                    .iter()
                    .map(|(id, url)| (*id, url.as_str())));
        let (target, url) = (*target, url.clone());
        let row = entry.kept.get(&target).cloned();
        let attempted = redo && self.push(&url, notes)?;
        if !attempted {
            self.host_go(&url)?;
        }
        let pushed = attempted
            && selected.last().is_none_or(|visit| {
                if visit.url != url {
                    return true;
                }
                let after = self.current_router();
                exact_route::top(&after).is_some_and(|top| top.id != visit.id)
            });
        if redo && !pushed {
            self.missing_pushes.push((self.frames.len(), url.clone()));
        }
        if let Some(row) = row {
            let after = self.current_router();
            let top = exact_route::top(&after).unwrap();
            if top.url == url
                && !router
                    .tabs
                    .iter()
                    .flat_map(|tab| &tab.stack)
                    .any(|v| v.id == top.id)
            {
                restore_rows(&mut self.engine, &self.kept_controls, [(top.id, row)])?;
            }
        }
        Ok(pushed.then_some(target))
    }

    fn push(&mut self, url: &str, notes: bool) -> Result<bool, String> {
        if notes {
            let Some(id) = url.rsplit('/').next().and_then(|s| s.parse::<f64>().ok()) else {
                return Ok(false);
            };
            self.engine.act_by_name("open", &[Vm::Number(id)])?;
        } else if self
            .engine
            .style_snapshot()?
            .tree()
            .find_first_by_test_id("push")
            .is_some()
        {
            self.move_control("push", url)?;
        } else {
            let control = match url {
                "/products/a" => "push-product",
                "/collections/a" => "push-collection",
                _ => return Ok(false),
            };
            press(&mut self.engine, control)?;
        }
        Ok(true)
    }

    fn move_control(&mut self, op: &str, url: &str) -> Result<(), String> {
        self.engine.act_by_name("choose", &[Vm::str(url)])?;
        press(
            &mut self.engine,
            if op == "replace" { "replaceTo" } else { op },
        )
    }

    fn frame(&mut self, arrival: Option<usize>, redo: Option<u64>) {
        let mut removed = vec![];
        let router = self.current_router();
        let changed = self.last_router.as_ref() != Some(&router);
        if changed {
            let prev_visits: Vec<u64> = self
                .last_router
                .as_ref()
                .map(|r| r.tabs.iter().flat_map(|t| &t.stack).map(|e| e.id).collect())
                .unwrap_or_default();
            let cur_visits: Vec<(u64, String)> = router
                .tabs
                .iter()
                .flat_map(|t| &t.stack)
                .map(|e| (e.id, e.url.clone()))
                .collect();
            let cur_ids: BTreeSet<u64> = cur_visits.iter().map(|(id, _)| *id).collect();
            let top_entry = exact_route::top(&router).unwrap();
            self.url = top_entry.location();
            self.top = top_entry.id;
            let mut minted: Vec<_> = cur_visits
                .iter()
                .map(|(id, _)| *id)
                .filter(|id| !self.names.contains_key(id))
                .collect();
            minted.sort_unstable();
            for id in minted {
                let name = redo.filter(|_| id == self.top).unwrap_or(self.next);
                self.next = self.next.max(name + 1);
                self.names.insert(id, name);
            }
            let stack = exact_route::stack(&router)
                .iter()
                .map(|v| (self.names[&v.id], v.url.clone()))
                .collect::<Vec<_>>();
            let entry = BrowserEntry {
                tab: router.tab.clone(),
                stack,
                router: router.clone(),
                kept: BTreeMap::new(),
            };
            if let Some(index) = arrival {
                self.history_position = index;
            } else if let Some(old) = self.browser.get(self.history_position) {
                let same_tab = old.tab == entry.tab;
                let top = entry.stack.last().unwrap();
                let target = if same_tab && entry.stack.len() < old.stack.len() {
                    self.browser[..self.history_position]
                        .iter()
                        .rposition(|e| e.stack.last() == Some(top))
                } else {
                    None
                };
                let pushed = entry.stack.len() > old.stack.len()
                    && entry.stack.iter().zip(&old.stack).all(|(a, b)| a.0 == b.0);
                if let Some(index) = target {
                    self.history_position = index;
                } else if !same_tab || pushed {
                    self.history_position += 1;
                    self.browser.truncate(self.history_position);
                }
            }
            if self.history_position == self.browser.len() {
                self.browser.push(entry);
            } else {
                self.browser[self.history_position] = entry;
            }
            self.visits = cur_visits;
            removed = prev_visits
                .into_iter()
                .filter(|id| !cur_ids.contains(id))
                .map(|id| self.names[&id])
                .collect();
            self.last_router = Some(router);
        } else if let Some(index) = arrival {
            self.browser[index] = self.browser[self.history_position].clone();
            self.history_position = index;
        }
        let snap = self.engine.style_snapshot().unwrap();
        let kept = &mut self.browser[self.history_position].kept;
        kept.clear();
        for (visit, slot, _, value) in own_editors(&snap, &self.kept_controls) {
            kept.entry(self.names[&visit])
                .or_default()
                .insert(slot, value);
        }
        for w in self.engine.take_work() {
            let ticket = <CoreEngine as exact_engine_api::Engine>::info(&w.capability).ticket;
            self.caps.insert(ticket, w.capability);
            self.requests.push(json!({
                "ticket": ticket,
                "method": w.method,
                "url": w.url,
                "headers": w.headers,
                "body": String::from_utf8(w.body).unwrap(),
                "forced": w.forced,
            }));
        }
        for ticket in self.engine.take_cancelled() {
            if !self.spent.contains(&ticket) && self.retired.insert(ticket) {
                if let Some(cap) = self.caps.get(&ticket) {
                    let _ = self.engine.deliver(
                        cap,
                        Reply::Failed {
                            kind: exact_engine_api::FailureKind::Refused,
                            message: "aborted".into(),
                        },
                    );
                }
                self.deliveries
                    .push(json!({"ticket":ticket,"verdict":"Cancelled"}));
            }
        }
        let read = |id: &str, prop| {
            snap.tree()
                .find_by_test_id(id)
                .into_iter()
                .filter_map(|key| snap.tree().node_by_key(key))
                .find(|n| !snap.inactive(n.id))
                .and_then(|n| n.props.str(prop))
                .unwrap_or("")
                .to_owned()
        };
        let visible = if self.url.starts_with("/items/") {
            "item"
        } else if self.url.starts_with("/notes/") {
            "note"
        } else if self.url.starts_with("/about") {
            "about"
        } else {
            "home"
        };
        if let Some(rev) = self.engine.take_revision().unwrap() {
            let ack = exact_scene::Acknowledgement {
                session: rev.header.session,
                generation: rev.header.generation,
                revision: rev.header.revision,
            };
            if self.scene.header.revision != 0
                && (self.scene.header.session != rev.header.session
                    || self.scene.header.generation != rev.header.generation)
            {
                self.scene = exact_scene::Snapshot::default();
            }
            self.scene.apply(&rev).unwrap();
            let _ = self.engine.acknowledge(ack);
        }
        let nodes: Vec<Value> = self
            .scene
            .reading_order()
            .into_iter()
            .map(|id| {
                let n = snap.node(id);
                json!({
                    "id": n.as_ref().and_then(|n| n.props.str(PropId::TestId)).unwrap_or(""),
                    "text": n.as_ref().and_then(|n| n.props.str(PropId::Text)).unwrap_or(""),
                    "input": self.scene.item(id).is_some_and(|n| n.node.flags & exact_scene::flag::FOCUSABLE != 0),
                    "press": self.scene.item(id).is_some_and(|n| n.node.flags & exact_scene::flag::PRESSABLE != 0)
                })
            })
            .collect();
        let notes = self.plan.resources.len() > 1 && self.plan.mutations.len() == 1;
        let visits: Vec<_> = self
            .visits
            .iter()
            .map(|(id, url)| (self.names[id], url))
            .collect();
        self.frames.push(json!({
            "entry": self.entry,
            "url": self.url,
            "visits": visits,
            "visit": self.names[&self.top],
            "removed": removed,
            "painted": nodes.iter().filter_map(|n| n["text"].as_str().filter(|s| !s.is_empty())).collect::<BTreeSet<_>>(),
            "plain": nodes,
            "heading": read("heading", PropId::Text),
            "pending": read("pending", PropId::Text),
            "failed": read("failed", PropId::Text),
            "title": self.title,
            "count": read("count", PropId::Text),
            "value": read("title", PropId::Value),
            "visible": visible,
            "historyPosition": self.history_position,
            "historyEntries": self.browser.len(),
            "requests": self.requests,
            "cancelled": self.retired,
            "deliveries": self.deliveries
        }));
        if self.plan.slots.iter().any(|s| s.owner.is_some()) {
            self.frames.last_mut().unwrap()["detail"] = snap
                .resource("product")
                .map(|v| {
                    if let Vm::Record(f) = v {
                        json!([f[0].as_str().unwrap(), f[1].as_str().unwrap()])
                    } else {
                        json!(["", ""])
                    }
                })
                .unwrap();
        }
        if notes {
            let f = self.frames.last_mut().unwrap();
            f["list"] = json!([read("title-1", PropId::Text), read("title-2", PropId::Text)]);
            f["error"] = json!(read("error", PropId::Text));
            f["detail"] = snap
                .resource("detail")
                .map(|v| {
                    if let Vm::Record(f) = v {
                        json!([
                            if let Vm::Number(n) = f[0] { n } else { 0. },
                            f[1].as_str().unwrap()
                        ])
                    } else {
                        json!([0, ""])
                    }
                })
                .unwrap_or(json!([0, ""]));
        }
    }

    fn step(&mut self, step: &Value, notes: bool) -> Result<(), String> {
        let op = step["op"].as_str().unwrap();
        let (mut arrival, mut redo) = (None, None);
        let raw = step["url"].as_str().unwrap_or("");
        match op {
            "reply" => {
                let ticket = step["ticket"].as_u64().unwrap();
                let verdict = if self.spent.contains(&ticket) {
                    "Consumed"
                } else if self.retired.contains(&ticket) {
                    "Cancelled"
                } else {
                    let cap = self
                        .caps
                        .get(&ticket)
                        .cloned()
                        .ok_or("reply names no released ticket")?;
                    let w = self
                        .requests
                        .iter()
                        .find(|w| w["ticket"] == ticket)
                        .ok_or("reply names no released ticket")?;
                    let id = w["url"].as_str().unwrap().rsplit('/').next().unwrap();
                    let body = if !step["body"].is_null() {
                        step["body"].clone()
                    } else if id == "notes" {
                        json!([{"id":1,"title":"One"},{"id":2,"title":"Two"}])
                    } else {
                        json!({"id":if id=="1"{json!(1)}else if id=="2"{json!(2)}else{json!(id)},"title":format!("Answer {ticket}")})
                    };
                    let reply = if step["status"] == 0 {
                        Reply::Failed {
                            kind: exact_engine_api::FailureKind::Network,
                            message: "scheduled failure".into(),
                        }
                    } else {
                        Reply::Response {
                            status: step["status"].as_u64().unwrap_or(200) as u16,
                            headers: vec![],
                            body: body.to_string().into_bytes(),
                        }
                    };
                    match self.engine.deliver(&cap, reply) {
                        Verdict::Accepted => {
                            self.spent.insert(ticket);
                            "Accepted"
                        }
                        Verdict::Cancelled => "Cancelled",
                        Verdict::Consumed => "Consumed",
                        other => return Err(format!("reply delivery refused: {other:?}")),
                    }
                };
                self.deliveries
                    .push(json!({"ticket":ticket,"verdict":verdict}));
            }
            "quiet" => {}
            "reload" => {
                let entry = self.browser[self.history_position].clone();
                self.entry = admission(&self.plan, &self.url);
                self.engine = open_engine(&self.plan, &self.url)?;
                self.set_router(&entry.router)?;
                let rows = entry
                    .router
                    .tabs
                    .iter()
                    .flat_map(|tab| &tab.stack)
                    .filter_map(|v| Some((v.id, entry.kept.get(&self.names[&v.id])?.clone())));
                restore_rows(&mut self.engine, &self.kept_controls, rows)?;
                if !self.routes.table.matches_pattern(&self.url).is_some() {
                    self.entry["status"] = json!(404);
                }
                self.requests.clear();
                self.caps.clear();
                self.spent.clear();
                self.retired.clear();
                self.deliveries.clear();
                self.last_router = None;
            }
            "press" => {
                press(&mut self.engine, step["id"].as_str().unwrap())?;
            }
            "back" | "forward" => {
                arrival = if op == "back" {
                    let by = step["by"].as_u64().unwrap_or(1) as usize;
                    self.history_position.checked_sub(by)
                } else {
                    Some(self.history_position + 1).filter(|i| *i < self.browser.len())
                };
                if let Some(index) = arrival {
                    redo = self.traverse(index, notes)?;
                }
            }
            "land" => {}
            "edit" if self.plan.slots.iter().any(|s| s.owner.is_some()) => {
                let _ = self
                    .engine
                    .type_from_host("title", step["value"].as_str().unwrap().into());
            }
            "edit" => {
                self.engine
                    .act_by_name("edit", &[Vm::str(step["value"].as_str().unwrap())])?;
            }
            "increment" | "save" | "refresh" | "cancelPrerequisite" => {
                self.engine
                    .act_by_name(if op == "refresh" { "refreshItem" } else { op }, &[])?;
            }
            "push" | "replace" | "go" | "open" => {
                if let Ok(url) = exact_core_route::canonical_url(&self.plan, Some(raw)) {
                    if op == "push" {
                        if !self.push(&url, notes)? {
                            return Err(format!("fixture has no push control for {url}"));
                        }
                    } else if notes {
                        if op == "open" || op == "go" {
                            self.host_go(&url)?;
                        } else {
                            return Err(format!("notes has no {op} action"));
                        }
                    } else {
                        self.move_control(op, &url)?;
                    }
                }
            }
            _ => return Err(format!("unimplemented product operation {op}")),
        }
        self.frame(arrival, redo);
        Ok(())
    }
}

fn edit(engine: &mut CoreEngine, node: u32, value: &str) -> Result<(), String> {
    let event = Event::Text {
        node,
        text: value.into(),
    };
    deliver(engine, event).map_err(|verdict| format!("edit failed: {verdict:?}"))
}

fn press(engine: &mut CoreEngine, control: &str) -> Result<(), String> {
    let Answered::Node(Some(node)) = engine
        .sync(Question::Find {
            test_id: control.into(),
        })
        .map_err(|v| format!("find {control}: {v:?}"))?
    else {
        return Err(format!("missing {control} control"));
    };
    deliver(engine, Event::Press { node })
        .map_err(|verdict| format!("press {control} failed: {verdict:?}"))
}

fn deliver(engine: &mut CoreEngine, event: Event) -> Result<(), Verdict> {
    let verdict = match engine.post(event) {
        Verdict::Queued => engine.run(),
        other => other,
    };
    if verdict == Verdict::Accepted {
        Ok(())
    } else {
        Err(verdict)
    }
}

pub fn subject(subject: &str) -> (exact_plan::Plan, String) {
    let plan =
        contract::compile_path(&generate::root().join(subject).join("app.contract")).unwrap();
    let manifest: Value = serde_json::from_slice(
        &std::fs::read(generate::root().join(subject).join("app.json")).unwrap(),
    )
    .unwrap();
    (
        plan,
        manifest["name"].as_str().expect("fixture title").to_owned(),
    )
}

pub fn trace(c: &Case) -> Value {
    let (plan, title) = subject(&c.subject);
    trace_plan(c, plan, title)
}

pub fn trace_plan(c: &Case, plan: exact_plan::Plan, title: String) -> Value {
    let mut entry = admission(&plan, &c.entry);
    if entry.get("refusal").is_some() {
        return json!({"name":c.name,"scenario":c,"entry":entry,"expected":[{"entry":entry,"url":c.entry}],"steps":[],"observe":c.observe});
    }
    let url = entry["url"].as_str().unwrap().to_owned();
    let kept_controls = kept_controls(&plan);
    let routes = Routes::new(&plan).unwrap();
    let engine = open_engine(&plan, &url).unwrap();
    if routes.table.matches_pattern(&url).is_none() {
        entry["status"] = json!(404);
    }
    let mut t = Trace {
        engine,
        scene: exact_scene::Snapshot::default(),
        routes,
        plan,
        url,
        top: 0,
        visits: vec![],
        names: BTreeMap::new(),
        next: 0,
        requests: vec![],
        caps: BTreeMap::new(),
        spent: BTreeSet::new(),
        retired: BTreeSet::new(),
        deliveries: vec![],
        frames: vec![],
        entry,
        title,
        history_position: 0,
        browser: vec![],
        missing_pushes: vec![],
        kept_controls,
        last_router: None,
    };
    t.frame(None, None);
    let initial_entry = t.entry.clone();
    let mut refusal = None;
    for step in &c.steps {
        if let Err(reason) = t.step(step, c.subject == generate::NOTES) {
            refusal = Some(reason);
            break;
        }
    }
    json!({"name":c.name,"scenario":c,"entry":initial_entry,"expected":t.frames,"steps":c.steps,"observe":c.observe,"unavailable":refusal,"missingPushes":t.missing_pushes})
}
