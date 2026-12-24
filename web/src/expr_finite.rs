//! Lazy derive unfolding for `expr::finite()` (`LLP 1243.001` D2).
//!
//! When `derive_cache` is enabled, branch-condition derives inside `expr::finite()`
//! emit `dN(...)` calls without recursively unfolding the derive's entire DAG,
//! while value-position derives unfold on demand to prove finite literal alternatives.

use super::{capture_thunk, entry, known, lower_checked, Checked, Entry, Scope};
use crate::plan::Plan;
use exact_plan::bytecode::{instructions, Instruction};
use exact_plan::{Code, Opcode, Stdlib, TypeKind, TypesId, Value};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
pub(crate) struct StyleFacts {
    const_derives: OnceCell<Vec<Cell<Option<bool>>>>,
    subjects: RefCell<HashMap<exact_plan::RegionsId, Option<StyleType>>>,
}

/// Lists and options expose the same payload through a row, a match
/// or a selection. A map takes its payload from the callback result.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StyleType {
    Record(TypesId),
    Text,
    Number,
    // A selection from a proven empty list has no possible payload.
    Absent,
}

fn payload(plan: &Plan, mut ty: TypesId) -> Option<StyleType> {
    while let Some(inner) = plan.type_(ty).elem {
        ty = inner;
    }
    match plan.type_(ty).kind {
        TypeKind::Record => Some(StyleType::Record(ty)),
        TypeKind::String => Some(StyleType::Text),
        TypeKind::Number => Some(StyleType::Number),
        _ => None,
    }
}

impl Entry {
    pub(super) fn selected_type(&self) -> Option<StyleType> {
        self.empty.then_some(StyleType::Absent).or(self.style_type)
    }

    pub(super) fn join_type(&self, other: &Self) -> Option<StyleType> {
        match self.style_type {
            Some(StyleType::Absent) => other.style_type.or(self.style_type),
            ty => ty.or(other.style_type),
        }
    }

    // Compare repeated conditions on the path to a possibly empty list.
    pub(super) fn arm(&self, taken: bool) -> (&str, bool) {
        match &self.negates {
            Some(test) => (test.key(), !taken),
            None => (self.condition_identity(), taken),
        }
    }

    pub(super) fn project(&self, plan: &Plan, id: u32) -> Self {
        let mut field = entry(format!("{}[{id}]", self.js), false);
        field.projection = Some((self.js.clone(), id));
        field.style_type = match self.style_type {
            Some(StyleType::Record(ty)) => plan
                .field_type(ty, id as usize)
                .and_then(|t| payload(plan, t)),
            Some(StyleType::Absent) => Some(StyleType::Absent),
            _ => None,
        };
        field
    }

    pub(super) fn style_input(&mut self, plan: &Plan, scope: &Scope, op: &Instruction) {
        use Opcode as O;
        let id = op.args[0] as usize;
        self.style_type = match op.op {
            O::LoadResource => payload(plan, plan.resources[id].ty),
            O::LoadSlot => payload(plan, plan.slots[id].ty),
            O::LoadDerive => payload(plan, plan.derives[id].ty),
            O::Record => Some(StyleType::Record(TypesId(id as u32))),
            O::LoadItem | O::LoadBound => subject_type(plan, scope, op.args[0]),
            O::Number
            | O::LoadIndex
            | O::CallFn
            | O::Add
            | O::Sub
            | O::Mul
            | O::Div
            | O::Rem
            | O::Neg => Some(StyleType::Number),
            O::Str | O::Concat => Some(StyleType::Text),
            O::Call if id == Stdlib::Stack as usize || id == Stdlib::Top as usize => {
                plan.route_entry_type().map(StyleType::Record)
            }
            _ => return,
        };
    }
}

fn subject_type(plan: &Plan, scope: &Scope, depth: u64) -> Option<StyleType> {
    let region = scope.frame_region(depth)?;
    let cache = &plan.facts.styles.subjects;
    if let Some(ty) = cache.borrow().get(&region) {
        return *ty;
    }
    // Read the subject in its outer scope. Its helpers belong only to the
    // real emission, and repeated reads of an outer row share this probe.
    let mut probe = plan.unselected();
    probe.facts.styles.clone_from(&plan.facts.styles);
    probe.facts.derive_cache.set(plan.facts.derive_cache.get());
    let mut outer = scope.clone().probe();
    outer.shift += depth as u32 + 1;
    outer.range_reads = None;
    let code = plan.region(region).subject;
    let ty = lower_checked(&probe, code, &outer, None, &mut false, None)
        .ok()
        .and_then(|v| v.selected_type());
    cache.borrow_mut().insert(region, ty);
    ty
}

pub(super) fn concat_choices(left: &Entry, right: &Entry, scope: &Scope) -> Checked<Option<Entry>> {
    fn join<'a>(
        left: &'a Entry,
        right: &'a Entry,
        path: &mut BTreeMap<&'a str, bool>,
        scope: &Scope,
    ) -> Checked<Option<Entry>> {
        let selected = |mut entry: &'a Entry| {
            while let Some((condition, yes, no)) = entry.choice.as_deref() {
                entry = match path.get(condition.key()) {
                    Some(true) => yes,
                    Some(false) => no,
                    None => break,
                };
            }
            entry
        };
        let (left, right) = (selected(left), selected(right));
        let choice = left.choice.as_deref().or(right.choice.as_deref());
        if let Some((condition, ..)) = choice {
            let mut branch = |taken| {
                if condition.taken.is_some_and(|known| known != taken) {
                    return Ok(Some(Entry::default()));
                }
                path.insert(condition.key(), taken);
                let joined = join(left, right, path, scope);
                path.remove(condition.key());
                joined
            };
            let Some(yes) = branch(true)? else {
                return Ok(None);
            };
            let Some(no) = branch(false)? else {
                return Ok(None);
            };
            // Two small templates can produce a large cross product in a single opcode.
            scope.spend(condition.printed_len() + yes.js.len() + no.js.len())?;
            let mut result = entry(condition.select(&yes.js, &no.js), true);
            result.choice = Some(std::rc::Rc::new((condition.clone(), yes, no)));
            Ok(Some(result))
        } else {
            let (Some(left), Some(right)) = (
                left.value.as_ref().and_then(Value::as_str),
                right.value.as_ref().and_then(Value::as_str),
            ) else {
                return Ok(None);
            };
            scope.spend(left.len() + right.len())?;
            Ok(known(Value::str(&format!("{left}{right}"))))
        }
    }
    join(left, right, &mut BTreeMap::new(), scope)
}

/// Preserve the literal parts of interpolations. Only numeric holes may reach CSS.
#[derive(Clone)]
pub(super) struct Template {
    shape: String,
    slots: Vec<String>,
    untyped: bool,
}

impl Template {
    pub(super) fn slot(arg: Entry) -> Entry {
        let mut value = entry(format!("String({})", arg.js), true);
        value.style_type = Some(StyleType::Text);
        if arg.style_type != Some(StyleType::Text) {
            value.template = Some(Box::new(Self {
                shape: "#".into(),
                slots: vec![arg.js],
                untyped: arg.style_type.is_none(),
            }));
        }
        value
    }

    pub(super) fn join(left: &Entry, right: &Entry) -> Option<Box<Self>> {
        let part = |e: &Entry| {
            if let Some(template) = &e.template {
                return Some(template.clone());
            }
            let text = e.value.as_ref()?.as_str()?;
            (!text.contains('#')).then(|| {
                Box::new(Self {
                    shape: text.into(),
                    slots: vec![],
                    untyped: false,
                })
            })
        };
        let mut result = part(left)?;
        let next = part(right)?;
        result.shape.push_str(&next.shape);
        result.slots.extend(next.slots);
        result.untyped |= next.untyped;
        Some(result)
    }

    fn percent_share(&self) -> Option<(u32, &str)> {
        let n = self
            .shape
            .strip_prefix("calc(")?
            .strip_suffix("% / #)")?
            .parse()
            .ok()?;
        Some((n, &self.slots[0]))
    }

    fn whole_slots(&self, math: bool) -> bool {
        // A digit or decimal point joined to the probe could make a
        // different number or invalid CSS when the slot becomes fractional.
        self.shape.match_indices('#').all(|(at, _)| {
            let before = &self.shape[..at];
            let start = before.strip_suffix(['+', '-']).unwrap_or(before);
            let after = &self.shape[at + 1..];
            (start.is_empty() || start.ends_with(['(', ',', ' ', ']', '*', '/']))
                && (after.starts_with("px")
                    || math && after.starts_with(['%', ' ', ')', ',', '*', '/']))
        })
    }

    // Checking the slots separately cannot rule out zero in a computed divisor.
    fn direct_divisors(&self) -> bool {
        self.shape.split('/').skip(1).all(|rhs| {
            let divisor = rhs.trim_start().split([' ', '*', ')', ',']).next().unwrap();
            matches!(divisor, "#" | "+#" | "-#")
                || divisor
                    .parse::<f64>()
                    .is_ok_and(|n| n.is_finite() && n != 0.0)
        })
    }
}

fn checked_in(plan: &Plan, value: &Entry, js: &str, prop: &str, domain: &str) -> String {
    let failure =
        if value.style_type.is_none() || value.template.as_ref().is_some_and(|t| t.untyped) {
            super::Helper::InvalidLength.require(plan);
            format!("$invalidLength('{prop}');")
        } else {
            format!("throw Error('Invalid {prop}');")
        };
    format!("((v)=>{{if(!Number.isFinite(v){domain}){failure}return v}})({js})")
}

fn numeric_css(
    plan: &Plan,
    id: exact_kernel_style::StyleId,
    value: &Entry,
    length: bool,
    map: &mut impl FnMut(&Value) -> Checked<String>,
) -> Checked<String> {
    use exact_kernel_style::StyleId::*;
    let prop = crate::projection::styles::css_name(id);
    let checked =
        |js: &str, signed| checked_in(plan, value, js, prop, if signed { "" } else { "||v<0" });
    let mut css = format!("'{prop}:'");
    let length_template = value
        .template
        .as_deref()
        .filter(|_| length || id == LineHeight);
    if id == LineHeight && length_template.is_some_and(|t| t.shape != "#px") {
        return Err("line-height needs a number or one numeric slot followed by px".into());
    }
    if let Some((n, slot)) = length_template.and_then(Template::percent_share) {
        map(&Value::str("1%"))?;
        let divisor = checked(slot, false);
        let percent = checked(&format!("{n}/({divisor})"), false);
        return Ok(format!("({css}+{percent}+'%;')"));
    }
    let math = length_template.is_some_and(|t| {
        ["min(", "max(", "clamp(", "calc("]
            .iter()
            .any(|prefix| t.shape.starts_with(prefix))
    });
    let signed = matches!(id, Translate | TransformOrigin);
    let grid = matches!(id, GridTemplateColumns | GridTemplateRows);
    if math || signed || grid || id == AspectRatio && value.template.is_some() {
        let error = || format!("{prop} needs numeric slots in a fixed template");
        let template = value.template.as_ref().ok_or_else(error)?;
        let valid = |number: &str| {
            if number == "#" {
                return true;
            }
            let mut input = cssparser::ParserInput::new(number);
            let mut parser = cssparser::Parser::new(&mut input);
            let Ok(cssparser::Token::Number { value, .. }) =
                parser.next_including_whitespace_and_comments()
            else {
                return false;
            };
            value.is_finite()
                && (signed || *value >= 0.0)
                && parser.position().byte_index() == number.len()
        };
        let px = |part: &str| part.strip_suffix("px").is_some_and(valid);
        let shape = template.shape.as_str();
        let parts = shape.split_ascii_whitespace().collect::<Vec<_>>();
        let accepted = match id {
            Translate | TransformOrigin => {
                (1..=2).contains(&parts.len()) && parts.iter().all(|s| px(s))
            }
            AspectRatio => match shape.split_once('/') {
                Some((width, height)) => valid(width.trim_ascii()) && valid(height.trim_ascii()),
                None => valid(shape.trim_ascii()),
            },
            _ => {
                (1..=16).contains(&parts.len())
                    && parts
                        .iter()
                        .all(|s| px(s) || s.strip_suffix("fr").is_some_and(valid))
            }
        };
        if !accepted {
            if !(math || grid)
                || template.slots.is_empty()
                || !template.whole_slots(math)
                || shape.contains("/*")
                || !shape.bytes().all(|b| {
                    b.is_ascii_alphanumeric()
                        || b" #,%.[]()+-".contains(&b)
                        || math && b"*/".contains(&b)
                })
            {
                return Err(error());
            }
            if !template.direct_divisors() {
                return Err(format!(
                    "{prop} needs a nonzero number or a single numeric slot as each divisor"
                ));
            }
            map(&Value::str(&shape.replace('#', "100")))?;
        }
        let shape = if math {
            crate::projection::styles::length_template(shape).ok_or_else(error)?
        } else {
            shape.into()
        };
        let mut parts = shape.split('#');
        for (slot, prefix) in template.slots.iter().zip(&mut parts) {
            let before = prefix.strip_suffix(['+', '-']).unwrap_or(prefix);
            let number = if math && before.trim_end().ends_with('/') {
                checked_in(plan, value, slot, prop, "||v<=0")
            } else {
                checked(slot, signed)
            };
            css.push_str(&format!("+{}+{number}", crate::resource::quote(prefix)));
        }
        let tail = crate::resource::quote(parts.next().unwrap());
        Ok(format!("({css}+{tail}+';')"))
    } else {
        let signed = matches!(
            id,
            Left | Right | Top | Bottom | Scale | Order | Rotate | X | Y | Cx | Cy
        ) || crate::bindings::styles::margin(id);
        let (number, unit) = match (id, length_template) {
            (_, Some(template)) => {
                let unit = match template.shape.strip_prefix('#') {
                    Some("px") => "px",
                    // The row checks one probe in the unit, as for a literal: a percent
                    // alternative on the document root selects its viewport basis.
                    Some(unit)
                        if ["%", "em", "rem"].contains(&unit)
                            || exact_kernel_style::ViewportUnit::ALL
                                .iter()
                                .any(|u| u.name() == unit) =>
                    {
                        map(&Value::str(&format!("1{unit}")))?;
                        unit
                    }
                    _ => {
                        return Err(format!(
                            "{prop} needs a number or a numeric slot followed by px, %, em, rem or a viewport unit"
                        ))
                    }
                };
                (template.slots[0].as_str(), unit)
            }
            (FlexGrow | FlexShrink | Scale | Order | LineHeight | AspectRatio, _) => {
                (value.js.as_str(), "")
            }
            (Rotate, _) => (value.js.as_str(), "deg"),
            _ => (value.js.as_str(), "px"),
        };
        Ok(format!("({css}+{}+'{unit};')", checked(number, signed)))
    }
}

// Subject probes need only the derives they reach. Mark a cycle nonconstant.
fn is_const_derive(plan: &Plan, id: usize) -> bool {
    let facts = plan
        .facts
        .styles
        .const_derives
        .get_or_init(|| vec![Default::default(); plan.derives.len()]);
    let Some(fact) = facts.get(id) else {
        return false;
    };
    if let Some(known) = fact.get() {
        return known;
    }
    fact.set(Some(false));
    let d = &plan.derives[id];
    let is_const = d.owner.is_none()
        && instructions(plan.code(d.body)).all(|op| {
            let Ok(inst) = op else { return false };
            match inst.op {
                Opcode::LoadSlot
                | Opcode::LoadItem
                | Opcode::LoadIndex
                | Opcode::LoadBound
                | Opcode::LoadParam
                | Opcode::Command
                | Opcode::NativeProps => false,
                Opcode::Call => inst.args[0] as u32 != exact_plan::Stdlib::PerformanceNow as u32,
                Opcode::LoadDerive => is_const_derive(plan, inst.args[0] as usize),
                op => !crate::active::reads_request_state(op),
            }
        });
    fact.set(Some(is_const));
    is_const
}

/// Read a derive's evidence without inlining its JavaScript.
pub(super) fn unfold(
    plan: &Plan,
    value: &mut Entry,
    scope: &Scope,
    traps: &mut bool,
) -> Checked<()> {
    if let Some((id, owner)) = value.lazy_derive {
        let scope = scope.owner(plan, owner)?;
        let body = plan.derives[id as usize].body;
        let mut expanded = lower_checked(plan, body, &scope, None, traps, None)?;
        expanded.js = std::mem::take(&mut value.js);
        expanded
            .condition_key
            .get_or_insert_with(|| expanded.js.clone());
        expanded.option = value.option;
        *value = expanded;
    }
    Ok(())
}

/// Evaluate `expr::finite()` with on-demand lazy derive unfolding for value leaves
/// while keeping branch conditions as short `dN(...)` calls.
pub(super) fn finite_lower(
    plan: &Plan,
    code: Code,
    scope: &Scope,
    map: &mut impl FnMut(&Value) -> Checked<String>,
) -> Checked<(String, bool)> {
    if scope.string_choices {
        if let Some(value) = crate::bindings::fixed_value(plan, code) {
            return Ok((map(&value)?, false));
        }
    }
    struct VisitCx<'a, 'p> {
        plan: &'a Plan<'p>,
        scope: &'a Scope,
        traps: &'a mut bool,
        unfolded_cache: HashMap<(u32, u32), Entry>,
    }

    fn visit<'a>(
        value: &Entry,
        dimension: bool,
        path: &mut BTreeMap<String, bool>,
        cx: &mut VisitCx<'_, '_>,
        map: &mut impl FnMut(&Value) -> Checked<String>,
    ) -> Checked<String> {
        let numeric = value.style_type != Some(StyleType::Text) || value.template.is_some();
        if let Some((condition, yes, no)) = value.choice.as_deref() {
            let cond_key = condition.key();
            if let Some(taken) = condition.taken {
                let chosen = visit(if taken { yes } else { no }, dimension, path, cx, map)?;
                cx.scope.spend(condition.printed_len() + chosen.len())?;
                return Ok(condition.select(&chosen, &chosen));
            }
            if dimension {
                if let Some(&test) = path.get(cond_key) {
                    return visit(if test { yes } else { no }, dimension, path, cx, map);
                }
                path.insert(cond_key.into(), true);
            }
            let yes = visit(yes, dimension, path, cx, map)?;
            if dimension {
                path.insert(cond_key.into(), false);
            }
            let no = visit(no, dimension, path, cx, map)?;
            if dimension {
                path.remove(cond_key);
            }
            // A cached derive can still double the result at each join.
            cx.scope
                .spend(condition.printed_len() + yes.len() + no.len())?;
            Ok(condition.select(&yes, &no))
        } else if let Some(value) = &value.value {
            map(value)
        } else if let Some((id, owner)) = value.lazy_derive {
            let owner_scope = cx.scope.owner(cx.plan, owner)?;
            let cache_key = (id, owner_scope.shift());
            let unfolded = if let Some(cached) = cx.unfolded_cache.get(&cache_key) {
                cached.clone()
            } else {
                let d = &cx.plan.derives[id as usize];
                let mut u = lower_checked(cx.plan, d.body, &owner_scope, None, cx.traps, None)?;
                u.option = value.option;
                cx.unfolded_cache.insert(cache_key, u.clone());
                u
            };
            visit(&unfolded, dimension, path, cx, map)
        } else if let Some(slot) = value.slot.filter(|_| cx.scope.validate_only) {
            // No CSS is emitted, so a mutable slot needs only a check of its possible strings.
            let names = crate::option_color::literals(cx.plan, slot)
                .ok_or("choose between literal strings for this style")?;
            for &name in names.iter() {
                map(&Value::str(cx.plan.str(name)))?;
            }
            Ok(String::new())
        } else if let Some(id) = cx.scope.svg_length.filter(|_| numeric) {
            use exact_kernel_style::StyleId::{X, Y};
            *cx.traps = true;
            Ok(checked_in(
                cx.plan,
                value,
                &value.js,
                crate::projection::styles::css_name(id),
                if matches!(id, X | Y) { "" } else { "||v<0" },
            ))
        } else if let Some(id) = cx.scope.numeric_style.filter(|_| numeric) {
            *cx.traps = true;
            numeric_css(cx.plan, id, value, dimension, map)
        } else if let Some((id, reset)) = &cx.scope.swatch {
            *cx.traps = true;
            let name = crate::projection::styles::css_name(*id);
            let mut tokens = String::new();
            if let Some(slot) = value.slot.filter(|_| !cx.plan.theme.is_empty()) {
                for token in crate::option_color::tokens(cx.plan, slot) {
                    let css = map(&Value::str(token))?;
                    let key = crate::resource::quote(token);
                    tokens.push_str(&format!("if(v==={key})return {css};"));
                }
            }
            Ok(format!(
                "((v)=>{{{tokens}if(typeof v!=='string'||!/^#[0-9a-fA-F]{{6}}$/.test(v))throw Error('Expected #RRGGBB');return '{name}:'+v+';{reset}'}})({})",
                value.js
            ))
        } else {
            Err("value needs finite constant alternatives; replace the unbounded result with literal arms".into())
        }
    }

    let mut scope = scope.clone().probe();
    #[cfg(test)]
    let use_lazy = !plan.facts.inline_finite_conditions_seed.get();
    #[cfg(not(test))]
    let use_lazy = true;
    scope.lazy_conditions = use_lazy;
    let mut traps = false;
    let value = lower_checked(plan, code, &scope, None, &mut traps, None)?;
    let mut cx = VisitCx {
        plan,
        scope: &scope,
        traps: &mut traps,
        unfolded_cache: HashMap::new(),
    };
    if scope.string_choices {
        let mut checked = BTreeMap::<String, String>::new();
        let js = visit(&value, true, &mut BTreeMap::new(), &mut cx, &mut |value| {
            let Some(text) = value.as_str() else {
                return map(value);
            };
            if let Some(css) = checked.get(text) {
                return Ok(css.clone());
            }
            let css = map(value)?;
            checked.insert(text.into(), css.clone());
            Ok(css)
        })?;
        Ok((js, traps))
    } else {
        let js = visit(&value, false, &mut BTreeMap::new(), &mut cx, map)?;
        Ok((js, traps))
    }
}

/// Helper for `LoadDerive` under `scope.lazy_conditions`: returns a lazy `Entry` that calls
/// `dN(...)` without recursing into `d.body` when the derive is not required to be eagerly
/// unfolded as a compile-time constant.
pub(super) fn lazy_derive_entry(
    plan: &Plan,
    id: u32,
    scope: &Scope,
    traps: &mut bool,
    option: bool,
) -> Checked<Option<Entry>> {
    if !scope.lazy_conditions
        || !plan.facts.derive_cache.get()
        || scope.component_def.is_some()
        || capture_thunk(plan, &plan.derives[id as usize])
    {
        return Ok(None);
    }
    if (scope.string_choices || scope.finite_items) && is_const_derive(plan, id as usize) {
        return Ok(None);
    }
    let d = &plan.derives[id as usize];
    // A direct Boolean alias retains the condition identity of its source.
    // Expanding an alias follows one edge, even when the source is a cached derive.
    if scope.string_choices
        && plan.type_(d.ty).kind == TypeKind::Bool
        && matches!(
            crate::bindings::stops::direct_read(plan, d.body),
            Some((Opcode::LoadSlot | Opcode::LoadDerive, _))
        )
    {
        return Ok(None);
    }
    let js = crate::derive::call(plan, id, scope)?;
    *traps |= crate::derive::read_may_refuse(plan, id)
        || (crate::active::numeric(plan, d.ty) && crate::resource::guarded(plan, None));
    Ok(Some(Entry {
        condition_key: scope.string_choices.then(|| js.clone()),
        option,
        lazy_derive: Some((id, d.owner)),
        ..super::entry(js, false)
    }))
}
