//! Static bytecode operands for checking calls and joining expression results.
//! No signature strings or evaluated values are needed at run time.

use crate::{Opcode as Op, Plan, Stdlib, StrId, TypeKind as Kind, TypesId};
use alloc::{boxed::Box, collections::BinaryHeap, vec::Vec};
use core::cmp::{Ordering, Reverse};
use Detail::{
    Bounded, Choice, Constant, Empty, Failure, Literal, Nested, Plain, Scalar, Typed, Upper,
};
use Kind::{Bool, List, Number, Option as Optional, Record, String};

/// Check every frame read in a validated expression, including dormant arms.
/// Simple expressions need no local stack or table of branch destinations.
pub fn inputs_in_scope(code: &[u8], mut available: impl FnMut(Op, usize) -> bool) -> bool {
    use Op::*;
    let mut check_flow = false;
    for step in super::instructions(code) {
        let Ok(step) = step else { return false };
        let arg = step.args[0] as usize;
        match step.op {
            LoadSlot | LoadDerive | LoadParam | LoadItem | LoadIndex | LoadBound => {
                if !available(step.op, arg) {
                    return false;
                }
            }
            Jump | JumpIfNone | JumpIfFalse => check_flow |= arg == code.len(),
            LoadLocal | BindLocal | DropLocal | Map | Filter => check_flow = true,
            _ => {}
        }
    }
    !check_flow || locals_in_scope(code).is_some()
}

// Outside a callback a local must exist on every incoming path. Within
// a callback all paths must agree on the stack carried to the next item.
fn locals_in_scope(code: &[u8]) -> Option<()> {
    use Op::{BindLocal, DropLocal, Filter, Jump, JumpIfFalse, JumpIfNone, LoadLocal, Map, Return};
    let mut reader = crate::bytes::Reader::new(code);
    let mut depths = alloc::vec![u32::MAX; code.len() + 1];
    let mut callbacks = Vec::<(usize, u32)>::new();
    depths[0] = 0;
    while !reader.is_empty() {
        let step = super::decode(&mut reader).ok()?;
        while callbacks.last().is_some_and(|&(end, _)| end == step.pc) {
            callbacks.pop();
        }
        let mut depth = depths[step.pc];
        if depth == u32::MAX {
            continue;
        }
        let mut reach = |target, depth: u32, callback: Option<&(usize, u32)>| {
            let incoming = depths.get_mut(target)?;
            if let Some(&(end, floor)) = callback {
                if target == end {
                    return (depth == floor).then_some(());
                }
                if *incoming != u32::MAX && *incoming != depth {
                    return None;
                }
            }
            *incoming = depth.min(*incoming);
            Some(())
        };
        let arg = step.args[0] as usize;
        match step.op {
            LoadLocal if arg >= depth as usize => return None,
            BindLocal => depth += 1,
            DropLocal if depth <= callbacks.last().map_or(0, |&(_, floor)| floor) => return None,
            DropLocal => depth -= 1,
            Jump | JumpIfFalse | JumpIfNone | Map | Filter => {
                reach(arg, depth, callbacks.last())?;
                if step.op == Jump {
                    continue;
                }
                if matches!(step.op, Map | Filter) {
                    // An empty list skips the body. Each iteration adds item and index.
                    (arg > reader.position()).then_some(())?;
                    depth += 2;
                    callbacks.push((arg, depth));
                }
            }
            Return if !callbacks.is_empty() => return None,
            Return => continue,
            _ => {}
        }
        reach(reader.position(), depth, callbacks.last())?;
    }
    (depths[code.len()] == u32::MAX).then_some(())
}

/// An operand's outer kind and the type information needed by its consumer.
pub type Operand = (Kind, Detail);

// A real unit value always has Plain detail.
const NO_ITEM: Operand = (Kind::Unit, Empty);

/// A callback over `[]` or a match on `none` has no payload. An inlined
/// function can use the absent input at any parameter type.
pub fn fits_kind(value: Operand, kind: Kind) -> bool {
    value.0 == kind || value == NO_ITEM
}

/// A refinement of a scalar or record, or the payload of a list or option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// The outer kind alone is known.
    Plain,
    /// An empty list or absent option is compatible with any payload.
    Empty,
    /// An inline failure record can occur without a corresponding type row.
    Failure,
    /// A primitive payload.
    Scalar(Kind),
    /// A declared record, string enum or nested payload.
    Typed(TypesId),
    /// A declared list with a maximum length.
    Bounded(TypesId),
    /// The index of a computed payload in the current [`StackTypes`].
    Nested(usize),
    /// A string literal.
    Literal(StrId),
    /// The index of the two domains in the current [`StackTypes`].
    Choice(usize),
    /// A nonnegative integer literal that fits in a `u32`.
    Constant(u32),
    /// An upper bound on a count, such as the length of a bounded list.
    Upper(u32),
    /// Byte offset of a string producer in a traced body.
    Source(usize),
}

/// A literal has to belong to the destination enum.
fn enum_member(p: &Plan, ty: TypesId, member: StrId) -> bool {
    p.field_index(ty, p.str(member)).is_some()
}

/// A typed read may supply any value of its declared type.
pub(super) fn type_fits(p: &Plan, source: TypesId, target: TypesId) -> bool {
    let (mut from, mut to) = (source, target);
    for _ in 0..=super::MAX_VALUE_DEPTH {
        if from == to {
            return true;
        }
        let (a, b) = (p.type_(from), p.type_(to));
        if a.kind != b.kind {
            return false;
        }
        match a.kind {
            String => {
                return b.fields.is_empty()
                    || !a.fields.is_empty()
                        && a.fields.iter().all(|f| enum_member(p, to, p.field(f).name))
            }
            List | Optional => {
                if let Some(max) = p.list_maximum(to) {
                    if p.list_maximum(from).is_none_or(|n| n > max) {
                        return false;
                    }
                }
                let (Some(x), Some(y)) = (a.elem, b.elem) else {
                    return false;
                };
                (from, to) = (x, y);
            }
            _ => return false,
        }
    }
    false
}

fn item(p: &Plan, ty: TypesId) -> Detail {
    let row = p.type_(ty);
    match row.kind {
        String if !row.fields.is_empty() => Typed(ty),
        kind @ (Bool | Number | String) => Scalar(kind),
        _ => Typed(ty),
    }
}

/// The shape a declared value supplies to a bytecode operation.
pub(super) fn declared(p: &Plan, ty: TypesId) -> Operand {
    let row = p.type_(ty);
    let detail = match row.kind {
        Record => Typed(ty),
        String if !row.fields.is_empty() => Typed(ty),
        List if p.list_maximum(ty).is_some() => Bounded(ty),
        _ => row.elem.map_or(Plain, |id| item(p, id)),
    };
    (row.kind, detail)
}

/// A callback or a match can produce nested types absent from the plan's
/// type table. These use the VM's value depth limit. The guard limit only
/// bounds the operands saved across a scalar branch.
#[derive(Default)]
pub struct StackTypes<const GUARD_DEPTH: usize> {
    nested: Vec<Payload>,
    choices: Vec<(Detail, Detail)>,
}

struct Payload {
    element: Operand,
    maximum: Option<u32>,
    flattened: Option<u32>,
}

// Lowering tests an option just before unwrapping it. For sortBy it loads
// the same local twice and maps the second copy to one key per item.
#[derive(PartialEq)]
enum Prefix {
    Present,
    Local(u64),
    Copies,
    Keys,
    Direction,
}

// A guard binds only Booleans. Saving their depth avoids copying every
// argument of an inlined helper at each short-circuit jump.
#[derive(Clone, Default, PartialEq)]
struct Locals {
    booleans: u64,
    typed: Vec<Operand>,
}

// Jumps go forward. Finish the innermost callback first if its caller
// also branches to the offset where the callback ends.
struct Branch {
    target: (Reverse<usize>, usize),
    stack: Vec<Operand>,
    locals: Locals,
}

impl PartialEq for Branch {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target
    }
}

impl Eq for Branch {}

impl Ord for Branch {
    fn cmp(&self, other: &Self) -> Ordering {
        self.target.cmp(&other.target)
    }
}

impl PartialOrd for Branch {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

struct Callback {
    end: usize,
    stack: Vec<Operand>,
    locals: usize,
    input: Detail,
    filter: bool,
    keys: bool,
}

/// A value supplied by the expression's evaluation frame.
pub enum Input {
    /// Validate a typed read against the expression's result and next operation.
    Declared(TypesId),
    /// The resolver has already checked this operand.
    Known(Operand),
    /// Check the expression that supplies this load before continuing.
    Pending,
}

fn payload_count(step: super::Instruction, kind: Kind) -> Option<u64> {
    match (step.op, kind) {
        (Op::List, List) => Some(step.args[0]),
        (Op::Some, Optional) => Some(1),
        (Op::None, Optional) => Some(0),
        _ => None,
    }
}

impl Input {
    /// Read an index, a declared payload or a homogeneous literal without
    /// building a stack. The caller checks the frame and any named source.
    pub fn direct_payload(
        p: &Plan,
        source: &crate::RegionsRow,
        op: Op,
        read: impl FnOnce(Op, u32) -> Option<Self>,
    ) -> Option<Self> {
        let container = match op {
            Op::LoadIndex => return Some(Self::Known((Number, Plain))),
            Op::LoadItem => List,
            Op::LoadBound => Optional,
            _ => return None,
        };
        let body = p.code_at(source.subject);
        for load in [Op::LoadSlot, Op::LoadDerive] {
            if let Some(id) = super::direct(&body, load) {
                let Self::Declared(ty) = read(load, id)? else {
                    return None;
                };
                let row = p.type_(ty);
                return (row.kind == container).then_some(Self::Declared(row.elem?));
            }
        }
        let mut ops = super::instructions(&body);
        let mut kind = None;
        let mut count = 0;
        loop {
            let step = ops.next()?.ok()?;
            let next = match step.op {
                Op::Bool => Bool,
                Op::Str => String,
                Op::Number if step.number.is_finite() => Number,
                Op::Neg if kind == Some(Number) => continue,
                _ if payload_count(step, container)? == count => break,
                _ => return None,
            };
            if kind.replace(next).is_some_and(|k| k != next) {
                return None;
            }
            count += 1;
        }
        (ops.next()?.ok()?.op == Op::Return && ops.next().is_none())
            .then_some(Self::Known((kind?, Plain)))
    }

    /// The outer kind suffices when selecting a reader for an already checked input.
    pub fn kind(self, p: &Plan) -> Option<Kind> {
        match self {
            Self::Declared(ty) => Some(p.type_(ty).kind),
            Self::Known(value) => Some(value.0),
            Self::Pending => None,
        }
    }
}

/// The state before an input that needs a separate expression check.
/// Only a suspended check retains its operands and branch targets.
#[derive(Default)]
pub struct Resume(Option<Box<Paused>>);

impl Resume {
    /// A suspended body keeps its mode so the caller can skip scanning it again.
    pub fn mode(&self) -> Option<Expression> {
        self.0.as_ref().map(|paused| paused.mode)
    }
}

struct Paused {
    mode: Expression,
    pc: usize,
    stack: Vec<Operand>,
    joins: BinaryHeap<Branch>,
    saved_values: usize,
    locals: Locals,
    callbacks: Vec<Callback>,
}

/// Operations available when checking a typed expression.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Expression {
    /// A condition limited to comparisons, logic and calls allowed by the resolver.
    Guard,
    /// A guard with record projections and compatible enum and collection inputs.
    TypedGuard,
    /// A scalar condition that can also calculate numbers and concatenate strings.
    Arithmetic,
    /// A computed input with typed constructors, standard library calls and callbacks.
    Producer,
}

impl<const GUARD_DEPTH: usize> StackTypes<GUARD_DEPTH> {
    /// Check operands, locals and branches in one validated expression.
    /// Scalar expressions can construct a primitive list or option only
    /// as the declared result. Only readers with `PRODUCERS` can check
    /// computed inputs or suspend a check that needs one.
    /// The resolver sees the receiver of a guard call and the next byte offset.
    /// After [`Input::Pending`], resume with the same code and types.
    pub fn expression<const PRODUCERS: bool>(
        &mut self,
        plan: &Plan,
        code: &[u8],
        mode: Expression,
        expected: Option<TypesId>,
        resume: Option<&mut Resume>,
        resolve: impl FnMut(super::Instruction, Option<Operand>, usize) -> Option<Input>,
    ) -> Option<Operand> {
        self.walk::<PRODUCERS, false>(plan, code, mode, expected, resume, resolve, |_, _| {})
    }

    /// Inspect the inputs to each instruction of a lowered body. String
    /// origins survive local reads and joins. Only this walk admits writes.
    pub fn trace(
        &mut self,
        plan: &Plan,
        code: &[u8],
        mut read: impl FnMut(super::Instruction) -> Option<Input>,
        inspect: impl FnMut(super::Instruction, &[Operand]),
    ) -> Option<Operand> {
        self.walk::<true, true>(
            plan,
            code,
            Expression::Producer,
            None,
            None,
            |step, _, _| read(step),
            inspect,
        )
    }

    /// Both alternatives of a string choice made by this walk.
    pub fn choice(&self, index: usize) -> (Detail, Detail) {
        self.choices[index]
    }

    fn walk<const PRODUCERS: bool, const TRACE: bool>(
        &mut self,
        plan: &Plan,
        code: &[u8],
        mode: Expression,
        expected: Option<TypesId>,
        resume: Option<&mut Resume>,
        mut resolve: impl FnMut(super::Instruction, Option<Operand>, usize) -> Option<Input>,
        mut inspect: impl FnMut(super::Instruction, &[Operand]),
    ) -> Option<Operand> {
        let producer = match mode {
            Expression::Producer if PRODUCERS => true,
            Expression::Producer => return None,
            _ => false,
        };
        let mut resume = resume.filter(|_| PRODUCERS);
        let typed = mode != Expression::Guard;
        let constraint = expected.and_then(|ty| {
            let ty = plan.type_(ty).elem.unwrap_or(ty);
            let row = plan.type_(ty);
            (typed && row.kind == String && !row.fields.is_empty()).then_some(ty)
        });
        let mut stack: Vec<Operand> = Vec::new();
        let mut joins = BinaryHeap::<Branch>::new();
        let mut saved_values = super::MAX_VALUE_NODES as usize;
        // Short-circuit guards save their left Boolean until the deciding arm
        // uses or drops it. Both paths must return to the same local scope.
        let mut locals = Locals::default();
        let mut falls_through = true;
        let mut prefix = None;
        let mut pc = 0;
        // Owning even an empty callback stack links its cleanup into direct readers.
        let mut saved;
        let mut callbacks = if PRODUCERS {
            if let Some(paused) = resume.as_deref_mut().and_then(|r| r.0.take()) {
                Paused {
                    pc,
                    stack,
                    joins,
                    saved_values,
                    locals,
                    callbacks: saved,
                    ..
                } = *paused;
            } else {
                saved = Vec::new();
            }
            Some(&mut saved)
        } else {
            None
        };
        let mut ops = super::instructions_at(code, pc).peekable();
        while let Some(step) = ops.next() {
            let step = step.ok()?;
            let (target, level) = loop {
                let active = callbacks.as_deref().map_or(&[][..], Vec::as_slice);
                let key = (Reverse(step.pc), active.len());
                let mut target = false;
                while joins.peek().is_some_and(|jump| jump.target == key) {
                    let incoming = joins.pop()?;
                    target = true;
                    if falls_through {
                        (incoming.locals == locals).then_some(())?;
                        self.join::<PRODUCERS, TRACE>(plan, &mut stack, &incoming.stack, producer)?;
                    } else {
                        stack = incoming.stack;
                        locals = incoming.locals;
                        falls_through = true;
                    }
                }
                falls_through.then_some(())?;
                if !producer || active.last().is_none_or(|cb| cb.end != step.pc) {
                    break (target, active.len());
                }
                let [output] = stack[..] else { return None };
                let cb = callbacks.as_mut()?.pop()?;
                (locals.typed.len() == cb.locals + 2).then_some(())?;
                locals.typed.truncate(cb.locals);
                prefix = cb.keys.then_some(Prefix::Keys);
                stack = cb.stack;
                let item = if cb.filter {
                    fits_kind(output, Bool).then_some(())?;
                    cb.input
                } else {
                    self.mapped(plan, cb.input, output)
                };
                stack.push((List, item));
            };
            let mut pair = |stack: &mut Vec<Operand>| {
                let (a, b) = (stack.pop()?, stack.pop()?);
                if a == NO_ITEM || b == NO_ITEM {
                    return Some(NO_ITEM);
                }
                self.common::<PRODUCERS>(plan, a, b, producer)
            };
            let arg = step.args[0];
            // A jump into the sequence bypasses its proof.
            let prior = prefix.take().filter(|_| !target);
            if producer {
                prefix = match step.op {
                    Op::JumpIfNone => Some(Prefix::Present),
                    Op::LoadLocal if prior == Some(Prefix::Local(arg)) => Some(Prefix::Copies),
                    Op::LoadLocal => Some(Prefix::Local(arg)),
                    Op::Bool if prior == Some(Prefix::Keys) => Some(Prefix::Direction),
                    _ => None,
                };
            }
            if TRACE {
                inspect(step, &stack);
            }
            let mut value = match step.op {
                Op::StoreSlot | Op::Command | Op::CallActionProp | Op::Send if TRACE => {
                    let n = match step.op {
                        Op::StoreSlot => 1,
                        Op::Send => step.args[2],
                        _ => step.args[1],
                    };
                    stack.truncate(stack.len().checked_sub(n as usize)?);
                    continue;
                }
                Op::Refresh | Op::RetryResource | Op::MoreResource if TRACE => continue,
                Op::NativeProps if TRACE => {
                    stack.truncate(stack.len().checked_sub(2 * arg as usize)?);
                    (String, Plain)
                }
                Op::Bool => (Bool, Plain),
                Op::Unit if producer => (Kind::Unit, Plain),
                Op::Str => {
                    let id = StrId(arg as u32);
                    let value = if producer {
                        Literal(id)
                    } else {
                        constraint
                            .filter(|&ty| enum_member(plan, ty, id))
                            .map_or(Plain, Typed)
                    };
                    (String, value)
                }
                Op::Number if step.number.is_finite() => {
                    let n = step.number as u32;
                    let detail = if producer && f64::from(n) == step.number {
                        Constant(n)
                    } else {
                        Plain
                    };
                    (Number, detail)
                }
                Op::BindLocal => {
                    let value = stack.pop()?;
                    if producer {
                        locals.typed.push(value);
                    } else {
                        fits_kind(value, Bool).then_some(())?;
                        locals.booleans += 1;
                    }
                    continue;
                }
                Op::LoadLocal if !producer => (arg < locals.booleans).then_some((Bool, Plain))?,
                Op::LoadLocal => *locals.typed.get(arg as usize)?,
                Op::DropLocal if !producer => {
                    locals.booleans = locals.booleans.checked_sub(1)?;
                    continue;
                }
                Op::DropLocal => {
                    if callbacks
                        .as_ref()?
                        .last()
                        .is_some_and(|cb| locals.typed.len() <= cb.locals + 2)
                    {
                        return None;
                    }
                    locals.typed.pop()?;
                    continue;
                }
                Op::Some | Op::None | Op::List | Op::Record if producer => {
                    self.construct(plan, step.op, arg, &mut stack)?
                }
                Op::List | Op::Some | Op::None => {
                    let ty = expected?;
                    let row = plan.type_(ty);
                    let count = payload_count(step, row.kind)?;
                    let elem = row.elem?;
                    let item = plan.type_(elem);
                    if stack.len() as u64 != count
                        || plan.list_length_violation(ty, stack.len()).is_some()
                        || !typed && !item.fields.is_empty()
                        || !matches!(item.kind, Bool | Number | String)
                        || stack.iter().any(|&(kind, value)| {
                            kind != item.kind || !item.fields.is_empty() && value != Typed(elem)
                        })
                    {
                        return None;
                    }
                    stack.clear();
                    (row.kind, Plain)
                }
                Op::Unwrap if producer && prior == Some(Prefix::Present) => {
                    let inner = stack.pop()?.1;
                    self.element(plan, inner)?
                }
                Op::Pop if producer => {
                    stack.pop()?;
                    continue;
                }
                Op::Map | Op::Filter if producer && fits_kind(*stack.last()?, List) => {
                    let end = arg as usize;
                    let keys = step.op == Op::Map && prior == Some(Prefix::Copies);
                    let input = stack.pop()?.1;
                    let item = self.element(plan, input)?;
                    locals.typed.extend([item, (Number, Plain)]);
                    callbacks.as_mut()?.push(Callback {
                        end,
                        stack: core::mem::take(&mut stack),
                        locals: locals.typed.len() - 2,
                        input,
                        filter: step.op == Op::Filter,
                        keys,
                    });
                    continue;
                }
                #[cfg(exact_functions)]
                Op::CallFn if matches!(mode, Expression::Arithmetic | Expression::Producer) => {
                    let row = plan.functions.get(arg as usize)?;
                    for _ in 0..row.arity {
                        if !fits_kind(stack.pop()?, Number) {
                            return None;
                        }
                    }
                    (Number, Plain)
                }
                Op::Call if producer => {
                    let call = Stdlib::from_wire(arg as u8)?;
                    match call {
                        Stdlib::SortBy if prior != Some(Prefix::Direction) => return None,
                        // Callbacks have their own opcodes. A producer cannot
                        // depend on host geometry or a shared file query.
                        Stdlib::Map
                        | Stdlib::Filter
                        | Stdlib::Frame
                        | Stdlib::Measure
                        | Stdlib::RangeFrame
                        | Stdlib::SharedFiles
                        | Stdlib::ElementFromPoint
                        | Stdlib::ElementsFromPoint
                        | Stdlib::QuerySelectorAll => return None,
                        _ => {}
                    }
                    self.call(plan, call, &mut stack)?
                }
                Op::Concat | Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem
                    if matches!(mode, Expression::Arithmetic | Expression::Producer) =>
                {
                    let kind = if step.op == Op::Concat {
                        String
                    } else {
                        Number
                    };
                    match pair(&mut stack)? {
                        NO_ITEM => NO_ITEM,
                        (found, _) if found == kind => (kind, Plain),
                        _ => return None,
                    }
                }
                Op::Neg | Op::Not => match stack.pop()? {
                    NO_ITEM => NO_ITEM,
                    (Number, _) if step.op == Op::Neg => (Number, Plain),
                    (Bool, _) if step.op == Op::Not => (Bool, Plain),
                    _ => return None,
                },
                Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                    let value = pair(&mut stack)?;
                    (matches!(step.op, Op::Eq | Op::Ne)
                        || matches!(value, (Number | String, _) | NO_ITEM))
                    .then_some((Bool, Plain))?
                }
                Op::JumpIfFalse | Op::JumpIfNone | Op::Jump => {
                    // List literals leave earlier items on the stack. Bound the
                    // total work of saving branches independently of guard depth.
                    falls_through = step.op != Op::Jump;
                    if step.op == Op::JumpIfFalse && !fits_kind(stack.pop()?, Bool)
                        || step.op == Op::JumpIfNone
                            && (!producer || !fits_kind(*stack.last()?, Optional))
                        || !producer && stack.len() > GUARD_DEPTH
                    {
                        return None;
                    }
                    if producer {
                        saved_values =
                            saved_values.checked_sub(stack.len() + locals.typed.len())?;
                    }

                    joins.push(Branch {
                        target: (Reverse(arg as usize), level),
                        stack: stack.clone(),
                        locals: locals.clone(),
                    });
                    continue;
                }
                Op::Return => {
                    if TRACE && stack.is_empty() {
                        stack.push((Kind::Unit, Plain));
                    }
                    let [mut value] = stack[..] else { return None };
                    // An empty result has no element to inspect. Its declaration
                    // supplies the item type but cannot encode a zero maximum.
                    if let (true, Some(ty), (List, Empty)) = (producer, expected, value) {
                        value = self.limit(plan, declared(plan, ty), Some(0))?;
                    }
                    return (locals.booleans == 0
                        && locals.typed.is_empty()
                        && level == 0
                        && joins.is_empty()
                        && ops.next().is_none())
                    .then_some(value);
                }
                Op::FailureResource | Op::FailureMutation | Op::FailureMoreResource if producer => {
                    // An inlined failure record need not have a row in the type table.
                    (Optional, Failure)
                }
                Op::PendingMutation | Op::FailedMutation if producer => (Bool, Plain),
                Op::Field if !producer && target => return None,
                _ => {
                    let next = ops.peek()?.as_ref().ok()?;
                    let read = match step.op {
                        Op::Field => match stack.pop()? {
                            NO_ITEM => Input::Known(NO_ITEM),
                            (Record, Typed(ty)) => {
                                let field = plan.type_(ty).fields.iter().nth(arg as usize)?;
                                Input::Declared(plan.field(field).ty)
                            }
                            (Record, Failure) if (arg as usize) < Plan::FAILURE_FIELDS.len() => {
                                Input::Known((String, Plain))
                            }
                            _ => return None,
                        },
                        Op::Call => resolve(step, Some(stack.pop()?), next.pc)?,
                        _ => resolve(step, None, next.pc)?,
                    };
                    match read {
                        Input::Known(value) => value,
                        Input::Declared(ty) if producer => declared(plan, ty),
                        Input::Declared(ty) => {
                            let row = plan.type_(ty);
                            let fits = |to| ty == to || typed && type_fits(plan, ty, to);
                            let can_project =
                                typed || matches!(step.op, Op::LoadItem | Op::LoadResource);
                            let value = match row.kind {
                                Bool | Number => Plain,
                                String => constraint.filter(|&to| fits(to)).map_or(Plain, Typed),
                                Record if can_project && next.op == Op::Field => Typed(ty),
                                Record if typed && expected == Some(ty) => Plain,
                                List | Optional if expected.is_some_and(fits) => Plain,
                                _ => return None,
                            };
                            (row.kind, value)
                        }
                        Input::Pending => {
                            // These loads consume no operands and end any instruction prefix.
                            if !matches!(step.op, Op::LoadDerive | Op::LoadItem | Op::LoadBound) {
                                return None;
                            }
                            let state = resume?;
                            state.0 = Some(Box::new(Paused {
                                mode,
                                pc: step.pc,
                                stack,
                                joins,
                                saved_values,
                                locals,
                                callbacks: core::mem::take(callbacks?),
                            }));
                            return None;
                        }
                    }
                }
            };
            if !producer
                && !stack.is_empty()
                && matches!(value, (List | Optional, _) | (Record, Plain))
            {
                return None;
            }
            if TRACE {
                match value {
                    (String, Plain | Typed(_)) => value.1 = Detail::Source(step.pc),
                    (Optional, Scalar(String)) => {
                        value.1 = self.payload((String, Detail::Source(step.pc)))
                    }
                    _ => {}
                }
            }
            stack.push(value);
        }
        None
    }

    /// Capture an operand as the payload of a computed list or option.
    pub fn payload(&mut self, value: Operand) -> Detail {
        self.wrap(value, None)
    }

    fn wrap(&mut self, value: Operand, maximum: Option<u32>) -> Detail {
        if maximum.is_none() {
            match value {
                (Record, detail) | (String, detail @ Typed(_)) => return detail,
                (kind @ (Bool | Number), _) | (kind @ String, Plain) => return Scalar(kind),
                _ => {}
            }
        }
        self.nested.push(Payload {
            element: value,
            maximum,
            flattened: None,
        });
        Nested(self.nested.len() - 1)
    }

    /// Recover an element or the absent input of a statically empty container.
    pub fn element(&self, p: &Plan, detail: Detail) -> Option<Operand> {
        Some(match detail {
            Empty => NO_ITEM,
            Nested(i) => self.nested.get(i)?.element,
            Failure => (Record, Failure),
            Bounded(ty) => declared(p, p.type_(ty).elem?),
            Typed(ty) => declared(p, ty),
            Scalar(kind) => (kind, Plain),
            _ => return None,
        })
    }

    fn maximum(&self, p: &Plan, value: Detail) -> Option<u32> {
        match value {
            Empty => Some(0),
            Bounded(ty) => p.list_maximum(ty).map(|n| n.get()),
            Nested(i) => self.nested.get(i)?.maximum,
            _ => None,
        }
    }

    /// A map preserves the source count. A filter can only reduce it.
    fn mapped(&mut self, p: &Plan, source: Detail, result: Operand) -> Detail {
        if result == NO_ITEM {
            return Empty;
        }
        self.wrap(result, self.maximum(p, source))
    }

    fn strings_fit(&self, p: &Plan, value: Detail, ty: TypesId) -> bool {
        if p.type_(ty).fields.is_empty() {
            return true;
        }
        let mut pending = Vec::new();
        let mut seen = alloc::collections::BTreeSet::new();
        let mut current = value;
        loop {
            match current {
                Literal(id) if enum_member(p, ty, id) => {}
                Typed(from) if type_fits(p, from, ty) => {}
                Choice(i) => {
                    if seen.insert(i) {
                        let Some(&(a, b)) = self.choices.get(i) else {
                            return false;
                        };
                        pending.push(b);
                        current = a;
                        continue;
                    }
                }
                _ => return false,
            }
            let Some(next) = pending.pop() else {
                return true;
            };
            current = next;
        }
    }

    /// Assignment is directional. A join that can widen a string or list
    /// would lose the guarantee the receiving slot needs.
    pub fn assign(&self, p: &Plan, mut value: Operand, mut ty: TypesId) -> Option<()> {
        for _ in 0..=super::MAX_VALUE_DEPTH {
            if value == NO_ITEM {
                return Some(());
            }
            let row = p.type_(ty);
            let (kind, detail) = value;
            (kind == row.kind).then_some(())?;
            match kind {
                String => return self.strings_fit(p, detail, ty).then_some(()),
                Record => {
                    return (detail == Typed(ty) || detail == Failure && p.is_failure_record(ty))
                        .then_some(())
                }
                List | Optional if detail == Empty => return Some(()),
                List | Optional => {
                    if let Some(limit) = p.list_maximum(ty) {
                        (self.maximum(p, detail)? <= limit.get()).then_some(())?;
                    }
                    value = self.element(p, detail)?;
                    ty = row.elem?;
                }
                _ => return Some(()),
            }
        }
        None
    }

    /// Only a list producer needs computed containers and string domains.
    fn common<const PRODUCERS: bool>(
        &mut self,
        p: &Plan,
        a: Operand,
        b: Operand,
        producer: bool,
    ) -> Option<Operand> {
        if PRODUCERS && producer {
            self.combine(p, a, b)
        } else if a == b {
            Some(a)
        } else {
            (a.0 == b.0 && matches!(a.0, Number | String)).then_some((a.0, Plain))
        }
    }

    /// Both arms must supply the same stack shape at a branch target.
    fn join<const PRODUCERS: bool, const TRACE: bool>(
        &mut self,
        p: &Plan,
        stack: &mut [Operand],
        other: &[Operand],
        producer: bool,
    ) -> Option<()> {
        (stack.len() == other.len()).then_some(())?;
        for (value, &incoming) in stack.iter_mut().zip(other) {
            // An implied style can choose between a number and a named length.
            // Only the string arm has an origin for the linker to follow.
            *value = match (TRACE, value.0, incoming.0) {
                (true, String, Number) => *value,
                (true, Number, String) => incoming,
                _ => self.common::<PRODUCERS>(p, *value, incoming, producer)?,
            };
        }
        Some(())
    }

    /// Find a common shape for two results, retaining nominal record types.
    pub fn combine(&mut self, p: &Plan, a: Operand, b: Operand) -> Option<Operand> {
        self.merge(p, a, b, super::MAX_VALUE_DEPTH)
    }

    fn merge(&mut self, p: &Plan, a: Operand, b: Operand, depth: u32) -> Option<Operand> {
        if a == b || b == NO_ITEM {
            return Some(a);
        }
        if a == NO_ITEM {
            return Some(b);
        }
        (a.0 == b.0).then_some(())?;
        match (a.0, a.1, b.1) {
            (Number, ..) => Some((Number, Plain)),
            (String, Plain, _) | (String, _, Plain) => Some((String, Plain)),
            (String, x, y) => {
                self.choices.push((x, y));
                Some((String, Choice(self.choices.len() - 1)))
            }
            (Record, Failure, Typed(ty)) | (Record, Typed(ty), Failure) => {
                p.is_failure_record(ty).then_some((Record, Typed(ty)))
            }
            (List | Optional, Empty, _) => Some(b),
            (List | Optional, _, Empty) => Some(a),
            (kind @ (List | Optional), x, y) => {
                let depth = depth.checked_sub(1)?;
                let max = self
                    .maximum(p, x)
                    .zip(self.maximum(p, y))
                    .map(|(u, v)| u.max(v));
                let element = self.merge(p, self.element(p, x)?, self.element(p, y)?, depth)?;
                Some((kind, self.wrap(element, max)))
            }
            _ => None,
        }
    }

    /// Check a list, record or option constructor before consuming its operands.
    pub(super) fn construct(
        &mut self,
        p: &Plan,
        op: Op,
        arg: u64,
        stack: &mut Vec<Operand>,
    ) -> Option<Operand> {
        let inputs = |count| stack.get(stack.len().checked_sub(count)?..);
        let (count, value) = match op {
            Op::None => (0, (Optional, Empty)),
            Op::Some => (1, (Optional, self.payload(*stack.last()?))),
            Op::Record => {
                let ty = TypesId(u32::try_from(arg).ok()?);
                let row = p.types.get(ty.0 as usize)?;
                (row.kind == Record).then_some(())?;
                let n = row.fields.len as usize;
                for (&input, field) in inputs(n)?.iter().zip(row.fields.iter()) {
                    self.assign(p, input, p.field(field).ty)?;
                }
                (n, (Record, Typed(ty)))
            }
            Op::List => {
                let n = usize::try_from(arg).ok()?;
                let mut items = inputs(n)?.iter().copied();
                let detail = match items.next() {
                    Some(first) => {
                        let common = items.try_fold(first, |a, b| self.combine(p, a, b))?;
                        let payload = self.wrap(common, Some(u32::try_from(n).ok()?));
                        // A literal can contain lists of unequal length. Use
                        // their sum for flat before the join loses that fact.
                        if let (List, Nested(index)) = (common.0, payload) {
                            self.nested[index].flattened = inputs(n)?
                                .iter()
                                .try_fold(0u32, |sum, v| sum.checked_add(self.maximum(p, v.1)?));
                        }
                        payload
                    }
                    None => Empty,
                };
                (n, (List, detail))
            }
            _ => return None,
        };
        stack.truncate(stack.len() - count);
        Some(value)
    }

    fn simple(&self, p: &Plan, value: Operand) -> Option<Operand> {
        if value.0 == List && value.1 != Empty {
            let (kind, _) = self.element(p, value.1)?;
            return Some((List, Scalar(kind)));
        }
        Some(value)
    }

    fn limit(&mut self, p: &Plan, value: Operand, maximum: Option<u32>) -> Option<Operand> {
        let (List, item) = value else { return None };
        if item == Empty {
            return Some((List, Empty));
        }
        Some((List, self.wrap(self.element(p, item)?, maximum)))
    }

    /// Check argument shapes in wire order. Only a successful call consumes
    /// stack entries. The evaluator checks value constraints such as lengths.
    pub(super) fn call(
        &mut self,
        p: &Plan,
        call: Stdlib,
        stack: &mut Vec<Operand>,
    ) -> Option<Operand> {
        use Stdlib::*;
        let start = stack.len().checked_sub(call.arity())?;
        if stack[start..].contains(&NO_ITEM) {
            stack.truncate(start);
            return Some(NO_ITEM);
        }
        let mut args = stack.iter().rev().copied();
        let mut take = |kind| args.next().filter(|v| v.0 == kind).map(|v| v.1);
        let count = |n| match n {
            Constant(k) | Upper(k) => Some(k),
            _ => None,
        };
        let result = match call {
            First => (Optional, take(List)?),
            At => {
                take(Number)?;
                (Optional, take(List)?)
            }
            Slice => {
                // A negative end is relative to the end of the list.
                let end = match take(Number)? {
                    Constant(n) => Some(n),
                    _ => None,
                };
                let start = take(Number)?;
                match args.next()? {
                    (String, _) => (String, Plain),
                    list @ (List, item) => {
                        let cap =
                            |k: u32| k.saturating_sub(if let Constant(n) = start { n } else { 0 });
                        let max = end.into_iter().chain(self.maximum(p, item)).min().map(cap);
                        self.limit(p, list, max)?
                    }
                    _ => return None,
                }
            }
            SortBy => {
                take(Bool)?;
                matches!(
                    self.simple(p, (List, take(List)?))?.1,
                    Scalar(String | Number) | Empty
                )
                .then_some(())?;
                (List, take(List)?)
            }
            Concat => {
                let (x, y) = (take(List)?, take(List)?);
                let both = self.combine(p, (List, x), (List, y))?;
                let max = self
                    .maximum(p, x)
                    .zip(self.maximum(p, y))
                    .and_then(|(a, b)| a.checked_add(b));
                self.limit(p, both, max)?
            }
            Flat => match take(List)? {
                Empty => (List, Empty),
                detail => {
                    let inner = self.element(p, detail)?;
                    let max = match detail {
                        Nested(i) => self.nested.get(i)?.flattened,
                        _ => None,
                    }
                    .or_else(|| {
                        self.maximum(p, detail)?
                            .checked_mul(self.maximum(p, inner.1)?)
                    });
                    self.limit(p, inner, max)?
                }
            },
            Join => {
                take(String)?;
                matches!(
                    self.simple(p, (List, take(List)?))?.1,
                    Scalar(Number | Bool | String) | Empty
                )
                .then_some(())?;
                (String, Plain)
            }
            Length | IsEmpty => {
                let (List | String, value) = args.next()? else {
                    return None;
                };
                if call == Length {
                    (Number, self.maximum(p, value).map_or(Plain, Upper))
                } else {
                    (Bool, Plain)
                }
            }
            ToString if matches!(args.next()?.0, Bool | Number | String) => (String, Plain),
            IndexOf | Includes => {
                let needle = args.next()?.0;
                matches!(needle, Bool | Number | String).then_some(())?;
                match self.simple(p, args.next()?)? {
                    (String, _) if needle == String => {}
                    (List, Scalar(item)) if item == needle => {}
                    (List, Empty) => {}
                    _ => return None,
                }
                (if call == Includes { Bool } else { Number }, Plain)
            }
            _ => {
                let result = call.fixed_result(p, || self.simple(p, args.next()?))?;
                let inputs = &stack[args.len()..];
                match (call, inputs) {
                    (Range, [(_, n)]) => self.limit(p, result, count(*n))?,
                    (Min, _) => (
                        Number,
                        inputs
                            .iter()
                            .filter_map(|x| count(x.1))
                            .min()
                            .map_or(Plain, Upper),
                    ),
                    _ => result,
                }
            }
        };
        stack.truncate(args.len());
        Some(result)
    }
}

pub(crate) fn router(p: &Plan) -> Option<Detail> {
    Some(Typed(p.slot(p.router?).ty))
}

pub(crate) fn entry(p: &Plan) -> Option<Detail> {
    let element = |ty, name| {
        let index = p.field_index(ty, name)?;
        let field = p.type_(ty).fields.iter().nth(index)?;
        p.type_(p.field(field).ty).elem
    };
    let tab = element(p.slot(p.router?).ty, "tabs")?;
    Some(Typed(element(tab, "stack")?))
}
