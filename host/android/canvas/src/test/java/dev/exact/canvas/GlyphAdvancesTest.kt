package dev.exact.canvas

import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], manifest = Config.NONE)
class GlyphAdvancesTest {
    @Test fun lineBreaksSegmentsKhmerThaiLaoAndBurmeseWords() {
        val khmer = "នេះជាប្រយោគខ្មែរវែងមួយសម្រាប់សាកល្បងការបំបែកបន្ទាត់នៅលើអេក្រង់តូច"
        val thai = "สวัสดีครับผมชื่อสมชายและนี่คือข้อความทดสอบภาษาไทย"
        val lao = "ສະບາຍດີຂ້ອຍຊື່ສົມຊາຍແລະນີ້ແມ່ນຂໍ້ຄວາມທົດສອບ"
        val burmese = "မင်္ဂလာပါကျွန်တော်နာမည်ကအောင်အောင်ဖြစ်ပါတယ်"

        for ((name, sample) in listOf("Khmer" to khmer, "Thai" to thai, "Lao" to lao, "Burmese" to burmese)) {
            val breaks = GlyphAdvances.lineBreaks(sample, "")
            assertTrue("$name should have multiple dictionary word breaks, got ${breaks.toList()}", breaks.size >= 3)
            for (i in breaks.indices) {
                assertTrue("$name offset in bounds", breaks[i] in 1 until sample.length)
                if (i > 0) assertTrue("$name offsets strictly ascending", breaks[i] > breaks[i - 1])
            }
        }

        // Khmer COENG (U+17D2) binds the following subscript consonant; never break immediately after COENG.
        val khmerBreaks = GlyphAdvances.lineBreaks(khmer, "km")
        for (pos in khmerBreaks) {
            assertNotEquals("must not break immediately after Khmer COENG", '\u17D2', khmer[pos - 1])
        }
    }
}
