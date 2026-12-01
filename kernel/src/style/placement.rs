//! The rows that place an owner's root in its block (LLP 1123 D3, "A root its own placement sets in"),
//! lowered as layout lowers them.
use super::{calc_has_percent, handles, resolve_calc, LayoutEnv};
use crate::arena::NodeArena;

/// One edge's or axis's length among the rows that place an owner's root in its block (LLP 1123 D3, "A
/// root its own insets place"): automatic, a length, or one that reads its containing block (a percentage,
/// alone or in a `calc`), which the clearance would move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Placing {
    Auto,
    Length(f32),
    Reads,
}

/// The rows that place an owner's root in its block, lowered as layout lowers them, with the environment its
/// reservations read (its custom properties, font size and direction, and the containers outside it, never
/// its own content root, which these rows size).
pub(crate) struct PlacementRows {
    /// Whether it is absolutely positioned (`absolute` or `fixed`).
    pub(crate) out_of_flow: bool,
    /// Its insets and margins, top right bottom left.
    pub(crate) inset: [Placing; 4],
    pub(crate) margin: [Placing; 4],
    /// Its border box's width and height where its own rows fix them.
    pub(crate) size: [Placing; 2],
}

/// The rows that place `slot`, an owner's root, in its block ([`PlacementRows`]).
pub(crate) fn placement_rows(arena: &NodeArena, slot: u32) -> PlacementRows {
    use taffy::style::CompactLength;
    let _lowering = handles::Lowering::new();
    let style = arena.effective_style(slot);
    let env = crate::kernel::owner::env_for_reservations(arena, slot, &style);
    let _layout = LayoutEnv::set(&env);
    let mut s = style.to_taffy(arena.node_type(slot), &env);
    // Its unsaid sides mirror under right-to-left, as layout mirrors them (`style_in_block`)
    if crate::kernel::owner::rtl(arena, slot) {
        super::sides::mirror_unsaid(arena.style(slot), &mut s);
    }
    use taffy::util::MaybeResolve;
    // A length that reads no containing block resolves the same against any basis
    let placing = |raw: CompactLength, resolved: Option<f32>| {
        if raw.is_auto() {
            Placing::Auto
        } else if raw.tag() == CompactLength::PERCENT_TAG
            || (raw.has_calc() && calc_has_percent(raw.calc_value()))
        {
            Placing::Reads
        } else {
            resolved.map_or(Placing::Reads, Placing::Length)
        }
    };
    let lpa = |v: taffy::style::LengthPercentageAuto| {
        placing(v.into_raw(), v.maybe_resolve(Some(0.0), resolve_calc))
    };
    let lp = |v: taffy::style::LengthPercentage| {
        placing(v.into_raw(), v.maybe_resolve(Some(0.0), resolve_calc))
    };
    let edges = |r: taffy::geometry::Rect<taffy::style::LengthPercentageAuto>| {
        [r.top, r.right, r.bottom, r.left].map(lpa)
    };
    // A border box its own rows fix: a length size, with its padding and border where it sizes the content box
    let around =
        |a: taffy::style::LengthPercentage, b: taffy::style::LengthPercentage| match (lp(a), lp(b))
        {
            (Placing::Length(a), Placing::Length(b)) => Some(a + b),
            _ => None,
        };
    let dimension =
        |v: taffy::Dimension| placing(v.into_raw(), v.maybe_resolve(Some(0.0), resolve_calc));
    let sized = |size: taffy::Dimension, edges: [Option<f32>; 2]| match dimension(size) {
        Placing::Length(v) if s.box_sizing == taffy::style::BoxSizing::ContentBox => {
            match (edges[0], edges[1]) {
                (Some(p), Some(b)) => Placing::Length(v + p + b),
                _ => Placing::Reads,
            }
        }
        other => other,
    };
    let width = sized(
        s.size.width,
        [
            around(s.padding.left, s.padding.right),
            around(s.border.left, s.border.right),
        ],
    );
    let height = sized(
        s.size.height,
        [
            around(s.padding.top, s.padding.bottom),
            around(s.border.top, s.border.bottom),
        ],
    );
    // A size its minimum, its maximum or an aspect ratio may override is not one its own rows fix
    let bounded = |min: taffy::Dimension, max: taffy::Dimension| {
        !min.into_raw().is_auto() || !max.into_raw().is_auto() || s.aspect_ratio.is_some()
    };
    let fixed = |size: Placing, min, max| {
        if bounded(min, max) {
            Placing::Reads
        } else {
            size
        }
    };
    PlacementRows {
        out_of_flow: s.position.is_out_of_flow(),
        inset: edges(s.inset),
        margin: edges(s.margin),
        size: [
            fixed(width, s.min_size.width, s.max_size.width),
            fixed(height, s.min_size.height, s.max_size.height),
        ],
    }
}
