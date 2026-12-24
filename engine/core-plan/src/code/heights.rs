//! Authored operands of open line heights. These are candidates to link,
//! never a proof that the live value is one of them.
use super::{domain, MAX_CHOICE_DEPTH};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    vec,
    vec::Vec,
};
use exact_plan::{ActionsRow, BindingsRow, Code, Opcode as Op, Plan, SlotsId, Stdlib, Value};

// A write range can overlap another range. Index physical writes once per
// slot and visit each distinct body that writes it once.
pub(super) struct Writers {
    targets: Vec<u32>,
    seen: BTreeSet<(u32, u32)>,
}

impl Writers {
    pub(super) fn new(p: &Plan, slot: SlotsId) -> Self {
        let targets = p
            .writes
            .iter()
            .enumerate()
            .filter_map(|(i, w)| (w.slot == slot).then_some(i as u32))
            .collect();
        Self {
            targets,
            seen: BTreeSet::new(),
        }
    }

    pub(super) fn includes(&mut self, action: &ActionsRow) -> bool {
        let (range, code) = (action.writes, action.body);
        let at = self.targets.partition_point(|&i| i < range.start);
        self.targets
            .get(at)
            .is_some_and(|&i| i - range.start < range.len)
            && self.seen.insert((code.offset, code.len))
    }
}

type Choices = Vec<(Value, bool)>;

pub(super) enum WriterUse {
    Required,
    Conditional,
}

impl crate::LineHeights {
    /// A live pixel suffix already has a reader. Whole literals in other
    /// expressions are linked separately.
    pub fn needs_writers(p: &Plan, b: &BindingsRow) -> bool {
        Self::writer_use(p, b).is_some()
    }

    pub(super) fn writer_use(p: &Plan, b: &BindingsRow) -> Option<WriterUse> {
        let code = domain::value_expr(p, b)?;
        let bytes = p.code_at(code);
        if crate::direct(&bytes, Op::LoadSlot).is_some() {
            return Some(WriterUse::Required);
        }
        let mut pixels = false;
        let mut load = false;
        let mut choice = None;
        let mut literal = None;
        let mut next = Some(0);
        for i in super::Scan::instructions(&bytes) {
            if i.op == Op::BindLocal || i.op == Op::Concat && !pixels {
                return Some(WriterUse::Required);
            }
            pixels = i.op == Op::Str && p.str(exact_plan::StrId(i.args[0] as u32)) == "px";
            // Until the first live branch there is only one path. After it,
            // a jump can supply a guard from outside the preceding instruction.
            if let Some(start) = next {
                if i.pc < start {
                    continue;
                }
                let target = i.args[0] as usize;
                next = match i.op {
                    Op::Jump => Some(target),
                    Op::JumpIfFalse => literal.map(|yes| if yes { 0 } else { target }),
                    Op::JumpIfNone | Op::Map | Op::Filter => None,
                    _ => next,
                };
                literal = (i.op == Op::Bool).then_some(i.args[0] != 0);
            }
            // A jump can join a nested guard before the height is chosen.
            if load && exact_plan::bytecode::returns_value(&bytes, i.pc) == Some(true) {
                choice = Some(WriterUse::Conditional);
            }
            load = matches!(i.op, Op::LoadSlot | Op::LoadDerive);
        }
        choice
    }

    /// Only a complete set of operands can account for a partial length
    /// in the binding's own expression.
    pub fn covers_fragments(p: &Plan, b: &BindingsRow) -> bool {
        Self::needs_writers(p, b) && open(p, b).is_some_and(|(_, complete)| complete)
    }
}

pub(super) fn open(p: &Plan, b: &BindingsRow) -> Option<(Choices, bool)> {
    let code = domain::value_expr(p, b)?;
    let mut reads = Reads {
        remaining: (p.code_len() + p.actions.len() + p.writes.len()).saturating_mul(8),
        ..Default::default()
    };
    if let Some(id) = crate::direct(&p.code_at(code), Op::LoadSlot) {
        let values = reads.load(p, true, id)?;
        return Some((Rc::unwrap_or_clone(values), !reads.partial));
    }
    let values = reads.body(p, code, None)?;
    Some((values, !reads.partial))
}

#[derive(Default)]
struct Reads {
    remaining: usize,
    partial: bool,
    cycles: usize,
    cache: BTreeMap<(bool, u32), Rc<Choices>>,
    active: BTreeSet<(bool, u32)>,
}

// A guard or a discarded argument never needs its slot's writers.
#[derive(Clone, PartialEq)]
enum Input {
    Load(bool, u32),
    Values(Rc<Choices>),
    Unknown,
}

#[derive(Default, Clone, PartialEq)]
struct Path {
    locals: Vec<Input>,
    stack: Vec<Input>,
}

impl Reads {
    fn charge(&mut self, n: usize) -> Option<()> {
        self.remaining = self.remaining.checked_sub(n)?;
        Some(())
    }

    fn resolve(&mut self, p: &Plan, input: Input) -> Option<Rc<Choices>> {
        match input {
            Input::Load(slot, id) => self.load(p, slot, id),
            Input::Values(values) => Some(values),
            Input::Unknown => {
                self.partial = true;
                Some(Rc::default())
            }
        }
    }

    fn load(&mut self, p: &Plan, slot: bool, id: u32) -> Option<Rc<Choices>> {
        let key = (slot, id);
        if let Some(result) = self.cache.get(&key) {
            return Some(result.clone());
        }
        if self.active.len() == MAX_CHOICE_DEPTH || !self.active.insert(key) {
            self.cycles += 1;
            self.partial = true;
            return Some(Rc::default());
        }
        let before = self.cycles;
        let mut values = Vec::new();
        if slot && p.router != Some(SlotsId(id)) {
            let slot = SlotsId(id);
            self.partial |= p.slot(slot).owner.is_some() || domain::external_slot(p, slot);
            values = self.body(p, p.slot(slot).init, None)?;
            self.charge(p.actions.len() + p.writes.len())?;
            let mut writers = Writers::new(p, slot);
            for action in p.actions.iter().filter(|a| writers.includes(a)) {
                values.extend(self.body(p, action.body, Some(id))?);
            }
        } else if let Some(code) = domain::alternative_body(p, id).filter(|_| !slot) {
            values = self.body(p, code, None)?;
        } else {
            self.partial = true;
        }
        let mut seen = BTreeSet::new();
        let mut distinct = Vec::new();
        for (v, initial) in &values {
            self.charge(1 + v.text_len() / 32)?;
            if seen.insert((v.as_str(), v.as_number().map(f64::to_bits))) {
                distinct.push((v.clone(), *initial));
            }
        }
        self.active.remove(&key);
        let result = Rc::new(distinct);
        // A recursive read is valid only on the path that cut the cycle.
        if before == self.cycles {
            self.cache.insert(key, result.clone());
        }
        Some(result)
    }

    fn body(&mut self, p: &Plan, code: Code, writer: Option<u32>) -> Option<Choices> {
        self.charge(code.len as usize)?;
        let bytes = p.code_at(code);
        let mut reader = exact_plan::bytes::Reader::new(&bytes);
        let mut paths = vec![Path::default()];
        let mut branches = BTreeMap::<usize, Vec<Path>>::new();
        let mut output = Vec::new();
        while !reader.is_empty() {
            if let Some(incoming) = branches.remove(&reader.position()) {
                for path in incoming {
                    if !paths.contains(&path) {
                        (paths.len() < MAX_CHOICE_DEPTH).then_some(())?;
                        paths.push(path);
                    }
                }
            }
            let (op, [arg, ..]) = exact_core_eval::instruction(&mut reader).ok()?;
            let id = arg as usize;
            if op == Op::Jump {
                branches.entry(id).or_default().append(&mut paths);
                continue;
            }
            if matches!(op, Op::Map | Op::Filter) {
                reader.bytes(id.checked_sub(reader.position())?).ok()?;
            }
            for Path { locals, stack } in &mut paths {
                match op {
                    Op::Str | Op::Number => {
                        let v = domain::literal(p, op, arg)?;
                        self.charge(v.text_len() / 32)?;
                        stack.push(Input::Values(Rc::new(vec![(v, true)])));
                    }
                    Op::LoadSlot | Op::LoadDerive => {
                        stack.push(Input::Load(op == Op::LoadSlot, id as u32))
                    }
                    Op::BindLocal => locals.push(stack.pop()?),
                    Op::DropLocal => {
                        locals.pop()?;
                    }
                    Op::LoadLocal => stack.push(locals.get(id)?.clone()),
                    // The absent arm pops the subject. Only the present arm
                    // can use its payload as a length or a fragment.
                    Op::None => stack.push(Input::Values(Rc::default())),
                    Op::Some | Op::Unwrap | Op::JumpIfNone => {}
                    Op::Return if writer.is_some() => {}
                    Op::StoreSlot if writer != Some(id as u32) => {
                        stack.pop()?;
                    }
                    Op::Pop | Op::JumpIfFalse => {
                        stack.pop()?;
                    }
                    Op::Return | Op::StoreSlot => {
                        let values = self.resolve(p, stack.pop()?)?;
                        self.charge(values.len())?;
                        output.extend(
                            values
                                .iter()
                                .map(|(v, initial)| (v.clone(), writer.is_none() && *initial)),
                        );
                    }
                    Op::Command
                    | Op::Send
                    | Op::Refresh
                    | Op::MoreResource
                    | Op::RetryResource
                    | Op::CallActionProp => stack.clear(),
                    Op::Concat => {
                        let right = self.resolve(p, stack.pop()?)?;
                        let left = self.resolve(p, stack.pop()?)?;
                        let mut joined = Vec::new();
                        self.charge(left.len())?;
                        for (a, first) in left.iter() {
                            for (b, second) in right.iter() {
                                self.charge(1 + (a.text_len() + b.text_len()) / 32)?;
                                let mut v = a.clone();
                                exact_core_eval::op::join_text(&mut v, b.clone(), 0).ok()?;
                                joined.push((v, *first && *second));
                            }
                        }
                        stack.push(Input::Values(Rc::new(joined)));
                    }
                    op if op == Op::Neg || op == Op::Call && arg == Stdlib::ToString as u64 => {
                        let mut values = self.resolve(p, stack.pop()?)?;
                        self.charge(values.len())?;
                        for (v, _) in Rc::make_mut(&mut values) {
                            *v = if op == Op::Neg {
                                Value::Number(-v.as_number()?)
                            } else {
                                exact_core_eval::calls::text_of(v)?
                            };
                        }
                        stack.push(Input::Values(values));
                    }
                    _ => {
                        let n = match op {
                            Op::Map | Op::Filter => 1,
                            Op::Call => Stdlib::from_wire(arg as u8)?.arity(),
                            Op::Record => {
                                p.type_(exact_plan::TypesId(id as u32)).fields.len as usize
                            }
                            Op::List => id,
                            Op::NativeProps => id.checked_mul(2)?,
                            _ => exact_core_eval::fixed_inputs(op)?,
                        };
                        stack.truncate(stack.len().checked_sub(n)?);
                        stack.push(Input::Unknown);
                    }
                }
            }
            if matches!(op, Op::JumpIfFalse | Op::JumpIfNone) {
                for path in &paths {
                    self.charge(path.stack.len() + path.locals.len())?;
                }
                branches.entry(id).or_default().extend_from_slice(&paths);
            }
        }
        Some(output)
    }
}
