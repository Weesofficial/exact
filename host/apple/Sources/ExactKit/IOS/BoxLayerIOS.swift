// A node's box on UIKit is its layer's properties where Core Animation can
// say it — the background, one corner radius over a mask of corners, one
// border — and a node with nothing else to paint keeps no bitmap. UIKit gives
// every view whose class overrides `draw(_:)` a backing store of its bounds
// times the scale squared, painted or not: a collection's spacer asked for
// gigabytes, and each card of a list carried its own. What Core Animation
// cannot say still draws, through `draw(_:)` as before: borders that differ
// by side, a paragraph without a raster, a
// capture's picture. (The macOS host's `wantsUpdateLayer` split.) An image's
// pixels are a sublayer's contents where its clip is no radius, or one radius
// over a content box that is the whole box: no bitmap of the view's size is painted
// on the main thread for auto or crisp-edges. Pixelated images keep integer
// enlarged tiles for the final composited scale (`PixelatedImage.swift`).
#if os(iOS) || os(tvOS)
import UIKit

/// Every node view's layer. `display` decides whether UIKit allocates a
/// backing store and calls `draw(_:)` at all.
extension CALayer {
    /// The mask its box asks for: a node's own (`NodeLayer.ownMask`), not
    /// the empty one that hides a placed canvas child.
    var boxMask: CALayer? { (self as? NodeLayer).map(\.ownMask) ?? mask }
    /// Its opacity as it shows on screen: 0 for a placed canvas child, which
    /// its surface draws and UIKit does not, as alpha 0 once said.
    package var shownOpacity: Float { (self as? NodeLayer)?.drawnElsewhere == true ? 0 : opacity }
}

final class NodeLayer: CALayer {
    /// A canvas child its surface places and draws (LLP 1014 D5): Core
    /// Animation draws nothing of it, its descendants and shadow included,
    /// through an empty mask, and its opacity stays 1. Below a view at alpha
    /// 0 UIKit stops applying its accessibility rules (the snapshot XCUITest
    /// reads lists a leaf that is no element) and VoiceOver goes no deeper
    /// than one that is not an element, so neither alpha 0 hides it nor an
    /// author's `opacity: 0` (or a fade reaching it) may put it there. The
    /// mask and opacity its writers ask for (`applyBoxMask`, its border's
    /// clip, a filter's hide; the author's opacity, a press, a fade) are kept
    /// aside, `ownMask` and `ownOpacity`, and are back when it is no longer
    /// placed. The surface composites the child as captured, at opacity 1.
    var drawnElsewhere = false {
        didSet {
            guard drawnElsewhere != oldValue else { return }
            super.mask = drawnElsewhere ? CALayer() : keptMask
            super.opacity = drawnElsewhere ? 1 : keptOpacity
        }
    }
    private var keptMask: CALayer?
    private var keptOpacity: Float = 1
    /// The mask its writers asked for, whether or not it is drawn elsewhere.
    var ownMask: CALayer? { drawnElsewhere ? keptMask : super.mask }
    /// The opacity its writers asked for.
    var ownOpacity: Float { drawnElsewhere ? keptOpacity : super.opacity }
    override var mask: CALayer? {
        get { super.mask }
        set { keptMask = newValue; if !drawnElsewhere { super.mask = newValue } }
    }
    override var opacity: Float {
        get { super.opacity }
        set {
            let was = keptOpacity
            keptOpacity = newValue
            if !drawnElsewhere { super.opacity = newValue }
            if !passingWrites, (was < 0.01) != (newValue < 0.01) { (delegate as? NodeView)?.transparencyChanged() }
        }
    }
    private var passingWrites = false
    /// `body`'s writes to the layer's opacity as passing ones, put back by
    /// the time it returns (a filter's raise to 1): none asks
    /// its canvas to list its children again, as an author's change does
    /// (`transparencyChanged`), which would capture again, and again.
    func passing(_ body: () -> Void) {
        let was = passingWrites
        passingWrites = true
        body()
        passingWrites = was
    }
    /// `body` with the layer as its writers asked for it: a render of the
    /// child itself (its capture, its filter's input), not of the screen.
    func asAsked(_ body: () -> Void) {
        guard drawnElsewhere else { body(); return }
        drawnElsewhere = false
        body()
        drawnElsewhere = true
    }
    /// How many times `display()` has drawn the backing store. Core Animation
    /// redraws a store in place, keeping its object, so `Shadow` tells a
    /// redraw by this count.
    var displayGeneration: UInt64 = 0
    override func display() {
        guard let node = delegate as? NodeView else { super.display(); displayGeneration &+= 1; return }
        node.applyBoxLayer()
        node.applyImageLayer()
        node.applyGradientLayer()
        node.applyBoxMask()
        // What allows an extension can change with no new outsets, as an image drawn into the box's own backing store
        // arrives (LLP 1123 D13)
        node.applyExtension()
        if node.drawsPaint { super.display(); displayGeneration &+= 1; return }
        contents = nil
        node.drewFallbackText = false
        if node.isParagraph {
            // Text's pixels are the raster layer's; this one keeps none, and
            // the Numerals capability, which drew it on one line, lets go.
            if node.hasContentTransition { NumeralLink.installed?.hide(node) }
            node.presenter?.textRasters.ensure(node, urgent: node.presenter?.textIsVisible(node) == true)
            if node.textRasterFailed { super.display(); displayGeneration &+= 1; return }
        }
        node.repaintThrough()
        if node.presenter?.views[node.id] === node { node.firstDraw?.drawn() }
    }
}

/// A layer for part of a node's box (an image's fitted rectangle, a
/// paragraph's text): its place changes in the animation context of the view
/// it is in, as a subview's frame would, by that view's own
/// `action(for:forKey:)`; nothing else of it animates.
open class BoxPartLayer: CALayer {
    override open func action(forKey event: String) -> CAAction? {
        guard ["bounds", "position"].contains(event) else { return NSNull() }
        var ancestor = superlayer
        while let layer = ancestor {
            if let view = layer.delegate as? UIView { return view.action(for: self, forKey: event) ?? NSNull() }
            ancestor = layer.superlayer
        }
        return NSNull()
    }
}

private final class NodeImageLayer: BoxPartLayer {}

extension NodeView {
    /// Paint only `draw(_:)` makes: a box Core Animation cannot say, an
    /// image's pixels no sublayer shows, a capture's picture, a paragraph
    /// with no raster.
    var drawsPaint: Bool {
        if boxDrawn || (kind == "image" && symbolView == nil && raster != nil && imageLayer == nil) { return true }
        if Capture.capturing && (kind == "canvas" || Capture.web[id] != nil) { return true }
        return isParagraph && !canRasterText
    }

    /// The whole fitted bitmap sits inside a clip layer. UIKit animates both
    /// rectangles together, preserving the natural aspect even when decoding
    /// rounded the bitmap’s pixel dimensions. The clip carries a radius only
    /// when it is the whole content and border box, or no corner is rounded.
    ///
    /// A `-exact-tint-color` draws (LLP 1011 §4): a mask layer would say it, but a
    /// canvas's capture (`render(in:)`) drops masks and would show the tint's
    /// whole rectangle, so the template is `draw(_:)`'s, from the same pixels.
    package func applyImageLayer() {
        if ImageLink.pixelated?.apply(self) == true { return }
        if ImageLink.pixelated?.owns(imageLayer) == true { imageLayer?.removeFromSuperlayer(); imageLayer = nil }
        guard !cssVisibilityHidden, style["image_rendering"]?.string != "pixelated", kind == "image", symbolView == nil, style["tint_color"] == nil, let bitmap = raster?.image ?? flightLook?.stand?.image else {
            imageLayer?.removeFromSuperlayer(); imageLayer = nil; return
        }
        if let look = flightLook {
            guard let crop = RasterGeometry.crop(look.image, to: look.contentClip ?? bounds, flipped: true) else {
                imageLayer?.removeFromSuperlayer(); imageLayer = nil; return
            }
            CATransaction.begin(); CATransaction.setDisableActions(true)
            defer { CATransaction.commit() }
            let l = imageLayer ?? NodeImageLayer()
            if l.superlayer !== pictureHost { imageLayer = l; insertBoxSublayer(l) }
            l.sublayers?.forEach { $0.removeFromSuperlayer() }
            l.frame = crop.shown
            l.contentsRect = crop.unit
            l.contentsGravity = .resize
            let frame = ImageLink.animated?.frame(for: self) ?? bitmap.image
            if (l.contents as AnyObject?) !== frame { l.contents = frame }
            RasterGeometry.filter(l, rendering: style["image_rendering"]?.string)
            l.applyDynamicRange(hdr: bitmap.isHDR, headroom: bitmap.headroom, limit: style["dynamic_range_limit"]?.string)
            l.cornerRadius = 0
            l.masksToBounds = false
            return
        }
        let content = contentBox()
        let fit = style["object_fit"]?.string ?? "fill"
        let rect = RasterGeometry.rect(natural: bitmap.naturalSize, content: content, fit: fit, position: style["object_position"]?.array)
        let pixels = ImageLink.animated?.frame(for: self) ?? bitmap.image
        let shown = rect.intersection(content)
        let radii = cornerRadii(in: bounds)
        let radius = radii.max() ?? 0
        let oneRadius = cornerSizes(in: bounds).allSatisfy { abs($0.width - $0.height) < 0.01 } && radii.allSatisfy { $0 == 0 || abs($0 - radius) < 0.01 }
            && radius <= min(bounds.width, bounds.height) / 2 + 0.01
        // A shape the layer's radius cannot say draws (LLP 1077 D1).
        let shape = CornerShape(style["corner_shape"])
        // The content box is the whole box: no border or padding. Laid out,
        // not drawn: the drawn bounds are on the pixel grid, and an image
        // whose `aspect-ratio` sizes it off the grid (most do) is still whole.
        let layout = layoutBounds
        let entire = [content.minX - layout.minX, content.minY - layout.minY, content.maxX - layout.maxX, content.maxY - layout.maxY].allSatisfy { abs($0) < 0.01 }
        let fits = radius == 0 || (oneRadius && entire && (shape == nil || shape?.isAppleContinuous == true))
        // Rounded, the clip is the whole drawn box, whose corners round the
        // fitted image wherever it reaches them: a `contain` image a hair
        // narrower than its box (an author's ratio, a decoded bitmap's whole
        // pixels) is clipped as a `cover` one is, not drawn on the main thread.
        let clip = radius > 0 ? bounds : shown
        guard fits, !shown.isNull, !shown.isEmpty, rect.width > 0, rect.height > 0 else {
            imageLayer?.removeFromSuperlayer(); imageLayer = nil
            return
        }
        var corners: CACornerMask = []
        let masks: [CACornerMask] = [.layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMaxXMaxYCorner, .layerMinXMaxYCorner]
        for (r, mask) in zip(radii, masks) where r > 0 { corners.insert(mask) }
        let l = imageLayer ?? NodeImageLayer()
        let mounted = l.superlayer === pictureHost
        CATransaction.begin()
        CATransaction.setDisableActions(!mounted || CATransaction.disableActions())
        defer { CATransaction.commit() }
        if !mounted {
            // Where `draw(_:)` paints it: under the border and the children.
            imageLayer = l
            insertBoxSublayer(l)
        }
        if l.frame != clip { l.frame = clip }
        let whole = l.sublayers?.first as? NodeImageLayer ?? NodeImageLayer()
        if whole.superlayer !== l {
            l.addSublayer(whole)
            CATransaction.setDisableActions(true)
        }
        let fitted = rect.offsetBy(dx: -clip.minX, dy: -clip.minY)
        if whole.frame != fitted { whole.frame = fitted }
        CATransaction.setDisableActions(true)
        l.contents = nil
        l.applyDynamicRange(hdr: false, headroom: 0, limit: nil)
        l.contentsRect = CGRect(x: 0, y: 0, width: 1, height: 1)
        whole.contentsGravity = .resize
        if (whole.contents as AnyObject?) !== pixels { whole.contents = pixels }
        RasterGeometry.filter(whole, rendering: style["image_rendering"]?.string)
        whole.applyDynamicRange(hdr: bitmap.isHDR, headroom: bitmap.headroom, limit: style["dynamic_range_limit"]?.string)
        if l.cornerRadius != radius { l.cornerRadius = radius }
        if l.cornerCurve != layer.cornerCurve { l.cornerCurve = layer.cornerCurve }
        if radius > 0, l.maskedCorners != corners { l.maskedCorners = corners }
        if !l.masksToBounds { l.masksToBounds = true }
    }

    /// A `background-image` gradient (LLP 1066) as a sublayer under
    /// everything else the layer holds — over the box's fill, under its
    /// border and children — clipped to its corners. A view that paints through
    /// `draw(_:)` paints the gradient there instead, in the same place —
    /// unless it is `background-attachment: fixed` (`gradientLayered`).
    func applyGradientLayer() {
        applyGradientPattern()
        let fixed = gradientLayered
        guard !cssVisibilityHidden, !drawsPaint || fixed, surface == nil, let gradient = GradientLink.gradient(style["background_image"], tint: gradientTint), !gradient.needsDrawing else {
            boxGradient?.removeFromSuperlayer(); boxGradient = nil
            presenter?.noteFixedGradient(self, fixed: false)
            return
        }
        CATransaction.begin(); CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        let g = boxGradient ?? CAGradientLayer()
        boxGradient = g
        if g.superlayer !== pictureHost { insertBoxSublayer(g) }
        if g.frame != layer.bounds { g.frame = layer.bounds }
        if drawsPaint || (layer.cornerRadius == 0 && cornerRadii(in: bounds).contains { $0 > 0 }) {
            // Over the shaped box: its outline, whatever its corners.
            let outline = (g.mask as? CAShapeLayer) ?? CAShapeLayer()
            let path = roundedPath(in: bounds).cgPath
            if outline.path != path { outline.path = path }
            if g.mask !== outline { g.mask = outline }
            if g.cornerRadius != 0 { g.cornerRadius = 0 }
            if g.masksToBounds { g.masksToBounds = false }
        } else {
            if g.mask != nil { g.mask = nil }
            if g.cornerRadius != layer.cornerRadius { g.cornerRadius = layer.cornerRadius }
            if g.maskedCorners != layer.maskedCorners { g.maskedCorners = layer.maskedCorners }
            if g.cornerCurve != layer.cornerCurve { g.cornerCurve = layer.cornerCurve }
            if g.masksToBounds != (layer.cornerRadius > 0) { g.masksToBounds = layer.cornerRadius > 0 }
        }
        gradient.apply(g, bounds: layer.bounds, box: gradientBox, dark: drawsDark, limit: style["dynamic_range_limit"]?.string)
        aimedGradient = nil
        presenter?.noteFixedGradient(self, fixed: fixed)
    }

    /// Repeating linear gradients as patterns Core Animation tiles
    /// (`GradientPatternLayer`, #661), where the gradient layer goes and
    /// clipped as it is. When `draw(_:)` paints the box, it paints them
    /// instead.
    func applyGradientPattern() {
        let layers = GradientLink.layers(style["background_image"], tint: gradientTint)
        guard !cssVisibilityHidden, !drawsPaint, surface == nil, gradientPatterned(layers) else {
            boxPattern?.removeFromSuperlayer(); boxPattern = nil
            return
        }
        guard let p = boxPattern ?? GradientLink.makePattern?() else { return }
        let mounted = p.superlayer === pictureHost
        CATransaction.begin()
        CATransaction.setDisableActions(!mounted || CATransaction.disableActions())
        defer { CATransaction.commit() }
        if !mounted { boxPattern = p; insertBoxSublayer(p) }
        if layer.cornerRadius == 0 && cornerRadii(in: bounds).contains(where: { $0 > 0 }) {
            let outline = (p.mask as? CAShapeLayer) ?? CAShapeLayer()
            let path = roundedPath(in: bounds).cgPath
            if outline.path != path { outline.path = path }
            if p.mask !== outline { p.mask = outline }
            if p.cornerRadius != 0 { p.cornerRadius = 0 }
            if p.masksToBounds { p.masksToBounds = false }
        } else {
            if p.mask != nil { p.mask = nil }
            if p.cornerRadius != layer.cornerRadius { p.cornerRadius = layer.cornerRadius }
            if p.maskedCorners != layer.maskedCorners { p.maskedCorners = layer.maskedCorners }
            if p.cornerCurve != layer.cornerCurve { p.cornerCurve = layer.cornerCurve }
            // Each gradient's layer is turned and overhangs the box.
            if !p.masksToBounds { p.masksToBounds = true }
        }
        p.show(layers, bounds: layer.bounds, box: gradientBox, dark: drawsDark, scale: window?.screen.scale ?? contentScaleFactor)
    }

    /// `background-attachment: fixed` (LLP 1066 D7) on iOS is always the
    /// gradient layer: anything above the node scrolling re-aims it
    /// (`reaimFixedGradient`), a few points set on a layer, where a drawn
    /// gradient would repaint the box every frame. Over a box painted by
    /// `draw(_:)`, the gradient layer is masked to the outline. It composites
    /// above the drawn fill and, currently, above a drawn border.
    /// Several layers, a conic or repeating one, or another
    /// `background-clip` draw as before, unfixed.
    var gradientLayered: Bool { gradientFixed && !gradientDraws && backgroundClip == "border-box" }

    /// The viewport in this view's coordinates: the gradient box of a
    /// fixed gradient.
    var fixedGradientPort: CGRect? {
        guard let port = presenter?.viewport, window != nil else { return nil }
        return port.convert(port.pageBounds, to: self) // the page's area, not the bands it is drawn past
    }

    /// The fixed gradient aimed again at where the viewport now is. Every
    /// batch and every scroll frame re-aims each one on screen: one whose
    /// box is where it was is left alone, and one that only moved keeps
    /// its colours (parsing the gradient and making its stops was most of
    /// a fling frame's re-aim).
    func reaimFixedGradient() {
        guard let g = boxGradient, let source = style["background_image"] else { return }
        let bounds = layer.bounds, box = gradientBox, dark = drawsDark
        let tint = source.namesTint ? gradientTint : nil
        let last = aimedGradient.flatMap { $0.layer === g && $0.source == source && $0.dark == dark && $0.tint == tint ? $0 : nil }
        if let last, last.bounds == bounds, last.box == box { return }
        guard let gradient = last?.gradient ?? GradientLink.gradient(source, tint: gradientTint) else { return }
        let stops = last?.stops ?? gradient.stops(dark: dark, dense: true)
        CATransaction.begin(); CATransaction.setDisableActions(true)
        gradient.apply(g, bounds: bounds, box: box, dark: dark, limit: style["dynamic_range_limit"]?.string, stops: stops)
        CATransaction.commit()
        aimedGradient = AimedGradient(layer: g, source: source, dark: dark, bounds: bounds, box: box, tint: tint, gradient: gradient, stops: stops)
    }

    /// CSS paints a positive border in whole device pixels, at least one.
    func devicePixels(_ width: CGFloat) -> CGFloat {
        guard width > 0 else { return 0 }
        let scale = window?.screen.scale ?? contentScaleFactor
        return max(1, (width * scale + 0.001).rounded(.down)) / scale
    }

    /// The box onto the layer, or `boxDrawn` when `draw(_:)` must paint it.
    /// The web's box: background and border inside the border box, a
    /// uniform border following the curve, the radius clipping children only
    /// where the overflow clips.
    package func applyBoxLayer() {
        defer { syncEllipticalClip(); applyColorRanges() }
        let progressTrack = kind == "control" && props["type"] == "progress" && props["value"] != nil
        let authored = presenter?.segments.control(of: id) == nil && !groundIsSheets && !groundIsSplitColumns && !progressTrack ? cgColor("background_color") : nil
        let ground = authored == nil ? fieldGround : nil
        let background = authored ?? ground
        let fill = background.flatMap { $0.alpha > 0 ? $0 : nil }
        let uniform = number("border_width")
        let sides = ["top", "right", "bottom", "left"]
        let widths = sides.map { devicePixels(number("border_width_" + $0, uniform)) }
        let top = color("border_color_top", .clear)
        let colors = sides.map { color("border_color_" + $0, top).cgColor }
        let width = widths[0]
        let oneBorder = widths.allSatisfy { $0 == width } && (width == 0 || colors.allSatisfy { $0 == colors[0] })
        // One radius over the corners that have one; CSS's reduction first,
        // and Core Animation's own limit (half the shorter side) not reached.
        let radii = cornerRadii(in: bounds)
        let radius = radii.max() ?? 0
        let oneRadius = cornerSizes(in: bounds).allSatisfy { abs($0.width - $0.height) < 0.01 } && radii.allSatisfy { $0 == 0 || abs($0 - radius) < 0.01 }
            && radius <= min(bounds.width, bounds.height) / 2 + 0.01
        let gradient = style["background_image"] != nil
        // A `corner-shape` the layer cannot say draws (LLP 1077 D1); Apple's
        // continuous curve over one radius is the layer's `cornerCurve`.
        let shape = CornerShape(style["corner_shape"])
        let continuous = shape?.isAppleContinuous == true && oneRadius
        let curve: CALayerCornerCurve = continuous ? .continuous : .circular
        // A layout transition's size shows the surface on its own layer.
        let away = surface != nil
        // A border that draws is under the children, as the web paints it,
        // unless none can reach it: they are clipped, scrolled, or painted
        // through a surface. Then it is the layer's own, which Core Animation
        // paints over the sublayers.
        let own = clipsToBounds || clipBox != nil || scrollView != nil || groupedOwner || overlay != nil
        // Sides in one colour that differ only in width, square-cornered and
        // under the children (a row's `border-bottom` separator): each side
        // a rectangle of one shape layer. Where two sides meet, the web's
        // mitred join is that same colour, so their union paints the same,
        // and the view keeps no backing store of its size for a hairline.
        let drawn = widths.indices.filter { widths[$0] > 0 }
        let patterned = drawn.contains { ["dotted", "dashed"].contains(style["border_style_" + sides[$0]]?.string ?? "solid") }
        let sideColor = drawn.first.map { colors[$0] }
        let edges = !patterned && !oneBorder && !own && radii.allSatisfy { $0 == 0 } && drawn.allSatisfy { colors[$0] == sideColor }
        let shapedRadii = !oneRadius && shape == nil && oneBorder
        // Sublayers sit above a backing store. A shaped fill must draw with
        // content painted there, or it covers the image or text.
        let paintsContent = (kind == "image" && symbolView == nil && raster != nil) || (isParagraph && !canRasterText)
            || (Capture.capturing && (kind == "canvas" || Capture.web[id] != nil))
        boxDrawn = !away && ((shapedRadii && paintsContent) || patterned || !((oneBorder || edges) && (oneRadius || shapedRadii) && (shape == nil || continuous)) || gradientDraws || backgroundClip != "border-box") && (fill != nil || gradient || widths.contains { $0 > 0 })
        let onLayer = !boxDrawn
        var corners: CACornerMask = []
        let masks: [CACornerMask] = [.layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMaxXMaxYCorner, .layerMinXMaxYCorner]
        for (r, mask) in zip(radii, masks) where r > 0 { corners.insert(mask) }
        var cornerRadius = onLayer && oneRadius && (shape == nil || continuous) ? radius : 0
        // The design's Field under a field's own bezel: on the bezel's corners.
        if ground != nil, onLayer, cornerRadius == 0, !isCellField {
            cornerRadius = FieldChromeCache.textareaRadius
            corners = [.layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMaxXMaxYCorner, .layerMinXMaxYCorner]
        }
        let border = !onLayer || away || cssVisibilityHidden ? nil : edges ? sideColor : width > 0 ? colors[0] : nil
        applyShadow(outline: roundedPath(in: bounds).cgPath)
        CATransaction.begin(); CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        if let box = clipBox {
            box.layer.cornerRadius = clipsOneAxis ? 0 : cornerRadius
            box.layer.maskedCorners = corners
            box.layer.cornerCurve = curve
        }
        if layer.cornerCurve != curve { layer.cornerCurve = curve }
        syncScrollCorner()
        // A vibrant fill is its vibrancy view's (`VibrancyIOS.swift`).
        let bg = onLayer && !away && !cssVisibilityHidden && (vibrancyView == nil || isParagraph) ? fill : nil
        applyCornerFill(shapedRadii ? bg : nil)
        let layerFill = shapedRadii ? nil : bg
        let picture = boxExtension?.picture?.layer
        if let lent = extras?.lentFill {
            // Lent to a menu's stand-in: the current fill and outline go on
            // the sublayer it draws, the layer's own and an extension's
            // picture stay clear.
            if layer.backgroundColor != nil { layer.backgroundColor = nil }
            if picture?.backgroundColor != nil { picture?.backgroundColor = nil }
            #if os(iOS)
            lent.frame = layer.bounds
            lent.path = (LiftTarget.rounded(self) ?? UIBezierPath(rect: bounds)).cgPath
            #endif
            if lent.fillColor != layerFill { lent.fillColor = layerFill }
        } else if let picture {
            // Mirrored past the border box (LLP 1123 D13): the fill is the picture's, which the extension mirrors
            if layer.backgroundColor != nil { layer.backgroundColor = nil }
            if picture.backgroundColor != layerFill { picture.backgroundColor = layerFill }
        } else if layer.backgroundColor != layerFill { layer.backgroundColor = layerFill }
        // A flight interpolates the radius itself (LLP 1013.000 D4).
        if flightLook == nil, layer.cornerRadius != cornerRadius { layer.cornerRadius = cornerRadius }
        if let v = vibrancyView, !isParagraph {
            v.layer.cornerRadius = cornerRadius
            v.layer.maskedCorners = corners
            v.clipsToBounds = cornerRadius > 0
        }
        if cornerRadius > 0, layer.maskedCorners != corners { layer.maskedCorners = corners }
        if let picture {
            picture.cornerRadius = layer.cornerRadius; picture.maskedCorners = layer.maskedCorners; picture.cornerCurve = curve
        } else if let strip = boxExtension?.view as? ExtensionStrip {
            // Before iOS 26 only the colour extends (LLP 1123 D13)
            strip.colour = bg
        }
        // Hide the strip while a layout transition's surface paints the box, its border with its picture (LLP 1123 D13),
        // the picture's own layers (an image) back on the box meanwhile (`pictureHost`)
        if let view = boxExtension?.view, view.isHidden != away {
            view.isHidden = away
            for l in pictureLayers { insertBoxSublayer(l) }
            keepSurfaceUnder()
        }
        let ownWidth = own && !shapedRadii && border != nil ? width : 0
        if layer.borderWidth != ownWidth { layer.borderWidth = ownWidth }
        if ownWidth > 0, layer.borderColor != border { layer.borderColor = border }
        guard let border, !own || shapedRadii else { boxBorder?.removeFromSuperlayer(); boxBorder = nil; return }
        let shapeBorder = edges || shapedRadii
        if let old = boxBorder, (old is CAShapeLayer) != shapeBorder { old.removeFromSuperlayer(); boxBorder = nil }
        let b = boxBorder ?? (shapeBorder ? CAShapeLayer() : CALayer())
        if b.superlayer !== layer {
            boxBorder = b
            insertBoxSublayer(b)
        }
        if b.frame != bounds { b.frame = bounds }
        if let shape = b as? CAShapeLayer {
            if shapedRadii {
                let path = roundedPath(in: bounds).cgPath.mutableCopy()!
                let inner = bounds.insetBy(dx: width, dy: width)
                if inner.width > 0, inner.height > 0 {
                    let sizes = BorderPaint.contentRadii(cornerSizes(in: bounds), outer: bounds, inner: inner)
                    path.addPath(BorderPaint.roundedRect(inner, sizes))
                }
                if shape.path != path { shape.path = path }
                shape.fillRule = .evenOdd
                if shape.fillColor != border { shape.fillColor = border }
                return
            }
            shape.fillRule = .nonZero
            let (w, h) = (bounds.width, bounds.height)
            let path = CGMutablePath()
            for rect in [CGRect(x: 0, y: 0, width: w, height: widths[0]),
                         CGRect(x: w - widths[1], y: 0, width: widths[1], height: h),
                         CGRect(x: 0, y: h - widths[2], width: w, height: widths[2]),
                         CGRect(x: 0, y: 0, width: widths[3], height: h)] where rect.width > 0 && rect.height > 0 {
                path.addRect(rect)
            }
            if shape.path != path { shape.path = path }
            if shape.fillColor != border { shape.fillColor = border }
            return
        }
        if b.cornerRadius != cornerRadius { b.cornerRadius = cornerRadius }
        if b.maskedCorners != layer.maskedCorners { b.maskedCorners = layer.maskedCorners }
        if b.cornerCurve != curve { b.cornerCurve = curve }
        if b.borderWidth != width { b.borderWidth = width }
        if b.borderColor != border { b.borderColor = border }
    }
}
extension NodeView {
    /// The box's sublayers keep CSS's paint order, all under the children:
    /// a fill lent to a menu's stand-in (where the layer's own fill paints),
    /// shadow, gradient, inset shadow, image, border, text — whichever of
    /// them joins first (as `Mac/BoxLayerMac.swift`).
    package func insertBoxSublayer(_ l: CALayer) {
        let host = pictureLayers.contains { $0 === l } ? pictureHost : layer
        let order: [CALayer?] = [extras?.lentFill, shadowCaster, boxFill, boxGradient, boxPattern, insetCaster, imageLayer, boxBorder, textBoxLayer]
        guard let rank = order.firstIndex(where: { $0 === l }) else { return }
        if let below = order[..<rank].reversed().compactMap({ $0 }).first(where: { $0.superlayer === host }) {
            host.insertSublayer(l, above: below)
        } else {
            host.insertSublayer(l, at: 0)
        }
        // A late raster must sit above the material's whole branch so the
        // effect never treats the paragraph's ink as part of its backdrop.
        if l === textBoxLayer, let view = specs?.rasterView, view.superview === self,
           let material = glassSlot ?? materialView, material.superview === self {
            var backdrop = material.layer
            while let parent = backdrop.superlayer, parent !== host { backdrop = parent }
            if let layers = host.sublayers, let ink = layers.firstIndex(where: { $0 === l }),
               let effect = layers.firstIndex(where: { $0 === backdrop }), ink < effect {
                insertSubview(view, aboveSubview: material)
            }
        }
    }

    /// Where the box's picture paints, its fill, gradients, inset shadow and an image's picture: the extension's
    /// content view while it is mirrored past its border box (LLP 1123 D13) and no layout transition's surface paints
    /// the box, else its own layer.
    package var pictureHost: CALayer { surface == nil ? boxExtension?.picture?.layer ?? layer : layer }

    /// The layers of the box's picture that exist now (`pictureHost`).
    package var pictureLayers: [CALayer] { [boxFill, boxGradient, boxPattern, insetCaster, imageLayer].compactMap { $0 } }
}
#endif
