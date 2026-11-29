package dev.exact.canvas

import android.graphics.Color
import android.graphics.ColorSpace
import android.graphics.Typeface
import android.text.Layout
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.AbsoluteSizeSpan
import android.text.style.AlignmentSpan
import android.text.style.BackgroundColorSpan
import android.text.style.BulletSpan
import android.text.style.ForegroundColorSpan
import android.text.style.LeadingMarginSpan
import android.text.style.LineBackgroundSpan
import android.text.style.LineHeightSpan
import android.text.style.QuoteSpan
import android.text.style.RelativeSizeSpan
import android.text.style.ScaleXSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.SubscriptSpan
import android.text.style.SuperscriptSpan
import android.text.style.TypefaceSpan
import android.text.style.URLSpan
import android.text.style.UnderlineSpan
import kotlin.math.roundToInt

/**
 * A drag's formatted text on Android (LLP 1094.000 D19): the canonical form the runner admitted, its colour roles
 * already the app's colours (the presenter resolves them as the drag begins), split among the items after the
 * top-level block that holds each file's picture. Each item's text is the styled text built here from its part, a
 * [Spanned] of the spans in D19's tables' Android columns, all of which cross a process; `coerceToStyledText`, which
 * an `EditText` takes a drop through, returns it as it is. A numbered item's number and a table's cell and row breaks
 * are characters of that text. So a destination that reads plain text gets the formatted text's words, not the
 * drag's `text`. Each item's `htmlText` is its part of the canonical form with no `img`, for a receiver that reads
 * HTML. A `px` is a `dp`, an `em` the run's size and a `rem` Android's body size, 16 `dp`.
 */
internal object DragHtml {
    sealed interface Node
    data class Text(val text: String) : Node
    data class El(val tag: String, val attrs: Map<String, String>, val kids: List<Node>) : Node

    /** An item's part: its top-level blocks, and its canonical form as written. */
    data class Part(val nodes: List<Node> = emptyList(), val source: String = "") {
        val sources: List<String> get() = nodes.flatMap(::sources)
        val isEmpty: Boolean get() = nodes.isEmpty()
    }

    /** Android's body text size in `dp`, which a `rem` is. */
    const val BODY = 16f

    private val VOID = setOf("br", "img", "hr")
    private val BLOCKS = setOf("p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "ul", "ol", "dl", "hr", "table")
    private val HEADINGS = mapOf("h1" to 2f, "h2" to 1.5f, "h3" to 1.17f, "h4" to 1f, "h5" to 0.83f, "h6" to 0.67f)

    /**
     * The items' parts, one a file (D19, "Items"): a file's part is the top-level blocks after the previous file's
     * picture through the block that holds its own, the first also what comes before and the last also what comes
     * after; a block that holds several files' pictures goes to the last of them, and a file whose picture the text
     * does not show carries none. With no files, or none shown, the first part carries it all.
     */
    fun parts(html: String, files: List<String>): List<Part> {
        val parts = MutableList(maxOf(files.size, 1)) { Part() }
        var current = Part()
        var last = -1
        for ((node, source) in blocks(html)) {
            current = Part(current.nodes + node, current.source + source)
            val shown = sources(node).map(files::indexOf).filter { it > last }
            val at = shown.maxOrNull() ?: continue
            parts[at] = current
            current = Part()
            last = at
        }
        val end = maxOf(last, 0)
        parts[end] = Part(parts[end].nodes + current.nodes, parts[end].source + current.source)
        return parts
    }

    /** The canonical form's top-level blocks, each with its own text. Every run at its top is in a `div`, each
     * attribute quoted and text escaped as `escapeHtml` does (`exact_plan::canonical_html`), so this reads no more. */
    fun blocks(html: String): List<Pair<Node, String>> {
        val out = mutableListOf<Pair<Node, String>>()
        val stack = mutableListOf(Triple("", emptyMap<String, String>(), mutableListOf<Node>()))
        var at = 0
        var start = 0
        while (at < html.length) {
            if (html[at] == '<') {
                val close = html.indexOf('>', at)
                val tag = html.substring(at + 1, close)
                if (stack.size == 1) start = at
                at = close + 1
                if (tag.startsWith("/")) {
                    val (name, attrs, kids) = stack.removeAt(stack.size - 1)
                    stack.last().third.add(El(name, attrs, kids))
                } else {
                    val name = tag.substringBefore(' ')
                    if (name !in VOID) {
                        stack.add(Triple(name, attributes(tag), mutableListOf()))
                        continue
                    }
                    stack.last().third.add(El(name, attributes(tag), emptyList()))
                }
                if (stack.size == 1) out.add(stack[0].third.last() to html.substring(start, at))
                continue
            }
            val end = html.indexOf('<', at).let { if (it < 0) html.length else it }
            stack.last().third.add(Text(unescaped(html.substring(at, end))))
            at = end
        }
        return out
    }

    private fun attributes(tag: String): Map<String, String> =
        Regex(" ([a-z]+)=\"([^\"]*)\"").findAll(tag).associate { it.groupValues[1] to unescaped(it.groupValues[2]) }

    fun sources(node: Node): List<String> = when (node) {
        is Text -> emptyList()
        is El -> if (node.tag == "img") listOfNotNull(node.attrs["src"]) else node.kids.flatMap(::sources)
    }

    /** The part as HTML for a receiver that reads it: no `img`, since its pictures are the items' URIs and an Exact
     * entry means nothing to a page, and each `rem` in `px` at 16, as a page's own root size would read it. */
    fun html(part: Part): String =
        part.source.replace(Regex("<img [^>]*>"), "").replace(Regex("(-?(?:\\d+(?:\\.\\d+)?|\\.\\d+))rem")) {
            "${number(it.groupValues[1].toDouble() * 16)}px"
        }

    /** A canonical `style`'s declarations, in order; a canonical `style` splits at each `;`. */
    fun declarations(style: String?): List<Pair<String, String>> = (style ?: "").split(';').mapNotNull { decl ->
        val d = decl.trim()
        val colon = d.indexOf(": ")
        if (colon < 0) null else d.substring(0, colon) to d.substring(colon + 2)
    }

    /** The part's styled text, `density` the screen's pixels a `dp`, which a margin's span takes. */
    fun styled(part: Part, density: Float): Spanned = Builder(density).also { it.holder(part.nodes, Run(), Block()) }.finish()

    /** What a run's text shows, as spans over it. */
    private data class Run(val size: Float = BODY, val pre: Boolean = false)

    /** What a paragraph takes from the blocks around it: its indent in `dp`, the lists it is in, its spans. */
    private data class Block(val indent: Float = 0f, val lists: Int = 0, val spans: List<Any> = emptyList(), val gapAfter: Boolean = false)

    private class Paragraph(val text: SpannableStringBuilder, val spans: List<Any>, var blankAfter: Boolean)

    private class Builder(val density: Float) {
        val paragraphs = mutableListOf<Paragraph>()

        /** The content of the top or of an element that holds blocks: each block in turn, the runs between them a
         * paragraph each. */
        fun holder(nodes: List<Node>, run: Run, block: Block) {
            val runs = mutableListOf<Node>()
            for (node in nodes) {
                if (node is El && node.tag in BLOCKS) {
                    if (runs.isNotEmpty()) paragraph(runs.toList(), run, block).also { runs.clear() }
                    element(node, run, block)
                } else runs.add(node)
            }
            if (runs.isNotEmpty()) paragraph(runs, run, block)
        }

        /** A block element: the user-agent sheet's defaults, the author's `style` above them, then its content. */
        fun element(el: El, outer: Run, outerBlock: Block) {
            var run = outer
            var block = outerBlock.copy(spans = outerBlock.spans.filter { it !is LeadingMarginSpan && it !is BulletSpan })
            val chars = mutableListOf<Any>()
            HEADINGS[el.tag]?.let { scale ->
                run = run.copy(size = outer.size * scale)
                chars += StyleSpan(Typeface.BOLD)
                chars += RelativeSizeSpan(scale)
            }
            when (el.tag) {
                "blockquote" -> block = block.copy(spans = block.spans + QuoteSpan())
                "dd" -> block = block.copy(indent = block.indent + 40)
                "pre" -> { run = run.copy(pre = true); chars += TypefaceSpan("monospace") }
            }
            val style = declarations(el.attrs["style"])
            val (styledRun, styledChars, styledBlock) = apply(style, run, block, outer.size)
            run = styledRun
            chars.addAll(styledChars)
            block = styledBlock
            val before = paragraphs.size
            when (el.tag) {
                "ul", "ol" -> list(el, run, block, style)
                "dl" -> el.kids.filterIsInstance<El>().forEach { element(it, run, block) }
                "table" -> table(el, run, block)
                "hr" -> paragraph(listOf(Text("─".repeat(24))), run, block)
                "div", "blockquote", "dd", "li" -> holder(el.kids, run, block)
                else -> paragraph(el.kids, run, block)
            }
            // The element's own character spans cover what it made
            for (p in paragraphs.subList(before, paragraphs.size)) {
                for (span in chars) p.text.setSpan(copy(span), 0, p.text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            }
            // A p is a paragraph and a blank line after, as Android's own HTML reader writes one
            if (el.tag == "p" && paragraphs.size > before) paragraphs.last().blankAfter = true
        }

        /** A list's items: a bullet for `ul`'s, a number written as text for `ol`'s, from its `start`. */
        fun list(el: El, run: Run, outer: Block, style: List<Pair<String, String>>) {
            val type = style.firstOrNull { it.first == "list-style-type" }?.second ?: if (el.tag == "ol") "decimal" else "disc"
            var number = el.attrs["start"]?.toIntOrNull() ?: 1
            val block = outer.copy(lists = outer.lists + 1, indent = outer.indent + if (outer.lists > 0) 24 else 0)
            for (li in el.kids.filterIsInstance<El>()) {
                val before = paragraphs.size
                val own = declarations(li.attrs["style"]).firstOrNull { it.first == "list-style-type" }?.second ?: type
                element(li, run, block)
                if (paragraphs.size == before) paragraphs.add(Paragraph(SpannableStringBuilder(), block.spans, false))
                val first = paragraphs[before]
                when (own) {
                    "none" -> {}
                    // A paragraph span, so `finish` sets it over its line's end too
                    "disc", "circle", "square" -> paragraphs[before] = Paragraph(first.text, first.spans + BulletSpan(px(8f)), first.blankAfter)
                    else -> first.text.insert(0, "${marker(own, number)}. ")
                }
                number++
            }
        }

        /** A table as text: each row a paragraph, a tab between its cells, a `th` bold. */
        fun table(el: El, run: Run, block: Block) {
            val rows = mutableListOf<El>()
            val (head, body, foot) = Triple(mutableListOf<El>(), mutableListOf<El>(), mutableListOf<El>())
            for (kid in el.kids.filterIsInstance<El>()) when (kid.tag) {
                "caption" -> element(El("div", kid.attrs, kid.kids), run, block)
                "thead" -> head += kid.kids.filterIsInstance<El>()
                "tfoot" -> foot += kid.kids.filterIsInstance<El>()
                "tbody" -> body += kid.kids.filterIsInstance<El>()
                else -> body += kid
            }
            rows += head + body + foot
            for (tr in rows) {
                val text = SpannableStringBuilder()
                for ((at, cell) in tr.kids.filterIsInstance<El>().withIndex()) {
                    if (at > 0) text.append('\t')
                    val start = text.length
                    inline(flatten(cell.kids), run, text)
                    if (cell.tag == "th") text.setSpan(StyleSpan(Typeface.BOLD), start, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
                paragraphs.add(Paragraph(text, spans(block), false))
            }
        }

        /** A cell's blocks as runs, a space between them. */
        fun flatten(nodes: List<Node>): List<Node> = nodes.flatMapIndexed { at, node ->
            if (node is El && node.tag in BLOCKS) listOfNotNull(if (at > 0) Text(" ") else null) + flatten(node.kids) else listOf(node)
        }

        /** One paragraph of runs. An empty block makes none, as CSS gives it no line. */
        fun paragraph(nodes: List<Node>, run: Run, block: Block) {
            val text = SpannableStringBuilder()
            inline(nodes, run, text)
            if (text.isNotEmpty()) paragraphs.add(Paragraph(text, spans(block), false))
        }

        fun spans(block: Block): List<Any> =
            block.spans + if (block.indent > 0) listOf(LeadingMarginSpan.Standard(px(block.indent))) else emptyList()

        /** Runs and text, each element's defaults and style as spans over what it holds. */
        fun inline(nodes: List<Node>, outer: Run, text: SpannableStringBuilder) {
            for (node in nodes) {
                when {
                    node is Text -> text.append(node.text)
                    node is El && node.tag == "br" -> text.append('\n')
                    node is El && node.tag == "img" -> {}
                    node is El -> {
                        var run = outer
                        val chars = mutableListOf<Any>()
                        when (node.tag) {
                            "b" -> chars += StyleSpan(Typeface.BOLD)
                            "i" -> chars += StyleSpan(Typeface.ITALIC)
                            "u" -> chars += UnderlineSpan()
                            "s" -> chars += StrikethroughSpan()
                            "mark" -> { chars += BackgroundColorSpan(Color.YELLOW); chars += ForegroundColorSpan(Color.BLACK) }
                            "small" -> { chars += RelativeSizeSpan(0.83f); run = run.copy(size = outer.size * 0.83f) }
                            "sup" -> { chars += SuperscriptSpan(); chars += RelativeSizeSpan(0.83f) }
                            "sub" -> { chars += SubscriptSpan(); chars += RelativeSizeSpan(0.83f) }
                            "code", "kbd" -> chars += TypefaceSpan("monospace")
                            "a" -> node.attrs["href"]?.let { chars += URLSpan(it) }
                        }
                        val (styled, styledChars, _) = apply(declarations(node.attrs["style"]), run, Block(), outer.size)
                        chars.addAll(styledChars)
                        val start = text.length
                        inline(node.kids, styled, text)
                        for (span in chars) text.setSpan(span, start, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    }
                }
            }
        }

        /** The property table's Android column: character spans, and a paragraph's own. */
        fun apply(style: List<Pair<String, String>>, outer: Run, outerBlock: Block, parentSize: Float): Triple<Run, List<Any>, Block> {
            var run = outer
            var block = outerBlock
            val chars = mutableListOf<Any>()
            for ((name, value) in style) when (name) {
                "font-family" -> value.split(", ").firstOrNull()?.trim('"')?.takeIf { it != "system-ui" }?.let { chars += TypefaceSpan(it) }
                "font-size" -> when {
                    value.endsWith("rem") -> { chars += RelativeSizeSpan(value.dropLast(3).toFloat()); run = run.copy(size = BODY * value.dropLast(3).toFloat()) }
                    value.endsWith("em") -> { chars += RelativeSizeSpan(value.dropLast(2).toFloat()); run = run.copy(size = parentSize * value.dropLast(2).toFloat()) }
                    value.endsWith("px") -> { chars += AbsoluteSizeSpan(value.dropLast(2).toFloat().roundToInt(), true); run = run.copy(size = value.dropLast(2).toFloat()) }
                }
                "font-weight" -> if ((value.toFloatOrNull() ?: 400f) >= 600) chars += StyleSpan(Typeface.BOLD)
                "font-style" -> if (value != "normal") chars += StyleSpan(Typeface.ITALIC)
                "font-stretch" -> value.dropLast(1).toFloatOrNull()?.let { chars += ScaleXSpan(it / 100) }
                "color" -> colour(value)?.let { chars += ForegroundColorSpan(it) }
                "background-color" -> colour(value)?.let { c ->
                    chars += BackgroundColorSpan(c)
                    block = block.copy(spans = block.spans + LineBackgroundSpan.Standard(c))
                }
                "text-decoration-line" -> {
                    if ("underline" in value) chars += UnderlineSpan()
                    if ("line-through" in value) chars += StrikethroughSpan()
                }
                "vertical-align" -> when (value) {
                    "super" -> chars += SuperscriptSpan()
                    "sub" -> chars += SubscriptSpan()
                }
                "text-align" -> when (value) {
                    "left", "start" -> Layout.Alignment.ALIGN_NORMAL
                    "right", "end" -> Layout.Alignment.ALIGN_OPPOSITE
                    "center" -> Layout.Alignment.ALIGN_CENTER
                    else -> null
                }?.let { block = block.copy(spans = block.spans.filter { s -> s !is AlignmentSpan } + AlignmentSpan.Standard(it)) }
                "margin-left" -> length(value, run.size)?.let { block = block.copy(indent = block.indent + it) }
                "text-indent" -> length(value, run.size)?.let { first ->
                    // Margins' spans add up: the block's own indent is a span of its own
                    block = block.copy(spans = block.spans + LeadingMarginSpan.Standard(px(first), 0))
                }
                "line-height" -> (value.toFloatOrNull()?.let { it * run.size } ?: length(value, run.size))?.let {
                    block = block.copy(spans = block.spans + LineHeightSpan.Standard(px(it).coerceAtLeast(1)))
                }
                "white-space" -> run = run.copy(pre = value == "pre")
            }
            return Triple(run, chars, block)
        }

        /** A canonical length in `dp`: a `px`, an `em` of the run's size, a `rem` of the body size. */
        fun length(value: String, size: Float): Float? = when {
            value.endsWith("rem") -> value.dropLast(3).toFloatOrNull()?.times(BODY)
            value.endsWith("em") -> value.dropLast(2).toFloatOrNull()?.times(size)
            value.endsWith("px") -> value.dropLast(2).toFloatOrNull()
            else -> null
        }

        fun px(dp: Float): Int = (dp * density).roundToInt()

        /** The paragraphs as one text: a line between two, and a blank line after a `p`; each paragraph's spans over
         * it and its line's end, as a paragraph span must cover its whole paragraph. */
        fun finish(): Spanned {
            val out = SpannableStringBuilder()
            for ((at, p) in paragraphs.withIndex()) {
                val start = out.length
                out.append(p.text)
                val last = at == paragraphs.size - 1
                if (!last) out.append('\n')
                for (span in p.spans) out.setSpan(copy(span), start, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                if (!last && p.blankAfter) out.append('\n')
            }
            return out
        }
    }

    /** A span set on several paragraphs is one object a paragraph: a span stands at one place. */
    private fun copy(span: Any): Any = when (span) {
        is StyleSpan -> StyleSpan(span.style)
        is RelativeSizeSpan -> RelativeSizeSpan(span.sizeChange)
        is AbsoluteSizeSpan -> AbsoluteSizeSpan(span.size, span.dip)
        is TypefaceSpan -> TypefaceSpan(span.family ?: "")
        is ForegroundColorSpan -> ForegroundColorSpan(span.foregroundColor)
        is BackgroundColorSpan -> BackgroundColorSpan(span.backgroundColor)
        is UnderlineSpan -> UnderlineSpan()
        is StrikethroughSpan -> StrikethroughSpan()
        is SuperscriptSpan -> SuperscriptSpan()
        is SubscriptSpan -> SubscriptSpan()
        is ScaleXSpan -> ScaleXSpan(span.scaleX)
        is QuoteSpan -> QuoteSpan()
        is AlignmentSpan.Standard -> AlignmentSpan.Standard(span.alignment)
        is LeadingMarginSpan.Standard -> LeadingMarginSpan.Standard(span.getLeadingMargin(true), span.getLeadingMargin(false))
        is LineBackgroundSpan.Standard -> LineBackgroundSpan.Standard(span.color)
        is LineHeightSpan.Standard -> LineHeightSpan.Standard(span.height)
        else -> span
    }

    /** A list item's number as its type writes it. */
    fun marker(type: String, n: Int): String = when (type) {
        "lower-alpha" -> alpha(n).lowercase()
        "upper-alpha" -> alpha(n)
        "lower-roman" -> roman(n).lowercase()
        "upper-roman" -> roman(n)
        else -> n.toString()
    }

    private fun alpha(n: Int): String = if (n <= 0) n.toString() else buildString {
        var v = n
        while (v > 0) { v--; insert(0, 'A' + v % 26); v /= 26 }
    }

    private fun roman(n: Int): String {
        if (n !in 1..3999) return n.toString()
        val values = listOf(1000 to "M", 900 to "CM", 500 to "D", 400 to "CD", 100 to "C", 90 to "XC", 50 to "L", 40 to "XL", 10 to "X", 9 to "IX", 5 to "V", 4 to "IV", 1 to "I")
        var v = n
        return buildString { for ((value, s) in values) while (v >= value) { append(s); v -= value } }
    }

    /** A canonical colour as an sRGB colour int: `#rrggbb[aa]` or `color(display-p3 r g b / a)`, converted. */
    fun colour(value: String): Int? {
        if (value.startsWith("color(display-p3 ")) {
            val n = value.removePrefix("color(display-p3 ").removeSuffix(")").replace("/ ", "").split(' ').mapNotNull { it.toFloatOrNull() }
            if (n.size != 4) return null
            return Color.valueOf(n[0], n[1], n[2], n[3], ColorSpace.get(ColorSpace.Named.DISPLAY_P3)).convert(ColorSpace.get(ColorSpace.Named.SRGB)).toArgb()
        }
        val hex = value.removePrefix("#").takeIf { value.startsWith("#") && (it.length == 6 || it.length == 8) } ?: return null
        val v = hex.toLongOrNull(16) ?: return null
        val rgba = if (hex.length == 8) v else (v shl 8) or 0xff
        return Color.argb((rgba and 0xff).toInt(), (rgba shr 24 and 0xff).toInt(), (rgba shr 16 and 0xff).toInt(), (rgba shr 8 and 0xff).toInt())
    }

    private fun number(n: Double): String = "%.3f".format(java.util.Locale.ROOT, n).trimEnd('0').trimEnd('.').let { if (it == "-0") "0" else it }

    private fun unescaped(s: String): String =
        s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}
