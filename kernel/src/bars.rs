//! What of an app's structure a host projects into its platform's bars
//! (LLP 1115.001 D11): a route's `header` as its navigation bar or top app
//! bar, and a navigation root's `tablist` as its tab bar or navigation bar.
//! One rule for every host that has such bars, beside the grouped list's
//! (`grouped.rs`): what each bar looks like is the platform's (UIKit's on
//! iOS, Material's on Android), and what counts as one is decided here.
//!
//! **A header-shaped route** (LLP 1035.001 D9) is one whose first child is a
//! `header` holding exactly one heading. The heading is the bar's title, at
//! its level; the header's buttons are the bar's items, those before the
//! heading leading and those after it trailing; its `input type="search"`
//! is the bar's search field and its `tablist` the title's segments. A
//! pressable around the heading is the title itself, tapped. The stack's
//! Back control is the platform's own Back where the platform has one for
//! that route, and an item like the others where it has not.
//!
//! **A readout** (an element whose role is `status`, a "● Clock", LLP
//! 1075.003 §9.15) is an item too, placed as a button is, which nothing
//! presses as a whole and which a host shows as written, in views of its
//! own (LLP 1141.004 D1). What a box around the heading holds besides the
//! bar's parts is the title's (iOS's subtitle and avatar). Any other
//! element is no item: the compiler refuses one in the header of an app
//! that ships iOS, and one it cannot see stays out of the bar. A host that
//! shows only buttons leaves the readouts out.
//!
//! **A header with no heading** is the bar too, with no title, when the bar
//! places everything it shows: buttons, readouts, a search field, a
//! tablist, and plain boxes around them or empty between them (issue #364).
//! Any other element keeps such a header in the page as written rather
//! than give its place to a bar with no title. With no heading to
//! stand between them, its items trail, as SwiftUI's
//! `ToolbarItemPlacement.automatic` places an action in a bar, except the
//! stack's Back control, which leads.
//!
//! **A dialog's header** is read by the same rule, with the `dialog` in the
//! route's place: a host that presents the dialog as the platform's sheet
//! makes the sheet's bar of it (LLP 1141.004 D6). Its closing button
//! (`command="close"`) is an item, as a button that opens a dialog is.
//!
//! **Two trees.** The rule is written once, over [`Tree`]: a node's facts
//! ([`fact`]) and its children. A host that reads the kernel's tree calls
//! [`Kernel::header_shape`]. A host that keeps a mirror of the tree (the
//! Apple hosts' views, which UIKit also rearranges) hands the same facts
//! about its own nodes as words ([`header_shape_words`]), so the two cannot
//! disagree about the rule, only about a fact.
//!
//! **The root's tabs** (LLP 1075.003 §3.7) are the tabpanels the root's own
//! tablist's tabs name with `aria-controls`, in tab order
//! ([`Kernel::root_tabs`]). A tablist or a panel inside a route is that
//! route's, never the root's.

/// Whether a Back history label consists only of Unicode 17.0.0 White_Space,
/// Default_Ignorable_Code_Point or U+2800 BRAILLE PATTERN BLANK (LLP 1075.003 §9.10).
pub fn blank_history_label(text: &str) -> bool {
    text.chars()
        .all(|scalar| blank_history_scalar(scalar as u32))
}

include!(concat!(env!("OUT_DIR"), "/blank_history.rs"));

use crate::generated::{
    Appearance, Display, FlexDirection, NodeType, PositionType, PropId, StyleId,
};
use crate::id::ViewId;
use crate::kernel::{Kernel, NodeRef};
use crate::props::PropValue;

mod subtitle;
mod symbols;

// Paint predicates are broader than the projection rules below.
impl NodeRef<'_> {
    /// The neutral sheet removes an ordinary bar button's edge anywhere
    /// below a direct route header, including nested authored containers.
    pub fn inside_neutral_header(&self) -> bool {
        self.arena.inside_neutral_header(self.slot)
    }

    /// A sheet-header symbol whose accessible name is the Neutral web face
    /// (LLP 1116.020 D2). It keeps the ordinary button's clipping.
    pub fn is_neutral_sheet_word(&self) -> bool {
        self.arena.neutral_sheet_word(self.slot)
    }

    /// A direct controlled tab of the neutral sheet, independently of
    /// whether a navigation host projects its tablist or resolves its target.
    pub fn is_neutral_tab(&self) -> bool {
        self.arena.is_neutral_tab(self.slot)
    }
}

/// What the rule asks of a node: bits, with a heading's level above them
/// ([`fact::LEVEL`]).
pub mod fact {
    use super::{Appearance, Display, NodeType, PropId, PropValue, StyleId};

    /// A text whose role is `heading`.
    pub const HEADING: u32 = 1;
    /// An `input type="search"`.
    pub const SEARCH: u32 = 1 << 1;
    /// Its role is `tablist`.
    pub const TABLIST: u32 = 1 << 2;
    /// It hears `press`.
    pub const PRESS: u32 = 1 << 3;
    /// A button whose invocation opens what it names (`Invocation::opens`),
    /// a popover (the item's menu, or a popover shown from it) or a modal
    /// dialog, or closes a dialog (`command="close"`, a dialog's Cancel). It
    /// is an item with no `press` of its own, as HTML's `commandfor` button
    /// is a button. One that only hides a popover is none.
    pub const COMMANDS: u32 = 1 << 4;
    /// Its `id` is the one the navigation root names as the stack's Back
    /// control (`navigationBack`).
    pub const BACK: u32 = 1 << 5;
    /// A `header`.
    pub const HEADER: u32 = 1 << 6;
    /// `display: none`.
    pub const HIDDEN: u32 = 1 << 7;
    /// A route that says it has no bar (`navigationBar="none"`).
    pub const NO_BAR: u32 = 1 << 8;
    /// The author wrote `appearance: none` on it (LLP 1075.003 §9.10): a
    /// header that says so keeps its authored bar. Only a written one: a
    /// row the compiler implied is no opt-out.
    pub const AUTHORED: u32 = 1 << 9;
    /// Its role is `status`: a readout, one hosted item whatever it holds
    /// (LLP 1075.003 §9.15, LLP 1141.004 D1).
    pub const STATUS: u32 = 1 << 10;
    /// A `popover` or a `dialog`: the top layer's when open, as on the web,
    /// so neither it nor what it holds is the bar's (a menu written in the
    /// header is its button's menu, not more items).
    pub const LAYER: u32 = 1 << 11;
    /// A button that says `disabled=true`: UIKit's disabled bar item, shown
    /// dimmed, whether or not anything would press it (a "● Clock" written
    /// as one); never the title's tap.
    pub const DISABLED: u32 = 1 << 12;
    /// A button, native or bare, pressed or not: an item when it presses,
    /// opens, has an `href` to follow or is disabled, and otherwise none,
    /// never hosted (LLP 1141.004 D1), so a button whose press comes and
    /// goes is an item or nothing.
    pub const BUTTON: u32 = 1 << 19;
    /// An `href` that is not empty (`PropList::link`): a link a tap follows.
    /// `role="link"` alone, or an `href` cleared to nothing, follows nothing
    /// (LLP 1115 §3).
    pub const HREF: u32 = 1 << 20;
    /// A site's `nav`, including one inside a menu.
    pub const NAV: u32 = 1 << 13;
    /// An `href` or `role="link"`.
    pub const LINK: u32 = 1 << 14;
    /// A plain box (a `view`, a `row`, a `header`, …), which shows nothing of
    /// its own: a header with no heading may hold one around or between its
    /// items and still be the bar.
    pub const BOX: u32 = 1 << 15;
    /// A heading's `aria-level`, 1 to 6, shifted this far; 0 where it says
    /// none (ARIA's default is then 2).
    pub const LEVEL: u32 = 16;

    /// A node's facts, from its own facts and three that a tree supplies:
    /// whether it hears `press` (the runner's), whether it is a button whose
    /// invocation is an item's ([`COMMANDS`], `Invocation::of` resolving the
    /// name it gives), and the `id` the navigation root names as its Back
    /// control.
    pub fn of(node: &crate::NodeFacts<'_>, press: bool, commands: bool, back: Option<&str>) -> u32 {
        let props = node.props;
        let role = props.str(PropId::AccessibilityRole);
        let heading = node.node_type == NodeType::Text && role == Some("heading");
        let level = match props.get(PropId::AccessibilityHeadingLevel) {
            Some(PropValue::Int(level @ 1..=6)) if heading => *level as u32,
            _ => 0,
        };
        [
            (heading, HEADING),
            (
                node.node_type == NodeType::TextInput && props.str(PropId::Type) == Some("search"),
                SEARCH,
            ),
            (role == Some("tablist"), TABLIST),
            (role == Some("status"), STATUS),
            (props.str(PropId::SemanticTag) == Some("nav"), NAV),
            (
                props.str(PropId::Href).is_some() || role == Some("link"),
                LINK,
            ),
            (props.link().is_some(), HREF),
            (
                props.str(PropId::Popover).is_some()
                    || props.str(PropId::SemanticTag) == Some("dialog"),
                LAYER,
            ),
            (press, PRESS),
            (commands, COMMANDS),
            (back.is_some() && props.str(PropId::Id) == back, BACK),
            (props.str(PropId::SemanticTag) == Some("header"), HEADER),
            (node.style.display == Display::None, HIDDEN),
            (
                node.style.appearance == Appearance::None
                    && node.style.written.has(StyleId::Appearance),
                AUTHORED,
            ),
            (props.str(PropId::NavigationBar) == Some("none"), NO_BAR),
            (node.node_type == NodeType::View, BOX),
            (
                (node.node_type == NodeType::Pressable
                    || (node.node_type == NodeType::Control
                        && props.str(PropId::Type) == Some("button")))
                    && role == Some("button")
                    && props.bool(PropId::Disabled) == Some(true),
                DISABLED,
            ),
            (
                node.node_type == NodeType::Pressable
                    || (node.node_type == NodeType::Control
                        && props.str(PropId::Type) == Some("button")),
                BUTTON,
            ),
        ]
        .into_iter()
        .fold(
            level << LEVEL,
            |facts, (on, bit)| if on { facts | bit } else { facts },
        )
    }
}

/// A tree the rule can read.
pub trait Tree {
    /// One of its nodes.
    type Node: Copy + PartialEq;
    /// The node's facts ([`fact`]).
    fn facts(&self, node: Self::Node) -> u32;
    /// Its children, in order.
    fn children(&self, node: Self::Node) -> Vec<Self::Node>;
}

/// LLP 1153 D8: a site's header holds a `nav` anywhere, or more than one
/// link outside a popover or dialog.
pub fn site_header<T: Tree>(tree: &T, header: T::Node) -> bool {
    fn holds<T: Tree>(tree: &T, node: T::Node, menu: bool, links: &mut u32) -> bool {
        tree.children(node).into_iter().any(|child| {
            let facts = tree.facts(child);
            let menu = menu || facts & fact::LAYER != 0;
            if facts & fact::LINK != 0 && !menu {
                *links += 1;
            }
            facts & fact::NAV != 0 || *links > 1 || holds(tree, child, menu, links)
        })
    }
    holds(tree, header, false, &mut 0)
}

/// A header-shaped route's header, as a bar shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderShape<N> {
    /// The `header`.
    pub header: N,
    /// Its one heading: the bar's title. None for a header with no heading,
    /// whose bar has no title.
    pub heading: Option<N>,
    /// The heading's level: 1 is the screen's own title (UIKit's large
    /// title), any other an inline one; 0 with no heading.
    pub level: u32,
    /// The items before the heading, in order: its buttons and its
    /// readouts (`role="status"`).
    pub leading: Vec<N>,
    /// The items after it, in order.
    pub trailing: Vec<N>,
    /// Every button of the header, the stack's Back control among them
    /// (which is in neither list where the platform's own Back stands for
    /// it). A readout is not one: nothing presses it as a whole.
    pub items: Vec<N>,
    /// Its `input type="search"`, the first.
    pub search: Option<N>,
    /// Its `tablist`, the first: the title's segments.
    pub segments: Option<N>,
    /// The pressable around the heading, which a tap on the title presses.
    pub tap: Option<N>,
}

/// What a route shows of the platform's bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    /// The route's `header`, projected: its heading the title, its buttons
    /// the items, and the platform's Back when it is pushed.
    Header = 0,
    /// The platform's Back alone, with no title: a pushed route with no
    /// bar of its own.
    Back = 1,
    /// No bar.
    Hidden = 2,
}

impl Bar {
    /// LLP 1115.000 D5.2, D5.3: the bar is decided route by route. A route
    /// that says `navigationBar="none"` (`asked_none`) has none: no bar is
    /// something the author says, never inferred. A route whose `header` is
    /// the bar's (`header`) shows that. Any other pushed route shows the
    /// platform's Back alone, where the platform's bar has a Back button
    /// (`back_button`: tvOS's has none, its Back is the remote's Menu, and
    /// Android's Back is the system's). The first route of a stack with no
    /// such header has nothing to show.
    pub fn of(asked_none: bool, header: bool, pushed: bool, back_button: bool) -> Bar {
        if asked_none {
            return Bar::Hidden;
        }
        if header {
            return Bar::Header;
        }
        if pushed && back_button {
            Bar::Back
        } else {
            Bar::Hidden
        }
    }
}

/// What the walk leaves out with all it holds: a `popover` or `dialog`
/// written in the header, whose content is the top layer's, and a node
/// that is `display: none`, which the web does not show.
const UNSHOWN: u32 = fact::LAYER | fact::HIDDEN;

/// Whether any node under `node` has one of `facts`, leaving out what
/// `walk` leaves out: a button wrapping a popover's heading is an item, not
/// the title's tap.
fn holds<T: Tree>(tree: &T, node: T::Node, facts: u32) -> bool {
    tree.children(node).into_iter().any(|child| {
        let own = tree.facts(child);
        own & UNSHOWN == 0 && (own & facts != 0 || holds(tree, child, facts))
    })
}

fn holds_heading<T: Tree>(tree: &T, node: T::Node) -> bool {
    holds(tree, node, fact::HEADING)
}

/// A box that shows nothing but boxes like it (a spacer, a box of spacers): no
/// item. A host that draws a childless box as a layer, with no node of its
/// own, reads the same.
fn empty<T: Tree>(tree: &T, node: T::Node, facts: u32) -> bool {
    facts & fact::BOX != 0
        && tree.children(node).into_iter().all(|c| {
            let facts = tree.facts(c);
            facts & UNSHOWN != 0 || empty(tree, c, facts)
        })
}

/// What the bar decides itself, so that a node holding one is walked: the
/// heading, a search field, a tablist, a button (pressed or not, so a box
/// around one is walked for it) and a readout.
const PARTS: u32 = fact::HEADING
    | fact::SEARCH
    | fact::TABLIST
    | fact::PRESS
    | fact::COMMANDS
    | fact::DISABLED
    | fact::BUTTON
    | fact::STATUS;

struct Walk<N> {
    headings: Vec<N>,
    /// A shown node no button, readout, search field or tablist stands for:
    /// an element the bar has no object for, a second search field or
    /// tablist, a button that presses nothing. With no heading, the header
    /// is not the bar.
    unplaced: bool,
    leading: Vec<N>,
    trailing: Vec<N>,
    items: Vec<N>,
    search: Option<N>,
    segments: Option<N>,
    tap: Option<N>,
}

impl<N: Copy + PartialEq> Walk<N> {
    /// An item, on the side of the heading it stands.
    fn place(&mut self, item: N) {
        match self.headings.is_empty() {
            true => self.leading.push(item),
            false => self.trailing.push(item),
        }
    }

    /// `title`: `node` holds the heading, so what it holds besides the bar's
    /// parts is the title's (iOS's subtitle and avatar).
    fn walk<T: Tree<Node = N>>(&mut self, tree: &T, node: N, back_is_platforms: bool, title: bool) {
        for child in tree.children(node) {
            let facts = tree.facts(child);
            if facts & UNSHOWN != 0 {
                continue;
            }
            if facts & fact::HEADING != 0 {
                self.headings.push(child);
            } else if facts & fact::SEARCH != 0 {
                // The bar has one place for a search field: a second is
                // unplaced, so a header with no title keeps it in the page.
                self.unplaced |= self.search.is_some();
                self.search.get_or_insert(child);
            } else if facts & fact::TABLIST != 0 {
                // Its tabs press, but they are the title's segments, never
                // bar items. One tablist, as one search field.
                self.unplaced |= self.segments.is_some();
                self.segments.get_or_insert(child);
            } else if facts & (fact::PRESS | fact::COMMANDS) != 0
                // A link with nothing pressing it follows its `href` (LLP 1141.004 D1).
                || (facts & fact::HREF != 0 && facts & fact::BUTTON != 0 && !holds_heading(tree, child))
                // A disabled button around the heading is walked for it, as a box is.
                || (facts & fact::DISABLED != 0 && !holds_heading(tree, child))
            {
                // A pressable heading's group is the title, tapped.
                if self.tap.is_none() && facts & fact::PRESS != 0 && holds_heading(tree, child) {
                    self.tap = Some(child);
                    self.walk(tree, child, back_is_platforms, true);
                    continue;
                }
                self.items.push(child);
                if back_is_platforms && facts & fact::BACK != 0 {
                    continue;
                }
                self.place(child);
            } else if facts & fact::STATUS != 0 && !holds_heading(tree, child) {
                // A readout: an item, placed as a button is, whatever it holds.
                self.place(child);
            } else if holds(tree, child, PARTS) {
                self.unplaced |= facts & fact::BOX == 0;
                let title = title || holds_heading(tree, child);
                self.walk(tree, child, back_is_platforms, title);
            } else if !title && facts & fact::BUTTON == 0 && !empty(tree, child, facts) {
                // An element the bar has no object for (a spinner, a
                // picture, a second text) is no item: out of the bar.
                self.unplaced = true;
            } else {
                self.unplaced |= facts & fact::BOX == 0;
            }
        }
    }
}

/// The header of `route` as a bar shows it, or `None` for a route that is
/// not header-shaped. `back_is_platforms`: the platform's own Back stands
/// for the stack's Back control on this route (a pushed one), so that
/// control is no item; the root of a presented stack has no such Back, and
/// there it is an item like the others.
pub fn header_shape<T: Tree>(
    tree: &T,
    route: T::Node,
    back_is_platforms: bool,
) -> Option<HeaderShape<T::Node>> {
    let header = tree.children(route).into_iter().next()?;
    if tree.facts(header) & fact::HEADER == 0 {
        return None;
    }
    let mut walk = Walk {
        headings: Vec::new(),
        unplaced: false,
        leading: Vec::new(),
        trailing: Vec::new(),
        items: Vec::new(),
        search: None,
        segments: None,
        tap: None,
    };
    walk.walk(tree, header, back_is_platforms, false);
    let (heading, level) = match walk.headings[..] {
        [heading] => match (tree.facts(heading) >> fact::LEVEL) & 0b111 {
            level @ 1..=6 => (Some(heading), level),
            _ => (Some(heading), 2),
        },
        [] if !walk.unplaced
            && (!walk.items.is_empty()
                || !walk.leading.is_empty()
                || walk.search.is_some()
                || walk.segments.is_some()) =>
        {
            // No heading stands between them: the items trail, the stack's
            // Back control leads.
            let (back, rest): (Vec<T::Node>, Vec<T::Node>) = std::mem::take(&mut walk.leading)
                .into_iter()
                .partition(|item| tree.facts(*item) & fact::BACK != 0);
            walk.leading = back;
            walk.trailing.splice(0..0, rest);
            (None, 0)
        }
        _ => return None,
    };
    Some(HeaderShape {
        header,
        heading,
        level,
        leading: walk.leading,
        trailing: walk.trailing,
        items: walk.items,
        search: walk.search,
        segments: walk.segments,
        tap: walk.tap,
    })
}

/// The header a route's bar is projected from in the app: its shape
/// ([`header_shape`]) unless the route says it has no bar
/// (`navigationBar="none"`, LLP 1115.000 D5.2), where its header paints in
/// the page as written, or its header is hidden as authored
/// (`display: none`): a header the web does not show is no bar's (LLP
/// 1075.003 §9.10). A header whose author wrote `appearance: none` keeps
/// its authored bar on every host (§9.10, Charlie's ruling for #393).
pub fn header_bar<T: Tree>(
    tree: &T,
    route: T::Node,
    back_is_platforms: bool,
) -> Option<HeaderShape<T::Node>> {
    if tree.facts(route) & fact::NO_BAR != 0 {
        return None;
    }
    header_shape(tree, route, back_is_platforms)
        .filter(|shape| tree.facts(shape.header) & (fact::HIDDEN | fact::AUTHORED) == 0)
}

/// A host's own mirror of a route, as words: the route, then the subtree of
/// its first child, in preorder, two words a node (its facts, the count of
/// its children). The route's other children are left out: the rule reads
/// none of them.
struct Words {
    facts: Vec<u32>,
    children: Vec<Vec<u32>>,
}

impl Words {
    fn read(words: &[u32]) -> Option<Words> {
        if words.is_empty() || !words.len().is_multiple_of(2) {
            return None;
        }
        let count = words.len() / 2;
        let mut out = Words {
            facts: Vec::with_capacity(count),
            children: vec![Vec::new(); count],
        };
        // The nodes still owed children, innermost last.
        let mut open: Vec<(u32, u32)> = Vec::new();
        for (index, node) in words.as_chunks::<2>().0.iter().enumerate() {
            let index = index as u32;
            match open.last_mut() {
                Some((parent, owed)) => {
                    out.children[*parent as usize].push(index);
                    *owed -= 1;
                }
                // A second root: not one tree.
                None if index > 0 => return None,
                None => {}
            }
            while open.last().is_some_and(|(_, owed)| *owed == 0) {
                open.pop();
            }
            out.facts.push(node[0]);
            if node[1] > 0 {
                open.push((index, node[1]));
            }
        }
        open.is_empty().then_some(out)
    }
}

impl Tree for Words {
    type Node = u32;
    fn facts(&self, node: u32) -> u32 {
        self.facts[node as usize]
    }
    fn children(&self, node: u32) -> Vec<u32> {
        self.children[node as usize].clone()
    }
}

/// [`header_shape_words`]'s flags: the platform's own Back stands for the
/// stack's Back control on this route.
pub const BACK_IS_PLATFORMS: u32 = 1;
/// The header as the route's bar is projected from it ([`header_bar`]),
/// not its shape alone ([`header_shape`]).
pub const PROJECTED: u32 = 2;

/// [`header_shape`] (or, with [`PROJECTED`], [`header_bar`]) for a host
/// that keeps its own mirror of the tree: `words` is the route and its
/// first child's subtree in preorder, two words a node (facts, child
/// count). The answer names nodes by their place in that order: the
/// header, then one more than the heading (0: none), its level, one more
/// than the pressable around the heading, the search field and the
/// tablist (0: none), the
/// counts of leading items, trailing items (readouts among them) and
/// buttons, and those three lists. `None` for a route that is not header-shaped, or words that are
/// not one tree.
pub fn header_shape_words(words: &[u32], flags: u32) -> Option<Vec<u32>> {
    let tree = Words::read(words)?;
    let back_is_platforms = flags & BACK_IS_PLATFORMS != 0;
    let shape = match flags & PROJECTED != 0 {
        true => header_bar(&tree, 0, back_is_platforms),
        false => header_shape(&tree, 0, back_is_platforms),
    }?;
    let optional = |node: Option<u32>| node.map_or(0, |node| node + 1);
    let mut out = vec![
        shape.header,
        optional(shape.heading),
        shape.level,
        optional(shape.tap),
        optional(shape.search),
        optional(shape.segments),
        shape.leading.len() as u32,
        shape.trailing.len() as u32,
        shape.items.len() as u32,
    ];
    out.extend(shape.leading);
    out.extend(shape.trailing);
    out.extend(shape.items);
    Some(out)
}

/// The kernel's own tree, with what the kernel does not hold: which nodes
/// hear `press` (the runner's), and the stack's Back control's `id`.
struct Live<'a> {
    kernel: &'a Kernel,
    back: Option<&'a str>,
    pressed: &'a dyn Fn(ViewId) -> bool,
}

impl Tree for Live<'_> {
    type Node = ViewId;
    fn facts(&self, id: ViewId) -> u32 {
        let Some(node) = self.kernel.node(id) else {
            return 0;
        };
        let commands = crate::Invocation::of(self.kernel, &node)
            .is_some_and(|i| i.opens() || i.action == crate::invocation::Action::Close);
        fact::of(&node.facts(), (self.pressed)(id), commands, self.back)
    }
    fn children(&self, id: ViewId) -> Vec<ViewId> {
        self.kernel
            .node(id)
            .map(|node| node.children())
            .unwrap_or_default()
    }
}

/// A navigation root's tabs: its own tablist, the tabs of it that name a
/// panel, and those panels, in tab order.
#[derive(Debug, Clone, PartialEq)]
pub struct RootTabs {
    /// The `tablist`.
    pub tablist: ViewId,
    /// The footer sharing a root-level `nav` with this tablist (LLP 1115.002 item 5).
    pub footer: Option<ViewId>,
    /// Its tabs that name one of the root's tabpanels with `aria-controls`.
    pub tabs: Vec<ViewId>,
    /// The panel each names: one tab's stack.
    pub panels: Vec<ViewId>,
    /// The app's search tab, as an index into `tabs` (LLP 1141.002 D1): the
    /// first whose `rel` holds the token `search`, as SwiftUI takes the first
    /// tab with the search role. Known from the first frame, before the tab's
    /// panel is built.
    pub search: Option<usize>,
    /// The element the tablist names as its tab bar's accessory
    /// (`navigationTabAccessory`, LLP 1075.003 §9.17): the one eligible
    /// element that carries the id and has a box.
    pub accessory: Option<ViewId>,
    /// Why the tablist's `navigationTabAccessory` gives no accessory though
    /// an element carries its id; `None` when it gives one, names nothing,
    /// or names an element with no box, which is how an author hides it.
    pub accessory_refused: Option<AccessoryRefusal>,
    /// The tablist names an accessory that no element outside the routes
    /// carries: none is mounted, or the name is wrong.
    pub accessory_missing: bool,
    /// The rows the author wrote between the panels and the tablist that a
    /// native tab bar's room moves above the bar (LLP 1083.000 D4).
    pub rows_above: Vec<ViewId>,
}

impl RootTabs {
    /// The line a development build writes when the tablist's
    /// `navigationTabAccessory="{id}"` shows no accessory for a reason the
    /// author may not mean, else `None`.
    pub fn accessory_note(&self, id: &str) -> Option<String> {
        if let Some(refused) = self.accessory_refused {
            return Some(refused.message(id));
        }
        self.accessory_missing.then(|| format!("`navigationTabAccessory=\"{id}\"` names no element outside the routes now, so the tab bar shows no accessory until one with `id=\"{id}\"` is mounted; if the id is right and the element is left out on purpose, write `navigationTabAccessory=\"\"` while it is (docs/recipes/mini-player.md)"))
    }
}

/// Why an element a root tablist names with `navigationTabAccessory` cannot
/// be its tab bar's accessory (LLP 1075.003 §9.17). One accessory serves
/// every tab and stands beside the tab bar, so the element lies outside the
/// tablist, the routes and the panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessoryRefusal {
    /// The element is a route.
    Route,
    /// The element lies in a tab panel.
    InPanel,
    /// The element lies in the tablist.
    InTablist,
    /// The element is the tablist or a panel, or holds one.
    HoldsTabs,
    /// The element is or lies in the footer a root `nav` gives the sidebar
    /// (LLP 1115.002 item 5).
    Footer,
    /// The element is or lies in a popover or a `dialog`, which HTML's top
    /// layer shows.
    TopLayer,
    /// The element comes before a tab panel the tablist links, where the web
    /// shows it above that panel's content and UIKit below it.
    BeforePanels,
    /// The element is a run in a paragraph, which has no box of its own.
    Inline,
    /// The element lies in a `list`, whose cells hold its rows.
    InList,
    /// The element is a part of a control, which the control shows with its
    /// other parts: a shape in an `svg`, an option in a `select`, a radio of
    /// a `radiogroup` or a tab of another `tablist` (a choice of its group,
    /// a segment of a segmented control on iOS), or what lies in one.
    Part,
    /// More than one eligible element carries the id.
    Duplicate,
}

impl AccessoryRefusal {
    /// What happened, why the platform shows no accessory, and what to write
    /// instead, for the tablist's `navigationTabAccessory="{id}"`.
    pub fn message(self, id: &str) -> String {
        let named = format!("`navigationTabAccessory=\"{id}\"`");
        let instead = format!("give `id=\"{id}\"` to an element of its own outside the tablist and the tab panels, such as a row written after every tab panel the tablist links (docs/recipes/mini-player.md)");
        match self {
            Self::Route => format!("{named} names a route, but the tab bar's accessory is shared by every tab, so it shows no accessory; {instead}"),
            Self::InPanel => format!("{named} names an element inside a tab panel, but the tab bar's accessory is shared by every tab, so it shows no accessory; {instead}"),
            Self::InTablist => format!("{named} names an element inside the tablist, whose place the tab bar takes, so it shows no accessory; {instead}"),
            Self::HoldsTabs => format!("{named} names an element that is or holds the tablist or a tab panel, but the accessory is one bar beside the tabs, so it shows no accessory; {instead}"),
            Self::Footer => format!("{named} names an element that is or lies in the `footer` its `nav` gives the sidebar, so it shows no accessory; {instead}"),
            Self::TopLayer => format!("{named} names an element that is or lies in a popover or a `dialog`, which shows over the page, not beside the tab bar, so it shows no accessory; {instead}"),
            Self::BeforePanels => format!("{named} names an element written before a tab panel the tablist links, where the web shows it above that panel's content but UIKit shows the accessory below it, beside the tab bar, so it shows no accessory; write the element after every tab panel the tablist links (docs/recipes/mini-player.md)"),
            Self::Inline => format!("{named} names a run inside a paragraph, which has no box of its own for UIKit to hold, so it shows no accessory; put `id=\"{id}\"` on a row that holds the text, written after every tab panel the tablist links (docs/recipes/mini-player.md)"),
            Self::InList => format!("{named} names an element inside a `list`, whose cells hold its rows, so it shows no accessory; {instead}"),
            Self::Part => format!("{named} names a part of a control (a shape in an `svg`, an option in a `select`, a radio or a tab of its group), which the control shows with its other parts, so it shows no accessory; put `id=\"{id}\"` on the control itself, or on a row that holds it, written after every tab panel the tablist links (docs/recipes/mini-player.md)"),
            Self::Duplicate => format!("{named} names more than one element outside the tablist, the routes and the panels, so it shows no accessory; an id names one element: keep `id=\"{id}\"` on the accessory alone"),
        }
    }
}

impl RootTabs {
    /// Whether the platform may place this horizontal bar in a sidebar (LLP 1116.004 D1.1).
    /// A root-level `nav` may group it with its in-flow footer (LLP 1115.002 item 5).
    pub fn allows_sidebar(&self, kernel: &Kernel, root: ViewId) -> bool {
        let arena = kernel.arena();
        let (Some(root), Some(list)) = (arena.slot_of(root), arena.slot_of(self.tablist)) else {
            return false;
        };
        arena.allows_sidebar(root, list, self.footer.and_then(|id| arena.slot_of(id)))
    }
}

impl crate::arena::NodeArena {
    /// [`RootTabs::allows_sidebar`] over the arena's slots, for the rule that
    /// builds the root's tabs: the root tablist `list` and its `nav`'s
    /// `footer`, which the sidebar shows below its tabs only when this holds.
    pub(crate) fn allows_sidebar(&self, root: u32, list: u32, footer: Option<u32>) -> bool {
        let column = |d| matches!(d, FlexDirection::Column | FlexDirection::ColumnReverse);
        let in_flow = |slot| {
            matches!(
                crate::style::top_layer::layout_position(self, slot),
                PositionType::Static | PositionType::Relative
            )
        };
        let (node, bar) = (self.style(root), self.style(list));
        if node.display != Display::Flex
            || !column(node.flex_direction)
            || column(bar.flex_direction)
            || !in_flow(list)
            || self.props(list).str(PropId::AccessibilityOrientation) == Some("vertical")
        {
            return false;
        }
        if self.parent(list) == Some(root) {
            return true;
        }
        footer.is_some_and(in_flow)
            && self.parent(list).is_some_and(|nav| {
                let style = self.style(nav);
                in_flow(nav)
                    && (style.display == Display::Block
                        || style.display == Display::Flex && column(style.flex_direction))
            })
    }
}

impl crate::arena::NodeArena {
    /// The rows the author wrote between the root's `panels` and its tablist
    /// `list` that a native tab bar's room moves above the bar (LLP 1083.000
    /// D4): `list`, holding no panel, is in flow in a flex column whose child
    /// holding the panels is in flow and grows, so a room in the list moves
    /// the rows up by its height, and each row is a displayed node in flow, not the
    /// bar's `accessory`, after that child and before the list in the order
    /// the column lays them out, or after the panels inside that child, where
    /// each level down to the panels is a flex column whose child holding
    /// them grows, so its rows end where it does. The rule reads the authored
    /// tree, not a layout the room changes.
    pub(crate) fn rows_above_tablist(
        &self,
        list: u32,
        panels: &[u32],
        accessory: Option<u32>,
    ) -> Vec<u32> {
        let column = |slot| {
            let style = self.style(slot);
            style.display == Display::Flex && style.flex_direction == FlexDirection::Column
        };
        let in_flow = |slot| {
            self.style(slot).display != Display::None
                && matches!(
                    crate::style::top_layer::layout_position(self, slot),
                    PositionType::Static | PositionType::Relative
                )
        };
        let holds = |slot: u32| {
            panels
                .iter()
                .any(|&p| p == slot || self.is_ancestor(slot, p))
        };
        let row = |slot: u32| Some(slot) != accessory && !holds(slot) && in_flow(slot);
        // A flex column's children in the order its layout takes them, a stable sort by `order`
        let laid = |slot: u32| {
            let mut children = self.children(slot).to_vec();
            children.sort_by_key(|&child| self.style(child).order);
            children
        };
        let mut rows = Vec::new();
        let Some(parent) = self
            .parent(list)
            .filter(|&p| column(p) && in_flow(list) && !holds(list))
        else {
            return rows;
        };
        let mut level = laid(parent);
        let Some(mut end) = level.iter().position(|&c| c == list) else {
            return rows;
        };
        while let Some(at) = level[..end].iter().rposition(|&c| holds(c)) {
            let holder = level[at];
            if self.style(holder).flex_grow <= 0.0 || !in_flow(holder) {
                break;
            }
            rows.extend(level[at + 1..end].iter().copied().filter(|&c| row(c)));
            if panels.contains(&holder) || !column(holder) {
                break;
            }
            level = laid(holder);
            end = level.len();
        }
        rows
    }
}

/// Whether a `rel` value holds `token`: HTML's set of space-separated
/// tokens, compared ASCII case-insensitively.
pub fn rel_has(rel: &str, token: &str) -> bool {
    rel.split(|c: char| c.is_ascii_whitespace())
        .any(|t| t.eq_ignore_ascii_case(token))
}

impl crate::arena::NodeArena {
    /// Keep the index of the slots whose node carries `navigationBack` as
    /// `id` is set (`present`) or removed on `slot`: the navigation roots a
    /// batch says the tabs of are found without a walk of the tree.
    pub(crate) fn note_navigation(&mut self, slot: u32, id: PropId, present: bool) {
        if id != PropId::NavigationBack {
            return;
        }
        if present {
            self.navigation_slots.insert(slot);
        } else {
            self.navigation_slots.remove(slot);
        }
    }

    /// The slots whose node carries `navigationBack`, attached or not, in
    /// ascending order.
    pub fn navigation_slots(&self) -> impl Iterator<Item = u32> + '_ {
        self.navigation_slots.iter()
    }
}

impl Kernel {
    /// The attached nodes that carry `navigationBack`, the navigation roots,
    /// from the arena's index rather than a walk of the tree; in no order a
    /// host should rely on.
    pub fn navigation_roots(&self) -> Vec<ViewId> {
        let arena = self.arena();
        let attached = |slot: u32| {
            let mut at = Some(slot);
            while let Some(s) = at {
                if arena.is_root(s) {
                    return true;
                }
                at = arena.parent(s);
            }
            false
        };
        arena
            .navigation_slots()
            .filter(|s| attached(*s))
            .map(|s| arena.local_id(s))
            .collect()
    }

    /// The header of `route` as its bar is projected from it
    /// ([`header_bar`]), read from the tree as it now stands. `back` is the
    /// `id` the navigation root names as its Back control; `pressed` says
    /// whether a node hears `press`.
    pub fn header_shape(
        &self,
        route: ViewId,
        back: Option<&str>,
        back_is_platforms: bool,
        pressed: &dyn Fn(ViewId) -> bool,
    ) -> Option<HeaderShape<ViewId>> {
        let tree = Live {
            kernel: self,
            back,
            pressed,
        };
        header_bar(&tree, route, back_is_platforms)
    }

    /// The tabs of the navigation root `root` (LLP 1075.003 §3.7), or
    /// `None` when it has none (one stack): the first of its own tablists,
    /// in tree order, with a tab that names one of its own tabpanels. What
    /// is inside a route is that route's; a panel inside a tablist still
    /// belongs to the root.
    pub fn root_tabs(&self, root: ViewId) -> Option<RootTabs> {
        self.arena().root_tabs(self.arena().slot_of(root)?)
    }

    /// A text node's words as a bar sets them (a title, a label): its
    /// runs, white space collapsed as its `white-space` has the web
    /// collapse it; `None` when blank or no text.
    pub fn bar_text(&self, view: ViewId) -> Option<String> {
        crate::grouped::text_of(&self.node(view)?)
    }

    /// A header button's constrained badge face (LLP 1075.003 §9.6, #1945):
    /// a button whose one displayed child is a filled box holding a picture,
    /// a symbol or a text. Matches Apple's `BadgeFace` rule so the same header
    /// markup projects across hosts.
    pub fn header_badge(&self, button: ViewId) -> Option<HeaderBadge> {
        let btn = self.node(button)?;
        let mut visible_children = btn.children().into_iter().filter(|&id| {
            self.node(id)
                .is_some_and(|n| n.style.display != Display::None)
        });
        let box_node = visible_children.next()?;
        if visible_children.next().is_some() {
            return None;
        }
        let bx = self.node(box_node)?;
        if bx.node_type != NodeType::View
            || bx.computed_row(StyleId::Visibility, |s| s.visibility) != crate::Visibility::Visible
        {
            return None;
        }
        let bg = bx.style.background_color?;
        if bg.resolve(false).a() == 0 && bg.resolve(true).a() == 0 {
            return None;
        }
        let mut picture = None;
        let mut symbol = None;
        let mut symbol_node = None;
        let mut text = String::new();
        let mut ink_node = None;
        fn walk(
            kernel: &Kernel,
            id: ViewId,
            picture: &mut Option<ViewId>,
            symbol: &mut Option<String>,
            symbol_node: &mut Option<ViewId>,
            text: &mut String,
            ink_node: &mut Option<ViewId>,
        ) {
            let Some(parent) = kernel.node(id) else {
                return;
            };
            for child_id in parent.children() {
                let Some(child) = kernel.node(child_id) else {
                    continue;
                };
                if child.style.display == Display::None {
                    continue;
                }
                match child.node_type {
                    NodeType::Image => {
                        if child.computed_row(StyleId::Visibility, |s| s.visibility)
                            != crate::Visibility::Visible
                        {
                            continue;
                        }
                        if let Some(src) = child
                            .props
                            .str(PropId::ImageSource)
                            .filter(|s| !s.is_empty())
                        {
                            if let Some(role) = src.strip_prefix("symbol:") {
                                if symbol.is_none() {
                                    *symbol = Some(role.to_string());
                                    *symbol_node = Some(child_id);
                                }
                                if ink_node.is_none() {
                                    *ink_node = Some(child_id);
                                }
                            } else if picture.is_none() {
                                *picture = Some(child_id);
                            }
                        }
                    }
                    NodeType::Text => {
                        if child.computed_row(StyleId::Visibility, |s| s.visibility)
                            != crate::Visibility::Visible
                        {
                            continue;
                        }
                        if text.is_empty() {
                            if let Some(words) = kernel.bar_text(child_id) {
                                if !words.is_empty() {
                                    *text = words;
                                    if ink_node.is_none() {
                                        *ink_node = Some(child_id);
                                    }
                                }
                            }
                        }
                    }
                    _ => walk(
                        kernel,
                        child_id,
                        picture,
                        symbol,
                        symbol_node,
                        text,
                        ink_node,
                    ),
                }
            }
        }
        walk(
            self,
            box_node,
            &mut picture,
            &mut symbol,
            &mut symbol_node,
            &mut text,
            &mut ink_node,
        );
        if picture.is_none() && symbol.is_none() && text.is_empty() {
            return None;
        }
        Some(HeaderBadge {
            box_node,
            picture,
            symbol,
            symbol_node,
            text,
            ink_node,
        })
    }
}

/// A header button's constrained badge face (a filled box holding a picture,
/// a symbol or a text), returned by [`Kernel::header_badge`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderBadge {
    /// The single displayed filled box inside the button.
    pub box_node: ViewId,
    /// First non-symbol `image` descendant with an `imageSource`, if any.
    pub picture: Option<ViewId>,
    /// First `symbol:` image descendant's role (without `symbol:`), if any.
    pub symbol: Option<String>,
    /// The `symbol:` image node that supplied [`Self::symbol`], if any.
    pub symbol_node: Option<ViewId>,
    /// First non-empty text descendant's collapsed text, if any.
    pub text: String,
    /// The text or symbol node whose `color` supplies fallback ink, if any.
    pub ink_node: Option<ViewId>,
}

impl crate::arena::NodeArena {
    /// The same root-tab rule used by the host and segmented defaults.
    pub(crate) fn root_tabs(&self, root: u32) -> Option<RootTabs> {
        fn walk(
            arena: &crate::arena::NodeArena,
            slot: u32,
            lists: &mut Vec<u32>,
            panels: &mut Vec<u32>,
        ) {
            match arena.props(slot).str(PropId::AccessibilityRole) {
                Some("tabpanel") => panels.push(slot),
                Some("tablist") => lists.push(slot),
                _ => {}
            }
            if arena.props(slot).str(PropId::NavigationKey).is_none() {
                for child in arena.children(slot) {
                    walk(arena, *child, lists, panels);
                }
            }
        }
        let (mut lists, mut panels) = (Vec::new(), Vec::new());
        for child in self.children(root) {
            walk(self, *child, &mut lists, &mut panels);
        }
        lists.into_iter().find_map(|list| {
            let (tabs, named): (Vec<ViewId>, Vec<ViewId>) = self
                .children(list)
                .iter()
                .filter_map(|tab| {
                    if self.props(*tab).str(PropId::AccessibilityRole) != Some("tab") {
                        return None;
                    }
                    let name = self.props(*tab).str(PropId::AccessibilityControls)?;
                    let panel = panels
                        .iter()
                        .find(|p| self.props(**p).str(PropId::Id) == Some(name))?;
                    Some((self.local_id(*tab), self.local_id(*panel)))
                })
                .unzip();
            let search = tabs.iter().position(|tab| {
                self.props(self.slot_of(*tab).expect("live tab"))
                    .str(PropId::Rel)
                    .is_some_and(|rel| rel_has(rel, "search"))
            });
            let footer = self.parent(list).and_then(|nav| {
                if self.parent(nav) != Some(root)
                    || self.props(nav).str(PropId::SemanticTag) != Some("nav")
                    || self.children(nav).len() != 2
                {
                    return None;
                }
                self.children(nav).iter().copied().find(|&child| {
                    child != list && self.props(child).str(PropId::SemanticTag) == Some("footer")
                })
            });
            if named.is_empty() {
                return None;
            }
            // The footer holds the sidebar's own rows only where the sidebar may show it
            let sidebar_footer = footer.filter(|_| self.allows_sidebar(root, list, footer));
            let (accessory, accessory_refused, accessory_missing) =
                self.tab_accessory(root, list, sidebar_footer, &panels, &named);
            let rows_above = self.rows_above_tablist(list, &panels, accessory);
            Some(RootTabs {
                rows_above: rows_above
                    .into_iter()
                    .map(|slot| self.local_id(slot))
                    .collect(),
                footer: footer.map(|slot| self.local_id(slot)),
                tablist: self.local_id(list),
                tabs,
                panels: named,
                search,
                accessory: accessory.map(|slot| self.local_id(slot)),
                accessory_refused,
                accessory_missing,
            })
        })
    }

    /// The element root tablist `list` names with `navigationTabAccessory`
    /// (LLP 1075.003 §9.17), why it refuses one that carries the id, and
    /// whether no element outside the routes carries it. Only
    /// a tablist that says the attribute pays for the walk, which goes
    /// through the root's own boxes, its panels and its tablist, and stops at
    /// each route as the root-tab rule does: an id carried only inside a
    /// route reads as no element, which the compiler refuses where it can
    /// see the route. An eligible element with no box, `display: none` on
    /// it or an ancestor, gives none and no reason: that is how an author
    /// hides it.
    fn tab_accessory(
        &self,
        root: u32,
        list: u32,
        footer: Option<u32>,
        panels: &[u32],
        linked: &[ViewId],
    ) -> (Option<u32>, Option<AccessoryRefusal>, bool) {
        let Some(name) = self
            .props(list)
            .str(PropId::NavigationTabAccessory)
            .filter(|name| !name.is_empty())
        else {
            return (None, None, false);
        };
        // The tablist, the panels and every box between them and the root
        let mut tabs = std::collections::HashSet::new();
        for &start in panels.iter().chain([&list]) {
            let mut at = Some(start);
            while let Some(slot) = at.filter(|&s| s != root) {
                if !tabs.insert(slot) {
                    break;
                }
                at = self.parent(slot);
            }
        }
        // Where a box lies, as the walk passes into it
        #[derive(Clone, Copy, Default)]
        struct Within {
            panel: bool,
            list: bool,
            footer: bool,
            top: bool,
            rows: bool,
            drawn: bool,
        }
        let mut carriers: Vec<(u32, Option<AccessoryRefusal>)> = Vec::new();
        // The panels the tablist links, which the element comes after: once all are met
        let mut unmet: std::collections::HashSet<u32> =
            linked.iter().filter_map(|&id| self.slot_of(id)).collect();
        let mut stack: Vec<(u32, Within)> = self
            .children(root)
            .iter()
            .rev()
            .map(|&c| (c, Within::default()))
            .collect();
        // A radio of a `radiogroup` or a tab of another `tablist`: one choice of its group, which stands with
        // the group whatever shows it (a segmented control on iOS)
        let segment = |slot: u32| {
            let Some(group) = self.parent(slot) else {
                return false;
            };
            let member = match self.props(group).str(PropId::AccessibilityRole) {
                Some("radiogroup") => "radio",
                Some("tablist") if group != list => "tab",
                _ => return false,
            };
            self.props(slot).str(PropId::AccessibilityRole) == Some(member)
        };
        // In tree order, so a carrier met before a linked panel comes before the panels
        while let Some((slot, within)) = stack.pop() {
            let props = self.props(slot);
            let route = props.str(PropId::NavigationKey).is_some();
            let panel = props.str(PropId::AccessibilityRole) == Some("tabpanel");
            let within = Within {
                panel: within.panel,
                list: within.list,
                footer: within.footer || footer == Some(slot),
                top: within.top
                    || props.str(PropId::Popover).is_some()
                    || props.str(PropId::SemanticTag) == Some("dialog"),
                rows: within.rows,
                drawn: within.drawn,
            };
            if props.str(PropId::Id) == Some(name) {
                let refused = if route {
                    Some(AccessoryRefusal::Route)
                } else if within.list {
                    Some(AccessoryRefusal::InTablist)
                } else if within.panel {
                    Some(AccessoryRefusal::InPanel)
                } else if tabs.contains(&slot) {
                    Some(AccessoryRefusal::HoldsTabs)
                } else if within.footer {
                    Some(AccessoryRefusal::Footer)
                } else if within.top {
                    Some(AccessoryRefusal::TopLayer)
                } else if self.in_paragraph(slot) {
                    Some(AccessoryRefusal::Inline)
                } else if within.rows {
                    Some(AccessoryRefusal::InList)
                } else if within.drawn || segment(slot) {
                    Some(AccessoryRefusal::Part)
                } else if !unmet.is_empty() {
                    // Last, so an element no place could take is told so before where to move it
                    Some(AccessoryRefusal::BeforePanels)
                } else {
                    None
                };
                carriers.push((slot, refused));
            }
            unmet.remove(&slot);
            if !route {
                // The tablist itself is one of the boxes that hold the tabs; what lies in it is in the tablist
                let within = Within {
                    panel: within.panel || panel,
                    list: within.list || slot == list,
                    rows: within.rows || self.node_type(slot) == NodeType::List,
                    // An `svg` draws its shapes, a `select` its options, a group's choice what it holds
                    drawn: within.drawn
                        || self.node_type(slot) == NodeType::Svg
                        || props.str(PropId::Type) == Some("select")
                        || segment(slot),
                    ..within
                };
                stack.extend(self.children(slot).iter().rev().map(|&c| (c, within)));
            }
        }
        let eligible: Vec<u32> = carriers
            .iter()
            .filter(|(_, r)| r.is_none())
            .map(|(s, _)| *s)
            .collect();
        match eligible.as_slice() {
            [] => (
                None,
                carriers.first().and_then(|(_, r)| *r),
                carriers.is_empty(),
            ),
            [one] => {
                let mut at = Some(*one);
                while let Some(slot) = at {
                    if self.style(slot).display == Display::None {
                        return (None, None, false);
                    }
                    // Up to the navigation root, whose own `display: none` hides it too
                    at = (slot != root).then(|| self.parent(slot)).flatten();
                }
                (Some(*one), None, false)
            }
            _ => (None, Some(AccessoryRefusal::Duplicate), false),
        }
    }
}
