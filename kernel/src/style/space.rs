//! CSS's 3D transform properties (LLP 1077 D8): `rotate`'s axis forms,
//! `translate`'s z, and `perspective`. The `rotate` attribute sets angle
//! and axis rows together; the motion seam joins them into one rotation.

use super::{
    parse_pixel_length,
    relative::{LengthSpec, TranslateLength},
    Dimension, StyleId, StyleProps, StyleValue, StyleValueError, Vec2, ViewportUnit,
};

impl StyleValue<'_> {
    pub(crate) fn vec2(&self, style: StyleId) -> Result<Vec2, StyleValueError> {
        if style == StyleId::Scale {
            let value = match self {
                StyleValue::Number(n) => Some(exact_motion::Value::new(*n, *n)),
                StyleValue::Percent(n) => Some(exact_motion::Value::new(*n / 100.0, *n / 100.0)),
                StyleValue::Vec2(x, y) => Some(exact_motion::Value::new(*x as f64, *y as f64)),
                StyleValue::Text(t) => exact_motion::property::scale(t),
                _ => None,
            };
            return value
                .filter(|v| v.is_finite() && (v.x as f32).is_finite() && (v.y as f32).is_finite())
                .map(|v| Vec2 {
                    x: v.x as f32,
                    y: v.y as f32,
                })
                .ok_or(StyleValueError::WrongKind {
                    style,
                    expected: "one or two scale factors (numbers or percentages), x then y",
                });
        }
        match self {
            StyleValue::Vec2(x, y) if x.is_finite() && y.is_finite() => Ok(Vec2 { x: *x, y: *y }),
            StyleValue::Text(t) if style == StyleId::TranslateVelocity => velocity(t),
            _ => Err(StyleValueError::WrongKind {
                style,
                expected: "vec2",
            }),
        }
    }
}

#[cfg(target_arch = "wasm32")]
type Parsers = (
    fn(&str) -> Option<([f32; 3], f32)>,
    fn(&str) -> Option<RotateAxis>,
);
#[cfg(target_arch = "wasm32")]
static LINKED: std::sync::OnceLock<Parsers> = std::sync::OnceLock::new();

/// Link the rotation grammars on wasm (LLP 1047 D2). Native hosts parse directly.
pub fn link() {
    #[cfg(target_arch = "wasm32")]
    let _ = LINKED.set((rotate_grammar, RotateAxis::grammar));
}

/// An `f32` read from CSS's number grammar: no `5.`, `inf`, `NaN` or `1_0`.
fn css_f32(n: &str) -> Option<f32> {
    super::parse_css_number(n)?;
    exact_num::parse_f32(n).ok()
}

pub(super) fn velocity(text: &str) -> Result<Vec2, StyleValueError> {
    let mut numbers = text.split_whitespace().map(css_f32);
    match (numbers.next(), numbers.next(), numbers.next()) {
        (Some(Some(x)), Some(Some(y)), None) if x.is_finite() && y.is_finite() => Ok(Vec2 { x, y }),
        _ => Err(StyleValueError::WrongKind {
            style: StyleId::TranslateVelocity,
            expected: "two finite numbers, x and y velocity in CSS px/s",
        }),
    }
}

/// The axis a `rotate` turns about, as authored (not normalised): `z` for
/// a bare angle, CSS's initial.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RotateAxis(pub [f32; 3]);

impl Default for RotateAxis {
    fn default() -> Self {
        Self([0.0, 0.0, 1.0])
    }
}

/// A rotation's axis and angle in degrees, using the motion grammar.
pub fn rotate(text: &str) -> Option<([f32; 3], f32)> {
    #[cfg(target_arch = "wasm32")]
    return LINKED.get().and_then(|p| (p.0)(text));
    #[cfg(not(target_arch = "wasm32"))]
    rotate_grammar(text)
}

fn rotate_grammar(text: &str) -> Option<([f32; 3], f32)> {
    let v = exact_motion::rotation::parse(text)?;
    let axis = exact_motion::rotation::axis(v).map(|v| v as f32);
    let angle = v.x as f32;
    (angle.is_finite() && axis != [0.0; 3] && axis.iter().all(|v| v.is_finite()))
        .then_some((axis, angle))
}

impl RotateAxis {
    /// The row's parse: the axis of a `rotate` value, or the axis alone
    /// (its wire form, `css()`). Keep its sign for angle-only keyframes.
    pub fn parse(css: &str) -> Option<Self> {
        #[cfg(target_arch = "wasm32")]
        return LINKED.get().and_then(|p| (p.1)(css));
        #[cfg(not(target_arch = "wasm32"))]
        Self::grammar(css)
    }

    fn grammar(css: &str) -> Option<Self> {
        let axis = rotate_grammar(css)
            .map(|(axis, _)| axis)
            .or_else(|| axis_only(css))?;
        Some(Self(axis))
    }

    /// Canonical CSS: `x`, `y`, `z`, or three numbers.
    pub fn css(&self) -> String {
        match self.0 {
            [1.0, 0.0, 0.0] => "x".into(),
            [0.0, 1.0, 0.0] => "y".into(),
            [0.0, 0.0, 1.0] => "z".into(),
            [x, y, z] => exact_num::text!(
                "{} {} {}",
                exact_num::Shortest32(x),
                exact_num::Shortest32(y),
                exact_num::Shortest32(z)
            ),
        }
    }

    /// Whether it turns out of the screen's plane.
    pub fn is_3d(&self) -> bool {
        self.0[0] != 0.0 || self.0[1] != 0.0
    }
}

/// An axis on its own: `x`, `y`, `z` or three numbers.
fn axis_only(text: &str) -> Option<[f32; 3]> {
    let words: Vec<&str> = text.split_ascii_whitespace().collect();
    match words[..] {
        [w] => match w.to_ascii_lowercase().as_str() {
            "x" => Some([1.0, 0.0, 0.0]),
            "y" => Some([0.0, 1.0, 0.0]),
            "z" => Some([0.0, 0.0, 1.0]),
            _ => None,
        },
        [x, y, z] => {
            let v = [x, y, z].map(|n| css_f32(n).filter(|n| n.is_finite()));
            let [Some(x), Some(y), Some(z)] = v else {
                return None;
            };
            (x != 0.0 || y != 0.0 || z != 0.0).then_some([x, y, z])
        }
        _ => None,
    }
}

/// Split up to 3 whitespace-separated tokens on the stack when there are no
/// parenthesized functions (`calc(...)`). Returns `None` if empty or > 3.
fn split_three(text: &str) -> Option<([&str; 3], usize)> {
    let mut parts = [""; 3];
    let mut n = 0;
    for tok in text.split_ascii_whitespace() {
        if n == 3 {
            return None;
        }
        parts[n] = tok;
        n += 1;
    }
    (n > 0).then_some((parts, n))
}

const TRANSLATE_EXPECTED: &str = "one or two lengths, each px (unitless zero allowed), rem, a viewport unit (vw, vh, vmin, vmax, svw, svh, lvw, lvh, dvw, dvh), a percentage of the box, or a calc() of them such as calc(50% - 12px), calc(1rem - 4px) or calc(50svh - 25%), then an optional z length in px or rem";
const PRESS_TRANSLATE_EXPECTED: &str = "one or two lengths (x and optional y), each px (unitless zero allowed), rem, a viewport unit, a percentage of the box, or a calc() of them";
const TRANSLATE_Z_EXPECTED: &str = "a z length in px or rem, or a calc() of them, after x and y";
const PRESS_2D_EXPECTED: &str =
    "x and optional y only: a press is a 2D offset; use transitions for 3D motion";

/// The length, percentage and depth projections of an authored `translate` or
/// `:active translate` value (CSS Transforms 2 §5.1; LLP 1077 D8; LLP 1061 D7).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Translation {
    /// x and y lengths (fixed px, viewport unit, or root-font-relative `rem` + `px`).
    pub axes: [TranslateLength; 2],
    /// x and y percentages of the border box.
    pub percent: Vec2,
    /// Depth length; always `Points(0.0)` for `:active` press offsets.
    pub z: TranslateLength,
}

/// Parse a `translate` declaration (one to three values: x, y, z) or an
/// `:active translate` declaration (`press = true`, one or two values: x, y)
/// into its projections. `none` is deliberately refused here: CSS gives `none`
/// and `0` different containing-block and stacking semantics.
pub fn translation(text: &str, press: bool) -> Result<Translation, &'static str> {
    let expected = if press {
        PRESS_TRANSLATE_EXPECTED
    } else {
        TRANSLATE_EXPECTED
    };
    let simple;
    let math;
    let parts = if text.contains('(') {
        math = super::sides::values(text);
        &math[..]
    } else {
        if press && text.split_ascii_whitespace().take(3).count() > 2 {
            return Err(PRESS_2D_EXPECTED);
        }
        simple = split_three(text).ok_or(expected)?;
        &simple.0[..simple.1]
    };
    let (x_text, y_text, z_text) = match parts {
        [x] => (*x, None, None),
        [x, y] => (*x, Some(*y), None),
        [x, y, z] if !press => (*x, Some(*y), Some(*z)),
        [_, _, _, ..] if press => return Err(PRESS_2D_EXPECTED),
        _ => return Err(expected),
    };
    let (x, px) = translate_axis(x_text).ok_or(expected)?;
    let (y, py) = match y_text {
        Some(t) => translate_axis(t).ok_or(expected)?,
        None => (TranslateLength::Points(0.0), 0.0),
    };
    let z = match z_text {
        Some(t) => translate_length(t).ok_or(TRANSLATE_Z_EXPECTED)?,
        None => TranslateLength::Points(0.0),
    };
    debug_assert!(
        !press || matches!(z, TranslateLength::Points(0.0)),
        "press translate is strictly 2D"
    );
    Ok(Translation {
        axes: [x, y],
        percent: Vec2 { x: px, y: py },
        z,
    })
}

/// Single entry point for the five translate rows in `StyleProps::set_dynamic`,
/// running before `relative::prepare` so lone relative tokens cannot split
/// admission across the row family.
pub(crate) fn set_translation(
    style: &mut StyleProps,
    id: StyleId,
    value: &StyleValue,
) -> Result<bool, StyleValueError> {
    let press = matches!(id, StyleId::PressTranslate | StyleId::PressTranslatePercent);
    let length = matches!(id, StyleId::Translate | StyleId::PressTranslate);
    let percent = matches!(
        id,
        StyleId::TranslatePercent | StyleId::PressTranslatePercent
    );
    if !(length || percent || id == StyleId::TranslateZ) {
        return Ok(false);
    }
    let mut retained = None;
    if id == StyleId::TranslateZ {
        style.translate_z = match value {
            StyleValue::Text(t) => {
                let z = translation(t, false)
                    .map_err(|expected| StyleValueError::WrongKind {
                        style: id,
                        expected,
                    })?
                    .z;
                if z.is_relative() {
                    retained = Some(LengthSpec::TranslateZ(z));
                }
                z.px(&crate::Env::default())
            }
            // `translate: -50%` has no z.
            StyleValue::Percent(p) if p.is_finite() => 0.0,
            _ => value.f32(id)?,
        };
    } else {
        let v = match value {
            StyleValue::Text(t) => {
                let parsed =
                    translation(t, press).map_err(|expected| StyleValueError::WrongKind {
                        style: id,
                        expected,
                    })?;
                if length {
                    if parsed.axes.iter().any(|a| a.is_relative()) {
                        retained = Some(LengthSpec::Translate(parsed.axes));
                    }
                    let env = crate::Env::default();
                    Vec2 {
                        x: parsed.axes[0].px(&env),
                        y: parsed.axes[1].px(&env),
                    }
                } else {
                    parsed.percent
                }
            }
            // `translate: -50%`: one percentage, the x's, which the
            // compiler and the runner pass as a percentage.
            StyleValue::Percent(p) if p.is_finite() => Vec2 {
                x: if percent { *p as f32 } else { 0.0 },
                y: 0.0,
            },
            _ => value.vec2(id)?,
        };
        match id {
            StyleId::Translate => style.translate = v,
            StyleId::TranslatePercent => style.translate_percent = v,
            StyleId::PressTranslate => style.press_translate = v,
            StyleId::PressTranslatePercent => style.press_translate_percent = v,
            _ => unreachable!("guarded by the translate row check above"),
        }
    }
    style.relative.put(id, retained);
    style.mask.set(id);
    Ok(true)
}

/// Fast exact ASCII parser for `[-]digits[.digits]px` (up to 9 integer and 3
/// fractional digits, matching `parse_css_number(s) as f32` bit-for-bit).
fn parse_px_fast(token: &str) -> Option<f32> {
    let b = token.as_bytes();
    let len = b.len();
    if len < 3 || b[len - 2] != b'p' || b[len - 1] != b'x' {
        return None;
    }
    let b = &b[..len - 2];
    let mut i = 0;
    let neg = if b[0] == b'-' {
        i = 1;
        true
    } else {
        false
    };
    if i >= b.len() {
        return None;
    }
    let mut int: u64 = 0;
    let mut int_digits = 0u32;
    while i < b.len() {
        let d = b[i].wrapping_sub(b'0');
        if d > 9 {
            break;
        }
        int = int * 10 + u64::from(d);
        int_digits += 1;
        if int_digits > 9 {
            return None;
        }
        i += 1;
    }
    if int_digits == 0 {
        return None;
    }
    let mut scale = 1.0f64;
    if i < b.len() {
        if b[i] != b'.' {
            return None;
        }
        i += 1;
        let mut frac_digits = 0u32;
        while i < b.len() {
            let d = b[i].wrapping_sub(b'0');
            if d > 9 {
                return None;
            }
            int = int * 10 + u64::from(d);
            frac_digits += 1;
            if frac_digits > 3 {
                return None;
            }
            scale *= 10.0;
            i += 1;
        }
        if frac_digits == 0 {
            return None;
        }
    }
    let v = (int as f64) / scale;
    Some((if neg { -v } else { v }) as f32)
}

fn parse_rem_token(token: &str) -> Option<TranslateLength> {
    let cut = token.len().checked_sub(3)?;
    if cut == 0
        || !token
            .get(cut..)
            .is_some_and(|s| s.eq_ignore_ascii_case("rem"))
    {
        return None;
    }
    let n = super::parse_css_number(&token[..cut])?;
    TranslateLength::rem(0.0, n)
}

fn parse_viewport_token(token: &str) -> Option<TranslateLength> {
    for unit in ViewportUnit::ALL {
        if unit.is_container() {
            continue;
        }
        let suffix = unit.name();
        let Some(cut) = token.len().checked_sub(suffix.len()) else {
            continue;
        };
        if cut == 0
            || !token
                .get(cut..)
                .is_some_and(|s| s.eq_ignore_ascii_case(suffix))
        {
            continue;
        }
        if let Some(n) = super::parse_css_number(&token[..cut]) {
            return TranslateLength::viewport(unit, n);
        }
    }
    None
}

/// One axis of `translate` as its length (px, viewport unit, or `rem` + px) and its percentage.
fn translate_axis(token: &str) -> Option<(TranslateLength, f32)> {
    if let Some(l) = parse_px_fast(token) {
        return Some((TranslateLength::Points(l), 0.0));
    }
    if let Some(n) = token.strip_suffix('%') {
        let p = super::parse_css_number(n).filter(|v| v.abs() <= f32::MAX as f64)?;
        return Some((TranslateLength::Points(0.0), p as f32));
    }
    if let Some(l) = parse_pixel_length(token) {
        return Some((TranslateLength::Points(l), 0.0));
    }
    if let Some(r) = parse_rem_token(token) {
        return Some((r, 0.0));
    }
    if let Some(v) = parse_viewport_token(token) {
        return Some((v, 0.0));
    }
    match Dimension::parse_calc(token)? {
        Dimension::Points(l) => Some((TranslateLength::Points(l), 0.0)),
        Dimension::Percent(p) => Some((TranslateLength::Points(0.0), p)),
        Dimension::Viewport(u, n) => Some((TranslateLength::viewport(u, f64::from(n))?, 0.0)),
        Dimension::Calc(p, l) => Some((TranslateLength::Points(l), p)),
        Dimension::Compare(c) => {
            if let Some((px, rem, pct)) = c.linear_px_rem_percent() {
                return Some((TranslateLength::rem(px, rem)?, pct));
            }
            let (unit, vp, pct) = c.linear_viewport_percent()?;
            Some((TranslateLength::viewport(unit, vp)?, pct))
        }
        _ => None,
    }
}

/// `translate`'s z: a length in px or `rem`, or a `calc()` of them (CSS takes
/// no percentage there).
fn translate_length(token: &str) -> Option<TranslateLength> {
    if let Some(l) = parse_pixel_length(token) {
        return Some(TranslateLength::Points(l));
    }
    if let Some(r) = parse_rem_token(token) {
        return Some(r);
    }
    match Dimension::parse_calc(token)? {
        Dimension::Points(l) => Some(TranslateLength::Points(l)),
        Dimension::Compare(c) if !c.has_percent() => {
            let (px, rem, pct) = c.linear_px_rem_percent()?;
            debug_assert_eq!(pct, 0.0);
            TranslateLength::rem(px, rem)
        }
        _ => None,
    }
}

/// `perspective`: `none` (0) or a nonnegative length in px.
pub fn perspective(text: &str) -> Option<f32> {
    let t = text.trim();
    if t.eq_ignore_ascii_case("none") {
        return Some(0.0);
    }
    parse_pixel_length(t).filter(|n| *n >= 0.0)
}

/// `font-stretch` (CSS Fonts 4 §2.4) as a percentage of normal width: a
/// nonnegative `<percentage>` or one of the nine keywords.
pub fn font_stretch(text: &str) -> Option<f32> {
    let t = text.trim();
    if let Some(n) = t.strip_suffix('%') {
        return super::parse_css_number(n)
            .and_then(|_| exact_num::parse_f32(n).ok())
            .filter(|n| n.is_finite() && *n >= 0.0);
    }
    const KEYWORDS: [(&str, f32); 9] = [
        ("ultra-condensed", 50.0),
        ("extra-condensed", 62.5),
        ("condensed", 75.0),
        ("semi-condensed", 87.5),
        ("normal", 100.0),
        ("semi-expanded", 112.5),
        ("expanded", 125.0),
        ("extra-expanded", 150.0),
        ("ultra-expanded", 200.0),
    ];
    KEYWORDS
        .iter()
        .find(|(k, _)| t.eq_ignore_ascii_case(k))
        .map(|(_, v)| *v)
}

/// The `f32` rows that take CSS text or a range of their own (LLP 1077):
/// `rotate`'s angle, `translate`'s z and `perspective` (D8), a symbol's
/// value (D11), `-webkit-text-stroke`'s width (D7) and `font-stretch`
/// (LLP 1019 D8). `None` for any other row, which the plain number parse
/// takes.
pub(crate) fn f32_row(
    value: &super::StyleValue,
    style: crate::StyleId,
) -> Option<Result<f32, crate::error::StyleValueError>> {
    use super::StyleValue;
    use crate::error::StyleValueError;
    use crate::StyleId;
    let wrong = |expected| Err(StyleValueError::WrongKind { style, expected });
    Some(match (style, value) {
        (StyleId::Rotate, StyleValue::Text(t)) => rotate(t).map(|(_, deg)| deg).map_or_else(
            || wrong("an angle, and optionally an axis: `x`, `y`, `z` or three numbers"),
            Ok,
        ),
        (StyleId::Perspective, StyleValue::Text(t)) => {
            perspective(t).map_or_else(|| wrong("`none` or a nonnegative length"), Ok)
        }
        (StyleId::Perspective, StyleValue::Number(n)) if n.is_nan() || *n < 0.0 => {
            wrong("`none` or a nonnegative length")
        }
        (StyleId::SymbolValue, StyleValue::Text(t)) if t.trim().eq_ignore_ascii_case("none") => {
            Ok(-1.0)
        }
        (StyleId::SymbolValue, StyleValue::Number(n)) if (0.0..=1.0).contains(n) || *n == -1.0 => {
            Ok(*n as f32)
        }
        (StyleId::SymbolValue, _) => wrong("`none` or a number from 0 to 1"),
        (StyleId::TextStrokeWidth, StyleValue::Number(n))
            if (*n as f32).is_finite() && *n >= 0.0 =>
        {
            Ok(*n as f32)
        }
        (StyleId::TextStrokeWidth, StyleValue::Text(t)) => super::stroke::parse(t)
            .map(|(w, _)| w)
            .map_err(|reason| StyleValueError::BadTextStroke { style, reason }),
        (StyleId::TextStrokeWidth, _) => wrong("a nonnegative width in px"),
        // @ref LLP 1019 D8 — CSS Fonts 4 §2.4: a nonnegative percentage or a
        // keyword, never a bare number.
        (StyleId::FontStretch, StyleValue::Percent(p)) if (*p as f32).is_finite() && *p >= 0.0 => {
            Ok(*p as f32)
        }
        (StyleId::FontStretch, StyleValue::Text(t)) => font_stretch(t).map_or_else(
            || wrong("a nonnegative percentage or a keyword such as `condensed`"),
            Ok,
        ),
        (StyleId::FontStretch, _) => {
            wrong("a nonnegative percentage or a keyword such as `condensed`")
        }
        // @ref LLP 1057.001.000 D1 — a zoom, as CSS `zoom` takes one: a
        // number or a percentage of 1, above 0.
        (StyleId::MinZoom | StyleId::MaxZoom, StyleValue::Number(n))
            if (*n as f32).is_finite() && *n > 0.0 =>
        {
            Ok(*n as f32)
        }
        (StyleId::MinZoom | StyleId::MaxZoom, StyleValue::Percent(p))
            if ((*p / 100.0) as f32).is_finite() && *p > 0.0 =>
        {
            Ok((*p / 100.0) as f32)
        }
        (StyleId::MinZoom | StyleId::MaxZoom, _) => wrong("a number or a percentage above 0"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_stretch_percentage_is_one_css_token() {
        // A `<percentage>` is one token: no space before `%`, and a number's
        // `.` needs a digit after it (CSS Syntax 3 §4.3.3, §4.3.12).
        assert_eq!(font_stretch("62.5%"), Some(62.5));
        assert_eq!(font_stretch(".5e2%"), Some(50.0));
        assert_eq!(font_stretch("condensed"), Some(75.0));
        for bad in ["50 %", "50.%", "50\t%", "-1%", "infinity%"] {
            assert_eq!(font_stretch(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn axes_that_collapse_in_kernel_storage_are_refused() {
        for axis in ["1e-50 0 0", "0 -1e-50 0", "0 0 -1e-50"] {
            assert_eq!(rotate(&format!("{axis} 90deg")), None);
            assert_eq!(RotateAxis::parse(&format!("{axis} 90deg")), None);
            assert_eq!(RotateAxis::parse(axis), None);
        }
        for text in ["1e-20 0 0 90deg", "0 0 -1e-20 90deg", "1e-50 1 0 90deg"] {
            let (axis, angle) = rotate(text).unwrap();
            assert_ne!(axis, [0.; 3]);
            let axis = RotateAxis(axis);
            assert_eq!(RotateAxis::parse(&axis.css()), Some(axis));
            assert_eq!(
                rotate(&format!("{} {angle}deg", axis.css())),
                Some((axis.0, angle))
            );
        }
    }

    #[test]
    fn rotate_takes_css_forms_and_splits_into_axis_and_angle() {
        assert_eq!(rotate("45deg"), Some(([0.0, 0.0, 1.0], 45.0)));
        assert_eq!(rotate("x 0.25turn"), Some(([1.0, 0.0, 0.0], 90.0)));
        assert_eq!(rotate("30deg y"), Some(([0.0, 1.0, 0.0], 30.0)));
        assert_eq!(rotate("1 1 0 10deg"), Some(([1.0, 1.0, 0.0], 10.0)));
        assert_eq!(rotate("90deg 1 0 0"), Some(([1.0, 0.0, 0.0], 90.0)));
        // A unitless first number is an axis component, not an angle.
        assert_eq!(rotate("0 0 0 45"), None);
        assert_eq!(rotate("1e-50 0 0 90"), None);
        assert_eq!(rotate("none"), Some(([0.0, 0.0, 1.0], 0.0)));
        assert_eq!(rotate("12"), Some(([0.0, 0.0, 1.0], 12.0)));
        assert_eq!(rotate("w 10deg"), None);
        assert_eq!(rotate("0 0 0 10deg"), None);
        assert_eq!(RotateAxis::parse("y 30deg").unwrap().css(), "y");
        assert!(RotateAxis::parse("y 30deg").unwrap().is_3d());
        // The wire form round-trips, including the authored sign.
        for text in ["y 30deg", "1 1 0 10deg", "x 1turn", "0 0 -1 30deg"] {
            let a = RotateAxis::parse(text).unwrap();
            assert_eq!(RotateAxis::parse(&a.css()), Some(a), "{text}");
        }
        assert_eq!(
            RotateAxis::parse("0 0 -1 30deg").unwrap().0,
            [0.0, 0.0, -1.0]
        );
        let mut s = crate::StyleProps::default();
        s.set_dynamic(
            crate::StyleId::Rotate,
            &crate::StyleValue::Text("0 0 -1 30deg".into()),
        )
        .unwrap();
        assert_eq!(s.rotate, 30.0);
        assert_eq!(
            translation("10px 20px 30px", false).ok().map(|t| t.z),
            Some(TranslateLength::Points(30.0))
        );
        assert_eq!(
            translation("10px", false).ok().map(|t| t.z),
            Some(TranslateLength::Points(0.0))
        );
        assert_eq!(perspective("none"), Some(0.0));
        assert_eq!(perspective("800px"), Some(800.0));
        assert_eq!(perspective("-1px"), None);
    }

    #[test]
    fn translate_takes_math_functions_of_px_rem_and_a_percentage() {
        let env16 = crate::Env::default();
        let v = |x, y| Vec2 { x, y };
        let px_of = |t: Translation| v(t.axes[0].px(&env16), t.axes[1].px(&env16));
        let t = |text| translation(text, false).ok().map(|t| (px_of(t), t.percent));
        assert_eq!(
            t("calc(50% - 12px) calc(-100% + 4px)"),
            Some((v(-12.0, 4.0), v(50.0, -100.0)))
        );
        assert_eq!(t("calc(10px * 2) 50%"), Some((v(20.0, 0.0), v(0.0, 50.0))));
        assert_eq!(
            t("calc((50% + 1in) / 2)"),
            Some((v(48.0, 0.0), v(25.0, 0.0)))
        );
        assert_eq!(t("max(4px, 2px)"), Some((v(4.0, 0.0), v(0.0, 0.0))));
        assert_eq!(
            t("calc(50%) 0 calc(2px + 3px)"),
            Some((v(0.0, 0.0), v(50.0, 0.0)))
        );
        assert_eq!(
            translation("calc(50%) 0 calc(2px + 3px)", false)
                .ok()
                .map(|t| t.z),
            Some(TranslateLength::Points(5.0))
        );
        // rem alone and in calc() with px and percentage, plus z in rem.
        let rem = |px, rem| TranslateLength::Rem { px, rem };
        let parsed = translation("calc(1rem - 4px) 0px", false).unwrap();
        assert_eq!(parsed.axes, [rem(-4.0, 1.0), TranslateLength::Points(0.0)]);
        assert_eq!(parsed.percent, v(0.0, 0.0));
        let parsed = translation("calc(50% + 1rem - 4px) -1.5rem calc(2rem - 6px)", false).unwrap();
        assert_eq!(parsed.axes, [rem(-4.0, 1.0), rem(0.0, -1.5)]);
        assert_eq!(parsed.percent, v(50.0, 0.0));
        assert_eq!(parsed.z, rem(-6.0, 2.0));
        let parsed = translation("calc(1rem + 50%)", false).unwrap();
        assert_eq!(parsed.axes, [rem(0.0, 1.0), TranslateLength::Points(0.0)]);
        assert_eq!(parsed.percent, v(50.0, 0.0));
        let parsed = translation("calc(2 * (1rem - 4px)) 0rem", false).unwrap();
        assert_eq!(parsed.axes, [rem(-8.0, 2.0), TranslateLength::Points(0.0)]);
        let parsed = translation("calc(1rem - 1rem) calc(1rem + 4px - 1rem)", false).unwrap();
        assert_eq!(
            parsed.axes,
            [TranslateLength::Points(0.0), TranslateLength::Points(4.0)]
        );
        // f64 coefficients preserve exact cancellation before narrowing once to f32.
        let cancel = translation("calc(1048576rem - 16777217px) 0px", false).unwrap();
        assert_eq!(
            cancel.axes[0],
            TranslateLength::Rem {
                px: -16777217.0,
                rem: 1048576.0,
            }
        );
        assert_eq!(cancel.axes[0].px(&env16), -1.0);
        let env24 = crate::Env {
            root_font_size: 24.0,
            ..env16.clone()
        };
        assert_eq!(cancel.axes[0].px(&env24), 8_388_607.0);
        // :active translate accepts rem and calc() of rem, px and percentage, strictly 2D.
        let pressed = translation("calc(1rem - 4px) calc(50% + 0.5rem)", true).unwrap();
        assert_eq!(pressed.axes, [rem(-4.0, 1.0), rem(0.0, 0.5)]);
        assert_eq!(pressed.percent, v(0.0, 50.0));
        assert_eq!(pressed.z, TranslateLength::Points(0.0));
        // What linear px + rem + percentage or single-viewport + percentage rows cannot hold,
        // multi-byte UTF-8, and z's percentage or viewport unit.
        for refused in [
            "calc(10cqw)",
            "calc(50vh - 12px)",
            "calc(50vh + 0px)",
            "calc(1rem + 1vw)",
            "calc(10vw + 20vh)",
            "min(10vh, 20vw)",
            "min(10vh, 20px)",
            "min(calc(10vh + 0px), 20vh)",
            "min(1rem, 20px)",
            "clamp(8px, 1rem, 24px)",
            "max(10px, 50%)",
            "env(safe-area-inset-top)",
            "calc(50% * 50%)",
            "calc(1rem / 0)",
            "calc(1vh / 0)",
            "calc(0vh / 0)",
            "1e38rem",
            "1e39vh",
            "1.rem",
            "1.vh",
            "rem",
            "vh",
            "1💡",
            "éé",
            "0 0 éé",
            "1🎉",
            "0 0 50vh",
            "0 0 calc(50vh)",
            "0 0 calc(10% + 1px)",
            "0 0 calc(0% + 1rem)",
            "0 0 0 0",
        ] {
            assert_eq!(t(refused), None, "{refused}");
            assert!(translation(refused, true).is_err(), "press: {refused}");
        }
        let mut s = crate::StyleProps::default();
        s.set_dynamic(
            crate::StyleId::TranslatePercent,
            &crate::StyleValue::Text("calc(50% - 12px) 0".into()),
        )
        .unwrap();
        assert_eq!(s.translate_percent, v(50.0, 0.0));
    }

    #[test]
    fn the_fast_px_parse_matches_the_full_one() {
        let mut tokens = vec![
            "0px",
            "-0px",
            "12.5px",
            "-345.678px",
            "999999999px",
            "1000000000px",
            "1.2345px",
            "1e2px",
            ".5px",
            "+5px",
            "10PX",
            "1.px",
            "-px",
            "px",
        ]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
        // Thousandths, which the fast parse takes, each compared below.
        let generated = (0..20_000)
            .map(|i| format!("{}px", (i * 7_919 - 50_000_000) as f64 / 1000.))
            .collect::<Vec<_>>();
        for t in &generated {
            assert!(parse_px_fast(t).is_some(), "{t}");
        }
        tokens.extend(generated);
        for t in &tokens {
            if let Some(fast) = parse_px_fast(t) {
                assert_eq!(
                    Some(fast.to_bits()),
                    parse_pixel_length(t).map(f32::to_bits),
                    "{t}"
                );
            }
        }
        let v = |x, y| Vec2 { x, y };
        assert_eq!(
            translation("+5px 25%", false)
                .ok()
                .map(|t| (t.axes, t.percent)),
            Some((
                [TranslateLength::Points(5.0), TranslateLength::Points(0.0)],
                v(0.0, 25.0)
            ))
        );
        assert_eq!(
            translation("10px 20px -4.5px", false).ok().map(|t| t.z),
            Some(TranslateLength::Points(-4.5))
        );
        assert!(translation("10px 20px 30px 40px", false).is_err());
        assert!(translation("10px\u{a0}20px", false).is_err());
    }

    #[test]
    fn translate_rows_share_one_reader() {
        let non_press = [
            StyleId::Translate,
            StyleId::TranslatePercent,
            StyleId::TranslateZ,
        ];
        let press = [StyleId::PressTranslate, StyleId::PressTranslatePercent];
        let all = [
            StyleId::Translate,
            StyleId::TranslatePercent,
            StyleId::TranslateZ,
            StyleId::PressTranslate,
            StyleId::PressTranslatePercent,
        ];

        // Lone relative tokens must not be intercepted by `relative::prepare`
        // before the translate reader runs; every row reports its own StyleId
        // and translate's diagnostic.
        for text in [
            "50cqw",
            "50cqh",
            "50cqi 0",
            "calc(50cqw)",
            "calc(50vh - 12px)",
            "calc(50vh + 1rem)",
            "calc(10vw + 20vh)",
            "calc(50vh + 0px)",
            "min(10vh, 20vw)",
            "1em",
            "1em 0",
            "1ch",
            "1lh",
            "-exact-hairline",
            "bogus",
            "10px bogus",
            "none",
            "",
        ] {
            for id in all {
                let mut s = crate::StyleProps::default();
                let err = s
                    .set_dynamic(id, &StyleValue::Text(text.into()))
                    .expect_err(&format!("{id:?} should refuse {text:?}"));
                match err {
                    StyleValueError::WrongKind { style, expected } => {
                        assert_eq!(style, id, "{id:?} on {text:?}");
                        assert!(
                            !expected.contains("no length") && !expected.contains("relative units"),
                            "{id:?} on {text:?} hit relative::prepare: {expected}"
                        );
                        if press.contains(&id) {
                            assert_eq!(expected, PRESS_TRANSLATE_EXPECTED, "{id:?} on {text:?}");
                            assert!(
                                expected.contains("x and optional y")
                                    && !expected.contains("optional z")
                                    && !expected.contains("z length"),
                                "{id:?} on {text:?} must describe 2D press lengths: {expected}"
                            );
                        } else {
                            assert_eq!(expected, TRANSLATE_EXPECTED, "{id:?} on {text:?}");
                        }
                    }
                    other => panic!("unexpected error for {id:?} on {text:?}: {other:?}"),
                }
            }
        }

        // All three non-press rows must reject invalid x/y/z inputs together
        // (previously `TranslateZ` skipped validating x and y).
        for text in [
            "10px bogus 20px",
            "0 0 10%",
            "0 0 calc(10% + 1px)",
            "10px 20px 30px 40px",
        ] {
            let mut expecteds = Vec::new();
            for id in non_press {
                let mut s = crate::StyleProps::default();
                let err = s
                    .set_dynamic(id, &StyleValue::Text(text.into()))
                    .expect_err(&format!("{id:?} should refuse {text:?}"));
                match err {
                    StyleValueError::WrongKind { style, expected } => {
                        assert_eq!(style, id, "{id:?} on {text:?}");
                        expecteds.push(expected);
                    }
                    other => panic!("unexpected error for {id:?} on {text:?}: {other:?}"),
                }
            }
            assert_eq!(expecteds[0], expecteds[1], "mismatch on {text:?}");
            assert_eq!(expecteds[1], expecteds[2], "mismatch on {text:?}");
        }

        // Press rows are strictly 2D and keep main's press refusal.
        for text in ["0 0 0", "4px 4px 8px", "calc(10px + 5%) 0 8px"] {
            for id in press {
                let mut s = crate::StyleProps::default();
                let err = s
                    .set_dynamic(id, &StyleValue::Text(text.into()))
                    .expect_err(&format!("{id:?} should refuse {text:?}"));
                match err {
                    StyleValueError::WrongKind { style, expected } => {
                        assert_eq!(style, id, "{id:?} on {text:?}");
                        assert!(expected.contains("a press is a 2D offset"), "{expected}");
                    }
                    other => panic!("unexpected error for {id:?} on {text:?}: {other:?}"),
                }
            }
        }
        for text in [
            "4px 4px",
            "1rem",
            "1rem 0px",
            "calc(1rem - 4px) 0px",
            "calc(50% + 1rem - 4px) 0.5rem",
            "min(50%)",
            "max(1px, 2px)",
            "-50%",
        ] {
            for id in press {
                let mut s = crate::StyleProps::default();
                assert!(
                    s.set_dynamic(id, &StyleValue::Text(text.into())).is_ok(),
                    "{id:?} should accept {text:?}"
                );
            }
        }
        // Invariant I3 with rem: Translate retains axes, TranslatePercent retains none, TranslateZ retains z.
        let mut s = crate::StyleProps::default();
        let text = StyleValue::Text("calc(50% + 1rem - 4px) 0.5rem calc(2rem - 6px)".into());
        for id in non_press {
            s.set_dynamic(id, &text).unwrap();
        }
        assert_eq!(s.translate, Vec2 { x: 12.0, y: 8.0 });
        assert_eq!(s.translate_percent, Vec2 { x: 50.0, y: 0.0 });
        assert_eq!(s.translate_z, 26.0);
        assert_eq!(
            s.relative.get_spec(StyleId::Translate),
            Some(&LengthSpec::Translate([
                TranslateLength::Rem { px: -4.0, rem: 1.0 },
                TranslateLength::Rem { px: 0.0, rem: 0.5 },
            ]))
        );
        assert!(s.relative.get_spec(StyleId::TranslatePercent).is_none());
        assert_eq!(
            s.relative.get_spec(StyleId::TranslateZ),
            Some(&LengthSpec::TranslateZ(TranslateLength::Rem {
                px: -6.0,
                rem: 2.0,
            }))
        );

        // Non-text forms project to each row identically.
        let mut s = crate::StyleProps::default();
        for id in all {
            s.set_dynamic(id, &StyleValue::Percent(-50.0)).unwrap();
        }
        assert_eq!(s.translate, Vec2 { x: 0.0, y: 0.0 });
        assert_eq!(s.translate_percent, Vec2 { x: -50.0, y: 0.0 });
        assert_eq!(s.translate_z, 0.0);
        assert_eq!(s.press_translate, Vec2 { x: 0.0, y: 0.0 });
        assert_eq!(s.press_translate_percent, Vec2 { x: -50.0, y: 0.0 });
    }

    #[test]
    fn percent_and_z_rows_stay_sole_holders() {
        let mut s = crate::StyleProps::default();
        for id in [
            StyleId::Translate,
            StyleId::TranslatePercent,
            StyleId::TranslateZ,
        ] {
            s.set_dynamic(id, &StyleValue::Text("calc(50% - 12px) 4px 8px".into()))
                .unwrap();
        }
        assert_eq!(s.translate, Vec2 { x: -12.0, y: 4.0 });
        assert_eq!(s.translate_percent, Vec2 { x: 50.0, y: 0.0 });
        assert_eq!(s.translate_z, 8.0);

        s.set_dynamic(StyleId::TranslatePercent, &StyleValue::Vec2(65.0, 0.0))
            .unwrap();
        s.set_dynamic(StyleId::TranslateZ, &StyleValue::Number(20.0))
            .unwrap();
        assert_eq!(s.translate, Vec2 { x: -12.0, y: 4.0 });
        assert_eq!(s.translate_percent, Vec2 { x: 65.0, y: 0.0 });
        assert_eq!(s.translate_z, 20.0);
        for id in [
            StyleId::Translate,
            StyleId::TranslatePercent,
            StyleId::TranslateZ,
        ] {
            assert!(s.relative.get_spec(id).is_none());
        }
    }

    #[test]
    fn kernel_and_motion_translate_parsers_agree() {
        let envs = [
            crate::Env {
                root_font_size: 16.0,
                viewport_width: 400.0,
                viewport_height: 200.0,
                ..crate::Env::default()
            },
            crate::Env {
                root_font_size: 24.0,
                viewport_width: 800.0,
                viewport_height: 600.0,
                ..crate::Env::default()
            },
            crate::Env {
                root_font_size: 16.005,
                viewport_width: 390.0,
                viewport_height: 844.0,
                ..crate::Env::default()
            },
            crate::Env {
                root_font_size: 100.0,
                viewport_width: 0.0,
                viewport_height: 0.0,
                ..crate::Env::default()
            },
        ];
        for text in [
            "0",
            "10px 20px",
            "1rem 0px",
            "50vw",
            "0 50vh",
            "50svw -25svh",
            "10lvw 20lvh",
            "10dvw 20dvh",
            "10vmin 20vmax",
            "0vw -0vh",
            "1rem 50vh",
            "10% 50vh 2rem",
            "calc(50svh - 25%) calc(10dvh + 50%)",
            "calc(0.1vh) calc(50vh * 2)",
            "calc(10vh - 10vh) calc(10vh - 10vh + 25%)",
            "min(10vh, 20vh) max(10svw, 20svw)",
            "clamp(none, 50vh, 20vh) clamp(10vw, 5vw, 20vw)",
            "calc(10v\\68 + 25%) 0",
            "calc(50vh",
            "calc(1rem - 4px) 0px",
            "calc(min(1rem, 2rem) - 4px) 0px",
            "min(8px, 16px) max(1rem, 2rem)",
            "clamp(none, 1rem, 2rem) clamp(4px, 12px, 8px)",
            "calc(50% + 1rem - 4px) -0.5rem calc(2rem - 6px)",
            "calc(1048576rem - 16777217px) 0px",
            "calc(1rem - 1rem) calc(1rem + 4px - 1rem)",
            "calc(2 * (1rem - 4px)) 0rem",
            "calc(1ch + 4px) calc(1lh - 2px)",
            "calc(/* c */ 1rem - 4px) 25%",
            "/*a*/calc(1rem)/*b*/ 0",
            "calc(1r\\65m - 4px) 0px",
            "c\\61lc(1r\\65 m - 4p\\78)",
            "calc(1\\6ch + 1rem)",
            "calc(1rem - 4px",
            "10px calc(1rem - 4px",
            "min(1rem, 2rem",
            "clamp(n\\6fne, 1rem, none",
            "calc(1px / 0)",
            "calc(-1px / 0)",
            "calc(0px / 0)",
            "calc(1e40px)",
            "calc(1e400px)",
            "0 0 calc(1px / 0)",
            "min(50%)",
            // Refused cases
            "calc(1rem - 4px))",
            "calc(1rem + 1px / 0)",
            "calc(50% + 1px / 0)",
            "calc(1% / 0)",
            "calc(1px\\ - 1px)",
            "calc(1px\\\n + 1px)",
            "min(1rem,",
            "10",
            "1e-400",
            "1.px",
            "1.rem",
            "1.vh",
            "1💡",
            "éé",
            "0 0 éé",
            "2em",
            "10cqw",
            "calc(50cqw)",
            "calc(50vh - 12px)",
            "calc(50vh + 0px)",
            "calc(50vh + 1rem)",
            "calc(10vw + 20vh)",
            "min(10vh, 20vw)",
            "min(10vh, 20px)",
            "min(calc(10vh + 0px), 20vh)",
            "calc(1vh / 0)",
            "calc(0vh / 0)",
            "1e39vh",
            "0 0 50vh",
            "0 0 calc(50vh)",
            "min(1rem, 20px)",
            "clamp(8px, 1rem, 24px)",
            "max(10px, 50%)",
            "min(10%, 20%)",
            "min(calc(1rem + 0px), 2rem)",
            "clamp(none, 10%, none)",
            "calc(1rem / 0)",
            "1e38rem",
            "0 0 calc(0% + 1px)",
            "0 0 calc(0% + 1rem)",
            "none",
            "inherit",
            "10px\u{a0}20px",
        ] {
            let k = translation(text, false).ok();
            for env in &envs {
                let m = exact_motion::length::translate_with_env_info(
                    text,
                    true,
                    Some(f64::from(env.root_font_size)),
                    Some((
                        f64::from(env.viewport_width),
                        f64::from(env.viewport_height),
                    )),
                );
                assert_eq!(
                    k.is_some(),
                    m.is_some(),
                    "{text:?} @ {} ({}x{})",
                    env.root_font_size,
                    env.viewport_width,
                    env.viewport_height
                );
                if let (Some(kt), Some((mv, flags))) = (k, m) {
                    assert_eq!(
                        mv.x as f32,
                        kt.axes[0].px(env),
                        "x {text:?} @ {} ({}x{})",
                        env.root_font_size,
                        env.viewport_width,
                        env.viewport_height
                    );
                    assert_eq!(
                        mv.y as f32,
                        kt.axes[1].px(env),
                        "y {text:?} @ {} ({}x{})",
                        env.root_font_size,
                        env.viewport_width,
                        env.viewport_height
                    );
                    assert_eq!(mv.z as f32, kt.percent.x, "px {text:?}");
                    assert_eq!(mv.w as f32, kt.percent.y, "py {text:?}");
                    assert_eq!(
                        flags & exact_motion::length::READS_REM != 0,
                        kt.axes.iter().any(|a| a.reads_rem()),
                        "reads_rem {text:?}"
                    );
                    assert_eq!(
                        flags & exact_motion::length::READS_VIEWPORT != 0,
                        kt.axes.iter().any(|a| a.reads_viewport()),
                        "reads_viewport {text:?}"
                    );
                }
            }
        }
    }
}
