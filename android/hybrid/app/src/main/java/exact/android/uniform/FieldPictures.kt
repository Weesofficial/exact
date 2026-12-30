package exact.android

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.text.method.PasswordTransformationMethod
import android.view.View.MeasureSpec
import exact.android.ExactFieldHost.ExactEditText

/**
 * The text fields in scrollers, for whole frames. The renderer shows a picture of each, so that the window draws nothing
 * while they scroll (LLP 1172.023.007 D17).
 */
internal class FieldPictures {
    /** The nodes of all of them, and the editors of those that show. */
    private var nodes = IntArray(8)
    private var count = 0
    private val shown = ArrayList<ExactEditText>()
    private var told = IntArray(0)
    /** What the last one was drawn on. */
    private var paper: Bitmap? = null

    fun clear() {
        count = 0
        shown.clear()
    }

    fun add(node: Int) {
        if (count == nodes.size) nodes = nodes.copyOf(count * 2)
        nodes[count++] = node
    }

    fun show(editor: ExactEditText) {
        shown.add(editor)
    }

    /** Gives the renderer a picture of each field that shows and that it has none of, or that looks different now. */
    fun give(view: Long) {
        if (told.size != count || (0 until count).any { told[it] != nodes[it] }) {
            told = nodes.copyOf(count)
            UniformNative.fields(view, told)
        }
        for (editor in shown) {
            val node = editor.binding ?: continue
            val (width, height) = node.bounds.width to node.bounds.height
            if (width <= 0 || height <= 0) continue
            if (!editor.stale && editor.width == width && editor.height == height && !UniformNative.lacks(view, node.id)) continue
            UniformNative.field(view, node.id, draw(editor, width, height))
        }
    }

    fun rest() {
        paper = null
    }

    internal fun draw(editor: ExactEditText, width: Int, height: Int): Bitmap {
        if (editor.isLayoutRequested || editor.width != width || editor.height != height) {
            editor.measure(
                MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY),
            )
            editor.layout(editor.left, editor.top, editor.left + width, editor.top + height)
        }
        editor.stale = false
        val picture = paper?.takeIf { it.width == width && it.height == height }?.apply { eraseColor(Color.TRANSPARENT) }
            ?: Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).also { paper = it }
        val canvas = Canvas(picture)
        canvas.translate(-editor.scrollX.toFloat(), -editor.scrollY.toFloat())
        editor.draw(canvas)
        return picture
    }
}

/** Whether a picture can stand for it. It has no caret and no selection, and does not hide what is typed. */
internal val ExactEditText.isStill: Boolean
    get() = !isFocused && !hasSelection() && transformationMethod !is PasswordTransformationMethod
