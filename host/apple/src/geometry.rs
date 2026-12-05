//! A shaped inline run's viewport union, read from its native presenter.
use exact_runner::geometry::{GeometryAnswer, InlineAnswer};
use std::ffi::c_void;

/// The presenter's reply; an absent run has `available == 0`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct InlineFrame {
    /// Viewport left edge, in points.
    pub x: f64,
    /// Viewport top edge, in points.
    pub y: f64,
    /// Union width, in points.
    pub width: f64,
    /// Union height, in points.
    pub height: f64,
    /// One when the presenter has laid out this run.
    pub available: u32,
}

/// Synchronous, on the runtime owner; the presenter serves UI work on main.
pub type InlineFrameFn = extern "C" fn(*mut c_void, u32) -> InlineFrame;

/// A live field's source range, in UTF-16 units and viewport coordinates.
pub type RangeFrameFn = extern "C" fn(*mut c_void, u32, u32, u32) -> InlineFrame;

/// Writes the textarea's two offsets, scroll size and client size. Returns one if available.
pub type ScrollMetricsFn = extern "C" fn(*mut c_void, u32, *mut f64) -> u32;

#[derive(Debug)]
pub(crate) struct InlineGeometry {
    pub read: InlineFrameFn,
    pub range: Option<RangeFrameFn>,
    pub metrics: Option<ScrollMetricsFn>,
    pub ctx: *mut c_void,
}

impl exact_runner::geometry::InlineGeometry for InlineGeometry {
    fn scroll_metrics(
        &self,
        _: &exact_kernel::Kernel,
        view: u32,
        _: (f64, f64),
    ) -> Option<[f64; 6]> {
        let mut out = [0.; 6];
        (self.metrics?(self.ctx, view, out.as_mut_ptr()) != 0).then_some(out)
    }

    fn answer(
        &self,
        _: &exact_kernel::Kernel,
        _: exact_kernel::NodeKey,
        view: u32,
    ) -> InlineAnswer {
        let r = (self.read)(self.ctx, view);
        if r.available == 0 {
            return InlineAnswer::Unavailable;
        }
        InlineAnswer::Viewport(GeometryAnswer {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
            provisional: false,
            unavailable: false,
        })
    }

    fn range_frame(&self, view: u32, start: u32, end: u32) -> GeometryAnswer {
        let Some(read) = self.range else {
            return GeometryAnswer::UNAVAILABLE;
        };
        let r = read(self.ctx, view, start, end);
        GeometryAnswer {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
            provisional: false,
            unavailable: r.available == 0,
        }
    }
}
