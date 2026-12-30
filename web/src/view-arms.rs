//! Route, conditional and keyed arms share the lexical layout used by the view.
use crate::control_emission::{choose, optional};
use crate::{
    census::Census,
    expr::Scope,
    plan::Plan,
    shapes::{capture, environment},
};
use exact_plan::{ArmsId, RegionKind, RegionsId};

pub(super) fn initializers(
    plan: &Plan,
    owner: ArmsId,
    census: &mut Census,
    scope: &Scope,
) -> Vec<String> {
    let mut initializers = Vec::new();
    #[cfg(test)]
    crate::census::record_visit(&plan.facts.publication_work.arm_emissions);
    let locals = plan.local_slots(owner);
    if locals.is_empty() {
        return initializers;
    }
    if scope.instances
        || locals.iter().any(|&(_, id)| plan.delayed_slot(id as usize))
        || plan
            .component_def_frames
            .iter()
            .any(|df| df.slots.len > 0 && plan.component_def(df.def).arm == owner)
    {
        for &(i, id) in locals {
            let slot = &plan.slots[id as usize];
            let mutation = plan.conditional_mutations().get(&id);
            initializers.push(if let Some(&index) = mutation {
                if plan.mutation_status(index).is_some() {
                    let args = environment(plan, scope).join(",");
                    format!("routeLocal({i},k).args=[{args}]")
                } else {
                    format!("routeLocal({i},k).mutation={index}")
                }
            } else if plan.delayed_slot(id as usize) {
                let value = crate::list_maximum::admit(
                    plan,
                    slot.ty,
                    census.expression(plan, slot.init, scope, &format!("slot:{id}")),
                    plan.str(slot.name),
                );
                format!("routeLocal({i},k,()=>{value})")
            } else if plan.direct_local_defaults() {
                format!("routeLocal({i},k,()=>s{i})")
            } else {
                format!("routeLocal({i},k)")
            });
        }
    }
    initializers
}

// A sibling push replaces the tab's stack. A visit that reads no tab item
// can keep its descriptor and membership inputs on the same lexical values.
fn unused_tab(plan: &Plan, scope: &Scope, visit: RegionsId) -> bool {
    let Some(tab) = crate::route_scroll::entry_tabs(plan, visit).flatten() else {
        return false;
    };
    if !scope.only_item_frame(tab)
        || plan
            .facts
            .outer_item_reads
            .borrow()
            .contains_key(&(tab, visit))
    {
        return false;
    }
    // A surrounding declaration can read the tab from its own scope even
    // when the visit only reads the declaration's result.
    let inherited = |owner: Option<ArmsId>| {
        owner.is_some_and(|arm| scope.in_region_scope(plan.arm(arm).region))
    };
    !plan.slots.iter().any(|slot| inherited(slot.owner))
        && !plan.derives.iter().any(|derive| inherited(derive.owner))
}

fn group_field(plan: &Plan, scope: &Scope, row: RegionsId) -> Option<(u64, u64)> {
    use exact_plan::Opcode;
    let subject = plan.region(row).subject;
    let (base, offset) = match crate::plan::direct(plan, subject) {
        Some(op) if op.op == Opcode::LoadDerive => {
            let d = &plan.derives[op.args[0] as usize];
            (d.body, scope.owner(plan, d.owner).ok()?.shift())
        }
        _ => (subject, 0),
    };
    let [load, field] = crate::plan::pair(plan, base)?;
    if load.op != Opcode::LoadItem || field.op != Opcode::Field {
        return None;
    }
    Some((load.args[0] + u64::from(offset), field.args[0]))
}

fn group_depth(plan: &Plan, scope: &Scope, row: RegionsId) -> Option<u64> {
    use exact_plan::{Opcode, TypeKind};
    let reads = plan.facts.outer_item_reads.borrow();
    let used = |group, field| {
        reads
            .get(&(group, row))
            .is_some_and(|fields| fields.contains(&Some(field)))
    };
    if let Some((depth, field)) = group_field(plan, scope, row) {
        return (!used(scope.frame_region(depth)?, field)).then_some(depth);
    }

    // A separate loop can still capture large lists in its parent. Project
    // only if the row reads none of them, regardless of field order.
    let mut depth = 0;
    while plan.region(scope.frame_region(depth)?).kind == RegionKind::When {
        depth += 1;
    }
    let group = scope.frame_region(depth)?;
    let parent = plan.region(group);
    if parent.kind != RegionKind::Each {
        return None;
    }
    let load = crate::plan::direct(plan, parent.subject)?;
    let id = load.args[0] as usize;
    let ty = match load.op {
        Opcode::LoadDerive => plan.derives[id].ty,
        Opcode::LoadSlot => plan.slots[id].ty,
        _ => return None,
    };
    let item = plan.type_(plan.type_(ty).elem?);
    let mut has_list = false;
    for (i, field) in item.fields.iter().enumerate() {
        if plan.type_(plan.field(field).ty).kind == TypeKind::List {
            if used(group, i as u64) {
                return None;
            }
            has_list = true;
        }
    }
    has_list.then_some(depth)
}

// A key and body reading only a group label need not compare the entire
// list of siblings once per row. Project the group once, outside the loop.
fn group_inputs(plan: &Plan, scope: &Scope, row: RegionsId) -> Option<String> {
    let depth = group_depth(plan, scope, row)?;
    let group = scope.frame_region(depth)?;
    if plan.region(group).kind != RegionKind::Each
        || crate::route_scroll::visits(plan, row).is_some()
        || crate::route_scroll::router_tabs(plan, group)
        || crate::route_scroll::visits(plan, group).is_some()
        || plan.presenting_stack(group).is_some()
    {
        return None;
    }
    let value = match plan.facts.outer_item_reads.borrow().get(&(group, row)) {
        None => "undefined".into(),
        Some(fields) if fields.contains(&None) => return None,
        Some(fields) => {
            let used = fields
                .iter()
                .flatten()
                .map(|i| format!("j==={i}"))
                .collect::<Vec<_>>()
                .join("||");
            format!("v.map((x,j)=>{used}?x:undefined)")
        }
    };
    let at = scope.frame_offset(plan, depth);
    Some(format!(",items.map((v,i)=>i==={at}?{value}:v)"))
}

fn with_positions(subject: &str) -> String {
    format!("{subject}.map((v,i)=>[v,i])")
}

#[allow(clippy::too_many_arguments, reason = "Grouping adds a one-use type.")]
pub(super) fn emit(
    plan: &Plan,
    census: &mut Census,
    scope: &Scope,
    id: usize,
    kind: RegionKind,
    subject: &str,
    key: impl FnOnce(&Scope) -> Result<String, String>,
    item: &str,
    index: Option<&str>,
    arms: &[(Option<String>, Scope)],
    lazy: Option<crate::list_window::Window>,
) -> Result<String, String> {
    let joined = scope.uses_route_frames(plan);
    // Shared route modules and whole documents must agree on every sibling ID.
    let compact = !census.development && plan.router.is_none();
    let env = environment(plan, scope);
    let params: String = env.iter().map(|name| format!(",{name}")).collect();
    // A condition binds no row. Keep short branches in the caller unless the
    // loader can move views to route modules. Split panes use one document.
    let inline = kind == RegionKind::When
        && joined
        && !scope.root_text
        && !census.development
        && *plan.facts.inline_arms.get_or_init(|| {
            crate::routes::split::selected(plan) || !crate::regions::data_blockers(plan).is_empty()
        });
    let mut render = |expr: &Option<String>, arm: &Scope, args: &str| {
        let Some(expr) = expr else {
            return "[]".to_owned();
        };
        if expr == "[]" || (inline && crate::expr::fns::written_len(plan, expr) <= 128) {
            return expr.clone();
        }
        let names = environment(plan, arm);
        let mut params = vec!["k".to_owned()];
        params.extend(names);
        let name = census
            .view_functions
            .declare(&params.join(","), &format!("return {expr}"));
        format!("{name}(k{args})")
    };
    // The documents together determine the routes that can select this arm.
    let selects = |census: &mut Census, yes: &str| {
        if census.route_targets.contains(id) {
            if let Some((arm, _)) = yes.split_once('(') {
                census
                    .route_selectors
                    .insert((subject.into(), arm.into()), id);
            }
        }
    };
    let got = match (kind, arms) {
        (RegionKind::When, arms) => {
            let mut side = |index: usize| match arms.get(index) {
                Some((arm, scope)) => render(arm, scope, &params),
                None => "[]".into(),
            };
            if let Some(&branch) = plan.baked_arms().get(&RegionsId(id as u32)) {
                side(branch)
            } else {
                let (yes, no) = (side(0), side(1));
                if yes == "[]" && no == "[]" {
                    return Ok("...[]".into());
                }
                selects(census, &yes);
                format!("({subject}?{yes}:{no})")
            }
        }
        (RegionKind::Match, [(some, some_scope), (none, none_scope)]) => {
            let some_args = if joined {
                let position = choose(index.is_some(), ",undefined", "");
                format!(",[{item}{position},...items]")
            } else {
                format!("{params},{item}")
            };
            let some = render(some, some_scope, &some_args);
            let none = render(none, none_scope, &params);
            if some == "[]" && none == "[]" {
                return Ok("...[]".into());
            }
            let select = census.view_functions.declare(
                &format!("k{params},{item}"),
                &format!("return {item}===null?{none}:{some}"),
            );
            format!("{select}(k{params},{subject})")
        }
        (RegionKind::Each, [(arm, _)]) => {
            let item_scope = scope
                .with(Some(item.into()), index.map(str::to_owned), false)
                .in_region(id as u32);
            // In an indexed view each key would copy the parent array.
            let key_arguments = joined && index.is_some() && !census.development;
            let key_expr = if key_arguments {
                key(&item_scope.clone().key_arguments(plan, "a"))?
            } else {
                key(&item_scope)?
            };
            let row = RegionsId(id as u32);
            let parent = if joined && scope.instances && unused_tab(plan, scope, row) {
                // Only the tab index may still be read in this visit.
                choose(
                    index.is_some(),
                    ",items.map((v,i)=>i%2?v:undefined)",
                    ",[],",
                )
                .into()
            } else if joined && scope.flat && lazy.is_none() {
                group_inputs(plan, scope, row).unwrap_or_else(|| capture(plan, scope))
            } else {
                capture(plan, scope)
            };
            // After lowering the body and key we know which rows can move
            // without invalidating bindings that capture their frame.
            let omit_index = key_arguments
                && lazy.is_none()
                && !plan.facts.test_hooks
                && !plan.facts.index_reads.borrow().contains(&row);
            let index = index.filter(|_| !omit_index);
            let pattern = index.map_or_else(|| item.into(), |i| format!("[{item},{i}]"));
            let layout = match (joined, env.as_slice()) {
                (true, _) => ",a".into(),
                (false, []) => String::new(),
                (false, [one]) => format!(",{one}"),
                (false, many) => format!(",[{}]", many.join(",")),
            };
            let frames = optional(joined, || {
                // Keep the slot so references to outer rows retain their offsets.
                let position = index
                    .or(omit_index.then_some("0"))
                    .map_or_else(String::new, |i| format!(",{i}"));
                format!("const items=[{item}{position},...a];")
            });
            // Match the lowered expression so a guard or a projection on an
            // outer frame can never be dropped with the unused parameters.
            let simple = key_expr.strip_prefix(item).filter(|path| {
                path.is_empty()
                    || path
                        .strip_prefix('[')
                        .and_then(|s| s.strip_suffix(']'))
                        .is_some_and(|field| field.parse::<u32>().is_ok())
            });
            // A single list outside a component has no other key function to share.
            let share =
                compact && !joined && (scope.component_def.is_some() || multiple_lists(plan));
            let key = if share && index == Some(key_expr.as_str()) {
                census.view_functions.declare("v", "return v[1]")
            } else if let Some(path) = simple.filter(|_| share) {
                let value = choose(index.is_some(), "v[0]", "v");
                census
                    .view_functions
                    .declare("v", &format!("return {value}{path}"))
            } else {
                // Calls to a derived value can still pass the complete frame.
                let key_frames = choose(!key_arguments || key_expr.contains("items"), &frames, "");
                census.view_functions.declare(
                    &format!("{pattern},[k{layout}]"),
                    &format!("{key_frames}return {key_expr}"),
                )
            };
            let compared = plan.facts.compared_rows.borrow();
            let instance = if scope.qualified_keys {
                if compared.contains_key(&id) {
                    // A root item supplies the complete key. Its numeric spelling
                    // and occurrence count need no further JSON escaping.
                    format!(
                        r#"typeof {item}==='number'?'[[{id},"'+key+'"]]':JSON.stringify([[{id},key]])"#
                    )
                } else if compact && scope.component_def.is_some() {
                    format!("parentKey.slice(0,-1)+',[{id},'+JSON.stringify(key)+']]'")
                } else if compact
                    && (plan.facts.release_single_session || !plan.component_uses.is_empty())
                    && plan.keyed_fills().is_empty()
                    && !plan
                        .lexical_arms(plan.regions[id].arm)
                        .into_iter()
                        .any(|(_, region)| plan.region(region).kind == RegionKind::Each)
                {
                    format!("'[[{id},'+JSON.stringify(key)+']]'")
                } else if plan.facts.tx_split || plan.facts.release_single_session {
                    format!(
                        "(parentKey?parentKey.slice(0,-1)+',':'[')+'[{id},'+JSON.stringify(key)+']]'"
                    )
                } else {
                    format!("JSON.stringify([...JSON.parse(parentKey||'[]'),[{id},key]])")
                }
            } else {
                format!("'r{id}:'+key")
            };
            let parent_key = choose(
                joined && plan.facts.parent_keys.borrow().contains(&row),
                "items.parentKey=parentKey;",
                "",
            );
            let arm = arm.as_deref().unwrap_or("[]");
            let mut row_function = |value: &str| {
                census.view_functions.declare(
                    &format!("{pattern},key,[parentKey{layout}]"),
                    &format!("const k={instance};{frames}{parent_key}return {value}"),
                )
            };
            let row = row_function(arm);
            if let Some(window) = lazy {
                census.list_windows.include_lazy(window);
                // A row out of view keeps its height without a new drawing while these stay the same.
                let inputs = if window.row_content() {
                    let (_, row_scope) = &arms[0];
                    let deps = plan
                        .facts
                        .binding_graph
                        .get()
                        .then(|| crate::bindings::row_plan(plan, window.row_root, row_scope))
                        .transpose()?;
                    match deps {
                        Some(row) => {
                            let values = crate::shapes::inputs(plan, row_scope, row.deps);
                            let name = row_function(&values);
                            format!(",{name}")
                        }
                        None => ",null".into(),
                    }
                } else {
                    String::new()
                };
                let labelled = match window.section_gap {
                    Some(gap) => {
                        let shown = gap.labelled(plan, &item_scope)?;
                        let name = census.view_functions.declare(
                            &format!("{pattern},[k{layout}]"),
                            &format!("{frames}return {shown}"),
                        );
                        format!(",{name}")
                    }
                    None => String::new(),
                };
                return Ok(format!(
                    "windowEach({subject},{key},{row},[k{parent}],'n{}',{id},{}{inputs}{labelled})",
                    window.row_root,
                    usize::from(window.item_only_key)
                ));
            }
            let mut list_expr = match index {
                Some(_) => with_positions(subject),
                None => subject.to_owned(),
            };
            if census.data_regions {
                if let Some(gate) = crate::regions::data_split::tab_panel_active_expr(
                    plan,
                    RegionsId(id as u32),
                    scope,
                ) {
                    list_expr = format!("(({gate})?{list_expr}:[])");
                }
            }
            if let Some(slots) = compared.get(&id) {
                let selectors = crate::resource::comma(slots.iter().map(|s| format!("s{s}")));
                let source = super::range_rows::filter_source(plan, id)
                    .filter(|id| plan.facts.derive_functions.borrow().contains_key(id))
                    .map(|id| {
                        plan.facts.filtered_rows.set(true);
                        format!(",deriveCache.get('{id}|')?.value")
                    })
                    .unwrap_or_default();
                format!(
                    "viewportEach({id},[{selectors}],{list_expr},{key},{row},[k{parent}]{source})"
                )
            } else {
                format!("each({list_expr},{key},{row},[k{parent}])")
            }
        }
        _ => return Err("resource region beyond keyed each and option match".into()),
    };
    Ok(format!("...{got}"))
}

fn multiple_lists(plan: &Plan) -> bool {
    *plan.facts.multiple_lists.get_or_init(|| {
        plan.regions
            .iter()
            .filter(|r| r.kind == RegionKind::Each)
            .nth(1)
            .is_some()
    })
}

pub(crate) fn repeat_keys_qualified(plan: &Plan, instances: bool, census: &Census) -> bool {
    // A path captured before the first link must also identify the row in its route template.
    if plan.facts.variable_address
        || plan.facts.tx_split && crate::url_inputs::needed(plan)
        || plan.facts.cold_region.is_some()
        || census.region_template && !plan.facts.tx_split
        || census.session_selection && !plan.component_uses.is_empty()
        || crate::control::submit::repeated(plan)
    {
        return true;
    }
    let joined = crate::routes::joined(plan);
    if joined && !crate::expr::indexed(plan) {
        instances
    } else {
        crate::bindings::scoped(plan)
            || plan.component_def_frames.iter().any(|df| df.slots.len > 0)
            || plan
                .slots
                .iter()
                .enumerate()
                .any(|(id, s)| s.owner.is_some() && (joined || plan.delayed_slot(id)))
            // Each copy of repeated children finds the state around them by its key.
            || plan.keyed_fill_arms().any(|arm| plan.slots.iter().any(|s| s.owner == Some(arm)))
    }
}

pub(super) fn regions(
    view: super::View<'_>,
    census: &mut Census,
    lazy_window: Option<crate::list_window::Window>,
    rows: &mut super::Rows,
) -> super::Checked<Option<String>> {
    use super::{key_expr, range_rows};
    let super::View {
        plan,
        parent,
        arm,
        scope,
        split,
    } = view;
    // A sparse selection visits only the route guards its own route can emit here.
    let candidates = census
        .shared_region_url
        .then(|| crate::regions::route_candidates(plan, parent, arm))
        .flatten();
    let regions: Box<dyn Iterator<Item = (usize, &exact_plan::RegionsRow)>> = match &candidates {
        Some(ids) => Box::new(ids.iter().map(|&id| (id, &plan.regions[id]))),
        None => Box::new(plan.regions_at(parent, arm)),
    };
    for (id, region) in regions {
        #[cfg(test)]
        {
            let count = &plan.facts.publication_work.route_candidates;
            count.set(count.get() + 1);
        }
        let selected = plan.route_arm(id as u32);
        // A selected route's empty arms add no rows. Their guards are pure
        // route-name reads, so other routes add no code to this view.
        if (census.shared_region_url || plan.facts.tx_split || census.region_template)
            && selected.is_some_and(|index| {
                region
                    .arms
                    .iter()
                    .nth(index)
                    .is_none_or(|arm| plan.empty_arm(arm))
            })
        {
            continue;
        }

        let baked_row = crate::markup::row::subject(census, id as u32);
        let reader = baked_row.is_some();
        let page = lazy_window
            .filter(|window| !reader && window.item_only_key)
            .and_then(|_| crate::derive::page_view(plan, region.subject));
        let subject = if let Some(subject) = baked_row {
            subject
        } else if let Some(ref view) = page {
            census.list_windows.page_items_indexed = Some(crate::expr::indexed(plan));
            view.clone()
        } else {
            match plan.baked_arms().get(&exact_plan::RegionsId(id as u32)) {
                Some(&branch) => {
                    let Some(arm) = region.arms.iter().nth(branch) else {
                        continue;
                    };
                    if plan.empty_arm(arm) {
                        continue;
                    }
                    (branch == 0).to_string()
                }
                None => census.expression(plan, region.subject, scope, &format!("region:{id}")),
            }
        };
        let joined = scope.uses_route_frames(plan);
        let v = scope.next(joined);
        let index = crate::expr::indexed(plan).then(|| format!("x{}", v.trim_start_matches('v')));
        let indexed = joined && index.is_some();
        let key = |scope: &Scope| {
            if reader {
                Ok(format!("{v}[0]"))
            } else {
                key_expr(plan, region.key, scope)
            }
        };
        // An ordinary flat list can defer pairing until its key and body are known.
        let pair_now = !scope.flat || lazy_window.is_some();
        let (subject, row) = match &index {
            Some(x) if pair_now && region.kind == RegionKind::Each && page.is_none() => {
                (with_positions(&subject), format!("[{v},{x}]"))
            }
            _ => (subject, v.clone()),
        };
        if scope.flat
            && (joined || range_rows::viewport_text(plan, id))
            && scope.qualified_keys
            && !split
            && !reader
            && !indexed
        {
            match range_rows::emit(plan, census, scope, id, &subject)? {
                Some(range_rows::Output::Children(value)) => return Ok(Some(value)),
                Some(range_rows::Output::Entry(value)) => {
                    rows.push((region.order, value));
                    continue;
                }
                None => {}
            }
        }
        let inputs = crate::viewport_list::inputs(plan, id, scope)?;
        let mut arms = Vec::with_capacity(region.arms.len as usize);
        for (n, a) in region.arms.iter().enumerate() {
            let skipped = !plan.baked_arm(a)
                || crate::bindings::dead_length_arms(plan).contains(&a)
                || selected.is_some_and(|selected| selected != n)
                || census.literal_regions && plan.empty_arm(a);
            // Store the scope with its arm before descending into its children.
            let arm = || {
                if skipped {
                    let empty = (!census.literal_regions).then(|| "[]".to_owned());
                    return (empty, scope.clone());
                }
                (None, scope.clone().in_arm(plan, a))
            };
            let (body, inner) = arms.push_mut(arm());
            if !skipped {
                if scope.flat && !plan.facts.development && scope.uses_route_frames(plan) {
                    inner.enclosing_list = inputs.clone();
                    // The list has already compared these inputs. Rows add their
                    // own item, except when they omit part of the outer frame.
                    let row = RegionsId(id as u32);
                    if inputs.is_some()
                        && !(scope.instances && unused_tab(plan, scope, row))
                        && group_inputs(plan, scope, row).is_none()
                    {
                        inner.enclosing_kept = inputs.clone();
                    }
                }
                *body = Some(match census.preemitted_arms.remove(&a) {
                    Some(pre) => pre,
                    None => super::nested(plan, None, Some(a), census, inner, split)?,
                });
            }
        }
        if census.literal_regions && arms.iter().all(|(arm, _)| arm.is_none()) {
            continue;
        }
        let value = if scope.flat {
            emit(
                plan,
                census,
                scope,
                id,
                region.kind,
                &subject,
                key,
                &v,
                index.as_deref(),
                &arms,
                lazy_window.filter(|_| region.kind == RegionKind::Each),
            )?
        } else {
            // The inline formatter needs its temporaries only after every arm returns.
            let inline = || -> super::Checked<String> {
                let arms = arms
                    .into_iter()
                    .map(|(body, _)| body.unwrap_or_else(|| "[]".into()))
                    .collect::<Vec<_>>();
                let key = || key(&scope.with(Some(v.clone()), index.clone(), false));
                Ok(match (region.kind, arms.as_slice()) {
                    (RegionKind::When, arms) => {
                        let side = |index: usize| arms.get(index).map_or("[]", String::as_str);
                        match plan.baked_arms().get(&RegionsId(id as u32)) {
                            Some(&branch) => format!("...{}", side(branch)),
                            None => format!("...({subject}?{}:{})", side(0), side(1)),
                        }
                    }
                    (RegionKind::Each, [a]) => {
                        let (names, values) = if indexed {
                            ("items", "[v,x,...items]")
                        } else if joined {
                            ("items", "[v,...items]")
                        } else {
                            ("", "")
                        };
                        let (open, close) = if joined {
                            (format!("(({names})=>"), format!(")({values})"))
                        } else {
                            (String::new(), String::new())
                        };
                        let param = if index.is_some() {
                            format!("({row})")
                        } else {
                            row.clone()
                        };
                        let key = format!("{param}=>{open}{}{close}", key()?);
                        if scope.qualified_keys {
                            let comma = choose(joined, ",", "");
                            let instance = if multiple_lists(plan) {
                                let extend = census.view_functions.declare(
                                    "p,r,k",
                                    "return JSON.stringify([...JSON.parse(p||'[]'),[r,k]])",
                                );
                                format!("{extend}(parentKey,{id},key)")
                            } else {
                                format!("JSON.stringify([...JSON.parse(parentKey||'[]'),[{id},key]])")
                            };
                            format!(
                                "...each({subject},{key},({row},key)=>(({names}{comma}parentKey)=>{{const k={instance};return {a}}})({values}{comma}k))"
                            )
                        } else if plan.facts.each_prefix.get() {
                            let prefix = if crate::viewport_list::nested_each(plan, id) {
                                "k+':'".into()
                            } else {
                                format!("'r{id}:'")
                            };
                            format!("...each({prefix},{subject},{key},({row},k)=>{open}{a}{close})")
                        } else {
                            format!("...each({subject},{key},({row},key)=>{open}{{const k='r{id}:'+key;return {a}}}{close})")
                        }
                    }
                    (RegionKind::Match, [a, b]) if indexed => format!(
                        "...(({v})=>{v}===null?{b}:((items)=>{a})([{v},undefined,...items]))({subject})"
                    ),
                    (RegionKind::Match, [a, b]) => format!("...(({v})=>{v}===null?{b}:{a})({subject})"),
                    _ => return Err("resource region beyond keyed each and option match".into()),
                })
            };
            inline()?
        };
        if region.kind == RegionKind::Each
            && lazy_window.is_none()
            && !crate::viewport_list::retained(plan, id)
        {
            plan.facts.view_each.set(true);
        }
        rows.push((
            region.order,
            crate::viewport_list::region(plan, id, scope, value, census, inputs)?,
        ));
    }
    Ok(None)
}
