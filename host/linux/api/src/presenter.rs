#[cfg(feature = "queries")]
use super::live;
#[cfg(feature = "wall-clock")]
use super::services;
use super::{interactions, opens_browser, App, Interactions, Payload, Plan, Provider};
use exact_core_plan::lists;
use std::collections::BTreeMap;

pub const HIDE_REPAIR: &str = "To hide the window, put -exact-menu=\"status\" on a button, so that the person can bring it back.";

pub const DROP_REPAIR: &str = "On Linux, `dropAccept` is one type of your app, such as `x-exact/card`. It takes no list. Give a drag source in the same app that type. A window takes no files, text or links from other apps.";

/// These windows take only the commands of their game or their activities.
pub(super) fn refuse_close(plan: &Plan) -> Result<(), String> {
    if exact_core_link::plan_closes_window(plan) {
        return Err("A Linux game and a Linux app with live activities cannot close their window from an action. Remove `close()` from this entry. The person closes the window with its close button.".into());
    }
    Ok(())
}

pub(super) const KEYDOWN_REFUSAL: &str = "This Linux window does not send `keydown`. Remove the handler from its Linux entry or use an ordinary GTK window.";

pub(super) const TURN_REFUSAL: &str = "A Linux app with `host.linux.drawing` does not hear how the display is turned. Remove `orientationType` or `orientationAngle` from its Linux entry.";

pub(super) const BEFORE_UNLOAD_REFUSAL: &str = "This Linux window does not send `beforeunload`. An app has none with a collection, an account, reminders, live activities, live updates, server regions or a game. Remove the handler from its Linux entry.";

pub(super) const POINTER_REFUSAL: &str = "This Linux window sends no pointer events. An app has none with Rust queries, live activities, signed updates, server regions or a game, or with `openWindow` beside native modules or the clipboard. Remove `pointerdown`, `pointermove`, `pointerup` and `pointercancel` from its Linux entry, and `e: PointerEvent` from an action of `hover`. Use `press` for a tap.";

/// Whether an app hears a pointer event, or takes its record on `hover`.
pub(super) fn takes_pointers(plan: &Plan) -> bool {
    exact_core_plan::pointer_events(plan) || plan.handlers.iter().any(|h| plan.hover_pointer(h))
}

/// Whether an element handles a pointer event.
pub(super) fn hears_pointer(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    use exact_plan::EventKind::{Pointercancel, Pointerdown, Pointermove, Pointerup};
    let mut events = node.handlers.iter().map(|id| plan.handler(id).event);
    events.any(|e| matches!(e, Pointerdown | Pointermove | Pointerup | Pointercancel))
}

pub(super) const SELECTION_REFUSAL: &str = "This Linux window reports no selection and cannot clear one. An app cannot do either with Rust queries, live activities, signed updates, server regions or a game. Without a collection, it also cannot with reminders, or with `openWindow` beside native modules or the clipboard. Remove `selectionchange` and `removeAllRanges` from its Linux entry. The person can still select and copy the text.";

/// Whether an action hears what is selected in a paragraph, or clears it.
pub(super) fn text_selection(plan: &Plan) -> bool {
    let mut handlers = plan.handlers.iter();
    handlers.any(|h| h.event == exact_plan::EventKind::Selectionchange)
        || exact_core_plan::any_command(plan, |name, _| name == "removeAllRanges")
}

pub(super) const DECORATIONS_REFUSAL: &str = "This Linux window does not draw `decorations`. An app has none with Rust queries, live activities, signed updates, server regions or a game. Without a collection, it also has none with reminders, or with `openWindow` beside native modules or the clipboard. Remove `decorations` from its Linux entry.";

pub(super) const STATUS_REFUSAL: &str = "This Linux window has no status item. An app has none with Rust queries, live activities, signed updates, server regions or a game. Remove -exact-menu=\"status\" from its Linux entry.";

/// Ends the protocol of a presenter that links status items.
pub const TRAY: &str = "+tray";

pub(super) const ANSWERS_REFUSAL: &str = "A Linux window that shows a collection cannot say what a field has selected or where it draws its text. Remove `then=` from `setSelectionRange`, and `rangeFrame`, in this entry.";

pub const OPEN_REPAIR: &str = "This Linux window cannot run `openURL`. Where it takes links, put the address in `href`, which opens in the browser.";

/// Ends the protocol of a presenter that runs `openURL`.
pub const LINKS: &str = "+links";

pub const LINKS_REPAIR: &str =
    "This presenter was built without `openURL`. Install it again with the `web-links` Cargo feature.";

pub const TRAY_REPAIR: &str = "This presenter was built without status items. Install it again with the `tray` Cargo feature.";

/// Ends the protocol of a presenter that links the pages of an `iframe`.
pub const READER: &str = "+reader";

pub const READER_REPAIR: &str =
    "This presenter was built without `iframe`. Install it again with the `reader` Cargo feature.";

/// Ends the protocol of a presenter that links the clock of a window with requests or sample rows.
pub const CLOCK: &str = "+clock";

pub const CLOCK_REPAIR: &str = "This presenter was built without translations, `exactTime()` and countdowns. Install it again with the `wall-clock` Cargo feature.";

/// Ends the protocol of a presenter that reads how the display is turned.
pub const ORIENTATION: &str = "+orientation";

pub const ORIENTATION_REPAIR: &str = "This presenter was built without `orientationType` and `orientationAngle`. Install it again with the `orientation` Cargo feature.";

/// Ends the protocol of a presenter that links context menus.
pub const CONTEXT: &str = "+context";

pub const CONTEXT_REPAIR: &str = "This presenter was built without context menus. Install it again with the `context-menus` Cargo feature.";

/// Whether context menus are an optional part of the app's presenter.
pub fn context_part(app: &App, plan: &Plan) -> bool {
    app.provider(plan).queries() && context_menus(plan)
}

/// Whether the clock is a part of the app's presenter. Without requests and sample rows, the
/// clock has a presenter of its own.
pub fn clock(app: &App, plan: &Plan) -> bool {
    app.payload.is_none()
        && app.regions.is_none()
        && (app.binding.is_some() || !plan.fetches.is_empty())
        && super::origin::needs_clock(plan)
}

pub fn unsupported(missing: &BTreeMap<String, usize>) -> String {
    let names = missing
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let mut advice = format!("Remove {names} from the Linux entry");
    lists::repair::<{ u32::MAX }>(missing, &mut advice);
    for hint in missing.keys().filter_map(|key| match key.as_str() {
        "handlers.event.compositionend" => Some("Use submit instead."),
        "command.hideWindow" => Some(HIDE_REPAIR),
        "command.openURL" => Some(OPEN_REPAIR),
        "value.prop.dropAccept" => Some(DROP_REPAIR),
        super::videos::CONTROLS => Some(super::videos::CONTROLS_REPAIR),
        "command.motion" => Some(exact_core_link::MOTION_REPAIR),
        _ => None,
    }) {
        advice.push_str(". ");
        advice.push_str(hint.trim_end_matches('.'));
    }
    format!("{advice}.")
}

#[derive(Default)]
pub(super) struct Commands {
    pub editor: bool,
    pub open_window: bool,
}

pub(super) fn shows_picker(plan: &Plan) -> bool {
    exact_core_plan::any_command(plan, |name, _| name == "showPicker")
}

/// Whether an action hears from the window's own editors.
pub(super) fn editor_answers(plan: &Plan) -> bool {
    exact_core_plan::uses_range_frame(plan)
        || exact_core_plan::any_command(plan, |name, _| {
            name.starts_with(exact_plan::SELECTION_THEN)
        })
}

pub(super) fn commands(plan: &Plan) -> Commands {
    let mut found = Commands {
        editor: exact_core_plan::uses_range_frame(plan),
        ..Default::default()
    };
    exact_core_plan::any_command(plan, |name, _| {
        found.editor |= exact_core_plan::text_method(name).is_some();
        found.open_window |= name == "openWindow";
        found.editor && found.open_window
    });
    found
}

pub(super) fn check_geometry(plan: &Plan) -> Result<(), String> {
    if list_geometry(plan) {
        Ok(())
    } else {
        Err("Linux supplies only `scroll.visibleKeys` in `exactGeometry`. Remove other fields from the geometry shape.".into())
    }
}

/// Linux can answer a geometry request from the measured rows alone.
pub(super) fn list_geometry(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .filter(|r| plan.str(r.source) == "exactGeometry")
        .all(|row| {
            plan.type_(row.ty).fields.len == 1
                && exact_core_plan::visible_rows(plan, &row).is_some()
        })
}

/// Whether the window itself supplies each source. A surface's record is one of them where
/// `surfaces` draw its canvases.
pub(super) fn viewport_only(plan: &Plan, surfaces: bool) -> bool {
    let mut names = plan.sources.iter().map(|s| plan.str(s.name));
    plan.fetches.is_empty()
        && names.all(|name| name == "exactViewport" || name == "exactSurface" && surfaces)
}

pub(super) fn package_protocol(app: &App, plan: &Plan) -> String {
    let provider = app.provider(plan);
    let mut protocol = provider.protocol();
    if provider.collection() && super::origin::field_actions(plan) {
        protocol.push_str("-fields");
    }
    if provider != Provider::Plain && commands(plan).editor {
        protocol.push_str("-editor");
    }
    if editor_answers(plan) {
        protocol.push_str("-answers");
    }
    if reads_formats(plan) {
        protocol.push_str("-formats");
    }
    if opens_browser(plan) {
        protocol.push_str("-links");
    }
    if super::remote::asks_by_post(plan) {
        protocol.push_str("-posts");
    }
    if plan.has_pictures() {
        protocol.push_str("-pictures");
    }
    if context_menus(plan) {
        protocol.push_str("-context");
    }
    if super::motion::used(plan) {
        protocol.push_str("-moves");
    }
    if takes_pointers(plan) {
        protocol.push_str("-pointers");
    }
    if text_selection(plan) {
        protocol.push_str("-selection");
    }
    if shows_picker(plan) {
        protocol.push_str("-picker");
    }
    if exact_core_plan::uses_motion_results(plan) {
        protocol.push_str("-ends");
    }
    if clock(app, plan) {
        protocol.push_str("-clock");
    }
    protocol
}

/// Whether an action hears the formats at the selection of a Markdown field.
pub fn reads_formats(plan: &Plan) -> bool {
    let mut handlers = plan.handlers.iter();
    handlers.any(|h| h.event == exact_plan::EventKind::Select)
}

/// Whether the presenter that an app builds for its modules or the clipboard links the window's
/// commands and facts. One with a collection or reminders has rules of its own.
pub fn module_commands(app: &App, plan: &Plan) -> bool {
    #[cfg(feature = "providers")]
    if let Some(Payload::Providers(data)) = &app.payload {
        let mut sources = plan.sources.iter().map(|s| plan.str(s.name));
        return data.collection.is_none()
            && !super::providers::reminders(plan)
            && !commands(plan).open_window
            && (interactions(plan, false).collection_commands
                || opens_browser(plan)
                || sources
                    .any(|name| matches!(name, "exactPage" | "exactViewport" | "exactGeometry")));
    }
    let _ = (app, plan);
    false
}

/// Whether an element answers a secondary click. Only some presenters link the code for it.
pub fn context_menus(plan: &Plan) -> bool {
    plan.handlers
        .iter()
        .any(|h| h.event == exact_plan::EventKind::Contextmenu)
        || plan.bindings.iter().any(|b| {
            b.kind == exact_plan::BindingKind::Prop
                && b.id == exact_schema::PropId::ContextPopover as u16
        })
}

/// Whether this build admits menus in a window that shows a collection.
pub(super) const COLLECTION_MENUS: bool = cfg!(all(
    feature = "collections",
    any(feature = "commands", feature = "providers")
));

/// Whether an app has a menu that no button of the page opens.
pub(super) fn pointed_menus(plan: &Plan) -> bool {
    context_menus(plan) || (cfg!(feature = "tray") && super::status_item(plan))
}

/// Whether a button opens or closes a menu.
pub fn menus(plan: &Plan) -> bool {
    let mut bindings = plan.bindings.iter();
    bindings.any(|b| exact_core_plan::BindingKey::is_prop(&b, exact_schema::PropId::Popovertarget))
}

/// An older presenter must reject a bundle even when the listener mounts later.
pub fn field_groups(plan: &Plan) -> bool {
    use exact_plan::EventKind::{Focusin, Focusout};
    plan.handlers
        .iter()
        .any(|h| matches!(h.event, Focusin | Focusout))
}

/// Window services that can also own a gesture runtime (LLP 1231.000 D9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionWindow {
    Commands,
    /// A device-local collection, whose boxes move without a gesture.
    Origin,
    Local,
    Reads,
    Sends,
    #[cfg(feature = "script")]
    Script,
    #[cfg(feature = "script")]
    ScriptHttp,
    #[cfg(feature = "script")]
    Documents,
}

impl MotionWindow {
    fn identity(self) -> (Provider, &'static str, &'static str) {
        match self {
            Self::Commands => (
                Provider::Commands,
                "commands-motion-v4",
                "exact-linux-commands-motion",
            ),
            Self::Origin => (
                Provider::OriginCommands,
                "origin-motion-v1",
                "exact-linux-origin-motion",
            ),
            Self::Local => (
                Provider::LocalCommands,
                "local-motion-v4",
                "exact-linux-local-motion",
            ),
            Self::Reads => (
                Provider::ReadsCommands,
                "reads-motion-v4",
                "exact-linux-reads-motion",
            ),
            Self::Sends => (
                Provider::SendsCommands,
                "sends-motion-v4",
                "exact-linux-sends-motion",
            ),
            #[cfg(feature = "script")]
            Self::Script => (
                Provider::Script,
                "script-motion-v4",
                "exact-linux-script-motion",
            ),
            #[cfg(feature = "script")]
            Self::ScriptHttp => (
                Provider::ScriptHttp,
                "script-http-motion-v1",
                "exact-linux-script-http-motion",
            ),
            #[cfg(feature = "script")]
            Self::Documents => (
                Provider::Documents,
                "documents-motion-v4",
                "exact-linux-documents-motion",
            ),
        }
    }

    pub fn presenter(self, motion: bool) -> Provider {
        if motion {
            Provider::MotionWindow(self)
        } else {
            self.identity().0
        }
    }
}

/// A D15 window shares one service across its sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataWindow {
    Local,
    Reads,
    Sends,
    #[cfg(feature = "script")]
    Script,
    /// An app.ts that sends requests, whose replies can be files of the app.
    #[cfg(feature = "script")]
    ScriptHttp,
}

impl DataWindow {
    fn identity(self) -> (MotionWindow, &'static str, &'static str) {
        match self {
            Self::Local => (
                MotionWindow::Local,
                "local-transfer-v3",
                "exact-linux-local-transfer",
            ),
            Self::Reads => (
                MotionWindow::Reads,
                "reads-transfer-v3",
                "exact-linux-reads-transfer",
            ),
            Self::Sends => (
                MotionWindow::Sends,
                "sends-transfer-v3",
                "exact-linux-sends-transfer",
            ),
            #[cfg(feature = "script")]
            Self::Script => (
                MotionWindow::Script,
                "script-transfer-v1",
                "exact-linux-script-transfer",
            ),
            #[cfg(feature = "script")]
            Self::ScriptHttp => (
                MotionWindow::ScriptHttp,
                "script-http-transfer-v1",
                "exact-linux-script-http-transfer",
            ),
        }
    }

    pub fn presenter(self, motion: bool, transfer: bool) -> Provider {
        if transfer && !motion {
            Provider::DataTransfer(self)
        } else {
            self.identity().0.presenter(motion)
        }
    }
}

impl Provider {
    #[cfg(feature = "transfers")]
    pub(super) fn transfers(self) -> bool {
        matches!(self, Self::Transfer | Self::DataTransfer(_))
    }

    /// Whether the presenter links the client of `exact:http`.
    #[cfg(feature = "script")]
    pub fn app_http(self) -> bool {
        matches!(
            self,
            Self::ScriptHttp
                | Self::OriginScriptHttp
                | Self::MotionWindow(MotionWindow::ScriptHttp)
                | Self::DataTransfer(DataWindow::ScriptHttp)
        )
    }

    /// Whether a window of this presenter sends `beforeunload`.
    pub(super) fn before_unload(self) -> bool {
        match self.base() {
            #[cfg(feature = "script")]
            Self::Script | Self::Documents => true,
            #[cfg(feature = "wall-clock")]
            Self::TimedFacts => true,
            #[cfg(feature = "facts")]
            Self::Facts => true,
            #[cfg(feature = "queries")]
            Self::Queries => true,
            #[cfg(feature = "query-clock")]
            Self::TimedQueries => true,
            base => matches!(
                base,
                Self::Plain
                    | Self::Commands
                    | Self::Motion
                    | Self::Local
                    | Self::LocalCommands
                    | Self::Reads
                    | Self::ReadsCommands
                    | Self::Sends
                    | Self::SendsCommands
            ),
        }
    }

    pub fn base(self) -> Self {
        match self {
            #[cfg(feature = "script")]
            Self::OriginScript | Self::OriginScriptHttp => Self::Origin,
            Self::OriginCommands => Self::Origin,
            #[cfg(all(feature = "account", feature = "script"))]
            Self::AccountScript => Self::Account,
            #[cfg(feature = "account")]
            Self::AccountCommands => Self::Account,
            #[cfg(feature = "wall-clock")]
            Self::TimedCommands => Self::TimedFacts,
            #[cfg(feature = "script")]
            Self::ScriptHttp => Self::Script,
            #[cfg(feature = "picture-cache")]
            Self::CachedReads => Self::Reads,
            Self::Transfer => Self::Commands,
            Self::DataTransfer(window) => window.identity().0.presenter(false).base(),
            Self::MotionWindow(window) => window.identity().0.base(),
            provider => provider,
        }
    }

    pub fn origin(commands: bool) -> Self {
        if commands {
            Self::OriginCommands
        } else {
            Self::Origin
        }
    }

    #[cfg(feature = "account")]
    pub fn account(commands: bool) -> Self {
        if commands {
            Self::AccountCommands
        } else {
            Self::Account
        }
    }

    pub fn collection(self) -> bool {
        match self.base() {
            Self::Origin => true,
            #[cfg(feature = "account")]
            Self::Account => true,
            _ => false,
        }
    }

    pub fn data_commands(self) -> bool {
        matches!(
            self.base(),
            Self::LocalCommands | Self::ReadsCommands | Self::SendsCommands
        )
    }

    /// Whether this presenter answers the resources of an app with its Rust crate.
    pub(super) fn queries(self) -> bool {
        match self {
            #[cfg(feature = "queries")]
            Self::Queries => true,
            #[cfg(feature = "query-clock")]
            Self::TimedQueries => true,
            _ => false,
        }
    }

    pub(super) fn context_menus(self) -> bool {
        self.queries() || self.status_items()
    }

    /// Whether this presenter puts status items in a panel. Each such presenter also opens
    /// context menus.
    pub(super) fn status_items(self) -> bool {
        match self {
            #[cfg(feature = "providers")]
            Self::Providers => return true,
            #[cfg(feature = "wall-clock")]
            Self::TimedCommands => return true,
            _ if self.collection() => return COLLECTION_MENUS,
            _ => {}
        }
        match self.base() {
            Self::Commands => true,
            #[cfg(feature = "script")]
            Self::Script | Self::Documents => true,
            base => base.data_commands(),
        }
    }

    /// Whether this presenter links the pointer events and the selection of paragraphs.
    pub(super) fn sends_pointers(self) -> bool {
        match self.base() {
            Self::Commands => true,
            #[cfg(feature = "wall-clock")]
            _ if self == Self::TimedCommands => true,
            #[cfg(feature = "script")]
            Self::Script | Self::Documents => true,
            base => base.data_commands(),
        }
    }

    pub(super) fn submits(self) -> bool {
        matches!(self.base(), Self::Sends | Self::SendsCommands)
    }

    #[cfg(feature = "facts")]
    pub fn is_facts(self) -> bool {
        match self.base() {
            Self::Facts => true,
            #[cfg(feature = "wall-clock")]
            Self::TimedFacts => true,
            _ => false,
        }
    }

    #[cfg(feature = "activity-queries")]
    pub fn has_activities(self) -> bool {
        self.has_drawing() || matches!(self, Self::Activities | Self::ActivityQueries)
    }

    #[cfg(feature = "activity-queries")]
    pub(super) fn has_drawing(self) -> bool {
        #[cfg(feature = "drawing-activities")]
        if self == Self::DrawingActivities {
            return true;
        }
        false
    }

    pub fn protocol(self) -> String {
        let flavor = match self {
            #[cfg(feature = "providers")]
            Self::Providers => "rust-module-v4",
            #[cfg(feature = "activities")]
            Self::Activities => "local-activities-v1",
            #[cfg(feature = "activity-queries")]
            Self::ActivityQueries => "activity-queries-v1",
            #[cfg(feature = "drawing-activities")]
            Self::DrawingActivities => "drawing-activities-v1",
            #[cfg(feature = "wall-clock")]
            Self::TimedFacts => "timed-facts-v1",
            #[cfg(feature = "wall-clock")]
            Self::TimedCommands => "timed-commands-v2",
            #[cfg(feature = "facts")]
            Self::Facts => "embedded-facts-v1",
            #[cfg(feature = "signed-live")]
            Self::Live => "signed-live-v1",
            #[cfg(feature = "queries")]
            Self::Queries => "rust-queries-v1",
            #[cfg(feature = "query-clock")]
            Self::TimedQueries => "timed-rust-queries-v1",
            Self::Regions => "private-regions-v1",
            Self::World(world) => &world.protocol(),
            Self::Origin => "origin-v2",
            #[cfg(feature = "script")]
            Self::OriginScript => "origin-script-v3",
            #[cfg(feature = "script")]
            Self::OriginScriptHttp => "origin-script-http-v1",
            Self::OriginCommands => "origin-commands-v8",
            #[cfg(feature = "account")]
            Self::Account => "account-v2",
            #[cfg(all(feature = "account", feature = "script"))]
            Self::AccountScript => "account-script-v3",
            #[cfg(feature = "account")]
            Self::AccountCommands => "account-commands-v8",
            #[cfg(feature = "script")]
            Self::Script => "script-v7",
            #[cfg(feature = "script")]
            Self::ScriptHttp => "script-http-v1",
            #[cfg(feature = "script")]
            Self::Documents => "documents-v5",
            Self::Motion => "motion-v3",
            Self::MotionWindow(window) => window.identity().1,
            Self::Transfer => "transfer-v5",
            Self::DataTransfer(window) => window.identity().1,
            Self::Plain => "plain-v2",
            Self::Commands => "commands-v8",
            Self::Local => "local-v1",
            #[cfg(feature = "picture-cache")]
            Self::CachedReads => "picture-cache-v1",
            Self::Reads => "reads-v1",
            Self::Sends => "sends-v1",
            Self::LocalCommands => "local-commands-v5",
            Self::ReadsCommands => "reads-commands-v5",
            Self::SendsCommands => "sends-commands-v5",
        };
        format!(
            "linux-x86_64/gtk4-v22/{}/{:016x}/{:016x}/{flavor}",
            env!("CARGO_PKG_VERSION"),
            exact_plan::FORMAT_DIGEST,
            exact_schema::SCHEMA_DIGEST
        )
    }

    pub fn runner(self) -> &'static str {
        match self {
            #[cfg(feature = "providers")]
            Self::Providers => "exact-linux-provider",
            #[cfg(feature = "activities")]
            Self::Activities => "exact-linux-activities",
            #[cfg(feature = "activity-queries")]
            Self::ActivityQueries => "exact-linux-activity-queries",
            #[cfg(feature = "drawing-activities")]
            Self::DrawingActivities => "exact-linux-drawing-activities",
            #[cfg(feature = "wall-clock")]
            Self::TimedFacts => "exact-linux-timed-facts",
            #[cfg(feature = "wall-clock")]
            Self::TimedCommands => "exact-linux-timed-commands",
            #[cfg(feature = "facts")]
            Self::Facts => "exact-linux-facts",
            #[cfg(feature = "signed-live")]
            Self::Live => "exact-linux-updates",
            #[cfg(feature = "queries")]
            Self::Queries => "exact-linux-queries",
            #[cfg(feature = "query-clock")]
            Self::TimedQueries => "exact-linux-timed-queries",
            Self::Regions => "exact-linux-regions",
            Self::World(world) => world.runner(),
            Self::Origin => "exact-linux-origin",
            #[cfg(feature = "script")]
            Self::OriginScript => "exact-linux-origin-script",
            #[cfg(feature = "script")]
            Self::OriginScriptHttp => "exact-linux-origin-script-http",
            Self::OriginCommands => "exact-linux-origin-commands",
            #[cfg(feature = "account")]
            Self::Account => "exact-linux-account",
            #[cfg(all(feature = "account", feature = "script"))]
            Self::AccountScript => "exact-linux-account-script",
            #[cfg(feature = "account")]
            Self::AccountCommands => "exact-linux-account-commands",
            #[cfg(feature = "script")]
            Self::Script => "exact-linux-script",
            #[cfg(feature = "script")]
            Self::ScriptHttp => "exact-linux-script-http",
            #[cfg(feature = "script")]
            Self::Documents => "exact-linux-documents",
            Self::Motion => "exact-linux-motion",
            Self::MotionWindow(window) => window.identity().2,
            Self::Transfer => "exact-linux-transfer",
            Self::DataTransfer(window) => window.identity().2,
            Self::Plain => "exact-linux-desktop",
            Self::Commands => "exact-linux-commands",
            Self::Local => "exact-linux-local",
            #[cfg(feature = "picture-cache")]
            Self::CachedReads => "exact-linux-picture-cache",
            Self::Reads => "exact-linux-reads",
            Self::Sends => "exact-linux-sends",
            Self::LocalCommands => "exact-linux-local-commands",
            Self::ReadsCommands => "exact-linux-reads-commands",
            Self::SendsCommands => "exact-linux-sends-commands",
        }
    }
}

impl App {
    pub fn provider(&self, plan: &Plan) -> Provider {
        if self.regions.is_some() {
            return Provider::Regions;
        }
        if let Some(world) = self.world {
            return Provider::World(world);
        }
        match &self.payload {
            #[cfg(feature = "providers")]
            Some(Payload::Providers(_)) => return Provider::Providers,
            #[cfg(all(feature = "providers", feature = "account"))]
            Some(Payload::Account(a)) if a.linked.is_some() => return Provider::Providers,
            #[cfg(feature = "activities")]
            Some(Payload::Activities(_)) => return Provider::Activities,
            #[cfg(feature = "drawing-activities")]
            Some(Payload::ActivityQueries(_, r)) if r.drawing.is_some() => {
                return Provider::DrawingActivities
            }
            #[cfg(feature = "activity-queries")]
            Some(Payload::ActivityQueries(..)) => return Provider::ActivityQueries,
            #[cfg(feature = "wall-clock")]
            Some(Payload::Facts(_)) => {
                let needs = interactions(plan, false);
                let window = needs.collection_commands
                    || needs.other_commands
                    || pointed_menus(plan)
                    || opens_browser(plan);
                return if window || self.workspace.is_some() {
                    Provider::TimedCommands
                } else if services::needs_clock(plan) {
                    Provider::TimedFacts
                } else {
                    Provider::Facts
                };
            }
            #[cfg(all(feature = "facts", not(feature = "wall-clock")))]
            Some(Payload::Facts(_)) => return Provider::Facts,
            #[cfg(feature = "signed-live")]
            Some(Payload::Live(_)) => return Provider::Live,
            #[cfg(feature = "queries")]
            Some(Payload::Queries(_)) => return live::provider(plan),
            #[cfg(feature = "script")]
            Some(Payload::Script(module)) => {
                let motion = interactions(plan, false).motion;
                let window = match super::script::sends(module) {
                    true => DataWindow::ScriptHttp,
                    false => DataWindow::Script,
                };
                let transfer = exact_core_plan::native_tables::plan_uses_transfers(plan);
                return window.presenter(motion, transfer);
            }
            #[cfg(feature = "script")]
            Some(Payload::Documents(..)) => {
                return MotionWindow::Documents.presenter(interactions(plan, false).motion)
            }
            #[cfg(feature = "script")]
            Some(Payload::DeviceScript(_, module)) => {
                return match super::script::sends(module) {
                    true => Provider::OriginScriptHttp,
                    false => Provider::OriginScript,
                }
            }
            Some(Payload::Device(_)) if super::motion::used(plan) => {
                return MotionWindow::Origin.presenter(true)
            }
            Some(Payload::Device(_)) => return Provider::origin(super::origin::window(plan)),
            #[cfg(all(feature = "account", feature = "script"))]
            Some(Payload::Account(a)) if a.module.is_some() => return Provider::AccountScript,
            #[cfg(feature = "account")]
            Some(Payload::Account(_)) => return Provider::account(super::origin::window(plan)),
            None => {}
        }
        let Interactions {
            motion,
            collection_commands,
            other_commands,
            ..
        } = interactions(plan, false);
        let mut window = collection_commands
            || other_commands
            || self.workspace.is_some()
            || pointed_menus(plan)
            || opens_browser(plan);
        let mut self_contained =
            self.binding.is_none() && !self.images.remote() && plan.fetches.is_empty();
        let mut viewport = false;
        for source in plan.sources.iter() {
            match plan.str(source.name) {
                "exactViewport" => viewport = true,
                exact_plan::FRAMES => window = true,
                "exactGeometry" if list_geometry(plan) => window = true,
                "exactPage" => {}
                "exactSurface" if self.surfaces.is_some() => {}
                _ => self_contained = false,
            }
        }
        let transfer = exact_core_plan::native_tables::plan_uses_transfers(plan);
        if self_contained {
            if !motion && transfer {
                return Provider::Transfer;
            }
            return if window {
                MotionWindow::Commands.presenter(motion)
            } else if motion {
                Provider::Motion
            } else {
                Provider::Plain
            };
        }
        let select = |base, service: DataWindow| {
            if window || viewport || motion || transfer {
                service.presenter(motion, transfer)
            } else {
                base
            }
        };
        if self.binding.is_some() {
            select(Provider::Local, DataWindow::Local)
        } else if plan
            .fetches
            .iter()
            .any(|f| !matches!(plan.str(f.method), "GET" | "socket"))
        {
            select(Provider::Sends, DataWindow::Sends)
        } else {
            let reads = select(Provider::Reads, DataWindow::Reads);
            #[cfg(feature = "picture-cache")]
            if self.images.cache.is_some() && reads == Provider::Reads {
                return Provider::CachedReads;
            }
            reads
        }
    }
}

#[test]
fn a_select_takes_headings_and_second_lines_and_a_textarea_no_rows() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.types","name":"Types"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let check = |view: &str| {
        let source = format!("component App:\n  state kind = \"\"\n  view:\n    column:\n{view}");
        crate::describe(root.path(), &contract::compile(&source).unwrap(), false).map(|_| ())
    };
    let select = r#"      select bind=kind aria-label="Type":
        optgroup label="Suggested":
          option value="listening":
            text "Listening"
            text "Audio on front"
"#;
    assert_eq!(check(select), Ok(()));
    let live = r#"      select bind=kind aria-label="Type":
        for id in ["a", "b"] key=id:
          option id value=id
"#;
    assert_eq!(check(live), Ok(()));
    let field = "      textarea bind=kind rows=3 aria-label=\"Notes\"\n";
    assert!(check(field).unwrap_err().contains("`rows`"));
}

#[test]
fn a_command_that_opens_a_picker_selects_the_window_that_runs_it() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.import","name":"Import"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let windows = ["showPicker(chosen ? \"docs\" : \"day\")", "chosen = true"].map(|command| {
        let source = format!(
            r#"component App:
  state chosen = false
  action choose:
    {command}
  view:
    column:
      text chosen.toString()
      button "Import" press=choose
"#
        );
        let plan = contract::compile(&source).unwrap();
        let app = crate::describe(root.path(), &plan, false).unwrap();
        (
            interactions(&plan, false).collection_commands,
            package_protocol(&app, &plan),
        )
    });
    let [(runs, protocol), (without, plain)] = windows;
    assert!(runs && protocol.contains("-picker"), "{protocol}");
    assert!(!without && !plain.contains("-picker"), "{plain}");
}

#[test]
fn an_action_that_awaits_a_motion_requires_a_presenter_that_reports_its_end() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.deck","name":"Deck"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let [awaits, plain] = ["motion(\"card\", then=next)", "away = false"].map(|command| {
        let source = format!(
            r#"component App:
  state away = false
  action next:
    away = false
  action grade:
    away = true
    {command}
  view:
    button "Grade" id="card" press=grade opacity=(away ? 0 : 1) transition="opacity 200ms"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let app = crate::describe(root.path(), &plan, false).unwrap();
        package_protocol(&app, &plan)
    });
    assert!(awaits.contains("-ends"), "{awaits}");
    assert!(!plain.contains("-ends"), "{plain}");
}

#[test]
fn seeded_a_select_action_requires_a_presenter_that_reports_formats() {
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir().unwrap();
    let package = |select: &str| {
        let source = format!(
            r#"component App:
  state formats = ""
  action remember(s: MarkdownSelection):
    formats = s.formats
  view:
    column:
      textarea aria-label="Draft" value="**a**" markup="markdown"{select}
      text formats
"#
        );
        let plan = contract::compile(&source).unwrap();
        let app = crate::describe(root.path(), &plan, false).unwrap();
        crate::encode(&app, &plan).unwrap()
    };
    let mark = b"-formats";
    let marked = |bytes: &[u8]| bytes.windows(mark.len()).position(|w| w == mark);
    assert_eq!(marked(&package("")), None);
    let mut bytes = package(" select=remember");
    crate::decode(&bytes).unwrap();
    let at = marked(&bytes).unwrap();
    bytes.drain(at..at + mark.len());
    let digest = Sha256::digest(&bytes[32..]);
    bytes[..32].copy_from_slice(&digest);
    let refused = crate::decode(&bytes).err();
    assert_eq!(refused.as_deref(), Some("incompatible Linux application"));
}

#[test]
fn only_a_window_that_asks_admits_a_close_guard() {
    let source = r#"component App:
  action before:
    preventDefault()
  view:
    column beforeunload=before:
      text "Draft"
"#;
    let plan = contract::compile(source).unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = crate::describe(root.path(), &plan, false).unwrap();
    let refused = |change: &dyn Fn(&mut App)| {
        let mut app = app.clone();
        change(&mut app);
        crate::admit::<false, true>(&mut app, &plan).unwrap_err() == BEFORE_UNLOAD_REFUSAL
    };
    assert!(refused(&|app| app.world = Some(crate::World::ChronoBounce)));
    assert!(refused(&|app| {
        app.regions = Some(crate::regions::Profile::Assistant)
    }));
    #[cfg(feature = "activities")]
    assert!(refused(&|app| {
        app.payload = Some(Payload::Activities(Vec::new()))
    }));
    for provider in [
        Provider::Origin,
        Provider::OriginCommands,
        #[cfg(feature = "account")]
        Provider::Account,
        #[cfg(feature = "signed-live")]
        Provider::Live,
        #[cfg(feature = "activity-queries")]
        Provider::ActivityQueries,
        #[cfg(feature = "drawing-activities")]
        Provider::DrawingActivities,
    ] {
        assert!(!provider.before_unload(), "{provider:?}");
    }
}
