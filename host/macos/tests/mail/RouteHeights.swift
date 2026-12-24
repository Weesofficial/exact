extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker
    else { fatalError("missing window or wrong owner") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func view(_ name: String) -> NSView? { find(name).flatMap { host.views[$0] } }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(5)
      while !ready() {
        if Date() > deadline {
          let pane = view("form")?.window?.contentView
          let message =
            "waiting for \(label), safe \(String(describing: pane?.safeAreaRect)), root \(String(describing: view("form")?.frame)), child \(String(describing: view("options")?.window?.contentView?.bounds))"
          FileHandle.standardError.write(Data((message + "\n").utf8))
          fatalError(message)
        }
        RunLoop.main.run(mode: .default, before: deadline)
      }
    }
    func press(_ name: String) {
      until(name) { view(name)?.window != nil && !host.routeSheets.probePending }
      precondition(host.performAccessiblePress(find(name)!))
    }
    until("settled document") { view("show")?.window === window && host.bounds.height > 0 }
    let document = host.bounds
    press("show")
    until("open form") { view("form")?.window?.sheetParent === window }
    let form = view("form")!
    let sheet = form.window!
    let pane = sheet.contentView!
    func fit(_ height: CGFloat, top: CGFloat, bottom: CGFloat) {
      until("body \(height), top \(top), bottom \(bottom)") {
        guard let button = view("finish"), button.window === sheet else { return false }
        let visible = pane.safeAreaRect.intersection(pane.bounds)
        return pane.safeAreaInsets.top == top && pane.safeAreaInsets.bottom == bottom
          && visible.height == height && form.frame == visible
          && button.convert(button.bounds, to: pane).maxY == visible.maxY
          && !host.routeSheets.probePending
      }
      precondition(
        host.bounds == document && sheet.sheetParent === window && host.routeSheets.front === sheet)
    }
    fit(240, top: 0, bottom: 0)
    func presenterWidth(_ width: CGFloat, expected: CGFloat, page: NSView = form) {
      window.setContentSize(CGSize(width: width, height: window.contentView!.frame.height))
      until("width \(expected) in \(width) on \(page === form ? "form" : "detail")") {
        host.bounds.width == width && pane.bounds.width == expected
          && page.window === sheet && page.bounds.width == expected
          && !host.routeSheets.probePending
      }
    }
    precondition(document.width > 640)
    presenterWidth(document.width, expected: 640)
    press("caption")
    func captionHeight(_ matches: (CGFloat) -> Bool) {
      until("caption fits at \(pane.bounds.width)") {
        guard let caption = view("days") else { return false }
        return matches(caption.frame.height) && pane.bounds.height == 240 + caption.frame.height
          && !host.routeSheets.probePending
      }
    }
    captionHeight { $0 > 0 }
    let line = view("days")!.frame.height
    presenterWidth(420, expected: 420)
    captionHeight { $0 > line }
    presenterWidth(document.width, expected: 640)
    captionHeight { $0 == line }
    press("caption")
    fit(240, top: 0, bottom: 0)
    press("push")
    until("detail in form") { view("detail")?.window === sheet && !host.routeSheets.probePending }
    let detail = view("detail")!
    presenterWidth(420, expected: 420, page: detail)
    presenterWidth(document.width, expected: 640, page: detail)
    press("pop")
    until("return to form") { view("detail") == nil }
    fit(240, top: 0, bottom: 0)
    pane.additionalSafeAreaInsets = .init(top: 9, left: 13, bottom: 17, right: 0)
    fit(240, top: 9, bottom: 17)
    press("edge")
    until("form takes just the bottom edge") {
      guard let button = view("finish") else { return false }
      return pane.safeAreaInsets.bottom == 17 && form.frame.minY == 9
        && form.frame.minX == 13 && form.frame.height == 240 && pane.bounds.height == 249
        && button.convert(button.bounds, to: pane).maxY == pane.bounds.maxY
        && !host.routeSheets.probePending
    }
    press("edge")
    fit(240, top: 9, bottom: 17)
    func shiftedForm(_ top: CGFloat, bottom: CGFloat) {
      until("positioned form with top \(top), bottom \(bottom)") {
        guard let button = view("finish") else { return false }
        return form.frame.minY == top + 22 && form.frame.height == 240
          && pane.bounds.height == top + 22 + 240 + bottom
          && button.convert(button.bounds, to: pane).maxY == pane.bounds.maxY - bottom
          && !host.routeSheets.probePending
      }
    }
    press("shift")
    shiftedForm(9, bottom: 17)
    press("cover")
    shiftedForm(0, bottom: 0)
    press("shift")
    until("covered form") {
      window.styleMask.contains(.fullSizeContentView) && pane.bounds.height == 240
        && form.frame == pane.bounds && !host.routeSheets.probePending
    }
    press("cover")
    fit(240, top: 9, bottom: 17)
    press("grow")
    fit(288, top: 9, bottom: 17)
    pane.additionalSafeAreaInsets.bottom = -13
    fit(288, top: 9, bottom: -13)
    pane.additionalSafeAreaInsets.bottom = 0
    fit(288, top: 9, bottom: 0)
    pane.additionalSafeAreaInsets = .init()
    fit(288, top: 0, bottom: 0)
    let original = window.contentView!.frame.size
    window.setContentSize(CGSize(width: original.width, height: 210))
    until("presenter limits the form") {
      window.contentLayoutRect.height < 288 && pane.bounds.height == window.contentLayoutRect.height
        && !host.routeSheets.probePending
    }
    window.setContentSize(original)
    fit(288, top: 0, bottom: 0)
    let width = pane.bounds.width - 80
    sheet.setContentSize(CGSize(width: width, height: 288))
    until("native width") { form.bounds.width == width && !host.routeSheets.probePending }
    presenterWidth(720, expected: width)
    presenterWidth(document.width, expected: width)
    press("choose")
    until("nested half") {
      guard let child = view("options")?.window, child.sheetParent === sheet,
        let body = child.contentView
      else { return false }
      return body.bounds.height == 144 && body.bounds.width == width
        && view("options")?.frame == body.bounds
        && view("done")?.window === child && pane.bounds.height == 288
    }
    press("done")
    until("return") { host.routeSheets.front === sheet && view("done") == nil }
    press("grow")
    fit(240, top: 0, bottom: 0)
    precondition(pane.bounds.width == width)
    sheet.setContentSize(CGSize(width: width, height: 350))
    until("native resize") { pane.bounds.height == 350 && !host.routeSheets.probePending }
    press("grow")
    until("user height") { form.frame.height == 288 && !host.routeSheets.probePending }
    precondition(pane.bounds.height == 350)
    press("choose")
    until("half of resized form") {
      view("options")?.window?.sheetParent === sheet && view("options")?.bounds.height == 175
    }
    let child = view("options")!.window!
    func resizeParent(_ height: CGFloat, expected: CGFloat) {
      sheet.setContentSize(CGSize(width: width, height: height))
      until("child height \(expected) after parent resize to \(height)") {
        child.sheetParent === sheet && view("options")?.window === child
          && child.contentView?.bounds.height == expected
          && view("options")?.bounds.height == expected
          && pane.bounds.height == height && !host.routeSheets.probePending
      }
    }
    resizeParent(310, expected: 155)
    resizeParent(360, expected: 180)
    child.setContentSize(CGSize(width: width, height: 194))
    until("manual child height") { view("options")?.bounds.height == 194 }
    resizeParent(330, expected: 194)
    press("done")
    until("last return") { host.routeSheets.front === sheet && view("done") == nil }
    press("finish")
    until("close form") { host.routeSheets.front == nil && view("form") == nil }

    let root = NSView(frame: window.contentView!.bounds)
    window.contentView = root
    host.frame = root.bounds.insetBy(dx: 40, dy: 60)
    root.addSubview(host)
    for fullSize in [false, true] {
      if fullSize { window.styleMask.insert(.fullSizeContentView) }
      window.layoutIfNeeded()
      root.setBoundsSize(CGSize(width: root.frame.width / 2, height: root.frame.height))
      let frame = host.frame
      press("show")
      until("embedded form") { view("form")?.window?.sheetParent === window }
      let page = view("form")!
      let presented = page.window!
      let body = presented.contentView!
      body.additionalSafeAreaInsets = .init(top: 9, left: 13, bottom: 17, right: 0)
      for (i, cover) in [false, true, false].enumerated() {
        if i != 0 { press("cover") }
        until("embedded fit \(cover) with full-size window \(fullSize)") {
          guard let button = view("finish"), button.window === presented else { return false }
          let expected = cover ? body.bounds : body.safeAreaRect
          return host.session.map { exact_session_viewport_cover($0) } == cover
            && body.bounds.width == 640 && body.bounds.height == (cover ? 288 : 314)
            && page.frame == expected
            && button.convert(button.bounds, to: body).maxY == expected.maxY
            && !host.routeSheets.probePending
        }
        precondition(window.styleMask.contains(.fullSizeContentView) == fullSize)
        precondition(
          host.frame == frame && page.window === presented && presented.sheetParent === window)
      }
      press("finish")
      until("close embedded form") { host.routeSheets.front == nil && view("form") == nil }
    }
  }
}
