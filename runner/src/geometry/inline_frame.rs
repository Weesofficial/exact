//! Inline-run frame mapping in viewport points (LLP 1051.000 D1).
use super::*;

/// One inline run's geometry as its host reports it.
#[derive(Debug, Clone, PartialEq)]
pub enum InlineAnswer {
    /// Already mapped to viewport coordinates (Apple).
    Viewport(GeometryAnswer),
    /// Line rectangles in the owning paragraph's border box, mapped through
    /// the paragraph's frame transform and unioned. `provisional` is true
    /// when the paragraph's layout changed since these rectangles were drawn.
    Paragraph {
        /// `[x, y, width, height]` per line fragment in border-box points.
        rects: Vec<[f64; 4]>,
        /// Whether the paragraph's layout has moved ahead of the captured lines.
        provisional: bool,
    },
    /// Not mounted or not yet drawn.
    Unavailable,
}

pub(super) fn inline_frame(kernel: &Kernel, scrolled: &Scrolled, view: ViewId) -> GeometryAnswer {
    let arena = kernel.arena();
    let Some(key) = arena
        .key_of(view)
        .filter(|key| arena.is_inline_run(key.index))
    else {
        return GeometryAnswer::UNAVAILABLE;
    };
    let mut owner = key.index;
    for _ in 0..=arena.depth(key.index) {
        if !arena.is_inline_run(owner) {
            break;
        }
        let Some(parent) = arena.parent(owner) else {
            return GeometryAnswer::UNAVAILABLE;
        };
        owner = parent;
    }
    debug_assert!(!arena.is_inline_run(owner));
    let owner_key = arena.key(owner);
    let Some((owner_frame, provisional)) = kernel.laid_out_frame(owner_key) else {
        return GeometryAnswer::UNAVAILABLE;
    };
    let Some(read) = scrolled.inline.as_ref() else {
        return GeometryAnswer::UNAVAILABLE;
    };
    match read.answer(kernel, owner_key, view) {
        InlineAnswer::Unavailable => GeometryAnswer::UNAVAILABLE,
        InlineAnswer::Paragraph {
            rects,
            provisional: stale,
        } => {
            let m = client_map(kernel, scrolled, owner, owner_frame);
            bound_rects(m, rects, provisional || stale)
        }
        InlineAnswer::Viewport(mut answer) => {
            if answer.unavailable || !valid_rect(&[answer.x, answer.y, answer.width, answer.height])
            {
                return GeometryAnswer::UNAVAILABLE;
            }
            answer.provisional |= provisional;
            answer
        }
    }
}

fn union_rect(bound: &mut Option<[f64; 4]>, r: [f64; 4]) {
    *bound = Some(match *bound {
        None => r,
        Some(a) => [
            a[0].min(r[0]),
            a[1].min(r[1]),
            a[2].max(r[2]),
            a[3].max(r[3]),
        ],
    });
}

pub(super) fn bound_rects(
    m: Affine,
    rects: impl IntoIterator<Item = [f64; 4]>,
    provisional: bool,
) -> GeometryAnswer {
    if !m.iter().all(|v| v.is_finite()) {
        return GeometryAnswer::UNAVAILABLE;
    }
    let mut first: Option<[f64; 4]> = None;
    let mut mapped_bound: Option<[f64; 4]> = None;
    let mut local_bound: Option<[f64; 4]> = None;
    for rect in rects {
        if !valid_rect(&rect) {
            return GeometryAnswer::UNAVAILABLE;
        }
        let r = mapped_rect(m, rect);
        if !r.iter().all(|v| v.is_finite()) {
            return GeometryAnswer::UNAVAILABLE;
        }
        first.get_or_insert(r);
        // Prefer fragments with positive mapped area (a rotated zero-width
        // ligature tail has positive viewport bounds, as in Chrome). When `m`
        // collapses every fragment (e.g. `scale="0 1"`), fall back to
        // intrinsically nonempty fragments before `first`.
        if r[2] > r[0] && r[3] > r[1] {
            union_rect(&mut mapped_bound, r);
        }
        if rect[2] > 0.0 && rect[3] > 0.0 {
            union_rect(&mut local_bound, r);
        }
    }
    let Some([x0, y0, x1, y1]) = mapped_bound.or(local_bound).or(first) else {
        return GeometryAnswer::UNAVAILABLE;
    };
    let (width, height) = (x1 - x0, y1 - y0);
    if !(width.is_finite() && height.is_finite()) {
        return GeometryAnswer::UNAVAILABLE;
    }
    debug_assert!(width >= 0.0 && height >= 0.0);
    GeometryAnswer {
        x: x0,
        y: y0,
        width,
        height,
        provisional,
        unavailable: false,
    }
}
