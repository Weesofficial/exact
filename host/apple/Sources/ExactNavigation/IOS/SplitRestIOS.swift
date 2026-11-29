// @ref LLP 1127 D23 — while UIKit moves a split between its columns, the host
// records what UIKit's calls report and writes nothing; one pass on a fresh
// turn catches up once every split in the window is at rest.
#if os(iOS) || os(tvOS)
import UIKit
import ExactKit

/// What UIKit reported while it moved a split, in order, for the pass that
/// follows the move (`NavigationHost.reconcileSplits`).
final class SplitRest {
    enum Record {
        /// Pops UIKit committed, read at a question or in a column's call. `withDetail`: N0's pop of N1 that D12 made
        /// r1's Back, which leaves N1's routes in N1; once UIKit expands they show beside the list again, so the pass
        /// follows the record whatever N1 then holds.
        case pops([RouteController], withDetail: Bool)
        /// A column's push or pop that ended, with its swipe and result, and the swipe's act (LLP 1123 D6).
        case ended(nav: Weak<UINavigationController>, swipe: NavigationHost.Swipe?, cancelled: Bool, act: CarriedAct)
    }
    var records: [Record] = []
    /// A move began and its pass has not run.
    var owed = false
    /// The pass is replaying the records (`NavigationHost.reconcileSplits`).
    var replaying = false
    var scheduled = false
    /// The coordinators of the stuck expansions laid out, each once (`SplitIOS.stuckExpansion`); UIKit lets each go as
    /// its expansion ends, and a later one stuck in the same split is laid out too.
    let unstuck = NSHashTable<AnyObject>.weakObjects()

    final class Weak<T: AnyObject> {
        weak var value: T?
        init(_ value: T) { self.value = value }
    }
}

extension NavigationHost {
    /// The splits Exact holds: the stack's and each tab's.
    var allSplits: [SplitIOS] { [split].compactMap { $0 } + tabSplits.values.filter { $0 !== split } }

    /// Whether UIKit is moving a split in the window (`SplitIOS.adapting`).
    var splitsAdapting: Bool { allSplits.contains { $0.adapting } }

    /// Whether a move left records the pass has not replayed yet: a pop or a transition's end reported meanwhile is
    /// recorded after them, so that none overtakes the person's earlier pops.
    var splitRecordsPending: Bool { !splitRest.replaying && !splitRest.records.isEmpty }

    /// The split UIKit is moving whose column `nav` is.
    func adaptingSplit(holding nav: UINavigationController) -> SplitIOS? {
        allSplits.first { $0.holds(nav) && $0.adapting }
    }

    /// Record the pops UIKit committed that no record holds yet, and owe the pass: at each question before and after
    /// D23's call, while UIKit still tells them apart from its move, and from a column's call during the move.
    func recordPops() {
        let recorded = splitRest.records.flatMap { record -> [RouteController] in
            if case let .pops(routes, _) = record { return routes }
            return []
        }
        let popped = poppedByUIKit().filter { route in !recorded.contains { $0 === route } }
        let withDetail = popped.filter { route in allSplits.contains { $0.detail === route.lastStack && $0.detail.stackRoutes.contains { $0 === route } } }
        let rest = popped.filter { route in !withDetail.contains { $0 === route } }
        if !withDetail.isEmpty { splitRest.records.append(.pops(withDetail, withDetail: true)) }
        if !rest.isEmpty { splitRest.records.append(.pops(rest, withDetail: false)) }
        requestSplitReconcile()
    }

    /// Record a column's push or pop that ended while its split moved: its Back, if any, comes in the pass.
    func recordTransitionEnd(_ nav: UINavigationController, swipe: Swipe?, cancelled: Bool) {
        splitRest.records.append(.ended(nav: .init(nav), swipe: swipe, cancelled: cancelled, act: CarriedAct(in: presenter.session)))
        requestSplitReconcile()
    }

    /// Hold `batch` while UIKit moves a split in the window or the pass after a move has records left, before the
    /// sync's first UIKit effect: the pass projects the router as it then stands (`runHeldSync`). What the batch did
    /// to the router is read now, with no UIKit effect (`readRouterWhileHeld`): a Back the pass replays resolves
    /// among the batch's routes, and the row's press that made the batch is credited with the stack the batch left
    /// (LLP 1127 D15, D16). Returns whether it held.
    func holdForSplitMove(_ batch: Batch) -> Bool {
        guard splitsAdapting || splitRecordsPending else { return false }
        if let stack = readRouterWhileHeld(), let split {
            // The rule the batch's runner read names the new routes' locations, which the projection gives the split
            // first (`reshape`)
            if case let .some(.some(rule)) = splitRule(split.list.stackRoutes.first as? RouteController) {
                split.rule = rule
                split.listNode = rule.list
            }
            creditPresses(split, batch: batch.sequence, stack: stack)
        }
        projectionHeld = true
        requestSplitReconcile()
        return true
    }

    /// A move may have come to rest (`SplitIOS.mayRest`): check on a fresh turn, if a move is owed its pass.
    func splitMayRest() {
        if splitRest.owed { requestSplitReconcile() }
    }

    /// Owe the pass and run it on the next turn, once however often it is asked.
    func requestSplitReconcile() {
        splitRest.owed = true
        guard !splitRest.scheduled else { return }
        splitRest.scheduled = true
        DispatchQueue.main.async { [weak self] in self?.reconcileSplits() }
    }

    /// The pass after a move, on a fresh turn: once every split in the window is at rest, each record in order
    /// (pops followed, a column's end completed with its own swipe and result), then each split's settled
    /// projection, which syncs the router's visits once and publishes. A split not at rest is waited on: each transition it
    /// runs checks again at its end, and with none the split's next layout does (`SplitIOS.mayRest`). Each of UIKit's
    /// stuck expansions is laid out once, which lets it end.
    func reconcileSplits() {
        splitRest.scheduled = false
        guard splitRest.owed else { return }
        guard !syncing else { return requestSplitReconcile() }
        if let moving = allSplits.first(where: { $0.controller.viewIfLoaded?.window != nil && !$0.atRest }) {
            waitForRest(moving)
            return
        }
        splitRest.owed = false
        splitRest.replaying = true
        while !splitRest.records.isEmpty {
            // A record's work can make UIKit move a split again: the records left wait for that move to rest
            if let moving = allSplits.first(where: { $0.controller.viewIfLoaded?.window != nil && $0.adapting }) {
                splitRest.replaying = false
                splitRest.owed = true
                return waitForRest(moving)
            }
            switch splitRest.records.removeFirst() {
            case let .pops(routes, withDetail): followPops(recorded: routes, withDetail: withDetail)
            case let .ended(nav, swipe, cancelled, act):
                act.run { if let nav = nav.value { transitionEnded(nav, swipe: swipe, cancelled: cancelled) } }
            }
        }
        splitRest.replaying = false
        followPops()
        // The router's visits as they now stand are projected once: the move left the columns as UIKit arranged them
        projectionHeld = true
        for split in allSplits {
            split.changed()
            split.columnsDidChange()
        }
    }

    private func waitForRest(_ split: SplitIOS) {
        if split.stuckExpansion, let expansion = split.controller.transitionCoordinator, !splitRest.unstuck.contains(expansion) {
            splitRest.unstuck.add(expansion)
            UIView.performWithoutAnimation { split.detail.view.layoutIfNeeded() }
            requestSplitReconcile()
            return
        }
        let running = [split.controller.transitionCoordinator, Self.pushOrPop(on: split.list), Self.pushOrPop(on: split.detail)]
        var waits = false
        for case let coordinator? in running {
            // A coordinator that queues nothing answers false and runs no completion (`animate(alongsideTransition:completion:)`)
            waits = coordinator.animate(alongsideTransition: nil, completion: { [weak self] _ in self?.requestSplitReconcile() }) || waits
        }
        if !waits, !running.allSatisfy({ $0 == nil }) {
            DispatchQueue.main.async { [weak self] in self?.requestSplitReconcile() }
        }
    }
}

extension SplitIOS {
    /// The expansion UIKit leaves waiting on N1's own transition asked for in its turn and never begun: the split's
    /// coordinator alive, N1 and the transition's destination in no window, until N1 is laid out (iOS 27; LLP 1127 D23).
    var stuckExpansion: Bool {
        guard controller.viewIfLoaded?.window != nil, controller.transitionCoordinator != nil,
              let own = NavigationHost.pushOrPop(on: detail) else { return false }
        return own.viewController(forKey: .to)?.viewIfLoaded?.window == nil && detail.viewIfLoaded?.window == nil
    }
}
#endif
