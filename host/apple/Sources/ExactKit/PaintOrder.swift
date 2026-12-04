// LLP 1083.000 D4: tree order stays in subviews; Core Animation gets only
// the dense sibling rank. Every layer standing for a node takes this value.
#if os(macOS)
import AppKit
package typealias PaintView = NSView
#else
import UIKit
package typealias PaintView = UIView
#endif

private var paintRanksKey: UInt8 = 0
private var paintForegroundKey: UInt8 = 0
private var paintUnderlayKey: UInt8 = 0
private final class DensePaintRanks {
    var positions: [Int64: CGFloat] = [0: 0]
    /// The highest depth a child was placed at.
    var top: CGFloat = 0
    /// The one child's layer, left at depth 0 though its rank's is above it (`alone`)
    weak var alone: CALayer?
    static func existing(_ parent: PaintView) -> DensePaintRanks? {
        objc_getAssociatedObject(parent, &paintRanksKey) as? DensePaintRanks
    }
    static func of(_ parent: PaintView) -> DensePaintRanks {
        if let ranks = existing(parent) { return ranks }
        let ranks = DensePaintRanks()
        objc_setAssociatedObject(parent, &paintRanksKey, ranks, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        return ranks
    }
}

/// All callers run on the UI thread. Nested presenter applies share the
/// transaction; a standalone lift/ghost change is its own transaction.
package enum PaintOrder {
    private static var depth = 0
    private static var dirty: [ObjectIdentifier: PaintView] = [:]

    static func begin() { depth += 1 }
    static func end() {
        precondition(depth > 0)
        depth -= 1
        guard depth == 0 else { return }
        flush()
    }
    /// A capture within an open batch must see every rank written so far.
    static func flush() {
        guard !dirty.isEmpty else { return }
        let parents = dirty.values
        dirty = [:]
        for parent in parents { NodeView.rankChildren(of: parent) }
    }
    package static func changed(_ parent: PaintView) {
        if depth > 0 { dirty[ObjectIdentifier(parent)] = parent }
        else { NodeView.rankChildren(of: parent) }
    }
}

extension NodeView {
    package var paintRank: Int64 {
        if paintLifted { return 4_294_967_294 }
        // A ghost keeps its rank, but one at rank 0 paints at ½ (the encoded 1), as the web's absolute ghost does.
        // So does a ghost's parent at rank 0 while the ghost lives, since the parent stacks (LLP 1083.000 D4).
        return (paintGhost || paintGhosts > 0) && rank == 0 ? 1 : rank
    }

    var paintZPosition: CGFloat {
        #if os(macOS)
        return layer?.zPosition ?? 0
        #else
        return layer.zPosition
        #endif
    }

    func setRank(_ value: Int64) {
        guard rank != value else { return }
        rank = value
        refreshPaintOrder()
    }

    package func setLifted(_ value: Bool) {
        guard paintLifted != value else { return }
        paintLifted = value
        refreshPaintOrder()
    }

    func setGhost(_ value: Bool) {
        guard paintGhost != value else { return }
        PaintOrder.begin()
        defer { PaintOrder.end() }
        paintGhost = value
        if value {
            var parent = superview
            #if os(iOS) || os(tvOS)
            // A lifted node's parent stacks while its ghost lives, as any parent does (LLP 1083.000 D4)
            if let lifted = presenter?.navigation.lifted?.parent(of: self) { parent = lifted }
            #endif
            while let view = parent, !(view is NodeView) { parent = view.superview }
            ghostParent = parent as? NodeView
            ghostParent?.paintGhosts += 1
        } else {
            ghostParent?.paintGhosts -= 1
        }
        ghostParent?.refreshPaintOrder()
        if !value { ghostParent = nil }
        refreshPaintOrder()
    }

    /// Called after a mount, removal or change of native content holder.
    func paintOrderMoved() {
        let old = paintParent
        paintParent = superview
        if old !== superview, let old { PaintOrder.changed(old) }
        refreshPaintOrder()
        #if os(macOS)
        followShadowStand() // a backdrop's shadow moves, or leaves, with it
        #endif
    }

    private func refreshPaintOrder() {
        if let parent = superview {
            PaintOrder.changed(parent)
            // A flight's clip stands in for its view among the flights.
            if parent is FlightClip, let layer = parent.superview { PaintOrder.changed(layer) }
        }
        else { setPaintPosition(0) }
    }

    fileprivate static func rankChildren(of parent: PaintView) {
        let all = parent.subviews
        if DensePaintRanks.existing(parent) == nil {
            var allZero = true
            var needsReset = false
            #if !os(macOS)
            let shadowActive = Shadow.active != nil
            #endif
            for child in all {
                guard child is NodeView || child is FlightClip || child.paintForeground else { continue }
                if child.siblingPaintRank != 0 { allZero = false; break }
                let probe = child as? ZeroRankProbe
                if probe?.zeroRankBlocked == true { allZero = false; break }
                #if os(macOS)
                if (child.layer?.zPosition ?? 0) != 0 || probe?.zeroRankNeedsReset == true { needsReset = true }
                #else
                if shadowActive || child.layer.zPosition != 0 || probe?.zeroRankNeedsReset == true { needsReset = true }
                #endif
            }
            if allZero {
                if needsReset {
                    CATransaction.begin(); CATransaction.setDisableActions(true)
                    for child in all where child is NodeView || child is FlightClip || child.paintForeground {
                        child.setPaintPosition(0)
                    }
                    CATransaction.commit()
                }
                #if os(iOS) || os(tvOS)
                if parent.scrollHolder != nil || parent is PresentationMount { parent.keepPlatformViewsOver() }
                #endif
                return
            }
        }
        // Dense depth is an ordering key, never an animated property. This
        // also prevents cached canvas mirrors interpolating from the old order.
        CATransaction.begin(); CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        let children = all.filter { $0 is NodeView || $0 is FlightClip || $0.paintForeground }
        // Zero is the origin even when no child has rank zero. Native
        // decoration/content layers remain there as well.
        let distinct = Set(children.map(\.siblingPaintRank)).union([0])
        // Most parents' children are all at the origin: they get no table
        // (an object, a dictionary and an associated object each) until one is not.
        let dense = distinct == [0] ? DensePaintRanks.existing(parent) : DensePaintRanks.of(parent)
        if let dense, distinct != Set(dense.positions.keys) {
            let ranks = distinct.sorted()
            let zero = ranks.firstIndex(of: 0)!
            dense.positions = Dictionary(uniqueKeysWithValues: ranks.enumerated().map { ($0.element, CGFloat($0.offset - zero) * 0.001) })
        }
        let position = { (rank: Int64) -> CGFloat? in
            guard let dense else { return rank == 0 ? 0 : nil }
            return dense.positions[rank]
        }
        // A document-plane view (a navigation container) takes rank ½ (the
        // encoded 1: positioned or stacking, `z-index` auto or 0), as the
        // positioned route holders it stands for: among equals its subview
        // place — the routes' place in the tree (`placeOwner`) — orders it,
        // as CSS paints positioned siblings in tree order.
        #if os(macOS)
        let depths = children.map { position($0.siblingPaintRank)! }
        #else
        // A child beside the routes can clear the native navigation view, whose box extends beyond them.
        // Its peers at the navigation rank already in front of that view share the top of the same step.
        // Tab panels that the native view represents stay on its plane. Equal authored ranks paint in subview order.
        let plane = position(1)
        let lowest = plane == nil ? nil : children.lazy.compactMap { child -> CGFloat? in
            guard (child as? NodeView)?.navigationPaint == .besideRoutes, child.siblingPaintRank <= 1 else { return nil }
            return position(child.siblingPaintRank)
        }.min()
        var pastNavigation = false
        // Each child's place, and the sibling a control bar is lifted over.
        let placed = children.map { (child: PaintView) -> (depth: CGFloat, over: NodeView?) in
            let rank = child.siblingPaintRank
            let own = position(rank)!
            let node = child as? NodeView
            if let plane, let lowest, own <= plane {
                if rank == 1 && child.paintForeground {
                    pastNavigation = true
                } else if node?.navigationPaint == .besideRoutes || (pastNavigation && rank == 1 && node?.navigationPaint != .represented) {
                    return (plane + 0.0001 + 0.0008 * (plane > lowest ? (own - lowest) / (plane - lowest) : 1), node?.bandOver)
                }
            }
            return (own, node?.bandOver)
        }
        var depths = placed.map(\.depth)
        // A control bar (LLP 1131 D3) goes just over its sibling that holds its scroller, as that sibling is
        // placed: a third of the way to the next place above, the origin's included, where native layers stay
        // (or of a step past the last place). The sibling's equals after it in the tree painted over it and
        // stay over the bar, at two thirds, a bar among them included: it is over its sibling already and
        // keeps its tree order. A bar ranked higher stays there. Bars lifted over one sibling share a place
        // and keep their tree order. A sibling no longer among these children lifts nothing.
        var lifts: [Int: [Int]] = [:]
        for (i, lift) in placed.enumerated() {
            guard let over = lift.over, let j = children.firstIndex(where: { $0 === over }) else { continue }
            lifts[j, default: []].append(i)
        }
        for (j, bars) in lifts.sorted(by: { $0.key < $1.key }) {
            let under = depths[j]
            let step = (((depths + [0]).filter { $0 > under }.min() ?? under + 0.001) - under) / 3
            let lifted = bars.filter { depths[$0] < under || depths[$0] == under && $0 < j }
            for k in depths.indices where k > j && depths[k] == under { depths[k] = under + 2 * step }
            for i in lifted { depths[i] = under + step }
        }
        // Leave a container's only sublayer at the origin when its rank would raise it: no sibling is there for a
        // depth to order, and a layer at another depth costs the render server more for its whole subtree
        // (LLP 1083.000 D4)
        let alone = depths.count == 1 && depths[0] > 0 && alone(children[0], in: parent)
        if alone { depths = [0] }
        dense?.alone = alone ? children[0].layer : nil
        #endif
        var top: CGFloat = 0
        for (child, z) in zip(children, depths) {
            child.setPaintPosition(z)
            top = max(top, z)
        }
        dense?.top = top
        if let under = parent.paintUnderlay {
            let z = min(0, depths.min() ?? 0) - 0.001
            if under.zPosition != z { under.zPosition = z }
        }
        #if os(iOS) || os(tvOS)
        if parent.scrollHolder != nil || parent is PresentationMount { parent.keepPlatformViewsOver() }
        #endif
    }

    #if os(iOS) || os(tvOS)
    /// Whether `child` may stand at depth 0 in `parent`: a container of Exact's, which gives it its rank's depth back
    /// once that no longer holds (`settleAlone`), where it is the only sublayer.
    private static func alone(_ child: PaintView, in parent: PaintView) -> Bool {
        (parent is NodeView || parent is PlainView) && parent.holdsAlone(child.layer)
    }
    #endif

    /// Live children may reorder around an exit, but the ghost keeps its
    /// existing slot rather than being moved to the end of the native tree.
    /// Its slot is among the nodes: a view of the host's own in the same
    /// parent (the Mac's table under a list's rows) is no sibling of theirs.
    static func keepingGhosts(_ children: [NodeView], in parent: PaintView) -> [NodeView] {
        var result = children
        for (index, node) in NodeView.structural(parent.subviews).enumerated() where node.paintGhost {
            result.insert(node, at: min(index, result.count))
        }
        return result
    }

    /// Front to back, stable among equals. The ordinary equal-depth case
    /// needs only one linear check, and no invalidation cache.
    /// Whether some of `views` stand at another `zPosition` than the first, so paint order is not theirs.
    static func depthsDiffer(_ views: [PaintView]) -> Bool {
        guard let first = views.first else { return false }
        #if os(macOS)
        let depth = first.layer?.zPosition ?? 0
        return views.contains { ($0.layer?.zPosition ?? 0) != depth }
        #else
        return views.contains { $0.layer.zPosition != first.layer.zPosition }
        #endif
    }
    package static func hitOrder(_ views: [PaintView]) -> [PaintView] {
        func z(_ view: PaintView) -> CGFloat {
            #if os(macOS)
            return view.layer?.zPosition ?? 0
            #else
            return view.layer.zPosition
            #endif
        }
        guard let first = views.first else { return [] }
        let depth = z(first)
        guard views.contains(where: { z($0) != depth }) else { return views.reversed() }
        return views.enumerated().sorted {
            let a = z($0.element), b = z($1.element)
            return a != b ? a > b : $0.offset > $1.offset
        }.map(\.element)
    }
}

extension PaintView {
    #if os(iOS) || os(tvOS)
    /// Gives the child its last ranking left at depth 0 its rank's depth back once it is no longer alone. A view
    /// joins through `didAddSubview`, a box layer as the node displays, and any sublayer marks the layer for layout,
    /// which comes before the next update (CALayer.h `setNeedsLayout`); layout boxes rank the children again as they
    /// come (`layoutHits`); a reader that orders sublayers before then reads them settled (`settledSublayers`).
    func settleAlone() {
        if let child = DensePaintRanks.existing(self)?.alone, !holdsAlone(child) { NodeView.rankChildren(of: self) }
    }

    /// Whether `child` is the only sublayer, with no layout box to tie with it for a touch at depth 0
    fileprivate func holdsAlone(_ child: CALayer) -> Bool {
        guard let sublayers = layer.sublayers, sublayers.count == 1, sublayers[0] === child else { return false }
        return LayoutHits.at(self) == nil
    }
    #endif

    /// A layer of this container's own that lies under every child, a negatively ranked one included, as
    /// column rules lie just above their container's border (`layoutColumnRules`). It joins a step under
    /// the origin, where the children of a container with no table of ranks all are: their ranking places
    /// nothing (`rankChildren`). A ranking that places the children puts it a step under the lowest of them.
    var paintUnderlay: CALayer? {
        get { objc_getAssociatedObject(self, &paintUnderlayKey) as? CALayer }
        set {
            objc_setAssociatedObject(self, &paintUnderlayKey, newValue, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
            guard let newValue else { return }
            newValue.zPosition = -0.001
            PaintOrder.changed(self)
        }
    }

    fileprivate var paintForeground: Bool { paintPlane != nil }
    private var paintPlane: Int64? { objc_getAssociatedObject(self, &paintForegroundKey) as? Int64 }
    /// A flight's clip ranks as the view it holds (LLP 1013.000 D4.4).
    fileprivate var siblingPaintRank: Int64 { paintPlane ?? (self as? NodeView)?.paintRank ?? (self as? FlightClip)?.subviews.lazy.compactMap { ($0 as? NodeView)?.paintRank }.first ?? 0 }

    /// A native view among authored siblings. A top-layer popover or a
    /// transition snapshot sits above every ranked sibling. A native
    /// navigation container takes rank ½ (positioned or stacking, `z-index`
    /// auto or 0), the rank of the positioned route holders it stands for:
    /// over in-flow siblings, under an authored overlay with a positive
    /// `z-index` (Signal Clone's call screen and menus hid under it), and
    /// among equals where its subview place puts it — the routes' place in
    /// the root's children — so a later positioned sibling, a root sheet
    /// with no `z-index`, paints and takes touches over it, as on the web
    /// (chat2 diary; LLP 1083.000 D4, the kernel's `paint_order::rank`).
    package func setPaintForeground(_ on: Bool = true, aboveAuthored: Bool = true) {
        #if os(macOS)
        if on { wantsLayer = true }
        #endif
        setPaintPlane(on ? (aboveAuthored ? Int64.max : 1) : nil)
    }

    /// A native view under every authored sibling, those with a negative
    /// `z-index` included, as a box's extension lies under its children
    /// (LLP 1123 D13).
    package func setPaintBehind() { setPaintPlane(Int64.min) }

    private func setPaintPlane(_ plane: Int64?) {
        objc_setAssociatedObject(self, &paintForegroundKey, plane, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        // A view leaving the plane leaves the ranking too: back to the origin.
        if plane == nil, !(self is NodeView) { setPaintPosition(0) }
        if let superview { PaintOrder.changed(superview) }
        else { setPaintPosition(0) }
    }

    /// The one writer of a node's effective depth, including its stand-ins.
    func setPaintPosition(_ value: CGFloat) {
        #if os(macOS)
        if layer?.zPosition != value { layer?.zPosition = value }
        #else
        if layer.zPosition != value { layer.zPosition = value }
        Shadow.active?.rank(layer, value)
        #endif
        if let picture = (self as? NodeView)?.boxFilter?.picture {
            if picture.zPosition != value { picture.zPosition = value }
            #if os(iOS) || os(tvOS)
            Shadow.active?.rank(picture, value)
            #endif
        }
        #if os(macOS)
        if let stand = (self as? NodeView)?.shadowStand, stand.zPosition != value { stand.zPosition = value }
        #endif
    }
}

extension CALayer {
    /// The sublayers, for a reader that orders them by `zPosition` as Core Animation does: on iOS a node's child
    /// that stood alone at depth 0 has its depth back first (`settleAlone`)
    var settledSublayers: [CALayer]? {
        #if os(iOS) || os(tvOS)
        (delegate as? UIView)?.settleAlone()
        #endif
        return sublayers
    }
}

#if os(macOS)
extension NSView {
    /// AppKit already walked the successful branch. Reuse that result and
    /// try only branches painting above it, including negative z.
    func raisedHit(_ hit: NSView?, _ point: NSPoint) -> NSView? {
        guard let hit, hit !== self, !isHidden else { return hit }
        // Siblings at one depth paint in AppKit's order, whose own walk already asked each one above
        // the hit, topmost first.
        guard NodeView.depthsDiffer(subviews) else { return hit }
        var branch = hit
        while let parent = branch.superview, parent !== self { branch = parent }
        guard branch.superview === self else { return hit }
        let local = convert(point, from: superview)
        for view in NodeView.hitOrder(subviews) {
            if view === branch { return hit }
            if let found = view.hitTest(local) { return found }
        }
        return hit
    }
}
#endif

#if os(iOS) || os(tvOS)
extension UIView {
    /// UIKit adds views of its own after the nodes they draw over, at
    /// depth 0: a scroller's edge effect (iOS 26), and, in a scroller or a
    /// route's `PresentationMount`, the highlight a pull-down grows its invoker
    /// from (`LiftTarget.standing`), while UIKit hides the invoker itself; a
    /// context menu's `LiftStage` joins the mount the same way. A child
    /// ranked above 0 (a positioned route, one holding a native button, a
    /// `position: relative` card, a `z-index`) would paint over them: the
    /// effect would run sharp under the bar and the node would show blank.
    /// So each view of UIKit's after the last ranked child goes to the top
    /// child's depth, where its later place puts it over them. One with a
    /// depth of its own (the indicators' 1000, a view sent behind) keeps it.
    /// After a ranking, after UIKit's layout, which adds and moves its views,
    /// and as a mount gains one. Skip the session viewport, whose children
    /// include native presentations. A route viewport holds only its document
    /// and keeps UIKit's effects above it.
    func keepPlatformViewsOver() {
        if let viewport = self as? Viewport, viewport.documentNode == nil { return }
        guard let top = DensePaintRanks.existing(self)?.top, top > 0 else { return }
        for view in subviews.reversed() {
            if view is NodeView || view is FlightClip || view.paintForeground { return }
            let z = view.layer.zPosition
            if z >= 0, z < top { view.layer.zPosition = top }
        }
    }
}

/// A leaf has no UIView, but it still occludes siblings for input. Runs
/// retain each border box: the gaps between their shapes remain hittable.
final class FlatHit {
    weak var owner: NodeView?
    let frames: [CGRect]
    init(owner: NodeView, frames: [CGRect]) { self.owner = owner; self.frames = frames }
}
private var flatHitKey: UInt8 = 0
extension CALayer {
    var flatHit: FlatHit? {
        get { objc_getAssociatedObject(self, &flatHitKey) as? FlatHit }
        set { objc_setAssociatedObject(self, &flatHitKey, newValue, .OBJC_ASSOCIATION_RETAIN_NONATOMIC) }
    }
}

extension NodeView {
    /// The same front-to-back order, with flat layers in their actual tree
    /// slots. Decoration layers never become input targets.
    static func hitChildren(in holder: UIView, at point: CGPoint, with event: UIEvent?,
                            visit: ((UIView) -> UIView?)? = nil, captureLayoutHit: ((LayoutHit) -> Void)? = nil) -> UIView? {
        let views = holder.subviews
        func hit(_ view: UIView) -> UIView? {
            if let visit { return visit(view) }
            return view.hitTest(holder.convert(point, to: view), with: event)
        }
        let layers = holder.layer.settledSublayers ?? []
        let layoutHits = LayoutHits.at(holder)
        guard layoutHits != nil || layers.contains(where: { $0.flatHit != nil }) else {
            for view in hitOrder(views) { if let found = hit(view) { return found } }
            return nil
        }
        let byLayer = Dictionary(uniqueKeysWithValues: views.map { (ObjectIdentifier($0.layer), $0) })
        func hitLayer(_ layer: CALayer) -> UIView? {
            if let view = byLayer[ObjectIdentifier(layer)] { return hit(view) }
            if !layer.isHidden, let flat = layer.flatHit, let owner = flat.owner,
               !owner.inert, owner.style["pointer_events"]?.string != "none",
               flat.frames.contains(where: { $0.contains(point) }) { return owner }
            return nil
        }
        if let boxes = layoutHits { return boxes.hit(in: holder, at: point, layers: layers, visit: hitLayer, capture: captureLayoutHit) }
        let depth = layers.first?.zPosition ?? 0
        let ordered: [CALayer]
        if layers.allSatisfy({ $0.zPosition == depth }) { ordered = layers.reversed() }
        else {
            ordered = layers.enumerated().sorted {
                $0.element.zPosition != $1.element.zPosition ? $0.element.zPosition > $1.element.zPosition : $0.offset > $1.offset
            }.map(\.element)
        }
        for layer in ordered {
            if let found = hitLayer(layer) { return found }
        }
        return nil
    }
}
#endif

private protocol ZeroRankProbe: AnyObject {
    var zeroRankBlocked: Bool { get }
    var zeroRankNeedsReset: Bool { get }
}

extension NodeView: ZeroRankProbe {
    fileprivate var zeroRankBlocked: Bool {
        #if os(macOS)
        return false
        #else
        return bandOver != nil
        #endif
    }
    fileprivate var zeroRankNeedsReset: Bool {
        #if os(macOS)
        return boxFilter?.picture != nil || shadowStand != nil
        #else
        return boxFilter?.picture != nil
        #endif
    }
}
