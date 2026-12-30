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
#[cfg(feature = "hints")]
pub use exact_core_engine::terminal_menus::Binding;
use exact_core_engine::{Capability, CoreEngine, HostInputs, TerminalCompanion};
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

#[cfg(any(feature = "headless", feature = "frames"))]
mod admit;
#[cfg(feature = "artwork")]
pub mod artwork;
#[cfg(any(feature = "pages", feature = "reader"))]
pub(crate) mod asks;
#[cfg(feature = "toggles")]
pub mod choosing;
#[cfg(feature = "dialogs")]
mod dialogs;
#[cfg(feature = "native-fields")]
mod fields;
mod focus;
pub(crate) use focus::displayed;
mod follow;
#[cfg(all(target_os = "linux", feature = "frames"))]
pub mod frames;
mod gestures;
#[cfg(feature = "headless")]
pub mod headless;
pub mod height;
mod menus;
mod mount;
#[cfg(feature = "pointer-events")]
mod mouse;
#[cfg(feature = "pages")]
pub mod pages;
#[cfg(feature = "pointing")]
pub mod pointing;
pub mod reveal;
pub(crate) mod scroll;
#[cfg(all(target_os = "linux", feature = "signed-live"))]
pub(crate) use mount::Request;
#[cfg(feature = "status-item")]
pub mod bar;
pub(crate) mod pointer;
#[cfg(feature = "shortcut-menu")]
pub mod shortcut;
mod stage;
#[cfg(feature = "status-item")]
pub mod status;
use stage::Aim;
mod typing;
#[cfg(any(
    feature = "contrast",
    feature = "desktop",
    feature = "frames",
    feature = "full-screen",
    feature = "kept-window",
    feature = "place"
))]
mod window;
#[cfg(any(feature = "contrast", feature = "signed-live"))]
pub use window::turn;
#[cfg(any(feature = "desktop", feature = "frames"))]
pub(crate) use window::WindowFacts;

#[cfg(feature = "pointer-events")]
pub use mouse::{Button, DRAG};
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

/// What a press asks another application to open.
#[cfg(feature = "web-links")]
pub enum Launch<'a> {
    Web(&'a str),
    File { path: &'a str, title: &'a str },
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

    /// The streams that the app's package declares.
    #[cfg(feature = "event-streams")]
    fn event_streams(&self) -> Option<crate::event_streams::Declared> {
        None
    }

    /// A person picked a file, and `name` is these bytes of the window's `copy`.
    #[cfg(feature = "app-http")]
    fn picked(&self, _name: &str, _copy: &Arc<std::fs::File>, _bytes: std::ops::Range<u64>) {}

    /// The window has given up every file that a person picked.
    #[cfg(feature = "app-http")]
    fn revoke_files(&self) {}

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
    #[cfg(all(target_os = "linux", feature = "reader"))]
    fn documents(&self) -> Option<&crate::desktop::reader::Documents> {
        None
    }

    #[cfg(all(target_os = "linux", feature = "showcase"))]
    fn regions(&self) -> Option<&dyn crate::desktop::regions::Registry> {
        None
    }

    #[cfg(all(target_os = "linux", feature = "desktop"))]
    fn image(&self, _url: String, _answer: Box<dyn FnOnce(Option<Vec<u8>>) + Send>) -> bool {
        false
    }

    /// The pictures that this carrier fetched for resources, which `image` shows.
    #[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
    fn pictures(&self) -> Option<&Arc<crate::reads::SourcePictures>> {
        None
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
    Reveal(reveal::Align),
    /// Move a scroller by signed x and y distances, in finite float bits.
    ScrollBy([u32; 2]),
    /// Move a list as little as shows one of its rows, and the scrollers around the list.
    #[cfg(feature = "list-seek")]
    ScrollWithin(reveal::RowAim),
    #[cfg(feature = "commands")]
    Edit(exact_core_engine::EditorCommand),
    /// Open the picker of a control.
    #[cfg(feature = "commands")]
    Picker,
}

/// Say in the log why a `format` changes nothing.
#[cfg(feature = "commands")]
pub(crate) fn unformatted(edit: &exact_core_engine::EditorCommand, why: &str) {
    if let exact_core_engine::EditorCommand::Format(words) = edit {
        eprintln!("`format` with {:?} changes nothing. {why}", words[0]);
    }
}

/// Why a `format` with this id is dropped.
#[cfg(feature = "commands")]
pub(crate) const NO_MARKDOWN: &str = "No Markdown field with this id is open for editing.";

#[cfg(any(
    feature = "commands",
    feature = "desktop-audio",
    feature = "pages",
    feature = "range-text",
    feature = "native-fields",
    feature = "reader",
    feature = "videos"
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

/// What the images and drawings of the applied scene show.
#[cfg(all(target_os = "linux", feature = "desktop"))]
#[derive(Default)]
pub(crate) struct Media {
    pub images: Vec<exact_core_engine::ImageNodeRow>,
    pub drawings: Vec<exact_core_engine::VectorNodeRow>,
    /// The engine's turn when they were read.
    turn: u64,
}

#[cfg(all(target_os = "linux", feature = "desktop"))]
impl Media {
    /// Reads the applied revision, and says whether anything changed.
    pub(crate) fn read<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &CoreEngine<D, E, R, S>,
    ) -> Result<bool, String> {
        self.turn = engine.next_turn_index();
        let (images, drawings) = engine.image_and_vector_rows()?;
        let changed = images != self.images || drawings != self.drawings;
        (self.images, self.drawings) = (images, drawings);
        Ok(changed)
    }

    /// Reads again after a turn that published no revision, as a change of a drawing alone does.
    pub(crate) fn follow<const D: bool, const E: bool, const R: bool, const S: u32>(
        media: &mut Option<Box<Self>>,
        engine: &CoreEngine<D, E, R, S>,
    ) -> Result<bool, String> {
        let Some(media) = media else { return Ok(false) };
        Ok(media.turn != engine.next_turn_index() && media.read(engine)?)
    }
}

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
    windowed: bool,
    #[cfg(feature = "contrast")]
    contrast: Option<crate::paint::Contrast>,
    #[cfg(feature = "clear-ground")]
    clear: bool,
    /// A select whose list should open.
    #[cfg(feature = "toggles")]
    opened: Option<u32>,
    #[cfg(feature = "place")]
    place: Option<crate::place::Clock>,
    #[cfg(all(target_os = "linux", feature = "desktop", feature = "wall-clock"))]
    pub(crate) wall: Option<Box<crate::desktop::wall::Clock>>,
    #[cfg(all(target_os = "linux", feature = "activities"))]
    pub(crate) activities: Option<Box<crate::desktop::activity::Service>>,
    pub(crate) calls: C,
    #[cfg(feature = "copy-output")]
    copy: Option<Box<dyn Fn(&str)>>,
    #[cfg(feature = "web-links")]
    browse: Option<Box<dyn Fn(Launch<'_>)>>,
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
    #[cfg(feature = "event-streams")]
    pub(crate) streams: Option<Box<crate::event_streams::Connections>>,
    /// What reaches the session from other threads, until a pass delivers it.
    pub(crate) mailbox: Arc<Mailbox>,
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
    /// The buttons placed outside the page, in a plan that has one.
    #[cfg(feature = "status-item")]
    placed: Option<status::Placed>,
    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub(crate) media: Option<Box<Media>>,
    #[cfg(feature = "artwork")]
    pub(crate) artwork: Option<Box<artwork::Artwork>>,
    /// The revision applied and not yet presented.
    unshown: Option<u64>,
    awaiting_display: bool,
    /// The texts of `postMessage` from the turns up to the applied revision.
    #[cfg(feature = "surfaces")]
    pub(crate) messages: Vec<exact_core_engine::SurfaceMessage>,
    #[cfg(feature = "surface-snapshots")]
    captures: Vec<(u32, u32, Box<exact_core_engine::CanvasCapture>)>,
    presented: Option<Painted>,
    focus: Option<u32>,
    scroll: HashMap<u32, f32>,
    /// Each scroller's distance across from the start of its content. The engine reads only the
    /// other axis.
    #[cfg(feature = "pointing")]
    across: HashMap<u32, f32>,
    #[cfg(feature = "pointing")]
    pointing: pointing::Pointing,
    #[cfg(feature = "pointer-events")]
    mouse: mouse::Mouse,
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
    /// What actions asked of an `iframe`, with its `id`.
    #[cfg(any(feature = "pages", feature = "reader"))]
    asks: Vec<(String, asks::Ask)>,
    /// Where actions moved a video with `fastSeek`, with its `id`.
    #[cfg(feature = "videos")]
    seeks: Vec<(String, f64)>,
    /// The web addresses that presses asked the GTK window to open.
    #[cfg(all(feature = "desktop", feature = "web-links"))]
    pub(crate) links: Vec<String>,
    #[cfg(feature = "pages")]
    entry: pages::Entry,
    editor: Option<Box<Editing>>,
    blur: Option<Editor>,
    closed: bool,
    /// Whether an action called `removeAllRanges()`.
    #[cfg(feature = "commands")]
    unselected: bool,
    /// Whether the app last asked to show its window or to hide it.
    #[cfg(feature = "kept-window")]
    asked_window: Option<bool>,
    /// Whether the app last asked to fill the display or to leave it.
    #[cfg(feature = "full-screen")]
    asked_screen: Option<bool>,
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
    /// The text the system's keyboard opened on, while it is up.
    typing: Option<Box<typing::Asked>>,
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
    clicks: Option<Box<pointer::Clicks>>,
    #[cfg(feature = "slider")]
    slider: Option<pointer::Slider>,
    #[cfg(feature = "places")]
    places: bool,
    #[cfg(feature = "dialogs")]
    dialogs: Option<Box<dialogs::Dialogs>>,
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
    #[cfg(all(target_os = "linux", feature = "reader"))]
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

    #[cfg(feature = "app-surfaces")]
    pub fn surface_engine(&mut self) -> &mut CoreEngine<DATA, EDITS, ROUTES, SELECT> {
        &mut self.engine
    }

    #[cfg(feature = "surface-snapshots")]
    pub fn take_captures(&mut self) -> Vec<(u32, u32, Box<exact_core_engine::CanvasCapture>)> {
        std::mem::take(&mut self.captures)
    }

    #[cfg(feature = "app-surfaces")]
    pub fn surface_picture(&mut self, node: u32, generation: u32, picture: Option<Picture>) {
        let key = crate::paint::canvas_source(node, generation);
        if let Some(picture) = picture {
            self.given.insert(key, picture);
            self.stale = true;
        } else {
            self.stale |= self.given.remove(&key).is_some();
        }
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
        #[cfg(feature = "pages")]
        self.focus_moved(pages::At::Last);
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

    /// Settle after a frame is shown. A stream's values wait for the wake that they sent: each
    /// makes another frame due, and a fast sender would never let the display return.
    fn settle_shown(&mut self) -> Result<(), String> {
        self.settle_with(false, false)
    }

    fn drain_input(&mut self) {
        while self.engine.run() != Verdict::Idle {
            if let Some(why) = self.engine.view_event_refusal() {
                eprintln!("{why}");
            }
        }
    }

    pub(crate) fn settle_from(&mut self, press: bool) -> Result<(), String> {
        self.settle_with(press, true)
    }

    fn settle_with(&mut self, press: bool, streams: bool) -> Result<(), String> {
        #[cfg(feature = "loopback-stream")]
        let mut _resume = None;
        for turn in 0..64 {
            self.drain_input();
            #[cfg(feature = "picture-cache")]
            self.observe_picture_account()?;
            // This display never replays old turns. Each can hold a whole field.
            self.engine.forget_turns(self.engine.next_turn_index());
            let mut calls: Vec<exact_engine_api::Call<Capability>> = self.engine.released_calls();
            #[cfg(not(feature = "loopback-stream"))]
            let work = self.engine.take_work();
            #[cfg(feature = "loopback-stream")]
            let work = match self.loopback.as_mut().and_then(|l| l.stream.as_mut()) {
                Some(s) => s.release(&mut self.engine),
                None => self.engine.take_work(),
            };
            // The engine stops a retired stream when it hands out the cancelled work.
            #[cfg(feature = "event-streams")]
            let streams_run = self.streams.is_some();
            #[cfg(not(feature = "event-streams"))]
            let streams_run = false;
            if C::cancellable() || streams_run {
                for retired in self.engine.take_cancelled() {
                    // An action can cancel the call that it has just sent.
                    calls.retain(|call| call.capability.ticket() != retired);
                    self.asked.retain(|key, capability| {
                        if capability.ticket() != retired {
                            return true;
                        }
                        self.calls.cancel(*key);
                        false
                    });
                }
            }
            let called = !calls.is_empty();
            #[cfg(feature = "event-streams")]
            let called = self.run_streams() || called;
            #[cfg(all(feature = "clipboard", feature = "clipboard-read"))]
            if press && turn == 0 {
                for write in self.engine.take_ordered_clipboard_writes() {
                    for call in &write.take_earlier(&mut calls) {
                        self.ask(call, true);
                    }
                    self.calls.write_text(&write.text);
                }
            }
            #[cfg(any(
                all(feature = "clipboard", not(feature = "clipboard-read")),
                feature = "copy-output"
            ))]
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
            // A stream can send faster than the page settles, so each settling takes its
            // values once.
            let mail = self.take_mail(streams && turn == 0);
            self.deliveries += mail.len() as u64;
            let quiet = !called && work.is_empty() && commands.is_empty() && mail.is_empty();
            #[cfg(any(feature = "web-reads", feature = "reads"))]
            let pictures_only = !quiet
                && !called
                && commands.is_empty()
                && work.iter().all(|item| item.capability.picture.is_some())
                && mail
                    .iter()
                    .all(|item| matches!(item, Mail::Fetched(cap, _) if cap.picture.is_some()));
            for arrived in mail {
                match arrived {
                    #[cfg(feature = "loopback-stream")]
                    Mail::Records(batch) => {
                        if let Some(s) = self.loopback.as_mut().and_then(|l| l.stream.as_mut()) {
                            _resume = s.deliver(&mut self.engine, batch);
                        }
                    }
                    #[cfg(feature = "event-streams")]
                    Mail::Streamed(id, heard) => self.hear_stream(id, heard),
                    Mail::Called(call, reply) => {
                        if let Some(capability) = self.asked.remove(&call) {
                            self.engine.deliver(&capability, Reply::Called(reply));
                        }
                    }
                    #[cfg(feature = "services")]
                    Mail::Sent(call, line) => self.publish(call, &line),
                    #[cfg(all(test, not(feature = "services")))]
                    Mail::Sent(call, line) => drop((call, line)),
                    Mail::Fetched(capability, reply) => self.deliver_fetch(capability, reply),
                    #[cfg(any(feature = "queries", feature = "linked-queries"))]
                    Mail::Reread => {
                        self.engine.refresh_app_sources();
                    }
                    Mail::Typed(text) => {
                        self.typing = self.typing.take().zip(text).map(|(mut asked, text)| {
                            asked.reply = Some(text);
                            asked
                        });
                    }
                }
            }
            #[cfg(all(target_os = "linux", feature = "commands", feature = "sends"))]
            self.http.window_epoch(self.engine.seen_auth_epoch());
            #[cfg(feature = "loopback")]
            let single = press && turn == 0 && work.len() == 1;
            for mut item in work {
                // Few workers send these requests, and a cancelled one keeps its worker. So no
                // server is asked to hold one, and a `live` read polls (LLP 1016.004 D2).
                if (item.headers.last()).is_some_and(|(k, v)| k == "Prefer" && v == "wait=7") {
                    item.headers.truncate(item.headers.len() - 2);
                }
                let limit = self.engine.request_limit(&item.capability);
                #[cfg(feature = "picture-cache")]
                if self.submit_cached_picture(&item, limit) {
                    continue;
                }
                let answer = HttpAnswer::to(item.capability.clone(), limit, &self.mailbox);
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
                self.preview_file(&commands);
                self.open_url(&commands);
            }
            for (name, arguments) in commands {
                self.command(&name, &arguments);
            }
            // The action after an answer.
            self.obey();
            // A picture pass already requires another drain. Include ready replies
            // before taking a revision, without waiting for workers or a new wake.
            #[cfg(any(feature = "web-reads", feature = "reads"))]
            if pictures_only {
                continue;
            }
            // `take` leaves later changes in the engine while a frame waits.
            let current = self.unshown.is_none() && !self.awaiting_display;
            self.take()?;
            if current {
                self.type_reply();
            }
            if quiet && !std::mem::take(&mut self.posted) {
                if self.unshown.is_none() && !self.awaiting_display {
                    self.show_dialogs();
                }
                #[cfg(feature = "dialogs")]
                {
                    self.follow_dialogs();
                    if let Some(dialogs) = &mut self.dialogs {
                        dialogs.closed.clear();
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
            .prepare_list_viewports_at(|node| {
                // Only a saved position beyond the old end needs restoring. A smaller
                // offset after measurement can be the same row under a shorter prefix.
                let at = *self.scroll.get(&node)?;
                let old = &self.snapshot.item(node)?.node;
                (at > scroll_limit(&self.snapshot, old)).then_some(at.into())
            })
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
            let tap = self.contact.and_then(|c| c.target);
            let [click, touch] = [held, tap].map(|target| {
                target.and_then(|node| {
                    self.snapshot
                        .item(node)
                        .map(|item| (node, item.node.generation))
                })
            });
            // Compare the displayed generation with the new one before applying the revision.
            if let Some(next) = &companion {
                self.typed.retain(|&node, _| {
                    let Some(meta) = next.nodes.get(&node) else {
                        return false;
                    };
                    meta.value.is_none()
                        && self.snapshot.item(node).is_some_and(|old| {
                            self.engine.node_generation(node) == Some(old.node.generation)
                                && (Kind::of(old.node.kind) != Some(Kind::File)
                                    || self.companion.node(node).and_then(|m| m.id.as_ref())
                                        == meta.id.as_ref())
                        })
                });
            }
            self.snapshot.apply(&revision)?;
            if let Some(companion) = companion {
                // A later turn can replace a route before GTK paints this revision.
                #[cfg(all(target_os = "linux", feature = "desktop"))]
                if let Some(media) = self.media.as_deref_mut() {
                    media.read(&self.engine)?;
                }
                let replaced = |(node, generation)| {
                    self.snapshot.item(node).map(|item| item.node.generation) != Some(generation)
                        || self.companion.nodes.get(&node).and_then(|m| m.id.as_ref())
                            != companion.nodes.get(&node).and_then(|m| m.id.as_ref())
                };
                self.click_canceled |= click.is_some_and(replaced);
                if let Some(contact) = &mut self.contact {
                    contact.canceled |= touch.is_some_and(replaced);
                }
                self.companion = companion;
                #[cfg(feature = "artwork")]
                self.follow_artwork()?;
                self.refresh_navigation();
            } else {
                self.companion.revision = revision.header.revision;
            }
            self.unshown = Some(revision.header.revision);
            self.scroll.retain(|&node, offset| {
                let Some(item) = self.snapshot.item(node) else {
                    return false;
                };
                if self.native_aim.is_none() && *offset <= scroll_limit(&self.snapshot, &item.node)
                {
                    if let Some(top) = self.engine.display_list_offset(node) {
                        *offset = top as f32;
                    }
                }
                true
            });
            // A pinned end belongs to this frame. The last report can still describe the old end.
            #[cfg(feature = "follow-end")]
            self.place_followers();
            #[cfg(feature = "pointing")]
            self.across
                .retain(|&node, _| self.snapshot.item(node).is_some());
            self.stale = true;
        } else {
            #[cfg(feature = "artwork")]
            self.repaint_artwork()?;
            #[cfg(all(target_os = "linux", feature = "desktop"))]
            {
                self.stale |= Media::follow(&mut self.media, &self.engine)?;
            }
        }
        self.apply_aims();
        #[cfg(any(feature = "commands", feature = "surface-snapshots"))]
        {
            let commands = self.engine.take_host_commands();
            self.resolved_commands(commands);
        }
        Ok(())
    }

    /// Hand a call to the app's function, with the answer it is to give.
    fn ask(&mut self, call: &exact_engine_api::Call<Capability>, _activated: bool) {
        self.calls_asked += 1;
        self.asked.insert(self.calls_asked, call.capability.clone());
        let answer = Answer::to(self.calls_asked, self.mailbox.clone());
        #[cfg(any(test, feature = "services"))]
        let answer = {
            let mut answer = answer;
            answer.activated = _activated;
            answer
        };
        #[cfg(feature = "script-worker")]
        let answer = answer.issued_for(call.target.clone(), call.capability.info().kind);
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
        if let Some(mut cmd) = self.calls.view_command(&call.source, args) {
            if self.view_commands.len() >= 32 {
                return answer.give(Err("too many pending Linux view commands".into()));
            }
            let unit = cmd.hold(answer);
            self.view_commands.push(cmd);
            self.stale = true;
            if let Some(answer) = unit {
                answer.give(Ok(Value::Unit));
            }
            return;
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
        self.dispatch_key(self.live_focus(), name, held, repeat, 0)
    }

    /// GTK supplies its own focus and runs the default only if the action allows it.
    pub(crate) fn dispatch_key(
        &mut self,
        focus: Option<u32>,
        name: &str,
        held: Held,
        repeat: bool,
        locks: u8,
    ) -> Result<bool, String> {
        self.prevented = false;
        let top = self.companion.open_modals.last();
        let dialog = top.and_then(|id| self.companion.dialog(id));
        let modifiers = [held.shift, held.control, held.alt, held.meta];
        self.engine
            .dispatch_display_key(focus, dialog, name, Some((modifiers, repeat)), locks)?;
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
            || self.navigation.inert(&self.snapshot, &self.companion, node)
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
            self.settle_from(true)?;
        }
        Ok(())
    }

    pub fn commands<K: Clone + Ord>(
        &self,
        normalize: impl Fn(&str) -> Option<K>,
    ) -> Vec<exact_core_engine::DesktopCommand<K>> {
        self.engine.desktop_commands(
            &self.snapshot,
            |node| !self.inert(node) && !self.companion.unseen(&self.snapshot, node),
            normalize,
        )
    }

    pub fn region(
        &self,
        node: u32,
        sites: &[exact_core_plan::remote::Site],
    ) -> Option<(usize, exact_core_plan::remote::Content<'_>)> {
        self.engine.terminal_region(node, sites)
    }

    pub(crate) fn finish_link(&mut self, fragment: Option<String>) -> Result<(), String> {
        if let Some(target) = fragment {
            self.aimed
                .push(Aim::Element(Aimed::Reveal(reveal::Align::FRAGMENT), target));
        }
        self.settle()
    }

    /// A native editor sees the same outstanding draft as a painted field.
    pub fn field_text(&self, node: u32) -> &str {
        field_value(&self.snapshot, &self.companion, &self.typed, node)
    }

    /// Show the host's draft or file selection until the app supplies a value.
    #[cfg(any(feature = "native-fields", feature = "toggles"))]
    pub fn show_draft(&mut self, node: u32, text: &str) {
        if self.field_text(node) != text {
            self.typed.insert(node, text.to_owned());
            self.stale = true;
        }
    }

    /// Give the field `node` the text `text`, as typing it would. A native editor calls this
    /// after it has applied `maxlength`, so that Undo can restore a longer text.
    pub fn enter(&mut self, node: u32, text: String) -> Result<(), String> {
        self.type_text(node, text);
        self.settle()
    }

    fn type_text(&mut self, field: u32, text: String) {
        if self.record_text(field, &text) {
            self.posted = true;
            self.engine.post(Event::Text { node: field, text });
        }
    }

    fn record_text(&mut self, field: u32, text: &str) -> bool {
        let read_only = |m: &TerminalNodeMeta| m.preferences.as_ref().is_some_and(|p| p.read_only);
        if !self.enabled(field)
            || self.inert(field)
            || self.companion.node(field).is_some_and(read_only)
        {
            return false;
        }
        if let Some(e) = self
            .editor
            .as_mut()
            .filter(|e| e.field.node == field && e.initial.is_some())
        {
            e.changed = Some(text.to_owned());
        }
        self.typed.insert(field, text.to_owned());
        self.stale = true;
        true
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

    /// The video moved to a native surface, or the decoder was replaced.
    #[cfg(feature = "desktop-video")]
    pub fn forget_picture(&mut self, source: &str) {
        self.stale |= self.given.remove(source).is_some();
    }

    /// Ask the app for the picture of each image source the scene holds, and forget the
    /// pictures of sources it no longer holds.
    fn refresh(&mut self) {
        let Some(pictures) = self.pictures.as_mut() else {
            return;
        };
        let nodes = self.companion.nodes.values();
        let mut held: Vec<&str> = nodes.filter_map(|m| m.image_source.as_deref()).collect();
        #[cfg(feature = "app-surfaces")]
        let canvas = |source: &str| source.starts_with("\0canvas/");
        #[cfg(not(feature = "app-surfaces"))]
        let canvas = |_: &str| false;
        held.sort_unstable();
        held.dedup();
        let before = self.given.len();
        self.given
            .retain(|source, _| canvas(source) || held.binary_search(&source.as_str()).is_ok());
        self.stale |= self.given.len() != before;
        #[cfg(feature = "artwork")]
        let artwork = self.artwork.as_deref();
        #[cfg(feature = "web-reads")]
        held.retain(|&source| {
            #[cfg(feature = "artwork")]
            if artwork.is_some_and(|all| all.artist.borrow().wants(source)) {
                return true;
            }
            !self.stills || !self.given.contains_key(source)
        });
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

    /// Transfer ordered focus, reveal and editor requests to the native presenter.
    pub fn take_native_aim(&mut self) -> Vec<(u32, Aimed)> {
        std::mem::take(self.native_aim.get_or_insert_with(Vec::new))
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
