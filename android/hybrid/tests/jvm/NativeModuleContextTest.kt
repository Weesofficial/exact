package exact.android

import android.view.Choreographer
import java.util.ArrayDeque
import kotlin.math.abs

private fun requireTrue(cond: Boolean, msg: () -> String) {
    if (!cond) throw AssertionError(msg())
}

private fun requireEquals(expected: Any?, actual: Any?, label: String) {
    if (expected != actual) throw AssertionError("$label: expected <$expected>, got <$actual>")
}

private fun requireClose(expected: Float, actual: Float, tol: Float, label: String) {
    if (abs(expected - actual) > tol) {
        throw AssertionError("$label: expected $expected +/- $tol, got $actual")
    }
}

/** An [ExactModuleContext]'s frames and timers: scheduling from inside a callback, closing, and two sessions apart. */
internal fun testModuleContextLifecycleReentrantSchedulingAndIsolation() {
    // Queued fake scheduler detects duplicate Choreographer.postFrameCallback calls.
    class QueuedFakeScheduler {
        val timers = LinkedHashMap<Runnable, Long>()
        val frameQueue = ArrayDeque<Choreographer.FrameCallback>()
        val mainQueue = ArrayDeque<() -> Unit>()
        var deferMain = false

        fun makeContext(): ExactModuleContext = ExactModuleContext(
            postDelayedHook = { ms, r -> timers[r] = ms },
            removeCallbacksHook = { r -> timers.remove(r) },
            scheduleFrameHook = { cb -> frameQueue.addLast(cb) },
            cancelFrameHook = { cb -> frameQueue.remove(cb) },
            postMainHook = { block ->
                if (deferMain) mainQueue.addLast(block) else block()
            },
        )

        fun drainMain() {
            while (mainQueue.isNotEmpty()) mainQueue.removeFirst().invoke()
        }

        fun stepFrame(nanos: Long) {
            val n = frameQueue.size
            for (i in 0 until n) {
                frameQueue.removeFirst().doFrame(nanos)
            }
        }
    }

    val schedA = QueuedFakeScheduler()
    val schedB = QueuedFakeScheduler()
    val ctxA = schedA.makeContext()
    val ctxB = schedB.makeContext()

    val ticksA = ArrayList<ExactFrameTick>()
    val chainedTicks = ArrayList<ExactFrameTick>()
    val ticksB = ArrayList<ExactFrameTick>()
    lateinit var t2: ExactTicket
    var tChained: ExactTicket? = null
    var t2Hits = 0
    val t1 = ctxA.frames { tick ->
        ticksA.add(tick)
        // Re-entrant frames() registration during doFrame must NOT double-schedule or zero dt.
        if (ticksA.size == 1) {
            tChained = ctxA.frames { chainedTicks.add(it) }
        }
        if (ticksA.size == 2) t2.stop()
    }
    t2 = ctxA.frames { t2Hits++ }
    val tb = ctxB.frames { ticksB.add(it) }

    requireEquals(1, schedA.frameQueue.size, "initial queue has exactly 1 frame callback")
    schedA.stepFrame(10_000_000L) // 10 ms, dt = 0; registers chained callback re-entrantly
    requireEquals(1, schedA.frameQueue.size, "re-entrant frames() must NOT double-schedule")
    schedA.stepFrame(26_000_000L) // 26 ms, dt = 16 -> preserves dt and stops t2 mid-frame
    requireEquals(1, schedA.frameQueue.size, "still exactly 1 frame callback queued")
    requireEquals(2, ticksA.size, "session A received 2 ticks")
    requireClose(0f, ticksA[0].dt.toFloat(), 0.001f, "first dt")
    requireClose(16f, ticksA[1].dt.toFloat(), 0.001f, "second dt preserved after re-entrant frames()")
    requireEquals(1, chainedTicks.size, "chained callback ran on second frame")
    requireClose(16f, chainedTicks[0].dt.toFloat(), 0.001f, "chained callback got dt=16")
    requireEquals(1, t2Hits, "t2 stopped mid-frame before second callback")

    // Worker-thread frames()/stop() marshalling: stop() before main runs suppresses registration.
    schedA.deferMain = true
    var workerHits = 0
    val workerTicket = ctxA.frames { workerHits++ }
    workerTicket.stop()
    schedA.drainMain()
    schedA.deferMain = false
    schedA.stepFrame(42_000_000L)
    requireEquals(0, workerHits, "worker-cancelled ticket never fires")

    // Worker-thread stop() on an already-installed frame callback suppresses delivery even
    // before the queued main-thread removal executes.
    var racedHits = 0
    val racedTicket = ctxA.frames { racedHits++ }
    schedA.deferMain = true
    racedTicket.stop() // removal is queued on mainQueue, NOT drained yet
    schedA.stepFrame(58_000_000L)
    requireEquals(0, racedHits, "atomic stopped guard blocks delivery before queued removal runs")
    schedA.drainMain()
    schedA.deferMain = false

    // SharedNativeModuleState pre-ack event buffering: discard drops uncommitted events; flush delivers them.
    val deliveredEvents = ArrayList<String>()
    val shared = SharedNativeModuleState(
        moduleFactory = { ctx -> object : ExactModule(ctx) {} },
        moduleContext = schedA.makeContext(),
    )
    shared.deferringEvents = true
    shared.enqueueEvent { deliveredEvents.add("dropped-on-refuse") }
    requireEquals(0, deliveredEvents.size, "buffered event must not deliver before settlement")
    shared.discardPendingEvents()
    requireEquals(0, deliveredEvents.size, "discarded event never delivers")

    shared.deferringEvents = true
    shared.enqueueEvent { deliveredEvents.add("committed-load") }
    requireEquals(0, deliveredEvents.size, "still buffered until flush")
    shared.flushPendingEvents()
    requireEquals(listOf("committed-load"), deliveredEvents, "flushed event delivers after settlement")

    // Worker-thread enqueue while deferringEvents==true must marshal to mainQueue without
    // mutating pendingEvents on the caller thread, then deliver safely on main.
    shared.deferringEvents = true
    schedA.deferMain = true
    shared.enqueueEvent { deliveredEvents.add("worker-deferred") }
    requireEquals(0, shared.pendingEvents.size, "worker call must not mutate pendingEvents off-main")
    requireEquals(1, schedA.mainQueue.size, "worker call marshaled onto mainQueue")
    shared.flushPendingEvents()
    schedA.drainMain()
    schedA.deferMain = false
    requireEquals(
        listOf("committed-load", "worker-deferred"),
        deliveredEvents,
        "worker event delivers cleanly once main queue drains after flush",
    )
    shared.close()

    // Throwing `views` getter destroys the candidate and leaves SharedNativeModuleState clean for retry.
    var viewsAttempt = 0
    var destroyedCandidates = 0
    val retryShared = SharedNativeModuleState(
        moduleFactory = { ctx ->
            object : ExactModule(ctx) {
                override val views: Map<String, ExactNativeFactory>
                    get() {
                        viewsAttempt++
                        if (viewsAttempt == 1) throw IllegalStateException("transient views getter failure")
                        return emptyMap()
                    }
                override fun destroy() {
                    destroyedCandidates++
                }
            }
        },
        moduleContext = schedA.makeContext(),
    )
    var getterThrew = false
    try {
        retryShared.ensureModule()
    } catch (_: IllegalStateException) {
        getterThrew = true
    }
    requireTrue(getterThrew) { "first ensureModule() must propagate throwing views getter" }
    requireEquals(1, destroyedCandidates, "failed candidate module must be destroyed")
    requireEquals(null, retryShared.module, "failed module must not stay cached")
    retryShared.ensureModule()
    requireTrue(retryShared.module != null && retryShared.factories != null) { "retry succeeds cleanly" }
    retryShared.close()

    // Pause cancels frame callback; resume re-schedules with reset dt=0.
    ctxA.onPause()
    requireEquals(0, schedA.frameQueue.size, "pause cancels scheduled frame")
    ctxA.onResume()
    requireEquals(1, schedA.frameQueue.size, "resume re-schedules active frame loop")
    schedA.stepFrame(100_000_000L)
    requireClose(0f, ticksA.last().dt.toFloat(), 0.001f, "post-resume dt resets to 0")

    // Timer scheduling and cancellation before firing.
    var fired = 0
    var cancelledFired = 0
    val okTimer = ctxA.after(50.0) { fired++ }
    val dropTimer = ctxA.after(25.0) { cancelledFired++ }
    val droppedRunnable = schedA.timers.keys.last()
    dropTimer.stop()
    requireEquals(1, schedA.timers.size, "cancelled timer removed from scheduler")
    droppedRunnable.run()
    requireEquals(0, cancelledFired, "cancelled timer never fires")
    val okRunnable = schedA.timers.keys.first()
    schedA.timers.remove(okRunnable)
    okRunnable.run()
    requireEquals(1, fired, "active timer fires once")
    okTimer.stop()

    // Closing session A clears its timers/frames without touching session B (P12).
    var afterCloseFired = 0
    ctxA.after(10.0) { afterCloseFired++ }
    ctxA.close()
    requireEquals(0, schedA.timers.size, "close cancels pending timers")
    requireEquals(0, schedA.frameQueue.size, "close cancels frame loop")
    ctxA.after(10.0) { afterCloseFired++ }
    requireEquals(0, schedA.timers.size, "post-close after is no-op")
    requireEquals(0, afterCloseFired, "post-close callback never fires")

    requireEquals(1, schedB.frameQueue.size, "session B frame loop still active after session A close")
    schedB.stepFrame(50_000_000L)
    requireEquals(1, ticksB.size, "session B still ticks")
    t1.stop()
    tChained?.stop()
    tb.stop()
    ctxB.close()
}
