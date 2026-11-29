#if os(macOS)
import AppKit
import GameController
import XCTest
@testable import ExactKit
@testable import ExactSurfaces

private var padRows: [[String: Any]] = []

/// A held pad follows the focus and the key window on AppKit (LLP 1127.003
/// D9) though it sends nothing more: GameController's snapshot controller,
/// announced as the framework announces one, holds its south button.
final class CanvasPadsMacTests: XCTestCase {
    override class func setUp() { super.setUp(); ExactSurfaces.install() } // LLP 1047.001 D4
    /// A window whose key status the test sets: a test process's borderless
    /// window is never key.
    private final class Window: NSWindow {
        var key = true
        override var isKeyWindow: Bool { key }
    }
    private func settle() { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }

    func testAHeldPadLeavesWithTheFocusAndTheKeyWindowAndComesBack() throws {
        _ = NSApplication.shared
        padRows = []
        let s = ExactApp.shared.makeSession(label: "pads-test")
        defer { s.destroy() }
        let m = GpuModule(create: { _, _, _, _, _ in 1 }, bind: { _, _, _ in 0 },
            render: { _, _, _, _, _ in 0 }, dirty: { _ in 0 }, destroy: { _ in },
            texture: { _, _, _, _, _ in 0 }, textureMetal: nil, sync: nil,
            childrenMode: { _ in 0 }, readback: { _, _, _, _, _, _, _ in 0 },
            child: { _, _, _, _, _, _, _, _, _, _, _, _ in 0 }, childrenCount: { _, _ in 0 }, placement: { _, _, _, _ in 0 },
            shader: nil, validateShader: nil, clearShaders: nil, errorLen: { 0 }, errorPtr: { nil },
            wantsInput: { _ in 1 }, input: { _, p, n in
                let row = (try? JSONSerialization.jsonObject(with: Data(bytes: p!, count: n))) as? [String: Any] ?? [:]
                if row["t"] as? String == "pad" { padRows.append(row) }
                return 0
            }, messages: nil, published: nil, agent: { _, _, _ in 0 }, outPtr: { nil })
        s.surfaceHost.modules[""] = m; s.surfaceHost.attempted = [""]
        let p = s.presenter
        let window = Window(contentRect: NSRect(x: 0, y: 0, width: 400, height: 400), styleMask: [.borderless], backing: .buffered, defer: false)
        p.viewport.frame = NSRect(x: 0, y: 0, width: 400, height: 400)
        p.root.frame = p.viewport.bounds
        window.contentView = p.viewport
        let canvas = NodeView(id: 100, kind: "canvas", presenter: p)
        canvas.frame = CGRect(x: 0, y: 0, width: 200, height: 200)
        p.root.addSubview(canvas); p.views[100] = canvas
        let e = CanvasesHost.Entry(view: canvas, name: "world", values: Data("[]".utf8)); e.id = 1; e.wantsInput = true; e.module = m
        s.surfaceHost.entries[100] = e
        // A control in the canvas, and an editor outside it.
        let control = NodeView(id: 101, kind: "view", presenter: p)
        control.frame = CGRect(x: 10, y: 10, width: 60, height: 40)
        control.props["action"] = "primary"; control.props["tabIndex"] = "0"
        canvas.addSubview(control); p.views[101] = control
        let editor = NSTextField(frame: NSRect(x: 220, y: 10, width: 120, height: 24))
        p.viewport.addSubview(editor)
        let input = CanvasInputHost(view: canvas)
        canvas.canvasInput = input
        // The pads open only once the world reads them (issue #129).
        m.wantsPads = { _ in 0 }
        s.surfaceHost.messages(e)
        XCTAssertFalse(input.padsOpened)
        m.wantsPads = { _ in 1 }
        s.surfaceHost.messages(e)
        XCTAssertTrue(input.padsOpened)
        XCTAssertTrue(control.isSurfaceControl)
        XCTAssertTrue(window.makeFirstResponder(control))
        settle()

        let pad = GCController.withExtendedGamepad()
        pad.extendedGamepad?.buttonA.setValue(1)
        NotificationCenter.default.post(name: .GCControllerDidConnect, object: pad)
        defer { NotificationCenter.default.post(name: .GCControllerDidDisconnect, object: pad) }
        settle()
        let index = try XCTUnwrap(padRows.last?["index"] as? Int)
        func heard() -> [String] {
            defer { padRows = [] }
            return padRows.filter { $0["index"] as? Int == index }.map { row in
                guard row["connected"] as? Bool == true else { return "gone" }
                return (row["buttons"] as? [Double])?.first == 1 ? "held" : "up"
            }
        }
        XCTAssertEqual(heard(), ["held"], "a control in the canvas has the canvas's pads")
        XCTAssertTrue(window.makeFirstResponder(editor))
        settle()
        XCTAssertEqual(heard(), ["gone"], "the focus left the canvas's control for an editor outside it")
        XCTAssertTrue(canvas.focusCanvas())
        settle()
        XCTAssertEqual(heard(), ["held"], "the pad as it is now, though it sent nothing")
        window.key = false
        NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: window)
        settle()
        XCTAssertEqual(heard(), ["gone"], "another window took the keyboard")
        window.key = true
        NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: window)
        settle()
        XCTAssertEqual(heard(), ["held"])
    }

    func testStandardInputFallbackReadsNoStickPadAndRejectsSiriRemote() throws {
        // FlipPad-shaped controller: face buttons, shoulders, options/menu, and direction pad, no sticks.
        let flipPadButtons: [GCButtonElementName: Float] = [
            .a: 1, .b: 0, .x: 0, .y: 1, .leftShoulder: 0.5, .rightShoulder: 0, .options: 0, .menu: 1,
        ]
        let row = try XCTUnwrap(CanvasPads.standardReading(
            button: { flipPadButtons[$0] },
            dpad: { $0 == .directionPad ? (up: 1, down: 0, left: 0, right: 1, x: 1, y: 1) : nil }
        ))
        XCTAssertEqual(row.count, 22)
        XCTAssertEqual(row[0], 1, "a pad with A, B, and a direction pad reports standard")
        XCTAssertEqual(row[1], 1, "index 0: A")
        XCTAssertEqual(row[2], 0, "index 1: B")
        XCTAssertEqual(row[4], 1, "index 3: Y")
        XCTAssertEqual(row[5], 0.5, "index 4: leftShoulder")
        XCTAssertEqual(row[10], 1, "index 9: menu")
        XCTAssertEqual(row[13], 1, "index 12: dpad up")
        XCTAssertEqual(row[16], 1, "index 15: dpad right")
        XCTAssertEqual(Array(row[18...21]), [0, 0, 0, 0], "absent sticks rest at 0 without -0")
        XCTAssertTrue(row[18...21].allSatisfy { $0.sign == .plus }, "absent sticks must not carry -0.0")

        // Sticks invert Y (positive y is down, matching extendedGamepad and W3C Gamepad).
        let withSticks = try XCTUnwrap(CanvasPads.standardReading(
            button: { flipPadButtons[$0] },
            dpad: { name in
                switch name {
                case .directionPad: return (0, 0, 0, 0, 0, 0)
                case .leftThumbstick: return (0, 0, 0, 0, 0.5, 0.25)
                case .rightThumbstick: return (0, 0, 0, 0, -0.5, -0.75)
                default: return nil
                }
            }
        ))
        XCTAssertEqual(Array(withSticks[18...21]), [0.5, -0.25, -0.5, 0.75])

        // Siri Remote-shaped controller (A, X, Menu, direction pad, no B) stays non-standard.
        let siriButtons: [GCButtonElementName: Float] = [.a: 1, .x: 0, .menu: 0]
        XCTAssertNil(CanvasPads.standardReading(
            button: { siriButtons[$0] },
            dpad: { $0 == .directionPad ? (0, 0, 0, 0, 0, 0) : nil }
        ))
        // Missing direction pad stays non-standard.
        XCTAssertNil(CanvasPads.standardReading(button: { flipPadButtons[$0] }, dpad: { _ in nil }))
    }

    func testBufferedDeliveryPreservesFastTapAndDropsStaleControllerAfterSlotReuse() throws {
        _ = NSApplication.shared
        padRows = []
        let s = ExactApp.shared.makeSession(label: "pads-buffered-test")
        defer { s.destroy() }
        let m = GpuModule(create: { _, _, _, _, _ in 1 }, bind: { _, _, _ in 0 },
            render: { _, _, _, _, _ in 0 }, dirty: { _ in 0 }, destroy: { _ in },
            texture: { _, _, _, _, _ in 0 }, textureMetal: nil, sync: nil,
            childrenMode: { _ in 0 }, readback: { _, _, _, _, _, _, _ in 0 },
            child: { _, _, _, _, _, _, _, _, _, _, _, _ in 0 }, childrenCount: { _, _ in 0 }, placement: { _, _, _, _ in 0 },
            shader: nil, validateShader: nil, clearShaders: nil, errorLen: { 0 }, errorPtr: { nil },
            wantsInput: { _ in 1 }, input: { _, p, n in
                let row = (try? JSONSerialization.jsonObject(with: Data(bytes: p!, count: n))) as? [String: Any] ?? [:]
                if row["t"] as? String == "pad" { padRows.append(row) }
                return 0
            }, messages: nil, published: nil, agent: { _, _, _ in 0 }, outPtr: { nil })
        s.surfaceHost.modules[""] = m; s.surfaceHost.attempted = [""]
        let p = s.presenter
        let window = Window(contentRect: NSRect(x: 0, y: 0, width: 400, height: 400), styleMask: [.borderless], backing: .buffered, defer: false)
        p.viewport.frame = NSRect(x: 0, y: 0, width: 400, height: 400)
        p.root.frame = p.viewport.bounds
        window.contentView = p.viewport
        let canvas = NodeView(id: 200, kind: "canvas", presenter: p)
        canvas.frame = CGRect(x: 0, y: 0, width: 200, height: 200)
        p.root.addSubview(canvas); p.views[200] = canvas
        let e = CanvasesHost.Entry(view: canvas, name: "world", values: Data("[]".utf8)); e.id = 2; e.wantsInput = true; e.module = m
        s.surfaceHost.entries[200] = e
        let input = CanvasInputHost(view: canvas)
        canvas.canvasInput = input
        m.wantsPads = { _ in 1 }
        s.surfaceHost.messages(e)
        XCTAssertTrue(canvas.focusCanvas())
        settle()

        let pads = try XCTUnwrap(CanvasPads.opened)
        let pad1 = GCController.withExtendedGamepad()
        NotificationCenter.default.post(name: .GCControllerDidConnect, object: pad1)
        settle()
        let index = try XCTUnwrap(padRows.last?["index"] as? Int)
        padRows = []

        let pressed = try XCTUnwrap(CanvasPads.standardReading(
            button: { $0 == .a ? 1 : ($0 == .b ? 0 : nil) },
            dpad: { $0 == .directionPad ? (0, 0, 0, 0, 0, 0) : nil }
        ))
        let released = try XCTUnwrap(CanvasPads.standardReading(
            button: { $0 == .a ? 0 : ($0 == .b ? 0 : nil) },
            dpad: { $0 == .directionPad ? (0, 0, 0, 0, 0, 0) : nil }
        ))

        // A fast press+release drained from the buffered queue delivers both transitions in order.
        pads.deliver(pad1, rows: [pressed, released])
        let tapEvents = padRows.filter { $0["index"] as? Int == index }.compactMap { ($0["buttons"] as? [Double])?.first }
        XCTAssertEqual(tapEvents, [1, 0], "fast tap must deliver both press and release")

        // A buffered tap captured before a focus change must not replay after focus moves.
        let beforeFocusChange = CACurrentMediaTime()
        pads.blurred(input)
        XCTAssertTrue(canvas.focusCanvas())
        pads.resync()
        padRows = []
        pads.deliver(pad1, rows: [pressed, released], capturedAt: beforeFocusChange)
        XCTAssertTrue(padRows.isEmpty, "buffered tap captured before focus change must be dropped")

        // Disconnect pad1 and connect pad2 into the same slot; a late callback from pad1 must be ignored.
        NotificationCenter.default.post(name: .GCControllerDidDisconnect, object: pad1)
        settle()
        let pad2 = GCController.withExtendedGamepad()
        NotificationCenter.default.post(name: .GCControllerDidConnect, object: pad2)
        defer { NotificationCenter.default.post(name: .GCControllerDidDisconnect, object: pad2) }
        settle()
        let reusedIndex = try XCTUnwrap(padRows.last?["index"] as? Int)
        XCTAssertEqual(reusedIndex, index, "replacement pad reuses the freed lowest slot")
        padRows = []

        pads.deliver(pad1, rows: [pressed])
        XCTAssertTrue(padRows.isEmpty, "stale callback from disconnected pad must not report onto reused slot")
    }
}
#endif
