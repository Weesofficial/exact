//! Windows presentation trial (LLP 1197 D1 and D4). One engine per window.
use display::host::ExactApp;
pub use display::paint::{self, Effect, Quad};
#[cfg(feature = "place")]
pub use display::place;
/// What an embedding gives a window that writes or keeps values.
#[cfg(feature = "storage")]
pub use display::{
    local::Local,
    record::Record,
    sends::{Notice, Sends, Service},
    Http,
};
pub use display::{Answer, Calls, Frame, Held};
#[cfg(feature = "player")]
pub use display::{AudioEvent, AudioTrack};
/// An off-thread interpreter for packaged TypeScript functions.
#[cfg(feature = "script")]
pub type Script = display::worker::Worker<false>;
use exact_core_plan::{app_source_names, vocab::NodeType, Admitted, IntoPlan, Links, StyleColumn};
#[cfg(all(windows, feature = "screen-capture"))]
pub use exact_pkg_screen_capture as screen_capture;
use exact_plan::Plan;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use std::{collections::HashMap, time::Duration};

#[cfg(feature = "artwork")]
mod artwork;
#[cfg(all(windows, feature = "file-picker"))]
#[path = "win32/choose.rs"]
mod choose;
#[cfg(all(windows, feature = "clipboard-write"))]
pub mod clipboard;
#[cfg(feature = "artwork")]
pub use artwork::Artwork;
#[cfg(feature = "fields")]
pub mod field;
#[cfg(feature = "forms")]
pub mod forms;
#[cfg(feature = "picture-preview")]
mod picture;
#[cfg(feature = "picture-preview")]
pub use picture::PicturePreview;
#[cfg(feature = "player")]
mod playlist;
#[cfg(feature = "player")]
pub use playlist::PlaylistNames;
#[cfg(all(windows, feature = "titlebar"))]
pub mod titlebar;
#[cfg(windows)]
mod win32;
#[cfg(all(windows, feature = "new-document"))]
pub use choose::choose_file_or_new;
#[cfg(all(windows, feature = "file-picker"))]
pub use choose::{choose, choose_file, sort_file_names};

/// A new document has no path or permission to open the selected file.
#[cfg(feature = "new-document")]
pub enum DocumentChoice {
    Open(std::path::PathBuf),
    New,
    Cancel,
}

#[cfg(feature = "new-document")]
impl From<std::path::PathBuf> for DocumentChoice {
    fn from(path: std::path::PathBuf) -> Self {
        Self::Open(path)
    }
}

#[cfg(all(windows, feature = "place"))]
pub use win32::place as system_place;
#[cfg(all(windows, feature = "shell"))]
pub use win32::shell::{alert, raise, Shell, Window};
#[cfg(windows)]
pub use win32::*;

#[cfg(all(windows, feature = "directwrite"))]
mod labels;
#[cfg(all(windows, feature = "directwrite", feature = "quads"))]
pub use labels::hardware::DeviceText;
#[cfg(all(windows, feature = "directwrite"))]
pub use labels::{Face as LabelFace, Labels, Measurer as LabelMeasurer, Style as LabelStyle};
#[cfg(feature = "button-access")]
pub mod buttons;
#[cfg(feature = "loopback")]
mod loopback;
#[cfg(feature = "local-form")]
pub use loopback::LocalForm;
#[cfg(feature = "loopback")]
pub use loopback::LocalGet;
mod preview;
#[cfg(feature = "semantics")]
pub mod tree;
#[cfg(feature = "fields")]
pub use preview::Preview;
mod reads;
mod sources;
pub use reads::Host;
pub use sources::Sources;
#[cfg(all(test, feature = "web-pictures"))]
mod tests;
mod viewport;
#[cfg(feature = "web-pictures")]
mod web_pictures;
#[path = "win32/wheel.rs"]
mod wheel;
use display::paint::Effects;

type Sample<C> = dyn FnMut(&Host<C>, Duration, &mut HashMap<u32, Effect>) -> Result<Option<Duration>, String>
    + Send
    + std::panic::UnwindSafe;

/// A window samples its animation on the engine thread. The next deadline
/// and displayed commands change together after successful presentation.
pub struct Animation<C: Sources = ()> {
    sample: Option<Box<Sample<C>>>,
    next: Option<Duration>,
    projected: Option<u64>,
    effects: HashMap<u32, Effect>,
    pending: Vec<Quad>,
}

impl<C: Sources> Animation<C> {
    /// Each sample receives the live scene and elapsed window time. Use current
    /// node ids only. Return the next absolute sample time or None to sleep
    /// until the scene changes. Late samples skip directly to the current time.
    pub fn new(
        sample: impl FnMut(&Host<C>, Duration, &mut HashMap<u32, Effect>) -> Result<Option<Duration>, String>
            + Send
            + std::panic::UnwindSafe
            + 'static,
    ) -> Self {
        Self {
            sample: Some(Box::new(sample)),
            next: Some(Duration::ZERO),
            projected: None,
            effects: HashMap::new(),
            pending: Vec::new(),
        }
    }

    /// Use the engine clock and its committed offsets for passive keyed leaves.
    pub fn from_contract(host: &mut Host<C>) -> Option<Self> {
        host.project_positions()?;
        Some(Self {
            sample: None,
            next: Some(Duration::ZERO),
            projected: Some(0),
            effects: HashMap::new(),
            pending: Vec::new(),
        })
    }

    pub fn deadline(&self) -> Option<Duration> {
        self.next
    }

    pub fn dispatch(
        &mut self,
        host: &mut Host<C>,
        input: Input,
        now: Duration,
        spare: &mut Vec<u32>,
        batch: &mut Vec<Quad>,
        mut show: impl FnMut(Frame, Vec<Quad>) -> Result<(Frame, Vec<Quad>), String>,
    ) -> Result<bool, String> {
        dispatch_frame::<false, false, _>(
            host,
            input,
            spare,
            Some(batch),
            Some((self, now)),
            None,
            |frame, q, _, _| show(frame, q),
        )
    }
}

const LINKS: Links = Links {
    data: None,
    fetches: None,
    ..exact_core_link::dynamic(StyleColumn::Neutral)
};

#[cfg(any(
    feature = "range-text",
    all(feature = "text-export", not(feature = "outside")),
    feature = "before-unload"
))]
const fn display_tables() -> exact_core_plan::native_tables::NativeTables {
    let tables = exact_core_plan::native_tables::NativeTables::DYNAMIC;
    #[cfg(feature = "before-unload")]
    let tables = tables.with_before_unload();
    #[cfg(feature = "range-text")]
    let tables = tables.with_range_text();
    tables
}

#[cfg(feature = "player")]
use exact_core_plan::native_tables::NativeTables;

#[cfg(feature = "player")]
const fn media_tables<C: Sources>(tables: NativeTables) -> NativeTables {
    #[cfg(feature = "before-unload")]
    let tables = tables.with_before_unload();
    let tables = tables
        .with_media_time(C::MEDIA_TIME)
        .with_media_seek(C::MEDIA_SEEK)
        .with_media_rate(C::MEDIA_RATE)
        .with_media_volume(C::MEDIA_VOLUME);
    if C::TEXT_EXPORT {
        tables.with_text_export()
    } else {
        tables
    }
}

/// Read the selected regular file once, including a bound on concurrent growth.
#[cfg(any(feature = "script-file", feature = "player"))]
pub fn snapshot(path: &std::path::Path, limit: u64, too_large: &str) -> Result<Vec<u8>, String> {
    bounded_snapshot(path, limit)?.ok_or_else(|| too_large.to_owned())
}

/// Return None only when the regular file exceeds the snapshot budget.
#[cfg(any(feature = "script-file", feature = "player"))]
pub fn bounded_snapshot(path: &std::path::Path, limit: u64) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read;
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    let file = options.open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("Choose a regular file.".into());
    }
    if metadata.len() > limit {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Ok(None);
    }
    Ok(Some(bytes))
}

#[cfg(feature = "player")]
pub struct AudioFile {
    pub mime: &'static str,
    pub bytes: Box<[u8]>,
}

/// A window can play only these snapshots, addressed by opaque source IDs.
#[cfg(feature = "player")]
pub type AudioFiles = Arc<HashMap<String, AudioFile>>;

#[cfg(all(windows, feature = "player"))]
#[path = "win32/stream.rs"]
mod stream;
#[cfg(all(windows, feature = "player"))]
pub use stream::LocalTrack;

/// A window grants either immutable snapshots or selected local handles.
#[cfg(feature = "player")]
#[derive(Clone)]
pub enum MediaFiles {
    Snapshots(AudioFiles),
    #[cfg(windows)]
    Selected(Arc<HashMap<String, LocalTrack>>),
}

#[cfg(any(feature = "loopback", feature = "global-shortcuts"))]
fn require_grant(manifest: &serde_json::Value, grant: &str) -> Result<(), String> {
    let grants = manifest["grants"].as_array();
    if !grants.is_some_and(|grants| grants.iter().any(|g| g == grant)) {
        return Err(format!("add {grant} to app.json"));
    }
    Ok(())
}

/// Only checked plans can reach CreateWindowExW.
pub struct Program {
    app: Arc<ExactApp>,
    needs_wake: bool,
    admitted: Admitted<true, { u32::MAX }>,
    #[cfg(all(windows, feature = "before-unload"))]
    guarded: bool,
    #[cfg(feature = "local-stream")]
    stream: Option<display::PostStream>,
    #[cfg(windows)]
    caption: bool,
    next: AtomicU64,
    url: String,
    #[cfg(all(windows, feature = "directwrite"))]
    directwrite: bool,
}

impl Program {
    #[cfg(any(windows, all(test, feature = "web-pictures")))]
    fn notifier<T: Clone>(&self, tx: &T, platform_events: bool) -> Option<Arc<T>> {
        (platform_events || self.needs_wake).then(|| Arc::new(tx.clone()))
    }

    pub fn decode(bytes: &[u8], url: &str) -> Result<Self, String> {
        Self::admit(preview::decode(bytes)?, url)
    }

    /// Compare native paragraph layout with the default bitmap preview.
    #[cfg(all(windows, feature = "directwrite"))]
    pub fn with_directwrite(mut self) -> Self {
        self.directwrite = true;
        self
    }

    pub fn app(&self) -> &ExactApp {
        &self.app
    }

    pub fn admit(plan: Plan, url: &str) -> Result<Self, String> {
        Self::checked(plan, url, &())
    }

    /// Check a plan against the provider its window will use.
    #[cfg(feature = "shell")]
    pub fn admit_with<C: Sources>(plan: Plan, url: &str, calls: &C) -> Result<Self, String> {
        Self::checked(plan, url, calls)
    }

    fn checked<C: Sources>(plan: Plan, url: &str, _calls: &C) -> Result<Self, String> {
        #[cfg(feature = "paired-arrows")]
        wheel::check_arrows::<C>(&plan)?;
        let pictures = reads::pictures(&plan, _calls);
        #[cfg(feature = "artwork")]
        if let Some(artwork) = _calls.artwork() {
            artwork.covers(&plan)?;
        }
        let offline = reads::offline(&plan, _calls);
        #[cfg(feature = "post-attention")]
        if C::POST_ATTENTION.is_some() && (offline || _calls.local_post().is_none()) {
            return Err("post attention requires a packaged POST".into());
        }
        if !offline {
            match reads::local(_calls) {
                #[cfg(feature = "loopback")]
                Some(local) => local.admit(&plan, _calls.local_post())?,
                #[cfg(feature = "storage")]
                _ if _calls.answers_http(&plan) => (),
                _ => reads::admit(&plan)?,
            }
        }
        let needs_wake = C::DATA || !C::NAMES.is_empty() || !offline;
        let mut links = LINKS;
        if needs_wake {
            #[cfg(feature = "artwork")]
            let window = exact_core_link::dynamic_desktop(StyleColumn::Neutral);
            #[cfg(not(feature = "artwork"))]
            let window = match pictures {
                true => exact_core_link::dynamic_images(StyleColumn::Neutral),
                false => exact_core_link::dynamic(StyleColumn::Neutral),
            };
            links = exact_core_link::split_readers(window, false);
        } else if plan.mutations.is_empty()
            && matches!(&*plan.sources, [s] if plan.split_source(s.name)
                && plan.resources.iter().all(|r| r.source == s.name))
        {
            links.data = Some(&const { exact_core_plan::READS.with_split_reads() });
        }
        #[cfg(any(feature = "copy-text", feature = "global-shortcuts"))]
        let output_manifest = _calls.output_manifest();
        #[cfg(feature = "global-shortcuts")]
        buttons::check_shortcut::<C>(&plan, output_manifest)?;
        #[cfg(feature = "copy-text")]
        let writer = match output_manifest {
            Some(json) if exact_core_plan::clipboard_writer_required(&plan) => {
                let manifest = serde_json::from_str(json).map_err(|e| format!("app.json: {e}"))?;
                exact_core_link::clipboard_writer(&plan, &manifest)?
            }
            _ => false,
        };
        #[cfg(not(feature = "copy-text"))]
        let writer = false;
        let links = links.with_clipboard_writer(writer);
        #[cfg(feature = "before-unload")]
        let guarded = {
            let event = exact_plan::EventKind::Beforeunload;
            let mut listeners = exact_core_plan::native_tables::listeners(&plan, event);
            if let Some((_, node)) = listeners.next() {
                if node.parent.is_some()
                    || node.arm.is_some()
                    || node.node_type != NodeType::View as u8
                    || listeners.next().is_some()
                    || plan.handlers.iter().filter(|h| h.event == event).count() != 1
                {
                    return Err(
                        "Windows needs one beforeunload listener on a permanent root view".into(),
                    );
                }
                true
            } else {
                false
            }
        };
        #[cfg(all(not(feature = "before-unload"), feature = "range-text"))]
        let guarded = false;
        #[cfg(feature = "range-text")]
        let range =
            C::INPUTS != 0 && exact_core_plan::any_command(&plan, |name, _| name == "setRangeText");
        #[cfg(all(not(feature = "range-text"), feature = "before-unload"))]
        let range = false;
        #[cfg(any(feature = "range-text", feature = "before-unload"))]
        let links = if guarded || range {
            Links {
                native: Some(&const { display_tables() }),
                ..links
            }
        } else {
            links
        };
        #[cfg(feature = "player")]
        let mut audio = _calls.media().is_some();
        #[cfg(feature = "player")]
        let mut video = C::VIDEO && audio && !pictures;
        #[cfg(feature = "text-export")]
        let links = if C::TEXT_EXPORT
            && exact_core_plan::any_command(&plan, |name, n| name == "saveFile" && n == 4)
        {
            let manifest: serde_json::Value = serde_json::from_str(output_manifest.unwrap_or("{}"))
                .map_err(|e| format!("app.json: {e}"))?;
            if !manifest["grants"]
                .as_array()
                .is_some_and(|grants| grants.iter().any(|g| g == "fs.write doc:/"))
            {
                return Err(
                    "saveFile with text requires the fs.write doc:/ grant in app.json".into(),
                );
            }
            #[cfg(not(feature = "outside"))]
            let links = Links {
                native: Some(&const { display_tables().with_text_export() }),
                ..links
            };
            links
        } else {
            links
        };
        #[cfg(feature = "player")]
        let links = if audio {
            Links {
                native: Some(if video {
                    &const { media_tables::<C>(NativeTables::DESKTOP_VIDEO) }
                } else {
                    &const { media_tables::<C>(NativeTables::DESKTOP_AUDIO) }
                }),
                ..links
            }
        } else {
            links
        };
        // The checks below read a sound plan, and name an unsupported construct for Windows.
        let plan = plan.into_plan();
        let admitted = Host::<C>::admit(plan.clone(), links);
        if admitted.is_err() {
            links.admit(&plan)?;
        }
        #[cfg(feature = "fields")]
        if C::INPUTS != 0 {
            field::admit::inputs(&plan, C::INPUTS, C::FIND_KEYS)?;
        }
        let mut caption = false;
        for node in plan.nodes.iter() {
            use NodeType::*;
            match NodeType::from_wire(node.node_type) {
                #[cfg(feature = "follow-end")]
                Some(ScrollView) => {
                    exact_core_plan::lists::plain_follow_end(&plan, &node)?;
                }
                #[cfg(not(feature = "follow-end"))]
                Some(ScrollView) => (),
                #[cfg(not(feature = "slider"))]
                Some(Control) if exact_core_plan::range_input(&plan, &node) => {
                    return Err("Enable the slider feature for input type=range on Windows".into());
                }
                Some(View | Text | List | Pressable | Control) => (),
                Some(Image) if pictures => (),
                #[cfg(feature = "artwork")]
                Some(kind) if pictures && (kind == Svg || kind.is_svg_element()) => (),
                Some(Image) => return Err(reads::no_pictures(&plan)),
                Some(Head) => {
                    if caption || !exact_core_plan::permanent_title(&plan, &node) {
                        return Err(
                            "put one permanent head with only a title under the root view".into(),
                        );
                    }
                    caption = true;
                }
                #[cfg(feature = "player")]
                Some(Video) if audio && exact_core_plan::native_tables::is_audio(&plan, &node) => {
                    audio = false;
                }
                #[cfg(feature = "player")]
                Some(Video) if video && !exact_core_plan::native_tables::is_audio(&plan, &node) => {
                    video = false;
                }
                #[cfg(feature = "fields")]
                Some(TextInput) if C::INPUTS != 0 => (),
                #[cfg(feature = "forms")]
                Some(TextInput) if C::FORMS => (),
                Some(TextInput) => return Err(
                    "This display has no text field. Build exact-windows with --features fields."
                        .into(),
                ),
                Some(kind) => return Err(format!("Windows preview cannot display {kind:?}")),
                None => return Err("unknown node type".into()),
            }
        }
        if let Some(name) = app_source_names(&plan).find(|name| !_calls.answers(name)) {
            return Err(format!("Missing Windows application function `{name}`"));
        }
        if exact_core_plan::native_tables::plan_uses_transfers(&plan) {
            #[cfg(feature = "text-drag")]
            viewport::admit_drag::<C>(&plan, writer)?;
            #[cfg(not(feature = "text-drag"))]
            return Err("Windows preview does not support Contract drag and drop".into());
        }
        if !plan.modules.is_empty() {
            return Err("Windows preview cannot load native modules".into());
        }
        let mut command = None;
        exact_core_plan::any_command(&plan, |name, arity| match (name, arity) {
            ("focus", 1) | ("preventDefault", 0) | ("scrollIntoView", 4) => false,
            #[cfg(feature = "before-unload")]
            ("close", 0) => false,
            #[cfg(feature = "shell")]
            ("showModal" | "close", 1) => false,
            ("scrollIntoView", 7) if cfg!(feature = "list-seek") => false,
            #[cfg(feature = "range-text")]
            ("setRangeText", 2 | 4 | 5) if C::INPUTS != 0 => false,
            ("copyText", 1) if writer => false,
            #[cfg(feature = "outside")]
            ("openURL" | "setScheme", 1) | ("blur", 0) if C::OUTSIDE => false,
            #[cfg(feature = "player")]
            ("fastSeek", 2) if C::MEDIA_SEEK && C::MEDIA_TIME => false,
            #[cfg(feature = "text-export")]
            ("saveFile", 4) if C::TEXT_EXPORT => false,
            _ => {
                command = Some(name.to_owned());
                true
            }
        });
        if let Some(command) = command {
            return Err(format!(
                "Windows preview cannot execute the host command {command}"
            ));
        }
        if plan.bindings.iter().any(|binding| {
            binding.kind == exact_plan::BindingKind::Prop
                && binding.id == exact_core_plan::vocab::PropId::Target as u16
        }) {
            return Err("Windows preview does not support link targets".into());
        }
        let admitted = admitted?;
        let app = ExactApp::new(plan);
        #[cfg(feature = "local-stream")]
        let stream = match _calls.local_get() {
            Some(local) => display::PostStream::from_manifest(app.plan(), &local.manifest)?,
            None => None,
        };
        Ok(Self {
            app,
            needs_wake,
            admitted,
            #[cfg(all(windows, feature = "before-unload"))]
            guarded,
            #[cfg(feature = "local-stream")]
            stream,
            #[cfg(windows)]
            caption,
            next: AtomicU64::new(1),
            url: url.into(),
            #[cfg(all(windows, feature = "directwrite"))]
            directwrite: false,
        })
    }
}

/// Client coordinates are physical pixels. Wheel travel is in layout pixels.
#[derive(Clone, Copy)]
pub enum Input {
    Size(u32, u32),
    /// A physical extent and DPI for a window with a persistent viewport.
    Resize((u32, u32), u32),
    Down(i32, i32),
    #[cfg(feature = "slider")]
    Drag(i32),
    /// The pointer moved over the window, or during a press beyond it.
    #[cfg(feature = "shell")]
    Move(i32, i32),
    #[cfg(feature = "shell")]
    Leave,
    /// Sideways travel in layout pixels, right when positive.
    #[cfg(feature = "shell")]
    Pan(i32, i32, f32),
    Up(i32, i32),
    /// Primary release with the modifiers from the window message.
    MouseUp(i32, i32, Held),
    /// Secondary press at a client point, or on the focused control.
    Context(Option<(i32, i32)>),
    Cancel,
    Wheel(i32, i32, f32),
    Stroke(&'static str, Held, bool),
    #[cfg(feature = "fields")]
    FieldFocus(bool),
    #[cfg(feature = "fields")]
    FieldTab(bool),
    Expose,
    Tick,
    Close,
}

/// A window gives messages the identity of the targets visible at receipt.
#[derive(Clone, Default)]
pub struct Targets {
    #[cfg(feature = "semantics")]
    tree: tree::Slot,
    #[cfg(feature = "button-access")]
    buttons: buttons::Slot,
    #[cfg(feature = "picker-result")]
    picker: Option<&'static (char, &'static str)>,
    #[cfg(all(windows, feature = "post-attention"))]
    attention: Option<Arc<std::sync::Mutex<win32::attention::Attention>>>,
    #[cfg(all(windows, feature = "player"))]
    playback: Option<Arc<std::sync::Mutex<win32::playback::Status>>>,
    #[cfg(all(windows, feature = "system-theme"))]
    dark: Arc<std::sync::atomic::AtomicBool>,
    #[cfg(all(windows, feature = "appearance"))]
    look: Arc<win32::appearance::Look>,
    #[cfg(windows)]
    caption: Option<Arc<std::sync::Mutex<Option<Vec<u16>>>>>,
    #[cfg(all(windows, feature = "fields"))]
    field: Arc<std::sync::Mutex<win32::entry::Pending>>,
    #[cfg(all(windows, feature = "forms"))]
    forms: Arc<std::sync::Mutex<win32::forms::Pending>>,
    version: Arc<AtomicU64>,
    #[cfg(all(windows, feature = "shell"))]
    cursor: Arc<std::sync::atomic::AtomicU8>,
    #[cfg(all(windows, feature = "copy-text"))]
    copies: Arc<std::sync::Mutex<win32::copies::Pending>>,
    #[cfg(all(windows, feature = "controls"))]
    options: Arc<std::sync::Mutex<win32::options::Pending>>,
    #[cfg(all(windows, feature = "shortcut-menu"))]
    popup: Arc<std::sync::Mutex<win32::shortcut::Pending>>,
}

pub struct Message {
    #[cfg(feature = "semantics")]
    element: Option<tree::Request>,
    #[cfg(all(windows, feature = "text-drag"))]
    lift: Option<Arc<win32::lift::Ticket>>,
    #[cfg(feature = "button-access")]
    button: Option<buttons::Request>,
    input: Input,
    #[cfg(all(windows, feature = "slider"))]
    drag: Option<win32::Drag>,
    #[cfg(all(windows, feature = "shell"))]
    moved: Option<win32::shell::Moved>,
    #[cfg(all(windows, feature = "post-attention"))]
    minimized_at: u64,
    #[cfg(all(windows, feature = "player"))]
    navigation: Option<std::sync::Weak<()>>,
    #[cfg(feature = "fields")]
    field: Option<field::Event>,
    #[cfg(all(windows, feature = "copy-text"))]
    press: Option<u64>,
    #[cfg(all(windows, feature = "text-export"))]
    save: Option<Box<win32::save::Job>>,
    #[cfg(all(windows, feature = "shortcut-menu"))]
    choice: Option<(Arc<display::host::shortcut::Shortcut>, usize)>,
    window: Targets,
    version: u64,
}

#[cfg(feature = "picker-result")]
mod picker;

struct Viewport {
    #[cfg(feature = "fields")]
    entries: [Option<field::Entry>; field::LIMIT],
    #[cfg(feature = "forms")]
    forms: forms::Forms,
    targets: Targets,
    text: TextLayer,
    wheel_since: u64,
    /// The first version whose controls are where they are now.
    #[cfg(feature = "shell")]
    placed_since: u64,
    #[cfg(feature = "shell")]
    generations: Vec<u32>,
    sampled: bool,
    pending: Vec<Quad>,
    revision: u64,
    pixels: (u32, u32),
    shown: (u32, u32),
    #[cfg(all(windows, feature = "directwrite"))]
    labels: Option<labels::Labels>,
}

#[derive(Default, Clone)]
pub struct TextLayer {
    #[cfg(all(windows, feature = "directwrite"))]
    labels: Option<Arc<[labels::Ink]>>,
}

impl TextLayer {
    pub fn len(&self) -> usize {
        #[cfg(all(windows, feature = "directwrite"))]
        if let Some(labels) = &self.labels {
            return labels.len();
        }
        0
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub struct Display<C: Sources = ()> {
    pub host: Host<C>,
    view: Viewport,
    spare: Vec<u32>,
    batch: Vec<Quad>,
}

fn layout((w, h): (u32, u32), dpi: u32) -> Result<(u32, u32), String> {
    if dpi == 0 || w == 0 || h == 0 {
        return Err("cannot lay out a window without a client area and DPI".into());
    }
    let logical = |n: u32| ((n as u64 * 96 + dpi as u64 / 2) / dpi as u64).max(1) as u32;
    Ok((logical(w), logical(h)))
}

impl Display {
    pub fn boot(plan: Plan, pixels: (u32, u32), dpi: u32) -> Result<Self, String> {
        Self::open(&Program::admit(plan, "/")?, pixels, dpi, || {})
    }

    pub fn open(
        program: &Program,
        pixels: (u32, u32),
        dpi: u32,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        Self::start(program, (), pixels, dpi, Targets::default(), wake)
    }
}

impl<C: Sources> Display<C> {
    /// Bind a trusted plan to one window's provider. Loose plans never use this path.
    pub fn with_calls(
        plan: Plan,
        calls: C,
        pixels: (u32, u32),
        dpi: u32,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let program = Program::checked(plan, "/", &calls)?;
        let targets = Targets {
            #[cfg(feature = "picker-result")]
            picker: C::PICKER_SHORTCUT,
            ..Default::default()
        };
        Self::start(&program, calls, pixels, dpi, targets, wake)
    }

    fn start(
        program: &Program,
        calls: C,
        pixels: (u32, u32),
        dpi: u32,
        targets: Targets,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let size = layout(pixels, dpi)?;
        let id = program.next.fetch_add(1, Ordering::Relaxed);
        #[cfg(all(windows, feature = "directwrite"))]
        let labels = program
            .directwrite
            .then(labels::Labels::new)
            .transpose()
            .map_err(|e| e.to_string())?;
        #[cfg(all(windows, feature = "directwrite"))]
        let platform = match &labels {
            Some(labels) => labels.platform(),
            None => display::font::platform(program.app.plan())?,
        };
        #[cfg(not(all(windows, feature = "directwrite")))]
        let platform = display::font::platform(program.app.plan())?;
        let host = if !program.needs_wake {
            Host::boot_window_measured(
                (&program.app, &program.admitted),
                (id, &program.url),
                (calls, Default::default()),
                size,
                wake,
                platform,
            )?
        } else {
            let wake = Arc::new(wake);
            let notify = Arc::downgrade(&wake);
            #[cfg(feature = "picture-preview")]
            let pictures = reads::provider(program.app.plan(), &calls, notify.clone())?;
            #[cfg(feature = "loopback")]
            let local = calls.local_get().is_some();
            let http = reads::open(program.app.plan(), &calls, notify.clone())?;
            let mut host = Host::boot_window_measured(
                (&program.app, &program.admitted),
                (id, &program.url),
                (calls, http),
                size,
                move || wake(),
                platform,
            )?;
            #[cfg(feature = "picture-preview")]
            if let Some(install) = pictures {
                install(&mut host)?;
            }
            #[cfg(feature = "loopback")]
            if local {
                host.loopback_with(program.app.plan())?;
                #[cfg(feature = "post-attention")]
                if let Some((gate, success)) = C::POST_ATTENTION {
                    host.post_attention(gate, success)?;
                }
                #[cfg(feature = "local-stream")]
                if let Some(stream) = &program.stream {
                    host.stream_with(stream.clone(), |_thread| {
                        // Socket shutdown can leave a synchronous receive waiting for the peer.
                        #[cfg(windows)]
                        {
                            use std::os::windows::io::AsRawHandle;
                            // SAFETY: the dedicated reader owns this thread until its handle drops.
                            unsafe {
                                windows_sys::Win32::System::IO::CancelSynchronousIo(
                                    _thread.as_raw_handle(),
                                );
                            }
                        }
                    })?;
                }
            }
            host.wake_with(Box::new(move || {
                if let Some(wake) = notify.upgrade() {
                    wake();
                }
            }));
            // An answer can arrive between boot and installing the mailbox wake.
            host.settle()?;
            host
        };
        #[cfg(any(feature = "fields", feature = "follow-end"))]
        let mut host = host;
        #[cfg(feature = "follow-end")]
        host.scroll_scale(dpi as f32 / 96.);
        Ok(Self {
            view: Viewport {
                #[cfg(feature = "fields")]
                entries: field::mount(&mut host)?,
                #[cfg(feature = "forms")]
                forms: Default::default(),
                targets,
                text: TextLayer::default(),
                wheel_since: 1,
                #[cfg(feature = "shell")]
                placed_since: 1,
                #[cfg(feature = "shell")]
                generations: Vec::new(),
                sampled: false,
                pending: Vec::new(),
                revision: 0,
                pixels,
                shown: pixels,
                #[cfg(all(windows, feature = "directwrite"))]
                labels,
            },
            host,
            spare: Vec::new(),
            batch: Vec::new(),
        })
    }

    /// The editor that the shown frame needs, and the fields that keep a draft.
    #[cfg(feature = "forms")]
    pub fn forms(&self) -> forms::Shown {
        self.view.forms.publish(&self.host, self.view.shown)
    }

    pub fn targets(&self) -> Targets {
        self.view.targets.clone()
    }

    fn receive(&mut self, message: Message) -> Result<Option<Input>, String> {
        let input = self.view.accept(&message);
        #[cfg(feature = "button-access")]
        if let (Some(_), Some(request)) = (input, message.button) {
            request.deliver(&mut self.host)?;
        }
        #[cfg(feature = "semantics")]
        if let (Some(_), Some(request)) = (input, message.element) {
            self.view.act(&mut self.host, request)?;
        }
        #[cfg(feature = "forms")]
        if C::FORMS {
            let event = message.field.filter(|_| input.is_some());
            let key = event.map(|e| self.view.forms.deliver(&mut self.host, e));
            return Ok(key.transpose()?.flatten().or(input));
        }
        #[cfg(feature = "fields")]
        if let (Some(_), Some(event)) = (input, message.field) {
            self.deliver_field(event, message.version)?;
        }
        Ok(input)
    }

    pub fn deliver(
        &mut self,
        message: Message,
        show: impl FnMut(Frame, (u32, u32)) -> Result<Frame, String>,
    ) -> Result<bool, String> {
        let Some(input) = self.receive(message)? else {
            return Ok(true);
        };
        self.dispatch(input, show)
    }

    pub fn dispatch(
        &mut self,
        input: Input,
        mut show: impl FnMut(Frame, (u32, u32)) -> Result<Frame, String>,
    ) -> Result<bool, String> {
        dispatch_frame::<false, false, _>(
            &mut self.host,
            input,
            &mut self.spare,
            None,
            None,
            Some(&mut self.view),
            |frame, batch, pixels, _| show(frame, pixels).map(|frame| (frame, batch)),
        )
    }

    #[cfg(windows)]
    pub fn composed_text(
        &mut self,
        message: Message,
        animation: Option<(&mut Animation<C>, Duration)>,
        show: impl FnMut(Frame, Vec<Quad>, (u32, u32), TextLayer) -> Result<(Frame, Vec<Quad>), String>,
    ) -> Result<bool, String> {
        let Some(input) = self.receive(message)? else {
            return Ok(true);
        };
        dispatch_frame::<true, true, _>(
            &mut self.host,
            input,
            &mut self.spare,
            Some(&mut self.batch),
            animation,
            Some(&mut self.view),
            show,
        )
    }

    /// Retain the hardware commands and the hit map for the same displayed frame.
    pub fn composed(
        &mut self,
        message: Message,
        animation: Option<(&mut Animation<C>, Duration)>,
        mut show: impl FnMut(Frame, Vec<Quad>, (u32, u32)) -> Result<(Frame, Vec<Quad>), String>,
    ) -> Result<bool, String> {
        let Some(input) = self.receive(message)? else {
            return Ok(true);
        };
        dispatch_frame::<true, false, _>(
            &mut self.host,
            input,
            &mut self.spare,
            Some(&mut self.batch),
            animation,
            Some(&mut self.view),
            |frame, batch, pixels, _| show(frame, batch, pixels),
        )
    }
}

pub fn dispatch(
    host: &mut Host,
    input: Input,
    show: impl FnMut(Frame) -> Result<Frame, String>,
) -> Result<bool, String> {
    dispatch_reusing(host, input, &mut Vec::new(), show)
}

/// Reuse at most one retired allocation per engine, up to eight MiB.
pub fn dispatch_reusing(
    host: &mut Host,
    input: Input,
    spare: &mut Vec<u32>,
    mut show: impl FnMut(Frame) -> Result<Frame, String>,
) -> Result<bool, String> {
    dispatch_layers(host, input, spare, None, |frame, quads| {
        show(frame).map(|frame| (frame, quads))
    })
}

/// Retain the commands belonging to the displayed frame across expose events.
pub fn dispatch_layers(
    host: &mut Host,
    input: Input,
    spare: &mut Vec<u32>,
    batch: Option<&mut Vec<Quad>>,
    mut show: impl FnMut(Frame, Vec<Quad>) -> Result<(Frame, Vec<Quad>), String>,
) -> Result<bool, String> {
    dispatch_frame::<false, false, _>(host, input, spare, batch, None, None, |frame, q, _, _| {
        show(frame, q)
    })
}

/// A hardware presenter clears its target before drawing a nonempty batch.
/// Only frames with no commands carry a pixel buffer.
pub fn dispatch_composed(
    host: &mut Host,
    input: Input,
    spare: &mut Vec<u32>,
    batch: &mut Vec<Quad>,
    animation: Option<(&mut Animation, Duration)>,
    mut show: impl FnMut(Frame, Vec<Quad>) -> Result<(Frame, Vec<Quad>), String>,
) -> Result<bool, String> {
    dispatch_frame::<true, false, _>(
        host,
        input,
        spare,
        Some(batch),
        animation,
        None,
        |frame, q, _, _| show(frame, q),
    )
}

fn position<C: Sources>(host: &Host<C>, view: Option<&Viewport>, x: i32, y: i32) -> (f32, f32) {
    let Some(view) = view else {
        return (x as f32, y as f32);
    };
    #[cfg(all(windows, feature = "directwrite"))]
    if let Some(labels) = &view.labels {
        return labels.shown.logical(x, y);
    }
    // Invert the displayed stretch, including rounding at fractional DPI.
    let (width, height) = host
        .presented()
        .map_or(host.size(), |p| (p.frame.width, p.frame.height));
    (
        x as f32 * width as f32 / view.shown.0 as f32,
        y as f32 * height as f32 / view.shown.1 as f32,
    )
}

fn dispatch_frame<const HARDWARE: bool, const COLLECT: bool, C: Sources>(
    host: &mut Host<C>,
    input: Input,
    spare: &mut Vec<u32>,
    mut batch: Option<&mut Vec<Quad>>,
    mut animation: Option<(&mut Animation<C>, Duration)>,
    mut view: Option<&mut Viewport>,
    mut show: impl FnMut(Frame, Vec<Quad>, (u32, u32), TextLayer) -> Result<(Frame, Vec<Quad>), String>,
) -> Result<bool, String> {
    if (C::DATA || !C::NAMES.is_empty() || cfg!(any(feature = "loopback", feature = "reads")))
        && !matches!(input, Input::Close)
    {
        host.settle()?;
    }
    let revision = animation
        .as_ref()
        .and_then(|(a, _)| a.projected)
        .and_then(|_| host.presentation_offsets().map(|p| p.0));
    if let Some((a, _)) = animation.as_mut() {
        if a.projected != revision {
            a.next = Some(Duration::ZERO);
        }
    }
    let expose = matches!(input, Input::Expose);
    #[cfg(feature = "slider")]
    if matches!(input, Input::Size(..) | Input::Resize(..)) {
        host.pointer_leave();
    }
    match input {
        Input::Size(w, h) | Input::Resize((w, h), _) if w == 0 || h == 0 => (),
        Input::Size(w, h) | Input::Resize((w, h), _) => {
            let pixels = (w, h);
            let size = if let Input::Resize(_, dpi) = input {
                layout(pixels, dpi)?
            } else {
                pixels
            };
            if view.is_none() && size != pixels {
                return Err("scaled input needs a window viewport".into());
            }
            #[cfg(feature = "follow-end")]
            host.scroll_scale(pixels.1 as f32 / size.1 as f32);
            if size != host.size() {
                host.resize(size)?;
            }
            if let Some(v) = view.as_mut() {
                v.pixels = pixels;
            }
        }
        Input::Down(px, py) => {
            let (x, y) = position(host, view.as_deref(), px, py);
            host.pointer_down(x, y)?;
        }
        #[cfg(feature = "slider")]
        Input::Drag(px) => host.drag_slider(position(host, view.as_deref(), px, 0).0),
        #[cfg(feature = "shell")]
        Input::Move(px, py) => {
            let (x, y) = position(host, view.as_deref(), px, py);
            host.pointer_move(x, y)?;
        }
        #[cfg(feature = "shell")]
        Input::Leave => host.pointer_exit()?,
        #[cfg(feature = "shell")]
        Input::Pan(px, py, dx) => {
            let (x, y) = position(host, view.as_deref(), px, py);
            host.wheel_turn(x, y, display::bars::Axis::Across, dx)?;
        }
        Input::Up(px, py) => {
            let (x, y) = position(host, view.as_deref(), px, py);
            host.pointer_up(x, y)?;
        }
        Input::MouseUp(px, py, held) => {
            let (x, y) = position(host, view.as_deref(), px, py);
            host.pointer_up_with(x, y, held)?;
        }
        Input::Context(at) => {
            let at = at.map(|(x, y)| position(host, view.as_deref(), x, y));
            host.context_menu(at)?;
        }
        Input::Cancel => host.pointer_leave(),
        Input::Wheel(px, py, dy) => {
            let (x, y) = position(host, view.as_deref(), px, py);
            host.wheel(x, y, dy)?;
        }
        #[cfg(feature = "fields")]
        input @ (Input::FieldFocus(_) | Input::FieldTab(_)) => {
            if let Some(field) = view.as_ref().and_then(|v| v.entries[0].as_ref()) {
                field.route(host, input)?;
            }
        }
        // A focused field receives text from its native store, including
        // space and backspace. Let Tab move through the shared focus order.
        #[cfg(feature = "fields")]
        Input::Stroke(key, _, _)
            if key != "Tab"
                && C::INPUTS != 0
                && view.as_ref().is_some_and(|v| {
                    v.entries.iter().flatten().any(|entry| entry.focused(host))
                }) => {}
        Input::Stroke(key, held, repeat) => {
            if host.stroke(key, held, repeat)? != display::After::Stay {
                return Ok(false);
            }
        }
        #[cfg(feature = "before-unload")]
        Input::Close if !host.request_close()? => (),
        Input::Close => return Ok(false),
        Input::Expose | Input::Tick => (),
    }
    #[cfg(feature = "before-unload")]
    if host.take_close() {
        return Ok(false);
    }
    let mut due = animation
        .as_ref()
        .is_some_and(|(a, now)| a.next.is_some_and(|t| t <= *now));
    #[cfg(feature = "semantics")]
    if let Some(v) = &view {
        v.follow_readers(host);
    }
    let dest = view.as_ref().map_or(host.size(), |v| v.pixels);
    let resized = view.as_ref().is_some_and(|v| v.shown != dest);
    #[cfg(all(windows, feature = "directwrite"))]
    let native = view.as_ref().is_some_and(|v| v.labels.is_some());
    #[cfg(not(all(windows, feature = "directwrite")))]
    let native = false;
    due |= native && resized;
    due |= !COLLECT && view.as_ref().is_some_and(|v| !v.text.is_empty());
    if (expose || resized) && !host.stale() && !due {
        if let Some(previous) = host.presented() {
            show(
                previous.frame.clone(),
                batch.as_deref().cloned().unwrap_or_default(),
                dest,
                view.as_ref().map(|v| v.text.clone()).unwrap_or_default(),
            )?;
            if let Some(v) = view.as_mut() {
                v.publish(false, false, false);
                #[cfg(feature = "button-access")]
                v.publish_buttons(host, &previous.controls);
                #[cfg(feature = "semantics")]
                v.publish_tree(host, &previous.places);
            }
        }
    }
    // Acknowledging a frame can release a queued revision. Show that one
    // before sleeping for the next input, too.
    #[cfg(feature = "shell")]
    let mut still = false;
    #[cfg(not(feature = "shell"))]
    let still = true;
    loop {
        #[cfg(feature = "forms")]
        if C::FORMS {
            if let Some(v) = view.as_deref_mut() {
                v.forms.follow(host)?;
            }
        }
        #[cfg(feature = "shell")]
        if !host.stale() && !due && !still {
            // Content can move under a pointer that does not. Look once for
            // each input, so a hover that moves it away cannot repeat.
            still = true;
            host.settle_hover()?;
            continue;
        }
        if !host.stale() && !due {
            debug_assert!(still);
            break;
        }
        due = false;
        const LIMIT: usize = 2 * 1024 * 1024;
        let (width, height) = if native { dest } else { host.size() };
        let count = width as usize * height as usize;
        let limit = LIMIT.min(count.saturating_mul(2));
        let mut pixels = std::mem::take(spare);
        if pixels.capacity() > limit {
            pixels = Vec::new();
        } else if pixels.capacity() != 0 && pixels.capacity() < count && count <= LIMIT {
            pixels = Vec::with_capacity(count.next_power_of_two());
        }
        // Keep the displayed commands available until the presenter accepts
        // their replacement, even when a resize switches to a CPU upload.
        let mut commands = if let Some((a, _)) = animation.as_mut() {
            std::mem::take(&mut a.pending)
        } else if let Some(v) = view.as_mut() {
            std::mem::take(&mut v.pending)
        } else {
            Vec::new()
        };
        let mut next = None;
        let effects = if let Some((a, now)) = animation.as_mut() {
            a.effects.clear();
            let effects = if let Some(sample) = &mut a.sample {
                next = sample(host, *now, &mut a.effects)?;
                if next.is_some_and(|t| t <= *now) {
                    return Err("request an animation deadline after the sample time".into());
                }
                Effects::Indexed(&a.effects)
            } else {
                let (_, rows) = host.presentation_offsets().unwrap_or_default();
                Effects::rows(rows, &mut a.effects)
            };
            Some(effects)
        } else {
            None
        };
        let (mut painted, text) = match (effects, view.as_deref_mut()) {
            #[cfg(all(windows, feature = "directwrite"))]
            (
                effects,
                Some(Viewport {
                    labels: Some(labels),
                    ..
                }),
            ) => {
                commands.clear();
                labels.begin(display::frame::Grid::new(host.size(), dest));
                let painted = host.stage_native_layers::<HARDWARE>(
                    pixels,
                    labels,
                    COLLECT.then_some(&mut commands),
                    |id| effects.as_ref().map_or_else(Effect::default, |e| e.get(id)),
                );
                let pending = std::mem::take(&mut labels.pending);
                labels.check()?;
                (
                    painted,
                    TextLayer {
                        labels: (!pending.is_empty()).then(|| pending.into()),
                    },
                )
            }
            (Some(effects), _) => (
                host.stage_layers::<HARDWARE>(pixels, &mut commands, |id| effects.get(id)),
                TextLayer::default(),
            ),
            (None, _) => (
                host.stage_static_layers::<HARDWARE>(
                    pixels,
                    batch.is_some().then_some(&mut commands),
                ),
                TextLayer::default(),
            ),
        };
        #[cfg(feature = "fields")]
        if let Some(v) = view.as_deref_mut() {
            field::follow(v, host, &painted.controls)?;
        }
        #[cfg(feature = "fields")]
        let mounted = |node| {
            view.as_ref().is_some_and(|v| {
                v.entries
                    .iter()
                    .flatten()
                    .any(|entry| entry.matches(host, node))
            })
        };
        #[cfg(feature = "paired-fields")]
        if C::INPUTS == 2 {
            let mut areas = painted
                .controls
                .iter()
                .filter(|control| mounted(control.node))
                .map(|control| control.rect.intersect(control.clip));
            if let (Some(first), Some(second)) = (areas.next(), areas.next()) {
                if !first.intersect(second).is_empty() {
                    return Err("place native inputs in separate rectangles".into());
                }
            }
        }
        if !painted.has_only_readonly_rows()
            && painted.controls.iter().any(|control| {
                #[cfg(feature = "fields")]
                if mounted(control.node) || field::hidden(host.snapshot(), control.node) {
                    return false;
                }
                #[cfg(feature = "forms")]
                if C::FORMS {
                    return false;
                }
                host.snapshot()
                    .item(control.node)
                    .is_some_and(|item| item.node.flags & exact_scene::flag::EDITABLE != 0)
            })
        {
            return Err(
                "this Windows trial has no text services yet; use a page without fields".into(),
            );
        }
        let (frame, quads) = show(painted.frame, commands, dest, text.clone())?;
        if let Some(v) = view.as_mut() {
            let revision = host.snapshot().header.revision;
            // Focus ink alone must not cancel a button-up already in the queue.
            let moved = host.presented().is_none_or(|old| {
                old.controls != painted.controls || old.scrollers != painted.scrollers
            });
            let changed = moved || v.revision != revision;
            #[cfg(feature = "shell")]
            let moved = {
                // Another element can take a node's number and its place.
                let scene = host.snapshot();
                let live = painted.controls.iter().map(|c| scene.item(c.node));
                let live = live
                    .map(|item| item.map_or(0, |i| i.node.generation))
                    .collect();
                std::mem::replace(&mut v.generations, live) != v.generations || moved
            };
            // Rows can move under the cursor while the list itself stays put.
            let same_port = std::mem::take(&mut v.sampled)
                && host.presented().is_some_and(|old| {
                    let ([a], [b]) = (&old.scrollers[..], &painted.scrollers[..]) else {
                        return false;
                    };
                    a.node == b.node
                        && a.port == b.port
                        && a.content == b.content
                        && a.offset != b.offset
                });
            #[cfg(all(windows, feature = "directwrite"))]
            if let Some(labels) = &mut v.labels {
                labels.shown = labels.grid;
            }
            v.text = text;
            v.publish(changed, moved, same_port);
            #[cfg(feature = "button-access")]
            v.publish_buttons(host, &painted.controls);
            v.revision = revision;
            #[cfg(feature = "semantics")]
            v.publish_tree(host, &painted.places);
        }
        if let Some(current) = batch.as_deref_mut() {
            let previous = std::mem::replace(current, quads);
            if let Some((a, _)) = animation.as_mut() {
                a.pending = previous;
                a.next = next;
            } else if let Some(v) = view.as_mut() {
                v.pending = previous;
            }
        }
        painted.frame = frame;
        let retired = host.present_recycling(painted)?;
        if retired.capacity() <= limit {
            *spare = retired;
        }
    }
    if let Some((a, _)) = animation {
        a.projected = revision;
    }
    Ok(true)
}
