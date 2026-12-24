package exact.modules.exact_clipboard

import android.content.ClipboardManager
import android.content.Context
import exact.runtime.CallContext
import exact.runtime.CallOrigin
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
class ExactClipboardTest {
    @Test
    fun rubyReadingStaysInHtmlOnly() = runBlocking {
        System.load(requireNotNull(System.getProperty("exact.clipboard.library")))
        val app = RuntimeEnvironment.getApplication()
        val manager = app.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        val call = CallContext(1, 1, 1, 1, CallOrigin.USER_GESTURE, userActivation = true, foreground = true)
        val html = "<ruby>日<rp>(</rp><rt>ひ</rt><rp>)</rp></ruby>本"
        ExactClipboardSession(app).use { session ->
            assertEquals(html, session.writeHtml(call, ExactClipboard_WriteHtmlArgs(html)))
            val clip = requireNotNull(manager.primaryClip)
            assertEquals(1, clip.itemCount)
            assertEquals(html, clip.getItemAt(0).htmlText)
            assertEquals("日本", clip.getItemAt(0).text.toString())
            assertEquals("日本", session.readText(call, ExactClipboard_ReadTextArgs).text)
        }
    }
}
