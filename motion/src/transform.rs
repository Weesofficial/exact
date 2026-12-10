//! A 2D CSS `transform` function list as an animatable value (LLP 1055.000 D5).
//!
//! @ref CSS Transforms 1 §10 (interpolation of 2D transform lists, 2D matrix
//! decomposition and recomposition); CSS Transforms 2 §8 (partial prefix
//! matching)
//!
//! Two lists interpolate by matching primitive functions from the start:
//! - `translate`, `translateX`, `translateY` share the `translate` primitive.
//! - `scale`, `scaleX`, `scaleY` share the `scale` primitive.
//! - `rotate` matches `rotate` (angles interpolate linearly without wrapping).
//! - `skewX`, `skewY` and `skew` are three distinct primitives; matching ones
//!   interpolate their angles linearly rather than decomposing into a matrix.
//! - When one list is a prefix of the other and the extra suffix has no
//!   `matrix()`, the shorter list pads with identity functions.
//! - Otherwise, both remaining suffixes multiply into 2D matrices that
//!   decompose by QR (`translate · rotate · skewX · scale`, flipping `scaleX`
//!   when `a < d` under negative determinant and interpolating rotation along
//!   the shorter arc, matching Chromium's `gfx::DecomposeTransform2D`). If
//!   either suffix matrix is non-invertible, the pair is not interpolable
//!   (transitions jump; `@keyframes` switch at 50%).

use crate::animation::AnimationError;
use crate::math;
use std::fmt::Write as _;

/// Most functions one CSS `transform` list may hold.
pub const MAX_TRANSFORM_FUNCTIONS: usize = 32;

/// 2D identity affine `[a, b, c, d, e, f]`.
pub const IDENTITY_MATRIX: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// One 2D CSS transform function, keeping the primitive distinctions CSS
/// Transforms 1 §10.1 uses for interpolation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransformFn {
    /// `matrix(a, b, c, d, e, f)`.
    Matrix([f64; 6]),
    /// `translate(x, y)`, `translateX(x)`, `translateY(y)` in CSS pixels.
    Translate(f64, f64),
    /// `scale(x, y)`, `scaleX(x)`, `scaleY(y)` as unitless factors.
    Scale(f64, f64),
    /// `rotate(angle)` in degrees.
    Rotate(f64),
    /// `skewX(angle)` in degrees.
    SkewX(f64),
    /// `skewY(angle)` in degrees.
    SkewY(f64),
    /// `skew(ax, ay)` in degrees.
    Skew(f64, f64),
}

impl TransformFn {
    /// The function's 2D affine matrix `[a, b, c, d, e, f]`.
    pub fn matrix(self) -> [f64; 6] {
        match self {
            Self::Matrix(m) => m,
            Self::Translate(x, y) => [1.0, 0.0, 0.0, 1.0, x, y],
            Self::Scale(x, y) => [x, 0.0, 0.0, y, 0.0, 0.0],
            Self::Rotate(deg) => {
                let (s, c) = sin_cos_deg(deg);
                [c, s, -s, c, 0.0, 0.0]
            }
            Self::SkewX(deg) => [1.0, 0.0, tan_deg(deg), 1.0, 0.0, 0.0],
            Self::SkewY(deg) => [1.0, tan_deg(deg), 0.0, 1.0, 0.0, 0.0],
            Self::Skew(ax, ay) => [1.0, tan_deg(ay), tan_deg(ax), 1.0, 0.0, 0.0],
        }
    }

    /// Whether every numeric argument is finite.
    pub fn is_finite(self) -> bool {
        match self {
            Self::Matrix(m) => m.iter().all(|v| v.is_finite()),
            Self::Translate(x, y) | Self::Scale(x, y) | Self::Skew(x, y) => {
                x.is_finite() && y.is_finite()
            }
            Self::Rotate(a) | Self::SkewX(a) | Self::SkewY(a) => a.is_finite(),
        }
    }

    /// Whether this function is non-invertible (CSS Transforms 1 §6).
    pub fn is_singular(self) -> bool {
        if let Self::Skew(ax, ay) = self {
            // det = 1 - tan(ax)·tan(ay) = cos(ax + ay) / (cos(ax)·cos(ay)) holds
            // only when neither cosine is zero; a single-axis finite shear has det 1.
            if ax.rem_euclid(180.0) != 90.0
                && ay.rem_euclid(180.0) != 90.0
                && (ax + ay).rem_euclid(180.0) == 90.0
            {
                return true;
            }
        }
        is_singular_matrix(self.matrix())
    }

    /// Whether `self` and `other` share a CSS Transforms 1 §10.1 primitive
    /// (`matrix()` never matches by primitive and falls through to decomposition).
    fn same_primitive(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Translate(..), Self::Translate(..))
                | (Self::Scale(..), Self::Scale(..))
                | (Self::Rotate(_), Self::Rotate(_))
                | (Self::SkewX(_), Self::SkewX(_))
                | (Self::SkewY(_), Self::SkewY(_))
                | (Self::Skew(..), Self::Skew(..))
        )
    }

    /// The identity function for this primitive, or `None` for `matrix()`.
    fn identity_like(self) -> Option<Self> {
        Some(match self {
            Self::Translate(..) => Self::Translate(0.0, 0.0),
            Self::Scale(..) => Self::Scale(1.0, 1.0),
            Self::Rotate(_) => Self::Rotate(0.0),
            Self::SkewX(_) => Self::SkewX(0.0),
            Self::SkewY(_) => Self::SkewY(0.0),
            Self::Skew(..) => Self::Skew(0.0, 0.0),
            Self::Matrix(_) => return None,
        })
    }

    /// Componentwise linear interpolation between two matching primitives.
    fn lerp(self, other: Self, p: f64) -> Self {
        let mix = |a: f64, b: f64| clean_zero(a + (b - a) * p);
        match (self, other) {
            (Self::Translate(ax, ay), Self::Translate(bx, by)) => {
                Self::Translate(mix(ax, bx), mix(ay, by))
            }
            (Self::Scale(ax, ay), Self::Scale(bx, by)) => Self::Scale(mix(ax, bx), mix(ay, by)),
            (Self::Rotate(a), Self::Rotate(b)) => Self::Rotate(mix(a, b)),
            (Self::SkewX(a), Self::SkewX(b)) => Self::SkewX(mix(a, b)),
            (Self::SkewY(a), Self::SkewY(b)) => Self::SkewY(mix(a, b)),
            (Self::Skew(ax, ay), Self::Skew(bx, by)) => Self::Skew(mix(ax, bx), mix(ay, by)),
            _ => unreachable!("TransformFn::lerp requires matching primitives"),
        }
    }

    fn write_css(self, out: &mut String) {
        let n = |v: f64| exact_num::Shortest32(clean_zero(v) as f32);
        match self {
            Self::Matrix(m) => {
                let _ = write!(
                    out,
                    "matrix({}, {}, {}, {}, {}, {})",
                    n(m[0]),
                    n(m[1]),
                    n(m[2]),
                    n(m[3]),
                    n(m[4]),
                    n(m[5])
                );
            }
            Self::Translate(x, y) => {
                let _ = write!(out, "translate({}px, {}px)", n(x), n(y));
            }
            Self::Scale(x, y) => {
                let _ = write!(out, "scale({}, {})", n(x), n(y));
            }
            Self::Rotate(a) => {
                let _ = write!(out, "rotate({}deg)", n(a));
            }
            Self::SkewX(a) => {
                let _ = write!(out, "skewX({}deg)", n(a));
            }
            Self::SkewY(a) => {
                let _ = write!(out, "skewY({}deg)", n(a));
            }
            Self::Skew(ax, ay) => {
                let _ = write!(out, "skew({}deg, {}deg)", n(ax), n(ay));
            }
        }
    }
}

/// A 2D CSS `transform` list (`none` is empty).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TransformValue(pub Vec<TransformFn>);

impl TransformValue {
    /// Whether this is `none`.
    pub fn is_none(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether every function argument and the composed matrix are finite.
    pub fn is_finite(&self) -> bool {
        self.0.iter().all(|f| f.is_finite()) && self.matrix_f64().iter().all(|v| v.is_finite())
    }

    /// The composed 2D matrix `[a, b, c, d, e, f]` in `f64`.
    pub fn matrix_f64(&self) -> [f64; 6] {
        mul_slice(&self.0)
    }

    /// The composed 2D matrix in `f32`.
    pub fn matrix_f32(&self) -> [f32; 6] {
        self.matrix_f64().map(|v| v as f32)
    }

    /// Whether any factor or the composed matrix is non-invertible (CSS Transforms 1 §6).
    pub fn is_singular(&self) -> bool {
        self.0.iter().any(|f| f.is_singular()) || is_singular_matrix(self.matrix_f64())
    }

    /// Check keyframe and wire payload invariants (count cap and finiteness).
    pub fn validate_keyframe(&self) -> Result<(), AnimationError> {
        if self.0.len() > MAX_TRANSFORM_FUNCTIONS {
            return Err(AnimationError::TooManyTransformFunctions);
        }
        if !self.is_finite() {
            return Err(AnimationError::NonFinite("keyframe value"));
        }
        Ok(())
    }

    /// Canonical CSS text for `@keyframes` emission, preserving `skewX`,
    /// `skewY`, and `skew` primitive distinctions.
    pub fn to_css(&self) -> String {
        if self.0.is_empty() {
            return "none".into();
        }
        let mut out = String::new();
        for (i, f) in self.0.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            f.write_css(&mut out);
        }
        out
    }

    /// Parse CSS `transform` for a box (`none`, or 1..=32 2D CSS functions).
    /// Refuses 3D functions, percentages in `translate()`, unitless non-zero
    /// lengths or angles, space-separated arguments, comma-separated functions,
    /// and SVG's 3-argument `rotate(a cx cy)`.
    pub fn parse(css: &str) -> Option<Self> {
        let t = css.trim_matches(|c: char| c.is_ascii_whitespace());
        if t.eq_ignore_ascii_case("none") {
            return Some(Self::default());
        }
        if t.is_empty() {
            return None;
        }
        let mut out = Vec::new();
        let mut rest = t;
        while !rest.is_empty() {
            if rest.starts_with(',') {
                return None;
            }
            let open = rest.find('(')?;
            let name = &rest[..open];
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return None;
            }
            let close = closing(rest, open)?;
            if out.len() >= MAX_TRANSFORM_FUNCTIONS {
                return None;
            }
            let func = parse_function(name, &rest[open + 1..close])?;
            out.push(func);
            rest = rest[close + 1..].trim_start_matches(|c: char| c.is_ascii_whitespace());
        }
        let value = Self(out);
        value.is_finite().then_some(value)
    }

    /// Whether `self` and `other` interpolate smoothly under CSS Transforms 1
    /// §10 and CSS Transforms 2 §8. Lists that match (with optional identity
    /// padding) always interpolate; mismatched suffixes (or `matrix()`) require
    /// both suffix matrices to be invertible.
    pub fn interpolable(&self, other: &Self) -> bool {
        let prefix = common_prefix(&self.0, &other.0);
        let (rem_a, rem_b) = (&self.0[prefix..], &other.0[prefix..]);
        if can_pad(rem_a, rem_b) {
            return true;
        }
        decompose_2d(mul_slice(rem_a)).is_some() && decompose_2d(mul_slice(rem_b)).is_some()
    }

    /// Interpolate from `self` to `to` at `progress` (CSS Transforms 1 §10,
    /// CSS Transforms 2 §8). Requires `self.interpolable(to)`.
    pub fn lerp(&self, to: &Self, progress: f64) -> Self {
        debug_assert!(self.interpolable(to));
        if progress == 0.0 {
            return self.clone();
        }
        if progress == 1.0 {
            return to.clone();
        }
        let prefix = common_prefix(&self.0, &to.0);
        let (rem_a, rem_b) = (&self.0[prefix..], &to.0[prefix..]);
        let mut out = Vec::with_capacity(self.0.len().max(to.0.len()));
        for i in 0..prefix {
            out.push(self.0[i].lerp(to.0[i], progress));
        }
        if rem_a.is_empty() && rem_b.is_empty() {
            return Self(out);
        }
        if rem_a.is_empty() && rem_b.iter().all(|f| f.identity_like().is_some()) {
            for f in rem_b {
                out.push(f.identity_like().unwrap().lerp(*f, progress));
            }
            return Self(out);
        }
        if rem_b.is_empty() && rem_a.iter().all(|f| f.identity_like().is_some()) {
            for f in rem_a {
                out.push(f.lerp(f.identity_like().unwrap(), progress));
            }
            return Self(out);
        }
        let da = decompose_2d(mul_slice(rem_a)).expect("interpolable suffix");
        let db = decompose_2d(mul_slice(rem_b)).expect("interpolable suffix");
        out.push(TransformFn::Matrix(interp_decomposed(da, db, progress)));
        Self(out)
    }
}

fn common_prefix(a: &[TransformFn], b: &[TransformFn]) -> usize {
    a.iter()
        .zip(b.iter())
        .take_while(|(x, y)| x.same_primitive(**y))
        .count()
}

fn can_pad(rem_a: &[TransformFn], rem_b: &[TransformFn]) -> bool {
    (rem_a.is_empty() && rem_b.iter().all(|f| f.identity_like().is_some()))
        || (rem_b.is_empty() && rem_a.iter().all(|f| f.identity_like().is_some()))
}

fn mul_f64(a: [f64; 6], b: [f64; 6]) -> [f64; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

fn mul_slice(list: &[TransformFn]) -> [f64; 6] {
    list.iter()
        .fold(IDENTITY_MATRIX, |acc, f| mul_f64(acc, f.matrix()))
}

fn is_singular_matrix(m: [f64; 6]) -> bool {
    let det = m[0] * m[3] - m[1] * m[2];
    det == 0.0 || !det.is_finite() || m.iter().any(|v| !v.is_finite())
}

#[derive(Debug, Clone, Copy)]
struct Decomposed2D {
    tx: f64,
    ty: f64,
    sx: f64,
    sy: f64,
    skew: f64,
    angle: f64,
}

/// 2D QR matrix decomposition (`T(tx, ty) · R(angle) · SkewX(skew) · S(sx, sy)`),
/// matching Chromium's `gfx::DecomposeTransform2D` (CSS Transforms 1 §10.2).
fn decompose_2d(m: [f64; 6]) -> Option<Decomposed2D> {
    if is_singular_matrix(m) {
        return None;
    }
    let [a, b, c, d, tx, ty] = m;
    let mut sx = math::hypot(a, b);
    if sx == 0.0 || !sx.is_finite() {
        return None;
    }
    let (mut r00, mut r10) = (a / sx, b / sx);
    let mut skew = r00 * c + r10 * d;
    let (mut r01, mut r11) = (c - skew * r00, d - skew * r10);
    let mut sy = math::hypot(r01, r11);
    if sy == 0.0 || !sy.is_finite() {
        return None;
    }
    r01 /= sy;
    r11 /= sy;
    skew /= sy;
    if r00 * r11 - r10 * r01 < 0.0 {
        if a < d {
            sx = -sx;
            r00 = -r00;
            r10 = -r10;
            skew = -skew;
        } else {
            sy = -sy;
            skew = -skew;
        }
    }
    let angle = math::atan2(r10, r00);
    let out = Decomposed2D {
        tx,
        ty,
        sx,
        sy,
        skew,
        angle,
    };
    [out.tx, out.ty, out.sx, out.sy, out.skew, out.angle]
        .iter()
        .all(|v| v.is_finite())
        .then_some(out)
}

fn interp_decomposed(a: Decomposed2D, b: Decomposed2D, p: f64) -> [f64; 6] {
    let (mut aa, mut ab) = (a.angle, b.angle);
    let pi = std::f64::consts::PI;
    if (ab - aa).abs() > pi {
        if ab > aa {
            aa += 2.0 * pi;
        } else {
            ab += 2.0 * pi;
        }
    }
    let mix = |u: f64, v: f64| u + (v - u) * p;
    let tx = mix(a.tx, b.tx);
    let ty = mix(a.ty, b.ty);
    let sx = mix(a.sx, b.sx);
    let sy = mix(a.sy, b.sy);
    let skew = mix(a.skew, b.skew);
    let angle = mix(aa, ab);
    let cs = math::cos(angle);
    let sn = math::sin(angle);
    [
        clean_zero(cs * sx),
        clean_zero(sn * sx),
        clean_zero((cs * skew - sn) * sy),
        clean_zero((sn * skew + cs) * sy),
        clean_zero(tx),
        clean_zero(ty),
    ]
}

fn sin_cos_deg(deg: f64) -> (f64, f64) {
    let r = deg.rem_euclid(360.0);
    if r == 0.0 {
        (0.0, 1.0)
    } else if r == 90.0 {
        (1.0, 0.0)
    } else if r == 180.0 {
        (0.0, -1.0)
    } else if r == 270.0 {
        (-1.0, 0.0)
    } else {
        let rad = deg.to_radians();
        (math::sin(rad), math::cos(rad))
    }
}

fn tan_deg(deg: f64) -> f64 {
    if deg.rem_euclid(180.0) == 0.0 {
        0.0
    } else {
        math::tan(deg.to_radians())
    }
}

fn clean_zero(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

fn closing(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 1 => return Some(open + i),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn trim_css(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_ascii_whitespace())
}

fn strip_unit<'a>(text: &'a str, unit: &str) -> Option<&'a str> {
    let at = text.len().checked_sub(unit.len())?;
    text.get(at..)?
        .eq_ignore_ascii_case(unit)
        .then(|| &text[..at])
}

/// CSS Syntax 3 §4.3.3 `<number>`: `[+-]?(\d+|\d*\.\d+)([eE][+-]?\d+)?`.
pub(crate) fn parse_css_number(s: &str) -> Option<f64> {
    let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
    if unsigned.is_empty() {
        return None;
    }
    let (mantissa, exp) = match unsigned.split_once(['e', 'E']) {
        Some((m, e)) => (m, Some(e)),
        None => (unsigned, None),
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let valid_mantissa = match mantissa.split_once('.') {
        Some((int, frac)) => (int.is_empty() || digits(int)) && digits(frac),
        None => digits(mantissa),
    };
    let valid_exp = match exp {
        Some(e) => digits(e.strip_prefix(['+', '-']).unwrap_or(e)),
        None => true,
    };
    if !valid_mantissa || !valid_exp {
        return None;
    }
    let v = exact_num::parse_f64(s).ok()?;
    (v.is_finite() && (v as f32).is_finite()).then_some(v)
}

fn is_zero_literal(arg: &str) -> bool {
    parse_css_number(arg).is_some()
        && arg
            .split(['e', 'E'])
            .next()
            .is_some_and(|m| !m.bytes().any(|b| b.is_ascii_digit() && b != b'0'))
}

const LENGTH_UNITS: &[(&str, f64)] = &[
    ("px", 1.0),
    ("in", 96.0),
    ("cm", 96.0 / 2.54),
    ("mm", 96.0 / 25.4),
    ("pt", 96.0 / 72.0),
    ("pc", 96.0 / 6.0),
    ("q", 96.0 / 101.6),
];

const ANGLE_UNITS: &[(&str, f64)] = &[
    ("deg", 1.0),
    ("grad", 0.9),
    ("rad", 180.0 / std::f64::consts::PI),
    ("turn", 360.0),
];

fn parse_length(arg: &str) -> Option<f64> {
    if let Some((n, scale)) = LENGTH_UNITS
        .iter()
        .find_map(|&(u, s)| strip_unit(arg, u).map(|n| (n, s)))
    {
        let v = parse_css_number(n)? * scale;
        return (v.is_finite() && (v as f32).is_finite()).then_some(clean_zero(v));
    }
    is_zero_literal(arg).then_some(0.0)
}

fn parse_angle(arg: &str) -> Option<f64> {
    if let Some((n, scale)) = ANGLE_UNITS
        .iter()
        .find_map(|&(u, s)| strip_unit(arg, u).map(|n| (n, s)))
    {
        let v = parse_css_number(n)? * scale;
        return (v.is_finite() && (v as f32).is_finite()).then_some(clean_zero(v));
    }
    is_zero_literal(arg).then_some(0.0)
}

fn parse_scale(arg: &str) -> Option<f64> {
    let (n, div) = arg.strip_suffix('%').map_or((arg, 1.0), |n| (n, 100.0));
    let v = parse_css_number(n)? / div;
    (v.is_finite() && (v as f32).is_finite()).then_some(clean_zero(v))
}

fn parse_function(name: &str, inner: &str) -> Option<TransformFn> {
    let args: Vec<&str> = inner.split(',').map(trim_css).collect();
    if args
        .iter()
        .any(|a| a.is_empty() || a.contains(|c: char| c.is_ascii_whitespace() || c == '('))
    {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    Some(match (lower.as_str(), args.as_slice()) {
        ("matrix", [a, b, c, d, e, f]) => TransformFn::Matrix([
            clean_zero(parse_css_number(a)?),
            clean_zero(parse_css_number(b)?),
            clean_zero(parse_css_number(c)?),
            clean_zero(parse_css_number(d)?),
            clean_zero(parse_css_number(e)?),
            clean_zero(parse_css_number(f)?),
        ]),
        ("translate", [x]) | ("translatex", [x]) => TransformFn::Translate(parse_length(x)?, 0.0),
        ("translate", [x, y]) => TransformFn::Translate(parse_length(x)?, parse_length(y)?),
        ("translatey", [y]) => TransformFn::Translate(0.0, parse_length(y)?),
        ("scale", [s]) => {
            let s = parse_scale(s)?;
            TransformFn::Scale(s, s)
        }
        ("scale", [x, y]) => TransformFn::Scale(parse_scale(x)?, parse_scale(y)?),
        ("scalex", [x]) => TransformFn::Scale(parse_scale(x)?, 1.0),
        ("scaley", [y]) => TransformFn::Scale(1.0, parse_scale(y)?),
        ("rotate", [a]) => TransformFn::Rotate(parse_angle(a)?),
        ("skewx", [a]) => TransformFn::SkewX(parse_angle(a)?),
        ("skewy", [a]) => TransformFn::SkewY(parse_angle(a)?),
        ("skew", [ax]) => TransformFn::Skew(parse_angle(ax)?, 0.0),
        ("skew", [ax, ay]) => TransformFn::Skew(parse_angle(ax)?, parse_angle(ay)?),
        _ => return None,
    })
}
