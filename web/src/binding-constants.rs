//! Evaluate a binding only after proving that every input is fixed at build time.
use crate::plan::Plan;
use exact_core_eval::{lower, run, ResourcePart, Scope, Step, Trap};
use exact_plan::{bytecode::Instruction, ArgsId, ArmsId, Code, Opcode, SlotsId, Stdlib, Value};
use std::collections::HashSet;

use super::{changing_slots, fixed_slot};

pub(crate) fn evaluate(plan: &Plan, code: Code) -> Option<Value> {
    Constants {
        plan,
        slots: vec![Value::Unit; plan.slots.len()],
        derives: vec![None; plan.derives.len()],
        evaluating: HashSet::new(),
    }
    .value(code)
}

struct Constants<'a> {
    plan: &'a Plan<'a>,
    slots: Vec<Value>,
    derives: Vec<Option<Value>>,
    evaluating: HashSet<Code>,
}

/// Each build-time proof supplies only its known inputs. A read outside
/// that set traps, so the caller keeps the live expression.
#[derive(Default)]
pub(crate) struct ConstantScope<'a> {
    /// Only the proof that checks every derive body may execute it at a read.
    pub plan: Option<&'a exact_plan::Plan>,
    pub slots: &'a [Value],
    pub derives: &'a [Option<Value>],
    pub resources: &'a [Option<Value>],
    pub params: &'a [Value],
    pub item: Option<(u16, Value)>,
    /// When set, `LoadDerive` evaluates uncached derives on demand up to depth 64.
    pub lazy_derives: Option<(usize, std::collections::BTreeMap<u32, Value>)>,
}

impl Scope for ConstantScope<'_> {
    fn slot(&mut self, slot: SlotsId, pc: usize) -> Result<Value, Trap> {
        self.slots
            .get(slot.0 as usize)
            .cloned()
            .ok_or(Trap::Malformed { pc })
    }

    fn derive(&mut self, index: u32, pc: usize) -> Result<Value, Trap> {
        if let Some(val) = self.derives.get(index as usize).and_then(Clone::clone) {
            return Ok(val);
        }
        let (Some(plan), Some((depth, values))) = (self.plan, self.lazy_derives.as_mut()) else {
            return Err(Trap::Malformed { pc });
        };
        if let Some(value) = values.get(&index).cloned() {
            return Ok(value);
        }
        if *depth >= 64 {
            return Err(Trap::CallDepth { pc });
        }
        let body = plan
            .derives
            .get(index as usize)
            .ok_or(Trap::Malformed { pc })?
            .body;
        let steps = lower(plan.code(body)).map_err(|_| Trap::Malformed { pc })?;
        *depth += 1;
        let result = run(&steps, plan, self);
        let (depth, values) = self.lazy_derives.as_mut().unwrap();
        *depth -= 1;
        let value = result?;
        values.insert(index, value.clone());
        Ok(value)
    }

    fn resource(&mut self, index: u32, part: ResourcePart, pc: usize) -> Result<Value, Trap> {
        match part {
            ResourcePart::Value => self
                .resources
                .get(index as usize)
                .and_then(|v| v.clone())
                .ok_or(Trap::Malformed { pc }),
            _ => Err(Trap::Malformed { pc }),
        }
    }

    fn item(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        match &self.item {
            Some((d, value)) if *d == depth => Ok(value.clone()),
            _ => Err(Trap::BadScope { pc, depth }),
        }
    }

    fn param(&self, index: u16, pc: usize) -> Result<Value, Trap> {
        self.params
            .get(index as usize)
            .cloned()
            .ok_or(Trap::BadParam { pc, index })
    }

    fn executable(&self, id: u32) -> Option<std::rc::Rc<[Step]>> {
        if self.lazy_derives.is_some() {
            return None;
        }
        let plan = self.plan?;
        let body = plan.derives.get(id as usize)?.body;
        Some(lower(plan.code(body)).ok()?.into())
    }

    fn cut(&self, _region: Option<u32>) -> Option<u16> {
        Some(0)
    }
}

impl Constants<'_> {
    fn value(&mut self, code: Code) -> Option<Value> {
        if self.evaluating.len() >= 64 || !self.evaluating.insert(code) {
            return None;
        }
        let plan = self.plan;
        for instruction in exact_plan::bytecode::instructions(plan.code(code)) {
            use Opcode::*;
            let instruction = instruction.ok()?;
            let id = instruction.args[0] as usize;
            match instruction.op {
                LoadSlot if fixed_slot(plan, id as u32) => {
                    if matches!(self.slots[id], Value::Unit) {
                        self.slots[id] = self.value(plan.slots[id].init)?;
                    }
                }
                LoadDerive if plan.derives[id].owner.is_none() => {
                    if self.derives[id].is_none() {
                        self.derives[id] = Option::Some(self.value(plan.derives[id].body)?);
                    }
                }
                _ if keeps(&instruction) => {}
                _ => return Option::None,
            }
        }
        self.evaluating.remove(&code);
        let steps = lower(plan.code(code)).ok()?;
        let mut scope = ConstantScope {
            plan: Some(plan),
            slots: &self.slots,
            derives: &self.derives,
            ..Default::default()
        };
        run(&steps, plan, &mut scope).ok()
    }
}

/// Whether `code` keeps its value while the page lives. It may read the rows around `arm` and
/// what a component's callers pass, when those are fixed too.
pub(crate) fn settled(plan: &Plan, code: Code, arm: Option<ArmsId>) -> bool {
    use Opcode::{LoadBound, LoadDerive, LoadIndex, LoadItem, LoadSlot};
    // With `start`, a state counts by the value it begins with, which the document shows.
    let (mut seen, mut pending) = (HashSet::new(), vec![(code, arm, false)]);
    while let Some((code, arm, start)) = pending.pop() {
        if !seen.insert((code, arm, start)) {
            continue;
        }
        for instruction in exact_plan::bytecode::instructions(plan.code(code)) {
            let Ok(instruction) = instruction else {
                return false;
            };
            let id = instruction.args[0] as usize;
            match instruction.op {
                LoadSlot => {
                    let (slot, id) = (&plan.slots[id], SlotsId(id as u32));
                    // The browser and the address choose where these begin.
                    let chosen = [plan.router, plan.locale, plan.format].contains(&Some(id));
                    let written = !start && changing_slots(plan).contains(&id.0);
                    if slot.persist || chosen || written {
                        return false;
                    }
                    pending.push((slot.init, slot.owner, true));
                }
                LoadDerive => match plan.component_prop(id as u32) {
                    Some((def, prop)) => {
                        let uses = plan.component_uses.iter().filter(|site| site.def == def);
                        pending.extend(uses.map(|site| {
                            let arg = plan.arg(ArgsId(site.args.start + prop));
                            (arg.expr, plan.caller_arm(site), start)
                        }));
                    }
                    None => pending.push((plan.derives[id].body, plan.derives[id].owner, start)),
                },
                LoadItem | LoadIndex | LoadBound => {
                    let Some(&(_, region)) = plan.lexical_arms(arm).get(id) else {
                        return false;
                    };
                    let region = plan.region(region);
                    pending.push((region.subject, region.arm, start));
                }
                _ if keeps(&instruction) => {}
                _ => return false,
            }
        }
    }
    true
}

/// Whether an instruction gives the same value for the same operands.
fn keeps(instruction: &Instruction) -> bool {
    use Opcode::*;
    match instruction.op {
        Number | Bool | Str | None | Some | Unit | Field | Record | List | Add | Concat | Sub
        | Mul | Div | Rem | Neg | Eq | Ne | Lt | Le | Gt | Ge | Not | Jump | JumpIfFalse
        | JumpIfNone | Unwrap | Pop | BindLocal | DropLocal | LoadLocal | Return | Map | Filter
        | CallFn => true,
        Call => Stdlib::from_wire(instruction.args[0] as u8).is_some_and(pure),
        _ => false,
    }
}

fn pure(f: Stdlib) -> bool {
    use Stdlib::*;
    // The evaluator traps localized calls outside the default locale.
    exact_core_eval::calls::pure(f)
        && !matches!(f, EncodeRouteSegment | FormatDecimal | CalendarDiff)
}
