//! SVG lengths: user units, `px`, the absolute units, and percentages of
//! the nearest viewport.
//!
//! @ref LLP 1055.000 D4; SVG 2 §8.9 (units), CSS Values 4 §6.2 (absolute
//! lengths at 96 px per inch)

use crate::style::{Dimension, Env};
use crate::PropId;

/// Diagnostic for an unsupported computed SVG attribute length.
pub const ATTRIBUTE_LENGTH_DIAGNOSTIC: &str = "runtime-svg-length";

/// The grammar of an SVG length attribute that has no CSS geometry row.
#[derive(Debug, Clone, Copy)]
pub struct AttributeLength {
    /// Text positioning attributes admit a list of lengths.
    pub list: bool,
    /// Marker reference points also admit these SVG keywords.
    pub keywords: &'static [&'static str],
}

impl AttributeLength {
    /// Attribute-only lengths covered by LLP 1055.000 D4 and D11.
    /// CSS geometry, filter primitives, `offset` and `orient` have other grammars.
    pub fn of(prop: PropId) -> Option<Self> {
        let (list, keywords) = prop.svg_attribute_length_spec()?;
        Some(Self { list, keywords })
    }

    /// Whether the whole computed value uses the admitted length grammar.
    pub fn accepts(self, text: &str) -> bool {
        if self.keywords.contains(&text.trim()) {
            return true;
        }
        if !self.list {
            return Length::parse(text).is_some();
        }
        let mut words = text
            .split(|c: char| c == ',' || c.is_ascii_whitespace())
            .filter(|w| !w.is_empty())
            .peekable();
        words.peek().is_some() && words.all(|w| Length::parse(w).is_some())
    }
}

/// A length as authored: a number of user units, or a percentage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    /// User units (`px` and the absolute units already converted).
    Units(f32),
    /// A percentage, 0–100, of the axis the property measures.
    Percent(f32),
}

impl Length {
    /// Zero user units.
    pub const ZERO: Length = Length::Units(0.0);

    /// Absolute unit spellings and their scales in user units. The empty
    /// spelling is unitless; percentages are parsed separately.
    pub const ABSOLUTE_UNITS: &'static [(&'static str, f32)] = &[
        ("", 1.0),
        ("px", 1.0),
        ("in", 96.0),
        ("cm", 96.0 / 2.54),
        ("mm", 96.0 / 25.4),
        ("pt", 96.0 / 72.0),
        ("pc", 16.0),
    ];

    /// A number with an optional unit: none or `px` (user units), `in`,
    /// `cm`, `mm`, `pt`, `pc`, or `%`. `None` for anything else (`em`,
    /// `ex`, the viewport units are refused until a consumer needs them).
    pub fn parse(text: &str) -> Option<Length> {
        let t = text.trim();
        if let Some(n) = t.strip_suffix('%') {
            return number(n).map(Length::Percent);
        }
        let split = t
            .find(|c: char| c.is_ascii_alphabetic() && c != 'e' && c != 'E')
            .unwrap_or(t.len());
        // An exponent's `e` is part of the number; a unit starting with `e`
        // (`em`, `ex`) is not admitted, so `e` is only ever an exponent.
        let (n, unit) = t.split_at(split);
        let (_, scale) = Self::ABSOLUTE_UNITS
            .iter()
            .find(|(name, _)| unit.eq_ignore_ascii_case(name))?;
        number(n).map(|v| Length::Units(v * scale))
    }

    /// The length in user units against `basis`, the percentage basis.
    pub fn resolve(self, basis: f32) -> f32 {
        match self {
            Length::Units(v) => v,
            Length::Percent(p) => basis * p / 100.0,
        }
    }

    /// As a kernel dimension (percent kept as authored, 0–100).
    pub fn dimension(self) -> Dimension {
        match self {
            Length::Units(v) => Dimension::Points(v),
            Length::Percent(p) => Dimension::Percent(p),
        }
    }
}

/// The number before a unit or `%`, which follows it with no space between
/// (CSS Values 4 §6, dimensions and percentages). [`Length::parse`] trims the
/// whole text first.
fn number(t: &str) -> Option<f32> {
    exact_num::css_f32(t)
}

/// The nearest SVG viewport's size in user units (SVG 2 §8.9): its view
/// box's size when it has one, else its own width and height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport<'a> {
    /// The window environment for CSS lengths, independent of the SVG view box.
    pub env: &'a Env,
    /// Width in user units.
    pub width: f32,
    /// Height in user units.
    pub height: f32,
}

impl Viewport<'_> {
    /// The basis of a percentage that is neither horizontal nor vertical
    /// (`r`, `stroke-width`): the normalized diagonal √((w²+h²)/2).
    pub fn diagonal(&self) -> f32 {
        ((self.width * self.width + self.height * self.height) / 2.0).sqrt()
    }

    /// A dimension row on the horizontal axis (`x`, `cx`, `width`, `rx`).
    pub fn x(&self, d: Dimension) -> f32 {
        self.resolve(d, self.width).unwrap_or(0.0)
    }

    /// A dimension row on the vertical axis (`y`, `cy`, `height`, `ry`).
    pub fn y(&self, d: Dimension) -> f32 {
        self.resolve(d, self.height).unwrap_or(0.0)
    }

    /// A dimension row on the diagonal (`r`).
    pub fn d(&self, d: Dimension) -> f32 {
        self.resolve(d, self.diagonal()).unwrap_or(0.0)
    }

    /// A coordinate, or its default fraction, in user or object bounding box units.
    #[doc(hidden)]
    pub fn coord(&self, d: Option<Dimension>, default: f32, basis: f32) -> f32 {
        d.and_then(|d| self.resolve(d, basis))
            .unwrap_or(default * basis)
    }

    /// A CSS length in user units, with percentages against the SVG basis.
    /// `None` preserves `auto`, including an undefined environment length,
    /// so the reader can apply the property's initial value.
    pub fn resolve(&self, d: Dimension, basis: f32) -> Option<f32> {
        match d.resolve(self.env) {
            Dimension::Auto => None,
            d => Some(d.at_basis(self.env, basis)),
        }
    }
}

/// A length prop's text (`x1`, `y1`, …) against `basis`, `0` when absent or
/// invalid (SVG 2: an invalid length is an error, and Chrome renders it as
/// the initial value, 0).
pub fn prop(text: Option<&str>, basis: f32) -> f32 {
    text.and_then(Length::parse)
        .map_or(0.0, |l| l.resolve(basis))
}

#[cfg(test)]
mod tests {
    use super::Length;

    /// A unit or `%` follows its number with no space (CSS Values 4 §6), as
    /// a browser reads an SVG length: `x1="3 px"` is no length there, so it
    /// is refused rather than drawn at 3 on a native host and at 0 on the web.
    #[test]
    fn a_unit_follows_its_number_with_no_space() {
        for (text, want) in [
            ("3px", Length::Units(3.0)),
            (" 3px ", Length::Units(3.0)),
            ("3", Length::Units(3.0)),
            ("50%", Length::Percent(50.0)),
            ("1in", Length::Units(96.0)),
            ("1e1px", Length::Units(10.0)),
        ] {
            assert_eq!(Length::parse(text), Some(want), "{text}");
        }
        for unit in ["px", "in", "cm", "mm", "pt", "pc", "%"] {
            for space in [" ", "\t", "\n"] {
                let text = format!("3{space}{unit}");
                assert_eq!(Length::parse(&text), None, "{text:?}");
            }
        }
    }

    #[test]
    fn a_decimal_point_needs_a_digit_after_it() {
        for text in ["3.", "3.px", "50.%", "1.e1px"] {
            assert_eq!(Length::parse(text), None, "{text}");
        }
    }
}
