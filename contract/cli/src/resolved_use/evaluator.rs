//! Constant evaluation for a resolved node and its caller.
use super::{Frame, ResolvedNode};
use exact_core_eval::{run_at_depth, Scope, Step, Trap};
use exact_plan::*;
use std::cell::Cell;
use std::rc::Rc;

impl ResolvedNode<'_, '_> {
    /// Prove a value from constants without consulting live state or services.
    pub fn literal_value(&self, code: Code) -> Option<Value> {
        let plan = self.views.plan;
        let fuel = Cell::new(65_536u32);
        let mut frames = Vec::new();
        let mut entered = false;
        for arm in self.arms() {
            if arm.use_id.is_some() && !entered {
                frames.push(self.component_frame()?);
                entered = true;
            }
            let region = plan.arm(arm.id).region;
            let row = plan.region(region);
            let mut frame = Frame {
                region: Some(region.0),
                ..Frame::default()
            };
            if row.kind != RegionKind::When {
                let subject = evaluate(self, row.subject, &frames, &fuel, 0).ok();
                match subject {
                    Some(Value::List(values)) if values.len() == 1 => {
                        frame.item = values.first().cloned()
                    }
                    Some(Value::Option(value)) => frame.bound = value.as_deref().cloned(),
                    _ => {}
                }
            }
            frames.push(frame);
        }
        if self.use_id.is_some() && !entered {
            frames.push(self.component_frame()?);
        }
        evaluate(self, code, &frames, &fuel, 0).ok()
    }
}

fn evaluate(
    node: &ResolvedNode<'_, '_>,
    code: Code,
    frames: &[Frame],
    fuel: &Cell<u32>,
    depth: usize,
) -> Result<Value, Trap> {
    let plan = node.views.plan;
    let bytes = plan.code(code);
    let steps = constant_steps(bytes)?;
    let mut scope = ConstantScope {
        node,
        frames,
        fuel,
        depth,
    };
    run_at_depth(&steps, plan, &mut scope, depth)
}

fn constant_steps(bytes: &[u8]) -> Result<Vec<Step>, Trap> {
    if !exact_plan::bytecode::instructions(bytes).all(|i| {
        i.is_ok_and(|i| match i.op {
            Opcode::Str
            | Opcode::Number
            | Opcode::Bool
            | Opcode::Unit
            | Opcode::List
            | Opcode::None
            | Opcode::Some
            | Opcode::Concat
            | Opcode::LoadDerive
            | Opcode::LoadItem
            | Opcode::LoadBound
            | Opcode::Return
            | Opcode::Add
            | Opcode::Sub
            | Opcode::Mul
            | Opcode::Div
            | Opcode::Rem
            | Opcode::CallFn
            | Opcode::Neg
            | Opcode::Eq
            | Opcode::Ne
            | Opcode::Lt
            | Opcode::Le
            | Opcode::Gt
            | Opcode::Ge
            | Opcode::Not
            | Opcode::Record
            | Opcode::Field
            | Opcode::Jump
            | Opcode::JumpIfFalse
            | Opcode::JumpIfNone
            | Opcode::Unwrap
            | Opcode::Pop
            | Opcode::BindLocal
            | Opcode::LoadLocal
            | Opcode::DropLocal => true,
            Opcode::Call => i.args[0] == Stdlib::ToString as u64,
            _ => false,
        })
    }) {
        return Err(Trap::Malformed { pc: 0 });
    }
    exact_core_eval::lower(bytes).map_err(|_| Trap::Malformed { pc: 0 })
}

struct ConstantScope<'a, 'p> {
    node: &'a ResolvedNode<'a, 'p>,
    frames: &'a [Frame],
    fuel: &'a Cell<u32>,
    depth: usize,
}

impl Scope for ConstantScope<'_, '_> {
    fn slot(&mut self, _slot: SlotsId, pc: usize) -> Result<Value, Trap> {
        Err(Trap::Malformed { pc })
    }

    fn derive(&mut self, index: u32, pc: usize) -> Result<Value, Trap> {
        if self.depth >= 64 {
            return Err(Trap::CallDepth { pc });
        }
        self.fuel.set(
            self.fuel
                .get()
                .checked_sub(1)
                .ok_or(Trap::CallLimit { pc })?,
        );
        let plan = self.node.views.plan;
        let (code, frames) = if let Some((_, arg)) = self.node.argument(index) {
            (arg, self.node.caller_frames(self.frames))
        } else {
            let derive = plan.derive(DerivesId(index));
            (
                derive.body,
                plan.owner_frames(self.frames, derive.owner, |f| f.region),
            )
        };
        let frames = frames.ok_or(Trap::BadScope { pc, depth: 0 })?;
        evaluate(self.node, code, frames, self.fuel, self.depth + 1)
    }

    fn component_prop(
        &mut self,
        _plan: &Plan,
        index: u32,
        pc: usize,
        depth: usize,
    ) -> Result<Option<Value>, Trap> {
        let Some((_, arg)) = self.node.argument(index) else {
            return Ok(None);
        };
        if depth >= 64 {
            return Err(Trap::CallDepth { pc });
        }
        self.fuel.set(
            self.fuel
                .get()
                .checked_sub(1)
                .ok_or(Trap::CallLimit { pc })?,
        );
        let frames = self
            .node
            .caller_frames(self.frames)
            .ok_or(Trap::BadScope { pc, depth: 0 })?;
        evaluate(self.node, arg, frames, self.fuel, depth + 1).map(Some)
    }

    fn executable(&self, id: u32) -> Option<Rc<[Step]>> {
        let derive = self.node.views.plan.derives.get(id as usize)?;
        let bytes = self.node.views.plan.code(derive.body);
        constant_steps(bytes).ok().map(Rc::from)
    }

    fn cut(&self, region: Option<u32>) -> Option<u16> {
        let mut depth = 0u16;
        for f in self.frames.iter().rev() {
            if region.is_some() && f.region == region {
                return Some(depth);
            }
            depth = depth.checked_add(1)?;
        }
        region.is_none().then_some(depth)
    }

    fn item(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        self.frames
            .iter()
            .rev()
            .nth(depth as usize)
            .and_then(|f| f.item.clone())
            .ok_or(Trap::BadScope { pc, depth })
    }

    fn bound(&self, depth: u16, pc: usize) -> Result<Value, Trap> {
        self.frames
            .iter()
            .rev()
            .nth(depth as usize)
            .and_then(|f| f.bound.clone())
            .ok_or(Trap::BadScope { pc, depth })
    }
}
