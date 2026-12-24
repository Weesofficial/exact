import UIKit

// Folding can turn the interface while switching to a different display.
func rotatesViewport(from old: CGSize, to size: CGSize, transform: CGAffineTransform) -> Bool {
  !transform.isIdentity && old.width == size.height && old.height == size.width
}

#if SCROLL && VIEWPORT
  private func sameLayoutLength(_ value: CGFloat, _ edge: CGFloat) -> Bool {
    (value * 64).rounded() == (edge * 64).rounded()
  }

  private func endRevealActive(_: some UIScrollView) -> Bool { false }

  extension UIScrollView {
    fileprivate var halfPixel: CGFloat { 0.5 / max(1, traitCollection.displayScale) }
    fileprivate var readerIsMoving: Bool {
      if isDragging || isDecelerating || endRevealActive(self) { return true }
      if #available(iOS 17.4, *) { return isScrollAnimating }
      return false
    }
    fileprivate var canRestoreReader: Bool { !isTracking && !readerIsMoving }
  }

  class ViewportScroll: ViewportScrollBase {
    fileprivate weak var insetOwner: SessionView?

    private func horizontalTravel(_ inset: UIEdgeInsets) -> CGFloat {
      max(0, contentSize.width + inset.left + inset.right - bounds.width)
    }

    #if FIELD
      private(set) var animatedReveal = CGRect.null
    #endif

    // During a fold UITextField can still request its old width. UIKit
    // will animate past the document edge even after the new frame fits.
    override func scrollRectToVisible(_ rect: CGRect, animated: Bool) {
      let width = contentSize.width
      let clampWidth =
        !rect.isEmpty && width > 0 && horizontalTravel(adjustedContentInset) == 0
        && (rect.minX < 0 || rect.maxX > width)
      let target =
        clampWidth ? CGRect(x: 0, y: rect.origin.y, width: width, height: rect.size.height) : rect
      #if FIELD
        animatedReveal = animated ? rect : .null
      #endif
      super.scrollRectToVisible(target, animated: animated)
    }

    // The document keeps the safe width. Only the native window on it widens.
    fileprivate(set) var stripInsets = UIEdgeInsets.zero

    // A split can withdraw its side bands before the window narrows. UIKit
    // clamps to the wider interim clip. Follow that clamp only while the
    // document and the reader's position agree with it.
    fileprivate var stripReader: (size: CGSize, x: CGFloat, end: Bool, expected: CGFloat)?

    fileprivate func rememberStripReader(_ position: ViewportScrollInsets.Position) {
      let x = max(0, position.offset.x + position.leading.x)
      stripReader = (contentSize, x, position.right, x)
    }

    // On the first resize that permits scrolling, UIKit can follow either end.
    // Keep the top row. Record the horizontal clamp so a later swipe wins.
    override var frame: CGRect {
      get { super.frame }
      set {
        let previous = super.frame
        let fitted =
          newValue.height < previous.height && contentOffset.y == -adjustedContentInset.top
          && bounds.maxY >= contentSize.height + adjustedContentInset.bottom
        let leavingFit =
          stripReader?.expected == 0 && stripInsets == .zero
          && bounds.width >= contentSize.width && newValue.width < bounds.width
        super.frame = newValue
        if fitted, canRestoreAutomatic, contentOffset.y > -adjustedContentInset.top,
          abs(bounds.maxY - contentSize.height - adjustedContentInset.bottom) <= 0.5
        {
          contentOffset.y = -adjustedContentInset.top
        }
        #if NAV_CHROME
          // UIKit can host a large title inside its list while it extends under the bar.
          // Let the bar place the title again when the list moves below it.
          if previous.minY != newValue.minY, let host = insetOwner, let id = UInt32(exactly: tag),
            let route = host.scrollInsets.routes[id] ?? nil, let entry = host.entryByNode[route],
            let controller = host.controllers[entry.visit],
            let bar = controller.navigationController?.navigationBar,
            bar.prefersLargeTitles, controller.contentScrollView(for: .top) === self
          {
            bar.setNeedsLayout()
          }
        #endif
        if leavingFit && canRestoreAutomatic {
          stripReader?.expected = contentOffset.x + adjustedContentInset.left
        }
      }
    }

    fileprivate var canRestoreAutomatic: Bool {
      canRestoreReader && contentInsetAdjustmentBehavior == .automatic
    }

    fileprivate func stripPosition(
      _ sides: UIEdgeInsets, _ previous: inout ViewportScrollInsets.Position?
    ) {
      guard sides != stripInsets || stripReader != nil else { return }
      guard canRestoreAutomatic else {
        // An unchanged report can arrive during a bounce at the last card.
        if sides != stripInsets || contentInsetAdjustmentBehavior != .automatic {
          stripReader = nil
        }
        return
      }
      if stripReader == nil, stripInsets != .zero && sides == .zero, let position = previous {
        rememberStripReader(position)
      } else if var saved = stripReader {
        let inset = adjustedContentInset
        let limit = horizontalTravel(inset)
        saved.expected = min(saved.expected, limit)
        // When every card fits, the measured span can omit trailing padding.
        // Require the original extent again as soon as there is travel.
        let fits =
          limit == 0 && saved.size.width <= bounds.width
          && contentSize.width < saved.size.width && contentSize.height == saved.size.height
        guard saved.size == contentSize || fits,
          abs(contentOffset.x + inset.left - saved.expected) <= halfPixel
        else {
          stripReader = nil
          return
        }
        // A partial clamp can look like an intentional stop at the end.
        let nearEnd = !saved.end && saved.x >= limit - halfPixel
        if sides == .zero || limit < saved.x || nearEnd {
          let reachable = saved.end ? limit : min(saved.x, limit)
          // An inset exchange still needs the original edge choice.
          let moved = !sameLayoutLength(reachable, saved.expected)
          saved.expected = reachable
          stripReader = saved
          guard moved || previous != nil else { return }
        } else {
          stripReader = nil
        }
        var position = previous ?? .init(self)
        position.offset.x = saved.x - position.leading.x
        position.left = false
        position.right = saved.end
        previous = position
      }
    }

    func stripFrame(_ rect: CGRect) -> CGRect {
      if scrollBorder(self) > 0 { return rect }
      if stripInsets == .zero, stripReader == nil {
        // A compact gallery can lose all travel on rotation without ever
        // gaining side insets. Sample it before UIKit clamps the origin.
        guard rect.width != bounds.width, contentSize.height <= bounds.height else { return rect }
        let fitting =
          rect.width < bounds.width && contentSize.width == bounds.width && contentOffset.x == 0
        let scrolled = contentSize.width > bounds.width && contentOffset.x > 0
        guard fitting || scrolled, let owner = insetOwner, usesScrollPadding(owner),
          adjustedContentInset.left == 0, adjustedContentInset.right == 0
        else { return rect }
      }
      let next = extendedFrame(rect)
      guard next.width != bounds.width else { return next }
      // Sample before a wider clip hides a swipe or a narrower clip hides the end.
      if !canRestoreAutomatic {
        stripReader = nil
        return next
      }
      if let saved = stripReader {
        let inset = adjustedContentInset
        let expected = min(saved.expected, horizontalTravel(inset))
        guard abs(contentOffset.x + inset.left - expected) > halfPixel else { return next }
      }
      rememberStripReader(.init(self))
      return next
    }

    private func extendedFrame(_ rect: CGRect) -> CGRect {
      CGRect(
        x: rect.minX - stripInsets.left, y: rect.minY,
        width: rect.width + stripInsets.left + stripInsets.right, height: rect.height)
    }

    fileprivate func extendStrip(_ sides: UIEdgeInsets) {
      let rect = frame.inset(by: stripInsets)
      stripInsets = sides
      frame = extendedFrame(rect)
    }

    override var accessibilityFrame: CGRect {
      get {
        guard let window, let owner = insetOwner, let id = UInt32(exactly: tag),
          owner.views[id] === self
        else { return super.accessibilityFrame }
        // Indicators keep the full obstruction even when document padding
        // pays for it. Ignore other indicator margins and refresh space.
        let extra = owner.scrollInsets.applied[id]?.indicators ?? .zero
        let safe = safeAreaInsets
        func edge(_ local: CGFloat, _ reported: CGFloat) -> CGFloat {
          automaticallyAdjustsScrollIndicatorInsets ? local + reported : max(local, reported)
        }
        let inset = UIEdgeInsets(
          top: edge(safe.top, extra.top), left: edge(safe.left, extra.left),
          bottom: edge(safe.bottom, extra.bottom), right: edge(safe.right, extra.right))
        guard inset != .zero else { return super.accessibilityFrame }
        let port = bounds.inset(by: inset)
        guard port.size.width > 0, port.size.height > 0 else { return .zero }
        return UIAccessibility.convertToScreenCoordinates(convert(port, to: window), in: window)
      }
      set { super.accessibilityFrame = newValue }
    }
  }

  // A search field in chrome or over a sibling list can move the safe
  // area before the keyboard frame arrives. UIKit clamps the list then.
  @MainActor
  struct SearchListOrigin {
    weak var scroll: UIScrollView?
    weak var field: UITextField?
    let size: CGSize
    let y: CGFloat

    init?(_ view: UIScrollView) {
      guard view.canRestoreReader,
        ViewportScrollInsets.Position(view).bottom
      else { return nil }
      scroll = view
      size = view.contentSize
      y = view.contentOffset.y
    }
  }

  private func scrollPolicyHook(_: some UIView, _: UInt32) -> ViewportScrollInsets.Policy? { nil }

  struct ViewportScrollInsets {
    var cover = false
    // UIKit can clamp the offset as soon as the document shrinks. Record
    // edge attachment against the old extent, before assigning contentSize.
    struct Position {
      var offset: CGPoint
      let leading: CGPoint
      let size: CGSize
      let height, frameY: CGFloat
      let atBottom, sameCardsAtEnd: Bool
      var top, bottom, left, right: Bool
      @MainActor init(
        _ scroll: UIScrollView, sameChildren: Bool = false, destination: CGPoint? = nil
      ) {
        offset = destination ?? scroll.contentOffset
        let inset = scroll.adjustedContentInset
        leading = CGPoint(x: inset.left, y: inset.top)
        size = scroll.contentSize
        height = scroll.bounds.height
        frameY = scroll.frame.minY
        let tolerance = scroll.halfPixel
        top = offset.y <= -inset.top + tolerance
        atBottom = offset.y >= size.height + inset.bottom - height - tolerance
        bottom = !top && atBottom
        left = offset.x <= -inset.left + tolerance
        right = !left && offset.x >= size.width + inset.right - scroll.bounds.width - tolerance
        sameCardsAtEnd =
          right && sameChildren && sameLayoutLength(size.height, height)
          && (scroll as? ViewportScroll)?.stripReader?.end != false
      }

      // UIKit may already have moved both axes. Keep the original reading
      // on the untouched axis, including its attachment to an edge.
      init(horizontal x: Self, vertical y: Self) {
        offset = CGPoint(x: x.offset.x, y: y.offset.y)
        leading = CGPoint(x: x.leading.x, y: y.leading.y)
        size = CGSize(width: x.size.width, height: y.size.height)
        height = y.height
        frameY = y.frameY
        atBottom = y.atBottom
        top = y.top
        bottom = y.bottom
        left = x.left
        right = x.right
        sameCardsAtEnd = x.sameCardsAtEnd
      }
    }
    struct Policy: Equatable {
      var mode: UIScrollView.ContentInsetAdjustmentBehavior?
      var automaticIndicators = true
      var content = UIEdgeInsets.zero
      var vertical = UIEdgeInsets.zero
      var horizontal = UIEdgeInsets.zero
    }
    static func add(_ a: UIEdgeInsets, _ b: UIEdgeInsets, replacing old: UIEdgeInsets = .zero)
      -> UIEdgeInsets
    {
      UIEdgeInsets(
        top: a.top + (b.top - old.top), left: a.left + (b.left - old.left),
        bottom: a.bottom + (b.bottom - old.bottom), right: a.right + (b.right - old.right))
    }
    struct Contribution: Equatable {
      var policy: Policy?
      var content = UIEdgeInsets.zero
      var indicators = UIEdgeInsets.zero
      var visibleTracks: UIEdgeInsets?
      var padding = UIEdgeInsets.zero
      var reorder = ReorderClearance(edges: .zero)
      // Indicator adjustment can change without moving the keyboard.
      var keyboardDepth: Float = 0
      var keyboard: Bool { keyboardDepth > 0 }

      // Keep the obstruction itself available to accessibility, even when
      // the author positions the indicator tracks independently.
      private func track(_ margin: UIEdgeInsets?) -> UIEdgeInsets {
        let edges = visibleTracks ?? indicators
        guard let margin else { return edges }
        return policy?.automaticIndicators == true
          ? ViewportScrollInsets.add(edges, margin) : margin
      }

      @MainActor func replace(_ old: Contribution, on scroll: UIScrollView) {
        if content != old.content {
          scroll.contentInset = ViewportScrollInsets.add(
            scroll.contentInset, content, replacing: old.content)
        }
        let vertical = track(policy?.vertical)
        let horizontal = track(policy?.horizontal)
        let priorVertical = old.track(old.policy?.vertical)
        let priorHorizontal = old.track(old.policy?.horizontal)
        if vertical != priorVertical {
          scroll.verticalScrollIndicatorInsets = ViewportScrollInsets.add(
            scroll.verticalScrollIndicatorInsets, vertical, replacing: priorVertical)
        }
        if horizontal != priorHorizontal {
          scroll.horizontalScrollIndicatorInsets = ViewportScrollInsets.add(
            scroll.horizontalScrollIndicatorInsets, horizontal, replacing: priorHorizontal)
        }
      }
    }
    var applied: [UInt32: Contribution] = [:]
    var beforeWindowChange: [UInt32: Position] = [:]
    struct InspectorReader {
      let id: UInt32
      let visit: UInt64
      let y: CGFloat
      var expected: CGFloat
      let followsEnd: Bool
    }
    var inspectorReader: InspectorReader?
    var floatingSearch: [UInt32: SearchListOrigin] = [:]
    // A nil route names scrolls directly in the window's viewport.
    var routes: [UInt32: UInt32?] = [:]
    var scrolls: [UInt32?: Set<UInt32>] = [:]
    var mounted: [UInt32: Bool] = [:]  // true for the first policy assignment
    mutating func locate(_ id: UInt32, route: UInt32?) {
      let previous = routes[id]
      guard previous != .some(route) else { return }
      floatingSearch[id] = nil
      routes[id] = .some(route)
      if let previous { unlink(id, from: previous) }
      scrolls[route, default: []].insert(id)
      if mounted[id] == nil { mounted[id] = previous == nil }
    }
    mutating func remove(_ id: UInt32) -> Contribution? {
      if let route = routes.removeValue(forKey: id) { unlink(id, from: route) }
      floatingSearch[id] = nil
      mounted.removeValue(forKey: id)
      beforeWindowChange.removeValue(forKey: id)
      if inspectorReader?.id == id { inspectorReader = nil }
      return applied.removeValue(forKey: id)
    }
    private mutating func unlink(_ id: UInt32, from route: UInt32?) {
      scrolls[route]?.remove(id)
      if scrolls[route]?.isEmpty == true { scrolls.removeValue(forKey: route) }
    }
  }
  extension SessionView {
    // A swipe or animation can return to the clamp before the next inset report.
    // Count only travel through the document, ignoring elastic overscroll.
    func readerScrolled(_ scroll: ViewportScroll, from old: CGPoint, to current: CGPoint) {
      let strip = old.x != current.x && scroll.stripReader != nil
      let inspector = old.y != current.y && scrollInsets.inspectorReader != nil
      guard strip || inspector, scroll.readerIsMoving,
        let id = UInt32(exactly: scroll.tag), views[id] === scroll
      else { return }
      let inset = scroll.adjustedContentInset
      func moved(_ a: CGFloat, _ b: CGFloat, _ low: CGFloat, _ high: CGFloat) -> Bool {
        max(low, min(high, a)) != max(low, min(high, b))
      }
      let size = scroll.contentSize
      let port = scroll.bounds.size
      if strip && moved(old.x, current.x, -inset.left, size.width + inset.right - port.width) {
        scroll.stripReader = nil
      }
      if inspector, scrollInsets.inspectorReader?.id == id,
        moved(old.y, current.y, -inset.top, size.height + inset.bottom - port.height)
      {
        scrollInsets.inspectorReader = nil
      }
    }

    func acceptScrollMovement(
      _ scroll: UIScrollView, id: UInt32, from current: CGPoint, clamp: (CGPoint) -> CGPoint
    ) {
      // Settling an elastic edge alone does not select a different card or row.
      let before = clamp(current)
      let after = clamp(scroll.contentOffset)
      let axes: UInt32 = (before.x == after.x ? 0 : 1) | (before.y == after.y ? 0 : 2)
      if axes != 0 { acceptScrollPosition(scroll, id: id, axes: axes) }
    }

    // During a smooth write UIKit still reports the starting offset.
    func acceptScrollPosition(
      _ scroll: UIScrollView, id: UInt32, axes: UInt32, destination: CGPoint? = nil
    ) {
      if let prior = scrollInsets.beforeWindowChange[id] {
        let current = ViewportScrollInsets.Position(scroll, destination: destination)
        scrollInsets.beforeWindowChange[id] = .init(
          horizontal: axes & 1 != 0 ? current : prior,
          vertical: axes & 2 != 0 ? current : prior)
      }
      // At an exact fit UIKit can follow either edge when the sidebar
      // returns. Keep the accepted position even if the offset did not move.
      if axes & 1 != 0, let strip = scroll as? ViewportScroll, strip.stripReader != nil {
        strip.rememberStripReader(.init(strip, destination: destination))
      }
      if axes & 2 != 0 {
        if scrollInsets.inspectorReader?.id == id { scrollInsets.inspectorReader = nil }
        // A new bottom request can coincide with UIKit’s clamp before the keyboard arrives.
        scrollInsets.floatingSearch[id] = nil
        _ = takeSearchOrigin(self, id, scroll)
      }
    }

    func rememberFloatingSearch(_ field: UITextField) {
      scrollInsets.floatingSearch.removeAll(keepingCapacity: true)
      guard field.returnKeyType == .search,
        let ids = scrollInsets.scrolls[scrollOwner(field).route]
      else { return }
      for id in ids {
        guard scrollInsets.applied[id]?.keyboard != true,
          let scroll = views[id] as? UIScrollView,
          overlays(field, scroll),
          var origin = SearchListOrigin(scroll)
        else { continue }
        origin.field = field
        scrollInsets.floatingSearch[id] = origin
      }
    }
    private func overlays(_ field: UITextField, _ scroll: UIScrollView) -> Bool {
      scroll.window === field.window && !scroll.isHidden && !field.isDescendant(of: scroll)
        && scroll.bounds.intersects(field.convert(field.bounds, to: scroll))
    }
    private func takeFloatingSearch(_ id: UInt32, _ scroll: UIScrollView) -> CGFloat? {
      guard let saved = scrollInsets.floatingSearch.removeValue(forKey: id),
        saved.scroll === scroll, saved.size == scroll.contentSize,
        let field = saved.field, field.isFirstResponder, field.returnKeyType == .search,
        let key = UInt32(exactly: field.tag), views[key] === field,
        scrollInsets.routes[id] == .some(scrollOwner(field).route), overlays(field, scroll)
      else { return nil }
      return saved.y
    }
    func retireScrollInset(_ id: UInt32, _ view: UIView?, keepingDisplay: Bool) {
      let port = view as? ViewportScroll
      port?.insetOwner = nil
      port?.stripReader = nil
      let old = scrollInsets.remove(id)
      guard !keepingDisplay, let scroll = view as? UIScrollView else { return }
      if let port, port.stripInsets != .zero { port.extendStrip(.zero) }
      if let old { ViewportScrollInsets.Contribution().replace(old, on: scroll) }
      if let policy = old?.policy {
        if !policy.automaticIndicators { scroll.automaticallyAdjustsScrollIndicatorInsets = true }
        if policy.mode != nil { scroll.contentInsetAdjustmentBehavior = .automatic }
      }
      setHeaderCredit(scroll, 0)
    }
    func locateScrollInset(_ id: UInt32, under parent: UIView) {
      guard let scroll = views[id] as? UIScrollView, !(scroll is UITextView) else { return }
      let route = scrollOwner(parent, detached: scrollInsets.routes[id] ?? nil).route
      locateScrollInset(id, scroll, route)
    }
    private func locateScrollInset(_ id: UInt32, _ scroll: UIScrollView, _ route: UInt32?) {
      if let previous = scrollInsets.routes[id], previous != route {
        _ = takeSearchOrigin(self, id, scroll)
      }
      if let port = scroll as? ViewportScroll, port.insetOwner !== self { port.insetOwner = self }
      scrollInsets.locate(id, route: route)
    }
    // Setting the frame can shift a list as it leaves a bar or clamp an
    // inspector with unchanged rows. Keep any sample from before growth.
    func recordScrollFrame(
      _ id: UInt32, _ scroll: UIScrollView,
      _ positions: inout [UInt32: ViewportScrollInsets.Position]
    ) {
      guard positions[id] == nil else { return }
      var needed = (scrollInsets.applied[id]?.content ?? .zero) != .zero
      #if NAV_CHROME
        if !needed, let route = scrollInsets.routes[id] ?? nil, entryByNode[route]?.column == 3 {
          needed = chrome(route)?.scroll == id
        }
      #endif
      if needed { positions[id] = .init(scroll) }
    }
    private typealias ScrollOwner = (route: UInt32?, results: Bool, page: UIView?)
    private func scrollOwner(_ parent: UIView?, detached: UInt32? = nil) -> ScrollOwner {
      #if NAV_CHROME
        var ancestor = parent
        while let view = ancestor, view !== self {
          // A result controller keeps its source route when it moves over another page.
          if let route = searchScrollRoute(view) { return (route, true, nil) }
          if let content = view as? SceneContent {
            return (UInt32(exactly: content.tag), false, content)
          }
          ancestor = view.superview
        }
        // A detached group has no new owner. Only reaching the session
        // establishes a move into the document.
        return (ancestor == nil ? detached : nil, false, ancestor)
      #else
        return (nil, false, self)
      #endif
    }
    private func reconcileScrollRoute(_ id: UInt32, _ scroll: UIScrollView, _ registered: UInt32?)
      -> ScrollOwner
    {
      let owner = scrollOwner(scroll.superview, detached: registered)
      if owner.route != registered { locateScrollInset(id, scroll, owner.route) }
      return owner
    }
    #if NAV_CHROME
      private func hasScrollInsetBar(_ route: UInt32?) -> Bool {
        if let route, let bar = chrome(route) { return bar.bar != 2 }
        return false
      }

      // A sheet can reflow through a wide split before UIKit attaches its
      // inspector. The shorter list clamps interior readers and the end alike.
      private func inspectorPosition(
        _ id: UInt32, _ scroll: UIScrollView, _ route: UInt32?,
        _ prior: ViewportScrollInsets.Position, _ old: UIEdgeInsets, _ padding: UIEdgeInsets
      ) -> ViewportScrollInsets.Position? {
        let held = scrollInsets.inspectorReader
        let reflow = prior.size.width != scroll.contentSize.width
        let resized = reflow || prior.height != scroll.bounds.height
        guard resized || held?.id == id else { return nil }
        if held?.id == id { scrollInsets.inspectorReader = nil }
        guard let route,
          let entry = entryByNode[route], chrome(route)?.scroll == id,
          scroll.canRestoreReader
        else { return nil }
        // UIKit may already have changed the adjusted inset. A reader at
        // the previous end can now look like an interior reader.
        let tolerance = scroll.halfPixel
        let distance = prior.offset.y + prior.leading.y
        let saved: ViewportScrollInsets.InspectorReader? = held.flatMap { reader in
          guard reader.id == id, reader.visit == entry.visit else { return nil }
          let atExpected = abs(distance - reader.expected) < tolerance
          let clamped = prior.atBottom && distance <= reader.expected + tolerance
          return clamped || atExpected ? reader : nil
        }
        if !reflow {
          let growth = padding.top - old.top + padding.bottom - old.bottom
          guard scroll.contentSize.height == prior.size.height + growth else { return nil }
        }
        if !resized {
          guard entry.column == 3 else { return nil }
          scrollInsets.inspectorReader = saved
        } else if entry.column == 3 {
          let y = saved?.y ?? distance
          let inset = scroll.adjustedContentInset
          let end = scroll.contentSize.height + inset.bottom - scroll.bounds.height
          let limit = max(0, end + inset.top)
          if y > limit + tolerance, saved != nil || scroll.contentOffset.y >= end - tolerance {
            scrollInsets.inspectorReader = .init(
              id: id, visit: entry.visit, y: y, expected: limit,
              followsEnd: limit > tolerance || (saved?.followsEnd ?? prior.bottom))
          }
        } else if entry.modal_group == 0 {
          return nil
        }
        // UIKit can shrink the range from the top without clamping the
        // offset. An offset past the new end also counts as at the bottom.
        guard let held = saved else { return nil }
        var target = prior
        target.top = false
        target.offset.y = held.y - prior.leading.y
        target.bottom = !resized && held.followsEnd
        return target
      }
    #else
      private func hasScrollInsetBar(_ route: UInt32?) -> Bool { false }
    #endif
    private func stripSides(
      _ strip: ViewportScroll, _ lists: [UInt32: UIEdgeInsets]?, _ page: UIView?
    ) -> UIEdgeInsets {
      guard let listSides = lists, scrollBorder(strip) == 0,
        strip.contentInsetAdjustmentBehavior == .automatic, strip.transform.isIdentity
      else { return .zero }
      let rect = strip.frame.inset(by: strip.stripInsets)
      guard strip.contentSize.width > rect.width,
        strip.clipsToBounds, strip.layer.mask == nil, strip.layer.cornerRadius == 0,
        let group = strip.superview
      else { return .zero }
      var ancestor: UIView? = group
      while let view = ancestor, view !== self {
        guard view.transform.isIdentity, view.layer.mask == nil else { return .zero }
        let band: UIEdgeInsets
        if let parent = view as? UIScrollView {
          guard let id = UInt32(exactly: parent.tag), views[id] === parent,
            parent.contentSize.width <= parent.bounds.width,
            let safe = listSides[id]
          else { return .zero }
          band = safe
        } else if view === page {
          band = view.safeAreaInsets
        } else {
          if view.clipsToBounds { return .zero }
          ancestor = view.superview
          continue
        }
        let local = group.convert(rect, to: view)
        guard sameLayoutLength(local.minX, band.left),
          sameLayoutLength(view.bounds.width - local.maxX, band.right)
        else { return .zero }
        return UIEdgeInsets(top: 0, left: band.left, bottom: 0, right: band.right)
      }
      return .zero
    }

    // Apply the change in our contribution, retaining the scroll view's own
    // content and indicator insets. Keep a scrolled reader on the same row.
    func applyReportedInsets(
      _ positions: [UInt32: ViewportScrollInsets.Position] = [:], within owner: UIView? = nil,
      policies: Set<UInt32> = []
    ) {
      guard let revision = snapshot?.header.revision, revision != 0 else { return }
      // A strip reads its parent's adjusted insets. Apply the list's side credit
      // first, even when UIKit has just withdrawn its own horizontal adjustment.
      var listSides: [UInt32: UIEdgeInsets] = [:]
      var strips: [(UInt32, UInt32?, ViewportScroll, ExactScrollClearance)] = []
      for (id, registered) in scrollInsets.routes {
        guard let scroll = views[id] as? UIScrollView, !(scroll is UITextView) else { continue }
        // A pane can move a mounted group without remounting its scroll views.
        if let owner, !scroll.isDescendant(of: owner) { continue }
        let measured = usesScrollPadding(self) ? scrollPaddingHook(self, revision, id) : nil
        if usesScrollPadding(self) && measured == nil { continue }
        if let measured,
          measured.credit.left <= 0, measured.credit.right <= 0,
          let strip = scroll as? ViewportScroll, strip.contentSize.height <= strip.bounds.height,
          strip.stripInsets != .zero || strip.contentSize.width > strip.bounds.width
        {
          strips.append((id, registered, strip, measured))
          continue
        }
        apply(id, registered, scroll, measured)
      }
      for (id, registered, strip, measured) in strips {
        apply(id, registered, strip, measured, lists: listSides)
      }
      func apply(
        _ id: UInt32, _ registered: UInt32?, _ scroll: UIScrollView,
        _ measured: ExactScrollClearance?, lists: [UInt32: UIEdgeInsets]? = nil
      ) {
        let (route, results, page) = reconcileScrollRoute(id, scroll, registered)
        let updatePolicy =
          route != registered || scrollInsets.mounted[id] == false || policies.contains(id)
        let reported = scrollTermsHook(self, revision, id)
        if usesScrollTerms(self) && reported == nil { return }
        let terms = reported ?? ExactScrollTerms()
        let old = scrollInsets.applied[id] ?? .init()
        let policy = scrollPolicyHook(self, id)
        let modeChanged = policy?.mode != old.policy?.mode
        let automatic = policy?.automaticIndicators ?? true
        if policy?.automaticIndicators != old.policy?.automaticIndicators,
          scroll.automaticallyAdjustsScrollIndicatorInsets != automatic
        {
          scroll.automaticallyAdjustsScrollIndicatorInsets = automatic
        }
        let padding =
          measured.map {
            UIEdgeInsets(
              top: CGFloat($0.padding.top), left: CGFloat($0.padding.left),
              bottom: CGFloat($0.padding.bottom), right: CGFloat($0.padding.right))
          } ?? .zero
        let marginChanged = (policy?.content ?? .zero) != (old.policy?.content ?? .zero)
        let leadingChanged = padding.left != old.padding.left || padding.top != old.padding.top
        let beforeExchange = marginChanged && leadingChanged ? scroll.adjustedContentInset : nil
        // A reported band can transfer to UIKit in the same pass. Resolve
        // the origin only once, after the final contribution is known.
        var returning =
          updatePolicy || modeChanged
          ? setScrollPolicy(scroll, id, route, positions[id], policy?.mode, modeChanged) : nil
        var overlap = terms.overlap
        let border = Float(scrollBorder(scroll))
        if border > 0 {
          overlap.top = max(0, overlap.top - border)
          overlap.left = max(0, overlap.left - border)
          overlap.bottom = max(0, overlap.bottom - border)
          overlap.right = max(0, overlap.right - border)
        }
        #if NAV_CHROME
          // Before the first sheet report this is the presenting window's overlap.
          if scroll.window == nil, awaitingSheetBounds(route) { overlap = .init() }
          // A sheet can report its insets before it has received its width.
          // Only the attached column can recover travel from clearance alone.
          let attached =
            scrollInsets.inspectorReader?.id == id
            && route.flatMap({ entryByNode[$0] })?.column == 3
          if let prior = positions[id] ?? (attached ? .init(scroll) : nil),
            let target = inspectorPosition(id, scroll, route, prior, old.padding, padding)
          {
            returning = target
          }
          defer {
            if let reader = scrollInsets.inspectorReader, reader.id == id,
              attached || positions[id] != nil
            {
              let inset = scroll.adjustedContentInset
              let limit = max(
                0, scroll.contentSize.height + inset.top + inset.bottom - scroll.bounds.height)
              scrollInsets.inspectorReader?.expected =
                reader.followsEnd ? limit : min(limit, reader.y)
            }
          }
        #endif
        if marginChanged, returning == nil {
          returning = positions[id] ?? .init(scroll)
        }
        if owner != nil && updatePolicy { scrollInsets.mounted[id] = nil }
        defer {
          if let returning {
            restoreScrollOrigin(scroll, returning, rebase: true)
          }
        }
        var resizedStrip = false
        if measured != nil, let port = scroll as? ViewportScroll {
          let sides = stripSides(port, lists, page)
          let changing = sides != port.stripInsets
          if changing {
            returning =
              scrollInsets.beforeWindowChange.removeValue(forKey: id)
              ?? returning ?? positions[id] ?? .init(scroll)
          }
          if border > 0 {
            // Mount already used the padding box. Retire the previous extension
            // without shrinking the new frame or remembering a clamped reader.
            port.stripReader = nil
            port.stripInsets = .zero
          } else {
            port.stripPosition(sides, &returning)
          }
          // The document grows before the pane. A later sample sees the
          // old end as an interior offset when the same cards get taller.
          if let prior = positions[id], prior.sameCardsAtEnd, port.canRestoreAutomatic,
            port.bounds.height > prior.height,
            sameLayoutLength(port.contentSize.height, port.bounds.height),
            port.contentSize.width > prior.size.width
          {
            port.stripReader = nil
            resizedStrip = true
            returning = prior
          }
          if sides != port.stripInsets { port.extendStrip(sides) }
          // A plain group can stop UIKit's propagation. Use the same
          // remainder as a controller, including the indicator allowance.
          overlap.left = max(overlap.left, Float(sides.left))
          overlap.right = max(overlap.right, Float(sides.right))
        }
        let bottom = max(overlap.bottom, terms.keyboard.bottom - terms.reach.bottom - border)
        let before = scroll.adjustedContentInset
        let own = scroll.contentInset
        let safe = scroll.safeAreaInsets
        // UIKit can reserve refresh space in addition to the safe area.
        // Only the safe portion pays down the controller's contribution.
        func remainder(_ covered: UIEdgeInsets, trimExcess: Bool = false) -> UIEdgeInsets {
          func edge(_ reported: Float, _ native: CGFloat) -> CGFloat {
            let paid = max(0, native)
            // The report crossed the bridge as a Float. A matching edge
            // belongs entirely to UIKit, including its fractional part.
            if reported == Float(paid) { return 0 }
            let difference = CGFloat(reported) - paid
            return trimExcess ? difference : max(0, difference)
          }
          return UIEdgeInsets(
            top: edge(overlap.top, covered.top), left: edge(overlap.left, covered.left),
            bottom: edge(bottom, covered.bottom), right: edge(overlap.right, covered.right))
        }
        let native = UIEdgeInsets(
          top: min(safe.top, before.top - own.top), left: min(safe.left, before.left - own.left),
          bottom: min(safe.bottom, before.bottom - own.bottom),
          right: min(safe.right, before.right - own.right))
        // A sibling can retain a larger safe area from its previous bar.
        // Only an explicit adjustment mode caps it at the owner's band.
        let trimExcess = policy?.mode != nil
        var content = remainder(native, trimExcess: trimExcess)
        var deducted = UIEdgeInsets.zero
        if let measured {
          let paid = measured.credit
          // Document padding already moves the rows. Credit it only against
          // the matching safe area, leaving indicators and refresh space intact.
          func credit(_ value: Float, _ overlap: Float, _ native: CGFloat) -> CGFloat {
            min(CGFloat(value), trimExcess ? CGFloat(overlap) : max(CGFloat(overlap), native))
          }
          deducted = UIEdgeInsets(
            top: credit(paid.top, overlap.top, native.top),
            left: credit(paid.left, overlap.left, native.left),
            bottom: credit(paid.bottom, bottom, native.bottom),
            right: credit(paid.right, overlap.right, native.right))
          content = ViewportScrollInsets.add(content, .zero, replacing: deducted)
        }
        #if NAV_CHROME
          // The named scroller starts under a clear bar. Count its top band
          // once, even when document padding has already paid part of it.
          if let route, let bar = chrome(route),
            bar.mode == 2, bar.scroll == id, bar.bar != 2
          {
            deducted.top = max(CGFloat(overlap.top), native.top)
            content.top = -max(0, native.top)
          }
        #endif
        if let policy {
          let margin = policy.content
          content = ViewportScrollInsets.add(content, margin)
          // A negative margin changes travel but cannot expose a covered edge.
          if overlap.top > 0 { deducted.top -= min(0, margin.top) }
          if overlap.left > 0 { deducted.left -= min(0, margin.left) }
          if bottom > 0 { deducted.bottom -= min(0, margin.bottom) }
          if overlap.right > 0 { deducted.right -= min(0, margin.right) }
        }
        let covered = scroll.automaticallyAdjustsScrollIndicatorInsets ? safe : .zero
        let indicators = remainder(covered)
        var next = ViewportScrollInsets.Contribution(
          policy: policy, content: content, indicators: indicators, padding: padding,
          reorder: ReorderClearance(edges: deducted),
          keyboardDepth: bottom > overlap.bottom ? bottom : 0)
        // During a fold the window can shrink before its page. Only the
        // native band on the overhanging side belongs to the old display.
        if automatic, indicators.left > 0 || indicators.right > 0, let page,
          let window = scroll.window, page.bounds.width > window.bounds.width
        {
          let frame = page.convert(page.bounds, to: window)
          let port = scroll.convert(scroll.bounds, to: window)
          let band = page.safeAreaInsets
          let display = window.safeAreaInsets
          let half = scroll.halfPixel
          var visible = indicators
          if frame.width > window.bounds.width + half, frame.maxX > window.bounds.maxX + half,
            abs(CGFloat(overlap.right) - band.right + max(0, frame.maxX - port.maxX)) <= half
          {
            let depth = display.right - max(0, window.bounds.maxX - port.maxX)
            visible.right = min(visible.right, max(0, depth - covered.right))
          }
          if frame.width > window.bounds.width + half, frame.minX < window.bounds.minX - half,
            abs(CGFloat(overlap.left) - band.left + max(0, port.minX - frame.minX)) <= half
          {
            let depth = display.left - max(0, port.minX - window.bounds.minX)
            visible.left = min(visible.left, max(0, depth - covered.left))
          }
          if visible != indicators { next.visibleTracks = visible }
        }
        // Padding can trade places with native clearance without changing
        // the applied contribution. The pin still needs the credited amount.
        defer { setHeaderCredit(scroll, deducted.top) }
        // Share this list's local edges only after its own credit has settled.
        var after = before
        defer {
          if let paid = measured?.credit, scrollInsets.routes.count > 1,
            paid.left > 0 || paid.right > 0,
            sameLayoutLength(after.left, 0), sameLayoutLength(after.right, 0),
            sameLayoutLength(CGFloat(paid.left), safe.left),
            sameLayoutLength(CGFloat(paid.right), safe.right)
          {
            listSides[id] = safe
          }
        }
        guard old != next else {
          if returning != nil { refitScrollWidth(self, scroll, id) }
          return
        }
        var position =
          scrollInsets.beforeWindowChange.removeValue(forKey: id) ?? returning ?? positions[id]
          ?? .init(scroll)
        // Measure before applying the inset. Pinning the footer to the
        // new edge can push the editor past UIKit’s reveal target.
        let reveal =
          next.keyboard
          ? prepareEditorReveal(
            self, scroll, old.keyboard ? CGFloat(old.keyboardDepth) : nil, CGFloat(bottom))
          : nil
        if position.bottom, reveal != nil, next.keyboardDepth > old.keyboardDepth {
          position.offset.y = scroll.contentOffset.y
          position.bottom = false
        }
        defer { reveal?() }
        scrollInsets.applied[id] = next == .init() ? nil : next
        next.replace(old, on: scroll)
        after = scroll.adjustedContentInset
        if after.left != before.left || after.right != before.right || marginChanged {
          refitScrollWidth(self, scroll, id)
        }
        guard next.content != old.content || padding != old.padding else { return }
        let rebase = returning != nil
        returning = nil
        let floatingY = next.keyboard && !old.keyboard ? takeFloatingSearch(id, scroll) : nil
        let searchY =
          terms.keyboard.bottom > 0 && content.bottom > old.content.bottom
          ? takeSearchOrigin(self, id, scroll) ?? floatingY : nil
        var shift = CGPoint(x: padding.left - old.padding.left, y: padding.top - old.padding.top)
        // Clearance alone keeps the last item visible. Appending content
        // leaves the reader in place unless a list requests a new position.
        let width = position.size.width + shift.x + (padding.right - old.padding.right)
        let height = position.size.height + shift.y + (padding.bottom - old.padding.bottom)
        if position.right && scroll.contentSize.width > width && !resizedStrip {
          position.right = false
        }
        if position.bottom && scroll.contentSize.height > height { position.bottom = false }
        // During a move the owner can briefly replace UIKit's share of a bar.
        // Follow UIKit's offset unless padding or a bar credit pays for that edge.
        func followsNative(_ prior: CGFloat, _ next: CGFloat, _ paid: CGFloat) -> Bool {
          prior == next || (paid == 0 && prior >= 0 && next >= 0)
        }
        if !rebase {
          if shift.x == 0 && followsNative(old.content.left, content.left, padding.left) {
            shift.x = position.leading.x - before.left
          }
          // UIKit may have shifted the origin before we turn off inset adjustment.
          let followTop = shift.y != 0 || followsNative(old.content.top, content.top, padding.top)
          if followTop {
            // The result controller moves between stacks without changing
            // routes. Its title can disappear for one report during the move.
            if results, old.content.top != content.top, !marginChanged,
              old.padding.top == 0, padding.top == 0
            {
              shift.y = position.leading.y - after.top
            } else {
              shift.y += position.leading.y - before.top
              // A list moving below a bar can trade its top inset for frame origin.
              let released = old.content.top - content.top
              if shift.y == 0, content.top >= 0, released > 0 {
                let moved = scroll.frame.minY - position.frameY
                if moved > 0, abs(released - moved) < scroll.halfPixel { shift.y = released }
              }
            }
          }
        }
        restoreScrollOrigin(
          scroll, position, rebase: rebase, shift: shift, searchY: searchY,
          beforeExchange: beforeExchange)
      }
      if owner == nil { scrollInsets.mounted.removeAll(keepingCapacity: true) }
    }
    func applyScrollInsets(
      cover: Bool, barChanges: [UInt32], positions: [UInt32: ViewportScrollInsets.Position] = [:],
      checkRoutes: Bool = false
    ) {
      // A cover viewport owns safe-area placement even on hosts that also
      // report scroll terms. Avoid applying UIKit's automatic inset twice.
      if usesScrollTerms(self) && !cover && !scrollInsets.cover {
        return applyReportedInsets(positions)
      }
      var affected = Set(scrollInsets.mounted.keys)
      if cover != scrollInsets.cover {
        for (route, ids) in scrollInsets.scrolls where !hasScrollInsetBar(route) {
          affected.formUnion(ids)
        }
      }
      for route in barChanges where cover || scrollInsets.cover {
        if let ids = scrollInsets.scrolls[route] { affected.formUnion(ids) }
      }
      scrollInsets.cover = cover
      if (snapshot?.header.revision ?? 0) != 0,
        usesScrollTerms(self)
          || (usesScrollPadding(self) && (cover || !scrollInsets.applied.isEmpty))
      {
        return applyReportedInsets(positions, policies: affected)
      }
      // A moved ancestor can leave a list outside the mount and bar sets.
      if checkRoutes {
        for (id, registered) in scrollInsets.routes {
          guard let scroll = views[id] as? UIScrollView, !(scroll is UITextView) else { continue }
          if reconcileScrollRoute(id, scroll, registered).route != registered {
            affected.insert(id)
          }
        }
      }
      for id in affected {
        guard let scroll = views[id] as? UIScrollView, !(scroll is UITextView),
          let route = scrollInsets.routes[id]
        else { continue }
        if let previous = setScrollPolicy(scroll, id, route, positions[id]) {
          restoreScrollOrigin(scroll, previous, rebase: true)
        }
      }
      scrollInsets.mounted.removeAll(keepingCapacity: true)
    }
    private func setScrollPolicy(
      _ scroll: UIScrollView, _ id: UInt32, _ route: UInt32?,
      _ saved: ViewportScrollInsets.Position?,
      _ authored: UIScrollView.ContentInsetAdjustmentBehavior? = nil, _ changed: Bool = false
    ) -> ViewportScrollInsets.Position? {
      let cover = scrollInsets.cover
      let never = cover && !hasScrollInsetBar(route)
      let policy = authored ?? (never ? .never : .automatic)
      let mount = scrollInsets.mounted[id]
      let write = mount == true || scroll.contentInsetAdjustmentBehavior != policy
      // A route can change its leading clearance even with the same policy.
      let rebase = mount == false || (mount == nil && write && (changed || policy == .automatic))
      let previous = rebase ? (saved ?? .init(scroll)) : nil
      guard write else { return previous }
      scroll.contentInsetAdjustmentBehavior = policy
      #if DEVELOPMENT
        operationWork["scroll-inset-writes", default: 0] += 1
      #endif
      return previous
    }
    func restoreBarReader(_ scroll: UIScrollView, _ prior: ViewportScrollInsets.Position) {
      guard prior.size.height == scroll.contentSize.height else { return }
      let live = ViewportScrollInsets.Position(scroll)
      let lost = prior.offset.y + prior.leading.y - live.offset.y - live.leading.y
      if prior.bottom ? !live.bottom : lost > scroll.halfPixel {
        restoreScrollOrigin(scroll, prior, rebase: true, keepingX: live.offset.x)
      }
    }
    private func restoreScrollOrigin(
      _ scroll: UIScrollView, _ position: ViewportScrollInsets.Position,
      rebase: Bool, shift: CGPoint = .zero, searchY: CGFloat? = nil,
      beforeExchange: UIEdgeInsets? = nil, keepingX: CGFloat? = nil
    ) {
      // Leave active scrolling to UIKit, including elastic offsets.
      guard scroll.canRestoreReader else { return }
      let after = scroll.adjustedContentInset
      var offset = position.offset
      if rebase {
        // Where padding moves the document, keep only UIKit’s movement
        // before the exchange. Elsewhere keep the distance from rest.
        let before = beforeExchange ?? after
        offset.x += position.leading.x - (shift.x == 0 ? after.left : before.left)
        offset.y += position.leading.y - (shift.y == 0 ? after.top : before.top)
      }
      // Moving clearance into the document shifts every row. Keep the
      // reading position independent of that shift on both axes.
      func resolve(_ value: CGFloat, _ start: Bool, _ end: Bool, _ low: CGFloat, _ high: CGFloat)
        -> CGFloat
      {
        start ? low : max(low, end ? high : min(high, value))
      }
      let origin = position.bottom ? searchY : nil
      let restored = CGPoint(
        x: keepingX
          ?? resolve(
            offset.x + shift.x, position.left, position.right,
            -after.left, scroll.contentSize.width + after.right - scroll.bounds.width),
        y: resolve(
          (origin ?? offset.y) + shift.y, position.top,
          position.bottom && origin == nil,
          -after.top, scroll.contentSize.height + after.bottom - scroll.bounds.height))
      let current = scroll.contentOffset
      if !sameLayoutLength(restored.x, current.x) || !sameLayoutLength(restored.y, current.y) {
        scroll.contentOffset = restored
        // A page can narrow before its rail. Account for our own move
        // to the interim end when checking for a subsequent swipe.
        if position.right && keepingX == nil {
          (scroll as? ViewportScroll)?.stripReader?.expected = restored.x + after.left
        }
        #if DEVELOPMENT
          if rebase { operationWork["scroll-origin-writes", default: 0] += 1 }
        #endif
      }
    }
  }
#endif
@MainActor func setViewportAck(_ host: SessionView, _ handler: SceneAckHandler?) {
  host.acknowledgeViewport = handler
}

private func flushResizedPages(_: some UIView) {}
private func reportKeyboardPages(_: some UIView) -> Bool { false }
@MainActor func resizingColumns(_ view: SessionView) -> Bool { view.resizingWindow }

extension SessionView {
  func flushWindowResize() {
    guard viewportUpdatePending, !applyingFieldRevision else { return }
    // The hinge can still hold a revision. Moving bars and dialogs can defer it.
    acknowledgeViewport?(acknowledgement, .beforeWaiting)
    guard acknowledgement == nil, session != nil else { return }
    resizingWindow = true
    defer { resizingWindow = false }
    publishPendingViewport()
    flushResizedPages(self)
  }

  var viewportCover: Bool {
    session.map(exact_session_viewport_cover) ?? false
  }
  func fitViewport(cover: Bool) {
    let chain = sequence(first: self as UIResponder, next: \.next)
    (chain.first { $0 is ScreenController } as? ScreenController)?.fitViewport(self, cover: cover)
  }

  func prepareOpeningViewport() -> String? {
    fitViewport(cover: viewportCover)
    prepareFoldHost(self)
    layoutIfNeeded()
    return reportViewport(publish: false)
  }

  func scheduleViewportUpdate() {
    #if SCROLL
      // UIKit can move any port with native adjustment before the window
      // sample settles. Keep the first position of each padded document.
      if usesScrollPadding(self), !scrollInsets.applied.isEmpty,
        scrollInsets.beforeWindowChange.isEmpty, safeAreaInsets != viewportInsets
      {
        for (id, value) in scrollInsets.applied where value.padding != .zero {
          guard let scroll = views[id] as? UIScrollView,
            scroll.contentInsetAdjustmentBehavior != .never, scroll.canRestoreReader
          else { continue }
          scrollInsets.beforeWindowChange[id] = .init(scroll)
        }
      }
    #endif
    guard !viewportUpdatePending else { return }
    viewportUpdatePending = true
    DispatchQueue.main.async { [weak self] in self?.publishPendingViewport() }
  }

  // Layout in the keyboard's animation has sized the view and its pages. Publish them inside it.
  func publishKeyboardResize() {
    // Only a height change belongs to the keyboard. Let rotation and new safe areas settle.
    guard !applyingFieldRevision, contentRect.width == viewport.width, settleWaitingRevision(),
      reportKeyboardPages(self) || contentRect.height != viewport.height
    else { return }
    publishPendingViewport(forKeyboard: true)
    if acknowledgement == nil { take() }
    // The window's revision can place a navigation root. Measure its page again.
    layoutIfNeeded()
    if reportKeyboardPages(self), settleWaitingRevision() { take() }
  }

  // The field's focus can have published a revision that still waits for its frame. An invalid
  // observer means that its acknowledgement is running. Do not enter it again.
  private func settleWaitingRevision() -> Bool {
    if let held = acknowledgement, CFRunLoopObserverIsValid(held) {
      UIView.performWithoutAnimation { acknowledgeViewport?(held, .beforeWaiting) }
    }
    return acknowledgement == nil
  }

  func publishPendingViewport(forKeyboard: Bool = false) {
    guard viewportUpdatePending || forKeyboard else { return }
    if !forKeyboard {
      window?.layoutIfNeeded()
      layoutIfNeeded()
    }
    viewportUpdatePending = false
    #if SCROLL
      defer { scrollInsets.beforeWindowChange.removeAll(keepingCapacity: true) }
    #endif
    #if RESIDENT
      guard hostStarted, snapshot?.header.revision != 0 else { return }
    #endif
    if let error = reportViewport(publish: true) { return refuse(error) }
    if sampleViewGeometry(self) { take() }
  }

  private func reportViewport(publish: Bool) -> String? {
    guard let session, window != nil else {
      return publish ? nil : "attach the session view to a window before opening"
    }
    // Flushing layout before reading view-local insets lets two rotations restore the held pair.
    let (size, insets) = (contentRect.size, safeAreaInsets)
    let font = Float(
      UIFont.preferredFont(forTextStyle: .body, compatibleWith: traitCollection).pointSize)
    guard size.width > 0, size.height > 0 else {
      return publish ? nil : "lay out a positive viewport before opening"
    }
    let changed = size != viewport || font != self.font || insets != viewportInsets
    let sample = ExactSafeAreaInsets(
      top: Float(insets.top), right: Float(insets.right),
      bottom: Float(insets.bottom), left: Float(insets.left))
    #if DEVELOPMENT
      if changed { operationWork["viewport-updates", default: 0] += 1 }
    #endif
    let response = sendViewportSample(self, session, size, font, sample, changed)
    guard let result = response else { return nil }
    guard result >= 0 else { return sessionError() }
    let previous = viewport
    viewport = size
    self.font = font
    viewportInsets = insets
    if publish && result > 0 {
      if previous != size { sampleSheetPresenter(self) }
      take()
    }
    if publish && previous != size && rotatingFrom == nil && acknowledgement == nil {
      settleWindowPlacement(self, from: previous)
    }
    if publish { refreshScrollTerms(self) }
    return nil
  }
}

// Default zero-cost viewport sample hooks when `FoldHost.swift` is not linked (`P9`).
// Plans that select fold/env/regions emit concrete `SessionView` overrides in `Links.swift`.
private func prepareFoldHost(_: some UIView) {}
private func sampleSheetPresenter(_: some UIView) {}
private func settleWindowPlacement(_: some UIView, from _: CGSize) {}

@inline(__always)
private func sendViewportSample<T: UIView>(
  _: T,
  _ session: UnsafeMutableRawPointer,
  _ size: CGSize,
  _ font: Float,
  _ insets: ExactSafeAreaInsets,
  _ changed: Bool
) -> Int32? {
  guard changed else { return nil }
  return exact_session_resize_with_insets(
    session, Float(size.width), Float(size.height), font, insets)
}

@inline(__always) func refreshScrollTerms<T: UIView>(_: T, within: UIView? = nil) {}
private func usesScrollTerms(_: some UIView) -> Bool { false }
private func scrollBorder<T>(_: T?) -> CGFloat { 0 }
private func scrollTermsHook(_: some UIView, _: UInt64, _: UInt32) -> ExactScrollTerms? { nil }
private func prepareEditorReveal(_: some UIView, _: UIScrollView, _: CGFloat?, _: CGFloat) -> (
  () -> Void
)? { nil }
private func takeSearchOrigin(_: some UIView, _: UInt32, _: UIScrollView) -> CGFloat? { nil }
private func setHeaderCredit(_: some UIScrollView, _: CGFloat) {}
@inline(__always) func usesScrollPadding<T: UIView>(_: T) -> Bool { false }
private func scrollPaddingHook(_: some UIView, _: UInt64, _: UInt32) -> ExactScrollClearance? {
  nil
}

private func searchScrollRoute<T: UIView>(_ view: T) -> UInt32? { nil }

private func sampleViewGeometry(_: some UIView) -> Bool { false }
private func refitScrollWidth(_: some UIView, _: UIScrollView, _: UInt32) {}

@MainActor
func isFixedCoverViewport(_ session: SessionView) -> Bool {
  session.bounds.size == session.viewport && session.viewportCover
}
