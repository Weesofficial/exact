#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactDialogs
@testable import ExactNavigation

/// Sheets and their navigation stacks (LLP 1075.003 §9, LLP 1035.003 D5):
/// a second sheet waits for the first presentation, and Back inside a sheet
/// preserves the background stack.
final class ModalStackIOSTests: XCTestCase {
    private var window: UIWindow?
    private var host: UIViewController?
    private var sessions: [ExactSession] = []

    override func tearDown() {
        for session in sessions { session.destroy() }
        sessions = []
        window?.isHidden = true
        window = nil
        host = nil
        super.tearDown()
    }

    private func spin(_ seconds: Double) { RunLoop.main.run(until: Date().addingTimeInterval(seconds)) }

    private func until(_ what: String, _ seconds: Double = 5, _ done: () -> Bool) {
        let deadline = Date().addingTimeInterval(seconds)
        while !done(), Date() < deadline { RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02)) }
        XCTAssertTrue(done(), what)
    }

    /// A fixture booted in a window of the test host's scene: UIKit
    /// presents a sheet only from a window a scene holds.
    private func fixture(_ label: String, plan: String = "EXACT_FIXTURE_PLAN", fullScreen: Bool = false) throws -> ExactSession {
        let env = ProcessInfo.processInfo.environment
        let plan = try Data(contentsOf: URL(fileURLWithPath: try XCTUnwrap(env[plan], "build.mjs --test --ios compiles the fixture's plan")))
        let session = ExactApp.shared.makeSession(label: label)
        sessions.append(session)
        let view = ExactView(session: session)
        let host = UIViewController()
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        let window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
        window.frame = fullScreen ? window.screen.bounds : CGRect(x: 0, y: 0, width: 402, height: 874)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        self.window = window
        self.host = host
        XCTAssertNil(session.boot(plan: plan, size: window.bounds.size).error)
        view.frame = host.view.bounds
        view.layoutIfNeeded()
        spin(0.3)
        // A sheet waits for the first drawn frame, which this window never draws.
        if session.firstDrawMs == nil { session.firstDrawMs = ExactEnv.wall() }
        return session
    }

    private func node(_ session: ExactSession, _ testId: String) throws -> NodeView {
        try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == testId }, "no \(testId)")
    }

    private func press(_ session: ExactSession, _ testId: String) throws {
        session.presenter.press(try node(session, testId).id)
    }

    /// The controllers presented over the fixture, bottom first.
    private func presented() -> [UIViewController] {
        Array(sequence(first: host?.presentedViewController, next: { $0?.presentedViewController }).compactMap { $0 })
    }

    private func stateSlots(_ session: ExactSession) throws -> [String: Any] {
        let state = try JSONSerialization.jsonObject(with: Data(session.agent(#"{"op":"state"}"#).utf8)) as? [String: Any]
        return try XCTUnwrap(state?["slots"] as? [String: Any])
    }

    /// Exercise UIKit's animated Back transition; the smoke also taps its actual control.
    func testBackUsesThePresentedStackAndKeepsTheBackgroundStack() throws {
        guard UIApplication.shared.connectedScenes.contains(where: { $0 is UIWindowScene }) else {
            throw missing("scene", "the secondary navigation stack uses UIKit's presented sheet")
        }
        let session = try fixture("secondary-navigation", plan: "EXACT_PUSHED_TITLE_PLAN", fullScreen: true)
        let p = session.presenter, agent = Agent(session: session)
        try press(session, "home-open-inline")
        until("the background stack settles") { !agent.nativeInFlight() }
        let primary = try XCTUnwrap(p.navigationHost.primaryNavigation)
        let background = primary.viewControllers
        XCTAssertEqual(background.count, 2)
        let backgroundBack = try XCTUnwrap(p.navigationHost.observation()["nativeBack"] as? String)
        try press(session, "inline-open-sheet")
        until("the sheet's own navigation settles") { p.navigationHost.modalNavigation != nil && !agent.nativeInFlight() }
        let secondary = try XCTUnwrap(p.navigationHost.modalNavigation)
        XCTAssertEqual(secondary.viewControllers.count, 1)
        XCTAssertNil(p.navigationHost.observation()["nativeBack"] as? String, "the sheet's root cannot target Back behind it")
        try press(session, "sheet-open-long")
        until("the secondary push settles") { secondary.viewControllers.count == 2 && !agent.nativeInFlight() }
        let longKey = try XCTUnwrap((secondary.topViewController as? RouteController)?.key)
        let sheetKey = try XCTUnwrap((secondary.viewControllers.first as? RouteController)?.key)
        let secondaryBack = try XCTUnwrap(p.navigationHost.observation()["nativeBack"] as? String)
        XCTAssertEqual(secondaryBack, secondary.view.accessibilityIdentifier)
        XCTAssertNotEqual(secondaryBack, backgroundBack)
        let scroll = try XCTUnwrap(try node(session, "long-scroll").scroll)
        scroll.setContentOffset(CGPoint(x: 0, y: 100), animated: false)
        let offset = scroll.contentOffset
        XCTAssertGreaterThan(offset.y, 0)
        try press(session, "long-open-edit")
        until("the secondary editor settles") { secondary.viewControllers.count == 3 && !agent.nativeInFlight() }
        let editor = try node(session, "edit-draft")
        XCTAssertTrue(editor.field?.isFirstResponder == true)
        XCTAssertNil(agent.type(["id": Int(editor.id), "text": "Secondary draft"])["error"])
        _ = secondary.popViewController(animated: true)
        XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
        until("Back returns within the sheet") { secondary.viewControllers.count == 2 && p.navigationHost.selectedKey == longKey && !agent.nativeInFlight() }
        XCTAssertTrue(p.navigationHost.modalNavigation === secondary)
        XCTAssertNotNil(secondary.view.window)
        let restoredScroll = try XCTUnwrap(try node(session, "long-scroll").scroll)
        XCTAssertEqual(restoredScroll.contentOffset.y, offset.y, accuracy: 0.5)
        XCTAssertEqual(primary.viewControllers, background)
        XCTAssertEqual(try stateSlots(session)["query"] as? String, "Secondary draft")
        _ = secondary.popViewController(animated: true)
        XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
        until("the sheet returns to its root") { secondary.viewControllers.count == 1 && p.navigationHost.selectedKey == sheetKey && !agent.nativeInFlight() }
        XCTAssertEqual(p.navigationHost.selectedKey, sheetKey, session.agent(#"{"op":"state"}"#))
        XCTAssertNil(p.navigationHost.observation()["nativeBack"] as? String)
        XCTAssertEqual(primary.viewControllers, background)
        _ = agent.back()
        until("the sheet dismisses") { p.navigationHost.modalNavigation == nil && !agent.nativeInFlight() }
        XCTAssertEqual(primary.viewControllers, background)
        XCTAssertEqual(p.navigationHost.observation()["nativeBack"] as? String, backgroundBack)
    }

    /// A sheet's bar puts the recognizer for the touch that restores the focus its menus set aside on the sheet, not
    /// on the page behind it (`MenuFocus.watch`)
    func testASheetsBarWatchesForTheNextTouchOnTheSheet() throws {
        guard UIApplication.shared.connectedScenes.contains(where: { $0 is UIWindowScene }) else {
            throw missing("scene", "the secondary navigation stack uses UIKit's presented sheet")
        }
        let session = try fixture("sheet-bar-touch", plan: "EXACT_PUSHED_TITLE_PLAN", fullScreen: true)
        let p = session.presenter, agent = Agent(session: session)
        try press(session, "home-open-inline")
        until("the background stack settles") { !agent.nativeInFlight() }
        try press(session, "inline-open-sheet")
        func watched(_ moment: String) throws {
            let bar = try XCTUnwrap(p.navigationHost.modalNavigation).navigationBar
            let page = p.port(of: bar)
            XCTAssertFalse(page === p.viewport, "the sheet's bar is over the sheet \(moment)")
            XCTAssertTrue((page.gestureRecognizers ?? []).contains { $0 is BarTouch }, "the sheet holds the recognizer \(moment)")
        }
        // As soon as the sheet holds its navigation, before a later route pass could place the recognizer
        until("the sheet holds its navigation") { p.navigationHost.modalNavigation?.view.superview != nil }
        try watched("from its first frame")
        until("the sheet's own navigation settles") { !agent.nativeInFlight() }
        try watched("once it settles")
    }

    /// A sheet dismissed while a route is pushed inside it goes whole, back to
    /// the route beneath it, as its swipe down and a tap behind it do.
    func testDismissingASheetFromARoutePushedInsideItLeavesTheWholeSheet() throws {
        guard UIApplication.shared.connectedScenes.contains(where: { $0 is UIWindowScene }) else {
            throw missing("scene", "the secondary navigation stack uses UIKit's presented sheet")
        }
        let session = try fixture("pushed-inside-dismissal", plan: "EXACT_PUSHED_TITLE_PLAN", fullScreen: true)
        let p = session.presenter, agent = Agent(session: session)
        try press(session, "home-open-inline")
        until("the background stack settles") { !agent.nativeInFlight() }
        let primary = try XCTUnwrap(p.navigationHost.primaryNavigation)
        let background = primary.viewControllers
        let inlineKey = try XCTUnwrap((primary.topViewController as? RouteController)?.key)
        try press(session, "inline-open-sheet")
        until("the sheet's own navigation settles") { p.navigationHost.modalNavigation != nil && !agent.nativeInFlight() }
        let secondary = try XCTUnwrap(p.navigationHost.modalNavigation)
        try press(session, "sheet-open-long")
        until("the push inside the sheet settles") { secondary.viewControllers.count == 2 && !agent.nativeInFlight() }
        XCTAssertEqual(p.modalHost.agentDismiss(), "", "the sheet is dismissed from the route pushed inside it")
        until("the sheet dismisses") { p.navigationHost.modalNavigation == nil && !agent.nativeInFlight() }
        XCTAssertEqual(p.navigationHost.selectedKey, inlineKey)
        XCTAssertEqual(primary.viewControllers, background)
    }

    func testBackHistoryUsesTheChosenDestinationInThePrimaryStack() throws {
        guard UIApplication.shared.connectedScenes.contains(where: { $0 is UIWindowScene }) else {
            throw missing("scene", "native Back history uses UIKit's completed transition")
        }
        let session = try fixture("primary-back-history", plan: "EXACT_PUSHED_TITLE_PLAN", fullScreen: true)
        let agent = Agent(session: session)
        for target in ["home-open-inline", "inline-open-long", "long-open-edit"] {
            try press(session, target)
            XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
        }
        let nav = try XCTUnwrap(session.presenter.navigationHost.primaryNavigation)
        try checkHistoryJump(session, in: nav, destination: "/inline")
    }

    func testBackHistoryMenuInThePrimaryStack() throws {
        guard hostedWindowScene() != nil else {
            throw missing("scene", "Back history is opened with a real long press")
        }
        guard ProcessInfo.processInfo.environment["EXACT_TOUCH_PORT"] != nil else {
            throw missing("touch", "build.mjs --test --ios starts the XCTest touch runner")
        }
        for authoredNavigate in [false, true] {
            let session = try fixture("primary-back-history-menu-\(authoredNavigate)", fullScreen: true)
            defer { session.destroy(); window?.isHidden = true }
            for target in ["detail", "detail-chat", "chat-detail", "detail-chat"] {
                try press(session, target)
                XCTAssertEqual(Agent(session: session).clock(["settle": true])["settled"] as? Bool, true)
            }
            try checkHistoryMenu(session, in: XCTUnwrap(session.presenter.navigationHost.primaryNavigation), authoredNavigate: authoredNavigate)
        }
    }

    func testBackHistoryMenuInThePresentedStack() throws {
        guard hostedWindowScene() != nil else {
            throw missing("scene", "Back history is opened inside UIKit's sheet")
        }
        guard ProcessInfo.processInfo.environment["EXACT_TOUCH_PORT"] != nil else {
            throw missing("touch", "build.mjs --test --ios starts the XCTest touch runner")
        }
        for authoredNavigate in [false, true] {
            let session = try fixture("presented-back-history-menu-\(authoredNavigate)", fullScreen: true)
            defer { session.destroy(); window?.isHidden = true }
            let agent = Agent(session: session)
            XCTAssertTrue(session.navigate("/detail"))
            XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
            let primary = try XCTUnwrap(session.presenter.navigationHost.primaryNavigation), background = primary.viewControllers
            XCTAssertTrue(session.navigate("/sheet"))
            XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
            for target in ["sheet-detail", "detail-chat", "chat-detail", "detail-chat"] {
                try press(session, target)
                XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
            }
            let secondary = try XCTUnwrap(session.presenter.navigationHost.modalNavigation)
            try checkHistoryMenu(session, in: secondary, authoredNavigate: authoredNavigate)
            XCTAssertTrue(session.presenter.navigationHost.modalNavigation === secondary)
            XCTAssertEqual(primary.viewControllers, background)
        }
    }

    private func checkHistoryMenu(_ session: ExactSession, in nav: UINavigationController, authoredNavigate: Bool) throws {
        let original = nav.viewControllers
        XCTAssertEqual(original.count, 5)
        let routes = try original.map { try XCTUnwrap($0 as? RouteController) }
        let chat = routes[2]
        let heading = try XCTUnwrap(HeaderShape.bar(of: chat.node)?.heading)
        session.presenter.apply(wireBatch([
            ["op": "props", "id": heading.id, "set": ["text": ""]],
            ["op": "props", "id": chat.node.id, "set": ["headTitle": "Conversation"]]
        ]))
        XCTAssertEqual(chat.navigationItem.title, "")
        XCTAssertEqual(chat.navigationItem.backButtonTitle, "Conversation")
        XCTAssertEqual(chat.navigationItem.backButtonDisplayMode, .minimal)
        let root = try node(session, "navigation")
        if !authoredNavigate { root.handlers.remove("navigate") }
        let journalBefore = session.agent(#"{"op":"logs","since":0}"#)
        let touch = try TouchRunner(self)
        defer { touch.connection.cancel() }
        func elements() throws -> [[String: Any]] {
            try XCTUnwrap(touch.ask(["op": "tree"])["elements"] as? [[String: Any]])
        }
        let before = try elements()
        let container = try XCTUnwrap(session.presenter.navigationHost.observation()["nativeBack"] as? String)
        let owner = try XCTUnwrap(before.firstIndex { $0["identifier"] as? String == container })
        let depth = try XCTUnwrap(before[owner]["depth"] as? Int)
        let buttons = before.dropFirst(owner + 1).prefix { ($0["depth"] as? Int ?? 0) > depth }
            .filter { $0["identifier"] as? String == "BackButton" && $0["type"] as? String == "Button" }
        let back = try XCTUnwrap(buttons.count == 1 ? buttons.first : nil, "the active navigation container holds \(buttons.count) Back buttons")
        func at(_ element: [String: Any]) throws -> [String: Any] {
            let frame = try XCTUnwrap(element["frame"] as? [Double])
            return try TouchRunner.aim(CGPoint(x: frame[0] + frame[2] / 2, y: frame[1] + frame[3] / 2), in: XCTUnwrap(window))
        }
        let window = try XCTUnwrap(window)
        var hold = try at(back)
        let away = try TouchRunner.aim(CGPoint(x: window.bounds.width * 0.7, y: window.bounds.height * 0.85), in: window)
        hold.merge(["op": "drag", "to": away["point"]!, "screenTo": away["screen"]!, "press": 2.4, "hold": 0.3, "velocity": 600.0]) { _, new in new }
        XCTAssertEqual(try touch.ask(hold)["done"] as? Bool, true)
        XCTAssertEqual(nav.viewControllers, original, "releasing away dismisses without a pop")
        XCTAssertEqual(session.agent(#"{"op":"logs","since":0}"#).components(separatedBy: "(back)").count,
                       journalBefore.components(separatedBy: "(back)").count)
        var select = try at(back)
        select.merge(["op": "drag", "to": select["point"]!, "screenTo": select["screen"]!, "press": 0.8, "hold": 0.0, "velocity": 0.0]) { _, new in new }
        XCTAssertEqual(try touch.ask(select)["done"] as? Bool, true)
        let after = try elements()
        let observations: [String: Any] = ["runtime": UIDevice.current.systemVersion, "screen": try touch.ask(["op": "screen"]),
                                          "button": back, "dismiss": hold, "select": select, "elements": after]
        let evidence = XCTAttachment(data: try JSONSerialization.data(withJSONObject: observations, options: [.prettyPrinted, .sortedKeys]), uniformTypeIdentifier: "public.json")
        evidence.name = "Back history after the XCTest long press"
        evidence.lifetime = .keepAlways
        add(evidence)
        guard let menu = after.firstIndex(where: { $0["type"] as? String == "Menu" }) else {
            throw XCTSkip("UIKit exposed no Back-history menu to XCTest on \(UIDevice.current.systemVersion); the interaction is unqualified. Native stack: \(nav.viewControllers.compactMap { ($0 as? RouteController)?.key })")
        }
        XCTAssertEqual(nav.viewControllers, original, "opening history must not perform an adjacent Back")
        let menuDepth = try XCTUnwrap(after[menu]["depth"] as? Int)
        let contents = after.dropFirst(menu + 1).prefix { ($0["depth"] as? Int ?? 0) > menuDepth }
        let rows = contents.filter { ["MenuItem", "Button"].contains($0["type"] as? String ?? "") }
        XCTAssertEqual(Array(rows.prefix(3).compactMap { $0["label"] as? String }), ["Detail", "Conversation", "Detail"])
        let entries = rows.filter { $0["label"] as? String == "Detail" }
        XCTAssertEqual(entries.count, 2, "the menu contains both visits to /detail")
        var tap = try at(XCTUnwrap(entries.last))
        tap["op"] = "tap"
        XCTAssertEqual(try touch.ask(tap)["done"] as? Bool, true)
        XCTAssertEqual(Agent(session: session).clock(["settle": true])["settled"] as? Bool, true)
        // The authored handler uses go(URL), which resolves the most recent matching visit.
        let expected = Array(original.prefix(authoredNavigate ? 4 : 2))
        let target = try XCTUnwrap(expected.last as? RouteController)
        XCTAssertEqual(nav.viewControllers, expected)
        XCTAssertEqual(session.presenter.navigationHost.selectedKey, target.key)
        XCTAssertEqual(root.props["navigationKey"], target.key)
        XCTAssertEqual(session.routerOp?["url"] as? String, "/detail")
        let journalAfter = session.agent(#"{"op":"logs","since":0}"#)
        XCTAssertEqual(journalAfter.components(separatedBy: "(follow)").count - journalBefore.components(separatedBy: "(follow)").count, authoredNavigate ? 1 : 0)
        XCTAssertEqual(journalAfter.components(separatedBy: "(back)").count, journalBefore.components(separatedBy: "(back)").count)
    }

    func testBackHistoryFinishesHeaderSearchBeforeDispatching() throws {
        guard hostedWindowScene() != nil else {
            throw missing("scene", "header search commits through UIKit's responder lifecycle")
        }
        for query in ["history", "redirect", "replace"] {
            let session = try fixture("search-back-history-\(query)", plan: "EXACT_PUSHED_TITLE_PLAN", fullScreen: true)
            defer { session.destroy(); window?.isHidden = true }
            let agent = Agent(session: session)
            for target in ["home-open-inline", "inline-open-long", "long-open-seek"] {
                try press(session, target)
                XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
            }
            let nav = try XCTUnwrap(session.presenter.navigationHost.primaryNavigation), original = nav.viewControllers
            let search = try XCTUnwrap(nav.topViewController?.navigationItem.searchController)
            let field = search.searchBar.searchTextField
            until("the source's search field takes focus") { field.isFirstResponder }
            let input = try node(session, "seek-search")
            field.insertText(query)
            until("typing reaches the app before Back") { input.props["value"] == query }
            until("the source's search presentation settles") {
                search.isActive && !search.isBeingPresented && search.transitionCoordinator == nil
            }
            XCTAssertEqual(original.count, 4)
            let destination = try XCTUnwrap(original.dropFirst().first)
            let popped = try XCTUnwrap(nav.popToViewController(destination, animated: true))
            XCTAssertEqual(popped.count, 2)
            XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
            if query == "redirect" {
                XCTAssertEqual(Array(nav.viewControllers.prefix(3)), Array(original.prefix(3)))
                XCTAssertEqual(nav.viewControllers.count, 4)
                XCTAssertEqual((nav.topViewController as? RouteController)?.node.props["testId"], "route-find")
                XCTAssertEqual(session.routerOp?["url"] as? String, "/find")
            } else {
                XCTAssertEqual(nav.viewControllers, Array(original.prefix(2)))
                XCTAssertEqual(session.routerOp?["url"] as? String, "/inline")
            }
            XCTAssertEqual(session.presenter.navigationHost.selectedKey, (nav.topViewController as? RouteController)?.key)
            XCTAssertFalse(field.isFirstResponder)
            let slots = try stateSlots(session)
            XCTAssertEqual(slots["searchBlurs"] as? Int, 1)
            XCTAssertEqual(slots["searchChanges"] as? Int, 1)
            XCTAssertEqual(slots["committedQuery"] as? String, query)
            XCTAssertEqual(slots["query"] as? String, query)
        }
    }

    func testCancellingHeaderSearchClearsTheLiveQuery() throws {
        guard hostedWindowScene() != nil else {
            throw missing("scene", "native search cancellation uses UIKit's presented controls")
        }
        // Duo's inner-display Close dismisses the controller without the bar's Cancel action;
        // the bar's Cancel action is checked on the primary stack.
        let cases: [(submitted: Bool, presented: Bool, cancelButton: Bool)] = [
            (false, false, false), (false, false, true), (false, true, false),
            (true, false, false), (true, false, true), (true, true, false),
        ]
        for (submitted, presented, cancelButton) in cases {
            let variant = "submitted \(submitted), presented \(presented), cancel button \(cancelButton)"
            let session = try fixture("cancel-header-search-\(submitted)-\(presented)-\(cancelButton)", plan: "EXACT_PUSHED_TITLE_PLAN", fullScreen: true)
            defer { session.destroy(); window?.isHidden = true }
            let agent = Agent(session: session)
            if presented {
                try press(session, "home-open-sheet")
                XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true, variant)
            }
            try press(session, presented ? "sheet-open-seek" : "home-open-seek")
            XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true, variant)
            let navigation = try XCTUnwrap(presented ? session.presenter.navigationHost.modalNavigation : session.presenter.navigationHost.primaryNavigation, variant)
            let item = try XCTUnwrap(navigation.topViewController?.navigationItem, variant)
            let search = try XCTUnwrap(item.searchController, variant), field = search.searchBar.searchTextField
            until("the search field takes focus (\(variant))") { field.isFirstResponder }
            let input = try node(session, "seek-search")
            field.insertText("cancel-query")
            until("the app hears the query (\(variant))") { input.props["value"] == "cancel-query" }
            until("search presentation settles (\(variant))") { search.isActive && !search.isBeingPresented && search.transitionCoordinator == nil }
            if submitted {
                search.searchBar.delegate?.searchBarSearchButtonClicked?(search.searchBar)
                until("Search ends editing without closing the search (\(variant))") { !field.isFirstResponder }
                XCTAssertTrue(search.isActive, variant)
                XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true, variant)
            }
            let before = try stateSlots(session)
            let blurs = try XCTUnwrap(before["searchBlurs"] as? Int), changes = try XCTUnwrap(before["searchChanges"] as? Int)
            XCTAssertEqual(before["searching"] as? Bool, !submitted, variant)
            if cancelButton {
                func buttons(in view: UIView) -> [UIButton] {
                    ((view as? UIButton).map { [$0] } ?? []) + view.subviews.flatMap { buttons(in: $0) }
                }
                let controls = buttons(in: try XCTUnwrap(window))
                // UIKit's registered cancellation action; its projected button has alpha zero on Duo
                let cancel = controls.filter { button in button.allTargets.contains { ($0 as AnyObject) === search.searchBar } }
                XCTAssertEqual(cancel.count, 1, "UIKit exposes one control owned by this search (\(variant))")
                guard cancel.count == 1 else { return }
                XCTAssertNotNil(cancel[0].actions(forTarget: search.searchBar, forControlEvent: .touchUpInside), variant)
                cancel[0].sendActions(for: .touchUpInside)
            } else {
                search.isActive = false
            }
            until("UIKit dismisses the search (\(variant))") { !search.isActive && !search.isBeingDismissed && !field.isFirstResponder }
            XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true, variant)
            XCTAssertEqual(input.props["value"], "", variant)
            XCTAssertEqual(search.searchBar.text ?? "", "", variant)
            XCTAssertTrue(item.hidesSearchBarWhenScrolling, variant)
            XCTAssertEqual(session.routerOp?["url"] as? String, "/seek", variant)
            XCTAssertNotNil(navigation.view.window, "closing search keeps its navigation stack on screen (\(variant))")
            let slots = try stateSlots(session)
            XCTAssertEqual(slots["searchBlurs"] as? Int, blurs + (submitted ? 0 : 1), "\(variant), before: \(blurs)")
            XCTAssertEqual(slots["searchChanges"] as? Int, changes + 1, "\(variant), before: \(changes)")
            XCTAssertEqual(slots["committedQuery"] as? String, "", variant)
        }
    }

    func testBackHistoryUsesTheChosenDestinationInThePresentedStack() throws {
        guard UIApplication.shared.connectedScenes.contains(where: { $0 is UIWindowScene }) else {
            throw missing("scene", "native Back history uses the sheet's completed transition")
        }
        let session = try fixture("secondary-back-history", plan: "EXACT_PUSHED_TITLE_PLAN", fullScreen: true)
        let p = session.presenter, agent = Agent(session: session)
        for target in ["home-open-inline", "inline-open-sheet", "sheet-open-long", "long-open-find", "find-open-edit"] {
            try press(session, target)
            XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
        }
        let primary = try XCTUnwrap(p.navigationHost.primaryNavigation), background = primary.viewControllers
        let secondary = try XCTUnwrap(p.navigationHost.modalNavigation)
        try checkHistoryJump(session, in: secondary, destination: "/sheet", remaining: 1)
        XCTAssertNil(p.navigationHost.observation()["nativeBack"] as? String)
        XCTAssertTrue(p.navigationHost.modalNavigation === secondary)
        XCTAssertEqual(primary.viewControllers, background)
    }

    func testBackHistoryNavigatesWithoutPressingTheSourcesBackControl() throws {
        guard UIApplication.shared.connectedScenes.contains(where: { $0 is UIWindowScene }) else {
            throw missing("scene", "native Back history uses UIKit's completed transition")
        }
        for authoredNavigate in [true, false] {
            let session = try fixture("authored-back-history-\(authoredNavigate)", fullScreen: true)
            for location in ["/detail", "/plain", "/chat"] {
                XCTAssertTrue(session.navigate(location))
                XCTAssertEqual(Agent(session: session).clock(["settle": true])["settled"] as? Bool, true)
            }
            let root = try node(session, "navigation")
            if !authoredNavigate { root.handlers.remove("navigate") }
            let journalBefore = session.agent(#"{"op":"logs","since":0}"#)
            let nav = try XCTUnwrap(session.presenter.navigationHost.primaryNavigation)
            try checkHistoryJump(session, in: nav, destination: "/detail")
            let journalAfter = session.agent(#"{"op":"logs","since":0}"#)
            XCTAssertEqual(journalAfter.components(separatedBy: "(follow)").count - journalBefore.components(separatedBy: "(follow)").count, authoredNavigate ? 1 : 0)
            XCTAssertEqual(journalAfter.components(separatedBy: "(back)").count, journalBefore.components(separatedBy: "(back)").count,
                           "a history jump does not press the source's one-step Back control")
            session.destroy()
        }
    }

    func testANavigationDuringTheNativePopKeepsTheAppsNewerRoute() throws {
        guard UIApplication.shared.connectedScenes.contains(where: { $0 is UIWindowScene }) else {
            throw missing("scene", "the app navigates during UIKit's animated pop")
        }
        for remaining in [2, 3] {
            let session = try fixture("back-during-navigation-\(remaining)", plan: "EXACT_PUSHED_TITLE_PLAN", fullScreen: true)
            let agent = Agent(session: session)
            for target in ["home-open-inline", "inline-open-long", "long-open-edit"] {
                try press(session, target)
                XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
            }
            let nav = try XCTUnwrap(session.presenter.navigationHost.primaryNavigation)
            let original = nav.viewControllers
            _ = nav.popToViewController(original[remaining - 1], animated: true)
            XCTAssertNotNil(nav.transitionCoordinator, "the app navigates before UIKit finishes")
            XCTAssertTrue(session.navigate("/short"))
            let selected = session.presenter.navigationHost.selectedKey
            XCTAssertEqual(session.routerOp?["url"] as? String, "/short")
            XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
            XCTAssertEqual(session.routerOp?["url"] as? String, "/short")
            XCTAssertEqual(session.presenter.navigationHost.selectedKey, selected)
            XCTAssertEqual(Array(nav.viewControllers.prefix(original.count)), original)
            XCTAssertEqual(nav.viewControllers.count, original.count + 1)
            session.destroy()
        }
    }

    func testAHistoryDestinationWithoutARouterVisitRestoresTheDeclaredStack() throws {
        guard UIApplication.shared.connectedScenes.contains(where: { $0 is UIWindowScene }) else {
            throw missing("scene", "a refused history jump reconciles UIKit's stack")
        }
        let session = try fixture("back-history-refused", plan: "EXACT_PUSHED_TITLE_PLAN", fullScreen: true)
        let p = session.presenter, agent = Agent(session: session)
        for target in ["home-open-inline", "inline-open-long", "long-open-edit"] {
            try press(session, target)
            XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
        }
        let nav = try XCTUnwrap(p.navigationHost.primaryNavigation), original = nav.viewControllers
        let destination = try XCTUnwrap(original[1] as? RouteController)
        destination.node.props["navigationKey"] = "authored-inline"
        p.navigationHost.sync(wireBatch([]))
        _ = nav.popToViewController(destination, animated: true)
        XCTAssertEqual(agent.clock(["settle": true])["settled"] as? Bool, true)
        XCTAssertEqual(nav.viewControllers, original)
        XCTAssertEqual(p.navigationHost.selectedKey, (original.last as? RouteController)?.key)
        XCTAssertEqual(session.routerOp?["url"] as? String, "/edit")
        XCTAssertTrue(session.agent(#"{"op":"logs","since":0}"#).contains("the destination has no router visit"))
    }

    private func checkHistoryJump(_ session: ExactSession, in nav: UINavigationController, destination: String, remaining: Int = 2) throws {
        XCTAssertEqual(nav.viewControllers.count, 4, "a history jump can skip more than one route")
        let expected = Array(nav.viewControllers.prefix(remaining))
        let target = try XCTUnwrap(expected.last as? RouteController)
        let popped = try XCTUnwrap(nav.popToViewController(target, animated: true))
        XCTAssertEqual(popped.count, 4 - remaining)
        XCTAssertEqual(Agent(session: session).clock(["settle": true])["settled"] as? Bool, true)
        XCTAssertEqual(nav.viewControllers, expected, "the router must not reintroduce routes UIKit skipped")
        XCTAssertEqual(session.presenter.navigationHost.selectedKey, target.key)
        XCTAssertEqual(session.routerOp?["url"] as? String, destination)
    }

    /// Nothing presenting: the agent's wait after an input returns at once.
    func testTheWaitReturnsAtOnceWithNoSheetMoving() throws {
        let session = try fixture("sheet-wait-idle")
        let started = Date()
        XCTAssertTrue(session.agentInstance.awaitTransitions())
        XCTAssertLessThan(Date().timeIntervalSince(started), 0.1)
    }

    /// The menu pushed over Sheet while Sheet is still being presented (a
    /// drive's taps a few milliseconds apart, the Bluesky clone's prompt over
    /// its muted words sheet) waits: UIKit presents from the topmost
    /// controller only once it has finished presenting, so the second route
    /// is in the tree and not yet on screen, and the agent's wait after the
    /// input covers it. This window ends no presentation (see
    /// ModalDetentIOSTests), so the wait ends at its bound, saying so; the
    /// sheets presented in order, and closed, are driven by
    /// `scripts/smoke-native.mjs` on a simulator.
    func testASheetOverAPresentingSheetWaitsAndTheAgentWaitsWithIt() throws {
        let session = try fixture("sheet-over-presenting-sheet")
        let modals = session.presenter.modalHost
        try press(session, "sheet")
        XCTAssertEqual(presented().count, 1, "Sheet is being presented")
        XCTAssertTrue(modals.inTransition)
        try press(session, "sheet-menu")
        XCTAssertNotNil(try node(session, "menu-close"), "the menu's route is in the tree")
        XCTAssertEqual(presented().count, 1, "the menu waits while Sheet presents")
        XCTAssertEqual(modals.routes.map { $0.node.props["testId"] }, ["route-sheet"])
        let started = Date()
        XCTAssertFalse(session.agentInstance.awaitTransitions(bound: 0.3), "the wait covers Sheet still presenting")
        XCTAssertGreaterThanOrEqual(Date().timeIntervalSince(started), 0.3)
    }

    func testUIKitDismissalWithoutDelegateCallbackRestoresBackgroundInput() throws {
        guard hostedWindowScene() != nil else {
            throw missing("scene", "UIKit must present and dismiss the sheet")
        }
        let session = try fixture("dismissal-without-delegate", fullScreen: true)
        let presenter = session.presenter
        let modals = presenter.modalHost
        let agent = Agent(session: session)
        let background = try XCTUnwrap(presenter.navigationHost.primaryOwner?.view)
        XCTAssertTrue(background.isUserInteractionEnabled)
        XCTAssertFalse(background.accessibilityElementsHidden)

        try press(session, "sheet")
        until("the sheet is visible") { modals.active && !agent.nativeInFlight() }
        let sheet = try XCTUnwrap(presented().last)
        let owner = try XCTUnwrap(sheet.presentingViewController)
        XCTAssertFalse(background.isUserInteractionEnabled)
        XCTAssertTrue(background.accessibilityElementsHidden)

        owner.dismiss(animated: true)
        until("the dismissed sheet no longer owns the background") { !modals.active && !agent.nativeInFlight() }
        XCTAssertNil(owner.presentedViewController)
        XCTAssertTrue(background.isUserInteractionEnabled)
        XCTAssertFalse(background.accessibilityElementsHidden)

        let openSheet = try node(session, "sheet")
        XCTAssertNil(agent.tap(["id": Int(openSheet.id)])["error"])
        until("a tap can open the sheet again") { modals.active && !agent.nativeInFlight() }
    }

    /// LLP 1035.001 D1: a root whose key names no route keeps what is left of
    /// the stack it showed. Chat-rooms (bake-off round 6) keyed its list route
    /// "rooms" while its root named the visit, `${top(nav).id}`, "0" at the
    /// stack's root: its new-room sheet opened, and Cancel (the sheet's route
    /// gone, the key "0" again) left the sheet presented over a blank screen and
    /// the list inactive beneath it. Now the list is selected again and live,
    /// and the sheet, its route gone, is owed its close. Batches as the
    /// runner writes them, to a session whose boot was refused: a view's
    /// first fit boots its session (a navigation transition's end fits it,
    /// in the batch that installs the stack), and here that would be the
    /// test host's baked plan over these batches. A refused boot boots
    /// nothing again (LLP 1031 D8).
    func testASheetWhoseRouteLeftWhileTheRootNamesNoRouteClosesAndLeavesItsBackgroundLive() throws {
        let session = ExactApp.shared.makeSession(label: "sheet-closed-root-names-none")
        sessions.append(session)
        XCTAssertNotNil(session.boot(plan: Data(), size: CGSize(width: 402, height: 874)).error, "no plan in no bytes")
        let view = ExactView(session: session)
        let host = UIViewController()
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        let window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
        window.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        view.frame = host.view.bounds
        self.window = window
        self.host = host
        session.presenter.viewport.frame = host.view.bounds
        // A sheet waits for the first drawn frame, which this window never draws.
        session.firstDrawMs = ExactEnv.wall()
        let apply = { (ops: [[String: Any]]) in session.presenter.apply(wireBatch(ops)) }
        let frame = { (id: Int) -> [String: Any] in ["op": "frame", "id": id, "x": 0.0, "y": 0.0, "w": 402.0, "h": 874.0] }
        apply([
            ["op": "create", "id": 1, "kind": "view", "props": ["navigationBack": "back", "navigationKey": "0"]], frame(1),
            ["op": "create", "id": 2, "kind": "view", "props": ["navigationKey": "rooms"]], frame(2),
            ["op": "create", "id": 3, "kind": "button", "handlers": ["press"], "props": ["testId": "room-1"]],
            ["op": "frame", "id": 3, "x": 0.0, "y": 100.0, "w": 402.0, "h": 44.0],
            ["op": "children", "id": 2, "ids": [3]],
            ["op": "children", "id": 1, "ids": [2]],
            ["op": "roots", "ids": [1]],
        ])
        let navigation = session.presenter.navigationHost
        let rooms = try XCTUnwrap(session.presenter.views[2]), row = try XCTUnwrap(session.presenter.views[3])
        XCTAssertFalse(navigation.isInactiveRoute(containing: row))
        // Open the sheet: the root names its visit, which its route carries.
        apply([
            ["op": "create", "id": 4, "kind": "view", "props": ["navigationKey": "1", "navigationPresentation": "modal"]], frame(4),
            ["op": "create", "id": 5, "kind": "button", "handlers": ["press"], "props": ["id": "back", "testId": "room-cancel"]],
            ["op": "frame", "id": 5, "x": 0.0, "y": 0.0, "w": 80.0, "h": 44.0],
            ["op": "children", "id": 4, "ids": [5]],
            ["op": "children", "id": 1, "ids": [2, 4]],
            ["op": "props", "id": 1, "set": ["navigationKey": "1"]],
        ])
        until("the new-room sheet is presented") { presented().count == 1 }
        XCTAssertEqual(navigation.selectedKey, "1")
        XCTAssertTrue(navigation.isInactiveRoute(containing: row), "the list is inert beneath the sheet")
        // Cancel: the sheet's route leaves, and the root names visit 0 again, which no route carries.
        apply([
            ["op": "children", "id": 4, "ids": []],
            ["op": "children", "id": 1, "ids": [2]],
            ["op": "destroy", "id": 5],
            ["op": "destroy", "id": 4],
            ["op": "props", "id": 1, "set": ["navigationKey": "0"]],
        ])
        XCTAssertEqual(navigation.selectedKey, "rooms", "the route left of the stack shown is selected")
        XCTAssertFalse(navigation.isInactiveRoute(containing: row), "the list is live again")
        XCTAssertTrue((navigation.primaryNavigation?.viewControllers.first as? RouteController)?.node === rooms)
        // This window finishes no presentation (ModalDetentIOSTests), so the sheet's close waits for it here,
        // owed; on a simulator the sheet goes and the list shows (`agent ios`: Cancel, then tap a room).
        XCTAssertTrue(navigation.syncOwed, "the sheet's close is owed")
    }
    func testAReplacementRoutePresentsBeforeAPageDialogResumes() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "route replacement needs a presented stack")
        }
        let session = ExactApp.shared.makeSession(label: "dialog-route-replacement")
        sessions.append(session)
        XCTAssertNotNil(session.boot(plan: Data(), size: CGSize(width: 402, height: 874)).error)
        let view = ExactView(session: session), host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        view.frame = host.view.bounds
        self.window = window
        self.host = host
        let p = session.presenter
        p.viewport.frame = host.view.bounds
        session.firstDrawMs = ExactEnv.wall()
        func frame(_ id: Int, _ height: Double = 874) -> [String: Any] {
            ["op": "frame", "id": id, "x": 0.0, "y": 0.0, "w": 402.0, "h": height]
        }
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view", "props": ["navigationBack": "back", "navigationKey": "home"]], frame(1),
            ["op": "create", "id": 2, "kind": "view", "props": ["navigationKey": "home"]], frame(2),
            ["op": "create", "id": 20, "kind": "view", "props": ["semanticTag": "dialog", "id": "form"]], frame(20, 180),
            ["op": "create", "id": 21, "kind": "input", "props": [:]], frame(21, 40),
            ["op": "children", "id": 20, "ids": [21]],
            ["op": "children", "id": 2, "ids": []],
            ["op": "children", "id": 1, "ids": [2, 20]], ["op": "roots", "ids": [1]],
        ]))
        p.apply(wireBatch([
            ["op": "create", "id": 4, "kind": "view", "props": ["navigationKey": "old", "navigationPresentation": "modal"]], frame(4),
            ["op": "children", "id": 1, "ids": [2, 20, 4]],
            ["op": "props", "id": 1, "set": ["navigationKey": "old"]],
        ]))
        until("the old route is presented") { presented().count == 1 && !p.modalHost.inTransition }
        p.dialogCommand("showModal", "form")
        until("the page dialog is over the old route") { presented().count == 2 && !p.menus.inTransition }
        let dialog = try XCTUnwrap(p.views[20])
        p.apply(wireBatch([
            ["op": "create", "id": 6, "kind": "view", "props": ["navigationKey": "replacement", "navigationPresentation": "modal"]], frame(6),
            ["op": "children", "id": 1, "ids": [2, 20, 6]],
            ["op": "destroy", "id": 4],
            ["op": "props", "id": 1, "set": ["navigationKey": "replacement"]],
        ]))
        until("the replacement route and restored dialog are both presented") {
            p.modalHost.routes.last?.node.id == 6 && presented().count == 2 && !p.modalHost.inTransition && !p.menus.inTransition
        }
        XCTAssertTrue(p.dialogHost.isOpen(dialog))
        XCTAssertTrue(p.dialogHost.top?.presentingViewController === p.modalHost.owner)
        XCTAssertEqual(p.navigationHost.selectedKey, "replacement")
    }

    func testModalPresentRefusalRollsBackStateAndUnblocksNavigation() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "modal presentation needs a window scene") }
        final class RefusingHostController: UIViewController {
            var refusePresent = true
            override func present(_ viewControllerToPresent: UIViewController, animated flag: Bool, completion: (() -> Void)? = nil) {
                if refusePresent { return }
                super.present(viewControllerToPresent, animated: flag, completion: completion)
            }
        }
        let session = ExactApp.shared.makeSession(label: "modal-refusal-rollback")
        sessions.append(session)
        XCTAssertNotNil(session.boot(plan: Data(), size: CGSize(width: 402, height: 874)).error)
        let view = ExactView(session: session), host = RefusingHostController()
        let window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        view.frame = host.view.bounds
        self.window = window
        self.host = host
        let p = session.presenter
        p.viewport.frame = host.view.bounds
        session.firstDrawMs = ExactEnv.wall()
        until("mounted") { !p.navigationHost.defersFocus }
        func frame(_ id: Int) -> [String: Any] { ["op": "frame", "id": id, "x": 0.0, "y": 0.0, "w": 402.0, "h": 874.0] }

        // canPresent rejects an off-window controller before even attempting present.
        let detached = UIViewController()
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view", "props": ["navigationBack": "back", "navigationKey": "home"]], frame(1),
            ["op": "create", "id": 2, "kind": "view", "props": ["navigationKey": "home"]], frame(2),
            ["op": "children", "id": 1, "ids": [2]], ["op": "roots", "ids": [1]],
        ]))
        XCTAssertFalse(p.modalHost.canPresent(from: detached, route: try XCTUnwrap(p.views[2])))

        // Navigate to a modal route while host.present refuses without invoking completion.
        p.apply(wireBatch([
            ["op": "create", "id": 3, "kind": "view", "props": ["navigationKey": "sheet", "navigationPresentation": "modal"]], frame(3),
            ["op": "children", "id": 1, "ids": [2, 3]],
            ["op": "props", "id": 1, "set": ["navigationKey": "sheet"]],
        ]))
        XCTAssertFalse(p.modalHost.inTransition, "refused present must not wedge inTransition")
        XCTAssertFalse(p.modalHost.defersFocus, "refused present must not wedge defersFocus")
        XCTAssertTrue(p.modalHost.controllers.isEmpty, "refused layer is rolled back")
        XCTAssertTrue(p.navigationHost.presentedNavigations.isEmpty, "refused navigation is retired")
        XCTAssertTrue(p.navigationHost.modalWaiting, "refused modal stays waiting for retry")
        XCTAssertFalse(p.navigationHost.pendingSync, "waiting modal does not hold pendingSync")
        XCTAssertFalse(p.navigationHost.defersFocus, "waiting modal does not defer focus")
        XCTAssertTrue(try XCTUnwrap(p.navigationHost.primaryOwner?.view).isUserInteractionEnabled, "background stays interactive")
        XCTAssertFalse(try XCTUnwrap(p.navigationHost.primaryOwner?.view).accessibilityElementsHidden, "background stays accessible")

        // Navigating elsewhere while refused is not frozen by the failed modal.
        p.apply(wireBatch([
            ["op": "props", "id": 1, "set": ["navigationKey": "home"]],
        ]))
        XCTAssertFalse(p.navigationHost.modalWaiting, "leaving the modal clears modalWaiting")
        XCTAssertEqual(p.navigationHost.selectedKey, "home")

        // Retry presenting the modal while refused, then clear refusal and verify presentationCleared presents it.
        p.apply(wireBatch([
            ["op": "props", "id": 1, "set": ["navigationKey": "sheet"]],
        ]))
        XCTAssertTrue(p.navigationHost.modalWaiting)
        host.refusePresent = false
        p.navigationHost.presentationCleared()
        until("the waiting modal route presents after refusal clears") {
            p.modalHost.routes.last?.node.id == 3 && !p.modalHost.inTransition
        }
    }

    func testModalRoutePresentsAutomaticallyAfterDialogDismisses() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "modal presentation needs a window scene") }
        let session = ExactApp.shared.makeSession(label: "modal-after-dialog")
        sessions.append(session)
        XCTAssertNotNil(session.boot(plan: Data(), size: CGSize(width: 402, height: 874)).error)
        let view = ExactView(session: session), host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        view.frame = host.view.bounds
        self.window = window
        self.host = host
        let p = session.presenter
        p.viewport.frame = host.view.bounds
        session.firstDrawMs = ExactEnv.wall()
        func frame(_ id: Int, _ height: Double = 874) -> [String: Any] {
            ["op": "frame", "id": id, "x": 0.0, "y": 0.0, "w": 402.0, "h": height]
        }
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view", "props": ["navigationBack": "back", "navigationKey": "home"]], frame(1),
            ["op": "create", "id": 2, "kind": "view", "props": ["navigationKey": "home"]], frame(2),
            ["op": "create", "id": 20, "kind": "view", "props": ["semanticTag": "dialog", "id": "form"]], frame(20, 180),
            ["op": "children", "id": 1, "ids": [2, 20]], ["op": "roots", "ids": [1]],
        ]))
        p.dialogCommand("showModal", "form")
        until("the dialog is presented on the primary owner") { presented().count == 1 && !p.menus.inTransition }

        // Navigate to a modal route while the dialog owns presentation.
        p.apply(wireBatch([
            ["op": "create", "id": 4, "kind": "view", "props": ["navigationKey": "sheet", "navigationPresentation": "modal"]], frame(4),
            ["op": "children", "id": 1, "ids": [2, 20, 4]],
            ["op": "props", "id": 1, "set": ["navigationKey": "sheet"]],
        ]))
        XCTAssertTrue(p.modalHost.controllers.isEmpty, "deferred while dialog is open")
        XCTAssertTrue(p.navigationHost.modalWaiting)
        XCTAssertFalse(p.navigationHost.inTransition)

        // Dismiss the dialog with no further Contract batch: the modal route presents automatically.
        p.dialogCommand("close", "form")
        until("the deferred modal route presents automatically after dialog dismissal") {
            p.modalHost.routes.last?.node.id == 4 && !p.modalHost.inTransition
        }
    }

    /// A press that closes a painted (top-layer) dialog and opens a
    /// full-screen route in one turn: the dialog leaves with no transition,
    /// and the route presents as soon as it is gone, with no later batch.
    func testFullScreenRoutePresentsAtOnceAfterATopLayerDialogCloses() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "modal presentation needs a window scene") }
        let session = ExactApp.shared.makeSession(label: "fullscreen-after-top-layer")
        sessions.append(session)
        XCTAssertNotNil(session.boot(plan: Data(), size: CGSize(width: 402, height: 874)).error)
        let view = ExactView(session: session), host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        view.frame = host.view.bounds
        self.window = window
        self.host = host
        let p = session.presenter
        p.viewport.frame = host.view.bounds
        session.firstDrawMs = ExactEnv.wall()
        func frame(_ id: Int, _ height: Double = 874) -> [String: Any] {
            ["op": "frame", "id": id, "x": 0.0, "y": 0.0, "w": 402.0, "h": height]
        }
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view", "props": ["navigationBack": "back", "navigationKey": "home"]], frame(1),
            ["op": "create", "id": 2, "kind": "view", "props": ["navigationKey": "home"]], frame(2),
            ["op": "create", "id": 20, "kind": "view", "props": ["semanticTag": "dialog", "id": "menu"]], frame(20, 180),
            ["op": "style", "id": 20, "style": ["background_color": [255, 255, 255, 255], "written": ["background_color"]]],
            ["op": "children", "id": 1, "ids": [2, 20]], ["op": "roots", "ids": [1]],
        ]))
        p.dialogCommand("showModal", "menu")
        until("the top-layer dialog is presented") { presented().count == 1 && !p.menus.inTransition }

        p.dialogCommand("close", "menu")
        p.apply(wireBatch([
            ["op": "create", "id": 5, "kind": "view", "props": ["navigationKey": "food", "navigationPresentation": "fullscreen"]], frame(5),
            ["op": "children", "id": 1, "ids": [2, 20, 5]],
            ["op": "props", "id": 1, "set": ["navigationKey": "food"]],
        ]))
        until("the full-screen route presents once the dialog is gone", 2) {
            p.modalHost.routes.last?.node.id == 5 && !p.modalHost.inTransition
        }
    }

    /// A route covered inside a modal presentation's own stack is not inert behind
    /// the presentation, so its header bar button stays enabled across a push and
    /// non-animated pop under the agent (#2802).
    func testModalHeaderButtonStaysEnabledAfterPushAndPopInsideModal() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "modal presentation needs a window scene") }
        let session = ExactApp.shared.makeSession(label: "modal-header-push-pop")
        sessions.append(session)
        XCTAssertNotNil(session.boot(plan: Data(), size: CGSize(width: 402, height: 874)).error)
        let view = ExactView(session: session), host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        view.frame = host.view.bounds
        self.window = window
        self.host = host
        let p = session.presenter
        p.viewport.frame = host.view.bounds
        session.firstDrawMs = ExactEnv.wall()
        func frame(_ id: Int, _ height: Double = 874) -> [String: Any] {
            ["op": "frame", "id": id, "x": 0.0, "y": 0.0, "w": 402.0, "h": height]
        }
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view", "props": ["navigationBack": "back", "navigationKey": "list"]], frame(1),
            ["op": "create", "id": 2, "kind": "view", "props": ["navigationKey": "home"]], frame(2),
            ["op": "create", "id": 3, "kind": "view", "props": ["navigationKey": "list", "navigationPresentation": "modal"]], frame(3),
            ["op": "create", "id": 4, "kind": "view", "props": ["semanticTag": "header"]], frame(4, 44),
            ["op": "create", "id": 5, "kind": "button", "props": ["testId": "close", "ariaLabel": "Close"], "handlers": ["press"]], frame(5, 44),
            ["op": "create", "id": 6, "kind": "text", "props": ["text": "Close"]], frame(6, 20),
            ["op": "create", "id": 7, "kind": "text", "props": ["text": "List", "accessibilityRole": "heading", "accessibilityLevel": "2"]], frame(7, 24),
            ["op": "children", "id": 5, "ids": [6]],
            ["op": "children", "id": 4, "ids": [5, 7]],
            ["op": "children", "id": 3, "ids": [4]],
            ["op": "children", "id": 1, "ids": [2, 3]],
            ["op": "roots", "ids": [1]],
        ]))
        until("the modal route presents with its navigation stack") {
            p.navigationHost.modalNavigation != nil && !p.modalHost.inTransition
        }
        let secondary = try XCTUnwrap(p.navigationHost.modalNavigation)
        let home = try XCTUnwrap(p.views[2])
        let close = try XCTUnwrap(p.views[5])
        let listController = try XCTUnwrap(secondary.viewControllers.first)
        XCTAssertTrue(home.inert, "background route under modal must be inert")
        XCTAssertFalse(close.inert, "modal header button must not be inert")
        XCTAssertEqual(listController.navigationItem.leftBarButtonItems?.first?.isEnabled, true)

        // Push a detail route inside the modal stack; UIKit detaches `list` from the window.
        p.apply(wireBatch([
            ["op": "create", "id": 8, "kind": "view", "props": ["navigationKey": "item"]], frame(8),
            ["op": "create", "id": 9, "kind": "view", "props": ["semanticTag": "header"]], frame(9, 44),
            ["op": "create", "id": 10, "kind": "text", "props": ["text": "Edit", "accessibilityRole": "heading", "accessibilityLevel": "2"]], frame(10, 24),
            ["op": "children", "id": 9, "ids": [10]],
            ["op": "children", "id": 8, "ids": [9]],
            ["op": "children", "id": 1, "ids": [2, 3, 8]],
            ["op": "props", "id": 1, "set": ["navigationKey": "item"]],
        ]))
        until("the detail route pushes inside the modal stack") {
            secondary.viewControllers.count == 2 && !p.navigationHost.inTransition
        }
        XCTAssertTrue(home.inert, "background route stays inert while pushed inside modal")
        XCTAssertFalse(close.inert, "covered route inside the top modal's stack is not inert behind the modal")
        XCTAssertEqual(listController.navigationItem.leftBarButtonItems?.first?.isEnabled, true)

        // Pop back to `list` without animation (as the agent does) and check Close stays enabled.
        p.apply(wireBatch([
            ["op": "children", "id": 1, "ids": [2, 3]],
            ["op": "remove", "id": 8],
            ["op": "remove", "id": 9],
            ["op": "remove", "id": 10],
            ["op": "props", "id": 1, "set": ["navigationKey": "list"]],
        ]))
        until("the detail route pops back to the modal root") {
            secondary.viewControllers.count == 1 && !p.navigationHost.inTransition
        }
        XCTAssertFalse(close.inert)
        XCTAssertEqual(listController.navigationItem.leftBarButtonItems?.first?.isEnabled, true)
    }

}
#endif
