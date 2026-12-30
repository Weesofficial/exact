import Foundation

/// All ranges are UTF-16 offsets in the draft. The drawer owns the document outside it.
@MainActor
class EditingSurface: SurfaceView {
  private(set) var editing = false
  private(set) var draft: NSString = ""
  private(set) var mark = NSRange(0..<0)
  var selection = NSRange(0..<0)
  private(set) var cursor = CGRect(x: 0, y: 0, width: 1, height: 16)

  override func turned() {
    super.turned()
    guard editing != wantsText else { return }
    editing = wantsText
    if !editing { cancelDraft() }
  }

  override func drainWorldOutputs() {
    super.drainWorldOutputs()
    guard editing, let handle else { return }
    withUnsafeTemporaryAllocation(of: Float.self, capacity: 3) { place in
      if exact_world_surface_cursor(handle, place.baseAddress!) {
        let next = CGRect(
          x: CGFloat(place[0]), y: CGFloat(place[1]), width: 1, height: CGFloat(place[2]))
        if next != cursor { moveCursor(to: next) }
      }
    }
  }

  func moveCursor(to next: CGRect) { cursor = next }

  @objc func lostFocus(_ notification: Notification) { cancelDraft() }

  func cancelDraft() {
    if draft.length != 0 { send("") }
  }

  override func resignFirstResponder() -> Bool {
    cancelDraft()
    return super.resignFirstResponder()
  }

  func withinDraft(_ range: NSRange) -> NSRange? {
    guard range.location >= 0, range.location <= draft.length,
      range.length >= 0, range.length <= draft.length - range.location
    else { return nil }
    func boundary(_ index: Int) -> Int {
      if index > 0, index < draft.length, UTF16.isTrailSurrogate(draft.character(at: index)) {
        return index - 1
      }
      return index
    }
    return NSRange(boundary(range.location)..<boundary(range.upperBound))
  }

  func write(
    _ text: String, replacing range: NSRange? = nil, marked selectionInMark: NSRange? = nil
  ) {
    var next = text
    var offset = 0
    if let range {
      // AppKit uses NSNotFound for the current mark. A zero-length range inserts beside it.
      guard let replace = withinDraft(range.location == NSNotFound ? mark : range) else { return }
      offset = replace.location
      next = draft.replacingCharacters(in: replace, with: text)
    }
    guard let selected = selectionInMark, !text.isEmpty else {
      if draft.length > 0 || !next.isEmpty { send(next) }
      return
    }
    guard send(next, marking: NSRange(location: offset, length: text.utf16.count)) else { return }
    selection = NSRange(location: mark.upperBound, length: 0)
    if selected.location >= 0, selected.location <= mark.length,
      selected.length <= mark.length - selected.location
    {
      let range = NSRange(location: offset + selected.location, length: selected.length)
      if let kept = withinDraft(range) { selection = kept }
    }
  }

  @discardableResult private func send(_ text: String, marking range: NSRange = NSRange(0..<0))
    -> Bool
  {
    guard let handle else { return false }
    var value = text
    let accepted = value.withUTF8 {
      exact_world_surface_text(handle, $0.baseAddress, $0.count, range.location, range.upperBound)
    }
    guard accepted else {
      onRefusal?("Canvas input is full. Send up to 64 KiB per frame.")
      return false
    }
    mark = range
    draft = range.length == 0 ? "" : text as NSString
    selection = NSRange(0..<0)
    return true
  }

  func erase(forward: Bool) {
    guard let handle else { return }
    if draft.length == 0 {
      if !exact_world_surface_delete(handle, forward) {
        onRefusal?("Canvas input is full. Try again after the next frame.")
      }
      return
    }
    var range = selection
    if range.length == 0 {
      let index = range.location - (forward ? 0 : 1)
      guard (0..<draft.length).contains(index) else { return }
      range = draft.rangeOfComposedCharacterSequence(at: index)
    }
    func afterCut(_ offset: Int) -> Int {
      offset - min(range.length, max(0, offset - range.location))
    }
    let remaining = NSRange(afterCut(mark.location)..<afterCut(mark.upperBound))
    let next = draft.replacingCharacters(in: range, with: "")
    if remaining.length == 0 {
      send(next)
    } else if send(next, marking: remaining) {
      selection = NSRange(location: range.location, length: 0)
    }
  }
}
