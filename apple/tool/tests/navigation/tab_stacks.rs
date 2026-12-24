use std::fs;

use super::{acquire_simulator, compile_tab_bar_host, repo_root, run_on_sim};

const TAB_STACK_PROBE_SWIFT: &str = include_str!("TabStackProbe.swift");

#[test]
fn realized_tab_stacks_stay_attached_and_lazy_tabs_defer_selection() {
    let tab_src = fs::read_to_string(repo_root().join("apple/tabs/TabBarHost.swift")).unwrap();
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
            "if adoptedNav?.parent === slot { return }",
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

    session.detachTabBarHost()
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
    let tab_src = fs::read_to_string(repo_root().join("apple/tabs/TabBarHost.swift")).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let compile = |src: &str, name: &str| {
        compile_tab_bar_host(tmp.path(), src, TAB_TITLE_PROBE_SWIFT, name, &[])
    };
    let bin = compile(&tab_src, "tab_title");
    let seeds = [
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
            "if prev.title != spec.title {",
            "if false {",
            "updated: accessibility label was 'Profile'",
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
fn a_docked_keyboard_covers_the_tab_bar_and_shortens_its_pages() {
    let tab_src = fs::read_to_string(repo_root().join("apple/tabs/TabBarHost.swift")).unwrap();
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
            "tbc.view.superview === session ? keyboardCover(session) : 0",
            "keyboardCover(session)",
            "the inner tabs end at",
        ),
        (
            "stretches-on-sync",
            "fitPage(nav.view, in: container.view)\n      }\n      adoptedNav",
            "nav.view.frame = container.view.bounds\n      }\n      adoptedNav",
            "times a sync resized the page",
        ),
        (
            "forgets-hidden-tabs",
            "for slot in slotControllers where slot !== container && slot !== split {",
            "for slot in slotControllers where slot === container {",
            "beside a page a hidden tab gives up",
        ),
        (
            "forgets-tabs-beside-columns",
            "for slot in slotControllers where slot !== container && slot !== split {",
            "for slot in slotControllers\n        where slot !== container && session.splitColumnCount(outletNode) < 2 {",
            "beside columns a hidden tab gives up",
        ),
        (
            "widens-column",
            "for slot in slotControllers where slot !== container && slot !== split {",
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
            "max(0, frame.height - underKeyboard)",
            "frame.height",
            "above the keyboard the page ends at",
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
