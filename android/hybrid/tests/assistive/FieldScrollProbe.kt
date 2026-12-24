package exact.android

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.RenderNode
import android.graphics.drawable.ColorDrawable
import android.os.Build
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.widget.EditText
import exact.android.images.ImageStore
import kotlin.math.abs
import kotlin.math.roundToInt

internal fun checkFieldScrolling(context: Context, sheet: Boolean = false) {
    val density = context.resources.displayMetrics.density
    fun px(dp: Int) = (dp * density).roundToInt()
    val scene = SceneState()
    scene.roots = intArrayOf(1, 3)
    val port = SceneNode(1).apply {
        flags = FLAG_SCROLLS
        width = 300f
        height = 320f
        contentHeight = 440f
        children = intArrayOf(2)
    }
    scene.nodes[1] = port
    scene.scrollableIds.add(1)
    val hints = FieldHints(0, 0, scrollMarginBottom = 20f)
    scene.nodes[2] = SceneNode(2).apply {
        kind = KIND_FIELD
        parentId = 1
        text = "Editor"
        fieldHints = hints.copy(top = 3f, right = 7f, bottom = 5f, left = 40f)
        y = if (sheet) 4f else 240f
        width = 280f
        height = 48f
    }
    scene.editableIds.add(2)
    val presses = mutableListOf<Int>()
    val holds = mutableListOf<Int>()
    val row = SceneNode(3).apply {
        width = 300f
        height = 96f
        y = port.height
        children = intArrayOf(4)
    }
    val footer = SceneNode(4).apply {
        parentId = row.id
        flags = FLAG_PRESSABLE
        kind = KIND_PRESSABLE
        width = row.width
        height = row.height
        bgColor = android.graphics.Color.BLACK
    }
    scene.nodes[row.id] = row
    scene.nodes[footer.id] = footer
    var dragged = 0
    var dismissals = 0
    val card = if (sheet) {
        val detents = SheetDetentState()
        detents.sync("medium large", GRABBER_AUTO)
        SheetCardLayout(
            context, detents, canDrag = { true }, canDismiss = { true },
            isBlockedByPredictiveBack = { false },
            resolveStopsPx = { intArrayOf(px(420), px(640)) },
            availableHeightPx = { px(640) },
            onApplyHeightPx = { dragged = it },
            onDragDismiss = { dismissals++ },
        )
    } else null
    val content = card?.content ?: FieldScrollLayout(context)
    val root = card ?: content
    lateinit var fields: ExactFieldHost
    val canvas = ExactCanvasView(
        context, scene, TextMeasurer(density),
        ImageStore(context, context.assets, HttpTransport({ error("no requests") }, false), { it }, {}),
        ExactVectorRenderer(context.assets), ExactThemeState(),
        onPress = { _, id, _ -> presses.add(id) },
        onScrollReport = { _, _ -> },
        onGestureCommit = { _, id, _, kind, payload ->
            when (kind) {
                ACTIVATE -> {
                    check(payload == "0,0,0,1")
                    presses.add(id)
                }
                15 -> holds.add(id)
                else -> error("Unexpected gesture $kind")
            }
        },
        onLocalScroll = { fields.sync(false) },
    )
    content.addView(canvas)
    fields = ExactFieldHost(
        context, context.packageName, content, scene, canvas,
        onDispatchText = { _, _, _, _, _, _ -> error("unexpected edit") },
        onDispatchSubmit = { _, _, _, _, _, _ -> error("unexpected submit") },
        onDispatchFocus = { _, _, _, _ -> },
    )
    fun layout() {
        val size = View.MeasureSpec.makeMeasureSpec(px(420), View.MeasureSpec.EXACTLY)
        root.measure(size, size)
        root.layout(0, 0, px(420), px(420))
    }
    fields.sync(false)
    val covered = content.getChildAt(1) as EditText
    check(covered.requestFocus())
    covered.setSelection(6, 3)
    port.flags = FLAG_SCROLLS or FLAG_COVERED
    fields.sync(false)
    check(covered.parent == null)
    port.flags = FLAG_SCROLLS
    fields.sync(false)
    layout()
    val edit = content.getChildAt(1) as EditText
    check(edit !== covered && edit.isFocused)
    check(!edit.includeFontPadding)
    check(edit.paddingLeft == px(40) && edit.paddingRight == px(47) - px(40))
    check(edit.paddingTop == px(3) && edit.paddingBottom == px(8) - px(3))
    scene.nodes.getValue(2).fieldHints = hints
    scene.revision++
    fields.sync(false)
    layout()
    check(content.getChildAt(1) === edit && edit.isFocused && edit.maxLines == 1)
    check(edit.includeFontPadding)
    check(edit.paddingLeft == 0 && edit.paddingRight == 0 && edit.paddingTop == 0 && edit.paddingBottom == 0)
    check(edit.selectionStart == 6 && edit.selectionEnd == 3) {
        "Remount or padding change collapsed the backward selection"
    }
    check(edit.requestFocus())
    class Stroke(val y: Float, val x: Int = 100) {
        private val start = SystemClock.uptimeMillis()
        fun send(action: Int, t: Long, dy: Int, dx: Int = 0, returnToStart: Boolean = false) {
            val event = MotionEvent.obtain(start, start + t, action, px(x + dx).toFloat(), y + dy, 0)
            try {
                if (returnToStart) event.addBatch(start + t + 1, px(x).toFloat(), y, 1f, 1f, 0)
                event.source = InputDevice.SOURCE_TOUCHSCREEN
                check(root.dispatchTouchEvent(event))
            } finally {
                event.recycle()
            }
            layout()
        }
    }
    fun drag(
        distance: Int,
        delay: Long = 0,
        across: Int = 0,
        firstPx: Int = px(distance / 2),
        holdBeforeRelease: Long? = null,
    ): Int = with(Stroke((edit.top + edit.bottom) * 0.5f)) {
        send(MotionEvent.ACTION_DOWN, 0, 0)
        send(MotionEvent.ACTION_MOVE, delay + 20, firstPx, across / 2)
        send(MotionEvent.ACTION_MOVE, delay + 40, px(distance), across)
        val height = dragged
        val end = if (holdBeforeRelease == null) MotionEvent.ACTION_CANCEL else MotionEvent.ACTION_UP
        send(end, delay + 60 + (holdBeforeRelease ?: 0), px(distance), across)
        card?.cancelDetentAnimation()
        height
    }
    val slop = ViewConfiguration.get(context).scaledTouchSlop
    fun scrollDistance(dp: Int) = (px(dp) - slop) / density
    if (sheet) {
        // The sheet owns the top band even when a move lands exactly on the threshold.
        for (first in listOf(slop, slop + px(8))) {
            dragged = 0
            val height = drag(-64, firstPx = -first)
            check(port.scrollY == 0f && abs(height - px(484)) <= 1) {
                "First move $first px scrolled the form by ${port.scrollY} and sized the sheet to $height"
            }
        }
        // A quick pull dismisses the sheet only if the finger lifts while still moving.
        check(abs(drag(48, holdBeforeRelease = 500) - px(372)) <= 1)
        check(dismissals == 0)
        drag(48, holdBeforeRelease = 0)
        check(dismissals == 1)
        scene.nodes[2]!!.y = 240f
        scene.revision++
        fields.sync(false)
        layout()
    }
    drag(-64, delay = ViewConfiguration.getLongPressTimeout().toLong())
    check(port.scrollY == 0f)
    drag(-64, across = 96)
    check(port.scrollY == 0f)
    drag(-64)
    check(abs(port.scrollY - scrollDistance(64)) < 1f) { "A drag from the field moved the form by ${port.scrollY}" }
    drag(64)
    check(abs(port.scrollY) < 1f)
    port.height = 200f
    row.y = port.height
    for (height in listOf(32f, 48f)) {
        scene.nodes.getValue(2).height = height
        scene.revision++
        fields.sync(false)
        layout()
        check(edit.parent === content && edit.isFocused && abs(edit.bottom - px(180)) <= 1) {
            "Expected 20 dp below the ${height} dp editor at offset ${port.scrollY}"
        }
    }
    val beforeDrag = port.scrollY
    drag(32)
    check(abs(beforeDrag - port.scrollY - scrollDistance(32)) < 1f) { "Focus overrode a later drag" }
    fun tap(travel: Int, hold: SceneNode? = null) = with(Stroke(px(248).toFloat())) {
        send(MotionEvent.ACTION_DOWN, 0, 0)
        send(MotionEvent.ACTION_MOVE, 10, px(travel), returnToStart = true)
        if (hold != null) canvas.commitGesture(hold.id, 15, "")
        send(MotionEvent.ACTION_UP, 20, 0)
    }
    tap(32)
    check(presses.isEmpty()) { "A move out and back in one batch pressed the footer" }
    tap(1, hold = footer)
    tap(1, hold = row)
    check(holds == listOf(footer.id, row.id) && presses.isEmpty()) {
        "Holding the footer and its row delivered holds $holds and taps $presses"
    }
    tap(1)
    check(presses == listOf(footer.id))

    val clear = SceneNode(5).apply {
        parentId = port.id
        flags = FLAG_PRESSABLE
        kind = KIND_PRESSABLE
        x = 208f
        y = scene.nodes.getValue(2).y
        width = 72f
        height = 48f
    }
    scene.nodes[clear.id] = clear
    fun tapField(x: Int = 244) = with(Stroke(edit.top + px(16).toFloat(), x)) {
        presses.clear()
        edit.clearFocus()
        check(!edit.isFocused)
        send(MotionEvent.ACTION_DOWN, 0, 0)
        send(MotionEvent.ACTION_UP, 20, 0)
    }
    port.children = intArrayOf(2, clear.id)
    edit.translationX = px(20).toFloat()
    tapField(210)
    edit.translationX = 0f
    check(presses == listOf(clear.id) && !edit.isFocused) { "Translated field took the button tap" }
    tapField()
    check(presses == listOf(clear.id) && !edit.isFocused) { "The editor took the button's tap" }
    port.children = intArrayOf(clear.id, 2)
    tapField()
    check(presses.isEmpty() && edit.isFocused) { "The top editor missed the tap" }
    port.children = intArrayOf(2)
    scene.nodes.remove(clear.id)

    val field = scene.nodes.getValue(2)
    // Round the field's edge down by a quarter pixel, first on the field and then on its parent.
    for (node in listOf(field, port)) {
        node.x = (px(10) + 0.25f) / density
        fields.sync(false)
        layout()
        tapField(10)
        check(edit.isFocused && presses.isEmpty()) { "The editor missed the first pixel of ${node.id}" }
        node.x = 0f
    }
    fields.sync(false)
    layout()
    field.layoutSample = doubleArrayOf(60.0, field.y.toDouble(), field.width.toDouble(), field.height.toDouble())
    check(field.shownX != field.x)
    tapField(20)
    check(edit.isFocused && presses.isEmpty()) { "The editor missed a tap during layout motion" }
    field.layoutSample = null

    port.flags = FLAG_SCROLLS or FLAG_PRESSABLE
    for (flags in listOf(FLAG_DISABLED, 0)) {
        field.flags = flags
        fields.sync(false)
        layout()
        tapField()
        check(presses.isEmpty() && edit.isFocused == !field.isDisabled)
        val hit = canvas.hitTest(244f, edit.top / density + 16f)
        check(hit.pressableId == 0 && hit.scrollId == port.id) {
            "The field hit selected press ${hit.pressableId} and scroller ${hit.scrollId}"
        }
    }
    port.flags = FLAG_SCROLLS

    // Half of the editor crosses a fixed header. Only the native view paints green.
    port.y = 56f
    row.y = port.y + port.height
    scene.nodes.getValue(2).y = 16f
    port.scrollY = 40f
    fields.sync(false)
    layout()
    check(abs(edit.top - px(32)) <= 1 && edit.isFocused)
    edit.setBackgroundColor(Color.GREEN)
    val pixels = Bitmap.createBitmap(px(80), px(96), Bitmap.Config.ARGB_8888)
    val target = Canvas(pixels)
    pixels.eraseColor(Color.RED)
    content.draw(target)
    val headerClear = pixels.getPixel(px(64), px(48)) == Color.RED
    pixels.eraseColor(Color.RED)
    canvas.draw(target)
    val inContent = pixels.getPixel(px(64), px(64)) == Color.GREEN
    check(headerClear && inContent) { "Header clear: $headerClear, editor in scroll content: $inContent" }
    val down = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, px(64).toFloat(), px(16).toFloat(), 0)
    try {
        check(!edit.dispatchTouchEvent(down)) { "Clipped editor took a header tap" }
    } finally {
        down.recycle()
    }
    port.scrollY = 0f
    fields.sync(false)
    layout()
    check(edit.clipBounds == null && edit.isFocused && abs(edit.top - px(72)) <= 1)

    if (Build.VERSION.SDK_INT >= 31 && android.animation.ValueAnimator.areAnimatorsEnabled()) {
        // The unattached editor draws directly into its parent's recording.
        // A screen-sized recording would stretch the fixed header too.
        for (bottom in listOf(false, true)) {
            port.scrollY = if (bottom) port.maxScrollY else 0f
            scene.nodes.getValue(2).y = if (bottom) 376f else 16f
            fields.sync(false)
            layout()
            val start = SystemClock.uptimeMillis()
            fun pull(action: Int, ms: Long, y: Int) {
                val event = MotionEvent.obtain(start, start + ms, action, px(290).toFloat(), px(y).toFloat(), 0)
                try {
                    check(canvas.onTouchEvent(event))
                } finally {
                    event.recycle()
                }
            }
            pull(MotionEvent.ACTION_DOWN, 0, 156)
            pull(MotionEvent.ACTION_MOVE, 20, if (bottom) 100 else 212)
            var draws = 0
            edit.background = object : ColorDrawable(Color.GREEN) {
                override fun draw(target: Canvas) {
                    check(target.width == px(300) && target.height == px(200)) {
                        "Editor drawn in ${target.width} by ${target.height} outside its viewport"
                    }
                    draws++
                    super.draw(target)
                }
            }
            val frame = RenderNode("frame")
            val recording = frame.beginRecording(content.width, content.height)
            try {
                content.draw(recording)
            } finally {
                frame.endRecording()
                pull(MotionEvent.ACTION_CANCEL, 40, 156)
            }
            check(draws == 1) { "Expected one editor in the stretched viewport, saw $draws" }
        }
    }
}
