pub use crate::build::sharing::{share_files_required, share_html_required};
use crate::Result;
pub use exact_apple_stamp::classify::uses_any_prop as native_property;
use exact_apple_stamp::classify::{self, container_nodes, has_heading};
pub(crate) use exact_apple_stamp::classify::{node_props, node_styles};
pub(crate) use exact_apple_stamp::kinds::kind_refusals;
pub use exact_apple_stamp::kinds::{control_kind, literal_string};
use exact_apple_stamp::kinds::{native_kind, scene_table};
use exact_core_plan::{
    enclosing_row, handles, node_bindings, presentation, AdmissionHost, BindingKey, ComponentCache,
    Mounts, StyleOptOuts,
};
use exact_engine_origin::ClockEntries;
use exact_plan::bytecode::instructions_of;
use exact_plan::collection::{Admission, CollectionPlan};
use exact_plan::{BindingKind, Code, EventKind, NodesId, NodesRow, Plan};
use exact_schema::{ControlKind, NodeType, PropId, StyleId, StyleMask};
include!("../../link_table.rs");

impl crate::admit::Playback {
    /// Both Apple hosts use the same audio player and optional observers.
    pub fn foreground_audio(plan: &Plan, seeks: bool) -> Self {
        use exact_core_plan::native_tables::{buffer_event, is_audio, media_parts};
        let mut selected = Self::default();
        for node in plan.nodes.iter().filter(|node| is_audio(plan, node)) {
            selected.audio = true;
            selected.audio_reports |= seeks
                || !node.handlers.is_empty()
                || crate::admit::last_prop(plan, &node, PropId::CurrentTime).is_some();
            for id in node.handlers.iter() {
                let event = plan.handler(id).event;
                selected.audio_ticks |= event == EventKind::Timeupdate;
                selected.audio_buffering |= buffer_event(event) || event == EventKind::Playing;
            }
        }
        selected.audio_part = selected.audio && media_parts(plan, true).next().is_some();
        selected.audio_reports |= selected.audio_part;
        selected
    }
}

/// A signed update may supply a computed delay absent from the bundled app.
pub fn timer_delays(plan: &Plan, any_expression: bool) -> bool {
    plan.has_timer_delays() || any_expression
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RequestFlag(pub(crate) bool);
impl RequestFlag {
    pub(crate) fn classifies_accounts(self) -> bool {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListFlag(pub(crate) bool);
impl ListFlag {
    pub(crate) fn has_seek(self) -> bool {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RequiredLinks {
    pub(crate) requests: Option<RequestFlag>,
    pub(crate) transport: Option<()>,
    pub(crate) router: Option<()>,
    pub(crate) settings: Option<()>,
    pub(crate) lists: Option<ListFlag>,
    pub(crate) canvas: Option<()>,
    pub(crate) format: Option<()>,
    pub(crate) geometry: Option<()>,
    pub(crate) surface_answer: Option<()>,
    pub(crate) keyframes: Option<()>,
    pub(crate) components: Option<()>,
}

pub(crate) fn app_sources(bytes: &[u8]) -> Result<Vec<String>> {
    let plan = Plan::decode(bytes).map_err(|e| e.to_string())?;
    Ok(exact_core_plan::app_sources(&plan))
}

pub(crate) fn has_node(plan: &Plan, kind: NodeType) -> bool {
    plan.nodes.iter().any(|n| n.node_type == kind as u8)
}

pub fn required_inputs(plan: &Plan) -> bool {
    !plan.timers.is_empty()
        || plan.nodes.iter().any(|node| {
            matches!(
                NodeType::from_wire(node.node_type),
                Some(NodeType::List | NodeType::ScrollView)
            )
        })
}

pub(crate) fn required_links(bytes: &[u8]) -> Result<RequiredLinks> {
    let plan = Plan::decode(bytes).map_err(|e| e.to_string())?;
    Ok(required_plan_links(&plan))
}

pub(crate) fn required_plan_links(plan: &Plan) -> RequiredLinks {
    scan_required_links(plan, false)
}

fn scan_required_links(units: &impl exact_plan::units::Units, origin: bool) -> RequiredLinks {
    use exact_plan::{Opcode, Stdlib, StrId};
    use Stdlib::*;

    let plan = units.plan();
    let node = |kind| has_node(plan, kind);
    // FormatTime alone uses the built-in formatter unless the plan selects a locale.
    let mut format = plan.format.is_some();
    let mut geometry = false;
    let mut seek = false;
    let resource = |name: &str| plan.resources.iter().any(|r| plan.str(r.source) == name);
    let transport = !plan.sequences.is_empty() || resource("exactTransport");
    let surface_answer = resource("exactSurface");
    units.each_unit(&mut |code| {
        for instruction in instructions_of(plan.read_code_at(code).0).flatten() {
            let args = instruction.args;
            match instruction.op {
                Opcode::Command => {
                    seek |= args[1] == 7 && plan.str(StrId(args[0] as u32)) == "scrollIntoView";
                }
                Opcode::Call => match Stdlib::from_wire(args[0] as u8) {
                    Some(
                        FormatDate | FormatDateRange | FormatDuration | RelativeTime | FormatNumber
                        | ToFixed | FormatDecimal | FormatDay,
                    ) => format = true,
                    Some(
                        Frame | Measure | RangeFrame | ElementFromPoint | ElementsFromPoint
                        | QuerySelectorAll | ScrollMetrics | LangOf,
                    ) => geometry = true,
                    _ => {}
                },
                _ => {}
            }
        }
    });
    let lists = node(NodeType::List);
    if lists && !seek {
        seek = native_property(plan, &[PropId::ReorderGroup])
            && native_property(plan, &[PropId::ReorderFor]);
    }
    let external = |name| !origin || plan.str(name) != "exactTime";
    let requests = !plan.fetches.is_empty()
        || !plan.mutations.is_empty()
        || plan.sources.iter().any(|s| external(s.name))
        || plan.resources.iter().any(|r| external(r.source));
    let components = !plan.component_defs.is_empty()
        || !plan.route_params.is_empty()
        || !plan.redirects.is_empty()
        || !plan.route_guards.is_empty()
        || !plan.route_splits.is_empty()
        || !plan.route_windows.is_empty();
    RequiredLinks {
        requests: requests.then(|| RequestFlag(units.needs_account_classification())),
        transport: transport.then_some(()),
        router: plan.router.is_some().then_some(()),
        settings: (!origin && plan.root_settings_required()).then_some(()),
        lists: lists.then_some(ListFlag(seek)),
        canvas: node(NodeType::Canvas).then_some(()),
        format: format.then_some(()),
        geometry: geometry.then_some(()),
        surface_answer: surface_answer.then_some(()),
        keyframes: (!plan.keyframes.is_empty()).then_some(()),
        components: components.then_some(()),
    }
}
macro_rules! names {
    (@presenter core) => {
        true
    };
    (@presenter request) => {
        false
    };
    ($($name:ident => $field:ident [$catalogue:ident $($selection:tt)*]),*) => {
        const NAMES: &[&str] = &[$(stringify!($name)),*];
        const PRESENTERS: &[bool] = &[$(names!(@presenter $catalogue)),*];
    };
}
apple_links!(names);

pub mod appkit;
mod canvas;
pub use canvas::app_drawers_requested;
#[cfg(test)]
pub(crate) use canvas::canvas;
#[cfg(all(test, target_os = "macos"))]
pub(crate) use canvas::drawing_worker;
pub(crate) use canvas::{app_canvas, resident_canvas, CanvasSelection};

pub fn swift(bytes: &[u8]) -> Result<(String, String)> {
    swift_registry(bytes).map(|(registry, _)| registry)
}

pub(crate) fn swift_registry(bytes: &[u8]) -> Result<((String, String), bool)> {
    let plan = Plan::decode(bytes).map_err(|e| e.to_string())?;
    let selected = required_rows(&required_plan_links(&plan));
    let borders = plan.bindings.iter().any(|b| border_width(&b));
    Ok((
        emit_registry(&selected, accessibility(&plan), None, borders)?,
        plan.router.is_some(),
    ))
}

fn open_collection(envelope: &[u8]) -> Result<CollectionPlan> {
    CollectionPlan::decode_with_account(envelope, Admission::Open, CollectionPlan::decode)
        .map_err(|e| e.to_string().into())
}

pub(crate) fn swift_origin_registry(envelope: &[u8]) -> Result<((String, String), bool)> {
    let opened = open_collection(envelope)?;
    let selected = required_rows(&scan_required_links(&opened, true));
    let plan = opened.plan();
    let accessible = accessibility(plan);
    Ok((
        emit_registry(&selected, accessible, Some(&opened), false)?,
        plan.router.is_some(),
    ))
}

/// The opener that boots with the clock reads `entries` names.
pub(crate) fn opener(entries: ClockEntries) -> &'static str {
    match (entries.wall, entries.elapsed) {
        (true, true) => "exact_origin_view_open_clocked",
        (true, false) => "exact_origin_view_open_wall",
        (false, true) => "exact_origin_view_open_monotonic",
        (false, false) => "exact_origin_view_open",
    }
}

mod origin;
pub(crate) use origin::{OriginArchive, OriginCollection};

fn border_width(b: &exact_plan::BindingsRow) -> bool {
    use StyleId::*;
    matches!(
        b.style_id(),
        Some(BorderWidthTop | BorderWidthRight | BorderWidthBottom | BorderWidthLeft)
    )
}

fn required_rows(required: &RequiredLinks) -> Vec<&'static str> {
    macro_rules! select {
        ($($name:ident => $field:ident [$($selection:tt)*]),*) => {
            [$(apple_links!(@required required, $field [$($selection)*]).then_some(stringify!($name))),*]
        };
    }
    apple_links!(select).into_iter().flatten().collect()
}
#[cfg(test)]
fn emit(selected: &[&str], accessible: bool) -> Result<(String, String)> {
    emit_registry(selected, accessible, None, false)
}
pub(crate) fn link_border_grid(header: &mut String, swift: &mut String) {
    header.push_str("void exact_links_border_grid(void *, float);\n");
    swift.push_str(
        "    exact_links_border_grid(links, Float(UITraitCollection.current.displayScale))\n",
    );
}
fn emit_registry(
    selected: &[&str],
    accessible: bool,
    origin: Option<&CollectionPlan>,
    borders: bool,
) -> Result<(String, String)> {
    let collection = origin.map(OriginCollection::for_plan);
    let entries = origin.map(ClockEntries::for_plan);
    let (mut header, mut swift) = match collection.zip(entries) {
        None => (
            "void *exact_links_create(void);\nvoid *exact_links_create_deferred(void);\n".to_owned(),
            "import UIKit\nfunc appLinks(_ openAtCreation: Bool = true) -> UnsafeMutableRawPointer {\n    let links = (openAtCreation ? exact_links_create() : exact_links_create_deferred())!\n".to_owned(),
        ),
        Some((collection, entries)) => {
            let clock = entries.bits();
            let create = collection.constructor();
            (
                format!("void *{create}(uint8_t);\n"),
                format!("import UIKit\n@_cdecl(\"exact_apple_origin_product_links\")\nfunc appOriginLinks() -> UnsafeMutableRawPointer {{\n    let links = {create}({clock})!\n"),
            )
        }
    };
    if borders {
        link_border_grid(&mut header, &mut swift);
    }
    let mut link = |prefix: &str, name: &str| {
        header += &format!("void {prefix}_{name}(void *);\n");
        swift += &format!("    {prefix}_{name}(links)\n");
    };
    if let Some(collection) = collection {
        if collection == OriginCollection::Projected {
            link("exact_origin_links", "projected");
        }
        if origin.is_some_and(|o| o.account_partition().is_some()) {
            let name = match collection {
                OriginCollection::Flat => "account",
                _ => "account_projected",
            };
            link("exact_origin_links", name);
        }
    }
    let mut receipts = false;
    // Every core row selects receipts; a list row installs row pairs, so it is selected last.
    let rows = |list| {
        selected
            .iter()
            .filter(move |&&name| matches!(name, "lists" | "list_seek") == list)
    };
    for name in rows(false).chain(rows(true)) {
        let Some(index) = NAMES.iter().position(|known| known == name) else {
            return Err(format!("unknown link {name}; extend apple/link_table.rs").into());
        };
        receipts |= PRESENTERS[index];
        let prefix = match (origin, *name) {
            (Some(_), "lists" | "list_seek" | "requests" | "requests_account") => {
                "exact_origin_links"
            }
            _ => "exact_links",
        };
        link(prefix, name);
    }
    if accessible {
        // Protocol links preserve the publisher; presenter links choose receipts or row pairs.
        let publisher = if selected.contains(&"lists") {
            "row_pairs"
        } else if receipts {
            "receipts"
        } else {
            "walk"
        };
        link("exact_links_accessibility", publisher);
    }
    swift += "    return links\n}\n";
    if !selected.contains(&"router") {
        swift += "extension SessionView { func presentEntries() throws {} }\n";
    }
    if let Some(entries) = entries {
        let open = opener(entries);
        if open != "exact_origin_view_open" {
            header += &format!("bool {open}(void *, const uint8_t *, size_t);\n");
        }
        swift += &format!("let exact_session_open = {open}\n");
    }
    Ok((header, swift))
}
#[cfg(test)]
#[path = "selection_account_tests.rs"]
mod account_tests;

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;

pub fn native_hints(plan: &Plan) -> bool {
    uikit_native_hints(plan, true)
}

/// The local origin archive reports scroll offsets without the native list placement table.
pub(crate) fn uikit_native_hints(plan: &Plan, list_placement: bool) -> bool {
    shared_hints(plan, list_placement)
        || exact_apple_stamp::classify::unlinked_template(plan).is_some()
        || fields::number_field(plan)
        || exact_apple_stamp::classify::url_results(plan)
        || accessibility_focus(plan)
        || exact_core_link::plan_uses_alpha_shadow(plan)
        || control_label(plan)
        || menu_commands(plan)
        || icon_rows(plan)
        || selection_actions(plan)
        || keyboard_actions(plan)
        || scan_text(plan)
        || marked_input(plan)
        || composition(plan)
        || paste(plan)
        || exact_core_link::plan_paints_accent(plan)
        || selects_style(plan, |id| {
            exact_core_plan::paint::field(id.name()).is_some_and(|field| field.is_timeline())
        })
        || exact_core_plan::field_decorations(plan)
        || !plan.result_actions().is_empty()
}

// MenuCommand is in the native catalogue. A shortcut alone has a standalone row.
pub fn menu_commands(plan: &Plan) -> bool {
    plan.bindings.iter().any(|b| {
        // A computed placement is that of a selection action.
        b.is_prop(PropId::MenuPlacement)
            && literal_string(plan, b.expr).is_some_and(|value| {
                value.split_whitespace().any(|word| {
                    !matches!(
                        word,
                        "none"
                            | "dock"
                            | "status"
                            | "selection"
                            | "only"
                            | "search"
                            | "separator"
                            | "keyboard"
                            | "capture-text-from-camera"
                    )
                })
            })
    })
}

/// Whether a button or link stands in the menu of the app's icon.
pub fn icon_rows(plan: &Plan) -> bool {
    exact_core_plan::native_tables::plan_uses_menu_placement(plan, "dock")
}

/// Whether a button joins the selection menu of a field.
pub fn selection_actions(plan: &Plan) -> bool {
    exact_core_plan::native_tables::plan_uses_menu_placement(plan, "selection")
}

pub(crate) fn keyboard_actions(plan: &Plan) -> bool {
    exact_core_plan::native_tables::plan_uses_menu_placement(plan, "keyboard")
}

pub(crate) fn scan_text(plan: &Plan) -> bool {
    exact_core_plan::native_tables::plan_uses_menu_placement(plan, "capture-text-from-camera")
}

pub(crate) fn shortcuts(plan: &Plan) -> bool {
    native_property(plan, &[PropId::AccessibilityKeyShortcuts])
}

/// Whether a button can name a button of a game controller.
pub fn pad_buttons(plan: &Plan) -> bool {
    exact_core_plan::names_shortcut(plan, exact_stdlib::shortcut::names_gamepad)
}

pub(crate) fn find_button(plan: &Plan) -> bool {
    command_button(plan, "f", false)
}

pub(crate) fn undo_button(plan: &Plan) -> bool {
    command_button(plan, "z", true)
}

/// Whether a list menu button handles Copy or Cut.
pub(crate) fn list_edit(plan: &Plan) -> bool {
    (plan.nodes.iter())
        .filter(|node| exact_core_plan::lists::takes_menu_keys(plan, node))
        .any(|node| takes_command(plan, &node, &["c", "x"], false))
}

fn command_button(plan: &Plan, letter: &str, allow_shift: bool) -> bool {
    (plan.nodes.iter()).any(|node| takes_command(plan, &node, &[letter], allow_shift))
}

/// A computed shortcut can name a system command after launch.
fn takes_command(plan: &Plan, node: &NodesRow, letters: &[&str], allow_shift: bool) -> bool {
    let matches = |chord: &str| {
        let parts: Vec<_> = chord.split('+').map(str::to_ascii_lowercase).collect();
        let command = |part: &String| matches!(part.as_str(), "meta" | "command" | "cmd");
        parts.split_last().is_some_and(|(key, held)| {
            letters.contains(&key.as_str())
                && held.iter().any(command)
                && held
                    .iter()
                    .all(|p| command(p) || allow_shift && p == "shift")
        })
    };
    node_bindings(plan, node).any(|b| {
        b.is_prop(PropId::AccessibilityKeyShortcuts)
            && literal_string(plan, b.expr).is_none_or(|keys| keys.split_whitespace().any(matches))
    })
}

pub(crate) fn pointer_titles(plan: &Plan) -> bool {
    native_property(plan, &[PropId::Title])
}

/// Whether an app reads the texts beside an element's name. Its other spoken names travel
/// with the description.
pub(crate) fn control_hints(plan: &Plan) -> bool {
    use exact_scene_images::Kind::{Button, Field, Image, NativeView, Pressable, Switch};
    exact_core_plan::access_options(plan)
        || plan.nodes.iter().any(|n| {
            if !has_prop(plan, &n, PropId::AccessibilityHint) {
                return false;
            }
            match native_kind(plan, &n) {
                Some(Button | Pressable | Field | Switch | Image) => true,
                Some(NativeView) => false,
                _ => {
                    has_prop(plan, &n, PropId::Href)
                        || crate::admit::last_prop(plan, &n, PropId::AccessibilityRole)
                            .is_some_and(|b| names_role(plan, b.expr, &["link", "img", "image"]))
                }
            }
        })
}

pub fn shared_native_hints(plan: &Plan) -> bool {
    shared_hints(plan, true)
}

fn shared_hints(plan: &Plan, list_placement: bool) -> bool {
    let mut tabs = plan.routes.iter().filter(|route| route.tab);
    tabs.nth(1).is_some()
        || exact_core_plan::share_results_required(plan)
        || exact_core_plan::native_tables::editor_find(plan)
        || field_insets(plan)
        || markdown_labels(plan)
        || field_selection(plan)
        || fields::search_field(plan)
        || exact_core_plan::uses_text_selection(plan)
        || exact_core_link::plan_uses_gradient(plan)
        || window_keys(plan)
        || fields::content_insets(plan, |node| node.node_type == NodeType::Text as u8)
        || exact_core_plan::symbol_runs(plan)
        || exact_core_link::plan_uses_foreground_blur(plan)
        || plan
            .bindings
            .iter()
            .any(|b| presentation::rotates(&b))
        || press_haptics(plan)
        // The transform row carries the double-tap policy even on a scroll with no listeners.
        || (exact_core_plan::max_zoom(plan)
            && plan.bindings.iter().any(|b| b.is_style(StyleId::TouchAction)))
        || exact_core_plan::scroll_drags(plan)
        || exact_core_plan::snap_changes(plan)
        || classify::system_bars(plan)
        || authored_native_hints(plan)
        || exact_core_plan::presentation::has_section_disclosures(plan)
        // The placement table is native (LLP 1172.002.001).
        || list_placement && exact_core_plan::lists::places(plan)
        || exact_core_plan::lists::has_scroll_from_end(plan)
}

fn authored_native_hints(plan: &Plan) -> bool {
    plan.bindings.iter().any(|b| {
        b.kind == BindingKind::Prop
            && PropId::from_wire(b.id)
                .is_some_and(|p| exact_scene::NATIVE_PROPS.contains(&p.name()))
    }) || native_style_group(plan, "fields")
}

pub(crate) fn focus_look(plan: &Plan) -> bool {
    exact_core_plan::uikit_focus_looks(plan) && keyboard_controls(plan, false)
}

/// Authored appearance is a separate Swift source, absent from a plan that uses none.
pub fn appearance(plan: &Plan) -> bool {
    view_region_styles(plan)
        // Scroll ports also carry an implied relative position for layout.
        || plan.bindings.iter().any(|b| {
            b.written
                && b.is_style(StyleId::PositionType)
                && !exact_core_plan::visibility::declaration(&b)
                && literal_string(plan, b.expr) != Some("static")
        })
        || native_property(plan, &exact_schema::safe_area::MARGIN_PROPERTIES)
        || selects_style(plan, |style| {
            let field = style.name();
            (!StyleMask::LAYOUT.has(style)
                && !matches!(
                    style,
                    StyleId::OutlineStyle
                        | StyleId::PositionArea
                        | StyleId::Resize
                        | StyleId::TouchCallout
                        | StyleId::ScrollBehavior
                ))
                || field.starts_with("border_")
                || ["order", "overflow_x", "overflow_y"].contains(&field)
        })
}

// These styles need a view even if the box has no other presentation.
pub(crate) fn view_region_styles(plan: &Plan) -> bool {
    style_reads(plan, |_, _, text| {
        (text.contains("--exact-layout-margins-") || text.contains("--exact-readable-content-"))
            && exact_kernel_style::style::env::reads_local_region(text)
    })
}

/// Whether a list asks for the readable guide of its view.
pub(crate) fn readable_rows(plan: &Plan) -> bool {
    style_reads(plan, |_, _, text| {
        text == exact_kernel_style::style::metrics::READABLE_ROW_INSET
    })
}

pub(crate) fn group_opacity(plan: &Plan) -> bool {
    container_nodes(plan).any(|id| {
        let node = plan.node(id);
        node_styles(plan, &node).any(|b| b.is_style(StyleId::Opacity))
            && node_styles(plan, &node).any(|b| b.style_id().is_some_and(paint_style))
    })
}

fn paint_style(style: StyleId) -> bool {
    let field = style.name();
    matches!(field, "background_color" | "background_image") || field.starts_with("border_")
}

pub(crate) use exact_core_link::plan_uses_background_layers as background_layers;
pub use exact_core_plan::native_tables::{popover_anchor as mac_popover_anchor, popover_rect};
pub(crate) fn popover_anchor(plan: &Plan) -> bool {
    exact_core_plan::native_tables::uikit_popover_anchor(plan)
        || exact_apple_stamp::popovers::page_menu_anchor(plan, crate::admit::inactive_site)
}

pub(crate) fn popover_side(plan: &Plan) -> bool {
    exact_core_plan::native_tables::uikit_popover_side(plan)
        || exact_apple_stamp::popovers::page_menu_anchor(plan, crate::admit::inactive_site)
}

pub fn mac_popover_side(plan: &Plan) -> bool {
    mac_popover_anchor(plan) || selects_style(plan, |style| style == StyleId::PositionArea)
}

pub(crate) fn rounded_clips(plan: &Plan) -> bool {
    selects_style(plan, |s| s == StyleId::BorderRadiusTopLeft)
        && selects_style(plan, |s| {
            matches!(s, StyleId::OverflowX | StyleId::OverflowY)
        })
}

pub(crate) fn emits_paint(plan: &Plan) -> bool {
    selects_style(plan, paint_style)
}

fn selects_style(plan: &Plan, selects: impl Fn(StyleId) -> bool) -> bool {
    plan.bindings.iter().any(|b| {
        b.style_id().is_some_and(&selects)
            && !exact_core_plan::visibility::declaration(&b)
            && (b.id != StyleId::UserSelect as u16 || exact_core_plan::selection_binding(plan, &b))
    })
}

pub fn selectable_articles(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        exact_core_plan::literal_text(plan, &node, PropId::SemanticTag) == Some("article")
            && node_bindings(plan, &node).any(|b| exact_core_plan::selection_binding(plan, &b))
    })
}

pub fn selection_labels(plan: &Plan) -> bool {
    exact_core_plan::uses_selection_group(plan, true)
        && (inline_paragraphs(plan)
            || plan.nodes.iter().any(|node| {
                node_bindings(plan, &node).any(|b| {
                    b.is_style(StyleId::TextBoxTrim)
                        || exact_core_plan::selection_binding(plan, &b)
                            && node.node_type == NodeType::View as u8
                            && exact_core_plan::literal_text(plan, &node, PropId::SemanticTag)
                                != Some("article")
                })
            }))
}

/// A text container needs the styled measurer even when its runs use the default font.
pub fn inline_paragraphs(plan: &Plan) -> bool {
    container_nodes(plan).any(|parent| plan.node(parent).node_type == NodeType::Text as u8)
}

/// A leaf's authored state is already applied by the accessibility presenter.
pub(crate) fn accessibility_hidden(plan: &Plan) -> bool {
    container_nodes(plan).any(|id| {
        node_bindings(plan, &plan.node(id)).any(|b| {
            b.is_prop(PropId::AccessibilityElementsHidden)
                || b.is_style(StyleId::Display) && may_return_word(plan, &b, "none")
        })
    })
}

/// A dynamic role can produce a heading; the property id comes from the kernel table.
pub fn heading(plan: &Plan) -> bool {
    native_property(plan, &[PropId::AccessibilityRole])
}

pub fn control_label(plan: &Plan) -> bool {
    property_values(plan, PropId::SemanticTag)
        .any(|expr| literal_string(plan, expr) == Some("label"))
}

fn extends(plan: &Plan, image: bool) -> bool {
    plan.nodes.iter().any(|node| {
        (node.node_type == NodeType::Image as u8) == image
            && node_bindings(plan, &node).any(|b| {
                b.is_prop(PropId::SafeAreaExtend) && literal_string(plan, b.expr) != Some("none")
            })
    })
}

pub fn box_edges(plan: &Plan) -> bool {
    extends(plan, false)
}

pub fn image_edges(plan: &Plan) -> bool {
    extends(plan, true)
}

pub fn sized_control(plan: &Plan, kind: exact_schema::text::ControlSample) -> bool {
    use exact_schema::text::ControlSample::*;
    plan.nodes.iter().any(|node| {
        let matches = match kind {
            Button => exact_core_plan::button(plan, &node),
            Field => node.node_type == NodeType::TextInput as u8,
            Select => control_kind(plan, &node) == Some(exact_schema::ControlKind::Select),
            Switch => control_kind(plan, &node) == Some(exact_schema::ControlKind::Switch),
            Checkbox => control_kind(plan, &node) == Some(exact_schema::ControlKind::Checkbox),
        };
        matches
            && exact_core_plan::node_bindings(plan, &node).any(|b| {
                exact_core_plan::button_size_binding(&b)
                    || matches!(kind, Switch) && exact_core_plan::implicit_control_size(&b)
            })
    })
}

/// Whether this UIKit product links `Select.swift`.
pub(crate) fn select_control(plan: &Plan, canvas: bool, all_controls: bool) -> bool {
    !canvas && (all_controls || exact_core_link::plan_uses_select(plan))
}

pub(crate) fn slider(plan: &Plan, canvas: bool, all_controls: bool) -> bool {
    !canvas && (all_controls || native(plan, "Range"))
}

pub(crate) fn stepper(plan: &Plan, canvas: bool, all_controls: bool) -> bool {
    !canvas && (all_controls || exact_core_plan::needs_stepper(plan))
}

pub(crate) fn color_well(plan: &Plan, canvas: bool, all_controls: bool) -> bool {
    !canvas && (all_controls || exact_core_plan::needs_color_well(plan))
}

/// Whether this UIKit product links `Switch.swift`.
pub(crate) fn switch_control(plan: &Plan, canvas: bool, all_controls: bool) -> bool {
    !canvas && (all_controls || exact_core_plan::needs_switch(plan))
}

/// Select the system document picker only for file controls or a reloadable host.
pub(crate) fn file_picker(plan: &Plan, canvas: bool, all_controls: bool) -> bool {
    !canvas && (all_controls || native(plan, "File"))
}

pub fn scroll_edge_bar(plan: &Plan) -> bool {
    plan.router.is_some()
        && property_values(plan, exact_schema::PropId::Hatch)
            .any(|code| literal_string(plan, code) == Some("scroll-edge-bar"))
}

/// Select Swift sources with the complete catalogue. The base catalogue omits Image.
pub fn native(plan: &Plan, kind: &str) -> bool {
    let Some(want) = exact_scene_images::Kind::named(kind).filter(|k| k.name() == kind) else {
        return false;
    };
    plan.nodes
        .iter()
        .any(|node| native_kind(plan, &node) == Some(want))
}

/// UIKit and AppKit pass the previous cell bounds to the same engine decision.
pub const FOCUS_HEADER: &str = r#"typedef struct {
    uint32_t row, count;
    double left, right;
} ExactFocusCell;
size_t exact_apple_recovery_order(const ExactFocusCell *, size_t, size_t, size_t *, size_t);
"#;

mod fields;
pub(crate) use exact_core_plan::native_tables::textarea_dismissal;
pub use exact_core_plan::native_tables::uses_field_length as field_length;
pub use exact_core_plan::native_tables::uses_text_popover as text_popover;
pub use exact_engine_origin::plan_reads_wall_clock as reads_wall_clock;
pub use exact_origin_state::time::reads_region;
pub use fields::{
    alert_default, bare_field, block_handles, block_moves, date_picker, field_graphemes,
    field_submit, field_without_value, growing_textarea, header_default, markdown_editor,
    markdown_format, password_field, prompt_fields, search_field, spaced_field, textarea,
    textarea_input,
};
pub(crate) use fields::{
    alert_nodes, caret_color, field_completion, field_handles, field_insets, field_policy,
    field_refuses, inline_cancel, number_field, secure_field_text, suggestions,
    unsupported_keyboard_contexts, DatePickers,
};

pub(crate) fn keyboard_context(plan: &Plan) -> bool {
    property_values(plan, PropId::KeyboardContext)
        .next()
        .is_some()
}

pub(crate) fn keyboard_accessory(plan: &Plan) -> bool {
    fields::textareas(plan).any(|node| has_prop(plan, &node, PropId::KeyboardAccessory))
}

/// Whether a text field hears either end of a composition. One observer serves both.
pub(crate) fn composition(plan: &Plan) -> bool {
    composition_start(plan) || field_handles(plan, EventKind::Compositionend)
}

pub(crate) fn composition_start(plan: &Plan) -> bool {
    field_handles(plan, EventKind::Compositionstart)
}

/// Whether a text field hands pasted text and files to the app.
pub fn paste(plan: &Plan) -> bool {
    field_handles(plan, EventKind::Paste)
}

pub(crate) fn marked_input(plan: &Plan) -> bool {
    fields::inputs(plan).any(|node| {
        node.handlers.iter().any(|id| {
            let handler = plan.handler(id);
            handler.event == EventKind::Input
                && plan.action(handler.action).params.len > handler.args.len + 1
        })
    })
}

pub(crate) fn field_selection(plan: &Plan) -> bool {
    field_handles(plan, EventKind::Selectionchange)
}

pub(crate) fn smart_typing(plan: &Plan) -> bool {
    use PropId::{SmartDashes, SmartInsertDelete, SmartQuotes};
    native_property(plan, &[SmartQuotes, SmartDashes, SmartInsertDelete])
}

pub fn writing_suggestions(plan: &Plan) -> bool {
    native_property(plan, &[PropId::WritingSuggestions])
}

pub(crate) fn next_on_pad(plan: &Plan) -> bool {
    use exact_apple_stamp::popovers::{all_closed_words, last_prop};

    let may_be = |binding: Option<exact_plan::BindingsRow>, values: &[&str]| {
        let Some(b) = binding else { return false };
        let excluded = |s: &str| !values.iter().any(|v| v.eq_ignore_ascii_case(s));
        !all_closed_words(plan, &b, excluded)
    };
    fields::inputs(plan).any(|node| {
        let prop = |id| last_prop(plan, &node, id);
        let mode = || prop(PropId::InputMode).or_else(|| prop(PropId::Type));
        let otp = |token: &str| token.eq_ignore_ascii_case("one-time-code");
        handles(plan, &node, EventKind::Submit)
            && may_be(prop(PropId::EnterKeyHint), &["next"])
            && may_be(mode(), &["numeric", "number", "decimal"])
            && !prop(PropId::Autocomplete)
                .and_then(|b| literal_string(plan, b.expr))
                .is_some_and(|s| s.split_ascii_whitespace().any(otp))
    })
}

pub(crate) fn row_menus(plan: &Plan) -> bool {
    plan.nodes.iter().any(|link| {
        has_prop(plan, &link, PropId::ContextPopover)
            && has_prop(plan, &link, PropId::Href)
            && classify::ancestor_nodes(plan, link.parent, link.arm)
                .into_iter()
                .any(|id| {
                    let node = plan.node(id);
                    node.node_type == NodeType::List as u8
                        || node_props(plan, &node)
                            .any(|b| exact_core_plan::presentation::grouped_row(&b))
                })
    })
}

pub(crate) fn has_prop(plan: &Plan, node: &NodesRow, prop: PropId) -> bool {
    node_bindings(plan, node).any(|b| b.is_prop(prop))
}

pub(crate) fn property_values(plan: &Plan, prop: PropId) -> impl Iterator<Item = Code> + '_ {
    plan.bindings
        .iter()
        .filter(move |b| b.is_prop(prop))
        .map(|b| b.expr)
}

/// UIKit's own interaction sends `contextmenu` for a link that opens a menu, without the event's
/// record. A tab's menu asks whether the tab has such an action.
pub(crate) fn context_events(plan: &Plan) -> bool {
    plan.takes_event_record(EventKind::Contextmenu, 0)
        || plan.nodes.iter().any(|node| {
            exact_core_plan::handles(plan, &node, EventKind::Contextmenu)
                && !(has_prop(plan, &node, PropId::ContextPopover)
                    && has_prop(plan, &node, PropId::Href))
        })
}

pub(crate) fn listens(plan: &Plan, event: EventKind) -> bool {
    plan.handlers.iter().any(|h| h.event == event)
}

pub(crate) fn uses_box_transforms(plan: &Plan) -> bool {
    if exact_core_link::plan_uses_box_lists(plan)
        || exact_core_link::plan_uses_translate(plan)
        || presentation::hears_pan(plan)
    {
        return true;
    }
    let vectors = vector_sites(plan);
    plan.nodes.iter().enumerate().any(|(site, node)| {
        presentation::uses_box_transform(plan, &node, vectors.contains(&(site as u32)))
    })
}

fn gesture_carried_style(id: u32) -> bool {
    use StyleId::*;
    matches!(
        StyleId::from_bit(id),
        Some(Translate | TranslatePercent | TranslateZ | Scale | Opacity | TouchAction)
    )
}
/// A page of a stack paints its outer element.
pub fn page_fills(plan: &Plan) -> bool {
    plan.nodes.iter().any(|n| {
        has_prop(plan, &n, PropId::NavigationKey)
            && node_styles(plan, &n).any(|b| b.is_style(StyleId::BackgroundColor))
    })
}
/// A wrapped sheet heading needs the styled presenter to centre each line.
pub fn text_styles(plan: &Plan) -> bool {
    plan.nodes.iter().any(|n| {
        node_styles(plan, &n).any(|b| {
            exact_scene_images::uikit_style(b.id.into())
                .is_some_and(|r| r.3 && !(r.2 && !b.written && has_heading(plan, &n)))
        })
    }) || exact_core_plan::native_tables::needs_sheet_headers(plan)
}
pub use exact_core_plan::{format_tier2_promotion_diagnostic, tier2_carried_style, Tier2Promotion};

/// Build-time per-feature predicate (`P18`, `LLP 1186.003` D1, `LLP 1236.000` D3) naming
/// every authored plan node and property (outside SVG vector sites) that promotes an Apple
/// build from Tier 1 (`0 B` `exact-text`) to Tier 2 (`exact-text` + `CoreTextShaper` +
/// `GlyphTextView`).
pub fn tier2_text_promotions(plan: &Plan) -> Vec<Tier2Promotion> {
    exact_core_plan::tier2_text_promotions(plan, &vector_sites(plan))
}

/// Whether the authored plan promotes to Tier-2 inline text outside SVG vector sites
/// (`LLP 1186.003` D1, `LLP 1236.000` D3).
pub fn needs_tier2_text(plan: &Plan) -> bool {
    !tier2_text_promotions(plan).is_empty()
}

/// Every unsupported authored style is refused before a platform revision is applied.
pub fn style_refusals(plan: &Plan) -> Vec<(u32, &'static str)> {
    style_refusals_for_tier(plan, false)
}

/// Unsupported authored style refusals for Tier 1 (`tier2 = false`) or Tier 2 (`tier2 = true`).
pub fn style_refusals_for_tier(plan: &Plan, tier2: bool) -> Vec<(u32, &'static str)> {
    style_refusals_for_product(plan, tier2, false)
}

pub(crate) fn style_refusals_for_product(
    plan: &Plan,
    tier2: bool,
    canvas: bool,
) -> Vec<(u32, &'static str)> {
    let vectors = classify::authored_vector_sites(plan);
    let mut cache = ComponentCache::default();
    let opt_outs = StyleOptOuts::new(Mounts::new(plan, &mut cache), AdmissionHost::UIKit);
    let mounts = &opt_outs.mounts;
    // An unrelated promotion can coexist with a native row. A promotion
    // inherited by the row or introduced within its content cannot.
    let mut promoted = std::collections::BTreeSet::new();
    let mut parents = std::collections::BTreeSet::new();
    if tier2 && (requires_label_breaks(plan) || line_room(plan) || numerals(plan)) {
        promoted.extend(
            exact_core_plan::tier2_text_promotions(plan, &vectors)
                .into_iter()
                .map(|p| p.node),
        );
        // A different paragraph may already have linked the glyph renderer.
        // An unresolved wrap or alignment can select it later in this row.
        for (i, node) in plan.nodes.iter().enumerate() {
            if !vectors.contains(&(i as u32))
                && node_styles(plan, &node).any(|b| {
                    matches!(
                        StyleId::from_bit(b.id.into()),
                        Some(StyleId::OverflowWrap | StyleId::TextAlign)
                    ) && b.direct_text(plan).is_none()
                })
            {
                promoted.insert(i as u32);
            }
        }
        for &site in &promoted {
            parents.insert(site);
            let node = plan.node(NodesId(site));
            parents.extend(mounts.ancestors(&node).into_iter().map(|id| id.0));
        }
    }
    let leaf = exact_core_plan::leaf_test(plan);
    let hidden = mounts.hidden_content(&leaf);
    let anchored = exact_apple_stamp::popovers::anchored(mounts, crate::admit::inactive_site);
    let gaps_lines = &exact_core_plan::gaps_lines(plan);
    classify::uikit_style_nodes(plan, vectors)
        .flat_map(|(i, n, styles)| {
            let gesture = exact_apple_stamp::gesture::has_gesture(plan, &n);
            let site = NodesId(i as u32);
            let mut style = classify::uikit_node_style(site, &opt_outs, &leaf, &hidden, &anchored);
            let reorder_handle = has_prop(plan, &n, PropId::ReorderFor);
            let (parents, promoted) = (&parents, &promoted);
            let promoted_here = std::cell::LazyCell::new(move || {
                let promoted_parent = |id: &NodesId| promoted.contains(&id.0);
                parents.contains(&site.0) || mounts.ancestors(&n).iter().any(promoted_parent)
            });
            let competing_pan = handles(plan, &n, EventKind::Pan)
                && (canvas
                    || presentation::may_have_gesture(plan, &n)
                    || reorder_handle
                    || node_bindings(plan, &n).any(|b| {
                        b.is_prop(PropId::HeightDragFor) || b.is_prop(PropId::TransformDragFor)
                    }));
            let is_input = n.node_type == NodeType::TextInput as u8;
            styles
                .filter_map(move |b| {
                    let id = b.id as u32;
                    let conflicts = (id == StyleId::Hyphens as u32
                        || id == StyleId::ContentTransition as u32
                        || id == StyleId::TextBoxTrim as u32
                        || gaps_lines(b))
                        && !promoted.is_empty()
                        && *promoted_here;
                    let (name, carried) = style(&b, conflicts);
                    if canvas
                        && (id == StyleId::BackgroundImage as u32
                            || id == StyleId::Rotate as u32
                            || id == StyleId::Transform as u32
                            || id == StyleId::LayoutTransition as u32
                            || (!gesture && id == StyleId::Scale as u32)
                            || exact_core_plan::selection_binding(plan, &b))
                    {
                        return Some((i as u32, name));
                    }
                    let carried = carried
                        || (tier2 && tier2_carried_style(id))
                        || (gesture && gesture_carried_style(id))
                        || (reorder_handle && id == StyleId::TouchAction as u32)
                        || (is_input && id == StyleId::OverflowWrap as u32);
                    (!carried).then_some((i as u32, name))
                })
                .chain(competing_pan.then_some((i as u32, "pan")))
        })
        .filter(|&(id, _)| !crate::admit::inactive_site(plan, NodesId(id)))
        .chain(presentation::invalid_handles(plan))
        .collect()
}

/// Element reveals end with three literal options in block, inline, behavior order.
/// A keyed list seek has its own window placement.
pub(crate) fn smooth_end_reveal(plan: &Plan) -> bool {
    use exact_plan::{Opcode, StrId};
    if !plan.strings.iter().any(|s| s == "smooth") {
        return false;
    }
    plan.actions.iter().any(|action| {
        let mut options = [None; 3];
        instructions_of(plan.read_code_at(action.body).0)
            .flatten()
            .any(|ins| {
                let word = || plan.str(StrId(ins.args[0] as u32));
                let matched = ins.op == Opcode::Command
                    && ins.args[1] == 4
                    && word() == "scrollIntoView"
                    && options[0] == Some("end")
                    && options[2] == Some("smooth");
                options = [options[1], options[2], (ins.op == Opcode::Str).then(word)];
                matched
            })
    })
}

/// Whether a reveal of a list's row is smooth. The behavior is always a literal, and the outer row
/// and the offset after it can take several instructions, so the word counts anywhere since the last
/// stored value or command.
pub(crate) fn smooth_row_reveal(plan: &Plan) -> bool {
    use exact_plan::{Opcode, StrId};
    plan.actions.iter().any(|action| {
        let mut smooth = false;
        instructions_of(plan.read_code_at(action.body).0)
            .flatten()
            .any(|ins| {
                let word = || plan.str(StrId(ins.args[0] as u32));
                match ins.op {
                    Opcode::Str => smooth |= word() == "smooth",
                    Opcode::StoreSlot => smooth = false,
                    Opcode::Command => {
                        return core::mem::take(&mut smooth)
                            && ins.args[1] == 7
                            && word() == "scrollIntoView"
                    }
                    _ => {}
                }
                false
            })
    })
}

pub(crate) fn scroll_drag_end(plan: &Plan) -> bool {
    listens(plan, EventKind::Scrolldragend)
}

/// Lists read offsets for windowing and edges. Plain scrollers need reports
/// only for authored callbacks (LLP 1172.005 E2), such as the `toggle` of a row's swipe.
pub fn reports(plan: &Plan) -> bool {
    exact_core_plan::geometry_scroll_phase(plan)
        || has_node(plan, NodeType::List)
        || exact_core_plan::uses_scroll_metrics(plan)
        || exact_core_plan::snap_changes(plan)
        || exact_core_plan::presentation::has_swipe_toggles(plan)
        || plan.handlers.iter().any(|handler| {
            matches!(
                handler.event,
                EventKind::Scroll
                    | EventKind::Scrollend
                    | EventKind::Scrolldragstart
                    | EventKind::Scrolldragend
                    | EventKind::Intersect
            )
        })
}

pub(crate) fn material_container(plan: &Plan) -> bool {
    container_nodes(plan).any(|id| {
        let node = plan.node(id);
        has_prop(plan, &node, PropId::BackgroundMaterial)
            || has_prop(plan, &node, PropId::GlassGroup)
    })
}

/// A list of leaf rows cannot enclose another row. Include conditional
/// containers, component bodies and custom overlays as well as native ones.
pub(crate) fn moving_mounts(plan: &Plan) -> bool {
    let scroll = has_node(plan, NodeType::ScrollView);
    alerts(plan)
        || sdui(plan)
        || scroll && reports(plan)
        || (scroll || has_node(plan, NodeType::List))
            && (native_property(plan, &[PropId::ReorderGroup])
                || container_nodes(plan).any(|id| {
                    let node = plan.node(id);
                    node.arm.is_some()
                        || node_styles(plan, &node).any(|b| {
                            b.id == StyleId::PositionType as u16
                                && literal_string(plan, b.expr).is_none_or(|s| s == "absolute")
                        })
                }))
}

/// Select a native wake handler when the engine can report a deadline, and for sounds, whose
/// voices start and end on the engine's clock.
pub fn clock(plan: &Plan) -> bool {
    !exact_core_plan::never_wakes(plan) || exact_core_plan::sounds_required(plan)
}

/// Wake with the display's frames for `every(frame)`.
pub fn frame_timers(plan: &Plan) -> bool {
    plan.timers.iter().any(|t| t.frame)
}

/// An image below a pressable control must pass the hit to that control.
pub(crate) fn image_control_hit(plan: &Plan) -> bool {
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);
    plan.nodes.iter().any(|node| {
        node.node_type == NodeType::Image as u8
            && mounts.ancestors(&node).into_iter().any(|parent| {
                matches!(
                    NodeType::from_wire(plan.node(parent).node_type),
                    Some(NodeType::Control | NodeType::Pressable)
                )
            })
    })
}

pub mod headers;
pub use headers::grouped_labels;
pub(crate) mod symbols;
pub use symbols::SymbolIndex;

/// Optional native image roots are absent from an app that selects no image.
pub fn image_roots(symbols: &str) -> crate::Result<Vec<&'static str>> {
    Ok(SymbolIndex::parse(symbols)?.image_roots())
}

mod access;
use access::names_role;
pub(crate) use access::{
    access_disabled, accessibility_focus, disclosures, element_access, may_have_role,
    radio_segments, status_announcements,
};
pub use access::{accessibility, has_role, key_groups, landmarks, segments, spoken_ranges};
mod keys;
pub(crate) use keys::{
    canvas_keyboard, custom_controls, key_box, key_canvas, keyboard_controls, separator_base,
    separator_keys, window_keys,
};

fn appearance_none(plan: &Plan, node: &NodesRow) -> bool {
    node_styles(plan, node)
        .filter(|b| b.is_style(StyleId::Appearance))
        .last()
        .is_some_and(|b| literal_string(plan, b.expr) == Some("none"))
}

mod text;
pub(crate) use text::vertical_text;
pub use text::{
    face_options, markdown_labels, numerals, requires_label_breaks, text_decorations, typography,
};

pub fn symbol_value(plan: &Plan) -> bool {
    plan.bindings
        .iter()
        .any(|b| b.is_style(StyleId::SymbolValue))
}

pub fn symbol_scale(plan: &Plan) -> bool {
    selects_style(plan, |style| style == StyleId::SymbolScale)
}

pub fn symbol_replace(plan: &Plan) -> bool {
    plan.bindings
        .iter()
        .any(|b| b.is_style(StyleId::SymbolEffect) && b.direct_text(plan) != Some("none"))
}

/// Whether a symbol can take the filled form of its name.
pub fn symbol_variants(plan: &Plan) -> bool {
    plan.bindings
        .iter()
        .any(|b| b.is_style(StyleId::SymbolVariant))
}

/// Whether a text can keep both ends of a line that is too long for its box.
pub fn middle_ellipsis(plan: &Plan) -> bool {
    plan.bindings.iter().any(exact_core_plan::cuts_middle(plan))
}

pub use exact_core_plan::line_room;

pub use exact_core_plan::needs_dialogs as alerts;

pub fn modal_panels(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        has_prop(plan, &node, PropId::Popover)
            && node_props(plan, &node).any(|b| {
                b.id == PropId::SemanticTag as u16 && names_role(plan, b.expr, &["dialog"])
            })
    })
}

pub fn dialog_sheet(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        let props = || node_props(plan, &node);
        props().any(|b| b.id == PropId::SemanticTag as u16 && names_role(plan, b.expr, &["dialog"]))
            && !props().any(|b| {
                b.id == PropId::AccessibilityRole as u16
                    && literal_string(plan, b.expr) == Some("alertdialog")
            })
    })
}

fn native_style_group(plan: &Plan, group: &str) -> bool {
    plan.bindings.iter().any(|b| {
        b.kind == BindingKind::Style
            && exact_scene::uikit_style(b.id.into())
                .is_some_and(|r| exact_scene::NATIVE_STYLE_GROUPS.contains(&(r.0, group)))
    })
}
pub fn colour_scopes(plan: &Plan) -> bool {
    native_style_group(plan, "colour_scope")
        || (route_sheets(plan) && exact_core_plan::presentation::has_grouped_rows(plan))
}
pub fn scroll_indicators(plan: &Plan) -> bool {
    native_style_group(plan, "indicators")
}
pub fn snap(plan: &Plan) -> bool {
    native_style_group(plan, "snap")
}
pub fn press_haptics(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        node_bindings(plan, &node).any(|b| exact_core_plan::active_press_cue(plan, &b))
            && (matches!(
                NodeType::from_wire(node.node_type),
                Some(NodeType::TextInput | NodeType::Pressable)
            ) || (node.node_type == NodeType::Control as u8
                && matches!(
                    control_kind(plan, &node),
                    Some(ControlKind::Button | ControlKind::Select)
                ))
                || exact_core_plan::has_press_action(plan, &node))
    })
}
pub fn visual_effects(plan: &Plan) -> bool {
    native_style_group(plan, "effects") || native_property(plan, &[PropId::DisabledStyled])
}
pub fn appearance_effects(plan: &Plan) -> bool {
    visual_effects(plan) || snap(plan)
}

pub use exact_core_plan::route_sheets;

/// An inspector attaches beside a page of a split. Without one it is only a sheet.
pub fn attached_inspectors(plan: &Plan) -> bool {
    !plan.route_inspectors.is_empty() && !plan.route_splits.is_empty()
}

pub fn autofocus(plan: &Plan) -> bool {
    native_property(plan, &[PropId::Autofocus])
}

pub fn pinned_headers(plan: &Plan) -> bool {
    plan.nodes.iter().enumerate().any(|(index, node)| {
        node_styles(plan, &node).any(|b| {
            b.id == StyleId::PositionType as u16
                && literal_string(plan, b.expr).is_none_or(|v| v == "sticky")
        }) && exact_core_plan::Site::section_header(plan, NodesId(index as u32))
    })
}

pub(crate) fn may_return_word(plan: &Plan, binding: &exact_plan::BindingsRow, word: &str) -> bool {
    use exact_core_plan::binding_closed_values_with;
    use exact_plan::{Opcode::*, StrId};

    // A literal replaces any condition value. A jump carries the arm's
    // result to its join, and dropping match locals leaves the result intact.
    let mut incoming = std::collections::BTreeSet::new();
    let mut possible = true;
    for step in instructions_of(plan.code_at(binding.expr)) {
        let Ok(i) = step else { return true };
        possible |= incoming.remove(&i.pc);
        if matches!(i.op, JumpIfFalse | JumpIfNone) || (i.op == Jump && possible) {
            incoming.insert(i.args[0] as usize);
        }
        possible = match i.op {
            Str => plan.str(StrId(i.args[0] as u32)) == word,
            DropLocal | Return => possible,
            _ => true,
        };
    }
    // A slot or derive can itself have a closed set of values.
    possible
        && binding_closed_values_with::<{ u32::MAX }>(plan, binding, true, |value| {
            (value.as_str()? != word).then_some(())
        })
        .is_none()
}

mod bars;
pub(crate) use bars::{
    back_title, context_menu_actions, large_titles, late_bar, leading_titles,
    prominent_header_button, split_detail_bar, tab_targets, uikit_navigation_chrome,
};
pub use bars::{
    clear_bars, header_search, header_shortcuts, header_subtitle, hidden_bars, navigation_chrome,
    search_controls, tab_contexts, tab_drops, tab_fade, tab_menus, uikit_search,
};
use bars::{is_header, projects_bar};

pub(crate) fn size_classes(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .any(|row| exact_core_plan::geometry_size_classes(plan, row))
}

pub(crate) fn tab_presentation(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .any(|r| exact_core_plan::geometry_tab_presentation(plan, r))
}

pub(crate) fn accessory_environment(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .any(|row| exact_core_plan::geometry_tab_accessory(plan, row))
}

pub(crate) fn canvas_traits(plan: &Plan) -> impl Iterator<Item = (&'static str, &'static str)> {
    [
        tab_presentation(plan).then_some((
            "resource.exactGeometry.tabBarPlacement",
            "The iOS Canvas host cannot read `tabBarPlacement` or `isTabBarShowingSections`. Omit these fields and always show the page shortcuts.",
        )),
        accessory_environment(plan).then_some((
            "resource.exactGeometry.tabAccessoryEnvironment",
            "The iOS Canvas host cannot read `tabAccessoryEnvironment`. Omit this field and use an accessory layout that fits both placements.",
        )),
        size_classes(plan).then_some((
            "resource.exactGeometry.sizeClasses",
            "The iOS Canvas host cannot read `horizontalSizeClass` or `verticalSizeClass`. Remove these fields from the `exactGeometry` shape or remove the canvas.",
        )),
    ]
    .into_iter()
    .flatten()
}

mod drops;
pub(crate) use drops::unlinked_file_drops;
pub use drops::{
    drag_assets, drag_files, drag_links, drag_results, file_drops, link_moves, local_drops,
};

pub fn spring_links(plan: &Plan) -> bool {
    native_property(plan, &[PropId::Springload])
}
pub fn hrefs(plan: &Plan) -> bool {
    native_property(plan, &[PropId::Href])
}
#[path = "../../inset_readers.rs"]
pub mod inset_readers;
pub(crate) use inset_readers::style_reads;

mod viewport;
pub use viewport::glass_availability;
pub use viewport::{
    appkit_viewport, appkit_window_insets, color_differentiation, fold_env, geometry_scroll,
    keyboard_geometry, show_borders, viewport, viewport_preferences, window_corners,
};
pub(crate) use viewport::{keyboard_drag, reads_layout_region, resource_usage, screen_turn};

pub use exact_core_plan::geometry_hierarchy as native_chain;
pub use exact_core_plan::reads_resource;

/// SVG admission belongs to the build-time lowering, including every descendant's bindings.
pub use classify::vector_sites;

/// UIKit selects the identifier reader from the plan's compiled property bindings.
pub fn test_identifiers(plan: &Plan) -> bool {
    native_property(plan, &[PropId::TestId])
}

/// Opt-in SDUI host bridge selection (`LLP 1210.000`, `P9`: 0 B on apps without SDUI surfaces).
pub(crate) fn sdui(plan: &Plan) -> bool {
    let has_x3rs_fetch = plan.fetches.iter().any(|fetch| {
        plan.fetch_parts(fetch.headers).any(|(name, value)| {
            name.eq_ignore_ascii_case("Accept") && value == "application/vnd.exact.x3rs+bin"
        })
    });
    if has_x3rs_fetch {
        return true;
    }
    let surfaces = ["remote-surface", "widget-surface"];
    property_values(plan, PropId::SemanticTag).any(|code| names_role(plan, code, &surfaces))
}

#[cfg(test)]
#[path = "selection_border_tests.rs"]
mod border_tests;

pub fn shared_labels(plan: &Plan) -> bool {
    exact_core_plan::shared_elements(plan)
        && exact_core_plan::presentation::uses_layout_motion(plan)
}
