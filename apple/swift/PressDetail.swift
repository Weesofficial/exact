import UIKit

extension SessionView {
  @objc func press(_ control: UIControl, forEvent event: UIEvent? = nil) {
    let touch = event?.touches(for: control)?.first { $0.phase == .ended }
    controlPress(control, detail: touch.map { UInt32(clamping: max(1, $0.tapCount)) } ?? 0)
  }

  func pointerPress(_ input: NativeTarget, detail: UInt32) -> Bool {
    guard detail > 0 else { return false }
    // Only a host that captures shown input reads `shown`.
    if postNativeInput(input, .activate, value: "0,0,0,\(detail)") {
      runPosted(shown: true, activation: true)
    }
    return true
  }

  func pointerPress(_ target: ExactSceneTarget, detail: UInt32) -> Bool {
    guard detail > 0, var input = snapshot?.nativeTarget(target.node) else { return false }
    // A press held behind a dialog keeps the revision it was made in.
    input.target = target
    return pointerPress(input, detail: detail)
  }
}
