@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")
package exact.android

import android.view.MotionEvent
import android.view.View

internal const val PRESS_DETAIL = false
internal const val ACTIVATE = 0

internal inline fun pointerPress(kind: Int, payload: String) = false
internal inline fun View.accessiblePress(noinline press: (Long, Int, Int) -> Unit) = press
internal inline fun View.observeTouch(event: MotionEvent) {}
internal inline fun View.releaseCount(event: MotionEvent, id: Int, gen: Int) = 0
