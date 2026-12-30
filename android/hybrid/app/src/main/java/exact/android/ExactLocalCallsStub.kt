@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")
package exact.android

import android.content.Context

internal const val EXACT_LOCAL_CALLS = false
internal typealias LocalCallSlot = Any
internal inline fun localCallHost(context: Context): LocalCallSlot? = null
internal inline val LocalCallSlot.moduleContext: Nothing? get() = null
internal inline fun LocalCallSlot.drainCalls(h: Long, owner: OwnerGate, crossinline handle: () -> Long, crossinline now: () -> Long, pending: Boolean, crossinline drain: () -> Unit) {}
internal inline fun LocalCallSlot.pauseCalls() {}
internal inline fun LocalCallSlot.resumeCalls() {}
internal inline fun LocalCallSlot.stopCalls(stopped: Boolean) {}
internal inline fun LocalCallSlot.closeCalls() {}
internal inline fun LocalCallSlot.publishTargets(targets: CommandTargets?) {}
internal inline fun LocalCallSlot.restoreRequests(state: android.os.Bundle?) {}
internal inline fun LocalCallSlot.saveRequests(state: android.os.Bundle) {}
internal inline fun LocalCallSlot.activityResult(code: Int, result: Int, data: android.content.Intent?) = false
internal inline fun LocalCallSlot.permissionResult(code: Int, names: Array<out String>, grants: IntArray) = false
internal inline fun LocalCallSlot.refreshTargets(targets: CommandTargets) {}
internal inline fun ExactActivity.dispatchBearer(
    r: DecodedHttpRequest,
    url: String,
    scheduleOnOwner: (() -> Unit) -> Unit,
) = false
