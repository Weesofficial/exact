//! What each node carries, for a comparison with the current engine's properties.
use super::*;
use exact_core::scene_delta::{
    columns::{Set, Value},
    Properties, Text,
};

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// The session's journal lines, for a comparison of what each engine journals.
    #[doc(hidden)]
    pub fn journal_lines(&self) -> Vec<String> {
        let session = self.session.as_ref();
        session.map_or(vec![], |session| session.journal().to_vec())
    }
    fn properties(&self, node: u32) -> Option<exact_core::scene_delta::Properties> {
        let reader = self.session.as_ref()?.reader();
        let id = self
            .view
            .numbers
            .id(node)
            .or_else(|| reader.resolve(node))?;
        Some(reader.get(id)?.properties)
    }

    /// The carried columns of the node a host numbers `node`: each property ordinal and
    /// its value written as the kernel's property value of that kind is.
    #[doc(hidden)]
    pub fn carried(&self, node: u32) -> Vec<(u16, String)> {
        let Some(set) = self.properties(node).and_then(|props| props.carried()) else {
            return vec![];
        };
        let shown = |value: &Value| match value {
            Value::Str(s) => s.try_string().unwrap_or_default(),
            Value::Bool(b) => b.to_string(),
            Value::Int(n) => n.to_string(),
            Value::Float(bits) => format!("{:?}", f64::from_bits(*bits)),
        };
        (set.rows().iter())
            .map(|(column, value)| (*column, shown(value)))
            .collect()
    }
}

pub(super) fn column_text(set: &dyn Set, key: PropId) -> Option<&Text> {
    match set.get(key as u16)? {
        Value::Str(text) => Some(text),
        _ => None,
    }
}

/// The finite number that a property holds.
#[cfg(any(test, exact_native, feature = "form-controls"))]
fn number(set: &dyn Set, key: PropId) -> Option<f64> {
    match set.get(key as u16)? {
        Value::Int(n) => Some(*n as f64),
        Value::Float(bits) => Some(f64::from_bits(*bits)).filter(|n| n.is_finite()),
        _ => None,
    }
}

pub(super) fn owned_text(props: &Properties, key: PropId) -> Option<String> {
    column_text(props.carried()?.as_ref(), key)?
        .try_string()
        .ok()
}

/// One representation in an authored drag assertion (LLP 1263.003 D1).
#[cfg(all(feature = "development", not(exact_core_no_std)))]
pub enum Offered {
    /// A public text format or a local type and its exact data.
    Value(String, String),
    /// A bundled file path and its requested export name.
    File(String, String),
}

#[cfg(all(feature = "development", not(exact_core_no_std)))]
impl CoreEngine {
    /// Read the published properties without starting a lift or consulting a provider.
    pub fn offered(&self, node: u32) -> Result<Vec<Offered>, String> {
        let props = self
            .properties(node)
            .ok_or("drag source is no longer mounted")?;
        let Some(offer) = crate::transfer::offer(&props)? else {
            return Ok(Vec::new());
        };
        let [a, b, c, d, e] = [
            offer.plain_end,
            offer.html_end,
            offer.type_end,
            offer.data_end,
            offer.assets_end,
        ]
        .map(|n| n as usize);
        let text = &offer.payload;
        if offer.files {
            return Ok(text[d..e]
                .lines()
                .zip(text[e..].lines())
                .map(|(p, n)| Offered::File(p.into(), n.into()))
                .collect());
        }
        Ok([
            ("text/plain", &text[..a]),
            ("text/html", &text[a..b]),
            (&text[b..c], &text[c..d]),
        ]
        .into_iter()
        .filter(|(k, v)| !k.is_empty() && (!v.is_empty() || k.starts_with("x-exact/")))
        .map(|(k, v)| Offered::Value(k.into(), v.into()))
        .collect())
    }
}

/// The native button's stacking policy is read only in a product with carried columns.
pub(super) fn button_policy(properties: &Properties) -> bool {
    button_policy_in(properties.carried().as_deref())
}

pub(super) fn button_policy_in(set: Option<&dyn Set>) -> bool {
    let Some(set) = set else {
        return false;
    };
    let Some(style) = column_text(set, PropId::ButtonStyle) else {
        return false;
    };
    let disabled = matches!(set.get(PropId::Disabled as u16), Some(Value::Bool(true)));
    style.with_str(|word| exact_schema::paint_order::button_policy(word, disabled))
}

/// An HTML rule separates native menu sections (LLP 1245.000 S4, LLP 1253.001 D1).
#[cfg(exact_native)]
pub(super) fn separator_role(
    kind: exact_scene::Kind,
    row: &exact_core::scene_delta::TextNode,
    core: &exact_core::CoreSession,
) -> Option<u32> {
    use exact_scene::Role;
    if !(cfg!(exact_host_appkit) || crate::native::UIKIT_BAR_MENUS)
        || kind != exact_scene::Kind::Box
        || row.properties.string(StringProperty::SemanticTag)? != "hr"
    {
        return None;
    }
    if !cfg!(exact_host_appkit) {
        let parent = core.reader().get(row.layout?.parent?)?;
        if parent.properties.role() != Some(Role::Menu as u32) {
            return None;
        }
    }
    Some(Role::Separator as u32)
}

/// Audio shares the source and transport flags of its VideoMedia row.
#[cfg(exact_native)]
pub(super) fn publish_media(
    sides: &mut exact_scene::Sides,
    node: u32,
    properties: &Properties,
    fit: u32,
) -> Result<(), exact_core::CoreFault> {
    let Some(set) = properties.carried() else {
        return Ok(());
    };
    let audio = properties
        .string(StringProperty::SemanticTag)
        .is_some_and(|tag| tag == "audio");
    if audio {
        #[cfg(not(exact_audio))]
        return Ok(());
        #[cfg(exact_audio)]
        {
            let [volume, rate] = levels(set.as_ref());
            crate::publication::side(sides, exact_scene::AudioPlayback::new(node, volume, rate));
        }
    }
    let [volume, rate, position] = video_playback(set.as_ref(), audio);
    let src = match set.get(PropId::Src as u16) {
        Some(Value::Str(s)) => s.try_string()?,
        _ => String::new(),
    };
    let flags = video_flags(set.as_ref(), &src);
    let media = exact_scene::VideoMedia::new(node, flags, fit, volume, rate, position);
    crate::publication::insert(sides, media, src);
    Ok(())
}

/// The volume and the speed.
#[cfg(any(test, exact_native))]
fn levels(set: &dyn Set) -> [f32; 2] {
    let level = |id, min, max| number(set, id).unwrap_or(1.).clamp(min, max) as f32;
    [
        level(PropId::Volume, 0., 1.),
        level(PropId::PlaybackRate, 0.25, 4.),
    ]
}

/// The levels and the second to seek to, or -1 without a usable `currentTime`. An audio's
/// player reads AudioPlayback, so a new level there leaves its VideoMedia row unchanged.
#[cfg(any(test, exact_native))]
fn video_playback(set: &dyn Set, audio: bool) -> [f32; 3] {
    if audio {
        return [1., 1., -1.];
    }
    let [volume, rate] = levels(set);
    let time = number(set, PropId::CurrentTime).filter(|n| *n >= 0.);
    let position = time.map_or(-1., |n| n.min(f32::MAX.into()) as f32);
    [volume, rate, position]
}

#[cfg(any(test, exact_native))]
fn video_flags(set: &dyn Set, src: &str) -> u32 {
    let has_scheme = src.split_once(':').is_some_and(|(s, _)| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    });
    let enabled = |id: PropId| matches!(set.get(id as u16), Some(Value::Bool(true)));
    let paused = match set.get(PropId::Paused as u16) {
        Some(Value::Bool(v)) => *v,
        _ => !enabled(PropId::Autoplay),
    };
    let continues = cfg!(any(test, exact_video_policy))
        && column_text(set, PropId::AudiovisualBackgroundPlaybackPolicy)
            .is_some_and(|word| word == &"continuesIfPossible");
    u32::from(paused)
        | (u32::from(enabled(PropId::Loop)) << 1)
        | (u32::from(enabled(PropId::Muted)) << 2)
        | (u32::from(enabled(PropId::Playsinline)) << 3)
        | (u32::from(!src.is_empty() && !has_scheme) << 4)
        | (u32::from(enabled(PropId::Controls)) << 5)
        | (u32::from(continues) << 6)
}

#[cfg(test)]
mod video_tests;

#[cfg(exact_native)]
const ARRANGEMENTS: bool = cfg!(any(not(exact_core_product), exact_arrangement));

#[cfg(exact_native)]
pub(super) fn controller_child(scene: &exact_scene::Snapshot, node: u32) -> bool {
    if node == 0 {
        return false;
    }
    let arranged = ARRANGEMENTS
        && scene.parent(node).is_some_and(|id| {
            scene
                .row::<exact_scene::NativeViewData>(id)
                .is_some_and(|(_, p)| p.starts_with("arranged-panes\0"))
                && scene.item(id).is_some_and(|item| {
                    item.children.len() == 2
                        && item.children.iter().all(|&c| {
                            scene
                                .item(c)
                                .is_some_and(|r| r.node.kind == exact_scene::Kind::Scroll as u32)
                        })
                })
        });
    arranged
        || scene
            .rows::<exact_scene::ChromeItem>()
            .values()
            .any(|(item, _)| item.results == node)
}

/// Read `<native-view>` module tag and serialized props JSON packed as `"{tag}\0{props_json}"` (`LLP 1024`).
#[cfg(exact_native)]
pub(super) fn native_view_payload(
    kind: exact_scene::Kind,
    properties: &Properties,
) -> Option<String> {
    if kind != exact_scene::Kind::NativeView {
        if !ARRANGEMENTS || kind != exact_scene::Kind::Box {
            return None;
        }
        let set = properties.carried()?;
        let hatch = column_text(set.as_ref(), PropId::Hatch)?;
        let data = column_text(set.as_ref(), PropId::Dataset);
        if *hatch == "navigation-bar" {
            return data?.with_str(|dataset| Some(format!("navigation-bar\0{dataset}")));
        }
        if *hatch != "arranged-panes" {
            return None;
        }
        let panes = |dataset: &str| {
            exact_core_plan::presentation::uses_native_panes(dataset)
                .then(|| format!("arranged-panes\0{dataset}"))
        };
        return data.map_or_else(|| panes("{}"), |data| data.with_str(panes));
    }
    let set = properties.carried()?;
    let tag = column_text(set.as_ref(), PropId::NativeViewModuleName)?
        .try_string()
        .ok()?;
    if tag.is_empty() {
        return None;
    }
    let props =
        column_text(set.as_ref(), PropId::NativeViewProps).and_then(|s| s.try_string().ok());
    Some(format!("{tag}\0{}", props.as_deref().unwrap_or("{}")))
}

/// Read a declared UIKit element hatch and its serialized dataset JSON packed as
/// `"{hatch}\0{dataset_json}"` (`LLP 1075.003.000`).
#[cfg(all(exact_native, exact_hatches))]
pub(super) fn hatch_payload(
    kind: exact_scene::Kind,
    properties: &Properties,
    plan: &exact_plan::Plan,
    uikit: bool,
) -> Option<String> {
    if !uikit || kind == exact_scene::Kind::NativeView {
        return None;
    }
    let set = properties.carried()?;
    let hatch = column_text(set.as_ref(), PropId::Hatch)?;
    if *hatch == "arranged-panes" {
        return None;
    }
    let ios = exact_plan::Plan::hatch_platform_bit("ios");
    let declared = hatch.with_str(|word| {
        !word.is_empty()
            && plan
                .hatches
                .iter()
                .any(|h| plan.str(h.word) == word && (h.platforms & ios) != 0)
    });
    if !declared {
        return None;
    }
    let tag = hatch.try_string().ok()?;
    let props = column_text(set.as_ref(), PropId::Dataset).and_then(|s| s.try_string().ok());
    Some(format!("{tag}\0{}", props.as_deref().unwrap_or("{}")))
}

/// The terminal supplies a decoded chord. Only the native wire format uses
/// line feeds to separate the chord from the other fields.
#[cfg(any(exact_native, not(exact_core_no_std)))]
pub(super) fn keyboard_event<'a>(
    chord: &'a str,
    native: Option<(&str, bool, bool)>,
) -> (&'a str, exact_plan::Value) {
    let (mut shift, mut ctrl, mut alt, mut meta) = (false, false, false, false);
    let mut rest = chord;
    while let Some((name, key)) = rest.split_once('+').filter(|(_, k)| !k.is_empty()) {
        match name {
            "Shift" => shift = true,
            "Control" => ctrl = true,
            "Alt" => alt = true,
            "Meta" => meta = true,
            _ => break,
        }
        rest = key;
    }
    if native.is_none() && rest == "Space" {
        rest = " ";
    }
    let record = keyboard_record(rest, [shift, ctrl, alt, meta], native.unwrap_or_default());
    (rest, record)
}

#[cfg(any(exact_native, not(exact_core_no_std)))]
pub(super) fn keyboard_record(
    key: &str,
    [shift, ctrl, alt, meta]: [bool; 4],
    (code, repeat, is_composing): (&str, bool, bool),
) -> exact_plan::Value {
    use exact_plan::Value;
    Value::record(vec![
        Value::str(key),
        Value::Bool(shift),
        Value::Bool(ctrl),
        Value::Bool(alt),
        Value::Bool(meta),
        Value::str(code),
        Value::Bool(repeat),
        Value::Bool(is_composing),
    ])
}

/// Parse the wire keyboard record (`chord[\ncode\nrepeat[\nisComposing]]`).
#[cfg(exact_native)]
pub(super) fn parse_keyboard_event(payload: &str) -> Option<(String, exact_plan::Value)> {
    let mut lines = payload.split('\n');
    let chord = lines.next().filter(|s| !s.is_empty())?;
    let (mut code, mut repeat, mut is_composing) = ("", false, false);
    if let Some(c) = lines.next() {
        if !c.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        code = c;
        let flag = |line: Option<&str>| match line? {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
        repeat = flag(lines.next())?;
        if let Some(comp) = lines.next() {
            is_composing = flag(Some(comp))?;
        }
        if lines.next().is_some() {
            return None;
        }
    }
    let (key, record) = keyboard_event(chord, Some((code, repeat, is_composing)));
    Some((key.to_owned(), record))
}

#[cfg(exact_native)]
fn style_index(set: Option<&dyn Set>, key: PropId, names: &[&str]) -> u32 {
    set.and_then(|s| column_text(s, key))
        .and_then(|text| text.with_str(|name| names.iter().position(|&s| s == name)))
        .map_or(0, |index| (index + 1) as u32)
}

#[cfg(any(exact_native, not(exact_core_no_std)))]
pub(crate) fn spacing(value: exact_core::style_ir::StyleValue) -> Option<f32> {
    use exact_core::style_ir::StyleValue;
    match value {
        StyleValue::Length(units) => Some((units as f32 / 64.0).max(0.0)),
        StyleValue::Points(bits) => {
            let px = f32::from_bits(bits);
            (px.is_finite() && px >= 0.0).then_some(px)
        }
        _ => None,
    }
}

/// Carried material / Liquid Glass backdrop state (`LLP 1053.000`).
#[cfg(exact_native)]
pub(super) fn material_row_in(
    node: u32,
    set: Option<&dyn Set>,
    computed_style: Option<&exact_core::style_ir::ComputedStyle>,
    glass_tint: Option<[u32; 2]>,
) -> Option<exact_scene::Material> {
    use exact_core::style_ir::{Display, FlexDirection};
    let set = set?;
    let mut row = exact_scene::Material {
        node,
        material: style_index(
            Some(set),
            PropId::BackgroundMaterial,
            exact_schema::MATERIALS,
        ),
        ..Default::default()
    };
    let resolve_auto_gap = |style: &exact_core::style_ir::ComputedStyle| {
        let gap_px = |raw| spacing(raw).unwrap_or_default().clamp(0.0, 10000.0);
        match (style.display, style.flex_direction) {
            (Display::Flex, FlexDirection::Row | FlexDirection::RowReverse) => gap_px(style.gap[1]),
            (Display::Flex, _) => gap_px(style.gap[0]),
            (Display::Grid, _) => gap_px(style.gap[0]).min(gap_px(style.gap[1])),
            _ => 0.0,
        }
    };
    if let Some(value) = number(set, PropId::GlassGroup) {
        (row.group, row.group_spacing) = if value == -1.0 {
            (1, computed_style.map_or(0., resolve_auto_gap))
        } else {
            (2, (value as f32).clamp(0.0, 10000.0))
        };
    }
    // `progressive-blur` (37) reads the authored radius; unset uses 16 pt, and zero or less draws no blur.
    if row.material == 37 {
        row.blur_radius = match set.get(PropId::ProgressiveBlurRadius as u16) {
            Some(Value::Float(bits)) => {
                let v = f64::from_bits(*bits);
                if v.is_finite() {
                    (v as f32).clamp(0.0, 100.0)
                } else {
                    16.0
                }
            }
            Some(Value::Int(v)) => (*v as f32).clamp(0.0, 100.0),
            _ => 16.0,
        };
    }
    // Only glass (21) and glass-clear (22) honor tint and interaction.
    if matches!(row.material, 21 | 22) {
        if let Some(Value::Bool(enabled)) = set.get(PropId::GlassInteractive as u16) {
            row.interactive = 1 + u32::from(*enabled);
        }
        if let Some([light, dark]) = glass_tint {
            row.tinted = 1;
            row.tint_light = light;
            row.tint_dark = dark;
        }
    }
    (row.material != 0 || row.group != 0).then_some(row)
}

/// Platform-native button face overrides (`Table::ButtonFace`, `LLP 1069.011.001`).
/// Emits a row only when at least one non-default authored override is active.
#[cfg(exact_native)]
pub(super) fn button_face_row(
    node: u32,
    set: Option<&dyn Set>,
    computed_style: Option<&exact_core::style_ir::ComputedStyle>,
    caption_style: Option<&exact_core::style_ir::ComputedStyle>,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
    symbol_after_text: bool,
) -> Option<exact_scene::ButtonFace> {
    use exact_core::style_ir::{FlexDirection, StylePropId as P};
    let mut face = exact_scene::ButtonFace::default();
    [face.style, face.control_size] = computed_style.map_or([0, 0], |s| s.button_configuration());
    if face.style == 0 {
        face.style = style_index(set, PropId::ButtonStyle, exact_schema::BUTTON_STYLES);
    }
    face.image_placement = match (computed_style.map(|s| s.flex_direction), symbol_after_text) {
        (Some(FlexDirection::Column), false) | (Some(FlexDirection::ColumnReverse), true) => 3,
        (Some(FlexDirection::Column), true) | (Some(FlexDirection::ColumnReverse), false) => 4,
        (Some(FlexDirection::RowReverse), true) => 1,
        (Some(FlexDirection::RowReverse), false) | (_, true) => 2,
        _ => 0,
    };
    if let Some(s) = computed_style {
        let mut insets = [0.0; 4];
        for (i, prop) in [P::PAD_TOP, P::PAD_RIGHT, P::PAD_BOTTOM, P::PAD_LEFT]
            .into_iter()
            .enumerate()
        {
            if let Some(val) =
                spacing(s.padding[i]).filter(|_| s.written(P::PADDING) || s.written(prop))
            {
                insets[i] = val;
                face.flags |= 1 << i;
            }
        }
        [
            face.inset_top,
            face.inset_right,
            face.inset_bottom,
            face.inset_left,
        ] = insets;
        let (axis, prop) = match s.flex_direction {
            FlexDirection::Column | FlexDirection::ColumnReverse => (0, P::ROW_GAP),
            _ => (1, P::COLUMN_GAP),
        };
        if let Some(val) = spacing(s.gap[axis]).filter(|_| s.written(P::GAP) || s.written(prop)) {
            face.image_padding = val;
            face.flags |= 1 << 4;
        }
        face.corner_style = s.control_corner_style();
    }
    let styles = || computed_style.into_iter().chain(caption_style);
    if let Some(s) = styles().find(|s| s.written(P::TEXT_ALIGN)) {
        face.text_align = match s.text.alignment {
            5 => 1,
            6 => 2,
            1 => 3,
            3 => 4,
            2 => 5,
            _ => 0,
        };
    }
    if let Some(s) = styles().find(|s| s.written(P::LINE_CLAMP) || s.written(P::WHITE_SPACE)) {
        let clamp = s.written(P::LINE_CLAMP) && s.typography().clamp == 1;
        let ws = s.written(P::WHITE_SPACE);
        if clamp || (ws && s.white_space() == 2) {
            face.line_break = 1;
        } else if ws && matches!(s.white_space(), 0 | 1 | 3) {
            face.line_break = 2;
        }
    }
    if let Some(r) = paint
        .filter(|p| p.corners_written)
        .map(|p| p.corners[0][0])
        .filter(|&r| r.is_finite() && r >= 0.0)
    {
        face.corner_style = 6;
        face.corner_radius = r;
        face.flags |= 1 << 5;
    }
    if let Some([light, dark]) = paint
        .filter(|_| matches!(face.style, 9..=12))
        .and_then(|p| p.glass_tint)
        .filter(|&[l, d]| (l | d) & 255 != 0)
    {
        face.flags |= 1 << 6;
        face.tint_light = light;
        face.tint_dark = dark;
    }
    if face == exact_scene::ButtonFace::default() {
        return None;
    }
    face.node = node;
    Some(face)
}

/// All visible outer & `inset` `box-shadow` layers (1..=8) encoded via schema-generated `EXSH`
/// wire payload (`Table::BoxShadow`, `LLP 1258.003` D2, `P11`).
#[cfg(exact_native)]
pub(super) fn box_shadow_row(
    node: u32,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
) -> Option<(exact_scene::BoxShadow, String)> {
    let layers = paint?.shadows;
    let mut out = Vec::new();
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    for layer in layers.iter().take(exact_scene::shadow::SHADOW_MAX_LAYERS) {
        let [light_rgba, dark_rgba] = match layer.colour {
            exact_core_plan::paint::ShadowColour::Fixed(c) => [c, c],
            exact_core_plan::paint::ShadowColour::Pair(pair) => pair,
        };
        if (light_rgba | dark_rgba) & 0xff == 0 {
            continue;
        }
        let [x, y, blur, spread] = layer.geometry.map(f32::from_bits);
        out.push(exact_scene::shadow::ShadowLayer {
            inset: layer.inset,
            offset_x: finite(x),
            offset_y: finite(y),
            blur: finite(blur).max(0.0),
            spread: finite(spread),
            light_rgba,
            dark_rgba,
        });
    }
    (!out.is_empty()).then(|| {
        exact_scene::shadow::encode_base64_wire(&out)
            .ok()
            .map(|wire| (exact_scene::BoxShadow::new(node), wire))
    })?
}

/// Sanitize a range value using the HTML `input type="range"` algorithm (`kernel/style/src/control.rs`).
#[cfg(any(exact_native, feature = "form-controls"))]
pub(super) fn range_bounds_from_props(properties: &Properties) -> (f64, f64, Option<f64>) {
    let Some(set) = properties.carried() else {
        return (0.0, 100.0, Some(1.0));
    };
    let num = |id: PropId| match set.get(id as u16)? {
        Value::Str(s) => s.with_str(|t| t.trim().parse::<f64>().ok().filter(|n| n.is_finite())),
        _ => number(set.as_ref(), id),
    };
    let min = num(PropId::Min).unwrap_or(0.0);
    let max = num(PropId::Max).unwrap_or(100.0).max(min);
    let is_any = column_text(set.as_ref(), PropId::Step)
        .is_some_and(|s| s.with_str(|t| t.trim().eq_ignore_ascii_case("any")));
    let step = (!is_any).then(|| num(PropId::Step).filter(|n| *n > 0.0).unwrap_or(1.0));
    (min, max, step)
}

#[cfg(any(exact_native, feature = "form-controls"))]
pub(super) fn sanitize_range_value(min: f64, max: f64, step: Option<f64>, value: f64) -> f64 {
    let clamped = value.clamp(min, max);
    let Some(step) = step else {
        return clamped;
    };
    #[cfg(not(exact_core_no_std))]
    let (floor, round) = (f64::floor, f64::round);
    #[cfg(exact_core_no_std)]
    let (floor, round) = (libm::floor, libm::round);
    let tidy = |x: f64| round(x * 1e9) / 1e9;
    let mut snapped = min + floor((clamped - min) / step + 0.5) * step;
    if snapped > max && (tidy(snapped) != max || tidy(min) != min || tidy(step) != step) {
        snapped -= step;
    }
    tidy(snapped).clamp(min, max)
}

/// Shared form-control row and authored state for native controls
/// (`LLP 1258.001` D1, `P11`). Emits nothing for unpresented `Radio`.
#[cfg(exact_native)]
pub(super) fn form_control_row(
    node: u32,
    kind: exact_scene::Kind,
    properties: &Properties,
    authored_state: &mut (u32, u32),
) -> Option<exact_scene::FormControl> {
    use exact_scene::{FormControl, Kind};
    match kind {
        Kind::Select if crate::native::search_control(properties.carried().as_deref()) => {
            Some(FormControl::new(node, 1 << 8, 0., 0., 0., 0.))
        }
        Kind::Checkbox | Kind::Switch => {
            let crate::forms::FormState::Toggle { checked, mixed } =
                crate::forms::FormState::read(kind, properties)?
            else {
                return None;
            };
            if checked {
                authored_state.0 |= exact_scene::state::CHECKED;
            }
            let flags = u32::from(checked) | (u32::from(mixed) << 1);
            Some(FormControl::new(node, flags, 0.0, 0.0, 1.0, 1.0))
        }
        #[cfg(any(not(exact_core_product), exact_file_input))]
        Kind::File => {
            let m = u32::from(properties.flag(PropId::Multiple as u16) == Some(true));
            Some(FormControl::new(node, m << 5, 0., 0., 0., 0.))
        }
        #[cfg(any(not(exact_core_product), exact_date_input))]
        Kind::Date | Kind::Time => {
            let set = properties.carried()?;
            let bound = |id| {
                let text = column_text(set.as_ref(), id)?;
                if kind == Kind::Time {
                    text.with_str(exact_core_plan::clock_minutes).map(f32::from)
                } else {
                    text.with_str(exact_stdlib::time::iso_day).map(|d| d as f32)
                }
            };
            let (min, max) = (bound(PropId::Min), bound(PropId::Max));
            let flags = (u32::from(min.is_some()) << 3) | (u32::from(max.is_some()) << 4);
            (flags != 0).then(|| {
                FormControl::new(
                    node,
                    flags,
                    0.0,
                    min.unwrap_or(0.0),
                    max.unwrap_or(0.0),
                    0.0,
                )
            })
        }
        Kind::Range => {
            let crate::forms::FormState::Range {
                value,
                min,
                max,
                step,
            } = crate::forms::FormState::read(kind, properties)?
            else {
                return None;
            };
            range_position(value, min, max, authored_state);
            Some(FormControl::new(
                node,
                1 << 2,
                value as f32,
                min as f32,
                max as f32,
                step.unwrap_or(0.0) as f32,
            ))
        }
        _ => None,
    }
}

#[cfg(any(exact_native, feature = "painted-range"))]
pub(super) fn range_position(value: f64, min: f64, max: f64, state: &mut (u32, u32)) {
    let span = max - min;
    if span > 0.0 {
        state.0 |= exact_scene::state::VALUED;
        state.1 = (((value - min) / span).clamp(0.0, 1.0) * 1e6 + 0.5) as u32;
    }
}

/// Carried `PropId::AccessibilityKeyShortcuts` string (`Table::Shortcut`, `LLP 1258.001` D2).
#[cfg(any(exact_shortcuts, all(exact_native, exact_host_appkit)))]
pub(super) fn shortcut_prop(properties: &Properties) -> Option<String> {
    owned_text(properties, PropId::AccessibilityKeyShortcuts).filter(|v| !v.trim().is_empty())
}

#[cfg(exact_native)]
pub(super) fn uses_reorder(uses: &exact_core_plan::Counts) -> bool {
    uses.contains_key("handlers.event.reorderdrop")
        || uses.contains_key("prop.reorderFor")
        || uses.contains_key("prop.reorderGroup")
}

#[cfg(exact_native)]
impl<const SELECT: u32> crate::publication::Sites<SELECT> {
    /// Refresh rows exist only for scrollers with an authored pull handler or spinner state.
    pub(super) fn publish_refresh(
        &self,
        sides: &mut exact_scene::Sides,
        node: u32,
        kind: exact_scene::Kind,
        declaration: u32,
        properties: &Properties,
    ) {
        if !self.refresh || kind != exact_scene::Kind::Scroll {
            return;
        }
        let has_handler = declaration != exact_core_plan::lists::VIEW
            && self
                .plan
                .node(exact_plan::NodesId(declaration))
                .handlers
                .iter()
                .any(|id| self.plan.handler(id).event == exact_plan::EventKind::Refresh);
        let carried = properties.carried();
        let refreshing_prop = carried
            .as_ref()
            .and_then(|set| set.get(PropId::Refreshing as u16));
        if !has_handler && refreshing_prop.is_none() {
            return;
        }
        let refreshing = matches!(refreshing_prop, Some(Value::Bool(true)));
        let flags = u32::from(refreshing) | (u32::from(has_handler) << 1);
        crate::publication::side(sides, exact_scene::Refresh::new(node, flags));
    }
}

/// An identity transform still needs a row when it carries a presentation policy.
#[cfg(exact_native)]
pub(super) fn transform_row(
    node: u32,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
    policy: exact_core_plan::presentation::Presentation,
) -> Option<exact_scene::Transform> {
    let scale = paint
        .and_then(|p| p.scale)
        .filter(|n| n.is_finite())
        .unwrap_or(1.0);
    let [mut tx, mut ty] = paint.and_then(|p| p.translate).unwrap_or_default();
    let mut policy = policy;
    if let Some(paint) = paint {
        // Keep the same policy and keys. The next change starts at the model
        // value reached during direct manipulation, including a reversal.
        if let Some(list) = paint.transition {
            list.apply(&mut policy);
        }
        if paint.skip_transition[0] {
            // Distinguish none from a zero-duration linear transition.
            let disabled = exact_scene::TransitionTiming {
                curve: u32::MAX,
                ..Default::default()
            };
            policy.timing = [disabled; 4];
            policy.background = disabled;
            policy.rotate = disabled;
        }
        if let Some(duration) = paint.layout_duration {
            policy.layout.duration = duration;
        }
        if paint.skip_transition[1] {
            policy.layout = Default::default();
        }
    }
    if let Some([x, y]) = paint.and_then(|p| p.scale_origin) {
        // Scaling around P with a centre-anchored layer adds (P - centre) * (1 - scale).
        tx += x * (1. - scale);
        ty += y * (1. - scale);
        // Recomputing the pivot on resize is not a translate transition.
        policy.transitions &= !4;
        if policy.transitions & 1 != 0 {
            policy.transitions |= 32;
        }
    }
    let [tx_pct, ty_pct] = paint.and_then(|p| p.translate_percent).unwrap_or_default();
    let tz = paint.and_then(|p| p.translate_z).unwrap_or(0.0);
    let [tx, ty, tx_pct, ty_pct, tz] =
        [tx, ty, tx_pct, ty_pct, tz].map(|v| if v.is_finite() { v } else { 0.0 });
    let ([axis_x, axis_y, axis_z], angle) = paint
        .and_then(|p| p.rotation)
        .map(exact_core_plan::paint::Rotation::transform)
        .unwrap_or(exact_core_plan::paint::IDENTITY_ROTATION);
    if [tx, ty, tx_pct, ty_pct, tz, angle] == [0.0; 6] && scale == 1.0 && !policy.styled() {
        return None;
    }
    Some(exact_scene::Transform::new(
        node,
        tx,
        ty,
        tx_pct,
        ty_pct,
        tz,
        scale,
        angle,
        axis_x,
        axis_y,
        axis_z,
        policy.continuous.into(),
        policy.touch,
        policy.transitions,
        policy.timing[0],
        policy.timing[1],
        policy.timing[2],
        policy.timing[3],
        policy.layout,
        policy.rotate,
        policy.background,
    ))
}

/// Only non-default styles or hidden edges need a presenter (LLP 1172.002 E7).
#[cfg(exact_native)]
pub(super) fn scroll_edge_row(
    node: u32,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
) -> Option<exact_scene::ScrollEdge> {
    let paint = paint?;
    let (effect, soft, hard) =
        exact_schema::ScrollEdgeEffect::unpack_style(paint.scroll_edge_effect);
    let hidden = u32::from(paint.scroll_edge_hidden);
    (effect | soft | hard | hidden != 0)
        .then(|| exact_scene::ScrollEdge::new(node, effect, soft, hard, hidden))
}

/// Tactile press feedback (`press_opacity`, `press_opacity_to`, `press_scale`,
/// `press_background_color`) projected onto `Table::PressFeedback`. Returns `None` when
/// every press property is absent or at its resting default.
#[cfg(exact_native)]
pub(super) fn press_feedback_row(
    node: u32,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
) -> Option<exact_scene::PressFeedback> {
    use exact_scene::motion::press_flag;
    let paint = paint?;
    let (mut flags, mut opacity, mut scale) = (0u32, 1.0, 1.0);
    if let Some(abs) = paint.press_opacity_to.filter(|v| v.is_finite()) {
        flags |= press_flag::HAS_OPACITY | press_flag::OPACITY_ABSOLUTE;
        opacity = abs.clamp(0.0, 1.0);
    } else if let Some(mul) = paint
        .press_opacity
        .filter(|v| exact_core_plan::paint::press_opacity_active(*v))
    {
        flags |= press_flag::HAS_OPACITY;
        opacity = mul.clamp(0.0, 1.0);
    }
    if let Some(s) = paint
        .press_scale
        .filter(|v| exact_core_plan::paint::press_scale_active(*v))
    {
        flags |= press_flag::HAS_SCALE;
        scale = s;
    }
    let (bg_light, bg_dark) = match paint.press_background_color {
        Some([l, d]) => {
            flags |= press_flag::HAS_BG;
            (l, d)
        }
        None => (0, 0),
    };
    (flags != 0)
        .then(|| exact_scene::PressFeedback::new(node, opacity, scale, bg_light, bg_dark, flags))
}

/// Resolved CSS keyframe animations (`animation` and `-exact-exit-animation`) projected onto
/// `Table::KeyframeAnim` via compact `EXKA` v1 base64 wire.
#[cfg(exact_native)]
pub(super) fn keyframe_anim_row(
    node: u32,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
) -> Result<Option<(exact_scene::KeyframeAnim, String)>, String> {
    use exact_core_plan::paint::{AnimEasing, AnimEntry};
    use exact_scene::motion::{anim_flag, encode_base64_wire, WireAnim, WireEasing, WireStop};
    let Some(paint) = paint else {
        return Ok(None);
    };
    let [enter, exit] = paint.animations;
    if enter.is_empty() && exit.is_empty() {
        return Ok(None);
    }
    let map_easing = |e: AnimEasing| match e {
        AnimEasing::Linear => WireEasing::Linear,
        AnimEasing::Ease => WireEasing::Ease,
        AnimEasing::EaseIn => WireEasing::EaseIn,
        AnimEasing::EaseOut => WireEasing::EaseOut,
        AnimEasing::EaseInOut => WireEasing::EaseInOut,
        AnimEasing::CubicBezier([x1, y1, x2, y2]) => WireEasing::CubicBezier {
            x1: f32::from_bits(x1),
            y1: f32::from_bits(y1),
            x2: f32::from_bits(x2),
            y2: f32::from_bits(y2),
        },
    };
    let map_entries = |slice: &[AnimEntry]| -> Vec<WireAnim> {
        slice
            .iter()
            .map(|e| WireAnim {
                name: e.name.as_ref().into(),
                duration_ms: f32::from_bits(e.duration_ms),
                delay_ms: f32::from_bits(e.delay_ms),
                iterations: f32::from_bits(e.iterations),
                infinite: e.infinite,
                paused: e.paused,
                direction: e.direction,
                fill_mode: e.fill_mode,
                easing: map_easing(e.easing),
                stops: e
                    .stops
                    .iter()
                    .map(|s| WireStop {
                        offset: f32::from_bits(s.offset),
                        easing: s.easing.map(map_easing),
                        opacity: s.opacity.map(f32::from_bits),
                        translate: s.translate.map(|t| t.map(f32::from_bits)),
                        scale: s.scale.map(f32::from_bits),
                        rotate: s.rotate.map(f32::from_bits),
                        background: s.background,
                    })
                    .collect(),
            })
            .collect()
    };
    let enter_wire = map_entries(enter);
    let exit_wire = map_entries(exit);
    let flags = u32::from(!enter_wire.is_empty()) * anim_flag::HAS_ENTER
        | u32::from(!exit_wire.is_empty()) * anim_flag::HAS_EXIT;
    let wire = encode_base64_wire(&enter_wire, &exit_wire)
        .map_err(|e| format!("node {node} keyframe animation wire encoding failed: {e}"))?;
    Ok(Some((exact_scene::KeyframeAnim::new(node, flags), wire)))
}

#[cfg(all(exact_native, exact_host_appkit))]
pub(super) fn uses_pointer(uses: &exact_core_plan::Counts) -> bool {
    [
        "style.cursor",
        "handlers.event.pointerdown",
        "handlers.event.pointermove",
        "handlers.event.pointerup",
        "handlers.event.wheel",
        "handlers.event.historyswipe",
    ]
    .iter()
    .any(|key| uses.contains_key(*key))
}

#[cfg(all(exact_native, exact_host_appkit))]
pub(super) fn keyboard_hints(
    carried: Option<&dyn Set>,
    paste: bool,
    node: u32,
    sides: &mut exact_scene::Sides,
) -> Result<(), exact_core::CoreFault> {
    let get = |id: PropId| carried?.get(id as u16);
    let (rank, explicit) = match get(PropId::TabIndex) {
        Some(Value::Int(rank)) => (*rank, 1),
        _ => (0, 0),
    };
    let retain = matches!(get(PropId::RetainFocus), Some(Value::Bool(true)));
    let activation = match get(PropId::ReturnPresses) {
        Some(Value::Str(policy)) => policy.with_str(|word| match word {
            "descendants" => 2,
            "none" => 1,
            _ => 0,
        }),
        _ => 0,
    };
    let search = crate::native::search_control(carried);
    let flags = explicit
        | (u32::from(search) << 5)
        | (u32::from(retain) << 1)
        | (activation << 2)
        | (u32::from(paste) << 4);
    let hints = exact_scene::KeyboardHints::new(node, flags, rank);
    #[cfg(exact_mac_type_select)]
    if let Some(reading) = carried
        .and_then(|set| column_text(set, PropId::TypeSelect))
        .filter(|s| !s.with_str(str::is_empty))
    {
        crate::publication::insert(sides, hints, reading.try_string()?);
        return Ok(());
    }
    if flags != 0 {
        crate::publication::side(sides, hints);
    }
    Ok(())
}

#[cfg(all(exact_native, exact_host_appkit))]
pub(super) fn pointer_target(
    plan: &exact_plan::Plan,
    site: exact_core_plan::Site,
    node: u32,
    sides: &mut exact_scene::Sides,
) {
    use exact_core_plan::BindingKey;
    use exact_plan::{EventKind, NodesId};
    if site.declaration == exact_core_plan::lists::VIEW {
        return;
    }
    let item = plan.node(NodesId(site.declaration));
    let mut flags = [0u32; 5];
    for id in item.handlers.iter() {
        match plan.handler(id).event {
            EventKind::Pointerdown => flags[0] = 1,
            EventKind::Pointermove => flags[1] = 1,
            EventKind::Pointerup => flags[2] = 1,
            EventKind::Wheel => {
                let veto = exact_core_plan::wheel_consumption(plan, plan.handler(id).action)
                    .expect("conditional wheel veto refused at admission");
                flags[3] = 1 + u32::from(veto);
            }
            EventKind::Historyswipe => flags[4] = 1,
            _ => {}
        }
    }
    let cursor = exact_core_plan::node_bindings(plan, &item)
        .filter(|b| b.is_style(exact_schema::StyleId::Cursor))
        .find_map(|b| b.direct_text(plan))
        .unwrap_or("");
    let [down, motion, up, wheel, history] = flags;
    if down | motion | up | wheel | history != 0 || !cursor.is_empty() {
        let row = exact_scene::PointerTarget::new(node, down, motion, up, wheel, 0, 0);
        crate::publication::insert(sides, row, cursor.into());
    }
}

#[cfg(exact_markdown_runs)]
pub(crate) mod markdown;

#[cfg(not(any(exact_core_no_std, exact_no_markdown)))]
pub(super) fn markdown_text(text: &str) -> String {
    exact_markdown::pieces(text)
        .into_iter()
        .map(|p| p.text)
        .collect()
}

#[cfg(all(exact_native, not(any(exact_core_no_std, exact_no_markdown))))]
pub(super) fn publish_markdown_links(
    sides: &mut exact_scene::Sides,
    node: u32,
    properties: &Properties,
    pieces: &[exact_markdown::Piece],
) {
    use std::fmt::Write;
    if !properties.carried().is_some_and(|set| {
        column_text(set.as_ref(), PropId::Dataset)
            .is_some_and(|dataset| dataset.with_str(exact_core_plan::presentation::markdown_links))
    }) {
        return;
    }
    let mut links = String::new();
    let mut start = 0;
    for piece in pieces {
        let length = piece.text.encode_utf16().count();
        let href = &piece.href;
        if length > 0 && web_link(href) {
            writeln!(links, "{start}:{length}:{href}").unwrap();
        }
        start += length;
    }
    if !links.is_empty() {
        crate::publication::insert(sides, exact_scene::ParagraphLinks::new(node), links);
    }
}

#[cfg(all(exact_native, not(any(exact_core_no_std, exact_no_markdown))))]
fn web_link(href: &str) -> bool {
    let Some((scheme, rest)) = href.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && !authority.is_empty()
        && !authority.contains('@')
        && !href
            .chars()
            .any(|c| c == '\\' || c.is_control() || c.is_whitespace())
}

pub(super) fn markdown_in(set: Option<&dyn Set>) -> bool {
    set.is_some_and(|set| {
        column_text(set, PropId::Markup)
            .is_some_and(|s| s.with_str(|m| m.eq_ignore_ascii_case("markdown")))
    })
}

/// Carried `PropId::Target` string on a link node (`LLP 1212.002` D3).
pub(super) fn target_prop(properties: &Properties) -> Option<String> {
    match properties.carried()?.get(PropId::Target as u16) {
        Some(Value::Str(s)) => s.try_string().ok(),
        #[cfg(all(exact_native, exact_host_appkit))]
        None if shortcut_prop(properties)
            .as_deref()
            .is_some_and(exact_core_plan::native_tables::appkit_settings_shortcut) =>
        {
            Some("settings".into())
        }
        _ => None,
    }
}

pub(super) fn control_is(
    properties: Option<&exact_core::scene_delta::Properties>,
    fallback: Option<&str>,
    kind: &str,
) -> bool {
    let set = properties.and_then(|p| p.carried());
    match set.as_deref().and_then(|s| column_text(s, PropId::Type)) {
        Some(s) => s.with_str(|value| value.eq_ignore_ascii_case(kind)),
        None => fallback.is_some_and(|value| value.eq_ignore_ascii_case(kind)),
    }
}

#[cfg(not(exact_core_no_std))]
pub(super) fn dialog_command_of<const DATA: bool, const SELECT: u32>(
    session: &exact_core_plan::Session<DATA, SELECT>,
    id: exact_core::SlotId,
) -> Option<(String, String)> {
    let props = session.reader().get(id)?.properties;
    let cmd = owned_text(&props, PropId::Command)?;
    let target = owned_text(&props, PropId::Commandfor)?;
    (!cmd.is_empty() && !target.is_empty()).then_some((cmd, target))
}

#[cfg(not(exact_core_no_std))]
pub(super) fn run_dialog_command_button<const DATA: bool, const SELECT: u32>(
    session: &mut exact_core_plan::Session<DATA, SELECT>,
    command: &str,
    target_id: &str,
) -> exact_engine_api::Verdict {
    let reader = session.reader();
    let found = (0..reader.len()).any(|i| {
        reader.node_at(i).is_some_and(|row| {
            row.properties
                .string(exact_core::scene_delta::StringProperty::Id)
                .is_some_and(|id| id == target_id)
        })
    });
    if !found {
        return exact_engine_api::Verdict::CommitRefused;
    }
    match command {
        "show-modal" => session.open_modal(target_id),
        "close" | "request-close" => {
            session.close_modal(target_id);
        }
        _ => return exact_engine_api::Verdict::CommitRefused,
    }
    exact_engine_api::Verdict::Accepted
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Where the node a host numbers `node` comes from in the plan, for a comparison that
    /// holds two engines' nodes to one place: the declaration that made it and, for a node
    /// a region mounted, its row's key, which is its address in the region's render. A
    /// generic method no product calls, so no product holds it.
    #[doc(hidden)]
    pub fn place(&self, node: u32) -> Option<(u32, Option<String>)> {
        let session = self.session.as_ref()?;
        let id = self
            .view
            .numbers
            .id(node)
            .or_else(|| session.reader().resolve(node))?;
        let core = session.core();
        let (_, site) = self.view.sites.site(core, id)?;
        let key = core.repeated_row(id).and_then(|row| match row.key(0) {
            Some(exact_core::keyed::Scalar::Utf8(key)) => Some(key.clone()),
            _ => None,
        });
        Some((site.declaration, key))
    }
}

#[cfg(any(exact_canvas_images, not(exact_core_no_std)))]
pub(crate) fn image_edges(
    row: &exact_core::scene_delta::TextNode,
) -> Result<u32, exact_core::CoreFault> {
    let Some(set) = row.properties.carried() else {
        return Ok(0);
    };
    let Some(text) = column_text(set.as_ref(), PropId::SafeAreaExtend) else {
        return Ok(0);
    };
    let dir = if row
        .layout
        .is_some_and(|l| l.direction == exact_core_plan::Direction::Rtl)
    {
        exact_schema::Direction::Rtl
    } else {
        exact_schema::Direction::Ltr
    };
    Ok(dir.image_edges(&text.try_string()?).unwrap_or_default())
}

/// Returns `true` when carried `PropId::Loading` is `"lazy"` (case-insensitive).
#[cfg_attr(not(any(exact_canvas_images, feature = "ssr")), allow(dead_code))]
pub(crate) fn image_is_lazy(props: &Properties) -> bool {
    props.carried().is_some_and(|set| {
        column_text(set.as_ref(), PropId::Loading)
            .is_some_and(|s| s.with_str(|v| v.eq_ignore_ascii_case("lazy")))
    })
}

/// Computes the scaled `fraction * 1e6` state word for `Kind::Progress` nodes.
pub(crate) fn progress_valued_state(
    props: &Properties,
) -> Result<Option<u32>, exact_core::CoreFault> {
    let Some(value) = props.owned(exact_core::scene_delta::StringProperty::Value)? else {
        return Ok(None);
    };
    let number = |s: &str| s.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    let value = number(&value);
    let max = owned_text(props, PropId::Max)
        .as_deref()
        .and_then(number)
        .filter(|m| *m > 0.)
        .unwrap_or(1.);
    let fraction = value.unwrap_or(0.).clamp(0., max) / max;
    Ok(Some((f64::from(fraction * 1e6) + 0.5) as u32))
}

#[cfg(all(test, exact_native))]
mod material_tests;

#[cfg(exact_advisory)]
pub(super) fn control_hint(
    kind: exact_scene::Kind,
    role: u32,
    set: Option<&dyn Set>,
) -> Result<Option<String>, exact_core::CoreFault> {
    use exact_scene::{Kind, Role};
    let Some(hint) = set.and_then(|s| column_text(s, PropId::AccessibilityHint)) else {
        return Ok(None);
    };
    match kind {
        Kind::Button | Kind::Pressable | Kind::Field | Kind::Switch => {}
        Kind::NativeView => return Ok(None),
        _ if role == Role::Link as u32 || role == Role::Image as u32 => {}
        _ => return Ok(None),
    }
    let hint = hint.try_string()?;
    Ok((!hint.is_empty()).then_some(hint))
}

pub(super) fn display_fields(
    row: &exact_core::scene_delta::TextNode,
    kind: exact_scene::Kind,
) -> Result<exact_core::scene_delta::DisplayFields, exact_core::CoreFault> {
    use exact_scene::Kind;
    let mut fields = row.display_fields(
        kind == Kind::Text,
        matches!(kind, Kind::Field | Kind::Select)
            || (cfg!(all(
                exact_native,
                any(not(exact_core_product), exact_date_input)
            )) && matches!(kind, Kind::Date | Kind::Time)),
    )?;
    // An empty bound value can match an option. Only an unbound select defaults
    // to its first enabled option.
    #[cfg(any(
        not(exact_core_product),
        all(exact_select_control, not(exact_host_appkit))
    ))]
    if kind == Kind::Select && fields.text.is_none() {
        fields.text = row.properties.owned(StringProperty::Value)?;
    }
    // The heading row carries the weight of a system face. Hosts resolve any other family
    // from the text style row.
    #[cfg(all(exact_typography, exact_family_headings))]
    if let (Some(_), Some(text), Some(layout)) =
        (fields.heading, &mut fields.typography, row.layout)
    {
        if text.face.family >= 3 {
            text.weight = layout.text.scene_weight(false).into();
        }
    }
    #[cfg(all(exact_native, any(not(exact_core_product), exact_file_input)))]
    if kind == Kind::File {
        if let Some(set) = row.properties.carried() {
            if let Some(accept) = column_text(set.as_ref(), PropId::Accept) {
                fields.text = Some(accept.try_string()?);
            }
        }
    }
    if kind == Kind::Text
        && fields.label.is_none()
        && row
            .properties
            .string(StringProperty::SemanticTag)
            .is_some_and(|tag| tag == "option")
    {
        fields.label = row.properties.owned(StringProperty::Value)?;
    }
    Ok(fields)
}
