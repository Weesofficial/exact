//! Which fields deliver their value as they lose focus, and which forms stand alone.
use super::{events, reads_state, Active};
use crate::plan::Plan;
use exact_kernel_style::NodeType;
use exact_plan::{EventKind, NodesId};

fn handles_blur(plan: &Plan) -> bool {
    plan.handlers.iter().any(|h| h.event == EventKind::Blur)
}

fn change_without_blur(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        let listens = |event| plan.events(&node).any(|kind| kind == event);
        node.node_type == NodeType::TextInput as u8
            && listens(EventKind::Change)
            && !listens(EventKind::Blur)
            // An admitted editor that stays mounted already stored the value
            // at input. Its change reader can only repeat that store.
            && (!crate::control::unconditional(plan, &node)
                || crate::control::admission::outside(plan))
    })
}

/// Both the document and deferred navigation select the same field delivery code.
pub(crate) fn departing_field(plan: &Plan) -> bool {
    handles_blur(plan) || change_without_blur(plan)
}

/// A query edit keeps its editor. An intercepted link has already moved the
/// browser, so deliver the edit before a handler replaces that address, even
/// when the handler reuses the current visit.
pub(crate) fn focused_field(plan: &Plan, replace_arrival: bool) -> String {
    let mut listeners = Vec::new();
    if handles_blur(plan) {
        listeners.push(if plan.multiple_handlers() {
            let row = events::admit_for(EventKind::Blur, true).expect("blur is admitted");
            format!(
                "document.activeElement._events?.['{}:{:?}']",
                row.dom, row.attachment
            )
        } else {
            "document.activeElement._retireBlur".into()
        });
    }
    if change_without_blur(plan) {
        listeners.push("document.activeElement._control===2&&document.activeElement._offer".into());
    }
    if listeners.is_empty() {
        return String::new();
    }
    let changed = "published.stack.at(-1)[0]!==routeTop()[0]";
    let departure = if replace_arrival {
        format!("(traversing==='link'&&routeTop()[2]!==routeAddress()||{changed})")
    } else {
        changed.to_owned()
    };
    format!("||{departure}&&({})", listeners.join("||"))
}

/// A form may stay independent when its turns use only the scalar emitter.
pub(crate) fn form(plan: &Plan) -> bool {
    *plan.facts.direct_form.get_or_init(|| {
        if plan.router.is_some()
            || !plan.handlers.iter().any(|h| {
                h.event == EventKind::Submit
                    && crate::lowering::extended(plan, plan.action(h.action).body)
            })
            || plan
                .regions
                .iter()
                .any(|r| [r.subject, r.key].into_iter().any(|c| reads_state(plan, c)))
            || crate::derive::needs_transaction(plan)
        {
            return false;
        }
        let mut active = Active::default();
        let mut census = crate::census::Census::default();
        for (id, node) in plan.nodes.iter().enumerate() {
            let events = || plan.events(&node);
            if !events().all(|event| match event {
                EventKind::Press => crate::projection::nodes::plan_element(plan, &node)
                    .is_ok_and(|(tag, _)| tag == "button"),
                EventKind::Input | EventKind::Submit => node.node_type == NodeType::TextInput as u8,
                _ => false,
            }) || node.handlers.len > 1
                && !(node.handlers.len == 2
                    && events().any(|event| event == EventKind::Input)
                    && events().any(|event| event == EventKind::Submit))
            {
                return false;
            }
            let marked = active.node(plan, NodesId(id as u32), "", None, true, &mut census);
            if !census.refusals.is_empty() || marked && node.arm.is_some() {
                return false;
            }
        }
        true
    })
}
