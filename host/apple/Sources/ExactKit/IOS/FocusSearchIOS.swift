// UIKit's focus search, answered for exact2's own views (LLP 1008 §9).
// On an iPad with a hardware keyboard UIKit runs a focus system. While no
// item holds UIKit focus — exact2's keyboard focus is the first responder's
// (Tab is its own key command) and none of its views is a UIKit focus item
// — every view that appears or hides asks for a focus update
// (`-[UIFocusSystem _focusEnvironmentDidAppear:]` and `…WillDisappear…`),
// and each update searches for a default item to defer focus to: a focus
// map of the window, every view's frame and eligibility. A list scrolling
// slowly built, parked and took back rows all the time and paid that
// search for each one — 13% of the main thread on an M1 iPad Pro at
// 1k pt/s, and one 20-40 ms frame a second once its throttle backed off —
// and found nothing each time. So the viewport and native content mounts
// answer the search with no items unless a view UIKit
// can focus may be in the window: anything exact2 did not make itself (a
// field, a text area, a web view, a segmented control, a menu's button, a
// swipe's table, a platform view). Then the search is given those views
// alone, each a focus item container of its own: a feed that always holds a
// field, a web view, a map or a player otherwise had UIKit walk every view
// of the session for each update — 30–40 ms a second of an iPad's main
// thread in a fast fling of the Extra Heavy feed — to reach the few it can
// focus. Only viewports and content mounts answer: UIKit logs, at every
// init, each view of a class that answers `focusItems(in:)`.
#if os(iOS) || os(tvOS)
import UIKit

enum FocusSearch {
    /// UIKit views placed in exact2's views, which may hold focus items.
    private static let candidates = NSHashTable<UIView>.weakObjects()

    /// `view` joins one of exact2's containers.
    static func joined(_ view: UIView) {
        // exact2's own views, an image and a material's backdrop are never
        // focus items; a route's container (a navigation controller or a
        // plain tab) holds exact2's nodes, whose own foreign views join the
        // nodes themselves. Each check is of a class but for a view a
        // controller owns and the navigation's holders of lifted nodes: the
        // first check of a class against a protocol searches every
        // conformance the process has loaded.
        if view is NodeView || view is PlainView || view is ScrollView || view is ScrollContent
            || view is UIImageView || view is UIVisualEffectView || view.next is UINavigationController
            || view.next is UIViewController && view.next is BootHolding
            || view is NativeButtonIOS // a native button's node keeps the focus (LLP 1069.011 D4)
            || view is HoldsLiftedNodes { return } // the navigation's holders of lifted nodes (LLP 1083.000 D4)
        candidates.add(view)
    }

    /// The focus items `container` gives UIKit's focus search: the views
    /// UIKit may focus inside it, shown and in `rect`.
    static func items(_ container: UIView, in rect: CGRect) -> [any UIFocusItem] {
        guard let window = container.window else { return [] }
        return candidates.allObjects.filter { view in
            guard view.window === window, view.isDescendant(of: container) else { return false }
            var v: UIView? = view
            // Under a canvas child its surface places, a view is where the
            // surface draws it, not at its own frame, where the search looks.
            while let current = v, current !== container {
                if current.isHidden || current.alpha < 0.01 || (current as? NodeView)?.drawnBySurface == true { return false }
                v = current.superview
            }
            return container.convert(view.bounds, from: view).intersects(rect)
        }
    }
}
/// Answer UIKit's focus search for a document viewport.
package final class Viewport: ScrollView {
    /// The route whose document this viewport scrolls; the session's viewport has no route.
    package weak var documentNode: NodeView?
    /// Its bands past the page's area (`Presenter.pageMargins`, LLP 1130 D1).
    var pageMargins = UIEdgeInsets.zero
    /// The control bars over its page's scrollers, each by its edge (`ControlBars.sync`, LLP 1131).
    var controlBars: [ObjectIdentifier: ControlBars.Weak] = [:]
    /// The bars an authored `edge-effect` registers, by bar id: the edge and the scroller, `nil` for
    /// none (LLP 1123 D12, `ControlBars.setBarEdgeEffects`).
    var authoredBars: [UInt32: (edge: UIRectEdge, scroller: UInt32?)] = [:]
    /// The bar views that hold a scroll edge element interaction, and whether a reach pass is owed for
    /// one that moved window (`ControlBars.register`, `ControlBars.moved`).
    var edgeBars: [ObjectIdentifier: ControlBars.Weak] = [:]
    var edgesOwed = false
    /// The bars on their parents' scrollports, by id, and each parent's children as last placed
    /// (`ScrollportBars`, LLP 1123 D12).
    var scrollportBars: Set<UInt32> = []
    var childLists: [UInt32: [UInt32]] = [:]
    /// Its tint as UIKit last gave it undimmed (its window's, or an embedder's), which a dimmed
    /// view cannot read (`NodeView.carriedTint`)
    private(set) var restingTint: UIColor?
    package override func tintColorDidChange() {
        super.tintColorDidChange()
        if tintAdjustmentMode != .dimmed { restingTint = tintColor }
    }
    package override init(frame: CGRect) {
        super.init(frame: frame)
        #if os(iOS)
        // The page's own scroller takes the keyboard down with a drag that
        // reaches it, as a scroller's unsaid `keyboardDismissMode` does
        // (`NodeView.keyboardDismissal`, LLP 1115.000 D9.1).
        keyboardDismissMode = .interactive
        #endif
    }
    package required init?(coder: NSCoder) { nil }
    // tvOS focuses exact2's own nodes (RemoteTVOS), so its search sees every view.
    #if !os(tvOS)
    package override func focusItems(in rect: CGRect) -> [any UIFocusItem] { FocusSearch.items(self, in: rect) }
    #endif
}
#if os(tvOS)
extension NodeView {
    /// A canvas child its surface places offers nothing of its subtree to
    /// UIKit's focus search, which finds focus items through each focus
    /// environment's `focusItemContainer` and its `focusItems(in:)` ("the
    /// child focus items within the specified rectangle", UIFocusItemContainer):
    /// it would find them at their own frames, not where the surface draws
    /// them, a native control inside (a select's button, a field) included.
    /// tvOS only: on iOS the viewport's search (`FocusSearch.items`) skips
    /// them, and a node class answering this is logged at each init (above).
    package override func focusItems(in rect: CGRect) -> [any UIFocusItem] { drawnBySurface ? [] : super.focusItems(in: rect) }
}
#endif
/// Bound focus search to a native route or modal presentation, as the
/// document viewport does (LLP 1123 D2).
package final class PresentationMount: UIView {
    package var didLeaveWindow: (() -> Void)?
    package override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { didLeaveWindow?() }
    }
    #if os(iOS)
    /// Relay a modal presentation's events to its logical ancestors (`MountRelay`).
    package var relay: MountRelay?
    #endif
    // UIKit's views over the ranked route (`keepPlatformViewsOver`).
    package override func didAddSubview(_ subview: UIView) {
        super.didAddSubview(subview)
        keepPlatformViewsOver()
    }
    package override func layoutSubviews() {
        super.layoutSubviews()
        keepPlatformViewsOver()
    }
    #if !os(tvOS)
    package override func focusItems(in rect: CGRect) -> [any UIFocusItem] { FocusSearch.items(self, in: rect) }
    #endif
}
#endif
