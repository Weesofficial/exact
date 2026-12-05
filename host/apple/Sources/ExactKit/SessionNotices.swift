// System notices (the app became active, a window moved, a preference
// changed) told to the runtime without the main thread waiting.
// @ref LLP 1027.007 P1
#if canImport(UIKit)
import UIKit
#else
import AppKit
#endif
import ExactCore
import QuartzCore

extension ExactSession {
    func pumpReplies() {
        guard state != .destroyed else { return }
        let began = CACurrentMediaTime()
        let time = now()
        repliesInFlight += 1
        #if DEBUG
        replyPumpsForTests += 1
        #endif
        // Keep parsing, settlement and batch decoding on the existing owner.
        // Publication joins fills and ticks before any later synchronous batch.
        runtime.pumpAsync(now: time) { [weak self] completion in
            self?.publish(.reply, completion)
        }
        replySubmissions.append((CACurrentMediaTime() - began) * 1000)
    }

    #if DEBUG
    /// Tests: a reply the owner answered as cancelled, published as `pumpReplies` publishes one.
    func publishCancelledReplyForTests() {
        repliesInFlight += 1
        replySubmissions.append(0)
        publish(.reply, RuntimeCompletion(lease: runtime.completionLease, batch: Runtime.heldBatch))
    }
    #endif

    func retireReply() -> Double {
        repliesInFlight -= 1
        return replySubmissions.removeFirst()
    }

    func retryActivation(generation replyGeneration: Int) {
        if let p = pendingActivation, p.generation == replyGeneration {
            pendingActivation = nil
            if p.generation == generation {
                activatedGeneration = nil
                firstDrawn(generation: p.generation, token: p.token)
            }
        }
    }

    /// What a system notice tells the runtime (the app became active, a
    /// window moved, a preference changed) while the owner activates the data
    /// source, sent there without main waiting (LLP 1027.007 P1): on a cold
    /// launch iOS posts these at first pixel. The batches land in the owner's
    /// order, before any batch made after them (T4). At any other time a
    /// notice is told at once, so it has taken effect when it returns.
    func tellSoon(_ calls: [(Runtime) -> Batch]) {
        guard !runtime.holds("tellSoon(_:)") else { return } // (a notice a restart's reset sets off: held before it is counted or queued, ResetGate)
        noticesInFlight += calls.count
        runtime.later(calls) { [weak self] batch in self?.publish(.notice, batch) }
    }

    private var postsViewReports: Bool {
        guard ExactEnv.postsLiveWork, clock == nil, !Owner.shared.isServingMain else { return false }
        #if os(macOS)
        // A sheet is begun at the size its layout answers, and the runner reads its place from that layout
        // (LLP 1115.002 D7.5): the reports its making sends are answered in order before its block's, which waits
        // for the owner as every block's report does.
        if presenter.dialogs.preparingSheet { return false }
        #endif
        return ownerInFlight || dataPreparing
    }

    /// Report native bar or tab covers without blocking main while owner work
    /// or startup data activation is in flight (#1375).
    func tellCovers(_ covers: [(UInt32, HostCover?)]) {
        whenIdle(bound: true) { [unowned self] in
            if postsViewReports {
                guard !runtime.holds("coversAsync(_:done:)") else { return }
                let cause = coversCause
                coversInFlight += 1
                runtime.coversAsync(covers) { [weak self] completion in self?.publish(.covers(cause), completion) }
            } else {
                applyUnlessEmpty(runtime.covers(covers))
            }
        }
    }

    /// Report content owners' local insets without blocking main while owner
    /// work or startup data activation is in flight (#1375).
    func tellLocalInsets(_ changes: [(UInt32?, [CGFloat]?)]) {
        whenIdle(bound: true) { [unowned self] in
            if postsViewReports {
                guard !runtime.holds("localInsetsAsync(_:done:)") else { return }
                let cause = coversCause
                coversInFlight += 1
                runtime.localInsetsAsync(changes) { [weak self] completion in self?.publish(.covers(cause), completion) }
            } else {
                applyUnlessEmpty(runtime.localInsets(changes))
            }
        }
    }

    func landedCovers(stale: Bool = false) {
        coversLanding -= 1
        guard stale else { return runWaitingWork() }
        scheduleWaitingWork()
    }

    /// `tellPage` for a notice; at once unless the data source is activating
    /// and this generation's `onLine` reading is known.
    func tellPageSoon() {
        guard booted, state != .destroyed else { return }
        // Hiding or freezing commits synchronously before the lifecycle callback returns.
        guard !PageFacts.frozen, !PageFacts.hidden, dataPreparing, let reads = readsOnLineKnown, reads.generation == generation, !Owner.shared.isServingMain else { return tellPage() }
        #if canImport(UIKit)
        if view?.window?.windowScene?.activationState != .foregroundActive { presenter.supersedePress() }
        #endif
        if clock == nil { dateChanged() } // (queued ahead of the page's facts, as `tellPage` checks first)
        let bits = PageFacts.bits(pageWindow, page: view?.window, readsOnLine: reads.value)
        let font = PageFacts.rootFontSize, scale = PageFacts.displayScale(presenter.viewport)
        tellSoon([{ $0.setPage(bits) }, { $0.setRootFontSize(font) }, { $0.setDisplayScale(scale) }])
    }

    /// @ref LLP 1061 D5, LLP 1156.008.001 A1 — told after every boot, as the date is, and on each
    /// change: invalidate both text engines before `setPreferences` triggers re-layout so neither
    /// paints nor measures with stale fonts or line breaks.
    func tellPreferences() {
        guard booted, state != .destroyed else { return }
        // A callback main serves for the owner can tell the owner nothing (LLP 1072 T5): the preferences wait for the
        // main queue's next turn, and are told as they are then
        if Owner.shared.isServingMain {
            guard !preferencesOwed else { return }
            preferencesOwed = true
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                preferencesOwed = false
                tellPreferences()
            }
            return
        }
        text.invalidatePreferences()
        if let measurer = text.measurer { Owner.shared.sync { measurer.invalidatePreferences() } }
        apply(runtime.setPreferences(preferenceBits()))
        // Increased Contrast changes what every platform colour resolves to; the build channel reports it (LLP 1122 D4).
        reportColors(); app.buildFactsMoved()
        controlTextChanged()
    }

    /// `tellPreferences` for a notice; at once unless the data source is
    /// activating. The colours go with it unless a batch is being applied, as
    /// `reportColors` decides.
    func tellPreferencesSoon() {
        guard booted, state != .destroyed else { return }
        guard dataPreparing, !Owner.shared.isServingMain else { return tellPreferences() }
        text.invalidatePreferences()
        let measurer = text.measurer
        let bits = preferenceBits()
        var calls: [(Runtime) -> Batch] = [{ measurer?.invalidatePreferences(); return $0.setPreferences(bits) }]
        #if os(iOS) || os(tvOS)
        let reports = view?.window != nil
        #else
        let reports = true
        #endif
        if reports, applying || awaitingTree { colorsOwed = true } else if reports {
            let tint = SystemColor.appTint.flatMap { SystemColor.tintPair($0) }
            calls.append { $0.reportColors(tint: tint) }
        }
        tellSoon(calls)
        app.buildFactsMoved()
        controlTextChanged()
    }

    /// @ref LLP 1095 D9 — the platform's resolution of every reference the kernel paints itself, with the app's tint
    /// read here, on main: one for every session (`SystemColor.appTint`), since the table is the process's; a view's
    /// own tint is the host's to paint (`ownTint`).
    func reportColors() {
        guard booted, state != .destroyed else { return }
        #if os(iOS) || os(tvOS)
        // No window, no report: attaching reports (`didMoveToWindow`), before its scheme, so nothing eases from a stand-in blue.
        guard view?.window != nil else { return }
        #endif
        if applying || awaitingTree { colorsOwed = true; return } // a tint the batch being applied set, reported once the batch is in
        // No app tint: `@tint` is left out, and the kernel keeps the last.
        apply(runtime.reportColors(tint: SystemColor.appTint.flatMap { SystemColor.tintPair($0) }))
    }

    /// Recheck appearances seen before the session's trait report.
    func reportDeferredAppearances(first: Bool) {
        let early = unreported
        for id in early {
            // Boot's deferred views may already have a native override.
            if first { unreported.remove(id) }
            if let node = presenter.views[id] { noteAppearance(node); continue }
            #if os(iOS) || os(tvOS)
            if let dark = presenter.flats.appearance(of: id) { noteAppearance(id, dark: dark); continue }
            #endif
            unreported.remove(id)
        }
    }

    /// A view painting motion: when its own appearance is not the one its node's colours resolve by, say so after
    /// the batch (LLP 1062 D4).
    func noteAppearance(_ view: NodeView) { noteAppearance(view.id, dark: view.drawsDark) }
    /// A node painting in `dark`: a view, or a flat leaf in its parent's appearance.
    func noteAppearance(_ id: UInt32, dark: Bool) {
        guard let session = schemeDark else { unreported.insert(id); return }
        #if os(iOS) || os(tvOS)
        // The session's own trait walk is not an independent subtree override.
        if let view, (view.traitCollection.userInterfaceStyle == .dark) != session { unreported.insert(id); return }
        // The session can report before UIKit reaches a deferred child. A
        // colour-table batch may restyle it in between. An authored scheme
        // or a native override already fixes the subtree's appearance.
        if unreported.contains(id), dark != session, !hasAppearanceOverride(id, dark: dark) { return }
        #endif
        unreported.remove(id)
        guard dark != viewDark[id] ?? session else { return }
        viewDark[id] = dark == session ? nil : dark
        if let index = pendingViewDark.firstIndex(where: { $0.0 == id }) {
            pendingViewDark[index] = (id, dark)
        } else {
            pendingViewDark.append((id, dark))
        }
    }

    /// What changed of the view (`Runtime.ViewChange`); the window's size is what every viewport unit resolves against everywhere (LLP 1075.003 §9.11).
    /// `fold`: a fold on the kernel's grid whose rects go with the change (a keyboard's), kept as `segments` keeps one. True where the runtime refused the change whole (`Batch.refused`).
    @discardableResult func view(_ change: Runtime.ViewChange, fold: ViewportFold? = nil) -> Bool {
        var change = change; change.segments = fold?.rects
        guard booted, state != .destroyed, !change.isEmpty else { return false }
        if let screen = change.screen { screenSize = screen }
        let batch = runtime.view(change)
        let refused = batch.refused || batch.held || batch.busy
        let kbRefused = refused || batch.error != nil
        if let fold, batch.error == nil { presenter.fold = fold }
        #if os(iOS) || os(tvOS)
        let blocksOnly = change.screen == nil && change.insets == nil && change.regions == nil
            && change.size == nil && change.segments == nil && change.keyboard == nil && change.aspectFit == nil
        if blocksOnly {
            presenter.owners.applyFromOwners { applyUnlessEmpty(batch, scrolled: true, resized: false) }
        } else {
            applyUnlessEmpty(batch, scrolled: true, resized: change.size != nil)
        }
        #else
        applyUnlessEmpty(batch, scrolled: true, resized: change.size != nil)
        #endif
        if let kb = change.keyboard { recordKeyboardCommit(Double(kb), refused: kbRefused) }
        return refused
    }

    #if os(iOS) || os(tvOS)
    private func hasAppearanceOverride(_ id: UInt32, dark: Bool) -> Bool {
        let node = presenter.views[id] ?? presenter.flats.host(of: id)
        if node?.style["color_scheme"] != nil { return true }
        return Self.styleOverride(above: node, session: view) == (dark ? .dark : .light)
    }

    /// The nearest appearance override on UIKit's trait path up from
    /// `start`, short of anything `session` also inherits from (an override
    /// there is the session's own). In the iOS 17 trait hierarchy a
    /// controller's root view inherits from its controller, a controller from
    /// its parent, a presented one from its presentation controller, and that
    /// from the presenting controller (WWDC23, "Unleash the UIKit trait system").
    private static func styleOverride(above start: UIView?, session: UIView?) -> UIUserInterfaceStyle? {
        func covers(_ view: UIView?) -> Bool {
            guard let view, let session else { return false }
            return session.isDescendant(of: view)
        }
        var at: AnyObject? = start
        while let step = at {
            switch step {
            case let view as UIView:
                if view is UIWindow || covers(view) { return nil }
                if view.overrideUserInterfaceStyle != .unspecified { return view.overrideUserInterfaceStyle }
                if let controller = view.next as? UIViewController, controller.viewIfLoaded === view { at = controller } else { at = view.superview }
            case let controller as UIViewController:
                if covers(controller.viewIfLoaded) { return nil }
                if controller.overrideUserInterfaceStyle != .unspecified { return controller.overrideUserInterfaceStyle }
                // `presentationController` is read only once presented: reading it makes one.
                if let parent = controller.parent { at = parent }
                else if controller.presentingViewController != nil { at = controller.presentationController }
                else { at = controller.viewIfLoaded?.superview }
            case let presentation as UIPresentationController:
                if presentation.traitOverrides.contains(UITraitUserInterfaceStyle.self) { return presentation.traitOverrides.userInterfaceStyle }
                at = presentation.presentingViewController
            default: return nil
            }
        }
        return nil
    }
    #endif
}
