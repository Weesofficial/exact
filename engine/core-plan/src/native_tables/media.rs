//! What an app asks of its video and audio players.
use super::*;

/// Contract lowers audio to a video leaf with a fixed semantic tag (LLP 1042).
pub fn is_audio(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == crate::vocab::NodeType::Video as u8
        && crate::sites::literal_text(plan, node, crate::vocab::PropId::SemanticTag)
            == Some("audio")
}

pub fn uses_audio(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| is_audio(plan, &node))
}

/// Whether the app reads how loud an audio plays. `reads` knows the call by its package and name.
/// The app needs an audio for each `id` that it reads.
#[cfg(not(exact_core_product))]
pub fn reads_audio_level(
    plan: &Plan,
    reads: impl Fn(&str, &str) -> bool,
) -> Result<bool, &'static str> {
    let mut calls = plan.modules.iter();
    let Some(call) = calls.find(|m| reads(plan.str(m.package), plan.str(m.declared))) else {
        return Ok(false);
    };
    let source = plan.sources[call.source.0 as usize].name;
    let levels = plan.resources.iter().filter(|r| r.source == source);
    for id in levels.map(|level| level_id(plan, &level)) {
        // A computed id can be any.
        let heard = plan.nodes.iter().any(|node| {
            let own = node_bindings(plan, &node).filter(|b| b.is_prop(PropId::Id));
            is_audio(plan, &node)
                && own.last().is_some_and(|own| {
                    id.zip(literal_string(plan, own.expr))
                        .is_none_or(|(id, own)| id == own)
                })
        });
        if !heard {
            return Err("playbackLevel needs a sound. Pass the id of an audio.");
        }
    }
    Ok(true)
}

/// The `id` that this resource reads, or none if the app computes it.
#[cfg(not(exact_core_product))]
fn level_id<'a>(plan: &'a Plan, level: &exact_plan::ResourcesRow) -> Option<&'a str> {
    let mut id = None;
    for arg in level.args.iter() {
        let (code, _) = plan.read_code_at(plan.args[arg.0 as usize].expr);
        for ins in exact_plan::bytecode::instructions_of(code) {
            let ins = ins.ok()?;
            match ins.op {
                Opcode::Str if id.is_none() => id = Some(plan.str(StrId(ins.args[0] as u32))),
                Opcode::Record | Opcode::Return => {}
                _ => return None,
            }
        }
    }
    id
}

#[cfg(feature = "desktop-audio")]
pub(crate) fn desktop_media(plan: &Plan, n: &NodesRow, tables: &NativeTables) -> bool {
    use crate::vocab::PropId::*;
    use EventKind::*;
    (tables.desktop_video || is_audio(plan, n))
        && node_bindings(plan, &n).all(|b| {
            b.kind != BindingKind::Prop
                || match crate::vocab::PropId::from_wire(b.id) {
                    Some(SemanticTag | Src | Paused | Id | TestId) => true,
                    Some(Volume | Muted) => tables.media_volume,
                    Some(PlaybackRate) => tables.media_rate,
                    _ => false,
                }
        })
        && n.handlers.iter().all(|id| match plan.handler(id).event {
            Error => true,
            event => tables.media_target_error(event).is_some(),
        })
}

/// A carried column alone cannot configure the native player (LLP 1258.003 D4).
#[cfg(not(exact_core_product))]
pub(crate) fn check_video(
    plan: &Plan,
    node: NodesId,
    host: crate::AdmissionHost,
    admission: &mut crate::Admission,
    site: &mut impl FnMut(crate::AdmissionSite, &str),
) {
    use crate::AdmissionHost::{AndroidCanvas, AppKit, UIKit};
    use PropId::*;
    if !matches!(host, UIKit | AppKit | AndroidCanvas) {
        return;
    }
    for id in plan.node(node).bindings.iter() {
        let b = plan.binding(id);
        if b.kind != BindingKind::Prop {
            continue;
        }
        match PropId::from_wire(b.id) {
            Some(Disablepictureinpicture) => continue,
            Some(StartTime | EndTime) => continue,
            Some(Alpha) if host == AndroidCanvas => continue,
            Some(CanStartPictureInPictureAutomaticallyFromInline) if host != AppKit => continue,
            Some(
                Preload
                | Alpha
                | Crossorigin
                | Controlslist
                | Disableremoteplayback
                | PreservesPitch
                | PlaybackVisibilityThreshold
                | PreferredPeakBitRate
                | PreferredForwardBufferDuration
                | AutomaticallyWaitsToMinimizeStalling
                | RequiresLinearPlayback
                | ShowsTimecodes
                | AllowsVideoFrameAnalysis
                | ExitsFullScreenWhenPlaybackEnds
                | CanStartPictureInPictureAutomaticallyFromInline
                | PreventsDisplaySleepDuringVideoPlayback,
            ) => {
                let key = crate::ordinal("video", crate::catalog::PROPS, b.id);
                site(crate::AdmissionSite::NodeBinding(node, id), &key);
                admission.count(key, 1, false);
            }
            _ => {}
        }
    }
}

/// Target checks and prebuilt hosts explain the same player restriction.
#[cfg(not(exact_core_product))]
pub fn video_repair(key: &str) -> Option<alloc::string::String> {
    let name = key.strip_prefix("video.")?;
    if name == "canStartPictureInPictureAutomaticallyFromInline" {
        return Some(alloc::format!("macOS has no automatic entry from inline video. Remove `{name}` and use the player's button or `requestPictureInPicture`."));
    }
    Some(alloc::format!("Remove `{name}` from the video."))
}

pub fn video_start(plan: &Plan) -> bool {
    crate::binds_property(plan, PropId::VideoStart)
}

/// Whether a video shows a picture before it plays.
pub fn video_poster(plan: &Plan) -> bool {
    crate::binds_property(plan, PropId::Poster)
}

/// Whether the file of a video holds its own mask.
pub fn stacked_video(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        node.node_type == crate::vocab::NodeType::Video as u8
            && crate::sites::literal_text(plan, &node, PropId::Alpha) == Some("stacked")
    })
}

pub fn requests_playback_controls(plan: &Plan, binding: &BindingsRow) -> bool {
    binding.is_prop(crate::vocab::PropId::Controls)
        && crate::literal_value(plan, binding) != Some(exact_plan::Value::Bool(false))
}

/// The events of a player, with their handler keys.
pub(crate) const PLAYER_EVENTS: [(EventKind, &str); 6] = [
    (EventKind::Play, "handlers.event.play"),
    (EventKind::Playing, "handlers.event.playing"),
    (EventKind::Pause, "handlers.event.pause"),
    (EventKind::Ended, "handlers.event.ended"),
    (EventKind::Timeupdate, "handlers.event.timeupdate"),
    (EventKind::Durationchange, "handlers.event.durationchange"),
];

pub const BUFFER_EVENTS: [(EventKind, &str); 1] = [(EventKind::Waiting, "handlers.event.waiting")];

pub(crate) fn player_event(event: EventKind) -> bool {
    PLAYER_EVENTS.iter().any(|row| row.0 == event)
}

pub fn buffer_event(event: EventKind) -> bool {
    BUFFER_EVENTS.iter().any(|row| row.0 == event)
}

/// Only video elements support these events on Apple hosts.
pub(crate) const SEEK_EVENT: (EventKind, &str) = (EventKind::Seeked, "handlers.event.seeked");
pub(crate) const SPEED_EVENT: (EventKind, &str) =
    (EventKind::Ratechange, "handlers.event.ratechange");

/// The events of a video that floats above other apps, with their handler keys.
pub const PICTURE_EVENTS: [(EventKind, &str); 3] = [
    (
        EventKind::Enterpictureinpicture,
        "handlers.event.enterpictureinpicture",
    ),
    (
        EventKind::Leavepictureinpicture,
        "handlers.event.leavepictureinpicture",
    ),
    (
        EventKind::Pictureinpictureerror,
        "handlers.event.pictureinpictureerror",
    ),
];

pub(crate) fn picture_event(event: EventKind) -> bool {
    PICTURE_EVENTS.iter().any(|row| row.0 == event)
}

/// Whether the app floats a video itself or hears of it.
#[cfg(not(exact_core_no_std))]
pub fn drives_picture(plan: &Plan) -> bool {
    plan.handlers.iter().any(|h| picture_event(h.event))
        || crate::any_command(plan, |name, _| {
            matches!(name, "requestPictureInPicture" | "exitPictureInPicture")
        })
}

/// A video can float on Home, even without a command or handler.
#[cfg(not(exact_core_no_std))]
pub fn automatic_picture(plan: &Plan) -> bool {
    plan.bindings.iter().any(|b| {
        b.is_prop(PropId::CanStartPictureInPictureAutomaticallyFromInline)
            && crate::literal_value(plan, &b) != Some(exact_plan::Value::Bool(false))
    })
}

#[cfg(not(exact_core_no_std))]
pub fn android_picture(plan: &Plan) -> bool {
    drives_picture(plan) || automatic_picture(plan)
}

/// Whether the system's controls of a video can float it. `named` asks for a video that names
/// `disablepictureinpicture` itself.
#[cfg(not(exact_core_product))]
pub fn picture_button(plan: &Plan, named: bool) -> bool {
    plan.nodes.iter().any(|node| {
        let last = |id| node_bindings(plan, &node).filter(|b| b.is_prop(id)).last();
        let off = last(PropId::Disablepictureinpicture).map(|b| crate::literal_value(plan, &b));
        !is_audio(plan, &node)
            && last(PropId::Controls).is_some_and(|b| requests_playback_controls(plan, &b))
            && off != Some(Some(exact_plan::Value::Bool(true)))
            && (!named || off.is_some())
    })
}

/// Bindings that select the part of a video to play, including those in inactive arms.
pub fn video_parts(
    plan: &Plan,
) -> impl Iterator<Item = (exact_plan::BindingsId, &'static str)> + '_ {
    media_parts(plan, false)
}

pub fn media_parts(
    plan: &Plan,
    audio: bool,
) -> impl Iterator<Item = (exact_plan::BindingsId, &'static str)> + '_ {
    plan.nodes
        .iter()
        .filter(move |node| {
            node.node_type == NodeType::Video as u8 && is_audio(plan, node) == audio
        })
        .flat_map(|node| node.bindings.iter())
        .filter_map(|id| {
            let b = plan.binding(id);
            let key = if b.is_prop(PropId::StartTime) {
                "prop.startTime"
            } else if b.is_prop(PropId::EndTime) {
                "prop.endTime"
            } else {
                return None;
            };
            Some((id, key))
        })
}

/// Whether the app listens to the player of this video or audio.
pub fn hears_player(plan: &Plan, node: &NodesRow) -> bool {
    let mut events = node.handlers.iter().map(|id| plan.handler(id).event);
    node.node_type == NodeType::Video as u8
        && events.any(|event| {
            event == EventKind::Error
                || player_event(event)
                || (event == SPEED_EVENT.0 || event == SEEK_EVENT.0) && !is_audio(plan, node)
        })
}

/// Whether a video or an audio of the app has a handler.
pub fn uses_player_events(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| hears_player(plan, &node))
}

/// Whether an audio of the app binds `currentTime`.
#[cfg(not(exact_core_no_std))]
pub(crate) fn moves_audio(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        is_audio(plan, &node)
            && node_bindings(plan, &node).any(|b| b.is_prop(crate::vocab::PropId::CurrentTime))
    })
}

/// Whether this audio plays its whole file. Android plays no part of one.
pub(crate) fn whole_audio(plan: &Plan, node: &NodesRow) -> bool {
    !node_bindings(plan, node).any(|b| {
        [PropId::StartTime, PropId::EndTime]
            .iter()
            .any(|&id| b.is_prop(id))
    })
}

/// Only an app that is built for this plan can carry the foreground player.
pub fn foreground_audio(plan: &Plan, node: &NodesRow) -> bool {
    let portable = cfg!(not(any(target_os = "ios", target_os = "android")));
    (portable || cfg!(exact_audio))
        && node
            .handlers
            .iter()
            .map(|id| plan.handler(id).event)
            // The host checks support for each event separately from the audio element.
            .all(|event| {
                matches!(event, EventKind::Error | EventKind::Seeked)
                    || player_event(event)
                    || buffer_event(event)
            })
        && node_bindings(plan, node).all(|b| audio_takes(plan, &b))
}

/// Whether a player takes this binding. `preload` is a hint that HTML lets a player ignore.
pub fn audio_takes(plan: &Plan, b: &BindingsRow) -> bool {
    use crate::vocab::PropId::*;
    b.kind != BindingKind::Prop
        || match crate::vocab::PropId::from_wire(b.id) {
            Some(
                SemanticTag | Src | Paused | Autoplay | Loop | Muted | Volume | PlaybackRate
                | CurrentTime | StartTime | EndTime | Id | TestId | AccessibilityLabel | MediaTitle
                | MediaArtist | MediaAlbum | MediaArtwork | Preload,
            ) => true,
            Some(Controls) => !requests_playback_controls(plan, b),
            _ => false,
        }
}
