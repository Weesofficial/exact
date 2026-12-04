#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

final class NavigationScrollerIOSTests: XCTestCase {
    private var session: ExactSession?
    private var window: UIWindow?

    override func tearDown() {
        window?.endEditing(true)
        session?.destroy()
        session = nil
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    private func fixture(_ scene: UIWindowScene, plan: String = "NAVIGATION_SCROLLER", ownerLayout: Bool = false) throws -> ExactSession {
        let session = ExactApp.shared.makeSession(label: "navigation-scroller", ownerLayout: ownerLayout)
        self.session = session
        let view = ExactView(session: session), host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.frame = scene.coordinateSpace.bounds
        window.rootViewController = host
        window.makeKeyAndVisible()
        self.window = window
        view.frame = host.view.bounds
        view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        host.view.addSubview(view)
        XCTAssertNil(session.boot(plan: try fixturePlan(plan), size: view.bounds.size).error)
        view.layoutIfNeeded()
        settle(session)
        return session
    }

    private func settle(_ session: ExactSession) {
        waitFor("navigation settles") {
            session.presenter.navigationHost.activeRoute != nil && !Agent(session: session).nativeInFlight()
        }
    }

    private func node(_ session: ExactSession, _ name: String) throws -> NodeView {
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute?.node)
        return try XCTUnwrap(session.presenter.views.values.first {
            $0.props["testId"] == name && $0.isDescendant(of: route)
        }, name)
    }

    private func press(_ session: ExactSession, _ name: String) throws {
        session.presenter.press(try node(session, name).id)
        settle(session)
    }

    func testBottomToolbarFollowsTheLiveRowsOnScreen() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit places the route toolbar in a window") }
        let session = try fixture(scene, plan: "BOTTOM_TOOLBAR_LIVE"), navigation = session.presenter.navigationHost
        let route = try XCTUnwrap(navigation.activeRoute), nav = try XCTUnwrap(route.navigationController)
        func tap(_ name: String) throws {
            let id = try node(session, name).id
            XCTAssertNil(Agent(session: session).tap(["id": Int(id)])["error"], name)
        }
        XCTAssertNil(navigation.split)
        XCTAssertTrue(try node(session, "load-tools").isHidden)
        let initial = try XCTUnwrap(route.toolbarItems)
        XCTAssertEqual(initial.count, 2)
        XCTAssertNil(initial.first?.action, "a spacer with a button role still makes a flexible space")
        XCTAssertNotNil(initial.last?.frame(in: route.view))
        try tap("load")
        let line = "route \(route.key) has multiple bottom toolbars"
        func notices() -> Int { session.agent(#"{"op":"logs","since":0}"#).components(separatedBy: line).count - 1 }
        for (name, rows) in [("equal", 1), ("unequal", 1), ("filtered", 1), ("unequal", 2)] {
            waitFor("one toolbar item for \(name)") {
                route.toolbarItems?.count == 1 && route.toolbarItems?.first?.accessibilityIdentifier == name
            }
            let item = try XCTUnwrap(route.toolbarItems?.first)
            XCTAssertNotNil(item.frame(in: route.view), "UIKit presents the route's item")
            XCTAssertEqual(route.liftedBottomRows.count, rows)
            XCTAssertEqual(notices(), rows == 2 ? 1 : 0)
            if rows == 2 {
                XCTAssertEqual(route.liftedBottomRows.map { $0.props["testId"] }, ["unequal-tools", "loop-tools"])
                XCTAssertTrue(route.liftedBottomRows.allSatisfy(\.isHidden))
            }
            try tap(name)
        }
        waitFor("only the spacer row is live") { route.liftedBottomRows.first?.props["testId"] == "space-tools" }
        let space = try XCTUnwrap(route.bottomToolbar?.barSpaces.values.first)
        XCTAssertEqual(route.toolbarItems?.count, 1)
        XCTAssertTrue(route.toolbarItems?.first === space)
        XCTAssertFalse(nav.isToolbarHidden)
        XCTAssertEqual(notices(), 1)
        try tap("advance")
        waitFor("removing the final row clears its items") { route.liftedBottomRows.isEmpty && (route.toolbarItems ?? []).isEmpty }
        XCTAssertTrue(nav.isToolbarHidden)
    }

    func testBottomToolbarBelongsToItsRouteAndClearsItsLastRow() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit places the tab bar and toolbar in a window") }
        let session = try fixture(scene, plan: "BOTTOM_TOOLBAR"), navigation = session.presenter.navigationHost
        let route = try XCTUnwrap(navigation.activeRoute), nav = try XCTUnwrap(route.navigationController)
        let items = try XCTUnwrap(route.toolbarItems)
        XCTAssertFalse(nav.isToolbarHidden)
        XCTAssertEqual(items.count, 3)
        let star = try XCTUnwrap(items.first), add = try XCTUnwrap(items.last)
        XCTAssertEqual(star.accessibilityIdentifier, "favorite")
        XCTAssertEqual(star.accessibilityLabel, "Favorite")
        XCTAssertNotNil(star.image)
        XCTAssertEqual(add.accessibilityIdentifier, "add")
        XCTAssertEqual(add.title, "Add")
        let traits = route.traitCollection
        XCTAssertEqual(try XCTUnwrap(add.tintColor).resolvedColor(with: traits), try XCTUnwrap(route.node.ownAccent).resolvedColor(with: traits))
        for item in [star, add] {
            XCTAssertTrue(UIApplication.shared.sendAction(try XCTUnwrap(item.action), to: item.target, from: item, for: nil))
        }
        let counts = try node(session, "counts")
        waitFor("both toolbar actions reach the route") { counts.drawnContent == "Favorites 1, additions 1" && route.toolbarItems?.last?.isEnabled == false && route.toolbarItems?.first?.menu != nil }
        XCTAssertTrue(try node(session, "tools").isHidden)
        XCTAssertTrue(try XCTUnwrap(route.toolbarItems?.last).accessibilityTraits.contains(.notEnabled))
        let scroll = try XCTUnwrap(try node(session, "content").scrollView)
        let last = try node(session, "row-30")
        scroll.setContentOffset(CGPoint(x: 0, y: max(0, scroll.contentSize.height - scroll.bounds.height + scroll.adjustedContentInset.bottom)), animated: false)
        let starBox = try XCTUnwrap(route.toolbarItems?.first?.frame(in: route.view)), addBox = try XCTUnwrap(route.toolbarItems?.last?.frame(in: route.view))
        if route.traitCollection.userInterfaceIdiom == .pad {
            XCTAssertGreaterThan(min(starBox.midY, addBox.midY), route.view.bounds.midY)
            XCTAssertLessThan(starBox.midX, route.view.bounds.width / 4)
            XCTAssertGreaterThan(addBox.midX, route.view.bounds.width * 3 / 4)
        } else if !nav.navigationBar.traitCollection.placesVerticalBar {
            let tabs = try XCTUnwrap(navigation.tabController?.tabBar)
            let agent = Agent(session: session)
            for item in try XCTUnwrap(tabs.items) {
                let control = try XCTUnwrap(agent.drawnTabControl(item, in: tabs))
                let button = control.convert(control.bounds, to: route.view)
                XCTAssertGreaterThan(button.midX, starBox.maxX)
                XCTAssertLessThan(button.midX, addBox.minX)
                XCTAssertEqual(button.midY, starBox.midY, accuracy: 2)
            }
        }
        let lastBox = last.convert(last.bounds, to: route.view)
        // On the Duo one item can be in the rail beside the list.
        let overList = [starBox, addBox].filter { $0.minX < lastBox.maxX && lastBox.minX < $0.maxX }
        let visibleBottom = try XCTUnwrap(overList.map(\.minY).min())
        let lastBottom = lastBox.maxY
        XCTAssertLessThanOrEqual(lastBottom, visibleBottom + 1)
        XCTAssertEqual(lastBottom, route.view.safeAreaLayoutGuide.layoutFrame.maxY, accuracy: 1, "the last row scrolls to UIKit's safe area")
        scroll.setContentOffset(CGPoint(x: 0, y: -scroll.adjustedContentInset.top), animated: false)
        try press(session, "detail-link")
        XCTAssertNil(nav.topViewController?.toolbarItems)
        XCTAssertTrue(nav.isToolbarHidden)
        nav.popViewController(animated: true)
        settle(session)
        XCTAssertTrue(nav.topViewController === route)
        XCTAssertFalse(nav.isToolbarHidden)
        XCTAssertEqual(route.toolbarItems?.map(\.accessibilityIdentifier), ["favorite", nil, "add"])
        XCTAssertNotNil(route.toolbarItems?.first?.menu)
        XCTAssertEqual(route.toolbarItems?.last?.isEnabled, false)
    }

    func testThreeTabsPlaceAndCoverTheRouteToolbarAsUIKitDoes() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit places the toolbar and tabs in a window") }
        let size = scene.coordinateSpace.bounds.size
        // Portrait, default text size, iOS 26.5 (23F77). Each stock tab holds a navigation
        // controller. The selected one pushes a route with flexible spaces between the titled items.
        typealias Button = (name: String, x: CGFloat, width: CGFloat, centerHits: Bool)
        let cases: [[Button]], y: CGFloat, height: CGFloat
        let os = ProcessInfo.processInfo.operatingSystemVersion
        let traits = scene.traitCollection
        let measured = (os.majorVersion, os.minorVersion) == (26, 5) && traits.preferredContentSizeCategory == .large
            && traits.layoutDirection == .leftToRight && !UIAccessibility.isBoldTextEnabled
        switch measured ? size : .zero {
        case CGSize(width: 402, height: 874): // iPhone 17
            (y, height) = (803, 38)
            cases = [[("reshape", 33, 89.67, false), ("widget", 290.67, 78.33, false)],
                     [("reshape", 21.33, 89.67, false), ("animate", 127.33, 147.33, false), ("widget", 302.33, 78.33, true)],
                     [("widget", 162, 78.33, false)]]
        case CGSize(width: 440, height: 956): // iPhone 17 Pro Max
            (y, height) = (885, 38)
            cases = [[("reshape", 33, 89.67, true), ("widget", 328.67, 78.33, true)],
                     [("reshape", 33, 89.67, true), ("animate", 146.33, 147.33, false), ("widget", 328.67, 78.33, true)],
                     [("widget", 181, 78.33, false)]]
        case CGSize(width: 820, height: 1180): // iPad (A16)
            (y, height) = (1115, 36)
            cases = [[("reshape", 14, 92, true), ("widget", 725.5, 80.5, true)],
                     [("reshape", 14, 92, true), ("animate", 335.5, 149.5, true), ("widget", 725.5, 80.5, true)],
                     [("widget", 370, 80.5, true)]]
        default: (cases, y, height) = ([], 0, 0)
        }
        let session = try fixture(scene, plan: "BOTTOM_TOOLBAR_TABS")
        let window = try XCTUnwrap(window), agent = Agent(session: session)
        let home = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        var pressed: [UInt32] = []
        let send = session.presenter.onPress
        session.presenter.onPress = { pressed.append($0); send?($0) }
        let routes = [("open-type", ["reshape", "widget"]), ("open-swift", ["reshape", "animate", "widget"]), ("open-single", ["widget"])]
        for (index, (link, names)) in routes.enumerated() {
            let buttons = cases.isEmpty ? [] : cases[index]
            try press(session, link)
            let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
            let items = try XCTUnwrap(route.toolbarItems).filter { $0.action != nil }
            if !buttons.isEmpty {
                waitFor("UIKit places the measured toolbar items") {
                    route.transitionCoordinator == nil && !agent.nativeInFlight()
                        && items.allSatisfy { $0.frame(in: window)?.isEmpty == false && $0.projectedControl(in: window) != nil }
                }
            }
            XCTAssertEqual(items.compactMap(\.accessibilityIdentifier), names)
            for (i, item) in items.enumerated() {
                let name = try XCTUnwrap(item.accessibilityIdentifier), node = try node(session, name)
                guard let control = item.projectedControl(in: window), let frame = item.frame(in: window), !frame.isEmpty else {
                    XCTAssertTrue(buttons.isEmpty, name)
                    XCTAssertNotNil(agent.tap(["id": Int(node.id)])["error"], name)
                    continue
                }
                if !buttons.isEmpty, i < buttons.count {
                    let expected = buttons[i]
                    XCTAssertEqual(name, expected.name)
                    XCTAssertEqual(frame.minX, expected.x, accuracy: 1, name)
                    XCTAssertEqual(frame.minY, y, accuracy: 1, name)
                    XCTAssertEqual(frame.width, expected.width, accuracy: 1, name)
                    XCTAssertEqual(frame.height, height, accuracy: 1, name)
                }
                let box = try XCTUnwrap(agent.drawnBarBoxes()[node.id], "layout must include an item that the tab bar covers")
                let measured = box.view.convert(box.region, to: window)
                XCTAssertEqual(measured.midX, frame.midX, accuracy: 1)
                XCTAssertEqual(measured.midY, frame.midY, accuracy: 1)
                node.handlers.formUnion(["pointerdown", "pointerup"])
                var samples: [PointerSample] = []
                session.presenter.onPointer = { _, _, sample in samples.append(sample) }
                func checkTap(at offset: [Double]? = nil, stockHits: Bool? = nil, file: StaticString = #filePath, line: UInt = #line) {
                    let at = offset ?? [Double(frame.width / 2), Double(frame.height / 2)]
                    let point = CGPoint(x: frame.minX + at[0], y: frame.minY + at[1])
                    let hit = window.hitTest(point, with: nil)
                    let hits = hit === control || hit?.isDescendant(of: control) == true
                    if let stockHits { XCTAssertEqual(hits, stockHits, name, file: file, line: line) }
                    pressed.removeAll()
                    samples.removeAll()
                    var request: [String: Any] = ["id": Int(node.id)]
                    request["at"] = offset
                    let error = agent.tap(request)["error"] as? String
                    if hits { XCTAssertNil(error, name, file: file, line: line) }
                    else {
                        let reason = offset != nil ? "covers the requested point" : "covers its middle"
                        XCTAssertTrue(error?.contains(reason) == true, "\(name): \(String(describing: error))", file: file, line: line)
                    }
                    XCTAssertEqual(pressed, hits ? [node.id] : [], file: file, line: line)
                    XCTAssertEqual(samples.count, hits ? 2 : 0, file: file, line: line)
                    let client = session.presenter.client(point)
                    for sample in samples {
                        XCTAssertEqual(sample.clientX, client.x, accuracy: 1, file: file, line: line)
                        XCTAssertEqual(sample.clientY, client.y, accuracy: 1, file: file, line: line)
                    }
                }
                checkTap(stockHits: i < buttons.count ? buttons[i].centerHits : nil)
                let left = name == "reshape"
                let width = Double(frame.width), middle = Double(frame.height / 2)
                let flank = names.count > 1 && name != "animate"
                checkTap(at: [left ? 8 : width - 8, middle], stockHits: !buttons.isEmpty && flank ? true : nil)
                checkTap(at: [left ? width - 8 : 8, middle], stockHits: !buttons.isEmpty && flank && size.width == 402 ? false : nil)
                session.presenter.onPointer = nil
            }
            route.navigationController?.popViewController(animated: false)
            waitFor("back at the tab root") { session.presenter.navigationHost.activeRoute === home && !agent.nativeInFlight() }
        }
    }

    func testToolbarButtonsJoinTheirAuthoredNodesAndReportAnUnjoinedControl() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit places the toolbar in a window") }
        guard Presenter.axRuntimeLoaded else { throw missing("accessibility", "UIKit exposes the toolbar buttons through its accessibility runtime") }
        let session = try fixture(scene, plan: "BOTTOM_TOOLBAR_TABS"), agent = Agent(session: session)
        let window = try XCTUnwrap(window)
        try press(session, "open-type")
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let reshape = try node(session, "reshape"), widget = try node(session, "widget")
        let reshapeItem = try XCTUnwrap(route.bottomToolbar?.barItemsMade[reshape.id]?.bar)
        let widgetItem = try XCTUnwrap(route.bottomToolbar?.barItemsMade[widget.id]?.bar)
        waitFor("UIKit shows both toolbar buttons") {
            route.transitionCoordinator == nil && !agent.nativeInFlight()
                && [reshapeItem, widgetItem].allSatisfy { RouteGeometry.shownBar($0.projectedControl(in: window)) != nil }
        }
        let shown = try readAX(agent)
        checkBarButton("Reshape", testId: "reshape", id: reshape.id, in: shown.elements)
        checkBarButton("Widget", testId: "widget", id: widget.id, in: shown.elements)
        XCTAssertTrue(barItemLimits(shown.coverage).isEmpty)

        let control = try XCTUnwrap(reshapeItem.projectedControl(in: window))
        let parent = try XCTUnwrap(control.superview), declared = parent.accessibilityElements
        do {
            // The control's container declares an element of its own in the control's place: the walk never meets the control.
            let stand = UIAccessibilityElement(accessibilityContainer: parent)
            stand.accessibilityLabel = "Reshape"
            stand.accessibilityIdentifier = "reshape"
            stand.accessibilityTraits = .button
            stand.accessibilityFrameInContainerSpace = control.frame
            parent.accessibilityElements = parent.subviews.map { $0 === control ? stand : $0 }
            defer { parent.accessibilityElements = declared }
            let unjoined = try readAX(agent)
            let limits = barItemLimits(unjoined.coverage)
            XCTAssertEqual(limits.count, 1)
            XCTAssertEqual(limits.first?["reason"] as? String, "UIKit shows 1 bar button control the walk could not join to its authored node")
            XCTAssertEqual(unjoined.coverage["complete"] as? Bool, false)
            XCTAssertTrue(unjoined.elements.contains { $0["name"] as? String == "Reshape" })
            XCTAssertFalse(unjoined.elements.contains { $0["id"] as? UInt32 == reshape.id })
            checkBarButton("Widget", testId: "widget", id: widget.id, in: unjoined.elements)
        }
        do {
            // Accessibility hidden above the control: no element is owed.
            let wasHidden = parent.accessibilityElementsHidden
            parent.accessibilityElementsHidden = true
            defer { parent.accessibilityElementsHidden = wasHidden }
            let hidden = try readAX(agent)
            XCTAssertTrue(barItemLimits(hidden.coverage).isEmpty)
            XCTAssertFalse(hidden.elements.contains { $0["id"] as? UInt32 == reshape.id })
        }
        checkBarButton("Reshape", testId: "reshape", id: reshape.id, in: try readAX(agent).elements)
    }

    func testNavigationBarButtonJoinsItsAuthoredNode() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit places the navigation bar in a window") }
        guard Presenter.axRuntimeLoaded else { throw missing("accessibility", "UIKit exposes the navigation bar buttons through its accessibility runtime") }
        let session = try fixture(scene, plan: "HEADER_FAMILY"), agent = Agent(session: session)
        let window = try XCTUnwrap(window)
        try press(session, "open")
        let route = try XCTUnwrap(session.presenter.navigationHost.activeRoute)
        let save = try node(session, "save")
        let item = try XCTUnwrap(route.barItemsMade[save.id]?.bar)
        waitFor("UIKit shows the Save button") {
            route.transitionCoordinator == nil && !agent.nativeInFlight() && RouteGeometry.shownBar(item.projectedControl(in: window)) != nil
        }
        let shown = try readAX(agent)
        checkBarButton("Save", testId: "save", id: save.id, in: shown.elements)
        XCTAssertTrue(barItemLimits(shown.coverage).isEmpty)
    }

    private func readAX(_ agent: Agent) throws -> (elements: [[String: Any]], coverage: [String: Any]) {
        let ax = try XCTUnwrap(agent.accessibilityElementsTree(["ax": true])["ax"] as? [String: Any])
        return (try XCTUnwrap(ax["elements"] as? [[String: Any]]), try XCTUnwrap(ax["coverage"] as? [String: Any]))
    }

    private func barItemLimits(_ coverage: [String: Any]) -> [[String: Any]] {
        (coverage["excluded"] as? [[String: Any]] ?? []).filter { $0["root"] as? String == "bar-items" }
    }

    private func checkBarButton(_ name: String, testId: String, id: UInt32, in elements: [[String: Any]],
                                file: StaticString = #filePath, line: UInt = #line) {
        let matches = elements.filter { $0["name"] as? String == name || $0["testId"] as? String == testId }
        XCTAssertEqual(matches.count, 1, name, file: file, line: line)
        let button = matches.first
        XCTAssertEqual(button?["role"] as? String, "button", file: file, line: line)
        XCTAssertEqual(button?["id"] as? UInt32, id, file: file, line: line)
        XCTAssertEqual(button?["name"] as? String, name, file: file, line: line)
        XCTAssertEqual(button?["testId"] as? String, testId, file: file, line: line)
        XCTAssertEqual(button?["via"] as? String, "owner", file: file, line: line)
    }

    func testToolbarPointerDeliveryDoesNotWaitForGlassToFadeIn() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit draws the toolbar button in its window") }
        let session = try fixture(scene, plan: "BOTTOM_TOOLBAR"), agent = Agent(session: session)
        let button = try node(session, "favorite")
        guard case .success(let place)? = agent.barItem(button) else { return XCTFail("favorite needs a projected button") }
        let glass = try XCTUnwrap(place.bar.superview)
        let alpha = glass.alpha
        glass.alpha = 0
        defer { glass.alpha = alpha }
        var nextTurn = false
        DispatchQueue.main.async { glass.alpha = alpha; nextTurn = true }
        XCTAssertTrue(agent.nativePointer(button, request: ["id": Int(button.id)]))
        XCTAssertFalse(nextTurn, "pointer delivery must stay in the turn that checked the target")
    }

    func testACompletedProjectedTransitionDoesNotMakeContentUpdatesOweNavigation() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "native navigation completion needs a scene") }
        let session = try fixture(scene), p = session.presenter
        try press(session, "open-detail")
        let navigation = p.navigationHost
        let stack = try XCTUnwrap(navigation.navigation), top = try XCTUnwrap(stack.topViewController)
        let before = navigation.syncCalls
        navigation.navigationController(stack, didShow: top, animated: false)
        XCTAssertNil(navigation.restDifference)
        XCTAssertFalse(navigation.syncOwed, "UIKit finished the stack already projected")
        let field = try node(session, "field")
        let batch = wireBatch([["op": "style", "id": Int(field.id), "style": ["opacity": 0.9]]])
        XCTAssertTrue(p.onlyListRows(batch))
        p.apply(batch)
        XCTAssertEqual(navigation.syncCalls, before)
        stack.popViewController(animated: true)
        settle(session)
        XCTAssertEqual(navigation.activeRoute?.node.props["testId"], "route-home", "native Back still reaches the router")
        XCTAssertNil(navigation.restDifference)
    }

    func testTheContainerKeepsItsAuthoredFrameAndScrollsWithItsOuterScroller() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "authored navigation scrolling needs UIKit containment") }
        let session = try fixture(scene)
        let p = session.presenter, owner = try XCTUnwrap(p.navigationHost.primaryOwner)
        let root = try XCTUnwrap(p.navigationHost.container), outer = try XCTUnwrap(root.scroll)
        XCTAssertTrue(owner.view.isDescendant(of: outer), "the authored scroller holds the native container")
        XCTAssertEqual(owner.view.bounds.size, root.bounds.size)
        XCTAssertEqual(owner.view.bounds.width, 320, accuracy: 0.5)
        XCTAssertEqual(owner.view.bounds.height, 620, accuracy: 0.5)
        let before = owner.view.convert(owner.view.bounds, to: window)
        outer.contentOffset.y = 120
        p.navigationHost.fitOwner()
        XCTAssertEqual(owner.view.convert(owner.view.bounds, to: window).minY, before.minY - 120, accuracy: 0.5)
        XCTAssertEqual(owner.view.frame.origin, .zero, "refitting must not pin the container over scrolling content")
        XCTAssertGreaterThan(outer.contentSize.height, outer.bounds.height)
        let route = try XCTUnwrap(p.navigationHost.activeRoute)
        waitFor("the runner receives the scrolled route placement") {
            guard let placed = p.owners.told[route.node.id]?.placement?.rect else { return false }
            let actual = route.view.convert(route.view.bounds, to: root)
            return abs(placed.minY - actual.minY) < 0.5
        }
        outer.contentOffset = .zero
        try press(session, "contain")
        XCTAssertNil(root.scroll)
        XCTAssertTrue(p.navigationHost.primaryOwner === owner)
        XCTAssertTrue(owner.view.isDescendant(of: root))
        XCTAssertEqual(owner.view.convert(owner.view.bounds, to: p.viewport), p.viewport.pageBounds)
        try press(session, "contain")
        let recreated = try XCTUnwrap(root.scroll)
        XCTAssertTrue(owner.view.isDescendant(of: recreated))
        XCTAssertEqual(owner.view.bounds.size, root.bounds.size)
    }

    func testPushPopAndSheetsKeepTheAuthoredContainer() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "authored navigation scrolling needs UIKit containment") }
        let session = try fixture(scene)
        let p = session.presenter, nav = try XCTUnwrap(p.navigationHost.navigation)
        let root = try XCTUnwrap(p.navigationHost.container), outer = try XCTUnwrap(root.scroll)
        XCTAssertTrue(nav.view.isDescendant(of: outer))
        let frame = nav.view.frame
        let home = try XCTUnwrap(nav.topViewController)
        try press(session, "open-detail")
        XCTAssertEqual(nav.viewControllers.count, 2)
        XCTAssertEqual(p.navigationHost.activeRoute?.node.props["testId"], "route-detail")
        nav.popViewController(animated: false)
        settle(session)
        XCTAssertTrue(nav.topViewController === home)
        XCTAssertEqual(p.navigationHost.activeRoute?.node.props["testId"], "route-home")
        try press(session, "open-sheet")
        let sheet = try XCTUnwrap(p.navigationHost.modalNavigation)
        XCTAssertNotNil(sheet.view.window)
        XCTAssertFalse(sheet.view.isDescendant(of: outer), "a presentation escapes authored scrolling")
        XCTAssertEqual(nav.view.frame, frame)
        let close = try XCTUnwrap(session.presenter.views.values.first { $0.props["id"] == "back" })
        p.press(close.id)
        settle(session)
        XCTAssertNil(p.navigationHost.modalNavigation)
        XCTAssertTrue(nav.view.isDescendant(of: outer))
        XCTAssertEqual(nav.view.frame, frame)
    }

    func testASidebarPaintsAndTakesTouchesWhenTheRoutesMoveClearOfIt() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "authored navigation scrolling needs UIKit containment") }
        try sidebarPaintsBesideTheRoutes(try fixture(scene))
    }

    /// Under the owner layout the route, set off past the sidebar by its own inset, clears only what its box does not
    /// of the safe area the sidebar's clearance grows (LLP 1123 D3), so it lies where its inset puts it, as on the web.
    func testUnderTheOwnerLayoutARouteSetOffPastASidebarLiesWhereItsInsetPutsIt() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "authored navigation scrolling needs UIKit containment") }
        try sidebarPaintsBesideTheRoutes(try fixture(scene, ownerLayout: true))
    }

    private func sidebarPaintsBesideTheRoutes(_ session: ExactSession) throws {
        let p = session.presenter, owner = try XCTUnwrap(p.navigationHost.primaryOwner)
        let root = try XCTUnwrap(p.navigationHost.container), outer = try XCTUnwrap(root.scroll)
        let sidebar = try XCTUnwrap(p.views.values.first { $0.props["testId"] == "sidebar" })
        let route = try XCTUnwrap(p.navigationHost.activeRoute)
        XCTAssertTrue(sidebar.superview === outer.content && owner.view.superview === outer.content)
        XCTAssertEqual(sidebar.bounds.width, 80, accuracy: 0.5)
        XCTAssertEqual(route.node.convert(route.node.bounds, to: root).minX, 0, accuracy: 0.5)
        XCTAssertEqual(sidebar.navigationPaint, .sibling)
        XCTAssertLessThanOrEqual(sidebar.layer.zPosition, owner.view.layer.zPosition)

        try press(session, "inset")
        XCTAssertEqual(route.node.convert(route.node.bounds, to: root).minX, 80, accuracy: 0.5)
        XCTAssertEqual(sidebar.navigationPaint, .besideRoutes)
        if session.ownerLayout {
            // Set off past the sidebar by its own inset, the route's scroller reaches nothing under the sidebar once the
            // sidebar's clearance grows the container's band to 80 (LLP 1123 D3, D13)
            let content = try XCTUnwrap(p.views.values.first { $0.props["testId"] == "content" && $0.window != nil }?.scrollView)
            waitFor("the sidebar's clearance reaches the routes") { owner.additionalSafeAreaInsets.left >= 80 - 0.5 }
            settle(session)
            XCTAssertGreaterThanOrEqual(content.convert(content.bounds, to: root).minX, 80 - 0.5, "the route's scroller keeps clear of the sidebar")
        }
        XCTAssertGreaterThan(sidebar.layer.zPosition, owner.view.layer.zPosition, "the sidebar paints above the native container")
        let point = sidebar.convert(CGPoint(x: sidebar.bounds.midX, y: sidebar.bounds.midY), to: window)
        let hit = try XCTUnwrap(window?.hitTest(point, with: nil))
        XCTAssertTrue(hit.isDescendant(of: sidebar), "the sidebar takes the touch: \(type(of: hit))")
        let reply = Agent(session: session).tap(["id": Int(sidebar.id)])
        XCTAssertEqual(reply["pressed"] as? Int, Int(sidebar.id), "\(reply)")
        settle(session)
        if session.ownerLayout {
            // Under the owner layout the route takes the sidebar's clearance back with its next update
            waitFor("the route lies at the leading edge again") { abs(route.node.convert(route.node.bounds, to: root).minX) < 0.5 }
        } else {
            XCTAssertEqual(route.node.convert(route.node.bounds, to: root).minX, 0, accuracy: 0.5)
        }
        XCTAssertEqual(sidebar.navigationPaint, .sibling)
        XCTAssertLessThanOrEqual(sidebar.layer.zPosition, owner.view.layer.zPosition, "overlapping restores the sidebar's authored paint order")
        let covered = try XCTUnwrap(window?.hitTest(point, with: nil))
        XCTAssertFalse(covered.isDescendant(of: sidebar))
    }

    func testSearchAndKeyboardAvoidanceStayInsideTheAuthoredColumn() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "authored navigation scrolling needs UIKit containment") }
        let session = try fixture(scene)
        let p = session.presenter
        try press(session, "open-find")
        let route = try XCTUnwrap(p.navigationHost.activeRoute), nav = try XCTUnwrap(p.navigationHost.navigation)
        let outer = try XCTUnwrap(p.navigationHost.container?.scroll)
        XCTAssertTrue(nav.view.isDescendant(of: outer))
        XCTAssertFalse(nav.isNavigationBarHidden)
        let search = try XCTUnwrap(route.search?.controller)
        search.isActive = true
        let field = search.searchBar.searchTextField
        XCTAssertTrue(field.becomeFirstResponder())
        waitFor("the search keyboard appears") { p.keyboardTop != nil && field.isFirstResponder }
        let column = nav.view.convert(nav.view.bounds, to: window)
        XCTAssertIdentical(try XCTUnwrap(field.window), window)
        // On iPad Pro 13-inch (M5), iPadOS 26.5 scales the focused bar to x=22…358 inside a column at x=24…344.
        var visible = field.convert(field.bounds, to: window)
        for parent in sequence(first: field as UIView, next: \.superview).dropFirst() where parent.clipsToBounds {
            visible = visible.intersection(parent.convert(parent.bounds, to: window))
        }
        let center = field.convert(CGPoint(x: field.bounds.midX, y: field.bounds.midY), to: window)
        XCTAssertTrue(visible.contains(center))
        let layoutCenter = nav.view.convert(center, from: window)
        XCTAssertGreaterThanOrEqual(layoutCenter.x - field.bounds.width / 2, nav.view.bounds.minX - 1)
        XCTAssertLessThanOrEqual(layoutCenter.x + field.bounds.width / 2, nav.view.bounds.maxX + 1)
        XCTAssertLessThanOrEqual(visible.maxY, try XCTUnwrap(p.keyboardTop) + 1)
        XCTAssertGreaterThanOrEqual(visible.minX, column.minX - 1)
        XCTAssertLessThanOrEqual(visible.maxX, column.maxX + 1)
        XCTAssertEqual(nav.view.bounds.width, 320, accuracy: 0.5)
        search.isActive = false
        field.resignFirstResponder()
        waitFor("search stops editing") { !field.isFirstResponder }
        settle(session)
        let editorNode = try node(session, "field"), editor = try XCTUnwrap(editorNode.field)
        XCTAssertTrue(editor.becomeFirstResponder())
        waitFor("the authored editor is revealed above the keys") {
            guard let top = p.keyboardTop else { return false }
            let rect = editor.convert(editor.bounds, to: self.window)
            return editor.isFirstResponder && rect.minY >= 0 && rect.maxY <= top + 1
        }
        XCTAssertTrue(nav.view.isDescendant(of: outer))
        XCTAssertEqual(nav.view.bounds.size, CGSize(width: 320, height: 620))
        editor.resignFirstResponder()
    }
}
#endif
