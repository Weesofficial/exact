// The session's clock: the wake for the runner's next deadline, and the
// advance of one already due when a batch lands.
#if canImport(UIKit)
import UIKit
#else
import AppKit
#endif

extension ExactSession {
    // Only explicitly requested frame work keeps the display link running.
    func scheduleClock(due: Double?) {
        if drainingForQuit {
            clockTimer?.invalidate(); clockTimer = nil; clockDue = nil
            frames.timerSoon = false
            frames.run(false)
            return
        }
        let agent = ExactEnv.agentFreezes || clock != nil
        let wake = SessionClockTimer.wake(due: due, now: now(), agent: agent)
        frames.timerSoon = (frames.tasks || timerAdmissions.wantsFrame) && !agent
        // Keep a timer already armed for this deadline; most batches leave it unchanged
        if case .timeout = wake, let armed = clockTimer, armed.isValid, clockDue == due {
            frames.run(frames.hasWork)
            return
        }
        clockTimer?.invalidate()
        clockTimer = nil
        clockDue = nil
        if case .timeout(let delay) = wake {
            clockDue = due
            clockTimer = SessionClockTimer.schedule(after: delay / 1000, tolerance: 0) { [weak self] _ in self?.fireClock() }
        }
        frames.run(frames.hasWork)
    }

    /// `clockTimer`'s advance. One the owner cannot take now (it waits on
    /// a callback on this thread, LLP 1072 T5) is asked again a frame
    /// later, as a frame's would be on the next: nothing else arms the
    /// clock while timers show nothing.
    private func fireClock() {
        guard state != .destroyed, !drainingForQuit else { return }
        clockTimer = nil
        // Queued behind a slice, the driver may have taken the clock since
        whenIdle { [weak self] in
            guard let self, state != .destroyed, !drainingForQuit, clock == nil, !ExactEnv.agentFreezes else { return }
            timerAdmissions.check()
            followOffset()
            // Posted, not waited for; one in flight re-arms the clock as it lands.
            if postsTimerAdvances { if !advanceInFlight { sendAdvance(now: now()) }; return }
            let batch = runtime.advance(now: now())
            guard batch.busy else { applyUnlessEmpty(batch); return }
            guard clockTimer == nil else { return } // a batch since armed its own
            clockTimer = SessionClockTimer.schedule(after: 1.0 / 60) { [weak self] _ in self?.fireClock() }
        }
    }

    /// A deadline already due when a batch lands advances now, in the same
    /// main-thread work, before control goes back to UIKit or AppKit, which
    /// commit what the batch did: a `then` is armed at its answer's time and
    /// runs as its own commit at the next clock advance (LLP 1016.001 D3), so
    /// the frame waited for showed the answer without what its `then` did
    /// (Lexy's sign-in button read "Sign In" between two requests). Not while
    /// the driver owns the clock, a frame task's display link drives the
    /// session, a slice is in flight, or earlier slices are landing ahead of
    /// a batch (the batch, then the advance); those advance as before.
    /// Where timer advances are posted (LLP 1072.000 §4 B), main waits only
    /// for a `then`, a queue's `next` or an answer that is the earliest work
    /// due; what is due after it is posted.
    func advanceIfDue() {
        if drainingForQuit { drainDueQueues(); return }
        guard !advancingDue, !applying, !landing, !waits(.advance), !holdingReports, state != .destroyed, clock == nil, !ExactEnv.agentFreezes,
              !frames.tasks, !ownerInFlight else { return }
        if let due = timerDue, due <= now() {
            advancingDue = true
            defer { advancingDue = false }
            followOffset()
            guard postsTimerAdvances else { applyUnlessEmpty(runtime.advance(now: now())); return }
            let then = runtime.landThenFirst()
            guard !then.held else { return } // (over a reset: ResetGate replays it)
            applyUnlessEmpty(then)
            if state != .destroyed, !ownerInFlight, let due = timerDue, due <= now() { sendAdvance(now: now()); return }
        }
        if state != .destroyed, !ownerInFlight { shareHost.claimPending(self) }
    }

    /// Land zero-wait reactive commits (`change`, `then`, `next`) synchronously
    /// during UIKit background entry without moving the clock or firing elapsed
    /// timers, so hidden-state covers render before the app-switcher snapshot.
    #if canImport(UIKit)
    func landDueForBackground() {
        guard booted, state != .destroyed, !drainingForQuit, !advancingDue, !applying, !landing, !holdingReports else { return }
        advancingDue = true
        defer { advancingDue = false }
        if clock == nil { followOffset() }
        for _ in 0..<16 {
            guard state != .destroyed, let due = timerDue, due <= now() else { break }
            let beforeSeq = newestApplied?.seq?.1
            let batch = runtime.landThen()
            guard !batch.held, !batch.busy else { break }
            let hadWork = !changesNothing(batch) || batch.seq != nil || !batch.journal.isEmpty
            applyUnlessEmpty(batch)
            if !hadWork && newestApplied?.seq?.1 == beforeSeq { break }
            if batch.error != nil { break }
        }
    }
    #endif

    /// A timer advance on the owner, not waited for (LLP 1072.000 §4 B):
    /// its batch lands in the owner's order, a main-queue turn after the
    /// owner made it, and until then a frame shows the last batch applied.
    /// One is in flight at a time. `frame`: a display frame's, with its
    /// frame tasks (LLP 1073 D5). The commit samples the live clock when the
    /// owner runs it, as one main waited for does.
    func sendAdvance(now: Double, frame: Double? = nil) {
        advanceInFlight = true
        runtime.advanceAsync(now: now, frame: frame, admitted: timerAdmissions.enabled, capture: frameHealth.captureID, measureFrame: frameHealth.enabled && clock == nil) { [weak self] batch in self?.publish(.advance, batch) }
    }

    /// A frame's tick on the owner, not waited for: motion sampled at this
    /// frame lands with the next main-queue turn (LLP 1072 §7.1).
    func sendTick(now: Double, frame: Double? = nil, presentOnly: Bool = false) {
        tickInFlight = true
        runtime.tickAsync(now: now, frame: frame, capture: frameHealth.captureID, measureFrame: frameHealth.enabled && clock == nil,
                          presentOnly: presentOnly) { [weak self] batch in self?.publish(.tick, batch) }
    }
}
