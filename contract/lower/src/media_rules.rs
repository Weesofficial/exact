//! Width media rules (`@media`, LLP 1048.003 D3, reopened 2026-11-30, expo/exact#2256):
//! extract `@media <query> <prop>` rows from an element's attributes, validate that they
//! target literal CSS style properties without colliding with computed base bindings on the
//! same property, and lower them into `Plan.media` in source cascade order.

use crate::tags::{self, AttrTarget};
use crate::{err, FontUse, LowerError, Lowerer, Scope};
use contract_syntax::media::{media_of, WidthQuery};
use contract_syntax::{Attr, Expr};
use exact_kernel::StyleId;
use exact_plan::{BindingKind, BindingsRow};
use std::collections::BTreeSet;

pub(crate) type LoweredMediaRule = (u8, f64, f64, Vec<BindingsRow>);

/// One `@media` block's normalized width query and its unwrapped style attributes.
pub(crate) struct MediaBlock {
    pub query: WidthQuery,
    pub canonical: String,
    pub attrs: Vec<Attr>,
}

/// Whether `name` with `value` is a CSS style property admitted inside `@media`.
pub(crate) fn is_admitted_style(name: &str, value: &Expr) -> bool {
    matches!(
        tags::attr_valued(name, value),
        Some(AttrTarget::Styles(_) | AttrTarget::Flex | AttrTarget::Shorthand)
    )
}

/// Separate `@media` attributes from base/`:state`/`::part` attributes, grouping contiguous
/// runs of the same canonical query so `class=`'s media blocks precede the element's own
/// in CSS cascade order. Returns `(non_media, blocks, updated_class_len)`.
pub(crate) fn extract(
    attrs: &[Attr],
    class_len: usize,
) -> Result<(Vec<Attr>, Vec<MediaBlock>, usize), LowerError> {
    let mut base = Vec::with_capacity(attrs.len());
    let mut blocks: Vec<MediaBlock> = Vec::new();
    let mut class_media = 0usize;
    for (idx, a) in attrs.iter().enumerate() {
        let Some((query_str, prop)) = media_of(&a.name) else {
            base.push(a.clone());
            continue;
        };
        if idx < class_len {
            class_media += 1;
        }
        let Some(query) = WidthQuery::parse_canonical(query_str) else {
            return err(
                "lower-media-query",
                format!("invalid `@media` query `{query_str}`"),
                a.span,
            );
        };
        if !matches!(
            a.value,
            Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::None(_)
        ) {
            return err(
                "lower-media-value",
                format!(
                    "`{prop}` inside `@media {query_str}` must be a literal constant so static pages (`render=build`) can emit CSS `@media` rules without JavaScript"
                ),
                a.span,
            );
        }
        if !is_admitted_style(prop, &a.value) {
            return err(
                "lower-media-attr",
                format!(
                    "`{prop}` cannot be used inside `@media {query_str}`: `@media` sets CSS style properties only{}",
                    crate::lint::css_hint(prop).unwrap_or_default()
                ),
                a.span,
            );
        }
        let unwrapped = Attr {
            name: prop.to_string(),
            ..a.clone()
        };
        if let Some(last) = blocks.last_mut().filter(|b| b.canonical == query_str) {
            last.attrs.push(unwrapped);
        } else {
            blocks.push(MediaBlock {
                query,
                canonical: query_str.to_string(),
                attrs: vec![unwrapped],
            });
        }
    }
    Ok((base, blocks, class_len.saturating_sub(class_media)))
}

impl Lowerer<'_> {
    /// Lower an element's extracted `@media` blocks into `Plan.media` tuples, refusing
    /// any style property that is also dynamically computed on the same element's base.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn lower_media_blocks(
        &mut self,
        tag: &str,
        blocks: &[MediaBlock],
        base_bindings: &[BindingsRow],
        scope: &Scope,
        locals: u16,
        font: &[FontUse],
    ) -> Result<Vec<LoweredMediaRule>, LowerError> {
        if blocks.is_empty() {
            return Ok(Vec::new());
        }
        let computed_base: BTreeSet<u16> = base_bindings
            .iter()
            .filter(|b| b.kind == BindingKind::Style && !self.b.is_literal_code(b.expr))
            .map(|b| b.id)
            .collect();
        let mut out = Vec::with_capacity(blocks.len());
        for block in blocks {
            let mut m_bindings = Vec::new();
            for a in &block.attrs {
                let before = m_bindings.len();
                let (mut handlers, mut surface) = (Vec::new(), None);
                self.attr(
                    tag,
                    None,
                    a,
                    scope,
                    locals,
                    &mut m_bindings,
                    &mut handlers,
                    &mut surface,
                    font,
                )?;
                if !handlers.is_empty() || surface.is_some() {
                    return err(
                        "lower-media-attr",
                        format!(
                            "`{}` cannot be used inside `@media {}`: `@media` sets CSS style properties only",
                            a.name, block.canonical
                        ),
                        a.span,
                    );
                }
                for b in &m_bindings[before..] {
                    if b.kind != BindingKind::Style {
                        return err(
                            "lower-media-attr",
                            format!(
                                "`{}` cannot be used inside `@media {}`: `@media` sets CSS style properties only",
                                a.name, block.canonical
                            ),
                            a.span,
                        );
                    }
                    if computed_base.contains(&b.id) {
                        let css_name =
                            StyleId::from_bit(b.id as u32).map_or(a.name.as_str(), |s| s.name());
                        return err(
                            "lower-media-dynamic",
                            format!(
                                "`{css_name}` is both computed on this element and set in `@media {}`: in CSS an inline style beats `@media`, so make the base value static or compute the breakpoint with `exactViewport()`",
                                block.canonical
                            ),
                            a.span,
                        );
                    }
                }
            }
            if !m_bindings.is_empty() {
                let (flags, min_px, max_px) = block.query.to_flags();
                out.push((flags, min_px, max_px, m_bindings));
            }
        }
        Ok(out)
    }
}
