//! Web projection for plan operations and standard functions (LLP 1177.010 W1).
//! Exhaustive matches require a disposition for each new Opcode and Stdlib row.
//! expr_tests.rs checks these against the runner and web/tests/expr-chrome.json.

use crate::control_emission::choose;
use crate::diagnostic::reject_if;
use crate::plan::Plan;
use crate::projection::props::idref::IdText;
use crate::resource::{guarded, quote, slots, transactional};
use crate::visit_writes::finite_writes;
use exact_plan::{Code, Opcode, Stdlib, TypeKind, TypesId, Value};

#[path = "expr_alternatives.rs"]
mod alternatives;
#[path = "expr_analysis.rs"]
mod analysis;
#[path = "expr_calls.rs"]
mod calls;
#[path = "expr_finite.rs"]
mod finite_eval;
pub(crate) use finite_eval::StyleFacts;
use finite_eval::StyleType;
#[path = "expr_print.rs"]
mod printer;
#[path = "expr_script.rs"]
mod scripts;
pub(crate) use analysis::{
    capture_thunk, constant, constant_guards, id_text, indexed, navigation_hints,
};
use analysis::{hint_values, reused, Navigation};
pub(crate) use calls::{
    arithmetic_call, arithmetic_fn, can_refuse as call_can_refuse, check as call_check, function,
    opcode, CallCheck,
};
use printer::{call, literal, merge_entries, optional_result};
pub(crate) use printer::{
    can_refuse, check_format, conditional, event_arguments, fold_function, page_read, primitive,
    primitive_arity, print, request_expr,
};
pub(crate) use scripts::{finite_helper, script, SCRIPT_START};

#[path = "dataset.rs"]
pub(crate) mod dataset;

/// What the web does with one operation or function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Disposition {
    /// Emit reached helpers only. Fold constant calls with the runner at build time.
    Lowered(&'static str),
    /// Lowered, and compared by another fixture, which the reason names.
    Elsewhere(&'static str),
    /// Not lowered; the reason says what lowering it waits on.
    Refused(&'static str),
}

#[path = "expr_helpers.rs"]
mod helpers;
pub(crate) use helpers::{call_form, checked_concat, concat_fits, Helper, Helpers};

/// The names the rows and arms around an expression bind, outermost first,
/// one frame a row or arm, as the runner pushes them (LoadItem, LoadIndex and
/// LoadBound count frames from the innermost).
type Frame = (Option<String>, Option<String>, bool, Option<u32>);

// Cloned lexical scopes in a fixed row contribute to one set of lazy reads.
pub(crate) type RangeReads = std::rc::Rc<std::cell::RefCell<std::collections::BTreeSet<u32>>>;

#[derive(Clone, Default)]
pub(crate) struct Scope {
    fn_arity: u16,
    pub turns: bool,
    proofs: Option<std::rc::Rc<analysis::ProofCache>>,
    proof_kind: Option<analysis::ProofKind>,
    pub(crate) pending_derives: Option<crate::derive::Pending>,
    pub(crate) gesture: bool,
    pub(crate) ordered: bool,
    pub(crate) page: bool,
    pub(crate) timer_clock: bool,
    pub(crate) root_background: bool,
    pub(crate) swatch: Option<(exact_kernel_style::StyleId, String)>,
    pub(crate) svg_length: Option<exact_kernel_style::StyleId>,
    pub(crate) numeric_style: Option<exact_kernel_style::StyleId>,
    pub(crate) flat: bool,
    pub(crate) direct_rows: bool,
    pub(crate) shared_press: bool,
    pub(crate) root_text: bool,
    pub(crate) fixed_fields: bool,
    pub(crate) range_reads: Option<RangeReads>,
    pub(crate) instances: bool,
    pub(crate) qualified_keys: bool,
    pub alternatives: bool,
    pub(crate) lazy_conditions: bool,
    pub(crate) string_choices: bool,
    pub(crate) validate_only: bool,
    pub(crate) optional_style: bool,
    pub(crate) finite_items: bool,
    credential_alternatives: Option<fn(&str) -> bool>,
    // Recursive probes share a counter. Ordinary script emission has none.
    budget: Option<std::rc::Rc<std::cell::Cell<usize>>>,
    pub(crate) command_site: Option<crate::commands::HandlerSite>,
    /// The body runs in a component's callback, whose last parameter is the event `e`.
    pub(crate) callback_event: bool,
    command_args: Option<exact_plan::ArgsRange>,
    authored_data: dataset::Scope,
    pub(crate) guarded_resource: bool,
    /// Active compiled-once component def `(def_id, props_start, props_len, carrier_region)`
    /// while lowering inside `_c<def_id>(k, $p, $a, $s)` (`LLP 1243.002` D3).
    pub(crate) component_def: Option<(u32, u32, u32, u32)>,
    /// Whether the active compiled-once component def receives `$a` (action props) or `$s` (slot).
    pub(crate) component_def_has_actions: bool,
    pub(crate) component_def_has_slot: bool,
    pub(crate) enclosing_kept: Option<String>,
    frames: Vec<Frame>,
    // The innermost frames still exist where an owner's expression runs.
    shift: u32,
}

impl Scope {
    pub(crate) fn with_command_args(&self, args: exact_plan::ArgsRange) -> Self {
        Self {
            command_args: Some(args),
            ..self.clone()
        }
    }
    /// The name the next frame binds its item or match value to.
    pub fn next(&self, joined: bool) -> String {
        match self.visible_frames().len() {
            n if n == 0 || joined => "v".into(),
            n => format!("v{n}"),
        }
    }
    /// The scope inside a row or arm binding `value` and `index`, by name;
    /// `failure` when the value is a resource's failure record.
    pub fn with(&self, value: Option<String>, index: Option<String>, failure: bool) -> Scope {
        debug_assert_eq!(self.shift, 0);
        let mut inner = self.clone();
        inner.root_text = false;
        inner.frames.push((value, index, failure, None));
        inner
    }
    pub fn in_region(mut self, region: u32) -> Self {
        self.frames.last_mut().expect("a region adds a frame").3 = Some(region);
        self
    }
    pub(crate) fn owner(&self, plan: &Plan, owner: Option<exact_plan::ArmsId>) -> Checked<Self> {
        let frames = plan
            .owner_frames(self.visible_frames(), owner, |f| f.3)
            .ok_or("derive owner is outside its lexical scope")?;
        Ok(Self {
            shift: (self.frames.len() - frames.len()) as u32,
            timer_clock: false,
            ..self.clone()
        })
    }
    pub(crate) fn slot(&self, plan: &Plan, id: u32, index: usize) -> String {
        if (self.instances || self.component_def.is_some())
            && plan.slots[id as usize].owner.is_some()
        {
            if self.flat || self.component_def.is_some() {
                format!("(routeLocal({index},k).value)")
            } else {
                format!("routeLocal({index},k).value")
            }
        } else {
            format!("s{index}")
        }
    }
    pub(crate) fn shift(&self) -> u32 {
        self.shift
    }
    pub(crate) fn values(&self, plan: &Plan) -> Vec<String> {
        self.visible_frames()
            .iter()
            .enumerate()
            .flat_map(|(i, (value, index, ..))| {
                if self.uses_route_frames(plan) {
                    let at = self.frames.len() - 1 - i;
                    let mut values = vec![format!("items[{at}]")];
                    if crate::expr::indexed(plan) {
                        values.push(format!("indices[{at}]"));
                    }
                    values
                } else {
                    value.iter().chain(index.iter()).cloned().collect()
                }
            })
            .collect()
    }
    /// Component factories bind row arguments by name, including on a routed page.
    pub(crate) fn uses_route_frames(&self, plan: &Plan) -> bool {
        self.component_def.is_none() && crate::routes::joined(plan)
    }
    fn visible_frames(&self) -> &[Frame] {
        &self.frames[..self.frames.len() - self.shift as usize]
    }
    fn frame(&self, depth: u64) -> Option<&Frame> {
        self.visible_frames().iter().rev().nth(depth as usize)
    }
}

/// A printed value: its script, whether it is a number, string or bool,
/// whether it is an option, a failure record, and its value when the build
/// knows it.
#[derive(Clone, Default)]
struct Entry {
    js: String,
    template: Option<Box<finite_eval::Template>>,
    style_type: Option<StyleType>,
    // This sequence has no elements on the current expression path.
    empty: bool,
    condition_key: Option<String>,
    condition_taken: Option<bool>,
    subject: Option<std::rc::Rc<printer::Subject>>,
    scalar: bool,
    option: bool,
    option_tag: Option<bool>,
    failure: bool,
    needs_resource_projection: bool,
    value: Option<Value>,
    fragments: Option<std::rc::Rc<Vec<String>>>,
    credential: alternatives::Evidence,
    id_text: Option<Box<IdText>>,
    choice: Option<std::rc::Rc<(Condition, Entry, Entry)>>,
    negates: Option<Condition>,
    binding: Option<(String, usize)>,
    projection: Option<(String, u32)>,
    slot: Option<u32>,
    carried: bool,
    forwards: bool,
    // Static UTF-8 byte upper bound for strings and scalar number/bool proof for short path segments.
    text_bound: Option<usize>,
    number_text: bool,
    bool_text: bool,
    scalar_text: bool,
    bool_val: bool,
    data_key: Option<(usize, usize)>,
    data_words: Vec<dataset::Word>,
    lazy_derive: Option<(u32, Option<exact_plan::ArmsId>)>,
}

#[derive(Clone, Default)]
struct Condition {
    js: String,
    key: Option<String>,
    taken: Option<bool>,
    subject: Option<std::rc::Rc<printer::Subject>>,
}

impl Condition {
    fn key(&self) -> &str {
        self.key.as_deref().unwrap_or(&self.js)
    }
}

impl Entry {
    fn condition_identity(&self) -> &str {
        self.condition_key.as_deref().unwrap_or(&self.js)
    }

    fn condition(&self) -> Condition {
        Condition {
            js: self.js.clone(),
            key: self.condition_key.clone(),
            taken: self.condition_taken,
            subject: self.subject.clone(),
        }
    }

    fn id_text(&mut self) -> Option<IdText> {
        self.id_text
            .take()
            .map(|proof| *proof)
            .or_else(|| Some(IdText::Constant(self.value.as_ref()?.as_str()?.into())))
    }
}

fn entry(js: String, scalar: bool) -> Entry {
    Entry {
        js,
        scalar,
        ..Entry::default()
    }
}

/// Maximum UTF-8 byte length for folding two literal strings at compile time.
const FOLD_CONCAT_MAX: usize = 256;

fn fold_concat(args: &[Entry]) -> Option<Entry> {
    let a = args[0].value.as_ref()?.as_str()?;
    let b = args[1].value.as_ref()?.as_str()?;
    if a.len().checked_add(b.len())? > FOLD_CONCAT_MAX {
        return None;
    }
    known(Value::str(&format!("{a}{b}")))
}

/// A value the build knows, printed as its literal.
fn known(v: Value) -> Option<Entry> {
    let option = matches!(v, Value::Option(_));
    let bool_val = matches!(v, Value::Bool(_));
    let scalar_text = bool_val || matches!(v, Value::Number(_));
    let text_bound = v.as_str().map(str::len);
    Some(Entry {
        js: literal(&v)?,
        scalar: !option,
        option,
        option_tag: match &v {
            Value::Option(payload) => Some(payload.is_some()),
            _ => None,
        },
        scalar_text,
        bool_val,
        text_bound,
        value: Some(v),
        ..Entry::default()
    })
}

impl AsRef<str> for Entry {
    fn as_ref(&self) -> &str {
        &self.js
    }
}

type Checked<T> = Result<T, String>;

/// Code `code` as a script expression, or the statements of an action.
pub(crate) fn expr(plan: &Plan, code: Code) -> Checked<String> {
    lower(plan, code, &Scope::default())
}

/// Code `code` as script inside `scope`.
pub(crate) fn lower(plan: &Plan, code: Code, scope: &Scope) -> Checked<String> {
    lower_checked(plan, code, scope, None, &mut false, None).map(|v| v.js)
}

pub(crate) fn lower_with_literal_length_arms(
    plan: &Plan,
    code: Code,
    scope: &Scope,
) -> Checked<(String, bool)> {
    fn has_non_number(value: &Entry) -> Option<bool> {
        if let Some((_, yes, no)) = value.choice.as_deref() {
            return Some(has_non_number(yes)? | has_non_number(no)?);
        }
        let text = value.value.as_ref()?.as_str()?;
        let mut input = cssparser::ParserInput::new(text);
        let mut parser = cssparser::Parser::new(&mut input);
        Some(parser.expect_number().is_err() || !parser.is_exhausted())
    }

    let value = lower_checked(plan, code, scope, None, &mut false, None)?;
    // Bare numeric text already takes pixels through the numeric style writer.
    let literal_length_arms = value.choice.is_some() && has_non_number(&value) == Some(true);
    Ok((value.js, literal_length_arms))
}

/// Continue past refused values while retaining the compiled result shape.
#[derive(Debug)]
pub(crate) struct CollectedError {
    pub message: String,
    pub command_pc: Option<usize>,
}

pub(crate) fn collect(plan: &Plan, code: Code, scope: &Scope) -> (String, Vec<String>) {
    let (value, errors) = collect_with_sites(plan, code, scope);
    (
        value,
        errors.into_iter().map(|error| error.message).collect(),
    )
}

pub(crate) fn collect_with_sites(
    plan: &Plan,
    code: Code,
    scope: &Scope,
) -> (String, Vec<CollectedError>) {
    let mut errors = vec![];
    let value = match lower_checked(plan, code, scope, Some(&mut errors), &mut false, None) {
        Ok(value) => value.js,
        Err(why) => {
            errors.push(CollectedError {
                message: why,
                command_pc: None,
            });
            "undefined".into()
        }
    };
    (value, errors)
}

/// Map only the result's finite leaves, leaving its conditions in their original scopes.
/// The flag records whether lowering emitted a potentially throwing helper.
pub(crate) fn finite(
    plan: &Plan,
    code: Code,
    scope: &Scope,
    map: &mut impl FnMut(&Value) -> Checked<String>,
) -> Checked<(String, bool)> {
    finite_eval::finite_lower(plan, code, scope, map)
}

pub(crate) use alternatives::matches as any_finite_alternative;

fn lower_checked(
    plan: &Plan,
    code: Code,
    scope: &Scope,
    mut errors: Option<&mut Vec<CollectedError>>,
    traps: &mut bool,
    mut navigation: Option<&mut Navigation<'_>>,
) -> Checked<Entry> {
    let mut stack = Vec::<Entry>::new();
    let mut locals: Vec<_> = (0..scope.fn_arity)
        .map(|i| entry(format!("{{{i}}}"), true))
        .collect();
    let mut choices: Vec<(Entry, _, _, _, _)> = vec![];
    let mut statements = String::new();
    let mut callback_reads = std::collections::BTreeSet::new();
    let mut projected_record = false;
    struct Join {
        end: usize,
        callbacks: usize,
        test: Entry,
        value: Option<Entry>,
        statements: String,
        prefix: usize,
        stack: Vec<Entry>,
        locals: Vec<Entry>,
    }
    let mut joins: Vec<Join> = vec![];
    // Open callbacks remember the caller's stack and the start of their statements.
    let mut callbacks: Vec<(usize, Vec<Entry>, String, usize, bool)> = vec![];
    // Deciding whether a page needs transactions can itself lower a derive
    // that calls this pure body.
    let transactional = scope.turns || scope.fn_arity == 0 && transactional(plan);
    let pop = |s: &mut Vec<Entry>| s.pop().ok_or("resource expression stack".to_string());
    let ops = crate::plan::decode(plan, code).map_err(|e| format!("{e:?}"))?;
    let action = plan.is_action_body(code);
    let format_numbers = !scope.gesture
        && ops
            .iter()
            .any(|i| i.op == Opcode::Call && i.args[0] == Stdlib::FormatNumber as u64);
    let ordered = scope.page
        || transactional
            && !scope.alternatives
            && (scope.ordered || action)
            && ops.iter().any(|i| printer::ordered_instruction(plan, i));
    let join_lists = ordered && ops.iter().any(printer::joins_strings);
    if scope.page {
        printer::page_budget(&ops, &mut statements);
    }
    let defer_writes = action && analysis::defer_writes(plan, code, &ops, ordered, transactional);
    let straight_stores = defer_writes
        && !ops.iter().any(|i| {
            matches!(
                i.op,
                Opcode::Jump
                    | Opcode::JumpIfFalse
                    | Opcode::JumpIfNone
                    | Opcode::Map
                    | Opcode::Filter
            )
        });
    let mut deferred_stores: Vec<String> = Vec::new();
    let materialize = |name: String, value: &mut Entry, out: &mut String| {
        out.push_str(&format!("var {name}={};", value.js));
        value.js = name;
    };
    let prove_id_text = scope.proof_kind == Some(analysis::ProofKind::IdText)
        || ops.iter().any(|i| crate::commands::dialog_command(plan, i));
    // Keep branch, opcode and result temporaries off the stack while
    // recursively lowering the body of an uncached derive.
    for (at, i) in ops.iter().enumerate() {
        scope.spend(stack.last().map_or(0, |e| e.js.len()))?;
        let mut close_branches = || -> Checked<()> {
            loop {
                if joins
                    .last()
                    .is_some_and(|j| j.end == i.pc && j.callbacks == callbacks.len())
                {
                    let join = joins.pop().unwrap();
                    let base = join.stack.len();
                    let test = join.test;
                    let condition = test.condition();
                    let mut no_statements = statements.split_off(join.prefix);
                    let mut yes_statements = join.statements;
                    let pure = yes_statements.is_empty() && no_statements.is_empty();
                    let staged = ordered && !pure;
                    for (prefix, values, saved) in [
                        ("l", &mut locals[..], join.locals),
                        ("b", &mut stack[..base], join.stack),
                    ] {
                        let name = || format!("{prefix}{}_", i.pc);
                        let arms =
                            staged.then(|| (&mut yes_statements, &mut no_statements, name()));
                        merge_entries(values, saved, &condition, arms, scope)?;
                    }
                    let statement_branch = join.value.is_none();
                    match join.value {
                        Some(mut yes) => {
                            reject_if(stack.len() != base + 1, "resource branch result shape")?;
                            let mut no = pop(&mut stack)?;
                            let arms = yes_statements.len()
                                + no_statements.len()
                                + condition.printed_len();
                            scope.spend(arms + yes.js.len() + no.js.len())?;
                            let js = if staged {
                                let name = format!("b{}", i.pc);
                                materialize(name.clone(), &mut yes, &mut yes_statements);
                                materialize(name.clone(), &mut no, &mut no_statements);
                                name
                            } else if pure {
                                condition.select(&yes.js, &no.js)
                            } else {
                                let yes = format!("{yes_statements}return {};", yes.js);
                                let no = format!("{no_statements}return {};", no.js);
                                format!("(()=>{{{}}})()", condition.branch(&yes, &no))
                            };
                            let mut result = entry(js, yes.scalar && no.scalar);
                            result.style_type = yes.join_type(&no);
                            if scope.string_choices && (yes.empty || no.empty) {
                                let empty = test.arm(yes.empty);
                                result.empty = yes.empty && no.empty
                                    || choices.iter().any(|c| c.0.arm(true) == empty)
                                    || joins.iter().any(|j| j.test.arm(false) == empty);
                            }
                            result.needs_resource_projection =
                                yes.needs_resource_projection || no.needs_resource_projection;
                            if staged {
                                result.option = yes.option || no.option;
                            }
                            result.carried = yes.carried && no.carried;
                            result.forwards = yes.forwards && no.forwards;
                            if pure {
                                let fold = scope.finite_items || scope.string_choices;
                                if let (true, Some(Value::Bool(taken))) = (fold, test.value) {
                                    stack.push(if taken { yes } else { no });
                                } else {
                                    let choice = match test.negates {
                                        Some(positive) => (positive, no, yes),
                                        None => (condition, yes, no),
                                    };
                                    let bounded = scope.credential_alternatives.is_some();
                                    stack.push(alternatives::choice(result, choice, bounded));
                                }
                                continue;
                            }
                            stack.push(result);
                        }
                        None if stack.len() == base => (),
                        None => return Err("resource statement branch leaves a value".into()),
                    }
                    if staged || statement_branch {
                        statements.push_str(&condition.branch(&yes_statements, &no_statements));
                    }
                } else if callbacks.last().is_some_and(|c| c.0 == i.pc) {
                    let (_, caller, call, start, filter) = callbacks.pop().unwrap();
                    let body = pop(&mut stack)?;
                    let at = locals.len() - 2;
                    reject_if(!stack.is_empty(), "callback result")?;
                    let item = &locals[at];
                    let style_type = if filter { item } else { &body }.style_type;
                    let empty = item.empty || filter && body.value == Some(Value::Bool(false));
                    locals.truncate(at);
                    stack = caller;
                    let result = if !scope.page
                        && statements.len() == start
                        && !(ordered && call.starts_with("$range("))
                    {
                        format!("{call}(a{at},a{})=>{})", at + 1, body.js)
                    } else {
                        let effects = statements.split_off(start);
                        let callback =
                            format!("(a{at},a{})=>{{{effects}return {};}}", at + 1, body.js);
                        let call = format!("{call}{callback})");
                        // An effectful callback runs once even if its result is discarded.
                        let result = format!("callback{}", i.pc);
                        statements.push_str(&format!("var {result}={call};"));
                        result
                    };
                    stack.push(Entry {
                        style_type,
                        empty,
                        ..entry(result, false)
                    });
                } else {
                    return Ok(());
                }
            }
        };
        close_branches()?;
        let id = i.args[0] as u32;
        let state = || {
            slots(plan)
                .binary_search(&id)
                .map_err(|_| "unreached state")
        };
        let unlowered = || format!("resource {:?} lowering", i.op);
        let frame = scope.frame(i.args[0]);
        let is_option = |ty| plan.type_(ty).kind == TypeKind::Option;
        let next = (|| -> Checked<Option<Entry>> {
            let length =
                crate::derive::length_input(plan, &ops[at..], callbacks.last().map(|c| c.0));
            Ok(match i.op {
                Opcode::Str => scope
                    .authored_data
                    .string(plan, id, &ops, at)
                    .map(|mut value| {
                        if let Some(test) = scope.credential_alternatives {
                            value.credential.literal = test(plan.str(exact_plan::StrId(id)));
                        }
                        value
                    }),
                Opcode::Number => known(Value::Number(i.number)),
                Opcode::Bool => known(Value::Bool(id != 0)),
                Opcode::Unit => Some(entry("undefined".into(), true)),
                Opcode::BindLocal => {
                    let mut value = pop(&mut stack)?;
                    if !scope.alternatives
                        && value.value.is_none()
                        && !value.simple_read()
                        && reused(&ops[at + 1..], locals.len())
                    {
                        if ordered {
                            materialize(format!("l{}", i.pc), &mut value, &mut statements);
                        } else {
                            let name = format!("l{}", locals.len());
                            value.binding = Some((value.js, statements.len()));
                            value.js = name;
                        }
                    }
                    locals.push(value);
                    None
                }
                Opcode::DropLocal => {
                    let local = locals.pop().ok_or("resource local")?;
                    if let Some((argument, start)) = local.binding {
                        if let Some(body) = stack.last_mut() {
                            body.js = format!("(({})=>{})({argument})", local.js, body.js);
                        } else {
                            let body = statements.split_off(start);
                            statements
                                .push_str(&format!("{{const {}={argument};{body}}}", local.js));
                        }
                    }
                    None
                }
                Opcode::LoadLocal => {
                    let mut value = locals.get(id as usize).ok_or("resource local")?.clone();
                    value.binding = None; // Only the declaring scope owns the initializer.
                    if scope.root_background && !value.option {
                        if let Some(slot) = value.slot {
                            value.value = crate::option_color::payload(plan, slot).map(Value::str);
                        }
                    }
                    Some(value)
                }
                Opcode::JumpIfFalse | Opcode::JumpIfNone => {
                    let (test, base) = if i.op == Opcode::JumpIfNone {
                        let top = stack.last_mut().ok_or("option match")?;
                        let test = printer::option_test(top, choices.len(), scope, *traps);
                        (test, stack.len() - 1)
                    } else {
                        (pop(&mut stack)?, stack.len())
                    };
                    choices.push((test, locals.clone(), stack.clone(), statements.len(), base));
                    None
                }
                Opcode::Unwrap => {
                    let mut value = pop(&mut stack)?;
                    if scope.string_choices {
                        finite_eval::unfold(plan, &mut value, scope, traps)?;
                    }
                    value.option = false;
                    value.option_tag = None;
                    value.value = match (scope.string_choices, value.value) {
                        (true, Some(Value::Option(Some(payload)))) => {
                            Some(payload.as_ref().clone())
                        }
                        _ => None,
                    };
                    if ordered
                        && !at
                            .checked_sub(1)
                            .is_some_and(|prior| ops[prior].op == Opcode::JumpIfNone)
                    {
                        materialize(format!("$v{}", i.pc), &mut value, &mut statements);
                        statements.push_str(&format!(
                            "if({}===null)throw Error('UnwrapNone');",
                            value.js
                        ));
                    }
                    Some(value)
                }
                Opcode::Pop => pop(&mut stack).map(|_| None)?,
                Opcode::Jump => {
                    let (condition, saved, saved_stack, prefix, base) =
                        choices.pop().ok_or("resource branch")?;
                    let yes = match stack.len().checked_sub(base) {
                        Some(0) => None,
                        Some(1) => Some(pop(&mut stack)?),
                        _ => return Err("resource branch stack shape".into()),
                    };
                    let yes_statements = statements.split_off(prefix);
                    joins.push(Join {
                        end: id as usize,
                        callbacks: callbacks.len(),
                        test: condition,
                        value: yes,
                        statements: yes_statements,
                        prefix,
                        stack: std::mem::replace(&mut stack, saved_stack),
                        locals: std::mem::replace(&mut locals, saved),
                    });
                    None
                }
                Opcode::Map | Opcode::Filter => {
                    let source = pop(&mut stack)?;
                    let list = source.js;
                    // A materialized range must keep its original evaluation point.
                    let call = if scope.page {
                        format!("$each({list},{},", i.op == Opcode::Filter)
                    } else if i.op == Opcode::Filter {
                        format!("{list}.filter(")
                    } else if let Some(count) = ops[..at]
                        .last()
                        .filter(|op| op.op == Opcode::Call && op.args[0] == Stdlib::Range as u64)
                        .and_then(|_| list.strip_prefix("$range(")?.strip_suffix(')'))
                    {
                        let helpers = &plan.facts.expr_helpers;
                        helpers.set(helpers.get().with_mapped_range());
                        format!("$range({count},")
                    } else {
                        format!("{list}.map(")
                    };
                    let at = locals.len();
                    locals.push(Entry {
                        style_type: source.style_type,
                        empty: source.empty,
                        ..entry(format!("a{at}"), false)
                    });
                    locals.push(Entry {
                        style_type: Some(StyleType::Number),
                        ..entry(format!("a{}", at + 1), true)
                    });
                    callbacks.push((
                        id as usize,
                        std::mem::take(&mut stack),
                        call,
                        statements.len(),
                        i.op == Opcode::Filter,
                    ));
                    None
                }
                Opcode::LoadSlot if plan.router.is_some_and(|r| r.0 == id) => {
                    Some(entry("nav".into(), false))
                }
                Opcode::LoadSlot => {
                    let slot = plan.slots.get(id as usize).ok_or("unreached state")?;
                    let fold = scope.string_choices
                        || format_numbers && plan.type_(slot.ty).kind == TypeKind::Number;
                    if fold && crate::bindings::fixed_slot(plan, id) {
                        if let Some(value) =
                            constant(plan, slot.init, &Scope::default()).and_then(known)
                        {
                            return Ok(Some(value));
                        }
                    }
                    let option = is_option(slot.ty);
                    let kind = plan.type_(slot.ty).kind;
                    let bool_val = kind == TypeKind::Bool;
                    let scalar_text = bool_val || kind == TypeKind::Number;
                    let mut value = scope.slot(plan, id, state()?);
                    if scope.gesture
                        && crate::control::gesture_values::slots(plan)
                            .values()
                            .any(|slot| *slot == id)
                    {
                        value = format!("(e._fields?.get({id})??{value})");
                    }
                    Some(Entry {
                        option,
                        scalar_text,
                        bool_val,
                        slot: (option || scope.swatch.is_some() || scope.validate_only)
                            .then_some(id),
                        ..entry(value, false)
                    })
                }
                Opcode::LoadDerive
                    if scope
                        .component_def
                        .is_some_and(|(_, start, len, _)| id >= start && id < start + len) =>
                {
                    let (_, start, _, _) = scope.component_def.unwrap();
                    let prop_idx = id - start;
                    let ty = plan.derives[id as usize].ty;
                    Some(Entry {
                        option: is_option(ty),
                        ..entry(format!("$p[{prop_idx}]"), false)
                    })
                }
                _ if length.is_some() => length.map(|js| entry(js, false)),
                Opcode::LoadDerive
                    if plan.facts.derive_cache.get()
                        && !scope.alternatives
                        && scope.component_def.is_none()
                        && !capture_thunk(plan, &plan.derives[id as usize]) =>
                {
                    let d = &plan.derives[id as usize];
                    let option = is_option(d.ty);
                    let mut read = crate::derive::call(plan, id, scope)?;
                    // The root cannot change during a derive. Wait for the
                    // first taken read so empty lists and short circuits
                    // retain their refusal boundary.
                    if scope.pending_derives.is_some()
                        && !callbacks.is_empty()
                        && d.owner.is_none()
                        && !option
                    {
                        let name = format!("$d{id}");
                        read = format!("({name}??={read})");
                        callback_reads.insert(name);
                    } else if let Some(reads) = &scope.range_reads {
                        if d.owner.is_none() && !option {
                            reads.borrow_mut().insert(id);
                            read = format!("($d{id}??={read})");
                        }
                    }
                    Some(Entry {
                        option,
                        ..entry(read, false)
                    })
                }
                Opcode::LoadDerive => {
                    let option = is_option(plan.derives[id as usize].ty);
                    finite_eval::lazy_derive_entry(plan, id, scope, traps, option)?
                }
                Opcode::None => Some(Entry {
                    option: true,
                    option_tag: Some(false),
                    value: (scope.finite_items
                        || scope.optional_style
                        || scope.authored_data.enabled())
                    .then_some(Value::NONE),
                    ..entry("null".into(), false)
                }),
                Opcode::Some => {
                    let mut value = pop(&mut stack)?;
                    if value.option {
                        return Err("nested option needs a record around its inner option".into());
                    }
                    if scope.page && !value.scalar {
                        value.js = format!("pageValue({},1)", value.js);
                        materialize(format!("$v{}", i.pc), &mut value, &mut statements);
                    }
                    Some(Entry {
                        option: true,
                        option_tag: Some(true),
                        value: (scope.finite_items
                            || scope.string_choices
                            || scope.authored_data.enabled())
                        .then(|| value.value.map(Value::some))
                        .flatten(),
                        ..value
                    })
                }
                Opcode::List | Opcode::Record => {
                    let n = match i.op {
                        Opcode::List => id as usize,
                        _ => plan.type_(TypesId(id)).fields.len as usize,
                    };
                    let values = stack.split_off(stack.len().checked_sub(n).ok_or("list items")?);
                    if i.op == Opcode::Record
                        && n > 1
                        && scope.authored_data.live()
                        && ops.get(at + 1).is_some_and(|i| i.op == Opcode::Field)
                    {
                        let field = dataset::project_record(values, ops.get(at + 1))?;
                        projected_record = true;
                        return Ok(Some(field));
                    }
                    let items: Vec<_> = values.iter().map(|v| v.js.as_str()).collect();
                    let mut list = entry(format!("[{}]", items.join(",")), false);
                    list.style_type = values.iter().find_map(|v| v.style_type);
                    list.empty = i.op == Opcode::List && n == 0;
                    if scope.page && n > 0 {
                        list.js = format!("pageValue({})", list.js);
                        materialize(format!("$v{}", i.pc), &mut list, &mut statements);
                    } else if ordered
                        && i.op == Opcode::List
                        && values.len() > 1
                        && (join_lists || values.iter().any(|item| item.value.is_none()))
                    {
                        printer::check_list(plan, &mut list);
                        materialize(format!("$v{}", i.pc), &mut list, &mut statements);
                    }
                    if scope.string_choices
                        || scope.credential_alternatives.is_some()
                        || (scope.finite_items
                            || matches!(scope.authored_data, dataset::Scope::NativeView))
                            && i.op == Opcode::List
                    {
                        list.value = values
                            .into_iter()
                            .map(|v| v.value)
                            .collect::<Option<Vec<_>>>()
                            .map(if i.op == Opcode::List {
                                Value::list
                            } else {
                                Value::record
                            });
                    }
                    Some(list)
                }
                Opcode::PendingMutation => Some(entry(format!("mutations[{id}].pending"), true)),
                Opcode::FailedMutation => {
                    Some(entry(format!("(mutations[{id}].failure!==null)"), true))
                }
                Opcode::FailureMutation => Some(printer::unprojected_payload(format!(
                    "mutations[{id}].failure"
                ))),
                Opcode::Send => {
                    let n = stack
                        .len()
                        .checked_sub(i.args[2] as usize)
                        .ok_or("send arguments")?;
                    let args: Vec<_> = stack.split_off(n).into_iter().map(|a| a.js).collect();
                    let name = plan.str(exact_plan::StrId(i.args[1] as u32));
                    if plan.facts.modules.uses_module_request(plan, name) {
                        let call = plan
                            .facts
                            .modules
                            .call(plan, name, &args)?
                            .ok_or("missing module")?;
                        statements.push_str(&format!("moduleSend({id},{call});"));
                    } else if plan.facts.app_module.has_source(name) {
                        let args = crate::app_data::esm::source_arguments(plan, name, &args)?;
                        statements.push_str(&format!("send({id},{},[{args}]);", quote(name)));
                    } else {
                        let source = crate::resource::sources::fetch_index(plan, name)
                            .ok_or("mutation needs a declared source")?;
                        statements.push_str(&format!("send({id},{source},[{}]);", args.join(",")));
                    }
                    None
                }
                Opcode::LoadResource => Some(printer::resource_value(plan, id)),
                Opcode::PendingResource => Some(entry(format!("resources[{id}].pending"), true)),
                Opcode::FailedResource => Some(entry(format!("resources[{id}].failed"), true)),
                Opcode::FailureResource => Some(printer::resource_failure(format!(
                    "resources[{id}].failure"
                ))),
                Opcode::LoadItem => {
                    let js = scope.row_item(plan, i.args[0]).ok_or_else(unlowered)?;
                    let scalar = crate::derive::scalar_page_item(plan, scope, i.args[0]);
                    let item = entry(js, scalar || scope.fixed_fields && id == 0);
                    Some(if scope.finite_items {
                        alternatives::item_alternatives(plan, scope, i.args[0], item)?
                    } else {
                        item
                    })
                }
                Opcode::LoadIndex if scope.uses_route_frames(plan) => {
                    Some(entry(format!("indices[{}]", id + scope.shift), true))
                }
                Opcode::LoadIndex => Some(entry(
                    frame.and_then(|f| f.1.clone()).ok_or_else(unlowered)?,
                    true,
                )),
                Opcode::LoadParam => Some(Entry {
                    carried: navigation.as_ref().is_some_and(|nav| nav.carried == id),
                    id_text: prove_id_text
                        .then(|| {
                            let arg = scope.command_args?.iter().nth(id as usize)?;
                            plan.with_dialog_arguments(|proof| {
                                id_text(proof, plan.arg(arg).expr, scope)
                            })
                            .map(Box::new)
                        })
                        .flatten(),
                    ..entry(format!("p{id}"), false)
                }),
                Opcode::LoadBound if id == 0 && frame.is_none() && !plan.mutations.is_empty() => {
                    Some(printer::unprojected_payload("v".into()))
                }
                Opcode::LoadBound => {
                    scope.record_outer_item_read(plan, i.args[0]);
                    let (name, _, failure, _) =
                        frame.filter(|f| f.0.is_some()).ok_or_else(unlowered)?;
                    let js = if (scope.flat || scope.shift > 0 || id > 0)
                        && scope.uses_route_frames(plan)
                    {
                        format!("items[{}]", id + scope.shift)
                    } else {
                        name.clone().unwrap()
                    };
                    Some(Entry {
                        failure: *failure,
                        needs_resource_projection: *failure,
                        ..entry(js, false)
                    })
                }
                Opcode::Eq | Opcode::Ne => {
                    let (b, a) = (pop(&mut stack)?, pop(&mut stack)?);
                    let scalar = plan.mutations.is_empty() && (a.scalar || b.scalar);
                    if !scalar {
                        Helper::Equal.require(plan);
                    }
                    let args = [a, b];
                    Some(Entry {
                        scalar_text: true,
                        bool_val: true,
                        condition_key: scope.string_choices.then(|| {
                            let condition_args = args.each_ref().map(Entry::condition_identity);
                            primitive(i.op, &condition_args, scalar)
                        }),
                        ..entry(primitive(i.op, &args, scalar), true)
                    })
                }
                op if let Some(n) = primitive_arity(op) => {
                    let mut args = stack.split_off(stack.len().checked_sub(n).ok_or("operands")?);
                    let mut value = if op == Opcode::Concat {
                        let folded = if scope.string_choices {
                            for arg in &mut args {
                                finite_eval::unfold(plan, arg, scope, traps)?;
                            }
                            finite_eval::concat_choices(&args[0], &args[1], scope)?
                        } else {
                            fold_concat(&args)
                        };
                        folded.unwrap_or_else(|| {
                            let mut value = entry(primitive(op, &args, true), true);
                            if prove_id_text && !scope.string_choices {
                                let right = args[1].id_text();
                                value.id_text =
                                    Some(Box::new(IdText::concat(args[0].id_text(), right)));
                            }
                            value
                        })
                    } else if scope.string_choices && op == Opcode::Not {
                        match &args[0].negates {
                            Some(positive) => Entry {
                                condition_key: positive.key.clone(),
                                ..entry(positive.js.clone(), true)
                            },
                            None => Entry {
                                negates: Some(args[0].condition()),
                                ..entry(primitive(i.op, &args, true), true)
                            },
                        }
                    } else {
                        entry(primitive(op, &args, true), true)
                    };
                    if op == Opcode::Concat {
                        value.text_bound = args[0]
                            .text_bound
                            .zip(args[1].text_bound)
                            .and_then(|(a, b)| a.checked_add(b));
                        if scope.numeric_style.is_some() {
                            value.template = finite_eval::Template::join(&args[0], &args[1]);
                        }
                        if scope.credential_alternatives.is_some() {
                            value = alternatives::attach(
                                value,
                                alternatives::concat(&args[0], &args[1]),
                            );
                        }
                        if ordered
                            && value
                                .text_bound
                                .is_none_or(|b| b > exact_plan::strings::MAX_STRING)
                        {
                            Helper::CheckedConcat.require(plan);
                            *traps = true;
                            value.value = None;
                            value.js = checked_concat(&args[0].js, &args[1].js);
                            // An immediate store evaluates its input once, at this point in the turn.
                            if !ops
                                .get(at + 1)
                                .is_some_and(|next| next.op == Opcode::StoreSlot)
                            {
                                materialize(format!("c{}", i.pc), &mut value, &mut statements);
                            }
                        }
                    } else if matches!(
                        op,
                        Opcode::Lt | Opcode::Le | Opcode::Gt | Opcode::Ge | Opcode::Not
                    ) {
                        value.scalar_text = true;
                        value.bool_val = true;
                    } else {
                        value.scalar_text = args.iter().all(|a| a.scalar_text);
                        if ordered && matches!(op, Opcode::Div | Opcode::Rem) {
                            materialize(format!("$v{}", i.pc), &mut value, &mut statements);
                        }
                    }
                    Some(value)
                }
                Opcode::Field if std::mem::take(&mut projected_record) => None,
                Opcode::Field => {
                    let record = pop(&mut stack)?;
                    if record.failure
                        && id == 1
                        && plan.mutations.is_empty()
                        && plan.resource_pages.is_empty()
                    {
                        return Err("resource failure message is host-specific".into());
                    }
                    let printed = record.project(plan, id);
                    let project = record.value.is_some() || scope.credential_alternatives.is_some();
                    Some(if project {
                        alternatives::attach(printed, alternatives::field(&record, id as usize))
                    } else {
                        printed
                    })
                }
                Opcode::CallFn => {
                    let row = plan.functions.get(id as usize).ok_or("function index")?;
                    let at = (stack.len().checked_sub(usize::from(row.arity)))
                        .ok_or("call_fn arguments")?;
                    let scalar_text = stack[at..].iter().all(|a| a.scalar_text);
                    let args = stack.drain(at..).map(|arg| arg.js).collect();
                    let form = arithmetic_fn(plan, row)?;
                    let mut value = entry(arithmetic_call(&form, args), true);
                    value.scalar_text = scalar_text;
                    if ordered {
                        materialize(format!("$v{}", i.pc), &mut value, &mut statements);
                    }
                    Some(value)
                }
                Opcode::Call if id == Stdlib::RangeFrame as u32 => {
                    let end = pop(&mut stack)?.js;
                    let start = pop(&mut stack)?.js;
                    let target = pop(&mut stack)?.js;
                    Some(entry(
                        format!("rangeFrame({target},{start},{end},typeof k==='undefined'?null:k)"),
                        false,
                    ))
                }
                Opcode::Call if id == Stdlib::Frame as u32 || id == Stdlib::Measure as u32 => {
                    let target = pop(&mut stack)?;
                    let measure = id == Stdlib::Measure as u32;
                    Some(entry(
                        format!(
                            "elementGeometry({},typeof k==='undefined'?null:k,{measure})",
                            target.js
                        ),
                        false,
                    ))
                }
                Opcode::Call if scope.numeric_style.is_some() && id == Stdlib::ToString as u32 => {
                    let arg = pop(&mut stack)?;
                    Some(finite_eval::Template::slot(arg))
                }
                Opcode::Call if scope.timer_clock && id == Stdlib::PerformanceNow as u32 => {
                    Some(entry("$clockAt".into(), true))
                }
                Opcode::Call
                    if id == Stdlib::PerformanceNow as u32
                        && crate::admission::clock::action_clock(plan) =>
                {
                    Some(entry("actionElapsed()".into(), true))
                }
                Opcode::Call => {
                    let mut forwards = false;
                    if let Some(nav) = navigation.as_mut() {
                        if let Some(
                            f @ (Stdlib::Go
                            | Stdlib::Push
                            | Stdlib::Replace
                            | Stdlib::Open
                            | Stdlib::Reset),
                        ) = Stdlib::from_wire(id as u8)
                        {
                            if let Some(address) = stack.last() {
                                hint_values(address, nav.hints);
                                forwards =
                                    address.carried && matches!(f, Stdlib::Go | Stdlib::Push);
                            }
                        }
                    }
                    let known = scope
                        .credential_alternatives
                        .is_some()
                        .then(|| alternatives::call(plan, id, &stack))
                        .flatten();
                    let short_encode = id == Stdlib::EncodeRouteSegment as u32
                        && stack.last().is_some_and(|a| a.number_text || a.bool_text);
                    let mut printed = Entry {
                        forwards,
                        ..call(
                            plan,
                            &mut stack,
                            id,
                            traps,
                            ordered,
                            scope.page,
                            known.as_ref(),
                        )?
                    };
                    // An immediate mapping checks the range and produces the
                    // final list at this same point, even for a discarded result.
                    let mapped = !scope.page
                        && id == Stdlib::Range as u32
                        && ops.get(at + 1).is_some_and(|next| next.op == Opcode::Map);
                    if ordered
                        && !mapped
                        && !short_encode
                        && printer::can_refuse(plan, i)
                        && printed.value.is_none()
                    {
                        materialize(format!("$v{}", i.pc), &mut printed, &mut statements);
                    }
                    Some(if let Some(known) = known {
                        alternatives::attach(printed, known)
                    } else {
                        printed
                    })
                }
                Opcode::MoreResource | Opcode::RetryResource => {
                    let demand = choose(i.op == Opcode::MoreResource, "more", "retry");
                    statements.push_str(&format!("pageDemand({id},'{demand}');"));
                    None
                }
                Opcode::Refresh => {
                    let effect = match (
                        transactional,
                        scope.guarded_resource
                            || guarded(plan, None)
                            || crate::mutation::can_cycle_gates(plan),
                    ) {
                        (true, _) => format!("forced.add({id});"),
                        _ if !statements.is_empty() => {
                            return Err("resource action has several effects".into());
                        }
                        (false, true) => format!("refresh({id},true);"),
                        (false, false) => format!("ask({id},true);"),
                    };
                    statements.push_str(&effect);
                    None
                }
                Opcode::StoreSlot if plan.router.is_some_and(|r| r.0 == id) => {
                    let mut value = pop(&mut stack)?;
                    if let Some(nav) = navigation.as_mut() {
                        nav.forwards = Some(
                            nav.forwards.is_none()
                                && value.forwards
                                && callbacks.is_empty()
                                && choices.is_empty()
                                && joins.is_empty(),
                        );
                    }
                    if defer_writes {
                        materialize(format!("$s{}", i.pc), &mut value, &mut statements);
                        let store = format!("nav={};", value.js);
                        if straight_stores {
                            deferred_stores.push(store);
                        } else {
                            statements.push_str(&format!("$stores.push(()=>nav={});", value.js));
                        }
                    } else {
                        statements.push_str(&format!("nav={};", value.js));
                    }
                    None
                }
                Opcode::StoreSlot => {
                    let slot = &plan.slots[id as usize];
                    let mut value = pop(&mut stack)?;
                    if defer_writes {
                        materialize(format!("$s{}", i.pc), &mut value, &mut statements);
                    }
                    let value =
                        crate::list_maximum::write(plan, slot.ty, value.js, plan.str(slot.name));
                    let site = finite_writes::Site::Store(code, i.pc);
                    let value = match finite_writes::store_check(plan, slot.ty, site) {
                        Some(check) => format!("{check}({value},{})", quote(plan.str(slot.name))),
                        None => value,
                    };
                    if !transactional && !statements.is_empty() {
                        return Err("resource action has several writes".into());
                    }
                    let store = match transactional {
                        _ if (scope.instances || scope.component_def.is_some())
                            && slot.owner.is_some() =>
                        {
                            format!("routeWrite({},k,{value});", state()?)
                        }
                        false => format!("s{}={value};", state()?),
                        true => format!("write({},{value});", state()?),
                    };
                    if defer_writes {
                        if straight_stores {
                            deferred_stores.push(store);
                        } else {
                            statements.push_str(&format!("$stores.push(()=>{{{store}}});"));
                        }
                    } else {
                        statements.push_str(&store);
                    }
                    None
                }
                Opcode::Return => None,
                // The use's callback for the prop runs the caller's action inside this turn.
                Opcode::CallActionProp => {
                    let (_, prop) = plan
                        .component_action_prop(exact_plan::ActionsId(id))
                        .filter(|(def, _)| scope.component_def.is_some_and(|d| d.0 == def.0))
                        .ok_or("action prop outside its component")?;
                    let at = (stack.len().checked_sub(i.args[1] as usize))
                        .ok_or("action prop arguments")?;
                    let mut args: Vec<String> =
                        stack.split_off(at).into_iter().map(|v| v.js).collect();
                    let handler = scope.command_site.as_ref().map(|site| site.event);
                    if handler.is_some() || scope.callback_event {
                        let action = exact_plan::ActionsId(id);
                        args.extend(crate::commands::callback_event(plan, action, handler)?);
                    }
                    statements.push_str(&format!("$f[{prop}]({});", args.join(",")));
                    None
                }
                Opcode::Command => {
                    let count = i.args[1] as usize;
                    let command = plan.str(exact_plan::StrId(id));
                    let args = stack
                        .split_off(stack.len().checked_sub(count).ok_or("command arguments")?)
                        .into_iter()
                        .map(|mut value| {
                            if matches!(command, "showModal" | "close") {
                                if let Some(IdText::Constant(text)) =
                                    value.id_text.take().map(|proof| *proof)
                                {
                                    return quote(&text);
                                }
                            }
                            value.js
                        })
                        .collect::<Vec<_>>();
                    statements.push_str(&crate::commands::lower(
                        plan,
                        command,
                        &args,
                        scope.command_site.as_ref(),
                        scope.callback_event,
                    )?);
                    None
                }
                Opcode::NativeProps if scope.authored_data.group(&ops, at) => Some(
                    scope
                        .authored_data
                        .lower_group(plan, &mut stack, id, i.pc)?,
                ),
                Opcode::NativeProps if errors.is_some() => {
                    stack.truncate(
                        stack
                            .len()
                            .checked_sub(id as usize * 2)
                            .ok_or("refused operation arguments")?,
                    );
                    errors.as_mut().unwrap().push(CollectedError {
                        message: unlowered(),
                        command_pc: None,
                    });
                    Some(entry("undefined".into(), true))
                }
                op => {
                    let js = page_read(plan, op, id).ok_or_else(unlowered)?;
                    let row = exact_plan::ResourcesId(id);
                    if plan.pagination(row).is_none()
                        && !(op == Opcode::CurrentResource && printer::has_current(plan, row))
                    {
                        return Err("current requires a paginated resource on the web".into());
                    }
                    Some(if op == Opcode::FailureMoreResource {
                        printer::resource_failure(js)
                    } else {
                        entry(js, true)
                    })
                }
            })
        })();
        // A derive without a component, cached or lazy read needs its body here.
        let next = match next {
            Ok(None) if i.op == Opcode::LoadDerive => {
                printer::inline_derive(plan, id, scope, errors.as_deref_mut(), traps).map(Some)
            }
            other => other,
        };
        let push = || -> Checked<()> {
            let next = match next {
                Ok(next) => next,
                Err(e) => match errors.as_mut() {
                    None => return Err(e),
                    Some(errors) => {
                        errors.push(CollectedError {
                            message: e,
                            command_pc: (i.op == Opcode::Command).then_some(i.pc),
                        });
                        match i.op {
                            Opcode::StoreSlot
                            | Opcode::Refresh
                            | Opcode::MoreResource
                            | Opcode::RetryResource
                            | Opcode::Send
                            | Opcode::CallActionProp
                            | Opcode::Command => {
                                statements.push(';');
                                None
                            }
                            _ => Some(Entry {
                                option: i.op == Opcode::Some
                                    || i.op == Opcode::Call
                                        && Stdlib::from_wire(id as u8).is_some_and(optional_result),
                                ..entry("undefined".into(), false)
                            }),
                        }
                    }
                },
            };
            if let Some(mut next) = next {
                if scope.numeric_style.is_some() || scope.svg_length.is_some() {
                    next.style_input(plan, scope, i);
                }
                if ordered && i.op == Opcode::LoadDerive && crate::derive::read_may_refuse(plan, id)
                {
                    materialize(format!("$v{}", i.pc), &mut next, &mut statements);
                }
                stack.push(next);
            } else if matches!(i.op, Opcode::Str | Opcode::Number | Opcode::Bool) {
                return Err(unlowered());
            }
            Ok(())
        };
        push()?;
    }
    let finish = || {
        if !choices.is_empty() || !joins.is_empty() {
            return Err("unclosed resource branch".into());
        }
        if !callback_reads.is_empty() {
            let declarations = callback_reads
                .iter()
                .map(|name| format!("let {name};"))
                .collect::<String>();
            statements.insert_str(0, &declarations);
        }
        match (statements.is_empty(), stack.len()) {
            (true, 0)
                if action
                    && ops.iter().all(|i| {
                        matches!(
                            i.op,
                            Opcode::Bool
                                | Opcode::Number
                                | Opcode::Str
                                | Opcode::Unit
                                | Opcode::BindLocal
                                | Opcode::LoadLocal
                                | Opcode::LoadParam
                                | Opcode::DropLocal
                                | Opcode::Pop
                                | Opcode::Return
                        )
                    }) =>
            {
                Ok(entry(String::new(), false))
            }
            (true, 1) => Ok(stack.pop().unwrap()),
            (false, 0) if straight_stores => {
                statements.push_str(&deferred_stores.concat());
                Ok(entry(statements, false))
            }
            (false, 0) if defer_writes => Ok(entry(
                format!("const $stores=[];{statements}for(const $store of $stores)$store();"),
                false,
            )),
            (false, 0) => Ok(entry(statements, false)),
            (false, 1) if ordered || !callback_reads.is_empty() => {
                let mut result = stack.pop().unwrap();
                result.js = format!("(()=>{{{statements}return {};}})()", result.js);
                Ok(result)
            }
            _ => Err("resource expression result".into()),
        }
    };
    finish()
}

#[cfg(test)]
#[path = "expr_fn_tests.rs"]
mod fn_tests;
