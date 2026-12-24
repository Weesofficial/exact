import UIKit

enum SceneFlag {
  static let scrolls: UInt32 = 1, scrollCompletion: UInt32 = 2, scrollChanges: UInt32 = 4
}
struct ExactSceneTarget {
  var revision: UInt64, node: UInt32, generation: UInt32
}
func exact_session_scroll_interactive(_ session: UnsafeMutableRawPointer, _ active: Bool) {}
func exact_session_scroll_quiet(
  _ session: UnsafeMutableRawPointer, _ id: UInt32, _ lo: inout Double, _ hi: inout Double
) -> Bool { false }
func exact_session_take_renewed(
  _ session: UnsafeMutableRawPointer, _ context: UnsafeMutableRawPointer,
  _ emit: (UnsafeMutableRawPointer?, UInt32) -> Void
) {}
@MainActor func exact_session_scrolled(
  _ session: UnsafeMutableRawPointer, _ identity: UInt64, _ publication: UInt32,
  _ target: inout ExactSceneTarget, _ offset: Double, _ maximum: Double, _ completed: Bool
) -> Bool {
  let host = Unmanaged<SessionView>.fromOpaque(session).takeUnretainedValue()
  if completed { host.ends.append(offset) }
  return true
}

final class Snapshot {
  struct Node {
    let generation: UInt32 = 1
    var flags: UInt32
    var frame: CGRect
    var x: CGFloat { frame.minX }
    var y: CGFloat { frame.minY }
  }
  let header = (session: UInt64(1), generation: UInt32(1), revision: UInt64(1))
  func place(_ id: UInt32) -> Int { Int(id) }
  var height: CGFloat = 0
  func node(_ id: UInt32) -> Node? {
    Node(
      flags: id == 1 ? SceneFlag.scrolls | SceneFlag.scrollCompletion : 0,
      frame: CGRect(x: 0, y: height, width: 1, height: 0))
  }
  func inert(_ id: UInt32) -> Bool { false }
  func parent(_ id: UInt32) -> Int { id == 2 ? 1 : -1 }
}

func reorderCredit(_ host: SessionView, _ id: UInt32) -> UIEdgeInsets { .zero }

@MainActor final class SessionView: UIView {
  let snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  let reports = ScrollReports()
  var ends: [Double] = []
  var savedY: [CGFloat] = []
  func acceptScrollPosition(
    _ scroll: UIScrollView, id: UInt32, axes: UInt32, destination: CGPoint? = nil
  ) {
    precondition(views[id] === scroll && axes == 2)
    savedY.append((destination ?? scroll.contentOffset).y)
  }
  var session: UnsafeMutableRawPointer? { Unmanaged.passUnretained(self).toOpaque() }
  func take() {}
  func refuse(_ message: String) { fatalError(message) }
  func sessionError() -> String { "scroll report refused" }
}

private final class Transcript: CompletionScroll {
  var animatedTarget: CGPoint?
  override func setContentOffset(_ offset: CGPoint, animated: Bool) {
    if animated { animatedTarget = offset }
    super.setContentOffset(offset, animated: animated)
  }
  var holding = false
  var panning = false
  var coasting = false
  override var isTracking: Bool { holding }
  override var isDragging: Bool { panning }
  override var isDecelerating: Bool { coasting }
}

@main struct GrowingEnd {
  @MainActor static func main() {
    let host = SessionView()
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 200, height: 300))
    let scroll = Transcript(frame: window.bounds)
    window.addSubview(scroll)
    scroll.contentInsetAdjustmentBehavior = .never
    scroll.contentInset.bottom = 10
    scroll.tag = 1
    scroll.delegate = host
    host.views[1] = scroll
    func grow(_ height: CGFloat) {
      scroll.contentSize = CGSize(width: 200, height: height)
      host.snapshot?.height = height
      host.revealElement([(46, 2)])
    }
    func frame() {
      let before = scroll.contentOffset.y
      scroll.advanceEndReveal(by: 1.0 / 60)
      host.flushReports()
      let step = scroll.contentOffset.y - before
      precondition((0...8.001).contains(step), "jumped by \(step)")
    }
    grow(280)
    if UIAccessibility.isReduceMotionEnabled {
      grow(315)
      precondition(scroll.contentOffset.y == 25 && !endRevealActive(scroll))
      print("growing end passed")
      return
    }
    for line in 1...100 {
      grow(280 + CGFloat(line) * 20)
      for _ in 0..<3 { frame() }
      let lag = scroll.contentSize.height - 290 - scroll.contentOffset.y
      precondition((0...40).contains(lag), "fell behind by \(lag)")
    }
    for _ in 0..<30 { frame() }
    precondition(scroll.contentOffset.y == 1990 && host.ends == [1990], "completed at \(host.ends)")

    precondition(host.savedY == [1990], "window change kept the pre-reveal position")
    scroll.holding = true
    grow(2300)
    frame()
    precondition(scroll.contentOffset.y == 1990)
    scroll.holding = false
    frame()
    precondition(scroll.contentOffset.y > 1990)
    scroll.panning = true
    scroll.delegate?.scrollViewWillBeginDragging?(scroll)
    precondition(!endRevealActive(scroll), "drag left the reveal active")
    scroll.contentOffset.y = 1800
    grow(2320)
    frame()
    scroll.panning = false
    scroll.coasting = true
    grow(2340)
    frame()
    scroll.coasting = false
    frame()
    precondition(scroll.contentOffset.y == 1800, "growth pulled the reader back")

    scroll.coasting = true
    scroll.animatedTarget = nil
    host.revealElement([(46, 2)])
    precondition(scroll.animatedTarget?.y == 2050, "lost a jump during deceleration")
    scroll.coasting = false
    scroll.setContentOffset(CGPoint(x: 0, y: 2050), animated: false)
    scroll.panning = true
    grow(2360)
    frame()
    scroll.panning = false
    scroll.coasting = true
    grow(2380)
    frame()
    precondition(scroll.contentOffset.y == 2050)
    scroll.coasting = false
    for _ in 0..<30 { frame() }
    precondition(scroll.contentOffset.y == 2090, "lost growth during a clamped gesture")

    grow(2400)
    frame()
    host.revealElement([(30, 2)])
    precondition(scroll.contentOffset.y == 2110)
    grow(2420)
    host.revealElement([(54, 1), (55, 0), (56, Float(-30).bitPattern)])
    frame()
    precondition(scroll.contentOffset.y == 2080, "the reveal outlived scrollBy")
    scroll.contentOffset.y = 2130
    scroll.coasting = true
    grow(2440)
    frame()
    scroll.contentOffset.y = 2090
    scroll.coasting = false
    frame()
    precondition(scroll.contentOffset.y == 2090, "the reader left the edge at release")
    scroll.contentOffset.y = 2150
    grow(2460)
    frame()
    precondition(!scroll.canRestoreReader, "insets can overwrite the moving reader")
    let interrupted = scroll.contentOffset
    precondition(scroll.delegate?.scrollViewShouldScrollToTop?(scroll) == true)
    frame()
    precondition(scroll.contentOffset == interrupted && !endRevealActive(scroll))
    precondition(scroll.canRestoreReader)
    scroll.contentOffset.y = 2170
    grow(2480)
    frame()
    scroll.contentOffset.y = 2000
    scroll.advanceEndReveal(by: 1.0 / 60)
    precondition(scroll.contentOffset.y == 2000 && !endRevealActive(scroll), "direct write lost")

    for offset: CGFloat in [2240, 2000] {
      scroll.contentSize.height = 2480
      scroll.setContentOffset(CGPoint(x: 0, y: 2190), animated: false)
      scroll.animatedTarget = nil
      scroll.coasting = true
      grow(2500)
      precondition(endRevealActive(scroll))
      scroll.contentOffset.y = offset
      host.revealElement([(46, 2)])
      precondition(
        scroll.animatedTarget?.y == 2210 && !endRevealActive(scroll),
        "lost UIKit destination while coasting at \(offset)")
      scroll.coasting = false
    }

    scroll.setContentOffset(CGPoint(x: 0, y: 2210), animated: false)
    scroll.coasting = true
    grow(2520)
    scroll.contentOffset.y = 2240
    let saved = host.savedY
    scroll.coasting = false
    frame()
    precondition(!endRevealActive(scroll) && host.savedY == saved, "completed beyond the end")
    scroll.setContentOffset(CGPoint(x: 0, y: 2230), animated: false)
    grow(2540)
    precondition(endRevealActive(scroll))
    scroll.isHidden = true
    precondition(!endRevealActive(scroll), "hidden scroll kept the display link")
    print("growing end passed")
  }
}
