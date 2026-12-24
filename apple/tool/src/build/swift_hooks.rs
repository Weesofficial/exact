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
pub(super) use control_hooks::{link_markdown, markdown_source, NO_SELECTION};
pub use control_hooks::{standalone_search_hooks, text_input_hints, HEADER_SELECTION};
#[path = "row_raster.rs"]
mod row_raster;
pub use row_raster::{emit_row_raster_list_links, WORKER_ENGINE_C_HEADER};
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
        ..Default::default()
    }
    .emit_image_loader(source);
}

impl SwiftHooks {
    fn emit_image_loader(&self, out: &mut String) {
        out.push_str(&super::image_data_swift(self.image_data));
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
pub(crate) use gesture_hooks::is_gesture_commit;
pub(super) use gesture_hooks::plan_uses_gesture_commits;
pub use gesture_hooks::GESTURE_BRIDGE_C_HEADER;

impl SwiftHooks {
    pub(super) fn configure_window_hosts(
        &mut self,
        plan: &exact_plan::Plan,
        navigation: bool,
        in_app_abi: bool,
        styled: bool,
        development: bool,
        dynamic_core: bool,
    ) {
        let reloadable = self.resident || dynamic_core;
        let sheets = navigation && selection::route_sheets(plan);
        self.window_host = navigation;
        let material_container =
            self.material && (reloadable || selection::material_container(plan));
        self.moving_mounts = reloadable
            || navigation
            || selection::moving_mounts(plan)
            || material_container && self.row_recycle;
        self.ordered_materials = material_container && self.moving_mounts;
        self.recycled_glass_groups = self.ordered_materials
            && self.row_recycle
            && (reloadable || selection::native_property(plan, &[PropId::GlassGroup]));
        self.menu_commands = reloadable || selection::menu_commands(plan);
        self.shortcuts = self.menu_commands || selection::shortcuts(plan);
        self.button_hints = reloadable || selection::control_hints(plan);
        self.search_field = self.field && (reloadable || selection::search_field(plan));
        self.keyboard_geometry = self.resident || selection::keyboard_geometry(plan);
        self.in_app_abi = in_app_abi;
        self.in_app_styled = styled;
        self.route_split = !plan.route_splits.is_empty();
        self.modal_sheets = navigation && reloadable || sheets;
        self.route_splits = window_hooks::route_split_specs(plan);
        self.route_detents = window_hooks::route_detent_specs(plan);
        self.sheet_options = window_hooks::sheet_options(plan);
        self.route_grabber = self.live_routes()
            || sheets
                && plan.nodes.iter().any(|node| {
                    selection::has_prop(plan, &node, PropId::NavigationGrabber)
                        && selection::has_prop(plan, &node, PropId::NavigationKey)
                });
        self.selected_stop = self.live_routes()
            || navigation && selection::native_property(plan, &[PropId::NavigationSelectedDetent]);
        self.route_sheet_sizes = plan.sheet_sizes().collect();
        self.window_split_acceptance = navigation && development && self.route_split;
        self.menu_interactions |= dynamic_core;
    }

    pub(super) fn paint_layer(&self) -> &'static str {
        swift(self.group_opacity, "independentPaint(id)", "layers[id]")
    }

    pub(super) fn live_routes(&self) -> bool {
        self.window_host && self.owner.reloadable
    }

    pub(super) fn uses_menu_interactions(&self) -> bool {
        self.menu_interactions
            || self.native_views
            || self.app_modules
            || self.worlds
            || self.resident
    }

    pub(super) fn select_menus(
        &mut self,
        out: &mut String,
        sources: &mut Vec<std::path::PathBuf>,
        chrome: bool,
        menus: bool,
        contexts: bool,
        images: bool,
    ) {
        self.menu_interactions |= menus && contexts;
        if chrome && menus {
            sources.group("swift", &["BarMenu", "BarSelection"]);
        }
        sources.swift(menus, "swift/ButtonMenu");
        sources.swift(menus && contexts, "swift/LinkMenu");
        swift_sources! { out;
            chrome && menus => ["@MainActor @inline(__always) func settleBarSelection(_ host: SessionView, _ accepted: Bool) { BarPop.settle(host, accepted) }\n"];
            chrome && !menus => ["@MainActor @inline(__always) func barMenu(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) -> UIMenu? { nil }\n"];
            menus && images => [include_str!("../../../swift/MenuSymbol.swift")];
            menus && !images => ["@MainActor func menuSymbol(_ host: SessionView, _ scene: Snapshot, _ id: UInt32, render: Bool) -> (key: String?, image: UIImage?) { (nil, nil) }\n"];
            !menus => ["@inline(__always) func bindButtonMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}\n"];
            !(menus && contexts) => ["@inline(__always) func bindLinkMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}\n"];
        }
    }
}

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
    Account,
}

#[derive(Clone, Copy)]
pub(super) struct LayoutPan {
    axis: bool,
    selection: bool,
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
        axis: resolve(plan).iter().any(|(_, row)| row.touch & 6 == 6),
        selection: exact_core_plan::uses_text_selection(plan) && candidates.any(under_pan),
    })
}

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
    pub inline_controls: bool,
    pub text_controls: bool,
    pub button: bool,
    pub button_face: bool,
    pub radio_segments: bool,
    pub field: bool,
    pub header_search: bool,
    pub search_field: bool,
    pub padded_fields: bool,
    pub field_input: bool,
    pub field_keys: bool,
    pub shortcuts: bool,
    pub press_detail: bool,
    pub menu_commands: bool,
    pub button_hints: bool,
    pub textarea: bool,
    pub field_selection: bool,
    pub growing_textarea: bool,
    pub markdown: bool,
    pub native_hints: bool,
    pub vectors: bool,
    pub hrefs: bool,
    pub spring_links: bool,
    pub drag_links: bool,
    pub local_drops: bool,
    pub images: bool,
    pub image_companion: bool,
    pub image_events: super::images::ImageEvents,
    pub image_data: bool,
    pub image_edges: bool,
    pub symbol_paint: bool,
    pub video: bool,
    pub playback: crate::admit::Playback,
    pub native_views: bool,
    pub hatches: bool,
    pub app_modules: bool,
    pub background_calls: bool,
    pub menu_interactions: bool,
    pub select_control: bool,
    pub live_options: bool,
    pub slider: bool,
    pub slider_text: bool,
    pub switch_control: bool,
    pub file_picker: bool,
    pub file_cancel: bool,
    pub date_picker: selection::DatePickers,
    pub material: bool,
    pub progressive_blur: bool,
    pub box_shadow: bool,
    pub keyframe_shadows: bool,
    pub transform: bool,
    pub uses_transform: bool,
    pub scroll_edge: bool,
    pub refresh: bool,
    pub motion: bool,
    pub native_tab_bar: bool,
    pub custom_fonts: bool,
    pub font_lines: bool,
    pub app_fonts: Vec<String>,
    pub app_accent: Option<[u32; 2]>,
    pub window_tint: bool,
    pub hover: bool,
    pub visual_effects: bool,
    pub snap: bool,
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
    pub worker_engine: bool,
    pub scroll: bool,
    pub scroll_touch: bool,
    pub pinned_headers: bool,
    pub grouped_rows: bool,
    pub delete_rows: bool,
    pub chrome_badges: bool,
    pub chrome_readouts: bool,
    pub chrome_prominence: bool,
    pub viewport: bool,
    pub fold_env: bool,
    pub keyboard_geometry: bool,
    pub owner: window_hooks::OwnerPolicy,
    pub clock: bool,
    pub alerts: bool,
    pub captured_shown: bool,
    pub captured_clock: bool,
    pub canvas: bool,
    pub worlds: bool,
    pub world_selector: String,
    pub contact_surfaces: Vec<String>,
    pub sdui: bool,
    pub canvas_field_events: bool,
    pub resident: bool,
    pub development: bool,
    pub observation: bool,
    pub simulator_nav_walk: bool,
    pub notes_acceptance: bool,
    pub tabs_acceptance: bool,
    pub navigation_acceptance: bool,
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
    pub app_http: bool,
    pub delivery: DeliveryHooks,
    /// The sign-in hooks of an app whose manifest signs in, for its callback (`auth.rs`).
    pub auth: Option<String>,
    /// Declared `BGTaskScheduler` tasks registered before any scene opens (`background.rs`).
    pub background_tasks: Vec<exact_apple_stamp::plist::BackgroundTaskSpec>,
    pub gestures: bool,
    pub gesture_commits: bool,
    pub tap_positions: bool,
    pub layout_pan: Option<LayoutPan>,
    pub window_host: bool,
    pub account_view: bool,
    pub in_app_abi: bool,
    pub in_app_styled: bool,
    pub route_split: bool,
    pub modal_sheets: bool,
    pub route_splits: Vec<(u32, u32, u32, u32)>,
    pub route_sheet_sizes: Vec<(exact_plan::RoutesId, bool, Option<f64>)>,
    pub route_detents: Vec<(u32, Vec<String>)>,
    pub selected_stop: bool,
    pub route_grabber: bool,
    pub sheet_options: Vec<(exact_plan::RouteSheetOptionsRow, Option<String>)>,
    pub window_split_acceptance: bool,
    pub tier2_text: bool,
    pub tier2_stress_lab: bool,
}

// A resident session keeps its turn records inside the constructor.
fn session_links(resident: bool) -> (&'static str, &'static str) {
    if resident {
        ("appLinks()", "")
    } else {
        (
            "appLinks(openAtCreation)",
            "if let made { keepTurnRecords(made) }; ",
        )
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
        out += r#"@inline(__always) func prepareAppTransport(_ screen: ScreenController) {}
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
            appearance_acceptance, "appearance", "AppearanceChecks";
            alerts_acceptance, "alerts", "AlertChecks";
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
        let universal = self.resident || self.development;
        let mut scroll = swift(self.scroll_touch, "SceneTapScroll", "UIScrollView");
        if self.scroll && self.viewport {
            let _ = writeln!(out, "typealias ViewportScrollBase = {scroll}");
            scroll = "ViewportScroll";
        }
        if self.scroll && !self.canvas && self.owner.scroll_geometry {
            let _ = writeln!(out, "typealias GeometryScrollBase = {scroll}");
            out.push_str(include_str!("../../../swift/ScrollGeometry.swift"));
            scroll = "GeometryScroll";
        }
        if self.snap {
            let _ = writeln!(out, "typealias SnapScrollBase = {scroll}");
            scroll = "SnapScroll";
        }
        let end_reveal = self.scroll
            && self.owner.element_scroll
            && (self.owner.smooth_end || self.owner.reloadable);
        if end_reveal {
            let _ = writeln!(out, "typealias EndRevealScrollBase = {scroll}");
            out.push_str(include_str!("../../../swift/EndReveal.swift"));
            scroll = "EndRevealScroll";
        }
        if !self.row_recycle {
            if end_reveal {
                out.push_str(include_str!("../../../swift/ScrollInterruption.swift"));
            } else if self.snap {
                *out += "extension SessionView: UIScrollViewDelegate {\n";
                out.method(
                    "",
                    "scrollViewWillBeginDragging(_ scroll: UIScrollView)",
                    "beginSnapDrag(self, scroll)",
                );
                *out += "}\n";
            }
        }
        let _ = writeln!(out, "typealias ReportingScrollBase = {scroll}");
        if self.row_recycle && (self.owner.scroll_completion || universal) {
            scroll = "CompletionScroll";
        } else if self.row_recycle && self.owner.scroll_changes {
            scroll = "ReportingScroll";
        }
        let label = swift(self.button || self.field, "ControlLabel", "UILabel");
        let _ = writeln!(
            out,
            "typealias PlatformControl = {}\ntypealias PlatformScroll = {}\ntypealias PlatformBox = {}\ntypealias PlatformLabel = {}",
            swift(self.appearance, "SceneControl", "SceneControlBase"),
            swift(self.appearance, "SceneScroll", scroll),
            swift(self.appearance, "SceneBox", "UIView"),
            swift(self.typography, "TypographyLabel", label)
        );
        self.emit_scroll_base(out, scroll);
        swift_sources! { out;
            self.scroll_touch && !self.hrefs => ["typealias LinkFeedbackControl = UIControl\n"];
            !self.scroll_touch && self.hrefs => ["typealias SceneControlBase = LinkFeedbackControl\n"];
            !self.scroll_touch && !self.hrefs => ["typealias SceneControlBase = UIControl\n"];
            !self.scroll_touch && self.button => ["typealias SceneButtonBase = UIButton\n"];
            !self.row_recycle => ["typealias RowRecyclePlan = Void\ntypealias RecycledViews = Void\n"];
            self.sdui => ["typealias ExactSduiHostRef = ExactSduiSessionBridge\n"]
                else "typealias ExactSduiHostRef = Void\n";
        }
        out.push_str("extension SessionView {\n");
        let field = swift(self.field, "fieldFace(id);", "");
        let button = match (self.button, self.images) {
            (true, true) => "buttonFace(id, symbolUpdate: buttonSymbolUpdate)",
            (true, false) => "buttonFace(id)",
            _ => "",
        };
        let face = format!("{field} {button}");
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
            self.appearance, "style(_ id: UInt32)";
            self.appearance, "refreshAppearance()";
            self.appearance, "mountOrder(_ roots: [UInt32]) -> [UInt32]", "snapshot?.subtree(roots) ?? []";
        }
        super::world::emit_view_hooks(out, self);
        let menu_interactions = self.uses_menu_interactions();
        let controls = self.inline_controls;
        if self.tier2_text {
            out.push_str("  func tier2TextViewType(_ id: UInt32) -> UIView.Type? { (snapshot?.row(id, .glyphlines) as ExactSceneGlyphLines?) != nil ? GlyphTextView.self : nil }\n");
            out.push_str("  func isNonInteractiveTextView(_ view: UIView) -> Bool {\n");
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
            writeln!(out, "  {attribute}func isNonInteractiveTextView(_ view: UIView) -> Bool {{ view is UILabel{inline}{menu} }}").unwrap();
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
                self.window_host, "reorderView(_ layer: CALayer?) -> UIView" => "modals.reorderView(layer) ?? self", "self";
                self.appearance, "reorderPaintLayer(_ id: UInt32) -> CALayer?" => self.paint_layer(), "nil";
            }
            swift_sources! { out;
                self.row_recycle => ["  @MainActor func reorderEnqueueScroll(_ scroll: UIScrollView, interactive: Bool) { enqueueReorderAutoScroll(scroll, interactive: interactive) }\n"]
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
        if super::motion::presents_transforms(self) {
            out.push_str(TRANSFORM_FRAME_VIEW_HOOK);
            out.push_str("  @inline(__always) func frameLayer(_ l: CALayer, _ f: CGRect) { if CATransform3DIsIdentity(l.transform) { if l.frame != f { l.frame = f } } else { (l.bounds.size, l.position) = (f.size, CGPoint(x: f.midX, y: f.midY)) } }\n");
        } else {
            out.push_str("  @inline(__always) func frameView(_ v: UIView, _ f: CGRect) { if v.frame != f { v.frame = f } }\n");
            out.push_str("  @inline(__always) func frameLayer(_ l: CALayer, _ f: CGRect) { if l.frame != f { l.frame = f } }\n");
        }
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
                &format!("\n    touched.formUnion(vectorRoots(revision.vectors.map {{ $0.node }}))\n{}  ",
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
            self.shortcuts, "updateShortcutMenu(_ revision: Revision, _ whole: Bool, _ generations: [UInt32], _ rootsChanged: Bool, _ reordered: [UInt32])" =>
                swift(self.menu_commands, "updatePlacedCommands(self, revision, whole || rootsChanged || !reordered.isEmpty || !generations.isEmpty)",
                    "if whole || !generations.isEmpty || revision.tableMask & (1 << SceneTable.shortcut.rawValue) != 0, usesShortcutMenu { UIMenuSystem.main.setNeedsRebuild() }");
            self.document_head, "presentDocumentTitle()";
            self.document_head, "updateDocumentTitle(contextChanged: Bool, revision: Revision)";
            self.accessibility, "presentAccess(_ view: UIView, _ id: UInt32, inert: @autoclosure () -> Bool? = nil)";
            self.accessibility, "retireAccess(_ id: UInt32)";
            self.button_hints, "controlHint(_ id: UInt32, _ scene: Snapshot) -> String?" => r"
    let hint = stringBytes { exact_snapshot_side_text(scene.raw, SceneTable.advisorytitle.rawValue, UInt64(id), $0) }
    return hint.isEmpty ? nil : hint
  ", "nil";
            self.button_hints, "applyControlHint(_ view: NSObject, _ node: ExactSceneNode, _ scene: Snapshot)" => r"
    if node.kind != SceneKind.nativeview.rawValue {
      view.accessibilityHint = controlHint(node.node, scene)
    }
  ";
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
        if self.field {
            out.when(!self.padded_fields, "  typealias PlatformTextField = UITextField\n  @inline(__always) func applyFieldInsets(_ field: UITextField, _ id: UInt32) {}\n  @inline(__always) func fieldContentInsets(_ id: UInt32) -> UIEdgeInsets { .zero }\n");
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
    runPosted()
  "#);
            }
            out.when(self.field_keys, "  func clearTextInputHeldKeys(_ id: UInt32) { heldKeys = heldKeys.filter { $0.value != id } }\n");
            if self.development {
                out.push_str("  func clearTextInputPrivateCapture(_ id: UInt32) { privateFieldCaptures.remove(id) }\n");
                swift_sources! { out;
                    self.resident => ["  func recordTextInputSink(_ target: ExactSceneTarget) { textSink?(target); hostWitness.delivered() }\n"]
                        else "  func recordTextInputSink(_ target: ExactSceneTarget) { textSink?(target) }\n";
                }
            }
            if self.native_hints {
                out.push_str(&text_input_hints(self.field_selection));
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

    fn emit_host_hooks(&self, out: &mut String) {
        gesture_hooks::emit_host_hooks(out, self);
        if self.menu_commands {
            let _ = writeln!(
                out,
                "private let menuDisplayNone: UInt32 = {}",
                exact_scene::state::DISPLAYNONE
            );
        }
        swift_sources! { out;
            self.moving_mounts => [include_str!("../../../swift/MovingMounts.swift")];
            self.ordered_materials => [include_str!("../../../glass/MaterialMounts.swift")];
            self.recycled_glass_groups => [include_str!("../../../glass/GroupMounts.swift")];
            self.press_detail => [include_str!("../../../swift/PressDetail.swift")]
                else "extension SessionView { @objc func press(_ control: UIControl) { controlPress(control, detail: 0) } }\n";
            self.shortcuts => [
                include_str!("../../../swift/Shortcuts.swift"),
                swift(self.menu_commands, include_str!("../../../system-bars/MenuCommands.swift"), ""),
                "private func shortcutBarItem(_ scene: Snapshot, _ id: UInt32) -> Bool { ",
                swift(self.native_hints, "scene.row(id, .chromeitem) as ExactSceneChromeItem? != nil", "false"),
                " }\nextension ScreenController { fileprivate var shortcutWindow: UIWindow? { viewIfLoaded?.window",
                swift(self.menu_commands && self.window_host, " ?? soleSession?.modals.presentedWindow", ""),
                " } }\n@MainActor private func shortcutEditor(_ host: SessionView) -> UITextInput? { ",
                swift(self.field, swift(self.menu_commands && self.window_host,
                    "KeyboardHost.firstResponder(in: host.window ?? host.modals.presentedWindow ?? host) as? UITextInput",
                    "KeyboardHost.firstResponder(in: host.window ?? host) as? UITextInput"), "nil"),
                " }\n"
            ];
            self.uses_menu_interactions() => ["@MainActor func hasMenuInteraction(_ view: UIView) -> Bool { view.interactions.contains { $0 is UIContextMenuInteraction || $0 is UIEditMenuInteraction } }\n"]
                else "@MainActor @inline(__always) func hasMenuInteraction(_ view: UIView) -> Bool { false }\n";
            self.colour_scopes => [
                "@MainActor @inline(__always) func routeScopeRoot(_ host: SessionView, _ visit: UInt64) -> UIView? { ",
                swift(self.window_host, "host.controllers[visit]?.viewIfLoaded", "nil"), " }\n"
            ];
            self.scene_content => [
                "typealias SceneContentBase = ",
                swift(self.hatches && !self.colour_scopes, "HatchSceneContentBase", "UIView"), "\n"
            ];
        }
        out.when(self.appearance && !self.colour_scopes, "extension SceneBox { @inline(__always) func refreshScopedPaint(after _: UITraitCollection?) {} }\n");
        macro_rules! view_test {
            ($name:literal, $body:literal; $($enabled:expr => $case:literal);+ $(;)?) => {{
                let cases = super::selected([$(($enabled, $case)),+]).collect::<Vec<_>>();
                let result = if cases.is_empty() { "false".to_owned() } else { format!($body, cases.join(" || ")) };
                writeln!(out, "@inline(__always) func {}(_ view: UIView) -> Bool {{ {result} }}", $name).unwrap();
            }};
        }
        if self.test_identifiers {
            view_test! { "isSceneContentPublisher", "{}"; self.scene_content => "view is SceneContent" }
            let scroll_only = self.scroll_only_automation_seed;
            swift_sources! { out;
                scroll_only => ["@available(iOS 17.0, *) extension UIView {\n  func rootAutomationList(_ elements: [Any]) -> [Any] { automationList(elements) }\n}\n@available(iOS 17.0, *) @MainActor @inline(__always) func containerAutomationList(_ view: UIView, _ elements: [Any]) -> [Any] { isSceneContentPublisher(view) ? view.automationList(elements) : elements }\n"]
                    else include_str!("../../../swift/AutomationList.swift");
                scroll_only && self.scroll => [include_str!("../../../swift/AutomationScroll.swift")];
                scroll_only && !self.scroll => ["@available(iOS 17.0, *) extension UIView {\n  @inline(__always) func automationList(_ elements: [Any]) -> [Any] { elements }\n}\n"];
                !scroll_only && (self.scroll || self.native_views) => [include_str!("../../../native-views/AutomationOrder.swift")];
            }
        } else {
            out.push_str(include_str!("../../../swift/NoTestIdentifiers.swift"));
        }
        if self.appearance {
            view_test! { "isSceneScrollSurface", "{}"; self.scroll || self.notes_acceptance => "view is SceneScroll" }
            view_test! { "hasGestureBridge", "view.gestureRecognizers?.contains(where: {{ {} }}) == true";
                self.gestures => "$0 is ExactGestureBridge";
                self.gestures => "$0 is ExactReorderRecognizer";
                self.gestures => "$0 is ExactHeightDrag";
                self.transform => "$0 is ScrollPolicyPan";
            }
        }
        // The drive entry and the development listener read turn records from the
        // first. Only a development or acceptance product compiles either, so only
        // its session keeps them.
        let keeps = self.development || self.has_acceptance();
        let record = swift(keeps, "exact_session_keep_turns(session)", "");
        writeln!(out, "@inline(__always) func keepTurnRecords(_ session: UnsafeMutableRawPointer) {{ {record} }}").unwrap();
        out.when(self.typography, "@MainActor @inline(__always) func clearAttributedForTypography(_ view: SessionView, _ label: UILabel) { view.clearAttributedWithoutKernScan(label) }\n");
        out.when(self.typography && self.row_recycle, "@MainActor @inline(__always) func resetRecycledLabel(_ view: SessionView, _ child: UIView) { view.resetRecycledTypography(child) }\n");
        if self.typography && (self.button || self.field || self.select_control) {
            // A native control draws its own title; a label it holds draws nothing.
            view_test! { "drawsItsOwnText", "{}";
                self.button || self.select_control => "view is UIButton";
                self.field => "view is UITextField";
                self.field && self.textarea => "view is UITextView";
            }
        }
        out.when(self.field && !self.field_selection, NO_SELECTION);
        out.when(self.field && self.textarea, "@MainActor @inline(__always) func applyTextAreaGate(_ view: SessionView, _ child: UIView, enabled: Bool, node: ExactSceneNode) { if let area = child as? SceneTextArea { area.textInputApplyEnabled(enabled, editable: node.flags & SceneFlag.editable != 0, readonly: node.flags & SceneFlag.fieldReadonly != 0) } }\n");
        if self.window_host && !self.live_routes() && !self.route_sheet_sizes.is_empty() {
            out.push_str("@MainActor func configureRouteSheet(_ view: SessionView, _ route: UInt32, _ nav: UINavigationController) {\n  switch route {\n");
            for &(route, form, width) in &self.route_sheet_sizes {
                let style = if form { "formSheet" } else { "pageSheet" };
                let _ = writeln!(
                    out,
                    "  case {}: nav.modalPresentationStyle = .{style}",
                    route.0 + 1
                );
                if let Some(width) = width {
                    // Leave the full presentation height available to UIKit's detents.
                    let _ = writeln!(out, "    nav.preferredContentSize = CGSize(width: {width:?}, height: view.bounds.height)");
                }
            }
            out.push_str("  default: nav.modalPresentationStyle = .automatic\n  }\n}\n");
        }
        if self.live_routes() {
            out.push_str(include_str!("../../../swift/LoadedRoutes.swift"));
        } else {
            window_hooks::emit_initial_detent_hook(out, self.window_host, &self.route_detents);
        }
        window_hooks::emit_sheet_options(out, self);
        self.emit_control_hooks(out);
        if self.switch_control {
            out.push_str(&super::swift_link::switch_hooks(self.colour_scopes));
        }
        out.when(self.vectors, "@MainActor @inline(__always) func isVectorViewHook(_ view: SessionView, _ child: UIView) -> Bool { child is SceneVectorView }\n");
        self.emit_media_hooks(out);
        swift_sources! { out;
            self.chrome_prominence => [include_str!("../../../swift/ChromeProminence.swift")]
                else "@MainActor @inline(__always) func applyBarProminence(_ item: UIBarButtonItem, _ scene: Snapshot, _ id: UInt32) {}\n";
            self.button && self.button_face => ["func sceneButtonFace(_ s: Snapshot, _ id: UInt32) -> ButtonFaceOverride? {\n\
                 guard let r: ExactSceneButtonFace = s.row(id, .buttonface) else { return nil }\n\
                 return ButtonFaceOverride(style: r.style, controlSize: r.control_size, imagePlacement: r.image_placement, flags: r.flags, imagePadding: r.image_padding, insetTop: r.inset_top, insetRight: r.inset_right, insetBottom: r.inset_bottom, insetLeft: r.inset_left, cornerStyle: r.corner_style, cornerRadius: r.corner_radius, textAlign: r.text_align, lineBreak: r.line_break, tintLight: r.tint_light, tintDark: r.tint_dark)\n\
                 }\n"];
            self.material => ["@MainActor @inline(__always) func materialFace(_ view: SessionView, _ id: UInt32) { view.syncMaterialFace(id) }\n\
                 @MainActor @inline(__always) func materialMountTargetHook(_ view: SessionView, _ child: UIView) -> UIView { view.materialMountTarget(for: child) }\n\
                 @MainActor @inline(__always) func clipMaterialCornersHook(_ view: SessionView, _ id: UInt32, _ layer: CALayer?) { view.clipMaterialCorners(id, layer) }\n\
                 @MainActor @inline(__always) func retireMaterial(_ view: SessionView, _ id: UInt32, _ child: UIView, keepingDisplay: Bool) { view.retireMaterialView(id, child, keepingDisplay: keepingDisplay) }\n\
                 @MainActor @inline(__always) func resetRecycledMaterial(_ view: SessionView, _ id: UInt32, _ child: UIView) { view.resetRecycledMaterialView(id, child) }\n\
                 @MainActor @inline(__always) func refreshMaterialAppearanceHook(_ view: SessionView) { view.refreshMaterialAppearance() }\n\
                 @MainActor @inline(__always) func closeMaterialHost(_ view: SessionView) { view.detachMaterialHost() }\n"];
            self.progressive_blur => ["@MainActor @inline(__always) func progressiveBlurHook(_ view: UIVisualEffectView, _ radius: Float?) { ProgressiveBlur.set(view, radius) }\n\
                 @MainActor @inline(__always) func layoutProgressiveBlurHook(_ view: UIVisualEffectView) { ProgressiveBlur.layout(view) }\n"];
            self.box_shadow => ["@MainActor @inline(__always) func boxShadowFaceHook(_ view: SessionView, _ id: UInt32) { view.syncBoxShadow(id) }\n\
                 @MainActor @inline(__always) func mountBoxShadowHook(_ view: SessionView, _ id: UInt32) { view.syncBoxShadow(id) }\n\
                 @MainActor @inline(__always) func retireBoxShadowHook(_ view: SessionView, _ id: UInt32) { view.retireBoxShadow(id) }\n\
                 @MainActor @inline(__always) func resetRecycledBoxShadow(_ view: SessionView, _ id: UInt32) { view.retireBoxShadow(id) }\n\
                 @MainActor @inline(__always) func syncBoxShadowTransformHook(_ view: SessionView, _ id: UInt32, _ transform: CATransform3D) { view.syncBoxShadowTransform(id, transform) }\n\
                 @MainActor @inline(__always) func refreshBoxShadowAppearanceHook(_ view: SessionView) { view.refreshBoxShadowAppearance() }\n\
                 @MainActor @inline(__always) func closeBoxShadowHost(_ view: SessionView) { view.detachBoxShadowHost() }\n"];
        }
        if self.transform {
            gesture_hooks::emit_pan(out, self.layout_pan);
            out.push_str(
                "@MainActor @inline(__always) func applyTransformOnlyHook(_ view: SessionView, _ revision: SceneRevision, _ tables: UInt64, _ whole: Bool) -> Bool { view.tryApplyTransformOnly(revision, tables: tables, whole: whole) }\n\
                 @MainActor @inline(__always) func applyTransformDeltaHook(_ view: SessionView, _ revision: SceneRevision) { view.applyTransformDelta(revision) }\n\
                 @MainActor @inline(__always) func syncTransformHook(_ view: SessionView, _ id: UInt32) { view.syncTransform(id) }\n\
                 @MainActor @inline(__always) func retireTransformHook(_ view: SessionView, _ id: UInt32) { view.retireTransform(id) }\n\
                 @MainActor @inline(__always) func resetRecycledTransform(_ view: SessionView, _ id: UInt32, _ child: UIView) { view.resetRecycledTransformView(id, child) }\n\
                 @MainActor @inline(__always) func closeTransformHost(_ view: SessionView) { view.detachTransformHost() }\n",
            );
        }
        super::motion::emit_effect_hooks(out, self);
        out.when(
            self.native_tab_bar && self.button_hints,
            r"@MainActor @inline(__always)
func withTabHints(_ host: SessionView, _ scene: Snapshot, _ update: ((UInt32) -> String?) -> Void) {
  update { host.controlHint($0, scene) }
}
",
        );
        swift_sources! { out;
            self.native_tab_bar => ["@MainActor @inline(__always) func syncTabBarHostHook(_ view: SessionView) { view.syncTabBarHost() }\n\
                 @MainActor @inline(__always) func layoutTabBarHostHook(_ view: SessionView) { view.layoutTabBarHost() }\n\
                 @MainActor @inline(__always) func attachTabBarControllerHook(_ view: SessionView, _ owner: UIViewController) { view.attachTabBarController(to: owner) }\n\
                 @MainActor @inline(__always) func tabBarOwnsOutletHook(_ view: SessionView, _ outlet: UInt32) -> Bool { view.tabBarOwnsOutlet(outlet) }\n\
                 @MainActor @inline(__always) func mountTabBarAccessoryHook(_ view: SessionView, _ id: UInt32, _ child: UIView, _ frame: CGRect, _ framing: Bool) -> Bool { view.mountTabBarAccessory(id, child, frame, framing) }\n\
                 @MainActor @inline(__always) func retireTabBarAccessoryHook(_ view: SessionView, _ id: UInt32) { view.retireTabBarAccessory(id) }\n\
                 @MainActor @inline(__always) func tabBarContentRectHook(_ view: SessionView) -> CGRect? { view.tabBarContentRect() }\n\
                 @MainActor @inline(__always) func appendTabBarAccessibility(_ view: SessionView, _ base: [Any]) -> [Any] { base + view.tabBarAccessibleViews() }\n\
                 @MainActor @inline(__always) func updateTabBarTestIdentifierHook(_ view: SessionView, _ id: UInt32, _ identifier: String?) { view.updateTabBarTestIdentifier(id, identifier) }\n\
                 @MainActor @inline(__always) func closeTabBarHost(_ view: SessionView) { view.detachTabBarHost() }\n"];
            self.custom_fonts => ["@MainActor @inline(__always) func prepareCustomFontsHook(_ view: SessionView) { view.prepareCustomFontsHost() }\n\
                 @MainActor @inline(__always) func resolveFontFamilyHook(_ view: SessionView, _ id: UInt32, _ fallback: UIFont) -> UIFont { view.resolveSessionFontFamily(id, fallback: fallback) }\n\
                 @MainActor @inline(__always) func closeCustomFontsHook(_ view: SessionView) { view.detachCustomFontsHost() }\n"];
        }
        if self.custom_fonts {
            out.when(self.text_styles, "@inline(__always) func resolveCustomMeasureFontHook(_ measurer: StyledTextMeasurer, _ family: UInt32, _ size: CGFloat, _ weight: UInt32, _ slant: UInt32) -> UIFont? { measurerCustomFontsHost(for: measurer).resolveUIFont(family: family, size: size, weight: weight, slant: slant) }\n");
            out.when(self.worker_engine, "@inline(__always) func resolveWorkerCustomFontHook(_ measurer: WorkerCoreTextMeasurer, _ family: UInt32, _ size: CGFloat, _ weight: UInt32, _ slant: UInt32) -> CTFont? { family >= 3 ? workerCustomFontsHost(for: measurer).resolveCTFont(family: family, size: size, weight: weight, slant: slant) : nil }\n");
        }
        out.when(
            self.font_lines && self.worker_engine && self.typography,
            include_str!("../../../worker/NormalLine.swift"),
        );
        self.emit_viewport_hooks(out);
        swift_sources! { out;
            self.images && self.row_recycle => ["func rebalanceImagePriorities(_ view: SessionView) { view.scheduleImagePriorityRebalance() }\n"];
            self.images && self.row_recycle && self.image_companion => [include_str!("../../../swift/ImageLookahead.swift")];
            self.images && self.appearance => ["@MainActor @inline(__always) func notifyScrollRebalanceImages(_ view: SessionView) { view.scheduleImagePriorityRebalance() }\n"];
            self.images && !self.grouped_rows => ["@inline(__always) func listSymbolConfiguration(_ snapshot: Snapshot, _ id: UInt32) -> UIImage.SymbolConfiguration? { nil }\n"];
            self.images && self.button => [
                include_str!("../../../image-pipeline/ButtonSymbol.swift"),
                "@MainActor @inline(__always) func buttonSymbolIdentityHook(_ view: SessionView, _ button: SceneButton) -> (UInt32, UInt32, String)? { view.buttonSymbolIdentity(button) }\n\
                 @MainActor @inline(__always) func queueButtonFaceSizeHook(_ view: SessionView, _ node: UInt32, _ generation: UInt32, _ source: String, _ size: CGSize?) { view.reportButtonFaceSize(node, generation, source, size) }\n"
            ];
            self.images && self.symbol_paint => [
                exact_scene_images::SYMBOL_INK_SWIFT,
                include_str!("../../../image-pipeline/SymbolPaint.swift")
            ];
            self.image_edges => [super::images::IMAGE_EDGES];
        }
        self.image_events.emit(out);
        out.when(self.worker_engine, row_raster::WORKER_ENGINE_HOOKS);
        if self.row_raster {
            row_raster::emit_row_raster_hooks(out, self);
        }
        // Without delivery the session view's private generic fallbacks compile to nothing.
        let delivery_view = self.delivery == DeliveryHooks::View;
        let shared_delivery = self.window_host && self.in_app_abi && delivery_view;
        swift_sources! { out;
            delivery_view && !self.canvas && !self.resident && !self.worker_engine =>
                [include_str!("../../../delivery/swift/SessionCheck.swift")];
            self.delivery != DeliveryHooks::None && !shared_delivery => [DELIVERY_HOOKS];
            self.delivery == DeliveryHooks::Origin => [ORIGIN_DELIVERY_HOOKS];
            self.delivery == DeliveryHooks::Account => [account_delivery_hooks()];
        }
        if let Some(hooks) = &self.auth {
            out.push_str(hooks);
        }
        if !self.header_search {
            super::captured_inputs::no_header_search(out);
        } else if !self.owner.search_controls && !self.owner.reloadable {
            out.push_str("@inline(__always) func searchControlUpdate(_: Snapshot, _: Set<UInt32>, _: Set<UInt32>) -> Bool { false }\n");
            out.push_str("extension SearchEvents { @inline(__always) func syncSearchControls(_ host: SessionView, _ bar: UISearchBar, _ scene: Snapshot) {} }\n");
        } else if !self.select_control {
            out.push_str("extension SearchEvents { @inline(__always) func syncSearchScopes(_: SessionView, _: UISearchBar, _: Snapshot, _: ExactSceneChromeItem?) {} }\n");
        }
        window_hooks::emit_owner_hooks(out, self);
        out.when(self.ibex_carrier && !self.app_http, super::APP_HTTP_STUB);
        out.when(self.ibex_carrier,
            "func installIbexCarrier(_ screen: ScreenController, _ view: SessionView) { IbexCarrierHost.attach(screen.prepareIbexCarrier() as? IbexCarrierHost, to: view) }\n\
             func closeIbexCarrierHost(_ view: SessionView) { IbexCarrierHost.detach(from: view) }\n",
        );
        super::native_views::calls::pump(
            self.app_modules,
            self.ibex_carrier,
            self.native_views,
            self.hatches,
            out,
        );
        if self.window_host && self.in_app_abi {
            window_hooks::emit_app_hooks(out, shared_delivery, self.ibex_carrier);
        }
        out.push_str("extension ScreenController {\n");
        if self.ibex_carrier {
            if shared_delivery {
                out.push_str("  func prepareIbexCarrier() -> AnyObject? { WindowDelivery.current()?.makeCarrier() }\n");
            } else if self.delivery != DeliveryHooks::None {
                let plan_name = match self.delivery {
                    DeliveryHooks::Origin | DeliveryHooks::Account => "origin.plan",
                    DeliveryHooks::View | DeliveryHooks::None => "hello.plan",
                };
                let _ = writeln!(
                    out,
                    "  func prepareIbexCarrier() -> AnyObject? {{\n\
                     \x20   if let view = sessions.first, DeliveryHost.attached(to: view) != nil {{\n\
                     \x20     guard let pair = DeliveryHost.loadPlanAndAsset(attachedTo: view, planName: \"{plan_name}\", assetName: \"app.ibc\") else {{\n\
                     \x20       return (try? loadBundledPlan()).flatMap {{ IbexCarrierHost.loadBundled(plan: $0) }}\n\
                     \x20     }}\n\
                     \x20     let carrier = IbexCarrierHost(plan: pair.plan, ibc: pair.asset)\n\
                     \x20     if let host = DeliveryHost.attached(to: view) {{\n\
                     \x20       host.onDemoted = {{ [weak host, weak carrier] _ in\n\
                     \x20         guard let carrier else {{ return }}\n\
                     \x20         if let host, let recovered = try? host.openAssets([\"{plan_name}\", \"app.ibc\"]), let p = recovered[\"{plan_name}\"], let b = recovered[\"app.ibc\"] {{\n\
                     \x20           carrier.reload(plan: p, ibc: b)\n\
                     \x20         }} else {{\n\
                     \x20           carrier.close()\n\
                     \x20         }}\n\
                     \x20       }}\n\
                     \x20     }}\n\
                     \x20     return carrier\n\
                     \x20   }}\n\
                     \x20   return (try? loadBundledPlan()).flatMap {{ IbexCarrierHost.loadBundled(plan: $0) }}\n\
                     \x20 }}"
                );
            } else {
                out.push_str("  func prepareIbexCarrier() -> AnyObject? { (try? loadBundledPlan()).flatMap { IbexCarrierHost.loadBundled(plan: $0) } }\n");
            }
            out.push_str("  func closeIbexCarrier(_ carrier: AnyObject?) { (carrier as? IbexCarrierHost)?.close() }\n");
        } else {
            out.push_str("  @inline(__always) func prepareIbexCarrier() -> AnyObject? { nil }\n");
            out.push_str("  @inline(__always) func closeIbexCarrier(_ carrier: AnyObject?) {}\n");
        }
        if self.tabs_acceptance {
            out.push_str("  @inline(__always) func shouldAttachTransport() -> Bool { false }\n");
        } else {
            out.push_str("  @inline(__always) func shouldAttachTransport() -> Bool {\n");
            swift_sources! { out;
                self.resident => ["    if argument(\"--host-socket\") != nil { return false }\n"];
                self.list_acceptance => ["    if CommandLine.arguments.contains(\"--list-suite\") { return false }\n"];
                self.captured_input_acceptance => ["    if CommandLine.arguments.contains(\"--captured-inputs-suite\") { return false }\n"];
                self.notes_acceptance => ["    return !CommandLine.arguments.contains(\"--notes-suite\")\n"]
                    else "    return true\n";
            }
            out.push_str("  }\n");
        }
        if self.has_acceptance() {
            methods! { out;
                self.dialog_access_fixture, "runAcceptanceAfterAppear()" => r#"
    guard let session = sessions.first else { return }
    dialogAccessAudit("launch", [])
    presentUnrelatedAccessory(self, session)
  "#;
            }
            out.suite_hook("attachScreenAcceptanceSuites(in area: CGRect)", super::selected([
                (self.vector_acceptance, r#"if CommandLine.arguments.contains("--vectors-suite"), let first = sessions.first { acceptanceChecks.append(VectorProductChecks(first)) }"#),
                (self.captured_input_acceptance, r#"if CommandLine.arguments.contains("--captured-inputs-suite") { Task { @MainActor in await capturedInputChecks(view, frame: area) } }"#),
            ]));
        }
        out.push_str("}\n");
        background::emit_hooks(out, &self.background_tasks, self.background_calls);
        if self.has_acceptance() {
            out.push_str("extension SceneDelegate {\n");
            out.suite_hook("configureAcceptanceWindow(_ window: UIWindow)", super::selected([
                (self.scene_admission_acceptance, r#"if CommandLine.arguments.contains("--scene-admission") { window.tintColor = UIColor(red: 27.0 / 255, green: 110.0 / 255, blue: 71.0 / 255, alpha: 1) }"#),
                (self.canvas_acceptance, r#"if Bundle.main.url(forResource: "canvas-witness", withExtension: "json", subdirectory: "assets") != nil { window.overrideUserInterfaceStyle = .light }"#),
            ]));
            out.push_str("}\n");
        }
        if self.alerts {
            if self.menu_commands {
                out.push_str("@MainActor func dialogMenuChanged(_: DialogHost) { if usesShortcutMenu { UIMenuSystem.main.setNeedsRebuild() } }\n");
            }
            out.push_str("extension DialogHost {\n");
            methods! { out, "@inline(__always) ";
                self.alerts_acceptance, "allowsRetiredAlertHandler() -> Bool" => r#"CommandLine.arguments.contains("--retired-alert-handler")"#, "false";
            }
            methods! { out;
                self.dialog_access_fixture, "auditDialogDetached(_ host: SessionView)";
                self.dialog_access_fixture, "auditDialogInnerCover(_ content: SceneContent)";
                self.dialog_access_fixture, "auditDialogFocus(_ phase: String, _ labels: [String])";
            }
            out.push_str("}\n");
        }
        if self.images {
            self.emit_image_loader(out);
        }
        if self.clock {
            out.push_str("extension Wake {\n");
            let capture = self.captured_clock && self.captured_input_acceptance;
            if self.captured_clock {
                let intercept = capture || self.canvas_acceptance;
                methods! { out;
                    intercept, "interceptWake(_ host: SessionView, next: WakeArm) -> Bool" => r#"
    let canvasSeed = CommandLine.arguments.contains("--unscoped-canvas-wake")
    guard canvasSeed || CommandLine.arguments.contains("--relabel-wake"), let current = self.arm, current !== next else { return false }
    self.fire(host, current, now: canvasSeed ? max(current.due, hostNow()) : current.due)
    return true
  "#, "false";
                }
                methods! { out, "@inline(__always) ";
                    intercept, "allowsRetiredWakeDrain() -> Bool" => r#"CommandLine.arguments.contains("--retired-wake-drains")"#, "false";
                    capture, "clearInstalledWake()" => "installedHandler = nil";
                }
            } else {
                methods! { out, "@inline(__always) ";
                    self.canvas_acceptance, "allowsUnscopedCanvasWake() -> Bool" => r#"CommandLine.arguments.contains("--unscoped-canvas-wake")"#, "false";
                }
            }
            out.suite_hook(
                "recordInstalledWake(_ host: SessionView, _ handler: @escaping () -> Void)",
                super::selected([
                    (capture, "installedHandler = handler"),
                    (
                        self.canvas_acceptance,
                        "host.canvasPixels.captureWake(handler)",
                    ),
                ]),
            );
            methods! { out, "@inline(__always) ";
                self.canvas_acceptance, "keepsCanvasClockOwnership() -> Bool" => r#"CommandLine.arguments.contains("--keep-canvas-clock-ownership")"#, "false";
            }
            out.push_str("}\n");
        }
        if self.observation && self.has_acceptance() {
            out.push_str("extension FrameObserver {\n");
            if self.scene_admission_acceptance {
                methods! { out, "@available(iOS 26, *) ";
                    self.material, "glassSpacing(_ effect: UIVisualEffect?) -> CGFloat?" => "(effect as? UIGlassContainerEffect)?.spacing", "nil";
                }
            }
            methods! { out;
                self.nested_paging_fixture, "readPagingFixture(_ controller: ScreenController) -> Bool" =>
                    "acceptanceObject(PagingWitness.self, create: PagingWitness.init).read(self, controller)", "false";
                self.scene_admission_acceptance, "readSceneAdmission(_ controller: ScreenController, _ name: String) -> Bool" =>
                    "acceptanceObject(SceneAdmissionObserver.self, create: SceneAdmissionObserver.init).read(self, controller, name)", "false";
                self.scene_admission_acceptance, "mergeSceneAdmissionObservation(into data: inout [String: Any], _ controller: ScreenController)" =>
                    "data.merge(acceptanceObject(SceneAdmissionObserver.self, create: SceneAdmissionObserver.init).observation(controller)) { kept, _ in kept }";
            }
            out.push_str("}\n");
        }
    }

    fn emit_row_recycle_hooks(&self, out: &mut String) {
        methods! { out;
            self.row_recycle, "prepareRowRecycle(_ snapshot: Snapshot, _ revision: Revision, _ removed: [UInt32]) -> RowRecyclePlan";
            self.row_recycle, "detachRecycledViews(_ plan: RowRecyclePlan) -> RecycledViews";
            self.row_recycle, "adoptRecycledViews(_ recycled: RecycledViews)";
            self.row_recycle, "recycledPairedChildren(_ plan: RowRecyclePlan, _ snapshot: Snapshot) -> Set<UInt32>", "[]";
            self.row_recycle, "poolRemovedView(_ id: UInt32, _ view: UIView) -> Bool", "false";
            self.row_recycle, "takePooledView(_ type: UIView.Type) -> UIView?", "nil";
            self.row_recycle, "poolRemovedLayer(_ layer: CALayer)", "layer.removeFromSuperlayer()";
            self.row_recycle, "takePooledLayer() -> CALayer?", "nil";
        }
        if !self.row_recycle {
            return;
        }
        out.suite_hook(
            "resetRecycledAccess(_ id: UInt32, _ view: UIView)",
            super::selected([
                (self.accessibility, "resetRecycledPresentation(id, view)"),
                (self.button_hints, "view.accessibilityHint = nil"),
            ]),
        );
        let label = swift(self.typography, "PlainTypographyLabel", "PlatformLabel");
        writeln!(out, "  @inline(__always) func isPoolableView(_ vt: UIView.Type) -> Bool {{ vt == {label}.self || vt == PlatformBox.self || vt == PlatformControl.self }}").unwrap();
        methods! { out, "@inline(__always) ";
            self.colour_scopes, "canPoolLayer(_ layer: CALayer) -> Bool" =>
                "guard let s = layer as? ScopedPaintLayer else { return false }; s.traitOwner = nil; return true",
                "type(of: layer) == CALayer.self";
            self.appearance, "detachRecycledLayer(_ id: UInt32) -> CALayer?" => "layers.removeValue(forKey: id)", "nil";
            self.appearance, "adoptRecycledLayer(_ id: UInt32, _ layer: CALayer)" => "layers[id] = layer";
        }
        methods! { out;
            self.hover, "resetRecycledHover(_ view: UIView)";
            self.images, "resetRecycledImage(_ id: UInt32, _ view: UIView)";
            self.test_identifiers, "adoptRecycledTestIdentifier(_ id: UInt32, _ view: UIView)";
            self.colour_scopes, "resetRecycledColourScope(_ id: UInt32, _ view: UIView)";
            self.button, "resetRecycledButton(_ view: UIView)";
            self.vectors, "resetRecycledVector(_ id: UInt32, _ view: UIView)";
            self.field, "resetRecycledInput(_ id: UInt32, _ view: UIView)";
        }
    }
}

#[cfg(test)]
#[path = "swift_hooks_tests.rs"]
mod tests;
