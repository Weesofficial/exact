import UIKit

// The Catalyst executable has no application. Model the window and responder chain here.
class SurfaceView: UIResponder {
  final class UIWindow: NSObject {
    static let didResignKeyNotification = UIKit.UIWindow.didResignKeyNotification
    var windowScene: NSObject?
  }

  var window: UIWindow?
  var edits = [String]()
  var wantsText = true
  var acceptsInput = true
  var reloads = 0
  override var isFirstResponder: Bool { acceptsInput }
  override func resignFirstResponder() -> Bool {
    acceptsInput = false
    return true
  }
  override func reloadInputViews() { reloads += 1 }
  func addGestureRecognizer(_ tap: UIGestureRecognizer) {}
  func removeGestureRecognizer(_ tap: UIGestureRecognizer) {}
  func willMove(toWindow next: UIWindow?) { window = next }
  func turned() {}
  func drainWorldOutputs() {}
  func forwardPresses(_ presses: Set<UIPress>, down: Bool, timestamp: TimeInterval) -> Bool {
    !presses.isEmpty
  }
}

private final class LetterKey: UIKey {
  var held: UIKeyModifierFlags = []
  var usage = UIKeyboardHIDUsage.keyboardC
  override var keyCode: UIKeyboardHIDUsage { usage }
  override var characters: String { usage == .keyboardC ? "c" : "" }
  override var modifierFlags: UIKeyModifierFlags { held }
}

private final class LetterPress: UIPress {
  let letter = LetterKey()
  override var key: UIKey? { letter }
}

private final class Observer: NSObject, UITextInputDelegate {
  var marked = [Bool]()
  var positions = [CGFloat]()
  func textWillChange(_ input: UITextInput?) { marked.append(input?.markedTextRange != nil) }
  func textDidChange(_ input: UITextInput?) { marked.append(input?.markedTextRange != nil) }
  func selectionWillChange(_ input: UITextInput?) {
    if let input { positions.append(input.caretRect(for: input.endOfDocument).minX) }
  }
  func selectionDidChange(_ input: UITextInput?) {
    if let input { positions.append(input.caretRect(for: input.endOfDocument).minX) }
  }
}

@MainActor func hearEdits(_ view: SurfaceView & UITextInput) -> [String] {
  var failures = [String]()
  func check(_ ok: Bool, _ name: String) {
    if !ok { failures.append(name) }
  }
  let observer = Observer()
  view.inputDelegate = observer
  let window = SurfaceView.UIWindow()
  view.willMove(toWindow: window)
  view.turned()
  let client: UITextInput = view
  let press = LetterPress()
  func physical(_ usage: UIKeyboardHIDUsage) -> Bool {
    press.letter.usage = usage
    return view.forwardPresses([press], down: true, timestamp: 0)
  }
  check(!physical(.keyboardC), "letter")
  press.letter.held = .control
  check(physical(.keyboardC), "shortcut")
  press.letter.held = []
  check(view.forwardPresses([press], down: false, timestamp: 0), "release")
  for usage in [
    UIKeyboardHIDUsage.keyboardNonUSBackslash, .keyboardInternational1, .keyboardInternational3,
  ] {
    check(!physical(usage), "dead key \(usage.rawValue)")
  }
  let commands: [UIKeyboardHIDUsage] = [
    .keyboardReturnOrEnter, .keypadEnter, .keyboardDeleteOrBackspace, .keyboardLeftArrow,
  ]
  for command in commands { check(physical(command), "physical command") }
  client.setMarkedText("に", selectedRange: NSRange(1..<1))
  for command in commands { check(!physical(command), "candidate selection") }
  client.setMarkedText("にほん", selectedRange: NSRange(3..<3))
  precondition(client.text(in: client.markedTextRange!) == "にほん")
  view.drainWorldOutputs()
  view.drainWorldOutputs()
  check(observer.positions == [0, 20], "caret change")
  let rect = CGRect(x: 20, y: 40, width: 1, height: 18)
  precondition(client.firstRect(for: client.markedTextRange!) == rect)
  precondition(client.caretRect(for: client.endOfDocument) == rect)
  client.insertText("日本")
  client.unmarkText()
  precondition(client.markedTextRange == nil)
  client.deleteBackward()
  client.setMarkedText("é𐐀", selectedRange: NSRange(3..<3))
  let start = client.beginningOfDocument
  let pair = client.position(from: start, offset: 2)!
  precondition(client.text(in: client.textRange(from: start, to: pair)!) == "é")
  client.deleteBackward()
  client.unmarkText()
  client.setMarkedText("中文", selectedRange: NSRange(1..<2))
  client.replace(client.selectedTextRange!, withText: "国")
  check(view.edits == ["~に", "~にほん", "+日本", "back", "~é𐐀", "~é", "+é", "~中文", "+中国"], "edits")
  client.setMarkedText("にほん", selectedRange: NSRange(2..<2))
  client.deleteBackward()
  check(client.offset(from: start, to: client.selectedTextRange!.start) == 1, "middle caret")
  client.deleteBackward()
  check(view.edits.suffix(2) == ["~にん", "~ん"], "second backspace")
  let center = NotificationCenter.default
  let scene = NSObject()
  center.post(name: UIScene.willDeactivateNotification, object: scene)
  check(client.markedTextRange != nil, "unrelated scene")
  window.windowScene = scene
  center.post(name: UIScene.willDeactivateNotification, object: scene)
  check(client.markedTextRange == nil, "late scene")
  view.willMove(toWindow: nil)
  let next = SurfaceView.UIWindow()
  next.windowScene = NSObject()
  view.willMove(toWindow: next)
  client.setMarkedText("か", selectedRange: NSRange(1..<1))
  center.post(name: UIWindow.didResignKeyNotification, object: window)
  center.post(name: UIScene.willDeactivateNotification, object: scene)
  check(client.markedTextRange != nil, "old scene")
  observer.marked = []
  center.post(name: UIScene.willDeactivateNotification, object: next.windowScene)
  check(observer.marked == [true, false] && view.edits.suffix(2) == ["~か", "+"], "scene blur")
  client.setMarkedText("拼", selectedRange: NSRange(1..<1))
  observer.marked = []
  center.post(name: UIWindow.didResignKeyNotification, object: next)
  check(observer.marked == [true, false] && view.edits.suffix(2) == ["~拼", "+"], "window blur")
  client.setMarkedText("文", selectedRange: NSRange(1..<1))
  view.wantsText = false
  view.turned()
  check(view.edits.suffix(2) == ["~文", "+"] && client.markedTextRange == nil, "mode cancellation")
  check(
    view.isFirstResponder && view.reloads == 2 && view.inputView != nil && physical(.keyboardC),
    "key focus")
  view.wantsText = true
  view.turned()
  client.setMarkedText("未", selectedRange: NSRange(1..<1))
  precondition(view.resignFirstResponder())
  client.insertText("stale")
  check(view.edits.suffix(2) == ["~未", "+"], "resign")
  return failures
}
