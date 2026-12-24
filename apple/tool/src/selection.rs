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
use exact_engine_origin::{notebook_write_stamps, ClockEntries, CollectionLinks};
use exact_plan::bytecode::instructions_of;
use exact_plan::collection::{Admission, CollectionPlan};
use exact_plan::{BindingKind, Code, EventKind, NodesId, NodesRow, Plan};
use exact_schema::{ControlKind, NodeType, PropId, StyleId, StyleMask};
include!("../../link_table.rs");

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
                    Some(FormatDate | FormatNumber | ToFixed | FormatDecimal | FormatDay) => {
                        format = true
                    }
                    Some(
                        Frame | Measure | RangeFrame | ElementFromPoint | ElementsFromPoint
                        | QuerySelectorAll,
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
#[cfg(test)]
pub(crate) use canvas::canvas;
#[cfg(all(test, target_os = "macos"))]
pub(crate) use canvas::drawing_worker;
pub(crate) use canvas::{app_canvas, app_drawers_requested, resident_canvas, CanvasSelection};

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

/// The collection entries an origin product's archive compiles, decided from the plan by
/// the rule every host's selection follows ([`CollectionLinks::for_plan`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OriginCollection {
    /// Ascending primary key: the flat reader and entries.
    Flat,
    /// A declared order: the projected fold, window checks and store entries.
    Projected,
    /// The projected entries and Notebook's selected write entry.
    Notebook,
}

/// The envelope reader and the owned code representation compiled into its archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OriginArchive {
    pub collection: OriginCollection,
    pub paged_code: bool,
    pub field_defaults: bool,
    pub live_reads: bool,
    pub localized: bool,
}

impl OriginArchive {
    pub(crate) fn for_envelope(envelope: &[u8]) -> Result<Self> {
        let opened = open_collection(envelope)?;
        let paged_code = opened.plan().needs_code_paging();
        Ok(Self {
            localized: opened.plan().locale.is_some(),
            field_defaults: !opened.plan().declared_defaults().is_empty(),
            live_reads: opened.plan().has_live_sources(),
            collection: OriginCollection::for_plan(&opened).check(opened)?,
            paged_code,
        })
    }

    pub(crate) fn with_updates(mut self, updates: bool) -> Self {
        self.paged_code |= updates;
        self
    }
}

impl OriginCollection {
    fn for_plan(opened: &CollectionPlan) -> Self {
        if notebook_write_stamps(opened) {
            Self::Notebook
        } else if opened.declaration().projected_order().is_some() {
            Self::Projected
        } else {
            Self::Flat
        }
    }

    /// The generated registry calls the constructor exported only by its archive.
    pub(crate) fn constructor(self) -> &'static str {
        match self {
            Self::Flat => "exact_origin_links_create_flat",
            Self::Projected => "exact_origin_links_create_projected",
            Self::Notebook => "exact_origin_links_create_notebook",
        }
    }

    /// Refuse, by the collection's name, a plan whose declaration these entries do not carry.
    pub(crate) fn check(self, opened: CollectionPlan) -> Result<Self> {
        let links = match self {
            Self::Flat => CollectionLinks::FLAT,
            Self::Projected => CollectionLinks::FLAT.with_projected_order(),
            Self::Notebook => CollectionLinks::NOTEBOOK,
        };
        links.select(opened).map_err(|reason| {
            format!("{reason}; an Apple origin product carries the flat or the projected entries")
        })?;
        Ok(self)
    }

    /// The origin archive's Cargo features for this selection.
    pub(crate) fn features(self) -> &'static [&'static str] {
        match self {
            Self::Flat => &[],
            Self::Projected => &["--features", "projected-order"],
            Self::Notebook => &["--features", "notebook-write-stamps"],
        }
    }
}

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

/// UIKit also reads the accent mask, reports marked text and paints field decorations.
pub fn native_hints(plan: &Plan) -> bool {
    uikit_native_hints(plan, true)
}

/// The local origin archive reports scroll offsets without the native list placement table.
pub(crate) fn uikit_native_hints(plan: &Plan, list_placement: bool) -> bool {
    shared_hints(plan, list_placement)
        || menu_commands(plan)
        || marked_input(plan)
        || composition_end(plan)
        || exact_core_link::plan_paints_accent(plan)
        || exact_core_plan::field_decorations(plan)
}

// MenuCommand is in the native catalogue. A shortcut alone has a standalone row.
pub(crate) fn menu_commands(plan: &Plan) -> bool {
    plan.bindings.iter().any(|b| {
        b.is_prop(PropId::MenuPlacement)
            && literal_string(plan, b.expr).is_none_or(|value| {
                value
                    .split_whitespace()
                    .any(|word| !matches!(word, "none" | "dock" | "status"))
            })
    })
}

pub(crate) fn shortcuts(plan: &Plan) -> bool {
    native_property(plan, &[PropId::AccessibilityKeyShortcuts])
}

pub(crate) fn control_hints(plan: &Plan) -> bool {
    use exact_scene_images::Kind::{Button, Field, Image, NativeView, Pressable, Switch};
    plan.nodes.iter().any(|n| {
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
        || field_insets(plan)
        || markdown_labels(plan)
        || field_selection(plan)
        || fields::search_field(plan)
        || exact_core_plan::uses_text_selection(plan)
        || exact_core_link::plan_uses_gradient(plan)
        || window_keys(plan)
        || fields::content_insets(plan, NodeType::Text)
        || exact_core_link::plan_uses_foreground_blur(plan)
        || plan
            .bindings
            .iter()
            .any(|b| presentation::rotates(&b))
        || press_haptics(plan)
        || scroll_drag_start(plan)
        || classify::system_bars(plan)
        || authored_native_hints(plan)
        // The placement table is native (LLP 1172.002.001).
        || list_placement && exact_core_plan::lists::places(plan)
}

fn authored_native_hints(plan: &Plan) -> bool {
    plan.bindings.iter().any(|b| {
        b.kind == BindingKind::Prop
            && PropId::from_wire(b.id)
                .is_some_and(|p| exact_scene::NATIVE_PROPS.contains(&p.name()))
    }) || native_style_group(plan, "fields")
}

/// Authored appearance is a separate Swift source, absent from a plan that uses none.
pub fn appearance(plan: &Plan) -> bool {
    view_region_styles(plan)
        || native_property(plan, &exact_schema::safe_area::MARGIN_PROPERTIES)
        || selects_style(plan, |style| {
            let field = style.name();
            (!StyleMask::LAYOUT.has(style)
                && !matches!(
                    style,
                    StyleId::OutlineStyle | StyleId::PositionArea | StyleId::ScrollBehavior
                ))
                || field.starts_with("border_")
                || ["overflow_x", "overflow_y"].contains(&field)
        })
}

// These styles need a view even if the box has no other presentation.
pub(crate) fn view_region_styles(plan: &Plan) -> bool {
    style_reads(plan, |_, _, text| {
        (text.contains("--exact-layout-margins-") || text.contains("--exact-readable-content-"))
            && exact_kernel_style::style::env::reads_local_region(text)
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

/// A text container needs the styled measurer even when its runs use the default font.
pub fn inline_paragraphs(plan: &Plan) -> bool {
    container_nodes(plan).any(|parent| plan.node(parent).node_type == NodeType::Text as u8)
}

/// A leaf's authored state is already applied by the accessibility presenter.
pub(crate) fn accessibility_hidden(plan: &Plan) -> bool {
    container_nodes(plan)
        .any(|id| has_prop(plan, &plan.node(id), PropId::AccessibilityElementsHidden))
}

/// A dynamic role can produce a heading; the property id comes from the kernel table.
pub fn heading(plan: &Plan) -> bool {
    native_property(plan, &[PropId::AccessibilityRole])
}

/// Whether this UIKit product links `Select.swift`.
pub(crate) fn select_control(plan: &Plan, canvas: bool, all_controls: bool) -> bool {
    !canvas && (all_controls || exact_core_link::plan_uses_select(plan))
}

pub(crate) fn slider(plan: &Plan, canvas: bool, all_controls: bool) -> bool {
    !canvas && (all_controls || native(plan, "Range"))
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

mod fields;
pub(crate) use exact_core_plan::native_tables::uses_field_length as field_length;
pub use exact_origin_state::time::reads_wall_clock;
pub use fields::{
    date_picker, field_submit, growing_textarea, markdown_editor, search_field, textarea,
};
pub(crate) use fields::{
    field_completion, field_handles, field_insets, field_policy, markdown_menu, secure_field_text,
    DatePickers,
};

pub(crate) fn textarea_dismissal(plan: &Plan) -> bool {
    fields::textareas(plan).any(|node| has_prop(plan, &node, PropId::KeyboardDismissMode))
}

pub(crate) fn composition_end(plan: &Plan) -> bool {
    field_handles(plan, EventKind::Compositionend)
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

pub(crate) fn has_prop(plan: &Plan, node: &NodesRow, prop: PropId) -> bool {
    node_bindings(plan, node).any(|b| b.is_prop(prop))
}

pub(crate) fn property_values(plan: &Plan, prop: PropId) -> impl Iterator<Item = Code> + '_ {
    plan.bindings
        .iter()
        .filter(move |b| b.is_prop(prop))
        .map(|b| b.expr)
}

pub(crate) fn listens(plan: &Plan, event: EventKind) -> bool {
    plan.handlers.iter().any(|h| h.event == event)
}

pub(crate) fn uses_box_transforms(plan: &Plan) -> bool {
    if exact_core_link::plan_uses_translate(plan) || presentation::hears_pan(plan) {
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
    if tier2 && requires_label_breaks(plan) {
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
    let leaf = classify::leaf_test(plan);
    let anchored = exact_apple_stamp::popovers::anchored(mounts, crate::admit::inactive_site);
    classify::uikit_style_nodes(plan, vectors)
        .flat_map(|(i, n, styles)| {
            let gesture = exact_apple_stamp::gesture::has_gesture(plan, &n);
            let site = NodesId(i as u32);
            let mut style = classify::uikit_node_style(site, &opt_outs, &leaf, &anchored);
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
                        || id == StyleId::TextBoxTrim as u32)
                        && !promoted.is_empty()
                        && *promoted_here;
                    let (name, carried) = style(&b, conflicts);
                    if canvas
                        && (id == StyleId::BackgroundImage as u32
                            || id == StyleId::Rotate as u32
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

pub(crate) fn scroll_drag_start(plan: &Plan) -> bool {
    listens(plan, EventKind::Scrolldragstart)
}

/// Lists read offsets for windowing and edges. Plain scrollers need reports
/// only for authored callbacks (LLP 1172.005 E2).
pub fn reports(plan: &Plan) -> bool {
    has_node(plan, NodeType::List)
        || plan.handlers.iter().any(|handler| {
            matches!(
                handler.event,
                EventKind::Scroll
                    | EventKind::Scrollend
                    | EventKind::Scrolldragstart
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

/// Select a native wake handler when the engine can report a deadline.
pub fn clock(plan: &Plan) -> bool {
    !exact_core_plan::never_wakes(plan)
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

pub(crate) mod symbols;
pub use symbols::SymbolIndex;

/// Optional native image roots are absent from an app that selects no image.
pub fn image_roots(symbols: &str) -> crate::Result<Vec<&'static str>> {
    Ok(SymbolIndex::parse(symbols)?.image_roots())
}

/// Select the presenter for mapped roles, computed roles and states
/// (LLP 1172.023.000 R11). The scene can also infer the link role from
/// href without a role binding.
pub fn accessibility(plan: &Plan) -> bool {
    hrefs(plan)
        || accessibility_rows(plan, None)
        || exact_core_plan::presentation::has_swipe_groups(plan)
}

pub fn landmarks(plan: &Plan) -> bool {
    accessibility_rows(plan, Some("LANDMARKS"))
}

mod keys;
pub(crate) use keys::{separator_keys, window_keys};

pub(crate) fn status_announcements(plan: &Plan) -> bool {
    accessibility_rows(plan, Some("STATUS_ANNOUNCEMENTS"))
}

pub fn status_role(plan: &Plan) -> bool {
    property_values(plan, PropId::AccessibilityRole).any(|code| names_role(plan, code, &["status"]))
}

fn appearance_none(plan: &Plan, node: &NodesRow) -> bool {
    node_styles(plan, node)
        .any(|b| b.is_style(StyleId::Appearance) && literal_string(plan, b.expr) == Some("none"))
}

pub(crate) fn radio_segments(plan: &Plan) -> bool {
    use exact_scene::Role;
    let has = |role: Role| {
        plan.nodes.iter().any(|node| {
            crate::admit::last_prop(plan, &node, PropId::AccessibilityRole)
                .is_some_and(|b| names_role(plan, b.expr, &[role.name()]))
                && !appearance_none(plan, &node)
                && (role == Role::Radiogroup
                    || native_kind(plan, &node) == Some(exact_scene_images::Kind::Button))
        })
    };
    native_property(plan, &[PropId::AccessibilityChecked])
        && has(Role::Radiogroup)
        && has(Role::Radio)
}

fn accessibility_rows(plan: &Plan, flag: Option<&str>) -> bool {
    if flag.is_some() && !native_property(plan, &[PropId::AccessibilityRole]) {
        return false;
    }
    let scene = scene_table();
    let rows = |key: &str| scene[key].as_array().unwrap();
    if flag.is_none() {
        let states: Vec<_> = rows("states")
            .iter()
            .filter_map(|s| PropId::from_name(s["prop"].as_str()?))
            .collect();
        if native_property(plan, &states) {
            return true;
        }
    }
    let names: Vec<_> = rows("roles")
        .iter()
        .filter(|r| r["uikit"]["feature"] == "accessibility")
        .filter(|r| flag.is_none_or(|flag| r["uikit"]["swift_flag"] == flag))
        .flat_map(|r| {
            std::iter::once(&r["name"]).chain(r["aliases"].as_array().into_iter().flatten())
        })
        .map(|name| name.as_str().unwrap())
        .collect();
    !names.is_empty()
        && property_values(plan, PropId::AccessibilityRole)
            .any(|code| names_role(plan, code, &names))
}

/// Whether a role binding's code can name one of `roles`: a string it pushes has one as a
/// token, or it reads anything but constants.
fn names_role(plan: &Plan, code: Code, roles: &[&str]) -> bool {
    use exact_plan::{Opcode, StrId};
    instructions_of(plan.code_at(code)).any(|decoded| {
        let Ok(i) = decoded else { return true };
        match i.op {
            Opcode::Str => plan
                .str(StrId(i.args[0] as u32))
                .split_ascii_whitespace()
                .any(|token| roles.iter().any(|r| r.eq_ignore_ascii_case(token))),
            Opcode::Number | Opcode::Bool | Opcode::Return => false,
            _ => true,
        }
    })
}

/// The worker does not use the label's hyphenation or trim its line boxes.
pub fn requires_label_breaks(plan: &Plan) -> bool {
    plan.bindings
        .iter()
        .any(|b| matches!(b.style_id(), Some(StyleId::Hyphens | StyleId::TextBoxTrim)))
}

pub fn markdown_labels(plan: &Plan) -> bool {
    plan.nodes.iter().any(|n| {
        n.node_type == NodeType::Text as u8
            && crate::admit::last_prop(plan, &n, PropId::Markup).is_some_and(|b| {
                literal_string(plan, b.expr).is_none_or(|s| s.eq_ignore_ascii_case("markdown"))
            })
    })
}

/// Optional typography fields select a separate catalogue; unused styles change no core records.
pub fn typography(plan: &Plan) -> bool {
    if markdown_labels(plan) {
        return true;
    }
    plan.nodes.iter().any(|n| {
        node_styles(plan, &n).any(|b| {
            exact_scene::uikit_style(b.id.into()).is_some_and(|r| {
                !(r.2 && !b.written && has_heading(plan, &n))
                    && exact_scene::TYPOGRAPHY_STYLES.contains(&r.0)
            })
        })
    })
}

pub use exact_core_plan::needs_dialogs as alerts;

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

pub fn prompt_fields(plan: &Plan) -> bool {
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);

    plan.nodes.iter().enumerate().any(|(index, field)| {
        field.node_type == NodeType::TextInput as u8
            && std::iter::once(NodesId(index as u32))
                .chain(mounts.ancestors(&field))
                .any(|id| {
                    node_props(plan, &plan.node(id)).any(|row| {
                        row.id == PropId::AccessibilityRole as u16
                            && names_role(plan, row.expr, &["alertdialog"])
                    })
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
pub(crate) fn press_haptics(plan: &Plan) -> bool {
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

pub fn route_sheets(plan: &Plan) -> bool {
    use exact_plan::RoutePresentation::{ModalOnCompact, Sheet};
    plan.routes
        .iter()
        .any(|r| matches!(r.presentation, Sheet | ModalOnCompact))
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

pub(crate) fn leading_titles(plan: &Plan) -> bool {
    if plan.router.is_none() {
        return false;
    }
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);
    let aligned = plan.nodes.iter().filter(|node| {
        node.node_type == NodeType::Text as u8
            && node_styles(plan, node).any(|b| {
                b.written
                    && b.is_style(StyleId::TextAlign)
                    && (may_return_word(plan, &b, "start") || may_return_word(plan, &b, "left"))
            })
            && node_props(plan, node).any(|b| {
                b.is_prop(PropId::AccessibilityRole) && may_return_word(plan, &b, "heading")
            })
            && exact_apple_stamp::popovers::last_prop(plan, node, PropId::AccessibilityHeadingLevel)
                .and_then(|b| exact_core_plan::literal_numbers(plan, &b))
                .is_none_or(|levels| levels.iter().any(|&level| level != 1.0))
    });
    let headers: std::collections::BTreeSet<_> = aligned
        .flat_map(|node| mounts.ancestors(&node))
        .filter(|&id| {
            let header = plan.node(id);
            is_header(plan, &header) && !appearance_none(plan, &header)
        })
        .collect();
    if headers.is_empty() {
        return false;
    }

    // The first non-metadata child supplies the bar. A conditional child can
    // disappear, so only an earlier fixed sibling rules out a header.
    let mut first = vec![u32::MAX; plan.nodes.len()];
    for node in plan.nodes.iter() {
        if let Some(parent) = node.parent {
            if !NodeType::from_wire(node.node_type).is_some_and(NodeType::is_metadata) {
                let slot = &mut first[parent.0 as usize];
                *slot = (*slot).min(node.order);
            }
        }
    }
    let mut selected = false;
    mounts.visit_child_sites(|id, parent, order| {
        if headers.contains(&id) && order <= first[parent.0 as usize] {
            let route = plan.node(parent);
            selected |=
                has_prop(plan, &route, PropId::NavigationKey) && !bar_disabled(plan, &route);
        }
    });
    selected
}

pub(crate) fn prominent_header_button(plan: &Plan) -> bool {
    use exact_apple_stamp::popovers::last_prop;

    let styled = plan.nodes.iter().filter(|node| {
        last_prop(plan, node, PropId::ButtonStyle)
            .is_some_and(|style| may_return_word(plan, &style, "bordered-prominent"))
    });
    in_header(plan, styled, false)
}

fn bar_disabled(plan: &Plan, route: &NodesRow) -> bool {
    node_props(plan, route)
        .any(|b| b.is_prop(PropId::NavigationBar) && literal_string(plan, b.expr) == Some("none"))
}

fn projects_bar(plan: &Plan, header: &NodesRow) -> bool {
    !appearance_none(plan, header)
        && !header
            .parent
            .is_some_and(|route| bar_disabled(plan, &plan.node(route)))
}

fn is_header(plan: &Plan, node: &NodesRow) -> bool {
    node_props(plan, node)
        .any(|b| b.is_prop(PropId::SemanticTag) && literal_string(plan, b.expr) == Some("header"))
}

fn in_header(plan: &Plan, mut nodes: impl Iterator<Item = NodesRow>, bar: bool) -> bool {
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);
    nodes.any(|node| {
        mounts.ancestors(&node).into_iter().any(|parent| {
            let header = plan.node(parent);
            is_header(plan, &header) && (!bar || projects_bar(plan, &header))
        })
    })
}

pub fn search_controls(plan: &Plan) -> bool {
    property_values(plan, PropId::ToolbarPlacement)
        .any(|code| literal_string(plan, code) == Some("search"))
}

pub fn header_search(plan: &Plan) -> bool {
    let search = fields::inputs(plan).filter(|node| {
        node_props(plan, node).any(|b| {
            b.id == PropId::Type as u16
                && literal_string(plan, b.expr).is_none_or(|value| value == "search")
        })
    });
    plan.router.is_some() && in_header(plan, search, false)
}

/// Whether a page's bar may have a subtitle, by the rule of `exact_schema::bars::header_shape`:
/// a text outside the bar's items, in a header with a heading. A text counts when the plan cannot
/// decide, because a missed subtitle would be visible nowhere.
pub fn header_subtitle(plan: &Plan) -> bool {
    use exact_apple_stamp::popovers::last_prop;
    use PropId::{AccessibilityRole as Role, Commandfor, Href, Popover, Popovertarget};
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);
    let text = |node: &NodesRow| node.node_type == NodeType::Text as u8;
    let titled: std::collections::BTreeSet<_> = (plan.nodes.iter())
        .filter(|node| {
            let role = last_prop(plan, node, Role).filter(|_| text(node));
            role.is_some_and(|b| names_role(plan, b.expr, &["heading"]))
        })
        .flat_map(|node| mounts.ancestors(&node))
        .collect();
    let word = |node: &NodesRow, prop| {
        let written = last_prop(plan, node, prop).and_then(|b| literal_string(plan, b.expr));
        written.filter(|word| !word.trim().is_empty())
    };
    let item = |node: &NodesRow| {
        let mut events = node.handlers.iter().map(|id| plan.handler(id).event);
        let words = [Href, Commandfor, Popovertarget, Popover];
        events.any(|event| event == EventKind::Press)
            || words.iter().any(|&prop| word(node, prop).is_some())
            || matches!(word(node, Role), Some("link" | "status" | "tablist"))
    };
    let above = |node: &NodesRow| enclosing_row(plan, node);
    let shown = plan.nodes.iter().filter(|node| {
        // The bar reads a text beside the heading in a pressable title.
        let mut boxes = std::iter::successors(above(node), |&id| above(&plan.node(id)))
            .take_while(|&id| !is_header(plan, &plan.node(id)));
        text(node)
            && word(node, Role).is_none()
            && !item(node)
            && boxes.all(|id| titled.contains(&id) || !item(&plan.node(id)))
    });
    let bar = |id| titled.contains(&id) && is_header(plan, &plan.node(id));
    plan.router.is_some()
        && shown
            .flat_map(|node| mounts.ancestors(&node))
            .any(|id| bar(id) && projects_bar(plan, &plan.node(id)))
}

pub fn header_shortcuts(plan: &Plan) -> bool {
    let bound = |node: &NodesRow| has_prop(plan, node, PropId::AccessibilityKeyShortcuts);
    plan.router.is_some() && in_header(plan, plan.nodes.iter().filter(bound), true)
}

pub(crate) fn uikit_navigation_chrome(plan: &Plan) -> bool {
    navigation_chrome(plan) || leading_titles(plan)
}

pub fn navigation_chrome(plan: &Plan) -> bool {
    use PropId::{NavigationBar, NavigationScroll, ViewportFit};
    plan.router.is_some()
        && (native_property(plan, &[NavigationBar, NavigationScroll, ViewportFit])
            || exact_core_plan::native_tables::listeners(plan, EventKind::Navigate)
                .any(|(_, node)| node.node_type != NodeType::WebView as u8)
            || replacement_back(plan))
}

fn replacement_back(plan: &Plan) -> bool {
    use PropId::{AccessibilityLabel, Disabled, Id, NavigationBack, TestId};
    let replaces = |node: &NodesRow| {
        let prop = |key| crate::admit::last_prop(plan, node, key);
        prop(AccessibilityLabel)
            .is_some_and(|b| literal_string(plan, b.expr).is_none_or(|s| !s.trim().is_empty()))
            || prop(TestId).is_some_and(|b| literal_string(plan, b.expr) != Some(""))
            || prop(Disabled).is_some_and(|b| {
                exact_core_plan::literal_value(plan, &b) != Some(exact_plan::Value::Bool(false))
            })
    };
    property_values(plan, NavigationBack).any(|code| {
        let name = literal_string(plan, code);
        return_if!(name == Some("") => false);
        plan.nodes.iter().any(|node| {
            let Some(id) = crate::admit::last_prop(plan, &node, Id) else {
                return false;
            };
            name.is_none_or(|s| may_return_word(plan, &id, s)) && replaces(&node)
        })
    })
}

/// Whether a page can hide its navigation bar.
pub fn hidden_bars(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        node_props(plan, &node)
            .any(|b| b.is_prop(PropId::NavigationBar) && may_return_word(plan, &b, "none"))
    })
}
pub fn local_drops(plan: &Plan) -> bool {
    use EventKind::{Dragenter, Dragleave, Dragover};
    native_property(plan, &[PropId::TransferType])
        && (native_property(plan, &[PropId::DropAccept])
            || plan
                .handlers
                .iter()
                .any(|h| matches!(h.event, Dragenter | Dragover | Dragleave)))
}

pub fn drag_links(plan: &Plan) -> bool {
    native_property(plan, &[PropId::TransferText, PropId::TransferFiles])
}
pub fn drag_assets(plan: &Plan) -> bool {
    native_property(plan, &[PropId::TransferPictures, PropId::TransferFiles])
}
pub fn spring_links(plan: &Plan) -> bool {
    native_property(plan, &[PropId::Springload])
}
pub fn hrefs(plan: &Plan) -> bool {
    native_property(plan, &[PropId::Href])
}
#[path = "../../inset_readers.rs"]
pub mod inset_readers;
pub(crate) use inset_readers::style_reads;
use inset_readers::{reads_local_safe_area, reads_window_safe_area};

pub fn geometry_scroll(plan: &Plan) -> bool {
    reads_resource(plan, "exactGeometry", &["scroll"])
}

pub fn viewport(plan: &Plan) -> bool {
    native_property(plan, &[PropId::ViewportFit])
        || reads_resource(plan, "exactGeometry", &["observations"])
        || reads_viewport(
            plan,
            &[
                "safeAreaTop",
                "safeAreaRight",
                "safeAreaBottom",
                "safeAreaLeft",
            ],
        )
}

// A local region adds one leading dash to the document name.
pub(crate) fn reads_layout_region(text: &str) -> bool {
    exact_kernel_style::style::env::Region::ALL
        .iter()
        .any(|region| text.contains(region.prefix()))
}

pub use exact_core_plan::geometry_hierarchy as native_chain;

/// Select the two optional document measurements independently.
pub fn appkit_window_insets(plan: &Plan) -> (bool, bool) {
    use exact_kernel_style::style::env::{SCREEN_PREFIX, WINDOW_PREFIX};
    let reads = |prefix: &str| style_reads(plan, |_, _, text| text.contains(prefix));
    if native_chain(plan) {
        return (true, true);
    }
    (reads(WINDOW_PREFIX), reads(SCREEN_PREFIX))
}

/// A window can receive additional insets even with its normal title bar.
pub fn appkit_viewport(plan: &Plan) -> bool {
    viewport(plan)
        || style_reads(plan, |_, _, text| {
            reads_local_safe_area(text) || reads_window_safe_area(text) || reads_layout_region(text)
        })
}

pub fn keyboard_geometry(plan: &Plan) -> bool {
    listens(plan, EventKind::Keyboardgeometrychange)
}

fn reads_viewport(plan: &Plan, names: &[&str]) -> bool {
    reads_resource(plan, "exactViewport", names)
}

pub use exact_core_plan::reads_resource;

/// Preferences need reports on trait changes even at a fixed window size.
pub fn viewport_preferences(plan: &Plan) -> bool {
    reads_viewport(
        plan,
        &[
            "screenReader",
            "prefersReducedMotion",
            "prefersReducedTransparency",
            "prefersContrast",
            "prefersColorScheme",
        ],
    )
}

/// Opt-in foldable posture & layout-region sampling selection (LLP 1245.000 S1, P9).
pub fn fold_env(plan: &Plan) -> bool {
    if !plan.route_splits.is_empty() || keyboard_geometry(plan) || viewport_preferences(plan) {
        return true;
    }
    if reads_viewport(
        plan,
        &[
            "devicePosture",
            "horizontalViewportSegments",
            "verticalViewportSegments",
            "segments",
            "keyboardHeight",
        ],
    ) {
        return true;
    }
    style_reads(plan, |_, _, text| {
        text.contains("viewport-segment-")
            || text.contains("env(-exact-")
            || reads_layout_region(text)
    })
}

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
