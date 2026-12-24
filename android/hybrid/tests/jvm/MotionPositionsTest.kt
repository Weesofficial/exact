package exact.android

import android.content.res.Resources
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.view.View
import com.sun.management.ThreadMXBean
import java.lang.management.ManagementFactory
import java.nio.ByteBuffer
import java.nio.ByteOrder

internal fun testPackedPositionsAndSimpleLeaf() {
    fun buildInitDelta(): ByteArray {
        val buf = ByteBuffer.allocate(4096).order(ByteOrder.LITTLE_ENDIAN)
        buf.putLong(1L).putInt(1).put(1.toByte()) // rev=1, gen=1, whole=true
        buf.putInt(1).putInt(1) // roots=[1]
        buf.putInt(0) // removed
        buf.putInt(0) // renewed
        buf.putInt(11) // root(1), clipBox(2), boxes(3..6), checkbox(7), scroller(11), scrollBtn(12), zTop(13), asym(14)

        fun putBox(
            id: Int, parent: Int, kind: Int, role: Int, flags: Int,
            x: Float, y: Float, w: Float, h: Float,
            bg: Int, rTL: Float, rTR: Float, rBR: Float, rBL: Float,
            clip: Boolean, children: IntArray,
            contentW: Float = 0f, contentH: Float = 0f,
        ) {
            val mask = MASK_GEOM or MASK_PAINT or MASK_CLIP or MASK_CHILDREN or
                (if (flags and FLAG_SCROLLS != 0) MASK_SCROLL else 0)
            buf.putInt(id).put(mask.toByte())
            // MASK_GEOM
            buf.putInt(1).put(kind.toByte()).put(role.toByte()).putInt(flags).putInt(parent)
            buf.putFloat(x).putFloat(y).putFloat(w).putFloat(h).put(0.toByte())
            // MASK_PAINT
            buf.putInt(bg)
            repeat(4) { buf.putFloat(0f) }
            repeat(4) { buf.putInt(0) }
            buf.putFloat(rTL).putFloat(rTR).putFloat(rBR).putFloat(rBL)
            // MASK_CLIP
            buf.put(if (clip) 1.toByte() else 0.toByte())
            buf.putFloat(0f).putFloat(0f).putFloat(w).putFloat(h)
            // MASK_SCROLL
            if (flags and FLAG_SCROLLS != 0) {
                buf.putFloat(contentW).putFloat(contentH)
                buf.putFloat(Float.NEGATIVE_INFINITY).putFloat(Float.POSITIVE_INFINITY)
            }
            // MASK_CHILDREN
            buf.putInt(children.size)
            for (c in children) buf.putInt(c)
        }

        putBox(1, 0, KIND_BOX, ROLE_NONE, 0, 0f, 0f, 200f, 200f, 0xFF000000.toInt(), 0f, 0f, 0f, 0f, true, intArrayOf(2, 7, 11))
        putBox(2, 1, KIND_BOX, ROLE_NONE, 0, 0f, 0f, 120f, 120f, 0xFF111111.toInt(), 0f, 0f, 0f, 0f, true, intArrayOf(3, 4, 5, 6, 13, 14))
        putBox(3, 2, KIND_BOX, ROLE_NONE, FLAG_PRESSABLE, 0f, 10f, 16f, 16f, 0xFF0000FF.toInt(), 0f, 0f, 0f, 0f, false, IntArray(0))
        putBox(4, 2, KIND_BOX, ROLE_NONE, FLAG_PRESSABLE, 20f, 10f, 20f, 20f, 0xFF0088FF.toInt(), 8f, 8f, 8f, 8f, false, IntArray(0))
        putBox(5, 2, KIND_BOX, ROLE_NONE, FLAG_PRESSABLE, 45f, 10f, 16f, 16f, 0xFFFF0000.toInt(), 8f, 8f, 8f, 8f, false, IntArray(0))
        putBox(6, 2, KIND_BOX, ROLE_NONE, FLAG_PRESSABLE, 70f, 10f, 16f, 16f, 0xFF0000FF.toInt(), 8f, 8f, 8f, 8f, false, IntArray(0))
        putBox(7, 1, KIND_PRESSABLE, ROLE_CHECKBOX, FLAG_PRESSABLE, 160f, 80f, 24f, 24f, 0xFF444444.toInt(), 4f, 4f, 4f, 4f, false, IntArray(0))
        putBox(11, 1, KIND_SCROLL, ROLE_NONE, FLAG_SCROLLS, 0f, 120f, 200f, 80f, 0xFF222222.toInt(), 0f, 0f, 0f, 0f, true, intArrayOf(12), 200f, 400f)
        putBox(12, 11, KIND_BOX, ROLE_NONE, FLAG_PRESSABLE, 10f, 100f, 40f, 20f, 0xFFFFFF00.toInt(), 0f, 0f, 0f, 0f, false, IntArray(0))
        putBox(13, 2, KIND_BOX, ROLE_NONE, FLAG_PRESSABLE, 0f, 0f, 16f, 16f, 0xFF00FF00.toInt(), 8f, 8f, 8f, 8f, false, IntArray(0))
        // Asymmetric corners: must decline tryDrawSimpleLeaf and use drawPath.
        putBox(14, 2, KIND_BOX, ROLE_NONE, 0, 80f, 60f, 20f, 20f, 0xFFFF00FF.toInt(), 20f, 10f, 10f, 10f, false, IntArray(0))

        repeat(4) { buf.putInt(0) } // gestures, removed gestures, styles, reorders
        return buf.array().copyOf(buf.position())
    }

    fun buildPosnDelta(
        rev: Long,
        moves: List<Triple<Int, Float, Float>>,
        gen: Int = 1,
    ): ByteArray {
        val size = 21 + moves.size * 12
        val buf = ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN)
        buf.putLong(rev).putInt(gen).put(2.toByte())
        buf.putInt(POSN_MAGIC).putInt(moves.size)
        for ((id, x, y) in moves) {
            buf.putInt(id).putFloat(x).putFloat(y)
        }
        return buf.array()
    }

    fun buildCheckboxToggleDelta(rev: Long, checked: Boolean): ByteArray {
        val buf = ByteBuffer.allocate(256).order(ByteOrder.LITTLE_ENDIAN)
        buf.putLong(rev).putInt(1).put(0.toByte())
        buf.putInt(1).putInt(1) // roots=[1]
        buf.putInt(0).putInt(0) // removed, renewed
        buf.putInt(1) // 1 node (checkbox 7)
        buf.putInt(7).put(MASK_GEOM.toByte())
        val flags = FLAG_PRESSABLE or (if (checked) FLAG_AX_CHECKED else 0)
        buf.putInt(1).put(KIND_PRESSABLE.toByte()).put(ROLE_CHECKBOX.toByte()).putInt(flags).putInt(1)
        buf.putFloat(160f).putFloat(80f).putFloat(24f).putFloat(24f).put(0.toByte())
        repeat(4) { buf.putInt(0) }
        return buf.array().copyOf(buf.position())
    }

    val scene = SceneState()
    scene.applyDelta(buildInitDelta())
    scene.nodes[11]!!.scrollY = 80f // scroll child 12 into view at screen y = 120 + (100 - 80) = 140

    // 1. Hit testing & accessibility before move.
    requireHybridEquals(3, hitTestScene(scene, 0, { null }, 8f, 18f).pressableId, "hit box 3 before move")
    requireHybridEquals(12, hitTestScene(scene, 0, { null }, 20f, 145f).pressableId, "hit scroller child 12 before move")
    requireHybridEquals(3, CanvasAccessibility.hitVirtualAt(scene, 8f, 18f, 200f, 200f), "ax hit box 3 before move")

    // 2. Accessibility state-change maps must clear on POSN just as ordinary applyDelta does (finding 9).
    scene.enableAccessibilityTracking()
    scene.applyDelta(buildCheckboxToggleDelta(2L, checked = true))
    requireHybridEquals(AX_CHANGE_CHECKED, scene.axStateChanged[7], "checkbox delta records AX_CHANGE_CHECKED")
    requireHybridTrue(scene.axTouchedIds.contains(7)) { "checkbox delta records axTouchedIds" }
    val seqAfterCheckbox = scene.axDeltaSeq

    val moves = listOf(
        Triple(3, 50f, 50f),
        Triple(4, 70f, 50f),
        Triple(5, 130f, 10f), // clipped by parent 2 (width=120)
        Triple(6, 20f, 20f),
        Triple(12, 60f, 130f), // moved inside scroller 11
        Triple(13, 20f, 20f), // sits on top of box 6 in paint/hit order
    )
    scene.applyDelta(buildPosnDelta(3L, moves))
    requireHybridEquals(seqAfterCheckbox + 1L, scene.axDeltaSeq, "POSN increments axDeltaSeq")
    requireHybridTrue(scene.axStateChanged.isEmpty()) { "POSN must clear previous axStateChanged entries" }
    requireHybridTrue(scene.axTouchedIds.isEmpty()) { "POSN must clear previous axTouchedIds entries" }

    // 3. Hit testing and accessibility bounds follow POSN moves, clip, scroller, and z-order.
    requireHybridEquals(0, hitTestScene(scene, 0, { null }, 8f, 18f).pressableId, "old box 3 pos misses")
    requireHybridEquals(3, hitTestScene(scene, 0, { null }, 58f, 58f).pressableId, "new box 3 pos hits")
    requireHybridEquals(13, hitTestScene(scene, 0, { null }, 28f, 28f).pressableId, "topmost sibling 13 wins over box 6")
    requireHybridEquals(0, hitTestScene(scene, 0, { null }, 138f, 18f).pressableId, "box 5 clipped outside box 2")
    requireHybridEquals(0, hitTestScene(scene, 0, { null }, 20f, 145f).pressableId, "old scroller child 12 pos misses")
    requireHybridEquals(12, hitTestScene(scene, 0, { null }, 70f, 175f).pressableId, "moved scroller child 12 hits")
    requireHybridEquals(View.NO_ID, CanvasAccessibility.hitVirtualAt(scene, 8f, 18f, 200f, 200f), "ax old box 3 misses")
    requireHybridEquals(3, CanvasAccessibility.hitVirtualAt(scene, 58f, 58f, 200f, 200f), "ax new box 3 hits")
    requireHybridEquals(13, CanvasAccessibility.hitVirtualAt(scene, 28f, 28f, 200f, 200f), "ax topmost sibling 13 wins")
    requireHybridEquals(View.NO_ID, CanvasAccessibility.hitVirtualAt(scene, 138f, 18f, 200f, 200f), "ax clipped box 5 hidden")
    requireHybridEquals(12, CanvasAccessibility.hitVirtualAt(scene, 70f, 175f, 200f, 200f), "ax moved scroller child 12 hits")

    // 4. Atomic fail-closed validation on malformed POSN payloads (P13):
    //    a valid first record followed by a duplicate, a NaN, or a wrong generation (plus bad magic,
    //    unknown node, trailing bytes) must not advance applyStamp, must not mutate the first node's
    //    lastApplyStamp/posnSeenStamp/coordinates, must keep local scroll offsets & authored scroll
    //    recognition intact, and must allocate 0 bytes per node.
    val scrollReqStamp = scene.applyStamp
    scene.scrollRequests = HashMap<Int, ScrollRequest>().apply {
        put(11, ScrollRequest(1, null, 10f, scrollReqStamp, false, null))
    }
    requireHybridTrue(scene.wroteScroll(11, across = false)) { "authored scroll recognized before malformed POSN" }
    val revBeforeBad = scene.revision
    val genBeforeBad = scene.generation
    val stampBeforeBad = scene.applyStamp
    val box3BeforeBad = scene.nodeById(3)!!
    val box3XBeforeBad = box3BeforeBad.x
    val box3ApplyStampBeforeBad = box3BeforeBad.lastApplyStamp
    val scrollYBeforeBad = scene.nodeById(11)!!.scrollY

    fun assertStateUntouched(label: String) {
        requireHybridEquals(revBeforeBad, scene.revision, "$label leaves revision untouched")
        requireHybridEquals(genBeforeBad, scene.generation, "$label leaves generation untouched")
        requireHybridEquals(stampBeforeBad, scene.applyStamp, "$label leaves applyStamp untouched")
        requireHybridEquals(box3XBeforeBad, box3BeforeBad.x, "$label leaves first node x untouched")
        requireHybridEquals(box3ApplyStampBeforeBad, box3BeforeBad.lastApplyStamp, "$label leaves first node lastApplyStamp untouched")
        requireHybridEquals(scrollYBeforeBad, scene.nodeById(11)!!.scrollY, "$label preserves local scrollY offset")
        requireHybridTrue(scene.scrollRequests != null) { "$label keeps scrollRequests" }
        requireHybridTrue(scene.wroteScroll(11, across = false)) { "$label preserves wroteScroll recognition" }
    }

    requireThrows("bad POSN magic") {
        val bad = ByteBuffer.allocate(21).order(ByteOrder.LITTLE_ENDIAN)
            .putLong(99L).putInt(1).put(2.toByte()).putInt(0x12345678).putInt(0)
        scene.applyDelta(bad.array())
    }
    assertStateUntouched("bad magic")

    requireThrows("unknown POSN node") {
        scene.applyDelta(buildPosnDelta(99L, listOf(Triple(3, 10f, 10f), Triple(9999, 1f, 2f)), gen = 1))
    }
    assertStateUntouched("unknown node")

    // Valid first record followed by a duplicate (matching generation):
    requireThrows("duplicate POSN node") {
        scene.applyDelta(buildPosnDelta(99L, listOf(Triple(3, 10f, 10f), Triple(3, 25f, 25f)), gen = 1))
    }
    assertStateUntouched("duplicate node")

    // Valid first record followed by a NaN (matching generation):
    requireThrows("non-finite POSN coordinate") {
        scene.applyDelta(buildPosnDelta(99L, listOf(Triple(3, 10f, 10f), Triple(4, Float.NaN, 1f)), gen = 1))
    }
    assertStateUntouched("non-finite coord")

    // A frame older than the scene, which may name a node number that was reused since:
    requireThrows("stale POSN revision") {
        scene.applyDelta(buildPosnDelta(revBeforeBad - 1, listOf(Triple(3, 10f, 10f)), gen = 1))
    }
    assertStateUntouched("stale revision")

    // Structurally valid frame with a wrong generation:
    requireThrows("wrong POSN generation") {
        scene.applyDelta(buildPosnDelta(99L, listOf(Triple(3, 10f, 10f), Triple(4, 20f, 20f)), gen = 9))
    }
    assertStateUntouched("wrong generation")

    requireThrows("trailing POSN bytes") {
        val bad = ByteBuffer.allocate(25).order(ByteOrder.LITTLE_ENDIAN)
            .putLong(99L).putInt(1).put(2.toByte()).putInt(POSN_MAGIC).putInt(0).putInt(0)
        scene.applyDelta(bad.array())
    }
    assertStateUntouched("trailing bytes")
    scene.scrollRequests = null

    // A valid POSN frame after rejected malformed frames still succeeds cleanly and preserves scrollY.
    scene.applyDelta(buildPosnDelta(4L, listOf(Triple(3, 52f, 52f)), gen = 1))
    requireHybridEquals(52f, scene.nodeById(3)!!.x, "valid POSN succeeds after rejected malformed POSN frames")
    requireHybridEquals(scrollYBeforeBad, scene.nodeById(11)!!.scrollY, "valid POSN keeps local scrollY")
    scene.applyDelta(buildPosnDelta(5L, listOf(Triple(3, 50f, 50f)), gen = 1))

    // 5. Drawing parity through ExactCanvasView's production tryDrawSimpleNode call vs general drawBackground:
    //    record exact device-space draw operations (command kind, bounds, radii, color, save count)
    //    AND compare RGBA8888 pixels, plus verify asymmetric corners, column clips, non-identity gestures,
    //    and predictive-back previews decline tryDrawSimpleNode.
    data class DrawOp(
        val kind: String,
        val l: Float, val t: Float, val r: Float, val b: Float,
        val rx: Float, val ry: Float,
        val color: Int,
        val style: Paint.Style,
    )
    class RecordingCanvas(bmp: Bitmap) : Canvas(bmp) {
        val ops = ArrayList<DrawOp>()
        var saveCalls = 0
        private var tx = 0f
        private var ty = 0f
        private val txStack = ArrayList<Pair<Float, Float>>()

        override fun save(): Int {
            saveCalls++
            txStack.add(tx to ty)
            return super.save()
        }

        override fun restoreToCount(saveCount: Int) {
            while (txStack.size >= saveCount) {
                val prev = txStack.removeAt(txStack.lastIndex)
                tx = prev.first
                ty = prev.second
            }
            super.restoreToCount(saveCount)
        }

        override fun translate(dx: Float, dy: Float) {
            tx += dx
            ty += dy
            super.translate(dx, dy)
        }

        override fun drawRect(left: Float, top: Float, right: Float, bottom: Float, paint: Paint) {
            ops.add(DrawOp("rect", left + tx, top + ty, right + tx, bottom + ty, 0f, 0f, paint.color, paint.style))
            super.drawRect(left, top, right, bottom, paint)
        }

        override fun drawRoundRect(left: Float, top: Float, right: Float, bottom: Float, rx: Float, ry: Float, paint: Paint) {
            ops.add(DrawOp("rrect", left + tx, top + ty, right + tx, bottom + ty, rx, ry, paint.color, paint.style))
            super.drawRoundRect(left, top, right, bottom, rx, ry, paint)
        }

        override fun drawPath(path: Path, paint: Paint) {
            ops.add(DrawOp("path", tx, ty, 0f, 0f, 0f, 0f, paint.color, paint.style))
            super.drawPath(path, paint)
        }
    }

    val primitives = CanvasPrimitives(
        1f, TextMeasurer(1f), ExactVectorRenderer(Resources.getSystem().assets), ExactThemeState(),
    )
    val bmpFast = Bitmap.createBitmap(140, 140, Bitmap.Config.ARGB_8888)
    val bmpGeneral = Bitmap.createBitmap(140, 140, Bitmap.Config.ARGB_8888)
    val cFast = RecordingCanvas(bmpFast)
    val cGen = RecordingCanvas(bmpGeneral)
    val box2 = scene.nodeById(2)!!

    cFast.save()
    cFast.clipRect(0f, 0f, box2.width, box2.height)
    for (cid in box2.children) {
        val child = scene.nodeById(cid)!!
        val drewFast = ExactCanvasView.tryDrawSimpleNode(
            cFast, scene, child, child.x, child.y, child.width, child.height,
            colClipWPx = 0f, gt = null, isIncomingPreview = false, isOutgoingPreview = false,
            primitives = primitives,
        )
        if (cid == 14) {
            requireHybridTrue(!drewFast) { "asymmetric rounded box 14 must decline tryDrawSimpleNode and use general drawPath" }
        } else {
            requireHybridTrue(drewFast) { "simple solid box $cid must use ExactCanvasView.tryDrawSimpleNode" }
        }
        if (!drewFast) {
            val s = cFast.save()
            cFast.translate(child.x, child.y)
            primitives.drawBackground(cFast, scene, child, child.width, child.height, true)
            cFast.restoreToCount(s)
        }
    }
    cFast.restoreToCount(1)

    // Production guards on ExactCanvasView.tryDrawSimpleNode: column clip, active gesture transform,
    // and predictive-back preview must all decline the simple-leaf fast path.
    val simpleBox = scene.nodeById(3)!!
    requireHybridTrue(
        !ExactCanvasView.tryDrawSimpleNode(
            cFast, scene, simpleBox, simpleBox.x, simpleBox.y, simpleBox.width, simpleBox.height,
            colClipWPx = 80f, gt = null, isIncomingPreview = false, isOutgoingPreview = false,
            primitives = primitives,
        ),
    ) { "column clip must decline tryDrawSimpleNode" }
    val activeGt = GestureController.TransformState().apply { rotateDeg = 15f }
    requireHybridTrue(
        !ExactCanvasView.tryDrawSimpleNode(
            cFast, scene, simpleBox, simpleBox.x, simpleBox.y, simpleBox.width, simpleBox.height,
            colClipWPx = 0f, gt = activeGt, isIncomingPreview = false, isOutgoingPreview = false,
            primitives = primitives,
        ),
    ) { "non-identity gesture transform must decline tryDrawSimpleNode" }
    requireHybridTrue(
        !ExactCanvasView.tryDrawSimpleNode(
            cFast, scene, simpleBox, simpleBox.x, simpleBox.y, simpleBox.width, simpleBox.height,
            colClipWPx = 0f, gt = null, isIncomingPreview = true, isOutgoingPreview = false,
            primitives = primitives,
        ),
    ) { "predictive-back preview must decline tryDrawSimpleNode" }

    cGen.save()
    cGen.clipRect(0f, 0f, box2.width, box2.height)
    for (cid in box2.children) {
        val child = scene.nodeById(cid)!!
        val hasRadius = child.radiusTL > 0f || child.radiusTR > 0f || child.radiusBR > 0f || child.radiusBL > 0f
        val s = cGen.save()
        cGen.translate(child.x, child.y)
        primitives.drawBackground(cGen, scene, child, child.width, child.height, hasRadius)
        cGen.restoreToCount(s)
    }
    cGen.restoreToCount(1)

    // Simple path emits identical device-space commands and pixels with fewer canvas saves.
    requireHybridEquals(cGen.ops, cFast.ops, "tryDrawSimpleNode emits identical device-space draw ops as general path")
    requireHybridEquals(2, cFast.saveCalls, "only clip + asymmetric box 14 call canvas.save on fast path")
    requireHybridEquals(1 + box2.children.size, cGen.saveCalls, "general path saves per child")
    for (py in 0 until 140) {
        for (px in 0 until 140) {
            requireHybridEquals(bmpGeneral.getPixel(px, py), bmpFast.getPixel(px, py), "leaf pixel parity at ($px,$py)")
        }
    }
    requireHybridEquals(0xFF00FF00.toInt(), bmpFast.getPixel(28, 28), "green sibling 13 painted over blue box 6")
    requireHybridEquals(0, bmpFast.getPixel(132, 18), "clipped box 5 leaves outside pixels clear")
    // Verify the comparison actually fails if the simple path draws something else.
    val wrong = cFast.ops.toMutableList()
    wrong[0] = wrong[0].copy(l = wrong[0].l + 1f)
    requireHybridTrue(wrong != cGen.ops) { "recording comparison must detect coordinate/shape divergence" }

    // LLP 1247.000 D2. Publish the entire scene before acknowledging it, including empty image lists.
    fun runPublishOrder(
        isPosOnly: Boolean,
        hasNativeViews: Boolean,
        throwInDialog: Boolean = false,
    ): List<String> {
        val log = ArrayList<String>()
        publishAppliedScene(
            isPosOnly = isPosOnly,
            hasNativeViews = hasNativeViews,
            hasFields = true,
            hasCommands = true,
            commitPlacement = { log.add("placement") },
            applyAuthoredScroll = { log.add("scroll") },
            syncImages = { log.add("images") },
            syncVideo = { log.add("video") },
            syncGestures = { log.add("gestures") },
            syncDialogs = {
                log.add("dialogs")
                if (throwInDialog) throw IllegalStateException("dialog.show failed")
            },
            syncFields = { log.add("fields") },
            applyCommands = { log.add("commands") },
            registerSplashExit = { log.add("splash") },
            updateCanvas = { log.add("canvas") },
            finishAndAcknowledge = { log.add("ack") },
        )
        return log
    }
    requireHybridEquals(
        listOf("placement", "scroll", "images", "gestures", "video", "dialogs", "fields", "commands", "splash", "canvas", "ack"),
        runPublishOrder(isPosOnly = false, hasNativeViews = false),
        "ordinary plain-app publication order (ack after images, video, dialogs, fields, commands, canvas)",
    )
    requireHybridEquals(
        listOf("placement", "scroll", "images", "video", "fields", "commands", "splash", "canvas", "ack"),
        runPublishOrder(isPosOnly = false, hasNativeViews = true),
        "ordinary native-view publication order (ack after UI synchronization)",
    )
    requireHybridEquals(
        listOf("images", "video", "fields", "splash", "canvas", "ack"),
        runPublishOrder(isPosOnly = true, hasNativeViews = false),
        "POSN publication order (ack after images, video, fields, canvas)",
    )
    val failedLog = ArrayList<String>()
    requireThrows("dialog.show() failure prevents acknowledgement") {
        publishAppliedScene(
            isPosOnly = false,
            hasNativeViews = false,
            hasFields = true,
            hasCommands = true,
            commitPlacement = { failedLog.add("placement") },
            applyAuthoredScroll = { failedLog.add("scroll") },
            syncImages = { failedLog.add("images") },
            syncVideo = { failedLog.add("video") },
            syncGestures = { failedLog.add("gestures") },
            syncDialogs = {
                failedLog.add("dialogs")
                throw IllegalStateException("dialog.show failed")
            },
            syncFields = { failedLog.add("fields") },
            applyCommands = { failedLog.add("commands") },
            registerSplashExit = { failedLog.add("splash") },
            updateCanvas = { failedLog.add("canvas") },
            finishAndAcknowledge = { failedLog.add("ack") },
        )
    }
    requireHybridTrue(!failedLog.contains("ack")) { "ack must not run when dialog.show() throws" }

    // 7. Chunked O(1) lookup: small static scenes allocate 0 chunk slots; larger/POSN scenes
    //    populate chunks, serve nodeById from chunks (not HashMap fallback), cap sparse IDs to
    //    <= 512 refs, and release back to 0 slots on clear.
    val smallStatic = SceneState()
    smallStatic.applyDelta(buildInitDelta())
    requireHybridEquals(
        0,
        smallStatic.chunkTableSlotsForTest(),
        "small static scene (<64 nodes, no POSN) must allocate 0 node chunk slots",
    )

    val sparseScene = SceneState()
    val sparseCount = 70
    val sparseBuf = ByteBuffer.allocate(256 + sparseCount * 64).order(ByteOrder.LITTLE_ENDIAN)
    sparseBuf.putLong(1L).putInt(1).put(1.toByte())
    sparseBuf.putInt(1).putInt(32768)
    sparseBuf.putInt(0).putInt(0)
    sparseBuf.putInt(sparseCount)
    for (i in 0 until sparseCount) {
        val nid = if (i == 0) 32768 else 32768 + i
        sparseBuf.putInt(nid).put(MASK_GEOM.toByte())
        sparseBuf.putInt(1).put(KIND_BOX.toByte()).put(ROLE_NONE.toByte()).putInt(0).putInt(0)
        sparseBuf.putFloat(10f + i).putFloat(20f).putFloat(30f).putFloat(40f).put(0.toByte())
    }
    repeat(4) { sparseBuf.putInt(0) }
    sparseScene.applyDelta(sparseBuf.array().copyOf(sparseBuf.position()))
    requireHybridTrue(sparseScene.nodeById(32768)?.x == 10f) { "sparse node 32768 resolves via chunk table" }
    // Verify nodeById actually uses the chunk table (not just HashMap fallback):
    // clearing nodes directly leaves the chunk slot intact so nodeById still resolves from chunks.
    requireHybridTrue(sparseScene.chunkTableSlotsForTest() in 256..512) {
        "70 nodes at 32768..32837 must use one 256-slot chunk + directory (got ${sparseScene.chunkTableSlotsForTest()} slots)"
    }
    val savedSparse = sparseScene.nodes.remove(32768)!!
    requireHybridTrue(sparseScene.nodeById(32768) === savedSparse) {
        "nodeById must read from the chunk table before falling back to nodes HashMap"
    }
    sparseScene.nodes[32768] = savedSparse
    val sparseTf = ByteBuffer.allocate(64).order(ByteOrder.LITTLE_ENDIAN).apply {
        putInt(0x45585446).put(0.toByte()).putInt(0).putInt(1)
        putInt(32768).putFloat(5f).putFloat(6f).putFloat(0f).putFloat(0f).putFloat(0f)
        flip()
    }
    sparseScene.transforms.applyTail(sparseTf, sparseScene)
    requireHybridEquals(5f, sparseScene.transforms.dx(sparseScene.nodeById(32768)!!), "sparse transform 32768 resolves")
    requireHybridTrue(sparseScene.transforms.chunkTableSlotsForTest() in 256..512) {
        "sparse transform 32768 must use one 256-slot chunk + directory (got ${sparseScene.transforms.chunkTableSlotsForTest()} slots)"
    }
    // Clearing a large scene releases chunk tables completely back to 0 slots.
    val emptyWhole = ByteBuffer.allocate(64).order(ByteOrder.LITTLE_ENDIAN).apply {
        putLong(2L).putInt(2).put(1.toByte())
        repeat(8) { putInt(0) }
    }
    sparseScene.applyDelta(emptyWhole.array().copyOf(emptyWhole.position()))
    requireHybridEquals(0, sparseScene.chunkTableSlotsForTest(), "clearing scene releases node chunk table")
    requireHybridEquals(0, sparseScene.transforms.chunkTableSlotsForTest(), "clearing scene releases transform chunk table")

    // 8. Zero JVM heap allocation for warm ByteArray POSN applyDelta and ExactTransforms.applyTail,
    //    using non-cached integer node IDs (> 127) so any HashMap/Integer boxing would allocate.
    val heap = ManagementFactory.getPlatformMXBean(ThreadMXBean::class.java)
    check(heap.isThreadAllocatedMemoryEnabled)
    val highScene = SceneState()
    val highIds = IntArray(80) { 1000 + it }
    val highInit = ByteBuffer.allocate(256 + highIds.size * 64).order(ByteOrder.LITTLE_ENDIAN)
    highInit.putLong(1L).putInt(1).put(1.toByte())
    highInit.putInt(1).putInt(1000)
    highInit.putInt(0).putInt(0)
    highInit.putInt(highIds.size)
    for (i in highIds.indices) {
        val nid = highIds[i]
        val parent = if (i == 0) 0 else 1000
        val w = if (i == 0) 400f else 16f
        val h = if (i == 0) 400f else 16f
        highInit.putInt(nid).put(MASK_GEOM.toByte())
        highInit.putInt(1).put(KIND_BOX.toByte()).put(ROLE_NONE.toByte()).putInt(0).putInt(parent)
        highInit.putFloat(if (i == 0) 0f else i * 2f).putFloat(if (i == 0) 0f else 20f).putFloat(w).putFloat(h).put(0.toByte())
    }
    repeat(4) { highInit.putInt(0) }
    highScene.applyDelta(highInit.array().copyOf(highInit.position()))
    val highMovesA = highIds.drop(1).map { id -> Triple(id, (id - 1000) * 2f + 1f, 20f) }
    val highMovesB = highIds.drop(1).map { id -> Triple(id, (id - 1000) * 2f + 3f, 22f) }
    val warmBufA = buildPosnDelta(10L, highMovesA)
    val warmBufB = buildPosnDelta(11L, highMovesB)
    var highRev = 11L
    fun applyNext(i: Int) {
        val frame = if ((i and 1) == 0) warmBufA else warmBufB
        highRev++
        for (b in 0 until 8) frame[b] = (highRev shr (8 * b)).toByte()
        highScene.applyDelta(frame)
    }
    repeat(200) { i -> applyNext(i) }
    fun measurePosnAlloc(): Long {
        val before = heap.currentThreadAllocatedBytes
        repeat(200) { i -> applyNext(i) }
        return heap.currentThreadAllocatedBytes - before
    }
    // Allow at most the 48-byte HeapByteBuffer wrapper per call if escape analysis does not scalar-replace it;
    // with 79 non-cached IDs (> 127), any boxed HashMap lookup would allocate >= 200 * 79 * 16 = 252,800 B.
    val allocPosn = minOf(measurePosnAlloc(), measurePosnAlloc(), measurePosnAlloc())
    requireHybridTrue(allocPosn <= 200L * 64L) {
        "200 warm POSN ByteArray applyDelta calls over IDs 1001..1079 must allocate 0 per-node bytes (got $allocPosn B)"
    }

    fun buildTfBuf(offset: Float) = ByteBuffer.allocate(4 + 1 + 4 + 4 + 16 * 24).order(ByteOrder.LITTLE_ENDIAN).apply {
        putInt(0x45585446).put(0.toByte()).putInt(0).putInt(16)
        for (i in 1..16) {
            putInt(1000 + i).putFloat(12f + offset).putFloat(24f + offset).putFloat(0f).putFloat(0f).putFloat(0f)
        }
        flip()
    }
    val tfBufA = buildTfBuf(0f)
    val tfBufB = buildTfBuf(3f)
    repeat(200) { i ->
        val b = if ((i and 1) == 0) tfBufA else tfBufB
        b.position(0)
        highScene.transforms.applyTail(b, highScene)
    }
    fun measureTfAlloc(): Long {
        val before = heap.currentThreadAllocatedBytes
        repeat(200) { i ->
            val b = if ((i and 1) == 0) tfBufA else tfBufB
            b.position(0)
            highScene.transforms.applyTail(b, highScene)
        }
        return heap.currentThreadAllocatedBytes - before
    }
    val allocTf = minOf(measureTfAlloc(), measureTfAlloc(), measureTfAlloc())
    requireHybridEquals(0L, allocTf, "200 warm EXTF translation applyTail calls over IDs 1001..1016 must allocate 0 bytes")

    // 9. Percentage translation and rotation EXTF updates invalidate accessibility geometry
    //    (axTopologyChanged = true) without relying on native-view tracking or MOTN rows.
    val axTfScene = SceneState()
    axTfScene.applyDelta(buildInitDelta())
    axTfScene.enableAccessibilityTracking()
    fun buildExtfDelta(rev: Long, txPct: Float, angle: Float, id: Int = 3): ByteArray {
        val buf = ByteBuffer.allocate(128).order(ByteOrder.LITTLE_ENDIAN)
        buf.putLong(rev).putInt(1).put(0.toByte())
        buf.putInt(1).putInt(1) // roots=[1]
        buf.putInt(0).putInt(0) // removed, renewed
        buf.putInt(0) // 0 nodes
        repeat(4) { buf.putInt(0) } // gestures, removed gestures, styles, reorders
        buf.putInt(0x45585446).put(2.toByte()).putInt(0).putInt(1) // EXTF with angles
        buf.putInt(id).putFloat(0f).putFloat(0f).putFloat(txPct).putFloat(0f).putFloat(0f).putFloat(angle)
        return buf.array().copyOf(buf.position())
    }
    axTfScene.applyDelta(buildExtfDelta(2L, txPct = 50f, angle = 0f))
    requireHybridTrue(axTfScene.axTopologyChanged) { "initial percentage translation must mark axTopologyChanged" }
    axTfScene.axTopologyChanged = false
    axTfScene.applyDelta(buildExtfDelta(3L, txPct = 100f, angle = 0f))
    requireHybridTrue(axTfScene.axTopologyChanged) { "updated percentage translation must mark axTopologyChanged" }
    axTfScene.axTopologyChanged = false
    axTfScene.applyDelta(buildExtfDelta(4L, txPct = 100f, angle = 45f))
    requireHybridTrue(axTfScene.axTopologyChanged) { "updated planar rotation must mark axTopologyChanged" }
    axTfScene.axTopologyChanged = false
    axTfScene.applyDelta(buildExtfDelta(5L, txPct = 100f, angle = 45f))
    requireHybridTrue(!axTfScene.axTopologyChanged) { "unchanged EXTF row must leave axTopologyChanged false" }

    val native = SceneState().apply {
        trackNativeViews = true
        applyDelta(buildInitDelta())
    }
    val child = native.nodes.getValue(3).apply { kind = KIND_NATIVE_VIEW }
    var previous = 0f
    for (percent in listOf(25f, 50f, 50f, 0f)) {
        val before = native.nativeViewLayoutSeq
        native.applyDelta(buildExtfDelta(native.revision + 1, percent, 0f, child.parentId))
        requireHybridEquals(percent != previous, native.nativeViewLayoutSeq != before, "native layout invalidation")
        val box = checkNotNull(projectNativeViewGeometryCore(native, child))
        requireHybridEquals(120f * percent / 100f, box.leftDp, "native translation")
        previous = percent
    }
}
