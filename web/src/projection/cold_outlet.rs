//! The route rows that a cold document writes for its outlet.
use super::{frame_region, props};
use exact_kernel_style::PropId;
use exact_plan::{ArmsId, NodesId};

#[derive(Clone, Copy)]
pub(super) enum ColdOutlet<'a> {
    Absent,
    Known(&'a str),
    Request(Option<exact_plan::NodesId>),
}

impl ColdOutlet<'_> {
    pub(super) fn covers(
        self,
        plan: &crate::plan::Plan,
        site: NodesId,
        value: Option<&str>,
        shared: bool,
    ) -> bool {
        match self {
            Self::Absent => false,
            Self::Known(key) => value != Some(key) || shared && !pattern_key_is_stable(plan, site),
            Self::Request(outlet) => {
                let same_key = |root| {
                    let key = |node: NodesId| {
                        props::binding(plan, node.0 as usize, PropId::NavigationKey)
                    };
                    let (a, b) = (key(root)?, key(site)?);
                    let same_scope = plan.node(root).arm == plan.node(site).arm;
                    Some(same_scope && plan.code(a.expr) == plan.code(b.expr))
                };
                !outlet.and_then(same_key).unwrap_or(false)
            }
        }
    }
}

#[derive(Clone, Copy)]
enum RouteRow {
    Tab,
    Visit,
}

// Only the router's own tab and visit rows have a stable identity on a shared document.
fn cold_route_row(plan: &crate::plan::Plan, arm: Option<ArmsId>, depth: u64) -> Option<RouteRow> {
    use exact_plan::{Opcode, RegionKind, Stdlib};
    let region = frame_region(plan, arm, depth)?;
    if region.kind != RegionKind::Each {
        return None;
    }
    let [load, read] = crate::plan::pair(plan, region.subject)?;
    let router = load.op == Opcode::LoadSlot
        && plan
            .router
            .is_some_and(|slot| u64::from(slot.0) == load.args[0]);
    match (router, load.op, read.op, read.args[0]) {
        (true, _, Opcode::Call, call) if call == Stdlib::Stack as u64 => Some(RouteRow::Visit),
        (true, _, Opcode::Field, 1) => Some(RouteRow::Tab),
        (_, Opcode::LoadItem, Opcode::Field, 1)
            if matches!(
                cold_route_row(plan, region.arm, load.args[0]),
                Some(RouteRow::Tab)
            ) =>
        {
            Some(RouteRow::Visit)
        }
        _ => None,
    }
}

pub(super) fn pattern_key_is_stable(plan: &crate::plan::Plan, site: NodesId) -> bool {
    use exact_plan::{Opcode as O, Stdlib as F};
    let Some(key) = props::binding(plan, site.0 as usize, PropId::NavigationKey) else {
        return true;
    };
    let code = crate::active::walk(plan, vec![key.expr]);
    let arm = plan.node(site).arm;
    code.iter().enumerate().all(|(i, op)| {
        let next = code.get(i + 1);
        let field = next.filter(|op| op.op == O::Field).map(|op| op.args[0]);
        match op.op {
            O::Call
                if matches!(
                    F::from_wire(op.args[0] as u8),
                    Some(F::SearchParam | F::Fragment)
                ) =>
            {
                false
            }
            O::Call if op.args[0] == F::Top as u64 => matches!(field, Some(0 | 1 | 3)),
            O::LoadSlot => {
                plan.router
                    .is_some_and(|slot| u64::from(slot.0) == op.args[0])
                    && (field == Some(0)
                        || next.is_some_and(|op| op.op == O::Call && op.args[0] == F::Top as u64))
            }
            O::LoadItem => match cold_route_row(plan, arm, op.args[0]) {
                Some(RouteRow::Tab) => field == Some(0),
                Some(RouteRow::Visit) => matches!(field, Some(0 | 1 | 3)),
                None => false,
            },
            O::LoadBound | O::LoadIndex | O::LoadLocal | O::LoadParam | O::LoadResource => false,
            _ => true,
        }
    })
}
