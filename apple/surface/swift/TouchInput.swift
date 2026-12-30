import UIKit

@MainActor
final class SurfaceInput {
  /// The fingers on the surface, each in the place of its contact number.
  fileprivate var contacts: [UITouch?] = []
  fileprivate var listens = false
}

/// Takes a scroll that starts on a surface from the page's scroll views, unless `touch-action`
/// leaves its direction to them.
private final class SurfacePan: UIPanGestureRecognizer, UIGestureRecognizerDelegate {
  private weak var surface: SurfaceView?

  /// Without `wheel` this follows fingers, whose touches the surface hears itself.
  init(_ surface: SurfaceView, wheel: UIScrollTypeMask? = nil) {
    self.surface = surface
    super.init(target: nil, action: nil)
    delegate = self
    cancelsTouchesInView = false
    delaysTouchesEnded = false
    if let wheel {
      allowedTouchTypes = []
      allowedScrollTypesMask = wheel
      addTarget(surface, action: #selector(SurfaceView.wheel))
    }
    surface.addGestureRecognizer(self)
  }

  override func canPrevent(_ other: UIGestureRecognizer) -> Bool {
    guard let scroll = other.view as? UIScrollView else { return false }
    return scroll.panGestureRecognizer === other || scroll.pinchGestureRecognizer === other
  }
  func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
    let delta = translation(in: nil)
    let finger = delta == .zero ? velocity(in: nil) : delta
    return surface?.leaves(CGPoint(x: -finger.x, y: -finger.y)) == false
  }
  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
  ) -> Bool { canPrevent(other) }
  func gestureRecognizer(
    _ gestureRecognizer: UIGestureRecognizer,
    shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
  ) -> Bool { !canPrevent(other) }
}

extension UIGestureRecognizer {
  /// The number that `exact_world_surface.h` gives this state's phase.
  fileprivate var step: UInt8 {
    switch state {
    case .began: return 0
    case .changed: return 1
    case .ended: return 2
    default: return 3
    }
  }
}

extension SurfaceView {
  override func resignFirstResponder() -> Bool {
    guard super.resignFirstResponder() else { return false }
    if let handle { exact_world_release_keys(handle) }
    return true
  }

  override var canBecomeFirstResponder: Bool {
    input.listens && !isShader && acceptsInput && handle != nil
  }

  // UIKit removes Shift too. Compare Option with the shifted legend where we know it.
  private func withoutOption(_ key: UIKey) -> String {
    let plain = key.charactersIgnoringModifiers
    guard key.modifierFlags.contains([.shift, .alternate]),
      key.modifierFlags.intersection([.command, .control]).isEmpty
    else { return plain }
    let legends = #"`1234567890-=[]\;',./"#
    let shifted = #"~!@#$%^&*()_+{}|:"<>?"#
    if plain.count == 1, let legend = plain.first, let index = legends.firstIndex(of: legend) {
      return String(shifted[index])
    }
    return plain.uppercased()
  }

  override func forwardPresses(_ presses: Set<UIPress>, down: Bool, timestamp: TimeInterval) -> Bool
  {
    guard canBecomeFirstResponder, let handle else { return false }
    var handled = false
    for press in presses {
      guard let key = press.key else { continue }
      if exact_world_surface_key(
        handle, "", UInt32(key.keyCode.rawValue), down, modifiers(key.modifierFlags),
        key.characters, withoutOption(key))
      {
        handled = true
      }
    }
    return handled
  }

  func listen() {
    guard !input.listens else { return }
    input.listens = true
    _ = SurfacePan(self)
    _ = SurfacePan(self, wheel: .continuous)
    _ = SurfacePan(self, wheel: .discrete)
    addGestureRecognizer(UIPinchGestureRecognizer(target: self, action: #selector(pinch)))
    for type in [UITouch.TouchType.indirectPointer, .pencil] {
      let hover = UIHoverGestureRecognizer(target: self, action: #selector(hover))
      hover.allowedTouchTypes = [NSNumber(value: type.rawValue)]
      addGestureRecognizer(hover)
    }
  }

  @objc fileprivate func wheel(_ pan: UIPanGestureRecognizer) {
    let (at, moved) = (pan.location(in: self), pan.translation(in: self))
    pan.setTranslation(.zero, in: self)
    let precise = pan.allowedScrollTypesMask == .continuous
    if acceptsInput, let handle, precise || moved != .zero {
      exact_world_wheel(
        handle, precise ? pan.step : 255, false, precise, Float(at.x), Float(at.y),
        Float(-moved.x), Float(-moved.y), modifiers(pan.modifierFlags))
    }
  }

  // UIKit cancels the touches of the fingers that pinch.
  @objc private func pinch(_ pinch: UIPinchGestureRecognizer) {
    let (at, scale) = (pinch.location(in: self), pinch.scale)
    pinch.scale = 1
    if acceptsInput, let handle {
      exact_world_pinch(handle, pinch.step, Float(at.x), Float(at.y), Float(scale))
    }
  }

  @objc fileprivate func hover(_ hover: UIHoverGestureRecognizer) {
    guard acceptsInput, let handle else { return }
    let over = hover.state == .began || hover.state == .changed
    let at = hover.location(in: self)
    let pen = hover.allowedTouchTypes.first?.intValue == UITouch.TouchType.pencil.rawValue
    _ = exact_world_point(
      handle, over ? 4 : 5, 0, pen ? 3 : 1, 0, modifiers(hover.modifierFlags), Float(at.x),
      Float(at.y), 0)
  }

  private func modifiers(_ flags: UIKeyModifierFlags) -> UInt8 {
    let held: [(UIKeyModifierFlags, UInt8)] = [
      (.shift, 1), (.control, 2), (.alternate, 4), (.command, 8),
    ]
    return held.reduce(0) { $0 | (flags.contains($1.0) ? $1.1 : 0) }
  }

  private func point(_ touch: UITouch, _ event: UIEvent?, _ phase: UInt8, _ contact: Int) -> Bool {
    guard acceptsInput, let handle else { return false }
    let at = touch.location(in: self)
    let mask = event?.buttonMask ?? []
    let button: UInt8 = mask.contains(.secondary) ? 2 : mask.contains(.button(3)) ? 1 : 0
    let kind: UInt8
    switch touch.type {
    case .direct: kind = 2
    case .pencil: kind = 3
    case .indirectPointer: kind = 1
    default: kind = 0
    }
    return exact_world_point(
      handle, phase, UInt8(clamping: contact), kind, button, modifiers(event?.modifierFlags ?? []),
      Float(at.x), Float(at.y), touch.timestamp)
  }

  override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent?) {
    for touch in touches.sorted(by: { $0.timestamp < $1.timestamp }) {
      let free = input.contacts.firstIndex { $0 == nil } ?? input.contacts.count
      guard point(touch, event, 0, free) else { continue }
      if !wantsText && canBecomeFirstResponder && !isFirstResponder { _ = becomeFirstResponder() }
      if free == input.contacts.count { input.contacts.append(nil) }
      input.contacts[free] = touch
    }
  }

  override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent?) {
    for (contact, held) in input.contacts.enumerated() {
      guard let held, touches.contains(held) else { continue }
      for sample in event?.coalescedTouches(for: held) ?? [held] {
        _ = point(sample, event, 1, contact)
      }
    }
  }

  override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent?) {
    end(touches, event, 2)
  }
  override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent?) {
    end(touches, event, 3)
  }
  private func end(_ touches: Set<UITouch>, _ event: UIEvent?, _ phase: UInt8) {
    for (contact, held) in input.contacts.enumerated() {
      guard let held, touches.contains(held) else { continue }
      _ = point(held, event, phase, contact)
      input.contacts[contact] = nil
    }
  }
}
