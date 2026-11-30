//! Static `@media` CSS rule projection and deduplication for the web JS target
//! (LLP 1048.003 D3, reopened 2026-11-30, expo/exact#2256).

use exact_kernel::{StyleId, StyleProps};
use exact_plan::{NodesId, Plan};
use exact_runner::bridge;
use exact_web::host::template::Parts;
use std::collections::HashMap;
use std::fmt::Write;

/// Deduplicated table of `@media` rule sets emitted into `app.css` after `.cN`
/// and before `:hover` / `:focus-visible` looks.
#[derive(Default)]
pub(crate) struct Table {
    sets: Vec<(Vec<(String, String)>, bool)>,
    index: HashMap<(Vec<(String, String)>, bool), usize>,
}

impl Table {
    /// Intern a node's media rules, returning the 1-based `data-exact-media` id when non-empty.
    pub(crate) fn intern(&mut self, rules: &[(String, String)], is_root: bool) -> Option<usize> {
        let entries: Vec<(String, String)> = rules
            .iter()
            .filter(|(_, decls)| !decls.is_empty())
            .cloned()
            .collect();
        if entries.is_empty() {
            return None;
        }
        let key = (entries, is_root);
        let at = match self.index.get(&key) {
            Some(at) => *at,
            None => {
                let at = self.sets.len();
                self.sets.push(key.clone());
                self.index.insert(key, at);
                at
            }
        };
        Some(at + 1)
    }

    /// Emit all `@media` blocks in source cascade order.
    pub(crate) fn css(&self) -> String {
        let mut out = String::new();
        for (i, (entries, is_root)) in self.sets.iter().enumerate() {
            let id = i + 1;
            for (cond, decls) in entries {
                if decls.is_empty() {
                    continue;
                }
                let _ = write!(
                    out,
                    "@media {cond}{{#exact-root#exact-root [data-exact-media=\"{id}\"]{{{decls}}}}}"
                );
                if *is_root {
                    let canvas = crate::canvas::rule(decls);
                    if !canvas.is_empty() {
                        let _ = write!(out, "@media {cond}{{{canvas}}}");
                    }
                }
            }
        }
        out
    }
}

/// Whether node `i` has any dynamic binding (excluding text-only when `only_text`) or `@media` rule.
pub(crate) fn has_dynamic_or_media(plan: &Plan, i: usize, only_text: bool) -> bool {
    !plan.media_for(NodesId(i as u32)).is_empty()
        || plan
            .nodes
            .get(i)
            .unwrap()
            .bindings
            .iter()
            .map(|b| plan.binding(b))
            .any(|b| {
                crate::style::literal(plan, plan.code(b.expr)).is_none()
                    && !(only_text
                        && b.kind == exact_plan::BindingKind::Prop
                        && b.id == exact_kernel::PropId::Text as u16)
                    && (only_text || b.kind == exact_plan::BindingKind::Style)
            })
}

/// Populate `parts.media` for plan node `node_idx` from `plan.media`, lowering each rule's
/// literal style rows through `exact_web::css::css_text_relative` (preserving theme sentinels
/// for `modes.rs` substitution and explicit CSS-wide keywords like `unset`).
pub(crate) fn populate(plan: &Plan, node_idx: usize, parts: &mut Parts) -> Result<(), String> {
    let rows = plan.media_for(NodesId(node_idx as u32));
    if rows.is_empty() {
        return Ok(());
    }
    let fonts = exact_web::host::template::font_names(plan);
    let keyframes = bridge::keyframes(plan);
    for m in rows {
        let mut patch = StyleProps::default();
        let mut clears = String::new();
        for row in m.bindings.iter().map(|b| plan.binding(b)) {
            let v = crate::style::literal(plan, plan.code(row.expr))
                .ok_or_else(|| format!("node {node_idx}: `@media` row must be literal"))?;
            if bridge::unsets(row.id, &v) {
                if let Some(style) = StyleId::from_bit(row.id as u32) {
                    let kw = v.as_str().unwrap_or("unset");
                    let _ = write!(clears, "{}:{kw};", crate::style::css_property(style));
                }
                continue;
            }
            bridge::set_binding_style(&mut patch, &row, &v, plan)
                .map_err(|e| format!("node {node_idx}: `@media` style error: {e:?}"))?;
        }
        let _ = keyframes.resolve(&mut patch.animation);
        let _ = keyframes.resolve(&mut patch.rare.exit_animation);
        let mut css = exact_web::css::css_text_relative(&patch, &fonts).0;
        css.push_str(&clears);
        parts.media.push((m.to_css(), css));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn emits_deduplicated_media_css_after_base_before_hover_with_root_canvas_and_unset() {
        let plan = contract::compile(
            r##"component App
  view
    column testId="root" background-color="#ffffff" padding=12
      @media (min-width: 900px)
        background-color="#111111"
        padding=32
      button testId="a" background-color="#222222" padding-left=8
        @media (min-width: 900px)
          padding-left=24
          border-left-width="unset"
        :hover
          background-color="#333333"
        text "A"
      button testId="b" background-color="#222222" padding-left=8
        @media (min-width: 900px)
          padding-left=24
          border-left-width="unset"
        :hover
          background-color="#333333"
        text "B"
"##,
        )
        .unwrap();
        let out = crate::emit::emit(&plan, false, false).unwrap();
        let base_at = out
            .css
            .find("#exact-root#exact-root{.c")
            .expect("base class block");
        let media_at = out
            .css
            .find("@media (min-width:900px){#exact-root#exact-root [data-exact-media=\"1\"]")
            .expect("media rule for root");
        let hover_at = out.css.find(":hover").expect("hover look rule");
        assert!(
            base_at < media_at,
            "media must follow base classes: {}",
            out.css
        );
        assert!(
            media_at < hover_at,
            "media must precede :hover looks: {}",
            out.css
        );
        // Root background-color mirrors onto :root canvas rule inside @media.
        assert!(
            out.css.contains(
                "@media (min-width:900px){:root{--exact-root-background:rgba(17,17,17,1);}}"
            ),
            "root canvas mirror missing: {}",
            out.css
        );
        // Two buttons with identical media rules share data-exact-media="2" (no "3").
        assert!(
            out.css.contains("[data-exact-media=\"2\"]")
                && !out.css.contains("[data-exact-media=\"3\"]"),
            "media rule sets should deduplicate: {}",
            out.css
        );
        // `unset` emits an explicit CSS declaration.
        assert!(
            out.css.contains("border-left-width:unset;"),
            "unset declaration missing: {}",
            out.css
        );
    }

    #[test]
    fn substitutes_theme_tokens_inside_media_rules() {
        let plan = contract::compile(
            r##"theme
  surface = "light-dark(#ffffff, #101010)"
  accent = "light-dark(#0055cc, #66aaff)"

component App
  view
    box testId="panel" background-color="surface"
      @media (min-width: 900px)
        background-color="accent"
      text "Themed"
"##,
        )
        .unwrap();
        let out = crate::emit::emit(&plan, false, false).unwrap();
        assert!(
            out.css.contains(
                "@media (min-width:900px){#exact-root#exact-root [data-exact-media=\"1\"]"
            ),
            "media rule missing: {}",
            out.css
        );
        assert!(
            out.css.contains("light-dark(") || out.css.contains("var(--"),
            "theme token resolution missing: {}",
            out.css
        );
    }
}
