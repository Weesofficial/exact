//! Fixed declarations are shared by every mount of their plan node. An operation names
//! its reader directly, so a product links only the readers its declarations use.
use crate::sites::node_bindings;
use crate::{Declaration, StyleLink};
use alloc::collections::BTreeMap;
use alloc::{boxed::Box, string::String, vec::Vec};
use core::cell::{Cell, OnceCell, RefCell};
use core::convert::identity;
use exact_core::scene_delta::{Field, TextNode};
use exact_core::{CoreFault, CoreSession, SlotId};
use exact_plan::{BindingKind, BindingsRow, NodesId, Plan, Value};

pub use crate::paint_field::PaintField;

pub fn field(name: &str) -> Option<PaintField> {
    crate::paint_field::field::<{ cfg!(any(not(exact_core_product), exact_vectors)) }>(name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintValue {
    None,
    Current,
    Pair([u32; 2]),
    /// A role's pair where the platform draws that role in the accent.
    Accent([u32; 2]),
    Origin([u32; 2], u8),
    Rotation([u32; 3], u32),
    Fit(u32),
    Index(Option<i32>),
    Opacity(u32),
    Role(u8),
    Points(u32),
    Em(u32),
    Rem(u32),
    Percent(u32),
}

pub const IDENTITY_ROTATION: ([f32; 3], f32) = ([0., 0., 1.], 0.);

/// A zero angle establishes a stacking context (CSS Transforms 2).
/// A value of `none` removes that context and resets the gesture angle.
#[derive(Clone, Copy)]
pub enum Rotation {
    Clear,
    Axis([f32; 3], f32),
}

impl Rotation {
    pub fn transform(self) -> ([f32; 3], f32) {
        match self {
            Self::Clear => IDENTITY_ROTATION,
            Self::Axis(axis, angle) => (axis, angle),
        }
    }
}

pub fn rotates(b: &BindingsRow) -> bool {
    use crate::vocab::StyleId;
    b.kind == BindingKind::Style
        && (b.id == StyleId::Rotate as u16 || b.id == StyleId::RotateAxis as u16)
}

fn degrees(n: f64) -> Option<f32> {
    let angle = n as f32;
    angle.is_finite().then_some(angle)
}

pub fn rotation(value: &Value) -> Option<([f32; 3], f32)> {
    match value {
        Value::Number(n) => Some((IDENTITY_ROTATION.0, degrees(*n)?)),
        _ => exact_schema::rotation::parse(value.as_str()?),
    }
}

#[path = "shadows.rs"]
mod shadows;
pub use shadows::{ShadowColour, ShadowLayer, ShadowList};

#[path = "motion.rs"]
mod motion;
pub use motion::{
    press_opacity_active, press_scale_active, AnimEasing, AnimEntry, AnimList, AnimStop,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Current,
    Pair([u32; 2]),
    Role(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorColor {
    None,
    Current,
    Pair([u32; 2]),
    Role(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeColor {
    Role(u8),
    Auto,
    Inherit,
    Pair([u32; 2]),
}

/// Only declarations at this node. A pair is selected in the consuming view's scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColourScope {
    pub dark: Option<bool>,
    pub accent: ScopeColor,
    pub caret: ScopeColor,
}

impl PaintInputs<'_> {
    pub fn colour_scope(&self) -> Option<ColourScope> {
        let dark = match self.color_scheme {
            Some(1) => Some(false),
            Some(2) => Some(true),
            _ => None,
        };
        let accent = self.accent_color.unwrap_or(ScopeColor::Inherit);
        let caret = self.caret_color.unwrap_or(ScopeColor::Inherit);
        let scoped =
            dark.is_some() || accent != ScopeColor::Inherit || caret != ScopeColor::Inherit;
        scoped.then_some(ColourScope {
            dark,
            accent,
            caret,
        })
    }
}

/// One to three light/dark RGBA pairs and their optional one-based platform roles.
/// The linked declaration owns the storage, shared by repeated mounts.
pub type Palette = alloc::sync::Arc<[[u32; 3]]>;

/// Baked direction components as binary32 and the two resolved stop lists.
/// A repeated mount shares both lists with its declaration.
#[derive(Debug, PartialEq, Eq)]
pub struct LinearFill {
    pub axis: [u32; 2],
    pub corner: bool,
    pub ramps: [alloc::boxed::Box<[[u32; 2]]>; 2],
}

pub type Gradient = alloc::sync::Arc<LinearFill>;

#[derive(Default)]
pub struct PaintInputs<'a> {
    pub shadows: &'a [ShadowLayer],
    pub background: [u32; 2],
    pub gradient: Option<Gradient>,
    /// One plus the schema colour role of the background and each physical side.
    pub roles: [u8; 5],
    pub borders: [Option<[u32; 2]>; 4],
    /// Accent marks for the background, then each physical side.
    #[cfg(exact_native)]
    pub accent: u8,
    /// Zero for an absent declaration, otherwise one plus the schema enum.
    pub object_fit: u32,
    pub press_haptic: u32,
    pub foreground_blur: Option<f32>,
    pub symbol_rendering: u32,
    pub symbol_palette: Option<Palette>,
    pub tint: Option<Tint>,
    pub corners: [[f32; 2]; 4],
    pub corners_written: bool,
    pub placeholder: Option<[u32; 2]>,
    pub z_index: Option<i32>,
    pub opacity: Option<f32>,
    pub fill: Option<VectorColor>,
    pub stroke: Option<VectorColor>,
    /// Radius, stroke width, stroke opacity, cx, cy, x, y, rx and ry, in field order.
    #[cfg(any(not(exact_core_product), exact_vectors))]
    pub vector_metrics: [f32; 9],
    pub translate: Option<[f32; 2]>,
    pub translate_percent: Option<[f32; 2]>,
    pub translate_z: Option<f32>,
    pub scale: Option<f32>,
    pub rotation: Option<Rotation>,
    /// An authored none cancels playback without discarding the latest pose.
    pub skip_transition: [bool; 2],
    #[cfg(not(exact_core_no_std))]
    pub transition: Option<&'a crate::presentation::CssList>,
    /// The duration a mount's layout choice selects, in seconds.
    pub layout_duration: Option<f32>,
    /// Position of the authored pivot relative to the centre of the mounted box.
    pub scale_origin: Option<[f32; 2]>,
    pub color_scheme: Option<u8>,
    pub accent_color: Option<ScopeColor>,
    pub caret_color: Option<ScopeColor>,
    pub glass_tint: Option<[u32; 2]>,
    pub press_opacity: Option<f32>,
    pub press_opacity_to: Option<f32>,
    pub press_scale: Option<f32>,
    pub press_background_color: Option<[u32; 2]>,
    /// Enter and exit tracks borrow the selected operation, including dynamic choices.
    pub animations: [&'a [AnimEntry]; 2],
    pub scroll_edge_effect: u16,
    pub scroll_edge_hidden: u8,
}

impl PaintInputs<'_> {
    pub fn symbol(&self, kind: u32) -> (u32, &[[u32; 3]]) {
        if kind != 2 {
            return (0, &[]);
        }
        let palette = (self.symbol_rendering == exact_schema::SymbolRendering::Palette as u32)
            .then(|| self.symbol_palette.as_deref())
            .flatten()
            .unwrap_or_default();
        (self.symbol_rendering, palette)
    }
}

#[derive(Clone, Copy)]
struct Basis<'a> {
    core: &'a CoreSession,
    size: [f32; 2],
    row: &'a TextNode,
}
type Apply = fn(&mut PaintInputs, [u32; 2], [u32; 2], Basis);

/// A product's typed literal and its selected reader.
#[derive(Clone, Copy, Debug)]
pub struct PaintOp {
    pub field: PaintField,
    pub value: PaintValue,
    apply: Apply,
}

impl PartialEq for PaintOp {
    fn eq(&self, other: &Self) -> bool {
        self.field == other.field && self.value == other.value
    }
}
impl Eq for PaintOp {}

// A scalar constructor pairs its representation with the one field writer
// selected by the product. Decoding happens without a property switch.
macro_rules! scalar {
    ($name:ident, $field:ident, $value:ident, $decode:expr) => {
        scalar!($name => $name, $field, $value, $decode);
    };
    ($fn:ident => $out:ident, $field:ident, $value:ident, $decode:expr) => {
        pub fn $fn(bits: u32) -> Self {
            Self::new(
                PaintField::$field,
                PaintValue::$value(bits),
                |out, [bits, _], _, _| out.$out = ($decode)(bits),
            )
        }
    };
}

macro_rules! pair {
    ($name:ident, $field:ident, $decode:expr) => {
        pub fn $name(pair: [u32; 2]) -> Self {
            Self::new(
                PaintField::$field,
                PaintValue::Pair(pair),
                |out, pair, _, _| out.$name = ($decode)(pair),
            )
        }
    };
}

macro_rules! corner {
    ($name:ident, $value:ident, $apply:expr) => {
        pub fn $name(i: u8, n: u32) -> Self {
            Self::new(PaintField::Corner(i), PaintValue::$value(n), $apply)
        }
    };
}

macro_rules! paint_color {
    ($name:ident, $field:ident, $color:ident $(, $none:ident)?) => {
        pub fn $name(color: $color) -> Self {
            let (value, apply): (PaintValue, Apply) = match color {
                $($color::$none => (PaintValue::None, |p, _, _, _| {
                    p.$name = Some($color::$none)
                }),)?
                $color::Current => (PaintValue::Current, |p, _, _, _| {
                    p.$name = Some($color::Current)
                }),
                $color::Pair(pair) => (PaintValue::Pair(pair), |p, pair, _, _| {
                    p.$name = Some($color::Pair(pair))
                }),
                $color::Role(role) => (PaintValue::Role(role), |p, v, _, _| {
                    p.$name = Some($color::Role(v[0] as u8))
                }),
            };
            Self::new(PaintField::$field, value, apply)
        }
    };
}

fn optional_float(bits: u32) -> Option<f32> {
    Some(f32::from_bits(bits))
}
fn optional_pair(p: [u32; 2]) -> Option<[f32; 2]> {
    Some(p.map(f32::from_bits))
}

impl PaintOp {
    fn new(field: PaintField, value: PaintValue, apply: Apply) -> Self {
        Self {
            field,
            value,
            apply,
        }
    }

    scalar!(opacity, Opacity, Opacity, optional_float);
    scalar!(translate_z, TranslateZ, Points, optional_float);
    scalar!(foreground_blur, ForegroundBlur, Points, optional_float);
    scalar!(scale, Scale, Points, optional_float);
    scalar!(press_opacity, PressOpacity, Opacity, optional_float);
    scalar!(press_opacity_to, PressOpacityTo, Opacity, optional_float);
    scalar!(press_scale, PressScale, Points, optional_float);
    scalar!(layout_duration, Transition, Points, optional_float);
    scalar!(fit => object_fit, ObjectFit, Fit, identity);
    scalar!(symbol_rendering, SymbolRendering, Fit, identity);
    scalar!(press_haptic, PressHaptic, Fit, identity);
    scalar!(scroll_edge_effect, ScrollEdgeEffect, Fit, |n| n as u16);
    scalar!(scroll_edge_hidden, ScrollEdgeHidden, Fit, |n| n as u8);
    scalar!(color_scheme, ColorScheme, Fit, |n| Some(n as u8));

    pub fn z_index(value: Option<i32>) -> Self {
        Self::new(
            PaintField::ZIndex,
            PaintValue::Index(value),
            |out, [bits, present], _, _| out.z_index = (present != 0).then_some(bits as i32),
        )
    }

    #[cfg(any(not(exact_core_product), exact_vectors))]
    pub fn vector_metric(index: u8, bits: u32) -> Self {
        Self::new(
            PaintField::VectorMetric(index),
            PaintValue::Points(bits),
            |out, [bits, _], [i, _], _| out.vector_metrics[i as usize] = f32::from_bits(bits),
        )
    }

    pair!(background, Background, identity);
    pair!(glass_tint, GlassTint, Some);
    pair!(press_background_color, PressBackgroundColor, Some);
    pair!(translate, Translate, optional_pair);
    pair!(translate_percent, TranslatePercent, optional_pair);
    paint_color!(fill, Fill, VectorColor, None);
    paint_color!(stroke, Stroke, VectorColor, None);
    paint_color!(tint, Tint, Tint);

    pub fn border(side: u8, pair: [u32; 2]) -> Self {
        Self::new(
            PaintField::Border(side),
            PaintValue::Pair(pair),
            |o, p, [s, _], _| o.borders[s as usize] = Some(p),
        )
    }
    /// A literal link keeps the pair of a role the platform draws in the accent,
    /// so a host can still follow the tint of the view it paints.
    pub fn accent_background(pair: [u32; 2]) -> Self {
        Self::new(
            PaintField::Background,
            PaintValue::Accent(pair),
            |out, pair, _, _| {
                out.background = pair;
                #[cfg(exact_native)]
                {
                    out.accent |= 1;
                }
            },
        )
    }
    pub fn accent_border(side: u8, pair: [u32; 2]) -> Self {
        Self::new(
            PaintField::Border(side),
            PaintValue::Accent(pair),
            |out, pair, [side, _], _| {
                out.borders[side as usize] = Some(pair);
                #[cfg(exact_native)]
                {
                    out.accent |= 2 << side;
                }
            },
        )
    }
    pub fn border_current(side: u8) -> Self {
        Self::new(
            PaintField::Border(side),
            PaintValue::Current,
            |out, _, [s, _], _| {
                out.borders[s as usize] = None;
                out.roles[s as usize + 1] = 0;
            },
        )
    }
    pub fn role(field: PaintField, role: u8) -> Self {
        Self::new(field, PaintValue::Role(role), |out, d, [s, _], _| {
            out.roles[s as usize] = d[0] as u8
        })
    }
    corner!(points, Points, |out, [n, _], [i, _], _| {
        out.corners[i as usize] = [f32::from_bits(n); 2];
        out.corners_written = true;
    });
    corner!(em, Em, |out, [n, _], [i, _], basis| {
        let font = basis.row.layout.map_or(16., |l| l.text.size(l.font_size));
        out.corners[i as usize] = [font * f32::from_bits(n); 2];
        out.corners_written = true;
    });
    corner!(percent, Percent, |out, [n, _], [i, _], basis| {
        out.corners[i as usize] = basis.size.map(|v| {
            (f64::from(v) * f64::from(f32::from_bits(n)) / 100.).min(f64::from(f32::MAX)) as f32
        });
        out.corners_written = true;
    });
    pub fn rem(i: u8, n: f32) -> Option<Self> {
        let valid = n >= 0. && (n * exact_core::style_ir::range::FONT_SIZE_END).is_finite();
        valid.then(|| {
            Self::new(
                PaintField::Corner(i),
                PaintValue::Rem(n.to_bits()),
                |out, [n, _], [i, _], basis| {
                    out.corners[i as usize] =
                        [basis.core.body_font().points() * f32::from_bits(n); 2];
                    out.corners_written = true;
                },
            )
        })
    }
    pub fn clear_rotation() -> Self {
        Self::new(PaintField::Rotate, PaintValue::None, |out, _, _, _| {
            out.rotation = Some(Rotation::Clear)
        })
    }
    pub fn rotation(axis: [u32; 3], degrees: u32) -> Self {
        Self::new(
            PaintField::Rotate,
            PaintValue::Rotation(axis, degrees),
            |out, [x, y], [z, angle], _| {
                out.rotation = Some(Rotation::Axis(
                    [x, y, z].map(f32::from_bits),
                    f32::from_bits(angle),
                ));
            },
        )
    }
    pub fn transform_origin(bits: [u32; 2], percent: u8) -> Self {
        Self::new(
            PaintField::TransformOrigin,
            PaintValue::Origin(bits, percent),
            |out, bits, [percent, _], basis| {
                out.scale_origin = Some(core::array::from_fn(|i| {
                    let size = basis.size[i];
                    let value = f32::from_bits(bits[i]);
                    let point = if percent & (1 << i) != 0 {
                        value * 0.01 * size
                    } else {
                        value
                    };
                    point - 0.5 * size
                }));
            },
        )
    }
    pub fn skip_transition(layout: bool) -> Self {
        Self::new(
            PaintField::Transition,
            PaintValue::Fit(layout.into()),
            |out, [layout, _], _, _| out.skip_transition[usize::from(layout != 0)] = true,
        )
    }
    pub fn accent_color(accent: ScopeColor) -> Self {
        let (value, apply): (PaintValue, Apply) = match accent {
            ScopeColor::Role(role) => (PaintValue::Role(role), |p, v, _, _| {
                p.accent_color = Some(ScopeColor::Role(v[0] as u8))
            }),
            ScopeColor::Auto => (PaintValue::None, |p, _, _, _| {
                p.accent_color = Some(ScopeColor::Auto)
            }),
            ScopeColor::Inherit => (PaintValue::Current, |p, _, _, _| {
                p.accent_color = Some(ScopeColor::Inherit)
            }),
            ScopeColor::Pair(pair) => (PaintValue::Pair(pair), |p, v, _, _| {
                p.accent_color = Some(ScopeColor::Pair(v))
            }),
        };
        Self::new(PaintField::AccentColor, value, apply)
    }
    pub fn caret_role(role: u8) -> Self {
        Self::new(
            PaintField::CaretColor,
            PaintValue::Role(role),
            |p, v, _, _| {
                p.caret_color = Some(ScopeColor::Role(v[0] as u8));
            },
        )
    }
    pub fn caret_color(pair: Option<[u32; 2]>) -> Self {
        let (value, apply): (_, Apply) = match pair {
            Some(p) => (PaintValue::Pair(p), |o, p, _, _| {
                o.caret_color = Some(ScopeColor::Pair(p))
            }),
            None => (PaintValue::None, |o, _, _, _| {
                o.caret_color = Some(ScopeColor::Auto)
            }),
        };
        Self::new(PaintField::CaretColor, value, apply)
    }
}

enum Op {
    Scalar(Scalar),
    RootScalar(Scalar),
    Shadows(ShadowList),
    Gradient(Option<Gradient>),
    Palette(Palette),
    Anims(AnimList),
    ClearAnims(bool),
    #[cfg(not(exact_core_no_std))]
    Transition(crate::presentation::CssList),
    Empty,
}
#[derive(Clone, Copy)]
struct Scalar {
    apply: Apply,
    value: [u32; 2],
    detail: [u32; 2],
}

#[derive(Clone, Copy)]
enum Source {
    Fixed(u32),
    Choice(u16, u32),
    Dynamic(u16),
    Translate(u16, PaintField),
}

// Only preview can mount an open filter. A design edit rebuilds the paint
// table, so its indices cannot identify a radius across two frames.
fn preview_filter(ordinal: u16) -> bool {
    cfg!(not(exact_core_product)) && ordinal == crate::vocab::StyleId::Filter as u16
}

pub(super) fn translate_kind(ordinal: u16) -> Option<PaintField> {
    use crate::vocab::StyleId;
    match ordinal {
        x if x == StyleId::Translate as u16 => Some(PaintField::Translate),
        x if x == StyleId::TranslatePercent as u16 => Some(PaintField::TranslatePercent),
        x if x == StyleId::TranslateZ as u16 => Some(PaintField::TranslateZ),
        _ => None,
    }
}

impl Op {
    fn from(declaration: Declaration) -> Option<Self> {
        use {PaintField as F, PaintValue as V};
        match declaration {
            Declaration::Paint(op) => {
                let mut detail = match op.field {
                    #[cfg(any(not(exact_core_product), exact_vectors))]
                    F::VectorMetric(i) if i < 9 => [u32::from(i), 0],
                    F::Border(i) | F::Corner(i) if i < 4 => [u32::from(i), 0],
                    F::VectorMetric(_)
                    | F::Border(_)
                    | F::Corner(_)
                    | F::SymbolPalette
                    | F::Shadows
                    | F::Gradient
                    | F::Animation
                    | F::ExitAnimation => return None,
                    _ => [0; 2],
                };
                let value = match op.value {
                    V::None | V::Current => [0; 2],
                    V::Pair(pair) | V::Accent(pair) => pair,
                    V::Rotation([x, y, z], degrees) => {
                        detail = [z, degrees];
                        [x, y]
                    }
                    V::Origin(pair, percent) => {
                        detail[0] = percent.into();
                        pair
                    }
                    V::Role(id) => {
                        detail[0] += u32::from(matches!(op.field, F::Border(_)));
                        [id.into(), 0]
                    }
                    V::Index(z) => [z.unwrap_or_default() as u32, z.is_some().into()],
                    V::Opacity(n)
                    | V::Fit(n)
                    | V::Em(n)
                    | V::Rem(n)
                    | V::Points(n)
                    | V::Percent(n) => [n, 0],
                };
                let scalar = Scalar {
                    apply: op.apply,
                    value,
                    detail,
                };
                Some(if matches!(op.value, V::Rem(_)) {
                    Self::RootScalar(scalar)
                } else {
                    Self::Scalar(scalar)
                })
            }
            Declaration::Palette(p) => Some(Self::Palette(p)),
            Declaration::Gradient(g) => Some(Self::Gradient(g)),
            Declaration::Shadows(s) => Some(Self::Shadows(s)),
            #[cfg(not(exact_core_no_std))]
            Declaration::Transition(list) => Some(Self::Transition(list)),
            Declaration::KeyframeAnims(a) => Some(Self::Anims(a)),
            Declaration::EmptyAnim(is_exit) => Some(Self::ClearAnims(is_exit)),
            Declaration::EmptyShadow | Declaration::Clear => Some(Self::Empty),
            Declaration::PlaceholderColour(value) => Some(Self::Scalar(Scalar {
                apply: |out, pair, _, _| out.placeholder = Some(pair),
                detail: [0; 2],
                value,
            })),
            _ => None,
        }
    }
}

const PAGE_SIZE: usize = 256;
// Nodes can share a binding range. The number of resolved sources is bounded
// by the 24-bit node count times the number of distinct style ordinals.
const LENGTH_SHIFT: u32 = 48;
const START_MASK: u64 = (1 << LENGTH_SHIFT) - 1;

type OpChunk = OnceCell<Box<[OnceCell<Op>]>>;

/// Readers can hold references while another declaration adds operations.
/// Chunks double from eight slots and cover every u32 choice index.
#[derive(Default)]
struct OpSlab {
    chunks: OnceCell<Box<[OpChunk; 30]>>,
    len: Cell<u32>,
}

impl OpSlab {
    #[inline]
    fn loc(index: u32) -> (usize, usize) {
        let pos = u64::from(index) + 8;
        let chunk = (pos.ilog2() - 3) as usize;
        (chunk, (pos - (8 << chunk)) as usize)
    }

    fn push(&self, op: Op) -> Option<u32> {
        let index = self.len.get();
        let (chunk, slot) = Self::loc(index);
        let chunks = self.chunks.get_or_init(Default::default);
        let slots =
            chunks[chunk].get_or_init(|| (0..(8usize << chunk)).map(|_| OnceCell::new()).collect());
        slots[slot].set(op).ok()?;
        self.len.set(index.checked_add(1)?);
        Some(index)
    }

    #[inline]
    fn get(&self, index: u32) -> Option<&Op> {
        let (chunk, slot) = Self::loc(index);
        self.chunks.get()?[chunk].get()?[slot].get()
    }
}

type BindingKey = (u16, bool, u32, u32);
type BodyReads = BTreeMap<BindingKey, Option<bool>>;

fn binding_key(b: &BindingsRow) -> BindingKey {
    (b.id, b.written, b.expr.offset, b.expr.len)
}

#[derive(Default)]
struct PaintCache {
    /// Zero marks an unvisited declaration and one marks an empty row.
    pages: Vec<Option<Box<[u64; PAGE_SIZE]>>>,
    sources: Vec<Source>,
    winners: Vec<(u16, Source)>,
    resolved: BTreeMap<BindingKey, Option<Source>>,
    choices: Vec<Choices>,
    keys: Keys,
    dynamic_bindings: BTreeMap<(u32, u16), BindingsRow>,
    dynamic_scalars: BTreeMap<(u16, bool, Option<u64>), u32>,
    dynamic_strings: BTreeMap<(u16, bool), BTreeMap<Box<str>, u32>>,
}

impl PaintCache {
    fn tag(&self, id: u32) -> u64 {
        self.pages
            .get(id as usize / PAGE_SIZE)
            .and_then(Option::as_deref)
            .map_or(0, |p| p[id as usize % PAGE_SIZE])
    }

    fn slice(&self, tag: u64) -> Option<&[Source]> {
        (tag >= 2).then(|| {
            let start = (tag & START_MASK) as usize;
            &self.sources[start..start + (tag >> LENGTH_SHIFT) as usize]
        })
    }

    fn choice_for(&self, tag: u64, ordinal: u16) -> Option<&Choices> {
        self.slice(tag)?.iter().find_map(|s| match *s {
            Source::Choice(field, at) if field == ordinal => self.choices.get(at as usize),
            _ => None,
        })
    }
}

// After the macros that its reads use.
mod rows;

pub struct PaintRows {
    pub(crate) link_body: Option<fn(&PaintRows, &Plan, &mut CoreSession, &[NodesId])>,
    parse: StyleLink,
    metric: Option<(MetricLink, crate::StyleColumn)>,
    scoped: bool,
    has_corner: bool,
    mounted: bool,
    dynamic: bool,
    ops: OpSlab,
    dynamic_ops: OpSlab,
    cache: RefCell<PaintCache>,
    prepare_node: fn(&PaintRows, &Plan, &mut PaintCache, u32) -> u64,
    reads_body_cold: fn(&PaintRows, &Plan, u32, &mut BodyReads) -> bool,
    read: for<'a> fn(&'a PaintRows, &Plan, u32, Basis) -> Option<PaintInputs<'a>>,
}
pub type MetricLink = fn(&Plan, &BindingsRow, &Value, crate::StyleColumn) -> Option<Declaration>;

pub struct PaintUnit {
    pub prepare:
        fn(&Plan, StyleLink, Option<MetricLink>, Option<crate::StyleColumn>) -> Option<PaintRows>,
    #[cfg(not(exact_core_no_std))]
    pub(crate) rotation: Option<&'static crate::presentation::RotationChecks>,
    #[cfg(not(exact_core_no_std))]
    pub(crate) scale_origin: Option<fn(&Plan, &exact_plan::NodesRow, &BindingsRow) -> bool>,
    pub(crate) filter: Option<&'static crate::sites::FilterChecks>,
    pub(crate) bind: Option<crate::computed::Bind>,
}

pub(crate) fn filter_calls(p: &Plan, b: &BindingsRow) -> bool {
    exact_plan::bytecode::input_instructions(p, &p.code_at(b.expr))
        .any(|step| step.is_ok_and(|s| s.op == exact_plan::Opcode::Call))
}

/// A visible call already selects the guard. Otherwise a derive or an
/// instance initializer can hide one, so the product needs the input walk.
pub fn direct_filter_calls(p: &Plan, b: &BindingsRow) -> Option<bool> {
    use exact_plan::Opcode;
    let mut direct = true;
    for step in crate::code::Scan::instructions(&p.code_at(b.expr)) {
        match step.op {
            Opcode::Call => return Some(true),
            Opcode::LoadDerive => direct = false,
            Opcode::LoadSlot if p.slots[step.args[0] as usize].owner.is_some() => direct = false,
            _ => {}
        }
    }
    direct.then_some(false)
}

pub const FIXED: PaintUnit = fixed_with::<0>();
pub const BOUND: PaintUnit = bound_with::<0>();
/// Local to the paint selection. Only a product with this match reads its arms at mount.
pub const OPTIONAL_SCHEME: u32 = 1;
/// [`FIXED`] for a plan that declares the rows with no unit `ROWS` names
/// ([`crate::unread_rows`]): the walk passes each by.
pub const fn fixed_with<const ROWS: u32>() -> PaintUnit {
    PaintUnit {
        prepare: prepare::<false, false, ROWS>,
        #[cfg(not(exact_core_no_std))]
        rotation: None,
        #[cfg(not(exact_core_no_std))]
        scale_origin: None,
        filter: None,
        bind: None,
    }
}
/// [`BOUND`] for a plan that declares the rows with no unit `ROWS` names.
pub const fn bound_with<const ROWS: u32>() -> PaintUnit {
    PaintUnit {
        prepare: prepare::<true, false, ROWS>,
        bind: Some(bind::<ROWS, false, false>),
        ..FIXED
    }
}
/// [`BOUND`] with open dynamic paint parsing for the dynamic loader.
pub const fn dynamic_bound_with<const ROWS: u32>() -> PaintUnit {
    PaintUnit {
        prepare: prepare::<true, true, ROWS>,
        bind: Some(bind::<ROWS, true, true>),
        ..FIXED
    }
}

/// Product preflight uses the loader's colour and scalar readers, but a filter
/// must have a finite paint table before the archive can select its presenter.
pub const fn loader_with<const ROWS: u32, const PREVIEW: bool>() -> PaintUnit {
    PaintUnit {
        bind: Some(bind::<ROWS, true, PREVIEW>),
        ..dynamic_bound_with::<ROWS>()
    }
    .filter_checks::<true, true, true>()
}

fn corner_index(ordinal: u16) -> Option<usize> {
    use crate::vocab::StyleId as S;
    [
        S::BorderRadiusTopLeft as u16,
        S::BorderRadiusTopRight as u16,
        S::BorderRadiusBottomRight as u16,
        S::BorderRadiusBottomLeft as u16,
    ]
    .iter()
    .position(|&s| s == ordinal)
}

fn may_read_body(p: &Plan, b: BindingsRow) -> bool {
    let has_rem = |s: &str| {
        s.as_bytes()
            .windows(3)
            .any(|w| w.eq_ignore_ascii_case(b"rem"))
    };
    corner_index(b.id).is_some()
        && match crate::code::Scan::scalar(&p.code_at(b.expr)) {
            None => true,
            Some(crate::code::Value::Str(id)) => {
                let s = p.str(id);
                has_rem(crate::theme::any_token(p, s).unwrap_or(s))
            }
            Some(_) => false,
        }
}

fn parse_literal_op(rows: &PaintRows, p: &Plan, b: &BindingsRow, v: &Value) -> Option<Op> {
    // A replacement plan can give a token a different linked hex value.
    // Only fall back to the name when the product has no alias for its CSS.
    let token = v
        .as_str()
        .and_then(|s| crate::theme::entry(p, s))
        .filter(|row| row.kind != 2);
    let resolved = token.map(|row| Value::str(p.str(row.value)));
    let value = resolved.as_ref().unwrap_or(v);
    rows.metric
        .and_then(|(m, col)| m(p, b, value, col))
        .or_else(|| (rows.parse)(p, b, value))
        .or_else(|| {
            token
                .filter(|r| r.kind == 0)
                .and_then(|_| (rows.parse)(p, b, v))
        })
        .and_then(Op::from)
}

fn reads_body_cold<const BOUND: bool, const DYNAMIC: bool, const ROWS: u32>(
    rows: &PaintRows,
    p: &Plan,
    id: u32,
    cold: &mut BodyReads,
) -> bool {
    let mut corner = [false; 4];
    for b in p.node(NodesId(id)).bindings.iter().map(|i| p.binding(i)) {
        let Some(index) = corner_index(b.id).filter(|_| is_paint_style::<ROWS>(b)) else {
            continue;
        };
        let reads = cold.entry(binding_key(&b)).or_insert_with(|| {
            if let Some(value) = crate::literal_value(p, &b) {
                return parse_literal_op(rows, p, &b, &value)
                    .map(|op| matches!(op, Op::RootScalar(_)));
            }
            if !BOUND {
                return None;
            }
            if let Some(forms) = crate::guarded_forms::<ROWS>(p, &b, rows.parse) {
                return forms.into_iter().try_fold(false, |reads, (_, decl)| {
                    Op::from(decl).map(|op| reads || matches!(op, Op::RootScalar(_)))
                });
            }
            (DYNAMIC && dynamic_paint::<ROWS>(p, &b)).then_some(true)
        });
        if let Some(reads) = *reads {
            corner[index] = reads;
        }
    }
    corner.into_iter().any(identity)
}

fn is_paint_style<const ROWS: u32>(b: BindingsRow) -> bool {
    use crate::support::{binding, unread_style, Lower};
    b.kind == BindingKind::Style
        && !unread_style::<ROWS>(b.id)
        && !matches!(binding(b.kind, b.id), Some(Lower::Style(_)))
}

fn read<'a, const BOUND: bool, const DYNAMIC: bool>(
    rows: &'a PaintRows,
    plan: &Plan,
    declaration: u32,
    basis: Basis,
) -> Option<PaintInputs<'a>> {
    let tag = rows.ensure(plan, declaration);
    let cache = rows.cache.borrow();
    let entries = cache.slice(tag)?;
    let work = basis.core.table_work();
    let props = &basis.row.properties;
    work.count(|c| c.entries_compared += 1);
    let mut out = PaintInputs::default();
    for &source in entries {
        work.count(|c| c.entries_compared += 1);
        let op = match source {
            Source::Fixed(i) => rows.ops.get(i)?,
            Source::Choice(o, at) if BOUND => {
                let mut ops = cache.choices[at as usize].ops.clone();
                let Some(index) = props.style_choice(o).and_then(|i| ops.nth(i as usize)) else {
                    continue;
                };
                rows.ops.get(index)?
            }
            Source::Dynamic(o) if DYNAMIC && o == crate::vocab::StyleId::Rotate as u16 => {
                out.rotation = props
                    .style_choice(o)
                    .map(|bits| Rotation::Axis(IDENTITY_ROTATION.0, f32::from_bits(bits)));
                continue;
            }
            Source::Dynamic(o) if BOUND && preview_filter(o) => {
                out.foreground_blur = props
                    .style_choice(o)
                    .filter(|&bits| bits != u32::MAX)
                    .map(f32::from_bits);
                continue;
            }
            Source::Dynamic(o) if BOUND => {
                let Some(op) = props.style_choice(o).and_then(|i| rows.dynamic_ops.get(i)) else {
                    continue;
                };
                op
            }
            Source::Translate(o, PaintField::TranslateZ) if BOUND => {
                if let Some(bits) = props.style_choice(o) {
                    out.translate_z = Some(f32::from_bits(bits));
                }
                continue;
            }
            Source::Translate(o, kind) if BOUND => {
                if let Some(v) = props.style_choice_pair(o).map(|p| p.map(f32::from_bits)) {
                    if kind == PaintField::Translate {
                        out.translate = Some(v);
                    } else {
                        out.translate_percent = Some(v);
                    }
                }
                continue;
            }
            _ => unreachable!("fixed paint contains only literals"),
        };
        match op {
            Op::Scalar(op) | Op::RootScalar(op) => (op.apply)(&mut out, op.value, op.detail, basis),
            Op::Palette(p) => out.symbol_palette = Some(p.clone()),
            Op::Gradient(g) => out.gradient = g.clone(),
            Op::Shadows(s) => (s.read)(s, &mut out),
            #[cfg(not(exact_core_no_std))]
            Op::Transition(list) => out.transition = Some(list),
            Op::Anims(a) => out.animations[usize::from(a.is_exit())] = a.entries(),
            Op::ClearAnims(exit) => out.animations[usize::from(*exit)] = &[],
            Op::Empty => {}
        }
    }
    Some(out)
}

type Literal<'a> = exact_core::style_ir::literal::Literal<'a>;

#[path = "paint_choices.rs"]
mod choice;
pub use choice::optional_scheme;
use choice::{Choices, DynamicChoice, Keys};

fn bind<const ROWS: u32, const DYNAMIC: bool, const OPEN_FILTERS: bool>(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    _: Option<crate::Mounted<'_>>,
) -> Option<Box<dyn crate::BoundStyle>> {
    use crate::{vocab::StyleId, BindingKey};
    let mut keys = Keys::default();
    if let Some((range, _)) = keys.add::<ROWS>(p, b, parse, true, 0) {
        Some(Box::new((keys, range)))
    } else if DYNAMIC
        && (OPEN_FILTERS || !b.is_style(StyleId::Filter))
        && dynamic_paint::<ROWS>(p, b)
    {
        Some(Box::new(DynamicChoice(*b)))
    } else {
        None
    }
}

fn dynamic_paint<const ROWS: u32>(p: &Plan, b: &BindingsRow) -> bool {
    use crate::support::Lower::{Paint, PlaceholderColour};
    matches!(
        crate::support::binding(b.kind, b.id),
        Some(Paint(_) | PlaceholderColour)
    ) && crate::code::guarded_values::<ROWS>(p, b, |_| Some(())).is_none()
}

fn prepare_node<const BOUND: bool, const DYNAMIC: bool, const ROWS: u32>(
    rows: &PaintRows,
    p: &Plan,
    cache: &mut PaintCache,
    i: u32,
) -> u64 {
    let node = p.node(NodesId(i));
    if node.bindings.is_empty() {
        return 1;
    }
    let winners = &mut cache.winners;
    for b in node_bindings(p, &node).filter(|&b| is_paint_style::<ROWS>(b)) {
        let key = binding_key(&b);
        // A fixed transition list supersedes earlier choices in the declaration's policy.
        if b.id == crate::vocab::StyleId::Transition as u16
            && crate::code::Scan::scalar(&p.code_at(b.expr)).is_some()
        {
            winners.retain(|(id, _)| *id != b.id);
            continue;
        }
        let source = cache.resolved.entry(key).or_insert_with(|| {
            if let Some(v) = crate::literal_value(p, &b) {
                return rows
                    .ops
                    .push(parse_literal_op(rows, p, &b, &v)?)
                    .map(Source::Fixed);
            }
            if !BOUND {
                return None;
            }
            if let Some((choices, ops)) =
                cache
                    .keys
                    .add::<ROWS>(p, &b, rows.parse, rows.mounted, rows.ops.len.get())
            {
                for op in ops {
                    rows.ops.push(op)?;
                }
                let at = u32::try_from(cache.choices.len()).ok()?;
                cache.choices.push(choices);
                return Some(Source::Choice(b.id, at));
            }
            (DYNAMIC && dynamic_paint::<ROWS>(p, &b)).then(|| match translate_kind(b.id) {
                Some(kind) => Source::Translate(b.id, kind),
                None => Source::Dynamic(b.id),
            })
        });
        if let Some(source) = *source {
            if matches!(source, Source::Dynamic(_) | Source::Translate(..)) {
                cache.dynamic_bindings.insert((i, b.id), b);
            }
            match winners.binary_search_by_key(&b.id, |e| e.0) {
                Ok(at) => winners[at].1 = source,
                Err(at) => winners.insert(at, (b.id, source)),
            }
        }
    }
    winners.retain(|(_, s)| match s {
        Source::Fixed(i) => !matches!(rows.ops.get(*i), Some(Op::Empty | Op::ClearAnims(_))),
        _ => true,
    });
    let len = winners.len();
    if len == 0 {
        return 1;
    }
    let start = cache.sources.len();
    cache.sources.extend(winners.drain(..).map(|(_, s)| s));
    ((len as u64) << LENGTH_SHIFT) | start as u64
}

/// Each declaration resolves its winning paint operands lazily on first read and shares
/// constants and choice tables across repeated mounts.
fn prepare<const BOUND: bool, const DYNAMIC: bool, const ROWS: u32>(
    p: &Plan,
    parse: StyleLink,
    metric: Option<MetricLink>,
    column: Option<crate::StyleColumn>,
) -> Option<PaintRows> {
    use crate::vocab::StyleId;
    let (mut has_paint, mut scoped, mut has_corner) = (false, false, false);
    for b in p
        .bindings
        .unique_iter()
        .filter(|&b| is_paint_style::<ROWS>(b))
    {
        has_paint = true;
        scoped |= b.id == StyleId::ColorScheme as u16 || b.id == StyleId::AccentColor as u16;
        has_corner = has_corner || may_read_body(p, b);
    }
    has_paint.then(|| PaintRows {
        link_body: (has_corner && ROWS & crate::ROOT_FONT != 0)
            .then_some(PaintRows::link_body_paint),
        parse,
        metric: metric.zip(column),
        scoped,
        has_corner,
        mounted: BOUND && !p.regions.is_empty(),
        dynamic: DYNAMIC,
        ops: OpSlab::default(),
        dynamic_ops: OpSlab::default(),
        cache: Default::default(),
        prepare_node: prepare_node::<BOUND, DYNAMIC, ROWS>,
        reads_body_cold: reads_body_cold::<BOUND, DYNAMIC, ROWS>,
        read: read::<BOUND, DYNAMIC>,
    })
}

/// The core and the fixed operands shared by its mounted rows. A snapshot holds its
/// own bound choices, so reading it can never observe a later edit's operand.
pub struct Reader<'a> {
    pub(crate) windows: Option<crate::state::WindowReader<'a>>,
    pub(crate) core: &'a CoreSession,
    pub(crate) plan: &'a Plan,
    pub(crate) paint: Option<&'a PaintRows>,
}
impl core::ops::Deref for Reader<'_> {
    type Target = CoreSession;
    fn deref(&self) -> &Self::Target {
        self.core
    }
}
impl<'a> Reader<'a> {
    pub fn has_canvas_colour_scopes(&self) -> bool {
        self.paint.is_some_and(|paint| paint.scoped)
    }

    pub fn list_generation(&self, id: SlotId) -> Option<u32> {
        self.windows?.generation(self.core, id)
    }
    /// The list's outstanding placement request (LLP 1172.002.001).
    pub fn list_request(&self, id: SlotId) -> Option<crate::PlacementRequest> {
        self.windows?.request(id)
    }
    pub fn section_reorder(&self, declaration: u32) -> bool {
        let id = NodesId(declaration);
        crate::handles(
            self.plan,
            &self.plan.node(id),
            exact_plan::EventKind::Reorderdrop,
        ) && !crate::lists::enabled(self.plan, id)
    }

    /// The innermost string identity, excluding numbered duplicate occurrences.
    pub fn row_string_key(&self, id: SlotId) -> Option<&str> {
        let exact_core::keyed::Scalar::Utf8(path) = self.repeated_row(id)?.key(0)? else {
            return None;
        };
        exact_core_regions::template::occurrences(path)
            .last()?
            .strip_prefix("s:")
    }

    pub fn list_total_count(&self, id: SlotId) -> Option<u32> {
        self.windows?.total_count(id)
    }
    pub fn paint(
        &self,
        declaration: u32,
        row: &TextNode,
        size: [f32; 2],
    ) -> Option<PaintInputs<'a>> {
        let paint = self.paint?;
        let basis = Basis {
            core: self.core,
            size,
            row,
        };
        let input = (paint.read)(paint, self.plan, declaration, basis);
        #[cfg(exact_positions)]
        if let Some(offset) = self.core.position(row.id) {
            let mut input = input?;
            input.translate = Some(offset);
            return Some(input);
        }
        input
    }
}

#[cfg(test)]
#[path = "paint_link_tests.rs"]
mod link_tests;
