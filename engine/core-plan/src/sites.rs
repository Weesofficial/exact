//! Static publications in the same mount order as the session.
use crate::vocab::{NodeType, PropId, StyleId};
#[cfg(any(exact_dials, not(exact_core_no_std)))]
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;
use exact_core::layout_seam::LayoutKind;
use exact_plan::{
    ArmsId, BindingKind, BindingsId, BindingsRow, EventKind, LooksRow, NodesId, NodesRow, Opcode,
    Plan, StrId,
};

mod buttons;
mod scroll;
#[cfg(test)]
mod tests;
pub use buttons::*;
pub use scroll::*;

pub fn node_bindings<'a>(
    p: &'a Plan,
    node: &NodesRow,
) -> impl DoubleEndedIterator<Item = BindingsRow> + 'a {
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

/// The look that a node takes while a control around it is pressed (LLP 1121 D8). A host shows
/// one press on a node, and `exact check` refuses a second.
pub fn pressed_look(p: &Plan, node: NodesId) -> Option<&LooksRow> {
    let first = p.looks.partition_point(|look| look.node < node);
    let mut looks = p.looks[first..].iter().take_while(|l| l.node == node);
    looks.find(|look| look.held() == 3)
}

/// A row of a pressed look as the press paint that a node's own `:active` lowers to.
pub fn pressed_row(mut b: BindingsRow) -> Option<BindingsRow> {
    b.id = match b.style_id()? {
        StyleId::BackgroundColor => StyleId::PressBackgroundColor,
        StyleId::Opacity => StyleId::PressOpacityTo,
        StyleId::Scale => StyleId::PressScale,
        _ => return None,
    } as u16;
    Some(b)
}

/// The rows of every pressed look, each as [`pressed_row`] gives it.
pub fn pressed_rows(p: &Plan) -> impl Iterator<Item = (BindingsId, BindingsRow)> + '_ {
    let looks = p.looks.iter().filter(|look| look.held() == 3);
    let rows = looks.flat_map(|look| look.bindings.iter());
    rows.filter_map(|id| Some((id, pressed_row(p.binding(id))?)))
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

/// An element inside an `svg`, a definition included.
#[cfg(not(exact_core_no_std))]
pub(super) fn in_svg(n: &NodesRow) -> bool {
    NodeType::from_wire(n.node_type).is_some_and(|ty| ty != NodeType::Svg && ty.svg_tag().is_some())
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
    enclosing_site(p, node.parent, node.arm)
}

pub(super) fn enclosing_site(
    p: &Plan,
    mut parent: Option<NodesId>,
    mut arm: Option<ArmsId>,
) -> Option<NodesId> {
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
    /// Whether the host can blur what this leaf draws.
    pub surface: for<'p> fn(
        &'p Plan,
        Option<&'p crate::ComponentCache<'p>>,
        NodesRow,
        &dyn Fn(exact_plan::BindingsId, &BindingsRow) -> Option<bool>,
    ) -> bool,
}

impl crate::paint::PaintUnit {
    /// A literal needs only the surface check. A choice can call a function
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
                    surface: foreground_surface::<COMPONENTS>,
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

    /// The checks of a host that blurs only decoded pictures.
    pub const fn picture_filters(mut self) -> Self {
        self.filter = Some(&FilterChecks {
            surface: |plan, _, node, _| {
                let symbol = |b: BindingsRow| {
                    b.is_prop(PropId::ImageSource)
                        && b.direct_text(plan)
                            .is_some_and(|s| s.starts_with("symbol:"))
                };
                node.node_type == NodeType::Image as u8 && !node_bindings(plan, &node).any(symbol)
            },
            inputs: Some(|p, b| Some(crate::paint::filter_calls(p, b))),
        });
        self
    }
}

/// A filter draws an image, the box’s own fill or the label’s own ink.
fn foreground_surface<'p, const COMPONENTS: bool>(
    plan: &'p Plan,
    index: Option<&'p crate::ComponentCache<'p>>,
    node: NodesRow,
    opt_out: &dyn Fn(exact_plan::BindingsId, &BindingsRow) -> Option<bool>,
) -> bool {
    use crate::vocab::StyleId as S;
    if node.node_type == NodeType::Image as u8 {
        return true;
    }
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
                        | S::MarginInlineStart
                        | S::MarginInlineEnd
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
    owns_ink(plan, index.filter(|_| COMPONENTS), node)
}

pub(super) fn shadow_refusal<'p, const SELECT: u32>(
    plan: &'p Plan,
    index: Option<&'p crate::ComponentCache<'p>>,
    node: NodesRow,
    (field, id): (u16, exact_plan::BindingsId),
    text: bool,
    leaf: bool,
    filters: Option<&FilterChecks>,
    parse: Option<crate::StyleLink>,
    linked: &dyn Fn(exact_plan::BindingsId, &BindingsRow) -> Option<bool>,
) -> Option<&'static str> {
    let glyph = field == StyleId::TextShadow as u16;
    let (mut drop, mut blur) = (false, false);
    if field == StyleId::Filter as u16 {
        filters?;
        if node_bindings(plan, &node).any(|b| b.is_style(StyleId::TextShadow)) {
            return Some("value.style.shadow_pair");
        }
        if let Some(read) = parse {
            let binding = plan.binding(id);
            // A drop shadow can cover children. A blur needs its own drawing surface.
            let mut invalid = false;
            let closed = crate::binding_closed_values_with::<SELECT>(plan, &binding, true, |v| {
                let Some(declared) = read(plan, &binding, &v) else {
                    invalid = true;
                    return Some(());
                };
                for declared in declared.in_modes() {
                    match declared {
                        crate::Declaration::Shadows(_) => drop = true,
                        crate::Declaration::Paint(op) => {
                            blur |= op.value != crate::paint::PaintValue::Points(0)
                        }
                        _ => {}
                    }
                }
                Some(())
            });
            // The binding diagnostic already names an unsupported value.
            if closed.is_some() && invalid {
                return None;
            }
        }
    } else if !glyph {
        return None;
    }
    if glyph || drop {
        if clip_axes(plan, &node).contains(&true)
            || node_bindings(plan, &node).any(|b| {
                matches!(b.style_id(), Some(StyleId::OverflowX | StyleId::OverflowY))
                    && b.direct_text(plan).is_none()
            })
        {
            return Some("value.style.shadow_clip");
        }
        let index = index.filter(|_| SELECT & crate::COMPONENTS != 0);
        if glyph && (!text || !leaf) || !owns_ink(plan, index, node) {
            return Some("value.style.text_shadow");
        }
        if !blur {
            return None;
        }
    }
    let check = filters?;
    let supported = leaf && (check.surface)(plan, index, node, linked);
    (!supported).then_some("value.style.filter")
}

fn owns_ink<'p>(
    plan: &'p Plan,
    index: Option<&'p crate::ComponentCache<'p>>,
    mut node: NodesRow,
) -> bool {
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
    index.is_some()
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
    pub clips: Clips,
    pub hidden: bool,
    pub placeholder_colour: Option<[u32; 2]>,
    pub press: bool,
    #[cfg(exact_native)]
    pub content_sizing: bool,
    #[cfg(exact_native)]
    pub selection_change: bool,
    #[cfg(exact_native)]
    pub composition_start: bool,
    #[cfg(exact_native)]
    pub composition_end: bool,
    #[cfg(exact_native)]
    pub paste: bool,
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
            clips: scroll::clips(clips, p, &node),
            #[cfg(exact_native)]
            content_sizing: Self::growing_textarea(p, &node),
            #[cfg(exact_native)]
            selection_change: (node.node_type == NodeType::TextInput as u8
                || Site::SELECTION && node.node_type == NodeType::Text as u8)
                && handles(p, &node, EventKind::Selectionchange),
            #[cfg(exact_native)]
            composition_start: cfg!(any(not(exact_core_product), exact_composition))
                && node.node_type == NodeType::TextInput as u8
                && handles(p, &node, EventKind::Compositionstart),
            #[cfg(exact_native)]
            composition_end: cfg!(any(not(exact_core_product), exact_composition))
                && node.node_type == NodeType::TextInput as u8
                && handles(p, &node, EventKind::Compositionend),
            #[cfg(exact_native)]
            paste: crate::PASTES && handles(p, &node, EventKind::Paste),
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

    /// A pushed page can have no background binding at all. A named scroll
    /// yields only a fill the compiler supplied.
    #[cfg(exact_native)]
    pub fn implicit_background(&self, p: &Plan, page: bool) -> bool {
        if self.declaration == crate::lists::VIEW {
            return false;
        }
        let mut found = page;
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

/// Whether code computes the `translate` of a box.
pub fn computes_translate(p: &Plan) -> bool {
    p.bindings
        .unique_iter()
        .any(|b| b.is_style(StyleId::Translate) && crate::literal_value(p, &b).is_none())
}

/// Whether layout has to place the boxes of a column by what they are. A plan holds the word
/// only for a gap: the compiler writes the system's padding as a number.
pub fn needs_system_spacing(p: &Plan) -> bool {
    // A computed gap can be any string of the plan.
    p.strings.iter().any(|s| s == exact_schema::spacing::NAME)
        && system_gap(p, |code| crate::result_literals(p, code).is_none())
}

/// Whether a gap has the word among the values that it is written with.
pub fn writes_system_spacing(p: &Plan) -> bool {
    system_gap(p, |_| false)
}

fn system_gap(p: &Plan, computed: impl Fn(exact_plan::Code) -> bool) -> bool {
    p.bindings.unique_iter().any(|b| {
        matches!(b.style_id(), Some(StyleId::RowGap | StyleId::ColumnGap))
            && (crate::result_has(p, b.expr, |s| s == exact_schema::spacing::NAME)
                || computed(b.expr))
    })
}

/// Whether this is an `input` that wraps its value (LLP 1245.001 D4).
pub fn vertical_input(plan: &Plan, node: &NodesRow) -> bool {
    node_bindings(plan, node).any(|b| b.is_prop(PropId::TextAxis))
}

pub fn editor_sizing(plan: &Plan, node: &NodesRow, binding: &BindingsRow) -> bool {
    let textarea = crate::native_tables::editor(plan, node, false);
    if !textarea && !vertical_input(plan, node) {
        return false;
    }
    let value = binding.direct_text(plan);
    if binding.id == StyleId::Resize as u16 {
        return textarea && value == Some("none");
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

/// Whether a native host can shrink this text to its box, if it does not wrap.
pub fn shrinks_one_line<const SELECT: u32>(
    mounts: &crate::Mounts<'_, SELECT>,
    id: NodesId,
    fit: &BindingsRow,
    leaf: impl Fn(NodesId) -> bool,
) -> bool {
    never_shrinks(mounts.plan, fit) || plain_line(mounts, id, leaf)
}

/// Whether a host that also shrinks a text that wraps can shrink this one.
#[cfg(exact_text_fit)]
pub fn shrinks_lines<const SELECT: u32>(
    mounts: &crate::Mounts<'_, SELECT>,
    id: NodesId,
    fit: &BindingsRow,
    leaf: impl Fn(NodesId) -> bool,
) -> bool {
    never_shrinks(mounts.plan, fit) || plain_text(mounts, id, leaf)
}

fn never_shrinks(p: &Plan, fit: &BindingsRow) -> bool {
    fit.direct_text(p)
        .is_some_and(|fit| fit.trim().eq_ignore_ascii_case("none"))
}

/// A line of its own that never wraps.
pub fn plain_line<const SELECT: u32>(
    mounts: &crate::Mounts<'_, SELECT>,
    id: NodesId,
    leaf: impl Fn(NodesId) -> bool,
) -> bool {
    let p = mounts.plan;
    let node = p.node(id);
    let white_space = styles(p, &node).filter(|(id, _)| *id == StyleId::WhiteSpace);
    white_space.last().is_some_and(|(_, b)| {
        crate::style_selection::unthemed_literal(p, &b)
            .is_some_and(|v| v.as_str() == Some("nowrap"))
    }) && plain_text(mounts, id, leaf)
}

/// A paragraph of its own, whose elements `leaf` accepts. A native control lays out its own text.
fn plain_text<const SELECT: u32>(
    mounts: &crate::Mounts<'_, SELECT>,
    id: NodesId,
    leaf: impl Fn(NodesId) -> bool,
) -> bool {
    use NodeType::{Control, Text, TextInput};
    let p = mounts.plan;
    let node = p.node(id);
    // The root of a shared component has a parent at each call.
    let owned = || {
        let around = mounts.ancestors_until(node.parent, node.arm, None, |_, _, _| true);
        around.into_iter().any(|at| {
            let kind = NodeType::from_wire(p.node(at).node_type);
            matches!(kind, Some(Control | Text | TextInput))
        })
    };
    node.node_type == Text as u8
        && !node_bindings(p, &node).any(|b| b.is_prop(PropId::Markup))
        && leaf(id)
        && !owned()
}

/// Whether this binding can put the ellipsis in the middle of a line.
pub fn cuts_middle(p: &Plan) -> impl Fn(BindingsRow) -> bool + '_ {
    let middle = word_test(p, |word| word.trim().eq_ignore_ascii_case("-exact-middle"));
    move |b| b.is_style(StyleId::TextOverflow) && middle(&b)
}

/// Whether a corner can follow the box around it. Share the string search across all corners.
pub fn follows_box_test(p: &Plan) -> impl Fn(&BindingsRow) -> bool + '_ {
    use StyleId::{
        BorderRadiusBottomLeft, BorderRadiusBottomRight, BorderRadiusTopLeft, BorderRadiusTopRight,
    };
    let corners = [
        BorderRadiusTopLeft,
        BorderRadiusTopRight,
        BorderRadiusBottomRight,
        BorderRadiusBottomLeft,
    ];
    let follows = word_test(p, |word| {
        let mut parts = word.split(['(', ',', ')']);
        parts.any(|part| part.trim().eq_ignore_ascii_case("-exact-concentric"))
    });
    move |b| corners.into_iter().any(|corner| b.is_style(corner)) && follows(b)
}

/// Whether a style can read the display's corner radius. Keep the test for all the bindings of a
/// pass: it searches the plan's strings at most once.
pub fn display_corner_test(p: &Plan) -> impl Fn(&BindingsRow) -> bool + '_ {
    // CSS allows a comment before the name, and its first `-` as an escape.
    let reads = word_test(p, |word| {
        let word = word.to_ascii_lowercase();
        word.contains("env(") && word.contains("exact-display-corner-radius")
    });
    move |b| b.kind == BindingKind::Style && reads(b)
}

/// Whether the plan can read the display's corner radius.
pub fn uses_display_corner(p: &Plan) -> bool {
    let reads = display_corner_test(p);
    p.nodes
        .iter()
        .any(|node| node_bindings(p, &node).any(|b| reads(&b)))
}

/// Whether a resource reads how the screen is turned.
pub fn reads_orientation(p: &Plan, r: &exact_plan::ResourcesRow) -> bool {
    reads_viewport(p, r, &["orientationType", "orientationAngle"])
}

/// Whether the plan reads how the screen is turned.
pub fn plan_reads_orientation(p: &Plan) -> bool {
    p.resources.iter().any(|r| reads_orientation(p, &r))
}

/// Whether a resource reads which pointers the device has.
pub fn reads_pointers(p: &Plan, r: &exact_plan::ResourcesRow) -> bool {
    reads_viewport(p, r, &["pointer", "hover", "anyPointer", "anyHover"])
}

fn reads_viewport(p: &Plan, r: &exact_plan::ResourcesRow, fields: &[&str]) -> bool {
    let reads = |field: &&str| p.field_index(r.ty, field).is_some();
    p.str(r.source) == "exactViewport" && fields.iter().any(reads)
}

/// Whether a font size can follow a reference style's custom font metrics.
pub fn scales_font(p: &Plan) -> impl Fn(BindingsRow) -> bool + '_ {
    let scaled = word_test(p, |word| {
        word.trim_start()
            .split_once('(')
            .is_some_and(|(name, _)| name.eq_ignore_ascii_case("-exact-scaled"))
    });
    move |b| b.is_style(StyleId::FontSize) && scaled(&b)
}

/// Whether this binding can put room between lines that keep their height.
pub fn gaps_lines(p: &Plan) -> impl Fn(BindingsRow) -> bool + '_ {
    let gap = word_test(p, |word| {
        let name = word.trim_start().get(..11);
        name.is_some_and(|name| name.eq_ignore_ascii_case("-exact-gap("))
    });
    move |b| b.is_style(StyleId::LineHeight) && gap(&b)
}

/// Closed bindings use their own values. Open bindings share one search of the plan's strings.
fn word_test<'a>(
    p: &'a Plan,
    such: impl Fn(&str) -> bool + 'a,
) -> impl Fn(&BindingsRow) -> bool + 'a {
    let in_pool = core::cell::OnceCell::new();
    move |b| {
        let mut known = false;
        let closed = crate::binding_closed_values(p, b, |value| {
            known |= value.as_str().is_some_and(&such);
            Some(())
        });
        known || closed.is_none() && *in_pool.get_or_init(|| p.strings.iter().any(&such))
    }
}

pub(super) fn literal_prop(p: &Plan, node: &NodesRow, prop: PropId) -> Option<StrId> {
    node_bindings(p, node)
        .rfind(|b| b.is_prop(prop))
        .and_then(|b| crate::direct(&p.code_at(b.expr), Opcode::Str))
        .map(StrId)
}

// Share the string pool lookup across control and semantic tag checks.
#[inline(never)]
pub fn literal_text<'a>(p: &'a Plan, node: &NodesRow, prop: PropId) -> Option<&'a str> {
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
/// The declarations directly inside each one, in any mount of them. A component's outermost box
/// is inside each element that uses it, and what fills a slot is inside the element around the slot.
#[cfg(any(exact_dials, not(exact_core_no_std)))]
pub(crate) fn inside(p: &Plan) -> BTreeMap<NodesId, Vec<NodesId>> {
    let mut outer = BTreeMap::<ArmsId, Vec<(Option<NodesId>, Option<ArmsId>)>>::new();
    for site in &p.component_uses {
        let body = p.component_def(site.def).arm;
        outer.entry(body).or_default().push((site.parent, site.arm));
    }
    for frame in &p.component_use_frames {
        let Some(fill) = frame.slot_arm else { continue };
        let def = p.component_use(frame.use_id).def;
        let slots = p.component_slots.iter().filter(|slot| slot.def == def);
        let slots = slots.map(|slot| (slot.parent, slot.arm));
        outer.entry(fill).or_default().extend(slots);
    }
    let mut inside = BTreeMap::<NodesId, Vec<NodesId>>::new();
    for id in (0..p.nodes.len() as u32).map(NodesId) {
        let node = p.node(id);
        let mut seen = BTreeSet::new();
        let mut pending = Vec::from([(node.parent, node.arm)]);
        while let Some((parent, arm)) = pending.pop() {
            if let Some(parent) = parent {
                inside.entry(parent).or_default().push(id);
            } else if let Some(arm) = arm.filter(|arm| seen.insert(*arm)) {
                match outer.get(&arm) {
                    Some(places) => pending.extend(places),
                    None => {
                        let region = p.region(p.arm(arm).region);
                        pending.push((region.parent, region.arm));
                    }
                }
            }
        }
    }
    inside
}

/// Whether the Android canvas can turn `n` with all that is inside it, in any mount. A text field
/// is a view that takes no angle, and a scroller follows the finger along the axes of the screen.
#[cfg(not(exact_core_no_std))]
pub(super) fn turns_whole(p: &Plan, inside: &BTreeMap<NodesId, Vec<NodesId>>, n: NodesId) -> bool {
    let mut seen = BTreeSet::from([n]);
    let mut pending = Vec::from([n]);
    while let Some(id) = pending.pop() {
        let node = p.node(id);
        let fixed = match NodeType::from_wire(node.node_type) {
            Some(NodeType::TextInput | NodeType::ScrollView | NodeType::List) => true,
            // The canvas draws these two.
            Some(NodeType::Control) => !matches!(
                literal_text(p, &node, PropId::Type),
                Some("button" | "progress")
            ),
            _ => false,
        };
        if fixed || own_window(p, &node) || authored_scroller(p, &node) {
            return false;
        }
        let inner = inside.get(&id).into_iter().flatten();
        pending.extend(inner.filter(|id| seen.insert(**id)));
    }
    true
}

/// Whether the host shows `n` in a window of its own.
#[cfg(not(exact_core_no_std))]
pub(super) fn own_window(p: &Plan, n: &NodesRow) -> bool {
    dialog_block(p, n) || node_bindings(p, n).any(|b| b.is_prop(PropId::Popover))
}
/// Whether an overflow declaration can make `n` scroll.
#[cfg(not(exact_core_no_std))]
pub(super) fn authored_scroller(p: &Plan, n: &NodesRow) -> bool {
    node_bindings(p, n).any(|b| {
        (b.is_style(StyleId::OverflowX) || b.is_style(StyleId::OverflowY))
            && !matches!(b.direct_text(p), Some("visible" | "hidden" | "clip"))
    }) && !clip_choice(p, n)
}
pub(super) fn report_scale(tag: &str) -> Option<u32> {
    match tag {
        "template" => Some(1),
        "template@2x" => Some(2),
        "template@3x" => Some(3),
        _ => None,
    }
}

pub(super) fn view_kind(p: &Plan, n: &NodesRow) -> Option<LayoutKind> {
    let scrolls = [NodeType::ScrollView as u8, NodeType::List as u8].contains(&n.node_type);
    if !scrolls && n.node_type != NodeType::View as u8 {
        return None;
    }
    let (mut tag, mut popover) = (None, false);
    for b in node_bindings(p, n) {
        if b.is_prop(PropId::SemanticTag) {
            tag = b.direct_text(p);
        } else if b.is_prop(PropId::Popover) {
            popover = b.direct_text(p).is_some();
        }
    }
    match tag {
        // The popover layout gives the report its own containing block, even
        // under display:none. Only the popover property opens a window.
        Some(tag) if cfg!(exact_out_of_flow) && report_scale(tag).is_some() => {
            Some(LayoutKind::Popover)
        }
        Some("dialog") if !scrolls => Some(LayoutKind::Dialog),
        _ if popover => Some(if scrolls {
            LayoutKind::ScrollPopover
        } else {
            LayoutKind::Popover
        }),
        Some(tag) if !scrolls => table_tag(tag),
        _ => None,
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
        return (crate::COLOR_WELLS && color_input(p, n)).then_some(LayoutKind::Color);
    }
    let ty = literal_text(p, n, PropId::Type);
    let role = literal_text(p, n, PropId::AccessibilityRole);
    Some(match ty {
        Some("button" | "progress") => return None,
        Some("file") => LayoutKind::File,
        Some("select") => LayoutKind::Select,
        Some("range") if role == Some("spinbutton") => LayoutKind::Stepper,
        Some("range") => LayoutKind::Range,
        Some("date") => LayoutKind::Date,
        Some("time") => LayoutKind::Time,
        Some("datetime-local") => LayoutKind::DateTimeLocal,
        Some("radio") => LayoutKind::Checkbox,
        _ if role == Some("switch") => LayoutKind::Switch,
        _ => LayoutKind::Checkbox,
    })
}

/// Keep calendars and selects with other presentations out of button measurement.
pub(super) fn control_box(p: &Plan, n: &NodesRow) -> Option<LayoutKind> {
    let kind = form_control(p, n)?;
    let days = cfg!(exact_date_metrics)
        && kind == LayoutKind::Date
        && node_bindings(p, n).any(|b| b.is_prop(PropId::Multiple));
    #[cfg(exact_button_metrics)]
    if kind == LayoutKind::Select && !popup_button(p, n) {
        return Some(LayoutKind::SelectList);
    }
    Some(if days { LayoutKind::Dates } else { kind })
}

pub(super) fn color_input(p: &Plan, n: &NodesRow) -> bool {
    n.node_type == NodeType::TextInput as u8 && literal_text(p, n, PropId::Type) == Some("color")
}

fn controls_of_kind(p: &Plan, kind: LayoutKind) -> impl Iterator<Item = NodesId> + '_ {
    p.nodes
        .iter()
        .enumerate()
        .filter_map(move |(i, n)| (form_control(p, &n) == Some(kind)).then_some(NodesId(i as u32)))
}

pub fn popup_button(p: &Plan, n: &NodesRow) -> bool {
    form_control(p, n) == Some(LayoutKind::Select)
        && literal_text(p, n, PropId::ToolbarPlacement) != Some("search")
        && !node_bindings(p, n)
            .any(|b| b.is_prop(PropId::SelectWheel) || b.is_prop(PropId::NavigationPresentation))
}

pub fn needs_popup(p: &Plan) -> bool {
    p.nodes.iter().any(|n| popup_button(p, &n))
}

pub(super) fn checkbox_button(p: &Plan, n: &NodesRow) -> bool {
    form_control(p, n) == Some(LayoutKind::Checkbox)
        && literal_text(p, n, PropId::Type) == Some("checkbox")
}

pub fn needs_checkbox(p: &Plan) -> bool {
    p.nodes.iter().any(|n| checkbox_button(p, &n))
}

pub fn needs_switch(p: &Plan) -> bool {
    controls_of_kind(p, LayoutKind::Switch).next().is_some()
}

/// Whether the plan mounts a checkbox or a switch.
pub fn needs_toggle(p: &Plan) -> bool {
    use LayoutKind::{Checkbox, Switch};
    p.nodes.iter().any(|n| {
        matches!(form_control(p, &n), Some(Checkbox | Switch))
            && literal_text(p, &n, PropId::Type) != Some("radio")
    })
}

/// Shared by saved-plan admission and the AppKit suppression button link.
pub fn alert_checkboxes(p: &Plan) -> bool {
    in_alert(p, |n| {
        n.node_type == NodeType::Control as u8
            && literal_text(p, n, PropId::Type) == Some("checkbox")
    })
}

/// Whether an alert has a picture of its own.
pub fn alert_icon(p: &Plan) -> bool {
    in_alert(p, |n| n.node_type == NodeType::Image as u8)
}

fn in_alert(p: &Plan, asks: impl Fn(&NodesRow) -> bool) -> bool {
    let mut cache = crate::ComponentCache::default();
    let mounts: crate::Mounts<'_> = crate::Mounts::new(p, &mut cache);
    p.nodes.iter().any(|n| {
        // A button of the alert has rows of its own, so only a direct row counts.
        let parents = || mounts.ancestors_until(n.parent, n.arm, None, |_, _, _| true);
        asks(&n)
            && parents().into_iter().any(|id| {
                let owner = p.node(id);
                dialog_block(p, &owner)
                    && literal_text(p, &owner, PropId::AccessibilityRole) == Some("alertdialog")
            })
    })
}

/// Products with a date or time control need the native calendar or clock.
pub fn needs_date_picker(p: &Plan) -> bool {
    needs_time_picker(p) || controls_of_kind(p, LayoutKind::Date).next().is_some()
}

/// Whether the plan mounts an input for a time, or for a date with a time.
pub fn needs_time_picker(p: &Plan) -> bool {
    [LayoutKind::Time, LayoutKind::DateTimeLocal]
        .into_iter()
        .any(|kind| controls_of_kind(p, kind).next().is_some())
}

/// Why a native date picker refuses a `step`, after the name of its platform.
pub const DATE_STEP_REASON: &str =
    "date inputs offer every day, so they cannot keep a step of days";
pub const DATE_STEP_REPAIR: &str =
    "Remove `step`. Check the chosen day in the action, or offer the days in a `select`.";

/// The `step` of a date input, unless it is always one day.
pub fn unkept_date_step(p: &Plan, node: &NodesRow) -> Option<BindingsId> {
    if form_control(p, node) != Some(LayoutKind::Date) {
        return None;
    }
    let ids = node.bindings.iter();
    let id = ids
        .filter(|&id| p.binding(id).is_prop(PropId::Step))
        .last()?;
    let mut daily = false;
    let closed = crate::binding_closed_values(p, &p.binding(id), |step| {
        daily = step.as_str()?.parse() == Ok(1);
        daily.then_some(())
    });
    (closed.is_none() || !daily).then_some(id)
}

/// Lowering has checked each token. Finder takes file filters alone, without
/// the web's text transfers or a local link type (LLP 1263.003).
pub fn file_drop_filter(list: &str) -> bool {
    list.split(',').map(str::trim).all(|token| {
        !token.is_empty()
            && !token.eq_ignore_ascii_case("text/plain")
            && !token.eq_ignore_ascii_case("text/uri-list")
            && (!token
                .get(..8)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("x-exact/"))
                || token.eq_ignore_ascii_case("x-exact/file"))
    })
}

/// File inputs need a document picker on the target host.
pub fn file_inputs(p: &Plan) -> impl Iterator<Item = NodesId> + '_ {
    controls_of_kind(p, LayoutKind::File)
}

/// Whether the plan mounts a file input.
pub fn needs_file_picker(p: &Plan) -> bool {
    file_inputs(p).next().is_some()
}

/// Whether the app's `Picked` has `relativePath`. The compiler leaves the field out of an app that
/// neither names it nor takes a folder.
pub fn relative_paths(p: &Plan) -> bool {
    p.types.iter().any(|t| {
        p.str(t.name) == "Picked"
            && (t.fields.iter()).any(|f| p.str(p.field(f).name) == "relativePath")
    })
}

/// Whether `node` is an `input type="file"`.
pub fn file_input(p: &Plan, node: &NodesRow) -> bool {
    form_control(p, node) == Some(LayoutKind::File)
}

pub fn range_inputs(p: &Plan) -> impl Iterator<Item = NodesId> + '_ {
    controls_of_kind(p, LayoutKind::Range)
}

/// Whether the plan mounts a slider.
pub fn needs_slider(p: &Plan) -> bool {
    range_inputs(p).next().is_some()
}

pub fn needs_stepper(p: &Plan) -> bool {
    controls_of_kind(p, LayoutKind::Stepper).next().is_some()
}

/// Whether a `select` opens its options as a page of the navigation stack.
pub fn pushes_select(p: &Plan) -> bool {
    p.router.is_some()
        && controls_of_kind(p, LayoutKind::Select).any(|id| {
            node_bindings(p, &p.node(id)).any(|b| b.is_prop(PropId::NavigationPresentation))
        })
}

pub fn needs_color_well(p: &Plan) -> bool {
    p.nodes.iter().any(|n| color_input(p, &n))
}

/// Whether a colour input edits opacity.
pub fn color_alpha(p: &Plan) -> bool {
    p.nodes
        .iter()
        .any(|n| color_input(p, &n) && node_bindings(p, &n).any(|b| b.is_prop(PropId::Alpha)))
}

/// Whether a native host can offer `node` as the app's own spinbutton. Assistive technology
/// changes the value with the arrow keys, so the box needs `tabindex` and a `keydown` handler.
pub fn hosts_spinbutton(p: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::View as u8
        && handles(p, node, EventKind::Key)
        && !handles(p, node, EventKind::Press)
        && node_bindings(p, node)
            .any(|b| b.is_prop(PropId::TabIndex) || b.is_prop(PropId::Focusable))
}

/// Whether `node` can be a spinbutton that the app draws itself.
pub fn is_own_spinbutton(p: &Plan, node: &NodesRow) -> bool {
    hosts_spinbutton(p, node)
        && node_bindings(p, node)
            .filter(|b| b.is_prop(PropId::AccessibilityRole))
            .any(|b| {
                let mut named = false;
                let closed = crate::closed_words(p, &b, |role| named |= role == "spinbutton");
                named || !closed
            })
}

/// Whether the plan can mount a spinbutton that the app draws itself.
pub fn own_spinbutton(p: &Plan) -> bool {
    p.nodes.iter().any(|node| is_own_spinbutton(p, &node))
}

pub fn needs_slider_text(p: &Plan) -> bool {
    range_inputs(p)
        .chain(controls_of_kind(p, LayoutKind::Stepper))
        .any(|id| node_bindings(p, &p.node(id)).any(|b| b.is_prop(PropId::AccessibilityValueText)))
}

/// Whether a button names other titles that its width holds (`-exact-sizing-titles`).
pub fn sizing_titles(p: &Plan) -> bool {
    p.bindings
        .iter()
        .any(|b| b.is_prop(PropId::TextReservation))
}

/// Whether content that `display` hides follows the control that opens it, as in a `details`.
pub fn disclosures(p: &Plan) -> bool {
    let binds = |n: &NodesRow, found: fn(&BindingsRow) -> bool| {
        node_bindings(p, n).any(|b| found(&b) && b.direct_text(p).is_none())
    };
    p.nodes.iter().enumerate().any(|(at, opener)| {
        binds(&opener, |b| b.is_prop(PropId::AccessibilityExpanded))
            && opener.parent.is_some()
            && p.nodes
                .iter()
                .skip(at + 1)
                .find(|n| n.parent == opener.parent)
                .is_some_and(|content| binds(&content, |b| b.is_style(StyleId::Display)))
    })
}

/// Whether the drag of a scroller can put a field's keyboard away (`keyboardDismissMode`).
pub fn keyboard_dismissal(p: &Plan) -> bool {
    p.nodes
        .iter()
        .any(|n| n.node_type == NodeType::TextInput as u8)
        && p.bindings
            .iter()
            .any(|b| b.is_prop(PropId::KeyboardDismissMode))
}

/// Whether a scroller hears a finger begin or end a drag of it.
pub fn scroll_drags(p: &Plan) -> bool {
    use exact_plan::EventKind::{Scrolldragend, Scrolldragstart};
    p.handlers
        .iter()
        .any(|h| matches!(h.event, Scrolldragstart | Scrolldragend))
}

/// The `markup` of a field that shows Markdown, now or once a bound mode turns it on.
pub fn markdown_field(p: &Plan, node: &NodesRow) -> Option<exact_plan::BindingsId> {
    if node.node_type != NodeType::TextInput as u8 {
        return None;
    }
    node.bindings.iter().find(|&id| {
        let b = p.binding(id);
        b.is_prop(PropId::Markup) && b.direct_text(p) != Some("none")
    })
}

/// Whether an element hears its selection change.
pub fn selection_events(p: &Plan) -> bool {
    p.handlers
        .iter()
        .any(|h| h.event == exact_plan::EventKind::Selectionchange)
}

/// Whether an element hears a pointer go down, move, lift or be taken away.
pub fn pointer_events(p: &Plan) -> bool {
    use exact_plan::EventKind::{Pointercancel, Pointerdown, Pointermove, Pointerup};
    p.handlers.iter().any(|h| {
        matches!(
            h.event,
            Pointerdown | Pointermove | Pointerup | Pointercancel
        )
    })
}

/// Whether a scroller can snap and hears which element it came to rest on.
pub fn snap_changes(p: &Plan) -> bool {
    let event = exact_plan::EventKind::Scrollsnapchange;
    p.handlers.iter().any(|h| h.event == event) && crate::native_tables::uses_scroll_snap(p)
}

/// Whether the `load` action of an image takes the size of its source.
pub fn takes_load_size(p: &Plan, node: &NodesRow) -> bool {
    use exact_plan::EventKind::Load;
    let loads = (node.handlers.iter())
        .map(|id| p.handler(id))
        .filter(|h| h.event == Load);
    node.node_type == NodeType::Image as u8 && p.takes_record(loads, 0, |_| true)
}

/// Whether [`takes_load_size`] holds for any image.
pub fn load_sizes(p: &Plan) -> bool {
    p.nodes.iter().any(|n| takes_load_size(p, &n))
}

/// Whether an action hears a pinch.
pub fn pinches(p: &Plan) -> bool {
    use exact_plan::EventKind::{Pinch, Pinchrelease};
    p.handlers
        .iter()
        .any(|h| matches!(h.event, Pinch | Pinchrelease))
}

/// Whether an `aria-keyshortcuts` can hold a string that `names` accepts. A computed one can be
/// any string of the plan.
pub fn names_shortcut(p: &Plan, names: impl Fn(&str) -> bool) -> bool {
    for b in p
        .bindings
        .iter()
        .filter(|b| b.is_prop(PropId::AccessibilityKeyShortcuts))
    {
        let Some(keys) = crate::native_tables::literal_string(p, b.expr) else {
            // The pool also contains every literal shortcut, so this search is final.
            return p.strings.iter().any(names);
        };
        if names(keys) {
            return true;
        }
    }
    false
}

/// The canvases and boxes that take keys: each has `tabindex` and hears one of these events.
pub fn key_surfaces<'a>(
    p: &'a Plan,
    events: &'a [EventKind],
) -> impl Iterator<Item = NodesRow> + 'a {
    (events.iter())
        .flat_map(move |&event| crate::native_tables::listeners(p, event))
        .map(|(_, node)| node)
        .filter(|node| {
            [NodeType::View as u8, NodeType::Canvas as u8].contains(&node.node_type)
                && node_bindings(p, node).any(|b| b.is_prop(PropId::TabIndex))
        })
}

/// The fields that a person types in, and not the other controls that `input` writes.
pub fn text_fields(p: &Plan) -> impl Iterator<Item = NodesRow> + '_ {
    p.nodes.iter().filter(|node| {
        node.node_type == NodeType::TextInput as u8 && form_control(p, node).is_none()
    })
}

/// Whether a canvas that takes keys can open the software keyboard.
pub fn canvas_keyboard(p: &Plan, events: &[EventKind]) -> bool {
    key_surfaces(p, events).any(|node| {
        node.node_type == NodeType::Canvas as u8
            && node_bindings(p, &node).any(|b| b.is_prop(PropId::InputMode))
    })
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
    // The host shows the activity indicator in the bar's box while a computed value is `none`.
    let determinate = node_bindings(p, n).any(|b| {
        (b.is_prop(PropId::Value) || b.is_prop(PropId::Start))
            && p.code_at(b.expr) != [Opcode::None as u8, Opcode::Return as u8]
    });
    Some(if determinate {
        LayoutKind::ProgressBar
    } else {
        LayoutKind::Progress
    })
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
            .or_else(|| control_box(p, n)),
        Some(NodeType::Pressable) => button_box(p, n).then_some(LayoutKind::ButtonBox),
        Some(NodeType::View | NodeType::ScrollView) => view_kind(p, n),
        Some(NodeType::List) if LISTS => view_kind(p, n),
        Some(NodeType::TextInput) => form_control(p, n),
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
