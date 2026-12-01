// One UIView per kernel node (the UIKit presenter's node — the AppKit
// presenter's shape on UIKit, LLP 1008 §9): nothing flips (UIKit's origin
// is the top-left already); a scroll container is a UIScrollView; a press
// is a touch down and up inside the bounds, and a touch on a node without
// a handler goes up the responder chain as a DOM click bubbles; transforms
// and opacity come from presentation values, about the center. Everything
// a node reaches beyond itself — the text engine, the canvases, the web
// views — it reaches through its presenter's session (LLP 1031 D1).
#if os(iOS) || os(tvOS)
import ImageIO
import UIKit

package final class NodeView: UIView, UITextViewDelegate, UITextFieldDelegate, UIScrollViewDelegate, UIGestureRecognizerDelegate {
    /// The kernel's id; a parked view takes a new row's and a new incarnation (`NodePool`, LLP 1068 §4.9).
    package var id: UInt32
    // The flags, together after `id`: each `Bool` between wider fields
    // took a word of its own, and every view pays its stored properties
    // (a 768-byte block, from 1,024).
    var intersectListening = false
    var clipboardListening = false
    var paintLifted = false
    var paintGhost = false
    /// The box is `draw(_:)`'s to paint: Core Animation cannot say it (`applyBoxLayer`).
    var boxDrawn = false
    /// The key is set and paints the whole paragraph (not a band of it).
    private(set) var textRasterWhole = false
    var textRasterReady = false { didSet { if oldValue != textRasterReady { presenter?.noteOwedText(self) } } }
    var textRasterFailed = false { didSet { if oldValue != textRasterFailed { presenter?.noteOwedText(self) } } }
    /// `draw(_:)` painted fallback text into this view's backing store while no raster was shown.
    var drewFallbackText = false
    var proseMarker: CATextLayer?
    var textLayoutValid = false
    /// Whether a frame has shown it where it is (`Presenter.showed`).
    var shown = Shown.uncopied
    /// What the host's own writers hid (a covered route, a tab a native control
    /// stands in for, a placement); a `display: none` box is hidden besides, as
    /// CSS removes it with its subtree, or its texts paint at its 0×0 frame's
    /// origin (recipes F19). Reading says whether it is hidden, for either reason.
    private var hostHidden = false
    var groupedOwner = false
    package var pressed = false { didSet { if pressed != oldValue { pressChanged() } } }
    /// A surface control's focus from its touch (SurfaceInput), which the
    /// author did not ask for: it does not keep a later autofocus off
    /// (Accessibility). Tab and `focus(id)` clear it (`chooseFocus`).
    package var focusedBySurfaceTouch = false
    /// A native swipe row's scroll container (`swipeContent`, LLP 1008 §9)
    /// waits for its UIScrollView. UIKit's swipe cell, not the scroll, takes
    /// the row's touches (`SwipeActionsHost`), and a closed row's content
    /// sits at the scroll's start, as it does at rest on the web: the
    /// children live in the node itself, clipped as the scroll would clip
    /// them. The scroll view comes when something needs it (`needScroll`):
    /// the swipe host refusing the row (the scroll is then the swipe), an
    /// authored scroll position or `scroll` handler, the agent's wheel, a
    /// reveal. A list builds each row without a scroll view, its
    /// recognizers, and its registration with the window.
    var swipeOwner = false { didSet { if oldValue && !swipeOwner { syncScroll() } } }
    private(set) var scrollNeeded = false
    package var incarnation = NodePool.issue()
    /// Bumped where a touch's press contact here is cancelled for good
    /// (moved, out of the window, disabled, made inert): a captured agent
    /// press (`PressPath`) ends there too, even if the change is undone.
    var pressEpoch: UInt64 = 0
    var pressCancellationEpoch: UInt64 = 0
    weak var recognizedPress: RecognizedPress?
    // Twice the kernel rank; transients never overwrite the authored answer.
    var rank: Int64 = 0
    weak var paintParent: PaintView?
    let firstDraw: DrawReceipt?
    package let kind: String
    package var inlineText: [InlineText] = [] { didSet { hasInlineContextPopover = inlineText.contains { $0.props["contextPopover"]?.isEmpty == false }; hasInlineLink = inlineText.contains { $0.props["href"].map(NodeView.hasLinkMenu) == true } } }
    /// A run names a context popover, or is a link with the host's own menu (`hasLinkMenu`): read for every paragraph each batch (`ContextMenuHost.sync`).
    private(set) var hasInlineContextPopover = false, hasInlineLink = false
    /// The rarely set fields (`NodeExtrasIOS.swift`); nil until one is set.
    var extras: NodeExtras?
    /// A box's gradient and shadows (`NodePaintExtras`); nil until one is set.
    var paintExtras: NodePaintExtras?
    /// A transform, an image, paint ghosts, a scroll's extent (`NodeAside`); nil until one is set.
    var aside: NodeAside?
    package override class var layerClass: AnyClass { NodeLayer.self }
    /// A uniform border under the children, where they can reach it.
    var boxBorder: CALayer?
    /// A paragraph's specs and raster, apart from the view (`TextSpecs`);
    /// nil for a node that never had text.
    var specs: TextSpecs?
    var textRasterKey: TextRasterKey? {
        get { specs?.rasterKey }
        set {
            if newValue != nil || specs != nil { textMore.rasterKey = newValue }
            textRasterWhole = newValue.map { $0.clip == nil } ?? false
            presenter?.noteOwedText(self)
        }
    }
    package var props: [String: String] = [:] { didSet { presenter?.propsChanged(self) } }
    package var style: NodeStyle = [:] {
        didSet { if oldValue["display"] != style["display"] { Self.scrollLayoutEpoch &+= 1 } }
    }
    /// Whether the host hid this view, whatever CSS's `display` says: what a
    /// projection or a placement saves and restores, since `isHidden` also
    /// reads `display: none` (review B1: restoring that wrote CSS's bit into
    /// the host's and kept the view hidden once it was displayed). Setting it
    /// is the host's word even while `display: none` hides the view, where the
    /// `isHidden` setter reads a hide as a restored save and drops it.
    package var hiddenByHost: Bool {
        get { hostHidden }
        set { hostHidden = newValue; isHidden = newValue }
    }
    package override var isHidden: Bool {
        get { super.isHidden }
        set {
            // Writing back "hidden" that only CSS's `display: none` made is not
            // the host's word (a save of `isHidden` restored; review B1): a
            // projection that means it hides again on its next pass, or sets
            // `hiddenByHost` once.
            let css = style["display"]?.string == "none" || props["fixedHidden"] == "true"
            if !(newValue && css && !hostHidden && super.isHidden) { hostHidden = newValue }
            let hidden = hostHidden || css
            // UIKit's setter walks the subtree's backdrop masks and accessibility
            // even when the value stands (a list hiding its hidden sections every batch).
            guard super.isHidden != hidden else { return }
            super.isHidden = hidden; if !hidden { presenter?.shownAgain(self); materializeAppearingGlass() }
            if scrollView != nil { presenter?.keyboardToolbars.backendChanged() }
        }
    }
    package var handlers: Set<String> = [] {
        didSet {
            trackClipboardHandlers(true)
            trackIntersections()
            updateContextGestures()
            updateSwipeGesture()
            updateLayoutPan()
            updateMaterial()
            updateRefresh()
            if handlers.contains("scroll") || handlers.contains("scrollend") { needScroll() }
            #if !os(tvOS)
            updateDiscreteSwipe()
            updateReportingPinch()
            if handlers.contains("hover"), hoverRecognizer == nil {
                let g = UIHoverGestureRecognizer(target: self, action: #selector(hovering(_:)))
                // Hover observes pointer movement; it must never hold or cancel
                // finger events while a node is removed by a URL replacement.
                g.delaysTouchesBegan = false
                g.delaysTouchesEnded = false
                g.cancelsTouchesInView = false
                addGestureRecognizer(g)
                hoverRecognizer = g
            }
            #endif
            video?.update() // the media events the player reports
        }
    }
    package func allowsTouchPan(_ velocity: CGPoint) -> Bool {
        let action = style["touch_action"]?.string ?? "auto"
        if action == "auto" || action == "manipulation" { return true }
        let values = action.split(separator: " ")
        if abs(velocity.x) > abs(velocity.y) {
            return values.contains("pan-x") || values.contains(velocity.x < 0 ? "pan-right" : "pan-left")
        }
        return values.contains("pan-y") || values.contains(velocity.y < 0 ? "pan-down" : "pan-up")
    }
    func updateSwipeGesture() {
        if SwipeRecognition.hears(handlers), swipeRecognizer == nil {
            let gesture = UIPanGestureRecognizer(target: self, action: #selector(swiping(_:)))
            #if !os(tvOS)
            gesture.maximumNumberOfTouches = 1
            #endif
            gesture.delegate = self
            addGestureRecognizer(gesture)
            swipeRecognizer = gesture
        } else if !SwipeRecognition.hears(handlers), let gesture = swipeRecognizer {
            let prior = swipeHold; swipeHold = nil
            DispatchQueue.main.async { prior?.cancel() }
            removeGestureRecognizer(gesture)
            swipeRecognizer = nil
        }
    }
    package override func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        if gesture === layoutPanRecognizer, let pan = gesture as? UIPanGestureRecognizer {
            guard SwipeInput.allows(self) else { return false }
            let action = style["touch_action"]?.string ?? "auto"
            // An explicit native pan axis belongs to the scroller. Keep the
            // existing unqualified pan behavior for auto and manipulation.
            if action == "auto" || action == "manipulation" { return true }
            let velocity = pan.velocity(in: self)
            let direction = velocity == .zero ? pan.translation(in: self) : velocity
            return direction == .zero || !allowsTouchPan(direction)
        }
        if let reorder = presenter?.reorders.shouldBegin(self, gesture) { return reorder }
        if let drag = DragLink.installed?.shouldBegin(self, gesture) { return drag }
        if gesture === discreteSwipe { return SwipeInput.allows(self) }
        if gesture === swipeRecognizer, let pan = gesture as? UIPanGestureRecognizer {
            let velocity = pan.velocity(in: window)
            // Where the finger landed: the translation leaves out the travel
            // before recognition, so a swipe from x = 2 read as starting past
            // the edge and a back swipe over a message became a reply.
            let start = swipeDownX ?? pan.location(in: window).x - pan.translation(in: window).x
            return !disabled && start >= Gesture.edge && SwipeRecognition.accepts(x: Double(velocity.x), y: Double(velocity.y), presentedX: Double(translate.x), right: handlers.contains("swiperight"), left: handlers.contains("swipeleft")) && !allowsTouchPan(velocity)
        }
        return super.gestureRecognizerShouldBegin(gesture)
    }
    @objc func swiping(_ gesture: UIPanGestureRecognizer) {
        let translation = Double(gesture.translation(in: window).x)
        switch gesture.state {
        case .began:
            swipeHold?.cancel()
            swipeOrigin = translation
            swipeHold = SwipeHold(self)
        case .changed:
            guard let hold = swipeHold else { return }
            let delta = translation - swipeOrigin
            guard hold.move(delta) else { hold.cancel(); swipeHold = nil; return }
            let armed = hold.armed(delta)
            #if os(tvOS)
            swipeArmed = armed
            #else
            if armed != swipeArmed { swipeFeedback.selectionChanged(); swipeArmed = armed }
            #endif
        case .ended, .cancelled, .failed:
            let hold = swipeHold; swipeHold = nil; swipeArmed = false
            hold?.finish(displacement: translation - swipeOrigin,
                fingerVelocity: Double(gesture.velocity(in: window).x), cancel: gesture.state != .ended)
        default: break
        }
    }
    package func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        if CanvasInputs.owns(touch.view) { return false }
        if gestureRecognizer === swipeRecognizer, gestureRecognizer.numberOfTouches == 0 { swipeDownX = touch.location(in: window).x }
        if stopsAtPress(gestureRecognizer), pressBoundary(touch, presses: gestureRecognizer !== layoutPanRecognizer) { return false } // LLP 1057.001 rule 3
        #if os(iOS)
        if gestureRecognizer === contextRecognizer, !hearsLongPress(on: touch.view, at: touch.location(in: self)) { return false }
        #endif
        if hitsNativeEditor(touch.view) { return false }
        var hit = touch.view
        while let current = hit, current !== self {
            #if os(iOS)
            if gestureRecognizer === heightRecognizer, let scroll = current as? UIScrollView,
               let sheet = gestureRecognizer as? SheetScrollGesture {
                if scroll === scrollView { return sheet.receive(touch, in: scroll) }
                if let rail = scroll as? ScrollView, rail.scrollsX && !rail.scrollsY {
                    hit = current.superview
                    continue
                }
            }
            #endif
            if (gestureRecognizer === heightRecognizer || gestureRecognizer === transformRecognizer || gestureRecognizer === transformContact?.pinchRecognizer), current is UIScrollView { return false }
            hit = current.superview
        }
        if gestureRecognizer === transformRecognizer { transformContact?.panReceived(touch, at: touch.location(in: window)) }
        return true
    }
    /// A nested editor owns its selection gestures, including read-only
    /// text. Plain gestures and native context menus use the same boundary.
    package func hitsNativeEditor(_ view: UIView?) -> Bool { Self.nativeEditor(view, below: self) }
    /// Whether `view` is in a native editor's view below `boundary`, which
    /// owns its selection gestures.
    static func nativeEditor(_ view: UIView?, below boundary: UIView) -> Bool {
        var hit = view
        while let current = hit, current !== boundary {
            if current is UITextView || current is UITextField { return true }
            hit = current.superview
        }
        return false
    }
    /// Whether a touch on `view` is native input's, which an ancestor's
    /// long press or double tap never takes, below `boundary`: a canvas that
    /// takes its own touches (`CanvasInputs`), or a native editor.
    static func nativeInputOwns(_ view: UIView?, below boundary: UIView) -> Bool {
        CanvasInputs.owns(view) || nativeEditor(view, below: boundary)
    }
    weak package var presenter: Presenter? {
        didSet {
            trackIntersections(previous: oldValue)
            if clipboardListening { oldValue?.clipboardHandlerCount -= 1; clipboardListening = false }
            trackClipboardHandlers(true)
            oldValue?.owedText.remove(id)
            oldValue?.movingText.remove(id)
            presenter?.noteOwedText(self)
        }
    }
    /// The actual scroll port; a native list supplies its collection view.
    /// `scroll` remains the plain scroller that holds authored children.
    package var scrollView: UIScrollView? { extras?.nativeScrollView ?? scroll }
    package var scrollsVertically: Bool { ["scroll", "auto"].contains(style["overflow_y"]?.string ?? "") }
    package var ownsScrollDelegate: Bool {
        guard let sv = scrollView else { return false }
        return sv.delegate === (extras?.nativeScrollView == nil ? self : extras?.nativeScrollDelegate)
    }
    package var scroll: ScrollView? {
        didSet {
            if scrollView == nil { presenter?.scrollers.remove(id) }
            else { presenter?.scrollers.insert(id) }
            if scroll !== oldValue && extras?.nativeScrollView == nil { presenter?.keyboardToolbars.backendChanged() }
        }
    }
    package var placementHidden: Bool {
        get { extras?.placementHidden ?? false }
        set {
            let oldValue = placementHidden
            if newValue || extras != nil { more.placementHidden = newValue }
            if newValue { Self.placedViews.add(self) }
            if placementHidden && !oldValue { more.hiddenBeforePlacement = hiddenByHost }
            if placementHidden { isHidden = true }
            else if oldValue { isHidden = extras?.hiddenBeforePlacement ?? false }
            accessibilityElementsHidden = hidesAccessibility
        }
    }
    /// Off the accessibility tree: projected away, inert, or `aria-hidden`.
    package var hidesAccessibility: Bool {
        placementHidden || props["inert"] == "true" || props["accessibilityElementsHidden"] == "true"
    }
    /// The assigned flag before placeholder suppression, for save and restore.
    package var storedAccessibilityElementsHidden: Bool { super.accessibilityElementsHidden }
    package override var accessibilityElementsHidden: Bool {
        get { super.accessibilityElementsHidden || isEmptyPanelPlaceholder || presenter?.navigation.searchCovers(self) == true }
        set { super.accessibilityElementsHidden = newValue }
    }
    /// Marked before `becomeFirstResponder` runs: its `focus` handler can
    /// mount an autofocus field, whose pass must see the mark.
    @discardableResult
    func takeSurfaceTouchFocus() -> Bool {
        focusedBySurfaceTouch = true
        if becomeFirstResponder() { return true }
        focusedBySurfaceTouch = false
        return false
    }
    /// The press's feedback (LLP 1061 D2) and the author's pressed paint
    /// (D7), made at a node's first press: most nodes are never pressed, and
    /// inline the two were 200 of a node's 1,336 bytes, a 1,536-byte block
    /// where without them it takes one of 1,280.
    private final class Pressing {
        var feedback = PressFeedback()
        var paint = PressPaint()
    }
    private var pressing: Pressing?
    private var pressingMade: Pressing {
        if let pressing { return pressing }
        let made = Pressing()
        pressing = made
        return made
    }
    var press: PressFeedback {
        get { pressing?.feedback ?? PressFeedback() }
        set { if pressing != nil || !newValue.atRest { pressingMade.feedback = newValue } }
        _modify {
            if let pressing { yield &pressing.feedback; return }
            var feedback = PressFeedback()
            yield &feedback
            if !feedback.atRest { pressingMade.feedback = feedback }
        }
    }
    var pressPaint: PressPaint {
        get { pressing?.paint ?? PressPaint() }
        set { if pressing != nil || !newValue.atRest { pressingMade.paint = newValue } }
        _modify {
            if let pressing { yield &pressing.paint; return }
            var paint = PressPaint()
            yield &paint
            if !paint.atRest { pressingMade.paint = paint }
        }
    }
    package var disabled: Bool { props["disabled"] == "true" }
    /// HTML inertness covers the subtree, including direct agent activation.
    package var inert: Bool { presenter?.modals.inertBehind(self) == true || presenter?.navigation.searchCovers(self) == true || authoredInert }
    /// Inert by an `inert` attribute at or above it, whatever is presented:
    /// what an event bubbling out of a presentation still reaches.
    package var authoredInert: Bool {
        // Its logical ancestors, a presented route's included (LLP 1123 D2)
        (presenter?.logicalAncestry(of: self) ?? sequence(first: self as UIView, next: \.superview))
            .contains { ($0 as? NodeView)?.props["inert"] == "true" }
    }
    /// Images loaded since launch (smoke reporting).
    /// The session's text engine (LLP 1031 D12: the catalog is the session's).
    package var text: TextEngine? { presenter?.session?.text }
    package var canvases: Canvases? { presenter?.session?.canvases }

    /// A node with focus, blur, or key handlers takes the focus (an input's
    /// field does by itself): the web's rule that only a focusable element
    /// hears these. Keys come from a hardware keyboard (`pressesBegan`).
    /// UIKit's focus search finds what UIKit can focus (`FocusSearch`).
    package override func didAddSubview(_ subview: UIView) { super.didAddSubview(subview); if subview !== extras?.boxExtension?.view { keepExtensionLast(); if subview !== metal { FocusSearch.joined(subview) } } }
    /// A hidden element is not exposed. Children stay in the tree: this is
    /// not `accessibilityElementsHidden`, which would hide them too.
    package override var isAccessibilityElement: Bool {
        get {
            guard kind == "native" else { return accessibilityExposed && (super.isAccessibilityElement || isTableCellElement) }
            // A native module's box (LLP 1024): the module's own elements
            // when its view has some; else the box, named by the Contract.
            return accessibilityExposed && (super.isAccessibilityElement || authoredLabel != nil) && presenter?.session?.natives.speaksForItself(self) != true
        }
        set { super.isAccessibilityElement = newValue }
    }
    /// Semantic groups name their contents without combining their accessible elements.
    package override var accessibilityContainerType: UIAccessibilityContainerType {
        get { authoredContainerType ?? super.accessibilityContainerType }
        set { super.accessibilityContainerType = newValue }
    }
    /// It hears focus, blur, keys or clipboard events (`focusEvents`), names a tabindex, or is a canvas taking input
    private var asksForFocus: Bool { presenter?.reorders.takesKeys(self) == true || explicitTabIndex != nil || canvases?.wantsInput(id) == true || !handlers.isDisjoint(with: Self.focusEvents) }
    /// A tap focuses only a node that asked for focus: UIKit's buttons never become first responder from a
    /// touch, though Tab and `focus(id)` reach them
    var focusesOnPress: Bool { canBecomeFirstResponder && asksForFocus }
    package override var canBecomeFirstResponder: Bool { !formDisabled && !inert && !cssVisibilityHidden && !isHidden && field == nil && textArea == nil && (kind == "button" || isNativeButton || isRadio || asksForFocus) }
    package override func becomeFirstResponder() -> Bool {
        guard !formDisabled, !inert, !cssVisibilityHidden, !keepsFocus(from: self) else { return false }
        let ok = super.becomeFirstResponder()
        if ok { presenter?.collections.pinsChanged(); inputCanvas?.canvasInput?.focused() }
        if ok, presenter?.menus.focus.quiet != true { presenter?.focus(id) } // a menu's set-aside focus returns quietly (MenuFocusIOS)
        return ok
    }
    package override func resignFirstResponder() -> Bool {
        let ok = super.resignFirstResponder()
        if ok { showFocusRing(false) }
        if ok { presenter?.collections.pinsChanged() }
        if ok && !isSurfaceControl { inputCanvas?.canvasInput?.blur() }
        if ok { inputCanvas?.canvasInput?.focusLeft() }
        if ok, presenter?.menus.focus.quiet != true { presenter?.blur(id) }
        return ok
    }
    #if os(iOS)
    /// A focused node is not text entry, as the view's shortcut focus is not
    /// (ExactViewIOS): a menu that reloads its responder's input views (a
    /// `select`'s) raised the software keyboard over its options once a
    /// press had left a button focused (polls, LLP 1116 D2). A canvas
    /// taking input keeps the system's.
    private static let noKeyboard = UIView(frame: .zero)
    package override var inputView: UIView? { isFirstResponder && canvases?.wantsInput(id) != true ? Self.noKeyboard : nil }
    #endif
    /// A hardware keyboard's Tab and Shift-Tab move the focus through the
    /// sequential order, as macOS's key-view loop does (`Presenter.moveFocus`);
    /// Enter and Space then press (`pressesBegan`). UIKit gives text inputs a
    /// Tab of their own, so these take priority; the web's Tab leaves a
    /// textarea too. A field's or textarea's chain reaches its node's.
    package override var keyCommands: [UIKeyCommand]? { (super.keyCommands ?? []) + NodeView.tabCommands }
    static let tabCommands: [UIKeyCommand] = [(UIKeyModifierFlags(), #selector(NodeView.focusNextNode)), (.shift, #selector(NodeView.focusPreviousNode))].map {
        let command = UIKeyCommand(input: "\t", modifierFlags: $0.0, action: $0.1)
        command.wantsPriorityOverSystemBehavior = true
        return command
    }
    @objc func focusNextNode() { presenter?.moveFocus(backward: false) }
    @objc func focusPreviousNode() { presenter?.moveFocus(backward: true) }
    /// The ring a keyboard-focused control shows, as the web's `:focus-visible`
    /// and AppKit's focus ring do: drawn when Tab moved the focus here, never
    /// for a touch, and inside the box so no clip hides it; none for `outlineNone`.
    func showFocusRing(_ shown: Bool) {
        guard shown, !isNativeTextControl, !outlineNone else { focusRing?.removeFromSuperlayer(); focusRing = nil; return }
        let ring = focusRing ?? CAShapeLayer()
        #if os(tvOS)
        // Across a room the ring stands clear of the content: outside the box, padded and rounded.
        ring.path = UIBezierPath(roundedRect: clipsToBounds ? bounds.insetBy(dx: 2, dy: 2) : bounds.insetBy(dx: -10, dy: -5), cornerRadius: 12).cgPath
        #else
        ring.path = roundedPath(in: bounds.insetBy(dx: 1.5, dy: 1.5), inset: 1.5).cgPath
        #endif
        ring.fillColor = nil
        #if os(tvOS)
        // tvOS tints white; the ring must read across a room.
        ring.strokeColor = UIColor.systemBlue.cgColor
        ring.lineWidth = 4
        #else
        ring.strokeColor = tintColor.cgColor
        ring.lineWidth = 3
        #endif
        if ring.superlayer !== layer { layer.addSublayer(ring) }
        focusRing = ring
    }
    package override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        #if os(tvOS)
        if remoteSelect(presses, down: true) { return }
        #endif
        let presses=pressedControls(presses,down:true)
        if presses.isEmpty {return}
        // The focus's `key` handlers and its ancestors' (KeyEvents.swift); an
        // ancestor UIKit passes the presses up to dispatches none again. In a
        // world's canvas they hear a key before the world, and one that
        // prevents it keeps it, as macOS's `routeKey` and the web order them
        // (the platformer's diary, R8).
        let name = presses.first?.key.map(NodeView.keyName)
        let held = presses.first?.key.map { KeyCodes.held($0.modifierFlags) } ?? ""
        if !formDisabled, isFirstResponder, let key = presses.first?.key, let name, hardwareKey(key, down: true) || presenter?.controls.roleKey(self, name, held: held) == true || presenter?.controls.radioKey(self, name, held: held) == true { return }
        if inputCanvas?.canvasInput?.presses(presses, down: true, source: self) == true { return }
        if let name, activateKey(name) { return }
        super.pressesBegan(presses, with: event)
    }
    package override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        #if os(tvOS)
        if remoteSelect(presses, down: false) { return }
        #endif
        let presses=pressedControls(presses,down:false)
        if presses.isEmpty {return}
        // The release's `keyup` handlers, as `pressesBegan` the down's.
        if !formDisabled, isFirstResponder, let key = presses.first?.key { _ = hardwareKey(key, down: false) }
        if inputCanvas?.canvasInput?.presses(presses, down: false, source: self) != true { super.pressesEnded(presses, with: event) }
    }
    package override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let presses=pressedControls(presses,down:false)
        if presses.isEmpty {return}
        if inputCanvas?.canvasInput?.presses(presses, down: false, source: self) != true { super.pressesCancelled(presses, with: event) }
    }
    /// A pointer over the node (an iPad's trackpad or mouse; a phone has
    /// none): `hover` in and out.
    var hadFormActionRefs = false
    var actionSummary: UIAccessibilityElement?
    package override var accessibilityElements: [Any]? {
        get { textAccessibilityChildren() ?? childrenWithActions(tableElementsInDrawnOrder ?? super.accessibilityElements ?? presenter?.navigation.lifted?.accessibilityElements(of: self) ?? NodeView.emptyBoxAccessibility(of: self)) }
        set { super.accessibilityElements = newValue }
    }
    /// A text field's Enter as a key (its characters are its `input`, the
    /// Enter commits its `change`), then what Return does (`textFieldShouldReturn`).
    package func textFieldShouldBeginEditing(_ textField: UITextField) -> Bool { applyPadBar(); return !disabled && !inert }
    package func textViewShouldBeginEditing(_ textView: UITextView) -> Bool { !disabled && !inert }

    package func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        presenter?.focusAsked = nil
        guard !disabled, !inert else { return false }
        // The software keyboard's Return is a key the handlers hear first (a
        // hardware one's they heard in `pressesBegan`); prevented, it neither
        // commits nor submits.
        if (textField as? TextField)?.heard != "Enter", presenter?.keyDown(at: self, "Enter") == true { return false }
        presenter?.commitEdit(id, textField.text ?? "", change: handlers.contains("change"))
        // Return runs the field's `submit`, then puts the keyboard away, as
        // a hand-built field's delegate resigns it (LLP 1115.000 D9.2),
        // unless that action focused this field again: "add another" keeps
        // the keyboard and never lets go of it on the way. Next moves to the
        // next field instead, and from the last one puts the keyboard away,
        // but only from where the action left the focus. When another field
        // took the keyboard, or a `focus()` waits to be delivered (a field
        // not mounted yet, a transition, a sheet presenting), the action
        // moved the focus and Next adds nothing; Android returns there too
        // if a handler moved the focus (`hosted.rs`). A refused or cancelled
        // `focus()` moved nothing, and nor did one on this field.
        if handlers.contains("submit") { presenter?.submit(id) }
        if props["enterKeyHint"] == "next", textField.isFirstResponder, presenter?.pendingFocusNode == nil,
           presenter?.focusNextField(after: self) == true { return false }
        if presenter?.focusAsked !== self, textField.isFirstResponder { textField.resignFirstResponder() }
        return false
    }

    // A symbol's box is Exact's; UIKit renders its glyph, including pixel alignment.
    func clearSymbol() {
        symbolView?.removeFromSuperview(); symbolView = nil; symbolKey = nil; symbolFound = false
    }
    func updateSymbol() {
        guard kind == "image", let source = imageSource, source.hasPrefix("symbol:") else { return }
        let name = props["symbolName"] ?? "", points = number("font_size", PageFacts.defaultRootFontSize), weight = number("font_weight", 400)
        let key = "\(source):\(name):\(points):\(weight):\(symbolLookKey)" + (props["symbolFillRule"].map { ":\($0)" } ?? "")
        if symbolKey != key {
            symbolKey = key; loadGeneration += 1
            let generation = loadGeneration
            image = name.isEmpty ? faceSymbol.flatMap { FaceSymbol.image($0, points: points) } : symbolImage(name, symbolShape(SymbolMeasure.configuration(points: points, weight: weight)))
            symbolFound = image != nil; if points <= 0 { image = nil }
            if name.isEmpty, props["symbolPath"] == nil, props["symbolAsset"] == nil, !source.hasPrefix("symbol:sf/"), source != "symbol:", symbolRefusal != source { symbolRefusal = source; presenter?.session?.log("image \(sourceWithoutQuery(source)) refused: unknown symbol role") }
            if !name.isEmpty || props["symbolAsset"] != nil || source.hasPrefix("symbol:sf/") || source == "symbol:" { symbolRefusal = nil }
            let leaf = symbolView ?? UIImageView()
            if symbolView == nil { symbolView = leaf; (clipBox ?? self).addSubview(leaf) }
            // What the image says is its node's (`aria-label`), never the
            // name UIKit gives the symbol, which a cell gathering its
            // children's words would read ("checkmark.circle" is "selected").
            SymbolEffectState.of(leaf).clearPathTemplate()
            showSymbol(image, on: leaf); leaf.isAccessibilityElement = false; leaf.accessibilityElementsHidden = true; leaf.isUserInteractionEnabled = false
            // The symbol's size when the kernel's measurer could not say
            presenter?.queueIntrinsicSize(self, generation: generation, (props["symbolAsset"] != nil || props["symbolPath"] != nil) ? image?.size : SymbolMeasure.size(name, points: points, weight: weight))
        }
        symbolView?.preferredSymbolConfiguration = symbolConfiguration(SymbolMeasure.configuration(points: points, weight: weight))
        if let leaf = symbolView { applySymbolEffect(leaf) }
        layoutSymbol()
    }

    /// The view is gone: no load in flight may report for it.
    package func forget() {
        layoutHits = nil
        if let outer = pageScroller { KeyboardDrag.bind(outer, to: nil) } // the scroller that scrolled for it is no longer its
        ControlBars.detach(self)
        holdGone() // out of the map: a hold on it is let go (HeldState.swift)
        cancelPressContact()
        let previousTransform = transformHold; transformHold = nil
        DispatchQueue.main.async { previousTransform?.cancel() }
        let previousHeight = heightHold; heightHold = nil
        DispatchQueue.main.async { previousHeight?.cancel() }
        let prior = swipeHold; swipeHold = nil
        DispatchQueue.main.async { prior?.cancel() }
        presenter?.forgetParagraph(self)
        cancelSurfaceControls()
        invalidateText()
        cachedTextLayout = nil
        dropTextRaster()
        loadGeneration += 1
        presenter?.session?.rasters?.cancel(id)
        buttonRasterView = nil
        raster = nil
        imageSource = nil
        clearSymbol()
        image = nil
        video?.invalidate(); video = nil
        destroyEmbedded()
        web = nil
        presenter = nil
    }

    deinit {
        if clipboardListening { presenter?.clipboardHandlerCount -= 1 }
        if intersectListening { presenter?.intersectHandlerCount -= 1 }
    }

    init(id: UInt32, kind: String, presenter: Presenter) {
        self.id = id
        firstDraw = presenter.session?.drawReceipt()
        self.kind = kind
        self.presenter = presenter
        super.init(frame: .zero)
        // The box's background is the layer's (`applyBoxLayer`), never
        // UIView's: UIKit would reapply its own on a trait change.
        isOpaque = false
        // A frame change repaints at the new width instead of stretching stale pixels.
        contentMode = .redraw
        if kind == "canvas", let m = SurfacesLink.installed?.makeMetalView() {
            metal = m
            addSubview(m)
            let o = PlainView(frame: .zero)
            o.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            addSubview(o)
            overlay = o
            Self.canvasOverlays.add(o)
        }
        if kind == "textarea" { makeTextArea() }
        if kind == "input" { if presenter.fieldsWaiting.contains(id) { fieldWaits = true } else { makeField() } }
        if kind == "video" || kind == "native" { presenter.leaves?.embed(self) } // a video's player, a module's box (LLP 1068 §5.1); a web view waits for the props (`embedFrame`)
    }
    required init?(coder: NSCoder) { nil }

    /// Platform colours follow contrast and level too (LLP 1095 D5). UIKit
    /// keeps a registry of about 700 bytes for each view that registers for
    /// trait changes; this override hears the same changes for none.
    @available(iOS, deprecated: 17.0)
    @available(tvOS, deprecated: 17.0)
    package override func traitCollectionDidChange(_ previous: UITraitCollection?) {
        super.traitCollectionDidChange(previous)
        guard let previous, SystemColor.resolvesDifferently(previous, traitCollection) else { return }
        // A control's accent, a tablist's tint and a grouped list's
        // switches resolve per appearance in their projections.
        if kind == "control" || kind == "list" || ["tablist", "radiogroup"].contains(props["accessibilityRole"] ?? "") {
            presenter?.requestProjectionSync()
        }
        paragraphOwner.invalidateText()
        paragraphOwner.setNeedsDisplay()
        applyStyle(style); refreshGroupedSeparator()
        presenter?.flats.appearanceChanged(id)
        // Its paint motion resolves in its own appearance (LLP 1062 D4),
        // a `color-scheme` above it included (LLP 1034 §8).
        presenter?.session?.noteAppearance(self)
        // An `svg`'s paints are resolved into its scene's layers.
        presenter?.svg?.reappear(id, dark: drawsDark, clock: presenter?.session?.clock, tint: viewTint)
        presenter?.requestTextPublication()
        if let presenter, superview === presenter.root { presenter.paintCanvas() }
    }

    package override func willMove(toWindow newWindow: UIWindow?) {
        if isParagraph { presenter?.movingText.insert(id) }
        super.willMove(toWindow: newWindow)
    }

    package override func didMoveToWindow() {
        presenter?.movingText.remove(id)
        presenter?.noteOwedText(self)
        super.didMoveToWindow()
        if window == nil { pressEpoch &+= 1 }
        ControlBars.moved(self)
        // Focused by its autofocus and moved out of the window in the same
        // turn, which resigned it: a sheet's route going into the controller
        // UIKit presents, a grouped list's row into its cell. Its autofocus
        // runs again where it lands, as a hand-built form's field made first
        // responder on present keeps the keyboard.
        if window == nil, let presenter, presenter.autofocusedThisTurn === self {
            presenter.autofocusedThisTurn = nil
            presenter.autofocusProcessed.remove(ObjectIdentifier(self))
        }
        if window == nil, pressContact?.routesBubbledPress == true { cancelPressContact() }
        presenter?.transformGeometry.changed()
        presenter?.videoVisibility?.changed(); presenter?.unshown(self)
        if window != nil {
            presenter?.flushPendingFocus(); presenter?.elementScrolls.flush(); materializeJoiningGlass(); refreshTextForAppearance()
            if let presenter, !presenter.applying, scrollView?.bounds.isEmpty == false,
               presenter.collections.snapshot(id)?.atEnd == true {
                presenter.collections.changed(id, user: false)
                presenter.collections.flushIfNeeded()
            }
        }
        if window == nil, textRaster != nil { DispatchQueue.main.async { [weak self] in self?.dropTextRasterOffWindow() } }
    }
    /// Glass content participates in UIKit's interactive effect. Other
    /// materials remain background siblings of the authored children. A
    /// glass group is innermost (`GlassGroup.swift`).
    package var container: UIView { glassGroupView?.contentView ?? baseContainer }
    /// Where layout put this box and where it is drawn (`PixelGridIOS.swift`).
    package var grid: GridPlace?

    package func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
        presenter?.scrollPump.dragBegan(scrollView)
        #if os(iOS)
        PinchLift.clearIfEnded(for: scrollView)
        presenter?.textSelection.scrollWillBeginDragging(scrollView)
        #endif
        if let session = presenter?.session { session.frameHealth.beginScroll(scrollView, session: session) }
        presenter?.elementScrolls.userScrolled(scrollView) // its own scroller, or a grouped list's collection
        guard scrollView === self.scrollView else { return }
        followingEndAnimated = false; authoredScrollAnimating = false; pageIfPager(scrollView)
        presenter?.collections.animationEnded(id, dragging: true)
        presenter?.collections.userIntent(id, travel: true)
        retainedScrollTop = nil; dropCarriedScroll(); afterScrollAnimation = nil; endScrollToTop(dragging: true)
        if handlers.contains("scrolldragstart") { presenter?.scrollDrag(id, nil) }
        #if os(iOS)
        if swipeOwner { presenter?.swipeActions.paintedBegan(self) }
        #endif
    }

    /// The host is putting a scroller somewhere and back in one turn to read where UIKit lays it out (a tab's
    /// reselect finding the top with the bar open): nothing here hears those offsets, which nothing draws.
    package static var probingScroll = false

    /// A scroll under a canvas repaints it (LLP 1014 D4 c).
    package func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard scrollView === self.scrollView, let presenter, !Self.probingScroll else { return }
        #if os(iOS)
        if (heightRecognizer as? SheetScrollGesture)?.correctOffset(in: scrollView) == true { return }
        #endif
        if scrollView.scrollsItself { dropCarriedScroll() }
        (scrollView as? ScrollView)?.judgeEnd()
        let post = Presenter.signpostLog.signpostsEnabled ? Presenter.beginScrollSignpost() : nil
        #if DEBUG
        if post != nil { presenter.scrollSignpostIntervals += 1 }
        #endif
        let phase = HostPhases.shared.begin(.scroll)
        defer {
            if let post { Presenter.endScrollSignpost(post) }
            HostPhases.shared.end(phase)
        }
        presenter.collections.advanceScrollSequence(id)
        presenter.scrollPump.sampleScroll(self)
        // The kernel's authored frames already include this content room.
        // Keep the physical UI inset basis, but do not count native padding twice.
        let room = extras?.nativeScrollContentInsets ?? .zero
        let outset = reportedScrollOutset
        presenter.onScrolled?(id, Double(scrollView.contentOffset.x + room.left + outset.left), Double(scrollView.contentOffset.y + room.top + outset.top))
        presenter.stickies.scrolled(id); presenter.collections.changed(id, user: true, sequenceAdvanced: true)
        #if os(iOS)
        if swipeOwner, scrollView.isTracking { presenter.swipeActions.paintedScrolled(self) }
        presenter.textSelection.scrolled(scrollView)
        #endif
        presenter.transformGeometry.changed()
        presenter.tipsScrolled()
        presenter.videoVisibility?.changed(in: scrollView)
        if presenter.gradientsMove(in: scrollView) { presenter.reaimFixedGradients() }
        presenter.scrollPump.scrolled(self)
        if presenter.navigation.container === self { presenter.owners.publish() }
        let session = presenter.session
        FrameSampler.scrolled(scrollView, in: session, person: false)
        session?.frameHealth.trackScrolled(scrollView)
        if heldSize != nil { releaseSize() }
        repaintThrough()
        scrollEndMoved(scrollView)
        // User scrolling is already a coherent position. Deliver before the
        // frame paints so authored scroll-linked geometry cannot lag a frame.
        // Layout-generated offsets still coalesce after the batch completes.
        if presenter.applying == false && !dispatchingScrollEvent &&
            (scrollView.isTracking || scrollView.isDecelerating) {
            sendScrollEvent()
        } else { queueScrollEvent() }
    }
    func sendScrollEvent() {
        guard handlers.contains("scroll"), let sv = scrollView,
              presenter?.views[id] === self, hasScrollLayoutBox else { return }
        let left = scrollLeftInset(sv), top = scrollTopInset(sv), point = CGPoint(x: sv.contentOffset.x + left, y: sv.contentOffset.y)
        // CSS's extents (`ScrollEvent`): the port inside UI insets (native
        // padding and footer room remain content), and the
        // port plus the range UIKit clamps a settled offset to, so at the
        // end `scrollHeight - scrollTop - clientHeight` is 0 (chat F4).
        let inset = sv.adjustedContentInset, port = scrollPort(sv).size
        let range = CGSize(width: max(0, sv.contentSize.width + inset.right - sv.bounds.width + left),
                           height: max(0, sv.contentSize.height + inset.bottom - sv.bounds.height + top))
        // A zoomable scroller adds its zoom (LLP 1057.001.000 D2).
        let zoom = extras?.zoom, event = ([point.x, point.y + top, port.width + range.width, port.height + range.height, port.width, port.height]
            + (zoom != nil ? [sv.zoomScale] : [])).map(Double.init)
        // a new port with the same offset is news too: a keyboard that leaves changes only the port.
        guard event != lastScrollEvent else { return }
        if let zoom { zoom.reported.append(event[6]) }
        lastScrollEvent = event; dispatchingScrollEvent = true
        defer { dispatchingScrollEvent = false }
        presenter?.scroll(id, event)
    }
    func queueScrollEvent() {
        guard handlers.contains("scroll"), !scrollEventQueued else { return }
        scrollEventQueued = true
        DispatchQueue.main.async { [weak self, token = incarnation] in
            guard let self else { return }
            self.scrollEventQueued = false
            if self.incarnation == token { self.sendScrollEvent() }
        }
    }

    /// A homography applied to a point (row major, projective).
    static func map(_ h: [Double], _ p: CGPoint) -> CGPoint {
        let w = h[6] * p.x + h[7] * p.y + h[8]
        guard abs(w) > 1e-9 else { return CGPoint(x: CGFloat.infinity, y: CGFloat.infinity) }
        return CGPoint(x: (h[0] * p.x + h[1] * p.y + h[2]) / w, y: (h[3] * p.x + h[4] * p.y + h[5]) / w)
    }

    /// The inverse of a 3×3 (row major), or nil when singular.
    static func invert(_ h: [Double]) -> [Double]? {
        let (a, b, c, d, e, f, g, hh, i) = (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], h[8])
        let det = a * (e * i - f * hh) - b * (d * i - f * g) + c * (d * hh - e * g)
        guard abs(det) > 1e-12 else { return nil }
        let inv = [e * i - f * hh, c * hh - b * i, b * f - c * e,
                   f * g - d * i, a * i - c * g, c * d - a * f,
                   d * hh - e * g, b * g - a * hh, a * e - b * d]
        return inv.map { $0 / det }
    }

    /// A window point in this node's own coordinates — through the surface's
    /// placement when this node is under a placed child (LLP 1014 D5), else
    /// UIKit's own conversion.
    package func local(_ windowPoint: CGPoint) -> CGPoint {
        guard let placed = placedAncestor, let h = placed.placement, let inv = NodeView.invert(h),
              let overlay = placed.superview, let canvas = overlay.canvasOverlayOwner else {
            return convert(windowPoint, from: nil)
        }
        // The canvas reached the same way (a placement above it included),
        // then the child's own points, then down to this node.
        let inChild = NodeView.map(inv, canvas.local(windowPoint))
        return convert(inChild, from: placed)
    }

    /// Hit-testing through the surface's placements (LLP 1014 D5): a canvas
    /// whose children are placed maps the point through each child's
    /// inverse, topmost first — straight from the canvas to the child,
    /// skipping the box UIKit would test. A placed child is only where the
    /// surface put it, never at its kernel frame: the rest of the overlay
    /// (children the surface left in place) is tested in UIKit's order
    /// without them, and then the canvas itself is the hit. (`point` is in
    /// this view's own coordinates — UIKit's convention, not AppKit's.)
    package override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        // A true leaf cannot hit beyond its bounds; flat children can overflow.
        if !bounds.contains(point), heldSubviews.isEmpty,
           presenter?.flats.holdsLeaves(id) != true, layoutHits == nil, !hitBounds.contains(point) { return nil }
        // UIKit's conversion already carries a box in space through its
        // plane (LLP 1077 D8); a hidden back face is the host's to refuse.
        if placedAncestor?.placementHidden == true || hidesBack() || presenter?.navigation.searchCovers(self) == true { return nil }
        let matrix = layer.transform
        if CATransform3DIsAffine(matrix), matrix.m11 * matrix.m22 - matrix.m12 * matrix.m21 == 0 { return nil }
        if let clip = presentedClipPath, !clip.contains(point, using: clipRule) { return nil }
        if !fragmentHit(point) { return nil }
        if props["swipeIndicator"] == "true" { return nil }
        if isSurfaceControl, !inert, !isHidden, !cssVisibilityHidden, isUserInteractionEnabled, hitBounds.contains(point) { return self }
        // A touch landing on a native swipe row: its cell mounts now, before
        // UIKit gathers the touch's recognizers, so the cell's swipe sees it.
        if event?.type == .touches, props["swipeContent"] != nil, !isHidden, isUserInteractionEnabled, bounds.contains(point) {
            presenter?.swipeActions.touch(self)
        }
        // UIKit's default rejects a view when alpha is near zero. CSS opacity
        // changes painting, not hit participation, so walk the ordinary
        // subtree ourselves without consulting alpha.
        func ordinary() -> UIView? {
            guard !isHidden, isUserInteractionEnabled else { return nil }
            // CSS visible overflow remains hit-testable. A row in a horizontal
            // scroll can paint children beyond its own width; rejecting the
            // parent box first made those visible choices impossible to tap.
            // A scroller's scroll view drawn past its box, into the page's bands or by reach, takes
            // touches there too (LLP 1130 D3, LLP 1123 D13).
            let outset = scrollView == nil ? .zero : scrollOutset
            let box = surface?.frame ?? bounds
            let outsideX = point.x < box.minX - outset.left || point.x > box.maxX + outset.right
            let outsideY = point.y < box.minY - outset.top || point.y > box.maxY + outset.bottom
            if outsideX && (style["overflow_x"]?.string ?? "visible") != "visible" { return nil }
            if outsideY && (style["overflow_y"]?.string ?? "visible") != "visible" { return nil }
            let passesThrough = style["pointer_events"]?.string == "none" || cssVisibilityHidden && !inlineRunShows(at: point)
            if reachesChildren(at: point), let hit = NodeView.hitChildren(in: self, at: point, with: event, visit: { child in
                if child === (self.glassSlot ?? self.materialView), Materials.glass(self.materialKind) || self.blurHostsChildren, let contentView = self.materialView?.contentView {
                    // The effect's UIKit bounds check must not hide authored
                    // children in CSS visible overflow. They remain descendants
                    // of the effect, so its recognizers still see their touches.
                    if let hit = NodeView.hitChildren(in: contentView, at: self.convert(point, to: contentView), with: event) { return hit }
                }
                // Under `pointer-events: none` this box's own platform views
                // (a native module's, paint F9) are not targets either. The
                // view holding its children (a clip that leaves its shadow
                // outside, a scroller) is not one, but leads to them, unless
                // hidden or refusing input: an `auto` descendant is still a target.
                if passesThrough, !(child is NodeView) {
                    let holder = child === self.scrollportHolder ? child : self.container
                    guard holder !== self, holder === child || holder.isDescendant(of: child) else { return nil }
                    let chain = sequence(first: holder, next: { $0 === child ? nil : $0.superview })
                    guard !chain.contains(where: { $0.isHidden || !$0.isUserInteractionEnabled }) else { return nil }
                    return NodeView.hitChildren(in: holder, at: self.convert(point, to: holder), with: event, visit: {
                        ($0 as? NodeView)?.hitTest(self.convert(point, to: $0), with: event)
                    })
                }
                return child.hitTest(self.convert(point, to: child), with: event)
            }) { return hit }
            // CSS `pointer-events: none` (inherited): the box is never the
            // target, so a touch goes to what is under it — a header's blur
            // over a list must not stop the list scrolling. A descendant
            // that sets `auto` again is still a target.
            if passesThrough { return nil }
            guard hitBounds.contains(point) else { return nil }
            if kind == "native", presenter?.session?.natives.declined(self, at: point, with: event) == true { return nil }
            if event?.type == .touches, isParagraph {
                touchedText()
                #if os(iOS)
                if let surface = presenter?.textSelection.surface(for: self) { return surface }
                #endif
            } // selectable text takes its interaction for this touch
            // Interactive glass (a pressable glass box) answers a finger
            // itself, swelling and lighting under it, only for touches that
            // reach its effect view. Its content view is the target; the
            // touch climbs the responder chain to this node, whose press is unchanged.
            if event?.type == .touches, materialInteractive, Materials.glass(materialKind),
               let contentView = materialView?.contentView {
                return contentView
            }
            return self
        }
        guard let overlay else { return ordinary() }
        let placed = overlay.subviews.compactMap { $0 as? NodeView }.filter { $0.placement != nil || $0.placementHidden }
        guard !placed.isEmpty else { return ordinary() }
        if clipsOneAxis, !oneAxisClipContains(point) { return ordinary() }
        guard !isHidden, isUserInteractionEnabled, hitBounds.contains(point) || clipsOneAxis && oneAxisClipContains(point) else { return nil }
        // Ordinary HUD paints above the captured children, so it hits first.
        let inOverlay = overlay.convert(point, from: self)
        for child in NodeView.hitOrder(overlay.subviews) where (child as? NodeView)?.placement == nil && (child as? NodeView)?.placementHidden != true {
            if let hit = child.hitTest(child.convert(inOverlay, from: overlay), with: event) { return hit }
        }
        // Nearest first: what is seen on top is what a tap reaches.
        for child in placed.reversed().sorted(by: { ($0.placement?[9] ?? 0) > ($1.placement?[9] ?? 0) }) {
            guard let h = child.placement, let inv = NodeView.invert(h) else { continue }
            let p = NodeView.map(inv, point)
            guard child.bounds.contains(p) else { continue }
            if let hit = child.hitTest(p, with: event) { return hit }
        }
        // Missed by every child: the canvas itself, unless it lets the
        // touch through (`pointer-events: none`, as `ordinary` says).
        return !hitBounds.contains(point) || style["pointer_events"]?.string == "none" || cssVisibilityHidden ? nil : self
    }

    /// The box on screen, through the placement of the placed child this
    /// node is (or is under), for assistive technology — the same box the
    /// agent's `layout` reports.
    package override var accessibilityFrame: CGRect {
        get {
            if placedAncestor?.placementHidden == true { return .zero }
            guard placedAncestor?.placement != nil, let window else {
                // A box that does not scroll keeps its laid-out frame however far it reaches (LLP 1123 D13)
                guard laidOutBox != bounds, let window else { return super.accessibilityFrame }
                return UIAccessibility.convertToScreenCoordinates(convert(laidOutBox, to: window), in: window)
            }
            return UIAccessibility.convertToScreenCoordinates(drawnRect(laidOutBox, in: window), in: window)
        }
        set { super.accessibilityFrame = newValue }
    }

    // Resolve the same light-dark() wire value as the shared paragraph builder.
    // @ref LLP 1034 D1/D2
    package var drawsDark: Bool { traitCollection.userInterfaceStyle == .dark }
    package func channels(_ key: String, dark: Bool? = nil) -> [Double]? {
        style[key].flatMap { $0.channels(dark: dark ?? drawsDark, contrast: drawsHighContrast, elevated: drawsElevated, tint: ownTint(for: $0)) }
    }
    func textChannels(_ key: String, dark: Bool? = nil) -> [Double]? { style[key].flatMap { $0.textChannels(dark: dark ?? drawsDark, contrast: drawsHighContrast, elevated: drawsElevated, tint: ownTint(for: $0)) } }
    package func color(_ key: String, _ fallback: UIColor) -> UIColor { cgColor(key).map { UIColor(cgColor: $0) } ?? fallback }
    /// CSS `::placeholder { color }` (LLP 1104 D3); nil, the platform's.
    package var placeholderColor: UIColor? { uiColor("placeholder_color") }
    package func cgColor(_ key: String, dark: Bool? = nil) -> CGColor? { style[key].flatMap { $0.cgColor(dark: dark ?? drawsDark, contrast: drawsHighContrast, elevated: drawsElevated, tint: ownTint(for: $0)) } }
    package func number(_ key: String, _ fallback: CGFloat = 0) -> CGFloat {
        if let n = style[key]?.number { return CGFloat(n) }
        return fallback
    }

    package func applyPlaceholder(_ f: UITextField) {
        let text = props["placeholder"] ?? ""
        let font = f.font ?? UIFont.systemFont(ofSize: 17)
        if text.isEmpty {
            f.attributedPlaceholder = nil
            f.placeholder = nil
            return
        }
        // UIKit's placeholder colour, which follows Increase Contrast: on a
        // native field (D3), and on a bare one whose `color` is not its own
        // (LLP 1115 §2, "inherited is unsaid": a grouped list's row gives
        // its field the label colour). A bare field that writes its own
        // colour mutes that ink.
        // An authored `::placeholder` colour wins, its alpha its own (LLP 1104 D3).
        let ink = placeholderColor ?? (isNativeTextControl || ownColor("text_color") == nil ? ThemeRoles.color("placeholder", in: self, or: UIColor.placeholderText) : (f.textColor ?? SystemColor.canvasText).withAlphaComponent(0.30))
        f.attributedPlaceholder = NSAttributedString(string: text, attributes: [
            .font: font,
            .foregroundColor: ink,
        ])
    }

    // A pane hidden by its native container retains its scroll position as display:none does.
    // An ancestor's display or parent changes every descendant's answer.
    static var scrollLayoutEpoch: UInt64 = 0
    private var scrollLayoutSeen: UInt64?
    private var scrollLayoutBox = true
    #if DEBUG
    static var scrollLayoutWalksForTests = 0
    #endif
    var hasScrollLayoutBox: Bool {
        #if os(iOS)
        // UIKit can hide an arranged pane without a batch or a reparenting.
        let cacheable: Bool
        if #available(iOS 27.1, *) {
            cacheable = presenter?.arrangements.entries.isEmpty != false
        } else { cacheable = true }
        #else
        let cacheable = true
        #endif
        if cacheable, scrollLayoutSeen == Self.scrollLayoutEpoch { return scrollLayoutBox }
        #if DEBUG
        Self.scrollLayoutWalksForTests += 1
        #endif
        scrollLayoutSeen = Self.scrollLayoutEpoch
        scrollLayoutBox = true
        var ancestor: UIView? = self
        while let current = ancestor {
            if let node = current as? NodeView,
               node.style["display"]?.string == "none" || node.presenter?.arrangementHides(node.id) == true { scrollLayoutBox = false; break }
            ancestor = current.superview
        }
        return scrollLayoutBox
    }

    var kernelContentBox: CGRect?
    /// The padding layout resolved and sent with `kernelContentBox`: top,
    /// right, bottom, left (`nil` on a native button's unsaid side).
    package var kernelPadding: [CGFloat?]?
    var pendingScrollLeft: Double? {
        get { extras?.pendingScrollLeft }
        set { if newValue != nil || extras != nil { more.pendingScrollLeft = newValue; more.pendingScrollTransfer = false }; presenter?.pendingScrolls.insert(id) }
    }
    var pendingScrollTop: Double? {
        get { extras?.pendingScrollTop }
        set { if newValue != nil || extras != nil { more.pendingScrollTop = newValue; more.pendingScrollTransfer = false }; presenter?.pendingScrolls.insert(id) }
    }
    func applyProps(set: [String: String], clear: [String]) {
        if clear.contains("action") { cancelSurfaceControls() }
        if clear.contains("scrollLeft") { pendingScrollLeft = nil }
        if let raw = set["scrollLeft"], let left = Double(raw), left.isFinite { pendingScrollLeft = left; askedToScroll() }
        if clear.contains("scrollTop") { pendingScrollTop = nil }
        if let raw = set["scrollTop"], let top = Double(raw), top.isFinite { pendingScrollTop = top; askedToScroll() }
        if let raw = set["scrollZoom"], let zoom = Double(raw), zoom.isFinite, zoom > 0 { more.pendingZoom = zoom }
        let popoverTouched = set["popover"] != nil || clear.contains("popover")
        let wasOutOfFlow = popoverTouched ? ["absolute", "fixed"].contains(layoutPosition) : false
        // One assignment: `props` tells the presenter of each.
        var next = props
        for k in clear { next.removeValue(forKey: k) }
        for (k, v) in set { next[k] = v }
        props = next
        if popoverTouched { popoverFlowChanged(wasOutOfFlow: wasOutOfFlow) }
        if set["fixedHidden"] != nil || clear.contains("fixedHidden") { isHidden = hostHidden }
        if set["fixedHost"] != nil || clear.contains("fixedHost") { presenter?.fixedOverlay.noteHost(id) }
        if set["listMarker"] != nil || clear.contains("listMarker") { layoutProseMarker() }
        if isParagraph, set.keys.contains(where: Self.paragraphProps.contains) || clear.contains(where: Self.paragraphProps.contains) { invalidateText() }
        #if os(iOS)
        if set["declaredParent"] != nil || clear.contains("declaredParent") { syncPortalRelay() }
        if let edges = set["boxExtension"]?.split(separator: " ").compactMap({ Double($0) }), edges.count == 4 {
            setExtension(UIEdgeInsets(top: edges[0], left: edges[3], bottom: edges[2], right: edges[1]))
        } else if clear.contains("boxExtension") {
            setExtension(.zero)
        }
        // A box naming edges to mirror on, which the host sizes while the kernel gives it no extension (`sideExtension`)
        if set["boxExtendEdges"] != nil { Self.namesExtension.add(self) } else if clear.contains("boxExtendEdges") {
            Self.namesExtension.remove(self)
            if props["boxExtension"] == nil { setExtension(.zero) }
        }
        let nativeList = kind == "list" && next["listStyle"] != nil
        if groupedOwner != nativeList { groupedOwner = nativeList; syncScroll() }
        #endif
        if disabled { pressEpoch &+= 1; cancelPressContact() }
        if props["inert"] == "true" { cancelPressContactsInSubtree() }
        swipeOwner = props["swipeContent"] != nil
        if isParagraph, ["textOffset", "textLeft", "textWidth"].contains(where: { set[$0] != nil || clear.contains($0) }) { textRasterGeometryChanged() }
        if set["groupedSeparator"] != nil || clear.contains("groupedSeparator") { applyGroupedSeparator() }
        if set["symbolEffectValue"] != nil || clear.contains("symbolEffectValue") || set["symbolColorWritten"] != nil || clear.contains("symbolColorWritten")
            || set["symbolFillRule"] != nil || clear.contains("symbolFillRule")
            || set["symbolAsset"] != nil || clear.contains("symbolAsset") { updateSymbol() }
        if (pendingScrollLeft ?? 0) != 0 || (pendingScrollTop ?? 0) != 0 { needScroll() }
        if set["inert"] != nil || clear.contains("inert") {
            let ownInert = props["inert"] == "true"
            if ownInert { endEditing(true) }
            isUserInteractionEnabled = !ownInert
        }
        // UIKit keeps each accessibility property a view is given, an unchanged
        // one too, in an associated object table: so each is set only on change.
        if super.accessibilityElementsHidden != hidesAccessibility { super.accessibilityElementsHidden = hidesAccessibility }
        if set["keyboardDismissMode"] != nil || clear.contains("keyboardDismissMode") { presenter?.keyboardDismissalCommitted(self) }
        updateMaterial()
        applyTextArea()
        if let f = field { applyField(f, set: set, clear: clear) }
        if accessibilityTraits.contains(.notEnabled) != (disabled || ariaUnavailable) { accessibilityTraits.formSymmetricDifference(.notEnabled) }
        if accessibilityIdentifier != props["testId"] { accessibilityIdentifier = props["testId"] }
        if accessibilityLabel != props["accessibilityLabel"] { accessibilityLabel = props["accessibilityLabel"] }
        updateTextAccessibility()
        if actsAsButton {
            isAccessibilityElement = true
            // A `link`, pressable or a box with the role, is a link to VoiceOver, never also a button (LLP 1115.000 D11.6);
            // a list row is a cell, a button whatever it opens (`listRow`).
            let link = props["accessibilityRole"] == "link" && !listRow
            accessibilityTraits.insert(link ? .link : .button); accessibilityTraits.remove(link ? .button : .link)
            // `aria-current` (not `false`) is the selected trait too: UIKit has no
            // current, and a bar's current item is its selected one (theme2 2026-10-22 06:40).
            let current = props["accessibilityCurrent"].map { !["", "false"].contains($0) } ?? false
            if props["accessibilitySelected"] == "true" || current { accessibilityTraits.insert(.selected) } else { accessibilityTraits.remove(.selected) }
            setAccessibilityToggle(pressedState)
            if let checked = checkedRole { setAccessibilityChecked(checked.role, checked.checked) }
            if #available(iOS 18, tvOS 18, *) {
                accessibilityExpandedStatus = props["accessibilityExpanded"].map { $0 == "true" ? .expanded : .collapsed } ?? .unsupported
            }
        } else if rangeRole != nil {
            // A range role is one element and its value (LLP 1116 D8).
            isAccessibilityElement = true
            accessibilityTraits.remove(.image)
            accessibilityValue = rangeValueText
        } else if kind == "image" || props["accessibilityRole"] == "img" {
            updateImageAccessibility()
        }
        // A drawn `slider` or `spinbutton` steps by VoiceOver's swipe up and down (`stepRange`).
        if accessibilityTraits.contains(.adjustable) != (adjustsRange && !actsAsButton) { accessibilityTraits.formSymmetricDifference(.adjustable) }
        if kind == "image", let src = props["imageSource"], src != imageSource { loadImage(src) }
        if kind == "image", props["imageSource"] == nil, imageSource != nil {
            loadGeneration += 1
            presenter?.session?.rasters?.cancel(id)
            raster = nil
            imageSource = nil
            clearSymbol()
            image = nil
            presenter?.intrinsic(id, nil)
        }
        updateEmbedded()
        video?.update()
        // Paragraph ops publish the new ink separately. A change of words
        // leaves the box's paint alone; bitmap text still needs its draw.
        let wordsOnly = isParagraph && set.keys.allSatisfy { $0 == "text" } && clear.allSatisfy { $0 == "text" }
        if !wordsOnly || !canRasterText { setNeedsDisplay() }
    }

    /// CSS `filter` (LLP 1055.000 D14), as a picture or the layer's own effect.
    package private(set) var boxFilter: (any BoxFilterEffect)?
    var hasBoxFilter: Bool { boxFilter != nil }
    func applyFilter() {
        // A node with no `filter` and none before makes no `BoxFilter` (three
        // layers) to learn so: every styled node passes through here.
        guard boxFilter != nil || style["filter"] != nil else { return }
        defer { refreshPressOpacity() }
        guard let f = boxFilter ?? BoxFilterLink.make?() else { return }
        if f.set(style["filter"]) {
            boxFilter = f
            presenter?.boxFilters?.add(self) { [weak self] in self?.renderFilter(fresh: $0) }
            // Before the picture is drawn, which paints them as it draws them: no extension shows beneath a filter (LLP 1123 D13)
            Self.extensionsUnder(self)
            redrawFilter()
        } else if let f = boxFilter {
            f.remove()
            boxFilter = nil
            presenter?.boxFilters?.remove(self)
            Self.extensionsUnder(self)
            applyBoxMask()
            presenter?.afterBatch { [weak self] in self?.filterPublished() }
        }
    }

    /// In a batch, the picture is drawn once as it ends, with the whole batch in it.
    private func redrawFilter() {
        if presenter?.applying == true { presenter?.boxFilters?.touched(self) } else { renderFilter() }
    }
    func renderFilter(fresh: Bool = true) {
        defer { overflowClipGeometryChanged() }
        guard let f = boxFilter else { return }
        guard superview != nil else { f.remove(); return }
        setPaintPosition(paintZPosition)
        let shown = window.map { convert(bounds, to: $0).intersects($0.bounds) } ?? true
        // A placed canvas child's picture is drawn from the box as asked, and shows only through its surface.
        let render = { f.render(self.layer, clip: self.resolvedClipMask(), scale: self.window?.screen.scale ?? self.traitCollection.displayScale, dark: self.drawsDark,
                                node: self.id, fresh: fresh, shown: shown) { [weak self] in if let self { self.overflowClipGeometryChanged(); self.presenter?.boxFilters?.landed(self); self.filterPublished() } } }
        let before = f.picture.sublayers?.first?.contents as AnyObject?
        let draw = { if let box = self.layer as? NodeLayer, box.drawnElsewhere { box.asAsked(render); f.picture.isHidden = true } else { render() } }
        // The filter's input raises the box's opacity and puts it back: no author's change (`passing`).
        if let box = layer as? NodeLayer { box.passing(draw) } else { draw() }
        if f.picture.sublayers?.first?.contents as AnyObject? !== before { filterPublished() }
    }

    /// A native container comes or goes under the same authored parent
    /// (`GlassGroups.moving`, boot navigation): no authored reparenting.
    package static var containerMoves = 0
    package override func didMoveToSuperview() {
        Self.scrollLayoutEpoch &+= 1
        if Self.containerMoves == 0 { pressEpoch &+= 1; cancelPressContact(reparenting: true); presenter?.unshown(self) } // a new parent: shown elsewhere
        super.didMoveToSuperview()
        if superview != nil { presenter?.session?.natives.retryWaitingScreens(in: self) }
        Self.textRasterAncestryChanged(self)
        Self.extensionsUnder(self)
        ScrollMembership.epoch &+= 1
        overflowClipGeometryChanged()
        Self.textGeometry &+= 1
        paintOrderMoved()
        if superview == nil { boxFilter?.remove() } else if boxFilter != nil { redrawFilter() }
        // A box styled before it joined its parent learns its material now.
        if superview != nil { syncVibrancy() }
        if superview != nil, style["color_scheme"] != nil || overrideUserInterfaceStyle != .unspecified { settleColorScheme() }
    }
    func applyStyle(_ s: NodeStyle) {
        defer { presenter?.noteOwedText(self) }
        defer { video?.update(); layoutContent(); applyCssVisibility(); if columnRecord?.columns.isEmpty == false { layoutColumnRules() } }
        let origin = style["transform_origin"]
        let old = style
        style = s
        if kind == "image", old["image_rendering"] != s["image_rendering"] { presenter?.session?.rasters?.resized(self) }
        if old["display"] != s["display"] || old["visibility"] != s["visibility"] { isHidden = hostHidden }
        if old["zoom"] != s["zoom"], kind == "iframe" { updateEmbedded() } // the guest's page zoom (LLP 1020.002 D6)
        if old["color_scheme"] != s["color_scheme"] { applyColorScheme() }
        applyTint(from: old)
        updateSymbol(); syncDynamicRange(from: old)
        (clipPath, clipRule) = (ClipPath.path(s["clip_path"], size: bounds.size), ClipPath.rule(s["clip_path"]))
        applyBoxMask()
        applyFilter()
        updateMaterial()
        syncVibrancy()
        presenter?.accent.restyled(self)
        syncScroll()
        applyAffordances()
        styleTextArea()
        applyFieldStyle()
        if s["transform_origin"] != origin { applyTransform() }
        applySpace(changedFrom: old)
        decorationChanged(from: old)
        setNeedsDisplay()
    }

    /// Scrolling and clipping come from the effective overflow the host
    /// wrote in, not from the node's kind, except that a text control's
    /// editor scrolls itself (`isTextControl`): `scroll` on an axis makes a
    /// scroll container that scrolls that axis; `hidden` clips.
    /// Whether the style clips the children (`overflow: hidden` or `clip`); a waiting
    /// scroll clips as its scroll view would. Without a clip box, it is the
    /// layer's `masksToBounds`, except on a scroller drawn into a band (`clipsItself`).
    package var overflowClips: Bool {
        let ox = style["overflow_x"]?.string ?? "visible", oy = style["overflow_y"]?.string ?? "visible"
        return ox == "hidden" || ox == "clip" || oy == "hidden" || oy == "clip" || scrollDormant
    }

    func syncScroll() {
        let ox = style["overflow_x"]?.string ?? "visible", oy = style["overflow_y"]?.string ?? "visible"
        let scrolls = !isTextControl && ((ox == "scroll" || ox == "auto") || (oy == "scroll" || oy == "auto"))
        if scrolls { syncClipBox(false) }
        ScrollportBars.raise(in: self) // its bars' holder at its padding box as its border moves
        if scrolls && scroll == nil && !scrollWaits && !groupedOwner {
            if pageBand != .zero, extras?.nativeScrollView != nil { setPageBand(.zero) } // the list leaving keeps its scrollTop
            if reach != .zero { setReach(.zero) } // the box's own reach, or a native list's, goes as the scroll view comes
            let sv = ScrollView(frame: bounds)
            sv.holdChildren()
            sv.backgroundColor = .clear
            sv.contentInsetAdjustmentBehavior = .never
            sv.delegate = self
            sv.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            GlassGroups.moving(in: self) {
                // In the window first, as `syncClipBox` says.
                let children = subviews.filter { $0 is NodeView }
                addSubview(sv); ScrollportBars.raise(in: self)
                for child in children { sv.content?.addSubview(child) }
            }
            scroll = sv
            applyScrollEdge(sv) // a scroll view made when first needed (`needScroll`) has no restyle to give it its edge effects
            forgetReach()
            scrollWritten = nil
            updateRefresh()
            presenter?.navigation.scrollBackendChanged(self)
        }
        if !scrolls || groupedOwner, let sv = scroll {
            if groupedOwner { retainScrollPosition(from: sv) }
            dropZoom()
            KeyboardDrag.bind(sv, to: nil) // no longer the node's scroller
            // Neither axis scrolls any more: the children come back out.
            GlassGroups.moving(in: self) {
                for child in sv.content?.subviews ?? [] where child is NodeView { addSubview(child) }
                scroll = nil
                if presenter?.navigation.container === self { presenter?.navigation.fitOwner() }
                sv.removeFromSuperview()
            }
            forgetReach()
        }
        scroll?.scrollsX = (ox == "scroll" || ox == "auto")
        scroll?.scrollsY = (oy == "scroll" || oy == "auto")
        // UIKit's default indicator is already thin. CSS permits `thin`
        // to match `auto` on such platforms; `none` only hides the track.
        // Indicators and deceleration are the app's once a hatch sets them
        // (LLP 1075.003 §3.5): written when what the style says changes.
        let snap = snapDeceleration == .fast
        let indicators = (style["scrollbar_width"]?.string ?? "auto") != "none"
        if let sv = scrollView, scrollWritten != "\(snap)|\(ox)|\(oy)|\(indicators)" {
            scrollWritten = "\(snap)|\(ox)|\(oy)|\(indicators)"
            sv.decelerationRate = snap ? .fast : .normal
            sv.showsHorizontalScrollIndicator = (ox == "scroll" || ox == "auto") && indicators
            sv.showsVerticalScrollIndicator = (oy == "scroll" || oy == "auto") && indicators
        }
        bindKeyboardDismissal()
        fitScroll()
        syncShadowClip()
        syncScrollCorner()
        // A scroll's children, back out, go where a material holds them.
        if materialView != nil, scroll == nil { rehomeMaterialChildren() }
        syncGlassGroup()
        settleVibrancy()
    }

    var scrollWaits: Bool { swipeOwner && !scrollNeeded && !handlers.contains("scroll") && !handlers.contains("scrollend") }
    /// The node's overflow scrolls, and its scroll view is still waiting.
    package var scrollDormant: Bool {
        !groupedOwner && !isTextControl && scrollView == nil && (["scroll", "auto"].contains(style["overflow_x"]?.string ?? "") || ["scroll", "auto"].contains(style["overflow_y"]?.string ?? ""))
    }

    package func needScroll() {
        guard scrollDormant else { return }
        scrollNeeded = true
        syncScroll()
    }

    /// The scroll container's content size: the kernel's extent on an axis
    /// that scrolls, the box on one that does not (so UIKit cannot pan it
    /// there), never less than the box (or the port UIKit's insets leave, `scrollFloor`).
    package func fitScroll() {
        guard let sv = scroll else { return }
        // Ending where its last edge is drawn, from this box's place on the
        // pixel grid, so the furthest offset is a whole pixel and reaches it (`PixelGridIOS.swift`).
        let s = presenter?.gridScale ?? 1, o = grid?.origin ?? .zero, content = zoomExtent ?? self.content
        // The box: the scroll view less what it is drawn past the box
        let outset = scrollOutset, box = CGSize(width: scrollFloorWidth(sv), height: max(0, sv.bounds.height - outset.top - outset.bottom))
        let size = CGSize(width: sv.scrollsX ? max(PixelGrid.length(content.width, from: o, vertical: false, scale: s), box.width) : box.width,
                          height: sv.scrollsY ? max(PixelGrid.length(content.height, from: o, vertical: true, scale: s), scrollFloor(sv)) : box.height)
        if !holdsSize(sv, for: size), sv.contentSize != size { sv.contentSize = size }
        // Forced bounce on a carousel's computed y traps Mac wheel input; one travels a quarter of its width or lays a
        // row (itself, or a child wider than the port), and a page a few points too wide keeps its bounce.
        let travel = size.width - box.width
        let row = { (v: NodeView) in v.style["display"]?.string == "flex" || v.style["flex_direction"] != nil ? !(v.style["flex_direction"]?.string ?? "row").hasPrefix("column") : false }
        let carousel = travel > 0.5 && (travel > box.width / 4 || row(self) || container.subviews.contains { ($0 as? NodeView).map { $0.frame.width > box.width + 0.5 && row($0) } ?? false })
        // One that fits inside an author's scroller that scrolls down leaves
        // the drag to it, as a nested UIScrollView does (an `EmptyState` in a
        // page's `scroll`). The presenter's viewport is no author's.
        let fits = size.height <= sv.bounds.height + 0.5
        // Pull to refresh needs its own drag.
        var nested = false, up = fits && !handlers.contains("refresh") ? sv.superview : nil
        while let v = up, !nested {
            if let outer = v as? ScrollView, !(outer is Viewport) { nested = outer.scrollsY }
            up = v.superview
        }
        sv.alwaysBounceVertical = sv.scrollsY && !nested && (!fits || !carousel)
        // A row that scrolls only sideways bounces sideways whatever its content's width, as SwiftUI's horizontal scroll
        // view does: a short shelf of cards still gives under a swipe
        if sv.scrollsX, !sv.scrollsY, !sv.alwaysBounceHorizontal { sv.alwaysBounceHorizontal = true }
    }

    // Giving the route's bottom cover to its scroller can extend the frame under
    // the bar. With automatic adjustment off, only the safe area changes.
    package override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        guard scrollView?.contentInsetAdjustmentBehavior == .never,
              let route = ViewPresentation.controllers(for: self, layout: true).lazy.compactMap({ $0 as? any RouteSurface }).first,
              route.edgeScroll === self else { return }
        SafeAreaSteps.react(self) { [weak route] in route?.hosting?.coversChanged() }
    }

    /// Its parts move with its frame: in an animation UIKit has open only if the last frame showed it (`Presenter.moveOrPlace`).
    package override func layoutSubviews() {
        HostPhases.shared.count(.nodeLayouts)
        if let presenter { presenter.moveOrPlace(self, layOutParts) } else { layOutParts() }
    }
    private func layOutParts() {
        refreshPressTranslation()
        if focusRing != nil { showFocusRing(true) }
        if let s = presenter?.session, s.firstLayoutMs == nil { s.firstLayoutMs = ExactEnv.wall() }
        super.layoutSubviews()
        if materialView != nil { applyMaterialRadius(); syncScrollCorner() } // its corners, at its size
        syncEllipticalClip()
        if style["perspective"] != nil { applyPerspective() }
        if kind == "image" { if flightLook == nil { presenter?.session?.rasters?.resized(self) }; if raster != nil { applyImageLayer() } }
        presenter?.collections.changed(id)
        presenter?.transformGeometry.changed()
        presenter?.videoVisibility?.changed()
        layoutField()
        video?.layout()
        if kind == "native" { presenter?.session?.natives.laidOut(self) }
        layoutTextArea()
        layoutSymbol()
        layoutContent()
    }

    /// The reduced radii; the layer fast path additionally requires circles.
    package func cornerSizes(in rect: CGRect, inset: CGFloat = 0) -> [CGSize] {
        BorderPaint.reduced(BorderPaint.radii(style, in: rect, inset: inset), in: rect)
    }
    package func cornerRadii(in rect: CGRect, inset: CGFloat = 0) -> [CGFloat] {
        cornerSizes(in: rect, inset: inset).map { $0.width }
    }
    func roundedPath(in rect: CGRect, inset: CGFloat = 0) -> UIBezierPath {
        UIBezierPath(cgPath: BorderPaint.roundedRect(rect, cornerSizes(in: rect, inset: inset), shape: CornerShape(style["corner_shape"])))
    }

    package override func draw(_ rect: CGRect) {
        drewFallbackText = false
        repaintThrough(); syncDrawnRange()
        guard let ctx = UIGraphicsGetCurrentContext() else { return }
        if !cssVisibilityHidden, Capture.capturing, kind == "canvas", let picture = canvases?.picture(of: self) {
            // A canvas nested under a canvas painted through its surface: its
            // picture into the ancestor's capture (LLP 1014); its own Metal
            // layer is not seen there.
            UIImage(cgImage: picture).draw(in: bounds)
        }
        // The first pixel is on its way: the GPU module may load now (LLP
        // 1009 D4), on the next turn (LLP 1014's readback fixture found a
        // batch's own attempt too early).
        if presenter?.views[id] === self { firstDraw?.drawn() }
        let path = roundedPath(in: bounds)
        let uniform = number("border_width")
        // A box Core Animation can say is the layer's (`applyBoxLayer`);
        // the background within its `background-clip` (LLP 1077 D6).
        paintBackground(ctx, border: path.cgPath, color: boxDrawn && !cssVisibilityHidden && presenter?.segments.control(of: id) == nil)
        if boxDrawn, !cssVisibilityHidden {
            // Sides that differ in colour or width, or a radius the layer
            // cannot say: each side in its colour, joined as the web joins
            // them (`BorderPaint`).
            let widths = ["top", "right", "bottom", "left"].map { devicePixels(number("border_width_" + $0, uniform)) }
            let top = color("border_color_top", .clear)
            let colors = ["top", "right", "bottom", "left"].map { color("border_color_" + $0, top).cgColor }
            let radii = BorderPaint.radii(style, in: bounds)
            let styles = ["top", "right", "bottom", "left"].map { style["border_style_" + $0]?.string ?? "solid" }
            BorderPaint.paint(ctx, box: bounds, widths: widths, colors: colors, radii: radii, styles: styles, shape: CornerShape(style["corner_shape"]))
        }
        if !cssVisibilityHidden, kind == "image", symbolView == nil, flightLook == nil || imageLayer == nil, ImageLink.pixelated?.owns(imageLayer) != true || Capture.capturing, let bitmap = raster?.image {
            // CSS object-fit over the content box (the frame inside border
            // and padding), clipped to the content edge's curve: `fill`
            // stretches, `contain`/`cover` keep the ratio, `none` is the
            // natural size, `scale-down` the smaller of none and contain;
            // an unknown value is the initial `fill`.
            let fit = style["object_fit"]?.string ?? "fill"
            let content = flightLook?.contentClip ?? contentBox()
            let rect = flightLook?.image ?? RasterGeometry.rect(natural: bitmap.naturalSize, content: content, fit: fit, position: style["object_position"]?.array)
            ctx.saveGState()
            path.addClip()
            clipToContentEdge(ctx, content)
            ctx.translateBy(x: rect.minX, y: rect.maxY)
            ctx.scaleBy(x: 1, y: -1)
            RasterGeometry.draw(ctx, ImageLink.animated?.frame(for: self) ?? bitmap.image, in: CGRect(origin: .zero, size: rect.size), tint: channels("tint_color").map { TextEngine.color($0).cgColor }, rendering: style["image_rendering"]?.string)
            ctx.restoreGState()
        }
        if isParagraph, rollsNumerals {
            showNumerals(ctx)
        } else if isParagraph {
            NumeralLink.installed?.hide(self)
            if canRasterText {
                presenter?.textRasters.ensure(self, urgent: presenter?.textIsVisible(self) == true)
            } else if !textRasterFailed { dropTextRaster() }
            // Without a raster this bitmap is the paragraph's only paint, and
            // nothing redisplays a row the lead drew off-screen when it
            // scrolls in: draw it now, visible or not.
            if textRaster == nil && (!canRasterText || Capture.capturing || presenter?.textIsVisible(self) == true) {
                let post = Presenter.signpostLog.signpostsEnabled ? Presenter.signposts.beginInterval("text-draw") : nil
                let phase = HostPhases.shared.begin(.text)
                defer {
                    if let post { Presenter.signposts.endInterval("text-draw", post) }
                    HostPhases.shared.end(phase)
                }
                let spec = paragraphSpec()
                if let paragraph = paragraphLayout() {
                    drewFallbackText = true
                    eachFragment(ctx) { box, at, lines in
                        drawParagraph(ctx, paragraph: paragraph, spec: spec, in: box, dirty: rect.offsetBy(dx: -at.x, dy: -at.y), lines: lines)
                    }
                }
            }
        }
        if !cssVisibilityHidden, Capture.capturing, let picture = Capture.web[id] {
            // A capture that populated an arm snapshot draws that one WebKit
            // source at the node's hierarchy position (@ref LLP 1020 D4).
            picture.draw(in: bounds)
        }
    }

}
#endif
