import XCTest
@testable import ExactKit
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// The person's acts and the budget of geometry corrections (LLP 1123 D6, `PersonActs.swift`). The fixture's box is
/// one point wider than its own fact reads, so each delivery corrects it again until the budget is spent; only an act
/// the host marks renews it.
final class PersonActTests: XCTestCase {
    /// Under the marked budget a press no act carries, a script's, leaves the spent budget spent, and the same press as
    /// the person's act renews it once.
    func testOnlyThePersonsActRenewsTheBudget() throws {
        try withFixture(marked: true) { session, settled, tap in
            let held = settled()
            session.presenter.press(tap)
            XCTAssertEqual(settled(), held, "an unmarked press renews nothing")
            session.personAct { session.presenter.press(tap) }
            let renewed = settled()
            XCTAssertGreaterThan(renewed, held, "the act renews the budget")
            session.presenter.press(tap)
            XCTAssertEqual(settled(), renewed)
        }
    }

    /// Without the mode the host marks nothing and each press starts a chain of its own, as before the budget.
    func testUnmarkedSessionsKeepTheChain() throws {
        try withFixture(marked: false) { session, settled, tap in
            let held = settled()
            session.presenter.press(tap)
            XCTAssertGreaterThan(settled(), held)
        }
    }

    /// Work an act carries (`CarriedAct`) holds the act open until it has run, or until nothing holds it any more
    /// unrun; either way the act renews once.
    func testACarriedActEndsWhetherItsWorkRunsOrIsDropped() throws {
        try withFixture(marked: true) { session, settled, _ in
            let held = settled()
            var carried: CarriedAct? = session.personAct { CarriedAct(in: session) }
            XCTAssertEqual(settled(), held, "the act waits for its carried work")
            carried?.run {}
            let ran = settled()
            XCTAssertGreaterThan(ran, held, "it ends once the work has run")
            carried = session.personAct { CarriedAct(in: session) }
            XCTAssertEqual(settled(), ran, "the act waits for its carried work")
            carried = nil
            XCTAssertGreaterThan(settled(), ran, "it ends once nothing holds the work")
        }
    }
}

extension XCTestCase {
    /// The fixture booted in a window under the budget (`marked`) or not, with what settles its box's width and the
    /// tap button's id.
    func withFixture(marked: Bool, _ body: (ExactSession, () -> Double, UInt32) throws -> Void) throws {
        let plan = try Data(contentsOf: URL(fileURLWithPath: try XCTUnwrap(ProcessInfo.processInfo.environment["EXACT_GEOMETRY_ACTS_PLAN"])))
        #if os(macOS)
        _ = NSApplication.shared
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 400), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        #else
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 400, height: 400))
        defer { window.isHidden = true }
        #endif
        let session = ExactApp.shared.makeSession(label: "person-acts")
        defer { session.destroy() }
        #if os(macOS)
        window.contentView = session.presenter.viewport
        #else
        session.presenter.viewport.frame = window.bounds
        window.addSubview(session.presenter.viewport)
        window.makeKeyAndVisible()
        #endif
        session.runtime.setLaunchModes(flatNodes: false, ownerLayout: false, markInputs: marked)
        XCTAssertNil(session.boot(plan: plan, size: CGSize(width: 400, height: 400)).error)
        func node(_ id: String) -> NodeView? { session.presenter.views.values.first { $0.props["testId"] == id } }
        // The box's width once the corrections stop: the same for half a second
        func settled() -> Double {
            var last = node("w")?.props["text"], since = Date()
            let end = Date().addingTimeInterval(10)
            while Date() < end, Date().timeIntervalSince(since) < 0.5 {
                RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
                let now = node("w")?.props["text"]
                if now != last { (last, since) = (now, Date()) }
            }
            return Double(last ?? "") ?? -1
        }
        try body(session, settled, try XCTUnwrap(node("tap")?.id))
    }
}

#if os(iOS)
/// The person's acts UIKit makes without a touch in the session's view (LLP 1123 D6): an edit, where the on-screen
/// keyboard inserts its text (`UIKeyInput`) or UIKit asks its text-change delegate (an autocorrection, dictation),
/// and VoiceOver's activation.
final class PersonActSourcesIOSTests: XCTestCase {
    func testAKeyboardsInsertionRenewsTheBudget() throws {
        try withFixture(marked: true) { session, settled, _ in
            let held = settled()
            let field = try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == "field" }?.selectionField)
            XCTAssertTrue(field.becomeFirstResponder())
            field.insertText("a")
            XCTAssertGreaterThan(settled(), held)
        }
    }

    /// UIKit's order for a replacement it asks the delegate about: the question, the change, then `editingChanged`.
    func testAnEditTheDelegateIsAskedForRenewsTheBudget() throws {
        try withFixture(marked: true) { session, settled, _ in
            let held = settled()
            let field = try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == "field" }?.selectionField)
            XCTAssertTrue(field.becomeFirstResponder())
            let asks = try XCTUnwrap(field.delegate?.textField?(field, shouldChangeCharactersIn: NSRange(location: 0, length: 0), replacementString: "b"))
            XCTAssertTrue(asks)
            field.text = "b"
            field.sendActions(for: .editingChanged)
            XCTAssertGreaterThan(settled(), held)
        }
    }

    func testVoiceOversActivationRenewsTheBudget() throws {
        try withFixture(marked: true) { session, settled, tap in
            let held = settled()
            XCTAssertTrue(try XCTUnwrap(session.presenter.views[tap]).accessibilityActivate())
            XCTAssertGreaterThan(settled(), held)
        }
    }
}

/// The window's dispatch of a real touch is the person's act (`WindowActs`): a tap on a button and a tap on nothing in
/// the session's view each renew the budget once.
final class PersonActTouchIOSTests: XCTestCase {
    func testARealTapInTheSessionsViewRenewsTheBudget() throws {
        guard ProcessInfo.processInfo.environment["EXACT_TOUCH_PORT"] != nil else {
            throw missing("touch", "the window dispatches a real touch")
        }
        let plan = try Data(contentsOf: URL(fileURLWithPath: try XCTUnwrap(ProcessInfo.processInfo.environment["EXACT_GEOMETRY_ACTS_PLAN"])))
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let window = ExactWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 400, height: 600)
        let host = UIViewController()
        window.rootViewController = host
        window.makeKeyAndVisible()
        defer { window.isHidden = true }
        let session = ExactApp.shared.makeSession(label: "person-acts-touch")
        defer { session.destroy() }
        let view = ExactView(session: session)
        host.view.addSubview(view)
        view.frame = host.view.bounds
        session.runtime.setLaunchModes(flatNodes: false, ownerLayout: false, markInputs: true)
        XCTAssertNil(session.boot(plan: plan, size: window.bounds.size).error)
        view.layoutIfNeeded()
        func node(_ id: String) -> NodeView? { session.presenter.views.values.first { $0.props["testId"] == id } }
        func settled() -> Double {
            var last = node("w")?.props["text"], since = Date()
            let end = Date().addingTimeInterval(10)
            while Date() < end, Date().timeIntervalSince(since) < 0.5 {
                RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
                let now = node("w")?.props["text"]
                if now != last { (last, since) = (now, Date()) }
            }
            return Double(last ?? "") ?? -1
        }
        let touch = try TouchRunner(self)
        defer { touch.connection.cancel() }
        func tap(_ point: CGPoint) throws {
            var request = try TouchRunner.aim(window.convert(point, to: scene.coordinateSpace), in: window)
            request["op"] = "tap"
            XCTAssertEqual(try touch.ask(request)["done"] as? Bool, true)
        }
        let held = settled()
        let button = try XCTUnwrap(node("tap"))
        try tap(button.convert(CGPoint(x: button.bounds.midX, y: button.bounds.midY), to: window))
        let pressed = settled()
        XCTAssertGreaterThan(pressed, held, "a tap on the button renews the budget")
        XCTAssertEqual(node("taps")?.props["text"], "1")
        // Below the column, in the session's view, where nothing hears it
        try tap(view.convert(CGPoint(x: view.bounds.midX, y: view.bounds.maxY - 40), to: window))
        XCTAssertGreaterThan(settled(), pressed, "a tap on nothing renews it too")
    }
}
#endif

#if os(iOS)
/// A native change the person makes is their act, which ends once the sample it brings is told (LLP 1123 D6,
/// `ExactSession.nativeChange`): a rotation or a resize of the scene, and the scene becoming active, which brings none.
final class PersonActNativeIOSTests: XCTestCase {
    func testASceneResizeRenewsTheBudget() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "a scene's change finds the sessions its windows show") }
        try inScene { session, scene, settled in
            let held = settled()
            XCTAssertEqual(held, 8, "the boot's budget is spent at the bound")
            ExactApp.shared.sceneGeometryChanged(scene, from: .zero, scene.effectiveGeometry.interfaceOrientation)
            XCTAssertGreaterThan(settled(), held)
        }
    }

    func testTheSceneBecomingActiveRenewsTheBudget() throws {
        guard hostedWindowScene() != nil else { throw missing("scene", "the session's window is in the test host's scene") }
        try inScene { session, _, settled in
            let held = settled()
            XCTAssertEqual(held, 8, "the boot's budget is spent at the bound")
            session.becameActive()
            XCTAssertGreaterThan(settled(), held)
        }
    }

    /// The fixture under the budget in a window of the test host's scene, where a scene's change finds its sessions.
    private func inScene(_ body: (ExactSession, UIWindowScene, () -> Double) throws -> Void) throws {
        let plan = try Data(contentsOf: URL(fileURLWithPath: try XCTUnwrap(ProcessInfo.processInfo.environment["EXACT_GEOMETRY_ACTS_PLAN"])))
        let scene = try XCTUnwrap(hostedWindowScene())
        let window = ExactWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 400, height: 600)
        let host = UIViewController()
        window.rootViewController = host
        window.makeKeyAndVisible()
        defer { window.isHidden = true }
        let session = ExactApp.shared.makeSession(label: "person-acts-native")
        defer { session.destroy() }
        let view = ExactView(session: session)
        host.view.addSubview(view)
        view.frame = host.view.bounds
        session.runtime.setLaunchModes(flatNodes: false, ownerLayout: false, markInputs: true)
        XCTAssertNil(session.boot(plan: plan, size: window.bounds.size).error)
        view.layoutIfNeeded()
        func settled() -> Double {
            let node = { session.presenter.views.values.first { $0.props["testId"] == "w" } }
            var last = node()?.props["text"], since = Date()
            let end = Date().addingTimeInterval(10)
            while Date() < end, Date().timeIntervalSince(since) < 0.5 {
                RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
                let now = node()?.props["text"]
                if now != last { (last, since) = (now, Date()) }
            }
            return Double(last ?? "") ?? -1
        }
        try body(session, scene, settled)
    }
}
#endif

#if os(iOS)
/// A session keeps the budget where its window marks the person's acts (LLP 1123 D6): an `ExactWindow`'s, and not an
/// embedder's own window, as the view sets it as it boots the session.
final class PersonActWindowIOSTests: XCTestCase {
    func testOnlyAnExactWindowsSessionKeepsTheBudget() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the session's window is in the test host's scene") }
        for (window, marks) in [(ExactWindow(windowScene: scene) as UIWindow, true), (UIWindow(windowScene: scene), false)] {
            window.frame = CGRect(x: 0, y: 0, width: 400, height: 600)
            let host = UIViewController()
            window.rootViewController = host
            window.makeKeyAndVisible()
            let session = ExactApp.shared.makeSession(label: "person-acts-window")
            let view = ExactView(session: session)
            host.view.addSubview(view)
            view.frame = host.view.bounds
            view.layoutIfNeeded()
            XCTAssertEqual(session.runtime.launchModes & 4 != 0, marks, "\(type(of: window))")
            session.destroy()
            window.isHidden = true
        }
    }
}
#endif
