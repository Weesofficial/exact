#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactCollections

/// A virtualized list that opens at its end (`scroll-start="end"`, LLP 1010 §6.5) shows its end in every frame Core
/// Animation commits, its first included: its newest row ends where its port does, whatever the rows' estimate.
final class ListOpensAtEndIOSTests: XCTestCase {
    private var window: UIWindow?
    private var sessions: [ExactSession] = []

    override func tearDown() {
        for session in sessions { session.destroy() }
        sessions = []
        window?.isHidden = true
        window = nil
        super.tearDown()
    }

    /// `scripts/fixtures/control-bars.contract`'s transcript, pushed: its thirty messages are 44 points tall, its rows
    /// estimated at 32, and its newest row ends at its composer's 6-point margin. Each committed frame from the first
    /// with the transcript in the window is checked, after Core Animation's commit (its observer's order is 2,000,000).
    func testAPushedTranscriptShowsItsNewestRowAtItsComposerInEveryCommittedFrame() throws {
        guard UIApplication.shared.connectedScenes.first is UIWindowScene else { throw missing("scene", "the bars and the safe area are a scene window's") }
        guard #available(iOS 26.0, *) else { throw XCTSkip("control bars are iOS 26's, where UIKit draws the edge effect over them") }
        let session = try fixture("CONTROL_BARS")
        var frames = 0, worst: (gap: CGFloat, at: String) = (0, ""), trace: [String] = []
        let observer = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 2_000_001) { _, _ in
            guard let list = view(session, "transcript"), list.window != nil, let sv = list.scroll,
                  let last = view(session, "message-30"), let composer = view(session, "thread-composer") else { return }
            frames += 1
            let gap = last.convert(last.bounds, to: nil).maxY - (composer.convert(composer.bounds, to: nil).minY - 6)
            let snapshot = session.presenter.listHost.entries[list.id]?.snapshot
            let measured = snapshot.map { "\($0.rows.filter(\.measured).count)/\($0.rows.count)" } ?? "-"
            trace.append("\(frames): gap \(Int(gap.rounded())) offset \(Int(sv.contentOffset.y)) content \(Int(sv.contentSize.height)) kernel \(Int(list.content.height)) extent \(Int(snapshot?.extent ?? -1)) measured \(measured) rev \(snapshot?.revision ?? 0)")
            if abs(gap) > abs(worst.gap) { worst = (gap, "frame \(frames): newest row \(gap) points past the composer's margin") }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        defer { CFRunLoopRemoveObserver(CFRunLoopGetMain(), observer, .commonModes) }
        session.presenter.press(try XCTUnwrap(view(session, "pick-thread")).id)
        until("the push lands, the transcript under the bar and its composer") {
            guard let list = view(session, "transcript"), list.window != nil else { return false }
            return list.pageBand.top == 0 && list.pageBand.bottom > 0
        }
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        XCTAssertGreaterThan(frames, 0, "frames were committed with the transcript in the window")
        XCTAssertLessThanOrEqual(abs(worst.gap), 1, "every committed frame shows the newest row at the composer: \(worst.at); \(trace.prefix(8).joined(separator: ", "))")
    }

    /// The fixture `key` in a window of the test host's scene, the screen's size.
    private func fixture(_ key: String) throws -> ExactSession {
        let plan = try fixturePlan(key)
        let session = ExactApp.shared.makeSession(label: "list-opens-at-end")
        sessions.append(session)
        let view = ExactView(session: session)
        let host = UIViewController()
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.makeKeyAndVisible()
        host.view.addSubview(view)
        self.window = window
        XCTAssertNil(session.boot(plan: plan, size: window.bounds.size).error)
        view.frame = host.view.bounds
        view.layoutIfNeeded()
        until("the page is laid out") { view.window != nil && !session.presenter.views.isEmpty }
        view.fit()
        return session
    }

    private func until(_ what: String, _ seconds: Double = 5, _ done: () -> Bool) {
        let deadline = Date().addingTimeInterval(seconds)
        while !done(), Date() < deadline { RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02)) }
        XCTAssertTrue(done(), what)
    }
}

/// The node whose `testId` is `testId`, or nil while it is not there.
private func view(_ session: ExactSession, _ testId: String) -> NodeView? {
    session.presenter.views.values.first { $0.props["testId"] == testId }
}
#endif
