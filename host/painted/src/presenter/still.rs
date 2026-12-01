//! What a painted frame shows besides its scroll offsets: when nothing of it
//! changed since the last paint and only scrollers moved, a host whose
//! backend keeps rows may move the kept drawing instead of painting again
//! (as a browser's compositor scrolls without the main thread). The paint it
//! owes follows soon after: boxes, hits and picture visibility are those of
//! the last paint until then.
use super::*;

/// Everything but scroll offsets that a paint reads, as far as a scroll
/// frame could change it.
#[derive(Clone, PartialEq)]
pub(crate) struct Still {
    epoch: u64,
    images: Vec<(ViewId, usize)>,
    focus: Option<ViewId>,
    pointer: Option<(u32, u32)>,
    menu: Option<(ViewId, Option<usize>, u32)>,
    page: (u32, u32),
    viewport: (u32, u32),
    safe: [f32; 4],
    dark: bool,
    controls: BTreeMap<ViewId, bool>,
    feedback: (Option<ViewId>, Option<ViewId>),
    held_press: Option<ViewId>,
    /// The executors' safe-area state, which no epoch moves (LLP 1123 D13).
    safe_area: u64,
    /// Presented-value generation (`paint_motion.rs`: scroll/view timelines, flights).
    presented: u64,
}

impl Still {
    /// The same but for the kernel's epoch, which is `epoch`.
    pub(crate) fn same_at(&self, other: &Still, epoch: u64) -> bool {
        other.epoch == epoch
            && Still {
                epoch,
                ..self.clone()
            } == *other
    }
}

impl<D: DataSource> Presenter<D> {
    /// The reader draws selection geometry from the last paint's paragraphs.
    pub(crate) fn reader_selection_active(&self) -> bool {
        self.reader_selection.is_some()
    }

    /// The paint's inputs other than scroll offsets; `None` while anything
    /// moves on its own (motion, a press, a collection's pending correction)
    /// or under a finger on the stage.
    pub(crate) fn still(&self) -> Option<Still> {
        if self.needs_animation_frame()
            || self.host.wants_frames()
            || self.host.pressing()
            || self.stage_follows_finger()
            || self.collection_paint_scroll().is_some()
            || self.host.content_region().is_some()
            || !self.brush.canvases.is_empty()
            || !self.brush.placements.is_empty()
        {
            return None;
        }
        let bits = |(a, b): (f32, f32)| (a.to_bits(), b.to_bits());
        let env = self.host.kernel().arena().env();
        Some(Still {
            epoch: self.host.kernel().epoch(),
            images: self
                .images
                .bitmaps
                .iter()
                .map(|(id, b)| (*id, Arc::as_ptr(b) as usize))
                .collect(),
            focus: self.focus,
            pointer: self.pointer.map(bits),
            menu: (self.menu).map(|id| (id, self.menu_row, self.menu_scroll.to_bits())),
            page: bits(self.page),
            viewport: bits(self.viewport),
            safe: [env.top, env.right, env.bottom, env.left],
            dark: self.brush.dark,
            controls: self.controls.clone(),
            feedback: self.brush.feedback,
            held_press: self.brush.held_press,
            safe_area: self.host.safe_area.generation(),
            presented: self.host.presented_generation,
        })
    }

    /// [`Self::still`] with the presented values the acknowledged picture
    /// painted: acknowledging it can commit data that moves them (the first
    /// picture activates its data module).
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn painted_still(&self) -> Option<Still> {
        let still = self.still()?;
        Some(Still {
            presented: self.display.presented().unwrap_or(still.presented),
            ..still
        })
    }

    /// The scroll offsets a paint now would use.
    pub(crate) fn scroll_offsets(&self) -> &BTreeMap<ViewId, (f32, f32)> {
        &self.scroll
    }

    /// The host moved the last paint instead of painting: nothing is owed
    /// until something else changes or the host paints anyway.
    pub(crate) fn moved_without_paint(&mut self) {
        self.dirty = false;
        self.picture_dirty = false;
    }
}
