@file:Suppress("UNUSED_PARAMETER")

package exact.android

import android.view.KeyEvent

internal const val KEY_SURFACES = false
internal const val KEY = 6

typealias KeyCanvas = StopCanvas
internal typealias KeyHit = PointerHit
internal typealias KeyOwner = ExitOwner
internal typealias KeyEditText = PillEditText

internal inline val SceneNode.takesKeys get() = false
internal val CanvasHitResult.keysId get() = 0
internal fun CanvasHitResult.meetKeys(node: SceneNode) {}

internal fun ExactCanvasView.focusKeys(id: Int) = false
internal inline fun ExactCanvasView.commandKeys(id: Int, blur: Boolean) {
    if (SURFACE_KEYBOARD && blur) blurSurface(id)
}
internal inline fun ExactCanvasView.keysNode(left: Boolean): Int? = null
internal fun ExactCanvasView.syncKeys() {}
internal fun ExactCanvasView.autofocusKeys(dialog: Int) {}
internal inline fun ExactCanvasView.pairKeys(isActive: () -> Boolean, pair: (id: Int, gen: Int, focused: Boolean, send: (String) -> Unit) -> Unit) {}
internal fun SceneState.noteKeys(node: SceneNode, previous: Int?) {}
internal val SceneState.newKeys: MutableList<Int> get() = mutableListOf()
internal fun SceneState.pressKey(canvas: ExactCanvasView, node: SceneNode, event: KeyEvent, releaseOnly: Boolean = false) = false
internal fun SceneState.releaseKey(event: KeyEvent) {}
internal fun KeyEditText.hearKeys(canvas: ExactCanvasView, id: Int) {}
internal fun ExactActivity.dispatchKeyOnOwner(canvas: ExactCanvasView, rev: Long, node: Int, gen: Int, key: String) {}
