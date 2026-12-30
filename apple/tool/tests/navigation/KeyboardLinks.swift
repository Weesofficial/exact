import UIKit

#if FIELD
  @MainActor func reorderCredit(_ owner: SessionView, _ id: UInt32) -> UIEdgeInsets {
    owner.scrollInsets.applied[id]?.credit ?? .zero
  }
  @MainActor @inline(__always) func prepareKeyboardHost(_ screen: ScreenController) {
    KeyboardHost.ensure(on: screen) { view in
      view.rested.append(FoldHost.sampleKeyboardHeight(of: view))
    }
  }
#else
  @MainActor func prepareKeyboardHost(_ screen: ScreenController) {
    KeyboardHost.ensure(on: screen)
  }
#endif
@MainActor @inline(__always) func recordKeyboardLayout(
  _ screen: ScreenController, _ base: CGRect, _ minY: CGFloat?
) {
  KeyboardHost.recordLayout(on: screen, base: base, minY: minY)
}
@MainActor @inline(__always) func observedKeyboardOverlap(_ host: UIView) -> CGRect? {
  KeyboardHost.overlapRect(in: host)
}
extension SessionView {
  func focusIsFree(in window: UIWindow) -> Bool { KeyboardHost.firstResponder(in: window) == nil }
}
