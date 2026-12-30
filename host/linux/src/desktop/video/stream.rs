//! The start of an HLS stream (LLP 1042).
use gstreamer::{self as gst, prelude::*};
use std::sync::{Arc, Mutex};

/// The box of a video in pixels of the screen.
#[derive(Clone, Copy)]
pub(in crate::desktop) struct Room {
    pub size: (u32, u32),
    /// The picture fills the box, and its edges can lie outside.
    pub cover: bool,
}

/// The longest master playlist that the host reads. A longer one keeps the ordinary start.
const LIMIT: usize = 128 << 10;

/// Starts the streams of `pipe` at the sharpest rendition that fits `room`. The demuxer has the
/// master playlist before it chooses, so the host reads it there and asks the server for nothing.
pub(super) fn start_best(pipe: &gst::Element, room: Room) {
    let Some(bin) = pipe.dynamic_cast_ref::<gst::Bin>() else {
        return;
    };
    bin.connect_deep_element_added(move |_, _, demuxer| {
        if !is_demuxer(Some(demuxer.upcast_ref())) {
            return;
        }
        let (Some(pad), demuxer) = (demuxer.static_pad("sink"), demuxer.downgrade()) else {
            return;
        };
        let master = Arc::new(Mutex::new(Vec::new()));
        let kinds = gst::PadProbeType::BUFFER | gst::PadProbeType::EVENT_DOWNSTREAM;
        pad.add_probe(kinds, move |_, info| {
            let mut master = master.lock().unwrap();
            if let Some(bytes) = info.buffer().and_then(|b| b.map_readable().ok()) {
                if master.len() + bytes.len() > LIMIT {
                    return gst::PadProbeReturn::Remove;
                }
                master.extend_from_slice(&bytes);
            }
            let ends = info
                .event()
                .is_some_and(|e| e.type_() == gst::EventType::Eos);
            if !ends {
                return gst::PadProbeReturn::Ok;
            }
            let best = best(&String::from_utf8_lossy(&master), room);
            if let (Some(demuxer), Some(best)) = (demuxer.upgrade(), best) {
                demuxer.set_property("start-bitrate", best);
            }
            gst::PadProbeReturn::Remove
        });
    });
}

/// Whether `object` reads HLS playlists.
pub(super) fn is_demuxer(object: Option<&gst::Object>) -> bool {
    let factory = object.and_then(|o| o.downcast_ref::<gst::Element>()?.factory());
    factory.is_some_and(|f| f.name() == "hlsdemux2")
}

/// The `BANDWIDTH` of the largest rendition that fits, or of the smallest if none does.
pub(super) fn best(master: &str, room: Room) -> Option<u32> {
    let (width, height) = room.size;
    if width == 0 || height == 0 {
        return None;
    }
    let renditions = master.lines().filter_map(|line| {
        let list = line.trim_end().strip_prefix("#EXT-X-STREAM-INF:")?;
        let (w, h) = attribute(list, "RESOLUTION")?.split_once('x')?;
        let (w, h) = (w.parse::<u32>().ok()?, h.parse::<u32>().ok()?);
        let fits = match room.cover {
            true => w <= width || h <= height,
            false => w <= width && h <= height,
        };
        let rate = attribute(list, "BANDWIDTH")?.parse::<u32>().ok()?;
        Some((fits, u64::from(w) * u64::from(h), rate))
    });
    let renditions: Vec<_> = renditions.collect();
    let fitting = renditions.iter().filter(|r| r.0).max();
    let best = fitting.or_else(|| renditions.iter().min())?;
    Some(best.2)
}

/// A value of an attribute list. A quoted value can hold commas.
fn attribute<'a>(list: &'a str, name: &str) -> Option<&'a str> {
    let mut quoted = false;
    let mut fields = list.split(move |c| {
        quoted ^= c == '"';
        c == ',' && !quoted
    });
    fields.find_map(|field| field.trim_start().strip_prefix(name)?.strip_prefix('='))
}
