#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation
@testable import ExactControls

/// A header's bar items (LLP 1141.004 D1) over hand-built routes: every
/// button UIKit's own item, the readouts hosted, nothing else an item, what
/// the title takes, and a readout lifted into its item and back. These
/// presenters have no kernel, so nothing is laid out; the native fixture's
/// readout, pushed and laid out, is NavigationBasicsIOSTests'.
final class BarHostedIOSTests: XCTestCase {
    private var window: UIWindow!
    private var sessions: [ExactSession] = []

    override func tearDown() {
        for session in sessions { session.destroy() }
        sessions = []
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    /// A route whose header holds a level-2 heading "Log" (id 3) and then
    /// `rest`, created as given; `kids` are the header's children after the
    /// heading, `more` any further `children` ops.
    private func route(_ rest: [[String: Any]], kids: [Int], more: [[String: Any]] = [], header: [Int]? = nil,
                       faces: [UInt32: ButtonFace] = [:]) -> Presenter {
        // A session's presenter: a face's texts are set by its text engine.
        let session = ExactApp.shared.makeSession(label: "hosted-\(UUID().uuidString)")
        sessions.append(session)
        let p = session.presenter
        if !faces.isEmpty { p.buttonFace = { faces[$0] ?? ButtonFace() } }
        window = UIWindow(frame: CGRect(x: 0, y: 0, width: 400, height: 400))
        p.viewport.frame = window.bounds
        window.addSubview(p.viewport)
        window.makeKeyAndVisible()
        var ops: [[String: Any]] = [
            ["op": "create", "id": 1, "kind": "view", "props": ["navigationKey": "log"]],
            ["op": "create", "id": 2, "kind": "view", "props": ["semanticTag": "header"]],
            ["op": "create", "id": 3, "kind": "text", "props": ["text": "Log", "accessibilityRole": "heading"]],
        ]
        ops += rest + more
        ops += [["op": "children", "id": 2, "ids": header ?? [3] + kids], ["op": "children", "id": 1, "ids": [2]], ["op": "roots", "ids": [1]]]
        p.apply(wireBatch(ops))
        return p
    }

    private func text(_ id: Int, _ words: String, _ props: [String: String] = [:], style: [String: Any] = [:]) -> [String: Any] {
        ["op": "create", "id": id, "kind": "text", "props": ["text": words].merging(props) { $1 }, "style": style]
    }

    private func status(_ id: Int, _ props: [String: String] = [:], style: [String: Any] = [:]) -> [String: Any] {
        ["op": "create", "id": id, "kind": "view", "props": ["accessibilityRole": "status"].merging(props) { $1 }, "style": style]
    }

    private let dot: [String: Any] = ["background_color": [52, 199, 89, 255], "width": 7, "height": 7]

    private func progress(_ id: Int) -> [String: Any] { ["op": "create", "id": id, "kind": "control", "props": ["type": "progress"]] }
    private func bar(_ p: Presenter) throws -> HeaderShape { try XCTUnwrap(HeaderShape(route: try XCTUnwrap(p.views[1]), back: nil, projected: true)) }

    func testTheNavigationBarTitleKeepsTheHiddenRun() throws {
        let p = route([], kids: [])
        p.apply(wireBatch([
            ["op": "props", "id": 3, "clear": ["text"]],
            paragraphWithHiddenRun(3, before: "Log", hidden: " (local)", after: ""),
        ]))
        XCTAssertEqual(try bar(p).title, "Log (local)")
    }

    /// A readout hidden as authored, by a box around it, is no item.
    func testAReadoutInABoxHiddenAsAuthoredShowsNothing() throws {
        let p = route([["op": "create", "id": 4, "kind": "view", "style": ["display": "none"]], text(5, "Saved", ["accessibilityRole": "status"])],
                      kids: [4], more: [["op": "children", "id": 4, "ids": [5]]])
        let shape = try bar(p)
        XCTAssertTrue(shape.trailing.isEmpty, "hidden by the box around it")
        XCTAssertTrue(shape.hosted.isEmpty)
    }

    /// An element the bar has no object for is no item (D1): a row of a
    /// spinner and its words is one only as a readout, else the title reads
    /// its words as the subtitle; a spinner beside the subtitle is none. A
    /// status is never the subtitle, and a symbol beside it in a row is no
    /// item.
    func testAnElementTheBarHasNoObjectForIsNoItem() throws {
        for role in ["", "status"] {
            let p = route([["op": "create", "id": 4, "kind": "view", "props": role.isEmpty ? [:] : ["accessibilityRole": role]], progress(5), text(6, "Updating")],
                          kids: [4], more: [["op": "children", "id": 4, "ids": [5, 6]]])
            let shape = try bar(p)
            XCTAssertEqual(shape.trailing.map(\.id), role.isEmpty ? [] : [4], "a readout whole, else nothing: \(role)")
            XCTAssertEqual(shape.hosted.map(\.id), role.isEmpty ? [] : [4])
            // A plain row after the heading is read for its words; a readout never.
            XCTAssertEqual(shape.group?.subtitle ?? "", role.isEmpty ? "Updating" : "", "the subtitle: \(role)")
        }
        let siblings = route([progress(5), text(6, "Updating")], kids: [5, 6])
        let apart = try bar(siblings)
        XCTAssertTrue(apart.trailing.isEmpty, "the spinner is no item")
        XCTAssertEqual(apart.group?.subtitle, "Updating")
        let status = route([["op": "create", "id": 4, "kind": "view"],
                            ["op": "create", "id": 5, "kind": "image", "props": ["imageSource": "symbol:sf/checkmark", "symbolName": "checkmark"]],
                            text(6, "Saved", ["accessibilityRole": "status"]), text(7, "3 entries")],
                           kids: [4, 7], more: [["op": "children", "id": 4, "ids": [5, 6]]])
        let saved = try bar(status)
        XCTAssertEqual(saved.trailing.map(\.id), [6], "the readout alone")
        XCTAssertEqual(saved.group?.subtitle, "3 entries")
        XCTAssertTrue(saved.group?.glyphs.isEmpty ?? true)
    }

    /// A row of glyphs beside a readout is still the glyph line, the readout
    /// its own item; beside a hidden status it is the glyph line whole.
    func testAGlyphLineBesideAReadoutStaysOne() throws {
        for hidden in [false, true] {
            let p = route([["op": "create", "id": 4, "kind": "view"],
                           ["op": "create", "id": 5, "kind": "image", "props": ["imageSource": "symbol:sf/bell.slash", "symbolName": "bell.slash"]],
                           text(6, "Muted"), text(7, "Live", ["accessibilityRole": "status"], style: hidden ? ["display": "none"] : [:])],
                          kids: [4], more: [["op": "children", "id": 4, "ids": [5, 6, 7]]])
            let shape = try bar(p)
            XCTAssertEqual(shape.group?.glyphs.map(\.symbol), ["bell.slash", nil], "hidden: \(hidden)")
            XCTAssertEqual(shape.group?.subtitle, "Muted")
            XCTAssertEqual(shape.trailing.map(\.id), hidden ? [] : [7])
        }
    }

    /// A disabled button is UIKit's disabled bar item, shown dimmed, though
    /// nothing presses it (the euxy port's "● Clock" written as one); one
    /// neither pressed nor disabled is still the page's.
    func testADisabledButtonIsADisabledItemThoughNothingPressesIt() throws {
        let button = { (id: Int, props: [String: String]) -> [String: Any] in
            ["op": "create", "id": id, "kind": "control", "props": ["type": "button", "accessibilityRole": "button"].merging(props) { $1 }]
        }
        let p = route([button(4, ["disabled": "true", "accessibilityLabel": "Clock"]), button(5, ["accessibilityLabel": "Idle"]),
                       button(6, ["disabled": "false", "accessibilityLabel": "Enabled"])], kids: [4, 5, 6])
        let shape = try XCTUnwrap(HeaderShape(route: try XCTUnwrap(p.views[1]), back: nil, projected: true))
        XCTAssertEqual(shape.trailing.map(\.id), [4])
        XCTAssertTrue(shape.trailing.first?.disabled ?? false)
        XCTAssertTrue(shape.placed.contains { $0.id == 4 })
        XCTAssertFalse(shape.placed.contains { $0.id == 5 || $0.id == 6 })
        // An inert button that presses is an item, dimmed, as in the page.
        let inert = route([["op": "create", "id": 4, "kind": "control", "handlers": ["press"], "props": ["type": "button", "accessibilityRole": "button", "accessibilityLabel": "Send", "inert": "true"]]], kids: [4])
        XCTAssertEqual(try bar(inert).trailing.first?.disabled, true)
    }

    /// Every button is UIKit's own item, drawn from its symbol and words (D1):
    /// a link of one text, a pressed row of words or holding a spinner, a
    /// badge, a badge holding a spinner, a button with a dot beside its label,
    /// a switch that hears `press`. A link is an item only with an `href` to
    /// follow. A row holding a button is walked for it. The readout is the one
    /// hosted item, and what the bar replaces is covered by a bar, so the
    /// readout lifted out of it is laid out.
    func testEveryButtonIsUIKitsItemAndOnlyAReadoutIsHosted() throws {
        let fill: [String: Any] = ["background_color": [40, 100, 200, 255], "border_radius": 16]
        let p = route([["op": "create", "id": 4, "kind": "button", "props": ["href": "/history", "accessibilityLabel": "History"]], text(5, "History"),
                       ["op": "create", "id": 6, "kind": "view", "handlers": ["press"]], text(7, "Sync"),
                       ["op": "create", "id": 8, "kind": "view", "handlers": ["press"], "props": ["accessibilityLabel": "Busy"]], progress(9),
                       ["op": "create", "id": 10, "kind": "button", "handlers": ["press"], "props": ["accessibilityLabel": "Me"]],
                       ["op": "create", "id": 11, "kind": "view", "style": fill], text(12, "AB"),
                       ["op": "create", "id": 13, "kind": "button", "handlers": ["press"], "props": ["accessibilityLabel": "Live"]],
                       ["op": "create", "id": 14, "kind": "view", "style": dot], text(15, "Live"),
                       ["op": "create", "id": 16, "kind": "control", "handlers": ["press"], "props": ["type": "checkbox", "accessibilityRole": "switch", "accessibilityLabel": "Alerts"]],
                       ["op": "create", "id": 17, "kind": "button", "props": ["accessibilityRole": "link", "accessibilityLabel": "Nowhere"]],
                       ["op": "create", "id": 18, "kind": "button", "props": ["href": "", "accessibilityLabel": "Cleared"]],
                       status(19), text(20, "Live")],
                      kids: [4, 6, 8, 10, 13, 16, 17, 18, 19],
                      more: [["op": "children", "id": 4, "ids": [5]], ["op": "children", "id": 6, "ids": [7]], ["op": "children", "id": 8, "ids": [9]],
                             ["op": "children", "id": 10, "ids": [11]], ["op": "children", "id": 11, "ids": [12]], ["op": "children", "id": 13, "ids": [14, 15]],
                             ["op": "children", "id": 19, "ids": [20]]])
        let shape = try bar(p)
        XCTAssertEqual(shape.trailing.map(\.id), [4, 6, 8, 10, 13, 16, 19], "no link that follows nothing")
        XCTAssertEqual(shape.trailing.map(\.hosted), [false, false, false, false, false, false, true])
        XCTAssertEqual(Array(shape.trailing.map(\.title).prefix(5)), ["History", "Sync", "", "AB", "Live"], "drawn from its words")
        XCTAssertEqual(shape.trailing[3].badge?.text, "AB")
        XCTAssertEqual(shape.hosted.map(\.id), [19])
        let controller = RouteController(try XCTUnwrap(p.views[1]))
        XCTAssertEqual(NavigationHost.cover(of: try XCTUnwrap(p.views[19]), in: controller), .bar)
        p.apply(wireBatch([
            ["op": "create", "id": 21, "kind": "text"],
            ["op": "children", "id": 14, "ids": [21]],
            paragraphWithHiddenRun(21, before: "New", hidden: "!", after: ""),
        ]))
        XCTAssertEqual(try bar(p).trailing.first { $0.id == 13 }?.itemBadge?.text, "New!")
        // A row holding a button is walked: the button an item, the text
        // after the subtitle none.
        let button: [String: Any] = ["op": "create", "id": 7, "kind": "button", "handlers": ["press"], "props": ["accessibilityLabel": "Retry"]]
        let walked = route([text(8, "Inbox"), ["op": "create", "id": 4, "kind": "view"], text(6, "Offline"), button], kids: [8, 4], more: [["op": "children", "id": 4, "ids": [6, 7]]])
        XCTAssertEqual(try bar(walked).trailing.map(\.id), [7])
    }

    /// The Back control UIKit's back button stands for is no item, whatever
    /// its face, and the bar hides it with what it places.
    func testTheBackControlIsUIKitsWhateverItsFace() throws {
        let back = route([["op": "create", "id": 4, "kind": "button", "handlers": ["press"], "props": ["id": "back", "accessibilityLabel": "Back"]], progress(5),
                          text(6, "Kept", style: ["appearance": "none", "written": ["appearance"]])],
                         kids: [], more: [["op": "children", "id": 4, "ids": [5]]], header: [4, 3, 6])
        let pushed = try XCTUnwrap(HeaderShape(route: try XCTUnwrap(back.views[1]), back: "back", projected: true))
        XCTAssertTrue(pushed.hosted.isEmpty, "Back is UIKit's")
        XCTAssertTrue(pushed.leading.isEmpty)
        XCTAssertTrue(pushed.placed.contains { $0.id == 4 }, "hidden with what the bar places")
    }

    /// The title's ownership is the title presented: with segments in the
    /// title view, a glyph line after the heading is no item, and a readout
    /// in it its own, lifted; when the segments go, the title takes the line
    /// again. A text its author keeps in the page (`appearance: none`) is not
    /// the subtitle.
    func testTheTitleOwnsWhatItPresents() throws {
        let tab: (Int, String, Bool) -> [String: Any] = { id, words, on in
            ["op": "create", "id": id, "kind": "button", "handlers": ["press"], "props": ["accessibilityRole": "tab", "accessibilityLabel": words, "accessibilitySelected": on ? "true" : "false"]]
        }
        let p = route([["op": "create", "id": 4, "kind": "view"],
                       ["op": "create", "id": 5, "kind": "image", "props": ["imageSource": "symbol:sf/bell.slash", "symbolName": "bell.slash"]],
                       text(6, "Muted"),
                       ["op": "create", "id": 10, "kind": "view", "props": ["accessibilityRole": "tablist"]], tab(11, "All", true), text(13, "All"), tab(12, "Missed", false), text(14, "Missed")],
                      kids: [4, 10], more: [["op": "children", "id": 4, "ids": [5, 6]], ["op": "children", "id": 10, "ids": [11, 12]],
                                            ["op": "children", "id": 11, "ids": [13]], ["op": "children", "id": 12, "ids": [14]]])
        let segmented = try bar(p)
        XCTAssertNotNil(segmented.segments)
        XCTAssertTrue(segmented.hosted.isEmpty && segmented.trailing.isEmpty, "the glyph line, which the segments' title cannot show, is no item")
        let live = route([["op": "create", "id": 4, "kind": "view"],
                          ["op": "create", "id": 5, "kind": "image", "props": ["imageSource": "symbol:sf/bell.slash", "symbolName": "bell.slash"]],
                          text(6, "Muted"), text(7, "Live", ["accessibilityRole": "status"]),
                          ["op": "create", "id": 10, "kind": "view", "props": ["accessibilityRole": "tablist"]], tab(11, "All", true), text(13, "All"), tab(12, "Missed", false), text(14, "Missed")],
                         kids: [4, 10], more: [["op": "children", "id": 4, "ids": [5, 6, 7]], ["op": "children", "id": 10, "ids": [11, 12]],
                                               ["op": "children", "id": 11, "ids": [13]], ["op": "children", "id": 12, "ids": [14]]])
        let liveRoute = RouteController(try XCTUnwrap(live.views[1]))
        let tabbed = try bar(live)
        XCTAssertEqual(tabbed.hosted.map(\.id), [7], "the readout alone")
        _ = live.navigationHost.barItems(tabbed.trailing, liveRoute)
        XCTAssertFalse(try XCTUnwrap(live.views[7]).isDescendant(of: try XCTUnwrap(live.views[4])), "lifted")
        live.apply(wireBatch([["op": "children", "id": 2, "ids": [3, 4]]]))
        let untabbed = try bar(live)
        XCTAssertEqual(untabbed.group?.glyphs.map(\.symbol), ["bell.slash", nil], "the title's glyph line")
        XCTAssertEqual(untabbed.hosted.map(\.id), [7])
        XCTAssertEqual(untabbed.trailing.map(\.id), [7])
        // A status kept in the page inside the glyph line stays there: the
        // bar hides the glyphs the title draws, not the row that holds it.
        let optOut = route([["op": "create", "id": 4, "kind": "view"],
                            ["op": "create", "id": 5, "kind": "image", "props": ["imageSource": "symbol:sf/bell.slash", "symbolName": "bell.slash"]],
                            text(6, "Muted"), text(7, "Live", ["accessibilityRole": "status"], style: ["appearance": "none", "written": ["appearance"]])],
                           kids: [4], more: [["op": "children", "id": 4, "ids": [5, 6, 7]]])
        let partial = try bar(optOut)
        XCTAssertEqual(partial.authored.map(\.id), [7])
        XCTAssertEqual(partial.group?.subtitle, "Muted")
        XCTAssertTrue(partial.hosted.isEmpty)
        XCTAssertEqual(Set(partial.placed.map(\.id)).intersection([4, 5, 6, 7]), [5, 6], "the glyphs, not the row")
        let kept = route([text(5, "3 left", style: ["appearance": "none", "written": ["appearance"]])], kids: [5])
        let shape = try XCTUnwrap(HeaderShape(route: try XCTUnwrap(kept.views[1]), back: nil, projected: true))
        XCTAssertEqual(shape.group?.subtitle ?? "", "", "kept in the page, not the bar's subtitle")
        XCTAssertTrue(shape.hosted.isEmpty)
    }

    /// A button's colour is its item's tint: its symbol's, else its text's,
    /// else the button's own.
    func testAButtonsColourIsItsItemsTint() throws {
        let press: (Int, [String: Any]) -> [String: Any] = { ["op": "create", "id": $0, "kind": "button", "handlers": ["press"], "style": $1] }
        let red: [String: Any] = ["text_color": [255, 0, 0, 255], "written": ["text_color"]]
        let p = route([press(4, [:]), text(5, "Stop", style: red), press(6, red), text(7, "Stop")],
                      kids: [4, 6], more: [["op": "children", "id": 4, "ids": [5]], ["op": "children", "id": 6, "ids": [7]]])
        let shape = try bar(p)
        for item in shape.trailing { XCTAssertEqual(Array(item.tint?.first?.prefix(3) ?? []), [255, 0, 0], "item \(item.id)") }
    }

    /// A native button's face is its title and symbol: a `color` written on
    /// the title is the item's tint where the symbol has none, over the
    /// button's own.
    func testANativeButtonsTitleColourTintsItsUncolouredSymbol() throws {
        var face = ButtonFace()
        face.title = "Stop"
        face.symbol = "stop"
        face.rows.title["text_color"] = .array([.number(255), .number(0), .number(0), .number(255)])
        face.rows.title["written"] = .array([.string("text_color")])
        let blue: [String: Any] = ["text_color": [0, 0, 255, 255], "written": ["text_color"]]
        let p = route([["op": "create", "id": 4, "kind": "control", "props": ["type": "button"],
                        "handlers": ["press"], "style": blue]], kids: [4], faces: [4: face])
        let item = try XCTUnwrap(try bar(p).trailing.first { $0.id == 4 })
        XCTAssertEqual(item.symbol, "stop")
        XCTAssertEqual(Array(item.tint?.first?.prefix(3) ?? []), [255, 0, 0])
    }

    /// A title wrapper that opts out after the bar lifted its readout keeps
    /// the readout in the page with it: the opt-out is read in the authored
    /// tree.
    func testAWrapperThatOptsOutKeepsItsLiftedReadout() throws {
        let p = route([["op": "create", "id": 8, "kind": "view", "handlers": ["press"]], status(6), text(7, "Live")],
                      kids: [], more: [["op": "children", "id": 6, "ids": [7]], ["op": "children", "id": 8, "ids": [3, 6]]], header: [8])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let first = try bar(p)
        XCTAssertEqual(first.hosted.map(\.id), [6], "the readout, hosted")
        XCTAssertEqual(first.group?.tap, 8)
        _ = p.navigationHost.barItems(first.trailing, route)
        XCTAssertFalse(try XCTUnwrap(p.views[6]).isDescendant(of: try XCTUnwrap(p.views[8])), "lifted")
        p.apply(wireBatch([["op": "style", "id": 8, "style": ["appearance": "none", "written": ["appearance"]]]]))
        let second = try bar(p)
        XCTAssertEqual(second.authored.map(\.id), [8])
        XCTAssertTrue(second.hosted.isEmpty, "kept in the page with its wrapper")
        XCTAssertTrue(second.trailing.isEmpty)
    }

    func testAKeptSearchFieldLeavesTheBarToTheNextField() throws {
        let p = route([
            ["op": "create", "id": 4, "kind": "input", "props": ["type": "search"],
             "style": ["appearance": "none", "written": ["appearance"]]],
            ["op": "create", "id": 5, "kind": "input", "props": ["type": "search"]],
        ], kids: [4, 5])
        let shape = try bar(p)
        XCTAssertEqual(shape.search?.id, 5)
        XCTAssertEqual(shape.authored.map(\.id), [4])

        let c = RouteController(try XCTUnwrap(p.views[1]))
        let nav = UINavigationController(rootViewController: c)
        c.host = p.navigationHost
        p.navigationHost.registerStack(nav)
        p.navigationHost.prepareRoutes([c], in: nav)
        let search = try XCTUnwrap(c.search)
        XCTAssertTrue(c.navigationItem.searchController === search.controller)
        XCTAssertEqual(search.field?.id, 5)
    }

    func testAKeptTablistLeavesTheBarToTheNextTablist() throws {
        func tab(_ id: Int, _ title: String) -> [String: Any] {
            ["op": "create", "id": id, "kind": "button", "props": ["accessibilityRole": "tab", "text": title],
             "handlers": ["press"]]
        }
        let p = route([
            ["op": "create", "id": 4, "kind": "view", "props": ["accessibilityRole": "tablist"],
             "style": ["appearance": "none", "written": ["appearance"]]],
            ["op": "create", "id": 5, "kind": "view", "props": ["accessibilityRole": "tablist"]],
            tab(6, "All"), tab(7, "Unread"),
        ], kids: [4, 5], more: [["op": "children", "id": 5, "ids": [6, 7]]])
        let shape = try bar(p)
        XCTAssertEqual(shape.segments?.id, 5)
        XCTAssertEqual(shape.authored.map(\.id), [4])
        XCTAssertTrue(shape.placed.contains { $0.id == 5 })
    }

    /// What `display: none` hides keeps no part of its header: an element its author keeps, hidden so or in a
    /// box hidden so, leaves the bar the header whole.
    func testAKeptElementDisplayNoneHidesKeepsNoPartOfTheHeader() throws {
        let kept: [String: Any] = ["appearance": "none", "written": ["appearance"]]
        let p = route([["op": "create", "id": 4, "kind": "view", "style": ["display": "none"]], text(5, "Draft", style: kept)],
                      kids: [4], more: [["op": "children", "id": 4, "ids": [5]]])
        let c = RouteController(try XCTUnwrap(p.views[1])), nav = UINavigationController(rootViewController: c)
        c.host = p.navigationHost
        p.navigationHost.registerStack(nav)
        func display(_ box: String, _ element: String) {
            p.apply(wireBatch([["op": "style", "id": 4, "style": ["display": box]],
                               ["op": "style", "id": 5, "style": kept.merging(["display": element]) { $1 }]]))
            p.navigationHost.prepareRoutes([c], in: nav)
        }
        p.navigationHost.prepareRoutes([c], in: nav)
        XCTAssertEqual(try bar(p).authored.map(\.id), [], "in a box `display: none` hides")
        XCTAssertTrue(c.lifted === p.views[2], "the bar takes the header whole")
        display("block", "none")
        XCTAssertEqual(try bar(p).authored.map(\.id), [], "itself `display: none`")
        XCTAssertTrue(c.lifted === p.views[2], "the bar takes the header whole")
        display("block", "block")
        XCTAssertEqual(try bar(p).authored.map(\.id), [5], "shown, it is kept")
        XCTAssertNil(c.lifted, "and its header stays in the page")
    }

    /// The item holds the readout's own view, lifted out of the header; the
    /// next projection finds it at its place, and a bar that stops showing it
    /// puts it back there.
    func testAHostedItemHoldsTheReadoutsOwnView() throws {
        let p = route([status(4), progress(6), text(7, "Syncing"), text(5, "3 left")],
                      kids: [4, 5], more: [["op": "children", "id": 4, "ids": [6, 7]]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let element = try XCTUnwrap(p.views[4])
        let first = try bar(p)
        let item = try XCTUnwrap(p.navigationHost.barItems(first.trailing, route).first)
        let view = try XCTUnwrap(item.customView as? HostedItemView)
        XCTAssertTrue(view.node === element)
        XCTAssertTrue(element.superview === view.stand, "lifted into the item")
        XCTAssertTrue(p.navigation.lifted?.parent(of: element) === p.views[2], "the header is still its parent")
        XCTAssertTrue(p.pressBox(of: try XCTUnwrap(p.views[2]), from: try XCTUnwrap(p.views[7])) === element)
        XCTAssertEqual(try bar(p).trailing.map(\.id), [4], "found where it was")
        XCTAssertTrue(p.navigationHost.barItems(try bar(p).trailing, route).first === item, "the same item")
        if #available(iOS 26.0, *) { XCTAssertTrue(item.hidesSharedBackground, "a readout presses nothing: no glass") }
        p.navigationHost.barHosted.show([], in: route)
        XCTAssertTrue(element.superview === p.views[2]?.container, "back in the header")
        XCTAssertEqual(p.views[2]?.container.subviews.compactMap { ($0 as? NodeView)?.id }, [3, 4, 5], "at its place")
    }

    /// UIKit brings an item into the bar at the size its view has then, and
    /// takes it out with an animation that shows its view (D3). A readout's
    /// item is in the bar while its element has a size: a new element's comes
    /// in once it is laid out, at that size, and an element that loses its
    /// size, or goes, leaves its item a picture of it for that animation.
    func testAReadoutsItemIsInTheBarWhileItsElementHasASize() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "UIKit lays out the bar in the app window")
        }
        let p = route([], kids: [])
        let (c, nav) = try shownRoute(p, in: scene)
        func shown() -> [UIBarButtonItem] { c.navigationItem.rightBarButtonItems ?? [] }
        func frame(_ w: Double, _ h: Double) -> [String: Any] { ["op": "frame", "id": 4, "x": 0.0, "y": 0.0, "w": w, "h": h] }
        p.apply(wireBatch([status(4), text(5, "Updating"), ["op": "children", "id": 4, "ids": [5]], ["op": "children", "id": 2, "ids": [3, 4]]]))
        p.navigationHost.prepareRoutes([c], in: nav)
        XCTAssertEqual(p.navigationHost.barHosted.blocks.keys.sorted(), [4], "the element is given its block")
        XCTAssertTrue(shown().isEmpty, "and its item waits for its layout")
        // Without it, a group's space stays only between two items
        let waiting = try XCTUnwrap(p.navigationHost.barItems(try bar(p).trailing, c).first)
        let (a, b) = (UIBarButtonItem(), UIBarButtonItem())
        let (one, two) = (UIBarButtonItem(barButtonSystemItem: .fixedSpace, target: nil, action: nil), UIBarButtonItem(barButtonSystemItem: .fixedSpace, target: nil, action: nil))
        let spaces = c.barSpaces
        c.barSpaces = [90: one, 91: two]
        XCTAssertEqual(p.navigationHost.shown([waiting, one, a], in: c), [a])
        XCTAssertEqual(p.navigationHost.shown([a, one, waiting], in: c), [a])
        XCTAssertEqual(p.navigationHost.shown([a, one, waiting, two, b], in: c), [a, two, b])
        c.barSpaces = spaces
        p.apply(wireBatch([frame(90, 22)]))
        let item = try XCTUnwrap(shown().first, "laid out, it comes in")
        let view = try XCTUnwrap(item.customView as? HostedItemView)
        XCTAssertEqual(view.size, CGSize(width: 90, height: 22), "at its size")
        waitFor("UIKit lays the item out") { view.window != nil && abs(view.bounds.width - 90) < 0.5 }
        XCTAssertNil(view.picture)
        p.apply(wireBatch([frame(0, 0)]))
        XCTAssertTrue(shown().isEmpty, "emptied, it leaves")
        XCTAssertNotNil(view.picture, "with a picture of what it showed")
        XCTAssertEqual(view.bounds.width, 90, accuracy: 0.5, "at the size it had")
        p.apply(wireBatch([frame(20, 20)]))
        XCTAssertTrue(shown().first === item && view.picture == nil, "given a size again, it comes back as itself")
        waitFor("UIKit lays the item out again") { view.window != nil && view.bounds.width < 89 }
        // Moved in the header, it reads the same to the bar, which hosts it again
        p.apply(wireBatch([["op": "create", "id": 6, "kind": "view"], ["op": "children", "id": 6, "ids": [4]], ["op": "children", "id": 2, "ids": [3, 6]]]))
        XCTAssertEqual(try bar(p).trailing.map(\.id), [4])
        XCTAssertTrue(view.picture?.superview === view && view.stand.subviews.isEmpty, "the item it left keeps a picture of it")
        let moved = try XCTUnwrap(shown().first?.customView as? HostedItemView, "the bar takes that item out and hosts it again")
        XCTAssertTrue(moved !== view && moved.node === p.views[4] && moved.picture == nil && shown().count == 1)
        waitFor("UIKit lays the new item out") { moved.window != nil }
        p.apply(wireBatch([["op": "children", "id": 6, "ids": []], ["op": "destroy", "id": 5], ["op": "destroy", "id": 4]]))
        XCTAssertNotNil(moved.picture, "the element leaves a picture of it in the item")
        XCTAssertTrue(shown().isEmpty, "which UIKit takes out")
    }

    /// UIKit gives an item narrower than its minimum (a spinner alone) that
    /// minimum, and the readout is drawn in it (D3): at the bar's edge in the
    /// item nearest it, on the bar's layout margin where a wider item's edge
    /// falls, a leading one where no Back button is; centred in any other, as
    /// UIKit's own spinner draws in a custom view's frame.
    func testANarrowReadoutSitsAtTheBarsEdgeOnlyInTheOutermostItem() throws {
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "UIKit lays out the bar in the app window")
        }
        let frame = { (id: Int) -> [String: Any] in ["op": "frame", "id": id, "x": 0.0, "y": 0.0, "w": 20.0, "h": 20.0] }
        let p = route([status(7), status(6), status(4), frame(7), frame(6), frame(4)], kids: [6, 4], header: [7, 3, 6, 4])
        let (c, nav) = try shownRoute(p, in: scene)
        p.navigationHost.prepareRoutes([c], in: nav)
        func view(_ items: [UIBarButtonItem]?, _ id: UInt32) throws -> HostedItemView {
            try XCTUnwrap((items ?? []).compactMap { $0.customView as? HostedItemView }.first { $0.node.id == id }, "\(id)")
        }
        let (leading, outer, inner) = (try view(c.navigationItem.leftBarButtonItems, 7), try view(c.navigationItem.rightBarButtonItems, 4), try view(c.navigationItem.rightBarButtonItems, 6))
        waitFor("UIKit widens each item to its minimum") { [leading, outer, inner].allSatisfy { $0.window != nil && $0.bounds.width > 20.5 } }
        for v in [leading, outer, inner] { v.layoutIfNeeded() }
        XCTAssertEqual(leading.stand.frame.minX, 0, accuracy: 0.5, "the leading item's at its leading edge")
        XCTAssertEqual(outer.stand.frame.maxX, outer.bounds.width, accuracy: 0.5, "the outermost trailing item's at its trailing edge")
        XCTAssertEqual(inner.stand.frame.midX, inner.bounds.midX, accuracy: 0.5, "an inner one's centred")
    }

    /// A route over the hand-built presenter `p`, the root of a stack Exact keeps, shown in the app's window.
    private func shownRoute(_ p: Presenter, in scene: UIWindowScene) throws -> (RouteController, UINavigationController) {
        let c = RouteController(try XCTUnwrap(p.views[1])), nav = UINavigationController(rootViewController: c)
        c.host = p.navigationHost
        window.isHidden = true
        window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        window.rootViewController = nav
        window.makeKeyAndVisible()
        p.navigationHost.registerStack(nav)
        p.navigationHost.prepareRoutes([c], in: nav)
        return (c, nav)
    }

    func testAPressInAReadoutsPopoverUsesThePopoversMount() throws {
        let popover: [String: Any] = ["op": "create", "id": 5, "kind": "view",
                                      "props": ["id": "details", "popover": "manual"]]
        let p = route([status(4), popover, text(6, "Details"), text(7, "Ready")], kids: [4], more: [
            ["op": "props", "id": 2, "handlers": ["press"]],
            ["op": "children", "id": 4, "ids": [5, 7]],
            ["op": "children", "id": 5, "ids": [6]],
        ])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let view = try XCTUnwrap(p.navigationHost.barItems(try bar(p).trailing, route).first?.customView)
        window.addSubview(view)
        let header = try XCTUnwrap(p.views[2]), readout = try XCTUnwrap(p.views[4])
        let pop = try XCTUnwrap(p.views[5]), start = try XCTUnwrap(p.views[6])
        p.menus.action("showPopover", ["details"])
        XCTAssertTrue(p.listenerParent(of: pop) === readout.container)
        XCTAssertFalse(pop.isDescendant(of: readout))
        XCTAssertTrue(p.pressBox(of: header, from: start) === start)
    }

    func testADestroyedReadoutParentLosesItsRecordedChildren() throws {
        let wrapper: [String: Any] = ["op": "create", "id": 20, "kind": "view"]
        let p = route([wrapper, status(22)], kids: [20], more: [["op": "children", "id": 20, "ids": [22]]])
        let navigation = p.navigationHost
        let route = RouteController(try XCTUnwrap(p.views[1]))
        _ = navigation.barItems(try bar(p).trailing, route)
        XCTAssertEqual(navigation.barHosted.blocks.keys.sorted(), [22])
        weak var removed = p.views[20]
        autoreleasepool {
            p.apply(wireBatch([["op": "children", "id": 2, "ids": [3]],
                               ["op": "destroy", "id": 20], ["op": "destroy", "id": 22]]))
        }
        XCTAssertNil(removed)
        navigation.barHosted.show([], in: route)
        p.apply(wireBatch([wrapper]))
        let replacement = try XCTUnwrap(p.views[20])
        XCTAssertNil(navigation.barHosted.recordedIDs(of: replacement))
    }

    func testNavigationResetReleasesAReadoutOutsideTheControllerCache() throws {
        let p = route([status(4)], kids: [4])
        let navigation = p.navigationHost
        let route = RouteController(try XCTUnwrap(p.views[1]))
        _ = navigation.barItems(try bar(p).trailing, route)
        let header = try XCTUnwrap(p.views[2])
        XCTAssertEqual(navigation.barHosted.blocks.keys.sorted(), [4])
        navigation.reset()
        XCTAssertTrue(navigation.barHosted.blocks.isEmpty)
        XCTAssertNil(navigation.barHosted.recordedIDs(of: header))
        XCTAssertTrue(p.views[4]?.superview === header.container)
    }

    /// A readout in the heading's box, lifted into its item, leaves the title as
    /// the first projection made it: the box holds a bar item, so it is no
    /// wrapper and the filled box in it no avatar, before the lift and after.
    func testALiftedReadoutInTheHeadingsBoxLeavesTheTitleAsItWas() throws {
        let p = route([["op": "create", "id": 8, "kind": "view"],
                       ["op": "create", "id": 4, "kind": "view", "style": ["background_color": [40, 100, 200, 255], "border_radius": 16]],
                       text(5, "AB"), status(6), text(7, "Live")],
                      kids: [], more: [["op": "children", "id": 4, "ids": [5]], ["op": "children", "id": 6, "ids": [7]],
                                       ["op": "children", "id": 8, "ids": [4, 3, 6]]], header: [8])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let first = try bar(p)
        XCTAssertEqual(first.trailing.map(\.id), [6], "the readout, hosted")
        XCTAssertNil(first.group?.avatar)
        _ = p.navigationHost.barItems(first.trailing, route)
        XCTAssertFalse(try XCTUnwrap(p.views[6]).isDescendant(of: try XCTUnwrap(p.views[8])), "lifted")
        let second = try bar(p)
        XCTAssertNil(second.group?.avatar, "still no avatar")
        XCTAssertEqual(second.trailing.map(\.id), [6])
    }

    func testABoxedButtonKeepsItsSymbolWordsAndAccessibleName() throws {
        let p = route([
            ["op": "create", "id": 4, "kind": "button", "handlers": ["press"]],
            ["op": "create", "id": 5, "kind": "view", "style": ["display": "flex", "column_gap": 6, "align_items": "center"]],
            ["op": "create", "id": 6, "kind": "view"],
            ["op": "create", "id": 7, "kind": "image", "props": ["imageSource": "symbol:add", "symbolName": "plus", "accessibilityLabel": "Plus"]],
            text(8, "Add", ["semanticTag": "p"]),
        ], kids: [4], more: [
            ["op": "children", "id": 4, "ids": [5]], ["op": "children", "id": 5, "ids": [6]],
            ["op": "children", "id": 6, "ids": [7, 8]],
        ])
        let shape = try XCTUnwrap(bar(p).trailing.first)
        XCTAssertEqual(shape.title, "Add")
        XCTAssertNotNil(shape.image(dimmed: false))
        let controller = RouteController(try XCTUnwrap(p.views[1]))
        func item() throws -> UIBarButtonItem {
            try XCTUnwrap(p.navigationHost.barItems(bar(p).trailing, controller).first)
        }
        XCTAssertEqual(try item().accessibilityLabel, "Plus Add")
        p.apply(wireBatch([["op": "children", "id": 6, "ids": [7]]]))
        XCTAssertEqual(try item().accessibilityLabel, "Plus")
        p.apply(wireBatch([["op": "props", "id": 4, "set": ["accessibilityLabel": "New"], "clear": []]]))
        XCTAssertEqual(try item().accessibilityLabel, "New")
        p.apply(wireBatch([
            ["op": "props", "id": 4, "set": [:], "clear": ["accessibilityLabel"]],
            ["op": "props", "id": 7, "set": [:], "clear": ["accessibilityLabel"]],
        ]))
        XCTAssertNil(try item().accessibilityLabel)
    }

    func testTextNodesSupplyWordsToAButtonBadgeAndReadoutRegardlessOfTag() throws {
        let time = ["semanticTag": "time"]
        let p = route([
            ["op": "create", "id": 4, "kind": "button", "handlers": ["press"]],
            text(5, "2 minutes ago", time),
            ["op": "create", "id": 6, "kind": "button", "handlers": ["press"]],
            ["op": "create", "id": 7, "kind": "view", "style": dot],
            text(8, "0:42", time), status(9), text(10, "Updated", ["semanticTag": "p"]),
            text(11, "at", ["semanticTag": "strong"]), text(12, "about", ["semanticTag": "em"]),
            text(13, "3 PM", time),
        ], kids: [4, 6, 9], more: [
            ["op": "children", "id": 4, "ids": [5]], ["op": "children", "id": 6, "ids": [7]],
            ["op": "children", "id": 7, "ids": [8]], ["op": "children", "id": 9, "ids": [10, 11, 12, 13]],
        ])
        p.apply(wireBatch([
            ["op": "props", "id": 5, "clear": ["text"]],
            paragraphWithHiddenRun(5, before: "2 minutes ago", hidden: " (local)", after: ""),
        ]))
        let controller = RouteController(try XCTUnwrap(p.views[1]))
        let shape = try bar(p)
        let items = p.navigationHost.barItems(shape.trailing, controller)
        XCTAssertEqual(items.first?.title, "2 minutes ago (local)")
        let badge = try XCTUnwrap(shape.trailing.first { $0.id == 6 }?.badge)
        XCTAssertEqual(badge.text, "0:42")
        XCTAssertNotNil(items.dropFirst().first?.image)
        XCTAssertEqual(items.last?.customView?.accessibilityElements?.compactMap {
            ($0 as? UIAccessibilityElement)?.accessibilityLabel
        }, ["Updated at about 3 PM"])
    }

    func testABlankTextDoesNotTakeTheSubtitle() throws {
        let p = route([
            text(4, ""), text(5, " "), text(6, "2 minutes ago", ["semanticTag": "time"]),
            text(7, " "), ["op": "create", "id": 8, "kind": "view"],
        ], kids: [4, 5, 6, 7])
        func check() throws {
            let group = try XCTUnwrap(bar(p).group)
            XCTAssertEqual(group.subtitle, "2 minutes ago")
            XCTAssertEqual(group.placed.map(\.id), [6])
        }
        try check()
        p.apply(wireBatch([
            ["op": "children", "id": 2, "ids": [8]], ["op": "children", "id": 8, "ids": [3, 4, 5, 6, 7]],
        ]))
        try check()
        p.apply(wireBatch([["op": "props", "id": 6, "set": ["text": "3 minutes ago"], "clear": []]]))
        XCTAssertEqual(try bar(p).group?.subtitle, "3 minutes ago")
    }

    func testABlankTextDoesNotSupplyWordsToAGlyphLine() throws {
        let p = route([
            ["op": "create", "id": 4, "kind": "view", "style": ["display": "flex"]],
            ["op": "create", "id": 5, "kind": "image", "props": ["imageSource": "symbol:sf/bell.slash", "symbolName": "bell.slash"]],
            text(6, " "), text(7, "Muted"),
        ], kids: [4], more: [["op": "children", "id": 4, "ids": [5, 6, 7]]])
        let group = try XCTUnwrap(bar(p).group)
        XCTAssertEqual(group.glyphs, [.init(symbol: "bell.slash", text: ""), .init(symbol: nil, text: "Muted")])
        XCTAssertEqual(group.subtitle, "Muted")
        p.apply(wireBatch([["op": "children", "id": 4, "ids": [5, 6]]]))
        XCTAssertNil(try bar(p).group, "a symbol without words is not a glyph line")
    }

    /// A second text after the subtitle is no item; once the first goes, it
    /// is the subtitle.
    func testASecondTextIsNoItemAndTheSubtitleOnceTheFirstGoes() throws {
        let p = route([text(5, "3 left"), text(6, "synced")], kids: [5, 6])
        let first = try bar(p)
        XCTAssertEqual(first.group?.subtitle, "3 left")
        XCTAssertTrue(first.trailing.isEmpty)
        p.apply(wireBatch([["op": "children", "id": 2, "ids": [3, 6]]]))
        XCTAssertEqual(try bar(p).group?.subtitle, "synced")
    }

    /// A bar item's own colour that is the tint is UIKit's tint, which follows the bar's and dims
    /// with it; a share of the tint (`Highlight`) is a colour of the button's tint, undimmed while
    /// UIKit dims tints: the item keeps the colour it is given
    func testABarItemsTintColourIsUIKitsTintOrMadeFromItsButtons() throws {
        let p = route([["op": "create", "id": 4, "kind": "button", "handlers": ["press"], "props": ["accessibilityLabel": "Edit"],
                        "style": ["text_color": ["sys": "@tint", "c": [0, 122, 255, 255]], "written": ["text_color"]]],
                       text(5, "Edit"),
                       ["op": "create", "id": 6, "kind": "button", "handlers": ["press"], "props": ["accessibilityLabel": "Mark"],
                        "style": ["text_color": ["sys": "@tint/0.2", "c": [0, 122, 255, 51]], "written": ["text_color"]]],
                       text(7, "Mark")], kids: [4, 6], more: [["op": "children", "id": 4, "ids": [5]], ["op": "children", "id": 6, "ids": [7]]])
        window.tintColor = UIColor(red: 1, green: 0, blue: 0, alpha: 1)
        func item(_ id: UInt32) throws -> HeaderShape.Item {
            let shape = try XCTUnwrap(HeaderShape(route: try XCTUnwrap(p.views[1]), back: nil, projected: true))
            return try XCTUnwrap(shape.trailing.first { $0.id == id }, "the button is a bar item: \(shape.trailing.map(\.id))")
        }
        XCTAssertTrue(try item(4).followsTint, "the tint itself: UIKit's")
        XCTAssertNil(try item(4).tint)
        func share() throws -> [Double] { try XCTUnwrap(item(6).tint?.first, "a share of the tint is a colour of its own") }
        for (got, want) in zip(try share(), [255.0, 0, 0, 51]) { XCTAssertEqual(got, want, accuracy: 2, "a fifth of the button's red tint") }
        p.viewport.tintAdjustmentMode = .dimmed
        defer { p.viewport.tintAdjustmentMode = .automatic }
        for (got, want) in zip(try share(), [255.0, 0, 0, 51]) { XCTAssertEqual(got, want, accuracy: 2, "a fifth of the red tint, undimmed, while dimmed") }
    }

    private func until(_ what: String, _ seconds: Double = 5, _ done: () -> Bool) {
        let deadline = Date().addingTimeInterval(seconds)
        while !done(), Date() < deadline { RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02)) }
        XCTAssertTrue(done(), what)
    }

    /// `bar-hosted.contract` booted in a window of a phone's size, its first route shown.
    private func session() throws -> ExactSession {
        let plan = try fixturePlan("BAR_HOSTED")
        let session = ExactApp.shared.makeSession(label: "bar-hosted-\(UUID().uuidString)")
        sessions.append(session)
        let view = ExactView(session: session), host = UIViewController()
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
        window.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        XCTAssertNil(session.boot(plan: plan, size: CGSize(width: 402, height: 874)).error)
        view.frame = host.view.bounds
        view.layoutIfNeeded()
        until("the first route") { session.presenter.navigationHost.primaryNavigation?.topViewController is RouteController }
        // A readout comes into the bar once its element is laid out.
        let home = try XCTUnwrap(session.presenter.navigationHost.primaryNavigation?.topViewController)
        until("the first route's readouts are in its bar") { self.shown("sync-status", on: home) != nil && self.shown("syncing", on: home) != nil }
        return session
    }

    private func node(_ testId: String, in p: Presenter) throws -> NodeView {
        try XCTUnwrap(p.views.values.first { $0.props["testId"] == testId }, testId)
    }

    private func item(_ testId: String, on c: UIViewController) throws -> UIBarButtonItem {
        try XCTUnwrap(shown(testId, on: c), testId)
    }

    /// The bar item of `testId` on `c`'s bar, if the bar shows it.
    private func shown(_ testId: String, on c: UIViewController) -> UIBarButtonItem? {
        ((c.navigationItem.leftBarButtonItems ?? []) + (c.navigationItem.rightBarButtonItems ?? [])).first { $0.accessibilityIdentifier == testId }
    }

    private func tap(_ point: CGPoint, with touch: TouchRunner) throws {
        var request = try TouchRunner.aim(point, in: window)
        request["op"] = "tap"
        XCTAssertEqual(try touch.ask(request)["done"] as? Bool, true)
    }

    /// A press that bubbles out of the item can end anywhere inside it.
    func testATapOnAHostedReadoutPressesItsHeader() throws {
        guard ProcessInfo.processInfo.environment["EXACT_TOUCH_PORT"] != nil else {
            throw missing("touch", "a touch in the bar reaches the header through UIKit")
        }
        let touch = try TouchRunner(self)
        defer { touch.connection.cancel() }
        let session = try session(), p = session.presenter
        let row = try node("sync-status", in: p), words = try node("sync-text", in: p)
        let presses = try node("header-presses", in: p)
        let center = { words.convert(CGPoint(x: words.bounds.midX, y: words.bounds.midY), to: self.window) }
        waitFor("the readout's words are hit-testable in the bar") {
            words.window === self.window && words.bounds.width > 2 && Agent.frontRefusal(self.window) == nil
                && self.window.hitTest(center(), with: nil)?.isDescendant(of: words) == true
        }
        CATransaction.flush()
        waitForMainQueue()
        XCTAssertEqual(presses.drawnContent, "0")
        try tap(center(), with: touch)
        waitFor("the hosted readout's tap pressed the header", cap: 5) { presses.drawnContent == "1" }

        let start = CGPoint(x: 2, y: words.bounds.midY), finish = CGPoint(x: -2, y: words.bounds.midY)
        XCTAssertFalse(words.bounds.contains(finish))
        XCTAssertTrue(row.bounds.contains(words.convert(finish, to: row)))
        let point = words.convert(start, to: window)
        XCTAssertTrue(window.hitTest(point, with: nil)?.isDescendant(of: words) == true)
        var request = try TouchRunner.aim(point, in: window)
        let end = try TouchRunner.aim(words.convert(finish, to: window), in: window)
        request.merge(["op": "drag", "to": end["point"]!, "screenTo": end["screen"]!,
                       "press": 0.02, "hold": 0.0, "velocity": 25]) { _, new in new }
        XCTAssertEqual(try touch.ask(request)["done"] as? Bool, true)
        waitFor("a release in the row's padding pressed the header", cap: 5) { presses.drawnContent == "2" }
    }

    private func stops(in object: NSObject) -> [NSObject] {
        if let view = object as? UIView, view.isHidden || view.accessibilityElementsHidden { return [] }
        if object.isAccessibilityElement { return [object] }
        let children = object.accessibilityElements ?? (object as? UIView)?.subviews ?? []
        return children.compactMap { $0 as? NSObject }.flatMap { stops(in: $0) }
    }

    func testALabelledReadoutKeepsItsCurrentTextAsItsValue() throws {
        let p = route([status(4, ["accessibilityLabel": "Elapsed time"]), text(5, "1:05.32")],
                      kids: [4], more: [["op": "children", "id": 4, "ids": [5]]])
        let navigation = p.navigationHost
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let view = try XCTUnwrap(navigation.barItems(try bar(p).trailing, route).first?.customView)
        let element = try XCTUnwrap(stops(in: view).first)
        XCTAssertEqual(element.accessibilityLabel, "Elapsed time")
        XCTAssertEqual(element.accessibilityValue, "1:05.32")
        p.apply(wireBatch([["op": "props", "id": 5, "set": ["text": "1:06.07"]]]))
        XCTAssertTrue(stops(in: view).first === element)
        XCTAssertEqual(element.accessibilityLabel, "Elapsed time")
        XCTAssertEqual(element.accessibilityValue, "1:06.07")
        p.apply(wireBatch([["op": "props", "id": 5, "set": ["text": "  Elapsed time\n"]]]))
        XCTAssertNil(element.accessibilityValue)
    }

    func testAReadoutSpeaksOnlyExposedTextAsItsValue() throws {
        let p = route([status(4, ["accessibilityLabelledBy": "sync"]),
                       text(5, "Ready"), text(6, "Failed", style: ["visibility": "hidden"]),
                       text(7, "Sync", ["id": "sync"], style: ["visibility": "hidden"])],
                      kids: [4], more: [["op": "children", "id": 4, "ids": [5, 6, 7]]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let view = try XCTUnwrap(p.navigationHost.barItems(try bar(p).trailing, route).first?.customView)
        let element = try XCTUnwrap(stops(in: view).first)
        XCTAssertEqual(element.accessibilityLabel, "Sync")
        XCTAssertEqual(element.accessibilityValue, "Ready")
        p.apply(wireBatch([["op": "style", "id": 6, "style": ["visibility": "visible"]]]))
        XCTAssertEqual(element.accessibilityValue, "Ready Failed")
        p.apply(wireBatch([["op": "style", "id": 6, "style": ["visibility": "hidden"]]]))
        XCTAssertEqual(element.accessibilityValue, "Ready")
        XCTAssertEqual(element.accessibilityLabel, "Sync")
    }

    /// What is built for VoiceOver alone leaves out a run `aria-hidden` takes out, on it or on a run around
    /// it, an image in the text among them: a readout's name and value, and a bar button's label, whose
    /// drawn title keeps the run.
    func testReadoutNamesAndValuesOmitAriaHiddenRuns() throws {
        let quiet = ["accessibilityElementsHidden": "true"]
        func image(_ id: Int, in paragraph: Int, _ label: String, _ more: [String: String] = [:]) -> [String: Any] {
            ["id": id, "parent": paragraph, "paint": true, "props": ["text": "\u{fffc}", "inlineBox": "12 12 0 0", "accessibilityLabel": label].merging(more) { $1 }]
        }
        func runs(_ id: Int) -> [String: Any] {
            ["op": "paragraph", "id": id, "runs": [
                ["id": id + 1, "parent": id, "paint": true, "props": ["text": "Ready"]],
                ["id": id + 2, "parent": id, "paint": true, "props": ["text": " ●", "accessibilityElementsHidden": "true"]],
                ["id": id + 3, "parent": id, "paint": false, "props": quiet],
                ["id": id + 4, "parent": id + 3, "paint": true, "props": ["text": " now"]],
                image(id + 5, in: id, " done"), image(id + 6, in: id, " mark", quiet),
            ]]
        }
        let p = route([status(4, ["accessibilityLabel": "Sync"]), ["op": "create", "id": 10, "kind": "text"], status(5), ["op": "create", "id": 20, "kind": "text"],
                       ["op": "create", "id": 6, "kind": "button", "handlers": ["press"]], ["op": "create", "id": 30, "kind": "text"]],
                      kids: [4, 5, 6], more: [["op": "children", "id": 4, "ids": [10]], ["op": "children", "id": 5, "ids": [20]], ["op": "children", "id": 6, "ids": [30]]])
        p.apply(wireBatch([runs(10), runs(20), ["op": "paragraph", "id": 30, "runs": [
            ["id": 31, "parent": 30, "paint": true, "props": ["text": "Live"]],
            ["id": 32, "parent": 30, "paint": true, "props": ["text": " ●"].merging(quiet) { $1 }],
        ]]]))
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let shape = try bar(p)
        let items = p.navigationHost.barItems(shape.trailing, route)
        let labelled = try XCTUnwrap(stops(in: try XCTUnwrap(items.first?.customView)).first)
        XCTAssertEqual(labelled.accessibilityLabel, "Sync")
        XCTAssertEqual(labelled.accessibilityValue, "Ready done")
        XCTAssertEqual(stops(in: try XCTUnwrap(items.dropFirst().first?.customView)).map(\.accessibilityLabel), ["Ready done"])
        XCTAssertEqual(shape.trailing.last?.title, "Live ●")
        XCTAssertEqual(shape.trailing.last?.label, "Live")
    }

    func testReadoutNamesAndValuesOmitControlsWithTheirOwnStops() throws {
        _ = try checkReadoutNamesAndValues()
    }

    func testAReadoutsSwitchKeepsItsOwnStop() throws {
        guard Presenter.axRuntimeLoaded else { throw missing("accessibility", "UIKit exposes the switch with its accessibility runtime") }
        let (view, toggle) = try checkReadoutNamesAndValues()
        let switchStops = stops(in: view)
        XCTAssertEqual(switchStops.map(\.accessibilityLabel), ["Notifications", "Alerts"])
        XCTAssertTrue(switchStops.last === toggle)
    }

    private func checkReadoutNamesAndValues() throws -> (UIView, UISwitch) {
        func button(_ id: Int) -> [String: Any] { ["op": "create", "id": id, "kind": "button", "handlers": ["press"]] }
        let alerts: [String: Any] = ["op": "create", "id": 16, "kind": "control",
                                     "props": ["type": "checkbox", "accessibilityRole": "switch", "accessibilityLabel": "Alerts"]]
        let p = route([status(4), text(5, "Offline"), button(6), text(7, "Retry"),
                       status(8, ["accessibilityLabel": "Sync"]), text(9, "Failed"), button(10), text(11, "Again"),
                       status(12), button(13), text(14, "Reconnect"), status(15), alerts, text(17, "Notifications")],
                      kids: [4, 8, 12, 15],
                      more: [["op": "children", "id": 4, "ids": [5, 6]], ["op": "children", "id": 6, "ids": [7]],
                             ["op": "children", "id": 8, "ids": [9, 10]], ["op": "children", "id": 10, "ids": [11]],
                             ["op": "children", "id": 12, "ids": [13]], ["op": "children", "id": 13, "ids": [14]],
                             ["op": "children", "id": 15, "ids": [17, 16]]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let shape = try bar(p)
        XCTAssertEqual(shape.trailing.map(\.id), [4, 8, 12, 15])
        let items = p.navigationHost.barItems(shape.trailing, route)
        let nameless = try XCTUnwrap(items.first?.customView)
        XCTAssertEqual(stops(in: nameless).map(\.accessibilityLabel), ["Offline", "Retry"])
        XCTAssertEqual(nameless.largeContentTitle, "Offline")
        XCTAssertEqual((items[0].menuRepresentation as? UIAction)?.title, "Offline")
        let labelledView = try XCTUnwrap(items.dropFirst().first?.customView)
        let labelled = stops(in: labelledView)
        XCTAssertEqual(labelled.map(\.accessibilityLabel), ["Sync", "Again"])
        XCTAssertEqual(labelled.first?.accessibilityValue, "Failed")
        XCTAssertEqual(labelledView.largeContentTitle, "Sync, Failed")
        XCTAssertEqual((items[1].menuRepresentation as? UIAction)?.title, "Sync")
        let buttonOnly = try XCTUnwrap(items.dropFirst(2).first?.customView)
        XCTAssertEqual(stops(in: buttonOnly).map(\.accessibilityLabel), ["Reconnect"])
        XCTAssertNil(buttonOnly.largeContentTitle)
        XCTAssertNil(items[2].menuRepresentation)
        let switchReadout = try XCTUnwrap(items.dropFirst(3).first?.customView as? HostedItemView)
        let toggle = try XCTUnwrap(p.controls.controls[16] as? UISwitch)
        XCTAssertEqual(stops(in: switchReadout).first?.accessibilityLabel, "Notifications")
        XCTAssertEqual((items[3].menuRepresentation as? UIAction)?.title, "Notifications")
        XCTAssertEqual(switchReadout.largeContentTitle, "Notifications")
        p.apply(wireBatch([["op": "props", "id": 12, "set": ["accessibilityLabel": "Network"]]]))
        let namedButtonOnly = stops(in: buttonOnly)
        XCTAssertEqual(namedButtonOnly.map(\.accessibilityLabel), ["Network", "Reconnect"])
        XCTAssertNil(namedButtonOnly.first?.accessibilityValue)
        XCTAssertEqual(buttonOnly.largeContentTitle, "Network")
        XCTAssertEqual((items[2].menuRepresentation as? UIAction)?.title, "Network")
        return (switchReadout, toggle)
    }

    func testAReadoutSpeaksAnInlineLinkOnce() throws {
        let p = route([status(4), ["op": "create", "id": 5, "kind": "text"]],
                      kids: [4], more: [["op": "children", "id": 4, "ids": [5]]])
        p.apply(wireBatch([["op": "paragraph", "id": 5, "runs": [
            ["id": 6, "parent": 5, "paint": true, "props": ["text": "Offline "]],
            ["id": 7, "parent": 5, "paint": true, "props": ["text": "Retry", "href": "/retry"]],
        ]]]))
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let item = try XCTUnwrap(p.navigationHost.barItems(try bar(p).trailing, route).first)
        let view = try XCTUnwrap(item.customView as? HostedItemView)
        XCTAssertEqual((item.menuRepresentation as? UIAction)?.title, "Offline")
        let readoutStops = stops(in: view)
        XCTAssertEqual(readoutStops.map(\.accessibilityLabel), ["Offline", "Retry"])
        let link = try XCTUnwrap(readoutStops.last as? UIAccessibilityElement)
        XCTAssertEqual(link.accessibilityTraits, .link)
        XCTAssertEqual((link as? InspectionOwned)?.inspectionViewId, 7)
    }

    /// A native control is made after the batch's ops: the readout it joins is named without it once it
    /// is. A readout that is itself a control speaks at that stop alone.
    func testAReadoutIsNamedOnceItsControlsAreMade() throws {
        func checkbox(_ id: Int, _ role: String, _ label: String) -> [String: Any] {
            ["op": "create", "id": id, "kind": "control", "props": ["type": "checkbox", "accessibilityRole": role, "accessibilityLabel": label]]
        }
        let p = route([status(4), text(5, "Online"), checkbox(7, "status", "Armed")], kids: [4, 7], more: [["op": "children", "id": 4, "ids": [5]]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let shape = try bar(p)
        XCTAssertEqual(shape.trailing.map(\.hosted), [true, true])
        let items = p.navigationHost.barItems(shape.trailing, route)
        let online = try XCTUnwrap(items.first?.customView as? HostedItemView)
        XCTAssertEqual(stops(in: online).first?.accessibilityLabel, "Online")
        p.apply(wireBatch([checkbox(6, "switch", "Alerts"), ["op": "children", "id": 4, "ids": [5, 6]], ["op": "props", "id": 5, "set": ["text": "Connected"]]]))
        XCTAssertNotNil(p.controls.controls[6])
        XCTAssertEqual(stops(in: online).first?.accessibilityLabel, "Connected")
        XCTAssertEqual(online.largeContentTitle, "Connected")
        XCTAssertEqual((items.first?.menuRepresentation as? UIAction)?.title, "Connected")
        let armed = try XCTUnwrap(items.last?.customView as? HostedItemView)
        XCTAssertNotNil(p.controls.controls[7])
        XCTAssertFalse(armed.accessibilityElements?.first is UIAccessibilityElement, "no stop of the readout's")
        XCTAssertNil(armed.largeContentTitle)
        XCTAssertNil(items.last?.menuRepresentation)
    }

    /// A Markdown atom's element is its paragraph's: the atom keeps its stop, and the words around it
    /// stay the readout's.
    func testAReadoutKeepsTheWordsAroundAMarkdownAtom() throws {
        let words: [String: Any] = ["op": "create", "id": 5, "kind": "text", "handlers": ["atompress"], "props": [
            "text": "Assigned to [Ada](act:ada)", "markup": "markdown",
            "atoms": #"[{"name":"act","link":"act:","role":"button"}]"#, "atomFaces": #"[{"source":"[Ada](act:ada)","label":"Ada"}]"#,
        ]]
        let p = route([status(4), words], kids: [4], more: [["op": "children", "id": 4, "ids": [5]]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let view = try XCTUnwrap(p.navigationHost.barItems(try bar(p).trailing, route).first?.customView as? HostedItemView)
        XCTAssertEqual(view.accessibilityElements?.count, 2, "the readout and the atom")
        XCTAssertEqual((view.accessibilityElements?.first as? UIAccessibilityElement)?.accessibilityLabel, "Assigned to Ada")
    }

    func testANamelessReadoutAddsNoVoiceOverStop() throws {
        let p = route([status(4), progress(5), text(6, "Hidden", style: ["visibility": "hidden"])],
                      kids: [4], more: [["op": "children", "id": 4, "ids": [5, 6]]])
        let navigation = p.navigationHost
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let view = try XCTUnwrap(navigation.barItems(try bar(p).trailing, route).first?.customView)
        XCTAssertTrue(stops(in: view).isEmpty)
    }

    func testAReadoutThatLosesItsNameLeavesNoVoiceOverStop() throws {
        let p = route([text(4, "Ready", ["accessibilityRole": "status"], style: ["width": 50, "height": 20])],
                      kids: [4], more: [["op": "frame", "id": 4, "x": 0, "y": 0, "w": 50, "h": 20]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let view = try XCTUnwrap(p.navigationHost.barItems(try bar(p).trailing, route).first?.customView)
        XCTAssertEqual(stops(in: view).map(\.accessibilityLabel), ["Ready"])
        p.apply(wireBatch([["op": "props", "id": 4, "set": ["text": ""]]]))
        XCTAssertEqual(view.accessibilityElements?.count, 0)
        XCTAssertTrue(stops(in: view).isEmpty)
    }

    /// A readout is one VoiceOver stop, static text named by its label over
    /// its item, and the label follows the readout.
    func testAHostedReadoutIsOneStopNamedByItsLabel() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else {
            throw missing("scene", "UIKit lays out the bar in the app window")
        }
        let session = try session(), p = session.presenter
        let nav = try XCTUnwrap(p.navigationHost.primaryNavigation)
        let home = try XCTUnwrap(nav.topViewController)
        let ready = try XCTUnwrap(item("sync-status", on: home).customView)
        let syncing = try XCTUnwrap(item("syncing", on: home).customView)
        waitFor("both readouts are laid out in the bar") {
            [ready, syncing].allSatisfy { $0.isDescendant(of: nav.navigationBar) && !$0.bounds.isEmpty }
        }
        nav.navigationBar.layoutIfNeeded()
        XCTAssertEqual(stops(in: ready).map(\.accessibilityLabel), ["Ready"])
        XCTAssertEqual(stops(in: ready).map(\.accessibilityTraits), [.staticText])
        let spinning = stops(in: syncing)
        XCTAssertEqual(spinning.map(\.accessibilityLabel), ["Syncing"], "its spinner is no stop of its own")
        let element = try XCTUnwrap(spinning.first)
        XCTAssertNil(element.accessibilityValue)
        XCTAssertEqual(element.accessibilityFrame, UIAccessibility.convertToScreenCoordinates(syncing.bounds, in: syncing))
        p.press(try node("retry", in: p).id)
        waitFor("the accessibility element's label follows the readout", cap: 5) { self.stops(in: ready).first?.accessibilityLabel == "Retrying" }
    }

    /// A readout that comes into the bar while it is on screen, as a refresh's
    /// does, is laid out at its whole width once UIKit has placed it: drawn
    /// wider than its item, it would run past the item's room toward the bar's
    /// edge and the safe area beyond it.
    func testAReadoutThatComesIntoTheBarTakesItsWholeWidth() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else {
            throw missing("scene", "UIKit lays out the bar in the app window")
        }
        let session = try session(), p = session.presenter
        let nav = try XCTUnwrap(p.navigationHost.primaryNavigation), home = try XCTUnwrap(nav.topViewController)
        let ready = try XCTUnwrap(item("sync-status", on: home).customView)
        waitFor("the bar is laid out") { ready.isDescendant(of: nav.navigationBar) && !ready.bounds.isEmpty }
        p.press(try node("show-updating", in: p).id)
        waitFor("the readout has its item") { self.shown("updating", on: home) != nil }
        let view = try XCTUnwrap(item("updating", on: home).customView as? HostedItemView), bar = nav.navigationBar
        // UIKit brings a new item in enlarged and then draws it at its own size, a hand-built item too. In a 402 pt
        // bar the 97.7 pt readout starts 117.2 pt wide at x 298.8 on iOS 26.5, past the bar's edge, and is its own
        // width 0.16 s later; on iOS 27.0 it starts 113.7 pt wide at x 280.3, inside the bar.
        waitFor("UIKit brings the readout in at its whole width") {
            view.isDescendant(of: bar) && view.size.width > 0 && abs(view.bounds.width - view.size.width) < 0.5
                && abs(view.convert(view.bounds, to: bar).width - view.size.width) < 0.5
        }
        let slot = try XCTUnwrap(view.superview)
        XCTAssertTrue(slot.bounds.insetBy(dx: -0.5, dy: -0.5).contains(view.convert(view.stand.frame, to: slot)), "drawn inside its item")
        let safe = bar.bounds.inset(by: UIEdgeInsets(top: 0, left: bar.safeAreaInsets.left, bottom: 0, right: bar.safeAreaInsets.right))
        XCTAssertTrue(safe.insetBy(dx: -0.5, dy: -0.5).contains(view.convert(view.stand.frame, to: bar)), "and inside the bar's safe area")
    }

    func testAHostedReadoutAnnouncesAnUpdateOnce() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else {
            throw missing("scene", "the readout announces from the bar in the app window")
        }
        let session = try session(), p = session.presenter
        let nav = try XCTUnwrap(p.navigationHost.primaryNavigation)
        let home = try XCTUnwrap(nav.topViewController)
        let view = try XCTUnwrap(item("sync-status", on: home).customView)
        waitFor("the readout is laid out in the bar") { view.isDescendant(of: nav.navigationBar) && view.window != nil && !view.bounds.isEmpty }
        waitForActivation(session)

        var announcements: [NSAttributedString] = []
        let post = Presenter.postAnnouncement
        Presenter.postAnnouncement = { announcements.append($0) }
        defer { Presenter.postAnnouncement = post }
        p.press(try node("retry", in: p).id)
        waitFor("the readout displays the updated words", cap: 5) { self.stops(in: view).first?.accessibilityLabel == "Retrying" }
        waitForMainQueue()
        XCTAssertEqual(announcements.map(\.string), ["Retrying"])
        XCTAssertEqual(announcements.first?.attribute(.accessibilitySpeechQueueAnnouncement, at: 0, effectiveRange: nil) as? Bool, true)
        p.syncAccessibility()
        XCTAssertEqual(announcements.count, 1)
    }

    /// A live region speaks a change of its content (LLP 1141.004 D3). A change of a readout's `aria-label`
    /// alone renames its stop and is not announced, as ARIA's live regions have it; a change of its words is.
    func testAReadoutsLabelChangeAloneIsNotAnnounced() throws {
        let p = route([status(4, ["accessibilityLabel": "Battery"]), text(5, "42%")], kids: [4], more: [["op": "children", "id": 4, "ids": [5]]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let view = try XCTUnwrap(p.navigationHost.barItems(try bar(p).trailing, route).first?.customView)
        window.addSubview(view)
        var announcements: [String] = []
        let post = Presenter.postAnnouncement
        Presenter.postAnnouncement = { announcements.append($0.string) }
        defer { Presenter.postAnnouncement = post }
        p.apply(wireBatch([["op": "props", "id": 4, "set": ["accessibilityLabel": "Battery low"]]]))
        XCTAssertEqual(stops(in: view).first?.accessibilityLabel, "Battery low", "the stop is renamed")
        XCTAssertEqual(announcements, [], "and nothing is announced")
        p.apply(wireBatch([["op": "props", "id": 5, "set": ["text": "41%"]]]))
        XCTAssertEqual(announcements, ["41%"])
    }

    /// While an animated pop shows the departing bar's item, the item holds the readout or a picture of it
    /// (LLP 1141.004 D3). The pop takes the element out of its item, as the transition begins when the
    /// router pops and during it when UIKit does, and the item keeps a picture of it for the rest.
    func testADepartingBarsItemHoldsItsReadoutThroughAnAnimatedPop() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit animates a pop in the app window") }
        let session = try session(), p = session.presenter
        let nav = try XCTUnwrap(p.navigationHost.primaryNavigation)
        // Exact pops with no animation in a scene that is not active.
        waitFor("the test scene is active") { scene.activationState == .foregroundActive }
        p.press(try node("history-link", in: p).id)
        waitFor("History is pushed") { nav.viewControllers.count == 2 && nav.transitionCoordinator == nil }
        for byRouter in [true, false] {
            p.press(try node("about-link", in: p).id)
            waitFor("About is pushed") { nav.viewControllers.count == 3 && nav.transitionCoordinator == nil }
            let about = try XCTUnwrap(nav.topViewController)
            func readout() -> HostedItemView? { shown("unsaid-scheme", on: about)?.customView as? HostedItemView }
            waitFor("About's readout is laid out in its bar") { readout().map { $0.isDescendant(of: nav.navigationBar) && !$0.stand.bounds.isEmpty } ?? false }
            let view = try XCTUnwrap(readout())
            if byRouter { XCTAssertTrue(session.navigate("/history")) } else { nav.popViewController(animated: true) }
            var inBar = 0, empty = 0
            waitFor("the pop ends") {
                guard nav.transitionCoordinator != nil else { return nav.viewControllers.count == 2 }
                guard view.isDescendant(of: nav.navigationBar) else { return false }
                inBar += 1
                let pictured = view.picture.map { $0.superview === view && !$0.isHidden && !$0.bounds.isEmpty } ?? false
                if view.node.superview !== view.stand, !pictured { empty += 1 }
                return false
            }
            XCTAssertGreaterThan(inBar, 0, "the pop is animated, its item in the bar (by the router: \(byRouter))")
            XCTAssertEqual(empty, 0, "the item held the readout or its picture (by the router: \(byRouter))")
            waitFor("the readout's block is given back") { p.navigationHost.barHosted.blocks[view.node.id] == nil }
        }
    }

    /// What a link item and a readout do (LLP 1141.004 D1, D3): a link is
    /// UIKit's item and follows its `href` under the agent's tap and under a
    /// tap on the item; a readout is hosted, its entry in UIKit's overflow
    /// menu its name, dimmed. On History a native button's own `color` is its
    /// item's tint, and a filled button of one compiled text is UIKit's item.
    /// On About a readout's unsaid colour is the label's in the bar's traits:
    /// in a light bar over a dark window, the words of a readout under a
    /// `color-scheme="dark"` box are dark, and a readout that writes its own
    /// scheme keeps it.
    func testALinkItemAndAReadoutDoWhatTheElementDoes() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else { throw missing("scene", "a link item follows through the app, which a hosted test has") }
        let session = try session(), p = session.presenter
        func node(_ testId: String) throws -> NodeView { try self.node(testId, in: p) }
        let nav = try XCTUnwrap(p.navigationHost.primaryNavigation)
        let home = try XCTUnwrap(nav.topViewController as? RouteController)
        let syncing = try item("syncing", on: home)
        XCTAssertTrue(syncing.customView is HostedItemView)
        let entry = try XCTUnwrap(syncing.menuRepresentation as? UIAction)
        XCTAssertEqual(entry.title, "Syncing")
        XCTAssertTrue(entry.attributes.contains(.disabled), "a readout does nothing")
        let link = try node("history-link")
        XCTAssertNil(try item("history-link", on: home).customView, "UIKit's own item")
        let reply = p.navigationHost.activateChrome(link)
        XCTAssertNil(reply?["error"], "\(reply ?? [:])")
        until("the agent's tap followed the link") { nav.viewControllers.count == 2 && nav.transitionCoordinator == nil }
        let history = try XCTUnwrap(nav.topViewController)
        let stop = try item("stop", on: history)
        XCTAssertNotNil(stop.image)
        let red = try XCTUnwrap(stop.tintColor, "the button's colour is its item's tint").resolvedColor(with: history.traitCollection)
        var (r, g, b, a) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
        red.getRed(&r, green: &g, blue: &b, alpha: &a)
        XCTAssertTrue(r > 0.8 && g < 0.4 && b < 0.4, "the button writes system red: \(red)")
        XCTAssertNil(try item("note-button", on: history).customView, "UIKit's own item")
        try XCTUnwrap(item("about-link", on: history).target as? BarPress).press()
        until("a tap on the item followed the link") { nav.viewControllers.count == 3 }
        let unsaid = try node("unsaid-text"), dark = try node("dark-text")
        // UIKit shows a readout before the kernel hears it is the bar's item; its rows come again once it has.
        until("About's readouts are in its bar, in the bar's rows") {
            unsaid.isDescendant(of: nav.navigationBar) && dark.isDescendant(of: nav.navigationBar) && unsaid.colorScheme == .unspecified
        }
        window.overrideUserInterfaceStyle = .dark
        nav.navigationBar.overrideUserInterfaceStyle = .light
        window.updateTraitsIfNeeded()
        XCTAssertEqual(unsaid.textChannels("text_color"), [0, 0, 0, 255], "the bar's light label colour, not the box's or the window's")
        XCTAssertEqual(dark.textChannels("text_color"), [255, 255, 255, 255], "a scheme written on the readout is kept")
    }

    /// LLP 1141.004 D3: at the accessibility text sizes a long press shows a readout in the Large Content
    /// Viewer by what VoiceOver says: its name, then its words where they differ.
    func testTheLargeContentViewerShowsWhatVoiceOverSays() throws {
        let p = route([status(4, ["accessibilityLabel": "Battery"]), text(5, "42%"), text(6, "Ready", ["accessibilityRole": "status"]),
                       status(7), progress(8)],
                      kids: [4, 6, 7], more: [["op": "children", "id": 4, "ids": [5]], ["op": "children", "id": 7, "ids": [8]]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let views = try p.navigationHost.barItems(try bar(p).trailing, route).map { try XCTUnwrap($0.customView as? HostedItemView) }
        XCTAssertEqual(views.map(\.node.id), [4, 6, 7])
        let (labelled, words, nameless) = (views[0], views[1], views[2])
        XCTAssertTrue(labelled.interactions.contains { $0 is UILargeContentViewerInteraction })
        XCTAssertTrue(labelled.showsLargeContentViewer)
        XCTAssertEqual(labelled.largeContentTitle, "Battery, 42%")
        p.apply(wireBatch([["op": "props", "id": 5, "set": ["text": "43%"]]]))
        XCTAssertEqual(labelled.largeContentTitle, "Battery, 43%", "it follows the readout")
        p.apply(wireBatch([["op": "props", "id": 5, "set": ["text": "Battery"]]]))
        XCTAssertEqual(labelled.largeContentTitle, "Battery", "words the same as the name are said once")
        XCTAssertEqual(words.largeContentTitle, "Ready", "an unlabelled readout by its words")
        XCTAssertFalse(nameless.showsLargeContentViewer, "a readout with no name shows nothing")
    }

    /// LLP 1141.004 D3: a readout's spinner is UIKit's own grey unless the readout says otherwise. An accent
    /// it only inherits from above the readout does not reach it; one written on the readout does; a colour
    /// written on the spinner wins; and UIKit's own returns when the written ones go.
    func testAReadoutsSpinnerTakesOnlyWhatTheReadoutSays() throws {
        let red = [255, 0, 0, 255], green = [0, 204, 0, 255], blue = [0, 0, 255, 255]
        let spinner: [String: Any] = ["op": "create", "id": 5, "kind": "control", "props": ["type": "progress"], "style": ["accent_color": red]]
        let p = route([status(4), spinner, text(6, "Updating")], kids: [4],
                      more: [["op": "children", "id": 4, "ids": [5, 6]], ["op": "frame", "id": 5, "x": 0.0, "y": 0.0, "w": 20.0, "h": 20.0]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let item = try XCTUnwrap(p.navigationHost.barItems(try bar(p).trailing, route).first?.customView as? HostedItemView)
        // In a window of its own tint, as a bar's item is
        window.addSubview(item)
        window.tintColor = .systemOrange
        p.apply(wireBatch([]))
        XCTAssertTrue(p.views[5]?.barReadout === p.views[4], "the spinner is in the hosted readout")
        let indicator = try XCTUnwrap(p.controls.spinners[5])
        func rgba() -> [CGFloat] {
            var (r, g, b, a) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
            indicator.color.resolvedColor(with: indicator.traitCollection).getRed(&r, green: &g, blue: &b, alpha: &a)
            return [r, g, b, a]
        }
        XCTAssertEqual(indicator.color, ControlHost.platformInk, "an accent from above the readout does not reach it")
        p.apply(wireBatch([["op": "style", "id": 4, "style": ["accent_color": green, "written": ["accent_color"]]],
                           ["op": "style", "id": 5, "style": ["accent_color": green]]]))
        XCTAssertEqual(rgba(), [0, 0.8, 0, 1], "an accent written on the readout reaches it")
        p.apply(wireBatch([["op": "style", "id": 5, "style": ["accent_color": green, "text_color": blue, "written": ["text_color"]]]]))
        XCTAssertEqual(rgba(), [0, 0, 1, 1], "a colour written on it wins")
        p.apply(wireBatch([["op": "style", "id": 4, "style": [:]], ["op": "style", "id": 5, "style": ["accent_color": red]]]))
        XCTAssertEqual(indicator.color, ControlHost.platformInk, "UIKit's own returns when the written ones go")
        // An accent written on a box between them reaches it
        p.apply(wireBatch([["op": "create", "id": 7, "kind": "view"], ["op": "children", "id": 4, "ids": [7, 6]], ["op": "children", "id": 7, "ids": [5]],
                           ["op": "frame", "id": 7, "x": 0.0, "y": 0.0, "w": 20.0, "h": 20.0],
                           ["op": "style", "id": 7, "style": ["accent_color": green, "written": ["accent_color"]]],
                           ["op": "style", "id": 5, "style": ["accent_color": green]]]))
        XCTAssertEqual(rgba(), [0, 0.8, 0, 1], "an accent written on a box between them")
        // One the spinner writes as the tint (`AccentColor`) is its bar's tint, not the readout's green
        let tint: [String: Any] = ["sys": "@tint", "c": [[0, 136, 255, 255], [0, 145, 255, 255]]]
        p.apply(wireBatch([["op": "style", "id": 4, "style": ["accent_color": green, "written": ["accent_color"]]],
                           ["op": "style", "id": 7, "style": ["accent_color": green]],
                           ["op": "style", "id": 5, "style": ["accent_color": tint, "written": ["accent_color"]]]]))
        // The item is in no bar here: the tint it has is its window's
        let barTint = try XCTUnwrap(item.tintColor)
        XCTAssertNotEqual(barTint, ControlHost.platformInk)
        XCTAssertEqual(indicator.color.resolvedColor(with: indicator.traitCollection), barTint.resolvedColor(with: indicator.traitCollection), "its bar's tint")
        XCTAssertNotEqual(rgba(), [0, 0.8, 0, 1], "not the readout's")
        // `Highlight` is a fifth of it
        let highlight: [String: Any] = ["sys": "@tint/0.2", "c": [[0, 136, 255, 51], [0, 145, 255, 51]]]
        p.apply(wireBatch([["op": "style", "id": 5, "style": ["accent_color": highlight, "written": ["accent_color"]]]]))
        XCTAssertEqual(indicator.color.resolvedColor(with: indicator.traitCollection),
                       barTint.withAlphaComponent(0.2).resolvedColor(with: indicator.traitCollection), "`Highlight`'s share of that tint")
        // `auto` is UIKit's own colour
        p.apply(wireBatch([["op": "style", "id": 5, "style": ["accent_color": "auto", "written": ["accent_color"]]]]))
        XCTAssertEqual(indicator.color, ControlHost.platformInk, "`auto` leaves UIKit's")
    }

    /// LLP 1141.004 D3: `AccentColor` on a readout's spinner, as its `accent-color` or its `color`, is the tint
    /// its item has in the bar, whatever accent the page gave the spinner: from when the item enters a window,
    /// through a change of that tint, and UIKit's grey while an alert dims the bar. A readout made behind the
    /// alert takes the tint the bar has under the grey, and an accent the readout writes greys as well. A
    /// readout the bar gives back is the page's again.
    func testAReadoutsSpinnerFollowsItsBarsTint() throws {
        let tint: [String: Any] = ["sys": "@tint", "c": [[0, 136, 255, 255], [0, 145, 255, 255]]]
        let rows: [(UInt32, String)] = [(5, "accent_color"), (6, "text_color")]
        func spinner(_ id: UInt32, _ style: [String: Any]) -> [[String: Any]] {
            [["op": "create", "id": id, "kind": "control", "props": ["type": "progress"], "style": style],
             ["op": "frame", "id": id, "x": 0.0, "y": 0.0, "w": 20.0, "h": 20.0]]
        }
        let spinners = rows.flatMap { id, row in
            // The `color` case keeps the page's red accent, a row the spinner only inherits
            var style: [String: Any] = ["accent_color": [255, 0, 0, 255], "written": [row]]
            style[row] = tint
            return spinner(id, style)
        }
        let p = route([status(4)] + spinners, kids: [4], more: [["op": "children", "id": 4, "ids": [5, 6]]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        func item(_ id: UInt32) throws -> HostedItemView {
            let shape = try XCTUnwrap(bar(p).trailing.first { $0.id == id })
            return try XCTUnwrap(p.navigationHost.barItems([shape], route).first?.customView as? HostedItemView)
        }
        let first = try item(4)
        p.apply(wireBatch([]))
        let indicators = try rows.map { id, row in (try XCTUnwrap(p.controls.spinners[id]), row) }
        for (indicator, row) in indicators { XCTAssertNil(indicator.window, row) }

        func check(_ indicator: UIActivityIndicatorView, _ expected: UIColor, _ message: String, line: UInt = #line) {
            func channels(_ color: UIColor) -> [CGFloat] {
                var (r, g, b, a) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
                color.resolvedColor(with: indicator.traitCollection).getRed(&r, green: &g, blue: &b, alpha: &a)
                return [r, g, b, a].map { ($0 * 255).rounded() }
            }
            XCTAssertEqual(channels(indicator.color), channels(expected), message, line: line)
        }
        func checkBoth(_ expected: UIColor, _ moment: String, line: UInt = #line) {
            for (indicator, row) in indicators { check(indicator, expected, "\(row): \(moment)", line: line) }
        }

        window.tintColor = .systemOrange
        // Stands for the bar, which a route's accent tints and UIKit dims behind an alert
        let screen = UIView(frame: window.bounds)
        window.addSubview(screen)
        screen.addSubview(first)
        checkBoth(.systemOrange, "the tint of the window its item entered")
        screen.tintColor = .systemPurple
        checkBoth(.systemPurple, "the bar's own tint, not its window's")
        screen.tintAdjustmentMode = .dimmed
        let grey = UIColor.systemPurple.dimmedTint(share: 1)
        checkBoth(grey, "UIKit's grey behind an alert")

        let green = [0, 204, 0, 255]
        p.apply(wireBatch([status(7, style: ["accent_color": green, "written": ["accent_color"]]),
                           ["op": "children", "id": 2, "ids": [3, 4, 7]]]))
        let second = try item(7)
        screen.addSubview(second)
        p.apply(wireBatch(spinner(8, ["accent_color": tint, "written": ["accent_color"]]) + spinner(9, ["accent_color": green])
                          + [["op": "children", "id": 7, "ids": [8, 9]]]))
        let late = try XCTUnwrap(p.controls.spinners[8])
        let authored = try XCTUnwrap(p.controls.spinners[9])
        let greenTint = UIColor(red: 0, green: 0.8, blue: 0, alpha: 1)
        XCTAssertEqual(late.tintAdjustmentMode, .dimmed, "made behind the alert")
        check(late, grey, "UIKit's grey from its first sync")
        check(authored, greenTint.dimmedTint(share: 1), "the readout's written accent greys too")
        late.tintAdjustmentMode = .normal
        check(late, .systemPurple, "its own tint is the bar's as it is under the grey")
        late.tintAdjustmentMode = .automatic

        screen.tintAdjustmentMode = .automatic
        checkBoth(.systemPurple, "the tint again")
        check(late, .systemPurple, "the bar's tint once the alert goes")
        check(authored, greenTint, "the readout's written accent once the alert goes")

        p.navigationHost.barHosted.show([], in: route)
        check(indicators[1].0, UIColor(red: 1, green: 0, blue: 0, alpha: 1), "back in the page, the page's accent")
    }

    /// A button `visibility` hides, with all it holds, is no item: UIKit's bar keeps no room for an item
    /// it does not show, where the page keeps the button's box. A hidden button is an item while
    /// something in it computes `visible`, and again once it is shown.
    func testAButtonVisibilityHidesWholeIsNoItemAndKeepsNoRoom() throws {
        let hidden: [String: Any] = ["visibility": "hidden"]
        let symbol = ["imageSource": "symbol:sf/bell.slash", "symbolName": "bell.slash"]
        let p = route([["op": "create", "id": 4, "kind": "button", "props": ["href": "/help", "accessibilityLabel": "Help"], "style": hidden],
                       ["op": "create", "id": 5, "kind": "image", "props": symbol, "style": hidden],
                       ["op": "create", "id": 6, "kind": "button", "handlers": ["press"], "style": hidden], text(7, "Sync", style: hidden),
                       ["op": "create", "id": 8, "kind": "button", "handlers": ["press"], "style": hidden], text(9, "Shown"),
                       ["op": "create", "id": 10, "kind": "button", "handlers": ["press"], "style": hidden],
                       ["op": "create", "id": 11, "kind": "image", "props": ["imageSource": "https://example.com/photo.png"]]],
                      kids: [4, 6, 8, 10],
                      more: [["op": "children", "id": 4, "ids": [5]], ["op": "children", "id": 6, "ids": [7]], ["op": "children", "id": 8, "ids": [9]],
                             ["op": "children", "id": 10, "ids": [11]]])
        XCTAssertEqual(try bar(p).trailing.map(\.id), [8, 10], "only the buttons holding what computes `visible`, a picture too")
        XCTAssertEqual(try bar(p).trailing.first?.title, "Shown")
        XCTAssertEqual(try bar(p).unseen.map(\.id), [4, 6])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        XCTAssertEqual(p.navigationHost.barItems(try bar(p).trailing, route).count, 2, "no item, so no room")
        p.apply(wireBatch([["op": "style", "id": 4, "style": [:]], ["op": "style", "id": 5, "style": [:]]]))
        XCTAssertEqual(try bar(p).trailing.map(\.id), [4, 8, 10], "shown, the link is an item")
        XCTAssertEqual(try bar(p).trailing.first?.symbol, "bell.slash")
    }

    /// A readout is in the overflow menu by its name (D3), the one VoiceOver has for it in the bar. Where
    /// VoiceOver finds no readout there (`aria-hidden` on it or on a box around it, or words `visibility`
    /// hides) it has no entry: UIKit's menu has no row VoiceOver passes over. A hidden readout whose words
    /// compute `visible` has both. The entry follows the name.
    func testAReadoutVoiceOverPassesOverHasNoOverflowEntry() throws {
        let quiet = ["accessibilityElementsHidden": "true"]
        let p = route([status(4, quiet), text(5, "Idle"), ["op": "create", "id": 6, "kind": "view", "props": quiet], status(7), text(8, "Saved"),
                       status(9), text(10, "Live"), status(11), progress(12), text(13, "Hidden", style: ["visibility": "hidden"]),
                       status(14, style: ["visibility": "hidden"]), text(15, "Seen")],
                      kids: [4, 6, 9, 11, 14],
                      more: [["op": "children", "id": 4, "ids": [5]], ["op": "children", "id": 6, "ids": [7]], ["op": "children", "id": 7, "ids": [8]],
                             ["op": "children", "id": 9, "ids": [10]], ["op": "children", "id": 11, "ids": [12, 13]], ["op": "children", "id": 14, "ids": [15]]])
        let route = RouteController(try XCTUnwrap(p.views[1]))
        let made = p.navigationHost.barItems(try bar(p).trailing, route).filter { $0.customView is HostedItemView }
        func entries() -> [String?] { made.map { ($0.menuRepresentation as? UIAction)?.title } }
        func counts() throws -> [Int] { try made.map { stops(in: try XCTUnwrap($0.customView)).count } }
        XCTAssertEqual(entries(), [nil, nil, "Live", nil, "Seen"], "no name, so no entry")
        XCTAssertEqual(try counts(), [0, 0, 1, 0, 1])
        p.apply(wireBatch([["op": "props", "id": 4, "clear": ["accessibilityElementsHidden"]], ["op": "props", "id": 6, "clear": ["accessibilityElementsHidden"]]]))
        XCTAssertEqual(entries(), ["Idle", "Saved", "Live", nil, "Seen"], "the entries return with the names")
        XCTAssertEqual(try counts(), [1, 1, 1, 0, 1])
        p.apply(wireBatch([["op": "props", "id": 9, "set": quiet]]))
        XCTAssertEqual(entries(), ["Idle", "Saved", nil, nil, "Seen"], "and go with them")
        XCTAssertEqual(try counts(), [1, 1, 0, 0, 1])
    }

    /// A link item takes its press, under a tap on the item and under the agent's: the header above it that
    /// hears `press` hears none (docs/contract-grammar.md, "`press` is DOM's `click` stopped at its handler").
    /// A link item to a fragment is followed to the visit shown at that fragment (LLP 1153 D5).
    func testALinkItemTakesItsPressAndAFragmentIsTheVisitShown() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else { throw missing("scene", "a link item follows through the app, which a hosted test has") }
        let session = try session(), p = session.presenter
        let nav = try XCTUnwrap(p.navigationHost.primaryNavigation)
        let reply = p.navigationHost.activateChrome(try node("history-link", in: p))
        XCTAssertNil(reply?["error"], "\(reply ?? [:])")
        until("the agent's tap followed the link") { nav.viewControllers.count == 2 && nav.transitionCoordinator == nil }
        try XCTUnwrap(item("about-link", on: try XCTUnwrap(nav.topViewController)).target as? BarPress).press()
        until("a tap on the item followed the link") { nav.viewControllers.count == 3 && nav.transitionCoordinator == nil }
        let about = try XCTUnwrap(nav.topViewController)
        until("the fragment's link is an item") { self.shown("details-link", on: about) != nil }
        try XCTUnwrap(item("details-link", on: about).target as? BarPress).press()
        XCTAssertEqual(session.location, "/history/about#details")
        waitForMainQueue()
        XCTAssertEqual(nav.viewControllers.count, 3, "the fragment is the route that shows")
        XCTAssertEqual(try node("header-presses", in: p).drawnContent, "0", "each link took its press")
    }

    /// On a pushed route laid out by the kernel, where a hidden link's symbol computes hidden with it: the
    /// link has no item, and the agent's tap on it is refused and follows nothing, also where the tap's own
    /// pointer handlers hide it. An item's press after its link is hidden follows nothing either. A native
    /// button `visibility` hides has no item. Shown, the link is an item the tap follows.
    func testALinkVisibilityHidesTakesNoTapUntilItIsShown() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else { throw missing("scene", "a link item follows through the app, which a hosted test has") }
        let session = try session(), p = session.presenter
        let nav = try XCTUnwrap(p.navigationHost.primaryNavigation)
        for (link, depth) in [("history-link", 2), ("about-link", 3)] {
            p.press(try node(link, in: p).id)
            until("\(link) is followed") { nav.viewControllers.count == depth && nav.transitionCoordinator == nil }
        }
        let history = nav.viewControllers[1], about = try XCTUnwrap(nav.topViewController as? RouteController)
        XCTAssertNotNil(shown("stop", on: history), "History's shown items")
        XCTAssertNil(shown("hidden-button", on: history), "none for a native button")
        let link = try node("hidden-link", in: p), show = try node("show-link", in: p), hide = try node("hide-link", in: p)
        XCTAssertNil(shown("hidden-link", on: about), "no item")
        let refused = p.navigationHost.activateChrome(link)
        XCTAssertNotNil(refused?["error"], "\(refused ?? [:])")
        p.press(show.id)
        until("the shown link is an item") { self.shown("hidden-link", on: about) != nil }
        let press = try XCTUnwrap(item("hidden-link", on: about).target as? BarPress)
        let raced = p.navigationHost.activateChrome(link, before: { _ in
            p.press(hide.id)
            self.until("the tap's pointer handlers hid the link") { link.cssVisibilityHidden }
            return true
        })
        XCTAssertNotNil(raced?["error"], "\(raced ?? [:])")
        press.press()
        waitForMainQueue()
        XCTAssertEqual(nav.viewControllers.count, 3, "no tap or press followed the hidden link")
        p.press(show.id)
        until("the link is an item again") { self.shown("hidden-link", on: about) != nil }
        let reply = p.navigationHost.activateChrome(link)
        XCTAssertNil(reply?["error"], "\(reply ?? [:])")
        until("the agent's tap followed the shown link") { nav.viewControllers.count == 1 }
    }
}
#endif
