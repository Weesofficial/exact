import UIKit

private let disabledLayerActions: [String: CAAction] = Dictionary(
  uniqueKeysWithValues: [
    "position", "bounds", "frame", "contents", "contentsScale", "backgroundColor", "borderColor",
    "borderWidth", "cornerRadius", "cornerCurve", "maskedCorners", "opacity", "hidden", "zPosition",
    "sublayers", "mask", "transform", "path", "fillColor", "strokeColor", "lineWidth",
    "shadowPath", "shadowColor", "shadowOpacity", "shadowRadius", "shadowOffset", "onOrderIn",
    "onOrderOut",
  ].map { ($0, NSNull()) })

func suppressLayerActions(_ layer: CALayer) {
  if layer.actions == nil { layer.actions = disabledLayerActions }
}

final class SceneScroll: SceneScrollBase {
  weak var host: SessionView?
  var hasClipMask = false
  #if BOX_PAINT && SCROLL
    fileprivate var portBorder: CGFloat = 0

    fileprivate func updateBorder(_ id: UInt32, _ layer: CALayer?, _ snapshot: Snapshot?) {
      // The sibling paints the border at the outer box. Only a native
      // uniform border gives the scroll view a matching inner shape.
      portBorder = 0
      if let layer, layer.borderWidth > 0, layer.mask == nil,
        let rect: ExactSceneClipRect = snapshot?.row(id, .cliprect),
        let size = snapshot?.node(id)?.frame.size, snapshot?.role(id) != .list,
        maximumZoomScale == 1
      {
        // Layout resolves borders on a 1/64 point grid. Paint keeps the authored width.
        let b = rect.x
        if b == rect.y, b * 64 == (Float(layer.borderWidth) * 64).rounded(),
          rect.width > 0, rect.height > 0,
          rect.width == Float(size.width) - 2 * b, rect.height == Float(size.height) - 2 * b
        {
          portBorder = CGFloat(b)
        }
      }
    }

    // A pan can start on the border, but a clipped row cannot receive the touch.
    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
      if portBorder == 0 { return super.point(inside: point, with: event) }
      return bounds.insetBy(dx: -portBorder, dy: -portBorder).contains(point)
    }
  #else
    fileprivate var portBorder: CGFloat { 0 }
    fileprivate func updateBorder(_: UInt32, _: CALayer?, _: Snapshot?) {}
  #endif
  var topPaintRank: CGFloat = 0
  var hasFocusableChildren = false
  override var bounds: CGRect {
    didSet {
      if hasClipMask || bounds.size != oldValue.size { host?.clip(UInt32(tag), self) }
      let origin = bounds.origin
      if origin != oldValue.origin, let host {
        #if VIEWPORT && SCROLL
          host.readerScrolled(self, from: oldValue.origin, to: origin)
        #endif
        notifyScrollRebalanceImages(host)
      }
    }
  }
  override func layoutSubviews() {
    super.layoutSubviews()
    if hasClipMask { host?.clip(UInt32(tag), self) }
  }
  // Include wrapper backgrounds and shadows, leaving UIKit's own layers in place.
  func sceneContentLayers() -> Set<CALayer> {
    guard let host, let snapshot = host.snapshot else { return [] }
    var pending = snapshot.children(UInt32(tag))
    var content = Set<CALayer>()
    while let id = pending.popLast() {
      content.formUnion(outerShadowLayers(host, id))
      if let backing = host.layers[id], !groupedPaint(host, id) { content.insert(backing) }
      if let view = host.views[id] {
        content.insert(view.layer)
      } else {
        pending += snapshot.children(id)
      }
    }
    return content
  }
  // A pop can place UIKit's edge below the retained rows.
  func lowerBarContent() {
    guard let stack = layer.sublayers else { return }
    let content = sceneContentLayers()
    if stack.prefix(while: content.contains).count == content.count { return }
    for item in stack.reversed() where content.contains(item) {
      layer.insertSublayer(item, at: 0)
    }
  }
  override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
    sceneHit(self, point, event)
  }
  private var searchesForFocus: Bool {
    if hasReorderGrips(self) { return true }
    guard hasFocusableChildren else { return false }
    if #available(iOS 15.0, *), window?.windowScene?.focusSystem?.focusedItem == nil {
      return false
    }
    return true
  }
  override var preferredFocusEnvironments: [any UIFocusEnvironment] {
    searchesForFocus ? super.preferredFocusEnvironments : []
  }
  override func focusItems(in rect: CGRect) -> [any UIFocusItem] {
    guard searchesForFocus else { return [] }
    return super.focusItems(in: rect)
  }
}
#if BOX_PAINT && SCROLL
  @MainActor func scrollBorder(_ view: UIView?) -> CGFloat {
    (view as? SceneScroll)?.portBorder ?? 0
  }

  extension SessionView {
    func portBorder(_ scroll: UIScrollView) -> CGFloat { scrollBorder(scroll) }
    func retainedBorder(_ id: UInt32, whole: Bool) -> CGFloat {
      whole ? 0 : scrollBorder(views[id])
    }
  }

  @MainActor func scrollBacking(_ view: UIView, _ rect: CGRect) -> CGRect {
    let border = scrollBorder(view)
    return border == 0 ? rect : rect.insetBy(dx: border, dy: border)
  }
#endif

final class SceneControl: SceneControlBase {
  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    refreshGradientForTraits(self as UIView)
  }
  var slop = UIEdgeInsets.zero
  override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
    sceneHit(self, point, event)
  }
  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    bounds.inset(by: slop).contains(point)
  }
}
private let boxCorners: [CACornerMask] = [
  .layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMaxXMaxYCorner, .layerMinXMaxYCorner,
]
func inBoundsClipCutout(_ layer: CALayer, _ point: CGPoint) -> Bool {
  guard layer.masksToBounds, layer.cornerRadius > 0 else { return false }
  let (r, b) = (layer.cornerRadius, layer.bounds)
  if b.insetBy(dx: r, dy: 0).contains(point) || b.insetBy(dx: 0, dy: r).contains(point) {
    return false
  }
  let radii = boxCorners.map { layer.maskedCorners.contains($0) ? (r, r) : (0, 0) }
  return !roundedBoxPath(b.minX, b.minY, b.width, b.height, radii).contains(point)
}
class SceneBox: UIView {
  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    refreshGradientForTraits(self as UIView)
    refreshScopedPaint(after: previous)
  }
  weak var host: SessionView?
  override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
    sceneHit(self, point, event)
  }
}
#if !VISUAL_STYLE
  @MainActor private func cssCanTraverse(_ view: UIView) -> Bool {
    view.isUserInteractionEnabled && !view.isHidden && view.alpha > 0.01
  }
  func cssCanReceive(_: UIView) -> Bool { true }
#endif
@MainActor
private func sceneHitChild(
  _ view: UIView, _ child: UIView, _ point: CGPoint, _ event: UIEvent?,
  _ scrollSurface: inout UIView?
) -> UIView? {
  let p = child.convert(point, from: view)
  if !mayHit(child, p, event) { return nil }
  guard
    let hit =
      takesSceneHit(child) ? sceneHit(child, p, event) : child.hitTest(p, with: event),
    cssCanReceive(hit)
  else { return nil }
  let panSurface = (event?.type ?? .touches) == .touches && isSceneScrollSurface(hit)
  if panSurface && resolvingLocalDrop(hit) { return hit }
  if !panSurface && scrollSurface == nil { return hit }
  let ancestors = sequence(first: hit, next: \.superview).prefix { $0 !== view }
  if ancestors.contains(where: { $0 is UIControl }) { return hit }
  // Keep the front scroll surface for a pan when no control takes the hit.
  if panSurface && scrollSurface == nil { scrollSurface = hit }
  return nil
}
@MainActor private func takesSceneHit(_ child: UIView) -> Bool {
  child is SceneControl || child is SessionView || (child.tag != 0 && !(child is UIScrollView))
}
private let hitTestSelector = #selector(UIView.hitTest(_:with:))
private let pointInsideSelector = #selector(UIView.point(inside:with:))
private let plainHitTest = class_getMethodImplementation(UIView.self, hitTestSelector)
private let plainPointInside = class_getMethodImplementation(UIView.self, pointInsideSelector)
private let sceneBoxHitTest = class_getMethodImplementation(SceneBox.self, hitTestSelector)
private let sceneScrollHitTest = class_getMethodImplementation(SceneScroll.self, hitTestSelector)

// UIKit can move a row between two hits at the same point. Check its live geometry only
// when the walk reaches it. Limit lookahead so deep overflow cannot cost a quadratic walk.
@MainActor private func mayHit(
  _ view: UIView, _ point: CGPoint, _ event: UIEvent?, remaining: Int = 4
) -> Bool {
  guard point.x.isFinite && point.y.isFinite else { return true }
  if !(view is SceneControl) && type(of: view) != SceneBox.self {
    // A custom point test or a native subtree can reach beyond the view's bounds.
    guard class_getMethodImplementation(type(of: view), pointInsideSelector) == plainPointInside,
      !isNativeViewContainer(view)
    else { return true }
    if !takesSceneHit(view) {
      let hit = class_getMethodImplementation(type(of: view), hitTestSelector)
      if hit == plainHitTest { return view.point(inside: point, with: event) }
      if hit != sceneBoxHitTest && hit != sceneScrollHitTest { return true }
    }
  }
  if view.isHidden { return false }
  if view.point(inside: point, with: event) { return true }
  if view.clipsToBounds { return false }
  if remaining == 0 { return true }
  // Convert the point in the same direction as the full walk, even for a singular transform.
  if let mask = view.layer.mask as? CAShapeLayer, let path = mask.path {
    return path.contains(view.layer.convert(point, to: mask))
  }
  for child in view.subviews {
    if mayHit(child, child.convert(point, from: view), event, remaining: remaining - 1) {
      return true
    }
  }
  return false
}

func sceneHitOrder(_ count: Int, depth: (Int) -> CGFloat) -> [Int]? {
  guard count > 1 else { return nil }
  var depths = [CGFloat]()
  for i in 0..<count {
    let z = depth(i)
    if z == 0 { continue }
    if depths.isEmpty { depths = Array(repeating: 0, count: count) }
    depths[i] = z
  }
  guard !depths.isEmpty else { return nil }
  // Stable order puts the last sibling first when walking equal depths backwards.
  return depths.indices.sorted { depths[$0] < depths[$1] }
}

@MainActor
func sceneHit(_ view: UIView, _ point: CGPoint, _ event: UIEvent?) -> UIView? {
  guard cssCanTraverse(view) else { return nil }
  let inside = view.point(inside: point, with: event)
  if !inside && view.clipsToBounds { return nil }
  let mask = view.layer.mask as? CAShapeLayer
  let clipped =
    ((view as? SceneScroll)?.portBorder ?? 0 > 0 && view.clipsToBounds
      && !view.bounds.contains(point))
    || (mask.flatMap { m in m.path.map { !$0.contains(view.layer.convert(point, to: m)) } }
      ?? inBoundsClipCutout(view.layer, point))
  // A module can tag its own views. Only UIKit knows how to hit-test that subtree.
  if isNativeViewContainer(view) { return clipped ? nil : view.hitTest(point, with: event) }
  var scrollSurface: UIView?
  if !clipped {
    let subviews = view.subviews
    let order = sceneHitOrder(subviews.count) { subviews[$0].layer.zPosition }
    for i in subviews.indices.reversed() {
      let child = subviews[order?[i] ?? i]
      if let hit = sceneHitChild(view, child, point, event, &scrollSurface) { return hit }
    }
  }
  if let scrollSurface { return scrollSurface }
  if let drop = localDropHit(view, clipped: clipped) { return inside && drop ? view : nil }
  func hitSelf() -> UIView? { inside && cssCanReceive(view) ? view : nil }
  func ignoresTouch(_ node: ExactSceneNode) -> Bool {
    !(inside && !clipped && hasMenuInteraction(view))
      && node.flags & (SceneFlag.pressable | SceneFlag.editable | SceneFlag.stickyTopHeader) == 0
      && !hasGestureBridge(view)
  }
  #if HOVER
    if let hover = view.gestureRecognizers?.first(where: { $0 is SceneHover }) as? SceneHover,
      let host = hover.host, let node = host.snapshot?.node(UInt32(clamping: view.tag))
    {
      if event?.type == .hover { return hitSelf() }
      if view is SceneBox || view is UILabel, ignoresTouch(node) { return nil }
    }
  #endif
  if isInlineLabel(view) { return nil }
  if let box = view as? SceneBox, let node = box.host?.snapshot?.node(UInt32(box.tag)) {
    return ignoresTouch(node) ? nil : hitSelf()
  }
  return hitSelf()
}
@MainActor func needsFullscreenBackdrop(_ host: SessionView, _ id: UInt32) -> Bool {
  guard let paint: ExactScenePaint = host.snapshot?.row(id, .paint) else { return true }
  return paint.background_light & 255 != 255 || paint.background_dark & 255 != 255
}

extension SessionView {
  #if HOVER
    func acceptsPointerInput(_ view: UIView, _ node: ExactSceneNode) -> Bool {
      if isNonInteractiveTextView(view) {
        return node.flags & SceneFlag.nativeHover != 0
      }
      #if FIELD
        if view is UITextField { return node.flags & SceneFlag.editable != 0 }
      #endif
      return true
    }
  #endif
  func packedColour(_ light: UInt32, _ dark: UInt32, in traits: UITraitCollection? = nil) -> UIColor
  {
    rgbaColor((traits ?? traitCollection).userInterfaceStyle == .dark ? dark : light)
  }
  func dynamicColor(_ light: UInt32, _ dark: UInt32) -> UIColor {
    let k = (UInt64(light) << 32) | UInt64(dark)
    if let held = inkCache[k] { return held }
    let c =
      light == dark
      ? rgbaColor(light)
      : UIColor { traits in rgbaColor(traits.userInterfaceStyle == .dark ? dark : light) }
    if inkCache.count == 64 { inkCache.removeAll(keepingCapacity: true) }
    inkCache[k] = c
    return c
  }
  func paintBounds(_ id: UInt32, _ view: UIView) -> CGRect {
    // Style can precede placement. Take the size from the same publication as the clip and paint.
    var bounds = view.bounds
    if view is SceneBox || view is SceneControl || isVectorViewHook(self, view)
      || isNativeViewHook(self, view),
      let node = snapshot?.node(id)
    {
      bounds.size = node.frame.size
    }
    return bounds
  }

  #if NAV_CHROME && VIEWPORT && SCROLL
    // Compare scene coordinates before pixel snapping. Style can run before
    // placement, and a change in title height can leave native bounds unchanged.
    private func fullListClip(_ id: UInt32, _ clip: ExactSceneClipRect) -> Bool {
      guard clip.x == 0, clip.y == 0, let size = snapshot?.node(id)?.frame.size else {
        return false
      }
      return CGFloat(clip.width) == size.width && CGFloat(clip.height) == size.height
    }

    private func roundedTitleBoundary(_ id: UInt32) -> Bool {
      guard let paint: ExactScenePaint = snapshot?.row(id, .paint) else { return false }
      return paintRadii(paint).contains(where: isRounded)
    }

    // UIKit drives both title sizes from the list under the bar. Extend only
    // at aligned safe edges so the adjusted inset keeps the rows in place.
    func titleBacking(_ node: UInt32, _ container: UIView, _ original: CGRect) -> CGRect {
      let box = container as? SceneBox
      guard let parent = (box?.superview ?? container) as? SceneContent,
        let route = UInt32(exactly: parent.tag), let row = chrome(route)
      else { return original }
      let id = node == route ? row.scroll : node
      guard row.title_mode == 1, row.scroll == id, row.bar != 2, row.mode != 2 else {
        return original
      }
      let rect = box == nil ? original : placement(route)?.1 ?? .zero
      guard rect.minY > 0, rect.minY == parent.safeAreaInsets.top,
        let clip: ExactSceneClipRect = snapshot?.row(id, .cliprect),
        fullListClip(id, clip)
      else { return original }
      let sheet = (parent.next as? UIViewController)?.inPresentedSheet == true
      guard sheet || !viewportCover else { return original }
      let wrapped = node == route || box != nil
      if (sheet || wrapped) && snapshot?.role(id) != .list { return original }
      // A route painting its own ground sits between the list and UIKit.
      // Both need the same backing height for automatic adjustment to reach the list.
      if wrapped {
        guard container.tag == parent.tag, let snapshot,
          let root = snapshot.node(route), let list = snapshot.node(id),
          list.frame == CGRect(origin: .zero, size: root.frame.size),
          snapshot.children(route).filter({ $0 != row.header }) == [id],
          (snapshot.row(route, .cliprect) as ExactSceneClipRect?) == nil,
          !roundedTitleBoundary(route)
        else { return original }
      }
      if (snapshot?.row(id, .scrollpolicy) as ExactSceneScrollPolicy?) != nil { return original }
      if roundedTitleBoundary(id) { return original }
      let bottom = parent.bounds.height
      // At 3x, adding the snapped origin and height can round differently
      // from subtracting the safe inset, even at the same physical pixel.
      let safeBottom = bottom - parent.safeAreaInsets.bottom
      let edge = abs(rect.maxY - safeBottom) <= bottom.ulp ? bottom : rect.maxY
      return CGRect(x: original.minX, y: 0, width: original.width, height: edge)
    }

    // The choice of a navigation list and its clip can change with no layout delta.
    func addTitleFrames(_ revision: Revision, _ frames: inout [UInt32]) {
      func select(_ row: ExactSceneChrome?) {
        guard let row, row.title_mode == 1, row.scroll != 0 else { return }
        frames.append(row.scroll)
        if views[row.node] is SceneBox {
          frames.append(row.node)
        }
      }
      func candidate(_ id: UInt32) {
        if entryByNode[id] != nil, views[id] is SceneBox {
          return select(chrome(id))
        }
        guard let list = views[id] as? SceneScroll, let parent = list.superview,
          parent is SceneContent || parent.superview is SceneContent,
          let route = UInt32(exactly: parent.tag), let row = chrome(route), row.scroll == id
        else { return }
        select(row)
      }
      for row in revision.chrome {
        let old = chrome(row.node)
        if let old,
          (old.title_mode, old.bar, old.mode, old.scroll, old.header) == (
            row.title_mode, row.bar, row.mode, row.scroll, row.header
          )
        {
          continue
        }
        select(old)
        select(row)
      }
      for row in revision.clips { candidate(row.node) }
      for row in revision.paints { candidate(row.node) }
      for row in revision.scroll_policies { candidate(row.node) }
      for row in revision.roles { candidate(row.node) }
      for row in revision.removals {
        let id = UInt32(truncatingIfNeeded: row.key)
        switch SceneTable(rawValue: row.table) {
        case .chrome: select(chrome(id))
        case .cliprect, .paint, .scrollpolicy, .authored: candidate(id)
        default: break
        }
      }
      // A sibling or gap can change without resizing the route itself.
      for node in revision.nodes
      where node.flags & SceneFlag.scrolls != 0 || entryByNode[node.node] != nil {
        candidate(node.node)
      }
    }
  #endif

  func clip(_ id: UInt32, _ view: UIView) {
    let r: ExactSceneClipRect? = snapshot?.row(id, .cliprect)
    let scroll = view as? SceneScroll
    let layer = view.layer
    let boundsClipping = view is SceneBox || isVectorViewHook(self, view)
    let clipToBounds = r != nil && !hasGlassRoom(scroll)
    if let scroll, scroll.clipsToBounds != clipToBounds { scroll.clipsToBounds = clipToBounds }
    func clearMask(_ radius: CGFloat = 0, _ corners: CACornerMask? = nil) {
      if layer.mask != nil { layer.mask = nil }
      if layer.cornerRadius != radius { layer.cornerRadius = radius }
      if let corners, layer.maskedCorners != corners { layer.maskedCorners = corners }
      scroll?.hasClipMask = false
    }
    guard var r else {
      if isVideoViewHook(self, view) { return }
      if boundsClipping && layer.masksToBounds { layer.masksToBounds = false }
      return clearMask(0, boundsClipping ? CACornerMask(boxCorners) : nil)
    }
    let painted: ExactScenePaint? = snapshot?.row(id, .paint)
    let radii = painted.map(paintRadii) ?? []
    let rounded = radii.contains(where: isRounded)
    #if NAV_CHROME && VIEWPORT && SCROLL
      if !rounded, let parent = scroll?.superview,
        parent is SceneContent
          || (parent.superview is SceneContent && parent.tag == parent.superview?.tag),
        fullListClip(id, r)
      {
        if clipToBounds { return clearMask() }
        // The backing scroll view extends under the navigation bar.
        r.width = Float(view.bounds.width)
        r.height = Float(view.bounds.height)
      }
    #endif
    let border = scroll?.portBorder ?? 0
    #if BOX_PAINT
      if scroll != nil, clipToBounds {
        let width = border > 0 ? view.bounds.width : stripClipWidth(view, view.bounds.width)
        // A fractional column can round either edge at placement. During a
        // resize, keep the exact mask until the mounted port fits the clip.
        let size = CGSize(width: CGFloat(r.width), height: CGFloat(r.height))
        let port = CGSize(width: width, height: view.bounds.height)
        let full = r.x == 0 && r.y == 0 && snapshot?.node(id)?.frame.size == size
        if border > 0 || full,
          size == port || placement(id)?.1.insetBy(dx: border, dy: border).size == port
        {
          if !rounded { return clearMask() }
          if let paint = layers[id], paint.mask == nil, paint.cornerRadius > 0 {
            if layer.cornerCurve != paint.cornerCurve { layer.cornerCurve = paint.cornerCurve }
            return clearMask(max(0, paint.cornerRadius - border), paint.maskedCorners)
          }
        }
      }
    #endif
    let bounds = paintBounds(id, view)
    // A glass press can temporarily extend the clip past the native port.
    let rect = CGRect(
      x: CGFloat(r.x) - border, y: CGFloat(r.y) - border,
      width: CGFloat(r.width), height: CGFloat(r.height))
    let outer = border > 0 ? snapshot?.node(id)?.frame.size ?? bounds.size : bounds.size
    let inner = painted.flatMap {
      rounded ? insetRadii(radii, $0, radiusScale(radii, outer.width, outer.height)) : nil
    }
    if boundsClipping {
      let whole = boundsClip(rect, inner, bounds.size)
      if layer.masksToBounds, whole == nil { layer.maskedCorners = CACornerMask(boxCorners) }
      if layer.masksToBounds != (whole != nil) { layer.masksToBounds = whole != nil }
      if let whole { return clearMask(whole.radius, whole.corners) }
    }
    let mask = (layer.mask as? CAShapeLayer) ?? CAShapeLayer()
    suppressLayerActions(mask)
    mask.frame = bounds
    mask.path =
      inner.map { roundedBoxPath(rect.minX, rect.minY, rect.width, rect.height, $0) }
      ?? CGPath(rect: rect, transform: nil)
    if layer.cornerRadius != 0 { layer.cornerRadius = 0 }
    if layer.mask !== mask { layer.mask = mask }
    scroll?.hasClipMask = true
  }
  func labelInk(_ ink: ExactSceneTextColour?) -> UIColor {
    guard let ink else { return .label }
    return dynamicColor(ink.light, ink.dark)
  }
  // UIKit samples the front content at zero for its scroll edges. Positive
  // depths cover the edge, and moving the entire stack below zero changes
  // its material. Translate each scroll's ranks by the highest positive one.
  func preparePaintOrder(_ snapshot: Snapshot, changed: Set<Int64>?) -> Set<Int64> {
    var stacked = Set<Int64>()
    if #available(iOS 26.0, *) {
      if let changed {
        for id in changed where id >= 0 {
          if let scroll = views[UInt32(id)] as? SceneScroll, scroll.topPaintRank != 0 {
            // Reset all siblings even when the last positioned child left.
            stacked.insert(id)
            scroll.topPaintRank = 0
          }
        }
      } else {
        for case let scroll as SceneScroll in views.values { scroll.topPaintRank = 0 }
      }
    }
    for id in paintOrderNodes {
      var at = snapshot.parent(id)
      while at >= 0 && views[UInt32(at)] == nil { at = snapshot.parent(UInt32(at)) }
      if let changed, !changed.contains(at) { continue }
      stacked.insert(at >= 0 ? at : -1)
      if #available(iOS 26.0, *), at >= 0, let scroll = views[UInt32(at)] as? SceneScroll {
        scroll.topPaintRank = max(scroll.topPaintRank, paintRank(id, snapshot))
      }
    }
    return stacked
  }

  private func paintRank(_ id: UInt32, _ snapshot: Snapshot) -> CGFloat {
    CGFloat((snapshot.row(id, .paintorder) as ExactScenePaintOrder?)?.rank ?? 0)
  }

  // The nearest positioned wrapper supplies the rank up to the next mounted parent.
  func mountedRank(_ id: UInt32, _ snapshot: Snapshot) -> CGFloat {
    guard !paintOrderNodes.isEmpty else { return 0 }
    var node = id
    var rank: CGFloat?
    while true {
      // UIKit inserts its preview beside the results. Only ranks inside that controller apply.
      if resultParent(self, node) != nil { return rank ?? 0 }
      if rank == nil, paintOrderNodes.contains(node) { rank = paintRank(node, snapshot) }
      guard let parent = UInt32(exactly: snapshot.parent(node)) else { return rank ?? 0 }
      if let owner = views[parent] {
        return (rank ?? 0) - ((owner as? SceneScroll)?.topPaintRank ?? 0)
      }
      node = parent
    }
  }

  @discardableResult
  func applyPaintOrder(_ id: UInt32, _ snapshot: Snapshot) -> CGFloat {
    let z = mountedRank(id, snapshot)
    #if NAVIGATION
      if let navView = navigation[id]?.view, navView.layer.zPosition != z {
        navView.layer.zPosition = z
      }
    #endif
    if let view = views[id], view.layer.zPosition != z { view.layer.zPosition = z }
    if let layer = layers[id], !groupedPaint(self, id), layer.zPosition != z {
      layer.zPosition = z
    }
    return z
  }

  @_transparent func independentPaint(_ id: UInt32) -> CALayer? {
    groupedPaint(self, id) ? nil : layers[id]
  }

  private func removePaintLayer(_ id: UInt32) {
    guard let layer = layers.removeValue(forKey: id) else { return }
    paintCache.removeValue(forKey: ObjectIdentifier(layer))
    detachBackgroundPaint(self, id)
    poolRemovedLayer(layer)
  }
  func style(_ id: UInt32) {
    guard let snapshot = snapshot, let n = snapshot.node(id) else { return }
    defer { paintGroupedLines(self, id) }
    defer { paintFitSheet(self, id) }
    defer { paintInspectorSheet(self, id) }
    defer { syncGradient(self, id, snapshot) }
    defer { boxShadowFaceHook(self, id) }
    let z = applyPaintOrder(id, snapshot)
    if let view = views[id] {
      if !(view is UILabel || view is SceneScroll) { clip(id, view) }
      if let control = view as? SceneControl {
        control.slop =
          (snapshot.row(id, .slop) as ExactSceneSlop?).map {
            UIEdgeInsets(
              top: -CGFloat($0.top), left: -CGFloat($0.left), bottom: -CGFloat($0.bottom),
              right: -CGFloat($0.right))
          } ?? .zero
      }
      applySelectableParagraph(self, id, view)
      if let label = view as? UILabel, !paragraphOwner(self, id) {
        let color = labelInk(snapshot.row(id, .textcolour))
        if label.textColor != color { label.textColor = color }
      }
    }
    func directBackground(_ color: UIColor?, _ radius: CGFloat = 0) {
      guard let view = views[id], view is SceneBox || view is UILabel else { return }
      let layer = view.layer
      if view is SceneBox {
        if view.backgroundColor != color { view.backgroundColor = color }
        if color == nil {
          if layer.backgroundColor != nil { layer.backgroundColor = nil }
          return
        }
      } else {
        let cg = color?.resolvedColor(with: traitCollection).cgColor
        if layer.backgroundColor != cg { layer.backgroundColor = cg }
        let clip = radius > 0 || clipsTextInk(self, id)
        if layer.masksToBounds != clip { layer.masksToBounds = clip }
      }
      if layer.cornerRadius != radius { layer.cornerRadius = radius }
      if radius > 0 && layer.cornerCurve != .circular { layer.cornerCurve = .circular }
    }
    guard var p: ExactScenePaint = snapshot.row(id, .paint) else {
      clearAccent(self, id)
      directBackground(nil)
      if views[id] != nil { removePaintLayer(id) }
      return clipPaintCorners(id, nil)
    }
    adjustInspectorPaint(self, id, &p)
    adjustSidebarPaint(self, id, &p)
    dimAccent(self, id, &p)
    let (fill, separator) = groupedColours(self, id, p)
    #if COLOUR_SCOPES
      let solidDirect = p.background_light == p.background_dark || views[id] is SceneBox
    #else
      let solidDirect = true
    #endif
    if solidDirect, let view = views[id], view is SceneBox || view is UILabel,
      !separateTextPaint(self, view), view.layer.mask == nil,
      p.top == 0 && p.right == 0 && p.bottom == 0 && p.left == 0
        && p.top_left_x == p.top_left_y && p.top_left_x == p.top_right_x
        && p.top_left_x == p.top_right_y && p.top_left_x == p.bottom_right_x
        && p.top_left_x == p.bottom_right_y && p.top_left_x == p.bottom_left_x
        && p.top_left_x == p.bottom_left_y
    {
      removePaintLayer(id)
      let r = min(CGFloat(max(0, p.top_left_x)), min(n.frame.width, n.frame.height) / 2)
      if let fill {
        directBackground(fill, r)
      } else {
        directBackground(dynamicColor(p.background_light, p.background_dark), r)
      }
      clipMaterialCornersHook(self, id, r > 0 ? view.layer : nil)
      return
    }
    directBackground(nil)
    let current = layers[id]
    let placed = placement(id)
    #if COLOUR_SCOPES
      let layer =
        (current as? ScopedPaintLayer) ?? (takePooledLayer() as? ScopedPaintLayer)
        ?? ScopedPaintLayer()
      let owner = views[id] ?? placed?.0 ?? self
      layer.traitOwner = owner
      // Before insertion, an inheriting view still reports the device scheme.
      let useSession = owner.superview == nil && owner.overrideUserInterfaceStyle == .unspecified
      let traits = useSession ? traitCollection : owner.traitCollection
      layer.paintedTraits = traits
    #else
      let layer = current ?? takePooledLayer() ?? CALayer()
      let traits = traitCollection
    #endif
    suppressLayerActions(layer)
    layers[id] = layer
    let grouped = groupPaint(self, layer, n, p)
    if !grouped { frameLayer(layer, placed?.1 ?? n.frame) }
    let scale = window?.screen.scale ?? UIScreen.main.scale
    // A border can create a sibling layer without a transform edit or a gesture tick.
    if !grouped, presentsTransforms(self), current !== layer, let view = views[id] {
      layer.transform = view.layer.transform
    }
    if layer.contentsScale != scale { layer.contentsScale = scale }
    if !grouped {
      if layer.zPosition != z { layer.zPosition = z }
      if let view = views[id], let parent = view.layer.superlayer {
        placeLayer(layer, below: view.layer, in: parent)
      }
    }
    paint(p, n.frame.size, on: layer, fill: fill, separator: separator, in: traits)
    clipPaintCorners(id, layer)
  }
  private func clipPaintCorners(_ id: UInt32, _ layer: CALayer?) {
    #if IMAGES
      (views[id] as? SceneImageView)?.clipCorners(from: layer)
    #endif
    clipVideoCornersHook(self, id, layer)
    clipNativeViewCornersHook(self, id, layer)
    clipMaterialCornersHook(self, id, layer)
    guard let scroll = views[id] as? SceneScroll else { return }
    scroll.updateBorder(id, layer, snapshot)
    clip(id, scroll)
  }
  func paintChildren(_ id: UInt32, in snapshot: Snapshot) -> [UInt32] {
    let raw = snapshot.children(id)
    guard raw.count > 1, !paintOrderNodes.isEmpty, raw.contains(where: paintOrderNodes.contains)
    else { return raw }
    return raw.sorted { paintRank($0, snapshot) < paintRank($1, snapshot) }
  }
  func mountOrder(_ roots: [UInt32]) -> [UInt32] {
    guard let snapshot = snapshot else { return [] }
    var (seen, result) = (Set<UInt32>(), [UInt32]())
    let scope = Set(roots)
    var stack = Array(
      roots.filter { snapshot.parent($0) < 0 || !scope.contains(UInt32(snapshot.parent($0))) }
        .reversed())
    while let id = stack.popLast() {
      guard seen.insert(id).inserted else { continue }
      result.append(id)
      stack.append(contentsOf: paintChildren(id, in: snapshot).reversed())
    }
    return result
  }
  func refreshDirectPaint(_ id: UInt32) {
    paintGroupedLines(self, id)
    paintFitSheet(self, id)
    paintInspectorSheet(self, id)
  }
  func refreshStyles() {
    for id in Set(views.keys).union(layers.keys) { style(id) }
    refreshRadioGroups(self)
    refreshHeaderGrounds(self)
    refreshMaterialAppearanceHook(self)
    refreshBoxShadowAppearanceHook(self)
    refreshMotionAppearanceHook(self)
  }
  func paint(
    _ p: ExactScenePaint, _ size: CGSize, on layer: CALayer, fill: UIColor? = nil,
    separator: UIColor? = nil, in appearance: UITraitCollection? = nil
  ) {
    let traits = appearance ?? traitCollection
    let scheme = traits.userInterfaceStyle.rawValue
    let colour: (UInt32, UInt32) -> UIColor = { self.packedColour($0, $1, in: traits) }
    let key = ObjectIdentifier(layer)
    let patterns = borderPatternsHook(self, p)
    let resolved = fill?.resolvedColor(with: traits).cgColor
    if let prev = paintCache[key], prev.size == size, prev.scheme == scheme,
      resolved == nil || layer.backgroundColor == resolved,
      prev.patterns == patterns, var a = Optional(prev.paint), var b = Optional(p),
      memcmp(&a, &b, MemoryLayout<ExactScenePaint>.size) == 0
    {
      return
    }
    paintCache[key] = (p, patterns, size, scheme)
    let (w, h) = (size.width, size.height)
    let widths = [p.top, p.right, p.bottom, p.left].map { CGFloat(max(0, $0)) }
    let (t, r, b, l) = (widths[0], widths[1], widths[2], widths[3])
    let radii = paintRadii(p)
    let colours = [
      (p.top_light, p.top_dark), (p.right_light, p.right_dark), (p.bottom_light, p.bottom_dark),
      (p.left_light, p.left_dark),
    ]
    let factor = radiusScale(radii, w, h)
    let stroke = borderStrokeHook(self, p, patterns, size, widths, radii)
    #if BOX_PAINT
      let halfShortest = min(w, h) / 2
      let sides = widths.indices.filter { widths[$0] > 0 }
      let (first, radius) = (sides.first ?? 0, radii.map(\.0).max()!)
      let scaled = radius * factor
      let native =
        scaled <= halfShortest.nextUp
        && (radius > 0 || ((t + b <= h || l + r == 0) && (l + r <= w || t + b == 0)))
        && (factor == 1 || widths.allSatisfy { $0 == t })
        && sides.allSatisfy { colours[$0] == colours[first] }
        && radii.allSatisfy { $0.0 == $0.1 && ($0.0 == 0 || $0.0 == radius) }
        && stroke == nil
      let uniform = native && widths.allSatisfy { $0 == t } && t <= halfShortest
      let ink =
        sides.isEmpty
        ? nil
        : separator?.resolvedColor(with: traits).cgColor
          ?? colour(colours[first].0, colours[first].1).cgColor
      layer.cornerRadius = native ? min(scaled, halfShortest) : 0
      if native {
        (layer.cornerCurve, layer.mask, layer.backgroundColor) = (
          .circular, nil, resolved ?? colour(p.background_light, p.background_dark).cgColor
        )
      }
      let old = layer.sublayers ?? []
      func place(_ parts: [CALayer]) { if old != parts { layer.sublayers = parts } }
      (layer.borderWidth, layer.borderColor, layer.maskedCorners) = (
        uniform ? t : 0, uniform ? ink : nil,
        boxCorners.indices.reduce(into: []) { if radii[$1].0 > 0 { $0.formUnion(boxCorners[$1]) } }
      )
      if uniform { return place([]) }
      if native && radius == 0 {
        let (top, bottom) = (min(t, max(0, h - b)), min(b, max(0, h - t)))
        let (left, right, middle) = (min(l, max(0, w - r)), min(r, max(0, w - l)), h - top - bottom)
        let rects = [
          CGRect(x: 0, y: 0, width: w, height: top),
          CGRect(x: w - right, y: top, width: right, height: middle),
          CGRect(x: 0, y: h - bottom, width: w, height: bottom),
          CGRect(x: 0, y: top, width: left, height: middle),
        ]
        return place(
          sides.enumerated().map { index, side in
            let edge =
              index < old.count && type(of: old[index]) == CALayer.self ? old[index] : CALayer()
            suppressLayerActions(edge)
            (edge.frame, edge.backgroundColor) = (rects[side], ink)
            return edge
          })
      }
      let useMask = !native
    #else
      let useMask = true
    #endif
    let pt: (CGFloat, CGFloat) -> CGPoint = CGPoint.init
    func path(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: Radii) -> CGPath {
      let s = radiusScale(r, w, h)
      return roundedBoxPath(x, y, w, h, r.map { ($0.0 * s, $0.1 * s) })
    }
    if useMask {
      let mask = CAShapeLayer()
      suppressLayerActions(mask)
      (mask.frame, mask.contentsScale, mask.path) = (
        layer.bounds, layer.contentsScale, path(0, 0, w, h, radii)
      )
      (layer.mask, layer.backgroundColor) = (
        mask, resolved ?? colour(p.background_light, p.background_dark).cgColor
      )
      layer.sublayers?.forEach { $0.removeFromSuperlayer() }
    }
    let innerRadii = insetRadii(radii, p, factor)
    let ring = CGMutablePath()
    if useMask {
      ring.addRect(CGRect(origin: .zero, size: size))
    } else {
      ring.addPath(path(0, 0, w, h, radii))
    }
    if w > l + r && h > t + b { ring.addPath(path(l, t, w - l - r, h - t - b, innerRadii)) }
    #if BOX_PAINT
      if native {
        let edge = (old.first?.mask == nil ? old.first as? CAShapeLayer : nil) ?? CAShapeLayer()
        suppressLayerActions(edge)
        (edge.frame, edge.contentsScale, edge.path, edge.fillRule, edge.fillColor) = (
          layer.bounds, layer.contentsScale, ring, .evenOdd, ink
        )
        return place([edge])
      }
    #endif
    let (across, down, rectangle) = (
      max(0.001, l + r), max(0.001, t + b), [pt(0, 0), pt(w, 0), pt(w, h), pt(0, h)]
    )
    let quads = [
      l + r == 0 ? rectangle : [pt(0, 0), pt(w, 0), pt(l * w / across, t * w / across)],
      t + b == 0 ? rectangle : [pt(w, 0), pt(w, h), pt(w - r * h / down, t * h / down)],
      l + r == 0 ? rectangle : [pt(w, h), pt(0, h), pt(l * w / across, h - b * w / across)],
      t + b == 0 ? rectangle : [pt(0, h), pt(0, 0), pt(l * h / down, t * h / down)],
    ]
    // A wedge reaches past the box's middle when it is wider than tall; each side stops at the opposite band.
    let rc: (CGFloat, CGFloat, CGFloat, CGFloat) -> CGRect = CGRect.init
    let own = [
      rc(0, 0, w, max(0, h - b)), rc(min(l, w), 0, max(0, w - l), h),
      rc(0, min(t, h), w, max(0, h - t)), rc(0, 0, max(0, w - r), h),
    ]
    for i in 0..<4 where widths[i] > 0 {
      let (e, c, g) = (CAShapeLayer(), CAShapeLayer(), CGMutablePath())
      suppressLayerActions(e)
      suppressLayerActions(c)
      g.addLines(between: quads[i])
      g.closeSubpath()
      for x in [e, c] {
        (x.frame, x.bounds, x.contentsScale) = (own[i], own[i], layer.contentsScale)
      }
      (e.masksToBounds, e.path, e.fillRule, c.path, e.mask, e.fillColor) = (
        true, ring, .evenOdd, g, c, colour(colours[i].0, colours[i].1).cgColor
      )
      stroke?(i, e, c)
      layer.addSublayer(e)
    }
  }
}
@MainActor func opaqueGroundColor(of layer: CALayer, in traits: UITraitCollection) -> UIColor? {
  if let view = layer.delegate as? UIView, let bg = view.backgroundColor {
    let style = view.overrideUserInterfaceStyle
    let effective: UITraitCollection
    if style == .unspecified {
      let light = bg.resolvedColor(with: UITraitCollection(userInterfaceStyle: .light)).cgColor
      let dark = bg.resolvedColor(with: UITraitCollection(userInterfaceStyle: .dark)).cgColor
      if light.alpha == 1 && dark.alpha == 1 { return bg }
      effective = traits
    } else if #available(iOS 17, *) {
      effective = traits.modifyingTraits { $0.userInterfaceStyle = style }
    } else {
      effective = UITraitCollection(traitsFrom: [
        traits, UITraitCollection(userInterfaceStyle: style),
      ])
    }
    let resolved = bg.resolvedColor(with: effective).cgColor
    return resolved.alpha == 1 ? UIColor(cgColor: resolved) : nil
  }
  guard let fill = layer.backgroundColor, fill.alpha == 1 else { return nil }
  return UIColor(cgColor: fill)
}
private func rgbaColor(_ n: UInt32) -> UIColor {
  UIColor(
    red: CGFloat(n >> 24 & 255) / 255, green: CGFloat(n >> 16 & 255) / 255,
    blue: CGFloat(n >> 8 & 255) / 255, alpha: CGFloat(n & 255) / 255)
}
typealias Radii = [(CGFloat, CGFloat)]

private func isRounded(_ radius: (CGFloat, CGFloat)) -> Bool { radius.0 > 0 || radius.1 > 0 }
private func boundsClip(_ r: CGRect, _ inner: Radii?, _ s: CGSize) -> (
  radius: CGFloat, corners: CACornerMask
)? {
  func matches(_ clip: CGFloat, _ size: CGFloat) -> Bool {
    clip == size || clip * 16 == (size * 16).rounded()
  }
  guard r.origin == .zero, matches(r.width, s.width), matches(r.height, s.height) else {
    return nil
  }
  guard let inner, let radius = inner.map(\.0).max() else { return (0, []) }
  guard inner.allSatisfy({ $0 == ($0.0 > 0 ? (radius, radius) : (0, 0)) }),
    radius <= min(s.width, s.height) / 2
  else { return nil }
  return (radius, CACornerMask(inner.indices.filter { inner[$0].0 > 0 }.map { boxCorners[$0] }))
}
private func paintRadii(_ p: ExactScenePaint) -> Radii {
  [
    (p.top_left_x, p.top_left_y), (p.top_right_x, p.top_right_y),
    (p.bottom_right_x, p.bottom_right_y), (p.bottom_left_x, p.bottom_left_y),
  ].map { (CGFloat(max(0, $0.0)), CGFloat(max(0, $0.1))) }
}
func radiusScale(_ r: Radii, _ w: CGFloat, _ h: CGFloat) -> CGFloat {
  let x = max(r[0].0 + r[1].0, r[3].0 + r[2].0)
  let y = max(r[0].1 + r[3].1, r[1].1 + r[2].1)
  return min(1, x > 0 ? w / x : 1, y > 0 ? h / y : 1)
}
func insetRadii(_ r: Radii, _ p: ExactScenePaint, _ scale: CGFloat) -> Radii {
  r.indices.map { i in
    let x = i == 0 || i == 3 ? p.left : p.right
    let y = i < 2 ? p.top : p.bottom
    return (
      max(0, r[i].0 * scale - CGFloat(max(0, x))), max(0, r[i].1 * scale - CGFloat(max(0, y)))
    )
  }
}
func roundedBoxPath(
  _ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: Radii
) -> CGPath {
  let factor = radiusScale(r, w, h)
  let b = UIBezierPath()
  func corner(_ x: CGFloat, _ y: CGFloat, from start: CGPoint, to end: CGPoint) {
    func offset(_ v: CGPoint, _ scale: CGFloat) -> CGPoint {
      CGPoint(x: x + v.x * scale, y: y + v.y * scale)
    }
    let control = factor * (1 - 0.552284749831)
    b.addLine(to: offset(start, factor))
    b.addCurve(
      to: offset(end, factor), controlPoint1: offset(start, control),
      controlPoint2: offset(end, control))
  }
  let (x1, y1) = (x + w, y + h)
  b.move(to: CGPoint(x: x + r[0].0 * factor, y: y))
  corner(x1, y, from: .init(x: -r[1].0, y: 0), to: .init(x: 0, y: r[1].1))
  corner(x1, y1, from: .init(x: 0, y: -r[2].1), to: .init(x: -r[2].0, y: 0))
  corner(x, y1, from: .init(x: r[3].0, y: 0), to: .init(x: 0, y: -r[3].1))
  corner(x, y, from: .init(x: 0, y: r[0].1), to: .init(x: r[0].0, y: 0))
  b.close()
  return b.cgPath
}
private func clipVideoCornersHook(_: some UIView, _: UInt32, _: CALayer?) {}
private func clipNativeViewCornersHook(_: some UIView, _: UInt32, _: CALayer?) {}
private func isVideoViewHook(_: some UIView, _: UIView) -> Bool { false }
private func isNativeViewHook(_: some UIView, _: UIView) -> Bool { false }
private func isVectorViewHook(_: some UIView, _: UIView) -> Bool { false }
private func hasReorderGrips(_: some UIView) -> Bool { false }
private func hasGlassRoom(_: (some UIView)?) -> Bool { false }
private func clipMaterialCornersHook(_: some UIView, _: UInt32, _: CALayer?) {}
private func paintInspectorSheet(_: some UIView, _: UInt32) {}
private func paintFitSheet(_: some UIView, _: UInt32) {}
private func refreshRadioGroups(_: some UIView) {}
private func refreshHeaderGrounds(_: some UIView) {}
private func refreshMaterialAppearanceHook(_: some UIView) {}
private func presentsTransforms(_: some UIView) -> Bool { false }
private func boxShadowFaceHook(_: some UIView, _: UInt32) {}
private func outerShadowLayers(_: some UIView, _: UInt32) -> [CALayer] { [] }
private func refreshBoxShadowAppearanceHook(_: some UIView) {}
private func refreshMotionAppearanceHook(_: some UIView) {}
private func notifyScrollRebalanceImages(_: some UIView) {}
private func paragraphOwner(_: some UIView, _: UInt32) -> Bool { false }
private func isNativeViewContainer(_: some UIView) -> Bool { false }
private func isInlineLabel(_: some UIView) -> Bool { false }
private func localDropHit(_: some UIView, clipped: Bool) -> Bool? { nil }
private func resolvingLocalDrop(_: some UIView) -> Bool { false }

private func detachBackgroundPaint(_: some UIView, _: UInt32) {}

private func applySelectableParagraph(_: some UIView, _: UInt32, _: UIView) {}
private func refreshGradientForTraits(_: some UIView) {}
private func syncGradient(_: some UIView, _: UInt32, _: Snapshot) {}
private func separateTextPaint(_: some UIView, _: UIView) -> Bool { false }
private func clipsTextInk(_: some UIView, _: UInt32) -> Bool { false }

typealias LayerPaint = (paint: ExactScenePaint, patterns: UInt32, size: CGSize, scheme: Int)
typealias BorderStroke = (Int, CAShapeLayer, CAShapeLayer) -> Void

private func borderPatternsHook(_: some UIView, _: ExactScenePaint) -> UInt32 { 0 }

private func borderStrokeHook(
  _: some UIView, _: ExactScenePaint, _: UInt32, _: CGSize, _: [CGFloat], _: Radii
) -> BorderStroke? { nil }
private func adjustInspectorPaint(_: some UIView, _: UInt32, _: inout ExactScenePaint) {}

private func adjustSidebarPaint(_: some UIView, _: UInt32, _: inout ExactScenePaint) {}

private func clearAccent(_: some UIView, _: UInt32) {}
private func dimAccent(_: some UIView, _: UInt32, _: inout ExactScenePaint) {}
private func resultParent(_: some UIView, _: UInt32) -> UIView? { nil }
private func paintGroupedLines(_: some UIView, _: UInt32) {}
private func groupedColours(_: some UIView, _: UInt32, _: ExactScenePaint) -> (UIColor?, UIColor?) {
  (nil, nil)
}

@inline(__always) private func stripClipWidth<T: UIView>(_: T, _ width: CGFloat) -> CGFloat {
  width
}
@MainActor private func hasMenuInteraction(_: some UIView) -> Bool { false }
@_transparent func groupedPaint(_: some UIView, _: UInt32) -> Bool { false }
@inline(__always) private func groupPaint(
  _: some UIView, _: CALayer, _: ExactSceneNode, _: ExactScenePaint
) -> Bool { false }
