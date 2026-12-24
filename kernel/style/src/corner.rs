//! CSS `corner-shape` (CSS Borders 4) and `-exact-continuous` (LLP 1077 D1,
//! spelled `-exact-` by LLP 1081 D2).
//!
//! Each corner is a superellipse parameter K, as CSS defines the keywords:
//! `round` 1, `squircle` 2, `bevel` 0, `scoop` -1, `square` ∞, `notch` -∞.
//! `-exact-continuous` is Apple's continuous corner curve, the one shape every
//! host draws for that name: iOS natively (`cornerCurve = .continuous`), the
//! others from [`outline`]. The outline is geometry every native host draws
//! the same way; the web draws CSS's keywords itself and approximates
//! Apple's curve with [`APPLE_ON_THE_WEB`].

use crate::svg::{Path, Seg};

#[cfg(target_arch = "wasm32")]
static LINKED: std::sync::OnceLock<fn(&str) -> Option<CornerShape>> = std::sync::OnceLock::new();

/// Link the corner grammar on wasm (LLP 1047 D2). Native hosts parse directly.
pub fn link() {
    #[cfg(target_arch = "wasm32")]
    let _ = LINKED.set(|css| CornerShape::check(css).ok());
}

/// One corner's shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Corner {
    /// `superellipse(K)`; the keywords are values of K.
    Superellipse(f32),
    /// `-exact-continuous`.
    AppleContinuous,
}

const ROUND: Corner = Corner::Superellipse(1.0);

/// The row: top-left, top-right, bottom-right, bottom-left, as CSS orders
/// the shorthand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornerShape(pub [Corner; 4]);

impl Default for CornerShape {
    fn default() -> Self {
        Self([ROUND; 4])
    }
}

/// The keywords, each with its kind (LLP 1081 D8): CSS's, as values of K,
/// and the one Exact adds.
pub const KEYWORDS: [(&str, Corner, &str); 7] = [
    ("round", Corner::Superellipse(1.0), "css CSS Borders 4"),
    ("squircle", Corner::Superellipse(2.0), "css CSS Borders 4"),
    ("bevel", Corner::Superellipse(0.0), "css CSS Borders 4"),
    ("scoop", Corner::Superellipse(-1.0), "css CSS Borders 4"),
    (
        "square",
        Corner::Superellipse(f32::INFINITY),
        "css CSS Borders 4",
    ),
    (
        "notch",
        Corner::Superellipse(f32::NEG_INFINITY),
        "css CSS Borders 4",
    ),
    (
        "-exact-continuous",
        Corner::AppleContinuous,
        "exact LLP 1077",
    ),
];

/// Apple's curve reaches this many radii along each side from the corner.
pub const APPLE_EXTENT: f32 = 1.528_664_8;

/// The web's stand-in for `-exact-continuous`: `superellipse(K)` with the
/// radius scaled. The worst distance from Apple's curve is 3% of the radius
/// (0.5 pt at 16 pt), declared in LLP 1001.
pub const APPLE_ON_THE_WEB: (f32, f32) = (1.6, 1.52);

impl CornerShape {
    /// The row's parse, as every codec's: `None` for anything not drawn.
    pub fn parse(css: &str) -> Option<Self> {
        #[cfg(target_arch = "wasm32")]
        return LINKED.get().and_then(|parse| parse(css));
        #[cfg(not(target_arch = "wasm32"))]
        Self::check(css).ok()
    }

    /// One to four corner values, expanded as `border-radius` expands.
    pub fn check(css: &str) -> Result<Self, &'static str> {
        let mut values = [ROUND; 4];
        let mut len = 0usize;
        let mut rest = css.trim();
        while !rest.is_empty() {
            let (word, after) = match rest.find('(') {
                Some(open) if !rest[..open].contains(char::is_whitespace) => {
                    let close = rest.find(')').ok_or("superellipse( needs its )")?;
                    (&rest[..=close], &rest[close + 1..])
                }
                _ => rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len())),
            };
            let parsed = corner(word)?;
            // Validate every word before reporting a count error.
            if let Some(value) = values.get_mut(len) {
                *value = parsed;
            }
            len += 1;
            rest = after.trim_start();
        }
        let [a, b, c, _] = values;
        Ok(Self(match len {
            1 => [a; 4],
            2 => [a, b, a, b],
            3 => [a, b, c, b],
            4 => values,
            _ => return Err("one to four corner shapes"),
        }))
    }

    /// Canonical CSS, also the wire form: one value when all four agree.
    pub fn css(&self) -> String {
        let uniform = self.0.iter().all(|&c| c == self.0[0]);
        let corners = if uniform { &self.0[..1] } else { &self.0[..] };
        let mut out = String::with_capacity(if uniform { 0 } else { 48 });
        for (i, &corner) in corners.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            if let Some((name, ..)) = KEYWORDS.iter().find(|(_, v, _)| *v == corner) {
                if uniform {
                    return (*name).to_owned();
                }
                out.push_str(name);
            } else if let Corner::Superellipse(k) = corner {
                exact_num::push_text!(&mut out, "superellipse({})", exact_num::Shortest32(k));
            } else {
                unreachable!("a keyword");
            }
        }
        out
    }

    /// Whether every corner is `round`: the hosts' arc path applies.
    pub fn is_round(&self) -> bool {
        self.0.iter().all(|c| *c == ROUND)
    }

    /// Whether every corner is `-exact-continuous`.
    pub fn is_apple_continuous(&self) -> bool {
        self.0.iter().all(|c| *c == Corner::AppleContinuous)
    }
}

fn corner(word: &str) -> Result<Corner, &'static str> {
    if let Some((_, c, _)) = KEYWORDS
        .iter()
        .find(|(name, ..)| word.eq_ignore_ascii_case(name))
    {
        return Ok(*c);
    }
    const PREFIX: &[u8] = b"superellipse(";
    let bytes = word.as_bytes();
    if bytes.len() <= PREFIX.len()
        || !bytes[..PREFIX.len()].eq_ignore_ascii_case(PREFIX)
        || bytes[bytes.len() - 1] != b')'
    {
        return Err(
            "round, squircle, square, bevel, scoop, notch, superellipse(<number>) or -exact-continuous",
        );
    }
    let arg = word[PREFIX.len()..word.len() - 1].trim();
    let k = if arg.eq_ignore_ascii_case("infinity") {
        f32::INFINITY
    } else if arg.eq_ignore_ascii_case("-infinity") {
        f32::NEG_INFINITY
    } else {
        // Through exact-num, never `str::parse`: std's float reader (its
        // tables) would ride every web core, since every style write can
        // reach this check.
        exact_num::css_f32(arg).ok_or("superellipse() takes a number, infinity or -infinity")?
    };
    Ok(Corner::Superellipse(k))
}

const MAX_HALF_STEPS: usize = 48;

fn half_steps(ra: f32, rd: f32) -> usize {
    ((ra.max(rd) * 0.5).ceil() as usize).clamp(6, MAX_HALF_STEPS)
}

fn apple_steps(ra: f32, rd: f32) -> usize {
    ((ra.max(rd) * 0.4).ceil() as usize).clamp(4, 24)
}

fn corner_point_count(corner: Corner, ra: f32, rd: f32) -> usize {
    if ra <= 0.0 || rd <= 0.0 {
        return 1;
    }
    match corner {
        Corner::AppleContinuous => 1 + 3 * apple_steps(ra, rd),
        Corner::Superellipse(k) if k == f32::INFINITY || k == f32::NEG_INFINITY => 3,
        Corner::Superellipse(_) => 2 * half_steps(ra, rd) + 1,
    }
}

/// A box's outline with shaped corners, in the box's coordinates: the
/// rectangle `(x, y, w, h)` and each corner's used radii `(rx, ry)` (already
/// clamped as CSS clamps them), top-left first, clockwise from the top edge.
pub fn outline(rect: (f32, f32, f32, f32), radii: [(f32, f32); 4], shape: &CornerShape) -> Path {
    let (x, y, w, h) = rect;
    let limit = apple_radius_limit(w, h);
    let mut corner_radii = [(0.0f32, 0.0f32); 4];
    let mut total = 1usize;
    for i in 0..4 {
        let (mut rx, mut ry) = radii[i];
        if shape.0[i] == Corner::AppleContinuous {
            (rx, ry) = (rx.min(limit), ry.min(limit));
        }
        let (ra, rd) = if i % 2 == 0 { (rx, ry) } else { (ry, rx) };
        corner_radii[i] = (ra, rd);
        total += corner_point_count(shape.0[i], ra, rd);
    }
    let mut path = Path(Vec::with_capacity(total));
    // Each corner in a local frame from its corner point: `along` runs into
    // the edge that follows it clockwise, `down` into the edge before it.
    let corners = [
        ((x, y), (1.0, 0.0), (0.0, 1.0)),
        ((x + w, y), (0.0, 1.0), (-1.0, 0.0)),
        ((x + w, y + h), (-1.0, 0.0), (0.0, -1.0)),
        ((x, y + h), (0.0, -1.0), (1.0, 0.0)),
    ];
    for (i, ((cx, cy), along, down)) in corners.into_iter().enumerate() {
        let (ra, rd) = corner_radii[i];
        corner_points(shape.0[i], ra, rd, |a, d| {
            let px = cx + along.0 * a + down.0 * d;
            let py = cy + along.1 * a + down.1 * d;
            path.0.push(if path.0.is_empty() {
                Seg::Move(px, py)
            } else {
                Seg::Line(px, py)
            });
        });
    }
    path.0.push(Seg::Close);
    path
}

/// The border's inner edge: the outline of the padding box, its radii the
/// outer radii less the border widths (CSS's rule for round corners, kept for
/// every shape), `widths` top, right, bottom, left.
pub fn inner_outline(
    rect: (f32, f32, f32, f32),
    radii: [(f32, f32); 4],
    widths: [f32; 4],
    shape: &CornerShape,
) -> Path {
    let (x, y, w, h) = rect;
    let [t, r, b, l] = widths;
    let inner = |(rx, ry): (f32, f32), side_x: f32, side_y: f32| {
        ((rx - side_x).max(0.0), (ry - side_y).max(0.0))
    };
    outline(
        (x + l, y + t, (w - l - r).max(0.0), (h - t - b).max(0.0)),
        [
            inner(radii[0], l, t),
            inner(radii[1], r, t),
            inner(radii[2], r, b),
            inner(radii[3], l, b),
        ],
        shape,
    )
}

/// One corner's points, `(a, d)`: `a` inward along the following edge, `d`
/// inward along the preceding one; from `(0, rd)` to `(ra, 0)`.
fn corner_points(corner: Corner, ra: f32, rd: f32, mut emit: impl FnMut(f32, f32)) {
    if ra <= 0.0 || rd <= 0.0 {
        emit(0.0, 0.0);
        return;
    }
    match corner {
        Corner::AppleContinuous => apple_points(ra, rd, emit),
        Corner::Superellipse(k) if k == f32::INFINITY => {
            emit(0.0, rd);
            emit(0.0, 0.0);
            emit(ra, 0.0);
        }
        Corner::Superellipse(k) if k == f32::NEG_INFINITY => {
            emit(0.0, rd);
            emit(ra, rd);
            emit(ra, 0.0);
        }
        Corner::Superellipse(k) => {
            // X^p + Y^p = 1 about the corner box's inner point, p = 2^K, as
            // the point (ra - ra X, rd - rd Y). One half is sampled, small X
            // up to the diagonal, spaced so X^p is even when p < 1 (where
            // the curve meets the edges steeply); the other is its mirror.
            let p = 2f32.powf(k);
            let n = half_steps(ra, rd);
            let diagonal = 0.5f32.powf(1.0 / p);
            let q = if p < 1.0 { 1.0 / p } else { 1.0 };
            let mut half = [(0.0f32, 0.0f32); MAX_HALF_STEPS + 1];
            for (i, slot) in half[..=n].iter_mut().enumerate() {
                let x = diagonal * (i as f32 / n as f32).powf(q);
                let y = (1.0 - x.powf(p)).max(0.0).powf(1.0 / p);
                *slot = (x, y);
            }
            // From the edge before (X = 1) to the diagonal: the mirror.
            for &(x, y) in &half[..=n] {
                emit(ra - ra * y, rd - rd * x);
            }
            // From the diagonal to the edge after (X = 0).
            for &(x, y) in half[..n].iter().rev() {
                emit(ra - ra * x, rd - rd * y);
            }
        }
    }
}

/// Apple's continuous corner, three cubics, flattened. The curve reaches
/// [`APPLE_EXTENT`] radii along each side; a box too small for that takes a
/// smaller radius, whereas UIKit bends the curve toward a circular arc.
fn apple_points(ra: f32, rd: f32, mut emit: impl FnMut(f32, f32)) {
    // Control points in radii, `(a, d)`, from the edge before to the edge
    // after: the elements of UIKit's `UIBezierPath(roundedRect:cornerRadius:)`
    // (iOS 27.1) for a radius within [`apple_radius_limit`], which SwiftUI's
    // continuous `RoundedRectangle` shares.
    const C: [[(f32, f32); 4]; 3] = [
        [
            (0.0, APPLE_EXTENT),
            (0.0, 1.088_493),
            (0.0, 0.868_407),
            (0.074_911, 0.631_494),
        ],
        [
            (0.074_911, 0.631_494),
            (0.169_060, 0.372_824),
            (0.372_824, 0.169_060),
            (0.631_494, 0.074_911),
        ],
        [
            (0.631_494, 0.074_911),
            (0.868_407, 0.0),
            (1.088_493, 0.0),
            (APPLE_EXTENT, 0.0),
        ],
    ];
    let steps = apple_steps(ra, rd);
    emit(0.0, rd * APPLE_EXTENT);
    for [p0, p1, p2, p3] in C {
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            let a = b0 * p0.0 + b1 * p1.0 + b2 * p2.0 + b3 * p3.0;
            let d = b0 * p0.1 + b1 * p1.1 + b2 * p2.1 + b3 * p3.1;
            emit(a * ra, d * rd);
        }
    }
}

/// The largest radius `-exact-continuous` draws in a box of this size:
/// Apple's curve needs [`APPLE_EXTENT`] radii on each side.
pub fn apple_radius_limit(width: f32, height: f32) -> f32 {
    width.min(height) / 2.0 / APPLE_EXTENT
}

#[cfg(test)]
mod tests;
