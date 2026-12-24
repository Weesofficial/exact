//! Apple timings are resolved once per plan and gated per mounted row. Rotation, scale,
//! opacity and dimensions come from the mounted row, including in keyed lists.
pub use crate::paint::rotates;
pub use crate::translate::UIKIT_GROUPED_ROW_INSET;

pub mod literals;
pub use crate::code::VIEWPORT_GUARD;
use crate::sites::{enclosing, literal_prop, node_bindings, BindingKey};
use crate::{code::scalar_choice, AdmissionHost, Declaration, StyleLink, BOUND_STYLE, GUARD_CALLS};
use exact_motion::{Easing, Property, TimingFunction, Transition, TransitionProperty, Transitions};
use exact_plan::{
    BindingKind, BindingsId, BindingsRow, EventKind, NodesId, NodesRow, Opcode, Plan, StrId, Value,
};
pub use exact_scene::TransitionTiming;
use exact_schema::{PropId, StyleId};
use std::{borrow::Cow, collections::BTreeMap};

/// Active policies, sorted by declaration, including drag handles and their targets.
pub type Policies = Box<[(u32, Presentation)]>;

#[derive(Debug, Default, Clone, Copy)]
pub struct Presentation {
    /// The declaration owns edge overrides. The mounted order decides adjacency.
    pub grouped_edges: u32,
    pub continuous: bool,
    pub smooth_scroll: bool,
    /// Fixed control hit extensions in top, right, bottom, left order.
    pub slop: [f32; 4],
    /// A local selection boundary. Unspecified children inherit from their owner.
    pub selection: Option<bool>,
    /// Low two bits select auto, none, pan-x or pan-y. Bits 2 and 3
    /// request incremental pan deltas and the matching release velocity.
    pub touch: u32,
    /// Bits 0..3 select scale, opacity, translate and height respectively.
    /// Bit 5 binds translation to a scale pivot instead of a separate transition.
    pub transitions: u32,
    pub timing: [TransitionTiming; 4],
    /// Bit 4 governs the box independently of CSS property transitions.
    pub layout: TransitionTiming,
    /// Bit 6 animates the native layer that paints the background.
    pub background: TransitionTiming,
    /// Bit 7 animates the layer’s planar rotation.
    pub rotate: TransitionTiming,
    /// A handle carries the distance to its ancestor, never a global id.
    pub depth: u32,
    pub photo: bool,
    pub target: bool,
}

pub fn hears_pan(plan: &Plan) -> bool {
    plan.handlers.iter().any(|h| h.event == EventKind::Pan)
}

pub(crate) fn owns_drag(plan: &Plan, node: &NodesRow) -> bool {
    may_have_gesture(plan, node)
        || node_bindings(plan, node).any(|b| {
            b.is_prop(PropId::ReorderFor)
                || b.is_prop(PropId::HeightDragFor)
                || b.is_prop(PropId::TransformDragFor)
        })
}

// Local to rotation checks. Closed choices need no arithmetic on their results.
const DEGREES: u32 = 2;
pub const ROTATION_GUARDS: u32 = BOUND_STYLE | GUARD_CALLS | VIEWPORT_GUARD | DEGREES;

pub(crate) struct RotationChecks {
    pub node: fn(&Plan, &NodesRow, AdmissionHost, StyleLink, bool) -> bool,
    pub photo: Option<fn(&Plan, NodesId) -> Option<(NodesId, BindingsId)>>,
}

impl crate::paint::PaintUnit {
    /// `CHOICES` links guard checks for computed rotations. `PHOTO` links the
    /// ancestor check for a plan with a `transformDragFor` handle.
    pub const fn with_rotation<const CHOICES: bool, const PHOTO: bool>(self) -> Self {
        if CHOICES {
            self.rotation_checks::<BOUND_STYLE, PHOTO>()
        } else {
            self.rotation_checks::<0, PHOTO>()
        }
    }

    pub const fn rotation_checks<const SELECT: u32, const PHOTO: bool>(mut self) -> Self {
        self.rotation = Some(
            &const {
                RotationChecks {
                    node: rotation_on_node_with::<SELECT>,
                    photo: if PHOTO {
                        Some(photo_rotation::<SELECT>)
                    } else {
                        None
                    },
                }
            },
        );
        self
    }

    pub const fn with_scale_origin(mut self) -> Self {
        self.scale_origin = Some(scale_origin);
        self
    }
}

/// AppKit can take a settled Boolean directly. Other presenters also check
/// its inputs at the mount. Select only the readers each presenter needs.
pub fn rotation_guards(p: &Plan, host: AdmissionHost) -> u32 {
    let mut guards = BOUND_STYLE;
    for node in p.nodes.iter() {
        for b in node_bindings(p, &node).filter(|b| b.is_style(StyleId::Rotate)) {
            let degrees = angles::<ROTATION_GUARDS>(p, &b, false) == Some(Angles::Degrees);
            if degrees {
                guards |= DEGREES;
            } else if host == AdmissionHost::AppKit && !crate::computed::inline_guard_calls(p, &b) {
                continue;
            }
            // Omit each reader in turn so a derive can require either or both.
            if !scalar_choice::<VIEWPORT_GUARD>(p, node.arm, &b, false, degrees) {
                guards |= GUARD_CALLS;
            }
            if !p.resources.is_empty()
                && !scalar_choice::<GUARD_CALLS>(p, node.arm, &b, true, degrees)
            {
                guards |= VIEWPORT_GUARD;
            }
        }
    }
    guards
}

/// UIKit gestures and rotation transitions need a planar pose.
pub fn rotation_on_node<const CHOICES: bool>(p: &Plan, node: &NodesRow) -> bool {
    let check = if CHOICES {
        rotation_on_node_with::<ROTATION_GUARDS>
    } else {
        rotation_on_node_with::<0>
    };
    check(p, node, AdmissionHost::UIKit, css_declaration, CHOICES)
}

/// Literals pair in declaration order. A computed rotation needs the
/// mount's sole operand and a type check in that mount's scope.
fn rotation_on_node_with<const SELECT: u32>(
    p: &Plan,
    node: &NodesRow,
    host: AdmissionHost,
    parse: StyleLink,
    calls: bool,
) -> bool {
    let planar = match host {
        AdmissionHost::AppKit | AdmissionHost::AndroidCanvas => true,
        _ => {
            let Some(gesture) = gesture_owner::<false>(p, node) else {
                return false;
            };
            gesture != DatasetKey::Absent
                || node_bindings(p, node).any(|b| {
                    if !b.is_style(StyleId::Transition) {
                        return false;
                    }
                    let mut policy = Presentation::default();
                    policy.css(p, &b, parse, true).is_some() && policy.transitions & 128 != 0
                })
        }
    };
    let fields = |style| node_bindings(p, node).filter(move |b| b.is_style(style));
    let mut axes = fields(StyleId::RotateAxis);
    let mut computed = false;
    fields(StyleId::Rotate).enumerate().all(|(index, angle)| {
        if !axes
            .next()
            .is_some_and(|axis| p.code_at(axis.expr) == p.code_at(angle.expr))
        {
            return false;
        }
        let Some(domain) = angles::<SELECT>(p, &angle, planar) else {
            return false;
        };
        let degrees = domain == Angles::Degrees;
        computed |= crate::literal_value(p, &angle).is_none();
        if computed && index != 0 {
            return false;
        }
        let needs_scope = degrees
            || host != AdmissionHost::AppKit
            || SELECT & GUARD_CALLS != 0 && crate::computed::inline_guard_calls(p, &angle);
        !computed || !needs_scope || scalar_choice::<SELECT>(p, node.arm, &angle, calls, degrees)
    }) && axes.next().is_none()
}

fn slop_edge(id: StyleId) -> Option<usize> {
    match id {
        StyleId::HitSlopTop => Some(0),
        StyleId::HitSlopRight => Some(1),
        StyleId::HitSlopBottom => Some(2),
        StyleId::HitSlopLeft => Some(3),
        _ => None,
    }
}

/// These declarations need a plan-wide presentation policy. Each mounted
/// row supplies its rotation directly from paint.
pub fn resolves_policy(b: &BindingsRow) -> bool {
    let Some(id) = b.style_id() else {
        return b.is_prop(PropId::HeightDragFor) || b.is_prop(PropId::TransformDragFor);
    };
    slop_edge(id).is_some()
        || matches!(
            id,
            StyleId::CornerShape
                | StyleId::ScrollBehavior
                | StyleId::TouchAction
                | StyleId::Transition
                | StyleId::LayoutTransition
                | StyleId::TransformOrigin
        )
}

// Dynamic paint resolves token names before parsing. In a decoded plan, a
// token named "1turn" could move a container admitted for an identity pose.
fn rotation_value(plan: &Plan, value: &Value) -> Option<([f32; 3], f32)> {
    if value
        .as_str()
        .is_some_and(|s| crate::theme::any_token(plan, s).is_some())
    {
        return None;
    }
    crate::paint::rotation(value)
}

/// Signed degrees for a literal rotation on AppKit or the Android canvas.
pub fn planar_rotation(plan: &Plan, binding: &BindingsRow) -> Option<f32> {
    if !rotates(binding) {
        return None;
    }
    let value = crate::literal_value(plan, binding)?;
    planar_degrees(rotation_value(plan, &value)?)
}

/// Affine presenters turn a negative z axis into the opposite angle.
pub fn planar_degrees(([x, y, z], angle): ([f32; 3], f32)) -> Option<f32> {
    (x == 0. && y == 0.).then_some(if z < 0. { -angle } else { angle })
}

/// Sorted by property after applying the last declaration for each property.
#[derive(Clone, Debug, PartialEq)]
pub struct CssList(pub Cow<'static, [(u32, TransitionTiming)]>);

// The literal parser rejects non-finite timing components.
impl Eq for CssList {}

impl CssList {
    fn compatible(&self, other: &Self) -> bool {
        let delays = |&(bit, timing): &(u32, TransitionTiming)| (bit, timing.delay);
        self.0.iter().map(delays).eq(other.0.iter().map(delays))
    }

    pub fn apply(&self, policy: &mut Presentation) {
        for &(bit, timing) in self.0.iter() {
            match bit {
                64 => policy.background = timing,
                128 => policy.rotate = timing,
                _ => policy.timing[bit.trailing_zeros() as usize] = timing,
            }
            policy.transitions |= bit;
        }
    }
}

pub fn css_declaration(_: &Plan, _: &BindingsRow, value: &Value) -> Option<Declaration> {
    use TransitionProperty::Property as Named;
    let mut timings = BTreeMap::new();
    for row in Transitions::parse(transition_text(value)?).ok()?.0 {
        let bit = match row.property {
            Named(Property::Scale) => 1,
            Named(Property::Opacity) => 2,
            Named(Property::Translate) => 4,
            Named(Property::Height) => 8,
            Named(Property::BackgroundColor) => 64,
            Named(Property::Rotate) => 128,
            _ => return None,
        };
        timings.insert(bit, Presentation::timing(&row)?);
    }
    Some(Declaration::Transition(CssList(Cow::Owned(
        timings.into_iter().collect(),
    ))))
}

impl Presentation {
    pub fn styled(self) -> bool {
        self.continuous || self.touch != 0 || self.transitions != 0 || self.target
    }

    fn timing(row: &Transition) -> Option<TransitionTiming> {
        let mut t = TransitionTiming {
            duration: row.duration as f32,
            delay: row.delay as f32,
            ..Default::default()
        };
        if !t.delay.is_finite() || !t.duration.is_finite() {
            return None;
        }
        t.curve = match row.timing {
            TimingFunction::Easing(Easing::Linear) => 0,
            TimingFunction::Easing(Easing::Ease) => 1,
            TimingFunction::Easing(Easing::EaseIn) => 2,
            TimingFunction::Easing(Easing::EaseOut) => 3,
            TimingFunction::Easing(Easing::EaseInOut) => 4,
            TimingFunction::Easing(Easing::CubicBezier { x1, y1, x2, y2 }) => {
                [t.x1, t.y1, t.x2, t.y2] = [x1, y1, x2, y2].map(|n| n as f32);
                if !t.y1.is_finite() || !t.y2.is_finite() {
                    return None;
                }
                6
            }
            TimingFunction::Spring(spring) => {
                t.stiffness = spring.stiffness as f32;
                t.damping = spring.damping as f32;
                t.mass = spring.mass as f32;
                if !t.stiffness.is_finite()
                    || t.stiffness <= 0.0
                    || !t.damping.is_finite()
                    || !t.mass.is_finite()
                    || t.mass <= 0.0
                {
                    return None;
                }
                t.duration = spring.settle_time(1., 0.) as f32;
                5
            }
            _ => return None,
        };
        Some(t)
    }

    fn layout_transition(&mut self, text: &str) -> Option<()> {
        let rows = Transitions::parse(text).ok()?;
        self.transitions &= !16;
        if let Some(row) = rows.matching(Property::Layout) {
            self.layout = Self::timing(row)?;
            self.transitions |= 16;
        }
        Some(())
    }

    fn css(&mut self, plan: &Plan, b: &BindingsRow, parse: StyleLink, choices: bool) -> Option<()> {
        let mut first: Option<CssList> = None;
        crate::binding_closed_values(plan, b, |value| {
            if transition_text(&value)? == "none" {
                return Some(());
            }
            let Declaration::Transition(list) = parse(plan, b, &value)? else {
                return None;
            };
            match &first {
                Some(base) => (base.compatible(&list) && (choices || base == &list)).then_some(()),
                None => {
                    first = Some(list);
                    Some(())
                }
            }
        })?;
        self.transitions &= 16;
        if let Some(list) = first {
            list.apply(self);
        }
        Some(())
    }

    fn style(&mut self, plan: &Plan, b: &BindingsRow, parse: Option<StyleLink>) -> Option<()> {
        let id = StyleId::from_bit(b.id.into())?;
        if let Some(edge) = slop_edge(id) {
            let value = crate::literal_value(plan, b)?;
            let length = match value {
                Value::Number(n) => n as f32,
                _ => crate::computed::parse_pixel_length_open(value.as_str()?)?,
            };
            if !length.is_finite() {
                return None;
            }
            self.slop[edge] = length.max(0.);
            return Some(());
        }
        if id == StyleId::Transition {
            return self.css(plan, b, parse?, true);
        }
        let literal = b.direct_text(plan);
        if id == StyleId::LayoutTransition {
            if let Some(text) = literal {
                return self.layout_transition(text);
            }
            let mut first: Option<(u32, TransitionTiming)> = None;
            crate::code::closed_values(plan, b, |value| {
                let text = transition_text(&value)?;
                if text == "none" {
                    return Some(());
                }
                let mut arm = Presentation::default();
                arm.layout_transition(text)?;
                if let Some((bits, layout)) = first {
                    arm.layout.duration = layout.duration;
                    if arm.transitions != bits || arm.layout != layout {
                        return None;
                    }
                } else {
                    first = Some((arm.transitions, arm.layout));
                }
                Some(())
            })?;
            let (bits, layout) = first.unwrap_or_default();
            self.layout = layout;
            self.transitions = (self.transitions & !16) | bits;
            return Some(());
        }
        let text = literal?;
        match id {
            StyleId::ScrollBehavior => {
                self.smooth_scroll = match text {
                    "smooth" => true,
                    "auto" => false,
                    _ => return None,
                }
            }
            StyleId::TouchAction => {
                self.touch = match text {
                    "auto" => 0,
                    "none" => 1,
                    "pan-x" => 2,
                    "pan-y" => 3,
                    _ => return None,
                }
            }
            StyleId::CornerShape => {
                self.continuous = match text {
                    "squircle" | "-exact-continuous" => true,
                    "round" => false,
                    _ => return None,
                }
            }
            _ => return None,
        }
        Some(())
    }
}

#[derive(PartialEq)]
enum Angles {
    Still,
    Moving,
    // The mount must prove the expression returns a number.
    Degrees,
}

fn angles<const SELECT: u32>(plan: &Plan, b: &BindingsRow, planar: bool) -> Option<Angles> {
    let ty = crate::direct(&plan.code_at(b.expr), Opcode::LoadDerive)
        .map(|id| plan.derives[id as usize].ty);
    let mut moves = false;
    let mut check = |value: Value| {
        if ty.is_some_and(|ty| !value.conforms(plan, ty)) {
            return None;
        }
        let rotation = rotation_value(plan, &value)?;
        moves |= if planar {
            planar_degrees(rotation)? % 360. != 0.
        } else {
            rotation.1 != 0.
        };
        Some(())
    };
    if let Some(value) = crate::literal_value(plan, b) {
        check(value)?;
    } else if SELECT & BOUND_STYLE != 0 {
        // An invalid literal in a closed choice must never fall back to numeric paint.
        let mut valid = true;
        let closed = crate::code::guarded_values::<SELECT>(plan, b, |value| {
            valid &= check(value).is_some();
            Some(())
        });
        if !valid {
            return None;
        }
        if closed.is_none() {
            return (SELECT & DEGREES != 0).then_some(Angles::Degrees);
        }
    } else {
        return None;
    }
    Some(if moves { Angles::Moving } else { Angles::Still })
}

pub fn carries(plan: &Plan, binding: &BindingsRow) -> bool {
    binding.kind == BindingKind::Style
        && (binding.id == StyleId::Scale as u16
            || (resolves_policy(binding)
                && Presentation::default()
                    .style(plan, binding, Some(css_declaration))
                    .is_some()))
}

/// A reduced-motion rule with no base transition selects an absent value
/// on the other branch (LLP 1223.001 D2).
pub fn transition_text(value: &Value) -> Option<&str> {
    match value {
        Value::Option(None) => Some("none"),
        _ => value.as_str().map(str::trim),
    }
}

/// The duration in seconds that a mount's layout timing text selects.
pub fn layout_duration(text: &str) -> Option<f32> {
    let mut policy = Presentation::default();
    policy.layout_transition(text)?;
    (policy.transitions & 16 != 0).then_some(policy.layout.duration)
}

fn layout_policy(plan: &Plan, binding: &BindingsRow) -> Option<Presentation> {
    if !binding.is_style(StyleId::LayoutTransition) {
        return None;
    }
    let mut policy = Presentation::default();
    policy.style(plan, binding, None)?;
    Some(policy)
}

/// A layout declaration that can move a box selects the Android presenter.
pub fn uses_layout_motion(plan: &Plan) -> bool {
    plan.bindings
        .iter()
        .any(|b| layout_policy(plan, &b).is_some_and(|p| p.transitions & 16 != 0))
}

/// A full turn leaves the canvas at identity, even in a computed arm.
pub fn uses_planar_rotation(plan: &Plan) -> bool {
    plan.bindings.iter().any(|b| {
        b.is_style(StyleId::Rotate)
            && matches!(
                angles::<ROTATION_GUARDS>(plan, &b, true),
                Some(Angles::Moving | Angles::Degrees)
            )
    })
}

pub(crate) fn android_motion_refusal(
    plan: &Plan,
    b: &BindingsRow,
    painted_leaf: bool,
) -> Option<&'static str> {
    let style = b.style_id()?;
    match style {
        StyleId::LayoutTransition => layout_policy(plan, b)
            .is_none_or(|p| !painted_leaf && p.transitions & 16 != 0)
            .then_some("value.style.layout_transition"),
        // The paint unit checks the choices on a leaf. Other nodes need a fixed identity.
        StyleId::Rotate | StyleId::RotateAxis if !painted_leaf => {
            if planar_rotation(plan, b).is_some_and(|angle| angle % 360. == 0.) {
                return None;
            }
            Some(if style == StyleId::Rotate {
                "value.style.rotate"
            } else {
                "value.style.rotate_axis"
            })
        }
        _ => None,
    }
}

/// AppKit plays layout, scale, opacity, translation and background color on native layers.
pub(crate) fn transition_supported(
    plan: &Plan,
    binding: &BindingsRow,
    host: AdmissionHost,
    parse: StyleLink,
) -> bool {
    let mut policy = Presentation::default();
    let valid = if binding.id == StyleId::Transition as u16 {
        policy.css(plan, binding, parse, host != AdmissionHost::AppKit)
    } else {
        policy.style(plan, binding, None)
    };
    valid.is_some()
        && (host != AdmissionHost::AppKit || policy.transitions & !(64 | 16 | 0b111) == 0)
}

pub fn drag(plan: &Plan, handle: NodesId, photo: bool) -> Option<(NodesId, u32)> {
    let node = plan.node(handle);
    let (prop, release) = if photo {
        (PropId::TransformDragFor, EventKind::Transformrelease)
    } else {
        (PropId::HeightDragFor, EventKind::Heightrelease)
    };
    let name = literal_prop(plan, &node, prop)?;
    let hears = |kind| node.handlers.iter().any(|h| plan.handler(h).event == kind);
    if !hears(release) || (photo && !hears(EventKind::Transformgeometry)) {
        return None;
    }
    let mut parent = handle;
    let mut found = None;
    for depth in 1..=plan.nodes.len() as u32 {
        let Some(id) = enclosing(plan, parent) else {
            break;
        };
        parent = id;
        if literal_prop(plan, &plan.node(id), PropId::Id) == Some(name) {
            if found.is_some() || (photo && enclosing(plan, id).is_none()) {
                return None;
            }
            found = Some((id, depth));
        }
    }
    found
}

/// Photo drags use an unrotated coordinate system from the handle to the root.
/// The target receives translation and scale from the gesture presenter.
fn photo_rotation<const SELECT: u32>(
    plan: &Plan,
    handle: NodesId,
) -> Option<(NodesId, BindingsId)> {
    crate::ancestor_nodes(plan, Some(handle), None)
        .into_iter()
        .find_map(|node| {
            let bindings = plan.node(node).bindings;
            let (id, angle) = bindings
                .iter()
                .map(|id| (id, plan.binding(id)))
                .filter(|(_, b)| b.is_style(StyleId::Rotate))
                .last()?;
            (angles::<SELECT>(plan, &angle, false) != Some(Angles::Still)).then_some((node, id))
        })
}

/// A missing, ambiguous or computed target must not leave an inert handle.
pub fn invalid_handles(plan: &Plan) -> impl Iterator<Item = (u32, &'static str)> + '_ {
    plan.nodes.iter().enumerate().filter_map(|(i, node)| {
        let prop = |id: PropId| node_bindings(plan, &node).any(|b| b.is_prop(id));
        let photo = prop(PropId::TransformDragFor);
        let sheet = prop(PropId::HeightDragFor);
        let geometry = node
            .handlers
            .iter()
            .any(|h| plan.handler(h).event == EventKind::Transformgeometry);
        let handle = NodesId(i as u32);
        match (photo, sheet, geometry) {
            (false, false, false) => None,
            (false, true, false) => drag(plan, handle, false)
                .is_none()
                .then_some((handle.0, "heightDragFor")),
            (true, false, true) if drag(plan, handle, true).is_some() => {
                photo_rotation::<ROTATION_GUARDS>(plan, handle).map(|(node, _)| (node.0, "rotate"))
            }
            _ => Some((handle.0, "transformDragFor")),
        }
    })
}

pub fn has_grouped_rows(plan: &Plan) -> bool {
    plan.bindings.iter().any(|b| grouped_row(&b))
}

pub fn grouped_row(b: &BindingsRow) -> bool {
    !b.written && b.is_prop(PropId::GroupedRowSeparator)
}

// Only delete= generates a trailing action. An authored swipe can use the same id.
fn generated_delete(b: &BindingsRow) -> bool {
    !b.written && b.is_prop(PropId::SwipeTrailing)
}

pub fn has_grouped_delete(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        let bindings = || node_bindings(plan, &node);
        bindings().any(|b| generated_delete(&b)) && bindings().any(|b| grouped_row(&b))
    })
}

// A leading grouped symbol has a reserved slot. UIKit supplies the glyph
// size only while the author leaves its fitting and typography to the cell.
fn list_symbol(plan: &Plan, node: &NodesRow) -> bool {
    if node.node_type != exact_schema::NodeType::Image as u8 {
        return false;
    }
    let mut leading = false;
    for b in node_bindings(plan, node) {
        use exact_schema::StyleId::*;
        match b.style_id() {
            Some(Width | Height | FontSize | FontWeight | ObjectFit) if b.written => return false,
            Some(Width) => leading = b.direct_text(plan) == Some("-exact-grouped-symbol-width"),
            _ => {}
        }
    }
    leading
}

fn grouped_edges(plan: &Plan, node: &NodesRow, uikit: bool) -> u32 {
    use exact_schema::StyleId::*;
    let mut edges = 1;
    for b in node_bindings(plan, node) {
        if uikit && generated_delete(&b) {
            edges |= 16;
        } else if b.written {
            edges |= match b.style_id() {
                Some(BorderWidthTop | BorderStyleTop) => 2,
                Some(BorderWidthBottom | BorderStyleBottom | BackgroundImage) => 4,
                _ => 0,
            };
        }
    }
    edges
}

pub fn resolve(plan: &Plan) -> Policies {
    resolve_with(plan, Some(css_declaration))
}

pub(crate) fn resolve_with(plan: &Plan, parse: Option<StyleLink>) -> Policies {
    resolve_for(plan, parse, AdmissionHost::CURRENT)
}

pub fn resolve_for(plan: &Plan, parse: Option<StyleLink>, host: AdmissionHost) -> Policies {
    use exact_schema::StyleId::{BackgroundColor, BorderWidthTop};
    let uikit = matches!(host, AdmissionHost::UIKit | AdmissionHost::Portable);
    let mut rows = BTreeMap::<u32, Presentation>::new();
    let selection = crate::uses_selection_group(plan);
    for (i, node) in plan.nodes.iter().enumerate() {
        let mut row = Presentation::default();
        if uikit && list_symbol(plan, &node) {
            row.grouped_edges = 8;
        }
        for b in node_bindings(plan, &node) {
            if grouped_row(&b) {
                row.grouped_edges |= grouped_edges(plan, &node, uikit);
            } else if host == AdmissionHost::UIKit
                && !b.written
                && matches!(b.style_id(), Some(BackgroundColor | BorderWidthTop))
            {
                row.grouped_edges |= match b.direct_text(plan) {
                    Some("-exact-grouped-ground" | "-exact-grouped-page-ground") => 32,
                    Some("-exact-grouped-card-fill") => 64,
                    Some("-exact-grouped-edge-width") => 128,
                    _ => 0,
                };
            } else if !resolves_policy(&b) {
                continue;
            } else if b.kind == BindingKind::Style {
                row.style(plan, &b, parse);
            } else {
                let photo = b.id == PropId::TransformDragFor as u16;
                if let Some((target, depth)) = drag(plan, NodesId(i as u32), photo) {
                    rows.entry(target.0).or_default().target = true;
                    row.depth = depth;
                    row.photo = photo;
                }
            }
        }
        let hears = |event| {
            node.handlers
                .iter()
                .any(|id| plan.handler(id).event == event)
        };
        if hears(EventKind::Pan) {
            row.touch |= 4;
            if hears(EventKind::Panrelease) {
                row.touch |= 8;
            }
            if hears(EventKind::Pancancel) {
                row.touch |= 16;
            }
        }
        if selection {
            row.selection = crate::style_selection::selection_boundary(plan, &node);
        }
        if row.styled()
            || row.smooth_scroll
            || row.slop != [0.; 4]
            || row.depth != 0
            || row.selection.is_some()
            || row.grouped_edges != 0
        {
            let entry = rows.entry(i as u32).or_default();
            row.target = entry.target;
            *entry = row;
        }
    }
    rows.into_iter().collect()
}

/// A scale uses the translation channel to keep its pivot still. A separately
/// authored translation or gesture must retain its own timing and position.
pub fn scale_origin(plan: &Plan, node: &NodesRow, b: &BindingsRow) -> bool {
    b.is_style(StyleId::TransformOrigin)
        && crate::direct(&plan.code_at(b.expr), Opcode::Str).is_some()
        && !may_have_gesture(plan, node)
        && !node_bindings(plan, node).any(|b| {
            rotates(&b)
                || b.is_style(StyleId::LayoutTransition)
                || (b.kind == BindingKind::Style && crate::paint::translate_kind(b.id).is_some())
        })
}

pub fn has_gesture(plan: &Plan, node: &NodesRow) -> bool {
    gesture_owner::<false>(plan, node).is_some_and(|key| key != DatasetKey::Absent)
}

/// An opaque dataset can still publish a gesture. Keep the bridge available
/// and leave its translation channel free.
pub fn may_have_gesture(plan: &Plan, node: &NodesRow) -> bool {
    gesture_owner::<false>(plan, node) != Some(DatasetKey::Absent)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DatasetKey {
    Absent,
    Optional,
    Present,
}

/// A gesture row takes the transform while its key is present. NativeProps
/// omits an absent optional value, so a changing gesture can need both presenters.
pub fn uses_box_transform(plan: &Plan, node: &NodesRow, vector: bool) -> bool {
    let (mut rotation, mut scale) = (None, None);
    for b in node_bindings(plan, node) {
        if resolves_policy(&b) && !b.is_style(StyleId::ScrollBehavior) {
            return true;
        }
        if b.is_style(StyleId::Rotate) {
            rotation = Some(b);
        } else if !vector && b.is_style(StyleId::Scale) {
            scale = Some(b);
        }
    }
    let moves = rotation
        .is_some_and(|b| angles::<ROTATION_GUARDS>(plan, &b, false) != Some(Angles::Still))
        || scale.is_some_and(
            |b| !matches!(crate::literal_value(plan, &b), Some(Value::Number(n)) if n as f32 == 1.),
        );
    moves && gesture_owner::<true>(plan, node) != Some(DatasetKey::Present)
}

/// A decoded dataset can supply the serialized value directly. An open
/// string cannot establish which presenter owns the transform.
/// Only product selection needs to prove that a key is always present.
fn gesture_owner<const PRESENCE: bool>(plan: &Plan, node: &NodesRow) -> Option<DatasetKey> {
    dataset_key::<PRESENCE>(plan, node, GESTURE, None)
}

const GESTURE: &str = "exact-gesture";
const MARKDOWN_LINKS: &str = "markdown-links";

pub fn uses_paragraph_links(plan: &Plan) -> bool {
    plan.nodes.iter().enumerate().any(|(i, node)| {
        crate::selectable_text::<{ u32::MAX }>(plan, NodesId(i as u32))
            && node_bindings(plan, &node).any(|b| {
                b.is_prop(PropId::Markup)
                    && crate::native_tables::literal_string(plan, b.expr) != Some("none")
            })
            && dataset_key::<false>(plan, &node, MARKDOWN_LINKS, Some("true"))
                != Some(DatasetKey::Absent)
    })
}

fn dataset_key<const PRESENCE: bool>(
    plan: &Plan,
    node: &NodesRow,
    key: &str,
    expected: Option<&str>,
) -> Option<DatasetKey> {
    let mut datasets = node_bindings(plan, node).filter(|b| b.is_prop(PropId::Dataset));
    let Some(dataset) = datasets.next() else {
        return Some(DatasetKey::Absent);
    };
    if datasets.next().is_some() {
        return None;
    }
    if let Some(json) = crate::native_tables::literal_string(plan, dataset.expr) {
        let value = exact_core_eval::native_props::string_property(json, key);
        return Some(if value.is_some_and(|v| expected.is_none_or(|e| e == v)) {
            DatasetKey::Present
        } else {
            DatasetKey::Absent
        });
    }
    dataset_expression::<PRESENCE>(plan, node.arm, dataset.expr, key, expected)
}

pub fn uses_native_panes(dataset: &str) -> bool {
    matches!(
        exact_core_eval::native_props::string_property(dataset, "pane-layout").as_deref(),
        None | Some("automatic" | "split" | "horizontal" | "vertical" | "vertical-fit" | "overlay")
    )
}

pub fn gesture_spec(dataset: &str) -> Option<String> {
    exact_core_eval::native_props::string_property(dataset, GESTURE)
}

pub fn markdown_links(dataset: &str) -> bool {
    exact_core_eval::native_props::string_property(dataset, MARKDOWN_LINKS).as_deref()
        == Some("true")
}

// Dataset keys are unconditional literals. A branch may compute a value,
// but a key written on just one path cannot establish its presence.
fn dataset_expression<const PRESENCE: bool>(
    plan: &Plan,
    arm: Option<exact_plan::ArmsId>,
    code: exact_plan::Code,
    key: &str,
    expected: Option<&str>,
) -> Option<DatasetKey> {
    use exact_plan::{bytecode::instructions_of, Opcode as Op, Stdlib, TypeKind, TypesId};
    #[derive(Clone, Copy, PartialEq)]
    enum Input {
        Literal(StrId),
        Present,
        Optional,
    }
    use Input::*;
    fn merge(stack: &mut [Input], other: &[Input]) -> Option<()> {
        if stack.len() != other.len() {
            return None;
        }
        for (a, b) in stack.iter_mut().zip(other) {
            if a != b {
                *a = if *a == Optional || *b == Optional {
                    Optional
                } else {
                    Present
                };
            }
        }
        Some(())
    }
    let scalar = |kind| matches!(kind, TypeKind::String | TypeKind::Bool | TypeKind::Number);
    let mut stack = Vec::new();
    let mut joins: BTreeMap<usize, Vec<Input>> = BTreeMap::new();
    let mut callback_end = 0;
    let mut falls_through = true;
    let mut ops = instructions_of(plan.code_at(code));
    while let Some(instruction) = ops.next() {
        let op = instruction.ok()?;
        if op.pc < callback_end {
            continue;
        }
        if let Some(incoming) = joins.remove(&op.pc) {
            if falls_through {
                merge(&mut stack, &incoming)?;
            } else {
                stack = incoming;
                falls_through = true;
            }
        } else if !falls_through {
            continue;
        }
        let id = op.args[0] as usize;
        let pop = match op.op {
            Op::NativeProps => {
                if !joins.is_empty()
                    || stack.len() != 2 * id
                    || ops.next()?.ok()?.op != Op::Return
                    || ops.next().is_some()
                {
                    return None;
                }
                let mut found = DatasetKey::Absent;
                for pair in stack.chunks_exact(2) {
                    let Literal(name) = pair[0] else { return None };
                    if plan.str(name) != key || found == DatasetKey::Present {
                        continue;
                    }
                    found = match (expected, pair[1]) {
                        (Some(value), Literal(id)) if plan.str(id) != value => continue,
                        (_, Optional) => DatasetKey::Optional,
                        _ => DatasetKey::Present,
                    };
                }
                return Some(found);
            }
            Op::Jump | Op::JumpIfFalse | Op::JumpIfNone => {
                if op.op == Op::JumpIfFalse {
                    stack.pop()?;
                }
                if let Some(incoming) = joins.get_mut(&id) {
                    merge(incoming, &stack)?;
                } else {
                    joins.insert(id, stack.clone());
                }
                falls_through = op.op != Op::Jump;
                continue;
            }
            Op::Map | Op::Filter => {
                callback_end = id;
                1
            }
            Op::DropLocal => continue,
            Op::Pop | Op::BindLocal => {
                stack.pop()?;
                continue;
            }
            Op::Call => Stdlib::from_wire(id as u8)?.arity(),
            Op::List => id,
            Op::Record => plan.type_(TypesId(id as u32)).fields.len as usize,
            #[cfg(exact_functions)]
            Op::CallFn => usize::from(plan.functions.get(id)?.arity),
            op => exact_core_eval::fixed_inputs(op)?,
        };
        let start = stack.len().checked_sub(pop)?;
        stack.truncate(start);
        stack.push(match op.op {
            Op::Str if joins.is_empty() => Literal(StrId(id as u32)),
            Op::Str | Op::Bool | Op::Number | Op::Some | Op::Concat => Present,
            Op::LoadSlot if PRESENCE && scalar(plan.type_(plan.slots.get(id)?.ty).kind) => Present,
            Op::LoadItem | Op::LoadBound | Op::LoadIndex
                if PRESENCE
                    && crate::code::frame_kind(plan, arm, op.op, op.args[0])
                        .is_some_and(scalar) =>
            {
                Present
            }
            // At-read derives and component arguments can bypass settlement's type check.
            Op::LoadDerive
                if PRESENCE
                    && plan
                        .derives
                        .get(id)
                        .is_some_and(|d| !d.unsettled && scalar(plan.type_(d.ty).kind)) =>
            {
                Present
            }
            _ => Optional,
        });
    }
    None
}

/// Keep native captions and precomputed rows on the same whitespace policy.
pub fn append_caption(text: &mut String, raw: &str, space: u8) {
    if matches!(space, 2 | 3) {
        text.push_str(raw);
        return;
    }
    for ch in raw.chars() {
        if !ch.is_ascii_whitespace() || (ch == '\n' && space == 4) {
            text.push(ch);
        } else if !text.is_empty() && !text.ends_with([' ', '\n']) {
            text.push(' ');
        }
    }
}
