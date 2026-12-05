#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNativeViews

private nonisolated(unsafe) var recordedAppHatchEvents: [(event: UInt32, json: String)] = []
private let testAppHatchCallback: HatchAppFn = { _, event, _, bytes, len in
    let json = bytes.map { String(decoding: UnsafeBufferPointer(start: $0, count: Int(len)), as: UTF8.self) } ?? ""
    recordedAppHatchEvents.append((event, json))
}

/// ENG-29714: entering the background on UIKit must synchronously commit the
/// hidden page state, land zero-wait `change` reactions even with active frame
/// tasks or a frozen agent clock, bypass `tellPageSoon` deferral during data
/// preparation, and deliver app scope hatch updates before the lifecycle
/// callback returns so the app-switcher snapshot captures any privacy cover.
final class BackgroundSnapshotIOSTests: XCTestCase {
    override func setUp() {
        AppBackground.invalidate()
        NotificationCenter.default.post(name: UIApplication.willEnterForegroundNotification, object: nil)
        recordedAppHatchEvents = []
    }

    override func tearDown() {
        NotificationCenter.default.post(name: UIApplication.willEnterForegroundNotification, object: nil)
        AppBackground.invalidate()
        recordedAppHatchEvents = []
    }

    private func node(_ session: ExactSession, _ testId: String) -> NodeView? {
        session.presenter.views.values.first { $0.props["testId"] == testId }
    }

    func testSceneAndApplicationBackgroundSynchronouslyRenderChangeCoverWithFrameTask() throws {
        let plan = try fixturePlan("BACKGROUND_COVER")
        for frozenClock in [false, true] {
            let session = ExactApp.shared.makeSession(label: frozenClock ? "bg-cover-frozen" : "bg-cover-live")
            defer {
                NotificationCenter.default.post(name: UIApplication.willEnterForegroundNotification, object: nil)
                session.destroy()
            }
            if frozenClock { session.clock = 0 }
            XCTAssertNil(session.boot(plan: plan, size: CGSize(width: 390, height: 844)).error)
            session.tellPage()
            XCTAssertTrue(session.frames.tasks, "fixture keeps an active every(frame, ...) task")
            XCTAssertNotNil(node(session, "sensitive"))
            XCTAssertNil(node(session, "cover"))

            // UIScene.didEnterBackgroundNotification precedes UIApplication's and the snapshot.
            NotificationCenter.default.post(name: UIScene.didEnterBackgroundNotification, object: nil)
            XCTAssertTrue(AppBackground.now)
            XCTAssertNotNil(node(session, "cover"), "cover must mount synchronously before scene background returns (frozenClock=\(frozenClock))")
            XCTAssertNil(node(session, "sensitive"), "sensitive content must unmount before snapshot (frozenClock=\(frozenClock))")
            XCTAssertEqual(node(session, "cover-text")?.props["text"], "cover hides=1")

            // Returning via UIScene.willEnterForegroundNotification clears the cover synchronously too.
            NotificationCenter.default.post(name: UIScene.willEnterForegroundNotification, object: nil)
            XCTAssertFalse(AppBackground.now)
            XCTAssertNil(node(session, "cover"), "cover must clear synchronously on foreground return (frozenClock=\(frozenClock))")
            XCTAssertEqual(node(session, "sensitive-text")?.props["text"], "sensitive hides=1")
        }
    }

    func testHiddenPageDoesNotDeferInTellPageSoonWhileDataPreparing() throws {
        let session = ExactApp.shared.makeSession(label: "bg-data-preparing")
        defer {
            NotificationCenter.default.post(name: UIApplication.willEnterForegroundNotification, object: nil)
            session.destroy()
        }
        XCTAssertNil(session.boot(plan: try fixturePlan("BACKGROUND_COVER"), size: CGSize(width: 390, height: 844)).error)
        session.tellPage()
        XCTAssertNotNil(session.readsOnLineKnown)

        // Simulate startup data preparation alongside an unfrozen hidden state (e.g. background audio or agent mode).
        session.dataPreparing = true
        defer { session.dataPreparing = false }
        let saved = PageFacts.agent
        defer { PageFacts.agent = saved }
        PageFacts.agent.frozen = false

        NotificationCenter.default.post(name: UIApplication.didEnterBackgroundNotification, object: nil)
        XCTAssertEqual(session.noticesInFlight, 0, "hidden page facts must never defer onto tellSoon")
        XCTAssertNotNil(node(session, "cover"), "cover must render synchronously even while dataPreparing is true")
        XCTAssertNil(node(session, "sensitive"))
    }

    func testBackgroundDeliversAppScopeHatchSynchronouslyWithoutWaitingForMainQueue() throws {
        let session = ExactApp.shared.makeSession(label: "bg-scope-hatch")
        defer {
            NotificationCenter.default.post(name: UIApplication.willEnterForegroundNotification, object: nil)
            session.destroy()
        }
        XCTAssertNil(session.boot(plan: try fixturePlan("BACKGROUND_COVER"), size: CGSize(width: 390, height: 844)).error)
        session.tellPage()
        let views = try XCTUnwrap(session.nativeViews)
        views.setInstanceForTests(UnsafeMutableRawPointer(bitPattern: 1))
        views.hatchesConnected = true
        defer {
            views.endScopes()
            views.hatchesConnected = false
            views.setInstanceForTests(nil)
        }
        views.connectScopes(app: testAppHatchCallback, window: nil)
        XCTAssertEqual(recordedAppHatchEvents.count, 1)
        XCTAssertEqual(recordedAppHatchEvents[0].event, 0)

        // Entering background delivers `hatch app: changed` synchronously before post() returns.
        NotificationCenter.default.post(name: UIScene.didEnterBackgroundNotification, object: nil)
        XCTAssertEqual(recordedAppHatchEvents.count, 2, "app hatch must hear visibilityState=hidden synchronously")
        XCTAssertEqual(recordedAppHatchEvents[1].event, 1)
        XCTAssertTrue(recordedAppHatchEvents[1].json.contains("\"visibilityState\":\"hidden\""), recordedAppHatchEvents[1].json)

        // A follow-up UIApplication.didEnterBackgroundNotification does not duplicate the call.
        NotificationCenter.default.post(name: UIApplication.didEnterBackgroundNotification, object: nil)
        XCTAssertEqual(recordedAppHatchEvents.count, 2, "duplicate background notification must not re-fire unchanged app hatch")
    }
}
#endif
