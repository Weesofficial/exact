import UIKit

// Shortens a session to the top of a docked keyboard, as ScreenController does. The tab bar must
// stay where it was, and the page and its content must end at the keyboard.
@main
@MainActor
struct TabKeyboardMain {
  static func main() {
    let window = UIWindow(frame: UIScreen.main.bounds)
    let owner = UIViewController()
    window.rootViewController = owner
    window.isHidden = false
    // A device without a home indicator has no bottom inset of its own.
    owner.additionalSafeAreaInsets.bottom = 20
    let root = owner.view!
    let floor = root.bounds.maxY
    let toolbar = root.safeAreaLayoutGuide.layoutFrame.maxY - 16
    var failures: [String] = []

    func run(
      _ name: String, cover: Bool = false, owners: Bool = false, inner: Bool = false,
      open: Bool = false, restored: Bool = false, _ rest: CGRect
    ) {
      ownerViewport = owners
      let session = SessionView(frame: rest)
      defer {
        session.detachTabBarHost()
        session.removeFromSuperview()
      }
      session.owner = owner
      session.viewportCover = cover
      root.addSubview(session)
      let mount = inner ? UIView(frame: session.bounds) : session
      if inner {
        session.addSubview(mount)
        session.outletMount = mount
      }
      let nav = UINavigationController(rootViewController: UIViewController())
      nav.setNavigationBarHidden(true, animated: false)
      session.navigation[10] = nav
      mount.addSubview(nav.view)
      let scene = Snapshot()
      scene.all = [1, 10, 2, 3, 4]
      scene.parents = [1: -1, 10: 1, 2: 1, 3: 2, 4: 2]
      scene.kids = [1: [10, 2], 2: [3, 4]]
      scene.tabBarRow = ExactSceneTabBar(
        node: 2, outlet: 10, selected_index: restored ? 1 : 0, hidden: 0, accessory: 0)
      for id: UInt32 in [3, 4] {
        scene.itemRows[id] = ExactSceneTabBarItem(
          node: id, bar: 2, ordinal: id - 3, flags: id == (restored ? 4 : 3) ? 1 : 0)
        scene.sideTexts.texts[UInt64(id)] = "4:Page5:house0:"
      }
      session.snapshot = scene
      if open {
        keyboardTop = floor - 300
        session.frame.size.height = floor - 300 - rest.minY
        session.placements[1] = session
        session.frames[1] = CGRect(
          x: 0, y: session.bounds.height - 60, width: rest.width, height: 0)
      }
      session.syncTabBarHost()
      let tabs = owner.children.compactMap { $0 as? PageTabController }.first!

      func bottom(of view: UIView) -> CGFloat { view.convert(view.bounds, to: root).maxY }
      func content() -> CGFloat {
        session.convert(session.tabBarContentRect()!, to: root).maxY
      }
      func settle(_ top: CGFloat?) {
        keyboardTop = top
        session.frame = rest
        if let top { session.frame.size.height = top - rest.minY }
        session.layoutTabBarHost()
        root.layoutIfNeeded()
      }
      func expect(_ value: CGFloat, _ wanted: CGFloat, _ what: String) {
        if abs(value - wanted) > 0.5 { failures.append("\(name): \(what) \(value), not \(wanted)") }
      }
      let page = nav.topViewController!.view!
      if inner {
        // A scene rounds its boxes independently of UIKit.
        mount.frame.size.height -= 0.2
        session.layoutTabBarHost()
        for top in [floor - 300, nil] as [CGFloat?] {
          UIView.animate(withDuration: 0.2) {
            settle(top)
            expect(nav.view.frame.height, session.bounds.height, "before the mount the page is")
            mount.frame = session.bounds
            session.layoutTabBarHost()
            expect(bottom(of: tabs.view), rest.maxY, "after the mount the tabs end at")
          }
        }
        // A drag lays out the session at the guide without starting an animation.
        for top in [floor - 300, floor - 260, floor - 220, nil] as [CGFloat?] {
          settle(top)
          expect(bottom(of: tabs.view), rest.maxY, "during a drag the tabs end at")
          expect(bottom(of: nav.view), top ?? rest.maxY, "during a drag the page ends at")
          mount.frame = session.bounds
          session.layoutTabBarHost()
        }
        // Tabs inside another view keep the size that the scene gives that view.
        for keyboard in [floor - 300, toolbar, nil] {
          settle(keyboard)
          for (y, height) in [(0, 400), (0, 350), (50, 350)] as [(CGFloat, CGFloat)] {
            mount.frame = CGRect(x: 0, y: y, width: rest.width, height: height)
            session.layoutTabBarHost()
            root.layoutIfNeeded()
            expect(bottom(of: tabs.view), rest.minY + y + height, "the inner tabs end at")
            expect(bottom(of: nav.view), rest.minY + y + height, "the inner page ends at")
          }
        }

        // A full-size painted root holds a route and a separate box around the list.
        mount.frame = session.bounds
        let route = UIView(frame: mount.bounds)
        let box = UIView()
        mount.addSubview(route)
        mount.addSubview(box)
        scene.parents[2] = 20
        scene.parents[20] = 10
        scene.parents[11] = 12
        scene.parents[12] = 10
        session.groups[10] = [ExactSceneEntry(node: 11)]
        session.views = [10: mount, 12: route, 20: box]
        session.placements = [10: session, 2: box, 20: mount]
        session.syncTabBarHost()
        // An unclipped painted root can be shorter than its outlet.
        mount.frame.size.height = floor - 330 - rest.minY
        settle(floor - 300)
        expect(bottom(of: tabs.view), rest.maxY, "inside a painted root the tabs end at")
        mount.frame.size.height = floor - 300 - rest.minY
        settle(floor - 300)
        expect(bottom(of: tabs.view), rest.maxY, "inside a painted root the tabs end at")
        expect(bottom(of: page), floor - 300, "inside a painted root the page ends at")
        mount.clipsToBounds = true
        settle(floor - 300)
        expect(bottom(of: tabs.view), rest.maxY, "inside a keyboard clip the tabs end at")
        expect(bottom(of: page), floor - 300, "inside a keyboard clip the page ends at")
        for offset: CGFloat in [-70, 70] {
          mount.frame.size.height = session.bounds.height + offset
          settle(floor - 300)
          expect(bottom(of: tabs.view), floor - 300 + offset, "at a fixed clip the tabs end at")
          expect(bottom(of: page), floor - 300 + min(0, offset), "at a fixed clip the page ends at")
        }
        return
      }
      if open {
        root.layoutIfNeeded()
        expect(bottom(of: tabs.view), rest.maxY, "mounted behind the keyboard the tabs end at")
        expect(bottom(of: page), floor - 300, "mounted above the keyboard the page ends at")
        expect(
          tabs.listBox?.maxY ?? -1, rest.height - 60, "mounted with a keyboard the list ends at")
        session.placements[1] = nil
      }
      settle(nil)
      if cover {
        session.placements[1] = session
        for fixed in [true, false] {
          let bottom = fixed ? floor - 350 : floor - 60
          for height: CGFloat in [0, 200, 300] {
            // The session can resize before the scene sends the new box.
            if height > 0 {
              settle(floor - height)
              expect(tabs.listBox?.maxY ?? -1, bottom, "before the scene updates the list ends at")
            }
            session.frames[1] = CGRect(
              x: 0, y: fixed ? bottom : bottom - height, width: rest.width, height: 0)
            settle(height == 0 ? nil : floor - height)
            expect(tabs.listBox?.maxY ?? -1, bottom, "the tab list ends at")
          }
          for shift: CGFloat in [-25, 30] {
            session.frames[1]?.origin.y += shift
            session.layoutTabBarHost()
            let end = session.frames[1]!.maxY + (fixed ? 0 : 300)
            expect(tabs.listBox?.maxY ?? -1, end, "the moved list ends at")
          }
          settle(nil)
        }
        session.placements[1] = nil
      }
      let bar = bottom(of: tabs.tabBar)
      let pageEnd = bottom(of: page)
      let clear = content()
      if !cover && !open {
        nav.topViewController!.toolbarItems = [UIBarButtonItem(systemItem: .add)]
        nav.setToolbarHidden(false, animated: false)
        for top in [nil, toolbar, floor - 300, nil] {
          settle(top)
          let safe = page.convert(page.safeAreaLayoutGuide.layoutFrame, to: root)
          expect(content(), safe.maxY, "with a route toolbar the content ends at")
          expect(bottom(of: tabs.tabBar), bar, "with a route toolbar the tabs end at")
        }
        nav.setToolbarHidden(true, animated: false)
        settle(nil)
        expect(content(), clear, "after hiding the route toolbar the content ends at")
      }
      let hidden = UINavigationController(rootViewController: UIViewController())
      var slots = tabs.viewControllers ?? []
      if #available(iOS 18.0, *), slots.isEmpty { slots = tabs.tabs.compactMap(\.viewController) }
      if restored {
        // The first slot retains the launch size while UIKit resizes the visible second slot.
        session.frame.size.height -= 199
        session.layoutTabBarHost()
        root.layoutIfNeeded()
        scene.tabBarRow = ExactSceneTabBar(
          node: 2, outlet: 10, selected_index: 0, hidden: 0, accessory: 0)
        prepareTabStack(
          session, 10,
          [ExactSceneEntry(visit: 2, node: 20, outlet: 10, presented_stack: 1, column: 0)])
        let first = session.navigation[10]!
        first.setViewControllers([UIViewController()], animated: false)
        session.layoutTabBarHost()
        expect(first.view.frame.height, session.bounds.height, "the incoming stack measures")
        settle(floor - 300)
        expect(bottom(of: nav.view), floor - 300, "before selection the old page ends at")
        session.syncTabBarHost()
        root.layoutIfNeeded()
        expect(bottom(of: first.view), floor - 300, "after selection the new page ends at")
        return
      }
      let slot = slots[1]
      slot.addChild(hidden)
      slot.view.addSubview(hidden.view)
      hidden.view.frame = slot.view.bounds
      var moves = 0
      let tabWatch = tabs.view.layer.observe(\.bounds) { _, _ in moves += 1 }
      UIView.animate(withDuration: 0.2) { settle(floor - 300) }
      tabWatch.invalidate()
      expect(CGFloat(moves), 0, "times the keyboard resized the tabs")
      func animations(_ view: UIView) -> CGFloat { CGFloat(view.layer.animationKeys()?.count ?? 0) }
      expect(min(animations(nav.view), 1), 1, "animations that move the shown page")
      expect(animations(hidden.view), 0, "animations that move a hidden tab")
      expect(bottom(of: tabs.tabBar), bar, "behind the keyboard the bar ends at")
      expect(bottom(of: page), floor - 300, "above the keyboard the page ends at")
      expect(content(), floor - 300, "above the keyboard the content ends at")
      session.splitCounts[10] = 2
      expect(content(), floor - 300, "above the keyboard the columns end at")
      let shown = nav.view.superview!.bounds.height - nav.view.frame.height
      func hiddenTab(_ when: String) {
        expect(
          slot.view.bounds.height - hidden.view.frame.height, shown, "\(when) a hidden tab gives up"
        )
      }
      hiddenTab("beside a page")
      hidden.view.frame = slot.view.bounds
      session.layoutTabBarHost()
      hiddenTab("beside columns")
      session.splitCounts[10] = nil
      var resizes = 0
      let watch = nav.view.observe(\.frame) { _, _ in resizes += 1 }
      session.syncTabBarHost()
      watch.invalidate()
      expect(CGFloat(resizes), 0, "times a sync resized the page")
      // The window can change size with the keyboard open, as in rotation.
      let window = root.frame
      if cover {
        session.placements[1] = session
        session.frames[1] = CGRect(
          x: 0, y: session.bounds.height - 60, width: rest.width, height: 0)
        session.layoutTabBarHost()
      }
      for wider: CGFloat in [0, 100] {
        root.frame.size.height += 60
        root.frame.size.width += wider
        keyboardTop! += 60
        session.frame.size.height += 60
        session.frame.size.width += wider
        if cover { session.frames[1]?.origin.y += 60 }
        session.layoutTabBarHost()
        if cover {
          expect(tabs.listBox?.maxY ?? -1, root.frame.height - 60, "the resized list ends at")
        }
        root.layoutIfNeeded()
        expect(bottom(of: tabs.view), rest.maxY + root.frame.maxY - floor, "resized tabs end at")
        expect(bottom(of: page), keyboardTop!, "above the keyboard a resized page ends at")
      }
      if cover { session.placements[1] = nil }
      root.frame = window
      // A hardware keyboard's toolbar is shorter than an iPhone's bar, so the bar still limits the
      // content. An iPad's bar is not over the content.
      settle(toolbar)
      expect(bottom(of: tabs.tabBar), bar, "behind the toolbar the bar ends at")
      if !cover { expect(content(), min(clear, toolbar), "above the toolbar the content ends at") }
      settle(floor - 300)
      settle(nil)
      expect(bottom(of: tabs.tabBar), bar, "after dismissal the bar ends at")
      expect(bottom(of: page), pageEnd, "after dismissal the page ends at")
      // A first visit prepares the stack of its tab before UIKit selects that tab.
      hidden.willMove(toParent: nil)
      hidden.view.removeFromSuperview()
      hidden.removeFromParent()
      settle(floor - 300)
      scene.tabBarRow = ExactSceneTabBar(
        node: 2, outlet: 10, selected_index: 1, hidden: 0, accessory: 0)
      prepareTabStack(
        session, 10,
        [ExactSceneEntry(visit: 2, node: 20, outlet: 10, presented_stack: 1, column: 0)])
      let first = session.navigation[10]!
      if first.parent !== slot { failures.append("\(name): the first visit has no stack") }
      expect(slot.view.bounds.height - first.view.frame.height, shown, "a first visit gives up")
      session.splitCounts[10] = 2
      session.columnWidth = 150
      session.layoutTabBarHost()
      expect(first.view.frame.width, 150, "before its tab is selected a column is as wide as")
    }
    run("restored", cover: true, restored: true, root.bounds)
    run("inset", root.safeAreaLayoutGuide.layoutFrame)
    run("cover", cover: true, root.bounds)
    run("owners", owners: true, root.bounds)
    run("open", open: true, root.safeAreaLayoutGuide.layoutFrame)
    run("inner", inner: true, root.safeAreaLayoutGuide.layoutFrame)
    if failures.isEmpty {
      print("TAB_KEYBOARD_PASSED")
      exit(0)
    }
    for failure in failures { fputs("FAIL: \(failure)\n", stderr) }
    exit(2)
  }
}
