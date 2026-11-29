#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// LLP 1127 D12 on UIKit: what N0's pop of N1 is, decided once as the collapsed split first shows the list, and the
/// author's choice of the empty detail after it (`navigationSplitRestore`).
extension SplitIOSTests {
    /// LLP 1127 D4, D12: a fold UIKit answers with the list while a book is selected is no Back, though the book
    /// declares one: N0's pop of N1 is decided as the collapsed split first shows the list after nesting N1, and a
    /// collapse nests none, so the router keeps the book and the unfold shows it again.
    func testAFoldAnsweredWithTheListIsNoBack() throws {
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .regular)
        let agent = Agent(session: session), navigation = session.presenter.navigationHost, split = try split(session)
        try tap(session, "row-a")
        until("a book beside the list") { split.detailRoutes.count == 1 && !agent.nativeInFlight() }
        let book = try XCTUnwrap(split.detailRoutes.first)
        proposals?.collapse = .primary
        try resize(CGSize(width: 402, height: 874), .compact)
        until("folded to the list") { split.controller.isCollapsed && !split.nested && !agent.nativeInFlight() }
        waitForMainQueue("the turn a Back would follow in")
        XCTAssertEqual(navigation.selectedKey, book.key, "the router keeps the book")
        XCTAssertTrue(split.kept.first === book, "UIKit holds it out of sight")
        XCTAssertNil(navigation.restDifference, "at rest")
        try resize(CGSize(width: 1100, height: 800), .regular)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        XCTAssertTrue(split.detailRoutes.first === book && split.shown.count == 2, "the book shows beside the list again")
    }

    /// LLP 1127 D12, §3: a Back the router refuses from an r1 that declares one leaves the router on r1, so UIKit's
    /// pop of N1 is undone and r1 shows again, nested in the list's stack; each later Back is r1's again, pressed once,
    /// and the one the router takes closes r1.
    func testABackTheRouterRefusesShowsTheDetailAgain() throws {
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-stuck")
        until("the page is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let stuck = try XCTUnwrap(split.detailRoutes.first), back = try node(session, "back-stuck").id
        var presses: [UInt32] = []
        let press = session.presenter.onPress
        session.presenter.onPress = { presses.append($0); press?($0) }
        defer { session.presenter.onPress = press }
        for refusal in 1...2 {
            split.list.popViewController(animated: true)
            until("UIKit's Back \(refusal) took the page off the list") { !split.nested }
            until("the page shows again") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
            XCTAssertEqual(presses, Array(repeating: back, count: refusal), "its Back, once for each")
            XCTAssertEqual(navigation.selectedKey, stuck.key, "the router keeps the page")
            XCTAssertNil(navigation.restDifference, "at rest")
        }
        split.list.popViewController(animated: true)
        until("the list shows") { !split.nested && !agent.nativeInFlight() }
        XCTAssertEqual(presses, [back, back, back], "its Back, a third time")
        XCTAssertNotEqual(navigation.selectedKey, stuck.key, "the router leaves the page")
        XCTAssertTrue(split.kept.isEmpty, "UIKit keeps nothing")
    }

    /// LLP 1127 D12: with `navigationSplitRestore="none"` on the stack's first route, UIKit's Back button from the page
    /// to the folded list is the page's own Back.
    func testUIKitsBackToTheListUnderRestoreNoneClosesThePage() throws {
        try closesUnderRestoreNone { split, _ in split.list.popViewController(animated: true) }
    }

    /// LLP 1127 D12: so is the agent's `back`.
    func testTheAgentsBackToTheListUnderRestoreNoneClosesThePage() throws {
        try closesUnderRestoreNone { _, agent in XCTAssertNil(agent.back()["error"], "the agent's Back is the page's own Back") }
    }

    /// LLP 1127 D12: the root's choice is read as a Back to the list is decided, so turning it to `"none"` while UIKit
    /// keeps the page sends no Back: the router keeps the page, and the unfold shows it.
    func testARestoreThatTurnsNoneLeavesAKeptPage() throws {
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-page")
        until("the page is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let page = try XCTUnwrap(split.detailRoutes.first)
        split.list.popViewController(animated: true)
        until("the list shows") { !split.nested && !agent.nativeInFlight() }
        XCTAssertTrue(split.kept.first === page, "UIKit keeps the page")
        try tap(session, "row-forget")
        untilRestoreNone(session)
        waitForMainQueue("the turn a Back would follow in")
        XCTAssertEqual(navigation.selectedKey, page.key, "the router keeps the page")
        XCTAssertTrue(split.kept.first === page, "UIKit still keeps it")
        XCTAssertNil(navigation.restDifference, "at rest")
        try resize(CGSize(width: 1100, height: 800), .regular)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        XCTAssertTrue(split.detailRoutes.first === page && split.shown.count == 2, "the page shows beside the list")
    }

    /// LLP 1127 D11, D12: under `navigationSplitRestore="none"`, UIKit's history choice of the list from a book's notes
    /// is a history selection to the list, which presses no Back control: the router leaves both, and an unfold shows
    /// the empty detail.
    func testAHistoryChoiceOfTheListUnderRestoreNoneLeavesTheDetail() throws {
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-forget")
        untilRestoreNone(session)
        try tap(session, "row-a")
        until("the book is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        try tap(session, "notes-a")
        until("the notes are pushed") { split.shown.count == 3 && !agent.nativeInFlight() }
        let root = try XCTUnwrap(split.list.stackRoutes.first as? RouteController)
        var presses: [UInt32] = []
        let press = session.presenter.onPress
        session.presenter.onPress = { presses.append($0); press?($0) }
        defer { session.presenter.onPress = press }
        split.list.popToRootViewController(animated: true)
        until("the list shows") { !split.nested && !agent.nativeInFlight() }
        XCTAssertEqual(navigation.selectedKey, root.key, "the router is at the list")
        XCTAssertEqual(presses, [], "no Back control is pressed")
        XCTAssertTrue(split.kept.isEmpty, "UIKit keeps nothing")
        XCTAssertNil(navigation.restDifference, "at rest")
        try resize(CGSize(width: 1100, height: 800), .regular)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        XCTAssertTrue(split.detailRoutes.isEmpty && split.shown.count == 1, "the empty detail beside the list")
    }

    /// LLP 1127 D12: a Back to the list is decided as UIKit's drag begins, so a root that turns to `"none"` while the
    /// finger is down changes nothing: the router keeps the page, and UIKit keeps it out of sight.
    func testARestoreThatTurnsNoneDuringTheDragLeavesThePage() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-page")
        until("the page is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let page = try XCTUnwrap(split.detailRoutes.first), forget = try node(session, "row-forget").id
        let pop = InteractivePop()
        navigation.setAppDelegate(split.list, pop)
        defer { navigation.setAppDelegate(split.list, nil) }
        pop.interactive = true
        let library = try XCTUnwrap(split.list.viewControllers.first)
        split.list.popViewController(animated: true)
        until("UIKit's drag shows the list beneath") { library.viewIfLoaded?.window != nil }
        pop.interaction.update(0.4)
        session.presenter.press(forget)
        untilRestoreNone(session)
        pop.interaction.finish()
        pop.interactive = false
        until("back at the list") { !split.nested && split.list.transitionCoordinator == nil && !agent.nativeInFlight() }
        waitForMainQueue("the turn a Back would follow in")
        XCTAssertEqual(navigation.selectedKey, page.key, "the router keeps the page")
        XCTAssertTrue(split.kept.first === page, "UIKit keeps it")
        XCTAssertNil(navigation.restDifference, "at rest")
    }

    /// LLP 1127 D14: a row's press owes the detail a reveal even when its sync waits past the press's end, here behind
    /// UIKit's pop to the folded list: the row of the page UIKit keeps shows the page again.
    func testARowsPressWhoseSyncWaitsPastItsEndShowsTheKeptPage() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-page")
        until("the page is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let page = try XCTUnwrap(split.detailRoutes.first)
        let row = try node(session, "row-page").id, list = try XCTUnwrap(split.list.stackRoutes.first?.view)
        split.list.popViewController(animated: true)
        XCTAssertTrue(navigation.changing, "UIKit's pop to the list is under way")
        navigation.listPress(row, in: list) { session.presenter.press(row) }
        XCTAssertTrue(split.presses.isEmpty, "the press ended")
        XCTAssertTrue(navigation.pendingSync, "and its sync waits for the pop")
        until("the page shows again") { split.nested && split.detailRoutes.first === page && !agent.nativeInFlight() }
    }

    /// Waits until the stack's first route says `navigationSplitRestore="none"`.
    private func untilRestoreNone(_ session: ExactSession) {
        until("the root says none") { session.presenter.views.values.contains { $0.props["navigationSplitRestore"] == "none" } }
    }

    /// Under `navigationSplitRestore="none"`, `back` from the page to the folded list takes the page out of the router
    /// and UIKit, and an unfold shows the empty detail.
    private func closesUnderRestoreNone(_ back: (SplitIOS, Agent) -> Void) throws {
        let session = try boot(), agent = Agent(session: session), navigation = session.presenter.navigationHost
        let split = try split(session)
        try tap(session, "row-forget")
        untilRestoreNone(session)
        try tap(session, "row-page")
        until("the page is pushed") { split.nested && split.shown.count == 2 && !agent.nativeInFlight() }
        let page = try XCTUnwrap(split.detailRoutes.first)
        back(split, agent)
        until("the list shows") { !split.nested && !agent.nativeInFlight() }
        XCTAssertNotEqual(navigation.selectedKey, page.key, "the router leaves the page")
        XCTAssertTrue(split.kept.isEmpty, "UIKit keeps nothing")
        XCTAssertNil(navigation.restDifference, "at rest")
        try resize(CGSize(width: 1100, height: 800), .regular)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        XCTAssertTrue(split.detailRoutes.isEmpty && split.shown.count == 1, "the empty detail beside the list")
    }

    /// The window at `size` and the size class `width`, as an unfolding display sets them.
    func resize(_ size: CGSize, _ width: UIUserInterfaceSizeClass) throws {
        let window = try XCTUnwrap(self.window)
        window.frame = CGRect(origin: .zero, size: size)
        window.rootViewController?.view.subviews.first?.frame = window.bounds
        window.traitOverrides.horizontalSizeClass = width
    }
}
#endif
