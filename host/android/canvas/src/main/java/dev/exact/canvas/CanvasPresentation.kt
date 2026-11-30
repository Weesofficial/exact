package dev.exact.canvas

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.Rect
import android.graphics.RenderNode
import android.os.Handler
import android.view.PixelCopy
import android.view.Surface
import android.view.SurfaceView
import android.view.View

/** Readiness of one window attachment. A discarded picture shows the fallback until a fresh frame arrives. */
internal class CanvasPresentation {
    var ready = false
        private set
    var awaitingFrame = false
        private set
    var failed = false
    var taped = false
        private set
    private var submitted: Long? = null

    fun attach() {
        clear()
        failed = false
    }

    fun clear() {
        ready = false
        submitted = null
    }

    fun freeze() {
        clear()
        awaitingFrame = false
        failed = false
        taped = true
    }

    fun discard() {
        clear()
        awaitingFrame = true
    }

    fun firstFrame() {
        ready = true
        awaitingFrame = false
        failed = false
        submitted = null
    }

    fun bufferFrame() { awaitingFrame = false; failed = false }

    /** -1: return to buffers; 0: keep the retained image; 1: reveal the surface.
     * Status 2 starts the deadline: a complete frame has been submitted. */
    fun observe(status: Int, now: Long): Int {
        if (status == 1) { firstFrame(); return 1 }
        if (status == 2 && submitted == null) submitted = now
        if (status < 0 || submitted?.let { now - it >= 2000 } == true) {
            failed = true
            return -1
        }
        return 0
    }

    fun canAttach(hasImage: Boolean): Boolean = hasImage && !failed

    /** Whether a window that presented reads [status] 0, preparing, again: the host was replaced (a reload, an
     * activated update) and a new canvas has the window. The retained image covers it again, and its status is
     * observed again, until that canvas presents or is refused. */
    fun replaced(status: Int): Boolean {
        if (!ready || status != 0) return false
        clear()
        return true
    }
}

internal fun drawBitmapFit(c: Canvas, bmp: Bitmap?, w: Int, h: Int, src: Rect, dst: Rect, paint: Paint) {
    if (bmp == null) c.drawColor(Color.TRANSPARENT, PorterDuff.Mode.CLEAR)
    else {
        src.set(0, 0, bmp.width, bmp.height); dst.set(0, 0, w, h)
        c.drawBitmap(bmp, src, dst, paint)
    }
}

internal fun drawCanvasSnapshot(
    node: RenderNode,
    w: Int,
    h: Int,
    bmp: Bitmap?,
    src: Rect,
    dst: Rect,
    paint: Paint,
) {
    if (w <= 0 || h <= 0) return
    node.setPosition(0, 0, w, h)
    val c = node.beginRecording(w, h)
    drawBitmapFit(c, bmp, w, h, src, dst, paint)
    node.endRecording()
}

internal fun applyCanvasFrameRate(view: View, surface: Surface?, fps: Float) {
    if (view is SurfaceView && surface != null && surface.isValid && android.os.Build.VERSION.SDK_INT >= 30) {
        try {
            // AOSP's RefreshRateSelector suppresses touch boost for Default votes; a canvas cap keeps its rate.
            surface.setFrameRate(fps, Surface.FRAME_RATE_COMPATIBILITY_DEFAULT)
        } catch (_: IllegalArgumentException) {}
    } else if (android.os.Build.VERSION.SDK_INT >= 35) {
        view.requestedFrameRate = if (fps > 0f) fps else View.REQUESTED_FRAME_RATE_CATEGORY_DEFAULT
    }
}

internal fun copySurface(id: Int, view: SurfaceView, w: Int, h: Int, handler: Handler, done: (Bitmap?) -> Unit) {
    val bitmap = Bitmap.createBitmap(w.coerceAtLeast(1), h.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
    val finished: (Int) -> Unit = { result ->
        if (result == PixelCopy.SUCCESS) done(bitmap)
        else {
            bitmap.recycle()
            android.util.Log.w("exact", "canvas $id snapshot failed: $result; waiting for a fresh buffer")
            done(null)
        }
    }
    try { PixelCopy.request(view, bitmap, finished, handler) }
    catch (_: IllegalArgumentException) { finished(PixelCopy.ERROR_SOURCE_INVALID) }
}
