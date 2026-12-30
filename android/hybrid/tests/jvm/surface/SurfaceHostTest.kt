package exact.android

import android.util.Log
import android.widget.FrameLayout
import dev.exact.shell.ExactAppSurface
import dev.exact.shell.ExactWorldSurface

/** The host of an app's own surfaces, between a stand-in view and a stand-in page. */
class SurfaceHostTest {
    private val activity = ExactActivity()
    private val root = FrameLayout()
    private val page = ExactCanvasView()
    private val host = ExactWorldHost()
    private val queue = ExactWorldPostQueue()
    private val records = ArrayList<String>()

    init {
        ExactAppSurface.opened.clear()
        Log.lines.clear()
        SurfaceNative.heard.clear()
        SurfaceNative.shown = emptyList()
        SurfaceNative.scene = emptyList()
        host.attach(activity, root, page, { name, json -> records.add("$name $json") })
        host.onStart()
        host.onResume()
        host.onWindowFocusChanged(true)
    }

    private fun row(node: Int, name: String, args: String, generation: Int = 1) =
        ShownSurface(node, generation, name, args.toByteArray())

    /** A turn after which the page shows `rows`, and the host has its scene. */
    private fun shows(vararg rows: ShownSurface) {
        SurfaceNative.shown = rows.toList()
        turn()
        SurfaceNative.scene = rows.toList()
        turn()
    }

    private fun turn() {
        activity.onOwner.addLast { queue.drainOnOwner(1L, host) {} }
        activity.settle()
    }

    private fun mounted() = ExactAppSurface.opened.last()

    private fun heard() = SurfaceNative.heard.toList().also { SurfaceNative.heard.clear() }

    fun theSurfaceTracksTheCanvasAndItsClip() {
        shows(row(4, "meter", ""))
        check(page.invalidations > 0)
        page.scene.dirty = 0
        val child = android.view.View(page.context)
        page.surfaces.singleOrNull()!!.onDescendantInvalidated(child, child)
        expect(4, page.scene.dirty)
        check(page.hasSurface(SceneNode(4, 1)))
        check(!page.hasSurface(SceneNode(4, 2)))
        fun draw(width: Float, outside: Boolean = false, corner: Boolean = false, height: Float = 80f): List<Int> {
            val canvas = android.graphics.Canvas()
            canvas.empty = outside
            page.drawSurface(SceneNode(4, 1), canvas, width, height, if (corner) android.graphics.Path() else null)
            expect(outside, canvas.empty)
            if (canvas.pixels.isNotEmpty()) {
                expect(width, canvas.pixels[0] * canvas.scaleX)
                expect(height, canvas.pixels[1] * canvas.scaleY)
            }
            return canvas.pixels
        }
        expect(emptyList<Int>(), draw(120f))
        mounted().listener.onReady()
        expect(listOf(120, 80), draw(120f))
        expect(emptyList<Int>(), draw(120f, corner = true))
        expect(emptyList<Int>(), draw(0f))
        val texture = page.surfaces.singleOrNull()!!.texture
        val before = texture.frames
        val hidden = android.graphics.Canvas()
        page.draw(hidden)
        expect(before + 1, texture.frames)
        expect(emptyList<Int>(), hidden.pixels)
        check(!hidden.empty)
        expect(emptyList<Int>(), draw(120f, outside = true))
        expect(listOf(1, 80), draw(0.1f))
        expect(listOf(90, 80), draw(90f))
        page.scene.isMoving = true
        expect(listOf(90, 80), draw(90f, height = 60f))
        expect(listOf(90, 80), draw(90f, height = 48f))
        page.scene.isMoving = false
        expect(listOf(90, 40), draw(90f, height = 40f))
        expect(1, ExactAppSurface.opened.size)
        expect(emptyList<Int>(), draw(4097f))
        expect(emptyList<Int>(), draw(4097f))
        expect(1, root.children.size)
        check(page.surfaces.singleOrNull() != null)
        activity.settle()
        expect(0, root.children.size)
        expect("destroy", mounted().calls.last())
        check(heard().single().startsWith("4 error Surface is 4097x80"))
        expect(null, page.surfaces.singleOrNull())
        shows(row(4, "meter", "changed"))
        expect(emptyList<Int>(), draw(120f))
        expect(1, ExactAppSurface.opened.size)
        shows(row(4, "meter", "", generation = 2))
        expect(2, ExactAppSurface.opened.size)
        shows()
    }

    fun aCachedParentNeverReplaysTheTexture() {
        shows(row(4, "meter", ""))
        val texture = page.surfaces.singleOrNull()!!.texture
        mounted().listener.onReady()
        val cached = mutableSetOf<Int>()
        var replays = 0
        page.paint = { canvas ->
            val parent = page.scene.parent
            if (page.hasSurfaceDescendant(parent) || cached.add(parent)) {
                page.drawSurface(SceneNode(4, 1), canvas, 32f, 24f, null)
            } else {
                replays++
            }
        }
        for (parent in listOf(2, 2, 3, 3)) {
            page.scene.parent = parent
            val before = texture.frames + replays
            page.draw(android.graphics.Canvas())
            expect(before + 1, texture.frames + replays)
            check(!page.hasSurfaceDescendant(if (parent == 2) 3 else 2))
        }
    }

    fun aSurfaceGetsItsArgumentsBeforeWhatThePageSends() {
        Native.posts.addLast(arrayOf("meter", "first"))
        Native.posts.addLast(arrayOf("meter", "second"))
        shows(row(4, "meter", "a=1"))
        val started = listOf("args a=1", "start", "resume", "focus true")
        expect(started + listOf("post first", "post second"), mounted().calls)
        expect(1, root.children.size)

        mounted().calls.clear()
        Native.posts.addLast(arrayOf("meter", "third"))
        shows(row(4, "meter", "a=2"))
        turn()
        expect(listOf("args a=2", "post third"), mounted().calls)
        expect(1, ExactAppSurface.opened.size)
    }

    fun thePageHearsEachTextOnceItHasTheCanvas() {
        SurfaceNative.shown = listOf(row(4, "meter", ""))
        turn()
        mounted().sends("one")
        activity.settle()
        SurfaceNative.scene = SurfaceNative.shown
        turn()
        expect(listOf("4 message one"), heard())
        SurfaceNative.scene = emptyList()
        mounted().sends("two")
        mounted().sends("pending")
        mounted().listener.onFailure("lost")
        activity.settle()
        expect(emptyList<String>(), heard())
        SurfaceNative.scene = SurfaceNative.shown
        turn()
        expect(listOf("4 message two", "4 message pending", "4 error lost"), heard())
        expect(2, activity.drains)

        mounted().sends("three")
        turn()
        expect(emptyList<String>(), heard())
        expect(0, root.children.size)
        expect(1, mounted().calls.count { it == "destroy" })
    }

    fun aNewCanvasGetsANewSurface() {
        shows(row(4, "meter", "a=1"))
        val first = mounted()
        shows(row(4, "meter", "a=1", generation = 2))
        expect("destroy", first.calls.last())
        expect(2, ExactAppSurface.opened.size)
        expect(1, root.children.size)
        first.sends("late")
        activity.settle()
        expect(emptyList<String>(), heard())
        shows()
        expect("destroy", mounted().calls.last())
        expect(0, root.children.size)
        expect(null, page.surfaces.singleOrNull())
    }

    private val four = Array(4) { row(it + 4, if (it == 2) "log" else "terminal", "$it") }
    private val fifth = row(8, "terminal", "4")

    fun panesHaveIndependentLives() {
        shows(*four, fifth)
        expect(4, root.children.size)
        val panes = ExactAppSurface.opened.toList()
        panes.forEach { it.listener.onReady() }
        for (id in 4..7) {
            page.drawSurface(SceneNode(id, 1), android.graphics.Canvas(), id * 10f, 80f, null)
        }
        expect(listOf(40, 50, 60, 70), page.surfaces.map { it.texture.width })
        val why = "At most 4 app surfaces can be mounted at a time. Remove one before showing \"terminal\"."
        expect(listOf("8 error $why"), heard())
        panes.first().answer = ExactWorldSurface.POST_FULL
        Native.posts.addLast(arrayOf("terminal", "all"))
        shows(fifth, four[3], four[2], row(5, "terminal", "changed"), four[0])
        expect(emptyList<String>(), heard())
        expect(listOf("args changed", "post all"), panes[1].calls.takeLast(2))
        expect("args 2", panes[2].calls.last())
        expect(listOf("args 3", "post all"), panes[3].calls.takeLast(2))
        panes[1].sends("second")
        panes[3].sends("fourth")
        activity.settle()
        expect(listOf("5 message second", "7 message fourth"), heard())
        shows(fifth, *four.drop(1).toTypedArray())
        expect("destroy", panes.first().calls.last())
        expect(3, root.children.size)
        shows(*four.drop(1).toTypedArray(), row(8, "terminal", "", generation = 2))
        expect(5, ExactAppSurface.opened.size)
        panes[1].listener.onFailure("lost")
        activity.settle()
        expect(listOf("5 error lost"), heard())
        shows(*four, row(8, "terminal", "", generation = 2))
        expect(4, root.children.size)
        host.onDestroy()
        for (pane in ExactAppSurface.opened) expect(1, pane.calls.count { it == "destroy" })
    }

    fun aPaneTakesThePlaceOfOneThatTheSameTurnRemoves() {
        shows(*four)
        val first = ExactAppSurface.opened.first()
        shows(*four.drop(1).toTypedArray(), fifth)
        expect(emptyList<String>(), heard())
        expect(5, ExactAppSurface.opened.size)
        expect("destroy", first.calls.last())
        expect(4, root.children.size)
    }

    fun aFailedPaneLeavesItsPlaceBeforeItsViewGoes() {
        shows(*four)
        SurfaceNative.shown = four.toList() + fifth
        SurfaceNative.scene = SurfaceNative.shown
        queue.drainOnOwner(1L, host) {}
        ExactAppSurface.opened[1].listener.onFailure("lost")
        // The turn reaches the main thread before the failed pane is detached.
        activity.onMain.removeFirst()()
        activity.settle()
        expect(listOf("5 error lost"), heard())
        expect(5, ExactAppSurface.opened.size)
        expect(4, root.children.size)
    }

    fun aRefusalWaitsForItsCanvas() {
        SurfaceNative.shown = four.toList() + fifth
        turn()
        expect(emptyList<String>(), heard())
        SurfaceNative.scene = SurfaceNative.shown
        turn()
        expect(1, heard().size)
    }

    fun aRefusalOfACanvasThatIsGoneEnds() {
        SurfaceNative.shown = four.toList() + fifth
        turn()
        shows(*four)
        SurfaceNative.asked = 0
        turn()
        expect(0, SurfaceNative.asked)
    }

    fun aMessageThatNoSurfaceTakesIsLogged() {
        Native.posts.addLast(arrayOf("terminal"))
        Native.posts.addLast(arrayOf("terminal", "x"))
        shows(row(4, "meter", ""))
        mounted().answer = ExactWorldSurface.POST_FULL
        Native.posts.addLast(arrayOf("meter", "y"))
        turn()
        expect(
            listOf(
                "Exact: Expected a surface name and message from the session.",
                "Exact: a message for surface terminal was dropped: the surface is not mounted",
                "Exact: a message for surface meter was dropped: its earlier messages wait",
            ),
            Log.lines,
        )
    }

    fun theSurfaceFollowsTheActivity() {
        shows(row(4, "meter", ""))
        mounted().calls.clear()
        host.onPause()
        host.onStop()
        host.onTrimMemory(20)
        host.onDestroy()
        expect(listOf("pause", "stop", "trim 20", "destroy"), mounted().calls)
        shows(row(6, "meter", ""))
        expect(1, ExactAppSurface.opened.size)
    }

    fun onlyTheCurrentPictureCanBecomeReady() {
        shows(row(4, "meter", ""))
        val first = mounted()
        expect(false, page.surfaces.singleOrNull()?.ready == true)
        first.listener.onReady()
        expect(true, page.surfaces.singleOrNull()?.ready == true)
        shows(row(4, "meter", "", generation = 2))
        expect(false, page.surfaces.singleOrNull()?.ready == true)
        first.listener.onReady()
        expect(false, page.surfaces.singleOrNull()?.ready == true)
        mounted().listener.onReady()
        first.listener.onFailure("late")
        activity.settle()
        expect(true, page.surfaces.singleOrNull()?.ready == true)
        mounted().listener.onFailure("lost")
        mounted().listener.onFailure("again")
        activity.settle()
        expect(listOf("4 error lost"), heard())
        expect(0, root.children.size)
        expect(false, page.surfaces.singleOrNull()?.ready == true)
    }

    fun aPageThatStartsBeforeTheViewsShowsItsSurface() {
        val (early, activity) = ExactWorldHost() to ExactActivity()
        SurfaceNative.shown = listOf(row(4, "meter", "a=1"))
        ExactWorldPostQueue().drainOnOwner(1L, early) {}
        expect(0, ExactAppSurface.opened.size)
        early.attach(activity, root, ExactCanvasView(), { _, _ -> })
        activity.settle()
        expect(listOf("args a=1", "focus false"), mounted().calls)
    }

    fun onlyTheVisibleMountAnnouncesChangedText() {
        val manager = page.context.manager
        shows(row(4, "meter", ""))
        val first = mounted()
        manager.isEnabled = true
        expect(listOf(false, true), first.readers)
        first.describe("one")
        first.describe("two")
        activity.settle()
        expect(null, first.description)
        val node = android.view.accessibility.AccessibilityNodeInfo()
        node.contentDescription = "Meter"
        page.describeSurface(SceneNode(4, 1), node)
        expect("two", node.text)
        expect("Meter, two", node.contentDescription)
        expect(1, node.liveRegion)
        expect(1, page.ax.changes)
        first.describe("two")
        activity.settle()
        expect(1, page.ax.changes)
        page.ax.visible = false
        first.describe("three")
        activity.settle()
        expect(1, page.ax.changes)
        page.ax.visible = true
        shows(row(4, "meter", "", 2))
        expect(listOf(true), mounted().readers)
        first.describe("late")
        mounted().describe("other generation")
        activity.settle()
        expect(1, page.ax.changes)
        manager.isEnabled = false
        expect(listOf(true, false), mounted().readers)
        host.onDestroy()
        check(manager.listeners.isEmpty())
    }

    fun toolsFollowContacts() {
        shows(row(4, "meter", ""))
        val samples = mounted().samples
        for ((tool, buttons) in listOf(1 to 0, 2 to 0, 2 to 32, 2 to 64, 3 to 2, 4 to 0)) {
            for (action in listOf(0, 2, 1)) {
                val event = android.view.MotionEvent(action, 8 to 40f)
                event.tools[0] = tool
                event.buttonState = if (action == 1) 0 else buttons
                event.metaState = if (action == 2) 0 else 1
                check(page.listener!!.onTouch(page, event))
                expect(listOf(action, 0, tool, buttons, event.metaState), samples.last())
            }
        }
        val enter = android.view.MotionEvent(9, 0 to 40f)
        enter.tools[0] = 2
        enter.buttonState = 32
        check(page.dispatchGenericMotionEvent(enter))
        val exit = android.view.MotionEvent(10, 0 to 40f)
        exit.tools[0] = 2
        exit.metaState = 1
        page.dispatchGenericMotionEvent(exit)
        expect(listOf(listOf(9, 0, 2, 0, 0), listOf(10, 0, 2, 0, 1)), samples.takeLast(2))
        val down = android.view.MotionEvent(0, 8 to 40f)
        down.tools[0] = 1
        page.listener!!.onTouch(page, down)
        val second = android.view.MotionEvent(5, 8 to 40f, 3 to 80f)
        second.tools = intArrayOf(1, 2)
        page.listener!!.onTouch(page, second)
        touch(3)
        expect(listOf(listOf(3, 0, 1, 0, 0), listOf(3, 1, 2, 0, 0)), samples.takeLast(2))
    }

    fun theCanvasKeepsContactsUntilThePageTakesThem() {
        shows(row(4, "meter", ""))
        check(touch(0, 8 to 40f))
        touch(5, 8 to 40f, 3 to 80f)
        touch(6, 8 to 40f, 3 to 80f)
        touch(2, 3 to 100f)
        touch(1, 3 to 100f)
        val events = mounted().events
        expect(listOf("0/0 10.0,25.0", "0/1 30.0,25.0", "1/0 10.0,25.0", "2/1 40.0,25.0", "1/1 40.0,25.0"), events)
        events.clear()
        touch(0, 2 to 40f)
        touch(5, 2 to 40f, 9 to 80f)
        touch(2, 9 to 120f, 2 to 40f)
        touch(3)
        expect(listOf("3/0 10.0,25.0", "3/1 50.0,25.0", "pinch 0 30.0 1.0", "pinch 2 30.0 2.0", "pinch 3 30.0 1.0"), events.drop(2))
        check(page.dispatchGenericMotionEvent(android.view.MotionEvent(8, 0 to 40f)))
        expect("wheel 10.0 0.0,-40.0 0", events.last())
        val turned = android.view.MotionEvent(8, 0 to 40f)
        turned.metaState = 0x1001
        check(page.dispatchGenericMotionEvent(turned))
        expect("wheel 10.0 -40.0,0.0 4097", events.last())
        page.topId = 7
        check(!touch(0, 1 to 40f))
        page.topId = 4
        expect(emptyList<Int>(), page.heard)
        shows(ShownSurface(4, 2, "meter", byteArrayOf(), 1))
        touch(0, 5 to 40f)
        touch(2, 5 to 80f)
        expect(listOf("0/0 10.0,25.0", "3/0 10.0,25.0"), mounted().events)
        check(!touch(2, 5 to 90f)) { "the scroller lost its touch" }
        expect(listOf(0, 2), page.heard)
        page.heard.clear()
        touch(0, 5 to 40f)
        touch(5, 5 to 40f, 6 to 60f)
        touch(2, 5 to 40f, 6 to 79f)
        touch(1, 5 to 40f)
        expect(listOf(0, 5, 2, 3), page.heard)
    }

    /** A back gesture, a page or dialog over the canvas, a pause and another window end the touch once. */
    fun whatTakesTheTouchCancelsItOnce() {
        shows(ShownSurface(4, 1, "meter", byteArrayOf(), 1))
        val events = mounted().events
        fun ends(name: String, by: () -> Unit) {
            events.clear()
            page.heard.clear()
            touch(0, 5 to 40f)
            by()
            check(touch(2, 5 to 60f) && touch(5, 5 to 60f, 6 to 70f) && touch(1, 5 to 60f)) { name }
            check(events == listOf("0/0 10.0,25.0", "3/0 10.0,25.0")) { "$name: $events" }
            check(page.heard == listOf(0, 3)) { "$name: the page heard ${page.heard}" }
        }
        ends("the page takes it") { page.cancelSurfaces() }
        ends("a page covers it") {
            page.scene.covered = true
            page.recheckSurfaces()
            page.scene.covered = false
        }
        ends("a pause") { host.onPause() }
        ends("another window") { host.onWindowFocusChanged(false) }
        events.clear()
        page.goingBack = true
        check(!touch(0, 5 to 40f) && !touch(2, 5 to 60f))
        page.goingBack = false
        check(!touch(1, 5 to 60f))
        expect(emptyList<String>(), events)
    }

    private fun editor(): android.view.inputmethod.InputConnection {
        shows(row(4, "terminal", ""))
        page.scene.nodes.getValue(4).flags = 1 shl 8
        touch(0, 8 to 40f)
        touch(1, 8 to 40f)
        return checkNotNull(page.onCreateInputConnection(android.view.inputmethod.EditorInfo()))
    }

    fun deletionConsumesTheDraftBeforeTheDocument() {
        val connection = editor()
        check(connection.commitText("X", 1))
        check(connection.setComposingText("caf", 1))
        check(connection.deleteSurroundingText(1, 0))
        expect("[0,2]ca", mounted().edits.last())
        check(connection.setComposingText("a🙂bc", 1))
        check(connection.setSelection(3, 3))
        check(connection.deleteSurroundingTextInCodePoints(1, 1))
        expect(listOf(1, 1, 0, 2), page.context.ime.selection)
        expect("[0,2]ac", mounted().edits.last())
        check(connection.sendKeyEvent(android.view.KeyEvent(0, 112)))
        check(connection.sendKeyEvent(android.view.KeyEvent(0, 67)))
        expect(listOf("[0,1]a", ""), mounted().edits.takeLast(2))
        mounted().events.clear()
        check(connection.sendKeyEvent(android.view.KeyEvent(0, 29)) && connection.sendKeyEvent(android.view.KeyEvent(1, 29)))
        expect(listOf("down KeyA a 0", "up KeyA a 0"), mounted().events)
        // Android gets a chord with Meta, and the window then gives it to the surface.
        check(!connection.sendKeyEvent(android.view.KeyEvent(0, 31, metaState = 0x10000)))
        expect(2, mounted().events.size)
        check(connection.setComposingText("🙂🙂", 1))
        check(connection.setSelection(2, 2))
        check(connection.deleteSurroundingText(1, 1))
        expect("", mounted().edits.last())
        check(connection.setComposingText("🙂a", 1))
        check(connection.deleteSurroundingText(4, 2))
        expect(listOf("", "delete 1 2 false"), mounted().edits.takeLast(2))
        check(connection.setComposingText("abcd", 1))
        check(connection.setComposingRegion(1, 3))
        check(connection.setSelection(3, 2))
        check(connection.deleteSurroundingText(1, 1))
        expect("[1,2]ac", mounted().edits.last())
        expect(listOf(2, 1, 1, 2), page.context.ime.selection)
        check(connection.sendKeyEvent(android.view.KeyEvent(0, 67)))
        expect("[1,1]a", mounted().edits.last())
    }

    fun replacementUsesTheMarkThenTheSelection() {
        val connection = editor()
        check(connection.setComposingText("abcd", 1))
        check(connection.setComposingRegion(1, 3))
        check(connection.setSelection(3, 4))
        check(connection.setComposingText("", 1))
        expect("[1,1]ad", mounted().edits.last())
        check(connection.setSelection(1, 0))
        check(connection.setComposingText("é", 1))
        expect("[0,1]éd", mounted().edits.last())
        check(connection.setComposingText("", 1))
        check(connection.setSelection(0, 1))
        check(connection.commitText("z", 1))
        expect("z", mounted().edits.last())
        check(connection.setComposingText("abc", 1))
        check(connection.replaceText(1, 2, "Z", 1, null))
        expect("aZc", mounted().edits.last())
    }

    fun theKeyboardReadsTheSelectedDraft() {
        val connection = editor()
        check(connection.setComposingText("café", 1))
        check(connection.setSelection(1, 2))
        expect("a", connection.getSelectedText(0))
        val around = checkNotNull(connection.getSurroundingText(1, 1, 0))
        expect("caf", around.text)
        expect(listOf(1, 2, 0), listOf(around.selectionStart, around.selectionEnd, around.offset))
        check(connection.setSelection(3, 1))
        expect("af", connection.getSelectedText(0))
        check(connection.finishComposingText())
        expect(null, connection.getSelectedText(0))
    }

    fun selectionKeepsBothHalvesOfAnEmoji() {
        val connection = editor()
        check(connection.setComposingText("🙂a🙂", 1))
        check(connection.setSelection(4, 1))
        expect(listOf(3, 0, 0, 5), page.context.ime.selection)
        expect("🙂a", connection.getSelectedText(0))
        check(connection.deleteSurroundingText(0, 1))
        expect("[0,3]🙂a", mounted().edits.last())
    }

    fun aMarkedRangeKeepsBothHalvesOfAnEmoji() {
        val connection = editor()
        check(connection.setComposingText("🙂a🙂", 1))
        check(connection.setComposingRegion(1, 4))
        expect("[0,3]🙂a🙂", mounted().edits.last())
        check(connection.commitText("b", 1))
        expect("b🙂", mounted().edits.last())
    }

    fun aReplacementKeepsBothHalvesOfAnEmoji() {
        val connection = editor()
        check(connection.setComposingText("🙂a🙂", 1))
        check(connection.replaceText(4, 1, "b", 1, null))
        expect("b🙂", mounted().edits.last())
    }

    fun aBatchedDragIsNotATap() {
        shows(row(4, "terminal", ""))
        page.scene.nodes.getValue(4).flags = 1 shl 8
        touch(0, 8 to 40f)
        val move = android.view.MotionEvent(2, 8 to 40f)
        move.history = floatArrayOf(60f)
        check(page.listener!!.onTouch(page, move))
        touch(1, 8 to 40f)
        check(!page.context.ime.open)
    }

    fun onlyTheTappedEditorHearsTheKeyboard() {
        shows(row(4, "terminal", ""))
        val ime = page.context.ime
        val node = page.scene.nodes.getValue(4)
        val info = android.view.inputmethod.EditorInfo()
        fun tap() {
            touch(0, 8 to 40f)
            touch(1, 8 to 40f)
        }
        tap()
        check(!ime.open && page.onCreateInputConnection(info) == null)
        node.flags = 1 shl 8
        touch(0, 8 to 40f)
        touch(2, 8 to 90f)
        touch(1, 8 to 90f)
        check(!ime.open)
        tap()
        check(ime.open && page.onCheckIsTextEditor()) { "a tap on a text surface must open the keyboard" }
        expect(4, page.revealed)
        val previous = checkNotNull(page.onCreateInputConnection(info))
        val restarts = ime.restarts
        ime.open = false
        tap()
        check(ime.open && ime.restarts == restarts + 1) { "a new keyboard must reconnect to the same pane" }
        check(!previous.commitText("late", 1))
        val connection = checkNotNull(page.onCreateInputConnection(info))
        check(info.inputType and 1 == 1 && info.initialSelStart == 0 && info.initialSelEnd == 0)
        check(connection.commitText("ab", 1))
        check(connection.setComposingText("e", 1))
        tap()
        expect(restarts + 1, ime.restarts)
        check(connection.setComposingText("é🙂", 1))
        expect(listOf(4, 4, 0, 4), ime.selection)
        check(connection.setComposingRegion(2, 4))
        check(connection.setSelection(2, 2))
        expect("é", connection.getTextBeforeCursor(10, 0))
        expect("🙂", connection.getTextAfterCursor(10, 0))
        check(connection.commitText("é", 1))
        check(connection.finishComposingText())
        check(connection.setComposingText("ù", 1))
        check(connection.finishComposingText())
        check(connection.deleteSurroundingText(2, 3))
        check(connection.deleteSurroundingTextInCodePoints(1, 2))
        check(connection.sendKeyEvent(android.view.KeyEvent(0, 67)))
        check(connection.sendKeyEvent(android.view.KeyEvent(0, 112)))
        check(connection.sendKeyEvent(android.view.KeyEvent(0, 66)))
        check(connection.sendKeyEvent(android.view.KeyEvent(1, 66)))
        check(connection.performEditorAction(6))
        expect(listOf("ab", "[0,1]e", "[0,4]é🙂", "[2,4]é🙂", "éé", "[0,1]ù", "ù",
            "delete 2 3 false", "delete 1 2 true", "delete 1 0 true", "delete 0 1 true", "\n", "\n"), mounted().edits)
        check(connection.setComposingText("x", 1))
        page.scene.covered = true
        page.recheckSurfaces()
        check(!ime.open && !page.onCheckIsTextEditor())
        expect("", mounted().edits.last())
        page.scene.covered = false
        tap()
        val next = checkNotNull(page.onCreateInputConnection(info))
        check(!connection.commitText("stale", 1))
        check(next.commitText("new", 1))
        node.flags = 0
        page.recheckSurfaces()
        check(!ime.open && !next.performEditorAction(6))
        node.flags = 1 shl 8
        page.recheckSurfaces()
        check(!ime.open && !page.onCheckIsTextEditor())
        tap()
        check(ime.open)
        shows()
        check(!ime.open)
    }

    fun theEditorBelongsToOnePaneUntilFocusLeaves() {
        shows(row(4, "log", ""), row(5, "terminal", ""))
        val (log, terminal) = ExactAppSurface.opened
        val info = android.view.inputmethod.EditorInfo()
        fun tap(id: Int): android.view.inputmethod.InputConnection {
            page.scene.nodes.getValue(id).flags = 1 shl 8
            page.topId = id
            check(touch(0, 8 to 40f) && touch(1, 8 to 40f))
            return checkNotNull(page.onCreateInputConnection(info))
        }
        val first = tap(4)
        check(first.setComposingText("old", 1))
        val second = tap(5)
        check(!first.commitText("late", 1))
        check(second.commitText("new", 1))
        expect(listOf("[0,3]old", ""), log.edits)
        expect(listOf("new"), terminal.edits)
        second.closeConnection()
        check(!second.commitText("closed", 1))
        val replacement = checkNotNull(page.onCreateInputConnection(info))
        check(replacement.setComposingText("a", 1))
        page.clearFocus()
        check(!page.context.ime.open && !replacement.finishComposingText())
        expect(listOf("new", "[0,1]a", ""), terminal.edits)
        val again = tap(4)
        host.onPause()
        check(!page.context.ime.open && !again.commitText("late", 1))
    }

    fun aPressOnAnotherPaneKeepsTheKeyboardUntilTheGestureEnds() {
        shows(row(4, "left", ""), row(5, "right", ""))
        for (node in page.scene.nodes.values) node.flags = 1 shl 8
        val ime = page.context.ime
        fun down(id: Int) {
            page.topId = id
            check(touch(0, 8 to 40f))
        }
        down(4)
        check(touch(1, 8 to 40f) && ime.open)
        val first = checkNotNull(page.onCreateInputConnection(android.view.inputmethod.EditorInfo()))
        down(5)
        check(ime.open && !first.commitText("late", 1))
        check(touch(1, 8 to 40f) && ime.open)
        down(4)
        check(ime.open)
        check(touch(3, 8 to 40f) && !ime.open)
        down(4)
        check(touch(1, 8 to 40f) && ime.open)
        down(5)
        check(touch(1, 8 to 60f) && !ime.open)
    }

    fun aHeldKeyIsReleasedOnce() {
        shows(row(4, "meter", ""))
        val events = mounted().events
        fun key(action: Int, repeat: Int = 0) =
            host.dispatchKeyEvent(android.view.KeyEvent(action, 29, repeatCount = repeat))
        check(!key(0) && !key(1))
        touch(0, 8 to 40f)
        touch(1, 8 to 40f)
        events.clear()
        check(key(0) && key(0, repeat = 1) && key(1) && !key(1))
        expect(listOf("down KeyA a 0", "down KeyA a 0", "up KeyA a 0"), events)
        fun leaves(name: String, by: () -> Unit) {
            touch(0, 8 to 40f)
            touch(1, 8 to 40f)
            events.clear()
            check(key(0)) { name }
            by()
            check(!key(1)) { name }
            check(events == listOf("down KeyA a 0", "up KeyA a 0")) { "$name: $events" }
        }
        leaves("a press elsewhere") {
            page.topId = 7
            touch(0, 1 to 40f)
            check(!key(0))
            page.topId = 4
        }
        leaves("a field") { page.clearFocus() }
        leaves("another window") { host.onWindowFocusChanged(false) }
        leaves("a page over it") {
            page.scene.covered = true
            page.recheckSurfaces()
            page.scene.covered = false
        }
    }

    /** A terminal that has the keys, and the events of a keyboard for it. */
    private fun typing(): (Int, Int, Int) -> Boolean {
        shows(row(4, "terminal", ""))
        touch(0, 8 to 40f)
        touch(1, 8 to 40f)
        mounted().events.clear()
        return { action, code, meta -> host.dispatchKeyEvent(android.view.KeyEvent(action, code, metaState = meta)) }
    }

    fun aKeyHasItsLayoutTextAndModifiers() {
        val send = typing()
        val shift = 1
        val alt = 2
        val control = 0x1000
        fun hears(event: String, code: Int, meta: Int = 0) {
            check(send(0, code, meta)) { event }
            check(send(1, code, meta)) { event }
            expect(listOf("down $event $meta", "up $event $meta"), mounted().events)
            mounted().events.clear()
        }
        hears("KeyE E", 33, shift)
        hears("KeyC c", 31, control)
        hears("KeyF f", 34, alt)
        hears("Enter Enter", 66)
        hears("Delete Delete", 112)
        hears("F5 F5", 135)
        hears("ShiftLeft Shift", 59, shift)
        // AltGr chose the character, so the surface hears no Alt with it.
        check(send(0, 33, alt) && send(1, 33, alt))
        expect(listOf("down KeyE € 0", "up KeyE € 0"), mounted().events)
        mounted().events.clear()
        hears("Quote Dead", 75)
        hears("KeyE é", 33)
        hears("KeyE e", 33)
        for ((code, name) in listOf(67 to "Backspace", 111 to "Escape", 66 to "Enter")) {
            hears("Quote Dead", 75)
            hears("$name $name", code)
            hears("KeyE e", 33)
        }
        // The accent goes to the next character that is typed: not to a chord or a refused press.
        hears("Quote Dead", 75)
        hears("KeyE e", 33, control)
        mounted().isFull = true
        check(!send(0, 33, 0))
        mounted().isFull = false
        hears("KeyE é", 33)
    }

    fun androidKeepsItsKeys() {
        val send = typing()
        for (code in listOf(4, 24)) check(!send(0, code, 0) && !send(1, code, 0))
        // Nobody can name this key for the surface.
        check(!send(0, 200, 0) && !send(1, 200, 0))
        expect(emptyList<String>(), mounted().events)
        val meta = 0x10000
        check(!send(0, 117, meta) && !send(0, 31, meta) && !send(1, 31, meta) && send(1, 117, 0))
        expect(
            listOf("down MetaLeft Meta $meta", "down KeyC c $meta", "up KeyC c $meta", "up MetaLeft Meta 0"),
            mounted().events,
        )
        mounted().events.clear()
        // A key without room for its press goes on, and has no release.
        mounted().isFull = true
        check(!send(0, 29, 0))
        mounted().isFull = false
        check(!send(1, 29, 0))
        // A press without the release of the one before ends that one first.
        check(send(0, 29, 0) && send(0, 29, 0) && send(1, 29, 0))
        expect(listOf("down KeyA a 0", "up KeyA a 0", "down KeyA a 0", "up KeyA a 0"), mounted().events)
    }

    fun controlAndTabLeaveTheCanvas() {
        val send = typing()
        val control = 0x1000
        check(send(0, 61, 0) && send(1, 61, 0))
        expect(listOf("down Tab Tab 0", "up Tab Tab 0"), mounted().events)
        mounted().events.clear()
        check(!send(0, 61, control)) { "there is nowhere to go" }
        var button = 0
        // An element of the page keeps Android's focus on the page.
        page.stops[2] = object : android.view.View(page.context) {
            override fun requestFocus(direction: Int) = true.also { button++ }
        }
        // A field takes it.
        page.stops[1] = object : android.view.View(page.context) {
            override fun requestFocus(direction: Int) = true.also { page.clearFocus() }
        }
        check(send(0, 113, control) && send(0, 61, control) && !send(1, 61, control))
        expect(1, button)
        expect(listOf("down ControlLeft Control $control", "up ControlLeft Control 0"), mounted().events)
        check(!send(0, 29, 0)) { "the button has the focus" }
        touch(0, 8 to 40f)
        touch(1, 8 to 40f)
        check(send(0, 29, 0) && send(0, 61, control or 1))
        expect("up KeyA a 0", mounted().events.last())
        check(!page.isFocused && !send(0, 29, 0))
    }

    fun mouseHoverFollowsTheTopCanvasWithoutTakingKeys() {
        shows(row(4, "log", ""), row(5, "terminal", ""))
        val (log, terminal) = ExactAppSurface.opened.map { it.events }
        fun hover(action: Int, x: Float) = page.dispatchGenericMotionEvent(android.view.MotionEvent(action, 0 to x))
        check(touch(0, 8 to 40f) && touch(1, 8 to 40f))
        log.clear()
        page.topId = 5
        check(hover(9, 40f))
        check(hover(7, 60f))
        check(host.dispatchKeyEvent(android.view.KeyEvent(0, 29)))
        page.topId = 4
        check(hover(7, 40f))
        expect(listOf("9/0 10.0,25.0", "7/0 20.0,25.0", "10/0 20.0,25.0"), terminal)
        page.topId = 7
        check(!hover(7, 70f))
        check(!hover(10, 80f))
        expect(listOf("down KeyA a 0", "7/0 10.0,25.0", "10/0 10.0,25.0"), log)
        log.clear()
        page.topId = 4
        check(hover(7, 40f))
        hover(10, 90f)
        expect(listOf("7/0 10.0,25.0", "10/0 10.0,25.0"), log)
    }

    fun aTouchAndItsKeysReachOnePane() {
        shows(row(4, "log", ""), row(5, "terminal", ""))
        val (log, terminal) = ExactAppSurface.opened.map { it.events }
        fun press(pane: Int) {
            page.topId = pane
            check(touch(0, 8 to 40f) && touch(1, 8 to 40f))
        }
        val down = android.view.KeyEvent(0, 29)
        press(5)
        check(host.dispatchKeyEvent(down))
        press(4)
        check(page.dispatchGenericMotionEvent(android.view.MotionEvent(8, 0 to 40f)))
        check(host.dispatchKeyEvent(down))
        val tap = listOf("0/0 10.0,25.0", "1/0 10.0,25.0")
        expect(tap + listOf("down KeyA a 0", "up KeyA a 0"), terminal)
        expect(tap + listOf("wheel 10.0 0.0,-40.0 0", "down KeyA a 0"), log)
    }

    /** A shader canvas whose own arguments are `args`, in the encoding of the engine. */
    private fun shader(node: Int, vararg args: Pair<String, Any>, generation: Int = 1): ShownSurface {
        val out = java.io.ByteArrayOutputStream()
        fun field(bytes: ByteArray) {
            val length = java.nio.ByteBuffer.allocate(4).order(java.nio.ByteOrder.LITTLE_ENDIAN).putInt(bytes.size)
            out.write(length.array())
            out.write(bytes)
        }
        for ((name, value) in args) {
            field(name.toByteArray())
            field((if (value is Double) "number" else "string").toByteArray())
            field(
                if (value is Double) {
                    java.nio.ByteBuffer.allocate(8).order(java.nio.ByteOrder.LITTLE_ENDIAN).putDouble(value).array()
                } else {
                    value.toString().toByteArray()
                },
            )
        }
        return ShownSurface(node, generation, "@exact/shader:fog", out.toByteArray())
    }

    /** What the host asked of the shader since the last look, without its arguments. */
    private fun asked(shader: ExactAppSurface = mounted()) =
        shader.calls.filter { !it.startsWith("args") }.also { shader.calls.clear() }

    /** A frame of the page, which shows the canvas or has it scrolled away. */
    private fun frame(shown: Boolean) {
        page.paint = { if (shown) page.drawSurface(SceneNode(4, 1), it, 120f, 80f, null) }
        page.draw(android.graphics.Canvas())
    }

    fun aShaderDrawsOnlyWhileThePageShowsIt() {
        shows(shader(4))
        expect(listOf("start", "resume", "focus true"), asked())
        frame(shown = false)
        frame(shown = false)
        expect(listOf("stop"), asked())
        frame(shown = true)
        frame(shown = true)
        expect(listOf("start"), asked())
        host.onStop()
        frame(shown = true)
        expect(listOf("stop"), asked())
        host.onStart()
        expect(listOf("start"), asked())
        frame(shown = false)
        host.onStop()
        host.onStart()
        expect(listOf("stop"), asked())
        shows(row(4, "meter", "", generation = 2))
        asked()
        frame(shown = false)
        expect(emptyList<String>(), asked())
    }

    fun aShaderSaysHowItsViewDraws() {
        shows(shader(4, "renderScale" to 0.5, "alphaMode" to "premultiplied"))
        expect(false, page.surfaces.single().texture.isOpaque)
        expect("scale 0.5", asked().first())
        for (refused in listOf(0.0, 1.5, 1.00000001, Double.NaN, "aaaaaa@?")) shows(shader(4, "renderScale" to refused))
        expect(emptyList<String>(), asked())
        shows(shader(4, "renderScale" to 1.0))
        expect(listOf("scale 1.0"), asked())
        shows(shader(4, "renderScale" to 1e-60))
        expect(listOf("scale ${1f / 8192}"), asked())
        shows(shader(4, "alphaMode" to "opaque", generation = 2))
        expect(true, page.surfaces.single().texture.isOpaque)
    }

    fun aShaderHoldsItsTimeWithoutAnimations() {
        val motion = android.animation.ValueAnimator
        shows(shader(4))
        asked()
        motion.enable(false)
        motion.enable(false)
        expect(listOf("post hold"), asked())
        shows(shader(4, generation = 2))
        expect("post hold", asked().first())
        host.onStop()
        motion.enable(true, tell = false)
        asked()
        host.onStart()
        expect(listOf("post run"), asked())
        shows(row(4, "meter", "", generation = 3))
        asked()
        motion.enable(false)
        expect(emptyList<String>(), asked())
        val watchers = motion.watchers
        host.onDestroy()
        expect(watchers - 1, motion.watchers)
        motion.enable(true)
    }

    fun aShaderTakesNoInputAndSaysWhyItStopped() {
        shows(shader(4))
        check(!touch(0, 8 to 40f) && !touch(1, 8 to 40f))
        check(!page.dispatchGenericMotionEvent(android.view.MotionEvent(8, 0 to 40f)))
        check(!page.dispatchGenericMotionEvent(android.view.MotionEvent(7, 0 to 40f)))
        expect(emptyList<String>(), mounted().events)
        expect(emptyList<ShownSurface>(), page.scene.shownSurfaces)
        mounted().listener.onRecord("{ready=true, error=}")
        activity.settle()
        expect(emptyList<String>(), records)
        mounted().listener.onReady()
        // The frame thread can publish a state that the main thread hears after the failure.
        mounted().listener.onRecord("{ready=true, error=late}")
        mounted().listener.onFailure("no Vulkan 1.1")
        activity.settle()
        val name = "@exact/shader:fog"
        expect(listOf("$name {ready=true, error=}", "$name {ready=false, error=no Vulkan 1.1}"), records)
        expect(0, root.children.size)
        records.clear()
        shows(*four.drop(1).toTypedArray(), fifth, shader(9))
        check(records.single().startsWith("$name {ready=false, error=At most 4"))
    }

    fun aLatePictureLeavesTheFailure() {
        shows(shader(4))
        mounted().listener.onRecord("early")
        activity.settle()
        mounted().listener.onFailure("lost")
        mounted().listener.onReady()
        expect(false, page.surfaces.single().ready)
        activity.settle()
        expect(listOf("@exact/shader:fog {ready=false, error=lost}"), records)
    }

    fun aShadersStateReachesThePageFromTheMainThread() {
        shows(shader(4))
        val name = "@exact/shader:fog"
        mounted().listener.onRecord("first")
        mounted().listener.onReady()
        mounted().listener.onRecord("second")
        expect(emptyList<String>(), records)
        activity.settle()
        expect(listOf("$name first", "$name second"), records)
    }

    private fun touch(action: Int, vararg points: Pair<Int, Float>) =
        page.listener!!.onTouch(page, android.view.MotionEvent(action, *points))

    private fun expect(expected: Any?, actual: Any?) =
        check(expected == actual) { "expected $expected, got $actual" }
}

fun main() {
    if (SURFACE_KEYBOARD) {
        SurfaceHostTest().selectionKeepsBothHalvesOfAnEmoji()
        SurfaceHostTest().aMarkedRangeKeepsBothHalvesOfAnEmoji()
        SurfaceHostTest().aReplacementKeepsBothHalvesOfAnEmoji()
        SurfaceHostTest().aPressOnAnotherPaneKeepsTheKeyboardUntilTheGestureEnds()
        SurfaceHostTest().deletionConsumesTheDraftBeforeTheDocument()
        SurfaceHostTest().replacementUsesTheMarkThenTheSelection()
        SurfaceHostTest().theKeyboardReadsTheSelectedDraft()
        SurfaceHostTest().aBatchedDragIsNotATap()
        SurfaceHostTest().onlyTheTappedEditorHearsTheKeyboard()
        SurfaceHostTest().theEditorBelongsToOnePaneUntilFocusLeaves()
    }
    SurfaceHostTest().toolsFollowContacts()
    SurfaceHostTest().theCanvasKeepsContactsUntilThePageTakesThem()
    SurfaceHostTest().whatTakesTheTouchCancelsItOnce()
    SurfaceHostTest().aHeldKeyIsReleasedOnce()
    SurfaceHostTest().aKeyHasItsLayoutTextAndModifiers()
    SurfaceHostTest().androidKeepsItsKeys()
    SurfaceHostTest().controlAndTabLeaveTheCanvas()
    SurfaceHostTest().mouseHoverFollowsTheTopCanvasWithoutTakingKeys()
    SurfaceHostTest().aTouchAndItsKeysReachOnePane()
    SurfaceHostTest().onlyTheVisibleMountAnnouncesChangedText()
    SurfaceHostTest().aCachedParentNeverReplaysTheTexture()
    SurfaceHostTest().theSurfaceTracksTheCanvasAndItsClip()
    SurfaceHostTest().aSurfaceGetsItsArgumentsBeforeWhatThePageSends()
    SurfaceHostTest().thePageHearsEachTextOnceItHasTheCanvas()
    SurfaceHostTest().aNewCanvasGetsANewSurface()
    SurfaceHostTest().panesHaveIndependentLives()
    SurfaceHostTest().aPaneTakesThePlaceOfOneThatTheSameTurnRemoves()
    SurfaceHostTest().aFailedPaneLeavesItsPlaceBeforeItsViewGoes()
    SurfaceHostTest().aRefusalWaitsForItsCanvas()
    SurfaceHostTest().aRefusalOfACanvasThatIsGoneEnds()
    SurfaceHostTest().aMessageThatNoSurfaceTakesIsLogged()
    SurfaceHostTest().theSurfaceFollowsTheActivity()
    SurfaceHostTest().onlyTheCurrentPictureCanBecomeReady()
    SurfaceHostTest().aPageThatStartsBeforeTheViewsShowsItsSurface()
    SurfaceHostTest().aShaderDrawsOnlyWhileThePageShowsIt()
    SurfaceHostTest().aShaderSaysHowItsViewDraws()
    SurfaceHostTest().aShaderHoldsItsTimeWithoutAnimations()
    SurfaceHostTest().aShaderTakesNoInputAndSaysWhyItStopped()
    SurfaceHostTest().aLatePictureLeavesTheFailure()
    SurfaceHostTest().aShadersStateReachesThePageFromTheMainThread()
    println("SurfaceHostTest passed")
}
