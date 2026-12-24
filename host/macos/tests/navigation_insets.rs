use exact_macos::{
    build::{emit_links, select_for_plan},
    MacosAppConfig,
};
use std::{path::Path, sync::LazyLock};

static NAVIGATION: LazyLock<exact_plan::Plan> = LazyLock::new(|| {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/apple-navigation/app.contract");
    contract::compile_path(&source).unwrap()
});

#[test]
fn macos_trim_selects_styled_measurement_and_ink_overflow() {
    for trim in ["", r#" text-box="trim-end text alphabetic""#] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    text \"Daily goal\"{trim}\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("caption"), true);
        let (_, links) = emit_links(&selected);
        assert_eq!(links.contains("func alphabetic("), !trim.is_empty());
        if !trim.is_empty() {
            assert!(selected.typography && selected.styled_measure);
        }
    }
}

#[test]
fn bitmap_cache_links_only_for_scroll_or_shadow_plans() {
    for (body, expected) in [
        (r#"text "Plain""#, false),
        ("scroll height=80", true),
        (r#"column box-shadow="0 2px 6px black""#, true),
    ] {
        let plan = contract::compile(&format!("component App\n  view\n    {body}\n")).unwrap();
        let cfg = MacosAppConfig::defaults_for("bitmaps");
        let (_, links) = emit_links(&select_for_plan(&plan, &cfg, true));
        assert_eq!(
            links.contains("class MacImageClockCache"),
            expected,
            "{body}"
        );
    }
}

#[test]
fn authored_scroll_positions_select_the_writer_on_both_owners() {
    let positions = contract::compile(include_str!("mail/positions.contract")).unwrap();
    for worker in [true, false] {
        let mut options = MacosAppConfig::defaults_for("positions");
        options.worker_engine = worker;
        let selected = select_for_plan(&positions, &options, true);
        assert_eq!(selected.worker_engine, worker);
        assert!(selected.native_hints);
        let (_, links) = emit_links(&selected);
        assert!(links.contains("revision.scroll_positions"));
        assert!(links.contains("NSMapTable<SceneScrollView, Write>"));
    }
    for axis in ["scrollLeft", "scrollTop"] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    scroll height=120 {axis}=0\n      text \"Row\"\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("zero"), true);
        assert!(selected.native_hints && selected.scroll_positions, "{axis}");
    }
}

#[cfg(target_os = "macos")]
fn vector_sources(full_text: bool) -> String {
    let borders = include_str!("../swift/Borders.swift");
    let text = include_str!("../swift/Text.swift");
    let zoom = include_str!("../swift/PageZoom.swift");
    [
        if full_text {
            borders
        } else {
            &borders[..borders.find("func macPaintMatches").unwrap()]
        },
        if full_text {
            text
        } else {
            &text[text.find("func macViewAppearance").unwrap()..]
        },
        &zoom[zoom.find("@MainActor func macRasterScale(").unwrap()..],
        include_str!("../swift/IdentifiedView.swift"),
        include_str!("../../../apple/vectors/swift/VectorRecord.swift"),
        include_str!("../swift/Vectors.swift"),
    ]
    .join("\n")
}

#[cfg(target_os = "macos")]
#[test]
fn appkit_reuses_unchanged_row_drawing_at_both_scales() {
    let recycle = include_str!("../swift/RowRecycle.swift");
    let cache = &recycle[recycle.find("struct MacTextImageKey").unwrap()..];
    let plan = contract::compile(include_str!("mail/positions.contract")).unwrap();
    let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("rows"), true);
    assert!(selected.worker_engine);
    let (_, links) = emit_links(&selected);
    let base = &links[links.find("typealias MacTextBase =").unwrap()..];
    let stub = &links[links.find("typealias MacTextBox =").unwrap()..];
    let source = [
        &vector_sources(true),
        &stub[..stub.find("\n}").unwrap() + 2],
        include_str!("../swift/DeferredDisplays.swift"),
        include_str!("../swift/BitmapCache.swift"),
        cache,
        &base[..base.find("\n}").unwrap() + 2],
        exact_scene::EXGL_SWIFT,
        include_str!("../../../apple/selection/GlyphLayout.swift"),
        include_str!("../swift/GlyphText.swift"),
        include_str!("RowDrawing.swift"),
        include_str!("RowCacheIdle.swift"),
    ]
    .join("\n");
    let (header, _) = exact_apple_tool::build::scene_headers(false, true, true, true, false, true);
    run_swift(&source, Some(header));
}

#[cfg(target_os = "macos")]
#[test]
fn macos_appkit_idle_layer_memory_and_pixel_parity() {
    run_appkit(&[
        include_str!("../swift/TextBox.swift"),
        include_str!("../swift/ActualSize.swift"),
        include_str!("../swift/IdentifiedView.swift"),
        include_str!("../swift/Borders.swift"),
        include_str!("../swift/Controls.swift"),
        include_str!("../swift/Text.swift"),
        include_str!("../../../apple/vectors/swift/VectorRecord.swift"),
        include_str!("../swift/Vectors.swift"),
        exact_scene::EXGL_SWIFT,
        include_str!("../../../apple/selection/GlyphLayout.swift"),
        include_str!("../swift/GlyphText.swift"),
        include_str!("IdleLayerParity.swift"),
    ]);
}

#[cfg(target_os = "macos")]
#[test]
fn grouped_card_lines_follow_visible_rows_and_author_edges() {
    run_appkit(&[
        include_str!("../swift/GroupedLines.swift"),
        include_str!("GroupedLines.swift"),
    ]);
}

#[cfg(target_os = "macos")]
#[test]
fn appkit_navigation_scroll_keeps_native_range_and_indicator_clearance() {
    // On a logged-in Mac the native wheel implementation can start a
    // tracking loop that needs real input before it returns.
    let scroll = include_str!("../swift/Scroll.swift").replace(
        "final class SceneScrollView: NSScrollView",
        "final class SceneScrollView: RecordingScrollView",
    );
    let plan =
        contract::compile("component App\n  view\n    scroll height=120\n      text \"Row\"\n")
            .unwrap();
    let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("plain"), true);
    let (_, links) = emit_links(&selected);
    let stub = &links[links.find("struct MacDeferredWrites").unwrap()
        ..links.find("struct ScrollPositionWrites").unwrap()];
    let script = &links[links.find("func scriptAppScroll(").unwrap()
        ..links.find("func scriptAppScrollSettle(").unwrap()];
    run_appkit(&[
        script,
        &format!("enum Plain {{\n{stub}\n}}"),
        include_str!("../swift/PageZoom.swift"),
        include_str!("../swift/MacDeferredWrites.swift"),
        include_str!("../swift/Borders.swift").split_once("func macPaintMatches").unwrap().0,
        "enum MacBoxBorder { static func suppress(_ layer: CAShapeLayer) -> CAShapeLayer { layer } }",
        include_str!("../../../apple/list-placement/SwipeRow.swift"),
        include_str!("../swift/Swipe.swift"),
        &scroll,
        include_str!("../swift/GeometryClip.swift"),
        include_str!("../swift/InspectorReader.swift"),
        include_str!("../swift/IdentifiedView.swift"),
        include_str!("../swift/ScrollReports.swift"),
        "typealias ListPlacementRow = ExactSceneScrollPlacement",
        include_str!("../../../apple/list-placement/AppliedPlacement.swift"),
        include_str!("../swift/StripReader.swift"),
        include_str!("../swift/DeferredDisplays.swift"),
        include_str!("../../../apple/list-placement/SectionPinning.swift"),
        include_str!("../swift/SectionHeaders.swift"),
        include_str!("../swift/Reveal.swift"),
        include_str!("../swift/MacRefresh.swift"),
        include_str!("Pull.swift"),
        include_str!("ScrollInsets.swift"),
        include_str!("SheetClearance.swift"),
        include_str!("ZoomScroll.swift"),
        include_str!("ListPlacementRows.swift"),
    ]);
}

#[cfg(target_os = "macos")]
#[test]
fn spring_link_rechecks_the_window_hit_and_presented_destination() {
    run_appkit(&[
        include_str!("../swift/WindowHit.swift"),
        include_str!("../../../apple/swift/LinkOffer.swift"),
        include_str!("../swift/DragLinks.swift"),
        include_str!("../swift/SpringLinks.swift"),
        include_str!("SpringLinkProbe.swift"),
    ]);
}

#[cfg(target_os = "macos")]
#[test]
fn appkit_frame_wakes_follow_the_active_display_link() {
    for worker in [false, true] {
        run_appkit(&[
            &format!("let macCoreOffMain = {worker}"),
            include_str!("../swift/Wake.swift"),
            include_str!("FrameWindow.swift"),
        ]);
    }
}

#[cfg(target_os = "macos")]
fn run_appkit(parts: &[&str]) {
    run_swift(&parts.join("\n"), None);
}

#[cfg(target_os = "macos")]
fn run_swift(source: &str, header: Option<&str>) {
    use std::{fs, process::Command};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("main.swift"), source).unwrap();
    let mut compile = Command::new("xcrun");
    compile.current_dir(dir).args(["swiftc", "main.swift"]);
    if let Some(text) = header {
        fs::write(dir.join("Scene.h"), text).unwrap();
        compile.args(["-import-objc-header", "Scene.h"]);
    }
    assert!(compile.status().unwrap().success());
    assert!(Command::new(dir.join("main")).status().unwrap().success());
}

#[cfg(target_os = "macos")]
#[test]
fn appkit_scroll_geometry_reads_only_changed_ports() {
    run_appkit(&[
        include_str!("../swift/ScrollGeometry.swift"),
        include_str!("ScrollReaders.swift"),
    ]);
}

#[test]
fn adjusted_scroll_reads_link_only_for_scroll_readers() {
    let source = r#"
type Insets = { top: number, right: number, bottom: number, left: number }
type Adjustment = { adjustedContentInset: Insets }
type Box = { available: bool, scroll: Adjustment? }
component App
  resource box = exactGeometry("port") as shape Box
  view
    list id="port" virtualized=true width=200 height=100 estimated-item-height=40
      for i in [1,2,3] key=`row${i}`
        row height=40
          text (box.available ? "ready" : "waiting")
"#;
    for reads in [false, true] {
        let schema = if reads { ", scroll: Adjustment?" } else { "" };
        let plan = contract::compile(&source.replace(", scroll: Adjustment?", schema)).unwrap();
        for worker in [false, true] {
            let mut config = MacosAppConfig::defaults_for("Clip");
            config.worker_engine = worker;
            let selected = select_for_plan(&plan, &config, true);
            assert_eq!(selected.worker_engine, worker);
            assert_eq!(selected.scroll_geometry, reads);
            assert!(!selected.scroll_policy);
            assert!(!selected.viewport);
            let (header, swift) = emit_links(&selected);
            assert_eq!(swift.contains("final class MacScrollGeometry"), reads);
            assert_eq!(swift.contains("class MacGeometryClip:"), reads);
            assert_eq!(
                swift.contains("typealias MacGeometryClip = NSClipView"),
                !reads
            );
            assert_eq!(
                header.contains("exact_worker_next_scroll_geometry"),
                reads && worker
            );
        }
    }
}

#[test]
fn macos_routes_link_no_loaded_route_table_readers() {
    // Only the UIKit route table calls these, and a fixed product leaves out the inset reader.
    let cfg = MacosAppConfig::defaults_for("apple-navigation");
    for release in [false, true] {
        let mode = if release { "release" } else { "debug" };
        let selected = select_for_plan(&NAVIGATION, &cfg, release);
        assert!(selected.router && selected.native_hints, "{mode}");
        let (header, swift) = emit_links(&selected);
        assert!(
            swift.contains("let exact_session_navigation_clearance = "),
            "{mode}"
        );
        for name in ["inset_readers", "sheet_preferences", "route_stops"] {
            assert!(!header.contains(&format!("_{name}(")), "{name} {mode}");
            assert!(
                !swift.contains(&format!("exact_session_{name}")),
                "{name} {mode}"
            );
        }
    }
}

#[test]
fn navigation_scroll_insets_link_only_for_native_viewport_sessions() {
    let cfg = MacosAppConfig::defaults_for("apple-navigation");
    let selected = select_for_plan(&NAVIGATION, &cfg, true);
    let (_, swift) = emit_links(&selected);
    assert!(!swift.contains(include_str!("../swift/PageZoom.swift")));
    assert!(swift.contains("exact_session_navigation_clearance("));
    assert!(swift.contains("row.scroll != 0"));
    assert!(selected.scroll_indicators);
    assert!(swift.contains("macScrollPath(hit).contains(where: macScrollIsLive)"));
    assert!(swift.contains("guard !path.contains(where: macScrollIsLive)"));
    let label = contract::compile("component App\n  view\n    text \"Plain\"\n").unwrap();
    let no_scroll = select_for_plan(&label, &cfg, true);
    assert!(!no_scroll.scroll);
    let links = emit_links(&no_scroll).1;
    assert!(links.contains("func appDefersRestingPointer(_ hit: NSView?) -> Bool { false }"));
    assert!(!links.contains("SceneScrollView"));
    let plain =
        contract::compile("component App\n  view\n    scroll height=120\n      text \"Plain\"\n")
            .unwrap();
    let simple = select_for_plan(&plain, &cfg, true);
    assert!(!simple.scroll_indicators);
    let links = emit_links(&simple).1;
    assert!(!links.contains("ExactSceneScrollPolicy"));
    assert!(!links.contains("ExactSceneScrollPosition"));
    assert!(!links.contains("NSMapTable<SceneScrollView, Write>"));
    let input = include_str!("../swift/Input.swift");
    assert!(input.contains("OutsideOfEventStream, resting: true)"));
    assert!(input.contains("if resting, appDefersRestingPointer(hit) { return }"));
    assert!(!input.contains("SceneScrollView"));
    let scroll = include_str!("../swift/Scroll.swift");
    assert!(!scroll.contains("NSMapTable<SceneScrollView"));
    assert!(!scroll.contains("var deferredWrite"));
    assert!(scroll.contains("var documentCredit: NSEdgeInsets { policyCredit ?? scrollerInsets }"));
    for attr in exact_schema::safe_area::SCROLL_PROPERTIES {
        let (key, value) = match attr {
            exact_schema::PropId::ScrollInsetAdjustment => ("inset-adjustment", "never"),
            exact_schema::PropId::ScrollIndicatorAdjustment => ("indicator-adjustment", "none"),
            exact_schema::PropId::ScrollVerticalIndicatorInsets => {
                ("vertical-indicator-insets", "4px")
            }
            exact_schema::PropId::ScrollHorizontalIndicatorInsets => {
                ("horizontal-indicator-insets", "1px")
            }
            _ => ("content-inset", "-1px 4px"),
        };
        let plan = contract::compile(&format!(
            "component App\n  view\n    scroll height=120 -exact-scroll-{key}=\"{value}\"\n      text \"Row\"\n"
        )).unwrap();
        let with_policy = select_for_plan(&plan, &cfg, true);
        let links = emit_links(&with_policy).1;
        assert!(
            with_policy.native_hints && links.contains("ExactSceneScrollPolicy"),
            "{key}"
        );
    }
    let mut origin = selected;
    origin.origin = true;
    let links = emit_links(&origin).1;
    assert!(links.contains("let queryAppScrollQuiet = exact_origin_view_scroll_quiet"));
    assert!(!links.contains("exact_session_navigation_clearance("));
}

#[test]
fn image_extension_links_data_only_for_inline_rasters() {
    let cfg = MacosAppConfig::defaults_for("apple-images");
    for (source, enabled) in [("symbol:star", false), ("data:image/png;base64,AA==", true)] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    column:
      text "data:image/png;base64,AA=="
      image "{source}"
"#
        ))
        .unwrap();
        let (_, swift) = emit_links(&select_for_plan(&plan, &cfg, true));
        assert_eq!(swift.contains("Data(base64Encoded:"), enabled);
    }
}

#[test]
fn image_extension_links_only_for_authored_edges() {
    let cfg = MacosAppConfig::defaults_for("apple-images");
    let plain = contract::compile("component App\n  view\n    text \"Plain\"\n").unwrap();
    let (_, links) = emit_links(&select_for_plan(&plain, &cfg, true));
    assert!(!links.contains("enum ImagePixels"));
    for edges in ["", " -exact-safe-area-extend=\"top start\""] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    image \"symbol:star\"{edges}\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &cfg, true);
        let (_, swift) = emit_links(&selected);
        assert!(swift.contains("enum ImagePixels"));
        assert_eq!(
            swift.contains("NSBackgroundExtensionView()"),
            !edges.is_empty()
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn image_extension_follows_the_local_title_bar_with_one_bitmap() {
    let mut source = exact_apple_tool::build::image_data_swift(true);
    source.push_str(concat!(
        include_str!("../../../apple/image-pipeline/ExactAppFiles.swift"),
        include_str!("../../../apple/image-pipeline/ImagePixels.swift"),
        include_str!("../swift/ActualSize.swift"),
        include_str!("../swift/IdentifiedView.swift"),
        include_str!("../swift/Borders.swift"),
        include_str!("../swift/Images.swift"),
        include_str!("../../../apple/image-pipeline/ImageEdges.swift"),
        include_str!("ImageEdges.swift"),
        include_str!("images/AppImageFiles.swift"),
        include_str!("../../../apple/swift/ImageLoad.swift"),
        include_str!("../swift/ImageEvents.swift"),
        include_str!("ImageResults.swift"),
    ));
    run_swift(&source, Some(exact_scene_images::C_HEADER));
}

#[cfg(target_os = "macos")]
#[test]
fn route_owner_retry_keeps_the_latest_sample_or_clear_for_the_live_generation() {
    run_appkit(&[
        include_str!("../swift/ActualSize.swift"),
        include_str!("../swift/PlainSheet.swift"),
        include_str!("../swift/RouteOwners.swift"),
        include_str!("RouteOwnerDelivery.swift"),
    ]);
}

#[cfg(target_os = "macos")]
#[test]
fn root_order_stops_at_mounted_views() {
    let placement = include_str!("../swift/Placement.swift");
    let start = placement
        .find("  private func orderedDirectChildren")
        .unwrap();
    let end = placement.rfind('}').unwrap();
    run_appkit(&[
        "import AppKit\nfinal class SessionView: NSView {\n  var views: [UInt32: NSView] = [:]",
        &placement[start..end],
        "}",
        include_str!("RootOrder.swift"),
    ]);
}

static TOOLBAR: LazyLock<String> = LazyLock::new(|| {
    let cfg = MacosAppConfig::defaults_for("apple-navigation");
    let mut selected = select_for_plan(&NAVIGATION, &cfg, true);
    selected.nav_chrome = true;
    selected.route_sheets = false;
    emit_links(&selected).1
});

#[test]
fn navigation_toolbar_filters_passive_items_before_mounting() {
    assert!(TOOLBAR.contains("guard let row = appToolbarChromeRow(snapshot, id)"));
    assert!(TOOLBAR.contains("($0.flags & (1 << 5)) == 0 ? $0 : nil"));
    assert!(TOOLBAR.contains("appToolbarChromeRow(snapshot, id) != nil"));
}

#[cfg(target_os = "macos")]
#[test]
fn appkit_toolbar_chrome_skips_passive_readouts() {
    let links = &*TOOLBAR;
    let start = links.find("func appToolbarChromeRow(").unwrap();
    let end = links[start..]
        .find("func isAppToolbarChromeNode(")
        .and_then(|i| links[start + i..].find("}\n").map(|j| start + i + j + 2))
        .unwrap();
    let helper_fns = &links[start..end];
    let probe = format!(
        r#"import Foundation
enum SceneTable: UInt32 {{ case chromeitem = 1 }}
struct ExactSceneChromeItem {{ var flags: UInt32 }}
final class Snapshot {{
  var items: [UInt32: ExactSceneChromeItem] = [:]
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {{ items[id] as? T }}
}}
{helper_fns}
let snap = Snapshot()
snap.items[1] = ExactSceneChromeItem(flags: 1)
snap.items[2] = ExactSceneChromeItem(flags: 1 | (1 << 5))
snap.items[4] = ExactSceneChromeItem(flags: 1 | (1 << 1))
precondition(appToolbarChromeRow(snap, 1) != nil && isAppToolbarChromeNode(snap, 1), "interactive chrome item must pass")
precondition(appToolbarChromeRow(snap, 2) == nil && !isAppToolbarChromeNode(snap, 2), "passive readout must not pass shared filter")
precondition(appToolbarChromeRow(snap, 3) == nil && !isAppToolbarChromeNode(snap, 3), "missing row must return nil/false")
precondition(appToolbarChromeRow(snap, 4) != nil && isAppToolbarChromeNode(snap, 4), "disabled action remains a toolbar chrome node")
"#
    );
    run_appkit(&[&probe]);
}

#[cfg(target_os = "macos")]
#[test]
fn appkit_bound_vector_shapes_update_layers_and_clear_invalid_paths() {
    let plan = contract::compile(include_str!("bound_vectors.contract")).unwrap();
    let cfg = MacosAppConfig::defaults_for("Icons");
    let selected = select_for_plan(&plan, &cfg, true);
    assert!(selected.vectors && selected.archive_plan.bound_path);
    let (_, links_swift) = emit_links(&selected);
    let vector_links_start = links_swift
        .find("func macVectorStore(")
        .expect("macVectorStore in Links.swift");
    let vector_links_end = links_swift
        .find("func addVectorTouched(")
        .expect("addVectorTouched in Links.swift");
    let vector_links = &links_swift[vector_links_start..vector_links_end];

    use exact_schema::NodeType;
    let site = |kind: NodeType| {
        plan.nodes
            .iter()
            .position(|n| n.node_type == kind as u8)
            .unwrap()
    };
    let inputs = format!(
        r#"let rootSite: UInt32 = {}
let pathSite: UInt32 = {}
let circleSite: UInt32 = {}
let catalogueData = Data({:?})
let wire1 = Data({:?}).base64EncodedString()
let wire2 = Data({:?}).base64EncodedString()
"#,
        site(NodeType::Svg),
        site(NodeType::SvgPath),
        site(NodeType::SvgCircle),
        exact_vector::bake_uikit(&plan).unwrap(),
        exact_vector::lower::path_wire("M0 0 L12 12").unwrap(),
        exact_vector::lower::path_wire("M2 4 L20 18").unwrap(),
    );
    let (scene_h, scene_swift) = exact_apple_tool::build::scene_headers(
        selected.scene_admission,
        selected.archive_plan.catalogue.starts_with("rust-vectors"),
        selected.native_hints,
        selected.typography || selected.archive_plan.images,
        selected.archive_plan.images,
        selected.archive_plan.tier2,
    );
    let source = [
        &vector_sources(false),
        scene_swift,
        vector_links,
        &inputs,
        include_str!("BoundVectors.swift"),
    ]
    .join("\n");
    run_swift(&source, Some(scene_h));
}

#[test]
fn editor_links_only_matching_safe_padding() {
    for (kind, padding, reads) in [
        (
            "textarea",
            "calc(5px + var(--exact-safe-area-inset-bottom))",
            true,
        ),
        ("textarea", "5px", false),
        ("input", "var(--exact-safe-area-inset-bottom)", false),
    ] {
        for worker in [false, true] {
            let mut source = format!(
                r#"component App:
  state rows = range(40)
  view:
    main viewport-fit="cover":
      {kind} aria-label="Note" padding-bottom="{padding}"
"#
            );
            if worker {
                source.push_str(r#"      list id="rows" virtualized=true width=200 height=100 estimated-item-height=40:
        for i in rows key=i:
          row height=40:
            text "Row"
"#);
            }
            let plan = contract::compile(&source).unwrap();
            let mut cfg = MacosAppConfig::defaults_for("Note");
            cfg.worker_engine = worker;
            let selected = select_for_plan(&plan, &cfg, true);
            assert_eq!(selected.worker_engine, worker);
            assert!(!selected.navigation_scroll);
            let (header, swift) = emit_links(&selected);
            assert!(swift.contains("SceneTextFieldCell: NSTextFieldCell"));
            assert!(swift.contains("SceneSecureTextFieldCell: NSSecureTextFieldCell"));
            assert_eq!(
                swift
                    .matches("setAccessibleText(value, using: super.setAccessibilityValue)")
                    .count(),
                2
            );
            assert!(!swift.contains("SceneRecipientCell:"));
            assert_eq!(swift.contains("exact_session_navigation_clearance("), reads);
            assert_eq!(
                header.contains("exact_worker_navigation_clearance("),
                worker && reads
            );
            let mut origin = selected;
            origin.origin = true;
            assert!(!emit_links(&origin)
                .1
                .contains("exact_session_navigation_clearance("));
        }
    }
}

#[test]
fn named_scroll_uses_automatic_insets_without_a_viewport_declaration() {
    let source = r#"
routes nav
  home "/"
component App
  state rows = range(80)
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` navigationBar="auto" TARGET
          list id="rows" virtualized=true width=200 height=100 estimated-item-height=40
            for i in rows key=i
              row height=40
                text `Row ${i}`
"#;
    for named in [false, true] {
        let attr = if named {
            r#"navigationScroll="rows""#
        } else {
            ""
        };
        let plan = contract::compile(&source.replace("TARGET", attr)).unwrap();
        for worker in [false, true] {
            let mut cfg = MacosAppConfig::defaults_for("Rows");
            cfg.worker_engine = worker;
            let selected = select_for_plan(&plan, &cfg, true);
            assert_eq!(selected.worker_engine, worker);
            assert!(!selected.viewport && !selected.native_chain);
            let (header, swift) = emit_links(&selected);
            assert_eq!(swift.contains("exact_session_navigation_clearance("), named);
            assert_eq!(
                header.contains("exact_worker_navigation_clearance("),
                worker && named
            );
        }
    }
}

#[test]
fn seeded_wire_decoders_refuse_truncation_and_bad_magic() {
    let [shadow, truncated, damaged, glyphs, short] = wire_samples();
    assert_eq!(
        exact_scene::shadow::decode_base64_wire(&shadow)
            .unwrap()
            .len(),
        2
    );
    assert!(exact_scene::shadow::decode_base64_wire(&truncated).is_err());
    assert!(exact_scene::shadow::decode_base64_wire(&damaged).is_err());
    assert_eq!(
        exact_scene::exgl::decode_base64(&glyphs)
            .unwrap()
            .source_text,
        "hello 한글 🚀"
    );
    assert!(exact_scene::exgl::decode_base64(&short).is_err());
}

fn wire_samples() -> [String; 5] {
    let shadow_layers = vec![
        exact_scene::shadow::ShadowLayer {
            inset: false,
            offset_x: 2.5,
            offset_y: -4.0,
            blur: 12.0,
            spread: 1.5,
            light_rgba: 0x1122_3380,
            dark_rgba: 0xAABB_CCFF,
        },
        exact_scene::shadow::ShadowLayer {
            inset: true,
            offset_x: 0.0,
            offset_y: 1.0,
            blur: 3.0,
            spread: 0.0,
            light_rgba: 0x0000_0040,
            dark_rgba: 0xFFFF_FF20,
        },
    ];
    let shadow_wire = exact_scene::shadow::encode_base64_wire(&shadow_layers).unwrap();
    let shadow_raw = exact_scene::shadow::encode_bytes(&shadow_layers).unwrap();
    let shadow_trunc = exact_scene::exgl::encode_base64(&shadow_raw[..shadow_raw.len() - 3]);
    let mut bad_magic = shadow_raw.clone();
    bad_magic[0] = b'X';
    let shadow_bad_magic = exact_scene::exgl::encode_base64(&bad_magic);

    let exgl_doc = exact_scene::exgl::ExglDocument {
        version: 3,
        rtl: false,
        source_text: "hello \u{d55c}\u{ae00} \u{1f680}".into(),
        lines: vec![exact_scene::exgl::ExglLine {
            origin_x: 1.5,
            origin_y: 2.0,
            baseline: 14.0,
            used: 48.0,
            height: 20.0,
            runs: vec![exact_scene::exgl::ExglRun {
                face_index: 2,
                size_bits: 14.0f32.to_bits(),
                color_rgba: 0x2233_44FF,
                decorations: exact_scene::exgl::DECO_UNDERLINE,
                glyphs: vec![exact_scene::exgl::ExglGlyph {
                    gid: 42,
                    x: 3.0,
                    y: 4.0,
                    advance: 9.5,
                    source_start: 0,
                    source_end: 5,
                }],
            }],
        }],
    };
    let exgl_raw = exact_scene::exgl::encode_v3(&exgl_doc);
    let exgl_wire = exact_scene::exgl::encode_base64(&exgl_raw);
    let exgl_trunc = exact_scene::exgl::encode_base64(&exgl_raw[..exgl_raw.len() - 4]);

    [
        shadow_wire,
        shadow_trunc,
        shadow_bad_magic,
        exgl_wire,
        exgl_trunc,
    ]
}

#[cfg(target_os = "macos")]
#[test]
fn take_wire_decoders_and_retire_pool_parity() {
    let [shadow_wire, shadow_trunc, shadow_bad_magic, exgl_wire, exgl_trunc] = wire_samples();
    let recycling = include_str!("../swift/ViewRecycling.swift");
    let pool_src = &recycling[recycling.find("struct MacRetirePool").unwrap()..];

    let harness = format!(
        r#"
import AppKit
import Foundation

class SceneBoxView: NSView {{}}
class AppSceneControl: NSView {{}}
class SceneTextView: NSView {{}}

{shadow_swift}
{exgl_swift}
{pool_src}

// 1. ShadowWire direct UnsafeRawBufferPointer decode parity + fail-closed checks.
let shadows = ShadowWire.decode("{shadow_wire}")!
precondition(shadows.count == 2)
precondition(!shadows[0].inset && shadows[0].offsetX == 2.5 && shadows[0].offsetY == -4.0)
precondition(shadows[0].blur == 12.0 && shadows[0].spread == 1.5)
precondition(shadows[0].lightRgba == 0x1122_3380 && shadows[0].darkRgba == 0xAABB_CCFF)
precondition(shadows[1].inset && shadows[1].blur == 3.0 && shadows[1].darkRgba == 0xFFFF_FF20)
precondition(ShadowWire.decode("{shadow_trunc}") == nil, "truncated shadow wire must fail closed")
precondition(ShadowWire.decode("{shadow_bad_magic}") == nil, "bad magic shadow wire must fail closed")
precondition(ShadowWire.decode("") == nil, "empty shadow wire must fail closed")

// 2. ExglWire direct loadUnaligned decode parity (including multibyte UTF-8) + fail-closed checks.
let doc = ExglWire.decodeWire("{exgl_wire}")!
precondition(doc.version == 3 && !doc.isRTL && doc.sourceText == "hello 한글 🚀")
precondition(doc.lines.count == 1 && doc.lines[0].runs.count == 1)
precondition(doc.lines[0].runs[0].faceIndex == 2 && doc.lines[0].runs[0].colorRgba == 0x2233_44FF)
precondition(doc.lines[0].runs[0].glyphs.count == 1 && doc.lines[0].runs[0].glyphs[0] == 42)
precondition(ExglWire.decodeWire("{exgl_trunc}") == nil, "truncated exgl wire must fail closed")

// Claim the last sibling through the fallback, then exhaust the same parent’s stack.
let siblings = (0..<32).map {{ _ in SceneTextView() }}
let parent = NSView()
private var siblingPool = MacRetirePool()
for sibling in siblings {{
  parent.addSubview(sibling)
  precondition(siblingPool.add(sibling))
}}
precondition(siblingPool.take(2, preferredParent: NSView()) === siblings.last)
for sibling in siblings.dropLast().reversed() {{
  precondition(siblingPool.take(2, preferredParent: parent) === sibling)
}}
precondition(siblingPool.take(2, preferredParent: parent) == nil)
siblingPool.detachUnclaimed {{ _, _ in preconditionFailure("detached a claimed sibling") }}

// A new label outside a retiring card cannot break up a reusable card.
let oldList = NSView()
let card = AppSceneControl()
let title = SceneTextView()
let legend = NSView()
let spare = SceneTextView()
oldList.addSubview(card)
card.addSubview(title)
legend.addSubview(spare)
private var pressure = MacRetirePool()
for view in [spare as NSView, title, card] {{ precondition(pressure.add(view)) }}
precondition(pressure.take(2, preferredParent: NSView()) === spare, "unrelated label stole a card title")
precondition(pressure.take(1, preferredParent: oldList) === card)
precondition(pressure.take(2, preferredParent: card) === title)
pressure.detachUnclaimed {{ _, _ in preconditionFailure("detached a claimed card") }}

// When the old cards disappear, their titles remain available to a flat list.
let lastCard = AppSceneControl()
let lastTitle = SceneTextView()
oldList.addSubview(lastCard)
lastCard.addSubview(lastTitle)
private var flat = MacRetirePool()
for view in [lastTitle as NSView, lastCard, title, card] {{ precondition(flat.add(view)) }}
let flatList = NSView()
precondition(flat.take(2, preferredParent: flatList) === lastTitle)
precondition(flat.take(2, preferredParent: flatList) === title)
precondition(flat.take(2, preferredParent: flatList) == nil)

// 3. MacRetirePool same-parent reuse, leaf-only cross-parent cycle guard, and subtree-root detach.
let parentA = NSView()
let parentB = NSView()
let boxA1 = SceneBoxView()
let boxA2 = SceneBoxView()
let childInBoxA2 = SceneTextView()
let textA1 = SceneTextView()
let ctrlA1 = AppSceneControl()
boxA2.addSubview(childInBoxA2)
parentA.addSubview(boxA1)
parentA.addSubview(boxA2)
parentA.addSubview(textA1)
parentA.addSubview(ctrlA1)

private var pool = MacRetirePool()
// Add in reverse order so same-parent pop returns forward document order.
for v in [ctrlA1 as NSView, textA1, childInBoxA2, boxA2, boxA1] {{
  precondition(pool.add(v))
}}
precondition(!pool.add(NSView()), "non-exact NSView must not enter retire pool")
// Same-parent hit returns boxA1 first (document order).
precondition(pool.take(0, preferredParent: parentA) === boxA1)
// Cross-parent fallback for slot 0 must NOT return non-empty container boxA2 (cycle guard).
precondition(pool.take(0, preferredParent: parentB) == nil, "non-empty container must not reuse cross-parent")
// Cross-parent fallback for slot 2 DOES return leaf textA1.
let crossText = pool.take(2, preferredParent: parentB)
precondition(crossText === textA1)
// Unclaimed detach: boxA2 (parent=parentA, not unclaimed) MUST unlink; childInBoxA2 (if unclaimed
// and parent=boxA2 which IS unclaimed) must NOT individually unlink.
var unlinked: [ObjectIdentifier] = []
var keptUnlinked: [ObjectIdentifier] = []
pool.detachUnclaimed {{ view, unlink in
  if unlink {{ unlinked.append(ObjectIdentifier(view)) }} else {{ keptUnlinked.append(ObjectIdentifier(view)) }}
}}
precondition(unlinked.contains(ObjectIdentifier(boxA2)), "unclaimed root boxA2 must unlink from surviving parentA")
precondition(unlinked.contains(ObjectIdentifier(ctrlA1)), "unclaimed ctrlA1 must unlink from surviving parentA")
precondition(keptUnlinked.contains(ObjectIdentifier(childInBoxA2)), "unclaimed child of unclaimed parent skips redundant unlink")
"#,
        shadow_swift = exact_scene::SHADOW_SWIFT,
        exgl_swift = exact_scene::EXGL_SWIFT,
    );
    run_appkit(&[&harness]);
}

#[test]
fn appkit_auxiliary_areas_select_display_updates_without_a_chain_resource() {
    for field in [
        "auxiliaryTopLeftArea",
        "auxiliaryTopRightArea",
        "verticalBarEdge",
    ] {
        let area = field != "verticalBarEdge";
        let ty = if area { "Rect" } else { "string" };
        let plan = contract::compile(&format!(
            r#"
type Rect = {{ width: number }}
type Chrome = {{ {field}: {ty}? }}
type Reading = {{ chrome: Chrome? }}
component App
  resource box = exactGeometry("target") as shape Reading
  view
    column id="target"
      text (match box.chrome {{ case some(c) => "reported", case none => "absent" }})
"#
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("Areas"), true);
        assert_eq!(selected.auxiliary_areas, area);
        assert_eq!(selected.native_chain, area);
        assert_eq!(selected.screen_insets, area);
        let (_, swift) = emit_links(&selected);
        assert_eq!(swift.contains("let readsAuxiliary = true"), area);
    }
}
