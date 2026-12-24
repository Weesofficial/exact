//! SVG 2 shapes: the paint and dash values, and the one geometry every host
//! paints.
//!
//! @ref LLP 1055 D1 (the subset), D2 (presentation properties as rows), D3
//! (geometry parsed once, in Rust)
//!
//! Every host is Rust at its boundary, so path data, points, basic shapes and
//! the `viewBox` transform are computed here and nowhere else: no host parses
//! SVG, and no two hosts can disagree about an arc.

use crate::gradient::ColorText;
use crate::style::{Color, ColorValue};
use std::fmt::Write as _;

pub mod filter;
pub mod length;
pub mod path;
pub mod shape;
pub mod transform;

pub use length::{Length, Viewport};
pub use path::{parse_d, parse_d_motion, parse_d_whole, parse_points, Path, Seg};
pub use shape::{circle, dash_scale, ellipse, geometry, view_box, view_box_transform, ViewBox};
pub use transform::{Affine, TransformList, TransformOrigin};

/// CSS needs a single URL token. The wire reader takes the fragment literally.
fn url_text(id: &str, mode: ColorText) -> String {
    let mut out = String::with_capacity(6 + id.len());
    write_url_text(&mut out, id, mode);
    out
}

fn write_url_text(out: &mut String, id: &str, mode: ColorText) {
    out.push_str("url(#");
    match mode {
        ColorText::Wire => out.push_str(id),
        ColorText::Css => {
            let mut chunk_start = 0;
            for (i, b) in id.bytes().enumerate() {
                let hex = match b {
                    b'\0'..=b' ' | b'\x7F' => true,
                    b'(' | b')' | b'"' | b'\'' | b'\\' => false,
                    _ => continue,
                };
                out.push_str(&id[chunk_start..i]);
                if hex {
                    let _ = write!(out, "\\{b:x} ");
                } else {
                    out.push('\\');
                    out.push(b as char);
                }
                chunk_start = i + 1;
            }
            out.push_str(&id[chunk_start..]);
        }
    }
    out.push(')');
}

/// SVG paint (`fill`, `stroke`, `stop-color`): `none`, `currentcolor`, a
/// colour, or a paint server `url(#id)` with an optional fallback (LLP
/// 1055.000 D3, D7). Only same-document references: an external URL is
/// refused.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Paint {
    /// No paint.
    #[default]
    None,
    /// The element's computed `color`.
    CurrentColor,
    /// A colour, fixed or `light-dark()`.
    Color(ColorValue),
    /// A paint server by id, and what paints when it does not resolve.
    Url(Box<str>, PaintFallback),
}

/// What a `url()` paint falls back to when its server is missing or of the
/// wrong type (SVG 2 §13.2): `none` unless the author gave one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaintFallback {
    /// None given: nothing paints.
    #[default]
    Default,
    /// `none`.
    None,
    /// `currentcolor`.
    CurrentColor,
    /// A colour.
    Color(ColorValue),
}

impl Paint {
    /// `stop-color`'s and `flood-color`'s initial value, SVG's own. `fill`'s
    /// was this too; unsaid it is `currentcolor` now (LLP 1115.000 D3.8).
    pub const BLACK: Paint = Paint::Color(ColorValue::Fixed(Color(0x0000_00ff)));
    /// `lighting-color`'s initial value.
    pub const WHITE: Paint = Paint::Color(ColorValue::Fixed(Color(0xffff_ffff)));

    /// CSS's grammar for the subset.
    pub fn parse(css: &str) -> Option<Paint> {
        let t = css.trim();
        if t.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("url(")) {
            let close = t.find(')')?;
            let inner = t[4..close].trim().trim_matches(|c| c == '"' || c == '\'');
            let id = inner.strip_prefix('#').filter(|id| !id.is_empty())?;
            let rest = t[close + 1..].trim();
            let fallback = if rest.is_empty() {
                PaintFallback::Default
            } else {
                match Self::parse_non_url(rest)? {
                    Paint::None => PaintFallback::None,
                    Paint::CurrentColor => PaintFallback::CurrentColor,
                    Paint::Color(c) => PaintFallback::Color(c),
                    Paint::Url(..) => unreachable!(),
                }
            };
            return Some(Paint::Url(id.into(), fallback));
        }
        Self::parse_non_url(t)
    }

    fn parse_non_url(t: &str) -> Option<Paint> {
        if t.eq_ignore_ascii_case("none") {
            return Some(Paint::None);
        }
        if t.eq_ignore_ascii_case("currentcolor") {
            return Some(Paint::CurrentColor);
        }
        if let Some(pair) = ColorValue::parse_light_dark(t) {
            return Some(Paint::Color(pair));
        }
        // Named colours other than `transparent` are refused, as on every
        // colour row (`Color::parse`).
        Color::parse(t).map(|c| Paint::Color(ColorValue::Fixed(c)))
    }

    /// The value as CSS reads it.
    pub fn css(&self) -> String {
        self.text(ColorText::Css)
    }

    /// The wire form: [`Self::css`], with every reference kept (LLP 1095 D1).
    pub fn wire(&self) -> String {
        self.text(ColorText::Wire)
    }

    fn text(&self, mode: ColorText) -> String {
        match self {
            Paint::None => "none".into(),
            Paint::CurrentColor => "currentcolor".into(),
            Paint::Color(c) => {
                let cap = if matches!(c, ColorValue::Fixed(_)) {
                    9
                } else {
                    36
                };
                let mut out = String::with_capacity(cap);
                crate::gradient::color_text(&mut out, *c, mode);
                out
            }
            Paint::Url(id, fallback) => {
                let extra = match fallback {
                    PaintFallback::Default => 0,
                    PaintFallback::None => 5,
                    PaintFallback::CurrentColor => 13,
                    PaintFallback::Color(ColorValue::Fixed(_)) => 10,
                    PaintFallback::Color(_) => 37,
                };
                let mut out = String::with_capacity(6 + id.len() + extra);
                write_url_text(&mut out, id, mode);
                match fallback {
                    PaintFallback::Default => {}
                    PaintFallback::None => out.push_str(" none"),
                    PaintFallback::CurrentColor => out.push_str(" currentcolor"),
                    PaintFallback::Color(c) => {
                        out.push(' ');
                        crate::gradient::color_text(&mut out, *c, mode);
                    }
                }
                out
            }
        }
    }

    /// The paint a `url()` falls back to, or `None` when nothing paints.
    pub fn fallback(&self) -> Option<Paint> {
        match self {
            Paint::Url(_, PaintFallback::CurrentColor) => Some(Paint::CurrentColor),
            Paint::Url(_, PaintFallback::Color(c)) => Some(Paint::Color(*c)),
            Paint::Url(..) => None,
            other => Some(other.clone()),
        }
    }

    /// The colour to paint under an appearance, with `currentcolor`
    /// resolved against `color`; `None` paints nothing.
    pub fn resolve(&self, color: ColorValue, dark: bool) -> Option<Color> {
        match self {
            Paint::None | Paint::Url(..) => None,
            Paint::CurrentColor => Some(color.resolve(dark)),
            Paint::Color(c) => Some(c.resolve(dark)),
        }
    }
}

/// SVG 2 `paint-order`: the order fill (0), stroke (1) and markers (2)
/// paint in; `normal` is `[0, 1, 2]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaintOrder(pub [u8; 3]);

impl Default for PaintOrder {
    fn default() -> Self {
        PaintOrder([0, 1, 2])
    }
}

impl PaintOrder {
    /// `normal`, or up to three distinct keywords; the rest follow in
    /// their normal order.
    pub fn parse(css: &str) -> Option<PaintOrder> {
        let t = css.trim();
        if t.eq_ignore_ascii_case("normal") {
            return Some(PaintOrder::default());
        }
        let mut order = [0u8; 3];
        let mut len = 0usize;
        let mut seen = 0u8;
        for w in t.split_whitespace() {
            let v = if w.eq_ignore_ascii_case("fill") {
                0
            } else if w.eq_ignore_ascii_case("stroke") {
                1
            } else if w.eq_ignore_ascii_case("markers") {
                2
            } else {
                return None;
            };
            let bit = 1u8 << v;
            if (seen & bit) != 0 {
                return None;
            }
            seen |= bit;
            order[len] = v;
            len += 1;
        }
        if len == 0 {
            return None;
        }
        for v in 0..3u8 {
            if (seen & (1u8 << v)) == 0 {
                order[len] = v;
                len += 1;
            }
        }
        Some(PaintOrder(order))
    }

    /// The value as CSS reads it.
    pub fn css(&self) -> String {
        if *self == PaintOrder::default() {
            return "normal".into();
        }
        const NAMES: [&str; 3] = ["fill", "stroke", "markers"];
        let mut out = String::with_capacity(20);
        out.push_str(NAMES[self.0[0] as usize]);
        out.push(' ');
        out.push_str(NAMES[self.0[1] as usize]);
        out.push(' ');
        out.push_str(NAMES[self.0[2] as usize]);
        out
    }
}

/// SVG `marker-start`, `marker-mid` and `marker-end`: `none`, or a
/// `marker` by `url(#id)` (LLP 1055.000 D9).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MarkerRef(pub Option<Box<str>>);

impl MarkerRef {
    /// `none` or `url(#id)`.
    pub fn parse(css: &str) -> Option<MarkerRef> {
        let t = css.trim();
        if t.eq_ignore_ascii_case("none") {
            return Some(MarkerRef(None));
        }
        let inner = t
            .get(..4)
            .filter(|p| p.eq_ignore_ascii_case("url("))
            .and_then(|_| t[4..].strip_suffix(')'))?;
        let id = inner.trim().trim_matches(|c| c == '"' || c == '\'');
        let id = id.strip_prefix('#').filter(|id| !id.is_empty())?;
        Some(MarkerRef(Some(id.into())))
    }

    /// The generated codec calls this method and reads the id back literally.
    pub fn css(&self) -> String {
        self.text(ColorText::Wire)
    }

    /// The escaped value for stylesheets and style inspection.
    pub fn browser_css(&self) -> String {
        self.text(ColorText::Css)
    }

    fn text(&self, mode: ColorText) -> String {
        match &self.0 {
            Some(id) => url_text(id, mode),
            None => "none".into(),
        }
    }

    /// The id it names.
    pub fn url(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

/// SVG `stroke-dasharray`: `none` (empty) or non-negative lengths in user
/// units. An odd list repeats to make it even, as SVG 2 §13.5.7 says; a
/// negative value makes the whole value invalid.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DashArray(pub Vec<f32>);

impl DashArray {
    /// Most entries a list may carry.
    pub const MAX: usize = 64;

    /// CSS's grammar: `none`, or numbers (optionally `px`) separated by
    /// commas and/or whitespace.
    pub fn parse(css: &str) -> Option<DashArray> {
        let t = css.trim();
        if t.eq_ignore_ascii_case("none") {
            return Some(DashArray::default());
        }
        let mut buf = [0.0f32; Self::MAX];
        let mut len = 0usize;
        for group in t.split(',') {
            let mut parts = group.split_ascii_whitespace().peekable();
            // A comma stands between two numbers.
            parts.peek()?;
            for part in parts {
                if len == Self::MAX {
                    return None;
                }
                let n = exact_motion::word::strip_unit(part, "px").unwrap_or(part);
                buf[len] = exact_num::css_f32(n).filter(|v| *v >= 0.0)?;
                len += 1;
            }
        }
        Some(DashArray(buf[..len].to_vec()))
    }

    /// The value as CSS reads it.
    pub fn css(&self) -> String {
        if self.0.is_empty() {
            return "none".into();
        }
        let mut out = String::with_capacity(self.0.len() * 6);
        for (i, &v) in self.0.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            let _ = write!(out, "{}", exact_num::Shortest(v as f64));
        }
        out
    }

    /// The pattern a painter draws: the list repeated to even length, each
    /// entry multiplied by `scale` (the path's length over `pathLength`).
    /// Empty for `none` or an authored pattern that sums to 0.
    pub fn pattern(&self, scale: f32) -> Vec<f32> {
        if self.0.iter().sum::<f32>() <= 0.0 {
            return Vec::new();
        }
        let len = self.0.len();
        let cap = if len % 2 == 1 { len * 2 } else { len };
        let mut out = Vec::with_capacity(cap);
        out.extend(self.0.iter().map(|v| v * scale));
        if len % 2 == 1 {
            out.extend_from_within(..);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dash_length_takes_px_in_any_case() {
        for text in ["5 2", "5px 2px", "5PX 2Px"] {
            let dash = DashArray::parse(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(dash.css(), "5 2", "{text}");
        }
        assert_eq!(DashArray::parse("5pt 2"), None);
    }

    #[test]
    fn dash_lengths_are_css_numbers_with_a_comma_only_between_two() {
        for text in ["4, 2", "4 , 2", "4,2"] {
            let dash = DashArray::parse(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(dash.css(), "4 2", "{text}");
        }
        for text in ["", ",", ", 4 2", "4 2,", "4,, 2", "4. 2", "4 2.px"] {
            assert_eq!(DashArray::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_paint_server_fragment_stays_one_css_url() {
        for id in ["paint", "soft shade", "a(b", "it's"] {
            let paint = Paint::parse(&format!("url(\"#{id}\") none")).unwrap();
            let css = paint.css();
            let mut input = cssparser::ParserInput::new(&css);
            let mut parser = cssparser::Parser::new(&mut input);
            let url = parser.expect_url().unwrap();
            assert_eq!(&*url, format!("#{id}"));
            parser.expect_ident_matching("none").unwrap();
            assert!(parser.is_exhausted());
            assert_eq!(paint.wire(), format!("url(#{id}) none"));
        }
    }

    #[test]
    fn paint_server_escapes_match_css_url_tokens() {
        use cssparser::{ToCss, Token};
        for byte in 0..=127u8 {
            let id = format!("é{}tail", char::from(byte));
            let expected = Token::UnquotedUrl(format!("#{id}").into()).to_css_string();
            assert_eq!(url_text(&id, ColorText::Css), expected);
        }
    }

    #[test]
    fn marker_css_escapes_the_id_only_for_the_browser() {
        use crate::wire::codec::{Reader, Writer};
        use crate::{StyleId, StyleProps, StyleValue};

        let mut style = StyleProps::default();
        style
            .set_dynamic(
                StyleId::MarkerEnd,
                &StyleValue::Text("url('#arrow head')".into()),
            )
            .unwrap();
        let mut bytes = Writer::new();
        style.encode_patch(&mut bytes);
        let decoded = StyleProps::decode_patch(&mut Reader::new(bytes.as_slice())).unwrap();
        assert_eq!(decoded.marker_end.url(), Some("arrow head"));
        let mut json = String::new();
        let row = StyleId::MarkerEnd;
        crate::row_json::row_json(row, decoded.get(row), &mut json);
        assert_eq!(json, r#""url(#arrow\\20 head)""#);
    }
}
