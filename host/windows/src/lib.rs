//! Windows presentation trial (LLP 1197 D1 and D4). One engine per window.
#[cfg(feature = "login-item")]
pub const LOGIN_ARGUMENT: &str = "--exact-login";

#[cfg(feature = "login-item")]
pub fn launched_at_login() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == LOGIN_ARGUMENT)
}

#[cfg(feature = "pointers")]
pub use display::host::Button;
use display::host::ExactApp;
#[cfg(feature = "tray")]
pub use display::host::{bar, status};
pub use display::paint::{self, Effect, Quad};
#[cfg(feature = "place")]
pub use display::place;
#[cfg(feature = "modules")]
pub use display::providers as modules;
#[cfg(feature = "picture-cache")]
pub use display::reads::Reads;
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
#[cfg(all(windows, feature = "own-pictures"))]
pub use exact_fs::copy_screenshot;
/// An off-thread interpreter for packaged TypeScript functions.
#[cfg(feature = "script")]
pub type Script<S = ()> = display::worker::Worker<false, S>;
#[cfg(feature = "script-http")]
pub use display::{app_files::AppFiles, worker::Requests};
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
#[cfg(all(feature = "clipboard-read-image", any(windows, test)))]
mod paste;
#[cfg(feature = "artwork")]
pub use artwork::Artwork;
#[cfg(feature = "fields")]
pub mod field;
#[cfg(feature = "forms")]
mod fonts;
#[cfg(feature = "forms")]
pub use fonts::Fonts;
#[cfg(feature = "controls")]
pub mod files;
#[cfg(feature = "forms")]
pub mod forms;
#[cfg(feature = "web")]
pub mod frames;
#[cfg(feature = "hints")]
pub mod hints;
#[cfg(all(feature = "controls", any(windows, test)))]
mod options;
#[cfg(feature = "picture-preview")]
mod picture;
#[cfg(feature = "picture-preview")]
pub use picture::PicturePreview;
#[cfg(feature = "web-pictures")]
pub use picture::{Codec, Decode};
#[cfg(feature = "player")]
mod playlist;
#[cfg(feature = "player")]
pub use playlist::PlaylistNames;
#[cfg(feature = "dialog-blur")]
mod backdrop;
#[cfg(feature = "canvas-capture")]
mod canvas_capture;
#[cfg(feature = "modules")]
pub mod shape;
#[cfg(feature = "surfaces")]
mod surfaces;
#[cfg(feature = "canvas-capture")]
pub use canvas_capture::CanvasRead;
mod turns;
pub use turns::{dispatch, dispatch_composed, dispatch_layers, dispatch_reusing};
use turns::{dispatch_frame, position};
#[cfg(all(feature = "titlebar", any(windows, test)))]
mod caption;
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
#[cfg(all(windows, feature = "resident"))]
pub use win32::resident::raise;
#[cfg(all(windows, feature = "shell"))]
pub use win32::shell::{alert, Shell, Window, WindowKind};
#[cfg(windows)]
pub use win32::*;

#[cfg(all(windows, feature = "directwrite"))]
mod labels;
#[cfg(all(windows, feature = "uniform"))]
mod uniform;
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
#[cfg(feature = "own-pictures")]
mod own_pictures;
mod reads;
mod sources;
pub use reads::Host;
pub use sources::Sources;
#[cfg(feature = "surfaces")]
pub use sources::SurfaceLibrary;
#[cfg(feature = "web-pictures")]
mod detail;
#[cfg(all(test, feature = "web-pictures"))]
mod tests;
mod viewport;
#[cfg(feature = "web-pictures")]
mod web_pictures;
#[path = "win32/wheel.rs"]
mod wheel;
use display::paint::Effects;

/// The declared streams that a window reads.
#[cfg(feature = "event-streams")]
pub type Streams = display::event_streams::Declared;

/// `rows` as `CoreEngine::declare_event_streams` reads them.
#[cfg(feature = "event-streams")]
pub fn streams(rows: &str) -> Streams {
    Streams {
        rows: rows.into(),
        interrupt,
    }
}

/// End the call in which a thread waits for a server. Socket shutdown can leave a synchronous
/// receive waiting for the peer.
#[cfg(any(feature = "event-streams", feature = "local-stream"))]
fn interrupt(_thread: &std::thread::JoinHandle<()>) {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: the handle is open for as long as the borrow.
        unsafe {
            windows_sys::Win32::System::IO::CancelSynchronousIo(_thread.as_raw_handle());
        }
    }
}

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

const fn forms<C: Sources>() -> bool {
    #[cfg(feature = "forms")]
    {
        C::FORMS
    }
    #[cfg(not(feature = "forms"))]
    {
        false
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
const fn display_tables<C: Sources>() -> exact_core_plan::native_tables::NativeTables {
    let tables =
        exact_core_plan::native_tables::NativeTables::DYNAMIC.with_windows_display(forms::<C>());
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
        .with_windows_display(forms::<C>())
        .with_pointer_events()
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

#[cfg(any(feature = "controls", feature = "script-file", feature = "player"))]
fn open_selection(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    options.open(path)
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
    let file = open_selection(path).map_err(|e| e.to_string())?;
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
    /// Whether each icon's menu ends with a row that ends the app, in a plan that has one.
    #[cfg(all(windows, feature = "tray"))]
    tray: Option<bool>,
    #[cfg(all(windows, feature = "tray"))]
    bar: Option<win32::bar::Menus>,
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
        let needs_wake = (cfg!(feature = "surfaces") && !plan.surfaces.is_empty())
            || C::DATA
            || !C::NAMES.is_empty()
            || !offline;
        let mut links = Links {
            native: Some(&const { LINKS.native.unwrap().with_windows_display(forms::<C>()) }),
            ..LINKS
        };
        if needs_wake {
            #[cfg(any(feature = "artwork", feature = "surfaces"))]
            let window = {
                const DESKTOP: Links = exact_core_link::dynamic_desktop(StyleColumn::Neutral);
                Links {
                    native: Some(
                        &const { DESKTOP.native.unwrap().with_windows_display(forms::<C>()) },
                    ),
                    ..DESKTOP
                }
            };
            #[cfg(not(any(feature = "artwork", feature = "surfaces")))]
            let window = Links {
                native: links.native,
                ..match pictures {
                    true => exact_core_link::dynamic_images(StyleColumn::Neutral),
                    false => exact_core_link::dynamic(StyleColumn::Neutral),
                }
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
        #[cfg(feature = "surfaces")]
        let links = links.with_surface_errors(!plan.surfaces.is_empty());
        #[cfg(feature = "before-unload")]
        let guarded = exact_core_plan::native_tables::root_before_unload(&plan)
            .map_err(|e| format!("Windows {e}"))?;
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
                native: Some(&const { display_tables::<C>() }),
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
                native: Some(&const { display_tables::<C>().with_text_export() }),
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
        let links = links.with_windows_events();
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
                Some(Control) if exact_core_plan::takes_folder(&plan, &node) => {
                    return Err("Replace `webkitdirectory` with `multiple` on Windows.".into());
                }
                #[cfg(not(feature = "controls"))]
                Some(Control) if exact_core_plan::file_input(&plan, &node) => {
                    return Err("Enable the controls feature for input type=file on Windows".into());
                }
                Some(View | Text | List | Pressable | Control) => (),
                #[cfg(feature = "surfaces")]
                Some(Canvas) if node.surface.is_some() => (),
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
                #[cfg(feature = "web")]
                Some(WebView) if _calls.web().is_some() => (),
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
        #[cfg(feature = "modules")]
        let linked = _calls.modules();
        #[cfg(not(feature = "modules"))]
        let linked = false;
        if !linked && !plan.modules.is_empty() {
            return Err("Windows preview cannot load native modules".into());
        }
        let mut command = None;
        exact_core_plan::any_command(&plan, |name, arity| match (name, arity) {
            ("focus" | "setLocale", 1)
            | ("preventDefault" | "stopPropagation", 0)
            | ("scrollIntoView", 4)
            | ("scrollBy", 2 | 3) => false,
            #[cfg(feature = "before-unload")]
            ("close", 0) => false,
            #[cfg(feature = "resident")]
            ("close" | "focus" | "hideWindow" | "requestFullscreen" | "exitFullscreen", 0) => false,
            #[cfg(feature = "shell")]
            ("showModal" | "close", 1) => false,
            ("scrollIntoView", 7) if cfg!(feature = "list-seek") => false,
            #[cfg(feature = "range-text")]
            ("setRangeText", 2 | 4 | 5) if C::INPUTS != 0 => false,
            #[cfg(feature = "forms")]
            ("setSelectionRange", 3 | 4) if C::FORMS => false,
            ("copyText", 1) if writer => false,
            #[cfg(feature = "outside")]
            ("showFile", 2) if C::OUTSIDE && C::FILE_VIEWER => false,
            #[cfg(feature = "outside")]
            ("openURL" | "setScheme", 1) | ("blur", 0) if C::OUTSIDE => false,
            #[cfg(feature = "player")]
            ("fastSeek", 2) if C::MEDIA_SEEK && C::MEDIA_TIME => false,
            #[cfg(feature = "text-export")]
            ("saveFile", 4) if C::TEXT_EXPORT => false,
            #[cfg(feature = "web")]
            ("postMessage", 3) | ("navigate" | "traverseHistory", 2) | ("stopLoading", 1) => false,
            #[cfg(feature = "surfaces")]
            ("postMessage", 2) if !plan.surfaces.is_empty() => false,
            #[cfg(feature = "canvas-capture")]
            ("captureScreenshot", 3) if !plan.surfaces.is_empty() => false,
            // It does nothing in an app without an `iframe`.
            ("reload", 2) => false,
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
        let targets = |node: &exact_plan::NodesRow| {
            use exact_core_plan::{node_bindings, vocab::PropId, BindingKey};
            node_bindings(&plan, node).any(|b| b.is_prop(PropId::Target))
        };
        if (plan.nodes.iter()).any(|n| {
            targets(&n) && !exact_core_plan::opens_browser(&plan, &n, &["https://", "http://"])
        }) {
            return Err("Windows preview opens only web addresses with a link target".into());
        }
        let admitted = admitted?;
        #[cfg(all(windows, feature = "tray"))]
        let (tray, bar) = (win32::tray::exits(&plan), win32::bar::menus(&plan));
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
            #[cfg(all(windows, feature = "tray"))]
            tray,
            #[cfg(all(windows, feature = "tray"))]
            bar,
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
    #[cfg(feature = "dialog-blur")]
    EffectsChanged,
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
    /// Primary press with the modifiers from the window message.
    #[cfg(feature = "pointers")]
    MouseDown(i32, i32, Held),
    /// A move with the modifiers and the primary button.
    #[cfg(feature = "pointers")]
    MouseMove(i32, i32, Held, Button),
    /// A primary release over a page that moved since the message, which presses nothing.
    #[cfg(feature = "pointers")]
    Lift(i32, i32, Held),
    /// Primary release with the modifiers from the window message.
    MouseUp(i32, i32, Held),
    /// Secondary press at a client point, or on the focused control.
    Context(Option<(i32, i32)>),
    Cancel,
    Wheel(i32, i32, f32),
    Stroke(&'static str, Held, bool),
    #[cfg(feature = "surfaces")]
    Physical(display::surface_worker::Key),
    /// What points from now on and the modifiers with it, in the flags of a surface's point.
    #[cfg(feature = "surfaces")]
    Pointing(u8),
    #[cfg(feature = "surfaces")]
    BlurCanvas,
    /// A key that types a character, outside a field.
    #[cfg(feature = "tray")]
    Typed(char, Held, bool),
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
    #[cfg(all(windows, feature = "web"))]
    frames: Arc<std::sync::Mutex<win32::frames::Pending>>,
    #[cfg(feature = "web")]
    reports: frames::Reports,
    version: Arc<AtomicU64>,
    #[cfg(all(windows, feature = "shell"))]
    cursor: Arc<std::sync::atomic::AtomicU8>,
    #[cfg(all(windows, feature = "copy-text"))]
    copies: Arc<std::sync::Mutex<win32::copies::Pending>>,
    #[cfg(all(windows, feature = "controls"))]
    options: Arc<std::sync::Mutex<win32::options::Pending>>,
    #[cfg(all(windows, feature = "hints"))]
    hint: Arc<win32::hints::Slot>,
    #[cfg(all(windows, feature = "shortcut-menu"))]
    popup: Arc<std::sync::Mutex<win32::shortcut::Pending>>,
    #[cfg(all(windows, feature = "tray"))]
    tray: Arc<win32::tray::Slot>,
    #[cfg(all(windows, feature = "tray"))]
    bar: Arc<win32::bar::Slot>,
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
    #[cfg(feature = "web")]
    heard: Option<frames::Heard>,
    #[cfg(all(windows, feature = "copy-text"))]
    press: Option<u64>,
    #[cfg(all(windows, feature = "text-export"))]
    save: Option<Box<win32::save::Job>>,
    #[cfg(all(windows, feature = "shortcut-menu"))]
    choice: Option<(Arc<display::host::shortcut::Shortcut>, usize)>,
    /// The node and generation that a person picked in a menu of the system.
    #[cfg(all(windows, feature = "tray"))]
    status: Option<(u32, u32)>,
    /// The number of a test driver's request to keep the window still.
    #[cfg(all(windows, feature = "authored-tests"))]
    hold: Option<usize>,
    window: Targets,
    version: u64,
}

#[cfg(feature = "picker-result")]
mod picker;

struct Viewport {
    #[cfg(feature = "surfaces")]
    surfaces: Box<surfaces::Canvases>,
    #[cfg(feature = "fields")]
    entries: [Option<field::Entry>; field::LIMIT],
    #[cfg(feature = "forms")]
    forms: forms::Forms,
    #[cfg(feature = "web")]
    frames: frames::Frames,
    #[cfg(feature = "hints")]
    hints: hints::Hints,
    targets: Targets,
    /// How often the window was told to install, move or remove an editor.
    #[cfg(all(windows, feature = "authored-tests"))]
    installs: u64,
    text: TextLayer,
    wheel_since: u64,
    /// The first version whose controls are where they are now.
    #[cfg(feature = "shell")]
    placed_since: u64,
    #[cfg(feature = "shell")]
    generations: Vec<u32>,
    sampled: bool,
    /// The page has a transform, so each frame asks for the poses of its boxes.
    #[cfg(feature = "scales")]
    scales: bool,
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
    /// How many pixels of the last frame the box of `node` covers.
    #[cfg(feature = "player")]
    pub fn box_size(&self, node: u32) -> (u32, u32) {
        let shown = self.view.shown;
        let Some(item) = self.host.snapshot().item(node).filter(|_| shown.0 != 0) else {
            return (0, 0);
        };
        let (x, y) = display::frame::Grid::new(self.host.size(), shown).scale();
        let pixels = |length: f32, scale: f32| (length * scale).round() as u32;
        (pixels(item.node.width, x), pixels(item.node.height, y))
    }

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

    /// Open a program with the painter that it names.
    pub fn start(
        program: &Program,
        calls: C,
        pixels: (u32, u32),
        dpi: u32,
        targets: Targets,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let size = layout(pixels, dpi)?;
        #[cfg(feature = "web")]
        let frames = frames::Frames::new(calls.web().cloned());
        let id = program.next.fetch_add(1, Ordering::Relaxed);
        #[cfg(all(windows, feature = "directwrite"))]
        let labels = program
            .directwrite
            .then(labels::Labels::new)
            .transpose()
            .map_err(|e| e.to_string())?;
        #[cfg(all(windows, feature = "forms"))]
        let labels = labels.map(|labels| labels.with_fonts(calls.fonts().cloned()));
        // A standalone display has no window thread to watch the settings.
        #[cfg(all(windows, feature = "dialog-blur", not(feature = "uniform")))]
        if !targets.look.blur.active() && exact_core_plan::backdrops::has_blur(program.app.plan()) {
            targets.look.blur.update(win32::appearance::read_effects());
        }
        #[cfg(feature = "artwork")]
        let detail = detail::Detail::default();
        #[cfg(all(windows, feature = "uniform"))]
        let labels = labels.map(|mut labels| {
            let artwork = calls.artwork().cloned().unwrap_or_default();
            labels.uniform = Some(uniform::Uniform::new(artwork, detail.files.clone(), dpi));
            labels
        });
        #[cfg(all(windows, feature = "uniform"))]
        let prepare = uniform::measure;
        #[cfg(not(all(windows, feature = "uniform")))]
        let prepare = |_: &mut _| ();
        // The first requests of the page can depend on the turn of the display.
        #[cfg(all(windows, feature = "appearance"))]
        let prepare = {
            let turn = targets.look.turn();
            move |engine: &mut _| {
                prepare(engine);
                if let Some(turn) = turn {
                    display::host::turn(engine, turn);
                }
            }
        };
        #[cfg(all(windows, feature = "directwrite"))]
        let platform = match &labels {
            Some(labels) => labels.platform(),
            None => display::font::platform(program.app.plan())?,
        };
        #[cfg(not(all(windows, feature = "directwrite")))]
        let platform = display::font::platform(program.app.plan())?;
        #[cfg(feature = "scales")]
        let scales = program
            .app
            .plan()
            .bindings
            .iter()
            .any(|b| exact_core_plan::presentation::transform_binding(&b));
        #[cfg(feature = "surfaces")]
        let wake = Arc::new(wake);
        #[cfg(feature = "surfaces")]
        let surfaces = Box::new(surfaces::Canvases::new(wake.clone(), &calls));
        #[cfg(feature = "surfaces")]
        let wake = move || wake();
        let host = if !program.needs_wake {
            Host::boot_window_with(
                (&program.app, &program.admitted),
                (id, &program.url),
                (calls, Default::default()),
                size,
                wake,
                (platform, prepare),
            )?
        } else {
            let wake = Arc::new(wake);
            let notify = Arc::downgrade(&wake);
            #[cfg(feature = "loopback")]
            let local = calls.local_get().is_some();
            let http = reads::open(program.app.plan(), &calls, notify.clone())?;
            #[cfg(feature = "picture-preview")]
            let pictures = reads::provider(
                program.app.plan(),
                &calls,
                &http,
                notify.clone(),
                #[cfg(feature = "artwork")]
                detail,
            )?;
            let mut host = Host::boot_window_with(
                (&program.app, &program.admitted),
                (id, &program.url),
                (calls, http),
                size,
                move || wake(),
                (platform, prepare),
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
                    host.stream_with(stream.clone(), interrupt)?;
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
                #[cfg(feature = "surfaces")]
                surfaces,
                #[cfg(feature = "fields")]
                entries: field::mount(&mut host)?,
                #[cfg(feature = "forms")]
                forms: Default::default(),
                #[cfg(feature = "web")]
                frames,
                #[cfg(feature = "hints")]
                hints: Default::default(),
                targets,
                #[cfg(all(windows, feature = "authored-tests"))]
                installs: 0,
                text: TextLayer::default(),
                wheel_since: 1,
                #[cfg(feature = "shell")]
                placed_since: 1,
                #[cfg(feature = "shell")]
                generations: Vec::new(),
                sampled: false,
                #[cfg(feature = "scales")]
                scales,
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

    /// The web views that the shown frame needs.
    #[cfg(feature = "web")]
    pub fn frames(&mut self) -> Arc<[frames::Shown]> {
        self.view.frames.publish(&self.host, self.view.shown)
    }

    /// What the app asked of these web views, by the number of the document.
    #[cfg(feature = "web")]
    pub fn asks(&mut self) -> Vec<(u64, display::host::pages::Ask)> {
        self.view.frames.asks(&mut self.host)
    }

    pub fn targets(&self) -> Targets {
        self.view.targets.clone()
    }

    /// Show the page in a window, by its handle, as the uniform renderer draws it. Whether it does,
    /// and the frames then have nothing to show. `wake` asks the engine for a turn.
    #[cfg(all(windows, feature = "uniform"))]
    pub(crate) fn present_uniform(
        &mut self,
        window: usize,
        wake: impl Fn() + Send + 'static,
    ) -> Result<bool, String> {
        let labels = self.view.labels.as_mut();
        let Some(uniform) = labels.and_then(|labels| labels.uniform.as_mut()) else {
            return Ok(false);
        };
        uniform.present(uniform::Presenter::start(window, wake)?);
        Ok(true)
    }

    fn receive(&mut self, message: Message) -> Result<Option<Input>, String> {
        let input = self.read(message)?;
        #[cfg(feature = "hints")]
        let input = input.map(|input| self.view.hints.heed(input));
        Ok(input)
    }

    fn read(&mut self, message: Message) -> Result<Option<Input>, String> {
        let input = self.view.accept_for::<C>(&message);
        #[cfg(feature = "web")]
        let input = {
            let view = &mut self.view;
            let told = view.frames.told(&mut self.host, &view.targets.reports)?;
            input.or(told.then_some(Input::Tick))
        };
        #[cfg(feature = "button-access")]
        if let (Some(_), Some(request)) = (input, message.button) {
            request.deliver(&mut self.host)?;
        }
        #[cfg(feature = "semantics")]
        if let (Some(_), Some(request)) = (input, message.element) {
            self.view.act(&mut self.host, request)?;
        }
        #[cfg(feature = "web")]
        if let (Some(_), Some(heard)) = (input, message.heard) {
            #[cfg(feature = "hints")]
            self.view.hints.heard(&heard);
            let shown = self.view.shown;
            self.view.frames.deliver(&mut self.host, heard, shown)?;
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
}

#[cfg(all(feature = "outside", any(windows, test)))]
mod shown_file;
