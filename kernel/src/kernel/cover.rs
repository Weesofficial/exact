//! What a native container covers of a box (@ref LLP 1075.003 §3.5, §3.7).
//!
//! The host measures what its controller's bars take of a route — a
//! navigation bar over its top edge, a tab bar over its bottom — and the
//! kernel lays the route out inside what is left, as it lays a page out
//! inside `env(safe-area-inset-*)`: the covered edges add to the box's
//! padding. A box that a native bar replaces outright (a header whose
//! heading the bar shows) is covered whole and laid out as `display: none`;
//! one whose place the bar keeps in the page (a root tablist with a row
//! between it and the panels, LLP 1083.000 D4) is laid out as an empty box
//! as tall as the bar's room (`Room`).
//! Authored rows never change, and a host that reports nothing (the web,
//! Linux, the agent's presentation) lays out exactly as authored.
//!
//! A scroller whose content the platform itself insets — UIKit's adjusted
//! content inset under a navigation bar and over the home indicator — is
//! reported by those insets (`Inset`): its content box for layout excludes
//! them, so content that fills the scroller's height rests between the bar
//! and the indicator, while the content keeps its place (the platform's
//! inset moves it) and its published scroll extent leaves them out (the
//! platform adds them back). Scrolling content still passes under both.
//!
//! A covered route is a content owner (@ref LLP 1123 D3, D4): its cover is
//! its chrome's clearance, the owner's local inset on each edge its padding
//! executes. Clearance adds to the authored padding, as SwiftUI's safe area
//! adds to `padding()`, except where that padding already clears the inset
//! (it reads `env(safe-area-inset-<edge>)` or `var(--exact-safe-area-inset-
//! <edge>)`): the edge is then the larger of the two. `-exact-safe-area`
//! turns an edge's clearance off; the author pads it themselves. A header
//! the bar replaces neither clears nor is credited.
//!
//! The margins a platform's own list gives a grouped list's cards and cells
//! are a claim of the same kind (`grouped::GroupedMargins`), set here.

use super::Kernel;
use crate::arena::NodeArena;
use crate::error::{KernelError, LayoutError};
use crate::id::ViewId;
use crate::layout::LayoutMirror;
use crate::style::{Dimension, Edge, Region};

/// A host container's claim on one box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HostCover {
    /// Points the container's bars cover at the top, right, bottom and left
    /// edges, added to the box's padding.
    Edges([f32; 4]),
    /// Replaced by a native control: the box takes no space.
    Whole,
    /// Replaced by a native bar that shows some nodes inside the box in
    /// views of its own (LLP 1141.004 D2): the box takes no space, as under
    /// `Whole`, but a block the host gives a node inside it is laid out and
    /// shown. A block the kernel implies (a popover's) waits, as under
    /// `Whole`.
    Bar,
    /// Replaced by a native bar that keeps the box's place in the page: the
    /// box is this many points tall, with no padding or border, and what it
    /// holds takes no space and hides, as under `Whole`.
    Room(f32),
    /// A scroller the platform insets by these points at its top and bottom
    /// edges: subtracted from its content box's height for layout, never
    /// moving the content, and left out of its published extent.
    Inset([f32; 2]),
    /// Space occupied by native scrollers on the right and bottom edges.
    /// Overlay scrollers report zero; authored padding stays unchanged.
    Gutter([f32; 2]),
    /// Space the native table leaves above and below this row, outside its cell.
    RowSpacing([f32; 2]),
}

impl HostCover {
    /// Whether the box takes no space: replaced by a native control or bar.
    pub fn replaces(self) -> bool {
        matches!(self, HostCover::Whole | HostCover::Bar)
    }

    /// Whether what the box holds takes no space and hides: replaced whole,
    /// by a bar, or by one that keeps the box's room.
    pub fn hides_content(self) -> bool {
        matches!(self, HostCover::Whole | HostCover::Bar | HostCover::Room(_))
    }
}

impl Kernel {
    /// The bottom padding `key`'s cover adds to its layout as it is applied
    /// (`apply`): a bar's clearance, or none where the scroller at the box's
    /// bottom edge takes it as its platform inset.
    pub fn cover_bottom(&self, key: crate::NodeKey) -> f32 {
        applied_padding(&self.arena, key.index)[2]
    }

    /// Set or clear (`None`) what a host container covers of `view`.
    /// Nonfinite or negative edges are refused.
    pub fn set_host_cover(
        &mut self,
        view: ViewId,
        cover: Option<HostCover>,
    ) -> Result<(), KernelError> {
        let slot = self
            .arena
            .slot_of(view)
            .ok_or(LayoutError::UnknownView(view))?;
        let edges: &[f32] = match &cover {
            Some(HostCover::Edges(e)) => e,
            Some(HostCover::Inset(e) | HostCover::Gutter(e) | HostCover::RowSpacing(e)) => e,
            Some(HostCover::Room(height)) => std::slice::from_ref(height),
            _ => &[],
        };
        if !edges.iter().all(|e| e.is_finite() && *e >= 0.0) {
            return Err(LayoutError::InvalidIntrinsicSize(view).into());
        }
        let cover =
            cover.filter(|c| *c != HostCover::Edges([0.0; 4]) && *c != HostCover::Inset([0.0; 2]));
        let before = self.arena.cover(slot);
        if before == cover {
            return Ok(());
        }
        self.arena.set_cover(slot, cover);
        if let Some(r) = &mut self.region {
            r.intrinsic(slot);
        }
        // A scroller the platform insets at the bottom edge, or stops
        // insetting, changes what the covered box it ends pads there
        // (`scroller_insets_bottom`), however deep.
        let whole = |c: Option<HostCover>| c.is_some_and(HostCover::replaces);
        let bottom = |c: Option<HostCover>| matches!(c, Some(HostCover::Inset([_, b])) if b > 0.0);
        // A box replaced or given back also leaves the chain or joins it.
        // So does a box that comes to be covered, or stops: the walk stops
        // at it (`scroller_insets_bottom`).
        // And one inset at its top alone, where the walk stops too.
        let edges = |c: Option<HostCover>| matches!(c, Some(HostCover::Edges(_)));
        let inset = |c: Option<HostCover>| matches!(c, Some(HostCover::Inset(_)));
        let chain = (self.layout.is_some()
            && (bottom(before) != bottom(cover)
                || inset(before) != inset(cover)
                || whole(before) != whole(cover)
                || edges(before) != edges(cover)))
        .then(|| covering(&self.arena, slot))
        .flatten();
        // And a block under it is hidden or shown with it (`block::apply`),
        // which a bar's cover and a whole one decide apart.
        let room = |c: Option<HostCover>| matches!(c, Some(HostCover::Room(_)));
        let blocks: Vec<u32> = if whole(before) != whole(cover)
            || (before == Some(HostCover::Bar)) != (cover == Some(HostCover::Bar))
            || room(before) != room(cover)
        {
            let arena = &self.arena;
            (arena.blocks.roots())
                .filter(|b| *b != slot && arena.is_ancestor(slot, *b))
                .collect()
        } else {
            Vec::new()
        };
        // And its children take no space under a room, or take it back
        let children: Vec<u32> = if room(before) != room(cover) {
            self.arena.children(slot).to_vec()
        } else {
            Vec::new()
        };
        for slot in std::iter::once(slot)
            .chain(chain)
            .chain(blocks)
            .chain(children)
        {
            if let (Some(node), Some(layout)) = (self.arena.taffy(slot), self.layout.as_deref_mut())
            {
                layout.restyle(&self.arena, slot, node);
                layout.mark_dirty(node);
            }
        }
        Ok(())
    }
}

impl Kernel {
    /// Set or clear (`None`) the margin the platform's cell gives the rows of
    /// the cells list `view` at its left and right (LLP 1138). Nonfinite or
    /// negative lengths are refused.
    pub fn set_list_margins(
        &mut self,
        view: ViewId,
        margins: Option<[f32; 2]>,
    ) -> Result<(), KernelError> {
        let slot = self
            .arena
            .slot_of(view)
            .ok_or(LayoutError::UnknownView(view))?;
        if !margins
            .unwrap_or([0.0; 2])
            .iter()
            .all(|l| l.is_finite() && *l >= 0.0)
        {
            return Err(LayoutError::InvalidIntrinsicSize(view).into());
        }
        if self.arena.list_margins(slot) == margins {
            return Ok(());
        }
        self.arena.set_list_margins(slot, margins);
        if let Some(r) = &mut self.region {
            r.intrinsic(slot);
            r.within(&self.arena, slot);
        }
        if let Some(layout) = self.layout.as_deref_mut() {
            for &row in self.arena.children(slot) {
                crate::grouped::restyle(&self.arena, layout, row);
            }
        }
        Ok(())
    }

    /// Set or clear (`None`) the margins the platform's list gives the
    /// grouped list `view`. Nonfinite or negative lengths are refused.
    pub fn set_grouped_margins(
        &mut self,
        view: ViewId,
        margins: Option<crate::grouped::GroupedMargins>,
    ) -> Result<(), KernelError> {
        let slot = self
            .arena
            .slot_of(view)
            .ok_or(LayoutError::UnknownView(view))?;
        let lengths = margins.map_or([0.0; 5], |m| {
            [
                m.card[0],
                m.card[1],
                m.cell[0],
                m.cell[1],
                m.width.unwrap_or(0.0),
            ]
        });
        if !lengths.iter().all(|l| l.is_finite() && *l >= 0.0) {
            return Err(LayoutError::InvalidIntrinsicSize(view).into());
        }
        if self.arena.grouped_margins(slot) == margins {
            return Ok(());
        }
        self.arena.set_grouped_margins(slot, margins);
        if let Some(r) = &mut self.region {
            r.intrinsic(slot);
        }
        if let Some(layout) = self.layout.as_deref_mut() {
            for &section in self.arena.children(slot) {
                crate::grouped::restyle(&self.arena, layout, section);
            }
        }
        Ok(())
    }
}

/// A cover's part of a box's engine style (@ref LLP 1075.003 §3.5): a
/// container's bars add to the padding of the route they cover, a box a bar
/// replaces takes no space, and a scroller the platform insets ends its
/// content box that much sooner (LLP 1116.000 D1.2): both insets are a
/// gutter below its padding box, as a horizontal scrollbar's is, so its
/// children keep their start and its scroll extent ends where the
/// platform's own inset begins.
pub(crate) fn apply(arena: &NodeArena, slot: u32, s: &mut taffy::style::Style) {
    // A popover is the host's to lift, out of flow, open or closed (`style::top_layer`).
    crate::style::top_layer::apply(arena, slot, s);
    let style = arena.effective_style(slot);
    if arena
        .parent(slot)
        .and_then(|p| arena.cover(p))
        .is_some_and(|c| matches!(c, HostCover::Room(_)))
    {
        s.display = taffy::style::Display::None;
    }
    match arena.cover(slot) {
        Some(HostCover::Whole | HostCover::Bar) => s.display = taffy::style::Display::None,
        Some(HostCover::Room(height)) => {
            let height = taffy::style::Dimension::length(height);
            (s.size.height, s.min_size.height, s.max_size.height) = (height, height, height);
            s.padding = taffy::geometry::Rect::zero();
            s.border = taffy::geometry::Rect::zero();
            s.aspect_ratio = None;
        }
        // An owner's root's cover under the owner layout pads nothing: its content root clears
        Some(HostCover::Edges(_)) if owner_root(arena, slot) => {}
        Some(HostCover::Edges(_)) => {
            let cleared = applied_padding(arena, slot);
            let [top, right, bottom, left] = added_padding(arena, slot);
            s.rare.absolute_clearance = taffy::geometry::Rect {
                top,
                right,
                bottom,
                left,
            };
            // The authored padding as layout reads it (whole cells under a
            // terminal's space rule), with the clearance (LLP 1123 D3).
            let env = crate::kernel::owner::env_for(arena, slot, &style);
            let (down, across) = (crate::style::cells::ROW, crate::style::cells::COLUMN);
            let pad = |authored: &Dimension, cell: f32, edge: Edge| {
                let clearance = cleared[edge as usize];
                let spaced = authored.spaced(&env, cell);
                match clearance > 0.0 && credited(authored, edge, &env) {
                    true => spaced.floor_lp_at_least(&env, clearance),
                    false => spaced.floor_lp(&env, clearance),
                }
            };
            s.padding = taffy::geometry::Rect {
                top: pad(&style.padding_top, down, Edge::Top),
                right: pad(&style.padding_right, across, Edge::Right),
                bottom: pad(&style.padding_bottom, down, Edge::Bottom),
                left: pad(&style.padding_left, across, Edge::Left),
            };
        }
        Some(HostCover::Inset([top, bottom])) => {
            // A vertical scroller's hidden `overflow-x` lays out as `Scroll`,
            // the same box but for the bottom gutter, which Taffy reserves
            // only on a `Scroll` axis. A definite size, flex basis or aspect
            // ratio leaves the gutter out; a size taken from content counts
            // it, as a scrollbar's.
            if s.overflow.x == taffy::style::Overflow::Hidden {
                s.overflow.x = taffy::style::Overflow::Scroll;
            }
            lay_gutter(s, [0.0, top + bottom]);
        }
        Some(HostCover::Gutter(gutter)) => lay_gutter(s, gutter),
        Some(HostCover::RowSpacing([top, bottom])) => {
            s.margin.top = table_margin(s.margin.top, top);
            s.margin.bottom = table_margin(s.margin.bottom, bottom);
        }
        None => {}
    }
    // The solver sizes and places absolute descendants inside the cleared
    // containing block (LLP 1123 D3). Mark matching inset references so they
    // clear the same edge once, after percentages and calculations resolve.
    if s.position == taffy::style::Position::Absolute {
        let env = crate::kernel::owner::env_for(arena, slot, &style);
        for (authored, edge) in [
            (&style.top, Edge::Top),
            (&style.right, Edge::Right),
            (&style.bottom, Edge::Bottom),
            (&style.left, Edge::Left),
        ] {
            if credited(authored, edge, &env) {
                s.rare.inset_credit |= 1 << edge as u8;
            }
        }
    }
}

/// Whether the scroller at `slot`'s bottom edge is one the platform insets
/// there (`Inset`), the bar's own clearance for the box's bottom. It is
/// found as the host finds it: the last in-flow child, or that child's last,
/// down to the first scroller (a sheet component's root column holding its
/// header and then its scroll). A marked scroller off that chain counts for
/// nothing: the box keeps its padding (an inset twice at worst, never the
/// scroller lifted above the bar for good).
fn scroller_insets_bottom(arena: &NodeArena, slot: u32) -> bool {
    let mut at = slot;
    loop {
        let flowing = |&&c: &&u32| {
            let s = arena.style(c);
            s.display != crate::Display::None
                // A head is the document's metadata: no box (LLP 1048.003 D1).
                && !arena.node_type(c).is_metadata()
                // A popover is out of flow, open or closed (`style::top_layer`).
                && crate::style::top_layer::layout_position(arena, c) != crate::PositionType::Absolute
                && !arena.cover(c).is_some_and(HostCover::replaces)
                // An owner's root under the owner layout is laid out in its own block, out of flow
                && !owner_root(arena, c)
        };
        let Some(&last) = arena.children(at).iter().rev().find(flowing) else {
            return false;
        };
        match arena.cover(last) {
            Some(HostCover::Inset([_, bottom])) => return bottom > 0.0,
            // Another covered box decides its own bottom: what is inset
            // below it is its scroller, not this box's.
            Some(HostCover::Edges(_)) => return false,
            _ => {}
        }
        if scrolls(arena, last) {
            return false;
        }
        at = last;
    }
}

/// Whether `slot` scrolls vertically, as its engine style says (`style.rs`).
fn scrolls(arena: &NodeArena, slot: u32) -> bool {
    let s = arena.style(slot);
    let y = if !s.mask.has(crate::StyleId::OverflowY) && arena.node_type(slot).scrolls_by_default()
    {
        crate::Overflow::Auto
    } else {
        s.overflow_y
    };
    // As the engine computes it: `visible` beside a clipping axis scrolls.
    matches!(
        y.computed(s.overflow_x),
        crate::Overflow::Auto | crate::Overflow::Scroll
    )
}

/// The nearest box above `slot` a container's bars cover (`Edges`), whose
/// bottom padding a scroller at its edge decides (`scroller_insets_bottom`):
/// none when a scroller lies between, where that search stops.
fn covering(arena: &NodeArena, slot: u32) -> Option<u32> {
    let mut at = arena.parent(slot);
    while let Some(p) = at {
        if matches!(arena.cover(p), Some(HostCover::Edges(_))) {
            return Some(p);
        }
        if scrolls(arena, p) {
            return None;
        }
        at = arena.parent(p);
    }
    None
}

/// `slot`'s style changed (`txn::style_changed`, a layout row): its
/// `display`, `position` or `overflow-y` is its place on the bottom edge's
/// chain.
pub(crate) fn style_changed(
    arena: &NodeArena,
    layout: &mut dyn LayoutMirror,
    slot: u32,
    mask: &crate::StyleMask,
) {
    use crate::StyleId;
    if [
        StyleId::Display,
        StyleId::PositionType,
        StyleId::OverflowX,
        StyleId::OverflowY,
    ]
    .iter()
    .any(|&id| mask.has(id))
    {
        chain_changed(arena, layout, slot);
    }
}

/// `slot`'s place on the bottom edge's chain may have changed (its
/// `display`, `position` or `overflow-y`): the covered box above it is
/// derived again (`scroller_insets_bottom`).
pub(crate) fn chain_changed(arena: &NodeArena, layout: &mut dyn LayoutMirror, slot: u32) {
    if layout.tree_ref().is_none() {
        return;
    }
    if let Some((above, node)) = covering(arena, slot).and_then(|a| Some((a, arena.taffy(a)?))) {
        layout.restyle(arena, above, node);
        layout.mark_dirty(node);
    }
}

/// The points a cover adds to the box's padding as layout pads it (`apply`):
/// `added_padding`, but nothing at the bottom where the scroller at the
/// box's bottom edge takes the bar's clearance as its platform inset (LLP
/// 1116.000 D1.2), so it reaches under the bar. An absolutely positioned
/// child is still placed past the whole cover (`added_padding`).
pub(crate) fn applied_padding(arena: &NodeArena, slot: u32) -> [f32; 4] {
    let [top, right, bottom, left] = added_padding(arena, slot);
    let bottom = if bottom > 0.0 && scroller_insets_bottom(arena, slot) {
        0.0
    } else {
        bottom
    };
    [top, right, bottom, left]
}

/// What the clearance adds to the box's padding beyond its authored padding,
/// as layout pads it (`apply`): `applied_padding`, less what a credited
/// padding already clears (LLP 1123 D3), so the padding a host reads back is
/// the authored one. A percentage is of the parent's width as last laid out.
pub(crate) fn contributed_padding(arena: &NodeArena, slot: u32) -> [f32; 4] {
    let applied = applied_padding(arena, slot);
    if applied == [0.0; 4] {
        return applied;
    }
    let style = arena.effective_style(slot);
    let env = crate::kernel::owner::env_for(arena, slot, &style);
    let basis = arena.parent(slot).map_or(0.0, |p| arena.frame(p).width);
    let pads = [
        &style.padding_top,
        &style.padding_right,
        &style.padding_bottom,
        &style.padding_left,
    ];
    std::array::from_fn(|i| {
        let clearance = applied[i];
        match clearance > 0.0 && credited(pads[i], Edge::ALL[i], &env) {
            true => (clearance - pads[i].at_basis(&env, basis).max(0.0)).max(0.0),
            false => clearance,
        }
    })
}

/// The points a cover adds to the box's padding for layout (`apply`), top,
/// right, bottom and left: the host's sizing, not the box's CSS padding. None
/// on an owner's root under `Kernel::set_owner_layout`, whose band its content
/// root clears instead (LLP 1123 D3).
pub(crate) fn added_padding(arena: &NodeArena, slot: u32) -> [f32; 4] {
    match arena.cover(slot) {
        Some(HostCover::Edges(edges)) if !owner_root(arena, slot) => {
            let off = arena.style(slot).rare.safe_area;
            std::array::from_fn(|i| if off & (1 << i) != 0 { 0.0 } else { edges[i] })
        }
        _ => [0.0; 4],
    }
}

/// Whether `slot` is an owner's root under `Kernel::set_owner_layout`: laid out
/// in its own block, out of its parent's flow, its content root clearing its
/// band, so an edge cover pads it nothing (LLP 1123 D2, D3).
fn owner_root(arena: &NodeArena, slot: u32) -> bool {
    arena.observations.owner_layout && super::block::owns(arena, slot)
}

/// AppKit leaves this distance between row rectangles regardless of their content.
fn table_margin(
    margin: taffy::style::LengthPercentageAuto,
    spacing: f32,
) -> taffy::style::LengthPercentageAuto {
    use taffy::style::{ExpandedLengthPercentageAuto as Margin, LengthPercentage as Length};
    if spacing == 0.0 {
        return margin;
    }
    let length = match margin.expand() {
        Margin::Length(v) => Length::length(v),
        Margin::Percent(v) => Length::percent(v),
        Margin::Calc(v) => Length::calc(v),
        Margin::Auto => Length::length(0.0),
    };
    crate::style::plus(length, spacing).into()
}

/// The edges, as bits top 1, right 2, bottom 4 and left 8, whose padding in
/// `style` clears its own inset ([`credited`]): what a host that executes an
/// owner's clearance itself (a scroller's content inset) credits.
pub fn credited_edges(style: &crate::StyleProps, env: &crate::style::Env) -> u8 {
    let pads = [
        &style.padding_top,
        &style.padding_right,
        &style.padding_bottom,
        &style.padding_left,
    ];
    (0..4).fold(0, |bits, i| match credited(pads[i], Edge::ALL[i], env) {
        true => bits | 1 << i,
        false => bits,
    })
}

/// Whether an owner root's authored padding on `edge` clears that edge's
/// inset itself (LLP 1123 D3, "How credit is defined"): it references
/// `env(safe-area-inset-<edge>)`, the corner-adapted safe area's, which is
/// never less (D10), or `var(--exact-safe-area-inset-<edge>)`, anywhere in it.
pub(crate) fn credited(padding: &Dimension, edge: Edge, env: &crate::style::Env) -> bool {
    match padding {
        Dimension::Env(e, _) | Dimension::Region(Region::SafeAreaCorners, e, _) => *e == edge,
        Dimension::Compare(c) => c.reads(edge, env),
        _ => false,
    }
}

/// Whether the platform insets this scroller (`Inset`).
pub(crate) fn inset(arena: &NodeArena, slot: u32) -> bool {
    matches!(arena.cover(slot), Some(HostCover::Inset(_)))
}

/// `s` as authored, without the platform's inset (`apply`).
pub(crate) fn without_inset(arena: &NodeArena, slot: u32, s: &mut taffy::style::Style) {
    if inset(arena, slot) {
        s.scrollbar_width = 0.0;
    }
}

/// Reserve native scrollbar gutters beside and below the padding box (CSS
/// 2.1 §11.1.1). Taffy reserves one width, the larger of `right` and
/// `bottom`, on each `Scroll` axis, and `Hidden` keeps the same scroll
/// container without reserving that axis's gutter.
fn lay_gutter(s: &mut taffy::style::Style, [right, bottom]: [f32; 2]) {
    s.scrollbar_width = right.max(bottom);
    if right == 0.0 && s.overflow.y == taffy::style::Overflow::Scroll {
        s.overflow.y = taffy::style::Overflow::Hidden;
    }
    if bottom == 0.0 && s.overflow.x == taffy::style::Overflow::Scroll {
        s.overflow.x = taffy::style::Overflow::Hidden;
    }
}

/// A box's children changed: a covered box's bottom padding follows the
/// scroller at its bottom edge (`scroller_insets_bottom`), so its engine
/// style is derived again.
/// Whether `slot` is a box a bar keeps the room of (`HostCover::Room`).
pub(crate) fn is_room(arena: &NodeArena, slot: u32) -> bool {
    matches!(arena.cover(slot), Some(HostCover::Room(_)))
}

/// The children of `new`, about to be `slot`'s, that come into a box a bar keeps the room of or
/// leave one: their engine style changes with their parent (`apply`).
pub(crate) fn room_moves(arena: &NodeArena, slot: u32, new: &[u32]) -> Vec<u32> {
    let room = |p: Option<u32>| p.is_some_and(|p| is_room(arena, p));
    let into = room(Some(slot));
    new.iter()
        .copied()
        .filter(|&n| arena.parent(n) != Some(slot) && (into || room(arena.parent(n))))
        .collect()
}

/// Lays `slots` out again, each taking no space under a room or taking its space back.
pub(crate) fn restyle(arena: &NodeArena, layout: &mut dyn LayoutMirror, slots: &[u32]) {
    for &slot in slots {
        if let Some(node) = arena.taffy(slot) {
            layout.restyle(arena, slot, node);
            layout.mark_dirty(node);
        }
    }
}

pub(crate) fn children_changed(
    arena: &NodeArena,
    layout: &mut dyn LayoutMirror,
    slot: u32,
    touched: &mut Vec<crate::NodeKey>,
) {
    if let (Some(HostCover::Edges(_)), Some(node)) = (arena.cover(slot), arena.taffy(slot)) {
        layout.restyle(arena, slot, node);
        layout.mark_dirty(node);
    }
    if layout.tree_ref().is_some() {
        // And the scroller at the covered box's bottom edge may be another
        // (`scroller_insets_bottom`), however deep the change, unless the
        // box is that covered box itself (above) or a scroller, where the
        // search stops.
        if !matches!(arena.cover(slot), Some(HostCover::Edges(_))) && !scrolls(arena, slot) {
            chain_changed(arena, layout, slot);
        }
    }
    crate::rows::children_changed(arena, layout, slot, touched);
}
