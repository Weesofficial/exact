// @ref LLP 1080.002 D2–D7 — `tree --ax` on Apple: what UIKit and AppKit
// expose for assistive technology, read back from the platform's own
// accessibility properties after every projection the host made (swipe
// cells, text elements, native controls, modal layers). UIKit's walk is
// containment order, never a reading-order claim; AppKit's is its
// navigation order. Each element is joined to the Exact view it belongs to:
// itself, its declared owner (`InspectionOwned`), or the nearest view above it.
// What the walk cannot cover it says, in `coverage`, rather than guess.
// The driver adds the views' intent and the findings (`scripts/agent-ax.mjs`).
#if os(macOS)
import AppKit
#else
import UIKit
#endif

extension Agent {
    /// `{"op":"tree","ax":true}` (D1, D7): validated here, at the wire, and
    /// scoped to `target` when one is named.
    func accessibilityElementsTree(_ req: [String: Any]) -> [String: Any] {
        if req["shallow"] != nil { return ["error": "tree --ax: shallow is refused with ax"] }
        var limit = 500
        if let raw = req["limit"] {
            guard let n = raw as? NSNumber, CFGetTypeID(n) == CFNumberGetTypeID(), let i = Int(exactly: n.doubleValue), (1...2000).contains(i) else {
                return ["error": "tree --ax: limit is an integer from 1 to 2000"]
            }
            limit = i
        }
        if let raw = req["excluded"], !(raw is Bool) || CFGetTypeID(raw as CFTypeRef) != CFBooleanGetTypeID() { return ["error": "tree --ax: excluded is a boolean"] }
        // A target is resolved through the runner's logical tree (inline runs
        // included), and the reply keeps the elements joined to its subtree's
        // ids, wherever the host projected them.
        var scope: Set<UInt32>?
        if let target = req["target"] {
            guard target is NSNumber || target is String,
                  let data = try? JSONSerialization.data(withJSONObject: ["op": "tree", "target": target]),
                  let tree = try? JSONSerialization.jsonObject(with: Data(session.agent(String(decoding: data, as: UTF8.self)).utf8)) as? [String: Any] else {
                return ["error": "no view matches \(target)"]
            }
            if let error = tree["error"] { return ["error": error] }
            scope = Set((tree["nodes"] as? [[String: Any]] ?? []).compactMap { ($0["id"] as? NSNumber).map { $0.uint32Value } })
        }
        guard let view = session.view, view.window != nil else { return tagged(["ax": ["unavailable": true, "reason": "unmounted"]]) }
        let session = self.session
        var limits: [[String: Any]] = []
        var modalRoot: AnyObject?
        #if os(macOS)
        switch presenter.axSheet(presenter.sheets(on: view.window).last) {
        case .owned(let content): modalRoot = content
        case .foreign: limits.append(["root": "sheet", "reason": "a sheet this session cannot be shown to own blocks its window; it is not walked"])
        case .none: break
        }
        if presenter.toolbar.toolbar != nil, presenter.toolbar.accessibilityRoot == nil {
            limits.append(["root": "toolbar", "reason": "AppKit did not expose this session's installed toolbar"])
        }
        #endif
        let ax = presenter.axElements(roots: axRoots(view), limit: limit, excluded: req["excluded"] as? Bool == true, scope: scope, modalRoot: modalRoot,
                                      limits: limits, foreign: { ($0 as? ExactView).map { $0.session !== session } ?? false })
        return Presenter.axBounded(tagged(["ax": ax]))
    }

    /// The session's own surfaces (D3): its view, each presentation that
    /// mounts a route beside it, and on macOS a sheet attached to its window.
    private func axRoots(_ view: ExactView) -> [AnyObject] {
        var roots: [AnyObject] = [view]
        #if os(iOS) || os(tvOS)
        roots = presenter.accessibilitySurfaces
        #else
        if presenter.navigation.stackSplit.agentSpansWindow { roots = [presenter.navigation.stackSplit.agentRoot] }
        if let toolbar = presenter.toolbar.accessibilityRoot { roots.append(toolbar) }
        // A dialog's sheet, the sheets on it, and the popovers AppKit shows (LLP 1115.002 D7).
        for sheet in presenter.sheets(on: view.window) { if case .owned(let content) = presenter.axSheet(sheet) { roots.append(content) } }
        roots += presenter.menus.windowed.map(\.content)
        #endif
        return roots
    }
}

extension Presenter {
    struct AxWalk {
        var elements: [[String: Any]] = []
        var objects: [AnyObject] = []
        var seen = Set<ObjectIdentifier>()
        var visited = 0, more = 0, fields = 0, cycles = 0, bytes = 0
        var stopped = false, segments = false
        let limit: Int, budget: Int, excluded: Bool
        let foreign: (AnyObject) -> Bool
        let modalRoot: AnyObject?
        var modal: [String: Any] = ["present": false]
        var modalView: AnyObject?
        var modalDepth = -1
        var limits: [[String: Any]] = []
        #if os(macOS)
        // AppKit remakes segment objects on each read; native equality keeps their cell and slot identity.
        var projections: [NSObject: UInt32] = [:]
        #else
        var projections: [ObjectIdentifier: UInt32] = [:]
        #endif
        #if os(iOS)
        /// The controls UIKit shows for bar button items, each owed an element joined to its node.
        var shownBarControls: [(id: UInt32, control: UIView)] = []
        #endif
        #if os(iOS) || os(tvOS)
        var nativeTabBar: UIView?
        var nativeTabBarExcluded = false
        /// The controls of the native tab bar's items, which UIKit can hold outside the bar's views (an iPhone Duo's rail).
        var tabControls = Set<ObjectIdentifier>()
        var tabItems = 0
        /// Whether the walk exposed the control of each of the bar's items as a button.
        var tabControlsExposed: Bool {
            guard tabItems > 0, tabControls.count == tabItems else { return false }
            return tabControls.isSubset(of: zip(elements, objects).filter { $0.0["excluded"] == nil && $0.0["role"] as? String == "button" }
                .map { ObjectIdentifier($0.1) })
        }
        #endif
        var remaining: Int { budget - visited }
    }
    /// The elements' own budget (D7), under the reply's 256 KB.
    static let axBytes = 240 * 1024
    static let axReplyBytes = 256 * 1024
    /// The whole serialized reply within 256 KB at the boundary: elements go
    /// from the end, then the coverage lists and ancestors, each counted.
    static func axBounded(_ reply: [String: Any]) -> [String: Any] {
        var reply = reply
        func size() -> Int { (try? JSONSerialization.data(withJSONObject: reply).count) ?? Int.max }
        guard var ax = reply["ax"] as? [String: Any], size() > axReplyBytes else { return reply }
        var truncated = ax["truncated"] as? [String: Any] ?? ["elements": 0, "fields": 0]
        var coverage = ax["coverage"] as? [String: Any] ?? [:]
        coverage["complete"] = false
        var elements = ax["elements"] as? [[String: Any]] ?? []
        let before = truncated["elements"]
        let original = elements.count
        func store() {
            let dropped = original - elements.count
            // A count stays a count; an unknown remainder stays unknown.
            if dropped > 0 { truncated["elements"] = (before as? Int).map { $0 + dropped as Any } ?? before ?? dropped }
            ax["elements"] = elements; ax["truncated"] = truncated; ax["coverage"] = coverage; reply["ax"] = ax
        }
        store()
        while !elements.isEmpty, size() > axReplyBytes { elements.removeLast(max(1, elements.count / 8)); store() }
        for key in ["excluded", "limits", "roots"] where size() > axReplyBytes {
            if let list = coverage[key] as? [Any] { truncated[key] = list.count; coverage[key] = [Any](); store() }
        }
        if size() > axReplyBytes, ax["ancestors"] != nil { truncated["ancestors"] = (ax["ancestors"] as? [Any])?.count ?? 0; ax["ancestors"] = [Any](); store() }
        return size() > axReplyBytes ? ["error": "tree --ax: the reply cannot be bounded to \(axReplyBytes) bytes"] : reply
    }

    /// The elements under `roots`, the platform's facts each (D2, D7);
    /// `foreign` names another session's surface, where the walk stops;
    /// `modalRoot` is a presentation the platform makes modal (an AppKit sheet);
    /// `scope` keeps the elements joined to those ids and the ones no node
    /// owns below them, with the chain above.
    func axElements(roots: [AnyObject], limit: Int = 500, excluded: Bool = false, scope: Set<UInt32>? = nil, modalRoot: AnyObject? = nil,
                    limits: [[String: Any]] = [], foreign: @escaping (AnyObject) -> Bool = { _ in false }) -> [String: Any] {
        // A scroll view's indicators and other unexposed views cost visits too.
        var w = AxWalk(limit: limit, budget: 5 * limit + 64, excluded: excluded, foreign: foreign, modalRoot: modalRoot, limits: limits)
        #if os(macOS)
        if let bar = toolbar.accessibilityRoot, roots.contains(where: { $0 === bar }) {
            let joined = toolbar.accessibilityItems
            for (object, id) in joined { if let object = object as? NSObject { w.projections[object] = id } }
            if toolbar.projected, joined.isEmpty {
                w.limits.append(["root": "toolbar", "reason": "AppKit's toolbar children could not be joined to its projected items"])
            }
            if let group = toolbar.segments.item, toolbar.toolbar?.visibleItems?.contains(where: { $0 === group }) == true,
               !Set(joined.map(\.id)).isSuperset(of: toolbar.segments.tabs) {
                w.limits.append(["root": "toolbar-segments", "reason": "AppKit's group elements could not be joined to their authored tabs"])
            }
        }
        #endif
        #if os(iOS) || os(tvOS)
        /// Whether the walk's rules leave `start` exposed: no view at or above it is hidden, transparent or hidden
        /// from accessibility, and none `stops` it.
        func exposed(_ start: UIView, unless stops: (UIView) -> Bool) -> Bool {
            sequence(first: start, next: \.superview).allSatisfy { view in
                !view.isHidden && view.alpha != 0 && !view.accessibilityElementsHidden && !stops(view)
            }
        }
        w.nativeTabBar = navigation.tabController.flatMap { tabs -> UIView? in
            guard let owner = tabs.viewIfLoaded,
                  roots.contains(where: { ($0 as? UIView).map { owner.isDescendant(of: $0) } ?? false }),
                  let bar = tabs.projectedTabBar, bar.window != nil,
                  exposed(bar, unless: { $0 !== bar && $0.isAccessibilityElement }) else { return nil }
            return bar
        }
        #endif
        #if os(iOS)
        // A bar button item and the control UIKit holds for it are its node's, by identity, wherever the control is
        // (LLP 1080.002 D5): outside its bar, or after its route left the top of the stack.
        for (id, item) in navigation.madeBarItems() {
            w.projections[ObjectIdentifier(item)] = id
            guard let control = item.customView ?? item.agentBackingView, control.window != nil else { continue }
            w.projections[ObjectIdentifier(control)] = id
            // Owed an element unless UIKit's documented properties hide it or it certainly shows nothing: it has area,
            // and no empty view above it clips it (the walk lists what a view with area clips out of sight). An empty
            // view above it that does not clip still owes it: the walk leaves that subtree out where UIKit may not,
            // as it can the tab bar (`tab-bar`).
            if scope?.contains(id) != false, !control.bounds.isEmpty, !control.convert(control.bounds, to: nil).isEmpty,
               exposed(control, unless: { $0.clipsToBounds && $0.bounds.isEmpty }),
               roots.contains(where: { ($0 as? UIView).map { control.isDescendant(of: $0) } ?? false }) {
                w.shownBarControls.append((id, control))
            }
        }
        if w.nativeTabBar is UITabBar, let items = navigation.tabController?.tabBar.items {
            w.tabControls = Set(items.compactMap { $0.agentBackingView.map(ObjectIdentifier.init) })
            w.tabItems = items.count
        }
        #endif
        for root in roots where !w.stopped { visit(root, parent: nil, depth: 0, exclusion: [], into: &w) }
        #if os(iOS)
        // A shown control whose node owns no element: UIKit exposed something else for it, or nothing the walk reached.
        // Without UIKit's accessibility runtime no control is an element, which `process` reports below.
        if !w.stopped, w.more == 0, !w.shownBarControls.isEmpty, Self.axRuntimeLoaded {
            let joined = Set(w.elements.compactMap { $0["excluded"] == nil && $0["via"] as? String == "owner" ? $0["id"] as? UInt32 : nil })
            let unjoined = w.shownBarControls.filter { !joined.contains($0.id) }.count
            if unjoined > 0 {
                let controls = unjoined == 1 ? "control the walk could not join to its authored node" : "controls the walk could not join to their authored nodes"
                w.limits.append(["root": "bar-items", "reason": "UIKit shows \(unjoined) bar button \(controls)"])
            }
        }
        #endif
        #if os(iOS) || os(tvOS)
        // Report an unverified native projection when the walk excludes the controller's bar and
        // does not expose its items' controls elsewhere
        if !w.stopped, let bar = w.nativeTabBar, w.nativeTabBarExcluded || !w.seen.contains(ObjectIdentifier(bar)), !w.tabControlsExposed {
            w.limits.append(["root": "tab-bar", "reason": "the native tab bar is excluded by the view walk; its accessibility projection cannot be verified"])
        }
        #endif
        #if os(macOS)
        if let modal = w.modalView as? NodeView {
            let popovers = menus.presented(within: modal)
            let presented: [Int] = w.elements.compactMap { e in
                guard let id = e["id"] as? UInt32, let view = views[id],
                      popovers.contains(where: { menus.contains($0, view) }) else { return nil }
                return e["i"] as? Int
            }
            w.modal["presented"] = presented
        }
        #endif
        #if os(iOS) || os(tvOS)
        markModalLeaks(&w)
        let platform = "iOS \(UIDevice.current.systemVersion)", source = "uikit", order = "containment"
        var known = ["reading-order"]
        #else
        let platform = "macOS \(ProcessInfo.processInfo.operatingSystemVersionString)", source = "appkit", order = "navigation"
        var known: [String] = []
        #endif
        // A segment whose projection has no ownership join remains a coverage limit.
        if w.segments { known.append("segments") }
        var coverage: [String: Any] = ["roots": roots.map { String(describing: type(of: $0)) }, "complete": !w.stopped && w.more == 0 && w.limits.isEmpty,
                                       "visited": w.visited, "limits": known]
        #if os(iOS) || os(tvOS)
        if !Self.axRuntimeLoaded {
            coverage["complete"] = false
            w.limits.append(["root": "process", "reason": "UIKit's accessibility runtime is not loaded (no assistive technology or automation is on), so it derives no labels, frames or field elements; on a simulator: xcrun simctl spawn <udid> defaults write com.apple.Accessibility ApplicationAccessibilityEnabled -bool true, then relaunch"])
        }
        #endif
        if !w.limits.isEmpty { coverage["excluded"] = w.limits }
        var elements = w.elements
        // Each part, and whether the platform exposes an element for it: no finding either way (§3.5).
        let parts = self.elements.regionCoverage(joined: Set(elements.compactMap { $0["part"] as? String }))
        if !parts.isEmpty { coverage["parts"] = parts }
        var ancestors: [[String: Any]] = []
        if let scope {
            // An element no node owns goes with the element it is under.
            var inScope = Set<Int>()
            let kept = w.elements.indices.filter { k in
                let joined = (w.elements[k]["id"] as? UInt32).map(scope.contains)
                    ?? (w.elements[k]["parent"] as? Int).map(inScope.contains) ?? false
                if joined { inScope.insert(k) }
                return joined
            }
            if let first = kept.first {
                var p = w.elements[first]["parent"] as? Int
                while let k = p { ancestors.insert(["i": k, "id": w.elements[k]["id"] ?? NSNull(), "role": w.elements[k]["role"] ?? "", "name": w.elements[k]["name"] ?? ""], at: 0); p = w.elements[k]["parent"] as? Int }
            }
            elements = kept.map { w.elements[$0] }
        }
        // The states this runtime can observe (D6): UIKit's expanded status needs iOS 18.
        var observes = ["checked", "pressed", "disabled"]
        #if os(iOS) || os(tvOS)
        if #available(iOS 18, *) { observes.append("expanded") }
        #else
        observes += ["level", "expanded"]
        #endif
        var ax: [String: Any] = ["source": source, "platform": platform, "order": order, "coverage": coverage, "modal": w.modal, "elements": elements, "observes": observes]
        if scope != nil { ax["ancestors"] = ancestors }
        if w.stopped || w.more > 0 || w.fields > 0 {
            ax["truncated"] = ["elements": w.stopped ? "unknown" as Any : w.more as Any, "fields": w.fields]
        }
        if w.cycles > 0 { ax["cycles"] = w.cycles }
        return ax
    }

    private func visit(_ obj: AnyObject, parent: Int?, depth: Int, exclusion: [String], into w: inout AxWalk) {
        guard !w.stopped else { return }
        let key = ObjectIdentifier(obj)
        if w.seen.contains(key) { w.cycles += 1; return }
        w.seen.insert(key)
        w.visited += 1
        if w.visited > w.budget || depth > 64 { w.stopped = true; return }
        if w.foreign(obj) { return } // another session's surface
        #if os(iOS) || os(tvOS)
        var exclusion = exclusion
        if let v = obj as? UIView {
            if v.isHidden { exclusion.append("hidden") }
            if v.accessibilityElementsHidden { exclusion.append("elementsHidden") }
            let geometry = v.bounds.isEmpty ? "emptyBounds" : v.convert(v.bounds, to: nil).isEmpty ? "emptyFrame" : nil
            if let geometry, !exclusion.contains(geometry) {
                #if EXACT_INSPECT
                // SwiftUI's zero-size containers, which hold UIKit's floating bar on iOS 26 and later (a single stack's
                // search field, a route's toolbar), tell UIKit to ignore their frames, and its accessibility walk enters them.
                let key = "_accessibilityOverridesInvalidFrames"
                let entered = geometry == "emptyBounds" && !v.clipsToBounds
                    && v.responds(to: NSSelectorFromString(key)) && v.value(forKey: key) as? Bool == true
                #else
                let entered = false
                #endif
                if !entered { exclusion.append(geometry) }
            }
            if v.alpha == 0, !exclusion.contains("transparent") { exclusion.append("transparent") }
            if v === w.nativeTabBar, !exclusion.isEmpty { w.nativeTabBarExcluded = true }
        }
        if !exclusion.isEmpty && !w.excluded { return }
        let o = obj as! NSObject
        var here = parent
        // The deepest modal is the active boundary, the later of equals, as
        // the presenter's `syncModal` chooses (LLP 1080.003 D2).
        if Self.isModal(obj), exclusion.isEmpty, depth >= w.modalDepth {
            w.modalView = obj
            w.modalDepth = depth
            let i = emit(obj, role: "group", parent: parent, exclusion: exclusion, into: &w)
            let owned = i.map { !(w.elements[$0]["id"] is NSNull) } ?? false
            w.modal = ["present": true, "by": "accessibilityViewIsModal", "element": i as Any, "id": i.flatMap { w.elements[$0]["id"] } ?? NSNull()]
            // UIKit's own modal views (a presentation's dimming view) are not
            // reproduced by the sibling rule: say so instead.
            if !owned { w.limits.append(["root": String(describing: type(of: obj)), "reason": "a modal view UIKit owns: which elements VoiceOver skips beside it is not reproduced"]) }
            here = i ?? parent
        } else if o.isAccessibilityElement {
            _ = emit(obj, role: nil, parent: parent, exclusion: exclusion, into: &w); return
        } else if o.accessibilityContainerType != .none {
            here = emit(obj, role: containerRole(o.accessibilityContainerType), parent: parent, exclusion: exclusion, into: &w) ?? parent
        }
        let kids = children(of: o, into: &w)
        // UIKit's documented rule: a visible modal view hides its siblings —
        // applied where the modal view is one of the session's own.
        let modal = kids.first { Self.isModal($0) && axOwner($0, projections: w.projections).0 != nil }
        for child in kids {
            if w.stopped { break }
            let hidden = modal != nil && child !== modal
            if hidden, let sibling = child as? UIView, w.nativeTabBar?.isDescendant(of: sibling) == true { w.nativeTabBar = nil }
            #if os(iOS)
            if hidden, let sibling = child as? UIView { w.shownBarControls.removeAll { $0.control.isDescendant(of: sibling) } }
            #endif
            if hidden && !w.excluded { continue }
            visit(child, parent: here, depth: depth + 1, exclusion: hidden ? exclusion + ["modalSibling"] : exclusion, into: &w)
        }
        #else
        let f = Self.axFacts(obj)
        var here = parent
        if let root = w.modalRoot, root === obj {
            here = emit(obj, role: "group", parent: parent, exclusion: exclusion, into: &w) ?? parent
            w.modal = ["present": true, "by": "sheet", "element": here as Any, "id": here.flatMap { w.elements[$0]["id"] } ?? NSNull()]
        } else if let view = obj as? NodeView, view === macAccessibilityModal {
            w.modalView = obj
            here = emit(obj, role: nil, parent: parent, exclusion: exclusion, into: &w) ?? parent
            w.modal = ["present": true, "by": view.props["accessibilityModal"] == "true" ? "aria-modal" : "showModal",
                       "element": here as Any, "id": here.flatMap { w.elements[$0]["id"] } ?? NSNull()]
        } else if f?.element == true, depth > 0 || !(obj is ExactView) {
            here = emit(obj, role: nil, parent: parent, exclusion: exclusion, into: &w) ?? parent
        }
        for child in children(of: obj, into: &w) {
            if w.stopped { break }
            visit(child, parent: here, depth: depth + 1, exclusion: exclusion, into: &w)
        }
        #endif
    }

    #if os(iOS) || os(tvOS)
    static func isModal(_ obj: AnyObject) -> Bool { (obj as? NSObject)?.accessibilityViewIsModal == true && ((obj as? UIView).map { $0.window != nil && !$0.isHidden } ?? true) }
    /// UIKit loads the code that answers accessibility (a button's derived
    /// label, a view's frame, a field as an element) only for an assistive
    /// technology or automation; a title-only button tells which this is.
    static var axRuntimeLoaded: Bool {
        let probe = UIButton(type: .system)
        probe.setTitle("probe", for: .normal)
        return probe.accessibilityLabel == "probe"
    }
    /// A container's children, no more than the visits left (D7): a count
    /// past them stops the walk, its remainder unknown.
    private func children(of o: NSObject, into w: inout AxWalk) -> [AnyObject] {
        let room = max(0, w.remaining)
        if let declared = o.accessibilityElements, !declared.isEmpty {
            if declared.count > room { w.stopped = true }
            return declared.prefix(room).map { $0 as AnyObject }
        }
        let count = o.accessibilityElementCount()
        if count != NSNotFound, count > 0 {
            if count > room { w.stopped = true }
            return (0..<min(count, room)).compactMap { o.accessibilityElement(at: $0) as AnyObject? }
        }
        // A box's extension view, hidden from accessibility, spends none of the walk (LLP 1123 D13)
        let subviews = (o as? UIView)?.heldSubviews ?? []
        if subviews.count > room { w.stopped = true }
        return Array(subviews.prefix(room))
    }
    private func containerRole(_ t: UIAccessibilityContainerType) -> String {
        switch t { case .list: "list"; case .landmark: "landmark"; case .dataTable: "table"; case .semanticGroup: "group"; default: "group" }
    }
    private static let traitNames: [(UIAccessibilityTraits, String)] = [
        (.button, "button"), (.link, "link"), (.header, "header"), (.searchField, "searchField"), (.image, "image"),
        (.selected, "selected"), (.playsSound, "playsSound"), (.keyboardKey, "keyboardKey"), (.staticText, "staticText"),
        (.summaryElement, "summaryElement"), (.notEnabled, "notEnabled"), (.updatesFrequently, "updatesFrequently"),
        (.startsMediaSession, "startsMediaSession"), (.adjustable, "adjustable"), (.allowsDirectInteraction, "allowsDirectInteraction"),
        (.causesPageTurn, "causesPageTurn"), (.tabBar, "tabBar"), (.toggleButton, "toggleButton"), (.supportsZoom, "supportsZoom"),
    ]
    #else
    enum AxSheet { case none, owned(NSView), foreign }
    /// A sheet attached to the window is this session's only when its
    /// content holds this presenter's own views (D3); any other sheet blocks
    /// the window and is someone else's.
    func axSheet(_ sheet: NSWindow?) -> AxSheet {
        guard let sheet else { return .none }
        guard let content = sheet.contentView else { return .foreign }
        let mine = viewport.window === sheet || views.values.contains { $0.window === sheet }
        return mine ? .owned(content) : .foreign
    }
    private func children(of obj: AnyObject, into w: inout AxWalk) -> [AnyObject] {
        let all = NSAccessibility.unignoredChildren(from: Self.axFacts(obj)?.children ?? [])
        let room = max(0, w.remaining)
        if all.count > room { w.stopped = true }
        return all.prefix(room).map { $0 as AnyObject }
    }
    #endif

    #if os(iOS) || os(tvOS)
    /// The checkable role a view's author wrote, for UIKit's toggle: an
    /// `input type="checkbox"` (a `switch` with that role), or a box whose
    /// ARIA role is `checkbox` or `switch`. A radio is no toggle.
    private static func toggleRole(_ node: NodeView) -> String? {
        if node.kind == "control", ["checkbox", "switch"].contains(ControlKinds.kind(node.props)) { return ControlKinds.kind(node.props) }
        return node.checkedRole.flatMap { $0.role == "radio" ? nil : $0.role }
    }
    private static func isSwitch(_ obj: AnyObject) -> Bool {
        #if os(tvOS)
        return false
        #else
        return obj is UISwitch
        #endif
    }
    #endif

    /// One element (D3, D5, D7): the platform's facts, cut to their bounds.
    private func emit(_ obj: AnyObject, role forced: String?, parent: Int?, exclusion: [String], into w: inout AxWalk) -> Int? {
        if w.elements.count >= w.limit { w.more += 1; return nil }
        var fields = 0
        func cut(_ s: String?) -> String? {
            guard let s else { return nil }
            if s.count <= 200 { return s }
            fields += 1
            if s.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "" }
            return String(s.prefix(199)) + "…"
        }
        let i = w.elements.count
        var e: [String: Any] = ["i": i, "parent": parent ?? NSNull()]
        let (id, via) = axOwner(obj, projections: w.projections)
        e["id"] = id ?? NSNull()
        e["via"] = via
        // A hatch's part, joined by its bound view (LLP 1075.003.000.001 §3.5).
        if let part = elements.regionPart(owning: obj) { e["part"] = part }
        var states: [String: Any] = [:]
        var native: [String: Any] = ["class": String(describing: type(of: obj))]
        #if os(iOS) || os(tvOS)
        let o = obj as! NSObject
        let traits = o.accessibilityTraits
        let names = Self.traitNames.filter { traits.contains($0.0) }.map(\.1)
        let secure = (obj as? UITextField)?.isSecureTextEntry == true
        let label = o.accessibilityLabel ?? "", value = o.accessibilityValue
        e["name"] = cut(label) ?? ""
        if let value, !value.isEmpty, !secure { e["value"] = cut(value) }
        if let hint = o.accessibilityHint, !hint.isEmpty { e["description"] = cut(hint) }
        if secure { states["protected"] = true }
        if traits.contains(.notEnabled) { states["disabled"] = true }
        if traits.contains(.selected) { states["selected"] = true }
        if #available(iOS 18, tvOS 18, *) {
            switch o.accessibilityExpandedStatus { case .expanded: states["expanded"] = true; case .collapsed: states["expanded"] = false; default: break }
        }
        let editable = obj is UITextField || obj is UITextView
        e["role"] = forced ?? (editable ? "textbox"
            : names.contains("link") ? "link" : names.contains("header") ? "heading" : names.contains("searchField") ? "searchbox"
            : names.contains("button") ? "button" : names.contains("image") ? "image" : names.contains("adjustable") ? "adjustable"
            : names.contains("tabBar") ? "tablist" : names.contains("staticText") ? "text" : "unknown")
        // UIKit uses the same toggle trait for checkboxes, switches and pressed buttons.
        // The joined view or native class identifies the role; the platform's value supplies its state.
        if forced == nil, names.contains("toggleButton") || Self.isSwitch(obj),
           let role = id.flatMap({ views[$0] }).flatMap(Self.toggleRole)
                ?? (Self.isSwitch(obj) ? "switch" : ControlLink.drawnToggle?(obj) != nil ? "checkbox" : names.contains("button") ? "button" : nil) {
            e["role"] = role
            let state = role == "button" ? "pressed" : "checked"
            if value == "2" { states[state] = "mixed" }
            else if value == "1" || value == "0" { states[state] = value == "1" }
        }
        // UIKit has no radio trait: the drawn radio (x2apps survey #2) says
        // what it is by its class, its state by `selected`.
        if let toggle = ControlLink.drawnToggle?(obj), toggle.radio, forced == nil { e["role"] = "radio"; states["checked"] = toggle.on }
        // Nor a progress trait: a `progress`'s indicator (LLP 1069.001,
        // amended 2026-10-07) is ARIA's busy `progressbar` by its class.
        if obj is UIActivityIndicatorView, forced == nil { e["role"] = "progressbar"; states["busy"] = true }
        if obj is UIProgressView, forced == nil { e["role"] = "progressbar" } // LLP 1116 D8
        // A drawn range role says its role by ARIA's (LLP 1116 D8).
        if let node = obj as? NodeView, forced == nil, let range = node.rangeRole { e["role"] = range }
        e["interactive"] = forced == nil && (o.accessibilityRespondsToUserInteraction || editable || names.contains("button") || names.contains("link") || names.contains("adjustable"))
        if let actions = o.accessibilityCustomActions, !actions.isEmpty { e["actions"] = actions.prefix(16).compactMap { cut($0.name) } }
        native["role"] = names
        if let ident = (o as? UIAccessibilityIdentification)?.accessibilityIdentifier, ident != axTestId(id) { native["identifier"] = cut(ident) }
        // A data table's rows and columns, and a cell's first row, rows, first column and columns, as Android's reader says them.
        if o.accessibilityContainerType == .dataTable, let table = obj as? UIAccessibilityContainerDataTable {
            native["collection"] = [table.accessibilityRowCount(), table.accessibilityColumnCount()]
        }
        if let cell = obj as? UIAccessibilityContainerDataTableCell, case let (r, c) = (cell.accessibilityRowRange(), cell.accessibilityColumnRange()), r.location != NSNotFound {
            native["item"] = [r.location, r.length, c.location, c.length]
        }
        let frame = o.accessibilityFrame
        if placed(frame) {
            let vp = viewport
            if let window = vp.window {
                let r = vp.convert(frame, from: window.screen.coordinateSpace)
                if let box = elementFrame(x: r.minX - vp.pageOrigin.x, y: r.minY - vp.pageOrigin.y, w: r.width, h: r.height) {
                    e["frame"] = box
                }
            }
        }
        #else
        let f = Self.axFacts(obj) ?? AxFacts()
        // A secure field answers its subrole through its cell; the classes are the same fact.
        let secure = f.subrole == NSAccessibility.Subrole.secureTextField.rawValue || obj is NSSecureTextField || obj is NSSecureTextFieldCell
        // A text field with neither description nor title is spoken by its placeholder.
        let placeholder = (obj as? NSObject)?.accessibilityAttributeValue(.placeholderValue) as? String
        let name = [f.label, f.title, placeholder].compactMap { $0 }.first { !$0.isEmpty } ?? ""
        e["name"] = cut(name) ?? ""
        if let v = f.value, !secure { let s = "\(v)"; if !s.isEmpty { e["value"] = cut(s) } }
        if let help = f.help, !help.isEmpty { e["description"] = cut(help) }
        if secure { states["protected"] = true }
        if !f.enabled { states["disabled"] = true }
        if f.focused { states["focused"] = true }
        if f.selected { states["selected"] = true }
        // AppKit's accessor answers false for "not expanded" and "no such state" alike: only true is a fact.
        if f.expanded { states["expanded"] = true }
        if f.required { states["required"] = true }
        if let invalid = f.invalid { states["invalid"] = invalid }
        if let popup = f.popup { states["haspopup"] = popup }
        let r = f.role ?? "AXUnknown"
        let mapped = ["AXButton": "button", "AXLink": "link", "AXHeading": "heading", "AXTextField": "textbox", "AXTextArea": "textbox",
                      "AXCheckBox": f.subrole == "AXSwitch" ? "switch" : "checkbox", "AXRadioButton": "radio", "AXRadioGroup": "radiogroup",
                      "AXSlider": "slider", "AXPopUpButton": "combobox", "AXStaticText": "text", "AXImage": "image", "AXList": "list",
                      "AXMenu": "menu", "AXMenuBar": "menubar", "AXMenuItem": "menuitem",
                      // A live-region, dialog or region role is a group by its subrole, as WebKit serves one.
                      "AXGroup": ["AXApplicationStatus": "status", "AXApplicationAlert": "alert", "AXApplicationDialog": "dialog",
                                  "AXApplicationAlertDialog": "alertdialog", "AXLandmarkRegion": "region"][f.subrole ?? ""] ?? "group",
                      "AXBusyIndicator": "progressbar", "AXProgressIndicator": "progressbar",
                      "AXLevelIndicator": "meter", "AXScrollBar": "scrollbar", "AXIncrementor": "spinbutton"][r]
        e["role"] = forced ?? mapped ?? r
        if r == "AXHeading", let level = f.value as? Int { states["level"] = level }
        // A spinning indicator is AppKit's busy one (LLP 1069.001, amended 2026-10-07).
        if r == "AXBusyIndicator" { states["busy"] = true }
        if r == "AXCheckBox" || r == "AXRadioButton", let on = f.value as? Int {
            let toggle = r == "AXCheckBox" && f.subrole == "AXToggle"
            if toggle { e["role"] = "button" }
            states[toggle ? "pressed" : "checked"] = on == 2 ? "mixed" as Any : on == 1
        }
        e["interactive"] = ["AXButton", "AXLink", "AXTextField", "AXTextArea", "AXCheckBox", "AXRadioButton", "AXSlider", "AXPopUpButton", "AXMenuItem", "AXComboBox"].contains(r)
        native["role"] = r
        if let subrole = f.subrole { native["subrole"] = subrole }
        if r == NSAccessibility.Role.table.rawValue, let table = obj as? NSView { native["collection"] = [table.accessibilityRowCount(), table.accessibilityColumnCount()] }
        if r == NSAccessibility.Role.cell.rawValue, let cell = obj as? NSView, case let (rows, columns) = (cell.accessibilityRowIndexRange(), cell.accessibilityColumnIndexRange()), rows.length > 0 {
            native["item"] = [rows.location, rows.length, columns.location, columns.length]
        }
        if let ident = f.identifier, !ident.isEmpty, ident != axTestId(id) { native["identifier"] = cut(ident) }
        if placed(f.frame), let window = viewport.window {
            // Screen points, y up, into the viewport's: the clip view's, less its scroll.
            let clip = viewport.contentView
            let r = clip.convert(window.convertFromScreen(f.frame), from: nil)
            let y = clip.isFlipped ? r.minY - clip.bounds.origin.y : clip.bounds.maxY - r.maxY
            if let box = elementFrame(x: r.minX - clip.bounds.origin.x, y: y, w: r.width, h: r.height) {
                e["frame"] = box
            }
        }
        #endif
        var segment = Self.underSegments(obj)
        #if os(iOS) || os(tvOS)
        segment = segment || w.tabControls.contains(ObjectIdentifier(obj))
        #endif
        if segment, e["interactive"] as? Bool == true,
           id.flatMap({ views[$0]?.props["accessibilityRole"] }).map({ !["tab", "radio"].contains($0) }) ?? true { w.segments = true }
        if !exclusion.isEmpty { e["excluded"] = exclusion }
        e["states"] = states
        e["native"] = native
        if let t = axTestId(id), via != "ancestor" { e["testId"] = cut(t) }
        // Budgeted before it is appended: a candidate that would carry the
        // elements past the budget is not sent, and the walk stops there.
        let size = (try? JSONSerialization.data(withJSONObject: e).count) ?? 0
        if w.bytes + size > Self.axBytes { w.stopped = true; return nil }
        w.bytes += size
        w.fields += fields
        w.elements.append(e)
        w.objects.append(obj)
        return i
    }

    #if os(iOS) || os(tvOS)
    /// D5: the view an element is, the view that declared it (a bar button item's control is its node's), or the view above it.
    private func axOwner(_ obj: AnyObject, projections: [ObjectIdentifier: UInt32]) -> (UInt32?, String) {
        if let n = obj as? NodeView { return (n.id, "self") }
        if let placed = obj as? PlacedElement, let native = placed.native,
           Self.underSegments(native) { return axOwner(native, projections: projections) }
        if let owned = obj as? InspectionOwned, let id = owned.inspectionViewId { return (id, "owner") }
        if let e = obj as? UIAccessibilityElement, let n = e.accessibilityContainer as? NodeView { return (n.id, "owner") }
        // A bar button item, its control, or an element either one holds.
        let container = (obj as? UIAccessibilityElement)?.accessibilityContainer.map { $0 as AnyObject }
        if let id = projections[ObjectIdentifier(obj)] ?? container.flatMap({ projections[ObjectIdentifier($0)] }) { return (id, "owner") }
        let element = (obj as? UIView) ?? (container as? UIView)
        var v = element?.superview
        let control = obj is UIControl
        while let s = v {
            if let id = projections[ObjectIdentifier(s)] { return (id, "owner") }
            if let segments = s as? LabelledSegmentedControl, let element,
               let id = segments.segmentOwner(of: element, owners: segments.segmentOwners) { return (id, "owner") }
            #if os(iOS)
            if let segments = s as? UISegmentedControl, let element,
               let tabs = navigation.searchScopeTabs(of: segments),
               let id = segments.segmentOwner(of: element, owners: tabs) { return (id, "owner") }
            #endif
            if let n = s as? NodeView { return (n.id, control && n.isAccessibilityElement == false ? "owner" : "ancestor") }
            v = s.superview
        }
        return (nil, "none")
    }
    #else
    private func axOwner(_ obj: AnyObject, projections: [NSObject: UInt32]) -> (UInt32?, String) {
        if let object = obj as? NSObject, let id = projections[object] { return (id, "owner") }
        if let n = obj as? NodeView { return (n.id, "self") }
        if let owned = obj as? InspectionOwned, let id = owned.inspectionViewId { return (id, "owner") }
        if let e = obj as? NSAccessibilityElement, let n = e.accessibilityParent() as? NodeView { return (n.id, "owner") }
        // A control's cell is the control's (its accessibility is the cell's).
        let host = (obj as? NSCell)?.controlView ?? (obj as? NSView)
        if obj is NSCell, let owned = host as? InspectionOwned, let id = owned.inspectionViewId { return (id, "owner") }
        if let n = host as? NodeView, obj is NSCell { return (n.id, "owner") }
        var v = obj is NSCell ? host : host?.superview
        let control = host is NSControl
        while let s = v {
            if let id = projections[s] { return (id, s.accessibilityRole() == .toolbar ? "ancestor" : "owner") }
            if let n = s as? NodeView { return (n.id, control ? "owner" : "ancestor") }
            v = s.superview
        }
        return (nil, "none")
    }
    #endif

    /// A native segment or tab bar item whose ownership needs a projection join.
    private static func underSegments(_ obj: AnyObject) -> Bool {
        #if os(iOS) || os(tvOS)
        var v: UIView? = (obj as? UIView) ?? ((obj as? UIAccessibilityElement)?.accessibilityContainer as? UIView)
        while let s = v { if s is UISegmentedControl || s is UITabBar { return true }; v = s.superview }
        #else
        var v: NSView? = (obj as? NSView) ?? (obj as? NSCell)?.controlView ?? ((obj as? NSAccessibilityElement)?.accessibilityParent() as? NSView)
        while let s = v { if s is NSSegmentedControl { return true }; v = s.superview }
        #endif
        return false
    }

    private func axTestId(_ id: UInt32?) -> String? { id.flatMap { views[$0]?.props["testId"] ?? inlineText($0)?.props["testId"] } }
    /// Whether an element's frame has a finite, non-empty place on screen.
    /// Non-finite rects (for example, an infinite or NaN frame from a third-party
    /// view) are omitted like empty ones because JSON cannot represent them.
    private func placed(_ r: CGRect) -> Bool {
        !r.isEmpty && !r.isNull && r.minX.isFinite && r.minY.isFinite && r.width.isFinite && r.height.isFinite
    }
    /// Rounds a viewport-relative frame to 2 decimal places, returning nil if
    /// coordinate conversion or scaling overflows to a non-finite number.
    private func elementFrame(x: CGFloat, y: CGFloat, w: CGFloat, h: CGFloat) -> [String: Any]? {
        guard let rx = finiteRound2(x), let ry = finiteRound2(y),
              let rw = finiteRound2(w), let rh = finiteRound2(h) else { return nil }
        return ["x": rx, "y": ry, "w": rw, "h": rh, "source": "element"]
    }
    private func finiteRound2(_ x: CGFloat) -> Double? {
        let scaled = Double(x) * 100
        guard scaled.isFinite else { return nil }
        let value = scaled.rounded() / 100
        return value.isFinite ? value : nil
    }

    #if os(iOS) || os(tvOS)
    /// An element outside a session-owned modal view, and outside the
    /// siblings UIKit's rule hides, is reachable around it: `outsideModal`.
    private func markModalLeaks(_ w: inout AxWalk) {
        guard let modal = w.modalView as? UIView, axOwner(modal, projections: w.projections).0 != nil else { return }
        for (k, obj) in w.objects.enumerated() where w.elements[k]["excluded"] == nil {
            var view = obj as? UIView
            if view == nil, let e = obj as? UIAccessibilityElement { view = e.accessibilityContainer as? UIView }
            // A container holding the modal view is around it, not beside it.
            guard let view, !modal.isDescendant(of: view) else { continue }
            // A lifted subtree can be beside the modal's card while still authored inside it.
            let inside = surface(containing: view)?.kind == .popover
                && sequence(first: view, next: { self.listenerParent(of: $0) }).contains { $0 === modal }
            w.elements[k]["outsideModal"] = !(view === modal || view.isDescendant(of: modal) || inside)
        }
    }
    #endif
}
