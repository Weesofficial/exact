// The view that presents a session on UIKit (LLP 1031 D1, D3): an ordinary
// UIView the containing app places. Its bounds are the session's viewport
// — the safe area of its own container, or the whole of it when the first
// root says `viewport-fit="cover"`, the safe-area insets then going to the
// kernel for its `env()` lengths (LLP 1008 §9). Native routes avoid their
// own keyboard inside that viewport; an ordinary page resizes or insets it.
// The plan boots at the first layout that has a size and follows every later size
// (a rotation, a split) and every change of the insets. Bounded
// containment: the session's page scrolls inside this view exactly as the
// standalone host's does.
#if os(iOS) || os(tvOS)
import UIKit

/// The catalogue's components, emitted by host/apple/assets.mjs so the host
/// need not load Assets.car before UIApplicationMain.
public let launchScreenColor = LaunchScreenColor.make(Bundle.main.object(forInfoDictionaryKey: "ExactLaunchColor"))

enum LaunchScreenColor {
    /// `light` and, where it differs, `dark`: each sRGB components, or Display
    /// P3 ones under `display-p3`.
    static func make(_ value: Any?) -> UIColor? {
        let halves = value as? [String: Any]
        func color(_ half: Any?) -> UIColor? {
            let p3 = (half as? [String: [NSNumber]])?["display-p3"]
            guard let rgba = p3 ?? half as? [NSNumber], rgba.count == 4,
                  let space = CGColorSpace(name: p3 == nil ? CGColorSpace.sRGB : CGColorSpace.displayP3),
                  let color = CGColor(colorSpace: space, components: rgba.map { CGFloat($0.doubleValue) }) else { return nil }
            return UIColor(cgColor: color)
        }
        guard let light = color(halves?["light"]) else { return nil }
        guard let dark = color(halves?["dark"]) else { return light }
        return UIColor { $0.userInterfaceStyle == .dark ? dark : light }
    }
}

public final class ExactView: UIView {
    public let session: ExactSession
    /// A fit or a layout this view has queued for the main queue
    private(set) var fitPending = false
    /// A fit owed when the presenter finishes applying its batch
    private var fitAfterBatch = false
    private var fitting = false
    /// The canvas's colour, which this view shows wherever the viewport does
    /// not reach (`paintUnderKeys`).
    private var canvas: UIColor?
    private var lastSize = CGSize.zero
    private var lastInsets = UIEdgeInsets.zero
    /// Whether the runner already received the scene geometry for this boot.
    private var primedGeometry = false
    /// The layout regions last told (LLP 1123 D10); `nil` until a booted
    /// runner has them.
    private var lastRegions: [CGFloat]?
    private var lastFold = ViewportFold.flat
    private var lastScreen: CGSize?
    /// The keyboard's overlap last told (`exactViewport().keyboardHeight`).
    private var lastKeyboard: CGFloat = 0
    /// The window's aspect-fit guide the first root claims, and its rectangle as last told (LLP 1123 D16).
    private let aspectFit = AspectFitIOS()
    private var lastAspectFit: CGRect?
    /// What the keys cover of the page, whatever is presented over it
    /// (`fitKeyboard`); `presenter.keyboardInset` is what avoidance takes.
    package private(set) var keyboardCovers: CGFloat = 0
    /// The bounds' size the last fit read.
    private var fittedSize = CGSize.zero
    /// The hinge's last status from `UIHingeInteraction` (1 closed, 2
    /// partially open, 3 fully open; nil before it reports or without a
    /// hinge), and how many layouts have re-read the division regions since
    /// it last changed while they disagreed with it (LLP 1078 D5).
    private var hingeStatus: Int?
    #if targetEnvironment(simulator) && EXACT_AGENT
    private(set) var simulatorHingeAngle: CGFloat?
    #endif
    private var regionRereads = 0
    /// The hinge change whose regions the fit has yet to settle, which the owners' telling then ends.
    private var hingeAct: PersonAct?
    private static let regionRereadLimit = 5
    private var lastDisplayScale: CGFloat = 0
    private var keyboardProbe: UIView?
    var hasKeyboardGuide: Bool { keyboardProbe != nil }
    /// What this view adds beside the viewport, for `layout agree` (LLP 1080.001 D3).
    var inspectionOwned: [UIView] { (keyboardProbe.map { [$0] } ?? []) + [session.presenter.fixedOverlay.viewportHolder] }
    private var editingObservers: [NSObjectProtocol] = []
    private var sceneGeometry: NSKeyValueObservation?
    private var sceneObservers: [NSObjectProtocol] = []
    /// The appearance traits `reportScheme` last told the session.
    private var reportedTraits: (UIUserInterfaceStyle, CGFloat, UIAccessibilityContrast)?
    /// The adapter's hook for the first root's `viewport-fit` and its
    /// canvas colour (the window's background under the safe areas is the
    /// window's business).
    public var onViewportFit: (() -> Void)?
    /// Whether the standalone adapter mounted this view across its window, which only lets its first
    /// root claim the window's aspect-fit guide (LLP 1123 D16); an app that embeds a session leaves it off.
    public var standaloneWindow = false
    public var onCanvasColor: ((UIColor) -> Void)?
    /// The adapter's hook for the head's title (LLP 1048.003 D1): the scene
    /// title is the app's to set. It hears the current title when set.
    public var onTitle: ((String?) -> Void)? { didSet { onTitle?(session.presenter.title) } }
    #if os(iOS)
    /// The status bar's style the app declared (LLP 1105), for the
    /// controller that hosts this view to return from
    /// `preferredStatusBarStyle`; whether the system bars give way, for
    /// `prefersStatusBarHidden` and `prefersHomeIndicatorAutoHidden`, and how
    /// that change animates, for `preferredStatusBarUpdateAnimation`; and the
    /// hook that says any changed, called inside the change's animation (a
    /// fade, when the app asks for one) and with the current style when set:
    /// call `setNeedsStatusBarAppearanceUpdate` and
    /// `setNeedsUpdateOfHomeIndicatorAutoHidden`.
    public var statusBarStyle: UIStatusBarStyle { session.presenter.statusBar.style }
    public var systemBarsHidden: Bool { session.presenter.statusBar.hidden }
    public var statusBarUpdateAnimation: UIStatusBarAnimation { session.presenter.statusBarUpdateAnimation }
    public var onStatusBarStyle: ((UIStatusBarStyle) -> Void)? { didSet { onStatusBarStyle?(statusBarStyle) } }
    /// The session's orientation lock (LLP 1133.029 D5), for the controller
    /// that hosts this view to return from `supportedInterfaceOrientations`
    /// (nil: its own answer) and `prefersInterfaceOrientationLocked`. The
    /// presenter asks the window's controllers to read them again; a session
    /// that does not own its window (`hatchesOwnWindow`) asks for none.
    public var orientationMask: UIInterfaceOrientationMask? { session.presenter.orientationLock.supported }
    public var orientationLocked: Bool { session.presenter.orientationLock.locked }
    #endif

    public init(session: ExactSession) {
        self.session = session
        super.init(frame: .zero)
        // The launch screen's colour (the manifest's `background_color`) until the first
        // frame names the canvas; unset, the platform's (LLP 1115 D2).
        backgroundColor = launchScreenColor ?? .platformBackground(in: nil)
        canvas = backgroundColor
        addSubview(session.presenter.viewport)
        addSubview(session.presenter.documentMount)
        addSubview(session.presenter.fixedOverlay.viewportHolder)
        session.view = self
        session.presenter.onViewportFit = { [weak self] in self?.setNeedsLayout(); self?.onViewportFit?() }
        session.presenter.onCanvasColor = { [weak self] color in self?.canvas = color; self?.paintUnderKeys(); self?.onCanvasColor?(color) }
        session.presenter.onTitle = { [weak self] title in self?.onTitle?(title) }
        #if os(iOS)
        session.presenter.onStatusBar = { [weak self] choice in self?.onStatusBarStyle?(choice.style) }
        KeyboardWindow.watch() // before an editor in this view takes the keys (KeysCoverIOS.swift)
        #endif
        #if !os(tvOS)
        editingObservers = [UITextField.textDidBeginEditingNotification, UITextView.textDidBeginEditingNotification,
                            UITextField.textDidEndEditingNotification, UITextView.textDidEndEditingNotification].map { name in
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    // Reconcile after UIKit finishes handing focus to the next responder
                    self?.setNeedsLayout()
                }
            }
        }
        #endif
        // While the scene is in the background UIKit can size the primary
        // container for the other display (the iPhone Duo's inner one while
        // its cover shows), and nothing lays it out again on return:
        // `fitOwner` puts it back. An activation alone already does
        // (`PageFacts`). An appearance held in the background is told on return.
        sceneObservers = [UIScene.willEnterForegroundNotification, UIScene.didActivateNotification].map { name in
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] note in
                MainActor.assumeIsolated {
                    guard let self, let scene = note.object as? UIScene, scene === self.window?.windowScene else { return }
                    if name == UIScene.willEnterForegroundNotification { self.session.presenter.navigation.fitOwner() }
                    self.appearanceTraitsChanged()
                }
            }
        }
        session.presenter.observeKeyboard()
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self, UITraitLegibilityWeight.self, UITraitDisplayScale.self]) { (view: ExactView, _: UITraitCollection) in view.fitAheadOfLayout(); view.session.controlTextChanged() }
        registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitDisplayScale.self, UITraitAccessibilityContrast.self]) { (view: ExactView, _: UITraitCollection) in view.appearanceTraitsChanged() }
        // The tvOS SDK has no Swift UITraitDefinition for this trait. OS
        // suppression still applies to its layers without a re-decode (D9).
        #if os(iOS)
        if #available(iOS 26, *) {
            registerForTraitChanges([UITraitHDRHeadroomUsageLimit.self]) { (view: ExactView, _: UITraitCollection) in view.session.rasters?.displayChanged() }
        }
        #endif
        // A hinge moving from flat to a book angle changes the division
        // regions' `isActive` without changing any bounds; nothing else would
        // lay out again (LLP 1078 D5). The status is kept: the posture
        // follows it, and a layout whose regions disagree with it re-reads
        // them on the following frames (`fit`).
        ReservedRegions.observeHinge(on: self) { [weak self] status, angle in
            guard let self else { return }
            #if targetEnvironment(simulator) && EXACT_AGENT
            simulatorHingeAngle = angle.map { $0 * 180 / .pi }
            #endif
            session.presenter.hingeReported = true
            if status != nil { session.presenter.hasFold = true }
            if status != hingeStatus {
                // The person's hinge moving (LLP 1123 D6), not its first reading, whose sample is the fit that
                // settles the regions
                if hingeStatus != nil { session.nativeChange { act in session.releaseAct(self.hingeAct); self.hingeAct = act } }
                hingeStatus = status; regionRereads = 0
            }
            setNeedsLayout()
        }
    }

    /// UIKit can deliver any batch between resizing this view and laying it
    /// out. Resize the native container first: laying it out in the old frames
    /// can collapse a refreshing large title and strand its refresh inset.
    public override var frame: CGRect { didSet { resized() } }
    public override var bounds: CGRect { didSet { resized() } }

    /// UIKit's size transitions under way, counted once for each route told of one (`sizeTransitionBegins`)
    private var sizeTransitions = 0

    /// Whether the screen turned during a size transition, told as the last one under way ends
    private var orientationOwed = false

    /// UIKit's size transition (a fold, a rotation, a window resize) sets this view's frame before it changes the size
    /// classes, then lays the view out in the same call, where nothing else can run between the two. A fit at the frame
    /// would lay the app out for the old size classes: a split that UIKit collapsed for the new size expands and
    /// collapses again, and the fit in UIKit's layout runs a second time. So a transition leaves the fit to that
    /// layout, and the end of the last one under way fits whatever UIKit did not lay out.
    package func sizeTransitionBegins(_ coordinator: any UIViewControllerTransitionCoordinator) {
        sizeTransitions += 1
        let queued = coordinator.animate(alongsideTransition: nil) { [weak self] _ in
            guard let self else { return }
            sizeTransitions -= 1
            guard sizeTransitions == 0 else { return }
            fitAheadOfLayout()
            if orientationOwed { orientationOwed = false; session.tellPreferencesSoon() }
        }
        // Release the hold at once when UIKit queued nothing, since the completion then never runs
        if !queued { sizeTransitions -= 1 }
    }

    private func resized() {
        if sizeTransitions > 0 { setNeedsLayout() } else { fitAheadOfLayout() }
    }

    /// The screen turned (`screen.orientation`, LLP 1061 D4). A turn under a size transition, as a fold is, is told as
    /// the transition ends: told at once, its batch, which lays navigation out again, ran ahead of the transition's
    /// first frame whenever UIKit's next update came after it.
    func orientationChanged() {
        if sizeTransitions > 0 { orientationOwed = true } else { session.tellPreferencesSoon() }
    }

    private func fitAheadOfLayout() {
        guard !fitting, session.booted, window != nil,
              (session.presenter.navigation.primaryOwner ?? session.presenter.navigation.bootHolder) != nil, bounds.size != fittedSize else { return }
        fit()
        // Autoresizing may precede UIKit's safe-area update. The normal
        // layout still rereads insets and regions after its parent settles.
        setNeedsLayout()
    }

    /// Paint motion resolves `light-dark()` by this view's appearance (LLP 1062).
    /// A system appearance change reaches the view as a trait change too:
    /// `prefers-color-scheme` is told again (LLP 1069.000 D1), and the bars'
    /// drawn items are drawn again in it.
    private func reportScheme() {
        reportedTraits = (traitCollection.userInterfaceStyle, traitCollection.displayScale, traitCollection.accessibilityContrast)
        fitAheadOfLayout()
        session.scheme(dark: traitCollection.userInterfaceStyle == .dark)
        session.tellPreferences()
        session.natives.scopesChanged()
        session.presenter.navigation.appearanceChanged()
    }
    /// UIKit snapshots a backgrounded scene for the app switcher in both
    /// appearances, flipping `userInterfaceStyle` and back, and each report
    /// lays the app out again on main: the background holds the report, and
    /// the return tells what differs from the last one.
    private func appearanceTraitsChanged() {
        if window?.windowScene?.activationState == .background { return }
        if let told = reportedTraits, told == (traitCollection.userInterfaceStyle, traitCollection.displayScale, traitCollection.accessibilityContrast) { return }
        reportScheme()
        setNeedsLayout()
    }
    /// An app or window tint changed: `AccentColor` is reported again (LLP 1095 D9).
    public override func tintColorDidChange() { super.tintColorDidChange(); fitAheadOfLayout(); session.reportColors() }

    required init?(coder: NSCoder) { nil }

    /// The session ended: its claim on the window's guide ends with it (LLP 1123 D16), its view or not still mounted.
    func sessionEnded() {
        aspectFit.release()
        lastAspectFit = nil
    }

    deinit {
        (editingObservers + sceneObservers).forEach(NotificationCenter.default.removeObserver)
    }

    /// A zero-size dependent makes UIKit lay this view out as its keyboard
    /// guide moves: frame notifications alone omit interactive drag frames.
    /// It comes with the first keyboard, not before: a constraint anywhere in
    /// the window gives the window a layout engine, and every view added
    /// after joins it (`_switchToLayoutEngine:`), which a list pays for each
    /// view of each row it builds. No node view uses a constraint. The window's
    /// own keyboard sampler comes after it (`KeyboardSampleIOS`), so this probe's
    /// constraint is still the one whose layout lays the view out at once.
    #if !os(tvOS)
    func installKeyboardProbe() {
        defer { if let window { KeyboardSampleIOS.install(in: window) } }
        guard keyboardProbe == nil else { return }
        keyboardLayoutGuide.usesBottomSafeArea = false
        let probe = UIView()
        keyboardProbe = probe
        probe.isHidden = true
        probe.translatesAutoresizingMaskIntoConstraints = false
        addSubview(probe)
        NSLayoutConstraint.activate([
            probe.topAnchor.constraint(equalTo: keyboardLayoutGuide.topAnchor),
            probe.leadingAnchor.constraint(equalTo: leadingAnchor),
            probe.widthAnchor.constraint(equalToConstant: 0),
            probe.heightAnchor.constraint(equalToConstant: 0),
        ])
    }
    #endif

    /// The first root's `viewport-fit` prop (`"cover"` or nothing).
    public var viewportFit: String? { session.presenter.viewportFit }

    public override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        #if os(iOS)
        // A touch starts under the real owner, so its scroll cannot span the boot transfer.
        if session.presenter.navigation.bootHolder != nil, event?.type == .touches { session.presenter.navigation.finishBootOwner() }
        #endif
        return super.hitTest(point, with: event)
    }

    public override func layoutSubviews() {
        super.layoutSubviews()
        fit()
    }

    #if os(iOS)
    // aria-keyshortcuts as key commands (ShortcutsIOS, gallery F18).
    // Shortcut focus is not text entry. UIKit may reload a menu's previous
    // responder's input views; an explicit empty view prevents its default
    // software keyboard while preserving the hardware-key responder chain.
    // Input views are inherited up that chain: return nil when a text field
    // owns focus, so it still receives the system keyboard.
    private lazy var shortcutInputView = UIView(frame: .zero)
    public override var inputView: UIView? { isFirstResponder ? shortcutInputView : nil }
    public override var canBecomeFirstResponder: Bool { session.presenter.needsKeyboardFocus && !session.presenter.menus.focus.suspended }
    public override var keyCommands: [UIKeyCommand]? { session.presenter.shortcutCommands(#selector(exactShortcut(_:))) }
    @objc private func exactShortcut(_ command: UIKeyCommand) { session.presenter.performShortcut(command) }
    // This view holds the focus while nothing else does: a hardware key that
    // no shortcut took reaches the first root's `keycapture`, `key` and
    // `keyup` handlers, and ⌘X, ⌘C and ⌘V its `cut`, `copy` and `paste`,
    // as the DOM's `window` listeners hear them at `<body>` (`keyRoot`).
    public override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if isFirstResponder, let key = presses.first?.key, let root = session.presenter.keyRoot, root.hardwareKey(key, down: true) { return }
        super.pressesBegan(presses, with: event)
    }
    public override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        if isFirstResponder, let key = presses.first?.key, let root = session.presenter.keyRoot { _ = root.hardwareKey(key, down: false) }
        super.pressesEnded(presses, with: event)
    }
    private func rootHearer(_ action: Selector) -> NodeView? {
        guard isFirstResponder, let root = session.presenter.keyRoot, root.clipboardHearer(action)?.node === root else { return nil }
        return root
    }
    public override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if [#selector(copy(_:)), #selector(cut(_:)), #selector(paste(_:))].contains(action) { return rootHearer(action) != nil }
        return super.canPerformAction(action, withSender: sender)
    }
    public override func copy(_ sender: Any?) { rootHearer(#selector(copy(_:)))?.clipboard(#selector(copy(_:))) }
    public override func cut(_ sender: Any?) { rootHearer(#selector(cut(_:)))?.clipboard(#selector(cut(_:))) }
    public override func paste(_ sender: Any?) { rootHearer(#selector(paste(_:)))?.clipboard(#selector(paste(_:))) }
    #endif

    private var finishScreenMove: (() -> Void)?
    private var disappearingOwner: UIViewController?
    private var unmountAfterAppearance = false

    public override func willMove(toSuperview newSuperview: UIView?) {
        if let newSuperview, superview != nil, let window, newSuperview.window === window {
            finishScreenMove = session.natives.prepareScreenMove(self, into: newSuperview)
        }
        super.willMove(toSuperview: newSuperview)
    }

    public override func didMoveToSuperview() {
        super.didMoveToSuperview()
        let finish = finishScreenMove
        finishScreenMove = nil
        finish?()
    }

    public override func willMove(toWindow newWindow: UIWindow?) {
        // Unmount retires the navigation hierarchy before UIKit's next turn. Finish
        // its disappearance while the visible route still contains its children.
        if newWindow == nil, window != nil, session.natives.hasScreens {
            if let owner = session.presenter.navigation.primaryOwner, owner.viewIfLoaded?.window != nil {
                // A pop may already have removed the embedding controller from the
                // window's controller hierarchy. UIKit finishes that disappearance.
                var host = owner
                while let parent = host.parent ?? host.presentingViewController { host = parent }
                unmountAfterAppearance = host !== window?.rootViewController || owner.transitionCoordinator != nil
                if !unmountAfterAppearance {
                    disappearingOwner = owner
                    owner.beginAppearanceTransition(false, animated: false)
                }
            } else {
                session.natives.setScreensMounted(false, in: self)
            }
        }
        // Child didMoveToWindow callbacks can retry focus before our own
        // didMoveToWindow. Wait until their native owners have been installed.
        if newWindow != nil {
            if unmountAfterAppearance {
                unmountAfterAppearance = false
                session.presenter.navigation.unmounted()
            }
            session.presenter.navigation.willMount()
        }
        if newWindow !== window {
            session.natives.windowLeaving(window) // its window hatch ends while the window is there
        }
        super.willMove(toWindow: newWindow)
    }

    public override func didMoveToWindow() {
        super.didMoveToWindow()
        // Out of its window, the claim on that window's guide ends; the next fit tells the root
        if window == nil { aspectFit.release() }
        let owner = disappearingOwner
        disappearingOwner = nil
        owner?.endAppearanceTransition()
        ExactApp.shared.refreshDevPills() // in the window it joined, or another's (DevPill.swift)
        // The window it joined takes the accent; one it left has its own back
        session.presenter.accent.apply()
        if window != nil { reportScheme(); session.presenter.revealWindowChanged() }
        #if os(iOS)
        sceneGeometry = window?.windowScene?.observe(\.effectiveGeometry, options: [.initial, .old, .new]) { [weak self] _, change in
            guard change.oldValue?.interfaceOrientation != change.newValue?.interfaceOrientation else { return }
            DispatchQueue.main.async { [weak self] in self?.orientationChanged() }
        }
        if window != nil { session.presenter.resolveOrientationLock() } // a lock told before there was a window
        session.presenter.dragIn?.sync() // a drag is heard through the window it joined, and none it left
        #endif
        session.tellPage() // `hasFocus` is this window's scene's
        session.natives.scopesChanged()
        session.rasters?.setPaused(window == nil)
        session.canvases.refreshLifecycle()
        if window == nil {
            session.presenter.menus.unmounted()
            session.presenter.modals.unmounted()
            if unmountAfterAppearance {
                DispatchQueue.main.async { [weak self] in
                    guard let self, unmountAfterAppearance, window == nil else { return }
                    unmountAfterAppearance = false
                    if session.state != .destroyed { session.presenter.navigation.unmounted() }
                }
            } else { session.presenter.navigation.unmounted() }
            if session.state != .destroyed { _ = fitKeyboard(in: session.presenter.pageFrame) }
        } else {
            // Install native ownership after UIKit finishes attaching this
            // view. A retained session may return under a different controller.
            DispatchQueue.main.async { [weak self] in
                guard let self, window != nil, session.state != .destroyed else { return }
                #if !os(tvOS)
                if session.presenter.hasKeyboardEditor || session.presenter.keyboardEndFrame != nil { installKeyboardProbe() }
                #endif
                fit()
                session.presenter.navigation.mounted()
                session.natives.setScreensMounted(true, in: self)
                session.presenter.syncAccessibility()
                #if os(iOS)
                // Nothing focused (autofocus has run): this view holds the
                // focus, so a hardware keyboard's shortcuts are heard (ShortcutsIOS).
                syncKeyboardFocus()
                #endif
            }
        }
        // Mounted and visible participate in frame demand (D3): an unmounted
        // view wants no frames; a mounted one asks again.
        session.frames.run(window != nil && session.frames.hasWork)
    }

    /// The viewport's bands past the page's area (LLP 1130 D1); the document
    /// moves inside them and keeps its offset, as the area does.
    private func setPageMargins(_ margins: UIEdgeInsets) {
        let presenter = session.presenter
        guard presenter.pageMargins != margins else { return }
        presenter.pageMargins = margins
        presenter.fitDocument()
        presenter.reachPageEdges()
    }

    /// Keep the simulated fold in window coordinates so keyboard dismissal
    /// restores its full segments (`prefer`, LLP 1078 D7)
    private(set) var agentFold: ViewportFold?

    /// Apply the simulated fold under the current keyboard, retaining the
    /// previous fold if the kernel refuses it
    func prefer(_ fold: ViewportFold) -> String? {
        let was = (agentFold, lastFold)
        (agentFold, lastFold) = (fold, underKeyboard(fold, size: lastSize))
        guard let refused = session.segments(lastFold) else { return nil }
        (agentFold, lastFold) = was
        return refused
    }

    /// The agent's explicit viewport size (`--size`), shared with web/macOS/Linux
    package static var agentSize: CGSize? = {
        let env = ExactEnv.environment
        guard env["EXACT_AGENT"] == "1", let width = Double(env["EXACT_WINDOW_WIDTH"] ?? ""),
              let height = Double(env["EXACT_WINDOW_HEIGHT"] ?? ""),
              width.isFinite, height.isFinite, width > 0, height > 0 else { return nil }
        return CGSize(width: width, height: height)
    }()

    /// Native routes keep the window's division regions. An ordinary page clips
    /// them to its layout viewport, or only the last row under visual resizing.
    private func underKeyboard(_ fold: ViewportFold, size: CGSize) -> ViewportFold {
        if session.presenter.navigation.wantsWholeView { return fold }
        let presenter = session.presenter
        let visual = !["resizes-content", "overlays-content"].contains(presenter.keyboardPolicy)
        return fold.ending(at: visual ? CGSize(width: size.width, height: size.height - presenter.keyboardInset) : size, lastRow: visual)
    }

    /// Read the session guide at layout. Sheets read their own guide in OwnerBlocks.
    private func fitKeyboard(in frame: CGRect) -> (top: CGFloat?, changed: Bool) {
        let presenter = session.presenter
        let oldTop = presenter.keyboardTop, oldOverlap = presenter.keyboardInset
        #if !os(tvOS)
        if presenter.hasKeyboardEditor { installKeyboardProbe() }
        #endif
        let top = presenter.keyboardGuideTop(in: self)
        presenter.keyboardTop = top.map { convert(CGPoint(x: 0, y: $0), to: window).y }
        // What the keys cover of the page, whatever is presented over it: the
        // fact (`exactViewport().keyboardHeight`, LLP 1039 D9). Avoidance leaves
        // the page alone while a dialog sheet, which ends at the keys itself, is up.
        let covered = top.map { min(max(0, frame.maxY - max($0, frame.minY)), frame.height) } ?? 0
        keyboardCovers = covered
        let overlap = presenter.dialogs.top == nil ? covered : 0
        presenter.setKeyboardInset(overlap)
        presenter.keyboardToolbars.ride(overlap: overlap)
        if top == nil { presenter.pinnedRoom.release() }
        return (top, oldTop != presenter.keyboardTop || oldOverlap != presenter.keyboardInset)
    }

    /// Fit the session to its safe area and derive keyboard avoidance from its guide.
    /// Native containers stay full size; their editing route owns avoidance.
    /// An ordinary page resizes its viewport or insets its content.
    package func fit(boot: Bool = true) {
        guard !fitting else {
            // A keyboard-guide change can lay this view out synchronously.
            // Marking it dirty in that layout would keep UIKit in the same pass.
            if !fitPending {
                fitPending = true
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    fitPending = false
                    setNeedsLayout()
                }
            }
            return
        }
        fitting = true
        defer { fitting = false }
        fitSession(boot: boot)
    }

    private func fitSession(boot: Bool = true) {
        guard session.state != .destroyed else { return }
        let presenter = session.presenter
        // A native callback served for the owner cannot resize the runtime
        // yet. Keep the latest geometry pending until that callback returns;
        // nor can a restart's reset (a keyboard it ends). While a restart holds
        // the runtime (its own reset or another session's), the fit is owed,
        // the last-told geometry untouched: ResetGate replays it after the batch.
        if session.runtime.holds("view(_:)") { return }
        if Owner.shared.isServingMain || presenter.resetting {
            if !fitPending {
                fitPending = true
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    self.fitPending = false
                    guard self.session.state != .destroyed else { return }
                    self.fit()
                }
            }
            return
        }
        if presenter.applying {
            // Fit the latest geometry at the batch's end even with a layout queued for the next turn
            if !fitAfterBatch {
                fitAfterBatch = true
                presenter.afterBatch { [weak self] in
                    guard let self else { return }
                    fitAfterBatch = false
                    fit()
                }
            }
            return
        }
        guard bounds.width > 0, bounds.height > 0 else { return }
        #if os(iOS)
        // A launch resize (including rotation) uses the native owner for the new geometry.
        if fittedSize != .zero, bounds.size != fittedSize, presenter.navigation.bootHolder != nil { presenter.navigation.finishBootOwner() }
        #endif
        fittedSize = bounds.size
        // @ref LLP 1123 D1 — the document is the session view's; a
        // presentation lays its routes out in their own blocks (D2)
        let safe = safeAreaInsets
        let cover = presenter.viewportFit == "cover" || (!session.booted && session.launchCoversViewport)
        // A native primary container takes the whole view, its bars shown
        // or not, as UIKit's do: a bar's material reaches under the status
        // bar. Its routes keep their content inside its safe area through
        // covers (LLP 1075.003 §3.5); `env()` stays what the page authored.
        // The agent's explicit size is drawn inside the safe area, where nothing of the device's overlaps the page.
        let explicit = Self.agentSize
        let whole = explicit == nil && (cover || presenter.navigation.wantsWholeView)
        var frame = whole ? bounds : bounds.inset(by: safe)
        var insets = whole && cover ? safe : .zero
        let keyboard = fitKeyboard(in: frame)
        if presenter.keyboardPolicy == "resizes-content", !presenter.navigation.wantsWholeView,
           let top = keyboard.top, top < frame.maxY, presenter.dialogs.top == nil {
            frame.size.height = max(0, top - frame.minY)
            insets.bottom = 0
        }
        guard frame.width > 0, frame.height > 0 else { return }
        presenter.owners.beginViewChange()
        defer { presenter.owners.endViewChange() }
        // A page with no container keeps its area (`frame`) and is drawn in a
        // viewport that takes the whole view, past the status bar and the
        // home indicator, which its content scrolls under (LLP 1130 D1); not
        // past keys that end the area (`resizes-content`), nor on tvOS,
        // whose safe area is the overscan margin.
        var physical = frame
        #if os(iOS)
        if !whole {
            let bottom = frame.maxY < bounds.inset(by: safe).maxY - 0.5 ? frame.maxY : bounds.maxY
            physical = CGRect(x: bounds.minX, y: bounds.minY, width: bounds.width, height: bottom - bounds.minY)
        }
        #endif
        #if os(iOS)
        if physical.maxY < bounds.maxY {
            physical.size.height += min(presenter.keyboardAccessoryHeight, bounds.maxY - physical.maxY)
        }
        #endif
        var size = frame.size // the page's area, whatever the viewport's frame
        // LLP 1075.003 §9.11: the window, the document's frame before the
        // keyboard trims it, which the viewport units and the segments' count,
        // tops and lefts read
        let screenFrame = whole ? bounds : bounds.inset(by: safe)
        var screen: CGSize? = screenFrame.size
        // Fit the explicit size's logical points into the device window; hit
        // testing and captures still use the viewport's own coordinate system.
        var regions: [CGFloat]? = nil
        // Where the window the kernel lays out in is drawn, which the fold is read against
        var drawn = screenFrame
        if let explicit {
            size = explicit
            screen = size
            let scale = min(frame.width / size.width, frame.height / size.height)
            presenter.viewport.transform = CGAffineTransform(scaleX: scale, y: scale)
            presenter.viewport.bounds = CGRect(origin: .zero, size: size)
            presenter.viewport.center = CGPoint(x: frame.midX, y: frame.midY)
            drawn = presenter.viewport.frame
            setPageMargins(.zero)
        } else {
            presenter.viewport.transform = .identity
            if presenter.viewport.frame != physical { presenter.viewport.frame = physical }
            setPageMargins(UIEdgeInsets(top: frame.minY - physical.minY, left: frame.minX - physical.minX,
                                        bottom: physical.maxY - frame.maxY, right: physical.maxX - frame.maxX))
            // UIKit's layout regions from the viewport (LLP 1123 D10), or,
            // without `cover`, from its safe area, as `env()` is zero then
            // even where a native container takes the whole view; none under
            // the agent's explicit size, where the insets are zero too
            regions = LayoutRegionsIOS.insets(of: self, viewport: cover ? frame : frame.intersection(bounds.inset(by: safe)))
        }
        presenter.placeDocumentMount()
        // Establish UIKit's containing bounds before sampling route blocks, except while UIKit moves a split's columns
        // (a fold collapsing it, in UIKit's rotation): it lays them out itself, and laying their bars out here can
        // assert. The routes report their blocks as that layout runs (`viewDidLayoutSubviews`).
        if let owner = presenter.navigation.primaryOwner ?? presenter.navigation.bootHolder {
            presenter.navigation.fitOwner()
            if !presenter.navigation.columnsLayoutHeld { owner.view.layoutIfNeeded() }
        }
        guard size.width > 0, size.height > 0 else { return }
        // The fold (LLP 1078 D5): the container's active division regions,
        // converted into the viewport's space, split it into segments; the
        // posture is folded while any is active or the hinge says it is
        // partially open. Below 27.1 there are none.
        let bent = hingeStatus == 2
        // The window's, not a sheet's (LLP 1075.003 §9.11), or the agent's
        // on a device with none, under the keyboard.
        let fold = Self.fold(of: self, viewport: drawn, size: screen ?? size, hingeBent: bent)
        if fold.hasFold { presenter.hasFold = true }
        // Discard an override accepted before UIKit first reported the hardware fold
        if presenter.hasFold { agentFold = nil }
        let segments = underKeyboard(agentFold ?? fold.fold, size: size)
        // The regions can trail the hinge's update by a frame (the handler
        // runs before UIKit flips `isActive`), so a reading that disagrees
        // with the hinge is taken again on the next frames, a bounded number
        // of times per hinge change: a scene whose regions are never
        // reported (seen on the 27.1 simulator) keeps the hinge's posture and
        // stops asking.
        if ReservedRegions.available, hingeStatus != nil, bent != (fold.activeDivisions > 0), regionRereads < Self.regionRereadLimit {
            regionRereads += 1
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in self?.setNeedsLayout() }
        } else if let act = hingeAct {
            // The regions agree with the hinge, or the rereads have run out and the hinge's posture stands
            hingeAct = nil
            presenter.owners.awaitSample(act)
        }
        if !session.booted {
            fitDisplay()
            // A refused boot is terminal (LLP 1031 D8): the session says why
            // in `bootError`, and a layout does not ask again.
            if case .failed = session.state { return }
            lastSize = size
            lastScreen = screen
            lastInsets = insets
            presenter.insets = insets
            lastRegions = regions ?? []
            presenter.regions = regions
            lastFold = segments
            presenter.fold = segments
            // The boot lays out with these, a refused plan's fallback with
            // what its own fit primes again.
            let geometry = Runtime.ViewChange(screen: .some(screen),
                                              insets: (insets.top, insets.right, insets.bottom, insets.left),
                                              regions: .some(regions))
            primedGeometry = session.primeView(geometry, fold: segments, displayScale: PageFacts.displayScale(self))
            guard boot else { return }
            // The session keeps the budget of geometry corrections where its window marks the person's acts
            // (LLP 1123 D6, `WindowActs`): not under the agent, whose input is none of the person's, nor in an
            // embedder's own window, nor on tvOS, whose window marks none yet
            #if os(iOS)
            session.runtime.setMarksInputs(window is ExactWindow && !ExactEnv.agentMode)
            #endif
            session.boot(size: size, fallbackSize: {
                // Refusal can change the root policy before the bake settles.
                self.fitSession(boot: false)
                return self.lastSize
            })
            // The first batch made the roots: one that covers the screen is
            // framed to it now, before anything is drawn. A refused boot made
            // none, and fitting it again would boot again, without end.
            if session.booted { fitSession() }
            return
        }
        // The window's size, the insets, the regions and the viewport in one
        // batch: after a boot under a tab bar all four change at once.
        var change = Runtime.ViewChange()
        if screen != lastScreen {
            lastScreen = screen
            change.screen = .some(screen)
        }
        if insets != lastInsets {
            lastInsets = insets
            presenter.insets = insets
            change.insets = (insets.top, insets.right, insets.bottom, insets.left)
        }
        if regions ?? [] != lastRegions {
            lastRegions = regions ?? []
            presenter.regions = regions
            change.regions = .some(regions)
        }
        let resized = size != lastSize
        if resized { lastSize = size; change.size = size }
        // LLP 1039 D9: what the keys cover, a dialog sheet's editor's too.
        if keyboardCovers != lastKeyboard {
            lastKeyboard = keyboardCovers
            change.keyboard = lastKeyboard
        }
        // Rects that change on the same grid (a keyboard ending the
        // segments, a resize) are told with the viewport, in its one layout;
        // a new posture or grid goes through `segments`. The kernel refuses
        // only rects off its grid, which this one, `lastFold`'s, never is.
        var keyed: ViewportFold?
        if segments != lastFold, (segments.posture, segments.cols, segments.rows) == (lastFold.posture, lastFold.cols, lastFold.rows) {
            keyed = segments; lastFold = segments
        }
        // The first root is the runner's for its life (Contract admits the fit on no branch's root), and a new runner is told it again (`rebooted`)
        let fit = aspectFit.rectangle(for: self)
        if fit != lastAspectFit {
            lastAspectFit = fit
            change.aspectFit = .some(fit)
        }
        change.blocks = presenter.owners.takeChanges()
        session.view(change, fold: keyed)
        // Scale reports also lay out the native container, so size goes first.
        fitDisplay()
        if change.insets != nil || resized { session.natives.scopesChanged() }
        if segments != lastFold {
            lastFold = segments
            session.segments(segments)
        }
        if keyboard.changed || resized {
            presenter.menus.rehostPopovers()
            presenter.revealEditorAsTheKeysMove()
        }
        paintUnderKeys()
    }

    private func fitDisplay() {
        // Display changes can leave logical bounds unchanged. Update resources
        // independently of the resize commit, from this view's local traits.
        // The raster budget follows this view's own bounds — the panel it
        // covers — never the frame a keyboard clips the viewport to: a
        // keyboard rising is not a smaller display, and a shrink trims
        // the cold cache and reduces queued decodes to fit.
        let scale = max(1, traitCollection.displayScale)
        session.rasters?.fit(size: bounds.size, scale: scale)
        if scale != lastDisplayScale {
            lastDisplayScale = scale
            if let surfaces = SurfacesLink.installed { session.apply(surfaces.display(session.runtime, scale: scale)) }
            session.rasters?.displayChanged()
            session.tellDisplayScale() // a hairline is one device pixel of this display (LLP 1115.000 D10.3)
            session.presenter.regridAll()
        }
    }

    /// What shows below the viewport while the keyboard ends it above the
    /// screen's bottom (`resizes-content`): behind the keyboard's accessory
    /// bar (the pads' ± and Done, LLP 1116.003 D7), which UIKit draws with no
    /// fill of its own, the colour the content at the viewport's bottom edge
    /// goes on with, a grouped list's background as a hand-built screen's
    /// list shows there, never the canvas's band across the width (LLP
    /// 1116.006 D6).
    private func paintUnderKeys() {
        let edge = session.presenter.keyboardInset > 0 ? session.presenter.bottomEdgeColor() : nil
        let color = edge ?? canvas
        if let color, backgroundColor != color { backgroundColor = color }
        // A sheet's own surface is what shows there while one is up (LLP
        // 1116.008 D8: a number pad's Done bar over a grouped form's sheet
        // drew white across the list's grey): the list's colour goes on
        // under the keys, and the sheet's own surface returns with them.
        #if os(iOS)
        (session.presenter.modals.coordinateView?.next as? PaintsSheetSurface)?.paintSurface()
        #endif
    }

    /// The segments the container's division regions make of the viewport
    /// framed at `frame` in the container's coordinates (`size` is the
    /// viewport's own, which an agent's window override may scale), with
    /// the posture `folded` while the hinge is bent even without an active
    /// region; whether the device reported a fold at all (a region, active
    /// or not); and how many regions are active.
    static func fold(of container: UIView, viewport frame: CGRect, size: CGSize, hingeBent: Bool = false) -> (fold: ViewportFold, hasFold: Bool, activeDivisions: Int) {
        guard let divisions = ReservedRegions.divisions(of: container) else { return (.flat, false, 0) }
        let scale = CGPoint(x: size.width / frame.width, y: size.height / frame.height)
        let active = divisions.filter(\.active).map { d in
            CGRect(x: (d.frame.minX - frame.minX) * scale.x, y: (d.frame.minY - frame.minY) * scale.y, width: d.frame.width * scale.x, height: d.frame.height * scale.y)
        }
        return (Segments.split(viewport: size, dividers: active, hingeBent: hingeBent), !divisions.isEmpty, active.count)
    }

    /// A replacement runner needs the current geometry (LLP 1078 D5).
    func rebooted() {
        if !primedGeometry {
            if let screen = lastScreen { session.view(Runtime.ViewChange(screen: .some(screen))) }
            if lastInsets != .zero { session.insets(top: lastInsets.top, right: lastInsets.right, bottom: lastInsets.bottom, left: lastInsets.left) }
            lastRegions = nil
            session.segments(lastFold)
        }
        primedGeometry = false
        lastKeyboard = 0  // as the new runner holds
        lastAspectFit = nil  // the new runner fits no root: the next fit tells it the guide
        reportScheme()
        fit()
    }
}
#endif
