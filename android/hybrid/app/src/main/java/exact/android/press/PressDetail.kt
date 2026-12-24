package exact.android

import android.content.Context
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration

internal const val PRESS_DETAIL = true
internal const val ACTIVATE = 0

internal fun pointerPress(kind: Int, payload: String) = kind == ACTIVATE && payload.isNotEmpty()

// MotionEvent carries no click count. Compare successive downs like GestureDetector,
// but count only releases the canvas actually dispatches, without delaying a single tap.
private class PressDetail(context: Context) {
    private val slop = ViewConfiguration.get(context).scaledDoubleTapSlop.toFloat()
    private var downX = 0f
    private var downY = 0f
    private var device = 0
    private var inputSource = 0
    private var tool = 0
    private var node = 0
    private var generation = 0
    private var up = 0L
    private var count = 0
    private var prior = 0

    fun observeTouch(event: MotionEvent) {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                val dx = event.x - downX
                val dy = event.y - downY
                prior = if (event.eventTime - up in 0L..ViewConfiguration.getDoubleTapTimeout().toLong() &&
                    event.deviceId == device && event.source == inputSource && event.getToolType(0) == tool &&
                    dx * dx + dy * dy < slop * slop
                ) count else 0
                count = 0
                downX = event.x
                downY = event.y
                inputSource = event.source
                device = event.deviceId
                tool = event.getToolType(0)
            }
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_CANCEL -> {
                prior = 0
                count = 0
            }
        }
    }

    fun releaseCount(event: MotionEvent, id: Int, gen: Int): Int {
        count = if (node == id && generation == gen) prior + 1 else 1
        node = id
        generation = gen
        up = event.eventTime
        return count
    }
}

// The canvas clears this private layer's tag on detach or accessibility activation,
// which can also happen between a down and its release.
private fun View.taps() = tag as? PressDetail ?: PressDetail(context).also { tag = it }

internal fun View.accessiblePress(press: (Long, Int, Int) -> Unit): (Long, Int, Int) -> Unit =
    { rev, id, gen ->
        tag = null
        press(rev, id, gen)
    }

internal fun View.observeTouch(event: MotionEvent) = taps().observeTouch(event)

internal fun View.releaseCount(event: MotionEvent, id: Int, gen: Int) =
    taps().releaseCount(event, id, gen)
