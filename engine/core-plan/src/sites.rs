//! Static publications in the same mount order as the session.
use crate::vocab::{NodeType, PropId, StyleId};
use alloc::vec::Vec;
use exact_core::layout_seam::LayoutKind;
use exact_plan::{BindingKind, BindingsRow, EventKind, NodesId, NodesRow, Opcode, Plan, StrId};

pub fn node_bindings<'a>(p: &'a Plan, node: &NodesRow) -> impl Iterator<Item = BindingsRow> + 'a {
    node.bindings.iter().map(|id| p.binding(id))
}

pub trait BindingKey {
    fn is_prop(&self, key: PropId) -> bool;
    fn is_style(&self, key: StyleId) -> bool;
    fn style_id(&self) -> Option<StyleId>;
    /// Only a direct string counts here. The host cannot assume a computed value is fixed.
    fn direct_text<'p>(&self, p: &'p Plan) -> Option<&'p str>;
}

impl BindingKey for BindingsRow {
    fn is_prop(&self, key: PropId) -> bool {
        self.kind == BindingKind::Prop && self.id == key as u16
    }
    fn is_style(&self, key: StyleId) -> bool {
        self.kind == BindingKind::Style && self.id == key as u16
    }
    fn style_id(&self) -> Option<StyleId> {
        if self.kind == BindingKind::Style {
            StyleId::from_bit(self.id.into())
        } else {
            None
        }
    }
    fn direct_text<'p>(&self, p: &'p Plan) -> Option<&'p str> {
        crate::direct(&p.code_at(self.expr), Opcode::Str).map(|id| p.str(StrId(id)))
    }
}

/// Parents that can gain children outside the direct node table.
pub fn mount_parents(p: &Plan) -> impl Iterator<Item = NodesId> + '_ {
    p.regions
        .iter()
        .filter_map(|r| r.parent)
        .chain(p.component_uses.iter().filter_map(|u| u.parent))
        .chain(p.component_slots.iter().filter_map(|s| s.parent))
}

pub(super) fn svg_part(n: &NodesRow) -> bool {
    NodeType::from_wire(n.node_type).is_some_and(|ty| ty == NodeType::SvgGroup || ty.is_svg_shape())
}

/// Whole minutes since midnight for a canonical HH:mm control value.
pub fn clock_minutes(value: &str) -> Option<u16> {
    let [a @ b'0'..=b'2', b @ b'0'..=b'9', b':', c @ b'0'..=b'5', d @ b'0'..=b'9'] =
        *value.as_bytes()
    else {
        return None;
    };
    let hours = (a - b'0') * 10 + (b - b'0');
    (hours < 24).then(|| u16::from(hours) * 60 + u16::from((c - b'0') * 10 + (d - b'0')))
}

/// A site's enclosing node: its parent, else the parent of its arm's region.
pub(super) fn enclosing(p: &Plan, n: NodesId) -> Option<NodesId> {
    enclosing_row(p, &p.node(n))
}

pub fn enclosing_row(p: &Plan, node: &NodesRow) -> Option<NodesId> {
    let (mut parent, mut arm) = (node.parent, node.arm);
    while parent.is_none() {
        let region = p.region(p.arm(arm?).region);
        (parent, arm) = (region.parent, region.arm);
    }
    parent
}

pub(super) fn styles<'p>(
    p: &'p Plan,
    node: &NodesRow,
) -> impl Iterator<Item = (StyleId, BindingsRow)> + 'p {
    node_bindings(p, node).filter_map(|b| Some((b.style_id()?, b)))
}

/// The text view must own a single paragraph and be the one drawing its lines.
pub(super) fn native_paragraph<const SELECT: u32>(
    mounts: &crate::Mounts<'_, SELECT>,
    id: NodesId,
    uikit: bool,
    glyph_sites: &mut Option<alloc::collections::BTreeSet<u32>>,
) -> bool {
    use NodeType::{Control, Pressable, Text, TextInput};
    let p = mounts.plan;
    let promoted = glyph_sites.get_or_insert_with(|| {
        p.nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| crate::tier2::promotions(p, n).next().is_some())
            .map(|(i, _)| i as u32)
            .collect()
    });
    for at in mounts.ancestors_until(Some(id), None, None, |_, _, _| false) {
        let node = p.node(at);
        // UIKit can wrap a long token in the frame the inline solver measured.
        let native_wrap = uikit
            && at == id
            && crate::tier2::promotions(p, &node).all(|(style, _)| style == StyleId::OverflowWrap);
        if (promoted.contains(&at.0) && !native_wrap)
            || (at != id
                && matches!(
                    NodeType::from_wire(node.node_type),
                    Some(Control | Pressable | Text | TextInput)
                ))
        {
            return false;
        }
        if !promoted.is_empty()
            && styles(p, &node).any(|(id, b)| {
                matches!(id, StyleId::OverflowWrap | StyleId::TextAlign)
                    && b.direct_text(p).is_none()
            })
        {
            return false;
        }
    }
    true
}

/// UIKit paints these fills directly on one box. A border or unequal
/// radii would put part of the paint in a separate layer.
fn foreground_box(p: &Plan, n: &NodesRow) -> bool {
    use PropId::{AccessibilityElementsHidden, TestId};
    use StyleId::*;
    if !n.handlers.is_empty() {
        return false;
    }
    let mut corner = None;
    let mut count = 0;
    for b in node_bindings(p, n).filter(|b| b.written) {
        match b.style_id() {
            None if b.is_prop(TestId) || b.is_prop(AccessibilityElementsHidden) => {}
            Some(Filter) if b.direct_text(p).is_some() => {}
            Some(Width | Height | BackgroundColor | AlignSelf | Opacity) => {}
            Some(
                BorderRadiusTopLeft
                | BorderRadiusTopRight
                | BorderRadiusBottomRight
                | BorderRadiusBottomLeft,
            ) => {
                // Percentages resolve against each axis and can produce an ellipse.
                let Some(radius) = crate::literal_value(p, &b) else {
                    return false;
                };
                if radius
                    .as_str()
                    .is_some_and(|s| s.contains('%') || crate::theme::any_token(p, s).is_some())
                    || corner.as_ref().is_some_and(|prev| prev != &radius)
                {
                    return false;
                }
                corner = Some(radius);
                count += 1;
            }
            _ => return false,
        }
    }
    count == 0 || count == 4
}

pub(crate) struct FilterChecks {
    pub inputs: Option<fn(&Plan, &BindingsRow) -> Option<bool>>,
    pub label: for<'p> fn(
        &'p Plan,
        Option<&'p crate::ComponentCache<'p>>,
        NodesRow,
        &dyn Fn(exact_plan::BindingsId, &BindingsRow) -> Option<bool>,
    ) -> bool,
}

impl crate::paint::PaintUnit {
    /// A literal needs only the label check. A choice can call a function
    /// through a derive or local state initializer, which needs the input walk.
    pub const fn filter_checks<
        const COMPONENTS: bool,
        const CHOICES: bool,
        const INDIRECT: bool,
    >(
        mut self,
    ) -> Self {
        self.filter = Some(
            &const {
                FilterChecks {
                    label: foreground_surface::<COMPONENTS>,
                    inputs: match (CHOICES, INDIRECT) {
                        (false, _) => None,
                        (true, false) => Some(crate::paint::direct_filter_calls),
                        (true, true) => Some(|p, b| Some(crate::paint::filter_calls(p, b))),
                    },
                }
            },
        );
        self
    }
}

/// A filter draws the box’s own fill or the label’s own ink.
fn foreground_surface<'p, const COMPONENTS: bool>(
    plan: &'p Plan,
    index: Option<&'p crate::ComponentCache<'p>>,
    mut node: NodesRow,
    opt_out: &dyn Fn(exact_plan::BindingsId, &BindingsRow) -> Option<bool>,
) -> bool {
    use crate::vocab::StyleId as S;
    if node.node_type == NodeType::View as u8 {
        return foreground_box(plan, &node);
    }
    if node.node_type != NodeType::Text as u8 || !node.handlers.is_empty() {
        return false;
    }
    if node
        .bindings
        .iter()
        .map(|id| (id, plan.binding(id)))
        .any(|(id, b)| match b.kind {
            BindingKind::Prop => b.id == PropId::Href as u16,
            // A missing opt-out row already has its own admission key.
            BindingKind::Style if b.written && crate::style_selection::opt_out_row(b.id) => {
                opt_out(id, &b) == Some(false)
            }
            BindingKind::Style if b.written => !matches!(
                S::from_bit(b.id.into()),
                Some(
                    S::Filter
                        | S::TextColor
                        | S::FontSize
                        | S::FontWeight
                        | S::FontStyle
                        | S::FontFamily
                        | S::TextAlign
                        | S::LineHeight
                        | S::LetterSpacing
                        | S::Opacity
                        | S::Rotate
                        | S::RotateAxis
                        | S::Scale
                        | S::Translate
                        | S::TranslatePercent
                        | S::TranslateZ
                        | S::TransformOrigin
                        | S::Transition
                        | S::LayoutTransition
                        | S::Width
                        | S::Height
                        | S::MaxWidth
                        | S::MaxHeight
                        | S::MinWidth
                        | S::MinHeight
                        | S::AlignSelf
                        | S::MarginLeft
                        | S::MarginRight
                        | S::MarginTop
                        | S::MarginBottom
                )
            ),
            _ => false,
        })
    {
        return false;
    }
    let shares_ink = |n: &NodesRow| {
        matches!(
            NodeType::from_wire(n.node_type),
            Some(NodeType::Control | NodeType::TextInput | NodeType::Text)
        )
    };
    while let Some(parent) = enclosing_row(plan, &node) {
        node = plan.node(parent);
        if shares_ink(&node) {
            return false;
        }
    }
    if node.arm.is_none() || plan.component_uses.is_empty() {
        return true;
    }
    let mounts = crate::Mounts {
        plan,
        components: index,
    };
    COMPONENTS
        && index.is_some()
        && !mounts
            .ancestors(&node)
            .into_iter()
            .any(|id| shares_ink(&plan.node(id)))
}

#[derive(Copy, Clone, Default)]
pub struct Site {
    pub declaration: u32,
    pub node_type: u8,
    /// The literal control type, as the plan's string.
    pub control: Option<StrId>,
    pub root: bool,
    pub clips: bool,
    pub hidden: bool,
    pub placeholder_colour: Option<[u32; 2]>,
    pub press: bool,
    #[cfg(exact_native)]
    pub content_sizing: bool,
    #[cfg(exact_native)]
    pub selection_change: bool,
    #[cfg(exact_native)]
    pub composition_end: bool,
}
impl Site {
    pub const SELECTION: bool = cfg!(any(not(exact_core_product), exact_selection_events));

    /// The complete handler must be just `nav = back(nav)`. Arguments, forwarded
    /// action placeholders and even one extra write can change the outcome.
    pub fn plain_back(&self, p: &Plan) -> bool {
        let Some(router) = p.router else { return false };
        let node = p.node(NodesId(self.declaration));
        let Some(h) = node
            .handlers
            .iter()
            .map(|id| p.handler(id))
            .find(|h| h.event == EventKind::Press)
        else {
            return false;
        };
        let action = p.action(h.action);
        if h.args.len != 0 || action.params.len != 0 {
            return false;
        }
        let mut code = exact_plan::bytecode::instructions_of(p.read_code_at(action.body).0);
        let mut next = || code.next()?.ok().map(|i| (i.op, i.args[0]));
        let slot = u64::from(router.0);
        next() == Some((Opcode::LoadSlot, slot))
            && next() == Some((Opcode::Call, exact_plan::Stdlib::Back as u64))
            && next() == Some((Opcode::StoreSlot, slot))
            && next() == Some((Opcode::Return, 0))
            && code.next().is_none()
    }

    /// Follow the enclosing declarations through conditional and keyed regions.
    pub fn section_header(p: &Plan, id: NodesId) -> bool {
        let tag = |n| literal_text(p, &p.node(n), PropId::SemanticTag);
        tag(id) == Some("header")
            && enclosing(p, id).is_some_and(|section| {
                tag(section) == Some("section")
                    && enclosing(p, section)
                        .is_some_and(|list| p.node(list).node_type == NodeType::List as u8)
            })
    }

    /// The build selects the editor from the same declaration that supplies its field hints.
    pub fn growing_textarea(p: &Plan, node: &NodesRow) -> bool {
        node.node_type == NodeType::TextInput as u8
            && node_bindings(p, node)
                .any(|b| b.is_style(StyleId::FieldSizing) && b.direct_text(p) == Some("content"))
    }

    /// The site with the product's style and clip links; admission through the same
    /// links has refused a plan that needs one the product lacks.
    pub fn with_styles(
        p: &Plan,
        id: exact_plan::NodesId,
        styles: Option<crate::StyleLink>,
        clips: Option<&'static crate::ClipUnit>,
    ) -> Self {
        let node = p.node(id);
        Self {
            declaration: id.0,
            node_type: node.node_type,
            hidden: false,
            clips: axes(clips, p, &node) == [true, true],
            #[cfg(exact_native)]
            content_sizing: Self::growing_textarea(p, &node),
            #[cfg(exact_native)]
            selection_change: node.node_type == NodeType::TextInput as u8
                && handles(p, &node, EventKind::Selectionchange),
            #[cfg(exact_native)]
            composition_end: cfg!(any(not(exact_core_product), exact_composition))
                && node.node_type == NodeType::TextInput as u8
                && handles(p, &node, EventKind::Compositionend),
            placeholder_colour: node_bindings(p, &node)
                .filter(|b| b.is_style(StyleId::PlaceholderColor))
                .last()
                .and_then(|b| {
                    let id = crate::direct(&p.code_at(b.expr), Opcode::Str)?;
                    match styles?(p, &b, &exact_plan::Value::str(p.str(StrId(id))))? {
                        crate::Declaration::PlaceholderColour(pair) => Some(pair),
                        _ => None,
                    }
                }),
            root: node.parent.is_none() && node.arm.is_none(),
            press: press_handler(p, &node),
            control: literal_prop(p, &node, PropId::Type),
        }
    }

    /// Only a compiler default can yield to the native column material.
    #[cfg(exact_native)]
    pub fn implicit_background(&self, p: &Plan) -> bool {
        if (p.route_inspectors.is_empty() && p.route_splits.is_empty())
            || self.declaration == crate::lists::VIEW
        {
            return false;
        }
        let mut found = false;
        for b in node_bindings(p, &p.node(NodesId(self.declaration))) {
            if b.is_style(StyleId::BackgroundColor) {
                if b.written {
                    return false;
                }
                found = true;
            }
        }
        found
    }

    /// The literal control type, read from the plan the site was made from.
    pub fn control<'p>(&self, p: &'p Plan) -> Option<&'p str> {
        self.control.map(|id| p.str(id))
    }
}

pub(super) fn press_handler(p: &Plan, node: &NodesRow) -> bool {
    handles(p, node, EventKind::Press)
}

pub fn handles(p: &Plan, node: &NodesRow, event: EventKind) -> bool {
    node.handlers.iter().any(|id| p.handler(id).event == event)
}

pub(super) const BUTTON_METRICS: bool = cfg!(any(not(exact_core_product), exact_button_metrics));

fn control_size(b: &BindingsRow) -> bool {
    b.is_style(StyleId::ControlSize)
}

/// The grouped sheet carries a switch metric for the Mac. It never
/// contributes a button operand, even in a plan with sized buttons.
pub fn implicit_control_size(b: &BindingsRow) -> bool {
    !b.written && control_size(b)
}

pub fn button_size_binding(b: &BindingsRow) -> bool {
    b.written && control_size(b)
}

fn written_style(b: &BindingsRow) -> Option<StyleId> {
    b.style_id().filter(|_| b.written)
}

fn caption_style(id: StyleId) -> bool {
    matches!(
        id,
        StyleId::TextAlign | StyleId::WhiteSpace | StyleId::LineClamp
    )
}

fn face_geometry(id: StyleId) -> bool {
    caption_style(id)
        || matches!(
            id,
            StyleId::PaddingTop
                | StyleId::PaddingRight
                | StyleId::PaddingBottom
                | StyleId::PaddingLeft
                | StyleId::RowGap
                | StyleId::ColumnGap
                | StyleId::ControlCornerStyle
                | StyleId::BorderRadiusTopLeft
                | StyleId::BorderRadiusTopRight
                | StyleId::BorderRadiusBottomRight
                | StyleId::BorderRadiusBottomLeft
        )
}

/// Whether a binding customizes a native button's face geometry beyond UIKit's stock
/// `UIButton.Configuration` metrics (`LLP 1258.004`).
fn button_custom_face_binding(p: &Plan, b: &BindingsRow) -> bool {
    written_style(b).is_some_and(|id| match id {
        StyleId::FontSize
        | StyleId::FontWeight
        | StyleId::FontFamily
        | StyleId::FontStyle
        | StyleId::FontVariantNumeric
        | StyleId::LetterSpacing
        | StyleId::LineHeight => true,
        StyleId::FlexDirection => {
            !crate::binding_literal_value(p, b).is_some_and(|v| v.as_str() == Some("row"))
        }
        _ => face_geometry(id),
    })
}

fn measurable_style(p: &Plan, b: &BindingsRow) -> bool {
    !b.is_prop(PropId::ButtonStyle)
        || crate::binding_closed_values(p, b, |v| measured_button_style(v.as_str()?).map(|_| ()))
            .is_some()
}

/// The symbol role and platform name must both fit the generated measurement table.
pub fn button_symbol(source: &str) -> Option<(&str, &str)> {
    let role = source.strip_prefix("symbol:")?;
    let key = exact_schema::apple_symbol_name(role);
    (!key.is_empty() && !role.chars().chain(key.chars()).any(char::is_control))
        .then_some((role, key))
}

// A component child can mount under several owners. Track caption order separately
// for each, so both pre-capture and face selection agree on trailing images.
fn any_button_child(
    mounts: &crate::Mounts,
    mut check: impl FnMut(usize, &NodesRow, bool) -> bool,
) -> bool {
    let p = mounts.plan;
    let mut seen_text = alloc::vec![false; p.nodes.len()];
    p.nodes.iter().enumerate().any(|(idx, child)| {
        let text = child.node_type == NodeType::Text as u8;
        if !text && child.node_type != NodeType::Image as u8 {
            return false;
        }
        let mut visit = |owner: NodesId| {
            let i = owner.0 as usize;
            seen_text[i] |= text;
            check(i, &child, !text && seen_text[i])
        };
        if let Some(parent) = enclosing_row(p, &child) {
            return visit(parent);
        }
        let id = NodesId(idx as u32);
        mounts
            .ancestors(&child)
            .into_iter()
            .any(|owner| owner != id && visit(owner))
    })
}

/// Whether a native button needs a face row, including overrides on its caption
/// and image placement implied by child order (LLP 1069.011.001).
pub fn needs_button_face(p: &Plan, active_style: impl Fn(&BindingsRow) -> bool) -> bool {
    let mut buttons = alloc::vec![false; p.nodes.len()];
    for (i, node) in p.nodes.iter().enumerate() {
        if button(p, &node) {
            buttons[i] = true;
            if node_bindings(p, &node).any(|b| {
                b.is_prop(PropId::ButtonStyle) && active_style(&b)
                    || written_style(&b).is_some_and(|id| {
                        face_geometry(id)
                            || matches!(
                                id,
                                StyleId::ControlSize | StyleId::FlexDirection | StyleId::GlassTint
                            )
                    })
            }) {
                return true;
            }
        }
    }
    if !buttons.contains(&true) {
        return false;
    }
    let mut cache = Default::default();
    any_button_child(
        &crate::Mounts::new(p, &mut cache),
        |owner, child, trailing| {
            buttons[owner]
                && (trailing
                    || child.node_type == NodeType::Text as u8
                        && node_bindings(p, child)
                            .any(|b| written_style(&b).is_some_and(caption_style)))
        },
    )
}

/// Which native buttons qualify for pre-captured `ButtonMetrics` (LLP 1258.004).
pub fn button_metrics_eligible_nodes(p: &Plan) -> Vec<bool> {
    crate::Mounts::new(p, &mut Default::default()).button_metrics_eligible_nodes()
}

impl crate::Mounts<'_> {
    pub fn button_metrics_eligible_nodes(&self) -> Vec<bool> {
        let p = self.plan;
        let mut eligible: Vec<_> = p
            .nodes
            .iter()
            .map(|node| {
                let mut sized = false;
                button(p, &node)
                    && node_bindings(p, &node).all(|b| {
                        if button_size_binding(&b) {
                            sized = true;
                            return button_sizes(p, &b, |_| {});
                        }
                        !button_custom_face_binding(p, &b) && measurable_style(p, &b)
                    })
                    && sized
            })
            .collect();
        if eligible.contains(&true) {
            any_button_child(self, |owner, child, trailing| {
                if eligible[owner] {
                    let text = child.node_type == NodeType::Text as u8;
                    eligible[owner] = !trailing
                        && node_bindings(p, child).all(|b| {
                            if text && b.is_prop(PropId::Text) {
                                return crate::closed_string_words(p, &b, |_| {});
                            }
                            if !text && b.is_prop(PropId::ImageSource) {
                                return crate::binding_closed_values(p, &b, |v| {
                                    button_symbol(v.as_str()?).map(|_| ())
                                })
                                .is_some();
                            }
                            !button_custom_face_binding(p, &b)
                        });
                }
                false
            });
        }
        eligible
    }
}

pub fn needs_button_metrics(p: &Plan) -> bool {
    button_metrics_eligible_nodes(p).into_iter().any(|ok| ok)
}

/// The layout operand of a directly authored button size.
pub fn button_size(p: &Plan, b: &BindingsRow) -> Option<u32> {
    button_size_word(p, b.direct_text(p)?)
}

/// Visit each known size. An open binding or an unsupported size fails admission.
pub fn button_sizes(p: &Plan, b: &BindingsRow, mut visit: impl FnMut(u32)) -> bool {
    crate::binding_closed_values(p, b, |value| {
        button_size_word(p, value.as_str()?).map(&mut visit)
    })
    .is_some()
}

fn button_size_word(p: &Plan, raw: &str) -> Option<u32> {
    use exact_core::style_ir::{
        literal::{value_in, Literal},
        StylePropId, StyleValue,
    };
    if crate::theme::any_token(p, raw).is_some() {
        return None;
    }
    match value_in(StylePropId::CONTROL_SIZE, Literal::Str(raw), None)? {
        StyleValue::Keyword(size) => Some(size.into()),
        _ => None,
    }
}

pub fn measured_button_style(word: &str) -> Option<u32> {
    let index = exact_schema::BUTTON_STYLES
        .iter()
        .position(|&s| s == word)?;
    exact_core::layout_seam::measured_button_ordinal(index as u32 + 1)
}

pub(super) fn control_sizing<const SELECT: u32>(p: &Plan, n: &NodesRow, b: &BindingsRow) -> bool {
    if !b.written {
        return SELECT & crate::LISTS != 0
            && form_control(p, n) == Some(LayoutKind::Switch)
            && b.direct_text(p) == Some("-exact-grouped-switch-size");
    }
    SELECT & crate::PROPERTY_WORDS != 0
        && button(p, n)
        && button_sizes(p, b, |_| {})
        && node_bindings(p, n).all(|style| measurable_style(p, &style))
}

pub(super) fn editor_sizing(plan: &Plan, node: &NodesRow, binding: &BindingsRow) -> bool {
    if !crate::native_tables::editor(plan, node, false) {
        return false;
    }
    let value = binding.direct_text(plan);
    if binding.id == StyleId::Resize as u16 {
        return value == Some("none");
    }
    match value {
        Some("fixed") => true,
        Some("content") => {
            node_bindings(plan, node).any(|b| b.is_prop(PropId::Value))
                && handles(plan, node, EventKind::Input)
        }
        _ => false,
    }
}

pub(super) fn literal_prop(p: &Plan, node: &NodesRow, prop: PropId) -> Option<StrId> {
    node_bindings(p, node)
        .filter(|b| b.is_prop(prop))
        .last()
        .and_then(|b| crate::direct(&p.code_at(b.expr), Opcode::Str))
        .map(StrId)
}

// Share the string pool lookup across control and semantic tag checks.
#[inline(never)]
pub(super) fn literal_text<'a>(p: &'a Plan, node: &NodesRow, prop: PropId) -> Option<&'a str> {
    literal_prop(p, node, prop).map(|id| p.str(id))
}

/// A pressable that may lay out as a button box: any pressable without a literal
/// destination. One with a computed destination starts as a button box and switches to
/// `LayoutKind::Link` whenever `href` is set.
pub fn button_box(p: &Plan, n: &NodesRow) -> bool {
    n.node_type == NodeType::Pressable as u8 && literal_prop(p, n, PropId::Href).is_none()
}
pub(super) fn dialog_block(p: &Plan, n: &NodesRow) -> bool {
    n.node_type == NodeType::View as u8 && literal_text(p, n, PropId::SemanticTag) == Some("dialog")
}
pub(super) fn view_kind(p: &Plan, n: &NodesRow) -> Option<LayoutKind> {
    if n.node_type != NodeType::View as u8 {
        return None;
    }
    let (mut tag, mut popover, mut sticky) = (None, false, false);
    for b in node_bindings(p, n) {
        if b.is_prop(PropId::SemanticTag) {
            tag = b.direct_text(p);
        } else if b.is_prop(PropId::Popover) {
            popover = b.direct_text(p).is_some();
        } else if b.written && b.is_style(StyleId::PositionType) {
            sticky = b.direct_text(p) == Some("sticky");
        }
    }
    match tag {
        Some("dialog") => Some(LayoutKind::Dialog),
        _ if popover && !sticky => Some(LayoutKind::Popover),
        Some(tag) => table_tag(tag),
        None => None,
    }
}
fn table_tag(tag: &str) -> Option<LayoutKind> {
    Some(match tag {
        "table" => LayoutKind::Table,
        "caption" => LayoutKind::TableCaption,
        "thead" => LayoutKind::TableHead,
        "tbody" => LayoutKind::TableBody,
        "tfoot" => LayoutKind::TableFoot,
        "tr" => LayoutKind::TableRow,
        "th" | "td" => LayoutKind::TableCell,
        _ => return None,
    })
}
pub(crate) fn table_part(p: &Plan, n: &NodesRow) -> Option<LayoutKind> {
    (n.node_type == NodeType::View as u8)
        .then(|| literal_text(p, n, PropId::SemanticTag))
        .flatten()
        .and_then(table_tag)
}
pub(super) fn form_control(p: &Plan, n: &NodesRow) -> Option<LayoutKind> {
    if n.node_type != NodeType::Control as u8 {
        return None;
    }
    let ty = literal_text(p, n, PropId::Type);
    let role = literal_text(p, n, PropId::AccessibilityRole);
    Some(match ty {
        Some("button" | "progress") => return None,
        Some("file") => LayoutKind::File,
        Some("select") => LayoutKind::Select,
        Some("range") => LayoutKind::Range,
        Some("date") => LayoutKind::Date,
        Some("time") => LayoutKind::Time,
        Some("datetime-local") => LayoutKind::DateTimeLocal,
        Some("radio") => LayoutKind::Checkbox,
        _ if role == Some("switch") => LayoutKind::Switch,
        _ => LayoutKind::Checkbox,
    })
}

fn controls_of_kind(p: &Plan, kind: LayoutKind) -> impl Iterator<Item = NodesId> + '_ {
    p.nodes
        .iter()
        .enumerate()
        .filter_map(move |(i, n)| (form_control(p, &n) == Some(kind)).then_some(NodesId(i as u32)))
}

pub fn needs_switch(p: &Plan) -> bool {
    controls_of_kind(p, LayoutKind::Switch).next().is_some()
}

/// Shared by saved-plan admission and the AppKit suppression button link.
pub fn alert_checkboxes(p: &Plan) -> bool {
    let mut cache = crate::ComponentCache::default();
    let mounts = crate::Mounts::new(p, &mut cache);
    p.nodes.iter().any(|n| {
        n.node_type == NodeType::Control as u8
            && literal_text(p, &n, PropId::Type) == Some("checkbox")
            && mounts.ancestors(&n).into_iter().any(|id| {
                let owner = p.node(id);
                dialog_block(p, &owner)
                    && literal_text(p, &owner, PropId::AccessibilityRole) == Some("alertdialog")
            })
    })
}

/// Products with a date control need the native calendar picker.
pub fn needs_date_picker(p: &Plan) -> bool {
    controls_of_kind(p, LayoutKind::Date).next().is_some()
}

/// File inputs need a document picker on the target host.
pub fn file_inputs(p: &Plan) -> impl Iterator<Item = NodesId> + '_ {
    controls_of_kind(p, LayoutKind::File)
}

pub fn range_inputs(p: &Plan) -> impl Iterator<Item = NodesId> + '_ {
    controls_of_kind(p, LayoutKind::Range)
}

pub fn needs_slider_text(p: &Plan) -> bool {
    range_inputs(p)
        .any(|id| node_bindings(p, &p.node(id)).any(|b| b.is_prop(PropId::AccessibilityValueText)))
}

pub fn range_input(p: &Plan, node: &NodesRow) -> bool {
    form_control(p, node) == Some(LayoutKind::Range)
}

/// Whether a `head` gives only a title and stays directly under a permanent root view.
pub fn permanent_title(p: &Plan, head: &NodesRow) -> bool {
    let root = head.parent.is_some_and(|id| {
        let root = p.node(id);
        root.parent.is_none() && root.arm.is_none() && root.node_type == NodeType::View as u8
    });
    let mut all = node_bindings(p, head);
    let title = all.next().is_some_and(|b| b.is_prop(PropId::HeadTitle));
    root && head.arm.is_none() && title && all.next().is_none()
}

pub fn button(p: &Plan, n: &NodesRow) -> bool {
    n.node_type == NodeType::Control as u8 && literal_text(p, n, PropId::Type) == Some("button")
}
/// The initial progress kind. A timed bar becomes indeterminate when
/// its endpoints no longer define a valid interval.
pub(super) fn progress(p: &Plan, n: &NodesRow) -> Option<LayoutKind> {
    if n.node_type != NodeType::Control as u8
        || literal_text(p, n, PropId::Type) != Some("progress")
    {
        return None;
    }
    let mut determinate = false;
    for b in node_bindings(p, n) {
        if b.is_prop(PropId::Value) || b.is_prop(PropId::Start) {
            if may_emit_none(&p.code_at(b.expr)) {
                return None;
            }
            determinate = true;
        }
    }
    Some(if determinate {
        LayoutKind::ProgressBar
    } else {
        LayoutKind::Progress
    })
}

fn may_emit_none(code: &[u8]) -> bool {
    exact_plan::bytecode::instructions(code).any(|step| step.map_or(true, |i| i.op == Opcode::None))
}

/// Whether the node's clipping needs the clip lowering: a scroll view, or an
/// overflow declaration on any node.
pub fn needs_clips(p: &Plan, n: &NodesRow) -> bool {
    NodeType::from_wire(n.node_type).is_some_and(NodeType::scrolls_by_default)
        || node_bindings(p, n)
            .any(|b| b.is_style(StyleId::OverflowX) || b.is_style(StyleId::OverflowY))
}

/// The bound horizontal axes used by nodes and whether any belongs to a list.
/// Binding ranges can overlap or leave rows in the wire table unused.
pub fn bound_overflows(p: &Plan) -> (Vec<bool>, bool) {
    let mut used = Vec::new();
    let mut lists = false;
    for node in p.nodes.iter() {
        for id in node.bindings.iter() {
            if bound_overflow(p, &p.binding(id)) {
                if used.is_empty() {
                    used.resize(p.bindings.len(), false);
                }
                used[id.0 as usize] = true;
                lists |= node.node_type == NodeType::List as u8;
            }
        }
    }
    (used, lists)
}

/// Only a computed X axis can defer admission until a node uses it.
pub fn bound_overflow(p: &Plan, b: &BindingsRow) -> bool {
    b.is_style(StyleId::OverflowX)
        && matches!(
            crate::code::Scan::default().literal(&p.code_at(b.expr)),
            Err(crate::code::ExpressionError::Opcode(_))
        )
}

/// The clipped axes through the product's clip link; a node that needs none clips nothing.
pub(super) fn axes(clips: Option<&'static crate::ClipUnit>, p: &Plan, n: &NodesRow) -> [bool; 2] {
    clips.map_or([false; 2], |unit| (unit.axes)(p, n))
}

// Horizontal input can only move right from the start of the scrollport.
fn scrolls_right(p: &Plan, mut id: NodesId, all_ltr: &mut Option<bool>) -> bool {
    let direction = |b: &BindingsRow| b.is_style(StyleId::Direction);
    let ltr = |b: BindingsRow| {
        b.direct_text(p) == Some("ltr") && crate::theme::any_token(p, "ltr").is_none()
    };
    loop {
        let node = p.node(id);
        let mut rows = node_bindings(p, &node).filter(direction);
        if let Some(b) = rows.next() {
            return rows.next().is_none() && ltr(b);
        }
        let Some(parent) = enclosing(p, id) else {
            // A component may inherit from several different use sites.
            return node.arm.is_none()
                || p.component_defs.is_empty()
                || *all_ltr.get_or_insert_with(|| p.bindings.iter().filter(direction).all(ltr));
        };
        id = parent;
    }
}

// A native host can report vertical movement if any leaf extends below the row.
// An id can make the row a search result whose controller replaces its height.
fn frame_height(p: &Plan, n: &NodesRow, port: bool) -> Option<f64> {
    use StyleId::{self, *};
    let node = NodeType::from_wire(n.node_type)?;
    if !port && !matches!(node, NodeType::View | NodeType::Text) {
        return None;
    }
    let mut height = None;
    let mut fixed = n.parent.is_none() && n.arm.is_none();
    for b in node_bindings(p, n) {
        if b.kind == BindingKind::Prop {
            match PropId::from_wire(b.id)? {
                PropId::TestId | PropId::AccessibilityLabel => {}
                // An implicit role still reaches the host. An alert dialog owns its content.
                PropId::AccessibilityRole if !b.written => match (node, b.direct_text(p)?) {
                    (NodeType::List, "list")
                    | (NodeType::Text, "paragraph")
                    | (NodeType::View, "blockquote") => {}
                    _ => return None,
                },
                PropId::Text if node == NodeType::Text => {}
                PropId::Virtualized if port => {}
                _ => return None,
            }
            continue;
        }
        match StyleId::from_bit(b.id.into())? {
            Height if height.is_none() => {
                let h = crate::literal_value(p, &b)?.as_number()?;
                if h <= 0. || h * 64. != f64::from((h * 64.) as i32) || h != f64::from(h as f32) {
                    return None;
                }
                // AppKit snaps both port edges to device pixels but compares the unsnapped content.
                if port && h != f64::from(h as i32) {
                    return None;
                }
                height = Some(h);
            }
            FlexShrink if port => {
                if crate::literal_value(p, &b)?.as_number()? != 0. {
                    return None;
                }
                fixed = true;
            }
            Width | MinWidth | MaxWidth | FlexShrink | BackgroundColor | TextColor | Opacity => {}
            Appearance | Direction | Display | FlexDirection | JustifyContent | ColumnGap
            | OverflowX | OverflowY
                if port => {}
            PositionType
                if port
                    && !b.written
                    && b.direct_text(p)? == "relative"
                    && crate::theme::any_token(p, "relative").is_none() => {}
            _ => return None,
        }
    }
    if port && !fixed {
        return None;
    }
    height
}

pub(super) fn horizontal_ports<const LISTS: bool>(p: &Plan, children: &[usize]) -> Vec<bool> {
    let mut all_ltr = None;
    let mut heights: Vec<_> = p
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if n.bindings
                .iter()
                .any(|id| bound_overflow(p, &p.binding(id)))
                && horizontal_port::<LISTS>(p, NodesId(i as u32), &mut all_ltr)
            {
                frame_height(p, &n, true)
            } else {
                None
            }
        })
        .collect();
    for (i, n) in p.nodes.iter().enumerate() {
        if let Some(parent) = n.parent {
            let port = &mut heights[parent.0 as usize];
            if let Some(limit) = *port {
                if children[i] != 0 || frame_height(p, &n, false).is_none_or(|h| h > limit) {
                    *port = None;
                }
            }
        }
    }
    // A region or component can add children to either the row or one of its items.
    for parent in mount_parents(p) {
        heights[parent.0 as usize] = None;
        if let Some(port) = p.node(parent).parent {
            heights[port.0 as usize] = None;
        }
    }
    heights.into_iter().map(|h| h.is_some()).collect()
}

// Hosts apply nonnegative offsets from the physical origin. Open values
// are checked when the driver converts the resolved style.
pub(super) fn reverses_scroll(p: &Plan, binding: &BindingsRow) -> bool {
    use exact_core::style_ir::FlexDirection;
    let mut reversed = false;
    // An omitted declaration in a conditional class clears the property.
    // Keep visiting the other arms after that non-string value.
    crate::code::binding_closed_values(p, binding, |v| {
        reversed |= v
            .as_str()
            .and_then(FlexDirection::from_word)
            .is_some_and(FlexDirection::reversed);
        Some(())
    });
    reversed
}

// Scroll input takes the horizontal extent of a flex row. A literal hidden Y
// keeps the published clip on both axes for either scrolling X keyword.
fn horizontal_port<const LISTS: bool>(p: &Plan, id: NodesId, all_ltr: &mut Option<bool>) -> bool {
    let n = p.node(id);
    let list = match NodeType::from_wire(n.node_type) {
        Some(NodeType::ScrollView) => false,
        Some(NodeType::List) if LISTS => true,
        _ => return false,
    };
    let unthemed = |word| crate::theme::any_token(p, word).is_none();
    for b in node_bindings(p, &n) {
        if b.is_style(StyleId::JustifyContent)
            && !b.direct_text(p).is_some_and(|word| {
                matches!(word, "flex-start" | "start" | "normal") && unthemed(word)
            })
        {
            return false;
        }
        if b.is_prop(PropId::Virtualized)
            && (!list || crate::literal_value(p, &b) != Some(exact_plan::Value::Bool(false)))
        {
            return false;
        }
    }
    let unique = |key: StyleId| {
        let mut rows = node_bindings(p, &n).filter(|b| b.is_style(key));
        let row = rows.next()?;
        rows.next().is_none().then_some(row)
    };
    let Some(binding) = unique(StyleId::OverflowX) else {
        return false;
    };
    let Some((_, arms)) = crate::code::string_choice(p, &binding) else {
        return false;
    };
    // A shared binding can escape its arm. Late slots and the route hold slot
    // have no guaranteed value when the port mounts.
    let mut scoped = true;
    crate::code::Scan::default().walk(&p.code_at(binding.expr), |step| {
        if step.op == Opcode::LoadSlot {
            let id = exact_plan::SlotsId(step.args[0] as u32);
            let slot = p.slot(id);
            scoped &= slot.owner.is_none() && !slot.late && p.route_hold_slot() != Some(id);
        } else if step.op == Opcode::LoadDerive {
            scoped = false;
        }
    });
    if !scoped
        || !scrolls_right(p, id, all_ltr)
        || !arms
            .iter()
            .all(|&(_, word)| matches!(word, "auto" | "scroll") && unthemed(word))
    {
        return false;
    }
    [
        (StyleId::Display, "flex"),
        (StyleId::FlexDirection, "row"),
        (StyleId::OverflowY, "hidden"),
    ]
    .into_iter()
    .all(|(key, word)| {
        unique(key)
            // Scroll layout replaces an implied Y axis with auto.
            .filter(|b| key != StyleId::OverflowY || b.written)
            .is_some_and(|b| b.direct_text(p) == Some(word) && unthemed(word))
    })
}

/// Resolve the two authored axes with the kernel rule and the scroll node's default.
pub(super) fn clip_axes(p: &Plan, n: &NodesRow) -> [bool; 2] {
    use crate::vocab::{NodeType, Overflow, StyleId};
    let mut axes = [Overflow::Visible; 2];
    if NodeType::from_wire(n.node_type).is_some_and(NodeType::scrolls_by_default) {
        axes[1] = Overflow::Auto;
    }
    for b in node_bindings(p, n) {
        let y = b.is_style(StyleId::OverflowY);
        if y || b.is_style(StyleId::OverflowX) {
            if let Some(v) = b.direct_text(p).and_then(Overflow::from_name) {
                axes[usize::from(y)] = v;
            }
        }
    }
    let [x, y] = axes;
    [
        x.computed(y) != Overflow::Visible,
        y.computed(x) != Overflow::Visible,
    ]
}

/// The kind a node mounts as, before a text binding is read: a native button, a
/// button box, or the kind its node type lowers to.
pub(super) fn selected_layout_kind<const LISTS: bool, const ROWS: u32>(
    p: &Plan,
    n: &NodesRow,
) -> Option<LayoutKind> {
    let ty = NodeType::from_wire(n.node_type);
    let special = match ty {
        Some(NodeType::Control) => button(p, n)
            .then_some(LayoutKind::Button)
            .or_else(|| progress(p, n))
            .or_else(|| form_control(p, n)),
        Some(NodeType::Pressable) => button_box(p, n).then_some(LayoutKind::ButtonBox),
        Some(NodeType::View) => view_kind(p, n),
        _ => None,
    };
    if special.is_some() {
        return special;
    }
    let rule = crate::support::node(n.node_type).or_else(|| match ty {
        Some(NodeType::Image) if p.surface == "terminal" => {
            Some(crate::support::Lower::Node(LayoutKind::Container))
        }
        Some(NodeType::Image) if crate::IMAGE_NODES || ROWS & crate::IMAGES != 0 => {
            Some(crate::support::Lower::Node(LayoutKind::Image))
        }
        Some(NodeType::List) if LISTS => crate::lists::lookup("node.List"),
        _ => None,
    });
    match rule {
        Some(crate::support::Lower::Node(kind)) => Some(kind),
        _ if ROWS & crate::CONTROLS != 0 => Some(LayoutKind::Container),
        _ => None,
    }
}
