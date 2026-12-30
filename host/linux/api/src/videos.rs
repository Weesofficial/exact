//! The videos that a GTK window plays from the app's own files and from the web (LLP 1042).
use super::{images, read_url, App, Plan, PropId, Refusals};
use exact_core_plan::{native_tables::is_audio, AdmissionSite, BindingKey};
use exact_plan::{BindingsRow, EventKind, NodesId, NodesRow};
use exact_schema::NodeType;
use std::{collections::BTreeSet, path::Path};

/// Ends the protocol of a presenter that links the video player.
pub const PART: &str = "+video";
pub const REPAIR: &str =
    "This presenter was built without the video player. Install it again with the `videos` Cargo feature.";

const WINDOW: &str = "This Linux window plays no video. An app plays none with a collection, an account, native modules, live activities, signed updates, server regions or a game. Leave the video out of the Linux entry.";
const SOURCE: &str = "Linux plays a video from the app's own files or from an https address. Give it a literal `src`, or a choice of literals, such as \"assets/clip.mp4\" or \"https://example.com/clip.m3u8\". A file of the app is an .mp4, .m4v, .mov or .webm.";
const START: &str = "Remove `-exact-video-start` from the video. On Linux it chooses the start of an https .m3u8 stream, which this `src` does not name.";
/// What the admission calls a video that asks for the system's controls.
pub const CONTROLS: &str = "value.prop.controls";
pub const CONTROLS_REPAIR: &str = "Linux draws no playback controls. Remove `controls` from the video, or set it to the literal `false`, and put the actions on buttons.";
const EVENT: &str = "Put this handler on a `video`.";

fn node(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::Video as u8 && !is_audio(plan, node)
}

pub fn used(plan: &Plan) -> bool {
    plan.nodes.iter().any(|n| node(plan, &n))
}

/// The files that the videos of the app name, which the build puts beside the app.
pub fn files(plan: &Plan) -> BTreeSet<String> {
    let videos = plan.nodes.iter().filter(|n| node(plan, n));
    let sources = videos.filter_map(|n| sources(plan, &n)).flatten();
    sources.filter(|source| !read_url(source)).collect()
}

/// Whether a video comes from a web address.
pub fn remote(plan: &Plan) -> bool {
    let mut videos = plan.nodes.iter().filter(|n| node(plan, n));
    videos.any(|n| sources(plan, &n).is_some_and(|all| all.iter().any(|s| read_url(s))))
}

/// The files and addresses that a video can play, or none if it names anything else.
fn sources(plan: &Plan, node: &NodesRow) -> Option<BTreeSet<String>> {
    let mut bindings = node.bindings.iter().map(|id| plan.binding(id));
    let source = bindings.find(|b| b.is_prop(PropId::Src))?;
    let files = images::sources(plan, node, &source)?;
    let plays = |file: &String| {
        if read_url(file) {
            return true;
        }
        // Cameras write `.MP4` and `.MOV`.
        let kind = file
            .rsplit_once('.')
            .map(|(_, kind)| kind.to_ascii_lowercase());
        file.starts_with("assets/")
            && !file.split('/').any(|part| part == "..")
            && matches!(kind.as_deref(), Some("mp4" | "m4v" | "mov" | "webm"))
    };
    // A picked file has no name before the app runs.
    (!files.is_empty() && files.iter().all(plays)).then_some(files)
}

pub(super) fn admit(app: &App, plan: &Plan) -> Result<(), Refusals> {
    let whole = match window(app, plan) {
        false => Err(WINDOW),
        true if cfg!(not(feature = "videos")) => Err(REPAIR),
        true => Ok(()),
    };
    check(plan, whole)
}

/// Refuses each video whose file is not in the app's folder.
pub(super) fn held(root: &Path, plan: &Plan) -> Result<(), Refusals> {
    let mut refusals = Refusals::default();
    for (index, row) in plan.nodes.iter().enumerate() {
        let named = node(plan, &row).then(|| sources(plan, &row)).flatten();
        for file in named.unwrap_or_default() {
            if !read_url(&file) && !root.join(&file).is_file() {
                let why = format!(
                    "The app has no file `{file}`. Add the file to the app or correct its path."
                );
                refusals.check(AdmissionSite::Node(NodesId(index as u32)), Err(why));
            }
        }
    }
    refusals.finish()
}

/// Why no window plays a video of this plan or sends one of its events.
pub fn refusals(plan: &Plan) -> Refusals {
    check(plan, Ok(())).err().unwrap_or_default()
}

fn check(plan: &Plan, window: Result<(), &str>) -> Result<(), Refusals> {
    let mut refusals = Refusals::default();
    for (index, row) in plan.nodes.iter().enumerate() {
        let id = NodesId(index as u32);
        if node(plan, &row) {
            let plays = window.and_then(|()| {
                let sources = sources(plan, &row).ok_or(SOURCE)?;
                let mut bindings = row.bindings.iter().map(|id| plan.binding(id));
                let best = bindings.any(|b| b.is_prop(PropId::VideoStart));
                match best && !sources.iter().any(|source| stream(source)) {
                    true => Err(START),
                    false => Ok(()),
                }
            });
            refusals.check(AdmissionSite::Node(id), plays.map_err(String::from));
            continue;
        }
        if is_audio(plan, &row) {
            continue;
        }
        for handler in row.handlers.iter() {
            use EventKind::{Durationchange, Ended, Pause, Play, Playing, Timeupdate};
            let result = match plan.handler(handler).event {
                Play | Playing | Pause | Ended | Timeupdate | Durationchange => Err(EVENT.into()),
                _ => Ok(()),
            };
            refusals.check(AdmissionSite::Handler(id, handler), result);
        }
    }
    refusals.finish()
}

/// Whether `source` is the address of an HLS playlist.
fn stream(source: &str) -> bool {
    let path = source.split('?').next().unwrap_or_default();
    read_url(source) && path.to_ascii_lowercase().ends_with(".m3u8")
}

/// Whether the player of a video reads this binding. The checks of every element have the others.
pub(super) fn takes(plan: &Plan, row: &NodesRow, binding: &BindingsRow) -> bool {
    use PropId::*;
    let read = [
        Src,
        Paused,
        Autoplay,
        Loop,
        Muted,
        Volume,
        CurrentTime,
        StartTime,
        EndTime,
        Playsinline,
        VideoStart,
        Controls,
    ];
    node(plan, row) && read.iter().any(|&prop| binding.is_prop(prop))
}

fn window(app: &App, plan: &Plan) -> bool {
    let provider = app.provider(plan);
    let own = match &app.payload {
        None => true,
        #[cfg(feature = "facts")]
        Some(super::Payload::Facts(_)) => true,
        #[cfg(feature = "script")]
        Some(super::Payload::Script(_) | super::Payload::Documents(..)) => true,
        #[cfg(feature = "queries")]
        Some(super::Payload::Queries(_)) => true,
        Some(_) => false,
    };
    own && app.world.is_none() && app.regions.is_none() && !provider.collection()
}
