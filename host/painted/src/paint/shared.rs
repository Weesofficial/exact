//! Named live subtrees kept by the Android reader (LLP 1013.000).
use super::*;
use exact_kernel::motion::motion_node;
use exact_kernel::TextAlign;

/// The reader captures geometry before applying the frame that carries this state.
#[derive(Default)]
pub struct SharedState {
    pub(crate) frames: Vec<crate::host::flights::FlightFrame>,
    pub(crate) reduced: bool,
    pub(crate) alive: Vec<u64>,
    pub(crate) recorded: std::collections::HashSet<u64>,
    /// Destinations this paint found not rendering; the host retires them.
    pub(crate) unrendered: Vec<exact_kernel::NodeKey>,
    epoch: Option<u64>,
    /// Source dimensions survive teardown until the reader releases its borrowed raster.
    naturals: std::collections::HashMap<u64, (u32, u32)>,
}

impl SharedState {
    pub(crate) fn update<D: exact_runner::DataSource>(&mut self, host: &crate::Host<D>) {
        self.frames = host.flight_frames();
        self.reduced = host.runner().viewport().preferences.reduced_motion;
        self.epoch = Some(host.kernel().epoch());
    }
}

/// A named subtree's geometry, before its reader's scroll and motion transforms.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub struct SharedElement<'a> {
    pub(crate) key: u64,
    pub(crate) rect: Rect4,
    pub(crate) radius: f32,
    pub(crate) opacity: f32,
    pub(crate) transform: Transform,
    pub(crate) image: Option<&'a Arc<Bitmap>>,
    pub(crate) fit: u32,
    pub(crate) content: Rect4,
    pub(crate) crop: Option<Rect4>,
}

impl Painter {
    /// Kept rows do not visit their names again. Publish their current paint order
    /// with the lifecycle so flights retain stacking when those rows are reused.
    pub(super) fn order_shared(&mut self, scene: &Scene<'_>) {
        self.shared.alive.clear();
        if !scene.kernel.has_prop(PropId::SharedElement) {
            self.shared.recorded.clear();
            self.shared.naturals.clear();
            return;
        }
        let mut stack: Vec<_> = scene.roots.iter().copied().rev().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = scene.kernel.node(id) else {
                continue;
            };
            // A subtree that is not displayed records no definition, so its
            // names are not alive. A route's hiding is not asked here: it
            // changes between commits, and this order is kept for an epoch.
            if node.style.display == Display::None {
                continue;
            }
            if node
                .props
                .str(PropId::SharedElement)
                .is_some_and(|s| !s.is_empty())
            {
                self.shared.alive.push(motion_node(node.key));
            }
            let mut children = node.children();
            self.order_children(&mut children, &self.ranks);
            if let Some((_, lifted)) = self.lift.arrange.filter(|(owner, _)| *owner == node.key) {
                if let Some(at) = children
                    .iter()
                    .position(|id| scene.kernel.node(*id).is_some_and(|n| n.key == lifted))
                {
                    let lifted = children.remove(at);
                    children.push(lifted);
                }
            }
            stack.extend(children.into_iter().rev());
        }
        let alive: std::collections::HashSet<_> = self.shared.alive.iter().copied().collect();
        self.shared.recorded.retain(|key| alive.contains(key));
        self.shared.naturals.retain(|key, _| {
            alive.contains(key)
                || self
                    .shared
                    .frames
                    .iter()
                    .any(|f| motion_node(f.from) == *key)
        });
    }

    /// A flight whose destination stopped rendering ends: the reader would
    /// draw its kept definition over a page that no longer shows it. A hidden
    /// route is asked at every paint, as a crossing's end and a Back preview
    /// change it with no commit.
    pub(super) fn drop_unrendered_flights(&mut self, scene: &Scene<'_>) {
        let SharedState {
            frames,
            alive,
            unrendered,
            ..
        } = &mut self.shared;
        unrendered.clear();
        frames.retain(|f| {
            let rendered = alive.contains(&motion_node(f.to))
                && (scene.kernel.node_by_key(f.to)).is_some_and(|n| !(scene.hidden)(n.id));
            if !rendered {
                unrendered.push(f.to);
            }
            rendered
        });
    }

    pub(super) fn node_at(
        &mut self,
        walk: &mut Walk<'_, '_>,
        id: ViewId,
        ts: Transform,
        offset: PaintOffset,
        clip: Option<Rect4>,
    ) {
        // A subtree painted out of its ancestors (a stage's route, a split's
        // pane) keeps the scheme they give it.
        let previous = self.dark;
        self.dark =
            super::scheme_of(walk.scene.kernel, walk.scene.presented, id).unwrap_or(previous);
        self.node_at_in_scheme(walk, id, ts, offset, clip);
        self.dark = previous;
    }

    pub(super) fn node_at_in_scheme(
        &mut self,
        walk: &mut Walk<'_, '_>,
        id: ViewId,
        ts: Transform,
        offset: PaintOffset,
        clip: Option<Rect4>,
    ) {
        let previous = self.dark;
        if let Some(dark) = (walk.scene.presented)(id).dark {
            self.dark = dark;
        }
        let hit_space = walk.hit_space;
        self.without_grid(grid::changes_axes(ts), |painter| {
            let offset = if painter.flatten == Some(id) {
                offset
            } else {
                sticky(walk.scene, id, offset, painter.grid(), &walk.scroll_grids)
            };
            painter.record_sticky(walk, id, ts, |painter, walk| {
                painter.node_at_inner(walk, id, ts, offset, clip);
            });
        });
        walk.hit_space = hit_space;
        self.dark = previous;
    }

    fn node_at_inner(
        &mut self,
        walk: &mut Walk<'_, '_>,
        id: ViewId,
        ts: Transform,
        offset: PaintOffset,
        clip: Option<Rect4>,
    ) {
        if self.lift(walk, id, offset) {
            return;
        }
        let name = (walk.scene.kernel.node(id))
            .filter(|n| (n.props.str(PropId::SharedElement)).is_some_and(|s| !s.is_empty()));
        let named = self.backend.name() == "canvas"
            && self.shared.epoch.is_some()
            && walk.dialog.is_none()
            && name
                .as_ref()
                .is_some_and(|n| n.style.display != Display::None && !(walk.scene.hidden)(id));
        // A kept drawing keeps a shared element apart, so a crossing that
        // flies it from a removed route leaves it out (LLP 1013.004 D4).
        if let Some((parent, key)) = self.recording().zip(name.as_ref().map(|n| n.key)) {
            let drawing =
                self.record_layer(|painter| painter.node_content(walk, id, ts, offset, clip));
            parent.named(key, Rc::new(drawing));
            return;
        }
        if !named {
            self.node_content(walk, id, ts, offset, clip);
            return;
        }
        let node = name.expect("named live node");
        let shown = (walk.scene.presented)(id);
        let rect = self.node_rect(&node, offset, &shown);
        let paint = BoxPaint::capture(&node, walk.scene.kernel, shown.dark.unwrap_or(self.dark));
        let geometry = paint.geometry(rect);
        let transform = if shown.lowered
            & (crate::host::lower::LOWER_TRANSFORM | crate::host::lower::LOWER_DRAG_TRANSFORM)
            == 0
        {
            ts.pre_concat(
                shown.transform(rect, node.style.transform_origin.resolve(rect.2, rect.3)),
            )
        } else {
            ts.pre_translate(shown.layout[0], shown.layout[1])
        };
        // `visibility: hidden` paints no pixels of this node, so a flight must
        // not draw its raster either; visible descendants stay live content.
        let painted = paints(walk.scene.kernel, id, walk.reveal);
        let bitmap = (painted && node.node_type == NodeType::Image)
            .then(|| walk.scene.images.get(&id))
            .flatten();
        let natural = bitmap.map(|image| image.natural()).or_else(|| {
            let source = self.shared.frames.iter().find(|f| f.to == node.key)?.from;
            self.shared.naturals.get(&motion_node(source)).copied()
        });
        if let Some(natural) = natural {
            self.shared.naturals.insert(motion_node(node.key), natural);
        }
        let crop = natural.and_then(|natural| {
            object_fit(
                natural,
                node.style.object_fit,
                &node.style.object_position,
                geometry.content,
                &walk.scene.kernel.env_of(node.id),
            )
        });
        let image = bitmap.filter(|_| crop.is_some());
        // Symbols, animated pictures and decorated images keep their live drawing.
        // A plain raster can independently interpolate its fitted image rectangle.
        // The reader draws that rectangle upright, so an image rotated, skewed or
        // scaled by a negative factor (by its own transform or an ancestor's)
        // keeps its live drawing, which carries the transform; the raster would
        // fly upright in the bounding box and turn at landing. A transform the
        // reader plays (a lowered one) is absent from `ts`, so this node's and
        // its ancestors' presented rotation and scale count too. An image still
        // loading has no live drawing, so it takes the raster whatever its
        // transform: the reader draws the leaver's image there until this
        // one's arrives (LLP 1013.000 D4 item 4).
        let turned_by_reader = |id| {
            let p = (walk.scene.presented)(id);
            p.lowered
                & (crate::host::lower::LOWER_TRANSFORM | crate::host::lower::LOWER_DRAG_TRANSFORM)
                != 0
                && (p.rotate != 0.0 || p.scale.0 * p.press <= 0.0 || p.scale.1 * p.press <= 0.0)
        };
        let upright = transform.kx == 0.0
            && transform.ky == 0.0
            && transform.sx > 0.0
            && transform.sy > 0.0
            && !std::iter::successors(Some(id), |&id| {
                walk.scene.kernel.node(id).and_then(|n| n.parent)
            })
            .any(turned_by_reader);
        let plain_image = (upright || image.is_none())
            && painted
            && node.node_type == NodeType::Image
            && !node
                .props
                .str(PropId::ImageSource)
                .is_some_and(|s| s.starts_with("symbol:"))
            && image_tint(&node, &shown, shown.dark.unwrap_or(self.dark)).is_none()
            && image.is_none_or(|i| i.animation_file().is_none())
            && node.style.filter.is_none()
            && node.computed_row(StyleId::ImageRendering, |s| s.image_rendering)
                == exact_kernel::ImageRendering::Auto
            && node.style.rare.mask_image.gradient().is_none()
            && !node.style.rare.clip_path.has_path()
            && paint.background[3] == 0
            && paint.gradients.is_empty()
            && paint.widths.iter().all(|w| *w == 0.0)
            && paint.shadows.is_empty();
        let radius = geometry
            .outer
            .radii
            .iter()
            .flat_map(|&(x, y)| [x, y])
            .fold(0.0, f32::max);
        // A background that reaches under the bars flies with them, as a
        // Compose screen drawn edge to edge does.
        let (x, y, w, h) = shown.surface(rect);
        let paints = paint.background[3] != 0 || !paint.gradients.is_empty();
        let [top, right, bottom, left] = match paints {
            true => self.bleed(walk.scene.kernel, id, &geometry.outer, ts),
            false => [0.0; 4],
        };
        let opened = self.backend.shared_begin(&SharedElement {
            key: motion_node(node.key),
            rect: (x - left, y - top, w + left + right, h + top + bottom),
            radius,
            opacity: shown.opacity,
            transform,
            image,
            // 6: a label, which a route flight scales by its lines' width.
            fit: if !plain_image {
                if node.node_type == NodeType::Text {
                    6
                } else {
                    0
                }
            } else {
                match node.style.object_fit {
                    ObjectFit::Fill => 1,
                    ObjectFit::Contain => 2,
                    ObjectFit::Cover => 3,
                    ObjectFit::None => 4,
                    ObjectFit::ScaleDown => 5,
                }
            },
            content: geometry.content,
            crop,
        });
        self.node_content(walk, id, ts, offset, clip);
        if let Some(lines) = walk.text.get(&node.key).filter(|_| opened) {
            let (x, y, w, h) = geometry.content;
            let width = lines.width.min(w);
            let computed = node.computed_style(StyleMask::INHERITED);
            let dx = match computed.text_align.physical(computed.direction) {
                TextAlign::Left | TextAlign::Start | TextAlign::Justify => 0.0,
                TextAlign::Right | TextAlign::End => w - width,
                TextAlign::Center => (w - width) / 2.0,
            };
            self.backend.shared_text((x + dx, y, width, h), transform);
        }
        if opened {
            self.backend.shared_end();
            self.shared.recorded.insert(motion_node(node.key));
        }
    }

    pub(super) fn flight_geometry(&self, node: &NodeRef<'_>, geometry: &mut BoxGeometry) {
        if self.shared.frames.iter().any(|f| f.to == node.key) && !self.shared.reduced {
            geometry.outer.radii = [(0.0, 0.0); 4];
        }
    }
}
