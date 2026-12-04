// @ref LLP 1127 D2, D5, D6 — a list and its detail on iOS are UIKit's
// split view. Where a stack's root route asks, or holds a list whose rows
// push that the device admits unasked (the runner's rule, `StackSplit`;
// `NavigationHost.admitted`), the stack is the two columns of a
// `.doubleColumn` `UISplitViewController`: the root route in the list's
// navigation controller (N0), the routes above it in the detail's (N1). It
// is installed at every size, and how many columns show, their widths and
// where the bars stand are UIKit's. Collapsed (a compact width: an iPhone,
// the iPhone Duo folded), UIKit nests N1 in N0 and takes it back as it
// expands (LLP 1127 §1, item 2), so Back from a collapsed detail is N0's pop
// of N1, with N1 still holding its routes.
#if os(iOS) || os(tvOS)
import UIKit
import ExactKit

/// UIKit's split, which says when a layout changed what it shows: a split
/// laid out wide from the start sends its delegate no expansion.
private final class SplitController: UISplitViewController {
    var laidOut: () -> Void = {}
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        laidOut()
    }
}

final class SplitIOS: NSObject, UISplitViewControllerDelegate {
    private let write: ([UIViewController], UINavigationController, Bool) -> Bool
    let controller: UISplitViewController = SplitController(style: .doubleColumn)
    /// The list's column, N0: the stack's root route.
    let list: UINavigationController
    /// The detail's column, N1: the routes above the root.
    let detail: UINavigationController
    /// The detail while the stack is at its root: a controller with no words, which keeps N1's bar and with it UIKit's
    /// sidebar button (LLP 1127 D17).
    let empty = UIViewController()
    /// What UIKit shows changed: it collapsed or expanded, or showed or hid the list.
    var changed: () -> Void = {}
    var columnsWillChange: () -> Void = {}
    var listWillBeCovered: () -> Void = {}
    var columnsDidChange: () -> Void = {}
    /// Read the pops UIKit committed, at each question before and after D23's call, while UIKit still tells them apart
    /// from its move (`NavigationHost.recordPops`).
    var readPops: () -> Void = {}
    /// UIKit's move may have come to rest: after a question, at its reports and at each layout. The host checks on a
    /// fresh turn (`NavigationHost.reconcileSplits`).
    var mayRest: () -> Void = {}
    /// The inspector's column (iOS 26), made when a route first goes there.
    private(set) var inspector: UINavigationController?
    /// The person closed the inspector's column; the router has yet to hear it.
    var inspectorClosed: () -> Void = {}
    #if os(iOS)
    private(set) var searchState = SplitSearchState()
    private(set) weak var searchOwner: RouteController?
    var pairedSearch: HeaderSearch? { searchOwner?.search.flatMap { $0.paired ? $0 : nil } }
    var searchProjectionEpoch: UInt64 { searchState.projectionEpoch }
    var stageForExpansion: () -> Void = {}
    /// Whether the search's results are N1's: whenever the split is expanded, whatever UIKit shows of the list, beside
    /// the detail, over it or hidden (LLP 1127.000 D2); collapsed, they cover the list
    var resultsInDetail: Bool { !controller.isCollapsed }
    var needsResultsProjection: Bool { !matchesResultsProjection(stack) }
    private var releasingResults = false

    var searchInTransition: Bool {
        guard let search = pairedSearch else { return false }
        return adapting || writing || columnsAboutToMove || holdsResultsTransfer(search)
    }

    private func holdsResultsTransfer(_ search: HeaderSearch) -> Bool {
        releasingResults || controller.transitionCoordinator != nil
            || list.transitionCoordinator != nil || detail.transitionCoordinator != nil
            || search.presenting || search.dismissing || search.controller.transitionCoordinator != nil
    }

    func matchesResultsProjection(_ stack: [RouteController]) -> Bool {
        guard let search = pairedSearch, search.placesResultsInDetail, let results = search.results else { return true }
        let next = detailProjection(stack, expanded: !controller.isCollapsed)
        let usesDetail = next.contains { $0 === results }
        let usesContainer = !usesDetail && controller.isCollapsed
        return Self.same(detail.viewControllers, next) && usesContainer == results.isInSearchContainer(search)
    }

    private func detailProjection(_ stack: [RouteController], expanded: Bool) -> [UIViewController] {
        let routes = Array(stack.dropFirst())
        guard let search = pairedSearch, search.placesResultsInDetail, search.resultsHoldDetail, let results = search.results else {
            return routes.isEmpty ? [empty] : routes
        }
        if let base = searchState.resultBase, let index = routes.firstIndex(where: { $0.key == base }) {
            let branch = Array(routes[index...])
            return expanded ? [results] + branch : branch
        }
        if expanded, searchState.primaryForeground, results.authoredVisible { return [results] }
        return routes.isEmpty ? [empty] : routes
    }

    /// LLP 1127.000 D2, and LLP 1127 D15's one exception: as UIKit begins presenting the search with a query, or
    /// dismissing it for the person's close, N1 takes the results or gives back the detail they covered at once, from
    /// controllers the host already holds, under a snapshot of what it showed, which the caller fades out on the
    /// search's own transition (`fadeOut(_:along:)`). The change is made before UIKit begins that transition: once it
    /// has, N1 reports the transition as its own and UIKit holds its stack until the end. Anything else moving the
    /// columns leaves the change to the projection. Returns the snapshot, if it changed what N1 shows.
    func swapResultsWithSearch() -> UIView? {
        guard let search = pairedSearch, search.placesResultsInDetail, let results = search.results, resultsInDetail,
              !adapting, !writing, !columnsAboutToMove, controller.transitionCoordinator == nil, list.transitionCoordinator == nil,
              detail.transitionCoordinator == nil, let view = detail.viewIfLoaded, view.window != nil else { return nil }
        let next = detailProjection(stack, expanded: true)
        guard !Self.same(detail.viewControllers, next) else { return nil }
        let arriving = next.contains { $0 === results }, departing = detail.viewControllers.contains { $0 === results }
        if arriving && !departing {
            guard results.leaveSearchContainer(search), releaseResults(results, in: search) else { return nil }
            results.prepareDetailBar()
        }
        // A transition that snapshots its destination takes ready pixels first (LLP 1145 D6).
        if let root = arriving ? results.root : (next.last as? RouteController)?.node {
            results.host?.presenter.session?.rasters?.takeReadyPixels(under: root)
        }
        // A close under a chosen result keeps it on top: nothing shows a change to fade
        let cover = detail.topViewController === next.last ? nil : view.snapshotView(afterScreenUpdates: false)
        if let cover {
            cover.frame = view.bounds
            view.addSubview(cover)
        }
        writing = true
        let installed = write(next, detail, false)
        writing = false
        if departing && !arriving {
            releasingResults = true
            DispatchQueue.main.async { [weak self] in self?.releasingResults = false }
        }
        guard installed else {
            cover?.removeFromSuperview()
            return nil
        }
        return cover
    }

    /// Fades `cover` out alongside `transition` in N1's view, which lies outside the search's container; at once with
    /// no transition, one that refuses the animation, or the agent's frozen clock. The search's animator is not a UIView
    /// animation, so UIKit runs the block just after the move begins and outside any animation ("for transitioning
    /// animators that are not implemented with UIView animations, the alongside animations will be run just after their
    /// animateTransition: method returns", `UIViewControllerTransitionCoordinator`): the fade takes the move's own
    /// duration and curve from its context, and a block run inside the move's animation inherits it instead.
    func fadeOut(_ cover: UIView, along transition: UIViewControllerTransitionCoordinator?) {
        guard !ExactEnv.agentFreezes, let transition, let view = detail.viewIfLoaded,
              transition.animateAlongsideTransition(in: view, animation: { context in
                  let curve = UIView.AnimationOptions(rawValue: UInt(context.completionCurve.rawValue) << 16)
                  UIView.animate(withDuration: context.transitionDuration, delay: 0, options: curve) { cover.alpha = 0 }
              }, completion: { _ in cover.removeFromSuperview() }) else {
            cover.removeFromSuperview()
            return
        }
    }

    private func prepareResults(for next: [UIViewController]) -> Bool {
        guard let search = pairedSearch, search.placesResultsInDetail, let results = search.results else { return true }
        guard !holdsResultsTransfer(search) else { return false }
        guard next.contains(where: { $0 === results }), !detail.viewControllers.contains(where: { $0 === results }) else { return true }
        guard results.leaveSearchContainer(search), !holdsResultsTransfer(search), releaseResults(results, in: search) else { return false }
        results.prepareDetailBar()
        return true
    }

    /// Takes back a view of the results UIKit left behind and says whether UIKit holds the results no more.
    private func releaseResults(_ results: HeaderSearchResults, in search: HeaderSearch) -> Bool {
        results.releaseOrphanedView()
        return results.isDetached && results.transitionCoordinator == nil
            && !detail.viewControllers.contains { $0 === results } && !detail.children.contains { $0 === results }
            && search.resultsContainer?.children.contains(where: { $0 === results }) == false
    }

    private func placeCompactResults(_ compact: Bool) -> Bool {
        guard let search = pairedSearch, search.placesResultsInDetail, let results = search.results else { return true }
        let usesContainer = compact && !detail.viewControllers.contains { $0 === results }
        if usesContainer != results.isInSearchContainer(search) {
            guard !holdsResultsTransfer(search) else { return false }
            if usesContainer {
                guard releaseResults(results, in: search), results.moveIntoSearchContainer(search) else { return false }
            } else {
                guard results.leaveSearchContainer(search) else { return false }
            }
        }
        results.update(search)
        return true
    }
    #endif
    var paired: Bool {
        #if os(iOS)
        pairedSearch != nil
        #else
        false
        #endif
    }
    private(set) var writing = false
    var columnsAboutToMove: Bool { aboutToMove != nil }
    var showsList: Bool { !controller.isCollapsed && controller.displayMode != .secondaryOnly }
    var overlaysDetail: Bool { !controller.isCollapsed && [.oneOverSecondary, .twoOverSecondary].contains(controller.displayMode) }
    var projectedDetailTop: RouteController? { stack.dropFirst().last }

    /// UIKit is moving the columns, inside its animation (`moveAlong`).
    var columnsMove: () -> Void = {}
    /// UIKit is about to push a route within N1, over the route beneath it.
    var willPush: (_ route: RouteController, _ beneath: RouteController) -> Void = { _, _ in }
    /// N1 has a new base, or none: prepare N1's own transition, which N0's
    /// push and pop of N1 play, as the base's zoom
    /// (`NavigationHost.prepareColumnTransition`).
    var baseChanged: (_ base: RouteController?) -> Void = { _ in }
    /// The base N1's own transition was last prepared for, and that
    /// transition (`UIViewController.Transition`, iOS 18).
    private weak var transitionBase: RouteController?
    private var baseTransition: AnyObject?
    /// The list whose rows made the stack a split, which keeps it one while
    /// it has no row to act on (`Runtime.stackSplit`'s `retaining`).
    var listNode: UInt32?
    /// The row the sidebar list was last told is the detail's (`syncSplit`).
    var sidebarRow: UInt32?
    /// Each base a row's press brought or moved, by its route, with the row
    /// and the base's location then (`NavigationHost.listPress`).
    var pressedRows: [UInt32: (row: UInt32, at: String?)] = [:]
    /// The rows' presses, oldest first, until the session holds none of
    /// their batches (`NavigationHost.listPress`).
    var presses: [Press] = []
    struct Press {
        let row: UInt32
        /// The batches the press made, numbered above `after` and through
        /// `through`, and whether one of them has synced (`creditPresses`).
        let after: UInt64
        var through: UInt64 = .max, landed = false
    }
    /// The router's revision the columns were last written for: a row's press that advances it owes the detail one
    /// reveal, its stack changed or not (LLP 1127 D14, `NavigationHost.syncSplit`).
    var syncedRevision: UInt64 = 0
    /// A row's press whose batch the router took owes the detail a reveal until the columns are next written, even when
    /// the press ends first, as it does when a transition holds its sync (LLP 1127 D14)
    var revealOwed = false
    /// The base, by its route, and its location, as the last batch synced
    /// left them (`NavigationHost.creditPresses`).
    var lastBase: (id: UInt32, at: String?)?
    /// The runner's rule as this sync's `reshape` read it, and the location
    /// of N1's top when it was last shown: a `replace` keeps the route and
    /// moves its location, and is a new detail all the same (`show`).
    var rule: StackSplit?
    var topLocation: String?
    /// The latest requested stack, root first, reapplied when the move settles.
    private var stack: [RouteController] = []
    /// What `changed` last reported.
    private var told: Showing?
    private struct Showing: Equatable {
        let collapsed: Bool, mode: UISplitViewController.DisplayMode, nested: Bool
        // The list column's ground follows the style, which an embedder may change in place (LLP 1127 D3)
        let material: Bool
    }
    /// Whether the detail is the launch's start location, which no act or link chose, and N1 has not shown yet: the
    /// split's first collapse then keeps it behind the list (LLP 1127 D4). Set by the host at the launch's install.
    var startDetailUnchosen = false
    /// The questions UIKit is asking the delegate before it collapses or expands, nested ones included (`adapting`).
    private var questionDepth = 0
    /// The split's transition coordinator when UIKit last asked a question: UIKit moves N1 between the columns after
    /// the question returns, inside the same trait change, before `isCollapsed` or the split's size class tells
    /// (`adapting`).
    private weak var questionCoordinator: UIViewControllerTransitionCoordinator?
    /// The question's first read is under way (`asked`): the move it asks about has not begun, though the split's size
    /// class already names where it goes.
    private var beforeMove = false
    /// Whether the transition the last question was asked in still runs: its coordinator is still the split's.
    private var questionRuns: Bool {
        guard let questionCoordinator, let current = controller.transitionCoordinator else { return false }
        return current === questionCoordinator
    }

    init(list: UINavigationController, detail: UINavigationController,
         write: @escaping ([UIViewController], UINavigationController, Bool) -> Bool) {
        self.write = write
        self.list = list
        self.detail = detail
        super.init()
        #if os(iOS)
        empty.view.backgroundColor = .systemBackground
        #endif
        controller.delegate = self
        #if os(iOS)
        // On a phone, the open iPhone Duo, the detail fits the narrowest iPhone's width, so UIKit's automatic mode finds
        // room for the sidebar beside it in portrait too, where by default it lays the sidebar over the detail there
        // (LLP 1127 D3). An iPad keeps UIKit's defaults.
        if #available(iOS 26.0, *), UIDevice.current.userInterfaceIdiom == .phone {
            controller.minimumSecondaryColumnWidth = 320
        }
        // The list's column is a sidebar, in UIKit's style for one, as SwiftUI's split sets it (LLP 1127 D3)
        controller.primaryBackgroundStyle = .sidebar
        #endif
        (controller as? SplitController)?.laidOut = { [weak self] in self?.laidOut() }
        controller.setViewController(list, for: .primary)
        controller.setViewController(detail, for: .secondary)
    }

    /// Whether UIKit is moving N1 between the columns, read from UIKit's state, not stored (LLP 1127 D23): a question is
    /// being answered, or the transition a question was asked in has not completed; N1 is still nested in N0 in an
    /// expanded split; `isCollapsed` disagrees with the size class, which UIKit settles only after the move's last
    /// delegate call ([`isCollapsed`](https://developer.apple.com/documentation/uikit/uisplitviewcontroller/iscollapsed));
    /// or the split reads expanded with N1's view out of the window, which UIKit's calls inside an expansion show
    /// before it reports it done (an expanded split always shows its detail). A move of N1 meanwhile is no Back.
    var adapting: Bool {
        if questionDepth > 0 || questionRuns || !controller.isCollapsed && nested { return true }
        guard !beforeMove, controller.viewIfLoaded?.window != nil else { return false }
        if controller.isCollapsed != (controller.traitCollection.horizontalSizeClass == .compact) { return true }
        return !controller.isCollapsed && detail.viewIfLoaded?.window == nil
    }
    /// Whether neither UIKit's move nor a transition of the split or its columns runs: the split may be written.
    var atRest: Bool {
        !adapting && controller.transitionCoordinator == nil
            && NavigationHost.pushOrPop(on: list) == nil && NavigationHost.pushOrPop(on: detail) == nil
    }
    /// UIKit is transferring navigation items between columns. Laying out their bars here can assert.
    var laysOutItself: Bool { adapting || aboutToMove != nil }
    /// UIKit is moving the columns now, handing navigation items between their bars as it lays them out itself: it is
    /// answering one of the questions, or running the transition the last one was asked in (a fold's rotation), or a
    /// display mode change. Before UIKit asks, the split can read as adapting by its size class alone, and a layout
    /// then is what lets UIKit collapse or expand it (`NavigationHost.columnsLayoutHeld`).
    var movesColumns: Bool { questionDepth > 0 || questionRuns || aboutToMove != nil }
    private weak var aboutToMove: UIViewControllerTransitionCoordinator?
    private weak var along: UIViewControllerTransitionCoordinator?

    /// Whether UIKit nests N1 in N0 now (collapsed, or collapsing).
    var settledExpanded: Bool { !controller.isCollapsed && !adapting }
    /// Whether the split is expanded once UIKit's move ends, from the moment UIKit asks about it: in a window, the size
    /// class it moves to, since `isCollapsed` reads both ways in turn while UIKit moves N1 between the columns.
    var settlesExpanded: Bool {
        guard controller.viewIfLoaded?.window != nil else { return !controller.isCollapsed }
        return controller.traitCollection.horizontalSizeClass != .compact
    }
    var settledCollapsed: Bool { controller.isCollapsed && !adapting }
    var nested: Bool { list.viewControllers.contains { $0 === detail } }
    /// Whether N1's routes are in the stack UIKit shows: in their column, or
    /// nested in N0. Collapsed, a pop of N1 off N0 leaves its routes in it.
    var showsDetail: Bool { adapting || !controller.isCollapsed || nested }
    /// Whether N0's pop of N1 keeps N1's routes or is r1's Back, asked once for each pop (LLP 1127 D12)
    var keepsOnPop: () -> Bool = { true }
    enum ListPop { case keeps, closes }
    /// Whether N1 has been nested in N0 since the split last expanded or a pop of it was decided
    private var armed = false
    private var decided: ListPop?
    /// Whether the host is taking N1 off N0 itself (`reveal(.primary)`, collapsed), which is no pop: the list it then
    /// shows decides nothing, and N1's routes behind it are kept
    private var detaching = false

    /// What N0's pop of N1 decided, collapsed (LLP 1127 D12): N1 keeps its routes, out of sight, or the pop was r1's
    /// Back and closes them. It is decided once, the first time the collapsed split shows the list after N1 was nested
    /// in N0, so a fact that changes later decides nothing. Nil while N1 shows, and where the list came on top with N1
    /// never nested since the split collapsed, as after a fold UIKit answered with the list, which holds its routes.
    func listPop() -> ListPop? {
        if !controller.isCollapsed {
            armed = false; decided = nil; detaching = false
        } else if nested {
            // N1's routes are in the stack the person sees again, where a refused Back leaves them with no move of their
            // own, so the next pop of them is followed too (`NavigationHost.followPops`)
            if !detaching, !armed { for route in detailRoutes { route.held = true } }
            if !detaching { armed = true; decided = nil }
        } else {
            detaching = false
        }
        guard controller.isCollapsed, !nested, !adapting else { return nil }
        if armed { decided = keepsOnPop() ? .keeps : .closes; armed = false }
        return decided
    }
    /// Forgets what N0's pop of N1 decided, for a pop the router followed as a Back to a search's results, which is
    /// the result branch's own Back whatever the pop decided (LLP 1127.000 D3): the routes N1 then holds behind the
    /// results are kept, out of sight
    func forgetListPop() { armed = false; decided = nil }
    /// Whether the list's column has UIKit's sidebar material (`primaryBackgroundStyle`, which tvOS has not).
    var material: Bool {
        #if os(iOS)
        controller.primaryBackgroundStyle == .sidebar
        #else
        false
        #endif
    }
    /// Paint the list column's root route's backdrop again, which follows whether the split shows it as its sidebar
    /// (LLP 1127 D3), after UIKit or a write changed what the column holds or how the split shows it.
    func paintSidebar() {
        (list.stackRoutes.first as? RouteController)?.paintBackdrop()
    }
    /// The routes N1 holds.
    var detailRoutes: [RouteController] { detail.stackRoutes.compactMap { $0 as? RouteController } }
    /// The controller whose top the person sees.
    var front: UINavigationController { showsDetail && !detailRoutes.isEmpty ? detail : list }
    /// The routes the columns hold, root first, shown or kept out of sight (`kept`): what a write of the router's
    /// stack is compared with. N1's routes after a pop that was r1's Back are in neither.
    var held: [RouteController] {
        let kept = self.kept
        return list.stackRoutes.prefix(1).compactMap { $0 as? RouteController } + (showsDetail ? detailRoutes : kept)
    }
    /// The routes UIKit shows as one stack, root first.
    var shown: [RouteController] {
        list.stackRoutes.prefix(1).compactMap { $0 as? RouteController } + (showsDetail ? detailRoutes : [])
    }
    #if os(iOS)
    func setSearchOwner(_ owner: RouteController, children: [UInt32]) {
        guard searchOwner !== owner else { return }
        if paired { searchOwner?.detachSearch() }
        FrameClock.shared.drop(searchState)
        searchState.showInstalledDetail()
        searchState = SplitSearchState()
        searchOwner = owner
        searchState.children = children
    }

    func stageExpansion(_ stack: [RouteController], awaitingCommit: Bool = false) {
        stageDetail(stack, expanded: true, awaitingCommit: awaitingCommit)
    }

    /// Cover N1 at one of the split's questions where what it holds is not what the move should show: D23's calls are
    /// the only stack writes while the split adapts (LLP 1127 D15), and the pass after the move writes N1, which ends
    /// the cover.
    private func stageDetail(_ stack: [RouteController], expanded: Bool, awaitingCommit: Bool) {
        let next = detailProjection(stack, expanded: expanded)
        let stale = pairedSearch?.placesResultsInDetail == true ? detail.topViewController !== next.last : !Self.same(detail.viewControllers, next)
        if awaitingCommit || stale { searchState.concealDetail(in: detail.view) }
    }

    func reconcileMoveAfterLayout() { mayRest() }
    #endif

    /// The route the inspector's column shows, while the split is expanded.
    var inspecting: RouteController? {
        guard !controller.isCollapsed, let inspector else { return nil }
        return inspector.viewControllers.first as? RouteController
    }

    /// Whether this split can show an inspector's column (UIKit's, iOS 26).
    var inspects: Bool {
        #if os(iOS)
        if #available(iOS 26.0, *) { return true }
        #endif
        return false
    }

    /// The sheet route that says `navigationInspector` in the inspector's
    /// column, or none there (LLP 1127 D14). Collapsed, the column empties at
    /// once, for the route to go to its sheet; closed while expanded, the
    /// route stays until the column's transition is over. `animated` false
    /// puts the column in place at once (a route that leaves its sheet as
    /// the split expands, as UIKit's own inspector is there from the
    /// expansion's first frame).
    func inspect(_ route: RouteController?, in made: UINavigationController?, animated: Bool = true) {
        // tvOS has no inspector's column.
        #if os(iOS)
        guard #available(iOS 26.0, *) else { return }
        // A split that collapsed, or is collapsing, since its route was
        // chosen (a fold during the sync) has no column to show it in: its
        // route goes to its sheet.
        if let route, let nav = made, !controller.isCollapsed, settlesExpanded {
            // A close still in its transition is superseded: its end must not empty the column.
            closing = nil
            carried = nil
            endSlide()
            inspector = nav
            // The column is the split's again after a collapse took it (`topColumnForCollapsing`).
            if controller.viewController(for: .inspector) !== nav { controller.setViewController(nav, for: .inspector) }
            if nav.viewControllers.first !== route { nav.setViewControllers([route], animated: false) }
            if !animated, !controller.isShowing(.inspector) {
                UIView.performWithoutAnimation {
                    controller.show(.inspector)
                    controller.view.layoutIfNeeded()
                }
            } else if !controller.isShowing(.inspector) {
                // UIKit lays its own inspector out where it ends and then
                // slides the column in: the route, which no frame has shown,
                // is told its place still (`NavigationHost.tellStill`).
                controller.show(.inspector)
                moveAlong()
            }
            return
        }
        guard let nav = inspector, !nav.viewControllers.isEmpty else { return endSlide() }
        // Collapsing, the column goes with the split (`topColumnForCollapsing`).
        if controller.isCollapsed || !settlesExpanded || controller.viewController(for: .inspector) !== nav {
            empty(nav)
            return endSlide()
        }
        // A close in its transition keeps its route until it ends.
        guard closing == nil else { return }
        if !controller.isShowing(.inspector) {
            empty(nav)
            return endSlide()
        }
        closes += 1
        let close = closes
        closing = close
        controller.hide(.inspector)
        moveAlong()
        let finish = { [weak self, weak nav] (cancelled: Bool) in
            guard let self, let nav, closing == close else { return }
            closing = nil
            guard !cancelled else { return }
            empty(nav)
            endSlide()
        }
        // A coordinator that queues nothing (`animate` answers false) runs no completion, so the close finishes now
        if controller.transitionCoordinator?.animate(alongsideTransition: nil, completion: { finish($0.isCancelled) }) != true { finish(false) }
        #endif
    }

    #if os(iOS)
    func reconcileInspectorClose() {
        guard #available(iOS 26.0, *), let closing, let inspector, controller.transitionCoordinator == nil else { return }
        if !controller.isShowing(.inspector) {
            empty(inspector)
            endSlide()
        }
        if self.closing == closing { self.closing = nil }
    }
    #endif

    /// UIKit pops the route the inspector's route is above, which takes the
    /// inspector's route too (`NavigationRules.poppedTop`): the column closes
    /// as the pop begins. UIKit's Back slides it away on the split's own
    /// clock. A swipe's pop carries the column's transition (iOS 27.1): the
    /// column follows the finger, leaves with the page when the swipe goes
    /// back, and comes back with the page when it is let go. Closed only as
    /// the finger lifts or as the pop ends, it would stay until the page had
    /// gone, as UIKit holds a split's change while a swipe's pop finishes.
    /// Let go, UIKit still lays the split out as last asked, without the
    /// column, so the column is shown again at once as the pop ends; asked
    /// for later, it would vanish and slide in again. `inspect(nil)` keeps the
    /// route in the column until the column has gone.
    func closeInspector(along pop: UIViewControllerTransitionCoordinator) {
        carried = (inspector?.viewControllers.first as? RouteController)?.key
        if pop.isInteractive, let nav = inspector, let route = nav.viewControllers.first as? RouteController {
            pop.animate(alongsideTransition: nil) { [weak self, weak nav, weak route] context in
                // A batch that took the route while the finger was down left it sliding out: the deferred sync decides
                guard context.isCancelled, let self, let nav, let route, sliding == nil, nav.viewControllers.first === route else { return }
                inspect(route, in: nav, animated: false)
            }
        }
        inspect(nil, in: nil)
    }

    /// UIKit animates the columns into place from a show or hide: what the
    /// routes beside them clear is told inside that animation
    /// (`columnsMove`), so their content moves with the columns, as a
    /// hand-built detail's does.
    private func moveAlong() {
        // One move per transition: a sync before UIKit lays the columns out shows the column again
        guard let coordinator = controller.transitionCoordinator, coordinator !== along else { return }
        along = coordinator
        holdLayout(until: coordinator) { [weak self] in self?.columnsMove() }
    }

    /// Nothing here lays the columns out until `coordinator` opens its animation (`columnsAboutToMove`), which then
    /// runs `alongside`. Only this transition's start or end lets go of its own hold: a later one that took over keeps its own.
    private func holdLayout(until coordinator: UIViewControllerTransitionCoordinator, alongside: (() -> Void)? = nil) {
        aboutToMove = coordinator
        let letGo = { [weak self, weak coordinator] in
            guard let self, let coordinator, aboutToMove === coordinator else { return }
            aboutToMove = nil
        }
        let taken = coordinator.animate(alongsideTransition: { _ in
            letGo()
            alongside?()
        }, completion: { _ in letGo() })
        if !taken { letGo() }
    }


    /// The visit the inspector's column showed when a pop of the detail began, which the pop carries away with the
    /// route it was over (`closeInspector(along:)`): by the pop's end UIKit has taken it out of the column, and what the
    /// pop meant is what it was as it began. The next route the column shows replaces it.
    private(set) var carried: String?

    /// Exact's close of the inspector's column, until its transition ends:
    /// UIKit's report of it is not the person's. Each close has its number,
    /// so that an opening or a later close supersedes it.
    private var closing: Int?
    private var closes = 0

    /// The views of the inspector's route a batch destroyed, live while its
    /// column slides out (`NavigationHost.slideOutInspector`).
    var sliding: Leaving?
    /// The sliding route's views go: its column let it go.
    func endSlide() {
        guard let ended = sliding else { return }
        sliding = nil
        for member in ended.members { member.forget() }
        ended.view.removeFromSuperview()
    }

    /// Empty the inspector's column. Its route is Exact's to move (to its
    /// sheet, folded) or to let go, not one UIKit popped: no stack holds it
    /// until Exact writes it again (`RouteController.held`).
    private func empty(_ nav: UINavigationController) {
        let routes = nav.viewControllers.compactMap { $0 as? RouteController }
        nav.setViewControllers([], animated: false)
        for route in routes { route.held = false }
    }

    /// Whether `nav` is one of the columns'.
    func holds(_ nav: UINavigationController) -> Bool { nav === list || nav === detail || nav === inspector }

    /// Whether UIKit is moving the columns or their stacks: a push or pop in
    /// either, the split's own transition (`show(_:)`, a rotation), or an
    /// expansion or a collapse (LLP 1127 D15).
    var inTransition: Bool {
        adapting || controller.transitionCoordinator != nil
            || [list, detail].contains { $0.transitionCoordinator?.presentationStyle == UIModalPresentationStyle.none }
    }

    /// Whether UIKit is running an interactive navigation transition on the on-window split or its columns.
    var interactiveTransition: Bool {
        controller.viewIfLoaded?.window != nil && [controller, list, detail].contains {
            guard $0.viewIfLoaded?.window != nil, let coordinator = $0.transitionCoordinator else { return false }
            return coordinator.isInteractive && coordinator.presentationStyle == .none
        }
    }

    /// How deep the stack is that `nav`'s pop recognizer pops, for the gate
    /// (`NavigationHost.popMayBegin`, LLP 1127 D10); nil for a stack not the
    /// split's. N1's pops its routes while it shows them. Collapsed, N0's pops
    /// N1 only while N1 holds just one route: with more, it would take them
    /// all, bypassing a refused Back on the top one.
    func popDepth(_ nav: UINavigationController) -> Int? {
        if nav === detail { return showsDetail ? detail.viewControllers.count : 0 }
        guard nav === list else { return nil }
        return nested && detailRoutes.count == 1 ? 2 : 0
    }

    /// The controller whose bar holds Back for the stack, and how many
    /// routes that Back goes through: collapsed, N0's over the whole stack;
    /// expanded, N1's over its own routes.
    var backBar: (nav: UINavigationController, depth: Int) {
        controller.isCollapsed && !adapting ? (list, shown.count) : (detail, detail.viewControllers.count)
    }

    /// How UIKit shows the columns against the stack's top while nothing is
    /// presented over them (LLP 1127 D5): beside the detail the list is live
    /// with it, and over the detail only the list is. With the detail alone
    /// only N1's top is live, so a list the stack's top is shows and is not
    /// live there. Collapsed, the routes are one stack.
    var showing: (beside: [RouteController], under: [RouteController]) {
        guard let root = list.stackRoutes.first as? RouteController else { return ([], []) }
        // Collapsed, the routes are one stack, but for the list UIKit shows over the detail it keeps (`kept`)
        if controller.isCollapsed { return kept.isEmpty ? ([], []) : ([root], []) }
        let top = detailRoutes.last
        if inspecting != nil {
            switch controller.displayMode {
            case .oneOverSecondary, .twoOverSecondary: return ([root], top.map { [$0] } ?? [])
            case .secondaryOnly: return (top.map { [$0] } ?? [], [])
            default: return ([root] + (top.map { [$0] } ?? []), [])
            }
        }
        switch controller.displayMode {
        case .oneOverSecondary, .twoOverSecondary: return ([root], top.map { [$0] } ?? [])
        case .secondaryOnly: return ([], top == nil ? [root] : [])
        default: return ([root], [])
        }
    }

    /// N1's routes UIKit keeps out of sight while the collapsed split shows its list, which the router keeps too and
    /// the runner is told are hidden (LLP 1127 D5, D12).
    var kept: [RouteController] {
        // Every read takes the decision's step, while N1 is nested too, so a nest is seen in the turn it happens
        let pop = listPop()
        return controller.isCollapsed && !adapting && !nested && pop != .closes ? detailRoutes : []
    }

    /// The stack, root first, in the two columns; what UIKit shows of it is
    /// UIKit's. A push or pop within the detail is animated as a stack's is;
    /// a new detail replaces the last at once, as a hand-built split's does.
    /// `show(_:)` reveals a new detail under a list shown over it, and the
    /// list over the detail alone when the stack goes back to its root
    /// (LLP 1127 D6); collapsed, it pushes and pops N1. `relocated`: N1's
    /// top stays and shows another location. Returns whether the projection
    /// went through, including a stack already in place.
    @discardableResult
    func show(_ stack: [RouteController], animated: Bool, relocated: Bool = false, revealsDetail: Bool? = nil) -> Bool {
        self.stack = stack
        // UIKit is moving N1 between the columns: the router's stack shows once
        // the move rests (`NavigationHost.reconcileSplits`). Written now, the
        // columns would be set from the split's state before the move, and
        // UIKit, finding them changed, pushed the detail twice and asserted.
        if laysOutItself { return false }
        #if os(iOS)
        if pairedSearch?.placesResultsInDetail == true, searchInTransition { return false }
        #endif
        writing = true
        defer { writing = false }
        guard let root = stack.first else {
            keepTransition([])
            if !list.viewControllers.isEmpty, !write([], list, false) { return false }
            return Self.same(detail.viewControllers, [empty]) || write([empty], detail, false)
        }
        let rest = Array(stack.dropFirst())
        // Compare with the routes the columns hold, so a request kept during a move still reveals its detail, and so does
        // a detail the router keeps after refusing r1's Back
        let current = Array(held.dropFirst())
        let moved = relocated || list.stackRoutes.first !== root || !current.elementsEqual(rest, by: ===)
        let hadDetail = !current.isEmpty
        let column: [UIViewController] = [root] + (nested ? [detail] : [])
        if !Self.same(list.viewControllers, column), !write(column, list, false) { return false }
        let collapsed = controller.isCollapsed
        let revealDetail = revealsDetail ?? moved
        var showsPrimary = rest.isEmpty
        #if os(iOS)
        if paired {
            if revealDetail && !rest.isEmpty { searchState.collapseToPrimary = false }
            showsPrimary = showsPrimary || searchState.collapseToPrimary
        }
        #endif
        // The host's own detach is held only while the projection asks for the list over nested N1 (`listPop`)
        if !(collapsed && nested && showsPrimary) { detaching = false }
        if collapsed, nested, showsPrimary {
            // Let UIKit pop nested N1 with its routes and zoom still in place
            reveal(.primary, animated: animated)
            #if os(iOS)
            if needsResultsProjection { return false }
            #endif
            return true
        }
        #if os(iOS)
        let next = detailProjection(stack, expanded: !collapsed)
        guard prepareResults(for: next) else { return false }
        #else
        let next: [UIViewController] = rest.isEmpty ? [empty] : rest
        #endif
        let projected = next.compactMap { $0 as? RouteController }
        let writingDetail = !Self.same(detail.viewControllers, next)
        if !collapsed || !projected.isEmpty || writingDetail { keepTransition(projected) }
        if writingDetail {
            // Animate within N1 when it is nested or expanded. Expanded, a replacement over the
            // same base arrives as a push and a replacement of the base swaps in place.
            let arrives = !current.isEmpty && !current.contains { $0 === projected.last }
            let within = !current.isEmpty && !projected.isEmpty
                && NavigationRules.isPushOrPop(from: current.map(ObjectIdentifier.init), to: projected.map(ObjectIdentifier.init))
            #if os(iOS)
            let choosingResult = detail.topViewController is HeaderSearchResults && next.count > 1
            #else
            let choosingResult = false
            #endif
            let movesWithinDetail = collapsed ? nested && (within || arrives)
                : within || (arrives && projected.count > 1 && current.first === projected.first)
                    || choosingResult
            if movesWithinDetail, let top = projected.last, !current.contains(where: { $0 === top }), collapsed || projected.count > 1 {
                willPush(top, projected.count > 1 ? projected[projected.count - 2] : root)
            }
            #if os(iOS)
            let departingResults = detail.viewControllers.compactMap { $0 as? HeaderSearchResults }
                .first { result in !next.contains { $0 === result } }
            departingResults?.rememberAccessibilityFocus()
            #endif
            let installed = write(next, detail, animated && movesWithinDetail)
            #if os(iOS)
            if departingResults != nil {
                // Let the stack write unwind before the projection checks containment again.
                releasingResults = true
                DispatchQueue.main.async { [weak self] in self?.releasingResults = false }
                return false
            }
            #endif
            guard installed else { return false }
        }
        #if os(iOS)
        guard placeCompactResults(collapsed) else { return false }
        #endif
        // A write that made UIKit collapse or expand the split leaves the reveal to the pass after that move, which
        // projects again with the reveal still owed (`NavigationHost.reconcileSplits`)
        guard controller.isCollapsed == collapsed, !laysOutItself else { return false }
        if collapsed {
            // UIKit animates the push of N1 itself when it is outside N0
            if !rest.isEmpty, !nested, revealDetail { reveal(.secondary, animated: animated) }
        } else if moved || revealDetail {
            if !rest.isEmpty, revealDetail, overlaysDetail { reveal(.secondary, animated: animated) }
            if rest.isEmpty, hadDetail, controller.displayMode == .secondaryOnly { reveal(.primary, animated: animated) }
        }
        return true
    }

    /// N1's own transition for `rest`, the routes it holds: its base's zoom,
    /// prepared again when the base changes (expanded or collapsed), so that
    /// N0 never pushes or pops N1 with an earlier base's zoom, whose source
    /// may be gone; and none while N1 holds more than its base, so that N0's
    /// pop of N1 is its top's, as a pushed stack's pop from that top is.
    private func keepTransition(_ rest: [RouteController]) {
        #if os(iOS)
        guard #available(iOS 18.0, *) else { return }
        if rest.first !== transitionBase || rest.isEmpty {
            transitionBase = rest.first
            baseChanged(rest.first)
            baseTransition = detail.preferredTransition
        }
        detail.preferredTransition = rest.count == 1 ? baseTransition as? UIViewController.Transition : nil
        #endif
    }

    /// UIKit's `show(_:)`, animated as UIKit animates it only where `animated`
    /// (not under the agent's frozen clock, nor before the split's first frame).
    private func reveal(_ column: UISplitViewController.Column, animated: Bool) {
        if column == .primary, controller.isCollapsed, nested { armed = false; decided = nil; detaching = true }
        if animated { controller.show(column) } else { UIView.performWithoutAnimation { controller.show(column) } }
    }

    private static func same(_ held: [UIViewController], _ next: [UIViewController]) -> Bool { held.elementsEqual(next, by: ===) }

    /// After each layout: what shows is reported when it changed, and a move
    /// UIKit ended without a report may have come to rest.
    private func laidOut() {
        _ = listPop()
        mayRest()
        // N1 has shown beside the list, so the next fold follows UIKit's proposal
        if startDetailUnchosen, !adapting, !controller.isCollapsed, detail.viewIfLoaded?.window != nil { startDetailUnchosen = false }
        let now = Showing(collapsed: controller.isCollapsed, mode: controller.displayMode, nested: nested, material: material)
        guard now != told else { return }
        told = now
        DispatchQueue.main.async { [weak self] in self?.changed() }
    }

    /// UIKit crashes ("Layout requested for visible navigation bar") when a
    /// column's own push or pop runs as the split collapses or expands, in a
    /// plain app too. D23's call ends it at the question
    /// (`setViewControllers` with the column's own stack, unanimated). At a
    /// collapse a transition asked for but not begun would begin at UIKit's
    /// next layout with N1 nested, which crashes as well: it begins here,
    /// unanimated, so that the call ends it. That layout can run app
    /// delegates, which can end the transition and begin another: a
    /// replacement is tested afresh. At an expansion nothing is laid out: the
    /// layout runs UIKit's scheduled expansion inside its own question, which
    /// then traps ("expected scheduled transition"). A call can also start a
    /// transition in a column already tested, through the app's `didShow`
    /// (N1's end popping N1 off N0), so the columns are tested again until a
    /// round calls for none; each transition is called for once, as one the
    /// call does not end (an app's own interactive one) stays. A question
    /// asked meanwhile owns the move, and its own calls finish the columns
    /// (LLP 1127 D23).
    private func finishOwnTransitions(_ columns: [UINavigationController], beginUnbegun: Bool) {
        let question = questions
        let begun = NSHashTable<AnyObject>.weakObjects(), called = NSHashTable<AnyObject>.weakObjects()
        var calling = true
        while calling {
            calling = false
            for nav in columns {
                while questions == question, let transition = NavigationHost.pushOrPop(on: nav), !called.contains(transition) {
                    if beginUnbegun, transition.viewController(forKey: .to)?.viewIfLoaded?.window == nil, !begun.contains(transition) {
                        begun.add(transition)
                        UIView.performWithoutAnimation { nav.view.layoutIfNeeded() }
                        continue
                    }
                    called.add(transition)
                    calling = true
                    UIView.performWithoutAnimation { nav.setViewControllers(nav.viewControllers, animated: false) }
                }
                guard questions == question else { return }
            }
        }
    }
    /// Questions asked since the split was made, so that a question asked inside another's work owns the move.
    private var questions = 0

    /// One question's work, around its answer: the pops read, the columns' own transitions finished (a not-yet-begun
    /// one begun first only at a collapse), the pops read again for a swipe the call completed, and the answer. Once
    /// it returns, the move may rest. The first read is of the state before the move UIKit asks about, which UIKit's
    /// size class already announces (`beforeMove`): N0's begun pop of N1 that no call has reported yet is the
    /// person's, where once the split adapts N1's routes count as shown (`showsDetail`). It is not made while N0's own
    /// transition has not begun: N0's
    /// pop of N1 asked for in the question's turn is no pop, since UIKit cancels it as the split expands (LLP 1127
    /// D23), and the read after the call reads N1's own pops.
    private func asked<Answer>(finishing columns: [UINavigationController], beginUnbegun: Bool, _ answer: () -> Answer) -> Answer {
        questions &+= 1
        let listTransition = NavigationHost.pushOrPop(on: list)
        if listTransition == nil || listTransition?.viewController(forKey: .to)?.viewIfLoaded?.window != nil {
            beforeMove = true
            readPops()
            beforeMove = false
        }
        questionDepth += 1
        holdAdapting(until: controller.transitionCoordinator)
        defer {
            questionDepth -= 1
            mayRest()
        }
        finishOwnTransitions(columns, beginUnbegun: beginUnbegun)
        readPops()
        return answer()
    }

    /// The split reads adapting while `coordinator` is still its transition coordinator, which UIKit reports only
    /// while that transition runs (`questionRuns`). Its completion, where it queued one, tests rest again; where none
    /// is queued (`animate(alongsideTransition:completion:)` answers false), the pass after the move tests it on
    /// each turn it waits (`NavigationHost.waitForRest`).
    private func holdAdapting(until coordinator: UIViewControllerTransitionCoordinator?) {
        guard let coordinator, coordinator !== questionCoordinator else { return }
        questionCoordinator = coordinator
        coordinator.animate(alongsideTransition: nil) { [weak self] _ in self?.mayRest() }
    }

    // Collapsed, the detail is on top while N1 holds a route (LLP 1127 D3's
    // answer), wherever a presentation over the split was opened from.
    func splitViewController(_ svc: UISplitViewController,
                             topColumnForCollapsingToProposedTopColumn proposedTopColumn: UISplitViewController.Column) -> UISplitViewController.Column {
        // Collapsing, N0's own transition ends and then N1's
        asked(finishing: [list, detail], beginUnbegun: true) { collapseAnswer(proposedTopColumn) }
    }
    private func collapseAnswer(_ proposedTopColumn: UISplitViewController.Column) -> UISplitViewController.Column {
        columnsWillChange()
        #if os(iOS)
        if #available(iOS 26.0, *), let inspector, controller.viewController(for: .inspector) === inspector {
            controller.setViewController(nil, for: .inspector)
        }
        // UIKit's proposal stands (LLP 1127 D4), but for two answers of the app's: nothing selected, the list; the
        // search's results in front, the list they then cover, so that a fold keeps the search in front, the selected
        // detail behind it (LLP 1127.000 D3)
        let resultsInFront = pairedSearch.map { $0.open && searchState.primaryForeground && $0.results?.visible == true } ?? false
        #else
        let resultsInFront = false
        #endif
        // The start location's detail stays behind the list at the launch's first collapse, as after a fold UIKit
        // answered with the list (D12): no act or link chose it, so it shows once the split expands
        let startsOnList = startDetailUnchosen
        startDetailUnchosen = false
        let top: UISplitViewController.Column = projectedDetailTop == nil || resultsInFront || startsOnList ? .primary : proposedTopColumn
        #if os(iOS)
        if paired {
            pairedSearch?.preparePostureMove()
            searchState.beginOwnerMove()
            searchState.collapseToPrimary = top == .primary
            if pairedSearch?.placesResultsInDetail == true {
                stageDetail(searchState.committed.isEmpty ? stack : searchState.committed,
                            expanded: false, awaitingCommit: searchState.pop != nil)
            }
            changed()
            return top
        }
        #endif
        if top == .secondary { listWillBeCovered() }
        return top
    }
    func splitViewController(_ svc: UISplitViewController,
                             displayModeForExpandingToProposedDisplayMode proposedDisplayMode: UISplitViewController.DisplayMode) -> UISplitViewController.DisplayMode {
        // Expanding, N0's own transition ends and then N1's, neither laid out: N0's pop of N1 asked for in the
        // question's turn leaves N1 N0's child as UIKit moves it to its column, which crashes plain UIKit
        // (`UIViewControllerHierarchyInconsistency`) unless the call has ended it (LLP 1127 D23)
        asked(finishing: [list, detail], beginUnbegun: false) { expandAnswer(proposedDisplayMode) }
    }
    private func expandAnswer(_ proposedDisplayMode: UISplitViewController.DisplayMode) -> UISplitViewController.DisplayMode {
        columnsWillChange()
        #if os(iOS)
        if paired {
            pairedSearch?.preparePostureMove()
            searchState.collapseToPrimary = false
            searchState.beginOwnerMove()
            stageForExpansion()
            changed()
            return proposedDisplayMode
        }
        #endif
        return proposedDisplayMode
    }
    func splitViewController(_ svc: UISplitViewController, didHide column: UISplitViewController.Column) {
        #if os(iOS)
        guard #available(iOS 26.0, *), column == .inspector, closing == nil, !svc.isCollapsed else { return }
        DispatchQueue.main.async { [weak self] in if !svc.isShowing(.inspector) { self?.inspectorClosed() } }
        #endif
    }

    func splitViewControllerDidCollapse(_ svc: UISplitViewController) { mayRest() }
    func splitViewControllerDidExpand(_ svc: UISplitViewController) { mayRest() }
    func splitViewController(_ svc: UISplitViewController, willChangeTo displayMode: UISplitViewController.DisplayMode) {
        #if os(iOS)
        if paired {
            pairedSearch?.preparePostureMove()
            searchState.beginOwnerMove()
        }
        #endif
        if let coordinator = svc.transitionCoordinator { holdLayout(until: coordinator) }
        DispatchQueue.main.async { [weak self] in self?.changed() }
    }
}
#endif
