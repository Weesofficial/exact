#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// LLP 1127 D19 on an iPad outside a tab: a list written as a grid of columns is no directory, so its stack stays
/// pushed unless the root route asks. `split-grid`'s list is `repeat(auto-fill, minmax(160px, 1fr))` until its
/// Rows button makes it a plain list.
extension SplitIOSTests {
    /// The grid stays pushed where it has several columns (800 points) and where it has one (300), and the same
    /// list written plain splits: the batch that restyles it carries the rule, and the root route is kept.
    func testAnIPadPushesAListWrittenAsAGridAtEveryWidthAndSplitsItPlain() throws {
        guard UIDevice.current.userInterfaceIdiom == .pad else { throw XCTSkip("only an iPad splits a stack that does not ask") }
        for (width, sizeClass) in [(800, .regular), (300, .compact)] as [(CGFloat, UIUserInterfaceSizeClass)] {
            let session = try boot("SPLIT_GRID", size: CGSize(width: width, height: 600), width: sizeClass)
            defer { session.destroy(); window?.isHidden = true }
            let navigation = session.presenter.navigationHost, agent = Agent(session: session)
            let rests = { navigation.primaryNavigation != nil && !agent.nativeInFlight() }
            let grid = try node(session, "books")
            until("the grid is laid out in its stack") { rests() && navigation.heardSplit?.rule?.grid == true && grid.bounds.width > 0 }
            XCTAssertNil(navigation.split, "a grid of columns stays pushed at \(width) points")
            let root = try XCTUnwrap(navigation.primaryNavigation?.viewControllers.first as? RouteController)
            try tap(session, "toggle")
            until("the plain list is the split's") { navigation.split != nil && !agent.nativeInFlight() }
            XCTAssertTrue(navigation.split?.list.viewControllers.first === root, "the same route, in the list's column")
            try tap(session, "toggle")
            until("the grid is in a stack again") { navigation.split == nil && rests() }
            XCTAssertTrue(navigation.primaryNavigation?.viewControllers.first === root, "the same route, in the stack")
        }
    }
}
#endif
