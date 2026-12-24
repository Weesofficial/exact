//! What an instruction reads, and which instructions of a body can run.
use crate::plan::Plan;
use exact_plan::{bytecode::Instruction, Opcode, Operand, Stdlib};

pub(crate) fn reads_request_state(op: Opcode) -> bool {
    reads_resource(op) || reads_mutation(op)
}

pub(crate) fn reads_mutation(op: Opcode) -> bool {
    matches!(
        op,
        Opcode::PendingMutation | Opcode::FailedMutation | Opcode::FailureMutation
    )
}

// A resource index is the instruction's sole operand, including on the three requests.
pub(crate) fn uses_resource(op: Opcode) -> bool {
    op.operands() == [Operand::Idx("resources")]
}

pub(crate) fn reads_resource(op: Opcode) -> bool {
    uses_resource(op)
        && !matches!(
            op,
            Opcode::Refresh | Opcode::MoreResource | Opcode::RetryResource
        )
}

pub(crate) fn reads_host(f: Stdlib) -> bool {
    matches!(
        f,
        Stdlib::PerformanceNow
            | Stdlib::SharedFiles
            | Stdlib::Frame
            | Stdlib::Measure
            | Stdlib::RangeFrame
            | Stdlib::ElementFromPoint
            | Stdlib::ElementsFromPoint
            | Stdlib::QuerySelectorAll
    )
}

pub(crate) fn reads_host_or_url(f: Stdlib) -> bool {
    reads_host(f) || matches!(f, Stdlib::SearchParam | Stdlib::Fragment)
}

// A literal selects one arm. A straight-line initializer that the emitter
// drops has no consumer. Keep both arms at a join with an unknown input.
pub(super) fn live_operations<'a>(
    plan: &Plan,
    ops: &'a [Instruction],
) -> std::borrow::Cow<'a, [Instruction]> {
    use Opcode as O;
    let mut ops = std::borrow::Cow::Borrowed(ops);
    let mut at = 0;
    while at < ops.len() {
        let op = &ops[at];
        match op.op {
            O::JumpIfFalse
                if at > 0
                    && ops[at - 1].op == O::Bool
                    && !ops[..at]
                        .iter()
                        .any(|i| i.op == O::Jump && i.args[0] as usize == op.pc) =>
            {
                let start = ops.partition_point(|i| i.pc < op.args[0] as usize);
                if start > at && ops[start - 1].op == O::Jump {
                    let end = ops.partition_point(|i| i.pc < ops[start - 1].args[0] as usize);
                    if ops[at - 1].args[0] == 0 {
                        ops.to_mut().drain(at - 1..start);
                    } else {
                        ops.to_mut().drain(start - 1..end);
                        ops.to_mut().drain(at - 1..=at);
                    }
                    at -= 1;
                    continue;
                }
            }
            O::BindLocal if !ops[at + 1..].iter().any(|i| i.op == O::LoadLocal) => {
                let mut need = 1;
                for first in (0..at).rev() {
                    let Some((arity, true)) = plan.stack_effect(&ops[first]) else {
                        break;
                    };
                    need = need - 1 + arity;
                    if need == 0 {
                        ops.to_mut().drain(first..=at);
                        at = first;
                        break;
                    }
                }
                if need == 0 {
                    continue;
                }
            }
            _ => {}
        }
        at += 1;
    }
    ops
}
