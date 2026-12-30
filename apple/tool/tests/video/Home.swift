import XCTest

final class Observe: XCTestCase {
  @MainActor func testHome() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "org.exact.film")
    let home = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    app.launch()
    func playing() {
      let count = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Ticks '"))
        .firstMatch
      XCTAssertTrue(count.waitForExistence(timeout: 15), app.debugDescription)
      let advances = NSPredicate(format: "label != %@", count.label)
      XCTAssertEqual(
        XCTWaiter.wait(
          for: [XCTNSPredicateExpectation(predicate: advances, object: count)], timeout: 10),
        .completed)
    }
    var events = "Events"
    func leave(floats: Bool, paused: Bool = false) {
      if !paused { playing() }
      XCUIDevice.shared.press(.home)
      XCTAssertTrue(
        home.icons["Film"].firstMatch.waitForExistence(timeout: 10), home.debugDescription)
      let window = home.windows["Picture in Picture"]
      if floats {
        XCTAssertTrue(window.waitForExistence(timeout: 10), home.debugDescription)
        window.buttons["Restore fullscreen"].tap()
        events += " enter leave"
      } else {
        XCTAssertFalse(window.exists)
        app.activate()
      }
      XCTAssertTrue(app.staticTexts[events].waitForExistence(timeout: 10), app.debugDescription)
    }
    leave(floats: false)
    app.buttons["Enable"].tap()
    playing()
    app.buttons["Pause film"].tap()
    leave(floats: false, paused: true)
    app.buttons["Pause film"].tap()
    app.buttons["Disable"].tap()
    leave(floats: false)
    app.buttons["Disable"].tap()
    leave(floats: true)
    playing()
    app.buttons["Controls"].tap()
    leave(floats: true)
    playing()
  }
}
