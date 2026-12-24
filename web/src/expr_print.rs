use super::{
    call_form, entry, known, opcode, Checked, Condition, Disposition, Entry, Helper, Scope,
    StyleType,
};
use crate::plan::Plan;
use crate::resource::{comma, guarded, quote};
use crate::visit_writes::finite_writes;
use exact_plan::bytecode::{
    js_binary_operator, js_number_literal, stdlib_list_stepped, stdlib_returns_option, Instruction,
    MAX_VALUE_BYTES, MAX_VALUE_DEPTH, MAX_VALUE_NODES,
};
use exact_plan::{Opcode, Stdlib, Value};

/// `form` with `{0}`, `{1}` and `{2}` replaced by the arguments, in one pass.
pub(crate) fn print(form: &str, args: &[impl AsRef<str>]) -> String {
    let mut out = String::new();
    let mut rest = form;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        match rest[at + 1..]
            .split_once('}')
            .and_then(|(n, after)| Some((args.get(n.parse::<usize>().ok()?)?, after)))
        {
            Some((arg, after)) => {
                out.push_str(arg.as_ref());
                rest = after;
            }
            None => {
                out.push('{');
                rest = &rest[at + 1..];
            }
        }
    }
    out + rest
}

impl Entry {
    pub(super) fn simple_read(&self) -> bool {
        !self.js.starts_with('[')
            && self
                .js
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_$.[]".contains(c))
    }
}

pub(super) struct Subject {
    name: String,
    argument: String,
}

pub(super) fn option_test(top: &mut Entry, depth: usize, scope: &Scope, traps: bool) -> Entry {
    // A known arm can still have a subject whose evaluation may refuse.
    let tag = top.option_tag.filter(|_| scope.string_choices);
    let mut test = Entry {
        condition_taken: tag.filter(|_| traps),
        value: tag.filter(|_| !traps).map(Value::Bool),
        ..Entry::default()
    };
    if test.value.is_none() && top.value.is_none() && !top.simple_read() {
        // JumpIfNone leaves the subject on the stack for Unwrap. The test
        // and its arm share a name until the two paths meet.
        let name = format!("m{depth}");
        let argument = std::mem::replace(&mut top.js, name.clone());
        test.condition_key = scope.alternatives.then(|| format!("{name}={argument}"));
        test.subject = Some(std::rc::Rc::new(Subject { name, argument }));
    }
    test.js = format!("({}!==null)", top.js);
    test
}

impl Condition {
    pub(super) fn printed_len(&self) -> usize {
        self.js.len() + self.subject.as_ref().map_or(0, |s| s.argument.len())
    }

    pub(super) fn select(&self, yes: &str, no: &str) -> String {
        if let (None, Some(s)) = (self.taken, &self.subject) {
            if yes == s.name {
                return format!("({}??{no})", s.argument);
            }
        }
        let body = match self.taken {
            Some(taken) => format!("({},{})", self.js, if taken { yes } else { no }),
            None => conditional(&self.js, yes, no),
        };
        match &self.subject {
            Some(s) => format!("({}=>{body})({})", s.name, s.argument),
            None => body,
        }
    }

    pub(super) fn branch(&self, yes: &str, no: &str) -> String {
        let body = format!("if({}){{{yes}}}else{{{no}}}", self.js);
        match &self.subject {
            Some(s) => format!("{{const {}={};{body}}}", s.name, s.argument),
            None => body,
        }
    }
}

pub(crate) fn conditional(condition: &str, yes: &str, no: &str) -> String {
    // A short-circuit branch keeps its left operand on the stack. Printing
    // that operand twice doubles the script at each link in a chain.
    // Keep the established spelling for a single test. Fold a conjunction
    // when its operand already contains a branch.
    if condition == no && (no.contains('?') || no.contains("||") || no.contains("&&")) {
        return format!("({no}&&{yes})");
    }
    let test = condition.strip_suffix(')').unwrap_or_default();
    if test.strip_prefix("(!") == Some(no) {
        return format!("({no}||{yes})");
    }
    // $num returns a number or null. Its fallback must stay lazy even for zero.
    if yes.starts_with("$num(") && condition == format!("({yes}!==null)") {
        return format!("({yes}??{no})");
    }
    format!("({condition}?{yes}:{no})")
}

pub(crate) fn primitive_arity(op: Opcode) -> Option<usize> {
    match op {
        Opcode::Neg | Opcode::Not => Some(1),
        Opcode::Eq | Opcode::Ne => Some(2),
        _ => js_binary_operator(op).map(|_| 2),
    }
}

pub(crate) fn primitive(op: Opcode, args: &[impl AsRef<str>], scalar: bool) -> String {
    if matches!(op, Opcode::Eq | Opcode::Ne) {
        let (a, b) = (args[0].as_ref(), args[1].as_ref());
        match (op, scalar) {
            (Opcode::Eq, true) => format!("({a}==={b})"),
            (Opcode::Ne, true) => format!("({a}!=={b})"),
            (Opcode::Eq, false) => format!("(equal({a},{b}))"),
            _ => format!("(!equal({a},{b}))"),
        }
    } else if let Some(bin) = js_binary_operator(op) {
        format!("({}{bin}{})", args[0].as_ref(), args[1].as_ref())
    } else {
        let Disposition::Lowered(form) = opcode(op) else {
            unreachable!("primitive opcode {op:?}");
        };
        print(form, args)
    }
}

pub(super) fn merge_entries(
    no: &mut [Entry],
    yes: Vec<Entry>,
    test: &Condition,
    mut arms: Option<(&mut String, &mut String, String)>,
    scope: &super::Scope,
) -> Checked<()> {
    if no.len() != yes.len() {
        return Err("resource conditional arms need equal stack and local shapes".into());
    }
    fn source(value: &Entry) -> &str {
        value.binding.as_ref().map_or(&value.js, |(js, _)| js)
    }
    for (index, (no, yes)) in no.iter_mut().zip(yes).enumerate() {
        no.needs_resource_projection |= yes.needs_resource_projection;
        let (yes_js, no_js) = (source(&yes), source(no));
        if yes_js != no_js {
            scope.spend(test.printed_len() + yes_js.len() + no_js.len())?;
            let js = if let Some((yes, no, prefix)) = arms.as_mut() {
                let name = format!("{prefix}{index}");
                yes.push_str(&format!("var {name}={yes_js};"));
                no.push_str(&format!("var {name}={no_js};"));
                name
            } else {
                test.select(yes_js, no_js)
            };
            *no = Entry {
                style_type: yes.join_type(no),
                option: yes.option || no.option,
                needs_resource_projection: no.needs_resource_projection,
                ..entry(js, yes.scalar && no.scalar)
            };
        }
    }
    Ok(())
}

pub(super) fn unprojected_payload(js: String) -> Entry {
    Entry {
        needs_resource_projection: true,
        ..entry(js, false)
    }
}

pub(super) fn resource_failure(js: String) -> Entry {
    Entry {
        failure: true,
        option: true,
        ..unprojected_payload(js)
    }
}

pub(super) fn resource_value(plan: &Plan, id: u32) -> Entry {
    use crate::resource::sources::{form, Form};
    let js = format!("resources[{id}].value");
    let kind = plan.type_(plan.resources[id as usize].ty).kind;
    match form(kind) {
        Form::Scalar(_) => entry(js, true),
        _ => unprojected_payload(js),
    }
}

/// A constant as script, where it has one.
pub(super) fn literal(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) => js_number_literal(*n),
        Value::Bool(b) => Some(b.to_string()),
        Value::Option(None) => Some("null".into()),
        Value::Option(Some(v)) if !matches!(**v, Value::Option(_)) => literal(v),
        v => v.as_str().map(quote),
    }
}

/// Whether `f` answers an option.
pub(super) fn optional_result(f: Stdlib) -> bool {
    stdlib_returns_option(f)
}

/// Apply the evaluator's standard function to arguments the build knows.
pub(crate) fn fold_function(plan: &Plan, f: Stdlib, args: &[Value]) -> Option<Value> {
    if f.arity() == 0 || f == Stdlib::PerformanceNow {
        return None;
    }
    exact_core_eval::calls::handler(f)?;
    let mut asm = exact_plan::asm::Asm::new();
    for i in 0..f.arity() {
        asm.load_param(i as u16);
    }
    asm.call(f);
    let bytes = asm.finish();
    let steps = exact_core_eval::lower(&bytes).ok()?;
    let mut scope = crate::bindings::ConstantScope {
        params: args,
        ..Default::default()
    };
    exact_core_eval::run(&steps, plan, &mut scope).ok()
}

pub(crate) fn event_arguments(
    plan: &Plan,
    census: &mut crate::census::Census,
    scope: &super::Scope,
    handler: &exact_plan::HandlersRow,
    site: &str,
    body: String,
) -> String {
    let action = plan.action(handler.action);
    let (args, body) = if let Some((_, bound)) = plan.view_event(handler) {
        let payload = (bound.len..action.params.len)
            .enumerate()
            .map(|(i, param)| format!("const p{param}=e.args[{i}];"))
            .collect::<String>();
        (bound, payload + &body)
    } else {
        (handler.args, body)
    };
    let authored = args.len as usize;
    if authored == 0 {
        return body;
    }
    let mut scope = scope.clone();
    scope.ordered = true;
    let mut parameters = Vec::with_capacity(authored);
    let mut values = Vec::with_capacity(authored);
    let mut checks = String::new();
    for (index, (arg, param)) in args.iter().zip(action.params.iter()).enumerate() {
        let code = plan.arg(arg).expr;
        let mut value = census.expression(plan, code, &scope, site);
        let local = format!("p{index}");
        let place = finite_writes::Site::Argument(code);
        if let Some(check) = finite_writes::argument_check(plan, handler.action, param, place) {
            let name = quote(plan.str(plan.param(param).name));
            if authored == 1 {
                value = format!("{check}({value},{name})");
            } else {
                checks.push_str(&format!("{check}({local},{name});"));
            }
        }
        parameters.push(local);
        values.push(value);
    }
    if checks.is_empty() {
        return parameters
            .into_iter()
            .zip(values)
            .rev()
            .fold(body, |body, (local, value)| {
                format!("(({local})=>{{{body}}})({value});")
            });
    }
    format!(
        "(({})=>{{{checks}{body}}})({});",
        parameters.join(","),
        values.join(",")
    )
}

pub(super) fn joins_strings(instruction: &Instruction) -> bool {
    instruction.op == Opcode::Call && instruction.args[0] == Stdlib::Join as u64
}

pub(super) fn check_list(plan: &Plan, value: &mut Entry) {
    Helper::CheckedList.require(plan);
    value.js = format!(
        "$checkedList({},{MAX_VALUE_BYTES},{MAX_VALUE_NODES},{MAX_VALUE_DEPTH})",
        value.js
    );
}

pub(super) fn inline_derive(
    plan: &Plan,
    id: u32,
    scope: &Scope,
    errors: Option<&mut Vec<super::CollectedError>>,
    traps: &mut bool,
) -> Checked<Entry> {
    let d = &plan.derives[id as usize];
    let option = plan.type_(d.ty).kind == exact_plan::TypeKind::Option;
    if let Some(kind) = scope.proof_kind {
        return super::analysis::proof_read(plan, scope, kind, id, option);
    }
    let owner = scope.owner(plan, d.owner)?;
    let mut value = super::lower_checked(plan, d.body, &owner, errors, traps, None)?;
    if scope.string_choices && value.condition_key.is_none() {
        value.condition_key = Some(value.js.clone());
    }
    if !super::capture_thunk(plan, d) && crate::active::numeric(plan, d.ty) && guarded(plan, None) {
        *traps = true;
        plan.facts.expr_finite.set(true);
        value.js = format!("finite({},{})", value.js, quote(plan.str(d.name)));
    }
    if plan.facts.development {
        value.js = format!(
            "($work.derives[{id}]=($work.derives[{id}]||0)+1,{})",
            value.js
        );
    }
    value.option = option;
    Ok(value)
}

pub(super) fn ordered_instruction(plan: &Plan, instruction: &Instruction) -> bool {
    matches!(instruction.op, Opcode::CallFn | Opcode::Div | Opcode::Rem)
        || can_refuse(plan, instruction)
}

pub(crate) fn can_refuse(plan: &Plan, instruction: &Instruction) -> bool {
    let id = instruction.args[0] as usize;
    match instruction.op {
        Opcode::Concat | Opcode::Unwrap => true,
        Opcode::List => id > 1,
        Opcode::Call => Stdlib::from_wire(id as u8).is_some_and(super::call_can_refuse),
        Opcode::LoadDerive => crate::derive::read_may_refuse(plan, id as u32),
        _ => false,
    }
}

pub(super) fn has_current(plan: &Plan, id: exact_plan::ResourcesId) -> bool {
    let row = plan.resource(id);
    crate::resource::sources::platform(plan, row)
        || plan.facts.app_module.has_owned_sources()
            && row.each.is_empty()
            && crate::app_data::esm::resource(plan, row)
}

pub(crate) fn page_read(plan: &Plan, op: Opcode, id: u32) -> Option<String> {
    if op == Opcode::CurrentResource
        && crate::resource::sources::platform(plan, plan.resource(exact_plan::ResourcesId(id)))
    {
        return Some(format!(
            "(resources[{id}].enabled&&resources[{id}].platform.sequence>0)"
        ));
    }
    let field = match op {
        Opcode::CurrentResource => "current",
        Opcode::HasMoreResource => "hasMore",
        Opcode::CappedResource => "capped",
        Opcode::PendingMoreResource => "pendingMore",
        Opcode::FailedMoreResource => "failedMore",
        Opcode::FailureMoreResource => "failureMore",
        _ => return None,
    };
    Some(format!("resources[{id}].{field}"))
}

pub(crate) fn request_expr(plan: &Plan, code: exact_plan::Code) -> Checked<String> {
    let page = !plan.resource_pages.is_empty();
    let scope = super::Scope {
        page,
        turns: page,
        ..Default::default()
    };
    super::lower(plan, code, &scope)
}

// Each evaluation gets one counter, shared by calls and their nested callbacks.
pub(super) fn page_budget(ops: &[Instruction], out: &mut String) {
    let callbacks = ops
        .iter()
        .any(|i| matches!(i.op, Opcode::Map | Opcode::Filter));
    if callbacks
        || ops.iter().any(|i| {
            i.op == Opcode::Call
                && Stdlib::from_wire(i.args[0] as u8).is_some_and(stdlib_list_stepped)
        })
    {
        out.push_str(
            "let $left=pageSteps;const $step=n=>{if(($left-=n)<0)throw Error('IterationLimit');};",
        );
    }
    if callbacks {
        out.push_str(concat!(
            "const $each=(items,filter,fn)=>{let size;const kept=[];",
            "for(let i=0;i<items.length;i++){$step(1);const v=fn(items[i],i);",
            "if(filter&&!v)continue;const item=filter?items[i]:v;",
            "size=pageSize(item,size);kept.push(item)}return kept};"
        ));
    }
}

fn page_list_call(plan: &Plan, f: Stdlib, args: &[Entry]) -> Checked<Entry> {
    use Stdlib::*;
    let body = match f {
        Range => {
            Helper::Range.require(plan);
            "if(Number.isInteger(a)&&a>=0)$step(a);return $range(a)"
        }
        Join => {
            Helper::CheckedJoin.require(plan);
            return Ok(entry(format!(
                "((a,b)=>{{$step(a.length);return $checkedJoin(a,b,{})}})({},{})",
                exact_plan::strings::MAX_STRING, args[0].js, args[1].js
            ), true));
        }
        Sum => "$step(a.length);return a.reduce((s,x)=>s+x,0)",
        Concat => "$step(a.length+b.length);return a.concat(b)",
        Flat => "$step(a.length);for(const list of a)$step(list.length);return a.flat()",
        Split => "const parts=a.split(b,$left+1);$step(parts.length);return parts.map(p=>p.toWellFormed())",
        Slice => concat!(
            "if(typeof a==='string')return a.slice(b,c).toWellFormed();",
            "const index=n=>{n=Math.trunc(n)||0;return n<0?Math.max(a.length+n,0):Math.min(n,a.length)};",
            "$step(Math.max(0,index(c)-index(b)));return a.slice(b,c)"
        ),
        Includes => concat!(
            "if(typeof a==='string')return a.includes(b);",
            "for(const x of a){$step(1);if(x===b||x!==x&&b!==b)return true}return false"
        ),
        IndexOf => concat!(
            "if(typeof a==='string')return a.indexOf(b);",
            "for(let i=0;i<a.length;i++){$step(1);if(a[i]===b)return i}return -1"
        ),
        _ => return Err(format!("unhandled stepped page function {f:?}")),
    };
    let args = comma(args.iter().map(|v| v.js.as_str()));
    let mut value = entry(
        format!("((a,b,c)=>{{{body}}})({args})"),
        matches!(f, Sum | Includes | IndexOf),
    );
    if matches!(f, Concat | Flat | Split) {
        value.js = format!("pageValue({})", value.js);
    }
    Ok(value)
}

/// The compiler supplies an empty string for the default locale.
pub(crate) fn check_format<'a>(f: Stdlib, text: impl Fn(usize) -> Option<&'a str>) -> Checked<()> {
    if f.localized() && text(f.arity() - 1) != Some("") {
        return Err(format!("Live {} needs the default en-US locale", f.name()));
    }
    Ok(())
}

/// A standard call, folded where its arguments are constant, else printed by its disposition.
pub(super) fn call(
    plan: &Plan,
    stack: &mut Vec<Entry>,
    id: u32,
    traps: &mut bool,
    ordered: bool,
    page: bool,
    analysed: Option<&Entry>,
) -> Checked<Entry> {
    let f = Stdlib::from_wire(id as u8).ok_or("resource standard function")?;
    let args = stack.split_off(stack.len().checked_sub(f.arity()).ok_or("call arguments")?);
    if page && stdlib_list_stepped(f) {
        *traps = true;
        return page_list_call(plan, f, &args);
    }
    let folded = match analysed {
        Some(value) => value.value.clone(),
        None => {
            let constant: Option<Vec<Value>> = args.iter().map(|arg| arg.value.clone()).collect();
            constant.and_then(|args| fold_function(plan, f, &args))
        }
    };
    if let Some(folded) = folded.and_then(known) {
        return Ok(folded);
    }
    if ordered && f == Stdlib::Join {
        Helper::CheckedJoin.require(plan);
        *traps = true;
        return Ok(entry(
            format!(
                "$checkedJoin({},{},{})",
                args[0].js,
                args[1].js,
                exact_plan::strings::MAX_STRING
            ),
            true,
        ));
    }
    if ordered && f == Stdlib::Range {
        Helper::RangeLimit.require(plan);
    }
    if f == Stdlib::ParseNumber {
        if let Some((row, index)) = &args[0].projection {
            Helper::Parsed.require(plan);
            return Ok(Entry {
                option: true,
                style_type: Some(StyleType::Number),
                ..entry(format!("$parsed({row},{index})"), false)
            });
        }
    }
    let text = |i: usize| args[i].value.as_ref()?.as_str();
    check_format(f, text)?;
    use Stdlib::{At, Concat, First, Flat, Range, Slice, SortBy, Split};
    let (disposition, helper) = call_form(f, |i| args[i].value.clone());
    let list = matches!(f, Concat | Flat | Slice | Split | Range | SortBy);
    let (style_type, empty) = match f {
        First | At => (args[0].selected_type(), false),
        Flat | SortBy => (args[0].style_type, args[0].empty),
        Slice => {
            let bound = |i: usize| args[i].value.as_ref()?.as_number().map(f64::trunc);
            let empty = match (bound(1), bound(2)) {
                (_, Some(0.0)) => true,
                (Some(a), Some(b)) => a >= b && (a < 0.0) == (b < 0.0),
                _ => args[1].simple_read() && args[1].js == args[2].js,
            };
            (args[0].style_type, args[0].empty || empty)
        }
        Concat => (args[0].join_type(&args[1]), args[0].empty && args[1].empty),
        _ => (
            match f.returns() {
                "string" | "list<string>" | "option<string>" => Some(StyleType::Text),
                "number" | "list<number>" | "option<number>" => Some(StyleType::Number),
                _ => None,
            },
            false,
        ),
    };
    let mut value = match disposition {
        Disposition::Lowered(_) if f == Stdlib::ToString && args[0].needs_resource_projection => {
            Err("resource text needs a scalar projection".into())
        }
        Disposition::Lowered(form) => {
            if let Some(helper) = helper {
                *traps |= matches!(helper, Helper::Range);
                helper.require(plan);
            }
            let option = optional_result(f);
            let scalar_text = f == Stdlib::ToString && args[0].scalar_text;
            let bool_text = f == Stdlib::ToString && args[0].bool_val;
            Ok(Entry {
                option,
                text_bound: scalar_text.then_some(32),
                number_text: scalar_text && !bool_text,
                bool_text,
                ..entry(print(form, &args), !option && !list)
            })
        }
        Disposition::Elsewhere(_) if f == Stdlib::QuerySelectorAll => {
            Helper::SelectIds.require(plan);
            Ok(entry(print("$selectIds(r,{0})", &args), false))
        }
        Disposition::Elsewhere(_) if plan.router.is_some() && f != Stdlib::PerformanceNow => {
            if f == Stdlib::EncodeRouteSegment && (args[0].number_text || args[0].bool_text) {
                let mut e = args.into_iter().next().unwrap();
                if e.number_text {
                    e.js = format!("{}.replace('+','%2B')", e.js);
                    // Only `+` in scientific notation (`1e+21`) escapes to `%2B` (+2 bytes).
                    e.text_bound = e.text_bound.map(|b| b + 2);
                }
                e.number_text = false;
                e.bool_text = false;
                e.scalar = true;
                Ok(e)
            } else {
                let mut args = args.into_iter().map(|a| a.js).collect();
                Ok(entry(crate::routes::call(plan, f, &mut args)?, false))
            }
        }
        _ => Err(format!("resource standard function:{f:?}")),
    }?;
    value.style_type = style_type;
    value.empty = empty;
    // The escape helper checks expansion before allocating its output on every path.
    if ordered && f == Stdlib::EscapeHtml {
        *traps = true;
    } else if ordered
        && super::calls::check(f) == super::calls::CallCheck::StringExtent
        && value
            .text_bound
            .is_none_or(|b| b > exact_plan::strings::MAX_STRING)
    {
        Helper::CheckedText.require(plan);
        *traps = true;
        value.js = format!(
            "$checkedText({},{})",
            value.js,
            exact_plan::strings::MAX_STRING
        );
    }
    Ok(value)
}

#[cfg(test)]
#[path = "expr_print_tests.rs"]
mod tests;
