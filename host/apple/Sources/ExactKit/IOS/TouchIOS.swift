// Real touches under the agent (LLP 1080.000): the touch runner taps the
// device's screen through XCTest, and the app reports two things the driver
// cannot see from outside. `aim` resolves a target to a point in the scene's
// coordinate space, refusing by name, and changes nothing (D4). The dispatch
// log records each touch the window dispatched, after UIKit dispatched it
// (D5): window dispatch only — never a recognizer's outcome, a cancellation
// or a handled press, which `state` and `tree` answer — and beside it which
// touches down have reached the view they landed on (`reached`).
#if os(iOS) || os(tvOS)
import UIKit

/// The app's window: an ordinary `UIWindow` that, under the agent or
/// `--live` only, logs the touches it dispatched.
public final class ExactWindow: UIWindow {
    public override func sendEvent(_ event: UIEvent) {
        ExactApp.shared.replacements.receive(event)
        // Read before UIKit delivers the event: which lifts lost the view their touch began on (`TouchLog.viewGone`),
        // and when the window had the event, on the mach clock of `UITouch.timestamp`
        #if EXACT_AGENT
        let gone = TouchLog.recording && event.type == .touches ? TouchLog.viewGone(event) : []
        let dispatched = TouchLog.recording ? CACurrentMediaTime() : 0
        #endif
        // Inspect mode takes every touch and press (InspectIOS.swift), and
        // knows the touches down when it begins. (It reached this window,
        // so the agent's touch log still has it.)
        #if EXACT_INSPECT && os(iOS)
        InspectHost.see(event)
        if Inspect.on || InspectHost.owning, InspectHost.take(event, in: self) {
            #if EXACT_AGENT
            if TouchLog.recording, event.type == .touches { TouchLog.record(event, in: self, gone: gone, dispatched: dispatched) }
            #endif
            return
        }
        #endif
        // A contact going down, a native control's included, ends the live
        // press's focus handoff of the session it lands in before anything
        // hears it (PressHandoffIOS); one landing in none, every session's.
        for touch in event.allTouches ?? [] where event.type == .touches && touch.phase == .began {
            let sessions = ExactApp.shared.sessions
            let owners = touch.view.map { view in sessions.filter { $0.presenter.mounts(view) } } ?? []
            for session in owners.isEmpty ? sessions : owners { session.presenter.supersedePress() }
            HeldState.input(at: touch.view) // a contact on a held node, or in it, lets its hold go (HeldState.swift)
        }
        // An input a control takes inside this dispatch happened at the event
        // (NavigationMarks.inputHappened), a native control's included.
        let marks = NavigationMarks.shared, outer = marks.dispatching
        if event.type == .touches || event.type == .presses { marks.dispatching = event.timestamp }
        defer { marks.dispatching = outer }
        // The person's acts the event's dispatch makes (LLP 1123 D6), which tvOS has none of yet
        #if os(iOS)
        WindowActs.dispatching(event) { super.sendEvent(event) }
        #else
        super.sendEvent(event)
        #endif
        #if EXACT_AGENT
        if TouchLog.recording, event.type == .touches { TouchLog.record(event, in: self, gone: gone, dispatched: dispatched) }
        #endif
    }
}

/// A row given to a menu UIKit shows: its node, and the label UIKit's row
/// reads (its title, then its subtitle after a comma).
struct GivenRow {
    let row: UInt32, incarnation: UInt64, label: String
    init(_ node: NodeView, title: String, subtitle: String?) {
        row = node.id; incarnation = node.incarnation
        label = subtitle.map { $0.isEmpty ? title : "\(title), \($0)" } ?? title
    }
}

/// Why a finger cannot aim at what UIKit shows for a node.
struct AimRefusal: Error { let why: String }

/// The last 256 touch dispatches, in order. A touch is a small integer from
/// the first time its `UITouch` is seen until it ends.
#if EXACT_AGENT
enum TouchLog {
    nonisolated(unsafe) static var entries: [[String: Any]] = []
    nonisolated(unsafe) static var seq = 0
    nonisolated(unsafe) static var dropped = 0
    nonisolated(unsafe) static var ids: [ObjectIdentifier: Int] = [:]
    nonisolated(unsafe) static var nextTouch = 1
    /// The touches down whose view's `touchesBegan` has had them, for the
    /// views that say so (a node, a native button: `reports`). UIKit hands a
    /// touch to its view after the window dispatched it, in a scroll view
    /// only once `delaysContentTouches` lets it go (about 150 ms), and a
    /// read inside a held touch waits for that (`touches.mjs`).
    nonisolated(unsafe) static var reached: Set<Int> = []
    static let capacity = 256
    /// Whether the window logs touches: under the agent or `--live`, and while an attached session holds the input
    /// grant (LLP 1012.000 D3), whose touches the touch runner plays and the log checks.
    nonisolated(unsafe) static var attached = false
    /// The attached session, which no driver routes (`Agent.routes`): a touch in it is in it.
    nonisolated(unsafe) static weak var attachedSession: ExactSession?
    static var recording: Bool { ExactEnv.agentCarried || attached }
    /// The touches down in the window's last touch event.
    nonisolated(unsafe) static var down = 0
    /// Whether a touch is down in the window now: a person's, while no runner gesture is in flight. A touch a system
    /// gesture cancels never reaches the window as cancelled, so one can be counted down until the next touch: input
    /// is then refused until the person touches the app again, never let through under a resting finger.
    static var touching: Bool { down > 0 }
    /// The entries go; their numbering goes on, so a reader's cursor still means what it did.
    static func forget() { entries.removeAll() }
    /// The touches down that began on a view (`viewGone`), held weakly: a cancelled touch never lifts here
    nonisolated(unsafe) static let viewed = NSHashTable<UITouch>.weakObjects()

    /// The lifts in `event` whose touch began on a view and has none now, read before the window delivers the event:
    /// the view left the window first (a list cell's detail button UIKit rebuilds while it loads its accessibility), so
    /// it never has the lift. A view UIKit removes as it handles a lift (a switch's lens) still has the touch then, and a
    /// touch a system recognizer takes has no view from the start.
    static func viewGone(_ event: UIEvent) -> Set<UITouch> {
        var gone: Set<UITouch> = []
        for touch in event.allTouches ?? [] {
            if touch.phase == .began, touch.view != nil {
                viewed.add(touch)
            } else if touch.phase == .ended, viewed.contains(touch) {
                viewed.remove(touch)
                if touch.view == nil { gone.insert(touch) }
            }
        }
        return gone
    }

    /// Outside a scroll view a view's `touchesBegan` runs inside the
    /// window's `sendEvent`, before `record` sees the touch: either names it.
    static func reach(_ touches: Set<UITouch>) {
        for touch in touches { reached.insert(number(touch)) }
    }

    private static func number(_ touch: UITouch) -> Int {
        let key = ObjectIdentifier(touch)
        if let id = ids[key] { return id }
        defer { nextTouch += 1 }
        ids[key] = nextTouch
        return nextTouch
    }

    static func record(_ event: UIEvent, in window: UIWindow, gone: Set<UITouch>, dispatched: TimeInterval) {
        down = (event.allTouches ?? []).filter { $0.phase != .ended && $0.phase != .cancelled }.count
        for touch in event.allTouches ?? [] {
            let phase: String
            switch touch.phase {
            case .began: phase = "began"
            case .moved: phase = "moved"
            case .ended: phase = "ended"
            default: continue // stationary, and cancelled, which reaches views and not this window
            }
            let key = ObjectIdentifier(touch)
            let id = number(touch)
            if phase == "ended" { ids[key] = nil; reached.remove(id) }
            let p = touch.location(in: window)
            seq += 1
            var entry: [String: Any] = ["seq": seq, "touch": id, "phase": phase, "t": touch.timestamp,
                                        "at": [InspectionValue.r2(p.x), InspectionValue.r2(p.y)], "type": touch.type == .direct ? "direct" : "\(touch.type.rawValue)"]
            // A touch a system recognizer takes (iOS 26's tab bar selects with
            // one on the window) has no view: where the window's hit test put it.
            let hitView = touch.view ?? window.hitTest(p, with: nil)
            for (key, value) in landing(hitView) { entry[key] = value }
            if gone.contains(touch) { entry["viewGone"] = true }
            // When the window had a touch down. One it had only after the finger lifted comes with its lift, which a
            // list cell's `UISwitch` takes as no tap
            if phase == "began" {
                entry["dispatched"] = dispatched
                PartLanding.view = hitView
                PartLanding.point = p
                PartLanding.delivered = true
            }
            entries.append(entry)
            if entries.count > capacity { entries.removeFirst(); dropped += 1 }
        }
    }

    /// Where a touch's view sits: its session and that session's generation,
    /// the Exact node it is in, or the UIKit class it hit.
    static func landing(_ view: UIView?) -> [String: Any] {
        var out: [String: Any] = ["view": view.map { String(describing: type(of: $0)) } ?? NSNull()]
        var at = view
        while let v = at, !(v is NodeView) { at = v.superview }
        out["node"] = (at as? NodeView).map { Int($0.id) } ?? NSNull()
        // Whether the view says when the touch reaches it (`reach`).
        out["reports"] = view is NodeView || view is NativeButtonIOS
        // In a grouped list's cell, which row and which part of it: the
        // node alone is the list's for every row (LLP 1084).
        if let projected = GroupedListsLink.part?(view) { out["projected"] = projected }
        if let v = view {
            for (label, session) in Agent.routes where Agent.shows(session, v) {
                out["session"] = label
                out["generation"] = session.generation
                break
            }
            if out["session"] == nil, let session = attachedSession, Agent.shows(session, v) {
                out["session"] = session.label
                out["generation"] = session.generation
            }
        }
        return out
    }

    /// `{"op":"tap","log":S}`: the entries after `S`, at most 32.
    static func read(after s: Int) -> [String: Any] {
        let oldest = entries.first.map { $0["seq"] as! Int } ?? seq + 1
        let after = entries.filter { ($0["seq"] as! Int) > s }
        // `lost`: entries after `s` fell out of the ring before this read.
        return ["now": CACurrentMediaTime(), "log": Array(after.prefix(32)), "next": seq, "dropped": dropped, "reached": reached.sorted(),
                "lost": s + 1 < oldest, "truncated": after.count > 32]
    }
}

extension Agent {
    /// Why a real touch on `v` would not test what a person's app does, or
    /// nil: under the agent the host substitutes some presentations, and
    /// their taps run through activation (LLP 1080.000 D7, stage 3).
    func substituted(_ v: NodeView) -> String? {
        if presenter.menus.ownsConfirmationNode(v) { return "is a confirmation's action (UIKit's alert)" }
        if presenter.swipeActions.ownsAction(v.id) { return "is a native swipe action" }
        if presenter.menus.agentPainted(v) { return "goes through the agent's painted popovers" }
        // Under `--chrome platform` UIKit's bars draw these: a finger aims
        // at a node, and the node is not where the bar item is.
        let shown = ExactEnv.authoredChrome ? "the agent shows in place of" : "drawn by (--chrome platform; tap it without --touch platform)"
        return presenter.navigation.drawnByBar(v, shown: shown)
    }

    /// `view` and the Exact nodes enclosing it, innermost first.
    static func enclosing(_ view: UIView?) -> [NodeView] {
        var out: [NodeView] = [], at = view
        while let v = at { if let node = v as? NodeView { out.append(node) }; at = v.superview }
        return out
    }

    /// The scene's interface orientation, by UIKit's name for it.
    static func orientation(_ scene: UIWindowScene?) -> String {
        #if os(tvOS)
        // tvOS has no interface orientation.
        return "unknown"
        #else
        switch scene?.effectiveGeometry.interfaceOrientation {
        case .portrait: return "portrait"
        case .portraitUpsideDown: return "portraitUpsideDown"
        case .landscapeLeft: return "landscapeLeft"
        case .landscapeRight: return "landscapeRight"
        default: return "unknown"
        }
        #endif
    }

    /// The private touch forms of `tap` (LLP 1080.000 D4/D5), or nil.
    func touchForm(_ req: [String: Any]) -> [String: Any]? {
        if let s = req["log"] as? Int { return TouchLog.read(after: s) }
        guard req["aim"] != nil else { return nil }
        return aim(req)
    }

    /// Where a finger aimed at `id` lands, in the scene's coordinate space,
    /// or why it may not: the refusals `tap` makes, computed with nothing
    /// pressed, focused or opened.
    func aim(_ req: [String: Any]) -> [String: Any] {
        if presenter.navigation.holdsAgentTargets { return ["error": "Tap is held by a UIKit transition. Run clock settle first."] }
        settleForPress()
        if presenter.navigation.holdsAgentTargets { return ["error": "Tap is held by a UIKit transition. Run clock settle first."] }
        let flat = flatBoxForRequest(req)
        guard let v = view(req) ?? flat?.host, let win = v.window else { return miss(req) }
        if v.placedAncestor?.placementHidden == true { return ["error": "tap #\(v.id): placed child is hidden"] }
        // Said before where it sits: until a swipe reveals it, its node is
        // past the row's edge (splitter rough 12).
        if presenter.swipeActions.ownsAction(v.id) {
            return ["error": "unsupported: tap #\(v.id) is a native swipe action: a finger swipes its row (`tap <row> drag -<width> 0`; a full swipe performs the first trailing action), and without --touch platform `tap` performs it"]
        }
        let scene = win.windowScene
        if let refusal = Agent.frontRefusal(win) { return ["error": "tap #\(v.id): \(refusal)"] }
        // A row of a menu UIKit shows (native presentation): the finger
        // aims at UIKit's row, never at the hidden node.
        if let (pop, row) = presenter.menus.nativeRow(v) {
            guard let space = scene?.coordinateSpace else { return ["error": "tap #\(v.id): no scene"] }
            let box: CGRect
            switch shownRow(row, of: pop, in: win) {
            case .failure(let refusal): return ["error": "tap #\(v.id): \(refusal.why)"]
            case .success(let shown): box = shown
            }
            let p = CGPoint(x: box.midX, y: box.midY), vp = presenter.viewport, q = vp.convert(p, from: nil)
            let label = presenter.menus.given[pop.id]?.first { $0.row == row.id }?.label ?? ""
            return aimed(v, at: p, local: CGPoint(x: q.x - vp.pageOrigin.x, y: q.y - vp.pageOrigin.y), in: win, space: space,
                         hit: nil, native: ["kind": "menuItem", "label": label, "row": Int(row.id)])
        }
        // A button of the alert or action sheet UIKit presents: its button there.
        if let shown = presenter.menus.shownAction(v) {
            guard let space = scene?.coordinateSpace else { return ["error": "tap #\(v.id): no scene"] }
            let box: CGRect, title: String
            switch shown.flatMap({ shown in Agent.shownButton(shown.action, of: shown.alert, in: win).map { ($0, shown.title) } }) {
            case .failure(let refusal): return ["error": "tap #\(v.id): \(refusal.why)"]
            case .success(let found): (box, title) = found
            }
            let p = CGPoint(x: box.midX, y: box.midY), vp = presenter.viewport, q = vp.convert(p, from: nil)
            return aimed(v, at: p, local: CGPoint(x: q.x - vp.pageOrigin.x, y: q.y - vp.pageOrigin.y), in: win, space: space,
                         hit: nil, native: ["kind": "alertAction", "label": title])
        }
        // The point: the request's, else the middle of the target — of a
        // visible shaped fragment for an inline id, as `tap` aims.
        var at = req
        if let offset = req["aim"] as? [String: Any] {
            // A point that is present must be one: never the middle in its place.
            for k in ["x", "y"] where offset[k] != nil {
                guard let n = offset[k] as? Double, n.isFinite else { return ["error": "tap #\(v.id): the aim's \(k) must be a finite number"] }
            }
            at["x"] = offset["x"]; at["y"] = offset["y"]
            // A point in the target (`tap <target> at <x> <y>`), from its top left.
            if let point = offset["at"] {
                guard let pair = point as? [Double], pair.count == 2, pair.allSatisfy(\.isFinite) else { return ["error": "tap #\(v.id): the aim's at must be two finite numbers"] }
                at["at"] = pair
            }
        }
        // A plain tap's aim: the target's own press (`AgentAddressedTap.swift`).
        let press = (req["aim"] as? [String: Any])?["press"] as? Bool == true
        if press, at["at"] == nil, at["x"] == nil, at["y"] == nil, let refusal = inertDialogTap(req) { return refusal }
        // A row a grouped list draws, or its toggle's or detail button's
        // control (LLP 1084 D5): the finger aims at UIKit's cell or
        // accessory, never the hidden authored node beneath it.
        var target: UIView = flat?.host.container ?? v, port: UIScrollView?, region = flat?.rect
        if flat == nil {
            switch presenter.groupedLists?.shown(v) {
            case .refused(let why): return ["error": "tap #\(v.id): \(why)"]
            case .view(let drawn, let list): target = drawn; port = list
            case nil: break
            }
        }
        // A segment or a header button's bar item UIKit draws in its place
        // (r5 weather, mood journal): there. A search field collapsed into
        // its bar button is reached as a finger reaches it, through the button.
        var barred = false, inBar = false
        if flat == nil, target === v, let place = drawnPlace(v) {
            switch place {
            case .failure(let refusal): return ["error": "tap #\(v.id): \(refusal.why)"]
            case .success(let drawn): target = drawn.view; region = drawn.region; barred = drawn.barred; inBar = drawn.inBar
            }
        }
        if flat == nil, target === v, let field = presenter.navigation.drawnSearch(v) {
            guard field.window === win, !field.isHidden, field.bounds.width > 0, field.bounds.height > 0 else {
                return ["error": "tap #\(v.id): UIKit's search field is not shown; scroll to the top and `clock settle` first"]
            }
            target = field; barred = true
        }
        #if os(iOS)
        // A header's pressable group the bar's title stands for: the title.
        if flat == nil, target === v, let title = presenter.navigation.titleSurface(for: v) { target = title; barred = true }
        #endif
        // A tab a tab bar shows, UIKit's or the one its tablist is drawn as: its item there.
        if flat == nil, target === v, let item = tabItem(v, forPress: true) {
            switch item {
            case .failure(let refusal): return ["error": "tap #\(v.id): \(refusal.why)"]
            case .success(let control): target = control; region = control.bounds; barred = true
            }
        }
        let drawnBox = flat == nil && target === v ? nil : box(target, region: region)
        // A point from the top left of what is drawn: UIKit's cell for a row a list draws.
        if let pair = at["at"] as? [Double] {
            let whole = drawnBox ?? box(v)
            guard pair[0] >= 0, pair[1] >= 0, pair[0] < whole.width, pair[1] < whole.height else { return ["error": "tap #\(v.id) at: (\(pair[0]), \(pair[1])) is outside its \(InspectionValue.r2(whole.width))×\(InspectionValue.r2(whole.height)) box"] }
        }
        guard var local = tapPoint(at, node: v, drawn: drawnBox) else {
            return ["error": "tap #\(req["id"] ?? v.id): no visible text fragment; scroll it into view first"]
        }
        let vp = presenter.viewport
        var p = vp.convert(CGPoint(x: local.x + vp.pageOrigin.x, y: local.y + vp.pageOrigin.y), to: nil)
        awaitAppOverlay(at: p, in: win)
        var seen = win.hitTest(p, with: nil)
        if !presenter.reach(of: v).contains(local) || seen == nil {
            return ["error": "tap #\(v.id): the point is outside the viewport; scroll it into view first"]
        }
        #if os(iOS) && EXACT_INSPECT
        // UIKit's backdrop takes an outside touch to dismiss its context menu.
        // Only an explicit point may address it; a named press still means that node.
        if at["at"] != nil || at["x"] != nil || at["y"] != nil,
           let owner = presenter.menus.context.open, owner.toggled, owner.source?.window === win,
           let backdrop = seen, NSStringFromClass(Swift.type(of: backdrop)) == "_UIContextMenuPlatterTransitionView",
           let space = scene?.coordinateSpace {
            if let why = obscured(backdrop, at: p, hit: backdrop) { return ["error": "tap #\(v.id): \(why)"] }
            return aimed(v, at: p, local: local, in: win, space: space, hit: nil,
                         native: ["kind": "contextMenuDismissal", "label": "Dismiss context menu"])
        }
        #endif
        if let why = obscured(target, at: p, hit: seen!, barItem: inBar, request: at)
            ?? flat.flatMap({ flatObscured($0, at: p, hit: seen!) }) { return ["error": "tap #\(v.id): \(why)"] }
        // Named, it presses what it names, as the activation's tap does.
        var avoided: PressReach?
        if let flat, press, at["at"] == nil, let refusal = flatAddressed(flat, at: p, in: win) { return refusal }
        if flat == nil, press, target === v, at["at"] == nil, (req["id"] as? Int).map({ presenter.inlineText(UInt32($0)) == nil }) == true {
            switch addressedPoint(v, box: v.tapBox(box(v)), in: win) {
            case .refused(let refusal): return refusal.reply
            case .at(let q, let middle):
                if let middle {
                    avoided = middle
                    local = q
                    p = vp.convert(CGPoint(x: q.x + vp.pageOrigin.x, y: q.y + vp.pageOrigin.y), to: nil)
                    seen = win.hitTest(p, with: nil)
                }
            }
        }
        // What a list draws is hit itself, in the list's port: never an
        // ancestor beside a clipped cell, which the landing check would pass.
        if let port {
            guard port.convert(port.bounds, to: nil).contains(p) else {
                return ["error": "tap #\(v.id): the point is outside the list's port; scroll it into view first"]
            }
            guard seen === target || seen!.isDescendant(of: target) else {
                return ["error": "tap #\(v.id): \(Agent.covers(seen!))"]
            }
        }
        // Stage 3's boundary, over the target, every node enclosing it (an
        // invoker around a label) and every node enclosing what the finger
        // would hit.
        for node in (barred ? [] : Agent.enclosing(v)) + Agent.enclosing(seen) {
            if let why = substituted(node) {
                return ["error": "unsupported: tap #\(v.id)\(node === v ? "" : " (through node #\(node.id))") \(why); native presentation under a real touch lands at LLP 1080.000 stage 3"]
            }
        }
        guard let space = scene?.coordinateSpace else { return ["error": "tap #\(v.id): no scene"] }
        return aimed(v, at: p, local: local, in: win, space: space, hit: seen, avoided: avoided, node: flat?.id)
    }

    /// The aim's reply: the window point `p` in the scene's space (`local`
    /// in the viewport's), and where the dispatch log must see it land: the
    /// Exact node `seen` is in, or no node for UIKit's own row (`native`).
    private func aimed(_ v: NodeView, at p: CGPoint, local: CGPoint, in win: UIWindow, space: UICoordinateSpace, hit seen: UIView?,
                       avoided: PressReach? = nil, native: [String: Any]? = nil, node: UInt32? = nil) -> [String: Any] {
        let vp = presenter.viewport, s = win.convert(p, to: space), fixed = win.convert(p, to: win.screen.fixedCoordinateSpace)
        let origin = vp.convert(vp.pageOrigin, to: space)
        var aim: [String: Any] = [
            "seq": TouchLog.seq, "session": session.label, "generation": session.generation,
            "orientation": Agent.orientation(win.windowScene),
            "screen": ["w": InspectionValue.r2(space.bounds.width), "h": InspectionValue.r2(space.bounds.height), "x": InspectionValue.r2(origin.x), "y": InspectionValue.r2(origin.y)],
            "point": [InspectionValue.r2(s.x), InspectionValue.r2(s.y)], "node": Int(node ?? v.id),
            "fixed": [InspectionValue.r2(fixed.x), InspectionValue.r2(fixed.y)], // the screen's portrait space, where XCTest's synthesizer presses (touches.swift)
            // The size of the window's screen, by which the touch runner finds its display on a device with more than one
            "display": [InspectionValue.r2(win.screen.bounds.width), InspectionValue.r2(win.screen.bounds.height)],
            // A window point's unit steps right and down in that space, by which a drag's end is found there
            "fixedAxes": [CGPoint(x: p.x + 1, y: p.y), CGPoint(x: p.x, y: p.y + 1)].map { step in
                let f = win.convert(step, to: win.screen.fixedCoordinateSpace)
                return [InspectionValue.r2(f.x - fixed.x), InspectionValue.r2(f.y - fixed.y)]
            },
            "at": [InspectionValue.r2(local.x), InspectionValue.r2(local.y)], // the viewport point, as `tap` replies it
            "window": [InspectionValue.r2(p.x), InspectionValue.r2(p.y)], // the window point, as the dispatch log records touches
            "viewport": [InspectionValue.r2(vp.pageSize.width), InspectionValue.r2(vp.pageSize.height)],
            "safeArea": ["bottom": InspectionValue.r2(win.safeAreaInsets.bottom)],
            "keyboard": keyboardBox().map { [$0.minX, $0.minY, $0.width, $0.height].map(InspectionValue.r2) } ?? NSNull(),
            // The Exact node the window's hit test finds there: where the dispatch log must see the touch land.
            "hit": TouchLog.landing(seen)["node"] ?? NSNull(),
            // In a grouped list, the row and part it must land on too.
            "projected": TouchLog.landing(seen)["projected"] ?? NSNull(),
            // Its middle reaches a control inside it: aimed beside it.
            "avoided": avoided.map { ["pressing": $0.pressing ?? NSNull(), "what": $0.described] as [String: Any] } ?? NSNull(),
        ]
        if let native { aim["native"] = native }
        return ["aim": aim]
    }

    /// The software keyboard's box in the viewport's space while it shows
    /// (`state.keyboard.visible`), nil otherwise. With `interactive-widget="resizes-content"`
    /// it lies below the viewport; `into keyboard` needs it up at the press.
    func keyboardBox() -> CGRect? {
        #if os(iOS)
        guard let container = presenter.keyboardContainer, presenter.keyboardGuideTop(in: container) != nil else { return nil }
        let vp = presenter.viewport, r = container.convert(container.keyboardLayoutGuide.layoutFrame, to: vp)
        return r.offsetBy(dx: -vp.pageOrigin.x, dy: -vp.pageOrigin.y)
        #else
        return nil
        #endif
    }

    /// Where UIKit shows `row` of the menu it presents for `pop`, or why a
    /// finger cannot pick it. UIKit puts no identifier on the element it
    /// shows for an action, so the row is found by its popover and place:
    /// `pop` must be the menu UIKit was last given to present, or one of its
    /// submenus (`MenuHost.presentedMenu`), and its rows (`MenuHost.given`) must
    /// read as a run of the rows shown (in a menu that scrolls, the rows it
    /// shows as one slice of them), passing over the titles it was given as
    /// headers (`givenHeaders`), forward or, in a menu UIKit shows last
    /// row first, reversed; the row is the one at its place there, which
    /// every such reading must agree on. A row of another popover, however
    /// alike its rows read, is refused, and so is a row another popover of
    /// the presented menu also reads as its own (in either order), a menu
    /// shown twice, and a row scrolled out of its menu.
    func shownRow(_ row: NodeView, of pop: NodeView, in window: UIWindow) -> Result<CGRect, AimRefusal> {
        let menus = presenter.menus, name = Agent.popoverName(pop)
        guard let given = menus.given[pop.id], menus.presentedMenu[pop.id] == pop.incarnation,
              let place = given.firstIndex(where: { $0.row == row.id && $0.incarnation == row.incarnation }) else {
            let shown = menus.presentedMenu.keys.sorted().first.flatMap { presenter.views[$0] }.map { " (UIKit was last given \(Agent.popoverName($0))'s)" } ?? ""
            return .failure(AimRefusal(why: "it is a row of the menu of \(name), which is not the menu UIKit shows\(shown): tap its invoker first"))
        }
        let labels = given.map(\.label), headers = menus.givenHeaders[pop.id] ?? []
        if let twin = menus.presentedMenu.keys.sorted().first(where: { $0 != pop.id && menus.given[$0]?.map(\.label) == labels }) {
            return .failure(AimRefusal(why: "\(name) and popover #\(twin) are both in the menu UIKit shows and read the same; give their rows different titles"))
        }
        // Every reading of the rows shown as this menu's (`MenuReadings`):
        // a menu that reads the same both ways has two, which must agree on
        // the row.
        let groups = Agent.menuGroups(in: window)
        let readings = groups.map { MenuReadings(of: labels, in: $0, passing: headers) }
        guard readings.contains(where: \.shown) else {
            return .failure(AimRefusal(why: "the menu of \(name) does not show its rows: tap its invoker first, then `clock settle`"))
        }
        // Where the readings put the row, each once; nil where a slice leaves it out.
        var boxes: [CGRect?] = []
        for reading in readings {
            for box in reading.boxes(at: place) where !boxes.contains(where: { $0 == box }) { boxes.append(box) }
        }
        if boxes.allSatisfy({ $0 == nil }) {
            return .failure(AimRefusal(why: "its row is scrolled out of the menu of \(name), and the agent's finger picks only rows the menu shows: drive it without --touch platform, where `tap` opens the menu painted"))
        }
        guard boxes.count == 1, let box = boxes[0] else {
            return .failure(AimRefusal(why: "\(boxes.count) places UIKit shows read as the menu of \(name) (another menu, a scrolled slice whose rows repeat, or rows that read the same reversed); close the others first, or drive it without --touch platform"))
        }
        // UIKit records a menu's submenus when it builds it, and a submenu
        // not shown can read some of the rows shown, either way round
        // (`Delete, More` and its `More, Delete`): whose row the one aimed
        // at is cannot be told from the labels, so it is not picked.
        if let other = menus.presentedMenu.keys.sorted().first(where: { id in
            guard id != pop.id, let theirs = menus.given[id]?.map(\.label), !theirs.isEmpty else { return false }
            return groups.contains { MenuReadings(of: theirs, in: $0, passing: menus.givenHeaders[id] ?? []).read.contains(box) }
        }) {
            return .failure(AimRefusal(why: "\(name) and popover #\(other) are both in the menu UIKit shows and read as rows shown, one maybe reversed; give their rows different titles"))
        }
        return .success(box)
    }

    /// Where `alert` shows its button for `action`, in `window`, or why a
    /// finger cannot press it. UIKit gives an action's button no public
    /// geometry; the view it draws one with names the action it draws, so
    /// the button is found by its action, never by a title the alert may
    /// show twice or as its title or message. That read of UIKit's private
    /// view is a development build's alone (`EXACT_INSPECT`, Package.swift):
    /// a production one contains neither its class name nor its key.
    static func shownButton(_ action: UIAlertAction, of alert: UIAlertController, in window: UIWindow) -> Result<CGRect, AimRefusal> {
        #if EXACT_INSPECT
        let button = alert.view.firstInTree { view in
            NSStringFromClass(Swift.type(of: view)).hasPrefix("_UIAlertControllerActionView") && view.responds(to: NSSelectorFromString("action"))
                && view.value(forKey: "action") as AnyObject? === action ? view : nil
        }
        guard alert.view.window === window, let button else {
            return .failure(AimRefusal(why: "the alert shows no button for it"))
        }
        let box = button.convert(button.bounds, to: window), middle = CGPoint(x: box.midX, y: box.midY)
        for view in sequence(first: button as UIView, next: { $0 === alert.view ? nil : $0.superview }) {
            if view.isHidden || view.alpha < 0.01 { return .failure(AimRefusal(why: "the alert hides its button")) }
            if let scroll = view as? UIScrollView, !scroll.convert(scroll.bounds, to: window).contains(middle) {
                return .failure(AimRefusal(why: "its button is scrolled out of the alert, and the agent's finger picks only a button the alert shows"))
            }
        }
        return window.bounds.contains(middle) ? .success(box) : .failure(AimRefusal(why: "its button is off the window"))
        #else
        return .failure(AimRefusal(why: "a production build does not find an alert's buttons for a finger: drive a development build"))
        #endif
    }

    static func popoverName(_ pop: NodeView) -> String { "popover #\(pop.id)\(pop.props["id"].map { " (\($0))" } ?? "")" }

    /// Whether UIKit shows the menu it was last given (`shownRow`'s match),
    /// whatever presents it: a pull-down, a popover.
    func menuShown(in window: UIWindow) -> Bool {
        let groups = Agent.menuGroups(in: window)
        return presenter.menus.presentedMenu.keys.contains { id in
            guard let labels = presenter.menus.given[id]?.map(\.label), !labels.isEmpty else { return false }
            return groups.contains { MenuReadings(of: labels, in: $0, passing: presenter.menus.givenHeaders[id] ?? []).shown }
        }
    }

    typealias MenuRow = (label: String, box: CGRect)

    /// The labelled accessibility elements the window shows outside every
    /// session, as VoiceOver finds them (none inside another), grouped by
    /// the scroll view that holds them (a menu's list) and in reading order
    /// within each: what a menu UIKit shows reads as. `scrolls`: the list
    /// holds more than it shows, and rows off the screen are not among these.
    static func menuGroups(in window: UIWindow) -> [(scrolls: Bool, rows: [MenuRow])] {
        var groups: [ObjectIdentifier: (list: UIView, rows: [MenuRow])] = [:], order: [ObjectIdentifier] = []
        func visit(_ v: UIView, in list: UIView) {
            guard !v.isHidden, v.alpha > 0.01, !(v is NodeView), !routes.contains(where: { shows($0.1, v) }) else { return }
            if v.isAccessibilityElement {
                let box = v.convert(v.bounds, to: window), middle = CGPoint(x: box.midX, y: box.midY)
                // In a list, only a row it shows: not one scrolled under its edge.
                let shown = (list as? UIScrollView).map { $0.convert($0.bounds, to: window) } ?? window.bounds
                guard let label = v.accessibilityLabel, !label.isEmpty, box.width > 0, box.height > 0,
                      window.bounds.contains(middle), shown.contains(middle) else { return }
                let key = ObjectIdentifier(list)
                if groups[key] == nil { order.append(key); groups[key] = (list, []) }
                groups[key]?.rows.append((label, box))
                return
            }
            for sub in v.subviews { visit(sub, in: v is UIScrollView ? v : list) }
        }
        for sub in window.subviews where !routes.contains(where: { $0.1.view.map { $0.isDescendant(of: sub) } == true }) { visit(sub, in: sub) }
        return order.compactMap { groups[$0] }.map { group in
            let scrolls = (group.list as? UIScrollView).map { $0.contentSize.height > $0.bounds.height + 1 } ?? false
            return (scrolls, group.rows.sorted { ($0.box.minY, $0.box.minX) < ($1.box.minY, $1.box.minX) })
        }
    }
}

/// How a group of elements UIKit shows (`Agent.menuGroups`) reads as the
/// rows `labels` names: a run of all of them or, in a list that scrolls, one
/// slice of them. A run passes over the titles the menu was given as headers
/// (`headers`: UIKit shows a section's title as a labelled element among the
/// rows), so where a title is also a row's label there are several readings.
/// A menu that opens upward in UIKit's `.automatic` order shows its rows
/// last first (`UIContextMenuConfiguration.ElementOrder`), so the group is
/// read both ways.
///
/// The readings are not listed one by one: rows and titles that repeat one
/// label read in exponentially many ways. What is kept is which element
/// some reading reads as which row, found in one pass each way over the
/// elements and rows: O(elements x rows).
struct MenuReadings {
    private struct Way {
        let shown: [Agent.MenuRow]
        /// `can[j][k]`: some reading reads element `j` as row `k`.
        let can: [[Bool]]
        /// In a scrolled slice, the least row a reading ends at and the
        /// greatest it starts at: a row past either is out of that reading.
        let lastEnd: Int, firstStart: Int
    }
    private var ways: [Way] = []

    init(of labels: [String], in group: (scrolls: Bool, rows: [Agent.MenuRow]), passing headers: Set<String> = []) {
        guard !labels.isEmpty else { return }
        for shown in [group.rows, Array(group.rows.reversed())] {
            ways.append(Self.way(shown, labels, headers, slice: group.scrolls))
        }
    }

    private static func way(_ shown: [Agent.MenuRow], _ labels: [String], _ headers: Set<String>, slice: Bool) -> Way {
        let n = shown.count, m = labels.count
        let header = shown.map { headers.contains($0.label) }
        // Where a reading may start and end: in a slice, at an element with
        // only headers before (after) it, at any row; otherwise at the
        // first (last) row, anywhere.
        var before = Array(repeating: true, count: n), after = Array(repeating: true, count: n)
        for j in 1..<max(n, 1) { before[j] = before[j - 1] && header[j - 1] }
        for j in stride(from: n - 2, through: 0, by: -1) { after[j] = after[j + 1] && header[j + 1] }
        func starts(_ j: Int, _ k: Int) -> Bool { slice ? before[j] : k == 0 }
        func ends(_ j: Int, _ k: Int) -> Bool { slice ? after[j] : k == m - 1 }
        func reads(_ j: Int, _ k: Int) -> Bool { shown[j].label == labels[k] }
        let none = Array(repeating: Array(repeating: false, count: m), count: n)
        // `from[j][k]`: a reading from a start reads element `j` as row `k`;
        // `held[k]`: one read row `k` at an earlier element, only headers since.
        var from = none, held = Array(repeating: false, count: m)
        for j in 0..<n {
            for k in 0..<m { from[j][k] = reads(j, k) && (starts(j, k) || k > 0 && held[k - 1]) }
            for k in 0..<m { held[k] = from[j][k] || header[j] && held[k] }
        }
        // `to[j][k]`: a reading that reads element `j` as row `k` goes on to an end.
        var to = none
        held = Array(repeating: false, count: m)
        for j in stride(from: n - 1, through: 0, by: -1) {
            for k in 0..<m { to[j][k] = reads(j, k) && (ends(j, k) || k < m - 1 && held[k + 1]) }
            for k in 0..<m { held[k] = to[j][k] || header[j] && held[k] }
        }
        var can = none, lastEnd = m, firstStart = -1
        for j in 0..<n {
            for k in 0..<m where from[j][k] && to[j][k] {
                can[j][k] = true
                if slice, after[j] { lastEnd = min(lastEnd, k) }
                if slice, before[j] { firstStart = max(firstStart, k) }
            }
        }
        return Way(shown: shown, can: can, lastEnd: lastEnd, firstStart: firstStart)
    }

    /// Whether any reading is shown.
    var shown: Bool { ways.contains { $0.can.contains { $0.contains(true) } } }

    /// Where the readings put row `place`, each place once: nil where a
    /// scrolled slice leaves it out.
    func boxes(at place: Int) -> [CGRect?] {
        var out: [CGRect?] = []
        func add(_ box: CGRect?) { if !out.contains(where: { $0 == box }) { out.append(box) } }
        for way in ways where way.can.contains(where: { $0.contains(true) }) {
            for (j, rows) in way.can.enumerated() where rows[place] { add(way.shown[j].box) }
            if way.lastEnd < place || way.firstStart > place { add(nil) }
        }
        return out
    }

    /// The boxes some reading reads as a row.
    var read: [CGRect] {
        ways.flatMap { way in way.can.indices.filter { way.can[$0].contains(true) }.map { way.shown[$0].box } }
    }
}

#endif
#endif
