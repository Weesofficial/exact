import UIKit

extension SessionView {
  // Resolve relative movement against UIKit's live offset, including any
  // earlier commands in this batch. Insets extend the reachable range.
  private func scrollElement(_ batch: ArraySlice<(UInt32, UInt32)>) {
    guard batch.count == 3, let (tag, id) = batch.first, tag == 54,
      let (xTag, x) = batch.dropFirst().first, xTag == 55, let (yTag, y) = batch.last, yTag == 56,
      let snapshot, let target = snapshot.node(id), target.flags & SceneFlag.scrolls != 0,
      !snapshot.inert(id), let scroll = views[id] as? UIScrollView, !scroll.isHidden,
      scroll.window != nil
    else { return }
    let dx = CGFloat(Float(bitPattern: x))
    let dy = CGFloat(Float(bitPattern: y))
    guard dx.isFinite, dy.isFinite else { return }
    moveScroll(scroll, id: id) { current, _, _ in
      (current.x + dx, current.y + dy)
    }
  }

  // An outer scroll view needs the inner destination even during an animation.
  @discardableResult private func moveScroll(
    _ scroll: UIScrollView, id: UInt32, kind: UInt32 = 0,
    target: (CGPoint, CGSize, UIEdgeInsets) -> (CGFloat?, CGFloat?)
  ) -> CGPoint {
    let current = scroll.contentOffset
    let port = scroll.bounds.size
    let inset = scroll.adjustedContentInset
    let (x, y) = target(current, port, inset)
    let size = scroll.contentSize
    func clamp(_ point: CGPoint) -> CGPoint {
      CGPoint(
        x: max(-inset.left, min(point.x, size.width + inset.right - port.width)),
        y: max(-inset.top, min(point.y, size.height + inset.bottom - port.height)))
    }
    var next = clamp(CGPoint(x: x ?? current.x, y: y ?? current.y))
    // Nearest leaves an already visible axis alone, even during a bounce.
    if x == nil { next.x = current.x }
    if y == nil { next.y = current.y }
    guard next != current else { return current }
    let animated = kind >= 32 && !UIAccessibility.isReduceMotionEnabled
    if animated && kind & 3 == 2 && retargetEnd(scroll, next) { return next }
    scroll.setContentOffset(next, animated: animated)
    if !animated { acceptScrollMovement(scroll, id: id, from: current, clamp: clamp) }
    return next
  }

  // Hosts link only the viewport, list and animation hooks their commands use.
  @inline(__always) private func acceptScrollMovement<T>(
    _ scroll: T, id: UInt32, from: CGPoint, clamp: (CGPoint) -> CGPoint
  ) {}

  @inline(__always) private func restoreRowOffset<T>(_ scroll: T, _ rect: CGRect, _ kind: UInt32) {}

  private func retargetEnd(_: some UIScrollView, _: CGPoint) -> Bool { false }

  // Insets precede their reveal in the acknowledged batch. Looking up the scene
  // parents also supports a target that UIKit paints without a separate view.
  func revealElement(_ batch: ArraySlice<(UInt32, UInt32)>) {
    if batch.last?.0 == 56 { return scrollElement(batch) }
    guard let (kind, id) = batch.last, let snapshot, let target = snapshot.node(id),
      !snapshot.inert(id)
    else { return }
    var owner: UInt32 = 0
    var edges: [UInt32: UIEdgeInsets] = [:]
    for (tag, bits) in batch.dropLast() {
      let value = CGFloat(Int32(bitPattern: bits)) / 64
      switch tag {
      case 48: owner = bits
      case 49: edges[owner, default: .zero].top = value
      case 50: edges[owner, default: .zero].right = value
      case 51: edges[owner, default: .zero].bottom = value
      case 52: edges[owner, default: .zero].left = value
      default: return
      }
    }
    var rect = target.frame
    if let margin = edges[id] {
      rect.origin.x -= margin.left
      rect.origin.y -= margin.top
      rect.size.width = max(0, rect.width + margin.left + margin.right)
      rect.size.height = max(0, rect.height + margin.top + margin.bottom)
    }

    var parent = snapshot.parent(id)
    while let key = UInt32(exactly: parent) {
      guard self.snapshot === snapshot, let ancestor = snapshot.node(key) else { return }
      if ancestor.flags & SceneFlag.scrolls != 0 {
        guard let scroll = views[key] as? UIScrollView, !scroll.isHidden,
          scroll.window != nil
        else { return }
        if kind >= Float.leastNormalMagnitude.bitPattern {
          return restoreRowOffset(scroll, rect, kind)
        }
        let padding = edges[key] ?? .zero
        let border = scrollBorder(scroll)
        let local = rect.offsetBy(dx: -border, dy: -border)
        // Padding can pay part of a safe edge. It obscures the row but does
        // not increase the scroll view's native content range.
        let credit = reorderCredit(self, key)
        let next = moveScroll(scroll, id: key, kind: kind) { current, port, inset in
          let x = revealOffset(
            current.x, port.width,
            inset.left, inset.right, credit.left, credit.right, padding.left, padding.right,
            local.minX, local.maxX, (kind >> 2) & 3)
          let y = revealOffset(
            current.y, port.height,
            inset.top, inset.bottom, credit.top, credit.bottom, padding.top, padding.bottom,
            local.minY, local.maxY, kind & 3)
          return (x, y)
        }
        rect = rect.offsetBy(dx: -next.x, dy: -next.y)
      }
      rect = rect.offsetBy(dx: CGFloat(ancestor.x), dy: CGFloat(ancestor.y))
      parent = snapshot.parent(key)
    }
  }
}

private func scrollBorder<T>(_: T?) -> CGFloat { 0 }
private func revealOffset(
  _ current: CGFloat, _ size: CGFloat, _ low: CGFloat, _ high: CGFloat,
  _ leadingCredit: CGFloat, _ trailingCredit: CGFloat, _ start: CGFloat, _ end: CGFloat,
  _ minEdge: CGFloat, _ maxEdge: CGFloat, _ alignment: UInt32
) -> CGFloat? {
  let inset = low + leadingCredit
  let port = max(0, size - inset - high - trailingCredit)
  let spare = max(0, port - (maxEdge - minEdge))
  let scale = start + end > spare ? spare / (start + end) : 1
  let lo = minEdge - start * scale - inset
  let hi = maxEdge + end * scale - inset
  switch alignment {
  case 0: return lo
  case 1: return (lo + hi - port) / 2
  case 2: return hi - port
  default:
    let before = lo < current
    let after = hi > current + port
    if before == after { return nil }
    return before == (hi - lo <= port) ? lo : hi - port
  }
}
