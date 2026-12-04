// UIKit's menus (iOS 26 and later) take typing for type-to-select: while one
// shows, its key input (`_UITypeSelectKeyInput`) becomes first responder in
// place of a first responder that is not text. With no hardware keyboard
// attached that brings the software keyboard up over the menu's lower rows.
// Measured on the iOS 27 simulator with a bare UIKit app: a context menu shows
// no keyboard, and the same menu with a plain `UIView` as first responder
// shows it. ExactView can hold focus for authored keyboard input, and a
// focusable node can take it (NodeViewIOS `touchesEnded`). So
// a native menu sets that focus aside as it shows, without dispatching
// `blur`, and puts it back, without `focus`, when it has ended. A text
// field's focus stays: its keyboard is up already, and typing is its own.
// A bar item's menu (NavigationBarIOS) has no hook early enough: it takes
// the input from the focus it saw as it began, and setting it aside in its
// rows' provider is too late (measured). So a navigation bar holding a menu
// item sets the focus aside at the touch that may open it (`BarTouch`). Its
// menu says nothing when it ends, and the focus cannot come back while it
// shows: the menu's input takes it again and the keyboard rises (measured).
// So the view's focus comes back at the next touch on the page, once the
// menu has gone; a node's is blurred, as a touch on a page's chrome blurs
// an element on the web.
// `GCKeyboard` cannot tell when to skip this: the simulator reports a
// keyboard while UIKit shows its software one.
#if os(iOS) || os(tvOS)
import UIKit

package final class MenuFocus {
    private weak var presenter: Presenter?
    private weak var held: UIResponder? { didSet { heldIncarnation = (held as? NodeView)?.incarnation } }
    /// The held node's incarnation: a view the node pool has since lent to
    /// another node is not given the focus it set aside.
    private var heldIncarnation: UInt64?
    /// The held node had the keyboard's focus (`NodeView.focusVisible`), so its ring comes back with it.
    private var heldRinged = false
    /// While set, a node gaining or losing the focus dispatches nothing.
    private(set) var quiet = false
    private(set) var suspended = false
    private var waitsForTouch = false
    /// The focus a bar's touch set aside waits for the next touch on the view.
    private(set) var untilNextTouch = false
    init(presenter: Presenter) { self.presenter = presenter }

    /// A menu is about to show.
    func setAside(untilTouch: Bool = false) {
        // The session's own: a node holding the focus itself (not its field
        // or text area), else the view.
        guard let presenter else { return }
        suspended = true
        waitsForTouch = untilTouch
        let node = presenter.focusedNode.flatMap { $0.isFirstResponder ? $0 : nil }
        guard let responder: UIView = node ?? presenter.session?.view.flatMap({ $0.isFirstResponder ? $0 : nil }),
              responder.window != nil, presenter.focusedNode == nil || node != nil else {
            // Nothing to set aside now (a bar touched again, say): what is
            // held stays held, and a menu with an end returns it then.
            if !untilTouch { untilNextTouch = false }
            return
        }
        if untilTouch, node != nil {
            // A touch on the bar leaves a node as a touch on the page's chrome
            // leaves an element on the web: blurred. The view, which hears key
            // commands, takes the focus at the next touch on the page (not
            // now: the menu's input would take it, raising the keyboard).
            guard responder.resignFirstResponder() else { return }
            releaseView()
            held = presenter.session?.view
            heldRinged = false
            untilNextTouch = held != nil
            return
        }
        quiet = true
        defer { quiet = false }
        let ringed = node?.focusVisible == true // read before resigning clears it
        guard responder.resignFirstResponder() else { return }
        releaseView()
        held = responder
        heldRinged = ringed
        untilNextTouch = untilTouch
    }
    /// A node that resigns hands the focus to the view, its nearest ancestor
    /// that takes it (UIKit's fallback, measured): the view lets it go too,
    /// or the menu's input takes it from the view.
    private func releaseView() {
        if let view = presenter?.session?.view, view.isFirstResponder { _ = view.resignFirstResponder() }
    }
    /// Navigation bars' touches set the focus aside while their items hold a
    /// menu, and the next touch on the page brings it back (`BarTouch`): one
    /// recognizer per bar, and one on the page the bar is over: the
    /// viewport, or the presentation the bar's navigation is mounted in
    /// (LLP 1123 D2).
    package func watch(_ bar: UINavigationBar) {
        if !(bar.gestureRecognizers ?? []).contains(where: { $0 is BarTouch }) { bar.addGestureRecognizer(BarTouch(focus: self, bar: true)) }
        let page = presenter?.port(of: bar)
        if let view = page, !(view.gestureRecognizers ?? []).contains(where: { $0 is BarTouch }) {
            view.addGestureRecognizer(BarTouch(focus: self, bar: false))
        }
    }
    /// A touch on the page, with a bar's focus still aside.
    func touched() { if waitsForTouch { restore() } }
    /// The menu has ended: the focus goes back, unless something else has
    /// taken it since (a chosen row's press may have moved it).
    func restore() {
        suspended = false
        waitsForTouch = false
        untilNextTouch = false
        #if os(iOS)
        defer { presenter?.session?.view?.syncKeyboardFocus(afterMenu: true) }
        #endif
        guard let responder = held else { return }
        let incarnation = heldIncarnation, ringed = heldRinged
        held = nil
        guard let view = responder as? UIView, view.window != nil, responder.canBecomeFirstResponder else { return }
        let node = view as? NodeView
        if let node, node.incarnation != incarnation || presenter?.views[node.id] !== node { return }
        if let now = FirstResponder.current, !FirstResponder.standsInForAMenu(now) { return }
        quiet = true
        defer { quiet = false }
        if responder.becomeFirstResponder(), ringed { node?.keyboardFocused() }
    }
    func reset() { held = nil; suspended = false; untilNextTouch = false; waitsForTouch = false }

}

/// On a navigation bar whose items hold a menu, a touch sets the focus aside
/// as it begins, before a bar item's menu decides on its input; on the
/// viewport, a touch brings it back. It recognizes nothing and holds
/// no touch from either.
final class BarTouch: UIGestureRecognizer, UIGestureRecognizerDelegate {
    private weak var focus: MenuFocus?
    private let bar: Bool
    init(focus: MenuFocus, bar: Bool) {
        self.focus = focus; self.bar = bar
        super.init(target: nil, action: nil)
        cancelsTouchesInView = false; delaysTouchesBegan = false; delaysTouchesEnded = false
        delegate = self
    }
    private var holdsMenu: Bool {
        guard let item = (view as? UINavigationBar)?.topItem else { return false }
        return ((item.leftBarButtonItems ?? []) + (item.rightBarButtonItems ?? [])).contains { $0.menu != nil }
    }
    override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        if !bar {
            // Not a touch on a bar, which this view holds too.
            let onBar = sequence(first: touches.first?.view, next: { $0?.superview }).contains { $0 is UINavigationBar }
            if !onBar { focus?.touched() }
        } else if holdsMenu { focus?.setAside(untilTouch: true) }
        state = .failed
    }
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool { true }
}
#endif

#if os(iOS)
/// An invoker's pull-down (`MenuHost` overlays): the focus set aside while its
/// menu shows, and the invoker, not this transparent overlay, the shape the
/// menu grows out of and shrinks back into. UIKit hides the view it previews
/// while the menu shows, so the invoker's own glass is not drawn under the
/// menu's, as a stock button's is not. What UIKit draws in its place is a
/// live copy that leaves out the invoker's own layer fill, so while the menu
/// has it that fill is a sublayer, which the copy draws (`lendFill`).
final class MenuButton: InvokerButton {
    weak var focus: MenuFocus?
    weak var popover: NodeView?
    var toggled: ((Bool) -> Void)?
    private(set) var isMenuOpen = false
    private var menuConfiguration: UIContextMenuConfiguration?
    /// True from configuration until the menu finishes ending (including while
    /// UIKit prepares the presentation before `willDisplayMenuFor`).
    var isPresentingMenu: Bool { isMenuOpen || menuConfiguration != nil }
    /// The invoker whose fill this menu lent (`NodeExtras.lentFill`).
    private weak var lentFrom: NodeView?
    func dismissMenu() {
        let wasOpen = isMenuOpen
        guard wasOpen || menuConfiguration != nil else { return }
        isMenuOpen = false
        if !wasOpen || window == nil {
            menuConfiguration = nil
            releasePress()
            returnFill()
            if wasOpen { focus?.restore() }
        }
        if wasOpen { toggled?(false) }
        contextMenuInteraction?.dismissMenu()
    }
    override func willMove(toWindow newWindow: UIWindow?) {
        if newWindow == nil {
            let wasOpen = isMenuOpen
            isMenuOpen = false
            menuConfiguration = nil
            releasePress()
            if wasOpen { toggled?(false) }
            returnFill()
            if wasOpen { focus?.restore() }
            contextMenuInteraction?.dismissMenu()
        }
        super.willMove(toWindow: newWindow)
    }
    override func contextMenuInteraction(_ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint) -> UIContextMenuConfiguration? {
        guard window != nil else { return nil }
        guard let configuration = super.contextMenuInteraction(interaction, configurationForMenuAtLocation: location) else { return nil }
        menuConfiguration = configuration
        return configuration
    }
    /// The invoker's own layer fill (not a glass material's) lent to a
    /// sublayer of its shape, under its children, until `returnFill`. The
    /// box paints it there meanwhile (`applyBoxLayer`), so a style change or
    /// a new size while the menu shows reaches the stand-in. An extension's
    /// picture holds the fill while the box extends (`pictureHost`, LLP 1123
    /// D13), and the extension ends while the fill is lent.
    private func lendFill() {
        guard lentFrom == nil, let node = invoker, node.glassBody == nil, node.extras?.lentFill == nil,
              let fill = node.pictureHost.backgroundColor, fill.alpha > 0 else { return }
        let lent = CAShapeLayer()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        node.layer.insertSublayer(lent, at: 0)
        node.more.lentFill = lent
        node.applyBoxLayer()
        node.applyExtension()
        CATransaction.commit()
        lentFrom = node
    }
    /// The fill back on the invoker's layer as the box paints it now: a
    /// background the page changed or cleared meanwhile stays as it is.
    private func returnFill() {
        guard let node = lentFrom else { return }
        lentFrom = nil
        guard let lent = node.extras?.lentFill else { return }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        node.more.lentFill = nil
        lent.removeFromSuperlayer()
        node.applyBoxLayer()
        node.applyExtension()
        CATransaction.commit()
    }
    // An invoker hidden or out of the window (unmounted while its menu
    // showed) has no preview: UIKit's default, nil outside a window. If this
    // overlay itself left its window before presentation finished, dismiss
    // the interaction so UIKit does not build a default preview on a detached view.
    override func contextMenuInteraction(_ interaction: UIContextMenuInteraction, previewForHighlightingMenuWithConfiguration configuration: UIContextMenuConfiguration) -> UITargetedPreview? {
        guard window != nil else { interaction.dismissMenu(); return nil }
        if let preview = invoker.flatMap({ LiftTarget.preview(of: $0) }) { lendFill(); return preview }
        return super.contextMenuInteraction(interaction, previewForHighlightingMenuWithConfiguration: configuration)
    }
    override func contextMenuInteraction(_ interaction: UIContextMenuInteraction, previewForDismissingMenuWithConfiguration configuration: UIContextMenuConfiguration) -> UITargetedPreview? {
        guard window != nil else { interaction.dismissMenu(); return nil }
        if let preview = invoker.flatMap({ LiftTarget.preview(of: $0) }) { return preview }
        return super.contextMenuInteraction(interaction, previewForDismissingMenuWithConfiguration: configuration)
    }
    override func contextMenuInteraction(_ interaction: UIContextMenuInteraction, willDisplayMenuFor configuration: UIContextMenuConfiguration, animator: UIContextMenuInteractionAnimating?) {
        super.contextMenuInteraction(interaction, willDisplayMenuFor: configuration, animator: animator)
        focus?.setAside()
        self.menuConfiguration = configuration
        isMenuOpen = true
        toggled?(true)
    }
    override func contextMenuInteraction(_ interaction: UIContextMenuInteraction, willEndFor configuration: UIContextMenuConfiguration, animator: UIContextMenuInteractionAnimating?) {
        super.contextMenuInteraction(interaction, willEndFor: configuration, animator: animator)
        guard self.menuConfiguration === configuration else { return }
        releasePress()
        if isMenuOpen { isMenuOpen = false; toggled?(false) }
        let ended: () -> Void = { [weak self] in
            guard let self, self.menuConfiguration === configuration else { return }
            self.menuConfiguration = nil
            self.returnFill()
            self.focus?.restore()
        }
        guard let animator else { ended(); return }
        animator.addCompletion(ended)
    }
}
#endif
