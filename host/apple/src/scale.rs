//! The display's scale as a layout input (LLP 1115.000 D10.3): UIKit's
//! `displayScale`, AppKit's `backingScaleFactor`, which a hairline
//! (`-exact-hairline`) is one device pixel of. The presenter says it after
//! boot and when its view moves to another display, beside the page's
//! facts and the root font size.
use super::*;

/// A kernel for a session of this host, after the host has said which
/// platform's looks it shows (LLP 1115.002 D6): the looks Exact draws itself
/// are rows of the kernel's schema with a column a platform, and a plan's
/// rows read theirs as they are set. The Mac's are its own; iOS's column is
/// tvOS's, visionOS's and watchOS's too. Said for the process, before any plan boots.
pub(crate) fn kernel(measurer: Box<dyn TextMeasurer>) -> Kernel {
    use exact_kernel::style::metrics::{set_column, Column};
    set_column(if cfg!(target_os = "macos") {
        Column::Mac
    } else {
        Column::Ios
    });
    // Grid layout is the composition's to link (`link::Grammars`).
    let mut kernel = Kernel::by_use(measurer);
    kernel.set_pixel_borders();
    kernel
}

impl<D: DataSource> Host<D> {
    /// The root font size `rem` follows (LLP 1069.000 D3): a relayout in
    /// one commit, no resource asked again; the same size commits nothing.
    pub fn set_root_font_size(&mut self, px: f64) -> String {
        self.presence.unauthored = true;
        match self.runner.set_root_font_size(px) {
            Ok(Some(receipt)) => self.commit(
                &[Timed {
                    at_ms: self.now_ms,
                    receipt,
                }],
                None,
            ),
            Ok(None) => self.finish(Batch::new(), None),
            Err(e) => self.finish(Batch::new(), Some(format!("root font size: {e:?}"))),
        }
    }

    /// Tell the runner the display's scale: a relayout in one commit where a
    /// hairline or snapped border can move, nothing where none can.
    pub fn set_display_scale(&mut self, scale: f64) -> String {
        self.presence.unauthored = true;
        match self.runner.set_display_scale(scale) {
            Ok(Some(receipt)) => self.commit(
                &[Timed {
                    at_ms: self.now_ms,
                    receipt,
                }],
                None,
            ),
            Ok(None) => self.finish(Batch::new(), None),
            Err(e) => self.finish(Batch::new(), Some(format!("display scale: {e:?}"))),
        }
    }
}

/// The first layout uses the latest valid root font size and display scale.
/// The first successful boot consumes the scene geometry reported before boot.
/// Both headless boots (LLP 1126 D8) and iOS views can supply it.
#[derive(Clone, Default)]
pub(crate) struct LaunchLayout {
    pub flat_nodes: bool,
    /// Stage 5's owner layout (LLP 1123, "stage 5, the switch"), on from the first layout.
    pub owner_layout: bool,
    /// The host marks the person's acts, so the session keeps D6's budget of geometry corrections
    /// from its boot (LLP 1123 D6, `Runner::mark_inputs`).
    pub mark_inputs: bool,
    pub root_font_size: Option<f32>,
    pub display_scale: Option<f32>,
    /// The scale Canvas 2D backs its bitmaps at (`exact_canvas_display`):
    /// the session's latest, told before or after a boot, for every boot.
    pub canvas_scale: Option<f64>,
    pub geometry: LaunchGeometry,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct LaunchGeometry {
    /// Safe-area insets in top, right, bottom, left order.
    pub insets: Option<[f32; 4]>,
    pub screen: Option<(f32, f32)>,
    pub regions: Option<[[f32; 4]; 5]>,
    pub fold: Option<(exact_runner::Fold, Vec<exact_kernel::Rect>)>,
}
impl LaunchLayout {
    pub const NONE: Self = Self {
        flat_nodes: false,
        owner_layout: false,
        mark_inputs: false,
        root_font_size: None,
        display_scale: None,
        canvas_scale: None,
        geometry: LaunchGeometry {
            insets: None,
            screen: None,
            regions: None,
            fold: None,
        },
    };
    pub fn clear_geometry(&mut self) {
        self.geometry = LaunchGeometry::default();
    }

    pub fn prepare(&self, kernel: &mut Kernel) -> Result<(), HostError> {
        if self.owner_layout {
            kernel.set_owner_layout(true);
        }
        if let Some(size) = self.root_font_size {
            kernel
                .set_root_font_size(size)
                .map_err(|e| HostError::Runner(RunnerError::Kernel(e)))?;
        }
        if let Some(scale) = self.display_scale {
            kernel
                .set_display_scale(scale)
                .map_err(|e| HostError::Runner(RunnerError::Kernel(e)))?;
        }
        let geometry = &self.geometry;
        if geometry.insets.is_some() || geometry.screen.is_some() || geometry.regions.is_some() {
            let [top, right, bottom, left] = geometry.insets.unwrap_or_default();
            let env = kernel
                .env()
                .with_insets(top, right, bottom, left)
                .with_screen(geometry.screen)
                .with_regions(geometry.regions);
            kernel
                .set_env(env)
                .map_err(|e| HostError::Runner(RunnerError::Kernel(e)))?;
        }
        if let Some((fold, rects)) = &geometry.fold {
            kernel
                .set_segments(fold.cols as u8, fold.rows as u8, rects.clone())
                .map_err(|e| HostError::Runner(RunnerError::Kernel(e)))?;
        }
        Ok(())
    }
}
