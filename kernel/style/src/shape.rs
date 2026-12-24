//! @ref LLP 1043.000 §3 D1 — the restricted CSS Shapes value vocabulary.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt::Write as _;

/// A CSS `<length-percentage>` in a `shape-outside` value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeLength {
    /// Length in CSS pixels.
    Px(f32),
    /// Percentage of the reference extent.
    Percent(f32),
}

impl ShapeLength {
    fn parse(s: &str) -> Option<Self> {
        let (s, percent) = s.strip_suffix('%').map_or((s, false), |n| (n, true));
        let s = if percent {
            s
        } else if s.len() >= 2 && s.as_bytes()[s.len() - 2..].eq_ignore_ascii_case(b"px") {
            &s[..s.len() - 2]
        } else {
            s
        };
        let n = exact_num::css_f32(s)?;
        Some(if percent {
            Self::Percent(n)
        } else {
            Self::Px(n)
        })
    }

    fn value(self) -> f32 {
        match self {
            Self::Px(n) | Self::Percent(n) => n,
        }
    }

    fn write_css(self, out: &mut String) {
        match self {
            Self::Px(n) => {
                let _ = write!(out, "{}px", exact_num::Shortest32(n));
            }
            Self::Percent(n) => {
                let _ = write!(out, "{}%", exact_num::Shortest32(n));
            }
        }
    }
}

/// A CSS `<shape-radius>` in `circle()` or `ellipse()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeRadius {
    /// Non-negative `<length-percentage>`.
    Length(ShapeLength),
    /// `closest-side`.
    Closest,
    /// `farthest-side`.
    Farthest,
}

impl ShapeRadius {
    fn parse(s: &str) -> Option<Self> {
        if s.eq_ignore_ascii_case("closest-side") {
            Some(Self::Closest)
        } else if s.eq_ignore_ascii_case("farthest-side") {
            Some(Self::Farthest)
        } else {
            ShapeLength::parse(s)
                .filter(|n| n.value() >= 0.0)
                .map(Self::Length)
        }
    }

    fn write_css(self, out: &mut String) {
        match self {
            Self::Length(n) => n.write_css(out),
            Self::Closest => out.push_str("closest-side"),
            Self::Farthest => out.push_str("farthest-side"),
        }
    }
}

/// The parsed basic shape stored inside [`ShapeOutside`].
#[derive(Clone, Debug, PartialEq, Default)]
pub enum BasicShape {
    /// `none` — uses the exclusion's entire reference box.
    #[default]
    None,
    /// `circle(<radius> at <x> <y>)`.
    Circle {
        /// Circle radius.
        radius: ShapeRadius,
        /// Center `[x, y]`.
        position: [ShapeLength; 2],
    },
    /// `ellipse(<rx> <ry> at <x> <y>)`.
    Ellipse {
        /// Radii `[rx, ry]`.
        radii: [ShapeRadius; 2],
        /// Center `[x, y]`.
        position: [ShapeLength; 2],
    },
    /// `inset(<top> <right> <bottom> <left> round <radius>)`.
    Inset {
        /// `[top, right, bottom, left]`.
        edges: [ShapeLength; 4],
        /// Uniform corner radius.
        radius: ShapeLength,
    },
    /// `polygon([nonzero | evenodd,] <x> <y>, ...)`.
    Polygon {
        /// Up to 64 `(x, y)` vertices.
        points: Arc<[(ShapeLength, ShapeLength)]>,
        /// `true` for `evenodd`, `false` for `nonzero`.
        evenodd: bool,
    },
}

/// A validated `shape-outside` value; default is `none` (the exclusion's box).
///
/// Accepts circle, ellipse, inset with one round radius, and up to 64 polygon
/// vertices. Polygon fill rules and disjoint band intervals are preserved.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ShapeOutside(BasicShape);

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CssShape {
    pub(crate) geometry: BasicShape,
    position_written: bool,
}

impl CssShape {
    /// Parse the supported CSS subset; unsupported syntax and nonfinite numbers fail.
    pub(crate) fn parse(input: &str) -> Option<Self> {
        let input = input.trim();
        if input.eq_ignore_ascii_case("none") {
            return Some(Self::default());
        }
        let (name, body) = input.split_once('(')?;
        let body = body.strip_suffix(')')?;
        if body.contains(['(', ')']) {
            return None;
        }
        if name.eq_ignore_ascii_case("polygon") {
            let mut points = Vec::new();
            let mut evenodd = false;
            for (i, part) in body.split(',').enumerate() {
                let part = part.trim();
                if i == 0
                    && (part.eq_ignore_ascii_case("nonzero")
                        || part.eq_ignore_ascii_case("evenodd"))
                {
                    evenodd = part.eq_ignore_ascii_case("evenodd");
                    continue;
                }
                let mut xy = part.split_ascii_whitespace();
                let x = ShapeLength::parse(xy.next()?)?;
                let y = ShapeLength::parse(xy.next()?)?;
                if xy.next().is_some() || points.len() == 64 {
                    return None;
                }
                points.push((x, y));
            }
            if points.is_empty() {
                return None;
            }
            return Some(Self {
                geometry: BasicShape::Polygon {
                    points: points.into(),
                    evenodd,
                },
                position_written: false,
            });
        }
        let mut tok_buf = [""; 8];
        let mut ntok = 0usize;
        for t in body.split_ascii_whitespace() {
            if ntok == tok_buf.len() {
                return None;
            }
            tok_buf[ntok] = t;
            ntok += 1;
        }
        let tokens = &tok_buf[..ntok];
        let is_circle = name.eq_ignore_ascii_case("circle");
        if is_circle || name.eq_ignore_ascii_case("ellipse") {
            let at = tokens
                .iter()
                .position(|t| t.eq_ignore_ascii_case("at"))
                .unwrap_or(tokens.len());
            let position = if at == tokens.len() {
                center()
            } else {
                match &tokens[at + 1..] {
                    [c] if c.eq_ignore_ascii_case("center") => center(),
                    [x, y] => [ShapeLength::parse(x)?, ShapeLength::parse(y)?],
                    _ => return None,
                }
            };
            let radii = &tokens[..at];
            let geometry = if is_circle {
                let radius = match radii {
                    [] => ShapeRadius::Closest,
                    [r] => ShapeRadius::parse(r)?,
                    _ => return None,
                };
                BasicShape::Circle { radius, position }
            } else {
                let radii = match radii {
                    [] => [ShapeRadius::Closest; 2],
                    [x, y] => [ShapeRadius::parse(x)?, ShapeRadius::parse(y)?],
                    _ => return None,
                };
                BasicShape::Ellipse { radii, position }
            };
            return Some(Self {
                geometry,
                position_written: at < tokens.len(),
            });
        }
        if name.eq_ignore_ascii_case("inset") {
            let round = tokens
                .iter()
                .position(|t| t.eq_ignore_ascii_case("round"))
                .unwrap_or(tokens.len());
            let radius = if round == tokens.len() {
                ShapeLength::Px(0.0)
            } else {
                match &tokens[round + 1..] {
                    [r] => ShapeLength::parse(r).filter(|r| r.value() >= 0.0)?,
                    _ => return None,
                }
            };
            let edge_toks = &tokens[..round];
            if edge_toks.is_empty() || edge_toks.len() > 4 {
                return None;
            }
            let mut parsed = [ShapeLength::Px(0.0); 4];
            for (slot, tok) in parsed.iter_mut().zip(edge_toks) {
                *slot = ShapeLength::parse(tok)?;
            }
            let edges = match edge_toks.len() {
                1 => [parsed[0]; 4],
                2 => [parsed[0], parsed[1], parsed[0], parsed[1]],
                3 => [parsed[0], parsed[1], parsed[2], parsed[1]],
                4 => parsed,
                _ => return None,
            };
            return Some(Self {
                geometry: BasicShape::Inset { edges, radius },
                position_written: false,
            });
        }
        None
    }

    pub(crate) fn css(&self) -> String {
        self.geometry.css(self.position_written)
    }
}

impl BasicShape {
    /// Serialize a canonical value that parses back to this exact value.
    fn css(&self, write_position: bool) -> String {
        let write_pos = |out: &mut String, [x, y]: &[ShapeLength; 2]| {
            if write_position {
                out.push_str(" at ");
                x.write_css(out);
                out.push(' ');
                y.write_css(out);
            }
        };
        match self {
            BasicShape::None => String::from("none"),
            BasicShape::Circle { radius, position } => {
                let mut out = String::with_capacity(32);
                out.push_str("circle(");
                radius.write_css(&mut out);
                write_pos(&mut out, position);
                out.push(')');
                out
            }
            BasicShape::Ellipse { radii, position } => {
                let mut out = String::with_capacity(40);
                out.push_str("ellipse(");
                radii[0].write_css(&mut out);
                out.push(' ');
                radii[1].write_css(&mut out);
                write_pos(&mut out, position);
                out.push(')');
                out
            }
            BasicShape::Inset { edges, radius } => {
                let mut out = String::with_capacity(48);
                out.push_str("inset(");
                edges[0].write_css(&mut out);
                for edge in &edges[1..] {
                    out.push(' ');
                    edge.write_css(&mut out);
                }
                out.push_str(" round ");
                radius.write_css(&mut out);
                out.push(')');
                out
            }
            BasicShape::Polygon { points, evenodd } => {
                let mut text = String::with_capacity(18 + points.len() * 12);
                text.push_str(if *evenodd {
                    "polygon(evenodd, "
                } else {
                    "polygon("
                });
                for (i, &(x, y)) in points.iter().enumerate() {
                    if i > 0 {
                        text.push_str(", ");
                    }
                    x.write_css(&mut text);
                    text.push(' ');
                    y.write_css(&mut text);
                }
                text.push(')');
                text
            }
        }
    }
}

impl ShapeOutside {
    /// Parse the supported CSS basic shape.
    pub fn parse(input: &str) -> Option<Self> {
        CssShape::parse(input).map(|parsed| Self(parsed.geometry))
    }

    /// Serialize the shape in CSS pixels and percentages.
    pub fn css(&self) -> String {
        self.0.css(true)
    }

    /// Whether this value uses the entire reference box.
    pub fn is_none(&self) -> bool {
        matches!(self.0, BasicShape::None)
    }

    /// Inspect the parsed basic shape for geometry resolution.
    pub fn shape(&self) -> &BasicShape {
        &self.0
    }
}

fn center() -> [ShapeLength; 2] {
    [ShapeLength::Percent(50.0); 2]
}

#[cfg(test)]
mod tests {
    use super::ShapeOutside;

    #[test]
    fn accepted_forms_round_trip() {
        for css in [
            "none",
            "NONE",
            "circle()",
            "circle(at center)",
            "circle(2)",
            "circle(2px)",
            "circle(20%)",
            "circle(closest-side)",
            "circle(farthest-side at 30% -5px)",
            "circle(.2e2 at center)",
            "ellipse()",
            "ellipse(at center)",
            "ellipse(10px 20%)",
            "ellipse(closest-side farthest-side at 10 30%)",
            "inset(1)",
            "inset(1 2)",
            "inset(1 2 3)",
            "inset(1 2 3 4 round 5%)",
            "inset(-2% round 3px)",
            "polygon(0 0)",
            "polygon(0 0, 1 1)",
            "polygon(0 0, 100% 0, 50% 100%)",
            "polygon(evenodd, 0 0, 100% 0, 50% 100%)",
            "polygon(nonzero, 0 0, 1px 0, 0 1px)",
        ] {
            let value = ShapeOutside::parse(css).unwrap_or_else(|| panic!("{css}"));
            assert_eq!(ShapeOutside::parse(&value.css()), Some(value), "{css}");
        }
        assert!(ShapeOutside::default().is_none());
        assert!(!ShapeOutside::parse("circle()").unwrap().is_none());
        let points = (0..64)
            .map(|i| format!("{i} {i}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(ShapeOutside::parse(&format!("polygon({points})")).is_some());
        assert!(ShapeOutside::parse(&format!("polygon({points}, 65 65)")).is_none());
    }

    #[test]
    fn polygons_write_their_points_comma_separated() {
        for (text, css) in [
            (
                "polygon(0% 0%, 100% 50%, 0% 100%)",
                "polygon(0% 0%, 100% 50%, 0% 100%)",
            ),
            (
                "polygon(evenodd, 0px 0px, 10px 0px, 5px 8px)",
                "polygon(evenodd, 0px 0px, 10px 0px, 5px 8px)",
            ),
        ] {
            let shape = ShapeOutside::parse(text).unwrap();
            assert_eq!(shape.css(), css);
            assert_eq!(ShapeOutside::parse(&shape.css()), Some(shape));
        }
    }

    #[test]
    fn rejected_vocabulary_and_malformed_values() {
        for css in [
            "",
            "inset(1.px)",
            "circle(50.%)",
            "auto",
            "none none",
            "none()",
            "path('M 0 0')",
            "url(x)",
            "border-box",
            "circle() border-box",
            "circle (1)",
            "circle(1em)",
            "circle(-1)",
            "circle(NaN)",
            "circle(inf)",
            "circle(1e40)",
            "circle(at left)",
            "circle(at left top)",
            "circle(at 1)",
            "circle(1 2)",
            "circle(1 at center center)",
            "circle(1 at 1 2 3)",
            "circle(calc(1px))",
            "ellipse(1)",
            "ellipse(1 -2)",
            "ellipse(1 2 3)",
            "inset()",
            "inset(1 2 3 4 5)",
            "inset(1 round)",
            "inset(1 round -2)",
            "inset(1 round 2 3)",
            "inset(1 round 2 / 3)",
            "inset(1 / 2)",
            "polygon()",
            "polygon(evenodd)",
            "polygon(0, 1)",
            "polygon(0 0,)",
            "polygon(0 0 1 1)",
            "polygon(winding, 0 0)",
            "circle(1))",
            "circle(1) junk",
            "circle(1%px)",
        ] {
            assert!(ShapeOutside::parse(css).is_none(), "accepted {css}");
        }
    }
}
