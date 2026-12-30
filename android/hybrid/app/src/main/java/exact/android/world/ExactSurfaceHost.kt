package exact.android

import android.animation.ValueAnimator
import android.app.Activity
import android.graphics.Canvas
import android.graphics.Rect
import android.os.Build
import android.os.SystemClock
import android.util.Log
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.TextureView
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.FrameLayout
import dev.exact.shell.ExactAppSurface
import dev.exact.shell.ExactWorldSurface
import org.json.JSONObject
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToInt

/** A mounted canvas that names a surface. */
internal class ShownSurface(val node: Int, val generation: Int, val name: String, val args: ByteArray, val pans: Int = 0) {
    /** Whether a shader of `@exact/shader` draws it. */
    val isShader = name.startsWith("@exact/shader:")

    fun isSame(other: ShownSurface): Boolean = node == other.node && generation == other.generation

    companion object {
        fun read(rows: ByteArray): List<ShownSurface> {
            val buffer = ByteBuffer.wrap(rows).order(ByteOrder.LITTLE_ENDIAN)
            fun field() = ByteArray(buffer.int).also(buffer::get)
            val shown = ArrayList<ShownSurface>()
            while (buffer.hasRemaining()) {
                shown.add(ShownSurface(buffer.int, buffer.int, String(field(), Charsets.UTF_8), field(), buffer.int))
            }
            return shown
        }
    }
}

internal const val APP_SURFACES = true

/** What a canvas of `@exact/shader` asks of its view (LLP 1181). The library's shader reads the rest. */
internal class ShaderView(args: ByteArray) {
    var renderScale: Float? = null
    var premultiplied = false

    init {
        val buffer = ByteBuffer.wrap(args).order(ByteOrder.LITTLE_ENDIAN)
        fun field() = ByteArray(buffer.int).also(buffer::get)
        while (buffer.hasRemaining()) {
            val name = String(field(), Charsets.UTF_8)
            val kind = String(field(), Charsets.UTF_8)
            val value = field()
            if (name == "alphaMode") premultiplied = String(value, Charsets.UTF_8) == "premultiplied"
            if (name != "renderScale" || kind != "number") continue
            // The shader reports a scale that is out of range, and the last good one stays.
            // A surface has at most 8192 pixels on a side, so a smaller scale draws one pixel too.
            renderScale = ByteBuffer.wrap(value).order(ByteOrder.LITTLE_ENDIAN).double
                .takeIf { it > 0.0 && it <= 1.0 }?.toFloat()?.coerceAtLeast(1f / 8192)
        }
    }
}

open class CanvasOwner : MotionOwner() {
    internal var shownSurfaces: List<ShownSurface> = emptyList()
    internal fun isSurface(node: SceneNode) =
        shownSurfaces.any { it.node == node.id && it.generation == node.generation }
}

abstract class SurfaceCanvas(context: android.content.Context) : SurfaceKeyboard(context) {
    internal val surfaces = ArrayList<CanvasSurface>(4)

    internal fun changeSurface(view: CanvasSurface, add: Boolean) {
        if (add) surfaces.add(view) else surfaces.remove(view)
        view.dirty()
        invalidate()
    }

    override fun onFocusChanged(gained: Boolean, direction: Int, from: Rect?) {
        super.onFocusChanged(gained, direction, from)
        if (!gained) for (view in surfaces) view.input.releaseKeys()
        if (SURFACE_KEYBOARD && !gained) finishSurfacePress()
    }

    internal fun cancelSurfaces() {
        for (view in surfaces) view.input.cancel()
        if (SURFACE_KEYBOARD) finishSurfacePress()
    }

    internal fun recheckSurfaces() {
        for (view in surfaces) view.input.recheck()
    }

    override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_SCROLL -> if (surfaces.any { it.input.wheel(event) }) return true
            MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE, MotionEvent.ACTION_HOVER_EXIT ->
                if (event.isFromSource(InputDevice.SOURCE_MOUSE) || event.isFromSource(InputDevice.SOURCE_STYLUS)) {
                    // The previous pane must hear the exit even if the new pane comes first.
                    val over = surfaces.count { it.input.hover(event) } > 0
                    return super.dispatchGenericMotionEvent(event) || over
                }
        }
        return super.dispatchGenericMotionEvent(event)
    }

    override fun draw(canvas: Canvas) {
        for (view in surfaces) view.beginFrame()
        super.draw(canvas)
        // A culled node still owns its swapchain. Consume pending buffers so Vulkan can present again.
        for (current in surfaces) {
            if (current.painted || current.texture.width == 0 || !canvas.isHardwareAccelerated) continue
            val save = canvas.save()
            canvas.clipRect(0f, 0f, 0f, 0f)
            current.texture.draw(canvas)
            canvas.restoreToCount(save)
        }
        if (canvas.isHardwareAccelerated) for (view in surfaces) view.onShown(view.painted)
    }

    private fun surfaceOf(node: SceneNode) = surfaces.find { it.matches(node) }

    internal fun hasSurface(node: SceneNode) = surfaceOf(node) != null

    internal fun describeSurface(node: SceneNode, info: AccessibilityNodeInfo) {
        val value = surfaceOf(node)?.description ?: return
        info.liveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        if (value.isEmpty()) return
        info.text = value
        // TalkBack reads a description in place of the text.
        info.contentDescription?.let { info.contentDescription = "$it, $value" }
    }

    internal fun hasSurfaceDescendant(id: Int) = surfaces.any { id in it.ancestors }

    internal fun drawSurface(node: SceneNode, canvas: Canvas, width: Float, height: Float, corners: android.graphics.Path?) {
        val view = surfaceOf(node) ?: return
        canvas.drawPageTexture(corners) { view.draw(canvas, width, height) }
    }
}

/** Keep the producer attached even while its node is outside the page. */
internal class CanvasSurface(
    private val row: ShownSurface,
    texture: TextureView,
    private val page: ExactCanvasView,
    private val listener: ExactWorldSurface.Listener,
) : TextureHolder(texture, page) {
    lateinit var input: SurfaceInput
    val ancestors = HashSet<Int>()
    var painted = false

    /** Hears after each draw of the page whether it drew this surface. */
    var onShown: (Boolean) -> Unit = {}

    fun beginFrame() {
        painted = false
        ancestors.clear()
        page.scene.markAncestors(row.node, ancestors)
    }

    var ready = false
        set(value) {
            field = value
            dirty()
            page.invalidate()
        }

    // A cached row would otherwise replay the previous frame without updating the texture.
    fun dirty() = page.scene.markEnclosingRowDirty(row.node)

    override fun onDescendantInvalidated(child: View, target: View) {
        dirty()
        super.onDescendantInvalidated(child, target)
    }

    var description = ""
        private set

    fun describe(text: String) {
        if (description == text) return
        description = text
        val ax = page.ax
        if (ax.isSurfaceExposed() && row.node in ax.exposedVirtualIds() &&
            page.scene.nodes[row.node]?.let(::matches) == true
        ) {
            ax.sendVirtual(row.node, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED) {
                it.contentChangeTypes = AccessibilityEvent.CONTENT_CHANGE_TYPE_TEXT
            }
        }
    }

    fun matches(node: SceneNode) = node.id == row.node && node.generation == row.generation

    // The page supplies the animated size when it paints this node.
    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {}

    fun draw(canvas: Canvas, width: Float, height: Float) {
        if (!canvas.isHardwareAccelerated || width <= 0f || height <= 0f) return
        // Scale the last buffer during keyboard motion. Resizing every frame can stall Vulkan.
        val moving = KEYBOARD_MOTION && page.scene.keyboardMotion.isMoving && texture.width > 0
        val w = if (moving) texture.width else width.roundToInt().coerceAtLeast(1)
        val h = if (moving) texture.height else height.roundToInt().coerceAtLeast(1)
        val limit = minOf(8192, canvas.maximumBitmapWidth, canvas.maximumBitmapHeight)
        if (w > limit || h > limit) {
            listener.onFailure("Surface is ${w}x$h pixels. Reduce each canvas dimension to $limit pixels or less.")
            return
        }
        if (texture.width != w || texture.height != h) texture.layout(0, 0, w, h)
        // The first draw creates the SurfaceTexture. Hide it until Vulkan presents.
        if (!ready) canvas.clipRect(0f, 0f, 0f, 0f)
        canvas.scale(width / w, height / h)
        painted = true
        texture.draw(canvas)
    }
}

/**
 * The host of an app whose own Rust types draw its canvases (LLP 1009), in place of the one that
 * holds a game.
 */
internal class ExactWorldHost {
    private class Mounted(val row: ShownSurface) {
        lateinit var surface: ExactAppSurface
        lateinit var view: CanvasSurface
        var ending = false
        private var running = false
        private var holds = false

        /** Whether the surface makes frames. */
        fun run(on: Boolean) {
            if (on == running) return
            running = on
            if (on) surface.onStart() else surface.onStop()
        }

        fun setArgs(args: ByteArray) {
            surface.setArgs(args)
            if (row.isShader) ShaderView(args).renderScale?.let(surface::setRenderScale)
        }

        /** Stops the time of a shader while the system removes animations. */
        fun followMotion() {
            val still = row.isShader && !ValueAnimator.areAnimatorsEnabled()
            if (still == holds) return
            if (surface.postMessage(if (still) "hold" else "run") == ExactWorldSurface.POST_ACCEPTED) holds = still
        }

        val reader = AccessibilityManager.AccessibilityStateChangeListener { surface.setReading(it) }

        /** Read and written on the owner thread. */
        val report = SurfaceReport(row)
    }

    /** Set on the main thread and read on both. */
    @Volatile private lateinit var activity: ExactActivity
    private lateinit var root: FrameLayout
    private lateinit var page: ExactCanvasView
    private lateinit var record: (String, String) -> Unit
    // Publish immutable snapshots to the owner thread. An ended generation retains only its report.
    @Volatile private var mounted = emptyList<Mounted>()
    @Volatile private var ended = emptyList<SurfaceReport>()
    private var started = false
    private var resumed = false
    private var focused = false
    private var destroyed = false

    fun attach(
        activity: Activity,
        rootLayout: FrameLayout,
        canvasView: ExactCanvasView,
        onRecord: (String, String) -> Unit,
        @Suppress("UNUSED_PARAMETER") onWake: () -> Unit = {},
    ) {
        root = rootLayout
        record = onRecord
        page = canvasView
        // Each surface hears where a touch starts, since a press on another one takes the keys from it.
        page.setOnTouchListener { _, event ->
            val taken = mounted.count { it.view.input.touch(event) } > 0
            if (SURFACE_KEYBOARD && (!taken || event.actionMasked == MotionEvent.ACTION_UP ||
                    event.actionMasked == MotionEvent.ACTION_CANCEL)) page.finishSurfacePress()
            taken
        }
        this.activity = activity as ExactActivity
        if (Build.VERSION.SDK_INT >= 33) ValueAnimator.registerDurationScaleChangeListener(motion)
        // The owner thread starts the page before the activity has its views.
        activity.owner.execute { activity.sessionHandle.takeIf { it != 0L }?.let(::turned) }
    }

    fun latestRecord(): String? = null

    // Before Android 13 a change is read when the activity starts or resumes.
    private val motion by lazy { ValueAnimator.DurationScaleChangeListener { followMotion() } }

    private fun followMotion() {
        for (current in mounted) current.followMotion()
    }

    /** What the page shows and sends, after each turn on the owner thread. */
    fun turned(session: Long) {
        if (!::activity.isInitialized) return
        SurfaceNative.takeShown(session)?.let { bytes ->
            val shown = ShownSurface.read(bytes)
            activity.postOwnerResult { show(shown) }
        }
        while (true) {
            val message = Native.takeSurfaceMessage(session) ?: break
            if (message.size != 2) {
                Log.e("Exact", "Expected a surface name and message from the session.")
                continue
            }
            val (name, text) = message
            activity.postOwnerResult { post(name, text) }
        }
        // The scene that this turn gave can have the canvas of a text that waits.
        for (current in mounted) retry(current.report)
        for (report in ended) retry(report)
    }

    private fun retry(report: SurfaceReport) {
        if (report.waits) activity.owner.execute { hear(report) }
    }

    private fun show(shown: List<ShownSurface>) {
        if (destroyed) return
        // Release outgoing panes before counting replacements from the same turn.
        for (current in mounted) {
            if (shown.none(current.row::isSame)) unmount(current)
        }
        ended = ended.filter { shown.any(it.row::isSame) }
        for (row in shown) {
            val current = mounted.find { it.row.isSame(row) }
            when {
                current != null -> current.setArgs(row.args)
                ended.any { it.row.isSame(row) } -> continue
                mounted.count { !it.ending } < 4 -> mount(row)
                else -> {
                    val report = SurfaceReport(row)
                    ended = ended + report
                    val why = "At most 4 app surfaces can be mounted at a time. Remove one before showing \"${row.name}\"."
                    if (row.isShader) fail(row, why)
                    activity.owner.execute {
                        report.failure = why
                        Log.e("Exact", "surface ${row.name}: $why")
                        hear(report)
                    }
                }
            }
        }
    }

    /** Gives `exactSurface` why a shader draws no more. The library publishes the state of one that does. */
    private fun fail(row: ShownSurface, why: String) =
        record(row.name, JSONObject().put("ready", false).put("error", why).toString())

    private fun mount(row: ShownSurface) {
        val next = Mounted(row)
        val hear = Runnable {
            activity.owner.execute {
                if (next !in mounted) return@execute
                next.surface.takeDescription()?.let { text ->
                    activity.postOwnerResult {
                        if (next in mounted) next.view.describe(text)
                    }
                }
                hear(next.report)
            }
        }
        val listener = object : ExactWorldSurface.Listener {
            /** The state of a shader that has shown no picture. */
            private var early: String? = null

            // The surface has shown its first picture.
            override fun onReady() {
                if (next !in mounted || next.ending) return
                next.view.ready = true
                early?.let { record(row.name, it) }
                early = null
            }

            override fun onFailure(message: String) {
                if (next !in mounted || next.ending) return
                next.ending = true
                if (row.isShader) fail(row, message)
                activity.owner.execute {
                    // Preserve unread messages before destroying their native queue.
                    val report = next.report
                    val pending = generateSequence(report.take).toCollection(ArrayDeque())
                    report.take = { pending.removeFirstOrNull() }
                    report.failure = message
                    // Size refusals come from draw. Detach on a later main-thread turn.
                    activity.postOwnerResult {
                        if (next !in mounted) return@postOwnerResult
                        ended = ended + report
                        unmount(next)
                    }
                    hear(report)
                }
            }

            override fun onRecord(json: String) {
                if (!row.isShader) {
                    if (next in mounted) record(row.name, json)
                    return
                }
                // The frame thread calls this, and the main thread hears of the first picture.
                activity.postOwnerResult {
                    if (next !in mounted || next.ending) return@postOwnerResult
                    if (next.view.ready) record(row.name, json) else early = json
                }
            }
        }
        next.report.take = { next.surface.takeMessage() }
        next.surface = ExactAppSurface(activity, row.name, listener, hear, SurfaceGlyphs(checkNotNull(page.primitives.measurer.fonts)))
        next.setArgs(row.args)
        next.followMotion()
        val texture = TextureView(activity)
        if (row.isShader) texture.isOpaque = !ShaderView(row.args).premultiplied
        texture.surfaceTextureListener = next.surface
        next.view = CanvasSurface(row, texture, page, listener)
        // An app's own type hides with the activity alone.
        if (row.isShader) next.view.onShown = { next.run(started && it) }
        mounted = mounted + next
        root.addView(next.view, 0, FrameLayout.LayoutParams(0, 0))
        next.view.input = SurfaceInput(page, row, next.surface)
        page.changeSurface(next.view, true)
        page.scene.shownSurfaces = mounted.map { it.row }.filter { !it.isShader }
        page.context.getSystemService(AccessibilityManager::class.java)?.let { manager ->
            manager.addAccessibilityStateChangeListener(next.reader)
            next.surface.setReading(manager.isEnabled)
        }
        hear.run()
        if (started) next.run(true)
        if (resumed) next.surface.onResume()
        next.surface.onWindowFocusChanged(focused)
    }

    private fun unmount(last: Mounted) {
        mounted = mounted - last
        last.view.input.cancel()
        if (SURFACE_KEYBOARD) page.leaveEditor(last.surface)
        page.changeSurface(last.view, false)
        page.scene.shownSurfaces = mounted.map { it.row }.filter { !it.isShader }
        page.context.getSystemService(AccessibilityManager::class.java)
            ?.removeAccessibilityStateChangeListener(last.reader)
        last.surface.onDestroy()
        root.removeView(last.view)
    }

    /** Gives the page each text of `report` in turn, on the owner thread. */
    private fun hear(report: SurfaceReport) {
        val session = activity.sessionHandle
        if (session == 0L) return
        val gave = report.give { failed, text ->
            val row = report.row
            SurfaceNative.report(session, row.node, row.generation, failed, text, activity.nowMs())
        }
        if (gave) activity.drainOwner()
    }

    private fun post(name: String, text: String) {
        var found = false
        for (current in mounted) {
            if (current.row.name != name || current.ending) continue
            found = true
            val why = when (current.surface.postMessage(text)) {
                ExactWorldSurface.POST_ACCEPTED -> continue
                ExactWorldSurface.POST_FULL -> "its earlier messages wait"
                ExactWorldSurface.POST_OVERSIZED -> "it is too long"
                else -> "the surface is not mounted"
            }
            Log.w("Exact", "a message for surface $name was dropped: $why")
        }
        if (!found) Log.w("Exact", "a message for surface $name was dropped: the surface is not mounted")
    }

    fun onStart() {
        started = true
        followMotion()
        // The next draw of the page starts a shader that it had not shown.
        for (current in mounted) current.run(!current.row.isShader || current.view.painted)
    }

    fun onStop() {
        started = false
        for (current in mounted) current.run(false)
    }

    fun onPause() {
        if (SURFACE_KEYBOARD) for (current in mounted) page.leaveEditor(current.surface)
        page.cancelSurfaces()
        resumed = false
        for (current in mounted) current.surface.onPause()
    }

    fun onResume() {
        resumed = true
        followMotion()
        for (current in mounted) current.surface.onResume()
    }

    fun onDestroy() {
        destroyed = true
        if (Build.VERSION.SDK_INT >= 33) ValueAnimator.unregisterDurationScaleChangeListener(motion)
        for (current in mounted) unmount(current)
        ended = emptyList()
    }

    fun onWindowFocusChanged(hasFocus: Boolean) {
        if (!hasFocus) for (current in mounted) {
            current.view.input.cancel()
            current.view.input.releaseKeys()
        }
        focused = hasFocus
        for (current in mounted) current.surface.onWindowFocusChanged(hasFocus)
    }

    fun onTrimMemory(level: Int) {
        for (current in mounted) current.surface.onTrimMemory(level)
    }

    fun dispatchKeyEvent(event: KeyEvent) = mounted.any { it.view.input.key(event) }

    fun dispatchGenericMotionEvent(@Suppress("UNUSED_PARAMETER") event: MotionEvent): Boolean = false

}

/** The texts of one canvas that the page has yet to hear: its messages, then why it failed. */
internal class SurfaceReport(val row: ShownSurface) {
    var take: () -> String? = { null }
    var failure: String? = null
    private var held: String? = null
    private var failed = false

    /** Whether the page did not have the canvas for a text. */
    var waits = false
        private set

    /** Calls `page` with each text until it takes one no more. Answers whether it took any. */
    fun give(page: (failed: Boolean, text: String) -> Boolean): Boolean {
        var gave = false
        while (true) {
            val text = held ?: take()
            val why = if (text == null && !failed) failure else null
            val next = text ?: why
            if (next == null) {
                waits = false
                return gave
            }
            if (!page(why != null, next)) {
                held = text
                waits = true
                return gave
            }
            held = null
            failed = failed || why != null
            gave = true
        }
    }
}

/** The activity asks this queue after each turn. A game's one keeps the page's messages here. */
internal class ExactWorldPostQueue {
    fun isNotEmpty(): Boolean = false

    fun clearRetryScheduled() {}

    fun drainOnOwner(
        sessionHandle: Long,
        worldHost: ExactWorldHost,
        @Suppress("UNUSED_PARAMETER") scheduleRetry: () -> Unit,
    ) = worldHost.turned(sessionHandle)
}

/** The contacts of one mount. Android reorders the indices in a MotionEvent after each lift. */
internal class SurfaceInput(
    private val page: ExactCanvasView,
    private val row: ShownSurface,
    private val surface: ExactAppSurface,
) {
    private class Finger(event: MotionEvent, index: Int, var x: Float, var y: Float, val buttons: Int) {
        val id = event.getPointerId(index)
        val tool = event.getToolType(index)
        var meta = event.metaState
    }

    private fun Finger.send(action: Int, slot: Int) {
        surface.pointer(action, slot, x, y, tool, buttons, meta)
    }

    private val fingers = arrayOfNulls<Finger>(16)
    private val path = longArrayOf(row.node.toLong())
    private class Held(val device: Int, val number: Int, val code: String, val key: String)

    /** The keys whose press the surface heard. */
    private val held = ArrayList<Held>()
    private val reader = KeyReader()
    private var hovered: Finger? = null
    private var captured = false
    private var watching = false
    private var focused = false
    private var span = 0f
    private var pinching = false
    private var ended = false

    // A shader hears no input, so the page takes it.
    private fun live() = !row.isShader && isCanvasTargetLive(page.scene, row.node, row.generation)

    private fun hits(event: MotionEvent) = page.hitTest(event.x / page.density, event.y / page.density)

    private fun local(x: Float, y: Float): FloatArray? {
        val point = page.scene.tapPositions(path, 0, x / page.density, y / page.density, page::restingTransform)
        if (point.isEmpty()) return null
        return floatArrayOf(Double.fromBits(point[1]).toFloat(), Double.fromBits(point[2]).toFloat())
    }

    /** A press goes to the surface that has the focus. Its release follows it, once. */
    fun key(event: KeyEvent): Boolean {
        val old = held.find { it.number == event.keyCode && it.device == event.deviceId }
        // With AltGr the layout has a character of its own, and Alt has done its work.
        val meta = if (event.unicodeChar != 0) event.metaState and KeyEvent.META_ALT_ON.inv() else event.metaState
        // Chords with Meta are Android's too.
        val claims = !event.isMetaPressed
        if (old != null && (event.action != KeyEvent.ACTION_DOWN || event.repeatCount == 0)) {
            held.remove(old)
            surface.key(old.code, old.key, meta, false)
        }
        if (event.action != KeyEvent.ACTION_DOWN) return old != null && claims
        if (!focused || !page.isFocused || !live()) return false
        if (event.keyCode == KeyEvent.KEYCODE_TAB && event.isCtrlPressed) return leaves(event)
        // Back, the volume keys and the like have no code, and stay Android's.
        val code = codeOf(event.keyCode)
        val accent = reader.accent
        val key = (if (code.isEmpty()) null else reader.keyOf(event)) ?: return false
        if (!surface.key(code, key, meta, true)) {
            reader.accent = accent
            return false
        }
        if (old == null || old !in held) held.add(Held(event.deviceId, event.keyCode, code, key))
        return claims
    }

    /** Tab belongs to the surface, so Control+Tab moves the focus out of it. */
    private fun leaves(event: KeyEvent): Boolean {
        val direction = if (event.isShiftPressed) View.FOCUS_BACKWARD else View.FOCUS_FORWARD
        val next = page.focusSearch(direction)?.takeIf { it !== page } ?: return false
        if (!next.requestFocus(direction)) return false
        // An element of the page can take the focus while the page keeps Android's.
        if (page.isFocused) blur(0)
        return true
    }

    fun blur(id: Int) {
        if (focused && (id == 0 || id == row.node)) {
            focused = false
            releaseKeys()
        }
    }

    /** Something else takes the keys now. */
    fun releaseKeys(pressing: Boolean = false) {
        if (SURFACE_KEYBOARD) page.leaveEditor(surface, pressing)
        for (key in held) surface.key(key.code, key.key, 0, false)
        held.clear()
        reader.accent = 0
    }

    /** The page changed, and can cover the canvas. */
    fun recheck() {
        if (live()) {
            if (SURFACE_KEYBOARD) page.syncEditor(surface, row)
            return
        }
        cancel()
        releaseKeys()
    }

    fun hover(event: MotionEvent): Boolean {
        val at = if (event.actionMasked != MotionEvent.ACTION_HOVER_EXIT && live() && hits(event).topId == row.node)
            local(event.x, event.y) else null
        if (at == null) {
            leave(event)
            return false
        }
        val finger = Finger(event, 0, at[0], at[1], buttons = 0)
        hovered = finger
        finger.send(event.actionMasked, 0)
        return true
    }

    private fun leave(event: MotionEvent? = null) {
        val finger = hovered ?: return
        hovered = null
        if (event != null) finger.meta = event.metaState
        finger.send(MotionEvent.ACTION_HOVER_EXIT, 0)
    }

    fun wheel(event: MotionEvent): Boolean {
        if (!event.isFromSource(InputDevice.SOURCE_CLASS_POINTER) ||
            !live() || hits(event).topId != row.node) return false
        val at = local(event.x, event.y) ?: return false
        val config = ViewConfiguration.get(page.context)
        val x = event.getAxisValue(MotionEvent.AXIS_HSCROLL) * config.scaledHorizontalScrollFactor
        val y = -event.getAxisValue(MotionEvent.AXIS_VSCROLL) * config.scaledVerticalScrollFactor
        val turn = event.metaState and KeyEvent.META_SHIFT_ON != 0 && y != 0f
        surface.wheel(at[0], at[1], (if (turn) y else x) / page.density, (if (turn) 0f else y) / page.density, event.metaState)
        return true
    }

    fun touch(event: MotionEvent): Boolean {
        val action = event.actionMasked
        if (action == MotionEvent.ACTION_DOWN) {
            cancel()
            captured = false
            if (ExactPredictiveBack.ENABLED && page.predictiveBackTakes(event)) return false
            val hit = if (live()) hits(event).takeIf { it.topId == row.node } else null
            focused = hit != null && page.requestFocus()
            if (hit == null) {
                releaseKeys(pressing = true)
                return false
            }
            captured = true
            ended = false
            watching = row.pans != 0 && hit.scrollId != 0
            if (watching) page.handleTouch(event, hit.scrolling())
        }
        if (!captured) return false
        for (finger in fingers) if (finger != null) finger.meta = event.metaState
        if (action == MotionEvent.ACTION_CANCEL || !live()) cancel()
        if (watching && action != MotionEvent.ACTION_DOWN) {
            page.handleTouch(event, null)
            if (page.draggingScroll) {
                // The page hears the rest of the touch.
                watching = false
                captured = false
                cancel()
                return true
            }
        }
        if (!ended) {
            if (SURFACE_KEYBOARD && focused) page.surfaceTouch(event, surface, row)
            when (action) {
                MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> down(event, event.actionIndex)
                MotionEvent.ACTION_MOVE -> {
                    for (i in 0 until event.historySize) move(event, i)
                    move(event, -1)
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> up(event, event.actionIndex)
            }
        }
        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
            watching = false
            captured = false
            cancel()
        }
        return true
    }

    /** The scroller that watched this touch forgets it. */
    private fun unwatch() {
        if (!watching) return
        watching = false
        val now = SystemClock.uptimeMillis()
        val event = MotionEvent.obtain(now, now, MotionEvent.ACTION_CANCEL, 0f, 0f, 0)
        page.handleTouch(event, null)
        event.recycle()
    }

    private fun down(event: MotionEvent, index: Int) {
        val slot = fingers.indexOfFirst { it == null }
        if (slot < 0 || pinching) return
        val at = local(event.getX(index), event.getY(index)) ?: return
        // Android clears buttonState on release. Keep the button that began the drag.
        val finger = Finger(event, index, at[0], at[1], event.buttonState)
        fingers[slot] = finger
        finger.send(MotionEvent.ACTION_DOWN, slot)
        span = distance()
    }

    private fun distance(): Float {
        val a = fingers[0] ?: return 0f
        val b = fingers[1] ?: return 0f
        return hypot(b.x - a.x, b.y - a.y)
    }

    private fun pinch(action: Int, scale: Float) {
        val a = fingers[0] ?: return
        val b = fingers[1] ?: return
        surface.pinch(action, (a.x + b.x) / 2, (a.y + b.y) / 2, scale)
    }

    private fun move(event: MotionEvent, history: Int) {
        if (ended) return
        for (finger in fingers) {
            if (finger == null) continue
            val i = event.findPointerIndex(finger.id)
            if (i < 0) return cancel()
            val at = if (history < 0) local(event.getX(i), event.getY(i))
                else local(event.getHistoricalX(i, history), event.getHistoricalY(i, history))
            if (at == null) return cancel()
            finger.x = at[0]
            finger.y = at[1]
        }
        val next = distance()
        if (!pinching && span > 0 && abs(next - span) * page.density > page.touchSlop) {
            pointers(MotionEvent.ACTION_CANCEL)
            pinching = true
            unwatch()
            pinch(MotionEvent.ACTION_DOWN, 1f)
        }
        if (pinching) {
            if (next > 0) {
                pinch(MotionEvent.ACTION_MOVE, next / span)
                span = next
            }
        } else pointers(MotionEvent.ACTION_MOVE)
    }

    private fun pointers(action: Int) {
        fingers.forEachIndexed { slot, finger ->
            finger?.send(action, slot)
        }
    }

    private fun up(event: MotionEvent, index: Int) {
        val slot = fingers.indexOfFirst { it?.id == event.getPointerId(index) }
        if (slot < 0) return
        if (pinching) {
            if (slot < 2) {
                pinch(MotionEvent.ACTION_UP, 1f)
                pinching = false
                ended = true
                fingers.fill(null)
            }
            return
        }
        val at = local(event.getX(index), event.getY(index)) ?: return cancel()
        val finger = fingers[slot] ?: return
        finger.x = at[0]
        finger.y = at[1]
        finger.send(MotionEvent.ACTION_UP, slot)
        fingers[slot] = null
        span = distance()
    }

    /** Ends the contacts. Neither the surface nor the page hears the rest of a touch that is still down. */
    fun cancel() {
        unwatch()
        leave()
        if (pinching) pinch(MotionEvent.ACTION_CANCEL, 1f) else pointers(MotionEvent.ACTION_CANCEL)
        fingers.fill(null)
        pinching = false
        ended = true
    }
}
