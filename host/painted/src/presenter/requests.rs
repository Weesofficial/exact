//! One channel out (LLP 1115.001 D5): what the presenter asks of the shell
//! that shows it. Every call between the two goes from the shell into the
//! presenter; a haptic, an opened link, the share sheet, the clipboard, the
//! software keyboard and whether Back has somewhere to go need the other
//! direction, and they all take this one.
//!
//! The presenter queues a [`Request`] and wakes the shell by the wake it
//! already listens to (the executor's descriptor). It does not wait for a
//! paint: a haptic changes no pixel, and a frame may carry no stream. The
//! shell takes what is queued ([`Presenter::take_requests`], each request
//! once) and acts on its own thread. A request that has an answer (the
//! share sheet) is answered or cancelled later by its id
//! ([`Presenter::answer_request`]). No capability has a channel of its own,
//! and nothing layout needs while it runs goes through here: a queue taken
//! after the frame is too late for that.
//!
//! A host with no shell (desktop Linux, a headless run) queues nothing, and
//! each command keeps what it did there. On Android the shell is the Canvas
//! host's reader (`host/android/README.md` has the words as it reads them).
use super::*;
use crate::window_title::WindowTitle;
use exact_runner::orientation::Session;
use exact_runner::share::Share;
use exact_runner::ControlValue;

#[cfg(target_os = "android")]
pub(super) mod android;
mod open_url;
mod packages;
#[cfg(test)]
mod packages_tests;

/// A package's synchronous form is installed even in an APK with no app module.
#[cfg(any(target_os = "android", test))]
fn install_android_handlers(
    slot: &exact_runner::Native,
    handler: &exact_runner::NativeHandler,
    app: bool,
    call: Option<exact_runner::NativeCall>,
) {
    if app {
        slot.host(Some(handler.clone()));
    }
    slot.host_call(call);
}

/// What the presenter asks of its shell. The number is the kind on the wire.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Leave the app for this absolute `http`, `https`, `mailto` or `tel`
    /// URL: the browser, the mail app, the dialer.
    Open(String),
    /// Open an authorization URL with its callback endpoint and state. The reader acknowledges
    /// its wait, then answers on failure or cancellation.
    Auth(String, String, String, bool),
    /// Forget the reader's auth wait, by its request id. The browser owns its tab.
    AuthEnd(u32),
    /// Play this haptic.
    Haptic(Haptic),
    /// Put this text on the clipboard.
    Copy(String),
    /// Show the system's share sheet with this. Answered `shared` or
    /// `dismissed`, or with why it could not be shown.
    Share(Share),
    /// Open an `app:/` file for reading in the platform viewer (LLP 1069.012).
    /// Answered `opened`, or with why it could not be shown.
    ShowFile(exact_runner::show_file::ShowFile),
    /// Whether system Back has somewhere to go in the app (LLP 1115.001
    /// D6): the shell takes Back only while it has, so that Back at the
    /// first screen leaves with the system's own animation.
    Back(bool),
    /// Whether canvas routing takes pad input (LLP 1133.022 D4): otherwise
    /// the reader leaves controller events to Android's navigation.
    PadInput(bool),
    /// The software keyboard: hidden (0), shown for an `input` (1) or for a
    /// `textarea` (3); and the field it is for where the shell hosts that
    /// field (LLP 1115.001 D8), which then takes the focus and shows its
    /// own keyboard, else 0 (a field this host paints).
    Keyboard(u32, ViewId),
    /// The top layer's surface (LLP 1115.001 D10): the window the shell
    /// shows for a confirmation or a menu, with its picture, or that it
    /// closed. A statement, told when it changes (`top.rs`). The shell says
    /// what happens in the window by a call of its own
    /// ([`Presenter::surface_event`]), not by this request's id.
    Surface(super::top::Surface),
    /// Whether a displayed element says `wakelock="screen"` (LLP 1125 D11):
    /// the shell keeps the screen on while it does. A statement, told when it
    /// changes.
    KeepScreenOn(bool),
    /// A date or time control's picker (LLP 1115.001 D9, as amended by
    /// 1115.001.000): the shell shows the platform's dialog for it and
    /// answers with the value chosen, in HTML's form, or cancels.
    Pick(Pick),
    /// The moments the reader's own hatches hear (LLP 1115.001.000 D4), as
    /// `hatches/reader.rs` writes them. Queued with no wake: the reader
    /// takes them with its requests after each turn.
    Hatch(Vec<i32>),
    /// A call of a module the reader's extensions implement (LLP 1133.001
    /// D5), its body as the runner wrote it (`{"extension", "source"|"send",
    /// "args"}` or `{"extension", "release"}`): answered with the reply's
    /// JSON, which is the call's.
    Module(String),
    /// The platform's check for a presence call (LLP 1133.010 D8), as
    /// `PresenceAsk::json` writes it: the reader's authenticator shows its
    /// prompt and the reader reads the item. Answered by `Native.presence`
    /// on the store's completion path, never by this request's id, so the
    /// value never passes the requests' journal.
    Presence(String),
    /// The session's orientation lock (LLP 1133.029 D6), told when it
    /// changes: none (the manifest's orientation), or the types' set with
    /// whether a holder says `natural` or `current`, and each counted
    /// holder's view and word for a conflict line the shell writes.
    Orientation(Session),
    /// A GPU surface's haptic message (LLP 1009 D10), its JSON as
    /// `exact_gpu::haptics` wrote it: the shell plays it on the vibrator.
    /// The canvas's view id, then the JSON.
    SurfaceHaptic(u32, String),
    /// Contract sound operations for the reader's on-demand AAudio arm.
    Sound(String),
    /// A file input's picker: the shell answers with a JSON array of its
    /// cache copies' paths, null to cancel, or a refusal reason.
    Files(exact_runner::PickerRequest),
    /// The running generation's assets are now in this directory (empty:
    /// the embedded ones), after a signed update activated (LLP 1030.006
    /// D1): the reader opens its sounds, videos and pages there again, and
    /// says when it drew the new generation (D5).
    Assets(String),
    /// A desktop file dialog, taken as a typed request by the window host.
    FileDialog(super::file_dialog::FileDialog),
    /// The active `head` title. With no title, the activity uses its label.
    WindowTitle(Option<String>),
    /// A node's drag out of the app (LLP 1094.000 D7): the reader starts the
    /// platform's drag with what it carries.
    Drag(super::drag_out::DragOut),
    /// A live activity's send, `{"ticket", "command", "args"}` as the runner
    /// wrote its `exact-activity:` body with the ticket added, or
    /// `{"enumerate": true}`, the source's first demand (LLP 1126 D13).
    /// Answered by `Native.activities` with the send's ticket, or with the
    /// activities the reader shows, never by this request's id, as Apple's
    /// arm answers (`host/apple/src/activities.rs`).
    Activity(String),
    /// Pin the activity for a video allocation, or expand it.
    VideoPictureInPicture(Option<(ViewId, exact_kernel::NodeKey, u64)>),
}

/// What a picker is opened with, each value as HTML writes it and empty
/// where the author gave none.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    /// The control.
    pub node: ViewId,
    /// `date`, `time` or `datetime-local`.
    pub kind: &'static str,
    /// What the control shows now.
    pub value: String,
    /// Its `min`.
    pub min: String,
    /// Its `max`.
    pub max: String,
    /// Its `step`.
    pub step: String,
    /// Its `accent-color`, where it or an ancestor sets one: the picker's
    /// colours are made from it, as the author's word over the device's.
    pub accent: Option<[u8; 4]>,
    /// The control's scheme, where it or an ancestor sets one or the app
    /// chose one by `setScheme` (LLP 1034 §8); `None` follows the device's.
    pub dark: Option<bool>,
}

impl Request {
    fn kind(&self) -> i32 {
        match self {
            Request::Open(_) => 1,
            Request::Haptic(_) => 2,
            Request::Copy(_) => 3,
            Request::Share(_) => 4,
            Request::Back(_) => 5,
            Request::Keyboard(..) => 6,
            Request::Surface(_) => 7,
            Request::KeepScreenOn(_) => 8,
            Request::Pick(_) => 9,
            Request::Hatch(_) => 10,
            Request::Module(_) => 11,
            Request::Presence(_) => 12,
            Request::Orientation(_) => 13,
            Request::PadInput(_) => 14,
            Request::SurfaceHaptic(..) => 15,
            Request::Sound(_) => 16,
            Request::Auth(..) => 17,
            Request::AuthEnd(_) => 19,
            Request::Files(_) => 18,
            Request::Assets(_) => 20,
            Request::FileDialog(_) => 21,
            Request::WindowTitle(_) => 22,
            Request::Drag(_) => 23,
            Request::Activity(_) => 24,
            Request::VideoPictureInPicture(_) => 25,
            Request::ShowFile(_) => 26,
        }
    }
}

/// Exact's haptics (LLP 1077 D14): `-exact-press-haptic`'s kinds, and
/// `haptic()`'s, which adds the three outcomes. The number is the wire's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Haptic {
    /// `selection`: a choice ticked over.
    Selection = 1,
    /// `impact-light`.
    ImpactLight = 2,
    /// `impact-medium`, and `haptic("impact")`.
    ImpactMedium = 3,
    /// `impact-heavy`.
    ImpactHeavy = 4,
    /// `impact-soft`.
    ImpactSoft = 5,
    /// `impact-rigid`.
    ImpactRigid = 6,
    /// `success`.
    Success = 7,
    /// `warning`.
    Warning = 8,
    /// `error`.
    Error = 9,
}

impl Haptic {
    /// The haptic a name means, as the Apple host reads `haptic()`'s
    /// argument (`Haptics.play`); `None` for a name no host plays.
    pub fn named(name: &str) -> Option<Haptic> {
        Some(match name {
            "selection" => Haptic::Selection,
            "impact-light" => Haptic::ImpactLight,
            "impact-medium" | "impact" => Haptic::ImpactMedium,
            "impact-heavy" => Haptic::ImpactHeavy,
            "impact-soft" => Haptic::ImpactSoft,
            "impact-rigid" => Haptic::ImpactRigid,
            "success" => Haptic::Success,
            "warning" => Haptic::Warning,
            "error" => Haptic::Error,
            _ => return None,
        })
    }

    fn pressed(kind: exact_kernel::PressHaptic) -> Option<Haptic> {
        use exact_kernel::PressHaptic as P;
        Some(match kind {
            P::None => return None,
            P::Selection => Haptic::Selection,
            P::ImpactLight => Haptic::ImpactLight,
            P::ImpactMedium => Haptic::ImpactMedium,
            P::ImpactHeavy => Haptic::ImpactHeavy,
            P::ImpactSoft => Haptic::ImpactSoft,
            P::ImpactRigid => Haptic::ImpactRigid,
        })
    }
}

/// A request the shell took and has not answered.
#[derive(Debug)]
pub(super) enum Waiting {
    Open {
        element: Option<String>,
        scheme: String,
    },
    /// The share sheet: its outcome is a journal line (LLP 1069.003 D2).
    Share,
    /// Platform file preview: its outcome is a journal line (LLP 1069.012 D2).
    ShowFile,
    Auth {
        ticket: u64,
        opened: bool,
    },
    /// A date or time control's picker: its answer is the control's value.
    Pick(ViewId),
    /// A package's picture (`pictures.rs`): answered with its pixels, by
    /// the image sync's ticket.
    Picture(u64),
    /// None after the input is replaced: still consume and remove the
    /// shell's copies, but never deliver them to the new input.
    Files(Option<ViewId>),
    FileDialog(super::file_dialog::Waiting),
    Export(Option<ViewId>),
}

/// Module calls' bodies and replies, handed over from the native slot's
/// handler on any thread.
type Inbox = std::sync::Arc<std::sync::Mutex<Vec<(Vec<u8>, exact_runner::Reply)>>>;

/// What the presenter keeps of its shell's requests.
#[derive(Default)]
pub(super) struct State {
    /// Whether a shell takes requests ([`Presenter::serve_requests`]).
    shell: bool,
    pub(super) file_dialogs: bool,
    pub(super) agent_turn: Option<AgentTurn>,
    /// The last id given; ids start at 1 and are never reused.
    last: u32,
    pub(super) queued: Vec<(u32, Request)>,
    pub(super) waiting: BTreeMap<u32, Waiting>,
    pub(super) importing: std::collections::BTreeSet<u32>,
    pub(super) files: super::picker::Inbox,
    pub(super) exports: super::file_dialog::Inbox,
    pub(super) export_workers: BTreeMap<u32, std::thread::JoinHandle<()>>,
    /// What the shell was last told of Back, the kernel epoch that was read
    /// at, and what it was last told of the keyboard.
    pub(super) back: Option<bool>,
    pub(super) hosted_back: Option<fn(&[i32])>,
    pub(super) back_layers: Option<super::back::BackLayers>,
    pub(super) opening_back_layers: Vec<(i32, u32)>,
    back_epoch: Option<u64>,
    keyboard: Option<(u32, ViewId)>,
    pad_input: Option<bool>,
    window_title: WindowTitle,
    /// What the shell was last told of the wake lock and the kernel epoch
    /// that was read at; whether a host with no shell journaled it.
    wakelock: Option<bool>,
    wakelock_epoch: Option<u64>,
    wakelock_said: bool,
    /// The orientation lock the shell was last told and the kernel epoch it
    /// was read at; whether a host with no shell journaled it.
    orientation: Option<Session>,
    orientation_epoch: Option<u64>,
    orientation_said: bool,
    /// Module calls the runner handed the native slot, from any thread,
    /// until a turn queues them (`modules_in`).
    inbox: Inbox,
    /// Module calls the shell took, by id, until it answers.
    modules: BTreeMap<u32, exact_runner::Reply>,
    /// Of those, the tells: calls with no `source` or `send`.
    tells: std::collections::BTreeSet<u32>,
    /// The packages this binary composes, which answer their extensions'
    /// calls on the loop's thread.
    packages: packages::Packages,
    /// Whether the native slot's handler is installed.
    handling: bool,
    #[cfg(target_os = "android")]
    pub(crate) app_module: android::Session,
    /// The target this host said and the extensions it bound (as in
    /// production, under the agent): what a replacement runner is told.
    target: Option<&'static str>,
    bound: Option<(Vec<String>, Vec<String>)>,
}

/// `EXACT_LOG_REQUESTS=1`: each request and each answer on stderr (a
/// haptic or a clipboard write shows nowhere else).
static LOG: std::sync::LazyLock<bool> =
    std::sync::LazyLock::new(|| std::env::var("EXACT_LOG_REQUESTS").is_ok_and(|v| v == "1"));

/// Length, then UTF-8 padded to whole words: a string as the op stream has it.
pub(super) fn string(out: &mut Vec<i32>, s: &str) {
    out.push(s.len() as i32);
    for chunk in s.as_bytes().chunks(4) {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        out.push(i32::from_le_bytes(word));
    }
}

/// One request as the shell reads it: its kind, its id, how many words
/// follow, then those words (a shell skips a kind it does not know).
fn encode(id: u32, request: &Request, out: &mut Vec<i32>) {
    let at = out.len();
    out.extend([request.kind(), id as i32, 0]);
    match request {
        Request::Open(text)
        | Request::Copy(text)
        | Request::Module(text)
        | Request::Presence(text)
        | Request::Sound(text)
        | Request::Activity(text)
        | Request::Assets(text) => string(out, text),
        Request::Auth(url, callback, state, logout) => {
            string(out, url);
            string(out, callback);
            string(out, state);
            out.push(i32::from(*logout));
        }
        Request::VideoPictureInPicture(target) => {
            if let Some((id, key, session)) = target {
                out.extend([
                    *id as i32,
                    key.index as i32,
                    key.generation as i32,
                    *session as i32,
                    (*session >> 32) as i32,
                ]);
            }
        }
        Request::AuthEnd(id) => out.push(*id as i32),
        Request::Haptic(haptic) => out.push(*haptic as i32),
        Request::Share(share) => {
            // Which of the three the app gave (bit 0 the title, 1 the text,
            // 2 the URL), then each, empty where it gave none, then each
            // file's `app:/` path.
            let parts = [&share.title, &share.text, &share.url];
            let given = |i: usize| i32::from(parts[i].is_some()) << i;
            out.push(given(0) | given(1) | given(2));
            for part in parts {
                string(out, part.as_deref().unwrap_or_default());
            }
            for file in &share.files {
                string(out, file);
            }
        }
        Request::ShowFile(show) => {
            string(out, &show.path);
            string(out, &show.title);
        }
        Request::Back(goes) | Request::KeepScreenOn(goes) | Request::PadInput(goes) => {
            out.push(i32::from(*goes));
        }
        Request::Keyboard(kind, field) => out.extend([*kind as i32, *field as i32]),
        // 0 for none; else 1, the types' bits (portrait-primary 1,
        // portrait-secondary 2, landscape-primary 4, landscape-secondary 8),
        // `natural`, `current`, the count of holders, then each one's view
        // and word.
        Request::Orientation(session) => match session.lock() {
            None => out.push(0),
            Some(lock) => {
                out.extend([1, i32::from(lock.types), i32::from(lock.natural)]);
                out.extend([i32::from(lock.current), lock.by.len() as i32]);
                for (view, word) in &lock.by {
                    out.push(*view as i32);
                    string(out, word);
                }
            }
        },
        Request::Files(picker) => {
            out.extend([
                picker.view as i32,
                i32::from(picker.multiple),
                picker.accept.len() as i32,
            ]);
            for mime in &picker.accept {
                string(out, mime);
            }
        }
        Request::FileDialog(dialog) => string(out, &dialog.picker.summary()),
        Request::WindowTitle(title) => {
            if let Some(title) = title {
                string(out, title);
            }
        }
        Request::Surface(surface) => surface.encode(out),
        Request::Drag(drag) => drag.encode(out),
        Request::Hatch(words) => out.extend(words),
        Request::SurfaceHaptic(surface, json) => {
            out.push(*surface as i32);
            string(out, json);
        }
        // The node, then the kind and the four values.
        Request::Pick(pick) => {
            out.push(pick.node as i32);
            for text in [pick.kind, &pick.value, &pick.min, &pick.max, &pick.step] {
                string(out, text);
            }
            // Opaque ARGB, or 0 for none.
            out.push(
                pick.accent
                    .map_or(0, |[r, g, b, _]| i32::from_be_bytes([0xff, r, g, b])),
            );
            // 0 for the device's scheme, 1 light, 2 dark.
            out.push(pick.dark.map_or(0, |dark| 1 + i32::from(dark)));
        }
    }
    out[at + 2] = (out.len() - at - 3) as i32;
}

/// The reader's request handoff and what it queued for the owner thread,
/// serviced only on that thread.
pub type AgentTurn = Box<dyn FnMut(f64, Option<Vec<i32>>) -> Vec<Handed>>;

/// What the reader queued for the owner thread while an agent operation held
/// it, in the order it was queued. An answer is a pair and a refusal is a
/// record with its request ID and error name.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(untagged)]
pub enum Handed {
    /// The answer to request `id`, or its cancellation.
    Answer(i32, Option<String>),
    /// A reader's refusal of a module request. Package readers consume the same error record.
    Refused {
        /// The request number.
        id: u32,
        /// The error name.
        error: String,
        /// The reason, when the package supplies one.
        message: Option<String>,
    },
    /// A Kotlin callback due at an absolute session time.
    After {
        /// The callback number.
        timer: i32,
        /// The deadline in milliseconds.
        due: f64,
    },
    /// A topic an extension announced ([`exact_runner::Native::changed`]).
    Changed(String),
    /// A picture an extension changed or revoked
    /// ([`Presenter::picture_changed`]).
    Picture {
        /// The picture's source, such as `photos:<id>`.
        picture: String,
        /// Revoked, rather than changed.
        revoked: bool,
    },
    /// A line for the session's journal.
    Journal {
        /// The line.
        journal: String,
    },
}

impl<D: DataSource> Presenter<D> {
    pub(super) fn request_files(&mut self, picker: exact_runner::PickerRequest) {
        let view = picker.view;
        if self
            .requests
            .waiting
            .values()
            .any(|w| matches!(w, Waiting::Files(Some(v)) if *v == view))
        {
            let id = self
                .host
                .kernel()
                .node(view)
                .and_then(|n| n.props.str(PropId::Id))
                .unwrap_or("");
            self.host.log(format!("picker: {id:?} is already open"));
            return;
        }
        let request = self.request(Request::Files(picker));
        self.requests
            .waiting
            .insert(request, Waiting::Files(Some(view)));
    }

    /// Service the reader during an agent operation that holds its owner thread.
    /// The callback hands requests to the UI thread and takes only what the
    /// reader queued for this thread ([`Handed`]).
    pub fn set_agent_turn(&mut self, turn: Option<AgentTurn>) -> Option<AgentTurn> {
        std::mem::replace(&mut self.requests.agent_turn, turn)
    }

    pub(super) fn agent_reader_turn(&mut self) {
        let Some(mut turn) = self.requests.agent_turn.take() else {
            return;
        };
        let handed = turn(self.host.now(), self.take_requests());
        self.requests.agent_turn = Some(turn);
        for h in handed {
            match h {
                Handed::Answer(id, answer) => {
                    self.answer_request(id as u32, answer.as_deref());
                }
                Handed::Refused { id, error, message } => {
                    self.refuse_module(id, &error, message.as_deref());
                }
                #[cfg(target_os = "android")]
                Handed::After { timer, due } => self.module_after(timer, due),
                #[cfg(not(target_os = "android"))]
                Handed::After { .. } => {}
                Handed::Changed(topic) => self.host.runner().native_slot().changed(&topic),
                Handed::Picture { picture, revoked } => self.picture_changed(&picture, revoked),
                Handed::Journal { journal } => self.host.runner_mut().log(journal),
            }
        }
    }

    /// Whether the shell has a module call to answer that no request in
    /// flight stands for: a tell (`preferred`, `foreground`, a view's
    /// `displayed`), which it answers once it has acted on it. What the
    /// extension announced while acting comes before that answer.
    pub(crate) fn telling(&self) -> bool {
        !self.requests.tells.is_empty()
    }

    /// A shell takes this presenter's requests from now on: the commands
    /// that ask the platform for something are queued for it, where a host
    /// with no shell refuses them or does nothing.
    pub fn serve_requests(&mut self) {
        self.requests.shell = true;
        self.surfaces.haptics.shell = true;
        (self.requests.wakelock, self.requests.wakelock_epoch) = (None, None);
        (self.requests.orientation, self.requests.orientation_epoch) = (None, None);
        // The shell's extensions answer the module calls the runner hands
        // the native slot, once their names are bound (`bind_extensions`).
        self.handle_modules();
        self.link_activities();
    }

    /// The packages this binary composes (`crate::package`, LLP 1133.022
    /// D10 item 5): bound now, each told it runs under the agent unless the
    /// drive binds it (`--bind`), on the target this binary was built for.
    pub fn serve_packages(&mut self, table: Vec<crate::package::Entry>) {
        let agent = self.agent || std::env::var("EXACT_AGENT").as_deref() == Ok("1");
        let development = !exact_runner::delivery::production(&self.compat);
        self.requests.packages.set(table, agent, development);
        // Said with no package composed too: a substitute's per-target answer
        // is this target's, not that of the OS the binary was built on.
        let target = if cfg!(target_os = "windows") {
            "windows"
        } else {
            "linux"
        };
        self.say_target(target);
        if self.requests.packages.is_empty() {
            return;
        }
        self.handle_modules();
        let native = self.host.runner().native_slot();
        self.requests.packages.slot(native);
        self.packages_publish_to_images();
        let (real, under) = self.requests.packages.bound();
        let owned = |names: Vec<&str>| names.into_iter().map(str::to_owned).collect();
        self.bind_modules(owned(real), owned(under));
    }

    /// Packages publish written images to the session's images, again
    /// whenever those are reset or replaced.
    pub(super) fn packages_publish_to_images(&mut self) {
        self.requests.packages.publish_to(&self.images.publisher);
    }

    /// The host's target, which a module's per-target words are read by.
    pub(crate) fn say_target(&mut self, target: &'static str) {
        self.requests.target = Some(target);
        self.host.runner_mut().set_module_target(target);
    }

    /// The extensions this host's implementations answer: `real` as in
    /// production, `under` told they run under the agent.
    pub(crate) fn bind_modules(&mut self, real: Vec<String>, under: Vec<String>) {
        fn names(v: &[String]) -> Vec<&str> {
            v.iter().map(String::as_str).collect()
        }
        (self.host.runner_mut()).bind_extensions(&names(&real), &names(&under));
        self.requests.bound = Some((real, under));
    }

    /// A replacement runner (a reload, an activated update) is given what
    /// the last one had: the native slot's handler, which wakes the new
    /// executor, the target and the bound extensions. The package instances
    /// already made announce into its slot.
    pub(super) fn modules_replaced(&mut self) {
        if std::mem::take(&mut self.requests.handling) {
            self.handle_modules();
        }
        let native = self.host.runner().native_slot();
        self.requests.packages.slot(native);
        if let Some(target) = self.requests.target {
            self.host.runner_mut().set_module_target(target);
        }
        if let Some((real, under)) = self.requests.bound.take() {
            self.bind_modules(real, under);
        }
    }

    /// The session ends: each package instance's `destroy`.
    pub fn end_packages(&mut self) {
        self.requests.packages.destroy();
        self.package_lines();
    }

    /// The native slot's one handler: every module call queued, with its
    /// reply, for the loop's turn (`modules_in`), and the loop woken.
    fn handle_modules(&mut self) {
        if std::mem::replace(&mut self.requests.handling, true) {
            return;
        }
        self.install_shell_handlers();
    }

    pub(crate) fn install_shell_handlers(&self) {
        let (inbox, wake) = (self.requests.inbox.clone(), self.executor.waker());
        let handler: exact_runner::NativeHandler = std::sync::Arc::new(move |body, reply| {
            inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((body, reply));
            wake();
        });
        let slot = self.host.runner().native_slot();
        #[cfg(target_os = "android")]
        install_android_handlers(
            &slot,
            &handler,
            self.requests.app_module.hosts(),
            self.requests.app_module.call(),
        );
        slot.host_packages(Some(handler));
    }

    /// The module calls handed over since the last turn: a composed
    /// package's, called now; a shell's, queued for it, each answered by its
    /// id (`answer_request`); any other, `NotSupportedError`.
    pub(super) fn modules_in(&mut self) {
        for source in self.requests.packages.take_pictures() {
            self.picture_changed(&source, false);
        }
        let ready = self.requests.packages.take_ready();
        let calls = std::mem::take(
            &mut *self
                .requests
                .inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        if calls.is_empty() && ready.is_empty() {
            return;
        }
        let mut queued = false;
        let wake = self.executor.waker();
        for (body, reply) in calls {
            let extension = packages::extension_of(&body).unwrap_or_default();
            if self.requests.packages.serves(&extension) {
                crate::desktop::surface(self.viewport, self.brush.scale, self.pointer);
                let now = self.host.now();
                (self.requests.packages).dispatch(&body, reply, now, &wake);
            } else if self.requests.shell {
                let id = self.queue(Request::Module(String::from_utf8_lossy(&body).into_owned()));
                self.requests.modules.insert(id, reply);
                if packages::told(&body) {
                    self.requests.tells.insert(id);
                }
                queued = true;
            } else {
                crate::package::Reply::new(reply).error("NotSupportedError", None);
            }
        }
        if !ready.is_empty() {
            crate::desktop::surface(self.viewport, self.brush.scale, self.pointer);
            let now = self.host.now();
            self.requests.packages.dispatch_admitted(ready, now, &wake);
        }
        self.package_lines();
        if queued {
            self.executor.notify();
        }
    }

    /// The packages' journal lines, into the journal.
    fn package_lines(&mut self) {
        for line in self.requests.packages.take_lines() {
            self.host.log(line);
        }
    }

    /// Whether a shell takes requests.
    pub(crate) fn has_shell(&self) -> bool {
        self.requests.shell
    }

    pub(super) fn queue(&mut self, request: Request) -> u32 {
        self.requests.last += 1;
        let id = self.requests.last;
        if *LOG {
            match &request {
                Request::Auth(..) => eprintln!("exact: request {id}: Auth"),
                // Its picture is words by the hundred: what it is, not that.
                Request::Surface(s) => eprintln!(
                    "exact: request {id}: Surface {} {:?} {:?}, {} words",
                    s.serial,
                    s.kind,
                    s.frame,
                    s.stream.len()
                ),
                request => eprintln!("exact: request {id}: {request:?}"),
            }
        }
        self.requests.queued.push((id, request));
        id
    }

    /// Ask the shell for `request`: queued, and the shell woken by the wake
    /// it listens to for the executor's replies, whether or not a frame
    /// follows. Its id, which an answer names.
    pub(crate) fn request(&mut self, request: Request) -> u32 {
        let id = self.queue(request);
        self.executor.notify();
        id
    }

    pub(super) fn open_auth(&mut self, ticket: u64, session: exact_runner::auth::Session) {
        if session.ephemeral {
            exact_runner::auth::settle(
                self.host.runner_mut(),
                ticket,
                501,
                "ephemeral auth sessions are not supported by this Android build",
            );
            return;
        }
        let id = self.request(Request::Auth(
            session.url,
            session.callback,
            session.state,
            session.logout,
        ));
        self.requests.waiting.insert(
            id,
            Waiting::Auth {
                ticket,
                opened: false,
            },
        );
    }

    fn end_auth(&mut self) {
        exact_runner::auth::forgotten(self.host.runner_mut());
        let pending: Vec<(u32, u64)> = self
            .requests
            .waiting
            .iter()
            .filter_map(|(id, waiting)| {
                if let Waiting::Auth { ticket, .. } = waiting {
                    Some((*id, *ticket))
                } else {
                    None
                }
            })
            .collect();
        let ended: Vec<u32> = pending
            .into_iter()
            .filter_map(|(id, ticket)| {
                (!self.host.runner().holds(ticket)
                    || self.host.runner_mut().auth_mut().live(ticket).is_none())
                .then_some(id)
            })
            .collect();
        for id in ended {
            self.end_auth_wait(id);
        }
    }

    fn end_auth_wait(&mut self, id: u32) {
        self.requests.waiting.remove(&id);
        self.requests.queued.retain(|(queued, _)| *queued != id);
        self.queue(Request::AuthEnd(id));
    }

    /// Runner tickets restart on reload; reader ids belong to the presenter.
    pub(super) fn auth_replaced(&mut self) {
        let ids: Vec<u32> = self
            .requests
            .waiting
            .iter()
            .filter_map(|(id, waiting)| matches!(waiting, Waiting::Auth { .. }).then_some(*id))
            .collect();
        for id in ids {
            self.end_auth_wait(id);
        }
    }

    /// Tell the shell what changed in the app's state. The shell calls this
    /// as it takes its requests, so these statements need no wake.
    pub fn tell_shell(&mut self) {
        if !self.requests.shell {
            return;
        }
        self.end_auth();
        // The top layer first: a surface that closes here changes Back.
        self.tell_surface();
        for (surface, json) in self.surfaces.haptics.take_queued() {
            self.queue(Request::SurfaceHaptic(surface, json));
        }
        let epoch = self.host.kernel().epoch();
        if self.requests.back_epoch != Some(epoch) {
            self.requests.back_epoch = Some(epoch);
            if self.requests.hosted_back.is_some() {
                self.update_hosted_back();
            } else {
                let goes = self.back_goes();
                if self.requests.back != Some(goes) {
                    self.requests.back = Some(goes);
                    self.queue(Request::Back(goes));
                }
            }
        }
        let keyboard = (self.editing(), self.hosted_focus());
        if self.requests.keyboard != Some(keyboard) {
            self.requests.keyboard = Some(keyboard);
            self.queue(Request::Keyboard(keyboard.0, keyboard.1));
        }
        let pad_input = self.pad_target().is_some();
        if self.requests.pad_input != Some(pad_input) {
            self.requests.pad_input = Some(pad_input);
            self.queue(Request::PadInput(pad_input));
        }
        if let Some(held) = self.wakelock_moved() {
            self.queue(Request::KeepScreenOn(held));
        }
        if let Some(session) = self.orientation_moved() {
            self.queue(Request::Orientation(session));
        }
        if self.requests.window_title.update(self.host.runner()) {
            let title = self.requests.window_title.authored().map(str::to_owned);
            self.queue(Request::WindowTitle(title));
        }
        // A package view's displayed state, by the same rule, now the bars'
        // covers are set (LLP 1133.008 D8 item 2).
        self.host.runner_mut().report_views();
    }

    /// Whether a displayed element holds the wake lock (`exact_runner::wakelock`,
    /// read again only after a commit), when that is not what was last read.
    fn wakelock_moved(&mut self) -> Option<bool> {
        let epoch = self.host.kernel().epoch();
        if self.requests.wakelock_epoch == Some(epoch) {
            return None;
        }
        self.requests.wakelock_epoch = Some(epoch);
        let held = !exact_runner::wakelock::holders(self.host.runner()).is_empty();
        // Untold is off, as a new reader's view is (`keepScreenOn` false).
        (self.requests.wakelock.unwrap_or(false) != held).then(|| {
            self.requests.wakelock = Some(held);
            held
        })
    }

    /// A host with no shell (desktop Linux, Windows, a headless run) keeps no
    /// display awake: the first time an element holds the wake lock, the
    /// journal says so (LLP 1125 D11). Asked as a loop's turn runs its
    /// commands (`run_commands`), which Android's reader serves before.
    pub(super) fn wakelock_unavailable(&mut self) {
        if self.requests.shell || self.requests.wakelock_said || self.wakelock_moved() != Some(true)
        {
            return;
        }
        self.requests.wakelock_said = true;
        self.host
            .log("wakelock: unavailable: this host keeps no display awake");
    }

    /// The session's orientation lock (`exact_runner::orientation`, read
    /// again only after a commit), when it is not what the shell was last
    /// told; untold is none, as a new reader's activity has the manifest's.
    /// Reading it journals a conflict or a lock in a top-layer box.
    fn orientation_moved(&mut self) -> Option<Session> {
        let epoch = self.host.kernel().epoch();
        if self.requests.orientation_epoch == Some(epoch) {
            return None;
        }
        self.requests.orientation_epoch = Some(epoch);
        let session = self.host.runner_mut().orientation_session();
        let told = self.requests.orientation.as_ref().unwrap_or(&Session::None);
        (*told != session).then(|| {
            self.requests.orientation = Some(session.clone());
            session
        })
    }

    /// A host with no shell (desktop Linux, a headless run) has no screen
    /// orientation to lock (LLP 1133.029 D12): the first time a lock is
    /// held, the journal says so, and `state.orientationlock.applied` reads
    /// "unavailable". The Windows host applies the lock itself
    /// ([`Presenter::orientation_lock`]).
    pub(super) fn orientation_unavailable(&mut self) {
        if self.requests.shell || cfg!(windows) {
            return;
        }
        let held = self.orientation_moved().is_some_and(|s| s.lock().is_some());
        if held && !self.requests.orientation_said {
            self.requests.orientation_said = true;
            self.host
                .log("orientationlock: this host has no screen orientation");
        }
    }

    /// The session's orientation lock when it changed since the last call,
    /// for a host that applies it itself (Windows, LLP 1133.029 D8).
    pub fn orientation_lock(&mut self) -> Option<Session> {
        self.orientation_moved()
    }

    /// What the host applied (LLP 1133.029 §8), JSON, and whether its
    /// resolution found a conflict: `state.orientationlock.applied`.
    pub fn orientation_applied(&mut self, applied: String, conflict: bool) {
        self.host
            .runner_mut()
            .set_orientation_applied(applied, conflict);
    }

    /// Another host took over (`Presenter::replaced`), or the top layer
    /// opened or closed: the kernel may have the epoch the holds while
    /// displayed were last read at, so they are read again; what the shell
    /// was told stands.
    pub(super) fn holds_changed(&mut self) {
        self.requests.wakelock_epoch = None;
        self.requests.orientation_epoch = None;
    }

    /// Whether Back has somewhere to go may have changed with no commit (a
    /// surface of the top layer opened or closed): it is read again.
    pub(super) fn back_changed(&mut self) {
        self.update_hosted_back();
        self.requests.back_epoch = None;
    }

    /// The shell's own idea of the keyboard may no longer be what it was
    /// told (a hosted field's view took a focus this presenter refused):
    /// it is told again, and woken for it.
    pub(super) fn keyboard_changed(&mut self) {
        self.requests.keyboard = None;
        self.executor.notify();
    }

    /// Whether an editable text field holds the focus: 0 none, 1 an
    /// `input`, 3 a `textarea` (the keyboard then offers a newline and not
    /// a submit).
    fn editing(&self) -> u32 {
        let field = self
            .focus
            .and_then(|id| self.host.kernel().node(id))
            .filter(|n| {
                n.node_type == NodeType::TextInput
                    && n.props.bool(PropId::Editable) != Some(false)
                    && n.props.bool(PropId::Disabled) != Some(true)
            });
        match field {
            None => 0,
            Some(n) if n.props.str(PropId::SemanticTag) == Some("textarea") => 3,
            Some(_) => 1,
        }
    }

    /// Whether a shell takes this presenter's requests ([`Self::serve_requests`]).
    pub(crate) fn serves_requests(&self) -> bool {
        self.requests.shell
    }

    pub(crate) fn reader_requests_pending(&self) -> bool {
        !self.requests.queued.is_empty()
    }

    /// The requests queued since the shell last took them, each once, as
    /// words: for each its kind, its id, the count of words that follow,
    /// and those words. `None` when nothing is queued.
    pub fn take_requests(&mut self) -> Option<Vec<i32>> {
        if self.requests.queued.is_empty() {
            return None;
        }
        let mut words = Vec::new();
        for (id, request) in std::mem::take(&mut self.requests.queued) {
            encode(id, &request, &mut words);
        }
        Some(words)
    }

    /// Reject a module request. The package protocol reads the error record and
    /// `native.later` rejects on the HTTP status, as on Apple.
    pub(crate) fn refuse_module(&mut self, id: u32, error: &str, message: Option<&str>) {
        if let Some(reply) = self.requests.modules.remove(&id) {
            self.requests.tells.remove(&id);
            reply.send(exact_runner::Outcome::module_refusal(error, message));
        } else {
            self.picture_answered(id, Err(error.to_owned()));
        }
    }

    /// The shell's answer to request `id`, or its cancellation (`None`);
    /// whether a request waited under that id. An answer to an id that
    /// waits for none (answered already, or never asked) changes nothing.
    pub fn answer_request(&mut self, id: u32, answer: Option<&str>) -> bool {
        if *LOG {
            eprintln!("exact: answer {id}: {answer:?}");
        }
        if let Some(reply) = self.requests.modules.remove(&id) {
            self.requests.tells.remove(&id);
            reply.send(match answer {
                Some(json) => exact_runner::Outcome::Response(exact_runner::Response {
                    status: 200,
                    headers: Vec::new(),
                    body: json.as_bytes().to_vec(),
                }),
                None => exact_runner::Outcome::Failed {
                    kind: exact_runner::FailureKind::Aborted,
                    message: "the reader's extension did not answer".into(),
                },
            });
            return true;
        }
        if answer == Some("opened") {
            if let Some(Waiting::Auth { opened, .. }) = self.requests.waiting.get_mut(&id) {
                *opened = true;
                return true;
            }
        }
        if self.requests.importing.contains(&id)
            || matches!(self.requests.waiting.get(&id), Some(Waiting::Export(_)))
        {
            return false;
        }
        if matches!(self.requests.waiting.get(&id), Some(Waiting::Files(_)))
            && answer == Some("file picker: photo picker unavailable; using document picker")
        {
            self.host.log(answer.unwrap());
            return true;
        }
        let Some(waiting) = self.requests.waiting.remove(&id) else {
            return false;
        };
        match waiting {
            Waiting::Open { element, scheme } => {
                let opened = answer == Some("opened");
                if !opened {
                    self.host.log(format!(
                        "openURL {scheme}: the system could not open the URL"
                    ));
                }
                self.answer_open(element.as_deref(), opened);
            }
            // The outcome is a journal line, as on every host (LLP 1069.003 D2).
            Waiting::Share => self.host.log(match answer {
                Some("shared") => "share: shared".to_string(),
                None | Some("dismissed") => "share: dismissed".to_string(),
                Some(reason) => format!("share: refused: {reason}"),
            }),
            // Outcome is a journal line (LLP 1069.012 D2).
            Waiting::ShowFile => self.host.log(match answer {
                Some("opened") => "showFile: opened".to_string(),
                Some("closed") => "showFile: closed".to_string(),
                None | Some("dismissed") => "showFile: dismissed".to_string(),
                Some(reason) => format!("showFile: refused: {reason}"),
            }),
            // A choice is the person's, as a select's row is: `input`, then
            // `change`. A dismissed picker changes nothing.
            Waiting::Pick(node) => match answer {
                // The control may have become one a person cannot change
                // while its picker was up.
                Some(_) if self.pickable(node).is_none() => self
                    .host
                    .log(format!("picker: {node} no longer takes a choice")),
                Some(value) => {
                    if let Err(e) = self.set_control_value(node, value) {
                        self.host.log(format!("picker: {e}"));
                    }
                }
                None => self.host.log(format!("picker: dismissed for {node}")),
            },
            Waiting::Picture(ticket) => self.picture_cancelled(ticket, answer),
            Waiting::Auth { ticket, .. } => {
                let (status, message) = match answer {
                    Some("unavailable") => (501, "no system browser on this host"),
                    Some("failed") => (502, "the browser could not open"),
                    _ => (499, "cancelled"),
                };
                if self.host.runner().holds(ticket) {
                    exact_runner::auth::complete(
                        self.host.runner_mut(),
                        ticket,
                        Err((status, message)),
                    );
                }
            }
            Waiting::Files(view) => self.files_chosen(id, view, answer),
            Waiting::Export(_) => unreachable!("exports complete on their worker"),
            Waiting::FileDialog(waiting) => {
                self.finish_file_dialog(id, waiting, super::file_dialog::Outcome::Cancelled)
            }
        }
        true
    }

    /// The shell was made again (`reader_replaced`): it is told the app's
    /// state anew, and what the last one was asked and never answered is
    /// cancelled, since nothing will answer it. Auth waits acknowledged by the
    /// reader belong to the process and survive reader recreation. A picker
    /// belongs to the activity, which answers it as it closes (`Requests.destroy`);
    /// a reader made again over the same activity leaves it up.
    /// File pickers use the process-owned activity-result callback across recreation.
    /// A URL is answered by the main thread, even with the activity detached.
    pub(super) fn requests_reset(&mut self) {
        (self.requests.back, self.requests.back_epoch) = (None, None);
        self.requests.keyboard = None;
        (self.requests.wakelock, self.requests.wakelock_epoch) = (None, None);
        (self.requests.orientation, self.requests.orientation_epoch) = (None, None);
        self.requests.pad_input = None;
        self.requests.window_title = WindowTitle::default();
        let waiting: Vec<u32> = (self.requests.waiting.iter())
            .filter(|(_, w)| {
                !matches!(
                    w,
                    Waiting::Open { .. }
                        | Waiting::Pick(_)
                        | Waiting::Files(_)
                        | Waiting::Export(_)
                        | Waiting::Auth { opened: true, .. }
                )
            })
            .map(|(id, _)| *id)
            .collect();
        for id in waiting {
            let auth = matches!(self.requests.waiting.get(&id), Some(Waiting::Auth { .. }));
            self.answer_request(id, None);
            if auth {
                self.end_auth_wait(id);
            }
        }
    }

    /// Views a commit renewed (LLP 1078): one whose picker is up is another
    /// item now, so that picker's answer is not its (a list's row given
    /// another item while it was up).
    pub(crate) fn picks_renewed(&mut self, renewed: &[ViewId]) {
        self.drop_picks(|node| renewed.contains(&node));
        // And one held for the agent.
        let kinds = ["date", "time", "datetime-local", "pick"];
        self.host.runner_mut().retire_holds_on(renewed, &kinds);
    }

    /// A new runner (`replaced`) numbers its views from the start again, so
    /// no node of its tree is the one a picker that is up was opened for.
    pub(super) fn picks_replaced(&mut self) {
        self.drop_picks(|_| true);
    }

    fn drop_picks(&mut self, stale: impl Fn(ViewId) -> bool) {
        self.requests.waiting.retain(|_, waiting| {
            if let Waiting::FileDialog(waiting) = waiting {
                return !waiting.view.is_some_and(&stale);
            }
            if let Waiting::Files(view) | Waiting::Export(view) = waiting {
                if view.is_some_and(&stale) {
                    *view = None;
                }
            }
            true
        });
        let picks: Vec<(u32, ViewId)> = (self.requests.waiting.iter())
            .filter_map(|(id, w)| match w {
                Waiting::Pick(node) if stale(*node) => Some((*id, *node)),
                _ => None,
            })
            .collect();
        for (id, node) in picks {
            self.requests.waiting.remove(&id);
            self.host.log(format!(
                "picker: {node} was made again; its answer is dropped"
            ));
        }
        // And a portal's pick, answered yet or not.
        let mut asks = self.portal.lock().unwrap_or_else(|e| e.into_inner());
        let (dropped, kept) = std::mem::take(&mut asks.wanted)
            .into_iter()
            .partition::<Vec<_>, _>(|(_, node)| stale(*node));
        asks.wanted = kept;
        drop(asks);
        for (_, node) in dropped {
            self.host.log(format!(
                "picker: {node} was made again; its answer is dropped"
            ));
        }
    }

    /// `id`'s kind, where it is a date or time control a person can change:
    /// not disabled, not read-only.
    fn pickable(&self, id: ViewId) -> Option<&'static str> {
        let node = self.host.kernel().node(id)?;
        if node.props.bool(PropId::Disabled) == Some(true)
            || node.props.bool(PropId::Editable) == Some(false)
        {
            return None;
        }
        match exact_kernel::ControlKind::of(node.node_type, node.props)? {
            exact_kernel::ControlKind::Date => Some("date"),
            exact_kernel::ControlKind::Time => Some("time"),
            exact_kernel::ControlKind::DateTimeLocal => Some("datetime-local"),
            _ => None,
        }
    }

    /// What the reader's hatches heard since it last took its requests.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn tell_reader_hatches(&mut self) {
        if let Some(words) = crate::hatches::reader::take() {
            self.queue(Request::Hatch(words));
        }
    }

    /// A press on a date or time control where a shell takes requests: its
    /// picker, with what the control shows now (the person's choice while
    /// the bound value is the one it was made at, else the bound value).
    /// A read-only control opens none, and one whose picker is up opens no
    /// second.
    pub(super) fn pick(&mut self, id: ViewId) {
        let Some(kind) = self.pickable(id) else {
            return;
        };
        if (self.requests.waiting.values()).any(|w| matches!(w, Waiting::Pick(n) if *n == id)) {
            return;
        }
        let Some(node) = self.host.kernel().node(id) else {
            return;
        };
        let text = |prop| node.props.str(prop).unwrap_or_default().to_owned();
        let value = crate::paint::control::choice(&node, self.chosen.get(&id))
            .map(str::to_owned)
            .unwrap_or_else(|| text(PropId::Value));
        let pick = Pick {
            node: id,
            kind,
            value,
            min: text(PropId::Min),
            max: text(PropId::Max),
            step: text(PropId::Step),
            accent: crate::paint::control::accent(&node, self.dark_at(id)),
            dark: self.scheme_of(id).or(self.scheme.0),
        };
        // Under the agent the picker is held for it, on every host (LLP
        // 1069.007 D4): `type @date 2026-10-23`, `tap @date clear` or
        // `tap @date cancel` answer it, by the control's kind.
        if self.agent {
            let held = (self.host.runner().device_holds().iter())
                .any(|h| h.node == Some(id) && h.capability == kind);
            if !held {
                let args = serde_json::json!({
                    "value": pick.value, "min": pick.min, "max": pick.max, "step": pick.step,
                });
                (self.host.runner_mut()).hold(kind, Some(id), &args.to_string(), &["clear"], true);
                self.dirty = true;
            }
            return;
        }
        let request = self.request(Request::Pick(pick));
        self.requests.waiting.insert(request, Waiting::Pick(id));
    }

    /// The agent's answer to a held date or time picker, after the runner
    /// consumed it: the value typed, empty for `clear`, nothing for
    /// `cancel`. It lands as a person's choice does.
    pub(crate) fn answer_date(&mut self, request: &str, reply: &str) {
        let r: serde_json::Value = serde_json::from_str(reply).unwrap_or_default();
        let kind = r["capability"].as_str().unwrap_or_default();
        if !matches!(kind, "date" | "time" | "datetime-local") {
            return;
        }
        let Some(node) = r["node"].as_u64().map(|n| n as ViewId) else {
            return;
        };
        let q: serde_json::Value = serde_json::from_str(request).unwrap_or_default();
        let value = match r["answered"].as_str() {
            Some("cancel") => {
                self.host.log(format!("picker: dismissed for {node}"));
                return;
            }
            Some("clear") => "",
            _ => q["text"].as_str().unwrap_or_default().trim(),
        };
        if self.pickable(node) != Some(kind) {
            self.host
                .log(format!("picker: {node} no longer takes a choice"));
        } else if let Err(e) = self.set_control_value(node, value) {
            self.host.log(format!("picker: {e}"));
        }
    }

    /// `haptic(kind)`, and a pressable's `-exact-press-haptic`: the shell
    /// plays it. Desktop Linux has no haptic engine (LLP 1077 D14), so
    /// there is nothing to feel there.
    pub(crate) fn haptic(&mut self, kind: &str) {
        if !self.requests.shell {
            return;
        }
        match Haptic::named(kind) {
            Some(haptic) => {
                self.request(Request::Haptic(haptic));
            }
            None => self
                .host
                .log(format!("haptic {kind:?} is not one this platform plays")),
        }
    }

    /// A pointer pressed `id` (LLP 1077 D14): its `-exact-press-haptic`
    /// plays at the press, host-owned as `-exact-press-scale` is, with no
    /// commit.
    pub(super) fn press_haptic(&mut self, id: ViewId) {
        if !self.requests.shell {
            return;
        }
        let kind = self.host.kernel().node(id).map(|n| n.style.press_haptic);
        if let Some(haptic) = kind.and_then(Haptic::pressed) {
            self.request(Request::Haptic(haptic));
        }
    }

    /// `copyText(text)` on a host whose shell has a clipboard.
    pub(super) fn copy_text(&mut self, args: &[exact_plan::Value]) {
        match args {
            [text] if text.is_str() => {
                if let Some(clipboard) = &mut self.clipboard {
                    if let Err(error) = clipboard.write_text(text.text()) {
                        self.host.log(error);
                    }
                } else {
                    self.request(Request::Copy(text.text().to_string()));
                }
            }
            _ => self.host.log("copyText requires one string"),
        }
    }

    /// `share(…)`: the runner's rule, then the shell's sheet where there
    /// is one. Its outcome arrives by the request's id. The Android reader
    /// gives the sheet `app:/` files as content URIs of its own provider
    /// (LLP 1094.000 D7); it draws no element's picture (LLP 1125 D12).
    pub(super) fn share(&mut self, args: &[exact_plan::Value], source: Option<ViewId>) {
        let share = Share::from_args(args);
        let (agent, shell) = (self.agent, self.requests.shell);
        // What the sheet takes is what `exactPage()` says it does (the reader's boot, `canvas/boot.rs`).
        let page = self.host.runner().page();
        let reach = exact_runner::share::Reach {
            sheet: shell,
            files: (shell && !page.can_share_files)
                .then_some("files are not carried to this host's share sheet"),
            pictures: (shell && !page.can_share_pictures)
                .then_some("a picture of an element is not carried to Android's share sheet yet"),
        };
        let runner = self.host.runner_mut();
        if let exact_runner::share::Arm::Present(share, _) =
            exact_runner::share::arm(runner, share, source, agent, reach)
        {
            let id = self.request(Request::Share(share));
            self.requests.waiting.insert(id, Waiting::Share);
        }
    }

    /// `showFile(path, title=)` (LLP 1069.012): Android shell `ACTION_VIEW` via
    /// `Files`, desktop carrier viewer (Windows), or `unavailable` on Linux.
    pub(super) fn show_file(&mut self, args: &[exact_plan::Value], source: Option<ViewId>) {
        let req = exact_runner::show_file::ShowFile::from_args(args);
        let (agent, shell) = (self.agent, self.requests.shell);
        let available = shell || self.file_viewer.is_some();
        let runner = self.host.runner_mut();
        if let exact_runner::show_file::Arm::Present(show) =
            exact_runner::show_file::arm(runner, req, source, agent, available)
        {
            if shell {
                let id = self.request(Request::ShowFile(show));
                self.requests.waiting.insert(id, Waiting::ShowFile);
            } else if let Some(viewer) = self.file_viewer.take() {
                let roots = self.host.app_roots();
                let grants = self.host.grants();
                let outcome = viewer(&show.path, &show.title, roots.as_ref(), &grants);
                self.file_viewer = Some(viewer);
                match outcome {
                    Ok(()) => self.host.log("showFile: opened"),
                    Err(reason) => self.host.log(format!("showFile: refused: {reason}")),
                }
            }
        }
    }

    /// A capability this channel does not carry yet (notifications, the
    /// pickers), after the runner refused it as unavailable: on a host with
    /// a shell the journal says the channel exists and what is missing is
    /// its request, so the refusal does not read as "this platform has none".
    pub(super) fn not_carried(&mut self, what: &str, reason: &str) {
        if self.requests.shell && reason == "unavailable" {
            self.host.log(format!(
                "{what}: the host's channel to the platform (LLP 1115.001 D5) does not carry it yet"
            ));
        }
    }
}

#[path = "pictures.rs"]
mod pictures;
#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "wakelock_tests.rs"]
mod wakelock_tests;
