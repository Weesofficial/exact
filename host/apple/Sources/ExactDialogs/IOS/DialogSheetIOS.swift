// @ref LLP 1115.000 D11.5 — a `dialog` that is not a confirmation is a sheet.
// HTML's `dialog`, shown by `showModal()`, is a box its author laid out over
// an inert page. A confirmation by its rows is the platform's alert
// (MenusIOS.swift, LLP 1115 D6); any other is UIKit's sheet, the other half
// of that split by shape. The dialog's own subtree moves into the sheet, as
// macOS moves it into its top layer (DialogsMac.swift), so its fields, their
// text and the app's state are the same ones; the kernel lays it out, and
// the sheet is as tall as that box, up to UIKit's large detent, where it
// scrolls. UIKit dims and blocks the page beneath, and VoiceOver stays in
// the sheet: the dialog is its modal view, and what it is presented over is
// hidden from assistive technology, as a modal route's background is, so the
// driver's `tree --ax` reads what VoiceOver reaches. `closedby` is the
// sheet's dismissal, as a modal route's is (ModalIOS.swift): `none` refuses
// the swipe down; `closerequest`, HTML's default, permits it; `any` also
// takes a tap on the dimmed page. A dismissal the person made fires HTML's
// `cancel` at the dialog. An authored `::backdrop` colour takes the place of
// UIKit's dimming (LLP 1035.001 D11), fading with the sheet.
//
// A dialog whose author painted its surface (a `background-color` or a
// `background-image` on the dialog) is the author's box, not the
// platform's sheet: it is HTML's top layer (LLP 1035.001 D11). It is
// presented over everything already presented, a sheet included, full
// screen and with no transition of UIKit's, laid out as written and centred
// in the window as HTML centres a modal dialog; its own `animation` and,
// when it is removed, its `-exact-exit-animation` are its motion, and the
// presentation stays until that exit ends. Beneath it the page is dimmed
// as UIKit dims beneath a sheet. `closedby="any"` closes it on a tap
// outside its box; Escape and VoiceOver's escape are its close request.
#if os(iOS) || os(tvOS)
import ExactKit
import UIKit

final class DialogSheetController: UIViewController, UIGestureRecognizerDelegate, UIScrollViewDelegate {
    /// What the top layer lays over the page beneath: UIKit's dimming under a
    /// page or form sheet (`UIDimmingView`, black at 20%, read on an iOS 27 simulator).
    static let dimming = UIColor.black.withAlphaComponent(0.2)
    /// How long the top layer's dim takes to fade in or out, which UIKit's
    /// transition does not time: Core Animation's default duration.
    static let backdropFade: TimeInterval = 0.25
    /// The dim beneath the dialog (LLP 1035.001 D11): the author's
    /// `::backdrop` colour, else the top layer's dimming. A sheet keeps
    /// UIKit's own dimming unless its author wrote one.
    let backdrop = UIView()
    weak var host: DialogSheets?
    /// The author's box in the top layer, not a sheet.
    let topLayer: Bool
    /// Captured from `host.ownerLayout` at creation so teardown of weak `host`/`presenter`/`session`
    /// never falls through to legacy inset writes on a D14-claimed scroller.
    let ownerLayout: Bool
    let scroller = ScrollView()
    #if os(iOS)
    /// The top layer's probe of the keyboard's top.
    private let keys = UIView()
    #endif
    /// The dialog's box as the kernel laid it out: the sheet's height.
    private(set) var box = CGSize.zero
    private var backdropTap: UITapGestureRecognizer?
    #if !os(tvOS)
    var maximumDetentHeight: CGFloat?
    var authoredDetents: String?
    var grabber: String?
    private var fitContentHeight: CGFloat?
    /// Fitted-sheet transaction when `ownerLayout && SheetDetents.hasFitContent(authoredDetents)`.
    var fitted: FittedSheetTransaction?
    var clearFittedOnPublish = false
    var rolledBackClearFitted = false
    var settlingInitialFit = false
    var steppingFit = false
    var sawLayoutDuringStep = false
    var initialFitRetries = 0
    var lastInitialFitRefusalInputs: FittedSheetTransaction.Inputs?
    var fitRefusalRetries = 0
    var lastFitRefusalInputs: FittedSheetTransaction.Inputs?
    var waitingForMaximumRefresh = false
    var lastContainerSize = CGSize.zero
    /// A batch resized the box: the fitted detent follows it as the batch's
    /// sync configures the sheet (`updateSheet(for:)`).
    private var fittedOwed = false
    private var lastTerminalSync: (CGFloat?, CGFloat?, CGFloat, UIUserInterfaceSizeClass, UIUserInterfaceSizeClass)?
    #endif
    /// A content-fitted sheet measures against its maximum. A sheet with
    /// authored detents lays out the dialog in the currently visible area.
    var availableHeight: CGFloat? {
        if topLayer { return viewIfLoaded.map(\.bounds.height) }
        #if !os(tvOS)
        if authoredDetents != nil, scroller.window != nil {
            let inset = scroller.adjustedContentInset
            return max(0, scroller.bounds.height - inset.top - inset.bottom)
        }
        if let maximumDetentHeight { return max(0, maximumDetentHeight - barHeight) }
        #endif
        return presentation?.containerView?.safeAreaLayoutGuide.layoutFrame.height
    }
    #if os(iOS)
    /// What the dialog's authored ancestors listen for: the sheet is out of
    /// the page their recognizers see (`MountRelay`).
    var relay: MountRelay?
    #endif

    package init(host: DialogSheets, topLayer: Bool) {
        self.host = host
        self.topLayer = topLayer
        self.ownerLayout = host.ownerLayout
        super.init(nibName: nil, bundle: nil)
        if topLayer {
            // Over whatever is presented, its presenter's views kept; the
            // dialog's own animation is its entrance.
            modalPresentationStyle = .overFullScreen
            modalTransitionStyle = .crossDissolve
            return
        }
        #if os(tvOS)
        // tvOS has no sheets; every modal covers the screen.
        modalPresentationStyle = .overFullScreen
        #endif
    }
    /// The presentation UIKit runs for this controller, and its sheet: its
    /// navigation controller's where it is in one (`sheet(barred:)`).
    private var presentation: UIPresentationController? { (navigationController ?? self).presentationController }
    #if os(iOS)
    var presentedSheet: UISheetPresentationController? { (navigationController ?? self).sheetPresentationController }
    /// What UIKit presents as the sheet, made ready: this controller, or,
    /// for a dialog whose header is the sheet's bar, a navigation controller
    /// holding it, as a hand-built form sheet is (LLP 1141.004 D6,
    /// DialogBarIOS.swift).
    func sheet(barred: Bool) -> UIViewController {
        let presented: UIViewController = barred ? UINavigationController(rootViewController: self) : self
        presented.modalPresentationStyle = .pageSheet
        presented.sheetPresentationController?.detents = [fittedDetent()]
        if let nav = presented as? UINavigationController {
            nav.navigationBar.prefersLargeTitles = true
            nav.view.tintColor = view.tintColor
            setContentScrollView(scroller)
        }
        paintSurface()
        return presented
    }
    /// The height of the bar above the dialog, while it shows.
    var barHeight: CGFloat {
        guard let nav = navigationController, !nav.isNavigationBarHidden else { return 0 }
        return nav.navigationBar.frame.height
    }
    private var fittedBar: CGFloat = 0
    /// UIKit adds the bottom safe area to a custom detent's height; the bar
    /// is the sheet's, above the dialog.
    private func fittedDetent() -> UISheetPresentationController.Detent {
        .custom(identifier: .init("exact.dialog")) { [weak self] context in
            guard let self else { return context.maximumDetentValue }
            maximumDetentHeight = context.maximumDetentValue
            fittedBar = barHeight
            let height = box.height
            return height > 0 ? min((height + fittedBar).rounded(.up), context.maximumDetentValue) : context.maximumDetentValue
        }
    }

    fileprivate func updateSheet(for dialog: NodeView) {
        guard !topLayer, let sheet = presentedSheet else { return }
        let value = dialog.props["navigationDetent"].flatMap { $0.split(separator: " ").isEmpty ? nil : $0 }
        let nextGrabber = dialog.props["navigationGrabber"]
        let initial = dialog.props["navigationInitialDetent"] ?? ""
        let selectFitted = value == nil && !initial.isEmpty && sheet.selectedDetentIdentifier == nil
        let newHeights = value != authoredDetents || selectFitted
        let newContentHeight = dialog.fitContentHeight != fitContentHeight
        let fitted = fittedOwed
        fittedOwed = false
        guard newHeights || nextGrabber != grabber || newContentHeight || fitted else { return }
        authoredDetents = value
        grabber = nextGrabber
        fitContentHeight = dialog.fitContentHeight
        var clearedFit = false
        if ownerLayout {
            if SheetDetents.hasFitContent(value) {
                if self.fitted == nil { self.fitted = FittedSheetTransaction() }
                self.fitted?.extraAbove = self.barHeight
                clearFittedOnPublish = false
            } else if self.fitted != nil {
                self.fitted = nil
                clearFittedOnPublish = true
                clearedFit = true
            }
        }
        let configure = {
            var activeCount: Int?
            let owner = "dialog \"\(dialog.props["id"] ?? "")\""
            if newHeights {
                if value != nil {
                    SheetDetents.select(
                        on: sheet,
                        node: dialog,
                        owner: owner,
                        maximum: self.maximumDetentHeight,
                        observedMaximum: { [weak self] max in self?.maximumDetentHeight = max },
                        fitted: self.fitted
                    ) { [weak self] in self?.barHeight ?? 0 }
                    activeCount = SheetDetents.activeSummary(for: dialog, on: sheet, maximum: self.maximumDetentHeight, fitted: self.fitted, above: self.barHeight).activeCount
                } else {
                    if !initial.isEmpty, initial != "fit-content" {
                        dialog.presenter?.session?.log("navigationInitialDetent \"\(initial)\" on \(owner) names no height of its content-fitted sheet")
                    }
                    sheet.detents = [self.fittedDetent()]
                    sheet.selectedDetentIdentifier = sheet.detents.first?.identifier
                }
            } else if newContentHeight && value != nil && self.fitted == nil {
                if SheetDetents.hasTerminalContent(value) {
                    SheetDetents.syncTerminalContent(
                        on: sheet,
                        node: dialog,
                        owner: owner,
                        maximum: self.maximumDetentHeight,
                        grabber: nextGrabber,
                        syncUndimmed: false,
                        above: self.barHeight
                    )
                    activeCount = SheetDetents.activeSummary(for: dialog, on: sheet, maximum: self.maximumDetentHeight, above: self.barHeight).activeCount
                }
                sheet.invalidateDetents()
            } else if fitted {
                sheet.invalidateDetents()
            } else if value != nil {
                activeCount = SheetDetents.activeSummary(for: dialog, on: sheet, maximum: self.maximumDetentHeight, fitted: self.fitted, above: self.barHeight).activeCount
            }
            SheetDetents.updateGrabber(nextGrabber, on: sheet, activeCount: activeCount)
            // In `animateChanges`, the surface moves with the sheet.
            self.paintSurface()
        }
        if viewIfLoaded?.window != nil, !ExactEnv.agentFreezes { sheet.animateChanges(configure) }
        else { configure() }
        if ownerLayout, viewIfLoaded?.window != nil {
            if clearedFit {
                host?.containingBlockChanged()
            } else if self.fitted != nil {
                refreshFittedSheet()
            }
        }
    }
    private func scheduleTerminalSyncIfNeeded() {
        guard fitted == nil else { return }
        guard !topLayer, let sheet = presentedSheet, let value = authoredDetents,
              SheetDetents.hasTerminalContent(value), let dialog else { return }
        let maxH = maximumDetentHeight ?? sheet.containerView?.safeAreaLayoutGuide.layoutFrame.height
        let key = (maxH, dialog.fitContentHeight, barHeight, traitCollection.horizontalSizeClass, traitCollection.verticalSizeClass)
        if let prev = lastTerminalSync, prev.0 == key.0, prev.1 == key.1, prev.2 == key.2, prev.3 == key.3, prev.4 == key.4 { return }
        lastTerminalSync = key
        DispatchQueue.main.async { [weak self] in
            guard let self, let sheet = self.presentedSheet, let dialog = self.dialog,
                  let value = self.authoredDetents, SheetDetents.hasTerminalContent(value) else { return }
            let update = {
                SheetDetents.syncTerminalContent(
                    on: sheet,
                    node: dialog,
                    owner: "dialog \"\(dialog.props["id"] ?? "")\"",
                    maximum: self.maximumDetentHeight,
                    grabber: self.grabber,
                    syncUndimmed: false,
                    above: self.barHeight
                )
                sheet.invalidateDetents()
                self.paintSurface()
            }
            if self.viewIfLoaded?.window != nil, !ExactEnv.agentFreezes { sheet.animateChanges(update) }
            else { update() }
        }
    }
    #endif
    package required init?(coder: NSCoder) { nil }
    #if os(iOS)
    // LLP 1133.029 D5: UIKit asks a presented controller, whose default is
    // not its presenter's answer; a dialog over a locked screen keeps the lock.
    override var supportedInterfaceOrientations: UIInterfaceOrientationMask {
        host?.orientationLock?.supported ?? super.supportedInterfaceOrientations
    }
    @available(iOS 26, *)
    override var prefersInterfaceOrientationLocked: Bool { host?.orientationLock?.locked ?? false }
    #endif

    override func loadView() {
        let view = UIView()
        if topLayer {
            #if os(iOS)
            // Its presenter's theme and tint, as a sheet's (below): the dialog
            // in it resolves its roles by them, and a live edit reaches it.
            ThemeRoles.adopt(view, from: host?.root)
            if let tint = ThemeRoles.color("AccentColor", in: view) { view.tintColor = tint }
            #endif
            backdrop.frame = view.bounds
            backdrop.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            backdrop.isUserInteractionEnabled = false
            view.addSubview(backdrop)
            scroller.backgroundColor = .clear
            scroller.contentInsetAdjustmentBehavior = .never
            scroller.delegate = self
            scroller.frame = view.bounds
            scroller.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            view.addSubview(scroller)
            #if os(iOS)
            // The keyboard's top, as UIKit's guide follows it: the dialog is
            // centred above it, and laid out again as it moves.
            keys.isHidden = true
            keys.translatesAutoresizingMaskIntoConstraints = false
            view.keyboardLayoutGuide.usesBottomSafeArea = false
            view.addSubview(keys)
            NSLayoutConstraint.activate([keys.leadingAnchor.constraint(equalTo: view.leadingAnchor), keys.widthAnchor.constraint(equalToConstant: 1),
                                         keys.heightAnchor.constraint(equalToConstant: 1), keys.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor)])
            #endif
            self.view = view
            return
        }
        #if os(tvOS)
        view.backgroundColor = .white
        #else
        ThemeRoles.adopt(view, from: host?.root)
        // Its presenter's tint, as the root's (LLP 1095 D4): a sheet sits outside it.
        if let tint = ThemeRoles.color("AccentColor", in: view) { view.tintColor = tint }
        self.view = view
        paintSurface()
        registerForTraitChanges([UITraitHorizontalSizeClass.self, UITraitVerticalSizeClass.self, UITraitPreferredContentSizeCategory.self, UITraitDisplayScale.self]) { (controller: DialogSheetController, _: UITraitCollection) in
            controller.paintSurface()
            if controller.ownerLayout, controller.fitted != nil {
                controller.invalidateMaximumForFit()
            } else {
                controller.scheduleTerminalSyncIfNeeded()
            }
        }
        #endif
        scroller.delegate = self
        scroller.frame = view.bounds
        scroller.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        scroller.contentInsetAdjustmentBehavior = .always
        view.addSubview(scroller)
        self.view = view
    }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        #if os(iOS)
        // The bar came, went or changed height: a fitted sheet holds it above the dialog.
        if authoredDetents == nil, barHeight != fittedBar, let sheet = presentedSheet { sheet.invalidateDetents() }
        fittedDidLayoutSubviews()
        if settlingInitialFit { return }
        scheduleTerminalSyncIfNeeded()
        #endif
        place()
        host?.containingBlockChanged()
        host?.geometryChanged()
    }
    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        #if os(iOS)
        dialog?.presenter?.textSelection.scrolled(scrollView)
        #endif
        host?.geometryChanged()
        host?.contentMoved()
    }
    func scrollViewWillBeginDragging(_ scrollView: UIScrollView) {
        #if os(iOS)
        dialog?.presenter?.textSelection.scrollWillBeginDragging(scrollView)
        #endif
    }
    override var keyCommands: [UIKeyCommand]? {
        [UIKeyCommand(input: UIKeyCommand.inputEscape, modifierFlags: [], action: #selector(escape))]
    }
    @objc private func escape() { host?.closeRequest(self) }
    override func accessibilityPerformEscape() -> Bool { host?.closeRequest(self) ?? false }
    /// The dialog this presents, once it is in the scroller.
    package var dialog: NodeView? { scroller.subviews.lazy.compactMap { $0 as? NodeView }.first }
    /// The author's `::backdrop` colour, nil where none is written.
    private var authoredBackdrop: UIColor? { dialog?.uiColor("backdrop_color") }
    /// The dim's colour, again after a batch or a theme edit: the top layer's
    /// is the author's or the dimming; a sheet with an authored one lays it
    /// in place of UIKit's dimming, which it then turns off.
    func paintBackdrop() {
        let authored = authoredBackdrop
        if topLayer {
            backdrop.backgroundColor = authored ?? Self.dimming
            return
        }
        #if !os(tvOS)
        let sheet = presentedSheet
        let undimmed = authored == nil ? nil : sheet?.detents.last?.identifier
        if let sheet, sheet.largestUndimmedDetentIdentifier != undimmed {
            if viewIfLoaded?.window != nil, !ExactEnv.agentFreezes { sheet.animateChanges { sheet.largestUndimmedDetentIdentifier = undimmed } }
            else { sheet.largestUndimmedDetentIdentifier = undimmed }
        }
        backdrop.backgroundColor = authored ?? .clear
        // An undimmed sheet lets touches and VoiceOver reach the page beneath.
        // The dialog is modal: the backdrop takes the touches, and the
        // container hides the page from VoiceOver as the dimming did.
        presentation?.containerView?.accessibilityViewIsModal = authored != nil
        #endif
    }
    /// The dim fades in with the presentation: a sheet's in UIKit's
    /// transition, the top layer's, which UIKit does not animate, over
    /// `backdropFade`.
    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        paintBackdrop()
        if !topLayer {
            guard let container = presentation?.containerView, backdrop.superview !== container else { return }
            backdrop.frame = container.bounds
            backdrop.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            container.insertSubview(backdrop, at: 0)
        }
        backdrop.alpha = 0
        fadeBackdrop(to: 1)
    }
    /// Any dismissal (the app's, a swipe, UIKit's of a stack) or a cover
    /// begins while its container is still in the window. The dim fades out
    /// with it: a sheet's in UIKit's transition (reversed when a swipe gives
    /// it up). The top layer leaves at once, so what its dim still showed
    /// fades out in the window over `backdropFade`.
    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        host?.disappearing(self)
        guard topLayer else { return fadeBackdrop(to: 0) }
        guard !ExactEnv.agentFreezes, backdrop.alpha > 0, let window = view.window else { return }
        let fading = UIView(frame: window.bounds)
        fading.backgroundColor = backdrop.backgroundColor
        fading.alpha = backdrop.alpha
        fading.isUserInteractionEnabled = false
        window.addSubview(fading)
        UIView.animate(withDuration: Self.backdropFade, animations: { fading.alpha = 0 }, completion: { _ in fading.removeFromSuperview() })
    }
    /// The dim to `alpha`: alongside UIKit's transition where there is one,
    /// else over `backdropFade`, and at once under the agent's clock.
    func fadeBackdrop(to alpha: CGFloat) {
        if ExactEnv.agentFreezes { backdrop.alpha = alpha; return }
        if let coordinator = (navigationController ?? self).transitionCoordinator, coordinator.isAnimated {
            coordinator.animate(alongsideTransition: { [backdrop] _ in backdrop.alpha = alpha })
        } else {
            UIView.animate(withDuration: Self.backdropFade, delay: 0, options: .beginFromCurrentState) { [backdrop] in backdrop.alpha = alpha }
        }
    }
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        host?.appeared(self)
        guard backdropTap == nil, let container = presentation?.containerView else { return }
        host?.observePopovers(in: container)
        let tap = UITapGestureRecognizer(target: self, action: #selector(tappedBackdrop))
        tap.delegate = self
        container.addGestureRecognizer(tap)
        backdropTap = tap
    }
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        host?.disappeared(self)
    }
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        if PopoverLayer.containing(touch.view) != nil { return false }
        if topLayer {
            guard host?.closesOnBackdrop(self) == true,
                  let dialog = scroller.subviews.lazy.compactMap({ $0 as? NodeView }).first else { return false }
            // A control the scroll range reaches below the dialog's box (its
            // overflow) is the dialog's, not the backdrop.
            if let view = touch.view, view === dialog || view.isDescendant(of: dialog) { return false }
            return !dialog.bounds.contains(touch.location(in: dialog))
        }
        guard let container = presentation?.containerView, let presented = presentation?.presentedView,
              host?.closesOnBackdrop(self) == true else { return false }
        return !presented.convert(presented.bounds, to: container).contains(touch.location(in: container))
    }
    @objc private func tappedBackdrop() { host?.closeRequest(self) }

    /// How far the dialog's content reaches below its top: a dialog its
    /// height caps (`HostBlock.Axis.fit`) overflows its box, and its
    /// presentation scrolls the overflow, as the web's modal dialog
    /// (`overflow: auto` under its `max-height`) scrolls itself. Its
    /// children's boxes, flat ones included (LLP 1068 §6.1), and what their
    /// descendants show past them, to each clipping box or scroller
    /// (`documentOverflow`). None for a dialog that scrolls itself.
    static func overflow(of dialog: NodeView) -> CGFloat {
        guard dialog.scrollView == nil else { return 0 }
        let views = dialog.container.subviews.lazy.compactMap { $0 as? NodeView }.map(\.laidOutFrame.maxY).max() ?? 0
        let flats = dialog.presenter?.flats
        let leaves = (flats?.children(of: dialog.id) ?? []).compactMap { flats?.leaves[$0]?.layout.maxY }.max() ?? 0
        // From its children: the walk does not enter a dialog, its own root included.
        let shown = dialog.overflowClips ? 0 : dialog.container.subviews.lazy.compactMap { $0 as? NodeView }
            .map { $0.documentOverflow(in: dialog).maxY }.filter(\.isFinite).max() ?? 0
        return max(views, leaves, shown)
    }

    /// The dialog's box is `size` now: the sheet follows it, in UIKit's own
    /// animation of a detent change. A batch places the box with UIKit's
    /// animations off (`Presenter.moveOrPlace`), which would put the sheet at
    /// its new height at once, so in a batch the sheet follows as the batch's
    /// sync configures it.
    func fit(_ size: CGSize) {
        let resized = size != box
        box = size
        // The frame op arrived in the dialog's authored parent coordinates.
        // Recenter before UIKit captures the detent animation's starting geometry.
        place()
        guard resized, !topLayer else { return }
        #if !os(tvOS)
        if authoredDetents == nil, let sheet = presentedSheet {
            if viewIfLoaded?.window == nil || ExactEnv.agentFreezes { sheet.invalidateDetents() }
            else if host?.applying == true { fittedOwed = true }
            else { sheet.animateChanges { sheet.invalidateDetents() } }
        }
        #endif
    }
    /// The dialog at the sheet's top, centred across what the sheet shows
    /// between its side insets as HTML centres a modal dialog; a dialog wider
    /// than that, or taller than the sheet, scrolls. The content is that
    /// wide, not the sheet's whole width: UIKit adds the side insets around
    /// it (`.always`), so content as wide as the sheet would scroll sideways
    /// by them (a phone in landscape, the iPhone Duo's status column).
    func place() {
        guard isViewLoaded, let dialog = scroller.subviews.lazy.compactMap({ $0 as? NodeView }).first else { return }
        if topLayer {
            // Centred in the window both ways, as HTML's modal dialog is
            // (`margin: auto` in the viewport), above the keyboard; larger,
            // it scrolls from its start.
            #if os(iOS)
            let above = min(scroller.bounds.height, max(0, keys.frame.maxY))
            #else
            let above = scroller.bounds.height
            #endif
            let covered = scroller.bounds.height - above
            if !ownerLayout, scroller.contentInset.bottom != covered {
                scroller.contentInset.bottom = covered
                scroller.verticalScrollIndicatorInsets.bottom = covered
            }
            let s = max(1, view.traitCollection.displayScale), size = dialog.bounds.size, port = CGSize(width: scroller.bounds.width, height: above)
            let origin = CGPoint(x: PixelGrid.round(max(0, (port.width - size.width) / 2), scale: s),
                                 y: PixelGrid.round(max(0, (port.height - size.height) / 2), scale: s))
            let center = CGPoint(x: origin.x + size.width / 2, y: origin.y + size.height / 2)
            if dialog.center != center { dialog.center = center }
            // Children past its box (a dialog its `max-height` caps) are reached by scrolling, as on the sheet.
            let content = CGSize(width: max(port.width, origin.x + size.width),
                                 height: max(port.height, origin.y + max(size.height, Self.overflow(of: dialog))))
            if ownerLayout {
                let writeTopLayer = {
                    let terms = ScrollInsetsIOS.Terms(reach: [0, 0, 0, 0], reserved: [nil, nil, nil, nil],
                                                      keyboard: [0, 0, covered, 0], bandReaches: [false, false, false, false],
                                                      container: [false, false, false, false])
                    var rows = ScrollInsetsIOS.Rows()
                    rows.adjustment = .never
                    ScrollInsetsIOS.write(self.scroller, in: self.view, terms: terms, rows: rows)
                }
                if content.height >= scroller.contentSize.height {
                    if scroller.contentSize != content { scroller.contentSize = content }
                    writeTopLayer()
                } else {
                    writeTopLayer()
                    if scroller.contentSize != content { scroller.contentSize = content }
                }
            } else if scroller.contentSize != content {
                scroller.contentSize = content
            }
            return
        }
        let inset = scroller.adjustedContentInset
        let width = max(box.width, scroller.bounds.width - inset.left - inset.right)
        // Its origin on the pixel grid, as every box's is (`PixelGridIOS.swift`).
        let s = max(1, view.traitCollection.displayScale), size = dialog.bounds.size
        let origin = CGPoint(x: PixelGrid.round((width - size.width) / 2, scale: s),
                             y: PixelGrid.round((box.height - size.height) / 2, scale: s))
        let center = CGPoint(x: origin.x + size.width / 2, y: origin.y + size.height / 2)
        if dialog.center != center { dialog.center = center }
        let overflow = Self.overflow(of: dialog)
        let port = max(0, scroller.bounds.width - inset.left - inset.right)
        let content = CGSize(width: max(port, origin.x + size.width),
                             height: max(box.height, origin.y + max(size.height, overflow)))
        if scroller.contentSize != content { scroller.contentSize = content }
        if ownerLayout {
            let terms = ScrollInsetsIOS.Terms(reach: [0, 0, 0, 0], reserved: [nil, nil, nil, nil],
                                              keyboard: [0, 0, 0, 0], bandReaches: [true, true, true, true],
                                              container: [true, true, true, true])
            var rows = ScrollInsetsIOS.Rows()
            rows.adjustment = .always
            let title = ScrollInsetsIOS.inlineTitleDepth(for: scroller, in: navigationController, item: navigationItem)
            ScrollInsetsIOS.write(scroller, in: view, terms: terms, rows: rows, title: title)
        }
    }
}

/// The dialogs shown as sheets, in the order they opened. An entry is kept
/// until UIKit has finished dismissing its sheet, so the dialog stays where
/// the person sees it until then.
final class DialogSheets: NSObject, UIAdaptivePresentationControllerDelegate, DialogHosting {
    weak var presenter: Presenter?
    /// Its presenter's root: what a sheet's surface resolves the theme by.
    var root: UIView? { presenter?.root }
    /// Whether its presenter is applying a batch, whose sync configures each sheet.
    var applying: Bool { presenter?.applying == true }
    /// Whether its presenter's session runs under the owner layout (LLP 1123 stage 5).
    var ownerLayout: Bool { presenter?.session?.ownerLayout == true }
    #if os(iOS)
    /// Its presenter's orientation lock, which each sheet answers.
    var orientationLock: OrientationLock? { presenter?.orientationLock }
    #endif
    final class Entry {
        package let dialog: NodeView
        let incarnation: UInt64
        weak var parent: UIView?
        var index: Int
        /// The kernel's frame for the dialog, in its authored parent.
        package var frame: CGRect
        var usedBlock: CGSize?
        weak var source: NodeView?
        /// What held the keyboard's focus when it opened.
        weak var previous: UIView?
        weak var focused: NodeView?
        let controller: DialogSheetController
        /// What UIKit presents: a sheet's navigation controller, else the controller.
        var presented: UIViewController
        /// What the sheet is over (the page, or the sheet beneath), hidden
        /// from assistive technology while this one shows, and how it stood.
        weak var under: UIView?
        var underHidden = false
        var closing = false
        var retiring = false
        var cancelled = false
        /// Going off screen (`viewWillDisappear`): it hosts no popover meanwhile.
        var leaving = false
        var notifyClose = false
        /// Its dim has begun to fade out with its exit animation.
        var backdropLeaving = false
        /// The dismissal of a sheet closed while UIKit was still presenting
        /// it, which UIKit would drop: run when the presentation ends.
        var afterPresenting: (() -> Void)?
        package init(_ dialog: NodeView, source: NodeView?, previous: UIView?, controller: DialogSheetController) {
            self.dialog = dialog; self.source = source; self.previous = previous; self.controller = controller
            presented = controller
            incarnation = dialog.incarnation
            parent = dialog.superview
            index = parent?.subviews.firstIndex(of: dialog) ?? 0
            frame = dialog.frame
        }
    }
    var entries: [Entry] = []
    #if os(iOS)
    /// Live dialogs whose fitted sheet closed and need a one-shot `fitUnsettled = false` clear (D7).
    var pendingUnsettledClears: Set<UInt32> = []
    var rolledBackUnsettledClears: Set<UInt32> = []
    #endif
    /// Still open in the document, waiting for a retiring route's UIKit stack.
    private var resuming: [Entry] = []

    package init(presenter: Presenter) { self.presenter = presenter }
    fileprivate func geometryChanged() { presenter?.nativeGeometry.changed() }

    /// Shown, or still on screen while its sheet leaves.
    func owns(_ node: NodeView) -> Bool { (entries + resuming).contains { $0.dialog === node } }
    /// A dialog's authored parent while it is in its sheet; nil for any other node.
    func authoredParent(of node: NodeView) -> UIView? { (entries + resuming).first { $0.dialog === node }?.parent }
    func preservesFocus(_ id: UInt32) -> Bool { resuming.contains { $0.focused?.id == id && $0.focused === presenter?.views[id] } }
    func isOpen(_ node: NodeView) -> Bool {
        entries.contains { $0.dialog === node && !$0.closing } || resuming.contains { $0.dialog === node }
    }
    func pressLifetime(of view: UIView) -> (() -> Bool)? {
        guard let entry = entries.first(where: { $0.dialog === view }) else { return nil }
        return { [weak self, weak entry] in
            guard let entry, !entry.closing else { return false }
            return self?.entries.contains { $0 === entry } == true
        }
    }
    /// The sheet a new presentation goes over, and the dialog in it: while
    /// one is up only shortcuts inside it are heard (Shortcuts.swift).
    var top: UIViewController? { entries.last { !$0.closing }?.controller }
    /// The open sheets whose dialog holds `view` in its DOM ancestry, in
    /// opening order. This hosting policy is narrower than HTML's paint
    /// order: inertness alone does not keep a later popover below a modal.
    func controllers(holding view: UIView) -> [UIViewController] {
        var ancestors: [UIView] = [], at: UIView? = view
        while let current = at {
            ancestors.append(current)
            at = presenter?.listenerParent(of: current) ?? current.superview
        }
        return entries.filter { entry in !entry.closing && !entry.leaving && ancestors.contains { $0 === entry.dialog } }.map(\.controller)
    }
    var topDialog: NodeView? { entries.last { !$0.closing }?.dialog }
    var containingBlocks: [(UInt32, HostBlock)] {
        entries.compactMap { entry -> (UInt32, HostBlock)? in
            let scroller = entry.controller.scroller
            guard scroller.window != nil, !scroller.bounds.isEmpty,
                  let height = entry.controller.availableHeight, height > 0 else { return nil }
            // The top layer's block is the window, as HTML's is the viewport.
            if entry.controller.topLayer { return (entry.dialog.id, HostBlock(width: .size(scroller.bounds.width), height: .fit(height))) }
            let inset = scroller.adjustedContentInset
            let size = CGSize(width: max(0, scroller.bounds.width - inset.left - inset.right), height: height)
            return (entry.dialog.id, HostBlock(width: .size(size.width), height: .fit(size.height)))
        }
    }
    func containingBlockChanged() { presenter?.owners.publish(); contentMoved() }
    /// A popover over a sheet is in its presentation container, outside
    /// the scroller: it follows its opener as the sheet's content moves.
    fileprivate func contentMoved() {
        presenter?.menus.rehostPopovers()
        // A sticky box in a dialog sticks to the sheet's port (`Sticky.swift`).
        for entry in entries { presenter?.stickies.scrolled(entry.dialog.id) }
    }
    var inTransition: Bool {
        !resuming.isEmpty || entries.contains { $0.closing || $0.presented.isBeingPresented || $0.presented.isBeingDismissed }
    }
    var observation: [String: Any]? {
        guard let entry = entries.last else { return nil }
        let moving = entry.closing || entry.presented.isBeingPresented || entry.presented.isBeingDismissed
        return ["kind": "dialog", "dialog": Int(entry.dialog.id), "source": entry.source.map { Int($0.id) as Any } ?? NSNull(),
                "closedby": entry.dialog.props["closedby"] ?? "closerequest", "presentation": entry.controller.topLayer ? "top-layer" : "sheet",
                "phase": moving ? "transition" : "open"]
    }
    /// LLP 1080.001 D3: the views this host adds.
    func inspectionOwns(_ view: UIView) -> Bool {
        entries.contains { $0.presented.viewIfLoaded === view || $0.controller.viewIfLoaded === view || $0.controller.scroller === view }
    }
    /// The sheets' own views, oldest first: roots of the session's
    /// accessibility tree beside its view (`tree --ax`).
    func surfaces(includingRetiring: Bool) -> [SessionSurface] {
        entries.compactMap { entry in
            // A sheet's navigation controller's view holds its bar too.
            guard includingRetiring || !entry.closing, let view = entry.presented.viewIfLoaded else { return nil }
            return SessionSurface(view: view, label: "dialog #\(entry.dialog.id)\(entry.closing ? " (retiring)" : "")",
                                  kind: .dialog, owned: [entry.controller.scroller])
        }
    }
    /// The laid-out dialog moves with the sheet's scroller; its visible
    /// card clips it without rescaling its descendants (LLP 1051.000 D1).
    var presented: [TopLayerBox] {
        guard let presenter else { return [] }
        return entries.compactMap { entry -> TopLayerBox? in
            let controller = entry.controller
            guard !entry.closing, !entry.presented.isBeingDismissed,
                  let view = controller.viewIfLoaded, view.window != nil else { return nil }
            let scroller = controller.scroller
            let clip = NativeGeometry.bounds(of: scroller, in: presenter.viewport)
                .intersection(NativeGeometry.bounds(of: view, in: presenter.viewport))
            let block = entry.usedBlock.map { CGRect(origin: CGPoint(x: -entry.frame.minX, y: -entry.frame.minY), size: $0) }
            let backdrop = controller.topLayer
                ? NativeGeometry.hitRegion(of: view, in: presenter.viewport).map { (bounds: $0, excluding: nil as CGRect?) }
                : entry.presented.presentationController.flatMap { NativeGeometry.sheetBackdrop(of: $0, in: presenter.viewport) }
            return TopLayerBox(view: entry.dialog,
                               frame: (entry.dialog.id, entry.dialog.topLayerFrame(in: presenter.viewport, containingBlock: block), presenter.viewportPoints(clip)),
                               modal: controller,
                               backdrop: backdrop.map { (presenter.viewportPoints($0.bounds), $0.excluding.map(presenter.viewportPoints)) })
        }
    }

    /// Whether `view` is in one of the sheets: a real touch there is this
    /// session's, though the sheet is not under the session's view.
    func shows(_ view: UIView) -> Bool {
        guard let surface = presenter?.surface(containing: view) else { return false }
        return surface.kind == .dialog || surface.kind == .popover
    }

    fileprivate func observePopovers(in container: UIView) {
        guard let presenter else { return }
        container.addGestureRecognizer(PopoverTouch(host: presenter.menus))
        presenter.menus.rehostPopovers()
    }

    private func live(_ node: NodeView) -> Bool { presenter?.views[node.id] === node }
    private func refuses(_ dialog: NodeView) -> Bool { NavigationRules.modalRefusesDismissal(closedby: dialog.props["closedby"]) }

    /// Present `dialog` over `owner`. Its subtree leaves its authored parent
    /// for the sheet and comes back, hidden, when the sheet has gone.
    func show(_ dialog: NodeView, from source: NodeView?, over owner: UIViewController) -> Bool {
        show(dialog, from: source, over: owner, restoring: nil)
    }
    private func show(_ dialog: NodeView, from source: NodeView?, over owner: UIViewController, restoring old: Entry?) -> Bool {
        guard let presenter, !owns(dialog), live(dialog), dialog.superview != nil else { return false }
        // Laid out first: a closed dialog has no box (`MenuHost.layOut`).
        presenter.menus.layOut(dialog)
        guard live(dialog), dialog.superview != nil else { return false }
        // The focus moves into the dialog, as `showModal()` moves it: a field
        // editing on the page ends its editing, and takes it back at the close.
        let previous: UIView? = old == nil ? presenter.focusedNode.map { $0.textArea ?? $0.field ?? $0 } : old?.previous
        let controller = DialogSheetController(host: self, topLayer: DialogShape.paintsOwnSurface(dialog))
        let entry = Entry(dialog, source: source, previous: previous, controller: controller)
        let under: UIView = top?.viewIfLoaded ?? presenter.modals.coordinateView ?? presenter.session?.view ?? presenter.viewport
        entry.under = under
        entry.underHidden = under.accessibilityElementsHidden
        under.accessibilityElementsHidden = true
        dialog.accessibilityViewIsModal = true
        entries.append(entry)
        if let old { presenter.menus.replacePopoverHost(old.controller, with: controller) }
        presenter.controls.syncShown()
        if old == nil { previous?.resignFirstResponder() }
        controller.loadViewIfNeeded()
        #if os(iOS)
        if !controller.topLayer { entry.presented = controller.sheet(barred: presenter.navigation.wantsDialogBar(dialog)) }
        // VoiceOver stays in the sheet, its bar included.
        if entry.presented !== controller { dialog.accessibilityViewIsModal = false; entry.presented.view.accessibilityViewIsModal = true }
        controller.updateSheet(for: dialog)
        controller.relay = MountRelay(presenter, mount: controller.view)
        #endif
        presenter.session?.natives.leaving(dialog)
        controller.scroller.addSubview(dialog)
        KeyboardDrag.bind(controller.scroller, to: dialog) // It scrolls the dialog's overflow
        presenter.session?.natives.moved(dialog)
        controller.paintBackdrop()
        dialog.isHidden = false
        controller.isModalInPresentation = refuses(dialog)
        entry.presented.isModalInPresentation = refuses(dialog)
        #if os(iOS)
        projectBar(entry)
        #endif
        controller.fit(dialog.bounds.size)
        entry.presented.presentationController?.delegate = self
        owner.present(entry.presented, animated: !ExactEnv.agentFreezes && !controller.topLayer) { [weak self, entry] in
            if let leave = entry.afterPresenting {
                entry.afterPresenting = nil
                // Let UIKit finish unwinding the presentation before dismissing.
                DispatchQueue.main.async(execute: leave)
            }
            // The focus asked for below waits for the sheet's window.
            else if let self, let presenter = self.presenter {
                presenter.flushPendingFocus()
                if let field = old?.focused, live(field), presenter.focusedNode == nil { presenter.focusNode(field) }
                #if os(iOS)
                if entries.contains(where: { $0 === entry }) { entry.controller.refreshFittedSheet() }
                #endif
            }
            DispatchQueue.main.async { self?.presenter?.menus.resumeAfterRouteDismissal() }
        }
        #if os(iOS)
        controller.settleInitialFit()
        #endif
        // `autofocus` takes the keyboard each time it opens, as `showModal()` focuses it.
        let field = old == nil ? Self.autofocus(in: dialog) : old?.focused
        if let field, live(field), old == nil || presenter.focusedNode == nil { presenter.focusNode(field) }
        presenter.syncAccessibility()
        return true
    }

    private static func autofocus(in view: UIView) -> NodeView? {
        for sub in view.subviews {
            if let node = sub as? NodeView, let value = node.props["autofocus"], value != "false" { return node }
            if let found = autofocus(in: sub) { return found }
        }
        return nil
    }

    /// `close(id)`, or the dialog's own `command="close"` button: the sheet
    /// leaves as UIKit dismisses one, without sending a `cancel` event.
    func close(_ dialog: NodeView, animated: Bool = !ExactEnv.agentFreezes) {
        if let at = resuming.firstIndex(where: { $0.dialog === dialog }) {
            let entry = resuming.remove(at: at)
            if entries.contains(where: { $0 === entry }) { entry.notifyClose = true }
            else { dialog.queueDialogClose(); presenter?.menus.coverClosed() }
            return
        }
        guard let entry = entries.first(where: { $0.dialog === dialog && !$0.closing }) else { return }
        entry.notifyClose = true
        dismiss(entry, animated: animated, cancelled: false)
    }
    private func dismiss(_ entry: Entry, animated: Bool, cancelled: Bool) {
        // The top layer leaves as HTML's does, at once: the author's exit is its motion.
        // Dismissing while backgrounded also skips animation so the snapshot does not catch the sheet.
        let animated = animated && !entry.controller.topLayer && !AppBackground.now
        if entry.dialog.pressContact?.responderContact?.routesBubbledPress == true { entry.dialog.cancelPressContact() }
        // A finger is taking it down already: UIKit's delegate ends it, and
        // should the finger let it back up, this closes it then.
        if entry.presented.isBeingDismissed, let coordinator = entry.presented.transitionCoordinator, coordinator.isInteractive {
            coordinator.notifyWhenInteractionChanges { [weak self] context in
                if context.isCancelled { DispatchQueue.main.async { self?.dismiss(entry, animated: animated, cancelled: cancelled) } }
            }
            return
        }
        entry.closing = true
        // Sheets over this one leave with it, as UIKit dismisses a stack.
        for above in entries where above !== entry && !above.closing
            && sequence(first: above.presented.presentingViewController, next: { $0?.presentingViewController }).contains(where: { $0 === entry.presented }) {
            above.closing = true
            ended(above, cancelled: false)
        }
        entry.dialog.endEditing(true)
        let controller = entry.presented
        let owner = controller.presentingViewController
        // UIKit drops a dismissal asked for while it presents: that one waits.
        func leave(_ work: @escaping () -> Void) { if controller.isBeingPresented { entry.afterPresenting = work } else { work() } }
        // Only the sheet's own window makes its dismissal observable. Its
        // presenter can have a window before UIKit attaches the sheet, and
        // without a scene that presentation may never complete.
        guard animated, controller.viewIfLoaded?.window?.windowScene != nil, controller.presentingViewController != nil else {
            ended(entry, cancelled: cancelled)
            if controller.presentingViewController != nil {
                leave { owner?.dismiss(animated: false) { [weak self] in self?.sheetGone() } }
            }
            return
        }
        leave { owner?.dismiss(animated: animated) { [weak self] in self?.ended(entry, cancelled: cancelled) } }
    }
    /// Its owner presents nothing now: a held confirmation shows, and a
    /// route presentation the sheet held back goes ahead at once rather
    /// than at the next batch (a top-layer dialog's dismissal has no
    /// transition for the route to wait on).
    private func sheetGone() {
        presenter?.menus.resumeAfterRouteDismissal()
        presenter?.navigation.presentationCleared()
    }
    /// The sheet has gone: the dialog goes back under its authored parent,
    /// hidden, at its kernel frame, and the focus goes back where it was.
    private func ended(_ entry: Entry, cancelled: Bool, restoreFocus: Bool = true) {
        guard let at = entries.firstIndex(where: { $0 === entry }) else { return }
        entries.remove(at: at)
        KeyboardDrag.bind(entry.controller.scroller, to: nil) // however it ended
        let cancelled = cancelled || entry.cancelled
        defer {
            DispatchQueue.main.async { [weak self] in
                guard entry.presented.presentingViewController == nil else { return }
                self?.sheetGone()
            }
        }
        let dialog = entry.dialog
        #if os(iOS)
        if !resetting,
           entry.controller.ownerLayout,
           entry.controller.fitted != nil || entry.controller.clearFittedOnPublish,
           live(dialog) {
            pendingUnsettledClears.insert(dialog.id)
        }
        presenter?.navigation.endDialogBar(dialog)
        #endif
        if dialog.pressContact?.responderContact?.routesBubbledPress == true { dialog.cancelPressContact() }
        dialog.accessibilityViewIsModal = false
        entry.under?.accessibilityElementsHidden = entry.underHidden
        // A focus or scroll still waiting for the sheet's window has nowhere to go.
        if !resuming.contains(where: { $0 === entry }), presenter?.pendingFocusNode?.isDescendant(of: dialog) == true { presenter?.cancelPendingFocus() }
        presenter?.elementScrolls.cancel(inside: dialog)
        dialog.isHidden = true
        if live(dialog), let parent = entry.parent {
            presenter?.session?.natives.leaving(dialog)
            parent.insertSubview(dialog, at: min(entry.index, parent.subviews.count))
            dialog.frame = entry.frame
            presenter?.regrid(dialog)
            presenter?.session?.natives.moved(dialog)
        } else {
            dialog.removeFromSuperview()
        }
        presenter?.owners.publish()
        // After the dialog is home: a popover anchored in it is placed from there.
        presenter?.menus.rehostPopovers()
        presenter?.menus.coverClosed()
        guard let presenter else { return }
        // Unless the closing action sent the keyboard somewhere itself.
        if restoreFocus, let previous = entry.previous, previous.window != nil, presenter.focusedNode == nil {
            previous.becomeFirstResponder()
        }
        presenter.syncAccessibility()
        // VoiceOver goes back to what opened it, as a closed dialog's focus does.
        if restoreFocus, let source = entry.source, live(source), source.window != nil {
            let element: UIView = source.isNativeButton ? presenter.controls.controls[source.id] ?? source : source
            UIAccessibility.post(notification: .screenChanged, argument: element)
        }
        if cancelled || entry.notifyClose { dialog.queueDialogClose() }
        if cancelled, live(dialog), dialog.handlers.contains("cancel") { presenter.onCancel?(dialog.id) }
    }

    /// A tap on the dimmed page closes only a `closedby="any"` dialog.
    func closesOnBackdrop(_ controller: DialogSheetController) -> Bool {
        guard let entry = entries.first(where: { $0.controller === controller }), !entry.closing else { return false }
        return entry.dialog.props["closedby"] == "any"
    }
    /// A close request the person made outside UIKit's own gesture.
    @discardableResult func closeRequest(_ controller: DialogSheetController) -> Bool {
        guard let entry = entries.first(where: { $0.controller === controller }), !entry.closing, !refuses(entry.dialog) else { return false }
        dismiss(entry, animated: !ExactEnv.agentFreezes, cancelled: true)
        return true
    }

    /// The agent's `back` at the top sheet, as Escape takes it: nil with
    /// none open, else why it was refused ("" when it closed).
    func agentCancel() -> String? {
        // A sheet still leaving holds the route beneath it.
        guard !entries.isEmpty else { return nil }
        if inTransition { return "the sheet is still moving: `clock settle` first" }
        guard let entry = entries.last(where: { !$0.closing }) else { return nil }
        if refuses(entry.dialog) { return "its closedby is \"none\"" }
        dismiss(entry, animated: !ExactEnv.agentFreezes, cancelled: true)
        return ""
    }

    // UIKit's own dismissal: the swipe down, and whatever else it gives a sheet.
    func presentationControllerShouldDismiss(_ presentationController: UIPresentationController) -> Bool {
        guard let entry = entries.first(where: { $0.presented === presentationController.presentedViewController }) else { return true }
        return !entry.closing && !refuses(entry.dialog)
    }
    /// Its popovers leave its container while that is still in the window:
    /// UIKit's removal would make a field focused in one resign.
    fileprivate func disappearing(_ controller: DialogSheetController) {
        guard let entry = entries.first(where: { $0.controller === controller }), !entry.leaving else { return }
        entry.leaving = true
        presenter?.menus.rehostPopovers()
    }
    /// On screen again (a cancelled swipe, a cover gone): it hosts them again.
    fileprivate func appeared(_ controller: DialogSheetController) {
        guard let entry = entries.first(where: { $0.controller === controller }), entry.leaving else { return }
        entry.leaving = false
        presenter?.menus.rehostPopovers()
    }
    fileprivate func disappeared(_ controller: DialogSheetController) {
        // UIKit clears the presentation links after the appearance callback.
        // Its interactive-dismiss delegate gets first chance to send cancel.
        DispatchQueue.main.async { [weak self, weak controller] in
            guard let self, let controller, controller.presentingViewController == nil,
                  entries.contains(where: { $0.controller === controller && !$0.closing }) else { return }
            for entry in entries.reversed() where !entry.closing && entry.leaving
                && entry.controller.presentingViewController == nil {
                entry.closing = true
                entry.dialog.endEditing(true)
                ended(entry, cancelled: false)
            }
        }
    }
    func presentationControllerDidAttemptToDismiss(_ presentationController: UIPresentationController) {
        guard let entry = entries.first(where: { $0.presented === presentationController.presentedViewController }) else { return }
        presenter?.session?.log("dialog \(entry.dialog.props["id"] ?? "?"): dismissal refused, closedby is none")
    }
    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        guard let entry = entries.first(where: { $0.presented === presentationController.presentedViewController }),
              !entry.closing || entry.retiring else { return }
        resuming.removeAll { $0 === entry }
        entry.cancelled = true
        entry.closing = true
        entry.dialog.endEditing(true)
        // UIKit still uses this hierarchy on its callback stack.
        DispatchQueue.main.async { [weak self] in self?.ended(entry, cancelled: true) }
    }

    func retire(over controller: UIViewController, removing route: NodeView) -> () -> Void {
        resuming = resuming.filter { presenter?.authored($0.dialog, inside: route) != true }
        let affected = entries.filter {
            ViewPresentation.isPresented($0.presented, above: controller)
        }
        for entry in affected where !entry.closing {
            if presenter?.authored(entry.dialog, inside: route) == false {
                entry.focused = (presenter?.pendingFocusNode ?? presenter?.focusedNode).flatMap { presenter?.authored($0, inside: entry.dialog) == true ? $0 : nil }
                resuming.append(entry)
            }
            entry.retiring = true
            entry.closing = true
            if entry.dialog.pressContact?.responderContact?.routesBubbledPress == true { entry.dialog.cancelPressContact() }
            entry.dialog.endEditing(true)
        }
        return { [weak self] in
            guard let self else { return }
            // Unwind accessibility hiding from the top down.
            for entry in affected.reversed() {
                ended(entry, cancelled: false, restoreFocus: resuming.isEmpty)
            }
        }
    }

    /// One at a time: UIKit must finish presenting a sheet before it can present another.
    func resumeAfterRouteDismissal() -> Bool {
        guard let presenter, !presenter.modals.inTransition, !presenter.navigation.inTransition,
              !entries.contains(where: { $0.closing || $0.presented.isBeingPresented || $0.presented.isBeingDismissed }) else { return false }
        while let entry = resuming.first {
            let dialog = entry.dialog
            guard live(dialog), dialog.incarnation == entry.incarnation, entry.parent?.window != nil, dialog.props["semanticTag"] == "dialog",
                  dialog.props["popover"] == nil, !presenter.navigation.isInactiveRoute(containing: dialog),
                  let owner = presenter.menus.controller(for: dialog),
                  owner.viewIfLoaded?.window != nil else {
                resuming.removeFirst()
                presenter.menus.coverClosed()
                continue
            }
            // A busy presenter is temporary; its completion retries the queue.
            guard owner.presentedViewController == nil, !owner.isBeingPresented, !owner.isBeingDismissed else { return false }
            resuming.removeFirst()
            if show(dialog, from: entry.source, over: owner, restoring: entry) { return false }
            presenter.menus.coverClosed()
        }
        return true
    }

    /// After a batch: a dialog that is gone, no longer a dialog, or whose
    /// authored parent left the screen takes its sheet with it; the others
    /// follow their `closedby`.
    func sync() {
        guard let presenter else { return }
        for entry in entries where !entry.closing {
            let dialog = entry.dialog
            let parent = entry.parent
            let shown = parent?.window != nil && parent.map { !presenter.navigation.isInactiveRoute(containing: $0) } == true
            // A top-layer dialog leaving with its exit stays until the exit
            // ends; its dim fades out as the exit begins.
            if exiting(entry) {
                if !entry.backdropLeaving { entry.backdropLeaving = true; entry.controller.fadeBackdrop(to: 0) }
                continue
            }
            if !live(dialog) || dialog.props["semanticTag"] != "dialog" || dialog.props["popover"] != nil || !shown {
                dismiss(entry, animated: false, cancelled: false)
            } else {
                assign(entry.controller, \.isModalInPresentation, refuses(dialog))
                assign(entry.presented, \.isModalInPresentation, refuses(dialog))
                #if os(iOS)
                entry.controller.updateSheet(for: dialog)
                projectBar(entry)
                #endif
                entry.controller.paintBackdrop()
                // Its children's frames came after its own: the overflow the sheet scrolls.
                entry.controller.place()
            }
        }
        // A destroyed dialog leaves a closing sheet at once: its view may be reused.
        for entry in entries where entry.closing && !live(entry.dialog) && entry.dialog.superview === entry.controller.scroller {
            entry.dialog.removeFromSuperview()
        }
    }
    #if os(iOS)
    /// The sheet's navigation bar shows the dialog's header where the
    /// shared rule makes a bar of it (DialogBarIOS.swift); a bar that comes
    /// or goes moves the dialog's block and the sheet's height.
    private func projectBar(_ entry: Entry) {
        guard let presenter, let nav = entry.controller.navigationController else { return }
        let hidden = nav.isNavigationBarHidden
        let large = entry.controller.navigationItem.largeTitleDisplayMode
        _ = presenter.navigation.projectDialogBar(entry.dialog, on: entry.controller)
        if nav.isNavigationBarHidden != hidden || entry.controller.navigationItem.largeTitleDisplayMode != large {
            nav.navigationBar.setNeedsLayout()
            nav.view.setNeedsLayout()
            entry.controller.view.setNeedsLayout()
        }
    }
    #endif

    /// The runner maps a block's viewport rectangle through its used size,
    /// which can exceed the authored dialog's border box.
    func applied(_ op: BatchOp) {
        guard op.payload["op"] as? String == "block",
              let entry = entries.first(where: { $0.dialog.id == op.id && live($0.dialog) }),
              let w = op.payload["w"] as? NSNumber, let h = op.payload["h"] as? NSNumber else { return }
        entry.usedBlock = CGSize(width: w.doubleValue, height: h.doubleValue)
    }

    /// A frame op on an open dialog: the box is the sheet's content, its
    /// origin the sheet's to choose.
    func framed(_ node: NodeView) {
        guard let entry = entries.first(where: { $0.dialog === node }) else { return }
        entry.frame = node.frame
        if node.superview === entry.controller.scroller { entry.controller.fit(node.bounds.size) }
    }
    /// A children op on a dialog's authored parent: the dialog stays in its
    /// sheet, its index kept for its return; one the op drops closes.
    func children(_ parent: UIView, _ wanted: [NodeView]) {
        resuming.removeAll { $0.parent === parent && !wanted.contains($0.dialog) }
        for entry in entries where entry.parent === parent {
            if let i = wanted.firstIndex(where: { $0 === entry.dialog }) { entry.index = i }
            else if !entry.closing, !exiting(entry) { dismiss(entry, animated: false, cancelled: false) }
        }
    }
    /// A top-layer dialog playing its `-exact-exit-animation`, in place.
    private func exiting(_ entry: Entry) -> Bool {
        entry.controller.topLayer && presenter?.isLeaving(entry.dialog) == true && entry.dialog.superview === entry.controller.scroller
    }
    private var resetting = false

    func reset() {
        resetting = true
        defer { resetting = false }
        resuming.removeAll()
        for entry in entries.reversed() where !entry.closing { dismiss(entry, animated: false, cancelled: false) }
        #if os(iOS)
        pendingUnsettledClears.removeAll()
        rolledBackUnsettledClears.removeAll()
        #endif
    }
}

#if os(iOS)
extension DialogSheetController: PaintsSheetSurface {
    /// Its surface, which a live theme edit paints again
    /// (`Presenter.applyThemeTint`): its dim, and a sheet's ground where the
    /// dialog painted none, the platform's (LLP 1115 D2), as a modal route's
    /// is (`ModalController.paintSurface`): the theme's; else, resting below
    /// its large detent in a compact width, nothing, so UIKit draws its
    /// glass (LLP 1141.001 D3); else the system background, which UIKit
    /// elevates in dark mode.
    func paintSurface() {
        guard let view = viewIfLoaded else { return }
        paintBackdrop()
        if topLayer { return }
        let surface = ThemeRoles.color("background", in: view) ?? ThemeRoles.color("Canvas", in: view) ?? (glass ? .clear : .systemBackground)
        if view.backgroundColor != surface { view.backgroundColor = surface }
    }
    private var glass: Bool {
        guard traitCollection.horizontalSizeClass != .regular, let sheet = presentedSheet else { return false }
        return (sheet.selectedDetentIdentifier ?? sheet.detents.first?.identifier) != .large
    }
}

// A sheet a person drags between detents changes its ground with no batch.
extension DialogSheets: UISheetPresentationControllerDelegate {
    /// UIKit calls it only when the person picks the detent: a native change whose sample the owners tell (LLP 1123 D6).
    func sheetPresentationControllerDidChangeSelectedDetentIdentifier(_ sheetPresentationController: UISheetPresentationController) {
        if let presenter { presenter.session?.nativeChange { presenter.owners.awaitSample($0) } }
        if let controller = entries.first(where: { $0.presented.sheetPresentationController === sheetPresentationController })?.controller {
            controller.paintSurface()
            controller.selectedDetentChangedForFit()
        }
    }
}
#endif
#endif
