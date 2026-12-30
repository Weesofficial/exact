@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.graphics.Canvas
import android.view.ViewGroup

// UNIFORM guards each call.
internal const val UNIFORM = false
internal typealias UniformPage = Unit

// The scene asks for its page in every app, and a build leaves this class out.
@Suppress("NOTHING_TO_INLINE")
internal inline fun uniformPage() {}
internal val UniformPage.draws: Boolean get() = false
internal fun bundledFont(face: Int, size: Float): android.graphics.fonts.Font? = null
internal fun UniformPage.prepare(cache: java.io.File) {}
internal fun UniformPage.join(session: Long, cache: java.io.File) {}
internal fun UniformPage.close() {}
internal fun UniformPage.pictureArrived() {}
internal fun UniformPage.draw(view: ExactCanvasView, canvas: Canvas, ground: Int) = false
internal fun UniformPage.beneath(view: ExactCanvasView, parent: ViewGroup) {}
internal fun UniformPage.redraws(view: ExactCanvasView) = false
internal fun UniformPage.shows(view: ExactCanvasView?) = false
internal fun UniformPage.body(view: ExactCanvasView, canvas: Canvas, node: SceneNode) = false
