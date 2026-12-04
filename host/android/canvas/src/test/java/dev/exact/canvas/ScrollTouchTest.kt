package dev.exact.canvas

import android.app.Activity
import android.graphics.RenderNode
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.widget.FrameLayout
import org.junit.Assert.*
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.annotation.LooperMode
import org.robolectric.shadow.api.Shadow
import org.robolectric.util.ReflectionHelpers

/**
 * A finger on the reader's view, through [ExactView.onTouchEvent] as the platform delivers it: [Scrolling], the
 * hosted fields' dispatcher ([Fields]) and what reaches exact2, with exact2's answer for the touch's down
 * ([Native.under]) given when the test says, as a busy exact2 thread gives it late. Each gesture is played twice,
 * answered at once and answered after the finger has done all it does, and must scroll the same.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE, shadows = [ScrollTouchTest.Thread::class, ScrollTouchTest.Host::class])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@LooperMode(LooperMode.Mode.PAUSED)
class ScrollTouchTest {
    /** exact2's thread: what the reader sends it, and the answers it owes. */
    @Implements(Owner::class, isInAndroidSdk = false)
    class Thread {
        /** Each touch exact2 heard: 0 down, 1 up, 2 move, 3 cancel. */
        val touches = ArrayList<Int>()
        val touchWaits = ArrayList<Pair<Int, Long>>()
        val fingers = ArrayList<Pair<Int, Int>>()
        /** How far the reader moved each scroller, by id. */
        val moved = HashMap<Int, Float>()
        var heightRelease: ((IntArray) -> Unit)? = null
        var logicalY = 0f
        var scale = 1f
        var moveSeq = 0
        val answers = ArrayDeque<(IntArray) -> Unit>()
        @Implementation fun __constructor__(hwbuf: Boolean, fast: Boolean, priority: Int, intent: (String) -> String?) {}
        @Implementation fun under(x: Float, y: Float, done: (IntArray, Long) -> Unit) { answers.addLast { done(it, 0L) } }
        /** Where exact2's word for a pair goes after each touch or finger sent, in order ([Native.paired]). */
        val sent = ArrayList<Paired?>()
        val paired get() = sent.lastOrNull()
        /** Each finger's other finger and where it was, as sent with it ([Native.finger]). */
        val peers = ArrayList<Triple<Int, Float, Float>>()
        @Implementation fun touch(action: Int, x: Float, y: Float, tool: Int, waitMs: Long, at: Long, history: MotionEvent?, released: ((IntArray) -> Unit)?, paired: Paired?): Boolean {
            touches.add(action)
            touchWaits.add(action to waitMs)
            if (action == MotionEvent.ACTION_UP) heightRelease = released
            sent.add(paired)
            return false
        }
        @Implementation fun finger(action: Int, id: Int, x: Float, y: Float, tool: Int, at: Long, peer: Int, peerX: Float, peerY: Float, waitMs: Long, paired: Paired?): Boolean {
            fingers.add(action to id)
            peers.add(Triple(peer, peerX, peerY))
            sent.add(paired)
            return false
        }
        /** The owner thread's waits on the main thread ([Owner.answer]). */
        var waits = 0
        /** What exact2 was told of the touch itself: down, then lifted. */
        val touching = ArrayList<Boolean>()
        @Implementation fun touching(on: Boolean) { touching.add(on) }
        @Implementation fun scrolled(id: Int, dx: Float, dy: Float, rev: Int, seq: Int) {
            moved[id] = (moved[id] ?: 0f) + dx + dy
            logicalY = (logicalY + dy / scale).coerceIn(0f, 500f)
            moveSeq = seq
            Host.told.add("move $id")
        }
        @Implementation fun answer(waitMs: Long, f: () -> Unit): Boolean { waits++; return false }
        @Implementation fun call(f: () -> Unit) = f()
        val heldStates = ArrayList<Boolean>()
        @Implementation fun input() {}
        @Implementation fun held(on: Boolean) { heldStates.add(on) }
        @Implementation fun running(on: Boolean) {}
        @Implementation fun timerReader(view: Any) {}
        @Implementation fun timerReport(view: Any, scrolling: Boolean, sampling: Boolean, applied: Long, began: Long, ended: Long) {}
    }

    @Implements(Formas::class, isInAndroidSdk = false)
    class Placement {
        companion object { var calls = 0 }
        @Implementation fun placed() { calls++ }
    }

    @Implements(Native::class, isInAndroidSdk = false)
    class Host {
        companion object {
            @JvmStatic @Implementation fun __staticInitializer__() {}
            val sheetPositions = ArrayList<Pair<Float, Boolean>>()
            val sheetVelocities = ArrayList<Float>()
            @JvmStatic @Implementation fun sheetDrag(id: Int, generation: Int, top: Float, ended: Boolean, velocity: Float) {
                sheetPositions.add(top to ended)
                if (ended) sheetVelocities.add(velocity)
            }
            val fieldInputs = ArrayList<Int>()
            @JvmStatic @Implementation fun fieldInput(id: Int, generation: Int, kind: Int) { fieldInputs.add(kind) }
            @JvmStatic @Implementation fun fieldAction(id: Int, generation: Int, action: Int) {}
            @JvmStatic @Implementation fun fieldEdited(id: Int, generation: Int, seq: Int, value: String, start: Int, end: Int) {}
            @JvmStatic @Implementation fun fieldFocused(id: Int, generation: Int, focused: Boolean) {}
            @JvmStatic @Implementation fun fieldScrolled(id: Int, generation: Int, x: Int, y: Int) {}
            @JvmStatic @Implementation fun fieldSelected(id: Int, generation: Int, start: Int, end: Int) {}
            /** What exact2's thread was told of scrolling, in order: each move, and each drag's start and end. */
            val told = ArrayList<String>()
            val ends = ArrayList<FloatArray>()
            @JvmStatic @Implementation fun scrollDrag(id: Int, ended: Boolean, vx: Float, vy: Float, rest: Boolean, restX: Float, restY: Float, flings: Boolean) {
                told.add(if (!ended) "start $id" else if (flings) "end $id flings" else "end $id")
                if (ended) ends.add(floatArrayOf(vx, vy, restX, restY))
            }
            @JvmStatic @Implementation fun flingEnded(id: Int) { told.add("rest $id") }
            @JvmStatic @Implementation fun refresh(id: Int) { told.add("refresh $id") }
        }
    }

    private lateinit var activity: Activity
    private lateinit var view: ExactView
    private lateinit var thread: Thread
    private val slop get() = ViewConfiguration.get(activity).scaledTouchSlop
    private var time = 0L

    @Before fun setUp() {
        activity = Robolectric.buildActivity(Activity::class.java).setup().get()
        activity.intent.putExtra("warm", "0")
        view = ExactView(activity, false) {}
        activity.setContentView(FrameLayout(activity).also { it.addView(view, FrameLayout.LayoutParams(400, 800)) })
        val owner = Owner(false, false, 0) { null }
        thread = Shadow.extract(owner)
        Host.told.clear(); Host.ends.clear()
        Host.sheetPositions.clear(); Host.sheetVelocities.clear()
        Host.fieldInputs.clear()
        view.owner = owner
        view.ownerStarted(true)
    }

    /** A vertical scroller [id] at [offset] of [max], its port the view's top 400 by 800. */
    private fun scroller(id: Int, offset: Float, max: Float = 500f) =
        intArrayOf(id, 2, 0, 0, offset.toBits(), 0, max.toBits(), 0, 0, 400f.toBits(), 800f.toBits())

    /** exact2's answer: no claims, these scrollers innermost first, [field] under the touch. */
    private fun reply(vararg scrollers: IntArray, field: Int = 0) =
        intArrayOf(0, scrollers.size, field) + scrollers.fold(IntArray(0)) { a, s -> a + s }

    private fun answer(words: IntArray) = thread.answers.removeFirst()(words)

    private fun touch(action: Int, vararg fingers: Pair<Float, Float>, index: Int = 0, ids: IntArray? = null) {
        val props = Array(fingers.size) { k -> MotionEvent.PointerProperties().apply { id = ids?.get(k) ?: k; toolType = MotionEvent.TOOL_TYPE_FINGER } }
        val coords = Array(fingers.size) { k -> MotionEvent.PointerCoords().apply { x = fingers[k].first; y = fingers[k].second } }
        val e = MotionEvent.obtain(0, time, action or (index shl MotionEvent.ACTION_POINTER_INDEX_SHIFT), fingers.size,
            props, coords, 0, 0, 1f, 1f, 0, 0, android.view.InputDevice.SOURCE_TOUCHSCREEN, 0)
        time += 10
        view.dispatchTouchEvent(e)
        e.recycle()
    }
    /** One move of fingers 0, 1 and on, Android having batched [samples] into it, the last its current one. */
    private fun moves(vararg samples: List<Pair<Float, Float>>) {
        val n = samples[0].size
        val props = Array(n) { k -> MotionEvent.PointerProperties().apply { id = k; toolType = MotionEvent.TOOL_TYPE_FINGER } }
        fun coords(at: List<Pair<Float, Float>>) = Array(n) { k -> MotionEvent.PointerCoords().apply { x = at[k].first; y = at[k].second } }
        val e = MotionEvent.obtain(0, time, MotionEvent.ACTION_MOVE, n, props, coords(samples[0]),
            0, 0, 1f, 1f, 0, 0, android.view.InputDevice.SOURCE_TOUCHSCREEN, 0)
        for (sample in samples.drop(1)) { time += 4; e.addBatch(time, coords(sample), 0) }
        time += 10
        view.dispatchTouchEvent(e)
        e.recycle()
    }
    private fun down(y: Float) = touch(MotionEvent.ACTION_DOWN, 100f to y)
    private fun move(y: Float) = touch(MotionEvent.ACTION_MOVE, 100f to y)
    private fun up(y: Float) = touch(MotionEvent.ACTION_UP, 100f to y)

    @Config(shadows = [Placement::class])
    @Test fun aReaderMoveBringsAParkedNativeRowIntoViewWithoutAStream() {
        val module = object : NativeModule {
            override fun create(context: android.content.Context, props: org.json.JSONObject) = View(context)
            override fun update(view: View, props: org.json.JSONObject) {}
        }
        val natives = Natives(activity, { java.io.File(".") }, mapOf("test" to module))
        fun field(name: String) = ExactView::class.java.getDeclaredField(name).apply { isAccessible = true }
        try {
            view.layout(0, 0, 400, 800)
            view.natives = natives
            field("feed").setInt(view, 7)
            field("feedCount").setInt(view, 1)
            (field("feedIds").get(view) as IntArray)[0] = 21
            (field("feedTops").get(view) as FloatArray)[0] = 1220f
            (field("feedGroups").get(view) as IntArray)[0] = 7
            // The rows' group node, which the last stream drew and the reader's move translates
            ReflectionHelpers.getField<HashMap<Int, RenderNode>>(view, "groups")[7] = RenderNode("group")
            val scrolling = field("scrolling").get(view) as Scrolling
            scrolling.told(intArrayOf(1f.toBits(), 7, 14, 0, 0, 0, 0, 0, 0, 800f.toBits(), 0, 0))
            natives.lazy = true
            natives.ensure(1, 2, 100, 100, """{"module":"test"}""", 21)
            natives.near(emptySet(), emptySet(), setOf(21))
            assertEquals(0, natives.childCount)

            down(720f)
            answer(reply(scroller(7, 0f, 800f).also { it[1] = 14 }))
            Placement.calls = 0
            move(100f)
            assertTrue(thread.moved.getValue(7) > 420f)
            assertEquals("the entering row got its native view", 1, natives.childCount)
            assertEquals("each binding's place is checked once", 1, Placement.calls)
        } finally {
            (view.parent as FrameLayout).removeView(view)
            natives.destroyAll()
        }
    }

    @Test fun aStatementWithoutPaintClearsARejectedMove() {
        fun field(name: String) = ExactView::class.java.getDeclaredField(name).apply { isAccessible = true }
        val scrolling = field("scrolling").get(view) as Scrolling
        val queue = java.util.concurrent.ConcurrentLinkedQueue<Owner.Pub>()
        Owner::class.java.getDeclaredField("queue").apply { isAccessible = true }.set(view.owner, queue)
        val statement = intArrayOf(1f.toBits(), 7, 6, 0, 0, 400f.toBits(), 0, 400f.toBits(), 0, 500f.toBits(), 0, 0)
        fun publish(seq: Int) {
            queue.add(Owner.Pub((seq + 1).toLong(), null, true, seq, 0, statement, null, null, null))
            assertTrue(view.publish())
        }
        scrolling.told(statement)
        down(400f)
        answer(reply(scroller(7, 400f).also { it[1] = 6 }))
        move(300f)
        val delta = thread.moved.getValue(7)
        assertTrue(delta > 0f)
        assertEquals(-delta, scrolling.shift(7)!!, 0f)
        publish(0)
        assertEquals("the earlier statement still leaves the move pending", -delta, scrolling.shift(7)!!, 0f)
        publish(thread.moveSeq)
        assertEquals("the repeated statement clears the pending delta", 0f, scrolling.shift(7)!!, 0f)
    }

    /** [gesture] from a down at y 400, its answer [words] given at once and then given after it: what each scrolled,
     * by scroller, and what exact2 heard. */
    private fun both(words: IntArray, gesture: () -> Unit): List<Pair<Map<Int, Float>, List<Int>>> = listOf(true, false).map { soon ->
        setUp()
        down(400f)
        if (soon) answer(words)
        gesture()
        if (!soon) answer(words)
        HashMap(thread.moved) to ArrayList(thread.touches)
    }

    @Test fun fieldInputSeparatesPointerHardwareAndImeModality() {
        field(keeps = false)
        down(400f)
        answer(reply(field = 1))
        up(400f)
        assertEquals(listOf(1), Host.fieldInputs)
        val text = view.fields!!.text(1)!!
        Host.fieldInputs.clear()
        text.dispatchKeyEvent(android.view.KeyEvent(android.view.KeyEvent.ACTION_DOWN, android.view.KeyEvent.KEYCODE_DPAD_LEFT))
        assertEquals(listOf(2), Host.fieldInputs)
        Host.fieldInputs.clear()
        text.dispatchKeyEvent(android.view.KeyEvent(0, 0, android.view.KeyEvent.ACTION_DOWN,
            android.view.KeyEvent.KEYCODE_A, 0, android.view.KeyEvent.META_CTRL_ON))
        assertEquals(listOf(0), Host.fieldInputs)
        for (flags in listOf(android.view.KeyEvent.FLAG_SOFT_KEYBOARD, android.view.KeyEvent.FLAG_KEEP_TOUCH_MODE,
                android.view.KeyEvent.FLAG_SOFT_KEYBOARD or android.view.KeyEvent.FLAG_KEEP_TOUCH_MODE)) {
            for (code in listOf(android.view.KeyEvent.KEYCODE_DEL, android.view.KeyEvent.KEYCODE_ENTER, android.view.KeyEvent.KEYCODE_DPAD_LEFT)) {
                Host.fieldInputs.clear()
                text.dispatchKeyEvent(android.view.KeyEvent(0, 0, android.view.KeyEvent.ACTION_DOWN, code, 0, 0,
                    android.view.KeyCharacterMap.VIRTUAL_KEYBOARD, 0, flags))
                assertEquals("IME flags $flags, key $code", listOf(0), Host.fieldInputs)
            }
        }
        Host.fieldInputs.clear()
        text.onCreateInputConnection(android.view.inputmethod.EditorInfo())!!.deleteSurroundingText(1, 0)
        assertTrue(Host.fieldInputs.isNotEmpty())
        assertTrue(Host.fieldInputs.all { it == 0 })
    }

    @Test fun oneDragRaisesTheSheetScrollsTheListAndHandsBackTheUnusedTravel() {
        for (soon in listOf(true, false)) {
            setUp()
            Host.sheetPositions.clear()
            val words = reply(scroller(1, 0f)).also { it[0] = 32 or 6 } +
                intArrayOf(7, 1, 100f.toRawBits(), 0f.toRawBits(), 400f.toRawBits())
            down(400f)
            if (soon) answer(words)
            move(250f)
            if (soon) assertEquals(50f - slop, thread.moved.getValue(1), 0.01f)
            move(340f)
            up(340f)
            if (!soon) answer(words)
            assertEquals(0f, Host.sheetPositions.first().first, 0.01f)
            assertEquals(40f + slop, Host.sheetPositions.last().first, 0.01f)
            assertTrue(Host.sheetPositions.last().second)
            assertEquals(0f, thread.moved.getValue(1), 0.01f)
        }
    }

    @Test fun aNestedSheetClaimsOnlyItsFingerDirectionAndLeavesTheListsFling() {
        for ((claim, sign) in listOf(8 to -1f, 16 to 1f)) {
            val words = reply(scroller(1, 100f)).also { it[0] = claim }
            val (soon, late) = both(words) { move(400f + sign * 60f); up(400f + sign * 80f) }
            assertTrue(soon.first.isEmpty())
            assertEquals(soon, late)
            assertFalse(soon.second.contains(3))
            val (scroll, queued) = both(words) { move(400f - sign * 60f); up(400f - sign * 80f) }
            assertEquals(sign * (60f - slop), scroll.first[1]!!, 0.01f)
            assertEquals(scroll, queued)
            assertTrue("the list keeps its platform fling", view.scrolling().timerActive)
        }
    }

    /** A scroll takes the touch and exact2 hears its cancel with the finger still down: the reader tells exact2 of
     * the touch itself, before it routes it, until the last lift (LLP 1029.000.002 D9). */
    @Test fun exact2IsToldTheFingerIsDownUntilItLifts() {
        down(400f)
        answer(reply(scroller(1, 0f)))
        move(390f); move(370f); move(350f)
        assertEquals("the scroll took the touch", listOf(0, 2, 3), thread.touches)
        assertEquals("the finger is still down", listOf(true), thread.touching)
        up(350f)
        assertEquals(listOf(true, false), thread.touching)
    }

    @Test fun aLateAnswerTakesTheWayTheFingerWentPastTheSlop() {
        val (soon, late) = both(reply(scroller(1, 0f))) { move(390f); move(370f); move(350f) }
        assertEquals(50f - slop, soon.first[1]!!, 0.01f)
        assertEquals(soon.first, late.first)
        assertTrue(slop in 11..29)
        assertEquals("answered at once, exact2 hears the move within the slop", listOf(0, 2, 3), soon.second)
        assertEquals("a late hit replays the same contact before scrolling intercepts", soon.second, late.second)
    }

    @Test fun aFingerThatLiftedBeforeTheAnswerScrollsAndFlings() {
        val (soon, late) = both(reply(scroller(1, 0f))) { move(380f); move(340f); move(300f); up(300f) }
        assertEquals(100f - slop, late.first[1]!!, 0.01f)
        assertEquals(soon.first, late.first)
        assertTrue("the lift flings", view.scrolling().timerActive)
        // The queued contact is cancelled in exact2 as soon as scrolling intercepts it.
        assertEquals(soon.second, late.second)
    }

    private fun checkPendingPlacement(
        scale: Float, start: Float, travel: Float, recorded: Float, repainted: Float,
    ) {
        val touchSlop = slop
        activity.resources.displayMetrics.density = scale
        thread.logicalY = start
        thread.scale = scale
        val logicalMax = 500f
        val group = RenderNode("group")
        ReflectionHelpers.getField<HashMap<Int, RenderNode>>(view, "groups")[1] = group
        val scrolling = view.scrolling()
        fun told(now: Float, drawn: Float) {
            scrolling.told(intArrayOf(
                scale.toBits(), 1, 6, 0, 0, now.toBits(), 0, drawn.toBits(), 0, logicalMax.toBits(), 0, 0,
            ))
        }
        told(start, recorded)
        down(400f)
        answer(reply(scroller(1, start * scale, logicalMax * scale).also { it[1] = 6 }))
        move(400f - kotlin.math.sign(travel) * touchSlop - travel)
        assertEquals(travel, thread.moved[1]!!, 0.000001f)
        val shift = recorded - repainted
        assertEquals("pending placement", shift, group.translationY, 0f)
        assertEquals("pending culling", shift, scrolling.shift(1)!!, 0f)

        scrolling.acked(Int.MAX_VALUE)
        told(thread.logicalY, recorded)
        scrolling.place()
        assertEquals("acknowledged placement", shift, group.translationY, 0f)

        told(thread.logicalY, repainted)
        scrolling.place()
        assertEquals("repainted placement", 0f, group.translationY, 0f)
    }

    @Test fun aFractionalDragPlacesRowsOnTheRepaintPixel() {
        checkPendingPlacement(1f, 0.49f, 0.01953125f, 0f, 1f)
        setUp()
        checkPendingPlacement(1f, 0.4765625f, 0.015625f, 0f, 1f)
    }

    @Test fun aDragAt2625PredictsThePainterFromLogicalPoints() {
        checkPendingPlacement(2.625f, 0.5684523582458496f, -1f, 2f, 0f)
    }

    @Test fun aDragAt275PredictsThePainterFromLogicalPoints() {
        checkPendingPlacement(2.75f, 0f, 0.4921875f, 0f, 0f)
    }

    @Test fun theUpsOwnSampleMovesNothing() {
        // The platform's lists take a lift's position into its velocity, never into the drag.
        val (soon, late) = both(reply(scroller(1, 0f))) { move(380f); move(350f); up(320f) }
        assertEquals(50f - slop, late.first[1]!!, 0.01f)
        assertEquals(soon.first, late.first)
    }

    @Test fun aTurnAtTheEndIsNotLostToTheNetWay() {
        // Down past the top first, which nothing takes, then up past where the finger began: the scroll is the way
        // up from the turn, as it is live, not the way up from the down.
        val (soon, late) = both(reply(scroller(1, 0f))) { move(420f); move(440f); move(400f); move(360f) }
        assertEquals(80f, late.first[1]!!, 0.01f)
        assertEquals(soon.first, late.first)
    }

    @Test fun aTurnHandsOffBetweenNestedScrollersInOrder() {
        // The inner list is at its top and the outer one 100 down: down goes to the outer one, up to the inner.
        val words = reply(scroller(1, 0f), scroller(2, 100f))
        val (soon, late) = both(words) { move(420f); move(440f); move(400f); move(360f) }
        assertEquals(-(40f - slop), late.first[2]!!, 0.01f)
        assertEquals(80f, late.first[1]!!, 0.01f)
        assertEquals(soon.first, late.first)
    }

    @Test fun aSecondFingerTakesOverFromAFirstThatLiftedBeforeTheAnswer() {
        val (soon, late) = both(reply(scroller(1, 0f))) {
            touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 200f to 400f, index = 1)
            touch(MotionEvent.ACTION_POINTER_UP, 100f to 400f, 200f to 400f, index = 0)
            // The second finger is all that is down: it is pointer 1, at index 0.
            secondFinger(MotionEvent.ACTION_MOVE, 360f)
            secondFinger(MotionEvent.ACTION_MOVE, 340f)
        }
        assertEquals(60f - slop, late.first[1]!!, 0.01f)
        assertEquals(soon.first, late.first)
        // The drag has a finger: it goes on moving the list, and its lift ends it.
        secondFinger(MotionEvent.ACTION_MOVE, 300f)
        assertEquals(100f - slop, thread.moved[1]!!, 0.01f)
        secondFinger(MotionEvent.ACTION_UP, 300f)
        assertFalse(view.scrolling().dragging())
    }

    private fun secondFinger(action: Int, y: Float) {
        val props = arrayOf(MotionEvent.PointerProperties().apply { id = 1; toolType = MotionEvent.TOOL_TYPE_FINGER })
        val coords = arrayOf(MotionEvent.PointerCoords().apply { x = 200f; this.y = y })
        val e = MotionEvent.obtain(0, time, action, 1, props, coords, 0, 0, 1f, 1f, 0, 0, android.view.InputDevice.SOURCE_TOUCHSCREEN, 0)
        time += 10
        view.dispatchTouchEvent(e)
        e.recycle()
    }

    @Test fun anAnswerAfterTheActivityStoppedMovesNothing() {
        down(400f); move(380f); move(340f); move(300f); up(300f)
        view.running(false)
        answer(reply(scroller(1, 0f)))
        assertNull(thread.moved[1])
        assertFalse("no fling in a stopped window", view.scrolling().timerActive)
    }

    @Test fun anAnswerAfterTheViewLeftItsWindowMovesNothing() {
        down(400f); move(380f); move(340f); move(300f); up(300f)
        (view.parent as FrameLayout).removeView(view)
        answer(reply(scroller(1, 0f)))
        assertNull(thread.moved[1])
        assertFalse(view.scrolling().timerActive)
    }

    // A hosted text field under the finger ([Fields]): the touch is held for it until the answer.

    private fun field(keeps: Boolean): ArrayList<Int> {
        val fields = Fields(activity)
        (view.parent as FrameLayout).addView(fields)
        view.fields = fields
        fields.view = view
        fields.told(FieldsTest.statement(x = 50f, y = 380f, w = 100f, h = 40f))
        val got = ArrayList<Int>()
        fields.text(1)!!.setOnTouchListener { v, e ->
            got.add(e.actionMasked)
            // A field that drags its selection asks the views around it to leave it the touch.
            if (keeps && e.actionMasked == MotionEvent.ACTION_MOVE) v.parent.requestDisallowInterceptTouchEvent(true)
            false
        }
        return got
    }

    @Test fun aFieldGetsWhatItHeldUntilTheScrollTakesIt() {
        for (soon in listOf(true, false)) {
            setUp()
            val got = field(keeps = false)
            down(400f)
            if (soon) answer(reply(scroller(1, 0f), field = 1))
            move(396f); move(380f); move(360f); up(360f)
            if (!soon) answer(reply(scroller(1, 0f), field = 1))
            assertEquals("answered at once: $soon", listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE, MotionEvent.ACTION_CANCEL), got)
            assertEquals(40f - slop, thread.moved[1]!!, 0.01f)
            assertEquals("exact2 heard nothing of the field's touch", emptyList<Int>(), thread.touches)
        }
    }

    @Test fun aFieldThatKeepsItsTouchKeepsItWhenTheAnswerIsLate() {
        for (soon in listOf(true, false)) {
            setUp()
            val got = field(keeps = true)
            down(400f)
            if (soon) answer(reply(scroller(1, 0f), field = 1))
            move(396f); move(380f); move(360f); up(360f)
            if (!soon) answer(reply(scroller(1, 0f), field = 1))
            assertEquals("answered at once: $soon", listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE, MotionEvent.ACTION_MOVE,
                MotionEvent.ACTION_MOVE, MotionEvent.ACTION_UP), got)
            assertNull(thread.moved[1])
        }
    }

    @Test fun aTouchInAFieldTheAnswerDoesNotGiveItGoesToExact2UntilTheScrollTakesIt() {
        val got = field(keeps = false)
        down(400f); move(396f); move(380f); move(360f); up(360f)
        answer(reply(scroller(1, 0f), field = 0))
        assertEquals(emptyList<Int>(), got)
        assertEquals(listOf(0, 2, 3), thread.touches)
        assertEquals(40f - slop, thread.moved[1]!!, 0.01f)
    }

    // What exact2 is told of the drag itself: its `scrolldragstart` and `scrolldragend` ([Native.scrollDrag]).

    @Test fun aDragIsToldOnceBeforeItsFirstMoveAndItsEndWithTheFlingsRest() {
        down(400f); answer(reply(scroller(1, 0f), scroller(2, 0f)))
        move(380f); move(340f); move(300f); up(300f)
        // The innermost the drag moves is the one dragged; its moves follow its start, the end follows them.
        assertEquals(listOf("start 1", "move 1", "move 1", "move 1", "end 1 flings"), Host.told)
        val (vx, vy, restX, restY) = Host.ends.single().toList()
        assertEquals(0f, vx)
        assertTrue("a finger moving up scrolls toward the end: positive, px/s", vy > 1000f)
        assertTrue("the fling's rest is past where the lift left it", restY > 100f - slop)
        assertEquals(0f, restX)
        assertTrue(view.scrolling().timerActive)
    }

    @Test fun aFlingsEndIsToldWhenItStopsOrAFingerCatchesIt() {
        down(400f); answer(reply(scroller(1, 0f, max = 100000f)))
        move(380f); move(340f); move(300f); up(300f)
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(10))
        assertFalse(view.scrolling().timerActive)
        // The fling's moves come between its drag's end and its own.
        val end = Host.told.indexOf("end 1 flings")
        assertTrue(end > 0 && Host.told.subList(end + 1, Host.told.size - 1).all { it == "move 1" } && end + 1 < Host.told.size - 1)
        assertEquals("rest 1", Host.told.last())
        Host.told.clear()
        down(400f); answer(reply(scroller(1, 0f, max = 100000f)))
        move(380f); move(340f); move(300f); up(300f)
        // A finger on the list while it flings stops it and has it: the fling is over.
        down(400f)
        assertEquals(listOf("end 1 flings", "rest 1"), Host.told.takeLast(2))
        // The hit reply admits the new contact before its moves can scroll.
        answer(reply(scroller(1, 0f, max = 100000f)))
        move(380f)
        assertEquals(listOf("start 1", "move 1"), Host.told.takeLast(2))
    }

    @Test fun aDragLetGoOfStillRestsWhereItIs() {
        down(400f); answer(reply(scroller(1, 0f)))
        move(380f); move(340f)
        time += 500
        move(340f); up(340f)
        val end = Host.ends.single()
        assertTrue(kotlin.math.abs(end[1]) < ViewConfiguration.get(activity).scaledMinimumFlingVelocity)
        assertEquals(60f - slop, end[3], 0.01f)
        assertFalse(view.scrolling().timerActive)
    }

    @Test fun aDragTheSystemTakesOrAStopEndsIsToldItsEnd() {
        down(400f); answer(reply(scroller(1, 0f)))
        move(380f); move(340f)
        touch(MotionEvent.ACTION_CANCEL, 100f to 340f)
        assertEquals(listOf("start 1", "move 1", "move 1", "end 1"), Host.told)
        assertEquals(0f, Host.ends.single()[1])
        Host.told.clear()
        down(400f); answer(reply(scroller(1, 0f)))
        move(380f)
        view.running(false)
        assertEquals(listOf("start 1", "move 1", "end 1"), Host.told)
    }

    @Test fun aTouchThatNeverScrollsTellsNoDrag() {
        down(400f); answer(reply(scroller(1, 0f)))
        move(398f); up(398f)
        assertEquals(emptyList<String>(), Host.told)
    }

    // What a drag does to the keyboard: its scroller's `keyboardDismissMode` (bits 6 and 7 of its flags).

    private fun focusedField(): android.widget.EditText {
        field(keeps = false)
        view.isFocusableInTouchMode = true
        val text = view.fields!!.text(1)!!
        assertTrue(text.requestFocus())
        return text
    }

    private fun dragWith(dismiss: Int) {
        down(600f); answer(reply(scroller(1, 0f).also { it[1] = 2 or (dismiss shl 6) }))
        move(580f); move(540f)
    }

    @Test fun onDragPutsTheKeyboardAwayAsTheDragStarts() {
        val text = focusedField()
        dragWith(Dismissal.ON_DRAG)
        assertFalse("the field let go of the focus, as the person's own blur", text.isFocused)
    }

    @Test fun unsaidOrNoneOrInteractiveLeavesTheFieldFocusedAtTheStart() {
        for (dismiss in listOf(0, Dismissal.INTERACTIVE)) {
            setUp()
            val text = focusedField()
            dragWith(dismiss)
            up(540f)
            assertTrue("dismiss $dismiss", text.isFocused)
        }
    }

    // Pull to refresh: a scroller that hears `refresh` (flag bit 4), refreshing while bit 5 is set.

    private val main get() = org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper())
    private fun pull(): Refresh? {
        val scrollers = Scrolling::class.java.getDeclaredField("scrollers").apply { isAccessible = true }
        return (scrollers.get(view.scrolling()) as Map<*, *>).values.filterIsInstance<Scrolling.Scroller>()
            .mapNotNull { it.pull }.singleOrNull()
    }
    private fun refreshable(refreshing: Boolean = false) = scroller(1, 0f).also { it[1] = 2 or 16 or (if (refreshing) 32 else 0) }
    private fun statement(refreshing: Boolean) =
        view.scrolling().told(intArrayOf(1f.toBits(), 1, 2 or 16 or (if (refreshing) 32 else 0), 0, 0, 0, 0, 0, 0, 500f.toBits(), 0, 0))

    @Test fun aPullPastTheThresholdSendsRefreshAndTurnsUntilRefreshingEnds() {
        down(300f); answer(reply(refreshable()))
        move(320f); move(400f); move(500f)
        assertNull("the list does not move", thread.moved[1])
        val r = pull()!!
        assertTrue(r.fraction > 1f)
        up(500f)
        assertEquals("refresh 1", Host.told.last())
        assertTrue(r.spinning)
        statement(refreshing = true)
        main.idleFor(java.time.Duration.ofSeconds(2))
        assertTrue("refreshing keeps it turning past the wait for an app that starts nothing", r.spinning && pull() === r)
        assertEquals("it rests at the threshold", 1f, r.fraction, 0.001f)
        statement(refreshing = false)
        main.idleFor(java.time.Duration.ofSeconds(1))
        assertNull("it went back up and away", pull())
    }

    @Test fun aRefreshTheAppNeverStartsEndsAfterItsWait() {
        down(300f); answer(reply(refreshable()))
        move(320f); move(400f); move(500f); up(500f)
        assertEquals("refresh 1", Host.told.last())
        assertTrue(pull()!!.spinning)
        main.idleFor(java.time.Duration.ofSeconds(2))
        assertNull(pull())
    }

    @Test fun aPullShortOfTheThresholdSendsNothing() {
        down(300f); answer(reply(refreshable()))
        move(320f); move(360f)
        assertTrue(pull()!!.fraction in 0.01f..0.99f)
        up(360f)
        main.idleFor(java.time.Duration.ofSeconds(1))
        assertFalse(Host.told.contains("refresh 1"))
        assertNull(pull())
    }

    @Test fun aPullTakesTheFingerBackBeforeTheListScrolls() {
        down(300f); answer(reply(refreshable()))
        move(320f); move(400f)
        move(250f)
        assertEquals(150f - (100f - slop), thread.moved[1]!!, 0.01f)
        assertEquals(0f, pull()!!.fraction)
    }

    @Test fun aListThatIsRefreshingStretchesInstead() {
        down(300f); answer(reply(refreshable(refreshing = true)))
        move(320f); move(400f); move(500f); up(500f)
        assertNull(pull())
        assertFalse(Host.told.contains("refresh 1"))
    }

    @Test fun aListThatHearsNoRefreshIsNeverPulled() {
        down(300f); answer(reply(scroller(1, 0f)))
        move(320f); move(400f); move(500f); up(500f)
        assertNull(pull())
    }

    // What review of the first version found.

    @Test fun aTouchThatEndedBeforeItsAnswerScrollsThoughALaterTouchBegan() {
        down(400f); move(380f); move(340f); move(300f); up(300f)
        // The next touch comes down before exact2 has answered for the first.
        down(400f)
        assertEquals("only the first down has asked for its geometry", 1, thread.answers.size)
        answer(reply(scroller(1, 0f)))
        assertEquals(100f - slop, thread.moved[1]!!, 0.01f)
        assertEquals("its fling stopped where the next touch came down",
            listOf("start 1", "move 1", "move 1", "move 1", "end 1 flings", "rest 1"), Host.told)
        assertEquals("the first scroll cancels exact2; the next down catches its fling", listOf(0, 3), thread.touches)
        answer(reply(scroller(1, 0f)))
        move(380f); move(340f)
        assertEquals("the second scrolls on from there", 100f - slop + 60f, thread.moved[1]!!, 0.01f)
    }

    @Test fun aNestedDragTellsAndHoldsTheScrollerThatMoves() {
        // The inner list at its top, the outer one 100 down: a drag down moves only the outer one.
        down(400f); answer(reply(scroller(1, 0f), scroller(2, 100f)))
        move(420f); move(440f)
        assertEquals(listOf("start 2", "move 2", "move 2"), Host.told)
        // Back up: the way goes to the inner one first, which is dragged from then.
        move(300f)
        assertEquals(listOf("start 2", "move 2", "move 2", "start 1", "move 1"), Host.told)
        up(300f)
        assertTrue(Host.told.containsAll(listOf("end 2", "end 1")) || Host.told.containsAll(listOf("end 2 flings", "end 1 flings")))
    }

    @Test fun aNestedDragReadsTheKeyboardOfTheScrollerThatMoves() {
        for ((inner, outer) in listOf(Dismissal.ON_DRAG to 0, 0 to Dismissal.ON_DRAG)) {
            setUp()
            val text = focusedField()
            down(600f)
            answer(reply(scroller(1, 0f).also { it[1] = 2 or (inner shl 6) }, scroller(2, 100f).also { it[1] = 2 or (outer shl 6) }))
            move(620f); move(640f)
            assertEquals("the outer list moved; inner $inner, outer $outer", outer == 0, text.isFocused)
        }
    }

    @Test fun aPullTakenAllTheWayBackScrollsAndFlingsAsAnyDrag() {
        down(300f); answer(reply(refreshable()))
        move(320f); move(400f)
        move(250f); move(150f); move(50f); up(50f)
        assertTrue(thread.moved[1]!! > 0f)
        assertTrue("it flings", view.scrolling().timerActive)
        assertFalse(Host.told.contains("refresh 1"))
    }

    @Test fun aRefreshingListThatGoesStopsItsIndicator() {
        down(300f); answer(reply(refreshable()))
        move(320f); move(400f); move(500f); up(500f)
        statement(refreshing = true)
        val r = pull()!!
        assertTrue(r.turning)
        // The app takes the list away while it refreshes: the statement no longer has it.
        view.scrolling().told(intArrayOf(1f.toBits(), 2, 2, 0, 0, 0, 0, 0, 0, 500f.toBits(), 0, 0))
        assertNull(pull())
        assertFalse("its animator does not run on, holding the view", r.turning)
    }

    // Material’s ModalBottomSheet hands a flick at full height to its LazyColumn.
    // Android supplies the deceleration curve, including after the same touch raised the sheet.
    @Test fun aSharedListReleaseRunsTheAndroidFling() {
        down(350f)
        answer(reply(scroller(1, 80f)).also { it[0] = 2 })
        move(300f)
        up(250f)
        assertFalse(view.scrolling().timerActive)
        assertFalse(Host.told.contains("end 1 flings"))
        val release = intArrayOf(1, 1200f.toBits(), 0, 1f.toBits())
        thread.heightRelease!!.invoke(release)
        assertTrue(view.scrolling().timerActive)
        assertTrue(Host.told.contains("end 1 flings"))
        down(320f); answer(reply(scroller(1, 100f)).also { it[0] = 2 })
        move(350f)
        assertFalse(view.scrolling().dragging())
        assertTrue(Host.told.contains("rest 1"))
    }

    @Test fun aTapCatchingASharedFlingCannotActivateItsRow() {
        down(350f); answer(reply(scroller(1, 80f)).also { it[0] = 2 })
        move(300f); up(250f)
        thread.heightRelease!!(intArrayOf(1, 1200f.toBits(), 0, 1f.toBits()))
        thread.touches.clear()
        down(320f); answer(reply(scroller(1, 100f)).also { it[0] = 2 }); up(320f)
        assertTrue(thread.touches.contains(MotionEvent.ACTION_CANCEL))
        assertFalse(thread.touches.contains(MotionEvent.ACTION_UP))
    }

    @Test fun aScaledListsFlingUsesItsLocalVelocity() {
        fun throwAt(yScale: Float): Float {
            down(350f); answer(reply(scroller(1, 80f)).also { it[0] = 2 })
            move(300f); up(250f)
            thread.heightRelease!!(intArrayOf(1, 1200f.toBits(), 0, yScale.toBits()))
            val speed = Host.ends.last()[1]
            view.scrolling().released()
            return speed
        }
        val initial = throwAt(1f)
        assertTrue(initial > 0)
        assertEquals(initial / 2, throwAt(0.5f), 1f)
    }

    @Test fun aDelayedSheetReleaseLeavesTheNextDragAlone() {
        down(350f); answer(reply(scroller(1, 80f)).also { it[0] = 2 })
        move(300f); up(250f)
        val late = thread.heightRelease!!
        down(350f); answer(reply(scroller(1, 80f)))
        move(300f)
        val before = Host.told.toList()
        late(intArrayOf(1, 1200f.toBits(), 0, 1f.toBits()))
        assertEquals(before, Host.told)
        assertTrue(view.scrolling().dragging())
    }

    @Test fun rtlHorizontalScrollDragsIntoNegativeOffsetsAndClampsAtMin() {
        view.scrolling().told(intArrayOf(1f.toBits(), 1, 1, 0, 0, 0, 0, 0, 0, 0, (-400f).toBits(), 0))
        touch(MotionEvent.ACTION_DOWN, 200f to 200f)
        answer(reply(intArrayOf(1, 1, 0, 0, 0, 0, 0, 0, 0, 400f.toBits(), 800f.toBits())))
        // Dragging rightward in an RTL scroller moves into negative scroll offsets (minX = -400).
        touch(MotionEvent.ACTION_MOVE, 350f to 200f)
        assertEquals(-(150f - slop), thread.moved.getValue(1), 0.01f)
        // Further rightward travel clamps cleanly at minX = -400.
        touch(MotionEvent.ACTION_MOVE, 900f to 200f)
        assertEquals(-400f, thread.moved.getValue(1), 0.01f)
        touch(MotionEvent.ACTION_UP, 900f to 200f)
    }

    @Test fun columnReverseVerticalScrollDragsIntoNegativeOffsetsAndStopsAtZero() {
        view.scrolling().told(intArrayOf(1f.toBits(), 1, 2, 0, 0, 0, 0, 0, 0, 0, 0, (-400f).toBits()))
        // Dragging downward (finger moves +y) pulls older items into view (negative scroll offset).
        touch(MotionEvent.ACTION_DOWN, 200f to 200f)
        answer(reply(intArrayOf(1, 2, 0, 0, 0, 0, 0, 0, 0, 400f.toBits(), 800f.toBits())))
        touch(MotionEvent.ACTION_MOVE, 200f to 350f)
        assertEquals(-(150f - slop), thread.moved.getValue(1), 0.01f)
        // Further downward travel clamps cleanly at minY = -400.
        touch(MotionEvent.ACTION_MOVE, 200f to 900f)
        assertEquals(-400f, thread.moved.getValue(1), 0.01f)
        // Dragging back upward returns to 0 and stops (no blank space past newest item).
        touch(MotionEvent.ACTION_MOVE, 200f to 100f)
        assertEquals(0f, thread.moved.getValue(1), 0.01f)
        touch(MotionEvent.ACTION_UP, 200f to 100f)
    }

    // Two fingers on a transform: exact2 decides what they are (`contact/pinch.rs`), and the reader waits on its word.

    /** exact2's answer for a touch on a transform over a vertical list, [claims] the drag's own. */
    private fun onPhoto(claims: Int) = reply(scroller(1, 0f)).also { it[0] = claims or 512 }

    /** exact2's word for the pair ([Native.paired]): [kind] (1 the transform's, 2 a scroll's, 0 exact2 let go of the
     * touch, 3 neither while exact2 keeps it), then the rest of a scroll's. */
    private fun word(kind: Int, vararg rest: Int) = intArrayOf(kind) + rest

    /** A scroll's word: up and down, the pair's midpoint having gone [travel] px, its [fingers] then (-1 the touch's own,
     * -2 none), and [scroller]'s words. */
    private fun scrolls(travel: Float, vararg fingers: Int, scroller: IntArray = IntArray(0)) =
        word(2, 1, travel.toBits(), *fingers) + scroller

    /** exact2 gives its word after [call], the touch or finger the reader sent so numbered (the last by default), at
     * that call's batched sample [h] (-1 its own point). */
    private fun say(w: IntArray, call: Int = thread.sent.lastIndex, h: Int = -1, at: Long? = null) =
        thread.sent[call]!!(h, w, at)

    /** Both fingers down on the photo, at (100, 400) and (220, 400). */
    private fun pair(claims: Int = 1) {
        touch(MotionEvent.ACTION_DOWN, 100f to 400f)
        answer(onPhoto(claims))
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
    }

    @Test fun aPinchKeepsTheTouchAfterEitherFingerLifts() {
        // touch-action pan-y claims a sideways drag; pan-x pan-y claims none.
        for (claims in listOf(1, 0)) for (liftFirst in listOf(false, true)) {
            setUp()
            pair(claims)
            touch(MotionEvent.ACTION_MOVE, 100f to 330f, 220f to 470f)
            say(word(1))
            assertFalse(view.scrolling().dragging())
            thread.fingers.clear()
            // The finger left goes on up and down, and exact2 hears it to its lift.
            if (liftFirst) {
                touch(MotionEvent.ACTION_POINTER_UP, 100f to 330f, 220f to 470f, index = 0)
                touch(MotionEvent.ACTION_MOVE, 220f to 380f, ids = intArrayOf(1))
                touch(MotionEvent.ACTION_UP, 220f to 380f, ids = intArrayOf(1))
                assertEquals(listOf(2 to 1, 1 to 1), thread.fingers)
            } else {
                touch(MotionEvent.ACTION_POINTER_UP, 100f to 330f, 220f to 470f, index = 1)
                touch(MotionEvent.ACTION_MOVE, 100f to 250f)
                touch(MotionEvent.ACTION_UP, 100f to 250f)
                assertEquals(listOf(1 to 1), thread.fingers)
                assertEquals(1, thread.touches.last())
            }
            assertFalse(view.scrolling().dragging())
            assertNull(thread.moved[1])
            assertFalse(thread.touches.contains(3))
        }

        // Off a transform, a claimed row leaves two fingers the list's open axis, with no word to wait on.
        setUp()
        touch(MotionEvent.ACTION_DOWN, 100f to 400f)
        answer(reply(scroller(1, 0f)).also { it[0] = 1 })
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
        assertNull(thread.paired)
        touch(MotionEvent.ACTION_MOVE, 100f to 320f, 220f to 320f)
        assertTrue(view.scrolling().dragging())
        assertTrue(thread.moved[1]!! > 0f)
    }

    @Test fun exact2HearsThePairWhileTheReaderWaitsOnItsWord() {
        pair()
        // exact2 finds the pair a scroll at the first of the move's batched samples: the first finger's, sent second.
        val before = thread.sent.size
        moves(listOf(100f to 340f, 220f to 340f), listOf(100f to 300f, 220f to 300f))
        assertFalse(view.scrolling().dragging())
        assertNull(thread.moved[1])
        assertEquals(listOf(0, 2, 2), thread.touches)
        // The drag takes the way past the slop from that sample on, and exact2 lets go of the touch. The catching up
        // waits for exact2's paint of the list once.
        thread.waits = 0
        say(scrolls(-60f, -1, 1), call = before + 1)
        assertTrue(view.scrolling().dragging())
        assertEquals(100f - slop, thread.moved.getValue(1), 0.01f)
        assertEquals(3, thread.touches.last())
        assertEquals(1, thread.waits)
    }

    @Test fun theSampleOfAScrollIsTheOneExact2sWordCameAfter() {
        // Before Android 14 two samples can share a millisecond.
        pair()
        touch(MotionEvent.ACTION_MOVE, 100f to 400f - slop / 4f, 220f to 400f - slop / 4f)
        time -= 10
        touch(MotionEvent.ACTION_MOVE, 100f to 396f - slop, 220f to 396f - slop)
        say(scrolls(-4f - slop, -1, 1))
        assertEquals(4f, thread.moved.getValue(1), 0.01f)
    }

    @Test fun aSecondFingerExact2DoesNotPairLeavesTheFirstItsScroll() {
        // The second finger landed on a button in the photo. The fingers spread and part, and the first goes on up, all
        // before exact2's word that it let go of the touch.
        pair()
        val landed = thread.sent.lastIndex
        touch(MotionEvent.ACTION_MOVE, 100f to 400f, 300f to 400f)
        touch(MotionEvent.ACTION_POINTER_UP, 100f to 400f, 300f to 400f, index = 1)
        touch(MotionEvent.ACTION_MOVE, 100f to 300f)
        assertFalse(view.scrolling().dragging())
        say(word(0), call = landed)
        assertTrue(view.scrolling().dragging())
        assertEquals(100f - slop, thread.moved.getValue(1), 0.01f)

        // A finger that tapped elsewhere and lands again, with its id, is not waited on: exact2 let go of the touch.
        setUp()
        pair()
        val tapped = thread.sent.lastIndex
        touch(MotionEvent.ACTION_POINTER_UP, 100f to 400f, 220f to 400f, index = 1)
        say(word(0), call = tapped)
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
        assertNull(thread.paired)
        touch(MotionEvent.ACTION_MOVE, 100f to 320f, 220f to 320f)
        assertTrue(view.scrolling().dragging())
        assertTrue(thread.moved.getValue(1) > 0f)
    }

    @Test fun aTouchExact2LetGoOfLeavesTheListWhatThePhotoClaimed() {
        // A pan-y photo claims a sideways drag. The second finger lands on its button, the fingers spread sideways and
        // part, and the first goes on up: exact2 let go of the touch at the second finger's down, or after the spread.
        for (late in listOf(false, true)) {
            setUp()
            pair()
            val landed = thread.sent.lastIndex
            touch(MotionEvent.ACTION_MOVE, 80f to 400f, 240f to 400f)
            val spread = thread.sent.lastIndex
            touch(MotionEvent.ACTION_POINTER_UP, 80f to 400f, 240f to 400f, index = 1)
            touch(MotionEvent.ACTION_MOVE, 80f to 300f)
            say(word(0), call = if (late) spread else landed)
            assertEquals("late: $late", 100f - slop, thread.moved.getValue(1), 0.01f)
        }

        // The first finger had the photo's sideways drag already.
        setUp()
        touch(MotionEvent.ACTION_DOWN, 100f to 400f)
        answer(onPhoto(1))
        touch(MotionEvent.ACTION_MOVE, 140f to 400f)
        touch(MotionEvent.ACTION_POINTER_DOWN, 140f to 400f, 260f to 400f, index = 1)
        say(word(0))
        touch(MotionEvent.ACTION_POINTER_UP, 140f to 400f, 260f to 400f, index = 1)
        touch(MotionEvent.ACTION_MOVE, 140f to 300f)
        assertEquals(100f - slop, thread.moved.getValue(1), 0.01f)
    }

    @Test fun aSecondFingerExact2DoesNotPairAfterAPanLeavesTheListItsAxis() {
        // A child's `pan` in a `pan-x pan-y` photo had the drag sideways, and exact2 pairs no finger with it.
        touch(MotionEvent.ACTION_DOWN, 100f to 400f)
        answer(onPhoto(0))
        touch(MotionEvent.ACTION_MOVE, 140f to 400f)
        touch(MotionEvent.ACTION_POINTER_DOWN, 140f to 400f, 260f to 400f, index = 1)
        say(word(0))
        touch(MotionEvent.ACTION_MOVE, 140f to 300f, 260f to 300f)
        assertTrue(view.scrolling().dragging())
        assertTrue(thread.moved.getValue(1) > 0f)
    }

    @Test fun aSecondFingerJoiningTheTransformsDragIsTheTransforms() {
        // Past the slop and back within one batched move: exact2 saw the photo's drag begin, the reader only its end.
        touch(MotionEvent.ACTION_DOWN, 100f to 400f)
        answer(onPhoto(0))
        moves(listOf(100f + 3 * slop to 400f), listOf(100f to 400f))
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
        say(word(1))
        touch(MotionEvent.ACTION_MOVE, 100f to 300f, 220f to 300f)
        assertFalse(view.scrolling().dragging())
        assertNull(thread.moved[1])
        assertFalse(thread.touches.contains(3))
    }

    @Test fun aScrollExact2GivesThePairMovesTheListAsItIsNow() {
        // Rows came between the downs: at the first the list had no travel, or travel only sideways.
        for (first in listOf(reply(), reply(scroller(1, 0f).also { it[1] = 1 }))) {
            setUp()
            touch(MotionEvent.ACTION_DOWN, 100f to 400f)
            answer(first.also { it[0] = 512 })
            touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
            touch(MotionEvent.ACTION_MOVE, 100f to 340f, 220f to 340f)
            say(scrolls(-60f, -1, 1, scroller = scroller(1, 0f)))
            assertEquals(60f - slop, thread.moved[1] ?: 0f, 0.01f)
        }
    }

    @Test fun aPairsWordReadBeforeAReleaseKeepsTheReleasedPort() {
        // The list's claim record at publication 1, its release at 2 with the port as laid out: the pair's word, read
        // at 1 with the claimed port, keeps the released one
        val scrolling = view.scrolling()
        fun record(top: Float, height: Float, publication: Long) = scrolling.told(intArrayOf(1f.toBits(), 1, 2 or 1024,
            0, 0, 0, 0, 0, 500f.toBits(), 500f.toBits(), 0, 0, 0, 0, 0, top.toBits(), 400f.toBits(), height.toBits()), publication)
        touch(MotionEvent.ACTION_DOWN, 100f to 400f)
        answer(reply(scroller(1, 0f)).also { it[0] = 512 })
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
        record(30f, 700f, 1L)
        record(0f, 800f, 2L)
        touch(MotionEvent.ACTION_MOVE, 100f to 340f, 220f to 340f)
        say(scrolls(-60f, -1, 1, scroller = scroller(1, 0f).also { it[8] = 30f.toBits(); it[10] = 700f.toBits() }), at = 1L)
        val port = ((ReflectionHelpers.getField<Map<*, *>>(scrolling, "scrollers"))[1] as Scrolling.Scroller).port
        assertEquals(0f, port.top)
        assertEquals(800f, port.height())
    }

    @Test fun aScrollExact2FindsAtTheLastLiftTakesItsWayAndFlings() {
        // The second finger lifts before the pair moved; the first goes up within the slop, then past it with its lift.
        pair()
        touch(MotionEvent.ACTION_POINTER_UP, 100f to 400f, 220f to 400f, index = 1)
        move(400f - slop / 3f); move(400f - 2 * slop / 3f)
        up(340f)
        say(scrolls(-60f, -1, -2))
        assertEquals(60f - slop, thread.moved.getValue(1), 0.01f)
        assertTrue(Host.told.toString(), Host.told.contains("end 1 flings"))
    }

    @Test fun aScrollWhoseWordComesAfterTheTouchKeepsItsWay() {
        // The pair goes up past the slop and lifts, and the next touch comes down, all before exact2's word.
        pair()
        touch(MotionEvent.ACTION_MOVE, 100f to 340f, 220f to 340f)
        val crossed = thread.sent.lastIndex
        touch(MotionEvent.ACTION_POINTER_UP, 100f to 340f, 220f to 340f, index = 1)
        up(340f)
        down(500f)
        say(scrolls(-60f, -1, 1), call = crossed)
        assertEquals(60f - slop, thread.moved.getValue(1), 0.01f)
        assertTrue(Host.told.toString(), Host.told.any { it.startsWith("end 1") })
        // The touch that came down takes its own answer as ever.
        answer(reply(scroller(1, 60f - slop)))
        move(500f - 3 * slop)
        assertTrue(view.scrolling().dragging())

        // A cancel before the word ends the drag where it got to.
        setUp()
        pair()
        touch(MotionEvent.ACTION_MOVE, 100f to 340f, 220f to 340f)
        val moved = thread.sent.lastIndex
        touch(MotionEvent.ACTION_CANCEL, 100f to 340f, 220f to 340f)
        say(scrolls(-60f, -1, 1), call = moved)
        assertEquals(60f - slop, thread.moved.getValue(1), 0.01f)
        assertFalse(view.scrolling().timerActive)
    }

    @Test fun aPairsScrollFollowsItsMidpoint() {
        // The first finger stays and the second goes up: the midpoint goes half as far.
        pair()
        touch(MotionEvent.ACTION_MOVE, 100f to 400f, 220f to 340f)
        say(scrolls(-30f, -1, 1))
        val began = thread.moved.getValue(1)
        touch(MotionEvent.ACTION_MOVE, 100f to 400f, 220f to 300f)
        assertEquals(20f, thread.moved.getValue(1) - began, 0.01f)

        // A third finger, between the pair in the pointers' order, is not followed when the first lifts.
        setUp()
        pair()
        val ids = intArrayOf(0, 2, 1)
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 300f to 600f, 220f to 400f, index = 1, ids = ids)
        touch(MotionEvent.ACTION_MOVE, 100f to 340f, 300f to 600f, 220f to 340f, ids = ids)
        say(scrolls(-60f, -1, 1))
        val scrolled = thread.moved.getValue(1)
        touch(MotionEvent.ACTION_POINTER_UP, 100f to 340f, 300f to 600f, 220f to 340f, index = 0, ids = ids)
        touch(MotionEvent.ACTION_MOVE, 300f to 600f, 220f to 310f, ids = intArrayOf(2, 1))
        assertEquals(30f, thread.moved.getValue(1) - scrolled, 0.01f)
        touch(MotionEvent.ACTION_MOVE, 300f to 500f, 220f to 310f, ids = intArrayOf(2, 1))
        assertEquals(30f, thread.moved.getValue(1) - scrolled, 0.01f)

        // Nor is a third finger that taps after the pair crossed the slop, before exact2's word.
        setUp()
        pair()
        touch(MotionEvent.ACTION_MOVE, 100f to 400f, 220f to 340f)
        val crossed = thread.sent.lastIndex
        val three = intArrayOf(0, 1, 2)
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 340f, 300f to 600f, index = 2, ids = three)
        touch(MotionEvent.ACTION_POINTER_UP, 100f to 400f, 220f to 340f, 300f to 600f, index = 2, ids = three)
        say(scrolls(-30f, -1, 1), call = crossed)
        touch(MotionEvent.ACTION_MOVE, 100f to 400f, 220f to 300f)
        assertEquals(30f - slop + 20f, thread.moved.getValue(1), 0.01f)
    }

    @Test fun eachFingerOfAPairIsSentWithTheOtherAtTheSameSample() {
        // The touch's own finger lifts while the pair is undecided and lands again, with its id, in line with the other:
        // neither is the touch's own now, and each is sent with where the other is, so their moves together are one.
        pair()
        touch(MotionEvent.ACTION_POINTER_UP, 100f to 400f, 220f to 400f, index = 0)
        touch(MotionEvent.ACTION_POINTER_DOWN, 220f to 280f, 220f to 400f, index = 0)
        touch(MotionEvent.ACTION_MOVE, 220f to 279f, 220f to 399f)
        thread.peers.clear()
        touch(MotionEvent.ACTION_MOVE, 220f to 270f, 220f to 390f)
        assertEquals(listOf(Triple(1, 220f, 390f), Triple(0, 220f, 270f)), thread.peers)
    }

    @Test fun aScrollExact2FindsWithinTheReadersOwnSlopTakesTheTouch() {
        // The pair went the slop exactly in pixels, a hair past it in exact2's points.
        pair()
        touch(MotionEvent.ACTION_MOVE, 100f to 400f - slop, 220f to 400f - slop)
        say(scrolls(-(slop + 0.0001f), -1, 1))
        assertTrue(view.scrolling().dragging())
        // A spread after it is the scroll's too: exact2 let go of the touch.
        touch(MotionEvent.ACTION_MOVE, 60f to 380f - slop, 260f to 380f - slop)
        assertEquals(20f, thread.moved.getValue(1), 0.01f)
    }

    @Test fun aPairOnATransformInARaisedSheetRaisesIt() {
        // The sheet claims the vertical drag, which it shares with its list.
        touch(MotionEvent.ACTION_DOWN, 100f to 500f)
        answer(onSheet(scroller(1, 0f), 300f).also { it[0] = 32 or 4 or 2 or 512 })
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 500f, 220f to 500f, index = 1)
        touch(MotionEvent.ACTION_MOVE, 100f to 470f, 220f to 470f)
        val crossed = thread.sent.lastIndex
        touch(MotionEvent.ACTION_MOVE, 100f to 420f, 220f to 420f)
        say(scrolls(-30f, -1, 1), call = crossed)
        assertTrue(view.scrolling().dragging())
        assertTrue(Host.sheetPositions.isNotEmpty())
    }

    @Test fun aFieldThatKeepsItsTouchKeepsItsPair() {
        // A text area that is itself a photo's handle: exact2 hears none of its touch, so the reader waits on no word.
        val got = field(keeps = true)
        down(400f)
        answer(reply(scroller(1, 0f), field = 1).also { it[0] = 512 })
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 120f to 400f, index = 1)
        assertNull(thread.paired)
        touch(MotionEvent.ACTION_MOVE, 100f to 398f, 120f to 398f)
        touch(MotionEvent.ACTION_MOVE, 100f to 340f, 120f to 340f)
        touch(MotionEvent.ACTION_MOVE, 100f to 300f, 120f to 300f)
        touch(MotionEvent.ACTION_POINTER_UP, 100f to 300f, 120f to 300f, index = 1)
        up(300f)
        assertNull(thread.moved[1])
        assertFalse(got.contains(MotionEvent.ACTION_CANCEL))
        assertFalse(view.scrolling().timerActive)
    }

    @Test fun aCancelNamingOnlyTheLiftedFingerCancelsTheOneLeft() {
        touch(MotionEvent.ACTION_DOWN, 100f to 400f)
        answer(reply())
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
        touch(MotionEvent.ACTION_POINTER_UP, 100f to 400f, 220f to 400f, index = 0)
        thread.fingers.clear()
        touch(MotionEvent.ACTION_CANCEL, 100f to 400f, ids = intArrayOf(0))
        assertEquals(listOf(3 to 1), thread.fingers)
    }

    @Test fun multitouchHistoricalMovesDoNotBlockAndStopCancelsSecondaryFingers() {
        touch(MotionEvent.ACTION_DOWN, 100f to 400f)
        answer(reply().also { it[0] = 512 or 3 })
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
        thread.touchWaits.clear()

        // Build a batched 2-finger MOVE with 2 historical samples before the current sample.
        val props = Array(2) { k -> MotionEvent.PointerProperties().apply { id = k; toolType = MotionEvent.TOOL_TYPE_FINGER } }
        fun coords(x0: Float, y0: Float, x1: Float, y1: Float) = arrayOf(
            MotionEvent.PointerCoords().apply { x = x0; y = y0 },
            MotionEvent.PointerCoords().apply { x = x1; y = y1 },
        )
        val batched = MotionEvent.obtain(0, time, MotionEvent.ACTION_MOVE, 2, props, coords(105f, 400f, 225f, 400f),
            0, 0, 1f, 1f, 0, 0, android.view.InputDevice.SOURCE_TOUCHSCREEN, 0)
        batched.addBatch(time + 4, coords(110f, 400f, 230f, 400f), 0)
        batched.addBatch(time + 8, coords(115f, 400f, 235f, 400f), 0)
        time += 12
        view.dispatchTouchEvent(batched)
        batched.recycle()

        // Historical primary-finger samples use waitMs = 0L; only the current sample uses the default 2L wait.
        assertEquals(listOf(2 to 0L, 2 to 0L, 2 to 2L), thread.touchWaits)

        // Primary finger lifts while secondary finger 1 remains down; stopping view must cancel finger 1 once.
        touch(MotionEvent.ACTION_POINTER_UP, 115f to 400f, 235f to 400f, index = 0)
        thread.fingers.clear()
        view.running(false, false)
        assertEquals(listOf(3 to 1), thread.fingers)
        view.running(false, false)
        assertEquals("second stop must not re-send cancel", listOf(3 to 1), thread.fingers)

        // When primary is still down (engine == true), stopping sends touch(3) without redundant finger(3, 1).
        setUp()
        touch(MotionEvent.ACTION_DOWN, 100f to 400f)
        answer(reply().also { it[0] = 512 or 3 })
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
        thread.touches.clear(); thread.fingers.clear()
        view.running(false, false)
        assertEquals(listOf(3), thread.touches)
        assertTrue("engine cancel already cancels secondary fingers in exact2, got ${thread.fingers}", thread.fingers.isEmpty())

        // After primary lifts, scrollClaimed must cancel remaining secondary fingers directly.
        setUp()
        touch(MotionEvent.ACTION_DOWN, 100f to 400f)
        answer(reply().also { it[0] = 512 or 3 })
        touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
        touch(MotionEvent.ACTION_POINTER_UP, 100f to 400f, 220f to 400f, index = 0)
        thread.fingers.clear()
        view.cancelContact(220f, 400f, MotionEvent.TOOL_TYPE_FINGER)
        assertEquals(listOf(3 to 1), thread.fingers)
    }

    // A sheet and its list share a release: which of them takes the finger's velocity.

    /** exact2's answer for a touch on [list] in sheet 9, its top at [top] between its highest detent, 100, and its
     * lowest, 600; [then] follows the sheet's words (the module's, and the list's snap). */
    private fun onSheet(list: IntArray, top: Float, then: IntArray = IntArray(0)) =
        reply(list).also { it[0] = 32 } + intArrayOf(9, 1, top.toBits(), 100f.toBits(), 600f.toBits()) + then

    @Test fun aDownwardFlingTheListHasRoomForIsTheListsWhereverTheSheetIs() {
        for (top in listOf(300f, 120f)) {
            setUp()
            down(500f); answer(onSheet(scroller(1, 400f), top))
            // Up raises the sheet, toward or to its highest detent; down then scrolls the list back, short of its start.
            move(480f); move(420f)
            move(460f); move(520f); move(580f); move(640f); up(640f)
            assertEquals("sheet from $top", 0f, Host.sheetVelocities.single(), 0f)
            assertEquals("end 1 flings", Host.told.last())
            assertTrue(view.scrolling().timerActive)
        }
        // A list at its start has no room: the flick lowers the sheet, which takes it, and the list does not fling.
        setUp()
        down(500f); answer(onSheet(scroller(1, 0f), 140f))
        move(475f); move(440f)
        move(480f); move(530f); move(580f); move(630f); up(630f)
        assertTrue(Host.sheetVelocities.single() > 0f)
        assertFalse(view.scrolling().timerActive)
    }

    @Test fun aSnappingListFlingsToTheStopItsVelocityReaches() {
        // Mandatory, a stop every 100 px up and down.
        val snap = intArrayOf(4, 0, 0, 800f.toBits(), 6) +
            (0..5).fold(IntArray(0)) { a, k -> a + intArrayOf((100f * k).toBits(), (100f * k).toBits(), 0) }
        down(500f); answer(onSheet(scroller(1, 400f), 300f, IntArray(13) + snap))
        move(480f); move(420f)
        move(460f); move(520f); move(580f); move(640f); up(640f)
        // Let go of at 180, the nearest stop is 200: the fling goes past it.
        assertTrue("rests at ${Host.ends.single()[3]}", Host.ends.single()[3] <= 100f)
        assertEquals(0f, Host.sheetVelocities.single(), 0f)
    }

    @Test fun aFlickTheSheetTakesStillPutsTheFollowedKeyboardAway() {
        val finished = ArrayList<Boolean>()
        val keyboard = java.lang.reflect.Proxy.newProxyInstance(javaClass.classLoader,
            arrayOf(android.view.WindowInsetsAnimationController::class.java)) { _, m, args ->
            when (m.name) {
                "getShownStateInsets" -> android.graphics.Insets.of(0, 0, 0, 300)
                // Pulled less than half away: only the finger's velocity puts it away.
                "getCurrentInsets" -> android.graphics.Insets.of(0, 0, 0, 250)
                "getHiddenStateInsets" -> android.graphics.Insets.NONE
                "finish" -> { finished.add(args[0] as Boolean); null }
                else -> if (m.returnType == Boolean::class.javaPrimitiveType) false else null
            }
        }
        val dismissal = ReflectionHelpers.getField<Any>(view.scrolling(), "dismissal")
        ReflectionHelpers.setField(ReflectionHelpers.getField<Any>(dismissal, "control"), "held", keyboard)
        // The list scrolls back to its start and the rest of the flick lowers the sheet.
        down(300f); answer(onSheet(scroller(1, 50f).also { it[1] = 2 or (Dismissal.INTERACTIVE shl 6) }, 300f))
        move(340f); move(400f); move(460f); up(460f)
        assertTrue(Host.sheetVelocities.single() > 0f)
        assertEquals("the keyboard goes", listOf(false), finished)
    }

    @Test fun aPullToRefreshAtTheHighestDetentKeepsItsRelease() {
        down(500f); answer(onSheet(refreshable(), 140f))
        // Up raises the sheet to its highest detent; down pulls the list, at its start, past the threshold.
        move(470f); move(440f)
        move(480f); move(560f); move(640f); move(720f); up(720f)
        assertEquals("refresh 1", Host.told.last())
        assertEquals("the sheet stays", 0f, Host.sheetVelocities.single(), 0f)
    }

    @Test fun aHandoffOrANewDownEndsTheDragAndTheKeyboardsFollowing() {
        val following = {
            ReflectionHelpers.getField<Boolean>(ReflectionHelpers.getField<Any>(view.scrolling(), "dismissal"), "following")
        }
        val interactive = scroller(1, 0f).also { it[1] = 2 or (Dismissal.INTERACTIVE shl 6) }
        down(400f); answer(reply(interactive))
        move(370f); move(320f)
        assertTrue(following())
        view.scrolling().yieldToHosted()
        assertFalse(following())
        assertEquals("end 1", Host.told.last())
        // A down that replaces one that never lifted.
        setUp()
        down(400f); answer(reply(interactive))
        move(370f); move(320f)
        down(400f)
        assertFalse(following())
        assertEquals("end 1", Host.told.last())
        answer(reply(interactive))
        move(370f)
        assertEquals("the next drag is told its own start", listOf("end 1", "start 1", "move 1"), Host.told.takeLast(3))
    }

    @Test fun lateMoveAfterExpiredHoldRestartsExpiryCallback() {
        val warmField = ExactView::class.java.getDeclaredField("warm").apply { isAccessible = true }
        warmField.setBoolean(view, true)
        val holdMethod = ExactView::class.java.getDeclaredMethod("hold").apply { isAccessible = true }
        val holdFromField = ExactView::class.java.getDeclaredField("holdFrom").apply { isAccessible = true }
        val holdScheduledField = ExactView::class.java.getDeclaredField("holdScheduled").apply { isAccessible = true }
        down(200f); answer(reply())
        // Hold still past HOLD_MS (400 ms): hold() unpins and stops posting callbacks.
        holdFromField.setLong(view, System.nanoTime() - 500_000_000L)
        holdScheduledField.setBoolean(view, false)
        holdMethod.invoke(view)
        assertEquals(false, thread.heldStates.lastOrNull())
        assertFalse(holdScheduledField.getBoolean(view))

        // A later move re-pins and must restart the expiry callback so stillness unpins again.
        move(220f)
        assertTrue(holdScheduledField.getBoolean(view))
        assertEquals(true, thread.heldStates.lastOrNull())

        holdFromField.setLong(view, System.nanoTime() - 500_000_000L)
        holdScheduledField.setBoolean(view, false)
        holdMethod.invoke(view)
        assertEquals(false, thread.heldStates.lastOrNull())
    }

    @Test fun disabledWarmHoldUnpinsWithoutFrameCallbacks() {
        val warmField = ExactView::class.java.getDeclaredField("warm").apply { isAccessible = true }
        val holdScheduledField = ExactView::class.java.getDeclaredField("holdScheduled").apply { isAccessible = true }
        warmField.setBoolean(view, false)
        down(200f); answer(reply())
        move(220f)
        assertFalse("warm=0 must not schedule Choreographer wakeups", holdScheduledField.getBoolean(view))
        assertEquals(true, thread.heldStates.lastOrNull())
        org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(450))
        assertEquals("delayed unpin clears held after HOLD_MS", false, thread.heldStates.lastOrNull())
        move(240f)
        assertEquals(true, thread.heldStates.lastOrNull())
        view.running(false, host = false)
        assertEquals("running(false) unpins immediately", false, thread.heldStates.lastOrNull())
    }

    @Test fun historicalNaNDoesNotDropAValidCurrentMove() {
        val (soon, late) = both(reply(scroller(1, 0f))) {
            moves(listOf(100f to Float.NaN), listOf(100f to 340f))
        }
        assertEquals(60f - slop, late.first[1] ?: 0f, 0.01f)
        assertEquals(soon.first, late.first)
    }

    @Test fun partialNaNHandoffPreservesVerticalScrolling() {
        val (soon, late) = both(reply(scroller(1, 0f))) {
            touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
            touch(MotionEvent.ACTION_POINTER_UP, 100f to 400f, Float.NaN to 400f, index = 0)
            touch(MotionEvent.ACTION_MOVE, 220f to 340f, ids = intArrayOf(1))
            touch(MotionEvent.ACTION_MOVE, 220f to 280f, ids = intArrayOf(1))
        }
        assertEquals(120f - slop, late.first[1] ?: 0f, 0.01f)
        assertEquals(soon.first, late.first)
    }

    @Test fun partialNaNHandoffSubSlopFirstMoveMatchesMain() {
        val (soon, late) = both(reply(scroller(1, 0f))) {
            touch(MotionEvent.ACTION_POINTER_DOWN, 100f to 400f, 220f to 400f, index = 1)
            touch(MotionEvent.ACTION_POINTER_UP, 100f to 400f, Float.NaN to 400f, index = 0)
            touch(MotionEvent.ACTION_MOVE, 220f to 399f, ids = intArrayOf(1))
            touch(MotionEvent.ACTION_MOVE, 220f to 340f, ids = intArrayOf(1))
        }
        assertEquals(59f, late.first[1] ?: 0f, 0.01f)
        assertEquals(soon.first, late.first)
    }

    @Test fun nonFiniteXMoveStartsVerticalDragAsMainDoes() {
        val (soon, late) = both(reply(scroller(1, 0f))) {
            touch(MotionEvent.ACTION_MOVE, Float.NaN to 400f)
            touch(MotionEvent.ACTION_MOVE, 100f to 390f)
        }
        assertEquals(10f, late.first[1] ?: 0f, 0.01f)
        assertEquals(soon.first, late.first)
    }

    private fun ExactView.scrolling(): Scrolling =
        ExactView::class.java.getDeclaredField("scrolling").apply { isAccessible = true }.get(this) as Scrolling

    private fun Scrolling.dragging(): Boolean =
        Scrolling::class.java.getDeclaredField("mode").apply { isAccessible = true }.getInt(this) == 3
}
