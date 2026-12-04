#if os(macOS)
import AppKit
#endif
import XCTest
@testable import ExactKit

/// LLP 1030.004 D1, D2: a link to one of the app's paths whose `target` is
/// `_blank` or a name goes to the host's window for it, read on every press
/// path; in place without one, as a host with no windows has it. A window
/// opened at a route is rooted there and its page reads its name.
final class NamedWindowsTests: XCTestCase {
    private final class Delegate: ExactSessionDelegate {
        var opened: [String] = []
        func exactSession(_ session: ExactSession, command name: String, args: [Any]) {
            if name == "openURL", let href = args.first as? String { opened.append(href) }
        }
    }

    private func boot(_ delegate: Delegate, window: (name: String, at: String)? = nil) throws -> ExactSession {
        let session = ExactApp.shared.makeSession(delegate: delegate, label: "named-windows")
        if let window { session.launchWindow(name: window.name, at: window.at, rooted: true) }
        XCTAssertNil(session.boot(plan: try fixturePlan("NAMED_WINDOWS"), size: CGSize(width: 390, height: 844)).error)
        return session
    }

    private func node(_ session: ExactSession, _ testId: String) throws -> NodeView {
        try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == testId }, testId)
    }

    private func routes(_ session: ExactSession) -> [String] {
        session.presenter.views.values.compactMap { $0.props["testId"] }.filter { $0.hasPrefix("route-") }.sorted()
    }

    /// LLP 1030.004 D3: the carrier sends a request to the window its label names, which is how a
    /// drive's `session <label>` reads a second window, and a label no window has is refused with
    /// the labels there are (expo/exact#2342).
    func testTheCarrierRoutesARequestByItsWindowsLabelAndNamesTheLabelsWhenNoneMatches() throws {
        let main = try boot(Delegate()), compose = try boot(Delegate(), window: (name: "compose", at: "/compose"))
        defer { main.destroy(); compose.destroy() }
        let pipe = Pipe(), saved = Agent.out, savedRoutes = Agent.routes
        Agent.out = pipe.fileHandleForWriting
        Agent.routes = [("main", main), ("compose", compose)]
        defer { Agent.out = saved; Agent.routes = savedRoutes }
        func ask(_ request: String) throws -> [String: Any] {
            let done = expectation(description: request)
            Agent.handle(request) { done.fulfill() }
            wait(for: [done], timeout: 5)
            let line = try XCTUnwrap(String(data: pipe.fileHandleForReading.availableData, encoding: .utf8)?.split(separator: "\n").last)
            return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any])
        }
        func location(_ reply: [String: Any]) -> String? { (reply["navigation"] as? [String: Any])?["url"] as? String }
        XCTAssertEqual(location(try ask(#"{"op":"state","session":"compose"}"#)), "/compose", "the labelled window's state")
        XCTAssertEqual(location(try ask(#"{"op":"state"}"#)), "/", "unlabelled, the first window's")
        let refused = try ask(#"{"op":"tree","session":"settings"}"#)
        XCTAssertEqual(refused["error"] as? String, "no session settings")
        XCTAssertEqual(refused["sessions"] as? [String], ["main", "compose"])
    }

    func testATargetOpensTheWindowItNamesOnEveryPressPath() throws {
        let delegate = Delegate()
        let session = try boot(delegate)
        defer { session.destroy() }
        var windows: [[String]] = []
        session.openWindow = { windows.append([$0, $1]); XCTAssertFalse($2) }
        func press(_ testId: String) throws {
            let link = try node(session, testId)
            XCTAssertTrue(link.activateLink(try XCTUnwrap(link.defaultLink)), testId)
        }
        try press("named")
        try press("blank")
        try press("odd")
        try press("button")
        let paragraph = try XCTUnwrap(session.presenter.views.values.first { $0.inlineText.contains { $0.props["testId"] == "inline" } })
        XCTAssertTrue(paragraph.activateInline(try XCTUnwrap(paragraph.inlineText.first { $0.props["testId"] == "inline" }).id))
        XCTAssertEqual(windows, [["/compose", "compose"], ["/compose", "_blank"], ["/compose", "_blank"], ["/settings", "settings"], ["/compose", "compose"]])
        XCTAssertEqual(routes(session), ["route-inbox"], "nothing navigated in place")
        XCTAssertEqual(try node(session, "name").props["text"], "main")

        // A keyword that is the window itself navigates in place.
        try press("top")
        XCTAssertEqual(routes(session), ["route-compose", "route-inbox"])
        XCTAssertEqual(windows.count, 5)
        // A fragment names the visit shown, and its target is read as any other's (LLP 1153 D5).
        try press("fragment")
        try press("fragment-button")
        XCTAssertTrue(paragraph.activateInline(try XCTUnwrap(paragraph.inlineText.first { $0.props["testId"] == "fragment-inline" }).id))
        XCTAssertEqual(Array(windows.dropFirst(5)), Array(repeating: ["/compose#keys", "other"], count: 3))
        XCTAssertEqual(session.location, "/compose")
        // A URL that is none of the app's paths leaves the app, whatever its target.
        XCTAssertTrue(session.follow("https://example.com/", target: "compose"))
        XCTAssertEqual(delegate.opened, ["https://example.com/"])
    }

    func testWithoutWindowsATargetNavigatesInPlace() throws {
        let delegate = Delegate()
        let session = try boot(delegate)
        defer { session.destroy() }
        let link = try node(session, "named")
        XCTAssertTrue(link.activateLink(try XCTUnwrap(link.defaultLink)))
        XCTAssertEqual(routes(session), ["route-compose", "route-inbox"])
        let fragment = try node(session, "fragment")
        XCTAssertTrue(fragment.activateLink(try XCTUnwrap(fragment.defaultLink)))
        XCTAssertEqual(session.location, "/compose#keys")
        XCTAssertEqual(delegate.opened, [], "a fragment is the app's own location")
    }

    func testPanelLinkRequestsItsOwnRouteAndNamesARefusalWithoutAPresenter() throws {
        let session = try boot(Delegate())
        defer { session.destroy() }
        let link = try node(session, "hud")
        var requests: [[String]] = []
        session.openPanel = { requests.append([$0, $1]) }
        #if os(iOS)
        XCTAssertFalse(link.activateKey(" "))
        XCTAssertTrue(link.activateKey("Enter"))
        #else
        session.presenter.press(link.id)
        #endif
        XCTAssertEqual(requests, [["/compose", "shortcuts"]])
        for name in ["main", "_self", "_blank", "window-32", ""] {
            session.presentRoutePanel(["/compose", name])
        }
        session.presentRoutePanel(["/missing", "shortcuts"])
        XCTAssertEqual(requests.count, 1)
        session.openPanel = nil
        session.presenter.press(link.id)
        XCTAssertTrue(session.agent(#"{"op":"logs"}"#).contains("panel unsupported"))
        XCTAssertEqual(routes(session), ["route-inbox"])
    }

    func testAWindowOpenedAtARouteIsRootedThereAndNamed() throws {
        let session = try boot(Delegate(), window: ("compose", "/compose"))
        defer { session.destroy() }
        XCTAssertEqual(routes(session), ["route-compose"], "the route alone, no ancestor beneath it")
        XCTAssertEqual(try node(session, "name").props["text"], "compose")
        XCTAssertTrue(session.shows("/compose"))
        XCTAssertTrue(session.reroot("/settings"))
        XCTAssertEqual(routes(session), ["route-settings"])
        XCTAssertFalse(session.shows("/compose"))
    }

    #if os(macOS)
    @MainActor
    func testHUDShowsTheRouteAboveItsMaterialAndTakesOnlyItsOwnEscape() throws {
        let session = try boot(Delegate(), window: ("shortcuts", "/compose"))
        defer { session.destroy() }
        let rect = NSRect(x: 0, y: 0, width: 390, height: 270)
        let panel = RoutePanel(contentRect: rect, behind: true)
        let view = ExactView(session: session)
        panel.contentView = view
        XCTAssertEqual(panel.level, .agentBehind)
        XCTAssertTrue(panel.requestedFloating)
        XCTAssertTrue(panel.styleMask.isSuperset(of: [.nonactivatingPanel, .hudWindow]))
        XCTAssertTrue(panel.collectionBehavior.isSuperset(of: [.canJoinAllSpaces, .fullScreenAuxiliary, .canJoinAllApplications]))
        XCTAssertTrue(panel.isExcludedFromWindowsMenu)
        XCTAssertEqual(panel.tabbingMode, .disallowed)
        XCTAssertFalse(panel.canBecomeMain)
        XCTAssertFalse(panel.hidesOnDeactivate)
        XCTAssertTrue(panel.becomesKeyOnlyIfNeeded)
        let root = try node(session, "route-compose")
        XCTAssertTrue(root.standsOnPanelGround)
        XCTAssertNil(root.layer?.backgroundColor.flatMap { $0.alpha > 0 ? $0 : nil })
        root.layoutResize = CGSize(width: 18, height: 12)
        root.applySurface()
        let surface = try XCTUnwrap(root.surface)
        XCTAssertNil(surface.backgroundColor.flatMap { $0.alpha > 0 ? $0 : nil })
        root.layoutResize = .zero
        root.applySurface()
        XCTAssertTrue(view.subviews.first is NSVisualEffectView)
        XCTAssertEqual((view.subviews.first as? NSVisualEffectView)?.material, .hudWindow)
        XCTAssertFalse(session.presenter.viewport.drawsBackground)
        panel.orderFront(nil)
        let escape = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                                    windowNumber: panel.windowNumber, context: nil, characters: "\u{1b}",
                                                    charactersIgnoringModifiers: "\u{1b}", isARepeat: false, keyCode: 53))
        final class CloseDelegate: NSObject, NSWindowDelegate {
            var attempts = 0
            func windowShouldClose(_ sender: NSWindow) -> Bool { attempts += 1; return attempts > 1 }
        }
        let delegate = CloseDelegate()
        panel.delegate = delegate
        panel.sendEvent(escape)
        XCTAssertEqual(delegate.attempts, 1)
        XCTAssertTrue(panel.isVisible)
        panel.sendEvent(escape)
        XCTAssertFalse(panel.isVisible)
    }

    @MainActor
    func testDriverEditsAPanelFieldWithoutTakingTheKeyboard() throws {
        let session = try boot(Delegate(), window: ("shortcuts", "/compose"))
        let panel = RoutePanel(contentRect: NSRect(x: 10, y: 10, width: 390, height: 270), behind: true)
        panel.contentView = ExactView(session: session)
        panel.orderFront(nil)
        defer { panel.close(); session.destroy() }
        let field = try node(session, "filter")
        let result = Agent(session: session).type(["id": Int(field.id), "text": "driver text"])
        XCTAssertEqual(result["value"] as? String, "driver text")
        XCTAssertEqual(field.field?.stringValue, "driver text")
        XCTAssertFalse(panel.canBecomeKey)
        XCTAssertFalse(panel.isKeyWindow)
    }

    @MainActor
    func testLiveFramesLeavesACoveredPanelAtTheDrivenLevel() throws {
        // `liveFrames` refuses a session that has no sampler before it looks at its window. One the agent launched
        // under its clock has a sampler from boot (LLP 1079 D3).
        sampleFramesFromBoot()
        let session = try boot(Delegate(), window: ("shortcuts", "/compose"))
        XCTAssertNotNil(session.sampler, "the session samples from boot")
        let panel = RoutePanel(contentRect: NSRect(x: 10, y: 10, width: 390, height: 270), behind: true)
        panel.contentView = ExactView(session: session)
        panel.orderFront(nil)
        let cover = NSWindow(contentRect: panel.frame, styleMask: [], backing: .buffered, defer: false)
        cover.isReleasedWhenClosed = false
        cover.level = .agentBehind
        cover.order(.above, relativeTo: panel.windowNumber)
        defer { cover.close(); panel.close(); session.destroy() }
        waitFor("the HUD is covered") { !panel.screenOcclusionState.contains(.visible) }
        var reply: [String: Any]?
        Agent(session: session).liveFrames(["live": 100]) { reply = $0 }
        XCTAssertEqual(panel.level, .agentBehind)
        XCTAssertEqual(reply?["reason"] as? String, "panel is covered")
    }

    func testReturnOpensAFocusedPanelLink() throws {
        let session = try boot(Delegate())
        defer { session.destroy() }
        var opened: [String] = []
        session.openPanel = { opened = [$0, $1] }
        let key = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                                windowNumber: 0, context: nil, characters: "\r",
                                                charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36))
        let opener = try node(session, "hud")
        XCTAssertEqual(opener.accessibilityURL()?.relativeString, "/compose")
        opener.keyDown(with: key)
        XCTAssertEqual(opened, ["/compose", "shortcuts"])
    }

    /// D1: a click on a link in a paragraph's text reads its `target`, whether a run of the text
    /// or the text itself has the link, and resolves a fragment at the visit shown. A link that is
    /// inert, or pressed on an inert run, is not followed, and a Markdown link has no `target`.
    @MainActor
    func testAClickOnALinkInTextOpensTheWindowItsTargetNames() throws {
        let session = try boot(Delegate())
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 390, height: 844), styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = session.presenter.root
        defer { window.close(); session.destroy() }
        var windows: [[String]] = []
        session.openWindow = { location, target, _ in windows.append([location, target]) }
        XCTAssertTrue(session.navigate("/keys"))
        func click(_ text: NodeView, at local: NSPoint) throws {
            let point = text.convert(local, to: nil)
            func mouse(_ type: NSEvent.EventType) throws -> NSEvent {
                try XCTUnwrap(NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                                 windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1))
            }
            text.mouseDown(with: try mouse(.leftMouseDown))
            text.mouseUp(with: try mouse(.leftMouseUp))
        }
        let paragraph = try XCTUnwrap(session.presenter.views.values.first { $0.inlineText.contains { $0.props["testId"] == "inline" } })
        for testId in ["inline", "fragment-inline", "inert-inline", "inert-in-link"] {
            let box = try XCTUnwrap(paragraph.inlineBounds(try XCTUnwrap(paragraph.inlineText.first { $0.props["testId"] == testId })), testId)
            try click(paragraph, at: NSPoint(x: box.midX, y: box.midY))
        }
        let own = try node(session, "fragment-text")
        try click(own, at: NSPoint(x: 4, y: own.bounds.midY))
        XCTAssertEqual(windows, [["/compose", "compose"], ["/keys#keys", "other"], ["/keys#keys", "other"]])
        XCTAssertEqual(session.location, "/keys", "nothing navigated in place")
        try click(try node(session, "markdown"), at: NSPoint(x: 4, y: own.bounds.midY))
        XCTAssertEqual(windows.count, 3, "the text's `target` is not its Markdown link's")
        XCTAssertEqual(session.location, "/compose")
    }

    /// D3: a named window reopens at the frame it was closed with. Its session's end takes the
    /// route's toolbar out of the window, and under `window-controls-overlay` the app's window
    /// then takes an empty toolbar and full-size content (`DocumentWindow.coverChrome`), which
    /// `restyled` does here. Each changes the frame AppKit would save.
    @MainActor
    func testANamedWindowWithAToolbarReopensAtTheFrameItWasClosedWith() throws {
        let rect = NSRect(x: 0, y: 0, width: 480, height: 270)
        let document = { ExactDocumentWindow(contentRect: rect, styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false) as NSWindow }
        let kinds: [(name: String, restyled: Bool, make: () -> NSWindow)] = [
            ("window", false, document), ("window under window-controls-overlay", true, document),
            ("panel", false, { RoutePanel(contentRect: rect, behind: true) }),
        ]
        for kind in kinds {
            let name = "exact-named-window-" + UUID().uuidString
            defer { NSWindow.removeFrame(usingName: name) }
            var left: NSRect?
            for round in 0...3 {
                let session = try boot(Delegate(), window: ("other", "/keys"))
                let window = kind.make()
                window.isReleasedWhenClosed = false
                let view = ExactView(session: session)
                window.contentView = view
                XCTAssertTrue(view.attachWindowToolbar(to: window))
                XCTAssertTrue(view.hasWindowToolbar, "the route's header is the window's toolbar")
                if kind.restyled {
                    view.onViewportFit = { [unowned window, unowned view] in
                        guard !view.hasWindowToolbar, window.toolbar == nil else { return }
                        window.toolbar = NSToolbar(identifier: "overlay")
                        window.toolbarStyle = .unified
                        window.styleMask.insert(.fullSizeContentView)
                    }
                }
                if let left {
                    XCTAssertTrue(window.setFrameUsingName(name))
                    XCTAssertEqual(window.frame, left, "\(kind.name) reopened \(round)")
                } else {
                    window.setFrameOrigin(NSPoint(x: 200, y: 300))
                }
                XCTAssertTrue(window.setFrameAutosaveName(name))
                left = window.frame
                window.close()
                XCTAssertEqual(window.frameAutosaveName, "", "closed, it no longer holds the name its next opening takes")
                session.destroy()
                XCTAssertFalse(view.hasWindowToolbar, "the session's end took its toolbar out")
                XCTAssertEqual(window.styleMask.contains(.fullSizeContentView), kind.restyled)
            }
        }
    }

    /// D5: Settings…, a `Meta+,` link with no `target`, asks for the window
    /// named `settings` as it stands; pressed as a link where the host opens
    /// no windows.
    @MainActor
    func testSettingsOpensTheSettingsWindow() throws {
        let session = try boot(Delegate())
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 390, height: 844), styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = session.presenter.root
        defer { window.close(); session.destroy() }
        let bar = DevMenu.makeMenu(shortcuts: session.presenter.shortcuts, documents: false, develop: false)
        let app = try XCTUnwrap(bar.items.first?.submenu)
        session.presenter.shortcuts.sync()
        let settings = try XCTUnwrap(app.items.first { $0.title == "Settings…" }, "\(app.items.map(\.title))")
        var windows: [[String]] = []
        session.openWindow = { windows.append([$0, $1, "\($2)"]) }
        app.performActionForItem(at: app.index(of: settings))
        XCTAssertEqual(windows, [["/settings", "settings", "true"]])
        XCTAssertEqual(routes(session), ["route-inbox"])
        session.openWindow = nil
        app.performActionForItem(at: app.index(of: settings))
        XCTAssertEqual(routes(session), ["route-settings"])
    }
    #endif
}
