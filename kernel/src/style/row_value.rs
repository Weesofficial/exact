//! [`RowValue`], one style row's value as a reader sees it.
use super::*;

/// One style row's value, read by id — the read-side twin of [`StyleValue`]
/// for consumers that lower rows generically (a web host emitting CSS).
#[derive(Debug, Clone, PartialEq)]
pub enum RowValue<'a> {
    /// CSS line-height, retaining its kind.
    LineHeight(LineHeight),
    /// A validated CSS clipping path.
    ClipPath(&'a crate::clip::ClipPath),
    /// A lift's outline, `auto` or a clipping path's shape (LLP 1077 D20).
    LiftShape(&'a crate::clip::LiftShape),
    /// CSS shape-outside, resolved after layout (LLP 1043.000 D1).
    ShapeOutside(&'a exact_textflow::ShapeOutside),
    /// CSS `aspect-ratio` as authored (LLP 1053 G1).
    AspectRatio(&'a crate::ratio::AspectRatio),
    /// `-exact-safe-area-aspect-fit` (LLP 1123 D16).
    AspectFit(&'a crate::ratio::AspectFit),
    /// Ordered invoker-popover flip attempts (LLP 1021 D2).
    PositionTryFallbacks(&'a crate::position_try::PositionTryFallbacks),
    /// `-exact-drag-timeline` (LLP 1057.003).
    DragTimeline(&'a crate::timeline::DragTimeline),
    /// CSS `animation-timeline` (LLP 1057.003).
    AnimationTimeline(&'a crate::timeline::AnimationTimeline),
    /// CSS `animation-range` (LLP 1057.003).
    AnimationRange(&'a crate::timeline::AnimationRange),
    /// CSS `timeline-scope` (LLP 1057.003 D4).
    TimelineScope(&'a crate::timeline::TimelineScope),
    /// A node's runtime custom properties (LLP 1123 D5).
    SafeAreaProperties(&'a crate::style::safe_area_properties::SafeAreaProperties),
    /// CSS `scroll-timeline-name` or `view-timeline-name` (LLP 1057.003 D5).
    TimelineName(&'a crate::timeline::TimelineName),
    /// CSS `view-timeline-inset` (LLP 1057.003 D5).
    ViewTimelineInset(&'a crate::timeline::ViewTimelineInset),
    /// SVG paint (LLP 1055 D2).
    Paint(&'a crate::svg::Paint),
    /// SVG `stroke-dasharray` (LLP 1055 D2).
    DashArray(&'a crate::svg::DashArray),
    /// CSS `transform` on an SVG element (LLP 1055.000 D5).
    Transform(&'a crate::svg::TransformList),
    /// CSS `transform-origin` (LLP 1055.000 D5).
    TransformOrigin(&'a crate::svg::TransformOrigin),
    /// CSS `object-position`, relative to the space left by the object.
    ObjectPosition(&'a crate::object::Position),
    /// SVG `paint-order` (LLP 1055.000 D7).
    PaintOrder(&'a crate::svg::PaintOrder),
    /// SVG `marker-start`, `marker-mid`, `marker-end` (LLP 1055.000 D9).
    Marker(&'a crate::svg::MarkerRef),
    /// CSS `filter` on SVG elements (LLP 1055.000 D14).
    Filter(&'a crate::svg::filter::FilterList),
    /// CSS `background-image`: `none` or one gradient (LLP 1066).
    BackgroundImage(&'a crate::gradient::BackgroundImage),
    /// CSS `box-shadow`: `none` or a list (LLP 1077 D4).
    BoxShadow(&'a BoxShadows),
    /// CSS `backdrop-filter`, in authored order (LLP 1053.000 D1).
    BackdropFilter(&'a BackdropFilter),
    /// CSS `text-shadow` (LLP 1077 D3).
    TextShadow(&'a TextShadow),
    /// CSS `font-variation-settings` (LLP 1019 D9).
    FontVariations(&'a FontVariations),
    /// CSS `font-feature-settings` (CSS Fonts 4 §6.12).
    FontFeatures(&'a FontFeatures),
    /// CSS `mask-image`: `none` or one gradient (LLP 1077 D2).
    MaskImage(&'a crate::gradient::BackgroundImage),
    /// CSS `corner-shape` (LLP 1077 D1).
    CornerShape(&'a crate::corner::CornerShape),
    /// CSS `rotate`'s axis (LLP 1077 D8).
    RotateAxis(&'a space::RotateAxis),
    /// A symbol's palette (LLP 1077 D10).
    SymbolPalette(&'a symbols::SymbolPalette),
    /// A dimension.
    Dimension(Dimension),
    /// A number (`f32`, `u8`, `u16`, `u32`, `i32` rows).
    Number(f64),
    /// A colour a row holds: fixed, or a `light-dark()` pair a host resolves
    /// (LLP 1034 D1).
    ColorValue(ColorValue),
    /// Two numbers.
    Vec2(Vec2),
    /// An enum value, by its declared (CSS) name.
    Enum(&'static str),
    /// Grid tracks.
    Tracks(&'a GridTracks),
    /// A grid placement.
    Placement(&'a GridPlacement),
    /// The `transition` row.
    Transitions(&'a Transitions),
    /// The `animation` row (LLP 1055 D5).
    Animations(&'a Animations),
}
