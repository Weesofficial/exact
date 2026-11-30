#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation
@testable import ExactGroupedLists

/// LLP 1123 D13, D14: a search's results list runs under the bars above and below the results to their view's edges, as
/// a UIKit search results controller's list does, so the bars' glass and scroll edge effect have rows under them, while
/// its insets keep its first and last rows clear of the bars and the keys. As the keys go down, or the results' area
/// changes size as in a fold, it stays drawn to those edges, and only its insets follow.
extension SearchLevelsIOSTests {
    func testTheResultsListRunsUnderTheBarsAndOnlyItsInsetsFollowTheKeysAndTheArea() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else { throw missing("scene", "UIKit presents search and its keyboard in a window scene") }
        let fixture = try boot(fullScreen: true)
        let window = try XCTUnwrap(window)
        let shown = expectation(forNotification: UIResponder.keyboardDidShowNotification, object: nil)
        try fixture.openQuery("Fuji")
        wait(for: [shown], timeout: 15)
        fixture.settle("the keys and the results are in place")
        if let keys = KeyboardSampleIOS.existing(in: window)?.sample, !keys.frame.intersects(window.bounds) {
            throw XCTSkip("the simulator laid the keyboard out at \(keys.frame), outside this window \(window.bounds); run this class alone")
        }
        let results = try XCTUnwrap(fixture.search.results)
        let view = try XCTUnwrap(results.view)
        let list = try XCTUnwrap(try fixture.node("results-list").scrollView)
        func screen(_ v: UIView) -> CGRect { v.convert(v.bounds, to: window) }
        func rows() -> [CGRect] { list.subviews.filter { $0 is UICollectionViewCell && !$0.isHidden }.map(screen).sorted { $0.minY < $1.minY } }
        func check(_ moment: String, keys: Bool, file: StaticString = #filePath, line: UInt = #line) throws {
            let area = screen(view), facts = "\(moment): list \(screen(list)), area \(area), safe area \(view.safeAreaInsets), "
                + "insets \(list.adjustedContentInset). \(fixture.searchFacts)"
            XCTAssertEqual(screen(list).minY, area.minY, accuracy: 0.5, "drawn from the results' top, under the bars. \(facts)", file: file, line: line)
            let block = try XCTUnwrap(results.block)
            XCTAssertEqual(block.view.convert(block.block, to: window).maxY, area.maxY, accuracy: 1, "the results run to their foot. \(facts)", file: file, line: line)
            list.setContentOffset(CGPoint(x: list.contentOffset.x, y: -list.adjustedContentInset.top), animated: false)
            list.layoutIfNeeded()
            let first = try XCTUnwrap(rows().first, facts, file: file, line: line)
            XCTAssertGreaterThanOrEqual(first.minY, area.minY + view.safeAreaInsets.top - 0.5, "the first row rests below the bars. \(facts)", file: file, line: line)
            guard keys else { return }
            let end = max(-list.adjustedContentInset.top, list.contentSize.height + list.adjustedContentInset.bottom - list.bounds.height)
            list.setContentOffset(CGPoint(x: list.contentOffset.x, y: end), animated: false)
            list.layoutIfNeeded()
            let last = try XCTUnwrap(rows().last, facts, file: file, line: line), top = try XCTUnwrap(fixture.session.presenter.keyboardTop)
            XCTAssertLessThanOrEqual(last.maxY, top + 1, "the last row ends above the keys at \(top). \(facts)", file: file, line: line)
        }
        try check("with the keys up", keys: true)

        // The area shrinks and grows back, as a fold changes it, while the keys stay up
        let full = window.frame
        for height in [full.height - 60, full.height] {
            window.frame.size.height = height
            window.rootViewController?.view.subviews.first?.frame = window.bounds
            fixture.settle("the results fit an area \(height) tall")
            try check("in an area \(height) tall", keys: true)
        }

        // The keys going down change the list's insets, never where it is drawn, at any frame
        let drawn = list.layer.presentation()?.frame ?? list.frame
        var moved: Set<String> = []
        let sampler = Timer(timeInterval: 1.0 / 120, repeats: true) { _ in
            let frame = list.layer.presentation()?.frame ?? list.frame
            if frame != drawn { moved.insert("\(frame)") }
        }
        RunLoop.main.add(sampler, forMode: .common)
        let hidden = expectation(forNotification: UIResponder.keyboardDidHideNotification, object: nil)
        XCTAssertTrue(fixture.search.bindEditor().resignFirstResponder())
        wait(for: [hidden], timeout: 15)
        fixture.settle("the keys are down")
        sampler.invalidate()
        XCTAssertEqual(moved, [], "the list keeps its frame \(drawn) as the keys go down")
        try check("with the keys down", keys: false)
    }

    /// The route that holds a paired search keeps its own list at its foot while the results show, as with none: UIKit's
    /// results controller holds the results' root out of the route, so the route's list still runs to the route's foot
    /// under the bottom band, the band its inset, and under `resizes-visual` the keys going down change that inset, never
    /// its frame.
    func testAPairedSearchsRouteKeepsItsListAtItsFootWhileTheResultsShow() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else { throw missing("scene", "UIKit presents search and its keyboard in a window scene") }
        let fixture = try boot(regular: true, detailSearch: true)
        try fixture.navigate("/visual")
        let window = try XCTUnwrap(window)
        let route = fixture.list, books = try fixture.node("books"), list = try XCTUnwrap(books.scrollView)
        func screen(_ v: UIView) -> CGRect { v.convert(v.bounds, to: window) }
        func check(_ moment: String, file: StaticString = #filePath, line: UInt = #line) {
            let foot = screen(route.view).maxY, facts = "\(moment): list \(screen(list)), route \(screen(route.view)), route safe area "
                + "\(route.view.safeAreaInsets), insets \(list.adjustedContentInset), edge scroller \(route.edgeScroll?.props["testId"] ?? "none"), "
                + "books box \(screen(books)), route node \(screen(route.node)) padding \(String(describing: route.node.kernelPadding)) content box \(route.node.contentBox()), "
                + "cover \(String(describing: fixture.host.covers[route.node.id])), books cover \(String(describing: fixture.host.covers[books.id])), "
                + "credit \(String(describing: route.node.style["inset_credit"])), search clearance \(route.searchBottomClearance), "
                + "policy \(fixture.session.presenter.keyboardPolicy). \(fixture.searchFacts)"
            XCTAssertTrue(route.edgeScroll === books, "the route's list takes its foot. \(facts)", file: file, line: line)
            XCTAssertEqual(screen(list).maxY, foot, accuracy: 0.5, "the route's list runs to its foot. \(facts)", file: file, line: line)
            XCTAssertGreaterThanOrEqual(list.adjustedContentInset.bottom, route.view.safeAreaInsets.bottom - 0.5, "the band is its inset. \(facts)", file: file, line: line)
        }
        check("before the search")
        let shown = expectation(forNotification: UIResponder.keyboardDidShowNotification, object: nil)
        try fixture.openQuery("Fuji")
        wait(for: [shown], timeout: 15)
        fixture.settle("the keys and the results are in place")
        XCTAssertTrue(try XCTUnwrap(fixture.search.results).visible, "the results show. \(fixture.searchFacts)")
        check("with the results and the keys up")

        let drawn = list.layer.presentation()?.frame ?? list.frame
        var moved: Set<String> = []
        let sampler = Timer(timeInterval: 1.0 / 120, repeats: true) { _ in
            let frame = list.layer.presentation()?.frame ?? list.frame
            if frame != drawn { moved.insert("\(frame)") }
        }
        RunLoop.main.add(sampler, forMode: .common)
        let hidden = expectation(forNotification: UIResponder.keyboardDidHideNotification, object: nil)
        XCTAssertTrue(fixture.search.bindEditor().resignFirstResponder())
        wait(for: [hidden], timeout: 15)
        fixture.settle("the keys are down")
        sampler.invalidate()
        XCTAssertEqual(moved, [], "the route's list keeps its frame \(drawn) as the keys go down")
        check("with the results and the keys down")
    }
}
#endif
