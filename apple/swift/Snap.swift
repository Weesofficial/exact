import UIKit

class SnapScroll: SnapScrollBase {
  var snapDragOrigin: CGPoint?
  var snapSettle: (release: CGPoint, target: CGPoint)?

  // A coasting scroller claims a touch before the finger shows a direction. A vertical scroller
  // inside a horizontal one tracks that touch too. UIKit keeps it still during a sideways drag.
  @objc(gestureRecognizer:shouldRecognizeSimultaneouslyWithGestureRecognizer:)
  func sharesCoastingPan(_ pan: UIGestureRecognizer, _ other: UIGestureRecognizer) -> Bool {
    guard pan === panGestureRecognizer, let outer = other.view as? SnapScroll,
      other === outer.panGestureRecognizer, outer.isDecelerating, isDescendant(of: outer)
    else { return false }
    return gestureScrollAxes(self) == 2 && gestureScrollAxes(outer) == 1
  }
}

@MainActor func beginSnapDrag(_ host: SessionView, _ scroll: UIScrollView) {
  guard let view = scroll as? SnapScroll else { return }
  var origin = scroll.contentOffset
  if view.isDecelerating, let (release, target) = view.snapSettle {
    // Count an interrupted stop once, only on axes still travelling toward it.
    func resume(_ start: CGFloat, _ now: CGFloat, _ end: CGFloat) -> CGFloat {
      (start < now && now < end) || (end < now && now < start) ? end : now
    }
    origin.x = resume(release.x, origin.x, target.x)
    origin.y = resume(release.y, origin.y, target.y)
  }
  view.snapSettle = nil
  view.snapDragOrigin = origin
  #if !os(tvOS)
    let id = UInt32(clamping: scroll.tag)
    let inset = scroll.adjustedContentInset
    var pages = false
    if let scene = host.snapshot, let port: ExactSceneSnapPort = scene.row(id, .snapport),
      inset.left == 0, inset.right == 0, scroll.maximumZoomScale == 1,
      scroll.contentSize.height + inset.top + inset.bottom <= scroll.bounds.height + 0.5
    {
      let credit = reorderCredit(host, id)
      pages =
        credit.left == 0 && credit.right == 0
        && scene.snapAreas.pagesByWidth(
          id, port, origin: scrollBorder(scroll), width: scroll.bounds.width,
          content: scroll.contentSize.width)
    }
    if pages != scroll.isPagingEnabled { scroll.isPagingEnabled = pages }
  #endif
}

extension SessionView {
  @objc func scrollViewWillEndDragging(
    _ scroll: UIScrollView, withVelocity velocity: CGPoint,
    targetContentOffset target: UnsafeMutablePointer<CGPoint>
  ) {
    let view = scroll as? SnapScroll
    defer { view?.snapDragOrigin = nil }
    let id = UInt32(clamping: scroll.tag)
    guard let s = snapshot, let port: ExactSceneSnapPort = s.row(id, .snapport) else {
      return
    }
    defer { finishDeleteSwipe(self, scroll, &target.pointee.x) }
    // UIKit projects from the interrupted destination. A second clamp
    // from the fractional drag origin would consume the previous page twice.
    #if !os(tvOS)
      guard !scroll.isPagingEnabled else { return }
    #endif
    let size = scroll.bounds.size
    let inset = scroll.adjustedContentInset
    let credit = reorderCredit(self, id)
    let range = CGRect(
      x: -inset.left, y: -inset.top,
      width: max(0, scroll.contentSize.width - size.width + inset.left + inset.right),
      height: max(0, scroll.contentSize.height - size.height + inset.top + inset.bottom))
    let border = scrollBorder(scroll)
    let visible = CGRect(
      x: inset.left + credit.left + border, y: inset.top + credit.top + border,
      width: max(0, size.width - inset.left - inset.right - credit.left - credit.right),
      height: max(0, size.height - inset.top - inset.bottom - credit.top - credit.bottom))
    target.pointee = s.snapAreas.target(
      id, port, target.pointee, range: range, visible: visible, dragOrigin: view?.snapDragOrigin)
    if view?.snapDragOrigin != nil {
      view?.snapSettle = (scroll.contentOffset, target.pointee)
    }
  }
}

private func scrollBorder<T>(_: T?) -> CGFloat { 0 }
private func finishDeleteSwipe(_: some UIView, _: UIScrollView, _: inout CGFloat) {}
