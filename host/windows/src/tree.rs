//! The displayed page as assistive technology reads it (LLP 1271.006).
//!
//! The engine thread builds a tree only while a client holds a [`Watch`]. The
//! window's half is `win32/tree.rs`.
use super::*;
#[cfg(feature = "toggles")]
use display::host::choosing::Choice;
use display::{bars::Axis, frame::Grid, paint::Control, Rect};
use exact_scene::{flag, state, Authored, Kind as SceneKind, Role, Snapshot, Text};
use std::{
    collections::HashSet,
    sync::{Mutex, Weak},
};

/// The same element in every frame until the page removes it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Id {
    pub session: u64,
    pub node: u32,
    pub generation: u32,
    pub(super) opening: u64,
}

impl Id {
    pub(crate) fn of<C: Sources>(host: &Host<C>, node: u32) -> Option<Self> {
        let scene = host.snapshot();
        Some(Self {
            session: scene.header.session,
            node,
            generation: scene.item(node)?.node.generation,
            opening: 0,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Text,
    Heading(u8),
    Button,
    Link,
    Tab,
    Radio,
    /// A checkbox or a switch.
    Toggle,
    Slider,
    /// A select.
    Choice,
    Image,
    Field {
        secure: bool,
    },
    Progress,
    List,
    Row,
    Dialog,
    Scroller,
    /// An `iframe`. Its content is that of another window.
    Page,
    Group,
}

impl Kind {
    pub fn presses(self) -> bool {
        use Kind::*;
        matches!(self, Button | Link | Tab | Radio | Toggle)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub id: Id,
    pub kind: Kind,
    pub name: String,
    /// A field's text or a select's option. A password has none.
    pub value: Option<String>,
    /// A file button’s selection and the text that `aria-describedby` names.
    pub description: String,
    /// The keys that press it, as `aria-keyshortcuts` spells them.
    pub keys: Option<String>,
    /// Value, minimum, maximum and two steps. Progress has no steps.
    pub range: Option<[f64; 5]>,
    /// Horizontal and vertical scroll percentages and visible shares.
    pub scroll: Option<[Scroll; 2]>,
    /// The visible part in client pixels. It is empty when scrolled away.
    pub bounds: Rect,
    /// The bits of `exact_scene::state` that the page set.
    pub state: u32,
    pub enabled: bool,
    pub multiline: bool,
    /// A field that shows its text but takes none.
    pub read_only: bool,
    pub focusable: bool,
    pub focused: bool,
    pub parent: Option<u32>,
    /// Indexes into the tree, in reading order.
    pub children: Vec<u32>,
}

/// One frame's elements in reading order. A parent comes before its children.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    pub items: Vec<Element>,
    /// Covered dialogs remain open even while absent from the accessible tree.
    pub(super) dialogs: Vec<Id>,
    index: HashMap<u32, u32>,
    /// Only elements with more than one painted rectangle need a finer hit test.
    fragments: HashMap<u32, Vec<Rect>>,
}

impl Tree {
    pub fn at(&self, id: Id) -> Option<&Element> {
        self.items.get(self.place(id)? as usize)
    }

    pub fn place(&self, id: Id) -> Option<u32> {
        let at = *self.index.get(&id.node)?;
        (self.items[at as usize].id == id).then_some(at)
    }

    pub fn roots(&self) -> impl DoubleEndedIterator<Item = u32> + '_ {
        let all = 0..self.items.len() as u32;
        all.filter(|&i| self.items[i as usize].parent.is_none())
    }

    /// The deepest element at a point of the window.
    pub fn hit(&self, x: i32, y: i32) -> Option<&Element> {
        self.items.iter().rev().find(|e| {
            e.bounds.contains(x, y)
                && self
                    .fragments
                    .get(&e.id.node)
                    .is_none_or(|parts| parts.iter().any(|r| r.contains(x, y)))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroll {
    pub position: Option<f64>,
    pub view: f64,
}

impl Scroll {
    fn read((at, limit, size): (f32, f32, f32)) -> Self {
        let limit = f64::from(limit);
        let size = f64::from(size);
        Self {
            position: (limit > 0.).then(|| 100. * f64::from(at) / limit),
            view: if limit > 0. {
                100. * size / (size + limit)
            } else {
                100.
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Movement {
    Percent(f64),
    Line(f32),
    Page(f32),
}

/// What a client asks of one element.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Press,
    CloseDialog,
    Focus,
    Show,
    Write(String),
    Slide(f64),
    Scroll([Option<Movement>; 2]),
    #[cfg(feature = "toggles")]
    Choose(Choice),
}

pub(super) struct Request {
    id: Id,
    pub action: Action,
}

#[derive(Default)]
struct Shown {
    tree: Arc<Tree>,
    #[cfg(windows)]
    window: usize,
}

#[derive(Clone, Default)]
pub(super) struct Slot(Arc<Mutex<Weak<Mutex<Shown>>>>);

/// The tree exists while a client holds this.
#[derive(Clone)]
pub struct Watch(Arc<Mutex<Shown>>);

impl Targets {
    /// Send [`Input::Expose`] afterwards to fill the tree of an idle window.
    pub fn watch(&self) -> Watch {
        let mut slot = self.tree.0.lock().unwrap();
        let shown = slot.upgrade().unwrap_or_default();
        *slot = Arc::downgrade(&shown);
        Watch(shown)
    }

    /// The engine drops a request whose element the page has removed since.
    pub fn act(&self, id: Id, action: Action) -> Message {
        let mut message = self.capture(Input::Tick);
        message.element = Some(Request { id, action });
        message
    }
}

impl Watch {
    pub fn tree(&self) -> Arc<Tree> {
        self.0.lock().unwrap().tree.clone()
    }

    #[cfg(windows)]
    pub(super) fn notify(&self, window: usize) {
        self.0.lock().unwrap().window = window;
    }
}

impl Viewport {
    /// Keep what a tree needs only while a client reads the page.
    pub(super) fn follow_readers<C: Sources>(&self, host: &mut Host<C>) {
        host.keep_places(
            cfg!(feature = "authored-tests")
                || self.targets.tree.0.lock().unwrap().strong_count() > 0,
        );
    }

    /// Describe the frame that has just been shown, while `host` still holds it.
    pub(super) fn publish_tree<C: Sources>(&self, host: &Host<C>, places: &[Control]) {
        let Some(slot) = self.targets.tree.0.lock().unwrap().upgrade() else {
            return;
        };
        // A frame from before the client arrived has no places.
        if places.is_empty() {
            return;
        }
        let grid = Grid::new(host.size(), self.shown);
        let written = |node| {
            #[cfg(feature = "forms")]
            return self.forms.text(node).map(str::to_owned);
            #[cfg(not(feature = "forms"))]
            None::<String>.filter(|_: &String| node == 0)
        };
        let tree = build(host, &written, grid, places);
        let mut shown = slot.lock().unwrap();
        if *shown.tree == tree {
            return;
        }
        shown.tree = Arc::new(tree);
        #[cfg(windows)]
        if shown.window != 0 {
            let window = shown.window;
            drop(shown);
            win32::tree::changed(window);
        }
    }

    pub(super) fn act<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        request: Request,
    ) -> Result<(), String> {
        let node = request.id.node;
        let live = host.snapshot().header.session == request.id.session
            && host.live_generation(node) == Some(request.id.generation);
        if !live {
            return Ok(());
        }
        match request.action {
            Action::Show => host.show_node(node),
            _ if !host.usable(node) => (),
            Action::Press => host.press(node)?,
            Action::CloseDialog => host.request_dialog_close(node, request.id.opening)?,
            Action::Scroll(moves) => {
                // Resolve relative moves here so successive calls before a paint add up.
                for axis in [Axis::Across, Axis::Down] {
                    let asked = moves[axis as usize].zip(host.extent(node, axis));
                    let Some((motion, (_, limit, size))) = asked else {
                        continue;
                    };
                    let line = display::font::LINE as f32;
                    match motion {
                        Movement::Percent(p) => {
                            host.seek(node, axis, (p * f64::from(limit) / 100.) as f32)
                        }
                        Movement::Line(by) => host.travel(node, axis, by * line),
                        Movement::Page(by) => host.travel(node, axis, by * (size - line).max(line)),
                    }
                }
            }
            Action::Focus => {
                host.set_focus(Some(node));
                host.show_node(node);
            }
            #[cfg(feature = "toggles")]
            Action::Choose(choice) => host.choose(node, &choice)?,
            #[cfg(feature = "toggles")]
            Action::Write(title) if host.choices(node).is_some() => {
                let all = host.choices(node).unwrap().options;
                if let Some(choice) = all.iter().find(|c| c.lines().0 == title) {
                    host.choose(node, choice)?;
                }
            }
            #[cfg(feature = "forms")]
            Action::Write(text) => self.forms.write(host, node, text)?,
            #[cfg(not(feature = "forms"))]
            Action::Write(_) => (),
            #[cfg(not(feature = "slider"))]
            Action::Slide(_) => (),
            #[cfg(feature = "slider")]
            Action::Slide(value) => {
                host.set_slider_value(node, value)?;
            }
        }
        host.settle()
    }
}

/// The text shown inside a node. Runs of one paragraph join, and paragraphs do not.
pub(super) fn visible_text(scene: &Snapshot, node: u32) -> String {
    let mut all = String::new();
    words(scene, node, &mut all);
    // A paragraph with no shown text leaves its separator behind.
    all.truncate(all.trim_end().len());
    all
}

pub(super) fn words(scene: &Snapshot, node: u32, out: &mut String) {
    let kind = |id: u32| scene.item(id).and_then(|i| SceneKind::of(i.node.kind));
    let text = |id: Option<u32>| id.and_then(kind) == Some(SceneKind::Text);
    if text(Some(node)) && !text(scene.parent(node)) && !out.is_empty() && !out.ends_with(' ') {
        out.push(' ');
    }
    if let Some((_, own)) = scene.row::<Text>(node) {
        out.push_str(own);
    }
    for &child in scene.item(node).map_or(&[][..], |i| &i.children) {
        let authored = scene.row::<Authored>(child);
        if authored.is_none_or(|(r, _)| r.state & (state::HIDDEN | state::DISPLAYNONE) == 0) {
            words(scene, child, out);
        }
    }
}

fn build<C: Sources>(
    host: &Host<C>,
    written: &impl Fn(u32) -> Option<String>,
    grid: Grid,
    painted: &[Control],
) -> Tree {
    let mut tree = Tree::default();
    for (name, opening) in host.dialog_openings() {
        if let Some(mut id) = host.dialog_node(name).and_then(|node| Id::of(host, node)) {
            id.opening = opening;
            tree.dialogs.push(id);
        }
    }
    let mut places = HashMap::with_capacity(painted.len());
    for c in painted {
        let rect = grid.rect(c.rect.intersect(c.clip));
        places
            .entry(c.node)
            .and_modify(|bounds: &mut Rect| {
                tree.fragments
                    .entry(c.node)
                    .or_insert_with(|| vec![*bounds])
                    .push(rect);
                if !rect.is_empty() {
                    *bounds = if bounds.is_empty() {
                        rect
                    } else {
                        bounds.span(rect)
                    };
                }
            })
            .or_insert(rect);
    }
    let scene = host.snapshot();
    let companion = host.companion();
    let index = std::cell::OnceCell::new();
    let explain = |node: u32, ids: &str, all: &mut String| {
        let named = index.get_or_init(|| {
            let ids = companion.nodes.values();
            let ids = ids.filter_map(|m| m.described_by.as_deref());
            let wanted: HashSet<_> = ids.flat_map(str::split_ascii_whitespace).collect();
            companion.nearest(scene, |id| wanted.contains(id))
        });
        for id in ids.split_ascii_whitespace() {
            if let Some(text) = named.find(scene, node, id) {
                words(scene, text, all);
            }
        }
    };
    // A dialog's place in the page is where its author wrote it. What the
    // dialog covers was not painted into `places`.
    let mut stack: Vec<_> = scene
        .roots()
        .iter()
        .rev()
        .map(|&n| (n, None, false))
        .collect();
    while let Some((node, parent, mut part)) = stack.pop() {
        let Some(item) = scene.item(node) else {
            continue;
        };
        let authored = scene.row::<Authored>(node).map(|(row, _)| *row);
        let states = authored.map_or(0, |row| row.state);
        if states & (state::HIDDEN | state::DISPLAYNONE) != 0 || host.hides(node) {
            continue;
        }
        let mut inside = parent;
        // A heading or control speaks for its contents. A part with its own
        // tabindex still needs an element for the reader to follow.
        let place = places
            .get(&node)
            .filter(|_| !part || companion.node(node).is_some_and(|m| m.tab_index.is_some()));
        if let Some((kind, name)) = place.and_then(|_| describe(host, node)) {
            let bounds = *place.unwrap();
            let mut id = Id::of(host, node).unwrap();
            if kind == Kind::Dialog {
                if let Some(top) = tree.dialogs.last().filter(|top| top.node == node) {
                    id = *top;
                }
            }
            let value = match kind {
                Kind::Field { secure: false } => Some(written(node).unwrap_or_default()),
                #[cfg(feature = "toggles")]
                Kind::Choice => host
                    .choices(node)
                    .and_then(|c| Some(c.options.get(c.selected?)?.lines().0.to_owned())),
                _ => None,
            };
            let range = match (kind, authored) {
                #[cfg(feature = "slider")]
                (Kind::Slider, _) => host
                    .slider_value(node)
                    .map(|s| [s.value, s.min, s.max, s.small_change, s.large_change]),
                // The frame carries the filled fraction in millionths.
                (Kind::Progress, Some(row)) if states & state::VALUED != 0 => {
                    Some([f64::from(row.value) / 10_000., 0., 100., 0., 0.])
                }
                _ => None,
            };
            let at = tree.items.len() as u32;
            tree.index.insert(node, at);
            if let Some(parent) = parent {
                tree.items[parent as usize].children.push(at);
            }
            let flags = item.node.flags;
            let usable = host.usable(node);
            let reach = flag::PRESSABLE | flag::EDITABLE | flag::FOCUSABLE;
            let facts = host.companion().nodes.get(&node);
            let mut description = String::new();
            if cfg!(feature = "controls") && SceneKind::of(item.node.kind) == Some(SceneKind::File)
            {
                description.push_str(host.field_text(node));
            }
            if let Some(ids) = facts.and_then(|m| m.described_by.as_deref()) {
                explain(node, ids, &mut description);
            }
            tree.items.push(Element {
                id,
                kind,
                name,
                value,
                range,
                scroll: (flags & flag::SCROLLS != 0).then(|| {
                    // An empty pane has no clip row, but still owns both axes.
                    [Axis::Across, Axis::Down]
                        .map(|axis| Scroll::read(host.extent(node, axis).unwrap_or_default()))
                }),
                bounds,
                state: states,
                enabled: usable,
                description,
                keys: facts.and_then(|m| m.aria_keyshortcuts.clone()),
                multiline: flags & flag::FIELDMULTILINE != 0,
                read_only: facts
                    .and_then(|m| m.preferences.as_ref())
                    .is_some_and(|p| p.read_only),
                focusable: (flags & reach != 0 || host.text_action(node)) && usable,
                focused: host.focus() == Some(node),
                parent,
                children: Vec::new(),
            });
            inside = Some(at);
            // A paragraph keeps its full name. Only its interactive runs have places.
            let whole = kind.presses()
                || matches!(
                    kind,
                    Kind::Text
                        | Kind::Heading(_)
                        | Kind::Image
                        | Kind::Field { .. }
                        | Kind::Progress
                        | Kind::Slider
                        | Kind::Choice
                );
            part |= whole && SceneKind::of(item.node.kind) != Some(SceneKind::Text);
        }
        stack.extend(
            item.children
                .iter()
                .rev()
                .map(|&child| (child, inside, part)),
        );
    }
    tree
}

/// What an element is, and its name. None passes its children to its parent.
fn describe<C: Sources>(host: &Host<C>, node: u32) -> Option<(Kind, String)> {
    let scene = host.snapshot();
    let item = scene.item(node)?.node;
    let meta = host.companion().nodes.get(&node);
    let tag = meta.and_then(|m| m.semantic_tag.as_deref());
    let label = || scene.name(node).unwrap_or_default();
    let content = || {
        let name = label();
        if !name.is_empty() {
            return name;
        }
        visible_text(scene, node)
    };
    if SceneKind::of(item.kind) == Some(SceneKind::Field) {
        let secure = meta.is_some_and(|m| m.secure);
        let hint = || meta.and_then(|m| m.placeholder.clone()).unwrap_or_default();
        let name = Some(label()).filter(|n| !n.is_empty()).unwrap_or_else(hint);
        return Some((Kind::Field { secure }, name));
    }
    if SceneKind::of(item.kind) == Some(SceneKind::Select) {
        return Some((Kind::Choice, label()));
    }
    #[cfg(feature = "web")]
    if SceneKind::of(item.kind) == Some(SceneKind::WebView) {
        return Some((Kind::Page, label()));
    }
    let nested_text = || {
        let parent = scene.parent(node).and_then(|id| scene.item(id));
        SceneKind::of(item.kind) == Some(SceneKind::Text)
            && parent.is_some_and(|p| SceneKind::of(p.node.kind) == Some(SceneKind::Text))
    };
    let kind = match scene.role(node)? {
        _ if meta.is_some_and(|m| m.href.is_some() || m.has_press && nested_text()) => Kind::Link,
        Role::Heading => {
            let level = scene
                .row::<exact_scene::Heading>(node)
                .map(|(h, _)| h.level);
            let tagged = tag.and_then(|t| t.strip_prefix('h')?.parse().ok());
            Kind::Heading(level.filter(|&l| l > 0).or(tagged).unwrap_or(2).min(9) as u8)
        }
        Role::Tab => Kind::Tab,
        Role::Link => Kind::Link,
        Role::Checkbox | Role::Switch => Kind::Toggle,
        Role::Radio => Kind::Radio,
        Role::Slider => Kind::Slider,
        Role::Button | Role::Menuitem => Kind::Button,
        Role::Image | Role::GraphicsDocument | Role::GraphicsSymbol => Kind::Image,
        Role::Progressbar | Role::Meter => Kind::Progress,
        Role::List => Kind::List,
        Role::Listitem => Kind::Row,
        Role::Dialog | Role::Alertdialog => Kind::Dialog,
        _ if tag == Some("dialog") => Kind::Dialog,
        _ if meta.is_some_and(|m| m.has_press) => Kind::Button,
        _ if SceneKind::of(item.kind) == Some(SceneKind::Text) => Kind::Text,
        _ if item.flags & flag::SCROLLS != 0 => Kind::Scroller,
        _ => Kind::Group,
    };
    let live = scene.row::<Authored>(node);
    let live = live.is_some_and(|(r, _)| r.state & (state::LIVEPOLITE | state::LIVEASSERTIVE) != 0);
    let name = match kind {
        Kind::Text | Kind::Heading(_) | Kind::Row => content(),
        kind if kind.presses() => content(),
        Kind::Group if live => content(),
        _ => label(),
    };
    let speaks = match kind {
        // Layout boxes and decoration say nothing.
        Kind::Text | Kind::Image => !name.trim().is_empty(),
        Kind::Group => live || !name.trim().is_empty(),
        _ => true,
    };
    // A reader follows the focus, so what can take it is there without a name too.
    let stops = meta.is_some_and(|m| m.tab_index.is_some());
    (speaks || stops).then_some((kind, name))
}
