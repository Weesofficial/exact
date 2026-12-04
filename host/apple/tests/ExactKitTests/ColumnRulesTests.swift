import XCTest
@testable import ExactKit
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// A multi-column container's rule layer: when it has one, and where its rules are.
final class ColumnRulesTests: XCTestCase {
    #if os(macOS)
    private var window: NSWindow?
    override func tearDown() { window?.close(); window = nil; super.tearDown() }
    #else
    private var window: UIWindow?
    override func tearDown() { window?.isHidden = true; window = nil; super.tearDown() }
    #endif

    private let shown: [String: Any] = ["column_rule_style": "solid", "column_rule_width": 4]
    private var scrolling: [String: Any] {
        shown.merging(["overflow_x": "auto", "overflow_y": "auto"]) { _, new in new }
    }

    private func scrollLayer(_ node: NodeView) -> CALayer? {
        #if os(macOS)
        node.scroll?.documentView?.layer
        #else
        node.scroll?.content?.layer
        #endif
    }

    private func ruleLayers(_ host: CALayer?) -> [CALayer] {
        host?.sublayers?.filter { $0.name == "exact-column-rules" } ?? []
    }

    private func rules(_ node: NodeView) -> CALayer? {
        ruleLayers(scrollLayer(node)).first ?? ruleLayers(node.layer).first
    }

    private func mount(_ p: Presenter) {
        #if os(macOS)
        let window = NSWindow(contentRect: p.viewport.frame, styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = p.viewport
        #else
        let window = UIWindow(frame: p.viewport.frame)
        window.addSubview(p.viewport)
        window.makeKeyAndVisible()
        #endif
        self.window = window
    }

    /// A 120 by 80 container with a solid 4-point rule and these columns.
    private func container(columns: [[Double]], scrolls: Bool = false, mounted: Bool = true, kind: String = "view",
                           style: [String: Any] = [:]) throws -> (Presenter, NodeView) {
        #if os(macOS)
        _ = NSApplication.shared
        #endif
        let p = Presenter()
        p.viewport.frame = CGRect(x: 0, y: 0, width: 200, height: 120)
        if mounted { mount(p) }
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": kind, "style": (scrolls ? scrolling : shown).merging(style) { _, new in new }],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 8.0, "y": 12.0, "w": 120.0, "h": 80.0],
            ["op": "content", "id": 1, "w": 200.0, "h": 150.0],
            ["op": "fragments", "id": 1, "columns": columns],
        ]))
        return (p, try XCTUnwrap(p.views[1]))
    }

    /// A hidden container paints no column rules, as Linux skips them when the
    /// container itself does not paint, whether or not it scrolls. Showing it
    /// again puts them back.
    func testHiddenContainerDropsItsRules() throws {
        for scrolls in [false, true] {
            let (p, node) = try container(columns: [[0, 0, 40, 80, 1], [52, 0, 40, 80, 1]], scrolls: scrolls)
            let layer = try XCTUnwrap(rules(node))
            var style = scrolls ? scrolling : shown
            style["visibility"] = "hidden"
            p.apply(wireBatch([["op": "style", "id": 1, "style": style]]))
            XCTAssertTrue(node.cssVisibilityHidden)
            XCTAssertEqual(node.style["column_rule_style"]?.string, "solid")
            XCTAssertNil(layer.superlayer)
            XCTAssertNil(rules(node))
            style["visibility"] = "visible"
            p.apply(wireBatch([["op": "style", "id": 1, "style": style]]))
            XCTAssertEqual(ruleLayers(scrolls ? scrollLayer(node) : node.layer).count, 1)
        }
    }

    /// Rectangles in window coordinates with y increasing downwards.
    private func ruleFrames(_ node: NodeView) throws -> [CGRect] {
        let rules = try XCTUnwrap(rules(node))
        let host = try XCTUnwrap(rules.superlayer)
        #if os(macOS)
        let view = host === node.layer ? node : try XCTUnwrap(node.scroll?.documentView)
        #else
        let view: UIView = host === node.layer ? node : try XCTUnwrap(node.scroll?.content)
        #endif
        return try XCTUnwrap(rules.sublayers).map { rule in
            let box = rules.convert(rule.frame, to: host)
            #if os(macOS)
            let frame = view.convert(view.convertFromLayer(box), to: nil)
            return CGRect(x: frame.minX, y: -frame.maxY, width: frame.width, height: frame.height)
            #else
            return view.convert(box, to: view.window)
            #endif
        }
    }

    private func scroll(_ node: NodeView, to offset: CGPoint) throws {
        let scroll = try XCTUnwrap(node.scroll)
        #if os(macOS)
        let clip = scroll.contentView
        clip.scroll(to: offset)
        scroll.reflectScrolledClipView(clip)
        XCTAssertEqual(clip.bounds.origin, offset)
        #else
        scroll.contentOffset = offset
        XCTAssertEqual(scroll.contentOffset, offset)
        #endif
    }

    func testRulesMoveWithBothScrollAxes() throws {
        let (p, node) = try container(columns: [[0, 10, 56, 140, 1], [72, 10, 56, 140, 1], [144, 10, 56, 140, 1]], scrolls: true)
        let box = node.convert(node.bounds, to: nil)
        #if os(macOS)
        let top = -box.maxY
        #else
        let top = box.minY
        #endif
        let before = try ruleFrames(node)
        XCTAssertEqual(before, [62.0, 134.0].map { CGRect(x: box.minX + $0, y: top + 10, width: 4, height: 140) })
        let offset = CGPoint(x: 32, y: 24)
        try scroll(node, to: offset)
        XCTAssertEqual(try ruleFrames(node), before.map { $0.offsetBy(dx: -offset.x, dy: -offset.y) })
        withExtendedLifetime(p) {}
    }

    /// A zoomable scroller places its one child apart from the rest of its content (`ScrollZoom.swift`),
    /// and its rules stay in the node's own layer.
    func testAZoomableScrollerKeepsItsRules() throws {
        let (p, node) = try container(columns: [[0, 10, 40, 50, 1], [52, 10, 40, 50, 1]], scrolls: true, style: ["min_zoom": 1, "max_zoom": 4])
        XCTAssertNotNil(node.scroll)
        XCTAssertEqual(ruleLayers(node.layer).count, 1)
        XCTAssertTrue(ruleLayers(scrollLayer(node)).isEmpty)
        p.apply(wireBatch([["op": "style", "id": 1, "style": scrolling]]))
        XCTAssertEqual(ruleLayers(scrollLayer(node)).count, 1, "with no zoom range the rules scroll")
        XCTAssertTrue(ruleLayers(node.layer).isEmpty)
    }

    #if !os(macOS)
    /// A paragraph paints its own text, which its scroller does not move, and its rules stay with the text.
    func testAScrollingParagraphKeepsItsRules() throws {
        let (p, node) = try container(columns: [[0, 10, 56, 140, 1], [72, 10, 56, 140, 1], [144, 10, 56, 140, 1]], scrolls: true, kind: "text")
        XCTAssertEqual(ruleLayers(node.layer).count, 1)
        XCTAssertTrue(ruleLayers(scrollLayer(node)).isEmpty)
        let before = try ruleFrames(node)
        try scroll(node, to: CGPoint(x: 32, y: 24))
        XCTAssertEqual(try ruleFrames(node), before)
        withExtendedLifetime(p) {}
    }
    #endif

    /// The rules are laid out before the container is in a window, and move
    /// between its own layer and its scroller's as `overflow` changes.
    func testRulesFollowOverflowRestyles() throws {
        let (p, node) = try container(columns: [[0, 10, 40, 50, 1], [52, 10, 40, 50, 1]], scrolls: true, mounted: false)
        let firstHost = try XCTUnwrap(scrollLayer(node))
        XCTAssertEqual(ruleLayers(firstHost).count, 1)
        XCTAssertTrue(ruleLayers(node.layer).isEmpty)
        mount(p)
        let before = try ruleFrames(node)

        let visible = shown.merging(["overflow_x": "visible", "overflow_y": "visible"]) { _, new in new }
        p.apply(wireBatch([["op": "style", "id": 1, "style": visible]]))
        XCTAssertNil(node.scroll)
        XCTAssertEqual(ruleLayers(node.layer).count, 1)
        XCTAssertTrue(ruleLayers(firstHost).isEmpty)
        XCTAssertEqual(try ruleFrames(node), before)

        p.apply(wireBatch([["op": "style", "id": 1, "style": scrolling]]))
        XCTAssertEqual(ruleLayers(scrollLayer(node)).count, 1)
        XCTAssertTrue(ruleLayers(node.layer).isEmpty)
        XCTAssertTrue(ruleLayers(firstHost).isEmpty)
        XCTAssertEqual(try ruleFrames(node), before)
    }

    #if !os(macOS)
    /// A swipe owner's scroller has no scroll view until one is needed (`needScroll`).
    func testRulesFollowAWaitingScroller() throws {
        let (p, node) = try container(columns: [[0, 10, 40, 50, 1], [52, 10, 40, 50, 1]])
        node.swipeOwner = true
        p.apply(wireBatch([["op": "style", "id": 1, "style": scrolling]]))
        XCTAssertTrue(node.scrollDormant)
        let before = try ruleFrames(node)
        XCTAssertEqual(ruleLayers(node.layer).count, 1)

        node.needScroll()
        XCTAssertEqual(ruleLayers(scrollLayer(node)).count, 1)
        XCTAssertTrue(ruleLayers(node.layer).isEmpty)
        XCTAssertEqual(try ruleFrames(node), before)
    }
    #endif

    /// A scroller's child placed after its rules is over them, also when it is the first of the children
    /// or ranked under them (a negative `z-index`): the rules are deeper than each child, and Core
    /// Animation paints sublayers by depth before their order.
    func testAScrollersRulesStayUnderItsChildren() throws {
        let (p, node) = try container(columns: [[0, 10, 40, 50, 1], [52, 10, 40, 50, 1]], scrolls: true)
        let layer = try XCTUnwrap(rules(node)), host = try XCTUnwrap(layer.superlayer)
        func assertUnder(_ children: Int, _ what: String) throws {
            #if os(macOS)
            window?.displayIfNeeded() // AppKit puts a new subview's layer in its superview's as it displays
            #endif
            let siblings = try XCTUnwrap(host.sublayers), at = try XCTUnwrap(siblings.firstIndex { $0 === layer })
            XCTAssertEqual(siblings.count, children + 1, "\(what): the rules and each child")
            for (index, sibling) in siblings.enumerated() where sibling !== layer {
                XCTAssertLessThan(layer.zPosition, sibling.zPosition, "\(what): the rules, sublayer \(at), are under sublayer \(index)")
            }
        }
        for (child, order) in [(2, [2]), (3, [3, 2]), (4, [3, 4, 2]), (5, [5, 2, 4, 3])] {
            p.apply(wireBatch([
                ["op": "create", "id": child, "kind": "view", "props": ["testId": "child-\(child)"]], // a view of its own
                ["op": "children", "id": 1, "ids": order],
                ["op": "frame", "id": child, "x": 0.0, "y": 10.0, "w": 40.0, "h": 50.0],
            ]))
            try assertUnder(order.count, "child \(child)")
        }
        p.apply(wireBatch([["op": "rank", "id": 4, "rank": -1]]))
        XCTAssertLessThan(try XCTUnwrap(p.views[4]).paintZPosition, 0)
        try assertUnder(4, "a child ranked under the others")
    }

    /// A rule covers columns that are shorter than their container and start
    /// below its top, also when the container is drawn past its box (reach,
    /// LLP 1123 D13), which moves its bounds' origin.
    func testAColumnRuleCoversColumnsShorterThanTheirContainer() throws {
        let (p, node) = try container(columns: [[0, 10, 40, 50, 1], [52, 10, 40, 50, 1]])
        /// The rule in the container's own coordinates, y down from its box's top.
        func rule() throws -> CGRect {
            let layer = try XCTUnwrap(rules(node))
            let inHost = layer.convert(try XCTUnwrap(layer.sublayers?.first).frame, to: node.layer)
            #if os(macOS)
            return node.convertFromLayer(inHost)
            #else
            return inHost
            #endif
        }
        XCTAssertEqual(try rule(), CGRect(x: 44, y: 10, width: 4, height: 50))
        p.setReach(1, .init(top: 20, left: 0, bottom: 0, right: 0))
        XCTAssertEqual(node.bounds.minY, -20, "the reach is above the box")
        p.apply(wireBatch([["op": "fragments", "id": 1, "columns": [[0, 10, 40, 60, 1], [52, 10, 40, 60, 1]]]]))
        XCTAssertEqual(try rule(), CGRect(x: 44, y: 10, width: 4, height: 60), "new columns under a reach")
    }
}
