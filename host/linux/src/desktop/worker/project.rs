//! Turn one staged scene into the controls and the ground a presenter shows.
use super::*;

fn material(palette: paint::Palette, meta: &exact_core_engine::TerminalNodeMeta) -> Option<u32> {
    let base = match meta.background_material.as_deref()? {
        "glass" if palette.dark => 0x202024aa,
        "glass" => 0xe9e9eeaa,
        "glass-clear" => 0xffffff60,
        _ => return None,
    };
    Some(meta.glass_tint.map_or(base, |pair| palette.pick(pair)))
}

impl Inner {
    fn read(
        host: &Surface<'_>,
        node: exact_scene::Node,
        background: Option<exact_scene::Paint>,
    ) -> Option<Box<Self>> {
        let clip = host
            .view
            .snapshot
            .row::<exact_scene::ClipRect>(node.node)
            .map(|(c, _)| {
                [
                    c.y,
                    node.width - c.x - c.width,
                    node.height - c.y - c.height,
                    c.x,
                ]
                .map(|edge| edge.round() as i32)
            });
        let field = |p: exact_scene::Paint| {
            let edges = [p.top, p.right, p.bottom, p.left];
            let padding = host.engine.terminal_padding(node.node)?;
            Some(std::array::from_fn(|i| edges[i] + padding[i]))
        };
        let text = match Kind::of(node.kind) {
            Some(Kind::Field) => background.and_then(field),
            _ => host.view.companion.insets.get(&node.node).copied(),
        };
        (clip.is_some() || text.is_some()).then(|| {
            Box::new(Self {
                clip,
                text: text.unwrap_or_default(),
            })
        })
    }
}

#[cfg_attr(test, derive(Default))]
pub(super) struct Pictures<'a> {
    pub palette: paint::Palette,
    /// The presenter composes every box itself, so none is painted into the ground.
    pub whole: bool,
    #[cfg(feature = "commands")]
    pub panes: &'a [String],
    #[cfg(feature = "reader-trial")]
    pub documents: Option<&'a reader::Documents>,
    #[cfg(feature = "showcase")]
    pub registry: Option<&'a dyn regions::Registry>,
    pub drawings: HashMap<u32, vector::Graphic>,
    pub photos: HashMap<u32, raster::Photo>,
    pub images: &'a [exact_core_engine::ImageNodeRow],
}

pub(super) fn reserve_list(controls: &mut Vec<Control>, mounted: usize) {
    let slots = (1 + 2 * mounted.min(63)).next_power_of_two();
    controls.reserve(slots.saturating_sub(controls.len()));
}

pub(super) fn project<const MOTION: bool>(
    fills: &mut Vec<paint::Quad>,
    host: &Surface<'_>,
    ground: Option<crate::Frame>,
    visits: &Visits,
    routed: bool,
    parts: &HashMap<u32, exact_core_engine::ReorderPart>,
    Pictures {
        palette,
        whole,
        #[cfg(feature = "commands")]
        panes,
        #[cfg(feature = "reader-trial")]
        documents,
        #[cfg(feature = "showcase")]
        registry,
        mut drawings,
        mut photos,
        images,
    }: Pictures<'_>,
    #[cfg(feature = "world-trial")] receipt: &mut Receipt,
) -> Result<(crate::Painted, Vec<Control>, Option<Modal>), String> {
    let active = visits.active;
    let scene = host.view.snapshot;
    let companion = host.view.companion;
    #[cfg(all(feature = "commands", feature = "origin"))]
    let addresses = std::cell::OnceCell::new();
    for meta in companion.nodes.values() {
        if let Some(data) = &meta.dataset {
            api::check_dataset_for::<MOTION>(data, meta.has_gesture)?;
        }
    }
    let symbol_ink = images
        .iter()
        .filter(|row| row.kind == 2)
        .filter_map(|row| Some((row.node, row.tint?)))
        .collect::<HashMap<_, _>>();
    let top = companion.open_modals.last().and_then(|id| {
        companion.nodes.iter().find_map(|(&node, m)| {
            (m.id.as_ref() == Some(id) || m.test_id.as_ref() == Some(id)).then_some(node)
        })
    });
    let mut dialog = None;
    let mut in_dialog = false;
    let mut controls = Vec::new();
    let mut delegated = std::collections::HashSet::new();
    let mut groups = HashMap::new();
    let mut unsupported = None;
    #[cfg(feature = "world-trial")]
    {
        receipt.canvas = None;
    }
    let over_world = ground.is_some();
    let mut canvas = ground.as_ref().map(crate::Frame::bounds);
    // A compiled list draws its rows' captions itself.
    let mut compiled = false;
    let mut native = |node: u32, kind: Kind, mut rect: crate::Rect, palette: paint::Palette| {
        if kind == Kind::Canvas && canvas == Some(rect) {
            #[cfg(feature = "world-trial")]
            if top.is_none() && !host.inert(node) {
                let generation = scene.item(node).unwrap().node.generation;
                receipt.canvas = Some((
                    Target {
                        visit: active,
                        node,
                        generation,
                    },
                    host.view.size,
                ));
            }
            canvas = None;
            return true;
        }
        if delegated.contains(&node) || matches!(kind, Kind::SvgPart | Kind::Head) {
            return true;
        }
        let item = scene.item(node).unwrap();
        let flags = item.node.flags;
        // The sparse display omits ordinary boxes. Their children remain visible.
        let mut meta = companion
            .node(node)
            .cloned()
            .unwrap_or_else(exact_core_engine::TerminalNodeMeta::plain);
        if matches!(kind, Kind::Button | Kind::Pressable) {
            meta.retain_focus = companion.retains_focus(scene, node);
        }
        let mut name = scene.name(node).unwrap_or_default();
        let role = if meta.href.is_some() {
            Role::Link
        } else {
            scene.role(node).unwrap_or(Role::None)
        };
        let authored = scene
            .row::<Authored>(node)
            .map(|(r, _)| *r)
            .unwrap_or_default();
        if meta.semantic_tag.as_deref() == Some("dialog") {
            in_dialog = true;
            if top == Some(node) {
                dialog = Some(Modal {
                    material: material(palette, &meta),
                    radius: scene
                        .row::<exact_scene::Paint>(node)
                        .map_or(0., |(p, _)| p.top_left_x),
                    rect,
                    title: name,
                    alert: role == Role::Alertdialog,
                });
            }
            return false;
        }
        if in_dialog && dialog.is_none() {
            return true;
        }
        let target = Target {
            // Covering a page suspends its input. Replacing the widgets
            // would also discard drafts and the GTK scroll adjustments.
            visit: if in_dialog { active } else { visits.page },
            node,
            generation: item.node.generation,
        };
        let icon = |n| {
            companion
                .nodes
                .get(&n)?
                .image_source
                .as_deref()
                .and_then(api::symbol)
        };
        let mut symbol = icon(node);
        let mut photo = photos.remove(&node);
        let mut graphic = drawings.remove(&node);
        let mut group = false;
        let mut passive = false;
        let mut port = None;
        let mut ancestor = scene.parent(node);
        let root = companion.menu_root(node);
        let mut moving = meta.has_gesture || meta.height_owner || root;
        let mut in_port = false;
        let mut top = item.node.y;
        let mut sticky = None;
        while let Some(id) = ancestor {
            if companion.menu_root(id) {
                moving = true;
                break;
            }
            moving |= companion
                .nodes
                .get(&id)
                .is_some_and(|m| m.has_gesture || m.height_owner);
            if scene
                .item(id)
                .is_some_and(|a| a.node.flags & flag::SCROLLS != 0)
            {
                in_port = true;
                if meta.sticky {
                    if let Some(&(owner, _, _)) = groups.get(&id) {
                        let parent = scene.parent(node).and_then(|p| scene.item(p)).unwrap();
                        let travel = (parent.node.height - item.node.y - item.node.height).max(0.);
                        sticky = Some(scroll::Sticky { owner, top, travel });
                    }
                }
                break;
            }
            if let Some(a) = scene.item(id) {
                let parent_kind = Kind::of(a.node.kind);
                moving |= parent_kind == Some(Kind::Pressable)
                    || (cfg!(feature = "canvas-trial") && parent_kind == Some(Kind::Canvas));
                top += a.node.y;
            }
            ancestor = scene.parent(id);
        }
        let raised = scene
            .row::<exact_scene::PaintOrder>(node)
            .is_some_and(|(r, _)| r.rank > 1);
        let background = palette.box_paint(scene, node).filter(|p| {
            whole
                || in_port
                || (cfg!(feature = "canvas-trial") && kind == Kind::Canvas)
                || material(palette, &meta).is_some()
                || moving
                || (over_world
                    && (p.background_light & 255 != 0 || p.top + p.bottom + p.left + p.right > 0.))
                || matches!(kind, Kind::Pressable | Kind::Button)
                || (raised && p.background_light & 255 == 255 && meta.opacity == 1.)
        });
        let inner = whole
            .then(|| Inner::read(host, item.node, background))
            .flatten();
        #[cfg(feature = "showcase")]
        let region = registry
            .filter(|_| {
                matches!(
                    meta.semantic_tag.as_deref(),
                    Some("remote-surface" | "widget-surface")
                )
            })
            .and_then(|registry| regions::resolve(registry, host.engine, node));
        #[cfg(feature = "showcase")]
        let bound = region.is_some();
        #[cfg(not(feature = "showcase"))]
        let bound = false;
        #[cfg(feature = "transfers")]
        let transfer = drag::Site::read(host.engine, node, kind);
        #[cfg(feature = "transfers")]
        let bound = bound || transfer.is_some();
        #[cfg(feature = "commands")]
        let bound = bound
            || meta
                .test_id
                .as_ref()
                .is_some_and(|name| panes.contains(name));
        let mut runs = Vec::new();
        let mut caption = || {
            let mut shown = item.children.iter().filter(|&&id| !scene.display_none(id));
            if let Some(&child) = shown.next() {
                let mut text = String::new();
                runs = text::runs(scene, companion, palette, child, &mut text);
                if shown.next().is_none() && !runs.is_empty() {
                    return text;
                }
            }
            paint::label(scene, node)
        };
        #[cfg(feature = "commands")]
        let mut picker = None;
        let title = match kind {
            #[cfg(feature="commands")]
            Kind::Date | Kind::Time | Kind::File => {
                let Some(field) = host.engine.picker(node) else {
                    unsupported = Some(kind);
                    return false;
                };
                let title = field.value.clone();
                picker = Some(std::sync::Arc::new(field));
                title
            }
            #[cfg(feature = "providers")]
            Kind::NativeView => String::new(),
            Kind::Text => {
                let mut text = String::new();
                runs = text::runs(scene, companion, palette, node, &mut text);
                if scene.row::<exact_scene::Label>(node).is_none() {
                    name = scene
                        .row::<Text>(node)
                        .map(|(_, raw)| raw.clone())
                        .unwrap_or_else(|| text.clone());
                }
                text
            }
            Kind::Svg if graphic.is_some() => String::new(),
            Kind::Button => {
                if let Some(id) = paint::button_symbol(scene,companion,node) {
                    symbol=icon(id);
                    graphic=drawings.remove(&id);
                } else if let [child]=item.children.as_slice() {
                    symbol=icon(*child);
                    graphic=drawings.remove(child);
                    photo=photos.remove(child);
                }
                caption()
            }
            #[cfg(feature="commands")]
            Kind::Checkbox|Kind::Switch|Kind::Range=>String::new(),
            #[cfg(feature="commands")]
            Kind::Select => {
                delegated.extend(item.children.iter().copied());
                String::new()
            }
            Kind::Pressable
                // Empty strings can leave a text node without a Text row.
                if (!whole || compiled) && paint::single_caption(scene,node) =>
            {
                delegated.extend(item.children.iter().copied());
                let title = caption();
                if name.is_empty() {
                    name = title.clone();
                }
                title
            }
            Kind::Pressable if (whole && !compiled) || item.children.len() != 1 || item.children.first().is_some_and(|&id|scene.item(id).is_some_and(|item|Kind::of(item.node.kind)==Some(Kind::Box))) => {
                group = true;
                if name.is_empty() {
                    name = paint::label(scene, node);
                }
                String::new()
            }
            Kind::Pressable => {
                let child = &item.children[0];
                symbol = icon(*child);
                photo = photos.remove(child);
                graphic = drawings.remove(child);
                delegated.insert(*child);
                if let Some((_, title)) = scene.row::<Text>(*child) {
                    title.clone()
                } else if symbol.is_some() || graphic.is_some() || photo.is_some() {
                    String::new()
                } else {
                    unsupported = Some(kind);
                    return false;
                }
            }
            #[cfg(feature = "canvas-trial")]
            Kind::Canvas if photo.is_some() => {
                group = true;
                String::new()
            }
            Kind::Scroll => {
                let extent = scene
                    .row::<exact_scene::ScrollExtent>(node)
                    .map(|(e, _)| (e.width.round() as i32, e.height.round() as i32))
                    .unwrap_or_default();
                let list = host.engine.list_rows(node);
                let program = visits.rows.project(
                    host.engine.plan(),
                    |name| host.engine.slot_by_name(name),
                    list,
                    extent.1,
                );
                compiled |= program.is_some();
                port = Some(Port {
                    extent,
                    hide_bars: flags & flag::SCROLLBARHIDDEN != 0,
                    quiet: host.engine.scroll_quiet_interval(node),
                    joins_press: host.joins_press,
                    program,
                    rows: list.and_then(|_| {
                        reserve_list(&mut controls, item.children.len());
                        scroll::mounted_rows(scene, &item.children)
                    }),
                    snap: scroll::stops(scene, companion, node),
                });
                group = true;
                String::new()
            }
            #[cfg(feature = "reader-trial")]
            Kind::WebView => String::new(),
            Kind::Progress => String::new(),
            Kind::Field => paint::field_value(scene, companion, host.view.typed, node).to_owned(),
            _ if symbol.is_some() || photo.is_some() || graphic.is_some() => String::new(),
            Kind::Box if flags & (flag::SCROLLS | flag::EDITABLE | flag::PRESSABLE) == 0 => {
                passive = background.is_none()
                    && material(palette, &meta).is_none()
                    && sticky.is_none()
                    && !parts.contains_key(&node)
                    && !meta.height_drag
                    && !meta.has_gesture
                    && !meta.has_hover
                    && !bound
                    && meta.id.is_none()
                    && meta.live.is_none()
                    && inner.is_none()
                    && (!whole || meta.opacity == 1.);
                // The root holds a page that has to scroll as a whole.
                let holds = whole && scene.parent(node).is_none();
                if passive && !holds && native::structure(role).is_none() {
                    return false;
                }
                group = true;
                String::new()
            }
            _ => {
                unsupported = Some(kind);
                return false;
            }
        };
        if rect.is_empty() {
            return true;
        }
        let mut ancestor = scene.parent(node).filter(|_| !root);
        let mut parent = None;
        let mut hidden = authored.state & state::HIDDEN != 0;
        if let Some(icon) = &graphic {
            if name.is_empty() {
                name = icon.label().to_owned();
            }
            hidden |= !matches!(kind, Kind::Pressable | Kind::Button) && name.is_empty();
        }
        if photo.is_some()
            && !(cfg!(feature = "canvas-trial") && group)
            && !matches!(kind, Kind::Pressable | Kind::Button)
        {
            hidden |= name.is_empty();
        }
        let mut offset = dialog.as_ref().filter(|_| !root).map(|d| d.rect);
        while let Some(id) = ancestor {
            if let Some(&(owner, origin, concealed)) = groups.get(&id) {
                hidden |= concealed;
                parent = Some(owner);
                offset = Some(origin);
                break;
            }
            hidden |= scene
                .row::<Authored>(id)
                .is_some_and(|(row, _)| row.state & state::HIDDEN != 0);
            ancestor = scene.parent(id);
        }
        if group {
            groups.insert(node, (target, rect, hidden));
            // Shift the port while keeping children relative to its original origin.
            if let Some((_, amount)) = host.nav.expand.iter().find(|(id, _)| *id == node) {
                rect.y -= amount;
                rect.h += amount;
            }
        }
        if let Some(origin) = offset {
            rect.x -= origin.x;
            rect.y -= origin.y;
        }
        let style_node = if matches!(kind, Kind::Button | Kind::Pressable) {
            let mut shown = item.children.iter().filter(|&&id| !scene.display_none(id));
            shown.next().copied().unwrap_or(node)
        } else {
            node
        };
        let font = scene
            .row::<exact_scene::Font>(style_node)
            .map(|(r, _)| r.size);
        let style_palette = palette.enter(companion, style_node);
        let ink = symbol_ink
            .get(&style_node)
            .map(|pair| style_palette.pick(*pair))
            .or_else(|| style_palette.text_ink(scene, style_node))
            .or_else(|| palette.text_ink(scene, node));
        let style = scene
            .row::<exact_scene::TextStyle>(style_node)
            .map(|(r, _)| *r);
        let multiline =
            flags & flag::FIELDMULTILINE != 0 || meta.semantic_tag.as_deref() == Some("textarea");
        let menu = layers::Command::read(host, node);
        let resolved = root || meta.popover.is_none() || menu.is_some();
        // A draggable link can lift even without a router.
        #[cfg(feature = "transfers")]
        let routed = routed || transfer.as_ref().is_some_and(|s| s.source.is_some());
        #[cfg(all(feature = "commands", feature = "origin"))]
        let link = host
            .collection_modal
            .and_then(|_| origin::links::Link::read(&meta, scene.header.revision));
        #[cfg(all(feature = "commands", feature = "origin"))]
        let resolved = resolved
            && link
                .as_ref()
                .is_none_or(|l| l.enabled(host.engine.plan(), &addresses));
        #[cfg(all(feature = "commands", feature = "origin"))]
        let routed = routed || link.is_some();
        controls.push(Control {
            palette,
            #[cfg(all(feature = "providers", not(exact_native)))]
            child: None,
            #[cfg(all(feature = "providers", exact_native))]
            child: scene
                .row::<exact_scene::NativeViewData>(node)
                .map(|(_, data)| data.clone()),
            handle: if meta.height_drag {
                height::resolve(host, node)
            } else {
                None
            },
            menu,
            #[cfg(all(feature = "commands", feature = "origin"))]
            link,
            #[cfg(feature = "commands")]
            picker,
            #[cfg(feature = "commands")]
            form: matches!(kind, Kind::Checkbox | Kind::Switch | Kind::Range)
                .then(|| host.engine.form_state(node))
                .flatten()
                .map(Box::new),
            #[cfg(feature = "commands")]
            choices: exact_core_engine::forms::Choices::read(scene, node).map(std::sync::Arc::new),
            #[cfg(feature = "transfers")]
            transfer,
            #[cfg(feature = "reader-trial")]
            document: documents
                .filter(|_| kind == Kind::WebView)
                .and_then(|d| d.packet(host, active, node, rect.w)),
            #[cfg(feature = "showcase")]
            region,
            port,
            sticky,
            material: material(palette, &meta),
            background,
            inner,
            span: item.node.width,
            target,
            kind,
            rect,
            title,
            runs,
            name,
            parent,
            role,
            symbol,
            graphic,
            photo,
            hidden,
            multiline,
            state: authored.state,
            value: authored.value,
            enabled: resolved
                && !host.inert(node)
                && flags & flag::DISABLED == 0
                && (routed || meta.href.as_deref().is_none_or(api::web_link) || meta.has_press),
            group,
            passive,
            modal: in_dialog,
            font,
            ink,
            style,
            meta,
        });
        true
    };
    let mut scratch = HashMap::new();
    // While the engine projects positions, the entire plan is passive views
    // with style bindings only (LLP 1190 C9.2). No GTK controls can occur.
    let positions = host.engine.presentation_offsets();
    let rows = positions.map_or(&[][..], |(_, rows)| rows);
    let effects = paint::Effects::rows(rows, &mut scratch);
    let batch = rows.len() <= MAX_MOVING && ground.is_none();
    let mut staged = paint::paint_with::<true>(
        &host.view,
        host.sampling,
        host.nav,
        palette,
        Some(ground.unwrap_or_else(|| host.ground(palette))),
        Vec::new(),
        &mut paint::Scoped {
            composes: whole && positions.is_none(),
            delegate: |id, kind, rect, palette| {
                positions.is_none() && native(id, kind, rect, palette)
            },
        },
        batch.then_some(&mut *fills),
        &|id| effects.get(id),
        None,
        Default::default(),
    );
    if !fills.is_empty() {
        limit_fills(&mut staged.frame, fills);
    }
    if canvas.is_some() {
        return Err("world requires one full-window canvas".into());
    }
    if let Some(kind) = unsupported {
        return Err(format!("Linux cannot present {kind:?}"));
    }
    if top.is_some() && dialog.is_none() {
        return Err("missing active dialog".into());
    }
    // Alert actions must stay legible even if the authored button row is narrower
    // than its labels at the user's text size. Give each action a full row.
    if let Some(modal) = dialog.as_mut().filter(|d| d.alert) {
        let width = (host.view.size.0 as i32 - 56).clamp(160, 360);
        let mut y = 0;
        for c in controls
            .iter_mut()
            .filter(|c| c.modal && c.parent.is_none())
        {
            c.rect = Rect {
                x: 0,
                y,
                w: width,
                h: c.rect.h.max(36),
            };
            y += c.rect.h + 6;
        }
        modal.rect.w = width;
        modal.rect.h = (y - 6).max(0);
    }
    Ok((staged, controls, dialog))
}
