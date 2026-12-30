package exact.android

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.SystemClock
import android.text.InputType
import android.view.MotionEvent
import android.view.View.MeasureSpec
import exact.android.images.ImageStore
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.util.ReflectionHelpers

/** Whole frames show pictures of the fields in scrollers, and a scroll leaves their views behind (LLP 1172.023.007 D17). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "mdpi")
class FieldPicturesTest {
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val page = FieldScrollLayout(activity)
    private val canvas = ExactCanvasView(
        activity, scene, TextMeasurer(1f), images, ExactVectorRenderer(activity.assets), ExactThemeState(),
        { _, _, _ -> }, { _, _ -> }, { _, _, _, _, _ -> }, {},
    )
    private val fields = ExactFieldHost(
        activity, activity.packageName, page, scene, canvas, onDispatchText = { _, _, _, _, _, _ -> },
        onDispatchEnd = { _, _, _, _, _, _ -> }, onDispatchFocus = { _, _, _, _ -> },
    )
    private val port = node(1, 0, KIND_BOX).apply { height = 200f; flags = FLAG_SCROLLS; contentHeight = 2_000f }
    private val name = node(2, port.id, KIND_FIELD).apply { y = 120f; flags = FLAG_EDITABLE; text = "Ada" }
    private val editor get() = fields.bindings.getValue(name.id).view

    private fun node(id: Int, parent: Int, what: Int) = SceneNode(id).apply {
        parentId = parent
        kind = what
        width = 200f
        height = 40f
        scene.nodes[id] = this
    }

    private fun lay() {
        val (across, down) = listOf(200, 200).map { MeasureSpec.makeMeasureSpec(it, MeasureSpec.EXACTLY) }
        page.measure(across, down)
        page.layout(0, 0, 200, 200)
    }

    /** As if a whole frame were on the screen. */
    private fun showWhole() {
        val screen = UniformScreen(canvas)
        ReflectionHelpers.setField(screen, "shows", true)
        ReflectionHelpers.setField(scene.uniform, "screen", screen)
        ReflectionHelpers.setField(scene.uniform, "page", canvas)
    }

    @Before fun open() {
        port.children = intArrayOf(name.id)
        scene.roots = intArrayOf(port.id)
        scene.editableIds.add(name.id)
        // The system's bars.
        page.setPadding(3, 10, 0, 0)
        page.addView(canvas)
        activity.setContentView(page)
        fields.sync(darkMode = false)
        lay()
    }

    @Test fun aScrollOfWholeFramesMovesNoView() {
        assertFalse("The window shows the page", fields.staysBehind())
        showWhole()
        editor.stale = false
        port.scrollY = 60f
        assertTrue(fields.staysBehind())
        fields.syncTransforms()
        assertFalse(page.isLayoutRequested)
        assertEquals(130, editor.top)
        fields.settle()
        assertEquals("The scroll is over", listOf(3, 70), listOf(editor.left, editor.top))
        assertFalse("It looks as it did", editor.stale)

        port.scrollY = 90f
        assertTrue(fields.staysBehind())
        val now = SystemClock.uptimeMillis()
        page.dispatchTouchEvent(MotionEvent.obtain(now, now, MotionEvent.ACTION_DOWN, 20f, 50f, 0))
        assertEquals("A finger is on the page", 40, editor.top)
    }

    @Test fun aTextThatChangesAfterAScrollMakesItsFieldStale() {
        showWhole()
        editor.stale = false
        port.scrollY = 60f
        fields.staysBehind()
        fields.settle()
        editor.setText("Grace")
        assertTrue(editor.stale)
    }

    @Test fun aFieldThatComesOutFromUnderABoxGetsItsEditor() {
        val cover = node(3, port.id, KIND_BOX).apply { y = 120f; bgColor = Color.WHITE }
        port.children = intArrayOf(name.id, cover.id)
        fields.sync(darkMode = false)
        assertTrue(fields.bindings.isEmpty())
        showWhole()
        assertTrue("It is still covered", fields.staysBehind())
        cover.y = 0f
        assertFalse(fields.staysBehind())
    }

    @Test fun aFieldIsStaleOnceItLooksDifferent() {
        showWhole()
        val changes = listOf<ExactFieldHost.ExactEditText.() -> Unit>(
            { setText("Grace") }, { setTextColor(Color.RED) }, { hint = "Name" }, { setBackgroundColor(Color.BLUE) },
        )
        for ((nth, change) in changes.withIndex()) {
            editor.stale = false
            editor.change()
            assertTrue("Change $nth", editor.stale)
        }
    }

    @Test fun aPictureStandsForNoFieldThatIsInUse() {
        assertTrue(editor.isStill)
        editor.requestFocus()
        assertFalse(editor.isStill)
        editor.clearFocus()
        editor.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
        assertFalse(editor.isStill)
    }

    @Test @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun aPictureHasThePixelsOfTheField() {
        editor.setBackgroundColor(Color.YELLOW)
        lay()
        val shown = Bitmap.createBitmap(200, 200, Bitmap.Config.ARGB_8888).also { editor.draw(Canvas(it).apply { translate(0f, 120f) }) }
        val pictures = FieldPictures()
        fun picture() = pictures.draw(editor, 200, 40)
        assertTrue(Bitmap.createBitmap(shown, 0, 120, 200, 40).sameAs(picture()))
        assertFalse(editor.stale)
        val before = picture().copy(Bitmap.Config.ARGB_8888, false)
        editor.setText("")
        assertFalse("Nothing of the last text is left", before.sameAs(picture()))
        assertEquals(Color.YELLOW, picture().getPixel(100, 20))
    }
}
