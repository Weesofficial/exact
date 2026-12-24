use super::values::{prefer, Form, Literal, Op, Quantity, Remedy, Value, ONE, ZERO};
use super::{Input, Pass};
use crate::sharing::FnvBuildHasher;
use exact_plan::bytes::Reader;
use exact_plan::{
    ActionsId, ArmsId, Code, DerivesId, Opcode, Operand, Plan, RegionKind, RegionsId, ResourcesId,
    SlotsId, Stdlib, StrId, TypesId,
};
use std::collections::HashMap;

pub(super) const MAX_SNAPSHOT: usize = 256;

#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub(super) region: RegionsId,
    pub(super) item: Value,
    pub(super) index: Value,
    pub(super) bound: Value,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Scope<'a> {
    pub(super) action: Option<ActionsId>,
    pub(super) frames: &'a [Frame],
    pub(super) member: Option<(ResourcesId, Value)>,
    pub(super) previous_cursor: Option<usize>,
    pub(super) code_offset: u32,
}

#[derive(Clone, Copy)]
pub(super) struct Evaluation {
    pub(super) value: Value,
    pub(super) steps: Quantity,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ScopeKey {
    Root,
    Row(RegionsId),
    Action(ActionsId),
    Member(ResourcesId),
    Continuation(ResourcesId),
}

impl Scope<'_> {
    fn key(self) -> ScopeKey {
        if let Some(action) = self.action {
            ScopeKey::Action(action)
        } else if let Some((resource, _)) = self.member {
            if self.previous_cursor.is_some() {
                ScopeKey::Continuation(resource)
            } else {
                ScopeKey::Member(resource)
            }
        } else if let Some(frame) = self.frames.last() {
            ScopeKey::Row(frame.region)
        } else {
            ScopeKey::Root
        }
    }
}

/// An interned body has one reading if it uses no parameter or frame.
/// A contextual body has one reading per scope that uses it.
#[derive(Default)]
pub(super) struct Cached {
    scopes: HashMap<ScopeKey, Result<Evaluation, Input>, FnvBuildHasher>,
    general: Option<Result<Evaluation, Input>>,
}

#[derive(Clone, Default)]
struct State {
    stack: Vec<Value>,
    locals: Vec<Value>,
    steps: Quantity,
}

impl State {
    fn take(&mut self, n: usize) -> Option<Vec<Value>> {
        let at = self.stack.len().checked_sub(n)?;
        Some(self.stack.split_off(at))
    }

    fn discard(&mut self, n: usize) -> Option<()> {
        self.stack.truncate(self.stack.len().checked_sub(n)?);
        Some(())
    }

    fn size(&self) -> usize {
        self.stack.len() + self.locals.len()
    }
}

struct Instruction {
    op: Opcode,
    args: [u32; 3],
    number: f64,
}

impl Instruction {
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        let op = Opcode::from_wire(r.u8().ok()?)?;
        let mut args = [0; 3];
        let mut number = 0.0;
        for (arg, ty) in args.iter_mut().zip(op.operands()) {
            *arg = match ty {
                Operand::U8 | Operand::Enum(_) => r.u8().ok()?.into(),
                Operand::U16 => r.u16().ok()?.into(),
                Operand::U32 | Operand::Str | Operand::Idx(_) => r.u32().ok()?,
                Operand::F64 => {
                    number = r.f64().ok()?;
                    0
                }
            };
        }
        Some(Self { op, args, number })
    }
}

/// One direct true arm can bound a loop over the very slot the guard read.
pub(super) fn guarded_length(plan: &Plan, arm: Option<ArmsId>, list: Code) -> Option<u64> {
    let arm = arm?;
    let guard = plan.region(plan.arm(arm).region);
    if guard.kind != RegionKind::When || guard.arms.iter().next()? != arm {
        return None;
    }

    let mut list = Reader::new(plan.code(list));
    let slot = Instruction::read(&mut list)?;
    if slot.op != Opcode::LoadSlot || !return_at_end(&mut list) {
        return None;
    }

    let mut body = Reader::new(plan.code(guard.subject));
    let read = Instruction::read(&mut body)?;
    let length = Instruction::read(&mut body)?;
    let constant = Instruction::read(&mut body)?;
    let compare = Instruction::read(&mut body)?;
    if !return_at_end(&mut body)
        || read.op != Opcode::LoadSlot
        || read.args[0] != slot.args[0]
        || length.op != Opcode::Call
        || Stdlib::from_wire(length.args[0] as u8)? != Stdlib::Length
        || constant.op != Opcode::Number
        || !(0.0..=(u32::MAX as f64)).contains(&constant.number)
    {
        return None;
    }

    match compare.op {
        Opcode::Le => Some(constant.number.floor() as u64),
        Opcode::Lt => Some((constant.number.ceil() as u64).saturating_sub(1)),
        _ => None,
    }
}

fn return_at_end(body: &mut Reader<'_>) -> bool {
    Instruction::read(body).is_some_and(|ins| ins.op == Opcode::Return) && body.is_empty()
}

impl Pass<'_> {
    pub(super) fn evaluate(&mut self, code: Code, scope: Scope<'_>) -> Evaluation {
        if code.len == 0 {
            return Evaluation {
                steps: ZERO,
                value: self.opaque(Input::PlanValue),
            };
        }
        let key = (code.offset, code.len);
        let scope_key = scope.key();
        self.graph.count(1);
        let cached = self.code_cache.get(&key);
        let previous = cached.and_then(|cache| {
            cache
                .general
                .or_else(|| cache.scopes.get(&scope_key).copied())
        });
        let result = match previous {
            Some(answer) => answer,
            None => {
                #[cfg(test)]
                let scope = if matches!(self.seed, super::tests::Seed::UnscopedThird)
                    && cached.is_some_and(|cache| cache.scopes.len() >= 2)
                {
                    Scope::default()
                } else {
                    scope
                };
                let mut reads_scope = false;
                let mut reader = Reader::new(self.plan.code(code));
                let scope = Scope {
                    code_offset: code.offset,
                    ..scope
                };
                self.analysis_limit = None;
                let answer = self
                    .block(
                        &mut reader,
                        code.len as usize,
                        scope,
                        State::default(),
                        0,
                        &mut reads_scope,
                    )
                    .ok_or_else(|| {
                        self.analysis_limit
                            .take()
                            .unwrap_or(Input::AnalysisIncomplete)
                    });
                let cached = self.code_cache.entry(key).or_default();
                if reads_scope {
                    cached.scopes.insert(scope_key, answer);
                } else {
                    cached.general = Some(answer);
                }
                answer
            }
        };
        result.unwrap_or_else(|reason| self.unknown_evaluation(scope.action, reason))
    }

    fn unknown_evaluation(&mut self, action: Option<ActionsId>, reason: Input) -> Evaluation {
        if let Some(action) = action {
            for write in self.plan.action(action).writes.iter() {
                self.graph.count(1);
                let slot = self.plan.write(write).slot;
                let value = self.opaque(Input::Slot(slot));
                self.record_write(slot, value);
            }
        }
        let value = self.opaque(reason);
        Evaluation {
            value,
            steps: value.size,
        }
    }

    fn merge(&mut self, mut a: State, b: State) -> Option<State> {
        if a.stack.len() != b.stack.len() || a.locals.len() != b.locals.len() {
            return None;
        }
        if a.size() > MAX_SNAPSHOT {
            self.analysis_limit = Some(Input::AnalysisSnapshotLimit);
            return None;
        }
        self.graph.count(a.size());
        a.steps = self.graph.pair(Op::Maximum, a.steps, b.steps);
        for (a, b) in a
            .stack
            .iter_mut()
            .chain(&mut a.locals)
            .zip(b.stack.into_iter().chain(b.locals))
        {
            *a = self.join(*a, b);
        }
        Some(a)
    }

    fn arrival(
        &mut self,
        targets: &mut Vec<(usize, State)>,
        target: usize,
        state: State,
    ) -> Option<()> {
        // The next forward jump is last, so ordinary instructions only
        // inspect that target even inside nested branches.
        match targets.binary_search_by(|(pc, _)| target.cmp(pc)) {
            Ok(pos) => {
                let previous = std::mem::take(&mut targets[pos].1);
                targets[pos].1 = self.merge(previous, state)?;
            }
            Err(pos) => targets.insert(pos, (target, state)),
        }
        Some(())
    }

    fn join_at(
        &mut self,
        targets: &mut Vec<(usize, State)>,
        pc: usize,
        state: &mut Option<State>,
    ) -> Option<()> {
        if targets.last().is_some_and(|(target, _)| *target == pc) {
            let (_, arrived) = targets.pop()?;
            *state = Some(match state.take() {
                Some(previous) => self.merge(previous, arrived)?,
                None => arrived,
            });
        }
        Some(())
    }

    fn block(
        &mut self,
        reader: &mut Reader<'_>,
        end: usize,
        scope: Scope<'_>,
        state: State,
        depth: usize,
        reads_scope: &mut bool,
    ) -> Option<Evaluation> {
        let mut state = Some(state);
        let mut targets: Vec<(usize, State)> = Vec::new();
        let mut returned: Option<Value> = None;
        let mut returned_steps = ZERO;
        while reader.position() < end {
            let pc = reader.position();
            self.join_at(&mut targets, pc, &mut state)?;
            self.graph.count(1);
            #[cfg(test)]
            if matches!(self.seed, super::tests::Seed::Rescan) {
                let mut replay = reader.clone();
                for byte in replay.bytes(end - pc).ok()? {
                    std::hint::black_box(byte);
                    self.graph.count(1);
                }
            }
            let ins = Instruction::read(reader)?;
            let Some(work) = state.as_mut() else { continue };
            let [a, b, c] = ins.args;
            let value = match ins.op {
                Opcode::Jump => {
                    self.arrival(&mut targets, a as usize, state.take()?)?;
                    continue;
                }
                Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                    if ins.op == Opcode::JumpIfFalse {
                        work.stack.pop()?;
                    }
                    if work.size() > MAX_SNAPSHOT {
                        self.analysis_limit = Some(Input::AnalysisSnapshotLimit);
                        return None;
                    }
                    self.graph.count(work.size());
                    self.arrival(&mut targets, a as usize, work.clone())?;
                    continue;
                }
                Opcode::Return => {
                    returned_steps = self.graph.pair(Op::Maximum, returned_steps, work.steps);
                    if depth > 0 {
                        state = None;
                        continue;
                    }
                    let v = work.stack.pop().unwrap_or_else(|| self.other());
                    returned = Some(match returned {
                        Some(old) => self.join(old, v),
                        None => v,
                    });
                    state = None;
                    continue;
                }
                Opcode::Map | Opcode::Filter => {
                    self.note_iteration(scope, pc);
                    let subject = work.stack.pop()?;
                    let item = self.element(subject);
                    let index = Value::measured(subject.size, Form::Nonnegative, subject.input);
                    let callback_end = a as usize;
                    if callback_end > end {
                        return None;
                    }
                    if depth >= 64 {
                        self.analysis_limit = Some(Input::AnalysisCallbackLimit);
                        return None;
                    }
                    if work.locals.len() > MAX_SNAPSHOT - 2 {
                        self.analysis_limit = Some(Input::AnalysisSnapshotLimit);
                        return None;
                    }
                    self.graph.count(work.locals.len());
                    let mut locals = work.locals.clone();
                    locals.extend([item, index]);
                    let inner = self.block(
                        reader,
                        callback_end,
                        scope,
                        State {
                            stack: Vec::new(),
                            locals,
                            steps: ZERO,
                        },
                        depth + 1,
                        reads_scope,
                    )?;
                    let per_item = self.graph.pair(Op::Sum, ONE, inner.steps);
                    let length = self.graph.charge(subject.size, Remedy::List);
                    let charge = self.callback_steps(length, per_item);
                    work.steps = self.graph.pair(Op::Sum, work.steps, charge);
                    let output = if ins.op == Opcode::Map {
                        inner.value
                    } else {
                        item
                    };
                    self.list(subject.size, output, subject.input)
                }
                Opcode::Number => self.number(ins.number),
                Opcode::Str => self.text(StrId(a)),
                Opcode::Bool | Opcode::Unit => self.other(),
                Opcode::None => Value::measured(ZERO, Form::Absent, Input::PlanValue),
                Opcode::Some => {
                    let v = work.stack.pop()?;
                    self.option(v)
                }
                Opcode::Unwrap => {
                    let v = work.stack.pop()?;
                    self.element(v)
                }
                Opcode::LoadSlot => self.slot(SlotsId(a)),
                Opcode::LoadResource => self.resource(ResourcesId(a)),
                Opcode::LoadDerive => {
                    let id = DerivesId(a);
                    if self.plan.derive(id).unsettled {
                        work.steps =
                            self.graph
                                .pair(Op::Sum, work.steps, self.derives[a as usize].steps);
                    }
                    self.derives[a as usize].value
                }
                Opcode::LoadParam => {
                    *reads_scope = true;
                    match (a, scope.member, scope.previous_cursor) {
                        (0, Some((_, value)), _) => value,
                        (1, _, Some(i)) => self.values[i],
                        _ => self.parameter(scope.action, a as u16),
                    }
                }
                Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound => {
                    *reads_scope = true;
                    let n = scope.frames.len();
                    match n
                        .checked_sub(a as usize + 1)
                        .and_then(|i| scope.frames.get(i))
                    {
                        Some(frame) => match ins.op {
                            Opcode::LoadIndex => frame.index,
                            Opcode::LoadItem => frame.item,
                            _ => frame.bound,
                        },
                        None => self.opaque(Input::Row(None)),
                    }
                }
                Opcode::Field => {
                    let v = work.stack.pop()?;
                    self.field(v, a as usize)
                }
                Opcode::Record => {
                    let fields = self.plan.type_(TypesId(a)).fields.len as usize;
                    let values = work.take(fields)?;
                    self.record(values)
                }
                Opcode::List => {
                    let values = work.take(a as usize)?;
                    self.graph.count(values.len());
                    let mut items = values.into_iter();
                    let item = match items.next() {
                        Some(first) => items.fold(first, |a, b| self.join(a, b)),
                        None => Value::measured(ZERO, Form::EmptyItem, Input::PlanValue),
                    };
                    let size = self.graph.number(u64::from(a));
                    self.list(size, item, item.input)
                }
                Opcode::NativeProps => {
                    work.discard(2 * a as usize)?;
                    self.unknown(Form::Text, Input::PlanValue)
                }
                Opcode::Add
                | Opcode::Sub
                | Opcode::Mul
                | Opcode::Div
                | Opcode::Rem
                | Opcode::Concat => {
                    let right = work.stack.pop()?;
                    let left = work.stack.pop()?;
                    self.binary(ins.op, left, right)
                }
                Opcode::Neg => {
                    let v = work.stack.pop()?;
                    match v.number() {
                        Some(n) => self.number(-n),
                        None => self.project(v, Form::Number),
                    }
                }
                Opcode::Eq | Opcode::Ne | Opcode::Lt | Opcode::Le | Opcode::Gt | Opcode::Ge => {
                    work.discard(2)?;
                    self.other()
                }
                Opcode::Not => {
                    work.discard(1)?;
                    self.other()
                }
                Opcode::Call => {
                    let f = Stdlib::from_wire(a as u8)?;
                    let args = work.take(f.arity())?;
                    let (result, iterates) = self.call(f, &args);
                    if iterates {
                        self.note_iteration(scope, pc);
                    }
                    work.steps = self.graph.pair(Op::Sum, work.steps, result.steps);
                    result.value
                }
                Opcode::StoreSlot => {
                    let v = work.stack.pop()?;
                    self.record_write(SlotsId(a), v);
                    continue;
                }
                // The pass visits a bound action at its declaration.
                Opcode::Command | Opcode::Send | Opcode::CallActionProp => {
                    work.discard(if ins.op == Opcode::Send {
                        c as usize
                    } else {
                        b as usize
                    })?;
                    continue;
                }
                Opcode::Pop => {
                    work.stack.pop()?;
                    continue;
                }
                Opcode::BindLocal => {
                    work.locals.push(work.stack.pop()?);
                    continue;
                }
                Opcode::LoadLocal => *work.locals.get(a as usize)?,
                Opcode::DropLocal => {
                    work.locals.pop()?;
                    continue;
                }
                Opcode::Refresh | Opcode::MoreResource | Opcode::RetryResource => continue,
                Opcode::PendingResource
                | Opcode::PendingMutation
                | Opcode::FailedResource
                | Opcode::FailedMutation
                | Opcode::HasMoreResource
                | Opcode::CappedResource
                | Opcode::PendingMoreResource
                | Opcode::FailedMoreResource
                | Opcode::CurrentResource => self.other(),
                Opcode::FailureResource | Opcode::FailureMoreResource => {
                    self.opaque(Input::Reply(ResourcesId(a)))
                }
                Opcode::FailureMutation => self.opaque(Input::Mutation(exact_plan::MutationsId(a))),
                // A compiled-once body is read at its call, its arguments as its locals,
                // as if it were written there.
                Opcode::CallFn => {
                    let row = self.plan.functions.get(a as usize)?;
                    self.visit_expression(super::Kind::Function, u64::from(a));
                    let locals = work.take(usize::from(row.arity))?;
                    let mut body = Reader::new(self.plan.code(row.body));
                    let called = State {
                        locals,
                        ..State::default()
                    };
                    let len = row.body.len as usize;
                    let at = self.block(&mut body, len, scope, called, 0, reads_scope)?;
                    work.steps = self.graph.pair(Op::Sum, work.steps, at.steps);
                    at.value
                }
            };
            work.stack.push(value);
        }
        if reader.position() != end {
            return None;
        }
        self.join_at(&mut targets, end, &mut state)?;
        let completed = state.as_ref().map_or(ZERO, |work| work.steps);
        let steps = self.graph.pair(Op::Maximum, returned_steps, completed);
        let value = match (returned, state) {
            (Some(value), _) => value,
            (None, Some(work)) => work.stack.last().copied().unwrap_or_else(|| self.other()),
            (None, None) => self.other(),
        };
        Some(Evaluation { value, steps })
    }

    fn binary(&mut self, op: Opcode, a: Value, b: Value) -> Value {
        let input = prefer(a.input, b.input);
        if op == Opcode::Concat {
            let size = self.graph.pair(Op::Sum, a.size, b.size);
            return Value::measured(size, Form::Text, input);
        }
        if let (Some(a), Some(b)) = (a.number(), b.number()) {
            return self.number(match op {
                Opcode::Add => a + b,
                Opcode::Sub => a - b,
                Opcode::Mul => a * b,
                Opcode::Div => a / b,
                Opcode::Rem => a % b,
                _ => unreachable!(),
            });
        }
        if a.nonnegative() && b.nonnegative() {
            let op = match op {
                Opcode::Add => Some(Op::NumberSum),
                Opcode::Mul => Some(Op::NumberProduct),
                _ => None,
            };
            if let Some(op) = op {
                let size = self.graph.pair(op, a.size, b.size);
                return Value::measured(size, Form::Nonnegative, input);
            }
        }
        let influence = self.graph.pair(Op::Maximum, a.size, b.size);
        let size = self.graph.project(influence, input);
        Value::measured(size, Form::Number, input)
    }

    fn note_iteration(&mut self, scope: Scope<'_>, pc: usize) {
        if let Some(sites) = &mut self.iterations {
            sites.insert(scope.code_offset + pc as u32);
            self.graph.count(1);
        }
    }

    fn unknown_call(&mut self, form: Form, args: &[Value], fallback: Input) -> Value {
        let influence = args.iter().fold(ZERO, |bound, arg| {
            self.graph.pair(Op::Maximum, bound, arg.size)
        });
        let size = self.graph.project(influence, fallback);
        Value::measured(size, form, fallback)
    }

    fn call(&mut self, f: Stdlib, args: &[Value]) -> (Evaluation, bool) {
        use Stdlib::*;
        let first = args.first().copied().unwrap_or_else(|| self.other());
        let second = args.get(1).copied().unwrap_or_else(|| self.other());
        let input = args
            .iter()
            .fold(Input::PlanValue, |a, b| prefer(a, b.input));
        let mut steps = None;
        let value = match f {
            Range => {
                let count = match first.number() {
                    Some(n) if !n.is_finite() || n < 0.0 || n.fract() != 0.0 => {
                        self.graph.input(input)
                    }
                    _ => first.size,
                };
                steps = Some(count);
                let item = Value::measured(count, Form::Nonnegative, input);
                let size = self.graph.range_size(count);
                self.list(size, item, input)
            }
            Split => {
                let count = match (first.literal, second.literal) {
                    (_, Literal::Text(sep)) if self.plan.str(sep).is_empty() => first.size,
                    (Literal::Text(s), Literal::Text(sep)) => {
                        let s = self.plan.str(s);
                        let sep = self.plan.str(sep);
                        if s.len() < sep.len() {
                            ONE
                        } else {
                            self.graph.pair(Op::Sum, first.size, ONE)
                        }
                    }
                    _ => self.graph.pair(Op::Sum, first.size, ONE),
                };
                steps = Some(count);
                let item = Value::measured(first.size, Form::Text, input);
                self.list(count, item, input)
            }
            Join => {
                steps = Some(first.size);
                let item = self.element(first);
                let text = if self.kind(item) == Some(exact_plan::TypeKind::String) {
                    item.size
                } else {
                    let printed_scalar = self.graph.number(32);
                    self.graph.pair(Op::Maximum, item.size, printed_scalar)
                };
                let per_item = self.graph.pair(Op::Sum, text, second.size);
                let size = self.graph.pair(Op::Product, first.size, per_item);
                Value::measured(size, Form::Text, input)
            }
            Slice => {
                let start = second.number().filter(|n| n.is_finite()).map(f64::trunc);
                let exact_end = args
                    .get(2)
                    .and_then(|v| v.number())
                    .filter(|n| n.is_finite())
                    .map(f64::trunc);
                let mut size = first.size;
                // The end is absolute if nonnegative. A negative start
                // leaves at most its distance from the tail.
                if let Some(end) = exact_end.filter(|n| *n >= 0.0) {
                    let lower = start.filter(|n| *n >= 0.0).unwrap_or(0.0);
                    let cap = self.graph.number((end - lower).max(0.0) as u64);
                    size = self.graph.pair(Op::Minimum, size, cap);
                } else if let Some(end) = args.get(2).filter(|v| v.nonnegative()) {
                    size = self.graph.pair(Op::Minimum, size, end.size);
                }
                if let Some(start) = start.filter(|n| *n < 0.0) {
                    let cap = self.graph.number(-start as u64);
                    size = self.graph.pair(Op::Minimum, size, cap);
                }
                if first.uses_list(self.plan) {
                    steps = Some(size);
                }
                Value {
                    size,
                    literal: Literal::Other,
                    ..first
                }
            }
            Concat => {
                let size = self.graph.pair(Op::Sum, first.size, second.size);
                if first.uses_list(self.plan) {
                    steps = Some(size);
                    let item = self.element(first);
                    let more = self.element(second);
                    let item = self.join(item, more);
                    self.list(size, item, input)
                } else {
                    Value::measured(size, Form::Text, input)
                }
            }
            Flat => {
                let inner = self.element(first);
                let size = self.graph.pair(Op::Product, first.size, inner.size);
                steps = Some(self.graph.pair(Op::Sum, first.size, size));
                let item = self.element(inner);
                self.list(size, item, input)
            }
            Includes | IndexOf => {
                if first.uses_list(self.plan) {
                    steps = Some(first.size);
                }
                if f == IndexOf {
                    Value::measured(first.size, Form::Number, input)
                } else {
                    self.other()
                }
            }
            Sum => {
                steps = Some(first.size);
                let item = self.element(first);
                let size = self.graph.pair(Op::Product, first.size, item.size);
                Value::measured(size, Form::Number, input)
            }
            SortBy => first,
            Length => Value::measured(first.size, Form::Nonnegative, input),
            First | At => {
                let item = self.element(first);
                self.option(item)
            }
            Min | Max => {
                if let (Some(a), Some(b)) = (first.number(), second.number()) {
                    let result = if a.is_nan() || b.is_nan() {
                        f64::NAN
                    } else if f == Min {
                        if a.total_cmp(&b).is_le() {
                            a
                        } else {
                            b
                        }
                    } else if a.total_cmp(&b).is_ge() {
                        a
                    } else {
                        b
                    };
                    return (
                        Evaluation {
                            value: self.number(result),
                            steps: ZERO,
                        },
                        false,
                    );
                }
                let op = if f == Min { Op::Minimum } else { Op::Maximum };
                let size = self.graph.pair(op, first.size, second.size);
                Value::measured(size, Form::Number, input)
            }
            Floor | Round | Ceil => match first.number() {
                Some(n) => self.number(match f {
                    Floor => n.floor(),
                    Ceil => n.ceil(),
                    // Nearest with ties toward positive infinity, keeping -0.
                    Round if n.is_finite() => {
                        let floor = n.floor();
                        let result = if n - floor >= 0.5 { floor + 1.0 } else { floor };
                        if result == 0.0 {
                            result.copysign(n)
                        } else {
                            result
                        }
                    }
                    _ => n,
                }),
                None => Value::measured(first.size, Form::Number, input),
            },
            Sin | Cos => Value::measured(ONE, Form::Number, input),
            Trim => Value::measured(first.size, Form::Text, input),
            Stack => {
                let size = self.graph.input(Input::RouteStack);
                let entry = self.opaque(Input::Route);
                self.list(size, entry, Input::RouteStack)
            }
            Top | Open | Push | Replace | Back | Select | Go | Reset | Depth => {
                self.opaque(Input::Route)
            }
            Params | SearchParam => {
                let key = match second.literal {
                    Literal::Text(key) => Some(key),
                    _ => None,
                };
                if f == Params {
                    let input = Input::RouteParameter(key);
                    let size = self.graph.input(input);
                    let item = self.unknown(Form::Text, input);
                    self.list(size, item, input)
                } else {
                    self.unknown(Form::Text, Input::Query(key))
                }
            }
            Fragment => self.unknown(Form::Text, Input::Route),
            PerformanceNow => self.unknown(Form::Number, Input::Clock),
            IsEmpty | StartsWith | EndsWith => self.other(),
            ToString if self.kind(first) == Some(exact_plan::TypeKind::String) => first,
            ToString | FormatTime | FormatDate | FormatNumber | FormatDecimal | FormatDay
            | ToFixed | T | EncodeURIComponent | EncodeRouteSegment | ReplaceAll | EscapeHtml
            | ToLowerCase | ToUpperCase => self.unknown_call(Form::Text, args, input),
            Frame | Measure | RangeFrame | QuerySelectorAll | ElementsFromPoint
            | ElementFromPoint => self.opaque(Input::Geometry),
            SharedFiles => self.opaque(Input::SharedFiles),
            Map | Filter | CalendarDiff | ParseNumber => {
                self.unknown_call(Form::Unknown, args, input)
            }
        };
        let remedy = match f {
            Range => Remedy::Range,
            Split => Remedy::Split,
            Flat => Remedy::Flat,
            _ => Remedy::List,
        };
        (
            Evaluation {
                value,
                steps: self.graph.charge(steps.unwrap_or(ZERO), remedy),
            },
            steps.is_some(),
        )
    }
}
