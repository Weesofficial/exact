//! What a native record tells its host of the handlers and the text of its node.
use super::*;

fn selectable<const SELECT: u32>(
    sites: &publication::Sites<SELECT>,
    site: exact_core_plan::Site,
) -> u32 {
    let id = NodesId(site.declaration);
    if site.node_type != NodeType::Text as u8
        || !sites
            .selectable_paragraphs
            .as_ref()
            .is_some_and(|ids| ids.binary_search(&site.declaration).is_ok())
    {
        return 0;
    }
    if cfg!(all(
        exact_selection_events,
        not(any(exact_host_appkit, exact_android_canvas))
    )) && site.selection_change
    {
        return 3;
    }
    let vetoes = cfg!(exact_host_appkit)
        && exact_core_plan::PARAGRAPH_MENUS
        && exact_core_plan::paragraph_menu_veto(&sites.plan, &sites.plan.node(id))
            .expect("conditional context menu veto refused at admission");
    1 + vetoes as u32
}

pub(crate) fn text_record<const SELECT: u32>(
    sites: &publication::Sites<SELECT>,
    site: exact_core_plan::Site,
    mut text: Text,
) -> Text {
    text.selectable = selectable(sites, site);
    text
}

/// Whether AppKit or Android reads the runs of this paragraph as one selectable text. Its record
/// then tells the host so, although the paragraph has no text of its own.
#[cfg(any(exact_host_appkit, exact_android_canvas))]
pub(crate) fn selects_runs<const SELECT: u32>(
    sites: &publication::Sites<SELECT>,
    site: exact_core_plan::Site,
) -> bool {
    selectable(sites, site) != 0
        && exact_core_plan::reads_runs(&sites.plan, NodesId(site.declaration))
}

pub(crate) fn focus_flags<const SELECT: u32>(
    sites: &publication::Sites<SELECT>,
    core: &exact_core::CoreSession,
    row: &exact_core::scene_delta::TextNode,
    site: exact_core_plan::Site,
    mut flags: u32,
) -> u32 {
    let both = flag::FIELDFOCUS | flag::FIELDBLUR;
    if sites.focus_bubbles && flags & both != both {
        let mut visit = |declaration| {
            if declaration != exact_core_plan::lists::VIEW {
                for handler in sites.plan.node(NodesId(declaration)).handlers.iter() {
                    flags |= match sites.plan.handler(handler).event {
                        EventKind::Focusin => flag::FIELDFOCUS,
                        // A surviving listener needs the original route if the target retires.
                        EventKind::Focusout if cfg!(exact_mac_focus) => both,
                        EventKind::Focusout => flag::FIELDBLUR,
                        _ => 0,
                    };
                }
            }
            flags & both == both
        };
        if !visit(site.declaration) {
            core.any_parent(row, |parent| {
                sites
                    .site(core, parent.id)
                    .is_some_and(|(_, site)| visit(site.declaration))
            });
        }
    }
    flags
}

/// Android gives keys to a field and to an element with `tabindex`, not to every button and link.
/// `FIELDKEY` marks each that hears a press or a release itself, and a field inside a `keycapture`.
/// `FIELDSUBMIT` marks an element that Tab passes by, because its `tabindex` is negative.
#[cfg(all(exact_android_canvas, exact_key_routes))]
pub(crate) fn key_flags<const SELECT: u32>(
    sites: &publication::Sites<SELECT>,
    core: &exact_core::CoreSession,
    row: &exact_core::scene_delta::TextNode,
    flags: u32,
    own: u32,
) -> u32 {
    const HEARS: u32 = flag::FIELDKEY | flag::KEYCAPTURE;
    let field = flags & flag::EDITABLE != 0;
    let mut hears = flags & HEARS != 0;
    if field && sites.key_capture && !hears {
        core.reader().ancestor(row.id, |slot| {
            hears = sites
                .site(core, slot)
                .filter(|(_, s)| s.declaration != exact_core_plan::lists::VIEW)
                .is_some_and(|(_, s)| {
                    let node = sites.plan.node(NodesId(s.declaration));
                    exact_core_plan::handles(&sites.plan, &node, EventKind::Keycapture)
                });
            hears
        });
    }
    let rest = flags & !HEARS;
    // Android checks for a listener before moving focus from a button.
    // Keep this separate from FIELDKEY, which also gives a focusable box the keyboard.
    #[cfg(exact_focus_groups)]
    let rest = rest
        | if hears && !field {
            // A release-only member needs a held key, but no round trip before moving.
            flag::FIELDPOLICY
                | if flags & HEARS == flag::KEYCAPTURE {
                    flag::KEYCAPTURE
                } else {
                    0
                }
        } else {
            0
        };
    if !hears || !field && own & flag::FOCUSABLE == 0 {
        return rest;
    }
    use exact_core::scene_delta::columns::Value;
    let skipped = !field
        && row.properties.carried().is_some_and(
            |set| matches!(set.get(PropId::TabIndex as u16), Some(Value::Int(n)) if *n < 0),
        );
    rest | flag::FIELDKEY | if skipped { flag::FIELDSUBMIT } else { 0 }
}

pub(crate) fn native_flags<const SELECT: u32>(
    sites: &publication::Sites<SELECT>,
    site: exact_core_plan::Site,
    row: &exact_core::scene_delta::TextNode,
    mut flags: u32,
) -> (u32, [u32; 4]) {
    let mut drops = [0; 4];
    if sites.field_policy && flags & flag::EDITABLE != 0 {
        flags |= field_flags(&sites.plan, site, &row.properties, sites.submit);
    }
    if site.declaration != exact_core_plan::lists::VIEW {
        let node = sites.plan.node(NodesId(site.declaration));
        #[cfg(exact_host_appkit)]
        if exact_core_plan::suppress_focus_ring::<SELECT>(&sites.plan, &node) {
            flags |= flag::SUPPRESSFOCUSRING;
        }
        #[cfg(any(exact_host_appkit, exact_key_routes))]
        let mut release = false;
        // Emit `FIELDKEY`, `FIELDFOCUS`, and `FIELDBLUR` for any node declaring those handlers
        // (not only `EDITABLE` fields) so desktop/native hosts can dispatch shortcuts and
        // focus/blur on buttons, controls, and containers (`LLP 1258.001` D3).
        for id in node.handlers.iter() {
            match sites.plan.handler(id).event {
                EventKind::Press if site.node_type == NodeType::View as u8 => {
                    flags |= flag::PRESSABLE | flag::FOCUSABLE;
                }
                EventKind::Hover if sites.hover => {
                    if !cfg!(exact_android_canvas)
                        || site.node_type == NodeType::NativeView as u8
                        || cfg!(exact_pointer_events)
                            && sites.plan.hover_pointer(sites.plan.handler(id))
                    {
                        flags |= flag::NATIVEHOVER;
                    }
                }
                EventKind::Dragenter => drops[0] = 1,
                EventKind::Dragover => drops[1] = 1,
                EventKind::Dragleave => drops[2] = 1,
                EventKind::Drop => drops[3] = 1,
                #[cfg(any(test, exact_host_appkit, exact_context_events))]
                EventKind::Contextmenu => flags |= flag::NATIVECONTEXTMENU,
                #[cfg(any(exact_host_appkit, exact_key_routes))]
                EventKind::Keycapture => flags |= flag::FIELDKEY | flag::KEYCAPTURE,
                #[cfg(any(exact_host_appkit, exact_key_routes))]
                EventKind::Keyup => release = true,
                EventKind::Key => flags |= flag::FIELDKEY,
                EventKind::Focus => flags |= flag::FIELDFOCUS,
                EventKind::Blur => flags |= flag::FIELDBLUR,
                _ => {}
            }
        }
        // `KEYCAPTURE` alone marks an element that hears a release and no press.
        #[cfg(any(exact_host_appkit, exact_key_routes))]
        if release && flags & flag::FIELDKEY == 0 {
            flags |= flag::KEYCAPTURE;
        }
        #[cfg(any(
            not(exact_core_product),
            exact_key_routes,
            exact_apple_world,
            exact_android_surface_ime
        ))]
        if site.node_type == NodeType::Canvas as u8
            && (cfg!(any(exact_apple_world, exact_android_surface_ime)) && node.surface.is_some()
                || [EventKind::Key, EventKind::Keyup]
                    .into_iter()
                    .any(|event| exact_core_plan::handles(&sites.plan, &node, event)))
            && opens_keyboard(&row.properties)
        {
            flags |= flag::FIELDEDITABLE;
        }
    }
    (flags, drops)
}

/// A focused canvas asks for the software keyboard with `inputmode="text"`.
#[cfg(any(
    not(exact_core_product),
    exact_key_routes,
    exact_apple_world,
    exact_android_surface_ime
))]
fn opens_keyboard(props: &exact_core::scene_delta::Properties) -> bool {
    crate::carried::owned_text(props, PropId::InputMode)
        .is_some_and(|mode| mode.eq_ignore_ascii_case("text"))
}

pub(crate) fn field_flags(
    plan: &Plan,
    site: exact_core_plan::Site,
    props: &exact_core::scene_delta::Properties,
    submit: bool,
) -> u32 {
    let node = plan.node(NodesId(site.declaration));
    let mut flags = flag::FIELDPOLICY;
    if let Some(b) = node
        .bindings
        .iter()
        .map(|id| plan.binding(id))
        .find(|b| b.kind == BindingKind::Prop && b.id == PropId::Value as u16)
    {
        flags |= if exact_plan::is_literal(plan, &plan.code_at(b.expr)) {
            flag::FIELDLITERAL
        } else {
            flag::FIELDCOMPUTED
        };
    }
    flags |= match props.flag(PropId::Editable as u16) {
        None if site.composition_end => flag::FIELDEDITABLE,
        None => 0,
        Some(true) => flag::FIELDEDITABLE,
        Some(false) => flag::FIELDREADONLY,
    };
    for id in node.handlers.iter() {
        flags |= match plan.handler(id).event {
            EventKind::Focus => flag::FIELDFOCUS,
            EventKind::Blur => flag::FIELDBLUR,
            EventKind::Input => flag::FIELDINPUT,
            EventKind::Change => flag::FIELDCHANGE,
            EventKind::Key => flag::FIELDKEY,
            EventKind::Submit if submit && site.node_type == NodeType::TextInput as u8 => {
                flag::FIELDSUBMIT
            }
            _ => 0,
        }
    }
    flags
}
