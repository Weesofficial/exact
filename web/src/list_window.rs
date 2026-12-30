//! Plan facts shared by cold projection and the browser window.
use crate::control_emission::{choose, optional, select};
use crate::events::{reach::EdgeMargin, Template};
use crate::plan::{descendants, first_prop, first_style, literal_string, scalar_literal, Plan};
use exact_core_engine::{DevStyleSnapshot, SsrCollection};
use exact_core_plan::lists;
use exact_kernel_style::{Dimension, NodeType, PropId, RowValue, StyleId, StyleProps, StyleValue};
use exact_plan::{
    BindingKind, BindingsRow, EventKind, NodesId, NodesRow, Opcode, RegionKind, Value,
};
use std::collections::{BTreeMap, BTreeSet};

#[path = "list_window_lazy.rs"]
mod lazy;
pub(crate) use lazy::lazy_parent;
mod runtime;
pub(crate) use runtime::{runtime, Adoption, PREVIEW};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Widget {
    Set,
    Grid,
}

#[derive(Clone, Copy)]
pub(crate) struct Window {
    pub widget: Option<Widget>,
    pub pitch: f64,
    pub section_spacing: Option<(f64, f64)>,
    /// Set where a section label chooses the margin next to it.
    pub section_gap: Option<SectionGap>,
    project_sections: bool,
    pub port: Option<f64>,
    pub document: bool,
    /// The rows follow each other from left to right.
    pub across: bool,
    pub measured: bool,
    /// Each item is as wide as the list.
    pub share: bool,
    /// The styles of an item that a snapping strip stops at, on the item in the plan.
    snap: Option<NodesId>,
    padded: bool,
    pub pins: bool,
    keep: Option<exact_plan::Code>,
    estimate: Option<exact_plan::Code>,
    pub end: bool,
    pub start: bool,
    pub scroll: bool,
    /// Bit 1: `scroll-start="end"`. Bit 2: `scrollFollowEnd=true`.
    hold: u8,
    pub fragments: bool,
    patch_items: bool,
    /// A command can scroll smoothly to a row across rows of unknown height.
    glides: bool,
    /// A command can build an item before the strip scrolls to it.
    goals: bool,
    fragment_children: bool,
    pub edge_margin: bool,
    margin: Option<EdgeMargin>,
    pub image_rows: bool,
    pub lazy: bool,
    pub recycle: bool,
    pub item_only_key: bool,
    images: bool,
    /// The page around the list can be covered while the window scrolls another one.
    covered: bool,
    pub row_root: usize,
}

impl Window {
    /// Whether a row can change its height while it is out of view.
    pub fn row_content(self) -> bool {
        self.measured && (self.patch_items || self.section_gap.is_some())
    }

    // Both the viewport and the snapshot limit the number of rows in the HTML.
    pub fn cold_count(self, list: &SsrCollection) -> usize {
        list.rows.len().min(cold_rows(self.port, self.pitch))
    }

    pub fn complete(self, list: Option<&SsrCollection>) -> bool {
        list.is_some_and(|list| self.cold_count(list) == list.count)
    }

    pub fn row_fields(self, plan: &Plan, scope: &crate::expr::Scope) -> Result<String, String> {
        let mut fields = if let Some(code) = self.estimate {
            // The computed width of a snapping strip is no estimate.
            let unknown = if self.snap.is_some() { 0 } else { 32 };
            format!(
                ",windowPitch:Math.max(1,{}||{unknown})",
                crate::expr::lower(plan, code, scope)?
            )
        } else {
            format!(",windowPitch:{}", self.pitch)
        };
        match self.widget {
            Some(Widget::Set) => fields.push_str(",windowWidget:'set'"),
            Some(Widget::Grid) => fields.push_str(",windowWidget:'grid'"),
            None => (),
        }
        if let Some((top, inset)) = self.section_spacing {
            fields.push_str(&format!(",sectionTop:{top},sectionInset:{inset}"));
        }
        if let Some(gap) = self.section_gap {
            fields.push_str(&format!(",sectionGap:{},sectionBare:{}", gap.top, gap.bare));
            if let Some(following) = gap.following {
                fields.push_str(&format!(",sectionHeader:{following}"));
            }
        }
        if let Some(code) = self.keep {
            fields.push_str(&format!(
                ",windowKeep:{}",
                crate::expr::lower(plan, code, scope)?
            ));
        }
        if let Some(item) = self.snap {
            let styles = snap_styles(plan, item).unwrap_or_default();
            fields.push_str(&format!(",windowSnap:{}", crate::resource::quote(&styles)));
        }
        if self.hold != 0 {
            fields.push_str(&format!(",windowHold:{}", self.hold));
        }
        let mixed = |fact: fn(&Window) -> bool| windows(plan).values().any(|w| !fact(w));
        for (selected, property) in [
            (self.padded, ",windowPadded:true"),
            (self.across, ",windowAcross:true"),
            (self.share, ",windowShare:true"),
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

/// The rows that the HTML holds before the page knows the height of the list.
fn cold_rows(port: Option<f64>, pitch: f64) -> usize {
    ((port.unwrap_or(960.0) / pitch).ceil() as usize).saturating_add(1)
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

/// Where a list asks to open and to stay, as `Window::hold`. Lowering checks the word.
fn hold(plan: &Plan, node: &NodesRow) -> Option<u8> {
    let read = |id| first_prop(plan, node, id).map(|b| scalar_literal(plan, b.expr));
    let opens = read(PropId::ScrollStart).flatten();
    let opens = opens.as_ref().and_then(Value::as_str) == Some("end");
    let follows = match read(PropId::ScrollFollowEnd) {
        None => false,
        Some(Some(Value::Bool(follows))) => follows,
        Some(_) => return None,
    };
    Some(u8::from(opens) | u8::from(follows) << 1)
}

/// Why this list can't keep its place at the end, if it asks for that.
pub(crate) fn end_refusal(plan: &Plan, id: NodesId) -> Option<&'static str> {
    let node = plan.node(id);
    if node.node_type != NodeType::List as u8 {
        return None;
    }
    match hold(plan, &node) {
        Some(0) => None,
        None => Some("On the web `scrollFollowEnd` is `true` or `false`, not an expression."),
        Some(_) => match pitch(plan, id) {
            None => Some("The web draws every row of this list at once, so it can't open or stay at its end."),
            Some(window) if window.document => Some("This list grows with its page, so it has no end of its own to scroll to."),
            Some(_) => None,
        },
    }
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
            .is_some_and(|v| {
                values
                    .iter()
                    .any(|word| v.trim().eq_ignore_ascii_case(word))
            })
    };
    let allows = |n: &NodesRow, id, values: &[&str]| !has_style(n, id) || one_of(n, id, values);
    let in_flow = |n: &NodesRow| {
        allows(n, PositionType, &["static", "relative"])
            && !any_style(n, &[Top, Right, Bottom, Left, Transform])
    };
    let across = node.node_type == NodeType::List as u8 && lists::runs_across(plan, id);
    (node.node_type == NodeType::List as u8
        && matches!(prop(node, PropId::Virtualized), Some(Value::Bool(true)))
        && (across || allows(node, Display, &["block"]))
        && plan.nodes_at(Some(id), node.arm).next().is_none()
        && in_flow(node)
        && (across || !has_style(node, RowGap) && !has_style(node, ScrollSnapType)))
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
    let sectioned = prop(node, PropId::ListStyle)
        .is_some_and(|value| matches!(value.as_str(), Some("plain" | "grouped" | "inset-grouped")));
    let chosen = |id| sectioned.then(|| chosen_margin(plan, &row, id)).flatten();
    let chosen_top = chosen(MarginTop);
    let chosen_bottom = chosen(MarginBottom);
    // A negative margin makes a slot shorter than its row, and a computed one can be negative.
    // Contract refuses both on this element, except in `margin-block`.
    let overlaps = |margin| {
        has_style(&row, margin)
            && !(margin == MarginBottom && chosen_bottom.is_some())
            && !(margin == MarginTop && chosen_top.is_some())
            && !style(&row, margin).is_some_and(|value| match value.as_str() {
                Some(text) => !text.contains('-'),
                None => matches!(value, Value::Number(n) if n >= 0.),
            })
    };
    // Past its `max-height`, a row that doesn't clip paints over the rows after it.
    let spills = kind != Some(Image)
        && has_style(&row, MaxHeight)
        && !one_of(&row, OverflowY, &["hidden", "clip", "auto", "scroll"]);
    let share = across
        && first_style(plan, &row, Width).and_then(|b| literal_string(plan, b.expr))
            == Some("100%");
    let mut snap = None;
    if has_style(node, ScrollSnapType) && !one_of(node, ScrollSnapType, &["none"]) {
        let item = NodesId(root as u32);
        snap = (!snap_styles(plan, item)?.is_empty()).then_some(item);
    }
    if share || snap.is_some() {
        exact_across(plan, node, &row, share).then_some(())?;
    }
    let fits = if across {
        fits_across(plan, node, &row, share)
            && ![MarginLeft, MarginRight, MarginInlineStart, MarginInlineEnd]
                .into_iter()
                .any(overlaps)
    } else {
        !spills
            && pixels(MinHeight)
            && pixels(MaxHeight)
            && (variable || pixels(Height))
            && ![MarginTop, MarginBottom].into_iter().any(overlaps)
    };
    (plan.regions_at(None, Some(arm)).next().is_none()
        && (passive || matches!(tag.as_str(), "a" | "button"))
        && in_flow(&row)
        && fits
        && allows(&row, Display, &["block", "flex", "grid"]))
    .then_some(())?;
    // The platform button bezel can impose its own minimum height.
    let plain = passive || one_of(&row, Appearance, &["none"]);
    let edges = [PaddingTop, PaddingBottom, BorderWidthTop, BorderWidthBottom];
    let (size, overflow, padding, estimated) = if across {
        (Width, OverflowX, PaddingLeft, PropId::EstimatedItemWidth)
    } else {
        (Height, OverflowY, PaddingTop, PropId::EstimatedItemHeight)
    };
    let declared = style(&row, size).and_then(fixed_pixels);
    let fixed = declared
        .filter(|_| !across && plain && !any_style(&row, &edges) && !any_style(&row, &other));
    allows(node, overflow, &["auto", "scroll"]).then_some(())?;
    let port = style(node, size).and_then(fixed_pixels);
    let content = ["none", "auto", "min-content", "max-content", "fit-content"];
    // The page measures a height it cannot know here.
    let bounded = !allows(node, Height, &content) || !allows(node, MaxHeight, &content);
    let flex_port = style(node, FlexGrow).and_then(positive).is_some()
        && matches!(style(node, MinHeight), Some(Value::Number(0.0)));
    let document = !bounded && !flex_port;
    // Document ports already account for padding via the rail bounding rect.
    let padded =
        !document && (has_style(node, padding) || across && has_style(node, PaddingInlineStart));
    if document {
        (one_of(node, Display, &["block"])
            && one_of(node, MaxHeight, &["none"])
            && !any_style(node, &[Height, MinHeight, FlexGrow, FlexBasis, OverflowY]))
        .then_some(())?;
        for site in crate::mode::ancestry(plan, crate::mode::parent(plan, node)) {
            // A constrained ancestor can shrink the auto-overflow list into its own port.
            let owner = plan.node(site);
            let kind = NodeType::from_wire(owner.node_type);
            // The window scrolls this box. Its own admission checks the boxes around it.
            if crate::page_scroll::scrolls(plan, site) {
                break;
            }
            (!matches!(kind, Some(NodeType::ScrollView | NodeType::List))
                && in_flow(&owner)
                && !any_style(&owner, &[OverflowY, OverflowX])
                && [Height, MaxHeight, FlexBasis]
                    .into_iter()
                    .all(|s| allows(&owner, s, &content)))
            .then_some(())?;
        }
    }
    let keep = first_prop(plan, node, PropId::KeepMounted).map(|b| b.expr);
    // The page reads the width of its list. A document holds the first two pages of a pager.
    let whole = share.then(|| port.unwrap_or(960.));
    let (pitch, estimate) = match whole.or(fixed).or(declared.filter(|_| across)) {
        Some(n) => (n, None),
        None => {
            let estimate = first_prop(plan, node, estimated).map(|b| b.expr);
            match estimate.and_then(|expr| scalar_literal(plan, expr)) {
                Some(value) => (positive(value)?, None),
                None => (32.0, estimate),
            }
        }
    };
    let hold = hold(plan, node)?;
    // The HTML already holds every row of a short list that is written out in the source.
    if bounded
        && hold == 0
        && !flex_port
        && port.is_none()
        && estimate.is_none()
        && crate::list_hint::literal_list_count(plan, region.subject)
            .is_some_and(|count| count <= cold_rows(port, pitch))
    {
        return None;
    }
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
    let dynamic = |code| !exact_plan::bytecode::is_literal(plan, plan.code(code));
    let changing = |site: usize, node: &NodesRow| {
        !node.handlers.is_empty()
            || matches!(
                NodeType::from_wire(node.node_type),
                Some(NodeType::TextInput | NodeType::Control | NodeType::Video)
            )
            || crate::plan::bindings(plan, node).any(|binding| dynamic(binding.expr))
            // A shared component's prop has a literal placeholder. Its caller supplies the value.
            || plan.uses_at(Some(NodesId(site as u32)), node.arm).any(|(_, call)| {
                call.args.iter().any(|arg| dynamic(plan.arg(arg).expr))
            })
    };
    let end = plan.events(node).any(|event| event == EventKind::Reachend);
    let margin = match prop(node, PropId::ReachMargin) {
        Some(value) => value.as_str().and_then(EdgeMargin::parse),
        None if first_prop(plan, node, PropId::ReachMargin).is_none() => {
            Some(EdgeMargin::default())
        }
        None => None,
    };
    let mut image_rows = tag == "img";
    let mut pins = keep.is_some();
    let mut patch_items = false;
    let mut special = false;
    let regions = reached(plan, vec![(None, row.arm)], |site, node| {
        patch_items = patch_items || changing(site, node);
        special = special || lazy::special(plan, node);
        image_rows |= node.node_type == Image as u8
            && crate::projection::nodes::plan_element(plan, node)
                .is_ok_and(|(tag, _)| tag == "img");
        pins |= can_pin(plan, node);
        true
    });
    let edge_margin =
        end && fixed.is_none() || (start || end) && margin.is_none_or(EdgeMargin::nonzero);
    let fragments = fragment_children || row_id(&row, 0);
    patch_items |= !regions.is_empty();
    let (lazy, item_only_key) = lazy::classify(plan, arm, &row, root, region, fragments);
    // A browser follows the element it stopped at, so that element keeps its item.
    let recycle = lazy && patch_items && !special && snap.is_none();
    let image = |node: &NodesRow, _| lazy::image(plan, node);
    // Section margins collapse in ordinary flow. An absolute slot already
    // includes the preceding section's full bottom margin in its measured height.
    let (section_spacing, section_gap) = if sectioned {
        // Contract checks the section margins. Its footer can still depend on layout or mode.
        let top = chosen_top
            .map(|(bare, _)| bare)
            .or_else(|| fixed_margin(plan, &crate::mode::style(plan, &row, MarginTop)?))?;
        if let Some((bare, bottom)) = chosen_bottom {
            // The stylesheet collapses the chosen margin with the next section's top.
            (
                Some((0., top)),
                Some(SectionGap {
                    top,
                    bare,
                    margin: bottom,
                    following: None,
                }),
            )
        } else {
            // The browser collapses a permanent footer's margin through its section
            // inside the slot. Only the part of the next top beyond both margins remains.
            let bottom = fixed_margin(plan, &crate::mode::style(plan, &row, MarginBottom)?)?;
            let footer = plan
                .nodes_at(Some(NodesId(root as u32)), Some(arm))
                .find_map(|(site, node)| footer_margin(plan, NodesId(site as u32), &node))
                .unwrap_or(0.);
            let inset = top.min(bottom.max(footer));
            let following = top - inset;
            if let Some((bare, margin)) = chosen_top {
                // The first position pays the opening inset only without a header.
                (
                    Some((following, 0.)),
                    Some(SectionGap {
                        top: 0.,
                        bare,
                        margin,
                        following: Some(following),
                    }),
                )
            } else {
                (Some((following, inset)), None)
            }
        }
    } else {
        (None, None)
    };
    let role = fixed_role(plan, id).filter(|_| section_spacing.is_none());
    let widget = match role.as_deref().and_then(crate::press_keys::applied) {
        Some("grid" | "treegrid") => Some(Widget::Grid),
        Some("listbox" | "menu" | "tree" | "tablist" | "radiogroup" | "feed") => Some(Widget::Set),
        _ => None,
    };
    Some(Window {
        widget,
        pitch,
        section_spacing,
        section_gap,
        project_sections: lazy
            && section_spacing.is_some()
            && prop(node, PropId::AccessibilityRole).is_none(),
        port,
        document,
        across,
        measured: fixed.is_none(),
        share,
        snap,
        glides: fixed.is_none()
            && (crate::commands::selected(plan).smooth_seek
                || crate::commands::selected(plan).seek && scrolls_smoothly(plan)),
        goals: across && crate::commands::selected(plan).seek,
        padded,
        keep,
        estimate,
        pins,
        start,
        scroll,
        hold,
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
        covered: document && crate::page_scroll::selected(plan) && crate::routes::layered(plan),
        row_root: root,
    })
}

/// Whether every item of a strip has a width that is known before the item is built.
fn exact_across(plan: &Plan, list: &NodesRow, item: &NodesRow, share: bool) -> bool {
    use StyleId::*;
    let code = |b: BindingsRow| plan.code(b.expr);
    let written = first_style(plan, item, Width).is_some_and(|width| {
        let estimate = first_prop(plan, list, PropId::EstimatedItemWidth).map(code);
        let of_item = [Opcode::LoadItem, Opcode::LoadIndex]
            .into_iter()
            .any(|op| !crate::active::access(plan, width.expr, op).is_empty());
        scalar_literal(plan, width.expr)
            .and_then(fixed_pixels)
            .is_some()
            || !of_item && estimate == Some(code(width))
    });
    let changes = [
        MinWidth,
        MaxWidth,
        MarginLeft,
        MarginRight,
        MarginInlineStart,
        MarginInlineEnd,
    ];
    let edges = [
        PaddingLeft,
        PaddingRight,
        PaddingInlineStart,
        PaddingInlineEnd,
        BorderWidthLeft,
        BorderWidthRight,
        // A style without a width draws a border of medium width.
        BorderStyleLeft,
        BorderStyleRight,
        SafeArea,
    ];
    let without = |ids: &[StyleId]| ids.iter().all(|&id| first_style(plan, item, id).is_none());
    // Padding and borders are part of the width only in a border box.
    let boxed = first_style(plan, item, BoxSizing)
        .is_some_and(|b| literal_string(plan, b.expr) == Some("border-box"));
    (share || written)
        && without(&changes)
        && (boxed || without(&edges))
        // The snap positions scroll with the list only where it is their containing block.
        && first_style(plan, list, PositionType)
            .is_none_or(|b| literal_string(plan, b.expr) == Some("relative"))
}

/// The declarations that make an element without content a snap position of this item, or nothing if
/// it has no position. None if they depend on state, if a margin is not in pixels, or if an element
/// inside the item has a position of its own.
fn snap_styles(plan: &Plan, item: NodesId) -> Option<String> {
    use StyleId::*;
    let node = plan.node(item);
    let mut inside = false;
    reached(plan, vec![(Some(item), node.arm)], |_, node| {
        inside |= first_style(plan, node, ScrollSnapAlign).is_some();
        true
    });
    if inside {
        return None;
    }
    let mut css = String::new();
    let align = first_style(plan, &node, ScrollSnapAlign);
    if align.is_none_or(|b| literal_string(plan, b.expr) == Some("none")) {
        return Some(css);
    }
    for (id, name) in [
        (ScrollSnapAlign, "scroll-snap-align"),
        (ScrollSnapStop, "scroll-snap-stop"),
        (ScrollMarginLeft, "scroll-margin-left"),
        (ScrollMarginRight, "scroll-margin-right"),
    ] {
        let Some(binding) = first_style(plan, &node, id) else {
            continue;
        };
        match scalar_literal(plan, binding.expr)? {
            Value::Number(n) => css.push_str(&format!("{name}:{n}px;")),
            _ if matches!(id, ScrollMarginLeft | ScrollMarginRight) => {
                let length = crate::list_hint::literal_length(plan, binding.expr, id)?;
                css.push_str(&format!("{name}:{length};"));
            }
            value => css.push_str(&format!("{name}:{};", value.as_str()?)),
        }
    }
    Some(css)
}

/// Whether a slot that fits one item draws it as the row that holds them all would.
fn fits_across(plan: &Plan, list: &NodesRow, item: &NodesRow, share: bool) -> bool {
    use StyleId::*;
    let all = |node: &NodesRow, ids: &[StyleId], test: &dyn Fn(&BindingsRow) -> bool| {
        crate::plan::bindings(plan, node)
            .filter(|b| b.kind == BindingKind::Style && ids.iter().any(|&id| b.id == id as u16))
            .all(|b| test(&b))
    };
    // Items share a baseline, and a slot knows only its own.
    let side = |b: &BindingsRow| {
        literal_string(plan, b.expr).is_some_and(|side| !side.contains("baseline"))
    };
    let points = |b: &BindingsRow| !lists::names_share(plan, b);
    // An automatic margin takes the space that the items leave.
    let held = |b: &BindingsRow| !lists::spells(plan, b, "auto");
    let margins = [MarginLeft, MarginRight, MarginInlineStart, MarginInlineEnd];
    let sizes = [
        Width,
        MinWidth,
        MaxWidth,
        PaddingLeft,
        PaddingRight,
        PaddingInlineStart,
        PaddingInlineEnd,
    ];
    all(list, &[AlignItems], &side)
        && all(item, &[AlignSelf], &side)
        && all(item, &sizes, &|b| {
            share && b.id == Width as u16 || points(b)
        })
        && all(item, &margins, &|b| points(b) && held(b))
        && all(item, &[FlexGrow, FlexBasis], &|_| false)
}

fn margin_length(plan: &Plan, binding: &BindingsRow, value: &Value) -> Option<f64> {
    let (style, _) = crate::mode::read(plan, binding, value, 0).ok()?;
    let RowValue::Dimension(length) = style.get(StyleId::from_bit(binding.id.into())?) else {
        return None;
    };
    Some(f64::from(length.at_basis(&Default::default(), 0.)))
}

fn fixed_margin(plan: &Plan, binding: &BindingsRow) -> Option<f64> {
    margin_length(plan, binding, &scalar_literal(plan, binding.expr)?)
}

/// The rail uses one inset for every row and every mode the footer can take.
fn footer_margin(plan: &Plan, site: NodesId, node: &NodesRow) -> Option<f64> {
    let binding = exact_core_plan::lists::section_footer_margin(plan, node)?;
    let value = scalar_literal(plan, binding.expr)?;
    if let Value::Number(_) = value {
        return positive(value);
    }
    let mut margin = None;
    for tuple in crate::mode::control_tuples(plan, site) {
        let (style, _) = crate::mode::read(plan, &binding, &value, tuple).ok()?;
        let Dimension::Points(px) = style.margin_bottom else {
            return None;
        };
        if px <= 0.
            || style.relative.get(StyleId::MarginBottom).is_some()
            || *margin.get_or_insert(px) != px
        {
            return None;
        }
    }
    margin.map(f64::from)
}

/// A header chooses the top margin or a footer the bottom.
#[derive(Clone, Copy)]
pub(crate) struct SectionGap {
    pub top: f64,
    /// The margin without the label.
    bare: f64,
    margin: exact_plan::Code,
    /// The top margin after the first position when the header is absent.
    pub following: Option<f64>,
}

impl SectionGap {
    /// The margin next to a label is the smaller of the two lengths in the plan.
    pub fn labelled(self, plan: &Plan, scope: &crate::expr::Scope) -> Result<String, String> {
        let margin = crate::expr::lower(plan, self.margin, scope)?;
        Ok(format!("({margin})<{}", self.bare))
    }
}

/// The larger margin belongs to the section without its label.
fn chosen_margin(plan: &Plan, row: &NodesRow, id: StyleId) -> Option<(f64, exact_plan::Code)> {
    let binding = crate::mode::style(plan, row, id)?;
    if scalar_literal(plan, binding.expr).is_some() {
        return None;
    }
    let mut bare = 0_f64;
    exact_core_plan::binding_closed_values(plan, &binding, |value| {
        bare = bare.max(margin_length(plan, &binding, &value).filter(|n| *n >= 0.)?);
        Some(())
    })?;
    Some((bare, binding.expr))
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

/// Every vertical word of the window's script, for the axis of the list at hand.
const ACROSS: &[(&str, &str)] = &[
    ("({port})=>port.scrollHeight", "(state,port=state.port)=>port.scrollHeight"),
    ("port.scrollTop", "port[state.at]"),
    ("port.scrollHeight", "port[state.extent]"),
    ("port.clientHeight", "port[state.page]"),
    ("scrollTo({top:", "scrollTo({[state.edge]:"),
    ("rail.style.height", "rail.style[state.size]"),
    ("state={rail,", "state={...row.windowAcross?{across:true,at:'scrollLeft',page:'clientWidth',extent:'scrollWidth',size:'width',edge:'left',far:'right'}:{at:'scrollTop',page:'clientHeight',extent:'scrollHeight',size:'height',edge:'top',far:'bottom'},gap:0,rail,"),
    ("overflow-anchor:none;flex:none'", "overflow-anchor:none;flex:none'+(row.windowAcross?';align-self:stretch;align-items:inherit':'')"),
    ("windowSlotStyle(", "windowSlotStyle(state,"),
    ("'position:absolute;inset-inline:0;top:'", "(state.across?'position:absolute;display:flex;align-items:inherit;inset-block:0;width:max-content;left:':'position:absolute;inset-inline:0;top:')"),
    ("getComputedStyle(node).paddingTop", "getComputedStyle(node)[state.across?'paddingLeft':'paddingTop']"),
    // The width of a vertical list decides the heights of its rows, and the height of a strip the
    // widths of its items.
    ("contentRect:{width:next,height}} of entries){", "contentRect:box} of entries){const next=box[state.across?'height':'width'],height=box[state.size];"),
    // A section that sheds its footer is in a vertical list, and has no slot there.
    ("pending.set(key,height-shed", "pending.set(key,-shed+height"),
    ("pending.set(key,height", "pending.set(key,!height&&state.across&&!slot.firstElementChild.getClientRects().length?null:height"),
    ("state.offsetAt=i=>i*pitch", "state.offsetAt=i=>i*pitch-(i&&i>=rows.length?state.gap:0)"),
    ("useVisit();state.reuse", "useVisit();if(heights.gap)pitch=state.pitch+=state.gap=heights.gap;state.reuse"),
    ("if(state.nextPitch&&pitch!==state.nextPitch){pitch=state.pitch=state.nextPitch;", "const gap=state.across?parseFloat(getComputedStyle(node).columnGap)||0:0,wide=state.nextPitch+gap;let spaced=false;if(gap!==state.gap||pitch!==wide){spaced=!invalid&&pitch===state.nextPitch+state.gap;state.gap=gap;pitch=state.pitch=wide;"),
    // Home and End scroll no strip.
    ("if(port===node&&'onscrollend'", "if(!state.across&&port===node&&'onscrollend'"),
    ("!/^(ArrowUp|ArrowDown|PageUp|PageDown|Home|End| )$/.test", "!(state.across?/^Arrow(Left|Right)$/:/^(ArrowUp|ArrowDown|PageUp|PageDown|Home|End| )$/).test"),
    ("node.getBoundingClientRect().top+node.clientTop", "node.getBoundingClientRect()[state.edge]+(state.across?node.clientLeft:node.clientTop)"),
    ("!rect?.height||rect.top>=bottom||rect.bottom<=top", "!rect?.[state.size]||rect[state.edge]>=bottom||rect[state.far]<=top"),
    ("within=top-rect.top", "within=top-rect[state.edge]"),
];

/// The script for a page with a strip, which can hold vertical lists too.
pub(crate) fn turned(source: String, across: bool) -> String {
    let turn = |source: String, (from, to): &(&str, &str)| source.replace(from, to);
    let table = if across { ACROSS } else { &[] };
    table.iter().fold(source, turn)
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

/// Includes constant derives, which can remain runtime reads in the emitted role.
pub(crate) fn fixed_role(plan: &Plan, id: NodesId) -> Option<String> {
    crate::projection::props::constant(plan, id.0 as usize, PropId::AccessibilityRole, true)
}

pub(crate) fn pitch(plan: &Plan, id: NodesId) -> Option<Window> {
    windows(plan).get(&(id.0 as usize)).copied()
}

/// Whether the HTML of a virtualized list lacks rows that only a script can add. `live` markup
/// leaves the rows of a list without a window to the script.
pub(crate) fn unfinished(plan: &Plan, runner: &DevStyleSnapshot, view: u32, live: bool) -> bool {
    let site = runner.view_site(view).unwrap();
    let list = runner.collection(view);
    match pitch(plan, site) {
        Some(window) => !window.complete(list),
        None => list.is_some_and(|list| {
            let blank = live
                && list.count > 0
                && !visit_list(plan, site)
                && !crate::routes::split::pane(plan, site.0 as usize);
            blank || list.rows.len() < list.count
        }),
    }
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
    reached(plan, lists, |_, node| {
        !matches!(
            NodeType::from_wire(node.node_type),
            Some(NodeType::List | NodeType::ScrollView)
        )
    })
}

/// Text in a measured row must invalidate the row even when a component draws it.
pub(crate) fn measured_nodes(plan: &Plan) -> BTreeSet<usize> {
    let mut nodes = BTreeSet::new();
    let roots = windows(plan)
        .values()
        .filter(|window| window.row_content())
        .map(|window| (None, plan.node(NodesId(window.row_root as u32)).arm))
        .collect();
    reached(plan, roots, |id, _| {
        nodes.insert(id);
        true
    });
    nodes
}

// A shared component has no lexical parent, so walk to it from its calls. `enter` sees each
// node on the way and says whether to walk its children. The answer is the regions reached.
fn reached(
    plan: &Plan,
    mut pending: Vec<(Option<NodesId>, Option<exact_plan::ArmsId>)>,
    mut enter: impl FnMut(usize, &NodesRow) -> bool,
) -> BTreeSet<usize> {
    let mut regions = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let scopes = std::cell::LazyCell::new(|| exact_core_regions::template::component_scopes(plan));
    while let Some((parent, arm)) = pending.pop() {
        for (i, node) in plan.nodes_at(parent, arm) {
            if enter(i, &node) {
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

pub(crate) fn contains_node(plan: &Plan, node: &NodesRow) -> bool {
    contains(plan, crate::mode::parent(plan, node))
}

/// Whether what `parent` holds is in a row of a windowed list.
pub(crate) fn contains(plan: &Plan, parent: Option<NodesId>) -> bool {
    crate::mode::ancestry(plan, parent).any(|site| {
        NodeType::from_wire(plan.node(site).node_type) == Some(NodeType::List)
            && pitch(plan, site).is_some()
    })
}

pub(crate) fn widgets(plan: &Plan) -> bool {
    windows(plan).values().any(|w| w.widget.is_some())
}

/// `scroll-behavior` can make a scroll without a `behavior` smooth.
fn scrolls_smoothly(plan: &Plan) -> bool {
    plan.view_bindings().any(|b| {
        b.kind == BindingKind::Style
            && b.id == StyleId::ScrollBehavior as u16
            && literal_string(plan, b.expr) != Some("auto")
    })
}

pub(crate) fn glides(plan: &Plan) -> bool {
    windows(plan).values().any(|w| w.glides)
}

pub(crate) fn across(plan: &Plan) -> bool {
    windows(plan).values().any(|w| w.across)
}

pub(crate) fn padded(plan: &Plan) -> bool {
    windows(plan).values().any(|w| w.padded)
}

pub(crate) fn holds_end(plan: &Plan) -> bool {
    windows(plan).values().any(|w| w.hold != 0)
}

/// The lists that the window scrolls.
pub(crate) fn document_lists<'a>(plan: &'a Plan) -> impl Iterator<Item = NodesRow> + 'a {
    let lists = windows(plan).iter().filter(|(_, window)| window.document);
    lists.map(|(&site, _)| plan.node(NodesId(site as u32)))
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    !windows(plan).is_empty()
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
    let (before, after) = if document_window {
        let pending = if split {
            "if(top===undefined){top=recorded;waiting=outside=true;}"
        } else {
            "if(top===undefined){top=recorded;waiting=true;}"
        };
        (
            "const [left,recorded]=saved?.window||[0,0];let top=recorded;",
            pending,
        )
    } else {
        ("", "const [left,top]=saved?.window||[0,0];")
    };
    crate::control_emission::parts(
        runtime,
        &[
            ("scroll-binding", choose(keep_rows, "let", "const")),
            ("restore-row", &restore_row),
            ("window-before", before),
            ("window-after", after),
        ],
    )
}

pub(crate) fn styles_rows(plan: &Plan, site: usize, virtualized: exact_plan::BindingsRow) -> bool {
    !windows(plan).contains_key(&site)
        && !matches!(
            scalar_literal(plan, virtualized.expr),
            Some(Value::Bool(false))
        )
}

pub(crate) fn containment(plan: &Plan) -> bool {
    plan.nodes.iter().enumerate().any(|(i, node)| {
        first_prop(plan, &node, PropId::Virtualized).is_some_and(|b| styles_rows(plan, i, b))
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
                // As in `include`, lists whose margins differ read them from their elements.
                self.margin = match (self.reach, other.reach) {
                    (_, false) => self.margin,
                    (false, true) => other.margin,
                    (true, true) => {
                        let uniform = |margin: Option<EdgeMargin>| margin.and_then(EdgeMargin::uniform);
                        let own = uniform(self.margin);
                        let margin = own.filter(|_| own == uniform(other.margin));
                        if self.end { margin } else { Some(EdgeMargin::start_only(margin)) }
                    }
                };
                self.reach |= other.reach;
                self.page_items_indexed = self.page_items_indexed.or(other.page_items_indexed);
                self.lazy |= other.lazy;
                self.recycle |= other.recycle;
            }
        }
    };
}

window_flags! {
    window,
    widgets => window.widget.is_some(),
    sections => window.section_spacing.is_some(),
    pub section_gaps => window.section_gap.is_some(),
    section_headers => window.section_gap.is_some_and(|gap|gap.following.is_some()),
    project_sections => window.project_sections,
    document => window.document,
    element => !window.document,
    proven => !window.measured,
    estimated => window.measured,
    measured_document => window.measured && window.document,
    measured_element => window.measured && !window.document,
    padded => window.padded,
    pub across => window.across,
    shares => window.share,
    pub snaps => window.snap.is_some(),
    pins => window.pins,
    keep => window.keep.is_some(),
    resize_pitch => window.estimate.is_some() || window.across,
    unpinned => !window.pins,
    pub measured_reach => (window.start || window.end) && window.measured,
    pub measured_end => window.end && window.measured,
    start => window.start,
    end => window.end,
    pub scroll => window.scroll,
    pub holds_end => window.hold != 0,
    pub(crate) fragments => window.fragments,
    pub(crate) patch_items => window.patch_items,
    literal_items => !window.patch_items,
    row_content => window.row_content(),
    glides => window.glides,
    goals => window.goals,
    fragment_children => window.fragment_children,
    images => window.images,
    covered => window.covered,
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

/// Whether an element that leaves the window can show another row.
pub(crate) fn recycles(plan: &Plan) -> bool {
    windows(plan).values().any(|window| window.recycle)
}

/// Write the custom styles and the symbol of the row that a recycled element now shows.
pub(crate) fn wire_recycling(
    windows: &mut String,
    plan: &Plan,
    census: &crate::census::Census,
    rows: crate::projection::nodes::LiveRows,
) -> Result<(), String> {
    if !census.list_windows.recycle {
        return Ok(());
    }
    let artwork = crate::projection::nodes::reused_artwork(plan, rows);
    windows.patch("/*list.artwork*/", artwork)?;
    if !crate::expr::Helper::Custom.needed(plan) {
        return Ok(());
    }
    // A recycled node changes owners even when both rows have a style attribute.
    windows.after(
        "function windowReuse(node,row){",
        "if(node._customAttrs||row.attrs.$css)node.removeAttribute('style');node._customStyle=node._customAttrs=node._row=null;",
    )?;
    let mut step = crate::bindings::custom_step(plan).to_owned();
    if census.sdui_document {
        windows.after("function windowReuse(node,row){", "node._x3st=null;")?;
        if !census.development {
            let write = crate::sdui::publish::ROW_STYLE;
            step.push_str(&format!("if(name==='style'){{{write}continue;}}"));
        }
    }
    windows.after("const value=attrs[name];", &step)
}

#[cfg(test)]
mod tests;
