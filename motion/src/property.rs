//! The animatable properties and their values.
//!
//! @ref LLP 1002 §2 (targets are style; the vocabulary is CSS's)
//!
//! v1 animates the four CSS properties a compositor applies without relayout:
//! the individual transform properties `translate`, `scale`, `rotate`, and
//! `opacity`. Names, units, identity values, and interpolation are CSS's:
//! `translate` is two lengths in points, `scale` two factors, `rotate` an angle
//! in degrees with an optional axis, and `opacity` a number. Rotation
//! keyframes interpolate through [`crate::rotation`]; the others interpolate
//! componentwise (CSS Transitions §4, "animation type: by computed value"). The
//! numeric `height` trial adds a scalar in pixels, with host-owned admission
//! and layout (LLP 1041 §8.12). Its CSS initial `auto` has no numeric value.
//! SVG 2's `stroke-dashoffset` and `r` are scalars in user units (LLP 1055 D6),
//! as are the geometry rows `cx`, `cy`, `x`, `y`, `rx` and `ry` (LLP 1055.000 D15).
//! Colours (`color`, `background-color`, `fill`, `stroke`) are four
//! components, premultiplied sRGB red, green, blue and alpha in 0–1, so
//! componentwise interpolation is CSS Color 4's premultiplied interpolation
//! of legacy colours (LLP 1055.000 D6).
//!
//! Paint motion (LLP 1062) adds the four border sides' colours, a symbol's
//! `-exact-tint-color`, and `box-shadow` as two engine properties: its geometry
//! (offset and blur, in points) and its colour, the shadow's opacity folded
//! into the alpha, so a shadow from `none` is CSS's transparent, zero-length
//! padding.
//!
//! `font-weight` and `font-stretch` are numbers (CSS Fonts 4: a weight, a
//! percentage). They change glyph advances, so the runner moves them, a
//! style commit each presented frame, and layout follows as for any commit;
//! no host's engine is given their targets (LLP 1019 §13 D10). So does
//! `font-variation-settings`, whose value is one axis: its number, then its
//! tag in two 16-bit halves ([`Value::axis`]), which an `f32` on the wire
//! carries exactly. A keyframe declares one value per axis it names.
//!
//! `layout` is not a CSS property: it is a node's laid-out box in its parent
//! (origin and size), which a `-exact-layout-transition` row animates (LLP 1063).
//! It is never authored in `transition` or `@keyframes`, so it is outside
//! [`Property::ALL`] and never on the wire.
//!
//! `d` is SVG 2's path data as a property (LLP 1055.000 D15). A path is not a
//! [`Value`]: the engine's `d` slot holds a transition's progress, 0 to 1,
//! and the paths at its two ends live beside it ([`crate::path`]).
//! `filter` is the same (LLP 1003.002): its slot holds a progress, and the
//! two lists at its ends are [`crate::filter::FilterValue`]s. So are a box's
//! `clip-path` (LLP 1003.003), whose values are [`crate::clip::ClipValue`]s,
//! and 2D CSS `transform` (LLP 1055.000 D5), whose values are
//! [`crate::transform::TransformValue`]s.
//! A keyframe carries such a value beside its [`Value`]s
//! ([`crate::animation::Keyframe::lists`]).
//!
//! One table ([`SPECS`]) says what each property is and what may move it:
//! `transition` names every property an author writes, and `@keyframes` every
//! one of those but `height`, a box-layout trial property (`rules/DEFERRED.md`),
//! and `d` and `filter`, whose keyframes no host draws yet (`QUEUE.md`).

/// One animatable property.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Property {
    /// `translate: <x> <y>`, in points.
    Translate = 0,
    /// `scale: <x> <y>`; one on each axis is the natural size.
    Scale = 1,
    /// `rotate`: degrees in x, its optional axis in y/z/w.
    Rotate = 2,
    /// `opacity: <n>`, zero to one.
    Opacity = 3,
    /// Numeric CSS `height`, in logical pixels; host admission is explicit.
    Height = 4,
    /// SVG 2 `stroke-dashoffset`, in user units (LLP 1055 D6).
    StrokeDashoffset = 5,
    /// SVG 2 `r`, a circle's radius in user units (LLP 1055 D6).
    R = 6,
    /// CSS `color` (LLP 1055.000 D6).
    Color = 7,
    /// CSS `background-color`.
    BackgroundColor = 8,
    /// SVG `fill`, when it is a colour.
    Fill = 9,
    /// SVG `stroke`, when it is a colour.
    Stroke = 10,
    /// SVG 2 `cx`, in user units (LLP 1055.000 D15).
    Cx = 11,
    /// SVG 2 `cy`.
    Cy = 12,
    /// SVG 2 `x`.
    X = 13,
    /// SVG 2 `y`.
    Y = 14,
    /// SVG 2 `rx`.
    Rx = 15,
    /// SVG 2 `ry`.
    Ry = 16,
    /// `border-top-color` (LLP 1062).
    BorderTopColor = 17,
    /// `border-right-color`.
    BorderRightColor = 18,
    /// `border-bottom-color`.
    BorderBottomColor = 19,
    /// `border-left-color`.
    BorderLeftColor = 20,
    /// `-exact-tint-color`, a symbol image's colour.
    TintColor = 21,
    /// `box-shadow`'s offset and blur radius, points (`x`, `y`, `z`).
    BoxShadow = 22,
    /// `box-shadow`'s colour, its opacity folded into the alpha. Named only
    /// by `box-shadow`, never on its own.
    ShadowColor = 23,
    /// CSS `font-weight`, a number (LLP 1019 §13 D10).
    FontWeight = 24,
    /// CSS `font-stretch`, a percentage of normal width.
    FontStretch = 25,
    /// One axis of CSS `font-variation-settings` ([`Value::axis`]).
    FontVariationSettings = 26,
    /// CSS `visibility`: `0` = `visible`, `1` = `hidden`, `2` = `collapse`
    /// (CSS Transitions 1 §7).
    Visibility = 27,
    /// The laid-out box in the parent, in points: origin (`x`, `y`) and size
    /// (`z` wide, `w` high) (LLP 1063). Its target is layout's answer,
    /// observed by a host after layout; only a node's `-exact-layout-transition` row
    /// moves it, never `transition`.
    Layout = 28,
    /// SVG 2 `d`, a path's data (LLP 1055.000 D15). Its slot's value is a
    /// running transition's progress from one path to the next; the paths
    /// are [`crate::path::PathValue`]s the engine keeps beside it.
    D = 29,
    /// CSS `filter` (LLP 1003.002). Its slot's value is a running
    /// transition's progress from one list to the next; the lists are
    /// [`crate::filter::FilterValue`]s the engine keeps beside it.
    Filter = 30,
    /// CSS `clip-path` on a box: `none`, basic shapes or `path()` (LLP 1003.003).
    /// Its slot's value is a running transition's progress from one clip to the
    /// next; the clips are [`crate::clip::ClipValue`]s the engine keeps beside it,
    /// and keyframes carry them in [`crate::animation::Keyframe::lists`].
    ClipPath = 31,
    /// CSS 2D `transform` function list (LLP 1055.000 D5). Its slot's value is
    /// a running transition's progress from one list to the next; the lists are
    /// [`crate::transform::TransformValue`]s the engine keeps beside it, and
    /// keyframes carry them in [`crate::animation::Keyframe::lists`].
    Transform = 32,
}

/// One row of [`SPECS`].
struct Spec {
    property: Property,
    name: &'static str,
    /// An author names it in `transition`, and `all` covers it.
    transitions: bool,
    /// An author declares it in `@keyframes`.
    keyframes: bool,
    /// Its values live beside its slot, which holds a progress.
    list: bool,
    color: bool,
    springs: bool,
    components: u8,
}

/// A property an author writes in `transition` and `@keyframes`.
const fn authored(property: Property, name: &'static str, components: u8) -> Spec {
    Spec {
        property,
        name,
        transitions: true,
        keyframes: true,
        list: false,
        color: false,
        springs: false,
        components,
    }
}

const fn springing(property: Property, name: &'static str, components: u8) -> Spec {
    Spec {
        springs: true,
        ..authored(property, name, components)
    }
}

const fn color(property: Property, name: &'static str) -> Spec {
    Spec {
        color: true,
        ..authored(property, name, 4)
    }
}

const fn list(property: Property, name: &'static str, keyframes: bool) -> Spec {
    Spec {
        list: true,
        keyframes,
        ..authored(property, name, 1)
    }
}

/// The engine's own: no author names it.
const fn internal(spec: Spec) -> Spec {
    Spec {
        transitions: false,
        keyframes: false,
        ..spec
    }
}

/// Every property, by discriminant: its name and what may move it.
const SPECS: [Spec; Property::SLOTS] = [
    springing(Property::Translate, "translate", 4),
    springing(Property::Scale, "scale", 2),
    springing(Property::Rotate, "rotate", 4),
    springing(Property::Opacity, "opacity", 1),
    Spec {
        keyframes: false,
        ..springing(Property::Height, "height", 1)
    },
    authored(Property::StrokeDashoffset, "stroke-dashoffset", 1),
    authored(Property::R, "r", 1),
    color(Property::Color, "color"),
    color(Property::BackgroundColor, "background-color"),
    color(Property::Fill, "fill"),
    color(Property::Stroke, "stroke"),
    authored(Property::Cx, "cx", 1),
    authored(Property::Cy, "cy", 1),
    authored(Property::X, "x", 1),
    authored(Property::Y, "y", 1),
    authored(Property::Rx, "rx", 1),
    authored(Property::Ry, "ry", 1),
    color(Property::BorderTopColor, "border-top-color"),
    color(Property::BorderRightColor, "border-right-color"),
    color(Property::BorderBottomColor, "border-bottom-color"),
    color(Property::BorderLeftColor, "border-left-color"),
    color(Property::TintColor, "-exact-tint-color"),
    authored(Property::BoxShadow, "box-shadow", 3),
    internal(color(Property::ShadowColor, "box-shadow-color")),
    authored(Property::FontWeight, "font-weight", 1),
    authored(Property::FontStretch, "font-stretch", 1),
    authored(
        Property::FontVariationSettings,
        "font-variation-settings",
        3,
    ),
    authored(Property::Visibility, "visibility", 1),
    internal(springing(Property::Layout, "layout", 4)),
    list(Property::D, "d", false),
    list(Property::Filter, "filter", false),
    list(Property::ClipPath, "clip-path", true),
    list(Property::Transform, "transform", true),
];

const _: () = {
    let mut i = 0;
    while i < Property::SLOTS {
        let spec = &SPECS[i];
        assert!(
            spec.property as usize == i,
            "SPECS is in discriminant order"
        );
        assert!(
            !spec.keyframes || spec.transitions,
            "a keyframe property transitions"
        );
        assert!(
            !spec.list || spec.components == 1,
            "a list's slot is a progress"
        );
        assert!(i < Property::COUNT || spec.list || !spec.transitions);
        i += 1;
    }
};

impl Property {
    /// The property numbered `slot` (its discriminant): every property,
    /// [`Property::Layout`] and the list properties included.
    pub(crate) fn from_slot(slot: u32) -> Property {
        debug_assert!((slot as usize) < Property::SLOTS);
        SPECS[slot as usize].property
    }

    /// Every 4-float [`Value`] property, in wire order (`0..28`).
    /// [`Property::Layout`] and [`Property::LIST`] sit above it.
    pub const ALL: [Property; 28] = [
        Property::Translate,
        Property::Scale,
        Property::Rotate,
        Property::Opacity,
        Property::Height,
        Property::StrokeDashoffset,
        Property::R,
        Property::Color,
        Property::BackgroundColor,
        Property::Fill,
        Property::Stroke,
        Property::Cx,
        Property::Cy,
        Property::X,
        Property::Y,
        Property::Rx,
        Property::Ry,
        Property::BorderTopColor,
        Property::BorderRightColor,
        Property::BorderBottomColor,
        Property::BorderLeftColor,
        Property::TintColor,
        Property::BoxShadow,
        Property::ShadowColor,
        Property::FontWeight,
        Property::FontStretch,
        Property::FontVariationSettings,
        Property::Visibility,
    ];

    /// How many [`Value`] properties sit in [`Property::ALL`].
    pub const COUNT: usize = 28;

    /// How many properties the engine has slots for: [`Property::ALL`], then
    /// [`Property::Layout`], then [`Property::LIST`].
    pub const SLOTS: usize = Property::COUNT + 5;

    /// The properties whose values live beside a slot that holds a progress:
    /// a path's `d` (LLP 1055.000 D15), `filter` (LLP 1003.002), a box's
    /// `clip-path` (LLP 1003.003), and 2D `transform` (LLP 1055.000 D5).
    pub const LIST: [Property; 4] = [
        Property::D,
        Property::Filter,
        Property::ClipPath,
        Property::Transform,
    ];

    /// The paint properties: repainted, never laid out. A native host's
    /// paint pass owns them (LLP 1062 D2): CSS's box colours and
    /// `box-shadow`, and an SVG element's `fill` and `stroke` (LLP 1055.000
    /// D6).
    pub const PAINT: [Property; 11] = [
        Property::Color,
        Property::BackgroundColor,
        Property::Fill,
        Property::Stroke,
        Property::BorderTopColor,
        Property::BorderRightColor,
        Property::BorderBottomColor,
        Property::BorderLeftColor,
        Property::TintColor,
        Property::BoxShadow,
        Property::ShadowColor,
    ];

    /// Every property the engine has a slot for, in discriminant order.
    pub fn every() -> impl Iterator<Item = Property> {
        SPECS.iter().map(|s| s.property)
    }

    /// Every property `transition` names (beside `all` and `border-color`),
    /// in discriminant order.
    pub fn transitionable_properties() -> impl Iterator<Item = Property> {
        Property::every().filter(|p| p.transitionable())
    }

    /// The CSS property name (`box-shadow-color` is the engine's own name
    /// for `box-shadow`'s colour half, and not CSS).
    pub fn name(self) -> &'static str {
        SPECS[self as usize].name
    }

    /// The name a browser knows the property by: [`Property::name`], but
    /// `-exact-tint-color`, which the web host carries as the registered
    /// custom property `--exact-tint` (LLP 1062 D6).
    pub fn css_name(self) -> &'static str {
        match self {
            Property::TintColor => "--exact-tint",
            p => p.name(),
        }
    }

    /// Whether `transition` names it (and `all` covers it): every property
    /// an author writes.
    pub fn transitionable(self) -> bool {
        SPECS[self as usize].transitions
    }

    /// Whether `@keyframes` declare it.
    pub fn keyframeable(self) -> bool {
        SPECS[self as usize].keyframes
    }

    /// Whether its values live beside its slot, which holds a progress
    /// ([`Property::LIST`]).
    pub fn is_list(self) -> bool {
        SPECS[self as usize].list
    }

    /// From a name an author writes; `box-shadow`'s colour half and `layout`
    /// have none, and the host's own `--exact-tint` is not one (LLP 1081 D5).
    pub fn from_author_name(name: &str) -> Option<Property> {
        Property::transitionable_properties().find(|p| p.name() == name)
    }

    /// From a name in stored plan text: an author name, or the
    /// `--exact-tint` the compiler and web host carry
    /// `-exact-tint-color` by (LLP 1081 D5). Author text goes through
    /// [`Property::from_author_name`].
    pub fn from_name(name: &str) -> Option<Property> {
        Property::transitionable_properties().find(|p| p.name() == name || p.css_name() == name)
    }

    /// From the wire discriminant for a [`Value`] property (`0..28`).
    /// [`Property::Layout`] and [`Property::LIST`] are not in [`Property::ALL`].
    pub fn from_wire(value: u8) -> Option<Property> {
        Property::ALL.get(value as usize).copied()
    }

    /// Whether the value is a colour: premultiplied, four channels.
    pub fn is_color(self) -> bool {
        SPECS[self as usize].color
    }

    /// Whether a `-exact-spring()` drives the property as physics, carrying
    /// velocity across an interruption. The web lowers these springs to
    /// frames; every other property (paint, SVG geometry and paint, lists)
    /// plays a spring as its curve from rest, a CSS `linear()` easing, on
    /// every host (LLP 1062 D3).
    pub fn springs(self) -> bool {
        SPECS[self as usize].springs
    }

    /// How many components the value carries: four for `translate` (its x
    /// and y lengths, then its x and y percentages of the box, which CSS
    /// interpolates componentwise as a `calc()`), three for `box-shadow`'s
    /// geometry and for a variation axis, two for scale, four for rotation, colour and
    /// `layout`'s box, else one.
    pub fn components(self) -> usize {
        SPECS[self as usize].components as usize
    }

    /// The CSS initial value when numeric. Height initially is `auto`, not
    /// zero: a host must adopt an eligible authored target explicitly. A
    /// colour row's initial value is its own, and a position has none.
    pub fn identity(self) -> Option<Value> {
        match self {
            Property::Translate => Some(Value::ZERO),
            Property::Scale => Some(Value::new(1.0, 1.0)),
            Property::Opacity => Some(Value::scalar(1.0)),
            Property::Rotate
            | Property::StrokeDashoffset
            | Property::R
            | Property::Cx
            | Property::Cy
            | Property::X
            | Property::Y
            | Property::Rx
            | Property::Ry
            | Property::Visibility => Some(Value::scalar(0.0)),
            _ => None,
        }
    }
}

/// A property value: up to four components. A property uses the first
/// [`Property::components`] and keeps the rest at zero, so one type serves
/// every property and every comparison is exact.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Value {
    /// First component (the scalar; a colour's premultiplied red).
    pub x: f64,
    /// Second component (`translate`'s y; premultiplied green).
    pub y: f64,
    /// Third component (`translate`'s x percentage; a shadow's blur;
    /// premultiplied blue; a layout box's width).
    pub z: f64,
    /// Fourth component (`translate`'s y percentage; a colour's alpha; a
    /// layout box's height).
    pub w: f64,
    /// A colour stored as premultiplied OKLab rather than sRGB (LLP 1100 D2).
    pub oklab: bool,
}

impl Value {
    /// Every component zero (also transparent black).
    pub const ZERO: Value = Value::four(0.0, 0.0, 0.0, 0.0);

    /// A scalar value.
    pub const fn scalar(x: f64) -> Value {
        Value::new(x, 0.0)
    }

    /// A two-component value.
    pub const fn new(x: f64, y: f64) -> Value {
        Value::four(x, y, 0.0, 0.0)
    }

    /// A four-component value.
    pub const fn four(x: f64, y: f64, z: f64, w: f64) -> Value {
        Value {
            x,
            y,
            z,
            w,
            oklab: false,
        }
    }

    /// One `font-variation-settings` axis: `value` in `x`, the tag's high
    /// and low 16 bits in `y` and `z`.
    pub fn axis(tag: u32, value: f64) -> Value {
        Value::four(value, f64::from(tag >> 16), f64::from(tag & 0xffff), 0.0)
    }

    /// The tag of a [`Value::axis`].
    pub fn axis_tag(self) -> u32 {
        ((self.y as u32) << 16) | (self.z as u32 & 0xffff)
    }

    /// A colour from OKLab components and alpha, stored premultiplied.
    pub fn oklab(l: f64, a: f64, b: f64, alpha: f64) -> Value {
        Value {
            oklab: true,
            ..Value::four(l * alpha, a * alpha, b * alpha, alpha)
        }
    }

    /// The same colour as premultiplied OKLab (itself when it already is).
    pub fn to_oklab(self) -> Value {
        if self.oklab {
            return self;
        }
        let alpha = self.w.clamp(0.0, 1.0);
        if alpha == 0.0 {
            return Value::oklab(0.0, 0.0, 0.0, 0.0);
        }
        let rgb = [self.x / alpha, self.y / alpha, self.z / alpha].map(exact_color::srgb_to_linear);
        let [l, a, b] = exact_color::MixSpace::Oklab.from_linear_srgb(rgb);
        Value::oklab(l, a, b, alpha)
    }

    /// Whether `other` is the same value: a colour in the other encoding is
    /// compared in OKLab, where a transition between the two keeps it.
    pub fn same(self, other: Value) -> bool {
        if self.oklab == other.oklab {
            self == other
        } else {
            self.to_oklab() == other.to_oklab()
        }
    }

    /// A colour's straight extended linear sRGB and alpha, unclipped.
    pub fn linear_srgb(self) -> ([f64; 3], f64) {
        let alpha = self.w.clamp(0.0, 1.0);
        if alpha == 0.0 {
            return ([0.0; 3], 0.0);
        }
        let c = [self.x / alpha, self.y / alpha, self.z / alpha];
        if self.oklab {
            (exact_color::MixSpace::Oklab.to_linear_srgb(c), alpha)
        } else {
            (c.map(exact_color::srgb_to_linear), alpha)
        }
    }

    /// A colour from straight sRGB components in 0–1, stored premultiplied:
    /// the form CSS interpolates a colour with alpha in (CSS Color 4 §12.3).
    pub fn rgba(r: f64, g: f64, b: f64, a: f64) -> Value {
        Value::four(r * a, g * a, b * a, a)
    }

    /// A colour from 8-bit straight RGBA.
    pub fn rgba8(r: u8, g: u8, b: u8, a: u8) -> Value {
        let c = |v: u8| v as f64 / 255.0;
        Value::rgba(c(r), c(g), c(b), c(a))
    }

    /// A colour value as straight 8-bit RGBA (alpha 0 is transparent black).
    pub fn to_rgba8(self) -> [u8; 4] {
        if self.oklab {
            let [r, g, b, a] = self.straight();
            let q = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
            return [q(r), q(g), q(b), q(a)];
        }
        let a = self.w.clamp(0.0, 1.0);
        let q = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        if a <= 0.0 {
            return [0, 0, 0, 0];
        }
        [q(self.x / a), q(self.y / a), q(self.z / a), q(a)]
    }

    /// A colour value back to straight channels, each clamped to 0–1 as CSS
    /// clamps an out-of-gamut interpolation; transparent is transparent
    /// black.
    pub fn straight(self) -> [f64; 4] {
        let a = self.w.clamp(0.0, 1.0);
        if a == 0.0 {
            return [0.0; 4];
        }
        if self.oklab {
            let ([r, g, b], a) = self.linear_srgb();
            let c = |v: f64| exact_color::linear_to_srgb(v).clamp(0.0, 1.0);
            return [c(r), c(g), c(b), a];
        }
        let c = |v: f64| (v / a).clamp(0.0, 1.0);
        [c(self.x), c(self.y), c(self.z), a]
    }

    /// Whether every component is finite.
    pub fn is_finite(self) -> bool {
        self.components().iter().all(|c| c.is_finite())
    }

    /// Componentwise linear interpolation at `progress`.
    pub fn lerp(self, to: Value, progress: f64) -> Value {
        self.zip(to, |a, b| a + (b - a) * progress)
    }

    /// Whether the value uses only the components `property` has.
    pub fn fits(self, property: Property) -> bool {
        self.components()[property.components()..]
            .iter()
            .all(|c| *c == 0.0)
    }

    /// Each component through `f`.
    pub fn map(self, f: impl Fn(f64) -> f64) -> Value {
        Value {
            oklab: self.oklab,
            ..Value::four(f(self.x), f(self.y), f(self.z), f(self.w))
        }
    }

    /// Two values componentwise through `f`; mixed encodings meet in OKLab.
    pub fn zip(self, other: Value, f: impl Fn(f64, f64) -> f64) -> Value {
        let (a, b) = if self.oklab != other.oklab {
            (self.to_oklab(), other.to_oklab())
        } else {
            (self, other)
        };
        Value {
            oklab: a.oklab,
            ..Value::four(f(a.x, b.x), f(a.y, b.y), f(a.z, b.z), f(a.w, b.w))
        }
    }

    /// The components, in order.
    pub fn components(self) -> [f64; 4] {
        [self.x, self.y, self.z, self.w]
    }
}

impl core::ops::Sub for Value {
    type Output = Value;

    /// Componentwise difference.
    fn sub(self, other: Value) -> Value {
        self.zip(other, |a, b| a - b)
    }
}

impl core::ops::Add for Value {
    type Output = Value;

    /// Componentwise sum.
    fn add(self, other: Value) -> Value {
        self.zip(other, |a, b| a + b)
    }
}

/// CSS scale factors, x then y. One factor applies to both axes.
pub fn scale(text: &str) -> Option<Value> {
    if text.trim().eq_ignore_ascii_case("none") {
        return Some(Value::new(1.0, 1.0));
    }
    let factor = |text: &str| {
        let (n, divisor) = text.strip_suffix('%').map_or((text, 1.0), |n| (n, 100.0));
        crate::transform::parse_css_number(n)
            .map(|n| n / divisor)
            .filter(|n| n.is_finite())
    };
    let mut parts = text.split_ascii_whitespace();
    let x = factor(parts.next()?)?;
    let y = parts.next().map_or(Some(x), factor)?;
    parts.next().is_none().then_some(Value::new(x, y))
}

/// Wire encoding of CSS `visibility: visible` (matches `kernel/tables/schema.json`).
pub const VISIBILITY_VISIBLE: f64 = 0.0;
/// Wire encoding of CSS `visibility: hidden`.
pub const VISIBILITY_HIDDEN: f64 = 1.0;
/// Wire encoding of CSS `visibility: collapse`.
pub const VISIBILITY_COLLAPSE: f64 = 2.0;

/// Whether `v` is one of the three CSS `visibility` keywords.
pub fn valid_visibility(v: Value) -> bool {
    v.fits(Property::Visibility)
        && matches!(
            v.x,
            VISIBILITY_VISIBLE | VISIBILITY_HIDDEN | VISIBILITY_COLLAPSE
        )
}

/// CSS spelling of an encoded `visibility` value.
pub fn visibility_css(v: Value) -> &'static str {
    if v.x == VISIBILITY_HIDDEN {
        "hidden"
    } else if v.x == VISIBILITY_COLLAPSE {
        "collapse"
    } else {
        "visible"
    }
}

/// CSS Transitions 1 §7: a `visibility` transition is interpolable only when
/// at least one endpoint is `visible`. `hidden` ↔ `collapse` snaps instead.
pub fn visibility_interpolable(from: Value, to: Value) -> bool {
    from.x == VISIBILITY_VISIBLE || to.x == VISIBILITY_VISIBLE
}

/// CSS Transitions 1 §7 / Web Animations 1 visibility interpolation:
/// when either endpoint is `visible`, `p <= 0` gives `from`, `p >= 1` gives
/// `to`, and `0 < p < 1` gives `visible`. Between two non-visible values
/// (`hidden` ↔ `collapse` in `@keyframes`), discrete 50% step (`p < 0.5`).
pub fn interpolate_visibility(from: Value, to: Value, progress: f64) -> Value {
    if from.x == to.x {
        return to;
    }
    if visibility_interpolable(from, to) {
        if progress <= 0.0 {
            from
        } else if progress >= 1.0 {
            to
        } else {
            Value::scalar(VISIBILITY_VISIBLE)
        }
    } else if progress < 0.5 {
        from
    } else {
        to
    }
}
