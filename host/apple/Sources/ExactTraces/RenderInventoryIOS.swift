#if canImport(UIKit)
import ExactCore
import ExactKit
import QuartzCore
import UIKit

extension FrameSampler {
    /// What in `window` costs the render server work of its own each frame
    /// it composites it, read once, when a recording stops, so a frame shown
    /// late can be matched to what was on screen at its `offset`. Its counts
    /// and names are the scroll-feel recorder's render inventory's
    /// (`host/apple/feel/render.m`, LLP 1144 D6), which `bench/scroll-render`
    /// holds the two to:
    ///
    /// - `mounted`, the layers neither hidden nor transparent with their
    ///   ancestors, nor masked by an empty mask, which the render server
    ///   skips; `layers`, those whose bounds, clipped by their
    ///   `masksToBounds` ancestors and the window, are not empty; `bounds`,
    ///   those clipped bounds summed in device pixels.
    /// - `features`, the count and clipped pixels of the layers with each
    ///   feature that can need an offscreen pass: a mask, group opacity over
    ///   sublayers, a shadow without a `shadowPath`, a rounded corner that
    ///   clips sublayers, a filter or a compositing filter that blends,
    ///   rasterization, and a material, counted once as its
    ///   `UIVisualEffectView` and never by its own layers.
    /// - `private`, the backdrop layers (`CABackdropLayer`, which renders what
    ///   lies behind it first) and portal layers (another part of the tree
    ///   rendered again): private classes, told by name in a development
    ///   build only (LLP 1035.003), and `unavailable` elsewhere.
    ///
    /// The rows place each of those kinds, and a Metal layer (MapKit's map),
    /// which the GPU draws itself: one per kind, place and node, its layers'
    /// extent merged, or per kind and place when more than four nodes have it
    /// there. `content` rows are in the followed scroller's content
    /// coordinates, wherever they lie in it; `fixed` rows (bars, overlays) in
    /// the window's, those inside it. A list that builds its rows as they
    /// scroll in has only those near the viewport.
    static func renderInventory(in window: UIWindow, scroller: UIScrollView?) -> [String: Any] {
        var rows: [String: RenderRow] = [:], order: [String] = []
        var mounted = 0, layers = 0, bounds = 0.0
        var tally: [String: (count: Int, pixels: Double)] = [:]
        let content = scroller?.layer, root = window.layer, scale = Double(window.traitCollection.displayScale)
        func walk(_ layer: CALayer, node: String, inContent: Bool, clip: CGRect, opacity: Float, inMaterial: Bool) {
            // An animating layer's own presentation values, as the recorder reads them
            let read = layer.animationKeys()?.isEmpty == false ? layer.presentation() ?? layer : layer
            let shown = opacity * read.opacity
            guard !read.isHidden, shown > 0, layer.mask.map({ !$0.bounds.isEmpty }) ?? true else { return }
            mounted += 1
            let node = (layer.delegate as? NodeView).map { $0.props["testId"] ?? $0.props["id"].map { "#\($0)" } ?? "node \($0.id)" } ?? node
            let inContent = inContent || (content != nil && layer === content)
            let rect = read === layer ? layer.convert(layer.bounds, to: root) : read.convert(read.bounds, to: root.presentation() ?? root)
            let visible = rect.intersection(clip)
            let drawn = !visible.isNull && visible.width > 0 && visible.height > 0
            let effect = layer.delegate as? UIVisualEffectView, material = effect != nil && !inMaterial
            var kinds = privateKinds(layer)
            if material { kinds.append("material") } else if !inMaterial { kinds += renderCosts(read) }
            if drawn {
                let pixels = Double(visible.width * visible.height) * scale * scale
                layers += 1
                bounds += pixels
                for kind in kinds where kind != "metal" {
                    let held = tally[kind] ?? (0, 0)
                    tally[kind] = (held.count + 1, held.pixels + pixels)
                }
            }
            if !kinds.isEmpty {
                let space = inContent ? content! : root
                let frame = read === layer ? layer.convert(layer.bounds, to: space) : rect
                if inContent || frame.intersects(window.bounds) {
                    for kind in kinds {
                        let place = inContent ? "content" : "fixed", key = "\(kind) \(place) \(node)"
                        if var row = rows[key] {
                            row.top = min(row.top, frame.minY); row.bottom = max(row.bottom, frame.maxY); row.count += 1
                            rows[key] = row
                        } else {
                            rows[key] = RenderRow(kind: kind, place: place, node: node, top: frame.minY, bottom: frame.maxY, count: 1)
                            order.append(key)
                        }
                    }
                }
            }
            let inner = read.masksToBounds ? clip.intersection(rect) : clip
            // A material's own layers (its backdrop, tint and overlays) are the material; its content view is the app's
            let contentView = material ? effect?.contentView.layer : nil
            for sublayer in layer.sublayers ?? [] {
                walk(sublayer, node: node, inContent: inContent, clip: inner, opacity: shown,
                     inMaterial: inMaterial || (material && sublayer !== contentView))
            }
        }
        walk(root, node: "", inContent: false, clip: window.bounds, opacity: 1, inMaterial: false)
        let kept = collapsed(order.compactMap { rows[$0] }).prefix(renderRowsKept)
        func count(_ kind: String) -> [Double] { [Double(tally[kind]?.count ?? 0), (tally[kind]?.pixels ?? 0).rounded()] }
        var hidden: [String: Any] = [:]
        for (kind, cls) in [("backdrop", backdropClass), ("portal", portalClass)] { hidden[kind] = cls == nil ? "unavailable" : count(kind) }
        return ["mounted": mounted, "layers": layers, "bounds": bounds.rounded(),
                "features": Dictionary(uniqueKeysWithValues: renderFeatures.map { ($0, count($0)) }), "private": hidden,
                "rows": kept.map { [$0.kind, $0.place, $0.node, ($0.top * 10).rounded() / 10, (($0.bottom - $0.top) * 10).rounded() / 10, $0.count] as [Any] }]
    }

    struct RenderRow { let kind: String, place: String, node: String; var top: Double, bottom: Double, count: Int }

    /// `rows`, fixed then by top, a kind more than `renderNodesKept` nodes have
    /// in one place (a mask on each paragraph of a screen's text) as one
    /// row of their span and count.
    static func collapsed(_ rows: [RenderRow]) -> [RenderRow] {
        var grouped: [String: [RenderRow]] = [:]
        for row in rows { grouped["\(row.kind) \(row.place)", default: []].append(row) }
        let merged = grouped.values.flatMap { group -> [RenderRow] in
            guard group.count > renderNodesKept, let first = group.first else { return group }
            return [RenderRow(kind: first.kind, place: first.place, node: "\(group.count) nodes", top: group.map(\.top).min() ?? 0,
                              bottom: group.map(\.bottom).max() ?? 0, count: group.reduce(0) { $0 + $1.count })]
        }
        // The fixed rows first, which every frame shows, then the content's down the scroller
        let order = { (row: RenderRow) in (row.place == "fixed" ? 0 : 1, row.top, row.kind) }
        return merged.sorted { order($0) < order($1) }
    }

    static let renderRowsKept = 40
    /// The nodes a kind keeps rows of in one place before it is one row
    static let renderNodesKept = 4
    /// The features the inventory counts, in the recorder's order (render.m)
    static let renderFeatures = ["mask", "group", "shadow", "corner", "filter", "rasterize", "material"]

    /// The offscreen passes `layer` itself can need, and whether it is a Metal layer, outside any material.
    static func renderCosts(_ layer: CALayer) -> [String] {
        var kinds: [String] = []
        let sublayers = layer.sublayers?.isEmpty == false
        if layer is CAMetalLayer { kinds.append("metal") }
        if layer.mask != nil { kinds.append("mask") }
        if layer.opacity < 1, layer.allowsGroupOpacity, sublayers { kinds.append("group") }
        if layer.shadowOpacity > 0, layer.shadowPath == nil { kinds.append("shadow") }
        if layer.cornerRadius > 0, layer.masksToBounds, sublayers { kinds.append("corner") }
        // A compositing filter other than the normal blend mode (render.m's `blends`)
        let blends = layer.compositingFilter.map { ($0 as? String).map { $0 != "normalBlendMode" } ?? true } ?? false
        if layer.filters?.isEmpty == false || blends { kinds.append("filter") }
        if layer.shouldRasterize { kinds.append("rasterize") }
        return kinds
    }

    // Core Animation's backdrop and portal layers are private classes, told by
    // name in a development build only (LLP 1035.003)
    #if EXACT_INSPECT
    static let backdropClass: AnyClass? = NSClassFromString("CABackdropLayer")
    static let portalClass: AnyClass? = NSClassFromString("CAPortalLayer")
    #else
    static let backdropClass: AnyClass? = nil
    static let portalClass: AnyClass? = nil
    #endif

    /// Whether `layer` is a backdrop or a portal layer, where this build can tell
    static func privateKinds(_ layer: CALayer) -> [String] {
        var kinds: [String] = []
        if let backdropClass, layer.isKind(of: backdropClass) { kinds.append("backdrop") }
        if let portalClass, layer.isKind(of: portalClass) { kinds.append("portal") }
        return kinds
    }
}
#endif
