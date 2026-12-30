//! Top-level ES component factory emission for `component_defs`/`component_uses`
//! (`LLP 1243.002` D3).
//!
//! Each compiled-once `component_defs` entry lowers once to a sibling top-level factory
//! `function _c<def_id>(k,$p){...}` inside `ViewFunctions`, and each `component_uses` site
//! emits one compact call `..._c<def_id>(<use_key>,[arg0,arg1,...])` interleaved by `order`.
//!
//! - Appends the JSON step `["u",<use>]` to a qualified path, or `:u<use>` otherwise, matching
//!   `web/src/resource.rs` and `web/src/route-instances.js`.
//! - A repeated fill replaces the component step with its slot site. Its row keys stay in
//!   order and the last component step still names the caller.
//! - Supports dynamic numeric/length/px/color/text/prop bindings fed by component value props
//!   (`$p[idx]`) and def-local derives.

use crate::control::submit;
use crate::control_emission::{choose, pick};
use crate::events::Template;
use crate::{
    census::Census,
    expr::{self, Scope},
    plan::Plan,
    resource::quote,
    routes::InstanceSlots,
    visit_writes::finite_writes,
};
use exact_core_engine::style_snapshot::SsrOccurrence;
use exact_kernel_style::StyleId;
use exact_plan::{BindingsRow, ComponentUsesId, DerivesId, Opcode, TypeKind};

/// Below this size a page's view takes less time to emit than its workers take to start.
const MIN_NODES: usize = 200;

enum ParallelWork {
    Def(usize),
    Arm(exact_plan::ArmsId),
}

struct PreemitItem {
    facts: crate::plan::ViewWorkerDelta,
    view_fns: crate::shapes::ViewFunctions,
    mode_css: std::collections::BTreeMap<(String, usize), String>,
    ink_order: &'static str,
    list_windows: crate::list_window::Selection,
    root_height: bool,
    local_insets: u32,
    sides: crate::projection::styles::Sides,
    delta: crate::census::WorkerCensusDelta,
    arm_body: Option<String>,
}

/// The arms of a region that serial emission visits in place. A range prints its row another way.
fn plain_arms<'a>(
    plan: &'a Plan,
    region: usize,
    def_arms: &'a std::collections::HashSet<u32>,
) -> impl Iterator<Item = exact_plan::ArmsId> + 'a {
    let dead = crate::bindings::dead_length_arms(plan);
    let selected = plan.route_arm(region as u32);
    let range = crate::resource::range_rows::admits(plan, region);
    let arms = plan.regions[region].arms.iter().enumerate();
    arms.filter(move |&(n, arm)| {
        !range
            && !def_arms.contains(&arm.0)
            && plan.baked_arm(arm)
            && !dead.contains(&arm)
            && selected.is_none_or(|selected| selected == n)
    })
    .map(|(_, arm)| arm)
}

fn collect_parallel_arms(
    plan: &Plan,
    weights: &mut [u32],
    parent: Option<exact_plan::NodesId>,
    arm: Option<exact_plan::ArmsId>,
    def_arms: &std::collections::HashSet<u32>,
) -> u32 {
    let mut w = 0u32;
    let (nodes, regions, uses, _) = plan.children_all(parent, arm);
    w += (nodes.len() + uses.len()) as u32;
    for &nid in nodes {
        let node = plan.node(exact_plan::NodesId(nid as u32));
        w += collect_parallel_arms(
            plan,
            weights,
            Some(exact_plan::NodesId(nid as u32)),
            node.arm,
            def_arms,
        );
    }
    for &rid in regions {
        for a in plain_arms(plan, rid, def_arms) {
            let aw = collect_parallel_arms(plan, weights, None, Some(a), def_arms);
            weights[a.0 as usize] = aw;
            w += aw;
        }
    }
    w
}

#[allow(clippy::too_many_arguments)]
fn pick_disjoint_arms(
    plan: &Plan,
    weights: &[u32],
    parent: Option<exact_plan::NodesId>,
    arm: Option<exact_plan::ArmsId>,
    def_arms: &std::collections::HashSet<u32>,
    min_w: u32,
    max_w: u32,
    out: &mut Vec<(u32, exact_plan::ArmsId)>,
) {
    let (nodes, regions, _, _) = plan.children_all(parent, arm);
    for &nid in nodes {
        let node = plan.node(exact_plan::NodesId(nid as u32));
        pick_disjoint_arms(
            plan,
            weights,
            Some(exact_plan::NodesId(nid as u32)),
            node.arm,
            def_arms,
            min_w,
            max_w,
            out,
        );
    }
    for &rid in regions {
        for a in plain_arms(plan, rid, def_arms) {
            let aw = weights[a.0 as usize];
            if aw >= min_w && aw <= max_w {
                out.push((aw, a));
            } else if aw > max_w {
                pick_disjoint_arms(plan, weights, None, Some(a), def_arms, min_w, max_w, out);
            }
        }
    }
}

/// Pre-emit framed `component_defs` and large disjoint root view arms in parallel during `--dev` builds.
pub(crate) fn parallel_preemit_defs(
    plan: &Plan,
    scope: &Scope,
    census: &mut Census,
    split: bool,
    emit_body: fn(&Plan, exact_plan::ArmsId, &mut Census, &Scope, bool) -> Result<String, String>,
) -> Result<(), String> {
    let available = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    #[cfg(test)]
    let available = census
        .publication_work
        .available_threads
        .unwrap_or(available);
    let threads = census.jobs.workers(available);
    if threads <= 1 {
        return Ok(());
    }
    parallel_preemit_defs_impl(plan, scope, census, split, emit_body, threads, 8).map(|_| ())
}

fn parallel_preemit_defs_impl(
    plan: &Plan,
    scope: &Scope,
    census: &mut Census,
    split: bool,
    emit_body: fn(&Plan, exact_plan::ArmsId, &mut Census, &Scope, bool) -> Result<String, String>,
    threads: usize,
    min_work_items: usize,
) -> Result<usize, String> {
    if !census.shares_view()
        || plan.nodes.len() < MIN_NODES
        || !plan.facts.viewport_bake.is_empty()
        || plan.facts.cold_region.is_some()
        || (plan.facts.shapes.get()).is_some_and(crate::shapes::Shapes::selected)
        || plan.has_text_with_children()
    {
        return Ok(0);
    }

    let mut work: Vec<(usize, u32, ParallelWork)> = Vec::new();
    let def_arms: std::collections::HashSet<u32> =
        plan.component_defs.iter().map(|d| d.arm.0).collect();
    let mut weights = vec![0u32; plan.arms.len()];
    let mut all_defs = std::collections::BTreeSet::new();
    for (idx, d) in plan.component_defs.iter().enumerate() {
        let def_id = exact_plan::ComponentDefsId(idx as u32);
        // Serial emission reaches only the bodies that this page can show.
        if !plan.visit_timers(def_id) && crate::regions::included(plan, None, Some(d.arm)) {
            all_defs.insert(idx as u32);
            let weight = collect_parallel_arms(plan, &mut weights, None, Some(d.arm), &def_arms);
            work.push((work.len(), weight, ParallelWork::Def(idx)));
        }
    }
    let can_split_arms = !split
        && !census.literal_regions
        && !census.shared_region_url
        && !plan.facts.tx_split
        && !census.region_template;
    if can_split_arms {
        let total = collect_parallel_arms(plan, &mut weights, None, None, &def_arms);
        if total >= 200 {
            let max_w = (total / (threads as u32 * 3)).max(36);
            let min_w = 18u32;
            let mut picked = Vec::new();
            pick_disjoint_arms(
                plan,
                &weights,
                None,
                None,
                &def_arms,
                min_w,
                max_w,
                &mut picked,
            );
            for (w, a) in picked {
                work.push((work.len(), w, ParallelWork::Arm(a)));
            }
        }
    }
    if work.len() < min_work_items {
        return Ok(0);
    }
    let scope_shares_fns = scope.shares_fns;
    let scope_turns = scope.turns;
    let scope_flat = scope.flat;
    let scope_instances = scope.instances;
    let scope_qualified_keys = scope.qualified_keys;
    let scope_guarded_resource = scope.guarded_resource;
    let work_items = work.len();

    let make_census = census.view_worker();
    let active_threads = threads.min(work.len()).max(1);
    work.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut buckets: Vec<Vec<(usize, ParallelWork)>> =
        (0..active_threads).map(|_| Vec::new()).collect();
    let mut bucket_loads = vec![0u64; active_threads];
    for (order, w, item) in work {
        let best = bucket_loads
            .iter()
            .enumerate()
            .min_by_key(|&(_, load)| *load)
            .map(|(i, _)| i)
            .unwrap_or(0);
        bucket_loads[best] += u64::from(w.max(1));
        buckets[best].push((order, item));
    }

    type PreemitBatch = Vec<(usize, Option<exact_plan::ArmsId>, PreemitItem)>;
    let results: Vec<Result<PreemitBatch, String>> = std::thread::scope(|s| {
        let handles: Vec<_> = buckets
            .into_iter()
            .map(|items| {
                let all_defs = &all_defs;
                let (make_plan, make_census) = (plan.view_worker(), &make_census);
                std::thread::Builder::new()
                    .stack_size(16 * 1024 * 1024)
                    .spawn_scoped(s, move || -> Result<_, String> {
                        let local_plan = make_plan();
                        let mut local_census = make_census();
                        let initial_mixed = local_census.mixed;
                        let base_control_paint = local_census.control_paint.clone();
                        local_census.emitted_component_defs = all_defs.clone();
                        let mut out = Vec::with_capacity(items.len());
                        for (order, item) in items {
                            let (arm_id, arm_body) = match item {
                                ParallelWork::Def(idx) => {
                                    local_census.view_functions =
                                        crate::shapes::ViewFunctions::with_prefix(format!(
                                            "cd{idx}_"
                                        ));
                                    let mut base_scope = Scope::default();
                                    base_scope.shares_fns = scope_shares_fns;
                                    base_scope.turns = scope_turns;
                                    base_scope.flat = scope_flat;
                                    base_scope.instances = scope_instances;
                                    base_scope.qualified_keys = scope_qualified_keys;
                                    base_scope.guarded_resource = scope_guarded_resource;
                                    emit_def_factory(
                                        &local_plan,
                                        exact_plan::ComponentDefsId(idx as u32),
                                        &base_scope,
                                        &mut local_census,
                                        split,
                                        emit_body,
                                    )?;
                                    (None, None)
                                }
                                ParallelWork::Arm(arm_id) => {
                                    local_census.view_functions =
                                        crate::shapes::ViewFunctions::with_prefix(format!(
                                            "ca{}_",
                                            arm_id.0
                                        ));
                                    let mut arm_scope = Scope::at_arm(&local_plan, Some(arm_id));
                                    arm_scope.shares_fns = scope_shares_fns;
                                    arm_scope.turns = scope_turns;
                                    arm_scope.flat = scope_flat;
                                    arm_scope.instances = scope_instances;
                                    arm_scope.qualified_keys = scope_qualified_keys;
                                    arm_scope.guarded_resource = scope_guarded_resource;
                                    let body = emit_body(
                                        &local_plan,
                                        arm_id,
                                        &mut local_census,
                                        &arm_scope,
                                        split,
                                    )?;
                                    (Some(arm_id), Some(body))
                                }
                            };
                            let view_fns = std::mem::take(&mut local_census.view_functions);
                            let mode_css = std::mem::take(&mut local_census.mode_css);
                            let ink_order = std::mem::take(&mut local_census.ink_order);
                            let list_windows = std::mem::take(&mut local_census.list_windows);
                            let root_height = std::mem::take(&mut local_census.root_height);
                            let local_insets = std::mem::take(&mut local_census.local_insets);
                            let sides = std::mem::take(&mut local_census.sides);
                            let delta =
                                local_census.take_worker_delta(initial_mixed, &base_control_paint);
                            let facts = local_plan.facts.take_view_worker_delta();
                            out.push((
                                order,
                                arm_id,
                                PreemitItem {
                                    facts,
                                    view_fns,
                                    mode_css,
                                    ink_order,
                                    list_windows,
                                    root_height,
                                    local_insets,
                                    sides,
                                    delta,
                                    arm_body,
                                },
                            ));
                        }
                        Ok(out)
                    })
                    .expect("spawn view worker")
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("view worker panicked"))
            .collect()
    });
    drop(make_census);
    let mut produced: Vec<(usize, Option<exact_plan::ArmsId>, PreemitItem)> =
        Vec::with_capacity(work_items);
    for res in results {
        produced.extend(res?);
    }
    produced.sort_by_key(|(order, _, _)| *order);
    for (_, arm_id, item) in produced {
        plan.facts.merge_view_worker_delta(item.facts);
        census.view_functions.merge_from(item.view_fns);
        census.mode_css.extend(item.mode_css);
        if !item.ink_order.is_empty() {
            census.ink_order = item.ink_order;
        }
        census.list_windows.merge_from(&item.list_windows);
        census.root_height |= item.root_height;
        census.local_insets |= item.local_insets;
        census.sides |= item.sides;
        census.merge_worker(item.delta, 0);
        if let (Some(a), Some(body)) = (arm_id, item.arm_body) {
            census.preemitted_arms.insert(a, body);
        }
    }
    census.emitted_component_defs.extend(all_defs);
    Ok(work_items)
}

/// Format a text color that reads a component's string prop.
pub(crate) fn prop_tint(
    plan: &Plan,
    b: &BindingsRow,
    scope: &Scope,
    leaf: &mut impl FnMut(&exact_plan::Value) -> Result<String, String>,
) -> Result<Option<String>, String> {
    let Some((def, start, len, _)) = scope.component_def else {
        return Ok(None);
    };
    if b.id != StyleId::TextColor as u16 {
        return Ok(None);
    }
    let Some((Opcode::LoadDerive, prop)) = crate::bindings::stops::direct_read(plan, b.expr) else {
        return Ok(None);
    };
    if !(start..start + len).contains(&prop)
        || plan.type_(plan.derive(DerivesId(prop)).ty).kind != TypeKind::String
    {
        return Ok(None);
    }
    svg_tint_style(plan, def, prop - start, leaf)
}

/// Format each possible tint once. The caller still passes the original string
/// because other bindings in the same body can also read the prop.
fn svg_tint_style(
    plan: &Plan,
    def: u32,
    index: u32,
    leaf: &mut impl FnMut(&exact_plan::Value) -> Result<String, String>,
) -> Result<Option<String>, String> {
    let mut colors = std::collections::BTreeMap::new();
    for u in plan.component_uses.iter().filter(|u| u.def.0 == def) {
        let arg = u
            .args
            .iter()
            .nth(index as usize)
            .ok_or("missing tint argument")?;
        expr::finite(
            plan,
            plan.arg(arg).expr,
            &Scope::at_use(plan, u),
            &mut |v| {
                let key = quote(v.as_str().ok_or("expected a string tint")?);
                if let std::collections::btree_map::Entry::Vacant(entry) = colors.entry(key) {
                    entry.insert(leaf(v)?);
                }
                Ok(String::new())
            },
        )?;
    }
    Ok(match colors.len() {
        0 => None,
        1 => colors.into_values().next(),
        _ => {
            let entries =
                crate::resource::comma(colors.into_iter().map(|(k, css)| format!("{k}:{css}")));
            Some(format!("({{{entries}}}[$p[{index}]])"))
        }
    })
}

/// Whether the page keeps the reached slot `index` with its visit, and not with its instance.
fn kept_apart(plan: &Plan, index: usize) -> Result<bool, String> {
    let slots = InstanceSlots::select(plan, plan.facts.development, true)?;
    Ok(slots.kept_depth(index).is_some())
}

/// Whether a task needs a mount that ends with its component, since the visit keeps the state.
pub(crate) fn mounts_tasks(plan: &Plan, slots: &InstanceSlots) -> bool {
    plan.component_def_timers.iter().any(|row| {
        let mut own = plan.local_slots(plan.component_def(row.def).arm).iter();
        plan.visit_timers(row.def) || own.any(|slot| slots.kept_depth(slot.0).is_some())
    })
}

/// Each render of an instance registers its def's timers with the page clock
/// (`component_def_timers`, `clock-instances.js`): the clock reads each gate, key and
/// delay before the turn commits and arms the instance's row as it arms the root's.
fn def_timers(
    body: &str,
    plan: &Plan,
    def: exact_plan::ComponentDefsId,
    scope: &Scope,
    census: &mut Census,
) -> Result<String, String> {
    let Some((places, tasks)) = clock_tasks(plan, def, scope, census) else {
        return Ok(format!("return {body}"));
    };
    let &(owner, _) = plan
        .local_slots(plan.component_def(def).arm)
        .first()
        .ok_or("a def's timers need its local state")?;
    // The clock looks for an instance's row in its frame, and kept state is outside of it.
    let mount = if kept_apart(plan, owner)? {
        clock_mount(def)
    } else {
        format!("routeLocal({owner},k).identity")
    };
    // The body initializes local state, including initializers that read props.
    Ok(format!(
        "{places}const $view={body};const $o={mount};{tasks}return $view"
    ))
}

fn clock_mount(def: exact_plan::ComponentDefsId) -> String {
    format!("clockMount('t{}|'+k)", def.0)
}

/// Registers the tasks of a screen where its view is made, since they read what the screen reads.
fn screen_timers(
    plan: &Plan,
    def: exact_plan::ComponentDefsId,
    scope: &Scope,
    census: &mut Census,
) -> String {
    let (places, tasks) = clock_tasks(plan, def, scope, census).unwrap_or_default();
    let body = format!("{places}const $o={};{tasks}return []", clock_mount(def));
    if !scope.flat {
        return format!("...(()=>{{{body}}})()");
    }
    let env = crate::shapes::environment(plan, scope);
    let names = std::iter::once("k").chain(env.iter().map(String::as_str));
    let params = crate::resource::comma(names);
    let helper = census.view_functions.declare(&params, &body);
    format!("...{helper}({params})")
}

/// The code that holds the places of a def's tasks, and the code that registers them for `$o`.
fn clock_tasks(
    plan: &Plan,
    def: exact_plan::ComponentDefsId,
    scope: &Scope,
    census: &mut Census,
) -> Option<(String, String)> {
    let row = plan.component_def_timers.iter().find(|r| r.def == def)?;
    let mut out = String::new();
    let mut places = String::new();
    for index in row.timers.start..row.timers.start + row.timers.len {
        let t = &plan.timers[index as usize];
        let site = format!("def_timer:{index}");
        let mut action_scope = scope.clone();
        action_scope.ordered = true;
        action_scope.timer_clock = crate::admission::clock::reads(plan, plan.action(t.action).body);
        let sample =
            crate::admission::clock::action_sample(plan, action_scope.timer_clock, t.frame);
        let gate = if t.gated {
            census.expression(plan, t.gate, scope, &format!("{site}:gate"))
        } else {
            "true".into()
        };
        let key = if t.keyed {
            census.expression(plan, t.key, scope, &format!("{site}:key"))
        } else {
            "true".into()
        };
        let (interval, delay) = match plan.delay_for_timer(exact_plan::TimersId(index)) {
            _ if t.frame => ("Infinity".into(), "null".into()),
            Some(code) if t.interval_ms == 0 => {
                let delay = census.expression(plan, code, scope, &format!("{site}:delay"));
                let delay = if t.once {
                    delay
                } else {
                    format!("clockInterval({delay})")
                };
                ("0".into(), format!("()=>{delay}"))
            }
            _ => (t.interval_ms.to_string(), "null".into()),
        };
        let action = census.action_expression(plan, t.action, &action_scope, &site);
        let name = quote(&format!(
            "{}.{}",
            plan.component_name(def),
            plan.str(t.name)
        ));
        // A child in the body mounts after this instance. Hold its place in the order.
        places.push_if(
            plan.component_def_timers.len() > 1,
            &format!("clockDraft.has(k+':t{index}')||clockDraft.set(k+':t{index}');"),
        );
        out.push_str(&format!(
            "clockTask($o,k+':t{index}',{name},{interval},{},{},()=>({gate})?[{key}]:null,{delay},()=>{{{sample}{action}}});",
            !t.once && !t.frame,
            t.frame
        ));
    }
    Some((places, out))
}

/// Emit one curried action-prop callback for a `component_use_actions` row.
///
/// The callback runs inside the caller's existing `turn(...)` started by the child's event
/// handler (so nested turns are never opened) and receives any remaining parameters from
/// the child (`p<k>, ...`), then the event when a callback acts on it.
fn emit_action_prop_arg(
    plan: &Plan,
    act_id: exact_plan::ComponentUseActionsId,
    use_id: ComponentUsesId,
    index: usize,
    scope: &Scope,
    census: &mut Census,
) -> String {
    let ua = plan.component_use_action(act_id);
    let target = plan.action(ua.target);
    let site = format!("use_action:{}:{index}", use_id.0);
    let curried_count = ua.curried.len as usize;
    let total_params = target.params.len as usize;
    let remaining = total_params.saturating_sub(curried_count);
    let rem_params: Vec<String> = (0..remaining)
        .map(|i| format!("p{}", curried_count + i))
        .collect();
    // The handler that calls the prop refuses an event that cannot be acted on.
    let event = |action| crate::commands::callback_event(plan, action, None).unwrap_or_default();
    let acts = event(ua.target);
    // A key handler leaves the event to a prop that acts on it for some use. The callback of
    // another use stops the key, as the handler does by itself.
    let prop = plan
        .def_frame(plan.component_use(use_id).def)
        .map(|frame| exact_plan::ActionsId(frame.action_props.start + index as u32));
    let stops = acts.is_none() && prop.and_then(event).is_some();
    let event = acts.clone().or_else(|| stops.then(|| "e".to_owned()));
    let mut action_scope = scope.clone();
    action_scope.ordered = true;
    let (bindings, mut checks, end) =
        expr::action_arguments(plan, ua.target, ua.curried, |ci, code| {
            census.expression(plan, code, &action_scope, &format!("{site}:c{ci}"))
        });
    let forwarded = plan.component_action_prop(ua.target);
    let mut call_body = if let Some((_caller_def, caller_action_idx)) = forwarded {
        let mut passed = Vec::with_capacity(curried_count + remaining);
        for ci in 0..curried_count {
            passed.push(format!("p{ci}"));
        }
        passed.extend(rem_params.iter().cloned().chain(acts));
        format!("$f[{caller_action_idx}]({});", passed.join(","))
    } else {
        action_scope.callback_event = acts.is_some();
        census.action_expression(plan, ua.target, &action_scope, &site)
    };
    for (index, param) in target.params.iter().enumerate().skip(curried_count) {
        let place = finite_writes::Site::Passed(act_id.0, index);
        if let Some(check) = finite_writes::argument_check(plan, ua.target, param, place) {
            let name = quote(plan.str(plan.param(param).name));
            checks.push_str(&format!("{check}(p{index},{name});"));
        }
    }
    if stops {
        let targets = plan.action_targets(vec![ua.target]);
        let runs = |handler: exact_plan::HandlersId| {
            let heard = plan.action_targets(vec![plan.handler(handler).action]);
            targets.iter().any(|target| heard.contains(target))
        };
        // A focus event goes on to an element around this one that reads `within`, and a press
        // to each element around it.
        let mut handlers = (0..plan.handlers.len() as u32).map(exact_plan::HandlersId);
        let stop = if plan.focus_paths().iter().any(|id| runs(*id)) {
            "e?.key&&e.stopPropagation();"
        } else if handlers
            .any(|id| crate::events::stop(plan.handler(id).event).is_empty() && runs(id))
        {
            "/r(down|up)$/.test(e?.type)||e?.stopPropagation();"
        } else {
            "e?.stopPropagation();"
        };
        checks.insert_str(0, stop);
    }
    let params = crate::resource::comma(rem_params.into_iter().chain(event));
    let callback = |body: &str| format!("({params})=>{{{bindings}{checks}{body}{end}}}");
    let within = plan.event_field_read(ua.target, crate::events::WITHIN);
    if within.is_none()
        && scope.flat
        && !census.development
        && plan.facts.binding_graph.get()
        && curried_count == 0
        && crate::shapes::action_inputs(plan, scope, target, &callback(&call_body))
            .is_ok_and(|v| v.is_empty())
    {
        // A fresh closure would invalidate bindings even when the row has not changed.
        return census
            .view_functions
            .declare(&params, &format!("{checks}{call_body}"));
    }
    if forwarded.is_none() {
        let shared = census
            .view_functions
            .hoist_action(plan, &action_scope, ua.target, call_body);
        call_body = census.take(site, shared, String::new());
    }
    let callback = callback(&call_body);
    match within {
        Some(test) => format!("Object.assign({callback},{{within:{test}}})"),
        None => callback,
    }
}

/// The fill reads state in its caller. Replace the innermost use with the outlet so that
/// state lookup finds the caller and repeated outlets still have distinct keys.
pub(crate) fn fill_key(plan: &Plan, census: &mut Census, scope: &Scope, slot: usize) -> String {
    if !plan.keyed_fills().contains(&plan.component_slots[slot].def) {
        return String::new();
    }
    if !scope.qualified_keys {
        return format!("k+':s{slot}'");
    }
    let fill = census.view_functions.declare(
        "k,i",
        "const p=JSON.parse(k);p[p.findLastIndex(s=>s[0]==='u')]=['s',i];return JSON.stringify(p)",
    );
    format!("{fill}(k,{slot})")
}

pub(crate) fn qualified_path<'a>(
    plan: &Plan,
    steps: impl Iterator<Item = SsrOccurrence<'a>>,
) -> String {
    let path = crate::resource::comma(steps.filter_map(|step| qualified_step(plan, step)));
    crate::control_emission::optional(!path.is_empty(), || format!("[{path}]"))
}

/// Match the factory and `fill_key` when the document publishes qualified keys.
fn qualified_step(plan: &Plan, step: SsrOccurrence<'_>) -> Option<String> {
    match step {
        SsrOccurrence::Component(id) => Some(format!(r#"["u",{}]"#, id.0)),
        SsrOccurrence::Row(region, key, ordinal) => {
            let key = crate::resource::row_key(key);
            Some(serde_json::to_string(&(region.0, format!("{key}:{ordinal}"))).unwrap())
        }
        SsrOccurrence::Fill(slot, shown) => plan
            .keyed_fills()
            .contains(&plan.component_slot(slot).def)
            .then(|| {
                let outlet = format!(r#"["s",{}]"#, slot.0);
                let tail = shown
                    .into_iter()
                    .skip(1)
                    .filter_map(|s| qualified_step(plan, s));
                crate::resource::comma(std::iter::once(outlet).chain(tail))
            }),
    }
}

fn emit_def_factory(
    plan: &Plan,
    def_id: exact_plan::ComponentDefsId,
    scope: &Scope,
    census: &mut Census,
    split: bool,
    mut emit_body: impl FnMut(
        &Plan,
        exact_plan::ArmsId,
        &mut Census,
        &Scope,
        bool,
    ) -> Result<String, String>,
) -> Result<(), String> {
    let idx = def_id.0;
    let def = plan.component_def(def_id);
    let df = plan.def_frame(def_id);
    let has_props = !def.props.is_empty();
    let has_actions = df.is_some_and(|f| !f.action_props.is_empty());
    let has_slot = plan.component_slots.iter().any(|sl| sl.def == def_id);
    let carrier_region = plan.arm(def.arm).region.0;
    let mut def_scope = Scope::default();
    def_scope.shares_fns = scope.shares_fns;
    def_scope.turns = scope.turns;
    def_scope.flat = scope.flat;
    def_scope.instances = scope.instances || df.is_some_and(|f| f.slots.len > 0);
    def_scope.qualified_keys = scope.qualified_keys;
    def_scope.guarded_resource = scope.guarded_resource;
    def_scope.component_def = Some((idx, def.props.start, def.props.len, carrier_region));
    def_scope.component_def_has_actions = has_actions;
    def_scope.component_def_has_slot = has_slot;
    // Push the carrier region frame so `owner_frames` / `scope.owner()` finds `def.arm`.
    def_scope = def_scope.with(None, None, false).in_region(carrier_region);
    let body = emit_body(plan, def.arm, census, &def_scope, split)?;
    let body = def_timers(&body, plan, def_id, &def_scope, census)?;
    let mut params = String::from("k");
    params.push_if(has_props, ",$p");
    params.push_if(has_actions, ",$f");
    params.push_if(has_slot, ",$s");
    for role in submit::parameters(plan, idx) {
        params.push(',');
        params.push_str(role.parameter());
    }
    let factory = format!("_c{idx}");
    census
        .view_functions
        .declare_named(&factory, &params, &body);
    Ok(())
}

/// Emit one `component_uses` call site (`<= 96 B` for typical pure-display uses) with
/// JSON-structured occurrence keys when `scope.qualified_keys` is active.
pub(crate) fn emit_use_call(
    plan: &Plan,
    use_id: ComponentUsesId,
    scope: &Scope,
    census: &mut Census,
    split: bool,
    mut emit_body: impl FnMut(
        &Plan,
        exact_plan::ArmsId,
        &mut Census,
        &Scope,
        bool,
    ) -> Result<String, String>,
) -> Result<String, String> {
    let u = plan.component_use(use_id);
    if plan.visit_timers(u.def) {
        return Ok(screen_timers(plan, u.def, scope, census));
    }
    let def = plan.component_def(u.def);
    let df = plan.def_frame(u.def);
    let uf = plan.use_frame(use_id);
    let idx = u.def.0;
    let factory = format!("_c{idx}");
    let has_props = !def.props.is_empty();
    let has_actions = df.is_some_and(|f| !f.action_props.is_empty());
    let has_slot = plan.component_slots.iter().any(|sl| sl.def == u.def);
    // The declaration and every call use the same three optional arguments.
    if census.emitted_component_defs.insert(idx) {
        emit_def_factory(plan, u.def, scope, census, split, &mut emit_body)?;
    }
    let id = use_id.0;
    let key_expr = if !scope.qualified_keys {
        format!("k+':u{id}'")
    } else if !census.development
        && plan.router.is_none()
        && plan.caller_arm(u).is_none()
        && plan.keyed_fills().is_empty()
    {
        format!(r#"'[["u",{id}]]'"#)
    } else {
        crate::expr::Helper::UseKey.require(plan);
        format!("$uk(k,{id})")
    };
    let mut call_args = vec![key_expr];
    if has_props {
        let args = crate::resource::comma(u.args.iter().enumerate().map(|(i, arg)| {
            let site = format!("use:{}:{i}", use_id.0);
            let code = plan.arg(arg).expr;
            let mut value = census.expression(plan, code, scope, &site);
            // Without routes, the names of view functions are shorter.
            if !census.development && plan.router.is_none() {
                value = crate::expr::fns::unshared(plan, &value);
            }
            // A route template can travel without this view's declarations.
            if !census.development
                && plan.router.is_none()
                && value.starts_with(['"', '['])
                && exact_plan::bytecode::instructions(plan.code(code)).all(|i| {
                    i.is_ok_and(|i| {
                        matches!(
                            i.op,
                            Opcode::Str
                                | Opcode::Bool
                                | Opcode::Number
                                | Opcode::List
                                | Opcode::Return
                        )
                    })
                })
            {
                census.view_functions.literal(&value)
            } else {
                value
            }
        }));
        call_args.push(format!("[{args}]"));
    }
    if has_actions {
        let ids = uf.into_iter().flat_map(|f| f.action_args.iter());
        let actions = crate::resource::comma(
            ids.enumerate()
                .map(|(i, id)| emit_action_prop_arg(plan, id, use_id, i, scope, census)),
        );
        call_args.push(format!("[{actions}]"));
    }
    if has_slot {
        let slot_expr = match uf.and_then(|f| f.slot_arm) {
            Some(slot_arm) => {
                // Evaluate slot fill in the caller's lexical scope (preserving caller `$p`/`$a`/`$s`
                // and item bindings) and hoist to a top-level view function when `scope.flat` is
                // active so nested closures never accumulate across deep slot-wrapper chains.
                let slot_body = emit_body(plan, slot_arm, census, scope, split)?;
                let param = choose(plan.keyed_fills().contains(&u.def), "k", "()");
                if scope.flat {
                    let env = crate::shapes::environment(plan, scope);
                    let params = crate::resource::comma(
                        std::iter::once("k").chain(env.iter().map(String::as_str)),
                    );
                    let helper = census
                        .view_functions
                        .declare(&params, &format!("return {slot_body}"));
                    format!("{param}=>{helper}({params})")
                } else {
                    format!("{param}=>{slot_body}")
                }
            }
            None => "null".into(),
        };
        call_args.push(slot_expr);
    }
    for role in submit::parameters(plan, idx) {
        call_args.push(submit::argument(
            plan,
            use_id,
            role,
            census.fragment.as_deref(),
        ));
    }
    let call = format!("{factory}({})", call_args.join(","));
    if let Some(depth) = crate::routes::split::visit_depth(plan, u).filter(|_| split) {
        let visit = scope.row_item(plan, depth).ok_or("missing split visit")?;
        let pane = census.view_functions.declare(
            "id,rows",
            &format!(
                "const top=id===routeTop()[0];return rows.map(row=>({{...row,inert:!top,attrs:{{{}...row.attrs,'data-route-top':top,'data-exact-visit':id}}}}))",
                pick(crate::output::page_in_flow(plan), "style:'',")
            ),
        );
        return Ok(format!("...{pane}({visit}[0],{call})"));
    }
    Ok(format!("...{call}"))
}

#[cfg(test)]
#[path = "../tests/support/component_dom.rs"]
pub(crate) mod component_dom;
#[cfg(test)]
#[path = "component_factories_tests.rs"]
mod length_tests;

#[cfg(test)]
#[path = "component_factories_unit_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "component_factories_parallel_tests.rs"]
mod parallel_tests;
