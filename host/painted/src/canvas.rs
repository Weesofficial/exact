//! Exact geometry painted by Android's `Canvas` (LLP 1076 §3.3): the kernel
//! lays out, Parley shapes, and the paint walk runs as everywhere else,
//! but the backend records what it would draw — rounded rects, paths,
//! clips, layers, pictures and positioned glyph runs — into one flat op
//! stream that the app's `View` replays in `onDraw`. HWUI (Skia on the
//! RenderThread, with its glyph atlas) does the drawing; text is drawn with
//! `Canvas.drawGlyphs` from the same font files Parley shaped with, so
//! measurement and pixels agree (below API 31, which has no `drawGlyphs`,
//! with each glyph's outline from those files: `canvas/legacy.rs`).
//! The presenter lives on the Android main thread ([`CanvasHost`]); every call comes from there.
//! The stream is `u32` words (floats as bits), little-endian:
//! - `1 MATRIX a b c d e f` — device pixels; the rest of the stream until the next MATRIX is
//!   drawn under it (saved/restored by the reader around each clip scope as Canvas does).
//! - `2 RRECT color x y w h r0x r0y r1x r1y r2x r2y r3x r3y`
//! - `3 PATH color rule n (tag coords…)×n` — tags 0 move 1 line 2 cubic 3 close
//! - `4 CLIP_RRECT x y w h radii×8` (save + clip)
//! - `5 CLIP_PATH rule n (tag coords…)×n` (save + clip)
//! - `6 RESTORE`
//! - `7 LAYER alpha` (save layer)
//! - `8 IMAGE id x y w h`
//! - `9 GLYPHS font size color skew n (glyph x y)×n`
//! - `10 FONT key index weight len utf8-path(padded to 4)` — once per face
//! - `41 FONT_AXES key index weight n (tag value)×n len utf8-path(padded to 4)` — `FONT` for a
//!   face drawn at variation settings fontique chose (`tag` an OpenType axis tag as a big-endian
//!   `u32`, `value` in the axis's units: `ital` 1 for Roboto's italic, `wght`, `slnt`, `wdth`),
//!   and `opsz` the size, where the face has the axis (`font-optical-sizing: auto`), then the
//!   run's `font-variation-settings`, each replacing an axis already named (LLP 1019 D9).
//!   The reader sets them on its `Font`; `wght`, when absent, is `weight` as for `FONT`. In
//!   place of `FONT` for such a face, so a reader that predates it stops rather than drawing
//!   the default instance at the instance's advances. GLYPHS' `skew` stays for an oblique
//!   fontique synthesized (a face with neither axis)
//! - `11 IMAGE_DEF id w h` — fetch its pixels with [`CanvasHost::image`]
//! - `12 IMAGE_FREE id`
//! - `13 STROKE color width cap join miter n (tag coords…)×n` — caps/joins as SVG (0 butt/miter, 1 round,
//!   2 square/bevel), `miter` the miter limit (`stroke-miterlimit`)
//! - `14 IMAGE_RRECT id dst(x y w h) region(x y w h) radii×8` — the picture mapped to `dst`, drawn
//!   only over `region` with those corner radii (a clip-free rounded image; `clip.rs`)
//! - `26 ANIMATED id len utf8-path(padded to 4)` — after `IMAGE_DEF`: the picture is a GIF's or
//!   WebP's first frame; a reader may draw that file's animated drawable in its place
//! - `42 BACKDROP n (kind amount)×n x y w h radii×8` — filter what this recording drew so far
//!   inside that rounded rect, in order: kind 0 blur (local units), 1 saturation (multiplier)
//!   (replaces the radius-only op 27; an older reader must refuse the new op)
//! - `28 NATIVE view kind|direct<<8|held<<9 x y w h radii×8 len utf8-json` — a platform element
//!   (`paint/native.rs`; kind 0 video, 1 web view, 2 module) shown in that rounded rect: the reader
//!   draws the platform view's own drawing there. `held`: a video shown nowhere, in an empty rect;
//!   the reader keeps it, its player and its size, out of view
//! - `40 SHADOW color sigma x y w h radii×8 bx by bw bh bradii×8` — an outer
//!   `box-shadow`: the rounded rect blurred by `sigma` (local units), drawn only
//!   outside the border box `b…` (`canvas/shadow.rs`)
//! - `43 SHADER len …` — the next RRECT, PATH or STROKE paints with a gradient shader (`canvas/gradient.rs`)
//! - `44 BLUR sigma` — the next GLYPHS draws through a blur of `sigma`, local units (`canvas/glyphs.rs`)
//! - `53 FILTER len x y w h n (kind args…)×n` … `54 FILTER_END` — what is drawn between them goes
//!   through a box's CSS `filter`, run by the reader over that region (`canvas/filter.rs`)
//! - `45 CLIP_UNION len n (rule path)×n` — save and clip to the union of independently filled paths
//! - `46 MASK_LAYER` — save a layer composited through destination-in at its RESTORE
//! - `47 IMAGE_TINT color` — the next IMAGE or IMAGE_RRECT uses this colour through the image's alpha
//! - `49 IMAGE_RENDERING mode` — the next image samples as auto (0), crisp-edges (1), or pixelated (2)
//! - `48 MATRIX3 a b c d e f g h i` — a row-major projective matrix, in device pixels
//! - `25 DASH phase n d×n` — the next STROKE is dashed: `n` (even) on/off lengths and the
//!   offset into them, in the stroke's own units (SVG `stroke-dasharray`, `stroke-dashoffset`)
//!
//! Geometry is in device pixels; colours are ARGB.
//!
//! @ref LLP 1076 §3.3 (Exact plus Android Canvas)

use crate::image::Bitmap;
use crate::paint::border::{BorderFill, PathOp};
use crate::paint::{Backend, GradientPaint, Rect4, Shape};
#[cfg(target_os = "android")]
use crate::presenter::Presenter;
use crate::text::{Paragraph, RunPaint, TextEngine};
#[doc(hidden)]
pub use exact_kernel::NodeKey as ModuleKey;
use exact_kernel::ViewId;
#[cfg(target_os = "android")]
use exact_runner::DataSource;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use tiny_skia::{Pixmap, Transform};

const MATRIX: u32 = 1;
const MATRIX3: u32 = 48;
pub(crate) const RRECT: u32 = 2;
pub(crate) const PATH: u32 = 3;
pub(crate) const CLIP_RRECT: u32 = 4;
const CLIP_PATH: u32 = 5;
const RESTORE: u32 = 6;
pub(crate) const LAYER: u32 = 7;
const IMAGE: u32 = 8;
pub(crate) const GLYPHS: u32 = 9;
const FONT: u32 = 10;
/// `FONT` with variation settings: key, index, weight, count and (tag
/// value) pairs, then the path.
const FONT_AXES: u32 = 41;
pub(crate) const IMAGE_DEF: u32 = 11;
const IMAGE_FREE: u32 = 12;
const STROKE: u32 = 13;
pub(crate) const IMAGE_RRECT: u32 = 14;
/// The next STROKE's dash: phase, count, lengths.
const DASH: u32 = 25;
/// A picture's animated file: id, length, path.
const ANIMATED: u32 = 26;
/// Ordered backdrop functions (kind, amount), then the rounded rect.
const BACKDROP: u32 = 42;
/// A platform element: view, kind, rounded rect, props.
const NATIVE: u32 = 28;
/// A row's recording: id, the id of the row it replaces (0 for none; the top
/// bit set when the row shows in this frame, so the reader makes it before
/// drawing; [`UNCLIPPED`] when the reader does not clip it to its bounds),
/// width and height (device pixels), then the count of words up to and
/// including its `ROW_END`. Kept by the reader until freed; a row not in view
/// may be made later, the row it replaces drawn meanwhile.
const ROW_BEGIN: u32 = 15;
/// In `ROW_BEGIN`'s second word: a filter in the row reaches past the room
/// left of or above its origin ([`ROW_PAD`]).
const UNCLIPPED: u32 = 1 << 30;
const ROW_END: u32 = 16;
/// Draw a kept row: id, x, y (device pixels).
const ROW_DRAW: u32 = 17;
/// Draw a kept row through a matrix: id, then a b c d e f as `MATRIX`'s,
/// mapping the row's node into the device. A kept drawing scaled or turned.
const ROW_DRAW_THROUGH: u32 = 55;
/// A kept row no longer drawn: freed once the next stream arrives.
const ROW_FREE: u32 = 18;
/// A filled ring: color, outer x y w h and radii, inner x y w h and radii.
/// An even-odd path HWUI would rasterize into a mask every frame.
const RING: u32 = 19;

/// A scroller's rows follow: its view id. They are all drawn, culled or not,
/// so the drawing can be moved without painting again.
const GROUP_BEGIN: u32 = 20;
const GROUP_END: u32 = 21;
/// In a row: image node id's picture slot, drawn here (the reader's node for
/// it, recorded from the last `SLOT_SET`).
const SLOT: u32 = 23;
/// A slot's drawing: id, word count, then its ops (row coordinates).
const SLOT_SET: u32 = 24;
/// Instead of a stream: the last one moved. A count, then per scroller its
/// id and the move (device pixels) of its rows from where they were drawn.
/// With `EXACT_MOVE_TRACKS=1`, `CLOCK` and `TRACKS` ops may follow: layers of
/// the last stream whose plays changed since.
#[cfg(any(target_os = "android", test))]
const SHIFT: u32 = 22;

/// Room (points) left of and above a row's origin in its recording, so what
/// paints a little outside the row (a shadow) stays inside the reader's node,
/// which clips to its bounds: that is what lets the reader skip a row that
/// is out of view.
const ROW_PAD: f32 = 48.0;

/// `EXACT_SLOTS=0` draws pictures in their rows (no slots), to compare.
static SLOTS: std::sync::LazyLock<bool> =
    std::sync::LazyLock::new(|| !std::env::var("EXACT_SLOTS").is_ok_and(|v| v == "0"));

/// Paints a picture goes undrawn before the reader's copy (heap pixels and
/// the texture HWUI makes from them) is freed; drawn again, it is sent again
/// from the decoded picture, a copy rather than a decode.
const IDLE_FRAMES: u64 = 10;

#[cfg(target_os = "android")]
#[path = "canvas/access.rs"]
mod access;
#[cfg(target_os = "android")]
#[path = "canvas/agent.rs"]
pub mod agent;
#[cfg(target_os = "android")]
#[path = "canvas/boot.rs"]
mod boot;
#[path = "canvas/clip.rs"]
mod clip;
#[cfg(any(target_os = "android", test))]
#[path = "canvas/clock.rs"]
pub(crate) mod clock;
#[cfg(target_os = "android")]
#[path = "canvas/codec.rs"]
mod codec;
#[cfg(target_os = "android")]
#[path = "canvas/colors.rs"]
mod colors;
#[cfg(target_os = "android")]
pub use colors::colors;
#[cfg(any(target_os = "android", test))]
#[path = "canvas/device.rs"]
mod device;
#[cfg(target_os = "android")]
#[path = "canvas/drop.rs"]
mod drop;
#[cfg(target_os = "android")]
#[path = "canvas/field.rs"]
pub mod field;
#[cfg(target_os = "android")]
#[path = "canvas/frame_partitions.rs"]
pub mod frame_partitions;
#[cfg(target_os = "android")]
#[doc(hidden)]
#[path = "canvas/frames.rs"]
pub mod frames;
#[path = "canvas/glyphs.rs"]
mod glyphs;
#[path = "canvas/gradient.rs"]
mod gradient;
#[cfg(target_os = "android")]
#[path = "canvas/input.rs"]
mod input;
#[path = "canvas/plane.rs"]
mod plane;
#[cfg(target_os = "android")]
#[path = "canvas/presence.rs"]
pub mod presence;
#[cfg(any(target_os = "android", test))]
#[path = "canvas/present.rs"]
mod present;
#[cfg(target_os = "android")]
pub use present::StreamDedup;
#[cfg(target_os = "android")]
#[path = "canvas/secrets.rs"]
pub mod secrets;
#[cfg(target_os = "android")]
#[path = "canvas/time.rs"]
pub mod time;
#[cfg(target_os = "android")]
#[path = "canvas/timers.rs"]
mod timers;
#[cfg(target_os = "android")]
pub use device::{configure, window, Told};
#[cfg(target_os = "android")]
#[path = "canvas/http_engine.rs"]
pub(crate) mod http_engine;
#[cfg(target_os = "android")]
#[path = "canvas/jni.rs"]
pub mod jni;
#[cfg(target_os = "android")]
#[path = "canvas/journal.rs"]
mod journal;
#[cfg(any(target_os = "android", test))]
#[path = "canvas/keys.rs"]
mod keys;
#[path = "canvas/layer.rs"]
pub(crate) mod layer;
#[path = "canvas/legacy.rs"]
pub mod legacy;
#[cfg(target_os = "android")]
#[path = "canvas/tls.rs"]
pub mod tls;
#[cfg(any(target_os = "android", test))]
#[path = "canvas/tracks.rs"]
pub(crate) mod tracks;
#[cfg(target_os = "android")]
pub use jni_sys;
#[path = "canvas/filter.rs"]
mod filter;
#[path = "canvas/picture.rs"]
mod picture;
#[cfg(target_os = "android")]
#[path = "canvas/reader.rs"]
mod reader;
#[cfg(target_os = "android")]
#[path = "canvas/refine.rs"]
mod refine;
#[cfg(target_os = "android")]
#[path = "canvas/requests.rs"]
mod requests;
#[cfg(any(target_os = "android", test))]
#[path = "canvas/scroll.rs"]
mod scroll;
#[path = "canvas/shadow.rs"]
mod shadow;
mod shared;
#[path = "canvas/slot.rs"]
mod slot;
#[path = "canvas/stream.rs"]
pub(crate) mod stream;
#[path = "canvas/undrawn.rs"]
mod undrawn;
use undrawn::{path_bounds, undrawn};
#[cfg(target_os = "android")]
#[path = "canvas/forma.rs"]
mod forma;
#[cfg(target_os = "android")]
#[path = "canvas/surface.rs"]
mod surface;
#[path = "canvas/svg.rs"]
mod svg;
#[cfg(test)]
pub(crate) use filter::filtered_row_draws;
pub use picture::Picture;
use picture::WeakPicture;
#[cfg(test)]
pub(crate) use picture::SURFACE_IMAGE_BASE;
#[cfg(target_os = "android")]
use reader::{monotonic_ns, Section};
pub use stream::drawing;

thread_local! {
    /// The last finished recording and the pictures it introduced.
    pub(crate) static FINISHED: RefCell<Option<Vec<u32>>> = const { RefCell::new(None) };
    /// The last finished recording's scrollers and the offsets drawn at.
    static GROUPS: RefCell<Vec<(u32, (f32, f32))>> = const { RefCell::new(Vec::new()) };
}

/// Pictures the reader has not fetched yet, by id: one map for the process,
/// as a reader may fetch them on its own thread while the host runs on
/// another (LLP 1072 on Android).
#[cfg(not(test))]
static PENDING: std::sync::Mutex<std::collections::BTreeMap<u32, Picture>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(test)]
thread_local! {
    // Each test has its own reader, whose image ids start at one.
    static PENDING: RefCell<std::collections::BTreeMap<u32, Picture>> = const { RefCell::new(std::collections::BTreeMap::new()) };
}

fn with_pending<T>(f: impl FnOnce(&mut std::collections::BTreeMap<u32, Picture>) -> T) -> T {
    #[cfg(not(test))]
    {
        f(&mut PENDING.lock().unwrap_or_else(|e| e.into_inner()))
    }
    #[cfg(test)]
    {
        PENDING.with(|p| f(&mut p.borrow_mut()))
    }
}

/// The recording backend.
pub struct Recorder {
    scale: f32,
    direct: stream::Direct,
    ops: Vec<u32>,
    /// The matrix last written into `ops` (points → device pixels).
    matrix: Option<[f32; 6]>,
    planes: Vec<[f32; 9]>,
    /// Faces announced to the reader, by (file, index, weight, axes).
    fonts: HashMap<FontKey, u32>,
    /// Files standing in for faces loaded from bytes, by blob id.
    face_files: HashMap<u64, Option<Arc<str>>>,
    /// Whether a face has an `opsz` axis, by blob id and index.
    optical: HashMap<(u64, u32), bool>,
    /// Pictures announced to the reader, by allocation, with a weak handle
    /// so a dropped picture is freed on the reader too, and the frame each
    /// was last drawn in.
    images: HashMap<usize, (u32, WeakPicture, u64)>,
    /// Frames begun: when a picture was last drawn.
    frames: u64,
    /// Scrollers whose rows are currently being drawn, outermost first.
    /// Active scroll-row groups, innermost last, each with the clip depth outside it.
    groups: Vec<(u32, usize)>,
    /// Frames a picture goes undrawn before the reader's copy is freed
    /// (`EXACT_IDLE_FRAMES`, else [`IDLE_FRAMES`]).
    idle: u64,
    next_image: u32,
    /// Whether this recorder writes an auxiliary surface/bar stream whose
    /// `IMAGE_DEF` ids come from the disjoint surface id pool.
    surface: bool,
    /// The clips pushed and not popped, pending until a drawing needs them.
    clips: Vec<clip::Clip>,
    /// The recording row's origin (viewport points): what its ops are
    /// relative to. Zero outside a row.
    origin: (f32, f32),
    /// While a row records: the frame's clips and matrix, where the row's
    /// header is, its id and the id it was.
    row: Option<RowRecording>,
    /// The last row recorded in this stream: its id and where its header is.
    recorded: Option<(u32, usize)>,
    /// Each kept row's recording, so one recorded again the same is kept,
    /// and the pictures it draws (by allocation), drawn whenever it is.
    kept: HashMap<u32, (Vec<u32>, Vec<usize>)>,
    /// The device pixels each kept row's filters hold on the reader, and the
    /// page's in this stream (`canvas/filter.rs`).
    filter_areas: HashMap<u32, f32>,
    page_area: f32,
    /// Freed rows' filter pixels, and the frame from which each no longer
    /// counts (`canvas/filter.rs`, `RELEASE`).
    filter_leaving: Vec<(f32, u64)>,
    /// Deletions may arrive between frames; keep them until a stream is finished.
    freed_rows: Vec<u32>,
    /// While a picture slot records: the row's ops so far, its matrix, and
    /// which clips were written when it began.
    slot: Option<SlotRecording>,
    /// Each slot's drawing as last sent, and those to send after this row.
    slots: HashMap<u32, Vec<u32>>,
    slot_sets: Vec<u32>,
    /// Each kept row's slots, and the frame's recording while one of them
    /// is drawn again without its row (`canvas/slot.rs`).
    slot_contexts: HashMap<u32, Vec<(ViewId, slot::Context)>>,
    again: Option<slot::Again>,
    /// Nodes the reader animates, apart (`crate::host::lower`).
    layers: layer::Layers,
    shared: shared::Shared,
    /// The blur the next glyphs are drawn through, local units (`glyphs.rs`).
    blur: f32,
}

/// A picture slot recording: its id, the row's ops so far, the row's matrix,
/// and which clips were written when it began.
type SlotRecording = (u32, Vec<u32>, Option<[f32; 6]>, Vec<bool>);

/// A face as the reader makes it: file, collection index, weight, and up to
/// twelve axes as (tag, value bits), unused ones zero.
type FontKey = (Arc<str>, u32, u16, [(u32, u32); 12]);

struct RowRecording {
    clips: Vec<clip::Clip>,
    matrix: Option<[f32; 6]>,
    at: usize,
    id: u32,
    previous: Option<u32>,
    images: Vec<usize>,
    slots: Vec<(ViewId, slot::Context)>,
    /// Whether it draws a box's filter, and the device pixels of those the
    /// reader runs.
    filtered: bool,
    area: f32,
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Recorder {
    /// An empty recorder.
    pub fn new() -> Recorder {
        Recorder {
            scale: 1.0,
            direct: stream::Direct::default(),
            ops: Vec::new(),
            matrix: None,
            planes: Vec::new(),
            fonts: HashMap::new(),
            face_files: HashMap::new(),
            optical: HashMap::new(),
            images: HashMap::new(),
            next_image: 1,
            surface: false,
            frames: 0,
            groups: Vec::new(),
            idle: std::env::var("EXACT_IDLE_FRAMES")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(IDLE_FRAMES),
            clips: Vec::new(),
            origin: (0.0, 0.0),
            row: None,
            recorded: None,
            kept: HashMap::new(),
            filter_areas: HashMap::new(),
            page_area: 0.0,
            filter_leaving: Vec::new(),
            freed_rows: Vec::new(),
            slot: None,
            slots: HashMap::new(),
            slot_sets: Vec::new(),
            slot_contexts: HashMap::new(),
            again: None,
            layers: Default::default(),
            shared: Default::default(),
            blur: 0.0,
        }
    }

    /// An empty recorder for an auxiliary surface or bar stream whose image
    /// ids come from the disjoint surface pool so they cannot collide with the
    /// page's stream.
    pub(crate) fn for_surface() -> Recorder {
        let mut r = Recorder::new();
        r.surface = true;
        r
    }

    #[cfg(test)]
    pub(crate) fn record_surface(scale: f32, paint: impl FnOnce(&mut Recorder)) -> Vec<u32> {
        let mut r = Recorder::for_surface();
        r.scale = scale;
        paint(&mut r);
        std::mem::take(&mut r.ops)
    }

    fn f(&mut self, v: f32) {
        self.ops.push(v.to_bits());
    }

    fn color(c: [u8; 4]) -> u32 {
        u32::from_be_bytes([c[3], c[0], c[1], c[2]])
    }

    /// Write the transform for the next op if it differs from the last.
    fn transform(&mut self, ts: Transform) {
        if self.plane_matrix(ts) {
            return;
        }
        let s = self.scale;
        let m = [
            ts.sx * s,
            ts.ky * s,
            ts.kx * s,
            ts.sy * s,
            (ts.tx - self.origin.0) * s,
            (ts.ty - self.origin.1) * s,
        ];
        if self.matrix != Some(m) {
            self.matrix = Some(m);
            self.ops.push(MATRIX);
            for v in m {
                self.f(v);
            }
        }
    }

    fn path(&mut self, ops: &[PathOp]) {
        self.ops.push(ops.len() as u32);
        for op in ops {
            match *op {
                PathOp::Move(x, y) => {
                    self.ops.push(0);
                    self.f(x);
                    self.f(y);
                }
                PathOp::Line(x, y) => {
                    self.ops.push(1);
                    self.f(x);
                    self.f(y);
                }
                PathOp::Cubic(a, b, c, d, e, g) => {
                    self.ops.push(2);
                    for v in [a, b, c, d, e, g] {
                        self.f(v);
                    }
                }
                PathOp::Close => self.ops.push(3),
            }
        }
    }

    /// A face loaded from bytes (a declared `font`) has no file for Android's
    /// `Font`: its bytes are written once to `$HOME/.exact-fonts/`, named by
    /// their hash, and that file stands in.
    fn face_file(&mut self, font: &parley::FontData) -> Option<(Arc<str>, u32)> {
        let blob = font.data.id();
        if let Some(path) = self.face_files.get(&blob) {
            return path.clone().map(|p| (p, font.index));
        }
        let bytes = font.data.data();
        let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        });
        let dir = std::path::Path::new(&std::env::var("HOME").unwrap_or_else(|_| "/tmp".into()))
            .join(".exact-fonts");
        let path = dir.join(format!("{hash:016x}.ttf"));
        let ok = path.exists()
            || (std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&path, bytes).is_ok());
        let path: Option<Arc<str>> = ok.then(|| Arc::from(path.to_string_lossy().as_ref()));
        self.face_files.insert(blob, path.clone());
        path.map(|p| (p, font.index))
    }

    /// Length, then UTF-8 bytes padded to whole words.
    fn string(&mut self, s: &str) {
        let bytes = s.as_bytes();
        self.ops.push(bytes.len() as u32);
        for chunk in bytes.chunks(4) {
            let mut w = [0u8; 4];
            w[..chunk.len()].copy_from_slice(chunk);
            self.ops.push(u32::from_le_bytes(w));
        }
    }
}

impl Backend for Recorder {
    fn name(&self) -> &'static str {
        "canvas"
    }

    fn begin(&mut self, width: f32, height: f32, scale: f32) {
        self.direct = stream::Direct {
            size: (width, height),
            ..Default::default()
        };
        self.scale = scale;
        self.ops.clear();
        self.matrix = None;
        self.planes.clear();
        self.clips.clear();
        self.origin = (0.0, 0.0);
        self.row = None;
        self.groups.clear();
        self.slot = None;
        self.again = None;
        self.slot_sets.clear();
        self.layers.begin();
        self.recorded = None;
        self.page_area = 0.0;
        GROUPS.with(|g| g.borrow_mut().clear());
        self.frames += 1;
        self.filter_frame();
        // Pictures the presenter dropped, and those not drawn for a while
        // that the reader copied: its copy goes, and is sent again when it
        // draws again. Kept rows hold their own reference.
        let frames = self.frames;
        let dead: Vec<(usize, u32)> = self
            .images
            .iter()
            .filter(|(_, (_, weak, used))| {
                !weak.alive() || (frames - used > self.idle && !weak.shared())
            })
            .map(|(k, (id, _, _))| (*k, *id))
            .collect();
        for (k, id) in dead {
            self.images.remove(&k);
            self.ops.extend([IMAGE_FREE, id]);
            with_pending(|p| p.remove(&id));
        }
    }

    fn fill(&mut self, s: &Shape, color: [u8; 4], ts: Transform) {
        if s.rect.2 <= 0.0 || s.rect.3 <= 0.0 || color[3] == 0 {
            return;
        }
        let bounds = self.on_page(s.rect, ts);
        if self.culled(bounds) {
            return;
        }
        self.need(bounds);
        self.transform(ts);
        self.ops.extend([RRECT, Self::color(color)]);
        self.rect_radii(s);
    }

    fn fill_gradient(&mut self, s: &Shape, g: &GradientPaint, ts: Transform) {
        self.gradient_rect(s, g, ts);
    }

    fn fill_border(&mut self, part: &BorderFill, ts: Transform) {
        let bounds = path_bounds(&part.region).and_then(|b| self.on_page(b, ts));
        if self.culled(bounds) {
            return;
        }
        self.need(bounds);
        self.transform(ts);
        if let (Some(((o, or), (i, ir))), None) = (&part.ring, &part.clip) {
            self.ops.extend([RING, Self::color(part.color)]);
            for v in [o.0, o.1, o.2, o.3] {
                self.f(v);
            }
            for (x, y) in or {
                self.f(*x);
                self.f(*y);
            }
            for v in [i.0, i.1, i.2, i.3] {
                self.f(v);
            }
            for (x, y) in ir {
                self.f(*x);
                self.f(*y);
            }
            return;
        }
        if let Some(clip) = &part.clip {
            self.ops.extend([CLIP_PATH, 0]);
            self.path(clip);
        }
        if let Some(ring) = &part.ring_clip {
            self.ops.extend([CLIP_PATH, 1]);
            self.path(ring);
        }
        self.ops.extend([PATH, Self::color(part.color), 1]);
        self.path(&part.region);
        for _ in 0..usize::from(part.clip.is_some()) + usize::from(part.ring_clip.is_some()) {
            self.ops.push(RESTORE);
        }
    }

    fn image(
        &mut self,
        image: &Arc<Bitmap>,
        dst: Rect4,
        clips: &[Shape],
        ts: Transform,
        tint: Option<[u8; 4]>,
        rendering: exact_kernel::ImageRendering,
    ) {
        if dst.2 <= 0.0 || dst.3 <= 0.0 {
            return;
        }
        self.picture(
            &Picture::Bitmap(image.clone()),
            dst,
            clips,
            ts,
            tint,
            rendering,
        );
    }

    fn blurred_shadow(
        &mut self,
        shape: &Shape,
        color: [u8; 4],
        sigma: f32,
        outer: &Shape,
        ts: Transform,
    ) -> bool {
        self.shadow(shape, color, sigma, outer, ts)
    }

    fn push_filter(
        &mut self,
        primitives: &[exact_kernel::svg::filter::Primitive],
        region: Rect4,
        ts: Transform,
    ) -> bool {
        self.filter_open(primitives, region, ts)
    }

    fn pop_filter(&mut self) {
        self.filter_close();
    }

    fn backdrop_filter(
        &mut self,
        shape: &Shape,
        filter: &exact_kernel::style::BackdropFilter,
        ts: Transform,
    ) {
        // What is beneath is what the reader already drew in this row; it
        // filters that, clipped to the shape (LLP 1053.000 D2).
        if filter.is_none() || shape.rect.2 <= 0.0 || shape.rect.3 <= 0.0 {
            return;
        }
        let bounds = self.on_page(shape.rect, ts);
        if self.culled(bounds) {
            return;
        }
        self.need(bounds);
        self.transform(ts);
        self.direct.backdrop = true;
        self.ops.push(BACKDROP);
        self.ops.push(filter.0.len() as u32);
        for op in &filter.0 {
            let (kind, amount) = match op {
                exact_kernel::style::BackdropOp::Blur(n) => (0, *n),
                exact_kernel::style::BackdropOp::Saturate(n) => (1, *n),
            };
            self.ops.push(kind);
            self.f(amount);
        }
        self.rect_radii(shape);
    }

    fn native(
        &mut self,
        id: ViewId,
        kind: crate::paint::NativeKind,
        shape: &Shape,
        ts: Transform,
        props: &str,
        direct: bool,
    ) {
        self.native_element(id, kind, shape, ts, props, direct);
    }

    fn boxless_audio(&mut self, id: ViewId, props: &str) {
        self.transform(Transform::identity());
        let empty = Shape::rect((0., 0., 0., 0.));
        self.record_native(id, crate::paint::NativeKind::Video, &empty, props);
    }

    fn held(&mut self, id: ViewId, kind: crate::paint::NativeKind, props: &str) {
        self.record_held(id, kind, props);
    }

    fn canvas(&mut self, pixels: &Arc<Pixmap>, dst: Rect4, clips: &[Shape], ts: Transform) {
        // A canvas is drawn by the presenter into pixels (Canvas 2D in Rust);
        // the reader shows them as a picture, sent again when they change.
        if dst.2 <= 0.0 || dst.3 <= 0.0 || pixels.width() == 0 || pixels.height() == 0 {
            return;
        }
        self.picture(
            &Picture::Canvas(pixels.clone()),
            dst,
            clips,
            ts,
            None,
            exact_kernel::ImageRendering::Auto,
        );
    }

    /// A picture the paint walk rasterised itself (an SVG filter, a text
    /// shadow or stroke, `background-clip: text`), placed as a canvas's is.
    /// The stream has no blend, so a blended island draws over what is below
    /// it, and says so once (LLP 1159.000 D1).
    fn supports_island_image(&self) -> bool {
        true
    }

    fn supports_blend(&self) -> bool {
        false
    }

    fn island_image(&mut self, pixels: Arc<Pixmap>, dst: Rect4, ts: Transform, mode: u8) {
        if mode != 0 {
            undrawn("`mix-blend-mode` with a backdrop outside its SVG; put the backdrop inside the same SVG or Canvas 2D surface");
        }
        self.canvas(&pixels, dst, &[], ts);
    }

    /// A canvas child its surface placed (`paint/placed.rs`), already warped.
    fn surface_image(&mut self, pixels: Arc<Pixmap>, dst: Rect4) {
        self.canvas(&pixels, dst, &[], Transform::identity());
    }

    fn text(
        &mut self,
        text: &mut TextEngine,
        paragraph: &Paragraph,
        palette: &[RunPaint],
        origin: (f32, f32),
        ts: Transform,
    ) {
        self.glyphs(text, paragraph, palette, origin, ts);
    }

    fn text_blur(&mut self, sigma: f32) {
        self.blur = sigma;
    }

    fn svg_path(&mut self, s: &crate::paint::SvgPaint<'_>, ts: Transform) {
        self.svg_shape(s, ts);
    }

    fn push_clip(&mut self, s: &Shape, ts: Transform) {
        self.clip_push(s, ts);
    }

    fn push_css_clip(&mut self, path: &exact_kernel::clip::ClipPath, ts: Transform) -> bool {
        self.css_clip(path, ts)
    }

    fn push_svg_clip(&mut self, clip: &exact_kernel::svg::scene::Clip, ts: Transform) -> usize {
        self.svg_clip(clip, ts)
    }

    fn push_mask(&mut self, _shape: &Shape, _ts: Transform) {
        self.push_opacity(1.0);
    }

    fn pop_mask(&mut self, shape: &Shape, mask: &Result<GradientPaint, [u8; 4]>, ts: Transform) {
        self.mask_end(shape, mask, ts);
    }

    fn pop_clip(&mut self) {
        self.clip_pop();
    }

    fn push_opacity(&mut self, alpha: f32) {
        self.direct.isolation += 1;
        // A layer's bounds are unknown here: every pending clip applies to it.
        self.need(None);
        self.ops.push(LAYER);
        self.f(alpha);
    }

    fn pop_opacity(&mut self) {
        self.direct.isolation = self.direct.isolation.saturating_sub(1);
        self.ops.push(RESTORE);
        // The restore puts back the reader's matrix from before the layer.
        self.matrix = None;
    }

    fn pointer(&mut self, _x: f32, _y: f32) {}

    fn rows(&self) -> bool {
        self.planes.is_empty()
    }
    fn pixel_grid(&self) -> bool {
        true
    }
    fn rows_through(&self) -> bool {
        self.rows()
    }

    fn row_begin(&mut self, id: u32, origin: (f32, f32), previous: Option<u32>) {
        self.shared_row_begin();
        self.row = Some(RowRecording {
            clips: std::mem::take(&mut self.clips),
            matrix: self.matrix.take(),
            at: self.ops.len(),
            id,
            previous,
            images: Vec::new(),
            slots: Vec::new(),
            filtered: false,
            area: 0.0,
        });
        self.origin = (origin.0 - ROW_PAD, origin.1 - ROW_PAD);
        self.ops
            .extend([ROW_BEGIN, id, previous.unwrap_or(0), 0, 0, 0]);
    }

    fn row_end(&mut self, bounds: Rect4) -> u32 {
        let Some(RowRecording {
            clips,
            matrix,
            at,
            id,
            previous,
            images,
            slots,
            filtered,
            area,
        }) = self.row.take()
        else {
            return 0;
        };
        // The reader's node reaches from the origin to the far edge of what
        // the row covers; a row that recorded nothing (a list's spacer for
        // the rows it has not mounted, a million px tall) covers nothing.
        let s = self.scale;
        let (w, h) = if self.ops.len() == at + 6 {
            (1.0, 1.0)
        } else {
            (bounds.0 + bounds.2 + ROW_PAD, bounds.1 + bounds.3 + ROW_PAD)
        };
        self.ops[at + 3] = (w.max(1.0) * s).to_bits();
        self.ops[at + 4] = (h.max(1.0) * s).to_bits();
        // The node cannot reach further left or up than the pad: a filter that
        // does is drawn unclipped (LLP 1172.023.001 D1).
        if filtered && (bounds.0 < -ROW_PAD || bounds.1 < -ROW_PAD) {
            self.ops[at + 2] |= UNCLIPPED;
        }
        self.ops.push(ROW_END);
        self.ops[at + 5] = (self.ops.len() - at - 6) as u32;
        self.clips = clips;
        self.matrix = matrix;
        self.origin = (0.0, 0.0);
        // Size and body: the same as the row's last recording, the reader's
        // node for it stands.
        let body = &self.ops[at + 3..];
        let mut sets = std::mem::take(&mut self.slot_sets);
        sets.append(&mut self.layers.sets);
        if let Some(old) = previous.filter(|p| self.kept.get(p).is_some_and(|k| k.0[..] == *body)) {
            self.ops.truncate(at);
            self.ops.extend(sets);
            self.kept.get_mut(&old).expect("kept").1 = images;
            self.keep_slots(old, slots);
            self.layers.row_end(old);
            self.shared_row_end(old);
            return old;
        }
        let body = body.to_vec();
        self.kept.insert(id, (body, images));
        if area > 0.0 {
            self.filter_areas.insert(id, area);
        }
        self.keep_slots(id, slots);
        self.recorded = Some((id, at));
        self.ops.extend(sets);
        self.layers.row_end(id);
        self.shared_row_end(id);
        id
    }

    fn slot_begin(&mut self, id: ViewId) {
        self.slot_open(id);
    }

    fn slot_end(&mut self) {
        self.slot_close();
    }

    fn slot_again(&mut self, row: u32, id: ViewId) -> bool {
        self.slot_reopen(row, id)
    }

    fn layer_begin(
        &mut self,
        key: u64,
        ts: Transform,
        pivot: (f32, f32),
        reference: (f32, f32),
        base: [f32; 8],
    ) -> bool {
        // Retained layers animate in page coordinates, outside any projective plane.
        if !self.planes.is_empty() {
            return false;
        }
        self.layer_open(key, ts, pivot, reference, base);
        true
    }

    fn plane_begin(&mut self, matrix: [f32; 9]) -> bool {
        self.plane_open(matrix)
    }

    fn supports_planes(&self) -> bool {
        true
    }

    fn plane_end(&mut self) {
        self.planes.pop();
        self.matrix = None;
    }

    fn layer_recolored(&mut self) {
        self.layers.note_recolored();
    }

    fn layer_end(&mut self) {
        self.layer_close();
    }
    fn shared_frame(&mut self, s: &crate::paint::SharedState) {
        self.shared_state(s);
    }
    fn shared_begin(&mut self, e: &crate::paint::SharedElement<'_>) -> bool {
        self.shared_open(e)
    }
    fn shared_text(&mut self, content: Rect4, transform: Transform) {
        self.shared_content(content, transform);
    }
    fn shared_end(&mut self) {
        self.shared_close();
    }
    fn row_reusable(&self, id: u32, _: (f32, f32)) -> bool {
        self.shared_row_reusable(id)
    }

    fn row_culled(&self, bounds: Rect4) -> bool {
        // A scroller's rows all draw so a move needs no paint, unless its
        // clips leave nothing (a page out of view): no move shows them.
        match self.groups.last() {
            None => self.culled(Some(bounds)),
            Some(_) => self.clipped_out(),
        }
    }

    fn can_group(&self) -> bool {
        self.row.is_none()
            && self.layers.unlayered()
            && !self.shared.opened()
            && self.slot.is_none()
            && self.again.is_none()
    }

    fn group_begin(&mut self, id: ViewId, scroll: (f32, f32)) {
        // The clips around the rows stay where they are when the rows move:
        // written before the group, never inside it.
        if !self.clips.is_empty() {
            self.materialize(self.clips.len() - 1);
        }
        self.groups.push((id, self.clips.len()));
        self.ops.extend([GROUP_BEGIN, id]);
        // The group records on a fresh Canvas, independently of the outer matrix.
        self.matrix = None;
        GROUPS.with(|g| g.borrow_mut().push((id, scroll)));
    }

    fn group_end(&mut self) {
        self.groups.pop();
        self.ops.push(GROUP_END);
        // The reader returns to the outer Canvas, whose matrix may differ.
        self.matrix = None;
    }

    fn row_draw(&mut self, id: u32, origin: (f32, f32), bounds: Rect4) {
        self.row_shown(id, bounds);
        let s = self.scale;
        self.ops.extend([ROW_DRAW, id]);
        // The row's origin on a whole pixel, where its frame and the scroll
        // have it but for a float's last bits: the reader draws a kept row
        // there, and its text again from Skia's cache only a whole number of
        // pixels from where it was drawn. One a transform put between pixels
        // (a centred dialog, a route in flight) stays there with its box.
        let whole = |v: f32| match (v * s).round() {
            r if (v * s - r).abs() < 1.0 / 64.0 => r,
            _ => v * s,
        };
        self.f(whole(origin.0) - ROW_PAD * s);
        self.f(whole(origin.1) - ROW_PAD * s);
    }

    fn row_draw_through(&mut self, id: u32, ts: Transform, bounds: Rect4) {
        self.row_shown(id, crate::paint::bbox(ts, bounds));
        // The reader's node is in device pixels, its origin `ROW_PAD` above
        // and left of the row's.
        let s = self.scale;
        let pad = (
            ts.sx * ROW_PAD + ts.kx * ROW_PAD,
            ts.ky * ROW_PAD + ts.sy * ROW_PAD,
        );
        self.ops.extend([ROW_DRAW_THROUGH, id]);
        for v in [ts.sx, ts.ky, ts.kx, ts.sy] {
            self.f(v);
        }
        self.f((ts.tx - pad.0) * s);
        self.f((ts.ty - pad.1) * s);
    }

    fn row_free(&mut self, id: u32) {
        self.kept.remove(&id);
        self.filter_free(id);
        self.slot_contexts.remove(&id);
        self.layers.row_free(id);
        self.shared.rows.remove(&id);
        self.freed_rows.push(id);
    }

    fn finish(&mut self) -> Result<Pixmap, String> {
        self.finish_stream()
    }
}

/// The presenter on the Android main thread, painting through [`Recorder`].
#[cfg(target_os = "android")]
pub struct CanvasHost<D: DataSource> {
    p: Presenter<D>,
    started: std::time::Instant,
    scale: f32,
    viewport: (f32, f32),
    /// The last paint: what it showed besides scroll offsets, the offsets,
    /// and its scrollers with the offsets their rows were drawn at.
    painted: Option<scroll::Painted>,
    /// Frames since the last paint that moved it instead, and when the
    /// last of them was (ms).
    moved: u32,
    moved_at: f64,
    /// When the last scroll step came, whether a pass waits for more,
    /// whether the last pass left rows to build, whether it led, and whether
    /// a lead's rows are still to retire.
    scrolled_at: f64,
    waiting: bool,
    leftover: bool,
    led: bool,
    settling: bool,
    /// A touch began or ended: paint the next frame.
    force: bool,
    /// Scroll deferral state across `frame`, `requests`, `refine`, and input
    /// (`scroll::ScrollHold`). Only active once the reader calls `refine` (`prefetching`).
    scroll_hold: scroll::ScrollHold,
    input_clock: crate::presenter::InputClock,
    prefetching: bool,
    /// The kernel epoch a collection pass left, when nothing else changed
    /// since the paint: rows mounted or retired out of view, which the next
    /// paint (at most [`MOVES`] frames on) shows; until then frames move.
    quiet: Option<u64>,
    /// Frames that may move before one paints (`EXACT_MOVES`, else
    /// [`MOVES`]); 1000 or more also leaves the last move standing, to check
    /// a moved frame against a painted one.
    moves: u32,
    /// The feed's travel, and the frame (a count of `moved`) by which a
    /// paint must show rows a pass mounted out of view ([`crate::travel`]).
    travel: crate::travel::Travel,
    /// Scratch for a pass's row count ([`CanvasHost::refine_slice`]).
    rows_before: Vec<(ViewId, u64)>,
    rows_after: Vec<(ViewId, u64)>,
    paint_by: Option<u32>,
    /// The reader takes layers' tracks after a move (`EXACT_MOVE_TRACKS=1`,
    /// which its launcher sets): a row that comes into view then starts its
    /// animations without a paint, and a paint is owed only by the frame
    /// rows mounted out of view can first show ([`CanvasHost::unhurried`]).
    move_tracks: bool,
    /// The last pass was a slice: it may have left rows of its window unbuilt.
    sliced: bool,
    /// A GPU canvas wants another frame (Android: they present each frame).
    surfaces: bool,
    /// GPU canvases wait for the host's own thread: it booted on another
    /// ([`CanvasHost::set_borrowed`]), and a GPU module is the thread's that
    /// loads it.
    borrowed: bool,
    /// The frame that makes the canvases a booting thread left is owed.
    owed_surfaces: bool,
    /// The monotonic clock at `started` (ns), and what the reader was sent
    /// of it and of each live layer's keyframes.
    origin_ns: i64,
    tracks: tracks::Tracks,
    /// The scroller [`CanvasHost::scroll`] moves, and a finger last did.
    feed: Option<ViewId>,
    /// Whether the windows' lead is back after the first frame (and after
    /// a touch's response).
    lead: bool,
    /// A frame has painted. Not `painted`, which is `None` while anything
    /// moves (a transition): the lead and the canvases a first frame or a
    /// touch left must not wait on that, or `next_due` asks for a turn at
    /// once until the motion ends.
    painted_once: bool,
    /// The last frame left its GPU canvases for a device still being made.
    gpu_waiting: bool,
    /// A touch came: until its frame is out, collection passes build only
    /// the rows that show (a slice of 0); the lead follows that frame.
    responding: bool,
    /// The kernel's layout stamp when the reader was last told where its
    /// scrollers are: `None` from a paint or a new reader until it is told.
    told: Option<(u64, u64, u64)>,
    /// The reader's window and what it was last told to draw around the page.
    shell: device::Shell,
    /// Pictures the reader will report presented (LLP 1003.001 D9), by token.
    presents: present::Pictures,
    launch: crate::launch_marks::LaunchMarks,
}

/// At most this many frames move the last paint before one paints again:
/// what it leaves stale (boxes, hits, which pictures show) stays this fresh.
#[cfg(target_os = "android")]
const MOVES: u32 = 30;
/// The same, once rows have mounted out of view since the last paint, where
/// the frame they can first show is not known ([`CanvasHost::unhurried`]).
#[cfg(target_os = "android")]
const MOVES_MOUNTED: u32 = 6;

#[cfg(target_os = "android")]
impl<D: DataSource + Default> CanvasHost<D> {
    /// End any deferred scroll turn so non-scroll input pumps and tells the shell.
    pub(super) fn end_scroll(&mut self) {
        self.scroll_hold.end();
    }

    /// One turn: the presenter's work, then a recording when anything
    /// changed. `Some` is the new op stream (valid until the next call).
    pub fn frame(&mut self, vsync: bool) -> Option<Vec<u32>> {
        self.p.timer_visibility(false);
        // After the first frame: the windows' lead, realized off the frame.
        if self.painted_once && !self.lead && !self.responding {
            self.lead = true;
            exact_runner::set_lead_scale(1.0);
            self.p.refine_deferred(true);
        }
        let now = self.now();
        let p = &mut self.p;
        let _frame = Section::begin(c"exact frame");
        p.hold_collections(self.scroll_hold.holding_collections());
        let frame = self.frame_held(now, vsync);
        self.p.hold_collections(false);
        if std::mem::take(&mut self.responding) {
            self.p.slice_collections(self.feed, None, 0.0);
        }
        frame
    }

    fn frame_held(&mut self, now: f64, vsync: bool) -> Option<Vec<u32>> {
        // A frame a scroll step asks for: replies and pictures arrive through
        // [`CanvasHost::poll`] when their fds wake, so this one skips them.
        let quick = self.scroll_hold.quick();
        let p = &mut self.p;
        p.tick_development(); // a quick frame too: a due dev poll waits on none
        if !quick {
            if let Some(e) = p.pump(now) {
                eprintln!("exact: {e}");
            }
            p.poll_update();
            p.poll_development(D::default); // the dev loop's, as on the Linux display
            p.run_commands(D::default);
            p.hatch_turn();
            if let Some(e) = p.follow_local_offset() {
                eprintln!("exact: {e}");
            }
        }
        // The presenter's clock: the runner's frame tasks and timers, and
        // the hatches' tickets and `after`s.
        if let Some(e) = p.reader_clock(now, agent::clock(p).is_none(), vsync) {
            eprintln!("exact: {e}");
        }
        if quick {
            // A picture a timer's source change took from the cache sends its
            // load now: a turn is owed for it, and no image fd wakes.
            p.deliver_image_loads();
        } else {
            p.poll_images();
            // The pump may have drained the wake of a data source that finished loading.
            if p.module_pending() {
                p.first_pixel();
            }
        }
        if !quick && self.p.dirty() {
            self.fit();
        }
        // Every attached GPU canvas (none: at once); a canvas with nothing
        // new draws nothing.
        {
            let _s = Section::begin(c"exact surfaces");
            // GPU canvases follow the tree (made, bound, given their
            // assets) outside a scroll's frame, as the Linux loop does.
            // `lead` turns on at the frame after the first paint.
            // The GPU device still being made (on its own thread, since boot):
            // the canvases wait a frame rather than this thread waiting for it.
            self.gpu_waiting = crate::surfaces::gpu_device_pending();
            if self.borrowed || !self.lead || self.gpu_waiting {
                // On a booting thread, or the first frame: the canvases come
                // with the next frame (made then, as a picture arrives after
                // first content, not before it).
                self.owed_surfaces = true;
            } else {
                self.owed_surfaces = false;
                if !quick {
                    self.p.sync_surfaces();
                }
                self.surfaces = self
                    .p
                    .render_surfaces(now, vsync || agent::clock(&self.p).is_some());
                self.p.sync_canvas_views();
            }
        }

        if let Some(mut shift) = self.shift(now, false) {
            // A play that changed since the last stream (a row that came
            // into view starts its animations): its layer's tracks go with
            // the move, where the reader takes them there.
            if self.move_tracks && self.p.host().lowered_epoch() != self.tracks.epoch {
                self.tracks.send(&self.p, self.origin_ns, &mut shift);
            }
            return Some(shift);
        }
        if !self.p.dirty() && !self.owed_at(now) {
            return None;
        }
        let p = &mut self.p;
        let frame = {
            let _paint = Section::begin(c"exact paint");
            p.display_frame()
        }?;
        p.display_complete(&frame);
        let wanted = p.present_wanted() || !self.launch.done();
        if !self.launch.done() {
            self.launch.recorded();
        }
        self.presents.painted(
            frame.carried(),
            wanted,
            !self.launch.done()
                && !p.module_pending()
                && crate::launch_marks::items(&p.host().runner().outstanding()).is_empty(),
        );
        if p.module_pending() {
            p.first_pixel();
        }
        p.update_launched();
        self.painted_once = true;
        self.painted = scroll::Painted::capture(p);
        self.told = None;
        self.moved = 0;
        self.paint_by = None;
        self.force = false;
        self.quiet = None;
        let mut ops = FINISHED.with(|f| f.borrow_mut().take())?;
        self.tracks.send(&self.p, self.origin_ns, &mut ops);
        Some(ops)
    }

    /// Drain the wakes (executor replies, decoded images, the update store's
    /// line) without painting; whether a frame is now wanted.
    pub fn poll(&mut self) -> bool {
        self.scroll_hold.poll();
        let now = self.now();
        if let Some(e) = self.p.pump(now) {
            eprintln!("exact: {e}");
        }
        #[cfg(target_os = "android")]
        if agent::clock(&self.p).is_none() && self.p.has_pending_window_canvas() {
            self.surfaces = true;
        }
        // Read on an idle screen too, or its level-triggered descriptor
        // wakes the looper forever (LLP 1030.006 D5); a line asks for a
        // turn, which applies an `immediate` activation it staged.
        let updated = self.p.poll_update();
        self.p.poll_development(D::default);
        self.p.run_commands(D::default);
        self.p.poll_images();
        // The executor fd also wakes when a data source finishes loading.
        if self.p.module_pending() {
            self.p.first_pixel();
        }
        updated || self.animating(false)
    }
    /// Whether more work is wanted, or only work that must wait for vsync.
    pub fn animating(&self, vsync_only: bool) -> bool {
        if vsync_only {
            return agent::clock(&self.p).is_none()
                && (self.surfaces || self.p.wants_frames() || crate::surfaces::sensors::waiting());
        }
        self.p.dirty()
            || self.p.scroll_end_due().is_some_and(|due| due <= self.now())
            || self.p.needs_animation_frame()
            || self.p.wants_frames()
            // An act a hatch's moment queued runs at the next turn.
            || self.p.hatch_in_flight() > 0
            || self.surfaces
            || crate::surfaces::sensors::waiting()
    }

    fn owed_at(&self, now: f64) -> bool {
        self.moved > 0 && self.moves < 1000 && now - self.moved_at >= 12.0
    }

    fn shift(&mut self, at: f64, reader_only: bool) -> Option<Vec<u32>> {
        let p = &self.p;
        // Rows mounted out of view since the paint (a quiet epoch) show at the
        // next one, so it comes sooner: they may scroll in within a quarter
        // second.
        let limit = if self.quiet.is_some() && !self.unhurried() {
            self.moves.min(MOVES_MOUNTED)
        } else {
            self.moves
        }
        .min(self.paint_by.unwrap_or(u32::MAX));
        if p.brush.gpu_canvases.values().any(|direct| *direct) || p.has_window_canvases() {
            return None;
        }
        if !p.dirty() || self.force || self.moved >= limit {
            return None;
        }
        let ops = self
            .painted
            .as_ref()?
            .shift(&mut self.p, self.quiet, self.scale, reader_only)?;
        self.moved += 1;
        self.moved_at = at;
        Some(ops)
    }

    /// Whether this host runs, for now, on a thread that only boots it: its
    /// GPU canvases wait (see `canvas_jni!`'s `startAsync`). Clearing it
    /// owes a frame.
    pub fn set_borrowed(&mut self, borrowed: bool) {
        if self.borrowed && !borrowed {
            self.force = true;
            self.owed_surfaces = true;
        }
        self.borrowed = borrowed;
    }

    /// Its session's roles as this thread's, or (`false`) no longer: a host
    /// handed between threads (`startAsync`'s boot thread to the one that
    /// runs it) leaves one and takes the other (LLP 1121 stage 5).
    pub fn roles_here(&mut self, here: bool) {
        let runner = self.p.host_mut().runner_mut();
        if here {
            // A reload on this thread boots a runner that awaits its present too.
            present::await_present();
            runner.install_roles();
        } else {
            runner.uninstall_roles();
        }
    }

    /// Milliseconds until the next timer or sampled motion edge, if any.
    pub fn next_due(&self) -> Option<f64> {
        // The windows' lead is owed a turn as soon as the first frame is out,
        // and the GPU canvases a booting thread left.
        if self.owed_surfaces && self.gpu_waiting && self.lead {
            // Asked again in a few ms, not at once: a turn now would only find
            // the device still being made.
            return Some(4.0);
        }
        if (self.painted_once && !self.lead) || self.owed_surfaces {
            return Some(0.0);
        }
        let due = self.settle_due(self.p.turn_due_ms(self.now()));
        match (due, self.launch.timeout_ms()) {
            (Some(due), Some(launch)) => Some(due.min(f64::from(launch))),
            (None, Some(launch)) => Some(f64::from(launch)),
            (due, None) => due,
        }
    }

    /// The descriptors that wake the presenter (executor replies, decoded images).
    pub fn fds(&self) -> [i32; 2] {
        [self.p.executor_fd(), self.p.image_fd()]
    }

    /// The update store's completion descriptor, or -1 with no store: last
    /// in `Native.fds`, after the acquire descriptor (LLP 1030.006 D5).
    pub fn update_fd(&self) -> i32 {
        self.p.update_fd().unwrap_or(-1)
    }

    /// A picture announced by `IMAGE_DEF`, once (premultiplied RGBA rows).
    pub fn image(id: u32) -> Option<Picture> {
        image(id)
    }
}

/// The pictures announced and not yet fetched: id, width, height.
pub fn pending_pictures() -> Vec<[u32; 3]> {
    with_pending(|p| {
        p.iter()
            .map(|(id, p)| [*id, p.width(), p.height()])
            .collect()
    })
}

/// A picture announced by `IMAGE_DEF`, once (premultiplied RGBA rows).
#[cfg(any(target_os = "android", test))]
pub(crate) fn image(id: u32) -> Option<Picture> {
    with_pending(|p| p.remove(&id))
}
