//! Walks the nodes of a view and names its rows.
use super::*;

/// Match JSON.stringify for the three Contract key types, including exponent notation.
pub(crate) fn row_key(key: &exact_plan::Value) -> String {
    match key {
        exact_plan::Value::Number(n) if n.is_finite() => exact_core_eval::format_number(*n),
        exact_plan::Value::Bool(b) => b.to_string(),
        _ => serde_json::to_string(&key.as_str()).unwrap(),
    }
}

/// The patcher of a page without a session finds published elements by key on its first render.
pub(crate) fn adopts_by_key(plan: &Plan, development: bool) -> bool {
    let session = if crate::routes::enabled(plan) {
        crate::routes::stateful(plan)
    } else {
        transactional(plan)
    };
    !(development || session)
}

/// The patcher matches siblings by key. Only an intervening element gives a list its own scope.
pub(crate) fn row_suffix<'a>(
    plan: &Plan,
    mut k: String,
    steps: impl IntoIterator<Item = SsrOccurrence<'a>>,
) -> String {
    use std::fmt::Write;
    for step in steps {
        match step {
            SsrOccurrence::Component(id) => write!(k, ":u{}", id.0).unwrap(),
            SsrOccurrence::Row(region, key, ordinal) => {
                if !crate::viewport_list::nested_each(plan, region.0 as usize) {
                    k.clear();
                    write!(k, "r{}", region.0).unwrap();
                }
                write!(k, ":{}:{ordinal}", row_key(key)).unwrap();
            }
            SsrOccurrence::Fill(slot, shown) => {
                if plan.keyed_fills().contains(&plan.component_slot(slot).def) {
                    k = row_suffix(plan, k, shown);
                    write!(k, ":s{}", slot.0).unwrap();
                }
            }
        }
    }
    k
}

pub(crate) fn key_expr(plan: &Plan, code: Code, scope: &Scope) -> Checked<String> {
    let value = lower(plan, code, scope)?;
    Ok(if guarded(plan, Some(code)) {
        plan.facts.expr_finite.set(true);
        format!("finite({value},'key')")
    } else {
        value
    })
}

pub(crate) fn children(
    plan: &Plan,
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
    census: &mut Census,
) -> Checked<String> {
    view(plan, parent, arm, census, false)
}

pub(crate) fn view(
    plan: &Plan,
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
    census: &mut Census,
    instances: bool,
) -> Checked<String> {
    let mut scope = Scope::at_arm(plan, arm);
    scope.shares_fns = true;
    scope.turns = census.development || transactional(plan);
    scope.guarded_resource = !scope.turns && crate::expr::dataset::guarded_dataset_resources(plan);
    scope.flat = plan.facts.flat_view.get();
    scope.instances = instances;
    scope.qualified_keys = repeat_keys_qualified(plan, instances, census);
    plan.note_nested_rows(scope.qualified_keys);
    let split = split::active(plan, census);
    scope.root_text =
        scope.flat && instances && !split && arm.is_none() && range_rows::root_text(plan);
    if parent.is_none() && arm.is_none() {
        crate::component_factories::parallel_preemit_defs(
            plan,
            &scope,
            census,
            split,
            |plan, def_arm, census, def_scope, split| {
                nested(plan, None, Some(def_arm), census, def_scope, split)
            },
        )?;
    }
    let mut body = nested(plan, parent, arm, census, &scope, split)?;
    debug_assert!(
        census.preemitted_arms.is_empty(),
        "the view leaves out arms that its workers emitted"
    );
    census.view_functions.share_literals(&mut body);
    Ok(body)
}

// Only the traversal keeps a frame per view site. Finish lowering bindings before
// descending and format the parent row after its children have registered their helpers.
pub(super) fn nested(
    plan: &Plan,
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
    census: &mut Census,
    scope: &Scope,
    split: bool,
) -> Checked<String> {
    let view = View {
        plan,
        parent,
        arm,
        scope,
        split,
    };
    let mut rows = Vec::new();
    let lazy_window = nodes(view, census, &mut rows)?;
    if let Some(body) = view_arms::regions(view, census, lazy_window, &mut rows)? {
        return Ok(body);
    }
    finish(view, census, rows, lazy_window.is_some())
}

fn nodes(
    view: View<'_>,
    census: &mut Census,
    rows: &mut Rows,
) -> Checked<Option<crate::list_window::Window>> {
    let View {
        plan,
        parent,
        arm,
        scope,
        split,
    } = view;
    let ink_reach = plan
        .facts
        .ink_boundaries
        .get_or_init(|| mode::ink_reach(plan).map(std::sync::Arc::new))
        .as_ref()
        .map_err(Clone::clone)?;
    let prefix = census.fragment_mode.as_deref().unwrap_or("--exact-mode-");
    let ink = &format!("{prefix}c");
    let outlet_code = outlet_key(plan);
    let outlet_literal = outlet_code.and_then(|code| split::literal_value(plan, code));
    let outlet = outlet_code.map_or(Ok(String::new()), |code| expr(plan, code))?;
    let document_root = crate::mode::dom_parent(plan, parent, arm).is_none();
    let context = NodeContext {
        view,
        ink_reach,
        ink,
        outlet: &outlet,
        outlet_literal,
        document_root,
    };
    for (id, node) in plan.nodes_at(parent, arm) {
        let part = grouped::part(plan, id);
        if keep_static(plan, id) && !grouped::needs_rows(plan, id) {
            plan.facts.live_rows.borrow_mut().kept = true;
            let prefix = if part.wrapper.is_some() { 'g' } else { 'n' };
            rows.push((node.order, format!("{{key:'{prefix}{id}',keep:1}}")));
            continue;
        }
        // Match in place to avoid extra copies of the pending row in debug builds.
        match context.project(census, id, node, part) {
            Err(why) => return Err(why),
            Ok((node_scope, content, finish)) => {
                let inner_scope = node_scope.as_ref().unwrap_or(scope);
                let content = match content {
                    Some(value) => Content::Inline(value),
                    None => Content::Children(nested(
                        plan,
                        Some(NodesId(id as u32)),
                        node.arm,
                        census,
                        inner_scope,
                        split,
                    )?),
                };
                if let Some(row) = finish(census, inner_scope, content)? {
                    rows.push((node.order, row));
                }
            }
        };
    }
    Ok(scope
        .flat
        .then(|| crate::list_window::lazy_parent(plan, parent, !outlet.is_empty()))
        .flatten())
}
