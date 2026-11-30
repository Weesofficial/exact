//! Structure projected into a shell's bars (LLP 1115.001 D11): where a
//! shell has bars of the platform's (Android's reader: Material's top app
//! bar and its navigation bar, `presenter/bars.rs`), a route's `header` is
//! the top bar and the navigation root's `tablist` the navigation bar, by
//! the rule every such host reads (`exact_kernel::bars`).
//!
//! This is the host's half: after each commit it reads the first navigation
//! root's routes and tabs by that rule, and takes what a bar stands for out
//! of the page, as iOS does (`HostCover`, LLP 1075.003 §3.5):
//!
//! - the header a top bar replaces takes no room and is neither painted nor
//!   hit ([`crate::navigation::Navigation::lifted`]). A header that holds a
//!   search field or a tablist keeps those in the page under the bar: then
//!   only what the bar shows of it (the heading, its buttons, whatever else
//!   holds neither) is taken out;
//! - the tablist the navigation bar replaces, likewise: one that holds the
//!   root's tabpanels keeps them in the page;
//! - each route is inset by the room its bars take: the top bar's at its
//!   top edge, the navigation bar's at its bottom, and the window's unsafe
//!   bands at either side of a covered page;
//! - a route the shell shows in a sheet (a `modal` one, or one pushed
//!   inside it, LLP 1115.001 D10, LLP 1156.008.001 B5) projects a header-shaped
//!   `header` into the sheet's own Material 3 small top app bar (64 dp floor,
//!   growing with `font_scale`) beneath its drag handle and reserves both at
//!   its top edge (plus the gesture bar at its foot, `presenter/stage.rs`).
//!   `navigationBar="none"` on the route or `appearance="none"` on `header`
//!   leaves the header in flow when an app draws or sizes its own sheet bar;
//! - each route so inset is a content owner whose local insets are that
//!   room, and the page's side insets, which its content reads as
//!   `var(--exact-safe-area-inset-*)` (LLP 1123 D9).
//!
//! The room is the shell's to say ([`Host::set_bar_room`]: it depends on
//! the window, the system's insets and the keyboard, which the presenter
//! holds). A shell without bars leaves the authored header and tablist in
//! the page.
use super::Host;
use crate::navigation::{sheet_of, Presented, RouteBar};
use exact_kernel::{
    Appearance, Bar, Display, HeaderShape, HostCover, Kernel, PropId, StyleId, ViewId,
};
use exact_plan::EventKind;
use exact_runner::DataSource;
use std::collections::BTreeMap;

/// Whether `node` is `ancestor` or inside it.
fn within(kernel: &Kernel, node: ViewId, ancestor: ViewId) -> bool {
    let mut at = Some(node);
    while let Some(id) = at {
        if id == ancestor {
            return true;
        }
        at = kernel.node(id).and_then(|n| n.parent);
    }
    false
}

/// The nodes of a header its bar stands for: the header itself, or, where
/// it holds a search field or a tablist (which stay in the page under the
/// bar), every part of it that holds neither.
fn lifted(kernel: &Kernel, shape: &HeaderShape<ViewId>) -> Vec<ViewId> {
    let kept: Vec<ViewId> = shape.search.into_iter().chain(shape.segments).collect();
    covered(kernel, shape.header, &kept)
}

/// The nodes that cover `node` but for `kept`, which stay in the page: the
/// node itself, or, where it holds any of them, every part of it that
/// holds none.
fn covered(kernel: &Kernel, node: ViewId, kept: &[ViewId]) -> Vec<ViewId> {
    if !kept.iter().any(|k| within(kernel, *k, node)) {
        return vec![node];
    }
    fn walk(kernel: &Kernel, node: ViewId, kept: &[ViewId], out: &mut Vec<ViewId>) {
        for child in kernel.node(node).map(|n| n.children()).unwrap_or_default() {
            if kept.contains(&child) {
                continue;
            }
            match kept.iter().any(|k| within(kernel, *k, child)) {
                true => walk(kernel, child, kept, out),
                false => out.push(child),
            }
        }
    }
    let mut out = Vec::new();
    walk(kernel, node, kept, &mut out);
    out
}

impl<D: DataSource> Host<D> {
    /// What the shell's bars are made from, as of the last commit.
    pub fn bars(&self) -> &crate::navigation::Projection {
        &self.navigation.bars
    }

    /// Hidden and inert, as [`Host::route_visibility`] has them, but for what
    /// a shell's bar stands for: a node of a header the bar replaces is
    /// out of the page, and still its route's own to press.
    pub(crate) fn authored_visibility(&self, id: ViewId) -> (bool, bool) {
        self.navigation
            .visibility_of(self.runner.kernel(), id, false)
    }

    /// The room a shell's bars take of a route (the top bar from its top
    /// edge, the navigation bar from its bottom, and the system's bar under
    /// a sheet's foot; points), or `None` for a shell with no bars. The tree
    /// is projected again and, where what the bars cover changed, laid out:
    /// whether it was.
    pub fn set_bar_room(&mut self, room: Option<(f32, f32, f32)>) -> Result<bool, String> {
        let above = room.map_or(0.0, |r| r.0);
        let sheet_above = if self.navigation.bars.sheet_above != (0.0, 0.0) {
            self.navigation.bars.sheet_above
        } else {
            (above, above)
        };
        self.set_bar_rooms(room, above, sheet_above)
    }

    /// Like [`Host::set_bar_room`], with a separate top room for routes whose
    /// header projects a supporting subtitle (LLP 1115.001 D11) and status-free
    /// heights for modal sheet route headers (LLP 1156.008.001 B5).
    pub fn set_bar_rooms(
        &mut self,
        room: Option<(f32, f32, f32)>,
        subtitled_above: f32,
        sheet_above: (f32, f32),
    ) -> Result<bool, String> {
        let subtitled_above = if room.is_some() { subtitled_above } else { 0.0 };
        let sheet_above = if room.is_some() {
            sheet_above
        } else {
            (0.0, 0.0)
        };
        if self.navigation.bars.room == room
            && self.navigation.bars.subtitled_above == subtitled_above
            && self.navigation.bars.sheet_above == sheet_above
        {
            return Ok(false);
        }
        self.navigation.bars.room = room;
        self.navigation.bars.subtitled_above = subtitled_above;
        self.navigation.bars.sheet_above = sheet_above;
        match self.project_bars() {
            true => self.layout().map(|_| true),
            false => Ok(false),
        }
    }

    /// The host places status items from now on (LLP 1133.025 D4): each
    /// `-exact-menu="status"` button takes no room in the page and is
    /// neither painted nor hit, as the Mac hides the button its status item
    /// stands for.
    pub fn place_status_items(&mut self) -> Result<(), String> {
        self.navigation.status_items = true;
        match self.project_bars() {
            true => self.layout().map(|_| ()),
            false => Ok(()),
        }
    }

    pub(crate) fn show_authored_popovers(&mut self, ids: Vec<ViewId>) -> Result<(), String> {
        self.navigation.shown_popovers = ids;
        self.project_bars();
        self.layout().map(|_| ())
    }

    /// Read the navigation root's bars from the tree as it now stands and
    /// tell the kernel what they cover; whether that changed (a layout is
    /// then owed, which a commit's own follows with).
    pub(crate) fn project_bars(&mut self) -> bool {
        let kernel = self.runner.kernel();
        let room = self.navigation.bars.room;
        let root = room
            .filter(|_| kernel.has_prop(PropId::NavigationBack))
            .and_then(|_| {
                kernel
                    .preorder_where(&self.runner.roots(), |_, props| {
                        props.str(PropId::NavigationBack).is_some()
                    })
                    .into_iter()
                    .next()
            });
        let mut wanted: BTreeMap<ViewId, HostCover> = BTreeMap::new();
        // Where a shell shows the top layer in windows of its own (D10), a
        // popover is never the page's: it takes no room there, as the web
        // gives a closed one none. In the page's flow it took its rows'
        // height, which Shelf's row menu took of the list above it.
        if self.navigation.top_layer && kernel.has_prop(PropId::Popover) {
            let popovers = kernel.preorder_where(&self.runner.roots(), |_, props| {
                props.str(PropId::Popover).is_some()
            });
            wanted.extend(
                popovers
                    .into_iter()
                    .filter(|id| !self.navigation.shown_popovers.contains(id))
                    .map(|id| (id, HostCover::Whole)),
            );
        }
        if self.navigation.status_items {
            let placed = exact_runner::desktop::buttons(&self.runner, "status");
            wanted.extend(placed.into_iter().map(|id| (id, HostCover::Whole)));
        }
        let (mut routes, mut tabs, mut stacks) = (Vec::new(), None, Vec::new());
        let (mut locals, mut bands) = (BTreeMap::new(), BTreeMap::new());
        if let (Some(root), Some((above, below, foot))) = (root, room) {
            let back = kernel
                .node(root)
                .and_then(|n| n.props.str(PropId::NavigationBack))
                .filter(|name| !name.is_empty());
            let pressed = |id: ViewId| self.runner.handlers_of(id).contains(&EventKind::Press);
            let (found, all) = crate::navigation::stacks(kernel, root);
            let platform_tabs = found.filter(|tabs| {
                kernel.node(tabs.tablist).is_some_and(|n| {
                    !(n.style.appearance == Appearance::None
                        && n.style.written.has(StyleId::Appearance))
                })
            });
            // A sidebar footer has no destination in a bottom bar, including when the bar is hidden.
            if let Some(footer) = platform_tabs
                .as_ref()
                .and_then(|tabs| tabs.footer.filter(|_| tabs.allows_sidebar(kernel, root)))
            {
                wanted.insert(footer, HostCover::Whole);
            }
            let found = platform_tabs.filter(|tabs| {
                kernel
                    .node(tabs.tablist)
                    .is_some_and(|n| n.style.display != Display::None)
            });
            let below = if found.is_some() { below } else { 0.0 };
            // A tablist may hold the root's panels: those, and their
            // routes, stay in the page.
            if let Some(tabs) = &found {
                for id in covered(kernel, tabs.tablist, &tabs.panels) {
                    wanted.insert(id, HostCover::Whole);
                }
            }
            let env = kernel.arena().env();
            let width = self.viewport().0;
            let (sheet_margin, _) = crate::presenter::sheet_span(width);
            let split = self.navigation.split.active.as_ref();
            let sides = |x: f32, end: f32| {
                (
                    (env.left - x.max(0.)).max(0.),
                    (env.right - (width - end).max(0.)).max(0.),
                )
            };
            if let Some((s, id)) = split.and_then(|s| Some((s, s.placeholder?))) {
                if let Some(n) = kernel.node(id) {
                    let x = s.pane().0 + n.frame.x;
                    let (left, right) = sides(x, x + n.frame.width);
                    if left > 0. || right > 0. {
                        wanted.insert(id, HostCover::Edges([0., right, 0., left]));
                    }
                }
            }
            for stack in &all {
                let kinds: Vec<Presented> = (stack.iter())
                    .map(|r| {
                        kernel
                            .node(*r)
                            .map_or(Presented::Pushed, |n| Presented::of(&n))
                    })
                    .collect();
                for (index, route) in stack.iter().enumerate() {
                    let Some(node) = kernel.node(*route) else {
                        continue;
                    };
                    if let Some(sheet) = sheet_of(&kinds, index) {
                        let modal = kernel.node(stack[sheet]).expect("a live sheet route");
                        let pushed = index > sheet;
                        let shape = kernel.header_shape(*route, back, pushed, &pressed);
                        let asked_none = node.props.str(PropId::NavigationBar) == Some("none");
                        let shows =
                            Bar::of(asked_none, shape.is_some(), pushed, false) == Bar::Header;
                        let mut bar_top = 0.0;
                        if let Some(shape) = shape.filter(|_| shows) {
                            let subtitle = kernel.header_subtitle(&shape);
                            bar_top = if subtitle.is_some() {
                                self.navigation.bars.sheet_above.1
                            } else {
                                self.navigation.bars.sheet_above.0
                            };
                            for id in lifted(kernel, &shape) {
                                wanted.insert(id, HostCover::Whole);
                            }
                            routes.push(RouteBar {
                                route: *route,
                                pushed,
                                shape,
                                subtitle,
                                sheet: true,
                            });
                        }
                        let cover = [
                            crate::presenter::sheet_handle(&modal) + bar_top,
                            (env.right - sheet_margin).max(0.0),
                            foot,
                            (env.left - sheet_margin).max(0.0),
                        ];
                        locals.insert(*route, cover);
                        bands.insert(*route, cover);
                        wanted.insert(*route, HostCover::Edges(cover));
                        continue;
                    }
                    // A presented route starts a stack of its own (LLP
                    // 1035.001 D4): it is not pushed, and its Back control
                    // is an item of its bar.
                    let presented = node.props.presentation().is_some();
                    let pushed = index > 0 && !presented;
                    let shape = kernel.header_shape(*route, back, pushed, &pressed);
                    let asked_none = node.props.str(PropId::NavigationBar) == Some("none");
                    // Android's Back is the system's, not a bar's button: a
                    // pushed route with no header of the bar's has no bar.
                    let shows = Bar::of(asked_none, shape.is_some(), pushed, false) == Bar::Header;
                    let mut top = 0.0;
                    if let Some(shape) = shape.filter(|_| shows) {
                        let subtitle = kernel.header_subtitle(&shape);
                        top = if subtitle.is_some() {
                            self.navigation.bars.subtitled_above
                        } else {
                            above
                        };
                        for id in lifted(kernel, &shape) {
                            wanted.insert(id, HostCover::Whole);
                        }
                        routes.push(RouteBar {
                            route: *route,
                            pushed,
                            shape,
                            subtitle,
                            sheet: false,
                        });
                    }
                    let frame = node.frame;
                    // A detail's frame is local to its pane. Other route frames are in the page.
                    let x = frame.x + split.filter(|s| s.block(*route)).map_or(0., |s| s.pane().0);
                    let (left, right) = sides(x, x + frame.width);
                    let cover = [top, right, below, left];
                    if cover != [0.0; 4] {
                        wanted.insert(*route, HostCover::Edges(cover));
                    }
                    // The page supplies the local sides used to position a route.
                    // Feeding its resulting overlap back into those lengths can
                    // move the route straight back under the cutout.
                    let band = [top.max(env.top), env.right, below.max(env.bottom), env.left];
                    bands.insert(*route, band);
                    if top > 0.0 || below > 0.0 {
                        locals.insert(*route, band);
                    }
                }
            }
            stacks = all;
            tabs = found;
        }
        // A split reserves the detail column on the list route's right. Apply both
        // claims together so changing a cutout cannot replace the column's cover.
        for (key, (id, split)) in &self.navigation.split.covers {
            if kernel.node_by_key(*key).is_none() {
                continue;
            }
            let cover = match (wanted.get(id), split) {
                (Some(HostCover::Edges(a)), HostCover::Edges(b)) => {
                    HostCover::Edges(std::array::from_fn(|i| a[i].max(b[i])))
                }
                (Some(HostCover::Whole), _) => HostCover::Whole,
                _ => *split,
            };
            wanted.insert(*id, cover);
        }
        let bars = &mut self.navigation.bars;
        (bars.root, bars.routes, bars.tabs, bars.stacks) = (root, routes, tabs, stacks);
        bars.bands = bands;
        let held_locals = std::mem::replace(&mut bars.locals, locals);
        let before = std::mem::replace(&mut bars.covers, wanted);
        self.navigation.lifted = (self.navigation.bars.covers.iter())
            .filter(|(_, cover)| **cover == HostCover::Whole)
            .map(|(id, _)| *id)
            .collect();
        // Against what the kernel holds, not what it was last told: a node
        // that went took its cover with it, and its id may be another's now.
        let kernel = self.runner.kernel_mut();
        let held = |kernel: &Kernel, id: ViewId| {
            let arena = kernel.arena();
            arena.slot_of(id).and_then(|slot| arena.cover(slot))
        };
        let mut changed = false;
        for id in before.keys() {
            if !self.navigation.bars.covers.contains_key(id) && held(kernel, *id).is_some() {
                changed |= kernel.set_host_cover(*id, None).is_ok();
            }
        }
        for (id, cover) in &self.navigation.bars.covers {
            if held(kernel, *id) != Some(*cover) {
                match kernel.set_host_cover(*id, Some(*cover)) {
                    Ok(()) => changed = true,
                    Err(e) => eprintln!("exact: bars: {e:?}"),
                }
            }
        }
        let locals = &self.navigation.bars.locals;
        let gone = held_locals.keys().filter(|id| !locals.contains_key(id));
        let told = gone.map(|id| (*id, None));
        let told = told.chain(locals.iter().map(|(id, insets)| (*id, Some(*insets))));
        for (id, insets) in told.collect::<Vec<_>>() {
            // A node gone took its insets with it
            if kernel.node(id).is_some() {
                changed |= kernel.set_local_insets(id, insets).unwrap_or(false);
            }
        }
        changed
    }
}
