//! Transforms on SVG elements: the `transform` list (CSS's grammar and
//! SVG's attribute grammar), `transform-origin`, and 2-D affine arithmetic.
//!
//! @ref LLP 1055.000 D5; CSS Transforms 1 §7 (functions), §6 (the
//! transform-origin sandwich), CSS Transforms 2 §6.1 (the individual
//! properties first); SVG 2 §8.5 (the attribute grammar: unitless numbers,
//! commas, `rotate(a cx cy)`)

use std::fmt::Write as _;

/// An affine `[a, b, c, d, e, f]`: x' = a·x + c·y + e, y' = b·x + d·y + f,
/// as SVG's `matrix()` and Core Graphics' `CGAffineTransform` write it.
pub type Affine = [f32; 6];

/// The identity.
pub const IDENTITY: Affine = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `a · b`: apply `b`, then `a`.
pub fn mul(a: Affine, b: Affine) -> Affine {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

/// Return the inverse when nonsingular and representable.
pub fn invert(m: Affine) -> Option<Affine> {
    let m = m.map(f64::from);
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-12 || !det.is_finite() {
        return None;
    }
    let i = 1.0 / det;
    let inverse = [
        m[3] * i,
        -m[1] * i,
        -m[2] * i,
        m[0] * i,
        (m[2] * m[5] - m[3] * m[4]) * i,
        (m[1] * m[4] - m[0] * m[5]) * i,
    ]
    .map(|v| v as f32);
    inverse.iter().all(|n| n.is_finite()).then_some(inverse)
}

/// A point through `m`.
pub fn apply(m: Affine, (x, y): (f32, f32)) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// A translation.
pub fn translate(x: f32, y: f32) -> Affine {
    [1.0, 0.0, 0.0, 1.0, x, y]
}

/// A scale.
pub fn scale(x: f32, y: f32) -> Affine {
    [x, 0.0, 0.0, y, 0.0, 0.0]
}

/// A rotation by `deg` degrees, clockwise in SVG's y-down space.
pub fn rotate(deg: f32) -> Affine {
    let (s, c) = (deg as f64).to_radians().sin_cos();
    [c as f32, s as f32, -s as f32, c as f32, 0.0, 0.0]
}

/// Whether `m` is the identity.
pub fn is_identity(m: Affine) -> bool {
    m == IDENTITY
}

/// One transform function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransformFn {
    /// `matrix(a, b, c, d, e, f)`.
    Matrix(Affine),
    /// `translate(x, y)`, `translateX`, `translateY`.
    Translate(f32, f32),
    /// `scale(x, y)`, `scaleX`, `scaleY`.
    Scale(f32, f32),
    /// `rotate(a)` in degrees, or SVG's `rotate(a cx cy)`.
    Rotate(f32, f32, f32),
    /// `skew(ax, ay)`, in degrees.
    Skew(f32, f32),
    /// `skewX(a)`. CSS interpolates it with another `skewX()` only.
    SkewX(f32),
    /// `skewY(a)`.
    SkewY(f32),
}

impl TransformFn {
    /// The function's matrix.
    pub fn matrix(&self) -> Affine {
        match *self {
            TransformFn::Matrix(m) => m,
            TransformFn::Translate(x, y) => translate(x, y),
            TransformFn::Scale(x, y) => scale(x, y),
            TransformFn::Rotate(a, cx, cy) => {
                mul(translate(cx, cy), mul(rotate(a), translate(-cx, -cy)))
            }
            TransformFn::Skew(ax, ay) => {
                let t = |d: f32| (d as f64).to_radians().tan() as f32;
                [1.0, t(ay), t(ax), 1.0, 0.0, 0.0]
            }
            TransformFn::SkewX(a) => TransformFn::Skew(a, 0.0).matrix(),
            TransformFn::SkewY(a) => TransformFn::Skew(0.0, a).matrix(),
        }
    }

    /// The function that `none` stands for beside this one.
    fn neutral(self) -> Self {
        match self {
            TransformFn::Matrix(_) => TransformFn::Matrix(IDENTITY),
            TransformFn::Translate(..) => TransformFn::Translate(0.0, 0.0),
            TransformFn::Scale(..) => TransformFn::Scale(1.0, 1.0),
            TransformFn::Rotate(_, x, y) => TransformFn::Rotate(0.0, x, y),
            TransformFn::Skew(..) => TransformFn::Skew(0.0, 0.0),
            TransformFn::SkewX(_) => TransformFn::SkewX(0.0),
            TransformFn::SkewY(_) => TransformFn::SkewY(0.0),
        }
    }

    /// `t` of the way to `to`, which is the same function.
    fn between(self, to: Self, t: f32) -> Self {
        use TransformFn::*;
        let mix = |a: f32, b: f32| a + (b - a) * t;
        match (self, to) {
            (Matrix(a), Matrix(b)) => Matrix(mix_matrices(a, b, t)),
            (Translate(x, y), Translate(u, v)) => Translate(mix(x, u), mix(y, v)),
            (Scale(x, y), Scale(u, v)) => Scale(mix(x, u), mix(y, v)),
            (Rotate(a, x, y), Rotate(b, u, v)) => Rotate(mix(a, b), mix(x, u), mix(y, v)),
            (Skew(x, y), Skew(u, v)) => Skew(mix(x, u), mix(y, v)),
            (SkewX(a), SkewX(b)) => SkewX(mix(a, b)),
            (SkewY(a), SkewY(b)) => SkewY(mix(a, b)),
            _ => Matrix(mix_matrices(self.matrix(), to.matrix(), t)),
        }
    }
}

/// A matrix as a translation, a rotation, a skew and a scale, which CSS
/// interpolates apart (CSS Transforms 1, "Interpolation of 2D matrices").
/// A matrix with no inverse has no such parts, so it holds until halfway.
fn mix_matrices(a: Affine, b: Affine, t: f32) -> Affine {
    use std::f64::consts::{PI, TAU};
    let parts = |m: Affine| {
        let [a, b, c, d, e, f] = m.map(f64::from);
        let det = a * d - b * c;
        // A mirrored matrix flips the axis whose diagonal entry is smaller.
        let sx = a.hypot(b) * if det < 0.0 && a < d { -1.0 } else { 1.0 };
        let angle = (b / sx).atan2(a / sx);
        (det != 0.0).then(|| [e, f, angle, (a * c + b * d) / det, sx, det / sx])
    };
    let (Some(from), Some(to)) = (parts(a), parts(b)) else {
        return if t < 0.5 { a } else { b };
    };
    let mut way: [f64; 6] = std::array::from_fn(|i| to[i] - from[i]);
    // The rotation takes the shorter way round.
    way[2] = (way[2] + PI).rem_euclid(TAU) - PI;
    let [x, y, angle, skew, sx, sy] = std::array::from_fn(|i| from[i] + way[i] * f64::from(t));
    let (sin, cos) = angle.sin_cos();
    [
        cos * sx,
        sin * sx,
        (cos * skew - sin) * sy,
        (sin * skew + cos) * sy,
        x,
        y,
    ]
    .map(|n| n as f32)
}

/// CSS `transform` (`none` is empty).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TransformList(pub Vec<TransformFn>);

impl TransformList {
    /// Most functions a list may carry.
    pub const MAX: usize = 32;

    /// CSS's grammar (`rotate(45deg) translate(10px, 5px)`) or SVG's
    /// attribute grammar (`rotate(45 10 10), translate(10 5)`): numbers
    /// with or without units, separated by commas and/or whitespace, or by
    /// the next number's sign or point (`translate(10-5)`);
    /// functions separated by whitespace and/or commas. Translations take
    /// user units or `px`; angles `deg` (or unitless), `rad`, `grad`,
    /// `turn`. Percentages in `translate` are refused.
    pub fn parse(css: &str) -> Option<TransformList> {
        let t = css.trim();
        if t.eq_ignore_ascii_case("none") || t.is_empty() {
            return Some(TransformList::default());
        }
        let count = t.bytes().filter(|&b| b == b'(').count();
        if count > Self::MAX {
            return None;
        }
        let mut out = Vec::new();
        let mut rest = t;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
            if rest.is_empty() {
                break;
            }
            let open = rest.find('(')?;
            let name = rest[..open].trim();
            let close = rest[open..].find(')')? + open;
            let mut args = [None; 6];
            let mut slots = args.iter_mut();
            for group in rest[open + 1..close].split(',') {
                let mut words = group.split_ascii_whitespace().flat_map(joined_numbers);
                *slots.next()? = Some(words.next()?);
                for word in words {
                    *slots.next()? = Some(word);
                }
            }
            let f = function(name, args)?;
            if out.is_empty() {
                out.reserve_exact(count);
            }
            out.push(f);
            rest = &rest[close + 1..];
        }
        Some(TransformList(out))
    }

    /// The list in CSS's grammar, which the web host emits as the CSS
    /// property (SVG's `rotate(a cx cy)` becomes its three CSS functions).
    pub fn css(&self) -> String {
        if self.0.is_empty() {
            return "none".into();
        }
        let n = exact_num::Shortest32;
        let cap: usize = self
            .0
            .iter()
            .map(|f| match *f {
                TransformFn::Matrix(_) => 48,
                TransformFn::Rotate(_, x, y) if x != 0.0 || y != 0.0 => 68,
                _ => 28,
            })
            .sum();
        let mut out = String::with_capacity(cap + self.0.len());
        for (i, f) in self.0.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            let _ = match *f {
                TransformFn::Matrix(m) => {
                    let [a, b, c, d, e, f] = m.map(n);
                    write!(out, "matrix({a}, {b}, {c}, {d}, {e}, {f})")
                }
                TransformFn::Translate(x, y) => write!(out, "translate({}px, {}px)", n(x), n(y)),
                TransformFn::Scale(x, y) => write!(out, "scale({}, {})", n(x), n(y)),
                TransformFn::Rotate(a, 0.0, 0.0) => write!(out, "rotate({}deg)", n(a)),
                TransformFn::Rotate(a, cx, cy) => {
                    let (a, x, y, nx, ny) = (n(a), n(cx), n(cy), n(-cx), n(-cy));
                    write!(
                        out,
                        "translate({x}px, {y}px) rotate({a}deg) translate({nx}px, {ny}px)"
                    )
                }
                TransformFn::SkewX(a) => write!(out, "skewX({}deg)", n(a)),
                TransformFn::SkewY(a) => write!(out, "skewY({}deg)", n(a)),
                TransformFn::Skew(ax, ay) => write!(out, "skew({}deg, {}deg)", n(ax), n(ay)),
            };
        }
        out
    }

    /// The list's matrix: the functions multiplied left to right.
    pub fn matrix(&self) -> Affine {
        self.0.iter().fold(IDENTITY, |m, f| mul(m, f.matrix()))
    }

    /// Whether both lists name the same functions in the same order, or one
    /// is `none`, so that each argument interpolates by itself.
    pub fn matches(&self, other: &TransformList) -> bool {
        let kind = std::mem::discriminant::<TransformFn>;
        self.0.is_empty()
            || other.0.is_empty()
            || self.0.iter().map(kind).eq(other.0.iter().map(kind))
    }

    /// The list at `t` on the way to `to`, function by function. `none`
    /// stands for the other list's neutral functions. Lists that do not
    /// match interpolate as one matrix each.
    pub fn between(&self, to: &TransformList, t: f32) -> TransformList {
        if !self.matches(to) {
            let matrix = mix_matrices(self.matrix(), to.matrix(), t);
            return TransformList(vec![TransformFn::Matrix(matrix)]);
        }
        let longer = if self.0.is_empty() { to } else { self };
        let at = |list: &TransformList, i: usize, f: &TransformFn| {
            list.0.get(i).copied().unwrap_or_else(|| f.neutral())
        };
        let functions = longer.0.iter().enumerate();
        TransformList(
            functions
                .map(|(i, f)| at(self, i, f).between(at(to, i, f), t))
                .collect(),
        )
    }

    /// Whether every number is finite.
    pub fn is_finite(&self) -> bool {
        self.matrix().iter().all(|v| v.is_finite())
    }
}

/// The items of a word in a list of numbers. The sign or decimal point of the
/// next number separates two of them: `10-5` is `10` and `-5`. A number with a
/// unit needs a separator on both sides, so `10-5px` stays whole and is refused.
fn joined_numbers(word: &str) -> impl Iterator<Item = &str> {
    let mut rest = word;
    let unit = word.ends_with(|c: char| c.is_ascii_alphabetic());
    std::iter::from_fn(move || {
        let end = exact_num::scan_decimal(rest.as_bytes())
            .map(|(_, len)| len)
            .filter(|len| !unit && rest[*len..].starts_with(['+', '-', '.']))
            .unwrap_or(rest.len());
        let (item, tail) = rest.split_at(end);
        rest = tail;
        (!item.is_empty()).then_some(item)
    })
}

fn function(name: &str, args: [Option<&str>; 6]) -> Option<TransformFn> {
    let mut lower = [0u8; 10];
    let buf = lower.get_mut(..name.len())?;
    buf.copy_from_slice(name.as_bytes());
    buf.make_ascii_lowercase();
    let (len, num, ang) = (parse_length, number, angle);
    Some(match (&*buf, args) {
        (b"matrix", [Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)]) => {
            TransformFn::Matrix([num(a)?, num(b)?, num(c)?, num(d)?, num(e)?, num(f)?])
        }
        (b"translate" | b"translatex", [Some(x), None, ..]) => TransformFn::Translate(len(x)?, 0.0),
        (b"translate", [Some(x), Some(y), None, ..]) => TransformFn::Translate(len(x)?, len(y)?),
        (b"translatey", [Some(y), None, ..]) => TransformFn::Translate(0.0, len(y)?),
        (b"scale", [Some(s), None, ..]) => {
            let s = num(s)?;
            TransformFn::Scale(s, s)
        }
        (b"scale", [Some(x), Some(y), None, ..]) => TransformFn::Scale(num(x)?, num(y)?),
        (b"scalex", [Some(x), None, ..]) => TransformFn::Scale(num(x)?, 1.0),
        (b"scaley", [Some(y), None, ..]) => TransformFn::Scale(1.0, num(y)?),
        (b"rotate", [Some(a), None, ..]) => TransformFn::Rotate(ang(a)?, 0.0, 0.0),
        (b"rotate", [Some(a), Some(x), Some(y), None, ..]) => {
            TransformFn::Rotate(ang(a)?, num(x)?, num(y)?)
        }
        (b"skewx", [Some(a), None, ..]) => TransformFn::SkewX(ang(a)?),
        (b"skewy", [Some(a), None, ..]) => TransformFn::SkewY(ang(a)?),
        (b"skew", [Some(a), None, ..]) => TransformFn::Skew(ang(a)?, 0.0),
        (b"skew", [Some(x), Some(y), None, ..]) => TransformFn::Skew(ang(x)?, ang(y)?),
        _ => return None,
    })
}

fn number(text: &str) -> Option<f32> {
    let v = crate::path::parse_f64_fast(text.trim())? as f32;
    v.is_finite().then_some(v)
}

/// CSS Values 4 §5.4 makes unit identifiers ASCII case-insensitive.
pub fn strip_unit<'a>(text: &'a str, unit: &str) -> Option<&'a str> {
    let (number, found) = text.split_at_checked(text.len().checked_sub(unit.len())?)?;
    found.eq_ignore_ascii_case(unit).then_some(number)
}

pub fn parse_length(text: &str) -> Option<f32> {
    number(strip_unit(text, "px").unwrap_or(text))
}

fn angle(text: &str) -> Option<f32> {
    const RAD: f32 = 180.0 / std::f32::consts::PI;
    // Match grad before its suffix rad.
    for (unit, scale) in [("deg", 1.0), ("grad", 0.9), ("rad", RAD), ("turn", 360.0)] {
        if let Some(n) = strip_unit(text, unit) {
            return Some(number(n)? * scale);
        }
    }
    number(text)
}
