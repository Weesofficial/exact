#if os(macOS)
import AppKit
import XCTest
@testable import ExactKit
@testable import ExactCollections

/// LLP 1050.000 stage 1 on AppKit: a collection's scroll callback builds only
/// what shows when a gap shows, defers the rest to the pump, and responsive
/// scrolling may carry only the rows it has built (D5).
final class CollectionFillMacTests: XCTestCase {
    private func batch(_ ops: [[String: Any]]) -> Batch {
        batchFixture(ops: ops, timers: false, motion: false, clock: nil, error: nil)
    }
    /// Rows of 72 points from y = 20, one per view id 2, 3, 4…, in a 200-point port.
    private func rows(_ count: Int, revision: Int) -> [[String: Any]] {
        var ops: [[String: Any]] = [["op": "collections", "items": [[
            "view": 1, "revision": revision, "scrollSequence": 0, "count": 100, "totalExtent": 7200, "pending": false,
            "rows": (0..<count).map { ["view": 2 + $0, "root": 2 + $0, "epoch": 1, "index": $0] },
            "correction": NSNull()]]]]
        for i in 0..<count {
            ops.append(["op": "create", "id": 2 + i, "kind": "view"])
            ops.append(["op": "frame", "id": 2 + i, "x": 10.0, "y": 20.0 + 72.0 * Double(i), "w": 280.0, "h": 72.0])
        }
        ops.append(["op": "children", "id": 1, "ids": (0..<count).map { 2 + $0 }])
        return ops
    }
    private func fixture(rows count: Int) -> (Presenter, NodeView, FlippedView) {
        _ = NSApplication.shared
        let p = Presenter()
        p.viewport.frame = NSRect(x: 0, y: 0, width: 900, height: 700)
        p.apply(batch([
            ["op": "create", "id": 1, "kind": "list"],
            ["op": "style", "id": 1, "style": ["overflow_y": "scroll", "overscroll_behavior_y": "contain", "padding_top": 20.0]]
        ] + rows(count, revision: 1) + [
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 300.0, "h": 200.0],
            ["op": "content", "id": 1, "w": 300.0, "h": 7220.0]
        ]))
        let list = p.views[1]!
        return (p, list, list.scroll!.documentView as! FlippedView)
    }
    private func limit(_ wire: Data) -> UInt32 {
        wire.subdata(in: 88..<92).withUnsafeBytes { $0.loadUnaligned(as: UInt32.self) }
    }

    func testResponsiveScrollingIsPreparedOnlyAsFarAsTheBuiltRows() {
        let (p, _, document) = fixture(rows: 4)
        defer { p.listHost.reset() }
        // Padding above the first item counts; the fourth row ends at 308.
        XCTAssertEqual(p.listHost.preparedCover(1), NSRect(x: 0, y: 0, width: document.bounds.width, height: 308))
        document.prepareContent(in: NSRect(x: 0, y: 0, width: 300, height: 1000))
        XCTAssertEqual(document.preparedContentRect.maxY, 308, "AppKit pauses where the built rows end")
        // A batch that builds more widens what AppKit asked for, up to them.
        p.apply(batch(rows(6, revision: 2)))
        XCTAssertEqual(document.preparedContentRect.maxY, 452)
        // A plain scroll document keeps AppKit's own answer.
        let plain = FlippedView(frame: NSRect(x: 0, y: 0, width: 100, height: 1000))
        plain.prepareContent(in: NSRect(x: 0, y: 0, width: 100, height: 600))
        XCTAssertEqual(plain.preparedContentRect.maxY, 600)
    }

    func testCoveredScrollDefersToThePumpAndAGapIsRescuedWithSlack() throws {
        let (p, list, _) = fixture(rows: 4)
        defer { p.listHost.reset() }
        var wires: [Data] = []
        p.listHost.onFeedback = { wires.append($0) }
        let clip = try XCTUnwrap(list.scroll?.contentView)
        // 60…260 is inside 0…308: nothing is built in the callback.
        clip.scroll(to: NSPoint(x: 0, y: 60))
        XCTAssertTrue(wires.isEmpty)
        XCTAssertTrue(p.listHost.covers(1))
        XCTAssertEqual(p.listHost.fillPending, [1])
        // A slice builds its limit.
        p.listHost.fillSlice(1, limit: 5)
        XCTAssertEqual(wires.count, 1)
        XCTAssertEqual(limit(wires[0]), 5)
        // 200…400 shows a spacer: the rows it shows now, and two more.
        clip.scroll(to: NSPoint(x: 0, y: 200))
        XCTAssertFalse(p.listHost.covers(1))
        XCTAssertEqual(wires.count, 2)
        XCTAssertEqual(limit(wires[1]), 2)
    }

    /// Two reports spend the turn's passes; a gap that shows in the same
    /// turn is still rescued, not left blank until the next slice.
    func testARescueAfterTwoReportsInOneTurnStillBuilds() throws {
        let (p, list, _) = fixture(rows: 4)
        defer { p.listHost.reset() }
        var wires: [Data] = []
        p.listHost.onFeedback = { wires.append($0) }
        let clip = try XCTUnwrap(list.scroll?.contentView)
        p.listHost.fillSlice(1, limit: 1)
        clip.scroll(to: NSPoint(x: 0, y: 60))
        p.listHost.changed(1)
        p.listHost.flushIfNeeded()
        XCTAssertEqual(wires.count, 2, "the turn's two passes are spent")
        clip.scroll(to: NSPoint(x: 0, y: 200))
        XCTAssertEqual(wires.count, 3, "the gap is rescued in the same turn")
        XCTAssertEqual(limit(wires[2]), 2)
        XCTAssertEqual(p.listHost.budget.refusedSpent, 0)
    }

    private func flags(_ wire: Data) -> UInt32 {
        wire.subdata(in: 92..<96).withUnsafeBytes { $0.loadUnaligned(as: UInt32.self) }
    }

    /// @ref LLP 1072 §3, §5 — a slice goes off main build-only; while it is in
    /// flight every report waits and the next slice stays owed; landed, it
    /// owes one retire-only report from main, at the slice's limit.
    func testAnOffMainSliceBuildsOnlyAndLandsIntoARetireOnlyReport() throws {
        let (p, list, _) = fixture(rows: 4)
        defer { p.listHost.reset() }
        var wires: [Data] = [], fills: [Data] = []
        var inFlight = false
        p.listHost.onFeedback = { wires.append($0) }
        p.listHost.onFill = { _, bytes in fills.append(bytes); inFlight = true }
        p.listHost.filling = { inFlight }
        let clip = try XCTUnwrap(list.scroll?.contentView)
        // A first report records the facts a slice must keep.
        p.listHost.fillSlice(1, limit: 1)
        XCTAssertEqual(wires.count, 1, "no facts yet: the first report is immediate")
        clip.scroll(to: NSPoint(x: 0, y: 60))
        p.listHost.fillSlice(1, limit: 5)
        XCTAssertEqual(fills.count, 1)
        XCTAssertEqual(flags(fills[0]) & 6, 2, "build only")
        XCTAssertEqual(limit(fills[0]), 5)
        // In flight: a slice stays owed and a report waits.
        clip.scroll(to: NSPoint(x: 0, y: 70))
        XCTAssertEqual(p.listHost.fillSlice(1, limit: 5), 0)
        XCTAssertTrue(p.listHost.fillPending.contains(1))
        p.listHost.flushIfNeeded()
        XCTAssertEqual(wires.count, 1)
        XCTAssertEqual(fills.count, 1)
        // Landed: one retire-only report from main at the slice's limit, in
        // the pump's next frame, instead of that frame's slice.
        inFlight = false
        p.listHost.landed(1, at: 0)
        XCTAssertEqual(wires.count, 1)
        XCTAssertTrue(p.listHost.fillPending.contains(1))
        XCTAssertEqual(p.listHost.fillSlice(1, limit: 5), 0)
        XCTAssertEqual(wires.count, 2)
        XCTAssertEqual(flags(wires[1]) & 6, 4, "retire only")
        XCTAssertEqual(limit(wires[1]), 5)
    }

    /// A report held behind a slice in flight waits for its landing, not
    /// in a continuation that queues itself every main-queue turn.
    func testAReportHeldByASliceInFlightWaitsForItsLandingWithoutSpinning() throws {
        let (p, list, _) = fixture(rows: 4)
        defer { p.listHost.reset() }
        var wires: [Data] = []
        var inFlight = false
        p.listHost.onFeedback = { wires.append($0) }
        p.listHost.onFill = { _, _ in inFlight = true }
        p.listHost.filling = { inFlight }
        let clip = try XCTUnwrap(list.scroll?.contentView)
        p.listHost.fillSlice(1, limit: 1)
        clip.scroll(to: NSPoint(x: 0, y: 60))
        p.listHost.fillSlice(1, limit: 5)
        XCTAssertTrue(inFlight)
        let before = p.listHost.continuations
        clip.scroll(to: NSPoint(x: 0, y: 70))
        p.listHost.flushIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        XCTAssertLessThanOrEqual(p.listHost.continuations - before, 1, "no continuation queues itself while the slice is in flight")
        XCTAssertEqual(wires.count, 1, "the report waits")
        // Landed: the held report runs in the next main-queue turn.
        inFlight = false
        p.listHost.landed(1, at: 0)
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        XCTAssertEqual(wires.count, 2, "the held report ran after the landing")
    }

    func testASliceThatChangesThePortIsImmediate() throws {
        let (p, list, _) = fixture(rows: 4)
        defer { p.listHost.reset() }
        var wires: [Data] = [], fills: [Data] = []
        p.listHost.onFeedback = { wires.append($0) }
        p.listHost.onFill = { _, bytes in fills.append(bytes) }
        p.listHost.filling = { false }
        p.listHost.fillSlice(1, limit: 1)
        p.apply(batch([["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 300.0, "h": 240.0]]))
        list.scroll?.contentView.scroll(to: NSPoint(x: 0, y: 30))
        p.listHost.fillSlice(1, limit: 5)
        XCTAssertTrue(fills.isEmpty, "a new port may retire: it is reported on main")
        XCTAssertEqual(flags(wires.last!) & 6, 0)
    }

    func testAGapLandsTheSliceInFlightBeforeItsRescue() throws {
        let (p, list, _) = fixture(rows: 4)
        defer { p.listHost.reset() }
        var events: [String] = []
        var inFlight = false
        p.listHost.onFeedback = { _ in events.append("report") }
        p.listHost.onFill = { _, _ in events.append("fill"); inFlight = true }
        p.listHost.filling = { inFlight }
        p.listHost.drain = { events.append("drain"); inFlight = false }
        let clip = try XCTUnwrap(list.scroll?.contentView)
        p.listHost.fillSlice(1, limit: 1)
        clip.scroll(to: NSPoint(x: 0, y: 60))
        p.listHost.fillSlice(1, limit: 5)
        clip.scroll(to: NSPoint(x: 0, y: 200))
        XCTAssertEqual(events, ["report", "fill", "drain", "report"])
    }

    func testTravelLeadsTheSliceByTheRowsItWillUncover() {
        let (p, _, _) = fixture(rows: 4)
        defer { p.listHost.reset() }
        // At the 60-point offset the port reaches 260 of the cover's 308;
        // 200 points more travel needs ceil(152 / 72) = 3 rows.
        p.views[1]!.scroll!.contentView.scroll(to: NSPoint(x: 0, y: 60))
        XCTAssertEqual(p.listHost.rowsToCover(1, ahead: 200), 3)
        XCTAssertEqual(p.listHost.rowsToCover(1, ahead: -200), 0, "the first item is built")
        XCTAssertEqual(p.listHost.rowsToCover(1, ahead: 0), 0)
    }

    private func measuredWindow() -> (Presenter, NodeView, NSScrollView) {
        let (p, list, _) = fixture(rows: 4)
        p.listHost.onFeedback = { _ in }
        p.listHost.settle()
        let measuredRows: [[String: Any]] = (0..<4).map {
            ["view": 2 + $0, "root": 2 + $0, "epoch": 1, "index": $0, "size": 72, "measured": true]
        }
        p.apply(batch([[
            "op": "collections", "items": [[
                "view": 1, "revision": 2, "scrollSequence": 0, "count": 100, "totalExtent": 7200, "pending": false,
                "rows": measuredRows, "correction": NSNull(),
                "window": ["built": [0, 288], "retire": [72, 216], "reveal": [0, 7200], "edges": [72, 7128],
                           "margin": [0, 0], "mask": 0, "leadSeconds": 0.25, "maxLead": 400]
            ]]
        ]]))
        p.listHost.settle()
        return (p, list, list.scroll!)
    }

    func testQuietTravelStaysSilentInsideBuiltWindowAndRestedRestoresWindow() throws {
        let (p, _, scroll) = measuredWindow()
        defer { p.listHost.reset() }
        let drag = try XCTUnwrap(KnobDrag.of(scroll))
        // Live scroll flips readerScrolling to true once; subsequent moves inside built stay quiet.
        drag.began()
        p.listHost.flushIfNeeded()
        var reports = 0
        p.listHost.onFeedback = { _ in reports += 1 }
        let flushes = p.listHost.flushes
        let clip = scroll.contentView
        for offset in 1...60 {
            clip.scroll(to: NSPoint(x: 0, y: CGFloat(20 + offset)))
        }
        XCTAssertEqual(reports, 0, "scroll ticks inside window.built send no reports")
        XCTAssertEqual(p.listHost.flushes, flushes, "inside window.built no flush runs")
        XCTAssertTrue(p.listHost.fillPending.isEmpty)
        XCTAssertEqual(p.listHost.entries[1]?.travelled, true)
        drag.ended()
        XCTAssertEqual(p.listHost.entries[1]?.travelled, false)
        XCTAssertTrue(p.listHost.resting.contains(1))
        XCTAssertTrue(p.listHost.fillPending.contains(1))
        // Executing the rest slice delivers the resting report and clears pending rest state.
        p.listHost.fillSlice(1, limit: 4)
        XCTAssertEqual(reports, 1, "rest slice reports the settled window once")
        XCTAssertFalse(p.listHost.resting.contains(1))
        XCTAssertTrue(p.listHost.fillPending.isEmpty)
    }

    func testKnobDragRestorationPrecedesRestedWithoutRetainCycle() throws {
        weak var weakDrag: KnobDrag?
        try autoreleasepool {
            let (p, _, scroll) = measuredWindow()
            defer { p.listHost.reset() }
            let drag = try XCTUnwrap(KnobDrag.of(scroll))
            weakDrag = drag
            var event: NSEvent.EventType? = .leftMouseDown
            drag.currentEventType = { event }
            drag.began()
            p.listHost.flushIfNeeded()
            let clip = scroll.contentView
            clip.scroll(to: NSPoint(x: 0, y: 60))
            XCTAssertTrue(drag.admits(clip))
            // Simulate AppKit's mouse-up jump to a different offset before didEndLiveScroll.
            event = .leftMouseUp
            clip.scroll(to: NSPoint(x: 0, y: 90))
            drag.ended()
            XCTAssertEqual(clip.bounds.minY, 60, accuracy: 0.5, "mouse-up restores the reader's last offset")
            XCTAssertEqual(p.listHost.entries[1]?.quietDue, false, "restoration inside ended() must not start a 300ms quiet timer")
            XCTAssertEqual(p.listHost.entries[1]?.travelled, false)
            XCTAssertTrue(p.listHost.resting.contains(1))
            p.reset()
        }
        XCTAssertNil(weakDrag, "KnobDrag.liveChanged must not strongly retain KnobDrag")
    }

    func testAuthoredScrollJumpInsideBuiltWindowIsNotDroppedByQuietFlush() throws {
        let (p, _, scroll) = measuredWindow()
        defer { p.listHost.reset() }
        // Keep readerScrolling steady (true) so Reading does not change and only `owed`
        // prevents quiet flushing from discarding the authored scrollTop jump.
        let drag = try XCTUnwrap(KnobDrag.of(scroll))
        drag.began()
        p.listHost.flushIfNeeded()
        var reported: [Double] = []
        p.listHost.onFeedback = { bytes in
            reported.append(bytes.withUnsafeBytes { $0.loadUnaligned(fromByteOffset: 24, as: Double.self) })
        }
        p.listHost.userIntent(1)
        p.listHost.correcting = true
        scroll.contentView.scroll(to: NSPoint(x: 0, y: 60))
        p.listHost.correcting = false
        p.listHost.flushIfNeeded()
        XCTAssertEqual(reported, [60], "authored scroll jump must reach the runner even inside window.built")
    }

    func testLandingWhileTravellingDefersRetirementAndRequestsLeadBuildOnly() throws {
        let (p, _, scroll) = measuredWindow()
        defer { p.listHost.reset() }
        let drag = try XCTUnwrap(KnobDrag.of(scroll))
        drag.began()
        p.listHost.flushIfNeeded()
        var reports = 0, builds = 0, inFlight = false
        p.listHost.onFeedback = { _ in reports += 1 }
        p.listHost.onFill = { _, _ in builds += 1; inFlight = true }
        p.listHost.filling = { inFlight }
        scroll.contentView.scroll(to: NSPoint(x: 0, y: 60))
        p.listHost.fillSlice(1, limit: 3)
        XCTAssertEqual(builds, 1)
        scroll.contentView.scroll(to: NSPoint(x: 0, y: 80))
        p.listHost.motion = { _ in 3000 }
        inFlight = false
        p.listHost.landed(1, at: ProcessInfo.processInfo.systemUptime)
        XCTAssertTrue(p.listHost.fillPending.contains(1), "missing lead schedules another fill slice")
        p.listHost.fillSlice(1, limit: 3)
        XCTAssertEqual(reports, 0, "missing lead alone owes no retire-only report while travelling")
        XCTAssertEqual(builds, 2)
    }

    func testRowResizeInvalidatesQuietTravelUntilAcknowledged() throws {
        let (p, _, scroll) = measuredWindow()
        defer { p.listHost.reset() }
        let drag = try XCTUnwrap(KnobDrag.of(scroll))
        drag.began()
        p.listHost.flushIfNeeded()
        var reports = 0
        p.listHost.onFeedback = { _ in reports += 1 }
        scroll.contentView.scroll(to: NSPoint(x: 0, y: 40))
        XCTAssertEqual(reports, 0)
        // A batch touching only an unrelated view leaves rowsChanged false so flush stays quiet.
        p.apply(batch([["op": "frame", "id": 999, "x": 0.0, "y": 0.0, "w": 10.0, "h": 10.0]]))
        XCTAssertEqual(p.listHost.entries[1]?.rowsChanged, false)
        p.listHost.flushIfNeeded()
        XCTAssertEqual(reports, 0, "unrelated frame op keeps quiet travel intact")
        // A batch changing a mounted row's height invalidates rowsChanged so flush reports immediately.
        p.apply(batch([["op": "frame", "id": 2, "x": 10.0, "y": 20.0, "w": 280.0, "h": 96.0]]))
        XCTAssertEqual(p.listHost.entries[1]?.rowsChanged, true)
        p.listHost.flushIfNeeded()
        XCTAssertEqual(reports, 1, "resized row breaks quiet travel and reports on flush")
    }

    func testLeadTimeIncludesMeasuredFillLatencyAndDetachedWindowGuard() throws {
        let (p, list, scroll) = measuredWindow()
        defer { p.listHost.reset() }
        let baseline = p.leadTime(1)
        XCTAssertEqual(baseline, p.refreshInterval * 2, accuracy: 1e-9)
        var inFlight = false
        p.listHost.onFill = { _, _ in inFlight = true }
        p.listHost.filling = { inFlight }
        scroll.contentView.scroll(to: NSPoint(x: 0, y: 80))
        let sent = ProcessInfo.processInfo.systemUptime
        p.listHost.fillSlice(1, limit: 2)
        inFlight = false
        p.listHost.landed(1, at: sent + 0.025)
        XCTAssertGreaterThanOrEqual(p.leadTime(1), baseline + 0.02, "measured fill latency extends leadTime")
        XCTAssertTrue(p.listHost.isAttached(1), "headless presenter treats viewport descendants as attached")
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 500, height: 400),
                              styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = p.viewport
        defer { window.close() }
        XCTAssertTrue(p.listHost.isAttached(1))
        list.removeFromSuperview()
        XCTAssertFalse(p.listHost.isAttached(1), "a list detached from a live window is not attached")
        p.root.addSubview(list)
        XCTAssertTrue(p.listHost.isAttached(1))
        window.contentView = nil
        XCTAssertFalse(p.listHost.isAttached(1), "once windowed, detaching the viewport leaves its lists off-window")
    }
}
#endif
