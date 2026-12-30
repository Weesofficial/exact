import UIKit

/// The tab controller fills the outlet. Only its bar takes space from the box around the list.
final class PageTabController: UITabBarController {
  var listBox: CGRect? {
    didSet { if listBox != oldValue { viewIfLoaded?.setNeedsLayout() } }
  }
  private var fitted: CGRect?
  private weak var column: UIView?
  private var lift: CGFloat = 0

  func placeList(_ box: CGRect, keyboard: CGFloat) {
    // The session can resize before the scene moves the box. Once it follows the keyboard,
    // keep that offset through changes to the space below the list.
    if let bottom = listBox?.maxY, keyboard > 0 {
      let shift = bottom - box.maxY
      if abs(shift - keyboard) < 1 || (lift > 0 && abs(shift - lift) >= 1) {
        lift = keyboard
      }
    } else {
      // A list first shown over an open keyboard starts in the shortened viewport.
      lift = keyboard
    }
    var room = box
    room.size.height += lift
    listBox = room
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    guard listBox != nil || fitted != nil || column != nil else { return }
    fitColumn(afterLayout: false)
    guard let parent = tabBar.superview else { return }
    let whole = parent.convert(view.bounds, from: view)
    let bar = tabBar.frame
    // UIKit can keep the last frame or lay the bar out from scratch.
    let ours = bar == fitted
    fitted = nil
    guard ours || (bar.width == whole.width && bar.height < bar.width && bar.midY > whole.midY)
    else { return }
    let room = parent.convert(listBox ?? view.bounds, from: view)
    let left = max(whole.minX, room.minX)
    let right = min(whole.maxX, room.maxX)
    var frame = CGRect(x: whole.minX, y: bar.minY, width: whole.width, height: bar.height)
    if right > left, right - left < whole.width {
      frame.origin.x = left
      frame.size.width = right - left
      fitted = frame
    }
    if frame != bar { tabBar.frame = frame }
  }

  private func fitColumn(afterLayout: Bool) {
    let bottom = listBox?.maxY ?? view.bounds.maxY
    guard tabBar.bounds.height > tabBar.bounds.width, bottom > 0, bottom < view.bounds.maxY,
      #available(iOS 27.0, *)
    else {
      if let column, let parent = column.superview { column.frame = parent.bounds }
      column = nil
      return
    }
    if column?.isDescendant(of: view) != true {
      column = columnHost()
      // The first layout can precede the tab buttons. Check once after UIKit places them.
      if column == nil, !afterLayout {
        DispatchQueue.main.async { [weak self] in self?.fitColumn(afterLayout: true) }
      }
    }
    if let column, column.frame.height != bottom { column.frame.size.height = bottom }
  }

  /// UIKit draws the vertical capsule in a full-size view beside the bar, which is there before
  /// any tab has a place in it. Leave the layout alone unless exactly one view can be that host.
  @available(iOS 27.0, *)
  func columnHost() -> UIView? {
    guard let page = selectedViewController?.viewIfLoaded else { return nil }
    var hosts: [UIView] = []
    var at: UIView = tabBar
    while at !== view, let outer = at.superview, !page.isDescendant(of: outer) {
      for parent in outer.subviews
      where parent !== at && !parent.isHidden && !page.isDescendant(of: parent)
        && parent.bounds.size == view.bounds.size
      {
        hosts += parent.subviews.filter { !$0.isHidden && $0.frame == parent.bounds }
      }
      at = outer
    }
    return hosts.count == 1 ? hosts[0] : nil
  }
}

/// Fit the outlet through the clips shared by the list and its pages. A scroll view moves its
/// children itself, so measure its viewport at rest even after a scroll or a new revision.
@MainActor func tabFrame(
  _ rect: CGRect, from target: UIView, in holder: UIView, keyboard: CGFloat = 0
)
  -> (frame: CGRect, covered: CGFloat)
{
  guard holder !== target, let parent = holder.superview else { return (rect, keyboard) }
  let outer = tabFrame(rect, from: target, in: parent, keyboard: keyboard)
  var frame = holder.convert(outer.frame, from: parent)
  let keyboardTop = frame.maxY - outer.covered
  if holder.clipsToBounds || holder is UIScrollView {
    frame = frame.intersection(holder.bounds)
  }
  if let mask = holder.layer.mask {
    let shape = (mask as? CAShapeLayer)?.path?.boundingBoxOfPath ?? mask.bounds
    frame = frame.intersection(holder.layer.convert(shape, from: mask))
  }
  guard !frame.isNull else { return (.zero, 0) }
  // A clip that follows the keyboard has already shortened the page. Keep the bar behind it.
  // A fixed clip can leave only part of the controller under the keyboard.
  if outer.covered > 0, abs(frame.maxY - keyboardTop) < 1 {
    frame.size.height += outer.covered
  }
  let covered = min(frame.height, max(0, frame.maxY - keyboardTop))
  if let scroll = holder as? UIScrollView {
    frame = frame.offsetBy(dx: -scroll.contentOffset.x, dy: -scroll.contentOffset.y)
  }
  return (frame, covered)
}

extension SessionView {
  // UIKit tests earlier elements first, and the page comes before the bar that covers its rows.
  @available(iOS 18.0, *)
  override func accessibilityHitTest(_ point: CGPoint, event: UIEvent?) -> Any? {
    let found = super.accessibilityHitTest(point, event: event)
    guard found != nil, let touched = hitTest(point, with: event),
      let bar = tabBarAccessibleViews().first(where: { touched.isDescendant(of: $0) })
    else { return found }
    return bar.accessibilityHitTest(convert(point, to: bar), event: event) ?? found
  }
}

extension TabBarHost {
  // A docked keyboard covers the bar, as in UIKit. Only the pages give up that height.
  func keyboardCover(_ session: SessionView) -> CGFloat {
    guard let root = session.superview, let top = openKeyboardMinY(in: root),
      abs(session.frame.maxY - top) < 1
    else { return 0 }
    var area = root.safeAreaLayoutGuide.layoutFrame
    #if VIEWPORT
      if session.viewportCover || usesOwnerViewport(session) { area = root.bounds }
    #endif
    return max(0, area.maxY - top)
  }

  func fitPage(_ page: UIView, in container: UIView) {
    var frame = container.bounds
    var covered = underKeyboard
    // A slot embeds its navigation controller as a child. UIKit places the child's
    // toolbar at its bottom edge, even when the floating tab bar covers that edge.
    if let nav = page.next as? UINavigationController, !nav.isToolbarHidden,
      let tabs = nav.tabBarController, !tabs.tabBar.isHidden
    {
      let bar = tabs.tabBar.convert(tabs.tabBar.bounds, to: container)
      if bar.width > bar.height, bar.minY > frame.midY, bar.intersects(frame) {
        covered = max(covered, container.safeAreaInsets.bottom, frame.maxY - bar.minY)
      }
    }
    frame.size.height = max(0, frame.height - covered)
    guard page.frame != frame else { return }
    // Core Animation can start an animation outside the window twice and end it once. A UI test
    // then waits for it before every step.
    if page.window != nil {
      page.frame = frame
      return
    }
    UIView.performWithoutAnimation { page.frame = frame }
  }
}

private func usesOwnerViewport(_: some UIView) -> Bool { false }
