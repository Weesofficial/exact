//! How far a scroll container scrolls, from its last layout: the range a scroll timeline runs over
//! (`timeline/place.rs`), and where the band a scroller passes lies against its content (LLP 1123
//! D9, `kernel/area.rs`).
use crate::arena::NodeArena;
use crate::generated::Overflow;
use crate::id::NodeFlags;

/// How far `scroller`'s scrollable overflow reaches past its scrollport on each physical edge, top
/// right bottom left, as laid out with its scroll offsets at zero, on each axis its host presents
/// as scrolling (`area::scroll_axes`): its scroll range, past the end edge or, on an axis whose
/// content the layout flowed from its end (`NodeArena::content_reversed`), past the start edge.
/// An axis that only clips shows its content at the port's extent, so nothing lies past it there.
pub(crate) fn scroll_ranges(arena: &NodeArena, scroller: u32) -> [f32; 4] {
    let [x_reversed, y_reversed] = arena.content_reversed(scroller);
    let (x_scrolls, y_scrolls) = crate::kernel::area::scroll_axes(arena, scroller);
    let range = |scrolls: bool, x: bool| match scrolls {
        true => scroll_max(arena, scroller, x).max(0.0) as f32,
        false => 0.0,
    };
    let (x, y) = (range(x_scrolls, true), range(y_scrolls, false));
    let on = |reversed: bool, range: f32| match reversed {
        true => [range, 0.0],
        false => [0.0, range],
    };
    let ([left, right], [top, bottom]) = (on(x_reversed, x), on(y_reversed, y));
    [top, right, bottom, left]
}

/// How far `scroller` scrolls on the axis: its scrollable overflow less its
/// scrollport; for a root the page scrolls, everything laid out below it
/// down to a box that clips or scrolls, less the viewport.
pub(crate) fn scroll_max(arena: &NodeArena, scroller: u32, x: bool) -> f64 {
    let frame = arena.frame(scroller);
    let axis = |w: f32, h: f32| if x { w } else { h };
    let (start, port) = scrollport(arena, scroller, x);
    let extent = if scrolls(arena, scroller) {
        // Taffy's block containers do not always count the end padding in
        // their scrollable overflow; CSS's `scrollWidth` does. Floor it with
        // each in-flow child's extent and that padding.
        let (w, h) = arena.content(scroller);
        let pad = arena.inset(scroller).map(|i| i.padding).unwrap_or_default();
        // Taffy's overflow already counts from the padding box's scroll origin, at the end of
        // an axis whose content it flowed from the end. Measure the children's border boxes
        // from that same edge.
        let reversed = arena.content_reversed(scroller)[usize::from(!x)];
        // A multi-column box's own edges are its columns' as the cutter placed them, which its
        // published content keeps only rightward and downward (LLP 1093 D10.8) and an extended
        // box's place moves; under `rtl` its children's frames give what lies leftward
        let multicol = arena
            .frag
            .multicol
            .get(&scroller)
            .and_then(|cut| cut.overflow);
        let mut extent = match multicol {
            Some(_) if x && reversed => port,
            Some(rect) => f64::from(axis(rect.right, rect.bottom)),
            None => f64::from(axis(w, h)),
        };
        for &child in arena.children(scroller) {
            if arena.blocks.holds(child) || arena.flags(child).has(NodeFlags::HIDDEN) {
                continue;
            }
            let c = arena.frame(child);
            let end = if crate::style::top_layer::layout_position(arena, child)
                == crate::PositionType::Absolute
            {
                0.0
            } else {
                match reversed {
                    true => axis(pad[0], pad[1]),
                    false => axis(pad[2], pad[3]),
                }
            };
            let far = if reversed {
                start + port - f64::from(axis(c.x, c.y))
            } else {
                f64::from(axis(c.x + c.width, c.y + c.height)) - start
            };
            // A box that ignores keeps its place, which the end padding follows, and overflows
            // that by what it takes, as a box that overflows its place does (LLP 1123 D4)
            let [dx, dy, dw, dh] =
                (arena.observations.taken(child)).map_or([0.0; 4], |t| t.frame());
            let past = f64::from(match reversed {
                true => -axis(dx, dy),
                false => axis(dx + dw, dy + dh),
            });
            extent = extent.max(far).max(far - past + f64::from(end));
        }
        extent
    } else {
        let mut extent = axis(frame.width, frame.height);
        let mut below = arena.children(scroller).to_vec();
        while let Some(child) = below.pop() {
            if arena.blocks.holds(child) || arena.flags(child).has(NodeFlags::HIDDEN) {
                continue;
            }
            let c = arena.frame(child);
            if c.width > 0.0 && c.height > 0.0 {
                extent = extent.max(axis(c.x - frame.x + c.width, c.y - frame.y + c.height));
            }
            if !scrolls(arena, child) {
                below.extend_from_slice(arena.children(child));
            }
        }
        f64::from(extent)
    };
    extent - port
}

/// The scrollport's start on the axis, in the layout's space at offset
/// zero, and its length: a box's padding box, or the viewport for a root
/// the page scrolls.
pub(crate) fn scrollport(arena: &NodeArena, scroller: u32, x: bool) -> (f64, f64) {
    let frame = arena.frame(scroller);
    if !scrolls(arena, scroller) {
        let env = arena.env();
        let (origin, length) = if x {
            (frame.x, env.viewport_width)
        } else {
            (frame.y, env.viewport_height)
        };
        return (origin as f64, length as f64);
    }
    let port = arena.scrollport(scroller).unwrap_or(frame);
    if x {
        (f64::from(port.x), f64::from(port.width))
    } else {
        (f64::from(port.y), f64::from(port.height))
    }
}

/// Whether `slot` is a scroll container: `overflow` other than `visible`
/// or `clip` on either axis, as `position: sticky` finds its scroller.
pub(crate) fn scrolls(arena: &NodeArena, slot: u32) -> bool {
    let s = arena.style(slot);
    !matches!(s.overflow_x, Overflow::Visible | Overflow::Clip)
        || !matches!(s.overflow_y, Overflow::Visible | Overflow::Clip)
        || (!s.mask.has(crate::StyleId::OverflowY) && arena.node_type(slot).scrolls_by_default())
}
