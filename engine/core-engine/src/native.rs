//! Native scene readers consume the same published properties as the other hosts.
use super::publication::{insert, side};
use exact_core::{
    scene_delta::{columns::Value, Properties, ReaderProjection, StringProperty, Text, TextNode},
    scene_names::{HostRow, NodeNumbers, PublishedRows},
    style_ir::{ComputedStyle, Display, StyleValue},
};
use exact_core_plan::{
    native_tables::NativeTables, paint::PaintInputs, presentation::Presentation, Site,
};
use exact_plan::{EventKind, Plan};
use exact_scene::{Chrome, ChromeItem, ContextMenu, FieldHints, Kind, Sides, Snapshot};
use exact_schema::{
    bars::{fact, header_bar, Bar, Tree},
    NodeType, PropId,
};
use std::collections::{BTreeMap, BTreeSet};

mod items;
mod transfer;

pub(super) use crate::transfer::local_drop;
pub(super) use transfer::{publish_drag_offer, publish_drop};

pub(super) fn modal_target(
    rows: &exact_scene::Rows<exact_scene::Invocation>,
    node: u32,
) -> Option<u32> {
    let (inv, _) = rows.get(&u64::from(node))?;
    (inv.command == exact_scene::dialog_command(exact_scene::DialogAction::ShowModal))
        .then_some(inv.target)
}

pub(super) fn search_control(columns: Option<&dyn exact_core::scene_delta::columns::Set>) -> bool {
    columns.is_some_and(
        |c| matches!(c.get(PropId::ToolbarPlacement as u16), Some(Value::Str(s)) if *s == "search"),
    )
}

pub(super) fn content_scroll_bar(bar: &Chrome) -> Option<bool> {
    (bar.bar != Bar::Hidden as u32 && bar.scroll != 0).then_some(bar.mode == 2)
}

const LEADING_TITLES: bool = cfg!(any(not(exact_core_product), exact_leading_titles))
    && !cfg!(any(exact_host_appkit, exact_android_canvas));

#[derive(Clone, Default, PartialEq)]
pub(super) struct NavProps {
    pub(super) facts: u32,
    pub(super) name: Option<String>,
    pub(super) bottom_toolbar: bool,
    search_control: bool,
    scrolls: bool,
    implicit_background: bool,
    disabled: bool,
    readout_kind: bool,
    leading_title: bool,
    symbol: Option<String>,
}

#[derive(Clone, Default)]
pub(super) struct NavNode {
    pub(super) props: NavProps,
    children: Vec<u32>,
}

#[derive(Clone)]
pub(super) struct NavRoute {
    node: u32,
    key: Option<u64>,
    back: Option<String>,
    mode: u32,
    scroll_selector: Option<String>,
}

#[derive(Clone)]
pub(super) struct NavUpdate {
    pub(super) props: NavProps,
    children: Option<Vec<u32>>,
    pub(super) route: Option<NavRoute>,
}

#[derive(Clone, Default)]
pub(super) struct Navigation {
    column_routes: Box<[u32]>,
    pub(super) nodes: BTreeMap<u32, NavNode>,
    pub(super) routes: BTreeMap<u32, NavRoute>,
    names: NamedNodes,
    pub(super) last_pushed: BTreeSet<u64>,
    pub(super) watched_names: BTreeSet<String>,
    drawn_bars: bool,
    modal_back: bool,
    /// The plan has the two or more tab routes that a native tab bar needs.
    pub(super) tabbed: bool,
}

type NamedNodes = BTreeMap<String, BTreeSet<u32>>;

fn remove_named_node(names: &mut NamedNodes, name: Option<String>, node: u32) {
    let Some(name) = name else { return };
    if let Some(nodes) = names.get_mut(&name) {
        nodes.remove(&node);
        if nodes.is_empty() {
            names.remove(&name);
        }
    }
}

struct RouteTree<'a>(&'a BTreeMap<u32, NavNode>, Option<&'a str>);
impl Tree for RouteTree<'_> {
    type Node = u32;
    fn facts(&self, id: u32) -> u32 {
        let node = &self.0[&id];
        node.props.facts
            | if self.1.is_some() && self.1 == node.props.name.as_deref() {
                fact::BACK
            } else {
                0
            }
    }
    fn children(&self, id: u32) -> Vec<u32> {
        self.0[&id].children.clone()
    }
}

impl super::publication::Projection {
    // UIKit menus need this revision's bar items. A bar's Back control
    // in turn depends on the invocations resolved with those menus.
    pub(super) fn publish_bars_and_dialogs(
        &mut self,
        core: &exact_core::CoreSession,
        numbers: &NodeNumbers,
        pushed: &BTreeSet<u64>,
        plan: &Plan,
        dialogs: bool,
        links: Option<NativeTables>,
    ) -> Result<(), String> {
        let reader = core.reader();
        let backs = if let Some(nav) = &mut self.nav {
            nav.publish(&reader, numbers, &mut self.tables.sides, pushed, plan)?
        } else {
            Vec::new()
        };
        if dialogs {
            self.dialogs
                .publish(&mut self.tables, links, numbers, &self.rows, &reader, core)?;
        }
        if let Some(nav) = &mut self.nav {
            let sides = &mut self.tables.sides;
            for (route, name) in backs {
                let back = nav.find_back_control(route, &name, sides);
                sides.chrome.get_mut(&u64::from(route)).unwrap().0.back = back;
                nav.watched_names.insert(name);
            }
        }
        Ok(())
    }
}

impl Navigation {
    pub fn new(plan: &Plan, drawn_bars: bool, modal_back: bool) -> Self {
        Self {
            drawn_bars,
            modal_back,
            tabbed: plan.routes.iter().filter(|r| r.tab).nth(1).is_some(),
            column_routes: plan
                .route_splits
                .iter()
                .map(|s| s.route.0 + 1)
                .chain(plan.route_inspectors.iter().map(|i| i.route.0 + 1))
                .collect(),
            ..Self::default()
        }
    }

    pub fn extract(
        node: u32,
        row: &TextNode,
        site: Site,
        plan: &Plan,
        children: Option<Vec<u32>>,
    ) -> Result<NavUpdate, String> {
        let props_read = &row.properties;
        let owned = |key| props_read.owned(key).map_err(|e| format!("{e:?}"));
        let role = owned(StringProperty::RoleTokens)?;
        let semantic_tag = owned(StringProperty::SemanticTag)?;
        let has_href = props_read
            .string(StringProperty::Href)
            .is_some_and(|s| !s.with_str(str::is_empty));
        let bar = owned(StringProperty::NavigationBar)?;
        let disabled = props_read
            .carried()
            .is_some_and(|c| matches!(c.get(PropId::Disabled as u16), Some(Value::Bool(true))));
        let symbol = owned(StringProperty::ImageSource)?.and_then(|src| {
            src.strip_prefix("symbol:")
                .map(|rest| exact_schema::apple_symbol_name(rest).to_owned())
        });
        let has_popover = props_read
            .carried()
            .is_some_and(|c| c.get(PropId::Popover as u16).is_some());
        let opens = props_read.carried().is_some_and(|c| {
            matches!(c.get(PropId::Popovertarget as u16), Some(Value::Str(s)) if !s.with_str(str::is_empty))
                || matches!(c.get(PropId::Commandfor as u16), Some(Value::Str(s)) if !s.with_str(str::is_empty))
        });
        let node_type = if site.hidden {
            NodeType::View
        } else {
            NodeType::from_wire(site.node_type).expect("admitted node kind")
        };
        let search_control = search_control(props_read.carried().as_deref());
        let facts = fact::from_attrs(fact::BarAttrs {
            node_type: Some(node_type),
            role: role.as_deref(),
            heading_level: props_read.heading_level().map(i64::from),
            control_type: Some(site.control(plan).unwrap_or("text")),
            semantic_tag: semantic_tag.as_deref(),
            has_href,
            has_popover,
            id: None,
            navigation_bar: bar.as_deref(),
            display_none: row.layout.is_some_and(|l| l.display == Display::None),
            authored_appearance_none: row.layout.is_some_and(|l| l.appearance & 0x0b == 10),
            disabled,
            press: site.press,
            opens: opens || search_control,
            back: None,
        });
        let leading_title = LEADING_TITLES
            && facts & fact::HEADING != 0
            && row
                .layout
                .is_some_and(|l| l.text.own_alignment() && matches!(l.text.alignment, 1 | 5));
        let name = owned(StringProperty::Id)?;
        let key = owned(StringProperty::NavigationKey)?;
        let scroll_selector = owned(StringProperty::NavigationScroll)?;
        let route = if key.is_some() || bar.is_some() || scroll_selector.is_some() {
            let mode = bar.as_deref().unwrap_or("auto");
            let mode = Properties::navigation_mode(mode).map_err(|_| {
                format!("navigationBar `{mode}` is unknown; use auto, none or transparent")
            })?;
            let back = owned(StringProperty::NavigationBack)?;
            Some(NavRoute {
                node,
                key: key.and_then(|s| s.parse().ok()),
                back,
                mode,
                scroll_selector,
            })
        } else {
            None
        };
        let scrolls = matches!(node_type, NodeType::ScrollView | NodeType::List);
        let implicit_background =
            (route.is_some() || (scrolls && name.is_some())) && site.implicit_background(plan);
        Ok(NavUpdate {
            props: NavProps {
                facts,
                name,
                search_control,
                bottom_toolbar: cfg!(target_os = "ios") && role.as_deref() == Some("toolbar")
                    && props_read.carried().is_some_and(|c| {
                        matches!(c.get(PropId::ToolbarPlacement as u16), Some(Value::Str(s)) if s.with_str(|word| word == "bottom"))
                    }),
                scrolls,
                leading_title,
                implicit_background,
                disabled,
                readout_kind: matches!(node_type, NodeType::Text | NodeType::Image)
                    || (node_type == NodeType::Control && site.control(plan) == Some("progress")),
                symbol,
            },
            children,
            route,
        })
    }

    pub fn node(&mut self, host: &HostRow, site: (Kind, Site), plan: &Plan) -> Result<(), String> {
        let update = Self::extract(
            host.node,
            &host.row,
            site.1,
            plan,
            Some(host.children.clone()),
        )?;
        self.apply(host.node, update);
        Ok(())
    }

    pub fn apply(&mut self, node: u32, update: NavUpdate) {
        let held = self.nodes.entry(node).or_default();
        if held.props.name != update.props.name {
            remove_named_node(&mut self.names, held.props.name.take(), node);
            if let Some(name) = &update.props.name {
                self.names.entry(name.clone()).or_default().insert(node);
            }
        }
        held.props = update.props;
        if let Some(children) = update.children {
            held.children = children;
        }
        if let Some(route) = update.route {
            self.routes.insert(node, route);
        } else {
            self.routes.remove(&node);
        }
    }

    pub fn remove(&mut self, node: u32) {
        self.routes.remove(&node);
        let name = self.nodes.remove(&node).and_then(|n| n.props.name);
        remove_named_node(&mut self.names, name, node);
    }

    fn publish(
        &mut self,
        reader: &ReaderProjection,
        numbers: &NodeNumbers,
        sides: &mut Sides,
        pushed: &BTreeSet<u64>,
        plan: &Plan,
    ) -> Result<Vec<(u32, String)>, String> {
        sides.chrome.clear();
        sides.chrome_items.clear();
        sides.covered.clear();
        self.last_pushed.clone_from(pushed);
        self.watched_names.clear();
        let mut backs = Vec::new();
        for r in self.routes.values() {
            let mut scroll = 0;
            if let Some(name) = &r.scroll_selector {
                self.watched_names.insert(name.clone());
                if let Some(candidates) = self.names.get(name) {
                    let target = numbers.resolve(reader, r.node);
                    let mut found = candidates.iter().copied().filter(|&cand| {
                        let mut cur = numbers.resolve(reader, cand);
                        while let Some(id) = cur {
                            if Some(id) == target {
                                return true;
                            }
                            cur = reader
                                .get(id)
                                .and_then(|row| row.layout)
                                .and_then(|l| l.parent);
                        }
                        false
                    });
                    if let Some(id) = found.next() {
                        if found.next().is_some() {
                            return Err(format!(
                                "navigationScroll `{name}` names multiple nodes in its route; give exactly one scroll node that id"
                            ));
                        }
                        if !self.nodes[&id].props.scrolls {
                            return Err(format!(
                                "navigationScroll `{name}` is not a scroll node; name a scroll"
                            ));
                        }
                        scroll = id;
                    }
                }
            }
            // Resolve the nearest enclosing `navigationBack` selector along this route's own
            // ancestor chain (e.g. its outlet `<main navigationBack="back">`) without leaking
            // selectors across unrelated outlets.
            let ancestor_back = if r.back.as_deref().is_some_and(|s| !s.is_empty()) {
                None
            } else {
                let mut found = None;
                let mut cur = numbers
                    .resolve(reader, r.node)
                    .and_then(|slot| reader.get(slot))
                    .and_then(|row| row.layout)
                    .and_then(|l| l.parent);
                while let Some(slot) = cur {
                    let Some(row) = reader.get(slot) else {
                        break;
                    };
                    if let Ok(Some(back)) = row.properties.owned(StringProperty::NavigationBack) {
                        if !back.is_empty() {
                            found = Some(back);
                            break;
                        }
                    }
                    cur = row.layout.and_then(|l| l.parent);
                }
                found
            };
            let route_back = r
                .back
                .as_deref()
                .filter(|s| !s.is_empty())
                .or(ancestor_back.as_deref());
            let back = match route_back {
                Some(name) if cfg!(exact_invokers) && self.modal_back => {
                    backs.push((r.node, name.to_owned()));
                    0
                }
                Some(name) => {
                    self.watched_names.insert(name.to_owned());
                    self.find_back_control(r.node, name, sides)
                }
                None => 0,
            };
            let tree = RouteTree(&self.nodes, route_back);
            let pushed = r.key.is_some_and(|k| pushed.contains(&k));
            let shape = header_bar(&tree, r.node, pushed);
            let bar = Bar::of(r.mode == 1, shape.is_some(), pushed, true) as u32;
            let header = shape.as_ref().map_or(0, |s| s.header);
            let large = shape.as_ref().is_some_and(|s| s.level == 1);
            let heading = shape.as_ref().and_then(|s| s.heading);
            let subtitle = shape.as_ref().and_then(|s| s.subtitle).unwrap_or(0);
            let title_mode = if large {
                1
            } else if LEADING_TITLES && heading.is_some_and(|h| self.nodes[&h].props.leading_title)
            {
                2
            } else {
                0
            };
            let title_weight = heading
                .and_then(|h| numbers.resolve(reader, h))
                .and_then(|slot| reader.get(slot)?.layout)
                .filter(|l| l.text.own_weight())
                .map_or(0, |l| u32::from(l.text.start.weight));
            let title = heading
                .and_then(|h| sides.texts.get(&u64::from(h)))
                .map(|(_, s)| exact_text::whitespace::collapse_normal(s))
                .filter(|collapsed| !collapsed.is_empty())
                .map_or_else(String::new, |collapsed| collapsed.into_owned());
            if header != 0 && bar != Bar::Hidden as u32 {
                if !self.drawn_bars {
                    side(sides, exact_scene::Covered::new(header, 1));
                }
                if let Some(shape) = &shape {
                    // A field keeps its own value, traits and input target. The bar row
                    // identifies the one header whose cover the native editor can cross.
                    if let Some(id) = shape.search {
                        let disabled = self.nodes[&id].props.disabled;
                        let (flags, results, watched) =
                            self.search_item(reader, numbers, id, r.node, header);
                        if let Some(name) = watched {
                            self.watched_names.insert(name);
                        }
                        insert(
                            sides,
                            ChromeItem::new(
                                id,
                                r.node,
                                header,
                                0,
                                (u32::from(disabled) << 1) | flags,
                                results,
                            ),
                            encode_chrome_spec("", "", ""),
                        );
                    }
                    for (ids, flags) in [(&shape.leading, 0), (&shape.trailing, 1)] {
                        for (ordinal, &id) in ids.iter().enumerate() {
                            if let Some((item, spec)) =
                                self.bar_item(sides, id, r.node, header, ordinal, flags)
                            {
                                insert(sides, item, spec);
                            }
                        }
                    }
                }
            }
            if !self.drawn_bars {
                self.publish_toolbar(sides, r.node);
            }
            let implicit_backgrounds =
                if r.key
                    .and_then(|key| sides.entries.get(&key))
                    .is_some_and(|(entry, _)| {
                        entry.node == r.node && self.column_routes.contains(&entry.route)
                    })
                {
                    let implicit = |id| {
                        u32::from(
                            self.nodes
                                .get(&id)
                                .is_some_and(|n| n.props.implicit_background),
                        )
                    };
                    implicit(r.node) | (implicit(scroll) << 1)
                } else {
                    0
                };
            let mut grabber = 0;
            let (selected, serial) = r
                .key
                .and_then(|key| {
                    let entry = sides.entries.get(&key)?.0;
                    if entry.node != r.node
                        || entry.presentation != exact_scene::Presentation::Sheet as u32
                    {
                        return None;
                    }
                    let route = plan.routes.get(entry.route.checked_sub(1)? as usize)?;
                    let row = reader.get(numbers.resolve(reader, r.node)?)?;
                    let props = row.properties.carried()?;
                    if let Some(Value::Str(word)) = props.get(PropId::NavigationGrabber as u16) {
                        grabber = word
                            .with_str(exact_core_plan::native_tables::grabber)
                            .unwrap_or_default();
                    }
                    let Value::Str(request) = props.get(PropId::NavigationSelectedDetent as u16)?
                    else {
                        return None;
                    };
                    let index = request.with_str(|word| {
                        if word.is_empty() {
                            plan.sheet_stops(route).next().map(|_| 0)
                        } else {
                            plan.sheet_stop(route, word)
                        }
                    })?;
                    let serial = match props.get(PropId::NavigationDetentRequest as u16) {
                        Some(Value::Int(n)) => u32::try_from(*n).unwrap_or_default(),
                        _ => 0,
                    };
                    Some((index as u32 + 1, serial))
                })
                .unwrap_or_default();
            insert(
                sides,
                Chrome::new(
                    r.node,
                    bar,
                    r.mode,
                    title_mode,
                    scroll,
                    header,
                    back,
                    title_weight,
                    subtitle,
                    implicit_backgrounds,
                    selected,
                    serial,
                    grabber,
                ),
                title,
            );
        }
        Ok(backs)
    }

    // An unresolved relation still declares placement. Its controller may
    // already be active when the app first mounts the result list.
    fn search_item(
        &self,
        reader: &ReaderProjection,
        numbers: &NodeNumbers,
        field: u32,
        route: u32,
        header: u32,
    ) -> (u32, u32, Option<String>) {
        let Some(row) = numbers
            .resolve(reader, field)
            .and_then(|slot| reader.get(slot))
        else {
            return (0, 0, None);
        };
        let sticky = u32::from(row.layout.is_some_and(|layout| layout.sticky_field_top())) << 8;
        let Some(props) = row.properties.carried() else {
            return (sticky, 0, None);
        };
        // The resolved field hints alone cannot distinguish inputmode="search"
        // from the implicit keyboard of an ordinary search input.
        let authored = |id: PropId| u32::from(matches!(props.get(id as u16), Some(Value::Str(_))));
        let flags =
            sticky | (authored(PropId::InputMode) << 3) | (authored(PropId::Autocorrect) << 4);
        if !matches!(props.get(PropId::SearchResultsPlacement as u16), Some(Value::Str(s)) if *s == "detail")
        {
            return (flags, 0, None);
        }
        let flags = flags | 4;
        let Some(Value::Str(name)) = props.get(PropId::AccessibilityControls as u16) else {
            return (flags, 0, None);
        };
        let mut watched = None;
        let results = name.with_str(|name| {
            if !name.is_empty() {
                watched = Some(name.to_owned());
            }
            let mut matches = self.nodes[&route].children.iter().copied().filter(|&id| {
                id != header
                    && !name.is_empty()
                    && !self.routes.contains_key(&id)
                    && self.nodes.get(&id).and_then(|n| n.props.name.as_deref()) == Some(name)
            });
            match (matches.next(), matches.next()) {
                (Some(id), None) if self.nodes[&id].props.facts & fact::HIDDEN == 0 => id,
                _ => 0,
            }
        });
        (flags, results, watched)
    }

    fn chrome_item_spec(&self, node: u32, sides: &Sides) -> (String, String, String) {
        let label = sides
            .labels
            .get(&u64::from(node))
            .map(|(_, s)| exact_text::whitespace::collapse_normal(s).into_owned())
            .unwrap_or_default();
        let mut texts: Vec<String> = Vec::new();
        let mut symbol = String::new();
        let mut stack = vec![node];
        while let Some(cur) = stack.pop() {
            if let Some(nav_node) = self.nodes.get(&cur) {
                if nav_node.props.facts & (fact::HIDDEN | fact::LAYER) != 0 {
                    continue;
                }
                if symbol.is_empty() {
                    if let Some(sym) = &nav_node.props.symbol {
                        if !sym.is_empty() {
                            symbol = sym.clone();
                        }
                    }
                }
                if let Some((_, text)) = sides.texts.get(&u64::from(cur)) {
                    let collapsed = exact_text::whitespace::collapse_normal(text);
                    if !collapsed.is_empty() {
                        texts.push(collapsed.into_owned());
                    }
                }
                for &child in nav_node.children.iter().rev() {
                    stack.push(child);
                }
            }
        }
        (texts.join(" "), symbol, label)
    }
}

/// Length-prefixed UTF-8 encoding (`<tlen>:<title><slen>:<symbol><llen>:<label>`) so
/// arbitrary authored text (including `U+0000`) round-trips unambiguously across the scene wire.
fn encode_chrome_spec(title: &str, symbol: &str, label: &str) -> String {
    format!(
        "{}:{}{}:{}{}:{}",
        title.len(),
        title,
        symbol.len(),
        symbol,
        label.len(),
        label
    )
}
/// Native dialog rows depend on the whole subtree, including text changed by an edit.
pub(super) fn needs_dialogs(plan: &Plan) -> bool {
    exact_core_plan::needs_dialogs(plan)
}

/// The dialog facts a node contributes: whether it is a dialog's root, its id where an
/// authored close command can name it, and its authored part columns.
#[derive(Clone)]
pub(super) struct DialogEntry {
    root: Option<DialogRoot>,
    id: Option<String>,
    part: Option<(Properties, bool)>,
}

/// The dialogs a projection holds, kept by node so a revision updates the rows it changes.
#[derive(Clone, Default)]
pub(super) struct Dialogs {
    #[cfg(test)]
    pub refuse_rebuild: bool,
    roots: BTreeMap<u32, DialogRoot>,
    ids: BTreeMap<u32, String>,
    targets: NamedNodes,
    parts: BTreeMap<u32, (Properties, bool)>,
}

#[derive(Clone)]
struct DialogRoot {
    id: Option<Text>,
    label: Option<String>,
    kind: u32,
    accepts_modal: bool,
    closes: u32,
    detents: String,
    grabber: u32,
    popover: bool,
}

#[path = "native_menus.rs"]
mod menus;
use menus::POPOVER_ERR;

// These hosts present the authored subtree and need an invocation even for a hide-only button.
const HOST_POPOVERS: bool = cfg!(any(exact_host_appkit, exact_android_canvas));
pub(super) const UIKIT_BAR_MENUS: bool =
    !HOST_POPOVERS && cfg!(any(not(exact_core_product), exact_bar_menus));

fn popover_default_closedby(popover: Option<&Value>) -> u32 {
    let light =
        |s: &str| s.is_empty() || s.eq_ignore_ascii_case("auto") || s.eq_ignore_ascii_case("hint");
    match popover {
        Some(Value::Str(mode)) if mode.with_str(light) => 2,
        _ => 0,
    }
}

#[cfg(any(exact_popovers, all(exact_android_canvas, not(exact_core_product))))]
impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    super::CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// On the Android canvas, the scene carries the modal policy. Only a popover opening uses HTML mode defaults.
    pub fn popover_closedby(&self, row: &exact_scene::Dialog) -> u32 {
        let props = self
            .view
            .last
            .as_ref()
            .and_then(|frame| frame.dialogs.parts.get(&row.node))
            .and_then(|(props, _)| props.carried());
        let Some(props) = props else {
            return row.closedby;
        };
        if props.get(PropId::Closedby as u16).is_some() {
            return row.closedby;
        }
        popover_default_closedby(props.get(PropId::Popover as u16))
    }
}

impl Dialogs {
    pub fn entry(
        host: &HostRow,
        pressed: bool,
        links: Option<NativeTables>,
    ) -> Result<DialogEntry, String> {
        let props = &host.row.properties;
        let alert = props
            .string(StringProperty::RoleTokens)
            .is_some_and(|s| s.with_str(exact_core_plan::native_tables::is_alertdialog_role));
        let columns = props.carried();
        let prop = |id: PropId| columns.as_ref()?.get(id as u16);
        let popover = prop(PropId::Popover);
        let has_popover = popover.is_some();
        let dialog = props
            .string(StringProperty::SemanticTag)
            .is_some_and(|s| s == "dialog");
        let mut entry = DialogEntry {
            root: None,
            id: None,
            part: None,
        };
        if alert || dialog || has_popover {
            let label = props
                .owned(StringProperty::Label)
                .map_err(|e| format!("{e:?}"))?;
            let (mut closes, detents, grabber) = links
                .and_then(|l| l.dialog)
                .map_or_else(|| Ok((1, String::new(), 0)), |read| read(props))?;
            let kind = if alert {
                if closes == 2 {
                    2
                } else {
                    0
                }
            } else if has_popover {
                if prop(PropId::Closedby).is_none() {
                    if !cfg!(exact_android_canvas) {
                        closes = popover_default_closedby(popover);
                    } else if matches!(popover, Some(Value::Str(mode)) if *mode == "auto") {
                        closes = 2;
                    }
                }
                3
            } else {
                1
            };
            entry.root = Some(DialogRoot {
                id: props.string(StringProperty::Id),
                label,
                kind,
                accepts_modal: exact_core::DialogTarget::Modal.accepts(dialog, alert, has_popover),
                closes,
                detents,
                grabber,
                popover: has_popover,
            });
        }
        if links.is_some_and(|l| l.dialog_part.is_some())
            || has_popover
            || prop(PropId::ContextPopover).is_some()
        {
            entry.id = props
                .owned(StringProperty::Id)
                .map_err(|e| format!("{e:?}"))?;
            if columns.is_some() {
                entry.part = Some((props.clone(), pressed));
            }
        }
        Ok(entry)
    }

    pub fn visit(
        &mut self,
        host: &HostRow,
        pressed: bool,
        links: Option<NativeTables>,
    ) -> Result<(), String> {
        let entry = Self::entry(host, pressed, links)?;
        self.apply(host.node, entry);
        Ok(())
    }

    /// The node's held facts replaced by its entry.
    pub fn apply(&mut self, node: u32, entry: DialogEntry) {
        self.remove(node);
        if let Some(root) = entry.root {
            self.roots.insert(node, root);
        }
        if let Some(id) = entry.id {
            self.targets.entry(id.clone()).or_default().insert(node);
            self.ids.insert(node, id);
        }
        if let Some(part) = entry.part {
            self.parts.insert(node, part);
        }
    }

    #[cfg(all(exact_invokers, not(exact_core_no_std)))]
    pub(super) fn invoker(&self, node: u32) -> Option<()> {
        let c = self.parts.get(&node)?.0.carried()?;
        c.get(PropId::Commandfor as u16)
            .or_else(|| c.get(PropId::Popovertarget as u16))?;
        Some(())
    }

    pub fn has_dialog_binding(&self, node: u32) -> bool {
        self.roots.contains_key(&node)
            || self.ids.contains_key(&node)
            || self
                .parts
                .get(&node)
                .is_some_and(|(p, _)| has_dialog_prop(p))
    }

    pub fn in_dialog(&self, scene: &Snapshot, node: u32) -> bool {
        core::iter::successors(Some(node), |&x| scene.parent(x))
            .any(|x| self.roots.contains_key(&x))
    }

    pub fn remove(&mut self, node: u32) {
        self.roots.remove(&node);
        self.parts.remove(&node);
        remove_named_node(&mut self.targets, self.ids.remove(&node), node);
    }

    fn context_menu(&self, node: u32, props: &Properties) -> Option<ContextMenu> {
        let columns = props.carried()?;
        let Value::Str(id) = columns.get(PropId::ContextPopover as u16)? else {
            return None;
        };
        let target = id.with_str(|id| self.targets.get(id)?.first().copied())?;
        Some(ContextMenu::new(node, target))
    }

    // An alert's direct checkbox publishes its state on the control alone.
    fn suppression_checkbox(&self, scene: &Snapshot, node: u32) -> bool {
        scene
            .item(node)
            .is_some_and(|i| i.node.kind == Kind::Checkbox as u32)
            && scene
                .parent(node)
                .and_then(|p| self.roots.get(&p))
                .is_some_and(|r| r.kind == 0)
    }

    /// A dialog's title and actions can depend on any other descendant.
    /// A changed id can retarget a command or menu outside the delta.
    pub fn independent(&self, scene: &Snapshot, node: u32, next: Option<&DialogEntry>) -> bool {
        if UIKIT_BAR_MENUS
            && next
                .and_then(|e| e.part.as_ref())
                .and_then(|(p, _)| menus::context_id(p))
                .is_some_and(|id| {
                    self.parts
                        .get(&node)
                        .and_then(|(p, _)| menus::context_id(p))
                        != Some(id)
                })
        {
            return false;
        }
        if self.ids.get(&node) != next.and_then(|e| e.id.as_ref())
            || next.is_some_and(|e| e.root.is_some())
            || self.in_dialog(scene, node)
                && (next.is_none() || !self.suppression_checkbox(scene, node))
        {
            return false;
        }
        !next
            .and_then(|e| e.part.as_ref())
            .and_then(|(props, _)| props.carried())
            .is_some_and(|cols| {
                [
                    PropId::Commandfor,
                    PropId::Command,
                    PropId::Popovertarget,
                    #[cfg(exact_interest)]
                    PropId::Interestfor,
                ]
                .iter()
                .any(|p| cols.get(*p as u16).is_some())
            })
    }

    pub fn menu_for(
        &self,
        scene: &Snapshot,
        node: u32,
        entry: &DialogEntry,
    ) -> Option<ContextMenu> {
        if UIKIT_BAR_MENUS {
            menus::context_id(&entry.part.as_ref()?.0)?;
            return scene.row::<ContextMenu>(node).map(|(m, _)| *m);
        }
        self.context_menu(node, &entry.part.as_ref()?.0)
    }

    /// The dialog, part, context-menu, and command invocation rows, replacing those the tables held.
    pub fn publish(
        &self,
        tables: &mut exact_scene::Tables,
        links: Option<NativeTables>,
        numbers: &NodeNumbers,
        rows: &PublishedRows,
        reader: &ReaderProjection,
        _core: &exact_core::CoreSession,
    ) -> Result<(), String> {
        use exact_core_plan::native_tables::{is_popover_command, uikit_admits_popover_close};
        use exact_scene::{Dialog, DialogPart, Invocation};
        #[cfg(test)]
        assert!(!self.refuse_rebuild, "rebuilt unrelated dialogs");
        tables.sides.dialogs.clear();
        tables.sides.dialogparts.clear();
        tables.sides.invocations.clear();
        tables.sides.context_menus.clear();
        // The projection has already placed every row, including rows shifted by splices.
        let item_at = |node| {
            numbers
                .id(node)
                .and_then(|id| rows.index(id))
                .and_then(|at| tables.items.get(at))
                .filter(|item| item.node.node == node)
                .ok_or_else(|| format!("dialog node {node} has no matching published row"))
        };
        let menus = if HOST_POPOVERS {
            menus::Menus::default()
        } else {
            self.menus(reader, &tables.sides, item_at)?
        };
        #[cfg(exact_invokers)]
        let resolve = {
            use exact_core_plan::native_tables::invocation_scope;
            // The empty key keeps the first match in tree order across all rows.
            let mut targets = BTreeMap::new();
            for (&node, name) in &self.ids {
                let Some(slot) = numbers.id(node) else {
                    continue;
                };
                let candidate = (rows.index(slot), node);
                let named = targets.entry(name.as_str()).or_insert_with(BTreeMap::new);
                for key in [Vec::new(), invocation_scope(_core, slot)] {
                    let first = named.entry(key).or_insert(candidate);
                    *first = candidate.min(*first);
                }
            }
            move |node, name: &Text, popover: bool| {
                let named = name.with_str(|id| targets.get(id))?;
                let path = invocation_scope(_core, numbers.id(node)?);
                let (_, target) = (0..=path.len()).rev().find_map(|i| named.get(&path[..i]))?;
                let root = self.roots.get(target)?;
                let valid = (popover && root.popover) || (!popover && root.accepts_modal);
                valid.then_some(*target)
            }
        };
        let popover_target_cmd = |props: &Properties, _node: u32| -> Option<(u32, &'static str)> {
            let columns = props.carried()?;
            if columns.get(PropId::Commandfor as u16).is_some() {
                return None;
            }
            let Value::Str(target_name) = columns.get(PropId::Popovertarget as u16)? else {
                return None;
            };
            #[cfg(exact_invokers)]
            let target = resolve(_node, target_name, true)?;
            #[cfg(not(exact_invokers))]
            let target = target_name.with_str(|id| self.targets.get(id)?.first().copied())?;
            let action = match columns.get(PropId::Popovertargetaction as u16) {
                Some(Value::Str(a)) => a.with_str(|s| match s.to_ascii_lowercase().as_str() {
                    "show" => "show-popover",
                    "hide" => "hide-popover",
                    _ => "toggle-popover",
                }),
                _ => "toggle-popover",
            };
            let alert = self
                .roots
                .get(&target)
                .is_some_and(|r| r.popover && r.kind != 3);
            if uikit_admits_popover_close(false, action == "hide-popover", alert) {
                return Some((target, "close"));
            }
            (HOST_POPOVERS || menus.panels.contains(&target)).then_some((target, action))
        };
        for (&node, (props, _)) in &self.parts {
            let context = if UIKIT_BAR_MENUS {
                menus.resolve(reader, self, node, props)?
            } else {
                self.context_menu(node, props)
            };
            if let Some(menu) = context {
                side(&mut tables.sides, menu);
            }
            if UIKIT_BAR_MENUS {
                if let Some(&menu) = menus.openers.get(&node) {
                    side(
                        &mut tables.sides,
                        Invocation::new(node, menu, exact_scene::native_command("toggle-popover")?),
                    );
                    continue;
                }
                if menus.actions.contains(&node) {
                    continue;
                }
            }
            let Some(columns) = props.carried() else {
                continue;
            };
            let command = match columns.get(PropId::Command as u16) {
                Some(Value::Str(cmd)) => Some(cmd),
                _ => None,
            };
            if !cfg!(exact_invokers)
                && !HOST_POPOVERS
                && command.is_some_and(|cmd| cmd.with_str(is_popover_command))
            {
                return Err(POPOVER_ERR.into());
            }
            if columns.get(PropId::Popovertarget as u16).is_some() {
                if let Some((target, cmd_name)) = popover_target_cmd(props, node) {
                    side(
                        &mut tables.sides,
                        Invocation::new(node, target, exact_scene::native_command(cmd_name)?),
                    );
                } else if !cfg!(exact_invokers) && !HOST_POPOVERS {
                    return Err(POPOVER_ERR.into());
                }
            } else if let Some(Value::Str(id)) = columns.get(PropId::Commandfor as u16) {
                #[cfg(exact_invokers)]
                let target =
                    command.and_then(|c| resolve(node, id, c.with_str(is_popover_command)));
                #[cfg(not(exact_invokers))]
                let target = Some(id.with_str(|id| {
                    self.targets
                        .get(id)
                        .and_then(|nodes| nodes.first().copied())
                        .ok_or_else(|| {
                            format!(
                                "commandfor `{id}` has no target; give the dialog or popover that id"
                            )
                        })
                })?);
                if let Some(target) = target {
                    let command = match command {
                        Some(text) => text.with_str(exact_scene::native_command)?,
                        None => exact_scene::native_command("")?,
                    };
                    side(&mut tables.sides, Invocation::new(node, target, command));
                }
            }
            #[cfg(exact_interest)]
            if let Some(Value::Str(id)) = columns.get(PropId::Interestfor as u16) {
                if let Some(interest) = resolve(node, id, true) {
                    let (inv, _) = tables
                        .sides
                        .invocations
                        .entry(u64::from(node))
                        .or_insert_with(|| (Invocation::new(node, 0, 0), String::new()));
                    inv.interest = interest;
                }
            }
        }
        for (&node, root) in &self.roots {
            let mut lines = Vec::new();
            let mut stack: Vec<_> = item_at(node)?.children.iter().copied().rev().collect();
            while let Some(child) = stack.pop() {
                if self.roots.contains_key(&child) {
                    continue;
                }
                let item = item_at(child)?;
                let authored = self.parts.get(&child);
                let (part, destructive) = authored
                    .zip(links.and_then(|l| l.dialog_part))
                    .map_or(Ok((None, false)), |((props, _), read)| read(props))?;
                if item.node.kind == Kind::Button as u32 || menus.openers.contains_key(&child) {
                    let closes = if root.popover {
                        matches!(authored.and_then(|(props, _)| popover_target_cmd(props, child)), Some((target, "close" | "hide-popover")) if target == node)
                    } else {
                        authored
                            .and_then(|(props, _)| close_id(props))
                            .is_some_and(|id| root.id.as_ref() == Some(&id))
                    };
                    let style = if destructive {
                        2
                    } else {
                        u32::from(closes && !authored.is_some_and(|(_, pressed)| *pressed))
                    };
                    side(&mut tables.sides, DialogPart::new(child, node, 4, style));
                    continue;
                }
                let mut fallback = None;
                if item.node.kind == Kind::Text as u32 {
                    if let Some((_, text)) = tables
                        .sides
                        .texts
                        .get(&u64::from(child))
                        .filter(|(_, s)| !s.is_empty())
                    {
                        fallback = Some(if root.label.is_none() && lines.is_empty() {
                            1
                        } else {
                            2
                        });
                        lines.push(text.clone());
                    }
                }
                if let Some(part) = part.or(fallback) {
                    side(&mut tables.sides, DialogPart::new(child, node, part, 0));
                }
                stack.extend(item.children.iter().copied().rev());
            }
            let has_detents = matches!(root.kind, 1 | 3) && !root.detents.is_empty();
            let text = if has_detents {
                root.detents.clone()
            } else {
                exact_schema::confirmation::alert_text(root.label.as_deref(), &lines)
                    .0
                    .unwrap_or_default()
            };
            insert(
                &mut tables.sides,
                Dialog::new(
                    node,
                    root.kind,
                    u32::from(root.accepts_modal || root.popover),
                    root.closes,
                    u32::from(has_detents),
                    root.grabber,
                ),
                text,
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "native_dialog_tests.rs"]
mod dialog_tests;

pub(super) fn has_dialog_prop(props: &Properties) -> bool {
    let Some(c) = props.carried() else {
        return false;
    };
    [
        PropId::Popover,
        PropId::Popovertarget,
        PropId::Commandfor,
        PropId::Command,
        PropId::ContextPopover,
        #[cfg(exact_interest)]
        PropId::Interestfor,
    ]
    .into_iter()
    .any(|p| c.get(p as u16).is_some())
}

fn close_id(props: &Properties) -> Option<Text> {
    let columns = props.carried()?;
    match (
        columns.get(PropId::Command as u16)?,
        columns.get(PropId::Commandfor as u16)?,
    ) {
        (Value::Str(command), Value::Str(id)) if *command == "close" => Some(id.clone()),
        _ => None,
    }
}

mod present;
pub(super) use present::{field, present, press_feedback};

fn record_gesture(
    sides: &mut Sides,
    node: u32,
    row: &TextNode,
    style: Option<&ComputedStyle>,
    paint: Option<&PaintInputs<'_>>,
    presentation: Presentation,
) {
    let spec = if presentation.depth != 0 {
        if presentation.photo {
            "photo-transform()".to_owned()
        } else {
            String::new()
        }
    } else {
        let Some(columns) = row.properties.carried() else {
            return;
        };
        let Some(Value::Str(raw)) = columns.get(PropId::Dataset as u16) else {
            return;
        };
        let Some(spec) = raw
            .try_string()
            .ok()
            .and_then(|text| exact_core_plan::presentation::gesture_spec(&text))
        else {
            return;
        };
        spec
    };
    let mut mask = 0u32;
    let (tx, ty) = match paint.and_then(|p| p.translate) {
        Some([x, y]) => {
            mask |= 1 << 0;
            (x, y)
        }
        None => (0.0, 0.0),
    };
    let scale = match paint.and_then(|p| p.scale) {
        Some(s) => {
            mask |= 1 << 1;
            s
        }
        None => 1.0,
    };
    let rotate = paint
        .and_then(|p| p.rotation)
        .map(exact_core_plan::paint::Rotation::transform)
        .and_then(exact_core_plan::presentation::planar_degrees)
        .map_or(0., |angle| {
            mask |= 1 << 2;
            angle
        });
    let opacity = match paint.and_then(|p| p.opacity) {
        Some(o) => {
            mask |= 1 << 3;
            o
        }
        None => 1.0,
    };
    let height = match style.map(|s| s.height) {
        Some(StyleValue::Length(raw)) => {
            mask |= 1 << 4;
            raw as f32 / 64.0
        }
        Some(StyleValue::Points(bits)) => {
            mask |= 1 << 4;
            f32::from_bits(bits)
        }
        _ => 0.0,
    };
    insert(
        sides,
        exact_scene::Gesture::new(
            node,
            mask,
            tx,
            ty,
            scale,
            rotate,
            opacity,
            height,
            presentation.depth,
        ),
        spec,
    );
}

#[cfg(exact_scene_admission)]
pub(super) fn record_colour_scope(sides: &mut Sides, node: u32, paint: Option<&PaintInputs<'_>>) {
    use exact_core_plan::paint::ScopeColor;
    use exact_scene::{ColourScope, ScopeAccent, ScopeScheme};
    let Some(scope) = paint.and_then(PaintInputs::colour_scope) else {
        return;
    };
    let scheme = match scope.dark {
        Some(false) => ScopeScheme::Light,
        Some(true) => ScopeScheme::Dark,
        None => ScopeScheme::Inherit,
    };
    let resolve = |color| match color {
        ScopeColor::Auto => (ScopeAccent::Auto, 0, 0),
        ScopeColor::Pair([l, d]) => (ScopeAccent::Rgba, l, d),
        ScopeColor::Inherit => (ScopeAccent::Inherit, 0, 0),
    };
    let (accent, light, dark) = resolve(scope.accent);
    let (caret, caret_light, caret_dark) = resolve(scope.caret);
    side(
        sides,
        ColourScope::new(
            node,
            scheme as u32,
            accent as u32,
            light,
            dark,
            caret as u32,
            caret_light,
            caret_dark,
        ),
    );
}

#[cfg(all(test, not(any(exact_host_appkit, exact_android_canvas))))]
#[path = "native_menu_tests.rs"]
mod menu_tests;
