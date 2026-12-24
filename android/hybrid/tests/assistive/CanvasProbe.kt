package exact.android

import android.animation.ValueAnimator
import android.app.Activity
import android.app.Instrumentation
import android.app.UiModeManager
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.PixelCopy
import android.view.View
import android.view.WindowInsetsController
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import android.widget.EditText
import android.widget.FrameLayout
import exact.android.images.ImageStore
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Locale
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt

private const val ROLE_DESCRIPTION = "AccessibilityNodeInfo.roleDescription"

private fun SceneState.paint(id: Int, radius: Float = 0f, glass: Boolean = false) {
    val delta = ByteBuffer.allocate(128 + roots.size * 4).order(ByteOrder.LITTLE_ENDIAN)
    delta.putLong(revision + 1).putInt(generation).put(0)
    delta.putInt(roots.size)
    for (root in roots) delta.putInt(root)
    delta.putInt(0).putInt(0).putInt(1)
    delta.putInt(id).put(MASK_PAINT.toByte()).putInt(if (glass) 0x80ff0000.toInt() else 0)
    repeat(8) { delta.putInt(0) }
    repeat(4) { delta.putFloat(radius) }
    repeat(4) { delta.putInt(0) }
    if (glass) delta.putInt(0x52554c42).putInt(1).putInt(id).putFloat(20f).putInt(Color.RED)
    applyDelta(delta.array().copyOf(delta.position()))
}

// Run in a separate process so the test reads the tree through Android's accessibility service.
class ProbeActivity : Activity() {
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val scene = SceneState()
        fun node(id: Int, parent: Int, vararg children: Int) = SceneNode(id).apply {
            parentId = parent
            this.children = children
            width = 200f
            height = 100f
            scene.nodes[id] = this
        }
        scene.roots = intArrayOf(1, 8)
        node(1, 0, 2, 9, 6, 7).apply {
            testId = "products"
            flags = FLAG_SCROLLS
            contentWidth = 360f
            contentHeight = 180f
        }
        node(2, 1, 3).apply {
            role = ROLE_BUTTON
            flags = FLAG_PRESSABLE
            width = 120f
        }
        node(3, 2, 4) // Layout only. The label's accessible parent is the button.
        fun label(id: Int, parent: Int, name: String) = node(id, parent).apply {
            kind = KIND_TEXT
            text = name
            fontSize = 18f
            textColor = android.graphics.Color.BLACK
            width = 96f
            height = 32f
        }
        fun SceneNode.rename(name: String) {
            text = name
            cachedLayout = null
            singleLineState = 0
            scene.markEnclosingRowDirty(id)
        }
        val add = label(4, 3, "Add")
        val link = node(9, 1, 5).apply {
            role = ROLE_LINK
            flags = FLAG_PRESSABLE
            x = 240f
            width = 120f
        }
        val details = label(5, 9, "Details")
        label(6, 1, "Shipping").y = 120f
        node(7, 1).apply {
            kind = KIND_FIELD
            text = "Quantity"
            fieldHints = FieldHints(0, 0)
            x = 160f
            y = 120f
            width = 64f
            height = 48f
        }
        scene.editableIds.add(7)
        label(8, 0, "Total").y = 160f
        lateinit var fields: ExactFieldHost
        val images = ImageStore(this, assets, HttpTransport({ error("no requests") }, false), { it }, {})
        // Exercise the system's translated link label without changing the device language.
        val french = createConfigurationContext(Configuration(resources.configuration).apply {
            setLocale(Locale.FRENCH)
        })
        lateinit var canvas: ExactCanvasView
        canvas = ExactCanvasView(
            french, scene, TextMeasurer(resources.displayMetrics.density), images,
            vectors = ExactVectorRenderer(assets),
            themeState = ExactThemeState(),
            onPress = { _, id, _ ->
                when (id) {
                    2 -> add.rename("Added")
                    link.id -> {
                        details.rename("Opened")
                        link.flags = FLAG_PRESSABLE or FLAG_DISABLED
                    }
                    else -> error("Unexpected press on $id")
                }
                scene.revision++
                canvas.onSceneUpdated()
            },
            onScrollReport = { _, _ -> },
            onGestureCommit = { _, _, _, _, _ -> },
            onLocalScroll = { fields.sync(false) },
        )
        val card = SheetCardLayout(
            this, null, canDrag = { false }, canDismiss = { false },
            isBlockedByPredictiveBack = { false }, resolveStopsPx = { intArrayOf() },
            availableHeightPx = { 0 }, onApplyHeightPx = {}, onDragDismiss = {},
        )
        card.mountCanvas(canvas, restoring = false)
        fields = ExactFieldHost(
            this, packageName, card.content, scene, canvas,
            onDispatchText = { _, _, _, _, _, _ -> error("unexpected edit") },
            onDispatchSubmit = { _, _, _, _, _, _ -> error("unexpected submit") },
            onDispatchFocus = { _, _, _, _ -> },
        )
        fields.sync(false)
        setContentView(card)
    }
}

class CanvasProbe : Instrumentation() {
    private var toggleGlass = false

    override fun onCreate(arguments: Bundle?) {
        toggleGlass = arguments?.getString("toggleGlass") == "true"
        start()
    }

    override fun onStart() {
        val run = runCatching {
            onMain {
                checkBoxClips(targetContext)
                checkSheetBars(targetContext)
                checkDefaultSheetDrag(targetContext)
                val inkErrors = mutableListOf<String>()
                for (dpi in listOf(160, 240, 320, 420, 560)) {
                    val config = Configuration().apply { densityDpi = dpi }
                    checkInputInk(targetContext.createConfigurationContext(config), inkErrors)
                }
                check(inkErrors.isEmpty()) { inkErrors.joinToString("\n") }
                checkFieldScrolling(targetContext)
                checkFieldScrolling(targetContext, sheet = true)
            }
            checkWheel()
            checkFieldWheel()
            if (Build.VERSION.SDK_INT >= 30) checkStatusBars()
            uiAutomation.serviceInfo = uiAutomation.serviceInfo.apply {
                flags = flags or android.accessibilityservice.AccessibilityServiceInfo.FLAG_REQUEST_TOUCH_EXPLORATION_MODE
            }
            checkHardwareFrames()
            checkSelectMenu()
            targetContext.startActivity(
                Intent(targetContext, ProbeActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
            val button = checkNotNull(label("Add", focusedParent = true).parent) { "Missing virtual button parent" }
            check(button.className == "android.widget.Button" && button.text.toString() == "Add")
            check(button.isClickable && AccessibilityAction.ACTION_CLICK in button.actionList)
            check(!button.extras.containsKey(ROLE_DESCRIPTION))
            val products = checkNotNull(button.parent)
            val canvas = checkNotNull(label("Total").parent)
            check(products.isScrollable && products.parent == canvas)
            check(!canvas.isFocusable) { "A focusable canvas groups standalone labels into the host" }
            check(quantity()?.isVisibleToUser != true) { "Field below the viewport is visible" }
            check(button.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            val start = checkNotNull(label("Added").parent?.parent)
            check(AccessibilityAction.ACTION_SCROLL_RIGHT in start.actionList)
            check(AccessibilityAction.ACTION_SCROLL_DOWN in start.actionList)
            check(AccessibilityAction.ACTION_SCROLL_LEFT !in start.actionList)
            check(start.performAction(AccessibilityAction.ACTION_SCROLL_RIGHT.id))
            val link = checkNotNull(label("Details").parent) { "Missing virtual link parent" }
            check(link.className == "android.widget.TextView" && link.text.toString() == "Details")
            val description = link.extras.getCharSequence(ROLE_DESCRIPTION)?.toString()
            check(description == "lien") { "Expected French link role, got $description" }
            check(link.isClickable && AccessibilityAction.ACTION_CLICK in link.actionList)
            check(link.parent == products)
            check(link.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            val disabled = checkNotNull(label("Opened").parent)
            check(disabled.className == "android.widget.TextView")
            check(disabled.extras.getCharSequence(ROLE_DESCRIPTION)?.toString() == description)
            check(!disabled.isEnabled && !disabled.isClickable)
            check(AccessibilityAction.ACTION_CLICK !in disabled.actionList)
            check(!link.performAction(AccessibilityNodeInfo.ACTION_CLICK))
            val end = checkNotNull(disabled.parent)
            check(!button.performAction(AccessibilityNodeInfo.ACTION_CLICK)) // Scrolled out of view.
            check(AccessibilityAction.ACTION_SCROLL_LEFT in end.actionList)
            check(AccessibilityAction.ACTION_SCROLL_RIGHT !in end.actionList)
            check(!end.performAction(AccessibilityAction.ACTION_SCROLL_RIGHT.id))
            check(end.performAction(AccessibilityAction.ACTION_SCROLL_LEFT.id))
            val restored = checkNotNull(label("Added").parent?.parent)
            check(restored.performAction(AccessibilityAction.ACTION_SCROLL_DOWN.id))
            val bottom = checkNotNull(label("Shipping").parent)
            val editor = checkNotNull(quantity())
            val visible = Rect().also { editor.getBoundsInScreen(it) }
            val viewport = Rect().also { bottom.getBoundsInScreen(it) }
            check(editor.isVisibleToUser && viewport.contains(visible) && visible.right == viewport.right) {
                "Expected field clipped to $viewport, got $visible"
            }
            check(AccessibilityAction.ACTION_SCROLL_UP in bottom.actionList)
            check(!bottom.performAction(AccessibilityAction.ACTION_SCROLL_DOWN.id))
            check(bottom.performAction(AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD))
            label("Added")
        }
        val result = Bundle()
        result.putString("result", run.exceptionOrNull()?.stackTraceToString() ?: "passed")
        finish(if (run.isSuccess) Activity.RESULT_OK else Activity.RESULT_CANCELED, result)
    }

    internal fun onMain(block: () -> Unit) {
        var result: Result<Unit>? = null
        runOnMainSync { result = runCatching(block) }
        checkNotNull(result).getOrThrow()
    }

    private fun checkStatusBars() {
        val activity = startActivitySync(
            Intent(targetContext, Activity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
        val scene = SceneState()
        val root = SceneNode(1).apply {
            width = 100f
            height = 100f
        }
        scene.nodes[1] = root
        scene.roots = intArrayOf(1)
        scene.entries.add(SceneEntry(1, 1, 0, 0f, 0f, 0, 0, 0, 0, true, false, false, isBackTop = true))
        val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
        lateinit var view: ExactCanvasView
        fun frame(label: String, change: () -> Unit) {
            val drawn = CountDownLatch(1)
            onMain {
                change()
                view.viewTreeObserver.registerFrameCommitCallback { drawn.countDown() }
            }
            check(drawn.await(5, TimeUnit.SECONDS)) { "Missing status frame after $label" }
        }
        fun darkIcons() = activity.window.insetsController!!.systemBarsAppearance and mask != 0
        try {
            frame("launch") {
                val window = android.app.Dialog(activity).window!!
                window.applyEdgeToEdge(Color.WHITE)
                val controller = window.insetsController!!
                controller.setSystemBarsAppearance(0, mask)
                window.applySystemBarAppearance(false)
                check(controller.systemBarsAppearance and mask != 0) { "Missing light theme before attachment" }
                view = probeCanvas(activity, scene)
                // A video suppresses the preview, but Back still owns the icons.
                view.videoAncestorCheck = { true }
                activity.setContentView(view)
            }
            for (end in listOf("cancel", "unregister", "pause")) {
                var wasDark = false
                frame("Back start") {
                    wasDark = darkIcons()
                    view.onPredictiveBackStarted(0, 100f, false)
                    scene.readStatus(root, ByteBuffer.wrap(byteArrayOf(if (wasDark) 0x41 else 0x40)))
                    view.invalidate()
                }
                frame(end) {
                    check(darkIcons() == wasDark) { "Changed icons while holding Back before $end" }
                    when (end) {
                        "cancel" -> view.onPredictiveBackCancelled()
                        "unregister" -> view.onPredictiveBackCallbackUnregistered()
                        else -> view.cancelPredictiveBackImmediate(clearGestureFence = true)
                    }
                }
                onMain { check(darkIcons() != wasDark) { "Stale icons after $end" } }
            }
        } finally {
            onMain { activity.finish() }
        }
    }

    // A press in a stationary list should animate without recording the list each frame.
    private fun checkHardwareFrames() {
        val activity = startActivitySync(
            Intent(targetContext, Activity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
        val ready = CountDownLatch(1)
        // Without animations a quick tap paints its layer once and clears it.
        val frames = CountDownLatch(if (ValueAnimator.areAnimatorsEnabled()) 4 else 2)
        var recordings = 0
        val counts = mutableListOf<Int>()
        val scene = SceneState()
        lateinit var view: ExactCanvasView
        try {
            onMain {
                scene.roots = intArrayOf(1)
                scene.nodes[1] = SceneNode(1).apply {
                    flags = FLAG_SCROLLS
                    width = 200f
                    height = 200f
                    contentHeight = 400f
                    children = intArrayOf(2)
                }
                scene.nodes[2] = SceneNode(2).apply {
                    parentId = 1
                    flags = FLAG_PRESSABLE
                    width = 96f
                    height = 48f
                    bgColor = Color.WHITE
                }
                view = ExactCanvasView(
                    activity, scene, TextMeasurer(activity.resources.displayMetrics.density),
                    ImageStore(activity, activity.assets, HttpTransport({ error("no requests") }, false), { it }, {}),
                    ExactVectorRenderer(activity.assets), ExactThemeState(),
                    onPress = { _, _, _ -> counts.add(0) }, onScrollReport = { _, _ -> },
                    onGestureCommit = { _, id, _, kind, payload ->
                        check(id == 2 && pointerPress(kind, payload))
                        counts.add(payload.removePrefix("0,0,0,").toInt())
                    },
                    onLocalScroll = {},
                )
                view.background = object : ColorDrawable(Color.WHITE) {
                    override fun draw(canvas: Canvas) {
                        recordings++
                        super.draw(canvas)
                    }
                }
                activity.setContentView(view)
                view.viewTreeObserver.registerFrameCommitCallback { ready.countDown() }
            }
            check(ready.await(5, TimeUnit.SECONDS)) { "Missing initial hardware frame" }
            val now = SystemClock.uptimeMillis()
            fun touch(at: Long, action: Int, x: Float = 12f, source: Int = InputDevice.SOURCE_TOUCHSCREEN) {
                val event = MotionEvent.obtain(at, at, action, x, 12f, 0)
                event.source = source
                try {
                    check(view.dispatchTouchEvent(event))
                } finally {
                    event.recycle()
                }
            }
            fun tap(at: Long) {
                touch(at, MotionEvent.ACTION_DOWN)
                touch(at, MotionEvent.ACTION_UP)
            }
            onMain {
                check(!pointerPress(ACTIVATE, "")) // An app-owned native view called events.press().
                check(recordings > 0)
                recordings = 0
                view.viewTreeObserver.addOnDrawListener { frames.countDown() }
                tap(now)
            }
            check(frames.await(5, TimeUnit.SECONDS)) { "Missing ripple frames" }
            onMain {
                check(counts == listOf(1) && recordings <= 1) {
                    "Click counts $counts, scene recordings during the ripple $recordings"
                }
                tap(now + 100)
                check(view.accessibilityNodeProvider.performAction(2, AccessibilityNodeInfo.ACTION_CLICK, null))
                val start = now + 140
                tap(start)
                touch(start + 10, MotionEvent.ACTION_DOWN)
                touch(start + 20, MotionEvent.ACTION_MOVE, 240f)
                touch(start + 30, MotionEvent.ACTION_UP, 240f)
                tap(start + 60)
                touch(start + 70, MotionEvent.ACTION_DOWN)
                touch(start + 80, MotionEvent.ACTION_CANCEL)
                tap(start + 90)
                touch(start + 100, MotionEvent.ACTION_DOWN, source = InputDevice.SOURCE_KEYBOARD)
                touch(start + 110, MotionEvent.ACTION_UP, source = InputDevice.SOURCE_KEYBOARD)
                tap(start + 120)
                check(counts == listOf(1, 2, 0, 1, 1, 1, 0, 1)) { "Click counts $counts" }
                if (ValueAnimator.areAnimatorsEnabled()) {
                    scene.entries.add(SceneEntry(1, 1, 0, 0f, 200f, 0, 0, 0, 0, true, false, false, isBackTop = true))
                    view.onPredictiveBackStarted(ExactPredictiveBack.EDGE_LEFT, 12f, false)
                    tap(start + 140)
                    view.cancelPredictiveBackImmediate()
                    tap(start + 180)
                    check(counts.size == 9 && counts.last() == 1) { "After predictive back: $counts" }
                }
            }
            checkGlassPixels(activity)
        } finally {
            onMain { activity.finish() }
        }
    }

    private fun checkGlassPixels(activity: Activity) {
        val ready = CountDownLatch(1)
        val density = activity.resources.displayMetrics.density
        fun px(dp: Int) = (dp * density).roundToInt()
        val image = Bitmap.createBitmap(px(100), px(100), Bitmap.Config.ARGB_8888)
        var blur = false
        val scene = SceneState()
        lateinit var view: ExactCanvasView
        lateinit var fields: ExactFieldHost
        lateinit var content: FrameLayout
        val coverage = mutableListOf<Pair<Boolean, Boolean>>()
        onMain {
            content = object : FrameLayout(activity) {
                override fun requestSendAccessibilityEvent(child: View, event: AccessibilityEvent): Boolean {
                    if (child === view && event.eventType == AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED) {
                        fun solid(id: Int) = scene.hasOpaqueBackground(scene.nodes.getValue(id), 255)
                        coverage.add(solid(2) to solid(9))
                    }
                    return super.requestSendAccessibilityEvent(child, event)
                }
            }
            scene.roots = intArrayOf(1, 4, 5, 2, 6, 7, 9)
            fun box(id: Int, x: Float, y: Float, width: Float, height: Float) = SceneNode(id).also {
                it.x = x
                it.y = y
                it.width = width
                it.height = height
                scene.nodes[id] = it
            }
            box(1, 0f, 0f, 80f, 160f).bgColor = Color.BLACK
            box(2, 20f, 40f, 120f, 100f).children = intArrayOf(3)
            box(3, 56f, 12f, 8f, 8f).apply {
                parentId = 2
                bgColor = Color.GREEN
            }
            box(4, 40f, 80f, 32f, 20f).flags = FLAG_PRESSABLE
            box(5, 88f, 102f, 40f, 32f).apply {
                kind = KIND_FIELD
                fieldHints = FieldHints(0, 0)
            }
            scene.editableIds.add(5)
            box(6, 0f, 0f, 100f, 16f).opacity = 0.8f
            box(7, 0f, 16f, 100f, 16f).apply {
                opacity = 0.8f
                children = intArrayOf(8)
            }
            box(8, 0f, 0f, 100f, 16f).parentId = 7
            box(9, 160f, 0f, 32f, 32f)
            scene.paint(2, 24f, glass = true)
            for (id in intArrayOf(6, 8, 9)) scene.paint(id, glass = true)
            view = ExactCanvasView(
                activity, scene, TextMeasurer(density),
                ImageStore(activity, activity.assets, HttpTransport({ error("no requests") }, false), { it }, {}),
                ExactVectorRenderer(activity.assets), ExactThemeState(),
                onPress = { _, _, _ -> }, onScrollReport = { _, _ -> },
                onGestureCommit = { _, _, _, _, _ -> }, onLocalScroll = { fields.sync(false) },
            )
            view.setBackgroundColor(Color.WHITE)
            content.addView(view)
            fields = ExactFieldHost(
                activity, activity.packageName, content, scene, view,
                onDispatchText = { _, _, _, _, _, _ -> error("unexpected edit") },
                onDispatchSubmit = { _, _, _, _, _, _ -> error("unexpected submit") },
                onDispatchFocus = { _, _, _, _ -> },
            )
            fields.sync(false)
            activity.setContentView(content)
            if (Build.VERSION.SDK_INT >= 37 && Build.VERSION.SDK_INT_FULL >= 3_700_002) {
                blur = activity.windowManager.isCrossWindowBlurEnabled &&
                    checkNotNull(activity.getSystemService(UiModeManager::class.java)).contrast <= 0f &&
                    !checkNotNull(activity.getSystemService(AccessibilityManager::class.java)).isHighContrastTextEnabled
            }
            view.viewTreeObserver.registerFrameCommitCallback {
                val origin = IntArray(2)
                view.getLocationInWindow(origin)
                val crop = Rect(0, 0, image.width, image.height).apply { offset(origin[0], origin[1]) }
                PixelCopy.request(activity.window, crop, image, { status ->
                    check(status == PixelCopy.SUCCESS) { "Glass capture failed with $status" }
                    ready.countDown()
                }, view.handler)
            }
        }
        check(ready.await(5, TimeUnit.SECONDS)) { "Missing glass frame" }
        fun at(x: Int, y: Int) = image.getPixel(px(x), px(y))
        check(at(22, 42) == Color.BLACK && at(80, 56) == Color.GREEN) {
            "Glass corner ${at(22, 42).toUInt().toString(16)}, child ${at(80, 56).toUInt().toString(16)}"
        }
        val left = Color.green(at(76, 96))
        val right = Color.green(at(84, 96))
        check(if (blur) left in 10..110 && right in 10..110 else left == 0 && right == 0) {
            "Glass over a black and white edge with blur=$blur gave green channels $left and $right"
        }
        val faded = Color.green(at(92, 8))
        val grouped = Color.green(at(92, 24))
        check(faded in 50..52 && grouped in 50..52) {
            "Expected 20% white behind faded glass, got green=$faded on the panel and $grouped in the group"
        }
        fun checkExposure(visible: Boolean) = onMain {
            check((5 in fields.bindings) == visible) { "Expected the field under glass to be mounted=$visible" }
            check((4 in view.exposedAccessibilityIds()) == visible) {
                "Expected the button under the glass to be exposed=$visible"
            }
        }
        checkExposure(blur)
        if (blur) onMain {
            val edit = fields.bindings.getValue(5).view
            check(edit.requestFocus())
            scene.paint(2, 24f, glass = true)
            fields.sync(false)
            view.onSceneUpdated()
            check(fields.bindings[5]?.view === edit && edit.isFocused) { "Glass paint lost the focused editor" }
            check(4 in view.exposedAccessibilityIds())
            check(scene.nodes.getValue(2).sheetCardColor(Color.WHITE) == Color.TRANSPARENT) {
                "Tinted sheet has an opaque card before drawing"
            }
        }
        if (!toggleGlass) return
        check(blur) { "Start the settings probe with blur enabled and default contrast" }
        val panel = scene.nodes.getValue(2)
        onMain {
            panel.renderDirty = false
            activity.setContentView(View(activity))
            check(panel.renderDirty) { "Detaching the canvas must retire its blur" }
            activity.setContentView(content)
        }
        fun shell(command: String) = android.os.ParcelFileDescriptor.AutoCloseInputStream(
            uiAutomation.executeShellCommand(command),
        ).bufferedReader().use { it.readText().trim() }
        fun awaitPaint(key: String, enabled: Boolean) {
            val limit = SystemClock.uptimeMillis() + 5000
            while (true) {
                var painted = false
                onMain {
                    painted = coverage.lastOrNull() == (!enabled to !enabled) && (5 in fields.bindings) == enabled
                }
                if (painted) break
                check(SystemClock.uptimeMillis() < limit) { "No repaint for $key with blur enabled=$enabled" }
                SystemClock.sleep(50)
            }
            checkExposure(enabled)
        }
        val settings = listOf(
            "global disable_window_blurs" to "1",
            "secure high_text_contrast_enabled" to "1",
        )
        for ((key, value) in settings) {
            check(shell("settings get $key") == "null") { "Use a fresh emulator with $key unset" }
            try {
                shell("settings put $key $value")
                awaitPaint(key, false)
            } finally {
                shell("settings delete $key")
            }
            awaitPaint(key, true)
        }
        onMain {
            check(coverage.all { (a, b) -> a == b }) { "Accessibility saw inconsistent coverage $coverage" }
        }
    }

    private fun quantity() = uiAutomation.rootInActiveWindow
        ?.findAccessibilityNodeInfosByText("Quantity")?.singleOrNull { it.className == "android.widget.EditText" }

    internal fun label(text: String, focusedParent: Boolean = false): AccessibilityNodeInfo {
        val deadline = SystemClock.uptimeMillis() + 5000
        do {
            uiAutomation.rootInActiveWindow?.let { root ->
                find(root, text)?.let { if (!focusedParent || it.parent?.isAccessibilityFocused == true) return it }
            }
            SystemClock.sleep(50)
        } while (SystemClock.uptimeMillis() < deadline)
        error("No visible label $text with focusedParent=$focusedParent")
    }

    private fun find(node: AccessibilityNodeInfo, text: String): AccessibilityNodeInfo? {
        // A link and its text child both expose the same text as a TextView.
        if (node.childCount == 0 && node.className == "android.widget.TextView" && node.text?.toString() == text) {
            return node
        }
        for (i in 0 until node.childCount) {
            val child = node.getChild(i) ?: continue
            find(child, text)?.let { return it }
        }
        return null
    }
}

internal fun probeCanvas(context: Context, scene: SceneState) = ExactCanvasView(
    context, scene, TextMeasurer(context.resources.displayMetrics.density),
    ImageStore(context, context.assets, HttpTransport({ error("no requests") }, false), { it }, {}),
    ExactVectorRenderer(context.assets), ExactThemeState(),
    onPress = { _, _, _ -> }, onScrollReport = { _, _ -> },
    onGestureCommit = { _, _, _, _, _ -> }, onLocalScroll = {},
)

private fun checkBoxClips(context: Context) {
    val density = context.resources.displayMetrics.density
    fun px(dp: Int) = (dp * density).roundToInt()
    val scene = SceneState()
    scene.roots = intArrayOf(1, 3, 5, 10, 12, 14)
    fun box(boxId: Int, left: Float) = SceneNode(boxId).apply {
        x = left
        width = 64f
        height = 64f
        radiusTL = 32f
        radiusTR = 32f
        radiusBR = 32f
        radiusBL = 32f
        clipEnabled = true
        clipW = width
        clipH = height
        children = intArrayOf(boxId + 1)
        scene.nodes[boxId] = this
        scene.nodes[boxId + 1] = SceneNode(boxId + 1).apply {
            parentId = boxId
            width = 64f
            height = 64f
            bgColor = Color.BLUE
        }
    }
    box(1, 0f).children = intArrayOf(2, 18)
    scene.nodes[18] = SceneNode(18).apply {
        kind = KIND_BUTTON
        parentId = 1
        flags = FLAG_PRESSABLE
        width = 8f
        height = 8f
        bgColor = Color.RED
    }
    box(3, 64f).clipEnabled = false
    box(5, 128f).apply {
        radiusTL = Float.MAX_VALUE
        radiusTR = 0f
        radiusBR = 0f
        radiusBL = Float.MAX_VALUE
        borderLeft = 16f
        borderTop = 8f
        clipX = borderLeft
        clipY = borderTop
        clipW = width - clipX
        clipH = height - clipY
    }
    box(10, 192f).apply {
        radiusBR = 0f
        radiusBL = 0f
        borderTop = 8f
        borderRight = 8f
        borderBottom = 8f
        borderLeft = 8f
        borderColorTop = Color.RED
        borderColorRight = Color.RED
        borderColorBottom = Color.RED
        borderColorLeft = Color.RED
        clipX = 8f
        clipY = 8f
        clipW = 48f
        clipH = 48f
    }
    box(12, 256f).apply {
        borderLeft = 16f
        borderColorLeft = Color.RED
        clipX = 16f
        clipW = 48f
    }
    box(14, 320f).apply {
        borderRight = 48f
        borderColorRight = Color.RED
        clipW = width - borderRight
    }
    for (id in listOf(2, 4, 6, 11, 13, 15)) scene.nodes.getValue(id).flags = FLAG_PRESSABLE
    fun canvas(scene: SceneState) = probeCanvas(context, scene)
    val view = canvas(scene)
    val pixels = Bitmap.createBitmap(px(384), px(64), Bitmap.Config.ARGB_8888)
    view.layout(0, 0, pixels.width, pixels.height)
    view.draw(Canvas(pixels))
    val ax = view.accessibilityNodeProvider as CanvasAccessibility
    check(ax.createAccessibilityNodeInfo(18) == null) { "Clipped button in the accessibility tree" }
    check(!ax.performAction(18, AccessibilityNodeInfo.ACTION_CLICK, null))
    check(ax.performAction(2, AccessibilityNodeInfo.ACTION_CLICK, null))
    fun expectPixel(x: Int, y: Int, color: Int) {
        val actual = pixels.getPixel(px(x), px(y))
        check(actual == color) { "At ($x, $y) expected $color, got $actual" }
    }
    fun expect(x: Int, y: Int, color: Int) {
        expectPixel(x, y, color)
        val button = if (color == Color.BLUE) scene.roots[x / 64] + 1 else 0
        val hit = hitTestScene(scene, 0, { null }, x.toFloat(), y.toFloat())
        check(hit.pressableId == button) { "At ($x, $y) hit ${hit.pressableId}, expected $button" }
        val explored = ax.getVirtualViewAt(x * density, y * density)
        check(explored == button || button == 0 && scene.nodes[explored]?.isPressable != true) {
            "At ($x, $y) explored $explored, expected button $button"
        }
    }
    expect(32, 32, Color.BLUE)
    expect(96, 32, Color.BLUE)
    for (x in listOf(2, 62)) for (y in listOf(2, 62)) {
        expect(x, y, Color.TRANSPARENT)
        expect(64 + x, y, Color.BLUE)
    }
    // Both left corners fit at 32 dp. The top-left inner arc has radii (16, 24).
    expect(128 + 18, 10, Color.TRANSPARENT)
    expect(128 + 22, 16, Color.BLUE)
    expect(128 + 2, 32, Color.TRANSPARENT)
    expect(128 + 62, 10, Color.BLUE)
    // The border curves with the two top corners and stays square at the bottom.
    for (x in listOf(2, 62)) {
        expect(192 + x, 2, Color.TRANSPARENT)
        expect(192 + x, 62, Color.RED)
    }
    for (x in listOf(12, 52)) expect(192 + x, 12, Color.RED)
    expect(192 + 18, 18, Color.BLUE)
    // A left border alone ends on an inner arc with radii (16, 32).
    expect(256 + 2, 2, Color.TRANSPARENT)
    expect(256 + 18, 8, Color.RED)
    expect(256 + 22, 16, Color.BLUE)
    expect(256 + 60, 32, Color.BLUE)
    // The left corners do not fit in the remaining 16 dp. Neither the child nor the border may leak.
    expect(320 + 8, 4, Color.TRANSPARENT)
    expect(320 + 8, 32, Color.BLUE)
    expect(320 + 48, 32, Color.RED)

    scene.nodes.getValue(5).apply {
        flags = FLAG_SCROLLS
        contentHeight = 128f
        scrollY = 16f
    }
    pixels.eraseColor(Color.TRANSPARENT)
    view.draw(Canvas(pixels))
    expect(128 + 18, 10, Color.TRANSPARENT)
    expect(128 + 22, 16, Color.BLUE)
    expect(128 + 32, 56, Color.TRANSPARENT)

    val probe = StatusProjection()
    val paint = CanvasPrimitives(density, TextMeasurer(density), ExactVectorRenderer(context.assets), ExactThemeState())
    val root = scene.nodes.getValue(1)
    val badge = scene.nodes.getValue(18)
    scene.readStatus(root, ByteBuffer.wrap(byteArrayOf(0x41)))
    scene.readStatus(badge, ByteBuffer.wrap(byteArrayOf(0x40)))
    fun light() = probe.resolve(scene, view, paint, px(16))
    check(light() == true) // The rounded corner clips the whole badge.
    badge.x = 28f
    check(light() == false)
    root.flags = FLAG_SCROLLS
    // Supply only the height sample normally delivered by the native gesture engine.
    fun field(owner: Any, name: String) =
        owner.javaClass.getDeclaredField(name).apply { isAccessible = true }.get(owner)
    val gestures = checkNotNull(field(view, "gestures"))
    @Suppress("UNCHECKED_CAST")
    val heights = field(gestures, "sheets") as MutableMap<Int, Int>
    @Suppress("UNCHECKED_CAST")
    val samples = field(gestures, "transforms") as MutableMap<Int, GestureController.TransformState>
    samples[99] = GestureController.TransformState().apply { heightOverride = 0f }
    for (id in listOf(root.id, badge.id)) {
        heights[id] = 99
        check(light() == (if (id == root.id) null else true)) { "Ignored height override on $id" }
        heights.clear()
    }
    samples.clear()
    root.scrollY = 12f
    check(light() == true)
    scene.removeStatus(root)
    check(light() == null)

    scene.roots = intArrayOf(1)
    root.flags = 0
    root.children = SceneNode.EMPTY_INTS
    root.opacity = 0.5f
    fun drawShadow(blur: Float, spread: Float = 0f, x: Float = 16f, y: Float = 0f, box: SceneNode = root) {
        val stamp = ByteBuffer.allocate(21).put(0x80.toByte()).putFloat(x).putFloat(y)
            .putFloat(blur).putFloat(spread).putInt(Color.RED)
        stamp.flip()
        with(scene) {
            readShadow(box, stamp)
            indexShadows(false)
        }
        pixels.eraseColor(Color.TRANSPARENT)
        view.draw(Canvas(pixels))
    }
    drawShadow(0f)
    expectPixel(32, 32, Color.TRANSPARENT)
    expectPixel(72, 2, Color.TRANSPARENT)
    fun shadowAlpha() = Color.alpha(pixels.getPixel(px(72), px(32)))
    check(shadowAlpha() in 127..128) { "Shadow alpha was ${shadowAlpha()}" }
    drawShadow(4f)
    check(shadowAlpha() in 124..128) { "Blurred shadow alpha was ${shadowAlpha()}" }

    // Fit the top radii to 56 and 8 before spreading. Only the small corner tapers.
    root.opacity = 1f
    root.radiusTL = 448f
    root.radiusTR = 64f
    root.radiusBL = 0f
    root.radiusBR = 0f
    drawShadow(0f, spread = 32f, x = 128f, y = 32f)
    expectPixel(123, 27, Color.RED)
    expectPixel(214, 10, Color.RED)
    expectPixel(220, 4, Color.TRANSPARENT)

    // The caster is beyond the usual 64 dp scroll margin. Its shadow is in the viewport.
    scene.removeShadow(root)
    root.radiusTL = 0f
    root.radiusTR = 0f
    root.children = intArrayOf(badge.id)
    root.flags = FLAG_SCROLLS
    root.scrollY = 0f
    root.contentHeight = 160f
    badge.y = 140f
    drawShadow(0f, x = 0f, y = -128f, box = badge)
    expectPixel(32, 16, Color.RED)

    val changing = SceneState().apply {
        roots = intArrayOf(1)
        nodes[1] = SceneNode(1).apply {
            width = 100f
            height = 100f
            clipEnabled = true
            clipW = width
            clipH = height
            children = intArrayOf(2)
        }
        nodes[2] = SceneNode(2).apply {
            parentId = 1
            kind = KIND_TEXT
            // The paragraph paints the inline button before clipping its children.
            width = 100f
            height = 100f
            clipEnabled = true
            clipW = width
            clipH = height
            radiusTL = 50f
            fontSize = 9f
            children = intArrayOf(3)
        }
        nodes[3] = SceneNode(3).apply {
            parentId = 2
            kind = KIND_TEXT
            role = ROLE_BUTTON
            flags = FLAG_PRESSABLE
            text = "X"
            fontSize = 9f
        }
    }
    val changingView = canvas(changing)
    changingView.layout(0, 0, px(100), px(100))
    val changingAx = changingView.accessibilityNodeProvider as CanvasAccessibility
    fun expectInline(visible: Boolean) {
        check(changingAx.createAccessibilityNodeInfo(2) != null)
        check((changingAx.createAccessibilityNodeInfo(3) != null) == visible)
        check((changingAx.getVirtualViewAt(3f * density, 5f * density) == 3) == visible)
        check((hitTestScene(changing, 0, { null }, 3f, 5f).pressableId == 3) == visible)
        check(changingAx.performAction(3, AccessibilityNodeInfo.ACTION_CLICK, null) == visible)
    }
    expectInline(true)
    // A paint delta can reveal or hide a button without changing either box.
    for (radius in listOf(50f, 0f)) {
        changing.enableAccessibilityTracking()
        changing.paint(1, radius)
        check(changing.axTopologyChanged)
        changingView.onSceneUpdated()
        expectInline(radius == 0f)
    }

    // The row fits the port but the item overflows it by more than the culling margin.
    scene.roots = intArrayOf(7)
    scene.nodes[7] = SceneNode(7).apply {
        flags = FLAG_SCROLLS
        width = 64f
        height = 64f
        contentWidth = 320f
        children = intArrayOf(8)
    }
    val row = box(8, 0f)
    row.parentId = 7
    row.clipEnabled = false
    scene.nodes.getValue(9).apply {
        x = 256f
        testId = "item"
    }
    val reveal = ByteBuffer.allocate(24).putInt(9).putInt(1).putInt(0).putInt(2).putLong(0)
    view.revealRows(reveal.apply { flip() }, finalBatch = true)
    pixels.eraseColor(Color.TRANSPARENT)
    view.draw(Canvas(pixels))
    expectPixel(32, 32, Color.BLUE)
    check(CanvasAccessibility.hitVirtualAt(scene, 32f, 32f, 64f, 64f) == 9)

    // The window can reuse its pixels after the page shrinks above the keyboard.
    val page = SceneNode(16).apply {
        width = 384f
        height = 32f
        bgColor = Color.WHITE
        children = intArrayOf(17)
    }
    val composer = SceneNode(17).apply {
        parentId = page.id
        width = 64f
        height = 16f
        y = 16f
        bgColor = Color.RED
    }
    scene.roots = intArrayOf(page.id)
    scene.nodes[page.id] = page
    scene.nodes[composer.id] = composer
    pixels.eraseColor(Color.TRANSPARENT)
    view.draw(Canvas(pixels))
    expectPixel(32, 40, Color.TRANSPARENT)
    page.height = 64f
    composer.y = 48f
    view.draw(Canvas(pixels))
    expectPixel(32, 56, Color.RED)
    page.height = 32f
    composer.y = 16f
    view.draw(Canvas(pixels))
    expectPixel(32, 24, Color.RED)
    expectPixel(32, 56, Color.WHITE)

    // A new page can reuse the same node ID without ever filling the canvas.
    page.mountedAt++
    pixels.eraseColor(Color.TRANSPARENT)
    view.draw(Canvas(pixels))
    expectPixel(32, 24, Color.RED)
    expectPixel(32, 56, Color.TRANSPARENT)
}

@Suppress("DEPRECATION")
private fun checkSheetBars(context: Context) {
    val window = checkNotNull(android.app.Dialog(context).window)
    window.applyEdgeToEdge(Color.TRANSPARENT)
    val backdrop = FrameLayout(context)
    val modern = Build.VERSION.SDK_INT >= 30
    val status = if (modern) WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS else View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
    val navigation = if (modern) WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS else View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
    fun checkIcons(dark: Boolean, ground: Int, expected: Int) {
        val luminance = if (ground == Color.TRANSPARENT) null else Color.luminance(ground)
        val bars = sheetBars(SheetBarInsets(2, 2), 2, luminance, narrow = true, darkMode = dark, attached = false)
        backdrop.applySheetBars(window, bars)
        val appearance = if (modern) {
            checkNotNull(window.insetsController).systemBarsAppearance
        } else {
            val flags = window.decorView.systemUiVisibility
            check(flags and View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION != 0)
            flags
        }
        check(appearance and (status or navigation) == expected)
    }
    checkIcons(true, Color.WHITE, navigation)
    val pixels = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888)
    backdrop.layout(0, 0, 4, 4)
    backdrop.draw(Canvas(pixels))
    check(pixels.getPixel(0, 1) == Color.TRANSPARENT && Color.red(pixels.getPixel(0, 2)) == 255)
    checkIcons(false, Color.BLACK, status)
    check(backdrop.background == null)
    checkIcons(false, Color.TRANSPARENT, status or navigation)
    checkIcons(true, Color.TRANSPARENT, 0)
}

internal fun checkDefaultSheetDrag(context: Context) {
    val density = context.resources.displayMetrics.density
    fun px(dp: Int) = (dp * density).roundToInt()
    val state = SheetDetentState().apply { sync("", GRABBER_AUTO) }
    val available = px(800)
    val stops = state.resolveStopsPx(106f, available, density)
    var height = stops.single()
    var requests = 0
    val card = SheetCardLayout(
        context, state, canDrag = { state.canDrag }, canDismiss = { state.canDismiss },
        isBlockedByPredictiveBack = { false },
        resolveStopsPx = { stops },
        availableHeightPx = { available },
        onApplyHeightPx = { height = it },
        onDragDismiss = { requests++ },
    )
    card.syncGrabber(
        state.grabberVisible, android.graphics.Color.BLACK, false,
        state.handleInsetPx(106f, available, density),
    )
    fun exact(size: Int) = View.MeasureSpec.makeMeasureSpec(size, View.MeasureSpec.EXACTLY)
    val navigation = px(24)
    card.setPadding(0, 0, 0, navigation)
    card.measure(exact(px(390)), exact(height + navigation))
    card.layout(0, 0, px(390), height + navigation)
    check(card.detentHeightPx() == stops.single())
    card.animateToSelectedDetent()
    check(!card.isAnimatingToHeight(height)) { "The navigation background changed the selected height" }
    check(!card.isImportantForAccessibility) { "The card exposes an unnamed action around the sheet" }
    check(card.content.top == px(28) && card.content.height == ceil(106f * density).toInt())
    val start = SystemClock.uptimeMillis()
    fun send(action: Int, ms: Long, y: Int) {
        val event = MotionEvent.obtain(start, start + ms, action, card.width / 2f, px(y).toFloat(), 0)
        try {
            check(card.dispatchTouchEvent(event))
        } finally {
            event.recycle()
        }
    }
    send(MotionEvent.ACTION_DOWN, 0, 80)
    send(MotionEvent.ACTION_UP, 10, 80)
    check(requests == 0)
    send(MotionEvent.ACTION_DOWN, 20, 10)
    send(MotionEvent.ACTION_MOVE, 40, 50)
    check(abs(height - (stops.single() - px(40))) <= 1 && requests == 0)
    send(MotionEvent.ACTION_MOVE, 80, 100)
    send(MotionEvent.ACTION_UP, 100, 100)
    check(requests == 1)
}
