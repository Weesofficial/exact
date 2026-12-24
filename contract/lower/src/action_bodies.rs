//! An expanded call contains its callee's statements (LLP 1089 D8). Only a
//! dispatch from a plan row needs a separate entry for a lifted action.

use crate::Sites;
use exact_plan::{bytecode::instructions, ActionsId, Opcode, Plan};
use std::collections::{BTreeMap, BTreeSet, HashMap};

fn targets(plan: &mut Plan) -> impl Iterator<Item = &mut ActionsId> {
    plan.handlers
        .iter_mut()
        .map(|h| &mut h.action)
        .chain(plan.component_use_actions.iter_mut().map(|a| &mut a.target))
        .chain(plan.module_events.iter_mut().map(|e| &mut e.action))
        .chain(plan.timers.iter_mut().map(|t| &mut t.action))
        .chain(plan.tools.iter_mut().map(|t| &mut t.action))
        .chain(plan.sequences.iter_mut().filter_map(|s| s.ended.as_mut()))
        .chain(plan.mutation_failures.iter_mut().map(|m| &mut m.action))
        .chain(plan.mutations.iter_mut().filter_map(|m| m.then.as_mut()))
}

// A framed action can pass the event to a prop whose caller supplies the reader.
pub(super) fn event_readers(plan: &mut Plan, sites: &mut Sites) {
    if sites.event_fields.is_empty() || plan.component_use_actions.is_empty() {
        return;
    }
    let mut callers = BTreeMap::<ActionsId, Vec<(ActionsId, u32)>>::new();
    for frame in &plan.component_use_frames {
        let Some(def) = plan.def_frame(plan.component_use(frame.use_id).def) else {
            continue;
        };
        for (slot, (arg, prop)) in frame
            .action_args
            .iter()
            .zip(def.action_props.iter())
            .enumerate()
        {
            callers
                .entry(plan.component_use_action(arg).target)
                .or_default()
                .push((prop, slot as u32));
        }
    }
    for action in targets(plan).map(|id| *id).collect::<BTreeSet<_>>() {
        for op in instructions(plan.code(plan.action(action).body)) {
            let op = op.expect("lowered action");
            if op.op == Opcode::CallActionProp && op.args[1] != 0 {
                let prop = ActionsId(op.args[0] as u32);
                let (_, slot) = plan.component_action_prop(prop).expect("action prop");
                callers.entry(prop).or_default().push((action, slot));
            }
        }
    }
    for read in sites.event_fields.values_mut() {
        let mut pending: Vec<_> = read.actions.iter().copied().collect();
        while let Some(id) = pending.pop() {
            for &(action, slot) in callers.get(&id).into_iter().flatten() {
                if read.actions.insert(action) {
                    pending.push(action);
                    read.forwarded.entry(action).or_default();
                }
                if let Some(slots) = read.forwarded.get_mut(&action) {
                    slots.insert(slot);
                }
            }
        }
    }
}

/// Keep all named root actions and all frame declarations. Only the lifted
/// rows between them are private to the expanded view.
pub(super) fn prune(plan: &mut Plan, sites: Option<&mut Sites>, instances: &[u32]) {
    if !instances.iter().any(|&owner| owner != 0) {
        return;
    }
    let mut keep: Vec<_> = instances.iter().map(|&owner| owner == 0).collect();
    keep.resize(plan.actions.len(), true);
    for id in targets(plan) {
        keep[id.0 as usize] = true;
    }
    if keep.iter().all(|&live| live) {
        return;
    }
    let mut live = 0;
    let ids: Vec<_> = keep
        .iter()
        .map(|&used| {
            let id = ActionsId(live);
            live += u32::from(used);
            used.then_some(id)
        })
        .collect();
    for id in targets(plan) {
        *id = ids[id.0 as usize].expect("dispatch target");
    }
    // Component definitions follow all lifted declarations, even for
    // a frame with an empty action-prop range.
    let removed = plan.actions.len() as u32 - live;
    for frame in &mut plan.component_def_frames {
        frame.action_props.start -= removed;
    }
    let mut retained = keep.iter();
    plan.actions.retain(|_| *retained.next().unwrap());
    if let Some(sites) = sites {
        let mut retained = keep.iter();
        sites.actions.retain(|_| *retained.next().unwrap());
        for read in sites.event_fields.values_mut() {
            read.actions = read
                .actions
                .iter()
                .filter_map(|id| ids[id.0 as usize])
                .collect();
        }
        sites.writes.retain_mut(|(pc, _)| {
            let Some(id) = ids[(*pc >> 32) as usize] else {
                return false;
            };
            *pc = u64::from(id.0) << 32 | u64::from(*pc as u32);
            true
        });
        if let Some(commands) = &mut sites.commands {
            *commands = std::mem::take(commands)
                .into_iter()
                .filter_map(|((id, pc), span)| Some(((ids[id.0 as usize]?, pc), span)))
                .collect();
        }
    }
    compact(plan, &ids);
}

fn compact(plan: &mut Plan, ids: &[Option<ActionsId>]) {
    // Parameters and code can be shared with a retained row. Copy each
    // referenced range once, in order of first use.
    let params = std::mem::take(&mut plan.params);
    let writes = std::mem::take(&mut plan.writes);
    let mut starts = HashMap::new();
    for action in &mut plan.actions {
        let p = &mut action.params;
        p.start = *starts.entry(*p).or_insert_with(|| {
            let start = plan.params.len() as u32;
            plan.params
                .extend_from_slice(&params[p.start as usize..(p.start + p.len) as usize]);
            start
        });
        let w = &mut action.writes;
        let start = plan.writes.len() as u32;
        plan.writes
            .extend_from_slice(&writes[w.start as usize..(w.start + w.len) as usize]);
        w.start = start;
    }
    let code = std::mem::take(plan.code_mut());
    let mut bytes = Vec::new();
    let mut offsets = HashMap::new();
    let has_action_props = !plan.component_use_actions.is_empty();
    plan.each_code_mut(&mut |c| {
        if c.len != 0 {
            c.offset = *offsets.entry(*c).or_insert_with(|| {
                let offset = bytes.len();
                let body = &code[c.offset as usize..(c.offset + c.len) as usize];
                bytes.extend_from_slice(body);
                if has_action_props && body.contains(&(Opcode::CallActionProp as u8)) {
                    remap_calls(body, &mut bytes[offset..], ids);
                }
                offset as u32
            });
        }
    });
    plan.replace_code(bytes);
}

// A local call names its frame's placeholder by action id (LLP 1243.002 D4).
// Rewrite the shared body once, preserving argument counts and instruction offsets.
fn remap_calls(body: &[u8], copy: &mut [u8], ids: &[Option<ActionsId>]) {
    for op in instructions(body) {
        let op = op.expect("assembled bytecode");
        if op.op == Opcode::CallActionProp {
            let id = ids[op.args[0] as usize].expect("retained action prop");
            copy[op.pc + 1..op.pc + 5].copy_from_slice(&id.0.to_le_bytes());
        }
    }
}
