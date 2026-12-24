package exact.android

import android.graphics.Matrix
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Region
import android.graphics.RegionIterator
import android.text.StaticLayout
import kotlin.math.roundToInt

internal const val INLINE_CONTROLS = true
internal const val INLINE_AX_FLAGS = FLAG_PRESSABLE

// Even a single leaf edit can move every following control in the paragraph.
internal fun SceneState.invalidateInlineLayout(node: SceneNode) {
    if (node.kind != KIND_TEXT || node.children.isEmpty()) return
    node.cachedLayout = null
    axTopologyChanged = true
}

// A selection across a break fills the rest of the line. Clip each line to its
// advance and preserve disjoint rectangles at changes in writing direction.
private fun StaticLayout.fragments(start: Int, end: Int, visit: (RectF) -> Unit) {
    val path = Path()
    val region = Region()
    val box = Rect()
    val scale = paint.density
    for (line in getLineForOffset(start)..getLineForOffset(end - 1)) {
        val from = maxOf(start, getLineStart(line))
        val visible = if (getEllipsisCount(line) > 0) {
            getLineStart(line) + getEllipsisStart(line)
        } else getLineVisibleEnd(line)
        val to = minOf(end, visible)
        if (from >= to) continue
        getSelectionPath(from, to, path)
        val clip = Region(
            getLineLeft(line).roundToInt(), getLineTop(line),
            getLineRight(line).roundToInt(), getLineBottom(line),
        )
        if (!region.setPath(path, clip)) continue
        val parts = RegionIterator(region)
        while (parts.next(box)) {
            visit(RectF(box.left / scale, box.top / scale, box.right / scale, box.bottom / scale))
        }
    }
}

private fun SceneState.inlineFragments(node: SceneNode, view: ExactCanvasView?, visit: (SceneNode, RectF) -> Unit) {
    // Accessibility may ask before the first draw. Populate the same layout the canvas will use.
    val glyphs = if (node.cachedLayout == null) tier2.inlineSelection(node.id) else null
    if (node.cachedLayout == null && glyphs == null && view != null) {
        val canvas = view.primitives
        val width = node.fieldHints?.let { node.width - it.left - it.right } ?: node.width
        canvas.drawParagraph(null, this, node, width * canvas.density, canvas.themeState.onSurfaceArgb(view.isDarkMode))
    }
    val layout = node.cachedLayout
    if (layout == null && glyphs == null) return
    val edges = node.fieldHints
    inlineRanges(node, glyphs != null) { action, start, offset ->
        if (glyphs != null) {
            for (rect in glyphs(start, offset)) visit(action, rect)
        } else if (layout != null) {
            layout.fragments(start, offset) { rect ->
                if (edges != null) rect.offset(edges.left, edges.top)
                visit(action, rect)
            }
        }
    }
}

internal fun SceneState.inlineRanges(
    node: SceneNode, utf8: Boolean, visit: (SceneNode, Int, Int) -> Unit,
) {
    var offset = 0
    textRuns(node, accessible = false) { run, _ ->
        val start = offset
        offset += if (!utf8) run.text.length else run.text.encodeToByteArray().size
        if (utf8 && run.inert) return@textRuns
        var action = run
        while (!action.isPressable) {
            if (action.parentId == node.id) return@textRuns
            action = nodes[action.parentId] ?: return@textRuns
        }
        if (action.inert || action.opacity <= 0f) return@textRuns
        visit(action, start, offset)
    }
}

internal fun SceneState.inlineHit(node: SceneNode, x: Float, y: Float, accessible: Boolean): Pair<SceneNode, RectF>? {
    var hit: Pair<SceneNode, RectF>? = null
    inlineFragments(node, null) { action, rect ->
        if (rect.contains(x, y) && !action.isPointerNone &&
            (if (accessible) !isEffectivelyAxHidden(action.id) else !action.isDisabled)
        ) hit = action to rect
    }
    return hit
}

internal fun CanvasHitResult.pressInline(
    scene: SceneState, node: SceneNode, sx: Float, sy: Float, x: Float, y: Float,
): Boolean {
    if (node.kind != KIND_TEXT || node.children.isEmpty() || node.inert || node.isPointerNone || node.isDisabled) return false
    if (node.clipEnabled && (x !in node.clipX..node.clipX + node.clipW || y !in node.clipY..node.clipY + node.clipH)) return false
    val (action, rect) = scene.inlineHit(node, x, y, accessible = false) ?: return false
    press(action, sx + rect.left, sy + rect.top, x - rect.left, y - rect.top, rect.height())
    pressableW = rect.width()
    hitAny = true
    include(action)
    include(node)
    return true
}

internal fun CanvasAccessibility.collectInline(
    view: ExactCanvasView, scene: SceneState,
    node: SceneNode, matrix: Matrix, left: Int, top: Int, right: Int, bottom: Int,
): Boolean {
    if (node.kind != KIND_TEXT || node.children.isEmpty()) return false
    val density = view.primitives.density
    val clip = Rect(left, top, right, bottom)
    val bounds = linkedMapOf<Int, Rect>()
    scene.inlineFragments(node, view) { action, rect ->
        if (scene.isEffectivelyAxHidden(action.id)) return@inlineFragments
        if (node.clipEnabled && !rect.intersect(node.clipX, node.clipY, node.clipX + node.clipW, node.clipY + node.clipH)) {
            return@inlineFragments
        }
        if (ROUNDED_CLIPS) matrix.mapInlineFragment(rect, density) else matrix.mapRect(rect)
        val pixels = Rect(
            (rect.left * density).roundToInt(), (rect.top * density).roundToInt(),
            (rect.right * density).roundToInt(), (rect.bottom * density).roundToInt(),
        )
        if (!pixels.intersect(clip)) return@inlineFragments
        if (scene.coveredByLaterSibling(
                node.id, pixels.left / density, pixels.top / density, pixels.right / density, pixels.bottom / density,
                view::gestureTransform, view.height / density, view.renderRootOverride, forAccessibility = true,
                hiddenReorderRowId = view.hiddenReorderRowId(),
            )
        ) return@inlineFragments
        bounds.getOrPut(action.id) { Rect() }.union(pixels)
    }
    for ((id, rect) in bounds) {
        rect.offset(screenLoc[0], screenLoc[1])
        absRects[id] = CanvasAccessibility.VisibleRect(node.id, rect)
        childIds.getOrPut(node.id) { ArrayList() }.add(id)
    }
    return true
}
