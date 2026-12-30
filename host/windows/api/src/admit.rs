//! What the packaged runner performs (LLP 1271.000 D3).
//!
//! These lists name what is accepted. A new style, property, event or command
//! is therefore refused until a change adds it here with its behaviour.
use crate::App;
use exact_core_plan::{
    native_tables::plan_uses_menu_placement, AdmissionSite, BindingKey, Mounts, StyleColumn,
};
use exact_plan::{BindingKind, BindingsRow, EventKind, NodesId, NodesRow, Plan, Value};
use exact_schema::{NodeType, PositionArea, PropId, StyleId};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

mod family;
mod styles;
use styles::{ANY, ONLY, UNFRAMED, VALUES};

/// The smallest prebuilt program that covers a plan (LLP 1271.000 D1).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Runner {
    Plain,
    Standard,
    #[cfg(feature = "picture-cache")]
    PictureCache,
    Script,
    /// Everything in `Script`, and WebView2 for an `iframe` (LLP 1271.009).
    Web,
    /// Everything in `Web`, and the reader of `event_streams` (LLP 1016.000 D11).
    Streams,
    /// Everything in `Streams`, and the client of WebSocket sources (LLP 1016.000 D14).
    Sockets,
}

impl Runner {
    /// What `exact setup` asks for. `PictureCache` is installed only for the apps that name it.
    pub const GENERAL: [Self; 6] = [
        Self::Plain,
        Self::Standard,
        Self::Script,
        Self::Web,
        Self::Streams,
        Self::Sockets,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Standard => "standard",
            #[cfg(feature = "picture-cache")]
            Self::PictureCache => "picture-cache",
            Self::Script => "script",
            Self::Web => "web",
            Self::Streams => "streams",
            Self::Sockets => "sockets",
        }
    }

    /// The executable beside the CLI, without its extension.
    pub fn program(self) -> String {
        format!("exact-windows-{}", self.name())
    }
}

/// Why the runner declines a plan, and where the author wrote it.
#[derive(Clone, Debug)]
pub struct Refusal {
    pub message: String,
    pub sites: Vec<AdmissionSite>,
}

impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Self {
            message,
            sites: Vec::new(),
        }
    }
}

const PROPS: &[PropId] = {
    use PropId::*;
    &[
        Text,
        Type,
        Id,
        TestId,
        SemanticTag,
        Lang,
        Disabled,
        Inert,
        DisabledStyled,
        FontShorthand,
        Href,
        HeadTitle,
        Value,
        AccessibilityLabel,
        AccessibilityRole,
        AccessibilityHeadingLevel,
        AccessibilityElementsHidden,
        AccessibilityChecked,
        Checked,
        Min,
        Max,
        Step,
        AccessibilitySelected,
        AccessibilityExpanded,
        AccessibilityPressed,
        AccessibilityBusy,
        AccessibilityControls,
        AccessibilityDescribedBy,
        Interestfor,
        NavigationKey,
        NavigationBack,
        NavigationBar,
        NavigationScroll,
        NavigationSource,
        Virtualized,
        ListRows,
        ListItemKey,
        EstimatedItemHeight,
        ReachMargin,
        Command,
        Commandfor,
        Closedby,
        // The compiler groups an alert this way. Its boxes are drawn as they are.
        AlertPart,
        Destructive,
        TextReservation,
        // The compiler writes a grouped list's look as styles.
        ListStyle,
        GroupedAction,
        GroupedRowSeparator,
        // Windows adds none of these items or keys, but an icon's menu reads `status-quit`.
        MenuRemove,
        MenuKeys,
        // These describe a phone's surroundings and have no effect in a window.
        ViewportFit,
        KeyboardDismissMode,
        // The web gives this scroller the page. A window scrolls the box.
        ScrollDocument,
    ]
};

/// What only a text field reads.
const FIELD: &[PropId] = {
    use PropId::*;
    &[
        Placeholder,
        InputMode,
        EnterKeyHint,
        HidesNavigationBar,
        Autocapitalize,
        Autocomplete,
        Autocorrect,
        Spellcheck,
        WritingSuggestions,
        Editable,
        Maxlength,
        Rows,
        Autofocus,
        AccessibilityInvalid,
    ]
};

const NODES: &[NodeType] = {
    use NodeType::*;
    &[
        View, Text, List, ScrollView, Pressable, Control, TextInput, Head, Image, Svg, WebView,
    ]
};

/// What only an image or a drawing reads.
const IMAGE: &[PropId] = &[PropId::ImageSource, PropId::Loading];
const VECTOR: &[PropId] = &[PropId::ViewBox, PropId::PreserveAspectRatio];

/// What only an `iframe` reads. [`crate::Art`] checks their values.
const FRAME: &[PropId] = &[PropId::Src, PropId::Sandbox];

/// What a button outside the page and its menu read (LLP 1271.005 D7 and D8).
const STATUS: &[PropId] = {
    use PropId::*;
    &[
        MenuPlacement,
        Title,
        Popovertarget,
        Popovertargetaction,
        Popover,
    ]
};

/// The control types that the host draws and operates.
const CONTROLS: &[&str] = &[
    "button", "submit", "progress", "checkbox", "radio", "switch", "range", "select", "file",
];

/// The single-line fields. Each edits plain text and differs in its keyboard.
const FIELDS: &[&str] = &[
    "text", "search", "email", "tel", "url", "number", "password",
];

const EVENTS: &[EventKind] = {
    use EventKind::*;
    &[
        Press,
        Key,
        Navigate,
        Reachstart,
        Reachend,
        Hover,
        Pointerdown,
        Pointermove,
        Pointerup,
        Pointercancel,
        Input,
        Compositionstart,
        Change,
        Submit,
        Load,
        Error,
        Close,
        Cancel,
        Message,
        Currententrychange,
        Navigatesuccess,
        Navigateerror,
    ]
};

const POINTER: &[EventKind] = &[
    EventKind::Pointerdown,
    EventKind::Pointermove,
    EventKind::Pointerup,
    EventKind::Pointercancel,
];

const COMMANDS: &[(&str, u64)] = &[
    ("focus", 0),
    ("focus", 1),
    ("setSelectionRange", 3),
    ("setSelectionRange", 4),
    ("preventDefault", 0),
    ("stopPropagation", 0),
    ("scrollIntoView", 4),
    ("scrollBy", 2),
    ("scrollBy", 3),
    ("showModal", 1),
    ("close", 0),
    ("close", 1),
    ("hideWindow", 0),
    ("requestFullscreen", 0),
    ("exitFullscreen", 0),
    ("blur", 0),
    ("copyText", 1),
    ("openURL", 1),
    ("saveFile", 4),
    ("showFile", 2),
    ("setScheme", 1),
    // The engine runs it, so no host sees the command.
    ("setMode", 2),
    ("setLocale", 1),
    (exact_plan::FORGET, 1),
    // The third argument says that it goes to an `iframe`.
    ("postMessage", 3),
    ("reload", 2),
    ("navigate", 2),
    ("traverseHistory", 2),
    ("stopLoading", 1),
];

/// The commands that app.json must allow.
const GRANTS: &[(&str, &str)] = &[
    ("copyText", "clipboard.write"),
    ("saveFile", "fs.write doc:/"),
];

/// Each rule that no list above holds. A program built before the rule then has
/// another digest.
const STANDARD: &[&str] = &[
    "translated",
    "menu bar",
    "shortcuts",
    "overlay",
    "text-fit",
    "hints",
    "textarea",
    "shapes that follow state",
    "pointer targets",
    "groups and second lines in a select",
    "key targets",
    "focus targets",
    "event streams",
    "packed fonts",
    "the marks of a slider",
    "pictures downloaded by TypeScript",
    "dialog backdrops with blur",
    "fitted frames",
    "links to the browser",
    "search tabs",
    "a client header to loopback",
    "a page that asks with POST",
    "pictures that a source answers",
    "what a transformed box holds",
    "inputmode on a surface",
    "scrollMetrics",
    "headers on a page GET",
    "the turn of the display",
];

/// The engine compares the plan's own schema digest when it admits the plan.
pub(crate) fn digest() -> String {
    let lists =
        format!("{ANY:?}{ONLY:?}{VALUES:?}{PROPS:?}{FIELD:?}{IMAGE:?}{VECTOR:?}{FRAME:?}{UNFRAMED:?}{STATUS:?}{NODES:?}{CONTROLS:?}{FIELDS:?}{EVENTS:?}{COMMANDS:?}{GRANTS:?}{STANDARD:?}");
    Sha256::digest(lists)[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

struct Report<'a> {
    plan: &'a Plan,
    refusals: Vec<Refusal>,
    /// The page has a control that the plain program does not draw.
    controls: bool,
    head: bool,
    /// Some box has a transform.
    scales: bool,
    uniform: bool,
    /// The menus that buttons in the notification area open.
    menus: BTreeSet<&'a str>,
    /// The ids that `interestfor` names, and the elements that have them.
    hints: BTreeSet<&'a str>,
    tips: BTreeSet<NodesId>,
}

/// The literal text of a node's property.
fn literal<'a>(plan: &'a Plan, node: &NodesRow, prop: PropId) -> Option<&'a str> {
    let mut bindings = node.bindings.iter().map(|id| plan.binding(id));
    let found = bindings.find(|b| b.is_prop(prop))?;
    found.direct_text(plan).map(str::trim)
}

/// Whether the element is a hint that `interestfor` opens.
fn hint(plan: &Plan, node: &NodesRow, named: &BTreeSet<&str>) -> bool {
    let text = |prop| literal(plan, node, prop);
    text(PropId::Id).is_some_and(|id| named.contains(id))
        && match text(PropId::Popover) {
            Some("manual") => text(PropId::AccessibilityRole) == Some("tooltip"),
            kind => kind == Some("hint"),
        }
}

fn placed(plan: &Plan, node: &NodesRow) -> bool {
    literal(plan, node, PropId::MenuPlacement) == Some("status")
}

impl Report<'_> {
    /// One finding for each construct, with every place that uses it.
    fn refuse(&mut self, message: String, site: Option<AdmissionSite>) {
        match self.refusals.iter_mut().find(|r| r.message == message) {
            Some(found) => found.sites.extend(site),
            None => self.refusals.push(Refusal {
                message,
                sites: site.into_iter().collect(),
            }),
        }
    }

    /// Why the pointer events of an element would not reach it.
    fn unheard(&self, kind: NodeType, node: &NodesRow) -> Option<&'static str> {
        if kind == NodeType::TextInput {
            return Some(FIELD_POINTER);
        }
        let around = exact_core_plan::ancestor_nodes(self.plan, node.parent, node.arm);
        self.run(kind, &around).then_some(RUN_POINTER)
    }

    /// Whether this is a `text` inside another one, which the painter draws as one paragraph.
    fn run(&self, kind: NodeType, around: &[NodesId]) -> bool {
        let mut around = around.iter().map(|&id| self.plan.node(id).node_type);
        kind == NodeType::Text && around.any(|n| n == NodeType::Text as u8)
    }

    /// Whether the element acts on a press of its own. The value of a bound href may
    /// change at runtime.
    fn acts(&self, node: &NodesRow) -> bool {
        exact_core_plan::handles(self.plan, node, EventKind::Press)
            || exact_core_plan::node_bindings(self.plan, node)
                .any(|b| b.is_prop(PropId::Href) && b.direct_text(self.plan) != Some(""))
    }

    /// Why an element would not take the focus that its `tabindex` asks for.
    fn unfocusable(&self, kind: NodeType, node: &NodesRow, tip: bool) -> Option<&'static str> {
        if literal(self.plan, node, PropId::SemanticTag) == Some("option") {
            return Some(OPTION_FOCUS);
        }
        // These take the focus without a `tabindex` too.
        let control = match kind {
            NodeType::Pressable | NodeType::TextInput | NodeType::WebView => true,
            NodeType::Control => literal(self.plan, node, PropId::Type) != Some("progress"),
            NodeType::Text | NodeType::View => self.acts(node),
            _ => false,
        };
        if control && self.tips.is_empty() {
            return None;
        }
        let around = exact_core_plan::ancestor_nodes(self.plan, node.parent, node.arm);
        if tip || around.iter().any(|id| self.tips.contains(id)) {
            return Some(HINT_FOCUS);
        }
        if control {
            return None;
        }
        if self.run(kind, &around) {
            return Some(RUN_FOCUS);
        }
        let presses = |id: &NodesId| {
            let around = self.plan.node(*id);
            around.node_type == NodeType::Pressable as u8 || self.acts(&around)
        };
        around.iter().any(presses).then_some(INNER_FOCUS)
    }

    /// Name the element that cannot follow its transformed layer.
    fn misplaced(&self, id: NodesId, kind: NodeType, node: &NodesRow) -> Option<&'static str> {
        let dialog =
            |node: &NodesRow| literal(self.plan, node, PropId::SemanticTag) == Some("dialog");
        let leaves = |b: BindingsRow| {
            let flows = |v: &Value| matches!(v.as_str(), Some("static" | "relative" | "absolute"));
            let values = exact_core_plan::literal_values(self.plan, &b);
            b.is_style(StyleId::PositionType) && !values.is_some_and(|all| all.iter().all(flows))
        };
        let element = match kind {
            NodeType::TextInput => "a text field",
            NodeType::WebView => "an `iframe`",
            NodeType::Canvas => "a `canvas`",
            NodeType::ScrollView => "a `scroll`",
            NodeType::List => "a list",
            NodeType::Control if literal(self.plan, node, PropId::Type) == Some("range") => {
                "a slider"
            }
            _ if dialog(node) => "a `dialog`",
            _ if exact_core_plan::node_bindings(self.plan, node).any(leaves) => {
                "a sticky or fixed box"
            }
            _ => return None,
        };
        // A dialog cuts off its own path. Other calls can still be in a transformed box.
        let mut cache = Default::default();
        let mounts: Mounts = Mounts::new(self.plan, &mut cache);
        let stop = |id, _, _| dialog(&self.plan.node(id));
        mounts
            .ancestors_until(Some(id), None, None, stop)
            .into_iter()
            .any(|id| exact_core_plan::presentation::transforms_box(self.plan, &self.plan.node(id)))
            .then_some(element)
    }

    /// Whether a key can come to an element: it, or one inside it, can have the focus.
    fn hears_keys(&self, kind: NodeType, node: &NodesRow) -> bool {
        let mut bindings = node.bindings.iter().map(|id| self.plan.binding(id));
        let stops = bindings.any(|b| b.is_prop(PropId::TabIndex));
        match kind {
            // The document in it takes the keys.
            NodeType::WebView => false,
            _ if stops => true,
            NodeType::Text => exact_core_plan::has_press_action(self.plan, node),
            NodeType::Image | NodeType::Svg => false,
            NodeType::Control => literal(self.plan, node, PropId::Type) != Some("progress"),
            _ => true,
        }
    }

    fn node(&mut self, id: NodesId, node: &NodesRow, leaf: &dyn Fn(NodesId) -> bool) {
        let site = AdmissionSite::Node(id);
        let Some(kind) = NodeType::from_wire(node.node_type) else {
            return self.refuse("Windows does not know this element.".into(), Some(site));
        };
        // The vector compiler checks a drawing's parts and paint.
        if kind.is_svg_element() {
            return;
        }
        #[cfg(feature = "surfaces")]
        let canvas = kind == NodeType::Canvas && node.surface.is_some();
        #[cfg(not(feature = "surfaces"))]
        let canvas = false;
        if kind == NodeType::Canvas && !canvas && exact_core_plan::uses_canvas_capture(self.plan) {
            let message = "On Windows give `captureScreenshot` the id of a `canvas` with a Rust drawer listed in `surfaces` in app.json.";
            return self.refuse(message.into(), Some(site));
        }
        if !canvas && !NODES.contains(&kind) {
            let name = kind.name();
            return self.refuse(format!("Windows does not show `{name}` yet."), Some(site));
        }
        if kind == NodeType::Head {
            let first = !std::mem::replace(&mut self.head, true);
            if !first || !exact_core_plan::permanent_title(self.plan, node) {
                self.refuse(HEAD.into(), Some(site));
            }
        }
        let hears = |kinds: &[EventKind]| {
            let mut events = node.handlers.iter().map(|id| self.plan.handler(id).event);
            events.any(|event| kinds.contains(&event))
        };
        let accepted = match kind {
            NodeType::Control => CONTROLS,
            NodeType::TextInput => FIELDS,
            _ => &[],
        };
        if !accepted.is_empty() {
            let bindings = node.bindings.iter().map(|id| self.plan.binding(id));
            let mut types =
                bindings.filter(|b| b.kind == BindingKind::Prop && b.id == PropId::Type as u16);
            // An input without a type takes plain text.
            let types = match types.next() {
                Some(b) => exact_core_plan::literal_values(self.plan, &b),
                None if kind == NodeType::TextInput => Some(Vec::new()),
                None => None,
            };
            let names = types.as_ref().map(|all| all.iter().map(Value::as_str));
            match names {
                Some(names) => {
                    for name in names {
                        let name = name.unwrap_or("untyped");
                        self.controls |= !["button", "submit"].contains(&name);
                        if name == "password" && hears(&[EventKind::Compositionstart]) {
                            self.refuse("Windows disables composition in a password field. Remove `compositionstart` and handle `input` instead.".into(), Some(site));
                        }
                        if accepted.contains(&name) {
                            continue;
                        }
                        let message = format!("Windows does not operate `{name}` controls yet.");
                        self.refuse(message, Some(site));
                    }
                }
                None => self.refuse("Windows needs a literal control type.".into(), Some(site)),
            }
        }
        if hears(POINTER) {
            if let Some(why) = self.unheard(kind, node) {
                self.refuse(why.into(), Some(site));
            }
        }
        if hears(&[EventKind::Key]) && !self.hears_keys(kind, node) {
            self.refuse(UNFOCUSED.into(), Some(site));
        }
        // A tooltip of the system shows text alone.
        if !self.tips.is_empty() && !matches!(kind, NodeType::View | NodeType::Text) {
            let around = exact_core_plan::ancestor_nodes(self.plan, node.parent, node.arm);
            if around.iter().any(|id| self.tips.contains(id)) {
                self.refuse(HINT.into(), Some(site));
            }
        }
        if self.scales {
            if let Some(element) = self.misplaced(id, kind, node) {
                let where_to = if literal(self.plan, node, PropId::SemanticTag) == Some("dialog") {
                    "inside the `dialog`"
                } else {
                    "that does not contain it"
                };
                self.refuse(format!("Windows does not scale, turn or move {element}. Move `translate`, `rotate`, `scale` or `transform` to a box {where_to}."), Some(site));
            }
        }
        let tip = self.tips.contains(&id);
        for index in node.bindings.iter() {
            let binding = self.plan.binding(index);
            let site = AdmissionSite::NodeBinding(id, index);
            if canvas && binding.is_prop(PropId::InputMode) {
                // This hint opens a software keyboard on Android. The Windows drawer
                // keeps receiving physical keys in either mode.
                let modes = exact_core_plan::literal_values(self.plan, &binding);
                let supported = |value: &Value| {
                    value.as_str().is_some_and(|s| {
                        s.eq_ignore_ascii_case("text") || s.eq_ignore_ascii_case("none")
                    })
                };
                if !modes.is_some_and(|all| all.iter().all(supported)) {
                    let why = "Use `text` or `none` for `inputmode` on a canvas.";
                    self.refuse(why.into(), Some(site));
                }
                continue;
            }
            if canvas && binding.is_style(StyleId::TouchAction) {
                let value = exact_core_plan::literal_value(self.plan, &binding);
                if !matches!(
                    value.as_ref().and_then(|v| v.as_str()),
                    Some("auto" | "none" | "pan-x" | "pan-y")
                ) {
                    let why =
                        "Use auto, none, pan-x or pan-y as a literal touch-action on a canvas.";
                    self.refuse(why.into(), Some(site));
                }
                continue;
            }
            if binding.kind == BindingKind::Style && binding.id == StyleId::Fit as u16 {
                let mut cache = Default::default();
                let mounts: Mounts = Mounts::new(self.plan, &mut cache);
                if !exact_core_plan::shrinks_one_line(&mounts, id, &binding, leaf) {
                    self.refuse(FIT.into(), Some(site));
                }
                continue;
            }
            // The system draws a tooltip's surface.
            if tip && binding.is_prop(PropId::DefaultSurface) {
                continue;
            }
            if tip && binding.is_style(StyleId::PositionArea) {
                let place = exact_core_plan::literal_value(self.plan, &binding);
                let place = place.and_then(|v| PositionArea::from_name(v.as_str()?.trim()));
                if place.is_none() {
                    self.refuse(PLACE.into(), Some(site));
                }
                continue;
            }
            if (binding.is_prop(PropId::Accept)
                || binding.is_prop(PropId::Multiple)
                || binding.is_prop(PropId::Webkitdirectory))
                && exact_core_plan::file_input(self.plan, node)
            {
                if binding.is_prop(PropId::Webkitdirectory)
                    && exact_core_plan::takes_folder(self.plan, node)
                {
                    self.refuse("Windows cannot choose a folder in a file input. Replace `webkitdirectory` with `multiple` to choose individual files.".into(), Some(site));
                }
                continue;
            }
            if binding.is_prop(PropId::Name)
                && kind == NodeType::Control
                && literal(self.plan, node, PropId::Type) == Some("radio")
            {
                continue;
            }
            if binding.is_prop(PropId::Target) {
                if !exact_core_plan::opens_browser(self.plan, node, &["https://", "http://"]) {
                    self.refuse(BLANK.into(), Some(site));
                }
                continue;
            }
            if binding.is_prop(PropId::Rel) && exact_core_plan::marks_search_tab(self.plan, node) {
                continue;
            }
            // The compiler marks an option with two texts by its rows.
            if binding.is_prop(PropId::Rows)
                && exact_core_plan::option_lines(self.plan).any(|option| option == id)
            {
                continue;
            }
            match STATUS.iter().find(|p| binding.is_prop(**p)) {
                Some(prop) => self.status(node, *prop, site),
                None if binding.is_prop(PropId::TabIndex) => {
                    if let Some(why) = self.unfocusable(kind, node, tip) {
                        self.refuse(why.into(), Some(site));
                    }
                }
                // Pages change at once. The shared painter reads the dialog's tint. A frame without
                // a height always takes that of its document.
                None if binding.is_prop(PropId::Dataset)
                    && (exact_core_plan::page_motion::only_blocks(self.plan, node)
                        || exact_core_plan::backdrops::only_block(self.plan, node)
                        || exact_core_plan::presentation::only_fits_document(self.plan, node)) => {}
                None => self.binding(kind, &binding, site),
            }
        }
    }

    fn status(&mut self, node: &NodesRow, prop: PropId, site: AdmissionSite) {
        let text = |prop| literal(self.plan, node, prop);
        let opens = |prop| text(prop).is_some_and(|id| self.menus.contains(id));
        let button = placed(self.plan, node);
        let (done, message) = match prop {
            // The compiler accepts only a literal place that a system can have.
            PropId::MenuPlacement => return,
            PropId::Title => (button, TITLE),
            PropId::Popover if !opens(PropId::Id) && hint(self.plan, node, &self.hints) => {
                return;
            }
            PropId::Popover => (
                opens(PropId::Id)
                    && text(prop) == Some("auto")
                    && text(PropId::AccessibilityRole) == Some("menu"),
                POPOVER,
            ),
            // A row of the menu closes it.
            _ => (
                opens(PropId::Popovertarget)
                    && button != (text(PropId::Popovertargetaction) == Some("hide")),
                POPOVER,
            ),
        };
        if !done {
            self.refuse(message.into(), Some(site));
        }
    }

    fn binding(&mut self, on: NodeType, b: &BindingsRow, site: AdmissionSite) {
        match b.kind {
            BindingKind::Style => match StyleId::from_bit(b.id.into()) {
                Some(style) => self.style(on, style, b, site),
                None => self.refuse("Windows does not know this style.".into(), Some(site)),
            },
            BindingKind::Prop => match PropId::from_wire(b.id) {
                Some(_) if exact_core_plan::presentation::authored_swipe_group(self.plan, b) => {
                    self.refuse(
                        "Windows does not support SwipeActions. Use explicit action buttons."
                            .into(),
                        Some(site),
                    )
                }
                Some(_) if exact_core_plan::presentation::optional_sidebar(self.plan, b) => (),
                Some(PropId::AccessibilityKeyShortcuts) => {
                    // Windows takes its own key and F10, and Alt with a letter opens a menu.
                    let sent = |chord: &str| {
                        !chord.contains("Meta+")
                            && (!chord.contains("Alt+") || chord.contains("Arrow"))
                            && !chord.ends_with("F10")
                    };
                    let keys = |v: &Value| {
                        let mut chords = v.as_str().unwrap_or("").split_whitespace().peekable();
                        chords.peek().is_none() || chords.any(sent)
                    };
                    let values = exact_core_plan::literal_values(self.plan, b);
                    if values.is_some_and(|all| !all.iter().all(keys)) {
                        self.refuse(CHORD.into(), Some(site));
                    }
                }
                Some(PropId::Decorations) => self.refuse(
                    "Windows does not support `decorations`. Omit it or target the web, iOS or macOS. Android supports it on plain fields."
                        .into(),
                    Some(site),
                ),
                // The compiler adds this table to a field with `decorations`.
                Some(PropId::DecorationStyles) => (),
                Some(PropId::ButtonStyle) if on == NodeType::Control && b.direct_text(self.plan) == Some("bordered-prominent") => (),
                Some(prop) if PROPS.contains(&prop) => (),
                // A slider marks its suggestions. A text field cannot offer any.
                Some(PropId::List) if on == NodeType::Control => (),
                Some(prop) if on == NodeType::TextInput && FIELD.contains(&prop) => (),
                Some(prop) if on == NodeType::Image && IMAGE.contains(&prop) => (),
                Some(prop) if on == NodeType::Svg && VECTOR.contains(&prop) => (),
                Some(prop) if on == NodeType::WebView && FRAME.contains(&prop) => (),
                Some(prop) => self.refuse(
                    match prop.widget_aria() {
                        Some(attr) => {
                            format!(
                                "Windows does not support `{}`. Remove it for Windows.",
                                attr.name
                            )
                        }
                        None if matches!(prop, PropId::KeyboardContext | PropId::KeyboardAccessory | PropId::TextAxis | PropId::Screencapture | PropId::Screenbrightness) => {
                            exact_core_plan::lists::repair_for(&format!("prop.{}", prop.name()))
                                .expect("a repair")
                                .into()
                        }
                        None if prop == PropId::SmartInsertDelete => {
                            "Only iOS and macOS turn off the spaces around a pasted word. Omit `-exact-smart-insert-delete` from the Windows entry.".into()
                        }
                        None if prop == PropId::TransferType => {
                            "Windows does not drag an item from one element to another. Put a Move button beside it.".into()
                        }
                        None => format!("Windows does not support the property {prop:?} yet."),
                    },
                    Some(site),
                ),
                None => self.refuse("Windows does not know this property.".into(), Some(site)),
            },
        }
    }
}

const FIT: &str =
    "Put `text-fit` on a `text` that has a literal `white-space=\"nowrap\"` and no elements inside it. To shrink the title of a `button`, put that `text` in a `button appearance=\"none\"`. Windows keeps the font size of any other text. To cut a long line off, use `white-space=\"nowrap\" overflow=\"hidden\" text-overflow=\"ellipsis\"`.";

const HEAD: &str =
    "Windows shows the title of one `head`, directly under the root view and outside any `if`.";

const CHORD: &str =
    "Windows does not give an app these keys. Write `Mod` in place of `Meta` in `aria-keyshortcuts`, use `Alt` only with an arrow key and leave F10 out.";

const TITLE: &str =
    "Windows shows a `title` only for a button with `-exact-menu=\"status\"`. Use `aria-label` to name an element.";

const POPOVER: &str =
    "Windows opens a popover only as the menu of a button with `-exact-menu=\"status\"`. Give it an `id`, `popover=\"auto\"` and `role=\"menu\"`, name it in the button's `popovertarget`, and write `popovertarget` and `popovertargetaction=\"hide\"` on each row.";

const HINT: &str =
    "Windows shows a hint as text in a tooltip of the system. Put only `text` in the element that `interestfor` names, or show a picture and a control in a `dialog`.";

const UNFOCUSED: &str =
    "Windows sends `keydown` from the element that has the focus and to those around it. This element never has the focus. Put `keydown` on a field, a button or the root of the page, or give an element other than an `iframe` a `tabindex`.";

const RUN_FOCUS: &str =
    "Windows gives no focus to a `text` inside another `text` unless it has a `press` or a nonempty `href`. Put `tabindex` on the outer `text`, or put this `text` beside it in a `row`.";

const HINT_FOCUS: &str =
    "Windows shows the hint in a system tooltip that cannot take focus. Put `tabindex` on the element with `interestfor` instead.";

const OPTION_FOCUS: &str =
    "Windows gives no focus of its own to an `option`. Put `tabindex` on the `select` or the `input` that offers it.";

const INNER_FOCUS: &str =
    "Windows gives no focus of its own to a part of a button, a link or an element with `press`. A screen reader reads those as one. Put `tabindex` on the outer element, or put this element beside it.";

const FIELD_POINTER: &str =
    "Windows does not send `pointerdown`, `pointermove`, `pointerup` or `pointercancel` from a text field, because the field takes the mouse while it has the focus. Use `input` and `change`.";

const RUN_POINTER: &str =
    "Windows does not send `pointerdown`, `pointermove`, `pointerup` or `pointercancel` from a `text` inside another `text`. Put the handlers on the outer `text`, or put this `text` beside it in a `row`.";

const BLANK: &str =
    "Windows opens a link with `target=\"_blank\"` in the person's browser. Start its `href` with https://, or remove `target` or `window`.";

const PLACE: &str =
    "Windows needs a literal `position-area` on a hint, such as `bottom` or `right`.";

const OVERFLOW: &str =
    "Windows scrolls only a `scroll` or a list. Use one in place of `overflow` on this element.";

/// What stops a box from becoming a scroll view, for the compiler's search.
pub fn scrolling(plan: &Plan, app: &App) -> Vec<String> {
    let refusals = admit(plan, app).err().unwrap_or_default();
    let messages = refusals.into_iter().map(|r| r.message);
    messages.filter(|m| m != OVERFLOW).collect()
}

/// Choose the program for a plan, or name everything that it cannot perform.
pub fn admit(plan: &Plan, app: &App) -> Result<Runner, Vec<Refusal>> {
    let hints = exact_linux_api::hints::named(plan);
    let nodes = plan.nodes.iter().enumerate();
    let tips = nodes
        .filter(|(_, node)| hint(plan, node, &hints))
        .map(|(index, _)| NodesId(index as u32));
    let mut report = Report {
        plan,
        tips: tips.collect(),
        refusals: Vec::new(),
        controls: false,
        head: false,
        scales: plan
            .bindings
            .iter()
            .any(|b| exact_core_plan::presentation::transform_binding(&b)),
        uniform: app.uniform,
        menus: plan
            .nodes
            .iter()
            .filter(|n| placed(plan, n))
            .filter_map(|n| literal(plan, &n, PropId::Popovertarget))
            .collect(),
        hints,
    };
    #[cfg(feature = "surfaces")]
    for row in plan.surfaces.iter() {
        let name = plan.str(row.name);
        if !app.surfaces.iter().any(|s| s == name) {
            report.refuse(
                format!("Name the Rust type of surface {name:?} under surfaces in app.json."),
                None,
            );
        }
    }
    let status = plan_uses_menu_placement(plan, "status");
    let leaf = exact_core_plan::leaf_test(plan);
    for (index, node) in plan.nodes.iter().enumerate() {
        report.node(NodesId(index as u32), &node, &leaf);
    }
    for (index, handler) in plan.handlers.iter().enumerate() {
        if !EVENTS.contains(&handler.event) {
            let owner = plan
                .nodes
                .iter()
                .position(|n| n.handlers.iter().any(|id| id.0 == index as u32));
            if cfg!(feature = "surfaces")
                && handler.event == EventKind::Capture
                && owner.is_some_and(|n| plan.node(NodesId(n as u32)).surface.is_some())
            {
                continue;
            }
            let swipe = handler.event == EventKind::Toggle
                && owner.is_some_and(|n| {
                    let node = plan.node(NodesId(n as u32));
                    exact_core_plan::presentation::has_swipe(plan, &node)
                });
            report.refuse(
                if swipe {
                    "Windows does not support `toggle` on a row with swipe actions. Only iOS, Android and macOS report it. Use explicit action buttons.".into()
                } else if handler.event == EventKind::Capture {
                    "On Windows put `capture` on a `canvas` with a Rust `surface` listed in app.json.".into()
                } else if handler.event == EventKind::Keyup {
                    "Windows does not deliver `keyup` yet. Use `keydown`.".into()
                } else if handler.event == EventKind::Keycapture {
                    "Windows does not deliver `keycapture` yet. Put `keydown` on the element that has the focus, or name the chord in the `aria-keyshortcuts` of a button.".into()
                } else if handler.event == EventKind::Blur && owner.is_some_and(|n| {
                    literal(plan, &plan.node(NodesId(n as u32)), PropId::InputMode)
                        .is_some_and(|mode| mode.eq_ignore_ascii_case("decimal"))
                }) {
                    "Windows does not deliver `blur`, which numeric `bind` with `inputmode=\"decimal\"` needs. Bind a string and call `parseNumber` from a button action.".into()
                } else if matches!(handler.event, EventKind::Scrolldragstart | EventKind::Scrolldragend) {
                    format!("Windows does not deliver the event {:?} yet. Nothing on Windows reports a finger on a list. To load more rows, use `reachend` on a virtualized `list`.", handler.event)
                } else if handler.event == EventKind::Accessibilityfocuschange {
                    "Windows does not deliver `accessibilityfocuschange`. Keep the controls on screen.".into()
                } else if handler.event == EventKind::Truncationchange {
                    "Windows does not deliver `truncationchange` yet. Always offer the full text.".into()
                } else if handler.event == EventKind::Scrollsnapchange {
                    "Windows does not deliver `scrollsnapchange` yet, and nothing there reports where a scroller comes to rest. Let the reader choose with a button on each card.".into()
                } else if matches!(handler.event, EventKind::Pinch | EventKind::Pinchrelease) {
                    format!("Windows does not deliver `{}` yet. Put buttons beside it that run the same action.", handler.event.name())
                } else {
                    format!("Windows does not deliver the event {:?} yet.", handler.event)
                },
                owner.map(|n| AdmissionSite::Node(NodesId(n as u32))),
            );
        }
    }
    // The plain program answers a press only inside the page.
    let commands = [
        PropId::MenuPlacement,
        PropId::AccessibilityKeyShortcuts,
        PropId::Interestfor,
    ];
    let mut bindings = plan.bindings.iter();
    // Its keys leave out most characters that a person types.
    let keys = plan.handlers.iter().any(|h| h.event == EventKind::Key);
    let mut outside = keys;
    outside |= bindings.any(|b| commands.iter().any(|prop| b.is_prop(*prop)));
    outside |= plan.bindings.iter().any(|b| {
        let href = b.kind == BindingKind::Prop && b.id == PropId::Href as u16;
        let inside = |v: &Value| v.as_str().is_some_and(|s| s.starts_with('/'));
        let all = |values: Vec<Value>| values.iter().all(inside);
        href && !exact_core_plan::literal_values(plan, &b).is_some_and(all)
    });
    let fields = plan
        .nodes
        .iter()
        .any(|n| n.node_type == NodeType::TextInput as u8);
    exact_core_plan::any_command(plan, |name, arity| {
        if name == "setSelectionRange" && !fields {
            report.refuse("Windows needs an `input` or `textarea` for `setSelectionRange`. Add the field or remove the command.".into(), None);
        }
        outside |= matches!(
            (name, arity),
            (
                "blur"
                    | "copyText"
                    | "hideWindow"
                    | "openURL"
                    | "saveFile"
                    | "showFile"
                    | "setScheme",
                _
            ) | ("close" | "focus", 0)
        );
        if name == "hideWindow" && !app.window.keep_running && !status {
            report.refuse(
                "hideWindow() requires a primary window with keepRunning or a status item. Set `\"keepRunning\": true` under `host.windows.window` in app.json, or put `-exact-menu=\"status\"` on a button, so that the person can bring the window back.".into(),
                None,
            );
        }
        #[cfg(not(feature = "preview"))]
        if name == "showFile" {
            report.refuse(
                "Use the standard Windows runner for `showFile`.".into(),
                None,
            );
        }
        #[cfg(feature = "preview")]
        if name == "showFile" && app.preview_reads().next().is_none() {
            report.refuse(
                "`showFile` needs a read grant in app.json, such as `fs.read app:/data`.".into(),
                None,
            );
        }
        let grant = GRANTS.iter().find(|(command, _)| *command == name);
        if let Some((_, grant)) = grant.filter(|(_, g)| !app.grants.iter().any(|a| a == g)) {
            report.refuse(
                format!("`{name}` needs \"{grant}\" in the grants of app.json."),
                None,
            );
        }
        if matches!(name, "navigate" | "traverseHistory" | "stopLoading")
            && !exact_core_link::reader::web_pages(plan)
        {
            report.refuse(
                "`navigate`, `traverseHistory` and `stopLoading` move an `iframe` that shows a web page on Windows. This app has none. Give the `iframe` an address that starts with https:// as its first page.".into(),
                None,
            );
        }
        if let Some(action) = name.strip_prefix(exact_plan::MOTION_THEN) {
            report.refuse(
                format!("Remove `motion(…, then={action})` from the Windows entry. Windows plays no transition, so each change already shows at once: do what `{action}` does in this action."),
                None,
            );
        } else if name.starts_with(exact_plan::SELECTION_THEN) {
            report.refuse("Remove `then=` from `setSelectionRange` on Windows. The field cannot report the result.".into(), None);
        } else if let Some(action) = exact_plan::command_result(name) {
            report.refuse(
                format!("Windows does not run `{action}` when a command names it in `then=` yet."),
                None,
            );
        } else if !COMMANDS.contains(&(name, arity))
            && !(cfg!(feature = "surfaces")
                && matches!((name, arity), ("postMessage", 2) | ("captureScreenshot", 3))
                && !plan.surfaces.is_empty())
        {
            let known = COMMANDS.iter().any(|(command, _)| *command == name);
            let message = match known {
                _ if matches!(name, "canOpenURL" | "openURL") => format!("Windows cannot report a result for `{name}`. Use `openURL(url)` with the web link."),
                true => format!("Windows does not run `{name}` with these arguments yet."),
                false if name == "captureScreenshot" => "Windows does not run the command `captureScreenshot` without a Rust surface. Give it the id of a `canvas` whose drawer is listed in `surfaces` in app.json.".into(),
                false if name == "showPicker" => "Windows does not admit `command.showPicker`. Remove the call from the Windows entry.".into(),
                false if name == "motion" => "Remove `motion(transition=\"none\")` from the Windows entry. Windows plays no transition, so each change already shows at once.".into(),
                false => {
                    let repair = exact_core_plan::lists::repair_for(&format!("command.{name}"));
                    let repair = repair.map(|text| format!(" {text}.")).unwrap_or_default();
                    format!("Windows does not run the command `{name}` yet.{repair}")
                }
            };
            report.refuse(message, None);
        }
        false
    });
    if let Some(refusal) = exact_core_plan::modes::refusal(plan) {
        report.refuse(refusal, None);
    }
    for resource in &plan.resources {
        let name = plan.str(resource.source);
        if name == "exactViewport"
            && plan
                .field_index(resource.ty, "prefersReducedResourceUsage")
                .is_some()
        {
            let repair = exact_core_plan::lists::RESOURCE_USAGE;
            report.refuse(format!("{repair}."), None);
        }
        if exact_plan::host_owned_source(name)
            && !(plan.type_(resource.ty).fields.len == 1
                && exact_core_plan::visible_rows(plan, &resource).is_some())
            && !(cfg!(feature = "surfaces") && name == "exactSurface" && !plan.surfaces.is_empty())
            && ![
                "exactTime",
                "exactPage",
                "exactViewport",
                exact_plan::FRAMES,
            ]
            .contains(&name)
        {
            let mut message = if name == "exactGeometry" {
                "Windows supplies only `scroll.visibleKeys` in `exactGeometry`. Remove other fields from the geometry shape.".into()
            } else {
                format!("Windows does not supply `{name}()` yet.")
            };
            if exact_core_plan::geometry_tab_presentation(plan, &resource) {
                message.push_str(" Only UIKit and AppKit report `tabBarPlacement` and `isTabBarShowingSections`. Omit these fields and always show the page shortcuts.");
            }
            if exact_core_plan::geometry_tab_accessory(plan, &resource) {
                message.push_str(" Only UIKit reports `tabAccessoryEnvironment`. Omit this field and use an accessory layout that fits both placements.");
            }
            if exact_core_plan::geometry_size_classes(plan, &resource) {
                message.push_str(" Only iOS reports `horizontalSizeClass` and `verticalSizeClass`. Remove the geometry resource here or use the width and height of `exactViewport()` for window breakpoints.");
            }
            if let Some(repair) = exact_core_plan::lists::repair_for(&format!("resource.{name}")) {
                message.push_str(&format!(" {repair}."));
            }
            report.refuse(message, None);
        }
    }
    let framed = app.window.kind == crate::WindowKind::Framed;
    let frames = exact_core_link::reader::selected(plan);
    if frames && !framed {
        report.refuse(
            "An `iframe` needs a window with a frame on Windows. Remove `kind` from host.windows.window in app.json.".into(),
            None,
        );
    }
    let calls = exact_core_plan::has_app_sources(plan);
    #[cfg(feature = "modules")]
    let queries = app
        .providers
        .as_deref()
        .is_some_and(|id| id.starts_with("queries:"));
    #[cfg(not(feature = "modules"))]
    let queries = false;
    for name in exact_core_plan::app_source_names(plan).filter(|_| !app.script && !queries) {
        report.refuse(
            format!(
                "Export `{name}` from app.ts. To answer it in Rust, build a Windows program with rust.module.package."
            ),
            None,
        );
    }
    #[cfg(feature = "modules")]
    for row in plan.modules.iter() {
        let package = plan.str(row.package);
        if !package.starts_with("local/") {
            let message = format!("Windows does not have the native package `{package}` yet.");
            report.refuse(message, None);
        }
    }
    #[cfg(not(feature = "modules"))]
    if !plan.modules.is_empty() {
        report.refuse(
            "Windows apps cannot include native modules yet.".into(),
            None,
        );
    }
    if let Some(Err(message)) = app
        .local
        .as_ref()
        .map(|rows| rows.covers(plan, Default::default()))
    {
        report.refuse(format!("`local` under `host.windows`: {message}."), None);
    }
    if app.local.is_some() && !app.streams.is_empty() {
        report.refuse(
            "Sample rows cannot answer a stream. Remove `local` under `host.windows`, or remove event_streams.".into(),
            None,
        );
    }
    for resource in plan.resources.iter().filter(|_| app.local.is_none()) {
        let mut named = plan
            .fetches
            .iter()
            .filter(|r| plan.sources[r.source.0 as usize].name == resource.source);
        if named.any(|r| !matches!(plan.str(r.method), "GET" | "POST")) {
            let name = plan.str(resource.source);
            report.refuse(
                format!("Windows loads a page's data with GET, or with a POST that only reads. Change `{name}`, or send it from an action."),
                None,
            );
        }
    }
    for request in plan.fetches.iter().filter(|_| app.local.is_none()) {
        let (method, url) = (plan.str(request.method), plan.str(request.url));
        // A compile for Windows accepts this address only for a request that Windows never makes.
        if plan.str(request.origin) == Plan::SERVING_ORIGIN
            && plan.page_platform() == Some("windows")
        {
            continue;
        }
        if exact_linux_api::socket_message(&app.streams, plan, &request) {
            continue;
        }
        let headers = exact_linux_api::request_headers(plan, &request);
        let sent = match (method, plan.str(request.body)) {
            ("GET", "") => headers || exact_linux_api::sends_headers(&app.streams, plan, &request),
            ("POST" | "PATCH", "" | "json") => headers,
            _ => false,
        };
        if !sent || !exact_linux_api::declared_url(&app.streams, plan, &request) {
            if let Some(why) = exact_linux_api::invalid_socket_url(url) {
                report.refuse(format!("Windows cannot open `{url}`. {why}"), None);
                continue;
            }
            report.refuse(
                format!("Windows cannot send `{method} {url}` yet. It sends GET, and POST or PATCH with a JSON body, over HTTPS or numeric loopback HTTP. {}", exact_linux_api::HEADERS_REPAIR),
                None,
            );
        }
    }
    #[cfg(feature = "picture-cache")]
    if let Err(message) = app.check_picture_cache(plan, calls, frames) {
        report.refuse(message, None);
    }
    if let Err(message) = app.check_id(plan) {
        report.refuse(message, None);
    }
    if !app.start.is_empty() {
        let found = match plan.router {
            Some(_) => exact_core_route::canonical_url(plan, Some(&app.start)).is_ok(),
            None => app.start == "/",
        };
        if !found {
            let message = format!("The app has no page at its start_url, {:?}.", app.start);
            report.refuse(message, None);
        }
    }
    if !report.refusals.is_empty() {
        return Err(report.refusals);
    }
    // The engine's own checks cover expressions, sources and layout. Only the
    // standard program links data sources and the host's facts.
    const PLAIN: exact_core_plan::Links = exact_core_link::dynamic(StyleColumn::Neutral);
    let bare = exact_core_plan::Links {
        native: Some(&const { PLAIN.native.unwrap().with_windows_display(false) }),
        data: None,
        fetches: None,
        ..PLAIN.with_windows_events()
    };
    let supported = |admission: Result<_, String>| {
        admission.and_then(|a| exact_core_plan::require_supported::<{ u32::MAX }>(&a))
    };
    let drawn = |n: exact_plan::NodesRow| {
        [NodeType::Image as u8, NodeType::Svg as u8].contains(&n.node_type)
    };
    let art = plan.nodes.iter().any(drawn);
    let saved = plan.root_settings_required();
    let controls = report.controls;
    // The plain program has no reader for font files.
    let fonts = !plan.faces.is_empty();
    let page = (cfg!(feature = "surfaces") && !plan.surfaces.is_empty())
        || !plan.fetches.is_empty()
        || fields
        || art
        || controls
        || frames
        || fonts
        || report.scales
        || exact_core_plan::backdrops::has_blur(plan);
    #[cfg(feature = "modules")]
    let page = page || !plan.modules.is_empty();
    let translated = plan.locales.len() > 1 && (!plan.texts.is_empty() || plan.format.is_some());
    // An app with the uniform renderer has a program of its own, built as the standard one.
    let plain = framed && !page && !saved && !outside && !translated;
    let plain = plain && !app.window.keep_running && !app.uniform;
    if plain && supported(bare.admit_selected::<false>(plan)).is_ok() {
        return Ok(Runner::Plain);
    }
    const DESKTOP: exact_core_plan::Links = exact_core_link::dynamic_desktop(StyleColumn::Neutral);
    let links = exact_core_plan::Links {
        native: Some(&const { DESKTOP.native.unwrap().with_windows_display(true) }),
        ..DESKTOP
    }
    .with_windows_events()
    .with_clipboard_writer(true)
    .with_surface_errors(cfg!(feature = "surfaces") && !plan.surfaces.is_empty());
    match supported(links.admit_selected::<true>(plan)) {
        Ok(()) if exact_linux_api::sockets(&app.streams) => Ok(Runner::Sockets),
        Ok(()) if !app.streams.is_empty() => Ok(Runner::Streams),
        Ok(()) if frames => Ok(Runner::Web),
        Ok(()) if calls && app.script => Ok(Runner::Script),
        #[cfg(feature = "picture-cache")]
        Ok(()) if app.picture_cache.is_some() => Ok(Runner::PictureCache),
        Ok(()) => Ok(Runner::Standard),
        Err(message) => {
            let mut found = Vec::new();
            let gaps = links.admit_with_sites(plan, |at, key| found.push((key.to_owned(), at)));
            found.retain(|(key, _)| gaps.as_ref().is_ok_and(|g| g.missing.contains_key(key)));
            let sites = found.into_iter().map(|(_, at)| at).collect();
            Err(vec![Refusal { message, sites }])
        }
    }
}
