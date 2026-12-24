package exact.android

import android.system.Os
import android.system.OsConstants
import java.io.File
import java.util.concurrent.Callable
import java.util.concurrent.Executor
import java.util.concurrent.Executors
import java.util.concurrent.Future
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Lossless, teardown-safe single-thread owner-lane coordinator (`LLP 1247.000` D3).
 *
 * - Never drops HTTP completions, discrete inputs, field edits, or `onSaveInstanceState`.
 * - Coalesces idempotent `scheduleDrain` nudges via [drainScheduled].
 * - Fences `onDestroy` cleanly: [close] atomically stops accepting new posts, enqueues the
 *   final owner-thread teardown block after all previously accepted FIFO tasks, and shuts
 *   down the executor without throwing [RejectedExecutionException] to late UI/network callbacks.
 */
internal class OwnerGate(threadName: String) : Executor {
    private val executor = Executors.newSingleThreadExecutor { r ->
        // Android runs this priority at its urgent display level.
        Thread(r, threadName).apply { priority = Thread.MAX_PRIORITY }
    }
    private val closed = AtomicBoolean(false)
    private val drainScheduled = AtomicBoolean(false)
    private val lock = Any()
    private var awake = false
    private val fastCores by lazy(LazyThreadSafetyMode.NONE) { fastCoreMask(coreCapacities()) }

    fun isClosed(): Boolean = closed.get()

    override fun execute(command: Runnable) {
        post(command)
    }

    /** Post a FIFO task on the owner thread; returns false (no-op) once closed. */
    fun post(block: Runnable): Boolean {
        synchronized(lock) {
            if (closed.get()) return false
            return try {
                executor.execute(block)
                true
            } catch (_: RejectedExecutionException) {
                false
            }
        }
    }

    /**
     * Move to the fast cores for the turns a touch or key is about to ask for. The scheduler may
     * wake a thread that has slept on a slow core, where a turn takes about three times as long.
     */
    fun wake() = runOnCores(fast = true)

    /** Let the scheduler choose the core again. */
    fun rest() = runOnCores(fast = false)

    private fun runOnCores(fast: Boolean) {
        if (awake == fast) return
        awake = fast
        post { if (fastCores != 0L) Native.runOnCores(if (fast) fastCores else ALL_CORES) }
    }

    /** Coalesce redundant drain nudges into at most one queued drain task. */
    fun scheduleDrain(drain: () -> Unit): Boolean {
        if (closed.get()) return false
        if (!drainScheduled.compareAndSet(false, true)) return true
        val ok = post {
            drainScheduled.set(false)
            if (!closed.get()) {
                drain()
            }
        }
        if (!ok) {
            drainScheduled.set(false)
        }
        return ok
    }

    /** Run a synchronous query (such as `onSaveInstanceState` nav export), returning null once closed. */
    fun <T> submitSync(block: () -> T): T? {
        val future: Future<T> = synchronized(lock) {
            if (closed.get()) return null
            try {
                executor.submit(Callable { block() })
            } catch (_: RejectedExecutionException) {
                return null
            }
        }
        return try {
            future.get()
        } catch (_: Throwable) {
            null
        }
    }

    /**
     * Permanently close admission, run [finalOwnerTask] as the last FIFO task on the owner thread
     * (after any already-queued boot/input tasks), and shut down the executor cleanly.
     */
    fun close(finalOwnerTask: () -> Unit) {
        synchronized(lock) {
            if (!closed.compareAndSet(false, true)) return
            try {
                executor.execute(finalOwnerTask)
            } catch (_: RejectedExecutionException) {
            }
            executor.shutdown()
        }
    }
}

private const val ALL_CORES = -1L

/** How long the owner stays on the fast cores after the last touch or key. A fling ends sooner. */
internal const val AWAKE_MS = 3_000L

/** Each core's relative speed, or 0 for a core that is off or whose speed the kernel does not say. */
private fun coreCapacities(): List<Int> =
    List(Os.sysconf(OsConstants._SC_NPROCESSORS_CONF).toInt().coerceIn(0, Long.SIZE_BITS)) {
        runCatching { File("/sys/devices/system/cpu/cpu$it/cpu_capacity").readText().trim().toInt() }.getOrDefault(0)
    }

/**
 * The cores faster than half the fastest one, as a bit mask. It is 0, for no preference, when that
 * is every core, or a single one that the UI thread would have to share.
 */
internal fun fastCoreMask(capacities: List<Int>): Long {
    val half = (capacities.maxOrNull() ?: 0) / 2
    val mask = capacities.foldIndexed(0L) { core, mask, capacity ->
        if (capacity > half) mask or (1L shl core) else mask
    }
    return if (mask.countOneBits() in 2 until capacities.size) mask else 0L
}

// A decoded whole frame will sync its dialogs before the UI can draw.
internal inline fun <T> decodeScene(
    scheme: Boolean?,
    decode: () -> T,
    show: (dark: Boolean, syncingDialogs: Boolean) -> Unit,
    refuse: (Throwable) -> T,
): T {
    val commands = try {
        decode()
    } catch (error: Throwable) {
        return refuse(error)
    }
    if (scheme != null) show(scheme, true)
    return commands
}

// All presenters must apply the scene before the owner acknowledges it (LLP 1247.000 D2).
internal inline fun publishAppliedScene(
    isPosOnly: Boolean,
    hasNativeViews: Boolean,
    hasFields: Boolean,
    hasCommands: Boolean,
    commitPlacement: () -> Unit,
    applyAuthoredScroll: () -> Unit,
    syncImages: () -> Unit,
    syncVideo: () -> Unit,
    syncGestures: () -> Unit,
    syncDialogs: () -> Unit,
    syncFields: () -> Unit,
    applyCommands: () -> Unit,
    registerSplashExit: () -> Unit,
    updateCanvas: () -> Unit,
    finishAndAcknowledge: () -> Unit,
) {
    if (!isPosOnly) {
        commitPlacement()
        applyAuthoredScroll()
    }
    syncImages()
    // The first video projection needs the same translation sample as the canvas.
    val syncPlain = !isPosOnly && !hasNativeViews
    if (syncPlain) syncGestures()
    syncVideo()
    if (syncPlain) syncDialogs()
    if (hasFields) syncFields()
    if (!isPosOnly && hasCommands) applyCommands()
    registerSplashExit()
    updateCanvas()
    finishAndAcknowledge()
}

internal enum class DrainOutcome {
    IDLE,
    WITHHELD,
    DELTA,
}

internal class OwnerSettleWaiter(
    @JvmField var targetAckSeq: Long,
    @JvmField var followUpAllowed: Boolean,
    @JvmField val action: () -> Unit,
)

internal fun ArrayList<OwnerSettleWaiter>.takeReadyOnDelta(
    settledFlightSeq: Long,
    newFlightSeq: Long,
): ArrayList<() -> Unit>? {
    if (isEmpty() || settledFlightSeq <= 0L) return null
    val ready = ArrayList<() -> Unit>(size)
    var i = 0
    while (i < size) {
        val w = this[i]
        if (w.targetAckSeq <= settledFlightSeq) {
            if (w.followUpAllowed) {
                // A cancel handler can close a dialog after acknowledgement. Wait for
                // that publication once so unrelated updates cannot stall the callback.
                w.targetAckSeq = newFlightSeq
                w.followUpAllowed = false
                i++
            } else {
                ready.add(w.action)
                removeAt(i)
            }
        } else {
            i++
        }
    }
    return ready
}

internal fun ArrayList<OwnerSettleWaiter>.takeReadyOnNoDelta(
    settledFlightSeq: Long,
    pending: Boolean,
    inFlight: Boolean,
): ArrayList<() -> Unit>? {
    if (isEmpty() || (pending && !inFlight)) return null
    val ready = ArrayList<() -> Unit>(size)
    var i = 0
    while (i < size) {
        val w = this[i]
        if (!inFlight || (settledFlightSeq > 0L && w.targetAckSeq <= settledFlightSeq)) {
            ready.add(w.action)
            removeAt(i)
        } else {
            i++
        }
    }
    return ready
}

/** The handler always delivers. A pending frame may take the same results first. */
internal class OwnerResults(private val wake: (Runnable) -> Unit) {
    @Volatile private var ready: Batch? = null

    private inner class Batch(val first: Runnable) : Runnable {
        var rest: ArrayList<Runnable>? = null

        override fun run() {
            synchronized(this@OwnerResults) {
                if (ready !== this) return
                ready = null
            }
            // Code run here may post another result. It gets a separate wake.
            first.run()
            rest?.forEach { it.run() }
        }
    }

    fun post(action: Runnable) {
        val batch = synchronized(this) {
            val current = ready
            if (current != null) {
                val tail = current.rest ?: ArrayList<Runnable>().also { current.rest = it }
                tail.add(action)
                return
            }
            Batch(action).also { ready = it }
        }
        wake(batch)
    }

    fun beforeDraw() {
        ready?.run()
    }
}

// A withheld edit waits for the publication after the one already in flight.
internal class FieldResults(private val destroyed: () -> Boolean) {
    private val waiting = ArrayDeque<Result>(8)

    inner class Result(
        val targetSeq: Long,
        private val generation: Int,
        private val accepted: Boolean,
        private val queued: Boolean,
        private val onSettled: FieldSettlement,
    ) : Runnable {
        override fun run() {
            if (destroyed()) return
            if (targetSeq > 0L) waiting.addLast(this) else deliver()
        }

        fun deliver() = onSettled(generation, accepted, queued)
    }

    fun flushThrough(seq: Long) {
        while (waiting.isNotEmpty() && waiting.first().targetSeq <= seq) {
            waiting.removeFirst().deliver()
        }
    }
}
