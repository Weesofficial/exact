//! Width media rules on live instance nodes (LLP 1048.003 D3, expo/exact#2256):
//! evaluate matching `Plan.media` rows against `Update::viewport_width` on mount,
//! breakpoint crossings, and theme/mode updates, composing them in source cascade
//! order over the node's static base styles.

use super::{InstanceError, NodeInst, Update};
use crate::bridge;
use crate::vm::Frame;
use exact_kernel::{Op, StyleId, StyleMask, StyleProps};
use exact_plan::{BindingKind, BindingsId, BindingsRow, Opcode, Plan, StrId, Value};

/// Decode a constant binding expression directly without running the VM.
pub(super) fn literal_value(plan: &Plan, b: BindingsId) -> Option<Value> {
    let code = plan.read_code(plan.code(plan.binding(b).expr)).0;
    let ins: Vec<_> = crate::vm::instructions(code)
        .collect::<Result<_, _>>()
        .ok()?;
    match ins.as_slice() {
        [a, r] if r.op == Opcode::Return => match a.op {
            Opcode::Number => Some(Value::Number(a.number)),
            Opcode::Bool => Some(Value::Bool(a.args[0] != 0)),
            Opcode::Str => Some(Value::str(plan.str(StrId(a.args[0] as u32)))),
            Opcode::None => Some(Value::Option(None)),
            _ => None,
        },
        _ => None,
    }
}

/// Overlay matching `Plan.media` rows onto `patch` for direct document rendering (`document.rs`).
pub(super) fn fold_into_doc(
    plan: &Plan,
    node: exact_plan::NodesId,
    viewport_width: f64,
    sites: &super::SiteIndex,
    fonts: &std::cell::RefCell<bridge::RuntimeFonts>,
    patch: &mut StyleProps,
) {
    let media_rows = plan.media_for(node);
    if media_rows.is_empty() {
        return;
    }
    for m in media_rows {
        if !m.matches(viewport_width) {
            continue;
        }
        for b in m.bindings.iter() {
            let binding = plan.binding(b);
            let Some(value) = sites
                .constants
                .borrow()
                .get(&b.0)
                .cloned()
                .or_else(|| literal_value(plan, b))
            else {
                continue;
            };
            if matches!(value, Value::Option(None)) || bridge::unsets(binding.id, &value) {
                if let Some(style) = StyleId::from_bit(binding.id as u32) {
                    patch.clear(StyleMask::of(style));
                    if binding.written && !matches!(value, Value::Option(None)) {
                        patch.written.set(style);
                    } else {
                        patch.written.clear(style);
                    }
                }
                continue;
            }
            let (family_value, family_id) =
                bridge::family_binding(plan, Some(fonts), &binding, &value);
            let styled = if let Some(id) = family_id {
                bridge::set_runtime_font_style(
                    patch,
                    &binding,
                    id,
                    plan.stacks.len() + fonts.borrow().names().len(),
                )
            } else {
                bridge::set_binding_style(patch, &binding, family_value, plan)
            };
            if let Ok(style) = styled {
                if !binding.written {
                    patch.written.clear(style);
                }
                match style {
                    StyleId::Animation => {
                        let _ = sites.keyframes.resolve(&mut patch.animation);
                    }
                    StyleId::ExitAnimation => {
                        let _ = sites.keyframes.resolve(&mut patch.rare.exit_animation);
                    }
                    StyleId::ViewTransitionNew => {
                        let _ = sites.keyframes.resolve(&mut patch.rare.view_transition_new);
                    }
                    StyleId::ViewTransitionOld => {
                        let _ = sites.keyframes.resolve(&mut patch.rare.view_transition_old);
                    }
                    _ => {}
                }
            }
        }
    }
}

impl NodeInst {
    /// Apply or restore any `Plan.media` style rows on this node when mounting, crossing
    /// a viewport-width breakpoint, or re-theming.
    pub(super) fn emit_media(
        &mut self,
        u: &mut Update<'_>,
        frames: &[Frame],
        patch: &mut Option<Box<StyleProps>>,
        fresh: bool,
        retheme: bool,
    ) -> Result<(), InstanceError> {
        let plan = u.env.plan;
        let media_rows = plan.media_for(self.node);
        if media_rows.is_empty() {
            return Ok(());
        }
        let next: Vec<bool> = media_rows
            .iter()
            .map(|m| m.matches(u.viewport_width))
            .collect();
        let unchanged = !fresh
            && !retheme
            && self
                .rare
                .as_ref()
                .is_some_and(|r| r.media_mask.as_slice() == next.as_slice());
        if unchanged {
            return Ok(());
        }
        if u.discard {
            self.rare().media_mask = next;
            return Ok(());
        }

        // Collect all StyleIds touched by any `@media` block on this node, in order.
        let mut touched: Vec<u16> = Vec::new();
        for m in media_rows {
            for b in m.bindings.iter() {
                let id = plan.binding(b).id;
                if !touched.contains(&id) {
                    touched.push(id);
                }
            }
        }

        let row = plan.node(self.node);
        let themed_plan = !plan.theme.is_empty();
        for style_id in touched {
            let Some(style) = StyleId::from_bit(style_id as u32) else {
                continue;
            };
            // Start with the node's base binding for this StyleId (if any).
            let mut winner: Option<(BindingsRow, Value)> = None;
            for i in 0..row.bindings.len as usize {
                let b = BindingsId(row.bindings.start + i as u32);
                let binding = plan.binding(b);
                if binding.kind == BindingKind::Style && binding.id == style_id {
                    if let Some(v) = self.emitted(plan, u.sites, i) {
                        if !matches!(v, Value::Option(None)) {
                            winner = Some((binding, v));
                        }
                    }
                }
            }
            // Overlay every matching `@media` block in source cascade order.
            let mut overridden_by_media = false;
            for (k, m) in media_rows.iter().enumerate() {
                if !next[k] {
                    continue;
                }
                for b in m.bindings.iter() {
                    let binding = plan.binding(b);
                    if binding.kind == BindingKind::Style && binding.id == style_id {
                        let cached = u.sites.constants.borrow().get(&b.0).cloned();
                        let val = match cached {
                            Some(v) => Some(v),
                            None => match self.eval_row(u, b, frames)? {
                                super::Evaluated::Value(v) => {
                                    u.sites.constants.borrow_mut().insert(b.0, v.clone());
                                    Some(v)
                                }
                                super::Evaluated::Trapped { .. } => None,
                            },
                        };
                        if let Some(v) = val {
                            winner = Some((binding, v));
                            overridden_by_media = true;
                        }
                    }
                }
            }
            // On a fresh mount with no matching media rule for this property, the base loop
            // already emitted the base binding (if any).
            if fresh && !overridden_by_media {
                continue;
            }
            match winner {
                None => {
                    if let Some(p) = patch.as_mut() {
                        p.clear(StyleMask::of(style));
                    }
                    u.ops.push(Op::ClearStyle {
                        id: self.view,
                        mask: StyleMask::of(style),
                        written: false,
                    });
                    if themed_plan {
                        u.ids.theme.drop_row(self.view, style);
                    }
                }
                Some((binding, value))
                    if matches!(value, Value::Option(None))
                        || bridge::unsets(binding.id, &value) =>
                {
                    if let Some(p) = patch.as_mut() {
                        p.clear(StyleMask::of(style));
                        if binding.written && !matches!(value, Value::Option(None)) {
                            p.written.set(style);
                        }
                    }
                    u.ops.push(Op::ClearStyle {
                        id: self.view,
                        mask: StyleMask::of(style),
                        written: binding.written && !matches!(value, Value::Option(None)),
                    });
                    if themed_plan {
                        u.ids.theme.drop_row(self.view, style);
                    }
                }
                Some((binding, value)) => {
                    let p = patch.get_or_insert_with(Box::default);
                    let (family_value, family_id) =
                        bridge::family_binding(plan, u.fonts.as_deref(), &binding, &value);
                    exact_kernel::style::theme::take_named();
                    let styled = if let Some(id) = family_id {
                        if themed_plan {
                            u.ids.theme.drop_row(self.view, style);
                        }
                        bridge::set_runtime_font_style(
                            p,
                            &binding,
                            id,
                            plan.stacks.len()
                                + u.fonts.as_deref().map_or(0, |f| f.borrow().names().len()),
                        )
                    } else {
                        bridge::set_binding_style(p, &binding, family_value, plan)
                    };
                    let tokens = exact_kernel::style::theme::take_named();
                    if let Ok(resolved_style) = styled {
                        match binding.written {
                            true => p.written.set(resolved_style),
                            false => p.written.clear(resolved_style),
                        }
                        if themed_plan {
                            if tokens != 0 {
                                u.ids.theme.put(
                                    self.view,
                                    super::theme::ThemedRow {
                                        style: resolved_style,
                                        text: value,
                                        tuple: self.tuple,
                                        written: binding.written,
                                        implied: false,
                                        tokens,
                                    },
                                );
                            } else {
                                u.ids.theme.drop_row(self.view, resolved_style);
                            }
                        }
                        match resolved_style {
                            StyleId::Animation => {
                                let _ = u.sites.keyframes.resolve(&mut p.animation);
                            }
                            StyleId::ExitAnimation => {
                                let _ = u.sites.keyframes.resolve(&mut p.rare.exit_animation);
                            }
                            StyleId::ViewTransitionNew => {
                                let _ = u.sites.keyframes.resolve(&mut p.rare.view_transition_new);
                            }
                            StyleId::ViewTransitionOld => {
                                let _ = u.sites.keyframes.resolve(&mut p.rare.view_transition_old);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        self.rare().media_mask = next;
        Ok(())
    }
}
