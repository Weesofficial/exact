//! CSS `background-image`: `none`, or up to four layers of
//! `linear-gradient()`, `radial-gradient()` and `conic-gradient()` (CSS
//! Images 3 §3, Images 4 §3.3). @ref LLP 1066, LLP 1077 D5
//!
//! Percentage stops are fixed up when parsed; length stops at paint time, so the row
//! holds what every host paints and `css()` is canonical. Geometry depends on
//! the box, so it is resolved by the host at paint time through
//! [`Gradient::geometry`]; a colour may be a `light-dark()` pair, resolved per
//! appearance like any colour row (LLP 1034).

pub use crate::style::wide::Lookup;
use crate::style::{Color, ColorValue};
use exact_motion::word::{split_top_level, strip_unit};
use exact_num::{css_f32, css_f64, is_css_number};
pub use exact_schema::gradient::{Extent, Length, RadialSize, StopUnit};
use std::fmt::Write as _;

/// Most stops one gradient takes: a bound on what crosses to a native host.
pub const MAX_STOPS: usize = 64;

/// The row: `none` (the initial value, no layers) or gradient layers, the
/// first painted on top, as CSS paints them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BackgroundImage(Vec<Gradient>);

/// Most layers one `background-image` takes (LLP 1077 D5).
pub const MAX_LAYERS: usize = 4;

/// One gradient.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    /// Repeat from the first stop to the last (linear gradients only).
    pub repeating: bool,
    /// Linear or radial, and how it is placed in the box.
    pub kind: GradientKind,
    /// At least two; percentage-only lists are fixed up, lengths await the box.
    pub stops: Vec<Stop>,
    /// `in <space> [<method> hue]`, as written (LLP 1100 D2).
    pub interpolation: Option<exact_color::Interpolation>,
}

/// A colour stop, positioned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    /// The colour, possibly a `light-dark()` pair.
    pub color: ColorValue,
    /// Position in `unit`, along the gradient line (linear) or ray (radial).
    pub at: f32,
    /// The authored unit; omitted stops need the box when mixed with lengths.
    pub unit: StopUnit,
}

impl Stop {
    fn place(&mut self) -> (&mut f32, &mut StopUnit) {
        (&mut self.at, &mut self.unit)
    }
}

/// The gradient's shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GradientKind {
    /// `linear-gradient()`: CSS degrees (0 is up, clockwise), or the magic
    /// corner of `to <corner>`, whose angle depends on the box.
    Linear(Direction),
    /// `conic-gradient()` (LLP 1077 D5): stops around a centre, from an
    /// angle (CSS degrees: 0 is up, clockwise); stop positions are
    /// fractions of the turn.
    Conic {
        /// `from <angle>`, degrees.
        from: f32,
        /// `at <position>`: horizontal, vertical.
        at: [Length; 2],
    },
    /// `radial-gradient()`: a circle or an ellipse sized by an extent
    /// keyword or explicit radii, centred at a position in the box.
    Radial {
        /// `circle`, else `ellipse`.
        circle: bool,
        /// How far the ending shape reaches.
        size: RadialSize,
        /// Its centre: horizontal, vertical.
        at: [Length; 2],
    },
}

/// A linear gradient's direction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Direction {
    /// Degrees; `to <side>` is one of 0, 90, 180, 270.
    Angle(f32),
    /// `to <corner>`: right (else left), bottom (else top).
    Corner {
        /// `right`, else `left`.
        right: bool,
        /// `bottom`, else `top`.
        bottom: bool,
    },
}

impl Direction {
    /// The unit direction, or the signs for a corner whose angle awaits the box.
    pub fn axis(self) -> ([f32; 2], bool) {
        match self {
            Self::Angle(deg) => {
                let (sin, cos) = deg.to_radians().sin_cos();
                ([sin, -cos], false)
            }
            Self::Corner { right, bottom } => (
                [if right { 1. } else { -1. }, if bottom { 1. } else { -1. }],
                true,
            ),
        }
    }
}

/// Where a gradient sits in a box of a given size, in the box's coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Geometry {
    /// Stop 0% at `start`, 100% at `end`; colours extend past both.
    Linear {
        /// The 0% point.
        start: (f32, f32),
        /// The 100% point.
        end: (f32, f32),
    },
    /// Stops around `center`, stop 0% at `from` degrees (CSS's: 0 is up,
    /// clockwise), 100% a full turn on.
    Conic {
        /// The centre.
        center: (f32, f32),
        /// Where the turn starts, degrees.
        from: f32,
    },
    /// Stop 0% at `center`, 100% on the ellipse of `radii`; the last colour
    /// fills beyond it.
    Radial {
        /// The centre.
        center: (f32, f32),
        /// Horizontal and vertical radii (equal for a circle).
        radii: (f32, f32),
    },
}

/// The grammar, once linked ([`link`]). Only a wasm artifact reads it.
#[cfg(target_arch = "wasm32")]
static LINKED: std::sync::OnceLock<fn(&str) -> Option<BackgroundImage>> =
    std::sync::OnceLock::new();

/// Link `background-image`'s gradient grammar (LLP 1047 D2, linked by use):
/// ~3 KiB of a web core that none of Caltrain, RealWorld or the video player
/// paints with. A web artifact links it when its plan binds the row, and a
/// plan that binds it unlinked is refused at boot (D6), so an unlinked
/// artifact never parses one. Native artifacts and the compiler parse
/// without it.
pub fn link() {
    #[cfg(target_arch = "wasm32")]
    let _ = LINKED.set(|css| BackgroundImage::check(css).ok());
}

impl BackgroundImage {
    /// The row's parse, as every codec's: `None` for anything not drawn.
    /// On the web, once linked ([`link`]).
    pub fn parse(css: &str) -> Option<Self> {
        #[cfg(target_arch = "wasm32")]
        return LINKED.get().and_then(|parse| parse(css));
        #[cfg(not(target_arch = "wasm32"))]
        Self::check(css).ok()
    }

    /// The parse with the reason a value is refused, for the compiler to say.
    pub fn check(css: &str) -> Result<Self, &'static str> {
        let css = css.trim();
        if css.eq_ignore_ascii_case("none") {
            return Ok(Self(Vec::new()));
        }
        let mut layers = [""; MAX_LAYERS];
        let mut count = 0usize;
        for piece in split_top_iter(css, ',') {
            if count == MAX_LAYERS {
                return Err("at most four background layers");
            }
            layers[count] = piece;
            count += 1;
        }
        let mut out = Vec::with_capacity(count);
        for &layer in &layers[..count] {
            out.push(one_gradient(layer)?);
        }
        Ok(Self(out))
    }

    /// The parse for `mask-image` (LLP 1077 D2): one layer only.
    pub fn check_mask(css: &str) -> Result<Self, &'static str> {
        let image = Self::check(css)?;
        if image.0.len() > 1 {
            return Err("one gradient as a mask: several mask layers are not implemented");
        }
        Ok(image)
    }

    /// The first (topmost) layer, or `None` for `none`.
    pub fn gradient(&self) -> Option<&Gradient> {
        self.0.first()
    }

    /// Every layer, the first on top.
    pub fn layers(&self) -> &[Gradient] {
        &self.0
    }

    /// Canonical CSS: stop positions explicit, colours as `#rrggbbaa` or
    /// `light-dark()` of two, layers by commas.
    pub fn css(&self) -> String {
        self.text(ColorText::Css)
    }

    /// The wire form: [`Self::css`], with every reference kept (LLP 1095 D1).
    pub fn wire(&self) -> String {
        self.text(ColorText::Wire)
    }

    fn text(&self, mode: ColorText) -> String {
        if self.0.is_empty() {
            return "none".into();
        }
        let mut out = String::with_capacity(self.0.len() * 64);
        for (i, g) in self.0.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            g.write_text(&mut out, mode);
        }
        out
    }
}

/// Why a value naming one of the [`REFUSED`] functions anywhere is not
/// painted: what the literal text of a computed value already says.
pub fn refused_function(css: &str) -> Option<&'static str> {
    let bytes = css.as_bytes();
    if !bytes.contains(&b'(') {
        return None;
    }
    for &(prefix, why) in &REFUSED {
        let p = prefix.as_bytes();
        if bytes.len() < p.len() {
            continue;
        }
        for i in 0..=bytes.len() - p.len() {
            if bytes[i..i + p.len()].eq_ignore_ascii_case(p)
                && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'-'))
            {
                return Some(why);
            }
        }
    }
    None
}

/// One `*-gradient()` call.
fn one_gradient(css: &str) -> Result<Gradient, &'static str> {
    let css = css.trim();
    for &(prefix, why) in &REFUSED {
        if starts_with_ascii_ci(css, prefix) {
            return Err(why);
        }
    }
    let open = css.find('(').ok_or(EXPECTED)?;
    let close = matching(css, open).ok_or(EXPECTED)?;
    if !css[close + 1..].trim().is_empty() {
        return Err(EXPECTED);
    }
    let mut args = split_top_iter(&css[open + 1..close], ',');
    let first_arg = args.next().unwrap_or("");
    // `in …` may precede or follow the shape.
    let mut words = collect_words(first_arg);
    let mut interpolation = None;
    if let Some(i) = words
        .as_slice()
        .iter()
        .position(|w| w.eq_ignore_ascii_case("in"))
    {
        let (how, n) = exact_color::Interpolation::parse(&words.as_slice()[i..]).ok_or(
            "`in` names a color space to interpolate in, as `in oklch` or `in oklch longer hue`",
        )?;
        interpolation = Some(how);
        words.remove_range(i, i + n);
    }
    let name = &css[..open];
    let repeating = name.eq_ignore_ascii_case("repeating-linear-gradient");
    let (kind, first) = if repeating || name.eq_ignore_ascii_case("linear-gradient") {
        linear_prelude_words(words.as_slice())?
    } else if name.eq_ignore_ascii_case("radial-gradient") {
        radial_prelude_words(words.as_slice())?
    } else if name.eq_ignore_ascii_case("conic-gradient") {
        conic_prelude_words(words.as_slice())?
    } else {
        return Err(EXPECTED);
    };
    if interpolation.is_some() && !first && !words.as_slice().is_empty() {
        return Err("`in` goes with the gradient's shape, before the first color stop");
    }
    let skip_first = first || interpolation.is_some();
    let conic = matches!(kind, GradientKind::Conic { .. });
    let stops = stops((!skip_first).then_some(first_arg), args, conic)?;
    if matches!(kind, GradientKind::Radial { .. })
        && stops.iter().any(|s| s.unit == StopUnit::Px && s.at < 0.0)
    {
        return Err("negative radial length stops are not implemented");
    }
    Ok(Gradient {
        repeating,
        kind,
        stops,
        interpolation,
    })
}

impl Gradient {
    /// Wire text retaining native colour references.
    pub fn wire(&self) -> String {
        self.text(ColorText::Wire)
    }

    /// Canonical CSS of the one gradient.
    pub fn css(&self) -> String {
        self.text(ColorText::Css)
    }

    fn text(&self, mode: ColorText) -> String {
        let mut out = String::with_capacity(32 + self.stops.len() * 20);
        self.write_text(&mut out, mode);
        out
    }

    fn write_text(&self, out: &mut String, mode: ColorText) {
        let position = |out: &mut String, at: &[Length]| {
            for length in at {
                let _ = match length {
                    Length::Px(n) => write!(out, " {}px", exact_num::Shortest32(*n)),
                    Length::Percent(n) => write!(out, " {}%", exact_num::Shortest32(*n)),
                };
            }
        };
        if self.repeating {
            out.push_str("repeating-");
        }
        match self.kind {
            GradientKind::Linear(Direction::Angle(deg)) => {
                let _ = write!(out, "linear-gradient({}deg", exact_num::Shortest32(deg));
            }
            GradientKind::Linear(Direction::Corner { right, bottom }) => {
                let _ = write!(
                    out,
                    "linear-gradient(to {} {}",
                    if bottom { "bottom" } else { "top" },
                    if right { "right" } else { "left" }
                );
            }
            GradientKind::Radial { circle, size, at } => {
                out.push_str("radial-gradient(");
                out.push_str(if circle { "circle" } else { "ellipse" });
                match size {
                    RadialSize::Extent(extent) => {
                        out.push(' ');
                        out.push_str(EXTENTS[extent as usize].0);
                    }
                    RadialSize::Radii(radii) => {
                        position(out, if circle { &radii[..1] } else { &radii })
                    }
                }
                out.push_str(" at");
                position(out, &at);
            }
            GradientKind::Conic { from, at } => {
                let _ = write!(
                    out,
                    "conic-gradient(from {}deg at",
                    exact_num::Shortest32(from)
                );
                position(out, &at);
            }
        }
        if let Some(how) = self.interpolation {
            out.push(' ');
            out.push_str(&how.css());
        }
        for stop in &self.stops {
            out.push_str(", ");
            color_text(out, stop.color, mode);
            match stop.unit {
                StopUnit::Auto => {}
                StopUnit::Percent => {
                    let _ = write!(out, " {}%", exact_num::Shortest32(stop.at));
                }
                StopUnit::Px => {
                    let _ = write!(out, " {}px", exact_num::Shortest32(stop.at));
                }
            }
        }
        out.push(')');
    }

    /// Whether any stop is a `light-dark()` pair: what says an appearance
    /// change must repaint it.
    pub fn is_scheme_aware(&self) -> bool {
        self.stops.iter().any(|s| s.color.is_scheme_aware())
    }

    /// The stops under an appearance, positions as fractions 0–1, the
    /// first at 0 and the last at 1: the end colours repeated where CSS
    /// extends them, so no painter has to (Vello's ramp starts its first
    /// stretch at 0 whatever the first stop's offset).
    pub fn resolved(&self, dark: bool) -> Vec<(f32, Color)> {
        self.resolved_with(dark, &crate::style::wide::wide)
    }

    /// [`resolved`](Self::resolved), each wide stop's colour read through
    /// `wide` (a retained gradient's captured values, LLP 1121 stage 4);
    /// any other colour as ever.
    pub fn resolved_with(&self, dark: bool, wide: Lookup<'_>) -> Vec<(f32, Color)> {
        if let Some(ramp) =
            self.collect_interpolated(dark, wide, |at, c, a| (at, Color::from_linear_srgb(c, a)))
        {
            return ramp;
        }
        let resolve_color = |color: ColorValue| match color {
            ColorValue::Wide(id) => {
                wide(id).map_or(Color::TRANSPARENT, |w| w.fallback().resolve(dark))
            }
            other => other.resolve(dark),
        };
        let pad_start = self.stops.first().is_some_and(|s| s.at / 100.0 > 0.0);
        let pad_end = self.stops.last().is_some_and(|s| s.at / 100.0 < 1.0);
        let mut out =
            Vec::with_capacity(self.stops.len() + usize::from(pad_start) + usize::from(pad_end));
        for s in &self.stops {
            let color = resolve_color(s.color);
            if pad_start && out.is_empty() {
                out.push((0.0, color));
            }
            out.push((s.at / 100.0, color));
        }
        if pad_end {
            if let Some(&(_, c)) = out.last() {
                out.push((1.0, c));
            }
        }
        out
    }

    /// As written; else Oklab when a stop is a modern colour; else sRGB, as
    /// legacy colours interpolate, sampled here when a stop has a missing
    /// component; else `None`, the host's own legacy sRGB ramp.
    pub fn interpolation(&self, dark: bool) -> Option<exact_color::Interpolation> {
        self.interpolation_with(dark, &crate::style::wide::wide)
    }

    fn interpolation_with(
        &self,
        dark: bool,
        wide: Lookup<'_>,
    ) -> Option<exact_color::Interpolation> {
        self.interpolation.or_else(|| {
            let mut any_missing = false;
            for s in &self.stops {
                if let ColorValue::Wide(id) = s.color {
                    if let Some(w) = wide(id) {
                        let is_dark = dark && w.dark.is_some();
                        if w.modern[usize::from(is_dark)] {
                            return Some(exact_color::Interpolation::OKLAB);
                        }
                        if w.half(is_dark).missing.contains(&true) {
                            any_missing = true;
                        }
                    }
                }
            }
            any_missing.then_some(exact_color::Interpolation {
                space: exact_color::MixSpace::Srgb,
                hue: exact_color::HueMethod::Shorter,
            })
        })
    }

    /// The sampled ramp when not legacy sRGB: positions 0–1, extended
    /// linear sRGB and alpha.
    pub fn interpolated(&self, dark: bool) -> Option<Vec<(f32, [f64; 3], f64)>> {
        self.interpolated_with(dark, &crate::style::wide::wide)
    }

    fn interpolated_with(
        &self,
        dark: bool,
        lookup: Lookup<'_>,
    ) -> Option<Vec<(f32, [f64; 3], f64)>> {
        self.collect_interpolated(dark, lookup, |at, v, a| (at, v, a))
    }

    /// The stops of one appearance and the space that they mix in, when not
    /// legacy sRGB: what [`exact_color::ramp`] takes.
    pub fn mixed(&self, dark: bool) -> Option<(exact_color::Interpolation, Vec<Mixed>)> {
        let lookup = &crate::style::wide::wide;
        let stops = self.stops.iter();
        let stops = stops.filter_map(|s| Some((s.at / 100.0, half(s.color, dark, lookup)?)));
        Some((self.interpolation(dark)?, stops.collect()))
    }

    fn collect_interpolated<T>(
        &self,
        dark: bool,
        lookup: Lookup<'_>,
        map: impl FnMut(f32, [f64; 3], f64) -> T,
    ) -> Option<Vec<T>> {
        let how = self.interpolation_with(dark, lookup)?;
        const DUMMY_WIDE: exact_color::Wide = exact_color::Wide {
            space: exact_color::Space::Srgb,
            c: [0.0; 3],
            alpha: 0.0,
            missing: [false; 4],
        };
        let mut inline_stops = [(0.0f32, DUMMY_WIDE); 8];
        let mut inline_len = 0usize;
        let mut heap_stops: Vec<(f32, exact_color::Wide)> = Vec::new();
        for s in &self.stops {
            let Some(w) = half(s.color, dark, lookup) else {
                continue;
            };
            let entry = (s.at / 100.0, w);
            if heap_stops.is_empty() && inline_len < inline_stops.len() {
                inline_stops[inline_len] = entry;
                inline_len += 1;
            } else {
                if heap_stops.is_empty() {
                    heap_stops.reserve(self.stops.len());
                    heap_stops.extend_from_slice(&inline_stops[..inline_len]);
                }
                heap_stops.push(entry);
            }
        }
        let stops: &[(f32, exact_color::Wide)] = if heap_stops.is_empty() {
            &inline_stops[..inline_len]
        } else {
            &heap_stops
        };
        Some(exact_color::ramp::sampled(stops, how, map))
    }

    /// Placement in a `width` × `height` box — CSS's gradient box, the
    /// padding box under the initial `background-origin`.
    pub fn geometry(&self, width: f32, height: f32) -> Geometry {
        let (w, h) = (width.max(0.0), height.max(0.0));
        match self.kind {
            GradientKind::Linear(direction) => {
                let (axis, corner) = direction.axis();
                let [start, end] = exact_schema::gradient::line([w, h], axis, corner);
                Geometry::Linear { start, end }
            }
            GradientKind::Conic { from, at } => Geometry::Conic {
                center: (at[0].resolve(w), at[1].resolve(h)),
                from,
            },
            GradientKind::Radial { circle, size, at } => {
                let shape = exact_schema::gradient::Radial { circle, size, at };
                let [center, radii] = shape.place([w, h], f32::hypot);
                Geometry::Radial { center, radii }
            }
        }
    }
}

/// A stop's position from 0 to 1 and its colour.
pub type Mixed = (f32, exact_color::Wide);

fn half(c: ColorValue, dark: bool, lookup: Lookup<'_>) -> Option<exact_color::Wide> {
    match c {
        ColorValue::Wide(id) => lookup(id).map(|w| w.half(dark)),
        other => {
            let c = other.resolve(dark);
            Some(exact_color::Wide {
                space: exact_color::Space::Srgb,
                c: [c.r(), c.g(), c.b()].map(|v| f64::from(v) / 255.0),
                alpha: f64::from(c.a()) / 255.0,
                missing: [false; 4],
            })
        }
    }
}

const EXPECTED: &str =
    "expected none, or linear-gradient(…), radial-gradient(…) or conic-gradient(…) with at least two colour stops";

/// The CSS image functions no host paints, by the text a value opens one
/// with, and why: a browser would paint each, so every build refuses them
/// where it can see them and the web target drops them at run time, as the
/// native hosts do.
pub const REFUSED: [(&str, &str); 5] = [
    (
        "repeating-radial-gradient(",
        "repeating-radial-gradient() is not implemented; a gradient paints once",
    ),
    (
        "repeating-conic-gradient(",
        "repeating-conic-gradient() is not implemented; a gradient paints once",
    ),
    (
        "url(",
        "an image as a background is not implemented; `background-image` takes a gradient",
    ),
    (
        "image-set(",
        "image-set() is not implemented; `background-image` takes a gradient",
    ),
    (
        "cross-fade(",
        "cross-fade() is not implemented; `background-image` takes a gradient",
    ),
];

const EXTENTS: [(&str, Extent); 4] = [
    ("closest-side", Extent::ClosestSide),
    ("closest-corner", Extent::ClosestCorner),
    ("farthest-side", Extent::FarthestSide),
    ("farthest-corner", Extent::FarthestCorner),
];

fn hex(out: &mut String, c: Color) {
    let _ = write!(out, "#{:08x}", c.0);
}

/// Where a value's text goes: the browser, or the wire, which keeps a
/// `-exact-platform-color()` as written so the reader interns the same reference
/// (LLP 1095 D1); the browser gets its web colour, else its fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorText {
    /// CSS a browser reads.
    Css,
    /// What `parse` reads back as the same value.
    Wire,
}

/// A colour row's canonical CSS: `#rrggbbaa`, or `light-dark()` of two.
pub fn color_css(out: &mut String, color: ColorValue) {
    color_text(out, color, ColorText::Css);
}

/// A colour as [`color_css`] writes it, or for the wire.
pub fn color_text(out: &mut String, color: ColorValue, mode: ColorText) {
    match color {
        ColorValue::Fixed(c) => hex(out, c),
        ColorValue::LightDark(light, dark) => {
            out.push_str("light-dark(");
            hex(out, light);
            out.push_str(", ");
            hex(out, dark);
            out.push(')');
        }
        ColorValue::Wide(id) => match crate::style::wide::wide(id) {
            Some(w) => out.push_str(&w.text),
            None => out.push_str("transparent"),
        },
        ColorValue::Profiled(id) => match crate::style::profiled::profiled(id) {
            Some(p) => out.push_str(&p.text),
            None => out.push_str("transparent"),
        },
        ColorValue::Moving(..) => {
            let ([r, g, b], a) = color.moving_linear().unwrap_or_default();
            let n = exact_num::js;
            let _ = write!(out, "color(srgb-linear {} {} {}", n(r), n(g), n(b));
            if a < 1.0 {
                let _ = write!(out, " / {}", n(a));
            }
            out.push(')');
        }
        reference => crate::style::roles::reference_css(out, reference, mode),
    }
}

/// The byte index of the `)` closing the `(` at `open`.
fn matching(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in text[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_top_iter(text: &str, sep: char) -> impl Iterator<Item = &str> {
    split_top_level(text, sep)
        .map(str::trim)
        .filter(move |piece| sep != ' ' || !piece.is_empty())
}

enum Words<'a> {
    Inline([&'a str; 12], usize),
    Heap(Vec<&'a str>),
}

impl<'a> Words<'a> {
    fn as_slice(&self) -> &[&'a str] {
        match self {
            Words::Inline(arr, len) => &arr[..*len],
            Words::Heap(vec) => vec.as_slice(),
        }
    }

    fn remove_range(&mut self, start: usize, end: usize) {
        match self {
            Words::Inline(arr, len) => {
                let count = end - start;
                arr.copy_within(end..*len, start);
                *len -= count;
            }
            Words::Heap(vec) => {
                vec.drain(start..end);
            }
        }
    }
}

fn collect_words(text: &str) -> Words<'_> {
    let mut arr = [""; 12];
    let mut len = 0usize;
    let mut iter = split_top_iter(text, ' ');
    for word in &mut iter {
        if len < arr.len() {
            arr[len] = word;
            len += 1;
        } else {
            let mut vec = Vec::with_capacity(16);
            vec.extend_from_slice(&arr);
            vec.push(word);
            vec.extend(iter);
            return Words::Heap(vec);
        }
    }
    Words::Inline(arr, len)
}

#[inline]
fn starts_with_ascii_ci(text: &str, prefix_lower: &str) -> bool {
    text.len() >= prefix_lower.len()
        && text.as_bytes()[..prefix_lower.len()].eq_ignore_ascii_case(prefix_lower.as_bytes())
}

/// Split at `sep` outside parentheses, pieces trimmed; whitespace splits
/// drop empty pieces.
/// CSS components separated outside parenthesized functions.
pub fn split_top(text: &str, sep: char) -> Vec<&str> {
    split_top_iter(text, sep).collect()
}

/// A nonzero CSS number can round to zero in the stored `f32`.
fn css_zero(word: &str) -> bool {
    css_f64(word) == Some(0.0)
}

fn pixels(word: &str) -> Option<f32> {
    match strip_unit(word, "px") {
        Some(px) => css_f32(px),
        None => css_zero(word).then_some(0.0),
    }
}

fn length(word: &str) -> Option<Length> {
    match word.strip_suffix('%') {
        Some(p) => css_f32(p).map(Length::Percent),
        None => pixels(word).map(Length::Px),
    }
}

fn angle(token: &str) -> Option<f32> {
    let (number, per_degree) = if let Some(n) = strip_unit(token, "deg") {
        (n, 1.0)
    } else if let Some(n) = strip_unit(token, "grad") {
        (n, 0.9)
    } else if let Some(n) = strip_unit(token, "rad") {
        (n, 180.0 / std::f32::consts::PI)
    } else if let Some(n) = strip_unit(token, "turn") {
        (n, 360.0)
    } else {
        return css_zero(token).then_some(0.0);
    };
    let deg = css_f32(number)? * per_degree;
    deg.is_finite().then_some(deg)
}

/// A linear gradient's direction, and whether the first argument was one.
fn linear_prelude_words(words: &[&str]) -> Result<(GradientKind, bool), &'static str> {
    if words.first().is_some_and(|w| w.eq_ignore_ascii_case("to")) {
        let (mut x, mut y) = (None, None);
        for &w in &words[1..] {
            if w.eq_ignore_ascii_case("left") && x.is_none() {
                x = Some(false);
            } else if w.eq_ignore_ascii_case("right") && x.is_none() {
                x = Some(true);
            } else if w.eq_ignore_ascii_case("top") && y.is_none() {
                y = Some(false);
            } else if w.eq_ignore_ascii_case("bottom") && y.is_none() {
                y = Some(true);
            } else {
                return Err(
                    "a direction is `to` and a side or corner, as `to top` or `to bottom right`",
                );
            }
        }
        let direction =
            match (x, y) {
                (Some(right), Some(bottom)) => Direction::Corner { right, bottom },
                (Some(right), None) => Direction::Angle(if right { 90.0 } else { 270.0 }),
                (None, Some(bottom)) => Direction::Angle(if bottom { 180.0 } else { 0.0 }),
                (None, None) => return Err(
                    "a direction is `to` and a side or corner, as `to top` or `to bottom right`",
                ),
            };
        return Ok((GradientKind::Linear(direction), true));
    }
    match (words.len(), words.first().and_then(|w| angle(w))) {
        (1, Some(deg)) => Ok((GradientKind::Linear(Direction::Angle(deg)), true)),
        _ => Ok((GradientKind::Linear(Direction::Angle(180.0)), false)),
    }
}

/// A conic gradient's start angle and centre, and whether the first
/// argument was them.
fn conic_prelude_words(words: &[&str]) -> Result<(GradientKind, bool), &'static str> {
    let (mut from, mut at) = (0.0, [Length::Percent(50.0); 2]);
    let starts = words
        .first()
        .is_some_and(|w| w.eq_ignore_ascii_case("from") || w.eq_ignore_ascii_case("at"));
    if !starts {
        return Ok((GradientKind::Conic { from, at }, false));
    }
    let mut i = 0;
    if words[0].eq_ignore_ascii_case("from") {
        from = words
            .get(1)
            .and_then(|w| angle(w))
            .ok_or("`from` takes an angle, as `from 90deg`")?;
        i = 2;
    }
    if i < words.len() {
        if !words[i].eq_ignore_ascii_case("at") {
            return Err("a conic gradient starts with `from <angle>` and `at <position>`");
        }
        at = position(&words[i + 1..])?;
    }
    Ok((GradientKind::Conic { from, at }, true))
}

/// A radial gradient's shape, size and centre, and whether the first
/// argument was them: `[<ending-shape> || <radial-size>] [at <position>]`
/// (CSS Images 3 §3.2.1).
fn radial_prelude_words(words: &[&str]) -> Result<(GradientKind, bool), &'static str> {
    const WHY: &str = "a radial gradient starts with circle or ellipse, an extent keyword or radii, and `at` a position";
    // A number starts a radius: a sign, then a digit or a `.` and a digit. A
    // colour may start with `-` (`-exact-system-blue`), never with a number.
    let radius = |w: &str| {
        let w = w.strip_prefix(['+', '-']).unwrap_or(w);
        let w = w.strip_prefix('.').unwrap_or(w);
        w.starts_with(|c: char| c.is_ascii_digit())
    };
    let keyword = |w: &str| {
        w.eq_ignore_ascii_case("circle")
            || w.eq_ignore_ascii_case("ellipse")
            || w.eq_ignore_ascii_case("at")
            || EXTENTS.iter().any(|(k, _)| w.eq_ignore_ascii_case(k))
    };
    let (mut circle, mut extent, mut at) = (None, None, [Length::Percent(50.0); 2]);
    if !words.first().is_some_and(|w| keyword(w) || radius(w)) {
        let kind = GradientKind::Radial {
            circle: false,
            size: RadialSize::Extent(Extent::FarthestCorner),
            at,
        };
        return Ok((kind, false));
    }
    let mut radii = [Length::Px(0.0); 3];
    let mut radii_len = 0usize;
    let mut last_radius = None;
    for (i, &w) in words.iter().enumerate() {
        if circle.is_none() && w.eq_ignore_ascii_case("circle") {
            circle = Some(true);
        } else if circle.is_none() && w.eq_ignore_ascii_case("ellipse") {
            circle = Some(false);
        } else if w.eq_ignore_ascii_case("at") {
            at = position(&words[i + 1..])?;
            break;
        } else if radius(w) {
            if last_radius.is_some_and(|j| j + 1 != i) {
                return Err(WHY);
            }
            last_radius = Some(i);
            let length = length(w).ok_or("a radial gradient's radius is px or % (or unitless zero); other lengths are not implemented")?;
            if w.starts_with('-') && !css_zero(position_number(w)) {
                return Err("a radial gradient's radius is not negative");
            }
            if radii_len < radii.len() {
                radii[radii_len] = length;
            }
            radii_len += 1;
        } else if let Some((_, e)) = EXTENTS.iter().find(|(k, _)| w.eq_ignore_ascii_case(k)) {
            if extent.is_some() {
                return Err(WHY);
            }
            extent = Some(*e);
        } else {
            return Err(WHY);
        }
    }
    let size =
        match (&radii[..radii_len.min(radii.len())], extent, circle) {
            ([], extent, _) => RadialSize::Extent(extent.unwrap_or(Extent::FarthestCorner)),
            (_, Some(_), _) => {
                return Err("a radial gradient's size is an extent keyword or radii, not both")
            }
            (&[r @ Length::Px(_)], None, None | Some(true)) => {
                circle = Some(true);
                RadialSize::Radii([r, r])
            }
            ([Length::Percent(_)], None, None | Some(true)) => {
                return Err("a circle's radius is a px length, not a percentage")
            }
            (&[x, y], None, None | Some(false)) => {
                circle = Some(false);
                RadialSize::Radii([x, y])
            }
            ([_], None, Some(false)) => return Err(
                "an ellipse's size is two radii, horizontal then vertical, as `ellipse 120% 90%`",
            ),
            ([_, _], None, Some(true)) => {
                return Err("a circle's size is one radius, as `circle 40px`")
            }
            _ => return Err(WHY),
        };
    let kind = GradientKind::Radial {
        circle: circle.unwrap_or(false),
        size,
        at,
    };
    Ok((kind, true))
}

/// CSS `<position>`'s one- and two-value forms.
fn position(words: &[&str]) -> Result<[Length; 2], &'static str> {
    const WHY: &str = "a position is one or two of left/center/right, top/center/bottom, px or %";
    // (horizontal?, vertical?) each keyword may stand for.
    let one = |w: &str| -> Option<(Length, bool, bool)> {
        if w.eq_ignore_ascii_case("left") {
            return Some((Length::Percent(0.0), true, false));
        }
        if w.eq_ignore_ascii_case("right") {
            return Some((Length::Percent(100.0), true, false));
        }
        if w.eq_ignore_ascii_case("top") {
            return Some((Length::Percent(0.0), false, true));
        }
        if w.eq_ignore_ascii_case("bottom") {
            return Some((Length::Percent(100.0), false, true));
        }
        if w.eq_ignore_ascii_case("center") {
            return Some((Length::Percent(50.0), true, true));
        }
        Some((length(w)?, true, true))
    };
    let center = Length::Percent(50.0);
    match words {
        [a] => {
            let (a, x, _) = one(a).ok_or(WHY)?;
            Ok(if x { [a, center] } else { [center, a] })
        }
        [a, b] => {
            let (a, ax, ay) = one(a).ok_or(WHY)?;
            let (b, bx, by) = one(b).ok_or(WHY)?;
            if ax && by {
                Ok([a, b])
            } else if ay && bx {
                Ok([b, a])
            } else {
                Err(WHY)
            }
        }
        _ => Err("a position of three or four values is not implemented; give one or two"),
    }
}

/// Stops with CSS's fix-up (CSS Images 3 §3.5.3): the first defaults to
/// 0%, the last to 100%, a position before an earlier one moves up to it,
/// and the rest share their gaps evenly.
fn stops<'a>(
    first_stop: Option<&'a str>,
    rest: impl Iterator<Item = &'a str>,
    conic: bool,
) -> Result<Vec<Stop>, &'static str> {
    // A conic stop's position may be an angle: its share of the turn.
    let percent = |w: &str| -> Option<f32> {
        if let Some(p) = w.strip_suffix('%') {
            return css_f32(p);
        }
        conic.then(|| angle(w)).flatten().map(|deg| deg / 3.6)
    };
    const DUMMY_STOP: Stop = Stop {
        color: ColorValue::Fixed(Color::TRANSPARENT),
        at: 0.0,
        unit: StopUnit::Auto,
    };
    let mut inline = [DUMMY_STOP; 8];
    let mut inline_len = 0usize;
    let mut heap: Vec<Stop> = Vec::new();
    let mut push_stop = |stop: Stop| {
        if heap.is_empty() && inline_len < inline.len() {
            inline[inline_len] = stop;
            inline_len += 1;
        } else {
            if heap.is_empty() {
                heap.reserve(inline_len + 4);
                heap.extend_from_slice(&inline[..inline_len]);
            }
            heap.push(stop);
        }
    };
    let mut has_px = false;
    for arg in first_stop.into_iter().chain(rest) {
        let words_buf = collect_words(arg);
        let words = words_buf.as_slice();
        let mut split = words.len();
        while split > 0
            && words.len() - split < 2
            && (is_css_number(position_number(words[split - 1]))
                || (conic && angle(words[split - 1]).is_some()))
        {
            split -= 1;
        }
        if split == 0 {
            return Err("colour hints (a lone position between stops) are not implemented");
        }
        let joined;
        let color_str = if split == 1 {
            words[0]
        } else {
            joined = words[..split].join(" ");
            &joined
        };
        // As written first: `parse_light_dark` would take a `light-dark()`
        // of legacy colours as their bytes, losing a `none` or a hue.
        let color = crate::style::wide::parse_written(color_str)
            .or_else(|| ColorValue::parse_light_dark(color_str))
            .or_else(|| Color::parse(color_str).map(ColorValue::Fixed))
            .ok_or("a stop's colour is a CSS colour (hex, `rgb()`, `hsl()`, `hwb()`, a named colour, `transparent`) or `light-dark(a, b)`")?;
        // LLP 1100 D3: nothing converts a profile's colour, so nothing mixes it.
        if matches!(color, ColorValue::Profiled(_)) {
            return Err("a color in a profile's space (`color(--name …)`) is drawn by the platform and never mixed: not in a gradient");
        }
        if split == words.len() {
            push_stop(Stop {
                color,
                at: 0.0,
                unit: StopUnit::Auto,
            });
        }
        for &w in &words[split..] {
            let (n, unit) = if let Some(n) = percent(w) {
                if !(0.0..=100.0).contains(&n) {
                    return Err("a stop's position is from 0% to 100%; positions past the ends are not implemented");
                }
                (n, StopUnit::Percent)
            } else if !conic {
                let n = pixels(w).ok_or("a stop's position is a percentage or a px length (or unitless zero); other lengths are not implemented")?;
                has_px = true;
                (n, StopUnit::Px)
            } else {
                return Err("a conic stop's position is a percentage or an angle");
            };
            push_stop(Stop { color, at: n, unit });
        }
    }
    let len = if heap.is_empty() {
        inline_len
    } else {
        heap.len()
    };
    if len < 2 {
        return Err("a gradient needs at least two colour stops");
    }
    if len > MAX_STOPS {
        return Err("a gradient takes at most 64 colour stops");
    }
    let mut stops = if heap.is_empty() {
        inline[..inline_len].to_vec()
    } else {
        heap
    };
    if !has_px {
        exact_schema::gradient::fix_up(&mut stops, Stop::place);
    }
    Ok(stops)
}

fn position_number(word: &str) -> &str {
    word.strip_suffix('%')
        .or_else(|| strip_unit(word, "px"))
        .unwrap_or(word)
}

#[cfg(test)]
mod tests;

mod placed;
