import UIKit

final class SessionView: UIView {}

@main struct PlainEnd {
  @MainActor static func main() {
    let host = SessionView()
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 200, height: 300))
    let scroll = EndRevealScroll(frame: window.bounds)
    window.addSubview(scroll)
    scroll.contentInsetAdjustmentBehavior = .never
    for drag in [true, false] {
      scroll.contentSize = CGSize(width: 200, height: 600)
      scroll.contentOffset.y = 300
      scroll.contentSize.height += 20
      precondition(host.retargetEnd(scroll, CGPoint(x: 0, y: 320)))
      if drag {
        scroll.delegate?.scrollViewWillBeginDragging?(scroll)
      } else {
        precondition(scroll.delegate?.scrollViewShouldScrollToTop?(scroll) == true)
      }
      scroll.advanceEndReveal(by: 1.0 / 60)
      precondition(!endRevealActive(scroll) && scroll.contentOffset.y == 300)
    }
    print("plain end passed")
  }
}
