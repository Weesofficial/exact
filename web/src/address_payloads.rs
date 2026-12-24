//! Values supplied by the browser in addition to a handler's authored arguments.
use super::Graph;
use crate::{
    events::{self, Carried, Disposition},
    mode::ancestry,
    plan::Plan,
    projection::props,
};
use exact_kernel_style::{NodeType, PropId};
use exact_plan::{Code, EventKind, HandlersRow, NodesId, NodesRow};
use std::{borrow::Cow, collections::BTreeMap};

type Parameter = (usize, usize);

fn parameter(plan: &exact_plan::Plan, handler: &HandlersRow, offset: usize) -> Option<Parameter> {
    let action = handler.action.0 as usize;
    let parameter = handler.args.len as usize + offset;
    (parameter < plan.actions[action].params.len as usize).then_some((action, parameter))
}

pub(super) fn has_credential_events(plan: &exact_plan::Plan) -> bool {
    plan.handlers.iter().any(|handler| {
        matches!(
            events::disposition(handler.event),
            Disposition::Lowered(events::Lowered {
                carried: Carried::Text
                    | Carried::Composition
                    | Carried::Control
                    | Carried::Key
                    | Carried::Selection,
                ..
            })
        ) && parameter(plan, handler, 0).is_some()
    })
}

fn receivers<'p, 'k>(
    plan: &'p Plan<'_>,
    target: NodesId,
    kinds: &'k [EventKind],
) -> impl Iterator<Item = (NodesId, Cow<'p, HandlersRow>)> + use<'p, 'k> {
    ancestry(plan, Some(target)).flat_map(move |site| {
        plan.node(site)
            .handlers
            .iter()
            .map(move |id| (site, plan.handler(id)))
            .filter(move |(_, handler)| kinds.contains(&handler.event))
    })
}

pub(super) fn control(node: &NodesRow) -> bool {
    matches!(
        NodeType::from_wire(node.node_type),
        Some(NodeType::TextInput | NodeType::Control)
    )
}

pub(super) fn seeds(plan: &Plan, fields: Vec<usize>) -> Vec<(usize, Vec<Parameter>)> {
    use EventKind::*;
    let mut seeds = Vec::new();
    for site in fields {
        let target = NodesId(site as u32);
        let parameters: Vec<_> = receivers(
            plan,
            target,
            &[
                Input,
                Change,
                Select,
                Selectionchange,
                Compositionend,
                Key,
                Keyup,
                Keycapture,
            ],
        )
        // The second record can carry the key or the full field value.
        .flat_map(|(_, handler)| {
            let detail = (events::keyboard(handler.event)
                || matches!(handler.event, Input | Change | Compositionend))
            .then(|| parameter(plan, &handler, 1))
            .flatten();
            parameter(plan, &handler, 0).into_iter().chain(detail)
        })
        .collect();
        if !parameters.is_empty() {
            seeds.push((site, parameters));
        }
    }
    seeds
}

fn shown_properties(carried: Carried, kind: Option<&str>) -> &'static [PropId] {
    use PropId::*;
    match (carried, kind) {
        (Carried::Checked, _) | (Carried::Control, Some("checkbox" | "switch")) => &[Checked],
        (Carried::Number, _) | (_, Some("range")) => &[Value, Min, Max, Step],
        (Carried::Text | Carried::Composition | Carried::Control, _) => &[Value],
        _ => &[],
    }
}

fn shown(
    graph: &mut Graph,
    plan: &Plan,
    target: NodesId,
    node: &NodesRow,
    options: &[NodesId],
) -> Result<(), String> {
    let kind = props::direct(plan, target.0 as usize, PropId::Type);
    for event in [
        EventKind::Input,
        EventKind::Change,
        EventKind::Compositionend,
    ] {
        let Disposition::Lowered(row) = events::disposition(event) else {
            continue;
        };
        for (site, handler) in receivers(plan, target, &[event]) {
            let Some(primary) = parameter(plan, &handler, 0) else {
                continue;
            };
            let row = if site == target && node.node_type == NodeType::Control as u8 {
                events::on_control(row, kind.unwrap_or_default())
            } else {
                row
            };
            if let Some(detail) = parameter(plan, &handler, 1) {
                let start = graph.actions[primary.0].params;
                graph.edge(start + primary.1, start + detail.1);
                for property in [PropId::Value, PropId::Checked] {
                    if let Some(binding) = props::binding(plan, target.0 as usize, property) {
                        connect(graph, plan, target, binding.expr, detail)?;
                    }
                }
            }
            for &property in shown_properties(row.carried, kind) {
                if let Some(binding) = props::binding(plan, target.0 as usize, property) {
                    connect(graph, plan, target, binding.expr, primary)?;
                }
            }
            for &option in options {
                let site = option.0 as usize;
                if let Some(binding) = props::binding(plan, site, PropId::Value)
                    .or_else(|| props::binding(plan, site, PropId::Text))
                {
                    connect(graph, plan, option, binding.expr, primary)?;
                }
            }
        }
    }
    Ok(())
}

fn connect(
    graph: &mut Graph,
    plan: &Plan,
    site: NodesId,
    code: Code,
    parameter: Parameter,
) -> Result<(), String> {
    let node = plan.node(site);
    let scope = graph.scope(node.arm);
    let value = graph.code(plan, code, 0, scope, None)?;
    graph.edge(value, graph.actions[parameter.0].params + parameter.1);
    Ok(())
}

pub(super) fn attach(graph: &mut Graph, plan: &Plan) -> Result<(), String> {
    let mut options = BTreeMap::<NodesId, Vec<NodesId>>::new();
    let mut navigation = Vec::new();
    for (site, node) in plan.nodes.iter().enumerate() {
        let site = NodesId(site as u32);
        if props::direct(plan, site.0 as usize, PropId::SemanticTag) == Some("option") {
            if let Some(select) = ancestry(plan, Some(site))
                .skip(1)
                .find(|&site| props::direct(plan, site.0 as usize, PropId::Type) == Some("select"))
            {
                options.entry(select).or_default().push(site);
            }
        }
        for handler in node.handlers.iter().map(|id| plan.handler(id)) {
            let Disposition::Lowered(row) = events::disposition(handler.event) else {
                continue;
            };
            match row.carried {
                Carried::Location => navigation.extend(parameter(plan, &handler, 0)),
                Carried::Selection => {
                    if let Some(p) = parameter(plan, &handler, 0) {
                        let properties: &[PropId] = if events::source_selection(plan, &node) {
                            &[PropId::Dataset]
                        } else {
                            &[PropId::Text, PropId::Value]
                        };
                        for &property in properties {
                            if let Some(b) = props::binding(plan, site.0 as usize, property) {
                                connect(graph, plan, site, b.expr, p)?;
                            }
                        }
                    }
                }
                Carried::Scroll => scroll_key(graph, plan, site, &node, &handler)?,
                Carried::Fixed(_)
                | Carried::Focus
                | Carried::None
                | Carried::Text
                | Carried::Composition
                | Carried::Control
                | Carried::Checked
                | Carried::Files
                | Carried::Number
                | Carried::Key
                | Carried::ImageError
                | Carried::Drag => {}
            }
        }
    }
    for (site, node) in plan.nodes.iter().enumerate() {
        let target = NodesId(site as u32);
        if control(&node) {
            shown(
                graph,
                plan,
                target,
                &node,
                options.get(&target).map_or(&[][..], Vec::as_slice),
            )?;
        }
        if !navigation.is_empty() {
            if let Some(href) = props::binding(plan, site, PropId::Href) {
                let mut owners = receivers(plan, target, &[EventKind::Navigate]);
                if let Some((_, owner)) = owners.next() {
                    if let Some(parameter) = parameter(plan, &owner, 0) {
                        connect(graph, plan, target, href.expr, parameter)?;
                    }
                } else {
                    // An unowned link uses the first live navigation handler.
                    for &parameter in &navigation {
                        connect(graph, plan, target, href.expr, parameter)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn scroll_key(
    graph: &mut Graph,
    plan: &Plan,
    site: NodesId,
    node: &NodesRow,
    handler: &HandlersRow,
) -> Result<(), String> {
    let Some((action, parameter)) = parameter(plan, handler, 2) else {
        return Ok(());
    };
    if crate::list_window::pitch(plan, site).is_some_and(|window| window.scroll) {
        // Window admission selects a single keyed repetition owned by this list.
        let (_, region) = plan
            .regions_at(Some(site), node.arm)
            .next()
            .ok_or("a windowed scroll record needs its keyed list")?;
        let scope = graph.scope(region.arms.iter().next());
        let key = graph.code(plan, region.key, 0, scope, None)?;
        graph.edge(key, graph.actions[action].params + parameter);
    }
    Ok(())
}
