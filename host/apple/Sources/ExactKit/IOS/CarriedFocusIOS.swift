// A `portal` mover's views move to their destination as themselves (LLP
// 1013.002 D5), and UIKit resigns a first responder whose view leaves its
// superview, which AppKit does not. So a batch that moves the focused node
// or an ancestor to another parent carries the focus across: that node's
// blur, focus and edit commit wait while the batch applies, and as it ends
// the same responder takes the focus back, with its selection, if it is still
// in the window and nothing else took the focus. Otherwise the blur and
// commit it held are delivered: one loss, before any other node's focus, and
// no replay of UIKit's intermediate callbacks. UIKit's own move of the
// selected tab's routes between the tab's stack and More (LLP 1075.003 §9.16)
// takes the route's view out of its window too, and carries the focus the
// same way, until the sync that follows the move. tvOS's focus engine moves
// its own focus (QUEUE).
#if os(iOS)
import ExactCore
import UIKit

package final class CarriedFocus {
    let id: UInt32
    weak var node: NodeView?
    weak var responder: UIView?
    let selection: UITextRange?
    /// The node had the keyboard's focus (`NodeView.focusVisible`), so its ring comes back with it.
    let ringed: Bool
    /// UIKit resigned it while it was carried.
    var resigned = false
    /// The edit commit its resigning asked for.
    var commit: (value: String, change: Bool)?
    /// Carried through UIKit's move of its tab rather than a batch's move: batches applied meanwhile neither
    /// replace the carry nor land it.
    let tabMove: Bool
    /// The responder left its window during the tab's move, which UIKit can finish after its change returns.
    package internal(set) var detached = false

    init(id: UInt32, node: NodeView, responder: UIView, tabMove: Bool) {
        self.id = id
        self.node = node
        self.responder = responder
        selection = (responder as? UITextInput)?.selectedTextRange
        ringed = node.focusVisible
        self.tabMove = tabMove
    }
}

extension Presenter {
    /// The focus a batch carries when it moves the focused node's view or an
    /// ancestor's to another parent.
    func carryFocus(_ batch: Batch) {
        guard carriedFocus?.tabMove != true else { return }
        carriedFocus = nil
        guard let (id, node, responder) = focusToCarry() else { return }
        var ancestors: [ObjectIdentifier: UIView?] = [:]
        var at: UIView? = node
        while let view = at { ancestors[ObjectIdentifier(view)] = view.superview; at = view.superview }
        let moves = batch.ops.contains { op in
            op.op == .children && op.ids.contains { child in
                guard let view = views[child], let was = ancestors[ObjectIdentifier(view)] else { return false }
                return was !== views[op.id]?.container
            }
        }
        guard moves else { return }
        carriedFocus = CarriedFocus(id: id, node: node, responder: responder, tabMove: false)
    }

    private func focusToCarry() -> (UInt32, NodeView, UIView)? {
        guard let id = focusEvents.focused, let node = textHost(id), node.window != nil,
              let responder = [node.field, node.textArea, node].compactMap({ $0 }).first(where: \.isFirstResponder) else { return nil }
        return (id, node, responder)
    }

    /// UIKit is about to change which tabs its bar and More hold, which can take `route` out of its window:
    /// carry the focus of an editor there. Nil when none there has the focus, or one is carried already.
    package func carryFocusForTabMove(in route: UIView) -> CarriedFocus? {
        guard carriedFocus == nil, let (id, node, responder) = focusToCarry(),
              responder is UITextInput, responder.isDescendant(of: route) else { return nil }
        let focus = CarriedFocus(id: id, node: node, responder: responder, tabMove: true)
        carriedFocus = focus
        return focus
    }

    package func isCarryingFocus(_ carry: CarriedFocus) -> Bool { carriedFocus === carry }

    /// The editor a tab's move carries left its window.
    func editorDetached(_ responder: UIView) {
        if carriedFocus?.tabMove == true, carriedFocus?.responder === responder { carriedFocus?.detached = true }
    }

    /// Editing ends on purpose while UIKit moves the tab: the app's `blur()` of `node`, or an end of editing
    /// whatever has the focus. The focus carried through the move is not given back.
    func cancelFocusForTabMove(of node: NodeView? = nil) {
        guard carriedFocus?.tabMove == true, node == nil || carriedFocus?.node === node else { return }
        releaseCarriedFocus()
    }

    /// UIKit's change of its tabs is over, and after a move the sync that follows it has run. `route` is the
    /// selected route's view where the move left it on top, nil when nothing moved or the route is no longer
    /// shown. The carried editor takes the focus back there where a `focus()` of it would be honoured
    /// (`NavigationRules.focusRefusal`); otherwise its loss is said.
    package func landFocusForTabMove(_ carried: CarriedFocus, in route: UIView?) {
        guard carriedFocus === carried else { return }
        if carried.responder?.isFirstResponder == true {
            carriedFocus = nil
            if carried.resigned { session?.view?.setNeedsLayout() }
        } else if let route, let responder = carried.responder, responder.isDescendant(of: route),
                  pendingFocusNode == nil, let node = carried.node, views[node.id] === node,
                  !modals.defersFocus, !navigation.defersFocus || navigation.isArriving(node),
                  !navigation.isInactiveRoute(containing: node),
                  NavigationRules.focusRefusal(mounted: node.window != nil, disabled: node.formDisabled, zeroSize: node.bounds.isEmpty,
                                               hiddenAncestor: node.cssVisibilityHidden || hiddenInTree(node),
                                               inertAncestor: node.inert || inertUnderModalDialog(node)) == nil,
                  responder.canBecomeFirstResponder {
            restoreCarriedFocus(carried)
        } else {
            releaseCarriedFocus()
        }
    }

    private func hiddenInTree(_ view: UIView) -> Bool {
        sequence(first: view, next: \.superview).contains(where: \.isHidden)
    }

    /// Whether `id`'s focus callback waits for the carry's end.
    func carriesFocus(_ id: UInt32) -> Bool { carriedFocus?.id == id }

    /// The batch has applied: the carried focus returns, or its loss is said.
    func landFocus() {
        guard let carried = carriedFocus, !carried.tabMove else { return }
        restoreCarriedFocus(carried)
    }

    private func restoreCarriedFocus(_ carried: CarriedFocus) {
        if carried.resigned, focusEvents.focused == carried.id, let node = carried.node,
           views[carried.id] === node || textHost(carried.id) === node,
           let responder = carried.responder, responder.window != nil, responder.isDescendant(of: node),
           FirstResponder.current.map({ $0 === session?.view }) ?? true, responder.becomeFirstResponder() {
            if let selection = carried.selection, let input = responder as? UITextInput { input.selectedTextRange = selection }
            if carried.ringed { node.keyboardFocused() }
            carriedFocus = nil
            if carried.tabMove { session?.view?.setNeedsLayout() }
            return
        }
        releaseCarriedFocus()
    }

    /// What the carried focus held, delivered: its commit, then its blur if
    /// UIKit took the focus from it. Before another node's focus, in the
    /// web's order.
    func releaseCarriedFocus() {
        guard let carried = carriedFocus else { return }
        carriedFocus = nil
        if let commit = carried.commit { commitEdit(carried.id, commit.value, change: commit.change) }
        if carried.resigned { blur(carried.id) }
    }
}
#endif
