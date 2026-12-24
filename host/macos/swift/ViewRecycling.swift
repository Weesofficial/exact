import AppKit
import QuartzCore

// Matched rows keep their hierarchy. Only detached leaves reach these stacks.
@MainActor struct MacRetiredViews {
  private static let limit = 128
  private static let defaultBorder = CALayer().borderColor
  var boxes: [SceneBoxView] = []
  var labels: [SceneTextView] = []
  var glyphs: [NSView] = []

  var isEmpty: Bool { boxes.isEmpty && labels.isEmpty && glyphs.isEmpty }

  mutating func save(_ view: NSView) {
    func prepare() -> Bool {
      guard view.subviews.isEmpty, view.constraints.isEmpty,
        view.gestureRecognizers.isEmpty, view.menu == nil,
        !view.isRotatedOrScaledFromBase, view.nextKeyView == nil
      else { return false }
      if view.superview != nil { view.removeFromSuperview() }
      // AppKit installs a tracking area for a tooltip. Anything left has another owner.
      if view.toolTip != nil {
        view.toolTip = nil
        view.setAccessibilityHelp(nil)
      }
      guard view.trackingAreas.isEmpty, let layer = view.layer else { return false }
      if view.focusRingType != .default { view.focusRingType = .default }
      if view.isAccessibilityHidden() { view.setAccessibilityHidden(false) }
      if view.alphaValue != 1 { view.alphaValue = 1 }
      if view.isHidden { view.isHidden = false }
      if view.bounds.origin != .zero { view.setBoundsOrigin(.zero) }
      // A static label clears its image on retirement and gets its next frame before attachment.
      if !(view is SceneTextView), view.frame != .zero { view.frame = .zero }
      if layer.animationKeys() != nil { layer.removeAllAnimations() }
      if !CATransform3DIsIdentity(layer.transform) { layer.transform = CATransform3DIdentity }
      if layer.contents != nil { layer.contents = nil }
      MacBoxBorder.paintUniform(layer, border: Self.defaultBorder)
      if layer.cornerCurve != .circular { layer.cornerCurve = .circular }
      if layer.opacity != 1 { layer.opacity = 1 }
      if layer.zPosition != 0 { layer.zPosition = 0 }
      if layer.shadowOpacity != 0 { layer.shadowOpacity = 0 }
      if layer.shadowPath != nil { layer.shadowPath = nil }
      if layer.mask != nil { layer.mask = nil }
      if layer.masksToBounds { layer.masksToBounds = false }
      return true
    }
    if let box = view as? SceneBoxView {
      guard type(of: box) == SceneBoxView.self, boxes.count < Self.limit,
        !box.translatesAutoresizingMaskIntoConstraints, !box.headerFace.pinned,
        !box.isFocusableNode, prepare()
      else { return }
      box.resetForRecycle(newId: 0)
      if box.accessibilityValue() != nil { box.setAccessibilityValue(nil) }
      if box.layer?.sublayers == nil { boxes.append(box) }
    } else if let label = view as? SceneTextView, labels.count < Self.limit, prepare() {
      label.resetForRecycle()
      if label.layer?.sublayers == nil { labels.append(label) }
    } else if isMacGlyphTextView(view), glyphs.count < Self.limit, prepare() {
      resetRecycledMacGlyphText(view, nil, 0)
      if view.layer?.sublayers == nil { glyphs.append(view) }
    }
  }
}

struct MacRetirePool {
  struct Key: Hashable {
    let slot: UInt8
    let parent: ObjectIdentifier
  }
  private var byParent: [Key: [NSView]] = [:]
  private var bySlot: [ArraySlice<NSView>] = [[], [], []]
  private var all: [NSView] = []
  private var free = Set<ObjectIdentifier>()
  var isEmpty: Bool { all.isEmpty }
  mutating func reserve(_ count: Int) {
    all.reserveCapacity(count)
    free.reserveCapacity(count)
  }
  mutating func add(_ view: NSView) -> Bool {
    let slot: UInt8
    switch type(of: view) {
    case is SceneBoxView.Type where type(of: view) == SceneBoxView.self: slot = 0
    case is AppSceneControl.Type where type(of: view) == AppSceneControl.self: slot = 1
    case is SceneTextView.Type where type(of: view) == SceneTextView.self: slot = 2
    default: return false
    }
    all.append(view)
    free.insert(ObjectIdentifier(view))
    bySlot[Int(slot)].append(view)
    if let parent = view.superview {
      byParent[Key(slot: slot, parent: ObjectIdentifier(parent)), default: []].append(view)
    }
    return true
  }
  mutating func take(_ slot: UInt8, preferredParent: NSView) -> NSView? {
    let key = Key(slot: slot, parent: ObjectIdentifier(preferredParent))
    while let v = byParent[key]?.popLast() {
      if free.remove(ObjectIdentifier(v)) != nil { return v }
    }
    // Prefer the far end over displacing the next family. Only leaves can move safely.
    while let next = bySlot[Int(slot)].last {
      let family = next.superview.map { free.contains(ObjectIdentifier($0)) } == true
      let v = family ? bySlot[Int(slot)].removeFirst() : bySlot[Int(slot)].removeLast()
      if v.subviews.isEmpty && free.remove(ObjectIdentifier(v)) != nil { return v }
    }
    return nil
  }
  func detachUnclaimed(_ detach: (NSView, Bool) -> Void) {
    guard !free.isEmpty else { return }
    for v in all.reversed() where free.contains(ObjectIdentifier(v)) {
      detach(v, v.superview.map { !free.contains(ObjectIdentifier($0)) } ?? false)
    }
  }
}
