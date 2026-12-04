#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// LLP 1123 C11b in a split. Nested in the list's column, the detail's top route decides both navigation
/// controllers' toolbars: UIKit draws the route's toolbar in the list's view and shows it by the detail's
/// `isToolbarHidden` (measured on iPadOS 26.5 and iOS 27.0), and Exact keeps the list's equal to it.
extension SplitIOSTests {
    func testANestedDetailsBottomRowShowsAndHidesBothControllersToolbars() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "UIKit places the route toolbar in a window a scene holds") }
        let session = try boot("BOTTOM_TOOLBAR_SPLIT")
        let navigation = session.presenter.navigationHost, agent = Agent(session: session), split = try split(session)
        /// Whether the list's controller and the detail's hide their toolbars.
        let hidden = { [split.list.isToolbarHidden, split.detail.isToolbarHidden] }
        /// Waits until a touch reaches the toolbar item of `testId` where UIKit draws it.
        func presented(_ testId: String, _ what: String) throws {
            let item = try node(session, testId)
            until("\(what): UIKit presents \(testId)") { if case .success? = navigation.barItem(item) { true } else { false } }
        }
        /// Pushes the detail from the list's own toolbar, which shows while the list is on top.
        func open(_ what: String) throws {
            try presented("open", what)
            XCTAssertEqual(hidden(), [false, true], what)
            try tap(session, "open")
            until("\(what): the detail is nested") { split.nested && split.detailRoutes.count == 1 && !agent.nativeInFlight() }
        }
        try open("the list alone")
        let route = try XCTUnwrap(split.detailRoutes.first)
        try presented("save", "pushed with its row")
        XCTAssertEqual(hidden(), [false, false])
        try tap(session, "save")
        until("a lone spacer is the row") {
            route.toolbarItems?.count == 1 && route.toolbarItems?.first === route.bottomToolbar?.barSpaces.values.first
        }
        XCTAssertEqual(hidden(), [false, false])
        try tap(session, "advance")
        until("the row is removed") { route.liftedBottomRows.isEmpty && (route.toolbarItems ?? []).isEmpty }
        XCTAssertTrue(split.nested, "no pop")
        XCTAssertEqual(hidden(), [true, true])
        // UIKit's pop of the detail shows the list's own toolbar, and its cancel hides it again
        let swipe = InteractivePop(), library = try XCTUnwrap(split.list.viewControllers.first)
        navigation.setAppDelegate(split.list, swipe)
        swipe.interactive = true
        split.list.popViewController(animated: true)
        until("UIKit's pop shows the list beneath") { library.viewIfLoaded?.window != nil }
        XCTAssertEqual(hidden(), [false, true], "the list is coming back")
        swipe.interaction.update(0.4)
        swipe.interaction.cancel()
        swipe.interactive = false
        until("the cancelled pop leaves the detail nested") { split.list.transitionCoordinator == nil && split.nested && !agent.nativeInFlight() }
        navigation.setAppDelegate(split.list, nil)
        XCTAssertEqual(hidden(), [true, true], "after the cancelled pop")
        try tap(session, "back")
        until("popped to the list") { !split.nested && !agent.nativeInFlight() }
        try open("back on the list")
        XCTAssertEqual(hidden(), [true, true], "pushed with no row")
        try tap(session, "advance")
        try presented("save", "a row added under the detail on top")
        XCTAssertEqual(hidden(), [false, false])
        window?.traitOverrides.horizontalSizeClass = .regular
        until("beside the list, each controller shows its own route's row") {
            !split.controller.isCollapsed && !agent.nativeInFlight() && hidden() == [false, false]
        }
        try tap(session, "advance")
        until("the detail's row is removed beside the list, whose own stays") { hidden() == [false, true] }
        window?.traitOverrides.horizontalSizeClass = .compact
        until("folded onto the detail, which has no row") {
            split.controller.isCollapsed && split.nested && !agent.nativeInFlight() && hidden() == [true, true]
        }
    }
}
#endif
