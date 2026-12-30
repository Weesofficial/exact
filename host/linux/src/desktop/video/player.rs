//! Plays one file as segments (LLP 1042). GStreamer reports a segment as done when the file has
//! been read to its end, which is before the last picture shows. A seek without a flush then puts
//! the next segment right behind it, so a repeat, a jump and a new part need no pause.
//!
//! A web address plays to the end of its stream instead, and the player then moves. The demuxer of
//! an HLS playlist takes only seeks that flush.
use super::stream::{self, Room};
use exact_core_engine::VideoFacts;
use exact_plan::EventKind;
use gstreamer::{self as gst, prelude::*, Seqnum};
use gstreamer_app::{AppSink, AppSinkCallbacks};
use gstreamer_video::{prelude::*, VideoFrame, VideoInfo};
use gtk4::glib;
use std::{
    sync::{
        mpsc::{channel, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// How long before the end of a part the next one is queued. A decoder starts at the key frame
/// before the new part, and has this long to reach it.
const LEAD: f64 = 0.25;
/// Times in a file are rounded. Half a millisecond keeps the frame before a part, and the one at
/// its end, out of it.
const ROUNDING: f64 = 0.0005;
/// The latest that a move goes before the end of a part. A decoder can leave out a frame of which
/// less is left.
const LAST: f64 = 0.01;
/// How long a move that has been read to its end waits for its first picture.
const PICTURE: Duration = Duration::from_secs(1);
/// A part that has been read ends when its time stands still for this long. The time stops at the
/// last picture, and some decoders, such as `openh264dec`, keep the last one of a part back.
const STILL: Duration = Duration::from_millis(500);
/// How often a stream is opened again when its demuxer fails before anything has played. The one
/// of GStreamer 1.24 reports an error if the only segment of a stream has come whole before
/// another thread has made the pad for it, which takes some milliseconds.
const RETRIES: u32 = 3;
/// The part of a video whose app sets none.
const WHOLE: [f64; 2] = [0., f64::INFINITY];
/// The time between two `timeupdate` events.
const TICK: Duration = Duration::from_millis(250);

pub(in crate::desktop) struct Picture {
    pub size: (i32, i32),
    pub stride: usize,
    /// Four bytes a pixel, the last of which says nothing.
    pub rgbx: glib::Bytes,
}

pub(in crate::desktop) enum Said {
    Picture(Picture),
    Event(EventKind, Option<f64>),
}

enum Turn {
    Facts(VideoFacts),
    Seek(f64),
    Bus(gst::Message),
    /// The first picture of a segment is due.
    Arrived(Seqnum),
    End,
}

pub(in crate::desktop) struct Player(Sender<Turn>);

impl Player {
    /// Plays the file or the stream at `uri`. With a `room`, an HLS stream starts at the sharpest
    /// rendition that fits it. `out` hears from several threads.
    pub fn open(
        uri: String,
        room: Option<Room>,
        facts: VideoFacts,
        out: impl Fn(Said) + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        let turns = tx.clone();
        let out: Arc<dyn Fn(Said) + Send + Sync> = Arc::new(out);
        std::thread::spawn(move || {
            let open = |facts| {
                let run = Run::open(&uri, room, facts, turns.clone(), out.clone());
                if let Err(why) = &run {
                    eprintln!("exact: video {uri}: {why}");
                    out(Said::Event(EventKind::Error, None));
                }
                run.ok()
            };
            let Some(mut run) = open(facts) else { return };
            let mut retries = RETRIES;
            loop {
                let turn = match run.step() {
                    Some(wait) => rx.recv_timeout(wait),
                    None => rx.recv().map_err(RecvTimeoutError::from),
                };
                match turn {
                    Ok(Turn::End) | Err(RecvTimeoutError::Disconnected) => return,
                    Ok(Turn::Bus(message)) if retries > 0 && run.lost(&message) => {
                        retries -= 1;
                        // A `playbin3` that has failed can abort the process when it starts again.
                        let Some(mut next) = open(run.facts.clone()) else {
                            return;
                        };
                        if let Some(second) = run.early {
                            next.hear(Turn::Seek(second));
                        }
                        run = next;
                    }
                    Ok(turn) => run.hear(turn),
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
        });
        Self(tx)
    }

    pub fn follow(&self, facts: VideoFacts) {
        let _ = self.0.send(Turn::Facts(facts));
    }

    pub fn seek(&self, second: f64) {
        let _ = self.0.send(Turn::Seek(second));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.send(Turn::End);
    }
}

/// A part of the file in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    start: f64,
    end: f64,
}

impl Span {
    /// The part that the app asks for, or the whole file for one that starts at its end.
    fn of([start, end]: [f64; 2], length: f64) -> Self {
        match start < length {
            true => Self {
                start,
                end: end.min(length).max(start + 4. * ROUNDING),
            },
            false => Self {
                start: 0.,
                end: length,
            },
        }
    }
}

/// Which pictures the window gets. The threads of the pipeline read it for each one.
#[derive(Default)]
struct Gate {
    /// The segment that the sink has reached.
    at: Option<Seqnum>,
    /// The first picture of that segment has come.
    begun: bool,
    /// The first segment of the stream plays as it is, without a seek that would load it again.
    first: bool,
    /// The segments that may show: the one that plays, and the one behind it.
    open: [Option<Seqnum>; 2],
}

struct Run {
    pipe: gst::Element,
    /// The video comes from a web address.
    remote: bool,
    /// The stream has too little data to play on.
    starved: bool,
    gate: Arc<Mutex<Gate>>,
    out: Arc<dyn Fn(Said) + Send + Sync>,
    facts: VideoFacts,
    /// The length of the file, once it is open.
    length: Option<f64>,
    /// A move that came before that.
    early: Option<f64>,
    span: Span,
    /// The part that the app set for the end of this one.
    next: Option<Span>,
    seek: Option<Seqnum>,
    /// The first picture after the last move has come.
    arrived: bool,
    /// The last segment that has been read to its end.
    done: Option<Seqnum>,
    /// The segment that is queued behind this one.
    queued: Option<(Seqnum, Span)>,
    plays: bool,
    /// The player stands at the end of its part. Play then starts the part again.
    rests: bool,
    told: Instant,
    /// The last position near the end, and when the player reached it.
    still: (f64, Instant),
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.pipe.set_state(gst::State::Null);
        if let Some(bus) = self.pipe.bus() {
            bus.unset_sync_handler();
        }
    }
}

impl Run {
    fn open(
        uri: &str,
        room: Option<Room>,
        facts: VideoFacts,
        turns: Sender<Turn>,
        out: Arc<dyn Fn(Said) + Send + Sync>,
    ) -> Result<Self, glib::BoolError> {
        let failed = |_| glib::bool_error!("GStreamer cannot start");
        gst::init().map_err(failed)?;
        let remote = !uri.starts_with("file:");
        let gate = Arc::new(Mutex::new(Gate {
            first: remote && facts.time.is_none() && facts.part == WHOLE,
            ..Gate::default()
        }));
        let caps = gst::Caps::builder("video/x-raw")
            .field("format", "RGBx")
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1));
        let sink = AppSink::builder().caps(&caps.build()).build();
        let pad = sink.static_pad("sink").unwrap();
        let entered = gate.clone();
        pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, move |_, info| {
            if let Some(event) = info
                .event()
                .filter(|e| e.type_() == gst::EventType::Segment)
            {
                let mut gate = entered.lock().unwrap();
                (gate.at, gate.begun) = (Some(event.seqnum()), false);
                if gate.first && gate.open[0].is_none() {
                    gate.open[0] = gate.at;
                }
            }
            gst::PadProbeReturn::Ok
        });
        let show = {
            let (gate, out, turns) = (gate.clone(), out.clone(), turns.clone());
            // A pause prerolls the picture after the one that shows. Only a move shows that one.
            move |sample: gst::Sample, rests: bool| {
                let mut gate = gate.lock().unwrap();
                if rests && (gate.begun || gate.at != gate.open[0]) {
                    return;
                }
                let (at, begun) = (gate.at, std::mem::replace(&mut gate.begun, true));
                if let Some(at) = at.filter(|_| !begun) {
                    let _ = turns.send(Turn::Arrived(at));
                }
                if at.is_some() && gate.open.contains(&at) {
                    if let Some(picture) = picture(sample) {
                        out(Said::Picture(picture));
                    }
                }
            }
        };
        let moved = show.clone();
        sink.set_callbacks(
            AppSinkCallbacks::builder()
                .new_preroll(move |sink| {
                    moved(sink.pull_preroll().map_err(|_| gst::FlowError::Eos)?, true);
                    Ok(gst::FlowSuccess::Ok)
                })
                .new_sample(move |sink| {
                    show(sink.pull_sample().map_err(|_| gst::FlowError::Eos)?, false);
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        // A camera can record on its side and say so in the file.
        let turned = gst::ElementFactory::make("videoflip").build()?;
        turned.set_property_from_str("video-direction", "auto");
        // Only the third version follows the renditions of a stream.
        let playbin = if remote { "playbin3" } else { "playbin" };
        let pipe = gst::ElementFactory::make(playbin)
            .property("uri", uri)
            .property("video-filter", &turned)
            .property("video-sink", &sink)
            .property("volume", facts.volume)
            .build()?;
        pipe.set_property_from_str("flags", "video+audio+soft-volume");
        if let Some(room) = room {
            stream::start_best(&pipe, room);
        }
        let bus = pipe.bus().unwrap();
        bus.set_sync_handler(move |_, message| {
            use gst::MessageType as M;
            if matches!(
                message.type_(),
                M::Error | M::Eos | M::SegmentDone | M::AsyncDone | M::Buffering
            ) {
                let _ = turns.send(Turn::Bus(message.clone()));
            }
            gst::BusSyncReply::Drop
        });
        let run = Self {
            pipe,
            remote,
            starved: false,
            gate,
            out,
            facts,
            length: None,
            early: None,
            span: Span { start: 0., end: 0. },
            next: None,
            seek: None,
            arrived: false,
            done: None,
            queued: None,
            plays: false,
            rests: false,
            told: Instant::now(),
            still: (0., Instant::now()),
        };
        // A file that cannot open says why on the bus.
        let _ = run.pipe.set_state(gst::State::Paused);
        Ok(run)
    }

    fn say(&self, event: EventKind, time: Option<f64>) {
        (self.out)(Said::Event(event, time));
    }

    fn hear(&mut self, turn: Turn) {
        match turn {
            Turn::Facts(facts) => self.follow(facts),
            Turn::Seek(second) if self.length.is_none() => {
                self.early = Some(second);
                self.skip();
            }
            Turn::Seek(second) => self.go(second),
            Turn::Arrived(at) if Some(at) == self.seek => {
                self.arrived = true;
                self.tell(self.position());
                self.runs();
            }
            Turn::Arrived(at) => {
                if let Some((_, span)) = self.queued.take_if(|(queued, _)| *queued == at) {
                    self.seek = Some(at);
                    match self.wanted() {
                        Some(next) => {
                            self.enter(next);
                            match next == span {
                                true => self.guard(),
                                false => self.jump(next.start),
                            }
                        }
                        None => self.rest(),
                    }
                }
            }
            Turn::Bus(message) if self.owns(&message) => self.heard(&message),
            Turn::Bus(_) => {}
            Turn::End => {}
        }
    }

    /// Keeps the first segment back, because the app wants another part while the video opens.
    fn skip(&self) {
        *self.gate.lock().unwrap() = Gate::default();
    }

    /// Whether the demuxer has failed before anything has played.
    fn lost(&self, message: &gst::Message) -> bool {
        self.length.is_none()
            && message.type_() == gst::MessageType::Error
            && self.owns(message)
            && stream::is_demuxer(message.src())
    }

    /// Whether the message is from this pipeline, and not from one that it replaces.
    fn owns(&self, message: &gst::Message) -> bool {
        let source = message.src();
        source.is_some_and(|s| s == &self.pipe || s.has_as_ancestor(&self.pipe))
    }

    fn heard(&mut self, message: &gst::Message) {
        use gst::MessageView as M;
        match message.view() {
            M::AsyncDone(_) if self.length.is_none() => {
                let length = self.pipe.query_duration::<gst::ClockTime>();
                let length = length.map_or(f64::INFINITY, seconds);
                self.length = Some(length);
                if length.is_finite() {
                    self.say(EventKind::Durationchange, Some(length));
                }
                self.span = Span::of(self.facts.part, length);
                let time = self.early.take().or(self.facts.time);
                let first = self.gate.lock().unwrap().open[0];
                match first {
                    Some(first) => (self.seek, self.arrived) = (Some(first), true),
                    None => self.jump(self.within(time.unwrap_or(self.span.start))),
                }
                if !self.facts.paused {
                    self.play();
                }
            }
            M::SegmentDone(_) => self.done = Some(message.seqnum()),
            M::Buffering(buffering) => {
                let starved = buffering.percent() < 100;
                if starved != std::mem::replace(&mut self.starved, starved) && self.plays {
                    self.run();
                    self.runs();
                }
            }
            M::Eos(_) if self.plays && !self.remote => self.rest(),
            M::Eos(_) if self.plays && Some(message.seqnum()) == self.seek => match self.wanted() {
                Some(next) => {
                    self.enter(next);
                    self.jump(next.start);
                }
                None => self.rest(),
            },
            M::Error(error) => {
                eprintln!("exact: video {}: {}", self.facts.source, error.error());
                let _ = self.pipe.set_state(gst::State::Null);
                // Without a length, nothing that the app asks later starts the player.
                (self.plays, self.length) = (false, None);
                self.say(EventKind::Error, None);
            }
            _ => {}
        }
    }

    /// Queues what follows, or stops, when the end is near. Answers how long nothing is due.
    fn step(&mut self) -> Option<Duration> {
        if !self.plays || !self.arrived && self.done != self.seek {
            return None;
        }
        if !self.arrived {
            // The sink has no time of its own before its first picture. A move behind the last
            // one of the file brings none.
            let wait = PICTURE.saturating_sub(self.told.elapsed());
            if !wait.is_zero() {
                return Some(wait);
            }
            self.arrived = true;
        }
        let mut wait = TICK.saturating_sub(self.told.elapsed());
        if wait.is_zero() {
            self.tell(self.position());
            wait = TICK;
        }
        if self.queued.is_none() && self.done == self.seek {
            let next = self.wanted();
            let at = self.position();
            if at != self.still.0 {
                self.still = (at, Instant::now());
            }
            let left = match self.still.1.elapsed() > STILL {
                true => 0.,
                false => self.span.end - 2. * ROUNDING - at,
            };
            let left = left - if next.is_some() { LEAD } else { 0. };
            if left > 0. {
                let left = Duration::from_secs_f64(left.min(wait.as_secs_f64()));
                return Some(left.max(Duration::from_millis(1)));
            }
            match next {
                Some(next) => {
                    let seek = self.segment(gst::SeekFlags::SEGMENT, next.start, next.end);
                    self.queued = Some((seek.seqnum(), next));
                    self.guard();
                    self.send(seek);
                }
                None => {
                    self.rest();
                    return None;
                }
            }
        }
        Some(wait)
    }

    /// What plays after this part.
    fn wanted(&self) -> Option<Span> {
        self.next.or(self.facts.repeats.then_some(self.span))
    }

    fn follow(&mut self, facts: VideoFacts) {
        let old = std::mem::replace(&mut self.facts, facts);
        if old.volume != self.facts.volume {
            self.pipe.set_property("volume", self.facts.volume);
        }
        let Some(length) = self.length else {
            if self.facts.part != WHOLE || self.facts.time.is_some() {
                self.skip();
            }
            return;
        };
        let asked = Span::of(self.facts.part, length);
        let time = self.facts.time.filter(|_| old.time != self.facts.time);
        let mut starts = self.facts.repeats && !old.repeats && self.rests && !self.facts.paused;
        if asked != self.next.unwrap_or(self.span) {
            self.next = (asked != self.span).then_some(asked);
            if !self.plays {
                if let Some(next) = self.next.take() {
                    self.span = next;
                    if time.is_none() {
                        self.jump(next.start);
                    }
                    starts = !self.facts.paused;
                }
            }
        }
        if let Some(time) = time {
            self.go(time);
            // A video that starts with a move plays from there, also at the end of its part.
            self.rests &= !starts;
        }
        if self.facts.paused && self.plays {
            let _ = self.pipe.set_state(gst::State::Paused);
            self.plays = false;
            self.tell(self.position());
            self.say(EventKind::Pause, None);
        } else if !self.facts.paused && !self.plays && (starts || old.paused) {
            self.play();
        }
        self.guard();
    }

    fn play(&mut self) {
        if self.rests {
            self.jump(self.span.start);
        }
        self.plays = true;
        self.told = Instant::now();
        self.still.1 = self.told;
        self.run();
        self.say(EventKind::Play, None);
        self.runs();
    }

    /// Starts the clock, or stops it while a stream waits for data.
    fn run(&self) {
        let _ = self.pipe.set_state(match self.starved {
            true => gst::State::Paused,
            false => gst::State::Playing,
        });
    }

    /// Tells the app that the pictures move.
    fn runs(&self) {
        if self.plays && self.arrived && !self.starved {
            self.say(EventKind::Playing, Some(self.position()));
        }
    }

    /// Moves to a time that the app names. One in the next part starts that part.
    fn go(&mut self, second: f64) {
        if let Some(next) = self
            .next
            .take_if(|next| (next.start..next.end).contains(&second))
        {
            self.span = next;
        }
        self.jump(self.within(second));
        self.rests = !self.plays && second >= self.span.end;
    }

    fn within(&self, second: f64) -> f64 {
        second.min(self.span.end - LAST).max(self.span.start)
    }

    fn enter(&mut self, next: Span) {
        if next != self.span {
            self.tell(self.span.end);
            self.say(EventKind::Ended, None);
            (self.span, self.next) = (next, None);
        }
    }

    fn rest(&mut self) {
        let _ = self.pipe.set_state(gst::State::Paused);
        let played = std::mem::replace(&mut self.plays, false);
        self.rests = true;
        self.tell(self.position());
        // The app can pause just before the player hears that the part has ended.
        if played {
            self.say(EventKind::Pause, None);
        }
        self.say(EventKind::Ended, None);
    }

    fn jump(&mut self, second: f64) {
        let kind = match self.remote {
            true => gst::SeekFlags::empty(),
            false => gst::SeekFlags::SEGMENT,
        };
        let seek = self.segment(gst::SeekFlags::FLUSH | kind, second, self.span.end);
        self.seek = Some(seek.seqnum());
        (self.arrived, self.rests, self.queued) = (false, false, None);
        self.told = Instant::now();
        self.still.1 = self.told;
        self.guard();
        self.send(seek);
    }

    fn segment(&self, flags: gst::SeekFlags, start: f64, end: f64) -> gst::Event {
        let time = |second: f64| gst::ClockTime::from_nseconds((second * 1e9) as u64);
        // An open end would keep the one of the segment before.
        let stop = match end.is_finite() {
            true => Some(time(end - ROUNDING)),
            false => gst::ClockTime::NONE,
        };
        gst::event::Seek::new(
            1.,
            flags | gst::SeekFlags::ACCURATE,
            gst::SeekType::Set,
            time(start + ROUNDING),
            gst::SeekType::Set,
            stop,
        )
    }

    fn send(&mut self, seek: gst::Event) {
        if !self.pipe.send_event(seek) {
            eprintln!(
                "exact: video {}: the file cannot be searched",
                self.facts.source
            );
            self.say(EventKind::Error, None);
        }
    }

    /// Keeps the pictures of a queued segment back if the app has set another part since.
    fn guard(&self) {
        let queued = self.queued.filter(|(_, span)| self.wanted() == Some(*span));
        self.gate.lock().unwrap().open = [self.seek, queued.map(|(seek, _)| seek)];
    }

    fn position(&self) -> f64 {
        let end = self.span.end;
        if self.rests && end.is_finite() {
            return end;
        }
        let at = self.pipe.query_position::<gst::ClockTime>();
        at.map_or(self.span.start, seconds)
            .clamp(self.span.start, end)
    }

    fn tell(&mut self, time: f64) {
        self.told = Instant::now();
        self.say(EventKind::Timeupdate, Some(time));
    }
}

fn seconds(time: gst::ClockTime) -> f64 {
    time.nseconds() as f64 / 1e9
}

/// The bytes of a picture, which has one plane.
struct Plane(VideoFrame<gstreamer_video::video_frame::Readable>);

impl AsRef<[u8]> for Plane {
    fn as_ref(&self) -> &[u8] {
        self.0.plane_data(0).unwrap_or_default()
    }
}

pub(super) fn picture(sample: gst::Sample) -> Option<Picture> {
    let info = VideoInfo::from_caps(sample.caps()?).ok()?;
    let frame = VideoFrame::from_buffer_readable(sample.buffer_owned()?, &info).ok()?;
    let (width, height) = (frame.width(), frame.height());
    let stride = usize::try_from(*frame.plane_stride().first()?).ok()?;
    // The length of a plane follows from its rows. A shorter buffer would be read past its end.
    let bytes = frame.plane_offset().first()? + stride * height as usize;
    let whole = stride >= width as usize * 4 && frame.buffer().size() >= bytes;
    whole.then(|| Picture {
        size: (width as i32, height as i32),
        stride,
        rgbx: glib::Bytes::from_owned(Plane(frame)),
    })
}
