// The work a session runs when idle (`whenIdle`), in the order asked, across slices and cover reports in flight (LLP 1072 §3).
import Foundation

extension ExactSession {
    /// A native report runs between batches and outside in-flight slices or cover reports so its answer can apply before
    /// the next report reads the view. View reports expire after reset; executor work survives a plan commit.
    package func whenIdle(bound: Bool = false, _ work: @escaping () -> Void, cancelled: (() -> Void)? = nil) {
        idle((bound ? viewsEpoch : nil, work, cancelled, coversCause))
    }
    private func idle(_ item: IdleWork) {
        if state == .destroyed || (item.views != nil && item.views != viewsEpoch) { item.cancelled?(); return }
        #if os(iOS) || os(tvOS)
        landInsideAnimation()
        #endif
        if fillInFlight || fillLanding || coversInFlight > 0 || coversLanding > 0 || insideApply || landing || draining || !afterFill.isEmpty { afterFill.append(item) }
        else { item.work() }
    }

    #if os(iOS) || os(tvOS)
    /// Land the owner's work in flight before a report made inside an animation UIKit has open, waiting for it as a
    /// synchronous call does (LLP 1072 T2, T4), so the report is told and answered inside the animation and the views
    /// its answer moves go with UIKit's own (`Presenter.moveOrPlace`), as a hand-built view laid out in
    /// `viewDidLayoutSubviews` does. Queued behind that work, the answer comes a turn later and its views jump. Work
    /// being applied runs the report as it ends, still inside the animation. Main does not wait out the data source's
    /// activation (LLP 1027.007 P1): a report made during it is answered after the animation's block.
    private func landInsideAnimation() {
        guard Presenter.animationMayBeOpen, !insideApply, !landing, !draining, !dataPreparing, !Owner.shared.isServingMain else { return }
        drainFill()
    }
    #endif

    /// A stale slice waits for its replacement tree. A drain that used its turn resumes on the next one.
    func scheduleWaitingWork() {
        guard !idleScheduled, !afterFill.isEmpty else { return }
        idleScheduled = true
        DispatchQueue.main.async { [weak self] in
            self?.idleScheduled = false
            self?.runWaitingWork()
        }
    }

    /// Run the work that waited, and what it asks meanwhile, in order, until none is left or a slice or cover report is
    /// in flight. A drain runs a thousand at most, so work that keeps asking for more cannot hold main without end; the
    /// rest runs next turn, unsettled for reads and the frame until then. A drain asked inside one (a slice landed by
    /// work it runs) leaves the queue to it, which runs the rest after that work. `destroy` cancels what is left.
    func runWaitingWork() {
        guard !draining, !insideApply, !landing, !holdingReports else { return }
        if !idleScheduled, !afterFill.isEmpty { drainWaitingWork() }
        callOut()
    }
    private func drainWaitingWork() {
        draining = true; defer { draining = false }
        var ran = 0
        while !fillInFlight, !fillLanding, coversInFlight == 0, coversLanding == 0, !afterFill.isEmpty {
            guard ran < 1_000 else { log("The session's waiting work did not empty in 1,000 runs; the rest runs on the main queue's next turn"); return scheduleWaitingWork() }
            ran += 1
            let item = afterFill.removeFirst()
            if state == .destroyed || (item.views != nil && item.views != viewsEpoch) { item.cancelled?() } else { inCoversChain(item.cause, item.work) }
        }
    }

    /// Run `work` outside what is being applied and what waits for it, in the order asked: at once, or as the last of those
    /// ends. A hatch's `changed` runs so: UIKit may lay views out there in an animation it opens, and the reports that layout
    /// makes are then told and answered inside it.
    package func afterApplying(_ work: @escaping () -> Void) {
        guard insideApply || landing || draining || callingOut else { return work() }
        outside.append(work)
    }
    private func callOut() {
        // Re-entry: the loop already running drains `outside`, so it runs what this call would
        guard !callingOut else { return }
        callingOut = true; defer { callingOut = false }
        while !insideApply, !landing, !draining, !outside.isEmpty { outside.removeFirst()() }
    }
}
