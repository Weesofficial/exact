package android.view

class InputDevice {
    companion object {
        const val SOURCE_CLASS_POINTER = 2
        const val SOURCE_STYLUS = 16386
        const val SOURCE_MOUSE = 8194
    }
}

class ViewConfiguration {
    val scaledHorizontalScrollFactor = 60f
    val scaledVerticalScrollFactor = 80f
    companion object { fun get(context: android.content.Context) = ViewConfiguration() }
}

class MotionEvent(val actionMasked: Int, vararg val points: Pair<Int, Float>) {
    val x get() = getX(0)
    val y get() = getY(0)
    val actionIndex = if (actionMasked == ACTION_POINTER_DOWN) points.lastIndex else 0
    var tools = IntArray(points.size)
    fun getToolType(index: Int) = tools[index]
    var buttonState = 0
    var metaState = 0
    var history = floatArrayOf()
    val historySize get() = history.size
    fun getX(i: Int) = points[i].second
    fun getY(i: Int) = 80f
    fun getPointerId(i: Int) = points[i].first
    fun findPointerIndex(id: Int) = points.indexOfFirst { it.first == id }
    fun getHistoricalX(i: Int, j: Int): Float = history[j]
    fun getHistoricalY(i: Int, j: Int): Float = getY(i)
    fun getAxisValue(axis: Int) = if (axis == AXIS_VSCROLL) 1f else 0f
    fun recycle() {}
    fun isFromSource(source: Int) = source != InputDevice.SOURCE_MOUSE || tools.firstOrNull() != 2
    companion object {
        fun obtain(down: Long, now: Long, action: Int, x: Float, y: Float, meta: Int) = MotionEvent(action, 0 to x)
        const val ACTION_DOWN = 0
        const val ACTION_UP = 1
        const val ACTION_MOVE = 2
        const val ACTION_CANCEL = 3
        const val ACTION_POINTER_DOWN = 5
        const val ACTION_POINTER_UP = 6
        const val ACTION_HOVER_MOVE = 7
        const val ACTION_SCROLL = 8
        const val ACTION_HOVER_ENTER = 9
        const val ACTION_HOVER_EXIT = 10
        const val AXIS_VSCROLL = 9
        const val AXIS_HSCROLL = 10
    }
}

open class View(val context: android.content.Context) {
    companion object {
        const val ACCESSIBILITY_LIVE_REGION_POLITE = 1
        const val FOCUS_BACKWARD = 1
        const val FOCUS_FORWARD = 2
    }
    fun interface OnTouchListener { fun onTouch(view: View, event: MotionEvent): Boolean }
    var listener: OnTouchListener? = null
    fun setOnTouchListener(next: OnTouchListener?) { listener = next }
    open fun dispatchGenericMotionEvent(event: MotionEvent) = false
    val windowToken = Any()
    val rootView get() = this
    fun findFocus(): View? = takeIf { isFocused }
    fun hasWindowFocus() = true
    fun post(run: Runnable): Boolean { run.run(); return true }
    open fun onCheckIsTextEditor() = false
    open fun onCreateInputConnection(info: android.view.inputmethod.EditorInfo): android.view.inputmethod.InputConnection? = null
    var isFocused = false
    protected open fun onFocusChanged(gained: Boolean, direction: Int, from: android.graphics.Rect?) {}
    fun clearFocus() {
        isFocused = false
        onFocusChanged(false, 0, null)
    }
    fun requestFocus(): Boolean {
        isFocused = true
        return true
    }
    /** What Android's focus search finds in each direction. */
    val stops = HashMap<Int, View>()
    fun focusSearch(direction: Int): View? = stops[direction]
    open fun requestFocus(direction: Int) = requestFocus()
    open fun draw(canvas: android.graphics.Canvas) {}
    var invalidations = 0
    fun invalidate() { invalidations++ }
}

class TextureView(activity: android.app.Activity) {
    var surfaceTextureListener: Any? = null
    var isOpaque = true
    var frames = 0
    var width = 0
    var height = 0

    fun layout(l: Int, t: Int, r: Int, b: Int) {
        width = r - l
        height = b - t
    }

    fun draw(canvas: android.graphics.Canvas) {
        frames++
        if (!canvas.empty) canvas.pixels = listOf(width, height)
    }
}
