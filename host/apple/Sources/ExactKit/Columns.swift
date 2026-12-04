// @ref LLP 1093 D6–D8: multi-column layout on Apple. The kernel cuts each
// flow into columns and publishes every box at its column's place; a box
// that straddles columns arrives with its union frame and, in a `fragments`
// op, the pieces it was cut into. A paragraph is laid out once, at its own
// unfragmented width, and painted once per fragment, clipped to it and moved
// by its offset, so the lines each column shows are the ones the kernel cut
// there. Hits, selection and link offsets map a point through the fragment
// it lands in; a point in the union's gap is no hit. `column-rule` is drawn
// centred in each gap between two columns that both hold a box, in the
// content a scroll container scrolls.
import Foundation
import CoreGraphics
import CExact
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// A box's fragments and a container's columns, as the kernel last cut them.
package struct ColumnRecord: Equatable {
    package struct Fragment: Equatable {
        /// In the box's own (published, union) frame.
        var rect: CGRect
        package var lines: Range<Int>
        /// What moves a point of the unfragmented box into this fragment.
        package var dx: CGFloat
        package var dy: CGFloat
    }
    struct Column: Equatable {
        /// In the container's border box.
        var rect: CGRect
        var holds: Bool
    }
    package var fragments: [Fragment] = []
    var columns: [Column] = []

    init?(_ payload: [String: Any]) {
        func rows(_ key: String) -> [[CGFloat]] {
            (payload[key] as? [Any] ?? []).map { row in
                (row as? [Any] ?? []).map { CGFloat(($0 as? NSNumber)?.doubleValue ?? 0) }
            }
        }
        fragments = rows("fragments").filter { $0.count == 8 }.map {
            Fragment(rect: CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]),
                     lines: Int($0[4])..<max(Int($0[4]), Int($0[5])), dx: $0[6], dy: $0[7])
        }
        columns = rows("columns").filter { $0.count == 5 }.map {
            Column(rect: CGRect(x: $0[0], y: $0[1], width: $0[2], height: $0[3]), holds: $0[4] != 0)
        }
        if fragments.isEmpty && columns.isEmpty { return nil }
    }
}

extension NodeView {
    /// The `fragments` op: this box's fragments, or a container's columns.
    func applyColumns(_ payload: [String: Any]) {
        let record = ColumnRecord(payload)
        if record == columnRecord { return }
        dropTextRaster()
        columnRecord = record
        cachedTextLayout = nil
        layoutColumnRules()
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

    /// The paragraph's unfragmented box, including its anonymous item's
    /// placement and wrapping width (a multi-column `text` uses its column
    /// width). Points mapped by `paragraphPoint` are in this space.
    package func paragraphBox() -> CGRect {
        // The anonymous text item is placed by the kernel.
        let down = props["textOffset"].flatMap(Double.init).map { CGFloat($0) } ?? 0
        var box = contentBox()
        box.origin.y += down; box.size.height = max(0, box.height - down)
        let itemWidth = props["textWidth"].flatMap(Double.init).map { CGFloat($0) }
        box.origin.x += props["textLeft"].flatMap(Double.init).map { CGFloat($0) } ?? 0
        if let itemWidth { box.size.width = itemWidth }
        #if os(macOS)
        box.origin.y += gridDrop // where layout put it, below the drawn top (`PixelGridMac.swift`)
        #endif
        guard let record = columnRecord, let first = record.fragments.first else { return box }
        let width = itemWidth ?? (record.columns.isEmpty ? first.rect.width - (layoutBounds.width - box.width) : first.rect.width)
        return CGRect(x: box.minX, y: box.minY, width: max(0, width), height: 1e7)
    }

    /// Where `point`, in this view's space, lies in the unfragmented
    /// paragraph: inside a fragment, less its offset. `nil` in a union's gap.
    func paragraphPoint(_ point: CGPoint) -> CGPoint? {
        guard let frags = columnRecord?.fragments, !frags.isEmpty else { return point }
        guard let f = frags.first(where: { $0.rect.contains(point) }) else { return nil }
        return CGPoint(x: point.x - f.dx, y: point.y - f.dy)
    }

    /// `paragraphPoint` for a caret: a point in the union's gap goes to the
    /// nearest fragment's edge, constrained to its assigned lines, so a
    /// selection dragged across a gap keeps its focus.
    package func caretPoint(_ point: CGPoint) -> CGPoint {
        guard let frags = columnRecord?.fragments, !frags.isEmpty else { return point }
        func gap(_ r: CGRect) -> CGFloat { max(r.minX - point.x, 0, point.x - r.maxX) + max(r.minY - point.y, 0, point.y - r.maxY) }
        guard let f = frags.filter({ !isParagraph || !$0.lines.isEmpty }).min(by: { gap($0.rect) < gap($1.rect) }) else { return point }
        let p = CGPoint(x: min(max(point.x, f.rect.minX), f.rect.maxX - 0.5), y: min(max(point.y, f.rect.minY), f.rect.maxY - 0.5))
        var mapped = CGPoint(x: p.x - f.dx, y: p.y - f.dy)
        if isParagraph, let paragraph = paragraphLayout(), !f.lines.isEmpty {
            let box = paragraphBox()
            let lo = f.lines.lowerBound, hi = min(f.lines.upperBound, paragraph.lineBottoms.count)
            if lo < hi {
                let top = lo == 0 ? 0 : paragraph.lineBottoms[lo - 1]
                let bottom = paragraph.lineBottoms[hi - 1]
                mapped.y = min(max(mapped.y, box.minY + top), box.minY + bottom - 0.5)
            }
        }
        return mapped
    }

    /// Whether a point in this view's space hits a fragmented box: only
    /// inside a fragment, never in its union's gap (LLP 1093 D8).
    func fragmentHit(_ point: CGPoint) -> Bool {
        columnRecord?.fragments.isEmpty != false || paragraphPoint(point) != nil
    }

    #if os(macOS)
    /// Paint a paragraph once per fragment (or once, when it is whole).
    func drawParagraphFragments(_ ctx: CGContext, paragraph: Paragraph, spec: Spec, dirty: NSRect) {
        eachFragment(ctx) { box, at, lines in
            let dirty = dirty.offsetBy(dx: -at.x, dy: -at.y)
            drawParagraph(ctx, paragraph: paragraph, spec: spec, in: box, dirty: dirty, lines: lines)
            // Over the ink: the selection's fill, then its glyphs again in the selection's own colour.
            presenter?.selection.draw(self, paragraph: paragraph, spec: spec, in: ctx, dirty: dirty, lineRange: lines)
        }
    }
    #endif

    /// `body` once in the content box, or once per fragment: clipped to it,
    /// moved by its offset, with the unfragmented box and that offset (what a
    /// dirty rect in this view's space must be moved back by).
    func eachFragment(_ ctx: CGContext, _ body: (CGRect, CGPoint, Range<Int>?) -> Void) {
        guard let frags = columnRecord?.fragments, !frags.isEmpty else { return body(paragraphBox(), .zero, nil) }
        let box = paragraphBox()
        for f in frags {
            guard !f.lines.isEmpty else { continue }
            ctx.saveGState()
            ctx.clip(to: f.rect)
            ctx.translateBy(x: f.dx, y: f.dy)
            body(box, CGPoint(x: f.dx, y: f.dy), f.lines)
            ctx.restoreGState()
        }
    }

    /// Where the agent's `tap` aims, as `box` (the view's box as seen): a
    /// fragmented box's first fragment, never its union's middle, which may
    /// be a gap (LLP 1093 D12).
    func tapBox(_ box: CGRect) -> CGRect {
        guard let f = columnRecord?.fragments.first, bounds.width > 0 else { return box }
        let scale = box.width / bounds.width
        return CGRect(x: box.minX + f.rect.minX * scale, y: box.minY + f.rect.minY * scale,
                      width: f.rect.width * scale, height: f.rect.height * scale)
    }

    /// Takes the rule layer out of the layer that holds it.
    private func leaveColumnRulesHost() {
        guard let rules = columnRulesLayer else { return }
        (rules.superlayer?.delegate as? PaintView)?.paintUnderlay = nil
        rules.removeFromSuperlayer()
    }

    /// A multi-column container's `column-rule`: a layer under its children
    /// holding one rectangle per gap between two columns that both hold a
    /// box, as tall as the columns (D7). A rule wider than its gap moves no
    /// column. A scroll container's rules are in the view its scroller holds
    /// its children in, so they scroll with the columns and its port clips
    /// them ([CSS Multi-column Layout](https://drafts.csswg.org/css-multicol-1/#column-gaps-and-rules):
    /// "the rules need to scroll along with the columns"). The layer has no
    /// size and sits at the origin of its host layer's coordinates, so a
    /// rule's frame is in those coordinates even when a reach (LLP 1123 D13)
    /// moves the view's bounds.
    func layoutColumnRules() {
        // A rule is placed, never animated to its place.
        CATransaction.begin(); CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        let width = CGFloat(number("column_rule_width", 3))
        // Linux `column_rules` returns when the container does not paint.
        guard !cssVisibilityHidden, let columns = columnRecord?.columns, columns.count > 1, width > 0,
              style["column_rule_style"]?.string == "solid" else {
            leaveColumnRulesHost()
            columnRulesLayer = nil
            return
        }
        // A paragraph paints its own text, which its scroller does not move,
        // and a zoomable scroller places its one child apart from the rest of
        // its content (`ScrollZoom.swift`): their rules are in the node's own layer.
        let own = isParagraph || zoomRange != nil
        #if os(macOS)
        let view: NSView = own ? self : scroll?.documentView ?? self
        // A document out of a window has no layer until it asks for one.
        if view !== self, view.layer == nil { view.wantsLayer = true }
        guard let host = view.layer else { return }
        // The records are where the kernel puts the columns' boxes; AppKit
        // draws those boxes `kernelDocumentOrigin` from there
        // (`frameInScrollDocument`), and the rules go with them.
        let origin = scroll?.kernelDocumentOrigin ?? .zero
        #else
        let view: UIView = own ? self : scroll?.content ?? self
        let host = view.layer, origin = CGPoint.zero
        #endif
        let rules = columnRulesLayer ?? CALayer()
        if rules.superlayer !== host {
            leaveColumnRulesHost()
            rules.name = "exact-column-rules"
            rules.zPosition = 0
            host.insertSublayer(rules, at: 0)
            columnRulesLayer = rules
            // A scroller's children join that view at any time, at any rank:
            // their ranking keeps the rules under them all (`paintUnderlay`).
            if view !== self { view.paintUnderlay = rules }
        }
        let c = channels("column_rule_color") ?? channels("text_color") ?? [0, 0, 0, 255]
        rules.sublayers = zip(columns, columns.dropFirst()).compactMap { a, b in
            guard a.holds && b.holds else { return nil }
            // The gap's middle, whichever side the next column is on.
            let (left, right) = b.rect.minX >= a.rect.minX ? (a.rect.maxX, b.rect.minX) : (b.rect.maxX, a.rect.minX)
            let box = CGRect(x: (left + right - width) / 2 - origin.x, y: a.rect.minY - origin.y,
                             width: width, height: max(a.rect.height, b.rect.height))
            let rule = CALayer()
            #if os(macOS)
            // The view says which way its layer's y runs, in a window's layer tree or not.
            // `contentsAreFlipped()` counts the layer's flipped ancestors, and out of the tree it has none.
            rule.frame = view.convertToLayer(box)
            #else
            rule.frame = box
            #endif
            rule.backgroundColor = TextEngine.color(c).cgColor
            return rule
        }
    }
}
