package dev.exact.canvas

import kotlin.math.abs

/** The first sample beyond the per-axis touch slop, measured in view pixels. */
internal class Crossing private constructor(
    val sampleIndex: Int,
    val dx: Float,
    val dy: Float,
    val sideways: Boolean,
    val tie: Boolean,
) {
    val dxSign get() = signOf(dx)
    val dySign get() = signOf(dy)

    companion object {
        fun of(originX: Float, originY: Float, x: Float, y: Float, slop: Float): Crossing? =
            of(originX, originY, slop, 1, { x }, { y })

        /** The current sample follows any history. A tie is vertical for scroll arbitration. */
        inline fun of(
            originX: Float,
            originY: Float,
            slop: Float,
            sampleCount: Int,
            xAt: (Int) -> Float,
            yAt: (Int) -> Float,
        ): Crossing? {
            check(slop.isFinite() && slop >= 0f)
            check(sampleCount > 0)
            for (index in 0 until sampleCount) {
                val dx = xAt(index) - originX
                val dy = yAt(index) - originY
                val ax = abs(dx)
                val ay = abs(dy)
                if (ax > slop || ay > slop) {
                    return Crossing(index, dx, dy, ax > ay, ax == ay)
                }
            }
            return null
        }

        private fun signOf(d: Float): Int = if (d > 0f) 1 else if (d < 0f) -1 else 0
    }
}
