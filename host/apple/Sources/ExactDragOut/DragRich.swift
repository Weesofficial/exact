// The attributed string Exact builds from a part of a drag's canonical form
// (LLP 1094.000 D19): each element as the elements' table's Apple column
// says, each declaration as the property table's, the defaults being CSS's
// user-agent sheet and the author's `style` above them. A `px` is a point,
// an `em` the run's size, a `rem` the platform's body size. A property the
// table gives as written on Apple (small caps, wavy lines, `margin-right`, a
// picture's `width`) is left out here and kept by the HTML form.
#if os(iOS) || os(macOS)
import Foundation
#if os(iOS)
import UIKit
#else
import AppKit
#endif

enum DragRich {
    static func attributed(_ nodes: [DragHtml.Node], pictures: [String: Data], look: DragHtml.Look) -> NSAttributedString {
        var builder = Builder(pictures: pictures, look: look)
        builder.holder(nodes, Run(size: look.body), Block())
        return builder.finish()
    }
}

/// What a run's text shows: CSS's inherited properties, and the
/// decorations and background an inline element paints across what it holds.
private struct Run {
    var families: [String] = []
    var size: CGFloat
    var weight: CGFloat = 400
    var italic = false
    var stretch: CGFloat = 100
    var ligatures: Int?
    var colour: DragColor?
    var background: DragColor?
    var underline: NSUnderlineStyle?
    var underlineColour: DragColor?
    var strike: NSUnderlineStyle?
    var strikeColour: DragColor?
    var lineStyle: NSUnderlineStyle = .single
    var baseline: CGFloat = 0
    var superscript = 0
    var kern: CGFloat?
    var shadow: NSShadow?
    var strokeWidth: CGFloat?
    var strokeColour: DragColor?
    var link: URL?
    var pre = false
}

/// What a paragraph takes from the blocks around it.
private struct Block {
    var alignment: NSTextAlignment?
    var direction: NSWritingDirection = .natural
    var head: CGFloat = 0
    var indent: CGFloat = 0
    var lineMultiple: CGFloat?
    var lineFixed: CGFloat?
    var tabSpaces: CGFloat?
    var tab: CGFloat?
    var hyphens: Float?
    var lists: [NSTextList] = []
    var blocks: [NSTextBlock] = []
    var headerLevel = 0
}

/// A paragraph as built, its spacing collapsed as CSS collapses margins
/// when the string is made.
private struct Paragraph {
    var text = NSMutableAttributedString()
    var block: Block
    var top: CGFloat
    var bottom: CGFloat = 0
    /// Whether it leads a list item, so its first line starts at the marker.
    var marked = false
}

private struct Builder {
    let pictures: [String: Data]
    let look: DragHtml.Look
    var paragraphs: [Paragraph] = []
    /// The top margin owed to the next paragraph, the largest of the blocks
    /// that begin there.
    var pendingTop: CGFloat = 0

    init(pictures: [String: Data], look: DragHtml.Look) {
        self.pictures = pictures
        self.look = look
    }

    /// The content of the top or of an element that holds blocks: each block
    /// in turn, and the runs between them as a paragraph each, as the
    /// canonical form's `div`s give them.
    mutating func holder(_ nodes: [DragHtml.Node], _ run: Run, _ block: Block) {
        var runs: [DragHtml.Node] = []
        for node in nodes {
            guard case .element(let tag, let attrs, let kids) = node, Self.blockTags.contains(tag) else { runs.append(node); continue }
            if !runs.isEmpty { paragraph(runs, run, block); runs = [] }
            element(tag, attrs, kids, run, block)
        }
        if !runs.isEmpty { paragraph(runs, run, block) }
    }

    static let blockTags: Set<String> = ["p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "ul", "ol", "dl", "hr", "table"]
    static let headings: [String: (size: CGFloat, margin: CGFloat)] = [
        "h1": (2, 0.67), "h2": (1.5, 0.83), "h3": (1.17, 1), "h4": (1, 1.33), "h5": (0.83, 1.67), "h6": (0.67, 2.33),
    ]

    /// A block element: the user-agent sheet's defaults, the author's
    /// `style` above them, then its content.
    mutating func element(_ tag: String, _ attrs: [String: String], _ kids: [DragHtml.Node], _ outer: Run, _ outerBlock: Block) {
        var run = outer, block = outerBlock
        var (top, bottom): (CGFloat, CGFloat) = (0, 0)
        if let h = Self.headings[tag] {
            run.size = outer.size * h.size
            run.weight = 700
            (top, bottom) = (h.margin * run.size, h.margin * run.size)
            block.headerLevel = Int(tag.dropFirst()) ?? 0
        }
        switch tag {
        case "p", "dl": (top, bottom) = (run.size, run.size)
        case "blockquote": (top, bottom) = (run.size, run.size); block.head += 40
        case "dd": block.head += 40
        case "pre": (top, bottom) = (run.size, run.size); run.families = ["monospace"]; run.pre = true
        // A list in a list has no margins of its own (the user-agent sheet's `ul ul`)
        case "ul", "ol" where outerBlock.lists.isEmpty: (top, bottom) = (run.size, run.size)
        case "hr": (top, bottom) = (run.size / 2, run.size / 2)
        default: break
        }
        if let dir = attrs["dir"] { block.direction = dir == "rtl" ? .rightToLeft : .leftToRight }
        let style = DragHtml.declarations(attrs["style"] ?? "")
        apply(style, to: &run, &block, parentSize: outer.size)
        for (name, value) in style {
            switch name {
            case "margin-top": top = length(value, run) ?? top
            case "margin-bottom": bottom = length(value, run) ?? bottom
            case "margin-left": block.head += length(value, run) ?? 0
            default: break
            }
        }
        pendingTop = max(pendingTop, top)
        let before = paragraphs.count
        switch tag {
        case "ul", "ol": self.list(tag, attrs, kids, run, block, style)
        case "dl":
            for case .element(let kid, let kidAttrs, let grand) in kids { element(kid, kidAttrs, grand, run, block) }
        case "table": table(kids, run, block, style)
        case "hr":
            var line = run
            line.colour = style.first { $0.0.hasSuffix("-color") }.flatMap { colour($0.1) } ?? run.colour
            paragraph([.text(String(repeating: "\u{2500}", count: 24))], line, block)
        case "div", "blockquote", "dd", "li": holder(kids, run, block)
        default: paragraph(kids, run, block)
        }
        if paragraphs.count > before {
            paragraphs[paragraphs.count - 1].bottom = max(paragraphs[paragraphs.count - 1].bottom, bottom)
        } else {
            pendingTop = max(pendingTop, bottom)
        }
    }

    /// A list's items, each led by its marker as TextKit's lists are: a tab,
    /// the marker, a tab, at stops 40 points apart a level.
    mutating func list(_ tag: String, _ attrs: [String: String], _ kids: [DragHtml.Node], _ run: Run, _ outer: Block, _ style: [(String, String)]) {
        // The user-agent sheet's markers: numbers for `ol`, and a bullet a level deeper for each `ul` in a list
        let format = style.first { $0.0 == "list-style-type" }?.1 ?? (tag == "ol" ? "decimal" : Self.bullets[min(outer.lists.count, 2)])
        let list = NSTextList(markerFormat: Self.marker(format), options: 0)
        let start = Int(attrs["start"] ?? "") ?? 1
        list.startingItemNumber = start
        var block = outer
        block.lists.append(list)
        block.head += 40
        var number = start
        for case .element("li", let liAttrs, let kids) in kids {
            let before = paragraphs.count
            let liStyle = DragHtml.declarations(liAttrs["style"] ?? "")
            let own = liStyle.first { $0.0 == "list-style-type" }?.1
            element("li", liAttrs, kids, run, block)
            if paragraphs.count == before { paragraphs.append(Paragraph(block: block, top: pendingTop)); pendingTop = 0 }
            let shown = (own ?? format) == "none" ? "" : (own.map { NSTextList(markerFormat: Self.marker($0), options: 0) } ?? list).marker(forItemNumber: number)
            paragraphs[before].text.insert(NSAttributedString(string: "\t\(shown)\t", attributes: attributes(run)), at: 0)
            paragraphs[before].marked = true
            number += 1
        }
    }

    static let bullets = ["disc", "circle", "square"]

    static func marker(_ type: String) -> NSTextList.MarkerFormat {
        switch type {
        case "circle": .circle
        case "square": .square
        case "decimal": .decimal
        case "lower-alpha": .lowercaseAlpha
        case "upper-alpha": .uppercaseAlpha
        case "lower-roman": .lowercaseRoman
        case "upper-roman": .uppercaseRoman
        default: .disc
        }
    }

    /// A table as `NSTextTable` blocks: its caption above it, centred; its
    /// rows in HTML's order, the head's first and the foot's last; each cell
    /// a block at its row and column, past the cells that span into it.
    mutating func table(_ kids: [DragHtml.Node], _ run: Run, _ outer: Block, _ style: [(String, String)]) {
        let table = NSTextTable()
        table.layoutAlgorithm = .automatic
        if let width = style.first(where: { $0.0 == "width" })?.1 { size(table, width, run) }
        var head: [DragHtml.Node] = [], body: [DragHtml.Node] = [], foot: [DragHtml.Node] = []
        for case .element(let tag, let attrs, let rows) in kids {
            switch tag {
            case "caption":
                var block = outer
                block.alignment = .center
                element("div", attrs, rows, run, block)
            case "thead": head += rows
            case "tfoot": foot += rows
            case "tbody": body += rows
            default: body.append(.element(tag, attrs, rows))
            }
        }
        var taken: [[Bool]] = []
        let rows = (head + body + foot).compactMap { node -> [DragHtml.Node]? in
            if case .element("tr", _, let cells) = node { return cells } else { return nil }
        }
        var columns = 0
        for (r, cells) in rows.enumerated() {
            var c = 0
            for case .element(let tag, let attrs, let kids) in cells {
                while r < taken.count, c < taken[r].count, taken[r][c] { c += 1 }
                let span = max(1, Int(attrs["colspan"] ?? "") ?? 1), down = max(1, min(Int(attrs["rowspan"] ?? "") ?? 1, rows.count - r))
                for row in r..<(r + down) {
                    while taken.count <= row { taken.append([]) }
                    while taken[row].count < c + span { taken[row].append(false) }
                    for col in c..<(c + span) { taken[row][col] = true }
                }
                let cell = NSTextTableBlock(table: table, startingRow: r, rowSpan: down, startingColumn: c, columnSpan: span)
                var cellRun = run, block = outer
                block.blocks = outer.blocks + [cell]
                (block.head, block.indent, block.lists) = (0, 0, [])
                if tag == "th" { cellRun.weight = 700; block.alignment = .center }
                self.cell(cell, DragHtml.declarations(attrs["style"] ?? ""), &cellRun, &block)
                let before = paragraphs.count
                holder(kids, cellRun, block)
                if paragraphs.count == before { paragraphs.append(Paragraph(block: block, top: 0)) }
                c += span
                columns = max(columns, c)
            }
        }
        table.numberOfColumns = max(columns, 1)
    }

    /// A cell's own declarations: its background, borders, padding, width
    /// and vertical alignment.
    mutating func cell(_ cell: NSTextTableBlock, _ style: [(String, String)], _ run: inout Run, _ block: inout Block) {
        apply(style, to: &run, &block, parentSize: run.size)
        var border = [CGFloat](repeating: 0, count: 4), lines = [String](repeating: "none", count: 4), padding: [CGFloat] = [1, 1, 1, 1]
        var colours = [DragColor?](repeating: nil, count: 4)
        for (name, value) in style {
            let side = ["top", "right", "bottom", "left"].firstIndex { name.contains("-\($0)") } ?? 0
            switch name {
            case "background-color": cell.backgroundColor = colour(value)
            case "vertical-align":
                cell.verticalAlignment = value == "middle" ? .middle : value == "bottom" ? .bottom : value == "top" ? .top : .baseline
            case "width": size(cell, value, run)
            case _ where name.hasPrefix("padding-"): padding[side] = length(value, run) ?? 1
            case _ where name.hasSuffix("-width"): border[side] = length(value, run) ?? 0
            case _ where name.hasSuffix("-style"): lines[side] = value
            case _ where name.hasSuffix("-color"): colours[side] = colour(value)
            default: break
            }
        }
        Self.edges(cell, .padding, padding)
        Self.edges(cell, .border, (0..<4).map { lines[$0] == "none" ? 0 : border[$0] })
        Self.borderColours(cell, colours.map { $0 ?? run.colour ?? DragColor.black })
    }

    func size(_ block: NSTextBlock, _ value: String, _ run: Run) {
        if value.hasSuffix("%"), let n = Double(value.dropLast()) {
            block.setValue(n, type: .percentage, for: .width)
        } else if let n = length(value, run) {
            block.setValue(n, type: .absolute, for: .width)
        }
    }

    /// A block's widths on a layer, top, right, bottom and left. Before iOS
    /// 27 a block takes one width for every edge, the largest here.
    static func edges(_ block: NSTextBlock, _ layer: NSTextBlock.Layer, _ widths: [CGFloat]) {
        let edges: [CGRectEdge] = [.minYEdge, .maxXEdge, .maxYEdge, .minXEdge]
        if #available(iOS 27.0, macOS 27.0, *) {
            for (edge, width) in zip(edges, widths) { block.setWidth(width, type: .absolute, for: layer, rectEdge: edge) }
        } else {
            #if os(macOS)
            for (edge, width) in zip(Self.macEdges, widths) { block.setWidth(width, type: .absolute, for: layer, edge: edge) }
            #else
            block.setWidth(widths.max() ?? 0, type: .absolute, for: layer)
            #endif
        }
    }

    #if os(macOS)
    /// Top, right, bottom and left as AppKit's edges before macOS 27 name them.
    static let macEdges: [NSRectEdge] = [.minY, .maxX, .maxY, .minX]
    #endif

    static func borderColours(_ block: NSTextBlock, _ colours: [DragColor]) {
        let edges: [CGRectEdge] = [.minYEdge, .maxXEdge, .maxYEdge, .minXEdge]
        if #available(iOS 27.0, macOS 27.0, *) {
            for (edge, colour) in zip(edges, colours) { block.setBorderColor(colour, rectEdge: edge) }
        } else {
            #if os(macOS)
            for (edge, colour) in zip(Self.macEdges, colours) { block.setBorderColor(colour, for: edge) }
            #else
            block.setBorderColor(colours.first)
            #endif
        }
    }

    /// One paragraph of runs. An empty block makes none, as CSS gives it no
    /// line, and its margins pass to the next.
    mutating func paragraph(_ nodes: [DragHtml.Node], _ run: Run, _ block: Block) {
        var p = Paragraph(block: block, top: pendingTop)
        inline(nodes, run, into: p.text)
        guard p.text.length > 0 else { return }
        pendingTop = 0
        paragraphs.append(p)
    }

    /// Runs and text, each element's defaults and style above what it
    /// holds.
    func inline(_ nodes: [DragHtml.Node], _ outer: Run, into text: NSMutableAttributedString) {
        for node in nodes {
            switch node {
            case .text(let s):
                text.append(NSAttributedString(string: outer.pre ? s.replacingOccurrences(of: "\n", with: "\u{2028}") : s, attributes: attributes(outer)))
            case .element("br", _, _):
                text.append(NSAttributedString(string: "\u{2028}", attributes: attributes(outer)))
            case .element("img", let attrs, _):
                guard let src = attrs["src"], let bytes = pictures[src] else { continue }
                let wrapper = FileWrapper(regularFileWithContents: bytes)
                wrapper.preferredFilename = (src as NSString).lastPathComponent
                let attachment = NSTextAttachment()
                attachment.fileWrapper = wrapper
                text.append(NSAttributedString(attachment: attachment))
            case .element(let tag, let attrs, let kids):
                var run = outer, block = Block()
                switch tag {
                case "b": run.weight = 700
                case "i": run.italic = true
                case "u": run.underline = .single
                case "s": run.strike = .single
                case "mark": (run.background, run.colour) = (.yellow, .black)
                case "small": run.size = outer.size * 0.83
                case "sup", "sub": vertical(tag == "sup" ? "super" : "sub", &run, parentSize: outer.size); run.size = outer.size * 0.83
                case "code", "kbd": run.families = ["monospace"]
                case "a": run.link = attrs["href"].flatMap(URL.init(string:))
                default: break
                }
                apply(DragHtml.declarations(attrs["style"] ?? ""), to: &run, &block, parentSize: outer.size)
                inline(kids, run, into: text)
            }
        }
    }

    /// The property table's Apple column, onto a run and its paragraph.
    func apply(_ style: [(String, String)], to run: inout Run, _ block: inout Block, parentSize: CGFloat) {
        for (name, value) in style {
            switch name {
            case "font-family": run.families = families(value)
            case "font-size": if let n = length(value, Run(size: parentSize)) { run.size = n }
            case "font-weight": run.weight = CGFloat(Double(value) ?? 400)
            case "font-style": run.italic = value != "normal"
            case "font-stretch": run.stretch = CGFloat(Double(value.dropLast()) ?? 100)
            case "font-variant-ligatures": run.ligatures = value == "none" ? 0 : 1
            case "color": run.colour = colour(value)
            case "background-color": run.background = colour(value)
            case "text-decoration-line":
                run.underline = value.contains("underline") ? run.lineStyle : nil
                run.strike = value.contains("line-through") ? run.lineStyle : nil
            case "text-decoration-style":
                run.lineStyle = value == "double" ? .double : value == "dotted" ? [.single, .patternDot] : value == "dashed" ? [.single, .patternDash] : .single
                if run.underline != nil { run.underline = run.lineStyle }
                if run.strike != nil { run.strike = run.lineStyle }
            case "text-decoration-color": (run.underlineColour, run.strikeColour) = (colour(value), colour(value))
            case "vertical-align": vertical(value, &run, parentSize: parentSize)
            case "letter-spacing": run.kern = value == "normal" ? nil : length(value, run)
            case "text-shadow": run.shadow = shadow(value, run)
            case "-webkit-text-stroke-width": run.strokeWidth = length(value, run)
            case "-webkit-text-stroke-color": run.strokeColour = colour(value)
            case "text-align":
                block.alignment = switch value {
                case "left": .left
                case "right": .right
                case "center": .center
                case "justify": .justified
                case "end": block.direction == .rightToLeft ? .left : .right
                default: .natural
                }
            case "direction": block.direction = value == "rtl" ? .rightToLeft : .leftToRight
            case "text-indent": block.indent = length(value, run) ?? 0
            case "line-height":
                if value == "normal" { (block.lineMultiple, block.lineFixed) = (nil, nil) }
                else if let n = Double(value) { (block.lineMultiple, block.lineFixed) = (n, nil) }
                else { (block.lineMultiple, block.lineFixed) = (nil, length(value, run)) }
            case "tab-size":
                if let n = Double(value) { (block.tabSpaces, block.tab) = (n, nil) } else { (block.tabSpaces, block.tab) = (nil, length(value, run)) }
            case "hyphens": block.hyphens = value == "auto" ? 1 : 0
            case "white-space": run.pre = value == "pre"
            default: break
            }
        }
    }

    /// `vertical-align` on a run: the Mac's superscript for `super` and
    /// `sub`, a raised or lowered baseline on iOS and for a length.
    func vertical(_ value: String, _ run: inout Run, parentSize: CGFloat) {
        switch value {
        case "super", "sub":
            #if os(macOS)
            run.superscript = value == "super" ? 1 : -1
            #else
            run.baseline = parentSize * (value == "super" ? 0.33 : -0.2)
            #endif
        case "baseline": (run.superscript, run.baseline) = (0, 0)
        default: if let n = length(value, run) { run.baseline = n }
        }
    }

    func families(_ value: String) -> [String] {
        value.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "\"")) }
    }

    /// A canonical length in points: a `px`, an `em` of the run's size, a
    /// `rem` of the platform's body size.
    func length(_ value: String, _ run: Run) -> CGFloat? {
        if value.hasSuffix("rem"), let n = Double(value.dropLast(3)) { return CGFloat(n) * look.body }
        if value.hasSuffix("em"), let n = Double(value.dropLast(2)) { return CGFloat(n) * run.size }
        if value.hasSuffix("px"), let n = Double(value.dropLast(2)) { return CGFloat(n) }
        return nil
    }

    /// A canonical colour: `#rrggbb[aa]`, `color(display-p3 r g b / a)`, or
    /// a role as the app shows it now; nil for a role it has no colour for.
    func colour(_ value: String) -> DragColor? {
        if DragHtml.isRole(value) { return look.roles[value].map(Self.channels) }
        if value.hasPrefix("color(display-p3 ") {
            let n = value.dropFirst(17).dropLast().replacingOccurrences(of: "/ ", with: "").split(separator: " ").compactMap { Double($0) }
            guard n.count == 4 else { return nil }
            return DragColor(displayP3Red: n[0], green: n[1], blue: n[2], alpha: n[3])
        }
        guard value.hasPrefix("#"), let v = UInt64(value.dropFirst(), radix: 16) else { return nil }
        let eight = value.count == 9, rgba = eight ? v : v << 8 | 0xff
        return Self.channels([Double(rgba >> 24 & 0xff), Double(rgba >> 16 & 0xff), Double(rgba >> 8 & 0xff), Double(rgba & 0xff)])
    }

    static func channels(_ c: [Double]) -> DragColor {
        #if os(iOS)
        return UIColor(red: c[0] / 255, green: c[1] / 255, blue: c[2] / 255, alpha: c[3] / 255)
        #else
        return NSColor(srgbRed: c[0] / 255, green: c[1] / 255, blue: c[2] / 255, alpha: c[3] / 255)
        #endif
    }

    /// One shadow: its offsets, blur and colour, the run's colour by default
    /// as `currentcolor` is. AppKit's offsets rise upward, UIKit's fall.
    func shadow(_ value: String, _ run: Run) -> NSShadow? {
        guard value != "none" else { return nil }
        let words = value.split(separator: " ").map(String.init)
        let lengths = words.prefix(3).compactMap { length($0, run) }
        guard lengths.count == 3 else { return nil }
        let shadow = NSShadow()
        #if os(macOS)
        shadow.shadowOffset = CGSize(width: lengths[0], height: -lengths[1])
        #else
        shadow.shadowOffset = CGSize(width: lengths[0], height: lengths[1])
        #endif
        shadow.shadowBlurRadius = lengths[2]
        shadow.shadowColor = words.count > 3 ? colour(words[3]) : run.colour ?? DragColor.black
        return shadow
    }

    /// A run's attributes: its font, colours, lines, baseline, spacing,
    /// shadow, stroke and link.
    func attributes(_ run: Run) -> [NSAttributedString.Key: Any] {
        let font = Self.font(run)
        var out: [NSAttributedString.Key: Any] = [.font: font.font]
        if font.oblique { out[.obliqueness] = 0.2 }
        if let c = run.colour { out[.foregroundColor] = c }
        if let c = run.background { out[.backgroundColor] = c }
        if let u = run.underline { out[.underlineStyle] = u.rawValue }
        if let c = run.underlineColour, run.underline != nil { out[.underlineColor] = c }
        if let s = run.strike { out[.strikethroughStyle] = s.rawValue }
        if let c = run.strikeColour, run.strike != nil { out[.strikethroughColor] = c }
        if run.baseline != 0 { out[.baselineOffset] = run.baseline }
        #if os(macOS)
        if run.superscript != 0 { out[.superscript] = run.superscript }
        #endif
        if let k = run.kern { out[.kern] = k }
        if let s = run.shadow { out[.shadow] = s }
        if let w = run.strokeWidth, w > 0 {
            // A negative width strokes and fills, as CSS's stroke draws over the fill
            out[.strokeWidth] = -(w / run.size * 100)
            if let c = run.strokeColour { out[.strokeColor] = c }
        }
        if let l = run.ligatures { out[.ligature] = l }
        if let link = run.link { out[.link] = link }
        return out
    }

    /// The run's font: the first of its families installed, at the nearest
    /// face to its weight, width and slant; `system-ui` and none the
    /// system's font, `monospace` Menlo. A family with no italic face is
    /// slanted (`oblique`).
    static func font(_ run: Run) -> (font: DragFont, oblique: Bool) {
        let family = run.families.lazy.compactMap(installed).first
        guard let family, family != "system-ui" else {
            let base = DragFont.systemFont(ofSize: run.size, weight: weight(run.weight))
            return run.italic ? italic(base, run.size) : (base, false)
        }
        let faces = DragFontDescriptor(fontAttributes: [.family: family]).matchingFontDescriptors(withMandatoryKeys: [.family])
            .compactMap { DragFont(descriptor: $0, size: run.size) as DragFont? }
        let want = weight(run.weight).rawValue, width = max(-1, min(1, (run.stretch - 100) / 100))
        let best = faces.min { score($0, want, width, run.italic) < score($1, want, width, run.italic) }
        guard let best else { return (DragFont.systemFont(ofSize: run.size), false) }
        return (best, run.italic && !isItalic(best))
    }

    static func score(_ font: DragFont, _ weight: CGFloat, _ width: CGFloat, _ italic: Bool) -> CGFloat {
        let traits = font.fontDescriptor.object(forKey: .traits) as? [DragFontDescriptor.TraitKey: Any] ?? [:]
        let w = traits[.weight] as? CGFloat ?? 0, s = traits[.width] as? CGFloat ?? 0
        return abs(w - weight) + abs(s - width) + (isItalic(font) == italic ? 0 : 2)
    }

    static func isItalic(_ font: DragFont) -> Bool {
        #if os(iOS)
        font.fontDescriptor.symbolicTraits.contains(.traitItalic)
        #else
        font.fontDescriptor.symbolicTraits.contains(.italic)
        #endif
    }

    static func italic(_ base: DragFont, _ size: CGFloat) -> (font: DragFont, oblique: Bool) {
        #if os(iOS)
        if let d = base.fontDescriptor.withSymbolicTraits(base.fontDescriptor.symbolicTraits.union(.traitItalic)) { return (UIFont(descriptor: d, size: size), false) }
        return (base, true)
        #else
        let d = base.fontDescriptor.withSymbolicTraits(base.fontDescriptor.symbolicTraits.union(.italic))
        return NSFont(descriptor: d, size: size).map { ($0, !isItalic($0)) } ?? (base, true)
        #endif
    }

    /// A family name as installed, the generic families as Apple's: `serif`
    /// Times New Roman, `sans-serif` Helvetica, `monospace` Menlo.
    static func installed(_ name: String) -> String? {
        let name = ["serif": "Times New Roman", "sans-serif": "Helvetica", "monospace": "Menlo"][name] ?? name
        if name == "system-ui" { return name }
        #if os(iOS)
        return UIFont.familyNames.contains(name) ? name : nil
        #else
        return NSFontManager.shared.availableFontFamilies.contains(name) ? name : nil
        #endif
    }

    /// A CSS weight as the platform's, between the named weights.
    static func weight(_ css: CGFloat) -> DragFont.Weight {
        let named: [(CGFloat, DragFont.Weight)] = [(100, .ultraLight), (200, .thin), (300, .light), (400, .regular), (500, .medium), (600, .semibold), (700, .bold), (800, .heavy), (900, .black)]
        guard let upper = named.firstIndex(where: { $0.0 >= css }) else { return .black }
        guard upper > 0 else { return named[0].1 }
        let (a, b) = (named[upper - 1], named[upper]), t = (css - a.0) / (b.0 - a.0)
        return DragFont.Weight(a.1.rawValue + (b.1.rawValue - a.1.rawValue) * t)
    }

    /// The string: each paragraph's text and its style, the spacing between
    /// two the larger of their margins, as CSS collapses them.
    func finish() -> NSAttributedString {
        let out = NSMutableAttributedString()
        for (at, p) in paragraphs.enumerated() {
            let style = NSMutableParagraphStyle()
            let b = p.block
            if let a = b.alignment { style.alignment = a }
            style.baseWritingDirection = b.direction
            style.headIndent = b.head
            style.firstLineHeadIndent = max(0, p.marked ? b.head - 40 : b.head + b.indent)
            if !b.lists.isEmpty {
                style.textLists = b.lists
                style.tabStops = [NSTextTab(textAlignment: .natural, location: b.head - 25), NSTextTab(textAlignment: .natural, location: b.head)]
            }
            style.textBlocks = b.blocks
            if let m = b.lineMultiple { style.lineHeightMultiple = m }
            if let f = b.lineFixed { (style.minimumLineHeight, style.maximumLineHeight) = (f, f) }
            if let t = b.tab { style.defaultTabInterval = t }
            if let n = b.tabSpaces, p.text.length > 0, let font = p.text.attribute(.font, at: 0, effectiveRange: nil) as? DragFont {
                style.defaultTabInterval = n * (" " as NSString).size(withAttributes: [.font: font]).width
            }
            if let h = b.hyphens { style.hyphenationFactor = h }
            #if os(macOS)
            style.headerLevel = b.headerLevel
            #endif
            style.paragraphSpacingBefore = at == 0 ? 0 : max(0, p.top - paragraphs[at - 1].bottom)
            style.paragraphSpacing = at == paragraphs.count - 1 ? 0 : p.bottom
            let text = NSMutableAttributedString(attributedString: p.text)
            if at < paragraphs.count - 1 { text.append(NSAttributedString(string: "\n", attributes: p.text.length > 0 ? p.text.attributes(at: p.text.length - 1, effectiveRange: nil) : [:])) }
            text.addAttribute(.paragraphStyle, value: style, range: NSRange(location: 0, length: text.length))
            out.append(text)
        }
        return out
    }
}

#if os(iOS)
private typealias DragFontDescriptor = UIFontDescriptor
#else
private typealias DragFontDescriptor = NSFontDescriptor
#endif
#endif
