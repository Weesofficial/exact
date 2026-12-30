import AppKit

final class SurfaceInput { var listening = false }
extension SurfaceView {
  func listen() { input.listening = true }
}

/// The view under the surface's, with a handle in place of a mounted surface.
class MacWorldView: NSView {
  private var visible = true
  private var suspended = false
  func miniaturize(_ value: Bool) { setSuspended(value) }
  let windowVisible = true
  private var lastScale: CGFloat = 0
  private var lastDrawableSize = CGSize.zero
  var resized: (UInt32, UInt32, Float) = (0, 0, 0)
  private func syncWorldActivity() {}
  // swift-format-ignore: AlwaysUseLowerCamelCase
  private func exact_world_set_visible(_ handle: OpaquePointer, _ visible: Bool) {}
  // swift-format-ignore: AlwaysUseLowerCamelCase
  private func exact_world_resize(_ handle: OpaquePointer, _ w: UInt32, _ h: UInt32, _ scale: Float)
  {
    resized = (w, h, scale)
  }
  func wake() { wakeAfterDisplayChange() }
  // swift-format-ignore: AlwaysUseLowerCamelCase
  private func exact_world_set_suspended(_ handle: OpaquePointer, _ value: Bool) {}
  // World view methods
  let metalLayer: CAMetalLayer? = CAMetalLayer()
  var onRecord: ((String) -> Void)?
  var surfaceName = "terminal"
  var handle: OpaquePointer?
  var failure: String?
  var commands: [String] = []
  var keys = 0
  func mountIfNeeded() { handle = OpaquePointer(Unmanaged.passUnretained(self).toOpaque()) }
  func drainWorldOutputs() {}
  func fail(_ message: String) { failure = message }
  func sendCommand(_ text: String) { commands.append(text) }
  func sendKeyEvent(_ event: NSEvent, down: Bool) -> Bool {
    if handle != nil { keys += 1 }
    return handle != nil
  }
}

final class SessionView: NSView {
  typealias SurfaceBase = MacWorldView
  struct Node {
    let generation: UInt32 = 1
    let flags: UInt32 = 0
  }
  final class Snapshot {
    var scope = ExactSceneColourScope()
    func node(_ id: UInt32) -> Node? { Node() }
    func parent(_ id: UInt32) -> Int { id == 1 ? 10 : -1 }
    func row(_ id: UInt32, _ table: PaneTable) -> ExactSceneColourScope? {
      id == 10 ? scope : nil
    }
  }
  let session = OpaquePointer(bitPattern: 1)
  let snapshot: Snapshot? = Snapshot()
  var views: [UInt32: NSView] = [:]
  var takesSurfaceEvents = true
  var events: [String] = []
  func postSurfaceEvent(_ id: UInt32, _ value: String, failed: Bool = false) {
    let kind = failed ? "imageerror" : "message"
    events.append("\(id) \(kind) \(value)")
  }
}

@MainActor func panesAreApart() -> Bool {
  var clock = SessionView.ShaderPicture.Clock()
  clock.set(1, at: 100)
  clock.set(3, at: 101)
  clock.set(2, at: 101.25)
  clock.set(0, at: 101.5)
  clock.set(1, at: 200)
  guard clock.time == 2.25 else { return false }
  heard = Heard()
  let host = SessionView(frame: .zero)
  func add(_ id: UInt32, _ name: String = "terminal") -> SurfaceView {
    let view = SurfaceView(frame: .zero)
    view.surfaceName = name
    view.attach(to: host, id)
    host.views[id] = view
    view.mountIfNeeded()
    return view
  }
  let window = NSWindow()
  let shader = SurfaceView(frame: NSRect(x: 0, y: 0, width: 200, height: 100))
  window.setContentSize(shader.bounds.size)
  let clip = NSClipView(frame: shader.bounds)
  window.contentView?.addSubview(clip)
  clip.addSubview(shader)
  shader.surfaceName = SessionView.shaderPrefix + "fog"
  shader.attach(to: host, 0)
  shader.mountIfNeeded()
  for (ratio, expected) in [(0.5, 0.5), (2.0, 0.5), (1.0, 1.0)] {
    var args = [UInt8]()
    for field in [
      Array("renderScale".utf8), Array("number".utf8), withUnsafeBytes(of: ratio, Array.init),
    ] {
      args += [UInt8(field.count), 0, 0, 0] + field
    }
    heard.shaderArgs = args
    shader.turned()
    shader.resized = (0, 0, 0)
    shader.wake()
    let scale = window.backingScaleFactor * expected
    guard shader.resized == (UInt32(200 * scale), UInt32(100 * scale), Float(scale)) else {
      return false
    }
  }
  heard.now += 2
  shader.wantsLayer = true
  shader.layer?.backgroundColor = NSColor.red.cgColor
  shader.attach(to: host, 0)
  shader.turned()
  shader.miniaturize(true)
  guard heard.clock == [102, 2, 0], heard.shown == false else { return false }
  heard.now += 1
  shader.miniaturize(false)
  heard.shaderArgs = ["level", "number"].flatMap { [UInt8($0.utf8.count), 0, 0, 0] + $0.utf8 }
  heard.shaderArgs += [8, 0, 0, 0] + withUnsafeBytes(of: 0.5, Array.init)
  shader.turned()
  guard heard.clock == [103, 2, 1], heard.shown == true else { return false }
  heard.active = false
  NotificationCenter.default.post(name: NSApplication.didResignActiveNotification, object: NSApp)
  guard heard.clock == [103, 2, 0] else { return false }
  heard.now += 5
  heard.active = true
  NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: NSApp)
  guard heard.clock == [108, 2, 1] else { return false }
  for reduced in [true, false] {
    heard.reduced = reduced
    NSWorkspace.shared.notificationCenter.post(
      name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
    guard heard.clock == [heard.now, 2, reduced ? 0 : 1] else { return false }
    heard.now += 1
  }
  shader.isHidden = true
  guard heard.shown == false else { return false }
  shader.isHidden = false
  shader.alphaValue = 0
  guard heard.shown == false else { return false }
  shader.alphaValue = 1
  shader.frame.origin.y = 300
  guard heard.shown == false else { return false }
  shader.frame.origin.y = 0
  guard heard.shown == true else { return false }
  let other = NSView(frame: shader.bounds)
  other.clipsToBounds = true
  clip.addSubview(other)
  other.addSubview(shader)
  other.bounds.origin.y = 200
  guard heard.shown == false else { return false }
  other.bounds.origin.y = 0
  guard heard.shown == true else { return false }
  clip.bounds.origin.y = 200
  guard heard.shown == false else { return false }
  clip.bounds.origin.y = 0
  guard heard.shown == true else { return false }
  let button = NSButton(frame: NSRect(x: 10, y: 10, width: 80, height: 30))
  shader.addSubview(button)
  let middle = NSPoint(x: button.bounds.midX, y: button.bounds.midY)
  guard shader.hitTest(button.convert(middle, to: shader.superview)) === button else {
    return false
  }
  for type in ["string", "number"] {
    heard.shaderArgs = ["alphaMode", type, "premultiplied"].flatMap {
      [UInt8($0.utf8.count), 0, 0, 0] + $0.utf8
    }
    shader.turned()
    guard shader.shaderLayer?.isOpaque == (type != "string") else { return false }
  }
  var record: String?
  shader.onRecord = { record = $0 }
  SessionView.ShaderPicture().failed(shader, "lost")
  guard record?.contains("lost") == true else { return false }
  heard.reads = 0
  let (first, second, log) = (add(1), add(2), add(3, "log"))
  let directions = [
    CGPoint(x: -2, y: 1), CGPoint(x: 2, y: 1), CGPoint(x: 0, y: -2), CGPoint(x: 0, y: 2),
  ]
  guard directions.map(first.leaves) == [true, false, true, true],
    directions.map(second.leaves) == [false, true, false, false]
  else { return false }
  guard heard.reads == 3, first.input.listening, !shader.input.listening,
    !shader.acceptsFirstResponder,
    shader.hitTest(shader.convert(NSPoint(x: 130, y: 60), to: shader.superview)) == nil
  else { return false }
  window.appearance = NSAppearance(named: .aqua)
  let scope = NSView()
  window.contentView?.addSubview(scope)
  scope.addSubview(first)
  first.turned()
  guard heard.scheme == 0, heard.accent == 0x1234_56ff else { return false }
  host.snapshot?.scope.scheme = SceneScopeScheme.dark.rawValue | 4
  first.turned()
  guard heard.scheme == 1, heard.accent == 0xabcd_ef80 else { return false }
  host.snapshot?.scope.scheme = 0
  first.turned()
  guard heard.scheme == 0 else { return false }
  scope.appearance = NSAppearance(named: .darkAqua)
  first.viewDidChangeEffectiveAppearance()
  let deadline = Date(timeIntervalSinceNow: 1)
  while heard.scheme == 0 && Date() < deadline {
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01))
  }
  guard heard.scheme == 1, heard.accent == 0xabcd_ef80 else { return false }
  guard heard.args[first.handle!] == "1-abcdef80" else { return false }
  scope.appearance = nil
  window.appearance = NSAppearance(named: .darkAqua)
  first.turned()
  guard heard.scheme == 1 else { return false }
  first.removeFromSuperview()
  first.setAccessibilityLabel("Shell")
  for start in 0...1 {
    let lines = (start..<start + 60).map { "📁 \($0)" }
    let text = lines.joined(separator: "\n")
    let cursor = lines[0].utf16.count + 1
    first.describe(text, ExactWorldRows(height: 10, selected: cursor, selected_len: start * 2))
    guard first.accessibilityRole() == .staticText, first.accessibilityLabel() == "Shell",
      first.accessibilityValue() as? String == text,
      first.accessibilityInsertionPointLineNumber() == 1,
      first.accessibilitySelectedText() == (start == 0 ? "" : "📁")
    else { return false }
    for (i, line) in lines.enumerated() {
      let range = first.accessibilityRange(forLine: i)
      guard first.accessibilityLine(for: range.location) == i,
        first.accessibilityString(for: range) == line + (i < 59 ? "\n" : "")
      else { return false }
    }
  }
  // The reader stops while text is selected.
  noted = []
  first.describe("", ExactWorldRows())
  guard first.accessibilityRole() == .image, noted == [.valueChanged] else { return false }
  let given = [first, second, log].map { heard.args[$0.handle!] }

  heard.sent[second.handle!] = ["title"]
  second.drainWorldOutputs()
  heard.posts = [("terminal", "newest")]
  drainMacWorldCommands(host)
  _ = forwardMacWorldKey(host, event: NSEvent(), down: true)

  let (fourth, fifth) = (add(4), add(5))
  fifth.drainWorldOutputs()
  // The one that ended holds no place, and a new one gets that of the one that left.
  host.views[1] = nil
  let sixth = add(6)
  return given == ["1-abcdef80", "2", "3"]
    && [first, second, log].map(\.commands) == [["newest"], ["newest"], []]
    && [first, second, log].map(\.keys) == [1, 0, 0]
    && [second, log, fourth, sixth].allSatisfy { $0.handle != nil && $0.failure == nil }
    && fifth.handle == nil
    && host.events == [
      "2 message title",
      "5 imageerror At most 4 app surfaces can be mounted at a time. "
        + "Remove one before showing \"terminal\".",
    ]
}
