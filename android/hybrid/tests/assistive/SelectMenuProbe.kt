package exact.android

import android.accessibilityservice.AccessibilityService
import android.app.Activity
import android.app.Dialog
import android.content.Intent
import android.graphics.Rect
import android.os.SystemClock
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import kotlin.math.abs
import kotlin.math.roundToInt

/** Open the system menu of a select on the page and in a dialog, leave it, then choose from it. */
internal fun CanvasProbe.checkSelectMenu() {
    val activity = startActivitySync(
        Intent(targetContext, Activity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
    )
    val density = activity.resources.displayMetrics.density
    try {
        for (inDialog in listOf(false, true)) {
            val taken = mutableListOf<String>()
            val scene = SceneState()
            lateinit var view: ExactCanvasView
            var dialog: Dialog? = null
            onMain {
                scene.roots = intArrayOf(1)
                scene.nodes[1] = SceneNode(1).apply {
                    flags = if (inDialog) FLAG_SCROLLS or FLAG_DIALOG_ROOT else FLAG_SCROLLS
                    width = 300f
                    height = 300f
                    contentHeight = 600f
                    scrollY = 100f
                    children = intArrayOf(2)
                }
                scene.nodes[2] = SceneNode(2).apply {
                    parentId = 1
                    generation = 7
                    kind = KIND_BUTTON
                    flags = FLAG_PRESSABLE
                    x = 40f
                    y = 180f
                    width = 120f
                    height = 44f
                }
                val options = listOf(
                    Choice("Small", "s", true), Choice("Any", "", true), Choice("Sold out", "x", false),
                )
                scene.selects[2] = Choices(options, 1)
                view = probeCanvas(activity, scene)
                if (inDialog) {
                    view.renderRootOverride = 1
                    val size = (300 * density).roundToInt()
                    dialog = Dialog(activity).apply {
                        setContentView(view, ViewGroup.LayoutParams(size, size))
                        show()
                    }
                } else {
                    activity.setContentView(view)
                }
            }
            val children = view.childCount
            var window = 0
            fun open(): AccessibilityNodeInfo {
                waitForIdleSync()
                onMain { check(scene.showMenu(activity, 2, 7, false, view) { taken += it }) }
                return row("Small").also { window = it.windowId }
            }
            fun closed(what: String) {
                val deadline = SystemClock.uptimeMillis() + 5000
                // A closing menu stays the active window for a moment, and its rows refuse a click.
                while (scene.openMenu != null || view.childCount != children ||
                    uiAutomation.rootInActiveWindow.let { it == null || it.windowId == window }) {
                    check(SystemClock.uptimeMillis() < deadline) { "$what left the menu, dialog=$inDialog" }
                    SystemClock.sleep(20)
                }
            }
            val shown = Rect().also { open().getBoundsInScreen(it) }
            val origin = IntArray(2).also { onMain { view.getLocationOnScreen(it) } }
            val near = 24 * density
            val left = origin[0] + 40 * density
            val bottom = origin[1] + (180 - 100 + 44) * density
            check(abs(shown.left - left) < near && abs(shown.top - bottom) < near) {
                "The menu is at $shown, its button ends at $left, $bottom, dialog=$inDialog"
            }
            check(!ticked(row("Small")) && ticked(row("Any"))) { "Wrong option ticked" }
            check(!row("Sold out").isEnabled) { "An unavailable option is enabled" }
            uiAutomation.performGlobalAction(AccessibilityService.GLOBAL_ACTION_BACK)
            closed("Back")
            check(taken.isEmpty() && dialog?.isShowing != false) { "Back took $taken, dialog=$inDialog" }
            check(open().performAction(AccessibilityNodeInfo.ACTION_CLICK))
            closed("A choice")
            check(taken == listOf("Small\u0000s")) { "Chose $taken" }
            open()
            onMain { scene.dismissMenu() }
            closed("The host")
            check(taken.size == 1) { "Dismissal took $taken" }
            onMain { dialog?.dismiss() }
        }
    } finally {
        onMain { activity.finish() }
    }
}

private fun CanvasProbe.row(title: String): AccessibilityNodeInfo {
    var node = label(title)
    while (!node.className.contains("ListView")) {
        val parent = checkNotNull(node.parent) { "$title is not in a menu" }
        if (parent.className.contains("ListView")) return node
        node = parent
    }
    error("$title is a list")
}

private fun ticked(node: AccessibilityNodeInfo): Boolean = node.isChecked ||
    (0 until node.childCount).any { i -> node.getChild(i)?.let(::ticked) == true }
