// The UIKit presenter (LLP 1008 §9): a viewport scroll view over a content-sized
// document, with eligible list-row wrappers omitted, host batches, keyboard insets and
// field reveal, owned by one session (LLP 1031 D1).
#if os(iOS) || os(tvOS)
import ExactCore
import UIKit
import CoreText
import os
package final class Presenter {
    var documentLanguage = ""
    package var documentDirection = "ltr"
    /// The direction Exact's controllers take (`turnChrome`): nil until the document is told its language.
    var chromeDirection: UITraitEnvironmentLayoutDirection?
    // A disabled signposter still allocates interval state; callers check its log first.
    static let signpostLog = OSLog(subsystem: "com.exact.host", category: .dynamicTracing)
    static let signposts = OSSignposter(logHandle: signpostLog)
    // Keep opaque signpost-ID metadata out of the callback while tracing is off.
    @inline(never) static func beginScrollSignpost() -> OSSignpostIntervalState {
        signposts.beginInterval("scrolled")
    }
    @inline(never) static func endScrollSignpost(_ state: OSSignpostIntervalState) {
        signposts.endInterval("scrolled", state)
    }
    var intersectHandlerCount = 0
    var clipboardHandlerCount = 0
    #if DEBUG
    var clipboardAncestryWalks = 0
    #endif
    var autofocusProcessed: Set<ObjectIdentifier> = []
    weak var autofocusedThisTurn: NodeView? // taken out of the window this turn, it has not had its autofocus (NodeViewIOS)
    package var pressHandoff: PressHandoff? // the press whose work may hand its control's focus on (PressHandoffIOS)
    /// While a batch a person's input caused is presented, when it was marked
    /// (`Batch.input`): a glass that joins a group then materializes.
    var inputStarted: CFTimeInterval?
    /// A booted session's autofocus waits for its first activation.
    var launchAutofocusReleased = false
    var projectionSyncOwed = false
    /// Nodes whose frame or content box applied since the batch or projection
    /// sync last looked, those applied after a batch among them: their lists
    /// redraw separators by them
    var geometryApplied: [UInt32] = []
    /// The views `children` ops put under a parent they were not under (`placeChildren`).
    var placedAnew: [UInt32] = []
    /// Where each open context preview's source was (`ContextPositionIOS.swift`).
    var contextAnchors: [UInt32: ContextAnchor] = [:]
    /// Views whose drawn origin a batch moved (`PixelGridIOS.swift`).
    var gridMoved: [NodeView] = []
    /// The views Core Animation's next commit may show (`unshown`).
    var awaitingFrame: [WeakNodeView] = []
    /// Coalesce native appearance and geometry changes outside a batch into the
    /// next main-thread turn. Synchronize grouped lists, row separators, segments
    /// and controls without waiting for another kernel batch (LLP 1079).
    package func requestProjectionSync() {
        guard !projectionSyncOwed else { return }
        projectionSyncOwed = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            projectionSyncOwed = false
            // Re-entry: a batch being applied runs these syncs as it ends, after what this would read
            guard !applying else { return }
            // Rows stay carried: a trait refresh never pulls a row (and a
            // first responder or a touch in it) out of its cell. Lists mount
            // first, so a segment or control in a carried row is judged where it shows.
            groupedLists?.sync(changed: [])
            rowCells.sync(changed: touchedAndAbove(geometryApplied))
            geometryApplied = []
            segments.sync()
            // Traits change the projection, not the kernel's button contents.
            controls.sync(contents: false)
        }
    }
    /// The `aria-modal` view VoiceOver was last moved into, and the views
    /// made modal, which a cleared prop drops from the index (`syncModal`).
    var announcedModal: (id: UInt32, incarnation: UInt64)?
    static var postScreenChanged: (Any?) -> Void = { UIAccessibility.post(notification: .screenChanged, argument: $0) }
    static var postAnnouncement: (NSAttributedString) -> Void = { UIAccessibility.post(notification: .announcement, argument: $0) }
    let modalViews = NSHashTable<NodeView>.weakObjects()
    weak package var session: ExactSession?
    /// The document: the roots live here, content-sized like a page.
    package let root = PlainView(frame: .zero)
    /// The viewport over it: the window's content, scrolling like a browser's.
    package let viewport: ScrollView = Viewport(frame: .zero)
    /// The document's mount while a native container owns the screen (`hostDocument`).
    package let documentMount = DocumentMount()
    package let fixedOverlay = FixedOverlay()
    package var views: [UInt32: NodeView] = [:]
    lazy var focusEvents = FocusEvents(self)
    /// Views leaving with their exit, by id (LLP 1063, `PresenceIOS.swift`).
    package var leaving: [UInt32: Leaving] = [:]
    /// The shared elements in flight (LLP 1013.000, `FlightLink`).
    package lazy var flightHost: any FlightHosting = FlightLink.make?(self) ?? NoFlights()
    internal(set) package var chrome = ChromeIndex()
    package var listRowDependencies: ListRowDependencies?
    #if DEBUG
    var listRowDependencyBuilds = 0
    #endif
    /// A physical scroll backend changed since the last batch's page pass.
    package var pageGeometryOwed = false
    /// An edge pass kept a route's side reach and mirrors as they were while their inputs came from two layouts
    /// (`reachPageEdges`); `releaseHeldSides` runs the pass again once they agree.
    var sidesHeld = false
    /// Each route scroller's bands as last read from one layout, which a pass keeps while they are not (`reachPageEdges`)
    var routeBandsRead: [UInt32: Bands] = [:]
    func propsChanged(_ view: NodeView) {
        chrome.note(view.id, props: view.props)
        ScrollMembership.epoch &+= 1
        AriaCarriers.note(view, of: self)
        reorders.updateGesture(view)
        view.updateRefresh()
        #if os(iOS)
        view.updateDiscreteSwipe()
        #endif
        view.relook()
    }
    package func carrying(_ key: String) -> [NodeView] { chrome.ids(key).sorted().compactMap { views[$0] } }
    package func takeChangedNames() -> Set<String> { chrome.takeChangedNames() }
    var scrollers: Set<UInt32> = []
    /// Each scroller's offset, held while the scene is in the background (`holdScrollPlaces`)
    var snapshotPlaces: [UInt32: SnapshotPlace] = [:]
    var pendingScrolls: Set<UInt32> = []; package var scrollAskCount: UInt64 = 0 // every ask of a scroller to move (`NodeView.lastScrollAsk`)
    var snapOwed: Set<UInt32> = [] // scrollers that may owe a re-snap (`settleOwedSnaps`)
    /// The batch's suppression triggers for scroll anchoring (`ScrollAnchoring.swift`).
    var anchorChanges = ScrollAnchoring.Changes()
    var materialNodes: Set<UInt32> = []
    let glassGroups = GlassGroups()
    var contextNodes: Set<UInt32> = []
    var inlineOwners: [UInt32: (owner: UInt32, index: Int)] = [:]
    /// Transform and height drag handles, which the Drag module keeps.
    lazy package var drags: DragHandles = DragLink.installed?.handles(self) ?? NoDragHandles()
    /// Reordering a list's rows: the lists family's (`ReorderLink`).
    lazy package var reorders: any ReorderHosting = ReorderLink.make?(self) ?? NoReorders()
    lazy package var transformGeometry = TransformGeometryHost(self)
    package lazy var nativeGeometry = NativeGeometry(self)
    /// Nodes showing a `background-attachment: fixed` gradient (LLP 1066
    /// D7): re-aimed at the viewport when anything scrolls or a batch lands.
    let fixedGradients = NSHashTable<NodeView>.weakObjects()
    let gradientScrolls = ScrollMembership()
    func reaimFixedGradients() {
        guard fixedGradients.count > 0 else { return }
        for node in fixedGradients.allObjects where node.window != nil { node.reaimFixedGradient() }
    }
    package var videoVisibility: VideoVisibilityHost?
    lazy package var collections: any ListHosting = ListLink.make?(self) ?? NoLists()
    package lazy var stickies: any StickyHosting = StickyLink.make?(self) ?? NoStickies()
    let tableGrid = TableGrid()
    lazy var pool = NodePool(self)
    /// Heavy leaves held mid-fling (LLP 1068 §5.1). The heavy leaves' hold, when a product that makes heavy leaves is linked.
    package lazy var leaves: HeavyLeafHolding? = LeavesLink.make?(self)
    /// The list whose row is creating node `id` now, for the hold.
    package func listCreating(_ id: UInt32) -> NodeView? { pool.list(creating: id) }
    package lazy var flats = FlatLeaves(self)
    /// Whether `id` is drawn, as a view or as a flat leaf.
    package func draws(_ id: UInt32) -> Bool { views[id] != nil || flats.isFlat(id) }
    /// Whether a container tells the kernel that `id` is uncovered.
    package func uncovers(_ id: UInt32) -> Bool { draws(id) && !menus.ownsCover(id) }
    /// The native swipe rows (LLP 1008 §9), a grouped list's included.
    package lazy var swipeActions: any SwipeActionsHosting = SwipeActionsLink.make?(self) ?? NoSwipeActions()
    package lazy var rowCells: any RowCellsHosting = SwipeActionsLink.makeRowCells?(self) ?? NoRowCells()
    lazy var accent = AppAccent(self)
    /// The native menu arm (LLP 1021 D3).
    package lazy var menus = MenuHost(presenter: self)
    /// The menus' interactions again, outside a batch: a view that came to hold authored content out of its parent
    /// (the tab bar's accessory) takes the menu an ancestor of it gives (`ContextMenuHost.syncMounts`).
    package func mountsChanged() {
        guard !resetting else { return }
        menus.sync()
    }
    #if os(iOS)
    /// The drag sources (LLP 1094.000 D4), when the module is linked.
    package lazy var dragOut: DragOutSources? = DragOutLink.installed?.sources(self)
    /// The drop target (LLP 1094.001 D4), when the module is linked.
    package lazy var dragIn: DragInTarget? = DragInLink.installed?.target(self)
    #endif
    /// A `dialog` that is not a confirmation, as UIKit's sheet (`DialogLink`).
    lazy package var dialogs: any DialogHosting = DialogLink.make?(self) ?? NoDialogs(self)
    /// The `input`s the batch being applied makes in a closed box (`MenuHost.waitingFields`).
    var fieldsWaiting = Set<UInt32>()
    lazy var keyboardToolbars = KeyboardToolbars(self)
    package lazy var segments: any SegmentHosting = ControlLink.makeSegments?(self) ?? NoSegments()
    /// Present only when the composition links them (LLP 1047.001 D4).
    package lazy var groupedLists: GroupedLists? = GroupedListsLink.make?(self)
    package lazy var controls = ControlHost(self)
    package lazy var fieldSelections = FieldSelections(self)
    /// Nodes marked `hatch="word"` (LLP 1075.003.000).
    package internal(set) lazy var elements: any ElementHatching = NativeModuleLink.makeElements?(self) ?? NoElementHatches()
    let deferredPresses = DeferredPresses()
    lazy package var navigation: any NavigationHosting = NavigationLink.make?(self) ?? NoNavigation(self)
    /// Each navigation root's tabs, as the last batch to say them gave them (`takeRootTabs`).
    package var rootTabs: [UInt32: RootTabs] = [:]
    #if os(tvOS)
    lazy var menuKey = MenuKey(presenter: self)
    lazy var focusGuides = FocusGuides(presenter: self)
    lazy var playPauseKey = PlayPauseKey(presenter: self)
    /// The `testId` of the node that last held the remote's focus.
    var focusKey: String?
    #endif
    lazy package var modals: any ModalHosting = NavigationLink.makeModals?(self) ?? NoModals()
    package lazy var owners = OwnerBlocks(self)
    #if os(iOS)
    var arrangementHost: AnyObject?
    @available(iOS 27.1, *)
    package var arrangements: ArrangementHost {
        if let host = arrangementHost as? ArrangementHost { return host }
        let host = ArrangementHost(self); arrangementHost = host
        return host
    }
    #endif
    /// What a capability module sees of the viewport and the keyboard's
    /// container (LLP 1047.001 D4): UIKit's types, not the core's.
    package var viewportScroll: UIScrollView { viewport }
    package var keyboardContainer: UIView? { modals.coordinateView ?? session?.view }
    /// SVG scenes (LLP 1055 D4), when the app links SVG.
    let svg = SvgLink.make?()
    /// Boxes' CSS animations (LLP 1055 D7).
    let boxAnimations: any BoxAnimating = AnimationLink.make?() ?? NoBoxAnimations()
    /// Boxes under CSS `filter`, drawn again after each batch (LLP 1055.000 D14).
    let boxFilters = BoxFilterLink.makeSet?()
    package let canvas2d: Canvas2DCanvases = SurfacesLink.installed?.canvas2D() ?? NoCanvas2D()
    /// The input being edited, if any (UIKit exposes no first responder):
    /// what a canvas painted through its surface captures every frame for
    /// (LLP 1014 D4 d), and what the keyboard reveals.
    weak package var editing: NodeView?
    #if os(iOS)
    /// The focus carried across a batch's move or UIKit's move of a tab (CarriedFocusIOS.swift).
    var carriedFocus: CarriedFocus?
    #endif
    /// The first root's `viewportFit` prop (`"cover"` or nothing), as of the
    /// last batch; `onViewportFit` fires when it changes.
    private(set) package var viewportFit: String?
    var onViewportFit: (() -> Void)?
    /// The first root's `interactiveWidget` prop, as written (`keyboardPolicy` is what applies).
    private(set) var interactiveWidget: String?
    #if os(tvOS)
    /// The first root's `overscan` prop, as of the last batch (OverscanTV.swift).
    var overscanWord: String?
    /// The screen the session asked for `overscanWord`'s compensation, while it asks (OverscanTV.swift).
    weak var overscanScreen: UIScreen?
    #endif
    /// Keyboard avoidance defaults to resizing the editing route's layout block,
    /// or the viewport of an ordinary page. Visual resizing instead insets its
    /// scrollport; overlays-content leaves layout to keyboard toolbars.
    package var keyboardPolicy: String { interactiveWidget ?? "resizes-content" }
    /// The keyboard guide's top in window coordinates for this session's current layout.
    package var keyboardTop: CGFloat?
    /// Latest shown keyboard end frame in screen coordinates, used as a fallback until `keyboardLayoutGuide` populates (#2308).
    package var keyboardEndFrame: CGRect?
    /// A reveal of the focused editor an interactive keyboard drag held (`payOwedReveal`).
    var revealOwed = false
    /// The first root, as of the last batch, whose overflow the session's page scrolls.
    weak var documentRoot: NodeView? {
        didSet { if oldValue !== documentRoot { KeyboardDrag.bind(viewport, to: documentRoot) } } // A destroyed root has already read nil
    }
    private var aspectFitWord: String? // the first root's `-exact-safe-area-aspect-fit` as last read (LLP 1123 D16)
    /// The safe-area insets the kernel was given (LLP 1008 §9): the
    /// screen's under `viewport-fit=cover`, zero when the viewport is the
    /// safe area itself. Reported to the agent as `env`.
    var insets = UIEdgeInsets.zero
    /// The layout regions the kernel was given (LLP 1123 D10), `nil` for none.
    var regions: [CGFloat]?
    /// The posture and the viewport segments last told (LLP 1078 D5), for `layout.env`.
    var fold = ViewportFold.flat
    /// Whether the device has a fold — UIKit 27.1 reported a division region
    /// or a hinge — in which case `prefer posture`/`segments` is refused:
    /// the device decides (LLP 1078 D7).
    var hasFold = false
    /// Whether `UIHingeInteraction` has reported: before that, a 27.1 device's fold is
    /// unknown (LLP 1078 D7). On a device with no hinge UIKit never reports.
    var hingeReported = false
    /// The keyboard's overlap with the viewport before avoidance, derived by `ExactView.fit`.
    package var keyboardInset: CGFloat = 0
    /// The keyboard's own contribution to the viewport's shared insets.
    let keyboardViewportInset = KeyboardInset()
    /// What scrollers took below their content to show a field above pinned content, while the keyboard is up (`PinnedRoom`).
    package let pinnedRoom = PinnedRoom()
    /// A native prompt outside the session's mounts, associated by its creator.
    package weak var keyboardPrompt: UITextField?

    init() {
        viewport.addSubview(root)
        viewport.delegate = scrollPump
        collections.motion = { [unowned self] id in
            if collections.animating.contains(id) { return nil }
            let velocity = scrollPump.velocity(id)
            return velocity == 0 ? nil : velocity
        }
        collections.requestFill = { [unowned self] in scrollPump.requestFill() }
        collections.glimpse = { [unowned self] id in scrollPump.glimpse(id) }
        collections.glimpsed = { [unowned self] id, seconds, rows in scrollPump.glimpsed(id, seconds: seconds, rows: rows) }
        // Rows a rescue built show this frame: their text paints now, not
        // after the commit, or they show without it (LLP 1050.000 D1).
        collections.rescued = { [unowned self] in paintVisibleText() }
        textRasters.slotFreed = { [unowned self] in scrollPump.textSlotFreed() }
        viewport.contentInsetAdjustmentBehavior = .never
        viewport.backgroundColor = .platformBackground(in: root)
    }

    func observeKeyboard() {
        #if !os(tvOS)
        let c = NotificationCenter.default
        c.addObserver(self, selector: #selector(keyboardChanged(_:)), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
        c.addObserver(self, selector: #selector(keyboardSettled(_:)), name: UIResponder.keyboardDidChangeFrameNotification, object: nil)
        c.addObserver(self, selector: #selector(keyboardHidden(_:)), name: UIResponder.keyboardWillHideNotification, object: nil)
        #endif
    }

    #if !os(tvOS)
    /// Use notifications for animation timing; read geometry from the guide at layout.
    @objc func keyboardChanged(_ n: Notification) {
        if let screen = n.object as? UIScreen, let current = viewport.window?.screen, screen !== current { return }
        updateKeyboardEndFrame(from: n)
        HostLog.note(session, {
            let end = (n.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect) ?? .zero
            let shown = end.height > 0 && end.minY < (viewport.window?.screen.bounds.height ?? .infinity)
            return shown ? "keyboard: shown, \(Int(end.width))×\(Int(end.height)) at y \(Int(end.minY))" : "keyboard: hidden"
        }())
        refitKeyboard(duration: n.userInfo?[UIResponder.keyboardAnimationDurationUserInfoKey] as? Double ?? 0,
                      curve: n.userInfo?[UIResponder.keyboardAnimationCurveUserInfoKey] as? UInt ?? 7)
    }
    #endif


    /// Reconcile through UIKit layout in the keyboard's animation, after batches finish.
    /// Deferred work captures timing only and reads current ownership and geometry.
    func refitKeyboard(duration: Double = 0, curve: UInt = 7) {
        guard let view = session?.view, view.window != nil else { return }
        if Owner.shared.isServingMain {
            DispatchQueue.main.async { [weak self] in self?.refitKeyboard(duration: duration, curve: curve) }
            return
        }
        if applying {
            afterBatch { [weak self] in self?.refitKeyboard(duration: duration, curve: curve) }
            return
        }
        #if !os(tvOS)
        view.installKeyboardProbe()
        #endif
        let change = { view.fitKeyboardGuide() }
        // Inherit an active animation; apply interactive transition geometry without a separate one
        if ExactEnv.agentFreezes || duration <= 0 || UIView.inheritedAnimationDuration > 0 || navigation.hasInteractiveTransition { change(); return }
        UIView.animate(withDuration: duration, delay: 0, options: [UIView.AnimationOptions(rawValue: curve << 16), .beginFromCurrentState, .allowUserInteraction], animations: change)
    }

    func setKeyboardInset(_ overlap: CGFloat) {
        keyboardInset = overlap
        let amount = keyboardPolicy == "resizes-visual" && !documentFixed ? overlap : 0
        applyViewportKeyboardInset(amount)
    }

    /// The viewport's size in points: what the kernel lays out under, the
    /// page's area (`pageMargins`, PageEdgesIOS.swift).
    var viewportSize: CGSize { viewport.pageSize }
    /// The first root's frame size, zero before the first batch.
    var rootSize: CGSize { root.subviews.first?.frame.size ?? .zero }

    /// An asset's bytes changed (LLP 1030 D10): every image showing it loads
    /// it again — the old picture stays until the new one is decoded, as a
    /// browser keeps the old `src`.
    func assetChanged(_ name: String) {
        session?.rasters?.invalidate(name)
        for v in views.values where v.kind == "image" && v.imageSource == name { v.loadImage(name) }
    }

    /// Run `body` with `resetting` set (see `PresenterResetIOS.swift`).
    func whileResetting(_ body: () -> Void) {
        resetting = true
        defer { resetting = false }
        body()
    }

    /// Size the document to its roots and what overflows one that does not clip (`content`), never smaller
    /// than the page's area, at the area's origin inside the viewport's page margins.
    func fitDocument() {
        let m = pageMargins; var size = viewportSize
        for r in root.subviews {
            let v = r as? NodeView, extent = v.flatMap { $0.scrollView == nil && !$0.overflowClips && !$0.isHidden ? $0.content : nil }
            let reach = extent.flatMap { _ in v?.documentOverflow(in: root) } ?? .zero
            size = CGSize(width: max(size.width, r.frame.maxX, reach.maxX), height: max(size.height, r.frame.maxY, reach.maxY))
        }
        let frame = CGRect(origin: CGPoint(x: m.left, y: m.top), size: size)
        if root.frame != frame { root.frame = frame }
        let content = CGSize(width: size.width + m.left + m.right, height: size.height + m.top + m.bottom)
        if viewport.contentSize != content { viewport.contentSize = content }
    }
    package var onPress, onClose, onCancel: ((UInt32) -> Void)?
    var onChange: ((UInt32, String) -> Void)?
    /// Host intrinsic sizes, several at once under one layout.
    package internal(set) var onIntrinsic: (([(UInt32, CGSize?)]) -> Void)?
    /// A capability an action called (LLP 1005 §3), after its commit.
    var onCommand: ((String, [Any], UInt32?) -> Void)?
    /// A `key` handler called `preventDefault()` (`keyDown(at:_:)`, KeyEvents.swift).
    var defaultPrevented = false
    /// The touches whose `pointerdown` an action prevented, a finger each:
    /// the view each went down on takes no focus from it (LLP 1005 §3;
    /// `keepsFocus(from:)`).
    let preventedTouches = NSHashTable<UITouch>.weakObjects()
    /// Monotonic DOM `pointerId` for touch and pen contacts across all recognizers (mouse is 1; #3002).
    private var nextTouchId = 1
    func issueTouchId() -> Int { nextTouchId += 1; return nextTouchId }
    /// An action's `focus()` (or the agent's) is being delivered: a prevented
    /// touch's view takes it all the same, as on the web and the Mac.
    var authoredFocus = false
    /// A `key` handler called `stopPropagation()` (`keyDown(at:_:)`, KeyEvents.swift).
    var propagationStopped = false

    /// One focus intent, bound to the editor even without an authored id.
    /// Replacing a node with the same HTML id cannot inherit it.
    private var pendingFocus: (node: NodeView, name: String?, selectText: Bool, reason: String)?
    private var deliveringFocus = false; package lazy var elementScrolls = ElementScrolls(self) // held `scrollIntoView` requests (IntoView.swift)
    var personScrolls = 0, fragmentArm: (activation: Int, scrolls: Int)?, fragmentSeen = 0
    var fragmentHeld: FragmentHold?
    var pendingFocusObservation: [String: String]? {
        guard let pending = pendingFocus else { return nil }
        return ["target": pending.name ?? "#\(pending.node.id)", "reason": pending.reason]
    }

    package func cancelPendingFocus() { pendingFocus = nil }
    package var pendingFocusNode: NodeView? { pendingFocus?.node }

    package func flushPendingFocus() {
        guard let pending = pendingFocus, !applying, !modals.defersFocus else { return }
        let arriving = navigation.isArriving(pending.node)
        guard !navigation.defersFocus || arriving else { return }
        guard views[pending.node.id] === pending.node,
              pending.node.props["id"] == pending.name,
              arriving || !navigation.isInactiveRoute(containing: pending.node) else {
            pendingFocus = nil
            session?.log("pending focus cancelled: its target or route was replaced")
            return
        }
        guard (pending.node.headerField ?? pending.node).window != nil, Self.sized(pending.node) else { return }
        pendingFocus = nil
        deliveringFocus = true
        focus(pending.node, selectText: pending.selectText)
        deliveringFocus = false
    }

    /// Sequential focus for a hardware keyboard, the order macOS's key-view
    /// loop has (`PresenterMac.syncKeyViewLoop`): inputs, pressables and nodes
    /// with focus, blur or key handlers, never plain text; tree order, with a
    /// positive `tabIndex` first; nothing hidden, inert, disabled or unmounted.
    /// UIKit hosts routes in its own controllers, so the order is the window's
    /// view order, kept to the topmost presentation as UIKit's focus system
    /// keeps it in a modal sheet. From no focused node, Tab takes the first,
    /// and the node it reaches is scrolled into view, as a browser's is.
    /// `fields`: the next text field only, never wrapping (the keyboard's
    /// Next); false when there is none.
    @discardableResult func moveFocus(backward: Bool, fields: Bool = false) -> Bool {
        navigation.finishBootOwner()
        guard let window = root.window else { return false }
        var top = window.rootViewController
        while let next = top?.presentedViewController, !next.isBeingDismissed { top = next }
        let scope: UIView? = top === window.rootViewController ? window : top?.presentationController?.containerView ?? top?.view
        guard let scope else { return false }
        var listed: [NodeView] = [], start: Int? // where a focused member of a painted group that is no stop stands among them
        func walk(_ view: UIView) {
            let node = view as? NodeView
            if view.isHidden {
                if !fields, let grip = node, grip.tabOrder >= 0,
                   grip.projectedReorderResponder()?.canBecomeFirstResponder == true { listed.append(grip) }
                return
            }
            if node?.props["inert"] == "true" { return }
            if let node, views[node.id] === node, Self.tabbable(node),
               !fields || node.field != nil || node.textArea != nil { listed.append(node) } else if view.isFirstResponder, node?.paintedGroup != nil { start = listed.count }
            (navigation.lifted?.focusChildren(of: view) ?? view.subviews).forEach(walk)
        }
        walk(scope)
        let order = listed.enumerated().sorted { a, b in
            let ia = a.element.tabOrder, ib = b.element.tabOrder
            let pa = ia > 0 ? ia : Int.max, pb = ib > 0 ? ib : Int.max
            return pa != pb ? pa < pb : a.offset < b.offset
        }.map(\.element)
        guard !order.isEmpty else { return false }
        let focused = order.firstIndex { $0.isFirstResponder || $0.projectedReorderResponder()?.isFirstResponder == true || $0.field?.isFirstResponder == true || $0.textArea?.isFirstResponder == true }
        if fields, focused.map({ backward ? $0 == 0 : $0 == order.count - 1 }) ?? true { return false }
        let next = focused.map { (backward ? $0 - 1 + order.count : $0 + 1) % order.count } ?? (backward ? order.count - 1 : 0)
        // From a focused member of a painted group that is no stop (`tabindex=-1`, LLP 1166.000 D1), the stop after or before its place.
        let target = focused == nil ? start.map { backward ? ($0 > 0 ? listed[$0 - 1] : order[order.count - 1]) : ($0 < listed.count ? listed[$0] : order[0]) } ?? order[next] : order[next]
        let responder: UIView = target.headerField ?? target.textArea ?? target.field ?? target.projectedReorderResponder() ?? target
        chooseFocus(target)
        let became = responder.becomeFirstResponder()
        if became, responder === target { target.keyboardFocused() }
        if became { reveal(target) }
        return became
    }
    /// A Tab stop (LLP 1088 D7.3): an explicit `tabindex` ≥ 0 or what is one
    /// by kind; an explicit negative never, though a tap still focuses it.
    private static func tabbable(_ v: NodeView) -> Bool {
        if v.formDisabled || v.inert || v.cssVisibilityHidden || v.bounds.width == 0 || v.bounds.height == 0 { return false }
        if let index = v.explicitTabIndex, index < 0 { return false }
        // A radio group is one stop (x2apps survey #2), as is a painted radio group or tablist (LLP 1166.000).
        return v.roleTabStop ?? (v.field != nil || v.textArea != nil || v.handlers.contains("press") || v.canBecomeFirstResponder && (!v.isRadio || v.radioTabStop))
    }

    lazy var popoverEvents = PopoverEvents(self)
    /// `showModal(id)`, `close(id)` from an action (LLP 1115 D6): a
    /// confirmation by its id, the platform's alert or sheet (MenusIOS).
    func dialogCommand(_ name: String, _ id: String) {
        if name == "showModal" { menus.showModal(id) } else { menus.closeModal(id) }
    }

    /// The action's focus(html-id), delivered only after the batch is mounted.
    /// A focus that cannot be delivered is refused with its reason in the
    /// runner's journal (LLP 1035.001 D3/D6, `NavigationRules.focusRefusal`),
    /// never silently.
    func focusElement(_ args: [Any], selectText: Bool = false) {
        if !deliveringFocus { pendingFocus = nil }
        guard args.count == 1, let name = args.first as? String else {
            session?.log("focus refused: one string argument expected")
            return
        }
        guard let target = views.values.sorted(by: { $0.id < $1.id }).first(where: { $0.props["id"] == name }) else {
            session?.log("focus \"\(name)\" refused: no live node with that id")
            return
        }
        focus(target, selectText: selectText)
    }

    /// A hatch's `focus()` on the node it resolved (LLP 1075.003 §3.4).
    package func focusNode(_ target: NodeView) { focus(target, selectText: false) }

    /// Whether `target` has a box to focus. A header's search field is the
    /// bar's, which UIKit collapses to no height until it is pulled down or
    /// its search is active.
    private static func sized(_ target: NodeView) -> Bool {
        target.headerField != nil || (target.bounds.width > 0 && target.bounds.height > 0)
    }

    /// The node an action's `focus()` last named, delivered yet or not: a field's Return reads it to learn whether its `submit` asked for the keyboard back (LLP 1115.000 D9.2).
    weak var focusAsked: NodeView?
    private func focus(_ target: NodeView, selectText: Bool) {
        authoredFocus = true
        defer { authoredFocus = false }
        focusAsked = target
        let name = target.props["id"] ?? "#\(target.id)"
        let projectedGrip = target.projectedReorderResponder()
        let shown: UIView = target.headerField ?? projectedGrip ?? target
        // UIKit may not announce its next transition until after the outgoing
        // sheet starts dismissing. The selected route's editor already exists,
        // but cannot receive focus until its controller mounts it in a window.
        if !deliveringFocus, (navigation.defersFocus && !navigation.isArriving(target)) || modals.defersFocus || shown.window == nil {
            pendingFocus = (target, target.props["id"], selectText, navigation.defersFocus
                ? "navigation is still transitioning" : modals.defersFocus
                ? "the sheet is still presenting" : "the target is not mounted")
            flushPendingFocus()
            return
        }
        let textEditor: UIView? = target.textArea ?? target.field
        let hidden = sequence(first: shown, next: \.superview).contains { view in
            guard view.isHidden else { return false }
            // Let text editors leave the host-hidden section for a cell. Other targets
            // stay refused here, before scrolling to their hidden authored copy.
            if textEditor != nil, let section = view as? NodeView, groupedLists?.hidSection(section) == true { return false }
            return true
        }
        // Require this session's window. Inert comes from the author or a
        // presentation that owns interaction (LLP 1123 D2).
        if let reason = NavigationRules.focusRefusal(mounted: shown.window != nil, disabled: target.formDisabled,
                                                     zeroSize: projectedGrip?.bounds.isEmpty ?? !Self.sized(target),
                                                     hiddenAncestor: hidden, inertAncestor: target.inert) {
            session?.log("focus \"\(name)\" refused: \(reason)")
            return
        }
        let responder: UIView = target.headerField ?? textEditor ?? projectedGrip ?? target
        if selectText, textEditor == nil { session?.log("selectText \"\(name)\" refused: not a text editor"); return }
        chooseFocus(target)
        // Focused already: select, without asking UIKit to focus it again.
        if selectText, responder.isFirstResponder { fieldSelections.selectAll(target); return }
        guard responder.canBecomeFirstResponder else {
            session?.log("focus \"\(name)\" refused: not focusable")
            return
        }
        carryGroupedRow(containing: target)
        // A row the collection could not carry still cannot receive focus
        if sequence(first: shown, next: \.superview).contains(where: { $0.isHidden }) {
            session?.log("focus \"\(name)\" refused: hidden ancestor")
            return
        }
        #if os(iOS)
        target.headerSearch?.keepEditing()
        #endif
        #if !os(tvOS)
        session?.view?.installKeyboardProbe()
        #endif
        guard responder.becomeFirstResponder() else {
            session?.log("focus \"\(name)\" refused: UIKit did not accept first responder")
            return
        }
        if selectText, responder.isFirstResponder { fieldSelections.selectAll(target) }
    }

    /// The action's blur(): drop focus and the keyboard, and any focus still
    /// waiting to be delivered; blur(html-id) only when that node holds it.
    /// A bar's search field ends through its search, which holds the end back
    /// while UIKit moves the bar into search (`HeaderSearch.resign`).
    func blurElement(_ args: [Any]) {
        pendingFocus = nil
        if let name = args.first as? String {
            guard let target = views.values.sorted(by: { $0.id < $1.id }).first(where: { $0.props["id"] == name }) else { return }
            let responder: UIView = target.headerField ?? target.textArea ?? target.field ?? target
            #if os(iOS)
            cancelFocusForTabMove(of: target)
            if let search = target.headerSearch, responder.isFirstResponder || search.presenting { search.resign(); return }
            #endif
            if responder.isFirstResponder { _ = responder.resignFirstResponder() }
            return
        }
        // `endEditing` resigns text editors only (a bar's search through its search); a focused control resigns itself.
        if !endEditing(), let held = views.values.first(where: { $0.isFirstResponder }) { _ = held.resignFirstResponder() }
    }

    /// The events beyond press and change (LLP 1005 §3).
    var onHover: ((UInt32, Bool) -> Void)?
    var onFocus, onBlur: ((UInt32) -> Void)?
    /// A `key` or `keyup` (`KeyPress.up`) at a node (KeyEvents.swift).
    var onKey: ((UInt32, KeyPress) -> Void)?
    var onClipboard: ((UInt32, UInt32, String) -> Void)?
    var onContextmenu: ((UInt32) -> Void)?
    var onDblclick: ((UInt32) -> Void)?
    var onSelectionChange: ((UInt32, String, Int, Int, [CGRect]) -> Void)? // a `text`'s part of the selection (`ExactTextSelection`)
    /// A touch went down on a node (`true`) or came up (LLP 1005 §3).
    var onPointer: ((UInt32, PointerKind, PointerSample) -> Void)?
    var onSwiperight: ((UInt32) -> Void)?
    var onRefresh: ((UInt32) -> Void)?
    var onPan: ((UInt32, Double, Double) -> Void)?
    /// A pan that began ended (LLP 1057 §10.6); the tracker below measures
    /// where the platform gives no velocity (LLP 1057.001 §3).
    var onPanRelease: ((UInt32, Double, Double) -> Void)?
    var onPanSample: ((Bool, Double, Double, Double) -> Void)?
    var panVelocity: ((Double) -> (Double, Double))?
    /// A scroller with a `scroll` handler moved: left, top, then its
    /// `scrollWidth`, `scrollHeight`, `clientWidth`, `clientHeight`.
    var onScroll: ((UInt32, [Double]) -> Void)?
    var onScrollend: ((UInt32) -> Void)?
    var onScrollDrag: ((UInt32, (velocity: CGPoint, target: CGPoint?)?) -> Void)? // a drag began (nil) or let go
    /// A scroller (nil: the page) moved, handler or not: `frame()` reads
    /// boxes where the viewer sees them (LLP 1051.000 D1).
    var onScrolled: ((UInt32?, Double, Double) -> Void)?
    package var listViews: [UInt32: NodeView] = [:]
    var textViews: [UInt32: NodeView] = [:] { didSet { NodeView.textGeometry &+= 1 } }
    /// Attached paragraphs that use a raster and lack it whole. Direct drawing owes no raster work.
    var owedText: Set<UInt32> = []
    var movingText: Set<UInt32> = []
    #if DEBUG
    var textSurfaceBuilds = 0, scrollSignpostIntervals = 0
    #endif
    let textIndex = TextIndex()
    package lazy var scrollPump = ScrollPump(self)
    let textRasters = TextRasterizer()
    /// Clip geometry memoized for one text refresh (`TextClips`), else nil.
    var textClips: TextClips?
    package func listVelocity(_ id: UInt32) -> Double { scrollPump.velocity(id) }
    func settlePump() {
        leaves?.settle()
        scrollPump.settle()
        textRasters.settleVisible(textViews.values.filter { textIsVisible($0) })
    }
    package func requestTextPublication() { scrollPump.requestText() }
    var onSubmit: ((UInt32) -> Void)?
    var onLoad: ((UInt32) -> Void)?
    var onMessage: ((UInt32, String) -> Void)?
    /// The node the pointer is over, of those with a hover handler: it hears
    /// the leave when the pointer moves onto another (the agent's `hover`).
    weak var hovered: NodeView?
    var hoveredInline: UInt32?
    var inlineHoverTransition: UInt64 = 0
    /// The modifiers held for the press being sent (its `MouseEvent`'s; gallery F20).
    var pressHeld = ""
    /// Where its touch lifted in the viewport, its `MouseEvent`'s `clientX`/`clientY`
    /// (LLP 1021 D2); none for a key's press, which DOM puts at 0, 0.
    var pressPoint: CGPoint?
    /// `at`: the touch's point in the window.
    package func press(_ id: UInt32, held: String = "", at: CGPoint? = nil, bubbled: Bool = false) {
        fieldSelections.flush(); navigation.finishBootOwner()
        let finishActivation = views[id].flatMap(navigation.beginSearchActivation)
        defer { finishActivation?() }
        pressHeld = held; pressPoint = at.map(client); defer { pressHeld = ""; pressPoint = nil }
        let original = views[id]
        // A link takes its press, followed or not: no `press` above it hears
        if let original, let url = original.defaultLink {
            if original.activateLink(url, bubbled: bubbled) { return }
        } else { dispatchPressHandler(id, from: original) }
        if let original, views[id] === original { menus.invoke(original, bubbled: bubbled) }
    }
    package func change(_ id: UInt32, _ value: String) { send(id) { [self] in onChange?(id, value) } }
    /// A text field typed into since it took the focus: its `change` fires
    /// when the editing ends or Enter commits it, HTML's `change` (LLP
    /// 1069.001 D4); every keystroke is its `input`.
    var edited: UInt32?
    var onInput: ((UInt32, String) -> Void)?
    /// A checkbox's new state, reported as HTML's `input` then `change`.
    var onChecked: ((UInt32, Bool) -> Void)?
    func typed(_ id: UInt32, _ value: String, input: Bool) {
        send(id) { [self] in
            edited = id
            if input { fieldSelections.input(id, value) }
        }
    }
    package func commitEdit(_ id: UInt32, _ value: String, change: Bool, endingEditing: Bool = false) {
        #if os(iOS)
        if endingEditing, carriesFocus(id) { carriedFocus?.commit = (value, change); return }
        #endif
        guard edited == id, !menus.preservesFocus(id) else { return }
        edited = nil
        var value = value
        // A number input's typed value past `min` or `max` commits as the
        // bound (LLP 1116.008 D5), told as a step is: `input`, then `change`.
        if let node = views[id], let bound = node.clampTypedNumber(value) {
            value = bound
            if node.handlers.contains("input") { onInput?(id, bound) }
        }
        if change { onChange?(id, value) }
    }
    package func checked(_ id: UInt32, _ on: Bool) { send(id) { [self] in onChecked?(id, on) } }
    /// A select's, range's or date's new value (LLP 1069.001 D4): HTML's
    /// `input` as it moves, `change` as it is committed.
    var onControlValue: ((UInt32, String, Bool, Bool) -> Void)?
    package func controlValue(_ id: UInt32, _ value: String, input: Bool, change: Bool) { send(id) { [self] in onControlValue?(id, value, input, change) } }
    /// A select's options and the one it shows, read from the kernel.
    package var selectOptions: ((UInt32) -> SelectMenu)?
    var buttonFace: ((UInt32) -> ButtonFace)?

    /// An event a view reports: sent only while the presenter still has the
    /// view (the platform fires editing-ended as a destroyed field leaves the
    /// window; the browser fires no blur on removal, so neither does this
    /// host), and never while a batch is being applied — it waits for the
    /// batch to finish, then goes if its view survived it.
    internal(set) package var applying = false
    var waiting: [(UInt32?, () -> Void, dropped: () -> Void)] = []
    /// Paragraphs whose presented colour a batch changed, painted as it ends.
    var presentedText: Set<UInt32> = []
    /// Each painted popover's region not yet told the kernel, the latest, with the view it is for (`tellRegion`).
    var regionsUntold: [UInt32: (view: ObjectIdentifier?, block: HostBlock?)] = [:]
    /// The dev loop's status pill (DevPill.swift), while one shows.
    var devPill: PlatformView?
    /// Painted popovers' measures in their regions this batch (`placePainted`).
    var regionMeasures = PositionArea.MeasureCache()
    /// Paragraphs whose text or style the batch invalidated (`paintChangedText`).
    var changedText: Set<UInt32> = []
    func send(_ id: UInt32, _ f: @escaping () -> Void) {
        guard textHost(id) != nil else { return }
        guard applying else { navigation.finishBootOwner(); return f() }
        // The person's act it is sent in, which it lands as part of, or which its dropping releases
        let act = session?.carryAct()
        waiting.append((id, { [weak self] in self?.session?.resumeAct(act, f) ?? f() }, { [weak self] in self?.session?.releaseAct(act) }))
    }
    package func hover(_ view: NodeView, _ over: Bool) {
        if over { hoverInline(nil) }
        guard views[view.id] === view else { return }
        if over {
            if let h = hovered, h !== view { send(h.id) { [self] in onHover?(h.id, false) } }
            hovered = view
            send(view.id) { [self] in onHover?(view.id, true) }
        } else {
            if hovered === view { hovered = nil }
            send(view.id) { [self] in onHover?(view.id, false) }
        }
    }
    package func key(_ id: UInt32, _ press: KeyPress) { send(id) { [self] in fieldSelections.flush(); onKey?(id, press) } }
    /// An event of `kind` with its line at node `id`: a clipboard's, a popover's toggle, a drag's (LLP 1094.001 D1).
    /// False when no node `id` is there to hear it.
    @discardableResult package func clipboard(_ id: UInt32, _ kind: UInt32, _ text: String) -> Bool {
        guard textHost(id) != nil else { return false }
        send(id) { [self] in onClipboard?(id, kind, text) }
        return true
    }
    package func contextmenu(_ id: UInt32) { send(id) { [self] in onContextmenu?(id) } }
    /// A `contextmenu` with its point (studio diary R22): kind 10 and its line.
    func contextmenu(_ id: UInt32, line: String) { send(id) { [self] in onClipboard?(id, 10, line) } }
    func dblclick(_ id: UInt32) { send(id) { [self] in onDblclick?(id) } }
    package func selectionChange(_ id: UInt32, _ text: String, _ start: Int, _ end: Int, rects: [CGRect] = []) { send(id) { [self] in onSelectionChange?(id, text, start, end, rects) } }
    func pointer(_ id: UInt32, _ kind: PointerKind, _ sample: PointerSample) { send(id) { [self] in onPointer?(id, kind, sample) } }
    func refresh(_ id: UInt32) { send(id) { [self] in onRefresh?(id) } }
    func pan(_ id: UInt32, _ dx: Double, _ dy: Double) { send(id) { [self] in onPan?(id, dx, dy) } }
    /// Once per pan that began, after its last delta; only to a node that hears it.
    func panRelease(_ id: UInt32, _ vx: Double, _ vy: Double) {
        guard views[id]?.handlers.contains("panrelease") == true else { return }
        send(id) { [self] in onPanRelease?(id, vx, vy) }
    }
    func scroll(_ id: UInt32, _ metrics: [Double]) { send(id) { [self] in onScroll?(id, metrics) } }
    func scrollend(_ id: UInt32) { send(id) { [self] in onScrollend?(id) } }
    func scrollDrag(_ id: UInt32, _ end: (velocity: CGPoint, target: CGPoint?)?) { send(id) { [self] in onScrollDrag?(id, end) } }
    package func submit(_ id: UInt32) { send(id) { [self] in onSubmit?(id) } }
    package func load(_ id: UInt32) { send(id) { [self] in onLoad?(id) } }
    package func message(_ id: UInt32, _ value: String) {
        guard let view = views[id], view.handlers.contains("message") else { return }
        send(id) { [weak self, weak view] in
            guard let self, let view, views[id] === view, view.handlers.contains("message") else { return }
            onMessage?(id, value)
        }
    }
    package func intrinsic(_ id: UInt32, _ size: CGSize?) { onIntrinsic?([(id, size)]) }
    /// What native containers cover of boxes (LLP 1075.003 §3.5).
    package var onCovers: (([(UInt32, HostCover?)]) -> Void)?
    /// The border box a person dragged a box's `resize` grip to; nil keeps an axis (ResizeGrip.swift).
    var onResizeBox: ((UInt32, CGFloat?, CGFloat?) -> Void)?
    /// In `reset`: host state its views would move with no runtime to tell stays as it was (FocusEvents' focus,
    /// OwnersIOS' blocks, ExactView `fit`'s geometry; ResetGate).
    private(set) var resetting = false
    /// Work for after the batch being applied, or now: a hatch's act on an
    /// authored element never lands inside a batch (LLP 1075.003 §3.4).
    package func afterBatch(_ work: @escaping () -> Void) { if applying { waiting.append((nil, work, {})) } else { work() } }
    /// Symbols and projected controls report after the batch that creates
    /// them: all sizes from a turn reach the runner under one layout.
    package struct QueuedIntrinsic { package weak var view: NodeView?; let generation: Int; let size: CGSize? }
    package var intrinsicSizes: [QueuedIntrinsic] = []
    package func queueIntrinsicSize(_ view: NodeView, generation: Int, _ size: CGSize?) {
        if intrinsicSizes.isEmpty {
            DispatchQueue.main.async { [weak self] in self?.flushIntrinsicSizes() }
        }
        intrinsicSizes.append(QueuedIntrinsic(view: view, generation: generation, size: size))
    }
    private func flushIntrinsicSizes() {
        let queued = intrinsicSizes
        intrinsicSizes = []
        var latest: [UInt32: CGSize?] = [:], order: [UInt32] = []
        for entry in queued {
            guard let view = entry.view, view.loadGeneration == entry.generation,
                  views[view.id] === view else { continue }
            if latest.updateValue(entry.size, forKey: view.id) == nil { order.append(view.id) }
        }
        if !order.isEmpty { onIntrinsic?(order.map { ($0, latest[$0]!) }) }
    }

    /// A batch that only carries collection snapshots (the runner's revision,
    /// a row owed, heights it measured) changes no view. While a list fills,
    /// that is one batch in two or three; the collection takes the snapshot
    /// and makes its correction without the presenter's whole finalization
    /// pass, unless work waits on a batch (a focus, a callback, a scroll).
    private func applySnapshots(_ batch: Batch) -> Bool {
        guard !applying, !pageGeometryOwed, batch.error == nil, !batch.controls, batch.rootTabs == nil, batch.segmentGroups == nil, !batch.splitChanged, !batch.ops.isEmpty, batch.ops.allSatisfy({ $0.op == .collections }),
              waiting.isEmpty, pendingScrolls.isEmpty, pendingFocus == nil else { return false }
        collections.beginBatch(batch)
        collections.endBatch(); settleOwedSnaps()
        return true
    }
    func apply(_ batch: Batch) {
        NodeView.scrollLayoutEpoch &+= 1
        defer { NodeView.scrollLayoutEpoch &+= 1 }
        let pressChanged = pressPaintChanges(batch)
        // Keep a GPU surface's explicit transactions inside the batch so capture reads
        // committed state; without GPU surfaces, let Core Animation's run-loop transaction coalesce.
        let wrapTransaction = SurfacesLink.installed != nil && (session?.canvases.isEmpty == false || batch.ops.contains { $0.op == .surface })
        if wrapTransaction { CATransaction.begin() }
        defer {
            if wrapTransaction {
                CATransaction.commit()
                if !applying { session?.canvases.captureIfNeeded() }
            }
        }
        session?.fieldChrome.presented(batch.layoutProvisional)
        let outerWaiting = fieldsWaiting; fieldsWaiting = menus.waitingFields(batch)
        defer { fieldsWaiting = outerWaiting }
        let outerInput = inputStarted; inputStarted = batch.input
        defer { inputStarted = outerInput }
        let languageChanged = takeLanguage(batch)
        defer { applyLanguage(batch, documentChanged: languageChanged); applyWakeLock(batch); applyOrientationLock(batch) }
        if applySnapshots(batch) || applyPresentOnly(batch, languageChanged: languageChanged) { return }
        takeRootTabs(batch); if let groups = batch.segmentGroups { segments.take(groups) }
        PaintOrder.begin(); let schemes = ColorSchemes.begin(); defer { schemes.end() }
        let post = Self.signpostLog.signpostsEnabled ? Self.signposts.beginInterval("apply") : nil
        let phase = HostPhases.shared.begin(.apply)
        defer {
            if let post { Self.signposts.endInterval("apply", post) }
            HostPhases.shared.end(phase)
        }
        collections.beginBatch(batch)
        let rowsOnly = onlyListRows(batch)
        var rowFill = rowsOnly && onlyRowFill(batch)
        let skipRowsPasses = rowsOnly && !batch.ops.isEmpty
        var menusNeedSync = !skipRowsPasses || menus.needsBatchSync || rowBatchTouchesMenus(batch, dependencies: listRowDependencies)
        #if os(iOS)
        let statusBarOwed = !chrome.ids("statusBarStyle").isEmpty || !chrome.ids("systemBarsHidden").isEmpty
        #endif
        if !rowFill || (skipRowsPasses && menusNeedSync) { listRowDependencies = nil }
        defer { if !rowFill || (skipRowsPasses && menusNeedSync) { listRowDependencies = nil } }
        if !applying { flats.begin(batch) }
        pool.begin(batch)
        swipeActions.prepare(batch)
        groupedLists?.prepare(batch.ops)
        prepareContexts(batch)
        modals.prepare(batch)
        navigation.prepare(batch)
        anchorChanges.reset()
        let capturedScrolls = !rowFill
        let anchorFocus = scrollers.isEmpty ? nil : focusedNode
        if capturedScrolls { for id in scrollers where !collections.owns(id) { views[id]?.captureScrollPosition(focused: anchorFocus) } }
        if let e = batch.error { FileHandle.standardError.write(Data("exact: \(e)\n".utf8)) }
        if let text = session?.text {
            // SVG text shapes with the session's fonts (LLP 1055.000 D11).
            svg?.useFonts { [weak text] size, weight, family, italic in
                (text?.font(size: size, weight: weight, family: family, italic: italic)).map { $0 as CTFont }
            }
        }
        svg?.seek(clock: session?.clock); boxAnimations.seek(clock: session?.clock)
        // A clock's move can put on or take off a background colour's animation, which the colour strip cannot follow (LLP 1123 D13)
        if !NodeView.extensionMirrors { NodeView.extensionsLookAgain() }
        let outermost = !applying
        #if os(iOS)
        if outermost { carryFocus(batch) }
        #endif
        applying = true; if languageChanged { invalidateHyphenatedParagraphsForLanguage() }
        // Hatched nodes this batch destroys end first, so a reusable hatch has
        // undone its additions before the pool looks at their rows; inside
        // the batch, so what a hatch clicks waits for it (`afterBatch`).
        elements.begin(batch)
        let snapKinds = snapKindsBefore(batch)
        var moved = false // create, frame or content ops: rows may have come or moved (`HeavyLeaves.batchApplied`)
        defer {
            collections.endBatch()
            if pageGeometryOwed { rowFill = false }
            // Restore and author offsets after collection inset compensation,
            // before deferred callbacks can replace the captured positions.
            finishScrollPositions(restoring: capturedScrolls)
            noteSnapTypeChanges(snapKinds)
            if moved { for id in scrollers where !rowFill || collections.owns(id) { views[id]?.resnap() } }
            settleOwedSnaps(outermost)
            pool.end()
            PaintOrder.end()
            if outermost {
                applying = false
                settleKeyboardWindow() // once the batch's scrollers and scroll positions stand, nested batches included
                for id in changedText {
                    if let node = textViews[id] { noteOwedText(node) }
                }
                reaimFixedGradients()
                ApplyProfile.time("pass.text") { paintPresentedText(); paintChangedText() }
                landShownCanvases()
                if let boxFilters, !boxFilters.isEmpty { boxFilters.render() }
                ImageLink.pixelated?.refresh(in: self)
                videoVisibility?.changed()
                let q = waiting
                waiting = []
                for (id, f, dropped) in q { if id.map({ textHost($0) != nil }) ?? true { f() } else { dropped() } }
                ApplyProfile.time("pass.pump") { scrollPump.batchApplied(moved: moved) }
                ApplyProfile.time("pass.leaves") { leaves?.batchApplied(moved: moved) }
                #if os(iOS)
                if !rowFill || statusBarOwed || !chrome.ids("statusBarStyle").isEmpty || !chrome.ids("systemBarsHidden").isEmpty { resolveStatusBar() }
                textSelection.batchEnded()
                #endif
                if moved { session?.natives.refreshWorldGeometry() }
                #if os(iOS)
                landFocus()
                #endif
                flushPendingFocus(); elementScrolls.flush()
                #if os(iOS)
                session?.view?.syncKeyboardFocus()
                #endif
            }
        }
        var beganGeometry = false, touchedIDs: [UInt32] = [], reshapedIDs: [UInt32] = [], restyledIDs: [UInt32] = []
        // Read once: an animation UIKit has open around the batch is open around each of its ops
        let animating = Presenter.animationMayBeOpen
        if outermost { placedAnew.removeAll(keepingCapacity: true) } // a flat leaf promoted between batches
        let anewFrom = placedAnew.count
        if let reads = batch.controlReads { controls.took(reads) } else if batch.controls { controls.facesChanged() }
        #if os(iOS)
        var contextReferencesChanged = batch.ops.contains {
            let source = views[$0.id] ?? leaving[$0.id]?.view
            return $0.props["contextPopover"] != nil || $0.clear.contains("contextPopover")
                || $0.op == .destroy && (source?.props["contextPopover"] != nil || source?.hasInlineContextPopover == true)
        }
        #endif
        // An op inside an animation UIKit has open only if its view showed in the last frame (`moveOrPlace`).
        func applyOp(_ op: BatchOp, _ kind: BatchOp.Kind, _ id: UInt32) {
            switch kind {
            case .transformDrag, .heightDrag:
                let nodes = drags.bind(kind, op.payload)
                for n in nodes where flats.isFlat(n) { flats.promote(n) }
                if let id = nodes.first, let v = views[id] {
                    if kind == .transformDrag { DragLink.installed?.updateTransformGesture(v) } else { DragLink.installed?.updateHeightGesture(v) }
                }
            case .retireMotion:
                if let rawRuntime = op.payload["runtime"] as? String, let runtime = UInt64(rawRuntime),
                   let rawToken = op.payload["token"] as? String, let token = UInt64(rawToken) {
                    session?.transformInputHold?.retire(runtime: runtime, token: token)
                }
            case .create:
                // An inert leaf box is a layer in its parent's (LLP 1068 §6.1).
                if flats.create(op) { return }
                let reused = pool.take(id)
                if let reused, !fieldsWaiting.contains(id) { reused.makeWaitingField() }
                let v = reused ?? NodeView(id: id, kind: op.kind, presenter: self)
                made(v) // a reused view too: it is another node
                #if os(iOS)
                v.groupedOwner = op.kind == "list" && op.props["listStyle"] != nil
                #endif
                v.handlers = op.handlers
                // Before the style makes it a scroll container: a swipe row's waits.
                v.swipeOwner = op.props["swipeContent"] != nil
                v.applyStyle(v.presented(op.style))
                v.applyProps(set: op.props, clear: [])
                if reused != nil { v.finishReuse() } else { v.embedFrame(self) }
                views[id] = v
                elements.created(v)
                if v.kind == "video" { leaves?.created(v) }
                if v.kind == "list" { listViews[id] = v }
                if v.isParagraph { textViews[id] = v; noteOwedText(v) }
            case .paragraph:
                #if os(iOS)
                if views[id]?.hasInlineContextPopover == true || op.runs.contains(where: { $0.props["contextPopover"] != nil }) { contextReferencesChanged = true }
                #endif
                applyParagraph(id, op.runs)
            case .props:
                fragmentOffsetsWritten(op)
                if flats.isFlat(id) { if flats.props(id, op) { return }; flats.promote(id) }
                if let view = views[id] { anchorChanges.noteProps(op, on: view) }
                views[id]?.applyProps(set: op.props, clear: op.clear)
                if op.props["value"] != nil { controls.valueWritten(id) }
                elements.propsChanged(id)
            case .flow:
                views[id]?.applyFlow(op.payload["shapes"] as? [[String: Any]] ?? [])
            case .style:
                if flats.isFlat(id), flats.style(id, op) { return }
                guard let v = views[id] ?? leaving[id]?.view else { return }
                let color = v.style["text_color"], old = v.style
                v.applyStyle(v.presented(op.style))
                v.refreshPressInheritance()
                anchorChanges.note(id, from: old, to: v.style, popover: v.props["popover"] != nil)
                flats.styleChanged(id)
                if v.surface != nil { v.applySurface() }
                // Paint motion re-sends a style per frame (LLP 1055.000 D6):
                // a paragraph's pixels carry their colour, so a new one is
                // painted as the batch ends, not on a worker a frame later
                // (LLP 1062 D6); and a view that paints in an appearance of
                // its own says so (D4).
                if v.style["text_color"] != color {
                    if v.isParagraph { presentedText.insert(id) }
                    session?.noteAppearance(v)
                }
            case .children:
                if flats.isFlat(id) { if flats.adopt(id, op.ids) { return }; flats.promote(id) }
                guard let parent = views[id] else { return }
                placeChildren(parent, op.ids)
            case .surface:
                if let v = views[id] { session?.canvases.surface(view: v, name: op.payload["name"] as? String ?? "", values: op.payload["values"] as? Data ?? Data("[]".utf8)) }
            case .canvas2d: if session?.drainingForQuit != true, let v = views[id] { canvas2d.apply(id, op.payload, layer: v.layer) }
            case .svg: if views[id] != nil { applyGeometry(op) }
            case .animations:
                if flats.isFlat(id) { flats.promote(id) }
                boxAnimations.animations(id, op.payload, layer: views[id]?.layer, clock: session?.clock)
                views[id]?.applyExtension() // looks at an extension again, which a background colour's animation holds off before iOS 26 (LLP 1123 D13)
            case .command:
                let name = op.payload["name"] as? String ?? ""
                if name == "preventDefault" { defaultPrevented = true; break }
                if name == "stopPropagation" { propagationStopped = true; break }
                onCommand?(name, op.payload["args"] as? [Any] ?? [], (op.payload["source"] as? NSNumber)?.uint32Value)
            case .exit:
                if flats.isFlat(id) { flats.promote(id) }
                beginExit(id)
                #if os(iOS)
                if leaving[id]?.members.contains(where: { $0.props["contextPopover"] != nil || $0.hasInlineContextPopover }) == true { contextReferencesChanged = true }
                #endif
            case .flight:
                if let from = (op.payload["from"] as? NSNumber)?.uint32Value, flats.isFlat(from) { flats.promote(from) }
                flightHost.begin(op)
            case .land:
                flightHost.land(id)
            case .rank:
                if let rank = op.rank { flats.rank(id, rank); fixedOverlay.noteRank(id) }
            case .layoutHits:
                if flats.isFlat(id) { flats.promote(id) }
                if let owner = views[id] {
                    let before = owner.layoutHits?.bounds ?? []
                    owner.layoutHits = LayoutHits(owner, op.layoutBoxes)
                    if owner.layoutHits?.bounds ?? [] != before { flats.boundsChanged(id) }
                }
            case .layoutHitsWithdrawn:
                if let owner = views[id], let ids = op.withdrawnIDs {
                    let before = owner.layoutHits?.bounds ?? []
                    owner.layoutHits = owner.layoutHits?.without(Set(ids))
                    if owner.layoutHits?.bounds ?? [] != before { flats.boundsChanged(id) }
                }
            case .layoutPromote:
                placedAnew.append(contentsOf: promoteLayoutBox(id, op))
            case .sticky:
                if flats.isFlat(id) { flats.promote(id) }
                stickies.apply(id, op.payload)
            case .fragments:
                if flats.isFlat(id) { flats.promote(id) }
                views[id]?.applyColumns(op.payload)
            case .table: tableGrid.apply(id, op.payload)
            case .destroy:
                owners.applied(op)
                if let v = viewport as? Viewport { v.authoredBars[id] = nil; v.scrollportBars.remove(id); v.childLists[id] = nil }
                listRowDependencies?.rows.removeValue(forKey: id)
                listRowDependencies?.rowOwners.removeValue(forKey: id)
                views[id]?.holdGone()
                elements.destroyed(id)
                stickies.forget(id); fixedOverlay.forget(id)
                tableGrid.forget(id)
                flightHost.forget(id)
                if flats.isFlat(id) { flats.destroy(id); return }
                if endExit(id) { return }
                if let view = views[id] { glassGroups.depart(view) }
                // A collection's retired row parks for the next of its shape.
                if let view = views[id], pool.retire(view) { return }
                // Out of the map before out of the window: the editing-ended
                // notification removal fires finds no view to send for.
                let gone = release(id) { $0.forget() }
                if let gone, !modals.retainsRemovedView(gone), !navigation.retainsRemovedView(gone) { gone.removeFromSuperview() }
            case .roots:
                root.subviews.forEach { $0.removeFromSuperview() }
                ApplyProfile.time("roots.attach") { accent.attach(op.ids.compactMap { views[UInt32($0)] }) { for r in $0 { root.addSubview(r); regrid(r) } } }
            case .frame, .content, .fieldContent:
                if flats.isFlat(id) {
                    if kind == .frame { flats.frame(id, CGRect(x: op.x, y: op.y, width: op.w, height: op.h)) }
                    if kind == .fieldContent { flats.content(id, op) }
                    return
                }
                if kind == .frame { pool.framed(id) }
                if flightHost.frame(op) { return }
                if views[id] != nil { applyGeometry(op) }
            case .present:
                if flats.isFlat(id) {
                    if op.property == "opacity" { flats.opacity(id, Float(op.x)); return }
                    flats.promote(id)
                }
                guard let v = views[id] ?? leaving[id]?.view else { return }
                anchorChanges.notePresentation(op, on: v)
                let x = CGFloat(op.x)
                switch op.property {
                case "translate": v.translatePx = CGPoint(x: x, y: CGFloat(op.y)); v.translatePercent = CGPoint(x: CGFloat(op.w), y: CGFloat(op.h)); v.applyTransform()
                case "layout": v.layoutOffset = CGPoint(x: x, y: CGFloat(op.y)); v.layoutResize = CGSize(width: CGFloat(op.w), height: CGFloat(op.h)); v.applyTransform(); v.applySurface()
                case "scale": v.scale = CGPoint(x: x, y: CGFloat(op.y)); v.applyTransform()
                case "rotate": v.rotate = x; v.rotationAxis = [op.y, op.w, op.h]; v.applyTransform()
                case "opacity": v.presentOpacity(x); navigation.presentOpacity(id, x)
                case "flight": flightHost.present(id, x)
                default: break
                }
            default: dialogs.applied(op); owners.applied(op)
            }
        }
        for op in batch.ops {
            let kind = op.op
            let opBegan = ApplyProfile.on ? CACurrentMediaTime() : 0
            defer { if ApplyProfile.on { ApplyProfile.add("op.\(kind)", since: opBegan) } }
            switch kind {
            case .create, .props, .style, .children, .paragraph, .flow:
                touchedIDs.append(op.id); reshapedIDs.append(op.id)
                if batch.controlReads == nil { controls.faceChanged(op.id) }
            case .frame:
                touchedIDs.append(op.id)
                if batch.controlReads == nil { controls.faceChanged(op.id) }
            default: break
            }
            if kind == .props || kind == .style { restyledIDs.append(op.id) }
            if kind == .create || kind == .frame || kind == .content { moved = true }
            if !beganGeometry && (kind == .frame || kind == .content) {
                beganGeometry = true
                // Mount the native owner under the root's available box before
                // content geometry lets UIKit settle its scroll relationship.
                if let first = root.subviews.first as? NodeView {
                    for frame in batch.ops where frame.op == .frame && frame.id == first.id {
                        ApplyProfile.time("geom.first") { applyGeometry(frame) }
                    }
                }
                ApplyProfile.time("nav.install") { navigation.installInitialOwner(batch) }
            }
            let id = op.id
            if kind == .children { touched(id, children: true) } else if ![.roots, .create, .fieldContent].contains(kind) {
                let wordsOnly = kind == .props && op.props.keys.allSatisfy { $0 == "text" } && op.clear.allSatisfy { $0 == "text" }
                touched(id, textChanged: [.props, .style, .destroy].contains(kind), boxChanged: kind != .paragraph && kind != .present && !wordsOnly)
            }
            if animating { moveOrPlace(kind == .create ? nil : views[id] ?? leaving[id]?.view) { applyOp(op, kind, id) } } else { applyOp(op, kind, id) }
        }
        for id in placedAnew[anewFrom...] { views[id]?.promotedLayoutHit?.finishTransfers() }
        fixedOverlay.sync(in: self); schemes.end(); regridMoved() // every override and move made: the traits before anything reads them
        #if os(iOS)
        // A reference changes default corners and shadow even when the material stays the same.
        if contextReferencesChanged {
            menusNeedSync = true
            for popover in carrying("popover") where popover.props["defaultSurface"] == "true" {
                popover.updateMaterial()
                popover.setNeedsDisplay()
            }
        }
        #endif
        flats.flush()
        // A view the flush promoted and mounted may have moved its children.
        while !gridMoved.isEmpty { regridMoved(); flats.flush() }
        navigation.lifted?.place()
        if rowFill, pageGeometryOwed || listRowDependencies?.scrollers != scrollers { rowFill = false }
        if !rowFill {
            pageGeometryOwed = false
            fitDocument()
            // Under the owner layout the batch's page pass is the one after the lists' sync below: nothing before it
            // reads what it sets (the routes' registered scrollers, a mirrored picture's extension)
            if session?.ownerLayout != true { reachPageEdges() }
            paintCanvas()
        }
        documentRoot = root.subviews.first as? NodeView
        let first = documentRoot
        let widget = first?.props["interactiveWidget"]
        if widget != interactiveWidget { interactiveWidget = widget; session?.view?.setNeedsLayout() }
        let fit = first?.props["viewportFit"]
        if fit != viewportFit { viewportFit = fit; onViewportFit?() }
        #if os(tvOS)
        if first?.props["overscan"] != overscanWord { overscanWord = first?.props["overscan"]; compensateOverscan() }
        #endif
        // A new aspect fit lays the session's view out again, which claims the window's guide at it (`AspectFitIOS`)
        if first?.style["safe_area_aspect_fit"]?.string != aspectFitWord { aspectFitWord = first?.style["safe_area_aspect_fit"]?.string; session?.view?.setNeedsLayout() }
        session?.canvases.cancelMovedControls()
        PaintOrder.flush()
        let changed = touchedAndAbove(touchedIDs + geometryApplied)
        geometryApplied = []
        for id in touchedAndAbove(pressChanged) { views[id]?.endPressCrossFade() }
        let reshaped = touchedAndAbove(reshapedIDs); swipeActions.sync(changed: changed, reshaped: reshaped); rowCells.sync(changed: changed)
        groupedLists?.sync(changed: changed)
        if rowFill, pageGeometryOwed || listRowDependencies?.scrollers != scrollers { rowFill = false }
        if !rowFill { pageGeometryOwed = false; reachPageEdges() } // a list mounted now reaches its bands too
        owners.writeScrollers()
        if !flightHost.isEmpty { flightHost.batchApplied() }
        #if os(tvOS)
        menuKey.sync()
        playPauseKey.sync()
        #endif
        if !skipRowsPasses { ApplyProfile.time("pass.segments") { segments.sync() } }
        // A batch that changes a control's contents (a select's options, a
        // button's face) reads every control again. At or above a control,
        // only props and style reach it (a disabled box, a closing one), and
        // a move to another parent: the children and frame ops of a list
        // whose rows a scroll replaced leave the controls of the rows it
        // kept as they were. Every checkbox in a list of tasks was
        // configured again each batch.
        let controlsChanged: Set<UInt32>? = batch.controlReads.map { changed.union($0.keys) } ?? (batch.controls ? nil : changed)
        ApplyProfile.time("pass.controls") { controls.sync(contents: false, changed: controlsChanged, touched: Set(restyledIDs + placedAnew[anewFrom...])) }
        #if os(tvOS)
        // A remembered node's replacement owns focus only after its native
        // control exists, so retarget guides in this same batch after sync.
        focusGuides.sync()
        #endif
        attachRegionPopovers()
        if menusNeedSync { ApplyProfile.time("pass.menus") { menus.sync(); menus.updateKeptMenu() } }
        #if os(iOS)
        ApplyProfile.time("pass.dragOut") { dragOut?.sync() }
        ApplyProfile.time("pass.dragIn") { dragIn?.sync() }
        #endif
        glassGroups.reconcile()
        positionContexts()
        // A view a `children` op moved within its parent keeps its ancestors.
        let ariaMoved = Set(placedAnew[anewFrom...].filter { id in
            guard let node = views[id] else { return false }
            return node.accessibilityTraits.contains(.notEnabled) != (node.disabled || node.ariaUnavailable)
        })
        let ariaProps = batch.ops.filter { $0.op == .props && ($0.props["accessibilityDisabled"] != nil || $0.clear.contains("accessibilityDisabled")) }.map(\.id)
        let disabledRoots = Set(ariaProps).union(ariaMoved)
        NodeView.inkPlaced(placedAnew[anewFrom...].compactMap { views[$0] })
        placedAnew.removeSubrange(anewFrom...)
        // What a node's name, state and focus read: not its box (an autofocus waiting for one is indexed).
        let named = (groupedLists == nil && !menusNeedSync) ? reshaped : touchedAndAbove(reshapedIDs)
        // Finish controls and frames before UIKit synchronously lays out the destination.
        if navigation.syncOwed { rowFill = false; listRowDependencies = nil }
        ApplyProfile.time("pass.nav") { navigation.batchApplied(batch, rowsOnly: rowsOnly) }
        #if os(iOS)
        if #available(iOS 27.1, *) { arrangements.sync() }
        owners.writeScrollers() // and what the batch's later passes asked for
        #endif
        keyboardToolbars.finishBackendChange()
        afterBatch { [weak self] in
            guard let self else { return }
            syncAccessibility(changed: named.union(ariaMoved), disabledRoots: disabledRoots); presentTips()
        }
        if pageGeometryOwed { rowFill = false }
        #if os(iOS)
        if !rowFill { syncScrollsToTop() }
        #endif
    }

    /// Everything kept for `id` goes, the view out of the map (not out of
    /// the window): `leaving` forgets it (a destroy) or recycles it (a
    /// parked row, `NodePool`). An `exiting` view stays to play its exit
    /// (LLP 1063), so its `svg` scene stays drawn until `endExit`.
    @discardableResult
    func release(_ id: UInt32, exiting: Bool = false, _ leaving: (NodeView) -> Void) -> NodeView? {
        #if os(iOS)
        if #available(iOS 27.1, *) { arrangements.remove(id) }
        #endif
        if listRowDependencies != nil {
            listRowDependencies?.rows.removeValue(forKey: id)
            listRowDependencies?.rowOwners.removeValue(forKey: id)
        }
        focusEvents.removed(id)
        if session?.canvases.isEmpty == false { session?.canvases.destroy(view: id) }
        let view = views[id]
        if !exiting, view?.kind == "svg" { svg?.forget(id) }
        boxAnimations.forget(id)
        if view?.kind == "canvas2d" { canvas2d.forget(id) }
        if let view {
            if !autofocusProcessed.isEmpty { autofocusProcessed.remove(ObjectIdentifier(view)) }
            leaving(view)
        }
        if !listViews.isEmpty, view == nil || view?.kind == "list" { listViews.removeValue(forKey: id) }
        if view == nil || view?.isParagraph == true {
            if !textViews.isEmpty { textViews.removeValue(forKey: id) }
            if !owedText.isEmpty { owedText.remove(id) }
            if !movingText.isEmpty { movingText.remove(id) }
        }
        scrollPump.forget(id)
        drags.retire(id)
        chrome.forget(id)
        if !scrollers.isEmpty { scrollers.remove(id) }
        if !pendingScrolls.isEmpty { pendingScrolls.remove(id) }
        if !materialNodes.isEmpty { materialNodes.remove(id) }
        if !contextNodes.isEmpty { contextNodes.remove(id) }
        return views.removeValue(forKey: id)
    }

    /// `parent`'s children, in order: its views as subviews of its container,
    /// then its flat leaves' layers among them (LLP 1068 §6.1).
    func placeChildren(_ parent: NodeView, _ ids: [UInt32]) {
        // The whole list is what a replay places again, a scroller's bars on its scrollport among it
        let all = regionPopoverChildren(ids, of: parent), ids = fixedOverlay.place(parent, ScrollportBars.place(parent, all, in: self), in: self)
        #if os(iOS)
        if #available(iOS 27.1, *) { arrangements.record(parent, children: all) }
        #endif
        // Make any views required by this holder before assembling its list.
        for id in flats.place(parent, all) { flats.promote(id) }
        let container = parent.container
        // A row a grouped list carries stays in its cell (`GroupedLists.placing`).
        let want = groupedLists.map { $0.placing(container, ids.compactMap { views[$0] }) } ?? ids.compactMap { views[$0] }
        // An open popover under the agent stays in the top layer, and a node nested beside the tab panels over their container.
        menus.children(container, want)
        navigation.lifted?.children(parent, ids, want)
        var current = container.subviews
        if !current.isEmpty {
            let wanted = Set(want.map(ObjectIdentifier.init))
            for case let child as NodeView in current where !wanted.contains(ObjectIdentifier(child)) && !pool.isParked(child) && !isLeaving(child) && !modals.retainsRemovedView(child) { child.removeFromSuperview() }
        }
        // In order, below anything else in the container (a scroll
        // view's indicators): inserting a subview at an index moves
        // it when it is already there. One already there stays.
        for child in want where child.superview !== container && navigation.lifted?.holds(child, under: parent) != true { placedAnew.append(child.id) }
        let heldByArrangement: (NodeView) -> Bool = { node in
            #if os(iOS)
            if #available(iOS 27.1, *) { return self.arrangements.owns(node, under: parent) }
            #endif
            return false
        }
        let contained = NodeView.keepingGhosts(want.filter { !fixedOverlay.isLifted($0) && !heldByArrangement($0) && !navigation.ownsContainment(of: $0, under: parent) && !menus.lifted($0) && !flightHost.isFlying($0) && navigation.lifted?.holds($0, under: parent) != true }, in: container)
        // Keep paragraph coverage below authored children when UIKit owns its view
        let text = parent.textView
        if let text, text.superview === container, container.subviews.first !== text {
            container.sendSubviewToBack(text)
            parent.insertBoxSublayer(text.layer)
        }
        current = container.subviews
        let offset = current.firstIndex(where: { $0 === text }).map { $0 + 1 } ?? 0
        for (rank, child) in contained.enumerated() {
            let i = rank + offset
            if i < current.count && current[i] === child { continue }
            // A pooled row already here comes forward from past the rows in place.
            let wasHere = child.superview === container
            let was = wasHere && i < current.count ? current[i...].firstIndex { $0 === child } : nil
            if wasHere {
                container.insertSubview(child, at: i)
                if let was { current.remove(at: was); current.insert(child, at: i) } else { current = container.subviews }
            } else {
                child.movingRoute(into: container) { container.insertSubview(child, at: i) }
                current.insert(child, at: i); regrid(child)
            }
        }
        flats.mounted(parent.id)
        if parent === navigation.container { navigation.placeOwner() }
    }

    /// The views a batch touched and every view above them, as the batch
    /// left the hierarchy: what a pass reading a subtree must revisit.
    private func touchedAndAbove(_ ids: [UInt32]) -> Set<UInt32> {
        var seen = Set<UInt32>()
        for id in ids {
            var view: UIView? = views[id]
            while let current = view {
                if let node = current as? NodeView, !seen.insert(node.id).inserted { break }
                view = layoutParent(of: current)
            }
        }
        return seen
    }

    /// A frame, content box or scene, in a batch or after one (a flight
    /// landing, FlightsIOS.swift; a route's edge moving, EdgeFramesIOS.swift).
    package func applyGeometry(_ op: BatchOp) {
        // Outside a batch, only the carried rows this op must read at home go back, by a batch's
        // rule: a box moved under a carried row is placed in its cell (`cellFrame`), and the
        // projections remount on the next turn. Every row sent home showed its cell empty and the
        // list's hidden sections over it for a frame, each time a sheet's bar moved its edge.
        if !applying {
            groupedLists?.prepare([op])
            requestProjectionSync()
        }
        let id = op.id
        guard let v = views[id] else { return }
        if op.op == .frame || op.op == .fieldContent { geometryApplied.append(id) }
        switch op.op {
        case .frame:
            applyFrame(v, CGRect(x: op.x, y: op.y, width: op.w, height: op.h))
        case .content:
            v.content = CGSize(width: op.w, height: op.h)
            v.contentOrigin = CGPoint(x: op.x, y: op.y)
            v.fitContentHeight = op.fitHeight.map { CGFloat($0) }
            v.fitScroll()
            if v.props["navigationDetent"] != nil { modals.contentChanged(v) }
        case .fieldContent: applyContentGeometry(v, op)
        // A scene is laid out in its content box (its `viewBox` scaled to it)
        case .svg: v.hasSvgScene = true; svg?.scene(id, op.payload, layer: v.layer, dark: v.drawsDark, clock: session?.clock, limit: v.style["dynamic_range_limit"]?.string, tint: v.viewTint)
        default: break
        }
    }

    /// The page's canvas colour — behind the document and into the safe
    /// areas the layout keeps out of — is the first root's background, as a
    /// view controller's view carries its own under the status bar and the
    /// home indicator; `systemBackground` when it sets none (LLP 1115 D2).
    var onCanvasColor: ((UIColor) -> Void)?
    /// The head's title (LLP 1048.003 D1), for the app adapter that owns the scene; an embedded view never claims it.
    private(set) var title: String?
    var onTitle: ((String?) -> Void)?
    #if os(iOS)
    package lazy var textSelection: any TextSelecting = TextSelectionLink.make?(self) ?? NoTextSelection() // `user-select: text` (LLP 1115.000 D11.6)
    /// The status bar's resolved style (LLP 1105), the controllers' `preferredStatusBarUpdateAnimation`, and who is told of a change.
    package var statusBar = StatusBarChoice(), statusBarUpdateAnimation = UIStatusBarAnimation.none
    var onStatusBar: ((StatusBarChoice) -> Void)?
    var statusBarNoted = Set<String>()
    #endif
    /// The session's orientation lock (LLP 1133.029 D5, `OrientationLock.swift`).
    package var orientationLock = OrientationLock()
    func headTitle(_ title: String?) {
        guard title != self.title else { return }
        self.title = title
        onTitle?(title)
    }
    struct CanvasKey: Equatable { let root: ObjectIdentifier?; let channels: [Double]?; var theme = ThemeRoles.generation }
    var canvasKey: CanvasKey?
    func paintCanvas() {
        // The root's colour, resolved and compared only when what it is made
        // of changes: every batch asked UIKit for a colour it then compared.
        let first = root.subviews.first as? NodeView
        let key = CanvasKey(root: first.map(ObjectIdentifier.init), channels: first?.textChannels("background_color"))
        guard key != canvasKey else { return }
        canvasKey = key
        // A root without a background shows the platform's (LLP 1115 D2).
        let color = first?.color("background_color", .platformBackground(in: root)) ?? .platformBackground(in: root)
        if viewport.backgroundColor != color { viewport.backgroundColor = color; onCanvasColor?(color) }
    }
    /// An op touched a node (LLP 1014 D4 a): every canvas it is painted
    /// through captures again at the end of the batch — the canvas above it, and itself for its own `children` op.
    func touched(_ id: UInt32, children: Bool = false, textChanged: Bool = false, boxChanged: Bool = true) {
        // A filtered box draws again when it or anything in it changes, a flat leaf (a layer in its parent's view) included.
        if let boxFilters, !boxFilters.isEmpty, let v = views[id] ?? flats.parent(of: id).flatMap({ views[$0] }) { boxFilters.touched(v) }
        guard let start = views[id] else { return }
        var paragraph: NodeView? = start
        while let node = paragraph, node.kind == "text" {
            if textChanged || children { node.invalidateText() }
            if boxChanged || node.hasContentTransition || !node.canRasterText { node.setNeedsDisplay() }
            paragraph = node.superview as? NodeView
        }
        if children, start.overlay != nil { start.needsCapture = true }
        if let c = start.paragraphOwner.canvasAbove { c.needsCapture = true }
    }
}
extension CGRect {
    /// The rect inside the given edges (never negative in size).
    func insetBy(left: CGFloat, top: CGFloat, right: CGFloat, bottom: CGFloat) -> CGRect {
        CGRect(x: minX + left, y: minY + top, width: max(0, width - left - right), height: max(0, height - top - bottom))
    }
}

extension Presenter {
    /// The view a view is under in the authored tree, where UIKit holds it elsewhere: a dialog's sheet, a lifted
    /// popover, a route (any, presented or pushed) and a grouped list's carried row to their authored parent; else its superview
    package func authoredParent(of view: UIView) -> UIView? {
        if let node = view as? NodeView {
            if let p = dialogs.authoredParent(of: node) { return p }
            if navigation.routeSurfaces[node.id]?.node === node, let p = navigation.logicalParent(of: node) ?? navigation.container { return p }
        }
        return menus.logicalParent(of: view) ?? groupedLists?.logicalParent(of: view) ?? navigation.lifted?.parent(of: view) ?? view.superview
    }
}

extension NodeView {
    /// The node and its authored ancestors, including those UIKit holds in another container.
    package var authoredLine: some Sequence<NodeView> {
        sequence(first: self as UIView, next: { [weak presenter] in presenter?.authoredParent(of: $0) ?? $0.superview })
            .lazy.compactMap { $0 as? NodeView }
    }

    /// `aria-hidden` on the node or above it in the authored tree, which UIKit does not see
    /// past a node it holds in another container (a bar's item, a painted popover).
    package var authoredAriaHidden: Bool { authoredLine.contains { $0.props["accessibilityElementsHidden"] == "true" } }
}
#endif
