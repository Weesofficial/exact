//! Drags out of the window (LLP 1094.000 D13). The listening thread holds
//! its own pointer on each seat and hands the window each button with its
//! seat and serial, which winit's events lack and Wayland's `start_drag`
//! needs; a lift names its press by them, and the listener starts the drag
//! only while that press is still the seat's grab. The drag is a copy-only
//! data source whose text and link are ready at the lift, sent without
//! blocking in the listener's loop, with the node's picture as its icon.
//! Its files go as copies made at the first request for a file type
//! (`staging.rs`), as a URI list and, while the document portal serves,
//! as the portal's file transfer key. Its formatted text goes as
//! `text/html` (LLP 1094.000 D19), made when a target asks for it, each
//! picture the `file:` URI of a copy made then.

use super::received::KEYS;
use super::staging::Staging;
use super::{nonblocking, Command, Heard, Listener};
use exact_painted::file_transfer::{Portal, Transfer};
use exact_painted::presenter::drag_out::{DragFile, Lift, LiftPicture, Lifter, Offers};
use smithay_client_toolkit::reexports::client::{
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_data_device_manager::DndAction,
        wl_data_source::{self, WlDataSource},
        wl_keyboard::{self, WlKeyboard},
        wl_pointer::{self, WlPointer},
        wl_seat::{self, WlSeat},
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
};
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use std::cell::{Cell, RefCell};
use std::io::{ErrorKind, PipeWriter, Read, Write};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The types a lift offers its text as: UTF-8 by name, then X11's name for
/// it. Bare `text/plain` names no charset, and GTK 3 reads it as Latin-1.
pub(super) const TEXTS: [&str; 2] = ["text/plain;charset=utf-8", "UTF8_STRING"];
/// The URI list a lift offers its files, then its link, as (RFC 2483).
pub(super) const URI_LIST: &str = "text/uri-list";
/// Mozilla's titled link, the form Firefox and Chromium read a link in.
pub(super) const MOZ_URL: &str = "text/x-moz-url";
/// The formatted text's type (LLP 1094.000 D19).
pub(super) const HTML: &str = "text/html";
/// What the window's drags offer of D1's values.
pub(super) const OFFERS: Offers = Offers {
    text: true,
    url: true,
    files: true,
    html: true,
};
/// How long after a target asks for a type its bytes may take to go: a
/// target that stops reading then gets no more.
const DEADLINE: Duration = Duration::from_secs(10);
/// The left button's code (Linux's `BTN_LEFT`).
const LEFT: u32 = 0x110;

/// A press the listener heard: its seat, by the seat's global name, and
/// its serial.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::window) struct Press {
    pub(in crate::window) seat: u32,
    pub(in crate::window) serial: u32,
}

/// The event loop's side of lifts: the window's left press while it alone
/// is held, which the window keeps, and a lift the presenter made, waiting
/// to go to the listener.
#[derive(Default)]
pub(super) struct Lifts {
    held: Rc<Cell<Option<Press>>>,
    lifted: Rc<RefCell<Option<(Press, Lift)>>>,
}

impl Lifts {
    /// The cell the window keeps its held left press in.
    pub(super) fn held(&self) -> Rc<Cell<Option<Press>>> {
        self.held.clone()
    }

    /// The presenter's lifter: it takes a lift while the window holds the
    /// left button alone, and keeps it for `take`.
    pub(super) fn lifter(&self) -> Lifter {
        let (held, lifted) = (self.held.clone(), self.lifted.clone());
        Lifter {
            offers: OFFERS,
            lift: Box::new(move |lift| {
                let Some(press) = held.get() else {
                    return false;
                };
                *lifted.borrow_mut() = Some((press, lift));
                true
            }),
        }
    }

    /// The lift waiting to go, as the listener's command.
    pub(super) fn take(&self) -> Option<Command> {
        let (press, lift) = self.lifted.borrow_mut().take()?;
        let mut offers: Vec<(&'static str, Arc<[u8]>)> = Vec::new();
        // The formatted text's pictures are the drag's files, or its pictures while it has none
        let html = (!lift.html.is_empty()).then(|| lift.html.clone());
        let listed = !lift.files.is_empty();
        let copied = if listed {
            lift.files
        } else if html.is_some() {
            let own = |entry: &str| entry.rsplit('/').next().unwrap_or(entry).to_string();
            (lift.pictures.iter())
                .map(|entry| DragFile {
                    entry: entry.clone(),
                    name: own(entry),
                })
                .collect()
        } else {
            Vec::new()
        };
        if let Some(html) = html.as_ref().filter(|_| copied.is_empty()) {
            let page = exact_painted::drag_formats::page_lengths(html);
            offers.push((HTML, ascii(&page).into_bytes().into()));
        }
        let files = (!copied.is_empty()).then(|| Files {
            staging: Staging::new(copied, lift.assets, lift.app),
            link: lift.url.clone(),
            listed,
            html,
        });
        // With files, the URI list waits for their copies
        if !lift.url.is_empty() && !files.as_ref().is_some_and(|f| f.listed) {
            offers.push((
                URI_LIST,
                uri_list(&[] as &[&Path], &lift.url).into_bytes().into(),
            ));
        }
        if !lift.url.is_empty() {
            offers.push((MOZ_URL, moz_url(&lift.url).into()));
        }
        if !lift.text.is_empty() {
            let text: Arc<[u8]> = lift.text.as_bytes().into();
            offers.extend(TEXTS.map(|mime| (mime, text.clone())));
        }
        let icon = lift
            .picture
            .as_ref()
            .map(|picture| Icon::of(picture, lift.hotspot));
        Some(Command::Lift {
            press,
            lift: lift.id,
            offers,
            files,
            icon,
        })
    }
}

/// A lift's files: their copies, made at the first request for a file type,
/// and the link the URI list holds after them; or the formatted text's
/// pictures alone, which no URI list names (`listed`), copied at the first
/// request for `text/html`.
pub(super) struct Files {
    staging: Arc<Staging>,
    link: String,
    listed: bool,
    /// The formatted text, written when its pictures' copies are made.
    html: Option<String>,
}

/// Which of the lifts whose own types are `owns` an offer of `types` is:
/// none for another client's drag, or another lift's.
fn offered<'a>(mut owns: impl Iterator<Item = &'a str>, types: &[String]) -> Option<usize> {
    owns.position(|own| types.iter().any(|t| t == own))
}

/// A lift's own type, unique in the process and among processes: the app's
/// own drop side knows its lift's offer by it, as `enter` names no source.
fn own_type() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("application/x-exact-lift-{}-{next}", std::process::id())
}

/// `url` as `text/x-moz-url`: UTF-16 in the host's byte order with no byte
/// order mark, as Firefox writes it, the URL then a line break then a title.
/// The title is the URL, since some Chromium builds read a link only from
/// two lines that both hold something.
pub(super) fn moz_url(url: &str) -> Vec<u8> {
    format!("{url}\n{url}")
        .encode_utf16()
        .flat_map(u16::to_ne_bytes)
        .collect()
}

/// The URI list of `files`, then `url`: each file a `file:` URI with no
/// host (RFC 8089), its path's bytes percent-encoded but for RFC 3986's
/// unreserved characters and `/`, each line ended by CRLF.
pub(super) fn uri_list(files: &[impl AsRef<Path>], url: &str) -> String {
    let mut list = String::new();
    for file in files {
        list.push_str("file://");
        for &b in file.as_ref().as_os_str().as_bytes() {
            if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
                list.push(b as char);
            } else {
                list.push_str(&format!("%{b:02X}"));
            }
        }
        list.push_str("\r\n");
    }
    if !url.is_empty() {
        list.push_str(url);
        list.push_str("\r\n");
    }
    list
}

/// The formatted text with each picture's `src` the `file:` URI of its copy,
/// a picture whose copy was not made left out, and every character outside
/// ASCII a numeric character reference, so no target's guess of a charset
/// matters (D19). The canonical form quotes and escapes each `src`.
pub(super) fn linked_html(html: &str, copies: &super::staging::Copies) -> String {
    let linked = exact_painted::drag_formats::link_pictures(html, &mut |entry| {
        copies
            .path_of(entry)
            .map(|path| uri_list(&[path], "").trim_end().to_string())
    });
    ascii(&exact_painted::drag_formats::page_lengths(&linked))
}

/// `html` with every character outside ASCII a numeric character reference.
pub(super) fn ascii(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    for c in html.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            out.push_str(&format!("&#{};", u32::from(c)));
        }
    }
    out
}

/// A line for the app's journal through `proxy`, from any thread.
pub(super) fn journal_to(
    proxy: winit::event_loop::EventLoopProxy<super::super::Event>,
) -> impl Fn(String) + Send + 'static {
    move |line| {
        let _ = proxy.send_event(super::super::Event::Drag(Heard::Journal(line)));
    }
}

/// Register a drag's copies with the portal for a target that asked for
/// its key at `requested`, once they are made, all within 10 seconds of the
/// later of the request and the copies' end ([`due`]): the transfer, or
/// none, goes to `answer`, then a byte to `made`. A transfer the listener no
/// longer waits for is stopped.
fn register(
    staging: &Staging,
    requested: Instant,
    answer: &Mutex<Registration>,
    made: &PipeWriter,
    journal: &dyn Fn(String),
) {
    let (copies, at) = staging.wait();
    let portal = Portal::session();
    let key = match copies.len() {
        0 => None,
        count => portal
            .send(count, |n| copies.open(n), due(requested, at))
            .inspect_err(|e| {
                journal(format!(
                    "drag: the document portal did not take its files: {e}"
                ))
            })
            .ok(),
    };
    let mut registration = answer.lock().unwrap_or_else(|e| e.into_inner());
    match (&*registration, key) {
        (Registration::Abandoned, Some(transfer)) => {
            drop(registration);
            portal.stop(&transfer);
        }
        (Registration::Abandoned, None) => {}
        (_, transfer) => *registration = Registration::Answered(transfer),
    }
    let _ = (&*made).write(&[1]);
}

/// The key requests the listener holds: each target's pipe, kept here so
/// that it closes by its deadline whatever the worker registering the copies
/// does, until the worker's key goes out as a [`Sending`].
#[derive(Default)]
pub(super) struct Keys {
    keyed: Vec<Keyed>,
}

/// A target's request for the portal's key: its pipe, when it came, the
/// drag's copies, and the worker's answer.
struct Keyed {
    pipe: std::fs::File,
    requested: Instant,
    staging: Arc<Staging>,
    answer: Arc<Mutex<Registration>>,
}

/// Where a worker's registration of a drag's copies is: under way, ended
/// with a key or none, or given up by the listener, so that a key that
/// comes later is stopped.
#[derive(Default)]
enum Registration {
    #[default]
    Waiting,
    Answered(Option<Transfer>),
    Abandoned,
}

/// When a file type's answer is due: 10 seconds after the later of its
/// request and the copies' end.
fn due(requested: Instant, copied: Instant) -> Instant {
    requested.max(copied) + DEADLINE
}

impl Keys {
    /// Hold `pipe` for a key registered for `staging`'s copies, the
    /// registration on a thread of its own; the pipe closes at once, with
    /// no key, when none can start.
    fn request(
        &mut self,
        pipe: std::fs::File,
        staging: Arc<Staging>,
        made: &Arc<PipeWriter>,
        journal: impl Fn(String) + Send + 'static,
    ) {
        let answer = Arc::new(Mutex::new(Registration::default()));
        let requested = Instant::now();
        let (copies, answered, made) = (staging.clone(), answer.clone(), made.clone());
        let started = std::thread::Builder::new()
            .name("exact-drag-key".into())
            .spawn(move || register(&copies, requested, &answered, &made, &journal));
        if started.is_ok() {
            self.keyed.push(Keyed {
                pipe,
                requested,
                staging,
                answer,
            });
        }
    }

    fn is_empty(&self) -> bool {
        self.keyed.is_empty()
    }

    /// When the next request's time ends, once its copies are made.
    fn due(&self) -> Option<Instant> {
        self.keyed
            .iter()
            .filter_map(|k| Some(due(k.requested, k.staging.copies()?.1)))
            .min()
    }

    /// Each answered key as a [`Sending`] due when its registration's time
    /// ends; and each pipe whose worker gave no key, or did not answer by
    /// then, closed with nothing, its key stopped if it comes later.
    fn settle(&mut self, now: Instant) -> Vec<Sending> {
        let mut sends = Vec::new();
        for keyed in std::mem::take(&mut self.keyed) {
            let Some((_, at)) = keyed.staging.copies() else {
                self.keyed.push(keyed);
                continue;
            };
            let deadline = due(keyed.requested, at);
            let mut registration = keyed.answer.lock().unwrap_or_else(|e| e.into_inner());
            match std::mem::take(&mut *registration) {
                Registration::Answered(Some(transfer)) => {
                    let mut bytes = transfer.key.clone().into_bytes();
                    // A terminal NUL, as GTK writes it
                    bytes.push(0);
                    drop(registration);
                    sends.push(Sending {
                        pipe: keyed.pipe,
                        bytes: bytes.into(),
                        at: 0,
                        deadline,
                        key: Some(transfer),
                    });
                }
                Registration::Waiting if now < deadline => {
                    drop(registration);
                    self.keyed.push(keyed);
                }
                Registration::Waiting | Registration::Abandoned => {
                    *registration = Registration::Abandoned
                }
                Registration::Answered(None) => {}
            }
        }
        sends
    }
}

impl Drop for Keys {
    /// The window closes: a key registered and not yet sent is stopped, and
    /// so is one that comes later.
    fn drop(&mut self) {
        for keyed in &self.keyed {
            let mut registration = keyed.answer.lock().unwrap_or_else(|e| e.into_inner());
            if let Registration::Answered(Some(transfer)) =
                std::mem::replace(&mut *registration, Registration::Abandoned)
            {
                Portal::session().stop(&transfer);
            }
        }
    }
}

impl Sending {
    /// Write a bounded batch of what is left, so the display and other pipes
    /// are heard between, each write only while `clock` says the deadline
    /// has not passed; a failed write ends the sending.
    fn write(&mut self, clock: &dyn Fn() -> Instant) {
        for _ in 0..16 {
            let now = clock();
            if self.at == self.bytes.len() || now >= self.deadline {
                return;
            }
            let end = (self.at + (1 << 16)).min(self.bytes.len());
            match self.pipe.write(&self.bytes[self.at..end]) {
                Ok(n) => self.at += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                Err(_) => {
                    self.deadline = now;
                    return;
                }
            }
        }
    }

    /// The transfer whose key this sends, when not all the key's characters
    /// went: a receiver takes a key with or without GTK's terminal NUL.
    fn unfinished_key(&self) -> Option<&Transfer> {
        self.key
            .as_ref()
            .filter(|transfer| self.at < transfer.key.len())
    }
}

impl Drop for Sending {
    /// A key that did not all go is stopped, however its sending ended:
    /// with an error, past its deadline, or the window closed.
    fn drop(&mut self) {
        if let Some(transfer) = self.unfinished_key() {
            Portal::session().stop(transfer);
        }
    }
}

/// Whether `file` is a pipe or a socket, whose writes `O_NONBLOCK` keeps
/// from waiting: asked of the pipe's size and the socket's type, which no
/// file system answers, so a descriptor on a stalled mount holds nothing up.
fn streams(file: &std::fs::File) -> bool {
    rustix::pipe::fcntl_getpipe_size(file).is_ok()
        || rustix::net::sockopt::socket_type(file).is_ok()
}

/// A drag's icon as Wayland places it, by whole points from the pointer:
/// the picture grown outward to whole points, the pixels it gains clear, as
/// premultiplied ARGB in the host's byte order (`wl_shm`'s ARGB8888).
#[derive(Debug, PartialEq)]
pub(super) struct Icon {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) argb: Vec<u8>,
    /// The buffer's scale at an integer scale; none at a fractional one,
    /// which a viewport shows at `size`.
    pub(super) scale: Option<i32>,
    /// Its size in points.
    pub(super) size: (i32, i32),
    /// Where its corner goes from the pointer, in points.
    pub(super) offset: (i32, i32),
}

impl Icon {
    /// `picture`, held at `hotspot` points from its corner.
    pub(super) fn of(picture: &LiftPicture, hotspot: (f32, f32)) -> Self {
        let s = picture.scale.max(1. / 64.);
        // Each axis grows on the near side until the press is whole points in, then on the far side to whole points
        let axis = |hot: f32, pixels: u32| {
            let press = (hot * s).round();
            let points = (press / s).ceil();
            let before = (points * s - press).round().max(0.) as u32;
            let size = ((before + pixels) as f32 / s).ceil() as i32;
            let total = ((size as f32 * s).round() as u32).max(before + pixels);
            (before, total, size, points as i32)
        };
        let (left, width, points_wide, x) = axis(hotspot.0, picture.width);
        let (top, height, points_high, y) = axis(hotspot.1, picture.height);
        let mut argb = vec![0; width as usize * height as usize * 4];
        for row in 0..picture.height as usize {
            let from =
                &picture.rgba[row * picture.width as usize * 4..][..picture.width as usize * 4];
            let to = &mut argb[((top as usize + row) * width as usize + left as usize) * 4..]
                [..picture.width as usize * 4];
            for (to, from) in to.chunks_exact_mut(4).zip(from.chunks_exact(4)) {
                let pixel = u32::from_be_bytes([from[3], from[0], from[1], from[2]]);
                to.copy_from_slice(&pixel.to_ne_bytes());
            }
        }
        Icon {
            width: width as i32,
            height: height as i32,
            argb,
            scale: (s.fract() == 0.).then_some(s as i32),
            size: (points_wide, points_high),
            offset: (-x, -y),
        }
    }
}

/// The listener's side of lifts: the globals an icon needs, the window's
/// surface a drag starts from, the sources not yet retired, the types
/// being sent and the URI lists waiting for their files' copies, which say
/// they are made through `made`.
pub(super) struct Out {
    compositor: Option<WlCompositor>,
    shm: Option<WlShm>,
    viewporter: Option<WpViewporter>,
    origin: Option<WlSurface>,
    sources: Vec<Source>,
    sends: Vec<Sending>,
    waiting: Vec<Waiting>,
    keys: Keys,
    made: (std::io::PipeReader, Arc<std::io::PipeWriter>),
}

/// A drag the window started, or asked for: its press, its source, its
/// lift's number and whether the compositor began it (LLP 1094.000 D16),
/// its types and their bytes, its files, its icon, and whether the press's
/// gesture ended.
struct Source {
    press: Press,
    source: WlDataSource,
    lift: u32,
    own: String,
    begun: bool,
    offers: Vec<(&'static str, Arc<[u8]>)>,
    files: Option<Files>,
    icon: Option<(WlSurface, WlBuffer, Option<WpViewport>)>,
    ended: bool,
}

/// A URI list or formatted text a target asked for, waiting for its
/// files' copies.
struct Waiting {
    pipe: std::fs::File,
    staging: Arc<Staging>,
    wanted: Wanted,
}

/// What a waiting target gets once the copies are made.
enum Wanted {
    /// The URI list of the copies, then this link.
    List(String),
    /// This formatted text, its pictures the copies.
    Html(String),
}

/// A type going to a target through its pipe, due by `deadline`; for the
/// portal's key, the transfer it names, stopped when the key does not all go.
struct Sending {
    pipe: std::fs::File,
    bytes: Arc<[u8]>,
    at: usize,
    deadline: Instant,
    key: Option<Transfer>,
}

/// The pointer a seat holds for the listener: whether it is over the
/// window's surface, the buttons held, the last press's serial, the buttons
/// whose press the window heard, and the wheel's frame so far.
pub(super) struct Pointer {
    pointer: WlPointer,
    on: bool,
    held: Vec<u32>,
    press: Option<u32>,
    told: Vec<u32>,
    wheel: Wheel,
}

/// A frame's wheel: its distance in points and its discrete steps, on each
/// axis, by Wayland's sign (down and right are positive).
#[derive(Default)]
struct Wheel {
    distance: (f64, f64),
    steps: (i32, i32),
    turned: bool,
}

/// What a seat's pointer did on the window's surface, in the seat's order:
/// it entered at a point, left, moved to a point, a button by its Linux
/// code went down or up with its serial, the wheel turned (by lines when
/// the frame had discrete steps, else by points, by Wayland's sign), or the
/// seat's pointer went away.
pub(in crate::window) enum Pointed {
    Entered((f32, f32)),
    Left,
    Moved((f32, f32)),
    Button {
        serial: u32,
        button: u32,
        pressed: bool,
    },
    Wheel {
        lines: bool,
        x: f32,
        y: f32,
    },
    Lost,
}

impl Out {
    /// None when the pipe that says copies are made cannot be.
    pub(super) fn new(
        globals: &smithay_client_toolkit::reexports::client::globals::GlobalList,
        handle: &QueueHandle<Listener>,
        connection: &Connection,
        surface: &smithay_client_toolkit::reexports::client::backend::ObjectId,
    ) -> Option<Self> {
        let (says, made) = std::io::pipe().ok()?;
        (nonblocking(&says) && nonblocking(&made)).then_some(())?;
        Some(Out {
            compositor: globals.bind(handle, 1..=6, ()).ok(),
            shm: globals.bind(handle, 1..=1, ()).ok(),
            viewporter: globals.bind(handle, 1..=1, ()).ok(),
            origin: WlSurface::from_id(connection, surface.clone()).ok(),
            sources: Vec::new(),
            sends: Vec::new(),
            waiting: Vec::new(),
            keys: Keys::default(),
            made: (says, Arc::new(made)),
        })
    }

    /// The pipe that says a drag's copies are made or a key registered,
    /// while URI lists or key requests wait.
    pub(super) fn made(&self) -> Option<i32> {
        (!self.waiting.is_empty() || !self.keys.is_empty()).then(|| self.made.0.as_raw_fd())
    }

    /// Send each waiting URI list whose files' copies are made, due 10
    /// seconds from now, the later of its request and its copies' end, and
    /// each key registered ([`Keys::settle`]).
    pub(super) fn staged(&mut self) {
        let mut bytes = [0; 64];
        while matches!((&self.made.0).read(&mut bytes), Ok(n) if n > 0) {}
        let now = Instant::now();
        let (ready, waiting) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition::<Vec<_>, _>(|w| w.staging.copies().is_some());
        self.waiting = waiting;
        for w in ready {
            let copies = w
                .staging
                .copies()
                .map(|(copies, _)| copies)
                .unwrap_or_default();
            let bytes = match &w.wanted {
                Wanted::List(link) => uri_list(&copies.paths(), link),
                Wanted::Html(html) => linked_html(html, &copies),
            };
            self.sends.push(Sending {
                pipe: w.pipe,
                bytes: bytes.into_bytes().into(),
                at: 0,
                deadline: now + DEADLINE,
                key: None,
            });
        }
        self.sends.extend(self.keys.settle(now));
    }

    /// Each pipe being sent to, by its place, with its descriptor.
    pub(super) fn pipes(&self) -> impl Iterator<Item = (usize, i32)> + '_ {
        self.sends
            .iter()
            .enumerate()
            .map(|(k, s)| (k, s.pipe.as_raw_fd()))
    }

    /// How long until the next send or key request is due, in milliseconds.
    pub(super) fn due(&self, now: Instant) -> Option<i32> {
        self.sends
            .iter()
            .map(|s| s.deadline)
            .chain(self.keys.due())
            .map(|deadline| {
                deadline
                    .saturating_duration_since(now)
                    .as_millis()
                    .min(i32::MAX as u128) as i32
            })
            .min()
    }

    /// Send some of each ready pipe's bytes, a bounded batch so the display
    /// and other pipes are heard between, and close each pipe that is done,
    /// failed or past its deadline.
    pub(super) fn send(&mut self, ready: &[usize]) {
        for &k in ready {
            self.sends[k].write(&Instant::now);
        }
        let now = Instant::now();
        self.sends
            .retain(|s| s.at < s.bytes.len() && now < s.deadline);
    }

    /// Retire every source, as the window closes.
    pub(super) fn close(&mut self) {
        for source in self.sources.drain(..) {
            source.retire();
        }
    }
}

impl Pointer {
    /// Let go of the pointer, its seat or its capability gone.
    pub(super) fn release(self) {
        if self.pointer.version() >= 3 {
            self.pointer.release();
        }
    }
}

impl Source {
    fn retire(self) {
        self.source.destroy();
        if let Some((surface, buffer, viewport)) = self.icon {
            if let Some(viewport) = viewport {
                viewport.destroy();
            }
            surface.destroy();
            buffer.destroy();
        }
    }
}

impl Listener {
    /// A line for the app's journal, from any thread.
    pub(super) fn journal(&self) -> impl Fn(String) + Send + 'static {
        journal_to(self.proxy.clone())
    }

    /// Start the drag `press` lifted, if that press is still its seat's grab
    /// with the left button alone held on the window's surface; else the
    /// lift is stale, and the release or press that made it so reaches the
    /// window as usual.
    pub(super) fn lift(
        &mut self,
        press: Press,
        lift: u32,
        offers: Vec<(&'static str, Arc<[u8]>)>,
        files: Option<Files>,
        icon: Option<Icon>,
    ) {
        let Some(seat) = self.seats.iter().find(|s| s.name == press.seat) else {
            return self.tell(Heard::LiftEnded { lift, taken: false });
        };
        // A drag's types are fixed as it starts, so the key goes from the first lift after a probe succeeds
        let portal = Portal::session();
        let listed = files.as_ref().is_some_and(|f| f.listed);
        let keyed = listed && portal.available();
        if listed && !keyed {
            portal.reprobe();
        }
        let grabbed = seat
            .pointer
            .as_ref()
            .is_some_and(|p| p.on && p.held == [LEFT] && p.press == Some(press.serial));
        let Some(origin) = self
            .out
            .origin
            .as_ref()
            .filter(|_| grabbed && self.manager.version() >= 3)
        else {
            return self.tell(Heard::LiftEnded { lift, taken: false });
        };
        let handle = &self.handle;
        let source = self.manager.create_data_source(handle, ());
        let deferred = files.iter().flat_map(|f| {
            (keyed.then_some(KEYS).into_iter().flatten())
                .chain(f.listed.then_some(URI_LIST))
                .chain(f.html.as_ref().map(|_| HTML))
        });
        for mime in offers.iter().map(|(mime, _)| *mime).chain(deferred) {
            source.offer(mime.to_owned());
        }
        // Wayland's `enter` names an offer, not its source: a type of the drag's own tells the window's offer apart
        let own = own_type();
        source.offer(own.clone());
        // A copy alone, so a drop never moves anything of the app's
        source.set_actions(DndAction::Copy);
        let surface = icon
            .as_ref()
            .and_then(|_| self.out.compositor.as_ref().zip(self.out.shm.as_ref()))
            .map(|(compositor, _)| compositor.create_surface(handle, ()));
        seat.device
            .start_drag(Some(&source), origin, surface.as_ref(), press.serial);
        let icon = surface
            .zip(icon)
            .and_then(|(surface, icon)| self.show(surface, &icon));
        self.out.sources.push(Source {
            press,
            source,
            lift,
            own,
            begun: false,
            offers,
            files,
            icon,
            ended: false,
        });
    }

    /// Show `icon` on `surface`, which `start_drag` made the drag's icon.
    fn show(
        &self,
        surface: WlSurface,
        icon: &Icon,
    ) -> Option<(WlSurface, WlBuffer, Option<WpViewport>)> {
        let shm = self.out.shm.as_ref()?;
        // A buffer with no pixels is a protocol error: such an icon is left out
        let length = icon
            .width
            .checked_mul(4)
            .and_then(|stride| stride.checked_mul(icon.height))
            .filter(|&length| {
                icon.width > 0 && icon.height > 0 && length as usize == icon.argb.len()
            });
        let Some(length) = length else {
            surface.destroy();
            return None;
        };
        let stride = icon.width * 4;
        let memory = unsafe { libc::memfd_create(c"exact-drag-icon".as_ptr(), libc::MFD_CLOEXEC) };
        if memory < 0 {
            surface.destroy();
            return None;
        }
        let mut memory = std::fs::File::from(unsafe {
            <OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(memory)
        });
        if memory.write_all(&icon.argb).is_err() {
            surface.destroy();
            return None;
        }
        let pool = shm.create_pool(memory.as_fd(), length, &self.handle, ());
        let buffer = pool.create_buffer(
            0,
            icon.width,
            icon.height,
            stride,
            wl_shm::Format::Argb8888,
            &self.handle,
            (),
        );
        pool.destroy();
        let viewport = match icon.scale {
            Some(scale) => {
                if surface.version() >= 3 {
                    surface.set_buffer_scale(scale);
                }
                None
            }
            None => self.out.viewporter.as_ref().map(|viewporter| {
                let viewport = viewporter.get_viewport(&surface, &self.handle, ());
                viewport.set_destination(icon.size.0, icon.size.1);
                viewport
            }),
        };
        let (x, y) = icon.offset;
        if surface.version() >= 5 {
            surface.attach(Some(&buffer), 0, 0);
            surface.offset(x, y);
        } else {
            surface.attach(Some(&buffer), x, y);
        }
        if surface.version() >= 4 {
            surface.damage_buffer(0, 0, icon.width, icon.height);
        } else {
            surface.damage(0, 0, icon.size.0, icon.size.1);
        }
        surface.commit();
        Some((surface, buffer, viewport))
    }

    /// The gesture of `source`'s press ended: the window lets go of the
    /// press its release never reached, and so does the seat's pointer.
    fn ended(&mut self, at: usize) {
        let source = &mut self.out.sources[at];
        if std::mem::replace(&mut source.ended, true) {
            return;
        }
        let press = source.press;
        if let Some(pointer) = self
            .seats
            .iter_mut()
            .find(|s| s.name == press.seat)
            .and_then(|s| s.pointer.as_mut())
            .filter(|p| p.press == Some(press.serial))
        {
            pointer.held.retain(|&b| b != LEFT);
            pointer.told.retain(|&b| b != LEFT);
        }
        self.tell(Heard::Ended(press));
    }

    /// Retire seat `seat`'s sources whose gesture had not ended, its seat or
    /// its pointer gone: the window lets go of their presses. A source past
    /// its drop still serves its types until the compositor retires it.
    pub(super) fn seat_gone(&mut self, seat: u32) {
        while let Some(at) = self
            .out
            .sources
            .iter()
            .position(|s| s.press.seat == seat && !s.ended)
        {
            self.ended(at);
            self.over(at, false);
        }
    }

    /// The compositor ended `source`, a destination taking it (`dnd_finished`) or not (`cancelled`).
    fn retire(&mut self, source: &WlDataSource, taken: bool) {
        if let Some(at) = self.out.sources.iter().position(|s| s.source == *source) {
            self.ended(at);
            self.over(at, taken);
        }
    }

    /// Source `at` is done: the window hears that its lift ended, taken or
    /// not, which a lift the compositor never began ends with no event.
    fn over(&mut self, at: usize, taken: bool) {
        let source = self.out.sources.remove(at);
        let lift = source.lift;
        source.retire();
        self.tell(Heard::LiftEnded { lift, taken });
    }

    /// The compositor shows it began `source`'s drag: one of its events but
    /// `cancelled` came, the first the window hears of it, so its node hears
    /// `dragstart` before the window hears the drag over it.
    fn began(&mut self, source: &WlDataSource) {
        if let Some(found) = self
            .out
            .sources
            .iter_mut()
            .find(|s| s.source == *source && !s.begun)
        {
            found.begun = true;
            let lift = found.lift;
            self.tell(Heard::LiftBegan(lift));
        }
    }

    /// The window's drag device entered with an offer of `types`: one that
    /// lists a source's own type is that source's drag, which the compositor
    /// began. Its lift's number, which its drop names.
    pub(super) fn entered_by(&mut self, types: &[String]) -> Option<u32> {
        let at = offered(self.out.sources.iter().map(|s| s.own.as_str()), types)?;
        let (source, lift) = (
            self.out.sources[at].source.clone(),
            self.out.sources[at].lift,
        );
        self.began(&source);
        Some(lift)
    }
}

impl Dispatch<WlSeat, ()> for Listener {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };
        let Some(entry) = state.seats.iter_mut().find(|s| s.seat == *seat) else {
            return;
        };
        let name = entry.name;
        let keyboard = capabilities.contains(wl_seat::Capability::Keyboard);
        match (keyboard, entry.keyboard.is_some()) {
            (true, false) => entry.keyboard = Some(Keyboard::new(seat.get_keyboard(handle, name))),
            (false, true) => {
                if let Some(keyboard) = entry.keyboard.take() {
                    keyboard.release();
                }
            }
            _ => {}
        }
        let pointer = capabilities.contains(wl_seat::Capability::Pointer);
        match (pointer, entry.pointer.is_some()) {
            (true, false) => {
                entry.pointer = Some(Pointer {
                    pointer: seat.get_pointer(handle, name),
                    on: false,
                    held: Vec::new(),
                    press: None,
                    told: Vec::new(),
                    wheel: Wheel::default(),
                });
            }
            (false, true) => {
                if let Some(pointer) = entry.pointer.take() {
                    pointer.release();
                }
                state.seat_gone(name);
                state.tell_pointed(name, Pointed::Lost);
            }
            _ => {}
        }
    }
}

/// A seat's keyboard as the listener holds it, for the modifiers in force
/// at each pointer event: the effective mask of xkb's modifier indices,
/// whose real modifiers (Shift 0, Control 2, Mod1 3, Mod4 6) winit names
/// Shift, Control, Alt and Super.
pub(super) struct Keyboard {
    keyboard: WlKeyboard,
    modifiers: u32,
}

impl Keyboard {
    fn new(keyboard: WlKeyboard) -> Self {
        Keyboard {
            keyboard,
            modifiers: 0,
        }
    }

    /// Let go of the keyboard, its seat or its capability gone.
    pub(super) fn release(self) {
        if self.keyboard.version() >= 3 {
            self.keyboard.release();
        }
    }
}

impl Listener {
    /// Tell the window what seat `seat`'s pointer did, with the modifiers the
    /// seat's keyboard holds then, when it has one.
    pub(super) fn tell_pointed(&self, seat: u32, pointed: Pointed) {
        let modifiers = self
            .seats
            .iter()
            .find(|s| s.name == seat)
            .and_then(|s| s.keyboard.as_ref())
            .map(|k| k.modifiers);
        self.tell(Heard::Pointer {
            seat,
            pointed,
            modifiers,
        });
    }
}

impl Dispatch<WlKeyboard, u32> for Listener {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        &seat: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(keyboard) = state
            .seats
            .iter_mut()
            .find(|s| s.name == seat)
            .and_then(|s| s.keyboard.as_mut())
        else {
            return;
        };
        // The keymap's descriptor closes as the event drops; the real modifiers' indices need no keymap
        match event {
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                ..
            } => keyboard.modifiers = mods_depressed | mods_latched | mods_locked,
            wl_keyboard::Event::Leave { .. } => keyboard.modifiers = 0,
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, u32> for Listener {
    fn event(
        state: &mut Self,
        wl: &WlPointer,
        event: wl_pointer::Event,
        &seat: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(pointer) = state
            .seats
            .iter_mut()
            .find(|s| s.name == seat)
            .and_then(|s| s.pointer.as_mut())
        else {
            return;
        };
        let point = |x: f64, y: f64| (x as f32, y as f32);
        let pointed = match event {
            wl_pointer::Event::Enter {
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                pointer.on = surface.id() == state.surface;
                pointer
                    .on
                    .then(|| Pointed::Entered(point(surface_x, surface_y)))
            }
            wl_pointer::Event::Leave { .. } => {
                std::mem::take(&mut pointer.on).then_some(Pointed::Left)
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => pointer
                .on
                .then(|| Pointed::Moved(point(surface_x, surface_y))),
            wl_pointer::Event::Button {
                serial,
                button,
                state: WEnum::Value(pressed),
                ..
            } => {
                let pressed = pressed == wl_pointer::ButtonState::Pressed;
                pointer.held.retain(|&b| b != button);
                // The implicit grab is the first press's: a press while another
                // button is held does not begin one
                if pressed {
                    if pointer.held.is_empty() {
                        pointer.press = Some(serial);
                    }
                    pointer.held.push(button);
                }
                // The window hears a press on its surface, and the release of each press it heard
                let told = if pressed {
                    pointer.on && {
                        pointer.told.push(button);
                        true
                    }
                } else {
                    let told = pointer.told.contains(&button);
                    pointer.told.retain(|&b| b != button);
                    told
                };
                // A button the seat sent while a drag was asked for and not confirmed means no drag began
                state.refused(seat);
                told.then_some(Pointed::Button {
                    serial,
                    button,
                    pressed,
                })
            }
            wl_pointer::Event::Axis { axis, value, .. } if pointer.on => {
                match axis {
                    WEnum::Value(wl_pointer::Axis::HorizontalScroll) => {
                        pointer.wheel.distance.0 += value
                    }
                    WEnum::Value(wl_pointer::Axis::VerticalScroll) => {
                        pointer.wheel.distance.1 += value
                    }
                    _ => return,
                }
                pointer.wheel.turned = true;
                // A pointer older than frames ends each axis event's frame itself
                (wl.version() < 5).then(|| pointer.wheel.take()).flatten()
            }
            wl_pointer::Event::AxisDiscrete { axis, discrete } if pointer.on => {
                match axis {
                    WEnum::Value(wl_pointer::Axis::HorizontalScroll) => {
                        pointer.wheel.steps.0 += discrete
                    }
                    WEnum::Value(wl_pointer::Axis::VerticalScroll) => {
                        pointer.wheel.steps.1 += discrete
                    }
                    _ => {}
                }
                None
            }
            wl_pointer::Event::Frame => pointer.wheel.take(),
            _ => None,
        };
        if let Some(pointed) = pointed {
            state.tell_pointed(seat, pointed);
        }
    }
}

impl Wheel {
    /// The frame's wheel, by lines when it had discrete steps, as winit reads
    /// it; none when the wheel did not turn.
    fn take(&mut self) -> Option<Pointed> {
        let Wheel {
            distance,
            steps,
            turned,
        } = std::mem::take(self);
        turned.then(|| match steps {
            (0, 0) => Pointed::Wheel {
                lines: false,
                x: distance.0 as f32,
                y: distance.1 as f32,
            },
            (x, y) => Pointed::Wheel {
                lines: true,
                x: x as f32,
                y: y as f32,
            },
        })
    }
}

impl Listener {
    /// Retire seat `seat`'s sources that a button showed no drag began for.
    fn refused(&mut self, seat: u32) {
        let mut at = 0;
        while at < self.out.sources.len() {
            let source = &self.out.sources[at];
            if source.press.seat == seat && !source.ended {
                self.over(at, false);
            } else {
                at += 1;
            }
        }
    }
}

impl Dispatch<WlDataSource, ()> for Listener {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if !matches!(event, wl_data_source::Event::Cancelled) {
            state.began(source);
        }
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let Some(from) = state.out.sources.iter().find(|s| s.source == *source) else {
                    return;
                };
                let pipe = std::fs::File::from(fd);
                // A regular file's writes can wait whatever `O_NONBLOCK` says, so only a pipe or a socket is written to
                if !streams(&pipe) {
                    return;
                }
                let file_type = mime_type == URI_LIST || KEYS.contains(&mime_type.as_str());
                let html = from
                    .files
                    .as_ref()
                    .and_then(|f| f.html.clone())
                    .filter(|_| mime_type == HTML);
                if let Some(files) = from
                    .files
                    .as_ref()
                    .filter(|f| (file_type && f.listed) || html.is_some())
                {
                    let staging = files.staging.clone();
                    staging.start(&state.out.made.1, state.journal());
                    if !nonblocking(&pipe) {
                        return;
                    }
                    if let Some(html) = html {
                        state.out.waiting.push(Waiting {
                            pipe,
                            staging,
                            wanted: Wanted::Html(html),
                        });
                        state.out.staged();
                    } else if mime_type != URI_LIST {
                        let journal = state.journal();
                        state
                            .out
                            .keys
                            .request(pipe, staging, &state.out.made.1, journal);
                    } else {
                        let link = files.link.clone();
                        state.out.waiting.push(Waiting {
                            pipe,
                            staging,
                            wanted: Wanted::List(link),
                        });
                        state.out.staged();
                    }
                    return;
                }
                let bytes = from
                    .offers
                    .iter()
                    .find(|(mime, _)| *mime == mime_type)
                    .map(|(_, bytes)| bytes.clone());
                if let Some(bytes) = bytes.filter(|_| nonblocking(&pipe)) {
                    state.out.sends.push(Sending {
                        pipe,
                        bytes,
                        at: 0,
                        deadline: Instant::now() + DEADLINE,
                        key: None,
                    });
                }
            }
            wl_data_source::Event::DndDropPerformed => {
                if let Some(at) = state.out.sources.iter().position(|s| s.source == *source) {
                    state.ended(at);
                }
            }
            wl_data_source::Event::DndFinished => state.retire(source, true),
            wl_data_source::Event::Cancelled => state.retire(source, false),
            _ => {}
        }
    }
}

impl Dispatch<WlCompositor, ()> for Listener {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: <WlCompositor as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSurface, ()> for Listener {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: <WlSurface as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlShm, ()> for Listener {
    fn event(
        _: &mut Self,
        _: &WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlShmPool, ()> for Listener {
    fn event(
        _: &mut Self,
        _: &WlShmPool,
        _: <WlShmPool as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlBuffer, ()> for Listener {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        _: <WlBuffer as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewporter, ()> for Listener {
    fn event(
        _: &mut Self,
        _: &WpViewporter,
        _: <WpViewporter as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewport, ()> for Listener {
    fn event(
        _: &mut Self,
        _: &WpViewport,
        _: <WpViewport as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[cfg(test)]
#[path = "lift_tests.rs"]
mod tests;
