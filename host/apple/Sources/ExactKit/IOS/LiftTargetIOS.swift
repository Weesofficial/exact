// Where UIKit grows a menu out of a node and returns it there: a long
// press's context menu (`ContextMenusIOS`) and a custom invoker's pull-down
// (`MenuButton`) take the node itself as their preview, so UIKit hides it
// while its menu shows, as it hides a stock button whose menu it presents.
#if os(iOS)
import UIKit

package enum LiftTarget {
    /// `view`'s outline in its own coordinates where its corners are rounded,
    /// else nil. One radius, round or Apple's continuous, is UIKit's own
    /// rounded rectangle, which UIKit keeps through the lift's morph: UIKit
    /// applies any other path only after the morph's first frames, which show
    /// the node square (measured, iOS 27.1). One radius within the tolerance the
    /// layer's own (`applyBoxLayer`) has.
    package static func rounded(_ view: UIView) -> UIBezierPath? {
        guard let node = view as? NodeView else {
            return view.layer.cornerRadius > 0 ? UIBezierPath(roundedRect: view.bounds, cornerRadius: view.layer.cornerRadius) : nil
        }
        let corners = node.cornerSizes(in: node.bounds), shape = node.style["corner_shape"]
        if let corner = corners.first, corner.width > 0, corners.allSatisfy({ abs($0.width - corner.width) < 0.01 && abs($0.height - corner.width) < 0.01 }),
           shape == nil || CornerShape(shape)?.isAppleContinuous == true {
            return UIBezierPath(roundedRect: node.bounds, cornerRadius: corner.width)
        }
        return corners.contains(where: { $0.width > 0 }) ? node.roundedPath(in: node.bounds) : nil
    }

    /// A list cell's ground as it shows while pressed, in the cell's
    /// coordinates now: the background installed where it has a shape (the
    /// press under way), else UIKit's default one in a pressed state, since
    /// a sidebar's row at rest draws none; `insets`, the row's own background
    /// insets where its list gave some, replace UIKit's. Nil for a ground
    /// with no inset or radius.
    package static func backgroundShape(of cell: UICollectionViewListCell, insets: NSDirectionalEdgeInsets? = nil) -> UIBezierPath? {
        var pressed = cell.configurationState
        pressed.isHighlighted = true
        var ground = cell.backgroundConfiguration.flatMap { $0.cornerRadius > 0 ? $0 : nil } ?? cell.defaultBackgroundConfiguration().updated(for: pressed)
        if let insets { ground.backgroundInsets = insets }
        var inset = ground.backgroundInsets, margins = cell.directionalLayoutMargins
        let added = ground.edgesAddingLayoutMarginsToBackgroundInsets
        if added.contains(.top) { inset.top += margins.top }
        if added.contains(.bottom) { inset.bottom += margins.bottom }
        if added.contains(.leading) { inset.leading += margins.leading }
        if added.contains(.trailing) { inset.trailing += margins.trailing }
        guard ground.cornerRadius > 0 || inset != .zero else { return nil }
        let rtl = cell.effectiveUserInterfaceLayoutDirection == .rightToLeft
        let edges = UIEdgeInsets(top: inset.top, left: rtl ? inset.trailing : inset.leading,
                                 bottom: inset.bottom, right: rtl ? inset.leading : inset.trailing)
        return UIBezierPath(roundedRect: cell.bounds.inset(by: edges), cornerRadius: ground.cornerRadius)
    }

    /// How a node its clip path shapes lifts, for its context menu and its drag alike (LLP 1021 §5.1, LLP 1094.000
    /// D4): in what the path leaves of its box, the box's shape in CSS (CSS Masking §5.1), cut to the box as it
    /// shows (its surface while layout resizes it, LLP 1063) since UIKit's visible path is a portion of the view; on
    /// its own fill, which UIKit's copy leaves out, or, where it has none, on the screen. Nil, a lift as without a
    /// clip path, for a node with a `border-radius`, which keeps its rounded outline; for content the menu lifts as a
    /// canvas's snapshot (`placedPreview`); for a node with a filter's picture of its own, which hides its layers and
    /// so leaves UIKit's copy of it empty; and where the path leaves nothing of the box.
    package static func clipLift(_ node: NodeView) -> (outline: UIBezierPath, ground: UIColor)? {
        guard let clip = node.presentedClipPath, rounded(node) == nil, node.placedAncestor?.placement == nil, node.filterPicture == nil else {
            return nil
        }
        let cut = clip.normalized(using: node.clipRule).intersection(CGPath(rect: node.surface?.frame ?? node.bounds, transform: nil))
        guard !cut.boundingBoxOfPath.isEmpty else { return nil }
        return (UIBezierPath(cgPath: cut), node.ownFill.flatMap { $0.alpha > 0 ? UIColor(cgColor: $0) : nil } ?? .clear)
    }

    /// Who asks for a node's lift: its drag or its context menu, whose grounds differ for a node that has
    /// neither a fill nor an authored lift (LLP 1094.000 D4)
    package enum Asker { case drag, menu }

    /// The outline and ground UIKit lifts `node` on for `asker` (LLP 1094.000 D4, "An authored lift"), read at
    /// each ask: `-exact-lift-shape` and `-exact-lift-background` where the node has them, else its own outline
    /// and ground. A nil outline is the view's rectangle and a nil ground UIKit's own, white or black with the
    /// appearance.
    package static func lift(of node: NodeView, for asker: Asker) -> (outline: UIBezierPath?, ground: UIColor?) {
        let shape = node.style["lift_shape"], background = node.style["lift_background"].flatMap { $0.string == "auto" ? nil : $0 }
        let fill = node.ownFill.flatMap { $0.alpha > 0 ? UIColor(cgColor: $0) : nil }
        let own: (outline: UIBezierPath?, ground: UIColor?) = clipLift(node).map { ($0.outline, $0.ground) }
            ?? (rounded(node), fill ?? (asker == .drag ? .clear : nil))
        guard shape != nil || background != nil else { return own }
        // A canvas's placed content lifts as its surface's snapshot in the menu, and a filter's picture hides the
        // layers UIKit copies: each lifts as it would without the rows
        guard node.placedAncestor?.placement == nil, node.filterPicture == nil else {
            ignored(node)
            return own
        }
        let traits = node.traitCollection
        let ground = background.map { row in
            row.cgColor(dark: traits.userInterfaceStyle == .dark, contrast: traits.accessibilityContrast == .high, tint: node.tintColor)
                .map(UIColor.init(cgColor:)) ?? .clear
        }
        guard let shape else { return (own.outline, ground) }
        // Past the box, a padded platter needs an opaque ground: a clear one shows the screen through the padding
        return (outline(shape, of: node) ?? own.outline, ground ?? fill)
    }

    /// An authored outline on the box as it shows, not cut to it. One circular radius is UIKit's own rounded
    /// rectangle, which UIKit grows from the lift's first frame while the radius is well under half the shorter
    /// side (filmed: 20 and 27 points; a circle's showed the view's rectangle first); other radii are `-exact-continuous`'s outline,
    /// Apple's curve at each corner as UIKit draws its own platters (LLP 1077 D1); any other shape is its path,
    /// an `evenodd` one taken as `nonzero`, as a clip path's is.
    private static func outline(_ shape: BatchValue, of node: NodeView) -> UIBezierPath? {
        let box = node.surface?.frame ?? node.bounds
        if let (inset, radii) = ClipGeometry.inset(shape, size: box.size) {
            let rect = inset.offsetBy(dx: box.minX, dy: box.minY)
            guard let first = radii.first, radii.allSatisfy({ abs($0.width - first.width) < 0.01 && abs($0.height - first.width) < 0.01 }) else {
                return UIBezierPath(cgPath: CornerShape.continuous.outline(rect, radii))
            }
            return first.width < 0.01 ? UIBezierPath(rect: rect) : UIBezierPath(roundedRect: rect, cornerRadius: first.width)
        }
        guard let path = ClipPath.path(shape, size: box.size) else { return nil }
        var move = CGAffineTransform(translationX: box.minX, y: box.minY)
        let placed = path.copy(using: &move) ?? path
        return UIBezierPath(cgPath: placed.normalized(using: ClipPath.rule(shape)))
    }

    /// The nodes whose lift rows were ignored, by session and id, each logged once
    private static var ignoredNodes: Set<String> = []

    private static func ignored(_ node: NodeView) {
        guard let session = node.presenter?.session,
              ignoredNodes.insert("\(ObjectIdentifier(session)) \(node.id)").inserted else { return }
        let why = node.filterPicture != nil ? "a filter draws it as a picture" : "a canvas places it"
        session.log("lift \(node.id): -exact-lift-shape and -exact-lift-background are ignored where \(why); it lifts as it would without them")
    }

    /// The part of `view`'s space its lift covers: its bounds, and `region`, its outline's, past them
    static func covered(_ view: UIView, around region: CGRect?) -> CGRect {
        region.map { view.bounds.union($0) } ?? view.bounds
    }

    /// The view of the controller that holds `view` (its route's, a sheet's, or
    /// the root controller's in an app with no routes), above every box that
    /// clips in it and below the bars. The superview where no controller holds
    /// it; nil outside a window.
    static func container(of view: UIView) -> UIView? {
        guard view.window != nil, let parent = view.superview else { return nil }
        return holder(above: parent)
    }

    /// The view of the controller that holds `parent`, else `parent`
    static func holder(above parent: UIView) -> UIView {
        sequence(first: parent, next: { $0.superview }).first(where: { $0.next is UIViewController }) ?? parent
    }

    /// Where `view` stands as UIKit highlights, lifts and returns it in place, and where UIKit keeps a pull-down's
    /// stand-in for about a second after the menu has gone: the view's parent, as UIKit's own target for a stock
    /// button, so it moves and clips with its content; where a box that clips already cuts the view, `container(of:)`,
    /// above it. A pull-down's preview does not grow (its menu grows in UIKit's own layer), so a box that clips cuts it
    /// only where the invoker is already cut; a node that a clip would cut as UIKit grows it lifts on a `LiftStage`
    /// where one can carry it.
    static func standing(of view: UIView, around region: CGRect? = nil) -> UIView? {
        guard let parent = view.superview, let root = container(of: view) else { return nil }
        for ancestor in sequence(first: parent, next: { $0.superview }) {
            if ancestor === root { break }
            let clips = ancestor.layer.masksToBounds || ancestor.layer.mask != nil
            if clips, !ancestor.bounds.insetBy(dx: -0.5, dy: -0.5).contains(view.convert(covered(view, around: region), to: ancestor)) { return root }
        }
        return parent
    }

    /// Where UIKit highlights, lifts and returns `view` (a pull-down's invoker, a title's avatar, a grouped row's
    /// cell, a node lifted in place): in its parent (`standing(of:)`), which moves and clips it as it is, or
    /// `detached`, over its controller's view (`container(of:)`), above every clip. Centered on the view, with the
    /// view's transform, as UIKit's own target for a view carries it (`UITargetedPreview(view:parameters:)`), and each
    /// ancestor's scale and rotation; converting the center takes the translations. UIKit sizes a preview to its
    /// visible path and puts the path's middle at the target's center, so a preview drawn in part of its view (a
    /// balloon's outline above the room its box keeps for a tail it does not draw) aims at the middle of that part,
    /// `around`, in the view's own space; else it would show offset by half what it leaves out.
    package static func target(_ view: UIView, around region: CGRect? = nil, detached: Bool = false) -> UIPreviewTarget? {
        guard let container = detached ? container(of: view) : standing(of: view, around: region), let parent = view.superview else { return nil }
        var transform = view.transform
        for ancestor in sequence(first: parent, next: { $0.superview }) {
            if ancestor === container { break }
            let t = ancestor.transform
            transform = transform.concatenating(CGAffineTransform(a: t.a, b: t.b, c: t.c, d: t.d, tx: 0, ty: 0))
        }
        transform.tx = 0
        transform.ty = 0
        let middle = region.flatMap { $0.isEmpty ? nil : CGPoint(x: $0.midX, y: $0.midY) } ?? CGPoint(x: view.bounds.midX, y: view.bounds.midY)
        return UIPreviewTarget(container: container, center: view.convert(middle, to: container), transform: transform)
    }

    /// Where UIKit grows, lifts and returns a long-pressed `view` itself: on
    /// `stage`, which is its parent's coordinate space, as UIKit's own target
    /// for a view in its parent places it (`inParent`).
    static func target(_ view: UIView, around region: CGRect? = nil, on stage: LiftStage) -> UIPreviewTarget? {
        guard stage.holds(view) else { return nil }
        stage.follow()
        return inParent(view, around: region, on: stage)
    }

    /// `view` where its parent places it, in the parent's own space (before any
    /// transform of the parent's children), which `container` is or takes: its
    /// middle, which its transform moves from its anchor (a card turned about
    /// its edge), and its transform's scale and rotation, as UIKit's own target
    /// for a view in its parent places it. It aims at the middle of the part
    /// the preview draws (`around`), as `target(_:around:detached:)` does.
    private static func inParent(_ view: UIView, around region: CGRect?, on container: UIView) -> UIPreviewTarget {
        let layer = view.layer, b = layer.bounds, a = layer.anchorPoint
        let aim = region.flatMap { $0.isEmpty ? nil : CGPoint(x: $0.midX, y: $0.midY) } ?? CGPoint(x: b.midX, y: b.midY)
        let middle = CGPoint(x: aim.x - (b.minX + a.x * b.width), y: aim.y - (b.minY + a.y * b.height)).applying(view.transform)
        var transform = view.transform
        transform.tx = 0
        transform.ty = 0
        return UIPreviewTarget(container: container, center: CGPoint(x: layer.position.x + middle.x, y: layer.position.y + middle.y), transform: transform)
    }

    /// `view` as its own preview, clipped to its corners, over nothing (a
    /// glass face is see-through); nil (UIKit's default) once it has left
    /// the window or is hidden.
    static func preview(of view: UIView) -> UITargetedPreview? {
        guard !view.isHidden, let target = target(view) else { return nil }
        let parameters = UIPreviewParameters()
        parameters.visiblePath = rounded(view)
        parameters.backgroundColor = .clear
        return UITargetedPreview(view: view, parameters: parameters, target: target)
    }

    /// The parameters of `view` lifted as its own preview, from its outline and fill as they are now: the menu's own
    /// node, `source`, as `lift(of:for:)` gives it
    static func parameters(of view: UIView, source: NodeView) -> UIPreviewParameters {
        let parameters = UIPreviewParameters()
        if view === source {
            let lift = LiftTarget.lift(of: source, for: .menu)
            parameters.visiblePath = lift.outline
            if let ground = lift.ground { parameters.backgroundColor = ground }
        } else if let outline = (view as? GroupedMenuSurface)?.liftOutline {
            // A standard row's cell whose ground runs on past its frame, which UIKit's preview stands in for while the
            // press is held
            parameters.visiblePath = outline
        } else {
            parameters.visiblePath = LiftTarget.rounded(view)
            // UIKit's lifted copy leaves out the view's own layer fill (as a
            // pull-down's stand-in does, `MenuFocus.lendFill`): the preview's ground
            // is that fill, so a chat bubble keeps its colour, not UIKit's white. A
            // fill drawn otherwise (`background-clip: text`) is in the copy already.
            if let fill = view.ownFill, fill.alpha > 0 {
                parameters.backgroundColor = UIColor(cgColor: fill)
            }
        }
        return parameters
    }
}

/// Where UIKit grows, lifts and returns a long-pressed node's own preview: a
/// view of the host's over the view of the controller that holds the node
/// (`LiftTarget.container(of:)`), above every box that clips, so that none
/// cuts the preview, its corners or its shadow as UIKit grows it (a strip as
/// tall as its cards would cut them). While it holds what UIKit draws there,
/// it takes the node's parent's coordinate space each frame (its bounds, its
/// place, and its ancestors' scale, rotation, opacity and visibility, as they show), so the preview
/// moves with its content as a parent would carry it: a press that turns into
/// a scroll returns the node where the scroll has taken it. It goes once UIKit
/// has taken back what it drew in it, unless the host holds it for a menu that
/// showed (`held`), or when the host lets it go while it holds nothing
/// (`release`): UIKit's return animation may outlast the presentation that
/// asked for it, and a press let go before its menu shows ends no presentation
/// at all.
final class LiftStage: UIView {
    private weak var parent: UIView?
    private weak var node: UIView?
    private var link: CADisplayLink?
    /// The host holds it for a menu that showed, until the presentation ends (`release`): UIKit may take what it drew
    /// here into a layer of its own while the menu shows and return the node here after
    var held = false

    init?(for view: UIView) {
        guard let parent = view.superview, let container = LiftTarget.container(of: view) else { return nil }
        self.parent = parent
        node = view
        super.init(frame: .zero)
        isUserInteractionEnabled = false
        container.addSubview(self)
        follow()
    }

    required init?(coder: NSCoder) { nil }

    /// Whether this stage is where `view` lifts now: its parent's, over the controller's view that holds it, in a window
    func holds(_ view: UIView) -> Bool {
        guard let parent = view.superview, parent === self.parent, window != nil else { return false }
        return superview === LiftTarget.container(of: view)
    }

    /// Whether a box that clips, between `view`'s parent and its controller's view, would cut `view` as UIKit grows it:
    /// by about 6% (filmed, iOS 27.1), with a shadow past that, for which `growth` leaves room. Only then does `view`
    /// lift on a stage: elsewhere it lifts in its parent, which moves, fades and clips it as it is (`LiftTarget.target`).
    static func cut(_ view: UIView, around region: CGRect? = nil) -> Bool {
        guard let parent = view.superview, let container = LiftTarget.container(of: view) else { return false }
        let grown = LiftTarget.covered(view, around: region).insetBy(dx: -growth, dy: -growth)
        return sequence(first: parent, next: { $0.superview }).prefix { $0 !== container }
            .contains { $0.layer.masksToBounds && !$0.bounds.contains(view.convert(grown, to: $0)) }
    }
    /// The room UIKit's lift takes past a view's bounds as it grows it and casts its shadow
    static let growth: CGFloat = 20

    /// Whether a stage can take `view`'s parent's coordinate space and place `view` in it: `view` and each box from
    /// its parent up to the controller's view map a plane to a plane (no 3D transform, no perspective over its
    /// children), and the parent draws its children in its own space (no transform of its sublayers, which a stage of
    /// its space would leave out)
    static func carries(_ view: UIView) -> Bool {
        guard let parent = view.superview, let container = LiftTarget.container(of: view) else { return false }
        return planar(from: parent, to: container) && [view.layer, view.layer.presentation()].compactMap { $0 }.allSatisfy { upright($0.transform) }
    }

    /// Whether a stage can take the space from `parent` up to `container`: each box maps a plane to a plane, and
    /// neither `parent` nor `container` transforms its children (the stage, `container`'s child, would take that
    /// transform again), as laid out and as it shows. `strictly`, as a lift begins, each box also stands upright
    /// (scale and translation only) and clips, if at all, to its square bounds, with no mask or rounded corner, so
    /// that what the clips leave of the node is a rectangle in each clip's space; a lift under way only hides once
    /// the clips leave the node's rectangle nothing, which a later turn or rounding can only overstate.
    private static func planar(from parent: UIView, to container: UIView, strictly: Bool = true) -> Bool {
        let layers = { (view: UIView) in [view.layer, view.layer.presentation()].compactMap { $0 } }
        return (layers(parent) + layers(container)).allSatisfy { CATransform3DIsIdentity($0.sublayerTransform) }
            && sequence(first: parent, next: { $0.superview }).prefix { $0 !== container }.allSatisfy { view in
                layers(view).allSatisfy { CATransform3DIsAffine($0.transform) && CATransform3DIsAffine($0.sublayerTransform) }
                    && (!strictly || view.layer.mask == nil && (!view.layer.masksToBounds || view.layer.cornerRadius == 0)
                        && layers(view).allSatisfy { upright($0.transform) && upright($0.sublayerTransform) })
            }
    }

    /// Whether `t` turns nothing: no 3D transform, rotation or skew, only scale and translation
    private static func upright(_ t: CATransform3D) -> Bool {
        CATransform3DIsAffine(t) && abs(t.m12) < 1e-6 && abs(t.m21) < 1e-6
    }

    /// The parent's coordinate space, where the stage's superview shows it now: as an ancestor's running animation
    /// shows it, else as laid out (a change not yet drawn is not on the screen's copy)
    func follow() {
        guard let container = superview, let window else { return }
        // A parent freed since has left the window too
        guard let parent else {
            if !isHidden { isHidden = true }
            return
        }
        let boxes = Array(sequence(first: parent, next: { $0.superview }).prefix { $0 !== container })
        let animating = (boxes + [node].compactMap { $0 }).contains { $0.layer.animationKeys()?.isEmpty == false }
        let shown = { (layer: CALayer) in animating ? layer.presentation() ?? layer : layer }
        let into = shown(container.layer)
        let cut: Bool = {
            guard let node else { return false }
            // What the clips leave of it together, each narrowing in its own space what the last left
            var space = shown(node.layer), left = space.bounds
            for box in boxes where box.layer.masksToBounds {
                let clip = shown(box.layer)
                left = clip.convert(left, from: space).intersection(clip.bounds)
                space = clip
                if left.isNull || left.isEmpty { return true }
            }
            return false
        }()
        // The boxes it stands above hide and fade it as they hide and fade the node, and the clips among them hide it
        // once they leave none of the node (scrolled out of its strip); so does the parent leaving the window or its
        // controller's view, or taking on a projection no stage can follow
        let hidden = parent.window !== window || LiftTarget.holder(above: parent) !== container || boxes.contains { shown($0.layer).isHidden }
            || !Self.planar(from: parent, to: container, strictly: false) || cut
        if isHidden != hidden { isHidden = hidden }
        guard !hidden else { return }
        let opacity = boxes.reduce(Float(1)) { $0 * shown($1.layer).opacity }
        if layer.opacity != opacity { layer.opacity = opacity }
        let from = shown(parent.layer)
        let origin = into.convert(CGPoint.zero, from: from)
        let x = into.convert(CGPoint(x: 1, y: 0), from: from), y = into.convert(CGPoint(x: 0, y: 1), from: from)
        let linear = CGAffineTransform(a: x.x - origin.x, b: x.y - origin.y, c: y.x - origin.x, d: y.y - origin.y, tx: 0, ty: 0)
        if transform != linear { transform = linear }
        if bounds != from.bounds { bounds = from.bounds }
        center = into.convert(CGPoint(x: from.bounds.midX, y: from.bounds.midY), from: from)
    }

    /// The host is done with it: it goes now if UIKit holds nothing in it, else once UIKit has taken that back;
    /// whether it went now
    @discardableResult
    func release() -> Bool {
        held = false
        guard subviews.isEmpty else { return false }
        end()
        return true
    }

    func end() {
        link?.invalidate()
        link = nil
        removeFromSuperview()
    }

    override func didAddSubview(_ subview: UIView) {
        super.didAddSubview(subview)
        guard link == nil else { return }
        let link = CADisplayLink(target: Tick(self), selector: #selector(Tick.fire))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    override func willRemoveSubview(_ subview: UIView) {
        super.willRemoveSubview(subview)
        // Not as it is torn down (`end`, then freed with UIKit's view still in it): it is out of the view tree then
        guard subviews.count == 1, superview != nil else { return }
        // Once the turn is over: UIKit may put another view in as it takes this one out. Empty, it follows nothing,
        // and goes unless the host holds it.
        DispatchQueue.main.async { [weak self] in
            guard let self, subviews.isEmpty else { return }
            link?.invalidate()
            link = nil
            if !held { end() }
        }
    }

    /// The display link's target, which holds the stage weakly: the link holds its target
    private final class Tick: NSObject {
        weak var stage: LiftStage?
        init(_ stage: LiftStage) { self.stage = stage }
        @objc func fire(_ link: CADisplayLink) {
            if let stage { stage.follow() } else { link.invalidate() }
        }
    }
}

/// The node a view lay in as a press found it: a pooled view lent to another node since, or a native control kept
/// as its node was rebound, is that node's no longer (`incarnation`, LLP 1068 §4.9)
struct PressedNode {
    weak var node: NodeView?
    let incarnation: UInt64
    init?(_ view: UIView) {
        guard let node = NodeView.innermost(view) else { return nil }
        self.node = node
        incarnation = node.incarnation
    }
    func still(_ view: UIView) -> Bool {
        guard let node, node.incarnation == incarnation else { return false }
        return NodeView.innermost(view) === node
    }
}
#endif
