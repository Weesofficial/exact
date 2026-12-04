//! Post-check, pre-lowering dead-branch pruning for `Node::When` (#2279).
//!
//! Runs after type-checking and analysis so type errors, missing props, and
//! analysis diagnostics in statically dead arms still fire. Reuses
//! [`contract_syntax::class::eval_const_bool`], which folds only pure literal
//! scalar/boolean expressions and never reads state, derives, resources,
//! functions, or `exactPage().platform`.
//!
//! Synthetic lazy `tabpanel` `Node::When` regions (`Expanded::lazy_panels`,
//! LLP 1075.003 §9.14) keep their tags for lowering. Any lifted child
//! state, resource, mutation, task, action or thunk owned by a pruned dead arm
//! (or a region inside it) is dropped with its dead view subtree.

use contract_syntax::class::eval_const_bool;
use contract_syntax::{Expanded, Expr, Node, Owner, Rewrite};
use contract_types::Checked;
use std::collections::HashSet;

/// Prune statically dead `Node::When` arms from `checked`, returning `None`
/// when the view contains no constant non-lazy `Node::When`.
pub(crate) fn prune_checked<'a>(checked: &Checked<'a>) -> Option<Checked<'a>> {
    // Only prune inside a valid single-element root view so `lower-one-root`
    // and `lower-root-region` diagnostics still report an authored root `if`.
    if checked.expanded.root.view.len() != 1 {
        return None;
    }
    let Node::Element {
        children: root_children,
        ..
    } = &checked.expanded.root.view[0]
    else {
        return None;
    };
    let panel_tags = &checked.expanded.lazy_panels;
    let has_const = Node::walk(root_children).any(|item| {
        matches!(
            item,
            Node::When {
                tag: region_tag,
                cond: condition,
                ..
            } if !panel_tags.contains(region_tag) && eval_const_bool(condition).is_some()
        )
    });
    if !has_const {
        return None;
    }
    let kept_arms = collect_owned_arms(&checked.expanded);
    let mut next_expanded = checked.expanded.clone();
    let mut next_types = checked.types.clone();
    let mut pruned_arms = HashSet::with_capacity(0);
    if let Node::Element {
        children: root_children,
        ..
    } = &mut next_expanded.root.view[0]
    {
        let view_items = std::mem::replace(root_children, Vec::with_capacity(0));
        *root_children = Node::rewrite_tree(view_items, |item| {
            let Node::When {
                tag: region_tag,
                cond: condition,
                then: then_arm,
                otherwise: else_arm,
                span: when_span,
            } = item
            else {
                return Rewrite::Keep(item);
            };
            if next_expanded.lazy_panels.contains(&region_tag) {
                return Rewrite::Keep(Node::When {
                    tag: region_tag,
                    cond: condition,
                    then: then_arm,
                    otherwise: else_arm,
                    span: when_span,
                });
            }
            let Some(const_choice) = eval_const_bool(&condition) else {
                return Rewrite::Keep(Node::When {
                    tag: region_tag,
                    cond: condition,
                    then: then_arm,
                    otherwise: else_arm,
                    span: when_span,
                });
            };
            let (live_arm, dead_arm, live_branch, pruned_branch) = if const_choice {
                (0u8, 1u8, then_arm, else_arm)
            } else {
                (1u8, 0u8, else_arm, then_arm)
            };
            pruned_arms.insert((region_tag, dead_arm));
            mark_pruned_subtree(&pruned_branch, &mut pruned_arms);
            if kept_arms.contains(&(region_tag, live_arm)) {
                let (then_arm, else_arm) = if const_choice {
                    (live_branch, Vec::with_capacity(0))
                } else {
                    (Vec::with_capacity(0), live_branch)
                };
                Rewrite::Keep(Node::When {
                    tag: region_tag,
                    cond: Expr::Bool(const_choice, when_span),
                    then: then_arm,
                    otherwise: else_arm,
                    span: when_span,
                })
            } else {
                Rewrite::Splice(live_branch)
            }
        });
    }
    if !pruned_arms.is_empty() {
        drop_dead_declarations(
            &mut next_expanded,
            &mut next_types.components[0],
            &pruned_arms,
        );
    }
    Some(Checked {
        file: checked.file,
        types: next_types,
        expanded: next_expanded,
    })
}

/// Every `(tag, arm)` that owns a lifted state, resource, mutation or task,
/// each lowered in its arm's scope (`arm_scopes`). Actions compile in the
/// root scope, so an arm that owns only an action is not among them.
pub(crate) fn declaration_arms(ex: &Expanded) -> HashSet<(u32, u8)> {
    let mut out = HashSet::with_capacity(0);
    for list in [
        &ex.owners,
        &ex.resource_owners,
        &ex.mutation_owners,
        &ex.task_owners,
    ] {
        for &owner in list {
            if let Owner::Arm { tag, arm } = owner {
                out.insert((tag, arm));
            }
        }
    }
    out
}

/// The arms whose `When` shell survives pruning: those that own a
/// declaration, and those a shared thunk is evaluated in.
fn collect_owned_arms(ex: &Expanded) -> HashSet<(u32, u8)> {
    let mut out = declaration_arms(ex);
    for thunk in &ex.thunks {
        if let Owner::Arm { tag, arm } = thunk.owner {
            out.insert((tag, arm));
        }
    }
    out
}

fn mark_pruned_subtree(pruned_branch: &[Node], pruned_arms: &mut HashSet<(u32, u8)>) {
    for item in Node::walk(pruned_branch) {
        match item {
            Node::When {
                tag: region_tag, ..
            }
            | Node::Match {
                tag: region_tag, ..
            } => {
                pruned_arms.insert((*region_tag, 0));
                pruned_arms.insert((*region_tag, 1));
            }
            Node::Each {
                tag: region_tag, ..
            } => {
                pruned_arms.insert((*region_tag, 0));
            }
            _ => {}
        }
    }
}

fn retain_mask<T>(items: &mut Vec<T>, keep: &[bool]) {
    let mut idx = 0usize;
    items.retain(|_| {
        let kept = keep[idx];
        idx += 1;
        kept
    });
}

fn live_mask(owners: &[Owner], pruned_arms: &HashSet<(u32, u8)>) -> Vec<bool> {
    let mut keep = vec![true; owners.len()];
    for idx in 0..owners.len() {
        keep[idx] = !matches!(
            owners[idx],
            Owner::Arm { tag, arm } if pruned_arms.contains(&(tag, arm))
        );
    }
    keep
}

fn drop_dead_declarations(
    ex: &mut Expanded,
    root_types: &mut contract_types::ComponentTypes,
    pruned_arms: &HashSet<(u32, u8)>,
) {
    if ex.owners.len() == ex.root.states.len() {
        let keep = live_mask(&ex.owners, pruned_arms);
        retain_mask(&mut ex.root.states, &keep);
        retain_mask(&mut ex.owners, &keep);
        retain_mask(&mut ex.state_instances, &keep);
        retain_mask(&mut root_types.slots, &keep);
    }
    if ex.resource_owners.len() == ex.root.resources.len() {
        let keep = live_mask(&ex.resource_owners, pruned_arms);
        retain_mask(&mut ex.root.resources, &keep);
        retain_mask(&mut ex.resource_owners, &keep);
        retain_mask(&mut ex.resource_instances, &keep);
        retain_mask(&mut root_types.resources, &keep);
    }
    if ex.mutation_owners.len() == ex.root.mutations.len() {
        let keep = live_mask(&ex.mutation_owners, pruned_arms);
        retain_mask(&mut ex.root.mutations, &keep);
        retain_mask(&mut ex.mutation_owners, &keep);
        retain_mask(&mut ex.mutation_instances, &keep);
        retain_mask(&mut ex.mutation_then_args, &keep);
        retain_mask(&mut root_types.mutations, &keep);
    }
    if ex.task_owners.len() == ex.root.tasks.len() {
        let keep = live_mask(&ex.task_owners, pruned_arms);
        retain_mask(&mut ex.root.tasks, &keep);
        retain_mask(&mut ex.task_owners, &keep);
        retain_mask(&mut ex.task_instances, &keep);
        retain_mask(&mut ex.task_args, &keep);
    }
    if ex.action_owners.len() == ex.root.actions.len() {
        let keep = live_mask(&ex.action_owners, pruned_arms);
        retain_mask(&mut ex.root.actions, &keep);
        retain_mask(&mut ex.action_owners, &keep);
        retain_mask(&mut ex.action_instances, &keep);
        retain_mask(&mut root_types.actions, &keep);
    }
    ex.thunks.retain(|t| {
        !matches!(
            t.owner,
            Owner::Arm { tag, arm } if pruned_arms.contains(&(tag, arm))
        )
    });
}
