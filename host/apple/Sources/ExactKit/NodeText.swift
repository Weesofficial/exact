// @ref LLP 1033: paint the same ordered inline runs the kernel measures.
import Foundation

/// Appearance and colour environment that `paragraphSpec()` resolved against,
/// so a spec cached before joining a window or across an appearance change
/// never outlives the traits it was built for.
struct TextSpecKey: Equatable {
    let dark: Bool
    let contrast: Bool
    let elevated: Bool
    let emphasized: Bool
    let theme: Int
    let system: Int
    let tint: [Double]?
}

extension NodeView {
    /// Resolve the computed tagged row after inheritance, using this node's font.
    package var usedLineHeight: CGFloat? {
        // JSON carries shortest f32 decimals; the measurement ABI carries f32
        // values. Resolve in the kernel's precision before widening for CoreText.
        if let ratio = style["line_height"]?.number { return CGFloat(Float(ratio) * Float(number("font_size", PageFacts.defaultRootFontSize))) }
        if let length = style["line_height"]?.string, length.hasSuffix("px"), let n = Float(length.dropLast(2)) { return CGFloat(n) }
        return nil
    }

    func textRun(_ value: String) -> Run {
        TextStyle.run(value, style: style, defaultSize: PageFacts.defaultRootFontSize)
    }

    package var isParagraph: Bool { kind == "text" }
    /// An `input` or a `textarea`: its overflow is its editor's, which scrolls
    /// its own text, as a web `<textarea>`'s inner editor does. A scroll view
    /// of the node's would lie over the editor and take its touches and clicks.
    var isTextControl: Bool { kind == "input" || kind == "textarea" }

    // A walk of the node tree says what it walks (LLP 1072 T13). A reader
    // (names, focus, the agent, derived reads of a header or a menu) walks the
    // committed tree: `childNodes`, `committed`, `committedSubviews`. A
    // walk that builds the tree (placement, the pixel grid, paint,
    // appearance) walks every box: `structuralChildren`, `structural`.
    // A subtree a staged batch prepares, or has taken down and not yet
    // removed, is held: in the window, outside the committed tree.

    /// The node boxes among `views` that a reader of the committed tree
    /// finds. `reader`, a box in a held subtree, finds its own subtree.
    package static func committed(_ views: [PlatformView], reader: NodeView? = nil) -> [NodeView] {
        let insideHeld = reader?.held == true
        return views.compactMap { ($0 as? NodeView).flatMap { $0.held && !insideHeld ? nil : $0 } }
    }
    /// Every node box among `views`, held or not.
    static func structural(_ views: [PlatformView]) -> [NodeView] { views.compactMap { $0 as? NodeView } }
    /// The children a reader of this box finds (`committed`).
    package var childNodes: [NodeView] {
        #if os(macOS)
        if semanticTag == "tr", let cells = presenter?.dataTables.children(of: self) { return cells }
        #endif
        return Self.committed(container.subviews, reader: self)
    }
    /// Every child box, held or not (`structural`).
    var structuralChildren: [NodeView] { Self.structural(container.subviews) }

    /// The node box this view stands in: the nearest node view above it,
    /// past the containers and scroll views a box holds its children in.
    var nodeSuperview: NodeView? {
        var at = superview
        while let v = at, !(v is NodeView) {
            #if os(macOS)
            if let cell = v as? DataTableCell { return cell.home }
            #endif
            at = v.superview
        }
        return at as? NodeView
    }

    /// The lines each box above this paragraph draws through its text and
    /// that box's colour, nearest first (CSS Text Decoration 3 §2.1: a block
    /// container's lines reach its in-flow children's text). A box out of
    /// flow or an atomic one (a button, a control) takes none from the boxes
    /// above it, so the walk stops there.
    func decoratingAncestors(dark: Bool) -> [(String, [Double]?)] {
        var out: [(String, [Double]?)] = []
        var box: NodeView = self
        // A popover is out of flow too (the kernel's top layer), unless sticky.
        while !["absolute", "fixed"].contains(box.layoutPosition),
              box === self || !(box.actsAsButton || box.kind == "control"),
              let parent = box.nodeSuperview {
            if let lines = parent.style["text_decoration_line"]?.string, !lines.isEmpty, lines != "none" {
                var colored: NodeView? = parent
                while let c = colored, c.style["text_color"] == nil { colored = c.nodeSuperview }
                out.append((lines, colored?.textChannels("text_color", dark: dark)))
            }
            box = parent
        }
        return out
    }

    /// Whether an in-flow ancestor above `self` propagates a text decoration line.
    var hasDecoratedInFlowAncestor: Bool {
        var box: NodeView = self
        while let parent = box.nodeSuperview {
            if let lines = parent.style["text_decoration_line"]?.string, !lines.isEmpty, lines != "none" { return true }
            if ["absolute", "fixed"].contains(parent.layoutPosition) { break }
            box = parent
        }
        return false
    }

    /// After a `popover` prop change that flips effective flow participation:
    /// invalidate affected paragraphs only when a decorated in-flow ancestor exists.
    func popoverFlowChanged(wasOutOfFlow: Bool) {
        let outOfFlow = ["absolute", "fixed"].contains(layoutPosition)
        guard outOfFlow != wasOutOfFlow, hasDecoratedInFlowAncestor else { return }
        invalidateFlowDecorations()
    }

    private func invalidateFlowDecorations() {
        if isParagraph {
            invalidateText()
            #if os(macOS)
            needsDisplay = true
            #else
            setNeedsDisplay()
            #endif
            return
        }
        Self.visitParagraphs(in: subviews) { node in
            node.invalidateText()
            #if os(macOS)
            node.needsDisplay = true
            #else
            node.setNeedsDisplay()
            #endif
        }
    }

    /// After a style change: where this box's lines, their colour, or whether
    /// it stands in flow changed, the paragraphs it holds draw again.
    func decorationChanged(from old: NodeStyle) {
        let lines = style["text_decoration_line"], was = old["text_decoration_line"]
        let outOfFlow = ["absolute", "fixed"].contains(layoutPosition)
        let wasOutOfFlow = ["absolute", "fixed"].contains(Self.layoutPosition(old, popover: props["popover"] != nil))
        let positionFlipped = outOfFlow != wasOutOfFlow && hasDecoratedInFlowAncestor
        guard lines != was || (lines != nil && old["text_color"] != style["text_color"]) || positionFlipped else { return }
        if positionFlipped, isParagraph {
            invalidateText()
            #if os(macOS)
            needsDisplay = true
            #else
            setNeedsDisplay()
            #endif
        }
        Self.visitParagraphs(in: subviews) { node in
            node.invalidateText()
            #if os(macOS)
            node.needsDisplay = true
            #else
            node.setNeedsDisplay()
            #endif
        }
    }
    /// Paragraphs beneath native content holders as well as authored boxes.
    static func visitParagraphs(in roots: [PlatformView], _ body: (NodeView) -> Void) {
        var stack = roots
        while let view = stack.popLast() {
            if let node = view as? NodeView, node.isParagraph { body(node) }
            stack.append(contentsOf: view.subviews)
        }
    }
    var paragraphOwner: NodeView { self }

    package func paragraphLayout() -> Paragraph? {
        #if os(macOS)
        if readerParagraph != nil || presenter?.session?.regions.owns(self) == true { return nil }
        #endif
        // The kernel measures the CSS content box; borders and padding must
        // not become extra wrapping room when that paragraph is painted.
        let width = paragraphBox().width
        if textLayoutValid, let cached = cachedTextLayout, cached.width == width { return cached.paragraph }
        guard let paragraph = text?.paragraph(paragraphSpec(), width: width, flow: flowShapes.map { $0.translated(CGPoint(x: -contentBox().minX, y: -contentBox().minY)) }) else { return nil }
        if paragraph.flowIncomplete { presenter?.session?.log("wrap-flow: text #\(id) is incomplete and uses ordinary layout") }
        cachedTextLayout = (width, paragraph)
        textLayoutValid = true
        text?.accepted(paragraph)
        return paragraph
    }

    // @ref LLP 1043.000 §3 D4 — invalidate this view, including cached layer ink.
    func applyFlow(_ wire: [[String: Any]]) {
        // Worker surfaces encode ordinary lines only. Clear their key before
        // changing eligibility, including when an exclusion is removed.
        dropTextRaster()
        let wasEmpty = flowShapes.isEmpty
        flowShapes = wire.compactMap(TextFlowShape.init)
        if wasEmpty != flowShapes.isEmpty { cachedTextSpec = nil }
        cachedTextLayout = nil
        #if os(macOS)
        needsDisplay = true
        layer?.setNeedsDisplay()
        if hasInlineLinkCursorRects { presenter?.noteInlineCursorRects(self) }
        #else
        setNeedsDisplay()
        layer.setNeedsDisplay()
        presenter?.noteOwedText(self)
        #endif
    }

    func invalidateText() {
        #if os(macOS)
        readerParagraph?.invalidatePaint()
        inlineAccessibility = nil
        #else
        if let presenter, presenter.applying { presenter.changedText.insert(id) }
        #endif
        cachedTextSpec = nil
        // Keep the previous accepted geometry alive through the next lookup.
        // A paint-only revision can reuse its ranges without breaking again.
        textLayoutValid = false
        // The old pixels stay up until the new ones replace them.
        textRasterKey = nil
        #if os(macOS)
        textRasterPending = false
        if hasInlineLinkCursorRects { presenter?.noteInlineCursorRects(self) }
        #else
        presenter?.requestTextPublication()
        #endif
    }

    /// CSS start/end resolve from direction, for paragraphs and native editors.
    var textAlignmentCode: Int {
        TextStyle.alignment(style)
    }
    /// The props a paragraph's spec reads (`paragraphSpec`): setting one
    /// invalidates what was laid out from the old value, whoever asked first.
    static let paragraphProps: Set<String> = ["text", "markup", "atoms", "atomFaces", "atomStyles", "href", "fitScale"]
    private func textNeedsTint() -> Bool {
        if let cached = cachedNeedsTint { return cached }
        let needed = style.values.contains(where: \.namesTint) || inlineText.contains(where: \.namesTint)
        cachedNeedsTint = needed
        return needed
    }

    private func currentTextSpecKey(night: Bool, contrast: Bool?, elevated: Bool, tint: PlatformColor?) -> TextSpecKey {
        #if os(macOS)
        let emphasized = inEmphasizedRow
        #else
        let emphasized = false
        #endif
        let effectiveContrast = contrast ?? SystemColor.highContrast
        let resolvedTint = tint.flatMap { SystemColor.channels("@tint", dark: night, contrast: effectiveContrast, elevated: elevated, tintColor: $0, fallback: nil) }
        return TextSpecKey(dark: night, contrast: effectiveContrast, elevated: elevated, emphasized: emphasized,
                           theme: ThemeRoles.generation, system: SystemColor.generation, tint: resolvedTint)
    }

    #if os(iOS) || os(tvOS)
    /// A paragraph whose spec was cached off-window may have joined a window
    /// with a different appearance (`traitCollectionDidChange` receives
    /// `previous == nil` on first mount).
    func refreshTextForAppearance() {
        guard isParagraph, let cachedKey = cachedTextSpecKey else { return }
        let tint = textNeedsTint() ? viewTint : nil
        let key = currentTextSpecKey(night: drawsDark, contrast: drawsHighContrast, elevated: drawsElevated, tint: tint)
        guard cachedKey != key else { return }
        invalidateText()
        setNeedsDisplay()
        presenter?.requestTextPublication()
    }
    #endif

    package func paragraphSpec() -> Spec {
        // An inline run is not in the view hierarchy — its paragraph owns it
        // and it was removed from any superview — so it has no appearance of
        // its own to read. It inherits the paragraph's, which is the one
        // actually on screen. @ref LLP 1034 D2
        let night = drawsDark, contrast = drawsHighContrast, elevated = drawsElevated
        // The view's own tint, read once, where anything here names it (LLP 1095 D8).
        let tint = textNeedsTint() ? viewTint : nil
        let specKey = currentTextSpecKey(night: night, contrast: contrast, elevated: elevated, tint: tint)
        if let spec = cachedTextSpec, cachedTextSpecKey == specKey { return spec }
        #if os(macOS)
        // In a table's selected row that AppKit draws emphasized, a role's ink is the selected item's (TableInkMac.swift).
        let outer = SystemColor.selectedItem
        SystemColor.selectedItem = inEmphasizedRow
        defer { SystemColor.selectedItem = outer }
        #endif
        var runs: [Run] = []
        let ink = textChannels("text_color", dark: night) ?? SystemColor.canvasTextChannels(dark: night, contrast: contrast)
        if props["markup"] == "markdown", let source = props["text"] {
            // Markdown source: the archive expands it into runs, the same
            // expansion the measurer used (LLP 1045 D3).
            // Every piece is in the node's ink, or a share of it: one kind.
            var base = textRun("")
            base.fixedInk = style["text_color"]?.fixesInk == true
            let atoms = MarkdownAtoms(kinds: props["atoms"] ?? "", faces: props["atomFaces"] ?? "", styles: props["atomStyles"] ?? "", dark: night, contrast: contrast ?? SystemColor.highContrast,
                                      rtl: style["direction"]?.string == "rtl")
            runs = MarkdownLink.installed?.expand(source, base: base, color: textChannels("text_color", dark: night),
                                                  boldText: text?.boldTextSteps(base.family) == true, atoms: atoms) ?? [textRun(source)]
            if cssVisibilityHidden { for i in runs.indices { runs[i].hidden = true } }
            // `currentcolor` in a shadow or stroke is each piece's own colour.
            let rows = RunPaintRows(style), own = channels("text_color", dark: night) ?? SystemColor.canvasTextChannels(dark: night, contrast: contrast)
            for i in runs.indices { (runs[i].shadow, runs[i].stroke) = rows.resolve(dark: night, contrast: contrast, elevated: elevated, tint: tint, color: runs[i].color ?? own) }
        } else if let value = props["text"] {
            runs.append(InlineText.run(value, style: style, href: props["href"] ?? "", dark: night, contrast: contrast, elevated: elevated, tint: tint))
        } else {
            runs = inlineText.filter(\.paints).map { $0.run(dark: night, contrast: contrast, elevated: elevated, tint: tint) }
            let decorates = inlineText.contains(where: { !$0.paints && !$0.lightRun.decoration.isEmpty })
            let backs = inlineText.contains(where: {
                guard !$0.paints else { return false }
                let run = $0.run(dark: night, contrast: contrast, elevated: elevated, tint: tint)
                return run.background != nil || run.border != nil
            })
            let byId = Dictionary(inlineText.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
            for (i, leaf) in inlineText.filter(\.paints).enumerated() {
                runs[i].opacity = leaf.opacityGroups(in: byId)
                runs[i].backgroundOpacity = runs[i].opacity
            }
            // An inline container's lines reach its descendants' text, as the
            // paragraph's own do below, whatever the box's own visibility:
            // a hidden run paints neither its glyphs nor their lines.
            if decorates {
                for (i, leaf) in inlineText.filter(\.paints).enumerated() {
                    var up = byId[leaf.parent]
                    while let run = up {
                        up = byId[run.parent]
                        guard !run.lightRun.decoration.isEmpty else { continue }
                        let paint = run.run(dark: night, contrast: contrast, elevated: elevated, tint: tint)
                        runs[i].propagate(paint.decoration, color: paint.color ?? ink)
                    }
                }
            }
            // A container's background and border surround its descendants' fragments (CSS).
            if backs {
                // A leaf's nearest box with either is its own; each box around
                // it with one paints under it, every box its own fragments,
                // corners and padding (`OuterBackground`).
                for (i, leaf) in inlineText.filter(\.paints).enumerated() {
                    var up = byId[leaf.parent]
                    while let run = up {
                        up = byId[run.parent]
                        let paint = run.run(dark: night, contrast: contrast, elevated: elevated, tint: tint)
                        guard !paint.hidden, paint.background != nil || paint.border != nil else { continue }
                        if runs[i].background == nil && runs[i].border == nil {
                            (runs[i].background, runs[i].border) = (paint.background, paint.border)
                            (runs[i].backgroundBox, runs[i].backgroundRadii) = (paint.backgroundBox, paint.backgroundRadii)
                            (runs[i].backgroundBefore, runs[i].backgroundAfter) = (paint.backgroundBefore, paint.backgroundAfter)
                            (runs[i].backgroundAbove, runs[i].backgroundBelow) = (paint.backgroundAbove, paint.backgroundBelow)
                            runs[i].backgroundOpacity = run.opacityGroups(in: byId)
                        } else if paint.backgroundBox != 0 {
                            runs[i].outerBackgrounds.append(OuterBackground(color: paint.background ?? [0, 0, 0, 0], box: paint.backgroundBox,
                                                                            radii: paint.backgroundRadii,
                                                                            before: paint.backgroundBefore, after: paint.backgroundAfter,
                                                                            above: paint.backgroundAbove, below: paint.backgroundBelow,
                                                                            border: paint.border, opacity: run.opacityGroups(in: byId)))
                        }
                    }
                }
            }
            // A box's identity is paint only where a box is rounded: square
            // backgrounds keep sharing what they share (TextPaint's keys).
            // So is one that reaches past its text (its padding), or stands in
            // another's, or beside a box's room, which no background covers
            // but its own boxes', or has a border, sliced at its ends.
            if !runs.contains(where: { $0.border != nil || $0.background != nil && ($0.backgroundRadii.contains { !$0.isZero } || $0.backgroundBefore != 0 || $0.backgroundAfter != 0
                                                                   || $0.backgroundAbove != 0 || $0.backgroundBelow != 0 || !$0.outerBackgrounds.isEmpty) })
                && !runs.contains(where: { $0.inlineStart != 0 || $0.inlineEnd != 0 }) {
                for i in runs.indices { runs[i].backgroundBox = 0; runs[i].backgroundRadii = []; runs[i].outerBackgrounds = [] }
            }
        }
        // The paragraph's own lines reach every run its children paint
        // (CSS Text Decoration 3 §2.1); its own text's run already has them.
        if props["text"] == nil || props["markup"] == "markdown", let lines = style["text_decoration_line"]?.string, !lines.isEmpty {
            for i in runs.indices { runs[i].propagate(lines, color: ink) }
        }
        var strut = InlineText.run("", style: style, href: props["href"] ?? "", dark: night,
                                   contrast: contrast, elevated: elevated, tint: tint)
        // So do the lines of the boxes it stands in, each in that box's colour.
        for (lines, color) in decoratingAncestors(dark: night) {
            for i in runs.indices { runs[i].propagate(lines, color: color ?? ink) }
            strut.propagate(lines, color: color ?? ink)
        }
        var spec = TextStyle.spec(runs: runs, style: style, props: props, strut: strut,
                                  color: ink,
                                  language: paragraphLanguage, flow: !flowShapes.isEmpty) { runs in
            guard props["markup"] == "markdown", let text else { return runs }
            return MarkdownLink.installed?.atomIcons(text, runs, node: self) ?? runs
        }
        spec.gatherShadows()
        cachedTextSpec = spec
        cachedTextSpecKey = specKey
        return spec
    }

    /// A shaped-text offset in the node's source text, and back (LLP 1053 G5).
    package func sourceOffset(_ shaped: Int) -> Int { paragraphSpec().source.source(shaped) }
    package func shapedOffset(_ source: Int) -> Int { paragraphSpec().source.collapsed(source) }
}

extension PlatformView {
    /// `subviews` less the held node boxes, unless this view is in a held
    /// subtree itself: a reader's descent (`NodeView.committed`).
    var committedSubviews: [PlatformView] {
        if (self as? NodeView)?.held == true { return subviews }
        return subviews.filter { ($0 as? NodeView)?.held != true }
    }
}
