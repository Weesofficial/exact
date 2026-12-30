use std::fs;

use super::{acquire_simulator, compile_tab_bar_host, repo_root, run_on_sim, tab_bar_source};

const TAB_STACK_PROBE_SWIFT: &str = include_str!("TabStackProbe.swift");

#[test]
fn each_ipad_window_reads_its_visible_tab_presentation() {
    let tmp = tempfile::tempdir().unwrap();
    let compile = |src: &str, name: &str| {
        compile_tab_bar_host(
            tmp.path(),
            src,
            super::TAB_SWITCH_PROBE_SWIFT,
            name,
            &["NAVIGATION", "VIEWPORT"],
        )
    };
    let source = super::tab_switch_source();
    let bin = compile(&source, "sidebars");
    let Some(pad) = super::own_simulator::create(std::path::Path::new("xcrun"), "iPad") else {
        eprintln!("no iPad simulator runtime; verified compilation only");
        return;
    };
    let result = run_on_sim(&pad, &bin);
    let output = String::from_utf8_lossy(&result.stdout);
    if output.contains("TAB_SWITCH_SKIPPED") {
        eprintln!("{output}");
        return;
    }
    assert!(
        result.status.success() && output.contains("SIDEBARS_PASSED"),
        "{result:?}"
    );
    let availability = source.replace(
        "!tabs.sidebar.isHidden",
        "({ if #available(iOS 27, *) { return tabs.sidebar.isAvailable }; return true })()",
    );
    let seed = compile(&availability, "available_sidebar");
    let result = run_on_sim(&pad, &seed);
    assert!(
        !result.status.success()
            && String::from_utf8_lossy(&result.stderr)
                .contains("hidden sidebar still shows groups"),
        "{result:?}"
    );
}

#[test]
fn realized_tab_stacks_stay_attached_and_lazy_tabs_defer_selection() {
    let tab_src = tab_bar_source();
    let tmp = tempfile::tempdir().unwrap();
    let compile = |src: &str, name: &str| {
        compile_tab_bar_host(
            tmp.path(),
            src,
            TAB_STACK_PROBE_SWIFT,
            name,
            &["NAVIGATION", "NATIVE_HINTS"],
        )
    };
    let bin = compile(&tab_src, "tab_stack");
    let seeds = [
        (
            "drops-reselection",
            "if index == selectedTabIndex, dragRests(self)",
            "if index == selectedTabIndex",
            "reselecting Search must send one press to the router",
        ),
        (
            "uses-inert",
            "snapshot.acceptsTarget(node.node, generation: node.generation),",
            "!snapshot.inert(node.node),",
            "realized tab must allow direct UIKit selection",
        ),
        (
            "row-guard-before-owner",
            "guard outlet == outletNode, let session = sessionView, let scene = session.snapshot,\n        entries.allSatisfy({ $0.presented_stack != 0 })",
            "guard outlet == outletNode, let session = sessionView, let scene = session.snapshot,\n        let bar: ExactSceneTabBar = scene.row(barNode, .tabbar), bar.outlet == outlet,\n        entries.allSatisfy({ $0.presented_stack != 0 })",
            "collapsing 2-tab to 1-tab while selecting B must switch outlet to B's existing navB even without a bar row",
        ),
        (
            "ignores-owner-nav",
            "guard let ownerNav = slot.children.first as? UINavigationController,",
            "guard false, let ownerNav = slot.children.first as? UINavigationController,",
            "hiding A while selecting B must switch outlet to B's existing navB before presentEntries",
        ),
        (
            "allows-lazy",
            "nav.viewControllers.allSatisfy({ vc in session.controllers.values.contains { $0 === vc } })\n      else { return false }",
            "nav.viewControllers.allSatisfy({ vc in session.controllers.values.contains { $0 === vc } })\n      else { return true }",
            "lazy tab must defer UIKit selection until its stack exists",
        ),
        (
            "ignores-ack",
            "session.acknowledgement == nil,",
            "",
            "unacknowledged turn must defer direct UIKit selection",
        ),
        (
            "ignores-retired",
            "nav.viewControllers.allSatisfy({ vc in session.controllers.values.contains { $0 === vc } })",
            "true",
            "retired controller in inactive slot must defer UIKit selection",
        ),
        (
            "keeps-split-nav",
            "if session.splitColumnCount(outlet) > 1, let outgoing = self.adoptedNav {",
            "if false && session.splitColumnCount(outlet) > 1, let outgoing = self.adoptedNav {",
            "leaving multi-column tab must detach its narrow split nav from slot1",
        ),
        (
            "skips-prepare",
            "if let slot, adoptedNav?.parent === slot { return }",
            "return;",
            "tab 1 must receive its own UINavigationController",
        ),
        (
            "leaks-inactive",
            "detachInactiveSlotNavs(except: nil)",
            "let _ = adoptedNav",
            "teardown must detach inactive nav1 and clear its delegate",
        ),
    ];
    let seeded: Vec<_> = seeds
        .iter()
        .map(|(n, old, new, fail)| {
            let src = tab_src.replacen(old, new, 1);
            assert_ne!(src, tab_src, "seed {n}: anchor missing");
            (*n, compile(&src, &format!("tab_stack_{n}")), *fail)
        })
        .collect();
    let Some(sim) = acquire_simulator() else {
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    if stdout.contains("TAB_STACK_SKIPPED") {
        return;
    }
    assert!(
        res.status.success() && stdout.contains("TAB_STACK_PASSED"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&res.stderr)
    );
    for (name, bin, failure) in seeded {
        let res = run_on_sim(&sim, &bin);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success() && stderr.contains(failure),
            "seed {name}: {stderr}"
        );
    }
}

const TAB_TITLE_PROBE_SWIFT: &str = r##"
import UIKit

@main
@MainActor
struct TabTitleMain {
  static func main() {
    let window = UIWindow(frame: UIScreen.main.bounds)
    let session = SessionView(frame: window.bounds)
    window.addSubview(session)
    window.isHidden = false
    var failures: [String] = []
    func check(_ ok: Bool, _ message: String) { if !ok { failures.append(message) } }

    let snap = Snapshot()
    snap.all = [1, 10, 2, 3, 4]
    snap.parents = [1: -1, 10: 1, 2: 1, 3: 2, 4: 2]
    snap.kids = [1: [10, 2], 2: [3, 4]]
    snap.tabBarRow = ExactSceneTabBar(node: 2, outlet: 10, selected_index: 0, hidden: 0, accessory: 0)
    snap.itemRows[3] = ExactSceneTabBarItem(node: 3, bar: 2, ordinal: 0, flags: 1)
    snap.itemRows[4] = ExactSceneTabBarItem(node: 4, bar: 2, ordinal: 1, flags: 1 << 3)
    snap.sideTexts.texts[3] = "4:Home10:house.fill0:"
    snap.sideTexts.texts[4] = "7:Profile6:person0:"
    session.snapshot = snap
    session.syncTabBarHost()
    guard let tbc = session.subviews.compactMap({ $0.next as? UITabBarController }).first else {
      fputs("FAIL: missing tab controller\n", stderr)
      exit(2)
    }
    func verify(_ phase: String, _ name: String, title: String = "", image: Bool = true) {
      let face: (title: String, image: UIImage?, label: String?)
      if #available(iOS 18.0, *) {
        guard tbc.tabs.count == 2 else {
          failures.append("\(phase): missing tabs")
          return
        }
        check(tbc.tabs[0].title == "Home", "\(phase): lost Home title")
        let tab = tbc.tabs[1]
        face = (tab.title, tab.image, tab.accessibilityLabel)
      } else {
        guard let items = tbc.tabBar.items, items.count == 2 else {
          failures.append("\(phase): missing items")
          return
        }
        check(items[0].title == "Home", "\(phase): lost Home title")
        let item = items[1]
        face = (item.title ?? "", item.image, item.accessibilityLabel)
      }
      check(face.title == title, "\(phase): title was '\(face.title)'")
      check((face.image != nil) == image, "\(phase): unexpected image presence")
      check(face.label == name, "\(phase): accessibility label was '\(face.label ?? "nil")'")
    }

    verify("built", "Profile")
    snap.sideTexts.texts[4] = "7:Account6:person0:"
    session.syncTabBarHost()
    verify("updated", "Account")
    snap.itemRows[4]?.flags = 0
    session.syncTabBarHost()
    verify("text added", "Account", title: "Account")
    let kept = tbc.viewControllers
    for name in ["Account of Sam", "Account of Kim"] {
      snap.names[4] = name
      session.syncTabBarHost()
      verify("labelled", name, title: "Account")
    }
    check(tbc.viewControllers == kept, "a label replaced the pages")
    snap.names[4] = nil
    session.syncTabBarHost()
    verify("label removed", "Account", title: "Account")
    snap.itemRows[4]?.flags = 1 << 3
    session.syncTabBarHost()
    verify("text removed", "Account")
    snap.sideTexts.texts[4] = "7:Account18:assets/missing.png0:"
    session.syncTabBarHost()
    verify("missing icon", "Account", title: "Account", image: false)
    snap.sideTexts.texts[4] = "7:Account6:person0:"
    session.syncTabBarHost()
    verify("restored icon", "Account")
    if #available(iOS 18.0, *) {
      snap.itemRows[4]?.flags = (1 << 3) | (1 << 2)
      session.syncTabBarHost()
      check(tbc.tabs.last is UISearchTab, "missing search tab")
      verify("search", "Account")
    }

    let loader = session.imageLoader
    let pad = tbc.traitCollection.userInterfaceIdiom == .pad
    if #available(iOS 17.0, *) { tbc.traitOverrides.horizontalSizeClass = .regular }
    loader.points = pad && tbc.traitCollection.horizontalSizeClass == .regular ? 17 : 23
    for source in [
      "https://xn--9ca.example/a.png", "https://a-b.example:443/~a_b-9?q",
      "https://example.org/%C3%A9", "https://example.org/a%2Eb?%41",
      "https://example.org/a", "https://example.org/%61",
      "https://example.org/u/1?v=4&s=64", "https://example.org/!$&'()*+,;=:@/a?/b?c=d+e@f",
    ] {
      let spelling = URL(string: source)?.absoluteString
      check(spelling?.utf8.elementsEqual(source.utf8) == true, "URL changed: \(source)")
    }
    for source in [
      "https://-é.example/avatar.png", "https://a..é/avatar.png",
      "https://é.example/a.png", "https://example.org/é",
    ] {
      let spelling = URL(string: source)?.absoluteString
      check(spelling?.utf8.elementsEqual(source.utf8) != true, "unexpected round trip: \(source)")
    }
    let photo = TabImageLoader.Picture(
      image: UIGraphicsImageRenderer(size: CGSize(width: 48, height: 24)).image { context in
        UIColor.red.setFill()
        context.fill(CGRect(x: 10, y: 0, width: 28, height: 24))
      })
    snap.kids[4] = [5]
    snap.names[4] = "Your profile"
    snap.itemRows[4]?.flags = 2
    func show(_ path: String, radius: CGFloat = 14) {
      let source = "https://example.org/" + path
      snap.sideTexts.texts[4] = "2:Me\(source.utf8.count):\(source)0:"
      snap.photos[5] = radius
      session.syncTabBarHost()
    }
    func icon(_ index: Int) -> UIImage? {
      if #available(iOS 18.0, *) { return tbc.tabs[index].image }
      return tbc.tabBar.items?[index].image
    }
    func cornerAlpha(_ index: Int, inset: CGFloat = 0) -> UInt8? {
      guard let image = icon(index), let cg = image.cgImage else { return nil }
      check(image.renderingMode == .alwaysOriginal, "the photo must keep its colours")
      let ctx = CGContext(
        data: nil, width: cg.width, height: cg.height, bitsPerComponent: 8,
        bytesPerRow: cg.width, space: nil,
        bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.alphaOnly.rawValue))!
      ctx.draw(cg, in: CGRect(x: 0, y: 0, width: cg.width, height: cg.height))
      let alpha = ctx.data!.assumingMemoryBound(to: UInt8.self)
      check(alpha[cg.width * (cg.height / 2) + cg.width / 8] == 255, "centre crop must fill the slot")
      return alpha[Int(inset * image.scale)]
    }

    show("old")
    verify("pending", "Your profile", title: "Me")
    let old = loader.loads.last!
    show("new")
    check(loader.cancelled == [old.ticket], "replace the old request")
    loader.loads.last!.done(.success(photo))
    old.done(.failure(URLError(.cancelled)))
    verify("loaded", "Your profile", title: "Me")
    (snap.names[4], snap.contents[4]) = (nil, "Me3")
    session.syncTabBarHost()
    verify("unlabelled", "Me", title: "Me")
    snap.names[4] = "Your profile"
    session.syncTabBarHost()
    check(cornerAlpha(1) == 0, "round avatar needs a clear corner")
    loader.cached = photo
    snap.sideTexts.texts[3] = "4:Home23:https://example.org/new0:"
    snap.kids[3] = [6]
    snap.photos[6] = 0
    session.syncTabBarHost()
    check(cornerAlpha(0) == 255 && cornerAlpha(1) == 0, "two crops of the same photo")
    show("new", radius: 4)
    check(cornerAlpha(1) == 0 && (cornerAlpha(1, inset: 5) ?? 0) > 200, "small radius")
    show("new", radius: 0)
    check(cornerAlpha(1) == 255 && loader.loads.count == 3, "recrop without reloading")
    loader.cached = nil
    show("failure")
    loader.loads.last!.done(.failure(URLError(.badServerResponse)))
    verify("failed", "Your profile", title: "Me")
    show("first")
    let first = loader.loads.last!
    snap.photos[5] = nil
    snap.sideTexts.texts[4] = "2:Me6:person0:"
    session.syncTabBarHost()
    show("second")
    let last = loader.loads.last!
    first.done(.success(photo))
    check(icon(1)?.isSymbolImage == true, "sign-out must retire the previous avatar")
    check(session.results == [true, true, false], "one event per completed source")
    show("first")
    last.done(.success(photo))
    check(icon(1)?.isSymbolImage == true, "replaced request painted")
    let stale = loader.loads.last!
    show("second")
    show("first")
    stale.done(.success(photo))
    check(icon(1)?.isSymbolImage == true, "A to B to A must retire the first A")
    let pending = loader.loads.last!
    snap.generation += 1
    session.syncTabBarHost()
    pending.done(.success(photo))
    check(icon(1)?.isSymbolImage == true, "remount must retire the old generation")
    loader.loads.last!.done(.success(photo))
    check(cornerAlpha(1) == 0, "remounted photo")
    snap.photos[5] = nil
    session.syncTabBarHost()
    check(icon(1)?.cgImage == nil, "symbol named like the URL retained the photo")

    func replaceWithInvalid(_ source: String, removingMiddle: Bool) {
      if removingMiddle {
        snap.itemRows[7] = ExactSceneTabBarItem(node: 7, bar: 2, ordinal: 1, flags: 0)
        snap.itemRows[4]?.ordinal = 2
        snap.kids[2] = [3, 7, 4]
        snap.sideTexts.texts[7] = "3:Map3:map0:"
      }
      show(removingMiddle ? "last.png" : "alice.png")
      let alice = loader.loads.last!
      snap.kids[2] = [3, 4]
      snap.itemRows[4]?.ordinal = 1
      snap.sideTexts.texts[4] = "2:Me\(source.utf8.count):\(source)0:"
      session.syncTabBarHost()
      check(loader.cancelled.contains(alice.ticket), "retire before URL conversion")
      let events = session.results.count
      alice.done(.success(photo))
      check(icon(1)?.isSymbolImage == true && session.results.count == events, "late photo painted")
    }
    replaceWithInvalid("https://-é.example/avatar.png", removingMiddle: false)
    replaceWithInvalid("https://a..é/avatar.png", removingMiddle: true)
    show("alice.png")
    let removed = loader.loads.last!
    snap.kids[2] = [3, 7]
    session.syncTabBarHost()
    snap.kids[2] = [3, 4]
    session.syncTabBarHost()
    removed.done(.success(photo))
    check(icon(1)?.isSymbolImage == true, "remove and re-add must retire the old request")
    loader.loads.last!.done(.success(photo))
    if #available(iOS 17.0, *), pad {
      check(icon(1)?.size.width == 17, "regular pad slot")
      loader.cached = photo
      loader.points = 23
      tbc.traitOverrides.horizontalSizeClass = .compact
      session.layoutTabBarHost()
      check(icon(1)?.size.width == 23, "compact pad slot")
      loader.points = 17
      tbc.traitOverrides.horizontalSizeClass = .regular
      session.layoutTabBarHost()
      check(icon(1)?.size.width == 17, "restored regular pad slot")
      loader.cached = nil
    }
    show("moving")
    let moving = loader.loads.last!
    snap.itemRows[4]?.ordinal = 2
    snap.kids[2] = [3, 7, 4]
    session.syncTabBarHost()
    moving.done(.success(photo))
    check(cornerAlpha(2) == 0 && icon(1)?.isSymbolImage == true, "photo must follow its item")
    show("detach")
    let detached = loader.loads.last!
    let before = loader.cancelled
    session.detachTabBarHost()
    detached.done(.success(photo))
    check(loader.cancelled == before + [detached.ticket], "detach must cancel only active loads")
    window.isHidden = true
    if failures.isEmpty {
      print("TAB_TITLE_PASSED")
      exit(0)
    }
    for failure in failures { fputs("FAIL: \(failure)\n", stderr) }
    exit(2)
  }
}
"##;

#[test]
fn an_untitled_tab_shows_its_icon_and_speaks_its_label() {
    let tab_src = tab_bar_source()
        + &fs::read_to_string(repo_root().join("apple/tabs/TabPhotos.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let compile = |src: &str, name: &str| {
        let flags = &["REMOTE_TAB_ICONS"];
        compile_tab_bar_host(tmp.path(), src, TAB_TITLE_PROBE_SWIFT, name, flags)
    };
    let bin = compile(&tab_src, "tab_title");
    let seeds = [
        (
            "skips-retirement-on-invalid-url",
            "        cancelIcon(id, restoring: session)",
            r#"        if items.contains(where: {
          guard case .remote(let next) = $0.symbol else { return false }
          return next.id == id && URL(string: next.source) == nil
        }) { continue }
        cancelIcon(id, restoring: session)"#,
            "retire before URL conversion",
        ),
        (
            "keeps-detached-load",
            "sessionView?.imageLoader.cancel(load.url, ticket)",
            "_ = ticket",
            "detach must cancel only active loads",
        ),
        (
            "drops-crop",
            "corners: load.corners",
            "corners: []",
            "round avatar needs a clear corner",
        ),
        (
            "shows-label",
            "untitled && image != nil ? \"\" : title",
            "title",
            "built: title was 'Profile'",
        ),
        (
            "blank-tab",
            "untitled && image != nil ? \"\" : title",
            "untitled ? \"\" : title",
            "missing icon: title was ''",
        ),
        (
            "keeps-spoken-label",
            "if prev.label != spec.label {",
            "if false {",
            "updated: accessibility label was 'Profile'",
        ),
        (
            "speaks-title",
            "label: label.isEmpty ? title : label",
            "label: title",
            "labelled: accessibility label was 'Account'",
        ),
        (
            "speaks-badge",
            "authored == nil ? \"\" : snapshot.name(cid)",
            "snapshot.name(cid)",
            "unlabelled: accessibility label was 'Me3'",
        ),
    ];
    let seeded: Vec<_> = seeds
        .iter()
        .map(|(n, old, new, fail)| {
            let src = tab_src.replace(old, new);
            assert_ne!(src, tab_src, "seed {n}: anchor missing");
            (*n, compile(&src, &format!("tab_title_{n}")), *fail)
        })
        .collect();
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    assert!(
        res.status.success() && stdout.contains("TAB_TITLE_PASSED"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&res.stderr)
    );
    for (name, bin, failure) in seeded {
        let res = run_on_sim(&sim, &bin);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success() && stderr.contains(failure),
            "seed {name}: {stderr}"
        );
    }
}

#[test]
fn tab_layout_builds_without_owner_viewports() {
    let tmp = tempfile::tempdir().unwrap();
    let stubs = tmp.path().join("Stubs.swift");
    let source = include_str!("TabBarHostStubs.swift").replace(
        "func usesOwnerViewport(_: SessionView) -> Bool { ownerViewport }",
        "",
    );
    assert!(!source.contains("usesOwnerViewport"));
    fs::write(&stubs, source).unwrap();
    let sdk = super::sim_sdk();
    let target = super::sim_target();
    for viewport in [false, true] {
        let mut command = std::process::Command::new("xcrun");
        command.current_dir(repo_root().join("apple/tabs")).args([
            "swiftc",
            "-typecheck",
            "-sdk",
            &sdk,
            "-target",
            &target,
            "-D",
            "NAVIGATION",
            "-D",
            "NATIVE_HINTS",
        ]);
        if viewport {
            command.args(["-D", "VIEWPORT"]);
        }
        let result = command
            .args([
                "TabBarHost.swift",
                "TabBarLayout.swift",
                "TabAccessory.swift",
            ])
            .arg(&stubs)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

#[test]
fn a_docked_keyboard_covers_the_tab_bar_and_shortens_its_pages() {
    let tab_src = tab_bar_source();
    let tmp = tempfile::tempdir().unwrap();
    let compile = |src: &str, name: &str| {
        compile_tab_bar_host(
            tmp.path(),
            src,
            include_str!("TabKeyboard.swift"),
            name,
            &["NAVIGATION", "NATIVE_HINTS", "VIEWPORT"],
        )
    };
    let bin = compile(&tab_src, "tab_keyboard");
    let seeds = [
        (
            "lowers-fixed-box",
            "room.size.height += lift",
            "room.size.height += keyboard",
            "cover: the tab list ends at",
        ),
        (
            "open-keyboard",
            "room.size.height += lift",
            "room.size.height += listBox == nil ? 0 : lift",
            "mounted with a keyboard the list ends at",
        ),
        (
            "stale-bottom",
            "room.size.height += lift",
            "room.size.height += min(keyboard, max(0, (listBox?.maxY ?? box.maxY) - box.maxY))",
            "the moved list ends at",
        ),
        (
            "painted-root",
            "mountParent = routeSibling == nil ? mountTarget : outletParent",
            "mountParent = mountTarget",
            "inside a painted root the tabs end at",
        ),
        (
            "clips-keyboard",
            "if outer.covered > 0,",
            "if false,",
            "inside a keyboard clip the tabs end at",
        ),
        (
            "counts-full-keyboard",
            "return (frame, covered)",
            "return (frame, outer.covered)",
            "at a fixed clip the page ends at",
        ),
        (
            "lifts-bar",
            "guard let root = session.superview, let top",
            "guard false, let root = session.superview, let top",
            "inset: behind the keyboard the bar ends at",
        ),
        (
            "ignores-cover",
            "if session.viewportCover || usesOwnerViewport(session) { area",
            "if usesOwnerViewport(session) { area",
            "cover: behind the keyboard the bar ends at",
        ),
        (
            "ignores-owners",
            "if session.viewportCover || usesOwnerViewport(session) { area",
            "if session.viewportCover { area",
            "owners: behind the keyboard the bar ends at",
        ),
        (
            "moves-inner-tabs",
            "fills ? cover : 0",
            "cover",
            "the inner tabs end at",
        ),
        (
            "resizes-with-session",
            "tbc.view.autoresizingMask = []",
            "",
            "times the keyboard resized the tabs",
        ),
        (
            "waits-for-mount",
            "filledHeight.map { matches(frame.height, $0) } == true",
            "false",
            "before the mount the page is",
        ),
        (
            "waits-during-drag",
            "(cover > 0 || underKeyboard > 0)",
            "UIView.inheritedAnimationDuration > 0 && (cover > 0 || underKeyboard > 0)",
            "during a drag the tabs end at",
        ),
        (
            "stretches-on-sync",
            "fitPage(nav.view, in: container.view)\n      }\n      adoptedNav",
            "nav.view.frame = container.view.bounds\n      }\n      adoptedNav",
            "times a sync resized the page",
        ),
        (
            "forgets-hidden-tabs",
            "for slot in slotControllers where slot !== adoptedNav?.parent {",
            "for slot in slotControllers where slot === adoptedNav?.parent {",
            "beside a page a hidden tab gives up",
        ),
        (
            "forgets-tabs-beside-columns",
            "for slot in slotControllers where slot !== adoptedNav?.parent {",
            "for slot in slotControllers\n        where slot !== adoptedNav?.parent && session.splitColumnCount(outletNode) < 2 {",
            "beside columns a hidden tab gives up",
        ),
        (
            "uses-launch-size",
            "for slot in slotControllers where slot !== adoptedNav?.parent {",
            "for slot in slotControllers {",
            "the incoming stack measures",
        ),
        (
            "skips-outgoing-page",
            "for slot in slotControllers where slot !== adoptedNav?.parent {",
            "for slot in slotControllers where slot !== container && slot !== adoptedNav?.parent {",
            "before selection the old page ends at",
        ),
        (
            "widens-column",
            "for slot in slotControllers where slot !== adoptedNav?.parent {",
            "for slot in slotControllers where slot !== container {",
            "before its tab is selected a column is as wide as",
        ),
        (
            "covers-first-visit",
            "fitPage(nav.view, in: slot.view)",
            "nav.view.frame = slot.view.bounds",
            "a first visit gives up",
        ),
        (
            "covers-page",
            "max(0, frame.height - covered)",
            "frame.height",
            "above the keyboard the page ends at",
        ),
        (
            "animates-hidden-tabs",
            "if page.window != nil {",
            "if true {",
            "animations that move a hidden tab",
        ),
        (
            "omits-tab-clearance",
            "whole.size.height += max(0, slot.bounds.maxY",
            "whole.size.height += 0 * max(0, slot.bounds.maxY",
            "with a route toolbar the content ends at",
        ),
        (
            "counts-keyboard-twice",
            "slot.bounds.maxY - underKeyboard - nav.view.frame.maxY",
            "slot.bounds.maxY - nav.view.frame.maxY",
            "with a route toolbar the content ends at",
        ),
        (
            "covers-columns",
            "whole.size.height -= underKeyboard",
            "whole.size.height -= 0",
            "owners: above the keyboard the columns end at",
        ),
    ];
    let seeded: Vec<_> = seeds
        .iter()
        .map(|(n, old, new, fail)| {
            let src = tab_src.replacen(old, new, 1);
            assert_ne!(src, tab_src, "seed {n}: anchor missing");
            (*n, compile(&src, &format!("tab_keyboard_{n}")), *fail)
        })
        .collect();
    let Some(sim) = acquire_simulator() else {
        eprintln!("no simulator runtime; verified compilation only");
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    assert!(
        res.status.success() && stdout.contains("TAB_KEYBOARD_PASSED"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&res.stderr)
    );
    for (name, bin, failure) in seeded {
        let res = run_on_sim(&sim, &bin);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success() && stderr.contains(failure),
            "seed {name}: {stderr}"
        );
    }
}

#[test]
fn compact_tabs_move_one_retained_stack() {
    let probe = concat!(
        include_str!("../../../tabs/TabPages.swift"),
        include_str!("../../../tabs/CompactTabs.swift"),
        include_str!("TabStackProbe.swift"),
    );
    check_seeded(
        probe,
        "COMPACT",
        &[
            (
                "all",
                "tabs.compactTabIdentifiers = filter",
                "_ = filter",
                "wrong compact set",
            ),
            (
                "logical",
                "destination = roots[parent]",
                "destination = root",
                "wrong highlight",
            ),
            (
                "orphan",
                "mountSlot(host.slotControllers[index], in: page)",
                "_ = page",
                "wrong History owner",
            ),
        ],
    );
}

const SIDEBAR_PROBE_SWIFT: &str = concat!(
    include_str!("../../../tabs/SidebarTabs.swift"),
    include_str!("../../../tabs/InertTabs.swift"),
    include_str!("../../../tabs/TabPages.swift"),
    include_str!("../../../tabs/SidebarSections.swift"),
    include_str!("../../../tabs/SidebarDelegate.swift"),
    include_str!("../../../tabs/SidebarVisibility.swift"),
    include_str!("../../../tabs/SidebarContent.swift"),
    include_str!("SidebarProbe.swift"),
);

/// Runs a probe that prints `<word>_PASSED`, and sees it refuse each edit of `(name, old, new,
/// failure)`.
fn check_seeded(probe: &str, word: &str, seeds: &[(&str, &str, &str, &str)]) {
    let tab_src = tab_bar_source();
    let tmp = tempfile::tempdir().unwrap();
    let compile = |tabs: &str, probe: &str, name: &str| {
        let mut defines = vec!["NAVIGATION", "NATIVE_HINTS"];
        if word == "COMPACT" {
            defines.push("COMPACT");
            defines.push("TEST_IDENTIFIERS");
        }
        if word == "SIDEBAR" {
            defines.push("TEST_IDENTIFIERS");
        }
        compile_tab_bar_host(tmp.path(), tabs, probe, name, &defines)
    };
    let bin = compile(&tab_src, probe, word);
    let seeded: Vec<_> = seeds
        .iter()
        .map(|(name, old, new, failure)| {
            let edit = |source: &str| source.replacen(old, new, 1);
            let (tabs, edited) = (edit(&tab_src), edit(probe));
            assert!(
                tabs != tab_src || edited != probe,
                "seed {name}: anchor missing"
            );
            let bin = compile(&tabs, &edited, &format!("{word}_{name}"));
            (*name, bin, *failure)
        })
        .collect();
    let device = if word == "SIDEBAR" {
        Some(
            super::own_simulator::create(std::path::Path::new("xcrun"), "iPad").expect(
                "The sidebar test requires an installed iOS runtime that supports an iPad.",
            ),
        )
    } else {
        acquire_simulator()
    };
    let Some(sim) = device else {
        return;
    };
    let res = run_on_sim(&sim, &bin);
    let stdout = String::from_utf8_lossy(&res.stdout);
    if word != "SIDEBAR" && stdout.contains(&format!("{word}_SKIPPED")) {
        return;
    }
    assert!(
        res.status.success() && stdout.contains(&format!("{word}_PASSED")),
        "{stdout}\n{}",
        String::from_utf8_lossy(&res.stderr)
    );
    for (name, bin, failure) in seeded {
        if name.starts_with("column-") && stdout.contains("COLUMN_UNAVAILABLE") {
            continue;
        }
        let res = run_on_sim(&sim, &bin);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success() && stderr.contains(failure),
            "seed {name}: {stderr}"
        );
    }
}

#[test]
fn sidebar_tabs_keep_their_stacks_when_other_tabs_change() {
    let seeds = [
        (
            "painted-box",
            "node = UInt32(exactly: scene.parent(current))",
            "node = UInt32(exactly: scene.parent(current))\n    if let node, host.views[node] != nil { break }",
            "mounted through painted box",
        ),
        (
            "hidden-controller",
            "view.window != nil, !view.isHidden",
            "view.window != nil",
            "hidden controller accepts sidebar input",
        ),
        (
            "sidebar-visibility",
            "func tabBarController(\n    _ tabs: UITabBarController, sidebarVisibilityWillChange",
            "func ignored(\n    _ tabs: UITabBarController, sidebarVisibilityWillChange",
            "closed sidebar kept the toolbar",
        ),
        (
            "wrapper",
            "return child\n}",
            "return page\n}",
            "missing crossfade preview",
        ),
        (
            "empty-root",
            "restoreSidebarSlot(self, tab, slotControllers[idx])",
            "_ = tab",
            "root shows empty content",
        ),
        (
            "modal-selection",
            "modal ? tabs.selectedTab === tab : path == location",
            "path == location",
            "modal changed favorite",
        ),
        (
            "covered-action",
            "live.acceptsTarget(child, generation: node.generation),",
            "true,",
            "covered action fired",
        ),
        (
            "disabled-action",
            "row.flags & (512 | 2) == 512",
            "row.flags & 512 != 0",
            "disabled action fired",
        ),
        (
            "replace-links",
            "retained[key]",
            "retained[key].flatMap { $0.title == title ? $0 : nil }",
            "favorite lost identity",
        ),
        (
            "one-bar",
            "? .tabBar : .tabSidebar",
            "? .tabBar : .tabBar",
            "the tabs cannot become a sidebar",
        ),
        (
            "movable",
            "tab.preferredPlacement = .fixed",
            "_ = tab",
            "UIKit can rearrange the tabs",
        ),
        (
            "new-stacks",
            "return bar.adaptive != 0",
            "return false",
            "an insertion replaced a navigation stack",
        ),
        (
            "old-index",
            "currentItems.firstIndex { $0.sameDestination(as: nextItems[next]) }",
            "Optional(next)",
            "Stats took over the stack of another tab",
        ),
        (
            "taken-stack",
            "slot = former.map { slotControllers[$0] }",
            "guard let former else { return }\n        slot = slotControllers[former]",
            "a new tab took over the stack of Review",
        ),
        (
            "late-mode",
            "keeps: keepsTabs(bar)",
            "keeps: { if #available(iOS 18.0, *) { tbc.mode == .tabSidebar } else { false } }()",
            "the new sidebar replaced a stack",
        ),
        (
            "old-names",
            "guard let index = former[idx], currentItems[index] != spec else { continue }",
            "guard !structureChanged, let index = former[idx], currentItems[index] != spec\n        else { continue }",
            "the tabs are",
        ),
        (
            "says-inert",
            "setInert(drawn, true)",
            "_ = drawn",
            "an inert Stats hides []",
        ),
        (
            "keeps-hidden",
            "{ setInert(view, false) }",
            "{ _ = view }",
            "[\"Stats\"] stays hidden",
        ),
        (
            "shared-label",
            "return tab.inert",
            "return labels.contains(tab.label)",
            "shared name on",
        ),
        (
            "search-in-floating-bar",
            "fixed.remove(at: search)",
            "_ = search",
            "search 6",
        ),
        (
            "hides-namesake",
            "return cell(view) != nil || view.isDescendant(of: bar.tabBar)",
            "return true",
            "a button with the name of an inert tab is hidden",
        ),
    ];
    check_seeded(SIDEBAR_PROBE_SWIFT, "SIDEBAR", &seeds);
}

const LIST_PLACE_PROBE_SWIFT: &str = concat!(
    include_str!("../../../tabs/ListPlace.swift"),
    include_str!("ListPlaceProbe.swift"),
);

#[test]
fn later_and_higher_siblings_cover_the_pages_of_tabs() {
    let seeds = [
        ("full-width", "listBox = room", "listBox = nil", "bar spans"),
        (
            "no-width-restore",
            "if frame != bar {",
            "if fitted != nil, frame != bar {",
            "bar spans",
        ),
        (
            "column-retry",
            "if column == nil, !afterLayout {",
            "if false {",
            "the column ignores the list bottom",
        ),
        (
            "column-outside",
            ", !page.isDescendant(of: outer)",
            "",
            "the bar resized a view beside the page",
        ),
        (
            "column-ambiguous",
            "return hosts.count == 1 ? hosts[0] : nil",
            "return hosts.first",
            "the bar resized one of two possible columns",
        ),
        (
            "column-empty",
            "return hosts.count == 1 ? hosts[0] : nil",
            "return nil",
            "the first layout leaves an empty column under the list",
        ),
        (
            "column-restore",
            "column.frame = parent.bounds",
            "_ = parent.bounds",
            "the column ignores the list bottom",
        ),
        (
            "clipped-route",
            "if parent.isDescendant(of: outletParent)",
            "if !parent.clipsToBounds",
            "the clipped route covers the control",
        ),
        (
            "hidden-chrome",
            ", !tbc.view.isHidden else { return [] }",
            " else { return [] }",
            "hidden tabs still publish accessible views",
        ),
        (
            "direct-parent",
            "barParent.isDescendant(of: parent)",
            "barParent === parent",
            "the pages cover a control between the route and the list",
        ),
        (
            "empty-controller",
            "tbc.view.isHidden = empty",
            "tbc.view.isHidden = false",
            "the empty hidden tabs cover sign-in",
        ),
        (
            "on-top",
            "last.flatMap { layers.firstIndex(of: $0) } ?? -1",
            "layers.lastIndex { $0 !== view.layer } ?? -1",
            "the drawer is covered",
        ),
        (
            "views-only",
            "view?.layer ?? session.layers[id]",
            "view?.layer",
            "start: [",
        ),
        (
            "stays-below",
            "layers.dropFirst(index + 1).first === view.layer {",
            "layers.count > index {",
            "an opened drawer is covered",
        ),
        (
            "always-moves",
            "if view.superview === parent, layers",
            "if index < 0, view.superview === parent, layers",
            "an unchanged scene moved the tabs",
        ),
        (
            "no-rank",
            "session.mountedRank(list, scene)",
            "0",
            "the tabs do not have the rank of their list",
        ),
        (
            "cut",
            "holder.clipsToBounds",
            "false",
            "clipped: the tabs fill",
        ),
        (
            "moves-first",
            "if view.superview === parent, layers",
            "if index >= 0, view.superview === parent, layers",
            "an unchanged scene moved the first tabs",
        ),
        (
            "ignores-ranks",
            "layer.superlayer === parent.layer,\n      layer.zPosition <= tabs.zPosition",
            "layer.superlayer === parent.layer",
            "raised: [",
        ),
        (
            "in-the-box",
            "    list = id\n",
            "    holder = id\n    break\n",
            "boxed: the tabs are in another view",
        ),
        (
            "masked",
            "frame.intersection(holder.layer.convert(shape, from: mask))",
            "frame.union(holder.layer.convert(shape, from: mask))",
            "masked: the tabs fill",
        ),
        (
            "scrolls",
            "dy: -scroll.contentOffset.y",
            "dy: 0",
            "scrolled: the tabs fill",
        ),
        (
            "scrolled-mask",
            "dx: -scroll.contentOffset.x",
            "dx: 0",
            "the scroll mask moved the tabs",
        ),
        (
            "reduced",
            "(targetBounds, underKeyboard) = tabFrame(\n        targetBounds, from: target, in: holder, keyboard: underKeyboard)",
            "targetBounds = holder.bounds",
            "short: the tabs fill",
        ),
    ];
    check_seeded(LIST_PLACE_PROBE_SWIFT, "LIST_PLACE", &seeds);
}

#[test]
fn a_bar_is_laid_out_before_the_first_push() {
    let probe = concat!(
        include_str!("../../../system-bars/FirstBar.swift"),
        include_str!("FirstBarProbe.swift"),
    );
    check_seeded(
        probe,
        "FIRST_BAR",
        &[
            (
                "no-glass",
                "window.insertSubview(bar, at: 0)",
                "",
                "no bar was laid out in the window",
            ),
            (
                "stays",
                "bar.removeFromSuperview()",
                "",
                "the bar stayed in the window",
            ),
            (
                "again",
                "stacks.allSatisfy(\\.isNavigationBarHidden)",
                "true",
                "a shown bar did not end the request",
            ),
            (
                "main-stacks",
                "controllers.values.compactMap(\\.navigationController)",
                "navigation.values",
                "a shown bar did not end the request",
            ),
            (
                "closed",
                "!stacks.isEmpty, ",
                "",
                "a closed session laid out a bar",
            ),
            (
                "kept",
                "[weak host]",
                "[host = Optional(host)]",
                "the request kept its session",
            ),
            (
                "scrolling",
                "add(timer, forMode: .default)",
                "add(timer, forMode: .tracking)",
                "the bar was laid out during a scroll",
            ),
            (
                "in-motion",
                "$0.transitionCoordinator != nil",
                "$0.transitionCoordinator == nil && false",
                "the bar was laid out during a transition",
            ),
        ],
    );
}

#[test]
fn the_bar_fades_with_the_pages() {
    let probe = concat!(
        include_str!("../../../tabs/TabFade.swift"),
        include_str!("TabFadeProbe.swift"),
    );
    check_seeded(
        probe,
        "TAB_FADE",
        &[
            (
                "no-copy",
                "fade && hidden ?",
                "false ?",
                "missing bar snapshot",
            ),
            (
                "instant",
                "holder.alpha = 0",
                "holder.alpha = 1",
                "bar appeared at once",
            ),
            (
                "guard",
                "if !deferred {",
                "if wasHidden != hidden && !deferred {",
                "Back ignored the guard",
            ),
            (
                "early-pop",
                "return pending != nil",
                "return false",
                "staged pop revealed the bar early",
            ),
            (
                "cancel",
                "if cancelled { self.setTabBarHidden",
                "if false { self.setTabBarHidden",
                "cancelled swipe kept the preview",
            ),
            (
                "motion",
                "animated && !reduceMotion",
                "animated",
                "Reduce Motion copied the bar",
            ),
            (
                "shared-mask",
                "outside.fillRule = .evenOdd",
                "outside.fillRule = .nonZero",
                "column mask did not isolate the tabs",
            ),
            (
                "misses-back",
                "hidden = previous",
                "_ = previous",
                "bar appeared at once",
            ),
        ],
    );
}

fn customization_probe(dir: &std::path::Path) -> std::path::PathBuf {
    let probe = concat!(
        include_str!("../../../tabs/SidebarTabs.swift"),
        include_str!("../../../tabs/CustomizableTabs.swift"),
        include_str!("CustomizationProbe.swift"),
    );
    compile_tab_bar_host(
        dir,
        &tab_bar_source(),
        probe,
        "custom",
        &["NAVIGATION", "NATIVE_HINTS", "CUSTOMIZABLE_TABS"],
    )
}

#[test]
fn customization_uses_destination_keys_and_reserves_system_search() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = customization_probe(tmp.path());
    let sim = super::own_simulator::create(std::path::Path::new("xcrun"), "iPad")
        .expect("iPadOS 18 or later");
    for version in ["v1", "v2"] {
        let result = std::process::Command::new("xcrun")
            .args(["simctl", "spawn", &sim.udid])
            .arg(&bin)
            .arg(version)
            .output()
            .unwrap();
        assert!(
            result.status.success()
                && String::from_utf8_lossy(&result.stdout).contains("CUSTOMIZATION_PASSED"),
            "{version}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

#[path = "../navigation_forms/observer.rs"]
mod observer;

#[test]
#[ignore = "drags a tab in the system editor, relaunches and resets on an owned iPad"]
fn customization_survives_an_update_and_resets_to_the_new_defaults() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = customization_probe(tmp.path());
    let bundle = tmp.path().join("Editor.app");
    fs::create_dir(&bundle).unwrap();
    fs::copy(bin, bundle.join("custom")).unwrap();
    fs::write(
        bundle.join("Info.plist"),
        r#"<plist version="1.0"><dict>
      <key>CFBundleExecutable</key><string>custom</string>
      <key>CFBundleIdentifier</key><string>org.exact.customizable</string>
      <key>CFBundlePackageType</key><string>APPL</string>
      <key>CFBundleVersion</key><string>1</string>
      <key>UIDeviceFamily</key><array><integer>2</integer></array>
      <key>UILaunchScreen</key><dict/>
      <key>UIApplicationSceneManifest</key><dict><key>UISceneConfigurations</key><dict/></dict>
    </dict></plist>"#,
    )
    .unwrap();
    let sim = super::own_simulator::create(std::path::Path::new("xcrun"), "iPad Pro 13-inch (M5)")
        .unwrap();
    observer::install(&sim.udid, &bundle).unwrap();
    let log = observer::observe(
        &sim.udid,
        tmp.path(),
        include_str!("CustomizationEditor.swift"),
        "Test Case",
    )
    .unwrap();
    assert!(log
        .lines()
        .any(|line| line.contains("testEdit") && line.contains("passed")));
}
