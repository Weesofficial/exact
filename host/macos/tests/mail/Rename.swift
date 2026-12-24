extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker
    else { fatalError("missing window or wrong owner") }
    let dialogs = MacDialogHost(background: false)
    dialogs.host = host
    host.dialogHostStorage = dialogs
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(8)
      while !ready() {
        if Date() > deadline { fatalError("waiting for \(label)") }
        _ = RunLoop.main.run(mode: .default, before: deadline)
      }
    }
    until("launch") { find("open") != nil }
    window.orderFront(nil)
    defer { window.orderOut(nil) }
    func open(_ expected: String, button: String = "open", fieldID: String = "name") -> NSTextView {
      precondition(host.performAccessiblePress(find(button)!))
      until("attached alert") { dialogs.inputWindow?.sheetParent === window }
      guard let sheet = dialogs.inputWindow, let id = find(fieldID),
        let field = host.views[id] as? NSTextField, field.window === sheet,
        !field.isHiddenOrHasHiddenAncestor, !field.visibleRect.isEmpty
      else { fatalError("Rename deck has no visible text field on its alert") }
      until("initial focus") { field.currentEditor() != nil }
      guard let editor = field.currentEditor() as? NSTextView,
        sheet.firstResponder === editor, editor.string == expected,
        field.accessibilityLabel() == "Deck name"
      else { fatalError("expected focus on \(expected)") }
      if fieldID == "name" {
        // AppKit can select the name before the worker delivers selectText.
        until("first focus selected \(expected)") {
          host.snapshot?.text(find("focus")!) == "1|true" && macEditsSettled(host)
            && editor.selectedRange() == NSRange(location: 0, length: expected.utf16.count)
        }
      }
      return editor
    }
    func button(_ label: String) -> NSButton {
      func search(_ view: NSView) -> NSButton? {
        if let button = view as? NSButton, button.title == label { return button }
        return view.subviews.lazy.compactMap(search).first
      }
      guard let action = search(dialogs.inputWindow!.contentView!) else {
        fatalError("missing \(label)")
      }
      return action
    }
    func click(_ label: String, fieldID: String = "name") {
      button(label).performClick(nil)
      until("dismissal") { window.attachedSheet == nil && dialogs.openDialogCount == 0 }
      if fieldID == "name" {
        until("reset selection on close") { host.snapshot?.text(find("focus")!) == "0|false" }
      }
      guard let field = host.views[find(fieldID)!], field.window === window,
        field.isHiddenOrHasHiddenAncestor
      else { fatalError("prompt field left outside the closed dialog") }
    }
    let parent = host.views[find("name")!]!.superview!
    let order = parent.subviews
    let editor = open("Practice")
    editor.insertText("Lesson", replacementRange: editor.selectedRange())
    editor.insertText("s", replacementRange: editor.selectedRange())
    click("Save")
    precondition(parent.subviews == order, "Save changed the field’s sibling order")
    until("saved last character") { host.snapshot?.text(find("saved")!) == "Lessons" }
    let next = open("Lessons")
    let sheet = next.window!
    let name = host.views[find("name")!] as! NSTextField
    // Programmatic focus selects the whole field in AppKit. Click between letters instead.
    let caret = NSRange(location: 3, length: 0)
    let rect = next.firstRect(forCharacterRange: caret, actualRange: nil)
    let point = sheet.convertPoint(fromScreen: NSPoint(x: rect.midX, y: rect.midY))
    func mouse(_ type: NSEvent.EventType) -> NSEvent {
      NSEvent.mouseEvent(
        with: type, location: point, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: sheet.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 1)!
    }
    precondition(sheet.makeFirstResponder(nil))
    NSApp.postEvent(mouse(.leftMouseUp), atStart: true)
    sheet.sendEvent(mouse(.leftMouseDown))
    until("refocus") { host.snapshot?.text(find("focus")!) == "2|true" && macEditsSettled(host) }
    let refocused = name.currentEditor() as! NSTextView
    precondition(refocused.selectedRange() == caret)
    refocused.insertText("!", replacementRange: refocused.selectedRange())
    until("edit at caret") { host.snapshot?.text(find("draft")!) == "Les!sons" }
    click("Cancel")
    _ = open("Lessons")
    click("Cancel")

    let checkEditor = open("Lessons")
    func replace(_ value: String) {
      checkEditor.selectAll(nil)
      checkEditor.insertText(value, replacementRange: checkEditor.selectedRange())
      until("draft \(value)") { host.snapshot?.text(find("draft")!) == value }
    }
    let remember = button("Remember")
    remember.performClick(nil)
    replace("Personal")
    precondition(remember.isEnabled && remember.state == .on)
    replace("Read only")
    precondition(!remember.isEnabled && remember.state == .off)
    replace("Personal")
    precondition(remember.isEnabled)
    remember.performClick(nil)
    replace("Locked")
    precondition(!remember.isEnabled && remember.state == .off)
    click("Save")
    until("enabled Save") { host.snapshot?.text(find("saved")!) == "Locked" }

    let pending = open("Locked", button: "commit", fieldID: "pending")
    pending.insertText(
      "Review", replacementRange: NSRange(location: 0, length: pending.string.utf16.count))
    precondition(host.snapshot?.text(find("draft")!) == "Locked")
    click("Save", fieldID: "pending")
    until("change before Save") { host.snapshot?.text(find("saved")!) == "Review" }
    precondition(host.snapshot?.text(find("remember")!) == "Yes")

    let retiring = open("Review")
    let opening = dialogs.openAlerts.values.first!
    retiring.deleteBackward(nil)
    until("removed field") { find("name") == nil }
    until("retired prompt") { window.attachedSheet == nil && dialogs.openDialogCount == 0 }
    dialogs.finishAlert(opening, .alertFirstButtonReturn)
    precondition(host.snapshot?.text(find("saved")!) == "Review")
    precondition(host.snapshot?.text(find("draft")!) == "")

    func ask(_ initial: NSControl.StateValue) -> NSButton {
      precondition(host.performAccessiblePress(find("ask")!))
      until("archive alert") { dialogs.inputWindow?.sheetParent === window }
      // A background sheet needs the key-window notification to install Return.
      dialogs.inputWindow!.becomeKey()
      let box = button("Do not ask again")
      precondition(box.state == initial && !box.isHiddenOrHasHiddenAncestor)
      return box
    }
    func respond(_ key: String, _ code: UInt16, _ expected: String) {
      let sheet = dialogs.inputWindow!
      let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: sheet.windowNumber,
        context: nil, characters: key, charactersIgnoringModifiers: key, isARepeat: false,
        keyCode: code)!
      precondition(sheet.performKeyEquivalent(with: event))
      until("archive result \(expected)") {
        window.attachedSheet == nil && dialogs.openDialogCount == 0
          && host.snapshot?.text(find("result")!) == expected
      }
    }
    let target = host.snapshot!.dialogTarget(find("box")!)!
    ask(.off).performClick(nil)
    respond("\r", 36, "1/1/true/true/true")
    precondition(host.snapshot?.node(target.node)?.generation == target.generation)
    let cancel = ask(.on)
    let retired = dialogs.openAlerts.values.first!
    cancel.performClick(nil)
    respond("\u{1b}", 53, "1/2/true/false/true")
    let again = ask(.on)
    dialogs.finishAlert(retired, .alertFirstButtonReturn)
    precondition(dialogs.openDialogCount == 1)
    again.performClick(nil)
    respond("\r", 36, "2/3/false/false/false")

    _ = open("", button: "commit", fieldID: "pending")
    let id = find("pending")!
    let field = host.views[id] as! NSTextField
    host.retireWindow()
    until("dismissal on retirement") { window.attachedSheet == nil && host.session == nil }
    guard dialogs.openDialogCount == 0, !dialogs.isExternallyHostedDialog(id),
      field.window === window, field.currentEditor() == nil
    else { fatalError("retirement left the prompt attached") }
  }
}
