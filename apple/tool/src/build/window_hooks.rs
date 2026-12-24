//! Multi-window (`ExactApp` / `WindowHost`) and adaptive split (`SplitHost`) Swift hook
//! generation for `Links.swift` (`LLP 1212.003` D2, `P9`).
use super::SwiftSource;
use crate::build::SwiftFiles;
use crate::selection;
use exact_core_plan::BindingKey;
use std::fmt::Write;
use std::path::PathBuf;

/// Extracts `(route_one_based, width, min_pane, max_pane)` entries for `Links.swift`.
pub(super) fn route_split_specs(plan: &exact_plan::Plan) -> Vec<(u32, u32, u32, u32)> {
    plan.route_splits
        .iter()
        .map(|s| (s.route.0 + 1, s.width, s.min_pane, s.max_pane))
        .collect()
}

/// Extracts `(route_one_based, detent_words)` entries for modal routes declaring `detents="..."`
/// (`LLP 1212` D3, P9/P18: build-generated per-route sheet detents table, zero bytes when unused).
pub(super) fn route_detent_specs(plan: &exact_plan::Plan) -> Vec<(u32, Vec<String>)> {
    plan.routes
        .iter()
        .enumerate()
        .filter_map(|(idx, route)| {
            let words: Vec<_> = plan.sheet_stops(route).map(str::to_owned).collect();
            (!words.is_empty()).then_some((idx as u32 + 1, words))
        })
        .collect()
}

use exact_schema::detents::{route_order, Detent};

fn identifier(stop: Detent, route: u32, declared: usize) -> String {
    let unit = match stop {
        Detent::Medium => return ".medium".into(),
        Detent::Large => return ".large".into(),
        Detent::Fit => "fit",
        Detent::Percent(_) => "pct",
        Detent::Points(_) => "pt",
    };
    format!(".init(\"exact.route.{route}.{unit}.{declared}\")")
}

fn swift_detent(stop: Detent, route: u32, declared: usize) -> String {
    let id = identifier(stop, route, declared);
    let height = match stop {
        Detent::Medium | Detent::Large => return format!("{id}()"),
        Detent::Fit => return format!("fittedRouteDetent(self, visit, {id})"),
        Detent::Percent(v) => format!("max(1, ctx.maximumDetentValue * CGFloat({:e}))", v / 100.0),
        Detent::Points(v) => format!("min(max(1, CGFloat({v:e})), ctx.maximumDetentValue)"),
    };
    format!(".custom(identifier: {id}) {{ ctx in {height} }}")
}

/// Emit module-scope `routeInitialDetent` hook when any route's first declared detent
/// is not its shortest ascending UIKit detent (`P9`: omitted when unused).
pub(super) fn emit_initial_detent_hook(
    out: &mut String,
    window_host: bool,
    route_detents: &[(u32, Vec<String>)],
) {
    return_if!(!window_host);
    let mut cases = String::new();
    for (route, words) in route_detents {
        let stops = route_order(words);
        if let Some(&(i, stop)) = stops.iter().min_by_key(|(i, _)| *i) {
            if stops[0].0 != i {
                let initial = identifier(stop, *route, i);
                let _ = writeln!(cases, "  case {route}: return {initial}");
            }
        }
    }
    return_if!(cases.is_empty());
    out.push_str(
        "@MainActor func routeInitialDetent(_ view: SessionView, _ route: UInt32) -> UISheetPresentationController.Detent.Identifier? {\n  switch route {\n",
    );
    out.push_str(&cases);
    out.push_str("  default: return nil\n  }\n}\n");
}

pub(super) fn emit_sheet_options(out: &mut String, hooks: &super::SwiftHooks) {
    if hooks.live_routes()
        || hooks.window_host && hooks.route_sheet_sizes.iter().any(|s| s.2.is_some())
    {
        out.push_str(
            r#"@MainActor func updateFormSheetHeights(_ view: SessionView) {
  let height = view.bounds.height
  guard height > 0 else { return }
  for nav in view.modals.navigation.values where nav.modalPresentationStyle == .formSheet {
    let size = nav.preferredContentSize
    if size.width > 0 && size.height != height {
      nav.preferredContentSize.height = height
    }
  }
}
"#,
        );
    }
    if hooks.selected_stop && !hooks.live_routes() {
        out.push_str(r#"@MainActor func requestedSheetStop(_ view: SessionView, _ root: ExactSceneEntry) -> UISheetPresentationController.Detent.Identifier? {
  guard let row: ExactSceneChrome = view.snapshot?.row(root.node, .chrome), row.selected_detent > 0 else { return nil }
  let ids: [UISheetPresentationController.Detent.Identifier]
  switch root.route {
"#);
        for (route, words) in &hooks.route_detents {
            let Some(ids) = words
                .iter()
                .enumerate()
                .map(|(i, w)| Some(identifier(Detent::parse(w)?, *route, i)))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let ids = ids.join(", ");
            let _ = writeln!(out, "  case {route}: ids = [{ids}]");
        }
        out.push_str(
            r#"  default: return nil
  }
  let index = Int(row.selected_detent) - 1
  return ids.indices.contains(index) ? ids[index] : nil
}
"#,
        );
    }
    if hooks.selected_stop || hooks.route_grabber {
        out.push_str(r#"@MainActor func pendingSheetStops(_ view: SessionView, _ revision: Revision) -> ((SessionView) -> Void)? {
  guard !revision.chrome.isEmpty, !view.modals.navigation.isEmpty else { return nil }
  let changes = revision.chrome.compactMap { row -> (node: UInt32, stop: Bool, grabber: Bool)? in
    guard let old: ExactSceneChrome = view.snapshot?.row(row.node, .chrome) else { return nil }
    let stop = row.selected_detent != 0 &&
      (old.selected_detent != row.selected_detent || old.detent_request != row.detent_request)
    let grabber = old.sheet_grabber != row.sheet_grabber
    return stop || grabber ? (row.node, stop, grabber) : nil
  }
  guard !changes.isEmpty else { return nil }
  return { view in
    for item in view.modalEntryGroups() {
      guard let root = item.entries.first, let change = changes.first(where: { $0.node == root.node }),
        view.routeDetents[root.route] == nil, let nav = view.modals.navigation[item.group],
        !nav.isBeingDismissed, let sheet = nav.sheetPresentationController else { continue }
"#);
        swift_sources! { out;
            hooks.route_grabber => ["      if change.grabber { applyRouteGrabber(view, root, sheet, initial: false) }\n"];
            hooks.selected_stop => [r#"      if change.stop, let id = requestedSheetStop(view, root), id != sheet.selectedDetentIdentifier {
        sheet.animateChanges { sheet.selectedDetentIdentifier = id }
        view.scheduleModalBoundsSync()
      }
"#];
        }
        out.push_str("    }\n  }\n}\n");
    }
    return_if!(!hooks.window_host || (hooks.sheet_options.is_empty() && !hooks.route_grabber));
    if hooks.route_grabber {
        out.push_str(r#"@MainActor private func applyRouteGrabber(
  _ view: SessionView, _ root: ExactSceneEntry, _ sheet: UISheetPresentationController, initial: Bool
) {
  guard let row: ExactSceneChrome = view.snapshot?.row(root.node, .chrome),
    !initial || row.sheet_grabber != 0 else { return }
  let visible = row.sheet_grabber == 1 || (row.sheet_grabber == 0 && sheet.detents.count > 1)
  if sheet.prefersGrabberVisible != visible { sheet.prefersGrabberVisible = visible }
}
"#);
    }
    out.push_str("@MainActor func routeSheetOptions(_ view: SessionView, _ root: ExactSceneEntry, _ sheet: UISheetPresentationController) {\n");
    out.when(
        hooks.route_grabber,
        "  applyRouteGrabber(view, root, sheet, initial: true)\n",
    );
    if hooks.live_routes() {
        out.push_str("  loadedRoutes(view)?.apply(root.route, to: sheet)\n}\n");
    } else if hooks.sheet_options.is_empty() {
        out.push_str("}\n");
        return;
    } else {
        out.push_str("  switch root.route {\n");
        for (row, limit) in &hooks.sheet_options {
            let route = row.route.0 + 1;
            let _ = writeln!(out, "  case {route}:");
            out.when(
                row.edge_attached,
                "    sheet.prefersEdgeAttachedInCompactHeight = true\n",
            );
            for (property, preference) in [
                (
                    "prefersScrollingExpandsWhenScrolledToEdge",
                    row.scroll_expands(),
                ),
                (
                    "widthFollowsPreferredContentSizeWhenEdgeAttached",
                    row.width_follows(),
                ),
            ] {
                if let Some(value) = preference {
                    let _ = writeln!(out, "    sheet.{property} = {value}");
                }
            }
            if let Some(id) = limit {
                let _ = writeln!(out, "    sheet.largestUndimmedDetentIdentifier = {id}");
            }
        }
        out.push_str("  default: break\n  }\n}\n");
    }
    if hooks.live_routes() || hooks.sheet_options.iter().any(|(_, id)| id.is_some()) {
        out.push_str(r#"@MainActor func reportSheetInteraction(_ view: SessionView, _ root: ExactSceneEntry, _ sheet: UISheetPresentationController) -> Int32 {
  guard let limit = sheet.largestUndimmedDetentIdentifier,
    let generation = view.snapshot?.node(root.node)?.generation, let session = view.session
  else { return 0 }
  let stops = sheet.detents.map(\.identifier)
  let selected = sheet.selectedDetentIdentifier ?? stops.first
  let live = stops.firstIndex(of: limit).flatMap { last in
    selected.flatMap { stops.firstIndex(of: $0) }.map { $0 <= last }
  } ?? false
  if root.presenterLive == live { return 0 }
  return exact_session_set_sheet_interaction(session, root.visit, ExactContentOwnerId(node: root.node, generation: generation), live)
}
"#);
    }
}

pub(super) fn sheet_options(
    plan: &exact_plan::Plan,
) -> Vec<(exact_plan::RouteSheetOptionsRow, Option<String>)> {
    plan.route_sheet_options
        .iter()
        .map(|o| {
            let route = o.route.0 + 1;
            let stop = plan.str(o.undimmed);
            let id = plan
                .sheet_stop(&plan.routes[o.route.0 as usize], stop)
                .and_then(|i| Some(identifier(Detent::parse(stop)?, route, i)));
            (o.clone(), id)
        })
        .collect()
}

#[cfg(test)]
#[path = "window_hooks_tests.rs"]
mod tests;

const BORDER_PATTERNS: &str = "apple/border/BorderPatterns.swift";

impl super::SwiftHooks {
    pub(crate) fn attach_window_sources(&self, sources: &mut Vec<PathBuf>) {
        let root = crate::root();
        if self.window_host {
            sources.group("swift", &["Navigation", "ModalPresent"]);
            sources.swift(!self.account_view, "swift/WindowHost");
            sources.swift(self.route_split, "swift/SplitHost");
        }
        sources.swift(
            self.window_split_acceptance,
            "tests/swift/WindowSplitChecks",
        );
        if self.resident
            || self.navigation_acceptance
            || self.tabs_acceptance
            || self.notes_acceptance
        {
            sources.push(root.join("apple/development/Visibility.swift"));
        }
        if self.resident {
            sources.group("development", &["Input", "Listener"]);
        }
        sources.swift(self.tabs_acceptance, "development/Input");
        if self.notes_acceptance {
            let patterns = root.join(BORDER_PATTERNS);
            if !sources.contains(&patterns) {
                sources.push(patterns);
            }
            sources.push(root.join("apple/development/Input.swift"));
            sources.group(
                "tests/swift",
                &[
                    "Notes",
                    "Comparison",
                    "Fixtures",
                    "Drawing",
                    "SceneChecks",
                    "Buttons",
                    "Fields",
                    "Timing",
                    "Back",
                    "WireNotes",
                ],
            );
        }
    }
}

/// Emit `SessionView` extension methods for `WindowHost`, `SplitHost`, and `ExactApp` session
/// creation (compiling to `@inline(__always)` zero-cost stubs when unselected, `P9`).
pub(super) fn emit_session_hooks(out: &mut String, hooks: &super::SwiftHooks) {
    // An account scene lives for one mount. Never export its navigation to another login.
    let activity = hooks.window_host && !hooks.account_view;
    let live = hooks.live_routes() && hooks.window_host;
    let mut cases = String::new();
    if hooks.window_host && !live {
        for (route, words) in &hooks.route_detents {
            let detents = route_order(words)
                .into_iter()
                .map(|(i, stop)| swift_detent(stop, *route, i))
                .collect::<Vec<_>>();
            if !detents.is_empty() {
                let _ = writeln!(cases, "    case {route}: return [{}]", detents.join(", "));
            }
        }
    }
    methods! { out;
        live || !cases.is_empty(), "declaredRouteDetents(_ route: UInt32, visit: UInt64) -> [UISheetPresentationController.Detent]?" =>
            &if live {
                "loadedRoutes(self)?.detents(self, route, visit)".to_owned()
            } else {
                format!("\n    switch route {{\n{cases}    default: return nil\n    }}\n  ")
            }, "nil";
    }
    out.when(activity, "  private func ensureWindowHost() -> WindowHost { if let h = windowHost as? WindowHost { return h }; let h = WindowHost(); windowHost = h; return h }\n");
    methods! { out;
        activity, "publishWindowActivity()" => "ensureWindowHost().publishActivity(self)";
        activity, "drainWindowIntents()" => "ensureWindowHost().drainIntents(self)";
        activity, "syncWindowAuthFence()" => "ensureWindowHost().syncAuthFence(self)";
        activity, "exportWindowRestorationActivity() -> NSUserActivity?" =>
            "ensureWindowHost().exportRestorationActivity(self)", "nil";
        activity, "restoreWindowActivity(_ activity: NSUserActivity) -> Bool" =>
            "ensureWindowHost().restoreActivity(self, activity)", "false";
        activity, "isWindowAtURL(_ url: String) -> Bool" => "ensureWindowHost().committedWebpageURL == url", "false";
    }
    let split = hooks.window_host && hooks.route_split;
    let widths = || {
        let entries = hooks
            .route_splits
            .iter()
            .map(|(route, w, min, max)| format!("{route}: (width: {w}, min: {min}, max: {max})"))
            .collect::<Vec<_>>();
        if entries.is_empty() {
            "[:]".to_owned()
        } else {
            format!("[{}]", entries.join(", "))
        }
    };
    methods! { out;
        split, "routeSplitWidths() -> [UInt32: (width: CGFloat, min: CGFloat, max: CGFloat)]" =>
            &widths(), "[:]";
    }
    out.when(split, "  private func ensureSplitHost() -> SplitHost { if let h = splitHost as? SplitHost { return h }; let h = SplitHost(); splitHost = h; return h }\n");
    methods! { out;
        split, "syncSplitColumns(_ outlet: UInt32, _ entries: [ExactSceneEntry], animatePush: Bool, _ build: (ExactSceneEntry) -> UIViewController, _ makeNav: (UInt32) -> UINavigationController) -> Bool" =>
            "ensureSplitHost().syncColumns(self, outlet: outlet, entries: entries, animatePush: animatePush, buildController: build, makeNavController: makeNav)", "false";
        split, "splitColumnCount(_ outlet: UInt32) -> Int" =>
            "(splitHost as? SplitHost)?.columnCount(outlet: outlet) ?? 0", "0";
        split, "layoutSplitColumns(_ outlet: UInt32)" =>
            "(splitHost as? SplitHost)?.layoutColumns(self, outlet: outlet)";
        split, "splitColumnNavs() -> [UINavigationController]" =>
            "(splitHost as? SplitHost)?.allSecondaryNavs() ?? []", "[]";
        split, "splitColumnOwner(_ nav: UINavigationController) -> (outlet: UInt32, column: UInt32)?" =>
            "(splitHost as? SplitHost)?.owner(of: nav)", "nil";
        split, "splitColumnNav(_ outlet: UInt32, _ column: UInt32) -> UINavigationController?" =>
            "(splitHost as? SplitHost)?.nav(outlet: outlet, column: column)", "nil";
        split, "teardownSplitColumns(_ outlet: UInt32)" =>
            "(splitHost as? SplitHost)?.teardownSecondaryColumns(outlet: outlet)";
        split, "disposeSplitHost()" => "(splitHost as? SplitHost)?.dispose(); splitHost = nil";
    }
    if hooks.window_host && hooks.in_app_abi {
        let (create_in_app, measure) = if hooks.in_app_styled {
            ("exact_session_create_styled_in_app", "measureStyledText")
        } else {
            ("exact_session_create_in_app", "measureText")
        };
        let (links, keep) = super::session_links(hooks.resident);
        let _ = writeln!(
            out,
            "  func createSessionInApp(_ app: UnsafeMutableRawPointer, _ id: UInt64, _ primary: Bool, _ rooted: Bool, _ w: Float, _ h: Float, _ font: Float, _ openAtCreation: Bool) -> UnsafeMutableRawPointer? {{\n    let box = Unmanaged.passRetained(WeakSessionBox(self)).toOpaque()\n    let made = {create_in_app}(app, id, primary, rooted, w, h, font, {measure}, {links}, nil, 0, box, exactWakeSessionBox, exactDropSessionBox)\n    {keep}return made\n  }}"
        );
    } else {
        out.push_str("  @inline(__always) func createSessionInApp(_ app: UnsafeMutableRawPointer, _ id: UInt64, _ primary: Bool, _ rooted: Bool, _ w: Float, _ h: Float, _ font: Float, _ openAtCreation: Bool) -> UnsafeMutableRawPointer? { nil }\n");
    }
}

/// Emit top-level `ExactApp` lifecycle and RAII `WeakSessionBox` callbacks when linked.
pub(super) fn emit_app_hooks(out: &mut String, delivery: bool, carrier: bool) {
    out.push_str(
        "final class WeakSessionBox {\n  weak var view: SessionView?\n  init(_ view: SessionView) { self.view = view }\n}\n",
    );
    out.push_str(
        "func exactWakeSessionBox(_ ctx: UnsafeMutableRawPointer?) {\n  guard let ctx else { return }\n  let box = Unmanaged<WeakSessionBox>.fromOpaque(ctx).takeUnretainedValue()\n  DispatchQueue.main.async { box.view?.syncWindowAuthFence() }\n}\n",
    );
    out.push_str(
        "func exactDropSessionBox(_ ctx: UnsafeMutableRawPointer?) {\n  guard let ctx else { return }\n  Unmanaged<WeakSessionBox>.fromOpaque(ctx).release()\n}\n",
    );
    let (selected, close) = if delivery {
        out.push_str(include_str!("../../../delivery/swift/WindowDelivery.swift"));
        out.push_str(if carrier {
            include_str!("../../../delivery/swift/WindowCarrierRelease.swift")
        } else {
            r#"
private struct WindowRelease {
  let plan: Data
  init?(_ delegate: AppDelegate) {
    guard let data = DeliveryHost.loadPlan(attachedTo: delegate) else { return nil }
    plan = data
  }
}
"#
        });
        (
            "WindowDelivery.selected(for: delegate).plan ?? ",
            "  DeliveryHost.detach(from: delegate)\n",
        )
    } else {
        ("", "")
    };
    let _ = writeln!(
        out,
        r#"@MainActor
func ensureSharedExactApp(_ delegate: AppDelegate, _ slot: inout UnsafeMutableRawPointer?) -> UnsafeMutableRawPointer? {{
  if let existing = slot {{ return existing }}
  guard let data = try? {selected}loadBundledPlan() else {{ return nil }}
  let created = data.withUnsafeBytes {{ exact_app_create($0.bindMemory(to: UInt8.self).baseAddress, $0.count) }}
  slot = created
  return created
}}
func destroySharedExactApp(_ delegate: AppDelegate, _ slot: inout UnsafeMutableRawPointer?) {{
  if let existing = slot {{ exact_app_destroy(existing) }}
{close}  slot = nil
}}"#
    );
}

#[derive(Clone, Copy, Default)]
pub(crate) struct OwnerPolicy {
    pub arrangement: bool,
    pub route_bar: bool,
    pub edge_bar: bool,
    pub enabled: bool,
    pub keep_height: bool,
    pub owner_keyboard: bool,
    pub keyboard_guide: bool,
    pub keyboard_tracking: bool,
    pub chain: bool,
    pub insets: selection::inset_readers::InsetReaders,
    pub reloadable: bool,
    pub vertical_bar: bool,
    pub sidebar: bool,
    pub bar_width: bool,
    pub view_geometry: bool,
    pub document_regions: bool,
    pub inspector: bool,
    pub search_detail: bool,
    pub search_controls: bool,
    pub reorder_credit: bool,
    pub section_reorder: bool,
    pub element_scroll: bool,
    pub smooth_end: bool,
    pub scroll_policy: bool,
    pub scroll_content_inset: bool,
    pub view_margins: bool,
    pub controller_margins: bool,
    pub scroll_geometry: bool,
    pub scroll_indicators: bool,
    pub scroll_drag_start: bool,
    pub scroll_changes: bool,
    pub scroll_completion: bool,
}

impl OwnerPolicy {
    pub(crate) fn select_geometry(
        &mut self,
        plan: &exact_plan::Plan,
        resident: bool,
        dynamic_core: bool,
        canvas: bool,
    ) -> bool {
        let reloadable = resident || dynamic_core;
        self.document_regions |= reloadable;
        // The starter plan has no readers. A later plan can measure a view or scroll port.
        self.scroll_geometry |= reloadable && !canvas;
        self.view_geometry |= reloadable && !canvas;
        self.reloadable = reloadable && !canvas;
        self.enabled || resident || self.view_geometry || selection::fold_env(plan)
    }

    pub(crate) fn reports_owners(self) -> bool {
        self.enabled || self.reloadable
    }

    pub(crate) fn samples_bands(self) -> bool {
        self.reloadable || self.chain || self.owner_band()
    }

    fn owner_band(self) -> bool {
        self.insets.reserved || self.vertical_edge() || self.sidebar || self.keyboard_guide
    }

    fn vertical_edge(self) -> bool {
        self.vertical_bar || self.bar_width
    }
}

fn fitted_routes(specs: &[(u32, Vec<String>)]) -> impl Iterator<Item = u32> + '_ {
    specs
        .iter()
        .filter(|(_, stops)| stops.iter().any(|stop| stop == "fit-content"))
        .map(|(route, _)| *route)
}

pub(crate) fn owner_policy(plan: &exact_plan::Plan) -> OwnerPolicy {
    use exact_schema::{safe_area, PropId, StyleId};
    let has = |prop| selection::native_property(plan, &[prop]);
    let listens = |event| selection::listens(plan, event);
    let widget = selection::property_values(plan, PropId::InteractiveWidget)
        .next()
        .and_then(|code| selection::literal_string(plan, code));
    let insets = selection::inset_readers::inset_readers(plan);
    let hatch = |name: &str| {
        insets.routed
            && selection::property_values(plan, PropId::Hatch)
                .any(|code| selection::literal_string(plan, code) == Some(name))
    };
    let arrangement = hatch("arranged-panes");
    let inspector = !plan.route_inspectors.is_empty();
    let keyboard_reader = exact_core_plan::geometry_keyboard(plan);
    let owner_keyboard = inspector
        || insets.routed
            && (selection::header_search(plan)
                || plan.bindings.iter().any(|b| b.is_style(StyleId::SafeArea)));
    let chain = selection::native_chain(plan);
    let bar_width = exact_core_plan::geometry_bar(plan)
        || selection::style_reads(plan, |_, _, s| {
            exact_kernel_style::style::env::reads_bar_inset(s)
        });
    let (vertical_bar, sidebar) = exact_core_plan::geometry_chrome(plan);
    OwnerPolicy {
        chain,
        insets,
        reloadable: false,
        bar_width,
        vertical_bar,
        sidebar,
        view_geometry: exact_core_plan::geometry_view(plan) || selection::view_region_styles(plan),
        arrangement,
        route_bar: hatch("navigation-bar"),
        edge_bar: selection::scroll_edge_bar(plan),
        scroll_policy: selection::native_property(plan, &safe_area::SCROLL_PROPERTIES),
        scroll_content_inset: has(PropId::ScrollContentInset),
        controller_margins: has(PropId::RespectsSystemMinimumLayoutMargins)
            || selection::style_reads(plan, |id, _, s| {
                id == StyleId::SafeArea as u16 && s.starts_with("controller ")
            }),
        view_margins: selection::native_property(plan, &safe_area::MARGIN_PROPERTIES),
        enabled: chain
            || bar_width
            || vertical_bar
            || sidebar
            || arrangement
            || widget.is_some()
            || insets.controller
            || owner_keyboard
            || keyboard_reader
            // Fitted sheets need the controller's safe area before their content resizes.
            || fitted_routes(&route_detent_specs(plan)).next().is_some(),
        document_regions: insets.regions
            || selection::style_reads(plan, |_, _, s| selection::reads_layout_region(s)),
        owner_keyboard: owner_keyboard || keyboard_reader,
        keyboard_guide: exact_core_plan::geometry_keyboard_guide(plan),
        keyboard_tracking: exact_core_plan::geometry_keyboard_tracking(plan),
        inspector,
        search_controls: selection::search_controls(plan),
        search_detail: owner_keyboard && has(PropId::SearchResultsPlacement),
        scroll_geometry: selection::geometry_scroll(plan),
        scroll_indicators: selection::scroll_indicators(plan),
        scroll_drag_start: selection::scroll_drag_start(plan),
        scroll_changes: listens(exact_plan::EventKind::Scroll),
        scroll_completion: listens(exact_plan::EventKind::Scrollend),
        reorder_credit: insets.scroll_credit && has(PropId::ReorderFor),
        section_reorder: exact_core_plan::lists::uses_section_reorder(plan),
        element_scroll: exact_core_link::plan_uses_element_scroll(plan),
        smooth_end: selection::smooth_end_reveal(plan),
        keep_height: owner_keyboard
            || (insets.routed && keyboard_reader)
            || matches!(widget, Some("overlays-content" | "resizes-visual")),
    }
}

pub(super) fn emit_owner_hooks(out: &mut String, hooks: &super::SwiftHooks) {
    // Only the native scene catalogue declares the margin tables these writers read.
    let universal = hooks.resident || hooks.development;
    let reloaded_margins = hooks.native_hints && universal;
    let policy = hooks.owner;
    let insets = policy.insets;
    let live = hooks.live_routes();
    fn reader(name: &str, value: impl std::fmt::Display) -> String {
        format!("@MainActor func {name}(_ view: SessionView) -> Bool {{ {value} }}\n")
    }
    let inset_reader = |name, field, fixed| {
        if live {
            let value = format!("loadedRoutes(view)?.insets.{field} == true");
            reader(name, value)
        } else {
            reader(name, fixed)
        }
    };
    swift_sources! { out;
        hooks.window_host && (policy.controller_margins || reloaded_margins) => [include_str!("../../../swift/ControllerMargins.swift")];
        policy.view_margins || reloaded_margins => [include_str!("../../../swift/ViewMargins.swift")];
        policy.view_geometry && !hooks.canvas => [include_str!("../../../swift/ViewGeometry.swift")];
        policy.keyboard_tracking => [include_str!("../../../swift/KeyboardEdges.swift")];
        policy.keyboard_guide => [
            r#"@MainActor func followsKeyboardGuide(_ screen: ScreenController) -> Bool { true }
@MainActor func readKeyboardGuide(_ view: UIView, _ band: inout ExactNativeBand) {
  guard let (kind, frame) = KeyboardHost.keyboardGuide(in: view) else { return }
  band.available = 1
  band.keyboard_kind = kind
  band.keyboard_frame = ExactSegmentRect(
    x: Float(frame.minX), y: Float(frame.minY),
    width: Float(frame.width), height: Float(frame.height))
"#,
            super::swift(policy.keyboard_tracking, "  KeyboardEdges.read(view, into: &band)\n", ""),
            r#"}
@MainActor func keyboardGuideMoved(_ screen: ScreenController) {
  for view in screen.sessions {
    view.scheduleViewportUpdate()
"#,
            super::swift(hooks.window_host, "    refreshMountedOwners(view)\n", ""),
            "  }\n}\n"
        ];
    }
    if policy.samples_bands() {
        out.push_str(&inset_reader("wantsReserved", "reserved", insets.reserved));
        swift_sources! { out;
            policy.reloadable => [r#"@MainActor func readsNativeHierarchy(_ view: SessionView, routed: Bool = false) -> Bool {
  guard let session = view.session else { return false }
  return exact_session_reads_native_hierarchy(session, routed)
}
"#] else &reader("readsNativeHierarchy", policy.chain);
        }
        writeln!(out, "let readsOwnerBand = {}", policy.owner_band()).unwrap();
        writeln!(out, "let readsVerticalBarEdge = {}", policy.vertical_edge()).unwrap();
    }
    if !hooks.chrome_badges {
        no_chrome_badges(out);
    }
    swift_sources! { out;
        policy.scroll_indicators || hooks.resident || (hooks.development && hooks.scroll) => [r#"@MainActor func applyScrollIndicators(_ view: UIView, _ node: ExactSceneNode) {
  guard node.flags & SceneFlag.scrolls != 0, let scroll = view as? UIScrollView else { return }
  let visible = node.flags & SceneFlag.scrollbarHidden == 0
  if scroll.showsVerticalScrollIndicator != visible { scroll.showsVerticalScrollIndicator = visible }
  if scroll.showsHorizontalScrollIndicator != visible { scroll.showsHorizontalScrollIndicator = visible }
}
"#]
            else "@inline(__always) func applyScrollIndicators(_ view: UIView, _ node: ExactSceneNode) {}\n";
    }
    let arranged = policy.arrangement && hooks.window_host && hooks.scroll;
    let route_bar = policy.route_bar && hooks.window_host;
    let detail = hooks.header_search && policy.search_detail;
    let drag = hooks.hrefs && hooks.drag_links;
    swift_sources! { out;
        hooks.hrefs && (hooks.drag_links || hooks.spring_links) => [include_str!("../../../swift/LinkHit.swift")];
        hooks.hrefs && (hooks.drag_links || hooks.menu_interactions) => [include_str!("../../../swift/LinkPreview.swift")];
        drag => [
            include_str!("../../../swift/LinkOffer.swift"),
            include_str!("../../../swift/DragLinks.swift")
        ] else "@inline(__always) func bindDragLink(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}\n";
        hooks.menu_interactions && !drag => ["@inline(__always) func linkLiftParameters(_ scene: Snapshot, _ id: UInt32, _ view: UIView) -> UIPreviewParameters? { nil }\n"];
        hooks.hrefs && hooks.local_drops => [
            include_str!("../../../motion/LocalDrop.swift"),
            include_str!("../../../motion/DropLinks.swift")
        ] else "@inline(__always) func bindLinkDestination(_ host: SessionView, _ view: UIView) {}\n";
        hooks.hrefs && hooks.spring_links => [include_str!("../../../swift/SpringLinks.swift")]
            else "@inline(__always) func bindSpringLink(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}\n";
        arranged || detail => [include_str!("../../../swift/ContentPane.swift")];
        arranged || route_bar => [include_str!("../../../swift/ArrangementBar.swift")];
        hooks.window_host && (policy.chain || policy.reloadable) => [r#"// UIKit can change the stack's own safe area without moving the visible page.
class RouteStack: UINavigationController {
  override func viewSafeAreaInsetsDidChange() {
    super.viewSafeAreaInsetsDidChange()
    guard let content = topViewController?.viewIfLoaded as? SceneContent,
      content.window != nil, let host = content.host, readsNativeHierarchy(host)
    else { return }
    host.scheduleOwnerReport(content)
  }
}
"#] else "typealias RouteStack = UINavigationController\n";
        route_bar => [include_str!("../../../swift/RouteBar.swift")]
            else "typealias WindowScreen = LaunchScreen\n";
        policy.edge_bar && hooks.window_host && hooks.scroll => [include_str!("../../../swift/ScrollEdgeBar.swift")];
        arranged => [include_str!("../../../swift/ArrangementHost.swift")];
    }
    let owner = policy.reports_owners();
    let live_only = policy.reloadable && !policy.enabled;
    if !detail {
        out.push_str(r#"@MainActor @inline(__always) func bindSearchPanes(_ host: SessionView, _ scene: Snapshot, _ geometry: inout [UInt32]) {}
@MainActor @inline(__always) func resultParent(_ host: SessionView, _ id: UInt32) -> UIView? { nil }
@MainActor @inline(__always) func replacedSearchRoot(_ host: SessionView, _ scene: Snapshot) -> Bool { false }
@MainActor @inline(__always) func layoutSearchPanes(_ host: SessionView) {}
@MainActor @inline(__always) func reportSearchOwners(_ host: SessionView) {}
@MainActor @inline(__always) func revealSearchResults(_ host: SessionView, _ bar: UISearchBar) {}
@MainActor @inline(__always) func searchSidebar(_ host: SessionView, _ outlet: UInt32, _ frame: CGRect) -> CGRect { frame }
"#);
    }
    let mounted = hooks.window_host || hooks.alerts;
    swift_sources! { out;
        live => [r#"@MainActor func usesLoadedOwners(_ view: SessionView, routed: Bool = false) -> Bool {
  if readsNativeHierarchy(view, routed: routed) { return true }
  guard let routes = loadedRoutes(view) else { return false }
  return !routes.fitted.isEmpty || (routes.insets.controller && (!routed || routes.insets.routed))
}
"#];
        live || (owner && hooks.window_host && insets.routed) =>
            [&reader("usesOwnerViewport", super::swift(live, "usesLoadedOwners(view, routed: true)", "true"))];
        hooks.fold_env && policy.document_regions => [&reader("usesDocumentRegions", true)];
        live || (insets.regions && mounted) => [&inset_reader("usesOwnerRegions", "regions", true)];
        owner && hooks.window_host => [
            "@MainActor func refreshMountedOwners(_ view: SessionView) {\n",
            super::swift(live_only, "  guard usesLoadedOwners(view) else { return }\n", ""),
            super::swift(arranged, "  reportArrangedOwners(view)\n", ""),
            r#"  reportSearchOwners(view)
  for controller in view.controllers.values {
    if let content = controller.viewIfLoaded as? SceneContent, content.window != nil {
      view.scheduleOwnerReport(content)
    }
  }
}
"#
        ];
        policy.owner_keyboard && mounted =>
            [&reader("usesOwnerKeyboard", true)];
        policy.owner_keyboard && hooks.window_host => [r#"@MainActor func refreshOwnerKeyboards(_ view: SessionView) {
  refreshMountedOwners(view)
}
"#];
        policy.keep_height => [&reader("keepsViewportHeight", true)];
        hooks.snap => [include_str!("../../../swift/SnapAreas.swift")];
    }
    let needs_credit = live
        || (hooks.gestures && policy.reorder_credit)
        || ((hooks.snap || hooks.field) && insets.scroll_credit)
        || (policy.element_scroll && (insets.padding || insets.scroll_credit));
    let viewport = hooks.scroll && hooks.viewport;
    let credit = needs_credit && viewport;
    let credit_reader =
        hooks.gestures || policy.element_scroll || hooks.snap || (hooks.field && hooks.scroll);
    swift_sources! { out;
        credit => [r#"struct ReorderClearance: Equatable { let edges: UIEdgeInsets }
@MainActor func reorderCredit(_ view: SessionView, _ id: UInt32) -> UIEdgeInsets {
  view.scrollInsets.applied[id]?.reorder.edges ?? .zero
}
"#];
        !credit && viewport => ["struct ReorderClearance: Equatable { @inline(__always) init(edges: UIEdgeInsets) {} }\n"];
        !credit && credit_reader => ["@inline(__always) func reorderCredit(_ view: SessionView, _ id: UInt32) -> UIEdgeInsets { .zero }\n"];
    }
    let padding = insets.padding || live;
    if padding && viewport {
        let apply = "(_ view: SessionView) {\n  view.applyScrollInsets(cover: view.viewportCover, barChanges: [])\n}\n";
        swift_sources! { out;
            !owner => ["@MainActor func refreshScrollTerms", apply];
            insets.dynamic_padding && !live => ["@MainActor func refreshUnpublishedPadding", apply];
            live => [r#"@MainActor func refreshUnpublishedPadding(_ view: SessionView) {
  guard loadedRoutes(view)?.insets.dynamic_padding == true else { return }
  view.applyScrollInsets(cover: view.viewportCover, barChanges: [])
}
"#];
        }
        out.push_str(&inset_reader("usesScrollPadding", "padding", true));
    }
    let editor = hooks.textarea && !hooks.worker_engine && hooks.native_hints;
    let scroll_policy = viewport && !hooks.canvas && (policy.scroll_policy || universal);
    swift_sources! { out;
        padding && viewport => [r#"@MainActor func stripBacking(_ view: UIView, _ frame: CGRect) -> CGRect {
  (view as? ViewportScroll)?.stripFrame(frame) ?? frame
}
@MainActor func stripClipWidth(_ view: UIView, _ width: CGFloat) -> CGFloat {
  guard let strip = view as? ViewportScroll else { return width }
  return width - strip.stripInsets.left - strip.stripInsets.right
}
"#];
        padding && (viewport || editor) => [r#"@MainActor func scrollPaddingHook(_ view: SessionView, _ revision: UInt64, _ node: UInt32) -> ExactScrollClearance? {
  guard let session = view.session else { return nil }
  var insets = ExactScrollClearance()
  return exact_session_scroll_clearance(session, revision, node, &insets) ? insets : nil
}
"#];
        padding && editor => [r#"@MainActor func creditTextPadding(_ view: SessionView, _ field: UITextView, _ edges: inout UIEdgeInsets) {
  guard let revision = view.snapshot?.header.revision,
    let paid = scrollPaddingHook(view, revision, UInt32(clamping: field.tag))?.credit else { return }
  // Automatic adjustment can switch off when deducting the band makes the text fit.
  let covered = max(paid.top, paid.left, paid.bottom, paid.right) > 0
  let policy: UIScrollView.ContentInsetAdjustmentBehavior = covered ? .always : .automatic
  if field.contentInsetAdjustmentBehavior != policy { field.contentInsetAdjustmentBehavior = policy }
  let adjusted = field.adjustedContentInset
  let own = field.contentInset
  edges.top -= min(CGFloat(paid.top), max(0, adjusted.top - own.top))
  edges.left -= min(CGFloat(paid.left), max(0, adjusted.left - own.left))
  edges.bottom -= min(CGFloat(paid.bottom), max(0, adjusted.bottom - own.bottom))
  edges.right -= min(CGFloat(paid.right), max(0, adjusted.right - own.right))
}
"#];
        scroll_policy => [include_str!("../../../swift/ScrollPolicy.swift")];
        scroll_policy && (policy.scroll_content_inset || universal) => [r#"@MainActor func appliedScrollMarginWidth(_ view: SessionView, _ id: UInt32) -> CGFloat {
  guard let margin = view.scrollInsets.applied[id]?.policy?.content else { return 0 }
  return margin.left + margin.right
}
"#];
    }
    if owner && hooks.scroll {
        let active = match (live_only, live) {
            (false, _) => "true",
            (true, true) => "usesLoadedOwners(view)",
            (true, false) => "readsNativeHierarchy(view)",
        };
        out.push_str(&reader("usesScrollTerms", active));
        out.push_str(r#"@MainActor func refreshScrollTerms(_ view: SessionView, within owner: UIView? = nil) {
  if usesScrollTerms(view) {
    view.applyReportedInsets(within: owner)
  } else if owner == nil && usesScrollPadding(view) {
    view.applyScrollInsets(cover: view.viewportCover, barChanges: [])
  }
}
@MainActor func scrollTermsHook(_ view: SessionView, _ revision: UInt64, _ node: UInt32) -> ExactScrollTerms? {
  guard usesScrollTerms(view), let session = view.session else { return nil }
  var terms = ExactScrollTerms()
  return exact_session_scroll_terms(session, revision, node, &terms) ? terms : nil
}
"#);
    }
    return_if!(!hooks.window_host || !(hooks.modal_sheets || owner));
    out.push_str("@MainActor func sceneContentDidLayoutHook(_ view: SessionView, _ content: UIView, layout: Bool = false) {\n  guard let c = content as? SceneContent else { return }\n");
    out.when(hooks.modal_sheets, "  view.sceneContentDidLayout(c)\n");
    out.when(owner, "  view.scheduleOwnerReport(c, layout: layout)\n");
    out.push_str("}\n");
    out.when(hooks.modal_sheets, "@MainActor func scheduleModalBoundsSyncHook(_ view: SessionView) { view.scheduleModalBoundsSync() }\n");
    let fit: Vec<_> = fitted_routes(&hooks.route_detents).collect();
    if !fit.is_empty() || hooks.live_routes() {
        let fits = |host| {
            if hooks.live_routes() {
                format!("loadedRoutes({host})?.fitted.contains(entry.route) == true")
            } else {
                format!("({fit:?} as [UInt32]).contains(entry.route)")
            }
        };
        if hooks.appearance {
            let fitted = fits("host");
            let paint = hooks.paint_layer();
            let traits = if hooks.colour_scopes {
                "content.traitCollection"
            } else {
                "host.traitCollection"
            };
            out.push_str(include_str!("../../../swift/FitSheet.swift"));
            let _ = writeln!(
                out,
                r#"@MainActor func paintFitSheet(_ host: SessionView, _ id: UInt32) {{
  guard !host.modals.navigation.isEmpty, let entry = host.entryByNode[id],
    entry.modal_group != 0, entry.presentation != ScenePresentation.fullscreen.rawValue, {fitted},
    let content = host.controllers[entry.visit]?.viewIfLoaded,
    let frame = host.snapshot?.node(id)?.frame
  else {{ return }}
  applyFitSheetGround(content, frame, host.{paint} ?? host.views[id]?.layer, traits: {traits})
}}"#
            );
        }
        let fitted = fits("view");
        out.push_str(include_str!("../../../swift/RouteFit.swift"));
        let _ = writeln!(
            out,
            r#"@MainActor func refreshFitOwner(_ view: SessionView, _ id: UInt32) {{
  guard let entry = view.entryByNode[id], entry.modal_group != 0,
    {fitted},
    let nav = view.modals.navigation[entry.modal_group], !nav.isBeingDismissed,
    let page = view.controllers[entry.visit], page.navigationController === nav,
    let sheet = nav.sheetPresentationController,
    let fit = objc_getAssociatedObject(sheet, RouteFit.key) as? RouteFit,
    fit.visit == entry.visit, fit.measure(view, page)
  else {{ return }}
  sheet.invalidateDetents()
}}
@MainActor func refreshFitDetents(_ view: SessionView, _ frames: Set<UInt32>, _ touched: Set<UInt32>) {{
  for nav in view.modals.navigation.values {{
    guard let tag = nav.viewControllers.first?.viewIfLoaded?.tag, let id = UInt32(exactly: tag),
      frames.contains(id) || touched.contains(id) else {{ continue }}
    refreshFitOwner(view, id)
  }}
}}"#
        );
    }
    if owner {
        let active = super::swift(live_only, " && usesLoadedOwners(view)", "");
        writeln!(out, "@MainActor func acceptsOwner(_ view: SessionView, _ route: UInt32) -> Bool {{ route != 0{active} }}").unwrap();
    }
}

fn no_chrome_badges(out: &mut String) {
    out.push_str(
        "@MainActor @inline(__always) func projectChromeBadge(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) {}\n\
         @MainActor @inline(__always) func refreshChromeBadges(_ host: SessionView, _ touched: Set<UInt32>?, _ ancestors: Set<UInt32>?) {}\n",
    );
}

/// Give isolated fold tests the same hooks as a linked app.
pub fn emit_fold_hooks(appearance: bool) -> String {
    let mut out = String::from("import UIKit\n");
    let hooks = super::SwiftHooks {
        fold_env: true,
        typography: true,
        appearance,
        ..Default::default()
    };
    hooks.emit_fold_hooks_body(&mut out);
    hooks.emit_scroll_links(&mut out);
    out
}

impl super::SwiftHooks {
    pub(crate) fn select_chrome_badges(&mut self, chrome: bool, sources: &mut Vec<PathBuf>) {
        self.chrome_badges = chrome && self.appearance;
        if self.chrome_badges {
            sources.push(crate::root().join("apple/swift/ChromeBadge.swift"));
            sources.swift(
                self.owner.inspector && self.window_host,
                "swift/InspectorPaint",
            );
        }
    }

    pub(crate) fn select_chrome_extras(
        &mut self,
        chrome: bool,
        plan: &exact_plan::Plan,
        reloadable: bool,
        sources: &mut Vec<PathBuf>,
    ) {
        self.select_chrome_badges(chrome, sources);
        self.chrome_prominence = chrome
            && self.button
            && self.button_face
            && (reloadable || selection::prominent_header_button(plan));
        self.chrome_readouts = chrome && (reloadable || selection::status_role(plan));
        sources.swift(self.chrome_readouts, "swift/ChromeReadout");
    }

    fn sidebar_lists(&self) -> bool {
        self.grouped_rows
            && self.owner.inspector
            && self.window_host
            && self.route_split
            && self.chrome_badges
    }

    pub(crate) fn select_list_paint(
        &mut self,
        plan: &exact_plan::Plan,
        dynamic: bool,
        sources: &mut Vec<PathBuf>,
    ) {
        self.pinned_headers = self.appearance && (dynamic || selection::pinned_headers(plan));
        self.grouped_rows =
            self.appearance && (dynamic || exact_core_plan::presentation::has_grouped_rows(plan));
        sources.swift(self.pinned_headers, "list-placement/SectionPinning");
        sources.swift(self.pinned_headers, "swift/SectionHeaders");
        if self.grouped_rows {
            sources.push(crate::root().join("apple/swift/GroupedLines.swift"));
            self.delete_rows =
                self.snap && (dynamic || exact_core_plan::presentation::has_grouped_delete(plan));
            sources.swift(self.delete_rows, "swift/DeleteDismissal");
            sources.swift(self.sidebar_lists(), "swift/SidebarList");
        }
    }

    pub(super) fn emit_scroll_base(&self, out: &mut String, scroll: &str) {
        return_if!(!self.appearance);
        if self.grouped_rows {
            out.push_str(
                r#"
nonisolated private let groupedInsets: (row: CGFloat, floor: CGFloat?) = MainActor.assumeIsolated {
  let inset = UITableView(frame: .zero, style: .insetGrouped).separatorInset
  let row = max(inset.left, inset.right)
  // Starting in iOS 27 a collection list consumes the space outside its bounds.
  if #available(iOS 27, *) { return (row, UIView().layoutMargins.left) }
  return (row, nil)
}
nonisolated var groupedSeparatorEnd: CGFloat { groupedInsets.row }
@_cdecl("exact_uikit_grouped_insets")
public func exactUIKitGroupedInsets(
  _ row: UnsafeMutablePointer<Float>, _ floor: UnsafeMutablePointer<Float>
) -> Bool {
  row.pointee = Float(groupedInsets.row)
  guard let local = groupedInsets.floor else { return false }
  floor.pointee = Float(local)
  return true
}
"#,
            );
            // Only a scene with image records can name a list symbol.
            out.push_str(if self.images {
                include_str!("../../../image-pipeline/GroupedSymbol.swift")
            } else {
                "@inline(__always) func groupedSymbol(_ snapshot: Snapshot, _ child: ExactSceneNode) -> Bool { false }\n"
            });
            if !self.sidebar_lists() {
                out.push_str("struct SidebarLists {}\n");
            } else if !self.images {
                out.push_str(
                    r#"extension SessionView {
  @inline(__always) func currentImageSource(_ snapshot: Snapshot, _ id: UInt32) -> String { "" }
}
"#,
                );
            }
        } else {
            out.push_str(r#"struct GroupedLines {
  @inline(__always) func apply(_ host: SessionView, _ snapshot: Snapshot, _ touched: Set<UInt32>, _ ancestors: Set<UInt32>) {}
  @inline(__always) func retire(_ id: UInt32, _ departing: Bool) {}
}
"#);
        }
        if self.gestures && (self.owner.section_reorder || self.owner.reloadable) {
            out.push_str(
                r#"@MainActor func hasReorderGrips(_ scroll: SceneScroll) -> Bool {
  let list: ExactSceneReorder? = scroll.host?.snapshot?.row(UInt32(scroll.tag), .reorder)
  return list?.flags == 1
}
"#,
            );
        }
        let mut base = scroll;
        for (name, selected) in [
            ("DeleteScroll", self.delete_rows),
            ("SectionScroll", self.pinned_headers),
        ] {
            if selected {
                let _ = writeln!(out, "typealias {name}Base = {base}");
                base = name;
            }
        }
        let _ = writeln!(out, "typealias SceneScrollBase = {base}");
        out.when(!self.pinned_headers, "@inline(__always) func applySectionHeaders(_ host: SessionView, _ snapshot: Snapshot, _ owners: Set<UInt32>, _ touched: Set<UInt32>) {}\n");
    }

    fn emit_fold_hooks_body(&self, out: &mut String) {
        let (paint_lookup, paint_layers, capture_layers) = if self.appearance {
            ("host.layers[node]", "frames.compactMap { id in !replaced.contains(id) ? view.layers[id].map { (id, $0) } : nil }", "view.layers")
        } else {
            ("nil", "[]", "[:]")
        };
        let height_policy = if self.transform {
            ", heightPolicy: { id in (view.snapshot?.row(id, .transform) as ExactSceneTransform?).map { ($0.transitions & 16) == 0 && ($0.transitions & 8) != 0 } ?? false }"
        } else {
            ""
        };
        let _ = write!(
            out,
            "@MainActor func prepareFoldHost(_ view: SessionView) {{ FoldHost.ensure(on: view) }}\n\
             @MainActor func sendViewportSample(_ view: SessionView, _ session: UnsafeMutableRawPointer, _ size: CGSize, _ font: Float, _ insets: ExactSafeAreaInsets, _ changed: Bool) -> Int32? {{ FoldHost.ensure(on: view).sendSample(session: session, view: view, size: size, font: font, insets: insets, changed: changed) }}\n\
             @MainActor func engineSplitColumnFrames(_ view: SessionView, activeCols: [UInt32], height: CGFloat) -> [CGRect] {{ FoldHost.columnFrames(session: view.session, activeCols: activeCols, height: height) }}\n\
             @MainActor func settleFoldDisplay(_ view: SessionView) {{ FoldHost.attached(to: view)?.settleDisplayed() }}\n\
             @MainActor func closeFoldHost(_ view: SessionView) {{ FoldHost.detach(from: view) }}\n\
             @MainActor func foldInstantFrame(_ view: SessionView, _ id: UInt32, _ object: UIView, _ target: UIView) -> Bool {{ FoldHost.attached(to: view)?.instantFrame(id, object, target) ?? false }}\n\
             @MainActor func foldFrameView(_ view: SessionView, _ id: UInt32, _ object: UIView, _ apply: () -> Void) {{ if let host = FoldHost.attached(to: view) {{ host.recordViewFrame(id, object, apply) }} else {{ apply() }} }}\n\
             @MainActor func cancelFoldAnimations(_ host: SessionView, _ layer: CALayer, verticalOnly: Bool) {{ FoldHost.attached(to: host)?.cancelFoldAnimations(on: layer, verticalOnly: verticalOnly) }}\n\
             @MainActor func cancelFoldViewAnimations(_ host: SessionView, _ view: UIView) {{ FoldHost.attached(to: host)?.cancelFoldAnimations(on: view.layer, verticalOnly: false) }}\n\
             @MainActor func cancelFoldPaintTree(_ host: SessionView, _ layer: CALayer) {{ FoldHost.attached(to: host)?.cancelPaintTree(layer) }}\n\
             @MainActor func captureFoldPaint(_ view: SessionView, enabled: Bool) {{ FoldHost.attached(to: view)?.capturePaint(for: view, enabled: enabled, views: view.views, layers: {capture_layers}) }}\n\
             @MainActor func applyFoldLayout(_ view: SessionView, enabled: Bool, frames: [UInt32], replaced: Set<UInt32>, layout: () -> Void) {{\n\
               guard let host = FoldHost.attached(to: view) else {{ return layout() }}\n\
               host.applyLayout(view, enabled: enabled, replaced: replaced, layout: layout, viewForNode: {{ view.views[$0] }}{height_policy}) {{\n\
                 {paint_layers}\n\
               }}\n\
             }}\n"
        );
        if self.gestures {
            let _ = write!(
                out,
                "@MainActor func syncFoldGestureDrag(_ session: GestureSessionHost, _ recognizer: ExactGestureBridge, height: CGFloat) {{\n\
                   guard let host = session.sessionView, let node = UInt32(exactly: recognizer.nodeId) else {{ return }}\n\
                   let active = height.isFinite && height >= 0 && (recognizer.state == .began || recognizer.state == .changed)\n\
                   FoldHost.attached(to: host)?.syncVerticalDrag(recognizer: recognizer, node: node, view: recognizer.view, active: active, paint: {paint_lookup})\n\
                 }}\n\
                 @MainActor func cancelFoldGestureHeight(_ session: GestureSessionHost, _ view: UIView, _ paint: CALayer?) {{\n\
                   guard let host = session.sessionView, let fold = FoldHost.attached(to: host) else {{ return }}\n\
                   fold.cancelFoldAnimations(on: view.layer, verticalOnly: true)\n\
                   if let paint {{ fold.cancelFoldAnimations(on: paint, verticalOnly: true) }}\n\
                 }}\n\
                 @MainActor func clearFoldGestureDrag(_ session: GestureSessionHost, _ recognizer: AnyObject) {{\n\
                   guard let host = session.sessionView else {{ return }}\n\
                   FoldHost.attached(to: host)?.syncVerticalDrag(recognizer: recognizer, node: 0, view: nil, active: false, paint: nil)\n\
                 }}\n\
                 @MainActor func syncFoldHeightDrag(_ recognizer: ExactHeightDrag, node: UInt32, view: UIView?, active: Bool) {{\n\
                   guard let host = recognizer.session?.sessionView else {{ return }}\n\
                   FoldHost.attached(to: host)?.syncVerticalDrag(recognizer: recognizer, node: node, view: view, active: active, paint: active ? {paint_lookup} : nil)\n\
                 }}\n"
            );
        }
    }

    pub(super) fn emit_viewport_hooks(&self, out: &mut String) {
        if self.fold_env {
            self.emit_fold_hooks_body(out);
        }
        if self.field || self.fold_env || self.native_views {
            swift_sources! { out;
                self.field && self.scroll && self.viewport => [r#"@MainActor func prepareEditorReveal(_ owner: SessionView, _ scroll: UIScrollView, _ previous: CGFloat?, _ clearance: CGFloat) -> (() -> Void)? {
  KeyboardHost.prepareCaretReveal(in: scroll, owner: owner, previous: previous, clearance: clearance)
}
"#];
                self.keyboard_geometry => [r#"@MainActor func prepareKeyboardHost(_ screen: ScreenController) {
  KeyboardHost.ensure(on: screen) { view in
    guard let session = view.session else { return }
    let result = exact_session_keyboard_settled(session, FoldHost.sampleKeyboardHeight(of: view))
    if result > 0 { view.take() }
    if result < 0 { view.refuse(view.sessionError()) }
  }
}
"#]
                    else "@MainActor @inline(__always) func prepareKeyboardHost(_ screen: ScreenController) { KeyboardHost.ensure(on: screen) }\n";
            }
            out.push_str(
                "@MainActor @inline(__always) func recordKeyboardLayout(_ screen: ScreenController, _ base: CGRect, _ minY: CGFloat?) { KeyboardHost.recordLayout(on: screen, base: base, minY: minY)\n",
            );
            out.when(
                self.owner.keyboard_tracking,
                "  if KeyboardEdges.update(screen.view) { keyboardGuideMoved(screen) }\n",
            );
            out.push_str(
                "}\n\
                 @MainActor @inline(__always) func observedKeyboardOverlap(_ host: UIView) -> CGRect? { KeyboardHost.overlapRect(in: host) }\n\
                 @MainActor @inline(__always) func animatingKeyboardResize(_ view: SessionView) -> Bool { KeyboardHost.animatingResize(view) }\n",
            );
        }
    }
}

pub const SCROLL_EDGE_HOOKS: &str = "\
@MainActor @inline(__always) func scrollEdgeFaceHook(_ view: SessionView, _ id: UInt32) { ScrollEdgeHost.sync(id, on: view) }\n\
@MainActor @inline(__always) func retireScrollEdgeHook(_ view: SessionView, _ id: UInt32, _ child: UIView?, _ departing: Bool) { ScrollEdgeHost.attached(to: view)?.retire(id, child, keepingDisplay: departing) }\n\
@MainActor @inline(__always) func resetRecycledScrollEdge(_ view: SessionView, _ id: UInt32, _ child: UIView) { ScrollEdgeHost.attached(to: view)?.resetRecycled(id, child) }\n\
@MainActor @inline(__always) func closeScrollEdgeHost(_ view: SessionView) { ScrollEdgeHost.detach(from: view) }\n";

pub(crate) fn attach_effect_hosts(
    hooks: &mut super::SwiftHooks,
    plan: &exact_plan::Plan,
    canvas: bool,
    reloadable: bool,
    sources: &mut Vec<PathBuf>,
) {
    let enabled = |uses: fn(&exact_plan::Plan) -> bool| !canvas && (reloadable || uses(plan));
    if enabled(exact_core_plan::uses_text_selection) {
        if reloadable || exact_core_plan::uses_selectable_paragraph(plan) {
            sources.swift(hooks.tier2_text, "selection/MeasuredParagraph");
            let links = reloadable || exact_core_plan::presentation::uses_paragraph_links(plan);
            let file = super::swift(links, "ParagraphLinks", "NoParagraphLinks");
            sources.group(
                "selection",
                &["ParagraphStorage", "SelectableParagraph", file],
            );
        }
        if reloadable || exact_core_plan::uses_selection_group(plan) {
            sources.group("swift", &["TextSelection", "TextSelectionLayout"]);
        }
    }
    if enabled(exact_core_link::plan_uses_gradient) {
        sources.group("gradient", &["NativeGradient", "UIKitGradient"]);
    }
    if reloadable || exact_core_link::plan_uses_border_patterns(plan) {
        sources.push(crate::root().join(BORDER_PATTERNS));
    }
    let accent = enabled(exact_core_link::plan_paints_accent);
    sources.swift(accent, "accent/AccentPaint");
    hooks.box_shadow = enabled(exact_core_link::plan_uses_box_shadow);
    hooks.transform = !canvas && (reloadable || hooks.uses_transform);
    hooks.scroll_edge = enabled(exact_core_link::plan_uses_scroll_edge);
    sources.swift(hooks.box_shadow, "shadow/BoxShadowHost");
    sources.swift(hooks.transform, "transform/TransformHost");
    sources.swift(hooks.transform, "transform/TransitionTiming");
    sources.swift(hooks.scroll_edge, "scroll-edge/ScrollEdgeHost");
}

#[cfg(test)]
#[path = "geometry_tests.rs"]
mod geometry_tests;
