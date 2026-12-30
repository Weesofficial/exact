//! The videos of a GTK window (LLP 1042). An element keeps its player while it is mounted.
mod player;
mod stream;
#[cfg(test)]
mod stream_tests;
#[cfg(test)]
mod tests;
use super::{Action, Control};
use exact_core_engine::{CoreEngine, VideoFacts};
use exact_plan::EventKind;
use exact_scene::{Paint, Snapshot};
use futures_channel::mpsc::unbounded;
use futures_util::{future::ready, Stream, StreamExt};
use gtk4::{gdk, gio, glib, graphene, prelude::*, subclass::prelude::*, Overflow, Widget};
use player::{Player, Said};
use std::{
    cell::{Cell, RefCell},
    sync::{mpsc::Sender, Arc, Mutex},
};
use stream::Room;

/// What the app asks of a video.
pub(super) struct Packet {
    facts: VideoFacts,
    fit: u32,
    /// The widths of the top, right, bottom and left border, which the picture leaves free.
    edges: [f32; 4],
    /// Whether the video has an action for `timeupdate`.
    ticks: bool,
}

impl Packet {
    pub fn read(
        engine: &CoreEngine,
        scene: &Snapshot,
        companion: &exact_core_engine::TerminalCompanion,
        node: u32,
    ) -> Option<Box<Self>> {
        let edges = |(p, _): &(Paint, _)| [p.top, p.right, p.bottom, p.left];
        Some(Box::new(Self {
            facts: companion.videos.get(&node)?.clone(),
            fit: companion.node(node).map_or(0, |meta| meta.object_fit),
            edges: scene.row::<Paint>(node).map_or([0.; 4], edges),
            ticks: engine.video_hears(node, EventKind::Timeupdate),
        }))
    }
}

/// What a player tells its app.
pub(super) struct Event {
    key: (u32, u32),
    source: String,
    kind: EventKind,
    time: Option<f64>,
}

impl Event {
    pub fn apply(self, engine: &mut CoreEngine) -> Result<(), String> {
        engine.video_event(self.key, &self.source, self.kind, self.time)
    }
}

/// Hands the newest item to another thread. It replaces one that nobody has taken, so a window that
/// takes none holds one picture and not all of them.
fn newest<T>() -> (impl Fn(T), impl Stream<Item = T> + Unpin) {
    let slot = Arc::new(Mutex::new(None));
    let (told, hears) = unbounded();
    let taken = slot.clone();
    let give = move |item| {
        if slot.lock().unwrap().replace(item).is_none() {
            let _ = told.unbounded_send(());
        }
    };
    let next = hears.filter_map(move |()| ready(taken.lock().unwrap().take()));
    (give, next)
}

glib::wrapper! {
    /// Shows the last picture of a video.
    pub(super) struct View(ObjectSubclass<ViewData>)
        @extends Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

#[derive(Default)]
pub(super) struct ViewData {
    app: RefCell<Option<Sender<Action>>>,
    player: RefCell<Option<(VideoFacts, Player)>>,
    picture: RefCell<Option<gdk::Texture>>,
    /// How many players the view has had. The pictures of an older one no longer show.
    opened: Cell<u32>,
    fit: Cell<u32>,
    edges: Cell<[f32; 4]>,
}

#[glib::object_subclass]
impl ObjectSubclass for ViewData {
    const NAME: &'static str = "ExactVideo";
    type Type = View;
    type ParentType = Widget;
}
impl ObjectImpl for ViewData {}
impl WidgetImpl for ViewData {
    fn snapshot(&self, frame: &gtk4::Snapshot) {
        let view = self.obj();
        let Some(picture) = &*self.picture.borrow() else {
            return;
        };
        let [top, right, bottom, left] = self.edges.get();
        let (w, h) = (
            view.width() as f32 - left - right,
            view.height() as f32 - top - bottom,
        );
        let size = [picture.width(), picture.height()].map(f64::from);
        let place = crate::frame::image_box(self.fit.get(), w as i32, h as i32, size[0], size[1]);
        let [x, y, width, height] = place.map(|n| n as f32);
        frame.push_clip(&graphene::Rect::new(left, top, w, h));
        frame.append_texture(
            picture,
            &graphene::Rect::new(left + x, top + y, width, height),
        );
        frame.pop();
    }
}

impl View {
    pub fn new(app: Sender<Action>) -> Self {
        let view: Self = glib::Object::new();
        view.set_overflow(Overflow::Hidden);
        view.imp().app.replace(Some(app));
        view
    }

    pub fn apply(&self, c: &Control) {
        let Some(packet) = &c.video else { return };
        let data = self.imp();
        if data.fit.replace(packet.fit) != packet.fit
            || data.edges.replace(packet.edges) != packet.edges
        {
            self.queue_draw();
        }
        let mut player = data.player.borrow_mut();
        match &mut *player {
            Some((facts, player)) if facts.source == packet.facts.source => {
                if *facts != packet.facts {
                    facts.clone_from(&packet.facts);
                    player.follow(packet.facts.clone());
                }
            }
            player => {
                data.picture.replace(None);
                self.queue_draw();
                *player = Some((packet.facts.clone(), self.open(c, packet)));
            }
        }
    }

    pub fn seek(&self, second: f64) {
        if let Some((_, player)) = &*self.imp().player.borrow() {
            player.seek(second);
        }
    }

    fn open(&self, c: &Control, packet: &Packet) -> Player {
        let source = &packet.facts.source;
        let uri = match exact_linux_api::read_url(source) {
            true => source.clone(),
            false => {
                let file = std::env::current_exe().unwrap_or_default();
                let file = file.with_file_name(source);
                glib::filename_to_uri(file, None).map_or(String::new(), Into::into)
            }
        };
        // A person can pay for each byte of a metered connection.
        let best = packet.facts.best && !gio::NetworkMonitor::default().is_network_metered();
        let room = best.then(|| {
            let [top, right, bottom, left] = packet.edges;
            let pixels = |length: i32, edges: f32| {
                ((length as f32 - edges).max(0.) * self.scale_factor() as f32).round() as u32
            };
            Room {
                size: (
                    pixels(c.rect.w, left + right),
                    pixels(c.rect.h, top + bottom),
                ),
                cover: packet.fit == 3,
            }
        });
        let (show, mut pictures) = newest();
        let app = self.imp().app.borrow().clone().unwrap();
        let (key, source) = (
            (c.target.node, c.target.generation),
            packet.facts.source.clone(),
        );
        let ticks = packet.ticks;
        let player = Player::open(uri, room, packet.facts.clone(), move |said| match said {
            Said::Picture(picture) => {
                let ((w, h), format) = (picture.size, gdk::MemoryFormat::R8g8b8x8);
                let shown = gdk::MemoryTexture::new(w, h, format, &picture.rgbx, picture.stride);
                show(shown);
            }
            Said::Event(EventKind::Timeupdate, _) if !ticks => {}
            Said::Event(kind, time) => {
                let _ = app.send(Action::Played(Box::new(Event {
                    key,
                    source: source.clone(),
                    kind,
                    time,
                })));
            }
        });
        let view = self.downgrade();
        let number = self.imp().opened.get() + 1;
        self.imp().opened.set(number);
        glib::MainContext::default().spawn_local(async move {
            while let Some(picture) = pictures.next().await {
                let Some(view) = view.upgrade().filter(|v| v.imp().opened.get() == number) else {
                    return;
                };
                view.imp().picture.replace(Some(picture.upcast()));
                view.queue_draw();
            }
        });
        player
    }
}
