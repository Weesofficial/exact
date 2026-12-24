//! Native action callbacks that carry no touch must not look like keyboard presses.
use exact_core_plan::{ancestor_nodes, closed_string_words, node_bindings, BindingKey};
use exact_kernel_style::{PropId, StyleId};
use exact_plan::{ActionsId, EventKind, NodesRow, Plan, Value};
use std::collections::BTreeSet;

pub(super) fn unsupported(
    plan: &Plan,
    readers: &BTreeSet<ActionsId>,
    target: &str,
) -> Option<(usize, &'static str)> {
    let custom = |node: &NodesRow| {
        node_bindings(plan, node)
            .any(|b| b.is_style(StyleId::Appearance) && b.direct_text(plan) == Some("none"))
    };
    let has = |node: &NodesRow, prop| node_bindings(plan, node).any(|b| b.is_prop(prop));
    let can_be = |node: &NodesRow, prop, word: &str| {
        node_bindings(plan, node)
            .filter(|b| b.is_prop(prop))
            .any(|b| {
                let mut found = false;
                !closed_string_words(plan, &b, |s| found |= s == word) || found
            })
    };
    for (id, node) in exact_core_plan::native_tables::listeners(plan, EventKind::Press) {
        let handlers = node.handlers.iter().map(|h| plan.handler(h));
        let presses = handlers.filter(|h| h.event == EventKind::Press);
        if !plan.takes_record(presses, 0, |id| readers.contains(&id)) {
            continue;
        }
        if target == "ios"
            && (can_be(&node, PropId::BackgroundMaterial, "glass")
                || can_be(&node, PropId::BackgroundMaterial, "glass-clear"))
            && !node_bindings(plan, &node).any(|b| {
                b.is_prop(PropId::GlassInteractive)
                    && matches!(
                        exact_core_plan::literal_value(plan, &b),
                        Some(Value::Bool(false))
                    )
            })
        {
            return Some((id.0 as usize, "interactive glass button"));
        }
        for parent in ancestor_nodes(plan, node.parent, node.arm) {
            let root = plan.node(parent);
            let role = |word| can_be(&root, PropId::AccessibilityRole, word);
            let popover = has(&root, PropId::Popover);
            let kind = if (popover || can_be(&root, PropId::SemanticTag, "dialog"))
                && role("alertdialog")
            {
                "alert action"
            } else if target != "ios" {
                continue;
            } else if role("tablist")
                && can_be(&node, PropId::AccessibilityRole, "tab")
                && !node_bindings(plan, &root).any(|b| {
                    b.is_prop(PropId::AccessibilityOrientation)
                        && b.direct_text(plan) == Some("vertical")
                })
                && exact_core_link::any_native_tab_bar(plan, |bar| bar == parent)
            {
                "tab bar item"
            } else if role("radiogroup")
                && can_be(&node, PropId::AccessibilityRole, "radio")
                && !custom(&root)
                && !custom(&node)
            {
                "segmented radio button"
            } else if popover && role("menu") {
                "menu action"
            } else if can_be(&root, PropId::ToolbarPlacement, "bottom") && role("toolbar") {
                "toolbar item"
            } else if can_be(&root, PropId::SemanticTag, "header")
                && ancestor_nodes(plan, root.parent, root.arm)
                    .into_iter()
                    .map(|id| plan.node(id))
                    .find(|route| has(route, PropId::NavigationKey))
                    .is_some_and(|route| {
                        !has(&route, PropId::NavigationBar)
                            || can_be(&route, PropId::NavigationBar, "auto")
                            || can_be(&route, PropId::NavigationBar, "transparent")
                    })
            {
                "navigation item"
            } else {
                continue;
            };
            return Some((id.0 as usize, kind));
        }
    }
    None
}
