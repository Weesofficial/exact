package dev.exact.canvas

import android.graphics.fonts.Font
import java.io.File
import java.nio.IntBuffer

/** Where FONT_AXES (41: key index weight n (tag value)×n len path) at [i] ends. */
internal fun fontAxesEnd(b: IntBuffer, i: Int): Int { val p = i + 5 + 2 * b.get(i + 4); return p + 1 + (b.get(p) + 3) / 4 }

/** Where FONT (10: key index weight len path) or FONT_AXES (41) at [i] ends. */
internal fun fontEnd(b: IntBuffer, i: Int): Int = if (b.get(i) == 41) fontAxesEnd(b, i) else i + 5 + (b.get(i + 4) + 3) / 4

/** The face FONT (10) or FONT_AXES (41) at [i] announces, made from its file. 41 is 10 with the variation settings
 * fontique chose (ital 1 for Roboto's italic, wght, slnt, wdth) before the path; 'wght' is the weight unless it
 * sets one. The page's stream and a surface's ([Surfaces]) both announce faces this way. */
internal fun fontAt(b: IntBuffer, i: Int): Font {
    val index = b.get(i + 2); val weight = b.get(i + 3)
    val axes = if (b.get(i) == 41) b.get(i + 4) else 0
    val at = if (b.get(i) == 41) i + 5 + 2 * axes else i + 4
    val len = b.get(at)
    val bytes = ByteArray(len)
    for (k in 0 until len) bytes[k] = (b.get(at + 1 + k / 4) ushr (8 * (k % 4))).toByte()
    val settings = StringBuilder()
    var wght = false
    for (a in 0 until axes) {
        val t = b.get(i + 5 + 2 * a)
        val tag = String(charArrayOf((t ushr 24).toChar(), (t ushr 16 and 255).toChar(), (t ushr 8 and 255).toChar(), (t and 255).toChar()))
        if (tag == "wght") wght = true
        if (settings.isNotEmpty()) settings.append(", ")
        settings.append('\'').append(tag).append("' ").append(java.lang.Float.intBitsToFloat(b.get(i + 6 + 2 * a)))
    }
    if (!wght) settings.insert(0, if (axes > 0) "'wght' $weight, " else "'wght' $weight")
    val builder = Font.Builder(File(String(bytes))).setTtcIndex(index)
    try { builder.setFontVariationSettings(settings.toString()) } catch (e: Exception) {}
    return builder.setWeight(weight.coerceIn(1, 1000)).build()
}

/**
 * A stream's structure: what the window's own drawing (the view's display list) and each scroller's group node record,
 * with kept rows named by their node (a row recorded again in place keeps its predecessor's node), definitions left
 * out. When a new stream's top level is the last one's, the view is not drawn again: only the groups whose rows
 * changed are recorded again, and HWUI's damage is the nodes that changed (a row, a group), not the window.
 */
internal class Structure {
    /** A deferred row: op 15 at [at] in [b], then its slots' and layers' sets from
     * [sets] to [end]. [made]: made, or freed before it was. */
    class Later(val b: IntBuffer, val at: Int, val sets: Int) {
        var end = sets
        var made = false
        /** Its top where the last stream drew it, in the feed's group (NaN: no stream drew it yet). */
        var top = Float.NaN
        /** Tracks and clocks (ops 31, 33) that came for its layers while it waited, in order. */
        val after = ArrayList<IntArray>(0)
    }

    companion object {
        /** Seconds of travel within which a new row is made on the main thread rather than the worker. */
        const val NEAR_S = 0.033f
        /** How far from the view, in its heights, a row's platform view exists: the way the scroll goes, and the other. */
        const val NEAR_AHEAD = 1f
        const val NEAR_BEHIND = 0.5f
        /** How much farther, in view heights, a row keeps the view it has (so a small scroll back and forth makes none). */
        const val NEAR_KEEP = 0.5f

        /** Px between a feed's rows that still count as one reach of drawn rows. */
        const val REACH_GAP = 64f
    }

    private var words = IntArray(1024)
    private var size = 0
    /** Each group's id and its rows' range in the stream (after GROUP_BEGIN, up to GROUP_END), outermost first. */
    val groups = ArrayList<IntArray>()
    /** Each group's signature, by id. */
    val groupSigs = HashMap<Int, IntArray>()
    /** Enclosing group id for each nested group (absent for top-level groups). */
    val groupParents = HashMap<Int, Int>()
    private class OpenGroup(val id: Int, val outer: Int, val slot: Int)
    private val openGroups = ArrayList<OpenGroup>(4)
    // For each row placement, its ID, containing group (-1 for the page) and token index in that signature.
    private var placements = IntArray(0)
    private var used = 0
    private var root = IntArray(0)
    val changedGroups = HashSet<Int>()
    /** A shared transition also paints above the page. */
    var opaque = false

    private fun put(v: Int) {
        if (size == words.size) words = words.copyOf(size * 2)
        words[size++] = v
    }

    private fun copy(b: IntBuffer, from: Int, to: Int) {
        // An op that runs past the stream reads nothing beyond it, as `b.get` would refuse.
        if (from < 0 || from > to || to > b.limit()) throw IndexOutOfBoundsException("words $from until $to of ${b.limit()}")
        if (!b.hasArray()) { for (k in from until to) put(b.get(k)); return }
        val n = to - from
        if (size + n > words.size) words = words.copyOf(maxOf(words.size * 2, size + n))
        System.arraycopy(b.array(), b.arrayOffset() + from, words, size, n)
        size += n
    }

    private fun skipPath(b: IntBuffer, at: Int): Int {
        var i = at + 1
        repeat(b.get(at)) { i += when (b.get(i)) { 0, 1 -> 3; 2 -> 7; else -> 1 } }
        return i
    }

    /** Where the op at [i] ends. */
    fun end(b: IntBuffer, i: Int): Int = when (b.get(i)) {
        1 -> i + 7; 2 -> i + 14; 3 -> skipPath(b, i + 3); 4 -> i + 13; 5 -> skipPath(b, i + 2); 6 -> i + 1; 7 -> i + 2
        8 -> i + 6; 9 -> i + 6 + 3 * b.get(i + 5); 10 -> i + 5 + (b.get(i + 4) + 3) / 4; 11 -> i + 4; 12 -> i + 2
        13 -> skipPath(b, i + 6); 14 -> i + 18; 15 -> i + 6 + b.get(i + 5); 16 -> i + 1; 17 -> i + 4; 18 -> i + 2
        19 -> i + 26; 20 -> i + 2; 21 -> i + 1; 23 -> i + 2; 24, 30, 31 -> i + 3 + b.get(i + 2); 25 -> i + 3 + b.get(i + 2); 43 -> i + 2 + b.get(i + 1); 44 -> i + 2
        26 -> i + 3 + (b.get(i + 2) + 3) / 4; 27 -> i + 14; 42 -> i + 14 + 2 * b.get(i + 1); 28 -> i + 16 + (b.get(i + 15) + 3) / 4; 29 -> i + 2
        32 -> i + 2; 33 -> i + 3; 34 -> i + 10; 40 -> i + 27; 41 -> fontAxesEnd(b, i)
        45 -> i + 2 + b.get(i + 1)
        46 -> i + 1
        47, 49 -> i + 2
        48 -> i + 10
        53 -> i + 2 + b.get(i + 1); 54 -> i + 1
        50, 51 -> i + 2 + b.get(i + 1)
        52 -> i + 3
        55 -> i + 8
        else -> throw IllegalStateException("op ${b.get(i)} at $i")
    }

    /** The RESTORE that closes the group whose content starts at [from], or -1. */
    fun layerEnd(b: IntBuffer, from: Int, n: Int): Int {
        var depth = 0
        var groups = 0
        var i = from
        while (i < n) {
            when (b.get(i)) {
                4, 5, 7, 45, 46 -> if (groups == 0) depth++
                6 -> if (groups == 0) { if (depth == 0) return i; depth-- }
                20 -> groups++
                21 -> { if (groups == 0) return -1; groups-- }
            }
            i = end(b, i)
        }
        return -1
    }

    /** Group [id]'s body in [b] (after its GROUP_BEGIN, up to its matching GROUP_END), or null. */
    fun groupRange(b: IntBuffer, id: Int): IntArray? {
        var i = 0
        var from = -1
        var depth = 0
        val n = b.limit()
        while (i < n) {
            val op = b.get(i)
            val j = end(b, i)
            if (op == 20) {
                if (from >= 0) depth++
                else if (b.get(i + 1) == id) from = j
            } else if (op == 21 && from >= 0) {
                if (depth == 0) return intArrayOf(from, i)
                depth--
            }
            i = j
        }
        return null
    }

    /** Visit each direct op 17 (ROW_DRAW) inside group [id]'s body, skipping nested groups. */
    inline fun forEachDirectRow(b: IntBuffer, range: IntArray, visit: (Int) -> Unit) {
        var i = range[0]
        var depth = 0
        while (i < range[1]) {
            when (b.get(i)) {
                20 -> depth++
                21 -> if (depth > 0) depth--
                17 -> if (depth == 0) visit(i)
            }
            i = end(b, i)
        }
    }

    /** [b]'s top-level signature (returned) and its groups' ([groups], [groupSigs]); [token] names a row's node. */
    fun read(b: IntBuffer, native: (Int) -> Long = { 0L }, token: (Int) -> Int): IntArray {
        groups.clear(); groupSigs.clear(); groupParents.clear(); openGroups.clear(); opaque = false; used = 0
        size = 0
        var i = 0
        val n = b.limit()
        while (i < n) {
            val op = b.get(i)
            val j = end(b, i)
            val top = openGroups.lastOrNull()
            val group = top?.id ?: -1
            val outer = top?.outer ?: 0
            when (op) {
                // Definitions: the reader's kept things, not this drawing.
                10, 11, 12, 15, 18, 24, 26, 30, 31, 32, 33, 34, 41 -> {}
                17, 55 -> {
                    val id = b.get(i + 1)
                    put(op)
                    if (used == placements.size) placements = placements.copyOf(maxOf(48, used * 2))
                    placements[used++] = id
                    placements[used++] = group
                    placements[used++] = if (group < 0) size else size - outer
                    put(token(id)); copy(b, i + 2, j)
                }
                20 -> {
                    val id = b.get(i + 1)
                    put(20); put(id)
                    if (group >= 0) groupParents[id] = group
                    val slot = groups.size
                    groups.add(intArrayOf(id, j, j))
                    openGroups.add(OpenGroup(id, size, slot))
                }
                21 -> {
                    if (openGroups.isNotEmpty()) {
                        val closed = openGroups.removeAt(openGroups.lastIndex)
                        groupSigs[closed.id] = words.copyOfRange(closed.outer, size)
                        groups[closed.slot][2] = i
                        size = closed.outer
                    }
                    put(21)
                }
                28 -> {
                    val node = native(b.get(i + 1))
                    copy(b, i, j); put(node.toInt()); put((node ushr 32).toInt())
                }
                50, 51, 52 -> { opaque = true; copy(b, i, j) }
                else -> copy(b, i, j)
            }
            i = j
        }
        root = words.copyOf(size)
        return root
    }

    /** Refresh the last stream's row references in place. Return whether the page changed and name the changed groups. */
    fun updateRows(token: (Int) -> Int): Boolean {
        changedGroups.clear()
        var pageChanged = false
        var i = 0
        while (i < used) {
            val id = placements[i++]; val group = placements[i++]; val at = placements[i++]
            val signature = if (group < 0) root else groupSigs[group] ?: continue
            val current = token(id)
            if (signature[at] == current) continue
            signature[at] = current
            if (group < 0) pageChanged = true else changedGroups.add(group)
        }
        return pageChanged
    }
}


/** The predecessor of a queued row keeps its drawing and hosted children until the last replacement is ready. */
internal class RowRetirement {
    val pending = HashMap<Int, Int?>()
    private val kept = HashSet<Int>()
    private val queued = ArrayList<Int>()

    fun predecessor(id: Int): Int? =
        if (pending.containsKey(id)) pending[id] else id.takeUnless { it == 0 }

    fun keepIfDrawn(id: Int): Boolean {
        if (!pending.containsValue(id)) return false
        kept.add(id)
        return true
    }

    fun queue(id: Int) { queued.add(id) }

    fun releasePrevious(id: Int?) {
        if (id != null && !pending.containsValue(id) && kept.remove(id)) queue(id)
    }

    /** The preceding stream's drawing can be replayed until the next stream arrives. */
    fun takeQueued(): MutableList<Int> = ArrayList(queued).also { queued.clear() }
}
