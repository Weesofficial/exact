//! The paint that each declaration prepares, and how its bound values reach the core.
use super::{
    corner_index, degrees, may_read_body, preview_filter, translate_kind, BodyReads, Literal, Op,
    PaintOp, PaintRows, PaintValue, Source, PAGE_SIZE,
};
use crate::{paint_field::PaintField, Declaration};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use exact_core::{CoreFault, CoreSession, SlotId, Turn};
use exact_plan::{BindingKind, BindingsRow, NodesId, Plan, Value};

impl PaintRows {
    pub(super) fn ensure(&self, plan: &Plan, declaration: u32) -> u64 {
        let cached = self.cache.borrow().tag(declaration);
        if cached != 0 {
            return cached;
        }
        if declaration as usize >= plan.nodes.len()
            || plan.node(NodesId(declaration)).bindings.is_empty()
        {
            return 1;
        }
        let mut cache = self.cache.borrow_mut();
        let tag = (self.prepare_node)(self, plan, &mut cache, declaration);
        let page = declaration as usize / PAGE_SIZE;
        if cache.pages.len() <= page {
            cache.pages.resize_with(page + 1, || None);
        }
        cache.pages[page].get_or_insert_with(|| Box::new([0; PAGE_SIZE]))
            [declaration as usize % PAGE_SIZE] = tag;
        tag
    }

    pub(crate) fn warm(&self, plan: &Plan, order: &[NodesId]) {
        for id in order {
            self.ensure(plan, id.0);
        }
    }

    pub(crate) fn has_any_row(&self, plan: &Plan) -> bool {
        let mut cache = self.cache.borrow_mut();
        (0..plan.nodes.len() as u32).any(|id| (self.prepare_node)(self, plan, &mut cache, id) >= 2)
    }

    #[cfg(any(test, not(exact_core_no_std)))]
    pub(crate) fn reads_body(&self, plan: &Plan, id: u32) -> bool {
        self.body_dependency(plan, id, &mut BodyReads::new())
    }

    fn body_dependency(&self, plan: &Plan, id: u32, cold: &mut BodyReads) -> bool {
        if !self.has_corner || id as usize >= plan.nodes.len() {
            return false;
        }
        let cache = self.cache.borrow();
        let tag = cache.tag(id);
        if tag != 0 {
            let reads = |i| matches!(self.ops.get(i), Some(Op::RootScalar(_)));
            return cache.slice(tag).is_some_and(|sources| {
                sources.iter().any(|source| match *source {
                    Source::Fixed(i) => reads(i),
                    Source::Choice(_, at) => cache.choices[at as usize].ops.clone().any(reads),
                    Source::Dynamic(ordinal) => corner_index(ordinal).is_some(),
                    Source::Translate(..) => false,
                })
            });
        }
        drop(cache);
        (self.reads_body_cold)(self, plan, id, cold)
    }

    pub(super) fn link_body_paint(&self, plan: &Plan, core: &mut CoreSession, order: &[NodesId]) {
        // Repeated declarations share their operands. Keep just the dependency
        // decision for this scan, so dormant nodes need no permanent paint rows.
        let mut cold = BodyReads::new();
        let declarations: Box<[u32]> = (0..plan.nodes.len() as u32)
            .filter(|&id| {
                plan.node(NodesId(id)).bindings.iter().any(|b| {
                    let b = plan.binding(b);
                    b.kind == BindingKind::Style && may_read_body(plan, b)
                }) && self.body_dependency(plan, id, &mut cold)
            })
            .collect();
        if declarations.is_empty() {
            core.clear_body_paint();
            return;
        }
        let slots: Box<[u32]> = order
            .iter()
            .enumerate()
            .filter_map(|(i, id)| {
                declarations
                    .binary_search(&id.0)
                    .is_ok()
                    .then_some(i as u32)
            })
            .collect();
        core.link_body_paint(move |slot, declaration| match declaration {
            Some(id) => declarations.binary_search(&id).is_ok(),
            None => slots.binary_search(&slot).is_ok(),
        });
    }

    pub(crate) fn has_regional(&self) -> bool {
        self.mounted || self.dynamic
    }

    pub(crate) fn regional_choice(
        &self,
        plan: &Plan,
        declaration: u32,
        ordinal: u16,
        value: Literal<'_>,
    ) -> Option<u32> {
        let tag = self.ensure(plan, declaration);
        let cache = self.cache.borrow();
        if let Some(c) = cache.choice_for(tag, ordinal) {
            return match value {
                Literal::Number(n) => cache.keys.number(c, n),
                Literal::Str(s) => cache.keys.string(c, s),
                Literal::Bool(_) => None,
            };
        }
        let binding = *cache.dynamic_bindings.get(&(declaration, ordinal))?;
        drop(cache);
        let val = match value {
            Literal::Number(n) => Value::Number(n),
            Literal::Str(s) => Value::str(s),
            Literal::Bool(b) => Value::Bool(b),
        };
        self.intern_binding(plan, &binding, &val)
    }

    pub(super) fn intern_binding(
        &self,
        plan: &Plan,
        binding: &BindingsRow,
        value: &Value,
    ) -> Option<u32> {
        if !self.dynamic {
            return None;
        }
        let (id, written) = (binding.id, binding.written);
        // A drag can produce a new angle every frame. Keep its bits on the row
        // so neither the intern table nor a design reload owns the sample.
        if id == crate::vocab::StyleId::Rotate as u16 {
            let Value::Number(n) = value else { return None };
            return degrees(*n).map(f32::to_bits);
        }
        let parse = || {
            let decl = match value {
                Value::Option(None) if id == crate::vocab::StyleId::Animation as u16 => {
                    Declaration::EmptyAnim(false)
                }
                Value::Option(None) if id == crate::vocab::StyleId::ExitAnimation as u16 => {
                    Declaration::EmptyAnim(true)
                }
                Value::Option(None) => Declaration::Clear,
                _ => (self.parse)(plan, binding, value)?,
            };
            if preview_filter(id) {
                return match decl {
                    Declaration::Paint(PaintOp {
                        field: PaintField::ForegroundBlur,
                        value: PaintValue::Points(bits),
                        ..
                    }) => Some(bits),
                    Declaration::Clear => Some(u32::MAX),
                    _ => None,
                };
            }
            self.dynamic_ops.push(Op::from(decl)?)
        };
        let mut cache = self.cache.borrow_mut();
        let scalar = match value {
            Value::Option(None) => None,
            Value::Number(n) => Some(n.to_bits()),
            _ => {
                let text = value.as_str()?;
                let strings = cache.dynamic_strings.entry((id, written)).or_default();
                if let Some(&idx) = strings.get(text) {
                    return Some(idx);
                }
                let idx = parse()?;
                strings.insert(Box::from(text), idx);
                return Some(idx);
            }
        };
        let key = (id, written, scalar);
        if let Some(&idx) = cache.dynamic_scalars.get(&key) {
            return Some(idx);
        }
        let idx = parse()?;
        cache.dynamic_scalars.insert(key, idx);
        Some(idx)
    }

    pub(crate) fn publish_host_style(
        &self,
        plan: &Plan,
        declaration: u32,
        field: u16,
        value: &Value,
        turn: &mut Turn<'_>,
        site: SlotId,
    ) -> Result<(), CoreFault> {
        if let Some(kind) = translate_kind(field) {
            self.ensure(plan, declaration);
            let cache = self.cache.borrow();
            if let Some(b) = cache.dynamic_bindings.get(&(declaration, field)) {
                return self.publish_translate(plan, b, field, kind, value, turn, site, None);
            }
        }
        let idx = self
            .choice_index(plan, declaration, field, value)
            .ok_or(CoreFault::InvalidPlan)?;
        turn.set_style_choice(site, field, idx)
    }

    pub(super) fn publish_translate(
        &self,
        plan: &Plan,
        binding: &BindingsRow,
        ordinal: u16,
        kind: PaintField,
        value: &Value,
        turn: &mut Turn<'_>,
        site: SlotId,
        journal: Option<(&mut Vec<String>, u32)>,
    ) -> Result<(), CoreFault> {
        let clear = |turn: &mut Turn<'_>| {
            if kind == PaintField::TranslateZ {
                turn.clear_style_choice(site, ordinal)
            } else {
                turn.clear_style_choice_pair(site, ordinal)
            }
        };
        if matches!(value, Value::Option(None)) {
            return clear(turn);
        }
        if let Some(text) = value.as_str() {
            if text
                .trim_matches(['\t', '\n', '\u{c}', '\r', ' '])
                .eq_ignore_ascii_case("none")
            {
                return clear(turn);
            }
            if let Some((px, pct, z)) = crate::computed::parse_translate_parts_open(text) {
                if kind == PaintField::TranslateZ {
                    return turn.set_style_choice(site, ordinal, z.to_bits());
                }
                let pair = if kind == PaintField::Translate {
                    px
                } else {
                    pct
                };
                return turn.set_style_choice_pair(site, ordinal, pair.map(f32::to_bits));
            }
        }
        if !self.dynamic {
            return Err(CoreFault::InvalidPlan);
        }
        let Some(decl) = (self.parse)(plan, binding, value) else {
            value.as_str().ok_or(CoreFault::InvalidPlan)?;
            if let (PaintField::Translate, Some((journal, view))) = (kind, journal) {
                journal.push(format!("view {view}: invalid translate value; unset"));
            }
            return clear(turn);
        };
        match decl {
            Declaration::Clear => clear(turn),
            Declaration::Paint(op) if op.field == kind => match op.value {
                PaintValue::Pair(pair) if kind != PaintField::TranslateZ => {
                    turn.set_style_choice_pair(site, ordinal, pair)
                }
                PaintValue::Points(z) if kind == PaintField::TranslateZ => {
                    turn.set_style_choice(site, ordinal, z)
                }
                _ => Err(CoreFault::InvalidPlan),
            },
            _ => Err(CoreFault::InvalidPlan),
        }
    }

    pub(crate) fn choice_index(
        &self,
        plan: &Plan,
        declaration: u32,
        field: u16,
        value: &Value,
    ) -> Option<u32> {
        let tag = self.ensure(plan, declaration);
        let cache = self.cache.borrow();
        if let Some(choice) = cache.choice_for(tag, field) {
            return cache.keys.index(choice, value);
        }
        let binding = *cache.dynamic_bindings.get(&(declaration, field))?;
        drop(cache);
        self.intern_binding(plan, &binding, value)
    }
}
