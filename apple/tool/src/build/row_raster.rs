use super::{SwiftFiles, SwiftHooks, SwiftSource};
use std::path::{Path, PathBuf};

/// C header declarations for the opt-in `ibex3` app carrier (`exact-apple-session --features ibex-carrier`).
pub(super) const IBEX_CARRIER_C_HEADER: &str = "\
void *exact_ibex_carrier_create(const uint8_t *, size_t, const uint8_t *, size_t);\n\
bool exact_ibex_carrier_call(void *, const uint8_t *, size_t, const uint8_t *, size_t, const uint8_t **, size_t *);\n\
const uint8_t *exact_ibex_carrier_error(void *, size_t *);\n\
void exact_ibex_carrier_free(void *);\n\
void *exact_mac_calls_start(const uint8_t *, size_t, const uint8_t *, size_t, const char *, void *, void (*)(void *, bool), void (*)(void *));\n\
bool exact_mac_calls_pump(void *, void *);\n\
void exact_mac_calls_close(void *);\n";

/// Off-main `CoreEngine` worker C header declarations (`LLP 1250.001`, `P2`, `P9`).
pub const WORKER_ENGINE_C_HEADER: &str = "\
typedef void *(*ExactWorkerCtxCreate)(void);\n\
typedef void (*ExactWorkerCtxDrop)(void *);\n\
typedef void (*ExactWorkerStyledMeasure)(void *, const ExactSceneMeasureRun *, size_t, const ExactSceneMeasureParagraph *, const uint8_t *, size_t, float, ExactSceneMetrics *);\n\
void *exact_worker_create_styled_ctx_inputs(const uint8_t *, size_t, uint64_t, float, float, float, ExactWorkerCtxCreate, ExactWorkerCtxDrop, ExactWorkerStyledMeasure, void *);\n\
void exact_worker_set_wake(void *, void *, void (*)(void *), void (*)(void *));\n";

/// Off-main `CoreEngine` worker Swift lifecycle hooks (`LLP 1250.001`, `P9`).
pub(super) const WORKER_ENGINE_HOOKS: &str = "\
func attachWorkerHost(_ view: SessionView, _ session: UnsafeMutableRawPointer) { WorkerSessionHost.attach(to: view, session: session) }
func closeWorkerHost(_ view: SessionView) { WorkerSessionHost.detach(from: view) }
";

// An explicit environment setting takes precedence over the app manifest.
// Only release device builds opt in by default.
fn enabled(app_dir: &Path, variable: &str, pointer: &str, default: bool) -> bool {
    if let Some(value) = std::env::var_os(variable) {
        return value == "1";
    }
    std::fs::read_to_string(app_dir.join("app.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.pointer(pointer)?.as_bool())
        .unwrap_or(default)
}

impl SwiftHooks {
    /// Returns whether a list, measured button or animated app should run the off-main `CoreEngine` worker (`LLP 1250.001`).
    ///
    /// Automatically enabled on release Core products with lists or button measurements,
    /// keeping `apps/hello` at 0 B delta (P9), unless explicitly disabled via
    /// `EXACT_APPLE_WORKER=0` or `/apple/workerEngine: false` in `app.json`, or when an
    /// unsupported companion feature (`field`, `ibex_carrier`, `tier2`, or `worlds`) would cast
    /// the session handle as `*mut Session<CoreEngine>` instead of `*mut WorkerSession` (`P13`).
    pub(crate) fn worker_engine_enabled(
        &self,
        app_dir: &Path,
        core: bool,
        button_metrics: bool,
        simulator: bool,
    ) -> bool {
        let animated = self.uses_transform && self.clock;
        let unsupported_hints = self.native_hints && !self.uses_transform && !button_metrics;
        core && self.text_styles
            && (self.row_recycle || button_metrics || animated)
            && !self.window_host
            && !unsupported_hints
            && !self.field
            && !self.ibex_carrier
            && !self.tier2_text
            && !self.worlds
            && enabled(
                app_dir,
                "EXACT_APPLE_WORKER",
                "/apple/workerEngine",
                !self.development && !simulator,
            )
    }
}

/// Off-main list-row raster hooks for an opted-in list app (`LLP 1238.000` D4, P9).
/// They outrank `SessionView`'s private generic fallbacks without adding stored properties.
pub(super) const ROW_RASTER_HOOKS: &str = "\
func prepareRowRasterApply(_ view: SessionView, _ snapshot: Snapshot, _ touched: inout Set<UInt32>, _ gates: inout Set<UInt32>, _ geometry: inout [UInt32], _ replaced: inout [UInt32], _ reordered: inout [UInt32], _ moved: inout [UInt32], _ removed: [UInt32]) { RowRasterHost.prepareApply(view, snapshot: snapshot, touched: &touched, gates: &gates, geometry: &geometry, replaced: &replaced, reordered: &reordered, moved: &moved, removed: removed) }
func finishRowRasterApply(_ view: SessionView, _ snapshot: Snapshot) { RowRasterHost.finishApply(view, snapshot: snapshot) }
@MainActor func rowAccessElement(_ view: SessionView, _ node: ExactSceneNode, _ parent: UIView) -> UIAccessibilityElement { RowRasterHost.ensure(on: view).accessElement(node, parent) }
func setRowRasterScrollerActive(_ view: SessionView, _ scrollId: UInt32, _ active: Bool) { RowRasterHost.setScrollerActive(view, scrollId: scrollId, active: active) }
func checkRowRasterPendingScroll(_ view: SessionView, _ scroll: UIScrollView) { RowRasterHost.materializeApproachingRows(view, scroll: scroll) }
func refreshRowRasterTraits(_ view: SessionView) { RowRasterHost.refreshTraits(view) }
func closeRowRasterHost(_ view: SessionView) { RowRasterHost.detach(from: view) }
";

pub(super) fn emit_row_raster_hooks(out: &mut String, hooks: &SwiftHooks) {
    out.push_str(ROW_RASTER_HOOKS);
    if hooks.heading {
        let weight_expr =
            super::swift(hooks.text_styles, "h.weight", "h.weight >= 600 ? 700 : 400");
        out.push_str(
            "func rowRasterHeadingTableMask(_: Snapshot.Type) -> UInt64 { 1 << SceneTable.heading.rawValue }\n\
             func rowRasterHeadingSpec(_ snapshot: Snapshot, _ id: UInt32) -> (size: Float, weight: UInt32)? {\n\
             \x20 guard let h: ExactSceneHeading = snapshot.row(id, .heading) else { return nil }\n\
             \x20 return (h.size, ",
        );
        out.push_str(weight_expr);
        out.push_str(")\n}\n");
    }
    if hooks.typography {
        out.push_str(
            "func rowRasterTextStyle(_ snapshot: Snapshot, _ id: UInt32) -> RowRasterTextStyle? {\n\
             \x20 guard let row: ExactSceneTextStyle = snapshot.row(id, .textstyle) else { return RowRasterTextStyle() }\n\
             \x20 guard row.hyphens != SceneKernelHyphens.auto.rawValue && (row.family <= 2 || row.family == 5 || row.family == 6) && row.spacing == 0 && row.decoration == 0 && row.direction <= 2 && row.whitespace <= 4 else { return nil }\n\
             \x20 let align: UInt8 = row.alignment == 1 ? 4 : (row.alignment == 2 ? 1 : (row.alignment == 3 ? 2 : (row.alignment == 4 ? 3 : 0)))\n\
             \x20 let lines = row.whitespace == 2 ? 1 : row.clamp\n\
             \x20 let ellipsis = lines > 0 && row.overflow == 1\n\
             \x20 let lh = row.line_height_set != 0 ? CGFloat(row.line_height) : nil\n\
             \x20 let rtl = row.direction == 2 || ((snapshot.node(id)?.flags ?? 0) & SceneFlag.layoutRtl != 0)\n\
             \x20 let mono = row.family == 5 || row.family == 6\n\
             \x20 return RowRasterTextStyle(weight: row.weight, italic: row.slant == 1, alignment: align, clamp: lines, ellipsis: ellipsis, tabularNums: row.numeric == 1, lineHeight: lh, rtl: rtl, monospace: mono, whiteSpace: UInt8(row.whitespace))\n\
             }\n",
        );
    } else if hooks.text_styles {
        out.push_str(
            "func rowRasterTextStyle(_ snapshot: Snapshot, _ id: UInt32) -> RowRasterTextStyle? {\n\
             \x20 guard let row: ExactSceneTextStyle = snapshot.row(id, .textstyle) else { return RowRasterTextStyle() }\n\
             \x20 guard row.alignment <= 5 else { return nil }\n\
             \x20 let align: UInt8 = row.alignment == 1 ? 4 : (row.alignment == 2 ? 1 : (row.alignment == 3 ? 2 : (row.alignment == 4 ? 3 : 0)))\n\
             \x20 let rtl = ((snapshot.node(id)?.flags ?? 0) & SceneFlag.layoutRtl) != 0\n\
             \x20 return RowRasterTextStyle(weight: row.weight, alignment: align, rtl: rtl)\n\
             }\n",
        );
    }
    if hooks.images {
        out.push_str(include_str!("../../../row-raster/RowRasterImages.swift"));
        out.push_str(
            "func coordinateImageDecodedBudget(_ view: SessionView, limitBytes: Int) { view.imageLoader.setDecodedLimit(limitBytes) }\n\
             func trimImageDecodedCache(_ view: SessionView, to targetBytes: Int) { view.imageLoader.trimDecodedCache(to: targetBytes) }\n\
             func rowRasterCachedAsset(_ view: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ generation: UInt32, _ rect: CGRect, _ scale: CGFloat) -> (CGImage, RowRasterImageContentMode, CGFloat, CGSize?)? {\n\
             \x20 guard let src: ExactSceneImageSource = snapshot.row(id, .imagesource), src.kind == 0 || src.kind == 1 else { return nil }\n\
             \x20 let name = stringBytes { exact_images_snapshot_source(snapshot.raw, id, $0) }\n\
             \x20 guard !name.isEmpty, rect.width > 0, rect.height > 0 else { return nil }\n\
             \x20 let style: ExactSceneImageStyle? = snapshot.row(id, .imagestyle)\n\
             \x20 guard (style?.tint ?? 0) == 0 else { return nil }\n\
             \x20 let fit = style?.fit ?? 0\n\
             \x20 guard fit <= 3 else { return nil }\n\
             \x20 let pixels = CGSize(width: max(1, ceil(rect.width * scale)), height: max(1, ceil(rect.height * scale)))\n\
             \x20 let loaded: LoadedImage?\n\
             \x20 if src.kind == 1 {\n\
             \x20   loaded = view.imageLoader.cachedAssetLoaded(named: name, pixels: pixels)\n\
             \x20 } else if let url = URL(string: name), let scheme = url.scheme?.lowercased(), scheme == \"http\" || scheme == \"https\" {\n\
             \x20   loaded = view.imageLoader.cachedRemoteLoaded(url: url, pixels: pixels, fit: fit, scale: scale)\n\
             \x20 } else {\n\
             \x20   loaded = nil\n\
             \x20 }\n\
             \x20 guard let loaded, let cg = loaded.image.cgImage else { return nil }\n\
             \x20 let mode: RowRasterImageContentMode = fit == 2 ? .aspectFit : (fit == 3 ? .aspectFill : .fill)\n\
             \x20 let paint: ExactScenePaint? = snapshot.row(id, .paint)\n\
             \x20 let r = paint.map { CGFloat(max(0, $0.top_left_x)) } ?? 0\n\
             \x20 return (cg, mode, r, loaded.natural)\n\
             }\n\
             func rowRasterReportNaturalSize(_ view: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ generation: UInt32, _ natural: CGSize) {\n\
             \x20 guard let src: ExactSceneImageSource = snapshot.row(id, .imagesource) else { return }\n\
             \x20 let name = stringBytes { exact_images_snapshot_source(snapshot.raw, id, $0) }\n\
             \x20 guard !name.isEmpty else { return }\n\
             \x20 view.reportNaturalImageSize(id: id, generation: generation, kind: src.kind, source: name, size: natural)\n\
             }\n\
             func rowRasterPendingAsset(_ view: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ generation: UInt32, _ rect: CGRect, _ scale: CGFloat) -> RowRasterPendingAsset? {\n\
             \x20 guard let src: ExactSceneImageSource = snapshot.row(id, .imagesource), src.kind == 0 || src.kind == 1 else { return nil }\n\
             \x20 let style: ExactSceneImageStyle? = snapshot.row(id, .imagestyle)\n\
             \x20 guard (style?.tint ?? 0) == 0 else { return nil }\n\
             \x20 let fit = style?.fit ?? 0\n\
             \x20 guard fit <= 3 else { return nil }\n\
             \x20 guard rect.width > 0, rect.height > 0 else { return nil }\n\
             \x20 let name = stringBytes { exact_images_snapshot_source(snapshot.raw, id, $0) }\n\
             \x20 guard !name.isEmpty else { return nil }\n\
             \x20 if src.kind == 0 {\n\
             \x20   guard let url = URL(string: name), let scheme = url.scheme?.lowercased(), scheme == \"http\" || scheme == \"https\" else { return nil }\n\
             \x20 }\n\
             \x20 let pixels = CGSize(width: max(1, ceil(rect.width * scale)), height: max(1, ceil(rect.height * scale)))\n\
             \x20 let mode: RowRasterImageContentMode = fit == 2 ? .aspectFit : (fit == 3 ? .aspectFill : .fill)\n\
             \x20 let paint: ExactScenePaint? = snapshot.row(id, .paint)\n\
             \x20 let r = paint.map { CGFloat(max(0, $0.top_left_x)) } ?? 0\n\
             \x20 return RowRasterPendingAsset(nodeId: id, nodeGeneration: generation, kind: src.kind, name: name, pixels: pixels, fit: fit, scale: scale, mode: mode, cornerRadius: r)\n\
             }\n\
             func rowRasterWarmAsset(_ view: SessionView, _ asset: RowRasterPendingAsset, onScreen: Bool, _ done: @escaping (CGImage?) -> Void) -> (NSString, UUID)? {\n\
             \x20 let priority: ImagePriority = onScreen ? .visible : .lookahead\n\
             \x20 let finish: (Result<LoadedImage, Error>) -> Void = { [weak view] result in\n\
             \x20   switch result {\n\
             \x20   case .success(let loaded):\n\
             \x20     view?.reportNaturalImageSize(id: asset.nodeId, generation: asset.nodeGeneration, kind: asset.kind, source: asset.name, size: loaded.natural)\n\
             \x20     done(loaded.image.cgImage)\n\
             \x20   case .failure(let error):\n\
             \x20     let cancelled = (error as? URLError)?.code == .cancelled || (error as NSError).code == NSURLErrorCancelled\n\
             \x20     if !cancelled {\n\
             \x20       view?.reportImageFailure(id: asset.nodeId, generation: asset.nodeGeneration, kind: asset.kind, source: asset.name)\n\
             \x20       NSLog(\"Exact refused image: %@; check the source and response\", error.localizedDescription)\n\
             \x20     }\n\
             \x20   }\n\
             \x20 }\n\
             \x20 if asset.kind == 0, let url = URL(string: asset.name) {\n\
             \x20   return view.imageLoader.loadRemoteForRaster(url, pixels: asset.pixels, fit: asset.fit, scale: asset.scale, priority: priority, done: finish)\n\
             \x20 }\n\
             \x20 return view.imageLoader.loadAsset(asset.name, pixels: asset.pixels, priority: priority, done: finish)\n\
             }\n\
             func rowRasterUpdateAssetPriority(_ view: SessionView, _ key: NSString, _ ticket: UUID, onScreen: Bool) {\n\
             \x20 view.imageLoader.updateRemotePriorityForRaster(key, ticket, to: onScreen ? .visible : .lookahead)\n\
             }\n\
             func rowRasterCancelAsset(_ view: SessionView, _ key: NSString, _ ticket: UUID) {\n\
             \x20 if view.imageLoader.cancelRemoteForRaster(key, ticket) { return }\n\
             \x20 view.imageLoader.cancelAsset(key, ticket)\n\
             }\n",
        );
    }
}

impl SwiftHooks {
    /// Select the bridges and their Swift hosts together (LLP 1238.000 D4).
    pub(crate) fn attach_optional_bridges(
        &mut self,
        app_dir: &Path,
        simulator: bool,
        plan: &exact_plan::Plan,
        reloadable: bool,
        header: &mut String,
        sources: &mut Vec<PathBuf>,
    ) {
        if let Some(pan) = self.layout_pan {
            sources.swift(true, "transform/LayoutPan");
            sources.swift(pan.axis, "transform/AxisLayoutPan");
            sources.swift(pan.selection, "transform/PanSelection");
        }
        header.when(self.ibex_carrier, IBEX_CARRIER_C_HEADER);
        sources.swift(self.ibex_carrier, "native-views/AppWorker");
        sources.swift(self.ibex_carrier, "swift/IbexCarrier");
        header.when(self.app_http, super::super::APP_HTTP_HEADER);
        sources.swift(self.app_http, "native-views/HttpSender");
        header.when(self.gestures, super::GESTURE_BRIDGE_C_HEADER);
        if self.gestures {
            sources.swift(true, "motion/GestureEvents");
            if reloadable || exact_apple_stamp::gesture::needs_reorder(plan) {
                sources.group("motion", &["AppleReorder", "ReorderGesture"]);
            } else {
                sources.swift(true, "motion/NoReorder");
            }
            sources.swift(true, "swift/GestureBridge");
        }
        // Raster rows dispatch a node id without the touch that ended on the button.
        self.row_raster = self.row_recycle
            && !self.press_detail
            && enabled(
                app_dir,
                "EXACT_APPLE_ROW_RASTER",
                "/apple/rowRaster",
                !self.development && !simulator,
            );
        if self.row_raster {
            let root = crate::root();
            sources.extend([
                root.join("apple/row-raster/RowRasterShelf.swift"),
                root.join("apple/row-raster/RowRasterPainter.swift"),
                root.join("apple/row-raster/RasterRowHostView.swift"),
                root.join("apple/row-raster/RowRasterHost.swift"),
            ]);
        }
    }
}

/// Emit `Links.swift` for a list app with or without off-main row raster (`LLP 1238.000` D4).
pub fn emit_row_raster_list_links(row_raster: bool) -> String {
    let mut out = super::launch_hooks(false, false, false, false, false);
    out += "func appLinks(_ openAtCreation: Bool) -> UnsafeMutableRawPointer? { nil }\n";
    out += "func installAppInputs(_ session: UnsafeMutableRawPointer) -> Bool { true }\n";
    out += &super::create_app_session("exact_session_create", "measureText", false);
    let mut hooks = SwiftHooks {
        row_recycle: true,
        row_raster,
        scroll: true,
        ..Default::default()
    };
    hooks.select_menus(&mut out, &mut Vec::new(), false, false, false, false);
    hooks.emit(&mut out);
    out
}

#[cfg(test)]
#[path = "row_raster_tests.rs"]
mod tests;
