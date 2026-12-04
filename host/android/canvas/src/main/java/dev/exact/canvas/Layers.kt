package dev.exact.canvas

import android.graphics.Matrix
import android.graphics.RenderNode
import java.nio.IntBuffer

/** Unknown ops must reach the caller: they also disqualify the glyph-only recording path. */
internal inline fun Structure.walkColorLayer(ops: IntArray, visit: (Int) -> Unit) {
    val b = IntBuffer.wrap(ops)
    var i = 0
    while (i < ops.size) {
        visit(i)
        i = when (ops[i]) {
            1, 2, 4, 5, 6, 7, 9, 19, 40, 45, 46, 47, 49 -> end(b, i)
            else -> ops.size
        }
    }
}

/**
 * Nodes exact2's reader animates (host/painted/src/lower.rs): each a RenderNode drawn by reference from its row (op 29),
 * recorded from op 30, moved and faded every display frame from its keyframes (op 31) as a browser's compositor plays
 * them, so no row is recorded again for them. The sampling is the engine's (exact2's motion/src/animation.rs:
 * phases, fill, iterations, direction, keyframe intervals and their easings), on the engine's clock (op 33).
 */
internal class Layers(
    /** A layer's drawing recorded again: its node, ops, origin, path memo, and the scale its node is drawn at. */
    private val record: (RenderNode, IntArray, Float, Float, PathMemo, Float) -> Unit,
    /** A font by its key in the stream (op 10/41), for a text layer recorded again from its kept runs. */
    private val font: (Int) -> android.graphics.fonts.Font? = { null },
) {
    /** A recoloured text layer's glyph run, read once from its ops: recorded again each frame of a colour transition
     * without walking the stream (the matrix, ids and positions as the Canvas takes them). */
    private class Run(val values: FloatArray, val font: android.graphics.fonts.Font, val size: Float, val skew: Float,
                      val ids: IntArray, val positions: FloatArray, val colorAt: Int) {
        val matrix = Matrix()
        var ox = Float.NaN; var oy = Float.NaN
    }
    private val runPaint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)

    private class Easing(val kind: Int, val p: FloatArray)

    private class Track(
        val prop: Int, val start: Double, val hold: Double?, val delay: Double, val duration: Double,
        val iterations: Double, val direction: Int, val fill: Int, val easing: Easing?,
        val offsets: DoubleArray, val values: FloatArray, val easings: Array<Easing?>,
    ) {
        val active = if (duration == 0.0 || iterations == 0.0) 0.0 else duration * iterations
        val end = Math.max(delay + active, 0.0)

        /** Whether it still changes after local time [t] (an endless or unfinished one). */
        fun live(t: Double) = hold == null && t < end

        /** Its value at local time [t], or NaN when it has no effect then (not a `Float?`: that is a boxed Float a
         * track a frame). */
        fun sample(t: Double): Float {
            if (t.isNaN()) return Float.NaN
            val before = Math.max(Math.min(delay, end), 0.0)
            val after = Math.max(Math.min(delay + active, end), 0.0)
            val phase = if (t < before) 0 else if (t >= after) 2 else 1
            val a = when (phase) {
                0 -> { if (fill and 2 == 0) return Float.NaN; Math.max(t - delay, 0.0) }
                1 -> t - delay
                else -> { if (fill and 1 == 0) return Float.NaN; Math.max(Math.min(t - delay, active), 0.0) }
            }
            val overall = if (duration == 0.0) (if (phase == 0) 0.0 else iterations) else a / duration
            var simple = if (overall.isInfinite()) 0.0 else overall % 1.0
            if (simple == 0.0 && phase != 0 && a == active && iterations != 0.0) simple = 1.0
            val iteration = if (phase == 2 && iterations.isInfinite()) Double.POSITIVE_INFINITY
                else if (simple == 1.0) Math.floor(overall) - 1.0 else Math.floor(overall)
            val odd = !iteration.isInfinite() && Math.floorMod(iteration.toLong(), 2L) == 1L
            val forwards = when (direction) { 0 -> true; 1 -> false; 2 -> !odd; else -> odd }
            val beforeFlag = when (phase) { 0 -> forwards; 2 -> !forwards; else -> false }
            val u = if (forwards) simple else 1.0 - simple
            // Colour transitions (props 9..16) carry pre-sampled straight-sRGB stops joined linearly under the track's curve.
            return if (prop in 9..16) valueAt(progress(easing, u, beforeFlag), true, beforeFlag) else valueAt(u, false, beforeFlag)
        }

        private fun valueAt(p: Double, wholeTrack: Boolean, before: Boolean): Float {
            val n = offsets.size
            var start = 0
            for (i in 0 until n) if (offsets[i] <= p && i + 1 < n) start = i
            if (p >= 1.0) {
                start = Math.max(n - 2, 0)
                while (start > 0 && offsets[start] >= 1.0) start--
            }
            val end = Math.min(start + 1, n - 1)
            val span = offsets[end] - offsets[start]
            if (span <= 0.0) return if (p >= offsets[end]) values[end] else values[start]
            val local = (p - offsets[start]) / span
            val eased = if (wholeTrack) local else progress(easings[start] ?: easing, local, before)
            return (values[start] + (values[end] - values[start]) * eased).toFloat()
        }
    }

    private class Layer(val node: RenderNode) {
        /** Points → the stream's pixels, and back. */
        val ts = Matrix()
        var px = 0f
        var py = 0f
        val base = FloatArray(8)
        var tracks: Array<Track> = emptyArray()
        /** Its drawing (null before its op 30), to record it again: at a dash phase, in a colour transition's
         * colours, at a pixelated image's scale, or once HWUI let its node's drawing go ([drawn]). HWUI does that to
         * a node that leaves every tree (its rows freed before another drew it), and exact2 sends a drawing only when
         * it changes. [dashAt] is where its dash phase is in it (-1: none). */
        var ops: IntArray? = null
        var nativeIds = IntArray(0)
        var children = IntArray(0)
        var dashAt = -1
        var dashTarget = Float.NaN
        var phase = Float.NaN
        /** The row whose recording draws it (0: none, or not known). */
        var row = 0
        /** Its drawing is one filled shape: scaled as it is drawn, with no offscreen surface (there is no text in it
         * to rasterize again at each scale). */
        var flat = false
        /** Its node is over its measured drawing ([place]), not the unbounded fallback. */
        var bounded = false
        /** A layer recorded again in a colour transition's colours (dash word -2): where its glyph runs' colours and
         * its own background's are in [ops], the colours it was recorded with (the transition's targets), and those
         * last recorded. */
        /** Its drawing as runs, when it is nothing but glyph runs under matrices (a text). */
        var runs: Array<Run>? = null
        var glyphColors: IntArray? = null
        /** Each glyph run's own colour, the one it shows without a text colour track. */
        var glyphTargets = IntArray(0)
        var backgroundAt = -1
        var backgroundTarget = 0
        /** Whether a text colour track set every run to [textNow]. */
        var textSampled = false
        var textNow = 0; var backgroundNow = 0
        /** Its path, read once per [ops]. */
        var memo = PathMemo()
        /** Whether it plays a transform (else only its opacity). */
        var turns = false
        /** A transform track ended while the layer stayed alive: write [base] back onto [node] once. */
        var resetTurns = false
        /** [ts]'s values (scaleX, skewX, transX, skewY, scaleY, transY): mapped here, not through JNI arrays. */
        val m = FloatArray(6)
        /** Every track ended (or held) and its values are applied: nothing to sample until new tracks. */
        var settled = true
        /** What was last set on [node], so an unchanged value is not set again. */
        var alpha = Float.NaN; var pivX = Float.NaN; var pivY = Float.NaN; var tx = Float.NaN; var ty = Float.NaN
        var rot = Float.NaN; var sc = Float.NaN; var scY = Float.NaN
        /** Drawn through a compositing layer while a scale plays ([sample]). */
        var composited = false
        /** It draws a `pixelated` image (op 49 value 2), whose integer enlargement depends on the node's scale: it is
         * recorded again as a scale plays, at [recordedScale], and never through a compositing layer, whose bitmap
         * would be smoothed at the scale. */
        var pixelated = false
        var recordedScale = 1f
        /** Where [node] sits in the stream's pixels: its drawing is recorded that far moved, and its pivot is
         * relative to it. */
        var ox = 0f; var oy = 0f
    }

    private val layers = HashMap<Int, Layer>()
    private val structure = Structure()
    private val freeing = ArrayList<Int>()
    /** CLOCK_MONOTONIC (System.nanoTime) at the engine's zero. */
    private var origin = 0L
    private val v = FloatArray(18)

    /** Layer [id]'s node, made on first sight (an op 29 before its op 30 in the same stream). */
    fun node(id: Int): RenderNode = layers.getOrPut(id) {
        snapshot = null
        Layer(RenderNode("exact layer").apply { setPosition(0, 0, 1 shl 14, 1 shl 14); setClipToBounds(false) })
    }.node

    /** Layers whose drawing HWUI let go, met ([drawn]) while another was being recorded again: [record]'s Player
     * replays one drawing at a time, so they wait for it to end. */
    private val lost = ArrayList<Layer>()
    private var recording = false

    /** Layer [id]'s node as a row's recording draws it (op 29). One whose drawing HWUI let go is recorded again from
     * its kept ops, as a slot's is ([Slots.refill]): drawn by reference, the node holds it by the time HWUI renders. */
    fun drawn(id: Int): RenderNode? {
        val l = layers[id] ?: return null
        val ops = l.ops
        if (ops != null && !l.node.hasDisplayList()) { if (recording) lost.add(l) else again(l, ops) }
        return l.node
    }

    /** [l]'s drawing recorded again from its kept ops, then each layer that recording met without its own. */
    private fun again(l: Layer, ops: IntArray) {
        recording = true
        try {
            recordingRow = l.row
            record(l.node, ops, l.ox, l.oy, l.memo, l.recordedScale)
            while (lost.isNotEmpty()) {
                val next = lost.removeAt(0)
                val kept = next.ops
                if (kept != null && !next.node.hasDisplayList()) {
                    recordingRow = next.row
                    record(next.node, kept, next.ox, next.oy, next.memo, next.recordedScale)
                }
            }
        } finally { recording = false; recordingRow = 0; lost.clear() }
    }

    /** The owning row id of the layer currently passed to [record], or 0 for page-owned layers. */
    var recordingRow = 0
        private set

    /** Layer [id]'s drawing is one filled shape ([Layer.flat]). */
    fun flat(id: Int, flat: Boolean) { layers[id]?.flat = flat }

    /** Layer [id] is drawn by [row]'s recording. */
    fun inRow(id: Int, row: Int) { layers[id]?.row = row }

    fun row(id: Int): Int = layers[id]?.row ?: 0

    /** Native nodes in a kept drawing still belong to each row that draws it, including through nested layers. */
    fun natives(id: Int, visit: (Int, Int) -> Unit) {
        val l = layers[id] ?: return
        for (native in l.nativeIds) visit(id, native)
        for (child in l.children) natives(child, visit)
    }

    /** Whether a row is near enough the view to show (null: every one is). A dash that plays in a row far out of
     * view is not recorded again each frame: once when the row comes near, and once when it ends. A fling carries
     * rows through the view in a fraction of their draw-in (crypto at 24k dp/s: ~225 rows drawing in at once, 13 of
     * them in view), and recording every one's line each frame was a third of the main thread there. */
    /** Not a function type: `(Int) -> Boolean` boxes the row and the answer at every call. */
    fun interface RowShows { fun shows(row: Int): Boolean }
    var rowShows: RowShows? = null
    var origins: PaintedOrigins? = null

    /** Layer [id]'s node over [r] (the stream's pixels), clipped to it, or (null) over everything, unclipped. */
    fun place(id: Int, r: android.graphics.Rect?) {
        val l = layers[id] ?: return
        if ((r != null) != l.bounded || r != null && (r.left != l.node.left || r.top != l.node.top ||
            r.right != l.node.right || r.bottom != l.node.bottom)) origins?.moved(l.node)
        if (r == null) { l.node.setPosition(0, 0, 1 shl 14, 1 shl 14); l.node.setClipToBounds(false); l.ox = 0f; l.oy = 0f }
        else { l.node.setPosition(r); l.node.setClipToBounds(true); l.ox = r.left.toFloat(); l.oy = r.top.toFloat() }
        l.bounded = r != null
        l.pivX = Float.NaN; l.pivY = Float.NaN
    }

    /** Layer [id]'s origin in the stream's pixels (see [place]). */
    fun originX(id: Int) = layers[id]?.ox ?: 0f
    fun originY(id: Int) = layers[id]?.oy ?: 0f

    /** A shared source through the layer as it is displayed, in stream coordinates. */
    fun mapShared(id: Int, rect: android.graphics.RectF) {
        val layer = layers[id] ?: return
        val matrix = Matrix()
        layer.node.getMatrix(matrix)
        rect.offset(-layer.ox, -layer.oy)
        matrix.mapRect(rect)
        rect.offset(layer.ox, layer.oy)
    }

    fun sharedOpacity(id: Int): Float = layers[id]?.node?.alpha ?: 1f

    /** A snapshot for the worker: one shared by every row recorded until a layer comes or goes (a fast fling records
     * many rows a frame, and copying the map for each cost the main thread ~2%). */
    private var snapshot: Map<Int, RenderNode>? = null
    fun nodes(): Map<Int, RenderNode> = snapshot ?: layers.mapValues { it.value.node }.also { snapshot = it }

    /** Op 30 at [at] (after id and len, [len] words): the header, then the drawing. */
    fun set(id: Int, b: IntBuffer, at: Int, len: Int) {
        node(id)
        val l = layers[id]!!
        // Local functions, not lambdas: a `(Int) -> Float` boxes its argument and its result at every call.
        fun f(k: Int) = java.lang.Float.intBitsToFloat(b.get(at + k))
        l.ts.setValues(floatArrayOf(f(0), f(2), f(4), f(1), f(3), f(5), 0f, 0f, 1f))
        l.m[0] = f(0); l.m[1] = f(2); l.m[2] = f(4); l.m[3] = f(1); l.m[4] = f(3); l.m[5] = f(5)
        l.px = f(6); l.py = f(7)
        for (k in 0 until 8) l.base[k] = f(8 + k)
        val dash = b.get(at + 16)
        val recolored = dash == -2
        // Only a word of the drawing: [sample] writes the phase there.
        l.dashAt = if (dash in 0 until len - HEADER_WORDS) dash else -1
        contents(l, b, at + HEADER_WORDS, at + len)
        l.recordedScale = 1f
        l.ops = b.copyRange(at + HEADER_WORDS, len - HEADER_WORDS)
        l.glyphColors = null; l.backgroundAt = -1; l.runs = null; l.textSampled = false
        if (recolored) colors(l)
        l.memo = PathMemo()
        l.dashTarget = if (l.dashAt >= 0) java.lang.Float.intBitsToFloat(l.ops!![l.dashAt]) else Float.NaN
        l.phase = l.dashTarget
        val hadTransform = !l.tx.isNaN()
        val baseTurns = l.base[0] != 0f || l.base[1] != 0f || l.base[2] != 1f || l.base[3] != 0f || l.base[7] != 1f
        if ((hadTransform || baseTurns) && !l.turns) l.resetTurns = true
        val needsAlphaSync = if (l.alpha.isNaN()) l.base[4] != 1f else l.alpha != l.base[4]
        val needsSync = !l.settled || l.tracks.isNotEmpty() || l.resetTurns || hadTransform || needsAlphaSync || l.composited
        l.settled = !needsSync
    }

    private fun contents(l: Layer, b: IntBuffer, from: Int, to: Int) {
        val natives = ArrayList<Int>()
        val children = ArrayList<Int>()
        l.pixelated = false
        var i = from
        while (i < to) {
            when (b.get(i)) {
                28 -> natives.add(b.get(i + 1))
                29 -> children.add(b.get(i + 1))
                49 -> if (b.get(i + 1) == 2) l.pixelated = true
            }
            i = structure.end(b, i)
        }
        l.nativeIds = natives.toIntArray()
        l.children = children.toIntArray()
    }

    /** Where a recoloured layer's colours are: every glyph run's (op 9), and the first rounded rect's (op 2, the
     * box's own background). The walk stops at an op it does not know (the colours after it stay the targets). */
    private fun colors(l: Layer) {
        val ops = l.ops ?: return
        val glyphs = ArrayList<Int>()
        val runs = ArrayList<Run>()
        var plain = true
        var values: FloatArray? = null
        fun fl(k: Int) = java.lang.Float.intBitsToFloat(ops[k])
        structure.walkColorLayer(ops) { i ->
            if (ops[i] != 1 && ops[i] != 9) plain = false
            when (ops[i]) {
                1 -> {
                    // As Player's op 1 sets them (scaleX, skewX, transX, skewY, scaleY, transY).
                    values = floatArrayOf(fl(i + 1), fl(i + 3), fl(i + 5), fl(i + 2), fl(i + 4), fl(i + 6), 0f, 0f, 1f)
                }
                2 -> if (l.backgroundAt < 0) {
                    l.backgroundAt = i + 1
                    l.backgroundTarget = ops[i + 1]
                    l.backgroundNow = ops[i + 1]
                }
                9 -> {
                    glyphs.add(i + 3)
                    val n = ops[i + 5]; val face = font(ops[i + 1]); val m = values
                    if (face == null || m == null) plain = false
                    else if (n > 0) runs.add(Run(m, face, fl(i + 2), fl(i + 4), IntArray(n) { ops[i + 6 + 3 * it] },
                        FloatArray(2 * n) { fl(i + 6 + 3 * (it / 2) + 1 + it % 2) }, i + 3))
                }
            }
        }
        if (glyphs.isNotEmpty()) { l.glyphColors = glyphs.toIntArray(); l.glyphTargets = IntArray(glyphs.size) { ops[glyphs[it]] } }
        l.runs = if (plain && runs.isNotEmpty()) runs.toTypedArray() else null
    }

    /** [l]'s runs again in their colours in [ops]: what Player draws for them, without the walk. */
    private fun recolor(l: Layer, runs: Array<Run>, ops: IntArray) {
        val c = l.node.beginRecording()
        for (r in runs) {
            runPaint.color = ops[r.colorAt]
            if (r.ox != l.ox || r.oy != l.oy) { r.ox = l.ox; r.oy = l.oy; r.matrix.setValues(r.values); r.matrix.postTranslate(-l.ox, -l.oy) }
            c.setMatrix(r.matrix)
            runPaint.textSize = r.size; runPaint.textSkewX = r.skew
            if (android.os.Build.VERSION.SDK_INT >= 31) c.drawGlyphs(r.ids, 0, r.positions, 0, r.ids.size, r.font, runPaint)
            else LegacyGlyphs.draw(c, r.ids, r.positions, r.ids.size, r.font, runPaint, r.matrix)
        }
        l.node.endRecording()
    }

    private fun sampled(at: Int) = !(v[at].isNaN() || v[at + 1].isNaN() || v[at + 2].isNaN() || v[at + 3].isNaN())

    /** Straight channels 0-255 at [at] in [v] (red, green, blue, alpha) as ARGB, or [target] when none is sampled. */
    private fun argb(at: Int, target: Int): Int {
        if (!sampled(at)) return target
        fun c(k: Int) = Math.round(v[at + k]).coerceIn(0, 255)
        return (c(3) shl 24) or (c(0) shl 16) or (c(1) shl 8) or c(2)
    }

    /** Op 31: layer [id]'s tracks, [len] words at [at]. */
    fun tracks(id: Int, b: IntBuffer, at: Int, len: Int) {
        val l = layers[id] ?: return
        val out = ArrayList<Track>()
        var i = at
        fun f(k: Int) = java.lang.Float.intBitsToFloat(b.get(k)).toDouble()
        fun easing(): Easing? {
            val kind = b.get(i++)
            return when (kind) {
                1 -> Easing(1, FloatArray(4) { f(i + it).toFloat() }).also { i += 4 }
                2 -> Easing(2, floatArrayOf(b.get(i).toFloat(), b.get(i + 1).toFloat())).also { i += 2 }
                3 -> { val n = b.get(i++); Easing(3, FloatArray(2 * n) { f(i + it).toFloat() }).also { i += 2 * n } }
                else -> null
            }
        }
        while (i < at + len) {
            val prop = b.get(i); val start = f(i + 1); val held = b.get(i + 2) != 0; val hold = f(i + 3)
            val delay = f(i + 4); val duration = f(i + 5); val iterations = f(i + 6)
            val direction = b.get(i + 7); val fill = b.get(i + 8)
            i += 9
            val e = easing()
            val n = b.get(i++)
            val offsets = DoubleArray(n); val values = FloatArray(n); val easings = arrayOfNulls<Easing>(n)
            for (k in 0 until n) { offsets[k] = f(i); values[k] = f(i + 1).toFloat(); i += 2; easings[k] = easing() }
            out.add(Track(prop, start, if (held) hold else null, delay, duration, iterations, direction, fill, e, offsets, values, easings))
        }
        val wasPending = !l.settled
        val hadTracks = l.tracks.isNotEmpty()
        val hadTurns = l.turns || l.resetTurns
        l.tracks = out.toTypedArray()
        l.turns = l.tracks.any { it.prop in 1..5 || it.prop == 7 || it.prop == 8 || it.prop == 17 }
        l.resetTurns = hadTurns && !l.turns
        l.settled = l.tracks.isEmpty() && !hadTracks && !wasPending && !l.resetTurns
    }

    /** Op 34: layer [id]'s base values updated without re-recording its drawing. */
    fun base(id: Int, b: IntBuffer, at: Int) {
        val l = layers[id] ?: return
        for (k in 0 until 8) l.base[k] = java.lang.Float.intBitsToFloat(b.get(at + k))
        val hadTransform = !l.tx.isNaN()
        val baseTurns = l.base[0] != 0f || l.base[1] != 0f || l.base[2] != 1f || l.base[3] != 0f || l.base[7] != 1f
        if ((hadTransform || baseTurns) && !l.turns) l.resetTurns = true
        val needsAlphaSync = if (l.alpha.isNaN()) l.base[4] != 1f else l.alpha != l.base[4]
        if (!l.settled || l.tracks.isNotEmpty() || l.resetTurns || hadTransform || needsAlphaSync || l.composited) l.settled = false
    }

    /** Op 32: freed with the next stream (a row recorded before may still draw it this frame). */
    fun free(id: Int) { freeing.add(id) }

    /** The layers freed in the last stream go, each told to [freed]. */
    fun flush(freed: (Int) -> Unit) {
        for (id in freeing) layers.remove(id)?.node?.discardDisplayList()?.also { snapshot = null; freed(id) }
        freeing.clear()
    }

    /** Op 33. */
    fun clock(lo: Int, hi: Int) { origin = (hi.toLong() shl 32) or (lo.toLong() and 0xffffffffL) }

    /** Whether a playing track starts after display time [nanos] (it began after that frame's vsync). */
    fun startsAfter(nanos: Long): Boolean {
        val now = (nanos - origin) / 1e9
        for (l in layers.values) if (!l.settled) for (t in l.tracks) if (t.hold == null && t.start > now) return true
        return false
    }

    /** Every layer at display time [nanos]; whether one still moves (wants the next frame). */
    fun sample(nanos: Long): Boolean {
        val now = (nanos - origin) / 1e9
        var moving = false
        for (l in layers.values) {
            if (l.settled) continue
            var live = false
            var scaling = false
            for (k in 0 until 6) v[k] = l.base[k]
            for (k in 6 until 17) v[k] = Float.NaN
            v[17] = l.base[7]
            // CSS's composite order: a later animation wins for a property both animate.
            for (t in l.tracks) {
                val local = t.hold ?: (now - t.start)
                if (t.live(local)) { live = true; if (t.prop == 3 || t.prop == 17) scaling = true }
                val x = t.sample(local)
                if (x.isNaN()) continue
                when (t.prop) { 0 -> v[4] = x; 1 -> v[0] = x; 2 -> v[1] = x; 3 -> v[2] = x; 4 -> v[3] = x; 5 -> v[5] = x; in 6..17 -> v[t.prop] = x }
            }
            if (live) moving = true else l.settled = true
            val alpha = v[4].coerceIn(0f, 1f)
            if (alpha != l.alpha) { l.alpha = alpha; l.node.alpha = alpha }
            // A dash offset: the path again with the phase (author units × path units per unit), when it moved.
            val ops = l.ops
            if (ops != null && l.dashAt >= 0) {
                val phase = if (v[6].isNaN()) l.dashTarget else v[6] * l.base[6]
                if (!phase.isNaN() && phase != l.phase && (!live || l.row == 0 || rowShows?.shows(l.row) != false)) {
                    l.phase = phase
                    ops[l.dashAt] = java.lang.Float.floatToRawIntBits(phase)
                    again(l, ops)
                }
            }
            // A colour transition: the layer again in this frame's colour (the targets once it ended, each run its
            // own), when it changed.
            if (ops != null && (l.glyphColors != null || l.backgroundAt >= 0)) {
                val textSampled = sampled(9)
                val text = argb(9, 0); val background = argb(13, l.backgroundTarget)
                if (textSampled != l.textSampled || textSampled && text != l.textNow || background != l.backgroundNow) {
                    l.textSampled = textSampled; l.textNow = text; l.backgroundNow = background
                    l.glyphColors?.let { at -> for (k in at.indices) ops[at[k]] = if (textSampled) text else l.glyphTargets[k] }
                    if (l.backgroundAt >= 0) ops[l.backgroundAt] = background
                    val runs = l.runs
                    if (runs != null) recolor(l, runs, ops) else again(l, ops)
                }
            }
            if (l.turns || l.resetTurns) {
                l.resetTurns = false
                // In points about the pivot: translate, rotate, scale (a radius as a scale). Into the stream's pixels
                // through the layer's matrix: the pivot mapped, the translation as a vector; rotation and scale
                // carry over unchanged when that matrix is a similarity (no skew, one scale), which rows are.
                val radiusScale = if (l.base[5] > 0f) v[5] / l.base[5] else 1f
                val s = v[2] * radiusScale
                val sy = v[17] * radiusScale
                val m = l.m
                val px = m[0] * l.px + m[1] * l.py + m[2]
                val py = m[3] * l.px + m[4] * l.py + m[5]
                // A circle's centre moves its drawing from where it was recorded (the pivot).
                val dx = v[0] + (if (v[7].isNaN()) 0f else v[7] - l.px)
                val dy = v[1] + (if (v[8].isNaN()) 0f else v[8] - l.py)
                val tx = m[0] * dx + m[1] * dy
                val ty = m[3] * dx + m[4] * dy
                if (px != l.pivX || py != l.pivY || tx != l.tx || ty != l.ty || v[3] != l.rot || s != l.sc || sy != l.scY) origins?.moved(l.node)
                if (px != l.pivX || py != l.pivY) { l.pivX = px; l.pivY = py; l.node.pivotX = px - l.ox; l.node.pivotY = py - l.oy }
                if (tx != l.tx || ty != l.ty) { l.tx = tx; l.ty = ty; l.node.translationX = tx; l.node.translationY = ty }
                if (v[3] != l.rot) { l.rot = v[3]; l.node.rotationZ = v[3] }
                if (s != l.sc) { l.sc = s; l.node.scaleX = s }
                if (sy != l.scY) { l.scY = sy; l.node.scaleY = sy }
                val samplingScale = maxOf(kotlin.math.abs(s), kotlin.math.abs(sy))
                if (l.pixelated && ops != null && samplingScale != l.recordedScale) { l.recordedScale = samplingScale; again(l, ops) }
            }
            // While a scale plays, the layer is drawn once into an offscreen layer and that layer scaled: drawn
            // straight, its text was rasterized again at every scale (a dialog's 0.9 -> 1 entrance left ~5 MB of glyph
            // images in Skia's caches). The layer goes when the scale settles. Not for a layer whose drawing could not
            // be bounded (it holds another layer): its node is 16384 px square, and an offscreen layer that size cost
            // a Vulkan allocation of over 400 ms at each start (Expo Services' login mark, LLP 1115.003).
            val offscreen = scaling && !l.flat && l.bounded && !l.pixelated
            if (offscreen != l.composited) { l.composited = offscreen; l.node.setUseCompositingLayer(offscreen, null) }
        }
        return moving
    }

    /** Whether any layer still has a pending sample or live track. */
    fun playing() = layers.values.any { !it.settled }

    companion object {
        const val HEADER_WORDS = 17

        private fun progress(e: Easing?, input: Double, before: Boolean = false): Double {
            val x = input.coerceIn(0.0, 1.0)
            e ?: return x
            return when (e.kind) {
                1 -> bezier(e.p[0].toDouble(), e.p[1].toDouble(), e.p[2].toDouble(), e.p[3].toDouble(), x)
                2 -> steps(e.p[0].toInt(), e.p[1].toInt(), x, before)
                3 -> piecewise(e.p, x)
                else -> x
            }
        }

        private fun axis(c1: Double, c2: Double, t: Double): Double { val i = 1 - t; return 3 * i * i * t * c1 + 3 * i * t * t * c2 + t * t * t }
        private fun slope(c1: Double, c2: Double, t: Double): Double { val i = 1 - t; return 3 * i * i * c1 + 6 * i * t * (c2 - c1) + 3 * t * t * (1 - c2) }

        private fun bezier(x1: Double, y1: Double, x2: Double, y2: Double, x: Double): Double {
            if (x <= 0.0) return 0.0
            if (x >= 1.0) return 1.0
            var t = x
            var solved = false
            for (k in 0 until 8) {
                val err = axis(x1, x2, t) - x
                if (Math.abs(err) < 1e-7) { solved = true; break }
                val d = slope(x1, x2, t)
                if (Math.abs(d) < 1e-6) break
                t -= err / d
            }
            if (!solved) {
                var lo = 0.0; var hi = 1.0; t = x
                for (k in 0 until 64) {
                    if (hi - lo <= 1e-7) break
                    if (axis(x1, x2, t) < x) lo = t else hi = t
                    t = (lo + hi) * 0.5
                }
            }
            return axis(y1, y2, t)
        }

        /** Steps: position 0 jump-start, 1 jump-end, 2 jump-none, 3 jump-both. */
        private fun steps(count: Int, position: Int, x: Double, before: Boolean): Double {
            var current = Math.floor(x * count)
            if (position == 0 || position == 3) current += 1.0
            if (before && (x * count) % 1.0 == 0.0) current -= 1.0
            if (current < 0) current = 0.0
            val jumps = when (position) { 2 -> count - 1.0; 3 -> count + 1.0; else -> count.toDouble() }
            if (current > jumps) current = jumps
            return current / jumps
        }

        /** CSS linear(), matching motion/src/easing.rs, including Chrome's rule for duplicate first inputs. */
        internal fun piecewise(p: FloatArray, x: Double): Double {
            val n = p.size / 2
            if (n == 0) return x
            if (n == 1) return p[1].toDouble()
            for (k in n - 1 downTo 0) {
                if (x == p[2 * k].toDouble()) return p[2 * k + 1].toDouble()
            }
            var b = 1
            while (b < n - 1 && p[2 * b] <= x) b++
            val ai = p[2 * b - 2].toDouble()
            val ao = p[2 * b - 1].toDouble()
            val bi = p[2 * b].toDouble()
            val bo = p[2 * b + 1].toDouble()
            return if (bi == ai) bo else ao + (bo - ao) * (x - ai) / (bi - ai)
        }
    }
}
