#if os(iOS) || os(tvOS)
import ObjectiveC
import UIKit

extension Presenter {
    #if os(iOS)
    /// The sampler of the window the session shows in, which follows the pans under way there (`KeyboardSampleIOS`).
    var keyboardSampler: KeyboardSampleIOS? { (session?.view?.window ?? viewport.window).flatMap(KeyboardSampleIOS.existing(in:)) }
    #endif

    /// A finger drags a scroller in an interactive dismiss mode, the keyboard following it: a pan under way in the
    /// session's window, from any scroller there, on a scroll view in such a mode (`KeyboardSampleIOS.followsFinger`).
    var interactiveKeyboardDrag: Bool {
        #if os(iOS)
        keyboardSampler?.followsFinger ?? false
        #else
        false
        #endif
    }

    /// `node`'s `keyboardDismissMode` was committed: the scroll views that scroll its overflow take it, its own and the
    /// page, route page or dialog sheet that scrolls for it (`NodeView.pageScroller`).
    func keyboardDismissalCommitted(_ node: NodeView) {
        for scroll in [node.scrollView, node.pageScroller] { if let scroll { KeyboardDrag.bound(to: scroll)?.write() } }
    }

    /// Holds the reveal of the focused editor while a finger drags the keyboard, whose offset is the finger's, and runs
    /// it once the window has no such drag (`KeyboardSampleIOS.whenFree`): its pan's end, or a batch that took the mode
    /// from under it.
    func holdReveal() {
        guard !revealOwed else { return }
        revealOwed = true
        #if os(iOS)
        keyboardSampler?.whenFree { [weak self] in self?.payOwedReveal() }
        #endif
    }

    /// Settles the keyboard's window from its pans under way, at the end of the outermost batch (`KeyboardSampleIOS.settle`).
    func settleKeyboardWindow() {
        #if os(iOS)
        keyboardSampler?.settle()
        #endif
    }

    /// The session's view entered a window while it owed a reveal: that window's pans hold it now, and in a window with
    /// no sampler, where no pan can hold it, it runs on the next turn. A wait left on the window before finds the reveal
    /// paid, or asks the current window again (`payOwedReveal`).
    func revealWindowChanged() {
        #if os(iOS)
        guard revealOwed else { return }
        if let sampler = keyboardSampler { sampler.whenFree { [weak self] in self?.payOwedReveal() } }
        else { DispatchQueue.main.async { [weak self] in self?.payOwedReveal() } }
        #endif
    }

    /// Runs a reveal a drag held (`revealOwed`) once no interactive drag holds it. A pan the keys follow again by now, as
    /// when a mode is cleared and restored before this turn, holds it until the window is free again.
    func payOwedReveal() {
        guard revealOwed else { return }
        // Waits while its session's view is out of any window: the window it enters runs it (`revealWindowChanged`)
        if let view = session?.view, view.window == nil { return }
        guard !interactiveKeyboardDrag else {
            #if os(iOS)
            keyboardSampler?.whenFree { [weak self] in self?.payOwedReveal() }
            #endif
            return
        }
        revealOwed = false
        owners.revealOnceTold() // against the routes' blocks once told and laid out, as the keys' settling reveals
    }
}

/// A scroll view bound to the node whose overflow it scrolls (LLP 1115.000 D9.1, LLP 1123 D7): a node's own scroller,
/// a grouped list's collection view, the session's page under its document root, a route's page under the route. The
/// binding is the one writer of the scroll view's `keyboardDismissMode`, the node's, as the two are bound and as the
/// node's prop commits (`write`). Its pan joins its window's (`KeyboardSampleIOS`) from its start to its end, which is
/// what a presenter asks whether a finger drags the keyboard.
///
/// On iOS it also follows the scroll view's pan. While a finger drags the scroll view in an interactive dismiss mode, the
/// drag holds its window's dismiss padding (`KeyboardSampleIOS.hold`): its node's `-exact-keyboard-dismiss-padding` in
/// the window's points, read again whenever the window settles its padding, or, while the window's first responder is
/// a route bar's search field UIKit carried onto the keys, at least the field's top, taken as the window's drags begin.
/// It lets the padding go as the drag ends, is cancelled or fails, which UIKit reports too for a scroll view taken out
/// of its window mid-drag. The scroll view's own pan target
/// was added first and hears the end first, so the release leaves UIKit's choice to dismiss the keyboard or bring it
/// back as it was (§"Evidence: measured on expo/exact", "Keyboard dismissal").
package final class KeyboardDrag: NSObject {
    private weak var scroll: UIScrollView?
    /// The node whose overflow the scroll view scrolls, which says its mode and its padding.
    private(set) weak var node: NodeView?
    #if os(iOS)
    private weak var holding: KeyboardSampleIOS?
    #endif
    /// The bar's search field UIKit carried onto the keys as the window's drags began, and how far its top was above
    /// theirs then, at rest: the field is part of the keys for the whole drag while it still edits (`carriedOnKeys`).
    /// The window's sampler holds the one copy for its run of drags (`KeyboardSampleIOS.carried`).
    package struct Carried {
        weak var field: UIView?
        let offset: CGFloat
    }

    nonisolated(unsafe) private static var key: UInt8 = 0

    private init(_ scroll: UIScrollView) {
        self.scroll = scroll
        super.init()
    }

    /// Binds `scroll` to `node`, whose overflow it scrolls, or to none as its host retires it: once per scroll view, a
    /// later call naming its node again. The scroll view takes the node's mode now, UIKit's `.none` with no node; a
    /// scroll view other than the node's own becomes the one that scrolls for it (`pageScroller`), and stops being
    /// its last node's.
    @discardableResult
    package static func bind(_ scroll: UIScrollView, to node: NodeView?) -> KeyboardDrag {
        let inBatch = (bound(to: scroll)?.node ?? node)?.presenter?.applying == true
        let drag: KeyboardDrag
        if let bound = bound(to: scroll) {
            drag = bound
        } else {
            drag = KeyboardDrag(scroll)
            objc_setAssociatedObject(scroll, &key, drag, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
            #if os(iOS)
            scroll.panGestureRecognizer.addTarget(drag, action: #selector(panned(_:)))
            #endif
        }
        if let last = drag.node, last !== node, last.pageScroller === scroll { last.pageScroller = nil }
        drag.node = node
        if let node, node.scrollView !== scroll {
            // One outer scroller scrolls for a node at a time: a new one retires the one before
            if let before = node.pageScroller, before !== scroll { bind(before, to: nil) }
            node.pageScroller = scroll
        }
        drag.write(inBatch: inBatch)
        return drag
    }

    /// The binding of `scroll`, if it has one.
    static func bound(to scroll: UIScrollView) -> KeyboardDrag? { objc_getAssociatedObject(scroll, &key) as? KeyboardDrag }

    static func interactive(_ scroll: UIScrollView) -> Bool {
        scroll.keyboardDismissMode == .interactive || scroll.keyboardDismissMode == .interactiveWithAccessory
    }

    /// Writes the node's mode to the scroll view. A change under a finger settles its window at the batch's end with
    /// every other change the batch made (`KeyboardSampleIOS.settle`).
    package func write(inBatch: Bool? = nil) {
        guard let scroll else { return }
        let mode = node?.keyboardDismissal ?? .none
        guard scroll.keyboardDismissMode != mode else { return }
        scroll.keyboardDismissMode = mode
        #if os(iOS)
        // A change outside a batch, as a reset unbinding the page, settles the window now
        if let holding, !(inBatch ?? (node?.presenter?.applying == true)) { holding.settle() }
        #endif
    }

    #if os(iOS)
    @objc private func panned(_ pan: UIPanGestureRecognizer) { track(pan.state) }

    /// Follows the scroll view's pan through `state`: it joins its window's pans as it is recognized, in the order the
    /// pans began, whatever its mode then, and leaves them as it ends, is cancelled or fails, which UIKit reports too for
    /// a scroll view taken out of its window mid-drag. The window weighs its mode and padding as they are whenever it
    /// settles (`KeyboardSampleIOS.settlePadding`).
    package func track(_ state: UIGestureRecognizer.State) {
        switch state {
        case .began, .changed: if holding == nil { join() }
        // Ended in a batch, as UIKit cancels a pan whose scroller the batch removes: the batch's end settles the window
        default: release(settle: node?.presenter?.applying != true)
        }
    }

    /// Joins `window`'s new sampler to the pans its bound scroll views have under way: a pan that began before the
    /// window had a sampler counts from the sampler's start, not from the finger's next move (`KeyboardSampleIOS.install`).
    static func joinPansUnderWay(in window: UIWindow) {
        var views: [UIView] = [window]
        while let view = views.popLast() {
            if let scroll = view as? UIScrollView, scroll.isDragging, let drag = bound(to: scroll) { drag.track(.changed) }
            views.append(contentsOf: view.subviews)
        }
    }

    /// Joins the pans of the scroll view's window, once.
    private func join() {
        // A window gets its sampler with its first keyboard editor (`ExactView`): a pan in one with none has no keys to follow
        guard let scroll, let window = scroll.window, let sampler = KeyboardSampleIOS.existing(in: window) else { return }
        holding = sampler
        sampler.hold(for: scroll) { [weak self] in self?.padding() ?? 0 }
    }

    /// The padding this drag holds now, in its window's points: its node's, or at least the top of the field the keys
    /// carried as the window's drags began, while that field still edits in this window as the search of its item,
    /// outside this scroller and every navigation bar (a field inside the scroller moves with it). The window asks
    /// it of its newest drag whenever it settles its padding, so a drag that takes it back from a newer one gives it
    /// as things are then, not as they were.
    private func padding() -> CGFloat {
        guard let scroll, let window = scroll.window else { return 0 }
        let authored = max(0, CGFloat(node?.style["keyboard_dismiss_padding"]?.number ?? 0))
        let held = scroll.convert(CGRect(x: 0, y: 0, width: 0, height: authored), to: window).height
        // Still the search of its item, editing in this window, outside this scroller and every navigation bar, where
        // UIKit moves a field it no longer integrates
        guard let carried = holding?.carried, let field = carried.field as? UITextField, field.isFirstResponder, field.window === window,
              (field.delegate as? any BarSearchOwner)?.searchItem != nil,
              !field.isDescendant(of: scroll), !Self.inNavigationBar(field) else { return held }
        return max(held, carried.offset)
    }

    /// The bar's search field UIKit carried onto `keys`, if the window's first responder is one, whichever Exact
    /// session's bar it is in, and how far its top is above theirs.
    static func carried(in window: UIWindow, keys: CGRect?) -> Carried? {
        guard let keys, let editor = FirstResponder.current as? UIView, editor.window === window,
              carriedOnKeys(editor, keys: keys, in: window) else { return nil }
        return Carried(field: editor, offset: keys.minY - editor.convert(editor.bounds, to: window).minY)
    }

    /// Whether `editor` is the search field of a route's bar that UIKit carried onto the keys (LLP 1123 D7), its
    /// owner found as the bar set it up: the field's delegate, which knows the navigation item the search is on. The
    /// delegate, not the field, names the search: on the folded iPhone Duo the search bar takes a new field as its
    /// search opens in the toolbar, outside the search bar's own views, and gives it the delegate.
    static func carriedOnKeys(_ editor: UIView, keys: CGRect, in window: UIWindow) -> Bool {
        guard let field = editor as? UITextField, let item = (field.delegate as? any BarSearchOwner)?.searchItem else { return false }
        return carriedOnKeys(field, item: item, keys: keys, in: window)
    }

    /// The test itself: the item's realized placement is integrated (on an iPhone, the toolbar's, which UIKit lays on
    /// the keys while the field edits); the field is in no navigation bar, its own route's or another column's, into
    /// which UIKit can integrate a split sidebar's search at the top; and it rests on the keys: over them across, its
    /// bottom at their top and less than its own height above it. A field UIKit keeps at the top meets none of these,
    /// and a floating keyboard beside the field does not hold it.
    static func carriedOnKeys(_ field: UIView, item: UINavigationItem, keys: CGRect, in window: UIWindow) -> Bool {
        guard #available(iOS 26.0, *), item.searchController != nil, field.window === window else { return false }
        let placement = item.searchBarPlacement
        guard placement == .integrated || placement == .integratedButton || placement == .integratedCentered else { return false }
        guard !inNavigationBar(field) else { return false }
        let shown = field.convert(field.bounds, to: window)
        guard shown.minX < keys.maxX, keys.minX < shown.maxX else { return false }
        return shown.maxY <= keys.minY + 0.5 && keys.minY - shown.maxY < shown.height
    }

    private static func inNavigationBar(_ view: UIView) -> Bool {
        sequence(first: view, next: { $0.superview }).contains { $0 is UINavigationBar }
    }

    private func release(settle: Bool = true) {
        holding?.release(scroll, settle: settle)
        holding = nil
    }
    #endif
}
#endif

#if os(iOS)
/// The owner of a route bar's search field, which the bar makes the field's delegate: the navigation item the search
/// is on, while that item still holds the search's controller (LLP 1123 D7).
package protocol BarSearchOwner: AnyObject {
    var searchItem: UINavigationItem? { get }
}
#endif
