// The Swift face of the C ABI (host/apple/include/exact.h, v9): one
// `Runtime` per handle — created by `exact_create`, freed by
// `exact_destroy` — and one typed batch per call. Runtime exports take the
// handle (LLP 1031 D2), so a session that owns a runtime owns everything
// the library attributes to it, and nothing here is process-global but the
// buffer discipline: the app never hands the library a pointer it did not
// hand out.
// Every runtime lives on the owner thread (`Owner.swift`, LLP 1072): each
// call below runs there as one job while the caller waits.
import CExact
import Foundation
import QuartzCore
import os

/// One batch from the library: the ops, and whether the presenter should keep
/// the clock (timers) or the display link (motion) running.
public struct Batch {
    public package(set) var ops: [BatchOp]
    public let timers: Bool
    public let motion: Bool
    /// The runner's clock after the call, milliseconds (LLP 1012 `clock`).
    public let clock: Double?
    public let error: String?
    /// Re-entry reached no runner turn; the presenter keeps its scheduling state.
    public let busy: Bool
    /// Held over a restart's reset (`Runtime.held`): reached no runtime, and nothing applies it.
    public var held = false
    /// @ref LLP 1043.000 §3 D8 — absolute runner deadline, absent without timers.
    public var timerDueMs: Double? = nil
    /// A data module's timer continuation an advance released is still out: the agent's jump waits for it.
    public var landing = false
    /// A store write this batch's commits made has landed: the app's other sessions refresh (LLP 1030.004 D2).
    public var stored = false
    public var windowState: [String: String]?
    public var announced: [String] = []
    /// Store refresh acknowledged no runner commit; keep the current timers.
    public var unchanged = false
    public var storeReadPending = false
    public var storeActivationPending = false
    public var pending = false
    /// A module generation refused while requests are in flight: ask again (LLP 1007 §6).
    public var requests = false
    /// What moves changes place or size: the panel's full rate (LLP 1061 D4).
    public var spatial = false
    /// A 2D canvas wants the next display frame (LLP 1056 D5).
    public var canvas = false
    /// A frame task wants every display frame (LLP 1073 D5).
    public var frames = false
    /// The lists whose rows a runner commit moved: each of their rows
    /// moves from where it showed, as a collection view's batch update.
    public var rides: [UInt32] = []
    /// The display link runs only for the present of the page's first picture, on a page with no canvas: its tick sets
    /// the page's `presented` fact as the page's other facts are set (LLP 1069.000 D2 r7), and enters as they do
    public var presentOnly = false
    public var nativeTimers: [NativeTimerWake]?
    public var timerWaits: [Double] = []
    public var waitContinue = false
    /// A canvas draw is owed to a turn of its own (LLP 1072 §8.5).
    public var canvasOwed = false
    /// A control's viewless contents changed (LLP 1069.011 §9).
    public var layoutProvisional = false
    /// This batch applies over the previous generation’s presented tree.
    public var replacesTree = false
    public var controls = false
    /// Image handles a 2D canvas asked for, to decode (LLP 1056 D9).
    public var canvasImages: [String] = []
    /// Image handles no mounted canvas asks for any more, to let go.
    public var canvasImagesDropped: [String] = []
    /// The window's app modes after a `setMode` (LLP 1121 D5), when the call was one.
    public var modes: [String: String]? = nil
    /// After a live design batch (LLP 1121 stage 4): applied, stale,
    /// structure or refused; and whether a colour met a full wide table.
    public var live: String? = nil
    public var unsupported = false
    /// The design digest the runner runs after it (the build channel's `design`, LLP 1122 D4).
    public var design: String? = nil
    /// The root font size or the window's modes moved, the app's `setMode` and `setRootFontSize` included (LLP 1122 D4).
    public var facts = false
    /// Whether a displayed element holds the wake lock, when that changed (LLP 1125 D11).
    public var wakelock: Bool? = nil
    /// The session's orientation lock, when it changed (LLP 1133.029 D3).
    public var orientation: OrientationRequest? = nil
    /// Whether the app must finish work an answer started, when that changed (`ExactKit/Holds.swift`).
    public var mustFinish: Bool? = nil
    /// Every navigation root's tabs, when they changed (LLP 1115.001 D11).
    public var rootTabs: [RootTabs]? = nil
    public var routeInspectors: [RouteInspector]? = nil
    /// The kernel transactions it carries, while the runner measures (LLP 1079 D3).
    public var seq: (UInt64, UInt64)?
    /// When `ExactSession.applyInput` took it as a person's input: a
    /// navigation it makes is the person's (`NavigationMarks`), and on iOS a
    /// glass it adds to a group in the window materializes.
    public var input: Double? = nil
    /// Failure lines the session writes to the unified log, each once (LLP 1142 D4).
    public var alerts: [String] = []
    public var budgetWarning: String?
    /// The journal's other lines, for the unified log at a lower level (LLP 1143).
    public var journal: [String] = []
    package var frameWorkTiming: FrameWorkTiming?
    /// Where the runtime made it in the order of everything it made
    /// (`Runtime.sequence`): batches apply in this order (LLP 1072 T13). Zero
    /// until it is numbered.
    package var sequence: UInt64 = 0
    /// What the clock asked for: a frame's tick, which is per node while it
    /// commits nothing, or a timer's advance (frame tasks and settled `then`s
    /// included), whose next is held while it waits (LLP 1072 T13). The
    /// bridge sets it as it reads the batch.
    package var clockWork: ClockWork?
    /// The native control state it changes, by control, as the runtime gave
    /// it when it made the batch: the presenter shows this, never state the
    /// runtime holds later (LLP 1072 §3.5). Nil for a batch the runtime did
    /// not make: what it may change is read again from the runtime.
    package var controlReads: [UInt32: ControlRead]?
    /// The split rule of the stack main last asked about, read on the owner
    /// as the runtime made this batch, which can change it (`Runtime.splitAsked`).
    package var split: SplitRead?
    /// The press of a row of the split's list that made this batch, which
    /// travels with it through a stage to its reveal (`SplitPress`).
    package var splitPress: SplitPress?
    /// Whether `split` differs from what the last batch read carried for the
    /// same stack: a layout-only change (such as a list's direction) can leave
    /// wire ops empty while changing whether the stack splits.
    package var splitChanged = false
    /// With a router op, its top visit and the location of the visit beneath
    /// it (`exact_location_beneath`, empty at a stack's root), read on the
    /// owner as the runtime made this batch.
    package var beneath: (visit: UInt64, location: String)?
    package enum ClockWork { case tick, advance }
    package func made(by clock: ClockWork) -> Batch {
        var batch = self
        batch.clockWork = clock
        return batch
    }
    /// It may change the screen when it applies: it has ops, a control's
    /// viewless contents, page facts, the native control state it carries or
    /// the navigation roots' tabs, whose placement the views may not carry.
    /// The presenter resolves an orientation request separately.
    package var changesScreen: Bool { !ops.isEmpty || controls || facts || rootTabs != nil || routeInspectors != nil || controlReads?.isEmpty == false || splitChanged }
    package init(ops: [BatchOp], timers: Bool, motion: Bool, clock: Double?, error: String?, timerDueMs: Double? = nil, pending: Bool = false, busy: Bool = false) {
        self.ops = ops; self.timers = timers; self.motion = motion; self.clock = clock
        self.error = error; self.timerDueMs = timerDueMs; self.pending = pending
        self.busy = busy
    }
    package static func decodeWire(_ data: Data, resolver: AssetResolver? = nil, colorChannels: ((BatchValue, Bool) -> [Double]?)? = nil) -> Batch {
        data.withUnsafeBytes { decodeWire($0.bindMemory(to: UInt8.self), resolver: resolver, colorChannels: colorChannels) }
    }
    package static func decodeWire(_ bytes: UnsafeBufferPointer<UInt8>, resolver: AssetResolver? = nil, colorChannels: ((BatchValue, Bool) -> [Double]?)? = nil) -> Batch {
        var reader = BatchReader(bytes: bytes, colorChannels: colorChannels, profileResolver: resolver)
        do {
            let batch = try reader.batch()
            try reader.end()
            return batch
        } catch {
            return Batch(ops: [], timers: false, motion: false, clock: nil, error: "unreadable batch")
        }
    }

}

/// A native control's state that the runtime computes and no op carries, as
/// JSON the bridge reads: a button's face (`exact_press_face`), a select's
/// options (`exact_select_options`), a radio's group (`exact_radio_group`).
/// In a batch, the parts it changes.
package struct ControlRead: Equatable {
    package var face: Data?, select: Data?, radio: Data?
    package init(face: Data? = nil, select: Data? = nil, radio: Data? = nil) { self.face = face; self.select = select; self.radio = radio }
    /// The parts it has, as a batch's footprint names them.
    package var parts: Set<String> { Set([face.map { _ in "face" }, select.map { _ in "select" }, radio.map { _ in "radio" }].compactMap { $0 }) }
}

/// The runner's split rule for one navigation stack (`exact_stack_split`,
/// LLP 1127 D2) as the owner read it: the stack's root route, the list the
/// host retains (0 for none), the answer's JSON (`null` for a stack that
/// pushes), and the newest batch the runtime had made when it was read.
package struct SplitRead {
    package let view: UInt32, retained: UInt32, results: UInt32, json: Data, sequence: UInt64
    package init(view: UInt32, retained: UInt32, results: UInt32 = 0, json: Data, sequence: UInt64) {
        (self.view, self.retained, self.results, self.json, self.sequence) = (view, retained, results, json, sequence)
    }
}

/// A press of a row of a split's list (LLP 1127 D16), carried on the batch the
/// press made: the pressed view, the list it was a row of, and whether its press
/// writes the router. An action's press reads that on the owner before it is
/// dispatched (`exact_press_writes_router`; nil for a view that hears no press),
/// so a press that removes or recycles its row still answers for it; a link the
/// row follows in the window attaches its row to the navigation batch it makes,
/// as a press that writes the router.
package struct SplitPress: Equatable {
    package let row: UInt32, list: UInt32, writesRouter: Bool?
    package init(row: UInt32, list: UInt32, writesRouter: Bool?) { (self.row, self.list, self.writesRouter) = (row, list, writesRouter) }
}

/// Immutable composition services, installed before the runtime can serve a turn.
package struct RuntimeHooks {
    package let decodeBatch: (UnsafeBufferPointer<UInt8>, AssetResolver?) -> Batch
    /// On the owner as a batch is read, with the runtime as it made it.
    package let prepareBatch: ((Runtime, inout Batch) -> Void)?
    package let symbolMeasure: ExactSymbolFn?
    package let prewarmIslands: ((UInt8) -> Void)?
    package init(decodeBatch: @escaping (UnsafeBufferPointer<UInt8>, AssetResolver?) -> Batch,
                 prepareBatch: ((Runtime, inout Batch) -> Void)? = nil, symbolMeasure: ExactSymbolFn? = nil,
                 prewarmIslands: ((UInt8) -> Void)? = nil) {
        self.decodeBatch = decodeBatch; self.prepareBatch = prepareBatch
        self.symbolMeasure = symbolMeasure; self.prewarmIslands = prewarmIslands
    }
    package static let headless = RuntimeHooks(decodeBatch: { Batch.decodeWire($0, resolver: $1) }, symbolMeasure: SymbolMeasure.measure)
}

/// A top-layer view, its viewport frame and optional viewport clip (LLP 1123 D2).
/// Clipping bounds reads without changing the box's mapping.
package typealias TopLayerFrame = (UInt32, CGRect, CGRect?)
/// A modal backdrop's view, viewport bounds and optional excluded rectangle.
package typealias TopLayerBackdrop = (UInt32, CGRect, CGRect?)
package typealias TopLayerGeometry = (frames: [TopLayerFrame], modal: Int?, backdrop: TopLayerBackdrop?)

/// A swipe's host kind, with no payload: `swiperight` (12) and `swipeleft` (61), and `swipe` (66), the platform's
/// discrete swipe in the node's `swipe-flick` direction (LLP 1057.001 §8).
package enum SwipeKind: UInt32 { case right = 12, left = 61, discrete = 66 }

/// A runtime handle and its calls. `destroy` is idempotent at this layer and
/// one-shot at the C boundary; a call after it is refused by the library by
/// name, never a trap.
package final class Runtime {
    private var launchWindowName = "main"
    private var launchWindowRooted = false
    package let rt: ExactRuntime
    private(set) package var destroyed = false
    package let completions = RuntimeDoor()
    package var topLayer: (() -> TopLayerGeometry)?
    package var inlineFrame: ((UInt32) -> CGRect?)?
    package var scrollMetrics: ((UInt32) -> [Double]?)?
    package var rangeFrame: ((UInt32, UInt32, UInt32) -> CGRect?)?
    #if DEBUG
    // Per-runtime observation for differential tests of actual session traffic.
    // Release builds have neither the callback nor a copy of the wire bytes.
    package var observeBatch: ((Data, Batch) -> Void)?
    #endif

    private let hooks: RuntimeHooks
    /// Numbers each batch as the owner makes it, and a batch the host makes
    /// as it reaches `apply`: one order for everything (LLP 1072 T13).
    package let sequence = BatchSequence()
    /// On the owner, each native control's `type` and its state as the last
    /// batch read gave it (`Batch.controlReads`): a batch carries what changed.
    package var controlTypes: [UInt32: String] = [:], controlsRead: [UInt32: ControlRead] = [:]
    /// On the owner, the stack whose split rule a batch that can change it
    /// carries (`Batch.split`): the one main last asked the runtime about, and
    /// the last JSON read for it (`Batch.splitChanged`).
    package var splitAsked: (view: UInt32, retained: UInt32, results: UInt32)?
    package var splitReadJson: (view: UInt32, json: Data)?
    package init(hooks: RuntimeHooks = .headless) {
        self.hooks = hooks
        rt = Owner.shared.sync {
            let rt = exact_create()
            exact_set_console(rt, Runtime.console)
            return rt
        }
    }

    /// The app's `console` lines (LLP 1027.009 D1), in every build, on the owner thread as the
    /// runner journals each: the unified log, subsystem the app's bundle identifier, category
    /// `console`, `console.debug` at debug level, `console.error` at error, the rest at the
    /// default level. Public, as `print` and `NSLog` are: an author keeps tokens and personal
    /// data out of them (`docs/start-here.md`).
    private static let consoleLog = Logger(subsystem: Bundle.main.bundleIdentifier ?? ProcessInfo.processInfo.processName, category: "console")
    private static let console: ExactConsoleFn = { method, bytes, count in
        // The log reads its argument as a C string: a NUL would end the line there.
        let line = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
            .replacingOccurrences(of: "\0", with: "\u{2400}")
        switch method {
        case 4: consoleLog.debug("\(line, privacy: .public)")
        case 3: consoleLog.error("\(line, privacy: .public)")
        default: consoleLog.log("\(line, privacy: .public)")
        }
    }

    deinit { destroy() }

    package func destroy() {
        guard !destroyed else { return }
        destroyed = true
        completions.close()
        let rt = rt
        // From a callback the owner waits on (a native module's `call` that
        // ends its session), after the owner's current job (LLP 1072 T5, §8.4).
        Owner.shared.syncOrLater { exact_destroy(rt) }
    }

    // @ref LLP 1072 T1/T2 — every runtime lives on the owner thread; each
    // call below is one owner job (input, operation, output decode) that
    // main waits for. A call made while main runs a callback the owner is
    // waiting on cannot be served (T5): a batch is refused as `busy`, a
    // notification runs after the owner's current job, anything else
    // answers `busy`.
    package static let busy = Batch(ops: [], timers: false, motion: false, clock: nil,
        error: "busy: the owner is waiting on this callback (LLP 1072 T5)", busy: true)
    package static let busyAgent = "{\"error\":\"busy: the owner is waiting on this callback (LLP 1072 T5)\"}"
    /// Main-thread admission before an event enters the runner, including posted jobs.
    package var beforeEvent: (() -> Void)?
    /// While a restart's reset tears the old tree's views down (Session `presentCommitted`): the one entry every
    /// batch-answering call takes, so this runtime, which replaces that tree, takes none of them before its committed
    /// batch lands. Each answers an empty batch, the runtime untouched, and is named in `heldCalls` (its method, by
    /// `#function`), which ExactKit's ResetGate drops or replays once the batch is in.
    package var held = false
    package private(set) var heldCalls: [String] = []
    /// The batch-answering calls `on` let through on main: a test's spy on what reached the runtime.
    package private(set) var entered = 0
    package static let heldBatch = { var batch = Batch(ops: [], timers: false, motion: false, clock: nil, error: nil); batch.held = true; return batch }()
    package func takeHeldCalls() -> [String] { defer { heldCalls = [] }; return heldCalls }
    /// Whether held; if so, `caller` is named in `heldCalls` (a call held outside `on`: `selection`, a notice's `later`).
    package func holds(_ caller: String = #function) -> Bool { if held { heldCalls.append(caller) }; return held }
    /// `layout`: an entry that is no event (a layout report, a page fact), which admits nothing (`beforeEvent`)
    package func enter(_ caller: String = #function, layout: Bool = false) -> Bool {
        if !held, !layout, Thread.isMainThread { beforeEvent?() }
        return holds(caller)
    }
    package func on(layout: Bool = false, _ body: () -> Batch, caller: String = #function) -> Batch {
        if enter(caller, layout: layout) { return Runtime.heldBatch }
        if Thread.isMainThread { entered &+= 1 } // (`later` calls on the owner: the spy counts main's)
        let (open, modal, backdrop) = topLayer?() ?? ([], nil, nil)
        return Owner.shared.sync({
            installTopLayer(open, modal: modal, backdrop: backdrop)
            return body()
        }, busy: Runtime.busy)
    }
    package func postWithTopLayer(caller: String = #function, layout: Bool = false,
                                  done: @escaping (RuntimeCompletion) -> Void, _ body: @escaping () -> Batch) {
        var top: TopLayerGeometry = ([], nil, nil)
        post(caller: caller, layout: layout, prepare: { top = self.topLayer?() ?? ([], nil, nil) }, done: done) { [self] _ in
            installTopLayer(top.frames, modal: top.modal, backdrop: top.backdrop)
            return body()
        }
    }
    private func installTopLayer(_ open: [TopLayerFrame], modal: Int?, backdrop: TopLayerBackdrop?) {
        let ids = open.map(\.0)
        let rects = open.flatMap { [Double($0.1.minX), Double($0.1.minY), Double($0.1.width), Double($0.1.height)] }
        let clips = open.flatMap { entry -> [Double] in
            guard let clip = entry.2 else { return [.nan, 0, 0, 0] }
            return [Double(clip.minX), Double(clip.minY), Double(clip.width), Double(clip.height)]
        }
        let backdropRect = backdrop.map { entry -> [Double] in
            let bounds = entry.1, excluded = entry.2
            return [Double(bounds.minX), Double(bounds.minY), Double(bounds.width), Double(bounds.height),
                    excluded.map { Double($0.minX) } ?? .nan, excluded.map { Double($0.minY) } ?? 0,
                    excluded.map { Double($0.width) } ?? 0, excluded.map { Double($0.height) } ?? 0]
        } ?? []
        ids.withUnsafeBufferPointer { ids in
            rects.withUnsafeBufferPointer { rects in
                clips.withUnsafeBufferPointer { clips in
                    backdropRect.withUnsafeBufferPointer { region in
                        exact_top_layer(rt, ids.baseAddress, rects.baseAddress, clips.baseAddress, UInt32(open.count), modal.map(UInt32.init) ?? .max,
                                        backdrop?.0 ?? 0, region.isEmpty ? nil : region.baseAddress)
                    }
                }
            }
        }
    }
    package func on<T>(busy: @autoclosure () -> T, _ body: () -> T) -> T { Owner.shared.sync(body, busy: busy()) }
    package func on(_ body: () -> Void) { Owner.shared.sync(body, busy: ()) }

    /// The text measurer (`TextEngine.measure`) and its context.
    package func setMeasure(_ measure: ExactMeasureFn?, ctx: UnsafeMutableRawPointer?) {
        let ctx = UInt(bitPattern: ctx)
        // Its paragraphs' line boxes too, for multi-column flows (LLP 1093 D6).
        on { () -> Void in
            exact_set_measure(rt, measure, UnsafeMutableRawPointer(bitPattern: ctx))
            exact_set_time_format(rt, TimeFormatting.format)
            exact_set_lines(rt, measure == nil ? nil : TextEngine.linesText)
            exact_set_inline_boxes(rt, measure == nil ? nil : TextEngine.inlineBoxesText)
            // A system symbol's box, measured before layout as a paragraph's is
            exact_set_symbol_measure(rt, measure == nil ? nil : hooks.symbolMeasure)
        }
    }
    /// The plan-font hook a boot calls synchronously, with its context.
    package func setFonts(_ fonts: ExactFontsFn?, ctx: UnsafeMutableRawPointer?) {
        let ctx = UInt(bitPattern: ctx)
        on { exact_set_fonts(rt, fonts, UnsafeMutableRawPointer(bitPattern: ctx)) }
    }
    /// The host's clock in the runner's milliseconds, or nil for the seekable one that
    /// tests and the agent move (the timers RFC, D1); later boots take it too.
    package func setLiveClock(_ wall: (@convention(c) () -> Double)?) {
        on { () -> Void in _ = exact_set_live_clock(rt, wall) }
    }
    package func useNativeTimers(_ enabled: Bool) {
        on { () -> Void in _ = exact_native_timers(rt, enabled ? 1 : 0) }
    }
    /// Rebind retiring list rows to new items (LLP 1078): the presenter
    /// resets what it keeps by view on each `renew`.
    package func useRowReuse(_ on: Bool) {
        self.on { () -> Void in _ = exact_row_reuse(rt, on ? 1 : 0) }
    }
    /// The modes of the boots after this call: flat nodes (LLP 1171 D4), stage 5's owner layout (LLP 1123, "stage
    /// 5, the switch"), and whether the host marks the person's acts, so the session keeps the budget of geometry
    /// corrections (LLP 1123 D6).
    package func setLaunchModes(flatNodes: Bool, ownerLayout: Bool, markInputs: Bool = false) {
        setLaunchModes((flatNodes ? 1 : 0) | (ownerLayout ? 2 : 0) | (markInputs ? 4 : 0))
    }
    /// The launch modes last set, as `exact_launch_modes` takes them.
    package private(set) var launchModes: UInt32 = 0
    private func setLaunchModes(_ bits: UInt32) {
        launchModes = bits
        on { () -> Void in _ = exact_launch_modes(rt, bits) }
    }
    /// Whether the boots after this call mark the person's acts (LLP 1123 D6), the other modes as last set.
    package func setMarksInputs(_ marks: Bool) { setLaunchModes(marks ? launchModes | 4 : launchModes & ~4) }

    /// Whether the dispatch being made is a person's act's (LLP 1123 D6, `PersonAct`): the session says so while
    /// the act's own dispatches are made, so each carries the act's lineage.
    package var marksAct: (() -> Bool)?
    /// The mark every `exact_dispatch` puts on its kind (`Event::ACT_KIND` in the runner): set while a person's act
    /// makes the dispatch.
    package var actMark: UInt32 { marksAct?() == true ? 0x8000_0000 : 0 }
    /// The wake for a request's reply (LLP 1016 D2), on the executor's thread.
    package func setWake(_ wake: ExactWakeFn?, ctx: UnsafeMutableRawPointer?) {
        let ctx = UInt(bitPattern: ctx)
        on { exact_set_wake(rt, wake, UnsafeMutableRawPointer(bitPattern: ctx)) }
    }
    /// This binary's baked `compat.json`, read on a throwaway runtime.
    package static func bakedCompat() -> Data { baked(exact_baked_compat) }
    /// This binary's baked plan, read on a throwaway runtime: what a baked app boots again with its state carried (`rebuild`).
    package static func bakedPlan() -> Data { baked(exact_baked_plan) }
    private static func baked(_ copy: (ExactRuntime) -> UInt32) -> Data {
        let runtime = Runtime(hooks: .headless)
        defer { runtime.destroy() }
        return runtime.on(busy: Data()) {
            // The copy can move the output buffer, so its address is read after it
            let length = copy(runtime.rt)
            return Data(bytes: exact_out(runtime.rt), count: Int(length))
        }
    }

    private var profileResolver: AssetResolver?
    package func setProfileResolver(_ resolver: AssetResolver?) { on { profileResolver = resolver } }

    package func read(_ len: UInt32) -> Batch {
        // The runtime owns these bytes until its next call. The reader copies
        // strings into Swift values before returning; no batch borrows the buffer.
        let bytes = UnsafeBufferPointer(start: exact_out(rt), count: Int(len))
        var batch = hooks.decodeBatch(bytes, profileResolver)
        batch.sequence = sequence.next()
        #if DEBUG
        // What was decoded, before `prepare` adds the owner's values.
        observeBatch?(Data(bytes), batch)
        #endif
        hooks.prepareBatch?(self, &batch)
        return batch
    }
    /// A payload into the runtime's input buffer; its length. An empty
    /// payload clears the buffer without dereferencing anything.
    package func write(_ text: String) -> Int { write(Data(text.utf8)) }
    package func write(_ data: Data) -> Int {
        guard !data.isEmpty, let p = exact_in(rt, data.count) else { _ = exact_in(rt, 0); return 0 }
        data.withUnsafeBytes { src in if let base = src.baseAddress { p.update(from: base.assumingMemoryBound(to: UInt8.self), count: data.count) } }
        return data.count
    }
    /// Boot the plan baked into the library under a viewport; the first batch.
    package func boot(width: CGFloat, height: CGFloat) -> Batch { islands(on { replaced(read(exact_boot(rt, Float(width), Float(height)))) }) }
    /// Whether the data source's activation evaluates a TypeScript module on
    /// the owner, which the presenter then posts from the first draw's own
    /// callback (`exact_evaluates_from_draw`, LLP 1027.008 D1). Read after
    /// each boot and commit, so the draw makes no call to learn it.
    package var evaluatesFromDraw = false
    /// A plan that can show an SVG island opens the island module off the
    /// main thread now, before its first mask or filter needs it (LLP
    /// 1055.000 §8 ruling 4); a plan without one never loads it. One that
    /// can show a filter makes the GPU filter pipelines now too: a first
    /// picture is drawn in the commit that shows it. The same owner job reads
    /// `evaluatesFromDraw`.
    private func islands(_ batch: Batch) -> Batch {
        let (svg, early) = on(busy: (UInt8(0), false)) { (CoreExports.svgIslands?(rt) ?? 0, exact_evaluates_from_draw(rt) != 0) }
        evaluatesFromDraw = early
        hooks.prewarmIslands?(svg)
        return batch
    }
    /// Boot from plan bytes (the dev loop's restart; LLP 1007 §6): state
    /// carried — transactional, so a refused candidate leaves the running
    /// app exactly as it was.
    package func bootPlan(_ bytes: Data, width: CGFloat, height: CGFloat) -> Batch {
        let batch = on { () -> Batch in
            let n = write(bytes)
            return replaced(read(exact_boot_plan(rt, n, Float(width), Float(height))))
        }
        return islands(batch)
    }
    /// Boot a snapshot entry's plan by its kind (LLP 1126 D2): the headless
    /// session's boot, which a running host's `bootPlan` refuses.
    package func bootEntry(_ bytes: Data, kind: String, props: Data? = nil, configuration: Data? = nil, width: CGFloat, height: CGFloat) -> Batch {
        let batch = on { () -> Batch in
            let name = Data(kind.utf8)
            var payload = bytes; payload.append(name); payload.append(props ?? Data()); payload.append(configuration ?? Data())
            _ = write(payload)
            return replaced(read(exact_boot_entry(rt, bytes.count, name.count, props?.count ?? 0, configuration?.count ?? 0, Float(width), Float(height))))
        }
        return islands(batch)
    }
    package func previewTimeline(at now: Double, configuration: Data? = nil) -> Data {
        on(busy: Data()) {
            let count = exact_refresh_entry(rt, now, configuration.map { write($0) } ?? 0)
            return Data(bytes: exact_out(rt), count: Int(count))
        }
    }
    package func entryTimeline(at now: Double, configuration: Data? = nil, deadline: DispatchTime, receipt: Data = Data(), module: Data = Data()) -> Data {
        on(busy: Data()) {
            let chosen = configuration.map { write($0) } ?? 0
            let current = DispatchTime.now().uptimeNanoseconds
            let remaining = Double(deadline.uptimeNanoseconds > current ? deadline.uptimeNanoseconds - current : 0) / 1_000_000
            return receipt.withUnsafeBytes { receipt in module.withUnsafeBytes { module in
                let count = exact_entry_timeline(rt, now, remaining, chosen, receipt.bindMemory(to: UInt8.self).baseAddress, receipt.count, module.bindMemory(to: UInt8.self).baseAddress, module.count)
                return Data(bytes: exact_out(rt), count: Int(count))
            } }
        }
    }
    package func preparePlan(_ bytes: Data, width: CGFloat, height: CGFloat, token: UInt64 = 0) -> Batch {
        return on {
            let n = write(bytes)
            return read(exact_prepare_plan(rt, token, n, Float(width), Float(height)))
        }
    }
    package func commitPlan() -> Batch { islands(on { replaced(read(exact_commit_plan(rt))) }) }
    /// The owner excludes replies between the final freshness check and every
    /// commit. The durable callback runs on main through the usual T5 door.
    package static func commitTogether(_ runtimes: [Runtime], commit: () -> Bool) -> (batches: [Batch]?, pending: Bool, requests: Bool) {
        let result: (batches: [Batch]?, pending: Bool, requests: Bool) = Owner.shared.sync({
            let checks = runtimes.map { $0.read(exact_check_prepared($0.rt)) }
            guard checks.allSatisfy({ $0.error == nil && !$0.pending }) else {
                return (nil, checks.contains { $0.pending || $0.requests }, checks.contains { $0.requests })
            }
            guard Owner.shared.callMain(commit) else { return (nil, false, false) }
            return (runtimes.map { $0.replaced($0.read(exact_commit_plan($0.rt))) }, false, false)
        }, busy: (nil, false, false))
        guard let batches = result.batches else { return result }
        return (zip(runtimes, batches).map { $0.islands($1) }, false, false)
    }
    /// `letGo`: the dev loop's, past its settle window: requests in flight do not refuse it (LLP 1007 §6).
    package func prepareModule(_ plan: Data, module: ExactModule, token: UInt64 = 0, width: CGFloat, height: CGFloat, letGo: Bool = false) -> Batch {
        return on {
            var payload = plan
            payload.append(module.receipt)
            payload.append(module.bytecode)
            _ = write(payload)
            return read(exact_prepare_module(rt, token, plan.count, module.receipt.count, module.bytecode.count, Float(width), Float(height), letGo ? 1 : 0))
        }
    }
    /// Activates the data source without committing (`exact_prepare_data`); run it on the owner.
    package func prepareData() { on { exact_prepare_data(rt) } }
    package func dataReady() -> Batch { on { read(exact_data_ready(rt)) } }
    package func storeChanged(retryOnly: Bool = false) -> Batch { on { read(exact_store_changed(rt, retryOnly ? 1 : 0)) } }
    package func discardPlan() { on { exact_discard_plan(rt) } }
    /// Gives back the tree's cold storage, after the jobs queued before it
    /// and never waited for: it changes nothing shown, so main does not wait
    /// out a long owner job for it (LLP 1072 T3). A runtime destroyed
    /// meanwhile refuses it by name.
    package func trim() { Owner.shared.post { [rt] in exact_trim(rt) } }

    /// Every queued reply into the runner: the batch of their commits.
    package func pump(now: Double) -> Batch { on { read(exact_pump(rt, now)) } }
    /// Capture native presentation on the caller before parsing replies on the owner.
    package func pumpAsync(now: Double, done: @escaping (RuntimeCompletion) -> Void) {
        var presentation: TopLayerGeometry = ([], nil, nil)
        post(prepare: { presentation = topLayer?() ?? ([], nil, nil) }, done: done) { [self] _ in
            installTopLayer(presentation.frames, modal: presentation.modal, backdrop: presentation.backdrop)
            return read(exact_pump(rt, now))
        }
    }
    package func requestActive(_ ticket: UInt64) -> Bool { on(busy: false) { exact_request_active(rt, ticket) != 0 } }
    package func fulfillSurface(_ ticket: UInt64, kind: UInt32, body: Data = Data(), now: Double) -> Batch {
        return on {
            let n = write(body)
            return read(exact_fulfill_surface(rt, ticket, kind, n, now))
        }
    }
    /// A press, with the modifiers held as a chord prefix (`KeyCodes.held`),
    /// after a pointer's point from the viewport where it had one: its
    /// `MouseEvent`'s `clientX`/`clientY` (LLP 1021 D2). `splitRow`: the row of
    /// a split's list this press is, which the batch carries (`SplitPress`).
    package func press(_ view: UInt32, held: String = "", at client: CGPoint? = nil, splitRow: (row: UInt32, list: UInt32)? = nil, now: Double) -> Batch {
        let line = client.map { "\(Double($0.x)),\(Double($0.y)),\(held)" } ?? held
        return on {
            let press = splitRow.map { row -> SplitPress in
                let writes = exact_press_writes_router(rt, row.row)
                return SplitPress(row: row.row, list: row.list, writesRouter: writes == 2 ? nil : writes == 1)
            }
            var batch = read(exact_dispatch(rt, view, 0 | actMark, write(line), now))
            batch.splitPress = press
            return batch
        }
    }
    /// The pointer over the view (`true`) or gone from it.
    package func hover(_ view: UInt32, over: Bool, now: Double) -> Batch { on { read(exact_dispatch(rt, view, (over ? 2 : 3) | actMark, 0, now)) } }
    package func lookMotion(_ view: UInt32, states: UInt8, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 64 | actMark, write(String(states)), now)) } }
    package func focus(_ view: UInt32, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 4 | actMark, 0, now)) } }
    package func blur(_ view: UInt32, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 5 | actMark, 0, now)) } }
    package func focusEvent(_ view: UInt32, entering: Bool, target: String, related: String?, now: Double) -> Batch {
        let payload = "\(target.utf8.count):\(target)" + (related.map { "1\($0)" } ?? "0")
        return on { read(exact_dispatch(rt, view, (entering ? 46 : 47) | actMark, write(payload), now)) }
    }
    package func contextmenu(_ view: UInt32, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 10 | actMark, 0, now)) } }
    /// DOM's `beforeunload` (36) at a node that hears it (studio diary R17).
    package func beforeunload(_ view: UInt32, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 36 | actMark, 0, now)) } }

    /// `at`: when the input was sampled, on its own timeline carried onto the
    /// clock from where the drag began; the release velocity reads it.
    package func heightDragUpdate(_ token: UInt64, height: Double, now: Double, at: Double) -> Batch {
        return on {
            read(exact_height_drag_update(rt, token, height, now, at))
        }
    }
    package func heightDragRelease(_ token: UInt64, height: Double, now: Double, at: Double) -> Batch {
        return on {
            read(exact_height_drag_release(rt, token, height, now, at))
        }
    }
    package func reorderBegin(_ handle: UInt32, scrollTop: Double, now: Double) -> Batch {
        return on {
            read(exact_reorder_begin(rt, handle, scrollTop, now))
        }
    }
    package func reorderMove(_ token: UInt64, dy: Double, scrollTop: Double, inside: Bool, now: Double) -> Batch {
        return on {
            read(exact_reorder_move(rt, token, dy, scrollTop, inside ? 1 : 0, now))
        }
    }
    package func reorderEnd(_ token: UInt64, drop: Bool, dy: Double, scrollTop: Double, inside: Bool, velocity: Double, now: Double) -> Batch {
        return on {
            read(exact_reorder_end(rt, token, drop ? 1 : 0, dy, scrollTop, inside ? 1 : 0, velocity, now))
        }
    }
    package func hasHold(_ token: UInt64) -> Bool { on(busy: false) { !destroyed && exact_has_hold(rt, token) != 0 } }
    /// A scroller marked `scrollTimeline` (nil: the page) now stands at
    /// `left`, `top`: the scroll and view timelines it drives, presented, to
    /// apply in the scroll's own frame (LLP 1057.003 D5).
    package func timelineScrolled(_ view: UInt32?, left: Double, top: Double) -> Batch {
        on(layout: true) { read(exact_timeline_scrolled(rt, view == nil ? 1 : 0, view ?? 0, left, top)) }
    }
    /// `at`: when the input was sampled, as for a height drag; the clock's
    /// own time when the hold's velocity is never measured.
    package func holdUpdate(_ token: UInt64, x: Double, y: Double, now: Double, at: Double? = nil) -> Batch {
        return on {
            read(exact_hold_update(rt, token, x, y, now, at ?? now))
        }
    }
    /// `measured`: release at the engine's own velocity estimate (LLP 1057.001 §3),
    /// read `at` the release's input time.
    package func holdEnd(_ token: UInt64, cancel: Bool, measured: Bool = false, vx: Double = 0, vy: Double = 0,
                         now: Double, at: Double? = nil) -> Batch {
        return on {
            read(exact_hold_end(rt, token, cancel ? 1 : measured ? 2 : 0, vx, vy, now, at ?? now))
        }
    }
    /// A swipe's action: `swiperight` or `swipeleft`, which the node followed, or `swipe`, the platform's discrete one.
    package func swipe(_ view: UInt32, _ kind: SwipeKind, now: Double) -> Batch { on { read(exact_dispatch(rt, view, kind.rawValue | actMark, 0, now)) } }
    /// The history swipe the Mac tracks (LLP 1115.000 D5.5): its phase,
    /// `back` or `forward`, how far along that way (0 or more), and where
    /// the pointer was as it began, in the viewport.
    package func historySwipe(_ view: UInt32, phase: String, direction: String, amount: Double, client: CGPoint, now: Double) -> Batch {
        on { read(exact_dispatch(rt, view, 60 | actMark, write("\(phase),\(direction),\(amount),\(Double(client.x)),\(Double(client.y))"), now)) }
    }
    package func refresh(_ view: UInt32, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 22 | actMark, 0, now)) } }
    package func pan(_ view: UInt32, dx: Double, dy: Double, now: Double) -> Batch {
        return on {
            read(exact_dispatch(rt, view, 20 | actMark, write("\(dx),\(dy)"), now))
        }
    }
    /// A pan that began ended at (vx, vy) viewport px/s (LLP 1057 §10.6).
    package func panRelease(_ view: UInt32, vx: Double, vy: Double, now: Double) -> Batch {
        on { read(exact_dispatch(rt, view, 28 | actMark, write("\(vx),\(vy)"), now)) }
    }
    /// The pan contact's samples, where the platform measures no velocity:
    /// the engine's tracker (LLP 1057.001 §3), viewport px at `t` seconds.
    package func panSample(first: Bool, x: Double, y: Double, t: Double) { on { () -> Void in _ = exact_pan_sample(rt, first ? 1 : 0, x, y, t) } }
    package func panVelocity(at t: Double) -> (Double, Double) { on(busy: (0, 0)) { (exact_pan_velocity(rt, 0, t), exact_pan_velocity(rt, 1, t)) } }
    /// A scroller (nil: the page) now stands at `left`, `top` (LLP 1051.000
    /// D1). UIKit may leave the latest offset for the owner's next job
    /// when it has no intersection observers. AppKit posts from inside
    /// its scroll synchronizer.
    package func scrolled(_ view: UInt32?, left: Double, top: Double, observing: Bool = true) {
        if holds() { return }
        #if os(iOS) || os(tvOS)
        Owner.shared.noteScroll(ScrollMailbox.Values(lease: completionLease, runtime: rt, view: view ?? 0,
            position: .offset(page: view == nil, left: left, top: top)), observing: observing)
        #else
        Owner.shared.notify { [self] in
            guard !destroyed else { return }
            exact_scrolled(rt, view == nil ? 1 : 0, view ?? 0, left, top)
        }
        #endif
    }
    #if DEBUG
    package private(set) var collectionFeedbackEntries = 0
    #endif
    /// Replace numeric travel facts in the mailbox; no encoding or owner job.
    package func noteCollectionScroll(_ view: UInt32, revision: UInt64, sequence: UInt64, offset: Double) {
        guard !holds() else { return }
        Owner.shared.noteScroll(ScrollMailbox.Values(lease: completionLease, runtime: rt, view: view,
            position: .collection(revision: revision, sequence: sequence, offset: offset)))
    }
    /// A scroll event: left, top, then the scroller's `scrollWidth`,
    /// `scrollHeight`, `clientWidth` and `clientHeight` (`ScrollEvent`, chat F4).
    package func scroll(_ view: UInt32, metrics: [Double], now: Double) -> Batch {
        return on {
            let n = write(metrics.map { "\($0)" }.joined(separator: ","))
            return read(exact_dispatch(rt, view, 13 | actMark, n, now))
        }
    }
    /// A scroll finished (DOM's `scrollend`), after its last `scroll`.
    package func scrollend(_ view: UInt32, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 51 | actMark, 0, now)) } }
    /// A drag of the scroller began (`scrollViewWillBeginDragging`).
    package func scrolldragstart(_ view: UInt32, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 62 | actMark, 0, now)) } }
    /// That drag let go: velocity in points per millisecond, positive as the
    /// offset grows, and the offset the scroll will rest at, when known.
    package func scrolldragend(_ view: UInt32, velocity: CGPoint, target: CGPoint?, now: Double) -> Batch {
        on {
            var text = "\(Double(velocity.x)),\(Double(velocity.y))"
            if let target { text += ",\(Double(target.x)),\(Double(target.y))" }
            return read(exact_dispatch(rt, view, 63 | actMark, write(text), now))
        }
    }
    /// The agent's `tap <list> into <key>` (LLP 1070.000 §5).
    package func intoView(_ view: UInt32, key: String, block: String, inline: String) -> Batch {
        return on {
            let n = write(key + "\n" + block + "\n" + inline)
            return read(exact_into_view(rt, view, n))
        }
    }
    /// What UIKit covers of list `view`'s port at its start and end, on the
    /// owner before the reports after it, not waited for.
    package func listCovered(_ view: UInt32, start: Double, end: Double) {
        Owner.shared.post { [self] in
            guard !destroyed, let covered = CoreExports.listCovered else { return }
            covered(rt, view, start, end)
        }
    }
    /// A build-only report on the owner, not waited for (LLP 1072 §3):
    /// `done` runs on the owner with the decoded batch.
    package func collectionFeedbackAsync(_ bytes: Data, now: Double, done: @escaping (RuntimeCompletion) -> Void) {
        post(done: done) { [self] _ in
            guard let feedback = CoreExports.collectionFeedback else { return Runtime.noFeedback }
            let n = write(bytes)
            #if DEBUG
            self.collectionFeedbackEntries += 1
            #endif
            return read(feedback(rt, n, now))
        }
    }
    /// Count each plan site's work for `perf` from now, if not yet (LLP 1079 D1).
    package func measureWork() { on { _ = exact_measure_work(rt) } }
    /// `calls`, in order, on the owner and not waited for: each batch goes to
    /// `done` there (LLP 1027.007 P1).
    package func later(_ calls: [(Runtime) -> Batch], done: @escaping (RuntimeCompletion) -> Void) {
        post(count: calls.count, done: done) { [self] index in calls[index](self) }
    }
    /// A frame's tick on the owner, not waited for (LLP 1072 §7.1); `frame`
    /// is the display frame it is for (LLP 1003.001 D5), and `presentOnly` as `tick`'s.
    package func tickAsync(now: Double, frame: Double? = nil, capture: UInt64 = 0, measureFrame: Bool = false, presentOnly: Bool = false,
                           done: @escaping (RuntimeCompletion) -> Void) {
        let queued = capture == 0 ? 0 : hostMediaTime()
        post(layout: presentOnly, done: done) { [self] _ in
            let began = capture == 0 ? 0 : hostMediaTime()
            var batch = read(frame.map { exact_tick_at(rt, now, $0) } ?? exact_tick(rt, now)).made(by: .tick)
            if measureFrame || capture != 0 { batch.frameWorkTiming = FrameWorkTiming(capture: capture, frame: frame,
                queued: queued, began: began, finished: capture == 0 ? 0 : hostMediaTime()) }
            return batch
        }
    }
    /// Actual viewport/row observations using the runner's versioned LE wire.
    package func collectionFeedback(_ bytes: Data, now: Double) -> Batch {
        return on {
            guard let feedback = CoreExports.collectionFeedback else { return Runtime.noFeedback }
            let n = write(bytes)
            #if DEBUG
            self.collectionFeedbackEntries += 1
            #endif
            return read(feedback(rt, n, now))
        }
    }
    package func dblclick(_ view: UInt32, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 11 | actMark, 0, now)) } }
    /// `pointerdown` (29), `pointerup` (30) or `pointermove` (31) with its
    /// record (LLP 1005 §3, LLP 1056 §3 stage 3).
    package func pointer(_ view: UInt32, _ kind: PointerKind, _ sample: PointerSample, now: Double) -> Batch {
        on { read(exact_dispatch(rt, view, kind.rawValue | actMark, write(sample.line), now)) }
    }
    /// The clipboard's `copy` (32), `cut` (33) or `paste` (34) with its
    /// plain text; a `contextmenu` (10) with its pointer line, a `wheel`
    /// (37), a `drop` (38), a file drag's `dragenter` (55) or `dragleave` (56), a
    /// paste with files (57), a popover `toggle` (50), or a reporting pinch (67, 68) with theirs (`Event::of_host_kind`);
    /// a person's act's end (`0xFFFF_FFFF`, `Event::ActEnd`) with none, at any view.
    package func clipboard(_ view: UInt32, _ kind: UInt32, _ text: String, now: Double) -> Batch {
        on { read(exact_dispatch(rt, view, kind | actMark, write(text), now)) }
    }
    /// `selectionchange` (35): a `text`'s part of the selection, its source
    /// UTF-16 offsets, rectangle count and coordinates, then its text.
    package func selectionChange(_ view: UInt32, _ text: String, start: Int, end: Int, rects: [CGRect], now: Double) -> Batch {
        let boxes = rects.flatMap { [$0.minX, $0.minY, $0.width, $0.height].map { String(Double($0)) } }
        let payload = ([String(start), String(end), String(rects.count)] + boxes + [text]).joined(separator: ",")
        return on { read(exact_dispatch(rt, view, 35 | actMark, write(payload), now)) }
    }
    package func submit(_ view: UInt32, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 7 | actMark, 0, now)) } }
    package func media(_ view: UInt32, event: String, payload: String, now: Double) -> Batch {
        return on {
            let n = write(event + "\n" + payload)
            return read(exact_dispatch(rt, view, 19 | actMark, n, now))
        }
    }
    package func load(_ view: UInt32, now: Double) -> Batch { on { read(exact_dispatch(rt, view, 8 | actMark, 0, now)) } }
    /// An iframe's `navigate`, `currententrychange`, `navigatesuccess` or
    /// `navigateerror` (58) with its `FrameNavigation` record as JSON (@ref
    /// LLP 1020.002 D2), or its `newwindow` or `download` with theirs (D5).
    package func frameNavigation(_ view: UInt32, event: String, record: String, now: Double) -> Batch {
        on { read(exact_dispatch(rt, view, 58 | actMark, write(event + "\n" + record), now)) }
    }
    package func surfaceRecord(_ name: String, _ json: String?) -> Batch {
        return on {
            let n = write(name + (json.map { "\0" + $0 } ?? ""))
            return read(exact_surface_record(rt, n))
        }
    }
    package func message(_ view: UInt32, _ value: String, now: Double) -> Batch {
        return on {
            let n = write(value)
            return read(exact_dispatch(rt, view, 9 | actMark, n, now))
        }
    }
    /// A key down (kind 6), up (43) or capture (44, #140) at the view: its chord by the
    /// web's key name, then its code and repeat (`KeyPress.payload`).
    package func key(_ view: UInt32, _ payload: String, up: Bool = false, capture: Bool = false, now: Double) -> Batch {
        return on {
            let n = write(payload)
            return read(exact_dispatch(rt, view, (capture ? 44 : up ? 43 : 6) | actMark, n, now))
        }
    }

    package func fieldEvent(_ view: UInt32, _ kind: UInt32, _ payload: String, now: Double) -> Batch {
        on { read(exact_dispatch(rt, view, kind | actMark, write(payload), now)) }
    }
    /// A checkbox's state: `change` when `commit`, else `input`.
    package func checked(_ view: UInt32, _ checked: Bool, commit: Bool, now: Double) -> Batch {
        return on {
            let n = write(checked ? "true" : "false")
            return read(exact_dispatch(rt, view, (commit ? 24 : 25) | actMark, n, now))
        }
    }
    /// A file input's picked files, one tab-separated line each (LLP 1069.002 D3).
    package func picked(_ view: UInt32, _ payload: String, now: Double) -> Batch {
        return on {
            let n = write(payload)
            return read(exact_dispatch(rt, view, 26 | actMark, n, now))
        }
    }
    /// A dialog closed after restoring its focus (LLP 1021).
    package func dialogClose(_ view: UInt32, now: Double) -> Batch {
        on { read(exact_dispatch(rt, view, 49 | actMark, write(""), now)) }
    }
    /// HTML's `cancel`: the person dismissed what `view` opened, a file input's picker (LLP 1069.002 D2), a
    /// dialog by a close request, or a header search by its close button.
    package func cancel(_ view: UInt32, now: Double) -> Batch {
        return on {
            let n = write("")
            return read(exact_dispatch(rt, view, 27 | actMark, n, now))
        }
    }
    /// Shared Markdown selection facts; the editor retains its own range.
    package func selection(_ view: UInt32, json: String, now: Double) -> Batch? {
        if enter() { return nil } // (the Batch barrier's, above)
        return on(busy: nil) {
            guard let data = json.data(using: .utf8),
                  let state = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
                  let formats = state["formats"] as? String,
                  let mixed = state["mixed"] as? Bool,
                  let link = state["link"] as? String,
                  let unavailable = state["unavailable"] as? String else { return nil }
            // The selected atom's source (LLP 1045.000 D3) before the link, which may hold a line break.
            let atom = state["atom"] as? String ?? ""
            let n = write(formats + "\n" + (mixed ? "1" : "0") + "\n" + unavailable + "\n" + atom + "\n" + link)
            return read(exact_dispatch(rt, view, 21 | actMark, n, now))
        }
    }
    // @ref LLP 1038 D8/D11 — Rust owns URL interpretation on every host.
    package func location(of href: String) -> String {
        return on(busy: "") {
            let n = write(href)
            let len = exact_location_of(rt, n)
            return String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self)
        }
    }
    package func protocolLocation(of href: String, protocol name: String, template: String) -> String? {
        return on(busy: nil) {
            let n = write(href + "\0" + name + "\0" + template)
            let len = exact_protocol_location_of(rt, n)
            return len == 0 ? nil : String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self)
        }
    }
    /// Whether `location` names one of the app's declared routes (LLP 1038 §7).
    package func routeMatches(_ location: String) -> Bool {
        return on(busy: false) { exact_route_matches(rt, write(location)) != 0 }
    }
    /// Whether the route table declares one location besides `notfound` (LLP 1115.000 D5.1);
    /// `nil` while the runtime is busy.
    package func routeOneLocation() -> Bool? {
        on(busy: nil) { exact_route_one_location(rt) != 0 }
    }
    /// The location of the visit beneath the route keyed `key` on its stack,
    /// `nil` for a stack's root or a key that names no visit (LLP 1115 D5).
    package func locationBeneath(_ key: String) -> String? {
        guard let id = UInt64(key) else { return nil }
        return on(busy: nil) {
            let len = exact_location_beneath(rt, id)
            return len == 0 ? nil : String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self)
        }
    }
    /// Where the platform's Back goes from the selected visit, `nil` at the stack's root (LLP 1115.000 D5.5).
    package func locationBehind() -> String? {
        on(busy: nil) {
            let len = exact_location_behind(rt)
            return len == 0 ? nil : String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self)
        }
    }
    /// Where the platform's Forward goes, `nil` with nothing ahead (LLP 1115.000 D5.5).
    package func locationAhead() -> String? {
        on(busy: nil) {
            let len = exact_location_ahead(rt)
            return len == 0 ? nil : String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self)
        }
    }
    package func visitLocation(_ key: String) -> String? {
        guard let id = UInt64(key) else { return nil }
        return on(busy: nil) {
            let len = exact_visit_location(rt, id)
            return len == 0 ? nil : String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self)
        }
    }
    package func hostBack(from source: String, to destination: String, now: Double) -> Batch? {
        guard let source = UInt64(source), let destination = UInt64(destination) else { return nil }
        return on { read(exact_host_back_to(rt, source, destination, now)) }
    }
    package func launch(_ location: String) { on { () -> Void in let n = write(location); _ = exact_set_launch_location(rt, n) } }
    package func restoreWindowState(_ archive: [String: String]) {
        guard let state = try? JSONEncoder().encode(archive) else { return }
        on { () -> Void in
            var bytes = Data(launchWindowName.utf8)
            let nameLength = bytes.count
            bytes.append(state)
            _ = write(bytes)
            _ = exact_set_launch_window(rt, nameLength, launchWindowRooted ? 1 : 0, state.count)
        }
    }
    package func launchWindow(_ name: String, rooted: Bool) {
        on { () -> Void in
            launchWindowName = name
            launchWindowRooted = rooted
            let n = write(name)
            _ = exact_set_launch_window(rt, n, rooted ? 1 : 0, 0)
        }
    }
    /// `rtl` nil: the strings table's direction.
    package func launchDirection(rtl: Bool?) { on { () -> Void in _ = exact_set_launch_direction(rt, rtl.map { $0 ? 1 : 0 } ?? 2) } }
    package func naturalText(_ natural: Bool) { on { () -> Void in _ = exact_set_natural_text(rt, natural ? 1 : 0) } }
    package func navigate(_ view: UInt32, _ location: String, now: Double) -> Batch {
        return on {
            let n = write(location)
            return read(exact_dispatch(rt, view, 14 | actMark, n, now))
        }
    }
    /// The platform's own Back from the visit keyed `key` (LLP 1115 D5).
    package func hostBack(_ key: String, now: Double) -> Batch? {
        guard let id = UInt64(key) else { return nil }
        return on { read(exact_host_back(rt, id, now)) }
    }
    package func hostRoot(_ location: String, now: Double) -> Batch {
        on { read(exact_host_root(rt, write(location), now)) }
    }
    package func hostGo(_ location: String, now: Double) -> Batch {
        on { read(exact_host_go(rt, write(location), now)) }
    }
    package func hostForward(_ root: UInt32, now: Double) -> Batch {
        on { read(exact_host_forward(rt, root, now)) }
    }
    /// Build the tab panels `panels`, selecting none (LLP 1075.003 §9.14).
    package func buildTabs(_ panels: [UInt32], now: Double) -> Batch {
        on { read(exact_build_tabs(rt, write(panels.map(String.init).joined(separator: ",")), now)) }
    }
    /// A received share, `{"root", "target", "share", "inbox"?}` (LLP 1133.024 D2–D4).
    package func share(_ json: String, now: Double) -> Batch {
        guard let share = CoreExports.share else { return Runtime.noShare }
        return on { read(share(rt, write(json), now)) }
    }
    /// The files of a share claimed before the boot, once storage is configured.
    package func landShare() -> Batch {
        guard let land = CoreExports.shareLand else { return Runtime.noShare }
        return on { read(land(rt)) }
    }
    /// A package's call of the app's handler (LLP 1133.016 D15 item 1),
    /// `{"extension", "handle", "handler", "args"}`: the runner's answer,
    /// JSON, goes to `reply(ctx, …)` once, now or when the handler's work lands.
    package func invokeModule(_ body: String, reply: ExactInvokeReply, ctx: UnsafeMutableRawPointer?) {
        if Thread.isMainThread { beforeEvent?() }
        let ran = on(busy: false) { () -> Bool in exact_module_invoke(rt, write(body), reply, ctx); return true }
        if !ran {
            let busy = Array("{\"error\":\"InvalidStateError\",\"message\":\"the runtime is busy\"}".utf8)
            busy.withUnsafeBufferPointer { reply(ctx, $0.baseAddress, UInt32($0.count)) }
        }
    }
    package func timerWaits(kinds: UInt32, cutoff: Double, mode: UInt32 = 1) -> Batch {
        on { read(exact_timer_waits(rt, kinds, cutoff, mode)) }
    }
    package func timerWaitsAsync(kinds: UInt32, cutoff: Double, done: @escaping (RuntimeCompletion) -> Void) {
        post(done: done) { [self] _ in read(exact_timer_waits(rt, kinds, cutoff, 1)) }
    }
    package func fireNativeTimer(_ timer: NativeTimerWake, now: Double) -> Batch {
        on { read(exact_fire_native_timer(rt, timer.index, timer.generation, now)) }
    }
    package func fireNativeTimerAsync(_ timer: NativeTimerWake, now: Double, done: @escaping (RuntimeCompletion) -> Void) {
        post(done: done) { [self] _ in read(exact_fire_native_timer(rt, timer.index, timer.generation, now)) }
    }
    package func advance(now: Double, untilRequest: Bool = false) -> Batch { on { read(exact_advance(rt, now, untilRequest ? 1 : 0)).made(by: .advance) } }
    /// The `then`s an agent's input settled, the clock unmoved (LLP 1012 §2).
    package func landThen() -> Batch { on { read(exact_advance(rt, 0, 2)).made(by: .advance) } }
    /// Those `then`s only when one is the earliest work due (LLP 1072.000 §4 B).
    package func landThenFirst() -> Batch { on { read(exact_advance(rt, 0, 3)).made(by: .advance) } }
    /// A timer advance on the owner, not waited for (LLP 1072.000): what is
    /// due by `now`, or with `frame` that display frame's (`frame(now:wall:)`).
    package func advanceAsync(now: Double, frame: Double? = nil, admitted: Bool = false, capture: UInt64 = 0, measureFrame: Bool = false, done: @escaping (RuntimeCompletion) -> Void) {
        let queued = capture == 0 ? 0 : hostMediaTime()
        post(done: done) { [self] _ in
            let began = capture == 0 ? 0 : hostMediaTime()
            var batch = read(frame.map { admitted ? exact_admitted_frame(rt, $0, now) : exact_frame_at(rt, $0, now) } ?? exact_advance(rt, now, 0)).made(by: .advance)
            if measureFrame || capture != 0 { batch.frameWorkTiming = FrameWorkTiming(capture: capture, frame: frame,
                queued: queued, began: began, finished: capture == 0 ? 0 : hostMediaTime()) }
            return batch
        }
    }
    package func frame(now: Double, wall: Double? = nil, admitted: Bool = false) -> Batch { on { read(admitted ? exact_admitted_frame(rt, now, wall ?? now) : wall.map { exact_frame_at(rt, now, $0) } ?? exact_frame(rt, now)).made(by: .advance) } }
    /// Whether motion a commit begins waits for the first presented frame
    /// (LLP 1003.001 D7); off, what waits starts at `at`.
    package func startOnFrame(_ yes: Bool, at: Double) -> Batch { on { read(exact_start_on_frame(rt, yes ? 1 : 0, at)) } }
    package func presentFrames(_ yes: Bool) { on { () -> Void in _ = exact_present_frames(rt, yes ? 1 : 0) } }
    /// The views prepared off screen and not yet revealed (LLP 1072 §3.5):
    /// motion begun on them starts at the first frame after they show.
    package func unshown(_ views: [UInt32]) { on { () -> Void in views.withUnsafeBufferPointer { exact_unshown(rt, $0.baseAddress, UInt32($0.count)) } } }

    package func resize(width: CGFloat, height: CGFloat) -> Batch { on(layout: true) { read(exact_resize(rt, Float(width), Float(height))) } }
    /// A placement root's resolved margins (left, top, right, bottom) and 1 for an authored width, then the resolved minimum width
    /// (LLP 1126.001 WP10); nil when the view is not laid out.
    package func placementBox(_ view: UInt32) -> [CGFloat]? {
        on(busy: nil as [CGFloat]?) {
            let count = exact_placement_box(rt, view)
            let bytes = Data(bytes: exact_out(rt), count: Int(count))
            guard let values = try? JSONSerialization.jsonObject(with: bytes) as? [Double], values.count == 6 else { return nil }
            return values.map { CGFloat($0) }
        }
    }
    package func setTime(epochAtZero: Double, utcOffset: Double) -> Batch { on(layout: true) { read(exact_set_time(rt, epochAtZero, utcOffset)) } }
    package func setLaunchTime(epochAtZero: Double, utcOffset: Double) { on { () -> Void in _ = exact_set_launch_time(rt, epochAtZero, utcOffset) } }
    @discardableResult
    package func setLaunchPlace(locale: String, timeZone: String, seed: UInt64, formatLocale: String = "") -> Batch { on {
        let count = exact_set_launch_place(rt, write(locale + "\0" + timeZone + "\0" + String(seed) + "\0" + formatLocale))
        return count == 0 ? Batch(ops: [], timers: false, motion: false, clock: nil, error: nil) : read(count)
    } }
    package func setPreferences(_ bits: UInt32) -> Batch { on(layout: true) { read(exact_set_preferences(rt, bits)) } }
    package func setPage(_ bits: UInt32) -> Batch { on(layout: true) { read(exact_set_page(rt, bits)) } }
    /// `prefer presented` (LLP 1069.000 D6): held at a value, or nil for the host's own.
    package func preferPresented(_ value: Bool?) -> Batch { on(layout: true) { read(exact_prefer_presented(rt, value.map { $0 ? 1 : 0 } ?? 2)) } }
    /// Whether the running plan reads `onLine`; true when the owner is busy.
    package func readsOnLine() -> Bool { on(busy: true) { exact_reads_on_line(rt) != 0 } }
    package func setRootFontSize(_ px: Double) -> Batch { on(layout: true) { read(exact_set_root_font_size(rt, px)) } }
    /// A live design batch or snapshot frame (LLP 1121 stage 4), applied in place.
    package func designRows(_ frame: String) -> Batch { on { read(exact_design_rows(rt, write(frame))) } }
    /// The design digest the running app runs; nil before boot.
    package func designDigest() -> String? {
        on(busy: nil) {
            let len = exact_design_digest(rt)
            return len == 0 ? nil : String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self)
        }
    }
    package func planDigest() -> String? {
        on(busy: nil) {
            let len = exact_plan_digest(rt)
            return len == 0 ? nil : String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self)
        }
    }
    package func linkActivities() { guard let link = CoreExports.linkActivities else { return }; on { link(rt) } }
    /// Activity snapshots or a send completion from the demand-loaded arm.
    package func activities(_ json: String) -> Batch {
        guard let activities = CoreExports.activities else { return Runtime.noFeedback }
        return on { read(activities(rt, write(json))) }
    }
    /// A MIDI message (LLP 1125 D6–D8): the arm's ports or inputs, or the agent's `prefer midi` and `tap midi`.
    package func midi(_ json: String) -> Batch { on { read(exact_midi(rt, write(json))) } }
    package func preferExtension(_ json: String) -> Batch { on { read(exact_extension(rt, write(json))) } }
    /// A module event the platform reported (LLP 1133.004 D6), heard now.
    package func moduleEvent(_ json: String) -> Batch {
        guard let event = CoreExports.moduleEvent else { return Runtime.noFeedback }
        return on { read(event(rt, write(json))) }
    }
    package func bindExtensions(_ names: [String]) { on { exact_bind_extensions(rt, write(names.joined(separator: "\n"))) } }
    /// A package picture's admission (LLP 1133.019 D11 item 1): nil for a
    /// source of no package's scheme.
    package func picture(_ source: String, count: Bool = true) -> [String: Any]? {
        on(busy: ["error": "NotAllowedError", "message": "busy"]) {
            let len = exact_picture(rt, write(source), count ? 1 : 0)
            guard len > 0 else { return nil }
            let data = Data(bytes: exact_out(rt), count: Int(len))
            return (try? JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? ["error": "NotAllowedError"]
        }
    }
    package func setModes(_ pins: [String: String], check: Bool = false) -> Batch { on { read(exact_set_mode(rt, write((check ? "?" : "") + pins.sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value)" }.joined(separator: ",")))) } }
    package func setDisplayScale(_ scale: Double) -> Batch { on(layout: true) { read(exact_set_display_scale(rt, scale)) } }
    package func setPlace(locale: String, timeZone: String, seed: UInt64, formatLocale: String = "") -> Batch { on(layout: true) { read(exact_set_place(rt, write(locale + "\0" + timeZone + "\0" + String(seed) + "\0" + formatLocale)) ) } }
    package func listIndex(_ view: UInt32, key: String) -> Int? {
        guard let listIndex = CoreExports.listIndex else { return nil }
        return on(busy: nil) {
            let n = write(key)
            let index = listIndex(rt, view, UInt32(n))
            return index == UInt32.max ? nil : Int(index)
        }
    }
    package func listText(_ view: UInt32, first: (String, Int, Int, Bool?)?, last: (String, Int, Int, Bool?)?) -> String {
        guard let listText = CoreExports.listText else { return "" }
        return on(busy: "") {
            let a = first?.0 ?? "", b = last?.0 ?? ""
            let n = write(a + b)
            let len = listText(rt, view, UInt32(a.utf8.count), UInt32(n), UInt32(first?.1 ?? 0), UInt32(first?.2 ?? 0), UInt32(last?.1 ?? 0), UInt32(last?.2 ?? 0), first?.3.map { $0 ? 1 : 0 } ?? UInt32.max, last?.3.map { $0 ? 1 : 0 } ?? UInt32.max)
            return String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self)
        }
    }
    package func insets(top: CGFloat, right: CGFloat, bottom: CGFloat, left: CGFloat) -> Batch { on(layout: true) { read(exact_insets(rt, Float(top), Float(right), Float(bottom), Float(left))) } }
    /// The layout regions' insets (LLP 1123 D10): twenty, or none when every region is the safe area.
    package func regions(_ insets: [CGFloat]?) -> Batch {
        let values = (insets ?? []).map(Float.init)
        return on(layout: true) { read(values.withUnsafeBufferPointer { exact_regions(rt, $0.baseAddress, UInt32($0.count)) }) }
    }
    /// The title-bar area beside the window's controls (Window Controls
    /// Overlay): x, y, width, height, or none, when every `titlebar-area-*` is undefined.
    package func titlebarArea(_ rect: [CGFloat]?) -> Batch {
        let values = (rect ?? []).map(Float.init)
        return on { read(values.withUnsafeBufferPointer { exact_titlebar_area(rt, $0.baseAddress, UInt32($0.count)) }) }
    }
    /// What changed of the view at once (`exact_view`): each part given is
    /// told, the window's size (`.some(nil)` clears it), the safe-area
    /// insets, the layout regions (`.some(nil)` when every region is the
    /// safe area), the viewport, the segments' rects on the grid the
    /// kernel has (a keyboard's) and the software keyboard's overlap
    /// (`exactViewport().keyboardHeight`), with native blocks and placements,
    /// in one batch under one layout.
    package struct ViewChange {
        package var screen: CGSize?? = nil
        package var insets: (top: CGFloat, right: CGFloat, bottom: CGFloat, left: CGFloat)? = nil
        package var regions: [CGFloat]?? = nil
        package var size: CGSize? = nil
        package var segments: [CGRect]? = nil
        package var keyboard: CGFloat? = nil
        /// The window's aspect-fit guide for the first root in the document's space (LLP 1123 D16); `nil` inside to give it back.
        package var aspectFit: CGRect?? = nil
        /// Native block and placement records, as `exact_host_covers` takes them.
        package var blocks = Data()
        package var isEmpty: Bool {
            screen == nil && insets == nil && regions == nil && size == nil && segments == nil && keyboard == nil && aspectFit == nil && blocks.isEmpty
        }
        package init(screen: CGSize?? = nil, insets: (top: CGFloat, right: CGFloat, bottom: CGFloat, left: CGFloat)? = nil,
                     regions: [CGFloat]?? = nil, size: CGSize? = nil) {
            self.screen = screen; self.insets = insets; self.regions = regions; self.size = size
        }
    }
    package func view(_ change: ViewChange) -> Batch {
        let regions = (change.regions ?? nil) ?? []
        var mask: UInt32 = 0
        if change.screen != nil { mask |= 1 }
        if change.insets != nil { mask |= 2 }
        if change.regions != nil { mask |= 4 }
        if change.size != nil { mask |= 8 }
        if change.segments != nil { mask |= 16 }
        if change.keyboard != nil { mask |= 32 }
        if !change.blocks.isEmpty { mask |= 64 }
        if change.aspectFit != nil { mask |= 128 }
        let screen = (change.screen ?? nil) ?? .zero, insets = change.insets ?? (0, 0, 0, 0), size = change.size ?? .zero
        let floats = [screen.width, screen.height, insets.top, insets.right, insets.bottom, insets.left, size.width, size.height]
        let rects = change.segments.map { rects in [UInt32(rects.count)] + rects.flatMap { [$0.minX, $0.minY, $0.width, $0.height].map { Float($0).bitPattern } } } ?? []
        let keyboard = change.keyboard.map { [Float($0).bitPattern] } ?? []
        // With 128, the guide's x, y, width and height; no size gives the root back
        var fit: [UInt32] = []
        if let given = change.aspectFit {
            let rect: CGRect = given ?? .zero
            fit = [rect.minX, rect.minY, rect.width, rect.height].map { Float($0).bitPattern }
        }
        var words: [UInt32] = [mask]
        words += floats.map { Float($0).bitPattern }
        words.append(UInt32(regions.count))
        words += regions.map { Float($0).bitPattern }
        words += rects + keyboard + fit
        var bytes = Data(capacity: words.count * 4)
        for word in words {
            withUnsafeBytes(of: word.littleEndian) { bytes.append(contentsOf: $0) }
        }
        bytes.append(change.blocks)
        return on(layout: true) { read(exact_view(rt, write(bytes))) }
    }

    /// `presentOnly`: the tick only hears the present of the page's first picture, and enters as the page's facts do
    package func tick(now: Double, frame: Double? = nil, presentOnly: Bool = false) -> Batch {
        on(layout: presentOnly) { read(frame.map { exact_tick_at(rt, now, $0) } ?? exact_tick(rt, now)).made(by: .tick) }
    }
    package func scheme(dark: Bool) -> Batch { on(layout: true) { read(exact_scheme(rt, dark ? 1 : 0)) } }
    package func viewScheme(_ view: UInt32, dark: Bool) -> Batch { on(layout: true) { read(exact_view_scheme(rt, view, dark ? 1 : 0)) } }

    /// Host intrinsic sizes (nil clears one), under one layout.
    package func intrinsics(_ sizes: [(UInt32, CGSize?)]) -> Batch {
        HostPhases.shared.count(.intrinsicReports, by: sizes.count)
        HostPhases.shared.count(.intrinsicLayoutRequests)
        return on(layout: true) {
            var bytes = Data(capacity: sizes.count * 12)
            for (view, size) in sizes {
                for word in [view, Float(size?.width ?? 0).bitPattern, Float(size?.height ?? 0).bitPattern] {
                    withUnsafeBytes(of: word.littleEndian) { bytes.append(contentsOf: $0) }
                }
            }
            return read(exact_intrinsics(rt, write(bytes)))
        }
    }

    /// Refresh the runner's delivery facts after an app-level event (LLP 1030 D7).
    package func deliverySync() -> Batch { on { read(exact_delivery_sync(rt)) } }
    /// The returned JSON is copied before the runtime output buffer is reused.
    package func textReady(index: UInt32, generation: UInt32, revision: UInt64) -> Batch {
        return on(layout: true) {
            read(exact_text_ready(rt, index, generation, revision))
        }
    }

    #if EXACT_AGENT
    /// The agent API (LLP 1012): a request in, its reply out — JSON, not a
    /// batch. In development builds only: production asks each operation's
    /// own export (LLP 1047.001 D11).
    package func agent(_ request: String) -> String { ask(exact_agent, request) }
    #endif
    /// A request to `export`, `exact_agent` or one operation's own (LLP
    /// 1047.001 D11), and its reply.
    package func ask(_ export: (ExactRuntime, Int) -> UInt32, _ request: String) -> String {
        return on(busy: Runtime.busyAgent) {
            let n = write(request)
            let len = export(rt, n)
            return String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self)
        }
    }
    /// `ask`, read on the owner after the jobs queued before it and never
    /// waited for (LLP 1072 T3): `answer` runs there with the reply, the
    /// `hostMediaTime` it was read at and the owner's `jobsBegun` then;
    /// the reply is nil for a runtime destroyed or replaced since. The read
    /// begins no work, so it is not counted among the owner's jobs.
    package func askLater(_ export: @escaping (ExactRuntime, Int) -> UInt32, _ request: String,
                          answer: @escaping (_ reply: String?, _ at: Double, _ job: UInt64) -> Void) {
        let lease = completionLease
        Owner.shared.post(counted: false) { [self] in
            let job = Owner.shared.jobsBegun
            guard accepts(lease) else { return answer(nil, hostMediaTime(), job) }
            let len = export(rt, write(request))
            answer(String(decoding: Data(bytes: exact_out(rt), count: Int(len)), as: UTF8.self), hostMediaTime(), job)
        }
    }
    /// A command's ruling (`share`, LLP 1069.003; `saveFile`, LLP 1069.010):
    /// refused, held, or present it.
    package func command(_ request: [String: Any]) -> [String: Any] {
        return on(busy: ["refused": "busy"]) {
            guard let json = try? JSONSerialization.data(withJSONObject: request) else { return ["refused": "unreadable"] }
            let len = exact_command(rt, write(String(decoding: json, as: UTF8.self)))
            let data = Data(bytes: exact_out(rt), count: Int(len))
            return (try? JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? ["refused": "unreadable"]
        }
    }
    /// An auth session's word (LLP 1069.006): `hold` under the agent, or
    /// `done` with the callback URL or a status. The next pump delivers it.
    package func auth(_ request: [String: Any]) {
        on {
            guard let json = try? JSONSerialization.data(withJSONObject: request) else { return }
            _ = exact_auth(rt, write(String(decoding: json, as: UTF8.self)))
        }
    }
    /// How a presence check ended (LLP 1133.010 D13): on the store's
    /// completion path, which carries an unlocked value to its call alone.
    package func presence(_ answer: [String: Any]) {
        on {
            guard let json = try? JSONSerialization.data(withJSONObject: answer) else { return }
            _ = exact_presence(rt, write(String(decoding: json, as: UTF8.self)))
        }
    }
    /// A line for the runner's journal (LLP 1012 §3): what this host refused, and why.
    /// An app module's topic changed (LLP 1024): a notification (T5).
    package func appChanged(_ topic: Data) {
        if Thread.isMainThread { beforeEvent?() }
        let rt = rt
        Owner.shared.notify {
            topic.withUnsafeBytes { exact_app_changed(rt, $0.bindMemory(to: UInt8.self).baseAddress, topic.count) }
        }
    }
    /// Another session of the app announced a topic (LLP 1030.004 D2): a notification.
    package func peerChanged(_ topic: String) {
        let rt = rt, bytes = Array(topic.utf8)
        Owner.shared.notify {
            bytes.withUnsafeBufferPointer { exact_peer_changed(rt, $0.baseAddress, $0.count) }
        }
    }
    /// A notification (LLP 1072 T5): queued to the owner, never waited for,
    /// so a line main journals mid-apply does not wait behind a slice being
    /// built. A later call runs after it; a destroyed runtime refuses it.
    package func log(_ line: String) {
        Owner.shared.notify { [self] in _ = exact_log(rt, write(line)) }
    }
    /// What the host applied of the orientation lock, JSON, and whether its
    /// resolution found a conflict (LLP 1133.029 §8): queued as `log` is.
    package func orientationApplied(_ json: String, conflict: Bool) {
        Owner.shared.notify { [self] in _ = exact_orientation_applied(rt, write(json), conflict ? 1 : 0) }
    }
}

/// The session's orientation lock as the runner tells it (LLP 1133.029 D3).
public struct OrientationRequest: Equatable {
    /// The orientations the holders' types allow, as bits in the Screen
    /// Orientation API's order: portrait-primary 1, portrait-secondary 2,
    /// landscape-primary 4, landscape-secondary 8. 0 when none is held.
    public var types = 0
    /// Whether a holder says `natural`, and `current`.
    public var natural = false, current = false
    /// Each counted holder, `view 12 "current"`, for a line the host journals.
    public var holders: [String] = []
    public init() {}
    init(_ o: [String: BatchValue]) {
        types = Int(o["types"]?.number ?? 0)
        natural = o["natural"] == .bool(true)
        current = o["current"] == .bool(true)
        holders = (o["by"]?.array ?? []).compactMap { pair in
            guard let p = pair.array, p.count == 2, let view = p[0].number, let word = p[1].string else { return nil }
            return "view \(Int(view)) \"\(word)\""
        }
    }
}

/// A navigation root's tabs as the kernel finds them (`Kernel::root_tabs`,
/// LLP 1115.001 D11), the rule every host with a tab bar reads, over the
/// kernel's tree in tree order, as a batch carries them with the ops it
/// applies (host/apple/src/root_tabs.rs).
public struct RootTabs: Equatable {
    public let root: UInt32, tablist: UInt32
    public let footer: UInt32?
    /// The tabs that name a panel, and those panels, in tab order.
    public let tabs: [UInt32], panels: [UInt32]
    /// Whether each panel's tab needs a navigation controller, read from the
    /// plan, so known for a tab not built yet (`Runner::panels_need_navigation`,
    /// LLP 1075.003 §3.7): its panel can hold more than one route, or its
    /// route can show a header, which the platform shows as its navigation
    /// bar. One fixed route with no header is a plain view controller.
    public let navigation: [Bool]
    /// Panels whose first route can request a split, including unopened panels.
    public let possibleSplits: [UInt32]
    /// The app left the bar's placement unsaid, by the web's rule for its
    /// own sidebar (LLP 1116.004 D1.1; `host/web/navigation.js` `placeTabBar`):
    /// read from the kernel's layout rows, which do not cross to the views.
    public let unsaid: Bool
    /// The tablist is covered whole as the batch ends, so the kernel lays it
    /// out as `display: none`, as the boot covers one a tab bar replaces
    /// (host/apple/src/closed.rs); the first install reads it (`adoptBootCover`).
    public let covered: Bool
    /// The element the tablist names as its tab bar's accessory
    /// (`navigationTabAccessory`, LLP 1075.003 §9.17), and why it names none,
    /// for a development build's journal.
    public let accessory: UInt32?, accessoryNote: String?
    /// The rows the author wrote between the panels and the tablist that the tab bar's room moves
    /// above the bar (LLP 1083.000 D4).
    public let rowsAbove: [UInt32]

    public init(root: UInt32, tablist: UInt32, tabs: [UInt32], panels: [UInt32], footer: UInt32? = nil, navigation: [Bool] = [], possibleSplits: [UInt32] = [], unsaid: Bool, covered: Bool = false,
                accessory: UInt32? = nil, accessoryNote: String? = nil, rowsAbove: [UInt32] = []) {
        self.possibleSplits = possibleSplits
        self.rowsAbove = rowsAbove
        (self.footer, self.accessory, self.accessoryNote) = (footer, accessory, accessoryNote)
        (self.root, self.tablist, self.tabs, self.panels, self.navigation, self.unsaid, self.covered) = (root, tablist, tabs, panels, navigation, unsaid, covered)
    }

    init?(_ o: [String: BatchValue]) {
        guard let root = o["root"]?.number, let tablist = o["tablist"]?.number else { return nil }
        let ids = { (key: String) in (o[key]?.array ?? []).compactMap { $0.number.map { UInt32($0) } } }
        self.init(root: UInt32(root), tablist: UInt32(tablist), tabs: ids("tabs"), panels: ids("panels"),
                  footer: o["footer"]?.number.map { UInt32($0) }, navigation: (o["navigation"]?.array ?? []).map { $0 == .bool(true) },
                  possibleSplits: ids("possibleSplits"), unsaid: o["unsaid"] == .bool(true), covered: o["covered"] == .bool(true),
                  accessory: o["accessory"]?.number.map { UInt32($0) }, accessoryNote: o["accessoryNote"]?.string, rowsAbove: ids("rowsAbove"))
    }
}

/// The pointer's three events and their ABI kinds (LLP 1005 §3).
package enum PointerKind: UInt32 { case down = 29, up = 30, move = 31, cancel = 65 }

/// DOM's `PointerEvent`, the subset the runner's record carries (LLP 1056 §3
/// stage 3): the point from the node's content box in its own points, DOM's
/// button bits (AppKit's `pressedMouseButtons` uses the same), 0 to 1 of
/// pressure (DOM's 0.5 while pressed where nothing measures it), the device
/// (`mouse`, `pen`, `touch`), its id (the mouse is 1, as browsers number it),
/// and the point from the viewport, `frame()`'s space (LLP 1094 D11).
package struct PointerSample {
    package var x: Double, y: Double, buttons: Int, pressure: Double, type: String, id: Int
    package var clientX: Double, clientY: Double
    /// The modifiers held, a chord prefix (`KeyCodes.held`): a `MouseEvent`'s.
    package var held = ""
    /// The button that went down or came up, DOM's number (UI Events): 0
    /// primary or a contact, 1 auxiliary, 2 secondary, 3 back, 4 forward;
    /// -1 on a move.
    package var button = 0
    package var line: String { "\(x),\(y),\(button),\(buttons),\(min(1, max(0, pressure))),\(type),\(id),\(clientX),\(clientY),\(held)" }
    package init(x: Double, y: Double, buttons: Int, pressure: Double, type: String, id: Int, clientX: Double, clientY: Double, held: String = "", button: Int = 0) {
        self.x = x; self.y = y; self.buttons = buttons; self.pressure = pressure; self.type = type; self.id = id
        self.clientX = clientX; self.clientY = clientY; self.held = held; self.button = button
    }
}

/// A batch's place in the order of production (`Batch.sequence`). The owner
/// numbers what it makes; main numbers a batch the host made itself.
package final class BatchSequence: @unchecked Sendable {
    private let lock = NSLock()
    private var last: UInt64 = 0
    package func next() -> UInt64 { lock.withLock { last += 1; return last } }
    /// The newest number given, zero before the first.
    package var newest: UInt64 { lock.withLock { last } }
}
