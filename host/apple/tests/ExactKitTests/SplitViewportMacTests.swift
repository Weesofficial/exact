#if os(macOS)
import AppKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

/// LLP 1115.002 D8.2 item 7: beside its detail, the page is laid out in the list's column, and its
/// viewport units, and the width the app reads, are still the window's (expo/exact#2341).
extension SplitMacTests {
    func testViewportUnitsAndTheWidthTheAppReadsAreTheWindowsBesideADetail() throws {
        var source = app(tabs: false).replacingOccurrences(of: "component App\n", with: "shape Viewport\n  width: number\n\ncomponent App\n  resource viewport = exactViewport() as shape Viewport\n")
        source = replacing(#"list testId="books" flex=1 min-height=0"#, with: [#"box testId="list-half" width="50vw" height=4"#, #"list testId="books" flex=1 min-height=0"#], in: source)
        source = replacing(#"width="50%" height=40 background-color="#, with: [
            "box testId=`half-${e.params.id}` width=\"50%\" height=40 background-color=\"#f9ab00\"",
            "box testId=`vw-${e.params.id}` width=\"50vw\" height=4",
        ], in: source)
        source = replacing(#"navigationPresentation="modal" position="absolute" inset=0 testId="route-add""#, with: [
            #"column navigationKey=`${e.id}` navigationPresentation="modal" width="60vw" height=300 testId="route-add""#,
        ], in: source)
        let session = try boot(tabs: false, size: CGSize(width: 900, height: 500), source: source)
        let columns = compose(ExactView(session: session), width: 900, sidebar: false)
        let window = try XCTUnwrap(self.window)
        func read() throws -> Double {
            let state = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(session.runtime.agent(#"{"op":"state"}"#).utf8)) as? [String: Any])
            return try XCTUnwrap(((state["resources"] as? [String: Any])?["viewport"] as? [String: Any])?["width"] as? Double)
        }
        func width(_ testId: String) throws -> CGFloat { try node(testId).frame.width }

        XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1)
        settle("the window's width") { (try? read()) == 900 }
        XCTAssertEqual(try read(), 900, "the app reads the window's width, not the list column's")
        XCTAssertEqual(try width("list-half"), 450, accuracy: 0.5, "50vw in the list's column")
        XCTAssertEqual(try width("books"), columns.listColumnWidth, accuracy: 1, "the list is still laid out in its column")
        session.presenter.press(try node("row-a").id)
        settle("the detail") { self.has("vw-a") }
        XCTAssertEqual(try width("vw-a"), 450, accuracy: 0.5, "50vw in the detail's pane")

        // The window widens and the list's column keeps its width
        window.setContentSize(NSSize(width: 1100, height: 500))
        window.layoutIfNeeded()
        settle("the wider window") { (try? read()) == 1100 }
        XCTAssertEqual(columns.listColumnWidth, 320, accuracy: 1)
        XCTAssertEqual(try read(), 1100)
        XCTAssertEqual(try width("list-half"), 550, accuracy: 0.5)
        XCTAssertEqual(try width("vw-a"), 550, accuracy: 0.5)

        // A sheet sized in viewport units is sized from the window
        session.presenter.press(try node("add-book").id)
        settle("the sheet") { self.has("route-add") && ((try? self.node("route-add").frame.width) ?? 0) > 0 }
        XCTAssertEqual(try width("route-add"), 660, accuracy: 0.5, "60vw of the window")
        let sheet = try XCTUnwrap(try node("route-add").window)
        XCTAssertFalse(sheet === window, "the route is in its sheet")
        XCTAssertEqual(sheet.frame.width, 660, accuracy: 1, "and the sheet is as wide")
    }
}
#endif
