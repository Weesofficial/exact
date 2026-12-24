use std::{fs, path::Path};

#[test]
fn macos_1253_incremental_apply_and_o1_key_dispatch_hold() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |rel: &str| fs::read_to_string(manifest_dir.join(rel)).unwrap();
    let applier = read("swift/Applier.swift");
    let placement = read("swift/Placement.swift");
    let recycling = read("swift/ViewRecycling.swift");
    let input = read("swift/Input.swift");
    let session = read("swift/SessionView.swift");
    let links = read("src/links.rs");

    // 1. `O(changed)` incremental apply: no `snapshot.all.filter`, no unconditional `for id in snapshot.all` placement.
    assert!(!applier.contains("snapshot.all.filter { set.contains($0) }"));
    assert!(applier.contains("for id in placementIds {"));
    assert!(applier.contains("touched: Set<UInt32>"));
    assert!(applier.contains("onlyParents: whole ? nil : dirtyParentViews"));
    assert!(applier.contains("includeMacOwners(&set, &placementSet, parent: snapshot.parent,"));
    assert!(applier.contains("placement.insert(aid)"));
    assert!(placement.contains("deferAppScrollOrder(parent, fullDesired)"));
    let order = placement
        .split("private func orderedDirectChildren")
        .nth(1)
        .unwrap();
    let direct = order.split("for id in snapshot.all").next().unwrap();
    assert!(direct.contains("macScrollDocumentNode(parent)"));
    assert!(direct.contains("revision.children.prefix(Int(revision.header.roots))"));
    assert!(recycling.contains("free.insert(ObjectIdentifier(view))"));
    assert!(recycling.contains("v.subviews.isEmpty && free.remove(ObjectIdentifier(v)) != nil"));
    assert!(!read("swift/Dialogs.swift").contains("snapshot.all"));
    assert!(session.contains("\"last_apply_placements\": lastApplyPlacementCount"));
    assert!(session.contains("\"last_apply_reorder_parents\": lastApplyReorderParentCount"));

    // 2. Focus follows scene ancestry. Layout-only listeners participate in document order.
    let keys = read("src/links_optional.rs");
    let tier_skip = applier.find("if tier == .nothing").unwrap();
    assert!(applier.find("syncMacKeyListeners(").unwrap() < tier_skip);
    assert!(keys.contains("for row in revision.nodes where row.flags & SceneFlag.fieldKey"));
    assert!(keys.contains("host.keyListeners.update("));
    assert!(input.contains("for id in keyListeners.order {"));
    assert!(input.contains("current = UInt32(exactly: snapshot.parent(id))"));
    assert!(!input.contains("snapshot.all"));

    // 3. `ExactWindow` tracks `becomeKey` / `resignKey` onto `SessionView.isWindowKey` without blurring focus.
    assert!(input.contains("override func becomeKey()"));
    assert!(input.contains("override func resignKey()"));
    assert!(input.contains("sessionView?.isWindowKey = false"));

    // 4. Both editors take their writing settings from the field row.
    assert!(links.contains("MacWritingSettings(field.fieldHints).apply(to: view)"));
    assert!(links.contains("areaScroll.writingSettings = MacWritingSettings(hints)"));
    assert!(links.contains("substitutionsOff: row.substitutions_off"));
    assert!(links.contains("correctionOff: row.correction_off, spellingOff: row.spelling_off"));

    // 5. Multi-window `MacMainMenuController` & `MacProjectedMenuItem` ownership (`LLP 1253.001` D2).
    let menus = read("swift/Menus.swift");
    let links_opt = read("src/links_optional.rs");
    assert!(menus.contains("struct MacProjectedMenuItem: Equatable"));
    assert!(menus.contains("final class MacMainMenuController"));
    assert!(menus.contains("func setProjectedMenuItems(_ items: [MacProjectedMenuItem])"));
    assert!(input.contains("activateAppWindowMenus(sessionView)"));
    assert!(menus.contains("NSWindow.willCloseNotification"));
    assert!(links_opt.contains("func activateAppWindowMenus(_ host: SessionView)"));
    assert!(menus.contains("NSApplication.willResignActiveNotification"));

    // 6. WebView package AppKit slice, async policy decider, and isolated WKContentWorld height (`LLP 1253.002`).
    let webview = manifest_dir.join("../../modules/packages/webview/swift");
    let webview_swift = fs::read_to_string(webview.join("ExactWebView.swift")).unwrap();
    let embed = fs::read_to_string(webview.join("ExactWebViewEmbed.swift")).unwrap();
    assert!(webview_swift.contains("#elseif canImport(AppKit)"));
    assert!(embed.contains("allowsContentJavaScript: Bool = true"));
    assert!(webview_swift.contains("asyncPolicyDecider:"));
    assert!(webview_swift.contains("WKContentWorld.world(name: \"exact.webview.measure\")"));
}
