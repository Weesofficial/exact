use super::{bounds, color::Batch, ColorInk};
use crate::tsf::viewport::Paragraph;
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
};
use windows::Win32::{
    Foundation::{E_INVALIDARG, E_UNEXPECTED, RECT},
    Graphics::{Direct2D::*, DirectWrite::*, Gdi::HDC},
    UI::WindowsAndMessaging::ScrollDC,
};
use windows_core::{implement, ComObject, IUnknown, Interface, Ref, Result, BOOL};
use windows_numerics::Vector2;

// Each decorated range owns its brush. Two equal glyphs can have different
// colors, and selection can temporarily change a brush's current color.
#[derive(PartialEq)]
enum Run {
    Strike(Common::D2D_RECT_F, Option<IUnknown>),
    Glyph {
        effect: Option<IUnknown>,
        face: IDWriteFontFace,
        origin: Vector2,
        size: f32,
        level: u32,
        mode: DWRITE_MEASURING_MODE,
        glyphs: Vec<(u16, f32, DWRITE_GLYPH_OFFSET)>,
    },
}

// A sample lives only until both layouts have been compared.
#[derive(Default)]
struct Sample {
    runs: Vec<(Run, RECT)>,
    glyphs: usize,
}

struct Paint {
    target: ID2D1DeviceContext7,
    brush: ID2D1SolidColorBrush,
    width: f32,
    batch: RefCell<Batch>,
    previous: Cell<bool>,
}

impl Paint {
    // A layout can outlive the device. Only the effect's color travels
    // from its software brush to the current target.
    unsafe fn with_ink(&self, effect: Ref<IUnknown>, draw: impl FnOnce()) -> Result<()> {
        if let Some(effect) = effect.as_ref() {
            let color = effect.cast::<ID2D1SolidColorBrush>()?.GetColor();
            let previous = self.brush.GetColor();
            self.brush.SetColor(&color);
            draw();
            self.brush.SetColor(&previous);
        } else {
            draw();
        }
        Ok(())
    }

    unsafe fn draw(&self, at: Vector2, run: &DWRITE_GLYPH_RUN, mode: DWRITE_MEASURING_MODE) {
        let snap = D2D1_COLOR_BITMAP_GLYPH_SNAP_OPTION_DEFAULT;
        self.target
            .DrawGlyphRunWithColorSupport(at, run, None, &self.brush, None, 0, mode, snap);
    }

    unsafe fn flush(&self) -> Result<()> {
        self.batch
            .try_borrow_mut()
            .map_err(|_| E_UNEXPECTED)?
            .flush(|at, run| self.draw(at, run, DWRITE_MEASURING_MODE_NATURAL));
        Ok(())
    }
}

#[implement(IDWriteTextRenderer)]
#[derive(Default)]
struct Visible {
    paint: Option<Paint>,
    sample: RefCell<Sample>,
    // Translate the old baseline after DirectWrite snaps it.
    shift: f32,
    colors: Cell<usize>,
    runs: Cell<usize>,
    incomplete: Cell<bool>,
    height: f32,
}

unsafe fn visit(
    row: &Paragraph,
    area: RECT,
    paint: Option<Paint>,
    shift: f32,
) -> Result<ComObject<Visible>> {
    let renderer = ComObject::new(Visible {
        paint,
        shift,
        height: (area.bottom - area.top) as f32,
        ..Default::default()
    });
    row.layout.Draw(
        None,
        &renderer.to_interface::<IDWriteTextRenderer>(),
        row.x - area.left as f32,
        row.y - area.top as f32,
    )?;
    if renderer.incomplete.get() {
        return Err(E_UNEXPECTED.into());
    }
    if let Some(paint) = &renderer.paint {
        paint.flush()?;
    }
    Ok(renderer)
}

pub(super) unsafe fn draw(
    target: &ID2D1RenderTarget,
    brush: &ID2D1SolidColorBrush,
    row: &Paragraph,
    area: RECT,
) -> Result<ColorInk> {
    let paint = Paint {
        target: target.cast()?,
        brush: brush.clone(),
        width: (area.right - area.left) as f32,
        batch: RefCell::default(),
        previous: Cell::default(),
    };
    let drawn = visit(row, area, Some(paint), 0.)?;
    Ok(bounds::color_ink(drawn.runs.get(), drawn.colors.get()))
}

pub(super) unsafe fn retain(
    dc: HDC,
    old: &Paragraph,
    new: &Paragraph,
    field: RECT,
) -> Result<[RECT; 2]> {
    // Glyph comparisons cannot see a background that covers only spaces.
    #[cfg(feature = "decorations")]
    if old
        .effects()
        .iter()
        .chain(new.effects())
        .any(|(run, _)| run.source.as_ref().is_some_and(|s| s.background as u8 != 0))
    {
        return Ok([field, RECT::default()]);
    }
    let rise = old.y - new.y;
    if rise.abs() >= field.bottom as f32 || rise.fract() != 0. {
        return Ok([field, RECT::default()]);
    }
    let up = rise as i32;
    let overlap = RECT {
        bottom: field.bottom - up.max(0),
        ..field
    };
    let sample =
        |row, shift| -> Result<_> { Ok(visit(row, overlap, None, shift)?.sample.take().runs) };
    let areas = bounds::first_change(&sample(old, rise)?, &sample(new, 0.)?, field, up);
    if up != 0 && areas[0] != field {
        ScrollDC(dc, 0, -up, Some(&field), Some(&field), None, None)?;
    }
    Ok(areas)
}

// Both painters use physical pixels and the identity transform.
impl IDWritePixelSnapping_Impl for Visible_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> Result<BOOL> {
        Ok(false.into())
    }

    fn GetPixelsPerDip(&self, _: *const c_void) -> Result<f32> {
        Ok(1.)
    }

    fn GetCurrentTransform(&self, _: *const c_void, matrix: *mut DWRITE_MATRIX) -> Result<()> {
        *unsafe { matrix.as_mut() }.ok_or(E_INVALIDARG)? = DWRITE_MATRIX {
            m11: 1.,
            m22: 1.,
            ..Default::default()
        };
        Ok(())
    }
}

impl IDWriteTextRenderer_Impl for Visible_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        unsafe {
            // Draw can succeed even after a callback error. A partial
            // sample must never establish that the remaining pixels match.
            if self.incomplete.replace(true) {
                return Err(E_UNEXPECTED.into());
            }
            let run = run.as_ref().ok_or(E_INVALIDARG)?;
            if run.isSideways.as_bool() {
                return Err(E_UNEXPECTED.into());
            }
            let base = run.fontFace.as_ref().ok_or(E_UNEXPECTED)?;
            let face: IDWriteFontFace2 = base.cast()?;
            let mut metrics = DWRITE_FONT_METRICS1::default();
            face.GetMetrics(&mut metrics);
            self.runs.set(self.runs.get() + 1);
            let n = run.glyphCount as usize;
            let size = run.fontEmSize;
            let positioned = !run.glyphIndices.is_null() && !run.glyphAdvances.is_null();
            let indices = || std::slice::from_raw_parts(run.glyphIndices, n);
            let advances = || std::slice::from_raw_parts(run.glyphAdvances, n);
            let offsets = if run.glyphOffsets.is_null() {
                &[]
            } else {
                std::slice::from_raw_parts(run.glyphOffsets, n)
            };
            let y = y - self.shift;
            let Some(rows) = bounds::vertical(y, self.height, size, &metrics, offsets) else {
                self.incomplete.set(false);
                return Ok(());
            };
            let origin = Vector2 { X: x, Y: y };
            let rtl = run.bidiLevel % 2 != 0;
            let span = || bounds::horizontal(x, size, &metrics, advances(), offsets, rtl);
            if let Some(paint) = &self.paint {
                if (x < 0. || x > paint.width) && !run.glyphAdvances.is_null() {
                    let columns = span();
                    if columns.end < 0. || columns.start > f64::from(paint.width) {
                        self.incomplete.set(false);
                        return Ok(());
                    }
                }
                let colored = face.IsColorFont().as_bool();
                if colored {
                    self.colors.set(self.colors.get() + n);
                }
                let mut batch = paint.batch.try_borrow_mut().map_err(|_| E_UNEXPECTED)?;
                let draw = |at, glyphs: &DWRITE_GLYPH_RUN| {
                    paint.draw(at, glyphs, DWRITE_MEASURING_MODE_NATURAL)
                };
                let plain = colored
                    && mode == DWRITE_MEASURING_MODE_NATURAL
                    && run.bidiLevel == 0
                    && effect.as_ref().is_none()
                    && positioned
                    && offsets.iter().all(|o| *o == DWRITE_GLYPH_OFFSET::default());
                // Only query the glyphs when the font box reaches the
                // strip by at most the two-pixel rasterization margin.
                if plain
                    && rows.len() <= 2
                    && paint.target.GetPaintFeatureLevel() == DWRITE_PAINT_FEATURE_LEVEL_COLR_V1
                    && batch
                        .clipped(&face, y, self.height, size, indices())
                        .unwrap_or(false)
                {
                    self.incomplete.set(false);
                    return Ok(());
                }
                // Draw an isolated picture directly. Start copying only
                // when the preceding run was a candidate too.
                let queued = paint.previous.replace(plain)
                    && plain
                    && batch.push(base, origin, size, indices(), advances(), draw);
                if !queued {
                    batch.flush(draw);
                    paint.with_ink(effect, || paint.draw(origin, run, mode))?;
                }
            } else {
                let mut data = self.sample.try_borrow_mut().map_err(|_| E_UNEXPECTED)?;
                if !positioned || !bounds::can_sample(data.runs.len(), data.glyphs, n) {
                    return Err(E_UNEXPECTED.into());
                }
                let glyphs = indices()
                    .iter()
                    .zip(advances())
                    .enumerate()
                    .map(|(i, (&id, &step))| {
                        (id, step, offsets.get(i).copied().unwrap_or_default())
                    })
                    .collect();
                let saved = Run::Glyph {
                    effect: effect.as_ref().cloned(),
                    face: base.clone(),
                    origin,
                    size,
                    level: run.bidiLevel,
                    mode,
                    glyphs,
                };
                let span = span();
                let area = RECT {
                    left: span.start.floor() as i32,
                    right: span.end.ceil() as i32,
                    top: rows.start,
                    bottom: rows.end,
                };
                data.runs.push((saved, area));
                data.glyphs += n;
            }
        }
        self.incomplete.set(false);
        Ok(())
    }

    fn DrawUnderline(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        underline: *const DWRITE_UNDERLINE,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        let line = unsafe { underline.as_ref() }.ok_or(E_INVALIDARG)?;
        self.DrawStrikethrough(
            std::ptr::null(),
            x,
            y,
            &DWRITE_STRIKETHROUGH {
                width: line.width,
                thickness: line.thickness,
                offset: line.offset,
                flowDirection: line.flowDirection,
                ..Default::default()
            },
            effect,
        )
    }

    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        strike: *const DWRITE_STRIKETHROUGH,
        effect: Ref<IUnknown>,
    ) -> Result<()> {
        if self.incomplete.replace(true) {
            return Err(E_UNEXPECTED.into());
        }
        let strike = unsafe { strike.as_ref() }.ok_or(E_INVALIDARG)?;
        if strike.flowDirection != DWRITE_FLOW_DIRECTION_TOP_TO_BOTTOM {
            return Err(E_UNEXPECTED.into());
        }
        // DirectWrite supplies the left edge even for right-to-left text.
        // Match the software and hardware edges at fractional scale.
        let top = (y - self.shift + strike.offset).round();
        let rect = Common::D2D_RECT_F {
            left: x.round(),
            right: (x + strike.width).round(),
            top,
            bottom: top + strike.thickness.round().max(1.),
        };
        if let Some(paint) = &self.paint {
            unsafe {
                paint.flush()?;
                paint.with_ink(effect, || paint.target.FillRectangle(&rect, &paint.brush))?;
            }
        } else if rect.bottom >= -2. && rect.top <= self.height + 2. {
            let mut data = self.sample.try_borrow_mut().map_err(|_| E_UNEXPECTED)?;
            if !bounds::can_sample(data.runs.len(), data.glyphs, 0) {
                return Err(E_UNEXPECTED.into());
            }
            let area = RECT {
                left: (x - 2.).floor() as i32,
                top: (rect.top - 2.).floor().max(0.) as i32,
                right: (rect.right + 2.).ceil() as i32,
                bottom: (rect.bottom + 2.).ceil().min(self.height) as i32,
            };
            data.runs
                .push((Run::Strike(rect, effect.as_ref().cloned()), area));
        }
        self.incomplete.set(false);
        Ok(())
    }

    fn DrawInlineObject(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        self.incomplete.set(true);
        Err(E_UNEXPECTED.into())
    }
}
