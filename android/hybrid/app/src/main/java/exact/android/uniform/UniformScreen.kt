package exact.android

import android.app.Activity
import android.content.ContextWrapper
import android.content.pm.ActivityInfo
import android.graphics.Canvas
import android.graphics.RenderNode
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Choreographer
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.view.WindowInsets
import android.view.WindowManager
import android.widget.EdgeEffect
import android.widget.EditText
import java.util.Objects
import kotlin.math.exp

/** How long nothing but the renderer has to draw the page before whole frames show it again. */
private const val CALM_MS = 100L
/**
 * How long a text field shows the handle of its caret after that was set:
 * https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android16-release/core/java/android/widget/Editor.java
 */
private const val HANDLE_MS = 4_000L
/** For how many frames after the last one that was drawn the next is waited for. */
private const val LINGERS = 3
/** How far a refresh can be from where Android expected it. The refresh before is further. */
private const val EARLY_NS = 2_000_000L
/**
 * The depth of the view that shows whole frames. Android draws views by their depth, and this one cuts its place out of what
 * is drawn before it. Videos and native views have depths from -1 down, and the view of a world has -1,000,000.
 */
private const val BENEATH = -500_000f

/**
 * The view beneath the canvas of a page. The renderer draws the page into it as whole frames, which go to the screen past
 * the window (LLP 1172.023.007 D17). While they do, the canvas draws nothing and the window has no frames.
 */
internal class UniformScreen(private val host: ExactCanvasView) : SurfaceHolder.Callback {
    private val view = SurfaceView(host.context)
    /** The size of the surface, or 0 without one. In a rotation it is told before the canvas has its own. */
    private var width = 0
    private var height = 0
    /** Whether whole frames show the page. */
    var shows = false
        private set
    /** What the host draws for a whole frame goes nowhere: a page that shows one has nothing that the host draws. */
    private val nowhere = Canvas()
    private val nothing = RenderNode("edges")
    /** Whether the window has drawn the page since its buffers were given back. */
    private var drew = true
    private val field = FieldPlacement()
    /** The text fields in scrollers, of which a whole frame has pictures. */
    val fields = FieldPictures()
    /** Stands for the other text fields that show and where they are. */
    private var places = 0
    /** Until when the canvas draws the page itself. */
    private var until = 0L

    private val clock = Choreographer.getInstance()
    // A message that waits for no layout, as the window can have asked for one.
    private val main = Handler.createAsync(Looper.getMainLooper())
    /** Whether a frame is asked for, whether the next refresh calls [refreshes], and for how many it did nothing. */
    private var asked = false
    private var waits = false
    private var idle = 0
    /** Animations and touches of a refresh are done once its message is, so a frame shows them all. */
    private val end = Runnable {
        if (asked) {
            asked = false
            idle = 0
            if (shows) host.draws(nowhere)
        }
        if (shows && idle++ < LINGERS) await()
    }
    /**
     * From when a frame of this refresh is to show, until when the window system has to have it for that, and how long
     * a refresh is, on the clock of [System.nanoTime].
     */
    var due = 1L
        private set
    var by = Long.MAX_VALUE
        private set
    var refresh = 0L
        private set
    private val next = Choreographer.FrameCallback { refreshes() }
    // From Android 13 on. A frame that shows as soon as it is done would take the place of the one before, when that is late.
    private val timed = if (Build.VERSION.SDK_INT < 33) null else Choreographer.VsyncCallback {
        val line = it.preferredFrameTimeline
        due = line.expectedPresentationTimeNanos - EARLY_NS
        by = line.deadlineNanos
        val lines = it.frameTimelines
        if (lines.size > 1) refresh = lines[1].expectedPresentationTimeNanos - lines[0].expectedPresentationTimeNanos
        refreshes()
    }
    private val again = Runnable { if (!shows) host.redraw() }

    private fun refreshes() {
        waits = false
        main.postAtFrontOfQueue(end)
    }

    /** Stands for the text field that has the focus and its caret, and whether words of it are selected. */
    private var caret = 0
    private var selects = false
    /**
     * A finger on a handle or on selected words of a text field shows a magnifier, which has only what the window draws. So
     * the canvas draws the page before that. It also has its first tiles, which take longer than a refresh, before the
     * keyboard moves a field that has the focus now.
     */
    private val carets = ViewTreeObserver.OnPreDrawListener {
        val field = host.rootView.findFocus() as? EditText
        val now = field?.let { Objects.hash(System.identityHashCode(it), it.selectionStart, it.selectionEnd) } ?: 0
        selects = field?.hasSelection() == true
        if (now != caret && field != null) leave(HANDLE_MS)
        caret = now
        true
    }

    /** The page's surface, or null when that is gone, for the renderer. */
    var take: (SurfaceHolder?) -> Unit = {}

    fun open(parent: ViewGroup) {
        view.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        view.holder.addCallback(this)
        view.z = BENEATH
        host.viewTreeObserver.addOnPreDrawListener(carets)
        parent.addView(view, 0, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    }

    override fun surfaceCreated(holder: SurfaceHolder) = Unit

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        leave()
        until = 0
        take(holder)
        this.width = width
        this.height = height
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        leave()
        width = 0
        take(null)
    }

    /** Whether what the host draws on `canvas` is to be a whole frame. */
    fun takes(canvas: Canvas): Boolean {
        if (shows) return canvas === nowhere
        if (width != host.width || height != host.height) return false
        if (!canvas.isHardwareAccelerated || canvas.isSharePicture || host.recordsPage) return false
        if (host.scene.revision == 0L) return false
        val now = SystemClock.uptimeMillis()
        if (!isPlain()) {
            until = now + CALM_MS
            return false
        }
        if (now < until) {
            main.removeCallbacks(again)
            main.postDelayed(again, until - now)
        }
        return now >= until
    }

    /** Whether the window has nothing to draw on `canvas`, because a whole frame shows the page. */
    fun covers(canvas: Canvas) = shows && canvas !== nowhere && canvas.isHardwareAccelerated && !host.recordsPage

    /**
     * Paints the window's own background, while it has one, where Android cuts out the place of this view. It does that as
     * soon as there is a surface, which is black until the first whole frame, and at a start the window can show before
     * its copy of the splash screen is in it:
     * https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-release/core/java/android/app/ActivityThread.java
     */
    fun fill(canvas: Canvas) {
        host.rootView.background?.draw(canvas)
    }

    /** The window system has a whole frame, before the window's next one. */
    fun show() {
        shows = true
    }

    /** Has the canvas draw the page from its next frame on, and for so long. */
    fun leave(calm: Long = CALM_MS) {
        until = maxOf(until, SystemClock.uptimeMillis() + calm)
        if (!shows) return
        shows = false
        drew = true
        asked = false
        host.redraw()
        // Not now, as the host can be placing its fields.
        host.post { host.fieldHost?.settle() }
    }

    /**
     * Gives back the window's buffers, each as large as the screen. They show nothing while a whole frame is on the
     * screen, but Android keeps them. HWUI makes the window's surface again, with one buffer, when the colour mode changes:
     * https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android16-release/libs/hwui/renderthread/CanvasContext.cpp
     */
    fun freeWindow() {
        val window = generateSequence(host.context) { (it as? ContextWrapper)?.baseContext }
            .firstNotNullOfOrNull { it as? Activity }?.window
        if (!shows || !drew || window == null || window.colorMode != ActivityInfo.COLOR_MODE_DEFAULT) return
        // Without it the other mode is the same one.
        if (!host.resources.configuration.isScreenWideColorGamut) return
        drew = false
        window.colorMode = ActivityInfo.COLOR_MODE_WIDE_COLOR_GAMUT
        host.viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
            // Nothing is drawn in that mode, as the whole screen would change to it for a moment.
            override fun onPreDraw(): Boolean {
                host.viewTreeObserver.removeOnPreDrawListener(this)
                window.colorMode = ActivityInfo.COLOR_MODE_DEFAULT
                return false
            }
        })
        host.redraw()
    }

    /** Asks for a frame at the end of this refresh of the screen, or of the next one. */
    fun request() {
        if (!isPlain()) return leave()
        asked = true
        await()
    }

    private fun await() {
        if (waits) return
        waits = true
        if (timed == null) clock.postFrameCallback(next) else clock.postVsyncCallback(timed)
    }

    /** Whether the renderer can draw all that the page shows. It cannot stretch or fade what the host does. */
    private fun isPlain(): Boolean {
        val scene = host.scene
        return (!host.edges.active || host.edges.stretches(host.activeScrollId)) &&
            host.gestures.hiddenReorderRowId == 0 &&
            !(ExactPredictiveBack.ENABLED && host.predictiveBack?.isActive == true) &&
            !(EXIT_MOTION && scene.exits.running) &&
            !(SHARED_ELEMENTS && scene.shared.flying) &&
            !(TEXT_SELECTION && scene.isSelecting) &&
            !selects &&
            !(PULL_REFRESH && scene.refreshes) &&
            !(EXACT_BACKDROP_BLUR_ENABLED && scene.backdrops.any) &&
            !(NATIVE_CONTROLS && (scene.controls?.childCount ?: 0) > 0) &&
            !isSecure() &&
            fieldsAreStill(scene)
    }

    /** Whether an accessibility service can read where the views of the fields are, which a scroll of whole frames leaves behind. */
    private val isRead get() = host.fieldHost?.axManager?.isEnabled == true

    private fun isKeyboardUp() =
        Build.VERSION.SDK_INT >= 30 && host.rootWindowInsets?.isVisible(WindowInsets.Type.ime()) == true

    /** Whether pictures of the screen leave the window out. That is not said to hold for the layers in it. */
    private fun isSecure() = (host.rootView.layoutParams as? WindowManager.LayoutParams)
        ?.let { it.flags and WindowManager.LayoutParams.FLAG_SECURE != 0 } == true

    /** How much the edge effects of the page add to the scale of the scroller that is pulled past its end. */
    var pulledX = 0f
        private set
    var pulledY = 0f
        private set

    /** Moves the stretch of a scroller on as the platform does, which it only does for a recording. */
    fun pull(id: Int) {
        val node = host.scene.nodeById(id) ?: return
        val density = host.resources.displayMetrics.density
        val edges = host.edges
        val recording = nothing.beginRecording()
        val more = edges.drawEdges(recording, node.shownWidth * density, node.shownHeight * density)
        nothing.endRecording()
        pulledX = stretch(edges.left) - stretch(edges.right)
        pulledY = stretch(edges.top) - stretch(edges.bottom)
        if (more) host.postInvalidateOnAnimation()
    }

    /**
     * What `EdgeEffect` tells its canvas for a distance:
     * https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android16-release/core/java/android/widget/EdgeEffect.java
     */
    private fun stretch(edge: EdgeEffect): Float {
        val distance = edge.distance.coerceIn(0f, 1f)
        return 0.016f * distance + (0.016 * (1 - exp(-distance * Math.E / 0.33f))).toFloat()
    }

    /**
     * Whether each text field that shows is where and as it was at the last call, or is one in a scroller that a picture
     * can stand for. The window draws any other over the whole frames, and nothing keeps one that moves in step with them.
     * A keyboard that is up moves the fields when it goes.
     */
    private fun fieldsAreStill(scene: SceneState): Boolean {
        fields.clear()
        val before = places
        places = 0
        for (id in scene.editableIds) {
            val node = scene.nodeById(id) ?: continue
            if (node.isCovered || !field.resolve(scene, node, 0, host.primitives.density) { host.gestureTransform(it) }) continue
            if (isKeyboardUp()) return false
            if (field.port != 0) {
                fields.add(id)
                if (field.left >= field.right || field.top >= field.bottom) continue
                val editor = host.fieldHost?.bindings?.get(id)?.view ?: continue
                if (!editor.isStill || field.scale != 1f || field.scaleY != 1f || isRead) return false
                fields.show(editor)
                continue
            }
            places = places * 31 + id
            for (part in floatArrayOf(
                field.x, field.y, node.width, node.height, field.scale, field.scaleY, field.alpha,
            )) places = places * 31 + part.toBits()
        }
        return places == before
    }
}
