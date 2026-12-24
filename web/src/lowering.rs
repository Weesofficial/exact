//! Standalone expressions over kept scalar slots. The web expression table
//! supplies the forms and helper definitions (LLP 1177.009).
use crate::diagnostic::reject_if;
use crate::{
    expr::{self, Disposition, Helpers},
    plan::Plan,
};
use exact_plan::bytecode::Instruction;
use exact_plan::{Code, Opcode, Stdlib, TypeKind, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

type Args = Vec<Rc<Expr>>;
type Checked<T> = Result<T, String>;

#[derive(Clone, PartialEq)]
pub(crate) enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    Slot(u32),
    Op(Opcode, Args),
    Function(Stdlib, Args),
    ArithmeticFn(String, Args),
    Choose(Rc<Expr>, Rc<Expr>, Rc<Expr>),
    Option(Option<Rc<Expr>>),
    All(Args),
    Fits(Args),
    CheckedConcat(Args),
    Temporary(usize, Rc<Expr>),
    List(Args),
    Parameter(Rc<Expr>, bool),
    Input,
    Unit,
}

impl Expr {
    fn visit(&self, visit: &mut impl FnMut(&Self)) {
        visit(self);
        match self {
            Self::Op(_, args)
            | Self::Function(_, args)
            | Self::ArithmeticFn(_, args)
            | Self::All(args)
            | Self::Fits(args)
            | Self::CheckedConcat(args)
            | Self::List(args) => {
                args.iter().for_each(|arg| arg.visit(visit));
            }
            Self::Choose(test, yes, no) => {
                test.visit(visit);
                yes.visit(visit);
                no.visit(visit);
            }
            Self::Option(Some(value)) => value.visit(visit),
            _ => {}
        }
    }

    pub fn slots(&self, into: &mut BTreeSet<u32>) {
        self.visit(&mut |expr| {
            if let Self::Slot(id) = expr {
                into.insert(*id);
            }
        });
    }

    pub fn helpers(&self, into: &mut Helpers) {
        self.visit(&mut |expr| match expr {
            Self::Fits(_) => *into = into.with(expr::Helper::StringExtent),
            Self::CheckedConcat(_) => *into = into.with(expr::Helper::CheckedConcat),
            Self::Function(f, args) => {
                if let (_, Some(helper)) = expr::call_form(*f, |i| args[i].known_value()) {
                    *into = into.with(helper);
                }
            }
            _ => {}
        });
    }

    pub fn arithmetic(&self) -> bool {
        match self {
            Self::ArithmeticFn(..) => true,
            Self::Op(Opcode::Add | Opcode::Sub | Opcode::Mul | Opcode::Div | Opcode::Rem, _) => {
                true
            }
            Self::Op(_, args) | Self::Function(_, args) => args.iter().any(|arg| arg.arithmetic()),
            Self::Choose(_, yes, no) => yes.arithmetic() || no.arithmetic(),
            Self::Option(Some(value))
            | Self::Temporary(_, value)
            | Self::Parameter(value, false) => value.arithmetic(),
            _ => false,
        }
    }

    pub fn finite_by_construction(&self) -> bool {
        // These bounds apply to every finite operand, including f64::MAX.
        let bounded =
            |value: &Expr, limit: f64| matches!(value, Self::Number(n) if n.abs() <= limit);
        match self {
            Self::Number(_) | Self::Slot(_) | Self::Option(None) | Self::Parameter(_, true) => true,
            Self::Temporary(_, value)
            | Self::Parameter(value, false)
            | Self::Option(Some(value)) => value.finite_by_construction(),
            Self::Choose(_, a, b) => a.finite_by_construction() && b.finite_by_construction(),
            Self::Op(Opcode::Neg, args) => args[0].finite_by_construction(),
            Self::Op(Opcode::Div | Opcode::Rem, args) => {
                matches!(&*args[1], Self::Number(n) if n.abs() >= 1.)
                    && args[0].finite_by_construction()
            }
            Self::Op(op @ (Opcode::Add | Opcode::Sub | Opcode::Mul), args) => {
                let limit = if *op == Opcode::Mul {
                    1.
                } else {
                    f64::from(u32::MAX)
                };
                args.iter().any(|v| bounded(v, limit))
                    && args.iter().all(|v| v.finite_by_construction())
            }
            Self::Function(Stdlib::Length | Stdlib::IndexOf, _) => true,
            _ => false,
        }
    }

    /// Routed locals check every join. For a head field we also know the
    /// slot types and can omit checks for bounded interpolations.
    pub(crate) fn extent_check(&self, head: Option<&Plan>) -> Option<Rc<Self>> {
        let check = |arg: &Rc<Self>| arg.extent_check(head);
        match self {
            Self::Op(_, args) | Self::Function(_, args) | Self::ArithmeticFn(_, args) => {
                let mut checks = args.iter().filter_map(check).collect::<Args>();
                if matches!(self, Self::Op(Opcode::Concat, _))
                    && (head.is_none()
                        || self
                            .text_bound(head)
                            .is_none_or(|n| n > exact_plan::strings::MAX_STRING))
                {
                    checks.push(Rc::new(Self::Fits(args.clone())));
                }
                if head.is_some()
                    && matches!(self, Self::Function(f, _) if expr::call_check(*f) == expr::CallCheck::StringExtent)
                {
                    checks.push(Rc::new(Self::Fits(vec![
                        Rc::new(self.clone()),
                        Rc::new(Self::Text(String::new())),
                    ])));
                }
                all(checks)
            }
            Self::Choose(test, yes, no) => all(check(test)
                .into_iter()
                .chain(branch_check(test, check(yes), check(no)))
                .collect()),
            Self::Option(Some(value)) => check(value),
            _ => None,
        }
    }

    fn text_bound(&self, head: Option<&Plan>) -> Option<usize> {
        match self {
            Self::Text(value) => Some(value.len()),
            // A numeric or boolean counter fits in 32 bytes, as in the region writer.
            Self::Function(Stdlib::ToString, args) => {
                let plan = head?;
                let Self::Slot(id) = *args[0] else {
                    return None;
                };
                let ty = plan.type_(plan.slots[id as usize].ty);
                matches!(ty.kind, TypeKind::Number | TypeKind::Bool).then_some(32)
            }
            Self::Temporary(_, value) => value.text_bound(head),
            Self::Choose(_, yes, no) => Some(yes.text_bound(head)?.max(no.text_bound(head)?)),
            Self::Op(Opcode::Concat, args) => args[0]
                .text_bound(head)?
                .checked_add(args[1].text_bound(head)?),
            _ => None,
        }
    }

    fn option(&self) -> bool {
        match self {
            Self::Option(_) => true,
            Self::Temporary(_, value) | Self::Parameter(value, _) => value.option(),
            Self::Choose(_, yes, no) => yes.option() || no.option(),
            _ => false,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s),
            _ => None,
        }
    }

    fn known_value(&self) -> Option<Value> {
        match self {
            Self::Number(value) => Some(Value::Number(*value)),
            Self::Text(value) => Some(Value::str(value)),
            Self::Bool(value) => Some(Value::Bool(*value)),
            _ => None,
        }
    }

    fn from_value(value: Value) -> Option<Self> {
        match value {
            Value::Number(value) if value.is_finite() => Some(Self::Number(value)),
            Value::Bool(value) => Some(Self::Bool(value)),
            value => value.as_str().map(|text| Self::Text(text.into())),
        }
    }

    pub fn initializer(plan: &Plan, code: Code) -> Checked<Self> {
        crate::plan::scalar_literal(plan, code)
            .or_else(|| crate::bindings::evaluate(plan, code))
            .and_then(Self::from_value)
            .ok_or_else(|| {
                // Preserve the specific diagnostic for an unsupported call.
                lower(plan, code)
                    .err()
                    .unwrap_or_else(|| "active state needs a constant scalar initializer".into())
            })
    }

    pub fn js(&self) -> String {
        self.js_at(&BTreeSet::new())
    }

    pub fn js_at(&self, proposed: &BTreeSet<u32>) -> String {
        let js = |expr: &Rc<Self>| expr.js_at(proposed);
        match self {
            Self::Number(n) => exact_plan::bytecode::js_number(*n),
            Self::Text(s) => crate::resource::quote(s),
            Self::Bool(value) => value.to_string(),
            Self::Slot(id) => format!("{}{id}", if proposed.contains(id) { "v" } else { "s" }),
            Self::Input => crate::control_emission::PAYLOAD.into(),
            Self::Unit => "undefined".into(),
            Self::Option(None) => "null".into(),
            Self::Option(Some(value)) => js(value),
            Self::All(checks) => {
                format!("({})", checks.iter().map(js).collect::<Vec<_>>().join("&&"))
            }
            Self::Fits(args) => expr::concat_fits(&js(&args[0]), &js(&args[1])),
            Self::CheckedConcat(args) => expr::checked_concat(&js(&args[0]), &js(&args[1])),
            Self::Temporary(pc, _) => format!("c{pc}"),
            Self::List(args) => format!("[{}]", args.iter().map(js).collect::<Vec<_>>().join(",")),
            Self::Parameter(..) => "p0".into(),
            Self::Op(op, args) => {
                let mut operands = args.iter().map(js).collect::<Vec<_>>();
                if matches!(op, Opcode::Neg | Opcode::Sub)
                    && matches!(&**args.last().unwrap(), Self::Number(n) if n.is_sign_negative())
                {
                    let last = operands.last_mut().unwrap();
                    *last = format!("({last})");
                }
                expr::primitive(*op, &operands, true)
            }
            Self::ArithmeticFn(form, args) => {
                expr::arithmetic_call(form, args.iter().map(js).collect())
            }
            Self::Function(f, args) => {
                let (Disposition::Lowered(form), _) =
                    expr::call_form(*f, |i| args[i].known_value())
                else {
                    unreachable!("admitted standard function {f:?}");
                };
                expr::print(form, &args.iter().map(js).collect::<Vec<_>>())
            }
            Self::Choose(test, yes, no) => {
                // Contract's short-circuit operators keep the first operand
                // in the other arm. Its outcome is already known there.
                let other = if Rc::ptr_eq(test, no) {
                    "false".into()
                } else if matches!(&**test, Self::Op(Opcode::Not, args) if Rc::ptr_eq(&args[0], no))
                {
                    "true".into()
                } else {
                    js(no)
                };
                expr::conditional(&js(test), &js(yes), &other)
            }
        }
    }
}

fn all(mut checks: Args) -> Option<Rc<Expr>> {
    match checks.len() {
        0 => None,
        1 => checks.pop(),
        _ => Some(Rc::new(Expr::All(checks))),
    }
}

fn branch_check(test: &Rc<Expr>, yes: Option<Rc<Expr>>, no: Option<Rc<Expr>>) -> Option<Rc<Expr>> {
    (yes.is_some() || no.is_some()).then_some(())?;
    let pass = || Rc::new(Expr::Bool(true));
    Some(Rc::new(Expr::Choose(
        test.clone(),
        yes.unwrap_or_else(pass),
        no.unwrap_or_else(pass),
    )))
}

// Materialize a value that can refuse or has effects once, at its bytecode
// instruction, in a turn-scoped temporary. Fold only pure, total, single-use
// values into consumers. Each arm assigns the same temporary for a merged local.
#[derive(Clone)]
pub(crate) enum Stage {
    Value(usize, Expr),
    Write(usize),
    Branch(Rc<Expr>, Vec<Self>, Vec<Self>),
}

impl Stage {
    pub(crate) fn dependencies(&self, slots: &mut BTreeSet<u32>) {
        match self {
            Self::Value(_, value) => value.slots(slots),
            Self::Write(_) => {}
            Self::Branch(test, yes, no) => {
                test.slots(slots);
                for stage in yes.iter().chain(no) {
                    stage.dependencies(slots);
                }
            }
        }
    }

    pub(crate) fn emit(
        &self,
        out: &mut String,
        helpers: &mut Helpers,
        writes: &[(u32, Expr)],
        temps: &[String],
        proposed: &BTreeSet<u32>,
    ) {
        match self {
            Self::Value(pc, value) => {
                value.helpers(helpers);
                out.push_str(&format!("var c{pc}={};", value.js_at(proposed)));
            }
            Self::Write(index) => {
                out.push_str(&format!("var {}={};", temps[*index], writes[*index].1.js()));
            }
            Self::Branch(test, yes, no) => {
                test.helpers(helpers);
                out.push_str(&format!("if({}){{", test.js_at(proposed)));
                for stage in yes {
                    stage.emit(out, helpers, writes, temps, proposed);
                }
                if !no.is_empty() {
                    out.push_str("}else{");
                    for stage in no {
                        stage.emit(out, helpers, writes, temps, proposed);
                    }
                }
                out.push('}');
            }
        }
    }
}

pub(crate) struct Body {
    pub value: Expr,
    pub writes: Vec<(u32, Expr)>,
    pub checks: Args,
    pub staging: Vec<Stage>,
    pub temporaries: bool,
}

#[derive(Default)]
struct Lowering {
    used: BTreeMap<usize, usize>,
    // Include depth so reuse cannot bypass the expansion limit.
    pure: HashMap<(u32, usize), Expr>,
    live: bool,
}

pub(crate) fn lower(plan: &Plan, code: Code) -> Checked<Body> {
    lower_at(plan, code, None, 0, &mut Lowering::default())
}

pub(crate) fn text(plan: &Plan, code: Code) -> Checked<Option<String>> {
    Ok(match lower(plan, code)?.value {
        Expr::Text(value) => Some(value),
        _ => None,
    })
}

pub(crate) fn parameters(plan: &Plan, code: Code, args: &[Expr]) -> Checked<Body> {
    lower_at(plan, code, Some(args), 0, &mut Lowering::default())
}

/// Lower for the script of a page without a router, which also prints the calls in `live_call`.
pub(crate) fn live(plan: &Plan, code: Code, args: Option<&[Expr]>) -> Checked<Body> {
    let mut ctx = Lowering {
        live: plan.router.is_none(),
        ..Lowering::default()
    };
    lower_at(plan, code, args, 0, &mut ctx)
}

fn scalar_slot(plan: &Plan, id: u32) -> bool {
    let slot = &plan.slots[id as usize];
    !slot.persist
        && matches!(
            plan.type_(slot.ty).kind,
            TypeKind::Number | TypeKind::String | TypeKind::Bool
        )
}

fn callable(f: Stdlib) -> bool {
    use Stdlib::*;
    let scalar = matches!(
        f,
        IsEmpty | StartsWith | EndsWith |
        ToString | Trim | EscapeHtml | Length | IndexOf | Slice | Includes
        // The runner rounds and compares as JavaScript's Math does.
        | Floor | Ceil | Round | Max | Min
    );
    (scalar || f.localized()) && matches!(expr::function(f), Disposition::Lowered(_))
}

/// Calls that `lower` refuses and `live` prints. What `lower` refuses also decides which script
/// a page gets, so accepting them there would refuse pages that publish.
fn live_call(f: Stdlib) -> bool {
    use Stdlib::*;
    matches!(
        f,
        ToLowerCase | ToUpperCase | ReplaceAll | EncodeURIComponent | ToFixed
    )
}

pub(crate) fn extended(plan: &Plan, code: Code) -> bool {
    plan.any_instruction(vec![code], |i| match i.op {
        Opcode::Call => i.args[0] != Stdlib::ToString as u64,
        Opcode::Bool
        | Opcode::Eq
        | Opcode::Ne
        | Opcode::Lt
        | Opcode::Le
        | Opcode::Gt
        | Opcode::Ge
        | Opcode::Not
        | Opcode::JumpIfFalse
        | Opcode::Some
        | Opcode::None => true,
        _ => false,
    })
}

fn known_refusal(plan: &Plan, i: &Instruction, live: bool) -> Option<String> {
    match i.op {
        Opcode::Number if !i.number.is_finite() => Some("nonfinite literal".into()),
        Opcode::LoadSlot | Opcode::StoreSlot if !scalar_slot(plan, i.args[0] as u32) => {
            Some("non-scalar or persisted active state".into())
        }
        Opcode::Call => {
            let f = Stdlib::from_wire(i.args[0] as u8)?;
            (!callable(f) && !(live && live_call(f))).then(|| format!("Call lowering ({f:?})"))
        }
        Opcode::Number
        | Opcode::Str
        | Opcode::Bool
        | Opcode::Unit
        | Opcode::None
        | Opcode::Some
        | Opcode::LoadSlot
        | Opcode::LoadParam
        | Opcode::LoadDerive
        | Opcode::StoreSlot
        | Opcode::CallFn
        | Opcode::BindLocal
        | Opcode::LoadLocal
        | Opcode::DropLocal
        | Opcode::Jump
        | Opcode::JumpIfFalse
        | Opcode::Return => None,
        op if expr::primitive_arity(op).is_some() => None,
        op => Some(format!("{op:?} lowering")),
    }
}

// Decode independently of the first failure to construct a value. A refused
// expression never contributes to the script.
pub(crate) fn refusals(plan: &Plan, code: Code, first: String) -> String {
    let mut reasons = BTreeSet::from([first]);
    reasons.extend(
        crate::active::walk(plan, vec![code])
            .iter()
            .filter_map(|i| known_refusal(plan, i, plan.router.is_none())),
    );
    reasons.into_iter().collect::<Vec<_>>().join("; ")
}

#[derive(Clone, Default)]
struct Frame {
    stack: Args,
    locals: Args,
    checks: Args,
    staging: Vec<Stage>,
}

struct Choice {
    test: Rc<Expr>,
    other: usize,
    start: Frame,
}

// Coalesce occupied [start, end) ranges so a repeated PC skips to the first free ID.
fn temporary(used: &mut BTreeMap<usize, usize>, pc: usize) -> usize {
    let (start, id) = match used.range(..=pc).next_back() {
        Some((&start, &end)) if pc <= end => (start, end),
        _ => (pc, pc),
    };
    let end = used.remove(&(id + 1)).unwrap_or(id + 1);
    used.insert(start, end);
    id
}

impl Frame {
    fn merge(
        &mut self,
        test: &Rc<Expr>,
        mut yes: Frame,
        prefix: (usize, usize),
        pc: usize,
        used: &mut BTreeMap<usize, usize>,
    ) -> Checked<()> {
        let no_checks = all(self.checks.split_off(prefix.0));
        self.checks.extend(branch_check(
            test,
            all(yes.checks.split_off(prefix.0)),
            no_checks,
        ));
        let (mut yes_stages, mut no_stages) = (
            yes.staging.split_off(prefix.1),
            self.staging.split_off(prefix.1),
        );
        let staged = !yes_stages.is_empty() || !no_stages.is_empty();
        for (no_arm, yes_arm) in [(&mut self.stack, yes.stack), (&mut self.locals, yes.locals)] {
            if no_arm.len() != yes_arm.len() {
                return Err("conditional arms need equal stack and local shapes".into());
            }
            for (no, yes) in no_arm.iter_mut().zip(yes_arm) {
                if Rc::ptr_eq(no, &yes) {
                    continue;
                }
                let choice = Rc::new(Expr::Choose(test.clone(), yes.clone(), no.clone()));
                *no = if staged {
                    let id = temporary(used, pc);
                    yes_stages.push(Stage::Value(id, (*yes).clone()));
                    no_stages.push(Stage::Value(id, (**no).clone()));
                    Rc::new(Expr::Temporary(id, choice))
                } else {
                    choice
                };
            }
        }
        if staged {
            self.staging
                .push(Stage::Branch(test.clone(), yes_stages, no_stages));
        }
        Ok(())
    }
}

fn pop(stack: &mut Args) -> Checked<Rc<Expr>> {
    stack
        .pop()
        .ok_or_else(|| "expression stack underflow".into())
}

fn operands(stack: &mut Args, count: usize) -> Checked<Args> {
    let start = stack
        .len()
        .checked_sub(count)
        .ok_or("expression stack underflow")?;
    Ok(stack.split_off(start))
}

fn call(plan: &Plan, f: Stdlib, args: Args, checked: bool) -> Expr {
    // Keep the existing standalone spelling for scalar string conversion.
    if f != Stdlib::ToString {
        let constant = args
            .iter()
            .map(|arg| arg.known_value())
            .collect::<Option<Vec<_>>>();
        if let Some(value) = constant
            .and_then(|values| expr::fold_function(plan, f, &values))
            .and_then(Expr::from_value)
        {
            return value;
        }
    }
    let value = Expr::Function(f, args);
    // $escapeHtml measures its own result. Joining empty text measures the others.
    if checked && f != Stdlib::EscapeHtml && expr::call_check(f) == expr::CallCheck::StringExtent {
        return Expr::CheckedConcat(vec![Rc::new(value), Rc::new(Expr::Text(String::new()))]);
    }
    value
}

fn lower_at(
    plan: &Plan,
    code: Code,
    args: Option<&[Expr]>,
    depth: usize,
    ctx: &mut Lowering,
) -> Checked<Body> {
    reject_if(depth > 32, "derive depth above 32")?;
    let mut frame = Frame::default();
    let mut choices = Vec::<Choice>::new();
    let mut joins = Vec::<(usize, Rc<Expr>, Frame, (usize, usize))>::new();
    let mut writes = Vec::new();
    let ops = crate::plan::decode(plan, code).map_err(|e| format!("{e:?}"))?;
    let routed = plan.router.is_some();
    let checked = args.is_some() && !routed;
    for (index, i) in ops.iter().enumerate() {
        while joins.last().is_some_and(|(end, ..)| *end == i.pc) {
            let (_, test, yes, prefix) = joins.pop().unwrap();
            frame.merge(&test, yes, prefix, i.pc, &mut ctx.used)?;
        }
        // The scalar writer can consume a singleton list directly through length.
        let list_length = checked
            && i.op == Opcode::List
            && i.args[0] == 1
            && ops.get(index + 1).is_some_and(|next| {
                next.op == Opcode::Call && next.args[0] == Stdlib::Length as u64
            });
        if !list_length {
            if let Some(why) = known_refusal(plan, i, ctx.live) {
                return Err(why);
            }
        }
        let id = i.args[0] as u32;
        let mut value = match i.op {
            Opcode::Number => Expr::Number(i.number),
            Opcode::Str => Expr::Text(plan.str(exact_plan::StrId(id)).into()),
            Opcode::Bool => Expr::Bool(id != 0),
            Opcode::Unit => Expr::Unit,
            Opcode::None => Expr::Option(None),
            Opcode::Some => {
                let value = pop(&mut frame.stack)?;
                reject_if(value.option(), "Some lowering (nested option)")?;
                Expr::Option(Some(value))
            }
            Opcode::LoadSlot => Expr::Slot(id),
            Opcode::LoadParam => args
                .and_then(|params| params.get(id as usize))
                .cloned()
                .ok_or("unbound action parameter")?,
            Opcode::LoadDerive => {
                if let Some(value) = ctx.pure.get(&(id, depth)) {
                    frame.stack.push(Rc::new(value.clone()));
                    continue;
                }
                let derive = &plan.derives[id as usize];
                let body = lower_at(plan, derive.body, args, depth + 1, ctx)?;
                reject_if(!body.writes.is_empty(), "derive writes state")?;
                if body.checks.is_empty() && body.staging.is_empty() {
                    ctx.pure.insert((id, depth), body.value.clone());
                }
                frame.checks.extend(body.checks);
                frame.staging.extend(body.staging);
                body.value
            }
            Opcode::BindLocal => {
                let value = pop(&mut frame.stack)?;
                if routed {
                    // Routed snapshots keep their existing local extent checks.
                    frame.checks.extend(value.extent_check(None));
                }
                frame.locals.push(value);
                continue;
            }
            Opcode::LoadLocal => {
                let value = frame.locals.get(id as usize).ok_or("unbound local")?;
                frame.stack.push(value.clone());
                continue;
            }
            Opcode::DropLocal => {
                frame.locals.pop().ok_or("unbound local")?;
                continue;
            }
            Opcode::JumpIfFalse => {
                let test = pop(&mut frame.stack)?;
                choices.push(Choice {
                    test,
                    other: id as usize,
                    start: frame.clone(),
                });
                continue;
            }
            Opcode::Jump => {
                let choice = choices.pop().ok_or("Jump lowering (no conditional)")?;
                if ops.get(index + 1).map(|next| next.pc) != Some(choice.other)
                    || id as usize <= choice.other
                {
                    return Err("Jump lowering (conditional arms must join forward)".into());
                }
                let yes = std::mem::replace(&mut frame, choice.start);
                joins.push((
                    id as usize,
                    choice.test,
                    yes,
                    (frame.checks.len(), frame.staging.len()),
                ));
                continue;
            }
            Opcode::CallFn => {
                let row = plan.functions.get(id as usize).ok_or("function index")?;
                let args = operands(&mut frame.stack, usize::from(row.arity))?;
                Expr::ArithmeticFn(expr::arithmetic_fn(plan, row)?, args)
            }
            Opcode::Call => {
                let f = Stdlib::from_wire(id as u8).ok_or("unknown standard function")?;
                let args = operands(&mut frame.stack, f.arity())?;
                expr::check_format(f, |i| args[i].text())?;
                call(plan, f, args, checked)
            }
            Opcode::List => Expr::List(operands(&mut frame.stack, id as usize)?),
            Opcode::StoreSlot => {
                if !choices.is_empty() || !joins.is_empty() {
                    return Err("StoreSlot lowering (write inside a conditional arm)".into());
                }
                if checked {
                    frame.staging.push(Stage::Write(writes.len()));
                }
                writes.push((id, (*pop(&mut frame.stack)?).clone()));
                continue;
            }
            Opcode::Return if index + 1 == ops.len() => break,
            op => {
                let arity = expr::primitive_arity(op).ok_or_else(|| format!("{op:?} lowering"))?;
                let args = operands(&mut frame.stack, arity)?;
                let unbounded = op == Opcode::Concat
                    && args[0]
                        .text_bound(None)
                        .zip(args[1].text_bound(None))
                        .and_then(|(a, b)| a.checked_add(b))
                        .is_none_or(|bytes| bytes > exact_plan::strings::MAX_STRING);
                if checked && unbounded {
                    Expr::CheckedConcat(args)
                } else {
                    if !routed && unbounded {
                        frame.checks.push(Rc::new(Expr::Fits(args.clone())));
                    }
                    Expr::Op(op, args)
                }
            }
        };
        let stage = matches!(i.op, Opcode::CallFn | Opcode::Div | Opcode::Rem)
            || matches!(value, Expr::CheckedConcat(_))
            || matches!(value, Expr::Function(Stdlib::EscapeHtml, _));
        if checked && stage {
            let id = temporary(&mut ctx.used, i.pc);
            frame.staging.push(Stage::Value(id, value.clone()));
            value = Expr::Temporary(id, Rc::new(value));
        }
        frame.stack.push(Rc::new(value));
    }
    let value = match (&frame.stack[..], &choices[..], &joins[..]) {
        ([v], [], []) => (**v).clone(),
        ([], [], []) if !writes.is_empty() => Expr::Unit,
        _ => return Err("one expression result required".into()),
    };
    Ok(Body {
        value,
        writes,
        checks: frame.checks,
        staging: frame.staging,
        temporaries: !ctx.used.is_empty(),
    })
}

#[cfg(test)]
#[path = "lowering_tests.rs"]
pub(crate) mod tests;
