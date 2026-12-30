import AppKit

private final class Conversion: NSTextInputContext {
  override func handleEvent(_ event: NSEvent) -> Bool {
    guard event.keyCode == 38 else { return false }
    client.insertText("字", replacementRange: NSRange(location: NSNotFound, length: 0))
    return true
  }
}

class SurfaceView: NSView {
  var conversion: NSTextInputContext?
  override var inputContext: NSTextInputContext? { conversion ?? super.inputContext }

  var edits = [String]()
  var wantsText = true

  override var acceptsFirstResponder: Bool { true }
  override var isFlipped: Bool { true }
  override func keyDown(with event: NSEvent) { edits.append("key") }
  func turned() {}
  func drainWorldOutputs() {}
}

@MainActor func hearsText(_ view: SurfaceView & NSTextInputClient) -> Bool {
  let window = NSWindow(
    contentRect: NSRect(x: 40, y: 70, width: 400, height: 300),
    styleMask: .titled, backing: .buffered, defer: false)
  view.frame = NSRect(x: 10, y: 30, width: 300, height: 200)
  window.contentView!.addSubview(view)
  view.turned()
  precondition(window.makeFirstResponder(view))
  let client: NSTextInputClient = view
  let none = NSRange(location: NSNotFound, length: 0)
  client.setMarkedText("に", selectedRange: NSRange(1..<1), replacementRange: none)
  client.setMarkedText(
    NSAttributedString(string: "にほん"), selectedRange: NSRange(0..<3),
    replacementRange: none)
  precondition(client.markedRange() == NSRange(0..<3))
  precondition(client.selectedRange() == NSRange(0..<3))
  precondition(
    client.attributedSubstring(forProposedRange: NSRange(1..<3), actualRange: nil)?.string == "ほん"
  )
  view.drainWorldOutputs()
  let rect = view.convert(NSRect(x: 20, y: 40, width: 1, height: 18), to: nil)
  precondition(
    client.firstRect(forCharacterRange: NSRange(0..<0), actualRange: nil)
      == window.convertToScreen(rect))
  var actual = none
  _ = client.firstRect(forCharacterRange: NSRange(1..<2), actualRange: &actual)
  let subrange = actual == NSRange(1..<2)
  view.setFrameSize(NSSize(width: 15, height: 30))
  let visible = window.convertToScreen(view.convert(view.bounds, to: nil))
  let inside = visible.contains(
    client.firstRect(forCharacterRange: NSRange(1..<2), actualRange: nil))
  client.insertText("日本", replacementRange: none)
  client.unmarkText()
  precondition(!client.hasMarkedText())
  client.setMarkedText("にほん", selectedRange: NSRange(1..<1), replacementRange: none)
  client.doCommand(by: #selector(NSResponder.deleteForward(_:)))
  guard client.selectedRange() == NSRange(1..<1) else { return false }
  client.doCommand(by: #selector(NSResponder.deleteBackward(_:)))
  client.unmarkText()
  client.setMarkedText("拼", selectedRange: NSRange(1..<1), replacementRange: none)
  client.unmarkText()
  func press(_ flags: NSEvent.ModifierFlags, _ code: UInt16 = 0, _ text: String = "a") {
    view.keyDown(
      with: NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 1,
        windowNumber: window.windowNumber, context: nil, characters: text,
        charactersIgnoringModifiers: text, isARepeat: false, keyCode: code)!)
  }
  press([])
  press(.control)
  press([], 36, "\r")
  press([], 51, "\u{7f}")
  client.doCommand(by: #selector(NSResponder.deleteForward(_:)))
  client.setMarkedText("未", selectedRange: NSRange(1..<1), replacementRange: none)
  NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: window)
  guard !client.hasMarkedText() else { return false }
  client.setMarkedText("é", selectedRange: NSRange(1..<1), replacementRange: none)
  precondition(window.makeFirstResponder(nil))
  client.insertText("stale", replacementRange: none)
  precondition(window.makeFirstResponder(view))
  client.setMarkedText("a𐐀", selectedRange: NSRange(3..<3), replacementRange: none)
  client.insertText("b", replacementRange: NSRange(1..<3))
  client.setMarkedText("にほん", selectedRange: NSRange(3..<3), replacementRange: none)
  client.insertText("日本", replacementRange: NSRange(0..<0))
  client.setMarkedText("a𐐀", selectedRange: NSRange(3..<3), replacementRange: none)
  client.insertText("b", replacementRange: NSRange(0..<1))
  client.setMarkedText("にほん", selectedRange: NSRange(3..<3), replacementRange: none)
  client.setMarkedText("𐐀a", selectedRange: NSRange(3..<3), replacementRange: NSRange(1..<2))
  client.doCommand(by: #selector(NSResponder.deleteBackward(_:)))
  let marked = client.markedRange() == NSRange(1..<3)
  client.insertText("本", replacementRange: none)
  view.conversion = Conversion(client: client)
  client.setMarkedText("じ", selectedRange: NSRange(1..<1), replacementRange: none)
  press(.control, 38, "\u{a}")
  press(.control, 38, "\u{a}")
  view.conversion = nil
  client.setMarkedText("か", selectedRange: NSRange(1..<1), replacementRange: none)
  view.wantsText = false
  view.turned()
  press([])
  let expected = [
    "~に", "~にほん", "+日本", "~にほん", "~にん", "~ん", "+ん", "~拼", "+拼", "+a", "key", "key", "back",
    "forward", "~未", "+", "~é", "+", "~a𐐀", "+ab", "~にほん", "+日本にほん",
    "~a𐐀", "+b𐐀", "~にほん", "~[1,4]に𐐀aん", "~[1,3]に𐐀ん", "+に本ん", "~じ", "+字", "key", "~か", "+", "key",
  ]
  return subrange && inside && marked && view.edits == expected
}
