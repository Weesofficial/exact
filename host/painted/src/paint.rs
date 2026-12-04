//! @ref LLP 1015 §2; LLP 1014 D4 — the kernel tree is the painter's display list.
//!
//! One preorder walk paints node chrome, replaced content and measured text through [`Backend`].
//! Children inherit overflow clips and scroll offsets; motion supplies `transform-origin`
//! transforms and group opacity layers. Viewport boxes and clips serve agent layout and hit-testing.
//!
//! Backends: [`crate::gpu`] (vello), [`crate::ink`] (instanced geometry),
//! and [`crate::raster`] (the CPU fallback and pixel oracle).

use crate::image::Bitmap;
use crate::text::{Paragraph, Run, RunPaint, Shared, Spec, TextEngine};
use exact_kernel::style::{BackdropFilter, BackdropOp};
use exact_kernel::{
    BorderStyle, Dimension, Display, Kernel, NodeRef, NodeType, ObjectFit, Overflow, PropId,
    StyleId, StyleMask, StyleProps, ViewId,
};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use tiny_skia::{Pixmap, Point, Transform};
mod backend;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
mod presentation;
mod rotation;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "android", test))]
pub(crate) use presentation::Presentation;
pub mod border;
mod scene;
mod shape;
pub use scene::Scene;
pub use shape::Shape;
pub(crate) use shape::{bezier_outline, bezier_path, svg_bezier_path};
use space::sticky;
mod box_filter;
pub(crate) mod button;
mod caret;
mod composite;
pub(crate) mod control;
pub(crate) mod damage;
pub(crate) mod dates;
mod dialog_shadow;
pub(crate) use dialog_shadow::DialogShadow;
pub mod gradient;
mod grouped;
mod overlay;
pub(crate) mod scrollbar;
pub use gradient::GradientPaint;
pub(crate) use overlay::TopSurface;
pub(crate) mod field;
mod fixed;
mod fragments;
pub(crate) use fragments::{center as tap_point, hits, slop_hits};
pub(crate) use lift::{scheme_of, Ghost, Lift};
mod alert;
pub(crate) mod inline;
pub(crate) mod inline_frame;
pub(crate) mod inline_opacity;
mod layer;
mod lift;
mod visibility;
pub(crate) use visibility::paints;
#[cfg(test)]
pub(crate) use visibility::revealed;
mod ground;
pub(crate) mod look;
pub use look::page_color;
pub(crate) mod material;
pub(crate) use alert::Picture as AlertPicture;
pub use material::{FieldText, FieldTexts};
pub(crate) mod native;
pub(crate) mod neutral;
pub(crate) mod numerals;
pub(crate) mod ripple;
pub(crate) use native::object_fit_of;
pub use native::NativeKind;
mod bleed;
mod order;
mod placed;
mod presented;
mod shared;
pub use shared::{SharedElement, SharedState};
mod prose;
mod region;
pub mod rows;
mod shadow;
pub(crate) mod space;
mod split;
pub(crate) mod stage;
mod svg;
pub(crate) mod tape;
#[cfg(test)]
pub(crate) use svg::fitted;
pub(crate) use svg::paint_symbol;
mod motion;
pub(crate) mod symbol_effect;
mod text_clip;
mod text_decoration;
mod text_shadow;
mod text_stroke;
mod tint;
mod window_fade;
pub(crate) mod zoom;
use inline::{presented_color, presented_text_colors, text_backgrounds, text_palette};
pub use presented::{PaintValues, Presented};
pub(crate) use region::{ActionNode, ActionSlot, RegionActions, ScrollBounds};
pub use svg::{resolve_with, Ink, SvgPaint};
use tint::image_tint;

/// A rectangle as (x, y, w, h).
pub type Rect4 = (f32, f32, f32, f32);

// Frozen numeric/style operands. Capture resolves environment and appearance
// once; geometry is evaluated at the published frame with ordinary f32 order.
struct BoxPaint {
    radii: [Dimension; 4],
    /// What a radius that is a calculation with a percentage resolves under;
    /// `None` when no radius reads the environment.
    env: Option<exact_kernel::Env>,
    /// CSS `background-clip` (LLP 1077 D6).
    clip: exact_kernel::BackgroundClip,
    corners: Option<exact_kernel::corner::CornerShape>,
    widths: [f32; 4],
    styles: [BorderStyle; 4],
    colors: [[u8; 4]; 4],
    background: [u8; 4],
    gradients: Vec<gradient::Captured>,
    padding: [f32; 4],
    shadows: Vec<shadow::ShadowPaint>,
    /// The ordered backdrop functions, or the winning material's blur.
    backdrop: BackdropFilter,
}
#[derive(Clone, Copy)]
struct BoxGeometry {
    outer: Shape,
    content: Rect4,
    // Left and top padding + border, summed as the kernel's measure closure
    // sums them: flowed text is measured and painted around the same bits.
    inset: (f32, f32),
    /// How far its background reaches into the window's bands (`bleed.rs`).
    bleed: [f32; 4],
}
impl BoxGeometry {
    /// The content box on the content edge's curve: where a picture or a
    /// canvas's bitmap is clipped, inside the border (CSS Backgrounds 3 §5.3).
    fn content_edge(&self) -> Shape {
        self.outer.within(self.content)
    }
}
impl BoxPaint {
    fn capture(node: &NodeRef<'_>, kernel: &Kernel, dark: bool) -> Self {
        let effective = node.effective_style();
        let s = &*effective;
        let widths = s.border_widths();
        // `currentcolor`, read only when a drawn side, the background or a shadow takes it.
        let current =
            std::cell::LazyCell::new(|| node.computed_row(StyleId::TextColor, |s| s.text_color));
        let fill = s.background_color.unwrap_or_else(|| *current);
        let colors = match widths.iter().any(|w| *w > 0.0) {
            true => s.border_colors(*current).map(|c| rgba(c.resolve(dark))),
            false => [[0; 4]; 4],
        };
        let (radii, env) = border::radii(node, kernel, s);
        // A background the author did not write is the contrast palette's.
        let contrast = (!s.written.has(StyleId::BackgroundColor))
            .then(look::contrast)
            .flatten();
        // Layout resolves percentage padding against the containing block's width.
        let (left, top, right, bottom) = kernel.resolved_padding(node.key).unwrap_or_default();
        // @ref LLP 1053.000 D4 — a material wins over `backdrop-filter`; a
        // name the table lacks draws ultra-thin ([`material_note`]).
        let material = node.props.str(PropId::BackgroundMaterial).map(|name| {
            exact_kernel::generated::material(name)
                .or_else(|| exact_kernel::generated::material("ultra-thin"))
                .expect("the schema declares ultra-thin")
        });
        Self {
            radii,
            env,
            corners: Some(s.rare.corner_shape).filter(|c| !c.is_round()),
            clip: s.background_clip,
            widths,
            styles: [
                s.border_style_top,
                s.border_style_right,
                s.border_style_bottom,
                s.border_style_left,
            ],
            colors,
            background: match (contrast, material) {
                (Some(palette), _)
                    if s.background_color.is_some_and(|c| c.resolve(dark).a() != 0) =>
                {
                    palette.window
                }
                // The material's tint (a glass's `-exact-glass-tint` in place of the table's) where the
                // author painted no background, as the web's rule sits under an inline one (LLP 1053.000 D4).
                (_, Some(m)) if fill.resolve(dark).a() == 0 => {
                    if m.ios.starts_with("glass") && s.written.has(StyleId::GlassTint) {
                        rgba(s.rare.glass_tint.resolve(dark))
                    } else if dark {
                        m.dark
                    } else {
                        m.light
                    }
                }
                _ => rgba(fill.resolve(dark)),
            },
            gradients: gradient::Captured::capture(s, dark),
            shadows: match s.box_shadow.shadows() {
                [] => Vec::new(),
                _ => shadow::ShadowPaint::capture(s, rgba(current.resolve(dark)), dark),
            },
            backdrop: material.map_or_else(
                || s.backdrop_filter.clone(),
                |m| BackdropFilter(vec![BackdropOp::Blur(m.blur)]),
            ),
            padding: [top, right, bottom, left],
        }
    }
    fn geometry(&self, rect: Rect4) -> BoxGeometry {
        let (x, y, w, h) = rect;
        let widths = self.widths;
        let pad = self.padding;
        BoxGeometry {
            inset: (pad[3] + widths[3], pad[0] + widths[0]),
            bleed: [0.0; 4],
            outer: Shape::elliptical(rect, self.outer_radii(w, h)).with_corners(self.corners),
            content: (
                x + widths[3] + pad[3],
                y + widths[0] + pad[0],
                self.content_width(w),
                (h - widths[0] - widths[2] - pad[0] - pad[2]).max(0.0),
            ),
        }
    }
    fn paint(&self, backend: &mut dyn Backend, geometry: &BoxGeometry, ts: Transform) {
        // The outer shadows, the list's first on top: by the backend's blur
        // where it has one, else as bands.
        for s in self.shadows.iter().rev().filter(|s| !s.inset()) {
            let bands = || s.fills(&geometry.outer, self.widths);
            backend.box_shadow(s.blurred(&geometry.outer), &geometry.outer, &bands, ts);
        }
        // @ref LLP 1053.000 D2 — the backdrop filters under the background.
        if !self.backdrop.is_none() {
            backend.backdrop_filter(&geometry.outer, &self.backdrop, ts);
        }
        let back = bleed::geometry(geometry);
        self.emit(&back, |shape, color| backend.fill(&shape, color, ts));
        // The last layer first, so the first is on top (LLP 1077 D5), within
        // the background's clip (D6).
        if let Some(clip) = self.background_shape(&back) {
            for g in self.gradients.iter().rev() {
                gradient::paint(g, &back.outer, &clip, self.widths, backend, ts);
            }
        }
        for s in self.shadows.iter().rev().filter(|s| s.inset()) {
            let bands = || s.fills(&geometry.outer, self.widths);
            backend.box_shadow(None, &geometry.outer, &bands, ts);
        }
        for part in self.borders(geometry) {
            backend.fill_border(&part, ts);
        }
    }
    /// The background colour: within its `background-clip` (LLP 1077 D6).
    fn emit(&self, geometry: &BoxGeometry, mut emit: impl FnMut(Shape, [u8; 4])) {
        let Some(shape) = self.background_shape(geometry) else {
            return;
        };
        if self.background[3] > 0 && shape.rect.2 > 0.0 && shape.rect.3 > 0.0 {
            emit(shape, self.background);
        }
    }
    /// The outer `box-shadow`s, under everything else (LLP 1064 D2), the
    /// list's first on top (LLP 1077 D4).
    fn shadow_fills(&self, geometry: &BoxGeometry) -> Vec<border::BorderFill> {
        self.shadows
            .iter()
            .rev()
            .filter(|s| !s.inset())
            .flat_map(|s| s.fills(&geometry.outer, self.widths))
            .collect()
    }
    /// The inset `box-shadow`s, over the background and under the border.
    fn inset_shadow_fills(&self, geometry: &BoxGeometry) -> Vec<border::BorderFill> {
        self.shadows
            .iter()
            .rev()
            .filter(|s| s.inset())
            .flat_map(|s| s.fills(&geometry.outer, self.widths))
            .collect()
    }
    /// The border, one fill per colour, joined as the web joins sides.
    fn borders(&self, geometry: &BoxGeometry) -> Vec<border::BorderFill> {
        let mut fills =
            border::border_fills_styled(&geometry.outer, self.widths, self.colors, self.styles);
        fills.extend(border::pattern_fills(
            &geometry.outer,
            self.widths,
            self.colors,
            self.styles,
        ));
        fills
    }
}
type ProjectiveHit = ([f32; 9], Rect4, Option<Rect4>, [[f32; 3]; 2]);

/// A node's box as painted: its transformed bounding box in viewport
/// points, the clip it was painted under (viewport points, axis-aligned),
/// and its scroll offset when it is a scroll container.
#[derive(Debug, Clone)]
pub struct PaintedBox {
    /// The node.
    pub id: ViewId,
    /// The box.
    pub rect: Rect4,
    /// The first text baseline in the scroll plane of this painted box.
    pub(crate) baseline: Option<(f32, f32)>,
    /// The paragraph's layout origin in the same plane as its border box.
    pub(crate) text_origin: Option<(f32, f32)>,
    /// The clip, `None` when unclipped.
    pub clip: Option<Rect4>,
    /// The scroll offset for a scroll container.
    pub scroll: Option<(f32, f32)>,
    /// A claimed scroller's claim as this picture painted it (LLP 1123 D14).
    pub(crate) claim: Option<Box<crate::safe_area::ScrollClaim>>,
    /// Generic pointer eligibility of this painted scene, including inheritance.
    pub(crate) pointer_hit: bool,
    /// Whether the node showed: by its `visibility` or a ghost's reveal, and
    /// outside any transparent (`opacity: 0`) subtree.
    pub(crate) visible: bool,
    /// Rounded box or control face in local space, used for scrollbar coverage.
    rounded_border: Option<Rc<exact_kernel::svg::Path>>,
    shape_clips: Vec<shape::HitClip>,
    projective: Option<Box<ProjectiveHit>>,
    affine: Option<(Transform, Rect4)>,
    unpress: Option<Box<Transform>>,
    hit: Option<Box<presented::HitGeometry>>,
}

mod frame;
pub(crate) mod grid;
pub(crate) mod reveal_walk;
pub use crate::canvas2d::CanvasUpdate;
pub use backend::{Backend, FrameTarget, WindowLayer, POINTER};
pub use exact_ink::Rotation;
pub use frame::Frame;
use grid::{paint_rect, PaintOffset};

/// The painter: the walk over one backend.
pub struct Painter {
    /// Module replies from a replaced kernel must not name its new allocations.
    pub(crate) native_session: u64,
    pub(crate) split: Option<crate::presenter::split::Split>,
    pub(crate) window_canvas: Option<ViewId>,
    pub(crate) gpu_canvases: std::collections::BTreeMap<ViewId, bool>,
    pub(crate) media: native::Media,
    boxless_native: Option<Vec<ViewId>>,
    /// Roots whose players belong to a separate pass of the enclosing painter.
    apart_pass_roots: Vec<ViewId>,
    pub(crate) alerts: Vec<alert::Picture>,
    markers: HashMap<ViewId, HashMap<ViewId, String>>,
    /// Shared with the kernel measurer.
    pub text: Shared,
    /// Device pixels per point.
    pub scale: f32,
    /// The backend draws on a display's pixels ([`Backend::pixel_grid`]).
    pixel_grid: bool,
    grid_suspended: bool,
    /// Which appearance a `light-dark()` colour resolves to (LLP 1034 D2):
    /// what the app's `setScheme` last said, else the system's, which the
    /// device's shell or an agent tells the presenter; `light` until one does.
    pub dark: bool,
    /// How the device writes dates, where its shell told it: what a date
    /// control shows (`dates.rs`).
    pub(crate) dates: Option<dates::Dates>,
    output: rotation::Output,
    backend: Box<dyn Backend>,
    #[cfg(test)]
    pub(crate) rank_passes: usize,
    /// Retained until the kernel commits; scroll and damage paints reuse it.
    pub(crate) paint_epoch: Option<u64>,
    ranks: Rc<BTreeMap<ViewId, i64>>,
    /// This epoch's walked nodes' potentials, and passes since a full one.
    fresh_order: HashMap<ViewId, exact_kernel::paint_order::Potentials>,
    rank_increments: u32,
    pub(crate) placements: BTreeMap<ViewId, crate::placement::Placement>,
    /// The canvases whose children their surfaces composite, and their pictures.
    pub(crate) composites: composite::Composites,
    /// Canvas 2D snapshots and GPU readbacks.
    pub(crate) canvases: crate::canvas2d::CanvasPictures,
    /// Each hatched node's overlay as last published (LLP 1075.003.000.001 §2.2.1).
    pub(crate) overlays: BTreeMap<ViewId, Arc<Pixmap>>,
    pub(crate) top_surface: Option<TopSurface>,
    pub(crate) scrollbars: scrollbar::State,
    viewport: (f32, f32),
    /// How far the window reaches past each edge of the viewport (`bleed.rs`).
    pub(crate) bands: [f32; 4],
    cpu_ms: Option<f64>,
    /// What a reorder lifts: a row in its list, or a ghost over everything.
    pub(crate) lift: Lift,
    rows_ghost: Option<exact_kernel::NodeKey>,
    pub(crate) shared: SharedState,
    // Accepted owners retain their paragraph leases while a subsequent backend frame fails.
    accepted_text: Rc<BTreeMap<exact_kernel::NodeKey, Rc<Paragraph>>>,
    pub(crate) reader_highlights:
        BTreeMap<exact_kernel::NodeKey, inline_frame::selection::Highlight>,
    pub(crate) field_text: HashMap<ViewId, Rc<field::PaintedField>>,
    pub(crate) caret_opacity: u8,
    pub(crate) composition: Option<Rc<field::Composition>>,
    pub(crate) inline_text: HashMap<ViewId, Rc<inline_frame::PaintedInline>>,
    region_picture: Option<Rc<region::Picture>>,
    /// How many times a moving list value (a `d`, a `filter`, a clip) presented a new value: a current
    /// region's picture taken at another count, a restored one too, is taken again (LLP 1003.003 D7).
    region_motion: u64,
    region_frame: Option<region::Published>,
    damage: damage::Retained,
    /// `backgroundMaterial` names the schema lacks.
    materials: std::collections::BTreeSet<String>,
    notes: Vec<String>,
    svg_warned: std::collections::BTreeSet<exact_kernel::NodeKey>,
    decoration_warning: bool,
    /// The root of the 3D island being painted flat (LLP 1077 D8).
    flatten: Option<ViewId>,
    /// The current focus's visibility decision, separate from the last input's modality.
    pub(crate) ringless: Option<ViewId>,
    /// The focus visual follows WinUI's input tracking, not Chrome's `:focus-visible` (LLP
    /// 1115.004 D9.2): pointer movement counts as input, and a key
    /// held with Ctrl, Alt or the Windows key counts as keyboard input.
    pub(crate) winui_focus: bool,
    /// The last input was a pointer; Windows and Android start in this mode.
    pub(crate) pointer_modality: bool,
    /// Android's touch mode (LLP 1115.001 D7.6): a finger or pen also hides the current ring.
    pub(crate) touch_mode: bool,
    /// Whose shapes a symbol role takes: the process's (`look::symbols`).
    pub(crate) symbols: exact_kernel::SymbolSet,
    /// The control under a pointer that hovers, and the one a contact holds
    /// down (`presenter/feedback.rs`), which the neutral look washes.
    pub(crate) feedback: (Option<ViewId>, Option<ViewId>),
    /// The control a held `active` presses (`presenter/held.rs`), beside a contact's.
    pub(crate) held_press: Option<ViewId>,
    /// The focus is on something that presses, which Material shows by its
    /// state layer (`ripple.rs`).
    pub(crate) focus_presses: bool,
    /// Material's ripples, each from its press's touch (`ripple.rs`).
    pub(crate) ripples: ripple::Ripples,
    /// Each symbol's `-exact-symbol-effect` (`symbol_effect.rs`).
    pub(crate) symbol_effects: symbol_effect::SymbolEffects,
    /// `startViewTransition()`'s kept drawing and fade (`window_fade.rs`).
    pub(crate) window: window_fade::WindowFade,
    /// The background the last box painted shows, its states' over its own,
    /// which its `background-clip: text` fills with (`text_clip`).
    clipped: Option<(ViewId, [u8; 4])>,
    /// Each hosted text field's content box in its own border box (x, y,
    /// width, height), as last walked (`field.rs`, LLP 1115.001 D8).
    pub(crate) field_content: HashMap<ViewId, [f32; 4]>,
    rows: rows::Rows,
    /// The `svg` painting now: its elements the reader animates.
    svg_layers: Vec<(ViewId, Presented)>,
    /// Active SVG clip bounds in the painter's coordinate space (points).
    svg_clip: Option<Rect4>,
    /// How many boxes the last walk painted: the next one's room.
    boxes_hint: usize,
    /// Numeric text rolling (LLP 1077 D15), and the clock it rolls by.
    pub(crate) numerals: numerals::Numerals,
    /// Material's fields' labels, floated or resting (`material.rs`).
    pub(crate) labels: material::Labels,
    /// The routes the presenter places itself, and their kept drawings.
    pub(crate) stage: stage::Stage,
    kept: stage::Kept,
    /// Each zoomable container's zoom as the presenter set it (`zoom.rs`).
    pub(crate) zoom: BTreeMap<ViewId, f32>,
}

struct Walk<'a, 'b> {
    scene: &'b Scene<'a>,
    /// The scheme this walk starts in and the page colour under its roots
    /// (`ground.rs`).
    frame_dark: bool,
    frame_background: [u8; 4],
    /// Offscreen boxes can cover the frame's scrollbars too.
    scrollbar_cover: bool,
    scroll_grids: Vec<(ViewId, Option<f32>)>,
    hit_space: Option<(Transform, Option<Rect4>)>,
    in_drag_transform: bool,
    boxes: Vec<PaintedBox>,
    text: BTreeMap<exact_kernel::NodeKey, Rc<Paragraph>>,
    fields: HashMap<ViewId, Rc<field::PaintedField>>,
    inline: HashMap<ViewId, Rc<inline_frame::PaintedInline>>,
    skip: Option<exact_kernel::NodeKey>,
    replay: Option<&'b region::Replay<'b>>,
    /// Each node's rank among its siblings (LLP 1083.000 §2.4), twice its
    /// value, from the kernel's one definition.
    ranks: Rc<BTreeMap<ViewId, i64>>,
    /// Painting a ghost, whose root this is: the `visibility: hidden` the
    /// row inherits from its wrapper shows, one its own nodes set does not
    /// (`lift.rs`; b6 review B4).
    reveal: Option<ViewId>,
    alerts: Rc<[exact_kernel::NodeKey]>,
    dialog: Option<ViewId>,
    fixed: fixed::FixedWalk,
    native_passes: native::Passes,
    /// In a visit whose audio and module views another walk of the frame names.
    discard_players: bool,
}

impl Painter {
    /// Whether `node` has a material (which blurs its backdrop); notes a name
    /// the schema lacks, once, for the host's log (LLP 1053.000 D4).
    fn material_note(&mut self, node: &NodeRef<'_>) -> bool {
        let Some(name) = node.props.str(PropId::BackgroundMaterial) else {
            return false;
        };
        if exact_kernel::generated::material(name).is_none() && self.materials.insert(name.into()) {
            self.notes.push(format!(
                "backgroundMaterial `{name}` is not a material; drawing ultra-thin"
            ));
        }
        true
    }

    /// Host warnings noted since the last call.
    pub fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    /// A painter over a backend.
    pub fn new(text: Shared, scale: f32, backend: Box<dyn Backend>) -> Painter {
        Painter {
            native_session: native::new_session(),
            split: None,
            window_canvas: None,
            gpu_canvases: Default::default(),
            media: Default::default(),
            boxless_native: None,
            apart_pass_roots: Vec::new(),
            markers: HashMap::new(),
            text,
            scale,
            pixel_grid: backend.pixel_grid(),
            grid_suspended: false,
            dark: false,
            dates: None,
            backend,
            output: Default::default(),
            #[cfg(test)]
            rank_passes: 0,
            alerts: Vec::new(),
            paint_epoch: None,
            fresh_order: HashMap::new(),
            rank_increments: 0,
            ranks: Rc::default(),
            accepted_text: Rc::default(),
            lift: Lift::default(),
            rows_ghost: None,
            shared: SharedState::default(),
            region_picture: None,
            region_motion: 0,
            region_frame: None,
            damage: Default::default(),
            materials: Default::default(),
            notes: Vec::new(),
            svg_warned: Default::default(),
            decoration_warning: false,
            placements: BTreeMap::new(),
            composites: Default::default(),
            canvases: Default::default(),
            overlays: BTreeMap::new(),
            top_surface: None,
            scrollbars: Default::default(),
            viewport: (0., 0.),
            bands: [0.0; 4],
            cpu_ms: None,
            flatten: None,
            ringless: None,
            winui_focus: cfg!(windows),
            pointer_modality: cfg!(windows) || cfg!(target_os = "android"),
            touch_mode: cfg!(target_os = "android"),
            symbols: look::symbols(),
            feedback: (None, None),
            held_press: None,
            focus_presses: false,
            ripples: Default::default(),
            symbol_effects: Default::default(),
            window: Default::default(),
            clipped: None,
            field_content: HashMap::new(),
            field_text: HashMap::new(),
            reader_highlights: BTreeMap::new(),
            caret_opacity: 255,
            composition: None,
            inline_text: HashMap::new(),
            rows: Default::default(),
            boxes_hint: 0,
            svg_layers: Vec::new(),
            svg_clip: None,
            numerals: Default::default(),
            labels: Default::default(),
            stage: Default::default(),
            kept: Default::default(),
            zoom: BTreeMap::new(),
        }
    }

    /// The active backend's name.
    pub fn backend(&self) -> &'static str {
        self.backend.name()
    }

    /// Another backend from here on (the CPU's, once the GPU's failed a frame).
    pub fn replace_backend(&mut self, backend: Box<dyn Backend>) {
        self.pixel_grid = backend.pixel_grid();
        self.backend = backend;
    }

    /// The last frame's (paint, readback) milliseconds; CPU readback is zero.
    pub fn last_frame_ms(&self) -> Option<(f64, f64)> {
        self.backend
            .last_frame_ms()
            .or(self.cpu_ms.map(|ms| (ms, 0.)))
    }

    /// Accepted leaves that fell back after an incomplete bounded walk.
    pub fn flow_failures(&self) -> impl Iterator<Item = exact_kernel::NodeKey> + '_ {
        self.accepted_text
            .iter()
            .filter_map(|(key, p)| p.flow_incomplete().then_some(*key))
    }

    /// Accepted leases outside the current text catalog, deduplicated by Rc.
    /// A catalog swap followed by failed frames retains the previous accepted
    /// set until successful replacement. Diagnostic-only; not total residency.
    pub fn retiring_text_residency(&self) -> crate::text::RetiringResidency {
        self.text
            .borrow()
            .retiring_accepted(self.accepted_text.values())
    }

    /// Paint the scene into a viewport of the given size (points).
    pub fn paint(&mut self, scene: &Scene<'_>, viewport: (f32, f32)) -> Result<Frame, String> {
        self.paint_selected(scene, viewport, None, None)
    }

    /// Paint exactly the registered selected branch. An accepted publication
    /// requires its native snapshot; live candidate text is never a fallback.
    pub(crate) fn paint_region(
        &mut self,
        scene: &Scene<'_>,
        viewport: (f32, f32),
        region: &crate::content_region::ContentRegionState,
        collection_limits: &BTreeMap<ViewId, f32>,
        actions: &mut RegionActions<'_>,
    ) -> Result<Frame, String> {
        region.validate_scale(self.scale)?;
        self.validate_region_presentation(scene, region)?;
        if self.backend.name() == "gpu" {
            return Err("content-region trial requires CPU painting".into());
        }
        let receipt = region
            .receipt()
            .ok_or("content region has no successful layout")?;
        match &receipt.selection {
            exact_kernel::RegionSelection::Pending(key) if *key == region.binding().pending => {
                let frame =
                    self.paint_selected(scene, viewport, Some(region.binding().content), None)?;
                self.region_picture = None;
                self.region_frame = Some(region::Published {
                    incarnation: region.incarnation().clone(),
                    selection: None,
                });
                Ok(frame)
            }
            exact_kernel::RegionSelection::Pending(_) => {
                Err("content region placeholder identity mismatch".into())
            }
            exact_kernel::RegionSelection::Accepted(publication) => {
                let picture = if receipt.current {
                    // A flat native paint/hit snapshot, never an app/layout
                    // graph. Only bounded action scalars are copied; paragraph
                    // UTF-8 and cold text lookup remain outside this path.
                    region::Picture::capture(
                        self,
                        scene,
                        region,
                        publication,
                        collection_limits,
                        actions,
                    )?
                } else {
                    self.region_picture
                        .as_ref()
                        .filter(|p| p.belongs_to(region))
                        .cloned()
                        .ok_or("retained content has no matching native picture")?
                };
                // Validate source, project once, and preflight every prepared
                // text query before backend.begin or any shell/content emission.
                let replay = region::Replay::prepare(
                    &picture,
                    scene,
                    receipt.origin,
                    region.binding().content,
                    viewport,
                    self.scale,
                    actions,
                )?;
                let frame = self.paint_selected(
                    scene,
                    viewport,
                    Some(region.binding().pending),
                    Some(&replay),
                )?;
                self.region_frame = Some(region::Published {
                    incarnation: region.incarnation().clone(),
                    selection: Some((picture.publication().clone(), receipt.origin)),
                });
                self.region_picture = Some(picture);
                Ok(frame)
            }
        }
    }

    fn paint_selected_for(
        &mut self,
        scene: &Scene<'_>,
        viewport: (f32, f32),
        skip: Option<exact_kernel::NodeKey>,
        replay: Option<&region::Replay<'_>>,
        target: FrameTarget,
    ) -> Result<Frame<Option<Arc<Pixmap>>>, String> {
        #[cfg(target_os = "macos")]
        let _trace = exact_ink::device::apple::Trace::new(c"paint walk");
        let started = std::time::Instant::now();
        self.viewport = viewport;
        let frame_background = page_color(self.dark);
        self.backend.page(frame_background);
        let partial = if let Some(previous) = self.damage.pixels.as_ref().filter(|_| {
            self.output.rotation == exact_ink::Rotation::R0
                && !self.damage.next.is_empty()
                && self.top_surface.is_none()
                && (!self.scrollbars.enabled || self.split.is_some())
        }) {
            self.backend.begin_damage(
                viewport.0,
                viewport.1,
                self.scale,
                previous,
                &self.damage.next,
            )
        } else {
            self.backend.begin(viewport.0, viewport.1, self.scale);
            false
        };
        if partial {
            self.damage.last = self.damage.next.clone();
        } else {
            self.damage.last.clear();
        }
        self.damage.next.clear();
        self.damage.unsupported = false;
        if self.paint_epoch != Some(scene.kernel.epoch()) {
            self.svg_warned
                .retain(|key| scene.kernel.node_by_key(*key).is_some());
            self.markers.clear();
            self.refresh_ranks(scene.kernel);
            self.order_shared(scene);
            self.paint_epoch = Some(scene.kernel.epoch());
            #[cfg(test)]
            {
                self.rank_passes += 1;
            }
        }
        self.drop_unrendered_flights(scene);
        self.backend.shared_frame(&self.shared);
        let mut walk = Walk {
            scene,
            frame_dark: self.dark,
            frame_background,
            scrollbar_cover: self.scrollbars.enabled,
            scroll_grids: grid::page_scroll_grid(self.grid()),
            hit_space: None,
            in_drag_transform: false,
            boxes: Vec::with_capacity(self.boxes_hint),
            text: BTreeMap::new(),
            fields: HashMap::new(),
            inline: HashMap::new(),
            skip,
            replay,
            ranks: self.ranks.clone(),
            reveal: None,
            alerts: self.alerts.iter().map(|a| a.key).collect(),
            dialog: None,
            fixed: Default::default(),
            native_passes: Default::default(),
            discard_players: false,
        };
        walk.fixed.push_viewport();
        let old_bars = std::mem::take(&mut self.scrollbars.bars);
        self.held_media(scene.kernel);
        self.invalidate_ghost_rows(scene.kernel);
        self.rows_begin(&walk);
        let kept = self.kept_places(&walk, None, scene.roots);
        let page = self.drawn_scroll(scene.page);
        let space = Transform::from_translate(-page.0 as f32, -page.1 as f32);
        let last = self.stage_after(scene.roots);
        for (at, root) in scene.roots.iter().enumerate() {
            self.replay_kept(&walk, &kept, at, space);
            self.node(&mut walk, *root, Transform::identity(), page, None);
            self.paint_stage(&mut walk, *root, Some(*root) == last);
        }
        self.replay_kept(&walk, &kept, scene.roots.len(), space);
        self.flush_fixed(&mut walk);
        self.paint_sheets(&mut walk);
        self.paint_ghost(&mut walk);
        self.paint_alert(&mut walk);
        self.finish_native_passes(&mut walk);
        self.window_fade(&mut walk, page, last, target != FrameTarget::Geometry);
        self.rows_end();
        if let Some(menu) = &scene.menu {
            self.menu(menu);
        }
        self.paint_top_surface(viewport);
        if let Some((px, py)) = scene.pointer {
            self.backend.pointer(px, py);
        }
        self.boxes_hint = walk.boxes.len();
        #[cfg(target_os = "macos")]
        drop(_trace);
        let finished = self
            .output
            .finish(self.backend.as_mut(), target)
            .and_then(|pixels| {
                if target == FrameTarget::Pixels && pixels.is_none() {
                    Err("paint backend returned no pixels for capture".into())
                } else {
                    Ok(pixels)
                }
            });
        if self.backend.name() == "cpu" {
            self.cpu_ms = Some(started.elapsed().as_secs_f64() * 1000.);
        }
        // Publication is the ownership boundary. On Err the previous accepted
        // set remains intact; candidate leases simply unwind with `walk`.
        self.motion_painted(scene.kernel);
        if finished.is_ok() {
            self.accepted_text = Rc::new(walk.text);
            self.field_text = walk.fields;
            self.inline_text = walk.inline;
        } else {
            self.scrollbars.bars = old_bars;
            self.discard_rows();
            drop(walk.text);
        }
        // Pending measurements end with every paint attempt, including failure.
        self.text.borrow_mut().finish_text_frame();
        let pixmap = finished?.map(Arc::new);
        self.damage.pixels = pixmap.clone().filter(|_| {
            self.output.rotation == exact_ink::Rotation::R0
                && (self.split.is_some()
                    || self
                        .accepted_text
                        .values()
                        .any(|p| !p.fragments().is_empty()))
        });
        self.damage.dark = self.dark;
        self.damage.scrollbars = self.scrollbars.ink();
        self.damage.focus_ink = damage::field_focus_ink(scene.kernel, scene.focus);
        Ok(Frame {
            pixmap,
            boxes: walk.boxes,
        })
    }

    fn node_content(
        &mut self,
        walk: &mut Walk<'_, '_>,
        id: ViewId,
        ts: Transform,
        offset: PaintOffset,
        clip_rect: Option<Rect4>,
    ) {
        let ghosted = self.ghost_walks_wrapper(walk, id) && walk.reveal != Some(id);
        let separate = self.apart_pass_roots.contains(&id);
        if separate {
            self.note_native_pass(walk, id, false);
        }
        self.with_discarded_players(walk, ghosted || separate, |painter, walk| {
            painter.node_content_inner(walk, id, ts, offset, clip_rect);
        });
    }

    fn node_content_inner(
        &mut self,
        walk: &mut Walk<'_, '_>,
        id: ViewId,
        ts: Transform,
        offset: PaintOffset,
        clip_rect: Option<Rect4>,
    ) {
        if self.placed(walk, id, ts, offset, clip_rect) {
            self.row_refuse();
            return;
        }
        if let Some(replay) = walk.replay.filter(|r| {
            walk.scene
                .kernel
                .node(id)
                .is_some_and(|n| n.key == r.content)
        }) {
            replay.paint(self, walk, ts, offset, clip_rect);
            return;
        }
        let Some(node) = walk.scene.kernel.node(id) else {
            return;
        };
        // An SVG element is its `svg`'s content, painted there (LLP 1055 D4).
        if walk.skip == Some(node.key) || node.node_type.is_svg_element() {
            return;
        }
        if walk.draws_alert_elsewhere(&node) || node.is_inline_run() {
            return;
        }
        if self.unpainted_if_hidden(walk, &node) || self.paint_fixed_enter(walk, &node) {
            return;
        }
        // The roles drawn in the accent read the nearest authored accent color.
        let _accent = accent_scope(&node);
        let mut p = (walk.scene.presented)(id);
        self.symbol_effect(&node, &mut p);
        self.owner_canvas(walk, &node, &p, ts, offset);
        self.row_node(walk, &node, &p);
        // @ref LLP 1077 D8 — turned or moved in space: painted apart, warped.
        if self.spatial(walk, &node, &p, ts, offset, clip_rect) {
            self.row_refuse();
            self.damage.unsupported = true;
            return;
        }
        let flat = self.flatten == Some(id);
        let transformed = grid::leaves_grid(&node, &p);
        let rect = self.node_rect(&node, offset, &p);
        let (x, y, w, h) = rect;
        let surface = p.surface(rect);
        // Damage ignores shadows outside the box (LLP 1043.000 §3 D7).
        self.damage.unsupported |= p.moves()
            || p.dark.is_some_and(|dark| dark != self.dark)
            || p.opacity != 1.0
            || node.node_type == NodeType::Image
            || !node.style.box_shadow.0.is_empty()
            // A backdrop reads what is under it, beyond any damage.
            || !node.style.backdrop_filter.is_none()
            || self.material_note(&node)
            || !p.colors.is_empty()
            // A reach paints past the box, where damage does not look (LLP 1123 D13, D14)
            || p.claimed();
        let origin = node.style.transform_origin.resolve(w, h);
        let (hit_parent, hit_clip) = walk.hit_space.unwrap_or((ts, clip_rect));
        let mut hit_p = p;
        hit_p.press_translate = [0.; 4];
        let (layer, ts, hit_ts, prev_drag) = self.enter_box_layer(
            walk,
            node.key,
            &p,
            &hit_p,
            (x, y, w, h),
            origin,
            ts,
            hit_parent,
            flat,
        );
        walk.hit_space = (hit_ts != ts || hit_clip != clip_rect).then_some((hit_ts, hit_clip));
        let scrolls = {
            let (ox, oy) = effective_overflow(&node);
            ox != Overflow::Visible || oy != Overflow::Visible
        };
        // A ghost reveals the wrapper's inherited visibility (LLP 1094).
        let visible = paints(walk.scene.kernel, id, walk.reveal);
        let hit_start = walk.boxes.len();
        walk.boxes.push(PaintedBox {
            baseline: None,
            text_origin: (node.node_type == NodeType::Text)
                .then(|| grid::paint_origin((node.frame.x, node.frame.y), offset)),
            rounded_border: None,
            shape_clips: Vec::new(),
            id,
            pointer_hit: node
                .computed_row(exact_kernel::StyleId::PointerEvents, |s| s.pointer_events)
                != exact_kernel::PointerEvents::None
                && visible,
            visible,
            projective: None,
            affine: Some((
                if walk.in_drag_transform { hit_ts } else { ts },
                (x, y, w, h),
            )),
            // A reaching box takes the hits in its reached frame, snapped outward as it is painted; what reads its
            // geometry keeps its laid-out box
            hit: (walk.hit_space.is_some() || p.claimed()).then(|| {
                let reached = p.port_reached(grid::outward(
                    p.reached((x, y, w, h)),
                    p.reach,
                    ts,
                    self.scale,
                ));
                Box::new(presented::HitGeometry {
                    shape_clips: Vec::new(),
                    rect: bbox(hit_ts, reached),
                    clip: hit_clip,
                    affine: Some((hit_ts, reached)),
                    projective: None,
                })
            }),
            unpress: (p.press != 1.).then(|| {
                let rect = (x, y, w, h);
                let mut base = hit_p;
                base.press = 1.;
                base.press_translate = [0.; 4];
                Box::new(
                    space::inverse_affine(hit_p.transform(rect, origin))
                        .map(|inverse| inverse.pre_concat(base.transform(rect, origin)))
                        .unwrap_or_default(),
                )
            }),
            rect: bbox(
                if walk.in_drag_transform { hit_ts } else { ts },
                (x, y, w, h),
            ),
            clip: if walk.in_drag_transform {
                hit_clip
            } else {
                clip_rect
            },
            scroll: scrolls.then(|| walk.scene.scroll.get(&id).copied().unwrap_or((0.0, 0.0))),
            claim: p.scroll.map(Box::new),
        });
        let opacity = if layer.opacity() {
            1.0
        } else {
            p.opacity.clamp(0.0, 1.0)
        };
        // A transparent subtree still records hit geometry.
        let drawn = (opacity <= 0.0).then(|| {
            self.replace_picture_backend(walk.scene.kernel, Box::new(layer::Unpainted::<false>))
        });
        if drawn.is_none() && opacity < 1.0 {
            self.backend.push_opacity(opacity);
        }
        let previous = self.dark;
        self.dark = p.dark.unwrap_or(previous);
        // @ref LLP 1077 D2 — the mask is the border box's gradient's alpha.
        let mask = gradient::Captured::mask(node.style, self.dark).map(|m| m.place(rect));
        if mask.is_some() {
            self.backend.push_mask(&Shape::rect(rect), ts);
        }
        // @ref LLP 1043.000 §3 D7 — polygon demo ink and exclusion share an outline.
        let (sx, sy, sw, sh) = surface;
        let css = shape::shown_clip(walk.scene, &node, sw, sh);
        let clip_ts = ts.pre_translate(sx, sy);
        // A clip that draws no area clips the whole box (CSS Masking 1 §5)
        let hidden = css.draws_nothing();
        let path_clip = !hidden && css.has_path() && self.backend.push_css_clip(&css, clip_ts);
        let pushed_block = walk.fixed.push_block(
            walk.scene.kernel,
            &node,
            ts,
            offset,
            clip_rect,
            walk.hit_space,
        );
        if hidden {
            self.unpainted(walk, &node);
        } else {
            self.without_grid(transformed, |painter| {
                painter.box_content(walk, &node, rect, ts, offset, clip_rect, &p);
            });
        }
        if pushed_block {
            self.flush_fixed(walk);
        }
        shape::clip_hits(
            &mut walk.boxes[hit_start..],
            &css,
            clip_ts,
            hit_ts.pre_translate(sx, sy),
        );
        self.dark = previous;
        if path_clip {
            self.backend.pop_clip();
        }
        if let Some(mask) = &mask {
            self.backend.pop_mask(&Shape::rect(rect), mask, ts);
        }
        match drawn {
            Some(picture) => {
                // Nothing of a transparent subtree shows, though it is hit
                walk.boxes[hit_start..]
                    .iter_mut()
                    .for_each(|b| b.visible = false);
                drop(self.restore_picture_backend(walk.scene.kernel, picture))
            }
            None if opacity < 1.0 => self.backend.pop_opacity(),
            None => {}
        }
        self.layer_close(layer);
        walk.in_drag_transform = prev_drag;
    }

    #[allow(clippy::too_many_arguments)]
    fn content(
        &mut self,
        walk: &mut Walk<'_, '_>,
        node: &NodeRef<'_>,
        rect: Rect4,
        ts: Transform,
        offset: PaintOffset,
        clip_rect: Option<Rect4>,
        shown: &Presented,
    ) {
        let owner = walk.boxes.len() - 1;
        let paints_self = paints(walk.scene.kernel, node.id, walk.reveal);
        // States follow motion (LLP 1061 D7, LLP 1121 D8).
        let mut paint = BoxPaint::capture(node, walk.scene.kernel, self.dark)
            .presented(&shown.colors)
            .states(node, shown, self.dark)
            .grouped(walk, node.id, self.dark);
        if let Some(color) = split::row_background(self.split.as_ref(), node, self.dark) {
            paint.background = color;
        }
        let owner_canvas = self.suppresses_owner_background(walk.scene.kernel, node);
        if self.stage.bare(node) || owner_canvas {
            paint.background = [0; 4];
        }
        self.clipped = Some((node.id, paint.background));
        let mut geometry = paint.geometry(rect);
        // @ref LLP 1063 — a layout transition's size is the surface's alone, as a reach is (LLP 1123 D13).
        let mut surface = match grid::outward(
            shown.reached(shown.surface(rect)),
            shown.reach,
            ts,
            self.scale,
        ) {
            same if same == rect => geometry,
            other => paint.geometry(other),
        };
        self.flight_geometry(node, &mut geometry);
        self.flight_geometry(node, &mut surface);
        // A text node still walks its runs so a visible inline paints.
        if paints_self {
            // A colour-only extension or D3 owner canvas stands in for the band's bleed (LLP 1123 D3, D13)
            surface.bleed = match shown.extension == [0.0; 4] && !owner_canvas {
                true => self.bleed(walk.scene.kernel, node.id, &surface.outer, ts),
                false => [0.0; 4],
            };
            self.row_box_reach(&paint.shadows, surface.outer.rect, geometry.outer.rect, ts);
            paint.paint(self.backend.as_mut(), &surface, ts);
            let kernel = walk.scene.kernel;
            self.extension_strip(
                kernel,
                node,
                shown,
                paint.background,
                surface.outer.rect,
                rect,
                ts,
            );
            self.column_rules(walk.scene.kernel, node, rect, ts);
            self.prose_marker(walk, node, rect, ts);
            let (dark, feedback) = (
                self.dark,
                (self.feedback.0, self.presses(node.id).then_some(node.id)),
            );
            let kernel = walk.scene.kernel;
            neutral::row(
                self.backend.as_mut(),
                kernel,
                node,
                &surface.outer,
                ts,
                dark,
                feedback,
            );
            let focused = walk.scene.focus == Some(node.id);
            self.pressable(node, &surface.outer, focused, ts);
        }
        let outer = geometry.outer;
        let content = geometry.content;
        // Clipped by this box when its overflow is not visible: its children,
        // and a text's own lines (CSS Overflow 3 §3).
        let (ox, oy) = effective_overflow(node);
        // A claimed scroller's scrollport reaches with it; its decoration keeps its box (LLP 1123 D13)
        let port = Shape {
            rect: shown.port_reached(surface.outer.rect),
            ..surface.outer
        };
        let clip = field::overflow_clip(&port, paint.widths, (ox, oy));
        let mut cover = surface.outer;
        match node.node_type {
            NodeType::Video
                if native::is_audio(node)
                    && (!paints_self || content.2 <= 0.0 || content.3 <= 0.0) =>
            {
                self.record_boxless_audio(node);
            }
            NodeType::Text => {
                if let Some(clip) = &clip {
                    self.backend.push_clip(clip, ts);
                }
                let clips = (clip.as_ref().map(|c| c.rect), clip_rect);
                let placement = fragments::TextPlacement {
                    rect,
                    origin: walk.boxes[owner].text_origin.unwrap(),
                    transform: ts,
                };
                let baseline = self.text_node(walk, node, &paint, &geometry, placement, clips);
                walk.boxes[owner].baseline = baseline;
                if clip.is_some() {
                    self.backend.pop_clip();
                }
            }
            NodeType::NativeView if !paints_self => self.held_module(walk.scene.kernel, node),
            // The rest is this element's own paint (its picture, field, or control).
            _ if !paints_self => {}
            // @ref LLP 1056 D7 — a 2D canvas's kept bitmap fills its content box.
            NodeType::Canvas => {
                self.row_refuse();
                let clips = [geometry.content_edge()];
                if self.window_canvas == Some(node.id) {
                    self.backend.split_window_canvas(content, &clips, ts);
                } else if let Some(c) = self.canvases.get(&node.id) {
                    if let Some(rect) = object_fit(
                        (c.pixels.width(), c.pixels.height()),
                        node.style.object_fit,
                        &node.style.object_position,
                        content,
                        &walk.scene.kernel.env_of(node.id),
                    ) {
                        self.backend
                            .canvas_frame(&c.pixels, c.update, rect, &clips, ts);
                    }
                } else {
                    self.native(walk, node, &clips[0], ts);
                }
            }
            NodeType::Image => {
                self.row_image(node.id, walk.scene.images.get(&node.id));
                if node
                    .props
                    .str(exact_kernel::PropId::ImageSource)
                    .is_some_and(crate::image::is_symbol)
                {
                    // Its `color` as presented, through a transition or a press (LLP 1081
                    // stage 2), unless the platform's sheet tinted it: a grouped row's leading
                    // symbol and its chevron, as UIKit tints a list cell's image.
                    let sheet = node.style.mask.has(StyleId::TintColor)
                        && !node.style.written.has(StyleId::TintColor);
                    let ink = if sheet {
                        image_tint(node, shown, self.dark)
                    } else {
                        presented_color(walk, node, self.dark)
                    };
                    self.symbol(
                        node,
                        geometry.content_edge(),
                        ink,
                        ts,
                        &walk.scene.kernel.env_of(node.id),
                    );
                } else {
                    let edge = geometry.content_edge();
                    self.row_slot(node.id, content, edge, ts);
                    self.backend.slot_begin(node.id);
                    self.picture(walk, node, content, edge, ts);
                    self.backend.slot_end();
                }
            }
            // Its container, then its text and caret, or the shell's own
            // field in their place (`field.rs`).
            NodeType::TextInput => {
                self.text_input(walk, node, rect, surface.outer.rect, content, &outer, ts)
            }
            NodeType::Svg => self.svg(walk, node, paint.content_shape(&geometry), ts),
            // @ref LLP 1042.001 D5 — the poster under the picture, until
            // its source's first frame.
            NodeType::Video => {
                let edge = geometry.content_edge();
                if !self.media.framed.contains(&node.key) {
                    self.picture(walk, node, content, edge, ts);
                }
                self.native(walk, node, &edge, ts)
            }
            NodeType::WebView | NodeType::NativeView => {
                self.native(walk, node, &geometry.content_edge(), ts)
            }
            NodeType::Control if node.props.str(PropId::Type) == Some("select") => {
                let label =
                    control::select_label(walk.scene.kernel, node, walk.scene.chosen.get(&node.id));
                let focused = walk.scene.focus == Some(node.id);
                let label = label.as_deref().unwrap_or("");
                cover = self
                    .field_control(walk, node, content, &outer, focused, ts, label, true)
                    .unwrap_or(cover);
            }
            // @ref LLP 1069.001 D7 — a date control is a field showing its
            // value (`control::date_text`); `type` sets it.
            NodeType::Control
                if matches!(
                    node.props.str(PropId::Type),
                    Some("date" | "time" | "datetime-local")
                ) =>
            {
                let chosen = walk.scene.chosen.get(&node.id);
                let shown = control::date_text(node, chosen, self.dates.as_ref());
                let focused = walk.scene.focus == Some(node.id);
                cover = self
                    .field_control(walk, node, content, &outer, focused, ts, &shown, false)
                    .unwrap_or(cover);
            }
            NodeType::Control if node.props.str(PropId::Type) == Some("range") => {
                self.range_control(node, content, ts, walk.scene.chosen.get(&node.id))
            }
            NodeType::Control if node.props.str(PropId::Type) == Some("progress") => {
                if node.props.get(PropId::Value).is_some() {
                    control::progress_bar(self.backend.as_mut(), node, content, ts, self.dark)
                } else {
                    control::progress(self.backend.as_mut(), node, content, ts, self.dark)
                }
            }
            NodeType::Control if node.props.str(PropId::Type) == Some("button") => {
                let face = walk.scene.kernel.press_face(node.id).unwrap_or_default();
                let rows = walk
                    .scene
                    .kernel
                    .button_face_style(node.id)
                    .expect("button");
                cover = self.button_control(node, surface.outer.rect, ts, &face, &rows, walk);
            }
            NodeType::Control
                if look::neutral() && node.props.str(PropId::Type) == Some("file") =>
            {
                self.file_control(node, content, ts);
            }
            NodeType::Control => self.mark_control(walk, node, content, ts),
            _ => {}
        }
        if walk.scrollbar_cover {
            walk.boxes[owner].rounded_border = cover.rounded_outline();
        }
        // Children, moved by this box's scroll offset when it scrolls.
        if let Some((hit_ts, hit_clip)) = walk.hit_space.as_mut() {
            if let Some(clip) = &clip {
                let own = bbox(*hit_ts, clip.rect);
                *hit_clip = Some(hit_clip.map_or(own, |c| intersect(c, own)));
            }
        }
        let clips = clip.is_some();
        let mut child_rect = clip_rect;
        if let Some(clip) = &clip {
            self.backend.push_clip(clip, ts);
            let own = bbox(ts, clip.rect);
            child_rect = Some(match clip_rect {
                Some(c) => intersect(c, own),
                None => own,
            });
        }
        // `clip` clips without being a scroll container (CSS Overflow 3 §3).
        let scrolls = !matches!(ox, Overflow::Visible | Overflow::Clip)
            || !matches!(oy, Overflow::Visible | Overflow::Clip);
        let child_offset = if scrolls {
            let grid = self.grid();
            walk.scroll_grids.push((node.id, grid));
            let scroll = walk.scene.scroll.get(&node.id).copied().unwrap_or_default();
            let (sx, sy) = grid::scroll_offset(scroll, grid);
            (offset.0 + sx, offset.1 + sy)
        } else {
            offset
        };
        if paints_self {
            self.alert_title(walk, node, ts, child_offset);
        }
        let pushed_cb =
            walk.fixed
                .enter_children(node, clips, ts, child_offset, child_rect, walk.hit_space);
        let child_start = walk.boxes.len();
        self.children(walk, node, ts, child_offset, child_rect);
        if pushed_cb {
            self.flush_fixed(walk);
        }
        if clips {
            walk.fixed.pop_clip();
        }
        if scrolls {
            walk.scroll_grids.pop();
        }
        if let Some(clip) = &clip {
            let hit_ts = walk.hit_space.map_or(ts, |(ts, _)| ts);
            shape::overflow_hits(&mut walk.boxes[child_start..], clip, ts, hit_ts);
        }
        if clips {
            self.backend.pop_clip();
        }
        if paints_self {
            self.node_ring(walk, node, &outer, ts);
        }
        // @ref LLP 1075.003.000.001 §2.2.1 — a hatch's overlay: over the
        // node's own paint and its descendants, clipped to its border box.
        if let Some(pixels) = self.overlays.get(&node.id).cloned() {
            self.row_refuse();
            self.damage.unsupported = true;
            let clips = [Shape::rect(rect), surface.outer];
            self.backend.canvas(&pixels, rect, &clips, ts);
        }
        self.hosted_view(node, rect, ts);
        self.paint_scrollbars(walk, node, owner, (ox, oy));
    }
}

/// CSS object-fit and object-position in the content box (LLP 1011 §4).
pub fn object_fit(
    natural: (u32, u32),
    fit: ObjectFit,
    position: &exact_kernel::object::Position,
    content: Rect4,
    env: &exact_kernel::Env,
) -> Option<Rect4> {
    exact_kernel::object::placed(
        (natural.0 as f32, natural.1 as f32),
        fit,
        position,
        content,
        env,
    )
}

/// Paragraph style and CSS white-space handling for a text node. A caller that
/// replaces its runs must repeat [`Spec::collapse_white_space`].
pub fn text_spec(s: &StyleProps, text: &str) -> Spec {
    Spec {
        strut: Run::from_style("", exact_kernel::TextStyle::from_style(s)),
        runs: vec![Run::from_style(
            text,
            exact_kernel::TextStyle::from_style(s),
        )],
        align: s.text_align.physical(s.direction),
        line_clamp: s.line_clamp,
        overflow_wrap: s.overflow_wrap,
        white_space: s.white_space,
        text_wrap_style: s.text_wrap_style,
        direction: s.direction,
        text_indent: s.text_indent,
        text_box_trim: s.text_box_trim,
        text_box_edge: s.text_box_edge,
    }
    .collapse_white_space()
}

pub use field::effective_overflow;

/// A scroll container's content extent: the kernel's scrollable overflow,
/// floored with its children's extent plus the end padding (Taffy's block
/// containers do not always count it), never less than the box itself. A
/// child in a block of its own (a popover's, the viewport) is elsewhere.
pub fn content_size(node: &NodeRef<'_>, kernel: &Kernel) -> (f32, f32) {
    space::content_size_with(
        node,
        kernel,
        &|id| {
            kernel
                .node(id)
                .map_or(Presented::IDENTITY, |n| Presented::from_style(n.style))
        },
        &Default::default(),
    )
}

/// The painting scope for `node` (`roles::authored_accent`): the roles drawn
/// in the accent read the nearest `accent-color` it or an ancestor authored,
/// as Apple's tint and the web's `var(--exact-accent, AccentColor)` do.
pub(crate) fn accent_scope(node: &NodeRef<'_>) -> exact_kernel::style::roles::AccentScope {
    exact_kernel::style::roles::authored_accent(accent_of(node))
}

/// The nearest `accent-color` `node` or an ancestor authored.
pub(crate) fn accent_of(node: &NodeRef<'_>) -> Option<exact_kernel::ColorValue> {
    node.computed_row(StyleId::AccentColor, |s| s.accent_color)
}

/// A kernel color's channels.
pub fn rgba(c: exact_kernel::Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), c.a()]
}

/// The bounding box of a rectangle under a transform.
pub fn bbox(ts: Transform, r: Rect4) -> Rect4 {
    space::bbox(ts, r)
}
pub(crate) use space::intersect;

#[cfg(test)]
mod inline_image_tests;
#[cfg(test)]
mod paragraph_tests;
