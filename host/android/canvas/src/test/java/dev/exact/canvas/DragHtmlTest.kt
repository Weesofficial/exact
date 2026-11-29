package dev.exact.canvas

import android.content.ClipData
import android.graphics.Color
import android.graphics.Typeface
import android.os.Parcel
import android.text.Layout
import android.text.Spanned
import android.text.TextUtils
import android.text.style.AbsoluteSizeSpan
import android.text.style.AlignmentSpan
import android.text.style.BackgroundColorSpan
import android.text.style.BulletSpan
import android.text.style.ForegroundColorSpan
import android.text.style.LeadingMarginSpan
import android.text.style.LineHeightSpan
import android.text.style.QuoteSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.SuperscriptSpan
import android.text.style.TypefaceSpan
import android.text.style.URLSpan
import android.text.style.UnderlineSpan
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import java.io.File

/** A drag's formatted text on Android (LLP 1094.000 D19): the canonical form split among the items after the block
 * that holds each file's picture, each element and declaration as both tables' Android columns say, a styled text
 * that crosses a process whole and that an `EditText`'s drop takes as it is, and the HTML form with no `img`. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33], manifest = Config.NONE)
class DragHtmlTest {
    private val context = RuntimeEnvironment.getApplication()

    private fun styled(html: String): Spanned = DragHtml.styled(DragHtml.parts(html, emptyList())[0], 1f)

    /** The spans of `type` over the first place `text` stands. */
    private inline fun <reified T> at(s: Spanned, text: String): List<T> {
        val start = s.indexOf(text)
        assertTrue("$text in $s", start >= 0)
        return s.getSpans(start, start + text.length, T::class.java).toList()
    }

    @Test fun theTextSplitsAfterTheBlockThatHoldsEachFilesPicture() {
        val collection = "<p><b>Peaks</b></p><p>Two &amp; more</p><p>Fuji</p><div><img src=\"app:/data/fuji.jpg\" alt=\"Fuji\"></div>" +
            "<p>Hood</p><div><img src=\"app:/data/hood.jpg\"></div><p>The end</p>"
        val parts = DragHtml.parts(collection, listOf("app:/data/fuji.jpg", "app:/data/hood.jpg"))
        assertEquals(listOf(listOf("app:/data/fuji.jpg"), listOf("app:/data/hood.jpg")), parts.map { it.sources })
        assertEquals("<p><b>Peaks</b></p><p>Two &amp; more</p><p>Fuji</p><div></div>", DragHtml.html(parts[0]))
        assertEquals("Peaks\n\nTwo & more\n\nFuji", DragHtml.styled(parts[0], 1f).toString())
        assertEquals("Hood\n\nThe end", DragHtml.styled(parts[1], 1f).toString())
        val table = "<p>Peaks</p><table><tr><td><img src=\"app:/data/fuji.jpg\"></td><td><img src=\"app:/data/hood.jpg\"></td></tr></table>"
        val both = DragHtml.parts(table, listOf("app:/data/fuji.jpg", "app:/data/hood.jpg"))
        assertTrue("a table of places goes to the last of its pictures", both[0].isEmpty)
        assertEquals(listOf("app:/data/fuji.jpg", "app:/data/hood.jpg"), both[1].sources)
    }

    /** D19's elements' table, Android's column. */
    @Test fun eachElementCarriesAsTheElementsTableSays() {
        val s = styled("<h1>Head</h1><p>A <b>bold</b> <i>slant</i> <u>under</u> <s>struck</s> <mark>marked</mark> <small>small</small> x<sup>2</sup>" +
            " <code>code</code> <a href=\"https://example.com\">link</a></p><blockquote>Quoted</blockquote><pre>one\ntwo</pre>" +
            "<ul><li><div>Bullet</div><ol start=\"3\"><li>Three</li></ol></li></ul><table><tr><th>Name</th><th>Height</th></tr><tr><td>Fuji</td><td>3776</td></tr></table><hr><p>Line<br>break</p>")
        assertEquals(Typeface.BOLD, at<StyleSpan>(s, "Head").single().style)
        assertEquals(2f, at<RelativeSizeSpan>(s, "Head").single().sizeChange)
        assertEquals(Typeface.BOLD, at<StyleSpan>(s, "bold").single().style)
        assertEquals(Typeface.ITALIC, at<StyleSpan>(s, "slant").single().style)
        assertEquals(1, at<UnderlineSpan>(s, "under").size)
        assertEquals(1, at<StrikethroughSpan>(s, "struck").size)
        assertEquals(Color.YELLOW, at<BackgroundColorSpan>(s, "marked").single().backgroundColor)
        assertEquals(Color.BLACK, at<ForegroundColorSpan>(s, "marked").single().foregroundColor)
        assertEquals(0.83f, at<RelativeSizeSpan>(s, "small").single().sizeChange)
        assertEquals(1, at<SuperscriptSpan>(s, "2").size)
        assertEquals("monospace", at<TypefaceSpan>(s, "code").single().family)
        assertEquals("https://example.com", at<URLSpan>(s, "link").single().url)
        assertEquals(1, at<QuoteSpan>(s, "Quoted").size)
        assertTrue("pre keeps its line breaks", s.contains("one\ntwo"))
        val bullet = at<BulletSpan>(s, "Bullet").single()
        assertEquals(s.indexOf("Bullet"), s.getSpanStart(bullet))
        assertEquals("a bullet covers its line's end, as Android's own HTML reader sets it", s.indexOf("Bullet") + "Bullet\n".length, s.getSpanEnd(bullet))
        assertTrue("an ol's number is text, from its start", s.contains("3. Three"))
        assertTrue("a cell's break is a tab", s.contains("Name\tHeight\nFuji\t3776"))
        assertEquals(Typeface.BOLD, at<StyleSpan>(s, "Name").single().style)
        assertTrue(s.contains("─".repeat(24)))
        assertTrue(s.contains("Line\nbreak"))
        assertTrue("a p is a paragraph and a blank line after", s.startsWith("Head\nA bold"))
        assertTrue(s.contains("link\n\nQuoted"))
    }

    /** D19's property table, Android's column. */
    @Test fun eachDeclarationCarriesAsThePropertyTableSays() {
        val s = styled("<p style=\"font-family: &quot;Georgia&quot;, serif; font-size: 20px; color: #ff000080;\">Georgia</p>" +
            "<p style=\"font-size: 1.5em; text-align: center; margin-left: 10px; text-indent: 4px; line-height: 2; background-color: #00ff00;\">Para</p>" +
            "<div><span style=\"font-weight: 650; font-style: italic; text-decoration-line: underline line-through; vertical-align: super;\">Run</span>" +
            "<span style=\"color: color(display-p3 1 0 0 / 1);\">Wide</span></div>")
        assertEquals("Georgia", at<TypefaceSpan>(s, "Georgia").single().family)
        val size = at<AbsoluteSizeSpan>(s, "Georgia").single()
        assertEquals(listOf(20, true), listOf(size.size, size.dip))
        assertEquals(Color.argb(0x80, 0xff, 0, 0), at<ForegroundColorSpan>(s, "Georgia").single().foregroundColor)
        assertEquals(1.5f, at<RelativeSizeSpan>(s, "Para").single().sizeChange)
        assertEquals(Layout.Alignment.ALIGN_CENTER, at<AlignmentSpan.Standard>(s, "Para").single().alignment)
        assertEquals(listOf(14, 10), listOf(true, false).map { first -> at<LeadingMarginSpan>(s, "Para").sumOf { it.getLeadingMargin(first) } })
        assertEquals(48, at<LineHeightSpan.Standard>(s, "Para").single().height)
        assertEquals(Color.GREEN, at<BackgroundColorSpan>(s, "Para").single().backgroundColor)
        assertEquals(setOf(Typeface.BOLD, Typeface.ITALIC), at<StyleSpan>(s, "Run").map { it.style }.toSet())
        assertEquals(1, at<UnderlineSpan>(s, "Run").size)
        assertEquals(1, at<StrikethroughSpan>(s, "Run").size)
        assertEquals(1, at<SuperscriptSpan>(s, "Run").size)
        assertEquals("Display P3's red, clipped to sRGB", Color.RED, at<ForegroundColorSpan>(s, "Wide").single().foregroundColor)
    }

    /** The styled text crosses a process whole, as `ClipData` writes it, and is what `coerceToStyledText` returns. */
    @Test fun theStyledTextCrossesAProcessAndAnEditTextTakesItAsItIs() {
        val s = styled("<h2>Peaks</h2><ul><li>Fuji</li></ul><p style=\"text-align: center; color: #336699ff;\"><a href=\"https://example.com\">Hood</a></p>")
        val parcel = Parcel.obtain()
        TextUtils.writeToParcel(s, parcel, 0)
        parcel.setDataPosition(0)
        val back = TextUtils.CHAR_SEQUENCE_CREATOR.createFromParcel(parcel) as Spanned
        parcel.recycle()
        assertEquals(s.toString(), back.toString())
        for (type in listOf(StyleSpan::class.java, RelativeSizeSpan::class.java, BulletSpan::class.java, AlignmentSpan::class.java,
                ForegroundColorSpan::class.java, URLSpan::class.java)) {
            assertEquals(type.simpleName, s.getSpans(0, s.length, type).size, back.getSpans(0, back.length, type).size)
        }
        val item = ClipData.Item(s, "<h2>Peaks</h2>", null, null)
        assertSame("Android reads the styled text first", s, item.coerceToStyledText(context))
    }

    /** Every case of the file the plan's, the page's and Apple's tests read builds a styled text and an HTML form. */
    @Test fun eachSharedCaseBuilds() {
        val cases = JSONObject(File("../../../plan/src/drag_html/cases.json").readText()).getJSONArray("cases")
        for (i in 0 until cases.length()) {
            val c = cases.getJSONObject(i)
            val html = c.getString("html")
            if (html.isEmpty()) continue
            val part = DragHtml.parts(html, emptyList())[0]
            DragHtml.styled(part, 2f)
            assertFalse(c.getString("name"), DragHtml.html(part).contains("<img"))
        }
    }

    @Test fun theHtmlFormWritesARemAsPxAt16() {
        val part = DragHtml.parts("<p style=\"font-size: 1.5rem;\">a</p>", emptyList())[0]
        assertEquals("<p style=\"font-size: 24px;\">a</p>", DragHtml.html(part))
    }
}
