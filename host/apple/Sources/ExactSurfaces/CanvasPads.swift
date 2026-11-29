#if os(macOS) || os(iOS) || os(tvOS)
import Foundation
import GameController
import QuartzCore
import ExactKit
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Gamepads for world canvases (LLP 1127.003 D2) through GameController's
/// extended gamepad profile, in the W3C Gamepad API's standard mapping
/// (https://w3c.github.io/gamepad/#remapping): buttons by position, so
/// `buttonA` is the bottom face button, standard button 0, on every family.
/// A change to any element sends the focused canvas the pad's whole state; a
/// change, not a sample per frame. The pads follow the focus: when a canvas
/// takes it or gives it up, when the app becomes active again, and on the Mac
/// when a window becomes or stops being key, the canvas that had them hears
/// each pad go and the focused one hears each pad as it is now. A pad without
/// the extended profile that still has the face buttons and a direction pad
/// (one with no sticks, such as the 8BitDo FlipPad) is read through
/// `GCController.input`, the only way its elements report, with absent sticks
/// at rest. A controller with neither (the Siri Remote) is reported connected
/// and sends nothing more. The pads open for the first canvas whose world reads
/// them (`CanvasesHost.openPads`): GameController's first `controllers()` costs
/// tens of milliseconds on the main thread, which a world without pads never pays.
final class CanvasPads {
    private(set) static var opened: CanvasPads?
    static func open() -> CanvasPads {
        if let opened { return opened }
        let pads = CanvasPads()
        opened = pads
        return pads
    }
    /// A pad's index is its slot in the process's table (`table`); the next
    /// pad to connect takes the lowest free one, and the world treats it as
    /// a fresh device.
    private var slots: [GCController?] = []
    private var sent: [Int: [Double]] = [:]
    /// Controllers whose `GCController.input` handler we installed (no extended profile).
    private var inputAttached: Set<ObjectIdentifier> = []
    private var lastFocusChange: CFTimeInterval = 0
    private weak var sink: CanvasInputHost?
    private var reconciling = false
    private var hosts: [Weak] = []
    private struct Weak { weak var host: CanvasInputHost? }
    private static let maxPads = 16, step = 256.0

    private init() {
        let center = NotificationCenter.default
        _ = center.addObserver(forName: .GCControllerDidConnect, object: nil, queue: .main) { [weak self] note in
            self?.connect(note.object as? GCController)
        }
        _ = center.addObserver(forName: .GCControllerDidDisconnect, object: nil, queue: .main) { [weak self] note in
            self?.disconnect(note.object as? GCController)
        }
        #if os(macOS)
        let active = NSApplication.didBecomeActiveNotification
        #else
        let active = UIApplication.didBecomeActiveNotification
        #endif
        _ = center.addObserver(forName: active, object: nil, queue: .main) { [weak self] _ in self?.resync() }
        #if os(macOS)
        // Pads go to the key window's focus (`CanvasInputHost.padFocus`).
        for key in [NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification] {
            _ = center.addObserver(forName: key, object: nil, queue: .main) { [weak self] _ in self?.reconcile() }
        }
        #endif
        for controller in GCController.controllers() { connect(controller) }
    }
    /// A canvas that takes input hears the pads while it has focus; it takes
    /// its first focus after this turn of the run loop.
    func add(_ host: CanvasInputHost) {
        hosts.removeAll { $0.host == nil }
        hosts.append(Weak(host: host))
        DispatchQueue.main.async { [weak self] in self?.resync() }
    }
    /// The canvas's world released every pad (a blur): the pads have no
    /// canvas until one takes the focus, and then report again.
    func blurred(_ host: CanvasInputHost) {
        if sink === host { sink = nil; sent.removeAll(); lastFocusChange = CACurrentMediaTime() }
    }
    /// The focus or the key window changed: `resync` once the responders have
    /// settled, since a responder resigns before its successor takes over.
    func reconcile() {
        guard !reconciling else { return }
        reconciling = true
        DispatchQueue.main.async { [weak self] in
            self?.reconciling = false
            self?.resync()
        }
    }
    /// Move the pads to the focused canvas and send it every connected pad.
    func resync() {
        let host = hosts.lazy.compactMap(\.host).first(where: \.padFocus)
        if host !== sink { move(to: host) }
        for index in slots.indices {
            guard let controller = slots[index] else { continue }
            attachInputIfNeeded(controller)
            report(index)
        }
    }
    /// The canvas that had the pads hears each one go.
    private func move(to host: CanvasInputHost?) {
        if let old = sink, let view = old.view {
            for index in sent.keys.sorted() { send(view, index, nil) }
        }
        sink = host
        sent.removeAll()
        lastFocusChange = CACurrentMediaTime()
    }
    /// Attach buffered `GCController.input` delivery for a standard pad without
    /// the extended profile, without changing `input.queue` or
    /// `elementValueDidChangeHandler` (which an app may use through
    /// `GamepadModule.hatch`).
    private func attachInputIfNeeded(_ controller: GCController) {
        guard controller.extendedGamepad == nil else { return }
        let id = ObjectIdentifier(controller)
        guard !inputAttached.contains(id) else { return }
        let input = controller.input
        guard Self.standardInputReading(input.capture()) != nil else { return }
        input.inputStateQueueDepth = 20
        while input.nextInputState() != nil {}
        input.inputStateAvailableHandler = { [weak self, weak controller] physicalInput in
            var rows: [[Double]] = []
            while let state = physicalInput.nextInputState() {
                if let row = Self.standardInputReading(state) {
                    rows.append(row)
                }
            }
            guard !rows.isEmpty else { return }
            let capturedAt = CACurrentMediaTime()
            let sendRows = {
                guard let self, let controller else { return }
                self.deliver(controller, rows: rows, capturedAt: capturedAt)
            }
            if Thread.isMainThread { sendRows() } else { DispatchQueue.main.async(execute: sendRows) }
        }
        inputAttached.insert(id)
    }
    private func connect(_ controller: GCController?) {
        guard let controller, !slots.contains(where: { $0 === controller }), let index = Self.take(controller) else { return }
        while slots.count <= index { slots.append(nil) }
        slots[index] = controller
        if let extended = controller.extendedGamepad {
            extended.valueChangedHandler = { [weak self, weak controller] _, _ in
                guard let self, let controller else { return }
                if Thread.isMainThread { self.report(controller) }
                else { DispatchQueue.main.async { self.report(controller) } }
            }
        } else {
            attachInputIfNeeded(controller)
        }
        report(index)
    }
    private func disconnect(_ controller: GCController?) {
        guard let controller, let index = slots.firstIndex(where: { $0 === controller }) else { return }
        controller.extendedGamepad?.valueChangedHandler = nil
        if inputAttached.remove(ObjectIdentifier(controller)) != nil {
            controller.input.inputStateAvailableHandler = nil
            controller.input.inputStateQueueDepth = 1
        }
        slots[index] = nil
        let table = Self.table
        if index < table.count, table[index] as AnyObject === controller { table[index] = NSNull() }
        report(index)
    }
    /// The process's slot table, which @exact/gamepad numbers its pads from
    /// too (`ExactPads`, host/apple/modules/ExactPackage.swift, by the same
    /// rules): by index, a `GCController` or `NSNull`, in the main thread's
    /// dictionary, which the host and the app's module share.
    private static var table: NSMutableArray {
        let d = Thread.main.threadDictionary
        if let t = d["exact.pads"] as? NSMutableArray { return t }
        let t = NSMutableArray()
        d["exact.pads"] = t
        return t
    }
    /// `controller`'s slot in the table: the one it holds, else the lowest free.
    private static func take(_ controller: GCController) -> Int? {
        let t = table
        if let held = (0..<t.count).first(where: { t[$0] as AnyObject === controller }) { return held }
        let index = (0..<t.count).first { t[$0] is NSNull } ?? t.count
        guard index < maxPads else { return nil }
        while t.count <= index { t.add(NSNull()) }
        t[index] = controller
        return index
    }
    private static func quantize(_ v: Float, low: Double) -> Double {
        min(1, max(low, (Double(v) * step).rounded() / step)) + 0 // + 0: no -0 on the wire
    }
    /// Quantized standard-mapping row (`[1, 17 buttons..., 4 axes...]`) from named
    /// `GCController.input` elements, or `nil` when A, B, or the direction pad is
    /// absent (excluding non-gamepad controllers such as the Siri Remote).
    static func standardReading(
        button: (GCButtonElementName) -> Float?,
        dpad: (GCDirectionPadElementName) -> (up: Float, down: Float, left: Float, right: Float, x: Float, y: Float)?
    ) -> [Double]? {
        guard button(.a) != nil, button(.b) != nil, let pad = dpad(.directionPad) else { return nil }
        let names: [GCButtonElementName] = [
            .a, .b, .x, .y, .leftShoulder, .rightShoulder, .leftTrigger, .rightTrigger,
            .options, .menu, .leftThumbstickButton, .rightThumbstickButton,
        ]
        let buttons = names.map { button($0) ?? 0 } + [pad.up, pad.down, pad.left, pad.right, button(.home) ?? 0]
        let left = dpad(.leftThumbstick), right = dpad(.rightThumbstick)
        let axes: [Float] = [left?.x ?? 0, -(left?.y ?? 0), right?.x ?? 0, -(right?.y ?? 0)]
        return [1] + buttons.map { quantize($0, low: 0) } + axes.map { quantize($0, low: -1) }
    }

    /// Reads the standard-mapping row from an atomic `GCDevicePhysicalInputState`
    /// snapshot (`controller.input.capture()` or `nextInputState()`;
    /// packages/gamepad/apple/Gamepad.swift reads the same element names).
    static func standardInputReading(_ state: any GCDevicePhysicalInputState) -> [Double]? {
        let b = state.buttons, d = state.dpads
        return standardReading(
            button: { b[$0]?.pressedInput.value },
            dpad: { d[$0].map { ($0.up.value, $0.down.value, $0.left.value, $0.right.value, $0.xAxis.value, $0.yAxis.value) } }
        )
    }

    /// Standard flag, then 17 buttons and 4 axes; positive y is down, as on the web.
    private func reading(_ controller: GCController) -> [Double] {
        if let p = controller.extendedGamepad {
            let buttons: [GCControllerButtonInput?] = [
                p.buttonA, p.buttonB, p.buttonX, p.buttonY, p.leftShoulder, p.rightShoulder,
                p.leftTrigger, p.rightTrigger, p.buttonOptions, p.buttonMenu,
                p.leftThumbstickButton, p.rightThumbstickButton,
                p.dpad.up, p.dpad.down, p.dpad.left, p.dpad.right, p.buttonHome,
            ]
            let axes = [p.leftThumbstick.xAxis.value, -p.leftThumbstick.yAxis.value,
                        p.rightThumbstick.xAxis.value, -p.rightThumbstick.yAxis.value]
            return [1] + buttons.map { Self.quantize($0?.value ?? 0, low: 0) } + axes.map { Self.quantize($0, low: -1) }
        }
        return Self.standardInputReading(controller.input.capture()) ?? ([0] + Array(repeating: 0, count: 21))
    }
    private func report(_ controller: GCController) {
        guard let index = slots.firstIndex(where: { $0 === controller }) else { return }
        report(index)
    }
    /// Deliver buffered state rows in order for `controller`, dropping stale
    /// callbacks if `controller` has disconnected, its slot was reused, or focus
    /// moved after `capturedAt` (since `resync()` already published the new state).
    func deliver(_ controller: GCController, rows: [[Double]], capturedAt: CFTimeInterval = CACurrentMediaTime()) {
        guard capturedAt >= lastFocusChange else { return }
        guard let index = slots.firstIndex(where: { $0 === controller }) else { return }
        let host = hosts.lazy.compactMap(\.host).first(where: \.padFocus)
        if host !== sink {
            move(to: host)
            if host != nil { return resync() }
        }
        guard let host, let view = host.view else { return }
        for row in rows {
            guard sent[index] != row else { continue }
            sent[index] = row
            send(view, index, row)
        }
    }
    private func report(_ index: Int) {
        let host = hosts.lazy.compactMap(\.host).first(where: \.padFocus)
        if host !== sink {
            // The focus moved without telling us: the whole set moves with it.
            move(to: host)
            if host != nil { return resync() }
        }
        guard let host, let view = host.view else { return }
        let controller = index < slots.count ? slots[index] : nil
        let value = controller.map(reading)
        guard sent[index] != value else { return }
        sent[index] = value
        send(view, index, value)
    }
    private func send(_ view: NodeView, _ index: Int, _ value: [Double]?) {
        let r = value ?? [1] + Array(repeating: 0, count: 21)
        _ = view.canvases?.input(view, ["t": "pad", "index": index, "connected": value != nil, "standard": r[0] == 1,
                                        "buttons": Array(r[1...17]), "axes": Array(r[18...21])])
    }
}
#endif
