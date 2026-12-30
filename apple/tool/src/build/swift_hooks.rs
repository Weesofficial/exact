use super::SwiftFiles;
use crate::selection;
use exact_schema::PropId;
use std::fmt::Write;

// A hook has one signature for both implementations. Omit the body when
// the selected host supplies it. Omit the fallback for a no-op.
macro_rules! methods {
    ($out:expr; $($rows:tt)*) => { methods!($out, ""; $($rows)*); };
    ($out:expr, $attr:literal; $($enabled:expr, $signature:literal $(=> $body:expr)? $(, $fallback:literal)?;)+) => {
        $(
            if $enabled {
                $($out.method($attr, $signature, $body);)?
            } else {
                $out.method("@inline(__always) ", $signature, concat!($($fallback)?));
            }
        )+
    };
}

/// Append each selected group to Links.swift in declaration order.
/// A group can supply a stub for builds that omit it.
#[macro_export]
macro_rules! swift_sources {
    ($out:expr; $($enabled:expr => [$($source:expr),+] $(else $stub:expr)?);+ $(;)?) => {
        $(
            if $enabled {
                $($out.push_str($source);)+
            } $(else {
                $out.push_str($stub);
            })?
        )+
    };
}

trait SwiftSource {
    fn when(&mut self, selected: bool, source: &str);
    fn suite_hook(&mut self, signature: &str, lines: impl Iterator<Item = &'static str>);
    fn method(&mut self, attribute: &str, signature: &str, body: &str);
}

impl SwiftSource for String {
    fn when(&mut self, selected: bool, source: &str) {
        self.push_str(swift(selected, source, ""));
    }

    fn method(&mut self, attribute: &str, signature: &str, body: &str) {
        let pad = swift(body.is_empty() || body.starts_with('\n'), "", " ");
        writeln!(self, "  {attribute}func {signature} {{{pad}{body}{pad}}}").unwrap();
    }

    fn suite_hook(&mut self, signature: &str, lines: impl Iterator<Item = &'static str>) {
        let mut body: String = lines.flat_map(|line| ["\n    ", line]).collect();
        let empty = body.is_empty();
        body.when(!empty, "\n  ");
        self.method(swift(empty, "@inline(__always) ", ""), signature, &body);
    }
}

pub(super) fn swift<'a>(selected: bool, enabled: &'a str, disabled: &'a str) -> &'a str {
    if selected {
        enabled
    } else {
        disabled
    }
}

#[path = "background.rs"]
pub(super) mod background;
#[path = "control_hooks.rs"]
mod control_hooks;
pub use control_hooks::{
    emit_slider_limits, length_override, standalone_search_hooks, text_input_hints,
    HEADER_SELECTION,
};
pub(super) use control_hooks::{link_markdown, markdown_source, NO_SELECTION};
#[path = "field_hooks.rs"]
mod field_hooks;
pub(super) use field_hooks::FieldScope;
#[path = "hook_selection.rs"]
mod hook_selection;
#[path = "host_hooks.rs"]
mod host_hooks;
#[path = "row_raster.rs"]
mod row_raster;
pub use row_raster::{emit_row_raster_list_links, WORKER_ENGINE_C_HEADER};
#[path = "page_ground.rs"]
mod page_ground;
#[path = "window_hooks.rs"]
pub(super) mod window_hooks;
pub(super) use window_hooks::owner_policy;

pub const TEXT_INPUT_ALIGNMENT: &str = "  func textInputAlignmentFor(_ id: UInt32) -> NSTextAlignment? { textStyle(id).map { $0.alignment == 0 ? .natural : textAlignment($0.alignment - 1) } ?? .natural }\n";
pub const TEXT_INPUT_DIRECTION: &str = r"  func applyTextInputDirection(_ id: UInt32, _ input: TextInputView) {
    switch writingDirection(id) {
    case .rightToLeft: input.semanticContentAttribute = .forceRightToLeft
    case .leftToRight: input.semanticContentAttribute = .forceLeftToRight
    default: input.semanticContentAttribute = .unspecified
    }
  }
";
#[doc(hidden)]
pub const TRANSFORM_FRAME_VIEW_HOOK: &str = "  @inline(__always) func frameView(_ v: UIView, _ f: CGRect) { if CATransform3DIsIdentity(v.layer.transform) { if v.frame != f { v.frame = f } } else { (v.bounds.size, v.center) = (f.size, CGPoint(x: f.midX, y: f.midY)) } }\n";

/// Delivery hooks for an app with `delivery.json`. They outrank the session view's private
/// generic fallbacks so the host can recover a refused launch (LLP 1172.014 E4).
const DELIVERY_HOOKS: &str = "\
func prepareScreenDeliveryPlan(_ screen: ScreenController) -> Data? {
  if DeliveryHost.attached(to: screen) == nil { DeliveryHost.attach(DeliveryHost.launchBundled(), to: screen) }
  return DeliveryHost.loadPlan(attachedTo: screen)
}
func prepareDeliveryHost(_ view: SessionView) {
  if DeliveryHost.attached(to: view) != nil { return }
  if let screen = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow?.rootViewController as? ScreenController }).first(where: { DeliveryHost.attached(to: $0) != nil }) {
    DeliveryHost.transfer(from: screen, to: view)
    return
  }
  DeliveryHost.attach(DeliveryHost.launchBundled(), to: view)
}
func loadDeliveryPlan(_ view: SessionView) -> Data? {
  DeliveryHost.loadPlan(attachedTo: view)
}
func closeDeliveryHost(_ view: SessionView) { DeliveryHost.detach(from: view) }
";

/// The numbers in a plan point into these files, so the release that brings the plan brings them.
const PLAN_FILE_HOOKS: &str = "\
func deliveryPlanFiles(_: DeliveryHost) -> [String] { [\"vectors.bin\"] }
func deliveredVectors(_ view: SessionView) -> Data? { DeliveryHost.planFile(\"vectors.bin\", attachedTo: view) }
";

/// Delivery hooks for an origin product with `delivery.json`: the start reads the active
/// release's envelope, and the mounted view takes the host for first pixel and the update check.
const ORIGIN_DELIVERY_HOOKS: &str = "\
func originDeliveryPlan(_ startup: OriginStartup) -> String? { DeliveryHost.originPlanPath(attachedTo: startup) }
func transferOriginDelivery(_ startup: OriginStartup, to view: SessionView) { DeliveryHost.transfer(from: startup, to: view) }
func closeOriginDelivery(_ startup: OriginStartup) { DeliveryHost.detach(from: startup) }
";

/// The delivery hooks of an account product's scene (`account_origin.rs`).
pub(super) fn account_delivery_hooks() -> &'static str {
    super::account_origin::DELIVERY_HOOKS
}

/// Emit image-loader Swift hooks into `source` for test fixtures compiled without a session.
pub fn emit_image_loader_hooks(source: &mut String) {
    SwiftHooks {
        image_data: true,
        image_cache_only: true,
        ..Default::default()
    }
    .emit_image_loader(source);
}

impl SwiftHooks {
    fn emit_image_loader(&self, out: &mut String) {
        out.push_str(&super::images::image_readers(
            self.image_data,
            self.image_cache_only,
            self.source_pictures,
        ));
        out.push_str("extension SceneImageView {\n");
        methods! { out, "@inline(__always) ";
            self.image_acceptance, "notifyImageMountRemoved(cancelled: Bool)" =>
                "(mountProbe as? ImageMountProbe)?.removed(self, cancelled: cancelled)";
            self.image_acceptance, "notifyImageMountRequested(from: CGSize, to: CGSize, replacing: Bool)" =>
                "(mountProbe as? ImageMountProbe)?.requested(self, from: from, to: to, replacing: replacing)";
            self.colour_scopes, "clearImageScopeTint()";
        }
        super::seed_patches::emit_release_image_stub(
            out,
            !self.development && self.image_accessibility_acceptance,
        );
        out.push_str("}\n");
    }
}

/// C header declarations for the opt-in Tier-2 CoreText glyph renderer (`exact-apple-session --features tier2-text`).
pub const TIER2_TEXT_C_HEADER: &str = "\
const void *exact_session_font_ref(void *, uint32_t, uint32_t);\n\
uint64_t exact_session_tier2_invalidate_env(void *);\n";

/// C header declarations for the opt-in Tier-2 Stress Lab & benchmark (`exact-apple-session --features tier2-stress-lab`).
pub const TIER2_STRESS_LAB_C_HEADER: &str = "\
const uint8_t *exact_session_tier2_benchmark(void *, size_t *);\n\
size_t exact_tier2_benchmark_into(uint32_t, uint8_t *, size_t);\n\
const uint8_t *exact_session_stress_prepare(void *, uint32_t, size_t *);\n\
const uint8_t *exact_session_stress_reflow(void *, float, float, float, uint32_t, size_t *);\n";

#[path = "gesture_hooks.rs"]
mod gesture_hooks;
pub(super) use exact_apple_stamp::gesture::needs_gesture_bridge;
pub use gesture_hooks::GESTURE_BRIDGE_C_HEADER;
pub(crate) use gesture_hooks::{bridge_events, is_gesture_commit};
pub(super) use gesture_hooks::{needs_gesture_cues, plan_uses_gesture_commits};

/// Selects the prebuilt Rust scene catalogue directory name for an Apple build.
pub fn scene_catalogue(
    vectors: bool,
    scene_admission: bool,
    native_hints: bool,
    typography: bool,
    images: bool,
) -> String {
    let base = if vectors { "rust-vectors" } else { "rust" };
    let style = super::selected([
        (scene_admission, "-admission"),
        (native_hints, "-native"),
        (typography, "-typography"),
    ])
    .next()
    .unwrap_or_default();
    let images = if vectors && images { "-images" } else { "" };
    format!("{base}{style}{images}")
}

/// The delivery hooks of an app with `delivery.json` (LLP 1172.014): the session view's, and
/// for an origin product (`defersAppSession`) also its start's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum DeliveryHooks {
    #[default]
    None,
    View,
    Origin,
    /// An account product's start, whose scene is the account origin's.
    Account {
        script: bool,
    },
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LayoutPan {
    axis: bool,
    selection: bool,
}

pub(super) fn multiple_ports(plan: &exact_plan::Plan) -> bool {
    use exact_schema::NodeType;
    selection::textarea(plan)
        || plan
            .nodes
            .iter()
            .filter(|n| {
                matches!(
                    NodeType::from_wire(n.node_type),
                    Some(NodeType::List | NodeType::ScrollView)
                )
            })
            .nth(1)
            .is_some()
}

// The alternatives of a region share one position in the parent. A loop can
// fill its position more than once, even with a single scroll declaration.
pub(super) fn sibling_scrolls(plan: &exact_plan::Plan) -> bool {
    use exact_core_plan::{ComponentCache, Mounts};
    use exact_plan::RegionKind;
    use exact_schema::NodeType;
    use std::collections::BTreeMap;

    let scroll = |id| {
        matches!(
            NodeType::from_wire(plan.node(id).node_type),
            Some(NodeType::ScrollView | NodeType::List)
        )
    };
    let mut cache = ComponentCache::default();
    let mounts: Mounts = Mounts::new(plan, &mut cache);
    let mut first = BTreeMap::new();
    let mut positions = Vec::new();
    let mut mark = |node: &exact_plan::NodesRow| {
        if let (None, Some(arm)) = (node.parent, node.arm) {
            positions.push((arm, node.order));
        }
    };
    for (i, node) in plan.nodes.iter().enumerate() {
        if !scroll(exact_plan::NodesId(i as u32)) {
            continue;
        }
        mark(&node);
        let mut found = false;
        mounts.ancestors_until(node.parent, node.arm, None, |parent, order, direct| {
            if scroll(parent) {
                return true;
            }
            // A direct child has no intervening region to set its order.
            let position = if direct && node.parent.is_some() {
                node.order
            } else {
                order
            };
            if let Some(seen) = first.insert(parent, position) {
                found |= seen != position;
                return true;
            }
            // Layout-only views can disappear during placement.
            let wrapper = plan.node(parent);
            if NodeType::from_wire(wrapper.node_type) != Some(NodeType::View)
                || selection::has_prop(plan, &wrapper, PropId::NavigationKey)
            {
                return true;
            }
            mark(&wrapper);
            false
        });
        if found {
            return true;
        }
    }
    if positions.is_empty() {
        return false;
    }
    // Two calls in one branch share its outer position. Keep their order
    // within the branch and count alternatives at the same position once.
    let mut calls = BTreeMap::<_, Vec<_>>::new();
    for site in &plan.component_uses {
        if let (None, Some(arm)) = (site.parent, site.arm) {
            calls
                .entry(plan.component_def(site.def).arm)
                .or_default()
                .push((arm, site.order));
        }
    }
    let mut occupied = BTreeMap::new();
    while let Some((arm, order)) = positions.pop() {
        let region = plan.region(plan.arm(arm).region);
        let previous = occupied.insert(arm, order);
        if previous == Some(order) {
            continue;
        }
        if region.kind == RegionKind::Each || previous.is_some() {
            let parents = mounts.ancestors_until(None, Some(arm), None, |_, _, _| true);
            if parents.into_iter().any(|id| !scroll(id)) {
                return true;
            }
        } else if region.parent.is_none() {
            if let Some(outer) = region.arm {
                positions.push((outer, region.order));
            } else if let Some(uses) = calls.remove(&arm) {
                positions.extend(uses);
            }
        }
    }
    false
}

pub(super) fn layout_pan(plan: &exact_plan::Plan) -> Option<LayoutPan> {
    use exact_core_plan::presentation::{hears_pan, resolve};
    use exact_core_plan::{handles, mount_parents, node_bindings, selection_binding};
    // A region, component or slot can add children beyond the static node tree.
    let mut candidates = mount_parents(plan).chain(plan.nodes.iter().filter_map(|n| {
        node_bindings(plan, &n).find(|b| selection_binding(plan, b))?;
        n.parent
    }));
    let under_pan = |id| {
        std::iter::successors(Some(id), |&i| plan.node(i).parent)
            .any(|i| handles(plan, &plan.node(i), exact_plan::EventKind::Pan))
    };
    hears_pan(plan).then(|| LayoutPan {
        // The pan handler (bit 2) and explicit axis (bit 1) must share a row.
        axis: resolve(plan).iter().any(|(_, row)| row.touch & 0x306 == 6),
        selection: exact_core_plan::uses_text_selection(plan) && candidates.any(under_pan),
    })
}

/// Whether a pressable box can be disabled. `NativeAppearance.swift` fades it.
pub(super) fn fades_disabled(plan: &exact_plan::Plan) -> bool {
    plan.nodes.iter().any(|n| {
        n.node_type == exact_schema::NodeType::Pressable as u8
            && selection::has_prop(plan, &n, PropId::Disabled)
    })
}

/// The engine gives the next far rows of a new page to a take that finds nothing else. One
/// take a frame lets a transition start, and run, between them. While rows wait, at most one
/// take in a row finds nothing. An acknowledgement can take a part between display ticks,
/// so only two empty takes at the same revision mean the page is complete.
const LATER_ROWS_HOOK: &str = r#"@MainActor final class LaterRows: NSObject {
  private weak var view: SessionView?
  private var emptyAt: UInt64?
  init(_ view: SessionView) { self.view = view }
  @objc func frame(_ link: CADisplayLink) {
    guard let view, let revision = view.snapshot?.header.revision else { return link.invalidate() }
    guard view.acknowledgement == nil else { return }
    view.take()
    guard view.snapshot?.header.revision == revision else { return }
    if emptyAt == revision { link.invalidate() }
    emptyAt = revision
  }
}
@MainActor func takeLaterRowsHook(_ view: SessionView, _ revision: Revision) {
  guard !revision.entries.isEmpty else { return }
  CADisplayLink(target: LaterRows(view), selector: #selector(LaterRows.frame))
    .add(to: .main, forMode: .common)
}
"#;

#[derive(Debug)]
/// Optional Swift host hooks emitted into generated `Links.swift`.
///
/// Unselected features and acceptance suites compile to `@inline(__always)` empty
/// methods so `-Osize -whole-module-optimization` removes their call sites without
/// scattering `#if` guards through `apple/swift/`.
#[derive(Default)]
pub(super) struct SwiftHooks {
    pub appearance: bool,
    pub group_opacity: bool,
    pub heading: bool,
    pub text_styles: bool,
    pub typography: bool,
    pub middle_ellipsis: bool,
    pub line_room: bool,
    pub inline_controls: bool,
    pub text_controls: bool,
    pub button: bool,
    pub destructive_button: bool,
    pub radio_segments: bool,
    pub field: bool,
    pub header_search: bool,
    pub search_field: bool,
    pub padded_fields: bool,
    pub field_length: bool,
    pub spaced_fields: bool,
    pub field_input: bool,
    pub field_keys: bool,
    pub key_releases: bool,
    /// A canvas opens the software keyboard.
    pub canvas_keyboard: bool,
    pub shortcuts: bool,
    pub find_button: bool,
    pub undo_button: bool,
    pub pad_buttons: bool,
    pub press_detail: bool,
    pub press_activation: bool,
    pub custom_controls: bool,
    pub control_focus: bool,
    pub grid_keys: bool,
    pub key_target: bool,
    pub press_pointer: bool,
    pub key_caps: bool,
    pub press_caps: bool,
    pub apple_backdrop: bool,
    pub popover_side: bool,
    pub popover_anchor: bool,
    pub popover_rect: bool,
    pub popover_range: bool,
    pub box_transforms: bool,
    pub list_transitions: bool,
    pub background_layers: bool,
    pub pane_choice: bool,
    pub menu_commands: bool,
    /// The page lists rows in the menu of the app's icon.
    pub icon_rows: bool,
    /// `host.ios.infoPlist` gives that menu items of its own.
    pub icon_items: bool,
    pub local_collection: bool,
    pub button_hints: bool,
    pub pointer_titles: bool,
    pub access_options: bool,
    pub list_rotors: bool,
    pub window_rotors: bool,
    pub accessibility_actions: bool,
    pub page_turn: bool,
    pub access_focus: bool,
    /// The plan reads the other element of a focus move.
    pub focus_pairs: bool,
    pub access_disabled: bool,
    pub textarea: bool,
    pub field_selection: bool,
    pub paragraph_selection: bool,
    pub smart_typing: bool,
    pub writing_suggestions: bool,
    /// Buttons join the menu of selected text.
    pub selection_actions: bool,
    pub keyboard_actions: bool,
    pub field_decorations: bool,
    /// A field with a `paste` handler. `paste_html` also reads the HTML of the paste.
    pub paste: bool,
    pub paste_html: bool,
    pub field_atoms: bool,
    pub field_presses: bool,
    pub decoration_checks: bool,
    pub atom_checks: bool,
    pub field_atom_checks: bool,
    pub atom_press_checks: bool,
    pub run_checks: bool,
    pub tip_checks: bool,
    pub fit_checks: bool,
    pub leaving_checks: bool,
    pub language_checks: bool,
    pub selected_run_checks: bool,
    pub measured_checks: bool,
    pub find_checks: bool,
    pub format_checks: bool,
    /// A label can own the selection of its paragraph.
    pub selected_labels: bool,
    pub vertical_input: bool,
    pub growing_textarea: bool,
    pub markdown: bool,
    pub native_hints: bool,
    pub vectors: bool,
    /// The system colours that the drawings name, as their records number them.
    pub vector_colours: std::collections::BTreeSet<u8>,
    pub vector_motion: bool,
    pub vector_loops: bool,
    /// The system colours that the backgrounds of boxes name.
    pub background_colours: std::collections::BTreeSet<u8>,
    pub hrefs: bool,
    pub spring_links: bool,
    /// A route names the element that its page grows out of.
    pub route_zoom: bool,
    /// An element flies between a page and the page beneath it.
    pub shared_elements: bool,
    pub route_motion: bool,
    pub drag_links: bool,
    pub link_moves: bool,
    pub drag_results: bool,
    pub drag_files: bool,
    pub local_drops: bool,
    pub file_drops: bool,
    pub images: bool,
    pub image_companion: bool,
    pub image_events: super::images::ImageEvents,
    pub later_rows: bool,
    pub image_data: bool,
    pub source_pictures: bool,
    pub image_cache_only: bool,
    pub image_fade: bool,
    pub image_edges: bool,
    pub symbol_paint: bool,
    pub symbol_replace: bool,
    pub symbol_scale: bool,
    pub symbol_value: bool,
    pub reader: Option<super::reader::Reader>,
    pub reader_edges: bool,
    pub video: bool,
    pub playback: crate::admit::Playback,
    pub native_views: bool,
    pub native_controllers: bool,
    pub widget_back: bool,
    pub hatches: bool,
    pub app_modules: bool,
    pub background_calls: bool,
    pub menu_interactions: bool,
    pub button_menus: bool,
    pub select_control: bool,
    pub sized_select: bool,
    pub live_options: bool,
    pub option_groups: bool,
    pub option_lines: bool,
    pub slider: bool,
    pub stepper: bool,
    pub color_well: bool,
    pub slider_text: bool,
    pub slider_neutral: bool,
    pub select_push: bool,
    pub slider_thumbless: bool,
    pub select_wheel: bool,
    pub slider_limits: bool,
    pub keyboard_context: bool,
    pub slider_marks: bool,
    pub suggestions: bool,
    pub date_suggestions: bool,
    pub switch_control: bool,
    pub checkbox: bool,
    pub control_label: bool,
    pub file_picker: bool,
    pub file_folders: bool,
    pub file_photos: bool,
    pub picked_files: bool,
    pub file_cancel: bool,
    pub file_error: bool,
    pub date_picker: selection::DatePickers,
    pub material: bool,
    pub progressive_blur: bool,
    pub box_shadow: bool,
    pub alpha_shadow: bool,
    pub keyframe_shadows: bool,
    pub transform: bool,
    pub uses_transform: bool,
    pub scroll_edge: bool,
    pub scroll_zoom: bool,
    pub refresh: bool,
    pub motion: bool,
    pub shared_press: bool,
    pub scroll_timelines: bool,
    pub view_timelines: bool,
    pub drag_timelines: bool,
    pub native_tab_bar: bool,
    pub tab_placement: bool,
    pub tab_customization: bool,
    pub sidebar_content: bool,
    pub compact_tabs: bool,
    pub remote_tab_icons: bool,
    pub custom_fonts: bool,
    pub font_lines: bool,
    pub numerals: bool,
    pub face_options: bool,
    pub inset_clip: bool,
    /// A subtree stops the reader's text size from growing.
    pub text_size_limit: bool,
    pub text_line_ink: bool,
    pub symbol_variants: bool,
    pub app_fonts: Vec<String>,
    pub app_accent: Option<[u32; 2]>,
    pub accent_follows_dial: bool,
    pub window_tint: bool,
    pub hover: bool,
    pub hover_pointer: bool,
    pub pointer_events: bool,
    pub pointer_samples: bool,
    pub context_events: bool,
    pub visual_effects: bool,
    pub snap: bool,
    pub scrolls_left: bool,
    pub document_head: bool,
    pub test_identifiers: bool,
    pub scene_content: bool,
    pub scroll_only_automation_seed: bool,
    pub accessibility: bool,
    pub colour_scopes: bool,
    pub row_recycle: bool,
    pub moving_mounts: bool,
    pub ordered_materials: bool,
    pub recycled_glass_groups: bool,
    pub row_raster: bool,
    pub geometry_only: bool,
    pub worker_engine: bool,
    pub scroll: bool,
    pub scroll_touch: bool,
    pub pinned_headers: bool,
    pub grouped_rows: bool,
    pub sidebar_counts: bool,
    pub delete_rows: bool,
    pub swipe_actions: bool,
    pub list_menus: bool,
    pub chrome_badges: bool,
    pub chrome_readouts: bool,
    pub chrome_prominence: bool,
    pub header_default: bool,
    pub bar_groups: bool,
    pub bar_placement: bool,
    pub bar_priority: bool,
    pub bar_axis: bool,
    pub back_display: bool,
    pub viewport: bool,
    pub fold_env: bool,
    pub keyboard_geometry: bool,
    pub owner: window_hooks::OwnerPolicy,
    pub clock: bool,
    pub alerts: bool,
    pub alert_default: bool,
    pub captured_shown: bool,
    pub captured_clock: bool,
    pub frame_timers: bool,
    pub canvas: bool,
    pub worlds: bool,
    pub world_selector: String,
    pub contact_surfaces: Vec<(String, u8)>,
    pub surfaces: bool,
    pub surface_colours: bool,
    pub surface_editor: bool,
    pub shaders: bool,
    pub canvas_capture: bool,
    pub surface_events: bool,
    pub sdui: bool,
    pub canvas_field_events: bool,
    pub resident: bool,
    pub development: bool,
    pub observation: bool,
    pub simulator_nav_walk: bool,
    pub notes_acceptance: bool,
    pub tabs_acceptance: bool,
    pub navigation_acceptance: bool,
    pub review_checks: bool,
    pub gesture_timing: bool,
    pub appearance_acceptance: bool,
    pub alerts_acceptance: bool,
    pub fields_acceptance: bool,
    pub image_acceptance: bool,
    pub list_acceptance: bool,
    pub image_accessibility_acceptance: bool,
    pub accessibility_acceptance: bool,
    pub vector_acceptance: bool,
    pub scene_admission_acceptance: bool,
    pub canvas_acceptance: bool,
    pub captured_input_acceptance: bool,
    pub nested_paging_fixture: bool,
    pub dialog_access_fixture: bool,
    pub nav_pop_acceptance: bool,
    pub native_callback_acceptance: bool,
    pub ibex_carrier: bool,
    pub app_code: bool,
    pub app_code_loaded: bool,
    pub secret_unlocks: bool,
    pub rust_queries: bool,
    pub app_http: bool,
    pub app_upload: bool,
    pub app_download: bool,
    pub app_socket: bool,
    pub delivery: DeliveryHooks,
    /// The sign-in hooks of an app whose manifest signs in, for its callback (`auth.rs`).
    pub auth: Option<String>,
    /// Declared `BGTaskScheduler` tasks registered before any scene opens (`background.rs`).
    pub background_tasks: Vec<exact_apple_stamp::plist::BackgroundTaskSpec>,
    /// Each activity with buttons, and the app source that a press runs.
    pub activity_presses: Vec<(String, String)>,
    pub gestures: bool,
    pub gesture_commits: bool,
    pub tap_positions: bool,
    pub percent_knees: bool,
    pub changes_swipes: bool,
    pub gesture_cues: bool,
    pub layout_pan: Option<LayoutPan>,
    pub window_host: bool,
    pub state_only_scene: bool,
    pub handoff: bool,
    pub restoration_lookup: bool,
    pub back_history: bool,
    pub account_view: bool,
    pub account_windows: bool,
    pub in_app_abi: bool,
    pub in_app_styled: bool,
    pub route_split: bool,
    pub modal_sheets: bool,
    /// A page of a stack can continue its fill behind the bar and the safe areas.
    pub page_grounds: bool,
    pub route_splits: Vec<(u32, u32, u32, u32)>,
    pub route_sheet_sizes: Vec<(exact_plan::RoutesId, bool, Option<f64>)>,
    pub route_detents: Vec<(u32, Vec<String>)>,
    pub page_detents: Vec<(u32, Vec<String>)>,
    pub report_stop: bool,
    pub selected_stop: bool,
    pub route_grabber: bool,
    /// A page chooses among the stops of its sheet route.
    pub sheet_stops: bool,
    pub sheet_placements: Vec<(u32, String)>,
    pub sheet_options: Vec<(exact_plan::RouteSheetOptionsRow, Option<String>)>,
    pub window_split_acceptance: bool,
    pub tier2_text: bool,
    pub tier2_stress_lab: bool,
    /// Whether the uniform renderer draws the pages (LLP 1172.023.007).
    pub uniform: bool,
}

// A resident session keeps its turn records inside the constructor.
fn session_links(resident: bool) -> (&'static str, &'static str) {
    let links = swift(resident, "appLinks()", "appLinks(openAtCreation)");
    let keep = swift(resident, "", "if let made { keepTurnRecords(made) }; ");
    (links, keep)
}

pub(super) fn in_app_constructor(styled: bool) -> &'static str {
    swift(styled, "create_styled_in_app", "create_in_app")
}

pub(super) fn measurement(styled: bool) -> (&'static str, &'static str) {
    if styled {
        ("ExactStyledMeasure", "measureStyledText")
    } else {
        ("ExactMeasure", "measureText")
    }
}

pub(super) fn create_app_session(create: &str, measure: &str, resident: bool) -> String {
    let (links, keep) = session_links(resident);
    format!(
        "func createAppSession(_ b: UnsafePointer<UInt8>?, _ n: Int, _ id: UInt64, _ w: Float, _ h: Float, _ font: Float, _ openAtCreation: Bool = true) -> UnsafeMutableRawPointer? {{ let made = {create}(b,n,id,w,h,font,{measure},{links}); {keep}return made }}\n"
    )
}

/// The session open of an app without launch transport, through the engine's entry. The
/// reference app links no engine and omits it.
pub(super) const OPEN_APP_SESSION: &str = r#"@inline(__always) func openAppSession(_ view: SessionView, _ session: UnsafeMutableRawPointer, _ location: String, launching: Bool) -> Bool {
  let bytes = Array(location.utf8)
  return bytes.withUnsafeBufferPointer { exact_session_open(session, $0.baseAddress, $0.count) }
}
"#;

pub(super) fn launch_hooks(
    marks: bool,
    audit: bool,
    transport: bool,
    origin_observation: bool,
    observed_unmarked: bool,
) -> String {
    let mut out = String::with_capacity(1024);
    out.push_str("import UIKit\n");
    if !marks {
        let (screen, delegate) = if transport {
            ("TransportScreen", "TransportAppDelegate")
        } else {
            ("UIViewController", "UIResponder")
        };
        let _ = writeln!(out, "typealias LaunchScreen = {screen}");
        let _ = writeln!(out, "typealias LaunchAppDelegate = {delegate}");
        out += "@inline(__always) func observeLaunchForeground(_ screen: ScreenController) {}\n";
        out += swift(origin_observation, "@MainActor @inline(__always) func observeLaunchCommit(_ view: SessionView, _ revision: UInt64) { originEditApplied(view, revision) }\n", "@inline(__always) func observeLaunchCommit(_ view: SessionView, _ revision: UInt64) {}\n");
    } else if !audit {
        out += "@inline(__always) func readLaunchAudit(_ view: SessionView) {}\n";
    }
    if !transport {
        out += r#"@inline(__always) func prepareAppTransport(_ screen: ScreenController, restartingAt: String? = nil) {}
@inline(__always) func installAppTransport(_ screen: ScreenController, _ view: SessionView) {}
@inline(__always) func pumpAppTransport(_ view: SessionView) {}
"#;
        out += OPEN_APP_SESSION;
    }
    // An observed link without `LaunchMark.swift` calls nothing in its place.
    if observed_unmarked {
        out += "extension ScreenController { @inline(__always) func armLaunchMark() {} }\n";
        out += "extension FrameObserver { @inline(__always) func reportLaunchMark() {} }\n";
    }
    out
}

impl SwiftHooks {
    /// The hooks of a host that has no plan of its own. A resident host opens every app, so it
    /// keeps each feature that an app can turn on.
    pub(super) fn without_a_plan(typography: bool, native_hints: bool, resident: bool) -> Self {
        Self {
            typography,
            native_hints,
            document_head: resident,
            colour_scopes: resident,
            alerts: resident,
            visual_effects: resident,
            snap: resident,
            scrolls_left: resident,
            hrefs: resident,
            viewport: resident,
            ..Self::default()
        }
    }

    fn acceptance_suites(&self) -> impl Iterator<Item = &'static str> {
        macro_rules! suites {
            ($($flag:ident, $name:literal, $class:literal;)+) => {
                super::selected([$( (self.$flag, concat!(
                    "if acceptanceSuite(", $class, ".self) == nil && CommandLine.arguments.contains(\"--",
                    $name, "-suite\") { acceptanceSuites.append(", $class, "(self)) }"
                )) ),+])
            };
        }
        suites! {
            tabs_acceptance, "tabs", "TabChecks";
            navigation_acceptance, "navigation", "NavigationChecks";
            review_checks, "review", "ReviewChecks";
            gesture_timing, "gesture-timing", "GestureTimingChecks";
            appearance_acceptance, "appearance", "AppearanceChecks";
            alerts_acceptance, "alerts", "AlertChecks";
            decoration_checks, "decorations", "DecorationChecks";
            atom_checks, "atoms", "AtomChecks";
            field_atom_checks, "field-atoms", "FieldAtomChecks";
            atom_press_checks, "press-atoms", "AtomPressChecks";
            run_checks, "runs", "RunChecks";
            tip_checks, "pointer-tips", "TipChecks";
            fit_checks, "fitting", "FitChecks";
            leaving_checks, "leaving", "LeavingChecks";
            language_checks, "languages", "LanguageChecks";
            selected_run_checks, "selected-runs", "SelectedRunChecks";
            measured_checks, "measured", "MeasuredChecks";
            find_checks, "find", "FindChecks";
            format_checks, "formats", "FormatProbe";
            fields_acceptance, "fields", "FieldChecks";
            image_acceptance, "image", "ImageProductChecks";
            list_acceptance, "list", "ListChecks";
            image_accessibility_acceptance, "image-accessibility", "MixedChecks";
            accessibility_acceptance, "accessibility", "AccessibilityChecks";
            window_split_acceptance, "window-split", "WindowSplitChecks";
        }
    }

    pub(super) fn has_acceptance(&self) -> bool {
        self.acceptance_suites().next().is_some()
            || self.vector_acceptance
            || self.scene_admission_acceptance
            || self.canvas_acceptance
            || self.captured_input_acceptance
            || self.nested_paging_fixture
            || self.dialog_access_fixture
            || self.nav_pop_acceptance
            || self.native_callback_acceptance
    }

    pub(super) fn emit(&self, out: &mut String) {
        out.reserve(8192);
        self.emit_scroll_links(out);
        if self.scroll
            && !self.canvas
            && (self.owner.sibling_scrolls || self.owner.status_bar_ports || self.owner.reloadable)
        {
            out.push_str(include_str!("../../../scroll/StatusBar.swift"));
        }
        let universal = self.universal_readers();
        let mut scroll = swift(self.scroll_touch, "SceneTapScroll", "UIScrollView");
        if self.scroll && !self.canvas && (self.owner.sibling_scrolls || self.owner.reloadable) {
            let _ = writeln!(out, "typealias ChainScrollBase = {scroll}");
            out.push_str(include_str!("../../../scroll/ChainScroll.swift"));
            scroll = "ChainScroll";
        }
        if self.scroll_zoom {
            let _ = writeln!(out, "typealias ZoomScrollBase = {scroll}");
            scroll = "ZoomScroll";
            if self.native_hints {
                *out += super::scroll_zoom::DOUBLE_TAP;
            }
            if self.images {
                *out += "@MainActor func zoomSource(_ view: UIView) -> String? { (view as? SceneImageView)?.symbolSource }\n";
            }
        }
        if self.scroll && self.viewport {
            let _ = writeln!(out, "typealias ViewportScrollBase = {scroll}");
            scroll = "ViewportScroll";
        }
        let geometry = self.scroll && !self.canvas && self.owner.scroll_geometry;
        if geometry {
            let _ = writeln!(out, "typealias GeometryScrollBase = {scroll}");
            out.push_str(include_str!("../../../swift/ScrollGeometry.swift"));
            out.when(
                self.owner.scroll_phase,
                include_str!("../../../scroll/ScrollPhase.swift"),
            );
            scroll = "GeometryScroll";
        }
        if self.snap {
            let _ = writeln!(out, "typealias SnapScrollBase = {scroll}");
            scroll = "SnapScroll";
        }
        let row_reveal = self.owner.smooth_row || self.owner.reloadable;
        let end_reveal =
            self.scroll && self.owner.element_scroll && (self.owner.smooth_end || row_reveal);
        let resize = self.scroll
            && self.owner.element_scroll
            && (self.owner.resize_end || self.owner.reloadable);
        if !end_reveal && (resize || (geometry && self.owner.scroll_phase)) {
            *out += "private func endRevealActive(_: UIScrollView) -> Bool { false }\n";
        }
        if resize {
            let _ = writeln!(out, "typealias ResizeScrollBase = {scroll}");
            out.push_str(include_str!("../../../reveal/ResizeScroll.swift"));
            scroll = "ResizeScroll";
        }
        if end_reveal {
            let _ = writeln!(out, "typealias EndRevealScrollBase = {scroll}");
            out.push_str(include_str!("../../../reveal/EndReveal.swift"));
            out.when(row_reveal, include_str!("../../../reveal/RowReveal.swift"));
            scroll = swift(row_reveal, "RowRevealScroll", "EndRevealScroll");
        }
        if !self.row_recycle {
            if self.scroll && self.owner.element_scroll {
                out.push_str(include_str!("../../../swift/ScrollInterruption.swift"));
            } else if self.snap {
                *out += "extension SessionView: UIScrollViewDelegate {\n";
                out.method(
                    "",
                    "scrollViewWillBeginDragging(_ scroll: UIScrollView)",
                    "beginSnapDrag(self, scroll)",
                );
                *out += "}\n";
            } else if self.scroll_timelines || self.scroll_zoom {
                *out += "extension SessionView: UIScrollViewDelegate {}\n";
            }
        }
        if self.owner.scroll_drag_end {
            let _ = writeln!(out, "typealias DragScrollBase = {scroll}");
            out.push_str(include_str!("../../../scroll/DragScroll.swift"));
            scroll = "DragScroll";
        }
        let _ = writeln!(out, "typealias ReportingScrollBase = {scroll}");
        if self.row_recycle
            && (self.owner.scroll_completion || self.owner.scroll_phase || universal)
        {
            scroll = "CompletionScroll";
        } else if self.row_recycle && (self.owner.scroll_changes || self.owner.list_strip) {
            scroll = "ReportingScroll";
        }
        out.when(self.owner.list_strip, "@MainActor func listAcross(_ scroll: UIScrollView) -> Bool { (scroll as? ReportingScroll)?.reportAxis == 1 }\n");
        let label = swift(self.button || self.field, "ControlLabel", "UILabel");
        let _ = writeln!(
            out,
            "typealias PlatformControl = {}\ntypealias PlatformScroll = {}\ntypealias PlatformBox = {}\ntypealias PlatformLabel = {}",
            swift(self.press_activation && !self.appearance, "PressControl", swift(self.appearance, "SceneControl", self.plain_control())),
            swift(self.appearance, "SceneScroll", scroll),
            swift(self.appearance, "SceneBox", "UIView"),
            swift(self.typography, "TypographyLabel", label)
        );
        self.emit_scroll_base(out, scroll);
        self.emit_press_activation(out);
        out.when(
            self.switch_control && !self.appearance,
            include_str!("../../../controls/SwitchHolder.swift"),
        );
        swift_sources! { out;
            self.account_view && (self.back_history || self.playback.picture) => ["let exact_session_traverse = exact_account_view_traverse\n"];
            self.window_host && !self.back_history => [r#"struct HistoryPops {
  subscript(_: ObjectIdentifier) -> HistoryPop? {
    get { nil }
    set {}
  }
  func removeAll() {}
  func removeValue(forKey _: ObjectIdentifier) -> HistoryPop? { nil }
}
struct HistoryPop {
  init?(_: SessionView, _: (UInt32, [ExactSceneEntry]), _: UIViewController,
    _: UIViewControllerTransitionCoordinator?, _: Bool) { return nil }
  func finish(_: SessionView, _: UInt32, _: [ExactSceneEntry], _: UIViewController) {}
  static func isAncestor(_: SessionView, _: [ExactSceneEntry], _: UIViewController) -> Bool { false }
}
"#];
            self.scroll_touch && !self.hrefs => ["typealias LinkFeedbackControl = UIControl\n"];
            !self.scroll_touch && self.hrefs => ["typealias SceneControlBase = LinkFeedbackControl\n"];
            !self.scroll_touch && !self.hrefs => [
                swift(self.custom_controls, "class SceneControlBase: UIControl {}\n", "typealias SceneControlBase = UIControl\n")
            ];
            !self.scroll_touch && self.button => ["typealias SceneButtonBase = UIButton\n"];
            !self.row_recycle => ["typealias RowRecyclePlan = Void\ntypealias RecycledViews = Void\n"];
            !self.text_size_limit => ["@inline(__always) func limitedBody(_: SessionView, _: UInt32, _ body: UIFont) -> UIFont { body }\n\
                 @inline(__always) func withTextSizeLimits<T>(_ nodes: T, _: Revision) -> T { nodes }\n"];
            self.sdui => ["typealias ExactSduiHostRef = ExactSduiSessionBridge\n"]
                else "typealias ExactSduiHostRef = Void\n";
        }
        out.when(
            self.pointer_events && !self.pointer_samples,
            r#"
@MainActor struct PointerSamples {
  @inline(__always) static func location(_ touch: UITouch, in view: UIView?) -> CGPoint {
    touch.location(in: view)
  }
  @inline(__always) static func history(_: UIEvent, _: UITouch) -> [UITouch]? { nil }
  @inline(__always) var full: Bool { false }
  @inline(__always) func append(_: CGPoint, _: UITouch) {}
  @inline(__always) func take() -> String { "" }
}
"#,
        );
        out.when(!self.pointer_events, "@inline(__always) func applyPointer(_: SessionView, _: Snapshot, _: UIView, _: UInt32, _: Bool) {}\n");
        out.when(self.shaders, "@MainActor func isShaderCanvas(_ view: UIView) -> Bool { (view as? SurfaceView)?.isShader == true }\n");
        out.push_str("extension SessionView {\n");
        let field = [
            (self.field, "fieldFace(id);"),
            (
                self.field_decorations && self.field,
                " (views[id] as? UITextField)?.applyDecorations();",
            ),
            (
                self.field_decorations && self.textarea,
                " (views[id] as? DecoratedTextArea)?.applyDecorations();",
            ),
            (
                self.field_atoms,
                " (views[id] as? AtomTextArea)?.applyAtoms();",
            ),
        ]
        .map(|(linked, call)| swift(linked, call, ""))
        .concat();
        let button = match (self.button, self.images) {
            (true, true) => "buttonFace(id, symbolUpdate: buttonSymbolUpdate)",
            (true, false) => "buttonFace(id)",
            _ => "",
        };
        // A control draws with the limit that this sets on its view.
        let limit = swift(self.text_size_limit, "limitTextSize(id); ", "");
        let face = format!("{limit}{field} {button}");
        out.method("@inline(__always) ", "controlFace(_ id: UInt32)", &face);
        if !self.text_styles {
            // NSString compares UTF-16 code units literally and keeps the UTF-8 iterator out of Hello.
            *out += r#"  @inline(__always) func styledFont(_ id: UInt32, _ font: UIFont) -> UIFont { font }
  @inline(__always) func styleText(_ label: UILabel, _ id: UInt32) {}
  @inline(__always) func applyLabel(_ label: UILabel, _ id: UInt32) {
    let f = platformFont(id); if label.font != f { label.font = f }
    let t = snapshot?.text(id) ?? ""
    if (label.text as NSString?)?.isEqual(to: t) != true { label.text = t }
  }
"#;
        }
        methods! { out;
            self.pointer_events, "pointerGates(_ revision: SceneRevision, _ snapshot: Snapshot, _ gates: inout Set<UInt32>)";
            self.appearance, "style(_ id: UInt32)";
            self.appearance, "mountOrder(_ roots: [UInt32]) -> [UInt32]", "snapshot?.subtree(roots) ?? []";
        }
        super::world::emit_view_hooks(out, self);
        let menu_interactions = self.uses_menu_interactions();
        let controls = self.inline_controls;
        if self.tier2_text {
            out.push_str("  func tier2TextViewType(_ id: UInt32) -> UIView.Type? { (snapshot?.row(id, .glyphlines) as ExactSceneGlyphLines?) != nil ? GlyphTextView.self : nil }\n");
            out.push_str("  func isNonInteractiveTextView(_ view: UIView) -> Bool {\n");
            out.when(
                self.pointer_events,
                "    if hasPointer(view) { return false }\n",
            );
            out.when(
                self.selected_labels,
                "    if showsSelection(view) { return false }\n",
            );
            out.when(controls, "    if view is InlineLabel { return false }\n");
            let interactive = swift(menu_interactions, "!hasMenuInteraction(view)", "true");
            writeln!(out, "    if view is UILabel {{ return {interactive} }}").unwrap();
            out.push_str("    guard view is GlyphTextView else { return false }\n");
            out.push_str("    var cur = view.superview\n");
            out.push_str("    while let ancestor = cur {\n");
            out.push_str("      if ancestor is UIControl { return true }\n");
            out.push_str("      if ancestor === self { return false }\n");
            out.push_str("      cur = ancestor.superview\n");
            out.push_str("    }\n");
            out.push_str("    return false\n");
            out.push_str("  }\n");
        } else {
            out.push_str("  @inline(__always) func tier2TextViewType(_ id: UInt32) -> UIView.Type? { nil }\n");
            let attribute = swift(controls, "", "@inline(__always) ");
            let inline = swift(controls, " && !(view is InlineLabel)", "");
            let menu = swift(menu_interactions, " && !hasMenuInteraction(view)", "");
            let pointer = swift(self.pointer_events, " && !hasPointer(view)", "");
            let selection = swift(self.selected_labels, " && !showsSelection(view)", "");
            writeln!(out, "  {attribute}func isNonInteractiveTextView(_ view: UIView) -> Bool {{ view is UILabel{inline}{menu}{selection}{pointer} }}").unwrap();
        }
        let bench = self.tier2_text && self.tier2_stress_lab;
        methods! { out;
            self.tier2_text, "glyphTextFace(_ id: UInt32)" => "syncGlyphTextFace(id)";
            self.tier2_text, "addGlyphTextTouched(_ touched: inout Set<UInt32>, _ revision: Revision)" =>
                "touched.formUnion(revision.glyph_lines.map(\\.node))";
            self.tier2_text, "resetRecycledGlyphText(_ view: UIView)";
            bench, "runTier2BenchIfNeeded(_ raw: UnsafeMutableRawPointer)" => "runTier2BenchIfRequested(raw)";
            bench, "bringTier2OverlayToFront()" => "bringTier2StressLabToFront()";
            self.heading, "headingFont(_ id: UInt32) -> UIFont?", "nil";
        }
        if self.gestures {
            gesture_hooks::emit_face(out, self.transform);
            out.push_str("  @MainActor func syncReorderScene() { GestureSessionHost.forHost(self).syncReorder(in: self) }\n");
            methods! { out, "@inline(__always) ";
                self.owner.list_strip, "reorderStrips() -> Bool" => "true", "false";
                self.window_host, "reorderView(_ layer: CALayer?) -> UIView" => "modals.reorderView(layer) ?? self", "self";
                self.appearance, "reorderPaintLayer(_ id: UInt32) -> CALayer?" => self.paint_layer(), "nil";
            }
            swift_sources! { out;
                self.row_recycle => ["  @MainActor func reorderEnqueueScroll(_ scroll: UIScrollView, interactive: Bool) { enqueueAutoScroll(scroll, interactive: interactive) }\n"]
                    else "  @inline(__always) func reorderEnqueueScroll(_ scroll: UIScrollView, interactive: Bool) {}\n";
                self.gesture_commits => [r#"  @MainActor var gestureCommit: ((UInt64, UInt32, String) -> Void)? {
    { [weak self] node, wire, payload in self?.dispatchGestureCommit(node, wire, payload) }
  }
  @MainActor func dispatchGestureCommit(_ nodeId: UInt64, _ wire: UInt32, _ payload: String) {
    guard let target = snapshot?.nativeTarget(UInt32(nodeId)), let kind = SceneNativeEvent(rawValue: wire) else {
      if wire == 17 { GestureSessionHost.forHost(self).rejectReorderHold() }
      return
    }
    let ok = nativeInput(target, kind, value: payload, reportError: false)
    if ok && kind == .transformrelease { GestureSessionHost.forHost(self).reconcilePhoto(nodeId) }
    if wire == 17 && !ok { GestureSessionHost.forHost(self).rejectReorderHold() }
  }
"#]
                    else "  @MainActor var gestureCommit: ((UInt64, UInt32, String) -> Void)? { nil }\n";
            }
        }
        methods! { out, "@MainActor ";
            self.gestures, "gestureFace(_ id: UInt32)";
            self.gestures, "syncReorderScene()";
            self.gestures, "resetRecycledGesture(_ view: UIView)" => "GestureSessionHost.forHost(self).resetRecycledRow(view)";
            self.gestures, "detachGestureBridge(_ id: UInt32)" => "if let view = views[id] { ExactGestureBridge.detach(view) }";
            self.gestures, "detachAllGestureBridges()" => "views.values.forEach { ExactGestureBridge.detach($0) }; GestureSessionHost.closeHost(self)";
        }
        let transforms = super::motion::presents_transforms(self);
        let plain = "  @inline(__always) func frameView(_ v: UIView, _ f: CGRect) { if v.frame != f { v.frame = f } }\n";
        out.push_str(swift(
            transforms || self.scroll_zoom,
            TRANSFORM_FRAME_VIEW_HOOK,
            plain,
        ));
        out.push_str(&frame_layer_hook(
            self.viewport || self.growing_textarea,
            transforms,
        ));
        self.emit_feature_hooks(out);
        self.emit_acceptance_hooks(out);
        out.push_str("}\n");
        self.emit_host_hooks(out);
    }

    fn emit_feature_hooks(&self, out: &mut String) {
        methods! { out, "@inline(__always) ";
            self.vectors, "loadVectorsIfNeeded() throws";
            self.vectors, "vectorFace(_ id: UInt32)";
            self.vectors, "addVectorTouched(_ touched: inout Set<UInt32>, _ revision: Revision, _ snapshot: Snapshot)" =>
                &format!("\n    touched.formUnion(vectorRoots(revision.vectors.map {{ $0.node }}))\n{}{}  ",
                    swift(self.vector_loops, "    touched.formUnion(vectorRoots(revision.nodes.filter { $0.kind == SceneKind.svgpart.rawValue }.map { $0.node }))\n", ""),
                    swift(self.vector_acceptance, "    if seeded(\"vector-extra-work\") { touched.formUnion(vectorRoots(snapshot.all)) }\n", ""));
            self.vector_acceptance, "vectorAccessibilitySeed(_ view: UIView)";
            self.hrefs, "hrefFace(_ id: UInt32)";
        }
        out.when(!self.hrefs, "  @inline(__always) @discardableResult func followHref(_ id: UInt32) -> Bool { false }\n");
        methods! { out;
            self.images, "imageFace(_ id: UInt32)";
            self.images, "refreshImages()";
            self.hover, "updateHover(_ view: UIView, _ node: ExactSceneNode)";
            self.visual_effects, "applyNativeAppearances(_ touched: Set<UInt32>, _ gates: Set<UInt32>)";
            self.shortcuts || self.icon_rows || self.keyboard_actions, "updateShortcutMenu(_ revision: Revision, _ whole: Bool, _ generations: [UInt32], _ rootsChanged: Bool, _ reordered: [UInt32])" =>
                &[swift(self.menu_commands, "updatePlacedCommands(self, revision, whole || rootsChanged || !reordered.isEmpty || !generations.isEmpty)",
                    swift(self.shortcuts, "if whole || !generations.isEmpty || revision.tableMask & (1 << SceneTable.shortcut.rawValue) != 0, usesShortcutMenu { UIMenuSystem.main.setNeedsRebuild() }", "")),
                  swift(self.keyboard_actions, "\n    refreshKeyboardActions()\n ", ""),
                  swift(self.icon_rows, "\n    updateIconMenu(self, revision, whole)\n ", "")].concat();
            self.document_head, "presentDocumentTitle()";
            self.document_head, "updateDocumentTitle(contextChanged: Bool, revision: Revision)";
            self.accessibility, "presentAccess(_ view: UIView, _ id: UInt32, inert: @autoclosure () -> Bool? = nil)";
            self.accessibility, "retireAccess(_ id: UInt32)";
            self.button_hints, "controlHint(_ id: UInt32, _ scene: Snapshot) -> String?" =>
                swift(self.access_options, "accessAdvice(scene, id).hint", swift(self.pointer_titles, r"
    let row = stringBytes { exact_snapshot_side_text(scene.raw, SceneTable.advisorytitle.rawValue, UInt64(id), $0) }
    return spokenHint(row[...])
  ", r"
    let hint = stringBytes { exact_snapshot_side_text(scene.raw, SceneTable.advisorytitle.rawValue, UInt64(id), $0) }
    return hint.isEmpty ? nil : hint
  ")), "nil";
            self.button_hints, "applyControlHint(_ view: NSObject, _ node: ExactSceneNode, _ scene: Snapshot)" =>
                swift(self.access_options, "applyAccessAdvice(view, node, scene)", r"
    if node.kind != SceneKind.nativeview.rawValue {
      view.accessibilityHint = controlHint(node.node, scene)
    }
  ");
            self.accessibility && self.button_hints, "applyViewlessHint(_ node: ExactSceneNode, _ scene: Snapshot)" => r"
    if let element = accessObjects[node.node]?.1 { applyControlHint(element, node, scene) }
  ";
            self.accessibility, "announceModal()";
        }
        window_hooks::emit_session_hooks(out, self);
        methods! { out, "@inline(__always) ";
            self.hover, "viewShapeFlags() -> UInt32" => "SceneFlag.pressable | SceneFlag.scrolls | SceneFlag.nativeHover | SceneFlag.fieldMultiline",
                "SceneFlag.pressable | SceneFlag.scrolls | SceneFlag.fieldMultiline";
        }
        self.emit_row_recycle_hooks(out);
        methods! { out;
            self.scroll && self.viewport, "locateScrollInset(_ id: UInt32, under parent: UIView)";
            self.scroll && self.viewport, "rememberFloatingSearch(_ field: UITextField)";
            self.scene_admission_acceptance && self.viewport, "captureViewportFrame(_ revision: UInt64)";
        }
        // A page can hear keys without a field.
        out.when(self.field_keys && !self.key_releases, "  @inline(__always) func releaseKey(_ node: UInt32, _ generation: UInt32, _ record: @autoclosure () -> String) {}\n  @inline(__always) static func releaseKeysWhenInactive(_ window: KeyWindow) -> NSObjectProtocol? { nil }\n");
        if self.field {
            out.when(!self.spaced_fields, "  @inline(__always) func applyFieldSpacing(_ field: UITextField, _ id: UInt32) {}\n");
            let _ = writeln!(
                out,
                "  typealias PlatformTextField = {}",
                self.line_field().0
            );
            out.when(!self.padded_fields, "  @inline(__always) func applyFieldInsets(_ field: UITextField, _ id: UInt32) {}\n  @inline(__always) func fieldContentInsets(_ id: UInt32) -> UIEdgeInsets { .zero }\n");
            out.when(self.field_decorations, "  func retireDecorations(_ input: TextInputView) { FieldPaintCompletion.cancel(input) }\n");
            let listens = self.field_input
                || self.development
                || self.navigation_acceptance
                || self.captured_input_acceptance;
            methods! { out, "@inline(__always) ";
                listens, "listensToFieldEdits() -> Bool" => "true", "false";
                self.field_input || self.captured_input_acceptance, "deliverFieldInput(_ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget, _ delivered: String, _ capture: FieldCapture)" =>
                    swift(self.captured_shown || self.canvas_field_events, r#"
    guard let shown = snapshot?.shown(target) else { settleFields(); return }
    deliverText(shown, delivered, capture: capture)
  "#, r#"
    var target = target
    let bytes = Array(delivered.utf8)
    let queued = bytes.withUnsafeBufferPointer { exact_session_text(session, &target, $0.baseAddress, $0.count) }
    if !queued { refuse(sessionError()) }
    runPosted(activation: true)
  "#);
            }
            // The release still belongs to a field that loses its focus while the key is down.
            out.when(self.field_keys && !self.key_releases, "  func clearTextInputHeldKeys(_ id: UInt32) { heldKeys = heldKeys.filter { $0.value.node != id } }\n");
            if self.development {
                out.push_str("  func clearTextInputPrivateCapture(_ id: UInt32) { privateFieldCaptures.remove(id) }\n");
                swift_sources! { out;
                    self.resident => ["  func recordTextInputSink(_ target: ExactSceneTarget) { textSink?(target); hostWitness.delivered() }\n"]
                        else "  func recordTextInputSink(_ target: ExactSceneTarget) { textSink?(target) }\n";
                }
            }
            if self.native_hints {
                out.push_str(&text_input_hints(
                    self.field_selection,
                    self.smart_typing,
                    self.writing_suggestions,
                ));
            }
            out.when(self.text_styles, TEXT_INPUT_ALIGNMENT);
            out.when(self.typography, TEXT_INPUT_DIRECTION);
        }
        methods! { out, "@inline(__always) ";
            self.sdui, "hasSduiBridge() -> Bool" => "true", "false";
            self.sdui, "attachSduiBridgeIfSelected(_ sessionId: UInt64, _ envelopeDigest: UInt64) -> ExactSduiHostRef" => r#"
    ExactSduiSessionBridge(sessionId: sessionId, envelopeDigest: envelopeDigest, viewportHeight: bounds.height)
  "#;
        }
    }

    fn emit_acceptance_hooks(&self, out: &mut String) {
        out.suite_hook("attachAcceptanceSuites()", self.acceptance_suites());
        super::seed_patches::emit_release_session_stubs(
            out,
            !self.development && (self.has_acceptance() || self.simulator_nav_walk),
        );
        methods! { out, "@inline(__always) ";
            self.navigation_acceptance && self.development, "allowZeroScrollSeed() -> Bool" => r#"seeded("chrome-zero-scroll")"#, "false";
        }
        let armed = swift(self.clock, "wake.timer != nil", "false");
        methods! { out;
            self.navigation_acceptance, "notifyLateScrollFrame()" =>
                "acceptanceSuite(NavigationChecks.self)?.captureFirstLateScrollFrame()";
            self.navigation_acceptance, "notifyExternalHrefCompleted(_ destination: String, _ opened: Bool)" =>
                "acceptanceSuite(NavigationChecks.self)?.externalCompleted(destination, opened)";
            self.list_acceptance, "listPostsClose() -> Bool" =>
                "acceptanceSuite(ListChecks.self)?.postsClose == true", "false";
            self.list_acceptance, "recordListCloseWake()" =>
                &format!("acceptanceSuite(ListChecks.self)?.recordCloseWake({armed})");
        }
        if self.images {
            methods! { out;
                self.image_acceptance, "configureImageMountProbe(_ view: SceneImageView)" => "
    let probe = acceptanceSuite(ImageProductChecks.self)?.mountProbe
    view.mountProbe = probe
    probe?.configured(view)
  ";
            }
        }
        if self.canvas_acceptance {
            out.push_str("  var canvasPixels: ResidentCanvasPixels {\n");
            out.push_str("    if let existing = acceptanceSuite(ResidentCanvasPixels.self) { return existing }\n");
            out.push_str("    let created = ResidentCanvasPixels(self)\n");
            out.push_str("    acceptanceSuites.append(created)\n");
            out.push_str("    return created\n");
            out.push_str("  }\n");
        }
        if self.has_acceptance() {
            methods! { out;
                self.canvas_acceptance, "prepareAcceptanceTraitsOnMount()" => "canvasPixels.prepareTraitsOnMount()";
            }
        }
        let canvas_image = self.canvas_acceptance && self.images;
        methods! { out;
            self.canvas_acceptance, "seedCanvasRevision(_ revision: inout Revision)" =>
                "\n    if canvasPixels.refuseNextDrawing(revision) { revision = Revision(exact_revision_wrong_base(revision.raw)!) }\n  ";
            self.canvas_acceptance, "notifyCanvasPublished()" => "canvasPixels.published()";
            self.canvas_acceptance, "notifyCanvasRefused(_ error: Error)" => "canvasPixels.refused(error)";
            canvas_image && self.resident, "exerciseDeferredCanvasOpen()" => "canvasPixels.exerciseDeferredOpen()";
            canvas_image, "notifyCanvasImageMountAcknowledged()" => "canvasPixels.acknowledgedImageMount()";
        }
    }
}

pub fn frame_layer_hook(viewport: bool, transform: bool) -> String {
    let j = swift(
        viewport,
        "joinLayout(self, l, [\"position\", \"bounds\"]) ",
        "do ",
    );
    let f = format!("if l.frame != f {{ {j}{{ l.frame = f }} }}");
    let body = if transform {
        format!("if CATransform3DIsIdentity(l.transform) {{ {f} }} else {{ let c = CGPoint(x: f.midX, y: f.midY); if l.bounds.size != f.size || l.position != c {{ {j}{{ (l.bounds.size, l.position) = (f.size, c) }} }} }}")
    } else {
        f
    };
    format!("  @inline(__always) func frameLayer(_ l: CALayer, _ f: CGRect) {{ {body} }}\n")
}

#[cfg(test)]
#[path = "swift_hooks_tests.rs"]
mod tests;
