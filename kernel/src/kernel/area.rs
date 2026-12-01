//! The area a box observes and takes (LLP 1123 D9): the space it lies in,
//! the band its holder gives that space, and what of the band and of its
//! ancestors' reservations reaches it past the scrollers above it. A
//! scroller that passes the area on an edge carries what reaches its
//! scrollport there to its content's edge, where its scrollable overflow
//! reaches at offset zero (`scroll_extent::scroll_ranges`): so a box at the
//! content's end observes it, as UIKit gives the views in a scroll view's one
//! content view, and a box at the port's end with content after it does not.
//! The readers' solve (`observe.rs`), what boxes that ignore take
//! (`ignore.rs`) and native targets (`targets.rs`) measure in it.
use super::block::reservation;
use super::ignore;
use super::Kernel;
use crate::arena::NodeArena;
use crate::{Overflow, StyleId};

/// The depth an edge `at` in from the space's edge observes of an area
/// whose sides lie `outer` and `inner` in: at least 0, at most the area's
/// depth.
pub(super) fn depth([outer, inner]: [f32; 2], at: f32) -> f32 {
    (inner - at).clamp(0.0, (inner - outer).max(0.0))
}

/// The unsafe area `slot` observes, on each edge how far in from the
/// space's edge its outer and inner sides lie (D9, D11): the band, from the
/// space's edge, or nothing below a scroller, which takes what reaches it,
/// and below one that passes it, what reaches the scroller, lying against its
/// content's edge;
/// then, on each edge where an ancestor at or below that reserves, from its
/// padding edge to its observation there plus its reservations, and from
/// further out where that edge lies in the area; an owner's root from the
/// allocation's edge, with the band as its observation and its padding
/// stacked on the keyboard it clears. An ancestor's bars reserve past its
/// unsafe area, its observation and its own reservations, each its slot's
/// depth, and a bar observes only the bars before it (D12). A box's own
/// reservations are not among them.
pub(super) fn area(arena: &NodeArena, slot: u32, space: &Space, band: [f32; 4]) -> [[f32; 2]; 4] {
    area_reserving(arena, slot, space, band).0
}

/// [`area`], with whether an ancestor's reservations or bars lie in it on
/// each edge (D14's `reserved` term).
pub(super) fn area_reserving(
    arena: &NodeArena,
    slot: u32,
    space: &Space,
    band: [f32; 4],
) -> ([[f32; 2]; 4], [bool; 4]) {
    let (sides, reserved, _) = area_holding(arena, slot, space, band, None);
    (sides, reserved)
}

/// A bar's slot whose reservation D12 asks after: its parent, its edge, its depth, and how far in
/// from the space's edge its inner side lies.
#[derive(Debug, Clone, Copy)]
pub(super) struct BarSlot {
    pub(super) parent: u32,
    pub(super) edge: usize,
    pub(super) depth: f32,
    pub(super) inner: f32,
}

/// [`area_reserving`], with whether the reservation of the bar's slot `bar` lies in the area on
/// its edge: it has depth, no scroller between its parent and `slot` takes the area there, and
/// each nearer reservation joins the area without ending it short of the slot's inner side (D12).
pub(super) fn area_holding(
    arena: &NodeArena,
    slot: u32,
    space: &Space,
    band: [f32; 4],
    bar: Option<BarSlot>,
) -> ([[f32; 2]; 4], [bool; 4], bool) {
    let from = |open: [bool; 4]| -> [[f32; 2]; 4] {
        std::array::from_fn(|e| [0.0, if open[e] { band[e] } else { 0.0 }])
    };
    if arena.reserving.is_empty() && arena.observations.bars.styled.is_empty() {
        return (open_area(arena, slot, space, band), [false; 4], false);
    }
    let mut steps = Vec::new();
    let mut open = [true; 4];
    let mut above = (space.root != Some(slot))
        .then(|| arena.parent(slot))
        .flatten();
    // What each box reserves this round, which `check_reservations` resolved
    let (observations, tolerance) = (&arena.observations, tolerance(arena));
    let mut via = slot;
    while let Some(s) = above {
        let r =
            (observations.held_reservation(s)).unwrap_or_else(|| reservation::reserved(arena, s));
        // On its bars' edges a scroller's inset clears all that lies outside its innermost slot,
        // its bars and its own reservations included, so its content observes none of it there;
        // one of its bars lies on the incoming side of its cutoff, observing the earlier ones
        // (D12, D9)
        let cuts = takes_from(arena, s, via);
        let barred = match cuts {
            true => super::bar::edges(arena, s),
            false => [false; 4],
        };
        let bars = super::bar::reserved(arena, s, Some(via));
        let at: [bool; 4] = std::array::from_fn(|e| open[e] && !barred[e]);
        via = s;
        // Push its carry before its own reservations, which lie inside its cutoff: the steps are
        // taken in reverse, so they join the area before it carries the area to its content
        if cuts {
            open = scrolled(arena, s, space, band, open);
            if open.contains(&true) {
                steps.push(Step::Carry(s, open));
            }
        }
        if r.is_some() || bars != [0.0; 4] {
            steps.push(Step::Reserve(s, r.unwrap_or_default(), bars, at));
        }
        if cuts && !open.contains(&true) {
            break;
        }
        above = (space.root != Some(s)).then(|| arena.parent(s)).flatten();
    }
    let (mut sides, mut reserved, mut held) = (from(open), [false; 4], false);
    for step in steps.into_iter().rev() {
        let (s, r, bars, open) = match step {
            Step::Carry(s, at) => {
                carry(arena, s, space, &mut sides, at);
                continue;
            }
            Step::Reserve(s, r, bars, at) => (s, r, bars, at),
        };
        let edges = match space.owner == Some(s) {
            true => [0.0; 4],
            false => space.padding_edges(arena, s),
        };
        let observed: [f32; 4] = std::array::from_fn(|e| depth(sides[e], edges[e]));
        // The keyboard an owner's root clears is no part of the container
        // region, so only the padding stacked on it reaches past it (D9)
        let cover = match space.owner == Some(s) {
            true => super::keyboard::cover(arena, s),
            false => [0.0; 4],
        };
        let cover = std::array::from_fn(|e| if r.padding[e] > 0.0 { cover[e] } else { 0.0 });
        let inside = r.inside_covered(observed, cover);
        // The slots begin where the engine places them, inside the box's border:
        // at an owner's root's border edge, past what its host clears and where its
        // own placement puts it (D3), and on an edge it takes past what it would
        // clear there; past another box's unsafe area there (`bar::lay_out`)
        let slots = match space.owner == Some(s) {
            true => {
                let (edge, border) = (space.edges(arena, s), border(arena, s));
                let past = arena.blocks.bar_slots(s);
                std::array::from_fn(|e| edge[e] + border[e].max(past[e]))
            }
            false => inside,
        };
        for e in 0..4 {
            if open[e] && (r.added[e] != 0.0 || r.padding[e] != 0.0 || bars[e] != 0.0) {
                // A padding edge at or past the area's inner side joins it, and one short of
                // it starts an area apart, which holds nothing of what lay outside
                let joins = edges[e] <= sides[e][1] + tolerance;
                let outer = match joins {
                    true => sides[e][0].min(edges[e]),
                    false => edges[e],
                };
                let inner = match bars[e] != 0.0 {
                    true => inside[e].max(slots[e] + bars[e]),
                    false => inside[e],
                };
                sides[e] = [outer, edges[e] + inner];
                reserved[e] = true;
                if let Some(b) = bar.filter(|b| b.edge == e) {
                    let kept = match s == b.parent {
                        true => b.depth > 0.0,
                        false => held && joins,
                    };
                    held = kept && sides[e][1] >= b.inner - tolerance;
                }
            }
        }
    }
    (sides, reserved, held)
}

/// A step of the area on the way down to a box: an ancestor's reservations and bars, on the edges
/// they reach it, or a scroller carrying the area to its content on the edges it passes.
enum Step {
    Reserve(u32, reservation::Reserved, [f32; 4], [bool; 4]),
    Carry(u32, [bool; 4]),
}

/// The area that reaches `slot` past the scrollers above it with no reservation or bar among its
/// ancestors: the band, carried by each scroller that passes it to its content's edge.
fn open_area(arena: &NodeArena, slot: u32, space: &Space, band: [f32; 4]) -> [[f32; 2]; 4] {
    let (open, carriers) = passing_above(arena, slot, space, band);
    let mut sides = std::array::from_fn(|e| [0.0, if open[e] { band[e] } else { 0.0 }]);
    for (s, at) in carriers.into_iter().rev() {
        carry(arena, s, space, &mut sides, at);
    }
    sides
}

/// Carry the area `sides` that reaches the scroller `slot` to its content on the edges `at` it
/// passes (D9): as deep as its scrollport's edge observes it there, from its content's edge.
fn carry(arena: &NodeArena, slot: u32, space: &Space, sides: &mut [[f32; 2]; 4], at: [bool; 4]) {
    let carried = carried(arena, slot, space);
    for e in (0..4).filter(|&e| at[e]) {
        let [edge, content] = carried[e];
        sides[e] = [content, content + depth(sides[e], edge)];
    }
}

/// Where the scroller `slot` carries the area to its content on each edge, how far in from the
/// space's edge: its scrollport's edge, inside its border and any classic scrollbar, which
/// observes the area that reaches it, and its content's edge, as far out as its scrollable
/// overflow reaches past that port at offset zero, as the solve measured it after the layout
/// (`Observations::ranges`).
pub(super) fn carried(arena: &NodeArena, slot: u32, space: &Space) -> [[f32; 2]; 4] {
    let edges = space.port_edges(arena, slot);
    // The ranges the solve measured on this layout; measured now where it has not, which no read
    // within a solve or after one should need
    let observations = &arena.observations;
    let range = match observations.ranges.get(&slot) {
        Some(range) if observations.ranges_pass == arena.last_pass() => *range,
        held => {
            debug_assert!(
                held.is_none(),
                "scroller {} read its ranges from an earlier layout: a layout published without \
                 its solve's `check_scrollers` measuring them",
                arena.local_id(slot),
            );
            crate::scroll_extent::scroll_ranges(arena, slot)
        }
    };
    std::array::from_fn(|e| [edges[e], edges[e] - range[e]])
}

/// The band a box observes and where it lies.
#[derive(Clone, Copy)]
pub(super) struct Space {
    /// The owner whose band it is, `None` for the session's.
    pub(super) owner: Option<u32>,
    /// The root of the box's own layout: its owner's, or a document
    /// top-layer box's; `None` for the document.
    pub(super) root: Option<u32>,
    /// Top right bottom left; `None` while it is unavailable.
    pub(super) band: Option<[f32; 4]>,
    /// The width and height of the space the band edges.
    pub(super) size: (f32, f32),
    /// What places the box's frames in that space: a top-layer box's
    /// translation into the viewport.
    pub(super) origin: (f32, f32),
}

impl Space {
    /// Whether the kernel knows where this space lies: an owner's block, or
    /// the viewport; not a top-layer box whose host places it (a painted
    /// `position-area` popover), whose band is unavailable too ([`band_at`]).
    pub(super) fn placed(&self) -> bool {
        self.owner.is_some() || self.band.is_some()
    }

    /// How far in from this space's edges each of `slot`'s edges lies, top
    /// right bottom left.
    pub(super) fn edges(&self, arena: &NodeArena, slot: u32) -> [f32; 4] {
        let ((width, height), f) = (self.size, arena.frame(slot));
        let (x, y) = (f.x + self.origin.0, f.y + self.origin.1);
        [y, width - x - f.width, height - y - f.height, x]
    }

    /// How far in from this space's edge `e` the inner side of a bar's slot lies, its rectangle
    /// `rect` x, y, width and height in the layout's space (`bar::Slot`).
    pub(super) fn slot_inner(&self, rect: [f32; 4], e: usize) -> f32 {
        let ((width, height), (ox, oy)) = (self.size, self.origin);
        let [x, y, w, h] = [rect[0] + ox, rect[1] + oy, rect[2], rect[3]];
        match e {
            0 => y + h,
            1 => width - x,
            2 => height - y,
            _ => x + w,
        }
    }

    /// [`Self::edges`] for `slot`'s padding edges, inside its border.
    pub(super) fn padding_edges(&self, arena: &NodeArena, slot: u32) -> [f32; 4] {
        let (edges, border) = (self.edges(arena, slot), border(arena, slot));
        std::array::from_fn(|e| edges[e] + border[e])
    }

    /// [`Self::edges`] for the scroller `slot`'s scrollport, inside its border and any classic
    /// scrollbar (`NodeArena::scrollport`); its padding edges where it has none.
    pub(super) fn port_edges(&self, arena: &NodeArena, slot: u32) -> [f32; 4] {
        let Some(port) = arena.scrollport(slot) else {
            return self.padding_edges(arena, slot);
        };
        // The scrollport is in the same space as the frame, inside it
        let f = arena.frame(slot);
        debug_assert!(
            port.x >= f.x - 0.5
                && port.y >= f.y - 0.5
                && port.x + port.width <= f.x + f.width + 0.5
                && port.y + port.height <= f.y + f.height + 0.5,
            "scroller {}'s scrollport {port:?} lies outside its frame {f:?}",
            arena.local_id(slot),
        );
        let ((width, height), (x, y)) =
            (self.size, (port.x + self.origin.0, port.y + self.origin.1));
        [y, width - x - port.width, height - y - port.height, x]
    }
}

/// `slot`'s border widths as last published, top right bottom left.
pub(super) fn border(arena: &NodeArena, slot: u32) -> [f32; 4] {
    // A published inset's sides are left, top, right, bottom
    let [left, top, right, bottom] = arena.inset(slot).unwrap_or_default().border;
    [top, right, bottom, left]
}

/// The band `slot` observes: an owner's, in its block's space; or, for a
/// box outside every owner, the session's on the viewport, which a
/// document top-layer box is (D2). A top-layer box whose block its host
/// gave (a painted `position-area` popover) is where the host shows it,
/// which the kernel is not told, so its band is unavailable.
pub(super) fn band_at(kernel: &Kernel, slot: u32) -> Space {
    let arena = &kernel.arena;
    let env = arena.env();
    let viewport = (env.viewport_width, env.viewport_height);
    let session = |root, origin| Space {
        owner: None,
        root,
        band: Some(arena.observations.session()),
        size: viewport,
        origin,
    };
    match holder(arena, slot) {
        Holder::TopLayer(s) => {
            let origin = kernel.top_layer_origin(arena.local_id(s), viewport);
            let Some((x, y)) = origin else {
                return Space {
                    band: None,
                    ..session(Some(s), (0.0, 0.0))
                };
            };
            let f = arena.frame(s);
            session(Some(s), (x - f.x, y - f.y))
        }
        Holder::Owner(s) => Space {
            owner: Some(s),
            root: Some(s),
            band: arena.observations.band(s),
            size: kernel.used_size(s),
            origin: (0.0, 0.0),
        },
        Holder::Session => session(None, (0.0, 0.0)),
    }
}

/// What holds a box for its safe area (D2): the owner whose block it is in,
/// a document top-layer box, or the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Holder {
    Owner(u32),
    TopLayer(u32),
    Session,
}

/// What holds `slot`: its nearest ancestor that holds its own ([`holds`]),
/// or the session.
pub(crate) fn holder(arena: &NodeArena, slot: u32) -> Holder {
    let mut at = Some(slot);
    while let Some(s) = at {
        if let Some(h) = holds(arena, s) {
            return h;
        }
        at = arena.parent(s);
    }
    Holder::Session
}

/// What `slot` holds its own subtree as, if it does: a document top-layer
/// box laid out on its own, or a box its host gave a block.
pub(crate) fn holds(arena: &NodeArena, slot: u32) -> Option<Holder> {
    if super::block::owns(arena, slot) {
        return Some(Holder::Owner(slot));
    }
    arena.blocks.holds(slot).then_some(Holder::TopLayer(slot))
}

/// The edges, top right bottom left, on which the band reaches `slot` past
/// every scroller between it and its layout's root: a scroller takes the
/// band that reaches it on each edge it does not ignore (D14, D4).
pub(super) fn open_edges(arena: &NodeArena, slot: u32, space: &Space, band: [f32; 4]) -> [bool; 4] {
    passing_above(arena, slot, space, band).0
}

/// [`open_edges`], with the scrollers that pass the band to `slot`, nearest first, and the edges
/// each passes it on.
fn passing_above(
    arena: &NodeArena,
    slot: u32,
    space: &Space,
    band: [f32; 4],
) -> ([bool; 4], Vec<(u32, [bool; 4])>) {
    let (mut open, mut carriers) = ([true; 4], Vec::new());
    if space.root == Some(slot) {
        return (open, carriers);
    }
    let (mut at, mut via) = (arena.parent(slot), slot);
    while let Some(s) = at {
        if takes_from(arena, s, via) {
            open = scrolled(arena, s, space, band, open);
            if !open.contains(&true) {
                break;
            }
            carriers.push((s, open));
        }
        if space.root == Some(s) {
            break;
        }
        (at, via) = (arena.parent(s), s);
    }
    (open, carriers)
}

/// Whether `slot` is a scroller that takes the area from its child `via`: `via` is in its
/// scrolling content, not one of its bars, which lie on its scrollport (D12).
pub(super) fn takes_from(arena: &NodeArena, slot: u32, via: u32) -> bool {
    scroll_view(arena, slot) && super::bar::edge(arena, via).is_none()
}

/// `open` less the edges the scroller `slot` takes the area on (D9).
pub(super) fn scrolled(
    arena: &NodeArena,
    slot: u32,
    space: &Space,
    band: [f32; 4],
    open: [bool; 4],
) -> [bool; 4] {
    let passes = passed(arena, slot, space, band);
    std::array::from_fn(|e| open[e] && passes[e])
}

/// The edges on which the scroller `slot` passes the area to its content:
/// those it ignores where its box reaches the area that reaches it, so that
/// what scrolls past an edge clear of the area does not reach it, and that
/// it has no bars on, since its inset clears all that lies outside its
/// innermost slot there (D12).
pub(super) fn passed(arena: &NodeArena, slot: u32, space: &Space, band: [f32; 4]) -> [bool; 4] {
    let ignored = ignore::edges(arena, slot, crate::generated::SafeAreaIgnore::Container);
    if !ignored.contains(&true) {
        return [false; 4];
    }
    let (sides, edges) = (area(arena, slot, space, band), space.edges(arena, slot));
    let (tolerance, barred) = (tolerance(arena), super::bar::edges(arena, slot));
    std::array::from_fn(|e| ignored[e] && !barred[e] && edges[e] <= sides[e][1] + tolerance)
}

/// D9's tolerance: half a device pixel at the display scale, within which an edge meets the area,
/// whether or not an observation solve has run (the solve settles readers within the same).
pub(crate) fn tolerance(arena: &NodeArena) -> f32 {
    0.5 / arena.display_scale.unwrap_or(1.0)
}

/// Whether the host presents `slot` as a scroll view: an axis whose
/// effective overflow is `auto` or `scroll` (CSS Overflow 3 §3.1), with
/// `auto` on the block axis of a node that scrolls by default and says no
/// `overflow-y`. A `hidden` box only clips, and UIKit passes the safe area
/// through a clipping view to its subviews.
pub(crate) fn scroll_view(arena: &NodeArena, slot: u32) -> bool {
    let (x, y) = scroll_axes(arena, slot);
    x || y
}

/// Whether `slot` scrolls sideways and vertically, each axis as
/// [`scroll_view`] reads it.
pub(crate) fn scroll_axes(arena: &NodeArena, slot: u32) -> (bool, bool) {
    let (x, y) = overflow(arena, slot);
    let scrolls = |o| matches!(o, Overflow::Auto | Overflow::Scroll);
    (scrolls(x), scrolls(y))
}

impl NodeArena {
    /// [`overflow`], for a host or runner that clips as the kernel does.
    pub fn overflow(&self, slot: u32) -> (Overflow, Overflow) {
        overflow(self, slot)
    }
}

/// `slot`'s effective overflow, x then y: `auto` on the block axis of a node
/// that scrolls by default and says no `overflow-y`, each axis computed
/// beside the other (CSS Overflow 3 §3.1).
pub(crate) fn overflow(arena: &NodeArena, slot: u32) -> (Overflow, Overflow) {
    let s = arena.style(slot);
    let default = !s.mask.has(StyleId::OverflowY) && arena.node_type(slot).scrolls_by_default();
    let y = if default {
        Overflow::Auto
    } else {
        s.overflow_y
    };
    (s.overflow_x.computed(y), y.computed(s.overflow_x))
}
