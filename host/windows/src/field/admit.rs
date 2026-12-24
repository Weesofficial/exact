//! Only the mounted input may change its bound string.
use super::Keyboard;
use exact_core_plan::{
    direct,
    vocab::{NodeType, PropId},
};
use exact_plan::{asm::Asm, BindingKind, EventKind, NodesRow, Opcode, Plan, SlotsId, TypeKind};
use std::collections::BTreeSet;

pub fn check_input(text: &str) -> Result<(), String> {
    if text.contains(['\r', '\n']) {
        return Err("remove line breaks from the initial value of a single-line input".into());
    }
    Ok(())
}

fn constant_spellcheck(plan: &Plan, code: &[u8]) -> bool {
    if let Some(i) = direct(code, Opcode::Str) {
        return matches!(plan.str(exact_plan::StrId(i)), "true" | "false");
    }
    // Contract lowers a boolean spellcheck to flag ? "true" : "false".
    let id = |word| {
        plan.strings
            .iter()
            .position(|s| s == word)
            .map(|i| exact_plan::StrId(i as u32))
    };
    let (Some(yes), Some(no)) = (id("true"), id("false")) else {
        return false;
    };
    [true, false].into_iter().any(|flag| {
        let mut literal = Asm::new();
        let otherwise = literal.label();
        let end = literal.label();
        literal
            .bool(flag)
            .jump_if_false(otherwise)
            .str(yes)
            .jump(end)
            .place(otherwise)
            .str(no)
            .place(end);
        code == literal.finish()
    })
}

pub fn field_slot(
    plan: &Plan,
    node: NodesRow,
    embedded: bool,
    allow_markdown: bool,
    actions: &mut BTreeSet<exact_plan::ActionsId>,
    computed_inputs: &mut Vec<String>,
) -> Result<Option<SlotsId>, String> {
    inspect(
        plan,
        node,
        embedded,
        allow_markdown,
        Surface::Form(actions),
        computed_inputs,
    )
}

enum Surface<'a> {
    Form(&'a mut BTreeSet<exact_plan::ActionsId>),
    Display,
}

fn inspect(
    plan: &Plan,
    node: NodesRow,
    embedded: bool,
    allow_markdown: bool,
    mut surface: Surface,
    computed_inputs: &mut Vec<String>,
) -> Result<Option<SlotsId>, String> {
    let field = match NodeType::from_wire(node.node_type) {
        Some(NodeType::View | NodeType::Text) if node.handlers.is_empty() => false,
        Some(NodeType::ScrollView) if node.parent.is_none() && node.handlers.is_empty() => false,
        Some(NodeType::TextInput) => true,
        _ => return Err("use only views, text labels, text fields and plain buttons".into()),
    };
    let display = field && matches!(surface, Surface::Display);
    let mut max = None;
    let mut label = "";
    let mut value = None;
    let mut read_only = None;
    let mut multiline = false;
    let mut markdown = false;
    for id in node.bindings.iter() {
        let b = plan.binding(id);
        let code = plan.code(b.expr);
        if b.kind == BindingKind::Style {
            if !exact_plan::is_literal(plan, code) {
                return Err("keep the form layout independent of live edits".into());
            }
            continue;
        }
        use PropId::*;
        match PropId::from_wire(b.id) {
            Some(Text) if !field => (),
            Some(Value) if field && value.is_none() => {
                value = Some(code);
            }
            Some(Editable) if field && read_only.is_none() => {
                // Contract lowers readonly to the negation of the authored boolean.
                read_only = [true, false].into_iter().find(|&flag| {
                    let mut literal = Asm::new();
                    literal.bool(flag).simple(Opcode::Not);
                    code == literal.finish()
                });
                if read_only.is_none() {
                    return Err("use a constant readonly flag".into());
                }
            }
            Some(Placeholder) if field => {
                direct(code, Opcode::Str).ok_or("use a constant placeholder")?;
            }
            Some(Markup) if allow_markdown && field && !markdown => {
                let id = direct(code, Opcode::Str).ok_or("use a constant markup mode")?;
                if plan.str(exact_plan::StrId(id)) != "markdown" {
                    return Err("use markdown for source highlighting".into());
                }
                markdown = true;
            }
            Some(Autofocus) if display => {
                if code.first() != Some(&(Opcode::Bool as u8))
                    || !exact_plan::is_literal(plan, code)
                {
                    return Err("use autofocus=true or autofocus=false on an input".into());
                }
            }
            Some(Spellcheck) if field => {
                if !constant_spellcheck(plan, code) {
                    return Err("use a constant spellcheck flag".into());
                }
            }
            Some(InputMode) if field => {
                let id = direct(code, Opcode::Str).ok_or("use a constant inputmode")?;
                Keyboard::parse(plan.str(exact_plan::StrId(id)))?;
            }
            Some(Type) if field => {
                match direct(code, Opcode::Str).map(|i| plan.str(exact_plan::StrId(i))) {
                    Some("text") => (),
                    Some("password") if embedded => (),
                    _ => return Err("use plain text fields in a supplied plan".into()),
                }
            }
            Some(SemanticTag) if field => {
                let id = direct(code, Opcode::Str).ok_or("use a constant field tag")?;
                multiline = plan.str(exact_plan::StrId(id)) == "textarea";
            }
            Some(AccessibilityLabel) if display => {
                let id = direct(plan.read_code(code).0, Opcode::Str)
                    .ok_or("use a constant aria-label")?;
                label = plan.str(exact_plan::StrId(id));
            }
            Some(Maxlength) if display && exact_plan::is_literal(plan, code) => {
                max = match exact_plan::bytecode::instructions(plan.read_code(code).0).next() {
                    Some(Ok(op)) if op.op == Opcode::Number && op.number.fract() == 0. => {
                        Some(op.number as u32)
                    }
                    _ => return Err("use a whole number for maxlength".into()),
                };
            }
            Some(AccessibilityLabel | TestId | Id | SemanticTag | Maxlength)
                if exact_plan::is_literal(plan, code) => {}
            Some(prop) => {
                return Err(format!(
                    "remove unsupported or dynamic form property {prop:?}"
                ))
            }
            None => return Err("unknown form property".into()),
        }
    }

    if !field {
        return Ok(None);
    }
    let value = value.ok_or("give each field a value")?;
    let read_only = read_only.unwrap_or(false);
    if markdown && (!multiline || read_only) {
        return Err("use markdown on an editable textarea".into());
    }
    if read_only {
        if !node.handlers.is_empty() {
            return Err("omit input and submit actions on a read-only field".into());
        }
        if let Some(id) = direct(value, Opcode::Str) {
            if !multiline {
                check_input(plan.str(exact_plan::StrId(id)))?;
            }
            return Ok(None);
        }
    }
    let slot = SlotsId(
        direct(value, Opcode::LoadSlot).ok_or("bind the field value directly to a state slot")?,
    );
    let state = plan.slot(slot);
    if plan.type_(state.ty).kind != TypeKind::String {
        return Err("bind the field to a string".into());
    }
    match direct(plan.code(state.init), Opcode::Str) {
        Some(id) => {
            let initial = plan.str(exact_plan::StrId(id));
            if !multiline {
                check_input(initial)?;
            }
            if display {
                display_limit(label, max, initial)?;
            }
        }
        None if !multiline || matches!(surface, Surface::Display) => {
            computed_inputs.push(plan.str(state.name).to_owned());
        }
        _ => {}
    }
    if read_only {
        return Ok(Some(slot));
    }
    let mut assign = Asm::new();
    assign.load_param(0).store_slot(slot);
    let assign = assign.finish();
    let mut input = false;
    let mut submit = false;
    for id in node.handlers.iter() {
        let handler = plan.handler(id);
        let action = plan.action(handler.action);
        if handler.event == EventKind::Submit {
            if submit || embedded || !handler.args.is_empty() || action.params.len != 0 {
                return Err("use one submit action without arguments on an ordinary input".into());
            }
            if let Surface::Form(actions) = &mut surface {
                actions.insert(handler.action);
            } else if multiline {
                return Err("use a single-line input for submit".into());
            }
            submit = true;
            continue;
        }
        if input
            || handler.event != EventKind::Input
            || !handler.args.is_empty()
            || action.params.len != 1
        {
            return Err("use one input action with one string parameter".into());
        }
        let body = plan.code(action.body);
        match surface {
            Surface::Form(_) if body != assign => {
                return Err(format!(
                    "assign the input argument only to the field's own state `{}`",
                    plan.str(state.name)
                ));
            }
            Surface::Display if !resets(plan, body, &assign, slot) => {
                return Err(format!(
                    "first assign the input argument directly to `{}`. Use only number, boolean or string literals or [] to reset other transient state",
                    plan.str(state.name)
                ));
            }
            _ => input = true,
        }
    }
    if !input {
        return Err("supply an input action for each field".into());
    }
    Ok(Some(slot))
}

// A display can reset selection alongside an edit. The assignment to
// the field comes first and the remaining stores cannot reach it.
fn resets(plan: &Plan, body: &[u8], assign: &[u8], field: SlotsId) -> bool {
    let Some(tail) = body.strip_prefix(&assign[..assign.len() - 1]) else {
        return false;
    };
    let mut ops = exact_plan::bytecode::instructions(tail);
    while let Some(Ok(value)) = ops.next() {
        match value.op {
            Opcode::Return => return ops.next().is_none(),
            Opcode::Number | Opcode::Bool | Opcode::Str => (),
            Opcode::List if value.args[0] == 0 => (),
            _ => return false,
        }
        let Some(Ok(store)) = ops.next() else {
            return false;
        };
        if store.op != Opcode::StoreSlot {
            return false;
        }
        let target = SlotsId(store.args[0] as u32);
        if target == field || plan.slot(target).persist {
            return false;
        }
    }
    false
}

pub fn check_writers(
    plan: &Plan,
    actions: impl IntoIterator<Item = exact_plan::ActionsId>,
    slots: &BTreeSet<SlotsId>,
) -> Result<(), String> {
    for id in actions {
        #[cfg(feature = "range-text")]
        let (mut replaces, mut focuses) = (false, false);
        for op in exact_plan::bytecode::instructions(plan.code(plan.action(id).body)) {
            let op = op.map_err(|_| "invalid field action")?;
            #[cfg(feature = "range-text")]
            if op.op == Opcode::Command {
                let name = plan.str(exact_plan::StrId(op.args[0] as u32));
                let repeated = replaces && name == "setRangeText";
                focuses |= name == "focus";
                replaces |= name == "setRangeText";
                if repeated || focuses && replaces {
                    return Err("use one setRangeText per action and omit focus. The edit focuses the field".into());
                }
            }
            if op.op == Opcode::StoreSlot && slots.contains(&SlotsId(op.args[0] as u32)) {
                return Err("submit and other actions cannot change a live field".into());
            }
        }
    }
    Ok(())
}

fn scroll_only(plan: &Plan, action: exact_plan::ActionsId) -> bool {
    use Opcode::{LoadDerive, LoadSlot, Number, Str};
    let mut ops =
        exact_plan::bytecode::instructions(plan.code(plan.action(action).body)).peekable();
    while let Some(Ok(op)) = ops.next() {
        match op.op {
            Number if matches!(ops.peek(), Some(Ok(next)) if next.op == Opcode::Neg) => {
                ops.next();
            }
            Str | Number | Opcode::None | LoadSlot | LoadDerive => continue,
            Opcode::Command => {
                return plan.str(exact_plan::StrId(op.args[0] as u32)) == "scrollIntoView"
                    && matches!(ops.next(), Some(Ok(i)) if i.op == Opcode::Return)
                    && ops.next().is_none()
            }
            _ => return false,
        }
    }
    false
}

pub(super) fn display_limit(label: &str, max: Option<u32>, initial: &str) -> Result<u32, String> {
    let max = max.unwrap_or(4096);
    if !(1..=4096).contains(&max) {
        return Err("set maxlength between 1 and 4096 on the input".into());
    }
    if initial.contains(['\0', '\r']) || initial.encode_utf16().count() > max as usize {
        return Err("use an editable field within maxlength and LF line endings".into());
    }
    if label.trim().is_empty() {
        return Err("label the input with aria-label".into());
    }
    Ok(max)
}

pub(crate) fn inputs(plan: &Plan, count: usize, find_keys: bool) -> Result<(), String> {
    let fields = || {
        plan.nodes
            .iter()
            .filter(|n| n.node_type == NodeType::TextInput as u8)
    };
    if count > super::LIMIT {
        return Err("use one input or enable paired-fields for two permanent inputs".into());
    }
    if fields().count() != count {
        let expected = if count == 1 {
            "one input"
        } else {
            "two permanent inputs"
        };
        return Err(format!("use {expected} in this display"));
    }
    for node in fields() {
        if node.arm.is_some() && (count != 1 || find_keys) {
            return Err(
                "keep paired inputs and an input with FIND_KEYS outside branches and tabs".into(),
            );
        }
        check_field(plan, node)?;
    }
    Ok(())
}

fn check_field(plan: &Plan, node: NodesRow) -> Result<(), String> {
    let mut site = (node.parent, node.arm);
    loop {
        site = match site {
            (Some(id), _) => {
                let row = plan.node(id);
                if row.node_type != NodeType::View as u8 {
                    return Err("place the input outside lists and scrolling containers".into());
                }
                (row.parent, row.arm)
            }
            (None, Some(arm)) => {
                let id = plan.arm(arm).region;
                if plan.is_component_region(id) {
                    return Err("place the input in the app's root component".into());
                }
                let region = &plan.regions[id.0 as usize];
                (region.parent, region.arm)
            }
            (None, None) => break,
        };
    }
    let mut computed = Vec::new();
    let slot = inspect(plan, node, false, false, Surface::Display, &mut computed)?
        .ok_or("use an editable input")?;
    if !computed.is_empty() || plan.slot(slot).persist {
        return Err("use a local string with a constant initial value".into());
    }
    let handler = node
        .handlers
        .iter()
        .map(|id| plan.handler(id))
        .find(|h| h.event == EventKind::Input)
        .ok_or("supply an input action")?;
    let callers = plan.handlers.iter().filter(|h| h.action == handler.action);
    if callers.count() != 1
        || plan.timers.iter().any(|t| t.action == handler.action)
        || !plan.sequences.is_empty()
    {
        return Err("only the input can call its input action".into());
    }
    for task in &plan.timers {
        if !task.change || !scroll_only(plan, task.action) {
            return Err("a display with an input supports only change tasks with one scrollIntoView command using literals or direct reads".into());
        }
    }
    let others = (0..plan.actions.len() as u32)
        .map(exact_plan::ActionsId)
        .filter(|&id| id != handler.action);
    check_writers(plan, others, &BTreeSet::from([slot]))
}
