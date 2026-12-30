package exact.android

import android.graphics.Bitmap
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.ColorSpace
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.fonts.Font
import android.hardware.HardwareBuffer
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Surface
import android.view.SurfaceHolder
import android.view.View
import android.view.ViewGroup
import exact.android.images.ImageStore
import java.io.File
import java.nio.ByteBuffer
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.math.roundToInt

internal const val UNIFORM = true
private const val REST_MS = 1000L

/** How often the pixels of pictures are let go while pages are drawn. A scroll brings many, and each is a megabyte. */
private const val PIXELS_MS = 250L

internal object UniformNative {
    init {
        System.loadLibrary("exact_uniform")
    }

    @JvmStatic external fun apply(): Long
    @JvmStatic external fun prepare(cache: String)
    @JvmStatic external fun open(cache: String): Long
    @JvmStatic external fun close(view: Long)
    @JvmStatic external fun end(view: Long, top: Int)
    @JvmStatic external fun drawings(view: Long, catalogue: ByteArray)
    @JvmStatic external fun picture(view: Long, source: String, bitmap: Bitmap)
    @JvmStatic external fun forget(view: Long, source: String)
    @JvmStatic external fun fields(view: Long, nodes: IntArray)
    @JvmStatic external fun lacks(view: Long, node: Int): Boolean
    @JvmStatic external fun field(view: Long, node: Int, bitmap: Bitmap)
    @JvmStatic external fun face(view: Long): String?
    @JvmStatic external fun font(view: Long, face: String, file: ByteBuffer?, index: Int, axes: String)
    /** Drops the pixels of a picture, and says if no thread reads them. [missing] names it when they are wanted again. */
    @JvmStatic external fun drop(view: Long, source: String): Boolean
    @JvmStatic external fun wanted(view: Long): String?
    @JvmStatic external fun letter(view: Long, bitmap: Bitmap, edges: FloatArray)
    @JvmStatic external fun scroll(view: Long, node: Int, x: Float, y: Float)
    @JvmStatic external fun place(view: Long, revision: Long, boxes: IntArray)
    @JvmStatic external fun refresh(
        view: Long, top: Int, revision: Long, width: Int, height: Int, scale: Float, dark: Boolean, ground: Int,
        moves: IntArray,
    ): Int
    @JvmStatic external fun window(view: Long, surface: Surface?)
    @JvmStatic external fun whole(
        view: Long, revision: Long, width: Int, height: Int, scale: Float, dark: Boolean, ground: Int, moves: IntArray,
        pulled: Int, x: Float, y: Float, due: Long, by: Long, refresh: Long,
    ): Int
    @JvmStatic external fun rest(view: Long): Boolean
    @JvmStatic external fun letGo(view: Long): String?
    @JvmStatic external fun missing(view: Long): String?
    @JvmStatic external fun still(view: Long, node: Int, width: Int, height: Int)
    @JvmStatic external fun shown(view: Long, node: Int, into: IntArray): Int
    @JvmStatic external fun gone(view: Long): IntArray
    @JvmStatic external fun tile(view: Long, texture: Int): HardwareBuffer?
}

internal object UniformScenes {
    @JvmStatic external fun join(session: Long, view: Long, apply: Long)
    @JvmStatic external fun file(face: Int): ByteBuffer
}

/** The bundled font that layout measured with, for what Android draws itself. */
internal fun bundledFont(face: Int, size: Float): Font = Font.Builder(UniformScenes.file(face))
    .setFontVariationSettings("'wght' ${face and 0xffff}, 'opsz' $size").build()

internal fun uniformPage() = UniformPage()

/** A layer of tiles that the scroller [node] moves, or that none does, for 0. Or a box that moves, which is [node]. */
private class Item(val at: Int, val node: Int, val moves: Boolean)

/** A scroller. The layers that show it move with [mover]. [left] and [top] are its own, and [cut] says what shows. */
private class Port(val node: Int, val mover: Int, val left: Float, val top: Float, val cut: Int)

/** What the library says that a surface shows: whole numbers, and floats by their bits. A scroll reads it each frame. */
private class Shown {
    private var from = IntArray(128)
    var at = 0
    var left = 0f
    var top = 0f
    val ports = ArrayList<Port>()
    /** The lowest first. */
    val items = ArrayList<Item>()
    private val moving = ArrayList<Item>()
    /** The number of the frame that this was read for last. */
    var frame = 0L

    fun read(view: Long, node: Int) {
        var size = UniformNative.shown(view, node, from)
        if (size > from.size) {
            from = IntArray(size * 2)
            size = UniformNative.shown(view, node, from)
        }
        at = 0
        left = float()
        top = float()
        ports.clear()
        repeat(int()) {
            ports.add(Port(int(), int(), float(), float(), at))
            skipCut()
        }
        items.clear()
        moving.clear()
        repeat(int()) {
            moving.add(Item(at, int(), true))
            at += 2
            skipCut()
        }
        var under = 0
        while (at < size) {
            val start = at
            val over = int()
            while (under < over) items.add(moving[under++])
            val mover = int()
            at += 2
            skipCut()
            val count = int()
            at += count * 6
            items.add(Item(start, mover, false))
        }
        while (under < moving.size) items.add(moving[under++])
    }

    fun int() = from[at++]
    fun float() = Float.fromBits(int())

    /** Cuts what is drawn next. */
    fun cut(canvas: Canvas, path: Path) {
        canvas.clipRect(int(), int(), int(), int())
        if (round(path)) canvas.clipPath(path)
    }

    /** Keeps what is drawn next out of what the cut leaves. */
    fun cutOut(canvas: Canvas, path: Path) {
        val whole = Rect(int(), int(), int(), int())
        if (round(path)) {
            path.op(Path().apply { addRect(RectF(whole), Path.Direction.CW) }, Path.Op.INTERSECT)
            canvas.clipOutPath(path)
        } else {
            canvas.clipOutRect(whole)
        }
    }

    private fun round(path: Path): Boolean {
        if (int() == 0) return false
        val (left, top, right) = Triple(float(), float(), float())
        val bottom = float()
        path.rewind()
        path.addRoundRect(left, top, right, bottom, FloatArray(8) { float() }, Path.Direction.CW)
        return true
    }

    fun skipCut() {
        at += 4
        if (int() == 1) at += 12
    }
}

/** A session's page, dialogs and sheets as the uniform renderer draws them (LLP 1172.023.007). */
internal class UniformPage {
    @Volatile private var view = 0L
    private var opened = false
    /** The tiles that are shown or can be shown again, by their textures. */
    private val tiles = HashMap<Int, Bitmap>()
    /** What the last refresh shows of the page for 0 and of each dialog or sheet, and of the boxes that move in it. */
    private val shows = HashMap<Int, HashMap<Int, Shown>>()
    private var page: ExactCanvasView? = null
    /** What shows whole frames of the page, its surface, and whether the renderer has that. */
    private var screen: UniformScreen? = null
    private var window: SurfaceHolder? = null
    private var windowed = false
    /** The width of each picture that the renderer has, by its source. */
    private val given = HashMap<String, Int>()
    /** The revision of the scene whose pictures were given, unless one has arrived since. */
    private var looked = -1L
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val whole = Rect()
    private val round = Path()
    private val matrix = Matrix()
    private val numbers = FloatArray(9)
    /** The boxes that [moves] gives. */
    private val ids = LinkedHashSet<Int>()
    /** Those of them that are where the scene has them, so that the host does nothing to them. */
    private val still = HashSet<Int>()
    /** The boxes that the renderer has between two layouts. */
    private var placed = emptySet<Int>()
    /** Whether the canvas has the pixels of the screen, for what is painted now. */
    private var onPixels = false
    /** The canvas of the page or dialog that is drawn now. Any other is recorded, and shown elsewhere. */
    private var direct: Canvas? = null
    private val main = Handler(Looper.getMainLooper())
    private var images: ImageStore? = null
    /** When a page or dialog was drawn last. */
    private var drawn = 0L
    /** When [givePixels] ran last. */
    private var gave = 0L
    /** Whether [rest] is to run. */
    private var rests = false
    /** The number of the last frame that was drawn. */
    private var frame = 0L
    /**
     * Lets go of what is only for the next frames, once nothing is drawn for a while. So do the pictures that all is
     * made of, as one that moves takes many sizes.
     */
    private val rest = object : Runnable {
        override fun run() {
            val wait = drawn + REST_MS - SystemClock.uptimeMillis()
            rests = wait > 0 && view != 0L && main.postDelayed(this, wait)
            if (rests || view == 0L) return
            val covered = UniformNative.rest(view)
            letGo()
            givePixels(drawn)
            screen?.fields?.rest()
            page?.fieldHost?.settle()
            if (covered) screen?.freeWindow()
        }
    }

    private var early: Thread? = null

    /** Whether the renderer draws the page. The host does where it cannot. */
    val draws: Boolean get() = view != 0L

    /** Loads the library and opens the GPU while the session starts. The compiled shaders are kept in `cache`. */
    fun prepare(cache: File) {
        early = thread(name = "uniform start") { UniformNative.prepare(shaders(cache)) }
    }

    private fun shaders(cache: File) = File(cache, "uniform.pipelines").path

    /** Takes the scenes of a session, before it gives the first. */
    fun join(session: Long, cache: File) {
        early?.join()
        val opened = UniformNative.open(shaders(cache))
        if (opened != 0L) UniformScenes.join(session, opened, UniformNative.apply())
        view = opened
    }

    /** The host has a picture that it did not have before. */
    fun pictureArrived() {
        looked = -1
    }

    /** Ends all of it, once the session is gone. */
    fun close() {
        main.post {
            val open = view
            view = 0
            if (open != 0L) UniformNative.close(open)
        }
    }

    /** Draws what the host shows over `ground`, or says that it cannot. */
    fun draw(host: ExactCanvasView, canvas: Canvas, ground: Int): Boolean {
        val screen = screen?.takeIf { host === page }
        if (screen?.covers(canvas) == true) return true
        if (view == 0L) {
            screen?.fill(canvas)
            return false
        }
        val scene = host.scene
        for (id in scene.scrollableIds) {
            val node = scene.nodeById(id) ?: continue
            UniformNative.scroll(view, id, scene.shownScrollX(node), scene.shownScrollY(node))
        }
        if (!opened) {
            opened = true
            // An app without vector drawings has no such file.
            val drawings = runCatching { host.context.assets.open("vectors.bin").use { it.readBytes() } }
            drawings.getOrNull()?.let { UniformNative.drawings(view, it) }
        }
        val fonts = scene.tier2.renderer
        giveFonts(fonts)
        // A picture of what is zoomed is asked for as it is drawn.
        if (looked != scene.revision || SCROLL_ZOOM) givePictures(host)
        looked = scene.revision
        val density = host.resources.displayMetrics.density
        giveLetters(fonts, density)
        val top = host.renderRootOverride
        if (top !in shows) begin(host, top)
        if (KEYBOARD_MOTION) place(scene)
        val moves = moves(host)
        if (whole(host, canvas, ground, density, moves)) return true
        val news = UniformNative.refresh(
            view, top, scene.revision, host.width, host.height, density, host.isDarkMode, ground, moves,
        )
        after(host, news)
        val shown = shows.getOrPut(top) { HashMap() }
        frame++
        if (collect(top, shown) < shown.size) shown.values.removeAll { it.frame != frame }
        if (ground != 0) canvas.drawColor(ground) else screen?.fill(canvas)
        direct = canvas
        paint(host, canvas, shown.getValue(top))
        if (EXIT_MOTION) scene.exits.drawOver(host, canvas)
        direct = null
        return true
    }

    /** Takes the canvas of the page, and puts the view that shows whole frames beneath it. */
    fun beneath(host: ExactCanvasView, parent: ViewGroup) {
        val made = UniformScreen(host)
        made.take = { surface ->
            window = surface
            windowed = false
            if (view != 0L && surface == null) UniformNative.window(view, null)
        }
        made.open(parent)
        screen = made
        page = host
    }

    /** Whether whole frames show the page, with the text fields in its scrollers. */
    fun shows(host: ExactCanvasView?) = host != null && host === page && screen?.shows == true

    /** Asks for a frame of the page, if whole frames show it. */
    fun redraws(host: ExactCanvasView): Boolean {
        val screen = screen?.takeIf { it.shows && host === page } ?: return false
        screen.request()
        return true
    }

    /** Shows the page as a whole frame, or says that only the host can. */
    private fun whole(host: ExactCanvasView, canvas: Canvas, ground: Int, density: Float, moves: IntArray): Boolean {
        val screen = screen?.takeIf { host === page && it.takes(canvas) } ?: return false
        // While the splash screen goes, the window has a background of its own, which this is beneath.
        val behind = host.passThroughUnclaimedTouches
        val colour = if (ground == 0 && !behind) host.themeState.surfaceArgb(host.isDarkMode) else ground
        if (!windowed) UniformNative.window(view, window?.surface)
        windowed = true
        screen.fields.give(view)
        val pulled = if (host.edges.active) host.activeScrollId else 0
        if (pulled != 0) screen.pull(pulled)
        val news = if (ids.size > still.size) -1 else UniformNative.whole(
            view, host.scene.revision, host.width, host.height, density, host.isDarkMode, colour, moves,
            pulled, screen.pulledX, screen.pulledY, if (screen.shows) screen.due else 0, screen.by, screen.refresh,
        )
        if (news < 0) {
            val drew = screen.shows
            screen.leave()
            // The window draws the page then.
            return drew
        }
        screen.show()
        after(host, news)
        return true
    }

    /** Does what a frame asks for. */
    private fun after(host: ExactCanvasView, news: Int) {
        images = host.images
        drawn = SystemClock.uptimeMillis()
        if (!rests) rests = main.postDelayed(rest, REST_MS)
        if (news and 1 != 0) host.postInvalidateOnAnimation()
        if (news and 2 != 0) askAgain(host)
        if (news and 4 != 0) letGo()
        if (drawn - gave >= PIXELS_MS) givePixels(drawn)
    }

    /** Has the store let go of the pixels that the renderer has made its own pictures of. */
    private fun givePixels(now: Long) {
        gave = now
        while (true) images?.give(UniformNative.letGo(view) ?: break)
    }

    private fun letGo() {
        val gone = UniformNative.gone(view)
        // HWUI keeps the memory of those that it drew until the window's next frame.
        if (gone.isNotEmpty() && screen?.shows == true) page?.redraw()
        for (tile in gone) {
            // Not left to the garbage collector, which does not count the memory of a tile.
            tiles[tile]?.recycle()
            tiles.remove(tile)
        }
    }

    /** Reads what a surface and those of the boxes that move in it show, and returns how many that is. */
    private fun collect(node: Int, into: HashMap<Int, Shown>): Int {
        val shown = into.getOrPut(node) { Shown() }
        shown.read(view, node)
        shown.frame = frame
        var count = 1
        for (item in shown.items) if (item.moves) count += collect(item.node, into)
        return count
    }

    /**
     * Draws what is in a box that moves, from its left top, in the place of the host. The host has put
     * the box in its place, turned and scaled it.
     */
    fun body(host: ExactCanvasView, canvas: Canvas, node: SceneNode): Boolean {
        // The host cuts a hole for these, and draws the poster of a video.
        if (node.kind == KIND_VIDEO || node.kind == KIND_FRAME || node.kind == KIND_NATIVE_VIEW) return false
        val leaves = EXIT_MOTION && host.scene.exits.records(node)
        if (leaves && view != 0L && find(node.id) == null) {
            UniformNative.still(view, node.id, host.width, host.height)
            shows[node.id] = HashMap<Int, Shown>().also { collect(node.id, it) }
        }
        val shown = find(node.id) ?: return false
        if (leaves) shows.remove(node.id)
        val opacity = if (leaves) 1f else host.gestureTransform(node.id).opacityOr(node.opacity)
        if (opacity <= 0f) return true
        val save = canvas.save()
        if (opacity < 0.999f) canvas.saveLayerAlpha(null, (opacity * 255f).roundToInt())
        // The host puts a box on a whole pixel, but not a text.
        val whole = node.kind != KIND_TEXT
        val left = if (whole) shown.left - pastPixel(shown.left) else shown.left
        val top = if (whole) shown.top - pastPixel(shown.top) else shown.top
        canvas.translate(-left, -top)
        paint(host, canvas, shown)
        canvas.restoreToCount(save)
        return true
    }

    private fun find(node: Int) = shows.values.firstNotNullOfOrNull { it[node] }

    private fun paint(host: ExactCanvasView, canvas: Canvas, shown: Shown) {
        val all = shown.items.indices
        // Each scroller that the host draws something over, by the last item of its content.
        val ends: Map<Int?, List<Port>> = when {
            host.drawsFields(canvas) || PULL_REFRESH && host.scene.refreshes ->
                shown.ports.groupBy { port -> all.lastOrNull { holds(host, shown.items[it], port.mover) } }
            else -> emptyMap()
        }
        val before = onPixels
        onPixels = onPixels(canvas)
        // The host stretches a scroller that is pulled past its end, until it has gone back.
        val pulled = if (host.edges.active) shown.ports.find { it.node == host.activeScrollId } else null
        val held = if (pulled == null) emptyList() else all.filter { holds(host, shown.items[it], pulled.mover) }
        if (pulled == null || held.isEmpty()) {
            items(host, canvas, shown, all, ends)
        } else {
            val span = held.first()..held.last()
            items(host, canvas, shown, 0 until span.first, ends)
            if (pulled.mover != pulled.node) {
                // Its content is in the tiles of what is around it, which does not stretch.
                val save = canvas.save()
                shown.at = pulled.cut
                shown.cutOut(canvas, round)
                items(host, canvas, shown, span, ends)
                canvas.restoreToCount(save)
            }
            stretch(host, canvas, shown, pulled) {
                onPixels = onPixels(it)
                items(host, it, shown, span, ends, pulled.node)
            }
            onPixels = onPixels(canvas)
            items(host, canvas, shown, span.last + 1..all.last, ends)
        }
        // A scroller can have nothing but fields.
        ends[null]?.forEach { over(host, canvas, shown, it) }
        onPixels = before
    }

    /** Whether [item] is in the layers that move with a scroller, or in those of what does not scroll, for 0. */
    private fun holds(host: ExactCanvasView, item: Item, mover: Int) =
        if (item.moves) host.scene.isWithin(item.node, mover) else item.node == mover

    /** Draws some of the items, each scroller with what the host has over its content. [pulled] is not cut here. */
    private fun items(
        host: ExactCanvasView, canvas: Canvas, shown: Shown, span: IntRange, ends: Map<Int?, List<Port>>, pulled: Int = -1,
    ) {
        for (index in span) {
            val item = shown.items[index]
            if (item.moves) part(host, canvas, shown, item.at) else layer(canvas, shown, item, item.node != pulled)
            ends[index]?.forEach { over(host, canvas, shown, it, it.node != pulled) }
        }
    }

    /** Draws a scroller as the host stretches it. Its corners stay where they are. */
    private inline fun stretch(
        host: ExactCanvasView, canvas: Canvas, shown: Shown, port: Port, content: (Canvas) -> Unit,
    ) {
        val node = host.scene.nodeById(port.node) ?: return
        val density = host.resources.displayMetrics.density
        val (x, y) = port.left.roundToInt().toFloat() to port.top.roundToInt().toFloat()
        val before = direct
        val save = canvas.save()
        shown.at = port.cut
        shown.cut(canvas, round)
        canvas.translate(x, y)
        val more = host.edges.draw(
            canvas, port.node, node.shownWidth * density, node.shownHeight * density,
            node.clipPastX * density, node.clipPastY * density,
        ) { target ->
            // A recording has the pixels of the screen, and is stretched as one picture.
            if (target !== canvas) direct = target
            val inner = target.save()
            target.translate(-x, -y)
            content(target)
            target.restoreToCount(inner)
        }
        direct = before
        canvas.restoreToCount(save)
        if (more) host.postInvalidateOnAnimation()
    }

    /** Has the host draw the text fields in a scroller, which are views, and what shows that it is refreshed. */
    private fun over(host: ExactCanvasView, canvas: Canvas, shown: Shown, port: Port, cuts: Boolean = true) {
        val scene = host.scene
        val node = scene.nodeById(port.node) ?: return
        val density = host.resources.displayMetrics.density
        val save = canvas.save()
        shown.at = port.cut
        if (cuts) shown.cut(canvas, round)
        canvas.translate(port.left.roundToInt().toFloat(), port.top.roundToInt().toFloat())
        if (host.drawsFields(canvas)) {
            val x = (scene.shownScrollX(node) * density).roundToInt().toFloat()
            val y = (scene.shownScrollY(node) * density).roundToInt().toFloat()
            canvas.translate(-x, -y)
            (host.parent as? FieldScrollLayout)?.drawFields(
                canvas, node.id, port.left - port.left.roundToInt(), port.top - port.top.roundToInt(),
            )
            canvas.translate(x, y)
        }
        if (PULL_REFRESH && scene.drawRefresh(host, canvas, node, node.shownWidth * density, node.shownHeight * density)) {
            host.postInvalidateOnAnimation()
        }
        canvas.restoreToCount(save)
    }

    private fun layer(canvas: Canvas, shown: Shown, item: Item, cuts: Boolean) {
        shown.at = item.at + 2
        val x = shown.int().toFloat()
        val y = shown.int().toFloat()
        val save = canvas.save()
        if (cuts) shown.cut(canvas, round) else shown.skipCut()
        canvas.translate(x, y)
        val count = shown.int()
        // Off the pixels, the edges of two tiles share a pixel, and only their sum covers it.
        val adds = count > 1 && !onPixels
        if (adds) canvas.saveLayer(null, null)
        paint.blendMode = if (adds) BlendMode.PLUS else null
        repeat(count) {
            val left = shown.int()
            val upper = shown.int()
            val right = shown.int()
            val bottom = shown.int()
            val shows = shown.int()
            val opaque = shown.int() == 1
            // A colour is opaque, so its number is below zero.
            if (shows < 0) {
                paint.color = shows
                canvas.drawRect(left.toFloat(), upper.toFloat(), right.toFloat(), bottom.toFloat(), paint)
            } else {
                val tile = tiles[shows] ?: tile(shows)?.also {
                    tiles[shows] = it
                    // The GPU blends a picture that can be translucent, which takes it longer.
                    it.setHasAlpha(!opaque)
                } ?: return@repeat
                // Only the system's GPU draws from this memory.
                val drawn = if (canvas.isHardwareAccelerated) tile else tile.copy(Bitmap.Config.ARGB_8888, false)
                paint.alpha = 255
                canvas.drawBitmap(drawn, left.toFloat(), upper.toFloat(), paint)
            }
        }
        paint.blendMode = null
        canvas.restoreToCount(save)
    }

    /** Whether a canvas is drawn as it is and only moved, by whole pixels. */
    private fun onPixels(canvas: Canvas): Boolean {
        if (canvas !== direct) return false
        @Suppress("DEPRECATION") canvas.getMatrix(matrix)
        matrix.getValues(numbers)
        val (x, y) = numbers[Matrix.MTRANS_X] to numbers[Matrix.MTRANS_Y]
        matrix.postTranslate(-x, -y)
        return matrix.isIdentity && abs(pastPixel(x)) < 0.01f && abs(pastPixel(y)) < 0.01f
    }

    /** Has the host draw the box that moves which `within` names at `at`. */
    private fun part(host: ExactCanvasView, canvas: Canvas, within: Shown, at: Int) {
        within.at = at
        val scene = host.scene
        val node = scene.nodeById(within.int())
        val shown = node?.let { find(it.id) }
        if (node != null && shown != null) {
            val save = canvas.save()
            val x = within.int().toFloat()
            val y = within.int().toFloat()
            within.cut(canvas, round)
            if (node.id in still) {
                canvas.translate(x, y)
                paint(host, canvas, shown)
                canvas.restoreToCount(save)
                return
            }
            val density = host.resources.displayMetrics.density
            // The host draws a box from the left top of the one around it.
            val left = shown.left - (node.x + (scene.columnOf(node.id)?.colX ?: 0f)) * density
            val top = shown.top - node.y * density
            canvas.translate(x + left - pastPixel(left), y + top - pastPixel(top))
            host.primitives.grid.within(pastPixel(left), pastPixel(top), whole = true) {
                host.drawNode(canvas, node, canCache = false)
            }
            canvas.restoreToCount(save)
        }
    }

    /**
     * The boxes that move now, or whose picture the host may take at any time: for each its node, how far it is moved
     * and its colour, which a press can change.
     */
    private fun moves(host: ExactCanvasView): IntArray {
        val scene = host.scene
        ids.clear()
        still.clear()
        host.gestures.forEachMoved { ids.add(it) }
        if (PRESS_FEEDBACK) host.press?.forEachPressed { ids.add(it) }
        if (LAYOUT_MOTION) scene.layoutMotion.forEachNode { if (scene.nodes[it]?.animatingLayout == true) ids.add(it) }
        if (ExactPredictiveBack.ENABLED && host.renderRootOverride == 0) {
            val back = host.predictiveBack?.takeIf { it.isActive }
            for (entry in scene.entries) {
                val page = scene.nodes[entry.nodeId]?.takeIf { !it.isCovered } ?: continue
                if (ids.add(page.id) && back == null && host.gestureTransform(page.id) == null && page.opacity >= 1f &&
                    !(SHARED_ELEMENTS && scene.shared.hides(page)) && !(EXIT_MOTION && scene.exits.holds(page.id))
                ) still.add(page.id)
            }
            back?.incomingNodeIds?.forEach { ids.add(it) }
        }
        if (ids.any { scene.nodes[it] == null }) ids.removeAll { scene.nodes[it] == null }
        val density = host.resources.displayMetrics.density
        val moves = IntArray(ids.size * 4)
        var at = 0
        for (id in ids) {
            val node = scene.nodes.getValue(id)
            val moved = host.gestureTransform(id)
            moves[at++] = id
            moves[at++] = ((node.shownX - node.x + scene.transforms.dx(node) + (moved?.tx ?: 0f)) * density).roundToInt()
            moves[at++] = ((node.shownY - node.y + scene.transforms.dy(node) + (moved?.ty ?: 0f)) * density).roundToInt()
            moves[at++] = node.bgColor
        }
        return moves
    }

    /** Tells the renderer, whose scene has only the layout, where the keyboard has boxes now. */
    private fun place(scene: SceneState) {
        val moving = scene.keyboardMotion.moving
        if (moving.isEmpty() && placed.isEmpty()) return
        // Those that arrived are where the layout has them again.
        val nodes = (placed + moving).mapNotNull { scene.nodes[it] }
        val boxes = IntArray(nodes.size * 10)
        var at = 0
        for (node in nodes) {
            boxes[at++] = node.id
            for (part in floatArrayOf(
                node.x, node.y, node.width, node.height, node.clipX, node.clipY, node.clipW, node.clipH, node.contentHeight,
            )) boxes[at++] = part.toBits()
        }
        UniformNative.place(view, scene.revision, boxes)
        placed = moving.toSet()
    }

    /** Takes a view that shows `top` until it is gone. The page leaves out what another view shows. */
    private fun begin(host: ExactCanvasView, top: Int) {
        if (top == 0) page = host else page?.postInvalidateOnAnimation()
        host.addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
            override fun onViewAttachedToWindow(of: View) = Unit
            override fun onViewDetachedFromWindow(of: View) {
                host.removeOnAttachStateChangeListener(this)
                shows.remove(top)
                if (view != 0L) UniformNative.end(view, top)
                if (page === host) page = null else page?.postInvalidateOnAnimation()
            }
        })
    }

    /** Has the store decode again what the renderer let go of and draws at another size or after others. */
    private fun askAgain(host: ExactCanvasView) {
        while (true) {
            val url = UniformNative.missing(view) ?: break
            host.images.takeBack(url)
            given.remove(url)
            for (id in host.scene.imageNodesByUrl[url].orEmpty()) host.scene.nodeById(id)?.let { host.imageBitmap(it) }
        }
        givePictures(host)
    }

    private fun forget(host: ExactCanvasView, url: String) {
        UniformNative.forget(view, url)
        // The store may have dropped the pixels, which the renderer had. Now nothing has them.
        host.images.takeBack(url)
    }

    /** Gives the bitmaps that the store has for the scene and that the view does not have yet. */
    private fun givePictures(host: ExactCanvasView) {
        val scene = host.scene
        given.keys.removeAll { url -> (url !in scene.imageNodesByUrl).also { if (it) forget(host, url) } }
        host.images.evicted { url -> given.remove(url) != null && UniformNative.drop(view, url) }
        host.images.looking {
            for ((url, nodes) in scene.imageNodesByUrl) {
                val picture = nodes.mapNotNull { id -> scene.nodeById(id)?.let { host.imageBitmap(it, draws = false) } }
                    .maxByOrNull { it.width } ?: continue
                if (given.getOrDefault(url, 0) >= picture.width) continue
                val bytes = if (picture.config == Bitmap.Config.ARGB_8888) picture else picture.copy(Bitmap.Config.ARGB_8888, false)
                UniformNative.picture(view, url, bytes)
                given[url] = picture.width
            }
        }
    }

    /** Gives the fonts that are in the app, which have no file that the renderer could open. */
    private fun giveFonts(fonts: GlyphTextRenderer) {
        while (true) {
            val face = UniformNative.face(view) ?: return
            val font = if (Build.VERSION.SDK_INT >= 31) fonts.resolveApi31Font(face) else null
            val axes = font?.axes.orEmpty().joinToString(",") { "'${it.tag}' ${it.styleValue}" }
            UniformNative.font(view, face, font?.buffer, font?.ttcIndex ?: 0, axes)
        }
    }

    /** Draws the glyphs in colours of their own that the renderer asks for. */
    private fun giveLetters(fonts: GlyphTextRenderer, density: Float) {
        while (true) {
            val (glyph, size, face) = UniformNative.wanted(view)?.split(' ', limit = 3) ?: return
            // A font has such glyphs from Android 13 on, and this draws them from Android 12 on.
            val font = (if (Build.VERSION.SDK_INT >= 31) fonts.resolveApi31Font(face) else null) ?: continue
            paint.textSize = size.toFloat() * density
            val edges = RectF()
            font.getGlyphBounds(glyph.toInt(), paint, edges)
            edges.roundOut(whole)
            if (whole.isEmpty) continue
            val picture = Bitmap.createBitmap(whole.width(), whole.height(), Bitmap.Config.ARGB_8888)
            val at = floatArrayOf(-whole.left.toFloat(), -whole.top.toFloat())
            Canvas(picture).drawGlyphs(intArrayOf(glyph.toInt()), 0, at, 0, 1, font, paint)
            val points = floatArrayOf(
                whole.left / density, whole.top / density, whole.right / density, whole.bottom / density,
            )
            UniformNative.letter(view, picture, points)
        }
    }

    /** A tile's picture, in the memory that the renderer drew it into. */
    private fun tile(texture: Int): Bitmap? =
        UniformNative.tile(view, texture)?.use { Bitmap.wrapHardwareBuffer(it, ColorSpace.get(ColorSpace.Named.SRGB)) }
}
