package exact.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.RectF
import android.util.SparseArray
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.widget.EditText
import exact.android.ExactFieldHost.ExactEditText
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlin.math.sign
import kotlin.math.sin

/** Whether a frame can scale, fade or move a node between two scenes. */
internal const val NODE_TRANSFORMS = GESTURE_TRANSFORMS || PRESS_FEEDBACK || HOVER_LOOK || SCROLL_ZOOM

/** Whether a frame can move an editor between two scenes. */
internal const val FIELD_MOTION = NODE_TRANSFORMS || LAYOUT_MOTION

// Walk from the editor toward the surface. Each viewport clips in editor
// coordinates, before its own position is added to the running origin.
/** With [open] the caller clips on the canvas in each ancestor’s own coordinates. */
internal class FieldPlacement(val turns: Boolean = false, private val open: Boolean = false) {
    var x = 0f
    var y = 0f
    var scale = 1f
    var scaleY = 1f
    /** The angle in degrees around ([x], [y]). It stays 0 without [turns], as a field takes no angle. */
    var turn = 0f
    var alpha = 1f
    var portScale = 1f
    var portScaleY = 1f
    var port = 0
    var portX = 0f
    var portY = 0f
    var left = 0f
    var top = 0f
    var right = 0f
    var bottom = 0f

    inline fun resolve(
        scene: SceneState, field: SceneNode, root: Int, density: Float,
        transformFor: (Int) -> GestureController.TransformState? = { null },
    ): Boolean {
        scale = 1f
        scaleY = 1f
        turn = 0f
        alpha = 1f
        x = 0f
        y = 0f
        port = 0
        left = 0f
        top = 0f
        right = field.width
        bottom = field.height
        var node = field
        for (depth in 0 until scene.nodes.size) {
            // The scene can turn a box in an app that has none of these.
            val sample = if (NODE_TRANSFORMS || turns) transformFor(node.id) else null
            alpha *= sample.drawnOpacity(node.opacity)
            if (node.isDialogRoot && node.id != root) return false
            if (sample != null) {
                val (byX, byY) = sample.factors
                x = x * byX + node.shownWidth * 0.5f * (1f - byX) + sample.tx
                y = y * byY + sample.heightOr(node.shownHeight) * 0.5f * (1f - byY) + sample.ty
                grow(byX, byY)
                if (turns && sample.rotateDeg != 0f) {
                    turnBy(sample.rotateDeg, node.shownWidth * 0.5f + sample.tx, sample.heightOr(node.shownHeight) * 0.5f + sample.ty)
                }
                if (scale == 0f || scaleY == 0f) return false
            }
            // The canvas of a dialog has its origin where the layout put the root.
            if (node.id == root) return true
            x += node.shownX + scene.transforms.dx(node) + (scene.columnOf(node.id)?.colX ?: 0f)
            y += node.shownY + scene.transforms.dy(node)
            if (node.parentId == 0) return root == 0
            node = scene.nodes[node.parentId] ?: return false
            if (node.isCovered) return false
            if (node.isScrollable) {
                if (port == 0) {
                    port = node.id
                    portX = x
                    portY = y
                    portScale = scale
                    portScaleY = scaleY
                }
                x -= (scene.shownScrollX(node) * density).roundToInt() / density
                y -= (scene.shownScrollY(node) * density).roundToInt() / density
                intersect(0f, 0f, node.shownWidth, node.shownHeight)
            } else if (node.clipEnabled) {
                intersect(node.clipX, node.clipY, node.shownClipW, node.shownClipH)
            }
        }
        return false
    }

    fun grow(byX: Float, byY: Float) {
        if (turn == 0f) {
            scale *= byX
            scaleY *= byY
            return
        }
        // Each side keeps its length. Unequal factors also shear a tilted box, which a view cannot show.
        val (c, s) = heading()
        turn = Math.toDegrees(atan2(byY * s, byX * c).toDouble()).toFloat()
        scale *= hypot(byX * c, byY * s)
        scaleY *= hypot(byX * s, byY * c) * sign(byX * byY)
    }

    fun turnBy(angle: Float, cx: Float, cy: Float) {
        val (dx, dy) = x - cx to y - cy
        val (c, s) = heading(angle)
        x = cx + dx * c - dy * s
        y = cy + dx * s + dy * c
        turn += angle
    }

    private fun heading(angle: Float = turn): Pair<Float, Float> {
        val radians = Math.toRadians(angle.toDouble())
        return cos(radians).toFloat() to sin(radians).toFloat()
    }

    /** Where a point of the box is on the surface. */
    fun shown(px: Float, py: Float): Pair<Float, Float> {
        val (c, s) = heading()
        return x + px * scale * c - py * scaleY * s to y + px * scale * s + py * scaleY * c
    }

    /** Where a point of the surface is in the box. */
    fun unshown(px: Float, py: Float): Pair<Float, Float> {
        val (c, s) = heading()
        return ((px - x) * c + (py - y) * s) / scale to ((py - y) * c - (px - x) * s) / scaleY
    }

    /** The upright box on the surface around a part of the box. */
    fun around(l: Float, t: Float, r: Float, b: Float): RectF = bounds(l, t, r, b, ::shown)

    private fun intersect(l: Float, t: Float, w: Float, h: Float) {
        if (open) return
        if (turn == 0f) {
            // Every frame that moves a field comes here, so this makes no objects. A negative factor swaps the edges.
            val x1 = (l - x) / scale
            val x2 = (l + w - x) / scale
            val y1 = (t - y) / scaleY
            val y2 = (t + h - y) / scaleY
            left = maxOf(left, minOf(x1, x2))
            top = maxOf(top, minOf(y1, y2))
            right = minOf(right, maxOf(x1, x2))
            bottom = minOf(bottom, maxOf(y1, y2))
            return
        }
        val port = bounds(l, t, l + w, t + h, ::unshown)
        left = maxOf(left, port.left)
        top = maxOf(top, port.top)
        right = minOf(right, port.right)
        bottom = minOf(bottom, port.bottom)
    }

    /** An angle or a negative factor can make any corner the first one. */
    private inline fun bounds(l: Float, t: Float, r: Float, b: Float, at: (Float, Float) -> Pair<Float, Float>): RectF {
        val (x1, y1) = at(l, t)
        val (x2, y2) = at(r, b)
        val (x3, y3) = at(r, t)
        val (x4, y4) = at(l, b)
        return RectF(minOf(x1, x2, minOf(x3, x4)), minOf(y1, y2, minOf(y3, y4)), maxOf(x1, x2, maxOf(x3, x4)), maxOf(y1, y2, maxOf(y3, y4)))
    }
}

// Remember each viewport for this focus only. A scroll report or edit with the
// same geometry must leave the user's offset alone.
internal class FieldFocus(private val id: Int, private val generation: Int) {
    private var revision = -1L
    private var fieldHeight = 0f
    private var marginTop = 0f
    private var marginBottom = 0f
    private val heights = HashMap<Int, Pair<Int, Float>>(2)

    inline fun reveal(scene: SceneState, root: Int, crossinline scroll: (SceneNode, Float) -> Unit): Boolean {
        if (revision == scene.revision) return false
        revision = scene.revision
        return scene.keyboardMotion.settled { fit(scene, root) { node, y -> scroll(node, y) } }
    }

    private inline fun fit(scene: SceneState, root: Int, scroll: (SceneNode, Float) -> Unit): Boolean {
        val field = scene.nodes[id] ?: return false
        if (field.isDisabled || field.width <= 0f || field.height <= 0f ||
            !isCanvasTargetLive(scene, id, generation, root)
        ) return false
        val above = (field.fieldHints?.scrollMarginTop ?: 0f).coerceAtLeast(0f)
        val below = (field.fieldHints?.scrollMarginBottom ?: 0f).coerceAtLeast(0f)
        if (field.height != fieldHeight || above != marginTop || below != marginBottom) {
            heights.clear()
            fieldHeight = field.height
            marginTop = above
            marginBottom = below
        }
        var node = field
        var top = 0f
        var moved = false
        while (node.id != root) {
            top += node.y + scene.transforms.dy(node)
            node = scene.nodes[node.parentId] ?: break
            if (!node.isScrollable) continue
            val seen = heights[node.id]
            if (seen?.first != node.generation || seen.second != node.height) {
                heights[node.id] = node.generation to node.height
                if (node.canScrollY && node.height > 0f && !node.inert) {
                    // Fit the editor first, then the message below it, then the top margin.
                    val space = (node.height - field.height - below).coerceAtLeast(0f)
                    val y = node.scrollY.coerceIn(top - space, top - minOf(above, space))
                        .coerceIn(0f, node.maxScrollY)
                    if (y != node.scrollY) {
                        scroll(node, y)
                        moved = true
                    }
                }
            }
            top -= scene.shownScrollY(node)
        }
        return moved
    }
}

// A policy change on a wrapper can invalidate the original DOWN even
// when the wrapper is neither a scroller nor a pan target.
internal class HandoffTarget(node: SceneNode) {
    val id = node.id
    val generation = node.generation
    private val parent = node.parentId
    private val token = node.inputIdentity()
    private val mountedAt = node.mountedAt
    private val inert = node.inert
    private val gesture = node.gestureSpec
    private val policy = node.motion?.policy ?: 0
    private val disabled = node.isDisabled
    private val pointerNone = node.isPointerNone
    private val kind = node.motion?.kind ?: 0
    private val depth = node.motion?.depth ?: 0
    private val reorder = node.isReorderHandle
    private val handleDisabled = node.reorderHandleDisabled
    private val row = node.reorderRowNode
    private val list = node.reorderListNode

    fun matches(node: SceneNode?) = node != null && node.id == id && node.generation == generation &&
        node.inputToken === token && node.mountedAt == mountedAt && node.parentId == parent &&
        node.inert == inert && node.gestureSpec == gesture && (node.motion?.policy ?: 0) and POLICY_KIND == policy and POLICY_KIND &&
        node.isDisabled == disabled && node.isPointerNone == pointerNone &&
        (node.motion?.kind ?: 0) == kind && (node.motion?.depth ?: 0) == depth &&
        node.isReorderHandle == reorder && node.reorderHandleDisabled == handleDisabled &&
        node.reorderRowNode == row && node.reorderListNode == list
}

// Keep the stream on the common parent once the canvas takes it. Scrolling can
// move the original editor under a footer and remove it before the finger lifts.
internal open class FieldScrollLayout(context: Context) : HoverLayout(context) {
    private var fields: SparseArray<ArrayList<ExactEditText>>? = null

    fun assignPort(edit: ExactEditText, port: Int) {
        if (edit.port == port) return
        val groups = fields ?: SparseArray<ArrayList<ExactEditText>>().also { fields = it }
        groups[edit.port]?.let {
            it.remove(edit)
            if (it.isEmpty()) groups.remove(edit.port)
        }
        edit.port = port
        if (port != 0) {
            val group = groups[port] ?: ArrayList<ExactEditText>().also { groups.put(port, it) }
            group.add(edit)
        }
        invalidate()
    }

    /** Asks for a whole frame of the page, if one shows it. */
    fun redraw() {
        for (i in 0 until childCount) (getChildAt(i) as? ExactCanvasView)?.let { it.scene.uniform.redraws(it) }
    }

    override fun onViewRemoved(child: View) {
        if (child is ExactEditText) assignPort(child, 0)
        super.onViewRemoved(child)
    }

    // The editor stays attached for focus, IME and accessibility. Record its
    // display list once, inside the same viewport as the rows and EdgeEffect.
    override fun drawChild(canvas: Canvas, child: View, drawingTime: Long): Boolean {
        if (child is ExactEditText && child.drawInPort) return false
        return super.drawChild(canvas, child, drawingTime)
    }

    /** Whether [edit] is drawn over another editor. A scroller draws its own editors, and this view the others. */
    fun isOverAnother(edit: ExactEditText): Boolean {
        val group = if (edit.drawInPort) fields?.get(edit.port) else null
        val upper = edit.drawnBounds
        for (i in 0 until (group?.size ?: childCount)) {
            val other = if (group == null) getChildAt(i) else group[i]
            if (other === edit) return false
            if (other !is ExactEditText || other.drawInPort != edit.drawInPort || other.visibility != VISIBLE) continue
            val lower = other.drawnBounds
            // Rounding the origin and size separately can make adjacent fields share one pixel.
            if (lower.left < upper.right - 1 && lower.right > upper.left + 1 &&
                lower.top < upper.bottom - 1 && lower.bottom > upper.top + 1
            ) return true
        }
        return false
    }

    /** Draws the fields of a scroller. The uniform renderer has each on whole pixels, [partX] and [partY] from its own place. */
    fun drawFields(canvas: Canvas, port: Int, partX: Float = 0f, partY: Float = 0f) {
        val group = fields?.get(port) ?: return
        for (i in group.indices) {
            val edit = group[i]
            if (!edit.drawInPort || edit.visibility != VISIBLE || edit.viewportClip?.isEmpty == true) continue
            val save = canvas.save()
            // The canvas already includes the viewport's scale and that of its ancestors.
            if (NODE_TRANSFORMS && (edit.portScale != edit.scaleX || edit.portScaleY != edit.scaleY)) {
                canvas.scale(edit.portScale / edit.scaleX, edit.portScaleY / edit.scaleY, edit.portX, edit.portY)
            }
            var (x, y) = edit.portX to edit.portY
            if (UNIFORM) {
                x = (x + partX).roundToInt().toFloat()
                y = (y + partY).roundToInt().toFloat()
            }
            canvas.translate(x - edit.left, y - edit.top)
            super.drawChild(canvas, edit, drawingTime)
            canvas.restoreToCount(save)
        }
    }

    private class Contact(
        val edit: EditText,
        val scene: SceneState,
        val canvas: ExactCanvasView,
        private val path: List<HandoffTarget>,
        val hit: CanvasHitResult,
        event: MotionEvent,
    ) {
        val root = canvas.renderRootOverride
        private val document = scene.generation
        private val editor = path.first()
        // Capture the original pointer and screen sample before the sheet moves.
        val down = MotionEvent.obtain(event).apply {
            if (NODE_TRANSFORMS) setLocation(x * edit.scaleX, y * edit.scaleY)
            offsetLocation((edit.left - canvas.left).toFloat(), (edit.top - canvas.top).toFloat())
        }
        var scrolling = false

        fun current() = root == canvas.renderRootOverride && document == scene.generation &&
            path.all { it.matches(scene.nodes[it.id]) } &&
            isCanvasTargetLive(scene, editor.id, editor.generation, root)

        fun canHandOff(dx: Float, dy: Float, pan: Boolean): Boolean {
            if (edit.canScrollVertically(if (dy < 0) 1 else -1) || !current()) return false
            if (pan) return true
            val lock = hit.choose(scene, dx, dy)
            return lock.axis == ExactCanvasView.SCROLL_AXIS_Y && scene.nodes[lock.nodeId]?.canScrollY == true
        }
    }

    private var contact: Contact? = null
        set(value) {
            field?.down?.recycle()
            field = value
        }

    // While the editor owns the stream, the canvas cannot refresh its saved DOWN.
    fun refreshPendingContact() {
        val c = contact ?: return
        if (c.scrolling) return
        if (c.edit.parent !== this || !c.current() || !c.hit.refreshScrollers(c.scene)) {
            contact = null
        } else if (LAYOUT_PANS) {
            c.hit.refreshPans(c.scene, c.root)
        }
    }

    fun captureDown(edit: EditText, scene: SceneState, canvas: ExactCanvasView, event: MotionEvent, hit: CanvasHitResult) {
        if (hit.scrollId == 0 && !(LAYOUT_PANS && hit.hasPan)) return
        if (!event.isFromSource(InputDevice.SOURCE_TOUCHSCREEN)) return
        var node = scene.nodes[hit.fieldId] ?: return
        val path = ArrayList<HandoffTarget>(4)
        for (depth in 0 until scene.nodes.size) {
            path.add(HandoffTarget(node))
            if (node.id == canvas.renderRootOverride || node.isDialogRoot) break
            node = scene.nodes[node.parentId] ?: break
        }
        contact = Contact(edit, scene, canvas, path, hit, event)
    }

    override fun onDetachedFromWindow() {
        contact = null
        super.onDetachedFromWindow()
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (ExactPredictiveBack.ENABLED) {
            for (i in 0 until childCount) if ((getChildAt(i) as? ExactCanvasView)?.oldPageTakes(event) == true) return true
        }
        val action = event.actionMasked
        if (UNIFORM && action == MotionEvent.ACTION_DOWN) {
            for (i in 0 until childCount) (getChildAt(i) as? ExactCanvasView)?.fieldHost?.settle()
        }
        if (action == MotionEvent.ACTION_DOWN) contact = null
        val c = contact ?: return super.dispatchTouchEvent(event)
        if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) contact = null
        val canvas = c.canvas
        if (!c.scrolling) {
            if (action != MotionEvent.ACTION_MOVE || event.pointerCount != 1 || c.edit.parent !== this ||
                event.eventTime - c.down.eventTime >= ViewConfiguration.getLongPressTimeout()
            ) {
                contact = null
                return super.dispatchTouchEvent(event)
            }
            val dx = event.rawX - c.down.rawX
            val dy = event.rawY - c.down.rawY
            if (!ExactCanvasView.exceededTouchSlop(dx, dy, canvas.touchSlop.toFloat())) return super.dispatchTouchEvent(event)
            // A vertical pan can claim a diagonal before a list crosses axis slop.
            val horizontal = horizontalDrag(dx, dy)
            val pan = LAYOUT_PANS && !horizontal && c.hit.choosePan(c.scene, c.root, dx, dy) != null
            if (!pan && maxOf(abs(dx), abs(dy)) <= canvas.touchSlop) return super.dispatchTouchEvent(event)
            if (horizontal || !c.canHandOff(dx, dy, pan)) {
                contact = null
                return super.dispatchTouchEvent(event)
            }
            val cancel = MotionEvent.obtain(event)
            try {
                cancel.action = MotionEvent.ACTION_CANCEL
                super.dispatchTouchEvent(cancel)
            } finally {
                cancel.recycle()
            }
            if (contact !== c) return true
            c.scrolling = true
            canvas.handleTouch(c.down, c.hit)
        }
        val mapped = MotionEvent.obtain(event)
        try {
            mapped.offsetLocation(-canvas.left.toFloat(), -canvas.top.toFloat())
            return canvas.onTouchEvent(mapped)
        } finally {
            mapped.recycle()
        }
    }
}

internal fun ExactFieldHost.collectPromptFieldsInOrder(nodeId: Int, out: MutableList<Int>, depth: Int) {
    if (depth >= MAX_SCENE_DEPTH) return
    val node = scene.nodes[nodeId] ?: return
    if (depth > 0 && node.isDialogRoot) return
    if (node.isEditable) {
        out.add(nodeId)
        return
    }
    for (cid in if (PAINT_ORDER) node.readingChildren else node.children) {
        collectPromptFieldsInOrder(cid, out, depth + 1)
    }
}

/** Compute total container height (in dp) needed for stacked prompt fields inside [dialogNodeId]. */
internal fun ExactFieldHost.promptStackHeightDp(dialogNodeId: Int): Float {
    val found = ArrayList<Int>(4)
    collectPromptFieldsInOrder(dialogNodeId, found, 0)
    var total = 0f
    var count = 0
    for (id in found) {
        val node = scene.nodes[id] ?: continue
        if (node.inert || node.isCovered || node.width <= 0f || node.height <= 0f) continue
        if (count > 0) total += 8f
        total += node.height.coerceAtLeast(44f)
        count++
    }
    return total.coerceAtLeast(48f)
}
