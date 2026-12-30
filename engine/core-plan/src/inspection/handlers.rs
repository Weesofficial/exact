//! Which event handlers the elements of a plan cannot have on its host.
use super::*;
use exact_plan::{Code, CodeSlice, EventKind as E, NodesId, NodesRow};
use vocab::{NodeType, PropId};
use AdmissionHost::{AndroidCanvas, AppKit, UIKit};

/// What the host and the plan decide for every handler.
pub(super) struct Handlers<'a> {
    pub(super) plan: &'a Plan,
    pub(super) host: AdmissionHost,
    pub(super) uikit: bool,
    pub(super) apple: bool,
    pub(super) preview: bool,
    pub(super) file_targets: bool,
    pub(super) file_errors: bool,
    pub(super) reports: bool,
    pub(super) surfaces: bool,
    pub(super) no_images: bool,
    pub(super) has_submit: bool,
    pub(super) has_error: bool,
    pub(super) has_drag_start: bool,
    pub(super) has_drag_end: bool,
    pub(super) has_refresh: bool,
    #[cfg(not(exact_core_product))]
    pub(super) keeps_no_drags: bool,
    #[cfg(feature = "desktop-audio")]
    pub(super) links: Links,
    #[cfg(feature = "desktop-audio")]
    pub(super) media: Option<&'static native_tables::NativeTables>,
}

/// The node whose handlers are checked.
pub(super) struct Heard<'a> {
    pub(super) id: NodesId,
    pub(super) node: &'a NodesRow,
    pub(super) name: Option<&'static str>,
    pub(super) listening: bool,
    pub(super) player: bool,
}

impl Handlers<'_> {
    pub(super) fn inspect<'c, const SELECT: u32>(
        &self,
        heard: &Heard<'_>,
        #[cfg_attr(exact_core_product, allow(unused_variables))] mounts: &Mounts<'_, SELECT>,
        code_at: &impl Fn(Code) -> CodeSlice<'c>,
        a: &mut Admission,
        site: &mut impl FnMut(AdmissionSite, &str),
    ) {
        let &Self {
            plan: p,
            host,
            uikit,
            apple,
            #[cfg_attr(exact_core_product, allow(unused_variables))]
            preview,
            file_targets,
            #[cfg_attr(exact_core_product, allow(unused_variables))]
            file_errors,
            reports,
            surfaces,
            no_images,
            has_submit,
            has_error,
            has_drag_start,
            has_drag_end,
            has_refresh,
            #[cfg(not(exact_core_product))]
            keeps_no_drags,
            #[cfg(feature = "desktop-audio")]
            links,
            #[cfg(feature = "desktop-audio")]
            media,
        } = self;
        let &Heard {
            id: node_id,
            node: n,
            name,
            listening,
            player,
        } = heard;
        for id in n.handlers.iter() {
            if let Some(key) = match p.handler(id).event {
                #[cfg(not(any(exact_core_product, exact_core_no_std)))]
                event @ (E::Dblclick | E::Longpress | E::Swipeleft | E::Swiperight)
                    if matches!(host, AppKit | AndroidCanvas | AdmissionHost::Gtk)
                        && !(host == AppKit && event == E::Dblclick)
                        && !presentation::has_gesture(p, n) =>
                {
                    Some(match event {
                        E::Dblclick => "handlers.gesture.dblclick",
                        E::Longpress => "handlers.gesture.longpress",
                        E::Swipeleft => "handlers.gesture.swipeleft",
                        _ => "handlers.gesture.swiperight",
                    })
                }
                E::Contextmenu
                    if PARAGRAPH_MENUS
                        && host == AppKit
                        && selectable_text::<SELECT>(p, node_id, host)
                        && paragraph_menu_veto(p, n).is_none() =>
                {
                    Some("handlers.contextmenu-conditional")
                }
                E::Hover if p.hover_pointer(p.handler(id)) => match host {
                    UIKit | AppKit | AdmissionHost::Gtk => None,
                    AndroidCanvas
                        if matches!(name, Some("TextInput" | "NativeView" | "WebView"))
                            || name == Some("Text") && runs::in_text(mounts, n) =>
                    {
                        Some("handlers.pointer-source")
                    }
                    AndroidCanvas => None,
                    _ => Some("handlers.hover-pointer"),
                },
                E::Hover
                    if !matches!(host, UIKit | AppKit | AdmissionHost::Gtk)
                        && p.takes_record(core::iter::once(p.handler(id)), 1, |_| true) =>
                {
                    Some("handlers.hover-event")
                }
                // `dropEffect` is all that the event has, and these hosts send none.
                #[cfg(not(exact_core_product))]
                E::Dragend
                    if keeps_no_drags
                        && p.takes_record(core::iter::once(p.handler(id)), 0, |_| true) =>
                {
                    Some("handlers.dragend-event")
                }
                // GTK sends the pointer to a button and not to what the button shows.
                #[cfg(any(not(exact_core_product), target_os = "linux"))]
                E::Pointerdown | E::Pointermove | E::Pointerup | E::Pointercancel
                    if host == AdmissionHost::Gtk && runs::in_button(mounts, n) =>
                {
                    Some("handlers.pointer-target")
                }
                #[cfg(not(exact_core_no_std))]
                E::Pointerdown | E::Pointermove | E::Pointerup | E::Pointercancel
                    if matches!(host, AndroidCanvas | UIKit | AdmissionHost::Gtk)
                        && (matches!(name, Some("TextInput" | "NativeView" | "WebView"))
                            || name == Some("Text") && runs::in_text(mounts, n)) =>
                {
                    Some("handlers.pointer-source")
                }
                E::Drop => match node_bindings(p, n).find(|b| b.is_prop(PropId::DropAccept)) {
                    None if (uikit || cfg!(exact_native) && host == AdmissionHost::Portable)
                        && matches!(
                            NodeType::from_wire(n.node_type),
                            Some(
                                NodeType::View
                                    | NodeType::Pressable
                                    | NodeType::ScrollView
                                    | NodeType::List
                            )
                        ) =>
                    {
                        None
                    }
                    None => Some("handlers.drop-target"),
                    Some(b) => (!b.direct_text(p).is_some_and(|t| {
                        t.starts_with("x-exact/") && !t.contains([',', ' '])
                            || file_targets && file_drop_filter(t)
                    }))
                    .then_some("value.prop.dropAccept"),
                },
                #[cfg(not(exact_core_no_std))]
                E::Pan if host == AndroidCanvas && presentation::owns_drag(p, n) => {
                    Some("handlers.pan-target")
                }
                #[cfg(any(not(exact_core_product), target_os = "linux"))]
                E::Select
                    if host == AdmissionHost::Gtk && sites::markdown_field(p, n).is_none() =>
                {
                    Some("handlers.select-target")
                }
                E::Selectionchange
                    if uikit
                        && !native_tables::editor(p, n, Site::SELECTION)
                        && !(Site::SELECTION && selectable_text::<SELECT>(p, node_id, host)) =>
                {
                    Some("handlers.selectionchange-target")
                }
                E::Selectionchange
                    if host == AndroidCanvas && !selectable_text::<SELECT>(p, node_id, host) =>
                {
                    Some("handlers.selectionchange-target")
                }
                #[cfg(any(not(exact_core_product), target_os = "linux"))]
                E::Selectionchange
                    if host == AdmissionHost::Gtk
                        && (!selectable_text::<SELECT>(p, node_id, host)
                            || runs::in_text(mounts, n)
                            || runs::in_button(mounts, n)) =>
                {
                    Some("handlers.selectionchange-target")
                }
                #[cfg(not(exact_core_no_std))]
                E::Toggle if host == AndroidCanvas && !presentation::has_swipe(p, n) => {
                    Some("handlers.toggle-target")
                }
                // UIKit reports the search of a header and a row's swipe, and no popover.
                E::Toggle
                    if uikit && name != Some("TextInput") && !crate::swipes::has_swipe(p, n) =>
                {
                    Some("handlers.toggle-target")
                }
                E::Submit
                    if has_submit
                        && name != Some("NativeView")
                        && (name != Some("TextInput")
                            || node_bindings(p, n).any(|b| {
                                b.is_prop(PropId::SemanticTag)
                                    && direct(&code_at(b.expr), Opcode::Str)
                                        .is_none_or(|id| p.str(exact_plan::StrId(id)) == "textarea")
                            })) =>
                {
                    Some("handlers.submit-target")
                }
                #[cfg(any(not(exact_core_product), target_os = "linux", exact_file_error))]
                E::Error if sites::file_input(p, n) => {
                    (!file_errors).then_some("handlers.file-error")
                }
                #[cfg(any(not(exact_core_product), exact_core_dynamic, exact_mac_file_drops))]
                E::Error if handles(p, n, E::Drop) => {
                    let files = host == AppKit
                        && file_targets
                        && literal_text(p, n, PropId::DropAccept).is_some_and(file_drop_filter);
                    (!files && !preview).then_some("handlers.drop-error")
                }
                #[cfg(feature = "desktop-audio")]
                E::Error
                    if media.is_some() && !listening && links.property_mask & IMAGE_ERRORS == 0 =>
                {
                    Some("handlers.error-target")
                }
                event if reports && apple && event == native_tables::SEEK_EVENT.0 => {
                    (!player || native_tables::is_audio(p, n)).then_some("handlers.seeked-target")
                }
                event if reports && apple && native_tables::buffer_event(event) => {
                    (!native_tables::is_audio(p, n)).then_some("handlers.audio-target")
                }
                event if reports && native_tables::player_event(event) => {
                    (!player).then_some("handlers.player-target")
                }
                event if reports && apple && event == native_tables::SPEED_EVENT.0 => (!player
                    || native_tables::is_audio(p, n))
                .then_some("handlers.ratechange-target"),
                event
                    if VIDEO_PICTURE
                        && (apple || host == AdmissionHost::AndroidCanvas)
                        && native_tables::picture_event(event) =>
                {
                    (name != Some("Video")).then_some("handlers.picture-target")
                }
                // On Android a player or surface can bring this event to an app without images.
                E::Error if no_images && name == Some("Image") => {
                    *a.missing.entry("handlers.event.error".into()).or_default() += 1;
                    None
                }
                // An app's surface can fail. A build refuses the handler of other canvases.
                E::Error if surfaces && n.surface.is_some() => None,
                E::Error if has_error && name != Some("Image") && !listening && !player => {
                    Some("handlers.error-target")
                }
                E::Scrolldragstart if has_drag_start && !is_refresh_owner(n.node_type) => {
                    Some("handlers.scrolldragstart-target")
                }
                E::Scrolldragend if has_drag_end && !is_refresh_owner(n.node_type) => {
                    Some("handlers.scrolldragend-target")
                }
                E::Refresh if has_refresh && !is_refresh_owner(n.node_type) => {
                    Some("handlers.refresh-target")
                }
                #[cfg(feature = "desktop-audio")]
                event if !listening => media.and_then(|t| t.media_target_error(event)),
                _ => None,
            } {
                site(AdmissionSite::Handler(node_id, id), key);
                a.count_str(key, 1, true);
            }
        }
    }
}
