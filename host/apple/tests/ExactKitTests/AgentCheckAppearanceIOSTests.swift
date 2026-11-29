#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit

/// `check` under dark mode on UIKit (LLP 1116.003 D8): running colour
/// transitions show their dark targets without moving the clock, off-window
/// cached paragraph specs refresh when joining a dark window, and presented
/// sheets receive scene appearance updates.
final class AgentCheckAppearanceIOSTests: XCTestCase {
    private var window: UIWindow?
    private var session: ExactSession?

    override func tearDown() {
        window?.rootViewController?.dismiss(animated: false)
        session?.destroy()
        session = nil
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    private func item(in reply: [String: Any], testId: String, views: [UInt32: NodeView]) -> [String: Any]? {
        guard let id = views.values.first(where: { $0.props["testId"] == testId })?.id,
              let items = reply["items"] as? [[String: Any]] else { return nil }
        return items.first { $0["id"] as? Int == Int(id) }
    }

    func testCheckDarkReadsDarkSideOfTransitioningDynamicColors() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "prefer dark changes the window scene's trait overrides") }
        defer { scene.traitOverrides.remove(UITraitUserInterfaceStyle.self) }
        let session = ExactApp.shared.makeSession(label: "check-dark-transition")
        self.session = session
        let window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 844)
        let host = ExactView(session: session)
        let root = UIViewController()
        root.view.frame = window.bounds
        host.frame = root.view.bounds
        host.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        root.view.addSubview(host)
        window.rootViewController = root
        window.makeKeyAndVisible()
        self.window = window

        XCTAssertNil(session.boot(plan: try fixturePlan("CHECK_DARK_TRANSITION"), size: window.bounds.size).error)
        session.clock = 0
        let agent = session.agentInstance
        _ = agent.prefer(["media": ["prefers-color-scheme": "light"]])
        window.layoutIfNeeded()

        let lightReply = agent.check([:])
        XCTAssertEqual(lightReply["scheme"] as? String, "light")
        let pairLight = try XCTUnwrap(item(in: lightReply, testId: "pair", views: session.presenter.views)?["fg"] as? [Double])
        XCTAssertEqual(Array(pairLight.prefix(3)), [28, 28, 30])

        // Switching to dark starts 0.2 s colour transitions held at t = 0 on the frozen clock.
        _ = agent.prefer(["media": ["prefers-color-scheme": "dark"]])
        // An ordinary screenshot outside `check` must NOT acquire `pictureHold` or snap mid-transition state.
        let ordinaryPath = FileManager.default.temporaryDirectory.appendingPathComponent("ordinary-\(UUID().uuidString).png").path
        defer { try? FileManager.default.removeItem(atPath: ordinaryPath) }
        let ordinaryShot = agent.screenshot(["path": ordinaryPath])
        XCTAssertNil(ordinaryShot["error"], "\(ordinaryShot)")
        XCTAssertFalse(agent.pictureHeld, "ordinary screenshot must not acquire pictureHold")

        let darkReply = agent.check(["capture": true])
        defer { _ = agent.check(["release": true]) }
        XCTAssertEqual(darkReply["scheme"] as? String, "dark")
        XCTAssertEqual(session.clock, 0, "check must not advance the agent clock")
        XCTAssertTrue(agent.pictureHeld)

        let views = session.presenter.views
        let pairDark = try XCTUnwrap(item(in: darkReply, testId: "pair", views: views))
        let dynamicDark = try XCTUnwrap(item(in: darkReply, testId: "dynamic", views: views))
        let labelDark = try XCTUnwrap(item(in: darkReply, testId: "label", views: views))
        let secondaryDark = try XCTUnwrap(item(in: darkReply, testId: "secondary", views: views))
        let inheritedDark = try XCTUnwrap(item(in: darkReply, testId: "inherited", views: views))
        let inlineDark = try XCTUnwrap(item(in: darkReply, testId: "inline-span", views: views))
        let pillDark = try XCTUnwrap(item(in: darkReply, testId: "inline-pill", views: views))
        let clampedDark = try XCTUnwrap(item(in: darkReply, testId: "clamped-runs", views: views))
        XCTAssertEqual((pairDark["fg"] as? [Double]).map { Array($0.prefix(3)) }, [242, 242, 247], "\(pairDark)")
        XCTAssertEqual((dynamicDark["fg"] as? [Double]).map { Array($0.prefix(3)) }, [242, 242, 247], "\(dynamicDark)")
        XCTAssertEqual((labelDark["fg"] as? [Double]).map { Array($0.prefix(3)) }, [255, 255, 255], "\(labelDark)")
        XCTAssertEqual(labelDark["fgRole"] as? String, "-apple-system-label", "\(labelDark)")
        XCTAssertEqual((secondaryDark["fg"] as? [Double]).map { Array($0.prefix(3)) }, [235, 235, 245], "\(secondaryDark)")
        XCTAssertEqual(secondaryDark["fgRole"] as? String, "-apple-system-secondary-label", "\(secondaryDark)")
        XCTAssertEqual((inheritedDark["fg"] as? [Double]).map { Array($0.prefix(3)) }, [242, 242, 247], "\(inheritedDark)")
        let fgRuns = try XCTUnwrap(inlineDark["fgRuns"] as? [[String: Any]], "\(inlineDark)")
        let dimRun = try XCTUnwrap(fgRuns.first { $0["text"] as? String == "DimDark" }, "\(fgRuns)")
        XCTAssertEqual((dimRun["fg"] as? [Double]).map { Array($0.prefix(3)) }, [16, 16, 18], "\(dimRun)")
        XCTAssertEqual(dimRun["fixed"] as? Bool, true, "\(dimRun)")
        let pillRuns = try XCTUnwrap(pillDark["fgRuns"] as? [[String: Any]], "\(pillDark)")
        let pillRun = try XCTUnwrap(pillRuns.first { $0["text"] as? String == "WhitePill" }, "\(pillRuns)")
        XCTAssertEqual((pillRun["bg"] as? [Double]).map { Array($0.prefix(3)) }, [255, 255, 255], "\(pillRun)")
        let clampedRuns = (clampedDark["fgRuns"] as? [[String: Any]]) ?? []
        XCTAssertFalse(clampedRuns.contains { ($0["text"] as? String)?.contains("TruncatedHiddenRun") == true },
                       "truncated run must not be judged: \(clampedDark)")

        // Exercise full check(capture: true) -> screenshot(checkCapture: true) -> pixel check -> background notification release.
        let checkShotPath = FileManager.default.temporaryDirectory.appendingPathComponent("check-\(UUID().uuidString).png").path
        defer { try? FileManager.default.removeItem(atPath: checkShotPath) }
        let checkShot = agent.screenshot(["path": checkShotPath, "checkCapture": true])
        XCTAssertNil(checkShot["error"], "\(checkShot)")
        let image = try XCTUnwrap(UIImage(contentsOfFile: checkShotPath)?.cgImage)
        var rgba = [UInt8](repeating: 0, count: image.width * image.height * 4)
        let ctx = try XCTUnwrap(CGContext(
            data: &rgba, width: image.width, height: image.height,
            bitsPerComponent: 8, bytesPerRow: image.width * 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ))
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        var darkPixels = 0, brightPixels = 0
        for off in stride(from: 0, to: rgba.count, by: 4) {
            if rgba[off] < 15 && rgba[off + 1] < 15 && rgba[off + 2] < 15 { darkPixels += 1 }
            if rgba[off] > 200 && rgba[off + 1] > 200 && rgba[off + 2] > 200 { brightPixels += 1 }
        }
        XCTAssertGreaterThan(darkPixels, 1000, "dark check capture must actually render the dark background")
        XCTAssertGreaterThan(brightPixels, 50, "dark check capture must actually render light text pixels")

        // Real background notification releases the check preparation and pictureHold so a dropped driver release
        // cannot strand it, and a subsequent `checkCapture: true` screenshot/probe reports `stale: true`.
        Agent.watchForeground()
        NotificationCenter.default.post(name: UIApplication.didEnterBackgroundNotification, object: nil)
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        XCTAssertFalse(agent.pictureHeld)
        let staleShot = agent.screenshot(["path": checkShotPath, "checkCapture": true])
        XCTAssertEqual(staleShot["stale"] as? Bool, true, "\(staleShot)")
        let staleProbe = agent.screenshot(["probe": true, "checkCapture": true])
        XCTAssertEqual(staleProbe["stale"] as? Bool, true, "\(staleProbe)")
        XCTAssertEqual(staleProbe["front"] as? Bool, false, "\(staleProbe)")

        // Malformed inspection JSON must never bypass the `pictureHold` guard.
        let malformed = session.agent("{\"op\":\"pictureHold\",\"held\":true")
        XCTAssertTrue(malformed.contains("error"), "\(malformed)")
        XCTAssertFalse(agent.pictureHeld)

        // Releasing and restoring light cancels the frame-0 transition cleanly.
        _ = agent.check(["release": true])
        _ = agent.prefer(["media": ["prefers-color-scheme": "light"]])
        let restored = agent.check([:])
        XCTAssertEqual(restored["scheme"] as? String, "light")
        let pairRestored = try XCTUnwrap(item(in: restored, testId: "pair", views: views)?["fg"] as? [Double])
        XCTAssertEqual(Array(pairRestored.prefix(3)), [28, 28, 30])
        XCTAssertEqual(session.clock, 0)
    }

    func testOffWindowCachedParagraphSpecRefreshesWhenJoiningDarkWindow() throws {
        let session = ExactApp.shared.makeSession(label: "off-window-text-spec")
        self.session = session
        let p = session.presenter
        let pair: [[Double]] = [[28, 28, 30, 255], [242, 242, 247, 255]]
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "create", "id": 2, "kind": "text", "props": ["text": "Pair"], "style": ["text_color": pair, "font_size": 14]],
            ["op": "children", "id": 1, "ids": [2]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 300.0, "h": 100.0],
            ["op": "frame", "id": 2, "x": 0.0, "y": 0.0, "w": 200.0, "h": 24.0],
        ]))
        let text = try XCTUnwrap(p.views[2])
        // Read off-window first: UIKit's default traits are light, caching the light spec.
        XCTAssertEqual(Array(text.paragraphSpec().color.prefix(3)), [28, 28, 30])

        // Mount into a dark window: `traitCollectionDidChange` receives `previous == nil`.
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 300, height: 100))
        window.overrideUserInterfaceStyle = .dark
        p.viewport.frame = window.bounds
        window.addSubview(p.viewport)
        window.makeKeyAndVisible()
        self.window = window
        window.updateTraitsIfNeeded()
        text.updateTraitsIfNeeded()
        XCTAssertTrue(text.drawsDark)
        XCTAssertEqual(Array(text.paragraphSpec().color.prefix(3)), [242, 242, 247])
    }

    func testCheckDarkReadsDarkSideInsidePresentedSheet() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "prefer dark changes the window scene's trait overrides") }
        defer { scene.traitOverrides.remove(UITraitUserInterfaceStyle.self) }
        let session = ExactApp.shared.makeSession(label: "check-dark-sheet")
        self.session = session
        let p = session.presenter
        let window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 844)
        let root = UIViewController()
        window.rootViewController = root
        window.makeKeyAndVisible()
        self.window = window
        p.viewport.frame = window.bounds
        root.view.addSubview(p.viewport)

        let pair: [[Double]] = [[28, 28, 30, 255], [242, 242, 247, 255]]
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "create", "id": 2, "kind": "text", "props": ["text": "SheetText", "testId": "sheet-text"], "style": ["text_color": pair, "font_size": 14]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 390.0, "h": 844.0],
            ["op": "frame", "id": 2, "x": 16.0, "y": 100.0, "w": 300.0, "h": 24.0],
        ]))
        let sheetNode = try XCTUnwrap(p.views[2])
        let agent = Agent(session: session)
        _ = agent.prefer(["media": ["prefers-color-scheme": "light"]])
        let sheetVC = UIViewController()
        sheetVC.view.addSubview(sheetNode)
        let shown = expectation(description: "sheet presented")
        root.present(sheetVC, animated: false) { shown.fulfill() }
        wait(for: [shown], timeout: 5)
        _ = agent.check([:])

        _ = agent.prefer(["media": ["prefers-color-scheme": "dark"]])
        let reply = agent.check([:])
        let observed = try XCTUnwrap(item(in: reply, testId: "sheet-text", views: p.views))
        XCTAssertEqual((observed["fg"] as? [Double]).map { Array($0.prefix(3)) }, [242, 242, 247], "\(observed)")
    }
}
#endif
