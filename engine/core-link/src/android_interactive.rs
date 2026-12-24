//! Local state and row expressions use the shared Android session linker.
use exact_plan::{bytecode, Code, EventKind, Opcode, Plan, RegionKind, SlotsId, Stdlib, TypeKind};

#[derive(PartialEq)]
enum Body {
    Initializer,
    Read,
    Action,
}

fn supports(plan: &Plan, code: Code, body: Body) -> bool {
    use Opcode::*;
    let mut reads = false;
    for step in bytecode::instructions_of(plan.code_at(code)) {
        let Ok(step) = step else { return false };
        match step.op {
            Number | Bool | Str | Return => {}
            List | Neg if body == Body::Initializer => {}
            LoadParam | Field if body == Body::Action => {}
            LoadItem if body == Body::Read => reads = true,
            LoadSlot if body != Body::Initializer => reads = true,
            Add | Sub | Eq | Ne | Lt | Le | Gt | Ge | Not | Concat => {}
            Call if step.args[0] == Stdlib::ToString as u64 => {}
            StoreSlot if body == Body::Action => {}
            _ => return false,
        }
    }
    body != Body::Read || reads
}

pub(super) fn local_read(plan: &Plan, code: Code) -> bool {
    supports(plan, code, Body::Read)
}

pub(super) fn slot_read(plan: &Plan, code: Code, kind: TypeKind) -> bool {
    exact_core_plan::direct(&plan.code_at(code), Opcode::LoadSlot)
        .is_some_and(|id| plan.type_(plan.slot(SlotsId(id)).ty).kind == kind)
}

pub(super) fn supported(plan: &Plan) -> bool {
    plan.slots.iter().all(|s| {
        !s.persist && !s.late && s.owner.is_none() && supports(plan, s.init, Body::Initializer)
    }) && plan.actions.iter().all(|a| {
        a.params.len <= 1
            && a.params.iter().all(|id| {
                matches!(
                    plan.type_(plan.param(id).ty).kind,
                    TypeKind::String | TypeKind::Record
                )
            })
            && !a.writes.is_empty()
            && supports(plan, a.body, Body::Action)
    }) && plan.handlers.iter().all(|h| {
        let param = plan
            .action(h.action)
            .params
            .iter()
            .next()
            .map(|id| plan.type_(plan.param(id).ty).kind);
        h.args.is_empty()
            && matches!(
                (h.event, param),
                (EventKind::Press, None | Some(TypeKind::Record))
                    | (EventKind::Input, Some(TypeKind::String))
            )
    }) && plan.regions.iter().all(|r| match r.kind {
        RegionKind::When => local_read(plan, r.subject),
        RegionKind::Each => {
            slot_read(plan, r.subject, TypeKind::List)
                && bytecode::instructions_of(plan.code_at(r.key))
                    .map(|step| step.ok().map(|s| (s.op, s.args[0])))
                    .eq([Some((Opcode::LoadItem, 0)), Some((Opcode::Return, 0))])
        }
        _ => false,
    })
}
