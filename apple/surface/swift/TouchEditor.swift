import UIKit

private final class DraftPosition: UITextPosition {
  let offset: Int
  init(_ offset: Int) { self.offset = offset }
}

private final class DraftRange: UITextRange {
  let range: NSRange
  init(_ range: NSRange) { self.range = range }
  override var start: UITextPosition { DraftPosition(range.location) }
  override var end: UITextPosition { DraftPosition(range.upperBound) }
  override var isEmpty: Bool { range.length == 0 }
}

final class WritingSurface: EditingSurface, UITextInput {
  weak var inputDelegate: UITextInputDelegate?
  lazy var tokenizer: UITextInputTokenizer = UITextInputStringTokenizer(textInput: self)
  var markedTextStyle: [NSAttributedString.Key: Any]?
  var autocapitalizationType = UITextAutocapitalizationType.none
  var autocorrectionType = UITextAutocorrectionType.no
  var spellCheckingType = UITextSpellCheckingType.no
  var smartQuotesType = UITextSmartQuotesType.no
  var smartDashesType = UITextSmartDashesType.no
  var smartInsertDeleteType = UITextSmartInsertDeleteType.no
  private lazy var noKeyboard = UIView()
  override var inputView: UIView? { editing ? nil : noKeyboard }
  private var active: Bool { editing && isFirstResponder && acceptsInput }

  private lazy var tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
  @objc private func tapped() { _ = becomeFirstResponder() }

  override func turned() {
    let wasEditing = editing
    super.turned()
    guard editing != wasEditing else { return }
    if editing {
      tap.cancelsTouchesInView = false
      addGestureRecognizer(tap)
    } else {
      removeGestureRecognizer(tap)
    }
    if isFirstResponder { reloadInputViews() }
  }

  override func cancelDraft() {
    guard draft.length > 0 else { return }
    let delegate = inputDelegate
    delegate?.textWillChange(self)
    super.cancelDraft()
    delegate?.textDidChange(self)
  }

  override func moveCursor(to next: CGRect) {
    let delegate = active ? inputDelegate : nil
    delegate?.selectionWillChange(self)
    super.moveCursor(to: next)
    delegate?.selectionDidChange(self)
  }

  // A window can join a scene after the canvas moves into it.
  @objc private func deactivating(_ notification: Notification) {
    if let scene = window?.windowScene, notification.object as AnyObject? === scene {
      cancelDraft()
    }
  }

  override func willMove(toWindow next: UIWindow?) {
    let center = NotificationCenter.default
    if let window {
      cancelDraft()
      center.removeObserver(self, name: UIWindow.didResignKeyNotification, object: window)
      center.removeObserver(self, name: UIScene.willDeactivateNotification, object: nil)
    }
    if let next {
      center.addObserver(
        self, selector: #selector(lostFocus(_:)), name: UIWindow.didResignKeyNotification,
        object: next)
      center.addObserver(
        self, selector: #selector(deactivating(_:)), name: UIScene.willDeactivateNotification,
        object: nil)
    }
    super.willMove(toWindow: next)
  }

  // UIKit must see the presses that it turns into edits, including commands
  // that choose a candidate while composing.
  override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    for press in presses { super.pressesBegan([press], with: event) }
  }

  override func forwardPresses(_ presses: Set<UIPress>, down: Bool, timestamp: TimeInterval) -> Bool
  {
    guard active && down else {
      return super.forwardPresses(presses, down: down, timestamp: timestamp)
    }
    let physical = presses.filter { press in
      guard let key = press.key else { return true }
      if !key.modifierFlags.intersection([.command, .control]).isEmpty { return true }
      if draft.length > 0 { return false }
      switch key.keyCode.rawValue {
      case UIKeyboardHIDUsage.keyboardA.rawValue...UIKeyboardHIDUsage.keyboard0.rawValue,
        UIKeyboardHIDUsage.keyboardSpacebar.rawValue...UIKeyboardHIDUsage.keyboardSlash.rawValue,
        UIKeyboardHIDUsage.keyboardNonUSBackslash.rawValue,
        UIKeyboardHIDUsage.keyboardInternational1.rawValue,
        UIKeyboardHIDUsage.keyboardInternational3.rawValue:
        return false
      default: break
      }
      return !key.characters.unicodeScalars.contains {
        !CharacterSet.controlCharacters.contains($0) && !(0xf700...0xf747).contains($0.value)
      }
    }
    return super.forwardPresses(physical, down: down, timestamp: timestamp)
  }

  var hasText: Bool { true }
  func insertText(_ text: String) { if active { write(text) } }
  func deleteBackward() { if active { erase(forward: false) } }
  func setMarkedText(_ text: String?, selectedRange: NSRange) {
    if active { write(text ?? "", marked: selectedRange) }
  }
  func unmarkText() {
    if active && draft.length > 0 { write(draft as String) }
  }
  func text(in range: UITextRange) -> String? {
    guard let range = range as? DraftRange, let kept = withinDraft(range.range) else { return nil }
    return draft.substring(with: kept)
  }
  func replace(_ range: UITextRange, withText text: String) {
    if active, let range = range as? DraftRange { write(text, replacing: range.range) }
  }

  var selectedTextRange: UITextRange? {
    get { DraftRange(selection) }
    set {
      if let range = newValue as? DraftRange, let kept = withinDraft(range.range) {
        selection = kept
      }
    }
  }
  var markedTextRange: UITextRange? {
    draft.length == 0 ? nil : DraftRange(NSRange(0..<draft.length))
  }
  var beginningOfDocument: UITextPosition { DraftPosition(0) }
  var endOfDocument: UITextPosition { DraftPosition(draft.length) }
  private func index(_ position: UITextPosition) -> Int {
    (position as? DraftPosition)?.offset ?? 0
  }
  func textRange(from: UITextPosition, to: UITextPosition) -> UITextRange? {
    let (a, b) = (index(from), index(to))
    return withinDraft(NSRange(min(a, b)..<max(a, b))).map(DraftRange.init)
  }
  func position(from: UITextPosition, offset: Int) -> UITextPosition? {
    let start = index(from)
    guard offset >= -start, offset <= draft.length - start else { return nil }
    return DraftPosition(start + offset)
  }
  private func backward(_ direction: UITextLayoutDirection) -> Bool {
    direction == .left || direction == .up
  }
  func position(from: UITextPosition, in direction: UITextLayoutDirection, offset: Int)
    -> UITextPosition?
  {
    guard offset != .min else { return nil }
    return position(from: from, offset: backward(direction) ? -offset : offset)
  }
  func compare(_ a: UITextPosition, to b: UITextPosition) -> ComparisonResult {
    index(a) == index(b)
      ? .orderedSame : index(a) < index(b) ? .orderedAscending : .orderedDescending
  }
  func offset(from: UITextPosition, to: UITextPosition) -> Int { index(to) - index(from) }
  func position(within range: UITextRange, farthestIn direction: UITextLayoutDirection)
    -> UITextPosition?
  {
    backward(direction) ? range.start : range.end
  }
  func characterRange(byExtending position: UITextPosition, in direction: UITextLayoutDirection)
    -> UITextRange?
  {
    let at = index(position) - (backward(direction) ? 1 : 0)
    guard (0..<draft.length).contains(at) else { return nil }
    return DraftRange(draft.rangeOfComposedCharacterSequence(at: at))
  }
  func baseWritingDirection(for _: UITextPosition, in _: UITextStorageDirection)
    -> NSWritingDirection
  { .natural }
  func setBaseWritingDirection(_: NSWritingDirection, for _: UITextRange) {}
  func firstRect(for _: UITextRange) -> CGRect { cursor }
  func caretRect(for _: UITextPosition) -> CGRect { cursor }
  func selectionRects(for _: UITextRange) -> [UITextSelectionRect] { [] }
  func closestPosition(to _: CGPoint) -> UITextPosition? { DraftPosition(selection.upperBound) }
  func closestPosition(to _: CGPoint, within range: UITextRange) -> UITextPosition? { range.end }
  func characterRange(at _: CGPoint) -> UITextRange? { nil }
}
