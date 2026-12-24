//! Plan facts shared by cold projection and the browser window.
use crate::control_emission::{choose, optional, pick, select_template, when};
use crate::events::{reach::EdgeMargin, Template};
use crate::plan::{descendants, first_prop, first_style, literal_string, scalar_literal, Plan};
use exact_core_engine::SsrCollection;
use exact_kernel_style::{Dimension, NodeType, PropId, RowValue, StyleId, StyleProps, StyleValue};
use exact_plan::{BindingKind, EventKind, NodesId, NodesRow, Opcode, RegionKind, Value};
use std::collections::{BTreeMap, BTreeSet};

#[path = "list_window_lazy.rs"]
mod lazy;
pub(crate) use lazy::lazy_parent;

#[derive(Clone, Copy)]
pub(crate) struct Window {
    pub pitch: f64,
    pub port: Option<f64>,
    pub document: bool,
    pub measured: bool,
    padded: bool,
    pub pins: bool,
    keep: Option<exact_plan::Code>,
    estimate: Option<exact_plan::Code>,
    pub end: bool,
    pub start: bool,
    pub scroll: bool,
    pub fragments: bool,
    patch_items: bool,
    fragment_children: bool,
    pub edge_margin: bool,
    margin: Option<EdgeMargin>,
    pub image_rows: bool,
    pub lazy: bool,
    pub recycle: bool,
    pub item_only_key: bool,
    images: bool,
    pub row_root: usize,
}

impl Window {
    // Both the viewport and the snapshot limit the number of rows in the HTML.
    pub fn cold_count(self, list: &SsrCollection) -> usize {
        let visible = (self.port.unwrap_or(960.0) / self.pitch).ceil() as usize;
        list.rows.len().min(visible.saturating_add(1))
    }

    pub fn complete(self, list: Option<&SsrCollection>) -> bool {
        list.is_some_and(|list| self.cold_count(list) == list.count)
    }

    pub fn row_fields(self, plan: &Plan, scope: &crate::expr::Scope) -> Result<String, String> {
        let mut fields = if let Some(code) = self.estimate {
            format!(
                ",windowPitch:Math.max(1,{}||32)",
                crate::expr::lower(plan, code, scope)?
            )
        } else {
            format!(",windowPitch:{}", self.pitch)
        };
        if let Some(code) = self.keep {
            fields.push_str(&format!(
                ",windowKeep:{}",
                crate::expr::lower(plan, code, scope)?
            ));
        }
        let mixed = |fact: fn(&Window) -> bool| windows(plan).values().any(|w| !fact(w));
        for (selected, property) in [
            (self.padded, ",windowPadded:true"),
            (
                self.document && mixed(|w| w.document),
                ",windowDocument:true",
            ),
            (
                self.measured && mixed(|w| w.measured),
                ",windowEstimate:true",
            ),
            (self.pins && mixed(|w| w.pins), ",windowPins:true"),
            (self.scroll, ",windowScroll:true"),
            (self.fragments, ",windowFragment:true"),
            (
                self.patch_items && mixed(|w| w.patch_items),
                ",windowPatch:true",
            ),
            (
                self.edge_margin && mixed(|w| w.edge_margin),
                ",windowMargin:true",
            ),
            (self.recycle && mixed(|w| w.recycle), ",windowRecycle:true"),
            (self.images && mixed(|w| w.images), ",windowImages:true"),
            (
                self.measured && self.image_rows && mixed(|w| !w.measured || w.image_rows),
                ",windowImageRows:true",
            ),
        ] {
            fields.push_if(selected, property);
        }
        Ok(fields)
    }
}

/// The arm and the element of a loop that draws one element and no component in each round.
pub(crate) fn single_row(
    plan: &Plan,
    region: &exact_plan::RegionsRow,
) -> Option<(exact_plan::ArmsId, usize, NodesRow)> {
    let mut arms = region.arms.iter();
    let arm = arms.next()?;
    let mut rows = plan.nodes_at(None, Some(arm));
    let (root, row) = rows.next()?;
    (arms.next().is_none()
        && rows.next().is_none()
        && plan.uses_at(None, Some(arm)).next().is_none()
        && plan.slots_at(None, Some(arm)).next().is_none())
    .then_some((arm, root, row))
}

fn positive(value: Value) -> Option<f64> {
    match value {
        Value::Number(n) if n.is_finite() && n > 0.0 => Some(n),
        _ => None,
    }
}

fn fixed_pixels(value: Value) -> Option<f64> {
    let Some(text) = value.as_str() else {
        return positive(value);
    };
    let mut style = StyleProps::default();
    style
        .set_dynamic(StyleId::Height, &StyleValue::Text(text.into()))
        .ok()?;
    match style.get(StyleId::Height) {
        RowValue::Dimension(Dimension::Points(height)) if height.is_finite() && height > 0. => {
            Some(f64::from(height))
        }
        _ => None,
    }
}

// Descendant margins can collapse through a block row before its slot becomes absolute.
pub(crate) fn contains_margin(node: exact_core_engine::SsrNode<'_>) -> bool {
    [StyleId::MarginTop, StyleId::MarginBottom]
        .into_iter()
        .any(|side| {
            node.style.mask.has(side)
                && (node.style.relative.get(side).is_some_and(|(_, n)| n != 0.)
                    || !matches!(
                        node.style.get(side),
                        RowValue::Dimension(Dimension::Points(0.))
                    ))
        })
        || node.child_nodes().any(contains_margin)
}

fn admit(plan: &Plan, id: NodesId, node: &NodesRow) -> Option<Window> {
    use NodeType::{Image, Text, View};
    use StyleId::*;
    let prop = |n: &NodesRow, p: PropId| scalar_literal(plan, first_prop(plan, n, p)?.expr);
    let style = |n: &NodesRow, s: StyleId| scalar_literal(plan, first_style(plan, n, s)?.expr);
    let has_style = |n: &NodesRow, s: StyleId| first_style(plan, n, s).is_some();
    let any_style = |n: &NodesRow, ids: &[StyleId]| ids.iter().any(|&s| has_style(n, s));
    let one_of = |n: &NodesRow, id, values: &[&str]| {
        style(n, id)
            .as_ref()
            .and_then(Value::as_str)
            .is_some_and(|v| values.contains(&v))
    };
    let allows = |n: &NodesRow, id, values: &[&str]| !has_style(n, id) || one_of(n, id, values);
    let in_flow = |n: &NodesRow| {
        allows(n, PositionType, &["static", "relative"])
            && !any_style(n, &[Top, Right, Bottom, Left, Transform])
    };
    (node.node_type == NodeType::List as u8
        && matches!(prop(node, PropId::Virtualized), Some(Value::Bool(true)))
        && allows(node, Display, &["block"])
        && plan.nodes_at(Some(id), node.arm).next().is_none()
        && in_flow(node)
        && !any_style(node, &[RowGap, ScrollSnapType]))
    .then_some(())?;
    let mut regions = plan.regions_at(Some(id), node.arm);
    let (_, region) = regions.next()?;
    (region.kind == RegionKind::Each && region.key.len != 0 && regions.next().is_none())
        .then_some(())?;
    let (arm, root, row) = single_row(plan, &region)?;
    let (tag, _) = crate::projection::nodes::plan_element(plan, &row).ok()?;
    let kind = NodeType::from_wire(row.node_type);
    let passive = matches!(kind, Some(View | Text | Image));
    // Plain views and text can vary in height. A percentage needs the list
    // as its containing block, which an absolute slot cannot provide.
    let other = [MarginTop, MarginBottom, MinHeight, MaxHeight];
    let variable = matches!(kind, Some(View | Text))
        && !any_style(&row, &other)
        && !any_style(node, &[BorderWidthTop, BorderWidthBottom])
        && first_style(plan, &row, Height)
            .and_then(|b| literal_string(plan, b.expr))
            .is_none_or(|height| !height.contains('%'));
    let pixels = |id| {
        first_style(plan, &row, id)
            .is_none_or(|b| crate::list_hint::literal_length(plan, b.expr, id).is_some())
    };
    // A negative margin makes a slot shorter than its row, and a computed one can be negative.
    // Contract refuses both on this element, except in `margin-block`.
    let overlaps = |margin| {
        has_style(&row, margin)
            && !style(&row, margin).is_some_and(|value| match value.as_str() {
                Some(text) => !text.contains('-'),
                None => matches!(value, Value::Number(n) if n >= 0.),
            })
    };
    // Past its `max-height`, a row that doesn't clip paints over the rows after it.
    let spills = kind != Some(Image)
        && has_style(&row, MaxHeight)
        && !one_of(&row, OverflowY, &["hidden", "clip", "auto", "scroll"]);
    (plan.regions_at(None, Some(arm)).next().is_none()
        && (passive || matches!(tag.as_str(), "a" | "button"))
        && in_flow(&row)
        && !spills
        && pixels(MinHeight)
        && pixels(MaxHeight)
        && (variable || pixels(Height))
        && ![MarginTop, MarginBottom].into_iter().any(overlaps)
        && allows(&row, Display, &["block", "flex", "grid"]))
    .then_some(())?;
    // The platform button bezel can impose its own minimum height.
    let plain = passive || one_of(&row, Appearance, &["none"]);
    let edges = [PaddingTop, PaddingBottom, BorderWidthTop, BorderWidthBottom];
    let fixed = style(&row, Height)
        .and_then(fixed_pixels)
        .filter(|_| plain && !any_style(&row, &edges) && !any_style(&row, &other));
    allows(node, OverflowY, &["auto", "scroll"]).then_some(())?;
    let port = style(node, Height).and_then(fixed_pixels);
    let capped = !allows(node, MaxHeight, &["none"]);
    let flex_port = (style(node, FlexGrow).and_then(positive).is_some() || capped)
        && matches!(style(node, MinHeight), Some(Value::Number(0.0)));
    let document = port.is_none() && !flex_port;
    // Document ports already account for padding via the rail bounding rect.
    let padded = !document && has_style(node, PaddingTop);
    if document {
        (one_of(node, Display, &["block"])
            && one_of(node, MaxHeight, &["none"])
            && !any_style(node, &[Height, MinHeight, FlexGrow, FlexBasis, OverflowY]))
        .then_some(())?;
        for site in crate::mode::ancestry(plan, crate::mode::parent(plan, node)) {
            // A constrained ancestor can shrink the auto-overflow list into its own port.
            let owner = plan.node(site);
            let kind = NodeType::from_wire(owner.node_type);
            (!matches!(kind, Some(NodeType::ScrollView | NodeType::List))
                && in_flow(&owner)
                && !any_style(&owner, &[OverflowY, OverflowX])
                && [Height, MaxHeight, FlexBasis]
                    .into_iter()
                    .all(|s| allows(&owner, s, &["auto", "none"])))
            .then_some(())?;
        }
    } else if has_style(node, Height) && port.is_none() {
        return None;
    }
    let keep = first_prop(plan, node, PropId::KeepMounted).map(|b| b.expr);
    let (pitch, estimate) = match fixed {
        Some(n) => (n, None),
        None => {
            let estimate = first_prop(plan, node, PropId::EstimatedItemHeight).map(|b| b.expr);
            match estimate.and_then(|expr| scalar_literal(plan, expr)) {
                Some(value) => (positive(value)?, None),
                None => (32.0, estimate),
            }
        }
    };
    let start = plan
        .events(node)
        .any(|event| event == EventKind::Reachstart);
    let scroll =
        node.handlers.iter().map(|h| plan.handler(h)).any(|h| {
            h.event == EventKind::Scroll && plan.action(h.action).params.len > h.args.len + 2
        });
    let row_id = |node: &NodesRow, depth| {
        first_prop(plan, node, PropId::Id).is_some_and(|id| {
            [Opcode::LoadItem, Opcode::LoadIndex]
                .into_iter()
                .any(|op| crate::active::access(plan, id.expr, op).contains(&depth))
        })
    };
    let parent = Some(NodesId(root as u32));
    let fragment_children = descendants(plan, parent, row.arm, 0, &row_id);
    let changing = |node: &NodesRow, depth| {
        depth != 0
            || !node.handlers.is_empty()
            || matches!(
                NodeType::from_wire(node.node_type),
                Some(NodeType::TextInput | NodeType::Control | NodeType::Video)
            )
            || crate::plan::bindings(plan, node)
                .any(|binding| !exact_plan::bytecode::is_literal(plan, plan.code(binding.expr)))
    };
    let patch_items = changing(&row, 0) || descendants(plan, parent, row.arm, 0, &changing);
    let end = plan.events(node).any(|event| event == EventKind::Reachend);
    let margin = match prop(node, PropId::ReachMargin) {
        Some(value) => value.as_str().and_then(EdgeMargin::parse),
        None if first_prop(plan, node, PropId::ReachMargin).is_none() => {
            Some(EdgeMargin::default())
        }
        None => None,
    };
    let mut image_rows = tag == "img";
    let mut pins = keep.is_some() || can_pin(plan, &row);
    reached(plan, vec![(parent, row.arm)], |node| {
        image_rows |= node.node_type == Image as u8
            && crate::projection::nodes::plan_element(plan, node)
                .is_ok_and(|(tag, _)| tag == "img");
        pins |= can_pin(plan, node);
        true
    });
    let edge_margin =
        end && fixed.is_none() || (start || end) && margin.is_none_or(EdgeMargin::nonzero);
    let fragments = fragment_children || row_id(&row, 0);
    let (lazy, recycle, item_only_key) =
        lazy::classify(plan, arm, &row, root, region, fragments, patch_items);
    let image = |node: &NodesRow, _| lazy::image(plan, node);
    Some(Window {
        pitch,
        port,
        document,
        measured: fixed.is_none(),
        padded,
        keep,
        estimate,
        pins,
        start,
        scroll,
        fragments,
        patch_items,
        fragment_children,
        end,
        edge_margin,
        margin,
        image_rows,
        lazy,
        recycle,
        item_only_key,
        images: lazy && (image(&row, 0) || descendants(plan, parent, row.arm, 0, &image)),
        row_root: root,
    })
}

fn can_pin(plan: &Plan, node: &NodesRow) -> bool {
    let kind = NodeType::from_wire(node.node_type);
    matches!(
        kind,
        Some(NodeType::Pressable | NodeType::TextInput | NodeType::Control | NodeType::Video)
    ) || crate::plan::bindings(plan, node).any(|b| {
        b.kind == BindingKind::Prop
            && matches!(
                PropId::from_wire(b.id),
                Some(
                    PropId::Href
                        | PropId::Focusable
                        | PropId::Markup
                        | PropId::Selectable
                        | PropId::TabIndex
                )
            )
    }) || kind == Some(NodeType::Text)
        && first_style(plan, node, StyleId::UserSelect).and_then(|b| literal_string(plan, b.expr))
            != Some("none")
}

pub(crate) fn visit_list(plan: &Plan, id: NodesId) -> bool {
    crate::resource::outlet_key(plan).is_some() && crate::resource::navigation_shell(plan, id)
}

fn windows<'a>(plan: &'a Plan) -> &'a BTreeMap<usize, Window> {
    plan.facts.list_windows.get_or_init(|| {
        plan.nodes
            .iter()
            .enumerate()
            .filter_map(|(i, node)| {
                (node.node_type == NodeType::List as u8 && !crate::routes::split::pane(plan, i))
                    .then_some(())?;
                let id = NodesId(i as u32);
                (!visit_list(plan, id)).then_some(())?;
                admit(plan, id, &node).map(|window| (i, window))
            })
            .collect()
    })
}

pub(crate) fn pitch(plan: &Plan, id: NodesId) -> Option<Window> {
    windows(plan).get(&(id.0 as usize)).copied()
}

/// Inline row roots need an explicit block display in their slots.
pub(crate) fn block_row(plan: &Plan, site: usize, tag: &str) -> bool {
    matches!(tag, "a" | "button" | "img" | "svg")
        && first_style(plan, &plan.node(NodesId(site as u32)), StyleId::Display).is_none()
        && windows(plan).values().any(|w| w.row_root == site)
}

pub(crate) fn contains_region(plan: &Plan, id: usize) -> bool {
    !windows(plan).is_empty()
        && plan
            .facts
            .window_regions
            .get_or_init(|| window_regions(plan))
            .contains(&id)
}

// A shared factory must emit element rows if any caller is in a window.
fn window_regions(plan: &Plan) -> BTreeSet<usize> {
    let lists = windows(plan)
        .keys()
        .map(|&i| NodesId(i as u32))
        .map(|site| (Some(site), plan.node(site).arm))
        .collect();
    reached(plan, lists, |node| {
        !matches!(
            NodeType::from_wire(node.node_type),
            Some(NodeType::List | NodeType::ScrollView)
        )
    })
}

// A shared component has no lexical parent, so walk to it from its calls. `enter` sees each
// node on the way and says whether to walk its children. The answer is the regions reached.
fn reached(
    plan: &Plan,
    mut pending: Vec<(Option<NodesId>, Option<exact_plan::ArmsId>)>,
    mut enter: impl FnMut(&NodesRow) -> bool,
) -> BTreeSet<usize> {
    let mut regions = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let scopes = exact_core_regions::template::component_scopes(plan);
    while let Some((parent, arm)) = pending.pop() {
        for (i, node) in plan.nodes_at(parent, arm) {
            if enter(&node) {
                pending.push((Some(NodesId(i as u32)), arm));
            }
        }
        for (i, region) in plan.regions_at(parent, arm) {
            regions.insert(i);
            pending.extend(region.arms.iter().map(|a| (None, Some(a))));
        }
        for (i, call) in plan.uses_at(parent, arm) {
            if seen.insert(call.def) {
                pending.push((None, Some(plan.component_def(call.def).arm)));
            }
            if let Some(fill) = scopes[i].slot_arm {
                pending.push((None, Some(fill)));
            }
        }
    }
    regions
}

pub(crate) fn owns_intersection(plan: &Plan, node: &NodesRow) -> bool {
    contains(plan, node, true) || first_prop(plan, node, PropId::IntersectMargin).is_some()
}

pub(crate) fn contains_node(plan: &Plan, node: &NodesRow) -> bool {
    contains(plan, node, false)
}

fn contains(plan: &Plan, node: &NodesRow, stop_at_list: bool) -> bool {
    for site in crate::mode::ancestry(plan, crate::mode::parent(plan, node)) {
        if NodeType::from_wire(plan.node(site).node_type) == Some(NodeType::List) {
            let window = pitch(plan, site).is_some();
            if window || stop_at_list {
                return window;
            }
        }
    }
    false
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    !windows(plan).is_empty()
}

// The continuation looks up an enclosing list by its full path. A reachstart
// queue also compares the first two keys across the handoff.
pub(crate) fn needs_cold_keys(plan: &Plan) -> bool {
    windows(plan).iter().any(|(&site, w)| {
        let node = plan.node(NodesId(site as u32));
        (w.start || plan.repeated(node.arm))
            && crate::regions::included(plan, node.parent, node.arm)
    })
}

pub(crate) fn kept_ports(plan: &Plan, qualified_keys: bool) -> Option<(bool, bool)> {
    let mut ports = (false, false);
    for (&site, window) in windows(plan).iter().filter(|(_, window)| window.measured) {
        let id = NodesId(site as u32);
        let node = plan.node(id);
        if !crate::regions::included(plan, node.parent, node.arm)
            || crate::bindings::dead_length_site(plan, &node)
        {
            continue;
        }
        // A short enclosing key disables height reuse for the whole document.
        (qualified_keys || !plan.repeated(node.arm)).then_some(())?;
        ports = (true, ports.1 || window.document);
    }
    Some(ports)
}

pub(crate) fn route_restore(
    runtime: &str,
    keep_rows: bool,
    document_window: bool,
    split: bool,
    task: bool,
) -> Result<String, String> {
    let entry_key = "/*native-pop{*/entry.key/*}else{*/key/*}native-pop*/";
    let wait_at = choose(split, "waitAt(path)", "waiting=true");
    let element_target = format!("if(next===undefined){wait_at};else y=next;");
    let restore_row = if document_window {
        format!(
            "const list=windowLists.get(node);if(list?.port===node){{const next=windowRestore(list,{entry_key},y);{element_target}}}else if(top===recorded)top=windowRestore(list,{entry_key},top);"
        )
    } else if keep_rows {
        format!("const next=windowRestore(windowLists.get(node),{entry_key},y);{element_target}")
    } else {
        String::new()
    };
    let (before, after, reached) = if document_window {
        let pending = if split {
            "if(top===undefined){top=recorded;waiting=outside=true;}"
        } else {
            "if(top===undefined){top=recorded;waiting=true;}"
        };
        (
            "const [left,recorded]=saved?.window||[0,0];let top=recorded;",
            pending,
            "left||Math.abs(scrollY-top)>=1",
        )
    } else {
        let reached = if task {
            "left||scrollY!==top"
        } else {
            "saved.window[0]||scrollY!==saved.window[1]"
        };
        ("", "const [left,top]=saved?.window||[0,0];", reached)
    };
    let (binding, element_reached) = if keep_rows {
        ("let", "Math.abs(node.scrollTop-y)>=1")
    } else {
        ("const", "node.scrollTop!==y")
    };
    crate::control_emission::parts(
        runtime,
        &[
            ("scroll-binding", binding),
            ("restore-row", &restore_row),
            ("element-reached", element_reached),
            ("window-before", before),
            ("window-after", after),
            ("window-reached", reached),
        ],
    )
}

pub(crate) fn styles_rows(plan: &Plan, virtualized: exact_plan::BindingsRow) -> bool {
    !matches!(
        scalar_literal(plan, virtualized.expr),
        Some(Value::Bool(false))
    )
}

pub(crate) fn containment(plan: &Plan) -> bool {
    plan.nodes.iter().enumerate().any(|(i, node)| {
        !windows(plan).contains_key(&i)
            && first_prop(plan, &node, PropId::Virtualized).is_some_and(|b| styles_rows(plan, b))
    })
}

pub(crate) fn unwindowed_reach(plan: &Plan) -> bool {
    plan.nodes.iter().enumerate().any(|(i, node)| {
        !windows(plan).contains_key(&i)
            && plan.events(&node).any(|event| event == EventKind::Reachend)
    })
}

// Each flag records whether any selected window needs the feature.
// Keep the per-window predicate and the cross-document union together.
macro_rules! window_flags {
    ($window:ident, $($vis:vis $field:ident => $value:expr,)+) => {
        #[derive(Default, Clone, Copy)]
        pub(crate) struct Selection {
            $($vis $field: bool,)+
            pub reach: bool,
            pub margin: Option<EdgeMargin>,
            pub page_items_indexed: Option<bool>,
            pub lazy: bool,
            pub recycle: bool,
        }

        impl Selection {
            fn include_flags(&mut self, $window: Window) {
                $(self.$field |= $value;)+
            }

            pub(crate) fn merge_from(&mut self, other: &Self) {
                $(self.$field |= other.$field;)+
                self.reach |= other.reach;
                self.margin = self.margin.or(other.margin);
                self.page_items_indexed = self.page_items_indexed.or(other.page_items_indexed);
                self.lazy |= other.lazy;
                self.recycle |= other.recycle;
            }
        }
    };
}

window_flags! {
    window,
    document => window.document,
    element => !window.document,
    proven => !window.measured,
    estimated => window.measured,
    measured_document => window.measured && window.document,
    measured_element => window.measured && !window.document,
    padded => window.padded,
    pins => window.pins,
    keep => window.keep.is_some(),
    resize_pitch => window.estimate.is_some(),
    unpinned => !window.pins,
    pub measured_reach => (window.start || window.end) && window.measured,
    pub measured_end => window.end && window.measured,
    start => window.start,
    end => window.end,
    pub scroll => window.scroll,
    pub(crate) fragments => window.fragments,
    pub(crate) patch_items => window.patch_items,
    literal_items => !window.patch_items,
    fragment_children => window.fragment_children,
    images => window.images,
    no_images => !window.images,
    pub edge_margin => window.edge_margin,
    no_edge_margin => !window.edge_margin,
    image_rows => window.image_rows && window.measured,
    no_image_rows => !window.image_rows && window.measured,
    no_recycle => !window.recycle,
}

impl Selection {
    // A split template paints with the opening document's patcher on every route.
    pub(crate) fn include_siblings(&mut self, opening: &Plan, session: &Plan) {
        for (&site, &window) in windows(session) {
            let id = NodesId(site as u32);
            let node = session.node(id);
            if crate::regions::included(opening, node.parent, node.arm)
                || !crate::regions::included(session, node.parent, node.arm)
                || crate::bindings::dead_length_site(session, &node)
            {
                continue;
            }
            self.include(window);
            self.include_lazy(window);
            if window.lazy
                && window.item_only_key
                && session
                    .regions_at(Some(id), node.arm)
                    .any(|(_, r)| crate::derive::page_view(session, r.subject).is_some())
            {
                self.page_items_indexed = Some(crate::expr::indexed(session));
            }
        }
    }

    pub(crate) fn include(&mut self, window: Window) {
        if window.start || window.end {
            let previous = self.margin.and_then(EdgeMargin::uniform);
            let margin = if self.reach && previous != window.margin {
                None
            } else {
                window.margin
            };
            self.margin = if self.end || window.end {
                margin
            } else {
                Some(EdgeMargin::start_only(margin))
            };
            self.reach = true;
        }
        self.include_flags(window);
    }

    pub(crate) fn include_lazy(&mut self, window: Window) {
        self.lazy |= window.lazy;
        self.recycle |= window.recycle;
    }

    pub(crate) fn enabled(self) -> bool {
        self.proven || self.estimated
    }
}

#[derive(Default)]
pub(crate) struct Adoption<'a> {
    pub publication: Option<&'a crate::viewport_list::Adoption>,
    pub continued: bool,
    pub cold: bool,
    pub artwork: bool,
}

#[allow(
    clippy::too_many_arguments,
    reason = "Runtime flags mirror emission facts."
)]
pub(crate) fn runtime(
    development: bool,
    (record_scroll, keep_heights): (bool, bool),
    route_links: bool,
    selection: Selection,
    adoption: Adoption,
    retained: bool,
    intersection: bool,
    (scoped, qualified_keys, scoped_ids): (bool, bool, bool),
) -> Result<String, String> {
    let kept = keep_heights && selection.estimated;
    let fresh = kept && selection.measured_reach;
    let save_height = selection.reach || selection.measured_element;
    let counter = when(development);
    let pins = when(selection.pins || selection.edge_margin);
    let focus = when(selection.pins);
    let margin = when(selection.edge_margin);
    let measured = when(selection.estimated);
    let keep = when(kept);
    let fresh_only = when(fresh);
    let approach = when(selection.measured_end);
    let publication = adoption.publication;
    let continued = adoption.continued;
    let baked = publication.is_some();
    let staged = publication.is_some_and(|a| a.window);
    let cold = when(baked);
    let fragments = when(selection.fragments);
    let child = when(selection.fragment_children);
    let fragment_count = child("node.windowRowWork.fragmentNodes=0;");
    let either_port = selection.document && selection.element;
    let mixed_extent = selection.proven && selection.estimated;
    let variable_extent = when(mixed_extent);
    let height_guard = variable_extent("if(state.heights)");
    let mixed_pins = selection.pins && selection.unpinned;
    let mixed_margin = selection.edge_margin && selection.no_edge_margin;
    let mixed_items = selection.patch_items && selection.literal_items;
    let mixed_recycle = selection.recycle && selection.no_recycle;
    let images = selection.images && selection.lazy;
    let mixed_images = images && selection.no_images;
    let mixed_rows = selection.image_rows && selection.no_image_rows;
    let (template, lazy_runtime) = lazy::parts(
        development,
        selection,
        staged || continued,
        mixed_items,
        mixed_recycle,
        retained,
        (scoped, qualified_keys, scoped_ids),
    )?;
    let remove_items = "if(changed[0]<before.length)for(const [i,slot]of state.slots)\n    if(!keys.has(slot.dataset.k.slice(2)))windowRemoveSlot(state,i,slot);";
    let patch_items = [
        choose(
            staged,
            "if((!state.rows||changed[0]<before.length)",
            "if(changed[0]<before.length",
        ),
        "&&state.slots.size)windowPatchBand(state,rows,keys);\n",
        "  else for(const [i,slot]of state.slots){\n",
        "    const next=rows[keys.get(slot.dataset.k.slice(2))];\n",
        "    if(next)windowPatchItem(slot,next);\n",
        "    else windowRemoveSlot(state,i,slot);\n",
        "  }",
    ]
    .concat();
    let mounted_items = if mixed_items {
        format!("if(state.patchItems){{{patch_items}}}else {remove_items}")
    } else if selection.patch_items {
        patch_items
    } else {
        remove_items.to_owned()
    };
    fn ports(
        element: bool,
        document: bool,
    ) -> impl for<'a> Fn(&'a str, &'a str, &'a str) -> &'a str {
        move |local, page, both| match (element, document) {
            (true, true) => both,
            (false, true) => page,
            _ => local,
        }
    }
    let port_part = ports(selection.element, selection.document);
    let kept_port = ports(selection.measured_element, selection.measured_document);
    let extent = |publish: &str, proven: &str| {
        if mixed_extent {
            format!("if(state.publish){publish}else {proven}")
        } else if selection.estimated {
            publish.to_owned()
        } else {
            proven.to_owned()
        }
    };
    let measured_port = port_part("port", "rail", "port===node?port:rail");
    let direct_width = kept && !either_port;
    let width_argument = optional(!direct_width, || format!("{measured_port},"));
    let listen_pins = "node.addEventListener('focusout',queue,{signal});document.addEventListener('selectionchange',queue,{signal});";
    // Start each gesture against the published rail, including a rail
    // that an accepted append has published before mounting its rows.
    let live_offset = port_part(
        "y",
        "-rail.getBoundingClientRect().top",
        "(port===node?y:-rail.getBoundingClientRect().top)",
    );
    // Window offsets are relative to the first row. Only DOM reads and writes
    // include the gap between the top of the scrollport and the rail.
    let padded = when(selection.padded);
    let inset = padded("-(state.inset??0)");
    let padding = padded("+(state.inset??0)");
    let samples = counter("node.windowRowWork.endMoves++;");
    let end_work = approach("endMoves:0,");
    let snapshot = optional(selection.measured_end, || {
        format!(
            concat!(
                "const s=state,y=port.scrollTop,d=y-(s.y||0);s.y=y;",
                "if(d&&s.total&&node._edgeQueue){{{samples}",
                "let a=s.scrolling&&s.a;if(!a){{const x={live_offset}{inset}-d;a=s.a={{n:s.total,o:x,x,h:port.clientHeight}};}}",
                "a.o=Math.min(a.o,a.x+=d);}}"
            ),
            live_offset = live_offset,
            inset = inset,
            samples = samples
        )
    });
    // A measured end distinguishes retreat from forward travel. The rail's
    // gesture owner only reads whether scrolling is active.
    let scroll = if mixed_extent && selection.measured_end {
        format!("if(state.observer){{{snapshot}s.scrolling=d<0?-1:1;}}")
    } else if mixed_extent {
        "if(state.observer)state.scrolling=true;".into()
    } else if selection.measured_end {
        format!("{snapshot}s.scrolling=d<0?-1:1;")
    } else {
        measured("state.scrolling=true;").to_owned()
    };
    let report = when(selection.scroll);
    let scroll_report = report("if(row.windowScroll)state.scrollPending=true;");
    let relative = |expr: &str| match selection.padded {
        true => format!("({expr}){inset}"),
        false => expr.to_owned(),
    };
    let read_offset = relative(port_part(
        "port.scrollTop",
        "-rail.getBoundingClientRect().top",
        "port===node?port.scrollTop:-rail.getBoundingClientRect().top",
    ));
    let raw = format!("offset{padding}");
    let element = format!("node.scrollTo({{top:{raw},behavior:'instant'}});");
    let document = "window.scrollTo({top:scrollY+rail.getBoundingClientRect().top+offset,behavior:'instant'});";
    let both = format!("{{if(port===node){element}else {document}}}");
    let scroll_owner = port_part(&element, document, &both);
    let correct = if mixed_extent {
        format!("{{if(state.move)state.move(offset);else {scroll_owner}}}")
    } else if selection.estimated {
        "state.move(offset);".into()
    } else {
        scroll_owner.into()
    };
    let anchor_active = port_part(
        "actual>0",
        "actual>=0&&port.scrollTop>0",
        "(port===node?actual>0:actual>=0&&port.scrollTop>0)",
    );
    let revise = "rows,key,actual-top,actual";
    let place = if selection.fragments {
        "windowBand(node,state,undefined,true);"
    } else {
        "windowBand(node,state,true);"
    };
    // A retained key must move inside the last index unless the list grows.
    // Remember the transition here; two accepted turns can precede one band.
    let rearm = pick(selection.end, "const len=rows.length;if(!len||keys.get(before.at(-1)?.key)<len-(len<=before.length))state.arm=true;");
    #[rustfmt::skip]
    let mut source = crate::control_emission::parts(
        template,
        &[
            ("check-pitch",if selection.resize_pitch {"state.nextPitch=pitch;if(state.next===rows&&pitch!==state.pitch)state.queue();"}else{""}),
            ("declared-pins", if selection.keep {"if(row.windowKeep)windowKeep(state,rows,row.windowKeep);"} else {""}),
            // A newly built subtree can receive a focus command as soon as the turn mounts it.
            ("detached-pins", if selection.keep {"&&!state.requestPins"} else {""}),
            ("hidden-pins", if selection.keep {"&&!state.requestPins"} else {""}),
            ("deliver-pins", if selection.keep {"if(state.requestPins)windowBand(node,state);"} else {""}),
            ("include-pins", if selection.keep {"for(const i of state.authoredPins||[])if((i<first||i>=end)&&!pins.includes(i))pins.push(i);state.requestPins=false;"}else{""}),
            ("edge-map", pick(continued && selection.reach, "regionState.windows||")),
            ("height-holder", keep("const windowHeights=new Map();")),
            ("reuse-heights", keep("if(state.reuse){state.reuse=0;state.revise(rows);}")),
            ("keep-leading", &optional(kept, || format!("{height_guard}for(const key of state.heights.keys())if(!state.keys.has(key))state.heights.delete(key);"))),
            ("retry-before", keep("const i=state.indexed;")),
            ("retry-after", keep("i!==state.indexed&&retryScroll();")),
            ("leading", &if kept {
                let document = kept_port("", ",scrollY+offset-actual", ",port===node?undefined:scrollY+offset-actual");
                let scrolled = kept_port("", "&&scrollY>0", "&&(port===node||scrollY>0)");
                format!("// The last band records the row before route placement can clamp the port.\n  {height_guard}state.leading=offset>0{scrolled}&&rows[start]?[rows[start].key,offset-offsetAt(start),{raw}{document}]:null;\n  ")
            } else { String::new() }),
            ("cold-rail", cold("node.firstElementChild||")),
            ("cold-style", cold("if(!rail.style.position)")),
            ("port", port_part("node", "document.scrollingElement", "row.windowDocument?document.scrollingElement:node")),
            ("scroll-target", port_part("node", "document", "port===node?node:document")),
            ("queue-inset", inset),
            ("make-extent", pick(selection.proven, "offsetAt:i=>i*pitch,rowAt:y=>Math.max(0,Math.floor(y/pitch)),")),
            ("item-selection", if mixed_items { "patchItems:row.windowPatch," } else { "" }),
            ("padding-selection", padded("padded:row.windowPadded,")),
            ("read-padding", padded("state.inset=state.padded?parseFloat(getComputedStyle(node).paddingTop)||0:0;")),
            ("discover-start", if selection.page_items_indexed.is_some() { "rows._publish?.(before)??" } else { "" }),
            ("pool-init", ""),
            ("mounted-items", &mounted_items),
            // Resize delivery can move existing slots. Band membership and rail size wait for the frame.
            (
                "resize",
                if mixed_extent {
                    format!("entries=>{{if(state.resize?.(entries)&&state.rows===state.next){place}queue();}}")
                } else if selection.estimated {
                    format!("entries=>{{if(state.resize(entries)&&state.rows===state.next){place}queue();}}")
                } else {
                    "queue".into()
                }.as_str(),
            ),
            ("placement-argument", measured(",placing")),
            ("measured-placement", &optional(selection.estimated, || {
                let count = counter("windowWork.positions++;");
                let restore = if mixed_extent {
                    "offset=state.restore?.(offset,actual-top,placing)??offset;"
                } else {
                    "offset=state.restore(offset,actual-top,placing);"
                };
                format!("{restore}if(placing){{if(changed)for(const [i,slot]of slots){{{count}windowSlotStyle(offsetAt(i),slot);}}if(offset!==actual){correct}return;}}")
            })),
            (
                "measured-port",
                &optional(selection.estimated, || {
                    let guard = variable_extent("if(row.windowEstimate)");
                    format!(
                        "{guard}measuredWindowExtent(state,observer,{width_argument}signal,scrollTarget);"
                    )
                }),
            ),
            ("observe-document-rail", port_part("", "observer.observe(rail);", "if(port!==node)observer.observe(rail);")),
            ("port-rect", port_part(
                "",
                "const rect=rail.getBoundingClientRect();",
                "const rect=port===node?null:rail.getBoundingClientRect();",
            )),
            ("hidden-document-rail", port_part("", "||!rect.width&&!rect.height", "||rect&&!rect.width&&!rect.height")),
            ("scroll-record", report("scrollRecord:row.windowScroll,")),
            ("fragment-open", fragments("if(row.windowFragment)windowFragmentLists.add(state);")),
            ("fragment-close", fragments("windowFragmentLists.delete(state);")),
            ("fragment-queue", fragments("if(row.windowFragment)windowQueueFragment();")),
            ("fragment-argument", fragments(",landing")),
            ("fragment-offset", fragments("if(landing!==undefined)offset=offsetAt(landing);")),
            ("fragment-write", fragments("landing===undefined&&")),
            ("fragment-work", &format!("{}{}", fragments(counter("node.windowRowWork.fragments=0;")), counter(fragment_count))),
            (
                "scroll-queue",
                &if scroll.is_empty() && scroll_report.is_empty() {
                    "onScroll".to_owned()
                } else {
                    format!("event=>{{{scroll}{scroll_report}onScroll(event);}}")
                },
            ),
            ("report-scroll", pick(selection.scroll, "if(state.scrollPending){state.scrollPending=false;state.reportScroll?.(windowScrollEvent(state));}")),
            // The observer belongs to the retained row, even after its opening script retires.
            ("disconnect-intersection", &optional(intersection, || format!("{}node._windowIntersection?.disconnect();", pick(adoption.cold, "if(!hidden)")))),
            (
                "mark-keys",
                &format!("{rearm}{}", if mixed_extent {
                    "state.markKeys?.(changed);"
                } else {
                    measured("state.markKeys(changed);")
                }),
            ),
            ("prepare-extent", &extent(
                "state.publish(state.offsetAt(rows.length));",
                "state.rail.style.height=(rows.length*pitch)+'px';",
            )),
            ("observe-approach", &if selection.measured_end {
                let frame = if selection.fragments { "!placing&&landing===undefined" } else { "!placing" };
                let count = counter("windowWork.endObservations=(windowWork.endObservations??0)+1;");
                format!("if({frame}&&state.a){{{count}if(state.a.h!==height)state.a=null;}}")
            } else { String::new() }),
            ("edge-height", if save_height { "state.height=" } else { "" }),
            ("empty-edges", measured(concat!(
                "while(first&&state.empty?.(first-1))first--;\n  ",
                "while(end<rows.length&&state.empty?.(end))end++;\n  ",
            ))),
            ("read-offset", &relative(port_part("port.scrollTop", "-rect.top", "rect?-rect.top:port.scrollTop"))),
            ("read-clamped", &read_offset),
            // CSS Scroll Anchoring suppresses adjustments at a scroller's zero offset.
            // https://drafts.csswg.org/css-scroll-anchoring/#suppression-triggers
            ("anchor-active", anchor_active),
            ("saved-pixel", keep("if(state.savedPixel!==undefined&&(changed||state.savedPixel!==port.scrollTop))state.savedPixel=undefined;")),
            ("key-offset", if kept {
                // Until the reader moves or edits the list, measurements respect a pixel-only restore.
                "if(state.savedPixel===undefined){offset=windowOffset(state,key,offset-top)??offset;}"
            } else if record_scroll {
                "offset=windowOffset(state,key,offset-top,rows)??offset;"
            } else {
                "const i=state.keys.get(key)??-1;\nif(i>=0)offset+=offsetAt(i)-top;"
            }),
            ("shrink-source", &extent(
                "state.publish(offsetAt(rows.length),true);",
                "rail.style.height=offsetAt(rows.length)+'px';",
            )),
            ("revise-extent", &if mixed_extent {
                format!("changed=state.revise?.({revise})||changed;")
            } else if selection.estimated {
                format!("changed=state.revise({revise})||changed;")
            } else { String::new() }),
            ("unwatch-band", measured("for(const slot of slots.values())if(slot.parentElement!==rail)state.observer?.unobserve(slot);")),
            ("observe", measured("state.observer?.observe(slot);")),
            ("observe-crossing", measured("state.observer?.observe(slot);")),
            ("unobserve", measured("state.observer?.unobserve(slot);")),
            (
                "publish-extent",
                if mixed_extent {
                    "if(state.revise)state.publish(offsetAt(rows.length));"
                } else {
                    measured("state.publish(offsetAt(rows.length));")
                },
            ),
            ("scroll-owner", &correct),
            // A structural first turn has already stamped the published slots.
            // Only a patch may start observers and ask for a live band.
            ("cold-slots", pick(staged, "node._bakedSlots||")),
            ("adopt", if staged {
                "if(node._bakedSlots)delete node._bakedSlots;else windowAdopt(state,rows);"
            } else { cold("windowAdopt(state,rows);") }),
            // A refused turn binds only the published slots. A frame would
            // evaluate additional rows after the restored preference returns.
            ("restore-slots", if publication.is_some_and(|a| a.restore_window) {
                choose(selection.patch_items,
                    "if(restoringWindow){for(const [i,slot]of node._bakedSlots??[])windowPatchItem(slot,rows[i]);return;}",
                    "if(restoringWindow)return;")
            } else { "" }),
            (
                "edge-margin",
                pick(mixed_margin, "edgeMargin:row.windowMargin,"),
            ),
            (
                "read-pins",
                &format!(
                    "{}{}{}{}{}",
                    pins(choose(selection.pins, "const pins=[],", "const pins=[];")),
                    focus("selection=document.getSelection();"),
                    pick(mixed_pins, "if(node._windowPins)"),
                    focus(concat!(
                        "for(let target of [document.activeElement,",
                        "selection?.isCollapsed?null:selection?.anchorNode,selection?.isCollapsed?null:selection?.focusNode]){",
                        "while(target&&target.parentElement!==rail)target=target.parentElement;",
                        "if(!target)continue;let i=Number(target.getAttribute('aria-posinset'))-1;",
                        "const key=target.firstElementChild?.dataset.k;",
                        "if(changed&&rows[i]?.key!==key)i=state.keys.get(key)??-1;",
                        "if(i>=0&&(i<first||i>=end)&&!pins.includes(i))pins.push(i);}"
                    )),
                    if mixed_margin {
                        "if(state.edgeMargin)windowEdgePins(state,first,end,offset,height,pins);"
                    } else {
                        margin("windowEdgePins(state,first,end,offset,height,pins);")
                    },
                ),
            ),
            (
                "listen-pins",
                &if mixed_pins {
                    format!("if(row.windowPins){{node._windowPins=true;{listen_pins}}}")
                } else {
                    focus(listen_pins).to_owned()
                },
            ),
            ("enter-band", if selection.edge_margin || selection.keep { "const enter=" }
                else { "windowOutside(first,end,state.first,state.end," }),
            ("finish-band", if selection.edge_margin || selection.keep {
                ";windowOutside(first,end,state.first,state.end,enter);for(const i of pins)enter(i);"
            } else { ");" }),
            ("order-leading-pin", if selection.keep {"if(i<first&&!next)next=slots.get(first)||null;"} else if selection.start {
                margin("if(i<first&&!next)next=slots.get(first)||null;")
            } else { "" }),
            ("same-pins", pins("&&pins.join()===state.pins?.join()")),
            ("same-offset", measured(if selection.fragments {
                "&&(landing!==undefined||offset===actual)"
            } else {
                "&&offset===actual"
            })),
            ("keep-pin", pins("if(pins.includes(i))return;")),
            ("merge-pins", pins(".concat(pins).sort((a,b)=>a-b)")),
            ("leave-pins", pins("for(const i of state.pins||[])if(i<first||i>=end)leave(i);")),
            ("order-pins", pins("for(const pin of pins)if(pin>i&&(!next||pin<Number(next.getAttribute('aria-posinset'))-1))next=slots.get(pin);")),
            ("skip-pin", pins("if(slots.has(i))return;")),
            ("save-pins", pins("state.pins=pins;")),
            ("image-selection", &format!("{}{}",
                pick(mixed_images, "fetches:row.windowImages,"),
                pick(mixed_rows, "imageRows:row.windowImageRows,"))),
            ("fetch-images", match (images, mixed_images) {
                (_, true) => "if(state.fetches)windowImages(state);",
                (true, _) => "windowImages(state);",
                _ => "",
            }),
            ("queue-edge", match (selection.start, selection.end) {
                (true, true) => "node._edgeQueue?.();node._startQueue?.();",
                (true, false) => "node._startQueue?.();",
                (false, true) => "node._edgeQueue?.();",
                _ => "",
            }),
            ("reset-rail-slots", if retained { "rail._slots=null;" } else { "" }),
            ("work-init", &optional(development, || format!("node.windowRowWork={{{end_work}frames:0,reads:0,positions:0,mounted:0,removed:0,patches:0,prefix:0,measurements:0,discovered:0,reindexed:0}};"))),
            ("work-discover", counter("node.windowRowWork.discovered++;")),
            ("work-frame", counter("const windowWork=node.windowRowWork;windowWork.frames++;windowWork.reads+=2;")),
            ("work-leave", counter("const work=state.node.windowRowWork;work.positions++;work.removed++;")),
            ("work-enter", counter("windowWork.positions++;windowWork.mounted++;windowWork.patches++;")),
            ("work-publish", counter("windowWork.positions+=wanted.length;windowWork.patches+=wanted.length;")),
        ],
    )?;
    // A slot that the first script made or adopted has a key. Its published item can be stale.
    if baked {
        let slots = include_str!("list-window-baked.js");
        let slots = select_template(slots, "artwork", adoption.artwork);
        source.push_str(&select_template(&slots, "continued", continued));
    }
    let keyed = baked || selection.scroll || selection.keep;
    source.push_if(keyed, include_str!("list-window-item.js"));
    source.push_if(selection.scroll, include_str!("list-window-scroll.js"));
    source.push_if(selection.keep, include_str!("list-window-keep.js"));
    source.push_if(intersection, include_str!("list-window-intersection.js"));
    source.push_str(&lazy_runtime);
    if record_scroll {
        let anchor = select_template(include_str!("list-window-anchor.js"), "window-kept", kept);
        let next = format!("next{padding}");
        let mixed = format!("y+({next}-a[3])");
        let parts: &[(&str, &str)] = if kept {
            &[
                ("recorded-offset", kept_port("a[3]", "a[4]", "(a[4]??a[3])")),
                ("restored-offset", kept_port(&next, "y+(next-a[3])", &mixed)),
            ]
        } else {
            &[("offset-read", &read_offset)]
        };
        source.push_str(&crate::control_emission::parts(&anchor, parts)?);
    }
    if selection.edge_margin {
        let uniform_margin = selection.margin.and_then(EdgeMargin::uniform);
        let (read, [before, after]) = match uniform_margin {
            Some(margin) => ("", margin.expressions("height")),
            None => (
                "const [before,after]=listEdgeMargins(node,height);",
                ["before".into(), "after".into()],
            ),
        };
        source.push_str(&crate::control_emission::parts(
            include_str!("list-window-edge.js"),
            &[
                ("margins", read),
                ("leading-edge", &optional(selection.start, || format!("if(first>0&&node._startQueue&&offsetAt(1)>offset-({before})&&!pins.includes(0))pins.push(0);"))),
                ("trailing-edge", &if selection.end {
                    let nearby = format!("offsetAt(last)<offset+height+{after}");
                    let nearby = if selection.measured_end {
                        let seen = format!("state.near?.(height,{after})");
                        if before == "0" && after == "0" {
                            seen
                        } else if uniform_margin.is_none() {
                            format!("(({before}>0||{after}>0)&&{nearby}||{seen})")
                        } else {
                            format!("({nearby}||{seen})")
                        }
                    } else {
                        nearby
                    };
                    format!("if(last>=end&&node._edgeQueue&&{nearby}&&!pins.includes(last))pins.push(last);")
                } else { String::new() }),
            ],
        )?);
    }
    if selection.fragments {
        // Search copies of unmounted rows, including stubs inside another list.
        let preview = when(selection.lazy)(if scoped {
            "if(row._w){const probe={};row=row._r||windowResolve(probe,{...row});if(probe._windowScope)scopeRetire(probe._windowScope,null);}"
        } else {
            "if(row._w)row=row._r||windowResolve(null,{...row});"
        });
        let read = counter("state.node.windowRowWork.fragments++;");
        let (test, target) = if selection.fragment_children {
            let arg = counter(",work");
            let count = counter("work.fragmentNodes++;");
            source.push_str(&format!(
                "function windowFragmentRow(row,id{arg}){{{count}{preview}return row.attrs.id===id||row.children?.some(child=>windowFragmentRow(child,id{arg}));}}\n"
            ));
            let work = counter(",state.node.windowRowWork");
            let test = format!("{read}return windowFragmentRow(row,id{work})");
            (test, "document.getElementById(id)")
        } else {
            (
                format!("{read}{preview}return row.attrs.id===id"),
                "state.slots.get(index)?.firstElementChild",
            )
        };
        source.push_str(&crate::control_emission::parts(
            include_str!("list-window-fragment.js"),
            &[
                ("fragment-match", &test),
                ("fragment-target", target),
                ("native-link", crate::routes::NATIVE_LINK),
                (
                    "click-fallback",
                    when(route_links)("if(!window.navigation)"),
                ),
            ],
        )?);
    }
    if selection.estimated {
        let work = counter("node.windowRowWork.prefix++;");
        let template = select_template(
            include_str!("list-window-measured.js"),
            "window-element",
            selection.measured_element,
        );
        let template = select_template(&template, "window-kept", kept);
        let template = crate::control_emission::parts(
            &template,
            &[("image-guard", pick(mixed_rows, "state.imageRows&&"))],
        )?;
        let template = select_template(&template, "window-image", selection.image_rows);
        let extent = crate::control_emission::parts(
            &template,
            &[
                ("pitch-binding", if selection.resize_pitch {"let"}else{"const"}),
                ("apply-pitch",if selection.resize_pitch {"if(state.nextPitch&&pitch!==state.nextPitch){pitch=state.pitch=state.nextPitch;invalid=true;}"}else{""}),
                ("width-parameter", if direct_width { "" } else { "widthTarget," }),
                ("width-target", if direct_width { measured_port } else { "widthTarget" }),
                ("indexed-rows", keep("state.indexed=")),
                ("fresh-heights", fresh_only("const fresh=new Set();")),
                ("clear-fresh", fresh_only("fresh.clear();")),
                (
                    "forget-height",
                    if fresh {
                        "{heights.delete(oldKey);fresh.delete(oldKey);}"
                    } else {
                        "heights.delete(oldKey);"
                    },
                ),
                ("record-fresh", fresh_only("fresh.add(key);")),
                ("measured-keys", if fresh { "fresh" } else { "heights" }),
                ("work-add", work),
                ("work-sum", work),
                ("work-search", work),
                (
                    "work-anchor",
                    counter(
                        "node.windowRowWork.resetChecks=(node.windowRowWork.resetChecks??0)+1;",
                    ),
                ),
                (
                    "work-correct",
                    counter(
                        "node.windowRowWork.corrections=(node.windowRowWork.corrections??0)+1;",
                    ),
                ),
                (
                    "retire-approach",
                    approach("if(positions.length){state.a=null;state.y=port.scrollTop;}"),
                ),
                ("reset-approach", approach("state.a=null;")),
                (
                    "reset-rail",
                    // A reset can replace the old rail during travel if the
                    // current viewport still fits at the same offset.
                    approach(
                        "const n=next.length*pitch;if(node._edgeQueue&&actual+state.height<=n)state.publish(n,true);",
                    ),
                ),
                ("travel-before", ""),
                ("scroll-owner", scroll_owner),
                (
                    "save-travel",
                    if selection.measured_end {
                        "state.y=port.scrollTop;if(anchor)anchor.y=state.y;"
                    } else {
                        "if(anchor)anchor.y=port.scrollTop;"
                    },
                ),
                (
                    "focus-reset",
                    focus("node.addEventListener('focusin',()=>{anchor=undefined;},{signal});"),
                ),
                (
                    "approached",
                    &optional(selection.measured_end, || {
                        let count = counter(
                            "const work=node.windowRowWork,key=c?'endChecks':'endPins';work[key]=(work[key]??0)+1;",
                        );
                        // A height change invalidates reach on the old rail, as a width reset does.
                        format!(
                            "state.near=(h,m,c)=>{{{count}const a=state.a;return a?.h===h&&a.n>a.o+h+m&&a.n<=a.x+h+m&&a.n;}};"
                        )
                    }),
                ),
                ("work-reindex", counter("node.windowRowWork.reindexed++;")),
                (
                    "work-measure",
                    counter("node.windowRowWork.measurements++;"),
                ),
            ],
        )?;
        source.push_str(&extent);
    }
    if development {
        return Ok(source);
    }
    // Only the runtime templates and their fixed parts enter this fragment.
    let mut release = String::with_capacity(source.len());
    for line in source.lines().map(str::trim) {
        if !line.is_empty() && !line.starts_with("//") {
            release.push_str(line);
            release.push('\n');
        }
    }
    Ok(release)
}

#[cfg(test)]
mod tests;
