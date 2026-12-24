import AppKit

struct MacFormWidth {
  private var request: (preferred: CGFloat, applied: CGFloat)?
  private var observation: NSKeyValueObservation?

  @MainActor private func resolve(_ width: CGFloat, _ parent: NSWindow) -> CGFloat {
    // A zoomed content view has logical bounds. The sheet uses window points.
    let available = min(
      parent.contentView?.frame.width ?? parent.contentLayoutRect.width,
      parent.contentLayoutRect.width)
    return max(1, min(available, PixelGrid(scale: parent.backingScaleFactor).snap(width)))
  }

  @MainActor mutating func open(_ route: UInt32, _ width: CGFloat, _ parent: NSWindow) -> CGFloat {
    guard let preferred = formWidth(route) else { return width }
    let initial = resolve(preferred, parent)
    request = (preferred, initial)
    return initial
  }

  @MainActor mutating func fit(_ sheet: MacRouteSheet, _ pane: AppRoutePane, _ size: inout CGSize) {
    guard let (preferred, applied) = request, let parent = sheet.presenter else { return }
    // A direct resize of this sheet gives the user control of its width.
    guard pane.bounds.width == applied else {
      self = MacFormWidth()
      return
    }
    if observation == nil {
      observation = parent.observe(\.contentLayoutRect, options: [.old, .new]) {
        [weak pane] _, change in
        if change.oldValue?.width != change.newValue?.width { pane?.onLayout?() }
      }
    }
    let next = resolve(preferred, parent)
    guard next != applied else { return }
    request = (preferred, next)
    size.width = next
  }
}
