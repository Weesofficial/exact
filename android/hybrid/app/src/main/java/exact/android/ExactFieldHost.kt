package exact.android

import android.content.Context
import android.graphics.Color
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.text.method.KeyListener
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout
import kotlin.math.roundToInt

internal val KeyEvent.isEnter get() = keyCode == KeyEvent.KEYCODE_ENTER || keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER

internal fun interface FieldSettlement {
    operator fun invoke(generation: Int, accepted: Boolean, engineQueued: Boolean)
}

internal fun interface FieldDispatch<T> {
    operator fun invoke(
        nodeId: Int,
        rev: Long,
        gen: Int,
        value: T,
        secure: Boolean,
        onSettled: FieldSettlement,
    )
}

/**
 * Session-owned native Android `EditText` host (`LLP 1172.015` E8–E9, `LLP 1246.000` D4).
 *
 * Projects `FieldHints` traits (keyboard, capitalization, return key, secure entry, autofill,
 * placeholder colour), enforces E9 queued-edit + `InputConnection` composition-end fencing,
 * captures password privacy on the UI thread, and gates `Event::Submit` behind preceding edits.
 */
internal class ExactFieldHost(
    private val context: Context,
    private val packageName: String,
    private val rootLayout: FrameLayout,
    @JvmField internal val scene: SceneState,
    internal val canvasView: ExactCanvasView?,
    @JvmField internal val isSurfaceActive: () -> Boolean = { canvasView?.isAnnouncementSurfaceActive?.invoke() != false },
    internal val fonts: ExactFontRegistry? = null,
    @JvmField internal val onDispatchText: FieldDispatch<String>,
    @JvmField internal val onDispatchEnd: FieldDispatch<FieldEnd>,
    private val onDispatchFocus: (
        nodeId: Int,
        rev: Long,
        gen: Int,
        hasFocus: Boolean,
    ) -> Unit,
    private val suppressFocusRestore: () -> Boolean = { false },
) : CompositionHost() {
    internal data class SavedFieldFocus(
        val nodeId: Int,
        val generation: Int,
        val selectionStart: Int,
        val selectionEnd: Int,
    )

    @JvmField internal val bindings = HashMap<Int, FieldBinding>(4)
    @JvmField internal var onPromptReturn: (() -> Unit)? = null
    @JvmField internal val savedFocusByScope = HashMap<Long, SavedFieldFocus>(4)
    private var predictiveBackFrame: ExactPredictiveBack.StackFrame? = null
    private var predictiveBackOutgoingRootId: Int = 0
    private var predictiveBackOutAbsXPx: Float = 0f
    private var predictiveBackOutAbsYPx: Float = 0f
    private var predictiveBackClipScratch: IntArray? = null
    private var predictiveBackClipRect: Rect? = null
    private val placement = FieldPlacement()
    internal val axManager = context.getSystemService(AccessibilityManager::class.java)

    init {
        if (FIELD_MOTION || EXIT_MOTION || NATIVE_SLOTS || UNIFORM) canvasView?.fieldHost = this
    }

    internal open class ExactEditText(context: Context) : InputEditText(context) {
        var onCompositionChanged: (() -> Unit)? = null
        // A later focus request replaces any earlier one for this editor.
        var pendingWindowFocus: Runnable? = null
        var axHidden: Boolean = false
        var port = 0
        var portX = 0f
        var portY = 0f
        var portScale = 1f
        var portScaleY = 1f
        var fieldScale = 1f
        var fieldScaleY = 1f

        fun applyFieldScale() {
            pivotX = 0f
            pivotY = 0f
            scaleX = fieldScale
            scaleY = fieldScaleY
        }
        var backPreview = false
        val drawInPort: Boolean get() = port != 0 && !backPreview
        val drawnBounds = RectF()
        var viewportClip: Rect? = null
        var binding: FieldBinding? = null
        /** Whether it may look different since a whole frame's picture of it. */
        var stale = true

        // Android tells the parent of no change to a view that has moved and was not drawn since. A move alone calls none of these.
        private fun looksDifferent() {
            if (!UNIFORM || stale) return
            stale = true
            (parent as? FieldScrollLayout)?.redraw()
        }

        override fun invalidate() {
            super.invalidate()
            looksDifferent()
        }

        override fun invalidateDrawable(drawable: Drawable) {
            super.invalidateDrawable(drawable)
            looksDifferent()
        }

        @Deprecated("Android calls it for each background")
        override fun setBackgroundDrawable(background: Drawable?) {
            @Suppress("DEPRECATION") super.setBackgroundDrawable(background)
            looksDifferent()
        }

        override fun drawableStateChanged() {
            super.drawableStateChanged()
            looksDifferent()
        }

        // The viewport is a sibling on the canvas, so Android only knows
        // the bounds of the editor's parent when it builds the node.
        fun clipAccessibilityBounds(info: AccessibilityNodeInfo) {
            val clip = viewportClip ?: return
            val origin = IntArray(2)
            getLocationOnScreen(origin)
            val bounds = Rect()
            info.getBoundsInScreen(bounds)
            // A negative factor swaps the edges.
            val x1 = origin[0] + (clip.left * scaleX).roundToInt()
            val x2 = origin[0] + (clip.right * scaleX).roundToInt()
            val y1 = origin[1] + (clip.top * scaleY).roundToInt()
            val y2 = origin[1] + (clip.bottom * scaleY).roundToInt()
            if (!bounds.intersect(minOf(x1, x2), minOf(y1, y2), maxOf(x1, x2), maxOf(y1, y2))) {
                bounds.setEmpty()
                info.isVisibleToUser = false
            }
            info.setBoundsInScreen(bounds)
            if (Build.VERSION.SDK_INT >= 34) {
                bounds.offset(-origin[0], -origin[1])
                getLocationInWindow(origin)
                bounds.offset(origin[0], origin[1])
                info.setBoundsInWindow(bounds)
            }
        }

        private fun outsideViewport(event: MotionEvent): Boolean {
            val clip = viewportClip ?: return false
            return event.x < clip.left || event.x >= clip.right || event.y < clip.top || event.y >= clip.bottom
        }

        override fun dispatchTouchEvent(event: MotionEvent): Boolean {
            if (event.actionMasked == MotionEvent.ACTION_DOWN) {
                if (outsideViewport(event) || binding?.acceptDown(event) == false) return false
            }
            return super.dispatchTouchEvent(event)
        }

        override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
            if (event.actionMasked == MotionEvent.ACTION_SCROLL && outsideViewport(event)) return false
            return super.dispatchGenericMotionEvent(event)
        }

        private var connection: FieldConnection? = null
        private var enterDown = false
        private var earlyRelease = -1L

        override fun onFocusChanged(focused: Boolean, direction: Int, previous: Rect?) {
            enterDown = false
            if (!focused) connection?.undoBatch()
            super.onFocusChanged(focused, direction, previous)
        }

        /**
         * Each Enter ends an `input`. TextView types a line break for one with a modifier, and before
         * API 30 for the one of the number pad.
         */
        private fun inputKey(event: KeyEvent): KeyEvent = if (!isSingleLine || !event.isEnter) returnKey(event) else KeyEvent(
            event.downTime, event.eventTime, event.action, KeyEvent.KEYCODE_ENTER, event.repeatCount, 0,
            event.deviceId, event.scanCode, event.flags, event.source,
        )

        // A keyboard can hold the press back while it edits, and let the release through.
        override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
            if (event.isEnter && event.repeatCount == 0) enterDown = true
            val sent = inputKey(event)
            val handled = super.onKeyDown(sent.keyCode, sent)
            if (enterDown && event.downTime == earlyRelease) onKeyUp(keyCode, KeyEvent.changeAction(event, KeyEvent.ACTION_UP))
            return handled
        }

        // Enter's release moves the focus. It waits for its press, and submit moves the focus itself.
        override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean {
            if (!event.isEnter) return super.onKeyUp(keyCode, event)
            if (!enterDown) earlyRelease = event.downTime
            val moves = enterDown && binding?.acceptsSubmit != true
            enterDown = false
            if (!moves) return true
            val sent = inputKey(event)
            return super.onKeyUp(sent.keyCode, sent)
        }

        internal val inImeBatchEdit: Boolean get() = (connection?.depth ?: 0) > 0

        /** Android is changing the text. It removes and restores the composing span on the way. */
        internal val editing: Boolean get() = edits > 0
        private var edits = 0

        override fun onBeginBatchEdit() {
            super.onBeginBatchEdit()
            edits++
        }

        override fun onEndBatchEdit() {
            super.onEndBatchEdit()
            // Android also calls this when the field loses the focus, without a beginning.
            if (edits > 0 && --edits == 0) changed()
        }

        override fun bringPointIntoView(offset: Int): Boolean {
            val moved = super.bringPointIntoView(offset)
            if (isSingleLine || isLayoutRequested) return moved
            val lines = layout ?: return moved
            val line = lines.getLineForOffset(offset)
            val visible = height - extendedPaddingTop - extendedPaddingBottom
            val y = caretScrollY(scrollY, visible, lines.getLineTop(line), lines.getLineBottom(line))
            if (y == scrollY) return moved
            scrollTo(scrollX, y)
            return true
        }

        fun restoreSelection(anchor: Int, edge: Int) {
            val value = text ?: ""
            val start = clampSelectionUtf16(value, anchor)
            val end = clampSelectionUtf16(value, edge)
            if (selectionStart != start || selectionEnd != end) setSelection(start, end)
        }

        /** Take the focus for the app. A caret that nobody has moved goes after the text, as on iOS. */
        fun takeFocus(): Boolean {
            val unmoved = !isFocused && selectionStart <= 0 && selectionEnd <= 0
            if (!requestFocus()) return false
            if (unmoved) setSelection(length())
            return true
        }

        fun postWithWindowFocus(task: Runnable) {
            if (!hasWindowFocus()) {
                pendingWindowFocus = task
            } else if (FIELD_COMMANDS) {
                // A named blur can still cancel this request after it enters the UI queue.
                pendingWindowFocus = task
                post {
                    if (pendingWindowFocus !== task || !hasWindowFocus()) return@post
                    pendingWindowFocus = null
                    task.run()
                }
            } else {
                post(task)
            }
        }

        override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
            super.onWindowFocusChanged(hasWindowFocus)
            // Another window or app is in front. The field keeps its focus, so no blur ends the composition.
            if (!hasWindowFocus) {
                if (isFocused) binding?.endComposition()
            } else {
                val task = pendingWindowFocus ?: return
                pendingWindowFocus = null
                postWithWindowFocus(task)
            }
        }

        override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
            val next = super.onCreateInputConnection(outAttrs)?.let { FieldConnection(it) }
            offerAction(outAttrs)
            val wasBatching = inImeBatchEdit
            connection = next
            if (wasBatching) changed()
            if (FIELD_COMPOSITION && next != null && Build.VERSION.SDK_INT >= 33) {
                return next.observeAttributes(::composes, ::changed)
            }
            return next
        }

        // Old connections can finish the shared span. Only the current one controls the batch.
        private fun changed() {
            if (FIELD_LENGTH) finishLength()
            if (FIELD_COMPOSITION) binding?.sampleComposition()
            if (!inImeBatchEdit) onCompositionChanged?.invoke()
            // Kotlin leaves the call out of a plain host only when the constant stands alone.
            if (MARKDOWN_FIELD) if (!inImeBatchEdit) binding?.batchEnded()
        }

        private fun composes() {
            if (FIELD_COMPOSITION) binding?.beforeComposition()
        }

        private inner class FieldConnection(private val base: InputConnection) : InputConnectionWrapper(base, true) {
            var depth = 0
            private var before = ""

            override fun beginBatchEdit() = super.beginBatchEdit().also { if (it && depth++ == 0) before = text.toString() }

            // A keyboard may delete a word to write it again. Android drops the rest of the batch
            // when the focus goes, so take its start back and send what still arrives nowhere.
            fun undoBatch() {
                if (depth == 0) return
                if (text.toString() != before) text?.replace(0, length(), before)
                depth = 0
                base.closeConnection()
                setTarget(BaseInputConnection(this@ExactEditText, true))
                changed()
                // Android can keep this connection if the focus comes straight back.
                post { if (isFocused) context.getSystemService(InputMethodManager::class.java)?.restartInput(this@ExactEditText) }
            }

            override fun endBatchEdit() = super.endBatchEdit().also {
                if (depth > 0) depth--
                if (connection === this) changed()
            }

            override fun closeConnection() {
                super.closeConnection()
                if (connection === this) connection = null
                changed()
            }

            override fun finishComposingText() = super.finishComposingText().also { changed() }
            override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
                // Gboard takes Enter on a number pad and sends a line break. In an `input` it is still Enter.
                if (text?.toString() == "\n" && binding?.run { !isMultiline || isVertical } == true) return pressEnter()
                return super.commitText(text, newCursorPosition).also { changed() }
            }

            private fun pressEnter(): Boolean {
                val now = SystemClock.uptimeMillis()
                return intArrayOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP).all { action ->
                    sendKeyEvent(KeyEvent(
                        now, now, action, KeyEvent.KEYCODE_ENTER, 0, 0, KeyCharacterMap.VIRTUAL_KEYBOARD, 0,
                        KeyEvent.FLAG_SOFT_KEYBOARD or KeyEvent.FLAG_KEEP_TOUCH_MODE,
                    ))
                }
            }

            override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean {
                composes()
                return super.setComposingText(text, newCursorPosition).also { changed() }
            }
            override fun setComposingRegion(start: Int, end: Int) =
                super.setComposingRegion(start, end).also { changed() }
            override fun deleteSurroundingText(beforeLength: Int, afterLength: Int) =
                super.deleteSurroundingText(beforeLength, afterLength).also { changed() }
        }

        override fun onSelectionChanged(selStart: Int, selEnd: Int) {
            super.onSelectionChanged(selStart, selEnd)
            if (FIELD_LENGTH) finishLength()
            if (!inImeBatchEdit && !editing) onCompositionChanged?.invoke()
        }
    }

    internal inner class FieldBinding(val id: Int, val view: GrowingEditText, val defaultKeyListener: KeyListener?) : CompositionBinding(), FieldSettlement {
        var generation: Int = Int.MIN_VALUE
        val bounds = FrameLayout.LayoutParams(0, 0, Gravity.LEFT or Gravity.TOP)
        var bgColor: Int = 0
        var bgColorSet: Boolean = false
        var radiusPx: Float = -1f
        var borderPx: Int = -1
        var borderColor: Int = 0
        /** Whether the border in the editor's background is opaque and the whole border of the field. */
        var borderCovers: Boolean = false
        var fontSize: Float = -1f
        var typefaceKey: Long = typefaceKey(0, 400, false)
        var textColor: Int = 0
        var textColorSet: Boolean = false
        var hintColor: Int = 0
        var hintColorSet: Boolean = false
        var hint: String = ""
        var contentDesc: String = ""
        var testId: String = ""
        var isInvalid: Boolean = false
        var isAxHidden: Boolean = false
        var expandedState: Int = AccessibilityNodeInfo.EXPANDED_STATE_UNDEFINED
        @JvmField var fieldHints: Int = Int.MIN_VALUE
        var acceptsSubmit: Boolean = false
        var isDisabled: Boolean = false
        var isReadonly: Boolean = false
        var isMultiline: Boolean = false
        var controlledInput: Boolean = false
        var changeOnlyMode: Boolean = false
        var reportsBoth: Boolean = false
        /** The text before the first edit that `change` has not reported. */
        var changeStart: String? = null
        var isSecure: Boolean = false
        var suppressWatch: Boolean = false
        var pendingTextPosts: Int = 0
        var engineEditQueued: Boolean = false
        var lastDispatchedText: String = ""
        var lastAppliedEngineText: String = ""
        var pendingEngineText: String? = null
        var changeDraftDirty: Boolean = false
        var changeDraftOriginal: String = ""
        var deferredInputTypeHints: Int? = null

        fun acceptDown(event: MotionEvent): Boolean {
            if (canvasView == null || rootLayout !is FieldScrollLayout) return true
            val density = canvasView.primitives.density
            val x = (event.x * view.scaleX + view.x - canvasView.left) / density
            val y = (event.y * view.scaleY + view.y - canvasView.top) / density
            val hit = canvasView.hitTest(x, y, id)
            if (hit.fieldId != id) return false
            if (TEXT_SELECTION && !scene.leaveSelection(canvasView, x * density, y * density)) return false
            if (SWIPE_ROWS) canvasView.swipes?.closeRows()
            rootLayout.captureDown(view, scene, canvasView, event, hit)
            return true
        }

        override fun invoke(generation: Int, accepted: Boolean, engineQueued: Boolean) {
            if (this.generation != generation) return
            pendingTextPosts = (pendingTextPosts - 1).coerceAtLeast(0)
            this.engineEditQueued = engineQueued
            maybeReleaseHeldEngineText(this)
        }
    }

    private var focus: FieldFocus? = null

    fun sync(darkMode: Boolean) {
        if (rootLayout is FieldScrollLayout) rootLayout.refreshPendingContact()
        if (DISCLOSURES) dropClosed()
        if (scene.editableIds.isEmpty() && bindings.isEmpty()) return
        val density = context.resources.displayMetrics.density
        val rootOverride = canvasView?.renderRootOverride ?: 0
        // A reveal synchronizes all overlays at the new offsets before checking the footer.
        focus?.let { if (canvasView?.revealField(it) == true) return }
        syncEditableIds(darkMode, density, rootOverride, promptOnly = false)
    }

    /**
     * Synchronize editable `<input>` descendants inside a native prompt `AlertDialog` directly
     * into [rootLayout] without painting the surrounding alert subtree (`ExactCanvasView`),
     * matching Apple's `alert.addTextField` adoption.
     */
    fun syncPromptDialogFields(dialogNodeId: Int, darkMode: Boolean) {
        if (scene.editableIds.isEmpty() && bindings.isEmpty()) return
        val density = context.resources.displayMetrics.density
        syncEditableIds(darkMode, density, dialogNodeId, promptOnly = true)
    }

    private fun place(node: SceneNode, root: Int, density: Float, covers: AccessibilityOcclusion?): Boolean {
        // A field that `opacity` hides still takes the keyboard, as in CSS. A tap passes it by.
        if (node.inert || node.isCovered || (node.isDialogRoot && root != node.id) ||
            node.width <= 0f || node.height <= 0f
        ) return false
        if (NATIVE_SLOTS && scene.isSlotted(root) && scene.isHiddenByCoverOrInert(root, scene.windowRootOf(root))) return false
        val cv = canvasView
        if (!placement.resolve(scene, node, root, density) { cv?.gestureTransform(it) }) return false
        // A box passing over a field while the keyboard moves must not dismiss the keyboard.
        if (scene.keyboardMotion.isMoving && node.id in bindings) return true
        // What has scrolled out of view keeps its editor, and nothing can cover it.
        if (node.id in bindings && (placement.left >= placement.right || placement.top >= placement.bottom)) return true
        val (x, y) = placement.x to placement.y
        val farX = x + node.width * placement.scale
        val farY = y + node.height * placement.scaleY
        return cv == null || !scene.coveredByLaterSibling(
            node.id, minOf(x, farX), minOf(y, farY), maxOf(x, farX), maxOf(y, farY),
            cv::gestureTransform, cv.height / density, rootOverride = root, covers = covers,
        )
    }

    /** What the fields of one pass share to find what covers them. */
    private fun covers(density: Float) = canvasView?.let { AccessibilityOcclusion(it.height / density, it::gestureTransform) }

    /** Whether a scroll needs none of the views, as whole frames show pictures of their fields. They follow when it ends. */
    fun staysBehind(): Boolean {
        val canvas = canvasView?.takeIf { scene.uniform.shows(it) } ?: return false
        val density = canvas.primitives.density
        val covers = covers(density)
        // One can still come out from under what covered it, and has no editor then.
        for (id in scene.editableIds) {
            val node = scene.nodes[id] ?: continue
            if (id !in bindings && place(node, canvas.renderRootOverride, density, covers)) return false
        }
        behind = true
        return true
    }

    // Keep the input connection and selection intact. Only a visibility change needs a full sync.
    fun syncTransforms() {
        val cv = canvasView ?: return
        val density = cv.primitives.density
        val covers = covers(density)
        for (id in scene.editableIds) {
            val node = scene.nodes[id] ?: continue
            val binding = bindings[id]
            if (place(node, cv.renderRootOverride, density, covers) != (binding != null)) return sync(cv.isDarkMode)
            if (binding == null) continue
            syncGeometry(binding, node, density)
            if (KEYFRAMES && node.hasKeyframes && binding.bgColorSet && binding.bgColor != node.bgColor) {
                binding.bgColor = node.bgColor
                (binding.view.background as GradientDrawable).setColor(editorFill(node.bgColor))
            }
        }
        if (LAYOUT_MOTION && ExactPredictiveBack.ENABLED && predictiveBackFrame != null) refreshPredictiveBackTransforms()
        showBoxes()
    }

    private fun syncEditableIds(
        darkMode: Boolean,
        density: Float,
        rootOverride: Int,
        promptOnly: Boolean,
    ) {
        val live = HashSet<Int>(scene.editableIds.size)
        val covers = covers(density)
        var promptStackY = 0f
        var existingLiveFocused = false

        val orderedIds = if (promptOnly) {
            val found = ArrayList<Int>(4)
            collectPromptFieldsInOrder(rootOverride, found, 0)
            found
        } else {
            scene.editableIds
        }

        for (id in orderedIds) {
            val node = scene.nodes[id] ?: continue
            if (!place(node, rootOverride, density, covers)) continue
            val axHidden = scene.isEffectivelyAxHidden(id)
            live.add(id)
            if (DISCLOSURES) reopen(id)
            val existingBinding = bindings[id]
            val isNewBinding = existingBinding == null
            val binding = existingBinding ?: createBinding(id, node, axHidden)
            if (!isNewBinding && binding.view.isFocused) {
                existingLiveFocused = true
                savedFocusByScope.remove(scene.enclosingEntryVisit(id))
            }

            // Apply updated hidden accessibility gate BEFORE any generation-reset `setText()` so a
            // recycled visible `EditText` reused by an `aria-hidden` generation cannot emit
            // text-bearing accessibility events while resetting text.
            if (!isNewBinding) {
                syncAxHidden(binding, axHidden)
            }

            if (binding.generation != node.generation) {
                binding.view.pendingWindowFocus = null
                if (FIELD_COMPOSITION) binding.resetComposition()
                binding.generation = node.generation
                binding.view.id = View.generateViewId()
                binding.isInvalid = node.isAxInvalid
                binding.expandedState = CanvasAccessibility.expandedStateOf(node)
                binding.pendingTextPosts = 0
                binding.engineEditQueued = false
                binding.changeStart = null
                // The filter of the previous element would drop the lines of this value.
                binding.view.syncVertical(node.isVerticalInput)
                recordEngineText(binding, node.fieldText)
                setEditTextSafely(binding, node.fieldText, preserveCursor = false)
            }

            if (promptOnly) {
                val fieldH = node.height.coerceAtLeast(44f)
                binding.position(
                    0,
                    (promptStackY * density).roundToInt(),
                    FrameLayout.LayoutParams.MATCH_PARENT,
                    (fieldH * density).roundToInt().coerceAtLeast(1),
                )
                binding.view.alpha = placement.alpha
                promptStackY += fieldH + 8f
            } else {
                syncGeometry(binding, node, density)
            }
            if ((HOVER_LOOK || KEYFRAMES && node.hasKeyframes) && canvasView != null) {
                canvasView.withLooks { syncVisualStyle(binding, node, axHidden, darkMode, density) }
            } else syncVisualStyle(binding, node, axHidden, darkMode, density)
            syncTraitsAndPolicy(binding, node, forceApply = isNewBinding)
            if (EXACT_FIELD_SIZING_ENABLED) syncGrowingField(node, binding.view, density)
            if (SINGLE_LINE_INPUTS || binding.isMultiline) {
                syncFieldInsets(binding, node, density)
            }
            reconcileEngineText(binding, node.fieldText)

            if (FIELD_DECORATIONS) syncDecorations(binding)
            if (INLINE_ATOMS) syncPills(binding)
            if (MARKDOWN_FIELD) syncMarkdown(binding)

            if (isNewBinding) {
                installListeners(binding)
            }
        }

        if (DISCLOSURES && !promptOnly) closeEditors(live, canvasView)
        retireExcept(live, rootOverride, promptOnly)
        pruneStaleFocusScopes()
        if (ExactPredictiveBack.ENABLED && !promptOnly && predictiveBackFrame != null) {
            refreshPredictiveBackTransforms()
        }
        showBoxes()
        if (!promptOnly && !existingLiveFocused && !suppressFocusRestore()) {
            restoreSavedFocusIfEligible(live)
        }
        if (scene.autofocusRequests != null && isSurfaceActive() && !suppressFocusRestore()) {
            scene.takeAutofocus(live)?.let { autofocus(it) }
        }
    }

    internal fun autofocus(id: Int) {
        val command = focusCommand
        val binding = bindings.getValue(id)
        val generation = binding.generation
        val edit = binding.view
        fun current() = (!FIELD_COMMANDS || command == focusCommand) &&
            bindings[id] === binding && binding.generation == generation &&
            scene.nodes[id]?.generation == generation && !binding.isDisabled &&
            !binding.isReadonly && !binding.isAxHidden && edit.isShown && edit.hasWindowFocus() &&
            isSurfaceActive() && !suppressFocusRestore()

        // Let the mounted editor enter its window and preserve any user or restored focus.
        val focus = Runnable {
            if (!current()) return@Runnable
            val focused = rootLayout.findFocus()
            if (focused !== edit && focused?.onCheckIsTextEditor() == true) return@Runnable
            if (edit.takeFocus() && edit.showSoftInputOnFocus) {
                // Android establishes the input connection after the focus change.
                edit.postWithWindowFocus {
                    if (current() && edit.isFocused && edit.showSoftInputOnFocus) {
                        context.getSystemService(InputMethodManager::class.java)?.showSoftInput(edit, 0)
                    }
                }
            }
        }
        edit.postWithWindowFocus(focus)
    }

    /**
     * Lock native `EditText` overlays inside the outgoing route to the exact HWUI Predictive Back
     * preview transform (`pivot`, `scale`, `translation`) so fields never detach from their card.
     */
    fun applyPredictiveBackTransform(
        frame: ExactPredictiveBack.StackFrame?,
        outgoingRootId: Int,
        outgoingAbsXPx: Float,
        outgoingAbsYPx: Float,
    ) {
        if (!ExactPredictiveBack.ENABLED) return
        val hadActive = predictiveBackFrame != null
        val wasOver = predictiveBackFrame?.over == true
        predictiveBackFrame = frame
        predictiveBackOutgoingRootId = if (frame != null) outgoingRootId else 0
        predictiveBackOutAbsXPx = if (frame != null) outgoingAbsXPx else 0f
        predictiveBackOutAbsYPx = if (frame != null) outgoingAbsYPx else 0f
        if (frame == null && !hadActive) return
        if (wasOver || frame?.over == true) syncTransforms()
        refreshPredictiveBackTransforms()
        showBoxes()
    }

    /**
     * How much an old page that goes away shows of this field. Fields are over the canvas and so over
     * that page, except inside a scroller, where the canvas draws them.
     */
    private fun uncovered(id: Int): Float {
        val frame = predictiveBackFrame
        if (!ExactPredictiveBack.ENABLED || frame == null || !frame.over || placement.port != 0) return 1f
        val page = predictiveBackOutgoingRootId
        if (!ExactPredictiveBack.isDescendantOrSelf(scene, id, page)) return 1f
        val density = context.resources.displayMetrics.density
        return if (PAGE_KEYFRAMES) frame.uncovers(scene, id, page, density) { canvasView?.gestureTransform(it) } else frame.incomingAlpha
    }

    fun clearPredictiveBackTransform() {
        if (!ExactPredictiveBack.ENABLED) return
        applyPredictiveBackTransform(null, 0, 0f, 0f)
    }

    private fun refreshPredictiveBackTransforms() {
        if (!ExactPredictiveBack.ENABLED) return
        val frame = predictiveBackFrame
        val outId = predictiveBackOutgoingRootId
        val density = context.resources.displayMetrics.density
        for ((id, binding) in bindings) {
            val edit = binding.view
            val bounds = binding.bounds
            if (frame != null &&
                !frame.over &&
                outId != 0 &&
                bounds.height > 0 &&
                ExactPredictiveBack.isDescendantOrSelf(scene, id, outId)
            ) {
                edit.pivotX = predictiveBackOutAbsXPx + frame.pivotXPx - bounds.leftMargin.toFloat()
                edit.pivotY = predictiveBackOutAbsYPx + frame.pivotYPx - bounds.topMargin.toFloat()
                edit.scaleX = frame.outgoingScale
                edit.scaleY = frame.outgoingScale
                edit.translationX = frame.outgoingTxPx
                edit.translationY = frame.outgoingTyPx
                if (!edit.backPreview) {
                    edit.backPreview = true
                    if (edit.port != 0) rootLayout.invalidate()
                }
                val scratch = predictiveBackClipScratch ?: IntArray(4).also { predictiveBackClipScratch = it }
                val clipped = ExactPredictiveBack.computeLocalFieldClip(
                    scene = scene,
                    fieldNodeId = id,
                    outgoingRootId = outId,
                    fieldLeftPx = bounds.leftMargin,
                    fieldTopPx = bounds.topMargin,
                    fieldWidthPx = bounds.width,
                    fieldHeightPx = bounds.height,
                    density = density,
                    outClip = scratch,
                    frame = frame,
                    outgoingAbsXPx = predictiveBackOutAbsXPx,
                    outgoingAbsYPx = predictiveBackOutAbsYPx,
                )
                if (clipped) {
                    val rect = predictiveBackClipRect ?: Rect().also { predictiveBackClipRect = it }
                    rect.set(scratch[0], scratch[1], scratch[2], scratch[3])
                    edit.clipBounds = rect
                } else {
                    edit.clipBounds = null
                }
            } else if (edit.backPreview) {
                edit.translationX = 0f
                edit.translationY = 0f
                edit.applyFieldScale()
                edit.clipBounds = edit.viewportClip
                edit.backPreview = false
                if (edit.port != 0) rootLayout.invalidate()
            }
        }
    }

    private fun createBinding(id: Int, node: SceneNode, axHidden: Boolean): FieldBinding {
        val edit = GrowingEditText(context).apply {
            // Gboard keeps one undo history for all fields that share an id, so without one
            // Ctrl+Z writes the text of another field. Android would save the text of a view
            // with an id, which the engine keeps already.
            this.id = View.generateViewId()
            isSaveEnabled = false
            this.axHidden = axHidden
            accessibilityDelegate = object : View.AccessibilityDelegate() {
                private fun isAxSuppressed(host: View): Boolean {
                    val edit = host as? ExactEditText
                    return edit?.axHidden == true || edit?.viewportClip?.isEmpty == true ||
                        bindings[id]?.isAxHidden == true || !isSurfaceExposed()
                }

                override fun onInitializeAccessibilityNodeInfo(
                    host: View,
                    info: AccessibilityNodeInfo,
                ) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    val current = bindings[id]
                    if (NODE_VIEWS) canvasView?.nodeViews?.join(id, host, info)
                    if (isAxSuppressed(host)) {
                        info.isImportantForAccessibility = false
                        info.isVisibleToUser = false
                        info.isEditable = false
                        info.isFocusable = false
                        info.isClickable = false
                        info.isLongClickable = false
                        info.isEnabled = false
                        info.inputType = InputType.TYPE_NULL
                        info.viewIdResourceName = null
                        info.contentDescription = null
                        info.text = null
                        info.hintText = null
                        for (action in ArrayList(info.actionList)) {
                            info.removeAction(action)
                        }
                        return
                    }
                    current?.view?.clipAccessibilityBounds(info)
                    current?.view?.describeInput(info)
                    if (DESCRIPTIONS) scene.nodes[id]?.describe(info)
                    if (TEXT_LANGUAGE) info.contentDescription = info.contentDescription?.let { scene.nodes[id]?.spoken(it) ?: it }
                    val testId = current?.testId.orEmpty()
                    if (testId.isNotEmpty()) info.viewIdResourceName = "$packageName:id/$testId"
                    if (current?.isReadonly == true) {
                        info.isEditable = false
                        info.removeAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_TEXT)
                        info.removeAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_PASTE)
                        info.removeAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CUT)
                        if (Build.VERSION.SDK_INT >= 30) {
                            info.removeAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER)
                        }
                    }
                    if (current?.isInvalid == true) info.isContentInvalid = true
                    if (Build.VERSION.SDK_INT >= 36) {
                        val exp = current?.expandedState ?: AccessibilityNodeInfo.EXPANDED_STATE_UNDEFINED
                        if (exp != AccessibilityNodeInfo.EXPANDED_STATE_UNDEFINED) {
                            info.expandedState = exp
                        }
                    }
                }

                override fun sendAccessibilityEvent(host: View, eventType: Int) {
                    if (isAxSuppressed(host)) return
                    super.sendAccessibilityEvent(host, eventType)
                }

                override fun sendAccessibilityEventUnchecked(host: View, event: AccessibilityEvent) {
                    if (isAxSuppressed(host)) return
                    super.sendAccessibilityEventUnchecked(host, event)
                }

                override fun dispatchPopulateAccessibilityEvent(
                    host: View,
                    event: AccessibilityEvent,
                ): Boolean {
                    if (isAxSuppressed(host)) return false
                    return super.dispatchPopulateAccessibilityEvent(host, event)
                }

                override fun performAccessibilityAction(
                    host: View,
                    action: Int,
                    args: Bundle?,
                ): Boolean {
                    if (isAxSuppressed(host)) {
                        return if (action == AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS) {
                            super.performAccessibilityAction(host, action, args)
                        } else {
                            false
                        }
                    }
                    if (bindings[id]?.isReadonly == true && isReadonlyBlockedAction(action)) {
                        return false
                    }
                    return super.performAccessibilityAction(host, action, args)
                }
            }
            importantForAccessibility = if (axHidden) {
                View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            } else {
                View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
            }
        }
        val binding = FieldBinding(id, edit, edit.keyListener)
        binding.testId = node.testId
        binding.isInvalid = node.isAxInvalid
        binding.isAxHidden = axHidden
        binding.expandedState = CanvasAccessibility.expandedStateOf(node)
        binding.generation = node.generation
        recordEngineText(binding, node.fieldText)
        bindings[id] = binding
        setEditTextSafely(binding, node.fieldText, preserveCursor = false)
        rootLayout.addView(edit, binding.bounds)
        if (NODE_VIEWS) canvasView?.nodeViews?.set(id, edit)
        if (NATIVE_CONTROLS) edit.standFor(id)
        return binding
    }

    private fun installListeners(binding: FieldBinding) {
        val id = binding.id
        val edit = binding.view
        edit.binding = binding
        // An alert has no canvas of its own.
        if (KEY_SURFACES) (canvasView ?: (context as? ExactActivity)?.canvasView)?.let { edit.hearKeys(it, id) }
        if (CANVAS_SCROLL && rootLayout is FieldScrollLayout && canvasView != null) {
            // The canvas draws editors inside scroll ports.
            edit.setOnScrollChangeListener { _, _, _, _, _ ->
                if (edit.drawInPort) canvasView.invalidate()
            }
        }
        edit.onCompositionChanged = changed@{
            // Android closes the keyboard's connection inside setText, before the text changes.
            if (binding.suppressWatch) return@changed
            if (FIELD_COMPOSITION) startComposition(binding)
            val composing = isComposing(edit)
            if (!composing) {
                binding.deferredInputTypeHints?.let { deferred ->
                    binding.deferredInputTypeHints = null
                    applyInputType(binding, deferred)
                }
                if (FIELD_COMPOSITION && binding.submitAfterBatch) {
                    val target = scene.nodes[id]
                    if (target != null && target.generation == binding.generation && target.acceptsSubmit &&
                        !target.inert && !target.isDisabled && !target.isReadonlyField
                    ) {
                        commitAndEnd(id, binding, target, submit = true)
                        return@changed
                    }
                }
            }
            if (!binding.changeOnlyMode && !edit.inImeBatchEdit) dispatchLiveTextEdit(binding)
            if (!composing) {
                if (FIELD_COMPOSITION) finishComposition(binding)
                maybeReleaseHeldEngineText(binding)
            }
            if (FIELD_DECORATIONS) syncDecorations(binding)
            if (INLINE_ATOMS) syncPills(binding)
            if (MARKDOWN_FIELD) syncMarkdown(binding)
        }
        edit.setOnFocusChangeListener { _, hasFocus ->
            val target = scene.nodes[id]
            if (!hasFocus) {
                focus = null
                // The input method can finish the old connection after this handler runs, or never.
                binding.keepMarkedText()
                if (binding.changeOnlyMode && binding.changeDraftDirty) {
                    flushChangeDraft(id, binding)
                } else {
                    dispatchLiveTextEdit(binding)
                }
                if (FIELD_COMPOSITION) finishComposition(binding)
                if (binding.reportsBoth) finishChange(id, binding)
                maybeReleaseHeldEngineText(binding)
            } else {
                if (FIELD_SCHEME) binding.syncSelection(edit, target?.fieldHints, fieldTheme)
                // A service can edit the field before it is focused.
                if (!binding.changeDraftDirty) binding.changeDraftOriginal = edit.text?.toString() ?: ""
                if (canvasView != null) {
                    val current = FieldFocus(id, binding.generation)
                    focus = current
                    canvasView.revealField(current)
                }
            }
            if (FIELD_DECORATIONS) syncDecorations(binding)
            if (MARKDOWN_FIELD) syncMarkdown(binding)
            if (target != null && !target.inert && !target.isDisabled) {
                val shouldSend = !target.hasFieldPolicy ||
                    (if (hasFocus) target.listensFieldFocus else target.listensFieldBlur)
                if (shouldSend) {
                    onDispatchFocus(id, scene.revision, target.generation, hasFocus)
                }
            }
        }
        edit.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) {
                if (binding.suppressWatch) return
                // Backspace and replacement can remove the span without a connection callback.
                if (FIELD_COMPOSITION && !edit.inImeBatchEdit) {
                    val marked = binding.hasMark
                    binding.sampleComposition()
                    // The start goes out before the first edit, and the end after the last.
                    if (marked && !isComposing(edit)) edit.onCompositionChanged?.invoke() else startComposition(binding)
                }
                if (INLINE_ATOMS && !edit.inImeBatchEdit) syncPills(binding)
                if (MARKDOWN_FIELD) syncMarkdown(binding)
                if (binding.changeOnlyMode) {
                    binding.changeDraftDirty = !android.text.TextUtils.equals(s ?: "", binding.changeDraftOriginal)
                    return
                }
                // The keyboard may delete a word to write it again.
                if (edit.inImeBatchEdit) return
                dispatchLiveTextEdit(binding)
                maybeReleaseHeldEngineText(binding)
            }
        })
        edit.setOnEditorActionListener { v, actionId, event ->
            val target = scene.nodes[id] ?: return@setOnEditorActionListener false
            val prompt = if (ExactDialogHost.ENABLED && !binding.acceptsSubmit) onPromptReturn else null
            if (target.isDisabled || target.isReadonlyField) return@setOnEditorActionListener false
            val submits = prompt != null || binding.acceptsSubmit
            // Return adds a line here.
            if (!submits && binding.isMultiline && !edit.isVertical) return@setOnEditorActionListener false
            if (event != null) {
                if (!event.isEnter) return@setOnEditorActionListener false
                // TextView.doKeyDown() returns early without tracking ACTION_UP once
                // onEditorAction consumes ACTION_DOWN, so submit once on initial ACTION_DOWN.
                if (event.action != KeyEvent.ACTION_DOWN || event.repeatCount > 0) {
                    return@setOnEditorActionListener submits
                }
            } else {
                val action = if (actionId == EditorInfo.IME_NULL) {
                    v.imeOptions and EditorInfo.IME_MASK_ACTION
                } else {
                    actionId
                }
                val isSubmitAction = action == EditorInfo.IME_ACTION_DONE ||
                    action == EditorInfo.IME_ACTION_GO ||
                    action == EditorInfo.IME_ACTION_SEARCH ||
                    action == EditorInfo.IME_ACTION_SEND ||
                    action == EditorInfo.IME_ACTION_NEXT ||
                    action == EditorInfo.IME_ACTION_UNSPECIFIED
                if (!isSubmitAction) {
                    return@setOnEditorActionListener false
                }
            }
            if (prompt != null) {
                prompt()
                // Unconsumed, the soft keyboard's action hides it as in any other field.
                return@setOnEditorActionListener event != null
            }
            commitAndEnd(id, binding, target, submits)
            // Without a reader of Return the editor still hides the keyboard or goes to the next field.
            submits
        }
    }

    /** Send the text if the app has not heard it, also while the keyboard composes. */
    private fun dispatchLiveTextEdit(binding: FieldBinding) {
        val target = scene.nodes[binding.id] ?: return
        val live = binding.view.text ?: ""
        if (target.inert || target.isDisabled || target.isReadonlyField ||
            android.text.TextUtils.equals(live, binding.lastDispatchedText)
        ) return
        val value = live.toString()
        if (binding.changeStart == null) binding.changeStart = binding.lastDispatchedText
        binding.lastDispatchedText = value
        binding.pendingTextPosts += 1
        if (FIELD_COMPOSITION && dispatchMarked(binding, target.generation, value)) return
        onDispatchText(binding.id, scene.revision, target.generation, value, binding.isSecure, binding)
    }

    private fun syncGeometry(binding: FieldBinding, node: SceneNode, density: Float) {
        val wPx = (node.width * density).roundToInt().coerceAtLeast(1)
        val hPx = (node.height * density).roundToInt().coerceAtLeast(1)
        val lPx = (placement.x * density).roundToInt()
        val tPx = (placement.y * density).roundToInt()
        val edit = binding.view
        edit.alpha = placement.alpha * uncovered(node.id)
        if (rootLayout is FieldScrollLayout) {
            rootLayout.assignPort(edit, placement.port)
            if (placement.port != 0) {
                edit.portX = placement.portX * density
                edit.portY = placement.portY * density
                edit.portScale = placement.portScale
                edit.portScaleY = placement.portScaleY
            }
        }
        if (NODE_TRANSFORMS && (edit.fieldScale != placement.scale || edit.fieldScaleY != placement.scaleY)) {
            edit.fieldScale = placement.scale
            edit.fieldScaleY = placement.scaleY
            if (!edit.backPreview) edit.applyFieldScale()
        }
        if (UNIFORM && !settles && edit.port != 0 && edit.width == wPx && edit.height == hPx && scene.uniform.shows(canvasView)) {
            behind = true
            return
        }
        val left = (placement.left * density).roundToInt().coerceIn(0, wPx)
        val top = (placement.top * density).roundToInt().coerceIn(0, hPx)
        val right = (placement.right * density).roundToInt().coerceIn(left, wPx)
        val bottom = (placement.bottom * density).roundToInt().coerceIn(top, hPx)
        edit.viewportClip = if (left == 0 && top == 0 && right == wPx && bottom == hPx) {
            null
        } else {
            (edit.viewportClip ?: Rect()).apply { set(left, top, right, bottom) }
        }
        if (!edit.backPreview) edit.clipBounds = edit.viewportClip
        binding.position(lPx, tPx, wPx, hPx)
    }

    /**
     * Whether views stay where they were while whole frames show pictures of their fields. A view that moves has the window
     * draw a frame of its own.
     */
    private var behind = false
    private var settles = false

    /** Puts those views where the page shows their fields. A touch needs them there at once. */
    internal fun settle() {
        if (!behind) return
        behind = false
        settles = true
        syncTransforms()
        settles = false
        for (binding in bindings.values) binding.view.run {
            val to = binding.bounds
            if (width != to.width || height != to.height) return@run
            val (x, y) = rootLayout.paddingLeft + to.leftMargin to rootLayout.paddingTop + to.topMargin
            layout(x, y, x + width, y + height)
        }
    }

    internal fun FieldBinding.position(left: Int, top: Int, width: Int, height: Int) {
        val resized = bounds.width != width || bounds.height != height
        if (!resized && bounds.leftMargin == left && bounds.topMargin == top) return
        bounds.width = width
        bounds.height = height
        bounds.leftMargin = left
        bounds.topMargin = top
        // Measuring an editor scrolls its text back to the caret. A move alone does not need it.
        if (resized || view.parent !== rootLayout) view.layoutParams = bounds else rootLayout.requestLayout()
    }

    /** The field of an alert has no canvas. Accessibility services reach it while the alert is in front. */
    internal fun isSurfaceExposed(): Boolean =
        if (canvasView == null) isSurfaceActive() else canvasView.isAnnouncementSurfaceActive?.invoke() != false

    private fun syncAxHidden(binding: FieldBinding, axHidden: Boolean) {
        if (binding.isAxHidden == axHidden) return
        val edit = binding.view
        binding.isAxHidden = axHidden
        edit.axHidden = axHidden
        edit.importantForAccessibility = if (axHidden) {
            View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        } else {
            View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
        }
        if (axHidden) {
            binding.contentDesc = ""
            edit.contentDescription = null
        }
        if (rootLayout.isAttachedToWindow && axManager?.isEnabled == true && isSurfaceExposed()) {
            val event = CanvasAccessibility.newAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
            event.contentChangeTypes = AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE
            rootLayout.sendAccessibilityEventUnchecked(event)
        }
    }


    private fun syncTraitsAndPolicy(binding: FieldBinding, node: SceneNode, forceApply: Boolean) {
        val edit = binding.view
        val disabled = node.isDisabled
        val readonly = node.isReadonlyField
        val vertical = node.isVerticalInput
        val multiline = node.isFieldMultiline || vertical
        val acceptsSubmit = node.acceptsSubmit && !node.isFieldMultiline
        val policy = (node.flags and FLAG_FIELD_POLICY) != 0
        val hasInput = (node.flags and FLAG_FIELD_INPUT) != 0
        val hasChange = (node.flags and FLAG_FIELD_CHANGE) != 0
        binding.controlledInput = hasInput && (node.flags and (FLAG_FIELD_LITERAL or FLAG_FIELD_COMPUTED)) != 0
        binding.changeOnlyMode = policy && !hasInput && hasChange
        binding.reportsBoth = policy && hasInput && hasChange
        binding.acceptsSubmit = acceptsSubmit

        val horizontal = when (node.textAlign) {
            1 -> Gravity.CENTER_HORIZONTAL
            2 -> Gravity.RIGHT
            3 -> Gravity.LEFT
            else -> Gravity.START
        }
        val gravity = (if (node.isFieldMultiline) Gravity.TOP else Gravity.CENTER_VERTICAL) or horizontal
        if (edit.gravity != gravity) edit.gravity = gravity

        val multilineChanged = binding.isMultiline != multiline
        if (forceApply || multilineChanged) {
            binding.isMultiline = multiline
            edit.isSingleLine = !multiline
            edit.textDirection = View.TEXT_DIRECTION_FIRST_STRONG
            edit.includeFontPadding = !multiline
            if (!SINGLE_LINE_INPUTS && !multiline) {
                val padH = (10 * context.resources.displayMetrics.density).roundToInt()
                edit.setPadding(padH, 0, padH, 0)
            }
        }
        if (FIELD_LENGTH) binding.syncLength(node.fieldHints)
        edit.syncVertical(vertical)
        if (forceApply || binding.isDisabled != disabled) {
            binding.isDisabled = disabled
            edit.isEnabled = !disabled
        }
        // A scheme change must leave the input connection and its composing span alone.
        var hints = node.fieldHints?.traits ?: 0
        if (FIELD_SCHEME) hints = hints and DARK_FIELD_BIT.inv()
        if (forceApply || binding.isReadonly != readonly) {
            binding.isReadonly = readonly
            if (readonly) {
                edit.keyListener = null
                edit.isCursorVisible = false
                edit.showSoftInputOnFocus = false
            } else {
                edit.keyListener = binding.defaultKeyListener
                applyInputType(binding, hints)
                edit.isCursorVisible = true
                edit.showSoftInputOnFocus = ((hints ushr 3) and 0x7) != 1
            }
        }

        if (forceApply || multilineChanged || binding.fieldHints != hints) {
            val nextSecure = (hints and SECURE_BIT) != 0
            val secureChanged = binding.isSecure != nextSecure
            binding.fieldHints = hints
            binding.isSecure = nextSecure
            if (!forceApply && !secureChanged && isComposing(edit)) {
                binding.deferredInputTypeHints = hints
            } else {
                binding.deferredInputTypeHints = null
                applyInputType(binding, hints)
            }
            applyImeAndAutofill(binding, hints)
        }
        // The keyboard need not end the composition of a field that the app locks.
        if (FIELD_COMPOSITION && binding.started && (disabled || readonly || node.inert)) {
            edit.clearComposingText()
            binding.sampleComposition()
            edit.onCompositionChanged?.invoke()
        }
    }

    private fun reconcileEngineText(binding: FieldBinding, engineText: String) {
        if (engineText == binding.lastAppliedEngineText) {
            binding.pendingEngineText = null
            return
        }
        binding.pendingEngineText = engineText
        maybeReleaseHeldEngineText(binding)
    }

    internal fun maybeReleaseHeldEngineText(binding: FieldBinding) {
        if (binding.pendingTextPosts > 0 || binding.engineEditQueued || binding.view.editing) return
        if (FIELD_COMPOSITION && binding.hasMark) return
        // An input action can trim an edit back to the bound value without publishing a delta.
        val value = binding.pendingEngineText ?: binding.lastAppliedEngineText.takeIf {
            binding.controlledInput && it != binding.lastDispatchedText
        } ?: return
        if (!isComposing(binding.view)) applyEngineText(binding, value)
    }

    private fun recordEngineText(binding: FieldBinding, value: String) {
        binding.lastAppliedEngineText = value
        binding.lastDispatchedText = value
        binding.changeDraftOriginal = value
        binding.changeDraftDirty = false
        binding.pendingEngineText = null
    }

    private fun applyEngineText(binding: FieldBinding, value: String) {
        recordEngineText(binding, value)
        if (!android.text.TextUtils.equals(binding.view.text, value)) {
            // The app replaced the text, so what was typed before is no longer its change.
            binding.changeStart = null
            setEditTextSafely(binding, value, preserveCursor = binding.view.hasFocus())
            if (FIELD_DECORATIONS) syncDecorations(binding)
            if (INLINE_ATOMS) syncPills(binding)
            if (MARKDOWN_FIELD) syncMarkdown(binding)
        }
    }

    private fun setEditTextSafely(binding: FieldBinding, value: String, preserveCursor: Boolean) {
        val edit = binding.view
        val selection = if (preserveCursor) {
            resolvePreservedSelection(edit.length(), edit.selectionStart, edit.selectionEnd, value)
        } else null
        binding.suppressWatch = true
        try {
            if (MARKDOWN_FIELD) edit.resetMarkdownHistory()
            edit.keepTallLines {
                if (selection == null || !edit.replaceText(value, selection)) edit.setText(value)
            }
            if (selection != null) edit.setSelection(selection.first, selection.second)
        } finally {
            binding.suppressWatch = false
        }
    }

    /** The focused field of the surface or of a child in one of its native views. */
    fun focusedField(): SavedFieldFocus? {
        for ((id, binding) in bindings) {
            val edit = binding.view
            if (edit.isFocused) {
                return SavedFieldFocus(
                    nodeId = id,
                    generation = binding.generation,
                    selectionStart = edit.selectionStart.coerceAtLeast(0),
                    selectionEnd = edit.selectionEnd.coerceAtLeast(0),
                )
            }
        }
        if (NATIVE_SLOTS) scene.eachSlot { if (it.within === canvasView) it.fields.focusedField()?.let { field -> return field } }
        return null
    }

    fun restoreDeferredFocus() {
        pruneStaleFocusScopes()
        if (suppressFocusRestore() || bindings.isEmpty() || savedFocusByScope.isEmpty()) return
        if (bindings.values.any { it.view.isFocused }) return
        restoreSavedFocusIfEligible(bindings.keys)
    }

    fun restoreFocusIfLive(saved: SavedFieldFocus): Boolean {
        if (suppressFocusRestore() || bindings.values.any { it.view.isFocused }) return false
        val child = if (NATIVE_SLOTS) scene.slotOf(saved.nodeId)?.fields else null
        if (child != null && child !== this) return child.restoreFocusIfLive(saved)
        val binding = bindings[saved.nodeId] ?: return false
        val node = scene.nodes[saved.nodeId] ?: return false
        if (binding.generation != saved.generation || node.generation != saved.generation ||
            node.isDisabled || node.inert || node.isCovered
        ) {
            return false
        }
        savedFocusByScope.remove(scene.enclosingEntryVisit(saved.nodeId))
        applyRestoredFocus(binding, saved.selectionStart, saved.selectionEnd)
        return true
    }

    private fun pruneStaleFocusScopes() {
        if (savedFocusByScope.isEmpty()) return
        savedFocusByScope.entries.removeIf { (visit, saved) ->
            (visit != 0L && !scene.hasEntryVisit(visit)) ||
                scene.nodes[saved.nodeId]?.generation != saved.generation
        }
    }

    private fun restoreSavedFocusIfEligible(live: Set<Int>) {
        if (savedFocusByScope.isEmpty() || live.isEmpty()) return
        for (id in live) {
            val binding = bindings[id] ?: continue
            val node = scene.nodes[id] ?: continue
            val scope = scene.enclosingEntryVisit(id)
            val saved = savedFocusByScope[scope] ?: continue
            if (saved.nodeId != id) continue
            savedFocusByScope.remove(scope)
            if (binding.generation != saved.generation || node.generation != saved.generation ||
                node.isDisabled || node.inert || node.isCovered
            ) {
                continue
            }
            applyRestoredFocus(binding, saved.selectionStart, saved.selectionEnd)
            return
        }
    }

    private fun applyRestoredFocus(binding: FieldBinding, selStart: Int, selEnd: Int) {
        binding.view.restoreSelection(selStart, selEnd)
        binding.view.requestFocus()
    }

    fun destroy() {
        canvasView?.fieldHost = null
        clearPredictiveBackTransform()
        savedFocusByScope.clear()
        if (DISCLOSURES) dropClosed(all = true)
        if (MARKDOWN_FIELD) dropCommands()
        retireExcept(emptySet(), 0, promptOnly = true)
    }

    private fun retireExcept(live: Set<Int>, rootOverride: Int, promptOnly: Boolean) {
        bindings.entries.removeIf { (id, binding) ->
            if (id in live) return@removeIf false
            val edit = binding.view
            if (edit.isFocused) {
                if (!promptOnly) {
                    val node = scene.nodes[id]
                    if (node != null && node.generation == binding.generation && node.isEditable &&
                        !node.isDisabled && scene.isHiddenByCoverOrInert(id, scene.windowRootOf(rootOverride))
                    ) {
                        val scope = scene.enclosingEntryVisit(id)
                        if (scope == 0L || scene.hasEntryVisit(scope)) {
                            savedFocusByScope[scope] = SavedFieldFocus(
                                nodeId = id,
                                generation = binding.generation,
                                selectionStart = edit.selectionStart.coerceAtLeast(0),
                                selectionEnd = edit.selectionEnd.coerceAtLeast(0),
                            )
                        }
                    }
                }
                context.getSystemService(InputMethodManager::class.java)
                    ?.hideSoftInputFromWindow(edit.windowToken, 0)
            }
            edit.pendingWindowFocus = null
            if (MARKDOWN_FIELD) binding.batchEnded()
            edit.binding = null
            edit.onCompositionChanged = null
            if (binding.isSecure) {
                if (edit.isFocused && scene.nodes[id]?.generation == binding.generation) finishChange(id, binding)
                recordEngineText(binding, "")
                setEditTextSafely(binding, "", preserveCursor = false)
            }
            rootLayout.removeView(edit)
            if (NODE_VIEWS) canvasView?.nodeViews?.remove(id, edit)
            true
        }
    }

    private fun isReadonlyBlockedAction(action: Int): Boolean =
        action == AccessibilityNodeInfo.ACTION_SET_TEXT ||
            action == AccessibilityNodeInfo.ACTION_PASTE ||
            action == AccessibilityNodeInfo.ACTION_CUT ||
            (Build.VERSION.SDK_INT >= 30 &&
                action == AccessibilityNodeInfo.AccessibilityAction.ACTION_IME_ENTER.id)

    private fun isComposing(edit: EditText): Boolean {
        if (edit is ExactEditText && edit.inImeBatchEdit) return true
        val editable = edit.text ?: return false
        return BaseInputConnection.getComposingSpanStart(editable) >= 0
    }

    companion object {
        internal const val PLACEHOLDER_COLOURED_BIT = 1 shl 18

        // TextView leaves space beyond the caret even when that pushes the line out of view.
        internal fun caretScrollY(scroll: Int, visible: Int, top: Int, bottom: Int): Int =
            if (visible < bottom - top) scroll else scroll.coerceIn(bottom - visible, top)

        internal fun resolveFieldBackground(node: SceneNode, darkMode: Boolean): Int = when {
            (node.bgColor ushr 24) != 0 -> node.bgColor
            node.isFieldBare -> Color.TRANSPARENT
            else -> if (darkMode) 0xFF1E293B.toInt() else 0xFFF1F5F9.toInt()
        }

        internal fun clampSelectionUtf16(text: CharSequence, offset: Int): Int {
            val clamped = offset.coerceIn(0, text.length)
            if (clamped > 0 && clamped < text.length &&
                Character.isHighSurrogate(text[clamped - 1]) &&
                Character.isLowSurrogate(text[clamped])
            ) {
                return clamped - 1
            }
            return clamped
        }

        internal fun resolvePreservedSelection(
            prevLength: Int,
            prevStart: Int,
            prevEnd: Int,
            nextText: String,
        ): Pair<Int, Int> {
            if (prevStart < 0 || prevEnd < 0 || (prevStart == prevLength && prevEnd == prevLength)) {
                return nextText.length to nextText.length
            }
            return clampSelectionUtf16(nextText, prevStart) to clampSelectionUtf16(nextText, prevEnd)
        }
    }
}
