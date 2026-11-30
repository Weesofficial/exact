//! What a shell answers its platform's accessibility services with (LLP
//! 1115.001 D13). Android's reader has one view, and what is in it is
//! painted, so TalkBack sees nothing unless the reader's view answers for
//! it: an `AccessibilityNodeProvider` whose virtual nodes are these
//! (`host/android/canvas`, `Access.kt`). The Windows and Wayland shells
//! publish the same elements through AccessKit (LLP 1115.004 D11).
//!
//! **Nothing is built until the shell asks.** The tree is made in
//! [`Presenter::reader_access`], which the reader calls only while an
//! accessibility service is on. It is made again only when a commit, a
//! paint, a scroll, a bar or the top layer moved on since the last one, and
//! told only when it differs from what was last told.
//! Detached menus retain their presented data for the native window's first
//! query and build nodes only when requested.
//!
//! **What a node is.** From the kernel's tree, as the Apple hosts read it
//! (`Accessibility.swift`): a pressable is one element named by its label,
//! else its words (those of a control inside it are that control's); a
//! control is its platform kind with its state; a text outside any of them
//! is itself, a heading where its role says so; an image is one only where
//! it is named; a scroll container that scrolls holds what is in it; a
//! `tablist` holds its tabs; a table holds its caption and rows, a row its
//! cells, and a description list its terms and descriptions; a live region
//! is kept so that its change is spoken. Everything else is no node, and
//! its children stand under the node above. What is hidden, inert,
//! `aria-hidden`, off route or outside its scrollport is left out.
//!
//! **Where the bars and the top layer are.** A header the top app bar
//! replaced and the root `tablist` the navigation bar replaced are not in
//! the page (`bars.rs`): their nodes are read from the bars, first and
//! last, so the order is bar, content, navigation bar. While a surface of
//! the top layer is open (`top.rs`) the tree is that surface alone, in its
//! own window's space: the page under it cannot be reached. While a
//! select's menu is open the tree is that select and the menu's listbox
//! (`access/menu.rs`).
//!
//! **Identity** ([`identity`]) is what a platform keeps its place by, so it
//! must outlive a commit, a scroll, and a row that leaves and returns. A
//! node's is its view id, which the runner keeps while the view lives.
//! Under a list's row it is derived from the list's own identity, the
//! row's item key and the node's place in the row, since a row's views are
//! given to another item when it scrolls away (LLP 1078).
//!
//! **A hosted text field** is the reader's own view (D8) and reports
//! itself: its node here says only where it stands in the order and what
//! its author named it.
mod actions;
mod menu;
mod scroll;
pub use scroll::NodeRange;
mod surface;
mod walk;

pub use surface::PopupAccess;

use super::requests::string;
use super::scrollers::Scroller;
use super::top::shape::{Entry, Plan};
use super::*;
use exact_kernel::{ControlKind, Direction, Display, Kernel, NodeRef, StyleId};
use std::collections::BTreeSet;

/// What a node is, as the reader maps it to a class TalkBack knows.
pub mod role {
    /// A container with no role of its own.
    pub const GROUP: i32 = 0;
    /// Text.
    pub const TEXT: i32 = 1;
    /// A heading.
    pub const HEADING: i32 = 2;
    /// A button.
    pub const BUTTON: i32 = 3;
    /// A link.
    pub const LINK: i32 = 4;
    /// A checkbox.
    pub const CHECKBOX: i32 = 5;
    /// A switch.
    pub const SWITCH: i32 = 6;
    /// A radio button.
    pub const RADIO: i32 = 7;
    /// A slider: a range a person sets.
    pub const SLIDER: i32 = 8;
    /// A named image.
    pub const IMAGE: i32 = 9;
    /// A tab of a `tablist`, or a destination of the navigation bar.
    pub const TAB: i32 = 10;
    /// A scroll container.
    pub const SCROLLER: i32 = 11;
    /// Progress: a range a person only reads, or one with no value.
    pub const PROGRESS: i32 = 12;
    /// A text field the presenter paints.
    pub const EDIT: i32 = 13;
    /// A text field the shell hosts: its own view stands here.
    pub const FIELD: i32 = 14;
    /// A `tablist`, or the navigation bar.
    pub const TABLIST: i32 = 15;
    /// A `select`.
    pub const DROPDOWN: i32 = 16;
    /// A button that stays pressed (`aria-pressed`).
    pub const TOGGLE: i32 = 17;
    /// The top app bar's Up arrow, which the platform names.
    pub const UP: i32 = 18;
    /// A `table` (LLP 1153 D7.3): ARIA's `table`.
    pub const TABLE: i32 = 19;
    /// A table's `tr`: ARIA's `row`. A row group is no node.
    pub const ROW: i32 = 20;
    /// A `td`: ARIA's `cell`.
    pub const CELL: i32 = 21;
    /// A `th` heading its column (`scope="col"`, or none): `columnheader`.
    pub const COLUMN_HEADER: i32 = 22;
    /// A `th` heading its row (`scope="row"`): `rowheader`.
    pub const ROW_HEADER: i32 = 23;
    /// A table's `caption`: ARIA's `caption`.
    pub const CAPTION: i32 = 24;
    /// A `dl`, which HTML-AAM maps to a description list.
    pub const DESCRIPTION_LIST: i32 = 25;
    /// A `dt`: ARIA's `term`.
    pub const TERM: i32 = 26;
    /// A `dd`: ARIA's `definition`.
    pub const DEFINITION: i32 = 27;
    /// An open `select`'s menu: ARIA's `listbox`, under its dropdown.
    pub const LIST_BOX: i32 = 28;
    /// A row of an open `select`'s menu: ARIA's `option`.
    pub const OPTION: i32 = 29;
    /// A drawn `spinbutton`: a number a person steps up and down.
    pub const SPIN_BUTTON: i32 = 30;
    /// A `video` or `audio`, named by its author: where a reader hosts
    /// its player's controller, the controller's own view stands here.
    pub const MEDIA: i32 = 31;
    /// A static `list` (`role="list"`, `ul`, `ol`).
    pub const LIST: i32 = 32;
    /// An item of a static list (`role="listitem"`, `li`).
    pub const LIST_ITEM: i32 = 33;
    /// A dialog identified by its author.
    pub const DIALOG: i32 = 34;
    /// A dialog requiring a response to an alert.
    pub const ALERT_DIALOG: i32 = 35;
}

/// A node's flags.
pub mod flag {
    /// A press does something.
    pub const CLICK: i32 = 1;
    /// A held press opens a context menu.
    pub const LONG_CLICK: i32 = 1 << 1;
    /// It has a checked state.
    pub const CHECKABLE: i32 = 1 << 2;
    /// It is checked, on or pressed.
    pub const CHECKED: i32 = 1 << 3;
    /// It is selected.
    pub const SELECTED: i32 = 1 << 4;
    /// It is disabled, or says it is (`aria-disabled`).
    pub const DISABLED: i32 = 1 << 5;
    /// It says whether it is expanded.
    pub const EXPANDABLE: i32 = 1 << 6;
    /// It is expanded.
    pub const EXPANDED: i32 = 1 << 7;
    /// A scroller has more after what shows; a range can go up.
    pub const FORWARD: i32 = 1 << 8;
    /// A scroller has more before what shows; a range can go down.
    pub const BACKWARD: i32 = 1 << 9;
    /// A scroller that scrolls sideways.
    pub const SIDEWAYS: i32 = 1 << 10;
    /// A live region whose change is spoken when the speech is free.
    pub const POLITE: i32 = 1 << 11;
    /// A live region whose change is spoken at once.
    pub const ASSERTIVE: i32 = 1 << 12;
    /// Its range's three numbers mean something.
    pub const RANGE: i32 = 1 << 13;
    /// A range takes a value set to it ([`act::SET`]): a native range. A
    /// drawn one only steps, by its author's keys.
    pub const SETTABLE: i32 = 1 << 14;
    /// The dialog makes the rest of the page inert.
    pub const MODAL: i32 = 1 << 15;
    /// A held press lifts a drag out of the app (LLP 1094.000 D9).
    pub const DRAG: i32 = 1 << 16;
    /// An authored tabindex makes the element a keyboard focus target.
    pub const FOCUSABLE: i32 = 1 << 17;
    /// An explicit `aria-live="off"` on this node or a transparent ancestor.
    pub const LIVE_OFF: i32 = 1 << 18;
}

/// What changed of a node since the last statement.
pub mod change {
    /// Its children, or where they are.
    pub const SUBTREE: i32 = 1;
    /// Its name or its value.
    pub const TEXT: i32 = 1 << 1;
    /// Its state.
    pub const STATE: i32 = 1 << 2;
    /// A scroller moved.
    pub const SCROLLED: i32 = 1 << 3;
    /// A live region changed, or an alert appeared: it is spoken.
    pub const LIVE: i32 = 1 << 4;
}

/// What a service asks of a node ([`Presenter::access_act`]).
pub mod act {
    /// Press it.
    pub const CLICK: i32 = 1;
    /// Hold it: its context menu.
    pub const LONG_CLICK: i32 = 2;
    /// Scroll a scroller on, or step a range up.
    pub const FORWARD: i32 = 3;
    /// Scroll a scroller back, or step a range down.
    pub const BACKWARD: i32 = 4;
    /// Set a range to the value given.
    pub const SET: i32 = 5;
    /// Start its drag out of the app.
    pub const DRAG: i32 = 6;
}

/// The Up arrow, an alert's headline and its supporting text stand for no
/// view: their identities are these.
const UP: i32 = 0x7fff_0001;
const HEADLINE: i32 = 0x7fff_0002;
const SUPPORTING: i32 = 0x7fff_0003;
/// The page itself, where the document scrolls and no scroller holds it.
const PAGE_NODE: i32 = 0x7fff_0004;
/// Identities under a list's row start here; a view's own is below it.
const ROWED: i32 = 0x4000_0000;
/// More changes than this are told as one, of the whole tree.
const MOST_CHANGES: usize = 12;

/// One node of the tree, in the order a person reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Its identity ([`identity`]): never 0.
    pub id: i32,
    /// The identity of the node it stands under; 0 for the shell's view.
    pub parent: i32,
    /// The kernel's view it stands for; 0 for the Up arrow and an alert's
    /// words.
    pub view: ViewId,
    /// What it is ([`role`]).
    pub role: i32,
    /// Its flags ([`flag`]).
    pub flags: i32,
    /// Where it shows, in points: in the window for the page and the bars,
    /// in its own window for a surface of the top layer.
    pub rect: [f32; 4],
    /// The control's value range or the container's scroll offsets.
    pub range: NodeRange,
    /// Its place among its kind, from 1, and how many they are (a tab, a
    /// list's row); for a `tablist`, 0 and how many tabs. 0 and 0: none.
    pub set: (i32, i32),
    /// Where a table's row or cell stands in it (LLP 1153 D7.3), from 1:
    /// its first row, the rows it covers, its first column, the columns it
    /// covers; for a table, 0, its rows, 0 and its columns. 0s: none.
    pub grid: [i32; 4],
    /// Its accessible name.
    pub name: String,
    /// Its value: a range's text, a `select`'s choice, a painted field's
    /// text; for a hosted field, its placeholder.
    pub value: String,
    /// Its description (`aria-description`, `aria-describedby`).
    pub hint: String,
    /// The authored owner, including when a grouped row lends its click to a switch.
    pub action_owner: ViewId,
    /// Actions on other elements, in authored order, with their accessible names.
    pub actions: Vec<(ViewId, String)>,
}

/// What the presenter keeps of the tree its shell was told.
#[derive(Default)]
pub(super) struct State {
    /// What the last tree was built from: nothing is built while it stands.
    key: Option<Key>,
    /// The last tree told, which surface it was (0: the page), its pane,
    /// and the display scale its boxes were scaled to.
    nodes: Vec<Node>,
    host: u32,
    pane: (i32, String),
    scale: u32,
    told: bool,
    /// The page's tree and its route while a surface's is the tree told:
    /// what a live region of the page came to say meanwhile is spoken when
    /// the page is told again.
    page: Option<(Vec<Node>, i32)>,
    /// Counts the statements.
    serial: u32,
}

/// What a tree is built from, cheaply: when none of it moved, the tree
/// stands.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    epoch: u64,
    boxes: u64,
    scroll: Vec<(ViewId, i32, i32)>,
    page: (i32, i32),
    surface: Option<(u32, u32)>,
    bars: u32,
    frame: [i32; 4],
    menu: Option<(ViewId, u32)>,
    scale: u32,
}

fn fnv(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

const FNV: u64 = 0xcbf2_9ce4_8422_2325;

/// A row's hash: its list's identity and its item's key.
fn row_hash(list: i32, key: &str) -> u64 {
    fnv(fnv(fnv(FNV, &list.to_le_bytes()), key.as_bytes()), &[0xff])
}

/// The identity a hash under a row folds to.
fn rowed(hash: u64) -> i32 {
    ROWED + ((hash ^ (hash >> 32)) % 0x3ff0_0000) as i32
}

/// The accessibility id is the live view id outside a list. Under a recycled
/// row it hashes the list’s identity, the item key and the child indices from
/// the row to this view, so the same item keeps its id when it returns.
pub fn identity(kernel: &Kernel, view: ViewId) -> i32 {
    let mut path: Vec<u32> = Vec::new();
    let mut at = view;
    while let Some(node) = kernel.node(at) {
        let key = node.props.str(PropId::ListItemKey);
        if let Some(key) = key.filter(|key| !key.is_empty()) {
            let list = node.parent.map_or(0, |list| identity(kernel, list));
            let mut hash = row_hash(list, key);
            for index in path.iter().rev() {
                hash = fnv(hash, &index.to_le_bytes());
            }
            return rowed(hash);
        }
        let Some(parent) = node.parent else { break };
        let siblings = kernel.node(parent).map(|p| p.children());
        let index = siblings.and_then(|s| s.iter().position(|child| *child == at));
        path.push(index.unwrap_or(0) as u32);
        at = parent;
    }
    (view & 0x3fff_ffff) as i32
}

fn intersect(a: Rect4, b: Rect4) -> Option<Rect4> {
    let (x0, y0) = (a.0.max(b.0), a.1.max(b.1));
    let (x1, y1) = ((a.0 + a.2).min(b.0 + b.2), (a.1 + a.3).min(b.1 + b.3));
    (x1 - x0 > 0.5 && y1 - y0 > 0.5).then_some((x0, y0, x1 - x0, y1 - y0))
}

fn number(text: Option<&str>) -> Option<f32> {
    text.and_then(|t| t.trim().parse::<f32>().ok())
        .filter(|n| n.is_finite())
}

/// What the walk carries down the tree.
#[derive(Clone, Copy)]
struct Scope {
    /// The identity of the node above.
    parent: i32,
    /// The identity hash under a list's row.
    hash: Option<u64>,
    /// How far what shows here has moved since it was painted: a scroller
    /// the shell moved by itself is painted a moment later.
    shift: (f32, f32),
    /// What shows of the page here, in the viewport.
    clip: Rect4,
    /// Inside a pressable: words here are its name, not nodes.
    inside: bool,
    /// The nearest `aria-disabled` said above.
    disabled: bool,
    live: i32,
}

/// A tree being built.
#[derive(Default)]
struct Build {
    out: Vec<Node>,
    used: BTreeSet<i32>,
    /// Painted boxes by view: the box, its clip, and a scroller's offset as
    /// painted.
    boxes: BTreeMap<ViewId, PaintedBox>,
    /// The page's place in the window.
    origin: (f32, f32),
    /// A row's place, waiting for the first node emitted in its subtree.
    item: (i32, i32),
    /// How far each list scrolls, read once.
    limits: BTreeMap<ViewId, f32>,
    /// Open popovers' roots, which the page's walk passes over.
    top: Vec<ViewId>,
}

#[derive(Clone)]
struct BarNodeInfo {
    id: i32,
    disabled: bool,
    hint: String,
    actions: Vec<(ViewId, String)>,
}

impl Build {
    /// An identity no node of this tree has yet: `id`, or the next free.
    fn unique(&mut self, mut id: i32) -> i32 {
        while id <= 0 || !self.used.insert(id) {
            id = if id >= 0x7ffe_ffff { ROWED } else { id + 1 };
        }
        id
    }
}

impl<D: DataSource> Presenter<D> {
    /// Add a visible node and return its identity.
    #[allow(clippy::too_many_arguments)]
    fn access_emit(
        &self,
        b: &mut Build,
        scope: &Scope,
        node: &NodeRef<'_>,
        role: i32,
        mut flags: i32,
        range: impl Into<NodeRange>,
        words: impl FnOnce() -> Option<(String, String)>,
    ) -> Option<i32> {
        let kernel = self.host.kernel();
        if !self.display.allows(kernel, node.id) || !crate::paint::paints(kernel, node.id, None) {
            return None;
        }
        let painted = b
            .boxes
            .get(&node.id)
            .cloned()
            .or_else(|| self.inline_box(node.id))?;
        let rect = (
            painted.rect.0 + scope.shift.0,
            painted.rect.1 + scope.shift.1,
            painted.rect.2,
            painted.rect.3,
        );
        let shows = intersect(rect, scope.clip)
            .or_else(|| walk::empty_bounds(rect, scope.clip, node, role, scope.live))?;
        let (name, value) = words()?;
        let id = b.unique(match scope.hash {
            Some(hash) => rowed(hash),
            None => (node.id & 0x3fff_ffff) as i32,
        });
        if Self::drags(node) && self.lifts() {
            flags |= flag::DRAG;
        }
        if node.props.bool(PropId::Disabled) == Some(true) {
            flags = (flags | flag::DISABLED) & !(flag::CLICK | flag::LONG_CLICK | flag::DRAG);
        } else if scope.disabled {
            flags |= flag::DISABLED;
        }
        if node.props.get(PropId::TabIndex).is_some() && self.focusable(node.id) {
            flags |= flag::FOCUSABLE;
        }
        flags |= scope.live;
        b.out.push(Node {
            id,
            parent: scope.parent,
            view: node.id,
            role,
            flags,
            rect: [shows.0 + b.origin.0, shows.1 + b.origin.1, shows.2, shows.3],
            range: range.into(),
            set: std::mem::take(&mut b.item),
            grid: [0; 4],
            name,
            value,
            hint: self.access_hint(node),
            action_owner: node.id,
            actions: self.access_actions(node),
        });
        Some(id)
    }

    /// A control's node: its platform kind and its state.
    fn access_control(
        &self,
        node: &NodeRef<'_>,
        kind: ControlKind,
    ) -> (i32, i32, [f32; 3], String) {
        let checked = (node.props.bool(PropId::Checked))
            .or_else(|| self.controls.get(&node.id).copied())
            .unwrap_or(false);
        let check = flag::CLICK | flag::CHECKABLE | if checked { flag::CHECKED } else { 0 };
        let chosen = self.chosen.get(&node.id);
        let choice = crate::paint::control::choice(node, chosen);
        let value = || {
            choice
                .or(node.props.str(PropId::Value))
                .unwrap_or_default()
                .to_string()
        };
        match kind {
            ControlKind::Checkbox => (role::CHECKBOX, check, [0.0; 3], String::new()),
            ControlKind::Switch => (role::SWITCH, check, [0.0; 3], String::new()),
            ControlKind::Radio => (role::RADIO, check, [0.0; 3], String::new()),
            ControlKind::Range => {
                let range = exact_kernel::Range::of(node.props);
                let now = (choice.and_then(|c| number(Some(c))).map(f64::from))
                    .map_or_else(|| range.shown(node.props), |v| range.sanitize(v));
                let mut flags = flag::RANGE | flag::SETTABLE;
                if now < range.max {
                    flags |= flag::FORWARD;
                }
                if now > range.min {
                    flags |= flag::BACKWARD;
                }
                let text = node.props.str(PropId::AccessibilityValueText);
                (
                    role::SLIDER,
                    flags,
                    [range.min as f32, range.max as f32, now as f32],
                    text.unwrap_or_default().to_string(),
                )
            }
            ControlKind::ProgressBar => {
                let progress = exact_kernel::Progress::of(node.props);
                let range = [0.0, progress.max as f32, progress.value as f32];
                (role::PROGRESS, flag::RANGE, range, String::new())
            }
            ControlKind::Progress => (role::PROGRESS, 0, [0.0; 3], String::new()),
            ControlKind::Select => {
                let shown = self.host.kernel().select_chosen(node.id);
                let label = shown.map(|c| c.label).unwrap_or_else(value);
                let mut flags = flag::CLICK | flag::EXPANDABLE;
                if self.menu == Some(node.id) || self.select_surface() == Some(node.id) {
                    flags |= flag::EXPANDED;
                }
                (role::DROPDOWN, flags, [0.0; 3], label)
            }
            _ => (role::BUTTON, flag::CLICK, [0.0; 3], value()),
        }
    }

    /// A pressable's role and state, by its ARIA role.
    fn access_pressed(&self, node: &NodeRef<'_>) -> (i32, i32) {
        let aria = node.props.str(PropId::AccessibilityRole);
        let checked = node.props.bool(PropId::AccessibilityChecked) == Some(true);
        let check = flag::CHECKABLE | if checked { flag::CHECKED } else { 0 };
        let pressed = node.props.str(PropId::AccessibilityPressed);
        let (role, mut flags) = match aria {
            Some("checkbox" | "menuitemcheckbox") => (role::CHECKBOX, check),
            Some("switch") => (role::SWITCH, check),
            Some("radio" | "menuitemradio") => (role::RADIO, check),
            Some("tab") => (role::TAB, 0),
            Some("link") => (role::LINK, 0),
            Some("article" | "group") => (role::GROUP, 0),
            None | Some("button") if matches!(pressed, Some("true" | "false" | "mixed")) => {
                let on = if pressed == Some("true") {
                    flag::CHECKED
                } else {
                    0
                };
                (role::TOGGLE, flag::CHECKABLE | on)
            }
            _ if node.props.link().is_some() => (role::LINK, 0),
            _ => (role::BUTTON, 0),
        };
        flags |= flag::CLICK;
        if node.props.bool(PropId::AccessibilitySelected) == Some(true) {
            flags |= flag::SELECTED;
        }
        if let Some(expanded) = node.props.bool(PropId::AccessibilityExpanded) {
            flags |= flag::EXPANDABLE | if expanded { flag::EXPANDED } else { 0 };
        }
        (role, flags | self.access_menu_flag(node))
    }

    /// [`flag::LONG_CLICK`] for a node a held press opens a menu on.
    pub(super) fn access_menu_flag(&self, node: &NodeRef<'_>) -> i32 {
        let menu = node.props.str(PropId::ContextPopover);
        let opens = menu.is_some_and(|name| !name.is_empty())
            || (self.host.runner().handlers_of(node.id)).contains(&EventKind::Contextmenu);
        if opens {
            flag::LONG_CLICK
        } else {
            0
        }
    }

    /// A node a bar stands for, at `rect` in the bar at `frame`.
    #[allow(clippy::too_many_arguments)]
    fn access_bar_node(
        &self,
        b: &mut Build,
        view: ViewId,
        parent: i32,
        role: i32,
        flags: i32,
        name: String,
        (rect, frame): (Rect4, [f32; 4]),
    ) -> i32 {
        b.bar_node(
            view,
            parent,
            role,
            flags,
            name,
            [frame[0] + rect.0, frame[1] + rect.1, rect.2, rect.3],
            self.access_bar_info(view),
        )
    }

    fn access_bar_info(&self, view: ViewId) -> BarNodeInfo {
        let kernel = self.host.kernel();
        let node = kernel.node(view);
        let disabled = node.as_ref().is_some_and(|n| {
            let mut at = Some(n.id);
            let mut disabled = None;
            while let (None, Some(id)) = (disabled, at) {
                let node = kernel.node(id);
                disabled = node
                    .as_ref()
                    .and_then(|n| n.props.bool(PropId::AccessibilityDisabled));
                at = node.and_then(|n| n.parent);
            }
            disabled.unwrap_or(false)
        });
        BarNodeInfo {
            id: if view == 0 {
                UP
            } else {
                identity(kernel, view)
            },
            disabled,
            actions: node
                .as_ref()
                .map(|n| self.access_actions(n))
                .unwrap_or_default(),
            hint: node.map(|n| self.access_hint(&n)).unwrap_or_default(),
        }
    }

    fn access_top_bar(
        &self,
        b: &mut Build,
        plan: &bars::Top,
        frame: [f32; 4],
        targets: &[bars::Target],
        texts: &[(ViewId, Rect4)],
    ) {
        let target = |what: bars::What| targets.iter().find(|t| t.what == what).copied();
        let enabled = |on: bool| if on { flag::CLICK } else { flag::DISABLED };
        if let Some(up) = target(bars::What::Up).filter(|_| plan.up) {
            let place = (up.rect, frame);
            self.access_bar_node(b, 0, 0, role::UP, flag::CLICK, String::new(), place);
        }
        let button = |this: &Self, b: &mut Build, item: &bars::Button| {
            if let Some(t) = target(bars::What::Item(item.node)) {
                let name = (this.host.kernel().node(item.node))
                    .map(|n| this.access_name(&n))
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| item.title.clone());
                let place = (t.rect, frame);
                let flags = enabled(item.enabled);
                this.access_bar_node(b, item.node, 0, role::BUTTON, flags, name, place);
            }
        };
        for item in &plan.leading {
            button(self, b, item);
        }
        if let Some((heading, rect)) = texts.iter().find(|(node, _)| Some(*node) == plan.heading) {
            let place = (*rect, frame);
            let title = plan.title.clone();
            self.access_bar_node(b, *heading, 0, role::HEADING, 0, title, place);
        }
        if let Some((sub_node, rect)) = texts
            .iter()
            .find(|(node, _)| Some(*node) == plan.subtitle_node)
        {
            if !self.bar_node_aria_hidden(*sub_node, plan.heading)
                && !self.host.authored_visibility(*sub_node).1
            {
                let label = self
                    .host
                    .kernel()
                    .node(*sub_node)
                    .map(|n| self.access_name(&n))
                    .unwrap_or_default();
                if !label.trim().is_empty() {
                    self.access_bar_node(b, *sub_node, 0, role::TEXT, 0, label, (*rect, frame));
                }
            }
        }
        for item in &plan.trailing {
            button(self, b, item);
        }
    }

    /// The top app bar's nodes: the Up arrow, the leading buttons, the
    /// title as a heading, the trailing buttons. And the pane: the route
    /// and its title.
    fn access_top(&mut self, b: &mut Build) -> (i32, String) {
        // Under a sheet the page's bars are inert behind the scrim; if the sheet
        // route has its own projected header bar (LLP 1156.008.001 B5), expose
        // its nodes here, else title the sheet pane by its first heading.
        if let Some((route, _)) = self.top_sheet() {
            if let Some((plan, frame, targets, texts)) = self.sheet_bar_access() {
                self.access_top_bar(b, &plan, frame, &targets, &texts);
                return (identity(self.host.kernel(), route), plan.title);
            }
            let kernel = self.host.kernel();
            let role = |props: &exact_kernel::PropList| {
                props.str(PropId::AccessibilityRole) == Some("heading")
            };
            let title = (kernel
                .preorder_where(&[route], |_, props| role(props))
                .first())
            .and_then(|heading| kernel.bar_text(*heading))
            .or_else(|| kernel.node(route).and_then(|n| self.access_label(&n)))
            .unwrap_or_default();
            return (identity(kernel, route), title);
        }
        let (top, _) = self.bar_plans();
        let Some(plan) = top.cloned() else {
            return (0, String::new());
        };
        let (bar, _) = self.bars();
        let Some(bar) = bar else {
            return (0, String::new());
        };
        let (frame, targets, texts) = (bar.frame, bar.targets.to_vec(), bar.texts);
        self.access_top_bar(b, &plan, frame, &targets, &texts);
        (identity(self.host.kernel(), plan.route), plan.title)
    }

    fn bar_node_aria_hidden(&self, view: ViewId, heading: Option<ViewId>) -> bool {
        let kernel = self.host.kernel();
        let holds_heading = |ancestor: ViewId| {
            let Some(mut cur) = heading else {
                return false;
            };
            loop {
                if cur == ancestor {
                    return true;
                }
                let Some(parent) = kernel.node(cur).and_then(|n| n.parent) else {
                    return false;
                };
                cur = parent;
            }
        };
        let mut at = Some(view);
        while let Some(id) = at {
            if holds_heading(id) {
                break;
            }
            let Some(node) = kernel.node(id) else {
                break;
            };
            if node.props.bool(PropId::AccessibilityElementsHidden) == Some(true) {
                return true;
            }
            at = node.parent;
        }
        false
    }

    /// The navigation bar's nodes: the bar, and its destinations in it.
    fn access_bottom(&mut self, b: &mut Build) {
        if self.sheet_open() {
            return;
        }
        let (_, bottom) = self.bar_plans();
        let Some(plan) = bottom.cloned() else { return };
        let (_, bar) = self.bars();
        let Some(bar) = bar else { return };
        let (frame, targets) = (bar.frame, bar.targets.to_vec());
        let whole = ((0.0, 0.0, frame[2], frame[3]), frame);
        let label = (self.host.kernel().node(plan.tablist))
            .and_then(|n| self.access_label(&n))
            .unwrap_or_default();
        let list = self.access_bar_node(b, plan.tablist, 0, role::TABLIST, 0, label, whole);
        for tab in &plan.tabs {
            let Some(t) = targets.iter().find(|t| t.what == bars::What::Tab(tab.node)) else {
                continue;
            };
            let name = (self.host.kernel().node(tab.node))
                .and_then(|n| self.access_label(&n))
                .unwrap_or_else(|| tab.label.clone());
            let mut flags = if tab.enabled {
                flag::CLICK
            } else {
                flag::DISABLED
            };
            if tab.selected {
                flags |= flag::SELECTED;
            }
            self.access_bar_node(b, tab.node, list, role::TAB, flags, name, (t.rect, frame));
        }
    }

    /// Each `tablist`'s tabs and each description list's terms are counted
    /// and placed among themselves; each table's rows and cells are placed
    /// where the kernel's table placed them, when that table is the one
    /// above them here.
    fn access_sets(&self, nodes: &mut [Node]) {
        let lists: Vec<(i32, i32)> = (nodes.iter())
            .filter_map(|n| match n.role {
                role::TABLIST => Some((n.id, role::TAB)),
                role::DESCRIPTION_LIST => Some((n.id, role::TERM)),
                role::LIST => Some((n.id, role::LIST_ITEM)),
                _ => None,
            })
            .collect();
        for (list, item) in lists {
            let count = (nodes.iter())
                .filter(|n| n.parent == list && n.role == item)
                .count() as i32;
            let mut at = 0;
            for node in nodes.iter_mut() {
                if node.id == list {
                    node.set = (0, count);
                } else if node.parent == list && node.role == item {
                    at += 1;
                    node.set = (at, count);
                }
            }
        }
        self.access_tables(nodes);
    }

    /// Each table's size, and each of its rows' and cells' place.
    fn access_tables(&self, nodes: &mut [Node]) {
        let kernel = self.host.kernel();
        let index: BTreeMap<i32, usize> =
            (nodes.iter().enumerate()).map(|(i, n)| (n.id, i)).collect();
        for i in 0..nodes.len() {
            let n = &nodes[i];
            let grid = match n.role {
                role::TABLE => kernel
                    .table_size(n.view)
                    .map(|(rows, columns)| [0, rows as i32, 0, columns as i32]),
                role::ROW | role::CELL | role::COLUMN_HEADER | role::ROW_HEADER => {
                    let mut above = index.get(&n.parent).map(|i| &nodes[*i]);
                    while let Some(a) = above.filter(|a| a.role != role::TABLE) {
                        above = index.get(&a.parent).map(|i| &nodes[*i]);
                    }
                    kernel
                        .table_place(n.view)
                        .filter(|p| above.is_some_and(|t| t.view == p.table))
                        .map(|p| [p.row + 1, p.rows, p.column + 1, p.columns].map(|v| v as i32))
                }
                _ => None,
            };
            if let Some(grid) = grid {
                nodes[i].grid = grid;
            }
        }
    }

    /// What the tree is built from, read cheaply.
    fn access_key(&mut self, scale: u32) -> Key {
        let ten = |v: f32| (v * 10.0).round() as i32;
        let surface = self.surface().map(|s| (s.serial, s.revision));
        let bars = self.bars_revision();
        Key {
            epoch: self.host.kernel().epoch(),
            boxes: self.boxes_serial,
            scroll: (self.scroll.iter())
                .map(|(id, at)| (*id, ten(at.0), ten(at.1)))
                .collect(),
            page: (ten(self.page.0), ten(self.page.1)),
            surface,
            bars,
            frame: self.chrome().frame.map(ten),
            menu: (self.menu).map(|id| (id, self.menu_scroll.to_bits())),
            scale,
        }
    }

    /// The tree as it now stands: its nodes in reading order, which
    /// surface's window they are in (0: the page's), and the pane (the
    /// route that shows and its title).
    pub fn access_tree(&mut self) -> (Vec<Node>, u32, (i32, String)) {
        self.boxes();
        let frame = self.chrome().frame;
        let mut b = Build {
            out: Vec::new(),
            used: BTreeSet::new(),
            boxes: self.boxes.iter().map(|b| (b.id, b.clone())).collect(),
            origin: (frame[0], frame[1]),
            item: (0, 0),
            limits: self.collection_scroll_limits(),
            top: Vec::new(),
        };
        // A modal box is the whole tree; under a popover the page is live.
        if let Some(root) = self.alert_root().filter(|_| self.alert_inert()) {
            let viewport = (0., 0., self.viewport.0, self.viewport.1);
            self.access_walk(
                &mut b,
                root,
                Scope {
                    parent: 0,
                    hash: None,
                    shift: (0., 0.),
                    clip: viewport,
                    inside: false,
                    disabled: false,
                    live: 0,
                },
            );
            self.access_menu(&mut b);
            self.access_sets(&mut b.out);
            return (b.out, 0, (0, String::new()));
        }
        if self.page_inert() {
            let serial = self.access_surface(&mut b);
            return (b.out, serial, (0, String::new()));
        }
        let pane = self.access_top(&mut b);
        let page = self.page_scroller();
        let viewport = (0.0, 0.0, page.port[2], page.port[3]);
        let mut scope = Scope {
            parent: 0,
            hash: None,
            shift: (0.0, 0.0),
            clip: viewport,
            inside: false,
            disabled: false,
            live: 0,
        };
        if page.axes.0 || page.axes.1 {
            // The page itself scrolls: it is the scroller everything is in.
            let (flags, range) = Self::access_scroll(&page);
            let id = b.unique(PAGE_NODE);
            b.out.push(Node {
                id,
                parent: 0,
                view: 0,
                role: role::SCROLLER,
                flags,
                rect: [frame[0], frame[1], page.port[2], page.port[3]],
                range,
                set: (0, 0),
                grid: [0; 4],
                name: String::new(),
                value: String::new(),
                hint: String::new(),
                action_owner: 0,
                actions: Vec::new(),
            });
            scope.parent = id;
        }
        b.top = self.alert_roots();
        for root in self.host.runner().roots() {
            self.access_walk(&mut b, root, scope);
        }
        for top in std::mem::take(&mut b.top) {
            scope.parent = 0;
            scope.shift = (0., 0.);
            scope.clip = (0., 0., self.viewport.0, self.viewport.1);
            self.access_walk(&mut b, top, scope);
        }
        self.access_bottom(&mut b);
        self.access_menu(&mut b);
        self.access_sets(&mut b.out);
        (b.out, 0, pane)
    }

    /// What changed between the tree last told and `now`, least first: for
    /// each changed node its identity and what of it changed
    /// ([`change`]), and for a scroller that moved, how far. A node whose
    /// children came, went or moved is one change, of its subtree; what is
    /// under such a node is not told apart, but for a live region, whose
    /// change is spoken, and a node that became selected or checked or
    /// stopped being so, whose state a service says.
    fn access_changes(before: &[Node], now: &[Node], new_pane: bool) -> Vec<(i32, i32, f32, f32)> {
        let old: BTreeMap<i32, &Node> = before.iter().map(|n| (n.id, n)).collect();
        let new: BTreeMap<i32, &Node> = now.iter().map(|n| (n.id, n)).collect();
        let children = |nodes: &[Node]| {
            let mut under: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
            for node in nodes {
                under.entry(node.parent).or_default().push(node.id);
            }
            under
        };
        let (were, are) = (children(before), children(now));
        let new = &new;
        let mut changed: BTreeMap<i32, (i32, f32, f32)> = BTreeMap::new();
        fn mark(changed: &mut BTreeMap<i32, (i32, f32, f32)>, id: i32, what: i32) {
            changed.entry(id).or_insert((0, 0.0, 0.0)).0 |= what;
        }
        for parent in were.keys().chain(are.keys()) {
            if were.get(parent) != are.get(parent) && (*parent == 0 || new.contains_key(parent)) {
                mark(&mut changed, *parent, change::SUBTREE);
            }
        }
        let live = |node: &Node| node.flags & (flag::POLITE | flag::ASSERTIVE) != 0;
        let mut spoken = Vec::new();
        // A node that became selected or checked, or stopped being so, is
        // told apart wherever it is: a service says so of the node it is on.
        let mut stated = Vec::new();
        for node in now {
            let Some(was) = old.get(&node.id) else {
                // An alert that appears is spoken, as a browser's is; a
                // polite region too, unless it came with a new screen.
                let speaks = node.flags & flag::ASSERTIVE != 0 || (live(node) && !new_pane);
                if speaks && !before.is_empty() {
                    spoken.push(node.id);
                }
                continue;
            };
            let mut what = 0;
            if was.name != node.name || was.value != node.value || was.hint != node.hint {
                what |= change::TEXT;
            }
            if was.actions != node.actions
                || was.flags != node.flags
                || was.set != node.set
                || was.grid != node.grid
                || was.role != node.role
            {
                what |= change::STATE;
            }
            if was.range != node.range {
                what |= match node.role {
                    role::SCROLLER => change::SCROLLED | change::SUBTREE,
                    _ => change::STATE,
                };
            }
            if what != 0 {
                mark(&mut changed, node.id, what);
            }
            if (was.flags ^ node.flags) & (flag::SELECTED | flag::CHECKED) != 0 {
                stated.push(node.id);
            }
            if what & change::SCROLLED != 0 {
                if let (NodeRange::Scroll { offset, .. }, NodeRange::Scroll { offset: old, .. }) =
                    (node.range, was.range)
                {
                    let entry = changed.entry(node.id).or_insert((0, 0.0, 0.0));
                    (entry.1, entry.2) = (offset.0 - old.0, offset.1 - old.1);
                }
            }
            if was.rect != node.rect {
                // Moved or sized: the node above shows its children anew.
                mark(&mut changed, node.parent, change::SUBTREE);
            }
        }
        // A change under a live region is that region's to speak.
        let above = |mut id: i32| {
            std::iter::from_fn(move || {
                id = new.get(&id).map(|n| n.parent)?;
                (id != 0).then_some(id)
            })
        };
        let region = |id: i32| {
            std::iter::once(id)
                .chain(above(id))
                .map_while(|id| {
                    new.get(&id)
                        .copied()
                        .filter(|n| n.flags & flag::LIVE_OFF == 0)
                })
                .find(|n| live(n))
                .map(|n| n.id)
        };
        for (id, (what, ..)) in &changed {
            let children_changed =
                what & change::SUBTREE != 0
                    && were
                        .get(id)
                        .into_iter()
                        .flatten()
                        .filter(|id| old.get(id).is_some_and(|n| n.flags & flag::LIVE_OFF == 0))
                        .ne(are.get(id).into_iter().flatten().filter(|id| {
                            new.get(id).is_some_and(|n| n.flags & flag::LIVE_OFF == 0)
                        }));
            if what & change::TEXT != 0 || children_changed {
                spoken.extend(region(*id));
            }
        }
        for id in now
            .iter()
            .filter(|n| !old.contains_key(&n.id) && n.flags & flag::LIVE_OFF == 0)
            .map(|n| n.parent)
        {
            spoken.extend(region(id));
        }
        // What is under a node whose subtree changed is not told apart.
        let covered = |id: i32| {
            above(id)
                .chain(std::iter::once(0))
                .any(|a| changed.get(&a).is_some_and(|c| c.0 & change::SUBTREE != 0))
        };
        let mut out: Vec<(i32, i32, f32, f32)> = (changed.iter())
            .filter(|(id, _)| **id == 0 || !covered(**id))
            .map(|(id, (what, dx, dy))| (*id, *what, *dx, *dy))
            .collect();
        let stated = stated.into_iter().filter(|id| covered(*id));
        out.extend(stated.map(|id| (id, change::STATE, 0.0, 0.0)));
        spoken.sort_unstable();
        spoken.dedup();
        out.extend(spoken.into_iter().map(|id| (id, change::LIVE, 0.0, 0.0)));
        out
    }

    /// What the shell is told of the accessibility tree, in its pixels
    /// (`scale` to a point), or `None` when that is what it was last told.
    /// `again`: the shell holds nothing (it was made again, or a service
    /// was just turned on) and is told the tree whole. The words:
    ///
    /// - the statement's number; the surface whose window the nodes are in
    ///   (its serial; 0: the page's window); 1 when the tree is told whole,
    ///   and the only changes listed are live regions that speak;
    /// - the pane: the identity of the route that shows (0: none) and its
    ///   title, a string (its bytes' count, then UTF-8 padded to whole
    ///   words), as the top app bar shows it;
    /// - a count of changes, then four words each: a node's identity (0:
    ///   the shell's view), what changed ([`change`]), and as float bits
    ///   how far a scroller moved (x, y);
    /// - a count of nodes, then for each, in reading order: its identity,
    ///   its parent's (0: the shell's view), its view, its role
    ///   ([`role`]), its flags ([`flag`]), its box (x, y, width, height),
    ///   as float bits its range's least, greatest and present value (a
    ///   scroller's offset along its axis and its farthest, in points),
    ///   its place in its set and the set's size, its place in its table
    ///   ([`Node::grid`]: four words), and three strings: its name, its
    ///   value and its description.
    pub fn reader_access(&mut self, scale: f32, again: bool) -> Option<Vec<i32>> {
        let scale_bits = scale.to_bits();
        let key = self.access_key(scale_bits);
        if !again && self.access.told && self.access.key.as_ref() == Some(&key) {
            return None;
        }
        let (nodes, host, pane) = self.access_tree();
        self.access.key = Some(key);
        let same = self.access.told && host == self.access.host;
        let same_scale = self.access.scale == scale_bits;
        if !again && same && same_scale && nodes == self.access.nodes && pane == self.access.pane {
            return None;
        }
        let state = &mut self.access;
        let spoken = |c: Vec<(i32, i32, f32, f32)>| -> Vec<(i32, i32, f32, f32)> {
            c.into_iter().filter(|c| c.1 == change::LIVE).collect()
        };
        // Told whole: to a shell that holds nothing, when the tree is
        // another window's, when the display scale changed (every pixel box
        // moved), and when too much changed to tell apart. What a live region
        // came to say is spoken even so, but to a shell that holds nothing.
        let (changes, whole) = match (again, same, &state.page) {
            (true, ..) => (Vec::new(), true),
            (_, true, _) => {
                let new_pane = pane.0 != state.pane.0;
                let all = Self::access_changes(&state.nodes, &nodes, new_pane);
                match same_scale && all.len() <= MOST_CHANGES {
                    true => (all, false),
                    false => (spoken(all), true),
                }
            }
            // The page again, after a surface closed.
            (_, _, Some((page, route))) if host == 0 => {
                let all = Self::access_changes(page, &nodes, pane.0 != *route);
                (spoken(all), true)
            }
            _ => (Vec::new(), true),
        };
        if again || host == 0 {
            state.page = None;
        } else if state.told && state.host == 0 {
            state.page = Some((std::mem::take(&mut state.nodes), state.pane.0));
        }
        state.serial += 1;
        let px = |v: f32| (v * scale).round() as i32;
        let mut out = vec![state.serial as i32, host as i32, i32::from(whole)];
        out.push(pane.0);
        string(&mut out, &pane.1);
        out.push(changes.len() as i32);
        for (id, what, dx, dy) in changes {
            let moved = [(dx * scale).to_bits() as i32, (dy * scale).to_bits() as i32];
            out.extend([id, what, moved[0], moved[1]]);
        }
        out.push(nodes.len() as i32);
        for node in &nodes {
            out.extend([
                node.id,
                node.parent,
                node.view as i32,
                node.role,
                node.flags,
            ]);
            out.extend(node.rect.map(px));
            out.extend(node.reader_range().map(|v| v.to_bits() as i32));
            out.extend([node.set.0, node.set.1]);
            out.extend(node.grid);
            for text in [&node.name, &node.value, &node.hint] {
                string(&mut out, text);
            }
            out.push(node.actions.len() as i32);
            for (id, name) in &node.actions {
                out.push(*id as i32);
                string(&mut out, name);
            }
        }
        (state.nodes, state.host, state.pane, state.scale, state.told) =
            (nodes, host, pane, scale_bits, true);
        Some(out)
    }

    /// Forget the last statement when the shell stops asking.
    pub fn access_reset(&mut self) {
        self.access = State::default();
    }

    /// The tree as the shell was last told it.
    pub fn access_told(&self) -> &[Node] {
        &self.access.nodes
    }

    /// A service acts on node `id` of the tree last told ([`act`]):
    /// whether anything took it. A press is the presenter's own, at the
    /// node's middle, as the agent's `tap` is; a held press opens the
    /// node's context menu, as a finger held on it does; a scroller scrolls
    /// by what it shows, less a little kept in view; a range steps, or is
    /// set to `value`, and a drawn slider or spin button steps by its
    /// author's keys ([`Self::access_step_range`]). A press on a select
    /// opens or closes its menu, and on one of the menu's options chooses
    /// it, as a press on its row does.
    pub fn access_act(&mut self, id: i32, action: i32, value: f32, now_ms: f64) -> bool {
        let Some(node) = self.access.nodes.iter().find(|n| n.id == id).cloned() else {
            return false;
        };
        let live = |p: &Self| {
            node.view != 0
                && (p.host.kernel().node(node.view).is_some()
                    || node.view == super::top::EXIT
                        && p.surface().is_some_and(|surface| {
                            surface.targets.iter().any(|row| row.node == node.view)
                        }))
        };
        match (action, node.role) {
            (act::CLICK, role::UP) => self.system_back(now_ms),
            (act::CLICK, role::OPTION) => self.access_choose(node.view),
            (act::FORWARD | act::BACKWARD, role::LIST_BOX) => {
                self.access_menu_scroll(action == act::FORWARD)
            }
            (act::CLICK, _) if node.flags & flag::CLICK != 0 && live(self) => {
                let done = self.tap(node.view);
                if let Err(e) = &done {
                    self.host.log(format!("accessibility: press: {e}"));
                }
                done.is_ok()
            }
            (act::LONG_CLICK, _) if node.flags & flag::LONG_CLICK != 0 && live(self) => {
                let Some(painted) = self.box_of(node.view) else {
                    return false;
                };
                // The element's own menu: a service's long click lifts no drag, which is its own action.
                let (x, y) = painted.center();
                let menu = self.context_menu_at(x, y);
                self.top.lift = None;
                self.open_context_menu(menu, x, y, now_ms)
            }
            (act::DRAG, _) if node.flags & flag::DRAG != 0 && live(self) => {
                self.access_drag(node.view, now_ms)
            }
            (act::FORWARD | act::BACKWARD, role::SCROLLER) => {
                if self
                    .surface()
                    .is_some_and(|s| s.node == node.view && s.scroll.is_some())
                {
                    let step = (node.rect[3] - 48.).max(node.rect[3] / 2.).max(1.);
                    return self.overlay_scroll(if action == act::FORWARD { step } else { -step });
                }
                let view = if id == PAGE_NODE { PAGE } else { node.view };
                let limits = self.collection_scroll_limits();
                let Some(s) = self.scroller(view, &limits) else {
                    return false;
                };
                let sideways = node.flags & flag::SIDEWAYS != 0;
                let shows = if sideways { node.rect[2] } else { node.rect[3] };
                // A line of what showed stays in view, as the platform's
                // own lists leave one.
                let step = (shows - 48.0).max(shows / 2.0).max(1.0);
                let by = if action == act::FORWARD { step } else { -step };
                let to = match sideways {
                    true => (s.offset.0 + by, s.offset.1),
                    false => (s.offset.0, s.offset.1 + by),
                };
                self.scroll_to(view, to).is_some_and(|at| at != s.offset)
            }
            (act::FORWARD | act::BACKWARD, _)
                if node.flags & flag::RANGE != 0 && node.flags & flag::SETTABLE == 0 =>
            {
                let up = action == act::FORWARD;
                let offered = node.flags & if up { flag::FORWARD } else { flag::BACKWARD } != 0;
                offered && live(self) && self.access_step_range(node.view, up, now_ms)
            }
            (act::FORWARD | act::BACKWARD | act::SET, role::SLIDER) if live(self) => {
                let view = node.view;
                // The range as it is when asked, if it may move: a keydown's
                // handler may have moved it, bounded it anew, disabled it or
                // made it inert.
                let range = |p: &Self| {
                    let kernel = p.host.kernel();
                    (kernel.node(view))
                        .filter(|n| {
                            n.node_type == NodeType::Control
                                && n.props.bool(PropId::Disabled) != Some(true)
                                && !p.host.route_visibility(view).1
                                && !events::css_hidden(kernel, view, &p.alert_roots())
                        })
                        .map(|n| exact_kernel::Range::of(n.props))
                };
                let step = |p: &mut Self| {
                    let (Some(range), Some(now)) = (range(p), p.range_value(view)) else {
                        return false;
                    };
                    // A range with no step moves by a twentieth of its span.
                    let by = range.step.unwrap_or((range.max - range.min) / 20.0);
                    let to = range.sanitize(match action {
                        act::FORWARD => now + by,
                        act::BACKWARD => now - by,
                        _ => f64::from(value),
                    });
                    to != now && p.set_control_value(view, &to.to_string()).is_ok()
                };
                if action == act::SET {
                    return step(self);
                }
                // A step is the range's arrow key, whose default action it
                // is (LLP 1069.001, amended 2026-11-16); a disabled or inert
                // range gets no key, as a keyboard's reaches none. Its answer
                // is whether the value moved, by a handler or by the step.
                let from = range(self).and_then(|_| self.range_value(view));
                if from.is_none() {
                    return false;
                }
                let up = action == act::FORWARD;
                self.access_range_keys(view, up, false, now_ms, |p| _ = step(p));
                self.range_value(view).is_some_and(|now| Some(now) != from)
            }
            _ => false,
        }
    }

    /// A service's step up (`up`) or down of a drawn `slider` or
    /// `spinbutton`, which only its author's keys move
    /// ([`Self::access_range_keys`]): ArrowUp or ArrowDown for a spin button
    /// (ARIA's keys for one) or an `aria-orientation="vertical"` slider.
    /// Whether it was such a node.
    pub(crate) fn access_step_range(&mut self, view: ViewId, up: bool, now_ms: f64) -> bool {
        let kernel = self.host.kernel();
        if self.host.route_visibility(view).1
            || events::css_hidden(kernel, view, &self.alert_roots())
        {
            return false;
        }
        let Some(node) = kernel.node(view) else {
            return false;
        };
        let aria = node.props.str(PropId::AccessibilityRole);
        if node.node_type == NodeType::Control || !matches!(aria, Some("slider" | "spinbutton")) {
            return false;
        }
        let vertical = aria == Some("spinbutton")
            || node.props.str(PropId::AccessibilityOrientation) == Some("vertical");
        self.access_range_keys(view, up, vertical, now_ms, |_| ());
        true
    }

    /// A service's step of a range as its arrow key: a keydown and a keyup
    /// at `view` for the author's `key` and `keyup` handlers, as WebKit
    /// adjusts an ARIA range
    /// (`AccessibilityNodeObject::postKeyboardKeysForValueChange`): ArrowUp or
    /// ArrowDown for a `vertical` one, else ArrowRight or ArrowLeft, swapped
    /// where the node's computed `direction` is `rtl`. `step` is the key's
    /// default action: it runs between the two, as a keyboard's does, unless
    /// a handler called `preventDefault()` on the keydown.
    fn access_range_keys(
        &mut self,
        view: ViewId,
        up: bool,
        vertical: bool,
        now_ms: f64,
        step: impl FnOnce(&mut Self),
    ) {
        let rtl = (self.host.kernel().node(view))
            .is_some_and(|n| n.computed_row(StyleId::Direction, |s| s.direction) == Direction::Rtl);
        let key = match (vertical, up, up != rtl) {
            (true, true, _) => "ArrowUp",
            (true, false, _) => "ArrowDown",
            (false, _, true) => "ArrowRight",
            (false, _, false) => "ArrowLeft",
        };
        let send = |p: &mut Self, kind| {
            let (error, prevented) = p.key_event_at(Some(view), kind, key, key, false, now_ms);
            if let Some(e) = error {
                p.host.log(format!("accessibility: step: {e}"));
            }
            prevented
        };
        if !send(self, EventKind::Key) {
            step(self);
        }
        send(self, EventKind::Keyup);
    }
}

#[cfg(test)]
#[path = "access_tests.rs"]
mod tests;
