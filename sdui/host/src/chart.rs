//! Declarative `<chart>` lowering into validated runtime `VectorScene` binary records,
//! sorted `VectorHitTarget` scrub tables (`O(log P)` main-thread scrub with zero engine wakes),
//! and native Exact text axis/legend nodes (`LLP 1210.000` D6.2, S3a).

use exact_sdui_wire::format::format_number_into;
use exact_sdui_wire::{format_number, NumFmt, SeriesPoint};
use exact_vector::record::{
    try_encode, validate_runtime_wire, Align, Cap, Geometry, Join, Node, Paint, Record, Seg, Shape,
    RUNTIME_MAX_COORD,
};
use std::fmt::Write as _;

pub const FLAG_NON_SCALING_STROKE: u32 = 1 << 0;
pub const FLAG_LINEAR_GRADIENT: u32 = 1 << 1;
pub const FLAG_SCRUBBABLE: u32 = 1 << 2;

/// Declarative chart mark matching `NodeAttr::ChartSpec.mark`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ChartMark {
    Line = 0,
    Bar = 1,
    Area = 2,
    Scatter = 3,
    Pie = 4,
    Sparkline = 5,
}

impl ChartMark {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Line),
            1 => Some(Self::Bar),
            2 => Some(Self::Area),
            3 => Some(Self::Scatter),
            4 => Some(Self::Pie),
            5 => Some(Self::Sparkline),
            _ => None,
        }
    }
}

/// One pre-projected scrub target sorted monotonically by `x` for `O(log P)` lookup.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartHitTarget {
    pub x: f32,
    pub y: f32,
    pub series_idx: u32,
    pub point_idx: u32,
    pub raw_x: f64,
    pub raw_y: f64,
    pub label: String,
}

/// Complete lowered output for one `<chart>` leaf: validated binary `VectorScene` wire bytes,
/// vertical linear gradient roles, sorted scrub table, and native Exact text labels.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartVectorLowering {
    pub mark: ChartMark,
    pub wire: Vec<u8>,
    pub wire_b64: String,
    pub flags: u32,
    pub fill_role: u32,
    pub stroke_role: u32,
    pub grad_top: u32,
    pub grad_bottom: u32,
    pub x_min: f32,
    pub x_max: f32,
    pub y_min: f32,
    pub y_max: f32,
    pub hit_targets: Vec<ChartHitTarget>,
    pub hit_targets_wire: String,
    pub x_ticks: Vec<String>,
    pub y_ticks: Vec<String>,
    pub legend: Vec<String>,
}

impl ChartVectorLowering {
    /// `O(log P)` main-thread binary-search hit-test by pointer `x` (zero engine wakes).
    pub fn scrub_lookup(&self, pointer_x: f32) -> Option<&ChartHitTarget> {
        scrub_nearest(&self.hit_targets, pointer_x)
    }
}

/// Deterministic `O(log P)` nearest-x lookup over a sorted slice of `ChartHitTarget`s.
pub fn scrub_nearest(targets: &[ChartHitTarget], pointer_x: f32) -> Option<&ChartHitTarget> {
    if targets.is_empty() || !pointer_x.is_finite() {
        return None;
    }
    let idx = targets.partition_point(|t| t.x < pointer_x);
    if idx == 0 {
        return Some(&targets[0]);
    }
    if idx >= targets.len() {
        return Some(&targets[targets.len() - 1]);
    }
    let left = &targets[idx - 1];
    let right = &targets[idx];
    if (pointer_x - left.x).abs() <= (right.x - pointer_x).abs() {
        Some(left)
    } else {
        Some(right)
    }
}

/// Lower a declarative `<chart>` over `points` into validated binary `VectorScene` + native axes.
pub fn lower_chart(
    mark: ChartMark,
    series_idx: u16,
    series_name: &str,
    points: &[SeriesPoint],
    fmt: NumFmt,
    viewport_w: f32,
    viewport_h: f32,
) -> Result<ChartVectorLowering, String> {
    if !viewport_w.is_finite()
        || !viewport_h.is_finite()
        || viewport_w <= 0.0
        || viewport_h <= 0.0
        || viewport_w > RUNTIME_MAX_COORD
        || viewport_h > RUNTIME_MAX_COORD
    {
        return Err("chart viewport dimensions out of finite bounds".into());
    }
    if points.is_empty() {
        return Err("chart series has no points".into());
    }
    if points.len() > 120 {
        return Err("chart series exceeds 120-point runtime bound".into());
    }
    for p in points {
        if !p.x.is_finite() || !p.y.is_finite() {
            return Err("chart series contains non-finite coordinate".into());
        }
    }

    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in points {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    if matches!(mark, ChartMark::Bar | ChartMark::Area) {
        min_y = min_y.min(0.0);
    }
    if mark == ChartMark::Bar {
        max_y = max_y.max(0.0);
    }
    let dx = if (max_x - min_x).abs() < 1e-12 {
        1.0
    } else {
        max_x - min_x
    };
    let dy = if (max_y - min_y).abs() < 1e-12 {
        1.0
    } else {
        max_y - min_y
    };

    let pad = if mark == ChartMark::Sparkline {
        2.0
    } else {
        8.0
    };
    let plot_w = (viewport_w - 2.0 * pad).max(1.0);
    let plot_h = (viewport_h - 2.0 * pad).max(1.0);
    let project_x = |x: f64| -> f32 { pad + (((x - min_x) / dx) as f32) * plot_w };
    let project_y = |y: f64| -> f32 { pad + (1.0 - ((y - min_y) / dy) as f32) * plot_h };

    // Forma accent token defaults (light/dark resolved RGBA pairs).
    let accent_light = 0x2563_EBFFu32;
    let accent_dark = 0x60A5_FAFFu32;
    let accent_fill_light = 0x2563_EB40u32;
    let accent_fill_dark = 0x60A5_FA40u32;
    let accent_paint = Paint::Color {
        light: accent_light,
        dark: accent_dark,
    };
    let area_paint = Paint::Color {
        light: accent_fill_light,
        dark: accent_fill_dark,
    };

    let mut nodes: Vec<Node> = Vec::new();
    let mut hit_targets: Vec<ChartHitTarget> = Vec::with_capacity(points.len());
    let mut flags = FLAG_NON_SCALING_STROKE | FLAG_SCRUBBABLE;
    let (mut grad_top, mut grad_bottom) = (0u32, 0u32);

    match mark {
        ChartMark::Line | ChartMark::Sparkline => {
            let mut segs = Vec::with_capacity(points.len());
            for (i, p) in points.iter().enumerate() {
                let (px, py) = (project_x(p.x), project_y(p.y));
                segs.push(if i == 0 {
                    Seg::Move(px, py)
                } else {
                    Seg::Line(px, py)
                });
                hit_targets.push(make_target(px, py, series_idx, i, p, fmt));
            }
            nodes.push(shape_node(
                Geometry::Path(segs),
                Paint::None,
                accent_paint,
                if mark == ChartMark::Sparkline {
                    1.5
                } else {
                    2.0
                },
            ));
        }
        ChartMark::Area => {
            flags |= FLAG_LINEAR_GRADIENT;
            grad_top = accent_fill_light;
            grad_bottom = 0x2563_EB05u32;
            let base_y = project_y(min_y);
            let mut fill_segs = Vec::with_capacity(points.len() + 3);
            let mut stroke_segs = Vec::with_capacity(points.len());
            for (i, p) in points.iter().enumerate() {
                let (px, py) = (project_x(p.x), project_y(p.y));
                if i == 0 {
                    fill_segs.push(Seg::Move(px, base_y));
                    fill_segs.push(Seg::Line(px, py));
                    stroke_segs.push(Seg::Move(px, py));
                } else {
                    fill_segs.push(Seg::Line(px, py));
                    stroke_segs.push(Seg::Line(px, py));
                }
                hit_targets.push(make_target(px, py, series_idx, i, p, fmt));
            }
            let last_x = project_x(points.last().unwrap().x);
            fill_segs.push(Seg::Line(last_x, base_y));
            fill_segs.push(Seg::Close);
            nodes.push(shape_node(
                Geometry::Path(fill_segs),
                area_paint,
                Paint::None,
                0.0,
            ));
            nodes.push(shape_node(
                Geometry::Path(stroke_segs),
                Paint::None,
                accent_paint,
                2.0,
            ));
        }
        ChartMark::Bar => {
            let slot_w = plot_w / (points.len() as f32);
            let bar_w = (slot_w * 0.72).max(1.0);
            let zero_y = project_y(0.0);
            for (i, p) in points.iter().enumerate() {
                let cx = pad + (i as f32 + 0.5) * slot_w;
                let py = project_y(p.y);
                // A value too small to see still gets one unit; zero gets none.
                let h = if p.y == 0.0 {
                    0.0
                } else {
                    (zero_y - py).abs().max(1.0)
                };
                let top = if p.y > 0.0 { zero_y - h } else { zero_y };
                nodes.push(shape_node(
                    Geometry::Rect {
                        x: cx - bar_w * 0.5,
                        y: top,
                        w: bar_w,
                        h,
                        rx: 2.0f32.min(bar_w * 0.25),
                        ry: 2.0f32.min(h * 0.25),
                    },
                    accent_paint,
                    Paint::None,
                    0.0,
                ));
                hit_targets.push(make_target(cx, py, series_idx, i, p, fmt));
            }
        }
        ChartMark::Scatter => {
            let r = 3.5f32;
            for (i, p) in points.iter().enumerate() {
                let (px, py) = (project_x(p.x), project_y(p.y));
                nodes.push(shape_node(
                    Geometry::Ellipse {
                        cx: px,
                        cy: py,
                        rx: r,
                        ry: r,
                    },
                    accent_paint,
                    Paint::None,
                    0.0,
                ));
                hit_targets.push(make_target(px, py, series_idx, i, p, fmt));
            }
        }
        ChartMark::Pie => {
            let total: f64 = points.iter().map(|p| p.y.max(0.0)).sum();
            let denom = if total <= 1e-12 { 1.0 } else { total };
            let cx = viewport_w * 0.5;
            let cy = viewport_h * 0.5;
            let radius = (plot_w.min(plot_h) * 0.5).max(1.0);
            let mut angle = -std::f64::consts::FRAC_PI_2;
            let palette = [
                (0x2563_EBFFu32, 0x60A5_FAFFu32),
                (0x0D94_88FFu32, 0x2DD4_BFFFu32),
                (0xD977_06FFu32, 0xFBBF_24FFu32),
                (0xDC26_26FFu32, 0xF871_71FFu32),
                (0x7C3A_EDFFu32, 0xA78B_FAFFu32),
            ];
            for (i, p) in points.iter().enumerate() {
                let sweep = (p.y.max(0.0) / denom) * std::f64::consts::TAU;
                if sweep <= 1e-5 {
                    continue;
                }
                let segs = pie_wedge_segments(cx, cy, radius, angle, sweep);
                let (light, dark) = palette[i % palette.len()];
                nodes.push(shape_node(
                    Geometry::Path(segs),
                    Paint::Color { light, dark },
                    Paint::None,
                    0.0,
                ));
                let mid = angle + sweep * 0.5;
                let tx = cx + (radius * 0.65) * (mid.cos() as f32);
                let ty = cy + (radius * 0.65) * (mid.sin() as f32);
                hit_targets.push(make_target(tx, ty, series_idx, i, p, fmt));
                angle += sweep;
            }
        }
    }

    // Keep scrub targets monotonically sorted by x for O(log P) lookup.
    hit_targets.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.point_idx.cmp(&b.point_idx)));

    let record = Record {
        view_box: Some([0.0, 0.0, viewport_w, viewport_h]),
        align: Align::Fit(1, 1),
        slice: false,
        label: Some(format!("{series_name} chart ({} points)", points.len())),
        nodes,
        rows: Vec::new(),
    };
    let wire = try_encode(&record)?;
    validate_runtime_wire(&wire).map_err(|e| format!("runtime vector rejected: {e}"))?;

    let (x_ticks, y_ticks, legend) = if mark == ChartMark::Sparkline {
        (Vec::new(), Vec::new(), Vec::new())
    } else {
        let mid_x = min_x + 0.5 * (max_x - min_x);
        let mid_y = min_y + 0.5 * (max_y - min_y);
        (
            vec![
                format_number(min_x, NumFmt::Fixed0),
                format_number(mid_x, NumFmt::Fixed0),
                format_number(max_x, NumFmt::Fixed0),
            ],
            vec![
                format_number(min_y, fmt),
                format_number(mid_y, fmt),
                format_number(max_y, fmt),
            ],
            vec![series_name.to_string()],
        )
    };

    let hit_targets_wire = encode_hit_targets_wire(&hit_targets);
    let wire_b64 = encode_base64(&wire);

    Ok(ChartVectorLowering {
        mark,
        wire,
        wire_b64,
        flags,
        fill_role: 1,
        stroke_role: 1,
        grad_top,
        grad_bottom,
        x_min: min_x as f32,
        x_max: max_x as f32,
        y_min: min_y as f32,
        y_max: max_y as f32,
        hit_targets,
        hit_targets_wire,
        x_ticks,
        y_ticks,
        legend,
    })
}

fn shape_node(geometry: Geometry, fill: Paint, stroke: Paint, width: f32) -> Node {
    Node {
        parent: None,
        transform: None,
        opacity: 1.0,
        shape: Some(Shape {
            geometry,
            fill,
            fill_opacity: 1.0,
            even_odd: false,
            stroke,
            stroke_opacity: 1.0,
            width,
            cap: Cap::Round,
            join: Join::Round,
            miter: 4.0,
            dashes: Vec::new(),
            dash_offset: 0.0,
        }),
    }
}

fn make_target(
    px: f32,
    py: f32,
    series_idx: u16,
    point_idx: usize,
    p: &SeriesPoint,
    fmt: NumFmt,
) -> ChartHitTarget {
    let mut label = String::with_capacity(24);
    format_number_into(p.x, NumFmt::Fixed0, &mut label);
    label.push_str(": ");
    format_number_into(p.y, fmt, &mut label);
    ChartHitTarget {
        x: px,
        y: py,
        series_idx: u32::from(series_idx),
        point_idx: point_idx as u32,
        raw_x: p.x,
        raw_y: p.y,
        label,
    }
}

fn pie_wedge_segments(cx: f32, cy: f32, r: f32, start: f64, sweep: f64) -> Vec<Seg> {
    let steps = ((sweep / std::f64::consts::FRAC_PI_2).ceil() as usize).clamp(1, 4);
    let step = sweep / (steps as f64);
    let mut segs = Vec::with_capacity(steps + 3);
    let x0 = cx + r * (start.cos() as f32);
    let y0 = cy + r * (start.sin() as f32);
    segs.push(Seg::Move(cx, cy));
    segs.push(Seg::Line(x0, y0));
    let mut a = start;
    for _ in 0..steps {
        let b = a + step;
        let k = (4.0 / 3.0) * (step * 0.25).tan();
        let (sa, ca) = (a.sin(), a.cos());
        let (sb, cb) = (b.sin(), b.cos());
        let c1x = cx + r * ((ca - k * sa) as f32);
        let c1y = cy + r * ((sa + k * ca) as f32);
        let c2x = cx + r * ((cb + k * sb) as f32);
        let c2y = cy + r * ((sb - k * cb) as f32);
        let ex = cx + r * (cb as f32);
        let ey = cy + r * (sb as f32);
        segs.push(Seg::Cubic(c1x, c1y, c2x, c2y, ex, ey));
        a = b;
    }
    segs.push(Seg::Close);
    segs
}

/// Compact newline-delimited UTF-8 encoding for `exact_scene::VectorHitTarget.targets`.
pub fn encode_hit_targets_wire(targets: &[ChartHitTarget]) -> String {
    let mut out = String::with_capacity(targets.len() * 32);
    for (i, t) in targets.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let _ = write!(
            out,
            "{:.2}|{:.2}|{}|{}|",
            t.x, t.y, t.series_idx, t.point_idx
        );
        let bytes = t.label.as_bytes();
        let mut start = 0usize;
        for (idx, &b) in bytes.iter().enumerate() {
            if matches!(b, b'\n' | b'\r' | b'|') {
                out.push_str(&t.label[start..idx]);
                out.push(' ');
                start = idx + 1;
            }
        }
        out.push_str(&t.label[start..]);
    }
    out
}

/// Standard RFC 4648 base64 encoding for shipping validated binary `VectorRecord` in `scene` UTF-8.
pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(bytes.len().div_ceil(3) * 4);
    let mut chunks = bytes.chunks_exact(3);
    for chunk in &mut chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.extend_from_slice(&[
            TABLE[((n >> 18) & 63) as usize],
            TABLE[((n >> 12) & 63) as usize],
            TABLE[((n >> 6) & 63) as usize],
            TABLE[(n & 63) as usize],
        ]);
    }
    let rem = chunks.remainder();
    match rem.len() {
        1 => {
            let n = u32::from(rem[0]) << 16;
            out.extend_from_slice(&[
                TABLE[((n >> 18) & 63) as usize],
                TABLE[((n >> 12) & 63) as usize],
                b'=',
                b'=',
            ]);
        }
        2 => {
            let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
            out.extend_from_slice(&[
                TABLE[((n >> 18) & 63) as usize],
                TABLE[((n >> 12) & 63) as usize],
                TABLE[((n >> 6) & 63) as usize],
                b'=',
            ]);
        }
        _ => {}
    }
    String::from_utf8(out).expect("base64 table is ASCII")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_target_wire_sanitizes_control_delimiters_and_base64_matches_rfc4648() {
        let targets = vec![
            ChartHitTarget {
                series_idx: 0,
                point_idx: 1,
                x: 12.345,
                y: 67.89,
                raw_x: 1.0,
                raw_y: 2.5,
                label: "a|b\nc\rd".into(),
            },
            ChartHitTarget {
                series_idx: 2,
                point_idx: 3,
                x: 100.0,
                y: 200.0,
                raw_x: 4.0,
                raw_y: 5.0,
                label: "clean".into(),
            },
        ];
        assert_eq!(
            encode_hit_targets_wire(&targets),
            "12.35|67.89|0|1|a b c d\n100.00|200.00|2|3|clean"
        );
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }
}
