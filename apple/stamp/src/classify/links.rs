//! What a plan needs that a shared host does not link, with the way to get it.
use super::*;

pub fn unlinked_template(plan: &Plan) -> Option<(&'static str, &'static str)> {
    plan.nodes.iter().any(|node| exact_core_plan::presentation::template_scale(plan, &node).is_some())
        .then_some((
            "node.template",
            "For a share `template`, build a standalone iOS app from source without a collection, Canvas or world. Otherwise use a visible `column` and share text where pictures are unavailable.",
        ))
}

pub fn unlinked_delivery(plan: &Plan) -> Option<(&'static str, &'static str)> {
    let key = exact_core_plan::delivery_check_key(plan)?;
    Some((key, "To use deliveryCheck() or checkStatus on iOS, add a signed delivery.json beside app.contract and build a standalone app."))
}

pub const STRIP_REMEDY: &str = "Build a standalone UIKit app to window a horizontal list, or omit virtualized=true to build every item.";

pub fn unlinked_list_strip(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::lists::uses_strip(plan).then_some(("list.window-axis", STRIP_REMEDY))
}

/// An initial end position requires a host that answers placement requests
/// (LLP 1172.002.001). Following later appends is independent.
pub fn unlinked_list_placement(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::lists::starts_at_end(plan).then_some((
        "list.window-policy",
        r#"Opening a list with scroll-start="end" requires a per-app UIKit link with list placement. Use scroll-start="start" on this host."#,
    ))
}

pub fn unlinked_list_pins(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::lists::uses_pins(plan).then_some((
        "list.keep-mounted",
        "Build a standalone UIKit app for `keep-mounted`. For a bounded collection, omit `keep-mounted` and put the keyed loop in a `scroll`.",
    ))
}

pub fn unlinked_list_selection(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::lists::uses_selection(plan).then_some((
        "list.bind",
        "List `bind` requires a standalone UIKit app. On this host remove `bind` and use row buttons to toggle selected IDs.",
    ))
}

pub fn unlinked_split_reader(plan: &Plan) -> Option<(&'static str, &'static str)> {
    if plan.reads_split() {
        return Some((
            "splitCollapsed",
            "To use splitCollapsed, build a standalone UIKit app with the split presenter.",
        ));
    }
    plan.visits_follow_split().then_some((
        "visitVisible",
        "To use visitVisible in an app with a split, build a standalone UIKit app with the split presenter.",
    ))
}

pub fn unlinked_sidebar(plan: &Plan) -> Option<(&'static str, &'static str)> {
    use exact_core_plan::BindingKey;
    plan.bindings.iter().any(|b| b.is_prop(exact_schema::PropId::ListStyle) && b.direct_text(plan) == Some("sidebar")).then_some((
        "prop.listStyle",
        r#"Build a standalone UIKit app for `listStyle="sidebar"`. On this host use `listStyle="inset-grouped"`."#,
    ))
}

pub fn unlinked_pane_choice(plan: &Plan) -> Option<(&'static str, &'static str)> {
    plan.pane_slots().next().is_some().then_some((
        "paneHidden",
        "To use showPane, hidePane or paneHidden, build a standalone UIKit app with the split presenter.",
    ))
}

/// The size of an element, its visibility and a cut text need the geometry observer
/// (LLP 1258.003 D4).
pub fn unlinked_geometry(plan: &Plan) -> Option<(&'static str, &'static str)> {
    plan.handlers.iter().find_map(|h| match h.event {
        exact_plan::EventKind::Intersect => Some((
            "handlers.event.intersect",
            "Build a standalone UIKit app for `intersect`. For paging alone use `reachend=` on a virtualized list.",
        )),
        exact_plan::EventKind::Resize => Some((
            "handlers.event.resize",
            "Build a standalone UIKit app for `resize`. For the size of the window alone, read `exactViewport()`.",
        )),
        exact_plan::EventKind::Truncationchange => Some((
            "handlers.event.truncationchange",
            "Build a standalone UIKit app for `truncationchange`, or always offer the full text.",
        )),
        _ => None,
    })
}

pub fn unlinked_video_policy(plan: &Plan) -> Option<(&'static str, &'static str)> {
    plan.bindings
        .iter()
        .any(|b| b.is_prop(exact_schema::PropId::AudiovisualBackgroundPlaybackPolicy))
        .then_some((
            "prop.audiovisualBackgroundPlaybackPolicy",
            "Remove audiovisualBackgroundPlaybackPolicy or build a standalone iOS app.",
        ))
}

pub fn unlinked_audio(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::native_tables::uses_audio(plan)
        .then_some(("node.Audio", "Omit audio or build a standalone UIKit app."))
}

fn is_video(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    node.node_type == exact_schema::NodeType::Video as u8
        && !exact_core_plan::native_tables::is_audio(plan, node)
}

/// A shared host moves no video for a command.
pub fn unlinked_video_seek(plan: &Plan) -> Option<(&'static str, &'static str)> {
    let seeks = exact_core_plan::any_command(plan, |name, _| name == "fastSeek");
    (seeks && plan.nodes.iter().any(|n| is_video(plan, &n))).then_some((
        "command.fastSeek",
        "Build a standalone UIKit app to move a video with fastSeek.",
    ))
}

pub fn video_handles(plan: &Plan, event: exact_plan::EventKind) -> bool {
    plan.nodes
        .iter()
        .any(|n| is_video(plan, &n) && exact_core_plan::handles(plan, &n, event))
}

/// A shared host reports no playback of a video.
pub fn unlinked_video_events(plan: &Plan) -> Option<(&'static str, &'static str)> {
    let hears = |n: &_| exact_core_plan::native_tables::hears_player(plan, n) && is_video(plan, n);
    plan.nodes.iter().any(|n| hears(&n)).then_some((
        "handlers.player-unlinked",
        "Build a standalone UIKit app to receive playback events from a video.",
    ))
}

pub fn unlinked_video_start(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::native_tables::video_start(plan).then_some((
        "video.-exact-video-start",
        "Remove `-exact-video-start` or build a standalone iOS app.",
    ))
}

pub fn unlinked_video_poster(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::native_tables::video_poster(plan).then_some((
        "video.poster",
        "Remove `poster` from the video or build a standalone iOS app.",
    ))
}

/// A shared host plays whole files.
pub fn unlinked_video_part(plan: &Plan) -> Option<(&'static str, &'static str)> {
    let (_, key) = exact_core_plan::native_tables::video_parts(plan).next()?;
    Some((
        key,
        "Remove `startTime` and `endTime` from the video or build a standalone iOS app.",
    ))
}

pub fn unlinked_automatic_picture(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::native_tables::automatic_picture(plan).then_some((
        "video.canStartPictureInPictureAutomaticallyFromInline",
        "Remove `canStartPictureInPictureAutomaticallyFromInline` or build a standalone iOS app with the audio background mode.",
    ))
}

/// A shared host floats no video.
pub fn unlinked_video_picture(plan: &Plan) -> Option<(&'static str, &'static str)> {
    unlinked_automatic_picture(plan).or_else(|| {
        exact_core_plan::native_tables::drives_picture(plan).then_some((
            "command.requestPictureInPicture",
            "Build a standalone UIKit app to float a video above other apps.",
        ))
    })
}

pub fn unlinked_scene_capture(plan: &Plan) -> Option<(&'static str, &'static str)> {
    plan.resources
        .iter()
        .any(|row| {
            plan.str(row.source) == exact_plan::page::SOURCE
                && plan.field_index(row.ty, "screenCaptured").is_some()
        })
        .then_some((
            "resource.exactPage.screenCaptured",
            "Build a standalone UIKit app to read `exactPage().screenCaptured`, or omit the field.",
        ))
}

pub fn unlinked_brightness(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::binds_column(plan, exact_schema::PropId::Screenbrightness as u16).then_some((
        "prop.screenbrightness",
        "Omit `screenbrightness` or build a standalone UIKit app to set and restore screen brightness.",
    ))
}

/// A shared host has no session wake reader (LLP 1172.008.001 D2).
pub fn unlinked_wakelock(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::wakelock_required(plan).then_some((
        "prop.wakelock",
        "Omit `wakelock` or build a standalone UIKit app with a wake reader.",
    ))
}

/// Of the shared hosts, only that of `exact dev ios` has a sound player (LLP 1096 D8).
pub fn unlinked_sounds(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::sounds_required(plan).then_some((
        "table.sounds",
        "Omit the sounds or build a standalone UIKit app, which links a sound player.",
    ))
}

pub fn unlinked_field_decorations(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::field_decorations(plan).then_some((
        "prop.decorations",
        "Omit `decorations` or build a standalone iOS or macOS app with field decorations linked.",
    ))
}

/// A host without a face reader would show a link's text in place of its label (LLP 1045.000 D2).
pub fn unlinked_atom_faces(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::atom_faces(plan).then_some((
        "prop.atomFaces",
        "Omit `atoms` and `atomFaces` to show each link's text, or build a standalone app.",
    ))
}

/// Tier-2 text lays out glyphs of its own, with no attachment among them.
pub fn tier2_atom_faces(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::atom_faces(plan).then_some((
        "prop.atomFaces",
        "Tier-2 text cannot draw `atomFaces`. Remove them, or the styles that need Tier-2 text.",
    ))
}

/// A shared host has no bundle for the documents of an app (LLP 1253.002 D1).
pub fn unlinked_reader(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_link::reader::selected(plan).then_some((
        "host.ios.unpresented-iframe",
        "An `iframe` needs its own bundle for local documents. Build a standalone UIKit app without a collection, a `canvas` drawer or `worlds`.",
    ))
}

/// The shared shell has no per-window orientation reader (LLP 1172.008.001 D3).
pub fn unlinked_orientationlock(plan: &Plan) -> Option<(&'static str, &'static str)> {
    exact_core_plan::orientationlock_required(plan).then_some((
        "prop.orientationlock",
        "Omit `orientationlock` or build a standalone UIKit app with an orientation reader.",
    ))
}

/// Whether the plan binds any of these native properties.
pub fn uses_any_prop(plan: &Plan, props: &[exact_schema::PropId]) -> bool {
    plan.bindings
        .iter()
        .any(|b| b.kind == BindingKind::Prop && props.iter().any(|&prop| prop as u16 == b.id))
}

/// Style, visibility and gesture bindings select controller preferences (LLP 1105).
pub fn system_bars(plan: &Plan) -> bool {
    use exact_schema::PropId;
    uses_any_prop(
        plan,
        &[
            PropId::StatusBarStyle,
            PropId::SystemBarsHidden,
            PropId::DeferredGestureEdges,
        ],
    )
}
