import UIKit

// A new animated UIKit offset starts its easing over. Keep one display link
// through a burst of end reveals and let UIKit own the actual position.
class EndRevealScroll: EndRevealScrollBase {
  private var link: CADisplayLink?
  private var destination: CGFloat = 0
  private var pinnedAt: CGFloat?
  private var pixel: CGFloat { 1 / max(1, traitCollection.displayScale) }
  private var end: CGFloat {
    max(-adjustedContentInset.top, contentSize.height + adjustedContentInset.bottom - bounds.height)
  }

  override var contentSize: CGSize {
    willSet {
      guard newValue.height != contentSize.height, link == nil else { return }
      // Read the old edge while a fitting transcript still has no travel.
      pinnedAt = newValue.height > contentSize.height && contentOffset.y >= end - pixel ? end : nil
    }
  }

  fileprivate func retarget(_ next: CGPoint) -> Bool {
    guard next.x == contentOffset.x, next.y > contentOffset.y, abs(next.y - end) <= pixel
    else { return false }
    // After a fling leaves the old edge a new request is a jump, even
    // when an earlier request is still waiting for deceleration to end.
    if link == nil || isDecelerating {
      guard let pinnedAt, contentOffset.y >= pinnedAt - pixel else { return false }
    }
    if link == nil {
      let frame = CADisplayLink(target: self, selector: #selector(tick(_:)))
      frame.add(to: .main, forMode: .common)
      link = frame
    }
    destination = next.y
    return true
  }

  @objc private func tick(_ frame: CADisplayLink) {
    advanceEndReveal(by: frame.targetTimestamp - frame.timestamp)
  }

  func advanceEndReveal(by interval: TimeInterval) {
    guard link != nil else { return }
    guard !isHidden, window != nil else { return cancelEndReveal() }
    // A clamped gesture can outlast several appends. Check the old edge
    // again on release in case the last drag sample arrived between frames.
    if let pinnedAt, contentOffset.y < pinnedAt - pixel { return cancelEndReveal() }
    if isDragging || isDecelerating {
      if pinnedAt == nil { cancelEndReveal() }
      return
    }
    guard !isTracking else { return }
    pinnedAt = nil
    let remaining = min(destination, end) - contentOffset.y
    guard remaining >= -pixel / 2 else { return cancelEndReveal() }
    if remaining > pixel / 2 {
      // Cruise at eight points per 60 Hz frame. Catch up on larger bursts
      // and ease into the last line without stalling on pixel rounding.
      let speed = min(remaining * 16, max(480, remaining * 5))
      let step =
        UIAccessibility.isReduceMotionEnabled
        ? remaining : min(remaining, max(pixel, speed * min(interval, 1.0 / 60)))
      var next = contentOffset
      next.y += step
      super.contentOffset = next
    }
    if link != nil, min(destination, end) - contentOffset.y <= pixel / 2 {
      cancelEndReveal()
      (delegate as? SessionView)?.acceptScrollPosition(
        self as UIScrollView, id: UInt32(clamping: tag), axes: 2, destination: nil)
      delegate?.scrollViewDidEndScrollingAnimation?(self)
    }
  }

  fileprivate var revealing: Bool { link != nil }

  fileprivate func cancelEndReveal() {
    link?.invalidate()
    link = nil
    pinnedAt = nil
  }

  override var isHidden: Bool {
    didSet { if isHidden { cancelEndReveal() } }
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    if window == nil { cancelEndReveal() }
  }

  override var contentOffset: CGPoint {
    willSet {
      guard link != nil || pinnedAt != nil else { return }
      if newValue != contentOffset, !isDragging, !isDecelerating { cancelEndReveal() }
    }
  }

  override func setContentOffset(_ offset: CGPoint, animated: Bool) {
    cancelEndReveal()
    super.setContentOffset(offset, animated: animated)
  }

  override func scrollRectToVisible(_ rect: CGRect, animated: Bool) {
    cancelEndReveal()
    super.scrollRectToVisible(rect, animated: animated)
  }
}

extension SessionView {
  fileprivate func acceptScrollPosition(
    _: some UIScrollView, id: UInt32, axes: UInt32, destination: CGPoint?
  ) {}

  func retargetEnd(_ scroll: UIScrollView, _ next: CGPoint) -> Bool {
    guard let scroll = scroll as? EndRevealScroll, scroll.retarget(next) else { return false }
    if scroll.delegate == nil { scroll.delegate = self }
    return true
  }
}

@MainActor func endRevealActive(_ scroll: UIScrollView) -> Bool {
  (scroll as? EndRevealScroll)?.revealing == true
}

@MainActor func interruptEndReveal(_ scroll: UIScrollView) {
  (scroll as? EndRevealScroll)?.cancelEndReveal()
}
