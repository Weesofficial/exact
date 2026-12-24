package exact.android

import android.content.Context
import android.graphics.Canvas
import android.graphics.RenderNode
import exact.android.images.ImageStore
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityNodeProvider
import android.widget.OverScroller
import exact.android.GestureController.TouchDecision
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt

/** HWUI scene canvas with native scrolling, adaptive refresh hints and virtual accessibility nodes. */
class ExactCanvasView(
    context: Context,
    internal val scene: SceneState,
    private val measurer: TextMeasurer,
    private val images: ImageStore,
    private val vectors: ExactVectorRenderer,
    private val themeState: ExactThemeState,
    private val onPress: (Long, Int, Int) -> Unit,
    onScrollReport: (Int, Float) -> Unit,
    private val onGestureCommit: (Long, Int, Int, Int, String) -> Unit,
    // Sync native overlays after local scrolling or a change in glass coverage.
    private val onLocalScroll: () -> Unit,
) : ControlCanvas(context) {
    internal val density = resources.displayMetrics.density
    private val symbols = ExactSymbolRenderer()
    internal fun releaseSettlement(id: Int, wireKind: Int) = gestures.releaseSettlement(id, wireKind)
    internal fun gestureTransform(id: Int): GestureController.TransformState? = gestures.transformFor(id)
    internal fun hasActiveGestureTransforms(): Boolean = gestures.hasActiveTransforms()
    internal fun hiddenReorderRowId(): Int = gestures.hiddenReorderRowId
    private var nativeTransformListener: (() -> Unit)? = null
    private var videoTransformListener: (() -> Unit)? = null
    internal var fieldHost: ExactFieldHost? = null

    internal fun setNativeViewTransformListener(listener: (() -> Unit)?) {
        nativeTransformListener = listener
    }

    internal fun setVideoTransformListener(listener: (() -> Unit)?) {
        videoTransformListener = listener
    }
    private var hardwareLayerRefs: Int = 0
    internal fun acquireHardwareLayer() {
        if (hardwareLayerRefs++ == 0) setLayerType(LAYER_TYPE_HARDWARE, null)
    }
    internal fun releaseHardwareLayer() {
        if (hardwareLayerRefs > 0 && --hardwareLayerRefs == 0) setLayerType(LAYER_TYPE_NONE, null)
    }
    internal var videoVisibleCheck: ((Int) -> Boolean)? = null
    internal var videoLiveSpecCheck: ((Int) -> Boolean)? = null
    internal var videoSpecAncestorCheck: ((Int) -> Boolean)? = null
    internal var nativeViewAncestorCheck: ((Int) -> Boolean)? = null
    internal var nativeViewSpecAncestorCheck: ((Int) -> Boolean)? = null
    internal var nativeViewPreLayerPunch: NativeViewPreLayerPunch? = null
    internal var nativeViewPunchClipOut: ((Canvas, Int, Float, Float, Float) -> Int)? = null
    internal var hasVisibleNativeViewAt: ((Float, Float) -> Boolean)? = null
    internal inline val nativeViewsEnabled: Boolean
        get() = EXACT_NATIVE_VIEWS_ENABLED && (nativeViewAncestorCheck != null || scene.trackNativeViews)
    // Scene retirement can recycle the velocity tracker before the last finger lifts.
    private var touchOwner = -1

    internal fun dispatchNativeViewHandoffTouch(origin: Int, event: MotionEvent): Boolean =
        if (event.actionMasked == MotionEvent.ACTION_SCROLL) scrollByWheel(event, nativeFirst = false)
        else handleTouch(event, null, origin)

    internal fun handleTouch(event: MotionEvent, fieldHit: CanvasHitResult?, origin: Int = 0): Boolean =
        routeCanvasTouch(touchOwner, origin, event.actionMasked, { touchOwner = it }) {
            if (event.actionMasked == MotionEvent.ACTION_DOWN && touchOwner == origin) {
                event.dispatchCancel { processTouch(it, null) }
            }
            // A moving pane can put an unrelated control at the original screen position.
            val hit = if (EXACT_NATIVE_VIEWS_ENABLED && origin != 0 && event.actionMasked == MotionEvent.ACTION_DOWN) {
                hitTest(event.x / density, event.y / density).also {
                    if (it.nativeViewId != origin) return@routeCanvasTouch false
                }
            } else fieldHit
            processTouch(event, hit)
        }

    internal val touchSlop = ViewConfiguration.get(context).scaledTouchSlop
    private val minFlingVel = ViewConfiguration.get(context).scaledMinimumFlingVelocity
    private val maxFlingVel = ViewConfiguration.get(context).scaledMaximumFlingVelocity
    private val reports = CanvasScrollReports(scene, onScrollReport)
    private val gestures: GestureController = GestureController(
        this,
        scene,
        density,
        touchSlop / density,
        onCommit = ::commitGesture,
        onAutoScroll = { node, force ->
            scrolledLocally(node)
            if (!node.reportsScrollX) reports.offer(node, force = force)
        },
        onTransformsChanged = { ax.onVisibilityGeometryChanged() },
    )
    internal val primitives = CanvasPrimitives(density, measurer, vectors, themeState)

    private val scroller = OverScroller(context)
    internal val edges = ScrollEdges(context)
    private var velocityTracker: VelocityTracker? = null

    private var activeScrollId: Int = 0
    private var activeScrollAxis: Int = SCROLL_AXIS_NONE
    private var downHit: CanvasHitResult? = null
    private var downTargetId: Int = 0
    private var downTargetGen: Int = 0
    private var downTargetRev: Long = 0L
    private var downX: Float = 0f
    private var downY: Float = 0f
    private var lastX: Float = 0f
    private var lastY: Float = 0f
    private var dragging: Boolean = false
    private var flinging: Boolean = false
    internal var onMotion: (() -> Unit)? = null
    internal val inMotion: Boolean
        get() = flinging || gestures.isAnimating() || scene.layoutMotion.running ||
            (ExactPredictiveBack.ENABLED && predictiveBack?.isActive == true)
    private var lastGesturesVersion: Int = -1
    private inline val wheeling get() = CANVAS_SCROLL && wheelEnd != null
    internal val isScrolling get() = dragging || flinging || wheeling || gestures.isReorderAutoScrolling()

    // Give the ripple its own display list so its frames can reuse the recorded scene.
    private val rippleLayer = object : View(context) {
        override fun onDraw(canvas: Canvas) = drawPressRipple(canvas)
    }
    private val ripple = PressRipple(rippleLayer, density)
    private var rippleNodeId = 0
    private var rippleNodeGen = 0
    private val ax: CanvasAccessibility = CanvasAccessibility(
        this,
        scene,
        gestures,
        if (PRESS_DETAIL) rippleLayer.accessiblePress(onPress) else onPress,
        onScrollAction = ::applyScrollStep,
    )

    init {
        if (GESTURE_TRANSFORMS || EXACT_NATIVE_VIEWS_ENABLED || EXACT_VIDEO_ENABLED) {
            gestures.onTransformUpdated = {
                nativeTransformListener?.invoke()
                videoTransformListener?.invoke()
                if (GESTURE_TRANSFORMS && scene.editableIds.isNotEmpty()) fieldHost?.syncTransforms()
            }
        }
        if (MATERIAL_BACKDROPS) primitives.observeMaterialBackdrop(this, scene)
        if (CANVAS_SCROLL || EXACT_NATIVE_VIEWS_ENABLED) setOnGenericMotionListener { _, event -> handleGenericMotion(event) }
        if (NATIVE_CONTROLS) mountButtons(scene)
        setWillNotDraw(false)
        rippleLayer.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        addView(rippleLayer)
        isFocusable = true
        isFocusableInTouchMode = true
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
    }

    internal fun exposedAccessibilityIds(): Set<Int> = ax.exposedVirtualIds()

    internal fun layoutFrame() {
        if (nativeViewsEnabled) scene.nativeViewLayoutSeq++
        gestures.onTransformUpdated?.invoke()
        invalidate()
        ax.onVisibilityGeometryChanged()
    }

    internal fun syncGesturesFromScene() {
        // A sheet can detach and settle a drag before onSceneUpdated runs. Authored writes win.
        reports.discardAuthored(renderRootOverride, capturedScroll)
        if (LAYOUT_PANS) gestures.refreshLayoutPans(downHit)
        if (lastGesturesVersion != scene.gesturesVersion) {
            lastGesturesVersion = scene.gesturesVersion
            val hadHandoff = gestures.handoffPointerId >= 0
            gestures.syncFromScene()
            if (hadHandoff && gestures.handoffPointerId < 0) finishHandoff { cancelScroll() }
        }
    }

    fun onSceneUpdated() {
        syncGesturesFromScene()
        // A removed destination can leave a live owner with a final offset to report.
        if (flinging && LIST_REVEALS && downHit?.landing?.let { it() == null } == true) stopFling()
        val lostHit = !flinging && activeScrollAxis == SCROLL_AXIS_NONE && downHit?.refreshScrollers(scene) == false
        val lostOwner = activeScrollId != 0 &&
            downHit?.live(scene, activeScrollId, renderRootOverride, captured = draggingScroll) == false
        if (lostHit || lostOwner) {
            // Sync already pruned stale mounts. A replacement may have queued its own write.
            if (lostOwner && downHit?.owns(scene.nodes[activeScrollId]) == true) reports.discard(activeScrollId)
            // Stop before clearing the owner. Placement needs the hit that began the drag.
            if (wheeling) stopScroll(report = false) else stopFling(report = false)
            if (draggingScroll) cancelScroll()
            if (gestures.retireScrollHandoff(activeScrollId) || lostHit || dragging) finishHandoff {}
            activeScrollId = 0
            activeScrollAxis = SCROLL_AXIS_NONE
        }
        if (rippleNodeId != 0 && !isRippleTargetLive(scene, rippleNodeId, rippleNodeGen, renderRootOverride)) {
            clearPressRipple()
        }
        invalidate()
        ax.onSceneUpdated()
        reports.sendPending(renderRootOverride, capturedScroll, movingScroll)
    }

    internal fun scrolledLocally(node: SceneNode, syncOverlays: Boolean = true) {
        if (nativeViewsEnabled) scene.nativeViewLayoutSeq++
        if (rippleNodeId != 0) clearPressRipple()
        if (syncOverlays) onLocalScroll()
        ax.scrolled(node)
    }

    private fun clearPressRipple() {
        ripple.cancel()
        rippleNodeId = 0
        rippleNodeGen = 0
    }

    internal fun commitGesture(id: Int, kind: Int, payload: String) {
        // A long press can remove its recognizer before the matching Up.
        if (kind == LONG_PRESS && downTargetId != 0) cancelActivePress()
        val node = scene.nodes[id]
        if (node != null) onGestureCommit(scene.revision, id, node.generation, kind, payload)
        else if (kind == 17) rejectReorderHold()
    }

    private fun cancelActivePress() {
        downTargetId = 0
        downTargetGen = 0
        if (rippleNodeId != 0) clearPressRipple()
    }

    internal fun cancelActiveInteractionForPredictiveBack() {
        if (LAYOUT_PANS) gestures.cancelLayoutPan(downHit)
        cancelActivePress()
        releaseVelocityTracker()
        if (dragging) reportVelocity(0f)
        stopScroll()
        dragging = false
        activeScrollAxis = SCROLL_AXIS_NONE
        downHit = null
        edges.release()
    }

    private fun ensurePredictiveBack(): PredictiveBackController =
        predictiveBack ?: PredictiveBackController().also { predictiveBack = it }

    private fun ensurePbRender(): ExactPredictiveBackRenderer =
        pbRender ?: ExactPredictiveBackRenderer(density) {
            val pb = predictiveBack
            if (!isAttachedToWindow || pb == null) {
                cancelPredictiveBackImmediate(clearGestureFence = true)
                return@ExactPredictiveBackRenderer
            }
            val more = pb.stepAnimation(SystemClock.uptimeMillis())
            if (!more) pbRender?.discardExitSnapshot()
            notifyPredictiveBackTransform()
            invalidate()
            if (more) pbRender?.stepRunnable?.let { postOnAnimation(it) }
        }.also { pbRender = it }

    private fun currentPredictiveBackFrame(): ExactPredictiveBack.StackFrame? {
        if (!ExactPredictiveBack.ENABLED) return null
        val pb = predictiveBack ?: return null
        if (!pb.isActive) return null
        val outNode = if (pb.outgoingNodeId != 0) scene.nodes[pb.outgoingNodeId] else null
        val wPx = if (outNode != null && outNode.width > 0f) outNode.width * density else width.toFloat()
        val hPx = if (outNode != null && outNode.height > 0f) outNode.height * density else height.toFloat()
        return pb.currentFrame(wPx, hPx, density)
    }

    private fun notifyPredictiveBackTransform() {
        if (!ExactPredictiveBack.ENABLED) return
        val listener = onPredictiveBackTransformChanged ?: return
        val pb = predictiveBack
        val outId = if (renderRootOverride == 0 && pb != null && pb.isActive) pb.outgoingNodeId else 0
        val frame = if (outId != 0) currentPredictiveBackFrame() else null
        if (frame == null) return listener(null, 0, 0f, 0f)
        val origin = ExactPredictiveBack.absOriginPx(scene, outId, density)
        listener(frame, outId, ExactPredictiveBack.unpackOriginX(origin), ExactPredictiveBack.unpackOriginY(origin))
    }

    private fun nodeHasRenderOverlay(id: Int): Boolean {
        val k = scene.nodes[id]?.kind
        val vidCheck = if (EXACT_NATIVE_VIEWS_ENABLED) (videoSpecAncestorCheck ?: videoAncestorCheck) else videoAncestorCheck
        return k == KIND_VIDEO ||
            (nativeViewsEnabled && k == KIND_NATIVE_VIEW) ||
            vidCheck?.invoke(id) == true ||
            (nativeViewsEnabled && (nativeViewSpecAncestorCheck ?: nativeViewAncestorCheck)?.invoke(id) == true)
    }

    private fun outgoingHasRenderConflict(pb: PredictiveBackController): Boolean {
        val outId = pb.outgoingNodeId
        if (outId == 0 || scene.nodes[outId] == null) return false
        if (nodeHasRenderOverlay(outId) || (EXACT_NATIVE_VIEWS_ENABLED && pb.anyIncomingMatches(::nodeHasRenderOverlay))) {
            return true
        }
        val gt = gestures.transformFor(outId)
        return gt != null && (gt.hasNonIdentity() || !gt.heightOverride.isNaN())
    }

    private var commitSafetyRunnable: Runnable? = null
    private var commitSafetyToken: Long = 0L

    private fun clearCommitSafetyTimer() {
        commitSafetyRunnable?.let { removeCallbacks(it) }
        commitSafetyToken = 0L
    }

    private fun scheduleCommitSafetyTimer(token: Long) {
        commitSafetyRunnable?.let { removeCallbacks(it) }
        commitSafetyToken = token
        val r = commitSafetyRunnable ?: Runnable {
            val pb = predictiveBack
            if (pb != null && pb.onCommitTimeout(commitSafetyToken)) {
                commitSafetyToken = 0L
                pbRender?.discardExitSnapshot()
                swallowingTouchForPredictiveBack = false
                notifyPredictiveBackTransform()
                invalidate()
            }
        }.also { commitSafetyRunnable = it }
        postDelayed(r, ExactPredictiveBack.COMMIT_SAFETY_TIMEOUT_MS)
    }

    fun onPredictiveBackStarted(swipeEdge: Int, touchYPx: Float, hasOpenDialog: Boolean) {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = ensurePredictiveBack()
        val wasActive = pb.isActive
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
            pbRender?.discardExitSnapshot()
        }
        val started = pb.onStarted(scene, swipeEdge, touchYPx, ExactPredictiveBack.isReducedMotion(), hasOpenDialog)
        if (wheeling && pb.inProgress) stopScroll()
        if (started) {
            if (outgoingHasRenderConflict(pb)) {
                if (LAYOUT_PANS) gestures.cancelLayoutPan(downHit)
                pb.suppressVisualPreviewKeepSwipe()
            } else {
                ensurePbRender()
                cancelActiveInteractionForPredictiveBack()
            }
        }
        if (wasActive || pb.isActive) {
            notifyPredictiveBackTransform()
            invalidate()
        }
    }

    fun onPredictiveBackProgressed(progress: Float, swipeEdge: Int, touchYPx: Float) {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = predictiveBack ?: return
        if (pb.onProgressed(progress, swipeEdge, touchYPx)) {
            if (outgoingHasRenderConflict(pb)) {
                pb.suppressVisualPreviewKeepSwipe()
                pbRender?.discardExitSnapshot()
            }
            notifyPredictiveBackTransform()
            invalidate()
        }
    }

    fun onPredictiveBackCancelled() {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = predictiveBack ?: return
        val wasActive = pb.isActive || (STATUS_BAR_STYLE && pb.inProgress)
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        if (pb.onCancelled(SystemClock.uptimeMillis())) {
            postOnAnimation(ensurePbRender().stepRunnable)
        } else if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
            pbRender?.discardExitSnapshot()
        }
        if (wasActive || pb.isActive) {
            notifyPredictiveBackTransform()
            invalidate()
        }
    }

    fun onPredictiveBackInvoked(): Long {
        if (!ExactPredictiveBack.ENABLED) return -1L
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        val pb = ensurePredictiveBack()
        val token = pb.onInvoked()
        if (pb.phase == ExactPredictiveBack.Phase.COMMITTING) {
            if (wheeling) stopScroll()
            if (token > 0L) scheduleCommitSafetyTimer(token)
            if (!pb.isActive) pbRender?.discardExitSnapshot()
        } else if (!pb.isActive) {
            clearCommitSafetyTimer()
            pbRender?.discardExitSnapshot()
        }
        notifyPredictiveBackTransform()
        invalidate()
        return token
    }

    fun lastPredictiveBackExpectedVisit(): Long =
        if (ExactPredictiveBack.ENABLED) {
            predictiveBack?.lastInvokedExpectedVisit ?: ExactPredictiveBack.UNSET_VISIT
        } else {
            ExactPredictiveBack.UNSET_VISIT
        }

    private fun previewConflictCheck(): ((Int) -> Boolean)? {
        val vidCheck = if (EXACT_NATIVE_VIEWS_ENABLED) (videoSpecAncestorCheck ?: videoAncestorCheck) else videoAncestorCheck
        if (!EXACT_NATIVE_VIEWS_ENABLED || (nativeViewSpecAncestorCheck == null && nativeViewAncestorCheck == null)) {
            return vidCheck
        }
        val nvCheck = nativeViewSpecAncestorCheck ?: nativeViewAncestorCheck
        return { id ->
            vidCheck?.invoke(id) == true || nvCheck?.invoke(id) == true
        }
    }
    fun onPredictiveBackSceneUpdated(hasOpenDialog: Boolean) {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = predictiveBack ?: return
        val transitioned = pb.onSceneUpdated(scene, hasOpenDialog, SystemClock.uptimeMillis(), previewConflictCheck())
        if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
            clearCommitSafetyTimer()
        }
        if (pb.phase == ExactPredictiveBack.Phase.SETTLING_COMMIT) {
            val r = ensurePbRender().stepRunnable
            removeCallbacks(r)
            postOnAnimation(r)
        } else if (transitioned) {
            pbRender?.stepRunnable?.let { removeCallbacks(it) }
            pbRender?.discardExitSnapshot()
        } else if (pb.isActive && outgoingHasRenderConflict(pb)) {
            pbRender?.stepRunnable?.let { removeCallbacks(it) }
            pbRender?.discardExitSnapshot()
            pb.suppressVisualPreviewKeepSwipe()
        }
        notifyPredictiveBackTransform()
    }

    fun onPredictiveBackCommitSettled(token: Long, hasOpenDialog: Boolean) {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = predictiveBack ?: return
        val needsAnim = pb.onCommitSettled(token, scene, hasOpenDialog, SystemClock.uptimeMillis(), previewConflictCheck())
        if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
            clearCommitSafetyTimer()
        }
        if (needsAnim) {
            val r = ensurePbRender().stepRunnable
            removeCallbacks(r)
            postOnAnimation(r)
        } else if (!pb.isActive) {
            pbRender?.discardExitSnapshot()
        }
        notifyPredictiveBackTransform()
        invalidate()
    }

    fun onPredictiveBackCallbackUnregistered() {
        if (!ExactPredictiveBack.ENABLED) return
        val pb = predictiveBack ?: return
        val wasActive = pb.isActive || (STATUS_BAR_STYLE && pb.inProgress)
        pb.onCallbackUnregistered()
        if (!pb.isActive) {
            clearCommitSafetyTimer()
            pbRender?.stepRunnable?.let { removeCallbacks(it) }
            pbRender?.discardExitSnapshot()
            swallowingTouchForPredictiveBack = false
            if (wasActive) {
                notifyPredictiveBackTransform()
                invalidate()
            }
        }
    }

    fun cancelPredictiveBackImmediate(clearGestureFence: Boolean = false) {
        if (!ExactPredictiveBack.ENABLED) return
        clearCommitSafetyTimer()
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        pbRender?.discardExitSnapshot()
        swallowingTouchForPredictiveBack = false
        val pb = predictiveBack ?: return
        val wasActive = pb.isActive || (STATUS_BAR_STYLE && pb.inProgress)
        pb.resetImmediate(clearGestureFence)
        if (wasActive) {
            notifyPredictiveBackTransform()
            invalidate()
        }
    }

    private fun stopForGesture() {
        if (SCROLL_SNAP && (!flinging || LIST_REVEALS && downHit?.landing != null)) scene.cancelSnapSettle()
        stopScroll()
    }

    private fun stopScroll(report: Boolean = true) {
        if (flinging) return stopFling(report)
        if (LIST_PLACEMENT) scene.placements.rest(scene, activeScrollId, downHit)
        if (wheeling) {
            removeCallbacks(wheelEnd)
            wheelEnd = null
            if (report) reports.finishWheel(renderRootOverride)
        }
    }

    private fun stopFling(report: Boolean = true) {
        if (!flinging) return
        flinging = false
        // A fling can end without changing the offset or drawing another frame.
        onMotion?.invoke()
        if (LIST_REVEALS && downHit?.landing != null) {
            val owner = scene.glideOwner(downHit, activeScrollId, renderRootOverride)
            if (report && owner != null) reports.offer(owner, true)
            else if (downHit?.owns(scene.nodes[activeScrollId]) == true) reports.discardDeferred(activeScrollId)
        }
        if (SCROLL_SNAP) scroller.forceFinished(true) else scroller.abortAnimation()
        removeCallbacks(flingRunnable)
        reportVelocity(0f)
        if (LIST_PLACEMENT) scene.placements.rest(scene, activeScrollId, downHit)
        downHit = null
        reports.flush(renderRootOverride)
    }

    // An app-written axis supersedes feedback and motion that came before it.
    internal fun applyAuthoredScroll() {
        reports.discardAuthored(renderRootOverride, capturedScroll)
        reports.resetAuthored()
        if (flinging || wheeling) scene.interruptScroll(
            activeScrollId, activeScrollAxis == SCROLL_AXIS_X, LIST_REVEALS && downHit?.landing != null, ::stopScroll,
        )
        reports.queueWrites(renderRootOverride)
    }

    internal fun revealRows(buf: java.nio.ByteBuffer, finalBatch: Boolean) {
        if (LIST_REVEALS) {
            val busy = dragging || gestures.isReorderAutoScrolling()
            val drag = if (busy) activeScrollId else 0
            val glide = if (flinging || wheeling) activeScrollId else 0
            scene.revealRows(
                buf, touchOwner != -1 || busy, drag, { reports.offer(it, true) }, glide,
                onGlideTarget = { moving ->
                    if (moving) reports.discardDeferred(glide) else stopScroll()
                },
                root = renderRootOverride,
            ) { node, x, y, landing ->
                // Stopping a swipe flushes its last offset. A reveal has already replaced it.
                reports.discardDeferred(node.id)
                if (flinging || wheeling) stopScroll(activeScrollId != node.id)
                if (landing == null || !finalBatch || !android.animation.ValueAnimator.areAnimatorsEnabled()) {
                    applyScrollStep(node, ScrollStepResult(x, y))
                } else {
                    reports.discard(node.id)
                    activeScrollId = node.id
                    downHit = CanvasHitResult(rootOverride = renderRootOverride).apply {
                        trackScroll(node, landing)
                    }
                    startListScroll(scroller, node, x, y, density)
                    flinging = true
                    scrolledLocally(node)
                    postOnAnimation(flingRunnable)
                }
            }
        }
    }

    internal fun revealField(focus: FieldFocus): Boolean {
        val moved = focus.reveal(scene, renderRootOverride) { node, y ->
            applyScrollStep(node, ScrollStepResult(node.scrollX, y), syncOverlays = false)
        }
        // An outer scroller can still clip the field until every offset has been applied.
        if (moved) onLocalScroll()
        return moved
    }

    private fun applyScrollStep(node: SceneNode, step: ScrollStepResult, syncOverlays: Boolean = true) {
        if (node.id == activeScrollId && wheeling) stopScroll()
        else if (!LIST_PLACEMENT || node.id == activeScrollId) stopFling()
        if (SCROLL_SNAP) scene.cancelSnapSettle(node, step.nextX != node.scrollX, step.nextY != node.scrollY)
        val report = node.moveScroll(step.nextX, step.nextY)
        scrolledLocally(node, syncOverlays)
        if (report) reports.offer(node, force = true)
        invalidate()
    }

    fun destroyGestures() = gestures.destroy()

    fun rejectReorderHold() = gestures.rejectReorderHold()

    fun onScrollReportComplete(nodeId: Int, hasDelta: Boolean, quietLo: Float, quietHi: Float) {
        reports.complete(nodeId, hasDelta, quietLo, quietHi)
        reports.sendPending(renderRootOverride, capturedScroll, movingScroll)
        reports.flush(renderRootOverride, !isScrolling, capturedScroll)
    }

    private fun moveAlong(node: SceneNode, across: Boolean, offset: Float) {
        val report = if (across) node.moveScroll(offset, node.scrollY) else node.moveScroll(node.scrollX, offset)
        scrolledLocally(node)
        if (report) reports.offer(node, force = false)
    }

    internal fun scrollByWheel(event: MotionEvent, nativeFirst: Boolean): Boolean {
        if (!CANVAS_SCROLL) return false
        val blocked = touchOwner != -1 || ExactPredictiveBack.ENABLED && predictiveBack?.inProgress == true
        return scene.dispatchWheel(this, event, density, blocked, nativeFirst) { node, hit, axis, offset ->
            if (!wheeling || activeScrollId != node.id || activeScrollAxis != axis) {
                stopForGesture()
                downHit = hit
                activeScrollId = node.id
                activeScrollAxis = axis
                scene.holdForWheel(node, axis, hit)
                if (SCROLL_SNAP) scene.beginSnap(node, axis == SCROLL_AXIS_X, scroller, density)
                wheelEnd = Runnable {
                    wheelEnd = null
                    releaseScroll(owner = -1, index = -1)
                    if (LIST_PLACEMENT && !flinging) scene.placements.rest(scene, activeScrollId, downHit)
                }
            } else {
                removeCallbacks(wheelEnd)
            }
            // A wheel has no release. Settle after 120 ms without another step.
            postDelayed(checkNotNull(wheelEnd), 120L)
            moveAlong(node, axis == SCROLL_AXIS_X, offset)
            invalidate()
        }
    }

    private val flingRunnable: Runnable = object : Runnable {
        override fun run() {
            if (!flinging) return
            val node = scene.nodes[activeScrollId]
            if (node == null || !scroller.computeScrollOffset()) {
                stopFling()
                invalidate()
                return
            }
            val landing = if (LIST_REVEALS) downHit?.landing else null
            val end = if (landing != null && scroller.isFinished) landing() ?: return stopFling() else null
            val across = activeScrollAxis == SCROLL_AXIS_X
            val newX = end?.first ?: if (across || landing != null) (scroller.currX / density).coerceIn(0f, node.maxScrollX) else node.scrollX
            val newY = end?.second ?: if (!across || landing != null) {
                (scroller.currY / density).coerceIn(0f, scene.scrollLimit(node, false))
            } else node.scrollY
            val moved = newX != node.scrollX || newY != node.scrollY
            if (moved) {
                val report = node.moveScroll(newX, newY)
                scrolledLocally(node)
                reportVelocity(scroller.currVelocity)
                if (report && landing == null) reports.offer(node, force = false)
            }
            if (scroller.isFinished) stopFling() else postOnAnimation(this)
            if (moved || edges.active) {
                invalidate()
            }
        }
    }

    private var predictiveBack: PredictiveBackController? = null
    private var pbRender: ExactPredictiveBackRenderer? = null
    internal var onPredictiveBackTransformChanged: ((ExactPredictiveBack.StackFrame?, Int, Float, Float) -> Unit)? = null
    private var drawPbFrame: ExactPredictiveBack.StackFrame? = null
    private var swallowingTouchForPredictiveBack: Boolean = false

    var isDarkMode: Boolean = false
    var passThroughUnclaimedTouches: Boolean = false
    var renderRootOverride: Int = 0
    var isAnnouncementSurfaceActive: () -> Boolean = { true }
    var videoAncestorCheck: ((Int) -> Boolean)? = null
    var videoPreLayerPunch: ((Canvas, SceneNode, Float, Float, Float, Float, Int, (Int) -> GestureController.TransformState?, (Canvas, SceneNode, Float, Float) -> Unit) -> Unit)? = null

    override fun onDraw(canvas: Canvas) {
        onMotion?.invoke()
        if (gestures.isAnimating()) ax.markGeometryStale()
        val onlyRoot = renderRootOverride
        if (PROGRESS && isShown && windowVisibility == VISIBLE &&
            scene.prepareRings(width / density, height / density, onlyRoot, android.animation.ValueAnimator.areAnimatorsEnabled())
        ) postInvalidateOnAnimation()
        val pb = if (ExactPredictiveBack.ENABLED && onlyRoot == 0) predictiveBack else null
        if (STATUS_BAR_STYLE && onlyRoot == 0 && pb?.inProgress != true) scene.applyStatus(this, primitives)
        drawPbFrame = when {
            pb == null || !pb.isActive -> null
            pb.outgoingNodeId != 0 && outgoingHasRenderConflict(pb) -> {
                pb.suppressVisualPreviewKeepSwipe()
                pbRender?.discardExitSnapshot()
                post { notifyPredictiveBackTransform() }
                null
            }
            else -> currentPredictiveBackFrame()
        }
        try {
            if (onlyRoot != 0) {
                val root = scene.nodeById(onlyRoot)
                if (root != null) {
                    if (EXACT_BACKDROP_BLUR_ENABLED) {
                        scene.backdrops.prepare(scene, onlyRoot, this, density, true, themeState.surfaceArgb(isDarkMode)) { drawDialog(it, root) }
                    }
                    drawDialog(canvas, root)
                }
            } else {
                if (EXACT_BACKDROP_BLUR_ENABLED) {
                    scene.backdrops.prepare(scene, 0, this, density, drawPbFrame == null, themeState.surfaceArgb(isDarkMode)) { drawPage(it) }
                }
                drawPage(canvas)
                if (pb != null && pb.phase == ExactPredictiveBack.Phase.SETTLING_COMMIT) {
                    pbRender?.drawCommitExitOverlay(canvas, density, pb)
                }
            }
            gestures.drawReorderOverlay(canvas) { rec, row ->
                drawNodeBody(rec, row, row.width * density, row.height * density, childrenCanCache = false, childCacheDepth = 1)
            }
        } finally {
            drawPbFrame = null
        }
        if (MATERIAL_BACKDROPS && primitives.takeCoverageChange()) {
            ax.markGeometryStale()
            if (nativeViewsEnabled) scene.nativeViewLayoutSeq++
            post {
                if (!isAttachedToWindow) return@post
                ax.onSceneUpdated()
                if (scene.editableIds.isNotEmpty() || nativeViewsEnabled || videoAncestorCheck != null) onLocalScroll()
            }
        }
    }

    private fun drawPage(canvas: Canvas) {
        for (rootId in scene.roots) {
            val root = scene.nodeById(rootId) ?: continue
            if (rootId == scene.roots[0] && drawPbFrame == null) {
                primitives.drawBelowPage(canvas, scene, root, width, height, gestures.transformFor(root.id) != null)
            }
            drawNode(canvas, root, canCache = true)
        }
    }

    private fun drawDialog(canvas: Canvas, root: SceneNode) {
        val save = canvas.save()
        val colX = scene.columnOf(root.id)?.colX ?: 0f
        canvas.translate(-(root.shownX + colX + scene.transforms.dx(root)) * density, -(root.shownY + scene.transforms.dy(root)) * density)
        drawNode(canvas, root, canCache = false, cacheDepth = 0, allowDialogRoot = true)
        canvas.restoreToCount(save)
    }

    private fun drawPressRipple(canvas: Canvas) {
        if (rippleNodeId == 0) return
        if (!ripple.drawForTarget(canvas, scene, rippleNodeId, rippleNodeGen, renderRootOverride)) {
            rippleNodeId = 0
            rippleNodeGen = 0
        }
    }

    /** The scheme's colour for text that names none. */
    private fun ink(dark: Boolean = isDarkMode): Int = themeState.onSurfaceArgb(dark)

    private fun isOccludedByOpaqueChild(node: SceneNode, parentHasRadius: Boolean): Boolean {
        val pbOutId = if (ExactPredictiveBack.ENABLED && drawPbFrame != null) predictiveBack?.outgoingNodeId ?: 0 else 0
        return isNodeOccludedByOpaqueChild(
            scene, node, parentHasRadius, pbOutId, nativeViewsEnabled,
        ) { id -> gestures.transformFor(id) }
    }

    private fun isRotatedOverlayChild(child: SceneNode, cgt: GestureController.TransformState?): Boolean =
        EXACT_NATIVE_VIEWS_ENABLED &&
            cgt != null &&
            (cgt.rotateDeg != 0f || cgt.scale != 1f) &&
            (child.kind == KIND_VIDEO ||
                videoAncestorCheck?.invoke(child.id) == true ||
                (nativeViewsEnabled && child.kind == KIND_NATIVE_VIEW))

    private fun drawNode(
        canvas: Canvas,
        node: SceneNode,
        canCache: Boolean,
        cacheDepth: Int = 0,
        clipLeftDp: Float = Float.NEGATIVE_INFINITY,
        clipRightDp: Float = Float.POSITIVE_INFINITY,
        clipTopDp: Float = Float.NEGATIVE_INFINITY,
        clipBottomDp: Float = Float.POSITIVE_INFINITY,
        allowDialogRoot: Boolean = false,
        suppressVideoPunch: Boolean = false,
    ) {
        if (EXACT_BACKDROP_BLUR_ENABLED && scene.backdrops.stopped) return
        val pbFrame = if (ExactPredictiveBack.ENABLED) drawPbFrame else null
        val pb = if (ExactPredictiveBack.ENABLED && pbFrame != null) predictiveBack else null
        val isIncomingPreview = ExactPredictiveBack.ENABLED && pb != null && pb.isIncomingNode(node.id)
        val allowCovered = ExactPredictiveBack.ENABLED && isIncomingPreview && pb.phase != ExactPredictiveBack.Phase.SETTLING_COMMIT
        val isOutgoingPreview = ExactPredictiveBack.ENABLED && pb != null && node.id == pb.outgoingNodeId
        val gt = gestures.transformFor(node.id)
        val opacity = gt.opacityOr(node.opacity)
        // A mounted overlay needs its hole even during a fade-in delay.
        if (opacity <= 0f && (node.opacity <= 0f || !nodeHasRenderOverlay(node.id))) return
        if ((node.isCovered && !allowCovered) || (node.isDialogRoot && !allowDialogRoot) ||
            (NATIVE_CONTROLS && node.nativeControl) || node.id == gestures.hiddenReorderRowId || primitives.isInvisibleLeaf(node, scene)) return
        val colEntry = scene.columnOf(node.id)
        val colOffsetXPx = (colEntry?.colX ?: 0f) * density
        val xPx = (node.shownX + scene.transforms.dx(node)) * density + colOffsetXPx
        val yPx = (node.shownY + scene.transforms.dy(node)) * density
        if (NATIVE_CONTROLS && buttons?.drawSwitch(canvas, node, xPx, yPx) == true) return
        val wPx = node.shownWidth * density
        val effHeightDp = gt.heightOr(node.shownHeight)
        val hPx = effHeightDp * density
        if (wPx <= 0f && hPx <= 0f && node.children.isEmpty()) return
        val colClipWPx = if (colEntry != null) colEntry.colW * density else 0f
        if (!(NATIVE_CONTROLS && node.isPressable) &&
            tryDrawSimpleNode(canvas, scene, node, xPx, yPx, wPx, hPx, colClipWPx, gt, isIncomingPreview, isOutgoingPreview, primitives)) return
        val hasVideoDescendant = videoAncestorCheck?.invoke(node.id) == true
        val hasNativeViewDescendant = nativeViewsEnabled && nativeViewAncestorCheck?.invoke(node.id) == true
        val hasOverlayDescendant = hasVideoDescendant || hasNativeViewDescendant
        val isOverlayLeaf = node.kind == KIND_VIDEO || (nativeViewsEnabled && node.kind == KIND_NATIVE_VIEW)
        if (nativeViewsEnabled && gt != null && (gt.opacity <= 0f || gt.scale <= 0f) && (isOverlayLeaf || hasNativeViewDescendant)) return

        if (MATERIAL_BACKDROPS) node.updateBackdropLayer(scene, minOf(opacity, gt?.opacity ?: 1f))
        val shouldCache = canCache &&
            canvas.isHardwareAccelerated &&
            opacity == node.opacity &&
            !node.isScrollable &&
            (scene.scrollAncestors.isEmpty() || !scene.scrollAncestors.contains(node.id)) &&
            (scene.gestureAncestors.isEmpty() || !scene.gestureAncestors.contains(node.id)) &&
            !scene.isOverflowAncestor(node.id) &&
            !(EXACT_BACKDROP_BLUR_ENABLED && scene.backdrops.blocksCache(node.id)) &&
            (!BOX_SHADOWS || !scene.shadowBranch(node)) &&
            (pb == null || !pb.isBypassCacheNode(node.id)) &&
            !isOverlayLeaf &&
            node.kind != KIND_SVG &&
            !hasOverlayDescendant &&
            node.children.isNotEmpty() &&
            wPx >= 1f && hPx >= 1f && wPx <= MAX_RENDER_NODE_PX && hPx <= MAX_RENDER_NODE_PX

        if (shouldCache) {
            val rw = ceil(wPx).toInt().coerceAtLeast(1)
            val rh = ceil(hPx).toInt().coerceAtLeast(1)
            val rn = node.renderNode ?: RenderNode("node-${node.id}").also { node.renderNode = it }
            if (node.renderDirty || rn.width != rw || rn.height != rh || !rn.hasDisplayList()) {
                rn.setPosition(0, 0, rw, rh)
                val rec = rn.beginRecording(rw, rh)
                // One nested RenderNode limits re-recording to the group containing the changed leaf.
                val nestChildren = cacheDepth == 0 && node.children.size >= 4 && hPx >= 180f * density
                drawNodeBody(rec, node, wPx, hPx, childrenCanCache = nestChildren, childCacheDepth = cacheDepth + 1)
                rn.endRecording()
                node.renderDirty = false
            }
            val save = canvas.save()
            if (gt != null && gt.hasNonIdentity()) {
                canvas.translate(xPx + gt.tx * density, yPx + gt.ty * density)
                if (gt.rotateDeg != 0f) canvas.rotate(gt.rotateDeg, wPx * 0.5f, hPx * 0.5f)
                if (gt.scale != 1f) canvas.scale(gt.scale, gt.scale, wPx * 0.5f, hPx * 0.5f)
                if (gt.opacity < 0.999f) {
                    canvas.saveLayerAlpha(0f, 0f, wPx, hPx, (gt.opacity * 255f).roundToInt().coerceIn(0, 255))
                }
            } else {
                canvas.translate(xPx.roundToInt().toFloat(), yPx.roundToInt().toFloat())
            }
            if (colClipWPx > 0f) {
                canvas.clipRect(0f, 0f, colClipWPx, hPx.coerceAtLeast(height.toFloat()))
            }
            canvas.drawRenderNode(rn)
            canvas.restoreToCount(save)
            return
        }

        if (ExactPredictiveBack.ENABLED && isIncomingPreview && pbFrame != null) {
            ensurePbRender().drawIncomingPreview(
                canvas, scene, node, isDarkMode, xPx, yPx, wPx, hPx,
                colClipWPx, height.toFloat(), density, gt, pbFrame,
            ) { targetCanvas ->
                drawNodeBody(
                    targetCanvas, node, wPx, hPx,
                    childrenCanCache = canCache, childCacheDepth = cacheDepth,
                    clipLeftDp = clipLeftDp, clipRightDp = clipRightDp,
                    clipTopDp = clipTopDp, clipBottomDp = clipBottomDp,
                    hasVideoDescendant = false, suppressVideoPunch = true,
                )
            }
            return
        }

        if (ExactPredictiveBack.ENABLED && isOutgoingPreview && pbFrame != null) {
            // The page draws into a snapshot node, which a recording must not hold: it draws the blur.
            if (scene.backdrops.recording) return
            ensurePbRender().drawOutgoingPreview(
                canvas, scene, node, isDarkMode, xPx, yPx, wPx, hPx,
                colClipWPx, height.toFloat(), pbFrame, hasVideoDescendant,
            ) { targetCanvas ->
                drawNodeBody(
                    targetCanvas, node, wPx, hPx,
                    childrenCanCache = canCache, childCacheDepth = cacheDepth,
                    clipLeftDp = clipLeftDp, clipRightDp = clipRightDp,
                    clipTopDp = clipTopDp, clipBottomDp = clipBottomDp,
                    hasVideoDescendant = hasVideoDescendant, suppressVideoPunch = suppressVideoPunch,
                )
            }
            return
        }

        val save = canvas.save()
        if (gt != null && gt.hasNonIdentity()) {
            canvas.translate(xPx + gt.tx * density, yPx + gt.ty * density)
            if (gt.rotateDeg != 0f) canvas.rotate(gt.rotateDeg, wPx * 0.5f, hPx * 0.5f)
            if (gt.scale != 1f) canvas.scale(gt.scale, gt.scale, wPx * 0.5f, hPx * 0.5f)
            if (colClipWPx > 0f) {
                canvas.clipRect(0f, 0f, colClipWPx, hPx.coerceAtLeast(height.toFloat()))
            }
            if (gt.opacity < 0.999f && !isOverlayLeaf && !scene.backdrops.holds(scene, node.id)) {
                if (!suppressVideoPunch) {
                    if (hasVideoDescendant) invokePreLayerPunch(videoPreLayerPunch, canvas, node, wPx, hPx)
                    if (hasNativeViewDescendant) invokePreLayerPunch(nativeViewPreLayerPunch, canvas, node, wPx, hPx)
                }
                primitives.saveLayer(canvas, scene, node, wPx, hPx, gt.opacity)
            }
        } else {
            canvas.translate(xPx, yPx)
            if (colClipWPx > 0f) {
                canvas.clipRect(0f, 0f, colClipWPx, hPx.coerceAtLeast(height.toFloat()))
            }
        }
            drawNodeBody(
                canvas, node, wPx, hPx,
                childrenCanCache = canCache, childCacheDepth = cacheDepth,
                clipLeftDp = clipLeftDp, clipRightDp = clipRightDp,
                clipTopDp = clipTopDp, clipBottomDp = clipBottomDp,
                hasVideoDescendant = hasVideoDescendant, suppressVideoPunch = suppressVideoPunch,
            )
        canvas.restoreToCount(save)
    }

    private fun punchVideoShape(canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float) {
        if (EXACT_NATIVE_VIEWS_ENABLED && node.kind == KIND_NATIVE_VIEW) {
            val s = nativeViewPunchClipOut?.invoke(canvas, node.id, density, wPx, hPx) ?: PUNCH_SKIP_HIDDEN
            if (s == PUNCH_SKIP_HIDDEN) return
            primitives.punchClearShape(canvas, node, wPx, hPx)
            if (s >= 0) canvas.restoreToCount(s)
            return
        }
        if (videoVisibleCheck?.invoke(node.id) == true) primitives.punchClearShape(canvas, node, wPx, hPx)
    }

    private fun drawNodeBody(
        canvas: Canvas,
        node: SceneNode,
        wPx: Float,
        hPx: Float,
        childrenCanCache: Boolean,
        childCacheDepth: Int = 0,
        clipLeftDp: Float = Float.NEGATIVE_INFINITY,
        clipRightDp: Float = Float.POSITIVE_INFINITY,
        clipTopDp: Float = Float.NEGATIVE_INFINITY,
        clipBottomDp: Float = Float.POSITIVE_INFINITY,
        hasVideoDescendant: Boolean = videoAncestorCheck?.invoke(node.id) == true,
        suppressVideoPunch: Boolean = false,
    ) {
        // Overlays apply their own opacity. Clear the enclosing canvas before the alpha
        // layer so opaque pixels behind the layer cannot hide a mounted overlay.
        val isOverlayLeaf = node.kind == KIND_VIDEO || (nativeViewsEnabled && node.kind == KIND_NATIVE_VIEW)
        val hasNativeViewDescendant = nativeViewsEnabled && nativeViewAncestorCheck?.invoke(node.id) == true
        val opacity = if (GESTURE_TRANSFORMS) gestures.transformFor(node.id).opacityOr(node.opacity) else node.opacity
        val alphaSave = if (opacity < 0.999f && !isOverlayLeaf && !scene.backdrops.holds(scene, node.id)) {
            if (!suppressVideoPunch) {
                if (hasVideoDescendant) invokePreLayerPunch(videoPreLayerPunch, canvas, node, wPx, hPx)
                if (hasNativeViewDescendant) invokePreLayerPunch(nativeViewPreLayerPunch, canvas, node, wPx, hPx)
            }
            if (opacity <= 0f) return
            primitives.saveLayer(canvas, scene, node, wPx, hPx, opacity)
        } else {
            -1
        }

        val hasRadius = node.radiusTL > 0f || node.radiusTR > 0f || node.radiusBR > 0f || node.radiusBL > 0f
        val shouldPunch = !suppressVideoPunch && wPx > 0f && hPx > 0f &&
            ((node.kind == KIND_VIDEO && renderRootOverride == 0) ||
                (nativeViewsEnabled && node.kind == KIND_NATIVE_VIEW))
        if (EXACT_BACKDROP_BLUR_ENABLED && primitives.drawBackdropBlur(canvas, scene, node, wPx, hPx, hasRadius)) return
        if (BOX_SHADOWS) scene.drawShadow(canvas, primitives, node, wPx, hPx, if (isOverlayLeaf) gestures else null)
        if (shouldPunch) {
            punchVideoShape(canvas, node, wPx, hPx)
        } else if ((node.bgColor != 0 || (EXACT_GRADIENTS_ENABLED && scene.gradients.hasGradient(node.id))) && wPx > 0f && hPx > 0f && !isOccludedByOpaqueChild(node, hasRadius)) {
            primitives.drawBackground(canvas, scene, node, wPx, hPx, hasRadius)
        }

        if (PROGRESS && node.kind == KIND_PROGRESS && wPx > 0f && hPx > 0f) {
            val spin = !node.isAxValued && android.animation.ValueAnimator.areAnimatorsEnabled()
            canvas.drawProgress(node, wPx, hPx, density, primitives.fillPaint, if (spin) SystemClock.uptimeMillis() else 0L)
        } else if (node.kind == KIND_IMAGE && node.imageUrl.isNotEmpty() && wPx > 0f && hPx > 0f) {
            if (node.imageUrl.startsWith("exact-vec:")) {
                primitives.drawSymbol(canvas, node, wPx, hPx, symbols, ink())
            } else {
                val requestW = scene.keyboardMotion.imageWidth(node)?.times(density) ?: if (node.animatingLayout) node.width * density else wPx
                val requestH = scene.keyboardMotion.imageHeight(node)?.times(density) ?: if (node.animatingLayout) node.height * density else hPx
                val bmp = images.getOrFetch(node.imageUrl, ceil(requestW).toInt(), ceil(requestH).toInt(), node.objectFit)
                if (bmp != null) {
                    primitives.drawFittedBitmap(canvas, bmp, node, wPx, hPx, hasRadius)
                }
            }
        }

        if (node.kind == KIND_SVG && wPx > 0f && hPx > 0f) vectors.draw(canvas, node.id, wPx, hPx, density, ink(false), ink(true))
        if (node.kind == KIND_BUTTON && wPx > 0f && hPx > 0f) {
            primitives.drawButtonCaption(canvas, scene, node, wPx, hPx, symbols, ink())
        }
        if (node.kind == KIND_TEXT && wPx > 0f) {
            canvas.drawLabel(node, density, wPx, hPx, drawGlyphs = {
                scene.tier2.draw(canvas, scene, node, density, isDarkMode)
            }) { textWidth ->
                when {
                    INLINE_PARAGRAPHS && node.children.isNotEmpty() -> primitives.drawParagraph(canvas, scene, node, textWidth, ink())
                    node.text.isNotEmpty() -> primitives.drawTextFast(canvas, node, textWidth, ink())
                }
            }
        }

        if (node.isScrollable) {
            // Clip the stretched viewport on the parent canvas so its corners stay fixed.
            val clipSave = if (hasRadius && node.clipEnabled) {
                canvas.save().also { primitives.clipChildren(canvas, node, wPx, hPx, hasRadius) }
            } else -1
            // A box inside the list is recorded unstretched, as the stretch moves its blur with it.
            val still = node.id != activeScrollId || (scene.backdrops.recording && scene.backdrops.blocksCache(node.id))
            val more = edges.draw(canvas, if (still) 0 else node.id, wPx, hPx) { target ->
                val scSave = target.save()
                target.clipRect(0f, 0f, wPx, hPx)
                val scrollX = node.scrollX
                val scrollY = scene.shownScrollY(node)
                target.translate(-(scrollX * density).roundToInt().toFloat(), -(scrollY * density).roundToInt().toFloat())
                val margin = if (BOX_SHADOWS) maxOf(64f, scene.shadowOutset) else 64f
                val visLeft = scrollX - margin
                val visRight = scrollX + node.shownWidth + margin
                val visTop = scrollY - margin
                val visBottom = scrollY + hPx / density + margin
                drawChildren(
                    target, node.children, canCache = true, cacheDepth = 0,
                    clipLeftDp = visLeft, clipRightDp = visRight,
                    clipTopDp = visTop, clipBottomDp = visBottom,
                    suppressVideoPunch = suppressVideoPunch, skipCovered = true,
                )
                if (scene.editableIds.isNotEmpty() && !scene.backdrops.stopped) (parent as? FieldScrollLayout)?.drawFields(target, node.id)
                target.restoreToCount(scSave)
            }
            if (clipSave >= 0) canvas.restoreToCount(clipSave)
            if (more) postInvalidateOnAnimation()
        } else if (node.children.isNotEmpty() && node.kind != KIND_SVG) {
            val clipSave = if (node.clipEnabled) {
                canvas.save().also { primitives.clipChildren(canvas, node, wPx, hPx, hasRadius) }
            } else -1
            drawChildren(
                canvas, node.children, canCache = childrenCanCache, cacheDepth = childCacheDepth,
                clipLeftDp = clipLeftDp, clipRightDp = clipRightDp,
                clipTopDp = clipTopDp, clipBottomDp = clipBottomDp,
                suppressVideoPunch = suppressVideoPunch, skipCovered = false,
            )
            if (clipSave >= 0) canvas.restoreToCount(clipSave)
        }

        if ((!nativeViewsEnabled || node.kind != KIND_NATIVE_VIEW) && !scene.backdrops.stopped) {
            primitives.drawBorders(canvas, node, wPx, hPx, hasRadius)
        }
        if (NATIVE_CONTROLS) buttons?.draw(canvas, node, wPx, hPx)

        if (alphaSave >= 0) canvas.restoreToCount(alphaSave)
    }

    private fun drawChildren(
        canvas: Canvas,
        children: IntArray,
        canCache: Boolean,
        cacheDepth: Int,
        clipLeftDp: Float,
        clipRightDp: Float,
        clipTopDp: Float,
        clipBottomDp: Float,
        suppressVideoPunch: Boolean,
        skipCovered: Boolean,
    ) {
        val cullX = clipLeftDp.isFinite() && clipRightDp.isFinite()
        val cullY = clipTopDp.isFinite() && clipBottomDp.isFinite()
        for (cid in children) {
            val child = scene.nodeById(cid) ?: continue
            if (skipCovered && child.isCovered && !(ExactPredictiveBack.ENABLED && drawPbFrame != null &&
                    predictiveBack?.phase != ExactPredictiveBack.Phase.SETTLING_COMMIT &&
                    predictiveBack?.isIncomingNode(child.id) == true)
            ) continue
            val cgt = gestures.transformFor(child.id)
            val cdx = scene.transforms.dx(child) + (cgt?.tx ?: 0f)
            val cdy = scene.transforms.dy(child) + (cgt?.ty ?: 0f)
            val ch = cgt.heightOr(child.shownHeight)
            val nvBranch = nativeViewsEnabled && nativeViewAncestorCheck?.invoke(child.id) == true
            if (!nvBranch && !isRotatedOverlayChild(child, cgt) && child.canCull(scene, cgt) &&
                ((cullX && (child.shownX + cdx + child.shownWidth < clipLeftDp || child.shownX + cdx > clipRightDp)) ||
                    (cullY && (child.shownY + cdy + ch < clipTopDp || child.shownY + cdy > clipBottomDp)))
            ) continue
            val invCull = EXACT_NATIVE_VIEWS_ENABLED && cgt != null && (cgt.rotateDeg != 0f || cgt.scale != 1f)
            drawNode(
                canvas, child, canCache = canCache, cacheDepth = cacheDepth,
                clipLeftDp = if (cullX && !invCull) clipLeftDp - (child.shownX + cdx) else Float.NEGATIVE_INFINITY,
                clipRightDp = if (cullX && !invCull) clipRightDp - (child.shownX + cdx) else Float.POSITIVE_INFINITY,
                clipTopDp = if (cullY && !invCull) clipTopDp - (child.shownY + cdy) else Float.NEGATIVE_INFINITY,
                clipBottomDp = if (cullY && !invCull) clipBottomDp - (child.shownY + cdy) else Float.POSITIVE_INFINITY,
                suppressVideoPunch = suppressVideoPunch,
            )
        }
    }

    private fun invokePreLayerPunch(
        punch: NativeViewPreLayerPunch?, canvas: Canvas, node: SceneNode, wPx: Float, hPx: Float,
    ) {
        if (!EXACT_HOLES_ENABLED || punch == null) return
        punch(
            canvas, node, wPx, hPx, density, height.toFloat(), gestures.hiddenReorderRowId, gestures::transformFor,
            edges.holes(scene, activeScrollId, ::punchVideoShape),
        )
    }

    override fun dispatchHoverEvent(event: MotionEvent): Boolean {
        if (EXACT_VIDEO_CONTROLS_ENABLED && ax.isTouchExplorationActive() &&
            event.actionMasked != MotionEvent.ACTION_HOVER_EXIT
        ) {
            val hit = hitTest(event.x / density, event.y / density)
            if (hit.videoTap != null || hit.nativeViewId != 0 && scene.videoControls?.invoke(hit.nativeViewId) != null) return false
        }
        if (ax.dispatchHoverEvent(event)) return true
        if (EXACT_NATIVE_VIEWS_ENABLED && ax.lastHoverWasNativePassthrough) return false
        if (super.dispatchHoverEvent(event)) return true
        if (EXACT_NATIVE_VIEWS_ENABLED && ax.isTouchExplorationActive() && event.isFromSource(InputDevice.SOURCE_TOUCHSCREEN)) return false
        return EXACT_NATIVE_VIEWS_ENABLED && isPointOverContractOverlay(event)
    }

    private fun releaseVelocityTracker() {
        velocityTracker?.recycle()
        velocityTracker = null
    }

    override fun onTouchEvent(event: MotionEvent): Boolean = handleTouch(event, null)

    private fun processTouch(event: MotionEvent, handoffHit: CanvasHitResult?): Boolean {
        if (PRESS_DETAIL) rippleLayer.observeTouch(event)
        val action = event.actionMasked
        if (LAYOUT_PANS && action != MotionEvent.ACTION_MOVE) downHit?.discardPans()
        if (action == MotionEvent.ACTION_DOWN) {
            if (LAYOUT_PANS) gestures.cancelLayoutPan()
            gestures.rememberTouchOrigin(event)
        }
        if (ExactPredictiveBack.ENABLED) {
            if (swallowingTouchForPredictiveBack) {
                if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
                    swallowingTouchForPredictiveBack = false
                }
                return true
            }
            val pb = predictiveBack
            if (pb != null && pb.isActive && action != MotionEvent.ACTION_CANCEL) {
                if ((pb.phase == ExactPredictiveBack.Phase.SETTLING_CANCEL ||
                        pb.phase == ExactPredictiveBack.Phase.SETTLING_COMMIT) &&
                    action == MotionEvent.ACTION_DOWN
                ) {
                    cancelPredictiveBackImmediate()
                } else {
                    if (action == MotionEvent.ACTION_DOWN) {
                        swallowingTouchForPredictiveBack = true
                    }
                    return true
                }
            }
        }
        // The controller retires its owner on lift. Keep the id for the canvas release.
        val pan = LAYOUT_PANS && gestures.hasActivePan
        val route = action != MotionEvent.ACTION_DOWN && !pan && gestures.hasGestures()
        val owner = if (route) gestures.handoffPointerId else -1
        val decision = if (route) {
            gestures.onTouchEvent(event, SceneNode.EMPTY_INTS, activeScrollId)
        } else TouchDecision.PASS_THROUGH
        if (decision == TouchDecision.IGNORE_POINTER) {
            cancelActivePress()
            return true
        }
        if (decision == TouchDecision.CANCEL_HANDOFF) {
            finishHandoff { cancelScroll() }
            return true
        }
        val index = if (owner < 0) 0 else event.findPointerIndex(owner)
        val tracker = velocityTracker ?: VelocityTracker.obtain().also { velocityTracker = it }
        val x = if (index < 0) 0f else gestures.touchX(event, index)
        val y = if (index < 0) 0f else gestures.touchY(event, index)
        // setLocation shifts every pointer relative to index zero. Never move it to the owner.
        if (index == 0) gestures.addTouchSample(tracker, event, x, y)
        if (index > 0) gestures.addTouchSample(tracker, event, gestures.touchX(event), gestures.touchY(event))
        if (decision == TouchDecision.RELEASE_HANDOFF) {
            finishHandoff { releaseScroll(owner, index) }
            return true
        }
        val claimed = decision == TouchDecision.CLAIMED ||
            (LAYOUT_PANS && pan && gestures.continueLayoutPan(event, tracker))
        if (claimed && (action != MotionEvent.ACTION_CANCEL || owner >= 0)) {
            if (LAYOUT_PANS) downHit?.discardPans()
            if (draggingScroll) cancelScroll()
            dragging = false
            cancelActivePress()
            lastX = x
            lastY = y
            if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) finishTouch()
            return true
        }
        when (action) {
            MotionEvent.ACTION_DOWN -> {
                stopForGesture()
                downX = event.x
                downY = event.y
                lastX = x
                lastY = y
                dragging = false
                activeScrollAxis = SCROLL_AXIS_NONE
                val hits = handoffHit ?: hitTest(event.x / density, event.y / density)
                if ((nativeViewsEnabled || EXACT_VIDEO_CONTROLS_ENABLED) && handoffHit == null && hits.nativeViewId != 0) {
                    downTargetId = 0
                    downTargetGen = 0
                    activeScrollId = 0
                    downHit = null
                    releaseVelocityTracker()
                    return false
                }
                downTargetId = hits.pressableId
                downTargetGen = hits.pressableGen
                downTargetRev = scene.revision
                activeScrollId = hits.scrollId
                downHit = hits
                if (LAYOUT_PANS && hits.hasPan) hits.rememberPanDown(event)
                if (passThroughUnclaimedTouches && downTargetId == 0 && activeScrollId == 0 &&
                    !(LAYOUT_PANS && hits.hasPan) && hits.gestures.isEmpty() &&
                    !(nativeViewsEnabled && hits.hitAny && hasVisibleNativeViewAt?.invoke(event.x, event.y) == true)
                ) {
                    releaseVelocityTracker()
                    return false
                }
                if (gestures.hasGestures()) {
                    gestures.onTouchEvent(event, hits.gestureChain(), hits.scrollId)
                }
                val pressed = scene.nodes[downTargetId]
                if (downTargetId != 0 && pressed != null && hits.pressableW > 0f && hits.pressableH > 0f &&
                    (!EXACT_VIDEO_CONTROLS_ENABLED || hits.videoTap == null)
                ) {
                    rippleNodeId = downTargetId
                    rippleNodeGen = downTargetGen
                    ripple.pressNode(
                        scene,
                        pressed,
                        hits,
                        primitives.contentColour(scene, pressed, ink()),
                        gestures.transformFor(downTargetId),
                    )
                }
                return true
            }
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_POINTER_UP -> return true
            MotionEvent.ACTION_MOVE -> {
                // The finger can leave the tap radius and return within one batch.
                for (i in 0 until event.historySize) {
                    if (downTargetId == 0) break
                    val dx = event.getHistoricalX(i) - event.x + x - downX
                    val dy = event.getHistoricalY(i) - event.y + y - downY
                    if (exceededTouchSlop(dx, dy, touchSlop.toFloat())) cancelActivePress()
                }
                val starting = !dragging
                val totalDx = abs(x - downX)
                val totalDy = abs(y - downY)
                if (starting && exceededTouchSlop(totalDx, totalDy, touchSlop.toFloat())) {
                    val lock = downHit?.choose(scene, totalDx, totalDy) ?: ScrollAxisLock(0, SCROLL_AXIS_NONE)
                    if (gestures.claimDrag(downHit, event, downX, downY, lock.nodeId != 0)) {
                        if (LAYOUT_PANS && gestures.hasActivePan) {
                            gestures.startPanVelocity(tracker, event, downHit)
                            downHit = null
                        }
                        cancelActivePress()
                        return true
                    }
                    if (lock.nodeId != 0) {
                        activeScrollId = lock.nodeId
                        activeScrollAxis = lock.axis
                        if (LIST_PLACEMENT && lock.axis == SCROLL_AXIS_Y) {
                            downHit?.let { scene.placements.begin(scene, activeScrollId, it) }
                        }
                    }
                    if (LAYOUT_PANS) downHit?.discardPans()
                    dragging = true
                    cancelActivePress()
                }
                if (draggingScroll) {
                    val node = scene.nodes[activeScrollId]
                    if (node != null) {
                        val across = activeScrollAxis == SCROLL_AXIS_X
                        if (SCROLL_SNAP && starting) scene.beginSnap(node, across, scroller, density)
                        val delta = if (across) canvasScrollDelta(x, lastX, downX, touchSlop, starting)
                            else canvasScrollDelta(y, lastY, downY, touchSlop, starting)
                        val prev = if (across) node.scrollX else node.scrollY
                        val limit = scene.scrollLimit(node, across)
                        val next = (prev - delta / density).coerceIn(0f, limit)
                        if (next != prev) {
                            moveAlong(node, across, next)
                            reportVelocity(abs(delta) * 60f)
                        } else {
                            val edge = when {
                                delta > 0 && prev <= 0 -> if (across) edges.left else edges.top
                                delta < 0 && prev >= limit -> if (across) edges.right else edges.bottom
                                else -> null
                            }
                            val span = if (across) width else height
                            edge?.onPull(abs(delta) / span.coerceAtLeast(1))
                        }
                        invalidate()
                    }
                }
                lastX = x
                lastY = y
                return true
            }
            MotionEvent.ACTION_UP -> {
                val video = if (EXACT_VIDEO_CONTROLS_ENABLED) downHit?.videoTap else null
                if (draggingScroll) {
                    releaseScroll(owner, index)
                } else if (shouldFirePressOnUp(
                        dragging = dragging,
                        downTargetId = downTargetId,
                        downTargetGen = downTargetGen,
                        scene = scene,
                        downX = downX,
                        downY = downY,
                        upX = x,
                        upY = y,
                        touchSlopPx = touchSlop.toFloat(),
                        videoTap = video,
                    )
                ) {
                    if (video != null) {
                        video.tap()
                    } else {
                        ripple.release()
                        if (PRESS_DETAIL && event.isFromSource(InputDevice.SOURCE_CLASS_POINTER) &&
                            !(DATE_PICKERS && scene.isPicker(downTargetId))
                        ) {
                            val detail = rippleLayer.releaseCount(event, downTargetId, downTargetGen)
                            onGestureCommit(downTargetRev, downTargetId, downTargetGen, ACTIVATE, "0,0,0,$detail")
                        } else {
                            onPress(downTargetRev, downTargetId, downTargetGen)
                        }
                    }
                } else if (downTargetId != 0 && rippleNodeId == downTargetId) {
                    clearPressRipple()
                }
                finishTouch()
                return true
            }
            MotionEvent.ACTION_CANCEL -> {
                cancelActivePress()
                cancelScroll()
                finishTouch()
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    private val draggingScroll get() = dragging && activeScrollId != 0 && activeScrollAxis != SCROLL_AXIS_NONE
    private val capturedScroll get() = if (draggingScroll) activeScrollId else 0
    private val movingScroll get() = if (flinging || wheeling) activeScrollId else gestures.autoScrollListId

    private inline fun finishHandoff(endScroll: () -> Unit) {
        if (LAYOUT_PANS) downHit?.discardPans()
        cancelActivePress()
        if (draggingScroll) endScroll()
        finishTouch()
    }

    private fun releaseScroll(owner: Int, index: Int) {
        edges.release()
        val node = scene.nodes[activeScrollId]
        val across = activeScrollAxis == SCROLL_AXIS_X
        val velocity = velocityTracker.scrollVelocity(owner, index, across, maxFlingVel)
        if (node != null && scene.canReplayScroll(node, renderRootOverride) &&
            scroller.releaseScroll(scene, node, across, velocity, minFlingVel, density)
        ) {
            flinging = true
            reportVelocity(velocity)
            postOnAnimation(flingRunnable)
        } else {
            reportVelocity(0f)
            reports.flush(renderRootOverride, captured = capturedScroll)
        }
    }

    private fun cancelScroll() {
        if (LIST_PLACEMENT && activeScrollAxis == SCROLL_AXIS_Y) scene.placements.rest(scene, activeScrollId, downHit)
        val captured = capturedScroll
        activeScrollAxis = SCROLL_AXIS_NONE
        edges.release()
        reportVelocity(0f)
        reports.flush(renderRootOverride, captured = captured)
    }

    private fun finishTouch() {
        if (LIST_PLACEMENT && !flinging && activeScrollAxis == SCROLL_AXIS_Y) {
            scene.placements.rest(scene, activeScrollId, downHit)
        }
        dragging = false
        // Keep the original mount identity through the last fling frame.
        if (!flinging) {
            activeScrollAxis = SCROLL_AXIS_NONE
            downHit = null
        }
        downTargetId = 0
        downTargetGen = 0
        releaseVelocityTracker()
    }

    fun enableImmediateLiveAnnouncements() = ax.enableImmediateLiveAnnouncements()

    fun syncAccessibilityTrackingBeforeDelta() = ax.syncTrackingBeforeDelta()

    fun onSurfaceActivityChanged(active: Boolean) {
        if (LAYOUT_PANS && !active) gestures.cancelLayoutPan(downHit, drain = true)
        ax.onSurfaceActivityChanged(active)
    }

    override fun onWindowVisibilityChanged(visibility: Int) {
        super.onWindowVisibilityChanged(visibility)
        if (LAYOUT_PANS && visibility != VISIBLE) gestures.cancelLayoutPan(downHit, drain = true)
        ax.onSurfaceVisibilityChanged(visibility == VISIBLE)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (ExactPredictiveBack.ENABLED && (w != oldw || h != oldh)) {
            pbRender?.discardExitSnapshot()
            if (predictiveBack?.isActive == true) notifyPredictiveBackTransform()
        }
        if ((w != oldw || h != oldh) && w > 0 && h > 0) {
            ax.onVisibilityGeometryChanged()
            if ((EXACT_NATIVE_VIEWS_ENABLED && nativeViewsEnabled) || videoTransformListener != null) {
                post { gestures.onTransformUpdated?.invoke() }
            }
        }
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        ripple.layout()
        if (changed) ax.markGeometryStale()
        if (right > left && bottom > top) {
            ax.onLaidOut()
        }
    }

    override fun onDetachedFromWindow() {
        touchOwner = -1
        cancelActiveInteractionForPredictiveBack()
        if (ExactPredictiveBack.ENABLED) cancelPredictiveBackImmediate(clearGestureFence = true)
        clearPressRipple()
        if (PRESS_DETAIL) rippleLayer.tag = null
        ax.detach()
        super.onDetachedFromWindow()
        symbols.clear()
    }

    override fun getAccessibilityNodeProvider(): AccessibilityNodeProvider = ax

    internal fun focusSheetStart() = ax.focusSheetStart()

    internal fun focusedAccessibilityTarget(): Long = ax.focusedTarget()

    internal fun restoreAccessibilityTarget(packed: Long): Boolean = ax.restoreFocusTarget(packed)

    internal fun exportAccessibilityLiveState(): CanvasAccessibility.SavedLiveTrackingState = ax.exportLiveState()

    internal fun importAccessibilityLiveState(state: CanvasAccessibility.SavedLiveTrackingState?) = ax.importLiveState(state)

    internal data class ScrollAxisLock(val nodeId: Int, val axis: Int)
    internal data class ScrollStepResult(val nextX: Float, val nextY: Float)

    internal companion object {
        private const val LONG_PRESS = 15
        private const val MAX_RENDER_NODE_PX = 4096f
        internal const val PUNCH_SKIP_HIDDEN = -2
        const val SCROLL_AXIS_NONE = 0
        const val SCROLL_AXIS_Y = 1
        const val SCROLL_AXIS_X = 2

        fun exceededTouchSlop(totalDxPx: Float, totalDyPx: Float, touchSlopPx: Float): Boolean =
            totalDxPx * totalDxPx + totalDyPx * totalDyPx > touchSlopPx * touchSlopPx
    }
}
