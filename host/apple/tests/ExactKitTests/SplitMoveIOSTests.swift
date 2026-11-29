#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation
@testable import ExactGroupedLists

/// LLP 1127 D15, D23 on UIKit: at a split's collapse or expansion question the
/// host reads the person's pops, finishes each column's own push or pop, N0's
/// and then N1's, and writes nothing else to the split until UIKit settles,
/// when it projects the router's visits. Each Back the person
/// committed reaches the app once:
/// bun host/apple/build.mjs --test --ios --only SplitIOSTests
extension SplitIOSTests {
    /// Collapse the split now, as a fold or a narrowing window does, with
    /// whatever its columns are doing in flight; `.regular` expands it.
    private func resizeNow(_ width: UIUserInterfaceSizeClass) throws {
        let window = try XCTUnwrap(self.window)
        window.traitOverrides.horizontalSizeClass = width
        window.updateTraitsIfNeeded()
        window.layoutIfNeeded()
    }

    /// The presses the controls `ids` receive from here on, in order.
    private func pressesOf(_ session: ExactSession, _ ids: [UInt32]) -> () -> [UInt32] {
        var presses: [UInt32] = []
        let press = session.presenter.onPress
        session.presenter.onPress = { id in
            if ids.contains(id) { presses.append(id) }
            press?(id)
        }
        addTeardownBlock { [weak session] in session?.presenter.onPress = press }
        return { presses }
    }

    /// Settled: the split is at rest, the pass after its move has run, and UIKit moves nothing.
    private func settled(_ session: ExactSession, _ split: SplitIOS, _ what: String, _ done: () -> Bool) {
        let agent = Agent(session: session), navigation = session.presenter.navigationHost
        until(what) { done() && split.atRest && !navigation.splitRest.owed && !agent.nativeInFlight() }
        waitForMainQueue("a Back the pass pressed")
    }

    /// The book's notes over the book, beside the list.
    private func notesBeside(_ session: ExactSession) throws -> SplitIOS {
        let split = try split(session), agent = Agent(session: session)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        try tap(session, "row-a")
        until("the book is in the detail") { split.shown.count == 2 && !agent.nativeInFlight() }
        try tap(session, "notes-a")
        until("its notes are pushed") { split.shown.count == 3 && !agent.nativeInFlight() }
        return split
    }

    /// @ref LLP 1127 D23 — the split collapses during N1's own animated pop,
    /// once it has begun, which crashes plain UIKit ("Layout requested for
    /// visible navigation bar"). The question finishes the pop, the notes'
    /// Back reaches the app once, and the book shows.
    func testACollapseDuringTheDetailsPopFinishesItAndBacksOnce() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        try collapseDuringTheNotesPop(begun: true)
    }

    /// The same in the turn the pop is asked for, before it has begun: it
    /// would begin at UIKit's next layout with N1 nested, which crashes too.
    func testACollapseInTheTurnOfTheDetailsPopFinishesItAndBacksOnce() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        try collapseDuringTheNotesPop(begun: false)
    }

    private func collapseDuringTheNotesPop(begun: Bool) throws {
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .regular)
        let split = try notesBeside(session)
        let notesBack = try node(session, "back-notes-a").id
        let backs = pressesOf(session, [notesBack, try node(session, "back-a").id])
        let book = try XCTUnwrap(split.detail.viewControllers.first)
        split.detail.popViewController(animated: true)
        if begun { until("the pop has begun") { book.viewIfLoaded?.window != nil } }
        XCTAssertNotNil(NavigationHost.pushOrPop(on: split.detail), "N1's own pop is in flight")
        try resizeNow(.compact)
        XCTAssertNil(NavigationHost.pushOrPop(on: split.detail), "the collapse's question finished the pop")
        settled(session, split, "collapsed at the book") { split.controller.isCollapsed && split.shown.count == 2 }
        XCTAssertEqual(backs(), [notesBack], "the notes' Back, once")
        XCTAssertTrue(has(session, "book-a") && !has(session, "notes-page"), "the router is at the book")
    }

    /// @ref LLP 1127 D23 — the split collapses during N1's own push of the
    /// notes, which plain UIKit crashes on too: the push ends at once and the
    /// notes show, with no Back.
    func testACollapseDuringTheDetailsPushFinishesItWithNoBack() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a push only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .regular)
        let split = try split(session), agent = Agent(session: session)
        until("expanded") { !split.controller.isCollapsed && !agent.nativeInFlight() }
        try tap(session, "row-a")
        until("the book is in the detail") { split.shown.count == 2 && !agent.nativeInFlight() }
        let backs = pressesOf(session, [try node(session, "back-a").id])
        try tap(session, "notes-a")
        until("the notes' push is in flight") { NavigationHost.pushOrPop(on: split.detail) != nil }
        try resizeNow(.compact)
        XCTAssertNil(NavigationHost.pushOrPop(on: split.detail), "the collapse's question finished the push")
        settled(session, split, "collapsed at the notes") { split.controller.isCollapsed && split.shown.count == 3 }
        XCTAssertEqual(backs(), [], "a push owes no Back")
        XCTAssertTrue(has(session, "notes-page"))
    }

    /// @ref LLP 1127 D23 — collapsed, N1 pops its notes and the split expands
    /// once the pop has begun, which crashes plain UIKit: the expansion's
    /// question finishes N1's pop, its Back reaches the app once, and the book
    /// shows beside the list.
    func testAnExpansionDuringTheDetailsPopFinishesItAndBacksOnce() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .compact)
        let split = try collapsedBook(session), agent = Agent(session: session)
        try tap(session, "notes-a")
        until("its notes are pushed") { split.shown.count == 3 && !agent.nativeInFlight() }
        let notesBack = try node(session, "back-notes-a").id
        let backs = pressesOf(session, [notesBack, try node(session, "back-a").id])
        let book = try XCTUnwrap(split.detail.viewControllers.first)
        split.detail.popViewController(animated: true)
        until("N1's pop has begun") { book.viewIfLoaded?.window != nil && NavigationHost.pushOrPop(on: split.detail) != nil }
        try resizeNow(.regular)
        settled(session, split, "expanded at the book") { !split.controller.isCollapsed && split.shown.count == 2 }
        XCTAssertEqual(backs(), [notesBack], "the notes' Back, once")
        XCTAssertTrue(has(session, "book-a") && !has(session, "notes-page"))
    }

    /// The same in the turn the pop is asked for, before it has begun. The
    /// question does not lay N1 out to begin it: inside an expansion's question
    /// that layout runs UIKit's scheduled expansion early, and UIKit traps
    /// ("expected scheduled transition"). UIKit then leaves the pop and its
    /// expansion waiting on a layout N1 never gets in no window; the next
    /// turn's check gives it one, the pop runs, the split expands with the book
    /// beside the list, and the notes' Back reaches the app once.
    func testAnExpansionInTheTurnOfTheDetailsPopBacksOnce() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .compact)
        let split = try collapsedBook(session), agent = Agent(session: session)
        try tap(session, "notes-a")
        until("its notes are pushed") { split.shown.count == 3 && !agent.nativeInFlight() }
        let notesBack = try node(session, "back-notes-a").id
        let backs = pressesOf(session, [notesBack, try node(session, "back-a").id])
        split.detail.popViewController(animated: true)
        try resizeNow(.regular)
        settled(session, split, "expanded at the book") { !split.controller.isCollapsed && split.shown.count == 2 }
        XCTAssertEqual(backs(), [notesBack], "the notes' Back, once")
        XCTAssertTrue(has(session, "book-a") && !has(session, "notes-page"), "the router is at the book")
        let window = try XCTUnwrap(self.window)
        XCTAssertLessThan(split.list.view.frame.width, window.bounds.width / 2, "the list in its column")
        XCTAssertNotNil(split.detail.viewIfLoaded?.window, "the book beside it")
    }

    /// @ref LLP 1127 D12, D23 — collapsed, the person's Back pops N1 off N0
    /// to the list, which is the book's own Back since the book declares one
    /// (D12), and the split expands once that pop has begun. The expansion's
    /// question ends N0's pop as completed: the book's Back reaches the app
    /// once, and the list shows beside the empty detail.
    func testAnExpansionDuringTheListsPopOfTheDetailBacksOnce() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .compact)
        let split = try collapsedBook(session)
        let backs = pressesOf(session, [try node(session, "back-a").id])
        split.list.popViewController(animated: true)
        until("N0's pop of N1 has begun") {
            NavigationHost.pushOrPop(on: split.list)?.viewController(forKey: .to)?.viewIfLoaded?.window != nil
        }
        try resizeNow(.regular)
        settled(session, split, "expanded at the list") { !split.controller.isCollapsed && split.detailRoutes.isEmpty }
        XCTAssertEqual(backs().count, 1, "the book's Back, once")
        XCTAssertFalse(has(session, "book-a"), "the router is at the list")
        let window = try XCTUnwrap(self.window)
        XCTAssertLessThan(split.list.view.frame.width, window.bounds.width / 2, "the list in its column")
        XCTAssertNotNil(split.detail.viewIfLoaded?.window, "the empty detail beside it")
    }

    /// The same pop asked for in the expansion's turn, before it has begun,
    /// which crashes plain UIKit as it expands
    /// ("UIViewControllerHierarchyInconsistency": N1's parent is still N0).
    /// The expansion's question ends N0's pop without laying it out, and
    /// UIKit's expansion then cancels it: the collapsed split never showed the
    /// list, so no Back reaches the app (D12), and the book shows beside the
    /// list.
    func testAnExpansionInTheTurnOfTheListsPopOfTheDetailKeepsTheBook() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .compact)
        let split = try collapsedBook(session)
        let backs = pressesOf(session, [try node(session, "back-a").id])
        split.list.popViewController(animated: true)
        try resizeNow(.regular)
        settled(session, split, "expanded at the book") { !split.controller.isCollapsed && split.detailRoutes.count == 1 }
        XCTAssertEqual(backs().count, 0, "no Back")
        XCTAssertTrue(has(session, "book-a"), "the router keeps the book")
        let window = try XCTUnwrap(self.window)
        XCTAssertLessThan(split.list.view.frame.width, window.bounds.width / 2, "the list in its column")
        XCTAssertNotNil(split.detail.viewIfLoaded?.window, "the book beside the list")
    }

    /// @ref LLP 1127 D23 — collapsed, N1 pops its notes and the split expands
    /// once the pop has begun. As the question's call ends that pop, the app's
    /// own delegate hears N1 show the book and pops N1 off N0: a pop asked for
    /// in the expansion's turn, which crashes plain UIKit unless N0 is finished
    /// too. The question tests N0 again after N1's call, UIKit then cancels the
    /// app's pop, and the book shows beside the list with only the notes' Back.
    func testAnExpansionFinishesAPopTheAppAsksForAsTheDetailsPopEnds() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .compact)
        let split = try collapsedBook(session), agent = Agent(session: session), navigation = session.presenter.navigationHost
        try tap(session, "notes-a")
        until("its notes are pushed") { split.shown.count == 3 && !agent.nativeInFlight() }
        let notesBack = try node(session, "back-notes-a").id
        let backs = pressesOf(session, [notesBack, try node(session, "back-a").id])
        let app = PopsTheDetailOffTheList(split.list)
        navigation.setAppDelegate(split.detail, app)
        defer { navigation.setAppDelegate(split.detail, nil) }
        let book = try XCTUnwrap(split.detail.viewControllers.first)
        split.detail.popViewController(animated: true)
        until("N1's pop has begun") { book.viewIfLoaded?.window != nil && NavigationHost.pushOrPop(on: split.detail) != nil }
        app.armed = true
        try resizeNow(.regular)
        XCTAssertTrue(app.popped, "the app popped N1 off N0 as the question's call ended N1's pop")
        settled(session, split, "expanded at the book") { !split.controller.isCollapsed && split.shown.count == 2 }
        XCTAssertEqual(backs(), [notesBack], "the notes' Back, once")
        XCTAssertTrue(has(session, "book-a"), "the router keeps the book")
        XCTAssertNotNil(split.detail.viewIfLoaded?.window, "the book beside the list")
    }

    /// @ref LLP 1127 D12, D15 — collapsed, the person's Back pops N1 off N0
    /// to the list, and the split expands in the turn that pop begins, before
    /// any call has told the router of it (as when its `willShow` comes during
    /// a sync, which follows no pop). The expansion's question reads the pop
    /// before UIKit moves N1, while N1's routes are not yet shown beside the
    /// list again: the book's Back reaches the app once.
    func testAnExpansionReadsTheListsPopOfTheDetailNoCallReported() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .compact)
        let split = try collapsedBook(session), navigation = session.presenter.navigationHost
        let backs = pressesOf(session, [try node(session, "back-a").id])
        let proxy = try XCTUnwrap(navigation.stacks[ObjectIdentifier(split.list)]?.proxy)
        let host = proxy.host
        // Exact hears none of N0's calls as its pop begins
        proxy.host = nil
        split.list.popViewController(animated: true)
        UIView.performWithoutAnimation { split.list.view.layoutIfNeeded() }
        proxy.host = host
        XCTAssertNotNil(NavigationHost.pushOrPop(on: split.list)?.viewController(forKey: .to)?.viewIfLoaded?.window, "N0's pop of N1 has begun")
        XCTAssertTrue(has(session, "book-a"), "no call told the router")
        try resizeNow(.regular)
        settled(session, split, "expanded at the list") { !split.controller.isCollapsed && split.detailRoutes.isEmpty }
        XCTAssertEqual(backs().count, 1, "the book's Back, once")
        XCTAssertFalse(has(session, "book-a"), "the router is at the list")
    }

    /// @ref LLP 1127 D15 — collapsed at book b over book a, N1's pop of book b
    /// is asked for in the turn the split expands, so it runs only once the
    /// pass ends UIKit's stuck expansion, while the split still adapts. Before
    /// that, while UIKit's expansion waits, the app writes both books anew
    /// under their keys, a batch the move holds. The pass replays the pop
    /// against the routes that batch left: the new book b's Back reaches the
    /// app once, and book a shows.
    func testAnExpansionReplaysAPopAgainstTheRoutesAHeldBatchWroteAnew() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .compact)
        let split = try collapsedBook(session), agent = Agent(session: session)
        try tap(session, "push-b-a")
        until("book b is pushed") { split.shown.count == 3 && !agent.nativeInFlight() }
        let renew = try node(session, "renew-b").id
        var backs: [String] = []
        let press = session.presenter.onPress
        session.presenter.onPress = { id in
            if id != renew, let pressed = session.presenter.views[id]?.props["testId"] { backs.append(pressed) }
            press?(id)
        }
        defer { session.presenter.onPress = press }
        split.detail.popViewController(animated: true)
        try resizeNow(.regular)
        XCTAssertTrue(split.adapting && NavigationHost.pushOrPop(on: split.detail) != nil, "UIKit's expansion waits on N1's pop")
        session.presenter.press(renew)
        XCTAssertTrue(session.presenter.navigationHost.projectionHeld && backs.isEmpty, "the move holds the renewal, and no Back has gone yet")
        settled(session, split, "expanded at book a") { !split.controller.isCollapsed && split.shown.count == 2 }
        XCTAssertEqual(backs, ["back-b"], "the new book b's Back, once")
        XCTAssertTrue(has(session, "book-a") && !has(session, "book-b"), "the router is at book a")
    }

    /// LLP 1127 D15 (Feedback report 2) — collapsed at the notes, the router
    /// goes back to the list in one batch, and the split then expands. Only
    /// N0's pop of N1 begins (N1 keeps its routes until it has left N0), so
    /// UIKit expands to the list in its column beside the detail, not to the
    /// list across the window with the detail in no window.
    func testAReturnToTheListThenAnExpansionShowsBothColumns() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .compact)
        let split = try collapsedBook(session), agent = Agent(session: session)
        try tap(session, "notes-a")
        until("its notes are pushed") { split.shown.count == 3 && !agent.nativeInFlight() }
        try tap(session, "home-a")
        settled(session, split, "back at the list, collapsed") { split.shown.count == 1 }
        try resizeNow(.regular)
        settled(session, split, "expanded") { !split.controller.isCollapsed }
        let window = try XCTUnwrap(self.window)
        XCTAssertLessThan(split.list.view.frame.width, window.bounds.width / 2, "the list in its column")
        XCTAssertNotNil(split.detail.viewIfLoaded?.window, "the detail in the window")
    }

    /// The same return, and the split expands while N0's pop of N1 still
    /// runs. The pass after the move projects the router, at the list, so
    /// the detail beside it is the empty one, not the book.
    func testAnExpansionDuringAReturnToTheListShowsTheEmptyDetail() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates a pop only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .compact)
        let split = try collapsedBook(session), agent = Agent(session: session)
        try tap(session, "notes-a")
        until("its notes are pushed") { split.shown.count == 3 && !agent.nativeInFlight() }
        try tap(session, "home-a")
        until("N0's pop of N1 has begun") {
            NavigationHost.pushOrPop(on: split.list)?.viewController(forKey: .to)?.viewIfLoaded?.window != nil
        }
        try resizeNow(.regular)
        settled(session, split, "expanded at the list") { !split.controller.isCollapsed && split.detailRoutes.isEmpty }
        XCTAssertFalse(has(session, "book-a") || has(session, "notes-page"), "the router is at the list")
        let window = try XCTUnwrap(self.window)
        XCTAssertLessThan(split.list.view.frame.width, window.bounds.width / 2, "the list in its column")
        XCTAssertNotNil(split.detail.viewIfLoaded?.window, "the empty detail beside it")
    }

    /// @ref LLP 1127 D15, D16 — collapsed at the list, two row presses land
    /// inside UIKit's expansion question: the count's, which opens nothing,
    /// with its batch behind a fill, then book c's, whose batch applies as the
    /// press runs. Each batch is held whole and credited with the stack it
    /// left, so the pass after the move shows book c and selects its row, not
    /// the count's.
    func testRowsPressesDuringAnExpansionSelectTheRowThatOpenedTheDetail() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit animates an expansion only in a window a scene holds") }
        let session = try boot(size: CGSize(width: 1100, height: 800), width: .compact), agent = Agent(session: session)
        let split = try split(session), navigation = session.presenter.navigationHost
        until("collapsed at the list") { split.controller.isCollapsed && split.shown.count == 1 && !agent.nativeInFlight() }
        let list = try booksList(session)
        let rowCount = try node(session, "row-count").id, rowPress = try node(session, "row-press").id
        // The count's batch is made and held, as one behind a fill is, and lands inside UIKit's expansion
        var counted: Batch?
        navigation.listPress(rowCount, in: list.owner) {
            let batch = session.runtime.press(rowCount, now: session.now())
            counted = batch
            session.pending.append(PendingBatch(batch: batch))
        }
        let batch = try XCTUnwrap(counted)
        var held = false
        let asked = split.columnsWillChange
        split.columnsWillChange = {
            asked()
            guard !held else { return }
            session.pending.removeAll()
            session.apply(batch)
            navigation.listPress(rowPress, in: list.owner) { session.presenter.press(rowPress) }
            held = self.has(session, "book-c") && split.detailRoutes.isEmpty
        }
        try resizeNow(.regular)
        split.columnsWillChange = asked
        XCTAssertTrue(held, "both batches applied and held during the move")
        settled(session, split, "book c beside the list") { !split.controller.isCollapsed && has(session, "book-c") && split.detailRoutes.count == 1 }
        until("the row that opened book c selected") { selectedRows(list) == [rowPress] }
    }

    private func booksList(_ session: ExactSession) throws -> GroupedListView {
        let books = try node(session, "books").id
        let host = try XCTUnwrap(session.presenter.groupedLists as? GroupedListHost)
        until("the list is laid out") { host.lists[books] != nil }
        return try XCTUnwrap(host.lists[books])
    }

    private func selectedRows(_ list: GroupedListView) -> [UInt32] {
        (list.collection.indexPathsForSelectedItems ?? []).compactMap { list.source.itemIdentifier(for: $0) }
    }
}

/// An app's navigation delegate for N1 that, once armed, pops N1 off N0 when N1 shows its first route.
private final class PopsTheDetailOffTheList: NSObject, UINavigationControllerDelegate {
    private let list: UINavigationController
    var armed = false
    private(set) var popped = false

    init(_ list: UINavigationController) { self.list = list }

    func navigationController(_ nav: UINavigationController, didShow viewController: UIViewController, animated: Bool) {
        guard armed, nav.viewControllers.first === viewController else { return }
        armed = false
        popped = true
        list.popViewController(animated: true)
    }
}
#endif
