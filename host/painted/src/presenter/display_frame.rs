//! One acknowledged interaction picture. A direct Linux carrier may submit
//! one picture ahead of its pending present; other carriers stay single-flight.
//! Headless and agent frames remain immediate; no glyph/command graph is copied.
use super::*;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
use crate::paint::Presentation;
use crate::paint::ScrollBounds;
use exact_kernel::id::IdMap;
use exact_kernel::{Kernel, NodeKey};
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
use std::cell::{Cell, RefCell};
use std::rc::Rc;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
use std::sync::Arc;

struct Identity {
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    origin: Rc<()>,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    succeeded: bool,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    activatable: bool,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    picture: RefCell<Option<Picture>>,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    presentable: Cell<bool>,
    #[cfg(target_os = "linux")]
    allows_ahead: bool,
}
struct Witness {
    epoch: u64,
    /// `Host::presented_generation` when this picture was painted.
    #[cfg(any(target_os = "android", test))]
    presented: u64,
    /// The presenter's `boxes_serial` this picture was rendered at.
    serial: u64,
    origin: Rc<()>,
    /// Each painted node's key, parent and (a box's) scroll bounds: one
    /// table, sized once per paint.
    nodes: IdMap<ViewId, Seen>,
    document: (f32, f32),
    viewport: (f32, f32),
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    scale: u32,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    model_scroll: BTreeMap<ViewId, collection::ModelScroll>,
}
/// What a picture showed of one node.
struct Seen {
    key: NodeKey,
    parent: Option<ViewId>,
    scroll_parent: Option<ViewId>,
    scroll: Option<ScrollBounds>,
}
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
struct Picture {
    paint: Presentation,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    committed: Option<f64>,
    boxes: Vec<PaintedBox>,
    page: (f32, f32),
    witness: Witness,
    /// The runner it was painted for (`rangeFrame`'s reader).
    session: u64,
}

/// The pending pixel owner. ACK consumes its metadata even if a caller retains
/// the pixel Arc for VNC, so acknowledged paragraph history cannot accumulate.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
pub struct SubmittedFrame<P = Arc<Pixmap>> {
    pub(crate) pixels: P,
    identity: Rc<Identity>,
    /// What its present starts (LLP 1003.001 D9).
    carried: super::Carried,
}
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
impl<P> SubmittedFrame<P> {
    /// What the picture carries to its present.
    pub fn carried(&self) -> super::Carried {
        self.carried
    }
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
impl SubmittedFrame {
    /// The frame's pixels, which a VNC client may keep after the display has acknowledged it.
    pub fn pixels(&self) -> &Arc<Pixmap> {
        &self.pixels
    }
}
#[cfg(any(target_os = "linux", target_os = "macos", test))]
impl AsRef<Pixmap> for SubmittedFrame {
    fn as_ref(&self) -> &Pixmap {
        &self.pixels
    }
}

/// The image a Linux carrier shows and optionally mirrors to CPU readers.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub enum PanelImage {
    /// A CPU-composited or retained-region picture, in panel orientation.
    Pixels(Arc<Pixmap>),
    #[cfg(target_os = "linux")]
    /// Ink’s completed GPU target, ready to copy to the swapchain.
    Ink {
        /// The view for the carrier to submit before painting another frame.
        view: wgpu::TextureView,
        /// Clockwise rotation still due when copying this view to the panel.
        rotation: exact_ink::Rotation,
        /// A readback of this target when a CPU reader needs the picture.
        pixels: Option<Arc<Pixmap>>,
    },
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl SubmittedFrame<PanelImage> {
    /// The image to submit to the panel.
    pub fn image(&self) -> &PanelImage {
        &self.pixels
    }

    /// CPU pixels owned by this receipt, if a reader requested them.
    pub fn mirror(&self) -> Option<&Arc<Pixmap>> {
        match &self.pixels {
            PanelImage::Pixels(pixels) => Some(pixels),
            #[cfg(target_os = "linux")]
            PanelImage::Ink { pixels, .. } => pixels.as_ref(),
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    origin: Rc<()>,
    active: bool,
    rendering: bool,
    pending: Option<Rc<Identity>>,
    #[cfg(target_os = "linux")]
    ahead: Option<Rc<Identity>>,
    acknowledged: Option<Witness>,
    /// Menu geometry retained while the acknowledged boxes are out for painting.
    pub(crate) menu: Option<crate::paint::control::MenuPaint>,
}
impl State {
    pub(super) fn blocked(&self) -> bool {
        self.pending.is_some() || self.rendering
    }
    pub(super) fn attached(&self) -> bool {
        self.active
    }
    pub(super) fn submitting(&self) -> bool {
        self.rendering
    }
    pub(super) fn new_session(&mut self) -> bool {
        // Old DMA ownership survives reload; its event releases that buffer,
        // but cannot acknowledge or hit into the replacement runtime.
        self.origin = Rc::new(());
        self.active
    }
    fn witness(&self) -> Option<&Witness> {
        self.acknowledged
            .as_ref()
            .filter(|a| Rc::ptr_eq(&a.origin, &self.origin))
    }
    /// The presented-value generation the acknowledged picture painted.
    #[cfg(any(target_os = "android", test))]
    pub(super) fn presented(&self) -> Option<u64> {
        self.witness().map(|w| w.presented)
    }
    pub(super) fn allows(&self, kernel: &Kernel, id: ViewId) -> bool {
        if !self.active {
            return true;
        }
        let Some(a) = self.witness() else {
            return false;
        };
        let mut at = Some(id);
        while let Some(id) = at {
            let Some(node) = kernel.node(id) else {
                return false;
            };
            let seen = a.nodes.get(&id);
            if seen.map(|s| s.key) != Some(node.key)
                || seen.map(|s| s.parent) != Some(node.parent)
                || node.style.display == exact_kernel::Display::None
            {
                return false;
            }
            at = node.parent;
        }
        true
    }
    /// A layout fact for a box the picture omitted must belong to that picture.
    pub(super) fn shows_epoch(&self, epoch: u64) -> bool {
        !self.active || self.witness().is_some_and(|w| w.epoch == epoch)
    }
    /// The node the acknowledged picture painted at `id`, if it painted one.
    pub(super) fn painted_key(&self, id: ViewId) -> Option<NodeKey> {
        self.witness().and_then(|a| a.nodes.get(&id)).map(|s| s.key)
    }
    /// Whether the acknowledged picture holds scroller `id`'s travel (always, with no display): a scroller
    /// it doesn't (hidden, or not yet painted where it shows) has none to clamp to there.
    pub(super) fn witnessed(&self, kernel: &Kernel, id: ViewId) -> bool {
        !self.active
            || self
                .witness()
                .filter(|_| self.allows(kernel, id))
                .is_some_and(|a| a.nodes.get(&id).is_some_and(|s| s.scroll.is_some()))
    }
    pub(super) fn bounds(&self, kernel: &Kernel, id: ViewId) -> Option<ScrollBounds> {
        if !self.active {
            return None;
        }
        Some(
            self.witness()
                .filter(|_| self.allows(kernel, id))
                .and_then(|a| a.nodes.get(&id).and_then(|s| s.scroll))
                .unwrap_or(ScrollBounds {
                    axes: (Overflow::Hidden, Overflow::Hidden),
                    min: (0., 0.),
                    max: (0., 0.),
                }),
        )
    }
    pub(crate) fn parent(&self, kernel: &Kernel, id: ViewId) -> Option<ViewId> {
        if !self.active {
            return kernel.node(id).and_then(|n| n.parent);
        }
        self.witness()
            .filter(|_| self.allows(kernel, id))
            .and_then(|a| a.nodes.get(&id).and_then(|s| s.parent))
            .filter(|parent| self.allows(kernel, *parent))
    }
    pub(super) fn scroll_parent(&self, kernel: &Kernel, id: ViewId) -> Option<ViewId> {
        self.witness()
            .filter(|_| self.allows(kernel, id))
            .and_then(|a| a.nodes.get(&id).and_then(|s| s.scroll_parent))
            .filter(|parent| self.allows(kernel, *parent))
    }
    pub(super) fn document(&self) -> Option<(f32, f32)> {
        self.active
            .then(|| self.witness().map_or((0., 0.), |a| a.document))
    }
    pub(super) fn viewport(&self) -> Option<(f32, f32)> {
        self.active
            .then(|| self.witness().map_or((0., 0.), |a| a.viewport))
    }
    pub(super) fn contains(&self, x: f32, y: f32) -> bool {
        self.viewport().is_none_or(|(w, h)| {
            x.is_finite() && y.is_finite() && x >= 0. && y >= 0. && x < w && y < h
        })
    }
}

impl<D: DataSource> Presenter<D> {
    /// Direct DRM uses a fixed zero-origin surface. A different extent or
    /// scale needs a carrier-provided mapping; never guess from live layout C.
    #[cfg(target_os = "linux")]
    pub fn display_input_mapping(&self, viewport: (f32, f32), scale: f32) -> bool {
        !self.display.active
            || self.display.witness().is_some_and(|a| {
                a.viewport.0.to_bits() == viewport.0.to_bits()
                    && a.viewport.1.to_bits() == viewport.1.to_bits()
                    && a.scale == scale.to_bits()
            })
    }

    /// The kernel epoch of the picture a hit test reads: the frame the
    /// display acknowledged when one is attached (a frame only submitted, or
    /// one that failed, leaves its boxes as they were), else the last paint.
    pub(super) fn hit_epoch(&self) -> Option<u64> {
        if self.display.attached() {
            self.display.witness().map(|w| w.epoch)
        } else {
            self.brush.paint_epoch
        }
    }

    /// Whether the picture a hit test reads was rendered after `serial` (a
    /// `boxes_serial`): with no display attached, the hit test paints a fresh
    /// picture when one is stale, so any is.
    pub(super) fn hit_after(&self, serial: u64) -> bool {
        !self.display.attached() || self.display.witness().is_some_and(|w| w.serial > serial)
    }

    /// The `boxes_serial` of the picture a hit test reads: the acknowledged
    /// one with a display attached, else the latest painted.
    pub(super) fn hit_serial(&self) -> u64 {
        if self.display.attached() {
            self.display.witness().map_or(0, |w| w.serial)
        } else {
            self.boxes_serial
        }
    }

    /// Whether a newer picture is on its way to the hit test: the presenter
    /// is dirty, or a frame is out to the display.
    pub(super) fn picture_coming(&self) -> bool {
        self.dirty || (self.display.attached() && self.display.blocked())
    }

    /// The frame to submit to the display, painted if it is dirty; `None`
    /// while an earlier one is still pending.
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    pub fn display_frame(&mut self) -> Option<SubmittedFrame> {
        self.submitted_picture(false, |p| {
            p.frame_with_canvas_tick(crate::paint::FrameTarget::Pixels, false)
                .expect("a display frame requested CPU pixels")
        })
    }

    /// Paint one submitted picture for the Linux panel and its active pixel readers.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn panel_frame(
        &mut self,
        direct: bool,
        mirror: bool,
    ) -> Option<SubmittedFrame<PanelImage>> {
        self.submitted_picture(false, |p| p.panel_picture(direct, mirror))
    }

    /// Whether the direct Linux carrier may prepare a picture now. The host
    /// uses this same admission rule for rendering, frame ticks and its wake.
    #[cfg(target_os = "linux")]
    pub fn panel_can_prepare_ahead(&self) -> bool {
        if self.display.rendering || self.display.ahead.is_some() {
            return false;
        }
        let Some(pending) = self.display.pending.as_ref() else {
            return true;
        };
        if !pending.allows_ahead
            || !Rc::ptr_eq(&pending.origin, &self.display.origin)
            || self.present_wanted()
            || self.host.data_pending()
            || self.host.content_region().is_some()
            || self.reveal_waits_for_picture()
            // The pending picture's ACK can still clamp to its older field width.
            || self.field_reveal
            // Sync can complete a capture or surface request and create a hold,
            // revoking admission. Keep captures and surface requests on single-flight
            // so no outcome is published for a refused ahead picture.
            || self.host.canvas_wants_frame()
            || self.surfaces.has_pending_requests()
        {
            return false;
        }
        let picture = pending.picture.borrow();
        let (Some(picture), Some(shown)) = (picture.as_ref(), self.display.witness()) else {
            return false;
        };
        let next = &picture.witness;
        // An ACK that rebases or clamps input must precede the next paint.
        // Only active scrollers matter; rows may enter or leave while scrolling.
        next.document == shown.document
            && next.viewport == shown.viewport
            && next.scale == shown.scale
            && next.model_scroll.is_empty()
            && self
                .scroll
                .keys()
                .all(|id| match (shown.nodes.get(id), next.nodes.get(id)) {
                    // A covered route keeps its offset while neither picture paints it.
                    (None, None) => true,
                    (Some(a), Some(b)) => {
                        a.key == b.key
                            && a.parent == b.parent
                            && a.scroll_parent == b.scroll_parent
                            && match (a.scroll, b.scroll) {
                                (Some(a), Some(b)) => a.axes == b.axes && a.max == b.max,
                                (None, None) => true,
                                _ => false,
                            }
                    }
                    _ => false,
                })
    }

    /// Prepare at most one picture ahead of the pending present. The carrier
    /// must submit each GPU view before calling again and acknowledge in order.
    /// Initial pixels and held motion wait for their own present first.
    #[cfg(target_os = "linux")]
    pub fn panel_frame_ahead(&mut self, mirror: bool) -> Option<SubmittedFrame<PanelImage>> {
        self.submitted_picture(true, |p| p.panel_picture(true, mirror))
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn panel_picture(&mut self, direct: bool, mirror: bool) -> PanelImage {
        let p = self;
        #[cfg(target_os = "linux")]
        if direct && p.host.content_region().is_none() {
            p.brush.take_scanout();
            let pixels = p.frame_with_canvas_tick(
                crate::paint::FrameTarget::Scanout { readback: mirror },
                false,
            );
            if let Some((view, rotation)) =
                p.brush.take_scanout().filter(|_| p.last_frame_succeeded)
            {
                return PanelImage::Ink {
                    view,
                    rotation,
                    pixels,
                };
            }
            return PanelImage::Pixels(pixels.expect("a CPU display fallback returns its image"));
        }
        #[cfg(target_os = "macos")]
        let _ = (direct, mirror);
        PanelImage::Pixels(
            p.frame_with_canvas_tick(crate::paint::FrameTarget::Pixels, false)
                .expect("a display frame requested CPU pixels"),
        )
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    fn submitted_picture<P>(
        &mut self,
        ahead: bool,
        render: impl FnOnce(&mut Self) -> P,
    ) -> Option<SubmittedFrame<P>> {
        #[cfg(target_os = "linux")]
        let blocked = if ahead {
            !self.panel_can_prepare_ahead()
        } else {
            self.display.blocked()
        };
        #[cfg(not(target_os = "linux"))]
        let blocked = {
            let _ = ahead;
            self.display.blocked()
        };
        if blocked {
            return None;
        }
        // Sample and replay this display tick before captures and the ownership snapshot.
        self.sync_surfaces_with_canvas_tick(true);
        #[cfg(target_os = "linux")]
        if ahead && !self.panel_can_prepare_ahead() {
            return None;
        }
        // Keep A's owners alive for replay/failure during B's paint; swapping
        // afterward moves B into its receipt, without deep-copying any payload.
        let old_paint = self.brush.presentation();
        self.display.menu = self.menu_paint();
        let old_boxes = std::mem::take(&mut self.boxes);
        let old_page = self.boxes_page;
        let old_shown = self.ranges.shown.get();
        self.boxes_serial += 1;
        self.display.active = true;
        self.display.rendering = true;
        #[cfg(target_os = "linux")]
        if let Some(pending) = &self.display.pending {
            if let Some(picture) = pending.picture.borrow().as_ref() {
                // Numeric rolls and flow continue after B's text; A's text
                // stays in old_paint for input until its real replacement.
                self.brush.use_text_predecessor(&picture.paint);
            }
        }
        let pixels = render(self);
        self.display.rendering = false;
        let limits = self.collection_scroll_limits();
        let kernel = self.host.kernel();
        let mut witness = Witness {
            epoch: kernel.epoch(),
            #[cfg(any(target_os = "android", test))]
            presented: self.host.presented_generation,
            serial: self.boxes_serial,
            origin: self.display.origin.clone(),
            nodes: IdMap::default(),
            document: self.live_document(),
            viewport: self.viewport,
            scale: self.brush.scale.to_bits(),
            model_scroll: self.painted_collection_scroll(&self.boxes),
        };
        if self.last_frame_succeeded {
            witness.nodes.reserve(self.boxes.len());
            for b in &self.boxes {
                if let Some(n) = kernel.node(b.id) {
                    let scroll = Some(self.brush.scroll_bounds(
                        kernel,
                        self.host.content_region(),
                        &n,
                        limits.get(&b.id).copied(),
                        &|id| self.host.presented(id),
                        self.host.scaled_presented(),
                    ));
                    witness.nodes.insert(
                        b.id,
                        Seen {
                            key: n.key,
                            parent: n.parent,
                            scroll_parent: self.geometry_parent(n.id),
                            scroll,
                        },
                    );
                    // An `svg`'s elements paint inside its box and are hit
                    // there (`svg_hit`), with no boxes of their own.
                    if n.node_type == NodeType::Svg {
                        witness_svg(kernel, &n, &mut witness);
                    }
                    // Inline descendants have no boxes of their own; their
                    // identities were captured with the painted paragraph.
                    if let Some(paragraph) = self.brush.inline_text.get(&b.id) {
                        for id in paragraph.views() {
                            if let Some(node) = kernel.node(id) {
                                witness.nodes.entry(id).or_insert(Seen {
                                    key: node.key,
                                    parent: node.parent,
                                    scroll_parent: self.geometry_parent(id),
                                    scroll: None,
                                });
                            }
                        }
                    }
                }
            }
        }
        let picture = Picture {
            paint: self.brush.replace_presentation(old_paint),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            committed: self.brush.numerals.committed,
            boxes: std::mem::replace(&mut self.boxes, old_boxes),
            page: std::mem::replace(&mut self.boxes_page, old_page),
            witness,
            session: self.ranges.session(),
        };
        self.boxes_serial += 1;
        self.ranges.shown.set(old_shown);
        self.publish_ranges();
        let preparing_ahead = ahead && self.display.pending.is_some();
        #[cfg(target_os = "linux")]
        let waits_for_present = ahead && self.present_wanted();
        #[cfg(target_os = "linux")]
        if preparing_ahead && waits_for_present {
            // A list edge can start motion inside the paint. Its first
            // submitted picture must also carry what the earlier ACK begins.
            self.discard_picture(picture);
            self.repaint();
            return None;
        }
        let identity = Rc::new(Identity {
            origin: self.display.origin.clone(),
            succeeded: self.last_frame_succeeded,
            activatable: self.last_frame_succeeded && !self.dirty,
            picture: RefCell::new(Some(picture)),
            presentable: Cell::new(false),
            #[cfg(target_os = "linux")]
            allows_ahead: ahead
                && self.last_frame_succeeded
                && self.painted
                && !waits_for_present
                && !self.host.data_pending(),
        });
        let carried = self.capture_picture(preparing_ahead);
        #[cfg(target_os = "linux")]
        if self.display.pending.is_some() {
            self.display.ahead = Some(identity.clone());
        } else {
            self.display.pending = Some(identity.clone());
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.display.pending = Some(identity.clone());
        }
        Some(SubmittedFrame {
            pixels,
            identity,
            carried,
        })
    }

    /// The display presented `frame` at `at_ms` on the loop's clock: what
    /// it carried starts there (LLP 1003.001 D9).
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    pub fn display_presented<P>(
        &mut self,
        frame: &SubmittedFrame<P>,
        at_ms: f64,
    ) -> Option<String> {
        if !Rc::ptr_eq(&self.display.origin, &frame.identity.origin)
            || !frame.identity.presentable.replace(false)
        {
            return None;
        }
        self.picture_presented(frame.carried, at_ms)
    }

    /// The display has shown `frame`: whether it was the one pending.
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    pub fn display_complete(&mut self, frame: &SubmittedFrame) -> bool {
        self.acknowledge(frame, Some(&frame.pixels))
    }

    /// Publish the input geometry and any retained region pixels for this flip.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn panel_complete(&mut self, frame: &SubmittedFrame<PanelImage>) -> bool {
        self.acknowledge(frame, frame.mirror())
    }

    /// A lost presentation cannot acknowledge geometry or start its carried motion.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn panel_lost(&mut self, frame: &SubmittedFrame<PanelImage>) {
        if self
            .display
            .pending
            .as_ref()
            .is_some_and(|id| Rc::ptr_eq(id, &frame.identity))
        {
            self.display.pending = None;
            if let Some(picture) = frame.identity.picture.borrow_mut().take() {
                self.discard_picture(picture);
            }
            #[cfg(target_os = "linux")]
            if let Some(ahead) = self.display.ahead.take() {
                let picture = ahead.picture.borrow_mut().take();
                if let Some(picture) = picture {
                    self.discard_picture(picture);
                }
            }
            self.repaint();
            return;
        }
        #[cfg(target_os = "linux")]
        if self
            .display
            .ahead
            .as_ref()
            .is_some_and(|id| Rc::ptr_eq(id, &frame.identity))
        {
            self.display.ahead = None;
            if let Some(picture) = frame.identity.picture.borrow_mut().take() {
                self.discard_picture(picture);
            }
            self.repaint();
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn discard_picture(&mut self, picture: Picture) {
        if !Rc::ptr_eq(&self.display.origin, &picture.witness.origin) {
            return;
        }
        // This paint consumed the numeric change's clock. A retry retains it
        // without replacing newer work or rolls in the surviving predecessor.
        self.host.row_dirty.restore_commit(picture.committed);
        if let Some(pending) = &self.display.pending {
            let pending = pending.picture.borrow();
            if let Some(pending) = pending.as_ref() {
                self.brush
                    .discard_text(&picture.paint, Some(&pending.paint));
                return;
            }
        }
        self.brush.discard_text(&picture.paint, None);
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
    fn acknowledge<P>(&mut self, frame: &SubmittedFrame<P>, pixels: Option<&Arc<Pixmap>>) -> bool {
        if !self
            .display
            .pending
            .as_ref()
            .is_some_and(|p| Rc::ptr_eq(p, &frame.identity))
        {
            return false;
        }
        // Something shows the session from here on.
        self.unshown = false;
        // A lift cuts its picture from the pixels whose boxes it reads
        self.shown = None;
        // Consume once, even after reload. A retained pixel handle never pins
        // an old native paragraph/picture after this acknowledgement.
        let picture = frame.identity.picture.borrow_mut().take();
        let same_session = Rc::ptr_eq(&self.display.origin, &frame.identity.origin);
        // A fallback can reach the display without publishing new app geometry.
        frame.identity.presentable.set(same_session);
        if same_session && frame.identity.succeeded {
            if let Some(mut picture) = picture {
                let scale = picture.witness.scale;
                let model_scroll = std::mem::take(&mut picture.witness.model_scroll);
                self.brush.replace_presentation(picture.paint);
                self.boxes = picture.boxes;
                self.keep_shown(pixels, f32::from_bits(scale));
                self.boxes_page = picture.page;
                self.boxes_serial += 1;
                self.ranges.shown.set(picture.session);
                self.publish_ranges();
                self.display.acknowledged = Some(picture.witness);
                self.scrollbars_shown();
                self.retire_acknowledged_pointer();
                self.retire_pointer();
                self.acknowledge_collection_scroll(model_scroll);
                // Clamp the newest queued intent using B's numeric bounds, not
                // live C and not B's older scroll intent. If the clamp changes
                // an offset, B's pixels need a correction even with no live C.
                self.dirty |= self.clamp_scroll();
                // A keyboard rose under the field being edited before this
                // picture: these are the boxes that show where it left it.
                self.reveal_owed();
                if let Some(pixels) = pixels.filter(|_| self.host.content_region().is_some()) {
                    let before = self.host.content_region().unwrap().publication_painted();
                    self.last_region_frame = Some(pixels.clone());
                    self.last_region_scale = Some(scale);
                    if let Some(e) = self.host.content_region_painted(&self.brush) {
                        self.host.log(e);
                    }
                    if !before && self.host.content_region().unwrap().publication_painted() {
                        self.queue_collections();
                        self.dirty |= self.collection.pending();
                    }
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            self.display.pending = self.display.ahead.take();
        }
        #[cfg(not(target_os = "linux"))]
        {
            self.display.pending = None;
        }
        if Rc::ptr_eq(&self.display.origin, &frame.identity.origin)
            && frame.identity.activatable
            && self.activation_failed.is_none()
        {
            self.activate_first_pixel();
        }
        true
    }

    /// The data module did not activate: a failure line (LLP 1142 D4), in the
    /// journal and, while the runner measures, on stderr (logcat on Android)
    /// now, as a failed request's is; `clock data` answers it.
    fn activation_refused(&mut self, error: String) {
        self.host.runner_mut().alert(error.clone());
        for line in self.host.runner().take_alerts() {
            log_alert(&line);
        }
        self.activation_failed = Some(error);
    }

    pub(super) fn activate_first_pixel(&mut self) {
        #[cfg(target_os = "android")]
        self.open_android_module();
        self.painted = true;
        let activating = self.host.data_pending();
        match self.host.activate_data() {
            Ok(true) => {
                if let Some(error) = self.after_commit() {
                    self.activation_refused(error);
                    return;
                }
            }
            Err(error) => {
                self.activation_refused(error);
                return;
            }
            Ok(false) if self.host.data_pending() => return,
            Ok(false) => {}
        }
        if activating && !self.host.data_pending() {
            self.collection.data_ready();
            self.queue_collections();
        }
        self.land_cold_share();
        self.land_launch_share();
        if !self.reader_blesses {
            if let Some(u) = self.updates.as_mut() {
                u.boot_succeeded();
            }
        }
        self.sync_delivery();
    }
}
#[cfg(test)]
mod tests;

/// Witness an `svg`'s element subtree, so a hit on one of its elements finds
/// its handler through the painted `svg` (an attached display allows only
/// what the picture showed).
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
fn witness_svg(kernel: &Kernel, node: &exact_kernel::NodeRef<'_>, witness: &mut Witness) {
    for id in node.children() {
        if let Some(child) = kernel.node(id) {
            // A box's own scroll bounds stay (an element that is also a box).
            let seen = witness.nodes.entry(id).or_insert(Seen {
                key: child.key,
                parent: child.parent,
                scroll_parent: child.parent,
                scroll: None,
            });
            seen.key = child.key;
            seen.parent = child.parent;
            witness_svg(kernel, &child, witness);
        }
    }
}
