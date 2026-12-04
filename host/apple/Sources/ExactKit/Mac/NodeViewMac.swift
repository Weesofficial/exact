// One presenter identity per kernel node (LLP 1008 §5); inline text stays
// unmounted as its paragraph's run data (LLP 1033). Mounted NSViews draw
// with kernel frames and presented transforms and opacity. Everything a
// node reaches beyond itself — the text engine, the canvases, the web
// views, the session's clock — it reaches through its presenter's session
// (LLP 1031 D1), never a global.
#if os(macOS)
import AppKit
import CoreImage
import IOSurface

package final class NodeView: NSView, NSTextViewDelegate, NSTextFieldDelegate {
    package override func selectAll(_ sender: Any?) { presenter?.selection.selectAll(in: window) }

    package let id: UInt32
    /// Bumped whenever it moves to another superview or window: a captured
    /// bubbled press (`PressNode`) does not survive one, even undone.
    var pressMoves: UInt64 = 0
    // Twice the kernel rank; transients never overwrite the authored answer.
    var rank: Int64 = 0
    var paintLifted = false
    /// The opacity written while a reveal holds the box off screen (`holdOffstage`).
    var offstageAlpha: CGFloat?
    var stage = Stage.committed
    var hasToolTip = false
    var needsTeardownForget = false
    func setToolTip(_ tip: String?) {
        guard tip != nil || hasToolTip else { return }
        if toolTip != tip { toolTip = tip }
        hasToolTip = tip != nil
    }
    var paintGhost = false
    var paintGhosts = 0
    weak var paintParent: PaintView?
    weak var ghostParent: NodeView?
    var firstDraw: DrawReceipt?
    package let kind: String
    var inlineText: [InlineText] = [] { didSet { inlineAccessibility = nil } }
    /// Its runs' elements, kept until the runs change, and what else made
    /// them (`textAccessibilityChildren`).
    var inlineKeyViews: [UInt32: InlineKeyView] = [:]
    var hasAssignedCustomActions = false
    var inlineAccessibility: (key: String?, actionRuns: [UInt32], elements: [NSAccessibilityElement])?
    var inlinePressed: (id: UInt32, down: NSPoint)?
    /// An SVG element a click in this `svg` went down on (LLP 1055.000 D17).
    var svgPressed: UInt32?
    /// Its button went down as a Control-click's context click (X85).
    var contextClicked = false
    var cachedTextSpec: Spec? { didSet { cachedTextHeadroom = nil; if cachedTextSpec == nil { cachedTextSpecKey = nil; cachedNeedsTint = nil } } }
    var cachedTextSpecKey: TextSpecKey?
    var cachedNeedsTint: Bool?
    var cachedTextHeadroom: Float?
    var proseMarker: CATextLayer?
    var textLayoutValid = false
    /// The node whose `accent-color` this view last read as its tint, nil for the system's (NodeColorMac.swift).
    var tintSource: ObjectIdentifier?
    /// The paragraph's text as a worker-painted surface (TextRasterMac.swift).
    var textRaster: IOSurface?
    var textRasterScale: CGFloat = 2
    var textRasterFrame: CGRect = .zero
    var textRasterOverflowLayer: CALayer?
    var textRasterKey: TextRasterKey?
    var textRasterReady = false
    var textRasterFailed = false
    var textRasterPending = false
    var textRasterUsesStrips = false
    /// The node this one was last mounted under (`prepareToMount(under:)`),
    /// which `inKeptRow` asks; nil where a mount named none, and once the
    /// node leaves its container.
    weak var mountParent: NodeView?
    /// `inKeptRow` as of a mount epoch (`NodeView.mountEpoch`).
    var keptRowCache: (epoch: UInt64, kept: Bool)?
    var flowShapes: [TextFlowShape] = []
    var columnRecord: ColumnRecord?  // LLP 1093 D7: fragments or columns
    var columnRulesLayer: CALayer?
    var cachedTextLayout: (width: CGFloat, paragraph: Paragraph)?
    var liveText: String?
    package var props: [String: String] = [:] { didSet { presenter?.propsChanged(self); presenter?.mouseChain.bubbledPress?.validate() } }
    var nativeActiveRefusals: [String: String] = [:]
    package var style: NodeStyle = [:] {
        didSet { if oldValue["display"] != style["display"] { Self.scrollLayoutEpoch &+= 1 } }
    }
    /// `hasLayoutBox`'s cache (LayoutBox.swift).
    package static var scrollLayoutEpoch: UInt64 = 0
    package var scrollLayoutSeen: UInt64?
    package var scrollLayoutBox = true
    #if DEBUG
    static var scrollLayoutWalksForTests = 0
    #endif
    /// What the host's own writers hid (a covered route, a tab a native control
    /// stands in for, a placement); a `display: none` box is hidden besides, as
    /// CSS removes it with its subtree, or its texts paint at its 0×0 frame's
    /// origin (recipes F19). Reading says whether it is hidden, for either reason.
    private var hostHidden = false
    var sectionInTable = false { didSet { if sectionInTable != oldValue { isHidden = hostHidden } } }
    /// Whether the host hid this view, whatever CSS's `display` says: what a
    /// projection or a placement saves and restores, since `isHidden` also
    /// reads `display: none` (review B1: restoring that wrote CSS's bit into
    /// the host's and kept the view hidden once it was displayed).
    package var hiddenByHost: Bool { hostHidden }
    package override var isHidden: Bool {
        get { super.isHidden }
        set {
            // Writing back "hidden" that only CSS's `display: none` made is not
            // the host's word (a save of `isHidden` restored; review B1): a
            // projection that means it hides again on its next pass.
            let css = style["display"]?.string == "none" || props["fixedHidden"] == "true"
            if !(newValue && css && !hostHidden && super.isHidden) { hostHidden = newValue }
            let wasHidden = super.isHidden
            let hidden = hostHidden || css || sectionInTable
            super.isHidden = hidden
            if wasHidden && !hidden {
                presenter?.session?.rasters?.affected(under: self)
                presenter?.session?.rasters?.destinationsChanged(under: self)
            }
            if shadowStand != nil { followShadowStand() }
        }
    }
    package var clipPath: CGPath?, clipRule = CGPathFillRule.winding
    package var handlers: Set<String> = [] { didSet { video?.update(); if handlers.contains("hover") != oldValue.contains("hover") || handlers.contains("pointermove") != oldValue.contains("pointermove") { syncHoverTracking() }; if handlers.intersection(FileDrag.events) != oldValue.intersection(FileDrag.events) { syncDropTypes() }; syncDisabledLook() } } // the media events the player reports; a hover handler's tracking area; a drop handler's dragged types; a disabled pressable's look
    var translatePx = CGPoint.zero, translatePercent = CGPoint.zero // `translate`: its lengths, and its percentages of the box (chess diary #4)
    var layoutOffset = CGPoint.zero, layoutResize = CGSize.zero // layout*: the box layout moved it from, and its surface's size from the laid-out one (LLP 1063)
    var surface: SurfaceLayer? { didSet { layerPaintCache = nil } } // its surface at a layout transition's size (`Surface.swift`)
    /// How far its frame stands from layout's: a lifted Arrange row's
    /// translation plus `stickyOffset` (`applyTransform`).
    package var arrangeShift = CGPoint.zero
    /// How far its scroller's scroll moves a sticky box (LLP 1083, `Sticky.swift`).
    package var stickyOffset = CGPoint.zero
    package var scale = CGPoint(x: 1, y: 1)
    package var rotate: CGFloat = 0
    var rotationAxis: [Double] = [0, 0, 0]
    weak package var presenter: Presenter?
    package var textArea: NSTextView?
    var textAreaScroll: NSScrollView?
    package var field: NSTextField?
    /// The page's own field, while `field` is the one the window's toolbar hosts (LLP 1115.002 D2, HeaderMac.swift).
    var pageField: NSTextField?
    /// A number input's stepper beside its field (`NumberStepperMac.swift`).
    var stepper: FieldStepper?
    /// The editor's text as the app was last told it (nil once the app has
    /// set the value since), a `value` that arrived while text was marked,
    /// applied when the composition ends, and whether a value is being
    /// written in (`FieldComposition.swift`).
    var toldText: String?
    var pendingFiltered = false
    var pendingValue: String?
    var writingValue = false
    package var scroll: ChainingScrollView?
    /// `box-shadow` (`BoxShadow.swift`): outer, and inset (LLP 1077 D4).
    var shadowCaster: ShadowCaster?
    var insetCaster: InsetShadowCaster?
    package var clipBox: NSView?
    /// The box's border, gradient and image pixels as sublayers (`BoxLayerMac.swift`).
    var boxBorder: CALayer?
    var kernelContentBox: NSRect?
    /// The padding layout resolved and sent with `kernelContentBox`: top,
    /// right, bottom, left (`nil` on a native button's unsaid side).
    package var kernelPadding: [CGFloat?]?
    var fieldInCell = false // a grouped form's field, which is borderless (NativeFieldsMac.swift)
    var boxFill: CALayer?
    /// `drawsPaint`, kept: AppKit asks `wantsUpdateLayer` of every view as it
    /// builds the layer tree each display cycle, and the decision reads
    /// colours and radii. Cleared by whatever it reads (style, size, clip,
    /// raster, symbol, surface).
    var layerPaintCache: Bool?
    /// What the host last wrote to AppKit accessibility (props and form state).
    struct AccessibilityWrite: Equatable { var actionGroup = false; var enabled = true; var identifier: String?; var label: String?; var hasButtonName = false; var help: String?; var required = false; var formInitialized = false; var text: TextAccessibilityWrite? }
    var hadFormActionRefs = false
    var lastAccessibilityWrite = AccessibilityWrite()
    var boxGradient: CAGradientLayer?
    var boxPattern: (any GradientPatterning)?
    package var hasSvgScene = false
    package var imageLayer: CALayer?
    /// While it flies as a shared element (LLP 1013.000 D4): where its image is drawn.
    package var flightLook: FlightLook?
    package var materialView: NSView?
    /// Where a grouped glass's transform animations play (`GlassGeometryMac.swift`).
    var glassFollower: GlassFollower?
    var layerOwnsTransform = false
    /// The backdrop blur's σ and mirrored box as last set (`Backdrop.swift`).
    var backdropDrawn: BackdropDrawn?
    /// `glassGroup`'s view and a grouped glass's isolation (`GlassGroup.swift`).
    var glassGroupView: NSView?
    var glassIsolation: NSView?
    var materialContent: NSView?
    /// The material it holds, as the author or the platform names it (`MaterialMac.swift`).
    var materialKind: String?
    /// Natural extent from the kernel, before the CSS client-size minimum.
    package var content = CGSize.zero
    /// Scrollable overflow origin before the node's own origin (`content` op `x`, `y`, <= 0).
    package var contentOrigin = CGPoint.zero
    /// The platform view returned by the dlopened iframe arm (@ref LLP 1020 D3).
    package var video: (any VideoPlaying)?
    package var web: NSView? { didSet { if web !== oldValue { placeWeb() } } }
    /// A canvas node's Metal layer (LLP 1009).
    package var metal: MetalView?
    package var canvasInput: CanvasInput?
    /// A canvas's children live here (LLP 1014): laid out by the kernel in
    /// the canvas's box, over the Metal layer; when the surface samples them
    /// they are painted into its children texture and this view composites
    /// at alpha 0. `needsCapture`: painted again at the next capture;
    /// `paintedThisTurn`: a draw on this turn is the capture's own.
    package var overlay: FlippedView?
    package var needsCapture = false
    package var paintedThisTurn = false
    /// Where a canvas's surface put this direct child (LLP 1014 D5): a 3×3
    /// homography, row major, from this node's own points to the canvas's,
    /// then its depth (larger nearer); `nil` is the kernel's frame.
    /// Hit-testing inverts it, nearest child first; accessibility reports the
    /// mapped box.
    package var placement: [Double]? {
        didSet { notePlacement(wasPlaced: oldValue != nil || placementHidden) }
    }
    private var hiddenBeforePlacement = false
    package var placementHidden = false {
        didSet {
            notePlacement(wasPlaced: placement != nil || oldValue)
            if placementHidden && !oldValue { hiddenBeforePlacement = hostHidden }
            if placementHidden { isHidden = true }
            else if oldValue { isHidden = hiddenBeforePlacement }
            setAccessibilityHidden(placementHidden || accessibilityInert)
        }
    }
    /// An image node's picture, once loaded (decoded off the main thread),
    /// the source it came from, and which load is current: a completion
    /// from an older load, or for a view that was destroyed, is dropped.
    var symbolView: NSImageView? { didSet { layerPaintCache = nil } }
    /// A template path's leaf instead of `symbolView` (IconShapeMac.swift).
    var symbolShape: IconShapeView? { didSet { layerPaintCache = nil } }
    /// Whether a symbol's leaf, either kind, is in this node.
    package var hasSymbolLeaf: Bool { symbolView != nil || symbolShape != nil }
    var symbolFound = false
    var symbolKey: String?
    var symbolRefusal: String?
    var symbolClip: NSView?
    var image: NSImage?
    package var displayedSource: String?
    package var raster: (any ImageLease)? { didSet { layerPaintCache = nil; if raster == nil { displayedSource = nil; presenter?.session?.rasters?.rasterCleared(id) } } }
    package var imageSource: String?
    package var loadGeneration = 0
    package var pressed = false { didSet { if pressed != oldValue { pressChanged() } } }
    /// How often a list renewed the view for another item (LLP 1078), by
    /// which a drag from it knows it still shows the item it lifted.
    package internal(set) var renewals = 0
    var keyboardPressed = false
    var press = PressFeedback() // LLP 1061: the feedback `pressed` drives
    var pressPaint = PressPaint() // LLP 1061 D7: the author's pressed paint
    var presentedAlpha: CGFloat = 1, disabledShown = false // the opacity presented, and whether the disabled look halves it (PressLookMac.swift)
    // @ref LLP 1038 D6 — projection does not overwrite authored inert.
    package var routeInert = false { didSet { presenter?.mouseChain.bubbledPress?.validate() } }
    /// What `setAccessibilityHidden` last wrote (`Accessibility.swift`).
    var accessibilityHiddenWritten = false
    var webArea: DialogWebArea? // served above it while it is a dialog drawn in the page (`dialogWebArea`)
    package var inert: Bool { inert(forAccessibility: false) }
    var accessibilityInert: Bool { inert(forAccessibility: true) }
    /// Inert by an `inert` attribute or a route behind a presentation, not by
    /// an open modal dialog or a full-screen route's cover: an event bubbling
    /// out of either still reaches it, as HTML's inertness keeps a node from
    /// being a target, not its listeners from the bubbling.
    var authoredInert: Bool { inert(forAccessibility: false, blocked: false) }
    private func inert(forAccessibility: Bool, blocked: Bool = true) -> Bool {
        if blocked {
            if presenter?.coverBlocks(self) == true { return true }
            if forAccessibility ? presenter?.dialogs.accessibilityBlocks(self) == true : presenter?.dialogs.blocks(self) == true { return true }
        }
        var ancestor: NSView? = self, walked: [ObjectIdentifier] = [], inert = false
        while let view = ancestor {
            if let known = NodeView.hitInert?[ObjectIdentifier(view)] { inert = known; break }
            walked.append(ObjectIdentifier(view))
            if let node = view as? NodeView, node.routeInert || node.props["inert"] == "true" { inert = true; break }
            if let node = view as? NodeView, presenter?.dialogs.owns(node) == true { break }
            ancestor = presenter?.authoredSuperview(of: view) ?? view.superview
        }
        // Every view walked ends at the same answer, so a hit test asks each ancestor once.
        if NodeView.hitInert != nil { for id in walked { NodeView.hitInert?[id] = inert } }
        return inert
    }
    /// The ancestor walk's answers while a hit test runs: it asks every node it visits whether it is
    /// inert, and nothing that decides it changes until it returns. Without them a hit test in a long
    /// list walked to the root from each node, most of the main thread's time while content scrolled
    /// under the pointer.
    static var hitInert: [ObjectIdentifier: Bool]?
    static var hitDepth = 0
    /// `aria-hidden` on this node or an ancestor: off the accessibility tree.
    var accessibilityHiddenByProp: Bool {
        sequence(first: self as NSView, next: { self.presenter?.authoredSuperview(of: $0) ?? $0.superview }).contains { ($0 as? NodeView)?.props["accessibilityElementsHidden"] == "true" }
    }
    package var disabled: Bool { props["disabled"] == "true" }
    /// The pointer's tracking, for a `hover` handler (LLP 1005 §3).
    var tracking: NSTrackingArea?
    /// Images loaded since launch (smoke reporting).
    /// The session's text engine (LLP 1031 D12: the catalog is the session's).
    package var text: TextEngine? { presenter?.session?.text }
    package var canvases: Canvases? { presenter?.session?.canvases }

    /// A native button's command is its own too (a confirmation's close row, LLP 1069.011.000 D9).
    package var pressable: Bool { handlers.contains("press") || defaultLink != nil || presenter?.invocation(of: self) != nil }
    package var panelRouteRoot = false { didSet { if oldValue != panelRouteRoot { applyBoxLayer(); needsDisplay = true; materialContent?.needsDisplay = true } } }
    /// Whether the focus here matches `:focus-visible`, so its ring shows (`FocusMac.swift`).
    var focusVisible = false { didSet { if focusVisible != oldValue { noteFocusRingMaskChanged(); lookState(focus: focusVisible) } } }
    /// A focused field whose ring Exact draws (LLP 1104 D6; `showFieldFocus`).
    var fieldFocused = false { didSet { if fieldFocused != oldValue { applyBoxLayer(); needsDisplay = true } } }
    /// A key down's default action at a focused node; its `key` handlers
    /// heard it before AppKit delivered it (`Presenter.keyDown`, KeyEvents.swift).
    /// Space on a pressable fires `press`; Return is the default button's (LLP 1115.000 D7.3), and here only follows a focused link, as Safari does, or presses a menu's row or a button the author opted in (`pressesOnReturn`).
    package override func keyDown(with event: NSEvent) {
        guard !inert else { return }
        if inputCanvas?.canvasInput?.key(event, down: true, source: self) == true { return }
        guard !disabled else { return }
        if presenter?.menus.key(event) == true || presenter?.dialogs.key(event) == true { return }
        if paragraphCommand(event) { return }
        let name = NodeView.keyName(event)
        // Sequential focus from here, a stop or not (KeyViewLoopMac.swift): which views are stops follows macOS "Keyboard navigation" (LLP 1115.000 D7.2).
        if name == "Tab", event.modifierFlags.intersection([.command, .control, .option]).isEmpty, let window {
            presenter?.tab(from: self, back: event.modifierFlags.contains(.shift), in: window)
            return
        }
        let held = KeyCodes.held(event.modifierFlags)
        if presenter?.reorders.key(self, name) == true || presenter?.controls.roleKey(self, name, held: held) == true || presenter?.controls.radioKey(self, name, held: held) == true { return }
        let presses = name == " " || name == "Enter" && pressesOnReturn
        if isButton, !pressable, presses {
            activateNative()
            return
        }
        if pressable, linkDestination == nil ? presses : name == "Enter" {
            if name == " " { keyboardPressed = true; pressed = true }
            let canvas = inputCanvas, ownerWindow = window
            presenter?.press(id)
            finishPress(canvas: canvas, window: ownerWindow, pointer: false)
            return
        }
        if keyCommand(event) { return }
        super.keyDown(with: event)
    }
    package override func keyUp(with event: NSEvent) {
        if NodeView.keyName(event) == " " { releaseKeyboardPress() }
        guard !inert else { return }
        if inputCanvas?.canvasInput?.key(event, down: false, source: self) != true { super.keyUp(with: event) }
    }
    func releaseKeyboardPress() {
        guard keyboardPressed else { return }
        keyboardPressed = false
        pressed = false
    }
    package override func flagsChanged(with event: NSEvent) {
        guard !inert else { return }
        if canvasInput?.flags(event) != true { super.flagsChanged(with: event) }
    }
    /// ⌘A while this node's field is being edited. The Edit menu is the
    /// usual path; this catches it when that item is disabled (a secure
    /// field) or when the event arrives at the window rather than the app.
    package override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if paragraphCommand(event) { return true }
        if let editor = textArea, NodeView.isCommandA(event), window?.firstResponder === editor {
            editor.selectAll(nil)
            return true
        }
        if let f = field, NodeView.isCommandA(event),
           window?.firstResponder === f || window?.firstResponder === f.currentEditor() {
            NodeView.selectAll(in: f)
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
    /// ⌘A and ⌘C at a focused paragraph act on the reader's selection.
    private func paragraphCommand(_ event: NSEvent) -> Bool {
        guard isParagraph, window?.firstResponder === self, NodeView.isCommandAlone(event) else { return false }
        switch NodeView.commandKey(event) {
        case "a": presenter?.selection.selectAll(in: window)
        case "c": presenter?.selection.copy()
        default: return false
        }
        return true
    }
    /// Command-A with no other modifier.
    static func isCommandA(_ event: NSEvent) -> Bool {
        event.type == .keyDown && isCommandAlone(event) && commandKey(event) == "a"
    }
    /// Select the field's whole value. A secure editor can ignore `selectAll:`.
    static func selectAll(in f: NSTextField) {
        if let editor = f.currentEditor() {
            editor.selectAll(nil)
            if editor.selectedRange.length == 0 {
                let n = (editor.string as NSString).length
                if n > 0 { editor.selectedRange = NSRange(location: 0, length: n) }
            }
        } else {
            f.selectText(nil)
        }
    }
    /// The tracking area a `hover` handler needs (LLP 1005 §3), on the node
    /// or an inline run, kept while one wants it. `.inVisibleRect`: AppKit
    /// keeps its rect, so nothing here overrides `updateTrackingAreas` —
    /// AppKit called that on every node view, thousands of them, each time
    /// the scroll view moved, and posted a notification for each (25 ms/s
    /// of a fling's main thread on bones, 2026-09-30, against SwiftUI's 9).
    package override func resetCursorRects() {
        super.resetCursorRects()
        guard !held else { return }
        if let cursor = boxCursor { addCursorRect(bounds, cursor: cursor); return }
        // An inline link has a pointing hand over its own fragments (LLP 1115 §3).
        for run in inlineText where run.isLink && !run.hidden {
            for rect in inlineRects(run) { addCursorRect(rect, cursor: .pointingHand) }
        }
    }
    func syncHoverTracking() {
        let wants = handlers.contains("hover") || handlers.contains("pointermove") || inlineText.contains(where: { $0.handlers.contains("hover") })
        if wants, tracking == nil {
            let t = NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .mouseMoved, .activeInKeyWindow, .inVisibleRect], owner: self, userInfo: nil)
            addTrackingArea(t)
            tracking = t
        } else if !wants, let t = tracking {
            removeTrackingArea(t)
            tracking = nil
        }
    }
    package override func mouseEntered(with event: NSEvent) { presenter?.trackPointer(event) }
    package override func mouseMoved(with event: NSEvent) {
        presenter?.trackPointer(event)
        // A canvas a sibling covers still takes the move (its host emits
        // nothing for a covered point), so its next motion is one step.
        if let input = canvasInput, presenter?.trackedCanvas !== input { _ = input.pointer(event, phase: "move") }
    }
    package override func mouseExited(with event: NSEvent) { presenter?.trackPointer(event) }
    /// A control is a leaf, as UIKit makes one: VoiceOver reads its name.
    /// The exception is a descendant with a role of its own, which stays its
    /// child as on the web (`controlAccessibilityChildren`). An image or a
    /// range is a leaf.
    package override func accessibilityChildren() -> [Any]? {
        if props["accessibilityElementsHidden"] == "true" || accessibilityHiddenWritten || held { return [] }
        if semanticTag == "table", let native = presenter?.dataTables.native(self) { return childNodes.filter { $0.semanticTag == "caption" } + [native as NSView] }
        if actsAsButton || isReorderAccessibilityButton { return withAtoms(controlAccessibilityChildren()) }
        return props["accessibilityRole"] == "img" || rangeRole != nil ? nil : withAtoms(textAccessibilityChildren() ?? inDrawnOrder(exposed(super.accessibilityChildren())))
    }
    /// The viewport's projected children must point back to it. Otherwise
    /// moving to a modal's authored container exposes the page behind it.
    private var modalAccessibilityParent: NSView? {
        guard let presenter, presenter.macModalAccessibilityChildren?.contains(where: { $0 === self }) == true else { return nil }
        return presenter.viewport
    }
    /// The parent the page's tree serves it in; a dialog's web area stands between (`dialogWebArea`).
    var pageAccessibilityParent: Any? { modalAccessibilityParent ?? withoutWebArea { super.accessibilityParent() } }
    package override func accessibilityParent() -> Any? { dialogWebArea ?? pageAccessibilityParent }
    /// A control's descendants with a role of their own, as the web keeps
    /// them: Chrome's `<button><h2>` is button › heading (X74). Nil when it
    /// holds only text and images, so it stays a leaf read once by its name.
    private func controlAccessibilityChildren() -> [Any]? {
        let named: Set<NSAccessibility.Role> = [.staticText, .image]
        let children: [Any] = super.accessibilityChildren() ?? []
        let own = children.filter { child in
            let role = (child as? NSView)?.accessibilityRole() ?? (child as? NSAccessibilityElement)?.accessibilityRole()
            return role.map { !named.contains($0) } ?? false
        }
        return own.isEmpty ? nil : own
    }
    package override func accessibilityAttributeNames() -> [NSAccessibility.Attribute] {
        withTableAttributes(super.accessibilityAttributeNames()) + (["AXLanguage"] + Self.ariaAttributes.filter { ariaAttribute($0) != nil }).map { .init(rawValue: $0) }
    }
    package override func accessibilityAttributeValue(_ attribute: NSAccessibility.Attribute) -> Any? {
        if attribute == .parent, let parent = dialogWebArea ?? modalAccessibilityParent { return parent }
        if attribute == .role, let role = reorderAccessibilityRole { return role.rawValue }
        if attribute.rawValue == "AXLanguage" {
            let language = paragraphLanguage
            return language.isEmpty ? nil : language
        }
        return ariaAttribute(attribute.rawValue) ?? tableAttribute(attribute) ?? super.accessibilityAttributeValue(attribute)
    }
    /// `aria-hidden` takes the node and its subtree off the tree, as the
    /// web's does (onboarding F16: a checkbox's visible label stayed exposed).
    package override func isAccessibilityElement() -> Bool {
        accessibilityExposed && props["accessibilityElementsHidden"] != "true" && !held && (semanticTag != "table" || presenter?.dataTables.native(self) == nil) && (super.isAccessibilityElement() || isReorderAccessibilityButton)
    }
    /// A grouped grip's role, for AppKit's typed and legacy getters alike.
    private var reorderAccessibilityRole: NSAccessibility.Role? { isReorderAccessibilityButton ? .button : nil }
    package override func accessibilityRole() -> NSAccessibility.Role? { reorderAccessibilityRole ?? super.accessibilityRole() }
    /// Where an image source resolves, as a page resolves `src`: an `http(s)`
    /// URL as is; a relative path under the asset root (`EXACT_ASSETS`, else
    /// the current directory) and never outside it; anything else (`file:`,
    /// `..` escaping the root) does not load.
    package static func resolveSource(_ source: String, app: ExactApp?) -> URL? {
        if let u = URL(string: source), let scheme = u.scheme {
            return scheme == "http" || scheme == "https" ? u : nil
        }
        return app?.resolveAsset(source)
    }

    /// One bounded, session-owned pipeline. Replacement keeps the old raster
    /// and natural size until a matching new backing is accepted, or the new
    /// source fails for good (LLP 1145 D5).
    func loadImage(_ source: String) {
        let previousSource = imageSource, previousGeneration = loadGeneration
        imageSource = source; MediaLink.pictureChanged?(self)
        loadGeneration += 1
        if source.hasPrefix("symbol:") { presenter?.session?.rasters?.cancel(id); raster = nil; updateSymbol(); return }
        clearSymbol(); image = nil
        if previousSource?.hasPrefix("symbol:") == true { presenter?.intrinsic(id, nil) }
        guard let session = presenter?.session else { return }
        // A source the loader refuses is this view's now, and leaves no picture (LLP 1145 D5)
        guard let rasters = session.rasters else { imageSource = previousSource; loadGeneration = previousGeneration; return }
        rasters.load(self, source: source, resolver: session.app.resolver)
    }

    /// The lease is this load's: shown, its natural size answered for the
    /// loader to report (`RasterLoader.reconcile`, one report per turn).
    package func acceptRaster(_ lease: any ImageLease, generation: Int) -> CGSize? {
        guard loadGeneration == generation, let presenter, presenter.views[id] === self else { return nil }
        // A redisplay doesn't re-ask the image layer for a replaced bitmap.
        raster = lease; ImageLink.animated?.attach(self); applyImageLayer()
        self.needsDisplay = true
        if let c = canvasAbove { c.needsCapture = true; canvases?.scheduleCapture() }
        presenter.boxFilters?.changed(self)
        return lease.image.naturalSize
    }

    /// The picture leaves the view and its box is drawn empty: a package's
    /// picture revoked, or a source that failed for good (LLP 1145 D5). Its
    /// player, filters and canvas capture follow, as they follow an accepted one.
    package func withdrawRaster() {
        raster = nil; ImageLink.animated?.attach(self); applyImageLayer(); needsDisplay = true
        if let c = canvasAbove { c.needsCapture = true; canvases?.scheduleCapture() }
        presenter?.boxFilters?.changed(self)
    }

    /// The view is gone: no load in flight may report for it.
    func forget() {
        scroll?.snap = ScrollSnap.State()
        holdGone() // out of the map: a hold on it is let go (HeldState.swift)
        presenter?.forgetParagraph(self)
        cancelSurfaceControls()
        invalidateText()
        cachedTextLayout = nil
        dropTextRaster()
        loadGeneration += 1
        presenter?.session?.rasters?.cancel(id)
        raster = nil
        imageSource = nil; MediaLink.pictureGone?(self)
        clearSymbol()
        image = nil
        video?.invalidate(); video = nil
        destroyEmbedded()
        web = nil
        glassFollower?.removeFromSuperlayer(); glassFollower = nil
        keepHold()
        presenter = nil
    }

    init(id: UInt32, kind: String, presenter: Presenter) {
        self.id = id
        firstDraw = presenter.session?.drawReceipt()
        self.kind = kind
        self.presenter = presenter
        super.init(frame: .zero)
        wantsLayer = kind != "text"
        // A frame change during live resize repaints at the new width
        // instead of stretching stale pixels.
        layerContentsRedrawPolicy = .duringViewResize
        focusRingType = .exterior // a pressable's ring, outside its box (`FocusMac.swift`)
        if kind == "canvas", let m = SurfacesLink.installed?.makeMetalView() {
            addSubview(m)
            metal = m
            let o = FlippedView(frame: .zero)
            o.autoresizingMask = [.width, .height]
            addSubview(o)
            overlay = o
            Self.canvasOverlays.add(o)
        }
        if kind == "textarea" { makeTextArea() }
        if kind == "input" {
            let f = makeField(.plain)
            addSubview(f)
            field = f
        }
        if kind == "video" || kind == "native" { presenter.leaves?.embed(self) } // a video's player, a module's box (LLP 1068 §5.1); a web view waits for the props (`embedFrame`)
    }
    required init?(coder: NSCoder) { nil }
    package override var isFlipped: Bool { true }

    /// Where children go: the scroll document view, or this view; a glass
    /// group innermost (`GlassGroup.swift`).
    package var container: NSView { glassGroupContent ?? baseContainer }
    package var grid: GridPlace? // where layout put this box and where it is drawn (`PixelGridMac.swift`)
    /// Whether `applyFrame` has laid this view out (LLP 1145 D5).
    package var hasPresenterFrame = false

    /// Something under a canvas repainted outside a batch (LLP 1014 D4 b, c):
    /// the canvas captures again on this run-loop turn — unless the draw is
    /// the capture's own, or follows a batch that already captured.
    package func repaintThrough() {
        guard !Capture.capturing, !Capture.redrawingBackingStore, let c = canvasAbove, !c.paintedThisTurn else { return }
        c.needsCapture = true
        canvases?.scheduleCapture()
    }

    // Its scroll state (`NodeScrollMac.swift`).
    var scrollEventQueued = false
    var lastScrollEvent = CGPoint.zero
    var scrollEnd: ScrollEnd?
    // display:none removes the CSS box, but retains its stored scroll position.
    // UIKit/AppKit collapse the native extent; keep that transient reset out of
    // scroll events and restore only when the box returns.
    var beforeLayoutScroll: CGPoint?
    var hiddenScroll: CGPoint?
    var followedScroll: (top: CGFloat, end: Bool)?
    /// The scroll anchor chosen before a batch (`ScrollAnchoringMac.swift`).
    var scrollAnchor: (node: NodeView, y: CGFloat)?
    var pendingScrollLeft: Double?
    var pendingScrollTop: Double?

    private func notePlacement(wasPlaced: Bool) {
        let placed = placement != nil || placementHidden
        guard placed != wasPlaced else { return }
        if placed { Self.placedViews.add(self) }
        else { Self.placedViews.remove(self) }
    }

    /// A homography applied to a point (row major, projective).
    static func map(_ h: [Double], _ p: NSPoint) -> NSPoint {
        let w = h[6] * p.x + h[7] * p.y + h[8]
        guard abs(w) > 1e-9 else { return NSPoint(x: CGFloat.infinity, y: CGFloat.infinity) }
        return NSPoint(x: (h[0] * p.x + h[1] * p.y + h[2]) / w, y: (h[3] * p.x + h[4] * p.y + h[5]) / w)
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

    /// A window point in this node's own coordinates: AppKit's conversion,
    /// through each transformed box on the way (LLP 1077 D8), and through the
    /// surface's placement when this node is under a placed child (LLP 1014
    /// D5) — the canvas reached first the same way, then the child's points.
    package func local(_ windowPoint: NSPoint) -> NSPoint {
        guard let placed = placedAncestor, let h = placed.placement, let inv = NodeView.invert(h),
              let overlay = placed.superview, let canvas = overlay.canvasOverlayOwner else {
            return descend(windowPoint)
        }
        let inChild = NodeView.map(inv, canvas.local(windowPoint))
        return descend(inChild, from: placed)
    }

    /// The placement changed: accessibility sees the new box.
    package func placementChanged() {
        NSAccessibility.post(element: self, notification: .layoutChanged)
    }

    /// Hit-testing through the surface's placements (LLP 1014 D5): a canvas
    /// whose children are placed maps the point through each child's
    /// inverse, topmost first — straight from the canvas to the child,
    /// skipping the box AppKit would test. A placed child is only where the
    /// surface put it, never at its kernel frame: the rest of the overlay
    /// (children the surface left in place) is tested in AppKit's order
    /// without them, and then the canvas itself is the hit.
    package override func hitTest(_ point: NSPoint) -> NSView? {
        if isProjectedSectionWrapper { return nil }
        // A plain leaf or clipped box cannot hit beyond its frame. Visible
        // overflow and transformed or placed children still need the full walk.
        if overlay == nil, !frame.contains(point), (clipsToBounds || subviews.isEmpty),
           plane == nil, glassGeometry == nil, slopHit(point) == nil { return nil }
        NodeView.hitDepth += 1
        if NodeView.hitDepth == 1 { NodeView.hitInert = [:] }
        defer { NodeView.hitDepth -= 1; if NodeView.hitDepth == 0 { NodeView.hitInert = nil } }
        guard !inert, !held, !isHiddenOrHasHiddenAncestor, placedAncestor?.placementHidden != true, let point = spaceHit(point) else { return nil }
        let local = convert(point, from: superview)
        if let area = rowBezelHitRect, !area.contains(local) { return nil }
        if let clip = presentedClipPath, !clip.contains(local, using: clipRule) { return nil }
        if !fragmentHit(local) { return nil }
        if isSurfaceControl, !cssVisibilityHidden, hitBounds.contains(local) { return self }
        if let geometry = glassGeometry {
            guard geometry.a > 0, geometry.d > 0 else { return nil }
            if let hit = materialView?.hitTest(local) { return hit }
            if let hit = overflowHit(point) { return hit }
            let unmapped = local.applying(geometry.inverted())
            if materialBox.contains(unmapped) || hitBounds.contains(unmapped) {
                return refusesOwnHit(self, local: unmapped) ? nil : self
            }
            return nil
        }
        func ordinary() -> NSView? {
            let found = raisedHit(super.hitTest(point), point) ?? overflowHit(point) ?? scrollReachHit(point) ?? slopHit(point)
            // Empty scroll chrome keeps the scroll view's wheel route. Its
            // mouse contact forwards to this node; children and native
            // scrollers keep their own hits.
            let emptyScroll = found != nil && (found === scroll || found === scroll?.contentView || found === scroll?.documentView)
            let hit: NSView? = emptyScroll ? scroll : (found != nil && found === overlay ? self : found)
            // `pointer-events: none`, and this box's own hit when it is
            // `visibility: hidden` (`CssVisibility.swift`). A descendant
            // node that computes `visible` still takes the click.
            if let hit, refusesOwnHit(hit, local: convert(point, from: superview)) { return nil }
            return hit
        }
        guard let overlay, let sup = superview else { return ordinary() }
        let placed = NodeView.structural(overlay.subviews).filter { $0.placement != nil || $0.placementHidden }
        guard !placed.isEmpty else { return ordinary() }
        let inCanvas = convert(point, from: sup)
        if clipsOneAxis, !oneAxisClipContains(inCanvas) { return ordinary() }
        guard !isHidden, hitBounds.contains(inCanvas) || clipsOneAxis && oneAxisClipContains(inCanvas) else { return nil }
        // Ordinary HUD paints above the captured children, so it hits first.
        let inOverlay = overlay.convert(inCanvas, from: self)
        for child in NodeView.hitOrder(overlay.subviews) where (child as? NodeView)?.placement == nil && (child as? NodeView)?.placementHidden != true {
            if let hit = child.hitTest(inOverlay) { return hit }
        }
        // Nearest first: what is seen on top is what a tap reaches.
        for child in placed.reversed().sorted(by: { ($0.placement?[9] ?? 0) > ($1.placement?[9] ?? 0) }) {
            guard let h = child.placement, let inv = NodeView.invert(h) else { continue }
            let p = NodeView.map(inv, inCanvas)
            guard child.bounds.contains(p) else { continue }
            // Into the child's superview's space, where AppKit expects it.
            let inOverlay = NSPoint(x: child.frame.minX + p.x, y: child.frame.minY + p.y)
            if let hit = child.hitTest(inOverlay) { return hit }
        }
        // Missed by every child: the canvas itself, unless it lets the
        // pointer through (`pointer-events: none`, as `ordinary` says).
        return hitBounds.contains(inCanvas) && !refusesOwnHit(self, local: inCanvas) ? self : nil
    }

    /// AppKit stops at the final frame. Ask children where visible overflow
    /// or an animated surface extends past it, in their unchanged coordinates.
    private func overflowHit(_ point: NSPoint) -> NSView? {
        guard !isHidden, scroll == nil, clipBox == nil || clipsOneAxis || surface != nil, !clipsToBounds, !container.subviews.isEmpty else { return nil }
        let local = convert(point, from: superview)
        if clipsOneAxis, !oneAxisClipContains(local) { return nil }
        let box = glassGeometry.map { materialBox.applying($0) } ?? bounds
        let outsideX = local.x < box.minX || local.x >= box.maxX
        let outsideY = local.y < box.minY || local.y >= box.maxY
        guard outsideX || outsideY else { return nil }
        if let surface, overflowClips {
            guard surface.clip.path?.contains(local) != false else { return nil }
        } else if !clipsOneAxis {
            if outsideX && (style["overflow_x"]?.string ?? "visible") != "visible" { return nil }
            if outsideY && (style["overflow_y"]?.string ?? "visible") != "visible" { return nil }
        }
        let order = container.subviews.enumerated().sorted {
            let (a, b) = ($0.element.layer?.zPosition ?? 0, $1.element.layer?.zPosition ?? 0)
            return a != b ? a > b : $0.offset > $1.offset
        }
        for case let child as NodeView in order.map(\.element) {
            if let hit = child.hitTest(container.convert(local, from: self)) { return hit }
        }
        return nil
    }

    /// The laid-out box on screen, through the placement of the placed child this node is (or is under), for
    /// assistive technology — the same box the agent's `layout` reports, not the frame reach draws (LLP 1123 D13).
    package override func accessibilityFrame() -> NSRect {
        if placedAncestor?.placementHidden == true { return .zero }
        guard placedAncestor?.placement != nil || laidOutBox != bounds || drawnOffFrame, let win = window else { return super.accessibilityFrame() }
        return win.convertToScreen(drawnRect(laidOutBox))
    }

    /// Whether this view draws in the dark appearance. The **owning view's**
    /// appearance, not `NSAppearance.currentDrawing()`: `currentDrawing()`
    /// names whatever is drawing at that instant, and colours are not all
    /// applied inside a draw — a field's `textColor` is assigned in
    /// `applyStyle`. @ref LLP 1034 D2
    package var drawsDark: Bool {
        effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
    }

    /// The four channels a colour row carries, resolved. A fixed colour is
    /// the four; a `light-dark()` pair is two fours and this picks one
    /// (LLP 1034 D1). Anything else is not a colour.
    package func channels(_ key: String, dark: Bool? = nil) -> [Double]? {
        style[key].flatMap { $0.channels(dark: dark ?? drawsDark, contrast: drawsHighContrast, elevated: window is SheetWindow, tint: ownTint(for: $0)) }
    }

    /// Whether any colour on this node is a pair — what says an appearance
    /// change is something to this view rather than nothing. A paragraph
    /// with no `text_color` row counts: its ink is the canvas text's (`paragraphSpec`).
    var hasSchemeColor: Bool {
        style.values.contains { $0.isSchemeColor || $0.isSchemeGradient || $0.containsSystemColor }
            || (isParagraph && (style["text_color"] ?? .null) == .null)
    }

    /// Cached text and colours assigned outside a draw must be resolved again.
    /// Inline nodes have no native appearance callback; invalidate their owner too.
    /// @ref LLP 1034 D2
    package override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        presenter?.tables.appearanceChanged(self); refreshGroupedSeparator(); presenter?.navigation.stackSplit.recolor(self)
        if let regions = presenter?.session?.regions, regions.owns(self) { regions.geometryChanged() }
        // An `svg`'s paints are resolved again; paint motion hears the appearance (LLP 1062 D4).
        presenter?.svg?.reappear(id, dark: drawsDark, clock: presenter?.session?.clock, tint: viewTint); presenter?.session?.noteAppearance(self)
        // A path icon's fill is a resolved colour; an image view resolved its tint as it drew.
        tintIconShape()
        reapplyColors(repaintNode: hasSchemeColor || fieldGround != nil || inlineText.contains(where: { $0.hasSchemeColor }))
    }
    /// A system colour changed under this view (the accent, LLP 1095 D5):
    /// what it resolved is applied again, as for an appearance change; an
    /// untinted symbol follows the accent, so it counts too.
    func systemColorsChanged() {
        presenter?.navigation.stackSplit.recolor(self)
        reapplyColors(repaintNode: hasSchemeColor || hasSymbolLeaf || inlineText.contains(where: { $0.hasSchemeColor }))
    }
    func reapplyColors(repaintNode: Bool = true) {
        if repaintNode {
            paragraphOwner.invalidateText()
            paragraphOwner.needsDisplay = true
            applyStyle(style)
            needsDisplay = true
        }
        presenter?.controls.appearanceChanged(self)
    }
    package func number(_ key: String, _ fallback: CGFloat = 0) -> CGFloat {
        if let n = style[key]?.number { return CGFloat(n) }
        return fallback
    }

    /// The field for an input: `NSSecureTextField` for `type="password"`
    /// (the web's masking), `NSSearchField` for a native `type="search"`, a
    /// plain one otherwise; the same delegate, borderless, the node paints
    /// its own box.
    func makeField(_ kind: FieldClass) -> NSTextField {
        let f: NSTextField = switch kind {
        case .secure: SecureField(frame: .zero)
        case .search: SearchField(frame: .zero)
        case .plain: Field(frame: .zero)
        }
        f.isBordered = false
        f.isBezeled = false
        f.drawsBackground = false
        f.backgroundColor = .clear
        (f.cell as? NSTextFieldCell)?.drawsBackground = false
        f.focusRingType = .none
        f.isEditable = true
        f.isSelectable = true
        f.delegate = self
        f.formatter = TextInputFormatter(self)
        f.cell?.isScrollable = true
        f.cell?.wraps = false
        f.cell?.usesSingleLineMode = true
        return f
    }

    package func applyPlaceholder(_ f: NSTextField) {
        if pageField != nil { return syncBarField() }
        let text = props["placeholder"] ?? ""
        let font = f.font ?? NSFont.systemFont(ofSize: NSFont.systemFontSize)
        if text.isEmpty {
            keepingEditing(f) { f.placeholderAttributedString = nil; f.placeholderString = nil }
            return
        }
        // Not `placeholderTextColor`: that tracks the window's appearance, so
        // a white field in a dark app (the night) paints a light placeholder
        // and it vanishes. Mute this field's text color — the web's
        // `input::placeholder` (`#3c3c434c` on black type).
        // An authored `::placeholder` colour wins, its alpha its own (LLP 1104 D3).
        let ink = placeholderColor ?? (isNativeTextControl ? ThemeRoles.color("placeholder", in: self, or: NSColor.placeholderTextColor) : (f.textColor ?? SystemColor.canvasText).withAlphaComponent(0.30))
        let words = NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: ink])
        keepingEditing(f) { f.placeholderAttributedString = words }
    }

    func applyProps(set: [String: String], clear: [String]) {
        if clear.contains("action") { cancelSurfaceControls() }
        if clear.contains("scrollLeft") { pendingScrollLeft = nil }
        if let raw = set["scrollLeft"], let left = Double(raw), left.isFinite { pendingScrollLeft = left }
        if clear.contains("scrollTop") { pendingScrollTop = nil }
        if let raw = set["scrollTop"], let top = Double(raw), top.isFinite { pendingScrollTop = top }
        if pendingScrollTop != nil || pendingScrollLeft != nil { presenter?.pendingScrolls.insert(id) }
        let popoverTouched = set["popover"] != nil || clear.contains("popover")
        let wasOutOfFlow = popoverTouched ? ["absolute", "fixed"].contains(layoutPosition) : false
        var next = props
        for k in clear { next.removeValue(forKey: k) }
        for (k, v) in set { next[k] = v }
        props = next
        let value = fieldValueWrite(set: set, clear: clear)
        if popoverTouched { popoverFlowChanged(wasOutOfFlow: wasOutOfFlow) }
        if set["fixedHidden"] != nil || clear.contains("fixedHidden") { isHidden = hostHidden }
        if set["fixedHost"] != nil || clear.contains("fixedHost") { presenter?.fixedOverlay.noteHost(id) }
        if isParagraph, hasInlineLinkCursorRects, ["textOffset", "textLeft", "textWidth"].contains(where: { set[$0] != nil || clear.contains($0) }) { presenter?.noteInlineCursorRects(self) }
        if set["listMarker"] != nil || clear.contains("listMarker") { layoutProseMarker() }
        if set["groupedSeparator"] != nil || clear.contains("groupedSeparator") { applyGroupedSeparator() }
        if set["symbolEffectValue"] != nil || clear.contains("symbolEffectValue") || set["symbolColorWritten"] != nil || clear.contains("symbolColorWritten")
            || set["symbolFillRule"] != nil || clear.contains("symbolFillRule") { updateSymbol() }
        applyTextArea(value: value)
        remakeFieldIfNeeded()
        if let f = field {
            if let v = value {
                // While the field is being edited its field editor holds the
                // caret; write there so the caret survives, as in a text view.
                if let editor = editingEditor { writeValue(v, into: editor) } else if f.stringValue != v { f.stringValue = v; toldText = nil; pendingValue = nil }
            }
            applyPlaceholder(f)
            applyFieldProps(f)
            styleNativeField()
            updateNumberStepper() // the platform's stepping control for `type="number"` (LLP 1116.007 D4)
        }
        // Each AppKit accessibility write posts a notification, changed or
        // not: write only what differs from the last write. The first form
        // sync establishes enabled/help/required (`Accessibility.swift`).
        let last = lastAccessibilityWrite
        var ax = last
        ax.enabled = !disabled && !ariaUnavailable
        ax.identifier = props["testId"]
        ax.label = props["accessibilityLabel"]
        if ax.hasButtonName && !usesButtonName { ax.hasButtonName = false }
        if ax != last {
            if ax.enabled != last.enabled { setAccessibilityEnabled(ax.enabled) }
            if ax.identifier != last.identifier { setAccessibilityIdentifier(ax.identifier) }
            if ax.label != last.label || ax.hasButtonName != last.hasButtonName {
                if accessibilityLabel() != ax.label { setAccessibilityLabel(ax.label) }
                ax.hasButtonName = false
                ax.text = nil
            }
            lastAccessibilityWrite = ax
        }
        updateTextAccessibility()
        updateRoleAccessibility()
        if kind == "image", let src = props["imageSource"], src != imageSource { renewSource(); loadImage(src) }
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
        updateMaterial()
        if Self.paints(set: set, clear: clear) { needsDisplay = true }
    }

    // Empty container layers carry geometry and children, with no bitmap.
    private(set) var hasBoxPaint = false
    package override var wantsUpdateLayer: Bool {
        if let readerParagraph, readerParagraph.hasPixels {
            return !hasBoxPaint && !Capture.capturing && canvasAbove == nil
        }
        if kind == "text" { return rastersText }
        // A box the layer can say keeps no backing store (`BoxLayerMac.swift`).
        return layerBoxEligible && !Capture.capturing && !drawsPaint
    }
    package override func updateLayer() {
        // AppKit has rewritten the layer's geometry by now: the authored
        // transform goes back on (as after `layout()`).
        applyTransform()
        if let readerParagraph {
            readerParagraph.update(self)
            layer?.contents = nil
        } else if kind == "text" {
            // AppKit asks for its overdraw as well as for what is on screen.
            // Only what is on screen without pixels is painted here, rather
            // than shown blank; the rest is a worker's. With both workers
            // busy, the pump asks again: AppKit is about to clear this
            // view's dirty flag, and an appearance change dirties every
            // text at once (X82).
            if let presenter, !presenter.textRasters.ensure(self, urgent: presenter.textIsVisible(self)) {
                presenter.requestTextPublication()
            }
            if textRaster != nil { presentTextRaster() } else { layer?.contents = nil }
        } else {
            layer?.contents = nil
            applyLayerPaint()
        }
        repaintThrough()
        if presenter?.views[id] === self { firstDraw?.drawn() }
    }

    /// Whether the style clips the children (`overflow: hidden` or `clip`; a paragraph's
    /// any overflow but `visible`; line-clamp, LLP 1054 P3). Without a clip box
    /// it is `clipsToBounds` (`applyStyle`; a landing flight, `FlightsMac`).
    package var overflowClips: Bool {
        let ox = style["overflow_x"]?.string ?? "visible", oy = style["overflow_y"]?.string ?? "visible"
        return kind == "text" ? ox != "visible" || oy != "visible" || number("line_clamp") > 0
            : ox == "hidden" || ox == "clip" || oy == "hidden" || oy == "clip"
    }

    func applyStyle(_ s: NodeStyle) {
        defer { materialContent?.needsDisplay = true }
        defer { video?.update(); layoutContent(); applyCssVisibility(); if columnRecord?.columns.isEmpty == false { layoutColumnRules() } }
        layerPaintCache = nil
        let origin = style["transform_origin"]
        let old = style
        style = s
        if kind == "image", old["image_rendering"] != s["image_rendering"] { presenter?.session?.rasters?.resized(self) }
        if old["display"] != s["display"] { isHidden = hostHidden }
        if old["display"] != s["display"] { presenter?.session?.rasters?.destinationsChanged(under: self) }
        if old["zoom"] != s["zoom"], kind == "iframe" { updateEmbedded() } // the guest's page zoom (LLP 1020.002 D6)
        if old["cursor"] != s["cursor"] { window?.invalidateCursorRects(for: self) }
        if old["appearance"] != s["appearance"] { needsLayout = true } // a form row's bezel (FormRowsMac.swift)
        if old["color_scheme"] != s["color_scheme"] { applyColorScheme() }
        if old["accent_color"] != s["accent_color"] { accentChanged() }
        if old["outline_style"] != s["outline_style"], focusVisible { noteFocusRingMaskChanged() } // LLP 1104 D6
        if s["transform_origin"] != origin { applyTransform() }
        applySpace(changedFrom: old)
        decorationChanged(from: old)
        syncDynamicRange(from: old)
        let uniformBorder = number("border_width")
        hasBoxPaint = s["background_color"] != nil || s["background_image"] != nil || fieldGround != nil
            || number("border_width_top", uniformBorder) > 0
            || number("border_width_right", uniformBorder) > 0
            || number("border_width_bottom", uniformBorder) > 0
            || number("border_width_left", uniformBorder) > 0
        layerContentsRedrawPolicy = kind != "text" && wantsUpdateLayer ? .onSetNeedsDisplay : .duringViewResize
        updateSymbol()
        (clipPath, clipRule) = (ClipPath.path(s["clip_path"], size: bounds.size), ClipPath.rule(s["clip_path"]))
        // Inline text is unmounted run data. Its containing paragraph owns
        // the backing store; create this node's layer only when it mounts.
        if kind != "text" || superview != nil { wantsLayer = true }
        applyBoxMask()
        applyFilter()
        // Scrolling and clipping come from the effective overflow the host
        // wrote in (never from the node's kind): `scroll` on an axis makes a
        // scroll container that scrolls that axis; `hidden` clips.
        // A paragraph paints its own text and has no child views for a
        // scroll view to hold; one there (CSS computes `overflow-x: hidden`'s
        // other axis to `auto`, an ellipsis's usual pair) only took the
        // clicks a button around the label should hear (files diary F15).
        // Its overflow clips instead, as the box it paints in. A text
        // control's editor scrolls itself (`isTextControl`).
        let ownScroller = kind == "text" || isTextControl
        let ox = ownScroller ? "visible" : s["overflow_x"]?.string ?? "visible", oy = ownScroller ? "visible" : s["overflow_y"]?.string ?? "visible"
        if ((ox == "scroll" || ox == "auto") || (oy == "scroll" || oy == "auto")) && scroll == nil {
            let sv = ChainingScrollView(frame: bounds, everyWheelEvent: needsEveryWheelEvent)
            sv.pointerOwner = self
            sv.collectionWillScroll = { [weak self] in
                guard let self else { return }
                // The reader's own scroll ends a smooth correction's animation (`stopAnimation`).
                presenter?.collections.animationEnded(id, dragging: true)
                presenter?.collections.userIntent(id, travel: true)
            }
            sv.drawsBackground = false
            sv.hasVerticalScroller = true
            sv.hasHorizontalScroller = true
            sv.autohidesScrollers = true
            sv.automaticallyAdjustsContentInsets = false
            sv.contentInsets = NSEdgeInsetsZero
            sv.documentView = FlippedView(frame: .zero)
            // A scroll under a canvas repaints it (LLP 1014 D4 c).
            sv.contentView.postsBoundsChangedNotifications = true
            NotificationCenter.default.addObserver(self, selector: #selector(clipScrolled), name: NSView.boundsDidChangeNotification, object: sv.contentView)
            observeLiveScroll(sv, replacing: scroll)
            sv.autoresizingMask = [.width, .height]
            GlassGroups.moving(in: self) {
                let children = structuralChildren
                scroll = sv
                addSubview(sv)
                for child in children { sv.documentView?.addSubview(child) }
            }
            presenter?.scrollers.insert(id)
        }
        if ox != "scroll" && ox != "auto" && oy != "scroll" && oy != "auto", let sv = scroll {
            // Neither axis scrolls any more: the children come back out.
            GlassGroups.moving(in: self) {
                for child in sv.documentView?.subviews ?? [] where child is NodeView { (overlay ?? materialContent ?? self).addSubview(child) }
                sv.removeFromSuperview()
            }
            observeLiveScroll(nil, replacing: sv)
            scroll = nil
            presenter?.covers.report("scroller-\(id)", [:])
            presenter?.scrollers.remove(id)
        }
        scroll?.scrollsX = (ox == "scroll" || ox == "auto")
        scroll?.scrollsY = (oy == "scroll" || oy == "auto")
        // `overflow: hidden` clips the children, to the box's rounded corners
        // as the web and UIKit do (LLP 1054 P2). One radius rides the layer;
        // differing radii clip to the bounds, as UIKit's layer path does.
        // On a layer-backed view this is the layer's `masksToBounds`, unless
        // the node casts a shadow that clipping would clip (`BoxShadow.swift`).
        // A paragraph paints its own text, which a box would not clip.
        syncShadowClip()
        applyClipRadius()
        applyShadow()
        syncGlassGroup()
        if materialView != nil { applyTransform() }
        // `overscroll-behavior` (CSS): `auto` chains, `contain` keeps the
        // gesture and bounces, `none` keeps it and does not.
        let bx = s["overscroll_behavior_x"]?.string ?? "auto"
        let by = s["overscroll_behavior_y"]?.string ?? "auto"
        scroll?.containX = bx != "auto"
        scroll?.containY = by != "auto"
        scroll?.bouncesX = bx == "contain"
        scroll?.bouncesY = by == "contain"
        // Set with the style and not per event: elasticity is what AppKit
        // reads to decide whether a gesture may stretch past the end, and
        // writing it while one is in flight disturbs the machine it enables.
        let ex: NSScrollView.Elasticity = bx == "contain" ? .allowed : bx == "none" ? .none : .automatic
        let ey: NSScrollView.Elasticity = by == "contain" ? .allowed : by == "none" ? .none : .automatic
        if let sv = scroll, sv.horizontalScrollElasticity != ex { sv.horizontalScrollElasticity = ex }
        if let sv = scroll, sv.verticalScrollElasticity != ey { sv.verticalScrollElasticity = ey }
        let scrollbarWidth = s["scrollbar_width"]?.string ?? "auto"
        scroll?.hasHorizontalScroller = (ox == "scroll" || ox == "auto") && scrollbarWidth != "none"
        scroll?.hasVerticalScroller = (oy == "scroll" || oy == "auto") && scrollbarWidth != "none"
        scroll?.horizontalScroller?.controlSize = scrollbarWidth == "thin" ? .small : .regular
        scroll?.verticalScroller?.controlSize = scrollbarWidth == "thin" ? .small : .regular
        styleTextArea()
        styleLentFieldSide()
        if let f = field, pageField == nil, let t = text { // a field in the toolbar is AppKit's to style
            (f.currentEditor() as? NSTextView)?.insertionPointColor = caretColor
            f.font = t.font(size: number("font_size", PageFacts.defaultRootFontSize), weight: Int(number("font_weight", 400)), family: Int(number("font_family")), italic: (style["font_style"]?.string) == "italic", numeric: Int(number("font_variant_numeric")),
            ligatures: Int(number("font_variant_ligatures")), stretch: CGFloat(number("font_stretch", 100)), variations: FontAxis.of(style),
            features: FontFeature.of(style))
            f.textColor = fieldInk
            applyPlaceholder(f)
            styleNativeField()
            updateNumberStepper() // `appearance` may have changed (LLP 1116.007 D4)
        }
        updateMaterial()
        needsDisplay = true
    }

    /// CSS `filter` (LLP 1055.000 D14): the box shows through a filtered
    /// picture (`BoxFilter`), drawn again when what it shows changes.
    package private(set) var boxFilter: (any BoxFilterEffect)?
    var hasBoxFilter: Bool { boxFilter != nil }
    func applyFilter() {
        // A node with no filter makes no BoxFilter to learn so (three layers
        // per styled node otherwise; iOS's 50e9abf6e).
        guard boxFilter != nil || style["filter"] != nil else { return }
        guard let f = boxFilter ?? BoxFilterLink.make?() else { return }
        if f.set(style["filter"]) {
            boxFilter = f
            layer?.mask = f.hide
            presenter?.boxFilters?.add(self) { [weak self] in self?.renderFilter(fresh: $0) }
            renderFilter()
        } else if let f = boxFilter {
            f.remove()
            boxFilter = nil
            presenter?.boxFilters?.remove(self)
            applyBoxMask()
        }
    }

    func renderFilter(fresh: Bool = true) {
        defer { overflowClipGeometryChanged() }
        guard let f = boxFilter, let layer else { return }
        guard superview != nil else { f.remove(); return }
        // The picture renders the layer as it stands: a box that is layer
        // properties (`BoxLayerMac.swift`) gets them now, not at the next
        // display, so a new filtered box is not pictured empty.
        if layerBoxEligible, !Capture.capturing { applyLayerPaint() }
        setPaintPosition(paintZPosition)
        f.render(layer, clip: resolvedClipMask(), scale: pixelScale ?? 2, dark: drawsDark,
                 node: id, fresh: fresh, shown: window == nil || !visibleRect.isEmpty) { [weak self] in
            if let self { overflowClipGeometryChanged(); presenter?.boxFilters?.landed(self) }
        }
    }

    package override func viewDidMoveToSuperview() {
        Self.scrollLayoutEpoch &+= 1
        presenter?.session?.rasters?.destinationsChanged(under: self)
        pressMoves &+= 1
        super.viewDidMoveToSuperview()
        overflowClipGeometryChanged()
        if superview == nil {
            boxFilter?.remove()
            if mountParent != nil { mountParent = nil; NodeView.mountEpoch &+= 1 }
        } else if boxFilter != nil { renderFilter() }
        paintOrderMoved()
        syncDisabledLook() // a list's row is known by where it is mounted (PressLookMac.swift)
        if window != nil { retintSubtree() } // and its tint by what is above it (NodeColorMac.swift)
    }

    /// `overflow: hidden` clips to the rounded corners: one radius rides the
    /// clipping layer, reduced as CSS reduces it to fit the box (Core
    /// Animation draws nothing for a radius past half the shorter side);
    /// differing radii clip to the bounds, as UIKit's layer path does. The
    /// box's own layer paint decides the radius with it (`applyBoxLayer`).
    func applyClipRadius() { applyBoxLayer() }

    /// A backdrop mirrors its box where its parent hands it the backdrop.
    package override func setFrameOrigin(_ newOrigin: NSPoint) {
        let moved = newOrigin != frame.origin
        super.setFrameOrigin(newOrigin)
        if moved { overflowClipGeometryChanged() }
        if moved, !backdropOperations.isEmpty { applyBackdrop() }
    }

    /// Clips and corner radii resolve after layout supplies the new size.
    package override func setFrameSize(_ newSize: NSSize) {
        let changed = newSize != frame.size
        super.setFrameSize(newSize)
        guard changed else { return }
        overflowClipGeometryChanged()
        if let row = superview as? NodeView, row.style["appearance"] != nil { row.needsLayout = true } // its bezel (FormRowsMac.swift)
        if focusVisible { noteFocusRingMaskChanged() } // the ring follows the box
        layerPaintCache = nil
        if hasBoxPaint || clipsToBounds || clipBox != nil || scroll != nil { applyClipRadius() } // a scroller's corner is its scroll view's
        syncEllipticalClip()
        if materialView != nil { sizeMaterial() }
        if !backdropOperations.isEmpty { applyBackdrop() }
        // Border, gradient and image sublayers follow the new size.
        if layerBoxEligible && (hasBoxPaint || kind == "image") { needsDisplay = true }
    }

    package override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        // A plain container's detachment moves no NodeView's superview.
        pressMoves &+= 1
        if window == nil { holdPresenter?.mouseChain.bubbledPress?.cancel(in: self) }
        if window != nil {
            presenter?.session?.rasters?.affected(under: self)
            presenter?.session?.rasters?.destinationsChanged(under: self)
            retint()
            if layerBoxEligible && hasBoxPaint { layerPaintCache = nil; needsDisplay = true }
        }
        glassFollower?.follow() // its display link runs only in a window (`GlassGeometryMac.swift`)
        presenter?.transformGeometry.changed()
        presenter?.videoVisibility?.changed()
        // A node moved into or out of a scroller's clip view registers as it now stands (LLP 1094.000 D15)
        if !handlers.isDisjoint(with: FileDrag.events) { syncDropTypes() }
    }

    package override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        if textRaster != nil || isParagraph { invalidateText(); needsDisplay = true } // raster and line boxes: the display's pixels
        // A border's device pixels follow the scale (`BoxLayerMac.swift`).
        if layerBoxEligible && hasBoxPaint { layerPaintCache = nil; needsDisplay = true }
    }

    package override func layout() {
        if let s = presenter?.session, s.firstLayoutMs == nil { s.firstLayoutMs = ExactEnv.wall() }
        super.layout()
        // AppKit rewrites a layer-backed view's layer geometry, transform
        // included, as it lays it out: the authored one goes back on.
        applyTransform()
        if style["perspective"] != nil { applyPerspective() }
        if kind == "image", flightLook == nil { presenter?.session?.rasters?.resized(self) }
        presenter?.collections.changed(id)
        presenter?.transformGeometry.changed()
        presenter?.videoVisibility?.changed()
        layoutField()
        video?.layout()
        if kind == "native" { presenter?.session?.natives.laidOut(self) }
        layoutTextArea()
        layoutSymbol()
        layoutRowBezel()
        layoutContent()
    }

    /// The reduced radii; the layer fast path additionally requires circles.
    package func cornerSizes(in rect: NSRect, inset: CGFloat = 0) -> [CGSize] {
        BorderPaint.reduced(BorderPaint.radii(style, in: rect, inset: inset), in: rect)
    }
    package func cornerRadii(in rect: NSRect, inset: CGFloat = 0) -> [CGFloat] {
        cornerSizes(in: rect, inset: inset).map { $0.width }
    }
    func roundedPath(in rect: NSRect, inset: CGFloat = 0) -> NSBezierPath {
        NSBezierPath(cgPath: BorderPaint.roundedRect(rect, cornerSizes(in: rect, inset: inset), shape: CornerShape(style["corner_shape"])))
    }

    package override func draw(_ rect: NSRect) {
        syncDrawnRange()
        // The display path a drawn box takes instead of `updateLayer()`:
        // AppKit has rewritten the layer's transform here too.
        applyTransform()
        // Selection, capture, and decorated text return to direct painting.
        if textRasterUsesStrips {
            textRasterOverflowLayer?.dropTextCast(); textRasterOverflowLayer?.removeFromSuperlayer()
            textRasterOverflowLayer = nil
        } else if textRasterOverflowLayer != nil {
            dropTextRaster()
            // Offscreen drawing can retire live pixels without invalidating
            // their backing layer, including outside an agent capture.
            presenter?.requestTextPublication()
        }
        repaintThrough()
        if Capture.capturing, kind == "canvas", let rep = canvases?.readback(view: self) {
            // A canvas nested under a canvas painted through its surface: its
            // picture into the ancestor's capture (LLP 1014); its own Metal
            // layer is not seen there.
            let picture = NSImage(size: bounds.size)
            picture.addRepresentation(rep)
            picture.draw(in: bounds, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        }
        // The first pixel is on its way: the GPU module may load now (LLP
        // 1009 D4), on the next turn. A batch's own attempt runs before the
        // display pass and finds no first draw yet; an app with no later
        // batch — no image, no timer, no motion — would never load it
        // (found by the readback fixture, LLP 1014).
        if presenter?.views[id] === self { firstDraw?.drawn() }
        if !cssVisibilityHidden, shadowStand == nil, let ctx = NSGraphicsContext.current?.cgContext { drawCapturedShadow(ctx) }
        // What the layer shows (`BoxLayerMac.swift`) is not painted again,
        // nor into a capture where the capture shows the layer's paint as
        // the window does (`captureShowsLayerPaint`).
        let layerPaint = layerBoxEligible && (!Capture.capturing || captureShowsLayerPaint)
        if layerPaint, !Capture.capturing { applyLayerPaint() }
        let paintsBox = hasBoxPaint && (!layerPaint || boxNeedsDraw) && !cssVisibilityHidden
        let rounded = cornerRadii(in: bounds).contains { $0 > 0 }
        // The box's outline only where something is painted through it.
        lazy var path = roundedPath(in: bounds)
        // A layout transition's size shows the surface on its own layer.
        if paintsBox, materialContent == nil { drawBackground(path, rounded: rounded) }
        if !cssVisibilityHidden, let ctx = NSGraphicsContext.current?.cgContext { drawCapturedInsetShadow(ctx) }
        if paintsBox, materialContent == nil { drawBoxBorder() }
        if !cssVisibilityHidden, kind == "image", !hasSymbolLeaf, flightLook == nil || imageLayer == nil, !(layerBoxEligible && !Capture.capturing && imageLayer != nil), let bitmap = raster?.image {
            // CSS object-fit over the content box (the frame inside border
            // and padding), clipped to the content edge's curve: `fill`
            // stretches, `contain`/`cover` keep the ratio, `none` is the
            // natural size, `scale-down` the smaller of none and contain;
            // an unknown value is the initial `fill`.
            let fit = style["object_fit"]?.string ?? "fill"
            let content = flightLook?.contentClip ?? drawnContentBox()
            guard let ctx = NSGraphicsContext.current?.cgContext else { return }
            let rect = flightLook?.image ?? RasterGeometry.rect(natural: bitmap.naturalSize, content: content, fit: fit, position: style["object_position"]?.array)
            ctx.saveGState()
            path.addClip()
            clipToContentEdge(ctx, content)
            ctx.translateBy(x: rect.minX, y: rect.maxY)
            ctx.scaleBy(x: 1, y: -1)
            RasterGeometry.draw(ctx, ImageLink.animated?.frame(for: self) ?? bitmap.image, in: CGRect(origin: .zero, size: rect.size), tint: channels("tint_color").map { TextEngine.color($0).cgColor }, rendering: style["image_rendering"]?.string)
            ctx.restoreGState()
        }
        let textDirty = Capture.capturing || canvasAbove != nil || textIsSmall ? rect : rect.intersection(presenter?.textVisibleRect(self) ?? visibleRect)
        if isParagraph, !textDirty.isEmpty, presenter?.session?.regions.owns(self) != true {
            // The same paragraph the kernel measured at this width, painted.
            let spec = paragraphSpec()
            if let readerParagraph, let ctx = NSGraphicsContext.current?.cgContext {
                if !readerParagraph.present(in: self) {
                    readerParagraph.draw(self, in: ctx, dirty: textDirty)
                }
            } else if let ctx = NSGraphicsContext.current?.cgContext, let paragraph = paragraphLayout() {
                drawParagraphFragments(ctx, paragraph: paragraph, spec: spec, dirty: textDirty)
            }
        }
        if !cssVisibilityHidden, Capture.capturing, let picture = Capture.web[ObjectIdentifier(self)] {
            // Remote WebKit layers supply their own picture for this capture
            // turn, at the node's normal hierarchy position (@ref LLP 1020 D4).
            picture.draw(in: bounds, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
        }
    }

    /// The click that activates a window presses a control and nothing else,
    /// as in AppKit (LLP 1115.000 D7.9; `clicksThrough`, FocusMac.swift),
    /// unless it would arm a drag, which it then may do alone (LLP 1094.000
    /// D5). AppKit asks `shouldDelayWindowOrdering(for:)` first, while the
    /// app is still inactive, and this once it has made the window key: the
    /// down decided on there is the drag's. The agent's window is never key,
    /// so its every click counts.
    package override func acceptsFirstMouse(for event: NSEvent?) -> Bool {
        if Self.countsFirstMouse(event) || clicksThrough { return true }
        guard let event, let chain = presenter?.mouseChain else { return false }
        if chain.isFirstMouseDrag(event, at: self) { return true }
        return chain.decideFirstMouseDrag(event, at: self, firstMouseDrags(event))
    }
    /// A first click that may arm a drag leaves the window where it is until
    /// its up, or for good once the drag begins (LLP 1094.000 D5).
    package override func shouldDelayWindowOrdering(for event: NSEvent) -> Bool {
        guard let chain = presenter?.mouseChain else { return false }
        return chain.decideFirstMouseDrag(event, at: self, firstMouseDrags(event))
    }
    /// Whether `event` is a first click a drag takes alone (LLP 1094.000 D5,
    /// "From an inactive window"): a left press in a window that is not key,
    /// or of an app that is not active, which would not reach the node
    /// already (a control or a list row clicks through), on a node a press
    /// would arm a drag from. A Control-click is a contextual click.
    func firstMouseDrags(_ event: NSEvent?) -> Bool {
        guard let window, !(NSApp.isActive && window.isKeyWindow) else { return false }
        return firstMouseDragsHere(event)
    }
    /// The rest of `firstMouseDrags`, which the down AppKit gives the view
    /// after it has made the window key reads again: the view's own answer
    /// and the drag's eligibility, as they are now.
    func firstMouseDragsHere(_ event: NSEvent?) -> Bool {
        guard let event, event.type == .leftMouseDown, !event.modifierFlags.contains(.control), let presenter,
              !Self.countsFirstMouse(event), !clicksThrough else { return false }
        return DragOutLink.installed?.arms(self, in: presenter) ?? false
    }

    // Press: down and up inside the bounds. A click on a button or a
    // pressable leaves the first responder where it is, as a click on an
    // `NSButton` does, and so does one nothing consumes, which reaches the
    // viewport (LLP 1115.000 D7.1; `takesClickFocus`, FocusMac.swift).
    // An assistive app's press runs once AppKit's request has returned, as an
    // inline run's does (`InlineAccessibility.accessibilityPerformPress`).
    package override func accessibilityPerformPress() -> Bool {
        if isSurfaceControl { return control("down") && control("up") }
        guard !disabled, !inert, pressable else { return false }
        DispatchQueue.main.async { [weak self] in if let self { self.presenter?.press(self.id) } }
        return true
    }
    package override func rightMouseDown(with event: NSEvent) {
        // DOM's order on a Mac: the secondary button's `pointerdown`, then
        // the `contextmenu` at its point, on the button's down (studio diary R22).
        // A canvas that wants input takes the pointer as well; the node's
        // own `contextmenu` still runs (review b5-b 2), and then no system
        // menu opens.
        pointerPressed(event)
        let endKeeping = keepingFocus(for: event)
        defer { endKeeping() }
        let canvas = canvasInput?.pointer(event, phase: "down") == true
        if inlineContextMenu(event) || dispatchContextMenu(at: convert(event.locationInWindow, from: nil), sample: pointerSample(event), click: event) { return }
        if !canvas, !bubbleContextMenu(event) { super.rightMouseDown(with: event) }
    }
    package override func scrollWheel(with event: NSEvent) {
        // A canvas that wants input scrolls itself; the nodes' `wheel` is
        // still heard (review b5-b 2).
        if canvasInput?.wheel(event) == true { _ = wheel(event); return }
        if presenter?.mouseDrags.transform.scroll(self, event: event) != true, !wheel(event) { super.scrollWheel(with: event) }
    }
    package override func magnify(with event: NSEvent) {
        // A canvas that wants input hears a pinch as a ctrl wheel, as the web does.
        if canvasInput?.wheel(event) == true { _ = wheel(event); return }
        if presenter?.mouseDrags.transform.magnify(self, event: event) != true, !wheel(event) { super.magnify(with: event) }
    }
}
#endif
