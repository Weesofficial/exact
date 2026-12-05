//! Flat drawing commands for ONE accepted content publication. This is neither
//! a mutable view tree nor another layout graph. It pins exact paragraphs,
//! palettes, source/link artifacts and charged image owners across candidate
//! changes, including destroyed keys. Shell origin/clip and scroll remain live.
use super::*;
use exact_kernel::{NodeKey, RegionPublication};
use exact_plan::EventKind;
use exact_runner::runner::{ActionBinding, ActionBindingRefusal};

#[derive(Clone)]
pub(crate) enum ActionSlot {
    Absent,
    Refused,
    Bound(Rc<ActionBinding>),
}
type CapturedAction = Option<Result<ActionBinding, ActionBindingRefusal>>;
/// Borrowed only during CPU capture/replay. Scene and the ordinary painter do
/// not acquire a Runner, handler graph or candidate snapshot.
pub(crate) struct RegionActions<'a> {
    pub capture: &'a mut dyn FnMut(NodeKey, EventKind) -> CapturedAction,
    pub eligible: &'a dyn Fn(NodeKey) -> bool,
    pub motion: &'a dyn Fn(NodeKey, &Rc<()>) -> bool,
}
#[derive(Clone)]
pub(crate) struct ActionNode {
    pub key: NodeKey,
    pub parent: Option<NodeKey>,
    pub blocked: bool,
    pub press: ActionSlot,
    pub swipe: ActionSlot,
    /// `swipeleft`'s, the mirror of `swipe` (Charlie, 2026-11-10).
    pub swipe_left: ActionSlot,
    swipe_policy: Option<(exact_kernel::TouchAction, Option<exact_motion::Transition>)>,
}
impl ActionNode {
    pub(crate) fn swipe_matches(&self, node: &NodeRef<'_>, kernel: &Kernel) -> bool {
        self.swipe_policy
            .as_ref()
            .is_some_and(|(touch, transition)| {
                *touch == node.style.touch_action
                    && Presented::from_style(node.style) == Presented::IDENTITY
                    && node
                        .style
                        .transition
                        .matching(exact_motion::Property::Translate)
                        == transition.as_ref()
                    && !node.children().iter().any(|id| {
                        kernel
                            .node(*id)
                            .is_some_and(|n| n.props.bool(PropId::SwipeIndicator) == Some(true))
                    })
            })
    }
    /// A node's press and swipe bindings as the runner captures them now.
    fn capture(
        node: &NodeRef<'_>,
        scene: &Scene<'_>,
        actions: &mut RegionActions<'_>,
        budget: &mut ActionBudget,
    ) -> Result<Self, String> {
        let mut slot = |kind| -> Result<ActionSlot, String> {
            let slot = match (actions.capture)(node.key, kind) {
                None => ActionSlot::Absent,
                Some(Ok(binding)) => ActionSlot::Bound(Rc::new(binding)),
                Some(Err(_)) => ActionSlot::Refused,
            };
            budget.hold(&slot)?;
            Ok(slot)
        };
        let press = slot(EventKind::Press)?;
        let swipe = slot(EventKind::Swiperight)?;
        let swipe_left = slot(EventKind::Swipeleft)?;
        let swipe_policy = ([&swipe, &swipe_left]
            .iter()
            .any(|s| matches!(s, ActionSlot::Bound(_)))
            && Presented::from_style(node.style) == Presented::IDENTITY
            && !node.children().iter().any(|id| {
                scene
                    .kernel
                    .node(*id)
                    .is_some_and(|n| n.props.bool(PropId::SwipeIndicator) == Some(true))
            })
            && matches!(
                node.style.touch_action,
                exact_kernel::TouchAction::None
                    | exact_kernel::TouchAction::PanY
                    | exact_kernel::TouchAction::PanLeftPanY
                    | exact_kernel::TouchAction::PanRightPanY
            ))
        .then(|| {
            (
                node.style.touch_action.pans(),
                node.style
                    .transition
                    .matching(exact_motion::Property::Translate)
                    .cloned(),
            )
        });
        Ok(ActionNode {
            key: node.key,
            parent: node
                .parent
                .and_then(|id| scene.kernel.node(id))
                .map(|n| n.key),
            blocked: !(actions.eligible)(node.key),
            press,
            swipe,
            swipe_left,
            swipe_policy,
        })
    }
}
/// What a picture's captured actions hold, against their limits.
#[derive(Default)]
struct ActionBudget {
    events: usize,
    utf8: usize,
}
impl ActionBudget {
    fn hold(&mut self, slot: &ActionSlot) -> Result<(), String> {
        let utf8 = match slot {
            ActionSlot::Absent => return Ok(()),
            ActionSlot::Refused => 0,
            ActionSlot::Bound(binding) => binding.retained_utf8_bytes(),
        };
        self.events += 1;
        if self.events > 256 {
            return Err("content retained action count limit".into());
        }
        self.utf8 += utf8;
        if self.utf8 > 65536 {
            return Err("content retained action UTF-8 limit".into());
        }
        Ok(())
    }
    fn keep(&mut self, action: &ActionNode) -> Result<(), String> {
        [&action.press, &action.swipe, &action.swipe_left]
            .into_iter()
            .try_for_each(|slot| self.hold(slot))
    }
}
const COMMANDS: usize = exact_kernel::region::REGION_NODES * 12;
/// Numeric interaction geometry owned by the same picture as the pixels.
/// Collection limits include the logical end, even when its row is unmounted.
#[derive(Clone, Copy)]
pub(crate) struct ScrollBounds {
    pub axes: (Overflow, Overflow),
    pub min: (f32, f32),
    pub max: (f32, f32),
}
impl ScrollBounds {
    /// `collection_max` is a collection's range on its main axis: y for a
    /// block list, x for a flex (row) one, the runner's rule at creation
    /// (LLP 1070 H1).
    pub(super) fn capture(
        node: &NodeRef<'_>,
        kernel: &Kernel,
        collection_max: Option<f32>,
    ) -> Self {
        Self::capture_with(
            node,
            kernel,
            collection_max,
            &|id| {
                kernel
                    .node(id)
                    .map_or(Presented::IDENTITY, |n| Presented::from_style(n.style))
            },
            &Default::default(),
        )
    }
    fn capture_with(
        node: &NodeRef<'_>,
        kernel: &Kernel,
        collection_max: Option<f32>,
        presented: &dyn Fn(ViewId) -> Presented,
        scaled_presented: &std::collections::BTreeSet<ViewId>,
    ) -> Self {
        let axes = effective_overflow(node);
        // Not a scroll container: nothing to measure; it never moves (CSS Overflow 3 §3).
        if matches!(axes.0, Overflow::Visible | Overflow::Clip)
            && matches!(axes.1, Overflow::Visible | Overflow::Clip)
            && collection_max.is_none()
        {
            return Self {
                axes,
                min: (0., 0.),
                max: (0., 0.),
            };
        }
        let (min_x, min_y, width, height) =
            super::space::content_extent_with(node, kernel, presented, scaled_presented);
        // A claimed scroller's range is its content and its insets past its reached scrollport (LLP 1123 D14)
        let ([t, r, b, l], [it, ir, ib, il]) = presented(node.id)
            .scroll
            .map_or(([0.; 4], [0.; 4]), |c| (c.reach, c.insets));
        let [rev_x, rev_y] = node.content_reversed();
        let min = (
            if rev_x {
                (min_x - il - ir + l + r).min(0.)
            } else {
                0.
            },
            if rev_y {
                (min_y - it - ib + t + b).min(0.)
            } else {
                0.
            },
        );
        let mut max = (
            if rev_x {
                (width - node.frame.width).max(0.)
            } else {
                (width - node.frame.width + il + ir - l - r).max(0.)
            },
            if rev_y {
                (height - node.frame.height).max(0.)
            } else {
                (height - node.frame.height + it + ib - t - b).max(0.)
            },
        );
        match collection_max {
            Some(main) if node.style.display == exact_kernel::Display::Flex => max.0 = main,
            Some(main) => max.1 = main,
            None => {}
        }
        Self { axes, min, max }
    }
    pub(crate) fn clamp(self, offset: (f32, f32)) -> (f32, f32) {
        (
            offset.0.clamp(self.min.0, self.max.0),
            offset.1.clamp(self.min.1, self.max.1),
        )
    }
}
// Flat enter/leave order, not a second mutable tree. Geometry is never baked
// into a relative coordinate that would later be translated after rasterization.
enum Command {
    Enter(usize),
    Leave(usize),
}
enum Payload {
    Empty,
    Image(
        Arc<Bitmap>,
        ObjectFit,
        exact_kernel::object::Position,
        Box<exact_kernel::Env>,
        Option<[u8; 4]>,
        exact_kernel::ImageRendering,
    ),
    Text(
        Rc<Paragraph>,
        Option<Rc<inline_frame::Captured>>,
        Vec<TextCommand>,
    ),
    /// An `svg`'s scene as resolved at capture (LLP 1055.000 §4: SVG in a
    /// retained region; the instant is the capture's), its wide colours
    /// settled for the capture's appearance (LLP 1121 stage 4).
    Svg(Rc<exact_kernel::svg::Scene>),
}
enum TextCommand {
    Begin(f32, Vec<crate::text::backgrounds::InlinePaint>),
    Ink(super::text_shadow::TextInk),
    End(f32),
}

struct NodePaint {
    ordinal: usize,
    key: NodeKey,
    id: ViewId,
    pointer_hit: bool,
    visible: bool,
    scrollbar: bool,
    paint: BoxPaint,
    payload: Payload,
    opacity: f32,
    /// Its effective overflow, which says what it clips its children to.
    axes: (Overflow, Overflow),
    css_clip: exact_kernel::clip::ClipPath,
    scroll: Option<(f32, f32)>,
    action: ActionNode,
}
impl NodePaint {
    fn clips(&self) -> bool {
        self.axes != (Overflow::Visible, Overflow::Visible)
    }
}
pub(super) struct Picture {
    publication: Rc<RegionPublication>,
    commands: Vec<Command>,
    nodes: Vec<NodePaint>,
    scroll: BTreeMap<NodeKey, ScrollBounds>,
    dark: bool,
    scale: u32,
    incarnation: Rc<()>,
    owner: ViewId,
    action_identity: Rc<()>,
    by_id: BTreeMap<ViewId, usize>,
    /// The painter's `region_motion` when it was taken.
    motion: u64,
}
impl Picture {
    pub(super) fn belongs_to(&self, region: &crate::content_region::ContentRegionState) -> bool {
        Rc::ptr_eq(&self.incarnation, region.incarnation())
    }
    pub(super) fn publication(&self) -> &Rc<RegionPublication> {
        &self.publication
    }
    pub(super) fn matches(&self, publication: &Rc<RegionPublication>) -> bool {
        Rc::ptr_eq(&self.publication, publication)
    }
    pub(super) fn capture(
        painter: &mut Painter,
        scene: &Scene<'_>,
        region: &crate::content_region::ContentRegionState,
        publication: &Rc<RegionPublication>,
        collection_limits: &BTreeMap<ViewId, f32>,
        actions: &mut RegionActions<'_>,
    ) -> Result<Rc<Self>, String> {
        if let Some(p) = &painter.region_picture {
            if p.matches(publication)
                && p.dark == painter.dark
                && p.scale == painter.scale.to_bits()
                && p.motion == painter.region_motion
            {
                return Ok(p.clone());
            }
        }
        // @ref LLP 1003.003 D7 — a picture taken again for the publication
        // it holds (a clip that moves, the appearance or the scale) keeps the
        // actions it captured and their identity: a press or a swipe begun
        // on it goes on across the pixels and outlines it takes again.
        let kept = (painter.region_picture.as_ref())
            .filter(|p| p.matches(publication) && p.belongs_to(region))
            .cloned();
        if publication.frames().len() > exact_kernel::region::REGION_NODES {
            return Err("content mounted node limit".into());
        }
        let mut scroll = BTreeMap::new();
        let mut ordinals = BTreeMap::new();
        for (ordinal, f) in publication.frames().iter().enumerate() {
            ordinals.insert(f.node, ordinal);
            let node = scene
                .kernel
                .node_by_key(f.node)
                .ok_or("content node retired before capture")?;
            // A swipe that moves a kept picture's node holds its permit,
            // which replay checks
            if kept.is_none() && (scene.presented)(node.id).moves() {
                return Err("content capture refuses internally transformed presentation".into());
            }
            if node.node_type == NodeType::TextInput {
                return Err(
                    "content capture refuses input controls inside retained content".into(),
                );
            }
            if zoom::range(&node).is_some() {
                return Err("content capture refuses a zoomable scroller".into());
            }
            let axes = effective_overflow(&node);
            if axes.0 != Overflow::Visible || axes.1 != Overflow::Visible {
                scroll.insert(
                    node.key,
                    ScrollBounds::capture(
                        &node,
                        scene.kernel,
                        collection_limits.get(&node.id).copied(),
                    ),
                );
            }
        }
        enum Visit {
            Enter(ViewId),
            Leave(usize),
        }
        let content = scene
            .kernel
            .node_by_key(region.binding().content)
            .ok_or("content root removed")?;
        let mut stack = vec![Visit::Enter(content.id)];
        let mut commands = Vec::new();
        let mut nodes = Vec::new();
        let mut command_cost = 0usize;
        let mut budget = ActionBudget::default();
        let mut by_id = BTreeMap::new();
        while let Some(visit) = stack.pop() {
            let id = match visit {
                Visit::Leave(i) => {
                    commands.push(Command::Leave(i));
                    continue;
                }
                Visit::Enter(id) => id,
            };
            let node = scene
                .kernel
                .node(id)
                .ok_or("content node removed during capture")?;
            if (scene.hidden)(id)
                || scene.kernel.is_top_layer(id)
                || scene.kernel.host_block(id).is_some()
                || node.is_inline_run()
                || node.style.display == Display::None
                || node.props.str(PropId::SemanticTag) == Some("dialog")
            {
                continue;
            }
            let ordinal = *ordinals
                .get(&node.key)
                .ok_or("content node outside publication")?;
            if nodes.len() == exact_kernel::region::REGION_NODES {
                return Err("content mounted node limit".into());
            }
            let frame = publication.frames()[ordinal].frame;
            // The node's accent for all it captures (its box, its image's tint).
            let _accent = super::accent_scope(&node);
            let paint = BoxPaint::capture(&node, scene.kernel, painter.dark);
            let geometry = paint.geometry(paint_rect(frame, (0., 0.)));
            let axes = effective_overflow(&node);
            let clips = axes.0 != Overflow::Visible || axes.1 != Overflow::Visible;
            let scroll_offset = scroll
                .contains_key(&node.key)
                .then(|| scene.scroll.get(&id).copied().unwrap_or_default());
            let opacity = (scene.presented)(id).opacity.clamp(0., 1.);
            if !opacity.is_finite() {
                return Err("nonfinite content opacity".into());
            }
            let payload = if opacity <= 0. {
                Payload::Empty
            } else {
                match node.node_type {
                    NodeType::Text => {
                        let artifact = publication
                            .paint_artifact(node.key)
                            .ok_or("content text lacks final paint offer")?;
                        let native = artifact
                            .payload::<crate::content_region::NativeText>()
                            .ok_or("content text lacks native owner")?;
                        if native.paint_context().scale().to_bits() != painter.scale.to_bits() {
                            return Err("content native text raster context mismatch".into());
                        }
                        if node.paragraph_stamp().as_ref() != Some(artifact.request().stamp())
                            || !native.matches(artifact.request())
                        {
                            return Err("content paint/source revision mismatch".into());
                        }
                        let p = native
                            .paragraph()
                            .ok_or("intrinsic answer cannot paint final content")?;
                        let palette = native.palette(painter.dark).to_vec();
                        let inline = inline_frame::Captured::new(scene.kernel, &node, p, &palette);
                        // The accepted source's opacities, except where the
                        // engine presents another (an animation, a transition,
                        // a press look), which the live painter shows too.
                        let chains: Vec<inline_opacity::Chain> = native
                            .opacity()
                            .iter()
                            .map(|chain| {
                                chain
                                    .iter()
                                    .map(|&(id, kept)| {
                                        let shown = (scene.presented)(id).opacity;
                                        match scene.kernel.node(id) {
                                            Some(n) if n.style.opacity != shown => {
                                                (id, shown.clamp(0., 1.))
                                            }
                                            _ => (id, kept),
                                        }
                                    })
                                    .collect()
                            })
                            .collect();
                        let groups = inline_opacity::Groups::new(node.id, &chains);
                        let backgrounds = text_backgrounds(scene.kernel, &node, painter.dark, None);
                        let mut commands = Vec::new();
                        groups.visit(&mut |paint| match paint {
                            inline_opacity::Paint::Begin(index, alpha) => {
                                let backgrounds: Vec<_> = backgrounds
                                    .iter()
                                    .map(|b| {
                                        let b = b.as_ref()?;
                                        let mut layers = std::iter::once(b)
                                            .chain(b.outer.iter())
                                            .filter(|b| groups.owner(scene.kernel, b.id) == index);
                                        let mut b = layers.next()?.clone();
                                        b.outer = layers.cloned().collect();
                                        Some(b)
                                    })
                                    .collect();
                                commands.push(TextCommand::Begin(
                                    alpha,
                                    p.inline_backgrounds(
                                        &backgrounds,
                                        &scene.kernel.env_of(node.id),
                                    ),
                                ));
                            }
                            inline_opacity::Paint::Text(range) => commands.push(TextCommand::Ink(
                                painter.capture_text_ink(scene.kernel, p, &palette, None, range),
                            )),
                            inline_opacity::Paint::End(_, alpha) => {
                                commands.push(TextCommand::End(alpha))
                            }
                        });
                        Payload::Text(p.clone(), inline, commands)
                    }
                    NodeType::Image => scene.images.get(&id).map_or(Payload::Empty, |image| {
                        Payload::Image(
                            image.clone(),
                            node.style.object_fit,
                            node.style.object_position.clone(),
                            Box::new(scene.kernel.env_of(id)),
                            super::image_tint(&node, &(scene.presented)(id), painter.dark),
                            node.computed_row(StyleId::ImageRendering, |s| s.image_rendering),
                        )
                    }),
                    NodeType::Svg => {
                        let mut svg =
                            super::svg::resolve_svg(scene, &node, geometry.content, painter.dark);
                        painter.svg_note(&node, &svg);
                        exact_kernel::style::wide::Settle::settle(&mut svg);
                        Payload::Svg(Rc::new(svg))
                    }
                    _ => Payload::Empty,
                }
            };
            // Preserve the previous expanded-command budget, even though enter/
            // leave records are smaller. Counting uses the SAME paint emitter.
            let mut cost = 1usize; // hit, including opacity-zero nodes
            if opacity > 0. {
                paint.emit(&geometry, |_, _| cost += 1);
                cost += paint.gradients.len();
                cost += usize::from(!paint.backdrop.is_none());
                cost += paint.borders(&geometry).len()
                    + paint.shadow_fills(&geometry).len()
                    + paint.inset_shadow_fills(&geometry).len();
                cost += match &payload {
                    Payload::Empty => 0,
                    Payload::Text(_, _, commands) => commands
                        .iter()
                        .map(|command| match command {
                            TextCommand::Begin(alpha, fills) => {
                                fills.len() + usize::from(*alpha < 1.)
                            }
                            TextCommand::Ink(_) => 1,
                            TextCommand::End(alpha) => usize::from(*alpha < 1.),
                        })
                        .sum(),
                    Payload::Svg(s) => {
                        let mut n = 0;
                        s.walk(&mut |_| n += 1);
                        n
                    }
                    Payload::Image(image, fit, position, env, _, _) => usize::from(
                        object_fit(image.natural(), *fit, position, geometry.content, env)
                            .is_some(),
                    ),
                };
                cost += 2 * usize::from(opacity < 1.)
                    + 2 * usize::from(clips)
                    + 2 * usize::from(node.style.rare.clip_path.has_path())
                    + 2 * usize::from(scroll_offset.is_some());
            }
            command_cost = command_cost
                .checked_add(cost)
                .ok_or("content command cost overflow")?;
            if command_cost > COMMANDS {
                return Err("content flat paint command limit".into());
            }
            let i = nodes.len();
            // A node the kept picture did not reach (under a box that was
            // transparent then) has its actions captured now
            let kept_action = (kept.as_ref())
                .and_then(|p| Some(&p.nodes[*p.by_id.get(&id)?].action))
                .filter(|a| a.key == node.key);
            let action = match kept_action {
                Some(action) => {
                    budget.keep(action)?;
                    action.clone()
                }
                None => ActionNode::capture(&node, scene, actions, &mut budget)?,
            };
            by_id.insert(id, i);
            nodes.push(NodePaint {
                ordinal,
                key: node.key,
                id,
                pointer_hit: node
                    .computed_row(exact_kernel::StyleId::PointerEvents, |s| s.pointer_events)
                    != exact_kernel::PointerEvents::None,
                visible: super::paints(scene.kernel, id, None),
                scrollbar: node.style.scrollbar_width != exact_kernel::ScrollbarWidth::None,
                paint,
                payload,
                opacity,
                axes,
                // A clip a transition moves (LLP 1003.003 D7)
                css_clip: (scene.clips)(id).unwrap_or_else(|| node.style.rare.clip_path.clone()),
                scroll: scroll_offset,
                action,
            });
            commands.push(Command::Enter(i));
            stack.push(Visit::Leave(i));
            // An `svg`'s elements are its scene, not region nodes.
            if opacity > 0. && node.node_type != NodeType::Svg {
                stack.extend(node.children().into_iter().rev().map(Visit::Enter));
            }
        }
        Ok(Rc::new(Self {
            publication: publication.clone(),
            commands,
            nodes,
            scroll,
            dark: painter.dark,
            scale: painter.scale.to_bits(),
            incarnation: region.incarnation().clone(),
            owner: scene
                .kernel
                .node_by_key(region.binding().owner)
                .ok_or("content owner removed")?
                .id,
            action_identity: kept.map_or_else(|| Rc::new(()), |p| p.action_identity.clone()),
            motion: painter.region_motion,
            by_id,
        }))
    }
}
pub(super) struct Published {
    pub incarnation: Rc<()>,
    pub selection: Option<(Rc<RegionPublication>, exact_kernel::Frame)>,
}
impl Painter {
    pub(crate) fn retained_action_node(
        &self,
        region: &crate::content_region::ContentRegionState,
        id: ViewId,
    ) -> Option<(&Rc<()>, &ActionNode)> {
        let p = self
            .region_picture
            .as_ref()
            .filter(|p| p.belongs_to(region))?;
        Some((&p.action_identity, &p.nodes[*p.by_id.get(&id)?].action))
    }
    pub(crate) fn region_scroll_bounds(
        &self,
        region: &crate::content_region::ContentRegionState,
        key: NodeKey,
    ) -> Option<ScrollBounds> {
        self.region_picture
            .as_ref()
            .filter(|p| p.belongs_to(region))?
            .scroll
            .get(&key)
            .copied()
    }
    pub(crate) fn scroll_bounds(
        &self,
        kernel: &Kernel,
        region: Option<&crate::content_region::ContentRegionState>,
        node: &NodeRef<'_>,
        collection_max: Option<f32>,
        presented: &dyn Fn(ViewId) -> Presented,
        scaled_presented: &std::collections::BTreeSet<ViewId>,
    ) -> ScrollBounds {
        if let Some(region) = region {
            if let Some(bounds) = self.region_scroll_bounds(region, node.key) {
                return bounds;
            }
            if region.contains(kernel, node.id) {
                // No exact painted key: do not borrow a ready candidate's
                // geometry, including a recycled slot or a new scroll owner.
                return ScrollBounds {
                    axes: (Overflow::Hidden, Overflow::Hidden),
                    min: (0., 0.),
                    max: (0., 0.),
                };
            }
        }
        if let Some(mut bounds) = self.zoom_bounds(kernel, node) {
            // A claimed zoomable scroller's range, its zoomed content's and its insets past its reached port (D14)
            if let Some(c) = presented(node.id).scroll {
                let (dx, dy) = c.range_change();
                bounds.max = ((bounds.max.0 + dx).max(0.), (bounds.max.1 + dy).max(0.));
            }
            return bounds;
        }
        if node.node_type == NodeType::TextInput {
            if let Some(field) = self.field_text.get(&node.id) {
                return ScrollBounds {
                    axes: effective_overflow(node),
                    min: (0., 0.),
                    max: field.scroll_max,
                };
            }
        }
        ScrollBounds::capture_with(node, kernel, collection_max, presented, scaled_presented)
    }
    pub(super) fn validate_region_presentation(
        &self,
        scene: &Scene<'_>,
        region: &crate::content_region::ContentRegionState,
    ) -> Result<(), String> {
        // The first read-only trial supports shell placement and scroll offsets,
        // not animated affine transforms of the region/its containing blocks.
        let mut at = Some(
            scene
                .kernel
                .node_by_key(region.binding().owner)
                .ok_or("content owner removed")?,
        );
        while let Some(node) = at {
            if (scene.presented)(node.id).moves() {
                return Err("content-region trial refuses transformed containing blocks".into());
            }
            at = node.parent.and_then(|id| scene.kernel.node(id));
        }
        Ok(())
    }
    pub(crate) fn published_region(
        &self,
        region: &crate::content_region::ContentRegionState,
    ) -> Result<Option<(Rc<RegionPublication>, exact_kernel::Frame)>, String> {
        let frame = self
            .region_frame
            .as_ref()
            .filter(|f| Rc::ptr_eq(&f.incarnation, region.incarnation()))
            .ok_or("region has no successful native frame")?;
        Ok(frame.selection.clone())
    }
    /// Ordinary live-handler dispatch cannot enter a retained picture. Only
    /// the separate captured Press/Swiperight route may qualify those IDs.
    /// Failed frames keep the old boundary; scroll routing remains separate.
    pub(crate) fn region_blocks_action(&self, view: ViewId) -> bool {
        self.region_picture
            .as_ref()
            .is_some_and(|p| p.owner == view || p.by_id.contains_key(&view))
    }
}
fn finite_rect(rect: Rect4) -> bool {
    [
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        rect.0 + rect.2,
        rect.1 + rect.3,
    ]
    .into_iter()
    .all(f32::is_finite)
}
struct Resolved {
    geometry: BoxGeometry,
    scroll: Option<(f32, f32)>,
    live_hit: bool,
    transform: Transform,
}
pub(super) struct Replay<'a> {
    pub picture: &'a Picture,
    pub content: NodeKey,
    nodes: Vec<Resolved>,
}
impl<'a> Replay<'a> {
    pub(super) fn prepare(
        picture: &'a Picture,
        scene: &Scene<'_>,
        origin: exact_kernel::Frame,
        content: NodeKey,
        viewport: (f32, f32),
        scale: f32,
        actions: &RegionActions<'_>,
    ) -> Result<Self, String> {
        let frames = picture
            .publication
            .projected_frames(origin)
            .map_err(|e| format!("content projection: {e:?}"))?;
        // Ordinary Painter starts at page offset, then adds ancestor scrolls in
        // root-first order. Parent transforms were refused before this call.
        let mut ancestors = Vec::new();
        let mut at = scene
            .kernel
            .node_by_key(content)
            .ok_or("content root removed")?
            .parent;
        while let Some(id) = at {
            let n = scene.kernel.node(id).ok_or("content ancestor removed")?;
            ancestors.push(id);
            at = n.parent;
        }
        let mut offset = scene.page;
        for id in ancestors.into_iter().rev() {
            let n = scene.kernel.node(id).ok_or("content ancestor removed")?;
            let axes = effective_overflow(&n);
            if axes.0 != Overflow::Visible || axes.1 != Overflow::Visible {
                let scroll = scene.scroll.get(&id).copied().unwrap_or_default();
                offset = (offset.0 + scroll.0, offset.1 + scroll.1);
            }
        }
        let mut stack = Vec::new();
        let mut nodes = Vec::with_capacity(picture.nodes.len());
        let mut transform = Transform::identity();
        let mut moving = 0;
        let device_clip = (
            0.,
            0.,
            (viewport.0 * scale).round().max(1.),
            (viewport.1 * scale).round().max(1.),
        );
        for command in &picture.commands {
            match *command {
                Command::Enter(i) => {
                    let n = &picture.nodes[i];
                    let f = &frames[n.ordinal];
                    if f.node != n.key || i != nodes.len() {
                        return Err("content recipe identity mismatch".into());
                    }
                    let geometry = n
                        .paint
                        .geometry(paint_rect(f.frame, (offset.0.into(), offset.1.into())));
                    let rect = geometry.outer.rect;
                    let c = geometry.content;
                    let parent = transform;
                    if let Some(node) = scene.kernel.node_by_key(n.key) {
                        let p = (scene.presented)(node.id);
                        if p.moves() {
                            if ![&n.action.swipe, &n.action.swipe_left]
                                .iter()
                                .any(|s| matches!(s, ActionSlot::Bound(_)))
                            {
                                return Err("content replay refuses unbound motion".into());
                            }
                            moving += 1;
                            if moving > 1
                                || !n.action.swipe_matches(&node, scene.kernel)
                                || !(actions.motion)(n.key, &picture.action_identity)
                                || !p.translate.0.is_finite()
                                || !p.translate.1.is_finite()
                                || p.translate_percent != (0., 0.)
                                || p.scale != (1., 1.)
                                || p.rotate != 0.
                                || p.layout != Presented::IDENTITY.layout
                                || p.opacity != n.opacity
                            {
                                return Err(
                                    "content replay refuses changed swipe presentation".into()
                                );
                            }
                            // EXACT ordinary node composition, including f32
                            // center association. Never translate baked pixels.
                            let (x, y, w, h) =
                                paint_rect(f.frame, (offset.0.into(), offset.1.into()));
                            let (ox, oy) = node.style.transform_origin.resolve(w, h);
                            let (cx, cy) = (x + ox, y + oy);
                            let (tx, ty) = p.translate_at(w, h);
                            transform = parent.pre_concat(
                                Transform::from_translate(cx + tx, cy + ty)
                                    .pre_rotate(p.rotate)
                                    .pre_scale(p.scale.0, p.scale.1)
                                    .pre_translate(-cx, -cy),
                            );
                        }
                    }
                    let mut finite = [
                        transform.sx,
                        transform.ky,
                        transform.kx,
                        transform.sy,
                        transform.tx,
                        transform.ty,
                    ]
                    .into_iter()
                    .all(f32::is_finite)
                        && finite_rect(rect)
                        && finite_rect(c)
                        && n.paint
                            .padding
                            .into_iter()
                            .chain(n.paint.widths)
                            .all(f32::is_finite)
                        && n.paint.radii.iter().all(|d| d.is_finite());
                    n.paint.emit(&geometry, |shape, _| {
                        finite &= finite_rect(shape.rect)
                            && shape
                                .radii
                                .into_iter()
                                .all(|(x, y)| x.is_finite() && y.is_finite());
                    });
                    if let Payload::Image(image, fit, position, env, _, _) = &n.payload {
                        finite &= object_fit(image.natural(), *fit, position, c, env)
                            .is_none_or(finite_rect);
                    }
                    if !finite {
                        return Err("nonfinite content paint geometry".into());
                    }
                    if let Payload::Text(p, ..) = &n.payload {
                        let query_transform = Transform::from_scale(scale, scale)
                            .pre_concat(transform)
                            .pre_scale(1. / scale, 1. / scale);
                        if !p.prepared_ink_supports((c.0, c.1), scale, query_transform, device_clip)
                        {
                            return Err("content-region prepared ink query refused".into());
                        }
                    }
                    let live_hit = scene.kernel.node_by_key(n.key).is_some_and(|node| {
                        picture.publication.paint_artifact(n.key).is_none_or(|a| {
                            node.paragraph_stamp().as_ref() == Some(a.request().stamp())
                        })
                    });
                    let scroll = n.scroll.map(|old| {
                        let current = scene
                            .kernel
                            .node_by_key(n.key)
                            .map(|node| scene.scroll.get(&node.id).copied().unwrap_or_default())
                            .unwrap_or(old);
                        picture.scroll[&n.key].clamp(current)
                    });
                    if scroll.is_some_and(|s| !s.0.is_finite() || !s.1.is_finite()) {
                        return Err("nonfinite content scroll".into());
                    }
                    nodes.push(Resolved {
                        geometry,
                        scroll,
                        live_hit,
                        transform,
                    });
                    stack.push((offset, parent));
                    if n.opacity > 0. {
                        if let Some(s) = scroll {
                            offset = (offset.0 + s.0, offset.1 + s.1);
                        }
                    }
                }
                Command::Leave(_) => {
                    (offset, transform) = stack.pop().ok_or("content recipe scope mismatch")?;
                }
            }
        }
        if !stack.is_empty() {
            return Err("content recipe scope mismatch".into());
        }
        Ok(Self {
            picture,
            content,
            nodes,
        })
    }
    pub(super) fn paint(
        &self,
        painter: &mut Painter,
        walk: &mut Walk<'_, '_>,
        _parent: Transform,
        _offset: PaintOffset,
        outer_clip: Option<Rect4>,
    ) {
        let mut clip = outer_clip;
        let mut clips = Vec::new();
        let mut css_clips = Vec::new();
        let mut hit_starts = Vec::new();
        for command in &self.picture.commands {
            match *command {
                Command::Enter(i) => {
                    let n = &self.picture.nodes[i];
                    let r = &self.nodes[i];
                    let g = &r.geometry;
                    hit_starts.push(walk.boxes.len());
                    // Containing-block transforms were refused before prepare.
                    let parent = r.transform;
                    if r.live_hit {
                        let (x, y, ..) = g.outer.rect;
                        walk.boxes.push(PaintedBox {
                            baseline: None,
                            text_origin: matches!(n.payload, Payload::Text(..)).then_some((x, y)),
                            rounded_border: if walk.scrollbar_cover {
                                g.outer.rounded_outline()
                            } else {
                                None
                            },
                            shape_clips: Vec::new(),
                            pointer_hit: n.pointer_hit,
                            visible: n.visible,
                            projective: None,
                            affine: Some((parent, g.outer.rect)),
                            unpress: None,
                            hit: None,
                            id: n.id,
                            rect: bbox(parent, g.outer.rect),
                            clip,
                            scroll: r.scroll,
                            claim: None,
                        });
                    }
                    if n.opacity <= 0. {
                        continue;
                    }
                    if n.opacity < 1. {
                        painter.backend.push_opacity(n.opacity);
                    }
                    // @ref LLP 1043.000 §3 D7 — retain the same CSS outline
                    // through trunk's parent-first projection and replay.
                    if n.css_clip.has_path() {
                        let css = n.css_clip.resolved(g.outer.rect.2, g.outer.rect.3);
                        // A clip that draws no area clips the whole box (CSS Masking 1 §5)
                        css_clips.push(if css.draws_nothing() {
                            painter
                                .backend
                                .push_clip(&Shape::rect((0., 0., 0., 0.)), parent);
                            true
                        } else {
                            painter.backend.push_css_clip(
                                &css,
                                parent.pre_translate(g.outer.rect.0, g.outer.rect.1),
                            )
                        });
                    }
                    n.paint.paint(painter.backend.as_mut(), g, parent);
                    // The overflow clip holds a text's own lines, as the
                    // live walk clips them (CSS Overflow 3 §3), and the
                    // children; the leave pops it.
                    if let Some(shape) = field::overflow_clip(&g.outer, n.paint.widths, n.axes) {
                        painter.backend.push_clip(&shape, parent);
                        clips.push(clip);
                        let own = bbox(parent, shape.rect);
                        clip = Some(clip.map_or(own, |c| intersect(c, own)));
                    }
                    match &n.payload {
                        Payload::Empty => {}
                        Payload::Image(image, fit, position, env, tint, rendering) => {
                            if let Some(dst) =
                                object_fit(image.natural(), *fit, position, g.content, env)
                            {
                                let clips = [g.content_edge()];
                                let placed = image.placed(dst);
                                painter
                                    .backend
                                    .image(image, placed, &clips, parent, *tint, *rendering);
                            }
                        }
                        Payload::Svg(s) => {
                            painter.paint_svg(s, n.clips(), n.paint.content_shape(g), parent);
                        }
                        Payload::Text(p, inline, commands) => {
                            if r.live_hit {
                                walk.boxes.last_mut().unwrap().baseline =
                                    p.baseline_at((g.content.0, g.content.1));
                            }
                            walk.text.insert(n.key, p.clone());
                            for command in commands {
                                match command {
                                    TextCommand::Begin(alpha, fills) => {
                                        if *alpha < 1. {
                                            painter.backend.push_opacity(*alpha);
                                        }
                                        for paint in fills {
                                            super::inline::paint_inline(
                                                &mut *painter.backend,
                                                paint,
                                                (g.content.0, g.content.1),
                                                parent,
                                            );
                                        }
                                    }
                                    TextCommand::Ink(ink) => painter.paint_text_ink(
                                        p,
                                        ink,
                                        (g.content.0, g.content.1),
                                        parent,
                                        None,
                                        None,
                                    ),
                                    TextCommand::End(alpha) => {
                                        if *alpha < 1. {
                                            painter.backend.pop_opacity();
                                        }
                                    }
                                }
                            }
                            if let Some(inline) = inline {
                                let box_origin = (g.outer.rect.0, g.outer.rect.1);
                                let placed = inline.place(box_origin, g.inset, &[], parent);
                                painter.highlight_reader(&placed);
                                walk.inline.insert(n.id, placed);
                            }
                        }
                    }
                }
                Command::Leave(i) => {
                    let n = &self.picture.nodes[i];
                    let r = &self.nodes[i];
                    let (x, y, w, h) = r.geometry.outer.rect;
                    let start = hit_starts.pop().unwrap();
                    if let Some(shape) =
                        field::overflow_clip(&r.geometry.outer, n.paint.widths, n.axes)
                    {
                        shape::overflow_hits(
                            &mut walk.boxes[start + usize::from(r.live_hit)..],
                            &shape,
                            r.transform,
                            r.transform,
                        );
                    }
                    shape::clip_hits(
                        &mut walk.boxes[start..],
                        &n.css_clip.resolved(w, h),
                        r.transform.pre_translate(x, y),
                        r.transform.pre_translate(x, y),
                    );
                    if n.opacity <= 0. {
                        continue;
                    }
                    if n.clips() {
                        painter.backend.pop_clip();
                        clip = clips.pop().unwrap();
                    }
                    if let Some(bounds) = self.picture.scroll.get(&n.key).filter(|_| {
                        painter.scrollbars.enabled && r.live_hit && n.pointer_hit && n.scrollbar
                    }) {
                        painter.place_scrollbars(walk, start, n.key, *bounds, false);
                    }
                    if n.css_clip.has_path() && css_clips.pop().unwrap() {
                        painter.backend.pop_clip();
                    }
                    if n.opacity < 1. {
                        painter.backend.pop_opacity();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod hit_tests {
    use super::*;
    #[test]
    fn affine_hit_uses_the_transformed_rectangle() {
        exact_kernel::style::link_all();
        for degrees in [0.0, 45.0] {
            let ts = Transform::from_rotate_at(degrees, 50.0, 50.0);
            let rect = (0.0, 0.0, 100.0, 100.0);
            let mut b = PaintedBox {
                baseline: None,
                text_origin: None,
                rounded_border: None,
                shape_clips: Vec::new(),
                pointer_hit: true,
                visible: true,
                id: 1,
                rect: bbox(ts, rect),
                clip: None,
                scroll: None,
                claim: None,
                projective: None,
                affine: Some((ts, rect)),
                unpress: None,
                hit: None,
            };
            assert!(b.contains(50.0, 50.0));
            assert!(!b.contains(200.0, 200.0));
            assert_eq!(b.contains(b.rect.0 + 1.0, b.rect.1 + 1.0), degrees == 0.0);
            let css = exact_kernel::clip::ClipPath::parse("inset(25%)").unwrap();
            shape::clip_hits(
                std::slice::from_mut(&mut b),
                &css.resolved(100., 100.),
                ts,
                ts,
            );
            for (x, y, hit) in [(5., 5., false), (50., 50., true), (95., 95., false)] {
                let mut point = Point::from_xy(x, y);
                ts.map_point(&mut point);
                assert_eq!(b.contains(point.x, point.y), hit);
            }
        }
    }
}
