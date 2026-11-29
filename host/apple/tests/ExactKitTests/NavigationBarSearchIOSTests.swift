#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// A header's search field as UIKit moves its bar into search (`HeaderSearch`).
extension NavigationBarIOSTests {
    /// An app's blur while UIKit still moves the bar into search: UIKit makes the field the first responder again as
    /// that move completes when editing ended during it, which would give the field its `focus` back unasked. The blur
    /// waits for the move to end (`HeaderSearch.resign`); the search, empty and put away, stays open as UIKit leaves
    /// it, and the field focuses again.
    func testABlurWhileTheBarMovesIntoSearchStays() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else { throw missing("scene", "UIKit moves a bar into search in a transition only in a window a scene holds") }
        let session = try fixture("action-search", module: false)
        let nav = try XCTUnwrap(session.presenter.navigationHost.primaryNavigation)
        let search = try XCTUnwrap(nav.topViewController?.navigationItem.searchController)
        let barSearch = try XCTUnwrap((nav.topViewController as? RouteController)?.search)
        let source = try node(session, "header-search")
        source.props["id"] = "action-search"
        let field = search.searchBar.searchTextField
        session.presenter.focusElement(["action-search"])
        XCTAssertTrue(field.isFirstResponder)
        guard search.transitionCoordinator != nil else { throw XCTSkip("UIKit moved the bar into search at once: no transition to outlast") }
        session.presenter.blurElement(["action-search"])
        XCTAssertTrue(field.isFirstResponder, "the blur waits for the move into search")
        // The held blur runs as the move ends (`HeaderSearch.presented`), after UIKit's own refocus
        waitFor("the move into search and its transition end") { !barSearch.presenting && search.transitionCoordinator == nil }
        XCTAssertFalse(field.isFirstResponder, "UIKit's transition does not make the field the first responder again")
        XCTAssertTrue(search.isActive, "the empty search stays open")
        session.presenter.focusElement(["action-search"])
        XCTAssertTrue(field.isFirstResponder, "the field focuses again")
    }
}
#endif
