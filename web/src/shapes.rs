//! Explicit sibling sites share their three node functions (LLP 1172.011 §1a).
use crate::control_emission::{choose, pick};
use crate::events::Template;
use crate::{census::Census, plan::Plan};
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{ArmsId, BindingKind, EventKind, NodesId, Opcode, Stdlib};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
};

#[derive(Clone, Copy)]
pub(crate) struct Site {
    pub level: usize,
    group: usize,
    first: bool,
    fast: bool,
    stringify: bool,
}

#[derive(Default)]
pub(crate) struct Shapes {
    sites: BTreeMap<usize, Site>,
    groups: Vec<Vec<Value>>,
    bodies: RefCell<BTreeMap<(Option<exact_plan::ActionsId>, String), usize>>,
}

/// The environment keeps version inputs first and the lexical frame at the end.
/// Slots in the session stay live. Items, indices and the instance key keep
/// the values they had when the view prepared the record.
#[derive(Default)]
pub(crate) struct ViewFunctions {
    prefix: String,
    bodies: Vec<String>,
    interned: HashMap<(String, String), String>,
    action_uses: Option<HashMap<exact_plan::Code, usize>>,
    retained: bool,
    literals: bool,
}

/// Share a literal or callback only when its uses pay for the declaration.
pub(crate) fn shared_constants<'a>(
    values: impl Iterator<Item = &'a str>,
    prefix: &str,
    offset: usize,
) -> (Vec<String>, HashMap<String, String>) {
    let mut counts = BTreeMap::new();
    for value in values {
        *counts.entry(value).or_insert(0usize) += 1;
    }
    let mut names = HashMap::new();
    let mut declarations = Vec::new();
    for (value, count) in counts {
        if count < 2 {
            continue;
        }
        let name = format!("{prefix}{}", offset + declarations.len());
        if (count - 1) * value.len() > (count + 1) * name.len() + "const =;".len() {
            declarations.push(format!("const {name}={value};"));
            names.insert(value.to_owned(), name);
        }
    }
    (declarations, names)
}

impl ViewFunctions {
    // Quoted JS strings escape NUL, so only a marked argument can delimit a literal.
    pub fn literal(&mut self, value: &str) -> String {
        self.literals = true;
        format!("\0{value}\0")
    }

    /// Count calls after interning the functions in this view.
    pub fn share_literals(&mut self, view: &mut String) {
        if !std::mem::take(&mut self.literals) {
            return;
        }
        let literals = self
            .bodies
            .iter()
            .chain([&*view])
            .flat_map(|body| body.split('\0').skip(1).step_by(2));
        let (declarations, names) = shared_constants(literals, "j", self.bodies.len());
        for body in self.bodies.iter_mut().chain([view]) {
            if body.contains('\0') {
                *body = body
                    .split('\0')
                    .enumerate()
                    .map(|(i, part)| {
                        if i % 2 == 0 {
                            part
                        } else {
                            names.get(part).map_or(part, String::as_str)
                        }
                    })
                    .collect();
            }
        }
        self.bodies.extend(declarations);
    }

    pub fn with_prefix(prefix: String) -> Self {
        Self {
            prefix,
            ..Self::default()
        }
    }

    pub fn merge_from(&mut self, other: Self) {
        if other.retained && !self.retained {
            self.retained = true;
            self.bodies.extend(other.bodies);
        } else if other.retained && self.retained {
            let retained_decl = crate::tokens::retained(true);
            for b in other.bodies {
                if b != retained_decl {
                    self.bodies.push(b);
                }
            }
        } else {
            self.bodies.extend(other.bodies);
        }
        self.literals |= other.literals;
    }

    pub fn constant(&mut self, value: &str, template: Option<&mut String>) -> String {
        let prefix = template.as_ref().map_or("j", |_| "routeMemberTable");
        let name = format!("{prefix}{}{}", self.prefix, self.bodies.len());
        let declaration = format!("const {name}={value};");
        if let Some(template) = template {
            template.push_str(&declaration);
        }
        self.bodies.push(declaration);
        name
    }

    pub fn declare(&mut self, params: &str, body: &str) -> String {
        let key = (params.to_owned(), body.to_owned());
        if let Some(existing) = self.interned.get(&key) {
            return existing.clone();
        }
        let name = format!("j{}{}", self.prefix, self.bodies.len());
        self.declare_named(&name, params, body);
        self.interned.insert(key, name.clone());
        name
    }

    pub fn declare_named(&mut self, name: &str, params: &str, body: &str) {
        self.bodies
            .push(format!("function {name}({params}){{{body}}}"));
    }

    /// Keep site arguments in the event handler or component callback. Only the
    /// free row and event names in the shared body need to cross the call.
    pub fn hoist_action(
        &mut self,
        plan: &Plan,
        scope: &crate::expr::Scope,
        action: exact_plan::ActionsId,
        body: String,
    ) -> Result<String, String> {
        // A page without regions has no outer row to capture.
        let root =
            plan.regions.is_empty() && plan.router.is_none() && scope.component_def.is_none();
        let bytes = crate::expr::fns::written_len(plan, &body);
        if bytes <= 64 || !(scope.flat || root) {
            return Ok(body);
        }
        let large = bytes >= crate::chunk_api::HOIST_THRESHOLD_BYTES;
        let action = plan.action(action);
        let uses = self.action_uses.get_or_insert_with(|| {
            let mut uses = HashMap::new();
            for h in plan.view_handlers() {
                *uses.entry(plan.action(h.action).body).or_default() += 1;
            }
            for passed in &plan.component_use_actions {
                *uses.entry(plan.action(passed.target).body).or_default() += 1;
            }
            uses
        });
        let count = uses.get(&action.body).copied().unwrap_or(0);
        if count < 2 && (!scope.flat || !large) {
            return Ok(body);
        }
        let names = action_names(plan, scope, action);
        let required: Vec<_> = names.iter().map(String::as_str).collect();
        let (params, args, body) = crate::chunk_api::action_call(&body, &required, large)?;
        Ok(format!("{}({args});", self.declare(&params, &body)))
    }

    pub fn callback(&mut self, plan: &Plan, scope: &crate::expr::Scope, expr: &str) -> String {
        self.compute(plan, scope, &format!("return {expr}"))
    }

    pub fn compute(&mut self, plan: &Plan, scope: &crate::expr::Scope, body: &str) -> String {
        if scope.root_text {
            return self.declare("_,k", body);
        }
        // Every joined route uses the same signature, even when a style
        // containing "items" has a temporary mark on just one route.
        // Region and leaf pass the frame as the site. On a cache miss,
        // kept can also take it from the last input.
        if scope.uses_route_frames(plan) {
            return self.declare("items,k", body);
        }
        let env = environment(plan, scope);
        let locals = env
            .iter()
            .enumerate()
            .filter(|(_, name)| body.contains(*name))
            .map(|(at, name)| format!("const {name}=env.at(-{});", env.len() - at))
            .collect::<String>();
        let params = if locals.is_empty() && crate::routes::joined(plan) {
            "_,k"
        } else {
            "_,k,env"
        };
        self.declare(params, &format!("{locals}{body}"))
    }

    pub fn read(&mut self, plan: &Plan, scope: &crate::expr::Scope, expr: &str) -> String {
        self.read_with(plan, scope, "", expr)
    }

    pub fn read_with(
        &mut self,
        plan: &Plan,
        scope: &crate::expr::Scope,
        flag: &str,
        expr: &str,
    ) -> String {
        let env = environment(plan, scope);
        let params = match env.as_slice() {
            [] => "_,k".into(),
            [one] => format!("{one},k"),
            _ => format!("[{}],k", env.join(",")),
        };
        self.declare(&format!("{params}{flag}"), &format!("return {expr}"))
    }

    pub fn retained(&mut self) -> &'static str {
        if !self.retained {
            self.bodies.push(crate::tokens::retained(true));
            self.retained = true;
        }
        "retainedRegion"
    }

    pub fn take(&mut self) -> String {
        std::mem::take(self).bodies.concat()
    }
}

/// The lexical inputs an action would lose if moved out of the view.
pub(crate) fn action_inputs(
    plan: &Plan,
    scope: &crate::expr::Scope,
    action: &exact_plan::ActionsRow,
    js: &str,
) -> Result<Vec<String>, String> {
    let names = action_names(plan, scope, action);
    let required: Vec<_> = names.iter().map(String::as_str).collect();
    crate::chunk_api::missing_session_helpers(js, &required)
}

fn action_names(
    plan: &Plan,
    scope: &crate::expr::Scope,
    action: &exact_plan::ActionsRow,
) -> Vec<String> {
    let mut locals = environment(plan, scope);
    locals.extend((0..action.params.len).map(|i| format!("p{i}")));
    let prefix = ["e", "k", "$ids", crate::window_mode::argument(plan)];
    locals.extend(prefix.map(str::to_owned));
    locals
}

pub(crate) fn environment(plan: &Plan, scope: &crate::expr::Scope) -> Vec<String> {
    if let Some((def, _, len, _)) = scope.component_def {
        let mut env = Vec::new();
        if len > 0 {
            env.push("$p".into());
        }
        if scope.component_def_has_actions {
            env.push("$f".into());
        }
        if scope.component_def_has_slot {
            env.push("$s".into());
        }
        for role in crate::control::submit::parameters(plan, def) {
            env.push(role.parameter().into());
        }
        env.extend(scope.values(plan));
        return env;
    }
    if scope.root_text {
        Vec::new()
    } else if !crate::routes::joined(plan) {
        scope.values(plan)
    } else {
        vec!["items".into()]
    }
}

pub(crate) fn inputs(plan: &Plan, scope: &crate::expr::Scope, mut deps: Vec<String>) -> String {
    if scope.flat {
        deps.extend(environment(plan, scope));
    }
    if deps.len() < 4 || !deps.iter().any(|dep| dep.starts_with("$bv[")) {
        return format!("[{}]", deps.join(","));
    }
    // Membership reads can move versions to a suffix. Preserve that order and
    // the lexical frame while replacing consecutive indices with a snapshot.
    fn index(dep: &str) -> Option<usize> {
        dep.strip_prefix("$bv[")?.strip_suffix(']')?.parse().ok()
    }
    use std::fmt::Write;
    let mut inputs = String::from("[");
    for run in
        deps.chunk_by(|a, b| matches!((index(a), index(b)), (Some(i), Some(j)) if j == i + 1))
    {
        if run.len() < 4 {
            for dep in run {
                inputs.push_if(inputs.len() > 1, ",");
                inputs.push_str(dep);
            }
        } else {
            let start = index(&run[0]).unwrap();
            let end = start + run.len();
            if run.len() == deps.len() {
                return format!("$bv.slice({start},{end})");
            }
            inputs.push_if(inputs.len() > 1, ",");
            let _ = write!(inputs, "...$bv.slice({start},{end})");
        }
    }
    inputs + "]"
}

pub(crate) fn capture(plan: &Plan, scope: &crate::expr::Scope) -> String {
    match environment(plan, scope).as_slice() {
        [] => String::new(),
        [one] => format!(",{one}"),
        many => format!(",[{}]", many.join(",")),
    }
}

struct Column {
    nodes: [usize; 3],
    record: Value,
    key: ShapeKey,
}

#[derive(PartialEq)]
struct ShapeKey {
    properties: Vec<(usize, BindingKind, u16, Option<Value>)>,
    stringify: bool,
    action: exact_plan::ActionsId,
    fast: bool,
}

fn column(plan: &Plan, proof: &Plan, census: &Census, id: usize) -> Option<Column> {
    let literal = |code| {
        exact_plan::bytecode::is_literal(proof, proof.code(code)).then_some(())?;
        serde_json::from_str::<Value>(&crate::expr::expr(proof, code).ok()?).ok()
    };
    let root = plan.node(NodesId(id as u32));
    let children = |id: usize| plan.sole_children(Some(NodesId(id as u32)), root.arm);
    let only_child = |site| match children(site) {
        Some((&[child], [])) => Some(child),
        _ => None,
    };
    let button = only_child(id)?;
    let text = only_child(button)?;
    matches!(children(text), Some(([], []))).then_some(())?;
    let nodes = [id, button, text];
    let mut properties = Vec::new();
    let mut test_id = Value::Null;
    let mut text_binding = None;
    let (mut is_column, mut is_button) = (false, false);
    for (level, (site, kind)) in nodes
        .into_iter()
        .zip([NodeType::View, NodeType::Control, NodeType::Text])
        .enumerate()
    {
        let node = plan.node(NodesId(site as u32));
        if node.node_type != kind as u8
            || node.surface.is_some()
            || node.handlers.len != u32::from(level == 1)
            || census
                .sites
                .get(site)
                .is_some_and(|s| s.get("selections").is_some())
        {
            return None;
        }
        for index in node.bindings.iter() {
            let b = plan.binding(index);
            if crate::projection::props::hatch(&b) {
                continue;
            }
            if level == 2 && b.kind == BindingKind::Prop && b.id == PropId::Text as u16 {
                text_binding = Some(index);
                continue;
            }
            let value = literal(b.expr)?;
            if level == 1 && b.kind == BindingKind::Prop && b.id == PropId::TestId as u16 {
                value.as_str()?;
                test_id = value;
                properties.push((level, b.kind, b.id, None));
                continue;
            }
            (!b.written).then_some(())?;
            if level == 0 && b.kind == BindingKind::Style && b.id == StyleId::FlexDirection as u16 {
                is_column = value == "column";
            }
            if level == 1 && b.kind == BindingKind::Prop && b.id == PropId::Type as u16 {
                is_button = value == "button";
            }
            properties.push((level, b.kind, b.id, Some(value)));
        }
    }
    (is_column && is_button).then_some(())?;
    let binding = text_binding?;
    let expr = plan.binding(binding).expr;
    let (slot, stringify) = crate::bindings::stops::slot_text(plan, expr)?;
    (plan.slots[slot as usize].owner.is_none() && plan.router.is_none_or(|r| r.0 != slot))
        .then_some(())?;
    let slot = crate::resource::slots(plan).binary_search(&slot).ok()?;
    let handler_id = plan.node(NodesId(button as u32)).handlers.iter().next()?;
    let dialogs = &plan.facts.dialog_row_handlers;
    (!dialogs.borrow().contains(&handler_id.0)).then_some(())?;
    let handler = plan.handler(handler_id);
    (handler.event == EventKind::Press && !crate::routes::slide::press(plan, &handler))
        .then_some(())?;
    let action = plan.action(handler.action);
    (handler.args.len == action.params.len).then_some(())?;
    let body = action.body;
    crate::active::walk(plan, vec![body])
        .iter()
        .all(|i| match i.op {
            Opcode::LoadItem | Opcode::LoadBound | Opcode::LoadIndex => false,
            Opcode::LoadDerive => plan.derives[i.args[0] as usize].owner.is_none(),
            Opcode::LoadSlot | Opcode::StoreSlot => plan.slots[i.args[0] as usize].owner.is_none(),
            _ => true,
        })
        .then_some(())?;
    let mut record = vec![
        json!(id),
        json!(button),
        json!(text),
        json!(crate::bindings::runtime_id(plan, binding)),
        test_id,
        json!(slot),
    ];
    for arg in handler.args.iter() {
        record.push(literal(plan.arg(arg).expr)?);
    }
    let fast = !crate::leaf_updates::indices(plan, &[expr]).is_empty();
    Some(Column {
        nodes,
        record: Value::Array(record),
        key: ShapeKey {
            properties,
            stringify,
            action: handler.action,
            fast,
        },
    })
}

impl Shapes {
    pub fn select(plan: &Plan, census: &Census) -> Self {
        let mut out = Self::default();
        // A fragment can run in a shadow root, where currentScript cannot locate the table.
        if census.fragment.is_some()
            || !plan.facts.binding_graph.get()
            || crate::regions::eligible(plan)
        {
            return out;
        }
        // Literal projection cannot register a helper in the page being inspected.
        let proof = Plan::new(plan);
        let mut siblings: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (id, n) in plan.nodes.iter().enumerate().filter(|(_, n)| {
            n.node_type == NodeType::View as u8 && crate::regions::included(plan, n.parent, n.arm)
        }) {
            if let Some(row) = column(plan, &proof, census, id) {
                if in_list(plan, n.parent, n.arm) {
                    continue;
                }
                siblings
                    .entry((n.parent.map(|p| p.0), n.arm.map(|a| a.0)))
                    .or_default()
                    .push((n.order, row));
            }
        }
        for rows in siblings.values_mut() {
            rows.sort_by_key(|(order, _)| *order);
            for run in rows
                .chunk_by(|(a, x), (b, y)| a + 1 == *b && x.key == y.key)
                .filter(|r| r.len() > 1)
            {
                let group = out.groups.len();
                for (i, (_, row)) in run.iter().enumerate() {
                    for (level, id) in row.nodes.into_iter().enumerate() {
                        out.sites.insert(
                            id,
                            Site {
                                level,
                                group,
                                first: i == 0,
                                fast: row.key.fast,
                                stringify: row.key.stringify,
                            },
                        );
                    }
                }
                out.groups
                    .push(run.iter().map(|(_, r)| r.record.clone()).collect());
            }
        }
        out
    }
    pub fn site(&self, id: usize) -> Option<Site> {
        self.sites.get(&id).copied()
    }
    fn function(&self, action: Option<exact_plan::ActionsId>, body: String) -> String {
        let mut bodies = self.bodies.borrow_mut();
        let next = bodies.len();
        format!("shape{}", bodies.entry((action, body)).or_insert(next))
    }
    pub fn action(&self, handler: &exact_plan::HandlersRow, body: &str, mode_arg: &str) -> String {
        let params = (0..handler.args.len)
            .map(|i| format!("const p{i}=s[{}];", 6 + i))
            .collect::<String>();
        let result = pick(handler.event == exact_plan::EventKind::Hover, "return ");
        self.function(
            Some(handler.action),
            format!(
                "(e,s,k){{e.stopPropagation();{result}turn(({mode_arg})=>{{{params}{body}}})}}"
            ),
        )
    }
    // A shared row receives the site record, the instance key and the ordered
    // environment. The environment holds the values `kept` compares: current
    // dependencies followed by any lexical captures. These shapes capture no
    // lexical values beyond the key; a leaf supplies its dependencies on refresh.
    fn row_function(&self, body: &str) -> String {
        self.function(None, format!("(s,k,env){{{body}}}"))
    }
    pub fn row(&self, site: Site, row: String) -> Option<String> {
        let func = self.row_function(&format!("return {row}"));
        let at = site.level;
        let value = pick(!site.fast || at == 2, "shapeSlot(s[5])");
        let deps = format!("[{value}]");
        let call = if site.fast && at == 2 {
            let version = self.function(None, format!("(s){{return {deps}}}"));
            format!("leaf('n'+s[2],k,{version},{func},[s[5]],s,shapeEnv)")
        } else {
            format!("kept('n'+s[{at}],k,{deps},{func},s)")
        };
        if at > 0 {
            Some(call)
        } else if site.first {
            Some(format!("...shapeSites[{}].map(s=>{call})", site.group))
        } else {
            None
        }
    }
    pub fn text(&self, site: Site, dev: bool) -> String {
        let slot = "shapeSlot(s[5])";
        let value = choose(site.stringify, "String(env[0])", "env[0]");
        let count = if dev { "$work.bindings++;" } else { "" };
        let read = self.row_function(&format!("{count}return {value}"));
        format!("kept('binding:'+s[3],k,[{slot}],{read},s)")
    }
    pub fn data(&self) -> String {
        if self.groups.is_empty() {
            return String::new();
        }
        let data = crate::sanitize::escape_inline_script(&self.group_data());
        format!("<script type=\"application/json\">{data}</script>")
    }
    fn group_data(&self) -> String {
        serde_json::to_string(&self.groups).unwrap()
    }
    pub fn runtime(&self, plan: &Plan, slots: usize, inline: bool) -> String {
        if self.groups.is_empty() {
            return String::new();
        }
        // The page already declares one scalar per reached slot. The indexed read has
        // the same layout for every selection of sites over those declarations.
        let cases = (0..slots)
            .map(|i| format!("case {i}:return s{i};"))
            .collect::<String>();
        let mut js = if inline {
            format!(
                "const shapeSites={};",
                crate::sanitize::escape_inline_script(&self.group_data())
            )
        } else {
            "const shapeData=document.currentScript.previousElementSibling,shapeSites=JSON.parse(shapeData.textContent);shapeData.remove();".into()
        };
        let blocked = crate::control::Inert::for_plan(plan).blocks("this");
        js.push_str(&format!("function shapeSlot(i){{switch(i){{{cases}}}throw Error('Unknown shape slot; rebuild the page')}}function shapeDoor(e){{const row=this._row;if((this._k??this.dataset.k)!==row.key||this.disabled||{blocked})return 'Dropped';return row.action(e,row.site,row.instance)}}"));
        js.push_if(
            self.sites.values().any(|site| site.fast),
            "const shapeEnv=[];",
        );
        for ((_, body), i) in self.bodies.borrow().iter() {
            js.push_str(&format!("function shape{i}{body}"));
        }
        js
    }
    pub fn selected(&self) -> bool {
        !self.groups.is_empty()
    }
}

// Only iteration through the router's tabs and visit stacks supplies a visit key.
// A collection, including a collection nested directly in a routed document, keeps its row lowering.
fn in_list(plan: &Plan, parent: Option<NodesId>, arm: Option<ArmsId>) -> bool {
    let first = crate::mode::dom_parent(plan, parent, arm);
    if crate::mode::ancestry(plan, first).any(|id| plan.node(id).node_type == NodeType::List as u8)
    {
        return true;
    }
    let ancestry: Vec<_> = plan.arm_path(arm).map(|(_, id)| plan.region(id)).collect();
    let mut frames: Vec<Option<exact_plan::TypesId>> = Vec::new();
    for region in ancestry.into_iter().rev() {
        let mut item = None;
        if region.kind == exact_plan::RegionKind::Each {
            let Some(router) = plan.router else {
                return true;
            };
            let Some([load, operation]) = crate::plan::pair(plan, region.subject) else {
                return true;
            };
            let record = match load.op {
                Opcode::LoadSlot if load.args[0] == u64::from(router.0) => {
                    Some(plan.slot(router).ty)
                }
                Opcode::LoadItem => frames
                    .iter()
                    .rev()
                    .nth(load.args[0] as usize)
                    .copied()
                    .flatten(),
                _ => None,
            };
            if operation.op == Opcode::Field {
                item = record
                    .and_then(|ty| plan.type_(ty).fields.iter().nth(operation.args[0] as usize))
                    .map(|id| plan.field(id))
                    .filter(|field| matches!(plan.str(field.name), "tabs" | "stack"))
                    .and_then(|field| plan.type_(field.ty).elem);
            }
            if item.is_none()
                && !(load.op == Opcode::LoadSlot
                    && record.is_some()
                    && operation.op == Opcode::Call
                    && operation.args[0] == Stdlib::Stack as u64)
            {
                return true;
            }
        }
        frames.push(item);
    }
    false
}

/// Whether a shared function draws several sites, so that the caches pass the site and its inputs.
pub(crate) fn shared(plan: &Plan) -> bool {
    plan.facts.flat_view.get() || plan.facts.shapes.get().is_some_and(Shapes::selected)
}

#[cfg(test)]
#[path = "shapes_tests.rs"]
mod tests;
