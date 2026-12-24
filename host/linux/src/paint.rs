//! The scene painted into a frame (LLP 1231 D3). One walk over the applied snapshot and
//! its companion: it holds no tree of its own and asks the engine nothing (P12).
//!
//! What an author wrote is painted as written. What a control leaves unsaid is drawn
//! plainly, as a small display's own interface draws it: black ink on a white ground, a
//! one pixel frame, and the control the keys are on shown with ink and ground swapped.

use crate::font;
use crate::frame::{faded, inner, pixel, Clip, Frame, Picture, Radii, Rect, SQUARE};
use crate::navigation::Navigation;
use exact_core_engine::{TerminalCompanion, TerminalNodeMeta};
use exact_scene::scroll_rows::ScrollRows;
use exact_scene::text::{
    line_offer,
    WhiteSpace::{Nowrap, Pre},
};
use exact_scene::{flag, state, Authored, ClipRect, Font, Heading, Kind, Paint, PaintOrder};
use exact_scene::{Snapshot, Text, TextColour, TextStyle};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[cfg(feature = "artwork")]
mod artwork;
#[cfg(feature = "dialogs")]
mod card;
mod extent;
#[cfg(feature = "native-fields")]
mod fields;
mod inline;
mod native;
mod palette;
pub use inline::{fill_inline, Run};
pub use palette::{Contrast, Palette, Tone};
mod offsets;
#[cfg(feature = "slider")]
mod slider;
#[cfg(feature = "toggles")]
mod toggles;
#[cfg(feature = "native-fields")]
pub use fields::{bullets, field_content};
#[cfg(feature = "glass")]
pub use native::Glass;
#[cfg(feature = "desktop")]
pub(crate) use native::Scoped;
pub use native::{Label, Native};
pub use offsets::Effects;
#[cfg(feature = "slider")]
pub(crate) use slider::slider_track;

/// The display's ground and ink, and the pair a disabled control is drawn in.
pub const GROUND: u32 = 0xffff_ffff;
pub const INK: u32 = 0x0000_00ff;
pub const DISABLED_GROUND: u32 = 0xcccc_ccff;
pub const DISABLED_INK: u32 = 0x9999_99ff;
/// The wash an open dialog puts over what is behind it.
pub const SCRIM: u32 = if cfg!(feature = "dialogs") {
    0x0000_004d
} else {
    0xffff_ffbf
};
/// The corner a control's own frame is drawn with, and the gap inside a field's frame.
const CONTROL_RADII: Radii = [(3, 3); 4];
const FIELD_PAD: i32 = 3;

/// A node that a key can reach, where the frame shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    pub node: u32,
    /// Its whole box at the scroll offsets painted, which may reach outside `clip`.
    pub rect: Rect,
    /// What its clipping ancestors let through.
    pub clip: Rect,
    /// Pointer input skips this control even when the keyboard can reach it.
    pub pointer_ignored: bool,
}

impl Control {
    /// Whether pointer input at a point of the frame reaches this control.
    pub fn covers(&self, x: i32, y: i32) -> bool {
        !self.pointer_ignored && self.rect.intersect(self.clip).contains(x, y)
    }
}

/// A scrolling box: its port on the display, and its content's size and painted offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroller {
    pub node: u32,
    pub port: Rect,
    pub content: f32,
    pub offset: f32,
    /// The width of the content and the offset across it.
    #[cfg(feature = "pointing")]
    pub width: f32,
    #[cfg(feature = "pointing")]
    pub across: f32,
}

pub(crate) fn scroll_limit(scene: &Snapshot, owner: &exact_scene::Node) -> f32 {
    scene
        .row::<exact_scene::ScrollExtent>(owner.node)
        .map_or(0., |(extent, _)| (extent.height - owner.height).max(0.))
}

#[cfg(feature = "pointing")]
pub(crate) fn scroll_width(scene: &Snapshot, owner: &exact_scene::Node) -> f32 {
    scene
        .row::<exact_scene::ScrollExtent>(owner.node)
        .map_or(0., |(extent, _)| (extent.width - owner.width).max(0.))
}

/// One painted frame, with what input is aimed at while it is shown.
#[derive(Clone, Debug)]
pub struct Painted {
    pub frame: Frame,
    /// Every pressable, editable or focusable node shown that is not inert, enabled or
    /// not, in paint order: a later one is above an earlier one.
    pub controls: Vec<Control>,
    pub scrollers: Vec<Scroller>,
    /// Nodes that listen for the pointer passing over them, in paint order.
    #[cfg(feature = "pointing")]
    pub hovers: Vec<Control>,
    /// Each element painted, when the view asks for them.
    #[cfg(feature = "places")]
    pub places: Vec<Control>,
    /// What the frame draws over the focused field.
    #[cfg(feature = "native-fields")]
    pub covers: Option<fields::Covers>,
    /// The surface of the topmost dialog.
    #[cfg(feature = "dialogs")]
    pub card: Option<Rect>,
    /// How many scene nodes the walk painted or passed through.
    pub visited: usize,
    rows: Option<Arc<RowRun>>,
}

/// Shared by the frames of one scroll.
#[derive(Debug)]
struct RowRun {
    revision: u64,
    palette: Palette,
    bitmap: bool,
    rows: ScrollRows,
    /// The control list of an earlier frame, kept for its allocation.
    spare: Mutex<Vec<Control>>,
}

impl Painted {
    /// This frame's input rows were verified to contain no editors.
    pub fn has_only_readonly_rows(&self) -> bool {
        self.rows.is_some()
    }

    /// Keep the allocation of an earlier frame's control list.
    pub(crate) fn recycle(&self, old: &mut Option<Painted>) {
        if let (Some(run), Some(old)) = (&self.rows, old) {
            if old.controls.capacity() <= 2 * self.controls.len() {
                old.controls.clear();
                *run.spare.lock().unwrap() = std::mem::take(&mut old.controls);
            }
        }
    }
}

pub(crate) fn paint_static<const HARDWARE: bool>(
    view: &View<'_>,
    sampling: crate::frame::Sampling,
    navigation: &Navigation,
    palette: Palette,
    pixels: Vec<u32>,
    quads: Option<&mut Vec<Quad>>,
    previous: Option<&Painted>,
) -> Painted {
    let bitmap = quads.is_none();
    let eligible = (HARDWARE || bitmap)
        && view.pictures.is_empty()
        && view.menus.is_none_or(|m| m.stack.is_empty())
        && view.focus.is_none()
        && view.caret.is_none()
        && view.companion.open_modals.is_empty()
        && view.snapshot.roots().len() == 1;
    let reuse = previous.filter(|old| {
        eligible
            && old.rows.as_ref().is_some_and(|run| {
                run.revision == view.companion.revision
                    && run.palette == palette
                    && run.bitmap == bitmap
            })
            && (old.frame.width, old.frame.height) == view.size
            && old.scrollers.len() == 1
    });
    let mut painted = paint_with::<HARDWARE>(
        view,
        sampling,
        navigation,
        palette,
        None,
        pixels,
        &mut |_, _, _| false,
        quads,
        &|_| Effect::default(),
        reuse,
        None,
    );
    if eligible && painted.rows.is_none() && painted.scrollers.len() == 1 {
        let port = painted.scrollers[0].node;
        let bounds = |n: &exact_scene::Node, _| extent::bounds(view, n);
        painted.rows = ScrollRows::read(view.snapshot, port, bounds).map(|rows| {
            Arc::new(RowRun {
                revision: view.companion.revision,
                palette,
                bitmap,
                rows,
                spare: Mutex::default(),
            })
        });
    }
    painted
}

/// What a frame is painted from: one applied revision and the host's presentation state.
pub struct View<'a> {
    pub snapshot: &'a Snapshot,
    pub companion: &'a TerminalCompanion,
    pub menus: Option<&'a exact_core_engine::terminal_menus::Menus>,
    /// Each scroller's offset down its content, in pixels.
    pub scroll: &'a HashMap<u32, f32>,
    /// Each scroller's offset across its content.
    #[cfg(feature = "pointing")]
    pub across: Option<&'a HashMap<u32, f32>>,
    /// The control the keys are on, where that is shown.
    pub focus: Option<u32>,
    /// The field that takes each key as it is typed: its caret is drawn.
    pub caret: Option<u32>,
    /// A field's text as last typed, until the engine publishes it.
    pub typed: &'a HashMap<u32, String>,
    /// The captured slider and pointer fraction before release.
    #[cfg(feature = "slider")]
    pub slider: Option<(u32, f32)>,
    /// The picture the app last gave for each image source.
    pub pictures: &'a HashMap<String, Picture>,
    #[cfg(feature = "artwork")]
    pub artwork: Option<&'a crate::host::artwork::Artwork>,
    /// The box that holds the topmost alert's buttons.
    #[cfg(feature = "dialogs")]
    pub actions: Option<u32>,
    #[cfg(feature = "places")]
    pub places: bool,
    pub size: (u32, u32),
}

/// What a subtree inherits from above it.
#[derive(Clone, Copy)]
struct Inherited {
    sampling: crate::frame::Sampling,
    palette: Palette,
    surface: Option<Surface>,
    moving: bool,
    origin: (f32, f32),
    /// The top of the nearest scroll port, and the bottom of the parent box.
    #[cfg(feature = "pointing")]
    edges: (Option<f32>, f32),
    clip: Clip,
    ink: Option<u32>,
    alpha: u32,
}

pub fn paint(view: &View<'_>) -> Painted {
    paint_surface(view, None, &mut |_, _, _| false)
}

/// Presentation choices for one applied revision.
#[derive(Clone, Copy, Default)]
pub struct Surface {
    /// A visible box that clears its clipped bounds before its children and
    /// later siblings paint. Resolve the node in the current snapshot.
    pub backdrop: Option<u32>,
    /// Select the dark values of authored colours and neutral roles.
    pub dark: bool,
}

/// Paint the current view into a CPU frame with the platform's label painter.
pub fn paint_native(view: &View<'_>, surface: Surface, native: &mut impl Native) -> Painted {
    paint_surface(view, Some(surface), native)
}

fn paint_surface(view: &View<'_>, surface: Option<Surface>, native: &mut impl Native) -> Painted {
    let palette = Palette {
        dark: surface.is_some_and(|s| s.dark),
        ..Palette::default()
    };
    paint_with::<false>(
        view,
        #[cfg(feature = "smooth-view-pictures")]
        crate::frame::Sampling::Smooth,
        #[cfg(not(feature = "smooth-view-pictures"))]
        Default::default(),
        &Navigation::read(view.snapshot, view.companion, palette),
        palette,
        None,
        Vec::new(),
        native,
        None,
        &|_| Effect::default(),
        None,
        surface,
    )
}

/// The whole pixels in which layout measured the lines of a label `width` pixels wide. Its
/// snapped edges can be a pixel nearer or farther apart, depending on where the label starts.
fn content_width(width: f32, [_, right, _, left]: [f32; 4]) -> u32 {
    let units = (width - left - right) * 64.;
    font::pixels(line_offer(units.round() as i32) as f32 / 64.)
}

const MAX_QUADS: usize = 65536;
const MAX_EDGE: i32 = 16384;

/// A fill or one cell of the bitmap strike. Clipping preserves the original origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quad {
    pub rect: Rect,
    pub clip: Rect,
    pub radius: u16,
    pub glyph: Option<u8>,
    pub rgba: u32,
}

impl Quad {
    pub fn rasterize(&self, frame: &mut Frame) {
        self.replay::<true>(frame)
    }

    fn replay<const HARDWARE: bool>(&self, frame: &mut Frame) {
        let clip = Clip::to(self.clip);
        if let Some(index) = self.glyph.filter(|_| HARDWARE) {
            let ch = char::from_u32(font::FIRST + u32::from(index)).unwrap();
            frame.text(
                ch.encode_utf8(&mut [0; 4]),
                self.rect.x,
                self.rect.y,
                self.rect.w as u32 / u16::BITS,
                clip,
                self.rgba,
            );
        } else {
            let r = i32::from(self.radius);
            frame.fill(self.rect, [(r, r); 4], clip, self.rgba);
        }
    }
}

/// One word stands for the whole surface until something draws on part of it, so an
/// opaque root background replaces the ground instead of covering it.
fn ground(frame: &mut Frame, color: u32) {
    frame.pixels.clear();
    frame.pixels.reserve((frame.width * frame.height) as usize);
    frame.pixels.push(crate::frame::opaque(color));
}

/// On the first unsupported operation, finish the prefix on the CPU and
/// keep the remainder of this walk there. No second traversal or reordering.
pub fn finish<const HARDWARE: bool>(
    frame: &mut Frame,
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
) {
    if !native.pending() {
        flush::<HARDWARE>(frame, batch);
    } else if let Some(quads) = batch.take() {
        ground(frame, GROUND);
        native.replay(frame, quads);
        quads.clear();
    }
}

/// Drop the quads under the last opaque one that covers the whole frame.
/// Say whether there is such a quad, which is then the first.
pub(crate) fn uncover(frame: &Frame, quads: &mut Vec<Quad>) -> bool {
    let last = quads.iter().rposition(|q| {
        q.radius == 0 && q.glyph.is_none() && q.clip == frame.bounds() && q.rgba & 255 == 255
    });
    quads.drain(..last.unwrap_or(0));
    last.is_some()
}

fn flush<const HARDWARE: bool>(frame: &mut Frame, batch: &mut Option<&mut Vec<Quad>>) {
    if let Some(quads) = batch.take() {
        uncover(frame, quads);
        ground(frame, GROUND);
        for quad in quads.drain(..) {
            quad.replay::<HARDWARE>(frame);
        }
    }
}

/// Presentation changes for one node in the current snapshot.
/// Translation carries descendants. Background replaces an existing fill only.
#[derive(Clone, Copy, Debug, Default)]
pub struct Effect {
    pub dx: i16,
    pub dy: i16,
    /// Red in the high byte and alpha in the low byte.
    pub background: Option<u32>,
}

pub(crate) fn paint_with<const HARDWARE: bool>(
    view: &View<'_>,
    sampling: crate::frame::Sampling,
    navigation: &Navigation,
    palette: Palette,
    mut base: Option<Frame>,
    pixels: Vec<u32>,
    native: &mut impl Native,
    mut batch: Option<&mut Vec<Quad>>,
    effect: &impl Fn(u32) -> Effect,
    previous: Option<&Painted>,
    presentation: Option<Surface>,
) -> Painted {
    let bounds = Rect::new(0, 0, view.size.0 as i32, view.size.1 as i32);
    let surface = native.grid().rect(bounds);
    let mut frame = Frame {
        width: surface.w as u32,
        height: surface.h as u32,
        pixels,
    };
    let full = base.is_none();
    if let Some(quads) = &mut batch {
        quads.clear();
        // A fallback to pixels replays this ground before the other fills.
        if palette.dark || palette.contrast().is_some() {
            quads.push(Quad {
                rect: surface,
                clip: surface,
                radius: 0,
                glyph: None,
                rgba: palette.canvas(),
            });
        }
    } else if let Some(base) = base.take() {
        frame = base;
    } else {
        ground(&mut frame, palette.canvas());
    }
    let spare = previous.and_then(|old| old.rows.as_ref());
    let controls = spare.map(|run| std::mem::take(&mut *run.spare.lock().unwrap()));
    let mut out = Painted {
        frame,
        controls: controls.unwrap_or_default(),
        scrollers: Vec::new(),
        #[cfg(feature = "pointing")]
        hovers: Vec::new(),
        #[cfg(feature = "places")]
        places: Vec::new(),
        #[cfg(feature = "native-fields")]
        covers: None,
        #[cfg(feature = "dialogs")]
        card: None,
        visited: 0,
        rows: None,
    };
    let whole = Inherited {
        sampling,
        palette,
        surface: presentation,
        moving: native.composes(),
        origin: (0.0, 0.0),
        #[cfg(feature = "pointing")]
        edges: (None, 0.0),
        clip: Clip::to(bounds),
        ink: None,
        alpha: 255,
    };
    // Paint order often matches the side table. Leave a mismatched row
    // for a later node and use the ordinary lookup for the current node.
    let scene = view.snapshot;
    let mut fills = scene.rows::<Paint>().iter().peekable();
    let sample = &mut |id| {
        let paint = fills
            .next_if(|(&key, _)| key == u64::from(id))
            .map(|(_, row)| row)
            .or_else(|| scene.row::<Paint>(id));
        (effect(id), paint.map(|r| &r.0))
    };
    for &root in scene.roots() {
        node::<HARDWARE>(
            view, &mut out, root, whole, false, navigation, native, &mut batch, sample, previous,
        );
    }
    let dialogs = open_dialogs(view.companion).map(|id| (id, None));
    let stack = view.menus.map_or(&[][..], |m| &m.stack);
    let menus = stack.iter().map(|m| (m.root.node, Some(m)));
    for (id, menu) in dialogs.chain(menus) {
        let Some(item) = scene.item(id) else {
            if menu.is_some() {
                break;
            }
            continue;
        };
        let record = item.node;
        let (x, y) = if let Some(menu) = menu {
            let opener = menu.opener.node;
            let r = match out.controls.iter().find(|c| c.node == opener) {
                Some(anchor) => anchor.rect,
                // A menu lifted above a folded pane keeps its projected anchor.
                None if scene.parent(id).is_none() && scene.navigation_covered(opener) => {
                    let Some((x, y, w, h)) = scene.window_frame(opener) else {
                        break;
                    };
                    Rect::snap(x, y, w, h)
                }
                None => break,
            };
            let size = [record.width.round() as i32, record.height.round() as i32];
            let (x, y) = menu.place([r.x, r.y, r.w, r.h], size, view.size);
            (x as f32, y as f32)
        } else {
            // An open dialog takes input, dims the frame and centres its box.
            out.controls.clear();
            out.scrollers.clear();
            #[cfg(feature = "pointing")]
            out.hovers.clear();
            #[cfg(feature = "places")]
            out.places.clear();
            finish::<HARDWARE>(&mut out.frame, &mut batch, native);
            out.frame.fill(surface, SQUARE, Clip::to(surface), SCRIM);
            #[cfg(feature = "dialogs")]
            {
                let own = palette.at(scene, view.companion, Some(id));
                let parts =
                    card::draw::<HARDWARE>(view, &mut out, &record, own, &mut batch, native);
                for (id, (x, y)) in parts {
                    let at = scene.item(id).map_or((0., 0.), |i| (i.node.x, i.node.y));
                    let from = Inherited {
                        palette: palette.at(scene, view.companion, scene.parent(id)),
                        origin: (x - at.0, y - at.1),
                        ..whole
                    };
                    node::<HARDWARE>(
                        view, &mut out, id, from, true, navigation, native, &mut batch, sample,
                        None,
                    );
                }
                continue;
            }
            #[cfg(not(feature = "dialogs"))]
            {
                let centre =
                    |side: u32, length: f32| ((side as f32 - length) / 2.0).max(0.0).round();
                (
                    centre(view.size.0, record.width),
                    centre(view.size.1, record.height),
                )
            }
        };
        let from = Inherited {
            palette: palette.at(scene, view.companion, scene.parent(id)),
            origin: (x - record.x, y - record.y),
            ..whole
        };
        node::<HARDWARE>(
            view, &mut out, id, from, true, navigation, native, &mut batch, sample, None,
        );
    }
    if let Some(quads) = batch {
        if HARDWARE && (!quads.is_empty() || native.pending()) {
            // The device clears its own target. A previous CPU frame can retire.
            out.frame.pixels = Vec::new();
        } else if let Some(base) = base.take() {
            out.frame = base;
        } else {
            ground(&mut out.frame, palette.canvas());
        }
    }
    if full && !out.frame.pixels.is_empty() {
        out.frame.materialize();
    }
    out
}

/// The open dialogs' nodes, in the order they were opened.
pub(crate) fn open_dialogs(companion: &TerminalCompanion) -> impl Iterator<Item = u32> + '_ {
    companion.open_modals.iter().filter_map(|id| {
        companion
            .nodes
            .iter()
            .find_map(|(&node, m)| (m.id.as_ref() == Some(id)).then_some(node))
    })
}

fn opacity(parent: u32, meta: Option<&TerminalNodeMeta>) -> u32 {
    (parent as f32 * meta.map_or(1.0, |m| m.opacity.clamp(0.0, 1.0))).round() as u32
}

#[allow(clippy::too_many_arguments)]
fn node<'scene, const HARDWARE: bool>(
    view: &View<'scene>,
    out: &mut Painted,
    id: u32,
    from: Inherited,
    top_root: bool,
    navigation: &Navigation,
    native: &mut impl Native,
    batch: &mut Option<&mut Vec<Quad>>,
    sample: &mut impl FnMut(u32) -> (Effect, Option<&'scene Paint>),
    previous: Option<&Painted>,
) {
    let snapshot = view.snapshot;
    let Some(item) = snapshot.item(id) else {
        return;
    };
    let meta = view.companion.node(id);
    let menu = meta.is_some_and(|m| m.popover.is_some()) && view.companion.menu_root(id);
    let dialog = meta.is_some_and(|m| m.semantic_tag.as_deref() == Some("dialog"));
    if navigation.covered(snapshot, id) || (!top_root && (dialog || menu)) {
        return;
    }
    out.visited += 1;
    let record = item.node;
    let (change, fill) = sample(id);
    let (x, y) = (
        from.origin.0 + record.x + f32::from(change.dx),
        from.origin.1 + record.y + f32::from(change.dy),
    );
    let (w, h) = (record.width, record.height);
    // A sticky box rests at the top of its port while its parent is still there.
    #[cfg(feature = "pointing")]
    let y = match from.edges {
        (Some(top), bottom) if meta.is_some_and(|m| m.sticky) => top.min(bottom - h).max(y),
        _ => y,
    };
    let rect = Rect::snap(x, y, w, h);
    let alpha = opacity(from.alpha, meta);
    let kind = Kind::of(record.kind).unwrap_or(Kind::Box);
    let flags = record.flags;
    let palette = from.palette.enter(view.companion, id);
    let ink = || palette.text_ink(snapshot, id).or(from.ink);
    let label_ink = || ink().unwrap_or_else(|| palette.canvas_text());
    let delegated = native.delegate_scoped(id, kind, rect, palette);
    let grid = native.grid();
    // GTK composes the controls over a canvas and moves a gesture subtree.
    // Baking the same backgrounds underneath would double their opacity.
    let moving = from.moving
        || (delegated
            && (menu
                || matches!(kind, Kind::Canvas | Kind::Pressable)
                || meta.is_some_and(|m| m.has_gesture || m.height_owner)));
    // The corners of the node's own shape, and its padding edge if it has a border.
    let (mut radii, mut widths) = (SQUARE, [0; 4]);
    #[cfg(feature = "glass")]
    if let Some((material, glass)) = meta
        .filter(|m| {
            from.surface.is_some()
                && !HARDWARE
                && !moving
                && !delegated
                && alpha == 255
                && m.background_material.as_deref() == Some("glass")
                && !navigation.transparent(id)
        })
        .and_then(|m| native.glass().map(|glass| (m, glass)))
    {
        // A material with no colour, border or corners has no paint row.
        let area = grid.rect(rect);
        let corners = grid.radii(fill.map_or(SQUARE, corners));
        let clip = grid.clip(from.clip);
        if matches!(glass, Glass::Canvas) || !out.frame.glass((area, corners), clip, grid) {
            out.frame.fill(area, corners, clip, palette.canvas());
        }
        if let Some(tint) = material.glass_tint {
            out.frame.fill(area, corners, clip, palette.pick(tint));
        }
    }
    if let Some(p) = fill.filter(|_| !moving && !navigation.transparent(id)) {
        let mut paint = palette.resolve(snapshot, id, *p);
        radii = corners(&paint);
        if let Some(background) = change.background {
            paint.background_light = background;
        }
        widths = boxed::<HARDWARE>(
            &mut out.frame,
            &paint,
            (rect, radii),
            from.clip,
            alpha,
            batch,
            native,
        );
    }
    if from.surface.is_some_and(|s| s.backdrop == Some(id))
        && kind == Kind::Box
        && !delegated
        && alpha != 0
    {
        out.frame
            .clear(grid.rect(rect), grid.radii(radii), grid.clip(from.clip));
    }
    let source = meta.and_then(|m| m.image_source.as_deref());
    if let Some(picture) = source.and_then(|key| view.pictures.get(key).filter(|_| alpha != 0)) {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        // Fit in layout units. Clip to the same physical edges that the border uses.
        let outer = (grid.rect(rect), grid.radii(radii));
        let mask: &[_] = if widths == [0; 4] {
            &[outer]
        } else {
            &[outer, inner(outer.0, outer.1, grid.widths(rect, widths))]
        };
        let rect = rect.inset(widths);
        let fit = meta.map_or(0, |m| m.object_fit);
        let (iw, ih) = (picture.width.into(), picture.height.into());
        let [x, y, w, h] = crate::frame::image_box(fit, rect.w, rect.h, iw, ih).map(|n| n as f32);
        let dest = grid.rect(Rect::snap(rect.x as f32 + x, rect.y as f32 + y, w, h));
        let clip = grid.clip(from.clip);
        out.frame
            .blit(picture, dest, mask, clip, alpha, from.sampling);
    }
    #[cfg(feature = "artwork")]
    if alpha != 0 && (source.is_some() || kind == Kind::Svg) {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        let (inside, at) = (rect.inset(widths), (grid, from.clip));
        artwork::draw(
            view,
            &mut out.frame,
            id,
            inside,
            at,
            alpha,
            (palette, label_ink()),
        );
    }
    #[cfg(feature = "native-fields")]
    if let Some(covers) = out.covers.as_mut().filter(|_| alpha != 0) {
        let drawn =
            source.is_some() || kind.drawn_by_role() || matches!(kind, Kind::Text | Kind::Svg);
        if drawn || fill.is_some_and(fields::shows) {
            covers.add(rect.intersect(from.clip.rect));
        }
    }
    if !HARDWARE && (kind.drawn_by_role() || kind == Kind::Text) {
        finish::<HARDWARE>(&mut out.frame, batch, native);
    }
    let content_clip = |radii| {
        let (clip, _) = snapshot.row::<ClipRect>(id)?;
        let port = Rect::snap(x + clip.x, y + clip.y, clip.width, clip.height);
        let mut clip = from.clip.within(port);
        let padding = inner(rect, radii, widths);
        if padding.1 != SQUARE {
            clip.round = Some(padding);
        }
        Some(clip)
    };
    #[cfg(feature = "slider")]
    let delegated = if kind == Kind::Range && !delegated {
        let look = (palette, alpha, flags);
        slider::draw::<HARDWARE>(
            view,
            &mut out.frame,
            id,
            rect,
            from.clip,
            look,
            batch,
            native,
        );
        true
    } else {
        delegated
    };
    #[cfg(feature = "toggles")]
    let delegated = if matches!(kind, Kind::Checkbox | Kind::Switch) && !delegated {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        let authored = snapshot.row::<Authored>(id);
        let on = authored.is_some_and(|(row, _)| row.state & state::CHECKED != 0);
        let shape = (kind == Kind::Switch, on, flags & flag::DISABLED != 0);
        toggles::draw(&mut out.frame, grid, rect, from.clip, shape, palette, alpha);
        true
    } else if kind == Kind::Select && !delegated {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        let look = (flags & flag::DISABLED != 0, palette, alpha);
        toggles::select(view, &mut out.frame, id, rect, from.clip, look, native);
        true
    } else if kind == Kind::Progress && !delegated {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        let row = snapshot.row::<Authored>(id).map(|(row, _)| *row);
        let row = row.filter(|row| row.state & state::VALUED != 0);
        let done = row.map(|row| row.value.min(1_000_000) as f32 / 1_000_000.);
        toggles::progress(&mut out.frame, grid, rect, from.clip, done, palette, alpha);
        true
    } else {
        delegated
    };
    // A drawing holds its parts. They are not boxes of the scene.
    let mut composed = cfg!(feature = "artwork") && kind == Kind::Svg;
    #[cfg(feature = "native-fields")]
    let covered = kind == Kind::Field && !delegated;
    #[cfg(not(feature = "native-fields"))]
    let covered = false;
    if covered {
        #[cfg(feature = "native-fields")]
        {
            let ink = (palette, label_ink());
            let face = fields::field::<HARDWARE>(
                view, out, id, rect, from.clip, alpha, flags, ink, batch, native,
            );
            if flags & flag::FIELDBARE == 0 {
                radii = face;
            }
        }
    } else if kind.drawn_by_role() && !delegated {
        let idle = kind == Kind::Field && view.focus != Some(id) && view.caret != Some(id);
        let field = (idle && from.surface.is_some()).then(|| (palette, label_ink()));
        radii = face::<HARDWARE>(
            view, out, id, kind, rect, from.clip, alpha, flags, field, palette, batch, native,
        );
    } else if kind == Kind::Text && !delegated {
        let shapes = native.shapes();
        let flat = if shapes {
            inline::own_text(view, id, &item.children)
        } else {
            snapshot.row::<Text>(id).map(|(_, text)| text.as_str())
        };
        if flat.is_some() || !item.children.is_empty() {
            let insets = view.companion.insets.get(&id).copied().unwrap_or_default();
            let [t, r, b, l] = insets;
            let (white_space, break_words) = font::ParagraphFacts::wrapping(meta);
            let mut joined = None;
            if flat.is_none() {
                let below = Inherited {
                    palette,
                    ink: ink(),
                    alpha,
                    ..from
                };
                joined = inline::paragraph(view, id, below, white_space, shapes, sample);
                out.visited += joined.as_ref().map_or(0, |p| p.visited);
            }
            composed = joined.is_some() || shapes && !item.children.is_empty();
            if let Some(text) = flat.or_else(|| joined.as_ref().map(|p| p.text.as_str())) {
                let runs = joined.as_ref().map_or(&[][..], |p| p.runs.as_slice());
                let label = Label {
                    id,
                    face: joined.as_ref().and_then(|p| p.face).unwrap_or(id),
                    text,
                    rect: Rect::snap(x + l, y + t, w - l - r, h - t - b),
                    width: content_width(w, insets),
                    clip: content_clip(radii).unwrap_or(from.clip),
                    ink: runs
                        .first()
                        .map_or_else(|| faded(label_ink(), alpha), |r| r.ink),
                    button: false,
                    white_space,
                    break_words,
                    runs,
                };
                if !native.label(view, &mut out.frame, label, batch) {
                    lines::<HARDWARE>(view.snapshot, &mut out.frame, label, batch, native);
                }
            }
        }
    }
    let reachable = flag::PRESSABLE | flag::EDITABLE | flag::FOCUSABLE;
    if out.rows.is_none() && flags & reachable != 0 && !snapshot.authored_inert(id) {
        out.controls.push(Control {
            node: id,
            rect,
            clip: from.clip.rect,
            pointer_ignored: meta.is_some_and(|m| m.pointer_ignored),
        });
    }
    #[cfg(feature = "places")]
    if view.places {
        out.places.push(Control {
            node: id,
            rect,
            clip: from.clip.rect,
            pointer_ignored: false,
        });
    }
    #[cfg(feature = "pointing")]
    if let Some(m) = meta.filter(|m| m.has_hover) {
        out.hovers.push(Control {
            node: id,
            rect,
            clip: from.clip.rect,
            pointer_ignored: m.pointer_ignored,
        });
    }
    if !kind.drawn_by_role()
        && !composed
        && (!item.children.is_empty() || record.flags & flag::SCROLLS != 0)
    {
        let mut below = Inherited {
            palette,
            moving,
            origin: (x, y),
            #[cfg(feature = "pointing")]
            edges: (from.edges.0, y + h),
            ink: ink(),
            alpha,
            ..from
        };
        below.clip = content_clip(radii).unwrap_or(from.clip);
        if flags & flag::SCROLLS != 0 {
            let most = scroll_limit(snapshot, &record);
            let offset = view
                .scroll
                .get(&id)
                .copied()
                .unwrap_or(0.0)
                .clamp(0.0, most);
            #[cfg(feature = "pointing")]
            let wide = scroll_width(snapshot, &record);
            #[cfg(feature = "pointing")]
            let across = view.across.and_then(|all| all.get(&id));
            #[cfg(feature = "pointing")]
            let across = across.map_or(0., |x| x.clamp(0., wide));
            out.scrollers.push(Scroller {
                node: id,
                port: rect.intersect(from.clip.rect),
                content: record.height + most,
                offset,
                #[cfg(feature = "pointing")]
                width: record.width + wide,
                #[cfg(feature = "pointing")]
                across,
            });
            if delegated {
                // A native viewport moves its own backgrounds together with its children.
                below.clip = Clip::to(Rect::default());
            } else {
                below.origin.1 -= offset.round();
                #[cfg(feature = "pointing")]
                {
                    below.origin.0 -= across.round();
                    below.edges = (Some(y), y + h + most - offset.round());
                }
            }
        }
        let order = snapshot.rows::<PaintOrder>();
        let rank = |&c: &u32| order.get(&u64::from(c)).map_or(0, |(row, _)| row.rank);
        let mut children = std::borrow::Cow::from(item.children.as_slice());
        if children.len() > 1 && !order.is_empty() && !children.iter().map(rank).is_sorted() {
            children.to_mut().sort_by_key(rank);
        }
        let mut range = 0..children.len();
        if let Some(old) = previous {
            let run = old.rows.as_ref().unwrap();
            let port = out.scrollers[0];
            if let (Some(before), Some(now)) = (
                ScrollRows::offset(old.scrollers[0].offset),
                ScrollRows::offset(port.offset),
            ) {
                let shift = before - now;
                out.rows = Some(run.clone());
                // Keep offscreen controls for Tab and accessibility. Their clip
                // stays at the port even when painting only an exposed strip.
                out.controls.extend(old.controls.iter().map(|target| {
                    let mut moved = *target;
                    moved.rect.y += shift;
                    moved
                }));
                // The old pixels hold the bar where it was.
                #[cfg(feature = "pointing")]
                let barred = crate::bars::bars(snapshot, &port)
                    .iter()
                    .any(Option::is_some);
                #[cfg(not(feature = "pointing"))]
                let barred = false;
                if batch.is_none()
                    && !barred
                    && rect == out.frame.bounds()
                    && below.clip == Clip::to(rect)
                    && widths == [0; 4]
                    && radii == SQUARE
                    && old.frame.pixels.len() == (rect.w * rect.h) as usize
                    && shift.abs() < rect.h
                {
                    out.frame.materialize();
                    let n = shift.unsigned_abs() as usize * rect.w as usize;
                    let len = out.frame.pixels.len() - n;
                    let (from, to) = if shift < 0 { (n, 0) } else { (0, n) };
                    out.frame.pixels[to..to + len]
                        .copy_from_slice(&old.frame.pixels[from..from + len]);
                    below.clip.rect.y = if shift < 0 { rect.h + shift } else { 0 };
                    below.clip.rect.h = shift.abs();
                }
                let clip = below.clip.rect;
                range = run.rows.visible(now, clip.y..clip.y + clip.h);
            }
        }
        #[cfg(feature = "pointing")]
        let port =
            (flags & flag::SCROLLS != 0 && !delegated).then(|| *out.scrollers.last().unwrap());
        for &child in &children[range] {
            node::<HARDWARE>(
                view, out, child, below, false, navigation, native, batch, sample, None,
            );
        }
        #[cfg(feature = "pointing")]
        if let Some(port) = port {
            let ink = faded(palette.tone(Tone::Edge, [0x00000073, 0xffffff8c]), alpha);
            for (_, bar) in crate::bars::bars(snapshot, &port).into_iter().flatten() {
                finish::<HARDWARE>(&mut out.frame, batch, native);
                let part = grid.rect(bar.ink());
                let r = part.w.min(part.h) / 2;
                let clip = grid.clip(from.clip);
                out.frame.fill(part, [(r, r); 4], clip, ink);
            }
        }
    }
    if view.focus == Some(id) {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        let (rect, radii, clip) = (grid.rect(rect), grid.radii(radii), grid.clip(from.clip));
        if palette::REVERSED && kind.drawn_by_role() && kind != Kind::Range && !covered {
            out.frame.invert(rect, radii, clip);
        } else {
            native.focus(&mut out.frame, rect, radii, clip, palette);
        }
    }
}

fn corners(paint: &Paint) -> Radii {
    [
        (paint.top_left_x, paint.top_left_y),
        (paint.top_right_x, paint.top_right_y),
        (paint.bottom_right_x, paint.bottom_right_y),
        (paint.bottom_left_x, paint.bottom_left_y),
    ]
    .map(|(rx, ry)| (pixel(rx), pixel(ry)))
}

fn solid(quads: &mut Vec<Quad>, rect: Rect, radii: Radii, clip: Clip, rgba: u32) -> bool {
    let seen = rect.intersect(clip.rect);
    if seen.is_empty() {
        return true;
    }
    let square = radii == SQUARE;
    // Keep doubled distances and their squared sum within signed 32 bits.
    if rgba & 255 != 255
        || clip.round.is_some()
        || radii != [(radii[0].0, radii[0].0); 4]
        || (!square && rect.w.max(rect.h) > MAX_EDGE)
        || quads.len() >= MAX_QUADS
    {
        return false;
    }
    quads.push(Quad {
        rect: if square { seen } else { rect },
        clip: seen,
        rgba,
        glyph: None,
        // All eight radii are equal. The shorter side bounds their diameter.
        radius: radii[0].0.clamp(0, rect.w.min(rect.h) / 2) as u16,
    });
    true
}

fn caption<const HARDWARE: bool>(
    frame: &mut Frame,
    batch: &mut Option<&mut Vec<Quad>>,
    line: &str,
    (x, y): (i32, i32),
    scale: u32,
    clip: Clip,
    rgba: u32,
) {
    if let Some(quads) = batch.as_mut().filter(|_| HARDWARE) {
        let start = quads.len();
        if clip.round.is_none()
            && rgba & 255 == 255
            && scale <= MAX_EDGE as u32 / font::LINE.max(u16::BITS)
        {
            let (w, h) = (u16::BITS * scale, font::LINE * scale);
            let mut cell = Rect::new(x, y, w as i32, h as i32);
            if clip.rect.is_empty() || y >= clip.rect.y + clip.rect.h || y + cell.h <= clip.rect.y {
                return;
            }
            for ch in line.chars() {
                if cell.x >= clip.rect.x + clip.rect.w {
                    break;
                }
                let index = font::glyph_index(ch);
                let seen = cell.intersect(clip.rect);
                if !seen.is_empty() && ch != ' ' {
                    if quads.len() >= MAX_QUADS || index > u8::MAX as usize {
                        // Replay earlier lines exactly once, then paint this whole line.
                        quads.truncate(start);
                        flush::<HARDWARE>(frame, batch);
                        return frame.text(line, x, y, scale, clip, rgba);
                    }
                    quads.push(Quad {
                        rect: cell,
                        clip: seen,
                        rgba,
                        radius: 0,
                        glyph: Some(index as u8),
                    });
                }
                cell.x += i32::from(font::GLYPHS[index].0) * scale as i32;
            }
            return;
        }
        flush::<HARDWARE>(frame, batch);
    }
    frame.text(line, x, y, scale, clip, rgba);
}

// Snapping a one-unit border can leave different radii on the four
// inner corners. Only the short bands at the ends need individual rows.
fn control_inset(quads: &mut Vec<Quad>, rect: Rect, radii: Radii, clip: Clip, rgba: u32) -> bool {
    if radii == [(radii[0].0, radii[0].0); 4] {
        return solid(quads, rect, radii, clip, rgba);
    }
    let band = radii.iter().map(|r| r.1).max().unwrap();
    if band > 32 || clip.round.is_some() {
        return false;
    }
    let shape = Clip {
        rect,
        round: Some((rect, radii)),
    };
    let mut y = rect.y;
    let bottom = rect.y + rect.h;
    while y < bottom {
        let (x, end) = shape.columns(y, rect.x, rect.x + rect.w);
        let h = if y == rect.y + band {
            (rect.h - 2 * band).max(1)
        } else {
            1
        };
        let row = Rect::new(x, y, end - x, h);
        if !solid(quads, row, SQUARE, clip, rgba) {
            return false;
        }
        y += h;
    }
    true
}

/// Return border widths for clipping descendants and fitting pictures.
fn boxed<const HARDWARE: bool>(
    frame: &mut Frame,
    paint: &Paint,
    (rect, radii): (Rect, Radii),
    clip: Clip,
    alpha: u32,
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
) -> [i32; 4] {
    let grid = native.grid();
    let area = grid.rect(rect);
    let corners = grid.radii(radii);
    let clip = grid.clip(clip);
    let rgba = faded(paint.background_light, alpha);
    let widths = [paint.top, paint.right, paint.bottom, paint.left].map(pixel);
    if let Some(quads) = batch {
        let handled = if widths == [0; 4] {
            rgba & 255 == 0 || solid(quads, area, corners, clip, rgba)
        } else {
            area.intersect(clip.rect).is_empty()
        };
        if handled {
            return widths;
        }
        finish::<HARDWARE>(frame, batch, native);
    }
    frame.fill(area, corners, clip, rgba);
    if widths != [0; 4] {
        let colours = [
            paint.top_light,
            paint.right_light,
            paint.bottom_light,
            paint.left_light,
        ]
        .map(|colour| faded(colour, alpha));
        frame.border(area, corners, grid.widths(rect, widths), colours, clip);
    }
    widths
}

/// A control the scene leaves to its host, drawn plainly (above). Returns the
/// corners its shape has.
#[allow(clippy::too_many_arguments)]
fn face<const HARDWARE: bool>(
    view: &View<'_>,
    out: &mut Painted,
    id: u32,
    kind: Kind,
    bounds: Rect,
    layout_clip: Clip,
    alpha: u32,
    flags: u32,
    native_field: Option<(Palette, u32)>,
    palette: Palette,
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
) -> Radii {
    let disabled = flags & flag::DISABLED != 0;
    let field = native_field.map(|(palette, _)| palette);
    let colours = palette.face(kind == Kind::Field, field, disabled);
    let [ground, ink, edge] = colours.map(|colour| faded(colour, alpha));
    let frame = &mut out.frame;
    let grid = native.grid();
    let rect = grid.rect(bounds);
    let clip = grid.clip(layout_clip);
    let border = grid.widths(bounds, [1; 4]);
    let middle = rect.y + (rect.h - font::LINE as i32) / 2;
    let draw_face = |frame: &mut Frame, radii| {
        frame.fill(rect, radii, clip, ground);
        frame.border(rect, radii, border, [edge; 4], clip);
    };
    let title = |text, rect, ink, white_space| Label {
        id,
        face: id,
        text,
        rect,
        width: rect.w as u32,
        clip: layout_clip.within(rect),
        ink,
        button: kind != Kind::Field,
        runs: &[],
        white_space,
        break_words: false,
    };
    match kind {
        Kind::Progress => {
            finish::<HARDWARE>(frame, batch, native);
            draw_face(frame, SQUARE);
            let authored = view.snapshot.row::<Authored>(id).map(|(row, _)| *row);
            if let Some(row) = authored.filter(|row| row.state & state::VALUED != 0) {
                let inside = grid.rect(bounds.inset([2; 4]));
                let done = i64::from(inside.w) * i64::from(row.value.min(1_000_000)) / 1_000_000;
                let bar = Rect {
                    w: done as i32,
                    ..inside
                };
                frame.fill(bar, SQUARE, clip, ink);
            }
            SQUARE
        }
        Kind::Field => {
            finish::<HARDWARE>(frame, batch, native);
            let meta = view.companion.node(id);
            let bare = flags & flag::FIELDBARE != 0;
            if !bare {
                draw_face(frame, SQUARE);
            }
            let padding = [1, 1 + FIELD_PAD, 1, 1 + FIELD_PAD];
            let within = rect.inset(padding);
            let value = field_value(view.snapshot, view.companion, view.typed, id);
            let secure = meta.is_some_and(|m| m.secure);
            let caret = view.caret == Some(id);
            let (value, end) = if caret {
                field_tail(value, within.w, secure)
            } else {
                (value, 0)
            };
            let placeholder = meta.and_then(|m| m.placeholder.as_deref()).unwrap_or("");
            let mask;
            let (shown, colour) = match (value.is_empty(), secure) {
                (true, _) => (placeholder, faded(DISABLED_INK, alpha)),
                (false, true) => {
                    mask = "*".repeat(value.chars().count());
                    (mask.as_str(), ink)
                }
                (false, false) => (value, ink),
            };
            if let Some((palette, text)) = native_field {
                let hint = meta.and_then(|m| m.preferences.as_ref()?.placeholder_colour);
                let tone = match (value.is_empty(), hint) {
                    (true, Some(pair)) => faded(palette.pick(pair), alpha),
                    (false, _) if !disabled => faded(text, alpha),
                    _ => colour,
                };
                let label = title(shown, bounds.inset(padding), tone, Pre);
                if native.label(view, frame, label, batch) {
                    return SQUARE;
                }
            }
            if bare {
                draw_face(frame, SQUARE);
            }
            let inside = clip.within(within);
            let left = within.x - (end + 1 - within.w).max(0);
            frame.text(shown, left, middle, 1, inside, colour);
            if caret {
                let bar = Rect::new(left + end, middle + 1, 1, font::LINE as i32 - 2);
                frame.fill(bar, SQUARE, inside, ink);
            }
            SQUARE
        }
        _ => {
            let radii = grid.radii(CONTROL_RADII);
            // For an opaque control the border is the outer fill minus its inset.
            if !HARDWARE
                || !batch.as_mut().is_some_and(|quads| {
                    let (inset, corners) = inner(rect, radii, border);
                    solid(quads, rect, radii, clip, edge)
                        && control_inset(quads, inset, corners, clip, ground)
                })
            {
                finish::<HARDWARE>(frame, batch, native);
                draw_face(frame, radii);
            }
            let label = label(view.snapshot, id);
            #[cfg(feature = "artwork")]
            let bounds = artwork::icon::<HARDWARE>(
                view,
                frame,
                id,
                &label,
                (bounds, layout_clip),
                alpha,
                (palette, ink),
                batch,
                native,
            )
            .unwrap_or(bounds);
            let clip = clip.within(rect);
            if native.label(view, frame, title(&label, bounds, ink, Nowrap), batch) {
                return CONTROL_RADII;
            }
            // The symbol takes its part of the button.
            #[cfg(feature = "artwork")]
            let rect = grid.rect(bounds);
            let left = rect.x + (rect.w - font::width(&label) as i32) / 2;
            caption::<HARDWARE>(frame, batch, &label, (left, middle), 1, clip, ink);
            CONTROL_RADII
        }
    }
}

// Keep one bitmap cell beyond the left edge because ink can extend past a glyph's advance.
fn field_tail(value: &str, width: i32, secure: bool) -> (&str, i32) {
    let mut end = 0;
    for (i, ch) in value.char_indices().rev() {
        end += font::glyph(if secure { '*' } else { ch }).0 as i32;
        if end - width >= u16::BITS as i32 {
            return (&value[i..], end);
        }
    }
    (value, end)
}

/// A field's text: what was last typed into it, until the engine publishes its value.
pub(crate) fn field_value<'a>(
    snapshot: &'a Snapshot,
    companion: &'a TerminalCompanion,
    typed: &'a HashMap<u32, String>,
    field: u32,
) -> &'a str {
    let held = snapshot.row::<Text>(field).map(|(_, text)| text.as_str());
    let published = companion.nodes.get(&field).and_then(|m| m.value.as_deref());
    let typed = typed.get(&field).map(String::as_str);
    typed.or(published).or(held).unwrap_or("")
}

/// A menu caption can include a trailing disclosure mark. Other
/// pressables with several labels keep each label's layout and ink.
pub fn single_caption(scene: &Snapshot, node: u32) -> bool {
    let Some(it) = scene.item(node) else {
        return false;
    };
    (it.children.len() <= 1 || scene.role(node) == Some(exact_scene::Role::Menuitem))
        && it.children.iter().all(|&id| {
            scene
                .item(id)
                .is_some_and(|item| Kind::of(item.node.kind) == Some(Kind::Text))
        })
}

/// A native button measures its face as one box. Its symbol and caption
/// can have zero-sized layout boxes even when both should be visible.
pub fn button_symbol(scene: &Snapshot, companion: &TerminalCompanion, node: u32) -> Option<u32> {
    let [image, caption] = scene.item(node)?.children.as_slice() else {
        return None;
    };
    let source = companion.nodes.get(image)?.image_source.as_deref()?;
    (source.starts_with("symbol:") && scene.row::<Text>(*caption).is_some()).then_some(*image)
}

/// A control's text nodes in reading order, without those that are not displayed.
pub fn label(snapshot: &Snapshot, control: u32) -> String {
    let (mut texts, mut stack) = (Vec::new(), vec![control]);
    while let Some(id) = stack.pop() {
        if let Some((_, text)) = snapshot.row::<Text>(id) {
            texts.push(text.as_str());
        }
        if let Some(item) = snapshot.item(id) {
            let shown = |child: &u32| !snapshot.display_none(*child);
            stack.extend(item.children.iter().rev().copied().filter(shown));
        }
    }
    texts.join(" ")
}

fn text_scale(snapshot: &Snapshot, id: u32) -> u32 {
    let size = snapshot.row::<Font>(id).map(|(font, _)| font.size);
    let size = size.or(snapshot.row::<Heading>(id).map(|(heading, _)| heading.size));
    font::scale(size.unwrap_or(font::SIZE))
}

/// A text node's lines, broken as layout measured them.
fn lines<const HARDWARE: bool>(
    snapshot: &Snapshot,
    frame: &mut Frame,
    label: Label<'_>,
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
) {
    let (rect, clip) = (label.rect, label.clip);
    // Wrapped text may extend below its box, but never above its first line.
    if rect.y >= clip.rect.y + clip.rect.h {
        return;
    }
    let scale = text_scale(snapshot, label.face);
    let alignment = snapshot
        .row::<TextStyle>(label.id)
        .map_or(0, |(style, _)| style.alignment);
    wrapped_for_paint(label, scale, |line, width, top| {
        let spare = rect.w - (width * scale) as i32;
        let left = rect.x + (spare.max(0) as f32 * font::xalign(alignment, false)) as i32;
        if label.runs.is_empty() {
            caption::<HARDWARE>(frame, batch, line, (left, top), scale, clip, label.ink);
            return;
        }
        // Each line is a slice of the displayed text.
        let start = line.as_ptr() as usize - label.text.as_ptr() as usize;
        let end = start + line.len();
        let first = label.runs.partition_point(|r| r.bytes.end <= start);
        let runs = label.runs[first..].iter();
        let mut x = left;
        for run in runs.take_while(|r| r.bytes.start < end) {
            let part = &label.text[run.bytes.start.max(start)..run.bytes.end.min(end)];
            let width = (part.chars().map(|c| font::glyph(c).0).sum::<u32>() * scale) as i32;
            // The measured line leaves out the space after its last glyph.
            let space = if run.bytes.end >= end { scale } else { 0 };
            let area = Rect::new(x, top, width - space as i32, (font::LINE * scale) as i32);
            for &rgba in &run.backgrounds {
                fill_inline::<HARDWARE>(frame, batch, native, area, clip, rgba);
            }
            if run.ink & 255 != 0 {
                caption::<HARDWARE>(frame, batch, part, (x, top), scale, clip, run.ink);
            }
            x += width;
        }
    });
}

fn wrapped_for_paint(label: Label<'_>, scale: u32, mut emit: impl FnMut(&str, u32, i32)) {
    let mut top = i64::from(label.rect.y);
    let clip = label.clip.rect;
    let bottom = i64::from(clip.y) + i64::from(clip.h);
    let height = i64::from(font::LINE) * i64::from(scale);
    // Wrapped text can overflow its box. Each extra line costs at least one byte.
    let text = label.text;
    let bound = height.saturating_mul(text.len() as i64 + 1);
    if bound <= i64::from(clip.y) - top {
        return;
    }
    let limit = Some(label.width / scale);
    let paint = &mut |line: &str, width| {
        emit(line, width, top as i32);
        top += height;
        top < bottom
    };
    font::each_line(text, limit, label.white_space, label.break_words, paint);
}

#[cfg(test)]
#[path = "paint_tests.rs"]
mod tests;
