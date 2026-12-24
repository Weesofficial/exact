//! One session on a display (LLP 1231 D2, D4): the engine driven through its doors, the
//! revision it published, and what only the host holds while that revision is shown,
//! which is the focus, each scroller's offset and a field's text as typed. A keyboard to
//! type on is in `typing`, and a pointer and a finger are in `pointer`.
//!
//! Input is aimed at the frame that was presented, and a revision is acknowledged only
//! once its frame has been handed to the display.

use crate::answer::{Answer, HttpAnswer, Mail, Mailbox, Typed};
use crate::font;
use crate::frame::{Frame, Picture, Rect};
use crate::keys::{chord_matches, Held, Key, Keys};
use crate::paint::{field_value, paint_with, scroll_limit, Control, Effect, Painted, View};
use crate::remote::{nearest, Direction};
use exact_core_engine::{Capability, CoreEngine, DataPath, HostInputs, TerminalCompanion};
pub use exact_core_engine::{ExactApp, TerminalNodeMeta};
use exact_core_plan::{Admitted, IntoPlan, Links, StyleColumn};
use exact_engine_api::{
    Acknowledgement, CallFailureKind, Deadlines, Engine, Event, FailureKind, Reply, ScrollMotion,
    ScrollPosition, Verdict, Viewport,
};
use exact_plan::{Plan, Value};
use exact_scene::{flag, text::StyledPlatform, ClipRect, Kind, Snapshot};
use std::collections::HashMap;
use std::sync::Arc;

#[cfg(feature = "artwork")]
pub mod artwork;
#[cfg(feature = "toggles")]
pub mod choosing;
#[cfg(feature = "dialogs")]
mod dialogs;
#[cfg(feature = "native-fields")]
mod fields;
mod follow;
#[cfg(feature = "headless")]
pub mod headless;
pub mod height;
mod mount;
#[cfg(feature = "pointing")]
pub mod pointing;
mod scroll;
#[cfg(all(target_os = "linux", feature = "signed-live"))]
pub(crate) use mount::Request;
mod pointer;
#[cfg(feature = "shortcut-menu")]
pub mod shortcut;
mod stage;
use stage::Aim;
mod typing;

pub use pointer::TOUCH_SLOP;

/// Committed form state and the increments used by the keyboard.
#[cfg(feature = "slider")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderValue {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub small_change: f64,
    pub large_change: f64,
}

#[cfg(feature = "slider")]
impl SliderValue {
    /// Core snaps accepted values to the step.
    pub fn accepts(self, value: f64) -> bool {
        value.is_finite() && (self.min..=self.max).contains(&value)
    }
}

/// The app's own functions, which answer the sources its plan asks as calls.
pub trait Calls {
    /// A durable worker needs the final queued inputs and their replies before close.
    fn durable() -> bool
    where
        Self: Sized,
    {
        false
    }

    /// A cancellable queue can withdraw a retired call before writing it.
    fn cancellable() -> bool
    where
        Self: Sized,
    {
        false
    }

    fn cancel(&mut self, _key: u64) {}

    #[cfg(all(target_os = "linux", any(test, feature = "providers")))]
    fn view_command(&self, _name: &str, _args: &[Value]) -> Option<crate::providers::ViewCommand> {
        None
    }

    #[cfg(feature = "notifications")]
    fn flush_reminders(&mut self) {}

    #[cfg(feature = "clipboard")]
    fn write_text(&self, _text: &str) {}

    /// Where the root's `persist` values are kept.
    #[cfg(feature = "saved-state")]
    fn settings(&self) -> Option<Arc<dyn exact_core_plan::RootSettings>> {
        None
    }

    /// Read once, before the first route opens.
    #[cfg(feature = "place")]
    fn place(&mut self) -> Option<crate::place::Read> {
        None
    }

    /// Answer the call, here or by moving `answer` to the thread that does the work. A
    /// function that would wait (for a device, a child process, the network) answers
    /// later, so that the display keeps drawing and taking keys meanwhile.
    fn call(&mut self, source: &str, arguments: &[Value], answer: Answer);
}

impl Calls for () {
    fn call(&mut self, source: &str, _: &[Value], answer: Answer) {
        answer.give(Err(format!(
            "no function answers `{source}`; give the host the app's calls"
        )));
    }
}

/// What carries the plan's HTTP work.
pub trait Http {
    #[cfg(all(target_os = "linux", feature = "reader-trial"))]
    fn documents(&self) -> Option<&crate::desktop::reader::Documents> {
        None
    }

    #[cfg(all(target_os = "linux", feature = "showcase"))]
    fn regions(&self) -> Option<&dyn crate::desktop::regions::Registry> {
        None
    }

    #[cfg(all(target_os = "linux", feature = "desktop"))]
    fn image(
        &self,
        _url: String,
        _answer: Box<dyn FnOnce(Option<exact_linux_api::Raster>) + Send>,
    ) -> bool {
        false
    }

    /// A queued provider can check the live owner at dispatch without retaining the engine.
    fn dispatch<'a>(
        &mut self,
        _owner: &dyn Fn(&Capability) -> Option<exact_core_engine::HttpOwner<'a>>,
    ) {
    }

    fn finished(&mut self, _capability: &Capability) {}

    #[cfg(all(target_os = "linux", feature = "commands", feature = "sends"))]
    fn window_epoch(&mut self, _epoch: u64) {}

    /// A device or network request can return its answer from another thread.
    fn submit(&mut self, work: &exact_engine_api::Work<Capability>, answer: HttpAnswer) {
        answer.give(self.fetch(&work.method, &work.url, &work.body));
    }

    fn fetch(&mut self, _: &str, url: &str, _: &[u8]) -> Reply {
        Reply::Failed {
            kind: FailureKind::Refused,
            message: format!("no HTTP carrier is configured for {url}; give the host one"),
        }
    }
}

impl Http for () {}

/// What the app does after a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// It stays in front.
    Stay,
    /// Back had no step left, and the system took the app nowhere ([`Host::leave_with`]):
    /// it ends.
    Leave,
    /// The app closes.
    Close,
}

/// The system's keyboard: asked with a title and the field's text, it gives what the
/// person typed once it is put away.
pub type Keyboard = Box<dyn FnMut(&str, &str, Typed)>;

/// What the system does when Back has no step left in the app: it says whether it took
/// the app to the background, where the app keeps running.
pub type Leave = Box<dyn FnMut() -> bool>;

/// The app's pictures: asked with an image's source, it gives the picture to show now,
/// or nothing to keep the one it gave last.
pub type Pictures = Box<dyn FnMut(&str) -> Option<Picture>>;

/// One focus interval on a mounted field. The same widget can be
/// focused again while a request to blur its previous edit is in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Editor {
    pub node: u32,
    pub generation: u32,
    pub serial: u64,
}

struct Editing {
    field: Editor,
    initial: Option<String>,
    changed: Option<String>,
}

/// What an action asks of a node it names.
#[derive(Debug, PartialEq, Eq)]
pub enum Aimed {
    Focus,
    Reveal,
    #[cfg(feature = "commands")]
    Edit(exact_core_engine::EditorCommand),
}

#[cfg(any(
    feature = "commands",
    feature = "desktop-audio",
    feature = "range-text"
))]
pub(crate) fn editor_node(scene: &TerminalCompanion, id: &str) -> Option<u32> {
    let mut nodes = scene
        .nodes
        .iter()
        .filter(|(_, m)| m.id.as_deref() == Some(id));
    let (&first, _) = nodes.next()?;
    nodes.next().is_none().then_some(first)
}

/// Of the stops given, each with its box, the one the focus moves to from a box in a
/// direction.
pub type Search = fn(Direction, Rect, &[(u32, Rect)]) -> Option<u32>;

#[cfg(all(target_os = "linux", feature = "desktop"))]
pub(crate) type Media = (
    Vec<exact_core_engine::ImageNodeRow>,
    Vec<exact_core_engine::VectorNodeRow>,
);

#[cfg(all(target_os = "linux", feature = "desktop"))]
pub(crate) fn media_for(plan: &exact_plan::Plan) -> Option<Box<Media>> {
    plan.nodes
        .iter()
        .any(|node| {
            use exact_core_plan::vocab::NodeType;
            node.node_type == NodeType::Image as u8 || node.node_type == NodeType::Svg as u8
        })
        .then(Box::default)
}

/// A session's engine with the product's selections (`exact_core_engine::CoreEngine`).
pub struct Host<
    C: Calls = (),
    H: Http = (),
    const DATA: bool = true,
    const EDITS: bool = true,
    const ROUTES: bool = true,
    const SELECT: u32 = { u32::MAX },
> {
    pub(crate) engine: CoreEngine<DATA, EDITS, ROUTES, SELECT>,
    #[cfg(all(target_os = "linux", feature = "signed-live"))]
    pub(crate) delivery: Option<mount::Request>,
    #[cfg(feature = "contrast")]
    contrast: Option<crate::paint::Contrast>,
    /// A select whose list should open.
    #[cfg(feature = "toggles")]
    opened: Option<u32>,
    #[cfg(feature = "place")]
    place: Option<crate::place::Clock>,
    #[cfg(all(target_os = "linux", feature = "desktop", feature = "wall-clock"))]
    pub(crate) wall: Option<Box<crate::desktop::wall::Clock>>,
    #[cfg(all(target_os = "linux", feature = "activities"))]
    pub(crate) activities: Option<Box<crate::desktop::activity::Service>>,
    calls: C,
    #[cfg(feature = "copy-output")]
    copy: Option<Box<dyn Fn(&str)>>,
    #[cfg(feature = "web-links")]
    browse: Option<Box<dyn Fn(&str)>>,
    /// The app's own choice, over the system's.
    #[cfg(feature = "web-links")]
    scheme: Option<bool>,
    #[cfg(feature = "text-export")]
    export: Option<Box<dyn Fn(&str, &str)>>,
    #[cfg(feature = "desktop-audio")]
    seek: Option<Box<dyn Fn(&crate::AudioTrack, f64)>>,
    http: H,
    #[cfg(feature = "loopback")]
    loopback: Option<Box<crate::Loopback>>,
    /// What reaches the session from other threads, until a pass delivers it.
    mailbox: Arc<Mailbox>,
    #[cfg(feature = "paired-arrows")]
    defer_replies: bool,
    /// The calls asked and not yet answered, by the number each answer carries.
    asked: HashMap<u64, Capability>,
    calls_asked: u64,
    size: (u32, u32),
    snapshot: Snapshot,
    pub(crate) navigation: crate::navigation::Navigation,
    dark: bool,
    companion: TerminalCompanion,
    sheet: Option<Box<height::Sheet>>,
    pub(crate) menus: exact_core_engine::terminal_menus::Menus,
    #[cfg(feature = "shortcut-menu")]
    shortcut: Option<Arc<shortcut::Shortcut>>,
    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub(crate) media: Option<Box<Media>>,
    #[cfg(feature = "artwork")]
    pub(crate) artwork: Option<Box<artwork::Artwork>>,
    /// The revision applied and not yet presented.
    unshown: Option<u64>,
    awaiting_display: bool,
    presented: Option<Painted>,
    focus: Option<u32>,
    scroll: HashMap<u32, f32>,
    /// Each scroller's offset across its content. The engine reads only the other axis.
    #[cfg(feature = "pointing")]
    across: HashMap<u32, f32>,
    #[cfg(feature = "pointing")]
    pointing: pointing::Pointing,
    #[cfg(feature = "follow-end")]
    follow: follow::Follow,
    typed: HashMap<u32, String>,
    /// A `keydown` handler called `preventDefault()` in the turn just settled.
    prevented: bool,
    /// Input was posted that no turn has run yet.
    posted: bool,
    /// What actions asked of a node by name, until the revision that may hold it is applied.
    aimed: Vec<Aim>,
    #[cfg(feature = "providers")]
    pub(crate) view_commands: Vec<crate::providers::ViewCommand>,
    native_aim: Option<Vec<(u32, Aimed)>>,
    #[cfg(feature = "range-text")]
    replacement: Option<(u32, Box<crate::TextReplacement>)>,
    editor: Option<Editing>,
    blur: Option<Editor>,
    closed: bool,
    /// What is presented no longer shows the session: a new frame is due.
    stale: bool,
    pub(crate) deliveries: u64,
    /// The focus search an arrow runs.
    search: Search,
    /// The app's pictures, and the one it last gave for each image source.
    pictures: Option<Pictures>,
    #[cfg(feature = "web-reads")]
    stills: bool,
    pub(crate) sampling: crate::frame::Sampling,
    given: HashMap<String, Picture>,
    /// The system's keyboard, where the system has one.
    keyboard: Option<Keyboard>,
    /// The field the system's keyboard is up for.
    typing: Option<u32>,
    /// What the system does when Back has no step left.
    leave: Option<Leave>,
    /// Which keys the display's keyboard is, and the modifier keys held on it.
    keys: Keys,
    modifiers: u8,
    /// The focus is shown: a key put it there, or moved since a pointer did.
    ring: bool,
    /// How far a finger may drift from where it came down and still tap, in pixels.
    slop: f32,
    /// The control the pointer's button went down on.
    pressed: Option<u32>,
    /// A change of target cancels the click but leaves pointer capture intact.
    click_canceled: bool,
    #[cfg(feature = "slider")]
    slider: Option<pointer::Slider>,
    #[cfg(feature = "places")]
    places: bool,
    #[cfg(feature = "dialogs")]
    dialogs: dialogs::Dialogs,
    /// The finger on the display.
    contact: Option<pointer::Contact>,
}

#[cfg(feature = "loopback")]
impl<C: Calls, H: Http> Host<C, H> {
    pub fn loopback_with(&mut self, plan: &Arc<Plan>) -> Result<(), String> {
        self.loopback = Some(Box::new(crate::Loopback::open(plan)?));
        Ok(())
    }

    #[cfg(feature = "loopback-stream")]
    pub fn stream_with(
        &mut self,
        stream: crate::PostStream,
        interrupt: fn(&std::thread::JoinHandle<()>),
    ) -> Result<(), String> {
        let local = self
            .loopback
            .as_mut()
            .ok_or("a POST stream needs loopback")?;
        local.stream = Some(crate::ndjson::Streams::new(stream, interrupt));
        Ok(())
    }
}

impl<C: Calls, H: Http> Host<C, H> {
    #[cfg(all(target_os = "linux", feature = "reader-trial"))]
    pub(crate) fn size_document(
        &mut self,
        measurement: crate::desktop::reader::Measurement,
    ) -> Result<(), String> {
        if measurement.apply(&mut self.engine)? {
            self.settle()?;
        }
        Ok(())
    }

    /// Boot `plan` at `url` on a display of `size` pixels, with links that admit any plan.
    /// A product boots with its own ([`Host::boot_product`]).
    pub fn boot(
        plan: Plan,
        url: &str,
        calls: C,
        http: H,
        size: (u32, u32),
    ) -> Result<Self, String> {
        let links = exact_core_link::dynamic_window(StyleColumn::Neutral, true);
        Self::boot_product(plan, url, calls, http, size, links)
    }
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
where
    CoreEngine<DATA, EDITS, ROUTES, SELECT>: DataPath,
{
    pub fn boot_product(
        plan: Plan,
        url: &str,
        calls: C,
        http: H,
        size: (u32, u32),
        links: Links,
    ) -> Result<Self, String> {
        let platform = font::platform(&plan)?;
        Self::boot_measured(plan, url, calls, http, size, links, platform)
    }

    /// Use the toolkit's measurements when it draws the text and controls.
    pub fn boot_measured(
        plan: Plan,
        url: &str,
        calls: C,
        http: H,
        size: (u32, u32),
        links: Links,
        platform: Box<dyn StyledPlatform>,
    ) -> Result<Self, String> {
        let mut host =
            Self::start_measured(plan, (1, url, |_| {}), calls, http, size, links, platform)?;
        host.settle()?;
        Ok(host)
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub(crate) fn engine(&self) -> &CoreEngine<DATA, EDITS, ROUTES, SELECT> {
        &self.engine
    }

    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub(crate) fn provider(&self) -> &H {
        &self.http
    }

    /// Plain passive boxes have no entry. Use the snapshot for node membership.
    pub fn companion(&self) -> &TerminalCompanion {
        &self.companion
    }

    pub fn focus(&self) -> Option<u32> {
        self.focus
    }

    /// Number of locally held field drafts and scroll offsets (for retention checks).
    pub fn retained_counts(&self) -> (usize, usize) {
        (self.typed.len(), self.scroll.len())
    }

    /// Put the focus on `node`, or on nothing, as a page's `focus()` does.
    pub fn set_focus(&mut self, node: Option<u32>) {
        self.focus = node.filter(|&id| !self.inactive_pane(id));
        self.stale = true;
    }

    /// Replace the focus search, for a check that seeds another rule.
    pub fn search_with(&mut self, search: Search) {
        self.search = search;
    }

    /// The frame presented, which input is aimed at.
    pub fn presented(&self) -> Option<&Painted> {
        self.presented.as_ref()
    }

    /// Whether a frame is due: the session changed since the last one was presented.
    pub fn stale(&self) -> bool {
        self.stale
    }

    /// Keep where each element is painted, while somebody reads the page.
    #[cfg(feature = "places")]
    pub fn keep_places(&mut self, keep: bool) {
        self.stale |= keep && !self.places;
        self.places = keep;
    }

    /// Bring an element into view.
    #[cfg(feature = "places")]
    pub fn show_node(&mut self, node: u32) {
        self.reveal(node);
    }

    /// Whether a person can use this element now.
    #[cfg(feature = "places")]
    pub fn usable(&self, node: u32) -> bool {
        self.enabled(node) && !self.inert(node)
    }

    /// The node an author named with `id` or `testId`, in the applied revision.
    pub fn find(&self, name: &str) -> Option<u32> {
        self.companion.nodes.iter().find_map(|(&id, m)| {
            (m.id.as_deref() == Some(name) || m.test_id.as_deref() == Some(name)).then_some(id)
        })
    }

    /// The text of the node an author named `name`, as the applied revision holds it.
    pub fn text(&self, name: &str) -> Option<String> {
        let row = self.snapshot.row::<exact_scene::Text>(self.find(name)?);
        row.map(|(_, text)| text.clone())
    }

    /// The session's location.
    pub fn url(&self) -> String {
        self.engine.url()
    }

    /// The size the session is laid out at, in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Lay the session out again for a display of `size` pixels.
    pub fn resize(&mut self, size: (u32, u32)) -> Result<(), String> {
        self.resize_scaled(size, 1.)
    }

    pub fn resize_scaled(&mut self, size: (u32, u32), text_scale: f32) -> Result<(), String> {
        if self.size != size {
            self.cancel_height()?;
        }
        self.set_viewport(size, text_scale);
        self.settle()
    }

    pub(crate) fn set_viewport(&mut self, size: (u32, u32), text_scale: f32) {
        self.size = size;
        self.engine.resize(Viewport {
            font: font::SIZE * text_scale,
            ..viewport(size)
        });
        self.stale = true;
    }

    /// Run every turn that is ready, answer the calls and the HTTP work they release, do
    /// what their actions ask of the host, and apply the revision they publish, which is
    /// acknowledged when its frame is presented ([`Host::present`]). This is the one place
    /// that runs the engine: what posts input sets `posted` and leaves the turn to it.
    pub fn settle(&mut self) -> Result<(), String> {
        self.settle_from(false)
    }

    fn drain_input(&mut self) {
        while self.engine.run() != Verdict::Idle {}
    }

    fn settle_from(&mut self, press: bool) -> Result<(), String> {
        #[cfg(feature = "loopback-stream")]
        let mut _resume = None;
        for turn in 0..64 {
            self.drain_input();
            // This display never replays old turns. Each can hold a whole field.
            self.engine.forget_turns(self.engine.next_turn_index());
            let calls: Vec<exact_engine_api::Call<Capability>> = self.engine.released_calls();
            #[cfg(not(feature = "loopback-stream"))]
            let work = self.engine.take_work();
            #[cfg(feature = "loopback-stream")]
            let work = match self.loopback.as_mut().and_then(|l| l.stream.as_mut()) {
                Some(s) => s.release(&mut self.engine),
                None => self.engine.take_work(),
            };
            if C::cancellable() {
                for retired in self.engine.take_cancelled() {
                    self.asked.retain(|key, capability| {
                        if capability.ticket() != retired {
                            return true;
                        }
                        self.calls.cancel(*key);
                        false
                    });
                }
            }
            #[cfg(any(feature = "clipboard", feature = "copy-output"))]
            if press && turn == 0 {
                self.engine.take_clipboard_writes(|text| {
                    #[cfg(feature = "copy-output")]
                    if let Some(write) = &self.copy {
                        return write(text);
                    }
                    #[cfg(feature = "clipboard")]
                    self.calls.write_text(text);
                });
            }
            let commands = self.engine.drain_terminal_commands();
            for call in &calls {
                // A completion in the next turn cannot reuse the initiating press.
                self.ask(call, press && turn == 0);
            }
            #[cfg(feature = "notifications")]
            self.calls.flush_reminders();
            // What a function answered at once is here already; the rest arrives later.
            let mail = self.take_mail();
            self.deliveries += mail.len() as u64;
            let quiet =
                calls.is_empty() && work.is_empty() && commands.is_empty() && mail.is_empty();
            for arrived in mail {
                match arrived {
                    #[cfg(feature = "loopback-stream")]
                    Mail::Records(batch) => {
                        if let Some(s) = self.loopback.as_mut().and_then(|l| l.stream.as_mut()) {
                            _resume = s.deliver(&mut self.engine, batch);
                        }
                    }
                    Mail::Called(call, reply) => {
                        if let Some(capability) = self.asked.remove(&call) {
                            self.engine.deliver(&capability, Reply::Called(reply));
                        }
                    }
                    Mail::Fetched(capability, reply) => self.deliver_fetch(capability, reply),
                    Mail::Typed(field, text) => {
                        self.typing = None;
                        if let Some(text) = text {
                            self.type_text(field, text);
                        }
                    }
                }
            }
            #[cfg(all(target_os = "linux", feature = "commands", feature = "sends"))]
            self.http.window_epoch(self.engine.seen_auth_epoch());
            #[cfg(feature = "loopback")]
            let single = press && turn == 0 && work.len() == 1;
            for item in work {
                let answer = HttpAnswer::to(item.capability.clone(), &self.mailbox);
                #[cfg(feature = "loopback")]
                if let Some(local) = &mut self.loopback {
                    let owner = single
                        .then(|| self.engine.http_owner(&item.capability))
                        .flatten();
                    local.submit(&item, answer, owner);
                    #[cfg(feature = "post-attention")]
                    local.submitted(&item, |name| {
                        self.engine.slot_by_name(name) == Some(&Value::Bool(true))
                    });
                    continue;
                }
                self.http.submit(&item, answer);
            }
            self.http.dispatch(&|cap| self.engine.http_owner(cap));
            #[cfg(feature = "text-export")]
            if press && turn == 0 {
                self.export_text(&commands);
            }
            #[cfg(feature = "web-links")]
            if press && turn == 0 {
                let asked = commands.iter().find(|(name, _)| name == "openURL");
                if let Some(address) = asked.and_then(|(_, args)| args.first()?.as_str()) {
                    self.browse(address);
                }
            }
            for (name, arguments) in commands {
                self.command(&name, &arguments);
            }
            self.take()?;
            if quiet && !std::mem::take(&mut self.posted) {
                if self.unshown.is_none() && !self.awaiting_display {
                    self.show_dialogs();
                }
                #[cfg(feature = "dialogs")]
                {
                    self.follow_dialogs();
                    if self.report_closed()? {
                        continue;
                    }
                }
                let gone = |focus: u32| self.snapshot.item(focus).is_none();
                if self.focus.is_some_and(gone) {
                    self.focus = None;
                }
                self.refresh();
                #[cfg(feature = "artwork")]
                if self.report_artwork()? {
                    continue;
                }
                return Ok(());
            }
        }
        Err("the session ran 64 passes without settling; check its resources and actions for one that asks again on every answer".into())
    }

    /// Apply the revision the engine has published, then do what actions asked of a node
    /// it may hold. While an applied revision waits for its frame the engine keeps what
    /// changes and publishes it as one revision once that frame is presented, so a call
    /// that returns here loses nothing: [`Host::present`] settles again.
    fn take(&mut self) -> Result<(), String> {
        if self.unshown.is_some() || self.awaiting_display {
            return Ok(());
        }
        self.engine
            .prepare_list_viewports()
            .map_err(|v| format!("list viewport measurement failed: {v:?}"))?;
        // A projection admits only passive views with fixed membership
        // and metadata. A fallback takes a fresh companion in the same turn.
        let taken = if self.engine.presentation_offsets().is_some() {
            self.engine.take_revision()?.map(|rev| (rev, None))
        } else {
            self.engine
                .take_revision_with_display(Some(&self.companion))?
                .map(|(rev, meta)| (rev, Some(meta)))
        };
        if let Some((revision, companion)) = taken {
            self.restore_panes();
            let held = self
                .pressed
                .filter(|&node| !self.click_canceled && self.button(node));
            let generation = held
                .and_then(|node| self.snapshot.item(node))
                .map(|item| item.node.generation);
            self.snapshot.apply(&revision)?;
            #[cfg(feature = "follow-end")]
            self.place_followers();
            if let Some(companion) = companion {
                // A later turn can replace a route before GTK paints this revision.
                #[cfg(all(target_os = "linux", feature = "desktop"))]
                if let Some(media) = self.media.as_deref_mut() {
                    *media = self.engine.image_and_vector_rows()?;
                }
                if let Some(node) = held {
                    self.click_canceled = self.snapshot.item(node).map(|item| item.node.generation)
                        != generation
                        || self.companion.nodes.get(&node).and_then(|m| m.id.as_ref())
                            != companion.nodes.get(&node).and_then(|m| m.id.as_ref());
                }
                self.companion = companion;
                #[cfg(feature = "artwork")]
                self.follow_artwork()?;
                self.refresh_navigation();
            } else {
                self.companion.revision = revision.header.revision;
            }
            self.unshown = Some(revision.header.revision);
            // What the engine now holds as a field's value replaces what was typed into it;
            // drop entries for unmounted fields and scrollers.
            let held = &self.companion.nodes;
            self.typed
                .retain(|node, _| held.get(node).is_some_and(|m| m.value.is_none()));
            let mounted = |node: u32| self.snapshot.item(node).is_some();
            self.scroll.retain(|&node, _| mounted(node));
            #[cfg(feature = "pointing")]
            self.across.retain(|&node, _| mounted(node));
            #[cfg(feature = "list-seek")]
            if self.native_aim.is_none() {
                for (&node, offset) in &mut self.scroll {
                    if let Some(top) = self.engine.display_list_offset(node) {
                        *offset = top as f32;
                    }
                }
            }
            self.stale = true;
        } else {
            #[cfg(feature = "artwork")]
            self.repaint_artwork()?;
        }
        self.apply_aims();
        Ok(())
    }

    /// Hand a call to the app's function, with the answer it is to give.
    fn ask(&mut self, call: &exact_engine_api::Call<Capability>, _activated: bool) {
        self.calls_asked += 1;
        self.asked.insert(self.calls_asked, call.capability.clone());
        let answer = Answer::to(self.calls_asked, self.mailbox.clone());
        #[cfg(any(test, feature = "providers"))]
        let answer = {
            let mut answer = answer;
            answer.activated = _activated;
            answer
        };
        let mut reader = exact_plan::bytes::Reader::new(&call.args);
        let decoded = match Value::decode(&mut reader) {
            Ok(value) => value,
            Err(e) => {
                let source = &call.source;
                let message = format!("the arguments of `{source}` do not decode: {e:?}");
                return answer.fail_or(Err(message), CallFailureKind::BadArguments);
            }
        };
        let args = match &decoded {
            Value::List(items) => items.as_ref(),
            value => std::slice::from_ref(value),
        };
        #[cfg(all(target_os = "linux", feature = "activities"))]
        let Some(answer) = crate::desktop::activity::dispatch(
            self.activities.as_deref_mut(),
            &call.source,
            args,
            answer,
        ) else {
            return;
        };
        #[cfg(feature = "providers")]
        if let Some(cmd) = self.calls.view_command(&call.source, args) {
            if self.view_commands.len() >= 32 {
                return answer.give(Err("too many pending Linux view commands".into()));
            }
            self.view_commands.push(cmd);
            self.stale = true;
            return answer.give(Ok(Value::Unit));
        }
        self.calls.call(&call.source, args, answer);
    }

    /// Call `wake` whenever something arrives for the session from another thread: the
    /// loop that shows the session wakes and settles it.
    pub fn wake_with(&self, wake: Box<dyn Fn() + Send>) {
        self.mailbox.wake_with(wake);
    }

    /// How many calls the app's functions have yet to answer.
    pub fn unanswered(&self) -> usize {
        self.asked.len()
    }

    fn acknowledgement(&self, revision: u64) -> Acknowledgement {
        Acknowledgement {
            session: self.snapshot.header.session,
            generation: self.snapshot.header.generation,
            revision,
        }
    }

    /// A keypad key acts on the presented frame. An open menu takes Back and Escape
    /// first. Otherwise a shown button whose `aria-keyshortcuts` names the key takes
    /// it and is pressed unless disabled. Next, `keydown` handlers from the focus up
    /// can call `preventDefault()` to suppress the keypad default.
    /// By default, an arrow moves focus, Ok presses the focused control or opens the
    /// system keyboard for a field, Back goes back one step and Escape dismisses a dialog.
    pub fn key(&mut self, key: Key) -> Result<After, String> {
        self.strike(key, false)
    }

    /// A key still held, repeating. A repeat is not a press: a button takes its key again
    /// and is not pressed again, and Ok, Back and Escape act once for one hold. An arrow
    /// keeps moving the focus.
    pub fn repeat(&mut self, key: Key) -> Result<After, String> {
        self.strike(key, true)
    }

    fn strike(&mut self, key: Key, repeat: bool) -> Result<After, String> {
        if matches!(key, Key::Back | Key::Named("Escape")) && self.menu_back(repeat) {
            return Ok(self.after());
        }
        if let Some(name) = key.name() {
            if self.heard(name, Held::default(), repeat, false)? {
                return Ok(self.after());
            }
        }
        match key {
            Key::Arrow(direction) => {
                self.step(direction);
                self.settle()?;
            }
            _ if repeat => {}
            Key::Ok => match self.live_focus() {
                Some(field) if self.editable(field) => self.ask_keyboard(field),
                Some(focus) => self.press(focus)?,
                None => {}
            },
            Key::Back => {
                return match self.back()? {
                    After::Leave if self.leave.as_mut().is_some_and(|leave| leave()) => {
                        Ok(After::Stay)
                    }
                    after => Ok(after),
                }
            }
            Key::Named("Escape") if !self.companion.open_modals.is_empty() => return self.back(),
            Key::Named(_) => {}
        }
        Ok(self.after())
    }

    /// A shortcut takes priority over keydown unless the focused field is typing.
    fn heard(&mut self, name: &str, held: Held, repeat: bool, typed: bool) -> Result<bool, String> {
        if let Some(button) = self.answers(name, held, typed) {
            if !repeat && self.enabled(button) {
                self.press(button)?;
            }
            return Ok(true);
        }
        self.prevented = false;
        let top = self.companion.open_modals.last();
        let dialog = top.and_then(|id| self.find(id));
        let focus = self.live_focus();
        let modifiers = [held.shift, held.control, held.alt, held.meta];
        self.engine
            .dispatch_display_key(focus, dialog, name, Some((modifiers, repeat)))?;
        self.settle()?;
        Ok(self.prevented || self.closed)
    }

    fn after(&self) -> After {
        match self.closed {
            true => After::Close,
            false => After::Stay,
        }
    }

    /// Whether another page or tab hides what starts at this node.
    pub fn hides(&self, node: u32) -> bool {
        self.navigation.hidden.contains(&node)
    }

    pub(crate) fn inert(&self, node: u32) -> bool {
        self.navigation.covered(&self.snapshot, node)
            || self.snapshot.authored_inert(node)
            || self.menus.hidden(&self.snapshot, &self.companion, node)
    }

    pub fn title(&self) -> Option<&str> {
        self.companion
            .nodes
            .values()
            .find_map(|m| m.head_title.as_deref())
    }

    pub fn submit(&mut self, node: u32) -> Result<(), String> {
        if self.enabled(node) && !self.inert(node) {
            self.engine.terminal_submit(node)?;
            // Enter sends a form as a press on its button does.
            let press = cfg!(any(feature = "native-fields", feature = "loopback"));
            self.settle_from(press)?;
        }
        Ok(())
    }

    pub fn commands<K: Clone + Ord>(
        &self,
        normalize: impl Fn(&str) -> Option<K>,
    ) -> Vec<exact_core_engine::DesktopCommand<K>> {
        self.engine
            .desktop_commands(&self.snapshot, |node| !self.inert(node), normalize)
    }

    pub fn region(
        &self,
        node: u32,
        sites: &[exact_core_plan::remote::Site],
    ) -> Option<(usize, exact_core_plan::remote::Content<'_>)> {
        self.engine.terminal_region(node, sites)
    }

    pub fn reorders(&self) -> Vec<exact_core_engine::ReorderPart> {
        self.engine.terminal_reorders()
    }

    pub fn gesture(
        &mut self,
        node: u32,
        generation: u32,
        kind: exact_motion::gesture::GestureCommitKind,
    ) -> Result<(), String> {
        use exact_motion::gesture::GestureCommitKind::*;
        if !kind.is_valid() {
            return Ok(());
        }
        if self.companion.nodes.get(&node).is_some_and(|m| {
            (m.has_gesture || matches!(kind, ReorderDrop(_))) && !m.pointer_ignored
        }) && self.snapshot().item(node).is_some_and(|n| {
            n.node.generation == generation && n.node.flags & exact_scene::flag::DISABLED == 0
        }) && !self.inert(node)
        {
            if matches!(kind, ReorderDrop(_)) {
                self.engine
                    .terminal_reorder(node, generation, &kind.format_payload())?;
                return self.settle();
            }
            use exact_plan::{EventKind as Event, Value::Number};
            let (event, args): (_, &[exact_plan::Value]) = match kind {
                SwipeLeft => (Event::Swipeleft, &[]),
                SwipeRight => (Event::Swiperight, &[]),
                DoubleTap { x, y } => (
                    Event::Dblclick,
                    &[exact_plan::Value::record(vec![Number(x), Number(y)])],
                ),
                TransformRelease {
                    x,
                    y,
                    scale,
                    vx,
                    vy,
                    vscale,
                } if [x, y, scale].iter().all(|&a| (a as f32).is_finite()) && scale as f32 > 0. => {
                    (
                        Event::Transformrelease,
                        &[
                            Number(x),
                            Number(y),
                            Number(scale),
                            Number(vx),
                            Number(vy),
                            Number(vscale),
                        ],
                    )
                }
                LongPress => (Event::Longpress, &[]),
                PanRelease { vx, vy } => (Event::Panrelease, &[Number(vx), Number(vy)]),
                HeightRelease { height, velocity } => {
                    (Event::Heightrelease, &[Number(height), Number(velocity)])
                }
                DetentRelease { target, velocity } if (target as f32).is_finite() => {
                    (Event::Detentrelease, &[Number(target), Number(velocity)])
                }
                _ => return Ok(()),
            };
            self.engine.terminal_gesture(node, event, args)?;
            self.settle()?;
        }
        Ok(())
    }

    pub fn hover(&mut self, node: u32, entered: bool) -> Result<(), String> {
        if self
            .companion
            .nodes
            .get(&node)
            .is_some_and(|m| m.has_hover && !m.pointer_ignored)
            && !self.inert(node)
        {
            self.engine.terminal_hover(node, entered)?;
            self.settle()?;
        }
        Ok(())
    }

    pub(crate) fn finish_link(&mut self, fragment: Option<String>) -> Result<(), String> {
        if let Some(target) = fragment {
            self.aimed.push(Aim::Element(Aimed::Reveal, target));
        }
        self.settle()
    }

    fn menu_binding(&self, node: u32) -> Option<exact_core_engine::terminal_menus::Binding> {
        self.companion.menu_binding(&self.snapshot, node, |n| {
            self.navigation.covered(&self.snapshot, n)
        })
    }

    fn menu_back(&mut self, repeat: bool) -> bool {
        let depth = self.menus.stack.len();
        if depth > 0 && !repeat {
            self.dismiss_menu(depth - 1);
        }
        depth > 0
    }

    pub(crate) fn dismiss_menu(&mut self, depth: usize) {
        self.menus.dismiss(depth);
        self.project_panes();
        self.stale = true;
    }

    fn close_dialog(&mut self, id: &str, request: bool) -> Result<(), String> {
        let Some(node) = self.find(id) else {
            return Ok(());
        };
        if !self.companion.open_modals.iter().any(|s| s == id) {
            return Ok(());
        }
        if request {
            self.prevented = false;
            self.engine.terminal_dialog_event(node, true)?;
            self.settle()?;
            if self.prevented {
                return Ok(());
            }
        }
        if self.engine.close_terminal_modal_silently(id) {
            self.engine.terminal_dialog_event(node, false)?;
            self.settle()?;
        }
        Ok(())
    }

    /// A native editor sees the same outstanding draft as a painted field.
    pub fn field_text(&self, node: u32) -> &str {
        field_value(&self.snapshot, &self.companion, &self.typed, node)
    }

    /// Give the field `node` the text `text`, as typing it would.
    pub fn enter(&mut self, node: u32, text: String) -> Result<(), String> {
        self.type_text(node, text);
        self.settle()
    }

    fn type_text(&mut self, field: u32, text: String) {
        let read_only = |m: &TerminalNodeMeta| m.preferences.as_ref().is_some_and(|p| p.read_only);
        if !self.enabled(field)
            || self.inert(field)
            || self.companion.node(field).is_some_and(read_only)
        {
            return;
        }
        if let Some(e) = self
            .editor
            .as_mut()
            .filter(|e| e.field.node == field && e.initial.is_some())
        {
            e.changed = Some(text.clone());
        }
        self.typed.insert(field, text.clone());
        self.stale = true;
        self.posted = true;
        self.engine.post(Event::Text { node: field, text });
    }

    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub(crate) fn size_images(
        &mut self,
        sizes: &[exact_image_api::ImageSize],
    ) -> Result<(), String> {
        use exact_engine_api::Verdict;
        if !sizes.is_empty() {
            match self.engine.image_sizes(sizes) {
                Verdict::Accepted => self.settle()?,
                Verdict::Idle | Verdict::Dropped => (),
                verdict => return Err(format!("could not measure images: {verdict:?}")),
            }
        }
        Ok(())
    }

    /// Use `pictures` as the app's pictures: each image the scene holds shows the picture
    /// given for its source. An app that draws (a graph, a camera's frame) wakes the loop
    /// when it has a new picture, and the session asks for it as it settles.
    pub fn pictures_with(&mut self, pictures: Pictures) {
        self.sampling = crate::frame::Sampling::Nearest;
        self.pictures = Some(pictures);
        self.refresh();
    }

    /// Ask the app for the picture of each image source the scene holds, and forget the
    /// pictures of sources it no longer holds.
    fn refresh(&mut self) {
        let Some(pictures) = self.pictures.as_mut() else {
            return;
        };
        let nodes = self.companion.nodes.values();
        let mut held: Vec<&str> = nodes.filter_map(|m| m.image_source.as_deref()).collect();
        held.sort_unstable();
        held.dedup();
        let before = self.given.len();
        self.given
            .retain(|source, _| held.binary_search(&source.as_str()).is_ok());
        self.stale |= self.given.len() != before;
        #[cfg(feature = "web-reads")]
        held.retain(|&source| !self.stills || !self.given.contains_key(source));
        for source in held {
            if let Some(picture) = pictures(source) {
                self.given.insert(source.to_string(), picture);
                self.stale = true;
            }
        }
    }

    /// Use `keyboard` as the system's keyboard: Ok on a field asks it for the field's text.
    pub fn keyboard_with(&mut self, keyboard: Keyboard) {
        self.keyboard = Some(keyboard);
    }

    /// Use `leave` as what the system does when a keypad's Back has no step left in the
    /// app. With none, or when it takes the app nowhere, the key reports [`After::Leave`].
    pub fn leave_with(&mut self, leave: Leave) {
        self.leave = Some(leave);
    }

    /// Ok on the field `field`: put the system's keyboard up for it, titled with the
    /// field's name. The keys are the keyboard's until it gives its text.
    fn ask_keyboard(&mut self, field: u32) {
        let Some(keyboard) = self.keyboard.as_mut().filter(|_| self.typing.is_none()) else {
            return;
        };
        let title = self.snapshot.name(field).unwrap_or_default();
        let text = field_value(&self.snapshot, &self.companion, &self.typed, field);
        self.typing = Some(field);
        keyboard(&title, text, Typed::into(field, self.mailbox.clone()));
    }

    fn focused_control(&self) -> Option<&Control> {
        let focus = self.focus?;
        let shown = self.presented.as_ref()?;
        shown.controls.iter().find(|c| c.node == focus)
    }

    /// The focus, if the presented frame shows it and it is enabled: the control a key
    /// acts on. A focus behind an open dialog, or one not yet shown, takes no key.
    fn live_focus(&self) -> Option<u32> {
        let node = self.focused_control()?.node;
        self.enabled(node).then_some(node)
    }

    fn editable(&self, node: u32) -> bool {
        let item = self.snapshot.item(node);
        item.is_some_and(|item| item.node.flags & flag::EDITABLE != 0)
    }

    fn enabled(&self, node: u32) -> bool {
        let item = self.snapshot.item(node);
        item.is_some_and(|item| item.node.flags & flag::DISABLED == 0)
    }

    /// The first button presented whose `aria-keyshortcuts` names `key` with the
    /// modifiers `held`, enabled or not: a disabled one still takes its key. Enter and
    /// Space on a focused button are that button's.
    fn answers(&self, key: &str, held: Held, typed: bool) -> Option<u32> {
        let shown = self.presented.as_ref()?;
        let presses = matches!(key, "Enter" | " ") && held.types();
        if typed || (presses && self.focus.is_some_and(|focus| self.button(focus))) {
            return None;
        }
        shown.controls.iter().find_map(|c| {
            let meta = self.companion.nodes.get(&c.node)?;
            let mut keys = meta.aria_keyshortcuts.as_ref()?.split_ascii_whitespace();
            (self.button(c.node) && keys.any(|k| chord_matches(k, key, held))).then_some(c.node)
        })
    }

    fn kind(&self, node: u32) -> Option<Kind> {
        Kind::of(self.snapshot.item(node)?.node.kind)
    }

    /// A button, or a box an author made pressable.
    fn button(&self, node: u32) -> bool {
        matches!(self.kind(node), Some(Kind::Button | Kind::Pressable))
    }

    fn pressable(&self, node: u32) -> bool {
        let item = self.snapshot.item(node);
        let flagged = item.is_some_and(|item| item.node.flags & flag::PRESSABLE != 0);
        #[cfg(feature = "toggles")]
        let flagged = flagged || self.kind(node) == Some(Kind::Select);
        flagged || self.companion.nodes.get(&node).is_some_and(|m| m.has_press)
    }

    /// A node that is focusable for its handlers alone: not a control, a field or a
    /// pressable. One that holds a stop is no stop itself.
    fn container(&self, node: u32) -> bool {
        let plain = |kind: Kind| !kind.drawn_by_role() && kind != Kind::Pressable;
        self.kind(node).is_some_and(plain) && !self.pressable(node)
    }

    fn inside(&self, node: u32, ancestor: u32) -> bool {
        std::iter::successors(self.snapshot.parent(node), |&id| self.snapshot.parent(id))
            .any(|id| id == ancestor)
    }

    /// A control a keypad reaches by a key of its own: its `aria-keyshortcuts` names a
    /// key the keypad has, as a soft key's label does.
    fn keyed(&self, chords: Option<&str>) -> bool {
        let Keys::Keypad(keypad) = self.keys else {
            return false;
        };
        let names = keypad.iter().filter_map(|(_, key)| key.name());
        chords.unwrap_or("").split_ascii_whitespace().any(|chord| {
            names
                .clone()
                .any(|name| chord_matches(chord, name, Held::default()))
        })
    }

    /// The presented controls the focus stops at, in paint order, each with its box. On
    /// a keypad a control with a key of its own is reached by that key and is no stop for
    /// the arrows; `keyed` says whether such a control is a stop, as it is for Tab.
    fn stops(&self, keyed: bool) -> Vec<(u32, Rect)> {
        let Some(shown) = self.presented.as_ref() else {
            return Vec::new();
        };
        let reachable = |node: u32| {
            let flags = self.snapshot.item(node).map_or(0, |item| item.node.flags);
            let takes =
                flags & flag::DISABLED == 0 && flags & (flag::FOCUSABLE | flag::EDITABLE) != 0;
            takes
                && self.companion.nodes.get(&node).is_none_or(|meta| {
                    !meta.negative_tab_index
                        && (keyed || !self.keyed(meta.aria_keyshortcuts.as_deref()))
                })
        };
        let all: Vec<(u32, Rect)> = shown
            .controls
            .iter()
            .filter(|control| reachable(control.node))
            .map(|control| (control.node, control.rect))
            .collect();
        let holds = |node: u32| all.iter().any(|&(other, _)| self.inside(other, node));
        let stop = |&(node, _): &(u32, Rect)| !(self.container(node) && holds(node));
        all.iter().copied().filter(stop).collect()
    }

    /// An arrow: the focus moves to the nearest stop that way, which is scrolled into
    /// view. From no focus it takes the first stop; from a container, the first stop in
    /// it. With no stop that way the focus stays, and up or down scrolls the page a line.
    fn step(&mut self, direction: Direction) {
        let mut stops = self.stops(false);
        let next = if let Some(control) = self.focused_control() {
            let focus = control.node;
            if self.container(focus) {
                if let Some(&(child, _)) = stops.iter().find(|&&(id, _)| self.inside(id, focus)) {
                    return self.focus_by_key(child);
                }
            }
            stops.retain(|stop| stop.0 != focus);
            (self.search)(direction, control.rect, &stops)
        } else {
            stops.first().map(|stop| stop.0)
        };
        match (next, direction) {
            (Some(next), _) => self.focus_by_key(next),
            (None, Direction::Down) => self.scroll_by(|_| font::LINE as f32),
            (None, Direction::Up) => self.scroll_by(|_| -(font::LINE as f32)),
            (None, _) => {}
        }
    }

    /// A key moved the focus to `node`: it is shown there and scrolled into view.
    fn focus_by_key(&mut self, node: u32) {
        self.focus = Some(node);
        self.ring = true;
        self.stale = true;
        self.reveal(node);
    }

    /// Transfer ordered focus, reveal and editor requests to the native presenter.
    pub fn take_native_aim(&mut self) -> Vec<(u32, Aimed)> {
        std::mem::take(self.native_aim.get_or_insert_with(Vec::new))
    }

    /// GTK keeps the live offset and reports only travel the engine observes.
    pub fn scroll_quiet_interval(&self, node: u32) -> Option<(f64, f64)> {
        self.engine.scroll_quiet_interval(node)
    }

    pub fn report_scroll(&mut self, node: u32, position: ScrollPosition) -> Result<(), String> {
        if self.has_scroller(node) && self.post_scroll(node, position) {
            self.settle()?;
        }
        Ok(())
    }

    fn has_scroller(&self, node: u32) -> bool {
        self.presented
            .as_ref()
            .is_some_and(|frame| frame.scrollers.iter().any(|s| s.node == node))
    }

    fn post_scroll(&mut self, node: u32, position: ScrollPosition) -> bool {
        // A queued offset can already be covered by the latest refill.
        // A second, shorter step could otherwise retire visible rows.
        if self
            .scroll_quiet_interval(node)
            .is_some_and(|(lo, hi)| (lo..hi).contains(&position.offset))
        {
            return false;
        }
        self.engine.post(Event::Scroll {
            node,
            motion: ScrollMotion::Offset(position.offset),
            position: Some(position),
        });
        true
    }

    /// Back: an open dialog is dismissed, else the route goes back one entry, else the
    /// app has no step left to take.
    fn back(&mut self) -> Result<After, String> {
        if let Some(dialog) = self.companion.open_modals.last().cloned() {
            #[cfg(feature = "dialogs")]
            if !self.dismissible(&dialog, "closerequest") {
                return Ok(self.after());
            }
            self.close_dialog(&dialog, true)?;
            return Ok(self.after());
        }
        let before = self.engine.url();
        self.engine.post(Event::Back);
        self.settle()?;
        Ok(match self.engine.url() == before {
            true => After::Leave,
            false => self.after(),
        })
    }

    /// Make the session clock the host's, in milliseconds. A plan with a timer needs
    /// one before its first wake.
    pub fn lend_clock(&mut self, now_ms: Box<dyn FnMut() -> f64>) -> Result<(), String> {
        match self.engine.live_clock(now_ms) {
            Verdict::Accepted => Ok(()),
            verdict => Err(format!(
                "the engine refused the live clock ({verdict:?}); lend it once, after boot"
            )),
        }
    }

    /// Where the lent clock must read zero, when the app reads the date.
    #[cfg(feature = "place")]
    pub fn origin(&self) -> Option<std::time::Instant> {
        self.place.as_ref().map(|clock| clock.origin())
    }

    /// Tell the app when the system's date, zone or locale has changed.
    #[cfg(feature = "place")]
    pub fn follow_place(&mut self, told: bool) -> Result<(), String> {
        let Some(clock) = &mut self.place else {
            return Ok(());
        };
        if clock.changed(told)? {
            self.engine.update_host_facts(|facts| clock.apply(facts));
            self.settle()?;
        }
        Ok(())
    }

    /// Tell the app whether its window has the keyboard and can be seen.
    #[cfg(feature = "place")]
    pub fn follow_window(&mut self, focused: bool, hidden: bool) -> Result<(), String> {
        let changed = self.engine.set_window_visibility(focused, hidden);
        if changed.map_err(|e| format!("window state: {e:?}"))? {
            self.settle()?;
        }
        Ok(())
    }

    /// When the session next needs a wake, on the lent clock; none while no timer is armed.
    pub fn deadline(&mut self) -> Option<f64> {
        self.engine.armed_deadline().map(|arm| arm.time.at_ms)
    }

    /// The lent clock reads `now_ms`: run the timer that is due, if one is.
    pub fn wake(&mut self, now_ms: f64) -> Result<(), String> {
        if let Some(arm) = self
            .engine
            .armed_deadline()
            .filter(|arm| arm.time.at_ms <= now_ms)
        {
            self.engine.post_deadline(arm, now_ms);
            self.settle()?;
        }
        Ok(())
    }
}

pub(crate) fn viewport(size: (u32, u32)) -> Viewport {
    Viewport {
        width: size.0 as f32,
        height: size.1 as f32,
        font: font::SIZE,
    }
}
