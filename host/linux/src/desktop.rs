//! GTK owns native editing and the display clock. The worker owns the session.
#[cfg(feature = "account")]
pub mod account;
mod details;
mod disclosure;
#[cfg(feature = "documents")]
mod documents;
#[cfg(any(feature = "script", all(feature = "providers", feature = "origin")))]
mod script;
#[cfg(feature = "documents")]
pub use documents::run as run_documents;
#[cfg(feature = "script")]
pub use script::run as run_script;
#[cfg(feature = "activities")]
pub mod activity;
mod announce;
mod appearance;
mod backend;
#[cfg(feature = "camera")]
pub mod camera;
#[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
#[path = "../trials/gtk/canvas.rs"]
pub mod canvas;
#[cfg(feature = "clipboard-read")]
mod clipboard_read;
#[cfg(feature = "commands")]
mod commands;
#[cfg(feature = "commands")]
mod contacts;
#[cfg(all(feature = "commands", any(feature = "local", feature = "reads")))]
pub mod data;
#[cfg(feature = "wayland-desktop")]
mod direct;
#[cfg(feature = "transfers")]
mod drag;
#[cfg(feature = "providers")]
pub mod editor;
#[cfg(feature = "facts")]
mod facts;
mod folders;
mod fonts;
#[cfg(feature = "commands")]
mod forms;
#[cfg(feature = "notifications")]
mod reminders;
#[cfg(feature = "facts")]
pub use facts::run_facts;
#[cfg(all(test, feature = "origin"))]
mod close_tests;
mod gesture;
mod ground;
mod groups;
mod heif;
mod recovery;
#[cfg(feature = "reads")]
pub(crate) use heif::decoded_size as heif_size;
mod height;
mod hint;
mod inline;
mod keydown;
pub(crate) mod language;
mod layers;
#[cfg(feature = "commands")]
mod markdown;
mod motion;
mod native;
#[cfg(feature = "commands")]
mod pads;
mod photo;
mod raster;
#[cfg(feature = "reader")]
pub mod reader;
#[cfg(feature = "showcase")]
pub mod regions;
mod reorder;
mod screen;
mod scroll;
mod text;
#[cfg(feature = "tray")]
mod tray;
#[cfg(feature = "orientation")]
mod turn;
/// The build gives an app that reads the orientation to no presenter without the feature.
#[cfg(not(feature = "orientation"))]
mod turn {
    pub(super) enum Door {}

    impl Door {
        pub fn follow(&self) -> u32 {
            match *self {}
        }
    }
}
#[cfg(feature = "uniform")]
mod uniform;
#[cfg(feature = "signed-updates")]
pub mod updates;
mod vector;
#[cfg(feature = "providers")]
pub mod views;
#[cfg(all(test, any(feature = "origin", feature = "signed-live")))]
mod wait_tests;
#[cfg(feature = "showcase")]
pub use vector::draw_static;
mod entry;
#[cfg(any(feature = "wall-clock", feature = "origin"))]
pub(crate) mod wall;
mod widgets;
#[cfg(feature = "commands")]
mod windows;
mod worker;
pub use entry::LaunchUrl;
use entry::{new_window, package_for};
#[cfg(feature = "commands")]
mod workspace;
#[cfg(feature = "world-trial")]
#[path = "../trials/gtk/world_backend.rs"]
pub mod world;
use crate::{settings, Http};
use announce::announce;
use exact_linux_api as api;
use exact_scene::Kind;
#[cfg(all(feature = "reads", feature = "picture-cache"))]
pub use folders::cached_reads;
pub(crate) use folders::*;
use futures_channel::mpsc::{unbounded, UnboundedSender};
use futures_util::{
    future::{select, Either},
    StreamExt,
};
use ground::Ground;
use gtk4::{
    accessible::Property, cairo, gdk, glib, graphene, gsk, pango, prelude::*, subclass::prelude::*,
    Button, DrawingArea, Entry, Fixed, Label, Widget, Window,
};
use native::Native;
use scroll::place;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::mpsc::{self, Sender},
    thread,
};
use widgets::{drawing_area, recycle, refill, Widgets};
use worker::{Action, Background, Control, Frame, Receipt, Target};

struct WindowState {
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    projected: canvas::Display,
    #[cfg(feature = "transfers")]
    transfers: drag::Controller,
    #[cfg(feature = "commands")]
    commands: Option<commands::Menus>,
    #[cfg(feature = "commands")]
    workspace: Option<workspace::Workspace>,
    #[cfg(feature = "commands")]
    unshown: forms::files::UnshownDialog,
    #[cfg(feature = "tray")]
    tray: Option<tray::Tray>,
    gesture: Option<gesture::Attach>,
    motion: Option<Box<dyn motion::Play>>,
    reorder: Option<reorder::Update>,
    receipt: Rc<Cell<Receipt>>,
    name: String,
    url: String,
    window: Window,
    ground: Ground,
    #[cfg(feature = "uniform")]
    stages: uniform::Stages,
    #[cfg(feature = "world-trial")]
    game_output: Option<world::Output>,
    fixed: Fixed,
    pins: Rc<scroll::Pins>,
    layers: layers::Display,
    editors: Rc<native::Editors>,
    groups: groups::Keys,
    body: gtk4::ScrolledWindow,
    card: Rc<native::DialogSlot>,
    card_background: native::Background,
    veil: native::Background,
    mounts: native::Mounts,
    return_to: Option<glib::WeakRef<Widget>>,
    back: Option<Button>,
    visit: Rc<Cell<Option<u64>>>,
    serial: Rc<Cell<u64>>,
    widgets: Widgets,
    spare: Option<Widgets>,
    /// The editors in closed disclosures, with their selection and undo.
    parked: Widgets,
    details: details::Details,
    sources: raster::Sources,
    #[cfg(feature = "providers")]
    views: views::Registry,
    input: Sender<Action>,
}

impl WindowState {
    fn container(&self, parent: Option<Target>, modal: bool) -> &Fixed {
        match parent {
            #[cfg(feature = "commands")]
            Some(t) if let Some(pane) = self.workspace.as_ref().and_then(|w| w.pane(t)) => pane,
            Some(t) => self.widgets[&t].container(),
            None if modal => self.card.popup(),
            None => &self.fixed,
        }
    }
    fn set_background(&self, pixels: Vec<u8>, size: (u32, u32)) -> Result<(), String> {
        #[cfg(feature = "world-trial")]
        if let Some(output) = &self.game_output {
            return output.paint(&self.ground, pixels, size);
        }
        let node = Ground::background(pixels, size);
        self.ground.imp().node.replace(Some(node));
        Ok(())
    }

    /// Hand over the boxes that play an exit: the outermost ones gone from a page still shown.
    fn leave(&self, old: &mut Widgets, visits: [u64; 2], folded: &HashMap<u32, u32>) {
        let Some(motion) = &self.motion else { return };
        let gone = |t: &Target| {
            visits.contains(&t.visit)
                && !folded.contains_key(&t.node)
                && !self.widgets.contains_key(t)
        };
        // A list also drops the rows that scroll away.
        let seen = |w: &Widget| {
            let port = w.ancestor(gtk4::ScrolledWindow::static_type());
            port.is_none_or(|port| {
                let (wide, high) = (port.width() as f32, port.height() as f32);
                let view = gtk4::graphene::Rect::new(0., 0., wide, high);
                let bounds = w.compute_bounds(&port);
                bounds.is_some_and(|b| b.intersection(&view).is_some())
            })
        };
        // A list has an item of its own around each row, and it goes with the row.
        let item = |row: &Widget| {
            let item = row.parent().filter(|w| {
                w.accessible_role() == gtk4::AccessibleRole::ListItem
                    && w.first_child() == w.last_child()
            })?;
            old.values().any(|n| n.widget == item).then_some(item)
        };
        let mut roots: Vec<_> = old
            .iter()
            .filter(|(t, n)| {
                gone(t) && motion.exits(**t) && n.widget.is_mapped() && seen(&n.widget)
            })
            .map(|(t, n)| (*t, item(&n.widget).unwrap_or(n.widget.clone())))
            .collect();
        roots.retain(|(_, root)| {
            root.parent().is_some_and(|w| w.is::<Fixed>())
                && !old.values().any(|n| root.is_ancestor(&n.widget))
        });
        for (target, root) in roots {
            let inside = |w: &Widget| *w == root || w.is_ancestor(&root);
            let focus = || gtk4::prelude::GtkWindowExt::focus(&self.window).filter(inside);
            if let Some((w, parent)) = focus().zip(root.parent().and_downcast()) {
                scroll::retire_press(&w, &parent);
            }
            if focus().is_some() {
                gtk4::prelude::GtkWindowExt::set_focus(&self.window, None::<&Widget>);
            }
            let parts = old.extract_if(|_, n| inside(&n.widget)).map(|(_, n)| n);
            let parts: Vec<_> = parts.collect();
            for part in &parts {
                self.editors.forget(&part.widget);
            }
            motion.leave(target, root, parts);
        }
    }

    fn present(&mut self, mut frame: Frame) -> Result<(), String> {
        self.mounts.finish_edit();
        #[cfg(feature = "origin")]
        if !self.mount_collection(&frame) {
            return Ok(());
        }
        let ground = self.ground.imp();
        self.receipt.set(frame.receipt);
        let title = frame.title.as_deref().unwrap_or(&self.name);
        if self.window.title().as_deref() != Some(title) {
            self.window.set_title(Some(title));
        }
        if self.url != frame.url {
            self.body.vadjustment().set_value(0.);
            self.body.hadjustment().set_value(0.);
            self.url = frame.url;
        }
        match frame.background {
            _ if cfg!(feature = "uniform") => (),
            Some(Background::Fills(fills)) => {
                let node = self.ground.fills(&fills, frame.size);
                ground.node.replace(Some(node));
                ground.fills.replace(Some((fills, frame.size)));
            }
            Some(Background::Pixels(pixels)) => {
                ground.shapes.borrow_mut().clear();
                ground.fills.take();
                self.set_background(pixels, frame.size)?;
            }
            None => (),
        }
        if frame.watch_focus {
            native::hover::follow_focus(self.window.upcast_ref());
        }
        if frame.observed && !self.ground.imp().follows.replace(true) {
            scroll::follow_page(&self.body, &self.input);
            self.layers.follow(&self.card, &self.input);
        }
        self.card.shown.set(frame.dialog.as_ref().map(|d| d.target));
        let stops = frame.dialog.as_mut().and_then(|d| d.stops.take());
        self.visit.set(frame.back);
        if let Some(back) = &self.back {
            back.set_visible(frame.back.is_some());
        }
        let modal_changed = frame.dialog.is_some() != self.card.is_open();
        if modal_changed && frame.dialog.is_some() {
            // Entries and scrollable editors give focus to an inner widget.
            self.return_to = gtk4::prelude::GtkWindowExt::focus(&self.window)
                .filter(|widget| widget.is_ancestor(&self.body))
                .map(|widget| widget.downgrade());
            gtk4::prelude::GtkWindowExt::set_focus(&self.window, None::<&Widget>);
        }
        if let Some((dialog, modal)) = self
            .card
            .display(&self.body, frame.dialog.is_some())
            .zip(frame.dialog.as_ref())
        {
            let card = &dialog.card;
            if modal.alert {
                card.add_css_class("alert")
            } else {
                card.remove_css_class("alert")
            }
            let css = modal.material.map_or_else(String::new, |colour| format!(
                "background: linear-gradient(#{colour:08x}, #ffffff44), #fafafaf9; border-radius: {}px; box-shadow: 0 12px 36px #13192738;",
                modal.radius
            ));
            self.card_background.apply(card, css);
            card.set_label(
                (!modal.title.is_empty() && modal.material.is_none())
                    .then_some(modal.title.as_str()),
            );
            card.update_property(&[Property::Modal(true), Property::Label(&modal.title)]);
            dialog.content.set_size_request(modal.rect.w, modal.rect.h);
            let veil = modal
                .veil
                .map(|colour| format!("background: #{colour:08x};"));
            self.veil.apply(&dialog.backdrop, veil.unwrap_or_default());
            // It takes the focus and the keys when nothing in it does.
            native::name_node(card.upcast_ref(), modal.target);
            dialog.listen(modal, &self.input);
            match &self.motion {
                Some(player) if modal.motion.is_some() => player.fade(modal, card.upcast_ref()),
                _ => card.set_opacity(modal.opacity.clamp(0., 1.).into()),
            }
        }
        let mut extent = (320, 360);
        let mut mounts = Vec::new();
        let mut order = Vec::new();
        #[cfg(feature = "transfers")]
        self.transfers.reset(frame.receipt.id);
        let ordering = !frame.parts.is_empty();
        let mut parts = frame.parts;
        let mut old = refill(&mut self.widgets, self.spare.take(), frame.controls.len());
        if old.len() == 1 {
            if let Some(layer) = old.values().next().and_then(|n| n.scroll.as_ref()) {
                let from_layer = layer.collect_rows();
                old.extend(from_layer);
            }
        }
        old.extend(self.parked.drain());
        let focused = old
            .iter()
            .find_map(|(t, n)| n.widget.has_focus().then_some(*t));
        let mut focus = None;
        let mut held = None;
        let mut autofocus = Vec::new();
        let mut siblings = native::Siblings::new();
        let mut headers = Vec::new();
        #[cfg(feature = "showcase")]
        let mut covered = std::collections::HashSet::new();
        #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
        if frame
            .projections
            .iter()
            .any(|l| matches!(l, canvas::Layer::Buttons(_)))
            && self
                .window
                .renderer()
                .is_none_or(|r| r.is::<gsk::CairoRenderer>())
        {
            return Err(
                "projected canvas buttons need a GTK renderer with perspective support".into(),
            );
        }
        let controls = frame.controls;
        #[cfg(feature = "commands")]
        let controls = if let Some(workspace) = &mut self.workspace {
            workspace.arrange(controls, frame.size, frame.dialog.is_some())?
        } else {
            controls
        };
        let groups = (frame.groups)
            .then(|| self.groups.groups.facts(&controls))
            .unwrap_or_default();
        self.groups.groups.hold(&controls, frame.dialog.is_some());
        let recover = recovery::allowed(self.window.is_active(), &frame.aim, &controls);
        let replacements = focused
            .filter(|_| recover && !modal_changed)
            .and_then(|t| recovery::replacements(&old, t, &controls));
        let aim = native::aim::bind(frame.aim, &controls, frame.dialog.is_some(), &self.input);
        let mut pending: Option<scroll::NewRow> = None;
        let mut controls = controls.into_iter();
        self.pins.clear();
        while let Some(mut c) = controls.next() {
            if c.pinned {
                self.pins.shift(&mut c.rect);
            }
            if let Some(handle) = &mut c.handle {
                handle.deliveries = frame.receipt.deliveries;
            }
            #[cfg(feature = "showcase")]
            if c.parent.is_some_and(|p| covered.contains(&p)) {
                covered.insert(c.target);
                continue;
            }
            let ready = pending.take();
            let target = c.target;
            let popup = c.meta.popover.as_ref().is_some_and(|p| p.target.is_none());
            let reuse = old.get(&target).is_some_and(|w| w.reusable(&c));
            let mut attach_button = false;
            let mut native = if reuse {
                old.remove(&target).unwrap()
            } else {
                let mut new = Native::bind(
                    &c,
                    self.input.clone(),
                    self.serial.clone(),
                    &self.mounts,
                    None,
                    #[cfg(feature = "providers")]
                    &self.views,
                )?;
                if c.kind == Kind::Field {
                    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
                    self.projected.watch(&new.widget, &c, &self.input);
                    self.editors.register(&new);
                }
                if c.meta.has_gesture {
                    let attach = self.gesture.ok_or("Linux gesture runner required")?;
                    new.pose = Some(attach(
                        &c,
                        &new.widget,
                        self.input.clone(),
                        self.receipt.clone(),
                        self.motion.as_ref().map(|m| m.dragged()),
                    )?);
                }
                if c.meta.interest.is_some() {
                    self.layers.watch_hint(&new.widget, target);
                }
                if popup {
                    self.layers.mount(&frame.layers, &new.widget, target);
                } else if ready.is_none() {
                    if new.widget.is::<Button>() {
                        attach_button = true;
                    } else {
                        let parent = self.container(c.parent, c.modal);
                        let next = controls.as_slice().first();
                        pending = scroll::NewRow::put(parent, &new.widget, &c, next, &old);
                    }
                }
                new
            };
            let mut joins = !reuse;
            if reuse && !popup {
                let home = self.container(c.parent, c.modal);
                let away = native.widget.parent();
                if away.as_ref() != Some(home.upcast_ref()) {
                    // A box or button that changes its role gets a new widget, and what it
                    // held moves there.
                    if let Some(away) = away.and_downcast::<Fixed>() {
                        held = held.or_else(|| {
                            let inside =
                                |w: &Widget| *w == native.widget || w.is_ancestor(&native.widget);
                            gtk4::prelude::GtkWindowExt::focus(&self.window).filter(inside)
                        });
                        let shown = old.values().chain(self.widgets.values());
                        let selected = disclosure::selections(shown.chain([&native]));
                        away.remove(&native.widget);
                        disclosure::reselect(selected);
                    }
                    self.editors.keep(&native);
                    home.put(&native.widget, 0., 0.);
                    native.parent = c.parent;
                    // The controls in a box that moves into a button need their clicks too.
                    for n in old.values() {
                        if n.widget.is_ancestor(&native.widget) {
                            disclosure::yield_clicks(&n.widget, n.kind);
                        }
                    }
                    joins = true;
                }
            }
            let motion = self.motion.as_ref().filter(|_| c.motion.is_some());
            native.unseen = motion.is_some_and(|m| m.hides(target, &native.widget));
            native.apply(&c, frame.edit, &mut self.sources);
            // GTK exposes buttons, including pickers, when they acquire a parent.
            if attach_button {
                self.container(c.parent, c.modal).put(
                    &native.widget,
                    c.rect.x.into(),
                    c.rect.y.into(),
                );
            }
            if let Some(layer) = &native.scroll {
                let allow = self.widgets.is_empty()
                    && old.is_empty()
                    && c.port
                        .as_ref()
                        .is_some_and(|p| p.rows.is_some() && !p.across)
                    && !ordering
                    && !c.modal
                    && c.keys.is_none()
                    && c.parent.is_none();
                let program = c.port.as_ref().and_then(|p| p.program.as_ref());
                layer.project_rows(target, &mut controls, &self.input, allow, program, &mut old);
            }
            #[cfg(feature = "providers")]
            if let Some(child) = &mut native.child {
                child.apply(c.child_data()?.1)?;
            }
            if popup {
                if let Some(motion) = &self.motion {
                    motion.place(&c, &native.widget);
                }
                self.widgets.insert(target, native);
                continue;
            }
            #[cfg(feature = "commands")]
            if let Some(workspace) = &self.workspace {
                workspace.observe(&c, &native.widget);
            }
            #[cfg(feature = "commands")]
            if let (Some(forms::Kept::Select(select)), Some(choices)) = (&native.kept, &c.choices) {
                select.update(choices.clone(), frame.receipt.id, &c.name);
            }
            #[cfg(feature = "transfers")]
            self.transfers.mount(&native.widget, &c);
            #[cfg(feature = "showcase")]
            if native.mount(&c) {
                covered.insert(target);
            }
            if ordering
                && c.enabled
                && !c.hidden
                && !c.meta.negative_tab_index()
                && (matches!(
                    parts.get(&target.node),
                    Some(exact_core_engine::ReorderPart::Handle {
                        disabled: false,
                        ..
                    })
                ) || recovery::member(c.kind)
                    || c.kind == Kind::Field
                    || c.kind == Kind::Box && c.meta.tab_index == Some(0))
            {
                order.push((u64::from(target.node), native.widget.clone()));
            }
            if let Some(part) = parts.remove(&target.node) {
                mounts.push(reorder::Mount {
                    target,
                    widget: native.widget.clone(),
                    rect: c.rect,
                    name: c.name.clone(),
                    opacity: native::hover::widget_opacity(&c),
                    part,
                });
            }
            let container = self.container(c.parent, c.modal);
            if let Some(row) = ready {
                row.show(container, &native.widget, c.rect);
            } else if let Some(rest) = &native.pose {
                let pose = photo::Pose::from_control(&c)?;
                rest.set(pose);
                pose.apply(container, &native.widget);
            } else if pending.is_none() {
                place(container, &native.widget, c.rect);
            }
            if let Some(motion) = &self.motion {
                motion.place(&c, &native.widget);
            }
            native::record(&mut siblings, container, &native.widget);
            if joins && c.parent.is_some() {
                disclosure::yield_clicks(&native.widget, c.kind);
            }
            if let Some(sticky) = c.sticky {
                if let Some(port) = self
                    .widgets
                    .get(&sticky.owner)
                    .and_then(|w| w.scroll.as_ref())
                {
                    port.pin(&native.widget, c.rect, sticky);
                    headers.push(native.widget.clone());
                }
            }
            if c.pinned {
                self.pins.add(&native.widget);
            } else if !c.modal && c.parent.is_none() {
                extent.0 = extent.0.max(c.rect.x.saturating_add(c.rect.w));
                extent.1 = extent.1.max(c.rect.y.saturating_add(c.rect.h));
            }
            if !reuse
                && c.enabled
                && !c.hidden
                && c.modal == frame.dialog.is_some()
                && c.kind == Kind::Field
                && c.meta.preferences.as_ref().is_some_and(|p| p.autofocus)
            {
                autofocus.push(
                    native::editor(&native.widget)
                        .map_or_else(|| native.widget.clone(), |view| view.upcast()),
                );
            }
            // A tab change gives the surviving buttons new input identities, and a button
            // whose parent changes gets a new widget.
            // Restore the keyboard target when the authored node survives.
            if !modal_changed
                && c.enabled
                && (!c.hidden || replacements.is_none())
                && !reuse
                && focused.is_some_and(|old| {
                    old.node == target.node && old.generation == target.generation
                })
            {
                focus = Some(native.widget.clone());
            }
            self.widgets.insert(target, native);
        }
        #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
        self.projected
            .present(&self.window, frame.projections, &self.widgets)?;
        #[cfg(feature = "commands")]
        if let Some(menus) = self.commands.as_mut() {
            menus.update(frame.commands, &self.widgets);
        }
        #[cfg(feature = "commands")]
        self.unshown
            .follow(&self.window, frame.unshown, &self.input);
        #[cfg(feature = "providers")]
        if self.window.is_active() && frame.dialog.is_none() {
            for mut command in frame.view_commands {
                for child in self.widgets.values_mut().filter_map(|n| n.child.as_mut()) {
                    if child.dispatch(&mut command) {
                        break;
                    }
                }
            }
        }
        #[cfg(feature = "uniform")]
        {
            let shown = self.widgets.iter();
            let ports = shown.filter_map(|(t, n)| Some((t.node, &n.scroll.as_ref()?.window)));
            let modal = frame.dialog.as_ref().map(|modal| modal.target.node);
            let around = |node: u32| match modal == Some(node) {
                true => Some(self.card.popup().clone()),
                false => {
                    let mut shown = self.widgets.iter();
                    let (_, native) = shown.find(|(target, _)| target.node == node)?;
                    native.widget.clone().downcast().ok()
                }
            };
            let widget = |node: u32| {
                let mut shown = self.widgets.iter();
                let (_, native) = shown.find(|(target, _)| target.node == node)?;
                Some(native.widget.clone())
            };
            self.stages.present(frame.sheets, widget, around, ports);
        }
        details::relate(&mut self.details, frame.details, &self.widgets);
        let folded = frame.folded;
        // The focus in content that closes goes to the button that opens it again.
        let opener = gtk4::prelude::GtkWindowExt::focus(&self.window)
            .filter(|_| !folded.is_empty())
            .and_then(|w| {
                let holds = |n: &Native| w == n.widget || w.is_ancestor(&n.widget);
                // A box around the section can leave with it, and holds the focus too.
                let node = old
                    .iter()
                    .find_map(|(t, n)| folded.get(&t.node).filter(|_| holds(n)))?;
                let opener = self.widgets.iter().find(|(t, _)| t.node == *node)?;
                Some(opener.1.widget.clone()).filter(|w| w.is_sensitive())
            });
        self.parked = old
            .extract_if(|t, n| n.holds_text() && folded.contains_key(&t.node))
            .collect();
        if let Some(motion) = self.motion.as_ref().filter(|_| !frame.lost.is_empty()) {
            motion.lose(&frame.lost);
        }
        self.leave(&mut old, frame.visits, &folded);
        let selected = (!self.parked.is_empty())
            .then(|| disclosure::selections(self.parked.values().chain(self.widgets.values())));
        let kept = self.parked.values().map(|n| &n.widget);
        let retiring = old.values().map(|n| &n.widget).chain(kept);
        native::restack(siblings, retiring, &self.layers.root, &self.editors);
        if let Some(selected) = selected {
            disclosure::reselect(selected);
        }
        self.mounts.retire(&old, &self.widgets);
        self.groups.show(&self.window, groups, &self.widgets);
        if let Some(motion) = &self.motion {
            motion.lift(frame.lifted, &self.widgets);
            motion.commit(frame.receipt.revision);
        }
        // The window can place a control before the box that hides it, so ask now.
        let autofocus = autofocus.into_iter().find(|w| !native::concealed(w));
        self.spare = recycle(old, self.widgets.len());
        self.sources.retire();
        for header in headers {
            if let Some(parent) = header.parent() {
                header.insert_before(&parent, None::<&Widget>);
            }
        }
        if frame.blur.is_some_and(|field| self.editors.owns(field)) {
            gtk4::prelude::GtkWindowExt::set_focus(&self.window, None::<&Widget>);
            held = None;
        }
        // A new dialog gives the focus to its first control that can take it, or takes it itself.
        let first = stops.filter(|_| focus.is_none()).map(|stops| {
            let mut stops = stops.iter().filter_map(|target| {
                let widget = &self.widgets.get(target)?.widget;
                // `can-focus` does not tell of a label that is hidden.
                let motion = self.motion.as_ref();
                let hides = motion.is_some_and(|m| m.hides(*target, widget));
                native::stop(widget).filter(|_| !hides)
            });
            stops.next()
        });
        let menu_focus = self.layers.update(frame.layers, &self.widgets);
        // A menu whose item opens the dialog would give the focus back to the page behind it.
        let menu_focus = menu_focus.filter(|_| first.is_none());
        if let Some(widget) = menu_focus {
            layers::refocus(&widget);
        } else if let Some(None) = first {
            // Tab does not come to the dialog, so its card is not focusable.
            let card = self.card.popup().ancestor(gtk4::Frame::static_type());
            gtk4::prelude::RootExt::set_focus(&self.window, card.as_ref());
        } else if let Some(widget) = first.flatten().or(autofocus).or(focus).or(opener).or(held) {
            layers::refocus(&widget);
        } else if modal_changed && frame.dialog.is_none() {
            if let Some(widget) = self
                .return_to
                .take()
                .and_then(|weak| weak.upgrade())
                .filter(|w| w.is_ancestor(&self.body) && w.is_visible() && w.is_sensitive())
            {
                layers::refocus(&widget);
            }
        } else {
            let recovered = replacements.into_iter().flatten().any(|target| {
                self.widgets.get(&target).is_some_and(|n| {
                    !n.hidden() && n.widget.is_sensitive() && n.widget.grab_focus()
                })
            });
            if !recovered
                && frame.dialog.is_none()
                && focused.is_some_and(|old| !self.widgets.contains_key(&old))
            {
                if let Some(back) = self.back.as_ref().filter(|b| b.is_visible()) {
                    back.grab_focus();
                }
            }
        }
        #[cfg(feature = "reader")]
        for (node, ask) in frame.asks {
            let mut shown = self.widgets.iter_mut();
            if let Some((_, native)) = shown.find(|(target, _)| target.node == node) {
                native.ask(ask);
            }
        }
        #[cfg(feature = "videos")]
        for (node, second) in frame.seeks {
            let mut shown = self.widgets.iter();
            let shown = shown.find(|(target, _)| target.node == node);
            if let Some(view) = shown.and_then(|(_, n)| n.widget.downcast_ref::<video::View>()) {
                view.seek(second);
            }
        }
        for (target, urgent, message) in frame.live {
            use gtk4::AccessibleAnnouncementPriority::{High, Medium};
            if let Some(native) = self.widgets.get(&target) {
                announce(&native.widget, &message, if urgent { High } else { Medium });
            }
        }
        #[cfg(feature = "commands")]
        if frame.unselect {
            let labels = self
                .widgets
                .values()
                .filter_map(|n| inline::label(&n.widget));
            labels.for_each(|label| label.select_region(0, 0));
        }
        ground.aim.replace(native::aim::mount(
            &self.widgets,
            &self.editors,
            aim,
            frame.edit,
            &self.input,
        ));
        if let Some(update) = &self.reorder {
            update(mounts, order, frame.receipt);
        }
        self.ground.set_size_request(extent.0, extent.1);
        ground.drawn.set(false);
        let receipt = Some(frame.receipt.id);
        #[cfg(feature = "origin")]
        let receipt = receipt.filter(|_| ground.can_present());
        ground.pending.set(receipt);
        self.ground.queue_draw();
        #[cfg(feature = "tray")]
        if let Some(tray) = &mut self.tray {
            tray.update(frame.status, frame.receipt.id);
        }
        if frame.expedite {
            native::draw_input(self.window.upcast_ref());
        }
        Ok(())
    }
}

#[cfg(feature = "origin")]
mod opening;
#[cfg(feature = "origin")]
mod origin;

#[cfg(feature = "origin")]
pub use origin::run_product as run_origin;
#[cfg(all(feature = "origin", feature = "script"))]
pub use origin::run_script_product as run_origin_script;

mod start;
#[cfg(feature = "surfaces")]
mod surface;
#[cfg(feature = "videos")]
mod video;
#[cfg(feature = "queries")]
pub use start::run_queries;
#[cfg(feature = "sends")]
pub use start::run_sends;
pub use start::{present, run};
#[cfg(feature = "providers")]
pub use start::{present_providers, run_providers, Embedded};

include!("desktop_window.rs");

async fn session(
    name: String,
    options: Options,
    launch: impl FnOnce(text::Font, worker::Channels) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    let dev = options.dev;
    let failure_title = options.failure_title();
    #[cfg(feature = "world-trial")]
    let game = options.game;
    #[cfg(feature = "commands")]
    let (window, input, events, port, kept, closing) = match options.member {
        Some(m) => (
            m.window,
            m.input,
            m.events,
            Some(m.port),
            m.kept,
            Some(m.closing),
        ),
        None => {
            let (input, events) = mpsc::channel();
            (new_window(&name), input, events, None, Rc::default(), None)
        }
    };
    #[cfg(not(feature = "commands"))]
    let window = new_window(&name);
    #[cfg(feature = "providers")]
    if let Some((width, height)) = options.size {
        window.set_default_size(width, height);
    }
    let ground: Ground = glib::Object::new();
    ground.set_size_request(320, 360);
    let fixed = Fixed::new();
    let overlay = gtk4::Overlay::new();
    overlay.set_child(Some(&ground));
    #[cfg(feature = "world-trial")]
    if let Some((_, tx)) = &game {
        tx.send(world::Prompt::new(&window))
            .map_err(|_| "game prompt unavailable")?;
    }
    #[cfg(feature = "world-trial")]
    let game_output = game
        .as_ref()
        .map(|(mode, _)| world::Output::new(mode, &overlay));
    overlay.add_overlay(&fixed);
    let scroll = gtk4::ScrolledWindow::builder().child(&overlay).build();
    let root = gtk4::Overlay::new();
    #[cfg(not(feature = "uniform"))]
    root.set_child(Some(&scroll));
    #[cfg(feature = "uniform")]
    let stage = uniform::Stage::new(&name, &scroll);
    #[cfg(feature = "uniform")]
    {
        root.set_child(Some(&stage));
        root.add_overlay(&scroll);
        root.set_measure_overlay(&scroll, true);
    }
    #[cfg(feature = "origin")]
    ground
        .imp()
        .start_collection(options.collection, &window, &root);
    let card = Rc::new(native::DialogSlot::new(&root));
    #[cfg(feature = "showcase")]
    if let Some(signal) = options.sample_failure {
        regions::warn(&root, signal);
    }
    #[cfg(not(feature = "commands"))]
    let (input, events) = mpsc::channel();
    let editors = native::Editors::watch(&window, input.clone());
    #[cfg(feature = "commands")]
    let workspace = port
        .as_ref()
        .and_then(|p| p.workspace.as_ref())
        .map(|spec| workspace::Workspace::new(&window, &fixed, input.clone(), spec));
    #[cfg(feature = "commands")]
    let page = options.commands.as_ref().is_some_and(|p| p.page);
    inline::copy_keys(&window, &editors);
    #[cfg(feature = "commands")]
    let commands = options.commands.map(|policy| {
        commands::Menus::attach(
            &window,
            &root,
            policy,
            editors.clone(),
            input.clone(),
            workspace.as_ref().map(|w| w.actions.clone()),
        )
    });
    if window.child().is_none() {
        window.set_child(Some(&root));
    }
    let visit = Rc::new(Cell::new(None));
    let back = entry::back_button(
        &window,
        options.system_titlebar,
        input.clone(),
        visit.clone(),
    );
    let keys = gtk4::EventControllerKey::new();
    let tx = input.clone();
    let visible = visit.clone();
    let modal = card.clone();
    let focused = editors.clone();
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, mods| {
        if (key == gdk::Key::Escape && modal.is_open())
            || key == gdk::Key::Left
                && (mods & gtk4::accelerator_get_default_mod_mask()) == gdk::ModifierType::ALT_MASK
        {
            if weak.upgrade().is_some_and(|w| focused.composing(&w)) {
                return glib::Propagation::Proceed;
            }
            if let Some(v) = visible.get() {
                let _ = tx.send(Action::Back(v));
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    });
    window.add_controller(keys);
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    let follow_canvas_scale = options.follow_canvas_scale;
    #[cfg(not(all(feature = "canvas-trial", exact_canvas_draw)))]
    let follow_canvas_scale = false;
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    if follow_canvas_scale {
        canvas::watch_window(&window, &scroll, input.clone());
    }
    if !follow_canvas_scale {
        let tx = input.clone();
        scroll::watch_size(&scroll, move |w, h| {
            let _ = tx.send(Action::Size(w, h));
        });
    }
    let (close, mut closed) = unbounded();
    #[cfg(feature = "signed-live")]
    let display = options
        .live
        .map(|cancelled| updates::live::Display::new(cancelled, close.clone()));
    #[cfg(all(
        feature = "signed-network",
        feature = "signed-live",
        feature = "vulkan-canvas"
    ))]
    if let Some(probe) = options.live_queries {
        probe.arm(close.clone());
    }
    #[cfg(feature = "signed-updates")]
    let first = Cell::new(options.witness.map(|w| (w, close.clone())));
    #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
    let projected = canvas::Display::new(close.clone(), options.canvas_exit.is_some());
    #[cfg(feature = "commands")]
    let grouped = port.is_some();
    #[cfg(not(feature = "commands"))]
    let grouped = false;
    let parent = (dev && !grouped).then(|| {
        let source = worker::watch_parent(0, close.clone());
        source.attach(None);
        source
    });
    #[cfg(feature = "commands")]
    if page {
        let tx = input.clone();
        window.connect_is_active_notify(move |w| {
            let _ = tx.send(Action::Active(w.is_active()));
        });
    }
    #[cfg(all(feature = "commands", not(feature = "tray")))]
    drop(kept);
    let asks = options.before_unload.clone();
    let (page, tx) = (ground.downgrade(), input.clone());
    let request = Rc::new(move || {
        let shown = page.upgrade().is_some_and(|page| page.imp().first.get());
        if !(asks.get() && shown && tx.send(Action::RequestClose).is_ok()) {
            #[cfg(feature = "commands")]
            if let Some(closing) = &closing {
                closing.store(true, std::sync::atomic::Ordering::Release);
            }
            let _ = close.unbounded_send(Ok(()));
        }
    });
    // Before the handler that closes the window, so that this one can hide it.
    #[cfg(feature = "tray")]
    let tray = options.tray.map(|spec| {
        let request = request.clone();
        let quit: Box<dyn Fn()> = Box::new(move || request());
        #[cfg(feature = "commands")]
        let quit = port.as_ref().map_or(quit, |port| Box::new(port.quit()));
        #[cfg(not(feature = "commands"))]
        let kept = Rc::default();
        let tray = tray::Tray::new(&window, &ground, input.clone(), spec, kept, quit);
        #[cfg(feature = "notifications")]
        if let Some(counts) = options.badges {
            tray.follow_badge(counts);
        }
        tray
    });
    // A pending kinetic scroll can still ask for its frame clock in the
    // same main-loop iteration. Keep the window mapped until the loop exits.
    window.connect_close_request(move |_| {
        request();
        glib::Propagation::Stop
    });
    let context = window.pango_context();
    let [row, edges] = text::theme_row(options.skip_theme_row);
    let font = text::Font {
        row,
        edges,
        #[cfg(feature = "commands")]
        slider: options
            .slider
            .then(forms::slider_height)
            .unwrap_or_default(),
        #[cfg(not(feature = "commands"))]
        slider: 0.,
        round: context.is_round_glyph_positions(),
        theme: Some(context.font_description().unwrap_or_default()),
    };
    #[cfg(feature = "activities")]
    let companion = options
        .activities
        .map(|display| glib::spawn_future_local(display.serve(input.clone())));
    let (send, mut frames) = unbounded();
    let system = appearance::current(&window);
    let observer = std::cell::OnceCell::new();
    let mut keyboard = None;
    #[cfg(feature = "commands")]
    let ticket = windows::Ticket::for_port(port.as_ref());
    let drain_on_close = options.drain_on_close || options.settings.is_some();
    let channels = worker::Channels {
        opening: None,
        open_web: Box::new(|url| {
            glib::idle_add_once(move || entry::launch(&url));
        }),
        scale: window.scale_factor(),
        whole: false,
        drain_on_close,
        #[cfg(feature = "event-streams")]
        streams: options.streams,
        settings: options.settings,
        seen: appearance::Seen {
            system,
            ..Default::default()
        },
        #[cfg(feature = "orientation")]
        turns: Some(turn::Door::new(&window, &input)),
        #[cfg(not(feature = "orientation"))]
        turns: None,
        entry: options.entry,
        #[cfg(feature = "commands")]
        commands: commands.is_some(),
        #[cfg(feature = "commands")]
        port,
        input: input.clone(),
        events,
        frames: send.clone(),
    };
    let worker = thread::spawn(move || {
        if let Err(e) = launch(font, channels) {
            let _ = send.unbounded_send(Err(e));
        }
    });
    let mounted = ground.downgrade();
    #[cfg_attr(not(any(feature = "reader", feature = "surfaces")), allow(unused_mut))]
    let mut mounts = native::Mounts::default();
    #[cfg(feature = "surfaces")]
    {
        mounts.surfaces = options.surfaces;
    }
    #[cfg(feature = "reader")]
    {
        mounts.pages = options.pages;
    }
    let groups = groups::Keys::default();
    let mut state = WindowState {
        #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
        projected,
        #[cfg(feature = "commands")]
        workspace,
        #[cfg(feature = "commands")]
        unshown: Default::default(),
        #[cfg(feature = "tray")]
        tray,
        #[cfg(feature = "transfers")]
        transfers: drag::Controller::new(&root, input.clone(), options.drag),
        #[cfg(feature = "commands")]
        commands,
        gesture: options.gesture,
        motion: options.motion.map(|install| {
            let ends = options.motion_ends.then(|| input.clone());
            install(&window, ends)
        }),
        reorder: options
            .reorder
            .then(|| reorder::install(&root, groups.groups.clone(), input.clone())),
        receipt: Rc::default(),
        url: String::new(),
        name,
        window: window.clone(),
        ground,
        #[cfg(feature = "uniform")]
        stages: uniform::Stages::new(stage),
        #[cfg(feature = "world-trial")]
        game_output,
        fixed,
        pins: scroll::Pins::watch(&scroll),
        layers: layers::Display::new(&root, &window, input.clone(), options.hint_delays),
        editors,
        groups,
        body: scroll,
        card,
        card_background: native::Background::default(),
        veil: Default::default(),
        mounts,
        return_to: None,
        back,
        visit,
        serial: Rc::default(),
        widgets: HashMap::new(),
        spare: None,
        parked: Widgets::new(),
        details: Default::default(),
        sources: raster::Sources::default(),
        #[cfg(feature = "providers")]
        views: options.views,
        input,
    };
    #[cfg(feature = "world-trial")]
    if game.is_some() {
        if cfg!(feature = "plant-trial") {
            window.set_default_size(1000, 840);
        } else {
            window.set_default_size(540, 780);
        }
        world::install(
            &window,
            &overlay,
            &state.fixed,
            state.ground.upcast_ref(),
            state.receipt.clone(),
            state.input.clone(),
        );
    }
    #[cfg(feature = "sends")]
    let warning = options.notices.map(|mut notices| {
        let parent = window.clone();
        let input = state.input.clone();
        glib::MainContext::default().spawn_local(async move {
            while let Some(notice) = notices.next().await {
                let alert = gtk4::AlertDialog::builder()
                    .message("Submission outcome unknown")
                    .detail(notice.detail)
                    .buttons(["I understand"])
                    .build();
                #[cfg(feature = "tray")]
                parent.set_visible(true);
                if alert.choose_future(Some(&parent)).await == Ok(0) {
                    let _ = notice.acknowledge.send(());
                }
                drop(notice.acknowledge);
                let _ = input.send(Action::Wake);
            }
        })
    });
    #[cfg(feature = "providers")]
    let mut presentation = Box::pin(editor::serve(options.editors, &window, state.card.clone()));
    window.present();
    let receipt_tx = state.input.clone();
    #[cfg(feature = "signed-live")]
    let clock_display = display.clone();
    let clock = window.frame_clock().unwrap();
    clock.connect_paint(|clock| native::mark_paint(clock, false));
    clock.connect_after_paint(move |frame_clock| {
        let Some(ground) = mounted.upgrade() else {
            return;
        };
        let clock = ground.imp();
        if clock.drawn.replace(false) {
            #[cfg(feature = "origin")]
            if !clock.can_present() {
                clock.pending.take();
                return;
            }
            // Scroll only once GTK has allocated the target in this revision.
            native::aim::run(clock.aim.take());
            #[cfg(feature = "signed-live")]
            if clock_display.is_some() && !ground.is_mapped() {
                return;
            }
            if let Some(receipt) = clock.pending.take() {
                native::mark_paint(frame_clock, true);
                #[cfg(feature = "signed-live")]
                if let Some(display) = &clock_display {
                    display.painted(&ground, &receipt_tx, receipt);
                }
                #[cfg(feature = "signed-updates")]
                if ground.is_mapped() {
                    if let Some((witness, close)) = first.take() {
                        witness.painted(&ground, close);
                    }
                }
                let _ = receipt_tx.send(Action::Presented(receipt));
                if !clock.first.replace(true) && dev {
                    println!("ready")
                }
            }
        }
    });
    #[cfg(feature = "origin")]
    let mut dismissed = None;
    #[cfg(feature = "notifications")]
    let (mut reminders, mut listener) = (options.reminders, None);
    let mut result = loop {
        let next = select(closed.next(), frames.next());
        #[cfg(feature = "providers")]
        let event = match select(next, presentation.as_mut()).await {
            Either::Left((event, _)) => event,
            Either::Right(_) => break Ok(()),
        };
        #[cfg(not(feature = "providers"))]
        let event = next.await;
        #[cfg(feature = "origin")]
        if let Either::Right((
            Some(Ok(Frame {
                refusal: Some(prompt),
                ..
            })),
            closing,
        )) = event
        {
            #[cfg(feature = "tray")]
            window.set_visible(true);
            let choice = prompt.retry(&window, closing);
            if !state.ground.imp().retry_opening(choice).await {
                dismissed = Some(prompt.message);
                break Ok(());
            }
            let _ = state.input.send(Action::Retry(prompt.id));
            continue;
        }
        #[cfg(feature = "tray")]
        if let Either::Right((
            Some(Ok(Frame {
                asked: Some(ask), ..
            })),
            _,
        )) = &event
        {
            tray::ask(state.tray.as_ref(), *ask);
            continue;
        }
        #[cfg(feature = "signed-live")]
        let event = match event {
            Either::Right((
                Some(Ok(Frame {
                    fonts: Some(change),
                    ..
                })),
                _,
            )) => {
                change.run();
                continue;
            }
            event => event,
        };
        let event = match event {
            Either::Right((Some(Ok(Frame { motions, .. })), _)) if !motions.is_empty() => {
                if let Some(motion) = &state.motion {
                    motion.follow(motions);
                }
                continue;
            }
            event => event,
        };
        if matches!(&event, Either::Right((Some(Ok(frame)), _)) if frame.closes) {
            #[cfg(feature = "tray")]
            if let Some(tray) = &state.tray {
                tray.release();
            }
            options.before_unload.set(false);
            window.close();
            continue;
        }
        #[cfg(feature = "commands")]
        let event = match event {
            Either::Right((
                Some(Ok(Frame {
                    ranges: Some(ask), ..
                })),
                _,
            )) => {
                ask.answer(&state.widgets);
                continue;
            }
            event => event,
        };
        #[cfg(feature = "surfaces")]
        let event = match event {
            Either::Right((Some(Ok(Frame { drawn, .. })), _)) if !drawn.is_empty() => {
                state.mounts.surfaces.pass(drawn);
                continue;
            }
            event => event,
        };
        // The worker needs its viewport before it can accept preference changes.
        let keys = if let Either::Right((Some(Ok(frame)), _)) = &event {
            #[cfg(feature = "notifications")]
            if let Some(receiver) = reminders.take() {
                listener = Some(receiver.listen(&window, state.input.clone()));
            }
            let (_, screen) = observer.get_or_init(|| {
                let watch = appearance::Watch::start(&window, &state.input, system);
                let editors = state.editors.clone();
                let screen = screen::Screen::follow(&window, editors, state.input.clone());
                (watch, screen)
            });
            if let Some(full) = frame.fill {
                screen.fill(full);
                continue;
            }
            let listen = keyboard.is_some() || frame.watch_keys == Some(true);
            // A drawing observes the field directly in projected.watch.
            #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
            let listen = listen && options.canvas_exit.is_none();
            listen.then(|| (keydown::Mount::read(frame), &screen.escape))
        } else {
            None
        };
        match event {
            Either::Left((reason, _)) => break reason.unwrap_or(Ok(())),
            #[cfg(all(feature = "canvas-trial", exact_canvas_draw))]
            Either::Right((Some(Ok(frame)), _)) if frame.reload => {
                if let Some(exit) = &options.canvas_exit {
                    exit.set(canvas::Exit::Reload);
                }
                break Ok(());
            }
            #[cfg(feature = "signed-live")]
            Either::Right((Some(Ok(frame)), _)) if display.is_some() => {
                if let Some(display) = &display {
                    if !display.present(frame, &mut state) {
                        continue;
                    }
                }
            }
            #[cfg(feature = "commands")]
            Either::Right((None, _)) if ticket.retired() => break Ok(()),
            #[cfg(feature = "commands")]
            Either::Right((Some(Ok(frame)), _)) if !ticket.accepts(frame.epoch) => continue,
            #[cfg(feature = "commands")]
            Either::Right((Some(Ok(frame)), _)) if ticket.mounted(frame.epoch) => {
                if let Err(e) = state.present(frame) {
                    break Err(e);
                }
                window.present();
            }
            Either::Right((Some(page), _)) => {
                if let Err(error) = page.and_then(|frame| state.present(frame)) {
                    break Err(error);
                }
            }
            Either::Right((None, _)) => break Err("desktop worker closed".to_string()),
        }
        if let Some((keys, escape)) = keys {
            keys.apply(&state, &mut keyboard, escape);
        }
    };
    drop(keyboard);
    // The app no longer answers its icon or a later launch.
    #[cfg(feature = "tray")]
    drop(state.tray.take());
    #[cfg(feature = "notifications")]
    if let Some(task) = listener {
        task.abort();
    }
    if let Some(parent) = parent {
        parent.destroy();
    }
    #[cfg(feature = "providers")]
    drop(presentation);
    #[cfg(feature = "sends")]
    if let Some(task) = warning {
        task.abort();
    }
    state.receipt.set(Receipt::default());
    #[cfg(feature = "origin")]
    state.ground.imp().stop_opening();
    state.mounts.finish_edit();
    let _ = state.input.send(Action::End);
    state.ground.imp().pending.take();
    gtk4::prelude::GtkWindowExt::set_focus(&window, None::<&Widget>);
    if drain_on_close {
        window.set_sensitive(false);
        // The sender lives until the writer has drained, regardless of display receipts.
        while let Some(page) = frames.next().await {
            if let Err(error) = page {
                result = Err(error);
            }
        }
        #[cfg(feature = "commands")]
        let retired = ticket.retired();
        #[cfg(not(feature = "commands"))]
        let retired = false;
        if let Err(error) = &result {
            if !retired && (!dev || state.ground.imp().first.get()) {
                window.set_sensitive(true);
                #[cfg(feature = "tray")]
                window.set_visible(true);
                let alert = gtk4::AlertDialog::builder()
                    .message(failure_title)
                    .detail(error)
                    .buttons(["Close"])
                    .build();
                let _ = alert.choose_future(Some(&window)).await;
            }
        }
    }
    #[cfg(feature = "activities")]
    if let Some(task) = companion {
        task.abort();
    }
    native::destroy(&window).await;
    drop(frames);
    #[cfg(feature = "signed-live")]
    if display.as_ref().is_some_and(|d| d.expired()) {
        return result;
    }
    worker.join().map_err(|_| "desktop worker failed")?;
    #[cfg(feature = "origin")]
    if let Some(message) = dismissed {
        return Err(message);
    }
    result
}
