use crate::sites::{node_bindings, BindingKey};
use alloc::vec::Vec;
use exact_plan::{bytecode::Instruction, BindingsRow, Code, Opcode, Plan, Stdlib, StrId, TypesId};

#[derive(Default)]
pub(crate) struct Scan {
    #[cfg(test)]
    pub instructions: usize,
}

pub(crate) fn any_instruction(plan: &Plan, mut pred: impl FnMut(Instruction) -> bool) -> bool {
    let mut hit = false;
    plan.each_code(&mut |code| {
        if !hit {
            hit = Scan::instructions(&plan.code_at(code)).any(&mut pred);
        }
    });
    hit
}

// Contract inlines ordinary action calls. Inspect the resulting body once at
// admission or mount, never while delivering a key.
pub(crate) fn action_command(
    plan: &exact_plan::Plan,
    id: exact_plan::ActionsId,
    matches: impl Fn(&str, u64) -> bool,
) -> bool {
    Scan::instructions(&plan.read_code_at(plan.action(id).body).0).any(|ins| {
        ins.op == Opcode::Command && matches(plan.str(StrId(ins.args[0] as u32)), ins.args[1])
    })
}

#[path = "code_wheel.rs"]
mod wheel;
pub(crate) use wheel::conditional_wheel_veto;
pub use wheel::wheel_consumption;

pub(crate) fn non_key_stop(plan: &exact_plan::Plan) -> bool {
    use exact_plan::EventKind::{Key, Keycapture};
    plan.handlers.iter().any(|h| {
        !matches!(h.event, Key | Keycapture)
            && action_command(plan, h.action, |name, _| name == "stopPropagation")
    })
}

/// A scalar shortcut owns the key unless its action controls event handling.
/// A detailed handler can pass an unhandled key to its parent.
#[cfg(any(exact_host_appkit, exact_key_routes))]
pub fn bubbling_keys(
    plan: &exact_plan::Plan,
) -> alloc::collections::BTreeSet<exact_plan::ActionsId> {
    plan.handlers
        .iter()
        .filter(|h| h.event == exact_plan::EventKind::Key)
        .filter(|h| {
            let params = plan.action(h.action).params;
            params.len > h.args.len + 1
                || action_command(plan, h.action, |name, _| {
                    matches!(name, "stopPropagation" | "preventDefault")
                })
        })
        .map(|h| h.action)
        .collect()
}

/// Distinct action bodies that native hosts can invoke. Contract inlines calls
/// between actions. Component action arguments retain their target row.
pub fn native_action_entries(
    plan: &exact_plan::Plan,
) -> impl Iterator<Item = exact_plan::ActionsId> + '_ {
    let mut seen = alloc::collections::BTreeSet::new();
    plan.handlers
        .iter()
        .map(|h| h.action)
        .chain(plan.component_use_actions.iter().map(|a| a.target))
        .chain(plan.module_events.iter().map(|e| e.action))
        .chain(plan.timers.iter().map(|t| t.action))
        .chain(plan.tools.iter().map(|t| t.action))
        .chain(plan.sequences.iter().filter_map(|s| s.ended))
        .chain(plan.mutations.iter().filter_map(|m| m.then))
        .chain(plan.mutation_failures.iter().map(|m| m.action))
        .filter(move |action| seen.insert(*action))
}

pub(super) fn text_export(name: &str, n: u64) -> bool {
    name == "saveFile" && n == 4
}

fn has_save_file(plan: &Plan) -> bool {
    plan.strings.iter().any(|s| s == "saveFile") && plan.module_named("saveFile").is_none()
}

/// Only a callable text overload needs a native save panel.
pub fn text_export_required(plan: &Plan) -> bool {
    has_save_file(plan)
        && native_action_entries(plan).any(|action| action_command(plan, action, text_export))
}

/// The archive must also recognize an unused declaration when it checks the bundled plan.
#[cfg(not(exact_core_no_std))]
pub fn declares_text_export(plan: &Plan) -> bool {
    has_save_file(plan) && crate::any_command(plan, text_export)
}

/// The native writer implements only the SDK's unit effect taking { text: string }.
pub fn clipboard_module(plan: &exact_plan::Plan, row: &exact_plan::ModulesRow) -> bool {
    use exact_plan::TypeKind;
    if !row.send
        || row.live
        || plan.str(row.package) != crate::clipboard_identity::PACKAGE_ID
        || plan.str(row.extension) != "clipboard"
        || plan.str(row.declared) != crate::clipboard_identity::WRITE_TEXT
        || !plan.str(row.request).starts_with("schema:core:")
    {
        return false;
    }
    let source = &plan.sources[row.source.0 as usize];
    if source.params.len != 1 || plan.type_(source.ty).kind != TypeKind::Unit {
        return false;
    }
    let param = plan.type_(plan.source_params[source.params.start as usize].ty);
    if param.kind != TypeKind::Record || param.fields.len != 1 {
        return false;
    }
    let field = plan.field(exact_plan::FieldsId(param.fields.start));
    plan.str(field.name) == "text" && plan.type_(field.ty).kind == TypeKind::String
}

/// Resolve the operation by its declaration, including an imported alias.
pub fn clipboard_command(plan: &exact_plan::Plan, name: &str) -> bool {
    clipboard_command_for::<true>(plan, name)
}

fn clipboard_command_for<const PACKAGES: bool>(plan: &exact_plan::Plan, name: &str) -> bool {
    match plan.module_named(name) {
        Some(row) => PACKAGES && clipboard_module(plan, row),
        None => name == "copyText",
    }
}

/// Whether a clipboard write can be committed by this product.
pub fn clipboard_writer_required(plan: &exact_plan::Plan) -> bool {
    clipboard_required_for::<true>(plan)
}

fn clipboard_required_for<const PACKAGES: bool>(plan: &exact_plan::Plan) -> bool {
    if plan.modules.is_empty() && !plan.strings.iter().any(|s| s == "copyText") {
        return false;
    }
    native_action_entries(plan).any(|action| {
        action_command(plan, action, |name, _| {
            clipboard_command_for::<PACKAGES>(plan, name)
        })
    })
}

pub enum ClipboardSite<'a> {
    Module(&'a exact_plan::ModulesRow),
    Command(&'a str),
}

/// An unused action can declare a write without granting the host a writer.
pub fn admit_clipboard<const PACKAGES: bool>(
    plan: &exact_plan::Plan,
    site: ClipboardSite<'_>,
    linked: bool,
    required: &mut Option<bool>,
) -> bool {
    let recognized = match site {
        ClipboardSite::Module(row) => PACKAGES && clipboard_module(plan, row),
        ClipboardSite::Command(name) => clipboard_command_for::<PACKAGES>(plan, name),
    };
    recognized
        && (linked || !*required.get_or_insert_with(|| clipboard_required_for::<PACKAGES>(plan)))
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Value {
    Bool(bool),
    Number(f64),
    Str(StrId),
}

#[derive(Debug)]
pub(crate) enum ExpressionError {
    Opcode(Opcode),
    Shape,
}

impl Scan {
    // A scalar push and Return have fixed wire layouts. Match them directly
    // instead of stepping through `Reader` and `Opcode::operands`.
    #[inline]
    pub fn scalar(bytes: &[u8]) -> Option<Value> {
        let [op, rest @ .., ret] = bytes else {
            return None;
        };
        if *ret != Opcode::Return as u8 {
            return None;
        }
        match (*op, rest) {
            (op, &[b]) if op == Opcode::Bool as u8 => Some(Value::Bool(b != 0)),
            (op, &[a, b, c, d]) if op == Opcode::Str as u8 => {
                Some(Value::Str(StrId(u32::from_le_bytes([a, b, c, d]))))
            }
            (op, &[a, b, c, d, e, f, g, h]) if op == Opcode::Number as u8 => {
                Some(Value::Number(f64::from_le_bytes([a, b, c, d, e, f, g, h])))
            }
            _ => None,
        }
    }

    pub(crate) fn instructions(bytes: &[u8]) -> impl Iterator<Item = Instruction> + '_ {
        // Called only on a row range accepted by Plan::validate.
        exact_plan::bytecode::instructions(bytes).map(|step| step.expect("validated instruction"))
    }

    pub fn walk(&mut self, bytes: &[u8], mut f: impl FnMut(Instruction)) {
        for i in Self::instructions(bytes) {
            #[cfg(test)]
            {
                self.instructions += 1;
            }
            f(i);
        }
    }

    pub fn literal(&mut self, bytes: &[u8]) -> Result<Value, ExpressionError> {
        let (mut count, mut value, mut returned) = (0, None, false);
        let mut error = ExpressionError::Shape;
        self.walk(bytes, |i| {
            count += 1;
            returned = i.op == Opcode::Return;
            match i.op {
                Opcode::Bool => value = Some(Value::Bool(i.args[0] != 0)),
                Opcode::Str => value = Some(Value::Str(StrId(i.args[0] as u32))),
                Opcode::Number => value = Some(Value::Number(i.number)),
                Opcode::Return => {}
                op => error = ExpressionError::Opcode(op),
            }
        });
        value.filter(|_| count == 2 && returned).ok_or(error)
    }
}

/// Rank settled roots once. A successor only enters the queue after every
/// referenced derive has had a chance to propagate its changed value. The same
/// scan identifies families whose join can wait for a derive or resource.
pub(super) fn derive_order<const DATA: bool, const SELECT: u32>(
    p: &exact_plan::Plan,
    track_joins: bool,
) -> Result<(Vec<usize>, Vec<usize>), &'static str> {
    settlement_order::<DATA, SELECT>(p, track_joins, |_| false)
}

fn settlement_order<const DATA: bool, const SELECT: u32>(
    p: &exact_plan::Plan,
    track_joins: bool,
    deferred: impl Fn(usize) -> bool,
) -> Result<(Vec<usize>, Vec<usize>), &'static str> {
    let n = p.derives.len();
    let resources = if DATA { p.resources.len() } else { 0 };
    let mut order = exact_core::demand::bindings::DependencyOrder::new(n + resources);
    let mut dependencies = |i, body| {
        let mut reads_producer = false;
        Scan::default().walk(&p.code_at(body), |s| {
            let source = match s.op {
                Opcode::LoadDerive => s.args[0] as usize,
                Opcode::LoadResource
                | Opcode::CurrentResource
                | Opcode::FailedResource
                | Opcode::FailureResource
                    if DATA && deferred(s.args[0] as usize) =>
                {
                    return
                }
                op if DATA && exact_core_eval::reads_resource(op) => n + s.args[0] as usize,
                _ => return,
            };
            order.reads(i, source);
            reads_producer = true;
        });
        reads_producer
    };
    for (i, row) in p.derives.iter().enumerate() {
        dependencies(i, row.body);
    }
    let mut dependent_joins = Vec::new();
    if DATA {
        for (i, row) in p.resources.iter().enumerate() {
            for id in row.gate.iter().chain(row.args.iter()) {
                dependencies(n + i, p.arg(id).expr);
            }
            if SELECT & crate::PAGINATED != 0 {
                if let Some(pages) = p.pagination(exact_plan::ResourcesId(i as u32)) {
                    dependencies(n + i, pages.query_key_expr);
                    dependencies(n + i, pages.next_expr);
                }
            }
            let mut dependent = false;
            for id in row.each.iter() {
                dependent |= dependencies(n + i, p.arg(id).expr);
            }
            if track_joins && dependent {
                dependent_joins.push(i);
            }
        }
    }
    Ok((order.finish().ok_or("derives.cycle")?, dependent_joins))
}

/// Rank derives followed by resources in one index space. The host may
/// exclude prior replies from ordinary sources released only after commit.
/// Pending state, pages, and joins still participate in cycle detection.
pub fn deferred_evaluation_order(
    plan: &exact_plan::Plan,
    deferred: impl Fn(usize) -> bool,
) -> Result<Vec<usize>, &'static str> {
    let (order, _) = settlement_order::<true, { crate::PAGINATED }>(plan, false, |i| {
        plan.resources[i].each.is_empty()
            && plan.pagination(exact_plan::ResourcesId(i as u32)).is_none()
            && deferred(i)
    })?;
    Ok(order)
}

/// Derive indices in settlement order, including dependencies through resources.
pub fn derive_evaluation_order(plan: &exact_plan::Plan) -> Result<Vec<usize>, &'static str> {
    if plan.derives.len() < 2 {
        return Ok((0..plan.derives.len()).collect());
    }
    let (mut order, _) = derive_order::<true, { crate::PAGINATED }>(plan, false)?;
    order.retain(|&i| i < plan.derives.len());
    Ok(order)
}

/// Resource indices in the order used to settle a validated plan. Hosts can
/// evaluate gates in this order while releasing work in declaration order.
pub fn resource_evaluation_order(plan: &exact_plan::Plan) -> Result<Vec<usize>, &'static str> {
    let (order, _) = derive_order::<true, { crate::PAGINATED }>(plan, false)?;
    Ok(order
        .into_iter()
        .filter_map(|index| index.checked_sub(plan.derives.len()))
        .collect())
}

const MAX_CHOICE_DEPTH: usize = 32;

mod domain {
    use super::{node_bindings, BindingKey, Scan};
    use crate::{direct, vocab::StyleId};
    use alloc::collections::BTreeSet;
    use alloc::vec::Vec;
    use exact_plan::{BindingsRow, Code, Opcode, Plan, SlotsId, Value};
    pub(super) fn literal(p: &Plan, op: Opcode, arg: u64) -> Option<Value> {
        match op {
            Opcode::Number => Some(Value::Number(f64::from_bits(arg))),
            Opcode::None => Some(Value::Option(None)),
            Opcode::Str => Some(Value::str(p.str(exact_plan::StrId(arg as u32)))),
            _ => None,
        }
    }

    type Step = (u64, Opcode, u64);

    pub(super) fn decode(code: &[u8]) -> Option<(Vec<Step>, u64)> {
        let mut r = exact_plan::bytes::Reader::new(code);
        let mut steps = Vec::new();
        while !r.is_empty() {
            let pc = r.position() as u64;
            let (op, args) = exact_core_eval::instruction(&mut r).ok()?;
            steps.push((pc, op, args[0]));
        }
        let (ret, op, _) = steps.pop()?;
        (op == Opcode::Return).then_some((steps, ret))
    }

    mod keywords;

    pub(crate) fn scheme_match(p: &Plan, b: &BindingsRow) -> Option<Value> {
        if !b.is_style(StyleId::ColorScheme) {
            return None;
        }
        let (steps, ret) = decode(&p.code_at(value_expr(p, b)?))?;
        let (_, yes, no) = keywords::arms(&steps, ret)?;
        let word = match (yes, no) {
            ((_, Opcode::Str, id), (_, Opcode::None, _))
            | ((_, Opcode::None, _), (_, Opcode::Str, id)) => id,
            _ => return None,
        };
        literal(p, Opcode::Str, word)
    }

    fn display(b: &BindingsRow) -> bool {
        b.is_style(crate::vocab::StyleId::Display)
    }

    // Region arms use a separate table of baked alternatives.
    fn regional(p: &Plan, mut matches: impl FnMut(BindingsRow) -> bool) -> bool {
        !p.regions.is_empty()
            && p.nodes
                .iter()
                .filter(|n| n.arm.is_some())
                .any(|n| node_bindings(p, &n).any(&mut matches))
    }

    fn optional_display(p: &Plan, b: &BindingsRow, steps: &[Step], ret: u64) -> Option<[Value; 2]> {
        let ([(_, Opcode::LoadSlot, slot)], pair) = keywords::matched(p, steps, ret)? else {
            return None;
        };
        let row = p.slot(SlotsId(*slot as u32));
        let ty = p.type_(row.ty);
        (row.owner.is_none()
            && !row.late
            && ty.kind == exact_plan::TypeKind::Option
            && ty.elem.is_some()
            && !regional(p, |row| row == *b)
            && pair[0] != pair[1])
            .then_some(pair)
    }

    pub(crate) fn local_display_guard<const OPTIONAL: bool>(p: &Plan, b: &BindingsRow) -> bool {
        let Some((steps, ret)) = decode(&p.code_at(b.expr)) else {
            return false;
        };
        // A derive can hide a slot from this scan. Route enforcement writes a bool to its hold slot.
        steps.iter().all(|&(_, op, arg)| match op {
            Opcode::LoadSlot => {
                let id = SlotsId(arg as u32);
                let slot = p.slot(id);
                slot.owner.is_none() && !slot.late && p.route_hold_slot() != Some(id)
            }
            Opcode::LoadDerive => false,
            _ => true,
        }) && (OPTIONAL && optional_display(p, b, &steps, ret).is_some()
            || super::string_choice(p, b).is_some())
    }

    /// Select the option match only for a product whose display binding uses it.
    pub fn optional_displays(p: &Plan) -> u32 {
        if p.bindings.iter().any(|b| {
            display(&b)
                && decode(&p.code_at(b.expr))
                    .and_then(|(steps, ret)| optional_display(p, &b, &steps, ret))
                    .is_some()
        }) {
            crate::OPTIONAL_DISPLAY
        } else {
            0
        }
    }

    /// The open product reader accepts plain styles, numeric widths and RGB
    /// literals. The shorthand repeats its guard on all three components.
    pub fn plain_list_border(p: &Plan, style: Code, width: Code, ink: Code) -> bool {
        let style = border_choice(p, style, |v| matches!(v.as_str(), Some("solid" | "none")));
        let width = border_choice(
            p,
            width,
            |v| matches!(v, Value::Number(n) if *n == f64::from(*n as u16)),
        );
        let ink = border_choice(p, ink, |v| {
            v.as_str()
                .and_then(|s| s.strip_prefix('#'))
                .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        });
        width == ink && style.is_some_and(|guard| width.is_some_and(|w| w.is_empty() || w == guard))
    }

    // A literal has an empty guard. A direct choice returns its entire predicate
    // so the three comparisons include slot, item and threshold.
    fn border_choice(p: &Plan, expr: Code, accepts: fn(&Value) -> bool) -> Option<Vec<Step>> {
        use exact_plan::Stdlib;
        use Opcode::{Call, Gt, Jump, JumpIfFalse, LoadItem, LoadSlot, Number, Str};
        let (mut steps, ret) = decode(&p.code_at(expr))?;
        let valid = |(_, op, arg)| literal(p, op, arg).is_some_and(|v| accepts(&v));
        if let [one] = steps.as_slice() {
            return valid(*one).then(Vec::new);
        }
        let [guard @ .., (_, JumpIfFalse, target), yes, (_, Jump, end), no] = steps.as_slice()
        else {
            return None;
        };
        if *target != no.0 || *end != ret || !valid(*yes) || !valid(*no) {
            return None;
        }
        let [(_, LoadSlot, slot), test @ ..] = guard else {
            return None;
        };
        let direct = match test {
            [(_, Str | LoadItem, _), (_, Call, f)] => *f == Stdlib::Includes as u64,
            [(_, Call, f), (_, Number, _), (_, Gt, _)] => *f == Stdlib::Length as u64,
            _ => false,
        };
        let row = p.slots.get(*slot as usize)?;
        if !direct || row.owner.is_some() || p.type_(row.ty).kind != exact_plan::TypeKind::List {
            return None;
        }
        steps.truncate(guard.len());
        Some(steps)
    }

    /// Numeric literals that can reach the result, including both arms of a choice.
    /// A value read from mutable state or computed at runtime has no such bound.
    pub fn literal_numbers(p: &Plan, row: &BindingsRow) -> Option<Vec<f64>> {
        literal_values(p, row)?
            .into_iter()
            .map(|v| match v {
                Value::Number(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    /// The literals of any type that can reach the result.
    pub fn literal_values(p: &Plan, row: &BindingsRow) -> Option<Vec<Value>> {
        let (steps, ret) = decode(&p.code_at(row.expr))?;
        let mut values = Vec::new();
        branch::<0>(p, row, &steps, ret, &mut values, &mut BTreeSet::new(), 0)?;
        Some(values)
    }

    /// The literals that can be the result, whatever the conditions between them compute.
    /// A result of any other kind has no such list.
    pub fn result_literals(p: &Plan, result: exact_plan::Code) -> Option<Vec<Value>> {
        use Opcode::{DropLocal, Filter, Jump, JumpIfFalse, JumpIfNone, LoadDerive, Map, Return};
        let (mut values, mut seen) = (Vec::new(), BTreeSet::new());
        let mut codes = Vec::from([result]);
        while let Some(code) = codes.pop() {
            let (steps, ret) = decode(&p.code_at(code))?;
            // A place is reached from the step before it and from each jump to it.
            let mut ends = Vec::from([ret]);
            while let Some(end) = ends.pop() {
                let before = steps.partition_point(|step| step.0 < end);
                for (index, &(pc, op, arg)) in steps[..before].iter().enumerate() {
                    let last = index + 1 == before;
                    match op {
                        Return => return None,
                        Jump if arg == end => ends.push(pc),
                        JumpIfFalse | JumpIfNone | Filter | Map if arg == end => return None,
                        Jump => (),
                        DropLocal if last => ends.push(pc),
                        LoadDerive if last => {
                            if seen.insert(arg) {
                                codes.push(alternative_body(p, arg.try_into().ok()?)?);
                            }
                        }
                        _ if last => values.push(literal(p, op, arg)?),
                        _ => (),
                    }
                }
            }
        }
        Some(values)
    }

    pub(super) fn alternative_body(p: &Plan, id: u32) -> Option<exact_plan::Code> {
        let row = p.derives.get(id as usize)?;
        // The evaluator substitutes the caller's argument for a component prop.
        if row.unsettled && p.component_prop(id).is_some() {
            return None;
        }
        Some(row.body)
    }

    fn branch<const SELECT: u32>(
        p: &Plan,
        row: &BindingsRow,
        steps: &[Step],
        join: u64,
        values: &mut Vec<Value>,
        seen: &mut BTreeSet<(u64, usize)>,
        depth: usize,
    ) -> Option<()> {
        if depth == super::MAX_CHOICE_DEPTH {
            return None;
        }
        if const { crate::links::positions(SELECT) } && row.is_style(StyleId::PositionType) {
            if let [body @ .., (bind, Opcode::BindLocal, _), (_, Opcode::LoadLocal, 0), (_, Opcode::DropLocal, _)] =
                steps
            {
                if body.iter().any(|&(_, op, _)| op == Opcode::BindLocal) {
                    return None;
                }
                return branch::<SELECT>(p, row, body, *bind, values, seen, depth + 1);
            }
            if let [(_, Opcode::LoadSlot, slot)] = steps {
                let id = SlotsId(*slot as u32);
                return self::values::<SELECT>(p, row, Some(id), true, true, |v| {
                    values.push(v);
                    Some(())
                });
            }
            if let Some((_, pair)) = keywords::matched(p, steps, join) {
                values.extend(pair);
                return Some(());
            }
        }
        // Only discard cleanup shared by every arm. A jump can skip the
        // last arm's inlined helper and land after its local bindings end.
        let (mut steps, mut join) = (steps, join);
        if let [.., (_, Opcode::DropLocal, _)] = steps {
            let last_target = steps
                .iter()
                .filter_map(|&(_, op, target)| (op == Opcode::Jump).then_some(target))
                .max()
                .unwrap_or(0);
            while let [rest @ .., (pc, Opcode::DropLocal, _)] = steps {
                if *pc < last_target {
                    break;
                }
                steps = rest;
                join = *pc;
            }
        }
        if let [(_, Opcode::LoadDerive, derive_id)] = steps {
            // A shared arm adds its alternatives once. A longer path must still
            // respect the depth limit even if a shorter path reached it first.
            if !seen.insert((*derive_id, depth)) {
                return Some(());
            }
            let body = alternative_body(p, (*derive_id).try_into().ok()?)?;
            let (inner, ret) = decode(&p.code_at(body))?;
            return branch::<SELECT>(p, row, &inner, ret, values, seen, depth + 1);
        }
        let value = match steps {
            [(_, op, arg)] => Some(literal(p, *op, *arg)?),
            // An authored negative number in a branch lowers to a negated literal; the
            // negation flips the sign bit, so a negated zero stays distinct from zero.
            [(_, Opcode::Number, bits), (_, Opcode::Neg, _)] => {
                Some(Value::Number(-f64::from_bits(*bits)))
            }
            _ => None,
        };
        if let Some(value) = value {
            if !values.iter().any(|held| match (held, &value) {
                (Value::Number(a), Value::Number(b)) => a.to_bits() == b.to_bits(),
                _ => held == &value,
            }) {
                values.push(value);
            }
            return Some(());
        }
        // The first jump to this join ends the true arm. Short-circuit guards
        // and nested choices have earlier joins, regardless of each arm's length.
        let end = steps
            .iter()
            .position(|&(_, op, target)| op == Opcode::Jump && target == join)?;
        let (before, tail) = steps.split_at(end);
        let (&(skip, _, _), no) = tail.split_first()?;
        let start = no.first()?.0;
        let conditional = before
            .iter()
            .position(|&(_, op, target)| op == Opcode::JumpIfFalse && target == start)?;
        let (guard, tail) = before.split_at(conditional);
        let ((decision, _, other), yes) = tail.split_first()?;
        // A predicate may compute local values and branch within itself. Every branch
        // must finish at the final decision before either literal arm can be read.
        if guard.is_empty()
            || !guard.iter().all(|&(at, op, arg)| {
                let jump = matches!(
                    op,
                    Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone | Opcode::Filter
                );
                matches!(
                    op,
                    Opcode::LoadSlot
                        | Opcode::LoadDerive
                        | Opcode::PendingMutation
                        | Opcode::FailedMutation
                        | Opcode::LoadItem
                        | Opcode::LoadIndex
                        | Opcode::LoadBound
                        | Opcode::LoadParam
                ) || exact_core_eval::local_expression(op)
                    || exact_core_eval::ResourcePart::from_opcode(op).is_some()
                    || (jump
                        && at < arg
                        && arg <= *decision
                        && (arg == *decision || guard.binary_search_by_key(&arg, |s| s.0).is_ok()))
                    || (p.surface == "terminal"
                        && (jump || op == Opcode::Map)
                        && (arg <= *decision || arg == *other))
                    || (op == Opcode::Call
                        && row.kind == exact_plan::BindingKind::Prop
                        && crate::support::PROPERTY_GUARDS.contains(&(row.id, arg)))
                    || (const { SELECT & crate::GUARD_CALLS != 0 }
                        && super::guard_call(row, op, arg).is_some())
            })
        {
            return None;
        }
        if let [(_, Opcode::LoadSlot, slot)] = guard {
            if p.type_(p.slot(SlotsId(*slot as u32)).ty).kind != exact_plan::TypeKind::Bool {
                return None;
            }
        }
        branch::<SELECT>(p, row, yes, skip, values, seen, depth + 1)?;
        branch::<SELECT>(p, row, no, join, values, seen, depth + 1)
    }

    #[test]
    fn shared_derive_is_expanded_once_per_depth() {
        let p =
            contract::compile("component App:\n  derive label = \"a\"\n  view:\n    text label\n")
                .unwrap();
        let b = p.bindings.get(0).unwrap();
        let arm = [(0, Opcode::LoadDerive, 0)];
        let mut seen = BTreeSet::new();
        let mut visit = |depth| {
            let mut values = Vec::new();
            branch::<0>(&p, &b, &arm, 5, &mut values, &mut seen, depth)?;
            Some(values)
        };
        assert_eq!(visit(1).unwrap(), [Value::str("a")]);
        assert!(visit(1).unwrap().is_empty());
        assert!(visit(31).is_none());
    }

    fn host_supplied(p: &Plan, slot: SlotsId) -> bool {
        let row = p.slot(slot);
        row.persist
            || row.late
            || p.locale == Some(slot)
            || p.format == Some(slot)
            || p.mutations.iter().any(|m| m.slot == slot)
    }

    #[inline]
    pub(crate) fn value_expr(p: &Plan, b: &BindingsRow) -> Option<exact_plan::Code> {
        let mut expr = b.expr;
        for _ in 0..8 {
            let Some(derive_id) = direct(&p.code_at(expr), Opcode::LoadDerive) else {
                break;
            };
            expr = alternative_body(p, derive_id)?;
        }
        Some(expr)
    }

    pub(crate) fn values<const SELECT: u32>(
        p: &Plan,
        b: &BindingsRow,
        nested_slot: Option<SlotsId>,
        allow_identical_arms: bool,
        strict_slots: bool,
        mut add: impl FnMut(Value) -> Option<()>,
    ) -> Option<()> {
        let expr = value_expr(p, b)?;
        let slot = nested_slot.or_else(|| direct(&p.code_at(expr), Opcode::LoadSlot).map(SlotsId));
        let Some(slot) = slot else {
            let (steps, ret) = decode(&p.code_at(expr))?;
            if const { SELECT & crate::OPTIONAL_DISPLAY != 0 } && expr == b.expr && display(b) {
                if let Some(pair) = optional_display(p, b, &steps, ret) {
                    return pair.into_iter().try_for_each(add);
                }
            }
            let mut values = Vec::new();
            branch::<SELECT>(p, b, &steps, ret, &mut values, &mut BTreeSet::new(), 0)?;
            let repeated_policy = b.kind == exact_plan::BindingKind::Style
                && (b.id == StyleId::SafeArea as u16 && steps.len() > 1
                    || b.id == StyleId::Transition as u16);
            let single = allow_identical_arms
                || crate::paint::rotates(b)
                || b.is_style(StyleId::PressHaptic)
                || b.is_style(StyleId::Filter);
            if values.len() < 2 && !single && !repeated_policy {
                return None;
            }
            return values.into_iter().try_for_each(add);
        };
        // A persisted angle need not be one of the values written by an action.
        if crate::paint::rotates(b) {
            return None;
        }
        let row = p.slot(slot);
        if Some(slot) == p.router || row.owner.is_some() || (strict_slots && host_supplied(p, slot))
        {
            return None;
        }
        let initial = match Scan::scalar(&p.code_at(row.init))? {
            super::Value::Number(n) => (Opcode::Number, n.to_bits()),
            super::Value::Str(s) => (Opcode::Str, u64::from(s.0)),
            _ => return None,
        };
        add(literal(p, initial.0, initial.1)?)?;
        let mut literals = BTreeSet::new();
        let mut heights = b
            .is_style(StyleId::LineHeight)
            .then(|| super::heights::Writers::new(p, slot));
        let mut remaining = p.code_len();
        'writers: for action in p.actions.iter() {
            if let Some(writers) = &mut heights {
                if !writers.includes(&action) {
                    continue;
                }
                remaining = remaining.checked_sub(action.body.len as usize)?;
            } else if !action.writes.iter().any(|i| p.write(i).slot == slot) {
                continue;
            }
            let code = p.code_at(action.body);
            if const { crate::links::positions(SELECT) } && b.is_style(StyleId::PositionType) {
                keywords::stores(p, b, slot, &code, &mut add)?;
                continue;
            }
            let mut r = exact_plan::bytes::Reader::new(&code);
            let mut last = None;
            while !r.is_empty() {
                let (op, args) = exact_core_eval::instruction(&mut r).ok()?;
                if matches!(
                    op,
                    Opcode::Jump | Opcode::JumpIfFalse | Opcode::JumpIfNone | Opcode::Map
                ) {
                    if SELECT == u32::MAX && b.is_prop(crate::vocab::PropId::NavigationBar) {
                        keywords::stores(p, b, slot, &code, &mut add)?;
                        continue 'writers;
                    }
                    if const { SELECT & crate::DISPLAY_TOGGLE != 0 }
                        && op == Opcode::JumpIfFalse
                        && b.expr == expr
                        && display(b)
                    {
                        for value in display_toggle(p, slot, &code)? {
                            add(value)?;
                        }
                        continue 'writers;
                    }
                    return None;
                }
                if op == Opcode::StoreSlot && args[0] == u64::from(slot.0) {
                    let (op, arg) = last.take()?;
                    if heights.is_none()
                        || ((op, arg) != initial && literals.insert((op as u8, arg)))
                    {
                        add(literal(p, op, arg)?)?;
                    }
                }
                last = Some((op, args[0]));
            }
        }
        Some(())
    }

    /// Select the conditional store proof only where a display slot needs it.
    pub fn display_toggles(p: &Plan) -> u32 {
        if p.bindings.iter().any(|b| {
            display(&b)
                && direct(&p.code_at(b.expr), Opcode::LoadSlot).is_some()
                && super::closed_values(p, &b, |_| Some(())).is_none()
                && super::guarded_values::<{ crate::DISPLAY_TOGGLE }>(p, &b, |_| Some(())).is_some()
        }) {
            crate::DISPLAY_TOGGLE
        } else {
            0
        }
    }

    // Persisted or host-supplied state can start outside the authored choices.
    pub(crate) fn external_slot(p: &Plan, slot: SlotsId) -> bool {
        p.surface == "terminal" || host_supplied(p, slot)
    }

    fn display_toggle(p: &Plan, slot: SlotsId, code: &[u8]) -> Option<[Value; 2]> {
        use Opcode::{Eq, Jump, JumpIfFalse, LoadSlot, StoreSlot, Str};
        if external_slot(p, slot) || p.type_(p.slot(slot).ty).kind != exact_plan::TypeKind::String {
            return None;
        }
        if regional(p, |b| {
            display(&b) && direct(&p.code_at(b.expr), LoadSlot) == Some(slot.0)
        }) {
            return None;
        }
        let (steps, _) = decode(code)?;
        let [(_, LoadSlot, read), (_, Str, _), (_, Eq, _), (_, JumpIfFalse, other), ref arms @ ..] =
            steps[..]
        else {
            return None;
        };
        let [(_, Str, yes), (_, Jump, join), (otherwise, Str, no), (store, StoreSlot, write)] =
            *arms
        else {
            return None;
        };
        if read != u64::from(slot.0) || write != read || other != otherwise || join != store {
            return None;
        }
        Some([literal(p, Str, yes)?, literal(p, Str, no)?])
    }
}

pub use domain::{
    display_toggles, literal_numbers, literal_values, optional_displays, plain_list_border,
    result_literals,
};
pub(crate) use domain::{
    external_slot, local_display_guard, scheme_match, value_expr, values as binding_values,
};

pub(crate) use scalar::{boolean_choice, filter_choice};
#[cfg(not(exact_core_no_std))]
pub(crate) use scalar::{frame_kind, scalar_choice};

mod scalar;

// A component argument can replace the body of an at-read derive.
fn settled_expr(p: &Plan, b: &BindingsRow, root: bool) -> Option<(Code, Option<TypesId>)> {
    let Some(id) = crate::direct(&p.code_at(b.expr), Opcode::LoadDerive) else {
        return Some((b.expr, None));
    };
    let row = p.derives.get(id as usize)?;
    (!row.unsettled && (!root || row.owner.is_none())).then_some((row.body, Some(row.ty)))
}

/// A length can read one root slot or choose literals with a root Boolean.
/// The closed value scan checks the guard type and both jump targets.
pub(crate) fn offset_values(
    p: &Plan,
    b: &BindingsRow,
    terminal: bool,
    accept: impl Fn(&exact_plan::Value) -> Option<()>,
) -> bool {
    use exact_plan::{SlotsId, TypeKind};
    use Opcode::{Jump, JumpIfFalse, LoadSlot, Number, Str};
    let Some((expr, ty)) = settled_expr(p, b, true) else {
        return false;
    };
    let Some((steps, _)) = domain::decode(&p.code_at(expr)) else {
        return false;
    };
    let [(_, LoadSlot, id), rest @ ..] = steps.as_slice() else {
        return false;
    };
    let id = SlotsId(*id as u32);
    let slot = p.slot(id);
    if slot.owner.is_some() || slot.late || p.route_hold_slot() == Some(id) {
        return false;
    }
    let value_type = if rest.is_empty() {
        // Terminal reload can carry root slots even when the plan declares a GUI.
        if terminal
            || ty.is_some()
            || external_slot(p, id)
            || !matches!(p.type_(slot.ty).kind, TypeKind::String | TypeKind::Number)
        {
            return false;
        }
        Some(slot.ty)
    } else {
        let [(_, JumpIfFalse, _), (_, op @ (Number | Str), _), (_, Jump, _), (_, other, _)] = rest
        else {
            return false;
        };
        if op != other || !matches!(Scan::scalar(&p.code_at(slot.init)), Some(Value::Bool(_))) {
            return false;
        }
        ty
    };
    closed_values(p, b, |v| {
        if value_type.is_some_and(|ty| !v.conforms(p, ty)) {
            return None;
        }
        if v.as_str()
            .is_some_and(|s| crate::theme::any_token(p, s).is_some())
        {
            return None;
        }
        accept(&v)
    })
    .is_some()
}

/// Both literal arms of a slot test in the binding or its settled derive,
/// with their string offsets. Admission prepares the arms with `guarded_values`.
pub(crate) fn string_choice<'a>(
    p: &'a Plan,
    b: &BindingsRow,
) -> Option<(Option<exact_plan::SlotsId>, [(u32, &'a str); 2])> {
    let (guard, arms) = tested_strings::<false>(p, b)?;
    let slot = guard
        .map(|(_, id)| exact_plan::SlotsId(id as u32))
        .filter(|id| p.slot(*id).owner.is_none());
    Some((slot, arms))
}

// Only a direct Boolean test identifies the guard. Two comparisons of the
// same string slot can select different arms.
pub(super) fn tested_strings<'a, const PAIR: bool>(
    p: &'a Plan,
    b: &BindingsRow,
) -> Option<(Option<(Opcode, u64)>, [(u32, &'a str); 2])> {
    let (expr, ty) = settled_expr(p, b, false)?;
    let (steps, ret) = domain::decode(&p.code_at(expr))?;
    let [guard @ .., (_, Opcode::JumpIfFalse, target), (yes, Opcode::Str, left), (_, Opcode::Jump, end), (no, Opcode::Str, right)] =
        steps.as_slice()
    else {
        return None;
    };
    // A branch inside the guard could bypass these arms with a component prop.
    use exact_plan::TypeKind::{Bool, String};
    let (mut op, mut id, kind) = match guard {
        [(_, Opcode::LoadDerive, id)] if PAIR => (Opcode::LoadDerive, *id, Bool),
        [(_, Opcode::LoadSlot, id)] => (Opcode::LoadSlot, *id, Bool),
        [(_, Opcode::LoadSlot, id), (_, Opcode::Str, _), (_, Opcode::Eq | Opcode::Ne, _)]
        | [(_, Opcode::Str, _), (_, Opcode::LoadSlot, id), (_, Opcode::Eq | Opcode::Ne, _)] => {
            (Opcode::LoadSlot, *id, String)
        }
        _ => return None,
    };
    // Pair settled root aliases with their source. A component argument or late
    // slot can differ from the value seen by the derive at initialization.
    let root = ty.is_some() || op == Opcode::LoadDerive;
    for _ in 0..8 {
        if op == Opcode::LoadSlot {
            break;
        }
        let row = p.derives.get(id as usize)?;
        if row.unsettled || row.owner.is_some() || p.type_(row.ty).kind != Bool {
            return None;
        }
        let code = p.code_at(row.body);
        if let Some(slot) = crate::direct(&code, Opcode::LoadSlot) {
            (op, id) = (Opcode::LoadSlot, slot.into());
            break;
        }
        let Some(next) = crate::direct(&code, op) else {
            break;
        };
        id = next.into();
    }
    let input = if op == Opcode::LoadSlot {
        let slot = p.slots.get(id as usize)?;
        (!root || (!slot.late && slot.owner.is_none())).then_some(slot.ty)?
    } else {
        crate::display_scope::input_type::<false>(p, None, op, id.try_into().ok()?, false, false)?
    };
    let flag = (kind == Bool).then_some((op, id));
    if target != no || *end != ret || p.type_(input).kind != kind {
        return None;
    }
    let literal = |pc: u64, id: u64| {
        let word = p.str(StrId(id as u32));
        if ty.is_some_and(|ty| !exact_plan::Value::str(word).conforms(p, ty)) {
            return None;
        }
        let offset = expr.offset.checked_add(u32::try_from(pc).ok()?)?;
        Some((offset.checked_add(1)?, word))
    };
    Some((flag, [literal(*yes, *left)?, literal(*no, *right)?]))
}

pub fn closed_values(
    p: &exact_plan::Plan,
    b: &exact_plan::BindingsRow,
    add: impl FnMut(exact_plan::Value) -> Option<()>,
) -> Option<()> {
    domain::values::<0>(p, b, None, false, false, add)
}

#[derive(Default)]
struct Template {
    locals: Vec<exact_plan::Value>,
    stack: Vec<exact_plan::Value>,
    joined: bool,
}

impl Template {
    fn step(&mut self, p: &Plan, op: Opcode, arg: u64) -> Option<()> {
        use exact_plan::Value;
        let value = match op {
            Opcode::BindLocal => {
                self.locals.push(self.stack.pop()?);
                return Some(());
            }
            Opcode::DropLocal => {
                self.locals.pop()?;
                return Some(());
            }
            Opcode::LoadLocal => self.locals.get(arg as usize)?.clone(),
            Opcode::Str => Value::str(p.strings.get(arg as usize)?),
            Opcode::Number => Value::Number(f64::from_bits(arg)),
            Opcode::Neg => Value::Number(-self.stack.pop()?.as_number()?),
            Opcode::Call if arg == Stdlib::ToString as u64 => {
                exact_core_eval::calls::text_of(&self.stack.pop()?)?
            }
            Opcode::Concat => {
                let right = self.stack.pop()?;
                exact_core_eval::op::join_text(self.stack.last_mut()?, right, 0).ok()?;
                self.joined = true;
                return Some(());
            }
            _ => return None,
        };
        self.stack.push(value);
        Some(())
    }

    fn result(code: &[u8], p: &Plan) -> Option<exact_plan::Value> {
        let mut template = Self::default();
        let mut reader = exact_plan::bytes::Reader::new(code);
        while !reader.is_empty() {
            let (op, [arg, ..]) = exact_core_eval::instruction(&mut reader).ok()?;
            if op == Opcode::Return && reader.is_empty() && template.joined {
                return template.stack.pop();
            }
            template.step(p, op, arg)?;
        }
        None
    }
}

pub fn fixed_template(p: &Plan, b: &BindingsRow) -> Option<exact_plan::Value> {
    Template::result(&p.code_at(b.expr), p)
}

mod heights;

impl crate::LineHeights {
    /// Visit the known values, marking those that can be selected at mount.
    /// A restored slot or a computed write leaves the domain open.
    pub fn known(p: &Plan, b: &BindingsRow) -> Option<(Vec<(exact_plan::Value, bool)>, bool)> {
        Self::choices::<true>(p, b)
    }

    pub(crate) fn choices<const WRITERS: bool>(
        p: &Plan,
        b: &BindingsRow,
    ) -> Option<(Vec<(exact_plan::Value, bool)>, bool)> {
        let mut values = Vec::new();
        if guarded_values::<{ crate::GUARD_CALLS }>(p, b, |v| {
            values.push((v, true));
            Some(())
        })
        .is_some()
        {
            return Some((values, true));
        }
        if let Some(value) = fixed_template(p, b) {
            return Some((alloc::vec![(value, true)], true));
        }
        let Some(source) = Self::writer_use(p, b) else {
            return Some((Vec::new(), false));
        };
        if !WRITERS {
            return None;
        }
        let known = heights::open(p, b);
        let values = match source {
            heights::WriterUse::Required => known?.0,
            heights::WriterUse::Conditional => {
                // Link what the scan found, but validate a choice only when selected.
                let (mut values, _) = known.unwrap_or_default();
                for (_, initial) in &mut values {
                    *initial = false;
                }
                values
            }
        };
        Some((values, false))
    }
}

/// [`closed_values`] with the selected guard calls and display option matches.
pub(crate) fn guarded_values<const SELECT: u32>(
    p: &exact_plan::Plan,
    b: &exact_plan::BindingsRow,
    add: impl FnMut(exact_plan::Value) -> Option<()>,
) -> Option<()> {
    let position = const { crate::links::positions(SELECT) }
        && b.is_style(crate::vocab::StyleId::PositionType)
        && crate::literal_value(p, b).is_none();
    let strict_slots = position
        || b.is_style(crate::vocab::StyleId::Filter)
        || b.is_style(crate::vocab::StyleId::LineHeight);
    domain::values::<SELECT>(p, b, None, position, strict_slots, add)
}

/// Local to rotation checks, independent of the product's property mask.
pub const VIEWPORT_GUARD: u32 = 1;

/// Return the call only when the binding's style admits it in the guards table.
#[inline(never)]
fn guard_call(b: &BindingsRow, op: Opcode, function: u64) -> Option<Stdlib> {
    if op != Opcode::Call || b.kind != exact_plan::BindingKind::Style {
        return None;
    }
    let call = Stdlib::from_wire(function as u8)?;
    crate::support::GUARD_CALLS
        .contains(&(b.id, call))
        .then_some(call)
}

/// Returns the direct static literal [`exact_plan::Value`] of a binding expression (matching
/// `translate::Binding` / `BoxStyle::inspect`), or `None` for computed expressions.
pub fn binding_literal_value(
    p: &exact_plan::Plan,
    b: &exact_plan::BindingsRow,
) -> Option<exact_plan::Value> {
    if p.code_at(b.expr) == [Opcode::None as u8, Opcode::Return as u8] {
        return Some(exact_plan::Value::Option(None));
    }
    crate::literal_value(p, b)
}

/// Visits every closed [`exact_plan::Value`] outcome a binding can produce (following
/// `LoadDerive` and `LoadSlot`), or returns `None` when the expression is open or backed by
/// persisted/late/mutated/host-supplied state (`P13`).
pub fn binding_closed_values(
    p: &exact_plan::Plan,
    b: &exact_plan::BindingsRow,
    add: impl FnMut(exact_plan::Value) -> Option<()>,
) -> Option<()> {
    binding_closed_values_with::<0>(p, b, true, add)
}

/// Like [`binding_closed_values`], with the selected guard calls. Border admission
/// requires distinct conditional results when proving a side has its own colour.
pub fn binding_closed_values_with<const SELECT: u32>(
    p: &Plan,
    b: &BindingsRow,
    allow_identical_arms: bool,
    mut add: impl FnMut(exact_plan::Value) -> Option<()>,
) -> Option<()> {
    if let Some(value) = binding_literal_value(p, b) {
        return add(value);
    }
    domain::values::<SELECT>(p, b, None, allow_identical_arms, true, add)
}

/// An authored press action or link can turn a label into a press target.
pub fn has_press_action(plan: &exact_plan::Plan, node: &exact_plan::NodesRow) -> bool {
    crate::sites::press_handler(plan, node)
        || node_bindings(plan, node).any(|b| b.is_prop(crate::vocab::PropId::Href))
}

/// A host needs a press cue if any reachable value can request feedback.
pub fn active_press_cue(plan: &Plan, binding: &BindingsRow) -> bool {
    selected_press_cue::<{ crate::GUARD_CALLS }>(plan, binding, u32::MAX)
}

pub(crate) fn selected_press_cue<const SELECT: u32>(p: &Plan, b: &BindingsRow, mask: u32) -> bool {
    let silent = |v: exact_plan::Value| (v.as_str() == Some("none")).then_some(());
    b.is_style(crate::vocab::StyleId::PressHaptic)
        && match SELECT & mask & crate::GUARD_CALLS {
            0 => domain::values::<0>(p, b, None, true, true, silent),
            _ => domain::values::<SELECT>(p, b, None, true, true, silent),
        }
        .is_none()
}

/// Visits the known strings and returns whether they exhaust the possible words.
pub fn closed_words(
    p: &exact_plan::Plan,
    b: &exact_plan::BindingsRow,
    mut word: impl FnMut(&str),
) -> bool {
    word_domain::<false>(p, b, |s| {
        word(s);
        true
    })
}

/// Visits the known strings and returns whether every possible value is a string.
///
/// Unlike [`closed_words`], `none`, booleans, and numbers fail closed (`false`).
pub fn closed_string_words(
    p: &exact_plan::Plan,
    b: &exact_plan::BindingsRow,
    mut word: impl FnMut(&str),
) -> bool {
    binding_closed_values(p, b, |value| value.as_str().map(&mut word)).is_some()
}

/// A numeric value coerces to text in a string column and cannot name a native keyword.
pub(crate) fn word_domain<const REJECT_NUMBERS: bool>(
    p: &exact_plan::Plan,
    b: &exact_plan::BindingsRow,
    mut valid: impl FnMut(&str) -> bool,
) -> bool {
    if let Ok(value) = Scan::default().literal(&p.code_at(b.expr)) {
        return match value {
            Value::Str(id) => valid(p.str(id)),
            Value::Number(_) => !REJECT_NUMBERS,
            Value::Bool(_) => true,
        };
    }
    domain::values::<0>(p, b, None, true, false, |value| {
        let accepted = match value {
            exact_plan::Value::Number(_) => !REJECT_NUMBERS,
            _ => value.as_str().is_none_or(&mut valid),
        };
        accepted.then_some(())
    })
    .is_some()
}
