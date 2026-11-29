#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation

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
