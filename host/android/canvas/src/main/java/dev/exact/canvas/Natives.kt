package dev.exact.canvas

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.RenderNode
import android.net.Uri
import android.view.Choreographer
import android.view.KeyEvent
import android.view.SurfaceView
import android.view.SurfaceHolder
import android.view.TextureView
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONObject
import java.io.File
import kotlin.math.roundToInt

/**
 * The platform elements of the stream (op 28: `video`, `iframe`, a native module's view). Each is a real Android view,
 * attached here at its device size so it runs as it would anywhere (a player's TextureView, a WebView, a MapLibre
 * map); this layout draws none of them. Each view's own drawing is recorded into its element's RenderNode, which the
 * rows draw where the element is: it scrolls, clips and stacks with the content around it. A view that invalidates
 * (a video frame, a page, map tiles) has only its node recorded again, at the next frame.
 */
class Natives internal constructor(
    context: Context,
    private val root: () -> File,
    private val hosted: HostedModules,
    private val videos: ((Context) -> VideoPlayer)? = null,
    private val frameMediaGrants: () -> Int = { try { Native.frameMediaGrants() } catch (_: UnsatisfiedLinkError) { 0 } },
) : FrameLayout(context) {
    constructor(context: Context, root: () -> File, modules: Map<String, NativeModule>, videos: ((Context) -> VideoPlayer)? = null)
        : this(context, root, HostedModules(modules), videos)

    private val modules get() = hosted.modules
    internal var keeps = false
        private set
    private val assets: File get() = root() // AssetRoot resolves local video and page paths.
    /** The running generation's assets moved (a signed update activated, LLP 1030.006 D1): every video and page is
     * opened again, so one at an unchanged path shows the new generation's file. */
    fun reroot() {
        for (e in elements.values) {
            if (e.props.isEmpty()) continue
            when (e.kind) {
                0 -> { sources.remove(e.view); apply(e, e.props) }
                1 -> { val props = e.props; e.props = ""; apply(e, props) }
            }
        }
        if (refresh()) frame()
    }

    override fun requestDisallowInterceptTouchEvent(disallow: Boolean) {
        keeps = disallow
        super.requestDisallowInterceptTouchEvent(disallow)
    }

    private class Element(val id: Int, val kind: Int, var view: View, val node: RenderNode, val audio: Boolean = false) {
        val frameWindow = if (kind == 1) FrameWindow() else null
        var props = ""
        /** An iframe's `partition`, the profile its view was made in ([Partitions.profile]), and what its refusal
         * was last sent for ([refuseFrame]). */
        var partition: String? = null
        var profile: String? = null
        var refusedFor: String? = null
        /** A kept partition's navigation events and commands (LLP 1020.002 D2, D3). */
        var browser: FrameBrowser? = null
        var module: String? = null
        var parkedState: String? = null
        var generation = 0
        var session = 0L
        var slot = 0
        var disabled = false
        var sizing: NativeViewSizing? = null
        var eventBinding = 0
        /** Playback state survives a new reader or a parked row (LLP 1042.001 D3). */
        var record: MediaRecord? = null
        var started = false
        /** A video whose view still shows another source's last frame (a lent player's): drawn once its own first
         * frame is in the view, as a new TextureView draws nothing until then. */
        var stale = false
        /** Whether a video's player was last told it is in view, and whether a row of it is. */
        var playing = false
        var inView = false
        /** A page paused because its row left the view ([near]). */
        var paused = false
        var w = 0
        var h = 0
        var dirty = true
        /** A GPU canvas's window, given to the host while its TextureView has a surface. */
        var surface: android.view.Surface? = null
        /** Written on the exact thread when [Exact.attachSurface] ran there; read there by [Exact.detachSurface]. */
        @Volatile var window = 0L
        /** Rows (and 0, the unrowed stream) that draw it. */
        val rows = HashSet<Int>()
        val directRows = HashSet<Int>()
        /** Retained drawings and the rows that draw each one. */
        val layers = HashMap<Int, HashSet<Int>>()
        fun updateRows() {
            rows.clear()
            rows.addAll(directRows)
            for (layer in layers.values) rows.addAll(layer)
        }
        var fullWindow = false
        val presentation = CanvasPresentation()
        var copying = false
        var snapshotReady = false
        var last: android.graphics.Bitmap? = null
        val redraws = ArrayList<Runnable>()
        /** A GPU canvas drawn from its own buffers ([buffered]): the size they were asked at, the frame last drawn
         * ([Native.canvasFrame]) and each buffer of the ring wrapped once, by generation and slot. */
        var buffers = false
        var asked = 0L
        var drawn = -1L
        val wrapped = HashMap<Long, android.graphics.Bitmap>()
        /** The frame time, in milliseconds, after which its cap leaves the window's vote unless it draws again
         * ([vote]). */
        var rests = 0L
        /** Without its view ([near]): [view] is the stand-in, and [wanted] the props its view starts from. */
        var parked = false
        var wanted = ""
        /** A row of the reader's placing has drawn it: when none of its rows is placed any more, they have left. */
        var placed = false
        /** A video shown nowhere, in a hidden `portal` mover (LLP 1013.002 D5): kept, its player out of view. */
        var hidden = false
    }

    /** Opaque full-window canvases present beneath the UI through SurfaceView.
     * gpubuf=1 forces buffers; gpubuf=0 compares the TextureView window path. */
    private val presentation = (context as? android.app.Activity)?.intent?.getStringExtra("gpubuf")
    private val windowCanvas = presentation == null || presentation == "auto" || presentation == "surface"
    private val buffered = (context as? android.app.Activity)?.intent?.getStringExtra("gpubuf") != "0"
    /** Buffers were refused (an older host library, or a device without them): canvases get windows. */
    private var refused = false
    private var polling = false
    private val src = android.graphics.Rect()
    private val dst = android.graphics.Rect()
    private val bitmapPaint = android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG)
    private val srgb = android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.SRGB)

    /** Each display frame while a buffered canvas lives: draw the ones with a new frame. */
    private fun poll() {
        if (polling) return
        polling = true
        Choreographer.getInstance().postFrameCallback { nanos ->
            polling = false
            val now = nanos / 1_000_000
            var any = false
            var capped = false
            var live = false
            val drew = ArrayList<Element>()
            for (e in elements.values.toList()) {
                if (e.kind == 3) {
                    val status = Native.canvasReady(e.id)
                    if (status == 3 && !e.presentation.awaitingFrame) {
                        e.presentation.discard()
                        e.last = null
                        e.wrapped.clear(); e.drawn = -1L
                        if (e.view is SurfaceView || e.view is TextureView) replacePresentation(e, false)
                        record(e); finishRedraws(e); any = true
                    }
                    if (e.presentation.awaitingFrame) {
                        live = true
                        if (e.view is TextureView && status != 3) { record(e); any = true }
                    }
                    if (status == 3) continue
                    if (e.view is TextureView && !e.presentation.ready) live = true
                }
                if (e.view is SurfaceView) {
                    if (e.copying) { live = true; continue }
                    if (!e.presentation.ready) {
                        live = true
                        val ready = e.presentation.observe(Native.canvasReady(e.id), android.os.SystemClock.uptimeMillis())
                        if (ready < 0) {
                            replacePresentation(e, false)
                        } else if (ready > 0) {
                            e.dirty = true
                            record(e); finishRedraws(e); any = true
                        }
                    }
                    continue
                }
                if (!e.buffers) continue
                live = true
                val f = try { Native.canvasFrame(e.id) } catch (x: UnsatisfiedLinkError) { -2L }
                if (f == -2L) { refused = true; unbuffer(e); any = true; continue }
                // None after one was drawn: a new canvas (the host was replaced), whose ring may reuse the old one's
                // numbers. The image drawn stays until its first frame.
                if (f == -1L && e.drawn != -1L) { e.drawn = -1L; e.wrapped.clear() }
                if (f < 0 || f == e.drawn) continue
                val key = f ushr 32
                val bmp = e.wrapped[key] ?: run {
                    // A new ring (a resize): the old one's buffers go.
                    if (e.wrapped.keys.any { it ushr 8 != key ushr 8 }) e.wrapped.clear()
                    val hb = Native.canvasBuffer(e.id) ?: return@run null
                    // The buffer may be newer than [f] by now; it is drawn all the same and named at the next frame.
                    val made = android.graphics.Bitmap.wrapHardwareBuffer(hb, srgb)
                    hb.close()
                    if (made != null && Native.canvasFrame(e.id) ushr 32 == key) e.wrapped[key] = made
                    made
                } ?: continue
                e.drawn = f
                e.presentation.bufferFrame()
                e.last = bmp
                if (e.w <= 0 || e.h <= 0) continue
                if (votes(e)) e.rests = now + (1000 / e.view.requestedFrameRate).toLong() + VOTE_HOLD_MS
                drew.add(e)
            }
            // Recorded now that every canvas with a new frame is known: a capped one's vote counts them all ([vote]).
            for (e in drew) {
                val bmp = e.last!!
                e.node.setPosition(0, 0, e.w, e.h)
                val c = e.node.beginRecording(e.w, e.h)
                src.set(0, 0, bmp.width, bmp.height); dst.set(0, 0, e.w, e.h)
                c.drawBitmap(bmp, src, dst, bitmapPaint)
                if (votes(e)) { vote(e, c, now); capped = true } else any = true
                e.node.endRecording()
                if (e.fullWindow && windowCanvas && !e.presentation.failed) presentation(e, true)
            }
            // A frame only capped canvases drew is not asked for through [frame]: the view that draws would vote a
            // category by its size, beside which SurfaceFlinger drops the window's rate on a panel of fixed modes
            // (`FrameRate::isVoteValidForMrr`). The window is told its drawing changed, and records no view for it.
            if (any) frame() else if (capped) parent?.onDescendantInvalidated(this, this)
            if (live) poll()
        }
    }

    /** Ask for (or, at a new size, ask again for) a buffered canvas's buffers. */
    private fun askBuffers(e: Element) {
        if (!e.buffers || e.w <= 0 || e.h <= 0) return
        val size = (e.w.toLong() shl 32) or e.h.toLong()
        if (e.asked == size) return
        e.asked = size
        HostFacts.attached(e.view)
        Exact.attachBuffers(e.id, e.w, e.h)
        poll()
    }

    /** Buffers were refused: the canvas gets a TextureView and its window, as with gpubuf=0. */
    private fun unbuffer(e: Element) {
        detachBuffers(e)
        e.buffers = false
        e.wrapped.clear()
        byView.remove(e.view)
        removeView(e.view)
        val tv = TextureView(context).apply { isOpaque = false }
        addView(tv, LayoutParams(1, 1))
        e.view = tv
        byView[tv] = e
        listen(e, tv)
        if (e.w > 0 && e.h > 0) {
            tv.layoutParams = LayoutParams(e.w, e.h)
            tv.measure(MeasureSpec.makeMeasureSpec(e.w, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(e.h, MeasureSpec.EXACTLY))
            tv.layout(0, 0, e.w, e.h)
        }
        e.dirty = true
    }

    private fun listen(e: Element, view: TextureView) {
        view.surfaceTextureListener = object : TextureView.SurfaceTextureListener {
            override fun onSurfaceTextureAvailable(st: android.graphics.SurfaceTexture, w: Int, h: Int) = window(e, st, w, h)
            override fun onSurfaceTextureSizeChanged(st: android.graphics.SurfaceTexture, w: Int, h: Int) = window(e, st, w, h)
            override fun onSurfaceTextureDestroyed(st: android.graphics.SurfaceTexture): Boolean { unwindow(e); return true }
            override fun onSurfaceTextureUpdated(st: android.graphics.SurfaceTexture) {
                if (e.view !== view) return
                e.presentation.firstFrame()
                onDescendantInvalidated(view, view)
            }
        }
    }

    internal val lifecycle get() = hosted.lifecycle
    private val elements = HashMap<Int, Element>()
    private val byView = HashMap<View, Element>()
    private val pool = HashMap<String, ArrayList<View>>()
    /** A released row's WebView, kept for the next (as a RecyclerView keeps its holders' views): it shows its last page
     * until the new one paints, where a new WebView is white for that long and costs its construction on this thread
     * (webpool=0: one made for each, destroyed with it). */
    private val webPool = ArrayList<WebView>()
    /** modpool=N: a module's views kept for reuse ([MODULE_POOL] by default), to compare. */
    private val modulePool = (context as? android.app.Activity)?.intent?.getStringExtra("modpool")?.toIntOrNull() ?: MODULE_POOL
    private val webs = (context as? android.app.Activity)?.intent?.getStringExtra("webpool") != "0"
    private var scheduled = false
    var frame: () -> Unit = {} // Draw again after nodes were recorded without a new stream.

    init {
        FrameAutomations.readers += this
        clipChildren = false
        // Laid out, attached and "visible" to themselves, but drawn only through their nodes.
        setWillNotDraw(true)
    }

    /**
     * Whether [e] is a canvas drawn here from its buffers that asks for a frame rate. A view's requested rate reaches
     * its window only when the view is recorded after it was invalidated
     * ([View.setRequestedFrameRate](https://developer.android.com/reference/android/view/View#setRequestedFrameRate(float))),
     * and this canvas's view draws nothing, so [poll] has it vote with each frame ([vote]). The window keeps the rate
     * between those frames: `ViewRootImpl` drops it at a frame drawn with no such vote more than 100 ms after the
     * last, which a cap under 10 fps meets whenever the window draws anything else.
     */
    private fun votes(e: Element) = e.buffers && android.os.Build.VERSION.SDK_INT >= 35 && e.view.requestedFrameRate > 0f

    /**
     * Casts the window's rate with a frame of [e], whose node [c] records, at frame time [now]: [e]'s view,
     * invalidated, is recorded, empty, beside the frame. The window has one rate, so the vote is the highest cap of
     * the canvases drawn here from their buffers that are still drawing, whichever of them drew: given two rates in
     * one frame of which neither divides the other, `ViewRootImpl.votePreferredFrameRate` sends the window's layer
     * neither (Android 15 and 16). A canvas is still drawing until an interval of its cap and [VOTE_HOLD_MS] pass
     * with no new frame of it, so one that rests stops raising the others' vote about when the view root would have
     * dropped its rate had it drawn alone. Each canvas still paces its own cap.
     */
    private fun vote(e: Element, c: Canvas, now: Long) {
        val own = e.view.requestedFrameRate
        e.view.requestedFrameRate =
            elements.values.maxOf { if (votes(it) && now <= it.rests) it.view.requestedFrameRate else 0f }
        e.view.invalidate(); drawChild(c, e.view, drawingTime)
        e.view.requestedFrameRate = own
    }

    /** Moving a controller to where it is drawn ([placeControls]): not a change of its drawing. */
    private var placing = false
    private val placeMatrix = android.graphics.Matrix()
    private val placePoint = FloatArray(2)
    private val bounds = NativeBounds(this, { byView[it]?.hidden == true }) { v -> byView[v]?.takeIf { it.kind == 2 || it.kind == 5 }?.node }
    internal fun accessible(on: Boolean) { bounds.enabled = on; bounds.place(origins) }
    private val placer = android.view.ViewTreeObserver.OnPreDrawListener { HostFacts.onScreen(display); placeControls(); placeFrames(); true }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        viewTreeObserver.addOnPreDrawListener(placer)
    }

    override fun onDetachedFromWindow() {
        bounds.clear()
        viewTreeObserver.removeOnPreDrawListener(placer)
        super.onDetachedFromWindow()
    }

    /** A media controller's real bounds anchor its popups, focus and accessibility at its drawing (LLP 1042.001 D4).
     * A controller none of whose rows is drawn is moved off the window and hidden from accessibility. */
    private fun placeControls() {
        placing = true
        try {
            for (e in elements.values) {
                if (e.kind != 0 || e.parked || players[e.view]?.lendable != false) continue
                val drawn = position(e)
                val access = if (drawn) IMPORTANT_FOR_ACCESSIBILITY_AUTO else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
                if (e.view.importantForAccessibility != access) e.view.importantForAccessibility = access
            }
        } finally { placing = false }
    }

    override fun dispatchDraw(canvas: Canvas) {
        for (e in elements.values) if (e.view is SurfaceView) drawChild(canvas, e.view, drawingTime)
    }

    override fun onDescendantInvalidated(child: View, target: View) {
        if (placing) return
        if (child is SurfaceView) super.onDescendantInvalidated(child, target)
        val e = byView[child] ?: return
        e.dirty = true
        if (!scheduled) {
            scheduled = true
            Choreographer.getInstance().postFrameCallback {
                scheduled = false
                if (refresh()) frame()
            }
        }
    }

    /** Record every changed element's view again; whether any was. */
    fun refresh(): Boolean {
        var any = false
        for (e in elements.values) if (e.dirty && !e.buffers) { record(e); any = true }
        return any
    }

    private fun record(e: Element) {
        e.dirty = false
        if (e.w <= 0 || e.h <= 0) return
        e.node.setPosition(0, 0, e.w, e.h)
        val c = e.node.beginRecording(e.w, e.h)
        if (e.kind == 3 && !e.presentation.ready && (e.presentation.awaitingFrame || e.last != null)) {
            if (e.view is TextureView) {
                // TextureView latches its first image during draw; its update callback can run here.
                val save = c.saveLayerAlpha(0f, 0f, e.w.toFloat(), e.h.toFloat(), 0)
                e.view.draw(c)
                c.restoreToCount(save)
            }
            val bmp = e.last
            if (bmp == null) c.drawColor(Color.TRANSPARENT, android.graphics.PorterDuff.Mode.CLEAR)
            else {
                src.set(0, 0, bmp.width, bmp.height); dst.set(0, 0, e.w, e.h)
                c.drawBitmap(bmp, src, dst, bitmapPaint)
            }
        } else if (e.view is SurfaceView && e.presentation.ready) c.drawColor(Color.TRANSPARENT, android.graphics.PorterDuff.Mode.CLEAR)
        else if (e.kind == 1 && !e.stale) {
            // WebView records its hardware drawing through its own display list. The page supplies the placement.
            e.frameWindow!!.draw(c, e.view) { local -> drawChild(local, e.view, drawingTime) }
        } else if (!e.stale) {
            // What a parent's drawing does (`View.updateDisplayListIfDirty`): a WebView's fling and a scroller's move
            // on in computeScroll, and ask to be drawn again while they last; the view's scroll offset (a WebView keeps
            // its page's there) is taken off the canvas before it draws.
            e.view.computeScroll()
            c.translate(-e.view.scrollX.toFloat(), -e.view.scrollY.toFloat())
            e.view.draw(c)
        }
        e.node.endRecording()
    }

    /** The node hosting [view] or one of its ancestors ([ExactForma]’s place), on the main thread. */
    fun place(view: View): Int? {
        var v: View? = view
        while (v != null && v !== this) {
            byView[v]?.let { return it.id }
            v = v.parent as? View
        }
        return null
    }

    /** The controller media node [id]'s player hosts, which stands at the node in the accessibility tree (LLP
     * 1042.001 D11). */
    fun controller(id: Int): View? = elements[id]?.takeIf { it.kind == 0 && !it.parked }?.let { players[it.view]?.controller }

    var reader: View? = null // Takes the window focus back from a media controller (LLP 1042.001 D4).

    /**
     * A key that the view holding the focus did not take and that would move the focus out of a media controller
     * (Tab, Shift+Tab, an arrow at its edge) is exact2's: the reader's view takes the focus back and hears the key, so
     * exact2 moves its own focus on from the video (LLP 1042.001 D4). A key the reader does not take either (a
     * phone's arrows: only a TV's remote moves exact2's focus by them) leaves the focus in the controller.
     */
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (super.dispatchKeyEvent(event)) return true
        if (event.action != KeyEvent.ACTION_DOWN) return false
        val direction = direction(event) ?: return false
        val focused = findFocus() ?: return false
        val e = place(focused)?.let { elements[it] }?.takeIf { it.kind == 0 } ?: return false
        var next = focused.focusSearch(direction)
        while (next != null && next !== e.view) next = next.parent as? View
        if (next != null) return false
        val reader = reader?.takeIf { it.requestFocus() } ?: return false
        if (reader.dispatchKeyEvent(event)) return true
        focused.requestFocus()
        return true
    }

    /** The way [event] moves the focus, as the window's own navigation reads it, or null. */
    private fun direction(event: KeyEvent): Int? = when (event.keyCode) {
        KeyEvent.KEYCODE_TAB -> when {
            event.isCtrlPressed || event.isAltPressed || event.isMetaPressed -> null
            event.isShiftPressed -> View.FOCUS_BACKWARD
            else -> View.FOCUS_FORWARD
        }
        KeyEvent.KEYCODE_DPAD_UP -> View.FOCUS_UP
        KeyEvent.KEYCODE_DPAD_DOWN -> View.FOCUS_DOWN
        KeyEvent.KEYCODE_DPAD_LEFT -> View.FOCUS_LEFT
        KeyEvent.KEYCODE_DPAD_RIGHT -> View.FOCUS_RIGHT
        else -> null
    }

    /** A controller reports itself only where its node stands ([Access]), not again among the layer's views. */
    override fun onInitializeAccessibilityNodeInfo(info: android.view.accessibility.AccessibilityNodeInfo) {
        bounds.place(origins, hierarchy = true)
        super.onInitializeAccessibilityNodeInfo(info)
        for (p in players.values) p.controller?.let { info.removeChild(it) }
    }

    fun node(id: Int): RenderNode? = elements[id]?.node // The node op 28 draws, on the main thread.

    private val layerElements = HashMap<Int, HashSet<Int>>()

    /** A retained layer keeps the native nodes its drawing references, even when its ops are not sent again. */
    private fun inLayer(layer: Int, e: Element, row: Int) {
        e.layers.getOrPut(layer) { HashSet() }.add(row)
        layerElements.getOrPut(layer) { HashSet() }.add(e.id)
    }

    internal fun layerAgain(layer: Int, walk: () -> Unit) {
        val before = layerElements.remove(layer)
        walk()
        for (id in before ?: emptySet()) if (layerElements[layer]?.contains(id) != true) leaveLayer(layer, id)
    }

    internal fun layerFreed(layer: Int) {
        for (id in layerElements.remove(layer) ?: return) leaveLayer(layer, id)
    }

    private fun leaveLayer(layer: Int, id: Int) {
        val e = elements[id] ?: return
        e.layers.remove(layer)
        e.updateRows()
        if (e.layers.isEmpty() && e.directRows.isEmpty()) releaseUnpainted(e)
    }

    /** A kept layer is drawn by another row without another set of its drawing. */
    internal fun retained(layer: Int, id: Int, row: Int) {
        val e = elements[id] ?: return
        val rows = e.layers[layer] ?: return
        rows.add(row)
        e.rows.add(row)
    }

    private val frameElements = HashSet<Element>()
    private var placedVersion = -1L
    internal var origins: PaintedOrigins? = null
        set(value) {
            bounds.clear()
            field?.tracksFrames = false
            field = value
            value?.tracksFrames = frameElements.isNotEmpty()
            value?.hasHostedViews = hatched != null || NativeModules.available(modules)
            placedVersion = -1
        }

    /** Publish hosted accessibility bounds and position each WebView at its visible window between touches. */
    internal fun placeFrames() {
        bounds.place(origins)
        if (frameElements.isEmpty()) return
        val graph = origins ?: return
        val version = graph.version
        if (graph.publishing || version == placedVersion) return
        val since = placedVersion
        placedVersion = version
        placing = true
        try {
            for (e in frameElements) {
                if (!e.parked && graph.needsPlacement(e.node, since) && e.frameWindow!!.place(e.view, e.node, graph, e.hidden)) record(e)
            }
        } finally { placing = false }
    }
    private fun position(e: Element): Boolean {
        val drawn = !e.hidden && origins?.transform(e.node, placeMatrix) == true
        placePoint.fill(0f)
        if (drawn) placeMatrix.mapPoints(placePoint) else placePoint[0] = -(e.w + 100000f)
        val x = placePoint[0].roundToInt().toFloat()
        val y = placePoint[1].roundToInt().toFloat()
        if (e.view.translationX != x) e.view.translationX = x
        if (e.view.translationY != y) e.view.translationY = y
        return drawn
    }

    internal fun placesFrame(view: View) = byView[view]?.frameWindow != null

    override fun getChildVisibleRect(child: View, r: android.graphics.Rect, offset: android.graphics.Point?): Boolean {
        if (child is WebView && child.visibility != View.VISIBLE) return false
        val frame = byView[child]?.frameWindow
        if (frame?.placed == true) return frame.toReader(r, offset) && (parent?.getChildVisibleRect(this, r, offset) ?: true)
        return super.getChildVisibleRect(child, r, offset)
    }

    internal fun transform(view: View, matrix: android.graphics.Matrix): Boolean =
        byView[view]?.let { origins?.transform(it.node, matrix) } == true

    /** Each element gets its own hatch view, made for this layer’s activity (LLP 1115.001.000 D4). */
    var hatched: ((Int, Context) -> View?)? = null
        set(value) { field = value; origins?.hasHostedViews = value != null || NativeModules.available(modules) }

    /** Every element's node, for a row recorded on another thread: one map shared until an element comes or goes. */
    private var nodes: Map<Int, RenderNode>? = null
    fun snapshot(): Map<Int, RenderNode> = nodes ?: elements.mapValues { it.value.node }.also { nodes = it }

    /** Op 28 seen while ingesting a stream: make or update the element; [row] draws it (0: not in a row). */
    fun ensure(id: Int, kind: Int, w: Int, h: Int, props: String, row: Int, fullWindow: Boolean = false, layer: Int? = null,
               hidden: Boolean = false) {
        val json = if (kind in 0..2) JSONObject(props) else null
        // A top-level WebView cannot enforce an iframe's sandbox (LLP 1020 D2); a partitioned one is refused by [Partitions].
        if (kind == 1 && json?.isNull("sandbox") == false && json.partition() == null) {
            elements[id]?.let { release(it, reuse = false) }
            android.util.Log.w("exact", "iframe $id: sandbox is unsupported on Android")
            return
        }
        val module = if (kind == 2) json?.optString("module") else null
        val audio = kind == 0 && json?.optBoolean("audio") == true
        val generation = json?.optInt("generation") ?: 0
        val slot = json?.optInt("slot") ?: 0
        val session = json?.optLong("session") ?: 0L
        var e = elements[id]
        if (e == null || e.kind != kind || e.audio != audio || (json != null &&
                (e.generation != generation || e.slot != slot || e.module != module || e.session != session ||
                    kind == 1 && (e.partition != json.partition() || e.profile != Partitions.profile(json))))) {
            // A changed partition keeps the frame's preload scripts (D9).
            val carried = e?.takeIf { it.kind == 1 && it.generation == generation && it.slot == slot && it.session == session }?.browser?.automation
            e?.let { release(it) }
            val lazyMedia = kind == 0 && videos != null && lazyVideo &&
                (!audio || w > 0 && h > 0) && !BackgroundAudio.contains(MediaAllocation(id, slot, generation, session))
            val created = if (lazy && row != 0 && (lazyMedia || kind == 1 || (kind == 2 && modules.containsKey(module)))) {
                Element(id, kind, standIn, RenderNode("exact native"), audio).also {
                    it.parked = true
                    waiting++
                }
            } else create(id, kind, json ?: JSONObject(props), audio) ?: return
            created.module = module
            created.generation = generation
            created.slot = slot
            created.session = session
            if (kind == 1) { created.partition = json!!.partition(); created.profile = Partitions.profile(json) }
            if (created.profile != null) created.browser = browser(created).also { b -> carried?.let(b.automation::adopt) }
            e = created
            elements[id] = e
            if (e.kind == 1) { frameElements.add(e); origins?.tracksFrames = true }
            nodes = null
            if (!e.parked) {
                byView[e.view] = e
                if (kind == 2) bindEvents(e, json!!)
            }
            // A module's view is placed at once, at an empty box too: it came attached at 1 by 1, or pooled at its
            // last borrower's size.
            if (kind == 2 && !e.parked) { e.w = w; e.h = h; place(e) }
        }
        if (kind == 1) refuseFrame(e, json!!)
        e.fullWindow = fullWindow && row == 0
        if (!e.fullWindow) e.presentation.failed = false
        if (kind == 3) {
            presentation(e, e.fullWindow && windowCanvas)
            if (e.view is SurfaceView && e.presentation.replaced(Native.canvasReady(id))) { e.dirty = true; poll() }
            poll()
        }
        if (json != null && kind == 2) e.disabled = json.optBoolean("disabled")
        if (layer == null) e.directRows.add(row) else inLayer(layer, e, row)
        e.rows.add(row)
        e.wanted = props
        if (e.kind == 1 && e.hidden != hidden) placedVersion = -1
        if (hidden) {
            // Its size and view stay as they were shown, so showing it again only places the same player. A module's
            // view is invisible meanwhile, out of touch and accessibility, as iOS hides it.
            if (!e.hidden && !e.parked) {
                (context as? ExactActivity)?.picture?.removed(e.record?.allocation)
                players[e.view]?.hidden()
            }
            if (kind == 2 && !e.parked) e.view.visibility = View.INVISIBLE
            e.hidden = true
            if (!e.parked && e.props != props) apply(e, props)
            if (kind == 2 && !e.parked && (row == 0 || !lazy)) lifecycle.painted(e.view)
            if (!e.parked) play(e, false)
            return
        }
        // Shown again: its props first, so the player is told it is in view with the ones it shows.
        val returned = e.hidden
        e.hidden = false
        if (kind == 2 && !e.parked) e.view.visibility = View.VISIBLE
        if (e.w != w || e.h != h) {
            e.w = w; e.h = h
            if (!e.parked) { place(e); askBuffers(e) }
            // A player sizes its picture, its fit and its rendition cap by the box (LLP 1042.001 D6).
            if (kind == 0 && !e.parked && e.props == props) { e.props = ""; apply(e, props); return }
        }
        if (e.parked && (row == 0 || audio && (w <= 0 || h <= 0))) unpark(e)
        if (e.parked) return
        if (e.props != props) apply(e, props)
        if (kind == 2 && (row == 0 || !lazy)) lifecycle.painted(e.view)
        if (returned && (row == 0 || !lazy || !lazyVideo)) play(e, true)
        if (e.dirty && !e.buffers) record(e)
    }

    private fun place(e: Element) {
        if (e.kind == 1) { e.frameWindow!!.reset(); placedVersion = -1 }
        val sizing = e.sizing?.takeIf { it.wraps }
        e.view.layoutParams = sizing?.params(e.w, e.h) ?: if (e.kind == 1) LayoutParams(e.w, e.h, android.view.Gravity.TOP or android.view.Gravity.LEFT) else LayoutParams(e.w, e.h)
        if (sizing != null) sizing.measure() else e.view.measure(MeasureSpec.makeMeasureSpec(e.w, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(e.h, MeasureSpec.EXACTLY))
        e.view.layout(0, 0, e.w, e.h)
        e.dirty = true
    }

    override fun measureChildWithMargins(child: View, parentWidthMeasureSpec: Int, widthUsed: Int, parentHeightMeasureSpec: Int, heightUsed: Int) {
        val sizing = byView[child]?.sizing
        if (sizing?.wraps == true) sizing.measure()
        else super.measureChildWithMargins(child, parentWidthMeasureSpec, widthUsed, parentHeightMeasureSpec, heightUsed)
    }

    /**
     * A row's WebView or module view exists while the row is near the view, as a RecyclerView's holder is bound when
     * it scrolls near (lazy=0: for every row the stream keeps, which is several screens of them; a MapLibre map is
     * ~110 MB on a Pixel 10 Pro XL, and a feed of maps kept fifteen). Elsewhere the element is its node with no
     * drawing. Set by the reader once it tells where the rows are ([near]); an element outside a row always has
     * its view.
     */
    var lazy = false
    /** What a parked element holds for a view: never attached, never drawn. */
    private val standIn = View(context)
    private var keepRows: Set<Int> = emptySet()
    private var waiting = 0
    private var held = 0
    val nearing: Boolean get() = waiting > 0 || held > 0

    /**
     * Where the rows are: [show] within the margin that gives a row's element its view, [keep] within the wider one
     * that lets it keep one, [known] every row the reader placed, and [seen] the visible rows.
     * A nested list keeps its view until one of its rows has been placed. Freed views go to arriving elements first.
     */
    fun near(show: Set<Int>, keep: Set<Int>, known: Set<Int>, seen: Set<Int> = show) {
        keepRows = keep
        for (e in elements.values) if (!e.placed && e.rows.any { known.contains(it) }) e.placed = true
        if (held > 0) for (e in elements.values) {
            if (far(e, keep)) park(e)
            else if (e.kind == 2 && !e.parked && e.rows.isNotEmpty()) lifecycle.painted(e.view)
        }
        if (waiting > 0) lend(show, seen)
        // A video plays while a row of its is in the view, as a list's player plays the row on screen: a row near
        // but out of view is prepared and paused on its first frame.
        if (lazyVideo) for (e in elements.values) if (e.kind == 0 && !e.parked) {
            play(e, !e.hidden && (!e.placed || e.rows.contains(0) || e.rows.any { seen.contains(it) }))
        }
        // A page runs (its animations, its timers' drawing) while a row of its is in the view, and from when it is
        // made until then, so it loads and paints ahead; once its row has left the view it is paused, as a page in
        // a list is not drawn while its holder is off screen.
        if (webPause) for (e in elements.values) if (e.kind == 1 && !e.parked) {
            val inView = !e.placed || e.rows.contains(0) || e.rows.any { seen.contains(it) }
            if (inView == e.inView) continue
            e.inView = inView
            if (inView) { if (e.paused) { (e.view as WebView).onResume(); e.paused = false } }
            else { (e.view as WebView).onPause(); e.paused = true }
        }
    }

    /** webpause=0: a page runs for as long as its row has its view, to compare. */
    private val webPause = (context as? android.app.Activity)?.intent?.getStringExtra("webpause") != "0"

    private fun lend(show: Set<Int>, seen: Set<Int>) {
        var any = false
        for (e in elements.values) {
            if (!e.parked || !(!e.placed || e.rows.any { show.contains(it) })) continue
            // None kept to lend: one still held by a row that has left [show] (kept only against coming back) is
            // lent on, before another is made.
            val none = when (e.kind) {
                0 -> e.audio || videoPool.isEmpty()
                1 -> readyWeb() < 0
                else -> pool[e.module]?.isEmpty() != false
            }
            if (none) {
                // Then one held by a row near but out of view (behind, or ahead of this one): a view is made only
                // when every other is in view, or this row is. Otherwise this one waits for the next call. (A
                // window that leads names rows a viewport ahead while the last still has its view half a viewport
                // behind: two maps for map rows two viewports apart, 110 MB each, and both kept after.)
                val other = { o: Element ->
                    o !== e && !o.parked && o.kind == e.kind && o.audio == e.audio && o.module == e.module &&
                        o.placed && !o.rows.contains(0) && !boxless(o) && players[o.view]?.backgroundPlayback != true
                }
                val lend = elements.values.firstOrNull { o -> o.kind == e.kind && o.audio == e.audio && o.module == e.module && far(o, show) }
                    ?: elements.values.firstOrNull { o -> other(o) && o.rows.none { seen.contains(it) } }
                if (lend != null) park(lend)
                else if (e.placed && e.rows.none { seen.contains(it) } && elements.values.any(other)) continue
            }
            unpark(e); any = true
        }
        if (any) frame()
    }

    /** The reader cannot tell where rows are: every element has its view. */
    fun everywhere() {
        lazy = false
        for (e in elements.values) if (!e.parked) {
            if (e.kind == 0) play(e, !e.hidden)
            if (e.kind == 2 && e.rows.isNotEmpty()) lifecycle.painted(e.view)
        }
        if (waiting == 0) return
        for (e in elements.values) if (e.parked) { unpark(e); if (e.kind == 0) play(e, !e.hidden) }
        frame()
    }

    /** Whether [e] has a view of its own that none of its rows, all the reader's to place, is within [zone] to use. */
    private fun far(e: Element, zone: Set<Int>): Boolean =
        !e.parked && pooled(e) && e.placed && !e.rows.contains(0) && e.rows.none { zone.contains(it) } &&
            !boxless(e) && !(e.kind == 0 && players[e.view]?.engaged == true)

    private fun boxless(e: Element) = e.audio && (e.w <= 0 || e.h <= 0)

    /** The kinds whose views are kept and lent: a video's TextureView with its player, a WebView, a module's view. */
    private fun pooled(e: Element) = (e.kind == 0 && lazyVideo) || e.kind == 1 || e.kind == 2

    /** lazyvideo=0: a video row has a player of its own for as long as the stream keeps the row, playing whether
     * in view or not, to compare. */
    private val lazyVideo = (context as? android.app.Activity)?.intent?.getStringExtra("lazyvideo") != "0"
    /** A video's player by its view, and the source it was last given: a pair is kept and lent as one. */
    private val players = HashMap<View, VideoPlayer>()
    private val sources = HashMap<View, String>()
    private val audioLoans = HashMap<View, AudioLoan>()
    private val videoPool = ArrayList<View>()
    /** Said once: the plan has a `video` this APK links no player for (LLP 1042.001 D2). */
    private var noPlayerSaid = false

    internal fun stopPicture(target: MediaAllocation) {
        val element = elements[target.id] ?: return
        if (element.record?.allocation == target) players[element.view]?.stop()
    }

    internal fun floatPicture(target: MediaAllocation, host: VideoPictureInPicture) {
        val e = elements[target.id]
        val player = e?.view?.let(players::get)
        if (e == null || e.record?.allocation != target || e.parked || e.hidden || e.audio || player == null) {
            target.tell("pictureinpictureerror", "no loaded URL-backed video at this id", "")
            return
        }
        val hint = android.graphics.Rect(0, 0, e.w, e.h)
        val transform = android.graphics.Matrix()
        if (origins?.transform(e.node, transform) == true) {
            val bounds = player.pictureBounds ?: android.graphics.RectF(hint)
            if (!bounds.intersect(android.graphics.RectF(hint))) bounds.setEmpty()
            transform.mapRect(bounds)
            bounds.roundOut(hint)
            val location = IntArray(2)
            getLocationInWindow(location)
            hint.offset(location[0], location[1])
        } else hint.setEmpty()
        host.start(target, player, hint)
    }

    private fun play(e: Element, inView: Boolean) {
        e.inView = inView
        if (inView == e.playing) return
        e.playing = inView
        players[e.view]?.shown(inView)
    }

    private fun mediaFrame(e: Element) {
        if (!e.stale) return
        e.stale = false
        e.dirty = true
        if (refresh()) frame()
    }

    /** A new video view with its player, or a view that draws nothing where the APK links none. */
    private fun videoView(audio: Boolean): View {
        val made = videos ?: run {
            if (!noPlayerSaid) { noPlayerSaid = true; android.util.Log.w("exact", "video: this APK links no player; an APK built for a plan with a video links Media3's (LLP 1042.001 D2)") }
            return View(context)
        }
        AudioFocus.application = context.applicationContext
        val player = made(if (audio) context.applicationContext else context)
        players[player.view] = player
        return player.view
    }

    /** Keep the open loan's state in [e]'s record. */
    private fun keep(e: Element) {
        val player = players[e.view] ?: return
        if (e.started) player.snapshot()?.let { e.record?.resume = it }
    }

    /** The playing element outlives this reader. */
    private fun handoff(e: Element): Boolean {
        val loan = audioLoans[e.view] ?: return false
        if (!loan.player.backgroundPlayback) return false
        audioLoans.remove(e.view)
        players.remove(e.view)
        if (!e.audio) loan.player.backgroundSurface(null)
        BackgroundAudio.detach(loan, context.applicationContext)
        release(e, reuse = false, forget = false)
        return true
    }

    fun stopMedia(allowBackground: Boolean = true) {
        for (e in elements.values.toList()) if (e.kind == 0 && !e.parked) {
            if (allowBackground && (players[e.view]?.inPicture == true || handoff(e))) continue
            val player = players.remove(e.view) ?: continue
            if (e.started) { player.stop(); player.snapshot()?.let { e.record?.resume = it } }
            audioLoans.remove(e.view)?.close()
            player.release()
            e.started = false
        }
        for (v in videoPool) players.remove(v)?.release()
    }

    private fun park(e: Element) {
        e.browser?.end("the frame left the view")
        if (e.kind == 2) e.parkedState = lifecycle.saveBeforeFirstPlacement(e.view)
        byView.remove(e.view)
        retire(e)
        e.view = standIn
        e.inView = false; e.paused = false
        e.parked = true; waiting++
        e.props = ""
        e.node.discardDisplayList()
    }

    private fun unpark(e: Element) {
        val view = obtain(e.kind, JSONObject(e.wanted), e.id) ?: return
        if (view.parent == null) addView(view, LayoutParams(1, 1))
        e.view = view
        e.parked = false; waiting--
        if (pooled(e)) held++
        byView[view] = e
        if (e.kind == 2) { bindEvents(e, JSONObject(e.wanted)); e.parkedState = null }
        e.browser?.automation?.attach()
        if (e.w > 0 && e.h > 0 || e.kind == 2) place(e)
        // Its page is loaded afresh from `src`: what was asked of it meanwhile moved nothing.
        if (e.kind == 1) JSONObject(e.wanted).let { json ->
            for (op in FrameBrowser.unrun("${e.session}:${e.slot}:${e.generation}", json)) if (op.optString(1) != "postMessage") refuseCommand(e, op.optString(1), json, parked = true)
        }
        apply(e, e.wanted)
        if (e.dirty) record(e)
    }

    /** A row was freed: native nodes no row or retained layer draws go. */
    fun rowFreed(row: Int) {
        val gone = elements.values.filter {
            it.directRows.remove(row)
            for (rows in it.layers.values) rows.remove(row)
            it.rows.remove(row)
            it.directRows.isEmpty() && it.layers.isEmpty()
        }
        for (e in gone) releaseUnpainted(e)
    }

    /** The unrowed stream was replaced: drop its references to elements [seen] does not name. */
    fun unrowed(seen: Set<Int>) {
        val gone = elements.values.filter { it.rows.isEmpty() || it.directRows.contains(0) && !seen.contains(it.id) }
        for (e in gone) {
            e.directRows.remove(0); e.updateRows()
            if (e.directRows.isEmpty() && e.layers.isEmpty()) releaseUnpainted(e)
        }
    }
    private fun obtain(kind: Int, json: JSONObject, id: Int = 0): View? = when (kind) {
        5 -> hatched?.invoke(id, context)?.also {
            (context as? ExactActivity)?.prepareHostedView()
            (it.parent as? ViewGroup)?.removeView(it)
        }
        3 -> if (buffered && !refused) View(context) else TextureView(context).apply { isOpaque = false }
        0 -> {
            val loan = BackgroundAudio.take(MediaAllocation(id, json))
            if (loan == null && !json.optBoolean("audio")) videoPool.removeLastOrNull() ?: videoView(audio = false)
            else if (loan == null) videoView(audio = true)
            else loan.player.view.also { view ->
                if (!json.optBoolean("audio")) loan.player.backgroundSurface(context)
                players[view] = loan.player
                audioLoans[view] = loan
            }
        }
        // A partitioned frame's profile is set before its view does anything (`WebViewCompat.setProfile`): never a lent one.
        1 -> if (json.partition() != null) webView(Partitions.profile(json), partitioned = true)
        else readyWeb().takeIf { it >= 0 }?.let { webPool.removeAt(it) }
            ?.apply { visibility = View.VISIBLE; settings.javaScriptEnabled = true; onResume() } ?: webView()
        else -> {
            val name = json.optString("module")
            val module = modules[name]
            if (module == null) { android.util.Log.w("exact", "no native module $name"); null }
            else {
                (context as? ExactActivity)?.prepareHostedView()
                val key = "$name:$id:${json.optInt("slot")}:${json.optInt("generation")}"
                val borrowed = if (lifecycle.awaiting(key)) null else pool[name]?.removeLastOrNull()
                borrowed ?: module.create(context, moduleProps(json), id)
            }
        }
    }

    /** The automation of each iframe of this reader with this `id`: null for one without a kept partition. */
    internal fun automations(id: String?): List<FrameAutomation?> = elements.values
        .filter { it.kind == 1 && (id == null || JSONObject(it.wanted.ifEmpty { "{}" }).text("id") == id) }.map { it.browser?.automation }

    /** The profiles the frames shown now were made in ([Partitions.flush]). */
    fun profiles(): Set<String> = elements.values.mapNotNullTo(HashSet()) { it.profile }

    private fun readyWeb(): Int = webPool.indexOfLast { (it.webViewClient as FrameClient).readyToLend }

    private val frames = object : FrameHost {
        override val assets get() = this@Natives.assets
        override fun shows(view: WebView) = byView.containsKey(view)
        override fun pooled(view: WebView) = view in webPool
        override fun rendererGone(view: WebView, crashed: Boolean) = this@Natives.rendererGone(view, crashed)
        override fun browser(view: WebView) = byView[view]?.browser
        override fun messageTarget(view: WebView): FrameMessageTarget? {
            val e = byView[view]?.takeIf { !it.parked && elements[it.id] === it && it.view === view } ?: return null
            val binding = e.eventBinding
            val src = JSONObject(e.wanted.ifEmpty { "{}" }).text("src")
            return FrameMessageTarget(e.id, e.slot, e.generation, e.session, binding, src, e.partition != null, e.refusedFor != null) { text ->
                android.os.Handler(context.mainLooper).post {
                    if (elements[e.id] === e && e.eventBinding == binding && e.partition == null) {
                        Exact.frameMessage(e.id, e.slot, e.generation, e.session, text)
                    }
                }
            }
        }
        override fun mediaGrantTarget(view: WebView): FrameMediaGrantTarget? {
            val e = byView[view]?.takeIf { !it.parked && elements[it.id] === it && it.view === view } ?: return null
            val src = JSONObject(e.wanted.ifEmpty { "{}" }).text("src")
            return FrameMediaGrantTarget(context, src, e.partition != null, e.refusedFor != null, frameMediaGrants())
        }
        override fun loadOf(view: WebView): FrameLoadReport? {
            val e = byView[view] ?: return null
            val binding = e.eventBinding
            return object : FrameLoadReport {
                override fun current() = byView[view] === e
                // An accepted load belongs to the element even if its renderer has been replaced.
                override fun send() { android.os.Handler(context.mainLooper).post {
                    if (elements[e.id] === e && e.eventBinding == binding) Exact.frameLoaded(e.id, e.slot, e.generation, e.session)
                } }
            }
        }
    }

    /** A frame's view; a [partitioned] one, kept or refused, never has a page-world object ([FrameClient]). */
    private fun webView(profile: String? = null, partitioned: Boolean = profile != null): WebView = WebView(context).apply {
        Partitions.made = true
        profile?.let { Partitions.enter(this, it) }
        settings.javaScriptEnabled = true
        // A page's `localStorage` and `sessionStorage`, as a browser gives it; WebView's default has none.
        settings.domStorageEnabled = true
        // A pinch zooms the page as Chrome and WebKit let it, unless its viewport forbids; with no on-screen buttons.
        settings.builtInZoomControls = true
        settings.displayZoomControls = false
        val hasNavigationListener = WebViewFeature.isFeatureSupported(WebViewFeature.NAVIGATION_LISTENER)
        val client = FrameClient(this, hasNavigationListener, frames, partitioned)
        webViewClient = client
        webChromeClient = FrameBridge.chromeClient(this, frames, partitioned)
        if (hasNavigationListener) {
            // Take the navigation identity before a new src can supersede a recovery request.
            WebViewCompat.addNavigationListener(this, { it.run() }, client)
        }
        isVerticalScrollBarEnabled = false; isHorizontalScrollBarEnabled = false
        overScrollMode = View.OVER_SCROLL_NEVER
        // exact2 keeps the frame above a keyboard its page raises.
        setOnFocusChangeListener { web, focused ->
            val e = if (focused) byView[web]?.takeIf { elements[it.id] === it && it.view === web } else focusedFrame
            if (e != null) frameFocused(e, focused)
        }
        setBackgroundColor(Color.WHITE)
    }

    /**
     * [web]'s renderer ended: it crashed, or Android reclaimed it. The view cannot be used again, so it is destroyed
     * (https://developer.android.com/reference/android/webkit/WebViewClient#onRenderProcessGone(android.webkit.WebView,%20android.webkit.RenderProcessGoneDetail)).
     * A frame's page is loaded again from its `src` in a new view, with no event, as Apple's hosts re-serve a frame
     * whose content process ended (LLP 1020 D2). The app's WebViews share a renderer, so a pooled one is told too.
     */
    private fun rendererGone(web: WebView, crashed: Boolean) {
        removeView(web)
        val e = byView.remove(web)?.takeIf { elements[it.id] === it && it.view === web }
        webPool.remove(web)
        retiring?.invoke(web)
        if (e != null && e === focusedFrame) frameFocused(e, false)
        web.destroy()
        if (e == null) return
        android.util.Log.w("exact", "iframe ${e.id}: the page's renderer ${if (crashed) "crashed" else "was ended by Android"}; ${if (e.browser == null) "loading its src again" else "recovering it"}")
        val fresh = webView(e.profile, partitioned = e.partition != null)
        val client = fresh.webViewClient as FrameClient
        client.recoveryPending = e.browser == null
        addView(fresh, LayoutParams(1, 1))
        e.view = fresh
        byView[fresh] = e
        if (e.paused) fresh.onPause()
        if (e.w > 0 && e.h > 0) place(e)
        if (refresh()) frame()
        e.browser?.let { return it.crashed() }
        // Loaded after every view of the renderer has been told and outside WebView's report of its end. A new
        // `src`, a park or a release in between takes the frame instead.
        android.os.Handler(context.mainLooper).post {
            if (byView[fresh] === e && client.recoveryPending) {
                showFrame(e, JSONObject(e.props), silently = true)
                if (refresh()) frame()
            }
        }
    }

    private fun create(id: Int, kind: Int, json: JSONObject, audio: Boolean): Element? {
        val view = obtain(kind, json, id) ?: return null
        val initialSize = if (audio) 0 else 1
        if (view.parent == null) addView(view, LayoutParams(initialSize, initialSize))
        val e = Element(id, kind, view, RenderNode("exact native"), audio)
        if (pooled(e)) held++
        if (kind == 3) { if (view is TextureView) listen(e, view) else e.buffers = true; frameRate(e) }
        return e
    }

    private fun finishRedraws(e: Element) {
        val done = e.redraws.toList(); e.redraws.clear()
        done.forEach { it.run() }
    }

    private fun presentation(e: Element, surface: Boolean) {
        if ((e.view is SurfaceView) == surface || e.copying) return
        if (surface) {
            // Start on buffers, retaining one image until the window's first present.
            if (!e.presentation.canAttach(e.last != null)) return
            replacePresentation(e, true)
            return
        }
        if (e.view !is SurfaceView || !e.snapshotReady) return
        replacePresentation(e, false)
    }

    /** Keep the current composition until its visible surface has been copied.
     * The caller then ingests the new composition and saved image together. */
    internal fun prepare(stream: java.nio.IntBuffer, structure: Structure, resume: () -> Unit): Boolean {
        if (stream.limit() == 0 || stream.get(0) == 22 || elements.values.none { it.view is SurfaceView }) return true
        val direct = HashSet<Int>()
        var i = 0
        while (i < stream.limit()) {
            if (stream.get(i) == 28 && stream.get(i + 2) and 256 != 0) direct.add(stream.get(i + 1))
            i = structure.end(stream, i)
        }
        val e = elements.values.firstOrNull {
            it.view is SurfaceView && !direct.contains(it.id) && !it.snapshotReady
        } ?: return true
        if (!e.copying) copy(e) { resume() }
        return false
    }

    private fun copy(e: Element, done: () -> Unit) {
        val view = e.view as? SurfaceView ?: return
        val bitmap = android.graphics.Bitmap.createBitmap(e.w.coerceAtLeast(1), e.h.coerceAtLeast(1), android.graphics.Bitmap.Config.ARGB_8888)
        e.copying = true
        val copied: (Int) -> Unit = { result ->
            e.copying = false
            if (elements[e.id] === e && e.view === view) {
                if (result == android.view.PixelCopy.SUCCESS) e.last = bitmap else {
                    bitmap.recycle()
                    e.last = null
                    android.util.Log.w("exact", "canvas ${e.id} snapshot failed: $result; waiting for a fresh buffer")
                }
                e.snapshotReady = true
            } else bitmap.recycle()
            done()
        }
        try { android.view.PixelCopy.request(view, bitmap, copied, handler) }
        catch (_: IllegalArgumentException) { copied(android.view.PixelCopy.ERROR_SOURCE_INVALID) }
    }

    private fun replacePresentation(e: Element, surface: Boolean) {
        if (e.buffers) { detachBuffers(e) } else unwindow(e)
        finishRedraws(e)
        e.presentation.clear()
        e.snapshotReady = false
        e.wrapped.clear(); e.asked = 0L; e.drawn = -1L
        byView.remove(e.view); removeView(e.view)
        val view = if (surface) SurfaceView(context) else obtain(3, JSONObject())!!
        e.view = view; e.buffers = !surface && view !is TextureView
        byView[view] = e
        if (view is SurfaceView) view.holder.addCallback(object : SurfaceHolder.Callback2 {
            override fun surfaceCreated(holder: SurfaceHolder) {}
            override fun surfaceChanged(holder: SurfaceHolder, format: Int, w: Int, h: Int) {
                if (e.view !== view) return
                unwindow(e)
                e.presentation.attach()
                e.surface = holder.surface
                HostFacts.attached(view)
                Exact.attachSurface(e.id, holder.surface, w, h) { e.window = it }
                frameRate(e)
                e.dirty = true
                if (refresh()) frame()
                poll()
            }
            override fun surfaceRedrawNeeded(holder: SurfaceHolder) { poll() }
            override fun surfaceRedrawNeededAsync(holder: SurfaceHolder, drawingFinished: Runnable) {
                if (e.view !== view || e.presentation.ready) drawingFinished.run()
                else { e.redraws.add(drawingFinished); poll() }
            }
            override fun surfaceDestroyed(holder: SurfaceHolder) {
                if (e.view === view) {
                    unwindow(e); e.presentation.clear()
                    e.dirty = true; finishRedraws(e)
                    if (refresh()) frame()
                }
            }
        }) else if (view is TextureView) listen(e, view)
        addView(view, LayoutParams(1, 1))
        frameRate(e)
        if (e.w > 0 && e.h > 0) { place(e); askBuffers(e); record(e) }
        invalidate(); poll()
    }

    private fun bindEvents(e: Element, props: JSONObject) {
        val binding = ++e.eventBinding
        val module = modules[e.module] ?: return
        val allocation = ModuleBinding(e.id, e.slot, e.generation, e.session)
        e.sizing = allocation.bind(e.view, module, props.optBoolean("hasPreferred")) { !e.parked && e.eventBinding == binding }
        e.sizing?.offer(props)
        lifecycle.made(e.view, "${e.module}:${e.id}:${e.slot}:${e.generation}", module)
    }

    /** The frame whose view holds the window's focus, as exact2 was last told. */
    private var focusedFrame: Element? = null

    private fun frameFocused(e: Element, focused: Boolean) {
        if (!focused && focusedFrame !== e) return
        focusedFrame = e.takeIf { focused }
        Exact.frameFocused(e.id, e.slot, e.generation, e.session, focused)
    }

    /** The module view or frame the engine's hit names, while that allocation of that session is still mounted and
     * enabled when its reply arrives. */
    fun taker(id: Int, slot: Int, generation: Int, session: Long): View? {
        // A media element with a controller takes its gestures as a module's view does (LLP 1042.001 D4).
        val e = elements[id]?.takeIf {
            ((it.kind == 1 && it.refusedFor == null) || it.kind == 2 || (it.kind == 0 && players[it.view]?.lendable == false)) &&
                !it.parked && it.slot == slot && it.generation == generation && it.session == session
        } ?: return null
        return e.view.takeIf { !e.disabled && it.isEnabled }
    }

    /** Drag axes declared by the module that owns [view], while it is mounted and enabled (LLP 1133.008 D8 item 6). */
    internal fun dragAxes(view: View): Int {
        val e = byView[view]?.takeIf { !it.parked && !it.disabled && view.isEnabled } ?: return 0
        return e.module?.let(modules::get)?.dragAxes(view) ?: 0
    }

    internal var retiring: ((View) -> Unit)? = null

    /** [e]'s page, or the `about:blank` of a frame [Partitions] refuses, loaded silently as Apple's is. */
    private fun showFrame(e: Element, props: JSONObject, silently: Boolean = false) {
        if (Partitions.refusal(props) == null) return loadFrame(e, props.text("src"), silently)
        val web = e.view as WebView
        (web.webViewClient as FrameClient).requestLoad(silently = true)
        web.settings.allowFileAccess = false
        web.loadUrl("about:blank")
    }

    /** A refused frame's `navigateerror`, once for each partition and `src` it is refused with, parked or not. */
    private fun refuseFrame(e: Element, props: JSONObject) {
        val refused = Partitions.refusal(props)
        val key = refused?.let { props.text("src") }
        if (key == e.refusedFor) return
        e.refusedFor = key
        if (refused == null) return
        android.util.Log.w("exact", "iframe ${e.id}: ${refused.second}")
        val record = refusalRecord(refused.first, refused.second, partitioned = Partitions.kept)
        android.os.Handler(context.mainLooper).post {
            if (elements[e.id] === e && e.refusedFor == key) Exact.frameEvent(e.id, e.slot, e.generation, e.session, "navigateerror", record)
        }
    }

    /** A kept partitioned frame's reporter. Its events go to the frame's allocation, which exact2 checks, so an
     * element let go for a new partition still ends its navigation in flight. */
    private fun browser(e: Element) = FrameBrowser({ (e.view as? WebView)?.takeIf { !e.parked } }, { JSONObject(e.wanted).text("src") }, { JSONObject(e.wanted).text("id") },
        { url -> if (!e.parked) loadFrame(e, url) }, { event, record -> android.os.Handler(context.mainLooper).post {
            Exact.frameEvent(e.id, e.slot, e.generation, e.session, event, record)
        } })

    /** A command to a frame [Partitions] refuses, or one given while the frame had no view: its `navigateerror`. */
    private fun refuseCommand(e: Element, name: String, props: JSONObject, parked: Boolean = false) {
        val why = if (parked) "the frame was out of view, with no page to move" else Partitions.refusal(props)?.second ?: "the frame has no partition"
        val record = refusalRecord(if (parked) "InvalidStateError" else "NotSupportedError", "$name: $why", partitioned = Partitions.kept)
        android.os.Handler(context.mainLooper).post {
            if (elements[e.id] === e) Exact.frameEvent(e.id, e.slot, e.generation, e.session, "navigateerror", record)
        }
    }

    private fun loadFrame(e: Element, src: String, silently: Boolean = false) {
        val web = e.view as WebView
        val source = Sources.frame(src, assets)
        val client = web.webViewClient as FrameClient
        client.requestLoad(silently)
        fun load(url: String) = web.loadUrl(url, Sources.frameHeaders(url))
        // A remote page or the error page reads no file; a pooled view may have shown a local one.
        web.settings.allowFileAccess = source is Source.Local
        when (source) {
            is Source.Remote -> load(source.url)
            is Source.Local -> load(Uri.fromFile(source.file).toString() + source.suffix)
            is Source.Refused -> {
                android.util.Log.w("exact", "iframe ${e.id}: ${source.why}")
                web.loadDataWithBaseURL(null, Sources.errorPage(source.why), "text/html", "utf-8", null)
            }
        }
    }

    private fun apply(e: Element, props: String) {
        val old = e.props.takeIf { it.isNotEmpty() }?.let { JSONObject(it) }
        val json = JSONObject(props)
        e.props = props
        when (e.kind) {
            0 -> {
                val view = e.view
                val p = players[view] ?: return
                val src = json.optString("src")
                val record = e.record ?: MediaRecords.of(MediaAllocation(e.id, json)).also { e.record = it }
                val previous = audioLoans[view]
                val from = if (e.started || previous != null) null else record.resume
                if (!e.started) {
                    val loan = previous ?: AudioLoan(record, p).also { audioLoans[view] = it; p.bind(it) }
                    loan.redraw = { mediaFrame(e) }
                    loan.recheckRetention = { if (lazy && far(e, keepRows)) park(e) }
                }
                // A lent view holds the last source's frame until this one's first.
                if (sources.containsKey(view) && sources[view] != src) e.stale = true
                sources[view] = src
                resolveMediaSource(json, assets)
                p.update(json, e.w, e.h, from)
                e.started = true
                // exact2's focus left the controller: the reader's view takes the window's focus back (D4).
                if (!json.optBoolean("focused") && view.hasFocus()) reader?.requestFocus()
                // Until the reader says where its row is, a lazy video waits to be seen ([near] shows it).
                val shown = !e.hidden && (e.inView || !lazyVideo || !lazy || e.rows.contains(0))
                if (shown != e.playing) { e.playing = shown; p.shown(shown) }
            }
            1 -> {
                if (old?.text("src") != json.text("src")) { e.browser?.cancelRecovery(); showFrame(e, json) }
                for (op in FrameBrowser.unrun("${e.session}:${e.slot}:${e.generation}", json)) {
                    if (op.optString(1) == "postMessage") {
                        if (e.partition == null) ((e.view as? WebView)?.webViewClient as? FrameClient)?.postMessage(op.optString(2))
                    } else e.browser?.command(op) ?: refuseCommand(e, op.optString(1), json)
                }
            }
            5 -> if (old != null && old.optInt("gen") != json.optInt("gen")) {
                val view = obtain(5, json, e.id) ?: return
                byView.remove(e.view); removeView(e.view)
                e.view = view
                if (view.parent == null) addView(view, LayoutParams(1, 1))
                byView[view] = e
                if (e.w > 0 && e.h > 0) place(e)
            }
            else -> {
                val changedOffer = e.sizing?.offer(json) == true
                if (old == null || old.optString("props") != json.optString("props") || old.optBoolean("disabled") != e.disabled)
                    modules[e.module]?.update(e.view, moduleProps(json))
                bounds.bind(e.view)
                // At an unchanged size a module must still lay out a new scale type before its view is recorded.
                if (changedOffer || e.view.isLayoutRequested && (e.sizing?.wraps == true || e.w > 0 && e.h > 0)) place(e)
            }
        }
        e.dirty = true
    }

    /** A GPU canvas's TextureView has a surface (again, or at a new size): the host presents into it. */
    private fun window(e: Element, st: android.graphics.SurfaceTexture, w: Int, h: Int) {
        unwindow(e)
        st.setDefaultBufferSize(w, h)
        val surface = android.view.Surface(st)
        e.presentation.attach()
        e.surface = surface
        // Not waited for: exact2's thread may be busy (the GPU module's first frame, right after the first content),
        // and the main thread would wait out that work in its first draw.
        HostFacts.attached(e.view)
        Exact.attachSurface(e.id, surface, w, h) { e.window = it }
        frameRate(e)
        poll()
    }

    /** The frame rates GPU canvases ask for ([Native.frameRates]: view and rate pairs, 0 for the display's): a
     * canvas with a window of its own votes on its surface (Android 11 and later); one drawn in the reader's window
     * votes on its view (Android 15 and later, [votes]). These are platform hints; the module still paces its cap
     * (LLP 1009). */
    fun frameRates(rates: IntArray) {
        for (k in 0 until rates.size / 2) {
            val e = elements[rates[2 * k]] ?: continue
            frameRate(e, rates[2 * k + 1].toFloat())
        }
    }

    /** A canvas given a view or a window asks for the rate last told for it, if any. */
    private fun frameRate(e: Element) {
        val fps = Exact.owner?.frameRates?.of(e.id) ?: 0
        if (fps > 0) frameRate(e, fps.toFloat())
    }

    private fun frameRate(e: Element, fps: Float) {
        val surface = e.surface
        if (e.view is SurfaceView && surface != null && surface.isValid && android.os.Build.VERSION.SDK_INT >= 30) {
            try {
                // AOSP's RefreshRateSelector suppresses touch boost for Default votes. FIXED_SOURCE permits a
                // higher multiple on touch; a canvas cap asks to keep its rate during interaction (#574).
                surface.setFrameRate(fps, android.view.Surface.FRAME_RATE_COMPATIBILITY_DEFAULT)
            } catch (x: IllegalArgumentException) {}
        } else if (android.os.Build.VERSION.SDK_INT >= 35) {
            e.view.requestedFrameRate = if (fps > 0f) fps else android.view.View.REQUESTED_FRAME_RATE_CATEGORY_DEFAULT
        }
    }

    private fun detachBuffers(e: Element) {
        if (e.asked == 0L) return
        HostFacts.detached(e.view)
        Exact.detachBuffers(e.id)
        e.asked = 0L
    }

    private fun unwindow(e: Element) {
        if (e.surface != null) HostFacts.detached(e.view)
        // Waited for: after the attach posted before it, and before the surface goes.
        if (e.surface != null) Exact.detachSurface(e.id) { e.window.also { e.window = 0L } }
        if (e.view !is SurfaceView) e.surface?.release()
        e.surface = null
    }

    /** A row can leave the stream while its audio element is still mounted. */
    private fun releaseUnpainted(e: Element) {
        if (!e.audio || !handoff(e)) release(e)
    }

    private fun release(e: Element, reuse: Boolean = true, forget: Boolean = true) {
        elements.remove(e.id)
        if (frameElements.remove(e) && frameElements.isEmpty()) origins?.tracksFrames = false
        e.browser?.close()
        nodes = null
        // The node is gone; a reader made again keeps the records of the nodes it will make again (LLP 1042.001 D1).
        if (e.kind == 0 && forget) MediaRecords.forget(e.id)
        if (e.parked) {
            if (forget) e.parkedState?.let(lifecycle::forget)
            waiting--; e.node.discardDisplayList(); return
        }
        byView.remove(e.view)
        if (e.kind == 3) { if (e.buffers) { detachBuffers(e); e.wrapped.clear() } else unwindow(e) }
        retire(e, reuse)
        e.node.discardDisplayList()
    }

    private fun retire(e: Element, reuse: Boolean = true) {
        if (e.kind == 1 || e.kind == 2) retiring?.invoke(e.view)
        if (e === focusedFrame) frameFocused(e, false)
        e.sizing?.retire(); e.sizing = null
        e.eventBinding++
        if (pooled(e)) held--
        val module = e.module?.let { modules[it] }
        if (e.kind == 0) {
            (context as? ExactActivity)?.picture?.removed(e.record?.allocation)
            val player = players[e.view]
            // Out of view: the off-screen rule pauses it first, so the record says it resumes when seen (D1).
            if (player != null && e.started) { player.shown(false); player.stop(); keep(e) }
            audioLoans.remove(e.view)?.close()
            if (reuse && !e.audio && player != null && player.lendable && lazyVideo && videoPool.size < VIDEO_POOL) {
                // Kept with its player, paused: the next video row's, prepared again only for another source.
                videoPool.add(e.view)
            } else {
                players.remove(e.view)?.release()
                sources.remove(e.view)
                removeView(e.view)
            }
            e.playing = false; e.inView = false; e.stale = false; e.started = false
        } else if (e.kind == 2 && module != null && (pool[e.module!!]?.size ?: 0) < modulePool && module.reset(e.view)) {
            lifecycle.unbind(e.view)
            pool.getOrPut(e.module!!) { ArrayList() }.add(e.view)
        } else if (e.kind == 1 && e.partition == null && reuse && webPool.size < WEB_POOL && webs) {
            val web = e.view as WebView
            webPool.add(web)
            web.visibility = View.INVISIBLE
            web.apply {
                // onPause alone keeps JavaScript running; a lent view must hold no active guest.
                val cleanup = (webViewClient as FrameClient).beginCleanup()
                stopLoading()
                settings.javaScriptEnabled = false
                settings.allowFileAccess = false
                loadUrl(cleanup)
                onPause()
            }
        } else {
            lifecycle.destroyed(e.view)
            module?.destroy(e.view)
            removeView(e.view)
            (e.view as? WebView)?.destroy()
        }
    }

    /** The first paint on this reader names the live allocations again. [unrowed] retires any it omits. */
    internal fun takeModuleViews(from: Natives) {
        for (e in from.elements.values.filter { it.kind == 2 && !it.parked }) {
            from.retiring?.invoke(e.view)
            from.elements.remove(e.id)
            from.byView.remove(e.view)
            from.held--
            e.rows.clear()
            e.directRows.clear()
            e.layers.clear()
            e.placed = false
            e.dirty = true
            e.node.discardDisplayList()
            lifecycle.awaitPaint(e.view)
            elements[e.id] = e
            byView[e.view] = e
            held++
            // Both layers share the window. A parent change within this frame keeps the subtree's window
            // attachment, including nested compositions and the focused descendant.
            e.view.dispatchStartTemporaryDetach()
            if (e.view.hasFocus()) from.clearChildFocus(e.view)
            from.detachViewFromParent(e.view)
            attachViewToParent(e.view, -1, e.view.layoutParams)
            e.view.dispatchFinishTemporaryDetach()
        }
        from.nodes = null
    }

    fun destroyAll(keepPlayback: Boolean = false) {
        for (e in elements.values.toList()) {
            if (keepPlayback && handoff(e)) continue
            release(e, reuse = false, forget = false)
        }
        layerElements.clear()
        for (w in webPool) { removeView(w); w.destroy() }
        webPool.clear()
        for (v in videoPool) { players.remove(v)?.release(); removeView(v) }
        videoPool.clear(); sources.keys.retainAll(players.keys)
        for ((name, views) in pool) for (v in views) { lifecycle.destroyed(v); modules[name]?.destroy(v); removeView(v) }
        pool.clear()
    }
}

/** A module's views kept for reuse: what a row leaving lends the row arriving. A kept view holds all a shown one does
 * (a MapLibre map ~135 MB on a Pixel 10 Pro XL), so a feed of them must not keep one for every row that ever left. */
private const val MODULE_POOL = 2
/** How long `ViewRootImpl` keeps a voted frame rate after the last vote for it (`FRAME_RATE_SETTING_REEVALUATE_TIME`,
 * Android 15 and 16). */
private const val VOTE_HOLD_MS = 100

/** Video views kept with their players for reuse: the one a row leaving lends the row arriving, and one more for
 * two video rows near at once (a Media3 player holds a decoder and its threads; making one costs ~40 ms here). */
private const val VIDEO_POOL = 2

/** WebViews kept for reuse: a screen and a half of webview rows. */
private const val WEB_POOL = 3
