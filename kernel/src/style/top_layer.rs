//! HTML's top layer on kernel hosts: an open popover is `position: fixed`
//! in the UA sheet, out of its parent's flow, so opening one moves nothing
//! around where it was written. A host lifts and places it; on iOS
//! Harmony's room composer, a popover written after it, had jumped up by its
//! height. A closed one is covered whole (`display: none`).
use crate::arena::NodeArena;
use crate::PositionType;

/// How `slot` is positioned for layout: its authored `position`, but
/// absolute in the top layer. Every read of `position` that means layout
/// goes through this ([`crate::NodeRef::layout_position`] on the Rust hosts,
/// `NodeView.layoutPosition` in Swift); `scripts/position-reads.test.mjs`
/// fails on a new direct read of the authored row outside its allowlist.
pub(crate) fn layout_position(arena: &NodeArena, slot: u32) -> PositionType {
    let style = arena.computed_source(slot, crate::StyleId::PositionType);
    of(style, arena.props(slot))
}

/// [`layout_position`] from a node's rows and props, for a tree that isn't
/// the arena (`paint_order::Facts`). A popover keeps its `sticky` only where
/// its author wrote it: a platform start's (the neutral route header's) is
/// no author's, and the box goes to the top layer as any other popover.
pub(crate) fn of(style: &crate::StyleProps, props: &crate::PropList) -> PositionType {
    let authored = style.position_type;
    if props.str(crate::PropId::Popover).is_some() && !wrote_sticky(style) {
        PositionType::Absolute
    } else {
        authored
    }
}

/// Whether the author wrote `position: sticky` in `style`. A platform
/// start's sticky is not the author's: `written` names none of its rows.
/// A popover keeps this sticky and no other ([`of`]), so a grouped list's
/// section header that is also a popover answers as its layout does: `true`
/// with an authored sticky, which keeps it in its section's flow, and
/// `false` without one, which puts it in the top layer.
pub(crate) fn wrote_sticky(style: &crate::StyleProps) -> bool {
    style.position_type == PositionType::Sticky && style.written.has(crate::StyleId::PositionType)
}

/// Whether `slot` is in the top layer: a popover its author didn't make
/// `sticky`. It is laid out in the viewport (`Kernel::imply_blocks`).
pub(crate) fn lifted(arena: &NodeArena, slot: u32) -> bool {
    arena.props(slot).str(crate::PropId::Popover).is_some()
        && layout_position(arena, slot) == PositionType::Absolute
}

/// Whether `slot` is a top-layer box, laid out apart from its parent's
/// subtree. An inline run or image that says `popover` is lifted but
/// stays in its paragraph's text: `Kernel::imply_blocks` gives it
/// no block, and a content region publishes it with its paragraph.
pub(crate) fn is_box(arena: &NodeArena, slot: u32) -> bool {
    arena.top_layer_slots.contains(slot) && !arena.in_paragraph(slot)
}

/// A top-layer box's engine style: absolute, out of flow, its insets
/// offsets (a platform start's sticky row had laid them out as `auto`).
/// Its containing block is the viewport, a block the kernel implies
/// (`block::apply` then unsets the insets: a host places it), unless it
/// is a root or an inline run. One its author made `sticky` keeps its own
/// machinery (`cover::scroller_insets_bottom`).
pub(crate) fn apply(arena: &NodeArena, slot: u32, s: &mut taffy::style::Style) {
    if layout_position(arena, slot) == PositionType::Absolute {
        s.position = taffy::style::Position::Absolute;
        let (style, env) = (arena.effective_style(slot), arena.env_of(slot));
        let env = &*env;
        s.inset = taffy::geometry::Rect {
            top: style.top.to_lpa(env),
            right: style.right.to_lpa(env),
            bottom: style.bottom.to_lpa(env),
            left: style.left.to_lpa(env),
        };
    }
}

/// A box's `popover` prop set or cleared: it moves in or out of its
/// parent's flow, so its engine style is derived again, it joins or leaves
/// its covered box's bottom-edge chain (`cover::chain_changed`), and the
/// sticky machinery takes it or lets it go (a platform start's sticky).
pub(crate) fn prop_changed(
    arena: &mut NodeArena,
    layout: &mut dyn crate::layout::LayoutMirror,
    slot: u32,
    (prop, old): (crate::PropId, Option<&crate::PropValue>),
) -> bool {
    if prop == crate::PropId::SemanticTag
        && (arena.props(slot).str(prop) == Some("dialog")
            || old.and_then(|v| v.as_str()) == Some("dialog"))
    {
        if arena.props(slot).str(prop) != Some("dialog") {
            arena.alert_state.measured_dialogs.remove(slot);
        }
        if let Some(node) = arena.taffy(slot) {
            layout.restyle(arena, slot, node);
        }
        return true;
    }
    if prop == crate::PropId::BackgroundMaterial {
        return crate::style::fixed::sync_cb(arena, layout, slot);
    }
    if prop != crate::PropId::Popover {
        return false;
    }
    // No longer a popover, it is none its host shows: a popover again, it starts closed
    if arena.props(slot).str(prop).is_none() {
        arena.alert_state.shown.remove(slot);
    }
    arena.refresh_style_sets(slot);
    if let Some(node) = arena.taffy(slot) {
        layout.restyle(arena, slot, node);
    }
    crate::kernel::cover_chain_changed(arena, layout, slot);
    true
}
