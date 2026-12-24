//! Transforms on SVG elements: pure affine and `TransformList` come from
//! `exact-svg-parse` (P11, LLP 1221.000 D2.1); `TransformOrigin` stays here
//! because it resolves `crate::style::Dimension`.

use crate::style::Dimension;
pub use exact_svg_parse::transform::{
    apply, invert, is_identity, mul, rotate, scale, translate, Affine, TransformFn, TransformList,
    IDENTITY,
};

/// CSS `transform-origin`: two positions (a third, `z`, must be zero).
/// Its CSS initial value is `50% 50%`; an SVG element without the row
/// takes the UA stylesheet's `0 0` ([`TransformOrigin::SVG`]).
#[derive(Debug, Clone, PartialEq)]
pub struct TransformOrigin {
    /// Horizontal: user units, or a percentage of the reference box.
    pub x: Dimension,
    /// Vertical.
    pub y: Dimension,
}

impl Default for TransformOrigin {
    fn default() -> Self {
        TransformOrigin {
            x: Dimension::Percent(50.0),
            y: Dimension::Percent(50.0),
        }
    }
}

impl TransformOrigin {
    /// The UA's origin for SVG elements.
    pub const SVG: TransformOrigin = TransformOrigin {
        x: Dimension::Points(0.0),
        y: Dimension::Points(0.0),
    };

    /// `left`/`center`/`right`, `top`/`center`/`bottom`, lengths and
    /// percentages; one value sets x (or y for `top`/`bottom`), the other
    /// centres. Keywords may come in either order.
    pub fn parse(css: &str) -> Option<TransformOrigin> {
        let mut words = [""; 3];
        let mut wlen = 0usize;
        for w in css.split_whitespace() {
            if wlen == words.len() {
                return None;
            }
            words[wlen] = w;
            wlen += 1;
        }
        let part = |w: &str| -> Option<(Dimension, Option<bool>)> {
            // (value, Some(true) = horizontal keyword, Some(false) = vertical)
            if w.eq_ignore_ascii_case("left") {
                Some((Dimension::Percent(0.0), Some(true)))
            } else if w.eq_ignore_ascii_case("right") {
                Some((Dimension::Percent(100.0), Some(true)))
            } else if w.eq_ignore_ascii_case("top") {
                Some((Dimension::Percent(0.0), Some(false)))
            } else if w.eq_ignore_ascii_case("bottom") {
                Some((Dimension::Percent(100.0), Some(false)))
            } else if w.eq_ignore_ascii_case("center") {
                Some((Dimension::Percent(50.0), None))
            } else {
                Some((super::length::Length::parse(w)?.dimension(), None))
            }
        };
        let center = Dimension::Percent(50.0);
        match &words[..wlen] {
            [a] => {
                let (v, axis) = part(a)?;
                Some(if axis == Some(false) {
                    TransformOrigin { x: center, y: v }
                } else {
                    TransformOrigin { x: v, y: center }
                })
            }
            [a, b] | [a, b, _] => {
                // Exact draws no depth, so the third length is a zero.
                if wlen == 3
                    && super::length::Length::parse(words[2])?.dimension() != Dimension::Points(0.0)
                {
                    return None;
                }
                let (va, aa) = part(a)?;
                let (vb, ab) = part(b)?;
                // Keywords may come in either order; a length is always x
                // then y (CSS Transforms 1 §6: `10px left` is no origin).
                let lengths = (aa.is_none() && !a.eq_ignore_ascii_case("center"))
                    || (ab.is_none() && !b.eq_ignore_ascii_case("center"));
                if lengths && (aa == Some(false) || ab == Some(true)) {
                    return None;
                }
                if aa == Some(false) || ab == Some(true) {
                    // `top left`: swapped keywords.
                    (aa != Some(true) && ab != Some(false))
                        .then_some(TransformOrigin { x: vb, y: va })
                } else {
                    Some(TransformOrigin { x: va, y: vb })
                }
            }
            _ => None,
        }
    }

    /// The value as CSS reads it.
    pub fn css(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::with_capacity(16);
        let write_dim = |d: &Dimension, out: &mut String| match *d {
            Dimension::Percent(p) => {
                let _ = write!(out, "{}%", exact_num::Shortest(p as f64));
            }
            Dimension::Points(v) => {
                let _ = write!(out, "{}px", exact_num::Shortest(v as f64));
            }
            _ => out.push_str("0px"),
        };
        write_dim(&self.x, &mut out);
        out.push(' ');
        write_dim(&self.y, &mut out);
        out
    }

    /// Whether both numbers are finite.
    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// The point in a `width` × `height` border box, from its top-left
    /// (a box's origin, LLP 1061 D6).
    pub fn resolve(&self, width: f32, height: f32) -> (f32, f32) {
        (
            resolve_length(self.x.clone(), width),
            resolve_length(self.y.clone(), height),
        )
    }

    /// Whether it is the centre, CSS's initial value for a box.
    pub fn centred(&self) -> bool {
        *self == Self::default()
    }

    /// The origin in user units, against a reference box `(x, y, w, h)`.
    pub fn point(&self, reference: (f32, f32, f32, f32)) -> (f32, f32) {
        (
            reference.0 + resolve_length(self.x.clone(), reference.2),
            reference.1 + resolve_length(self.y.clone(), reference.3),
        )
    }
}

fn resolve_length(d: Dimension, basis: f32) -> f32 {
    match d {
        Dimension::Points(v) => v,
        Dimension::Percent(p) => basis * p / 100.0,
        Dimension::Calc(p, v) => basis * p / 100.0 + v,
        _ => 0.0,
    }
}
