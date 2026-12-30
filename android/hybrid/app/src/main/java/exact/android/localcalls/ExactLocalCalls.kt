package exact.android

import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.TransactionTooLargeException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine
import kotlin.coroutines.suspendCoroutine

internal const val EXACT_LOCAL_CALLS = true
internal typealias LocalCallSlot = LocalCalls
internal fun localCallHost(context: Activity) = LocalCalls(context)

/**
 * The number of the failure's code in `jni.rs`, or 0. The system wraps its own refusal of a
 * transaction in a `RuntimeException`.
 */
private fun failure(error: Throwable?) = when {
    error is ExactTargetGone -> 1
    error is TransactionTooLargeException || error?.cause is TransactionTooLargeException -> 2
    error is ExactPermissionDenied -> 3
    error is ExactCallFailure -> 4
    else -> 0
}

/** Implemented by the generated, isolated Kotlin library. */
interface ExactOperationEntry {
    interface Bearer {
        fun value(): String?
        fun refresh(done: (signedOut: Boolean) -> Unit)
    }

    fun authorization(name: String, url: String): Bearer? = null

    /** A null entry runs on the worker and has no presenter. */
    fun presentation(packageId: String, operation: String): Set<String>?

    /** Names the permissions an ordinary call can request if a press started it. */
    fun prompts(packageId: String, operation: String, slot: ExactPromptSlot) = Unit

    suspend fun invoke(
        context: ExactModuleContext,
        packageId: String,
        operation: String,
        arguments: ByteArray,
        command: ExactCommand,
    ): ByteArray

    suspend fun emitSample(context: ExactModuleContext, bytes: ByteArray, latest: Boolean) {
        if (latest) context.publishLatest(bytes) else checkNotNull(context.publish)(bytes)
    }
}

/** R8 drops the permission request from an app whose generated code never calls [allow]. */
class ExactPromptSlot internal constructor(
    private val calls: LocalCalls,
    private val id: Long,
    private val activation: Long,
    private val observed: Long,
    private val lease: ExactModuleContext,
) {
    fun allow(names: Set<String>) = calls.permit(id, activation, observed, lease, names)
}

/** The worker can outlive the activity until an SDK resumes. Only the owner can deliver a reply. */
internal class LocalCalls(context: Activity) {
    private val presentation = ExactPresentationGate()
    private var permissionReply: Continuation<Map<String, Boolean>>? = null
    private var activityReply: Continuation<ExactActivityResult>? = null
    /** Owns what the module's calls, streams and views share. */
    val moduleContext = ExactModuleContext(androidContext = context).also {
        it.stopped = true
        it.onPause()
    }
    private val leases = ConcurrentHashMap<Long, ExactModuleContext>()
    private val worker = Executors.newSingleThreadExecutor()
    private val provider = lazy {
        Class.forName("exact.android.app.GeneratedLocalCalls").getDeclaredConstructor().newInstance() as ExactOperationEntry
    }
    private val entry by provider
    fun authorization(name: String, url: String) = entry.authorization(name, url)
    private var published: CommandTargets = emptyMap()
    private val deferred = ArrayList<(CommandTargets?) -> Unit>()

    fun notifySignedOut(handle: Long, now: Long) = signedOut(handle, now)
    private external fun signedOut(handle: Long, now: Long): Boolean
    private external fun take(handle: Long): ByteArray?
    private external fun complete(handle: Long, id: Long, reply: ByteArray?, failure: Int, now: Long): Boolean

    private external fun sample(handle: Long, id: Long, sequence: Long, bytes: ByteArray, now: Long): Int

    fun restoreRequests(state: Bundle?) {
        presentation.restore(state?.getInt("exact.modules.nextCode") ?: 0)
    }

    fun saveRequests(state: Bundle) {
        state.putInt("exact.modules.nextCode", presentation.nextCode)
    }

    fun activityResult(code: Int, result: Int, data: Intent?): Boolean {
        if (!presentation.take(code, null)) return false
        presentation.deliverWhenResumed(leases) {
            val reply = activityReply
            activityReply = null
            reply?.resumeWith(Result.success(ExactActivityResult(result, data)))
        }
        return true
    }

    fun permissionResult(code: Int, names: Array<out String>, grants: IntArray): Boolean {
        val returned = names.toSet()
        val matched = if (names.isEmpty()) presentation.cancelPermission(code)
            else returned.size == names.size && presentation.take(code, returned)
        if (!matched) return false
        // Android can answer in a different order, or interrupt the prompt without an answer.
        val result = if (names.isEmpty() || grants.size != names.size) {
            Result.failure(SecurityException("Permission request interrupted"))
        } else {
            Result.success(names.indices.associate { names[it] to (grants[it] == PackageManager.PERMISSION_GRANTED) })
        }
        presentation.deliverWhenResumed(leases) {
            val reply = permissionReply
            permissionReply = null
            reply?.resumeWith(result)
        }
        return true
    }

    private fun releasePresentation(id: Long, activity: Activity) {
        if (!presentation.release(id) { code ->
            runCatching { activity.finishActivity(code) }
        }) return
        val permission = permissionReply
        val request = activityReply
        permissionReply = null
        activityReply = null
        permission?.resumeWith(Result.failure(IllegalStateException("Permission request retired")))
        request?.resumeWith(Result.failure(IllegalStateException("Activity request retired")))
    }

    private fun authorize(
        id: Long, activation: Long, observed: Long, lease: ExactModuleContext, permissions: Set<String>,
    ) {
        val activity = lease.requireAndroidContext() as Activity
        check(leases[id] === lease && !activity.isFinishing && !activity.isDestroyed)
        if (!presentation.acquire(id, activation, observed)) {
            throw SecurityException("Presentation needs a foreground user action")
        }
        lease.onStop { releasePresentation(id, activity) }
        lease.permissions = { requested ->
            check(permissions.containsAll(requested)) { "Undeclared Android permission" }
            suspendCoroutine { callback ->
                lease.postMain {
                    runCatching {
                        check(leases[id] === lease)
                        val code = presentation.begin(id, requested)
                        permissionReply = callback
                        activity.requestPermissions(requested.toTypedArray(), code)
                    }.onFailure {
                        if (permissionReply === callback) releasePresentation(id, activity)
                        else callback.resumeWith(Result.failure(it))
                    }
                }
            }
        }
        lease.launch = { intent ->
            suspendCoroutine { callback ->
                lease.postMain {
                    runCatching {
                        check(leases[id] === lease)
                        val code = presentation.begin(id, null)
                        activityReply = callback
                        try {
                            activity.startActivityForResult(intent, code)
                        } catch (error: Exception) {
                            // The request never started. Retirement has no activity to finish.
                            presentation.take(code, null)
                            throw error
                        }
                    }.onFailure {
                        if (activityReply === callback) releasePresentation(id, activity)
                        else callback.resumeWith(Result.failure(it))
                    }
                }
            }
        }
    }

    /** An ordinary call holds the presentation slot only while its permission dialog is open. */
    internal fun permit(
        id: Long, activation: Long, observed: Long, lease: ExactModuleContext, names: Set<String>,
    ) {
        lease.permissions = { requested ->
            val activity = lease.requireAndroidContext() as Activity
            suspendCoroutine { ready ->
                lease.postMain {
                    ready.resumeWith(runCatching { authorize(id, activation, observed, lease, names) })
                }
            }
            // Every reply arrives on the main thread.
            try { checkNotNull(lease.permissions)(requested) } finally { releasePresentation(id, activity) }
        }
    }

    fun pauseCalls() {
        presentation.pause()
        moduleContext.onPause()
        for (lease in leases.values) lease.onPause()
    }
    fun resumeCalls() {
        moduleContext.onResume()
        for (lease in leases.values) lease.onResume()
        presentation.resume()
    }
    fun stopCalls(stopped: Boolean) { moduleContext.stopped = stopped }
    fun closeCalls() {
        worker.shutdownNow()
        if (provider.isInitialized()) (entry as? AutoCloseable)?.close()
        moduleContext.close()
        for (lease in leases.values) lease.close()
        leases.clear()
    }

    fun publishTargets(targets: CommandTargets?) {
        published = targets.orEmpty()
        if (deferred.isEmpty()) return
        val batch = deferred.toList()
        deferred.clear()
        for (send in batch) send(targets)
    }

    fun refreshTargets(targets: CommandTargets) {
        published = targets
    }

    private fun retire(id: Long, expected: ExactModuleContext? = leases[id]): Boolean {
        if (expected == null || !leases.remove(id, expected)) return false
        expected.retire()
        return true
    }

    private fun issue(
        ticket: Long,
        lease: ExactModuleContext,
        before: CommandTargets,
        after: CommandTargets?,
    ): ExactCommand = { tag, id, op, args ->
        val key = tag to id
        val (token, command) = after?.get(key) ?: throw ExactTargetGone()
        before[key]?.let { if (it.first !== token) throw ExactTargetGone() }
        suspendCoroutine { continuation ->
            moduleContext.postMain {
                continuation.resumeWith(runCatching {
                    lease.ifCurrent(ticket, leases) { command(op, args) }
                })
            }
        }
    }

    fun drainCalls(h: Long, owner: OwnerGate, handle: () -> Long, now: () -> Long, pending: Boolean, drain: () -> Unit) {
        val frame = ByteBuffer.wrap(take(h) ?: return).order(ByteOrder.LITTLE_ENDIAN)
        fun text() = ByteArray(frame.int).also { frame.get(it) }.decodeToString(throwOnInvalidSequence = true)
        while (frame.hasRemaining()) {
            val size = frame.int
            val end = frame.position() + size
            val id = frame.long
            if (id < 0L) {
                if (frame.position() == end) {
                    retire(-id)
                } else {
                    frame.position(end)
                    leases[-id]?.let {
                        it.orphaned = true
                        it.orphan?.invoke()
                    }
                }
                continue
            }
            val activation = frame.long
            val observed = presentation.generation
            val pkg = text()
            val op = text()
            val args = ByteArray(end - frame.position()).also { frame.get(it) }
            val before = if ('.' in op) published else emptyMap()
            if (worker.isShutdown) return
            var sequence = 0L
            // Back pressure crosses the owner lane. Resume the adapter only on its worker.
            val lease = ExactModuleContext(
                androidContext = runCatching { moduleContext.requireAndroidContext() }.getOrNull() ?: return,
                session = moduleContext,
                publish = { bytes ->
                    suspendCoroutine { continuation ->
                        val posted = owner.post {
                            val live = handle() == h && leases.containsKey(id)
                            val result = if (live) sample(h, id, sequence + 1, bytes, now()) else 0
                            val ok = result > 0
                            if (ok) sequence++
                            // A negative result refuses the sample but leaves a timer's work to drain.
                            if (result != 0) drain()
                            try {
                                worker.execute {
                                    continuation.resumeWith(runCatching { check(ok) { "Subscription retired" } })
                                }
                            } catch (_: RejectedExecutionException) {
                                // Session teardown already released the observer.
                            }
                        }
                        if (!posted) continuation.resumeWith(Result.failure(IllegalStateException("Session closed")))
                    }
                },
            )
            leases[id] = lease
            if (worker.isShutdown) {
                retire(id)
                return
            }
            val reply = object : Continuation<ByteArray> {
                override val context = EmptyCoroutineContext
                override fun resumeWith(result: Result<ByteArray>) {
                    lease.finishSamples()
                    owner.post {
                        if (retire(id, lease) && !worker.isShutdown && handle() == h) {
                            // An answer can already wait here when its screen goes.
                            val gone = lease.orphaned && lease.orphan != null
                            val error = if (gone) null else result.exceptionOrNull()
                            val answer = when {
                                gone -> ByteArray(0)
                                error is ExactCallFailure -> "${error.code} ${error.reason}".encodeToByteArray()
                                else -> result.getOrNull()
                            }
                            complete(h, id, answer, failure(error), now())
                            drain()
                        }
                    }
                }
            }
            fun send(after: CommandTargets?) {
                try {
                    worker.execute {
                        if (worker.isShutdown || leases[id] !== lease) return@execute
                        val invoke: suspend () -> ByteArray = {
                            entry.invoke(lease, pkg, op, args, issue(id, lease, before, after))
                        }
                        try {
                            val permissions = entry.presentation(pkg, op)
                            if (permissions == null) {
                                entry.prompts(pkg, op, ExactPromptSlot(this, id, activation, observed, lease))
                                invoke.startCoroutine(reply)
                            } else {
                                lease.orphan = {
                                    reply.resumeWith(Result.failure(IllegalStateException("The presenting screen is gone")))
                                }
                                if (lease.orphaned) lease.orphan?.invoke()
                                lease.postMain {
                                    val present: suspend () -> ByteArray = {
                                        authorize(id, activation, observed, lease, permissions)
                                        invoke()
                                    }
                                    present.startCoroutine(reply)
                                }
                            }
                        } catch (error: Exception) {
                            reply.resumeWith(Result.failure(error))
                        }
                    }
                } catch (_: RejectedExecutionException) {
                    // onDestroy closed the worker while the owner was draining.
                }
            }
            if ('.' in op && pending) deferred.add(::send) else send(before)
        }
    }
}
