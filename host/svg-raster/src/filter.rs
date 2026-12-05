//! Filter primitives (LLP 1055.000 D14; Filter Effects 1 §9, §15): a
//! resolved chain run over an island that covers the filter region.
//!
//! Working images are premultiplied RGBA in `f32`, each tagged with its
//! colour space; an input is converted to a primitive's
//! `color-interpolation-filters` space when it is read, and the last result
//! back to sRGB. Pixels outside a primitive's subregion are transparent.

use exact_svg_filter::{CompositeOp, Filter, Input, Op, Primitive, Transfer};

mod blend;
mod light;
mod noise;

/// A working image.
pub(crate) struct Img {
    pub(crate) w: usize,
    pub(crate) h: usize,
    /// Premultiplied RGBA, 0–1.
    pub(crate) px: Vec<f32>,
    /// linearRGB (else sRGB).
    pub(crate) linear: bool,
}

#[cfg(test)]
mod track {
    use std::cell::Cell;

    thread_local! {
        static LIVE: Cell<usize> = const { Cell::new(0) };
        static PEAK: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn reset() {
        LIVE.with(|c| c.set(0));
        PEAK.with(|c| c.set(0));
    }

    pub(super) fn peak() -> usize {
        PEAK.with(|c| c.get())
    }

    pub(super) fn alloc() {
        LIVE.with(|l| {
            let n = l.get() + 1;
            l.set(n);
            PEAK.with(|p| {
                if n > p.get() {
                    p.set(n);
                }
            });
        });
    }

    pub(super) fn free() {
        LIVE.with(|l| l.set(l.get().saturating_sub(1)));
    }
}

impl Clone for Img {
    fn clone(&self) -> Self {
        #[cfg(test)]
        track::alloc();
        Img {
            w: self.w,
            h: self.h,
            px: self.px.clone(),
            linear: self.linear,
        }
    }
}

#[cfg(test)]
impl Drop for Img {
    fn drop(&mut self) {
        track::free();
    }
}

/// A pixel rectangle: x0, y0, x1, y1 (exclusive).
pub(crate) type Rect = (usize, usize, usize, usize);

impl Img {
    pub(crate) fn clear(w: usize, h: usize, linear: bool) -> Img {
        #[cfg(test)]
        track::alloc();
        Img {
            w,
            h,
            px: vec![0.0; w * h * 4],
            linear,
        }
    }

    /// Convert in place to the other colour space, when it is not already there.
    fn into_space(mut self, linear: bool) -> Img {
        if self.linear == linear {
            return self;
        }
        self.linear = linear;
        for p in self.px.as_chunks_mut::<4>().0 {
            let a = p[3];
            if a <= 0.0 {
                continue;
            }
            for c in &mut p[..3] {
                let v = (*c / a).clamp(0.0, 1.0);
                *c = if linear { to_linear(v) } else { to_srgb(v) } * a;
            }
        }
        self
    }

    /// The image in the other colour space, when it is not already there.
    fn to_space(&self, linear: bool) -> Img {
        self.clone().into_space(linear)
    }

    /// Transparent outside `r`.
    fn keep(&mut self, r: Rect) {
        for y in 0..self.h {
            for x in 0..self.w {
                if x < r.0 || x >= r.2 || y < r.1 || y >= r.3 {
                    let i = (y * self.w + x) * 4;
                    self.px[i..i + 4].fill(0.0);
                }
            }
        }
    }
}

/// sRGB to linear light (one channel, 0–1).
pub(crate) fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear light to sRGB.
pub(crate) fn to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Where the island is: the filter region's origin in user units, and
/// pixels per user unit on each axis.
#[derive(Debug, Clone, Copy)]
pub struct Space {
    /// The region's x, y in user units: the island's (0, 0).
    pub origin: (f32, f32),
    /// Pixels per user unit.
    pub scale: (f32, f32),
}

/// The last primitive index that reads each primitive's result, if any.
fn last_uses(primitives: &[Primitive]) -> Vec<Option<usize>> {
    let mut last = vec![None; primitives.len()];
    let mut mark = |i: usize, input: Input| {
        if let Input::Result(n) = input {
            let j = n as usize;
            if j < i {
                last[j] = Some(i);
            }
        }
    };
    for (i, p) in primitives.iter().enumerate() {
        mark(i, p.inputs[0]);
        mark(i, p.inputs[1]);
        if let Op::Merge(inputs) = &p.op {
            for &in_i in inputs {
                mark(i, in_i);
            }
        }
    }
    last
}

/// Peak simultaneous `Img` buffers (`16` bytes/px each) held by [`run`],
/// matching the liveness release order in [`run`].
pub fn peak_working_images(filter: &Filter) -> usize {
    let last_use = last_uses(&filter.primitives);
    let mut peak = 1usize; // `source`
    for (i, p) in filter.primitives.iter().enumerate() {
        let live_results = (0..i)
            .filter(|&j| last_use[j].is_some_and(|end| end >= i))
            .count();
        let scratch = match &p.op {
            Op::DropShadow(..)
            | Op::Composite(..)
            | Op::Blend(_)
            | Op::Displacement(..)
            | Op::Merge(_) => 3,
            Op::Offset(..) | Op::Tile | Op::Convolve(_) | Op::Lighting(_) | Op::Morphology(..) => 2,
            Op::Blur(..)
            | Op::ColorMatrix(_)
            | Op::ComponentTransfer(_)
            | Op::Flood(_)
            | Op::Turbulence(..) => 1,
        };
        peak = peak.max(1 + live_results + scratch);
    }
    peak
}

/// Peak bytes per island pixel needed to execute `filter` through [`run`]:
/// the caller's RGBA8 island and upload copy (8 bytes/px) plus every
/// simultaneously live `f32` RGBA working image (16 bytes/px each).
pub fn working_bytes_per_pixel(filter: &Filter) -> usize {
    8usize.saturating_add(16usize.saturating_mul(peak_working_images(filter)))
}

/// Run `filter` over `pixels` (premultiplied sRGB RGBA8, `w × h`, covering
/// the filter region), in place: the element as drawn in, the filtered
/// element out.
pub fn run(filter: &Filter, pixels: &mut [u8], w: usize, h: usize, space: Space) {
    if pixels.len() != w * h * 4 {
        return;
    }
    let mut source = Img::clear(w, h, false);
    for (d, s) in source.px.iter_mut().zip(pixels.iter()) {
        *d = *s as f32 / 255.0;
    }
    let last_use = last_uses(&filter.primitives);
    let mut results: Vec<(Option<Img>, Rect)> = Vec::with_capacity(filter.primitives.len());
    for (i, p) in filter.primitives.iter().enumerate() {
        let rect = subregion(p, space, w, h);
        let mut out = primitive(p, &source, &results, rect, space);
        out.keep(rect);
        for (j, (slot, _)) in results.iter_mut().enumerate() {
            if last_use[j].is_none_or(|end| end <= i) {
                *slot = None;
            }
        }
        let keep = i + 1 == filter.primitives.len() || last_use[i].is_some();
        results.push((keep.then_some(out), rect));
    }
    drop(source);
    let last = results.pop().and_then(|(img, _)| img);
    drop(results);
    let last = last.map(|img| img.into_space(false));
    for (i, d) in pixels.iter_mut().enumerate() {
        *d = last
            .as_ref()
            .map_or(0, |l| (l.px[i].clamp(0.0, 1.0) * 255.0).round() as u8);
    }
}

/// A primitive's subregion in pixels, within the island.
fn subregion(p: &Primitive, s: Space, w: usize, h: usize) -> Rect {
    let (x, y, sw, sh) = p.subregion;
    let px =
        |v: f32, o: f32, k: f32, max: usize| ((v - o) * k).round().clamp(0.0, max as f32) as usize;
    (
        px(x, s.origin.0, s.scale.0, w),
        px(y, s.origin.1, s.scale.1, h),
        px(x + sw, s.origin.0, s.scale.0, w),
        px(y + sh, s.origin.1, s.scale.1, h),
    )
}

fn input(i: Input, source: &Img, results: &[(Option<Img>, Rect)], linear: bool) -> Img {
    match i {
        Input::SourceGraphic => source.to_space(linear),
        Input::SourceAlpha => {
            let mut a = Img::clear(source.w, source.h, linear);
            for (d, s) in
                a.px.as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(source.px.as_chunks::<4>().0)
            {
                d[3] = s[3];
            }
            a
        }
        Input::Result(n) => match results.get(n as usize) {
            Some((Some(img), _)) => img.to_space(linear),
            _ => Img::clear(source.w, source.h, linear),
        },
        Input::None => Img::clear(source.w, source.h, linear),
    }
}

fn primitive(
    p: &Primitive,
    source: &Img,
    results: &[(Option<Img>, Rect)],
    rect: Rect,
    s: Space,
) -> Img {
    let lin = p.linear;
    let a = || input(p.inputs[0], source, results, lin);
    let b = || input(p.inputs[1], source, results, lin);
    let (w, h) = (source.w, source.h);
    match &p.op {
        Op::Blur(sx, sy) => blur(a(), sx * s.scale.0, sy * s.scale.1),
        Op::Offset(dx, dy) => offset(&a(), dx * s.scale.0, dy * s.scale.1),
        Op::Flood(c) => flood(w, h, *c, lin, rect),
        Op::Composite(op, k) => composite(&a(), &b(), *op, *k),
        Op::Merge(inputs) => {
            let mut out = Img::clear(w, h, lin);
            for i in inputs {
                out = composite(
                    &input(*i, source, results, lin),
                    &out,
                    CompositeOp::Over,
                    [0.0; 4],
                );
            }
            out
        }
        Op::ColorMatrix(m) => unpremultiplied(a(), |c| {
            let mut o = [0.0; 4];
            for (r, v) in o.iter_mut().enumerate() {
                let row = &m[r * 5..r * 5 + 5];
                *v = row[0] * c[0] + row[1] * c[1] + row[2] * c[2] + row[3] * c[3] + row[4];
            }
            o
        }),
        Op::DropShadow(sx, sy, dx, dy, color) => {
            let src = a();
            let mut alpha = Img::clear(w, h, lin);
            for (d, s) in alpha
                .px
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(src.px.as_chunks::<4>().0)
            {
                d[3] = s[3];
            }
            let blurred = blur(alpha, sx * s.scale.0, sy * s.scale.1);
            let mut shadow = offset(&blurred, dx * s.scale.0, dy * s.scale.1);
            drop(blurred);
            let conv = |v: f32| if lin { to_linear(v) } else { v };
            let ca = color[3].clamp(0.0, 1.0);
            let tint = [
                conv(color[0]) * ca,
                conv(color[1]) * ca,
                conv(color[2]) * ca,
                ca,
            ];
            for px in shadow.px.as_chunks_mut::<4>().0 {
                let da = px[3];
                for c in 0..4 {
                    px[c] = tint[c] * da;
                }
            }
            composite(&src, &shadow, CompositeOp::Over, [0.0; 4])
        }
        Op::Blend(mode) => blend::blend(&a(), &b(), *mode),
        Op::Morphology(dilate, rx, ry) => morphology(a(), *dilate, rx * s.scale.0, ry * s.scale.1),
        Op::ComponentTransfer(funcs) => unpremultiplied(a(), |c| {
            let mut o = c;
            for (v, f) in o.iter_mut().zip(funcs.iter()) {
                *v = transfer(f, *v);
            }
            o
        }),
        Op::Tile => {
            let src = a();
            let from = match p.inputs[0] {
                Input::Result(n) => results.get(n as usize).map_or((0, 0, w, h), |r| r.1),
                _ => (0, 0, w, h),
            };
            tile(&src, from, rect)
        }
        Op::Turbulence(bx, by, octaves, seed, fractal, stitch) => noise::turbulence(
            w,
            h,
            lin,
            rect,
            s,
            noise::Params {
                base: (*bx, *by),
                octaves: *octaves,
                seed: *seed,
                fractal: *fractal,
                stitch: *stitch,
                tile: p.subregion,
            },
        ),
        Op::Displacement(scale, xc, yc) => {
            displace(&a(), &b(), scale * s.scale.0, scale * s.scale.1, *xc, *yc)
        }
        Op::Convolve(c) => light::convolve(&a(), c),
        Op::Lighting(l) => light::lighting(&a(), l, lin, s),
    }
}

/// A σ per axis in pixels, as Filter Effects 1 §15.6 says: three box blurs
/// when σ ≥ 2, else a true Gaussian kernel.
pub(crate) fn blur(mut img: Img, sx: f32, sy: f32) -> Img {
    if !(sx.is_finite() && sy.is_finite()) {
        img.px.fill(0.0);
        return img;
    }
    // A negative σ disables the blur (Filter Effects 1 §9.14: the result is
    // the input); on one axis it is zero there, as Chrome draws it.
    let (sx, sy) = (sx.max(0.0), sy.max(0.0));
    let (w, h) = (img.w, img.h);
    if sx > 0.0 {
        pass(&mut img.px, w, h, 4, w * 4, sx);
    }
    if sy > 0.0 {
        pass(&mut img.px, h, w, w * 4, 4, sy);
    }
    img
}

/// Blur `lines` lines of `len` pixels, `step` floats apart along a line and
/// `stride` floats between lines' starts.
fn pass(px: &mut [f32], len: usize, lines: usize, step: usize, stride: usize, sigma: f32) {
    let mut line = vec![0.0f32; len * 4];
    let mut tmp = vec![0.0f32; len * 4];
    let small_kernel = (sigma < 2.0).then(|| {
        let r = (sigma * 3.0).ceil() as isize;
        let weights: Vec<f32> = (-r..=r)
            .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
            .collect();
        let total: f32 = weights.iter().sum();
        (r, weights, total)
    });
    for l in 0..lines {
        let base = l * stride;
        for i in 0..len {
            line[i * 4..i * 4 + 4].copy_from_slice(&px[base + i * step..base + i * step + 4]);
        }
        if let Some((r, weights, total)) = small_kernel.as_ref() {
            let r = *r;
            let total = *total;
            #[cfg(target_arch = "aarch64")]
            let used_neon = if has_neon() {
                // SAFETY: `has_neon()` verified NEON support; `line`/`tmp` have `len * 4` floats.
                #[allow(unsafe_code)]
                unsafe {
                    convolve_small_neon(&line, &mut tmp, len, r, weights, total);
                }
                true
            } else {
                false
            };
            #[cfg(not(target_arch = "aarch64"))]
            let used_neon = false;
            if !used_neon {
                for i in 0..len as isize {
                    let mut acc = [0.0f32; 4];
                    for (k, &wgt) in weights.iter().enumerate() {
                        let j = i + k as isize - r;
                        if j < 0 || j >= len as isize {
                            continue;
                        }
                        let off = j as usize * 4;
                        acc[0] += line[off] * wgt;
                        acc[1] += line[off + 1] * wgt;
                        acc[2] += line[off + 2] * wgt;
                        acc[3] += line[off + 3] * wgt;
                    }
                    let out = i as usize * 4;
                    tmp[out] = acc[0] / total;
                    tmp[out + 1] = acc[1] / total;
                    tmp[out + 2] = acc[2] / total;
                    tmp[out + 3] = acc[3] / total;
                }
            }
            std::mem::swap(&mut line, &mut tmp);
        } else {
            let d =
                (sigma * 3.0 * (2.0 * std::f32::consts::PI).sqrt() / 4.0 + 0.5).floor() as usize;
            let d = d.max(1);
            if d % 2 == 1 {
                let r = (d - 1) / 2;
                for _ in 0..3 {
                    boxed(&line, &mut tmp, len, r, r);
                    std::mem::swap(&mut line, &mut tmp);
                }
            } else {
                boxed(&line, &mut tmp, len, d / 2, d / 2 - 1);
                boxed(&tmp, &mut line, len, d / 2 - 1, d / 2);
                boxed(&line, &mut tmp, len, d / 2, d / 2);
                std::mem::swap(&mut line, &mut tmp);
            }
        }
        for i in 0..len {
            px[base + i * step..base + i * step + 4].copy_from_slice(&line[i * 4..i * 4 + 4]);
        }
    }
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn has_neon() -> bool {
    #[cfg(target_vendor = "apple")]
    {
        true
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        std::arch::is_aarch64_feature_detected!("neon")
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
#[allow(unsafe_code)]
unsafe fn convolve_small_neon(
    line: &[f32],
    tmp: &mut [f32],
    len: usize,
    r: isize,
    weights: &[f32],
    total: f32,
) {
    use std::arch::aarch64::*;
    assert!(line.len() >= len * 4 && tmp.len() >= len * 4);
    let vtotal = vdupq_n_f32(total);
    let lp = line.as_ptr();
    let tp = tmp.as_mut_ptr();
    for i in 0..len as isize {
        let mut acc = vdupq_n_f32(0.0);
        for (k, &wgt) in weights.iter().enumerate() {
            let j = i + k as isize - r;
            if j < 0 || j >= len as isize {
                continue;
            }
            let px4 = vld1q_f32(lp.add(j as usize * 4));
            acc = vaddq_f32(acc, vmulq_f32(px4, vdupq_n_f32(wgt)));
        }
        vst1q_f32(tp.add(i as usize * 4), vdivq_f32(acc, vtotal));
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
#[allow(unsafe_code)]
unsafe fn boxed_neon(
    src: &[f32],
    dst: &mut [f32],
    len: usize,
    left: usize,
    right: usize,
    size: f32,
) {
    use std::arch::aarch64::*;
    assert!(src.len() >= len * 4 && dst.len() >= len * 4);
    let mut acc = vdupq_n_f32(0.0);
    let vsize = vdupq_n_f32(size);
    let sp = src.as_ptr();
    let dp = dst.as_mut_ptr();
    for j in 0..=right.min(len - 1) {
        acc = vaddq_f32(acc, vld1q_f32(sp.add(j * 4)));
    }
    for i in 0..len {
        vst1q_f32(dp.add(i * 4), vdivq_f32(acc, vsize));
        let add = i + right + 1;
        if add < len {
            acc = vaddq_f32(acc, vld1q_f32(sp.add(add * 4)));
        }
        if i >= left {
            acc = vsubq_f32(acc, vld1q_f32(sp.add((i - left) * 4)));
        }
    }
}

/// A box blur over `[i − left, i + right]`, transparent past the ends.
fn boxed(src: &[f32], dst: &mut [f32], len: usize, left: usize, right: usize) {
    if len == 0 {
        return;
    }
    let size = (left + right + 1) as f32;
    #[cfg(target_arch = "aarch64")]
    if has_neon() {
        // SAFETY: `has_neon()` verified NEON support; `boxed_neon` asserts slice lengths.
        #[allow(unsafe_code)]
        unsafe {
            boxed_neon(src, dst, len, left, right, size);
        }
        return;
    }
    {
        let mut acc = [0.0f32; 4];
        // The window for i = 0 is [−left, right].
        for j in 0..=right.min(len.saturating_sub(1)) {
            for c in 0..4 {
                acc[c] += src[j * 4 + c];
            }
        }
        for i in 0..len {
            for c in 0..4 {
                dst[i * 4 + c] = acc[c] / size;
            }
            let add = i + right + 1;
            if add < len {
                for c in 0..4 {
                    acc[c] += src[add * 4 + c];
                }
            }
            if i >= left {
                let sub = i - left;
                for c in 0..4 {
                    acc[c] -= src[sub * 4 + c];
                }
            }
        }
    }
}

fn offset(img: &Img, dx: f32, dy: f32) -> Img {
    // Past the image's size every pixel leaves it, so the vector stops
    // there and the subtractions below stay within `isize`.
    let (w, h) = (img.w as f32, img.h as f32);
    let (dx, dy) = (
        dx.round().clamp(-w, w) as isize,
        dy.round().clamp(-h, h) as isize,
    );
    let mut out = Img::clear(img.w, img.h, img.linear);
    for y in 0..img.h as isize {
        let sy = y - dy;
        if sy < 0 || sy >= img.h as isize {
            continue;
        }
        for x in 0..img.w as isize {
            let sx = x - dx;
            if sx < 0 || sx >= img.w as isize {
                continue;
            }
            let (d, s) = (
                ((y as usize) * img.w + x as usize) * 4,
                ((sy as usize) * img.w + sx as usize) * 4,
            );
            out.px[d..d + 4].copy_from_slice(&img.px[s..s + 4]);
        }
    }
    out
}

/// A straight sRGB colour over `rect`, in the primitive's space.
fn flood(w: usize, h: usize, c: [f32; 4], linear: bool, rect: Rect) -> Img {
    let mut out = Img::clear(w, h, linear);
    let conv = |v: f32| if linear { to_linear(v) } else { v };
    let a = c[3].clamp(0.0, 1.0);
    let px = [conv(c[0]) * a, conv(c[1]) * a, conv(c[2]) * a, a];
    for y in rect.1..rect.3 {
        for x in rect.0..rect.2 {
            let i = (y * w + x) * 4;
            out.px[i..i + 4].copy_from_slice(&px);
        }
    }
    out
}

/// `a` (in) composited with `b` (in2).
pub(crate) fn composite(a: &Img, b: &Img, op: CompositeOp, k: [f32; 4]) -> Img {
    let mut out = Img::clear(a.w, a.h, a.linear);
    for ((o, s), d) in out
        .px
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(a.px.as_chunks::<4>().0)
        .zip(b.px.as_chunks::<4>().0)
    {
        let (sa, da) = (s[3], d[3]);
        for c in 0..4 {
            o[c] = match op {
                CompositeOp::Over => s[c] + d[c] * (1.0 - sa),
                CompositeOp::In => s[c] * da,
                CompositeOp::Out => s[c] * (1.0 - da),
                CompositeOp::Atop => s[c] * da + d[c] * (1.0 - sa),
                CompositeOp::Xor => s[c] * (1.0 - da) + d[c] * (1.0 - sa),
                CompositeOp::Lighter => (s[c] + d[c]).min(1.0),
                CompositeOp::Arithmetic => {
                    (k[0] * s[c] * d[c] + k[1] * s[c] + k[2] * d[c] + k[3]).clamp(0.0, 1.0)
                }
            };
        }
        if op == CompositeOp::Arithmetic {
            for c in 0..3 {
                o[c] = o[c].min(o[3]);
            }
        }
    }
    out
}

/// `f` over each pixel's unpremultiplied colour; the result clamped and
/// premultiplied again.
fn unpremultiplied(mut img: Img, f: impl Fn([f32; 4]) -> [f32; 4]) -> Img {
    for p in img.px.as_chunks_mut::<4>().0 {
        let a = p[3];
        let c = if a > 0.0 {
            [p[0] / a, p[1] / a, p[2] / a, a]
        } else {
            [0.0, 0.0, 0.0, 0.0]
        };
        let o = f(c).map(|v| v.clamp(0.0, 1.0));
        p.copy_from_slice(&[o[0] * o[3], o[1] * o[3], o[2] * o[3], o[3]]);
    }
    img
}

fn transfer(f: &Transfer, c: f32) -> f32 {
    match f {
        Transfer::Identity => c,
        Transfer::Table(v) if v.len() > 1 => {
            let n = v.len() - 1;
            let k = ((c * n as f32).floor() as usize).min(n - 1);
            let t = c * n as f32 - k as f32;
            v[k] + (v[k + 1] - v[k]) * t
        }
        Transfer::Table(v) | Transfer::Discrete(v) if v.len() == 1 => v[0],
        Transfer::Table(_) => c,
        Transfer::Discrete(v) if v.is_empty() => c,
        Transfer::Discrete(v) => {
            let n = v.len();
            v[((c * n as f32).floor() as usize).min(n - 1)]
        }
        Transfer::Linear(slope, intercept) => slope * c + intercept,
        Transfer::Gamma(amp, exp, off) => amp * c.powf(*exp) + off,
    }
}

/// Erode (min) or dilate (max) over a box of radius `rx × ry` pixels.
fn morphology(img: Img, dilate: bool, rx: f32, ry: f32) -> Img {
    // A negative radius disables the operation (Filter Effects 1 §9.17: the
    // result is the input); on one axis it is zero there, as Chrome draws it.
    let (rx, ry) = (rx.max(0.0), ry.max(0.0));
    let (w, h) = (img.w as isize, img.h as isize);
    // A window wider than the image sees past both edges from every pixel
    // as one exactly as wide does: the same picture, bounded work.
    let (rx, ry) = ((rx.round() as isize).min(w), (ry.round() as isize).min(h));
    let pick = |a: f32, b: f32| if dilate { a.max(b) } else { a.min(b) };
    let start = if dilate { 0.0 } else { 1.0 };
    let (iw, ih, linear) = (img.w, img.h, img.linear);
    let mut mid = Img::clear(iw, ih, linear);
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let mut v = start;
                for k in -rx..=rx {
                    let sx = x + k;
                    let s = if (0..w).contains(&sx) {
                        img.px[((y * w + sx) * 4 + c) as usize]
                    } else {
                        0.0
                    };
                    v = pick(v, s);
                }
                mid.px[((y * w + x) * 4 + c) as usize] = v;
            }
        }
    }
    drop(img);
    let mut out = Img::clear(iw, ih, linear);
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let mut v = start;
                for k in -ry..=ry {
                    let sy = y + k;
                    let s = if (0..h).contains(&sy) {
                        mid.px[((sy * w + x) * 4 + c) as usize]
                    } else {
                        0.0
                    };
                    v = pick(v, s);
                }
                out.px[((y * w + x) * 4 + c) as usize] = v;
            }
        }
    }
    out
}

/// `src`'s `from` rectangle repeated over `to`, from `from`'s corner.
fn tile(src: &Img, from: Rect, to: Rect) -> Img {
    let mut out = Img::clear(src.w, src.h, src.linear);
    let (fw, fh) = (from.2.saturating_sub(from.0), from.3.saturating_sub(from.1));
    if fw == 0 || fh == 0 {
        return out;
    }
    for y in to.1..to.3 {
        let sy = from.1 + (y + fh - from.1 % fh) % fh;
        for x in to.0..to.2 {
            let sx = from.0 + (x + fw - from.0 % fw) % fw;
            let (d, s) = ((y * src.w + x) * 4, (sy * src.w + sx) * 4);
            out.px[d..d + 4].copy_from_slice(&src.px[s..s + 4]);
        }
    }
    out
}

/// `feDisplacementMap`: `img` sampled at each pixel moved by `map`'s
/// unpremultiplied channels, `scale` pixels per unit of displacement.
fn displace(img: &Img, map: &Img, kx: f32, ky: f32, xc: u8, yc: u8) -> Img {
    let mut out = Img::clear(img.w, img.h, img.linear);
    for y in 0..img.h {
        for x in 0..img.w {
            let i = (y * img.w + x) * 4;
            let a = map.px[i + 3];
            let ch = |c: u8| {
                if c == 3 {
                    a
                } else if a > 0.0 {
                    map.px[i + c as usize] / a
                } else {
                    0.0
                }
            };
            let sx = (x as f32 + kx * (ch(xc) - 0.5)).round() as isize;
            let sy = (y as f32 + ky * (ch(yc) - 0.5)).round() as isize;
            if sx < 0 || sy < 0 || sx >= img.w as isize || sy >= img.h as isize {
                continue;
            }
            let s = (sy as usize * img.w + sx as usize) * 4;
            out.px[i..i + 4].copy_from_slice(&img.px[s..s + 4]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_svg_filter::{Light, Lighting};

    fn one(op: Op, linear: bool) -> Filter {
        Filter {
            region: (0.0, 0.0, 20.0, 20.0),
            primitives: vec![Primitive {
                op,
                inputs: [Input::SourceGraphic, Input::None],
                subregion: (0.0, 0.0, 20.0, 20.0),
                linear,
            }],
        }
    }

    fn square() -> Vec<u8> {
        let mut px = vec![0u8; 20 * 20 * 4];
        for y in 5..15 {
            for x in 5..15 {
                px[(y * 20 + x) * 4..(y * 20 + x) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        px
    }

    const SPACE: Space = Space {
        origin: (0.0, 0.0),
        scale: (1.0, 1.0),
    };

    /// The wire form round-trips every op.
    #[test]
    fn the_chain_crosses_as_numbers() {
        let ops = vec![
            Op::Blur(2.0, 1.0),
            Op::Offset(1.0, -2.0),
            Op::Flood([0.1, 0.2, 0.3, 0.5]),
            Op::Composite(CompositeOp::Arithmetic, [0.0, 0.5, 0.5, 0.0]),
            Op::Merge(vec![Input::SourceAlpha, Input::Result(0)]),
            Op::ColorMatrix([0.5; 20]),
            Op::Blend(3),
            Op::Morphology(true, 1.0, 2.0),
            Op::ComponentTransfer(Box::new([
                Transfer::Identity,
                Transfer::Table(vec![0.0, 1.0]),
                Transfer::Linear(2.0, 0.1),
                Transfer::Gamma(1.0, 2.0, 0.0),
            ])),
            Op::Tile,
            Op::Turbulence(0.05, 0.1, 2, 3.0, true, false),
            Op::Displacement(4.0, 0, 1),
            Op::Convolve(Box::new(exact_svg_filter::Convolve {
                order: (2, 2),
                kernel: vec![1.0, 0.0, 0.0, 1.0],
                divisor: 2.0,
                bias: 0.0,
                target: (0, 1),
                edge: 0,
                preserve_alpha: false,
            })),
            Op::Lighting(Box::new(Lighting {
                specular: true,
                surface_scale: 2.0,
                constant: 1.0,
                exponent: 8.0,
                color: [1.0, 1.0, 1.0],
                light: Light::Spot([1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 1.0, None),
            })),
        ];
        let f = Filter {
            region: (1.0, 2.0, 3.0, 4.0),
            primitives: ops
                .into_iter()
                .map(|op| Primitive {
                    op,
                    inputs: [Input::SourceGraphic, Input::Result(0)],
                    subregion: (1.0, 2.0, 3.0, 4.0),
                    linear: true,
                })
                .collect(),
        };
        assert_eq!(Filter::decode(&f.encode()), Some(f));
        assert_eq!(Filter::decode(&[0.0, 0.0, 1.0, 1.0, 1.0, 99.0]), None);

        // A hand-crafted malformed Convolve never desynchronizes trailing primitives
        // and never overflows direct rasterization.
        let malformed = exact_svg_filter::Convolve {
            order: (u32::MAX, u32::MAX),
            kernel: vec![1.0, 2.0],
            divisor: 1.0,
            bias: 0.0,
            target: (0, 0),
            edge: 0,
            preserve_alpha: false,
        };
        let chain = Filter {
            region: (0.0, 0.0, 4.0, 4.0),
            primitives: vec![
                Primitive {
                    op: Op::Convolve(Box::new(malformed.clone())),
                    inputs: [Input::SourceGraphic, Input::None],
                    subregion: (0.0, 0.0, 4.0, 4.0),
                    linear: false,
                },
                Primitive {
                    op: Op::Flood([1.0, 0.0, 0.0, 1.0]),
                    inputs: [Input::None, Input::None],
                    subregion: (0.0, 0.0, 4.0, 4.0),
                    linear: false,
                },
            ],
        };
        let decoded = Filter::decode(&chain.encode()).expect("wire stays aligned");
        assert_eq!(decoded.primitives[0].op, Op::Flood([0.0; 4]));
        assert_eq!(decoded.primitives[1].op, Op::Flood([1.0, 0.0, 0.0, 1.0]));
        let mut px = vec![255u8; 4 * 4 * 4];
        run(
            &one(Op::Convolve(Box::new(malformed)), false),
            &mut px,
            4,
            4,
            SPACE,
        );
        assert!(px.iter().all(|&b| b == 0));
    }

    /// A blur keeps the total coverage and spreads it; an offset moves it.
    #[test]
    fn blur_spreads_and_offset_moves() {
        let mut px = square();
        run(&one(Op::Blur(2.0, 2.0), false), &mut px, 20, 20, SPACE);
        let alpha: u32 = px.as_chunks::<4>().0.iter().map(|p| p[3] as u32).sum();
        assert!(
            (alpha as f32 / (100.0 * 255.0) - 1.0).abs() < 0.02,
            "{alpha}"
        );
        assert!(px[(10 * 20 + 3) * 4 + 3] > 0, "spread past the edge");
        let mut px = square();
        run(&one(Op::Offset(3.0, 0.0), false), &mut px, 20, 20, SPACE);
        assert_eq!(px[(10 * 20 + 6) * 4 + 3], 0);
        assert_eq!(px[(10 * 20 + 17) * 4 + 3], 255);
    }

    /// A colour matrix works on unpremultiplied sRGB; linearRGB round-trips.
    #[test]
    fn color_matrix_and_spaces() {
        let mut m = [0.0; 20];
        m[2] = 1.0; // R ← B
        m[5] = 1.0; // G ← R
        m[18] = 1.0;
        for linear in [false, true] {
            let mut px = square();
            run(&one(Op::ColorMatrix(m), linear), &mut px, 20, 20, SPACE);
            let i = (10 * 20 + 10) * 4;
            assert_eq!(&px[i..i + 4], &[0, 255, 0, 255]);
        }
    }

    /// Filter Effects 1 §9.14 and §9.17: a negative `stdDeviation` or
    /// `radius` disables the primitive (the result is its input), and on one
    /// axis it acts as zero there, as Chrome draws it; never transparent.
    #[test]
    fn negative_blur_and_morphology_values_pass_the_input_through() {
        let render = |op| {
            let mut px = square();
            run(&one(op, false), &mut px, 20, 20, SPACE);
            px
        };
        let blue = [0.0, 0.0, 1.0, 1.0];
        assert!(render(Op::Blur(-1.0, -1.0)) == square());
        assert!(render(Op::Blur(-1.0, 2.0)) == render(Op::Blur(0.0, 2.0)));
        assert!(
            render(Op::DropShadow(-1.0, -1.0, 3.0, 3.0, blue))
                == render(Op::DropShadow(0.0, 0.0, 3.0, 3.0, blue))
        );
        assert!(render(Op::Morphology(true, -1.0, -1.0)) == square());
        assert!(render(Op::Morphology(true, -1.0, 3.0)) == render(Op::Morphology(true, 0.0, 3.0)));
    }

    /// Filter Effects 1 §15.19: an offset moves the input by its vector,
    /// so one longer than the image moves every pixel out of it, however
    /// long (here past `isize`), on its own or in a drop shadow.
    #[test]
    fn an_offset_past_the_image_leaves_it_transparent() {
        let blue = [0.0, 0.0, 1.0, 1.0];
        for (dx, dy) in [
            (-1.0e30, 0.0),
            (0.0, -1.0e30),
            (1.0e30, 1.0e30),
            (20.0, 0.0),
        ] {
            let mut px = square();
            run(&one(Op::Offset(dx, dy), false), &mut px, 20, 20, SPACE);
            assert!(px.iter().all(|&b| b == 0), "({dx}, {dy})");
            let mut px = square();
            run(
                &one(Op::DropShadow(0.0, 0.0, dx, dy, blue), false),
                &mut px,
                20,
                20,
                SPACE,
            );
            assert!(px == square(), "drop shadow ({dx}, {dy})");
        }
    }

    #[test]
    fn turbulence_truncates_fractional_seeds() {
        for fractal in [false, true] {
            for stitch in [false, true] {
                let render = |seed| {
                    let mut px = square();
                    run(
                        &one(Op::Turbulence(0.033, 0.07, 2, seed, fractal, stitch), true),
                        &mut px,
                        20,
                        20,
                        SPACE,
                    );
                    px
                };
                assert_ne!(render(1.0), render(2.0));
                assert_eq!(render(-1.0), render(2.0));
                for (seed, integer) in [
                    (1.5, 1.0),
                    (-1.5, -1.0),
                    (1.9, 1.0),
                    (-1.9, -1.0),
                    (0.9, 0.0),
                    (-0.9, 0.0),
                ] {
                    assert!(
                        render(seed) == render(integer),
                        "seed={seed}, integer={integer}, fractal={fractal}, stitch={stitch}"
                    );
                }
            }
        }
    }

    #[test]
    fn peak_working_images_bounds_live_allocations_for_every_op_and_chain() {
        let single_ops = vec![
            Op::Blur(2.0, 1.0),
            Op::Blur(f32::NAN, 1.0),
            Op::Offset(2.0, -1.0),
            Op::Flood([0.2, 0.4, 0.6, 0.5]),
            Op::Composite(CompositeOp::Arithmetic, [0.0, 0.5, 0.5, 0.0]),
            Op::Merge(vec![Input::SourceAlpha, Input::SourceGraphic]),
            Op::ColorMatrix([0.5; 20]),
            Op::DropShadow(2.0, 2.0, 3.0, 4.0, [0.1, 0.2, 0.3, 0.6]),
            Op::Blend(1),
            Op::Morphology(true, 1.0, 2.0),
            Op::ComponentTransfer(Box::new([
                Transfer::Identity,
                Transfer::Table(vec![0.0, 1.0]),
                Transfer::Linear(1.0, 0.0),
                Transfer::Gamma(1.0, 2.0, 0.0),
            ])),
            Op::Tile,
            Op::Turbulence(0.05, 0.1, 2, 3.0, true, false),
            Op::Displacement(4.0, 0, 1),
            Op::Convolve(Box::new(exact_svg_filter::Convolve {
                order: (2, 2),
                kernel: vec![1.0, 0.0, 0.0, 1.0],
                divisor: 2.0,
                bias: 0.0,
                target: (0, 1),
                edge: 0,
                preserve_alpha: false,
            })),
            Op::Lighting(Box::new(Lighting {
                specular: true,
                surface_scale: 2.0,
                constant: 1.0,
                exponent: 8.0,
                color: [1.0, 1.0, 1.0],
                light: Light::Distant(45.0, 45.0),
            })),
        ];
        for op in single_ops {
            for linear in [false, true] {
                let f = one(op.clone(), linear);
                let bound = peak_working_images(&f);
                track::reset();
                let mut px = square();
                run(&f, &mut px, 20, 20, SPACE);
                let observed = track::peak();
                assert!(
                    observed <= bound,
                    "op={op:?} linear={linear}: observed {observed} > bound {bound}"
                );
            }
        }

        // Long sequential chain releases dead results instead of holding every step.
        let sequential = Filter {
            region: (0.0, 0.0, 20.0, 20.0),
            primitives: (0..20)
                .map(|i| Primitive {
                    op: Op::Blur(1.0, 1.0),
                    inputs: [
                        if i == 0 {
                            Input::SourceGraphic
                        } else {
                            Input::Result((i - 1) as u16)
                        },
                        Input::None,
                    ],
                    subregion: (0.0, 0.0, 20.0, 20.0),
                    linear: true,
                })
                .collect(),
        };
        assert_eq!(peak_working_images(&sequential), 3);
        track::reset();
        let mut px = square();
        run(&sequential, &mut px, 20, 20, SPACE);
        assert!(track::peak() <= peak_working_images(&sequential));

        // Fan-in merge that keeps four earlier results alive simultaneously.
        let fan_in = Filter {
            region: (0.0, 0.0, 20.0, 20.0),
            primitives: vec![
                Primitive {
                    op: Op::Flood([1.0, 0.0, 0.0, 0.5]),
                    inputs: [Input::None, Input::None],
                    subregion: (0.0, 0.0, 6.0, 6.0),
                    linear: false,
                },
                Primitive {
                    op: Op::Tile,
                    inputs: [Input::Result(0), Input::None],
                    subregion: (0.0, 0.0, 20.0, 20.0),
                    linear: false,
                },
                Primitive {
                    op: Op::Offset(2.0, 2.0),
                    inputs: [Input::SourceGraphic, Input::None],
                    subregion: (0.0, 0.0, 20.0, 20.0),
                    linear: true,
                },
                Primitive {
                    op: Op::Blur(1.0, 1.0),
                    inputs: [Input::SourceAlpha, Input::None],
                    subregion: (0.0, 0.0, 20.0, 20.0),
                    linear: true,
                },
                Primitive {
                    op: Op::Merge(vec![
                        Input::Result(0),
                        Input::Result(1),
                        Input::Result(2),
                        Input::Result(3),
                    ]),
                    inputs: [Input::None, Input::None],
                    subregion: (0.0, 0.0, 20.0, 20.0),
                    linear: false,
                },
            ],
        };
        assert_eq!(peak_working_images(&fan_in), 8);
        track::reset();
        let mut px = square();
        run(&fan_in, &mut px, 20, 20, SPACE);
        assert!(track::peak() <= peak_working_images(&fan_in));
    }

    #[test]
    fn drop_shadow_matches_explicit_primitive_chain() {
        let color = [0.15, 0.35, 0.75, 0.6];
        for linear in [false, true] {
            let mut direct = square();
            run(
                &one(Op::DropShadow(2.0, 1.5, 3.0, 2.0, color), linear),
                &mut direct,
                20,
                20,
                SPACE,
            );
            let explicit = Filter {
                region: (0.0, 0.0, 20.0, 20.0),
                primitives: vec![
                    Primitive {
                        op: Op::Blur(2.0, 1.5),
                        inputs: [Input::SourceAlpha, Input::None],
                        subregion: (0.0, 0.0, 20.0, 20.0),
                        linear,
                    },
                    Primitive {
                        op: Op::Offset(3.0, 2.0),
                        inputs: [Input::Result(0), Input::None],
                        subregion: (0.0, 0.0, 20.0, 20.0),
                        linear,
                    },
                    Primitive {
                        op: Op::Flood(color),
                        inputs: [Input::None, Input::None],
                        subregion: (0.0, 0.0, 20.0, 20.0),
                        linear,
                    },
                    Primitive {
                        op: Op::Composite(CompositeOp::In, [0.0; 4]),
                        inputs: [Input::Result(2), Input::Result(1)],
                        subregion: (0.0, 0.0, 20.0, 20.0),
                        linear,
                    },
                    Primitive {
                        op: Op::Composite(CompositeOp::Over, [0.0; 4]),
                        inputs: [Input::SourceGraphic, Input::Result(3)],
                        subregion: (0.0, 0.0, 20.0, 20.0),
                        linear,
                    },
                ],
            };
            let mut composed = square();
            run(&explicit, &mut composed, 20, 20, SPACE);
            assert_eq!(direct, composed, "linear={linear}");
        }
    }
}
