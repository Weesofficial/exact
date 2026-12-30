use super::*;
use crate::Rect;
use std::{
    io::Write,
    os::unix::net::UnixStream,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    time::{Duration, Instant},
};
mod access;
mod admit;
mod art;
mod composition;
mod damage;
mod desk;
mod display;
mod groups;
pub(super) use display::prepare;
pub(super) use exact_core_plan::lists::program::Opening as First;
mod interaction;
mod keyboard;
mod momentum;
#[cfg(test)]
mod page_tests;
mod paint;
#[cfg(test)]
mod tests;
#[cfg(feature = "origin")]
pub(super) use admit::forced;
#[cfg(test)]
use admit::supports;
pub(super) use admit::{requested, try_root};
use groups::node;
use interaction::{Editor, Hit, Placed, Selection};
const ONE: u32 = 120;
const LINE_HEIGHT: i32 = 34;

struct Signal(UnixStream);
impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        let _ = (&self.0).write(&[1]);
    }
}

// A direct window has no GTK main loop. Serialize desktop requests off
// the application worker and start the pool only on the first activation.
fn web_links() -> impl Fn(String) + Send {
    use gtk4::gio::{AppInfo, AppLaunchContext};
    let pool = std::cell::LazyCell::new(|| glib::ThreadPool::shared(Some(1)));
    move |url| {
        let open = move || {
            if let Err(error) = AppInfo::launch_default_for_uri(&url, AppLaunchContext::NONE) {
                eprintln!("Could not open link: {error}");
            }
        };
        let queue = pool.as_ref().map_err(Clone::clone);
        if let Err(error) = queue.and_then(|p| p.push(open)) {
            eprintln!("Could not open link: {error}");
        }
    }
}

pub(super) fn font(theme: Option<pango::FontDescription>) -> text::Font {
    text::Font {
        row: LINE_HEIGHT as f32,
        edges: 0.,
        slider: 0.,
        round: true,
        theme,
    }
}

pub(super) fn run(
    display: display::Screen,
    name: &str,
    mut options: Options,
    launch: impl FnOnce(text::Font, worker::Channels) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    let (wake, woken) = UnixStream::pair().map_err(|e| e.to_string())?;
    for fd in [&wake, &woken] {
        fd.set_nonblocking(true).map_err(|e| e.to_string())?;
    }
    let waker = Arc::new(Signal(wake)).into();
    let (input, events) = mpsc::channel();
    let (frames, pages) = unbounded();
    let looks = desk::watch(input.clone());
    let (desk, system) = looks.recv().unwrap_or_default();
    let font = font(Some(desk.face.clone()));
    let channels = worker::Channels {
        opening: options.first.as_mut().and_then(First::take_handoff),
        open_web: Box::new(web_links()),
        scale: 1,
        whole: true,
        drain_on_close: options.drain_on_close,
        #[cfg(feature = "event-streams")]
        streams: options.streams,
        settings: options.settings,
        seen: appearance::Seen {
            system,
            ..Default::default()
        },
        turns: None,
        entry: options.entry,
        #[cfg(feature = "commands")]
        commands: false,
        #[cfg(feature = "commands")]
        port: None,
        frames,
        input: input.clone(),
        events,
    };
    let (go, ready) = mpsc::sync_channel(1);
    let defer = options.first.as_ref().is_some_and(|s| !s.table.live);
    let mut host = Model::new(name, desk, pages, input, (woken, waker));
    host.first = options.first;
    host.go = defer.then_some(go);
    let task = thread::spawn(move || {
        if defer && ready.recv().is_err() {
            return Ok(());
        }
        launch(font, channels)
    });
    let app_id = options.direct_id.as_deref().unwrap_or(name);
    let result = display::run(display, &mut host, app_id, options.text_input);
    let _ = host.input.send(Action::End);
    // Release a deferred worker even if the opening frame never reached the display.
    // Keep the frame receiver alive while the worker drains the last edits.
    host.go.take();
    let worker = task.join().map_err(|_| "application thread panicked")?;
    result.and(worker)
}

struct Model {
    bridge: Option<access::Bridge>,
    name: String,
    first: Option<First>,
    go: Option<mpsc::SyncSender<()>>,
    delayed: Vec<display::Input>,
    pages: futures_channel::mpsc::UnboundedReceiver<Result<Frame, String>>,
    input: Sender<Action>,
    woken: UnixStream,
    waker: Waker,
    /// The size of the page on display, or about to be.
    viewport: (u32, u32),
    /// The size last asked of the worker.
    wanted: (u32, u32),
    /// The window fills its display.
    full: bool,
    /// An action called `close()`.
    closed: bool,
    scale: u32,
    dirty: bool,
    passive_scroll: bool,
    ack: Option<u64>,
    /// A page the worker sent that the display has no room for yet.
    next: Option<Frame>,
    frame: Frame,
    held: Option<Hit>,
    focused: Option<Hit>,
    pending: Option<(Target, usize)>,
    handoff: Option<Arc<std::sync::OnceLock<Option<Target>>>>,
    keyboard: Option<keyboard::Keyboard>,
    editor: Option<Editor>,
    suspended: Option<Target>,
    /// The member of each toolbar and grid that had the focus last, by node and generation.
    stops: HashMap<(u32, u32), (u32, u32)>,
    /// How often the controls were searched for groups.
    #[cfg(test)]
    scans: std::cell::Cell<usize>,
    drafts: HashMap<Target, Editor>,
    window_active: bool,
    serial: u64,
    touch: Option<(i32, display::Contact)>,
    thumb: Option<(Target, f32)>,
    /// The port whose scroll indicator shows, and until when.
    bars: Option<(Target, Instant)>,
    fling: Option<momentum::Fling>,
    fingers: momentum::Track,
    pointer: Option<(f32, f32)>,
    /// The boxes under the pointer that asked to hear about it.
    hovered: Vec<(Target, Rect)>,
    /// A tool of the title bar someone chose.
    tool: Option<display::Tool>,
    selection: Option<Selection>,
    selecting: bool,
    clicks: crate::host::pointer::Clicks,
    page: Option<damage::Page>,
    studio: RefCell<art::Studio>,
    /// The height of the title bar this window draws above its content.
    header: i32,
    desk: desk::Desk,
    keyboard_focus: bool,
    offsets: HashMap<Target, f64>,
    /// How far the worker knows the page to have scrolled.
    told_top: i32,
    placed: Vec<Placed>,
    /// Something scrolled since the controls were placed. They keep their
    /// places until the next paint, so a click lands on what the page shows.
    moved: bool,
    labels: RefCell<Vec<Option<paint::Slot>>>,
    fields: RefCell<HashMap<Target, paint::Field>>,
    /// The color behind the page, as one RGB24 word.
    ground: u32,
    ground_revision: u64,
}
impl Model {
    /// A window that has not heard from its worker.
    fn new(
        name: &str,
        desk: desk::Desk,
        pages: futures_channel::mpsc::UnboundedReceiver<Result<Frame, String>>,
        input: Sender<Action>,
        (woken, waker): (UnixStream, Waker),
    ) -> Self {
        Self {
            bridge: None,
            name: name.to_owned(),
            first: None,
            go: None,
            delayed: Vec::new(),
            pages,
            input,
            woken,
            waker,
            viewport: (0, 0),
            wanted: (0, 0),
            full: false,
            closed: false,
            scale: ONE,
            dirty: false,
            passive_scroll: false,
            ack: None,
            next: None,
            frame: Frame::default(),
            held: None,
            ground: u32::MAX,
            ground_revision: 0,
            focused: None,
            handoff: None,
            pending: None,
            keyboard: None,
            editor: None,
            suspended: None,
            stops: HashMap::new(),
            #[cfg(test)]
            scans: Default::default(),
            drafts: HashMap::new(),
            window_active: false,
            serial: 0,
            touch: None,
            thumb: None,
            bars: None,
            fling: None,
            fingers: Default::default(),
            pointer: None,
            hovered: Vec::new(),
            tool: None,
            selection: None,
            selecting: false,
            clicks: Default::default(),
            page: None,
            studio: RefCell::default(),
            header: 0,
            desk,
            keyboard_focus: false,
            offsets: HashMap::new(),
            told_top: 0,
            placed: Vec::new(),
            moved: false,
            labels: RefCell::default(),
            fields: RefCell::default(),
        }
    }

    fn title(&self) -> &str {
        self.frame.title.as_deref().unwrap_or(&self.name)
    }

    fn back_button(&self) -> Option<Hit> {
        self.frame.back.map(Hit::Back)
    }

    fn resize(&mut self, w: u32, h: u32, scale: u32) -> Result<(), String> {
        let (old_w, old_h) = match self.wanted {
            (0, 0) => (540, 480 - self.header as u32),
            size => size,
        };
        let width = if w == 0 { old_w } else { w } as i32;
        // The desktop sizes the whole window.
        let height = match h as i32 {
            0 => old_h as i32,
            h => (h - self.header).max(1),
        };
        let dims = worker::dimensions(width, height)?;
        self.passive_scroll = false;
        if scale != self.scale {
            self.labels.borrow_mut().clear();
            self.scale = scale;
            self.dirty |= self.frame.size != (0, 0);
        }
        if self.wanted != dims {
            self.wanted = dims;
            self.input
                .send(Action::Size(width, height))
                .map_err(|_| "app stopped")?;
            // Until the worker answers, the page keeps the size it was laid out for.
            if self.first.is_some() || self.viewport == (0, 0) {
                self.fit(dims);
                self.dirty |= self.first.is_some();
            }
        }
        self.physical().map(|_| ())
    }
    /// The worker starts with a size, so this comes after it.
    fn fill(&mut self, full: bool) -> Result<(), String> {
        if std::mem::replace(&mut self.full, full) == full {
            return Ok(());
        }
        let told = self.input.send(Action::Screen(full));
        told.map_err(|_| "app stopped".into())
    }
    fn fit(&mut self, size: (u32, u32)) {
        if refresh_labels(self.scale, self.scale, self.viewport != size) {
            self.labels.borrow_mut().clear();
        }
        self.viewport = size;
    }
    fn physical(&self) -> Result<(u32, u32), String> {
        let px = |n: u32| {
            i32::try_from((n as u64 * self.scale as u64).div_ceil(ONE as u64)).unwrap_or(-1)
        };
        worker::dimensions(px(self.viewport.0), px(self.viewport.1))
    }
    fn receive(&mut self) -> Result<(), String> {
        self.accessibility();
        if self.next.is_some() || self.ack.is_some() || self.go.is_some() {
            return Ok(());
        }
        let mut context = Context::from_waker(&self.waker);
        let page = match self.pages.poll_next_unpin(&mut context) {
            Poll::Pending => return Ok(()),
            Poll::Ready(None) => return Err("worker exited".into()),
            Poll::Ready(Some(page)) => page?,
        };
        #[cfg(feature = "origin")]
        if let Some(prompt) = page.refusal {
            return Err(prompt.message);
        }
        if page.closes {
            self.closed = true;
            return Ok(());
        }
        self.next = Some(page);
        Ok(())
    }
    /// Turn to the page the worker sent, just before it is painted.
    fn turn(&mut self) -> Result<(), String> {
        let Some(mut page) = self.next.take() else {
            return Ok(());
        };
        if let Some(bg) = page.background.take() {
            let Background::Pixels(pixels) = bg else {
                return Err("the page needs one background color".into());
            };
            let word = pixels.try_into().map_err(|_| "background size mismatch")?;
            self.ground = u32::from_ne_bytes(word);
            self.ground_revision += 1;
        }
        self.ack = Some(page.receipt.id);
        self.first = None;
        self.fit(page.size);
        self.accept(page);
        self.dirty = true;
        Ok(())
    }
    fn present(&mut self) -> Result<(), String> {
        if let Some(go) = self.go.take() {
            go.send(()).map_err(|_| "worker exited before launch")?;
            self.waker.wake_by_ref();
        }
        let passive = std::mem::take(&mut self.passive_scroll) && self.ack.is_none();
        if let Some(id) = self.ack.take() {
            self.input
                .send(Action::Presented(id))
                .map_err(|_| "worker stopped")?;
            self.waker.wake_by_ref();
        }
        self.publish_access(passive);
        self.dirty = false;
        // Content can move under a pointer at rest.
        self.enter(self.pointer);
        Ok(())
    }
    fn publish_access(&mut self, passive: bool) {
        if self.first.is_none() {
            let mut bridge = self
                .bridge
                .take()
                .unwrap_or_else(|| access::Bridge::new(self.waker.clone(), self.window_active));
            bridge.publish(self, passive);
            self.bridge = Some(bridge);
        }
    }
}

// Cairo scales the logical viewport to a whole-pixel buffer. At a
// fractional scale, rounding that buffer changes Pango's transform.
fn refresh_labels(old: u32, scale: u32, resized: bool) -> bool {
    old != scale || (resized && scale % ONE != 0)
}
