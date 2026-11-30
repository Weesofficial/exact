#if os(iOS)
import UIKit
import XCTest
import ExactCore
@testable import ExactKit
@testable import ExactNavigation

final class FoldLaunchIOSTests: XCTestCase {
    func testSelectedPlanBootsAfterSeparateScreenAndFoldReports() throws {
        try withSelectedPlan(label: "fold-launch-retry") { session in
            let runtime = session.runtime
            let size = CGSize(width: 390, height: 844)
            let rects = try Segments.even(viewport: size, cols: 2, rows: 1, gap: 10)
            let fold = ViewportFold(posture: "folded", cols: 2, rows: 1, rects: rects)
            // Queue each report between preparing the first tree and checking it for commit.
            runtime.topLayer = nil
            var reports = [
                { _ = runtime.view(Runtime.ViewChange(screen: size)) },
                { _ = runtime.segments(fold) },
            ]
            runtime.observeBatch = { _, batch in
                if !reports.isEmpty, batch.ops.contains(where: { $0.op == .roots }) {
                    Owner.shared.post(reports.removeFirst())
                }
            }
            let batch = session.boot(size: size)
            XCTAssertNil(batch.error)
            XCTAssertTrue(reports.isEmpty)
            XCTAssertEqual(Set(batch.ops.filter { $0.op == .create }.compactMap { $0.props["testId"] }), ["left-pane", "right-pane"])
        }
    }

    func testReloadYieldsAndCommitsAtTheResizedViewport() throws {
        try withReloadSession { session, view in
            let generation = session.generation
            let runtime = session.runtime
            runtime.topLayer = nil
            // Move the running clock between prepare and commit on three successive attempts.
            var times: [Double] = [100, 200, 300]
            runtime.observeBatch = { _, batch in
                if !times.isEmpty, batch.ops.contains(where: { $0.op == .roots }) {
                    let time = times.removeFirst()
                    Owner.shared.post { _ = runtime.advance(now: time) }
                }
            }
            let resized = CGSize(width: 600, height: 700)
            var committedWidth: CGFloat?
            session.onApplyForTests = { batch in
                if let root = batch.ops.first(where: { $0.op == .roots })?.ids.first,
                   let frame = batch.ops.first(where: { $0.op == .frame && $0.id == root }) {
                    committedWidth = CGFloat(frame.w)
                }
            }
            let mainTurn = expectation(description: "main queue runs before the replacement commits")
            DispatchQueue.main.async {
                XCTAssertEqual(session.generation, generation)
                view.frame.size = resized
                view.fit()
                XCTAssertEqual(session.presenter.viewportSize, resized)
                mainTurn.fulfill()
            }
            DevMenu.reload()
            XCTAssertEqual(session.generation, generation)
            XCTAssertEqual(session.state, .ready)
            wait(for: [mainTurn], timeout: 2)
            waitFor("the selected reload to commit", cap: 5) { session.generation > generation }
            XCTAssertTrue(times.isEmpty)
            XCTAssertEqual(session.generation, generation + 1)
            XCTAssertEqual(session.state, .ready)
            XCTAssertNil(ExactApp.shared.replacements.reason)
            XCTAssertEqual(committedWidth, resized.width)
        }
    }

    func testReloadLeavesTheHeldUpdateInPlaceUntilItApplies() throws {
        try withReloadSession { session, _ in
            let queue = ExactApp.shared.replacements
            let generation = session.generation
            let completion = expectation(description: "the held update applies")
            var canApply = false
            XCTAssertEqual(queue.submit(token: 2306, attempt: {
                canApply ? .applied : .held("requests")
            }, finished: { result in
                XCTAssertEqual(result, .applied)
                completion.fulfill()
            }), .held("requests"))

            DevMenu.reload()
            XCTAssertEqual(queue.reason, "requests")
            XCTAssertEqual(session.generation, generation)
            XCTAssertEqual(session.state, .ready)
            canApply = true
            queue.changed()
            wait(for: [completion], timeout: 2)
            XCTAssertNil(queue.reason)
        }
    }

    private func withReloadSession(_ run: (ExactSession, ExactView) throws -> Void) throws {
        try withSelectedPlan(label: "selected-reload") { session in
            let size = CGSize(width: 390, height: 844)
            let view = ExactView(session: session)
            view.frame = CGRect(origin: .zero, size: size)
            view.fit(boot: false)
            session.clock = 0
            XCTAssertNil(session.boot(size: size).error)
            let previousMenuSession = DevMenu.session, previousPlanPath = DevMenu.planPath
            DevMenu.session = session
            DevMenu.planPath = nil
            defer { DevMenu.session = previousMenuSession; DevMenu.planPath = previousPlanPath }
            try run(session, view)
        }
    }

    private func withSelectedPlan(label: String, run: (ExactSession) throws -> Void) throws {
        let app = ExactApp.shared
        let plan = try fixturePlan("LAUNCH_FOLD")
        let previous = app.lastPlan.map { ExactGeneration(plan: $0, assets: app.resolver, token: app.selectedToken, module: app.lastModule) }
        app.installInitial(ExactGeneration(plan: plan, assets: app.resolver))
        let session = app.makeSession(label: label)
        defer {
            session.runtime.observeBatch = nil
            session.destroy()
            if let previous { app.installInitial(previous) }
            else {
                app.installInitial(ExactGeneration(plan: plan, assets: app.resolver, token: 1))
                _ = app.fallBackFromInitial(reason: "fixture finished")
            }
        }
        try run(session)
    }

    func testABookFoldIsInTheFirstBatchFromAUIKitView() throws {
        let plan = try fixturePlan("LAUNCH_FOLD")
        let session = ExactApp.shared.makeSession(label: "fold-launch")
        defer { session.destroy() }
        let view = ExactView(session: session)
        let size = CGSize(width: 390, height: 844)
        view.frame = CGRect(origin: .zero, size: size)
        let rects = try Segments.even(viewport: size, cols: 2, rows: 1, gap: 10)
        XCTAssertNil(view.prefer(ViewportFold(posture: "folded", cols: 2, rows: 1, rects: rects)))

        // Fit the view without starting its baked plan so the fixture can be the first boot.
        view.fit(boot: false)
        XCTAssertFalse(session.booted)
        var firstTree: Set<String>?
        session.onApplyForTests = { batch in
            guard firstTree == nil, batch.ops.contains(where: { $0.op == .roots }) else { return }
            firstTree = Set(batch.ops.filter { $0.op == .create }.compactMap { $0.props["testId"] })
        }
        XCTAssertNil(session.boot(plan: plan, size: size).error)
        XCTAssertEqual(firstTree, ["left-pane", "right-pane"])
    }
}

/// A fold under UIKit's size transition: the app is laid out once, in UIKit's layout after the size class changed.
extension SplitIOSTests {
    /// UIKit's fold sets the window's frame, then the size class, then lays the window out, all in one call. The frame
    /// alone lays nothing out: a fit there would lay the app out for the open phone's size class, and the split would
    /// expand and then collapse once more. The layout after the size class fits the app once, for the folded phone.
    func testAFoldLaysTheAppOutOnceForTheFoldedSizeClass() throws {
        let session = try boot(size: CGSize(width: 951, height: 669), width: .regular)
        let split = try split(session), agent = Agent(session: session)
        let view = try XCTUnwrap(session.view), window = try XCTUnwrap(window)
        until("the split rests expanded") { split.settledExpanded && !agent.nativeInFlight() }
        let route = try XCTUnwrap(split.list.stackRoutes.first as? RouteController)
        let folded = CGSize(width: 466, height: 678), transition = SizeTransition()
        route.viewWillTransition(to: folded, with: transition)
        let before = session.appliedBatches, told = session.screenSize
        window.frame = CGRect(origin: .zero, size: folded)
        view.frame = window.bounds
        XCTAssertEqual(session.appliedBatches, before, "the frame alone lays nothing out")
        var collapsed: [Bool] = []
        session.onApplyForTests = { _ in collapsed.append(split.controller.isCollapsed) }
        defer { session.onApplyForTests = nil }
        window.traitOverrides.horizontalSizeClass = .compact
        window.updateTraitsIfNeeded()
        window.layoutIfNeeded()
        XCTAssertFalse(collapsed.isEmpty, "UIKit's layout fits the folded size")
        XCTAssertEqual(collapsed.filter { !$0 }.count, 0, "nothing is laid out for the open phone's size class: \(collapsed)")
        XCTAssertNotEqual(session.screenSize, told, "the folded size is told")
        let fitted = session.appliedBatches
        transition.end()
        XCTAssertEqual(session.appliedBatches, fitted, "the transition's end has nothing left to fit")
        until("the split rests collapsed") { split.settledCollapsed && !agent.nativeInFlight() }
    }

    /// While UIKit moves a split's columns (a fold collapses it, inside UIKit's rotation), a fit leaves the split's
    /// layout to UIKit, which hands navigation items between the columns' bars as it lays them out: a bar laid out
    /// meanwhile can show an item another bar holds, which UIKit asserts against (a fold crashed so on the iPhone Duo).
    /// Here the fit comes as UIKit asks which column to show, in the fold. Once the move ends, a fit lays the split out
    /// again.
    func testAFitLeavesTheSplitsLayoutToUIKitWhileItMovesTheColumns() throws {
        let session = try boot(size: CGSize(width: 951, height: 669), width: .regular)
        let split = try split(session), agent = Agent(session: session)
        let view = try XCTUnwrap(session.view), window = try XCTUnwrap(window)
        until("the split rests expanded") { split.settledExpanded && !agent.nativeInFlight() }
        let owner = try XCTUnwrap(session.presenter.navigation.primaryOwner?.viewIfLoaded)
        var held: Bool?
        let asked = split.columnsWillChange
        split.columnsWillChange = {
            asked()
            guard held == nil else { return }
            owner.setNeedsLayout()
            view.fit()
            held = owner.layer.needsLayout()
        }
        defer { split.columnsWillChange = asked }
        window.traitOverrides.horizontalSizeClass = .compact
        window.updateTraitsIfNeeded()
        window.layoutIfNeeded()
        XCTAssertEqual(held, true, "the split's layout is UIKit's while it moves the columns")
        until("the split rests collapsed") { split.settledCollapsed && !agent.nativeInFlight() }
        owner.setNeedsLayout()
        view.fit()
        XCTAssertFalse(owner.layer.needsLayout(), "a fit lays the split out once the move ends")
    }

    /// A frame set in a size transition that UIKit then does not lay out is fitted as the transition ends.
    func testASizeTransitionsEndFitsAFrameUIKitDidNotLayOut() throws {
        let session = try boot(size: CGSize(width: 951, height: 669), width: .regular)
        let split = try split(session), agent = Agent(session: session)
        let view = try XCTUnwrap(session.view), window = try XCTUnwrap(window)
        until("the split rests expanded") { split.settledExpanded && !agent.nativeInFlight() }
        let route = try XCTUnwrap(split.list.stackRoutes.first as? RouteController)
        let smaller = CGSize(width: 900, height: 669), transition = SizeTransition()
        route.viewWillTransition(to: smaller, with: transition)
        let told = session.screenSize
        window.frame = CGRect(origin: .zero, size: smaller)
        view.frame = window.bounds
        XCTAssertEqual(session.screenSize, told, "held for UIKit's layout")
        transition.end()
        XCTAssertNotEqual(session.screenSize, told, "fitted as the transition ends")
    }

    /// The screen's turn under a size transition, as a fold's is, is told as the transition ends: its batch lays
    /// navigation out again, and told at once it ran ahead of the transition's first frame.
    func testATurnUnderASizeTransitionIsToldAsItEnds() throws {
        let session = try boot(size: CGSize(width: 951, height: 669), width: .regular)
        let split = try split(session), agent = Agent(session: session)
        let view = try XCTUnwrap(session.view)
        until("the split rests expanded") { split.settledExpanded && !agent.nativeInFlight() }
        let route = try XCTUnwrap(split.list.stackRoutes.first as? RouteController)
        let transition = SizeTransition()
        route.viewWillTransition(to: CGSize(width: 466, height: 678), with: transition)
        let before = session.appliedBatches
        view.orientationChanged()
        XCTAssertEqual(session.appliedBatches, before, "nothing is told while the transition runs")
        transition.end()
        XCTAssertGreaterThan(session.appliedBatches, before, "the turn is told as the transition ends")
    }

    /// A size transition's coordinator whose animation ends when the test says (`end`)
    final class SizeTransition: NSObject, UIViewControllerTransitionCoordinator {
        private var completions: [(any UIViewControllerTransitionCoordinatorContext) -> Void] = []
        func end() { let run = completions; completions = []; run.forEach { $0(self) } }

        func animate(alongsideTransition animation: ((any UIViewControllerTransitionCoordinatorContext) -> Void)?,
                     completion: ((any UIViewControllerTransitionCoordinatorContext) -> Void)? = nil) -> Bool {
            animation?(self)
            if let completion { completions.append(completion) }
            return true
        }
        func animateAlongsideTransition(in view: UIView?, animation: ((any UIViewControllerTransitionCoordinatorContext) -> Void)?,
                                        completion: ((any UIViewControllerTransitionCoordinatorContext) -> Void)? = nil) -> Bool {
            animate(alongsideTransition: animation, completion: completion)
        }
        func notifyWhenInteractionEnds(_ handler: @escaping (any UIViewControllerTransitionCoordinatorContext) -> Void) {}
        func notifyWhenInteractionChanges(_ handler: @escaping (any UIViewControllerTransitionCoordinatorContext) -> Void) {}
        var isAnimated: Bool { true }
        var presentationStyle: UIModalPresentationStyle { .none }
        var initiallyInteractive: Bool { false }
        var isInterruptible: Bool { false }
        var isInteractive: Bool { false }
        var isCancelled: Bool { false }
        var transitionDuration: TimeInterval { 0.3 }
        var percentComplete: CGFloat { 0 }
        var completionVelocity: CGFloat { 1 }
        var completionCurve: UIView.AnimationCurve { .easeInOut }
        func viewController(forKey key: UITransitionContextViewControllerKey) -> UIViewController? { nil }
        func view(forKey key: UITransitionContextViewKey) -> UIView? { nil }
        var containerView: UIView { UIView() }
        var targetTransform: CGAffineTransform { .identity }
    }
}
#endif
