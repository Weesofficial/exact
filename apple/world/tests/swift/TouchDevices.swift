import UIKit

class PressReceiver: UIView {
  var events: [UInt8] = []
  var released = false
  var takesPoint = true
  override func resignFirstResponder() -> Bool { true }
  var tookFocus = false
  override func becomeFirstResponder() -> Bool {
    tookFocus = canBecomeFirstResponder
    return tookFocus
  }
  @objc dynamic func forwardPresses(_ presses: Set<UIPress>, down: Bool, timestamp: TimeInterval)
    -> Bool
  {
    false
  }
}

final class SurfaceView: PressReceiver {
  let input = SurfaceInput()
  var acceptsInput = true
  var isShader = false
  var wantsText = false
  var handle: OpaquePointer? { OpaquePointer(Unmanaged.passUnretained(self).toOpaque()) }
  func leaves(_ delta: CGPoint) -> Bool { false }
}

private final class Letter: UIKey {
  var digit = false
  override var keyCode: UIKeyboardHIDUsage { digit ? .keyboard1 : .keyboardO }
  override var characters: String { digit ? "!" : "ø" }
  override var charactersIgnoringModifiers: String { digit ? "1" : "o" }
  override var modifierFlags: UIKeyModifierFlags { digit ? [.alternate, .shift] : .alternate }
}

private final class Press: UIPress {
  let letter = Letter()
  override var key: UIKey? { letter }
}

private final class Scroll: UIPanGestureRecognizer {
  override var modifierFlags: UIKeyModifierFlags { [.control, .shift] }
  override func translation(in view: UIView?) -> CGPoint { CGPoint(x: 1, y: 2) }
}

private final class Contact: UITouch {
  var device = UITouch.TouchType.direct
  override var type: UITouch.TouchType { device }
  override var timestamp: TimeInterval { 1 }
  override func location(in view: UIView?) -> CGPoint { .zero }
}

@MainActor
func hearDevices() -> Bool {
  let view = SurfaceView()
  guard !view.canBecomeFirstResponder else { return false }
  view.listen()
  view.isShader = true
  guard !view.canBecomeFirstResponder, !view.forwardPresses([Press()], down: true, timestamp: 0)
  else { return false }
  view.isShader = false
  view.acceptsInput = false
  guard !view.forwardPresses([Press()], down: true, timestamp: 0) else { return false }
  view.acceptsInput = true
  view.takesPoint = false
  view.touchesBegan([Contact()], with: nil)
  guard !view.tookFocus else { return false }
  view.takesPoint = true
  let hovers = view.gestureRecognizers?.compactMap { $0 as? UIHoverGestureRecognizer } ?? []
  guard hovers.count == 2 else { return false }
  for device in [UITouch.TouchType.indirectPointer, .pencil] {
    guard
      let hover = hovers.first(where: { $0.allowedTouchTypes == [NSNumber(value: device.rawValue)] }
      )
    else { return false }
    view.hover(hover)
  }
  view.wheel(Scroll())
  for device in [UITouch.TouchType.direct, .pencil, .indirectPointer] {
    let touch = Contact()
    touch.device = device
    view.touchesBegan([touch], with: nil)
    guard view.tookFocus else { return false }
    view.touchesEnded([touch], with: nil)
  }
  let shifted = Press()
  shifted.letter.digit = true
  return view.forwardPresses([shifted], down: true, timestamp: 0)
    && view.forwardPresses([Press()], down: true, timestamp: 0)
    && view.resignFirstResponder() && view.released
    && view.events == [1, 3, 3, 2, 2, 3, 3, 1, 1]
}

@MainActor private func receiver(_ handle: OpaquePointer) -> PressReceiver {
  Unmanaged<PressReceiver>.fromOpaque(UnsafeRawPointer(handle)).takeUnretainedValue()
}

@_cdecl("exact_world_surface_key")
func keySent(
  _ handle: OpaquePointer, _ code: UnsafePointer<CChar>, _ usage: UInt32, _ down: Bool,
  _ flags: UInt8, _ text: UnsafePointer<CChar>, _ plain: UnsafePointer<CChar>
) -> Bool {
  if usage == 30 { return flags == 5 && String(cString: plain) == "!" }
  return usage == 18 && down && flags == 4 && String(cString: text) == "ø"
    && String(cString: plain) == "o"
}

@MainActor @_cdecl("exact_world_wheel")
func wheelSent(
  _ handle: OpaquePointer, _ phase: UInt8, _ momentum: Bool, _ precise: Bool, _ x: Float,
  _ y: Float, _ dx: Float, _ dy: Float, _ flags: UInt8
) {
  receiver(handle).events.append(flags)
}

@MainActor @_cdecl("exact_world_point")
func pointSent(
  _ handle: OpaquePointer, _ phase: UInt8, _ contact: UInt8, _ kind: UInt8, _ button: UInt8,
  _ flags: UInt8, _ x: Float, _ y: Float, _ time: Double
) -> Bool {
  guard receiver(handle).takesPoint else { return false }
  precondition(contact == 0)
  receiver(handle).events.append(kind)
  return true
}

@_cdecl("exact_world_pinch")
func pinchSent(_ handle: OpaquePointer, _ phase: UInt8, _ x: Float, _ y: Float, _ scale: Float) {}

@MainActor @_cdecl("exact_world_release_keys")
func keysReleased(_ handle: OpaquePointer) {
  receiver(handle).released = true
}
