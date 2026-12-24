use crate::code::{action_command, any_instruction, native_action_entries, Scan};
use crate::sites::BindingKey;
use alloc::{collections::BTreeSet, string::String, vec::Vec};
use exact_plan::{BindingKind, Code, EventKind, MutationMode, Opcode, Plan, Stdlib, StrId};
use exact_schema::{PropId, StyleId};

/// Inspect the command name and argument count, including compiled action bodies.
pub fn any_command(plan: &Plan, mut pred: impl FnMut(&str, u64) -> bool) -> bool {
    any_instruction(plan, |ins| {
        ins.op == Opcode::Command && pred(plan.str(StrId(ins.args[0] as u32)), ins.args[1])
    })
}

pub fn uses_range_frame(plan: &Plan) -> bool {
    any_instruction(plan, |ins| {
        ins.op == Opcode::Call && ins.args[0] == Stdlib::RangeFrame as u64
    })
}

pub fn open_url_required(plan: &Plan) -> bool {
    any_command(plan, |name, n| name == "openURL" && n == 1)
}

/// Whether `plan` declares any native dialog / alertdialog / popover / commandfor bindings.
/// Shared between `engine/core-engine` (dialog row projection) and `engine/core-link`
/// (`--has-dialogs` product selection) (`P11`).
pub fn needs_dialogs(plan: &Plan) -> bool {
    plan.bindings
        .iter()
        .filter(|b| b.kind == BindingKind::Prop)
        .any(|b| {
            if b.id == PropId::Commandfor as u16
                || b.id == PropId::Popover as u16
                || b.id == PropId::Popovertarget as u16
                || b.id == PropId::ContextPopover as u16
            {
                return true;
            }
            let word = if b.id == PropId::AccessibilityRole as u16 {
                "alertdialog"
            } else if b.id == PropId::SemanticTag as u16 {
                "dialog"
            } else {
                return false;
            };
            let mut possible = false;
            let closed = crate::closed_words(plan, &b, |value| possible |= value == word);
            possible || !closed
        })
}

/// Name the command or status field that requires a linked update checker.
pub fn delivery_check_key(plan: &Plan) -> Option<&'static str> {
    if any_command(plan, |name, _| name == crate::DELIVERY_CHECK) {
        return Some(crate::DELIVERY_CHECK_KEY);
    }
    plan.resources.iter().find(|row| {
        plan.str(row.source) == "exactDelivery" && plan.field_index(row.ty, "checkStatus").is_some()
    })?;
    Some("resource.exactDelivery")
}

pub fn root_font_command_required(plan: &Plan) -> bool {
    any_command(plan, |name, _| name == crate::support::ROOT_FONT_COMMAND)
}

/// Select the native dialog action carrier from executable plan rows.
pub fn dialog_commands_required(plan: &Plan) -> bool {
    modal_back_required(plan) || direct_dialog_commands_required(plan)
}

/// The carrier is also needed by imperative commands and buttons that acquire a target on press.
pub fn direct_dialog_commands_required(plan: &Plan) -> bool {
    #[cfg(exact_invokers)]
    if !plan.regions.is_empty()
        && crate::native_tables::listeners(plan, EventKind::Press).any(|(_, node)| {
            crate::sites::node_bindings(plan, &node)
                .any(|b| b.is_prop(PropId::Popovertarget) || b.is_prop(PropId::Commandfor))
        })
    {
        return true;
    }
    let candidate =
        |name: &str| matches!(name, "showModal" | "showPopover" | "hidePopover" | "close");
    plan.strings.iter().any(candidate)
        && any_command(plan, |name, argc| {
            candidate(name) && (name != "close" || argc != 0)
        })
}

/// Back can invoke a dialog without a host button press.
pub fn modal_back_required(plan: &Plan) -> bool {
    if !cfg!(exact_invokers) || !back_guards_required(plan) {
        return false;
    }
    let possible = |b: &exact_plan::BindingsRow, test: &dyn Fn(&str) -> bool| {
        if let Some(word) = b.direct_text(plan) {
            return test(word);
        }
        let mut found = false;
        !crate::closed_string_words(plan, b, |s| found |= test(s)) || found
    };
    let matches_back = |id: &str| {
        !id.is_empty()
            && plan
                .bindings
                .iter()
                .any(|b| b.is_prop(PropId::NavigationBack) && possible(&b, &|name| name == id))
    };
    plan.nodes.iter().any(|node| {
        let bindings = || crate::sites::node_bindings(plan, &node);
        bindings().any(|b| b.is_prop(PropId::Commandfor))
            && !crate::sites::press_handler(plan, &node)
            && bindings().any(|b| {
                b.is_prop(PropId::Command)
                    && possible(&b, &|s| s.eq_ignore_ascii_case("show-modal"))
            })
            && bindings().any(|b| b.is_prop(PropId::Id) && possible(&b, &matches_back))
    })
}

/// Select the native feedback carrier only when a native host can run a `haptic(kind)` call.
pub fn haptic_commands_required(plan: &Plan) -> bool {
    plan.strings.iter().any(|name| name == "haptic")
        && native_action_entries(plan)
            .any(|action| action_command(plan, action, |name, _| name == "haptic"))
}

/// Whether `plan` declares a virtualized list seek (`scrollIntoView` with 7 arguments).
pub fn list_seek_required(plan: &Plan) -> bool {
    any_command(plan, |name, argc| name == "scrollIntoView" && argc == 7)
}

/// Select the Back reader from the route plan's authored bindings.
pub fn back_guards_required(plan: &Plan) -> bool {
    plan.router.is_some()
        && plan.bindings.iter().any(|b| {
            b.is_prop(PropId::NavigationBack)
                && crate::native_tables::literal_string(plan, b.expr).is_none_or(|s| !s.is_empty())
        })
}

/// Names of the plan's app sources: rows no `fetches` or `modules` row answers
/// and the engine does not own.
pub fn app_source_names(plan: &Plan) -> impl Iterator<Item = &str> {
    plan.sources.iter().map(|s| plan.str(s.name)).filter(|n| {
        plan.fetch_named(n).is_none()
            && plan.module_named(n).is_none()
            && !exact_plan::host_owned_source(n)
    })
}

/// Owned list of [`app_source_names`].
pub fn app_sources(plan: &Plan) -> Vec<String> {
    app_source_names(plan).map(String::from).collect()
}

/// Whether `plan` declares any app source rows needing a call carrier.
pub fn has_app_sources(plan: &Plan) -> bool {
    app_source_names(plan).next().is_some()
}

fn uses_midi(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .any(|r| plan.str(r.source) == "exactMIDI")
        || crate::native_tables::listeners(plan, EventKind::Midimessage)
            .next()
            .is_some()
        || any_command(plan, |name, _| {
            matches!(name, "sendMIDI" | "requestMIDIAccess")
        })
}

/// True only when no input, reply or frame can ever make this plan report a due
/// time: a host may link it with no clock receiver.
pub fn never_wakes(plan: &Plan) -> bool {
    let fetched = |name| plan.fetch_named(name).is_some();
    let activity = |name| matches!(name, "startActivity" | "updateActivity" | "endActivity");
    let quiet_read =
        |name| fetched(name) || (exact_plan::runner_owned_source(name) && !activity(name));
    let actions_quiet = plan.actions.iter().all(|row| {
        Scan::instructions(&plan.code_at(row.body))
            .filter(|ins| ins.op == Opcode::Send)
            .map(|ins| plan.str(StrId(ins.args[1] as u32)))
            .all(|name| fetched(name) || activity(name))
    });
    plan.timers.is_empty()
        && !plan.has_live_sources()
        && plan.mutation_failures.is_empty()
        && plan
            .mutations
            .iter()
            .all(|r| r.then.is_none() && r.mode != MutationMode::Queue)
        && plan.module_events.is_empty()
        && plan.tools.is_empty()
        && plan.modules.is_empty()
        && plan.views.is_empty()
        && plan.hatches.is_empty()
        && plan
            .sources
            .iter()
            .all(|r| fetched(plan.str(r.name)) || exact_plan::host_owned_source(plan.str(r.name)))
        && plan
            .resources
            .iter()
            .all(|r| !r.reader && quiet_read(plan.str(r.source)))
        && actions_quiet
        && plan.bindings.iter().all(|r| match r.kind {
            BindingKind::Prop => !matches!(
                PropId::from_wire(r.id),
                Some(PropId::ReorderFor | PropId::Datetime | PropId::Start | PropId::End)
            ),
            BindingKind::Style => !matches!(
                StyleId::from_bit(u32::from(r.id)),
                Some(StyleId::Transition | StyleId::Animation)
            ),
        })
        && plan.sequences.is_empty()
        && !uses_midi(plan)
}

/// App resources read by Canvas surface expressions that do not observe pending state.
pub fn surface_resource_reads(plan: &Plan, codes: impl Iterator<Item = Code>) -> BTreeSet<String> {
    let mut reads = BTreeSet::new();
    let mut observes_pending = BTreeSet::new();
    let mut derives = BTreeSet::new();
    let mut bodies: Vec<_> = codes.collect();
    while let Some(code) = bodies.pop() {
        let (bytes, _) = plan.read_code_at(code);
        for ins in Scan::instructions(&bytes) {
            let at = ins.args[0] as usize;
            match ins.op {
                Opcode::LoadDerive if derives.insert(at) => {
                    if let Some(row) = plan.derives.get(at) {
                        bodies.push(row.body);
                    }
                }
                Opcode::LoadResource => {
                    reads.insert(at);
                }
                Opcode::PendingResource | Opcode::CurrentResource => {
                    observes_pending.insert(at);
                }
                _ => {}
            }
        }
    }
    reads
        .difference(&observes_pending)
        .filter_map(|at| plan.resources.get(*at))
        .filter(|row| plan.resource_each(row).is_none())
        .map(|row| plan.str(row.name).into())
        .collect()
}
