use exact_macos::{
    admit::admit_plan,
    build::{emit_links, select_for_plan},
    MacosAppConfig,
};
use std::path::Path;

#[test]
fn page_zoom_selects_only_the_window_that_can_present_it() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello");
    let config = MacosAppConfig::load(&app).unwrap();
    let plan = contract::compile(
        "component App\n  action zoom(n: number)\n    setPageZoom(n)\n  view\n    button press=zoom(1.25)\n      text \"Zoom\"\n",
    ).unwrap();
    admit_plan(&plan, &app, false).unwrap();
    assert!(exact_core_link::admit_ios(&plan, false).is_err());
    assert!(admit_plan(&plan, &app, true)
        .unwrap_err()
        .iter()
        .any(|r| r.key.as_deref() == Some("command.setPageZoom")));
    let selected = select_for_plan(&plan, &config, true);
    assert!(selected.host_commands && selected.window_commands && selected.viewport);
    assert!(!selected.no_std);
    let (_, swift) = emit_links(&selected);
    let projection = include_str!("../../swift/PageZoom.swift");
    assert!(swift.contains(projection));
    let routed = contract::compile(include_str!("../mail/zoom-scroll.contract")).unwrap();
    for worker in [false, true] {
        let mut options = MacosAppConfig::defaults_for("zoom-list");
        options.worker_engine = worker;
        let selected = select_for_plan(&routed, &options, true);
        assert_eq!(selected.worker_engine, worker);
        assert!(emit_links(&selected).1.contains(projection));
    }
    for plain in [
        contract::compile_path(&app.join("app.contract")).unwrap(),
        contract::compile("component App\n  action dim\n    setWindowOpacity(0.75)\n  view\n    button press=dim\n      text \"Dim\"\n").unwrap(),
    ] {
        let (_, swift) = emit_links(&select_for_plan(&plain, &config, true));
        assert!(!swift.contains(projection));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn page_zoom_preserves_the_scroll_anchor_native_geometry_and_window_insets() {
    let cfg = MacosAppConfig::defaults_for("page-zoom");
    let plan = contract::compile("component App\n  view\n    text \"App\"\n").unwrap();
    let mut selected = select_for_plan(&plan, &cfg, true);
    selected.nav_chrome = true;
    selected.native_hints = true;
    selected.multi_window = true;
    selected.page_zoom = true;
    let (_, links) = emit_links(&selected);
    let toolbar = &links[links.find("    let toolbar: NSToolbar?").unwrap()..];
    let toolbar = &toolbar[..toolbar.find("\n}").unwrap()];
    let auxiliary = links
        .split_once("registry.openAuxiliaryWindow(")
        .unwrap()
        .1
        .split_once("size: ")
        .unwrap()
        .1
        .split_once(",\n")
        .unwrap()
        .0;
    let applier = include_str!("../../swift/Applier.swift");
    let placed = include_str!("../../swift/Placement.swift");
    let grid = &placed
        [placed.find("struct PixelGrid").unwrap()..placed.find("extension SessionView {").unwrap()];
    let (document_grid, _) = include_str!("../../swift/DocumentMotion.swift")
        .split_once("@MainActor struct MacDocumentMotion")
        .unwrap();
    let surfaces = applier
        .lines()
        .find(|line| line.contains("let hasSurfaces ="))
        .unwrap();
    let placement = &placed[placed.find("  func placement(").unwrap()
        ..placed
            .find("  @discardableResult\n  func reorderSubviews")
            .unwrap()];
    let route = include_str!("../../swift/RoutePlacement.swift");
    let attach = &route[route.find("  func attachRoute(").unwrap()..];
    let cached = &applier[applier.find("    var parentCache:").unwrap()
        ..applier.find("    var placedCount").unwrap()];
    let snapping = &applier[applier
        .find("      let (targetParent, frame, absOrigin")
        .unwrap()..];
    let snapping = &snapping[..snapping.find("      if !whole").unwrap()];
    // Run the container's placement check up to the point where the factory mounts its child.
    let native = include_str!("../../../../apple/native-views/NativeViewHost.swift");
    let prepare = &native[native.find("  func configure(").unwrap()
        ..native.find("    try mount.configure(").unwrap()];
    // Exercise the native sample before it is rounded to the wire format.
    let sheet = include_str!("../../swift/SheetChain.swift");
    let fields = &sheet[..sheet.find("    @MainActor func submit(").unwrap()];
    let sample = &sheet[sheet.find("  func sample(").unwrap()..];
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("main.swift");
    std::fs::write(&source, [
        include_str!("../../../../apple/selection/TextReplacement.swift"),
        include_str!("../../swift/PageZoom.swift"),
        include_str!("../../swift/PagePopovers.swift"),
        include_str!("../../swift/WindowCommands.swift"),
        include_str!("../../swift/WindowInsets.swift"),
        include_str!("../../swift/GeometryOnly.swift"),
        fields, "  }", sample,
        include_str!("../PageZoom.swift"),
        grid, document_grid, "extension SessionView {", placement, attach,
        "extension SessionView { func appliedFrame(_ id: UInt32, _ snapshot: Snapshot) -> CGRect {",
        "let grid = PixelGrid(scale: textScale); let node = snapshot.node(id)", surfaces, cached, snapping,
        "_ = targetParent", "return snapped", "}", "}",
        "@MainActor func auxiliarySize(_ host: SessionView) -> NSSize {", auxiliary, "}",
        "extension NSWindow { func keepTop(of _: NSRect) {} }",
        "@MainActor func toolbar(_ win: NSWindow, _ th: Toolbar, showBack: Bool) {",
        "let items: [Int] = [], search: Int? = nil", toolbar, "}",
        "extension SceneNativeViewContainer {", prepare, "_ = (generation, deferMount)", "}", "}",
        include_str!("../PageSurfaces.swift"),
    ].join("\n")).unwrap();
    let output = std::process::Command::new("xcrun")
        .arg("swift")
        .arg(source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
