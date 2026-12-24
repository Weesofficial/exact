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
    use super::sources;
    let mut initializers = Vec::new();
    #[cfg(test)]
    crate::census::record_visit(&plan.facts.publication_work.arm_emissions);
    let locals = plan.local_slots(owner);
    if locals.is_empty() {
        return initializers;
    }
    if scope.instances
        || locals
            .iter()
            .any(|&(_, id)| sources::delayed(plan, &plan.slots[id as usize]))
        || plan
            .component_def_frames
            .iter()
            .any(|df| df.slots.len > 0 && plan.component_def(df.def).arm == owner)
    {
        for &(i, id) in locals {
            let slot = &plan.slots[id as usize];
            initializers.push(if sources::delayed(plan, slot) {
                let value = crate::list_maximum::admit(
                    plan,
                    slot.ty,
                    census.expression(plan, slot.init, scope, &format!("slot:{id}")),
                    plan.str(slot.name),
                );
                format!("routeLocal({i},k,()=>{value})")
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
    if !scope.only_item_frame(tab) || plan.facts.outer_item_reads.borrow().contains(&(tab, visit)) {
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
    let env = environment(plan, scope);
    let params: String = env.iter().map(|name| format!(",{name}")).collect();
    let frame = |value: &str, row_index: &str| {
        if joined {
            let indices = index.map_or_else(String::new, |_| format!(",[{row_index},...indices]"));
            format!(",[{value},...items]{indices}")
        } else {
            params.clone()
        }
    };
    let mut render = |expr: &Option<String>, arm: &Scope, args: &str| {
        let Some(expr) = expr else {
            return "[]".to_owned();
        };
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
        (RegionKind::When, [(yes, yes_scope)]) => {
            let yes = render(yes, yes_scope, &frame("undefined", "undefined"));
            selects(census, &yes);
            format!("({subject}?{yes}:[])")
        }
        (RegionKind::When, [(yes, yes_scope), (no, no_scope)]) => {
            let args = frame("undefined", "undefined");
            let yes = render(yes, yes_scope, &args);
            let no = render(no, no_scope, &args);
            selects(census, &yes);
            format!("({subject}?{yes}:{no})")
        }
        (RegionKind::Match, [(some, some_scope), (none, none_scope)]) => {
            let some_args = if joined {
                frame(item, "undefined")
            } else {
                format!("{params},{item}")
            };
            let none_args = frame("undefined", "undefined");
            let some = render(some, some_scope, &some_args);
            let none = render(none, none_scope, &none_args);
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
            let key_expr = key(&item_scope)?;
            let parent =
                if joined && scope.instances && unused_tab(plan, scope, RegionsId(id as u32)) {
                    choose(index.is_some(), ",[[],indices]", ",[],").into()
                } else {
                    capture(plan, scope)
                };
            let pattern = index.map_or_else(|| item.into(), |i| format!("[{item},{i}]"));
            let layout = match (joined, env.as_slice()) {
                (true, [_, _]) => ",[a,b]".into(),
                (true, _) => ",a".into(),
                (false, []) => String::new(),
                (false, [one]) => format!(",{one}"),
                (false, many) => format!(",[{}]", many.join(",")),
            };
            let frames = optional(joined, || {
                let indices = index.map_or_else(String::new, |i| format!(",indices=[{i},...b]"));
                format!("const items=[{item},...a]{indices};")
            });
            let key = census.view_functions.declare(
                &format!("{pattern},[k{layout}]"),
                &format!("{frames}return {key_expr}"),
            );
            let compared = plan.facts.compared_rows.borrow();
            let instance = if scope.qualified_keys {
                if compared.contains_key(&id) {
                    // A root item supplies the complete key. Its numeric spelling
                    // and occurrence count need no further JSON escaping.
                    format!(
                        r#"typeof {item}==='number'?'[[{id},"'+key+'"]]':JSON.stringify([[{id},key]])"#
                    )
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
            let arm = arm.as_deref().unwrap_or("[]");
            let row = census.view_functions.declare(
                &format!("{pattern},key,[parentKey{layout}]"),
                &format!("const k={instance};{frames}return {arm}"),
            );
            if let Some(window) = lazy {
                census.list_windows.include_lazy(window);
                return Ok(format!(
                    "windowEach({subject},{key},{row},[k{parent}],'n{}',{id},{})",
                    window.row_root,
                    usize::from(window.item_only_key)
                ));
            }
            let list_expr = if census.data_regions {
                if let Some(gate) = crate::regions::data_split::tab_panel_active_expr(
                    plan,
                    RegionsId(id as u32),
                    scope,
                    joined,
                ) {
                    format!("(({gate})?{subject}:[])")
                } else {
                    subject.to_owned()
                }
            } else {
                subject.to_owned()
            };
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

pub(crate) fn repeat_keys_qualified(plan: &Plan, instances: bool, session_selection: bool) -> bool {
    if plan.facts.variable_address
        || plan.facts.cold_region.is_some() && crate::list_window::needs_cold_keys(plan)
        || session_selection && !plan.component_uses.is_empty()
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
                .any(|s| s.owner.is_some() && (joined || super::sources::delayed(plan, s)))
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
        let (subject, row) = match &index {
            Some(x) if region.kind == RegionKind::Each && page.is_none() => {
                (format!("{subject}.map((v,i)=>[v,i])"), format!("[{v},{x}]"))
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
                *body = Some(super::nested(plan, None, Some(a), census, inner, split)?);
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
                    (RegionKind::When, [a]) if indexed => format!(
                        "...({subject}?((items,indices)=>{a})([undefined,...items],[undefined,...indices]):[])"
                    ),
                    (RegionKind::When, [a]) if joined => {
                        format!("...({subject}?((items)=>{a})([undefined,...items]):[])")
                    }
                    (RegionKind::When, [a]) => format!("...({subject}?{a}:[])"),
                    (RegionKind::When, [a, b]) if indexed => format!(
                        "...({subject}?((items,indices)=>{a})([undefined,...items],[undefined,...indices]):((items,indices)=>{b})([undefined,...items],[undefined,...indices]))"
                    ),
                    (RegionKind::When, [a, b]) if joined => format!(
                        "...({subject}?((items)=>{a})([undefined,...items]):((items)=>{b})([undefined,...items]))"
                    ),
                    (RegionKind::When, [a, b]) => format!("...({subject}?{a}:{b})"),
                    (RegionKind::Each, [a]) => {
                        let (names, values) = if indexed {
                            ("items,indices", "[v,...items],[x,...indices]")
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
                            format!(
                                "...each({subject},{key},({row},key)=>(({names}{comma}parentKey)=>{{const k=JSON.stringify([...JSON.parse(parentKey||'[]'),[{id},key]]);return {a}}})({values}{comma}k))"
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
                        "...(({v})=>((items,indices)=>{v}===null?{b}:{a})([{v},...items],[undefined,...indices]))({subject})"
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
            crate::viewport_list::region(plan, id, scope, value, census)?,
        ));
    }
    Ok(None)
}
