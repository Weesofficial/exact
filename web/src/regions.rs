//! Cold scalar regions and route templates share the existing emitted session.
use crate::control_emission::{choose, pick};
use crate::events::Template;
use crate::{active, census::Census, plan::Plan, projection, resource};
use exact_core_engine::DevStyleSnapshot;
use exact_plan::{ArmsId, Code, Opcode, RegionKind, RegionsId, Stdlib, Value};
use std::collections::{BTreeMap, BTreeSet};
#[path = "region_cold.rs"]
mod cold;
pub(crate) use cold::{sri as sri_of, Map};
#[path = "region_drafts.rs"]
mod drafts;
#[path = "literal_regions.rs"]
pub(crate) mod literal;
#[path = "press_rows.rs"]
mod press;
#[path = "scalar_region.rs"]
mod scalar;
use press::PressRows;
mod data_arms;
pub(crate) use data_arms::RouteTargets;
mod data_library;
pub(crate) mod data_split;
mod eligibility;
mod loader;
mod name_guards;
#[cfg(test)]
pub(crate) use eligibility::REPEATED_MANIFEST;
use eligibility::*;
pub(crate) use eligibility::{
    admit_stack_entry, can_defer, changes_router, data_eligible, eligible, guarded_frames,
    own_selection, share_url, stack_views,
};
use loader::*;
use name_guards::*;
pub(crate) use name_guards::{
    every_page_lists, one_page, route_candidates, selection, unmatched_name_guard, NameGuards,
};

type Files = BTreeMap<String, Vec<u8>>;
pub(crate) struct Document {
    pub activation: std::ops::Range<usize>,
    pub shape_bytes: usize,
    pub cold: crate::control::ColdControls,
    pub rebind_controls: bool,
    pub stamp_keys: bool,
    /// The markup holds the first rows of a virtualized list.
    pub window_baked: bool,
    pub view: std::ops::Range<usize>,
    pub edits: Vec<Edit>,
    pub sites: BTreeMap<exact_plan::NodesId, bool>,
    pub covered: bool,
    pub pattern_shell: bool,
    pub deferred_href: bool,
    pub draft: Option<Draft>,
    /// The document was projected under its own route's arms only, so the split must
    /// replace its activation.
    pub own_selection: bool,
    /// The page links early control activation. The kernel adopting the live
    /// document leaves early mode as a cold session does: each queued control
    /// records its model, and nothing is delivered.
    pub early_controls: bool,
}

impl Document {
    pub(crate) fn remap_ranges(
        &mut self,
        map: impl Fn(usize) -> usize,
        mut expand: impl FnMut(&mut String),
    ) {
        self.view = map(self.view.start)..map(self.view.end);
        for edit in &mut self.edits {
            edit.range = map(edit.range.start)..map(edit.range.end);
            // Preserve the independent edit check across CSS expansion.
            expand(&mut edit.source);
            if let Change::Replace(body) = &mut edit.change {
                expand(body);
            }
        }
    }
}

pub(crate) struct Draft {
    name: String,
    arms: BTreeMap<u32, usize>,
    timers: Vec<usize>,
}

impl Draft {
    pub(crate) fn settled(plan: &Plan, runner: &DevStyleSnapshot) -> Result<Self, String> {
        let name = route_name(runner)?;
        let arms = selection(plan, runner);
        let mut selected = plan.selection();
        selected.facts.route_arms = Some(arms.clone());
        let timers = cold_timers(&selected, runner, true);
        Ok(Self { name, arms, timers })
    }
}

#[derive(Clone)]
pub(crate) struct Edit {
    range: std::ops::Range<usize>,
    source: String,
    change: Change,
}

#[derive(Clone)]
enum Change {
    Replace(String),
    RemoveCover,
    // The shared URL codec gets its name after the documents are emitted.
    RouteUrl,
}

impl Edit {
    fn new(start: usize, source: &str, change: Change) -> Self {
        Self {
            range: start..start + source.len(),
            source: source.into(),
            change,
        }
    }

    pub(crate) fn at(start: usize, source: &str, body: String) -> Self {
        Self::new(start, source, Change::Replace(body))
    }

    pub(crate) fn covering(start: usize, source: &str) -> Self {
        Self::new(start, source, Change::RemoveCover)
    }

    fn removes_cover(&self) -> bool {
        matches!(self.change, Change::RemoveCover)
    }

    pub(crate) fn route_url(start: usize) -> Self {
        Self::new(start, "", Change::RouteUrl)
    }

    pub(crate) fn template(
        start: usize,
        template: &str,
        source: &str,
        body: &str,
    ) -> Result<Self, String> {
        let mut matches = template.match_indices(source);
        let (offset, _) = matches
            .next()
            .filter(|_| matches.next().is_none())
            .ok_or_else(|| format!("Continuation template needs one {source:?} point"))?;
        Ok(Self::at(start + offset, source, body.into()))
    }

    pub(crate) fn shift(&mut self, start: usize, bytes: usize) {
        if self.range.start >= start {
            self.range.start += bytes;
            self.range.end += bytes;
        }
    }
}

#[derive(Default)]
struct Handoff<'a> {
    literal_build: bool,
    redirects: bool,
    timers: bool,
    covering: String,
    keep_covering: bool,
    route_url: &'a str,
    /// The route-to-template manifest, the module's first statement: the host reads it
    /// there and the continuation opens each later route's template by it.
    paths: &'a str,
}

fn continuation(
    script: &str,
    document: &Document,
    view: &str,
    handoff: Handoff<'_>,
    local: bool,
) -> Result<String, String> {
    let end = script
        .strip_suffix("})();</script>")
        .ok_or("Continuation activation end")?
        .len();
    let mut at = crate::expr::SCRIPT_START.len();
    if !script.starts_with(crate::expr::SCRIPT_START) {
        return Err("Continuation activation opening".into());
    }
    let mut edits = document
        .edits
        .iter()
        .filter(|edit| !edit.removes_cover() || !handoff.keep_covering)
        .collect::<Vec<_>>();
    let start = document
        .view
        .start
        .checked_sub("const view=".len())
        .ok_or("Continuation view start")?;
    let definition = script
        .get(start..document.view.end)
        .filter(|text| text.starts_with("const view="))
        .ok_or("Continuation view definition")?;
    let view = Edit::at(start, definition, view.into());
    edits.push(&view);
    // A control can enlarge the row writer after the transaction template is assembled.
    // Locate the patch in the final script, outside the authored view.
    let install = Edit::template(
        document.view.end,
        script
            .get(document.view.end..end)
            .ok_or("Continuation turn")?,
        "patch(r,prepared);",
        "if(traversing!=='install')patch(r,prepared);",
    )?;
    edits.push(&install);
    edits.sort_by_key(|edit| edit.range.start);
    let Handoff {
        literal_build,
        redirects,
        timers,
        covering,
        keep_covering: _,
        route_url,
        paths,
    } = handoff;
    let mut js = String::new();
    if !paths.is_empty() {
        js.push_str(&format!("const regionPaths={paths};"));
    }
    js.push_str("export default function({r,regionState,destination,regionInitial,regionFallback");
    js.push_str(if redirects { ",regionHints" } else { ",signal" });
    js.push_str(concat!(
        "}){",
        "let regionSetup=[];const regionListen=(target,...args)=>regionSetup?regionSetup.push(()=>target.addEventListener(...args)):target.addEventListener(...args),",
        "addEventListener=(...args)=>regionListen(window,...args);"
    ));
    for edit in edits {
        if script.get(edit.range.clone()) != Some(edit.source.as_str())
            || edit.range.start < at
            || edit.range.end > end
        {
            let point: String = edit.source.chars().take(64).collect();
            return Err(format!(
                "Continuation edit {point:?} is outside its emitted part at {}",
                edit.range.start
            ));
        }
        js.push_str(&script[at..edit.range.start]);
        js.push_str(match &edit.change {
            Change::Replace(body) => body,
            Change::RemoveCover => "",
            Change::RouteUrl => route_url,
        });
        at = edit.range.end;
    }
    js.push_str(&script[at..end]);
    js.push_if(redirects, include_str!("region-navigation.js"));
    js.push_str(concat!(
        "regionViews.set(routeTop()[1],regionFactory(regionInitial[1]));",
        "regionViews.set(routeURL(destination).row.name,regionFactory(regionInitial[0]));",
    ));
    js.push_str(choose(
        document.rebind_controls,
        "let source=view();",
        "const source=view();",
    ));
    if literal_build {
        js.push_str(literal::PREPARE_CONTINUATION);
        js.push_str("signal.throwIfAborted();");
    } else if redirects {
        js.push_str(concat!(
            "return async (signal,fetchCode)=>{const {apply}=await regionPrepare(destination,regionOwner(source),signal,fetchCode);",
            "signal.throwIfAborted();return ()=>{",
        ));
    } else {
        js.push_str("signal.throwIfAborted();");
    }
    js.push_str("regionState.retire?.();");
    js.push_if(
        timers,
        "if(regionState.clock){regionState.clock(T,clockKeys(),c.now());tick();}",
    );
    js.push_str(concat!(
        "const setup=regionSetup;regionSetup=null;for(const start of setup)start();",
        "published=nav;record=null;",
        "regionState.depart=null;",
        "patch(r,source);",
    ));
    js.push_if(document.early_controls, crate::control::COLD_MODELS);
    js.push_if(document.rebind_controls, "source=null;");
    js.push_if(!redirects, "return ()=>{");
    // The browser has committed the URL. Keep the source mounted until the entry accepts its stamp.
    js.push_str("traversing='install';try{");
    js.push_str(if literal_build {
        "paint();"
    } else if redirects {
        "turn(apply);"
    } else {
        "routeInput(destination,r.querySelector('[data-route-navigate]'));"
    });
    // A refused view keeps the committed address. Only a failed stamp restores the source entry.
    js.push_str("if(traversing==='stamp'&&verdict==='CommitRefused')return turn.error;");
    if !covering.is_empty() {
        js.push_str("if(verdict==='Accepted'&&regionState.needsCover)");
        js.push_str(&covering);
    }
    js.push_str(if redirects {
        "}finally{traversing=false;}};};}"
    } else {
        "}finally{traversing=false;}};}"
    });
    if local {
        crate::mutation::check_local_delivery(&js)?;
    }
    Ok(js)
}

pub(crate) fn samples<'a>(
    plan: &Plan,
    documents: &'a [(String, String)],
) -> Vec<Option<(&'a str, &'a str)>> {
    let fallback = plan.route_index().fallback();
    let mut samples = vec![None; plan.routes.len()];
    for (url, file) in documents {
        if let Some(route) = plan.route_pattern(url).or(fallback) {
            samples[route].get_or_insert((url.as_str(), file.as_str()));
        }
    }
    samples
}

pub(crate) fn manifest<K: AsRef<str>>(
    plan: &Plan,
    templates: &BTreeMap<K, String>,
    entries: impl serde::Serialize,
) -> serde_json::Value {
    let paths: BTreeMap<_, _> = templates
        .iter()
        .map(|(name, path)| (name.as_ref(), format!("/{path}")))
        .collect();
    let patterns: BTreeMap<_, _> = plan
        .routes
        .iter()
        .map(|row| (plan.str(row.name), plan.str(row.pattern)))
        .collect();
    serde_json::json!({"templates": paths, "patterns": patterns, "entries": entries})
}

/// Stores a chunk and returns its bare specifier, which only the document's import map
/// resolves: with no map, a held map or a refused one, its import fails before any fetch.
pub(crate) fn chunk(files: &mut Files, source: String) -> String {
    let path = format!("regions/{}.js", crate::chunk_api::digest(source.as_bytes()));
    files.insert(path.clone(), source.into_bytes());
    path
}

fn scalar_cold_script(
    plan: &Plan,
    timers: &[usize],
    document: &Document,
    press: bool,
    js: &str,
) -> cold::ColdScript {
    let entry = cold::cold_entry(press);
    let origin = crate::admission::clock::cold_origin(plan, timers);
    let recorder = document.cold.activation();
    let finish = pick(document.cold.actions(), "drain();");
    cold::ColdScript::inline(format!(
        "<script>(()=>{{const r=document.currentScript.parentElement,regionState={{slots:[]{entry}}};{origin}{recorder}{js}{finish}"
    ))
}

/// One cold document owns a region; the continuation owns navigation thereafter.
pub(crate) fn split(
    plan: &Plan,
    literal_build: bool,
    documents: &[(String, String)],
    links: &BTreeMap<String, Vec<String>>,
    scripts: &BTreeMap<String, Document>,
    files: &mut Files,
    census: &mut Census,
    import_map: &mut crate::chunk_api::ImportMap,
) -> Result<crate::native_route::SplitOutcome, String> {
    let url = census
        .shared_region_url
        .then(|| crate::routes::url_prelude(plan));
    let outcome = drafts::split_drafts(
        plan,
        literal_build,
        documents,
        links,
        scripts,
        files,
        census,
        import_map,
        url.as_deref(),
    )?;
    if let Some(url) = url {
        let replaced: BTreeSet<_> = outcome.scripted.iter().chain(&outcome.stripped).collect();
        for (file, document) in scripts.iter().filter(|(file, _)| !replaced.contains(file)) {
            if let Some(edit) = document
                .edits
                .iter()
                .find(|edit| matches!(edit.change, Change::RouteUrl))
            {
                let at = document.activation.start + edit.range.start;
                files
                    .get_mut(file)
                    .ok_or("Missing full document")?
                    .splice(at..at, url.bytes());
            }
        }
    }
    Ok(outcome)
}

pub(crate) fn record_policies(
    _plan: &Plan,
    census: &mut Census,
    split: &crate::native_route::SplitOutcome,
    files: &Files,
    import_map: &crate::chunk_api::ImportMap,
) -> Result<(), String> {
    if let Some(regions) = &mut census.regions {
        regions["policies"] = crate::chunk_api::policies(
            &split.scripted,
            files,
            import_map,
            split.verified_template_modules,
            false,
            false,
        )?;
        #[cfg(test)]
        {
            regions["publication_work"]["index_visits"] = _plan.facts.route_index_work.get().into();
        }
    }
    Ok(())
}

fn navigate_handlers<'a>(
    plan: &'a Plan<'_>,
) -> impl Iterator<Item = &'a exact_plan::HandlersRow> + 'a {
    plan.handlers
        .iter()
        .filter(|h| h.event == exact_plan::EventKind::Navigate)
}

pub(crate) fn forwards_link(plan: &Plan, handler: &exact_plan::HandlersRow) -> bool {
    crate::expr::navigation_hints(
        &Plan::new(plan),
        plan.action(handler.action).body,
        handler.args.len,
        &mut BTreeSet::new(),
    )
}

fn navigation(plan: &Plan, hints: &mut BTreeSet<String>) -> bool {
    let scope = Plan::new(plan);
    let mut redirects = false;
    for handler in navigate_handlers(plan) {
        let body = plan.action(handler.action).body;
        if exact_plan::bytecode::instructions(plan.code(body))
            .flatten()
            .any(|op| writes_router(plan, &op))
        {
            redirects |= !crate::expr::navigation_hints(&scope, body, handler.args.len, hints);
        }
    }
    redirects
}

pub(crate) fn redirects(plan: &Plan) -> bool {
    navigation(plan, &mut BTreeSet::new())
}

pub(crate) fn continues(plan: &Plan, runner: &DevStyleSnapshot) -> Result<bool, String> {
    let mut selected = plan.selection();
    selected.facts.route_arms = Some(selection(plan, runner));
    let timers = cold_timers(&selected, runner, false);
    let stack_views = stack_views(&selected);
    Ok(!stack_views.is_empty()
        || needs_router(&selected, &timers, &stack_views)
        || !scalar::script(&selected, runner, !timers.is_empty(), None, false, false)?
            .is_some_and(|js| js.is_empty()))
}

pub(crate) fn top(runner: &DevStyleSnapshot) -> Result<Value, String> {
    runner.route_top_value().ok_or_else(|| "region top".into())
}

fn inline(value: &Value) -> String {
    let mut json = String::new();
    exact_data_seam::encoding::value_json(value, &mut json);
    crate::sanitize::escape_inline_script(&json)
}

pub(crate) fn fixed_reads(plan: &Plan, runner: &DevStyleSnapshot) -> Result<String, String> {
    let ops = active::reached(plan);
    // A component can key a sheet by visit without reading the stack itself.
    let sheet = crate::routes::split::has_form_width(plan)
        && !crate::routes::split::top_only(plan)
        && plan.view_nodes().any(|(site, node)| {
            emitted_node(plan, &node) && crate::routes::split::owns_modal_presentation(plan, site)
        });
    let record = ops.record || sheet && crate::routes::expanded(plan);
    let stack = ops.stack || sheet && !record;
    if !(ops.tab || record || stack || ops.depth) {
        return if ops.top {
            fixed_entry(runner, None)
        } else {
            Ok(String::new())
        };
    }
    let tab = crate::routes::split::selected_tab(plan, runner).ok_or("Missing route stack")?;
    let mut js = String::new();
    if ops.depth {
        js.push_str(&format!("const visitCount={};", tab.stack.len()));
    }
    if record {
        js.push_str(&format!("const nav={};", inline(tab.router)));
        if stack || ops.top {
            js.push_str(&format!("nav.stack=nav[1][{}][1];", tab.index));
        }
    } else if stack || ops.tab {
        let mut fields = Vec::new();
        if ops.tab {
            fields.push(format!("0:{}", inline(tab.name)));
        }
        if stack || ops.top {
            fields.push(format!("stack:{}", inline(&Value::List(tab.stack.clone()))));
        }
        js.push_str(&format!("const nav={{{}}};", fields.join(",")));
    } else if ops.top {
        js.push_str(&fixed_entry(runner, None)?);
        return Ok(js);
    } else {
        js.push_str("let nav;");
    }
    js.push_if(ops.top, "const routeTop=()=>nav.stack.at(-1);");
    Ok(js)
}

fn fixed_entry(runner: &DevStyleSnapshot, opening: Option<String>) -> Result<String, String> {
    let entry = inline(&top(runner)?);
    let (opening, update) = match opening {
        Some(opening) => (opening, "routeEntry[2]=coldAddress.url;"),
        None => (String::new(), ""),
    };
    Ok(format!(
        "{opening}const routeEntry={entry};{update}const routeTop=()=>routeEntry;let nav;"
    ))
}

fn route_name(runner: &DevStyleSnapshot) -> Result<String, String> {
    let Value::Record(fields) = top(runner)? else {
        return Err("region entry".into());
    };
    fields
        .get(1)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "region name".into())
}

pub(crate) fn evaluate(
    _plan: &Plan,
    runner: &DevStyleSnapshot,
    code: Code,
) -> Result<Value, String> {
    runner
        .eval_root(code)
        .map_err(|e| format!("Region evaluation: {e}"))
}

// A pattern document knows its route name even when its parameters and query
// are supplied by the URL that opens it.
pub(crate) fn only_route_names(plan: &Plan, code: Code, router: u64) -> bool {
    let is_top = |op: exact_plan::bytecode::Instruction| {
        op.op == Opcode::Call && op.args[0] == Stdlib::Top as u64
    };
    let is_router =
        |op: exact_plan::bytecode::Instruction| op.op == Opcode::LoadSlot && op.args[0] == router;
    let is_name = |op: exact_plan::bytecode::Instruction| op.op == Opcode::Field && op.args[0] == 1;
    let instructions =
        |code| exact_plan::bytecode::instructions(plan.code(code)).map(Result::unwrap);
    let mut pending = vec![code];
    let mut seen = BTreeSet::new();
    while let Some(body) = pending.pop() {
        if !seen.insert((body.offset, body.len)) {
            continue;
        }
        let mut ops = instructions(body).peekable();
        while let Some(op) = ops.next() {
            if is_router(op) && !(ops.next().is_some_and(is_top) && ops.next().is_some_and(is_name))
            {
                return false;
            }
            if op.op == Opcode::LoadDerive {
                let body = plan.derives[op.args[0] as usize].body;
                let mut derive = instructions(body);
                let projects_name = ops.peek().copied().is_some_and(is_name)
                    && derive.next().is_some_and(is_router)
                    && derive.next().is_some_and(is_top)
                    && derive.next().is_some_and(|op| op.op == Opcode::Return);
                if !projects_name {
                    pending.push(body);
                }
            }
        }
    }
    true
}

fn cold_timers(plan: &Plan, runner: &DevStyleSnapshot, dynamic_url: bool) -> Vec<usize> {
    if plan.timers.is_empty() {
        return Vec::new();
    }
    let varying_url = dynamic_url || !plan.query_params.is_empty();
    #[cfg(test)]
    let entry = match top(runner).expect("A cold timer belongs to a route") {
        Value::Record(fields) => fields[2].as_str().expect("A route has a URL").to_owned(),
        _ => panic!("A cold timer belongs to a route entry"),
    };
    let mut waiting = plan
        .timers
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let reads = false_gate_slots(
                plan,
                runner,
                t.gate,
                varying_url,
                #[cfg(test)]
                &entry,
            );
            (i, reads)
        })
        .collect::<Vec<_>>();
    let mut writers = written_slots(&active::walk(
        plan,
        node_codes(plan, true, &BTreeSet::new()),
    ));
    let mut live = vec![false; waiting.len()];
    // Only a timer reached from a true or unknown gate can write a slot.
    loop {
        let before = waiting.len();
        waiting.retain(|(i, reads)| {
            if reads
                .as_ref()
                .is_some_and(|reads| reads.is_disjoint(&writers))
            {
                return true;
            }
            let action = plan.action(plan.timers[*i].action);
            writers.extend(active::access(plan, action.body, Opcode::StoreSlot));
            live[*i] = true;
            false
        });
        if waiting.len() == before {
            break;
        }
    }
    live.into_iter()
        .enumerate()
        .filter_map(|(i, enabled)| enabled.then_some(i))
        .collect()
}

fn written_slots(ops: &[exact_plan::bytecode::Instruction]) -> BTreeSet<u32> {
    ops.iter()
        .filter(|op| op.op == Opcode::StoreSlot)
        .map(|op| op.args[0] as u32)
        .collect()
}

fn false_gate_slots(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    gate: Code,
    varying_url: bool,
    #[cfg(test)] entry: &str,
) -> Option<BTreeSet<u32>> {
    #[cfg(test)]
    plan.facts.publication_work.record_timer_guard(entry);
    // Keep the router evaluation-cache probe active for linear-work verification tests.
    let _ = plan.evaluation_router().ok()?;
    false_reads(plan, runner, gate, varying_url)
}

fn false_reads(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    gate: Code,
    varying_url: bool,
) -> Option<BTreeSet<u32>> {
    let result = runner.eval_root_tracking(gate).ok()?;
    if result.value != Value::Bool(false) {
        return None;
    }
    let router = plan.router.map(|id| u64::from(id.0));
    let stable_route = !varying_url || router.is_some_and(|id| only_route_names(plan, gate, id));
    let mut reads = BTreeSet::new();
    let mut track = |id| {
        if Some(id) == router {
            return stable_route;
        }
        reads.insert(id as u32);
        true
    };
    // Follow the loads the VM actually took through the guard. Settled derives
    // supply their values as usual and contribute their transitive dependencies.
    let known = result.reads.iter().all(|&(op, id)| match op {
        Opcode::LoadSlot => track(id),
        Opcode::LoadDerive => active::walk(plan, vec![plan.derives[id as usize].body])
            .iter()
            .all(|op| match op.op {
                Opcode::LoadSlot => track(op.args[0]),
                Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound | Opcode::LoadParam => {
                    false
                }
                Opcode::Call => op.args[0] != Stdlib::PerformanceNow as u64,
                _ => true,
            }),
        _ => false,
    });
    known.then_some(reads)
}

fn pruned(plan: &Plan) -> bool {
    plan.facts.route_arms.is_some()
        || !plan.baked_arms().is_empty()
        || !crate::bindings::dead_length_arms(plan).is_empty()
}

fn selected_arm(plan: &Plan, id: ArmsId, region: RegionsId) -> bool {
    plan.baked_arm(id)
        && plan
            .route_arm(region.0)
            .is_none_or(|n| plan.region(region).arms.iter().nth(n) == Some(id))
}

// A definition and each slot fill have separate root arms. Follow calls from
// the document, then from each reached carrier, once per route selection.
fn excluded_def_arms(plan: &Plan) -> BTreeSet<ArmsId> {
    if plan.component_defs.is_empty() || !pruned(plan) {
        return BTreeSet::new();
    }
    let bodies = plan.component_defs.iter().map(|d| d.arm);
    let fills = plan.component_use_frames.iter().filter_map(|f| f.slot_arm);
    let mut calls: BTreeMap<_, Vec<_>> = bodies.chain(fills).map(|arm| (arm, Vec::new())).collect();
    let mut pending = Vec::new();
    let dead = crate::bindings::dead_length_arms(plan);
    let mut link = |site, target| {
        let mut root = None;
        for (arm, region) in plan.arm_path(plan.caller_arm(site)) {
            if dead.contains(&arm) || !selected_arm(plan, arm, region) {
                return;
            }
            root = Some(arm);
        }
        match root.and_then(|arm| calls.get_mut(&arm)) {
            Some(children) => children.push(target),
            None => pending.push(target),
        }
    };
    for site in &plan.component_uses {
        link(site, plan.component_def(site.def).arm);
    }
    for frame in &plan.component_use_frames {
        if let Some(arm) = frame.slot_arm {
            link(plan.component_use(frame.use_id), arm);
        }
    }
    while let Some(arm) = pending.pop() {
        if let Some(children) = calls.remove(&arm) {
            pending.extend(children);
        }
    }
    calls.into_keys().collect()
}

pub(crate) fn included(
    plan: &Plan,
    parent: Option<exact_plan::NodesId>,
    arm: Option<ArmsId>,
) -> bool {
    let excluded = plan
        .facts
        .excluded_def_arms
        .get_or_init(|| excluded_def_arms(plan));
    let visible = |arm| {
        plan.arm_path(arm)
            .all(|(id, region)| !excluded.contains(&id) && selected_arm(plan, id, region))
    };
    // A component use can also inherit its caller's arm.
    visible(arm)
        && parent.is_none_or(|id| {
            let outer = plan.node(id).arm;
            outer == arm || visible(outer)
        })
}

pub(crate) fn emitted_node(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    !pruned(plan)
        || included(plan, node.parent, node.arm) && !crate::bindings::dead_length_site(plan, node)
}

pub(crate) fn emitted_handlers<'a>(
    plan: &'a Plan<'_>,
) -> impl Iterator<Item = exact_plan::HandlersId> + 'a {
    let nodes = plan.nodes.iter().filter(|n| emitted_node(plan, n));
    nodes.flat_map(|n| n.handlers.iter())
}

fn handler_events<'a>(plan: &'a Plan<'_>) -> impl Iterator<Item = exact_plan::EventKind> + 'a {
    let cold = plan.facts.cold_region.is_some();
    emitted_handlers(plan)
        .map(|h| plan.handler(h).event)
        .filter(move |&e| !cold || e != exact_plan::EventKind::Navigate)
}
pub(crate) fn handlers(plan: &Plan) -> Vec<exact_plan::EventKind> {
    handler_events(plan).collect()
}
pub(crate) fn handler_count(plan: &Plan) -> usize {
    if !pruned(plan) {
        return plan.handlers.len();
    }
    *plan
        .facts
        .route_handlers
        .get_or_init(|| handler_events(plan).count())
}
pub(crate) fn codes(plan: &Plan) -> Vec<Code> {
    codes_for(plan, plan.facts.cold_region.is_some(), &BTreeSet::new())
}

pub(crate) fn codes_with_timer_actions(plan: &Plan) -> Vec<Code> {
    let mut bodies = codes(plan);
    bodies.extend(
        plan.timers
            .iter()
            .map(|timer| plan.action(timer.action).body),
    );
    bodies
}

fn codes_for(plan: &Plan, cold: bool, stack_views: &BTreeSet<usize>) -> Vec<Code> {
    let mut codes = node_codes(plan, cold, stack_views);
    if cold {
        codes.extend(plan.all_timer_codes());
    }
    codes
}

fn node_codes(plan: &Plan, cold: bool, stack_views: &BTreeSet<usize>) -> Vec<Code> {
    let mut codes = Vec::new();
    for n in plan
        .nodes
        .iter()
        .filter(|n| included(plan, n.parent, n.arm))
    {
        codes.extend(crate::plan::bindings(plan, &n).map(|b| b.expr));
        for h in n
            .handlers
            .iter()
            .map(|h| plan.handler(h))
            .filter(|h| !cold || h.event != exact_plan::EventKind::Navigate)
        {
            codes.extend(active::handler_codes(plan, &h));
        }
    }
    for (id, region) in plan.regions.iter().enumerate() {
        if included(plan, region.parent, region.arm) {
            if !stack_views.contains(&id)
                && !plan
                    .baked_arms()
                    .contains_key(&exact_plan::RegionsId(id as u32))
            {
                codes.push(region.subject);
            }
            codes.push(region.key);
        }
    }
    for (use_idx, u) in plan.component_uses.iter().enumerate() {
        if included(plan, u.parent, u.arm) {
            codes.extend(u.args.iter().map(|a| plan.arg(a).expr));
            if let Some(uf) = plan.use_frame(exact_plan::ComponentUsesId(use_idx as u32)) {
                for act_id in uf.action_args.iter() {
                    let ua = plan.component_use_action(act_id);
                    codes.push(plan.action(ua.target).body);
                    codes.extend(ua.curried.iter().map(|a| plan.arg(a).expr));
                }
            }
        }
    }
    codes
}

pub(crate) fn has_multi_route_guards(plan: &Plan) -> bool {
    let guards = name_guards(plan);
    guards.names.len() + guards.other.len() >= 2
}

pub(crate) fn route_guard_regions(plan: &Plan) -> Vec<u32> {
    let guards = name_guards(plan);
    guards
        .names
        .keys()
        .copied()
        .chain(guards.other.iter().copied())
        .collect()
}

#[cfg(test)]
#[path = "regions_continuation_tests.rs"]
mod continuation_tests;

#[cfg(test)]
#[path = "regions_tests.rs"]
mod tests;
