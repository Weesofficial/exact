#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit

/// A node's scroller holds the node's children in one content view (`ScrollContent`): UIKit's pass over a scroll view
/// it is moving visits each of the scroll view's direct subviews in every frame.
final class ScrollContentIOSTests: XCTestCase {
    private func scroller(_ p: Presenter, children: Int, handlers: [String] = []) -> NodeView? {
        p.viewport.frame = CGRect(x: 0, y: 0, width: 300, height: 400)
        let ids = (0..<children).map { 10 + $0 }
        p.apply(wireBatch([["op": "create", "id": 1, "kind": "view", "style": ["overflow_y": "auto"], "handlers": handlers]]
            + ids.map { ["op": "create", "id": $0, "kind": "view"] }
            + [["op": "children", "id": 1, "ids": ids], ["op": "roots", "ids": [1]],
               ["op": "frame", "id": 1, "x": 0, "y": 0, "w": 300, "h": 400]]
            + ids.map { ["op": "frame", "id": $0, "x": 0, "y": Double($0 - 10) * 50, "w": 300, "h": 50] }
            + [["op": "content", "id": 1, "w": 300, "h": Double(children) * 50]]))
        return p.views[1]
    }

    func testAScrollersChildrenAreInItsContentViewWhichTakesTheContentsSize() throws {
        let p = Presenter()
        defer { p.reset() }
        let node = try XCTUnwrap(scroller(p, children: 30)), scroll = try XCTUnwrap(node.scroll)
        let content = try XCTUnwrap(scroll.content)
        XCTAssertTrue(node.container === content)
        XCTAssertTrue((10..<40).allSatisfy { p.views[UInt32($0)]?.superview === content }, "every child is in the content view")
        XCTAssertFalse(scroll.subviews.contains { $0 is NodeView }, "and none in the scroll view itself")
        XCTAssertEqual(content.frame, CGRect(origin: .zero, size: scroll.contentSize))
        p.apply(wireBatch([["op": "content", "id": 1, "w": 300, "h": 2000]]))
        XCTAssertEqual(content.frame, CGRect(origin: .zero, size: scroll.contentSize), "it follows the content's size")
        // Never smaller than the port, so UIKit's accessibility, which drops a view with empty bounds, reads its children
        scroll.contentSize = .zero
        XCTAssertEqual(content.frame, CGRect(origin: .zero, size: scroll.bounds.size), "and the port's where the content is smaller")
        // A node that stops scrolling takes its children back; scrolling again, a new scroll view holds them
        p.apply(wireBatch([["op": "style", "id": 1, "style": ["overflow_y": "visible"]]]))
        XCTAssertNil(node.scroll)
        XCTAssertTrue((10..<40).allSatisfy { p.views[UInt32($0)]?.superview === node })
        p.apply(wireBatch([["op": "style", "id": 1, "style": ["overflow_y": "auto"]]]))
        let again = try XCTUnwrap(node.scroll?.content)
        XCTAssertTrue((10..<40).allSatisfy { p.views[UInt32($0)]?.superview === again })
    }

    /// A view UIKit adds beside a scroller's ranked children (a pull-down's highlight, a lift's stand-in) draws over
    /// them, as it did beside them in the scroll view (`keepPlatformViewsOver`).
    func testAViewUIKitAddsBesideRankedChildrenDrawsOverThem() throws {
        let p = Presenter()
        defer { p.reset() }
        let content = try XCTUnwrap(scroller(p, children: 3)?.scroll?.content)
        p.apply(wireBatch([["op": "rank", "id": 11, "rank": 1]]))
        let top = try XCTUnwrap(p.views[11]).layer.zPosition
        XCTAssertGreaterThan(top, 0, "the child is ranked")
        let stand = UIView(frame: CGRect(x: 0, y: 0, width: 50, height: 50))
        content.addSubview(stand)
        XCTAssertGreaterThanOrEqual(stand.layer.zPosition, top)
    }

    /// A pull-to-refresh control, made after the content view, lies under it, as it lay behind the children before.
    func testARefreshControlLiesUnderTheContentView() throws {
        let p = Presenter()
        defer { p.reset() }
        let scroll = try XCTUnwrap(scroller(p, children: 3, handlers: ["refresh"])?.scroll)
        let refresh = try XCTUnwrap(scroll.refreshControl), content = try XCTUnwrap(scroll.content)
        XCTAssertLessThan(try XCTUnwrap(scroll.subviews.firstIndex(of: refresh)), try XCTUnwrap(scroll.subviews.firstIndex(of: content)))
    }

    /// A touch reaches a child the content view holds past its own bounds, as one in a scroll view's content reaches it.
    func testATouchPastTheContentViewsBoundsReachesItsChild() throws {
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 300, height: 400))
        window.makeKeyAndVisible()
        defer { window.isHidden = true }
        let p = Presenter()
        window.addSubview(p.viewport)
        defer { p.reset() }
        let node = try XCTUnwrap(scroller(p, children: 2)), scroll = try XCTUnwrap(node.scroll)
        let content = try XCTUnwrap(scroll.content)
        // The content is the port's height; the second child runs 70 points past its end, which the port shows
        // scrolled past it, as a pull or a bounce does
        p.apply(wireBatch([["op": "frame", "id": 11, "x": 0, "y": 380, "w": 300, "h": 90]]))
        scroll.contentOffset.y = 100
        window.layoutIfNeeded()
        XCTAssertEqual(content.bounds.height, scroll.contentSize.height)
        XCTAssertLessThan(content.bounds.maxY, 450)
        let past = scroll.convert(CGPoint(x: 150, y: 450), to: window)
        XCTAssertTrue(window.hitTest(past, with: nil) === p.views[11])
    }

    /// With UIKit's adjustment off, a scroller hands its safe area to what it holds by place. Through the content view a
    /// child's place is against the content's edges, not the port's, as in a UIKit scroll view whose content is one view:
    /// the first rows and the last keep their insets at every offset, and a row from the middle of the content passing
    /// under a bar takes none.
    func testAChildsSafeAreaIsItsPlaceAgainstTheContentsEdges() throws {
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 300, height: 400))
        let host = UIViewController()
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.additionalSafeAreaInsets = UIEdgeInsets(top: 50, left: 0, bottom: 30, right: 0)
        defer { window.isHidden = true }
        let p = Presenter()
        host.view.addSubview(p.viewport)
        p.viewport.frame = host.view.bounds
        defer { p.reset() }
        let ids = (0..<30).map { 10 + $0 }
        p.apply(wireBatch([["op": "create", "id": 1, "kind": "view", "style": ["overflow_y": "auto"]]]
            + ids.map { ["op": "create", "id": $0, "kind": "view"] }
            + [["op": "children", "id": 1, "ids": ids], ["op": "roots", "ids": [1]],
               ["op": "frame", "id": 1, "x": 0, "y": 0, "w": 300, "h": 400]]
            + ids.map { ["op": "frame", "id": $0, "x": 0, "y": Double($0 - 10) * 40, "w": 300, "h": 40] }
            + [["op": "content", "id": 1, "w": 300, "h": 1200]]))
        let scroll = try XCTUnwrap(p.views[1]?.scroll)
        XCTAssertEqual(scroll.contentInsetAdjustmentBehavior, .never)
        for offset in [0.0, 300.0, 800.0] {
            scroll.contentOffset.y = offset
            window.layoutIfNeeded()
            var insets: [Int: UIEdgeInsets] = [:]
            for id in ids { if let inset = p.views[UInt32(id)]?.safeAreaInsets, inset != .zero { insets[id - 10] = inset } }
            XCTAssertEqual(insets, [0: UIEdgeInsets(top: 50, left: 0, bottom: 0, right: 0), 1: UIEdgeInsets(top: 10, left: 0, bottom: 0, right: 0),
                                    29: UIEdgeInsets(top: 0, left: 0, bottom: 30, right: 0)], "at \(offset)")
        }
    }
}
#endif
