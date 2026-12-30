import XCTest

@MainActor final class ListEditTests: XCTestCase {
  func testEdit() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    app.launch()
    func focus(_ list: String) {
      app.descendants(matching: .any)[list].coordinate(
        withNormalizedOffset: CGVector(dx: 0.5, dy: 0.9)
      ).tap()
    }
    func wait(_ value: String, until ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline { return XCTFail("Expected \(value)\n\(app.debugDescription)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func expect(_ value: String, in label: String = "log") {
      let log = app.staticTexts[label]
      wait(value) { log.exists && log.label == value }
    }
    func edit(copy: Bool, cut: Bool, choose: String? = nil) {
      if !system.statusBars.buttons["Edit"].exists {
        system.statusBars.staticTexts["Decks"].tap()
      }
      system.statusBars.buttons["Edit"].tap()
      for (title, enabled) in [("Copy", copy), ("Cut", cut)] {
        let row = system.collectionViews.buttons.matching(
          NSPredicate(format: "label BEGINSWITH %@", title)
        ).firstMatch
        wait(title) { row.exists }
        XCTAssertEqual(row.isEnabled, enabled, title)
        if choose == title { return row.tap() }
      }
      app.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.7)).tap()
    }

    expect("-")
    focus("cards")
    app.typeKey(.rightArrow, modifierFlags: [])
    app.typeKey("c", modifierFlags: .command)
    expect("- copy B+C")
    app.typeKey("x", modifierFlags: .command)
    let keys = "- copy B+C cut B+C"
    expect(keys)

    let chosen = app.staticTexts["chosen"].label
    let field = app.textFields["editB"]
    field.tap()
    app.typeKey("a", modifierFlags: .command)
    app.typeKey("c", modifierFlags: .command)
    app.typeKey("x", modifierFlags: .command)
    wait("empty field") { field.value as? String == "" }
    app.typeKey("v", modifierFlags: .command)
    wait("field paste") { field.value as? String == "draft" }
    XCTAssertEqual(app.staticTexts["chosen"].label, chosen)
    expect(keys)

    // SpringBoard exposes the iPad menu bar to XCTest from iPadOS 27.
    guard #available(iOS 27, *) else { return }
    focus("cards")
    edit(copy: true, cut: true, choose: "Copy")
    expect(keys + " copy B+C")
    edit(copy: true, cut: true, choose: "Cut")
    let result = keys + " copy B+C cut B+C"
    expect(result)

    app.buttons["lock"].tap()
    edit(copy: false, cut: false)
    app.buttons["lock"].tap()
    edit(copy: true, cut: true)
    app.buttons["toggle"].tap()
    edit(copy: false, cut: false)
    app.buttons["toggle"].tap()
    edit(copy: true, cut: true)
    app.buttons["open"].tap()
    expect(result, in: "sheet-log")
    edit(copy: false, cut: false)
    focus("sheet-list")
    edit(copy: false, cut: true, choose: "Cut")
    expect(result + " cut N", in: "sheet-log")
  }
}
