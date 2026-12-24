//! Build-time CSS normalization, shorthand collapsing, JS style literal folding,
//! and publication-wide static CSS class deduplication.
use crate::events::Template;
use crate::{plan::Plan, projection::styles, viewport_pointer};
use exact_kernel_style::StyleId;
use exact_plan::{BindingKind, NodesId};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Format a CSS numeric value without `f32 -> f64` widening noise or `-0`.
pub(crate) fn fmt_css_num(n: impl Into<f64>) -> String {
    let n = n.into();
    if n == 0.0 {
        return "0".into();
    }
    let f = n as f32;
    if f64::from(f) == n {
        format!("{f}")
    } else {
        format!("{n}")
    }
}

fn literal_css(parts: &[String]) -> Option<String> {
    parts
        .iter()
        .map(|part| serde_json::from_str::<String>(part).ok())
        .collect()
}

/// Quote adjacent literals together, including an explicit empty string.
fn style_expression(parts: Vec<String>, mut pending: Option<String>) -> String {
    let mut terms = Vec::new();
    for part in parts {
        if let Ok(lit) = serde_json::from_str::<String>(&part) {
            pending.get_or_insert_default().push_str(&lit);
        } else {
            if let Some(css) = pending.take() {
                terms.push(crate::resource::quote(&css));
            }
            terms.push(part);
        }
    }
    if let Some(css) = pending {
        terms.push(crate::resource::quote(&css));
    }
    terms.join("+")
}

/// A split template can remount a row in a document without the original page's class rule.
pub(crate) fn can_share_class(plan: &Plan, site: NodesId, census: &crate::census::Census) -> bool {
    census.css_sheet.enabled
        && census.inline_ground != Some(site)
        && !(census.split_regions && plan.node(site).arm.is_some())
}

#[derive(PartialEq)]
pub(crate) enum Hoist {
    None,
    Site,
    Prefix,
}

/// The animation shorthand resets both longhands. Keep them in the ordered
/// suffix when the shorthand can change or development keeps source order.
pub(crate) fn follows_animation(plan: &Plan, site: usize, style: StyleId) -> bool {
    matches!(style, StyleId::AnimationTimeline | StyleId::AnimationRange)
        && crate::mode::style(plan, &plan.node(NodesId(site as u32)), StyleId::Animation)
            .is_some_and(|b| {
                plan.facts.development || !exact_plan::bytecode::is_literal(plan, plan.code(b.expr))
            })
}

/// Compute the same class boundary for initial HTML and live templates.
/// Even omitted rows can prevent a shorthand from absorbing a live edge.
pub(crate) fn class_split(
    plan: &Plan,
    site: usize,
    tag: &str,
    pointer: &viewport_pointer::Sheet,
) -> (BTreeSet<StyleId>, Hoist) {
    let mut excluded = BTreeSet::new();
    let mut hoist = Hoist::Site;
    let node = plan.node(NodesId(site as u32));
    for id in node.bindings.iter() {
        let b = plan.binding(id);
        if b.kind != BindingKind::Style || crate::mode::pin(&b) {
            continue;
        }
        let Some(style) = StyleId::from_bit(b.id.into()) else {
            continue;
        };
        let separate = pointer.binding(id.0) || crate::resource::link_color(plan, &b, tag);
        if !separate
            && exact_plan::bytecode::is_literal(plan, plan.code(b.expr))
            && !follows_animation(plan, site, style)
        {
            continue;
        }
        excluded.insert(style);
        if !crate::projection::nodes::keep_style(tag, b.id, b.written) {
            continue;
        }
        if separate {
            hoist = Hoist::None;
        } else if hoist == Hoist::Site {
            hoist = Hoist::Prefix;
        }
    }
    if hoist == Hoist::Prefix
        && (crate::mode::retained(plan) || exact_plan_kernel_helpers::bridge::tuples(plan) > 1)
    {
        hoist = Hoist::None;
    }
    (excluded, hoist)
}

fn split_declarations(css: &str) -> Vec<(&str, &str)> {
    let mut depth = 0u32;
    let mut quote = None;
    let mut escaped = false;
    css.split(|ch| {
        if let Some(end) = quote {
            if !escaped && ch == end {
                quote = None;
            }
            escaped = !escaped && ch == '\\';
        } else {
            match ch {
                '\'' | '"' => quote = Some(ch),
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ';' => return depth == 0,
                _ => {}
            }
        }
        false
    })
    .filter_map(|decl| decl.split_once(':'))
    .map(|(key, value)| (key.trim(), value.trim()))
    .collect()
}

fn four_edge_short(t: &str, r: &str, b: &str, l: &str) -> String {
    if t == r && r == b && b == l {
        t.into()
    } else if t == b && r == l {
        format!("{t} {r}")
    } else if r == l {
        format!("{t} {r} {b}")
    } else {
        format!("{t} {r} {b} {l}")
    }
}

fn prop_order(prop: &str) -> usize {
    let lookup = match prop {
        "padding" => "padding-top",
        "margin" => "margin-top",
        "border-radius" => "border-top-left-radius",
        "gap" => "row-gap",
        other => other,
    };
    styles::STYLES
        .iter()
        .position(|(_, css_name, _)| *css_name == lookup)
        .unwrap_or(usize::MAX)
}

/// Normalize static CSS declarations: keep `prefix` (RESET / default_css) verbatim
/// in front, collapse complete static 4-edge shorthands and equal `row-gap`+`column-gap`
/// in `body` (skipping any `excluded` dynamic/pointer-owned properties), and order
/// authored declarations canonically by `StyleId` bit order so SSR HTML and live JS
/// always emit byte-identical CSS strings.
pub(crate) fn normalize_css(prefix: &str, body: &str, excluded: &BTreeSet<StyleId>) -> String {
    if body.is_empty() {
        return prefix.into();
    }
    use contract_lower::{style_names::STYLE_NAMES, tags::AttrTarget};
    use exact_kernel_style::StyleId::*;
    use std::borrow::Cow;

    // Keep Contract's expansion order for each four-edge shorthand.
    const GROUPS: [(&str, [StyleId; 4], [&str; 4]); 3] = {
        let mut groups = [("", [Width; 4], [""; 4]); 3];
        let mut names = STYLE_NAMES;
        let mut n = 0;
        while let [(name, _, target), rest @ ..] = names {
            names = rest;
            if !matches!(name.as_bytes(), b"padding" | b"margin" | b"border-radius") {
                continue;
            }
            let AttrTarget::Styles([a, b, c, d]) = target else {
                panic!("expected four edge styles")
            };
            let ids = [*a, *b, *c, *d];
            let mut keys = [""; 4];
            let mut edge = 0;
            while edge < 4 {
                keys[edge] = styles::css_name(ids[edge]);
                edge += 1;
            }
            groups[n] = (name, ids, keys);
            n += 1;
        }
        assert!(n == groups.len());
        groups
    };

    fn last<'a>(decls: &[(&str, &'a str)], key: &str) -> Option<&'a str> {
        decls.iter().rev().find(|(k, _)| *k == key).map(|&(_, v)| v)
    }

    let mut decls = split_declarations(body);
    let mut collapsed: Vec<(usize, &str, Cow<'_, str>)> = Vec::with_capacity(decls.len());
    // The last declaration wins for a collapsed longhand. Keep duplicates in
    // source order when a group stays expanded.
    for (name, ids, keys) in GROUPS {
        if decls.len() < 4 {
            break;
        }
        if ids.iter().any(|id| excluded.contains(id)) {
            continue;
        }
        let [Some(t), Some(r), Some(b), Some(l)] = keys.map(|key| last(&decls, key)) else {
            continue;
        };
        if name == "border-radius" && [t, r, b, l].iter().any(|v| v.contains('/')) {
            continue;
        }
        decls.retain(|(k, _)| !keys.contains(k));
        collapsed.push((prop_order(name), name, four_edge_short(t, r, b, l).into()));
    }
    if !excluded.contains(&RowGap) && !excluded.contains(&ColumnGap) {
        let keys = ["row-gap", "column-gap"];
        if let [Some(row), Some(column)] = keys.map(|key| last(&decls, key)) {
            if row == column {
                decls.retain(|(k, _)| !keys.contains(k));
                collapsed.push((prop_order("gap"), "gap", row.into()));
            }
        }
    }
    for (k, v) in decls {
        collapsed.push((prop_order(k), k, v.into()));
    }
    collapsed.sort_by_key(|(ord, _, _)| *ord);

    let mut out = String::with_capacity(prefix.len() + body.len());
    out.push_str(prefix);
    for (_, k, v) in collapsed {
        out.push_str(k);
        out.push(':');
        out.push_str(&v);
        out.push(';');
    }
    out
}

fn base36_class(n: usize) -> String {
    let mut name = if n < 36 {
        String::from("e")
    } else {
        base36_class(n / 36)
    };
    name.push(char::from_digit((n % 36) as u32, 36).unwrap());
    name
}

struct Entry {
    css: Arc<str>,
    uses: usize,
    docs: BTreeSet<usize>,
    class_name: Option<String>,
}

/// Publication-wide static CSS class table.
#[derive(Default)]
pub(crate) struct Sheet {
    pub(crate) enabled: bool,
    mark: String,
    slot: String,
    finalized: bool,
    named: bool,
    current_doc: usize,
    index: BTreeMap<Arc<str>, usize>,
    entries: Vec<Entry>,
    /// Token ids from sheets projected on other threads (`merge`).
    base: usize,
    aliases: BTreeMap<usize, usize>,
}

impl Sheet {
    // HTML escapes the ampersand and JSON escapes the control, including
    // in values such as snapshot replies that never enter the plan.
    const MARKS: &str = "\x1d\x1e\x1f\x1c\x01\x02\x03\x04";

    pub(crate) fn init_for_build(
        &mut self,
        plan: &Plan,
        options: &crate::Build,
        embed: bool,
        edit_only: bool,
        has_paint: bool,
    ) {
        let eligible = !options.development
            && options.fragment.is_none()
            && !embed
            && !crate::grouped::selected(plan)
            && !crate::routes::split::selected(plan)
            && !edit_only
            && !has_paint;
        *self = Self::default();
        if !eligible {
            return;
        }
        if let Some(mark) = Self::MARKS
            .chars()
            .find(|&c| !plan.strings.iter().any(|s| s.contains(c)))
        {
            self.enabled = true;
            self.mark = format!("&{mark}");
            self.slot = format!("{}S{}", self.mark, self.mark);
        }
    }

    pub(crate) fn apply_doc(
        &mut self,
        layout_css: &mut String,
        covered: bool,
        has_drag_style: bool,
        has_sites: bool,
        has_paint: bool,
    ) {
        if covered || has_drag_style || has_sites || has_paint {
            self.enabled = false;
        }
        if self.enabled {
            layout_css.push_str(&self.slot);
        }
    }

    pub(crate) fn next_doc(&mut self) {
        self.current_doc += 1;
    }

    /// Reserve four high bits for up to eight workers and the publication.
    /// A vector of entries spans fewer than the remaining bits can address.
    pub(crate) fn for_thread(&self, index: usize) -> Self {
        Self {
            enabled: self.enabled,
            mark: self.mark.clone(),
            slot: self.slot.clone(),
            base: (index + 1) << (usize::BITS - 4),
            ..Self::default()
        }
    }

    /// Adds the entries of a sheet projected on another thread, whose documents
    /// follow `doc_offset` documents, so its tokens resolve without rewriting.
    pub(crate) fn merge(&mut self, other: Self, doc_offset: usize) {
        self.enabled &= other.enabled;
        for (local, entry) in other.entries.into_iter().enumerate() {
            let docs = entry.docs.into_iter().map(|doc| doc_offset + doc);
            let id = self.record(&entry.css, entry.uses, docs);
            self.aliases.insert(other.base + local, id);
        }
        self.current_doc = self.current_doc.max(doc_offset + other.current_doc);
    }

    fn entry_id(&self, token: usize) -> usize {
        self.aliases.get(&token).copied().unwrap_or(token)
    }

    fn intern(&mut self, css: &str) -> Option<usize> {
        if !self.enabled
            || css.is_empty()
            || css.contains("revert-layer")
            || css.contains(&self.mark)
        {
            return None;
        }
        let id = self.record(css, 1, [self.current_doc]);
        Some(self.base + id)
    }

    fn record(&mut self, css: &str, uses: usize, docs: impl IntoIterator<Item = usize>) -> usize {
        if let Some(&id) = self.index.get(css) {
            self.entries[id].uses += uses;
            self.entries[id].docs.extend(docs);
            return id;
        }
        let id = self.entries.len();
        let css = Arc::<str>::from(css);
        self.index.insert(css.clone(), id);
        self.entries.push(Entry {
            css,
            uses,
            docs: docs.into_iter().collect(),
            class_name: None,
        });
        id
    }

    pub(crate) fn html_attr(&mut self, css: &str) -> String {
        self.attr(b'H', css, None)
    }

    pub(crate) fn html_prefix_attr(&mut self, css: &str) -> String {
        self.attr(b'P', css, None)
    }

    fn attr(&mut self, kind: u8, css: &str, used: Option<&mut BTreeSet<usize>>) -> String {
        if kind == b'H' && css.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        let name = if self.finalized {
            self.index.get(css).and_then(|&id| {
                let name = self.entries[id].class_name.as_deref()?;
                if let Some(used) = used {
                    used.insert(id);
                }
                Some(name)
            })
        } else if let Some(id) = self.intern(css) {
            return format!("{}{}{id}{}", self.mark, char::from(kind), self.mark);
        } else {
            None
        };
        Self::write_attr(&mut out, kind, css, name);
        out
    }

    // Finalized templates and placeholders resolved in a document use the same spelling.
    fn write_attr(out: &mut String, kind: u8, css: &str, name: Option<&str>) {
        match (kind, name) {
            (b'H' | b'P', Some(name)) => {
                out.push_str(" class=\"");
                out.push_str(name);
                out.push('"');
                out.push_if(kind == b'P', " style=\"");
            }
            (b'H' | b'P', None) => {
                out.push_str(" style=\"");
                out.push_str(&styles::html_css(css, styles::HtmlCss::Attribute));
                if kind == b'H' {
                    out.push('"');
                }
            }
            (_, Some(name)) => {
                out.push_str("class:'");
                out.push_str(name);
                out.push('\'');
                out.push_if(kind == b'Q', ",style:");
            }
            (_, None) => {
                out.push_str("style:");
                out.push_str(&crate::resource::quote(css));
                if kind == b'Q' {
                    out.push('+');
                }
            }
        }
    }

    pub(crate) fn emit_js_style_attrs(
        plan: &Plan,
        id: usize,
        tag: &str,
        census: &mut crate::census::Census,
        mut styles: Vec<String>,
        style_prefix_len: usize,
        live_styles: Vec<String>,
        attrs: &mut Vec<String>,
    ) {
        let literals = || {
            let (prefix, body) = styles.split_at(style_prefix_len);
            Some((literal_css(prefix)?, literal_css(body)?))
        };
        let mut attribute = "style:".to_owned();
        let mut pending = None;
        if let Some((prefix, body)) = (!census.development).then(literals).flatten() {
            let (excluded, hoist) = class_split(plan, id, tag, &census.pointer);
            let normalized = normalize_css(&prefix, &body, &excluded);
            styles.clear();
            if !normalized.is_empty() {
                let share = can_share_class(plan, NodesId(id as u32), census);
                let mut attr = |kind| {
                    census
                        .css_sheet
                        .attr(kind, &normalized, census.css_sheet_used.as_mut())
                };
                match (share, hoist, live_styles.is_empty()) {
                    (true, Hoist::Site, true) => {
                        attrs.push(attr(b'J'));
                        return;
                    }
                    (true, Hoist::Prefix, false) => attribute = attr(b'Q'),
                    _ => pending = Some(normalized),
                }
            }
        }
        styles.extend(live_styles);
        if pending.is_some() || !styles.is_empty() {
            attrs.push(attribute + &style_expression(styles, pending));
        }
    }

    /// Lets documents projected again take the classes of the finalized table.
    pub(crate) fn resume(&mut self) {
        self.finalized = false;
    }

    pub(crate) fn finalize(&mut self) {
        self.finalized = true;
        if !self.enabled || std::mem::replace(&mut self.named, true) {
            return;
        }
        let mut candidates: Vec<(usize, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.uses > e.docs.len())
            .map(|(id, e)| (id, (e.uses - e.docs.len()) * e.css.len()))
            .collect();
        candidates.sort_by(|(a_id, a_save), (b_id, b_save)| {
            b_save
                .cmp(a_save)
                .then_with(|| self.entries[*a_id].css.cmp(&self.entries[*b_id].css))
        });
        let mut rank = 0usize;
        for (id, _) in candidates {
            let name = base36_class(rank);
            let e = &self.entries[id];
            let docs = e.docs.len().max(1);
            let inline_cost = e.uses * (e.css.len() + 9);
            let hoisted_cost = docs * (e.css.len() + 4 + name.len()) + e.uses * (9 + name.len());
            if hoisted_cost < inline_cost {
                self.entries[id].class_name = Some(name);
                rank += 1;
            }
        }
    }

    fn tokens<'a>(
        &'a self,
        text: &'a str,
    ) -> impl Iterator<Item = (std::ops::Range<usize>, u8, usize)> + 'a {
        let mut marks = text.match_indices(&self.mark);
        std::iter::from_fn(move || {
            let (start, mark) = marks.next()?;
            let (end, _) = marks.next()?;
            Some((start..end + mark.len(), &text[start + mark.len()..end]))
        })
        .filter_map(|(range, token)| {
            let kind @ (b'H' | b'J' | b'P' | b'Q') = *token.as_bytes().first()? else {
                return None;
            };
            Some((range, kind, self.entry_id(token[1..].parse().ok()?)))
        })
    }

    pub(crate) fn snapshot_uses(&self) -> Vec<usize> {
        if !self.enabled || self.finalized {
            return Vec::new();
        }
        self.entries.iter().map(|e| e.uses).collect()
    }

    pub(crate) fn diff_uses(&self, prev: &[usize]) -> Vec<(Arc<str>, usize)> {
        if !self.enabled || self.finalized {
            return Vec::new();
        }
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(id, e)| {
                let before = prev.get(id).copied().unwrap_or(0);
                (e.uses > before).then(|| (e.css.clone(), e.uses - before))
            })
            .collect()
    }

    pub(crate) fn replay_uses(&mut self, deltas: &[(Arc<str>, usize)]) {
        if !self.enabled || self.finalized {
            return;
        }
        for (css, count) in deltas {
            if let Some(&id) = self.index.get(css.as_ref()) {
                self.entries[id].uses += count;
                self.entries[id].docs.insert(self.current_doc);
            } else if *count > 0 {
                let id = self.entries.len();
                let mut docs = BTreeSet::new();
                docs.insert(self.current_doc);
                self.entries.push(Entry {
                    css: css.clone(),
                    uses: *count,
                    docs,
                    class_name: None,
                });
                self.index.insert(css.clone(), id);
            }
        }
    }

    fn doc_allowed(&self, html: &str) -> BTreeSet<usize> {
        let mut allowed = BTreeSet::new();
        if !self.enabled {
            return allowed;
        }
        let mut counts = BTreeMap::new();
        for (_, _, id) in self.tokens(html) {
            *counts.entry(id).or_insert(0usize) += 1;
        }
        let mut saved = 0;
        for (id, uses) in counts {
            if uses < 2 {
                continue;
            }
            let Some(entry) = self.entries.get(id) else {
                continue;
            };
            let Some(name) = &entry.class_name else {
                continue;
            };
            let inline_cost = uses * (entry.css.len() + 9);
            let hoisted_cost = (entry.css.len() + 4 + name.len()) + uses * (9 + name.len());
            if hoisted_cost + 32 < inline_cost {
                allowed.insert(id);
                saved += inline_cost - hoisted_cost;
            }
        }
        // Brotli can copy the repeated style attribute. A lone class on a static
        // page adds a selector and a new attribute even when it saves raw bytes.
        if allowed.len() == 1 && saved < 128 && !html.contains("<script") {
            allowed.clear();
        }
        allowed
    }

    /// Resolve all placeholder tokens in `text`, recording any hoisted class IDs used
    /// and, for scripts with recorded edits, breakpoints for remapping byte offsets.
    fn resolve_mapped(
        &self,
        text: &str,
        allowed: &BTreeSet<usize>,
        used: &mut BTreeSet<usize>,
        record_offsets: bool,
    ) -> (String, Vec<(usize, usize)>) {
        if !text.contains(&self.mark) {
            return (text.to_owned(), Vec::new());
        }
        let mut out = String::with_capacity(text.len());
        let mut map = Vec::new();
        let mut pos = 0usize;
        for (range, kind, id) in self.tokens(text) {
            let Some(entry) = self.entries.get(id) else {
                continue;
            };
            out.push_str(&text[pos..range.start]);
            let name = entry
                .class_name
                .as_deref()
                .filter(|_| self.enabled && allowed.contains(&id));
            if name.is_some() {
                used.insert(id);
            }
            Self::write_attr(&mut out, kind, &entry.css, name);
            pos = range.end;
            if record_offsets {
                map.push((pos, out.len()));
            }
        }
        out.push_str(&text[pos..]);
        (out, map)
    }

    /// Resolve all placeholder tokens in `text`, recording any hoisted class IDs used.
    fn resolve(&self, text: &str, allowed: &BTreeSet<usize>, used: &mut BTreeSet<usize>) -> String {
        self.resolve_mapped(text, allowed, used, false).0
    }

    fn install(&self, mut html: String, used: &BTreeSet<usize>) -> String {
        if let Some(start) = html.find(&self.slot) {
            let rules = crate::sanitize::escape_inline_style(&self.rules_css(used));
            html.replace_range(start..start + self.slot.len(), &rules);
        }
        html
    }

    /// Documents and lazy route templates install rules in the same order.
    pub(crate) fn rules_pairs(&self, used: &BTreeSet<usize>) -> Vec<(&str, &str)> {
        if !self.enabled || used.is_empty() {
            return Vec::new();
        }
        let mut rows: Vec<(&str, &str)> = used
            .iter()
            .filter_map(|&id| {
                let e = self.entries.get(id)?;
                Some((e.class_name.as_deref()?, e.css.as_ref()))
            })
            .collect();
        rows.sort_by_key(|(name, _)| (name.len(), *name));
        rows
    }

    fn rules_css(&self, used: &BTreeSet<usize>) -> String {
        let mut css = String::new();
        for (name, body) in self.rules_pairs(used) {
            css.push('.');
            css.push_str(name);
            css.push('{');
            css.push_str(styles::html_css(body, styles::HtmlCss::StyleElement).as_ref());
            css.push('}');
        }
        css
    }

    /// Finalize the publication CSS table and resolve every document's tokens and
    /// inline `<style>` sheet slot while keeping `region_scripts` byte ranges exact.
    pub(crate) fn finalize_files(
        &mut self,
        documents: &BTreeSet<String>,
        files: &mut BTreeMap<String, Vec<u8>>,
        region_scripts: &mut BTreeMap<String, crate::regions::Document>,
        activations: &mut BTreeMap<String, std::ops::Range<usize>>,
        boots: &mut BTreeMap<String, crate::tx_lazy::Boot>,
    ) {
        fn offset(map: &[(usize, usize)], old: usize) -> usize {
            let i = map.partition_point(|&(end, _)| end <= old);
            let (before, after) = map[..i].last().copied().unwrap_or_default();
            after + (old - before)
        }
        self.finalize();
        // A later document can disable sharing after earlier documents emitted tokens.
        let Some(control) = self.mark.as_bytes().last() else {
            return;
        };
        for file in documents {
            let bytes = files.get_mut(file).expect("a published document exists");
            if !bytes.contains(control) {
                continue;
            }
            let html = std::str::from_utf8(bytes).expect("generated document");
            let allowed = self.doc_allowed(html);
            let mut used = BTreeSet::new();
            let resolved = if let Some(doc) = region_scripts.get_mut(file) {
                let act_start = doc.activation.start.min(html.len());
                let act_end = doc.activation.end.min(html.len());
                let shape_start = act_start.saturating_sub(doc.shape_bytes);
                let head_and_markup = self.resolve(&html[..shape_start], &allowed, &mut used);
                let shape = self.resolve(&html[shape_start..act_start], &allowed, &mut used);
                let (act, act_map) =
                    self.resolve_mapped(&html[act_start..act_end], &allowed, &mut used, true);
                let tail = self.resolve(&html[act_end..], &allowed, &mut used);
                doc.remap_ranges(
                    |old| offset(&act_map, old),
                    |text| {
                        if text.contains(&self.mark) {
                            *text = self.resolve(text, &allowed, &mut used);
                        }
                    },
                );
                let head_and_markup = self.install(head_and_markup, &used);
                let new_act_start = head_and_markup.len() + shape.len();
                let new_act_end = new_act_start + act.len();
                doc.shape_bytes = shape.len();
                doc.activation = new_act_start..new_act_end;
                format!("{head_and_markup}{shape}{act}{tail}")
            } else if let Some(range) = activations.get_mut(file) {
                let act_start = range.start.min(html.len());
                let act_end = range.end.min(html.len());
                let head_and_markup = self.resolve(&html[..act_start], &allowed, &mut used);
                let act = self.resolve(&html[act_start..act_end], &allowed, &mut used);
                let tail = self.resolve(&html[act_end..], &allowed, &mut used);
                let head_and_markup = self.install(head_and_markup, &used);
                let new_act_start = head_and_markup.len();
                *range = new_act_start..new_act_start + act.len();
                format!("{head_and_markup}{act}{tail}")
            } else if let Some(boot) = boots.get_mut(file).filter(|b| b.cold) {
                let (resolved, map) = self.resolve_mapped(html, &allowed, &mut used, true);
                if let Some((_, start, _, _)) = crate::tx_lazy::find_main_iife_span(html) {
                    let root = start + boot.root;
                    let remap = |n| offset(&map, root + n) - offset(&map, root);
                    boot.session = remap(boot.session);
                    boot.remove = boot.remove.map(remap);
                    boot.root = offset(&map, root) - offset(&map, start);
                }
                self.install(resolved, &used)
            } else {
                let resolved = self.resolve(html, &allowed, &mut used);
                self.install(resolved, &used)
            };
            *bytes = resolved.into_bytes();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regressions_tests::fixture;

    #[test]
    fn only_completely_static_groups_consume_duplicates() {
        let body = "margin-top:1px;margin-right:2px;margin-bottom:3px;margin-left:2px;\
                    margin-top:3px;row-gap:1px;column-gap:2px;row-gap:2px;";
        let folded = normalize_css("display:flex;", body, &BTreeSet::new());
        assert!(folded.starts_with("display:flex;"));
        assert!(folded.contains("margin:3px 2px;"));
        assert!(folded.contains("gap:2px;"));
        assert!(!folded.contains("margin-") && !folded.contains("-gap"));
        let kept = normalize_css(
            "",
            body,
            &BTreeSet::from([StyleId::MarginLeft, StyleId::RowGap]),
        );
        assert!(kept.contains("margin-top:1px;margin-top:3px;"));
        assert!(kept.contains("row-gap:1px;row-gap:2px;"));

        let corners = "border-top-left-radius:1px;border-top-right-radius:1px;\
                       border-bottom-right-radius:1px;border-bottom-left-radius:1px/2px;";
        let kept = normalize_css("", corners, &BTreeSet::new());
        assert!(kept.contains("border-bottom-left-radius:1px/2px;"));
        assert!(!kept.contains("border-radius:"));
    }

    #[test]
    fn seeded_css_placeholders_in_text_preserve_classes_and_content() {
        let publish = |key: &str| {
            let source = format!(
                "component App:\n  view:\n    column:\n      text \"{key}\"\n{}",
                "      text \"Card\" padding=12 font-size=16 color=\"#1c1917\"\n".repeat(8)
            );
            let (_temp, mut request) = fixture(&source);
            request.development = false;
            let mut site = crate::prepare(&request).unwrap();
            String::from_utf8(site.files.remove("index.html").unwrap()).unwrap()
        };
        let plain = publish("key|value");
        assert_eq!(plain.matches("class=\"e0\"").count(), 8);
        let key = "key\x1dS\x1d\x1dH0\x1d\u{e000}value";
        assert_eq!(publish(key), plain.replace("key|value", key));
        let all = format!("{key}{}", Sheet::MARKS);
        let inline = publish(&all);
        assert!(inline.contains(&all));
        assert_eq!(inline.matches("padding:12px;").count(), 8);
    }

    #[test]
    fn seeded_css_placeholders_in_an_app_module_survive_publication() {
        let (_temp, mut request) = fixture(
            "component App:\n  resource label = read() as shape string\n  view:\n    column:\n      text \"key\x1dvalue\"\n      text label\n",
        );
        request.development = false;
        let source = "export function read() { return 'left\x1eS\x1eright' }";
        std::fs::write(request.app.join("app.ts"), source).unwrap();
        let site = crate::prepare(&request).unwrap();
        let (_, module) = site
            .files
            .iter()
            .find(|(name, _)| name.ends_with(".mjs"))
            .unwrap();
        assert!(std::str::from_utf8(module)
            .unwrap()
            .contains("left\x1eS\x1eright"));
    }

    #[test]
    fn seeded_tx_css_dedup_shorthands_clean_floats_and_compact_rows() {
        // 1. Clean f32->f64 float formatting & -0 normalization.
        assert_eq!(fmt_css_num(-0.0_f64), "0");
        assert_eq!(fmt_css_num(f64::from(-0.3_f32)), "-0.3");
        assert_eq!(fmt_css_num(f64::from(0.1_f32)), "0.1");

        // 2. Dynamic longhand blocks 4-edge shorthand collapse.
        let mut excluded = BTreeSet::new();
        excluded.insert(StyleId::PaddingTop);
        let body = "padding-top:8px;padding-right:8px;padding-bottom:8px;padding-left:8px;";
        let kept = normalize_css("", body, &excluded);
        assert!(kept.contains("padding-top:8px;"), "{kept}");
        assert!(!kept.contains("padding:8px;"), "{kept}");

        let collapsed = normalize_css("", body, &BTreeSet::new());
        assert_eq!(collapsed, "padding:8px;");

        // 3. Repeated 20-card list hoists `.e0{...}` and shrinks raw HTML by >= 40%,
        // while fragment builds keep static styles inline (0 `.e` classes).
        let mut cards = String::from(
            "component App\n  view\n    column padding=24 gap=16\n      text \"Catalog\" letter-spacing=-0.3\n",
        );
        for i in 0..20 {
            cards.push_str(&format!(
                "      column padding=20 gap=8 background-color=\"#ffffff\" border-radius=12 border-width=1 border-color=\"#e7e5e4\"\n        text \"Card {i}\" font-size=16 font-weight=700 color=\"#1c1917\"\n"
            ));
        }
        let (_temp, mut request) = fixture(&cards);
        request.development = false;
        let res = crate::build(&request);
        assert_eq!(res.exit_code, 0, "{:?}", res.findings);
        let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
        assert!(!html.contains('\x1d'));
        assert!(html.contains(".e0{"), "hoisted class emitted: {html}");
        assert!(
            html.contains("letter-spacing:-0.3px;"),
            "clean f32 float emitted: {html}"
        );
        assert!(!html.contains("-0.300000"), "no f32 widening noise: {html}");
        assert!(
            html.contains("padding:20px;") && html.contains("border-radius:12px;"),
            "4-edge shorthands collapsed: {html}"
        );

        request.out = request.out.with_file_name("fragment");
        request.fragment = Some("mount".into());
        let res_frag = crate::build(&request);
        assert_eq!(res_frag.exit_code, 0, "{:?}", res_frag.findings);
        let frag = std::fs::read_to_string(request.out.join("index.html")).unwrap();
        assert!(
            !frag.contains(".e0{"),
            "fragment builds must not hoist .e<id> classes: {frag}"
        );
        assert!(
            html.len() * 100 <= frag.len() * 65,
            "hoisted HTML ({}) must shrink significantly vs inline ({})",
            html.len(),
            frag.len()
        );

        // 4. Live transactional page folds adjacent static JS CSS literals and omits ,press:null.
        let live_src = "routes nav\n  home \"/\" render=build\n  notfound render=build\ncomponent App\n  state items = [\"A\", \"B\"]\n  action follow(url: string)\n    nav = go(nav, url)\n  action add\n    items = items.concat([\"C\"])\n  view\n    column navigationKey=`${top(nav).id}` navigate=follow padding=16 gap=8\n      for it in items key=it\n        column padding=12 background-color=\"#fafaf9\" border-radius=8\n          text it color=\"#1c1917\" font-size=15\n      button press=add\n        text \"Add\"\n";
        let (_live_temp, mut live) = fixture(live_src);
        live.development = false;
        let res2 = crate::build(&live);
        assert_eq!(res2.exit_code, 0, "{:?}", res2.findings);
        let live_html = std::fs::read_to_string(live.out.join("index.html")).unwrap();
        assert!(
            !live_html.contains(",press:null"),
            "non-interactive rows must omit ,press:null"
        );
        assert!(
            !live_html.contains(";\"+\""),
            "adjacent static JS style literals must be folded"
        );
    }
}
