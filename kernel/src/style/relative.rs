//! CSS's font-relative and viewport lengths (CSS Values 4 §6.1), a
//! platform text style as a `font-size` (`-exact-title1`, LLP 1115 D3), and
//! the hairline, one device pixel (`-exact-hairline`, LLP 1115.000 D10.3).
//!
//! A row authored as `1.5rem` or `0.8em` keeps what was written here, beside
//! the row, and the row itself always holds the pixels it resolves to — what
//! CSS calls the computed value. Layout, measurement and native paint read
//! those pixels. Live web CSS keeps authored `em`, viewport units, and
//! `rem` on `translate`, `:active translate`, and `translate_z` while writing
//! other `rem` rows as pixels; the JS target's CSS keeps all three
//! (`exact_web::css::css_text_relative`). SVG
//! geometry attributes on both targets keep authored `em` and `rem` for the
//! browser to resolve. The kernel resolves relative rows at the end of a
//! commit only when their inputs change: style, ancestry, inherited or control
//! font, root font size, display scale, or viewport basis. Parents resolve before children
//! ([`crate::txn`]).
//! `rem` resolves against the root font size the host sets
//! ([`crate::Kernel::set_root_font_size`]), `em` against the element's own
//! computed `font-size` — and, for `font-size` itself, against the parent's,
//! as CSS says. `px` never scales. A text style is the platform's size for it
//! at the root font size (the platform's body size): the schema's ramp,
//! [`text_style_size`]. A hairline is 1 px over the display's scale, which
//! the host sets as it sets the root font size
//! ([`crate::Kernel::set_display_scale`]) and which is 1 until it does: a
//! layout input, so a hairline border is one device pixel in layout and in
//! paint on every host, where an authored `0.5` is one only at 2x.
//! @ref LLP 1069.000 D3
//! @ref LLP 1115.000 D10.3

use crate::error::StyleValueError;
use crate::generated::{StyleCodec, StyleId, StyleProps};
use crate::style::calc::nonnegative_row;
use crate::style::StyleValue;

mod translate;
pub(crate) mod wire;

pub use translate::TranslateLength;

/// CSS's initial root font size: `medium`, 16 px.
pub const MEDIUM: f32 = 16.0;

/// The basis a relative length multiplies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    /// The root element's font size.
    Rem,
    /// One percent of a viewport dimension (CSS Values 4 §6.1.2).
    Viewport(crate::ViewportUnit),
    /// The element's font size (for `font-size`, the parent's).
    Em,
    /// A platform text style's size at the root font size, by its id in
    /// [`crate::TEXT_STYLES`]; only a `font-size` is one.
    TextStyle(u8),
    /// One device pixel (`-exact-hairline`): 1 px over the display's scale.
    Hairline,
    /// A length ramp's length at the root font size, by its index in
    /// [`crate::LENGTH_RAMPS`] (LLP 1137): a platform metric that grows with
    /// the text size as a text style does.
    Ramp(u8),
    /// `min(<text style>, <length>)` on a `font-size`: the style's size at
    /// the root font size, at most the row's number of pixels, as UIKit's
    /// `UIFontMetrics.scaledFont(for:maximumPointSize:)` caps one (a
    /// calendar's day numbers stop growing at AX1, where seven columns of two
    /// digits still fit). The one unit whose number is no factor ([`Unit::px`]).
    TextStyleAtMost(u8),
}

impl Unit {
    /// Whether it is a container unit, which a box's query containers size (LLP 1123 D16).
    pub fn is_container(self) -> bool {
        matches!(self, Unit::Viewport(u) if u.is_container())
    }

    /// The pixels one of this unit is, given the root's and the
    /// reference (the parent's or the element's) font size, and the pixels
    /// one device pixel is ([`device_pixel`]), and the viewport environment.
    pub fn basis(self, root: f32, reference: f32, device: f32, env: &crate::Env) -> f32 {
        match self {
            Unit::Rem => root,
            Unit::Viewport(unit) => unit.basis(env) / 100.0,
            Unit::Em => reference,
            Unit::TextStyle(id) => text_style_size(id, root),
            Unit::Hairline => device,
            Unit::Ramp(id) => crate::LENGTH_RAMPS
                .get(usize::from(id))
                .map_or(0.0, |(_, sizes)| ramp(sizes, root)),
            Unit::TextStyleAtMost(id) => text_style_size(id, root),
        }
    }

    /// A capped text style as the web writes it: the style's `rem` at CSS's
    /// `medium`, held to the cap by the browser's `min()`.
    pub fn capped_css(self, n: f32) -> String {
        let rem = self.basis(MEDIUM, MEDIUM, 1.0, &crate::Env::default()) / MEDIUM;
        format!(
            "min({}rem, {}px)",
            exact_num::Shortest(f64::from(rem)),
            exact_num::Shortest(f64::from(n))
        )
    }

    /// The pixels `n` of this unit is: `n` times [`Unit::basis`], or for a
    /// capped text style, the style's size held to `n`.
    pub fn px(self, n: f32, root: f32, reference: f32, device: f32, env: &crate::Env) -> f32 {
        match self {
            Unit::TextStyleAtMost(_) => self.basis(root, reference, device, env).min(n),
            _ => n * self.basis(root, reference, device, env),
        }
    }
}

/// The pixels one device pixel is on a display of `scale` device pixels a
/// px: what a hairline resolves to.
pub fn device_pixel(scale: f32) -> f32 {
    1.0 / scale
}

/// A named length's unit by its written name, `-exact-<name>` of the
/// schema's `lengths`, ASCII case-insensitively, as CSS matches keywords.
/// @ref LLP 1115.000 D10.3
pub fn named_length(name: &str) -> Option<Unit> {
    let name = name.trim_matches(['\t', '\n', '\u{c}', '\r', ' ']);
    let exact = name
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("-exact-"))
        .map(|_| &name[7..])?;
    if crate::NAMED_LENGTHS
        .iter()
        .any(|n| exact.eq_ignore_ascii_case(n))
    {
        return Some(Unit::Hairline);
    }
    crate::LENGTH_RAMPS
        .iter()
        .position(|(n, _)| exact.eq_ignore_ascii_case(n))
        .map(|i| Unit::Ramp(i as u8))
}

/// A text style's id by its written name: `-exact-<name>` or its WebKit
/// alias, ASCII case-insensitively, as CSS matches keywords. An Exact role's
/// trailing number may follow a hyphen: `-exact-title-1` is `-exact-title1`.
/// @ref LLP 1115 D3, LLP 1116.007 D3.2
pub fn text_style(name: &str) -> Option<u8> {
    let name = name.trim_matches(['\t', '\n', '\u{c}', '\r', ' ']);
    let exact = name
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("-exact-"))
        .map(|_| &name[7..]);
    crate::TEXT_STYLES
        .iter()
        .position(|s| {
            exact.is_some_and(|n| same_role(n, s.name))
                || (!s.alias.is_empty() && name.eq_ignore_ascii_case(s.alias))
        })
        .map(|i| i as u8)
}

/// Whether `written` is the role `name`, or `name` with a hyphen before its
/// last digit (`title-1` for `title1`).
fn same_role(written: &str, name: &str) -> bool {
    written.eq_ignore_ascii_case(name)
        || written.rsplit_once('-').is_some_and(|(stem, number)| {
            number.len() == 1
                && name.len() == stem.len() + 1
                && name.ends_with(number)
                && name.as_bytes()[..stem.len()].eq_ignore_ascii_case(stem.as_bytes())
        })
}

/// The index of `column` among a text style's columns (the metric table's).
pub fn column_index(column: crate::style::metrics::Column) -> usize {
    use crate::style::metrics::Column;
    match column {
        Column::Web | Column::Terminal => 0,
        Column::Ios => 1,
        Column::Mac => 2,
        Column::Neutral => 3,
        Column::Material => 4,
    }
}

/// Text style `id`'s weight in `column`, CSS's number (LLP 1115.000 D12.2).
pub fn text_style_weight(id: u8, column: crate::style::metrics::Column) -> u16 {
    crate::TEXT_STYLES
        .get(usize::from(id))
        .map_or(400, |s| s.weights[column_index(column)])
}

/// Text style `id`'s leading in `column`: a line height over its size, or
/// `normal`, the face's own (LLP 1115.000 D12.2).
pub fn text_style_leading(
    id: u8,
    column: crate::style::metrics::Column,
    root: f32,
) -> crate::LineHeight {
    use crate::LineHeight;
    let Some(style) = crate::TEXT_STYLES.get(usize::from(id)) else {
        return LineHeight::Normal;
    };
    if column == crate::style::metrics::Column::Ios {
        let bodies = crate::TEXT_STYLE_BODIES;
        let root = root.clamp(bodies[0], bodies[bodies.len() - 1]);
        let size = ramp(style.sizes, root);
        let pitch = ramp(style.ios_pitches, root);
        // An f32 ratio can straddle a whole point even at the style's own
        // size (29 / 23). Round only the final product to layout precision.
        return LineHeight::Number(f64::from(pitch) / f64::from(size));
    }
    style.leadings[column_index(column)]
        .map_or(LineHeight::Normal, |n| LineHeight::Number(f64::from(n)))
}

/// The size of text style `id` at `root` in the process's metric column.
/// The schema's ramp interpolates between its body sizes and scales the
/// nearest row outside them (LLP 1115 D3). Material scales its sp size by
/// the root over 16 (LLP 1115.001 D4).
pub fn text_style_size(id: u8, root: f32) -> f32 {
    use crate::style::metrics::{column, Column};
    // shortcut: Android scales sp non-linearly above a font scale of 1 since
    // Android 14; this scales linearly, as the root does, until the host
    // reports each style's size (LLP 1115.001 D4).
    crate::TEXT_STYLES
        .get(usize::from(id))
        .map_or(root, |style| match column() {
            Column::Material => (style.material_size / MEDIUM) * root,
            _ => ramp(style.sizes, root),
        })
}

/// A ramp of sizes, one per [`crate::TEXT_STYLE_BODIES`] body size, read
/// where the root font size is `root`: between two body sizes it
/// interpolates; below the first or above the last, the nearest size scales
/// with the root.
fn ramp(sizes: &[f32], root: f32) -> f32 {
    let bodies = crate::TEXT_STYLE_BODIES;
    let last = bodies.len() - 1;
    if root < bodies[0] {
        return sizes[0] * root / bodies[0];
    }
    if root > bodies[last] {
        return sizes[last] * root / bodies[last];
    }
    let i = bodies.iter().position(|&b| b >= root).unwrap_or(last);
    if root == bodies[i] {
        return sizes[i];
    }
    let (b0, b1) = (bodies[i - 1], bodies[i]);
    let t = (root - b0) / (b1 - b0);
    sizes[i - 1] + (sizes[i] - sizes[i - 1]) * t
}

/// A retained relative length or CSS length math expression on a style row
/// (LLP 1069.000 D3, LLP 1035.000.000).
#[derive(Debug, Clone, PartialEq)]
pub enum LengthSpec {
    /// A single relative unit scaled by `f32` (`rem`, `em`, viewport, text style, hairline, ramp).
    Scaled(Unit, f32),
    /// A CSS length math function (`calc()`, `min()`, `max()`, `clamp()`) on an
    /// `admits_math` row (`line-height`, `font-size`, `border-*-width`, etc.).
    Math(crate::style::calc::Comparison),
    /// Retained x/y lengths for `Translate` or `PressTranslate` where at least
    /// one axis reads `rem` or a non-container viewport unit (LLP 1001 §1).
    Translate([TranslateLength; 2]),
    /// Retained z length for `TranslateZ` when z reads `rem` (LLP 1001 §1).
    TranslateZ(TranslateLength),
}

impl LengthSpec {
    /// Whether it is 0 whatever it is relative to (`0em`).
    pub fn is_zero(&self) -> bool {
        matches!(self, LengthSpec::Scaled(_, n) if *n == 0.0)
    }

    /// Whether it reads a container unit (`cqw`..`cqmax`, LLP 1123 D16).
    pub fn is_container(&self) -> bool {
        match self {
            Self::Scaled(unit, _) => unit.is_container(),
            Self::Math(c) => c.reads_container(),
            Self::Translate(axes) => {
                debug_assert!(!axes.iter().any(|a| matches!(
                    a,
                    TranslateLength::Viewport(u, _) if u.is_container()
                )));
                false
            }
            Self::TranslateZ(z) => {
                debug_assert!(matches!(z, TranslateLength::Rem { .. }));
                false
            }
        }
    }

    /// Whether any viewport unit this length reads changed basis between `old` and `new`.
    pub(crate) fn reads_viewport_change(&self, old: &crate::Env, new: &crate::Env) -> bool {
        match self {
            Self::Scaled(Unit::Viewport(u), _) => u.basis(old) != u.basis(new),
            Self::Scaled(..) | Self::TranslateZ(..) => false,
            Self::Math(c) => c.reads_viewport_change(old, new),
            Self::Translate(axes) => axes.iter().any(|a| a.reads_viewport_change(old, new)),
        }
    }

    /// Resolve a retained `Translate` pair to pixel offsets under `env`.
    pub fn vec2(&self, env: &crate::Env) -> Option<crate::Vec2> {
        match self {
            Self::Translate([x, y]) => Some(crate::Vec2 {
                x: x.px(env),
                y: y.px(env),
            }),
            _ => None,
        }
    }

    /// Resolve to computed pixels under `root`, `reference`, `device`, and `env`.
    /// `line-height` viewport lengths and length math evaluate in `f64`, censor via
    /// `calc::narrow`, and clamp negative results to `0.0` (CSS Values 4 §10.9.2, §10.12).
    pub fn px(&self, id: StyleId, root: f32, reference: f32, device: f32, env: &crate::Env) -> f32 {
        match self {
            Self::Scaled(Unit::Viewport(u), n) if id == StyleId::LineHeight => {
                u.resolve_px(*n, env).max(0.0)
            }
            Self::Scaled(unit, n) => unit.px(*n, root, reference, device, env),
            Self::Math(c) => {
                let value = if env.root_font_size == root {
                    c.value(env, None)
                } else {
                    let mut scoped = env.clone();
                    scoped.root_font_size = root;
                    c.value(&scoped, None)
                };
                let px = value.unwrap_or(0.0);
                if nonnegative_row(id) {
                    px.max(0.0)
                } else {
                    px
                }
            }
            Self::Translate(_) | Self::TranslateZ(_) => {
                debug_assert!(false, "LengthSpec::Translate* resolves via TranslateLength");
                0.0
            }
        }
    }
}

/// The rows of one style authored as relative lengths or length math, in row order.
/// Empty — no allocation — for every style that uses none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Relative(Vec<(StyleId, LengthSpec)>);

impl Relative {
    /// Whether no row is relative.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The row's scalar relative length, if it has one.
    pub fn get(&self, id: StyleId) -> Option<(Unit, f32)> {
        self.0
            .iter()
            .find(|(row, _)| *row == id)
            .and_then(|(_, spec)| match spec {
                LengthSpec::Scaled(unit, n) => Some((*unit, *n)),
                LengthSpec::Math(_) | LengthSpec::Translate(_) | LengthSpec::TranslateZ(_) => None,
            })
    }

    /// The row's retained relative length or length math, if it has one.
    pub fn get_spec(&self, id: StyleId) -> Option<&LengthSpec> {
        self.0
            .iter()
            .find(|(row, _)| *row == id)
            .map(|(_, spec)| spec)
    }

    /// Every scalar relative row, in row order.
    pub fn iter(&self) -> impl Iterator<Item = (StyleId, Unit, f32)> + '_ {
        self.0.iter().filter_map(|(row, spec)| match spec {
            LengthSpec::Scaled(unit, n) => Some((*row, *unit, *n)),
            LengthSpec::Math(_) | LengthSpec::Translate(_) | LengthSpec::TranslateZ(_) => None,
        })
    }

    /// Every retained relative or length-math row, in row order.
    pub fn iter_specs(&self) -> impl Iterator<Item = (StyleId, &LengthSpec)> + '_ {
        self.0.iter().map(|(row, spec)| (*row, spec))
    }

    /// Set or remove the row's retained length.
    pub(crate) fn put(&mut self, id: StyleId, value: Option<LengthSpec>) {
        let at = self.0.iter().position(|(row, _)| *row >= id);
        let here = at.is_some_and(|i| self.0[i].0 == id);
        match (value, at) {
            (Some(spec), Some(i)) if here => self.0[i] = (id, spec),
            (Some(spec), Some(i)) => self.0.insert(i, (id, spec)),
            (Some(spec), None) => self.0.push((id, spec)),
            (None, Some(i)) if here => {
                self.0.remove(i);
            }
            (None, _) => {}
        }
    }

    /// Take `from`'s relative lengths for the rows in `mask`, as the rows
    /// themselves are copied.
    pub(crate) fn copy(&mut self, from: &Relative, mask: crate::StyleMask) {
        if self.0.is_empty() && from.0.is_empty() {
            return;
        }
        self.0.retain(|(row, _)| !mask.has(*row));
        for (row, spec) in &from.0 {
            if mask.has(*row) {
                self.put(*row, Some(spec.clone()));
            }
        }
    }

    /// The bytes that tell two styles' relative rows apart, for sharing and wire encoding.
    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        for (row, spec) in &self.0 {
            out.extend_from_slice(&row.bit().to_le_bytes());
            match spec {
                LengthSpec::Scaled(unit, n) => {
                    match unit {
                        Unit::Rem => out.push(0),
                        Unit::Viewport(unit) => out.extend_from_slice(&[6, *unit as u8]),
                        Unit::Em => out.push(1),
                        Unit::TextStyle(id) => out.extend_from_slice(&[2, *id]),
                        Unit::Hairline => out.push(3),
                        Unit::Ramp(id) => out.extend_from_slice(&[4, *id]),
                        Unit::TextStyleAtMost(id) => out.extend_from_slice(&[5, *id]),
                    }
                    out.extend_from_slice(&n.to_bits().to_le_bytes());
                }
                LengthSpec::Math(c) => {
                    out.push(7);
                    let mut w = crate::wire::codec::Writer::new();
                    c.encode(&mut w);
                    out.extend_from_slice(w.as_slice());
                }
                LengthSpec::Translate(axes) => {
                    out.push(8);
                    for axis in axes {
                        match axis {
                            TranslateLength::Points(px) => {
                                out.push(0);
                                out.extend_from_slice(&px.to_bits().to_le_bytes());
                            }
                            TranslateLength::Viewport(unit, n) => {
                                debug_assert!(!unit.is_container());
                                out.push(1);
                                out.push(*unit as u8);
                                out.extend_from_slice(&n.to_bits().to_le_bytes());
                            }
                            TranslateLength::Rem { px, rem } => {
                                debug_assert!(rem.is_finite() && *rem != 0.0 && px.is_finite());
                                out.push(2);
                                out.extend_from_slice(&px.to_bits().to_le_bytes());
                                out.extend_from_slice(&rem.to_bits().to_le_bytes());
                            }
                        }
                    }
                }
                LengthSpec::TranslateZ(z) => {
                    let TranslateLength::Rem { px, rem } = z else {
                        unreachable!("TranslateZ retains only Rem lengths");
                    };
                    debug_assert!(rem.is_finite() && *rem != 0.0 && px.is_finite());
                    out.push(9);
                    out.extend_from_slice(&px.to_bits().to_le_bytes());
                    out.extend_from_slice(&rem.to_bits().to_le_bytes());
                }
            }
        }
    }
}

/// Whether CSS admits a length on this row: every
/// dimension row, `line-height`, and the pixel rows below. Which of them
/// refuse a negative length is [`nonnegative_row`]'s to say.
pub fn admits_relative(id: StyleId) -> bool {
    use StyleId::*;
    matches!(id.codec(), StyleCodec::Dimension | StyleCodec::LineHeight)
        || matches!(
            id,
            FontSize
                | LetterSpacing
                | TextIndent
                | RowGap
                | ColumnGap
                | BorderWidthTop
                | BorderWidthRight
                | BorderWidthBottom
                | BorderWidthLeft
                | ShapeMargin
                | BorderSpacing
                | TextDecorationThickness
                | OutlineWidth
                | OutlineOffset
        )
}

/// Non-dimension rows in [`admits_relative`] that carry [`LengthSpec::Math`]
/// (`line-height`, `font-size`, `border-*-width`, `row-gap`, `column-gap`,
/// `letter-spacing`, `text-indent`, `shape-margin`, `border-spacing`).
/// Dimension rows already parse CSS math into `Dimension::Compare`.
pub(crate) fn admits_math(id: StyleId) -> bool {
    admits_relative(id) && id.codec() != StyleCodec::Dimension
}

/// A length row that takes `px` and no relative unit yet (QUEUE.md, "`rem`/`em`
/// where the kernel still takes only `px`").
pub(crate) fn pixels_only(id: StyleId) -> bool {
    use StyleId::*;
    matches!(
        id,
        StrokeWidth | StrokeDashoffset | Perspective | TextStrokeWidth
    )
}

/// A font-relative or viewport length, a text style, or a named platform length.
pub fn parse(text: &str) -> Option<(Unit, f32)> {
    if let Some(id) = text_style(text) {
        return Some((Unit::TextStyle(id), 1.0));
    }
    if let Some(capped) = text_style_at_most(text) {
        return Some(capped);
    }
    if let Some(unit) = named_length(text) {
        return Some((unit, 1.0));
    }
    let t = text.trim_matches(['\t', '\n', '\u{c}', '\r', ' ']);
    if let Some(crate::Dimension::Viewport(unit, n)) = super::viewport::parse(t) {
        return Some((Unit::Viewport(unit), n));
    }
    let suffix = t.get(t.len().saturating_sub(3)..)?;
    let (unit, number) = if suffix.eq_ignore_ascii_case("rem") {
        (Unit::Rem, &t[..t.len() - 3])
    } else if suffix
        .get(suffix.len().saturating_sub(2)..)
        .is_some_and(|s| s.eq_ignore_ascii_case("em"))
    {
        (Unit::Em, &t[..t.len() - 2])
    } else {
        return None;
    };
    // A number with no sign or digit before the unit (`rem`, `-em`) is none.
    let n = super::parse_pixel_length(&format!("{number}px"))?;
    (!number.is_empty() && n.is_finite()).then_some((unit, n))
}

/// `min(<text style>, <px length>)`, in either order: a capped text style.
fn text_style_at_most(text: &str) -> Option<(Unit, f32)> {
    let t = text.trim_matches(['\t', '\n', '\u{c}', '\r', ' ']);
    t.get(..4).filter(|h| h.eq_ignore_ascii_case("min("))?;
    let args = t[4..].strip_suffix(')')?;
    let (a, b) = args.split_once(',')?;
    let (a, b) = (a.trim(), b.trim());
    let (style, cap) = match (text_style(a), text_style(b)) {
        (Some(id), None) => (id, b),
        (None, Some(id)) => (id, a),
        _ => return None,
    };
    let px = super::parse_pixel_length(cap)?;
    (px.is_finite() && px > 0.0).then_some((Unit::TextStyleAtMost(style), px))
}

/// The row's relative length when `value` is one, refused when the row
/// admits no length or no negative one.
pub(crate) fn of(id: StyleId, value: &StyleValue) -> Result<Option<(Unit, f32)>, StyleValueError> {
    let StyleValue::Text(text) = value else {
        return Ok(None);
    };
    let Some((unit, n)) = parse(text) else {
        return Ok(None);
    };
    if matches!(unit, Unit::TextStyle(_) | Unit::TextStyleAtMost(_)) && id != StyleId::FontSize {
        return Err(StyleValueError::WrongKind {
            style: id,
            expected: "a length: a text style is a `font-size`",
        });
    }
    if matches!(unit, Unit::Hairline | Unit::Ramp(_))
        && matches!(id, StyleId::FontSize | StyleId::LineHeight)
    {
        return Err(StyleValueError::WrongKind {
            style: id,
            expected: "a size of text: `-exact-hairline` is a width",
        });
    }
    if matches!(unit, Unit::Viewport(_)) && id.codec() == StyleCodec::Dimension {
        return Ok(None);
    }
    // A track list and a position read a `rem` or viewport length in their
    // own grammar, alone as among others (`10rem` as `10rem 1fr`).
    if matches!(unit, Unit::Rem | Unit::Viewport(_))
        && matches!(id.codec(), StyleCodec::Tracks | StyleCodec::ObjectPosition)
    {
        return Ok(None);
    }
    if !admits_relative(id) {
        return Err(StyleValueError::WrongKind {
            style: id,
            expected: if pixels_only(id) {
                "px: relative units are not built on this row"
            } else {
                "no length: relative units are lengths"
            },
        });
    }
    if n < 0.0 && nonnegative_row(id) {
        return Err(StyleValueError::WrongKind {
            style: id,
            expected: "a nonnegative length",
        });
    }
    Ok(Some((unit, n)))
}

/// A `<number>px` text on a pixel row that reads a bare number as pixels
/// (`font-size="14px"`, `letter-spacing="0.5px"`): the number, as CSS takes
/// both spellings (LLP 1102 §3.10). A dimension or line-height row reads its
/// own text; any other row is left to its conversion, which refuses it. A
/// negative length on a row CSS refuses one on is refused, as `rem` is.
pub(crate) fn pixels_text(
    id: StyleId,
    value: &StyleValue,
) -> Result<Option<StyleValue<'static>>, StyleValueError> {
    let StyleValue::Text(text) = value else {
        return Ok(None);
    };
    // SVG's stroke lengths read a bare number as pixels too, and CSS takes `2px` there.
    let stroke = matches!(id, StyleId::StrokeWidth | StyleId::StrokeDashoffset);
    if matches!(id.codec(), StyleCodec::Dimension | StyleCodec::LineHeight)
        || !(admits_relative(id) || stroke)
    {
        return Ok(None);
    }
    let t = text.trim_matches(['\t', '\n', '\u{c}', '\r', ' ']);
    let px = t.len() > 2
        && t.get(t.len() - 2..)
            .is_some_and(|u| u.eq_ignore_ascii_case("px"));
    let Some(n) = super::parse_pixel_length(t).filter(|_| px) else {
        return Ok(None);
    };
    if n < 0.0 && nonnegative_row(id) {
        return Err(StyleValueError::WrongKind {
            style: id,
            expected: "a nonnegative length",
        });
    }
    Ok(Some(StyleValue::Number(n as f64)))
}

/// CSS's unitless zero, a length (CSS Values 4 §6.1), on a pixel row: the
/// number 0, which the row's codec reads. A computed shorthand's side is
/// one (`border-width=`${w}px 0``). Not `line-height`, whose bare number
/// is a multiplier.
fn unitless_zero(id: StyleId, value: &StyleValue) -> Option<StyleValue<'static>> {
    let StyleValue::Text(text) = value else {
        return None;
    };
    let stroke = matches!(id, StyleId::StrokeWidth | StyleId::StrokeDashoffset);
    if id.codec() == StyleCodec::LineHeight || !(admits_relative(id) || stroke) {
        return None;
    }
    let n = super::parse_css_number(text.trim_matches(['\t', '\n', '\u{c}', '\r', ' ']))?;
    (n == 0.0).then_some(StyleValue::Number(0.0))
}

type PreparedLength = (Option<LengthSpec>, Option<StyleValue<'static>>);

fn prepare_length_math(id: StyleId, text: &str) -> Result<PreparedLength, StyleValueError> {
    use crate::style::calc;
    use crate::Dimension;
    let dim = match calc::parse(text) {
        Err(calc::Refused::Comparison(reason)) => {
            return Err(StyleValueError::BadComparison { style: id, reason });
        }
        Err(calc::Refused::Env(refusal)) => {
            return Err(StyleValueError::BadEnv { style: id, refusal });
        }
        Ok(Some(d)) => d,
        Ok(None) => return Ok((None, None)),
    };
    if dim.has_percent() {
        return Err(StyleValueError::WrongKind {
            style: id,
            expected: calc::without_percent(id),
        });
    }
    let nonneg = nonnegative_row(id);
    match dim {
        Dimension::Points(px) => Ok((None, Some(pixels(id, if nonneg { px.max(0.0) } else { px })))),
        Dimension::Viewport(unit, n) if n.is_finite() && (n >= 0.0 || !nonneg) => {
            let spec = LengthSpec::Scaled(Unit::Viewport(unit), n);
            let value = provisional_spec(id, &spec);
            Ok((Some(spec), Some(value)))
        }
        Dimension::Viewport(_, n) if n.is_finite() => Ok((None, Some(pixels(id, 0.0)))),
        Dimension::Compare(c) if c.is_line_height_math() => {
            let spec = LengthSpec::Math(c);
            let value = provisional_spec(id, &spec);
            Ok((Some(spec), Some(value)))
        }
        _ => Err(StyleValueError::WrongKind {
            style: id,
            expected: "a length math expression using px, rem, or viewport/container units (not %, em, env(), or var())",
        }),
    }
}

/// Dispatch a length by its final byte, after CSS whitespace. Viewport units
/// share final bytes with cell and pixel lengths, so those try both parsers.
pub(crate) fn prepare(id: StyleId, value: &StyleValue) -> Result<PreparedLength, StyleValueError> {
    debug_assert!(
        !matches!(
            id,
            StyleId::Translate
                | StyleId::TranslatePercent
                | StyleId::TranslateZ
                | StyleId::PressTranslate
                | StyleId::PressTranslatePercent
        ),
        "translate rows are handled by space::set_translation before relative::prepare"
    );
    // A text style is a keyword, so no last byte tells it: every name and
    // alias begins `-` (LLP 1115 D3), which only a negative length shares.
    if let StyleValue::Text(text) = value {
        let dashed = text
            .trim_start_matches(['\t', '\n', '\u{c}', '\r', ' '])
            .starts_with('-');
        if (dashed && (text_style(text).is_some() || named_length(text).is_some()))
            || text_style_at_most(text).is_some()
        {
            let relative = of(id, value)?.map(|(u, n)| LengthSpec::Scaled(u, n));
            let converted = relative.as_ref().map(|r| provisional_spec(id, r));
            return Ok((relative, converted));
        }
        if admits_math(id) && text.contains('(') {
            return prepare_length_math(id, text);
        }
    }
    let last = match value {
        StyleValue::Text(text) => text
            .trim_end_matches(['\t', '\n', '\u{c}', '\r', ' '])
            .as_bytes()
            .last()
            .copied(),
        _ => None,
    };
    match last {
        // `i` and `b` end `cqi` and `cqb`, which `of` refuses on these rows
        Some(b'm' | b'M' | b'w' | b'W' | b'n' | b'N' | b'i' | b'I' | b'b' | b'B') => {
            let relative = of(id, value)?.map(|(u, n)| LengthSpec::Scaled(u, n));
            let converted = relative.as_ref().map(|r| provisional_spec(id, r));
            Ok((relative, converted))
        }
        Some(b'h' | b'H') => {
            let relative = of(id, value)?.map(|(u, n)| LengthSpec::Scaled(u, n));
            let converted = match relative.as_ref() {
                Some(r) => Some(provisional_spec(id, r)),
                None => super::cells::of(id, value)?,
            };
            Ok((relative, converted))
        }
        Some(b'x' | b'X') => {
            let relative = of(id, value)?.map(|(u, n)| LengthSpec::Scaled(u, n));
            let converted = match relative.as_ref() {
                Some(r) => Some(provisional_spec(id, r)),
                None => pixels_text(id, value)?,
            };
            Ok((relative, converted))
        }
        Some(b'0'..=b'9' | b'.') => Ok((None, unitless_zero(id, value))),
        _ => Ok((None, None)),
    }
}

/// What the row holds until the kernel resolves it: the length at CSS's
/// initial font size and an unset viewport, in the form the row's codec reads as pixels.
pub(crate) fn provisional_spec(id: StyleId, spec: &LengthSpec) -> StyleValue<'static> {
    pixels(id, spec.px(id, MEDIUM, MEDIUM, 1.0, &crate::Env::default()))
}

fn pixels(id: StyleId, px: f32) -> StyleValue<'static> {
    if id.codec() == StyleCodec::LineHeight {
        StyleValue::Text(format!("{}px", exact_num::Shortest(px as f64)).into())
    } else {
        StyleValue::Number(px as f64)
    }
}

impl StyleProps {
    /// Write the pixels a relative row resolves to, keeping it relative.
    /// `false` when the row already held them.
    pub(crate) fn set_resolved(&mut self, id: StyleId, px: f32) -> bool {
        let mut patch = StyleProps::default();
        // A resolved length the row refuses (an overflow to infinity) leaves
        // the row as it was.
        if patch.set_dynamic(id, &pixels(id, px)).is_err()
            || (self.mask.has(id) && self.get(id) == patch.get(id))
        {
            return false;
        }
        let keep = self.relative.get_spec(id).cloned();
        self.copy_rows(&patch, crate::StyleMask::of(id));
        self.relative.put(id, keep);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `min(<text style>, <length>)`: the style's size at the root font size
    /// up to the cap, either way round, on a `font-size` only.
    #[test]
    fn a_capped_text_style_is_its_size_up_to_the_cap() {
        let id = text_style("-exact-subheadline").unwrap();
        for text in [
            "min(-exact-subheadline, 31px)",
            "min(31px, -exact-subheadline)",
            " MIN(-exact-subheadline,31px) ",
        ] {
            assert_eq!(
                parse(text),
                Some((Unit::TextStyleAtMost(id), 31.0)),
                "{text}"
            );
        }
        let (unit, n) = parse("min(-exact-subheadline, 31px)").unwrap();
        for root in [17.0, 23.0, 53.0] {
            let style = text_style_size(id, root);
            assert_eq!(
                unit.px(n, root, 0.0, 1.0, &crate::Env::default()),
                style.min(31.0),
                "at {root}"
            );
        }
        assert!(text_style_size(id, 53.0) > 31.0, "the cap holds at AX5");
        assert!(
            of(
                StyleId::Width,
                &StyleValue::Text("min(-exact-subheadline, 31px)".into())
            )
            .is_err(),
            "a text style is a font-size"
        );
        assert_eq!(parse("min(-exact-subheadline)"), None);
        assert_eq!(
            parse("min(12px, 31px)"),
            None,
            "no text style: CSS's own min()"
        );
    }

    /// LLP 1137: a length ramp is its length at the root font size, read
    /// along the body sizes as a text style's size is, and is no font's size.
    #[test]
    fn a_length_ramp_is_its_length_at_the_root_font_size() {
        let unit = named_length("-exact-accessory-checkmark-width").expect("a ramp");
        assert!(matches!(unit, Unit::Ramp(_)));
        for (root, px) in [
            (17.0, 19.0),
            (28.0, 31.33),
            (40.0, 36.0),
            (53.0, 48.0),
            (13.0, 14.55),
        ] {
            assert!(
                (unit.basis(root, 99.0, 1.0, &crate::Env::default()) - px).abs() < 0.01,
                "{root}: {}",
                unit.basis(root, 99.0, 1.0, &crate::Env::default())
            );
        }
        assert!(
            (unit.basis(18.0, 0.0, 1.0, &crate::Env::default()) - 20.335).abs() < 0.01,
            "between two bodies it interpolates"
        );
        assert!(of(
            StyleId::FontSize,
            &StyleValue::Text("-exact-accessory-checkmark-width".into())
        )
        .is_err());
        assert_eq!(
            of(
                StyleId::Width,
                &StyleValue::Text("-exact-accessory-checkmark-height".into())
            )
            .unwrap(),
            Some((
                named_length("-exact-accessory-checkmark-height").unwrap(),
                1.0
            ))
        );
    }

    #[test]
    fn length_dispatch_preserves_conversions_and_refusals_for_every_row() {
        fn prior(id: StyleId, value: &StyleValue) -> Result<PreparedLength, StyleValueError> {
            if let StyleValue::Text(text) = value {
                if admits_math(id) && text.contains('(') && text_style_at_most(text).is_none() {
                    return prepare_length_math(id, text);
                }
            }
            let relative = of(id, value)?.map(|(u, n)| LengthSpec::Scaled(u, n));
            let provisional = relative.as_ref().map(|r| super::provisional_spec(id, r));
            let pixels = pixels_text(id, value)?;
            let cells = super::super::cells::of(id, value)?;
            let zero = unitless_zero(id, value);
            Ok((relative, provisional.or(pixels).or(cells).or(zero)))
        }
        let texts = [
            "",
            "#00abff",
            "#ABC",
            "normal",
            "medium",
            "auto",
            "none",
            "1",
            "0",
            "-0.0",
            "1px",
            "-1PX",
            "1.5rem",
            "-.5em",
            "+2REM",
            "1e1Em",
            "rem",
            "-em",
            "1 rem",
            "1.rem",
            "1remx",
            "1ch",
            "1.5LH",
            "-2ch",
            "1e1lh",
            "ch",
            "1 ch",
            "1e39rem",
            "1e39ch",
            "1e39px",
            "NaNem",
            "infinitylh",
            "1%",
            "calc(1px + 2%)",
            "min(1em, 2px)",
            "light-dark(#000, #fff)",
            "color(display-p3 1 0 0)",
            "界ch",
            "é",
            "\u{a0}1em",
            "1lh\u{a0}",
            "1px\0",
            "1em\u{b}",
            "\u{b}1ch",
            // Not text styles, though they begin or end as one does.
            "-exact-",
            "-exact-nothing",
            "exact-body",
            "-exact-bodyem",
            "-exact-bodych",
            "-apple-system-nothing",
        ];
        // Every text style by its name and its alias: a keyword, which no
        // unit's last byte tells (LLP 1115 D3).
        let styles = crate::TEXT_STYLES
            .iter()
            .flat_map(|s| [format!("-exact-{}", s.name), s.alias.to_string()])
            .flat_map(|s| [s.to_ascii_uppercase(), s]);
        let texts: Vec<String> = texts.iter().map(|t| t.to_string()).chain(styles).collect();
        for id in StyleId::ALL {
            if matches!(
                id,
                StyleId::Translate
                    | StyleId::TranslatePercent
                    | StyleId::TranslateZ
                    | StyleId::PressTranslate
                    | StyleId::PressTranslatePercent
            ) {
                continue;
            }
            for value in [
                StyleValue::Auto,
                StyleValue::Number(12.0),
                StyleValue::Percent(50.0),
            ] {
                assert_eq!(prepare(id, &value), prior(id, &value), "{id:?} {value:?}");
            }
            for text in &texts {
                for (left, right) in [("", ""), (" ", " "), ("\t\n", "\u{c}\r ")] {
                    let text = format!("{left}{text}{right}");
                    let value = StyleValue::Text(text.as_str().into());
                    assert_eq!(prepare(id, &value), prior(id, &value), "{id:?} {text:?}");
                }
            }
        }
    }

    #[test]
    fn parses_css_numbers_with_either_unit() {
        assert_eq!(parse("1.5rem"), Some((Unit::Rem, 1.5)));
        assert_eq!(parse(" 0.875REM "), Some((Unit::Rem, 0.875)));
        assert_eq!(parse("2em"), Some((Unit::Em, 2.0)));
        assert_eq!(parse("-.5em"), Some((Unit::Em, -0.5)));
        assert_eq!(parse("1e1em"), Some((Unit::Em, 10.0)));
        for refused in ["rem", "em", "-em", "1 rem", "1px", "1", "1.rem", "1remx"] {
            assert_eq!(parse(refused), None, "{refused}");
        }
    }

    #[test]
    fn viewport_units_use_css_numbers_and_the_rows_length_domain() {
        for unit in crate::ViewportUnit::ALL {
            let text = format!(" +1e1{} ", unit.name().to_ascii_uppercase());
            assert_eq!(parse(&text), Some((Unit::Viewport(unit), 10.0)));
            for id in [StyleId::FontSize, StyleId::RowGap, StyleId::BorderWidthTop] {
                assert!(of(id, &StyleValue::Text(format!("-1{}", unit.name()).into())).is_err());
            }
            // A row that takes no length says so before it refuses a container unit
            let opacity = of(
                StyleId::Opacity,
                &StyleValue::Text(format!("5{}", unit.name()).into()),
            );
            assert!(
                matches!(opacity, Err(StyleValueError::WrongKind { expected, .. }) if expected.starts_with("no length")),
                "{unit:?}"
            );
            // A row that takes relative lengths takes every viewport and container unit
            let spacing = of(
                StyleId::LetterSpacing,
                &StyleValue::Text(format!("-1{}", unit.name()).into()),
            );
            assert!(spacing.is_ok(), "{unit:?}");
        }
        for text in [
            "vw",
            "1 vw",
            "1.vw",
            "1e39vh",
            "NaNvh",
            "infinityvw",
            "1vwh",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_text_style_is_a_font_size_read_from_the_ramp_at_the_root() {
        let title1 = text_style("-exact-title1").unwrap();
        assert_eq!(text_style(" -EXACT-Title1 "), Some(title1));
        assert_eq!(text_style("-apple-system-title1"), Some(title1));
        assert_eq!(
            text_style("title1"),
            None,
            "an Exact role is written -exact-"
        );
        assert_eq!(text_style("-exact-title9"), None);
        // LLP 1116.007 D3.2: round 9's builders hyphenated the number.
        for (written, name) in [
            ("-exact-title-1", "-exact-title1"),
            ("-exact-title-2", "-exact-title2"),
            ("-exact-title-3", "-exact-title3"),
            ("-exact-caption-1", "-exact-caption1"),
            (" -EXACT-Caption-2 ", "-exact-caption2"),
        ] {
            assert_eq!(text_style(written), text_style(name), "{written}");
            assert!(text_style(written).is_some(), "{written}");
        }
        for refused in [
            "-exact-title-4",
            "-exact-body-1",
            "-exact-title--1",
            "-exact--title1",
            "-exact-large-title-1",
            "-exact-title-12",
            "-exact-large-1itle",
            "-apple-system-title-1",
        ] {
            assert_eq!(text_style(refused), None, "{refused}");
        }
        assert_eq!(text_style("-exact-large-title"), Some(0));
        assert_eq!(parse("-exact-title1"), Some((Unit::TextStyle(title1), 1.0)));
        // iOS at the default Dynamic Type (17), the Mac (13), the web (16).
        assert_eq!(text_style_size(title1, 17.0), 28.0);
        assert_eq!(text_style_size(title1, 13.0), 22.0);
        assert_eq!(text_style_size(title1, 16.0), 27.0);
        // AX5's body is 53, its title1 58: Apple's ramp, not a ratio.
        assert_eq!(text_style_size(title1, 53.0), 58.0);
        assert_eq!(text_style_size(title1, 18.0), 29.0, "between 17 and 19");
        assert_eq!(
            text_style_size(title1, 106.0),
            116.0,
            "past the ramp, scaled"
        );
        assert_eq!(text_style_size(title1, 6.5), 11.0, "below it, scaled");
        let body = text_style("-exact-body").unwrap();
        for root in [12.0, 13.0, 17.0, 18.0, 33.0, 60.0] {
            assert_eq!(text_style_size(body, root), root, "body is the root size");
        }
        let mut s = StyleProps::default();
        s.set_dynamic(StyleId::FontSize, &StyleValue::Text("-exact-title1".into()))
            .unwrap();
        assert_eq!(s.font_size, 27.0, "provisionally at CSS's medium");
        assert_eq!(
            s.relative.get(StyleId::FontSize),
            Some((Unit::TextStyle(title1), 1.0))
        );
        for row in [StyleId::MarginTop, StyleId::LineHeight, StyleId::FontWeight] {
            assert!(
                s.set_dynamic(row, &StyleValue::Text("-exact-title1".into()))
                    .is_err(),
                "{row:?}"
            );
        }
    }

    #[test]
    fn a_patch_keeps_what_was_written_and_a_later_pixel_value_forgets_it() {
        let mut s = StyleProps::default();
        s.set_dynamic(StyleId::FontSize, &StyleValue::Text("1.5rem".into()))
            .unwrap();
        assert_eq!(s.font_size, 24.0);
        assert_eq!(s.relative.get(StyleId::FontSize), Some((Unit::Rem, 1.5)));
        s.set_dynamic(StyleId::FontSize, &StyleValue::Number(24.0))
            .unwrap();
        assert!(s.relative.is_empty());
        assert!(s
            .set_dynamic(StyleId::FontSize, &StyleValue::Text("-1em".into()))
            .is_err());
        assert!(s
            .set_dynamic(StyleId::Opacity, &StyleValue::Text("1em".into()))
            .is_err());
        assert!(s
            .set_dynamic(StyleId::MarginTop, &StyleValue::Text("-1em".into()))
            .is_ok());
    }

    #[test]
    fn a_px_text_on_a_pixel_row_is_its_number() {
        let mut s = StyleProps::default();
        s.set_dynamic(StyleId::FontSize, &StyleValue::Text("14px".into()))
            .unwrap();
        assert_eq!(s.font_size, 14.0);
        assert!(s.relative.is_empty());
        s.set_dynamic(StyleId::LetterSpacing, &StyleValue::Text(" -0.5PX ".into()))
            .unwrap();
        assert_eq!(s.letter_spacing, -0.5);
        // SVG's stroke lengths too; a stroke width is never negative.
        s.set_dynamic(StyleId::StrokeWidth, &StyleValue::Text("2px".into()))
            .unwrap();
        assert_eq!(s.stroke_width, 2.0);
        s.set_dynamic(StyleId::StrokeDashoffset, &StyleValue::Text("-3px".into()))
            .unwrap();
        assert_eq!(s.stroke_dashoffset, -3.0);
        assert!(s
            .set_dynamic(StyleId::StrokeWidth, &StyleValue::Text("-1px".into()))
            .is_err());
        // CSS refuses a negative font size; a unitless text and a non-pixel row stay refused.
        for (row, text) in [
            (StyleId::FontSize, "-2px"),
            (StyleId::FontSize, "14"),
            (StyleId::FontSize, "px"),
            (StyleId::Opacity, "1px"),
        ] {
            assert!(
                s.set_dynamic(row, &StyleValue::Text(text.into())).is_err(),
                "{row:?} {text}"
            );
        }
    }

    /// CSS 2.1 §17.6.1: `border-spacing` is a nonnegative length, in any of
    /// CSS's spellings; a row that takes only px says to write px.
    #[test]
    fn border_spacing_takes_every_length_and_a_px_row_names_px() {
        let mut s = StyleProps::default();
        for (text, px) in [("2px", 2.0), ("0.5rem", 8.0), ("1ch", 8.0), ("1lh", 16.0)] {
            s.set_dynamic(StyleId::BorderSpacing, &StyleValue::Text(text.into()))
                .unwrap();
            assert_eq!(s.rare.border_spacing, px, "{text}");
        }
        for text in ["-2px", "-1rem", "2%"] {
            assert!(
                s.set_dynamic(StyleId::BorderSpacing, &StyleValue::Text(text.into()))
                    .is_err(),
                "{text}"
            );
        }
        for (row, text) in [
            (StyleId::Perspective, "50rem"),
            (StyleId::StrokeWidth, "1em"),
            (StyleId::TextStrokeWidth, "1rem"),
            (StyleId::StrokeWidth, "1ch"),
        ] {
            let error = s
                .set_dynamic(row, &StyleValue::Text(text.into()))
                .unwrap_err();
            assert!(
                matches!(error, StyleValueError::WrongKind { expected, .. } if expected.starts_with("px: ")),
                "{row:?} {text}: {error:?}"
            );
        }
    }

    /// A row CSS gives no negative value refuses one however it is spelled,
    /// and clamps a math function's negative result to 0 (CSS Values 4
    /// §10.12): `font-size` (CSS Fonts 4 §2.5), `border-spacing` (CSS 2.1
    /// §17.6.1), `scroll-padding` (CSS Scroll Snap 1 §4.2), and SVG 2's
    /// `stroke-width` and `r`.
    #[test]
    fn a_row_with_no_negative_value_refuses_one_in_every_spelling() {
        let rows = [
            StyleId::FontSize,
            StyleId::StrokeWidth,
            StyleId::BorderSpacing,
            StyleId::ScrollPaddingTop,
            StyleId::R,
            StyleId::BorderRadiusTopLeft,
            StyleId::RowGap,
        ];
        for row in rows {
            let mut s = StyleProps::default();
            let mut spellings = vec![StyleValue::Number(-5.0), StyleValue::Text("-5px".into())];
            if admits_relative(row) {
                spellings
                    .extend(["-1rem", "-1em", "-1ch", "-1lh"].map(|t| StyleValue::Text(t.into())));
            }
            for value in spellings {
                assert!(s.set_dynamic(row, &value).is_err(), "{row:?} {value:?}");
            }
            if row.codec() == StyleCodec::Dimension {
                s.set_dynamic(row, &StyleValue::Text("calc(-5px)".into()))
                    .unwrap();
                assert_eq!(
                    s.get(row),
                    crate::RowValue::Dimension(crate::Dimension::Points(0.0)),
                    "{row:?}"
                );
            }
        }
        // A row with negative values takes one in every spelling.
        let mut s = StyleProps::default();
        for value in ["-1px", "-1rem", "-1ch"] {
            s.set_dynamic(StyleId::LetterSpacing, &StyleValue::Text(value.into()))
                .unwrap();
        }
        s.set_dynamic(StyleId::LetterSpacing, &StyleValue::Number(-1.0))
            .unwrap();
    }

    #[test]
    fn none_on_a_maximum_is_its_unbounded_auto() {
        let mut s = StyleProps::default();
        s.set_dynamic(StyleId::MaxHeight, &StyleValue::Text(" NONE ".into()))
            .unwrap();
        assert_eq!(s.max_height, crate::Dimension::Auto);
        s.set_dynamic(StyleId::MaxWidth, &StyleValue::Text("none".into()))
            .unwrap();
        assert_eq!(s.max_width, crate::Dimension::Auto);
        // Only a maximum: `none` is no width.
        assert!(s
            .set_dynamic(StyleId::Width, &StyleValue::Text("none".into()))
            .is_err());
    }

    /// Regression for expo/exact#1927: `line-height` accepts CSS length math
    /// (`calc()`, `min()`, `max()`, `clamp()`) over `px`, `rem`, and viewport/container
    /// units, clamps negative math results to `0px`, and refuses `%`, `em`,
    /// unitless-number math, `env()`, and `var()`.
    #[test]
    fn line_height_length_math_parses_resolves_clamps_and_refuses_invalid() {
        let mut s = StyleProps::default();
        s.set_dynamic(
            StyleId::LineHeight,
            &StyleValue::Text("calc(12px + 12px)".into()),
        )
        .unwrap();
        assert_eq!(s.line_height, crate::LineHeight::Length(24.0));
        assert!(
            s.relative.is_empty(),
            "constant px folds with no relative entry"
        );

        s.set_dynamic(
            StyleId::LineHeight,
            &StyleValue::Text("calc(-10px + 2px)".into()),
        )
        .unwrap();
        assert_eq!(s.line_height, crate::LineHeight::Length(0.0));

        s.set_dynamic(
            StyleId::LineHeight,
            &StyleValue::Text("clamp(20px, 4vw, 32px)".into()),
        )
        .unwrap();
        let spec = s
            .relative
            .get_spec(StyleId::LineHeight)
            .expect("retained Math")
            .clone();
        assert!(matches!(spec, LengthSpec::Math(_)));
        let env_narrow = crate::Env::default().with_viewport(crate::Offer {
            width: crate::AxisOffer::Definite(400.0),
            height: crate::AxisOffer::Definite(800.0),
        });
        let env_mid = crate::Env::default().with_viewport(crate::Offer {
            width: crate::AxisOffer::Definite(650.0),
            height: crate::AxisOffer::Definite(800.0),
        });
        let env_wide = crate::Env::default().with_viewport(crate::Offer {
            width: crate::AxisOffer::Definite(1200.0),
            height: crate::AxisOffer::Definite(800.0),
        });
        assert_eq!(
            spec.px(StyleId::LineHeight, MEDIUM, MEDIUM, 1.0, &env_narrow),
            20.0
        );
        assert_eq!(
            spec.px(StyleId::LineHeight, MEDIUM, MEDIUM, 1.0, &env_mid),
            26.0
        );
        assert_eq!(
            spec.px(StyleId::LineHeight, MEDIUM, MEDIUM, 1.0, &env_wide),
            32.0
        );
        assert!(spec.reads_viewport_change(&env_narrow, &env_wide));

        s.set_dynamic(
            StyleId::LineHeight,
            &StyleValue::Text("calc(1rem + 4px)".into()),
        )
        .unwrap();
        let rem_spec = s
            .relative
            .get_spec(StyleId::LineHeight)
            .expect("retained rem Math")
            .clone();
        assert_eq!(
            rem_spec.px(StyleId::LineHeight, 16.0, 16.0, 1.0, &crate::Env::default()),
            20.0
        );
        assert_eq!(
            rem_spec.px(StyleId::LineHeight, 24.0, 16.0, 1.0, &crate::Env::default()),
            28.0
        );

        // Negative computed result clamps to 0 at resolution time.
        s.set_dynamic(
            StyleId::LineHeight,
            &StyleValue::Text("calc(1rem - 40px)".into()),
        )
        .unwrap();
        let neg_spec = s
            .relative
            .get_spec(StyleId::LineHeight)
            .expect("retained Math")
            .clone();
        assert_eq!(
            neg_spec.px(StyleId::LineHeight, 16.0, 16.0, 1.0, &crate::Env::default()),
            0.0
        );
        assert_eq!(
            neg_spec.px(StyleId::LineHeight, 48.0, 16.0, 1.0, &crate::Env::default()),
            8.0
        );

        // Non-finite and huge finite viewport coefficients censor via calc::narrow without overflow.
        for huge in [
            "calc(infinity * 1vw)",
            "calc(10000000vw)",
            "calc(10000000vw + 0px)",
            "calc(1.7014118346046923e38vw)",
        ] {
            s.set_dynamic(StyleId::LineHeight, &StyleValue::Text(huge.into()))
                .unwrap();
            let huge_spec = s
                .relative
                .get_spec(StyleId::LineHeight)
                .expect(huge)
                .clone();
            assert_eq!(
                huge_spec.px(StyleId::LineHeight, 16.0, 16.0, 1.0, &crate::Env::default()),
                0.0,
                "unset viewport: {huge}"
            );
            assert_eq!(
                huge_spec.px(StyleId::LineHeight, 16.0, 16.0, 1.0, &env_narrow),
                crate::style::calc::LARGEST as f32,
                "positive viewport: {huge}"
            );
        }
        s.set_dynamic(
            StyleId::LineHeight,
            &StyleValue::Text("calc(-infinity * 1vw)".into()),
        )
        .unwrap();
        let neg_inf = s
            .relative
            .get_spec(StyleId::LineHeight)
            .expect("retained -infinite Math")
            .clone();
        assert_eq!(
            neg_inf.px(StyleId::LineHeight, 16.0, 16.0, 1.0, &crate::Env::default()),
            0.0
        );
        assert_eq!(
            neg_inf.px(StyleId::LineHeight, 16.0, 16.0, 1.0, &env_narrow),
            0.0
        );

        // Comments, CSS escapes, clamp(none, ...), and cell units canonicalize identically.
        for (text, expected) in [
            ("calc(1px/**/ + 1px)", 2.0),
            ("calc(1\\70 x + 1px)", 2.0),
            ("clamp(none, 24px, 32px)", 24.0),
            ("calc(1lh + 4px)", 20.0),
            ("calc(1ch + 4px)", 12.0),
        ] {
            s.set_dynamic(StyleId::LineHeight, &StyleValue::Text(text.into()))
                .unwrap();
            assert_eq!(s.line_height, crate::LineHeight::Length(expected), "{text}");
        }

        // Equal-pixel transitions between plain px and different Math expressions mark changed.
        let mut px20 = StyleProps::default();
        px20.set_dynamic(StyleId::LineHeight, &StyleValue::Text("20px".into()))
            .unwrap();
        let mut rem_a = StyleProps::default();
        rem_a
            .set_dynamic(
                StyleId::LineHeight,
                &StyleValue::Text("calc(1rem + 4px)".into()),
            )
            .unwrap();
        let mut rem_b = StyleProps::default();
        rem_b
            .set_dynamic(
                StyleId::LineHeight,
                &StyleValue::Text("calc(0.5rem + 12px)".into()),
            )
            .unwrap();
        assert!(px20.changed_mask(&rem_a).has(StyleId::LineHeight));
        assert!(rem_a.changed_mask(&px20).has(StyleId::LineHeight));
        assert!(rem_a.changed_mask(&rem_b).has(StyleId::LineHeight));
        assert!(!rem_a.changed_mask(&rem_a).has(StyleId::LineHeight));

        for invalid in [
            "calc(1 + 0.5)",
            "min(1.2, 1.5)",
            "clamp(1.1, 1.4, 1.8)",
            "calc(100% + 4px)",
            "calc(150%)",
            "calc(1.5em + 4px)",
            "calc(pi * 1em)",
            "clamp(none, 1em, none)",
            "calc(10px +)",
            "calc(10px + env(safe-area-inset-top))",
            "calc(10px + var(--x))",
            "calc(10px + 0)",
        ] {
            assert!(
                s.set_dynamic(StyleId::LineHeight, &StyleValue::Text(invalid.into()))
                    .is_err(),
                "expected refusal for {invalid}"
            );
        }
    }
}
