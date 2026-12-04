package dev.exact.canvas

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import kotlin.math.abs
import kotlin.math.max

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE)
class TouchCrossingTest {
    @Test fun crossingMatchesThePaintedFixture() {
        val rows = requireNotNull(javaClass.getResourceAsStream("/touch-crossings.tsv"))
            .bufferedReader().use { it.readLines().drop(1) }
        assertEquals(128, rows.size)
        for (row in rows) {
            val fields = row.split('\t')
            val (name, origin, slop, samples) = fields
            val (originX, originY) = point(origin)
            val points = samples.split(' ').map(::point)
            val crossing = Crossing.of(
                originX, originY, slop.toFloat(), points.size,
                { points[it].first }, { points[it].second },
            )
            val actual = crossing?.let {
                listOf(it.sampleIndex.toString(), if (it.sideways) "X" else "Y",
                    if (it.tie) "1" else "0", it.dxSign.toString(), it.dySign.toString())
            } ?: List(5) { "-" }
            assertEquals(name, fields.drop(4), actual)
        }
    }

    @Test fun crossingMatchesContactsPredicateAcrossFiniteAndNonFiniteInputs() {
        val slops = listOf(0, 1, 8, 16, 21)
        val origins = listOf(
            0f to 0f,
            100f to 400f,
            -113.5f to 47.25f,
            88f to 0f,
            52f to 52.000004f,
            Float.NaN to 400f,
            100f to Float.NaN,
            Float.NaN to Float.NaN,
        )
        val deltas = listOf(
            -30f, -21f, -16f, -8.5f, -8f, -1f, -0.0f, 0f, 1f, 8f, 8.5f, 16f, 21f, 30f,
            Float.NaN, Float.NEGATIVE_INFINITY, Float.POSITIVE_INFINITY,
        )

        for (slop in slops) {
            for ((ox, oy) in origins) {
                for (dx0 in deltas) {
                    for (dy0 in deltas) {
                        val x = if (dx0.isFinite()) ox + dx0 else dx0
                        val y = if (dy0.isFinite()) oy + dy0 else dy0
                        val c = Crossing.of(ox, oy, x, y, slop.toFloat())
                        val dx = x - ox; val dy = y - oy
                        val ax = abs(dx); val ay = abs(dy)
                        // Differential against origin/main Contacts.crossingSample and Contacts.claimed.
                        val baseCrossed = ax > slop || ay > slop
                        assertEquals("contacts crossed ($ox,$oy)->($x,$y) slop=$slop", baseCrossed, c != null)
                        if (ox.isFinite() && oy.isFinite() && x.isFinite() && y.isFinite()) {
                            assertEquals("finite decide crossed", !(max(ax, ay) <= slop), c != null)
                        }
                        if (c != null) {
                            assertEquals("sideways ($ox,$oy)->($x,$y)", ax > ay, c.sideways)
                            assertEquals("tie ($ox,$oy)->($x,$y)", ax == ay, c.tie)
                            assertEquals("dySign<0 ($ox,$oy)->($x,$y)", dy < 0f, c.dySign < 0)
                            assertEquals(if (dx > 0f) 1 else if (dx < 0f) -1 else 0, c.dxSign)
                            assertEquals(if (dy > 0f) 1 else if (dy < 0f) -1 else 0, c.dySign)
                        }
                    }
                }
            }
        }

        // Differential against origin/main Contacts.crossingSample over batched history, including NaN/Inf.
        val batches = listOf(
            listOf(100f to 100f, 108f to 100f, 109f to 100f, 90f to 100f),
            listOf(100f to 100f, 105f to 105f, 108f to 108f),
            listOf(100f to 100f, 120f to 120f, 100f to 100f),
            listOf(100f to 100f, 100f to 80f, 140f to 100f),
            listOf(100f to Float.NaN, 100f to 340f),
            listOf(Float.NaN to 100f, 140f to Float.NaN),
            listOf(Float.NaN to Float.NaN, Float.POSITIVE_INFINITY to 100f),
        )
        for (slop in listOf(0, 8, 16)) {
            for (batch in batches) {
                val baseIdx = batch.indexOfFirst { (x, y) -> abs(x - 100f) > slop || abs(y - 100f) > slop }
                val c = Crossing.of(100f, 100f, slop.toFloat(), batch.size, { batch[it].first }, { batch[it].second })
                assertEquals(baseIdx, c?.sampleIndex ?: -1)
                if (c != null) {
                    val (bx, by) = batch[baseIdx]
                    val dx = bx - 100f; val dy = by - 100f
                    assertEquals(abs(dx) > abs(dy), c.sideways)
                    assertEquals(dy < 0f, c.dySign < 0)
                }
            }
        }

        // Unordered deltas keep ax > ay = false (never award sideways when Y is NaN).
        val partialY = Crossing.of(100f, 100f, 140f, Float.NaN, 16f)
        assertNotNull(partialY)
        assertFalse(partialY!!.sideways)
        assertFalse(partialY.tie)
        assertEquals(1, partialY.dxSign)
        assertEquals(0, partialY.dySign)

        // Scrolling.decide uses !(max(ax, ay) <= slop), which diverges from Crossing.of when one axis is NaN
        // and the other is sub-slop; decide therefore remains unwired in change 1a.
        assertNull(Crossing.of(Float.NaN, 400f, 220f, 399f, 16f))
        assertTrue(!(max(abs(220f - Float.NaN), abs(399f - 400f)) <= 16))
        assertNull(Crossing.of(100f, 100f, Float.NaN, 100f, 16f))
        assertTrue(!(max(abs(Float.NaN - 100f), abs(100f - 100f)) <= 16))
    }

    private fun point(field: String): Pair<Float, Float> {
        val (x, y) = field.split(',')
        return x.toFloat() to y.toFloat()
    }
}
