package dev.exact.canvas

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.fonts.Font
import java.nio.IntBuffer

/**
 * Whether a stroked polyline is drawn as lines and discs ([Player.strokePolyline]): where HWUI rasterizes paths on the
 * CPU (PowerVR's Vulkan: no multisampled path rendering). Elsewhere it stays a path, which the GPU strokes for less
 * CPU than the lines take (Mali, crypto's fling: lines 22 MB less and 10% more CPU). poly=1|0 to compare.
 */
/** Small paths kept as pictures ([Player.icon]): a symbol's fill or stroke, the same in every row, drawn from a bitmap
 * as Android draws a vector drawable. On PowerVR HWUI has no GPU path for them: each was stroked and filled into a mask
 * on RenderThread and its workers, for every row that came (easy on a Pixel 10 Pro XL at 12k dp/s: 30 ms/s of hwuiTask
 * the Views app does not have). On Mali the first frame's path atlas compiles the driver's shaders (~8 ms on a
 * Pixel 9a). icons=0|1 to compare. */
internal object Icons {
    @JvmField var on = true
    const val MAX = 160
    const val CAP = 256
    data class Key(val a: Long, val b: Long, val n: Int)
    class Entry(val bmp: Bitmap, val dx: Float, val dy: Float)
    val map = java.util.concurrent.ConcurrentHashMap<Key, Entry>()
}

internal object Polylines {
    @JvmField var mesh = true
    @JvmField var on = try {
        Class.forName("android.os.SystemProperties").getMethod("get", String::class.java).invoke(null, "ro.hardware.vulkan") == "powervr"
    } catch (e: Exception) { false }
}

/** Picture [id] (announced by IMAGE_DEF, [w]×[h]) as a bitmap: with [hwbuf], straight into a GPU buffer wrapped as a
 * hardware bitmap (as an image loader's decode-to-hardware bitmap is: no heap copy, no upload on the RenderThread). */
internal fun makePicture(id: Int, w: Int, h: Int, hwbuf: Boolean): Bitmap {
    if (hwbuf) {
        // The picture was decoded into a GPU buffer: wrap that one (no copy at all).
        val own = try { Native.imageBuffer(id) } catch (e: UnsatisfiedLinkError) { null }
        if (own != null) {
            val bmp = Bitmap.wrapHardwareBuffer(own, android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.SRGB))
            own.close()
            if (bmp != null) return bmp
        }
        val hb = android.hardware.HardwareBuffer.create(w, h, android.hardware.HardwareBuffer.RGBA_8888, 1,
            android.hardware.HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE or android.hardware.HardwareBuffer.USAGE_CPU_WRITE_OFTEN)
        val ok = try { Native.copyImageToBuffer(id, hb) } catch (e: UnsatisfiedLinkError) { false }
        val bmp = if (ok) Bitmap.wrapHardwareBuffer(hb, android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.SRGB)) else null
        hb.close()
        if (bmp != null) return bmp
    }
    val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
    Native.copyImage(id, bmp)
    bmp.prepareToDraw()
    return bmp
}

/**
 * Replays an op stream (exact2's host/painted/src/canvas.rs) onto a Canvas. Its scratch objects are its own: one
 * Player a thread. [image] and [row] resolve ids; [group] gives a scroller's node (main thread only).
 */
internal class Player(private val fonts: Map<Int, Font>) {
    var origins: PaintedOrigins? = null
    var image: (Int) -> Bitmap? = { null }
    /** A platform element's node (op 28, [Natives]). */
    var native: (Int) -> android.graphics.RenderNode? = { null }
    /** A picture's animated drawable (op 26), drawn in its still's place; HWUI plays it on the RenderThread. */
    var animated: (Int) -> android.graphics.drawable.Drawable? = { null }
    private val bounds = android.graphics.Rect()
    var row: (Int) -> android.graphics.RenderNode? = { null }
    var slot: (Int) -> android.graphics.RenderNode? = { null }
    /** A node exact2's reader animates (op 29, [Layers]). */
    var layer: (Int) -> android.graphics.RenderNode? = { null }
    var shared: (Long) -> android.graphics.RenderNode? = { null }
    var group: ((Int) -> android.graphics.RenderNode)? = null
    /** Notified whenever [replay] records a group's RenderNode (including nested groups). */
    var onGroupRecorded: ((Int) -> Unit)? = null
    private class OpenGroup(
        val id: Int,
        val node: android.graphics.RenderNode,
        val outer: Canvas,
        val parentChildren: ArrayList<PaintedOrigins.Placement>?,
        val clipBase: Int,
        val reused: Boolean,
        val shiftX: Float,
        val shiftY: Float,
        val fallback: RectF?,
    )
    /** What is drawn in place of a scroller's own node, for one whose edge the reader stretches ([Scrolling]). */
    var holder: ((Int) -> android.graphics.RenderNode?)? = null
    var width = 0
    var height = 0
    /** How many device pixels a CSS pixel is ([Device.scale]): the scale the stream's matrices include. */
    var density: () -> Float = { 1f }
    /** The window in the stream's pixels: an edge box's background reaches past the view into its bars' bands. */
    val window = RectF()
    /** The scale an animated layer's node is drawn at beyond the stream's matrices ([Layers]): part of a pixelated
     * image's enlargement. */
    var layerScale = 1f
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val glyphPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private var imageTint: Int? = null
    private var imageRendering = 0
    private var imageMode = 0
    private val clipUnion = Path()
    private val maskPaint = Paint().apply {
        xfermode = android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.DST_IN)
    }
    private fun tintImage() {
        imageMode = imageRendering
        imageRendering = 0
        imagePaint.isFilterBitmap = imageMode != 1
        imagePaint.colorFilter = imageTint?.let {
            android.graphics.PorterDuffColorFilter(it, android.graphics.PorterDuff.Mode.SRC_IN)
        }
        imageTint = null
    }
    private val imagePaint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val src = RectF()
    private val dstRect = RectF()
    private val matrix = Matrix()
    private val values = FloatArray(9)
    /** Op 55's matrix, apart from [values], which holds the stream's current one. */
    private val throughValues = FloatArray(9)
    private val shaderMatrix = Matrix()
    private val shaderValues = FloatArray(9)
    private val rect = RectF()
    private val radii = FloatArray(8)
    private val inner = RectF()
    private val innerRadii = FloatArray(8)
    private val strip = RectF()
    private val path = Path()
    private var glyphIds = IntArray(256)
    private var positions = FloatArray(512)

    /** Device pixels the stream's matrices are moved by (a backdrop's node is placed at its bounds). */
    private var shiftX = 0f
    private var shiftY = 0f
    /** The stream's Canvas matrix, including clip and opacity restores. */
    private val current = Matrix()
    private class SavedMatrix {
        val matrix = Matrix()
        var clipAt = -1
        var hasClipBounds = false
        val clipBounds = RectF()
    }
    private val savedMatrices = ArrayList<SavedMatrix>()
    private var matrixDepth = 0
    private fun saveMatrix(clipAt: Int = -1): SavedMatrix {
        if (matrixDepth == savedMatrices.size) savedMatrices.add(SavedMatrix())
        val saved = savedMatrices[matrixDepth++]
        saved.matrix.set(current)
        saved.clipAt = clipAt
        saved.hasClipBounds = false
        return saved
    }
    private fun restoreMatrix() { current.set(savedMatrices[--matrixDepth].matrix) }
    private val backdropBounds = RectF()
    private val backdropInv = Matrix()
    private val sampleValues = FloatArray(9)

    /** [anim] over [bounds]: drawn at the origin, under a translation, with bounds of its size alone. Android 10's
     * `AnimatedImageDrawable` drew a strip of its frames, or nothing, at bounds away from the origin. */
    private fun drawAnimated(c: Canvas, anim: android.graphics.drawable.Drawable) {
        val target = RectF(bounds)
        sampleImage(c, anim.intrinsicWidth, anim.intrinsicHeight, target, live = true) { canvas, placed, paint ->
            canvas.save(); canvas.translate(placed.left, placed.top)
            anim.colorFilter = paint.colorFilter
            anim.setFilterBitmap(paint.isFilterBitmap)
            try {
                anim.setBounds(0, 0, placed.width().toInt(), placed.height().toInt()); anim.draw(canvas)
            } finally { anim.colorFilter = null; canvas.restore() }
        }
    }

    private fun drawSampledBitmap(c: Canvas, bmp: Bitmap, target: RectF) {
        val hardware = bmp.config == Bitmap.Config.HARDWARE
        if (hardware && c.isHardwareAccelerated) {
            sampleImage(c, bmp.width, bmp.height, target, live = true) { canvas, placed, paint -> canvas.drawBitmap(bmp, null, placed, paint) }
            return
        }
        // A software tile cannot draw a hardware bitmap: it draws a copy of its pixels.
        val source = if (imageMode == 2 && hardware) (bmp.copy(Bitmap.Config.ARGB_8888, false) ?: return) else bmp
        try {
            sampleImage(c, source.width, source.height, target) { canvas, placed, paint -> canvas.drawBitmap(source, null, placed, paint) }
        } finally { if (source !== bmp) source.recycle() }
    }

    /** CSS's virtual integer enlargement is tiled so the scale cannot allocate it whole. [live] tiles are recorded
     * into HWUI's display list rather than drawn into software bitmaps: an animated drawable keeps playing, and a
     * hardware bitmap is drawn without a readback. */
    private inline fun sampleImage(c: Canvas, width: Int, height: Int, target: RectF, live: Boolean = false, draw: (Canvas, RectF, Paint) -> Unit) {
        if (imageMode != 2 || width <= 0 || height <= 0) { draw(c, target, imagePaint); return }
        val matrixValues = sampleValues
        current.getValues(matrixValues)
        val nx = kotlin.math.floor(target.width() * layerScale * kotlin.math.hypot(matrixValues[0], matrixValues[3]) / width + 0.5f).coerceAtLeast(1f)
        val ny = kotlin.math.floor(target.height() * layerScale * kotlin.math.hypot(matrixValues[1], matrixValues[4]) / height + 0.5f).coerceAtLeast(1f)
        if (nx == 1f && ny == 1f) { draw(c, target, imagePaint); return }
        val fullWidth = width * nx; val fullHeight = height * ny
        val sx = target.width() / fullWidth; val sy = target.height() / fullHeight
        val clip = RectF(c.clipBounds)
        if (!clip.intersect(target) || sx <= 0 || sy <= 0) return
        val nearest = Paint().apply { isFilterBitmap = false }
        val left = kotlin.math.floor((clip.left - target.left) / sx / 256).toInt() * 256
        val top = kotlin.math.floor((clip.top - target.top) / sy / 256).toInt() * 256
        val right = kotlin.math.ceil((clip.right - target.left) / sx).toInt()
        val bottom = kotlin.math.ceil((clip.bottom - target.top) / sy).toInt()
        for (y in top until bottom step 256) for (x in left until right step 256) {
            val core = RectF(x.toFloat(), y.toFloat(), (x + 256f).coerceAtMost(fullWidth), (y + 256f).coerceAtMost(fullHeight))
            val halo = RectF(core).apply { inset(-1f, -1f); intersect(0f, 0f, fullWidth, fullHeight) }
            if (live && c.isHardwareAccelerated) {
                // Keep the drawable in HWUI's display list: a software tile freezes an animation at its recorded frame.
                val tile = android.graphics.RenderNode("pixelated image").apply {
                    setPosition(0, 0, halo.width().toInt(), halo.height().toInt())
                    setUseCompositingLayer(true, imagePaint)
                }
                val recording = tile.beginRecording()
                draw(recording, RectF(-halo.left, -halo.top, fullWidth - halo.left, fullHeight - halo.top), nearest)
                tile.endRecording()
                c.save()
                c.clipRect(target.left + core.left * sx, target.top + core.top * sy, target.left + core.right * sx, target.top + core.bottom * sy)
                c.translate(target.left + halo.left * sx, target.top + halo.top * sy)
                c.scale(sx, sy)
                c.drawRenderNode(tile)
                c.restore()
                continue
            }
            val pixels = Bitmap.createBitmap(halo.width().toInt(), halo.height().toInt(), Bitmap.Config.ARGB_8888)
            try {
                draw(Canvas(pixels), RectF(-halo.left, -halo.top, fullWidth - halo.left, fullHeight - halo.top), nearest)
                c.save()
                c.clipRect(target.left + core.left * sx, target.top + core.top * sy, target.left + core.right * sx, target.top + core.bottom * sy)
                c.drawBitmap(pixels, null, RectF(target.left + halo.left * sx, target.top + halo.top * sy, target.left + halo.right * sx, target.top + halo.bottom * sy), imagePaint)
                c.restore()
            } finally { pixels.recycle() }
        }
    }

    /**
     * A material's backdrop (op 27 at [at]): what this replay drew from [from] up to it, again, into a node at the
     * blur's device bounds with a blur effect, drawn within the rounded rect. HWUI keeps the blurred layer until the
     * row is recorded again.
     */
    /** Op 27 (one blur) or 42 (ordered functions: kind 0 blur, 1 saturation), over what [b] drew from [from] to [at]. */
    private fun backdrop(c: Canvas, b: IntBuffer, from: Int, at: Int) {
        // No backdrop filter before RenderEffect (Android 12): what is behind shows unfiltered.
        if (android.os.Build.VERSION.SDK_INT < 31) return
        val ordered = b.get(at) == 42
        val count = if (ordered) b.get(at + 1) else 1
        readRRect(b, if (ordered) at + 2 + 2 * count else at + 2)
        current.getValues(values)
        val scale = Math.hypot(values[0].toDouble(), values[3].toDouble()).toFloat()
        var effect: android.graphics.RenderEffect? = null
        var sigmaPx = 0f
        for (k in 0 until count) {
            val kind = if (ordered) b.get(at + 2 + 2 * k) else 0
            val amount = if (ordered) f(b, at + 3 + 2 * k) else f(b, at + 1)
            val next = if (kind == 0) {
                val s = amount * scale
                if (s <= 0f) continue
                sigmaPx = Math.hypot(sigmaPx.toDouble(), s.toDouble()).toFloat()
                // Skia's blur takes a radius: sigma = 0.57735 r + 0.5.
                val radius = ((s - 0.5f) / 0.57735f).coerceAtLeast(0.5f)
                android.graphics.RenderEffect.createBlurEffect(radius, radius, android.graphics.Shader.TileMode.CLAMP)
            } else {
                val m = android.graphics.ColorMatrix(); m.setSaturation(amount)
                android.graphics.RenderEffect.createColorFilterEffect(android.graphics.ColorMatrixColorFilter(m))
            }
            effect = effect?.let { android.graphics.RenderEffect.createChainEffect(next, it) } ?: next
        }
        if (effect == null) return
        val here = Matrix(current)
        here.mapRect(backdropBounds, rect)
        val pad = 3f * sigmaPx
        val l = Math.floor((backdropBounds.left - pad).toDouble()).toFloat(); val t = Math.floor((backdropBounds.top - pad).toDouble()).toFloat()
        val node = android.graphics.RenderNode("exact backdrop")
        node.setPosition(l.toInt(), t.toInt(), Math.ceil((backdropBounds.right + pad).toDouble()).toInt(), Math.ceil((backdropBounds.bottom + pad).toDouble()).toInt())
        node.setClipToBounds(true)
        node.setRenderEffect(effect)
        val savedRadii = radii.copyOf(); val savedRect = RectF(rect)
        val sx = shiftX; val sy = shiftY
        shiftX = sx + l; shiftY = sy + t
        val inner = node.beginRecording()
        replay(inner, b, from, at, reuseGroups = true, into = node)
        node.endRecording()
        shiftX = sx; shiftY = sy
        current.set(here)
        // The replay moved this canvas's matrix on its own canvas only; this one is as the op found it.
        c.save()
        c.setMatrix(here)
        path.rewind(); path.addRoundRect(savedRect, savedRadii, Path.Direction.CW); c.clipPath(path)
        // Back to this canvas's own coordinates, where the node sits at (l, t).
        here.invert(backdropInv)
        c.concat(backdropInv)
        c.drawRenderNode(node)
        c.restore()
    }

    /** A filter open in a replay (op 53): the canvas it draws into, its node (null when it draws unfiltered), and
     * the shift before it. */
    private class Filtered(val outer: Canvas, val node: android.graphics.RenderNode?, val shiftX: Float, val shiftY: Float, val clipBase: Int = 0, val fallback: RectF? = null) {
        var parentPlacements: ArrayList<PaintedOrigins.Placement>? = null
    }
    private val filters = ArrayList<Filtered>()
    private val openGroups = ArrayList<OpenGroup>(4)

    /**
     * A box's CSS `filter` (op 53 at [at], LLP 1172.023.001 D1): what follows up to its op 54 is recorded into a node
     * at the region's device bounds whose RenderEffect is the chain, as Compose's `Modifier.blur` is. HWUI runs it on
     * the GPU and keeps the filtered layer until the node is recorded again. The canvas to draw into next.
     */
    private fun filterOpen(c: Canvas, b: IntBuffer, at: Int): Canvas {
        saveMatrix()
        // Before RenderEffect (Android 12) the box draws unfiltered; exact2 sends no filter there.
        if (android.os.Build.VERSION.SDK_INT < 31) { filters.add(Filtered(c, null, shiftX, shiftY, fallback = layerFallback)); return c }
        val effect = filterEffect(b, at + 6) ?: run { filters.add(Filtered(c, null, shiftX, shiftY, fallback = layerFallback)); return c }
        rect.set(f(b, at + 2), f(b, at + 3), f(b, at + 2) + f(b, at + 4), f(b, at + 3) + f(b, at + 5))
        current.mapRect(backdropBounds, rect)
        val l = Math.floor(backdropBounds.left.toDouble()).toInt(); val t = Math.floor(backdropBounds.top.toDouble()).toInt()
        val node = android.graphics.RenderNode("exact filter")
        node.setPosition(l, t, Math.ceil(backdropBounds.right.toDouble()).toInt(), Math.ceil(backdropBounds.bottom.toDouble()).toInt())
        node.setClipToBounds(true)
        node.setRenderEffect(effect)
        filters.add(Filtered(c, node, shiftX, shiftY, matrixDepth, layerFallback))
        layerFallback = null
        shiftX += l; shiftY += t
        val inner = node.beginRecording()
        current.postTranslate(-l.toFloat(), -t.toFloat())
        inner.setMatrix(current)
        return inner
    }

    /** Op 54: the innermost filter's node drawn where it was opened. The canvas to draw into next. */
    private fun filterClose(c: Canvas): Canvas {
        val open = filters.removeAt(filters.size - 1)
        restoreMatrix()
        layerFallback = open.fallback
        val node = open.node ?: return c.also { it.setMatrix(current) }
        node.endRecording()
        shiftX = open.shiftX; shiftY = open.shiftY
        val outer = open.outer
        // The node sits at its device bounds in the replay's own coordinates.
        outer.save(); matrix.reset(); outer.setMatrix(matrix); outer.drawRenderNode(node); outer.restore()
        outer.setMatrix(current)
        return outer
    }

    /** Op 53's functions from their count at [at], each over the last's result, in this replay's device space. */
    @android.annotation.TargetApi(31)
    private fun filterEffect(b: IntBuffer, at: Int): android.graphics.RenderEffect? {
        current.getValues(values)
        val a = values[0]; val c = values[1]; val bk = values[3]; val d = values[4]
        val sx = Math.hypot(a.toDouble(), bk.toDouble()).toFloat(); val sy = Math.hypot(c.toDouble(), d.toDouble()).toFloat()
        var effect: android.graphics.RenderEffect? = null
        var i = at + 1
        repeat(b.get(at)) {
            when (b.get(i)) {
                0 -> { effect = blurEffect(f(b, i + 1) * sx, f(b, i + 2) * sy, effect); i += 3 }
                1 -> {
                    effect = colorEffect(android.graphics.ColorMatrixColorFilter(FloatArray(20) { k -> f(b, i + 1 + k) }), effect)
                    i += 21
                }
                else -> {
                    // A drop shadow: the alpha in the shadow's colour, blurred and moved, under what it shadows.
                    val s = f(b, i + 1); val dx = f(b, i + 2); val dy = f(b, i + 3)
                    val tint = android.graphics.PorterDuffColorFilter(b.get(i + 4), android.graphics.PorterDuff.Mode.SRC_IN)
                    val shadow = android.graphics.RenderEffect.createOffsetEffect(
                        a * dx + c * dy, bk * dx + d * dy, blurEffect(s * sx, s * sy, colorEffect(tint, effect))!!)
                    val above = effect ?: android.graphics.RenderEffect.createOffsetEffect(0f, 0f)
                    effect = android.graphics.RenderEffect.createBlendModeEffect(shadow, above, android.graphics.BlendMode.SRC_OVER)
                    i += 5
                }
            }
        }
        return effect
    }

    @android.annotation.TargetApi(31)
    private fun colorEffect(f: android.graphics.ColorFilter, input: android.graphics.RenderEffect?) =
        if (input == null) android.graphics.RenderEffect.createColorFilterEffect(f)
        else android.graphics.RenderEffect.createColorFilterEffect(f, input)

    /** A Gaussian blur of these sigmas (device pixels) over [input], transparent past its edge as CSS's is. */
    @android.annotation.TargetApi(31)
    private fun blurEffect(sx: Float, sy: Float, input: android.graphics.RenderEffect?): android.graphics.RenderEffect? {
        // Skia's blur takes a radius: sigma = 0.57735 r + 0.5.
        val rx = ((sx - 0.5f) / 0.57735f).coerceAtLeast(0f); val ry = ((sy - 0.5f) / 0.57735f).coerceAtLeast(0f)
        if (rx == 0f && ry == 0f) return input
        val decal = android.graphics.Shader.TileMode.DECAL
        return if (input == null) android.graphics.RenderEffect.createBlurEffect(rx, ry, decal)
        else android.graphics.RenderEffect.createBlurEffect(rx, ry, input, decal)
    }

    /** A freed picture: nothing of it is kept here. */
    fun forget(bmp: Bitmap) {}

    /**
     * An opacity group (op 7) as cheaply as it draws the same. A layer saved with no bounds is as large as the clip
     * around it, whatever it draws: a full-screen scrim at 40 % (one rect) held two window-sized offscreen surfaces,
     * 18 MB, for as long as it showed. One fill takes the opacity in its colour ([tint]); anything else is saved over
     * the bounds of what it draws when [Bounds] can tell them.
     */
    private var tint = 1f
    private var tintEnd = -1
    private val walker = Structure()
    private val measurer = Bounds().also {
        it.row = { id -> row(id) }
        it.slot = { id -> slot(id) }
    }
    /** Fallback bounds in stream coordinates when [Bounds.measure] cannot bound an op 7 run; null delegates to the canvas clip. */
    private var layerFallback: RectF? = null
    private val layerRect = RectF()
    private val layerMatrix = Matrix()

    /** Whether [from, to) is one rect fill (op 2) and matrices. */
    private fun singleFill(b: IntBuffer, from: Int, to: Int): Boolean {
        var fills = 0
        var i = from
        while (i < to) {
            when (b.get(i)) { 1, 48 -> {}; 2 -> fills++; else -> return false }
            i = walker.end(b, i)
        }
        return fills == 1
    }

    /** Whether [from, to) is one filled shape (a rect, op 2, or a path, op 3), its shader (op 43) and matrices: one
     * draw, which cannot overlap itself. */
    fun singleShape(b: IntBuffer, from: Int, to: Int): Boolean {
        var fills = 0
        var i = from
        while (i < to) {
            when (b.get(i)) { 1, 43, 48 -> {}; 2, 3 -> fills++; else -> return false }
            i = walker.end(b, i)
        }
        return fills == 1
    }

    /** What [from, to) draws, in the canvas's coordinates now (for saveLayer): [layerFallback] when unknown, or null
     * so clipped target nodes (kept rows, filters, backdrops, bounded layers) use their own recording bounds (#2963). */
    private fun layerBounds(b: IntBuffer, from: Int, to: Int): RectF? {
        // The stream's matrices are absolute device pixels, moved by the shift: measured there, mapped back.
        layerMatrix.set(current); layerMatrix.postTranslate(shiftX, shiftY)
        if (to < 0 || !measurer.measure(b, from, to, layerRect, layerMatrix)) {
            val fb = layerFallback ?: return null
            layerRect.set(fb)
        }
        if (layerRect.isEmpty) return null
        layerRect.offset(-shiftX, -shiftY)
        if (!current.invert(layerMatrix)) return null
        layerMatrix.mapRect(layerRect)
        layerRect.inset(-1f, -1f)
        return layerRect
    }

    /** [replay] into a node whose origin is at ([dx], [dy]) in the stream's pixels. */
    fun replayAt(canvas: Canvas, b: IntBuffer, from: Int, n: Int, dx: Float, dy: Float, into: android.graphics.RenderNode? = null, reuseGroups: Boolean = false, fallback: RectF? = null) {
        val sx = shiftX; val sy = shiftY
        shiftX = sx + dx; shiftY = sy + dy
        try { replay(canvas, b, from, n, reuseGroups = reuseGroups, into = into, fallback = fallback) } finally { shiftX = sx; shiftY = sy }
    }

    /** Record one group's body in page coordinates, matching its placement in a full replay. */
    fun recordGroup(b: IntBuffer, range: IntArray, node: android.graphics.RenderNode) {
        replay(node.beginRecording(), b, range[1], range[2], into = node, inGroup = true)
        node.endRecording()
    }

    private fun f(b: IntBuffer, i: Int) = java.lang.Float.intBitsToFloat(b.get(i))

    /** The painter emits the scroller's padding clip before its group. Intersect the rectangular
     * envelopes in the recording's coordinates. RecordingCanvas.clipBounds also includes the recording's
     * nominal size, which an unclipped parent lets its children paint beyond. */
    private fun scrollPort(b: IntBuffer, base: Int): android.graphics.Rect? {
        var port: RectF? = null
        // A clip outside a filter bounds its output. Its input can contribute blur across that edge.
        val first = maxOf(base, filters.lastOrNull { it.node != null }?.clipBase ?: 0)
        for (depth in first until matrixDepth) {
            val saved = savedMatrices[depth]
            if (saved.clipAt >= 0) readRRect(b, saved.clipAt)
            else if (saved.hasClipBounds) rect.set(saved.clipBounds)
            else continue
            if (!saved.matrix.isAffine) {
                // The corners bound the projection only while the entire clip is in front of the eye.
                saved.matrix.getValues(values)
                val x = values[Matrix.MPERSP_0].toDouble()
                val y = values[Matrix.MPERSP_1].toDouble()
                val minW = minOf(x * rect.left, x * rect.right) + minOf(y * rect.top, y * rect.bottom) + values[Matrix.MPERSP_2]
                if (!(minW > 0.0)) continue
            }
            saved.matrix.mapRect(rect)
            if (port == null) port = RectF(rect)
            else if (!port.intersect(rect)) return android.graphics.Rect()
        }
        val bounds = port ?: return null
        // A RenderNode's position and dimensions must fit in signed integers.
        if (!(bounds.left >= Int.MIN_VALUE && bounds.top >= Int.MIN_VALUE && bounds.right < Int.MAX_VALUE && bounds.bottom < Int.MAX_VALUE)) return null
        val box = android.graphics.Rect().also(bounds::roundOut)
        return box.takeIf { it.width() >= 0 && it.height() >= 0 }
    }

    /** HWUI bounds a child's damage at a clipping RenderNode ancestor. Keep the group in page
     * coordinates so offscreen rows can move into view. The canvas still clips its exact shape. */
    private fun drawScrollPort(canvas: Canvas, content: android.graphics.RenderNode, box: android.graphics.Rect?) {
        val save = canvas.save()
        matrix.setTranslate(-shiftX, -shiftY)
        if (box == null) {
            canvas.setMatrix(matrix)
            canvas.drawRenderNode(content)
        } else if (!box.isEmpty) {
            canvas.setMatrix(null)
            val port = android.graphics.RenderNode("exact scrollport")
            port.setPosition(box)
            port.setClipToBounds(true)
            val local = port.beginRecording()
            local.translate(-box.left.toFloat(), -box.top.toFloat())
            if (shiftX == 0f && shiftY == 0f) local.drawRenderNode(content)
            else {
                // Keep the replay origin separate from the port origin. At a large page offset,
                // folding the two translations into a float can move a row by a pixel.
                val shifted = android.graphics.RenderNode("exact shifted group")
                shifted.setPosition(0, 0, width, height)
                shifted.setClipToBounds(false)
                val page = shifted.beginRecording()
                page.setMatrix(matrix)
                page.drawRenderNode(content)
                shifted.endRecording()
                local.drawRenderNode(shifted)
            }
            port.endRecording()
            canvas.drawRenderNode(port)
        }
        canvas.restoreToCount(save)
    }

    /** The last DASH: its intervals (path units) and phase; null when solid. */
    private var dash: FloatArray? = null
    /** The last SHADER, for the next shape op; null when it paints its colour. */
    private var shader: android.graphics.Shader? = null
    /** BLUR (op 44): the sigma the next GLYPHS draws through, and the last mask made for one. */
    private var glyphBlur = 0f
    private var blurMask: Pair<Float, android.graphics.BlurMaskFilter>? = null
    private fun blurFilter(sigma: Float): android.graphics.MaskFilter? {
        if (sigma <= 0f) return null
        blurMask?.let { (s, m) -> if (s == sigma) return m }
        // BlurMaskFilter takes a radius; Skia's sigma is 0.57735 of it, plus half a pixel.
        val m = android.graphics.BlurMaskFilter(Math.max(0.01f, (sigma - 0.5f) / 0.57735f), android.graphics.BlurMaskFilter.Blur.NORMAL)
        blurMask = sigma to m
        return m
    }
    private var dashPeriod = 0f
    private var dashPhase = 0f
    private val measure = android.graphics.PathMeasure()
    private val segment = Path()
    private val spans = FloatArray(8)
    /** What [readPath] last read: its contours and whether one closes. */
    private var pathMoves = 0
    private var pathCloses = false
    /** A layer's path, read once (set by the layer's recording, see [Layers]); null elsewhere. */
    var memo: PathMemo? = null

    /**
     * Op 13 under a DASH: the path's on-spans, drawn as the path's own segments without a path effect (as a View
     * drawing a draw-in with PathMeasure.getSegment does), so RenderThread strokes a plain path and nothing is dashed
     * again every frame; the whole path when one span covers it. A path of several or closed contours, a zero-length
     * dash, or more than four spans keeps the DashPathEffect (Skia's dashing).
     */
    private fun strokeDashed(c: Canvas, b: IntBuffer, pathAt: Int) {
        val d = dash!!
        val single = pathMoves == 1 && !pathCloses
        var length = -1f
        var m = measure
        if (single) {
            val memo = memo
            if (memo != null && memo.length >= 0f) { m = memo.measure; length = memo.length }
            else {
                if (memo != null) m = memo.measure
                m.setPath(path, false)
                length = m.length
                if (memo != null) memo.length = length
            }
        }
        var count = 0
        if (length > 0f && dashPeriod > 0f && d.none { it <= 0f }) {
            var s = -(((dashPhase % dashPeriod) + dashPeriod) % dashPeriod)
            var k = 0
            var steps = 0
            while (s < length && count >= 0) {
                val e = s + d[k]
                if (k % 2 == 0 && e > 0f) {
                    if (count == 4) count = -1 else { spans[2 * count] = Math.max(s, 0f); spans[2 * count + 1] = Math.min(e, length); count++ }
                }
                s = e; k = (k + 1) % d.size
                if (++steps > 64) count = -1
            }
        } else count = -1
        if (count < 0) {
            stroke.pathEffect = android.graphics.DashPathEffect(d, dashPhase)
            c.drawPath(path, stroke)
            stroke.pathEffect = null
        } else if (count == 1 && spans[0] <= length * 0.001f && spans[1] >= length * 0.999f) {
            if (!strokePolyline(c, b, pathAt)) c.drawPath(path, stroke)
        } else if (count > 0 && !strokePolyline(c, b, pathAt, count)) {
            segment.rewind()
            for (k in 0 until count) m.getSegment(spans[2 * k], spans[2 * k + 1], segment, true)
            c.drawPath(segment, stroke)
        }
    }

    /** The last path [readPath] read, when it was one circle (a move, four cubics, maybe a close): its centre and
     * radius, the angle its contour starts at (degrees, as Canvas measures them) and its direction (1: clockwise on
     * the canvas, as Canvas's sweeps are). Drawn as an oval or arcs, Skia's analytic circle and arc ops, where the path
     * would be tessellated (or a dashed stroke rasterized in software) again at every frame HWUI draws. */
    private var circle = false
    private var circleClosed = false
    private var circleX = 0f
    private var circleY = 0f
    private var circleR = 0f
    private var circleStart = 0f
    private var circleDir = 1f
    private val oval = RectF()
    private val circlePx = FloatArray(5)
    private val circlePy = FloatArray(5)
    private val circleMx = FloatArray(4)
    private val circleMy = FloatArray(4)

    private fun findCircle(b: IntBuffer, at: Int) {
        circle = false
        val n = b.get(at)
        if (n != 5 && n != 6) return
        var i = at + 1
        if (b.get(i) != 0) return
        val x0 = f(b, i + 1); val y0 = f(b, i + 2)
        i += 3
        // The on-curve points, then each cubic's midpoint.
        val px = circlePx; val py = circlePy; val mx = circleMx; val my = circleMy
        px[0] = x0; py[0] = y0
        for (k in 0 until 4) {
            if (b.get(i) != 2) return
            val x1 = f(b, i + 1); val y1 = f(b, i + 2); val x2 = f(b, i + 3); val y2 = f(b, i + 4)
            val x3 = f(b, i + 5); val y3 = f(b, i + 6)
            mx[k] = (px[k] + 3 * x1 + 3 * x2 + x3) / 8f; my[k] = (py[k] + 3 * y1 + 3 * y2 + y3) / 8f
            px[k + 1] = x3; py[k + 1] = y3
            i += 7
        }
        val closed = n == 6
        if (closed && b.get(i) != 3) return
        val cx = (px[0] + px[1] + px[2] + px[3]) / 4f; val cy = (py[0] + py[1] + py[2] + py[3]) / 4f
        val r = Math.hypot((px[0] - cx).toDouble(), (py[0] - cy).toDouble()).toFloat()
        if (!(r > 0f)) return
        val tol = r * 0.002f + 0.01f
        fun on(x: Float, y: Float) = Math.abs(Math.hypot((x - cx).toDouble(), (y - cy).toDouble()).toFloat() - r) <= tol
        for (k in 0 until 5) if (!on(px[k], py[k])) return
        for (k in 0 until 4) if (!on(mx[k], my[k])) return
        if (Math.abs(px[4] - px[0]) > tol || Math.abs(py[4] - py[0]) > tol) return
        // A quarter turn each, the same way round.
        var turn = 0f
        for (k in 0 until 4) {
            val cross = (px[k] - cx) * (py[k + 1] - cy) - (py[k] - cy) * (px[k + 1] - cx)
            val dot = (px[k] - cx) * (px[k + 1] - cx) + (py[k] - cy) * (py[k + 1] - cy)
            if (Math.abs(dot) > r * r * 0.01f || Math.abs(Math.abs(cross) - r * r) > r * r * 0.01f) return
            val dir = Math.signum(cross)
            if (turn != 0f && dir != turn) return
            turn = dir
        }
        circle = true
        circleClosed = closed
        circleX = cx; circleY = cy; circleR = r
        circleStart = Math.toDegrees(Math.atan2((py[0] - cy).toDouble(), (px[0] - cx).toDouble())).toFloat()
        circleDir = turn
    }

    /** The last DASH along the circle [findCircle] found, as arcs (Skia's dash restarts at the contour's start and
     * does not wrap; neither do these). Whether it could: false leaves the dashed path to be drawn. */
    private fun dashedCircle(c: Canvas, p: Paint): Boolean {
        val d = dash ?: return false
        if (dashPeriod <= 0f) return false
        val length = (2.0 * Math.PI * circleR).toFloat()
        oval.set(circleX - circleR, circleY - circleR, circleX + circleR, circleY + circleR)
        val effect = p.pathEffect
        p.pathEffect = null
        var drawn = 0
        val first = Math.floor((dashPhase / dashPeriod).toDouble()).toLong()
        val last = Math.floor(((dashPhase + length) / dashPeriod).toDouble()).toLong()
        if (last - first > 64) { p.pathEffect = effect; return false }
        for (m in first..last) {
            var a = m * dashPeriod
            var k = 0
            while (k + 1 < d.size) {
                val s = maxOf(a, dashPhase) - dashPhase
                val e = minOf(a + d[k], dashPhase + length) - dashPhase
                if (e - s > length * 1e-5f) {
                    c.drawArc(oval, circleStart + circleDir * s / length * 360f, circleDir * (e - s) / length * 360f, false, p)
                    drawn++
                }
                a += d[k] + d[k + 1]
                k += 2
            }
        }
        p.pathEffect = effect
        return true
    }

    private var segments = FloatArray(256)
    private var cut = FloatArray(256)
    private val disc = Paint(Paint.ANTI_ALIAS_FLAG)

    /**
     * The path at [at] stroked as what it is when it is one polyline with round joins in an opaque colour (a chart's
     * line): its segments as lines and a disc at each joint (and at each end under round caps), which HWUI draws as
     * rects and circles on the GPU; with [count] > 0, only its [spans] (lengths along it: a draw-in's part). As a
     * path, a GPU without multisampling (PowerVR) gets its coverage from a mask rasterized on the CPU, kept only
     * while more than half of the path is inside the frame's damage and never for a part that changes each frame: a
     * line whose end something animates over (a pulsing dot) was rasterized again at every frame, each time into a
     * new texture (crypto at rest on a Pixel 10 Pro XL: 220 ms/s on HWUI's workers and ~19 MB of GPU memory; after a
     * fling, whose rows each draw in, 250 -> 129 MB and 11% less CPU). Only there ([Polylines]). False when the path
     * is anything else, or is left a path: the caller strokes it.
     */
    private fun strokePolyline(c: Canvas, b: IntBuffer, at: Int, count: Int = 0): Boolean {
        if (!Polylines.on) return false
        val n = b.get(at)
        if (n < 2 || n > 1024 || stroke.strokeJoin != Paint.Join.ROUND || stroke.strokeCap == Paint.Cap.SQUARE) return false
        if (stroke.alpha != 255 || stroke.strokeWidth <= 0f) return false
        if (segments.size < 4 * (n - 1)) { segments = FloatArray(4 * (n - 1)); cut = FloatArray(4 * (n - 1)) }
        val s = segments
        var i = at + 1; var k = 0; var x = 0f; var y = 0f
        for (v in 0 until n) {
            if (b.get(i) != (if (v == 0) 0 else 1)) return false
            val nx = f(b, i + 1); val ny = f(b, i + 2)
            if (v > 0) { s[k] = x; s[k + 1] = y; s[k + 2] = nx; s[k + 3] = ny; k += 4 }
            x = nx; y = ny; i += 3
        }
        if (count == 0) { strokeRun(c, s, k); return true }
        val o = cut
        for (q in 0 until count) {
            val from = spans[2 * q]; val to = spans[2 * q + 1]
            var along = 0f; var m = 0; var j = 0
            while (j < k && along < to) {
                val dx = s[j + 2] - s[j]; val dy = s[j + 3] - s[j + 1]
                val len = Math.hypot(dx.toDouble(), dy.toDouble()).toFloat()
                val a = Math.max(from, along); val e = Math.min(to, along + len)
                if (e > a && len > 0f) {
                    val t0 = (a - along) / len; val t1 = (e - along) / len
                    o[m] = s[j] + dx * t0; o[m + 1] = s[j + 1] + dy * t0; o[m + 2] = s[j] + dx * t1; o[m + 3] = s[j + 1] + dy * t1
                    m += 4
                }
                along += len; j += 4
            }
            if (m > 0) strokeRun(c, o, m)
        }
        return true
    }

    /** [k] floats of [s] (segments end to end) under [stroke]: butt lines, a disc at each joint and round end. */
    private fun strokeRun(c: Canvas, s: FloatArray, k: Int) {
        val cap = stroke.strokeCap
        // The segments as one feathered triangle list on PowerVR's renderer ([meshLines]; mesh=0: Skia's
        // antialiased lines, to compare): 48 of those a sparkline cost 11 mW of GPU on a Pixel 10 Pro XL at every
        // fling speed (crypto, 57 -> 46 mW at 1k dp/s), where the triangles cost what a path's cached mask does.
        if (Polylines.mesh) meshLines(c, s, k)
        else { stroke.strokeCap = Paint.Cap.BUTT; c.drawLines(s, 0, k, stroke); stroke.strokeCap = cap }
        // The joints (and round ends) as round points in one call: each is a disc on the GPU, as a circle is, and a
        // sparkline's 49 were 49 calls a recording, every frame a draw-in plays (dots=0: a circle each, to compare).
        val r = stroke.strokeWidth / 2f
        if (!dotsAtOnce) {
            disc.color = stroke.color
            if (cap == Paint.Cap.ROUND) c.drawCircle(s[0], s[1], r, disc)
            var j = 2
            while (j < k) { if (j + 2 < k || cap == Paint.Cap.ROUND) c.drawCircle(s[j], s[j + 1], r, disc); j += 4 }
            return
        }
        if (dots.size < k / 2 + 2) dots = FloatArray(k / 2 + 2)
        val d = dots
        var m = 0
        if (cap == Paint.Cap.ROUND) { d[0] = s[0]; d[1] = s[1]; m = 2 }
        var j = 2
        while (j < k) { if (j + 2 < k || cap == Paint.Cap.ROUND) { d[m] = s[j]; d[m + 1] = s[j + 1]; m += 2 }; j += 4 }
        if (m == 0) return
        dot.color = stroke.color; dot.strokeWidth = stroke.strokeWidth
        c.drawPoints(d, 0, m, dot)
    }
    private val iconBounds = RectF()
    private val iconValues = FloatArray(9)
    private val iconMatrix = Matrix()

    /** [path] (the stream's words [from, to)) under [paint], as a picture of it made once and kept ([Icons]), where
     * HWUI would rasterize the path on the CPU ([Polylines]): a small path under a plain scale, as a row's symbols
     * are, the same in every row. False when it is not that: the caller draws the path. */
    private fun icon(c: Canvas, b: IntBuffer, from: Int, to: Int, paint: Paint): Boolean {
        if (!Icons.on || memo != null) return false
        current.getValues(iconValues)
        val v = iconValues
        val sx = v[0]; val sy = v[4]
        if (v[1] != 0f || v[3] != 0f || v[6] != 0f || v[7] != 0f || v[8] != 1f || sx <= 0f || sy <= 0f) return false
        path.computeBounds(iconBounds, true)
        val grow = if (paint.style == Paint.Style.STROKE) paint.strokeWidth * (if (paint.strokeJoin == Paint.Join.MITER) maxOf(2f, paint.strokeMiter / 2f) else if (paint.strokeCap == Paint.Cap.SQUARE) 0.71f else 0.5f) else 0f
        val l = Math.floor(((iconBounds.left - grow) * sx + v[2]).toDouble()).toFloat() - 1f
        val t = Math.floor(((iconBounds.top - grow) * sy + v[5]).toDouble()).toFloat() - 1f
        val w = Math.ceil(((iconBounds.right + grow) * sx + v[2]).toDouble()).toInt() + 1 - l.toInt()
        val h = Math.ceil(((iconBounds.bottom + grow) * sy + v[5]).toDouble()).toInt() + 1 - t.toInt()
        if (w <= 0 || h <= 0 || w > Icons.MAX || h > Icons.MAX) return false
        var h1 = 1125899906842597L; var h2 = 0x9E3779B97F4A7C15uL.toLong()
        for (k in from until to) {
            val x = b.get(k); h1 = 31 * h1 + x; h2 = (h2 xor x.toLong()) * 0x100000001b3L
        }
        val c0 = paint.color; h1 = 31 * h1 + c0; h2 = (h2 xor c0.toLong()) * 0x100000001b3L
        val c1 = sx.toRawBits(); h1 = 31 * h1 + c1; h2 = (h2 xor c1.toLong()) * 0x100000001b3L
        val c2 = sy.toRawBits(); h1 = 31 * h1 + c2; h2 = (h2 xor c2.toLong()) * 0x100000001b3L
        val c3 = path.fillType.ordinal; h1 = 31 * h1 + c3; h2 = (h2 xor c3.toLong()) * 0x100000001b3L
        if (paint.style == Paint.Style.STROKE) {
            val s0 = paint.strokeWidth.toRawBits(); h1 = 31 * h1 + s0; h2 = (h2 xor s0.toLong()) * 0x100000001b3L
            val s1 = paint.strokeCap.ordinal; h1 = 31 * h1 + s1; h2 = (h2 xor s1.toLong()) * 0x100000001b3L
            val s2 = paint.strokeJoin.ordinal; h1 = 31 * h1 + s2; h2 = (h2 xor s2.toLong()) * 0x100000001b3L
            val s3 = paint.strokeMiter.toRawBits(); h1 = 31 * h1 + s3; h2 = (h2 xor s3.toLong()) * 0x100000001b3L
            h1 = 31 * h1 + 7; h2 = (h2 xor 7L) * 0x100000001b3L
        }
        // The fraction of a pixel it sits at is part of the picture.
        val fx = ((v[2] - Math.floor(v[2].toDouble()).toFloat()) * 8f).toInt()
        val fy = ((v[5] - Math.floor(v[5].toDouble()).toFloat()) * 8f).toInt()
        h1 = 31 * h1 + fx; h2 = (h2 xor fx.toLong()) * 0x100000001b3L
        h1 = 31 * h1 + fy; h2 = (h2 xor fy.toLong()) * 0x100000001b3L
        val key = Icons.Key(h1, h2, to - from)
        var e = Icons.map[key]
        if (e == null) {
            if (Icons.map.size >= Icons.CAP) return false
            val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).apply { density = Bitmap.DENSITY_NONE }
            val cv = Canvas(bmp)
            cv.translate(-l, -t)
            cv.concat(current)
            cv.drawPath(path, paint)
            e = Icons.Entry(bmp, l - v[2], t - v[5])
            Icons.map[key] = e
        }
        c.save()
        iconMatrix.setTranslate(Math.round(v[2] + e.dx).toFloat(), Math.round(v[5] + e.dy).toFloat())
        c.setMatrix(iconMatrix)
        c.drawBitmap(e.bmp, 0f, 0f, null)
        c.restore()
        return true
    }
    private var mesh = FloatArray(0)
    private var meshColors = IntArray(0)
    private val meshPaint = Paint().apply { color = -1 }
    private val meshValues = FloatArray(9)

    /** [k] floats of [s] (segments end to end) as one triangle list: per segment a solid core and, either side, a
     * pixel-wide strip fading to nothing (the edge's antialiasing, as vertex alpha). */
    private fun meshLines(c: Canvas, s: FloatArray, k: Int) {
        current.getValues(meshValues)
        val scale = Math.max(1e-3f, Math.hypot(meshValues[0].toDouble(), meshValues[3].toDouble()).toFloat())
        val half = 0.5f / scale
        val hw = stroke.strokeWidth / 2f
        val inner = Math.max(0f, hw - half); val outer = hw + half
        val n = k / 4 * 18
        if (mesh.size < n * 2) { mesh = FloatArray(n * 2); meshColors = IntArray(n) }
        val dst = mesh; val dstCol = meshColors
        val solid = stroke.color; val clear = solid and 0x00ffffff
        var q = 0; var m = 0; var v = 0
        while (q < k) {
            val x0 = s[q]; val y0 = s[q + 1]; val x1 = s[q + 2]; val y1 = s[q + 3]
            val dx = x1 - x0; val dy = y1 - y0
            val len = Math.hypot(dx.toDouble(), dy.toDouble()).toFloat()
            if (len > 0f) {
                val ux = -dy / len; val uy = dx / len
                val ix = ux * inner; val iy = uy * inner; val ox = ux * outer; val oy = uy * outer
                val x0p = x0 + ix; val y0p = y0 + iy; val x0m = x0 - ix; val y0m = y0 - iy
                val x1p = x1 + ix; val y1p = y1 + iy; val x1m = x1 - ix; val y1m = y1 - iy
                val x0op = x0 + ox; val y0op = y0 + oy; val x0om = x0 - ox; val y0om = y0 - oy
                val x1op = x1 + ox; val y1op = y1 + oy; val x1om = x1 - ox; val y1om = y1 - oy
                // Core.
                dst[m] = x0p; dst[m + 1] = y0p; dst[m + 2] = x0m; dst[m + 3] = y0m; dst[m + 4] = x1p; dst[m + 5] = y1p
                dst[m + 6] = x0m; dst[m + 7] = y0m; dst[m + 8] = x1m; dst[m + 9] = y1m; dst[m + 10] = x1p; dst[m + 11] = y1p
                dstCol[v] = solid; dstCol[v + 1] = solid; dstCol[v + 2] = solid
                dstCol[v + 3] = solid; dstCol[v + 4] = solid; dstCol[v + 5] = solid
                // The two edges.
                dst[m + 12] = x0op; dst[m + 13] = y0op; dst[m + 14] = x0p; dst[m + 15] = y0p; dst[m + 16] = x1op; dst[m + 17] = y1op
                dst[m + 18] = x0p; dst[m + 19] = y0p; dst[m + 20] = x1p; dst[m + 21] = y1p; dst[m + 22] = x1op; dst[m + 23] = y1op
                dstCol[v + 6] = clear; dstCol[v + 7] = solid; dstCol[v + 8] = clear
                dstCol[v + 9] = solid; dstCol[v + 10] = solid; dstCol[v + 11] = clear
                dst[m + 24] = x0m; dst[m + 25] = y0m; dst[m + 26] = x0om; dst[m + 27] = y0om; dst[m + 28] = x1m; dst[m + 29] = y1m
                dst[m + 30] = x0om; dst[m + 31] = y0om; dst[m + 32] = x1om; dst[m + 33] = y1om; dst[m + 34] = x1m; dst[m + 35] = y1m
                dstCol[v + 12] = solid; dstCol[v + 13] = clear; dstCol[v + 14] = solid
                dstCol[v + 15] = clear; dstCol[v + 16] = clear; dstCol[v + 17] = solid
                m += 36; v += 18
            }
            q += 4
        }
        if (m > 0) c.drawVertices(Canvas.VertexMode.TRIANGLES, m, mesh, 0, null, 0, meshColors, 0, null, 0, 0, meshPaint)
    }
    private var dots = FloatArray(0)
    private val dot = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE; strokeCap = Paint.Cap.ROUND }
    var dotsAtOnce = true

    private fun readPath(b: IntBuffer, at: Int, evenOdd: Boolean): Int {
        val memo = memo
        if (memo != null && memo.at == at) {
            path.set(memo.path)
            pathMoves = memo.moves; pathCloses = memo.closes
            circle = false
            return memo.end
        }
        findCircle(b, at)
        path.rewind()
        path.fillType = if (evenOdd) Path.FillType.EVEN_ODD else Path.FillType.WINDING
        var i = at + 1
        var moves = 0
        var closes = false
        repeat(b.get(at)) {
            when (b.get(i)) {
                0 -> { path.moveTo(f(b, i + 1), f(b, i + 2)); i += 3; moves++ }
                1 -> { path.lineTo(f(b, i + 1), f(b, i + 2)); i += 3 }
                2 -> { path.cubicTo(f(b, i + 1), f(b, i + 2), f(b, i + 3), f(b, i + 4), f(b, i + 5), f(b, i + 6)); i += 7 }
                else -> { path.close(); i += 1; closes = true }
            }
        }
        pathMoves = moves; pathCloses = closes
        if (memo != null) {
            memo.path.set(path); memo.at = at; memo.end = i; memo.moves = moves; memo.closes = closes; memo.length = -1f
        }
        return i
    }

    private val shadowPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val blurs = HashMap<Float, android.graphics.BlurMaskFilter>()

    /** Op 40: an outer box-shadow, the rounded rect blurred by sigma (Skia's analytic blur under the matrix),
     * drawn only outside the border box. */
    private fun shadow(c: Canvas, b: IntBuffer, i: Int) {
        shadowPaint.color = b.get(i + 1)
        val sigma = f(b, i + 2)
        c.save()
        if (readRRect(b, i + 15)) c.clipOutRect(rect) else { path.rewind(); path.addRoundRect(rect, radii, Path.Direction.CW); c.clipOutPath(path) }
        val square = readRRect(b, i + 3)
        // Under a scale and translation: the mask made once on the CPU ([Shadows]), not a GPU blur.
        current.getValues(values)
        if (values[1] == 0f && values[3] == 0f && values[6] == 0f && values[7] == 0f && values[8] == 1f && values[0] > 0f && Math.abs(values[0] - values[4]) < 1e-3f && sigma > 0.5f / values[0]) {
            shadowPaint.maskFilter = null
            if (Shadows.draw(c, shadowPaint, rect, radii, sigma, values[0])) { c.restore(); return }
        }
        // Skia's radius → sigma is 0.57735·r + 0.5.
        shadowPaint.maskFilter = if (sigma > 0.5f) blurs.getOrPut(sigma) {
            android.graphics.BlurMaskFilter((sigma - 0.5f) / 0.57735f, android.graphics.BlurMaskFilter.Blur.NORMAL)
        } else null
        if (square) c.drawRect(rect, shadowPaint)
        else if (uniform()) c.drawRoundRect(rect, radii[0], radii[1], shadowPaint)
        else { path.rewind(); path.addRoundRect(rect, radii, Path.Direction.CW); c.drawPath(path, shadowPaint) }
        c.restore()
    }

    /** Whether the radii just read are one (rx, ry) at every corner. */
    private fun uniform(): Boolean {
        val r = radii
        return r[2] == r[0] && r[3] == r[1] && r[4] == r[0] && r[5] == r[1] && r[6] == r[0] && r[7] == r[1]
    }

    /** x y w h then eight radii at `at`; whether every radius is zero. */
    private fun readRRect(b: IntBuffer, at: Int): Boolean {
        val x = f(b, at); val y = f(b, at + 1)
        rect.set(x, y, x + f(b, at + 2), y + f(b, at + 3))
        var square = true
        for (k in 0 until 8) { val r = f(b, at + 4 + k); radii[k] = r; if (r != 0f) square = false }
        return square
    }

    /** A border ring: square, as up to four rects; rounded, as a double round rect (both analytic in HWUI). */
    private fun ring(canvas: Canvas, b: IntBuffer, i: Int) {
        fill.color = b.get(i + 1)
        val outerSquare = readRRect(b, i + 2)
        var innerSquare = true
        inner.set(f(b, i + 14), f(b, i + 15), f(b, i + 14) + f(b, i + 16), f(b, i + 15) + f(b, i + 17))
        for (k in 0 until 8) { innerRadii[k] = f(b, i + 18 + k); if (innerRadii[k] != 0f) innerSquare = false }
        if (inner.width() <= 0f || inner.height() <= 0f) {
            if (outerSquare) canvas.drawRect(rect, fill) else {
                path.rewind(); path.addRoundRect(rect, radii, Path.Direction.CW); canvas.drawPath(path, fill)
            }
        } else if (outerSquare && innerSquare) {
            strip.set(rect.left, rect.top, rect.right, inner.top); if (strip.height() > 0f) canvas.drawRect(strip, fill)
            strip.set(rect.left, inner.bottom, rect.right, rect.bottom); if (strip.height() > 0f) canvas.drawRect(strip, fill)
            strip.set(rect.left, inner.top, inner.left, inner.bottom); if (strip.width() > 0f) canvas.drawRect(strip, fill)
            strip.set(inner.right, inner.top, rect.right, inner.bottom); if (strip.width() > 0f) canvas.drawRect(strip, fill)
        } else {
            canvas.drawDoubleRoundRect(rect, radii, inner, innerRadii, fill)
        }
    }

    fun replay(canvas: Canvas, b: IntBuffer, from: Int, n: Int, reuseGroups: Boolean = false, into: android.graphics.RenderNode? = null, inGroup: Boolean = false, fallback: RectF? = if (into == null && !inGroup) window else null) {
        val prevFallback = layerFallback
        layerFallback = fallback
        val origins = this.origins
        var placements: ArrayList<PaintedOrigins.Placement>? = null
        var children: ArrayList<PaintedOrigins.Placement>? = null
        var inRootPlacements = true
        tint = 1f; tintEnd = -1
        imageTint = null
        imageRendering = 0
        val base = canvas.save()
        val matrixBase = matrixDepth
        val filterBase = filters.size
        val groupBase = openGroups.size
        // Each recording starts locally; stream matrices supply the device coordinates.
        current.reset(); canvas.setMatrix(current)
        var c: Canvas = canvas
        try {
        // Each edge carries the enclosing canvas clip in its recording's coordinates.
        // Inside a scroll group, derive rectangular clips from the stream stack rather than
        // RecordingCanvas.clipBounds, which clamps to the group's nominal viewport size.
        fun placed(child: android.graphics.RenderNode, x: Float, y: Float, saves: Int = 0, kept: Matrix? = null, port: android.graphics.Rect? = null, hasPort: Boolean = false, matrix: Matrix? = null) {
            if (origins == null) return
            val list = children ?: ArrayList<PaintedOrigins.Placement>().also {
                children = it
                if (inRootPlacements) placements = it
            }
            val clip = if (!origins.frameClips) null
            else if (hasPort) port?.let { android.graphics.Rect(it) }
            else if (openGroups.size > groupBase || inGroup) scrollPort(b, if (openGroups.size > groupBase) openGroups[openGroups.lastIndex].clipBase else matrixBase)
            else if (c.saveCount > (if (c === canvas) base + 1 else 1) + saves) {
                val save = c.save()
                c.setMatrix(null)
                c.clipBounds.also { c.restoreToCount(save) }
            } else null
            list.add(PaintedOrigins.Placement(child, x, y, clip, kept, matrix))
        }
        fun closeFilter() {
            val filter = filters.last()
            if (filter.node != null && origins != null) {
                origins.record(filter.node, children ?: emptyList())
                children = filter.parentPlacements
                var nestedFilter = false
                for (k in filterBase until filters.size - 1) if (filters[k].node != null) { nestedFilter = true; break }
                inRootPlacements = openGroups.size == groupBase && !nestedFilter
                filter.parentPlacements = null
            }
            c = filterClose(c)
        }
        var i = from
        while (i < n) {
            when (b.get(i)) {
                1 -> {
                    values[0] = f(b, i + 1); values[3] = f(b, i + 2); values[1] = f(b, i + 3); values[4] = f(b, i + 4)
                    values[2] = f(b, i + 5); values[5] = f(b, i + 6); values[6] = 0f; values[7] = 0f; values[8] = 1f
                    matrix.setValues(values)
                    if (shiftX != 0f || shiftY != 0f) matrix.postTranslate(-shiftX, -shiftY)
                    current.set(matrix)
                    c.setMatrix(matrix)
                    i += 7
                }
                48 -> {
                    for (k in 0 until 9) values[k] = f(b, i + 1 + k)
                    matrix.setValues(values)
                    if (shiftX != 0f || shiftY != 0f) matrix.postTranslate(-shiftX, -shiftY)
                    current.set(matrix)
                    c.setMatrix(matrix)
                    i += 10
                }
                27 -> { backdrop(c, b, from, i); i += 14 }
                42 -> { backdrop(c, b, from, i); i += 14 + 2 * b.get(i + 1) }
                53 -> {
                    val inner = filterOpen(c, b, i)
                    val filter = filters.last()
                    if (filter.node != null && origins != null) {
                        placed(filter.node, 0f, 0f)
                        filter.parentPlacements = children
                        children = null
                        inRootPlacements = false
                    }
                    c = inner; i += 2 + b.get(i + 1)
                }
                54 -> { closeFilter(); i += 1 }
                40 -> { shadow(c, b, i); i += 27 }
                28 -> {
                    native(b.get(i + 1))?.let { node ->
                        val square = readRRect(b, i + 3)
                        c.save()
                        if (square) c.clipRect(rect) else { path.rewind(); path.addRoundRect(rect, radii, Path.Direction.CW); c.clipPath(path) }
                        // A hosted view is laid out in device pixels and the stream's matrices include the device
                        // scale. Under that scale and a translation it is put on whole pixels; under a CSS transform it
                        // is drawn with the device scale taken back out. Either way it keeps its own size, clipped.
                        current.getValues(values)
                        val d = density()
                        val plain = values[1] == 0f && values[3] == 0f && values[6] == 0f && values[7] == 0f && values[8] == 1f &&
                            Math.abs(values[0] - d) < 1e-4f && Math.abs(values[4] - d) < 1e-4f
                        if (plain) {
                            current.mapRect(backdropBounds, rect)
                            val x = Math.round(backdropBounds.left).toFloat()
                            val y = Math.round(backdropBounds.top).toFloat()
                            matrix.setTranslate(x, y)
                            placed(node, x, y)
                            c.setMatrix(matrix)
                        } else {
                            val m = if (origins != null) Matrix(current) else matrix.apply { set(current) }
                            m.preTranslate(rect.left, rect.top); m.preScale(1f / d, 1f / d)
                            if (origins != null) placed(node, 0f, 0f, matrix = m)
                            c.setMatrix(m)
                        }
                        c.drawRenderNode(node)
                        c.restore()
                    }
                    i += 16 + (b.get(i + 15) + 3) / 4
                }
                2 -> {
                    fill.color = b.get(i + 1)
                    if (tint < 1f) fill.alpha = Math.round(fill.alpha * tint)
                    fill.shader = shader
                    if (readRRect(b, i + 2)) c.drawRect(rect, fill)
                    else if (uniform()) c.drawRoundRect(rect, radii[0], radii[1], fill)
                    else { path.rewind(); path.addRoundRect(rect, radii, Path.Direction.CW); c.drawPath(path, fill) }
                    fill.shader = null; shader = null
                    i += 14
                }
                3 -> {
                    fill.color = b.get(i + 1)
                    fill.shader = shader
                    val pathAt3 = i + 2
                    i = readPath(b, i + 3, b.get(i + 2) == 1)
                    if (circle) {
                        oval.set(circleX - circleR, circleY - circleR, circleX + circleR, circleY + circleR)
                        c.drawOval(oval, fill)
                    } else if (shader != null || !icon(c, b, pathAt3, i, fill)) c.drawPath(path, fill)
                    fill.shader = null; shader = null
                }
                4 -> {
                    saveMatrix(clipAt = i + 1)
                    c.save()
                    if (readRRect(b, i + 1)) c.clipRect(rect) else {
                        path.rewind(); path.addRoundRect(rect, radii, Path.Direction.CW); c.clipPath(path)
                    }
                    i += 13
                }
                5 -> {
                    val saved = saveMatrix()
                    c.save()
                    i = readPath(b, i + 2, b.get(i + 1) == 1)
                    path.computeBounds(saved.clipBounds, true)
                    saved.hasClipBounds = true
                    c.clipPath(path)
                }
                45 -> {
                    val saved = saveMatrix()
                    c.save()
                    val end = i + 2 + b.get(i + 1)
                    val count = b.get(i + 2)
                    var at = i + 3
                    clipUnion.rewind()
                    repeat(count) { child ->
                        at = readPath(b, at + 1, b.get(at) == 1)
                        if (child == 0) clipUnion.set(path)
                        else check(clipUnion.op(path, Path.Op.UNION)) { "invalid clip union" }
                    }
                    clipUnion.computeBounds(saved.clipBounds, true)
                    saved.hasClipBounds = true
                    c.clipPath(clipUnion)
                    i = end
                }
                46 -> {
                    saveMatrix()
                    // The transparent area outside the mask must erase the isolated content too.
                    c.saveLayer(null, maskPaint)
                    i += 1
                }
                47 -> { imageTint = b.get(i + 1); i += 2 }
                49 -> { imageRendering = b.get(i + 1); i += 2 }
                6 -> {
                    if (i == tintEnd) { tint = 1f; tintEnd = -1 }
                    c.restore(); restoreMatrix(); i += 1
                }
                7 -> {
                    // saveLayer bounds use the current Canvas space, including earlier restores.
                    saveMatrix()
                    val alpha = f(b, i + 1)
                    val end = walker.layerEnd(b, i + 2, n)
                    if (end > 0 && singleFill(b, i + 2, end)) {
                        // One fill cannot overlap itself: its colour carries the opacity, with no offscreen surface.
                        c.save(); tint = alpha; tintEnd = end
                    } else {
                        c.saveLayerAlpha(layerBounds(b, i + 2, end), (alpha * 255).toInt())
                    }
                    i += 2
                }
                8 -> {
                    tintImage()
                    rect.set(f(b, i + 2), f(b, i + 3), f(b, i + 2) + f(b, i + 4), f(b, i + 3) + f(b, i + 5))
                    val anim = animated(b.get(i + 1))
                    if (anim != null) {
                        rect.round(bounds); drawAnimated(c, anim)
                    } else image(b.get(i + 1))?.let { bmp -> drawSampledBitmap(c, bmp, rect) }
                    i += 6
                }
                26 -> i += 3 + (b.get(i + 2) + 3) / 4
                9 -> {
                    val font = fonts[b.get(i + 1)]
                    // The runs that follow in the same font, size, colour and slant (a paragraph's lines) are drawn
                    // with this one: HWUI makes a text blob of each call, and the RenderThread looks each one up
                    // again every frame. A blurred run is drawn alone. Legacy draws each run as a filled path.
                    val drawGlyphs = android.os.Build.VERSION.SDK_INT >= 31
                    var count = 0
                    var j = i
                    while (j < n && b.get(j) == 9 && (j == i || drawGlyphs && glyphBlur == 0f && b.get(j + 1) == b.get(i + 1) &&
                            b.get(j + 2) == b.get(i + 2) && b.get(j + 3) == b.get(i + 3) && b.get(j + 4) == b.get(i + 4))) {
                        val k = b.get(j + 5)
                        if (glyphIds.size < count + k) { glyphIds = glyphIds.copyOf((count + k) * 2); positions = positions.copyOf((count + k) * 4) }
                        var at = j + 6
                        for (g in count until count + k) {
                            glyphIds[g] = b.get(at); positions[2 * g] = f(b, at + 1); positions[2 * g + 1] = f(b, at + 2); at += 3
                        }
                        count += k
                        j = at
                    }
                    if (font != null && count > 0) {
                        glyphPaint.textSize = f(b, i + 2)
                        glyphPaint.color = b.get(i + 3)
                        glyphPaint.textSkewX = f(b, i + 4)
                        glyphPaint.maskFilter = blurFilter(glyphBlur); glyphBlur = 0f
                        if (drawGlyphs) c.drawGlyphs(glyphIds, 0, positions, 0, count, font, glyphPaint)
                        else LegacyGlyphs.draw(c, glyphIds, positions, count, font, glyphPaint, current)
                    }
                    i = j
                }
                10 -> i += 5 + (b.get(i + 4) + 3) / 4
                41 -> i = fontAxesEnd(b, i)
                11 -> i += 4
                12 -> i += 2
                14 -> {
                    tintImage()
                    // A picture drawn within a (rounded) rect.
                    val anim = animated(b.get(i + 1))
                    if (anim != null) {
                        rect.set(f(b, i + 6), f(b, i + 7), f(b, i + 6) + f(b, i + 8), f(b, i + 7) + f(b, i + 9))
                        for (k in 0 until 8) radii[k] = f(b, i + 10 + k)
                        c.save()
                        path.rewind(); path.addRoundRect(rect, radii, Path.Direction.CW); c.clipPath(path)
                        dstRect.set(f(b, i + 2), f(b, i + 3), f(b, i + 2) + f(b, i + 4), f(b, i + 3) + f(b, i + 5))
                        dstRect.round(bounds); drawAnimated(c, anim)
                        c.restore()
                    } else image(b.get(i + 1))?.let { bmp ->
                        // Drawn under a clip, not as a BitmapShader's fill: a shader keeps its bitmap's pixels (for a
                        // hardware bitmap, the GPU buffer) until the garbage collector frees the Java Shader, long
                        // after the picture is recycled (a photo fling held twice its live pictures).
                        dstRect.set(f(b, i + 2), f(b, i + 3), f(b, i + 2) + f(b, i + 4), f(b, i + 3) + f(b, i + 5))
                        rect.set(f(b, i + 6), f(b, i + 7), f(b, i + 6) + f(b, i + 8), f(b, i + 7) + f(b, i + 9))
                        var square = true
                        for (k in 0 until 8) { radii[k] = f(b, i + 10 + k); if (radii[k] != 0f) square = false }
                        c.save()
                        when {
                            square -> c.clipRect(rect)
                            else -> { path.rewind(); path.addRoundRect(rect, radii, Path.Direction.CW); c.clipPath(path) }
                        }
                        drawSampledBitmap(c, bmp, dstRect)
                        c.restore()
                    }
                    i += 18
                }
                13 -> {
                    stroke.color = b.get(i + 1)
                    stroke.shader = shader
                    stroke.strokeWidth = f(b, i + 2)
                    stroke.strokeCap = when (b.get(i + 3)) { 1 -> Paint.Cap.ROUND; 2 -> Paint.Cap.SQUARE; else -> Paint.Cap.BUTT }
                    stroke.strokeJoin = when (b.get(i + 4)) { 1 -> Paint.Join.ROUND; 2 -> Paint.Join.BEVEL; else -> Paint.Join.MITER }
                    stroke.strokeMiter = f(b, i + 5)
                    val pathAt = i + 6
                    i = readPath(b, pathAt, false)
                    // A circle as an oval or (dashed) arcs, Skia's analytic ops; another dashed stroke as its
                    // path's on-segments ([strokeDashed]); neither is rasterized again at every frame HWUI draws.
                    if (dash != null && circle && dashedCircle(c, stroke)) {
                    } else if (dash != null) strokeDashed(c, b, pathAt)
                    else if (circle && (circleClosed || stroke.strokeCap != Paint.Cap.SQUARE)) {
                        oval.set(circleX - circleR, circleY - circleR, circleX + circleR, circleY + circleR)
                        c.drawOval(oval, stroke)
                    } else if (!strokePolyline(c, b, pathAt) && (shader != null || !icon(c, b, pathAt, i, stroke))) c.drawPath(path, stroke)
                    dash = null; stroke.shader = null; shader = null
                }
                43 -> { shader = Shaders.read(b, i, shaderMatrix, shaderValues); i += 2 + b.get(i + 1) }
                44 -> { glyphBlur = f(b, i + 1); i += 2 }
                25 -> {
                    val n = b.get(i + 2)
                    val d = FloatArray(n) { f(b, i + 3 + it) }
                    dash = if (n >= 2 && n % 2 == 0 && d.sum() > 0f) d else null
                    dashPeriod = d.sum(); dashPhase = f(b, i + 1)
                    i += 3 + n
                }
                15 -> i += 6 + b.get(i + 5)
                16 -> i += 1
                17 -> {
                    row(b.get(i + 1))?.let { r ->
                        c.save()
                        matrix.setTranslate(f(b, i + 2) - shiftX, f(b, i + 3) - shiftY)
                        c.setMatrix(matrix)
                        placed(r, f(b, i + 2) - shiftX, f(b, i + 3) - shiftY, saves = 1)
                        c.drawRenderNode(r)
                        c.restore()
                    }
                    i += 4
                }
                55 -> {
                    // A kept row drawn through a matrix: a kept drawing scaled or turned. It takes no touch.
                    row(b.get(i + 1))?.let { r ->
                        val t = throughValues
                        t[0] = f(b, i + 2); t[3] = f(b, i + 3); t[1] = f(b, i + 4); t[4] = f(b, i + 5)
                        t[2] = f(b, i + 6); t[5] = f(b, i + 7); t[6] = 0f; t[7] = 0f; t[8] = 1f
                        c.save()
                        matrix.setValues(t)
                        if (shiftX != 0f || shiftY != 0f) matrix.postTranslate(-shiftX, -shiftY)
                        c.setMatrix(matrix)
                        if (origins != null) placed(r, 0f, 0f, saves = 1, kept = Matrix(matrix))
                        c.drawRenderNode(r)
                        c.restore()
                    }
                    i += 8
                }
                18 -> i += 2
                19 -> { ring(c, b, i); i += 26 }
                23 -> {
                    // A picture's slot: its own node, so a picture arriving re-records only that.
                    slot(b.get(i + 1))?.let { s -> c.save(); matrix.setTranslate(-shiftX, -shiftY); c.setMatrix(matrix); c.drawRenderNode(s); c.restore() }
                    i += 2
                }
                24 -> i += 3 + b.get(i + 2)
                29 -> {
                    // A layer the reader moves and fades: drawn in the stream's coordinates, as a slot is.
                    layer(b.get(i + 1))?.let { s ->
                        placed(s, -shiftX, -shiftY)
                        c.save(); matrix.setTranslate(-shiftX, -shiftY); c.setMatrix(matrix); c.drawRenderNode(s); c.restore()
                    }
                    i += 2
                }
                30, 31 -> i += 3 + b.get(i + 2)
                32 -> i += 2
                33 -> i += 3
                34 -> i += 10
                50, 51 -> i += 2 + b.get(i + 1)
                52 -> {
                    shared(SharedElements.key(b, i + 1))?.let { s -> c.save(); matrix.setTranslate(-shiftX, -shiftY); c.setMatrix(matrix); c.drawRenderNode(s); c.restore() }
                    i += 3
                }
                20 -> {
                    // A scroller's rows: their own node, recorded in page coordinates so a move only translates it.
                    val id = b.get(i + 1)
                    val g = group!!(id)
                    i += 2
                    if (reuseGroups) {
                        // A backdrop references the page's group; recording it again would move the page's rows.
                        var depth = 1
                        while (i < n && depth > 0) {
                            val op = b.get(i)
                            if (op == 20) depth++
                            else if (op == 21) { depth--; if (depth == 0) break }
                            i = walker.end(b, i)
                        }
                        if (i < n && b.get(i) == 21) {
                            openGroups.add(OpenGroup(id, g, c, children, matrixDepth, true, shiftX, shiftY, layerFallback))
                        }
                    } else {
                        onGroupRecorded?.invoke(id)
                        g.setPosition(0, 0, width, height)
                        val outerCanvas = c
                        val outerShiftX = shiftX; val outerShiftY = shiftY
                        val outerFallback = layerFallback
                        shiftX = 0f; shiftY = 0f
                        layerFallback = null
                        saveMatrix()
                        val clipBase = matrixDepth
                        c = g.beginRecording()
                        val parentChildren = children
                        children = null
                        inRootPlacements = false
                        current.reset(); c.setMatrix(current)
                        openGroups.add(OpenGroup(id, g, outerCanvas, parentChildren, clipBase, false, outerShiftX, outerShiftY, outerFallback))
                    }
                }
                21 -> {
                    if (openGroups.size > groupBase) {
                        val og = openGroups.removeAt(openGroups.lastIndex)
                        if (!og.reused) {
                            og.node.endRecording()
                            origins?.record(og.node, children ?: emptyList())
                            children = og.parentChildren
                            var nestedFilter = false
                            for (k in filterBase until filters.size) if (filters[k].node != null) { nestedFilter = true; break }
                            inRootPlacements = openGroups.size == groupBase && !nestedFilter
                            c = og.outer
                            restoreMatrix()
                            shiftX = og.shiftX; shiftY = og.shiftY
                            layerFallback = og.fallback
                        }
                        val portBase = if (openGroups.size > groupBase) openGroups[openGroups.lastIndex].clipBase else matrixBase
                        val box = scrollPort(b, portBase)
                        placed(og.node, -shiftX, -shiftY, port = box, hasPort = true)
                        drawScrollPort(c, holder?.invoke(og.id) ?: og.node, box)
                    }
                    i += 1
                }
                else -> {
                    // The library and these classes were built from different sources (LLP 1159.002 D3).
                    if (!saidUnknownOp) {
                        saidUnknownOp = true
                        android.util.Log.e("exact", "exact canvas: unknown op ${b.get(i)} at $i of $n; the frame stops here")
                    }
                    break
                }
            }
        }
        // A backdrop's replay of what is under it can stop inside a filter.
        while (filters.size > filterBase) closeFilter()
        while (openGroups.size > groupBase) {
            val og = openGroups.removeAt(openGroups.lastIndex)
            if (!og.reused) {
                og.node.endRecording()
                children = og.parentChildren
                c = og.outer
                restoreMatrix()
                shiftX = og.shiftX; shiftY = og.shiftY
                layerFallback = og.fallback
            }
        }
        origins?.record(into, placements ?: emptyList())
        } finally {
            while (filters.size > filterBase) {
                filters.last().parentPlacements = null
                c = filterClose(c)
            }
            while (openGroups.size > groupBase) {
                val og = openGroups.removeAt(openGroups.lastIndex)
                if (!og.reused) {
                    og.node.endRecording()
                    c = og.outer
                    restoreMatrix()
                    shiftX = og.shiftX; shiftY = og.shiftY
                }
            }
            canvas.restoreToCount(base)
            matrixDepth = matrixBase
            layerFallback = prevFallback
        }
    }

    private companion object {
        /** Whether an unknown op was logged: once a process. */
        var saidUnknownOp = false
    }
}

/** A layer's one path as [Player] read it (at word [at] of the layer's ops), so a dash phase recorded again each frame
 * neither reads nor measures it again. */
internal class PathMemo {
    val path = Path()
    val measure = android.graphics.PathMeasure()
    var at = -1
    var end = 0
    var moves = 0
    var closes = false
    var length = -1f
}
