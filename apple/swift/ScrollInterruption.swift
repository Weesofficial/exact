import UIKit

// A scroll view without listeners still yields to gestures during a reveal.
extension SessionView: UIScrollViewDelegate {
  func scrollViewWillBeginDragging(_ scroll: UIScrollView) {
    interruptEndReveal(scroll)
    beginSnapDrag(self, scroll)
  }

  func scrollViewShouldScrollToTop(_ scroll: UIScrollView) -> Bool {
    interruptEndReveal(scroll)
    return true
  }
}

private func beginSnapDrag(_: some UIView, _: UIScrollView) {}
