// @ref LLP 1008 §9 — Contract routes projected into UIKit's navigation
// controller. UIKit owns recognition, arbitration, progress and cancellation.
// A pop UIKit commits invokes the Contract back control
// (NavigationPopsIOS.swift); a swipe commits only when it completes. The bar
// a stack shows, what a route projects into it and when the app module's
// hatches run are LLP 1075.003's (NavigationBarIOS.swift, NativeHatches.swift).
#if os(iOS) || os(tvOS)
import UIKit
import ExactKit

final class NavigationHost: NSObject, UINavigationControllerDelegate, UIGestureRecognizerDelegate {
    weak var scrollsToTopSelection: UIScrollView?
    private weak var presenterRef: Presenter?
    /// The presenter while allocated; nil if UIKit or a queued block outlived it.
    var livePresenter: Presenter? { presenterRef }
    var presenter: Presenter { presenterRef! }
    /// The first frame's route, before a barless launch installs its navigation owner (NavigationBootIOS).
    var bootOwner: PlainTab?
    var bootOwnerReady: (() -> Void)?
    var bootOwnerWork: [() -> Void] = []
    var bootOwnerFallback: CFRunLoopObserver?
    var bootOwnerNotifications: [NSObjectProtocol] = []
    var transferringBootOwner: PlainTab?
    /// The selected tab's stack. An app's tab container can show a stack
    /// without appearance callbacks, so restart its reveal here.
    var primaryNavigation: UINavigationController? {
        didSet {
            guard primaryNavigation !== oldValue else { return }
            if changing { startRevealing() }
        }
    }
    var primaryRoutes: [RouteController] { primaryStacks.flatMap(\.stackRoutes).compactMap { $0 as? RouteController } }
    /// A list beside its detail: the primary stack as UIKit's split
    /// (SplitIOS.swift), its list's column `primaryNavigation`.
    var split: SplitIOS?
    weak var focusAcrossColumns: NodeView?
    var tabSplits: [UInt32: SplitIOS] = [:]
    /// The runner could not say whether the stack splits (`reshape`), and
    /// asks again on the main queue's next turn.
    var splitAskOwed = false
    /// The split rule main last heard (`splitRule`).
    var heardSplit: HeardSplit?
    private(set) var presentedNavigations: [UINavigationController] = []
    func isPresented(_ nav: UINavigationController?) -> Bool { presentedNavigations.contains { $0 === nav } }
    /// The theme's title ink each bar was last given (`titleInk`), held no
    /// longer than its bar.
    let titleInks = NSMapTable<UINavigationBar, UIColor>.weakToStrongObjects()
    let titleOpacity = TitleOpacityTracker()
    var modalNavigation: UINavigationController? { presentedNavigations.last }
    var navigation: UINavigationController? { modalNavigation ?? split?.front ?? primaryNavigation }
    /// The route on top of the stack in front: the one the person sees.
    var activeRoute: RouteController? { (navigation?.topViewController ?? bootOwner?.route ?? primaryPlain?.route) as? RouteController }
    private(set) var syncing = false
    /// Child lists, commands and the greatest published sequence held for the next projection.
    private var heldSync: Batch?
    /// The queued continuation owns `heldSync` after the synchronous pass limit.
    private var syncContinuation: DispatchWorkItem?
    private var syncYieldReported = false
    /// A pop UIKit committed with no call Exact heard is followed in the next turn (`followPopsNextTurn`).
    var followOwed = false
    /// What UIKit reported while it moved a split, for the pass after the move (LLP 1127 D23).
    let splitRest = SplitRest()
    /// A navigation-bar Back tap queued via `UINavigationItem.backAction` awaits its deferred turn.
    var backActionPending = false
    private var mounting = false
    private(set) weak var container: NodeView?
    private(set) var routeIDs: [UInt32] = []
    private(set) var controllers: [UInt32: RouteController] = [:]
    /// The removed routes UIKit still shows, whose views stay until it takes them away (`prepare`).
    let retiringRoutes = NSHashTable<RouteController>.weakObjects()
    /// Each route owner's logical children (the root's, each tabpanel's),
    /// while UIKit containment holds the route views (LLP 1075.003 §3.7).
    var logicalChildren: [UInt32: [UInt32]] = [:]
    /// Exact's tab container and its stacks by panel id; the tablist whose
    /// place its bar takes; the tab delegate Exact keeps and forwards.
    var tabController: UITabBarController? {
        // Give each container a proxy of its own, which holds the app's delegate for that container only
        didSet {
            guard tabController !== oldValue else { return }
            #if os(iOS)
            (oldValue as? TabController)?.mark.stop()
            #endif
            tabProxy?.host = nil
            tabProxy?.retire()
            tabProxy = tabController.map { tabs in
                let proxy = TabDelegateProxy()
                proxy.host = self
                proxy.fill(tabs) { [weak presenter = presenterRef] in presenter?.session?.log("hatch tabs: \($0)") }
                return proxy
            }
        }
    }
    /// What holds the tabs: Exact's tab controller, or a container the app's
    /// `tabContainer` hatch returned (LLP 1075.003 §3.6).
    var tabOwner: UIViewController? { didSet { tabOwnerTerm &+= 1 } }
    /// Advances whenever `tabOwner` is set, so a container's term ends when
    /// it leaves the tabs, even if the same container takes them again.
    private(set) var tabOwnerTerm = 0
    var tabsHatched = false, tabContainerAsked = false, routerTab = -1
    /// The router's tab's root route when a tap reselects it at that root,
    /// kept from `shouldSelect` to `didSelect` to scroll it to its top.
    weak var reselected: RouteController?
    /// The tab UIKit is selecting for a person: a tap on the bar, from UIKit's `shouldSelect` to its
    /// `didSelect`, which UIKit sends in one call with its selection between them and no transition
    /// coordinator, or a row of More's list, during More's `willShow`. UIKit selects it, so `syncTabs`
    /// does not, and the safe areas UIKit lays it out through are not reported until `followUIKit`.
    weak var tapping: UIViewController?
    /// The tab controller UIKit selected whose press `followSelection` made, so later calls for the same
    /// selection do not press it again while the router stays on the tab it was on.
    weak var selectionPressed: UIViewController?
    /// Each tab's controller by its panel id (PlainTabIOS): a navigation
    /// controller, or a plain tab.
    var tabStacks: [UInt32: UIViewController] = [:]
    /// UIKit's More as Exact last adopted it (iOS), held until the next (`adoptMore`).
    var adoptedMore: UINavigationController?
    /// Whether a sync is owed in the next turn (`syncNextTurn`).
    var resyncOwed = false
    var tabPanels: [UInt32] = []
    /// How many routes the selected stack declared at the last projection.
    private var selectedRouteCount = 0
    var adoptedTablist: UInt32?
    weak var hiddenSidebarFooter: NodeView?
    #if os(iOS)
    var sidebarFooterPane: MeasuredPaneView?
    weak var sidebarFooterHome: NodeView?
    /// The tab bar's accessory content while it holds the element the root
    /// tablist names (LLP 1075.003 §9.17).
    var tabAccessory: TabAccessoryContent?
    /// What a development build wrote about the root tablist's accessory.
    var tabAccessoryNoted: Set<String> = []
    /// A pass over the accessory is owed once the batch being applied ends.
    var tabAccessoryOwed = false
    /// Exact's container is going, to the app's `tabContainer` or with the tabs, and may show no accessory.
    var tabAccessoryHandingOff = false
    /// A pass over the accessory is running, and whether a call during it, from UIKit's callbacks, owes another.
    var tabAccessoryProjecting = false, tabAccessoryRerun = false
    #endif
    var tablistAppearanceNone = false
    /// Where the authored tablist was when its covers were last measured.
    var measuredTablist: CGRect?
    /// The root whose tablist last decided the bar, and whether Exact hid the
    /// bar: for a root's hidden tablist, or as a route that hides it by UIKit's
    /// flag came on top (iOS 18); Exact shows only a bar it hid (LLP 1075.003
    /// §3.7, amended).
    weak var tablistRoot: RouteController?
    var tablistHidBar = false
    /// The route whose wish the bar's kept hidden state last took (`followTabBarWish`). The same route shown again, as
    /// UIKit shows it after moving its tab between the bar and More, writes nothing, so a hatch's own write stands.
    weak var tabBarWishRoute: UIViewController?
    /// The transitions whose end runs what they held (`runHeld(after:)`), held weakly so that one gone without completing
    /// leaves the table
    let heldTransitions = NSHashTable<AnyObject>.weakObjects()
    /// A pushed route on top whose tablist changed while a transition ran over its stack: the bar follows it when the
    /// transition ends if it is the selected route then, and the next follow of another route drops it
    weak var tablistOwed: RouteController?
    var tabItems: [String] = []
    /// The tabs the items were last made from, made again when the size
    /// class (a path glyph's size) changes.
    var tabItemsSource: NavigationTabs?
    /// The bar's tint as last written as a value: the selected tab's own tint, light and dark; nil
    /// where the bar takes an accent as its tint.
    var tabTint: [[Double]]?
    /// The delegate Exact keeps in `tabController`'s slot, while there is one.
    private(set) var tabProxy: TabDelegateProxy?
    /// Each tab's `UITab`, in tab order, when Exact's container is built
    /// from them (TabsIOS.swift); empty for one built from `viewControllers`.
    var builtTabs: [AnyObject] = []
    /// What Exact added to its owner's `additionalSafeAreaInsets` for the
    /// boxes beside the routes, and that owner (`clearBesideRoutes`).
    var besideInsets = UIEdgeInsets.zero
    /// The nodes nested beside the tab panels that paint over the container (LLP 1083.000 D4).
    lazy var siblings = PanelSiblings(navigation: self)
    #if os(iOS)
    /// The bars' hosted items (LLP 1141.004 D3).
    lazy var barHosted = BarHosted(navigation: self)
    lazy var liftedNodes: any LiftedNodes = LiftedPair(siblings, barHosted)
    #endif
    weak var besideOwner: UIViewController?
    /// The ledger identity `besideInsets` was written under on `besideOwner` (LLP 1123 D11).
    var besideIdentity: ContributionsIOS.Identity?
    /// A context menu's commit pushes without the stack's animation: UIKit
    /// animates it (`.pop`, LLP 1021 §5.1). The selected route's key tells
    /// whether its press navigated. A route UIKit dropped as it moved its tab
    /// comes back without it too (`whileTabsChange`).
    var unanimated = false
    var crossFading = false
    func retires(_ controller: UIViewController) -> Bool { presenter.modalHost.retires(controller) }
    /// Whether a reselected tab's scroll to the top (`scrollToTop`) is
    /// UIKit's animated one: not under the agent's frozen clock, where Exact
    /// starts no UIKit animation, nor in a test outside an app's scene, where
    /// UIKit never moves an animated offset.
    var scrollsToTopAnimated = !ExactEnv.agentFreezes
    var activeKey: String? { container?.props["navigationKey"] }
    /// LLP 1075.003: each stack Exact built, by controller; what each shown
    /// bar covers of its route; the ownership changes already journaled;
    /// whether the hatches are being replayed for a cold launch's objects.
    var stacks: [ObjectIdentifier: NavigationStack] = [:]
    var stackCount = 0
    var covers: [UInt32: HostCover] = [:]
    #if os(iOS)
    /// The bars of the dialogs' sheets, by dialog (DialogBarIOS.swift).
    var dialogBars: [UInt32: DialogBar] = [:]
    #endif
    /// The covers the kernel was last told (`deliverCovers`), each route's local insets (LLP 1123 D9), and
    /// the clearance its scrollers' insets hold (D3, ClearanceIOS.swift).
    var delivered: [UInt32: HostCover] = [:], localInsets = LocalInsetsReport(), clearance: [ObjectIdentifier: ClearanceInset] = [:]
    var deliveringCovers = false, deliverAgain = false
    /// The chain of corrections the reports not yet told are told in, nil with none (`countReport`)
    var untoldChain: CoversChain?
    /// How many reports changed the covers, and the last of them whose answer the runtime has applied, or that a reset
    /// made moot: while one is owed, a position Exact carries waits for its layout (`writeCarriedScrollsWhenAnswered`)
    var coversReported = 0, coversAnswered = 0
    var coversAnswerOwed: Bool { coversAnswered < coversReported || (tabController as? TabController)?.left.covers == true }
    /// The report of the last header lifted (`coverLifted`): until the runtime's answer to it is applied, or a reset
    /// makes it moot (`coversAnswered`), a stack change waits, and `liftAnswered` gives it to UIKit then
    var liftReport = 0
    var liftHeld: Bool { coversAnswered < liftReport }
    /// Whether this boot's first batch looked for the tablist the boot
    /// covered (`adoptBootCover`); every boot covers its own.
    private(set) var bootCoverSeen = false
    var reportedDiagnostics: Set<String> = []
    var replayingHatches = false
    private var coversPending = false
    /// Whether the session's view last took the whole of its own for a bar.
    var tookWholeView = false
    /// A visible projection waits for a transition or a cover answer.
    var projectionHeld = false
    /// A modal route waited on a non-transition presentation or refusal and retries when it clears.
    var modalWaiting = false
    /// A refused write in the visible projection counts while its retry is active.
    var pendingSync: Bool { projectionHeld || stackWriteRefusals.values.contains { $0.visible && !$0.exhausted } }
    /// Whether another tab's stack write waits for a transition or a move UIKit runs there (`writable`, `runHeldSync`).
    var tabsHeld = false
    struct StackWriteRefusal {
        private struct Controller { weak var value: UIViewController? }
        private let held: [Controller]
        private let wanted: [Controller]
        let visible: Bool
        let difference: String
        var exhausted: Bool

        init(held: [UIViewController], wanted: [UIViewController], visible: Bool, difference: String, exhausted: Bool) {
            self.held = held.map { Controller(value: $0) }
            self.wanted = wanted.map { Controller(value: $0) }
            self.visible = visible
            self.difference = difference
            self.exhausted = exhausted
        }

        func matches(held: [UIViewController], wanted: [UIViewController]) -> Bool {
            self.held.elementsEqual(held) { $0.value === $1 } && self.wanted.elementsEqual(wanted) { $0.value === $1 }
        }
    }
    /// The latest refusal for each stack the current projection still owes.
    var stackWriteRefusals: [ObjectIdentifier: StackWriteRefusal] = [:]
    /// The refusal that used each stack's timer budget, kept across projections.
    var exhaustedStackWrites: [ObjectIdentifier: StackWriteRefusal] = [:]
    var stackWritesOwed: Bool { !stackWriteRefusals.isEmpty }
    /// A refused setter has a retry pending or running (`retryStackWrite`).
    var stackWriteRetry = false
    /// A tab resync, yielded projection or refused-write retry is scheduled.
    var syncScheduled: Bool { resyncOwed || syncContinuation != nil || stackWriteRetry }
    /// The press whose commit a deferred sync still owes (PressHandoffIOS).
    private weak var pendingPress: PressHandoff?
    /// A deferred projection, a removed owner or UIKit's disagreement with
    /// the router still owes a sync, even for a batch that only fills list rows.
    var syncOwed: Bool {
        if heldSync != nil || pendingSync || modalWaiting || tabsHeld || stackWritesOwed || changing || holdsAgentTargets || windowless
            || nativeMove == .ownerRemoved || !settled || splitAskOwed
            || primaryNavigation?.transitionCoordinator != nil || split?.inTransition == true
            || presentedNavigations.contains(where: { $0.transitionCoordinator != nil }) { return true }
        if nativeMove == .transition {
            guard !syncing, !resyncOwed, tapping == nil, !presenter.modalHost.inTransition,
                  !routerStacks.contains(where: routesInFlight), restDifference == nil else { return true }
            // UIKit finished the projected push or restored a cancelled pop.
            // Check once per transition, not once per row fill.
            nativeMove = .none
        }
        return false
    }
    /// A removed owner needs restoration even when the remaining stacks
    /// agree. A transition can finish exactly what was already projected.
    private enum NativeMove { case none, transition, ownerRemoved }
    private var nativeMove = NativeMove.none
    private var windowless = false, settled = false
    /// Syncs asked for, for tests.
    private(set) var syncCalls = 0
    /// The root key last journaled as matching no route, so a refusal is one
    /// line, not one per batch (LLP 1035.001 D6).
    private var refusedKey: String?
    /// The keys of the stack last shown, root first, through its selected route.
    private(set) var shownKeys: [String] = []
    /// The route selected in the root's place while its key matches none (D1).
    private(set) var fallbackKey: String?
    /// The key of the selected route: the root's, or while the root's
    /// matches no route, the route left selected of the stack last shown.
    var selectedKey: String? {
        guard let key = container?.props["navigationKey"] else { return nil }
        return key == refusedKey ? fallbackKey ?? key : key
    }

    init(presenter: Presenter) { self.presenterRef = presenter }

    /// The node a route is a child of in the tree, where UIKit holds its
    /// view elsewhere: the root or, with tabs, its tabpanel.
    func logicalParent(of route: NodeView) -> NodeView? {
        guard let owner = logicalChildren.first(where: { $0.value.contains(route.id) })?.key else { return nil }
        return owner == container?.id ? container : presenter.views[owner]
    }

    /// Logical child-list edits leave declared, retained routes inside their
    /// controllers; newly added or no-longer-declared nodes use normal mounting.
    /// A route's logical parent is the root or, with tabs, its tabpanel.
    func ownsContainment(of node: NodeView, under parent: NodeView) -> Bool {
        #if os(iOS)
        if searchOwns(node, under: parent) { return true }
        #endif
        return (parent === container || (parent !== container && logicalChildren[parent.id] != nil)) &&
            container?.props["navigationBack"] != nil &&
            node.props["navigationKey"] != nil && controllers[node.id]?.node === node
    }

    /// One batch's projection: the root, each stack's routes — one a tab
    /// (LLP 1075.003 §3.7), or the root's own — which stack holds the route
    /// the root names and where, and each stack's wanted controllers (the
    /// selected stack's prefix through that route; another tab's whole).
    struct Projection {
        let root: NodeView
        let tabs: NavigationTabs?
        let stacks: [[NodeView]]
        let at: Int, selected: Int
        let wanted: [[RouteController]]
        var routes: [NodeView] { stacks[at] }
        var chosen: [RouteController] { wanted[at] }
    }

    /// Put each route node back under its logical parent, before native
    /// ownership retires, so surviving content stays in the window.
    private func restoreLogicalChildren() {
        siblings.putAllBack()
        for (owner, ids) in logicalChildren {
            guard let parent = owner == container?.id ? container : presenter.views[owner] else { continue }
            for (index, node) in ids.compactMap({ presenter.views[$0] }).enumerated() where presenter.views[node.id] === node {
                node.movingRoute(into: parent.container) { parent.container.insertSubview(node, at: index) }
                presenter.regrid(node)
            }
        }
    }

    /// Resolve the declared route stacks once for both structural installation
    /// and later presentation. UIKit containment never becomes route state.
    private func projection(_ batch: Batch) -> Projection? {
        guard let root = presenter.root.subviews.first as? NodeView,
              root.props["navigationBack"] != nil else {
            // Retiring native ownership must not remove surviving content.
            // Restore the logical children before detaching the controller so
            // an editor remains in the same window through the handoff.
            if container != nil { restoreLogicalChildren() }
            reset(clearFocus: container != nil)
            return nil
        }
        if container !== root {
            // A fresh owner after unmount must preserve focus requested while
            // offscreen. Replacing an existing root still retires its command.
            reset(clearFocus: container != nil)
            container = root
            logicalChildren = [root.id: root.container.subviews.compactMap { ($0 as? NodeView)?.id }]
            // Fold this batch's lists again for a new root, known only from here, which the first install reads
            // while the batch is still being applied (`installInitialOwner`)
            foldChildren(batch)
        }
        // With tabs, each panel holds a stack; a panel seen for the first
        // time still holds its rows, and its children ops say the rest.
        let tabs = NavigationTabs.of(root, presenter)
        for panel in tabs?.panels ?? [] where logicalChildren[panel.id] == nil {
            logicalChildren[panel.id] = panel.container.subviews.compactMap { ($0 as? NodeView)?.id }
        }
        // The lists of the nodes that hold panels, whose children ops ran before they were known to (LLP 1083.000 D4)
        if tabs != nil { siblings.record(batch, holders: panelHolders) }
        let stacks = declaredStacks(tabs?.panels ?? [root])
        routeIDs = stacks.flatMap { $0.map(\.id) }
        // Every route left the tree (the root shows something else now): the
        // containers go with them, or their views — a removed route's frozen
        // snapshot among them — stay over the new content (mail F21).
        if routeIDs.isEmpty, primaryOwner != nil || bootOwner != nil || !presentedNavigations.isEmpty {
            presenter.session?.log("navigation: the root has no routes now; its containers are retired")
            reset(clearFocus: false)
            return nil
        }
        guard let (at, range) = select(in: stacks, root: root) else { return nil }
        let wanted = stacks.enumerated().map { index, routes in
            let panel = tabs?.panels[index].id
            var presented = false
            return (index == at ? Array(routes[range]) : routes).map { node -> RouteController in
                presented = presented || NavigationRules.presents(node.props["navigationPresentation"])
                let c = controllers[node.id] ?? RouteController(node)
                // The projected route keeps the page's scrolling when its root owns overflow.
                c.pageScrollAxes = root.scroll.map { ($0.scrollsX, $0.scrollsY) }
                c.usesPageViewport = !presented && (root.scrollView != nil || (!ExactEnv.authoredChrome && presenter.keyboardPolicy == "resizes-visual"))
                c.host = self
                c.panel = panel
                controllers[node.id] = c
                c.mount()
                return c
            }
        }
        return Projection(root: root, tabs: tabs, stacks: stacks, at: at, selected: range.upperBound - 1, wanted: wanted)
    }

    /// The routes each of `owners` holds in the tree, in order: a tab panel's, or the root's without tabs.
    private func declaredStacks(_ owners: [NodeView]) -> [[NodeView]] {
        owners.map { owner in
            (logicalChildren[owner.id] ?? []).compactMap { presenter.views[$0] }.filter { $0.props["navigationKey"] != nil }
        }
    }

    /// D1: the stack is the prefix through the route the root names; a key that names none leaves the stack alone,
    /// less the routes that left the tree (a closed sheet's), and says so once. Returns the selected stack's index
    /// among `stacks` and its routes' range, and keeps its keys and depth for Back (`shownKeys`).
    private func select(in stacks: [[NodeView]], root: NodeView) -> (at: Int, range: Range<Int>)? {
        let rootKey = root.props["navigationKey"] ?? ""
        let keys = { (routes: [NodeView]) in routes.map { $0.props["navigationKey"] ?? "" } }
        var selecting = rootKey
        if !stacks.contains(where: { keys($0).contains(rootKey) }) {
            if refusedKey != rootKey {
                refusedKey = rootKey
                presenter.session?.log("navigationKey \"\(rootKey)\" matches no route among the root's children or those of the tabpanels its tablist names; the stack is unchanged")
            }
            guard let survivor = NavigationRules.survivor(of: shownKeys, declared: stacks.map(keys)) else { fallbackKey = nil; return nil }
            selecting = survivor
        } else {
            refusedKey = nil
        }
        fallbackKey = selecting == rootKey ? nil : selecting
        guard let at = stacks.firstIndex(where: { NavigationRules.stack(routeKeys: keys($0), selected: selecting) != nil }),
              let range = NavigationRules.stack(routeKeys: keys(stacks[at]), selected: selecting) else { return nil }
        shownKeys = Array(keys(stacks[at])[range])
        selectedRouteCount = stacks[at].count
        return (at, range)
    }

    /// The router's selected stack as a held batch left it, before any presentation, read from the tree without
    /// mounting a route or writing UIKit; it keeps the route IDs, keys and depth that a Back the pass replays resolves
    /// its control and target by, as a projection does. Nil where the batch changed the root, which only its
    /// projection reads.
    func readRouterWhileHeld() -> [NodeView]? {
        guard let root = container, presenter.root.subviews.first === root, root.props["navigationBack"] != nil else { return nil }
        let stacks = declaredStacks(NavigationTabs.of(root, presenter)?.panels ?? [root])
        guard stacks.contains(where: { !$0.isEmpty }) else { return nil }
        routeIDs = stacks.flatMap { $0.map(\.id) }
        guard let (at, range) = select(in: stacks, root: root) else { return nil }
        let chosen = Array(stacks[at][range])
        let segments = NavigationRules.segments(presentations: chosen.map { $0.props["navigationPresentation"] })
        return segments.first.map { Array(chosen[$0]) } ?? chosen
    }

    // A background window stays mounted. UIKit can leave a push begun there unfinished through the next
    // activation, holding later route changes until the scene enters the foreground a second time.
    private func canAnimate(in view: UIView) -> Bool {
        guard let window = view.window, !PageFacts.hidden else { return false }
        return window.windowScene.map { $0.activationState == .foregroundActive } ?? true
    }

    private func installPrimary(_ p: Projection, first: [RouteController]) {
        guard primaryOwner == nil else { return }
        // Find the containing controller before installing our child.
        guard let parent = ViewPresentation.controller(for: p.root, layout: true) else { return }
        if let tabs = p.tabs {
            installTabs(p, tabs, first: first, in: parent)
            return
        }
        // The stack holds its first routes before its view enters the window,
        // as the tabs' stacks do (`installTabs`): UIKit shows a root's large
        // title collapsed when the stack was laid out in the window before it
        // had that root.
        tabPanels = []; adoptedTablist = nil; tablistAppearanceNone = false
        // A stack whose root route asks for the split, or that an iPad outside a tab admits unasked (`admitted`), is
        // the split's at every size (LLP 1127 D1, D2, D19); while the runner cannot say, the stack is installed
        // pushed, and asked again on the main queue's next turn (`reshape`)
        switch splitRule(first.first) {
        case .some(.some(let rule)): return installSplit(p, first: first, rule: rule, in: parent)
        case .none: askSplitNextTurn()
        case .some(.none): break
        }
        let nav = makeNavigation(first: first.first?.node)
        primaryNavigation = nav
        prepareRoutes(first, in: nav)
        nav.setViewControllers(first, animated: false)
        watchPops(nav)
        parent.addChild(nav)
        let mount = ownerMount(p.root)
        nav.view.frame = ownerFrame(nav, in: mount)
        nav.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        mount.addSubview(nav.view)
        nav.view.setPaintForeground(aboveAuthored: false)
        fitOwner()
        nav.didMove(toParent: parent)
    }

    /// Install containment before child frames. The batch's final sync
    /// projects held requests and can present sheets and flush focus.
    func installInitialOwner(_ batch: Batch) {
        guard bootOwner == nil else { return }
        guard primaryOwner == nil, !syncing, presenter.session?.view?.window != nil else { giveBackBootCover(); return }
        syncing = true
        defer { endBootTransfer(); syncing = false }
        guard let p = ApplyProfile.time("nav.projection", { projection(batch) }) else { giveBackBootCover(); return }
        // After the projection, whose first `reset` clears the covers.
        _ = adoptBootCover()
        #if os(iOS)
        if deferInitialOwner(p, batch: batch) { return }
        #endif
        let parts = NavigationRules.segments(presentations: p.routes[...p.selected].map { $0.props["navigationPresentation"] })
        ApplyProfile.time("nav.primary") { installPrimary(p, first: Array(p.chosen[parts[0]])) }
        ApplyProfile.time("nav.layout") { primaryOwner?.view.layoutIfNeeded() }
        // The content area the bar leaves reaches layout in this turn, before
        // the first frame (LLP 1075.003 Q3 (c)).
        ApplyProfile.time("nav.covers") { reportCovers() }
        refitForBars()
    }

    /// The root's tablist the runtime covered before the first layout,
    /// for the tab bar it expects to take its place (host/apple/src/closed.rs
    /// `cover_root_tablist`), becomes one of the presenter's covers, which
    /// `reportCovers` keeps while the bar shows and gives back otherwise.
    /// Once, at the first batch's install.
    private func adoptBootCover() -> Bool {
        guard !bootCoverSeen else { return false }
        bootCoverSeen = true
        guard let root = presenter.root.subviews.first as? NodeView,
              let tabs = presenter.rootTabs[root.id], tabs.covered, covers[tabs.tablist] == nil else { return false }
        covers[tabs.tablist] = .whole
        delivered[tabs.tablist] = .whole
        return true
    }

    /// No containers at the first batch: the tablist the boot covered is
    /// laid out again (`adoptBootCover`).
    private func giveBackBootCover() {
        if adoptBootCover() { reportCovers() }
    }

    /// The runtime restarts (`Presenter.reset`): its next boot covers the
    /// tablist again, for its first batch to adopt or give back.
    func rebooting() {
        bootCoverSeen = false; heardSplit = nil; heldSync = nil
        syncContinuation?.cancel(); syncContinuation = nil; syncYieldReported = false
        reportedDiagnostics.removeAll(); refusedKey = nil; titleOpacity.clear()
        #if os(iOS)
        dialogBars.removeAll()
        #endif
    }

    /// A native primary container coming or going changes the view the
    /// session takes (ExactViewIOS `fit`, LLP 1123 D1), whatever its bars
    /// show: lay it out again this turn.
    func refitForBars() {
        guard wantsWholeView != tookWholeView else { return }
        tookWholeView = wantsWholeView
        // Now, not at the layout: under `cover` or the agent's own size the
        // view's area does not change, and `fit` refits the owner only when it does.
        presenter.hostDocument(fixed: wantsWholeView)
        presenter.session?.view?.setNeedsLayout()
    }

    func sync(_ batch: Batch) {
        presenter.listRowDependencies = nil
        syncCalls += 1
        // Keep child lists for lifted nodes, commands for boot ownership and sequences for press attribution.
        // The next pass reads everything else from the tree.
        if syncing || syncContinuation != nil {
            var held = heldSync ?? Batch(ops: [], timers: false, motion: false, clock: nil, error: nil)
            held.ops.append(contentsOf: batch.ops.filter { $0.op == .children || $0.op == .command })
            held.sequence = max(held.sequence, batch.sequence)
            heldSync = held
            return
        }
        var next = batch
        // Apply work held during the initial install after the enclosing batch's ops
        if let held = heldSync {
            next.ops.append(contentsOf: held.ops)
            next.sequence = max(next.sequence, held.sequence)
            heldSync = nil
        }
        syncing = true
        defer {
            syncing = false
            if presenter.session?.view?.window != nil {
                settleScrollEdges()
                presenter.flushPendingFocus(); presenter.elementScrolls.flush()
            }
        }
        let passLimit = 8
        for _ in 0..<passLimit {
            syncProjection(next)
            #if os(iOS)
            endBootTransfer()
            #endif
            guard let held = heldSync else {
                syncYieldReported = false
                return
            }
            heldSync = nil
            next = held
        }
        heldSync = next
        let continuation = DispatchWorkItem { [weak self, weak presenter = presenterRef] in
            guard let self, let presenter, presenter.session?.state != .destroyed else { return }
            syncContinuation = nil
            guard let held = heldSync else { return }
            heldSync = nil
            sync(held)
        }
        syncContinuation = continuation
        DispatchQueue.main.async(execute: continuation)
        if !syncYieldReported {
            syncYieldReported = true
            presenter.session?.log("navigation: \(passLimit) synchronous projection passes left work to run on the main queue's next turn")
        }
    }

    private func syncProjection(_ batch: Batch) {
        tabsHeld = false
        stackWriteRefusals.removeAll()
        let window = presenter.session?.view?.window
        windowless = presenter.session != nil && window == nil
        // With no session (a presenter on its own) nothing is projected or owed.
        if presenter.session == nil { settled = true }
        guard window != nil else { return }
        nativeMove = .none; settled = false
        // While UIKit moves a split in the window, a batch writes nothing before the move rests, its teardown included
        if holdForSplitMove(batch) {
            owePress()
            return
        }
        guard let p = projection(batch) else {
            if bootOwner != nil || transferringBootOwner != nil { reset(clearFocus: false) }
            settled = true; return
        }
        #if os(iOS)
        if bootOwner != nil, updateBootOwner(p, batch: batch) { return }
        #endif
        followHeld()
        // Follow by the next turn a pop UIKit committed that no call has reported yet (its `willShow` is still to
        // come); until then its tab is not written (`routesInFlight`)
        if !poppedByUIKit().isEmpty { followPopsNextTurn() }
        let root = p.root, wanted = p.chosen
        // A presentation whose route a logical ancestor's `display: none`
        // hides is not presented, nor is any above it: its sheet is out of
        // the document's tree, which no longer hides it (LLP 1123 D2)
        let segments = NavigationRules.segments(presentations: p.routes[...p.selected].map { $0.props["navigationPresentation"] })
        var parts = Array(segments.enumerated().prefix { $0.offset == 0 || !logicallyHidden(wanted[$0.element.lowerBound].node) }.map(\.element))
        reshape(p)
        installPrimary(p, first: Array(wanted[parts[0]]))
        if let tabs = p.tabs {
            for (index, panel) in tabs.panels.enumerated() {
                if let tab = tabStacks[panel.id] as? PendingTab, tab.children.isEmpty, !p.wanted[index].isEmpty {
                    tab.install(makeTabStack(panel.id, base(p.wanted[index]), navigation: tab.navigation))
                }
            }
            let nextSplit = tabSplits[tabs.panels[p.at].id]
            #if os(iOS)
            if split !== nextSplit { split?.pairedSearch?.prepareCoverMove() }
            #endif
            split = nextSplit
            if let split {
                if let answer = splitRule(p.chosen.first) {
                    split.rule = answer
                    split.listNode = answer?.list
                } else {
                    askSplitNextTurn()
                }
            }
        }
        #if os(iOS)
        if let split, let first = wanted.first, split.searchOwner !== first {
            if splitSearchTransition {
                projectionHeld = true
                owePress()
                scheduleSplitProjection()
                return
            }
            split.setSearchOwner(first, children: searchChildIDs(of: first.node))
            prepareRoutes([first], in: split.list)
        }
        #endif
        let inspecting = inspectorRoute(parts, wanted)
        if inspecting != nil { parts = Array(parts.prefix(1)) }
        // Before any hold: the press whose batch opened the detail selects its row
        if let split { creditPresses(split, batch: batch.sequence, stack: wanted[parts[0]].map(\.node)) }
        // The other tabs' stacks, the selected tab and its items (LLP 1075.003 §3.7).
        if p.tabs != nil { syncTabs(p, sequence: batch.sequence) }
        // Initial content draws before a presentation covers it.
        if parts.count > 1, let session = presenter.session, session.firstDrawMs == nil { return }
        let covered = searchCovered(by: Array(wanted[parts[0]]),
                                     pressed: presenter.pressHandoff?.working == true || pendingPress.map { $0 === presenter.pressHandoff } == true)
        #if os(iOS)
        if let split, let search = split.pairedSearch {
            let stack = Array(wanted[parts[0]])
            notePairedCommit(in: split, stack: stack, presented: inspecting != nil || parts.count > 1)
            if splitSearchTransition || split.searchState.pop != nil || split.searchState.followingResultsBack || presenter.modalHost.inTransition {
                projectionHeld = true
                owePress()
                scheduleSplitProjection()
                return
            }
            if split.searchState.reveal?.activation == .primary, split.searchState.reveal?.revision == routerRevision,
               search.controller.isActive || search.open {
                search.close()
                projectionHeld = true
                owePress()
                scheduleSplitProjection()
                return
            }
            if (inspecting != nil || parts.count > 1) && presenter.modalHost.routes.isEmpty {
                search.prepareCoverMove()
                split.searchState.beginOwnerMove()
            }
        }
        #endif
        guard !changing, !presenter.modalHost.inTransition, covered?.presenting != true else {
            projectionHeld = true
            // The split's own transition (`show(_:)`, a rotation) ends where no stack's delegate hears it
            if let transition = split?.controller.transitionCoordinator { runHeld(after: transition) }
            owePress()
            refreshScrollEdgesInTransition()
            reportCovers()
            return
        }
        projectionHeld = false
        modalWaiting = false
        // The press a deferred sync is owed to: what this sync presents or
        // pushes is that press's work, and it is owed again if this defers too.
        let owed = pendingPress.flatMap { $0 === presenter.pressHandoff ? $0 : nil }
        pendingPress = nil
        owed?.syncing = true
        defer {
            owed?.syncing = false
            owed?.pending = false
            if pendingSync { owePress(owed) }
            owed?.settle()
        }
        covered?.resign()
        let boundaries = parts.dropFirst().map { wanted[$0.lowerBound].node }
        let mounted = presenter.modalHost.routes
        if inspecting == nil { placeInspector(nil) }
        let common = zip(boundaries, mounted).prefix {
            $0.0 === $0.1.node && $0.0.props["navigationPresentation"] == $0.1.kind
        }.count
        // Mount the destination under a departing presentation before starting
        // dismissal, so its editor can accept the batch's focus handoff.
        let primary: UIViewController? = primaryPlain ?? primaryNavigation
        let owners = [primary].compactMap { $0 } + presentedNavigations
        var held = false
        for index in 0...common where index < owners.count {
            let wantedStack = Array(wanted[parts[index]])
            if index == 0, let split {
                let animated = index == owners.count - 1 && mounted.count == boundaries.count && !ExactEnv.agentFreezes && !unanimated && !crossFading && canAnimate(in: split.controller.view)
                #if os(iOS)
                if let search = split.pairedSearch {
                    let state = split.searchState
                    let reveals = state.reveal.map { wantedStack.count > 1 && $0.revision == routerRevision } ?? false
                    if reveals {
                        state.primaryForeground = false
                        search.discardPostureEditing()
                        if split.controller.isCollapsed && !split.nested {
                            search.prepareCoverMove()
                            state.beginOwnerMove()
                        }
                    }
                    if syncSplit(split, wantedStack, animated: animated, reveal: reveals) { held = true }
                    else { state.reveal = nil }
                    if reveals && !split.controller.isCollapsed && split.showsList && search.editor.isFirstResponder { search.resign() }
                    if reveals || splitSearchTransition
                        || (!state.draining && search.hasDeferredPostureRestore && exposesSearchOwner(search)) {
                        scheduleSplitProjection()
                    }
                    continue
                }
                #endif
                if syncSplit(split, wantedStack, animated: animated) { held = true }
                continue
            }
            // Show the router's tab's route when it is a plain tab (PlainTabIOS)
            guard let nav = owners[index] as? UINavigationController else {
                setRoutes(wantedStack, in: owners[index])
                owners[index].view.layoutIfNeeded()
                continue
            }
            let stack = wantedStack
            // Write a stack with a transition UIKit runs there (or left there, off screen) once it is over; one that
            // holds the routes already is projected now
            if let transition = nav.transitionCoordinator, !nav.stackRoutes.elementsEqual(stack, by: ===) {
                held = true
                runHeld(after: transition)
                refreshScrollEdgesInTransition(in: nav.stackRoutes.compactMap { $0 as? RouteController })
                continue
            }
            prepareRoutes(stack, in: nav)
            // Compare and write only the routes: under More, UIKit's list stays before them (`stackFront`)
            let routes = nav.stackRoutes
            if !routes.elementsEqual(stack, by: ===) {
                // UIKit lays an arriving route out as it is given the stack: a lifted
                // header must have left the layout by then (`coverLifted`).
                if liftHeld {
                    held = true
                    continue
                }
                // @ref LLP 1038 D6 — a tab change swaps immediately. A replacement within one stack
                // whose new top was not on it (a finished screen giving way to its result) arrives
                // as UIKit's own push, rather than cutting.
                let pushOrPop = NavigationRules.isPushOrPop(from: routes.map(ObjectIdentifier.init), to: stack.map(ObjectIdentifier.init))
                let arrives = stack.count > 1 && routes.first === stack.first
                    && !routes.contains { $0 === stack.last }
                #if os(iOS)
                // A route pushed from a source zooms from it (ZoomPushIOS).
                if (pushOrPop || arrives), stack.count > 1, let top = stack.last, !nav.viewControllers.contains(where: { $0 === top }) {
                    prepareZoomPush(top, beneath: stack[stack.count - 2])
                }
                #endif
                let animated = (pushOrPop || arrives) && index == owners.count - 1 && mounted.count == boundaries.count
                    && !ExactEnv.agentFreezes && !unanimated && !crossFading && canAnimate(in: nav.view)
                    && !cutsByItsPart(from: routes, to: stack, in: nav)
                guard writeStack(nav.stackFront + stack, in: nav, animated: animated, visible: true) else { continue }
                lastTransition = "idle"
                // A press that pushed may hand its control's focus to the arriving route's first autofocus (PressHandoffIOS).
                if (pushOrPop && stack.count > routes.count) || arrives { presenter.pressShows(stack.last?.node) }
            }
            ApplyProfile.time("nav.layout") { layoutNavigation(nav) }
        }
        projectionHeld = held
        if !pendingSync { unanimated = false }
        if mounted.count > common {
            projectionHeld = true
            presenter.modalHost.closeTop()
            return
        }
        if let inspecting, !held { placeInspector(inspecting, animated: !ExactEnv.agentFreezes && !unanimated) }
        if boundaries.count > mounted.count, let background = modalNavigation ?? primaryOwner, let owner {
            let part = parts[mounted.count + 1], route = wanted[part.lowerBound].node
            func waitForOwner() {
                modalWaiting = true
                if let transition = owner.transitionCoordinator ?? owner.presentedViewController?.transitionCoordinator {
                    transition.animate(alongsideTransition: nil) { [weak self, weak presenter = presenterRef] _ in
                        DispatchQueue.main.async { [weak self, weak presenter] in
                            guard let self, presenter != nil else { return }
                            self.presentationCleared()
                        }
                    }
                }
            }
            guard presenter.modalHost.canPresent(from: owner, route: route) else { waitForOwner(); return }
            // The sheet mounts its own navigation (`ModalHost.present`)
            let nav = makeNavigation(first: route)
            nav.view.frame = root.bounds
            presentedNavigations.append(nav)
            prepareRoutes(Array(wanted[part]), in: nav)
            nav.setViewControllers(Array(wanted[part]), animated: false)
            presenter.pressShows(wanted[part].last?.node) // a route pushed in the sheet as it opens
            watchPops(nav)
            layoutNavigation(nav)
            let preceding = part.lowerBound > 0 ? wanted[part.lowerBound - 1].node : nil
            guard presenter.modalHost.present(route, navigation: nav, from: background,
                                              preceding: preceding, owner: owner) else {
                retireNavigation(nav, preserving: false)
                nav.setViewControllers([], animated: false)
                for controller in wanted[part] { controller.held = false }
                waitForOwner()
                return
            }
            projectionHeld = held || boundaries.count > mounted.count + 1
        }
        // A presented navigation fills its sheet; the primary owner the root,
        // which no presentation resizes (LLP 1123 D1)
        let left = leaveToTabsChange { $0.layout = true }
        if !left { layOutOwner() }
        for (id, c) in controllers where !routeIDs.contains(id) { end(c) }
        controllers = controllers.filter { routeIDs.contains($0.key) }
        presenter.modalHost.updatePermissions()
        if p.tabs != nil { replayTabs() }
        // Before the covers, run the edge passes owed (a route hatch's selection may owe some), unless a transition holds them
        runOwedScrollEdges()
        reportCovers()
        refitForBars()
        // A route that left every stack gives its block back (LLP 1123 D2)
        if !left {
            #if os(iOS)
            publishSplitSearch()
            #endif
            presenter.owners.publish()
        }
        settled = true
        // Read each search's results again once UIKit has shown what the stacks now hold
        DispatchQueue.main.async { [weak self, weak presenter = presenterRef] in
            guard let self, presenter != nil else { return }
            settleSearches()
        }
    }

    /// A route's controller leaves for good: its header paints again and the
    /// route hatch hears `routeEnded` (LLP 1075.003 §3.2).
    private func end(_ c: RouteController) {
        c.releasePage()
        #if os(iOS)
        projectBottomToolbar(c, in: nil)
        barHosted.show([], in: c)
        barHosted.ended(c)
        #endif
        if let header = c.lifted { header.isHidden = false; c.lifted = nil }
        c.scoped?.isHidden = false
        c.scoped = nil
        for node in c.barNodes { node.isHidden = false }
        c.barNodes = []
        for id in c.barPictures { presenter.views[id]?.drawnByBar = false }
        c.barPictures = []
        guard c.hatched else { return }
        c.hatched = false
        presenter.session?.natives.routeHatch(.ended, controller: c, navigation: nil, scroll: nil, key: c.key, dataset: c.node.props["dataset"])
    }

    /// At a cold launch the module loads a turn after first pixel (LLP
    /// 1075.003 Q3 (c)): each hatch runs once for every object already live,
    /// stacks first, in the order they were built.
    func replayHatches() {
        guard presenter.session?.natives.hatchesConnected == true else { return }
        replayingHatches = true
        defer { replayingHatches = false }
        for nav in allNavigations { hatchNavigation(nav) }
        replayTabs()
        // Prepare plain tabs' routes too: their route hatches have not run either
        for stack in primaryStacks + presentedNavigations {
            prepareRoutes(stack.stackRoutes.compactMap { $0 as? RouteController }, in: stack)
            layoutNavigation(stack)
        }
        reportCovers()
        refitForBars()
    }

    /// UIKit changed a route's safe area: lay out its content in this call.
    func coversChanged() {
        // sync reports the final containment below; intermediate safe areas
        // belong to the controller the route is leaving. An arrangement's pass
        // loses nothing in a press: a pane it hides or shows changes its block,
        // whose batch syncs.
        guard !syncing, tapping == nil, !coversPending else { return }
        coversPending = true
        presenter.afterBatch { [weak self, weak presenter = presenterRef] in
            guard let self, presenter != nil else { return }
            coversPending = false
            reportCovers()
        }
    }

    /// What presents a sheet: the last sheet, else the primary owner's
    /// parent — with tabs the tab controller's, never a tab's own stack.
    var owner: UIViewController? { presenter.modalHost.owner ?? primaryOwner?.parent }
    /// The controller Exact installed under the root: the tab container, or
    /// the one stack.
    var primaryOwner: UIViewController? { tabOwner ?? split?.controller ?? primaryNavigation }
    /// The controllers whose chrome takes the document's direction (`Presenter.turnChrome`).
    var chromeOwners: [UIViewController] { [primaryOwner, bootOwner, transferringBootOwner].compactMap { $0 } }

    func willMount() { mounting = true }

    func mounted() {
        mounting = false
        sync(Batch(ops: [], timers: false, motion: false, clock: nil, error: nil))
    }

    func unmounted() {
        mounting = false
        let root = container, logical = logicalChildren
        reset(clearFocus: false)
        // Release controller containment while preserving the actual nodes.
        // Offscreen batches now reconcile their ordinary logical child list.
        guard let root, presenter.views[root.id] === root else { return }
        for (owner, ids) in logical {
            guard let parent = owner == root.id ? root : presenter.views[owner] else { continue }
            for (index, node) in ids.compactMap({ presenter.views[$0] }).enumerated() where presenter.views[node.id] === node {
                node.movingRoute(into: parent.container) { parent.container.insertSubview(node, at: index) }
                presenter.regrid(node)
            }
        }
    }

    /// Keep the handoff until the deferred projection runs. Use `owed`
    /// when retrying that press's work, or the press dispatching now.
    /// A newer press takes over the debt.
    private func owePress(_ owed: PressHandoff? = nil) {
        guard let press = owed ?? presenter.pressHandoff.flatMap({ $0.working ? $0 : nil }) else { return }
        if pendingPress !== press { pendingPress?.pending = false; pendingPress?.settle() }
        press.pending = true
        pendingPress = press
    }

    /// After the runtime's answer to a lifted header's cover: a stack change
    /// still held, as when the answer moved nothing, is given to UIKit.
    func liftAnswered() {
        guard !liftHeld, !syncing, pendingSync else { return }
        projectionHeld = false
        modalWaiting = false
        resync()
    }

    /// A search's bar has moved into search: a write that waited for it runs (`sync`).
    func searchPresented() {
        guard pendingSync else { return }
        projectionHeld = false
        sync(Batch(ops: [], timers: false, motion: false, clock: nil, error: nil))
    }

    func modalDidDismiss() {
        // A presentation or dismissal ended: run the edge passes that a selection made during it owes, when no sync is pending
        guard pendingSync else { return settleScrollEdges() }
        projectionHeld = false
        modalWaiting = false
        sync(Batch(ops: [], timers: false, motion: false, clock: nil, error: nil))
        presenter.syncModal()
    }

    func presentationCleared() {
        guard modalWaiting || pendingSync else { return }
        modalWaiting = false
        if pendingSync {
            modalDidDismiss()
        } else {
            sync(Batch(ops: [], timers: false, motion: false, clock: nil, error: nil))
            presenter.syncModal()
        }
    }

    /// Retire only the named owner; a late completion cannot remove its
    /// successor or the retained owner beneath it.
    func retireNavigation(_ controller: UIViewController, preserving: Bool) {
        guard let nav = controller as? UINavigationController, isPresented(nav) else { return }
        presentedNavigations.removeAll { $0 === nav }
        // A presentation gone (UIKit's own dismissal included): the next
        // batch syncs, whatever it holds, so a route still declared returns.
        nativeMove = .ownerRemoved
        retireStack(nav)
        if !preserving {
            nav.willMove(toParent: nil)
            nav.view.removeFromSuperview()
            nav.removeFromParent()
        }
    }

    /// The removed editor stays in its outgoing presentation while UIKit
    /// dismisses it.
    func preserveModalContent(in parent: UIViewController) -> UIViewController? {
        guard let nav = presentedNavigations.first(where: { $0.parent === parent }) else { return nil }
        let frame = nav.view.convert(nav.view.bounds, to: parent.view)
        parent.view.insertSubview(nav.view, at: 0)
        nav.view.setPaintForeground(false)
        nav.view.frame = frame
        nav.view.accessibilityElementsHidden = true
        return nav
    }

    /// Focus waits through installation and push/pop unless it targets the arriving route.
    /// `clock settle` observes the asynchronous part under platform timing.
    var defersFocus: Bool { changing || syncing || mounting }
    var inTransition: Bool { defersFocus || pendingSync || splitAskOwed }

    /// An explicit focus request may reach the arriving screen once UIKit mounts it, except a push in a non-fullscreen modal (CoreAutoLayout crashes updating a split keyboard mid-push on iOS 27).
    func isArriving(_ node: NodeView) -> Bool {
        guard node.headerField == nil, !syncing, !mounting, modalNavigation == nil || presenter.modalHost.presentation == "fullscreen", let navigation, let transition = pushOrPop(on: navigation),
              let route = transition.viewController(forKey: transition.isCancelled ? .from : .to) as? RouteController else { return false }
        return presenter.authored(node, inside: route.node)
    }

    /// How the last transition ended, for the agent's `state.navigation`: `completed` once a pop, a swipe's
    /// included, reached the router (`followPops`, `transitionEnded`), `cancelled` for a swipe that returned,
    /// `idle` once Exact writes a change the app asked for.
    var lastTransition = "idle"
    /// Whether UIKit is pushing or popping the stack navigation follows while
    /// it is on screen, from the transition's first frame through `didShow`
    /// (before `willShow` registers the coordinator's completion), or moving
    /// a route of the router's selected stack (`routesInFlight`): a pop it
    /// committed that the router has not followed yet, a swipe under way, or
    /// More's pop to its list. A transition on a stack off screen does not
    /// count: a tab tapped in the turn of its pop leaves the coordinator
    /// there until the tab shows again (LLP 1075.003 §9.16), and a write to
    /// that stack waits for it (`writable`).
    var changing: Bool {
        navigation.map { $0.viewIfLoaded?.window != nil && pushOrPop(on: $0) != nil } ?? false || routesInFlight(selectedStack)
            || split.map { $0.inTransition && $0.controller.viewIfLoaded?.window != nil } ?? false
    }
    /// More's own push or pop on screen, of a plain tab it shows (`PlainTab`), which `changing` does not read: More's
    /// wrapper is no stack navigation follows
    var moreChanging: Bool {
        #if os(iOS)
        guard let more, more.viewIfLoaded?.window != nil else { return false }
        return pushOrPop(on: more) != nil
        #else
        return false
        #endif
    }
    var hasInteractiveTransition: Bool { allNavigations.contains { $0.transitionCoordinator?.isInteractive == true } }

    /// A push or pop, or any stack's controller transition, including a sheet presentation.
    var transitioning: Bool {
        // A rotation's or resize's coordinator moves no controller: not one.
        changing || ([primaryNavigation, split?.detail].compactMap { $0 } + presentedNavigations).contains { $0.transitionCoordinator?.viewController(forKey: .from) != nil }
    }
    /// For `state.navigation` (LLP 1035.002 D2): the route the root names,
    /// UIKit's stack by key, and the transition's phase — observations.
    func observation() -> [String: Any] {
        // Scope Back to its container: Duo places the control outside the navigation bar
        // A split's Back is in N0's bar collapsed, and in N1's over its own routes expanded
        let bar = modalNavigation == nil ? split?.backBar : nil
        let nativeBack: String? = {
            if let more = moreListBack { return more.isNavigationBarHidden ? nil : primaryOwner?.view.accessibilityIdentifier }
            guard let nav = bar?.nav ?? navigation, nav.viewIfLoaded?.window != nil, !nav.isNavigationBarHidden,
                  bar?.depth ?? nav.viewControllers.count > 1, canInvokeBack else { return nil }
            let owner: UIViewController? = nav === primaryNavigation && split == nil ? primaryOwner : nav
            return owner?.view.accessibilityIdentifier
        }()
        let routes: [UIViewController]? = modalNavigation == nil ? split?.shown : nil
        var stack = (routes ?? navigation?.viewControllers ?? primaryPlain?.stackRoutes ?? []).compactMap { ($0 as? RouteController)?.key }
        #if os(iOS)
        if pairedSearch?.placesResultsInDetail == true { stack = shownKeys }
        #endif
        let transition: [String: Any] = ["interactive": navigation.flatMap { pushOrPop(on: $0)?.isInteractive } == true || (modalNavigation == nil && split?.interactiveTransition == true),
                                         "phase": changing || pendingSync || presenter.modalHost.inTransition ? "in-progress" : lastTransition]
        let root = container ?? presenter.root.subviews.first as? NodeView
        let top = navigation?.topViewController as? RouteController
        return ["route": root?.props["navigationKey"] ?? NSNull(), "stack": stack, "transition": transition,
                "nativeBack": nativeBack ?? NSNull(), "barHeight": InspectionValue.r2((bar?.nav ?? navigation)?.navigationBar.bounds.height ?? 0),
                "contentScroller": top.flatMap { contentScroller(of: $0).map { Int($0.id) } } ?? NSNull(),
                "collapseScroller": top?.collapseScroll.map { Int($0.id) } ?? NSNull(),
                "arrangedScrollers": top.map { arrangementScrollers(in: $0, top: true).map { Int($0.id) } } ?? []]
    }

    /// Whether a route or a logical ancestor of it (`eventParent`) is
    /// `display: none`.
    func logicallyHidden(_ route: NodeView) -> Bool {
        presenter.logicalAncestry(of: route).prefix { $0 !== presenter.root }
            .contains { ($0 as? NodeView)?.style["display"]?.string == "none" }
    }

    /// The key of the route a view is mounted under, for `layout <node>`
    /// (LLP 1035.002 D1) — an observation of UIKit's containment.
    func routeKey(containing view: UIView, layout: Bool = false) -> String? {
        #if os(iOS)
        if let results = pairedSearch?.results, let root = results.root, view.isDescendant(of: root) || view === root {
            return results.owner?.key
        }
        #endif
        return ViewPresentation.controllers(for: view, layout: layout).compactMap { ($0 as? RouteController)?.key }.first
    }

    func isInactiveRoute(containing view: UIView, layout: Bool = false) -> Bool {
        if searchCovers(view) { return true }
        guard let selected = selectedKey,
              let key = routeKey(containing: view, layout: layout) else { return false }
        // A split's list beside its detail is live; the detail under the list
        // over it, and the columns under a sheet, show and are not (LLP 1127 D5)
        #if os(iOS)
        if let split, split.paired, key == split.searchOwner?.key { return !split.searchState.primaryExposed }
        #endif
        // The detail UIKit keeps behind the folded list is out of sight (LLP 1127 D12)
        if self.split?.kept.contains(where: { $0.key == key }) == true { return true }
        let split = splitShown
        if split.beside.contains(where: { $0.key == key }) { return false }
        if split.under.contains(where: { $0.key == key }) { return true }
        return key != selected
    }

    /// Where each pop recognizer's first touch went down, in its view. A
    /// pan's translation at `shouldBegin` leaves out the travel before it
    /// recognized: a real touch from x = 1 read as starting at 30, past the
    /// 20-point edge, and over a `swiperight` row the pop was refused (LLP
    /// 1080.000 §11). The edge rule judges where the finger landed.
    /// Keyed weakly: a retired stack's recognizers take their entries with them.
    let popTouchDown = NSMapTable<UIGestureRecognizer, NSValue>.weakToStrongObjects()

    func navigationController(_ navigationController: UINavigationController, willShow viewController: UIViewController, animated: Bool) {
        guard livePresenter != nil else { return }
        #if os(iOS)
        if let split, split.paired, split.holds(navigationController) {
            splitWillShow(in: split, from: navigationController, to: viewController)
            if let transition = pushOrPop(on: navigationController) {
                transition.animate(alongsideTransition: { [weak presenter = presenterRef] _ in presenter?.paintVisibleText() })
                startRevealing()
            }
            if !split.writing && !split.adapting { scheduleSplitProjection() }
            return
        }
        #endif
        // Follow a pop UIKit committed (its Back button, a tap on the selected tab, More's pop to its list) as it
        // begins, before the call's other work; a swipe commits only at its end
        if navigationController.transitionCoordinator?.initiallyInteractive != true { followPops() }
        if navigationController === more { followMore(viewController, animated: animated) }
        // A column's call while UIKit moves its split records its transition's end for the pass after the move, and
        // does nothing else: what follows here paints, lays out and writes, which inside D23's call runs UIKit's
        // scheduled expansion early (LLP 1127 D23)
        if adaptingSplit(holding: navigationController) != nil {
            if let transition = pushOrPop(on: navigationController), transition.viewController(forKey: .to) === viewController {
                let swipe: Swipe? = transition.initiallyInteractive ? popSource(transition, on: navigationController) : nil
                endingSwipe(transition, on: navigationController) { [weak self, weak presenter = presenterRef, weak navigationController] cancelled in
                    guard let self, presenter != nil, let navigationController else { return }
                    transitionEnded(navigationController, swipe: swipe, cancelled: cancelled)
                }
            }
            return
        }
        // Run a sync this stack's transition held at its end, whichever stack navigation follows by then, after the
        // end of a swipe this call follows (below), whose Back comes first: a nested stack (a collapsed split's detail
        // column) has no coordinator left in its transition's completion, so the held sync would write the stack first
        defer { navigationController.transitionCoordinator?.animate(alongsideTransition: nil) { [weak self, weak presenter = presenterRef] _ in if presenter != nil { self?.runHeldSync() } } }
        guard follows(navigationController) else { return }
        HostLog.note(presenter.session, {
            let by = navigationController.transitionCoordinator?.isInteractive == true ? "the edge swipe" : "UIKit or the app"
            return "navigation: willShow \((viewController as? RouteController)?.key ?? "?") (\(animated ? "animated" : "unanimated"), by \(by))"
        }())
        // The route coming into view was out of the window while it was
        // covered, so no scroll asked for its text; paint what shows of it
        // as the transition starts, not when the reader next scrolls.
        navigationController.transitionCoordinator?.animate(alongsideTransition: { [weak presenter = presenterRef] _ in presenter?.paintVisibleText() })
        // @ref LLP 1038 D6/D11; LLP 1035.001 D2 — a cancelled swipe calls
        // willShow again for its source, in the transition already begun.
        guard let transition = pushOrPop(on: navigationController), transition.viewController(forKey: .to) === viewController else { return }
        // A swipe, UIKit's own: the router follows at its end, so Observe's
        // render mark is this transition's first frame, unless it is
        // cancelled. A pop UIKit commits at once was followed above.
        if !syncing, navigationController.transitionCoordinator?.initiallyInteractive == true {
            NavigationMarks.shared.platformBeganShowing()
            transition.animate(alongsideTransition: nil) { context in
                if context.isCancelled { NavigationMarks.shared.platformCancelled() }
            }
        }
        // As the swipe begins: an update may remove its source's node while
        // the finger is down
        let swipe: Swipe? = transition.initiallyInteractive ? popSource(transition, on: navigationController) : nil
        if let split, split.detail === navigationController, let key = inspectorKey,
           (transition.viewController(forKey: .from) as? RouteController)?.key ==
            NavigationRules.poppedTop(selected: key, inspecting: key, shownKeys: shownKeys) {
            split.closeInspector(along: transition)
        }
        endingSwipe(transition, on: navigationController) { [weak self, weak presenter = presenterRef, weak navigationController] cancelled in
            guard let self, presenter != nil, let navigationController else { return }
            transitionEnded(navigationController, swipe: swipe, cancelled: cancelled)
        }
        #if os(iOS)
        crossFlights(transition, to: viewController, in: navigationController)
        #endif
        // That paints what shows as it starts. A swipe reveals the route a
        // strip at a time, and painting stopped there until the swipe ended
        // (a back swipe showed the list's top half, then its bottom half).
        // Paint each frame's newly revealed text until the transition is over.
        startRevealing()
    }

    private func startRevealing() {
        guard !FrameClock.shared.wants(self) else { return }
        FrameClock.shared.want(self, .navigationReveal, rate: FrameClock.full(on: presenter.viewport.window?.screen)) { [weak self, weak presenter = presenterRef] _ in
            guard let self, presenter != nil else { return }
            self.revealTick()
        }
    }

    private func revealTick() {
        guard changing else { stopRevealing(); return }
        presenter.paintVisibleText()
    }

    private func stopRevealing() {
        FrameClock.shared.drop(self)
    }

    func navigationController(_ navigationController: UINavigationController, didShow viewController: UIViewController, animated: Bool) {
        guard livePresenter != nil else { return }
        #if os(iOS)
        if let split, split.paired, split.holds(navigationController) {
            observeSplitPop(in: split, from: navigationController, to: viewController)
            if !split.writing { scheduleSplitProjection() }
            return
        }
        #endif
        // Leave a column of a split UIKit is moving or about to move: its routes show as a step of that move, and laying
        // its bars out now can assert (`SplitIOS.laysOutItself`). A pop in it is not lost: one UIKit committed was
        // followed as it began (`willShow`), and a swipe is followed at its own end
        if columnLayoutHeld(navigationController) {
            // Inside the move, the pops it showed are read for the pass that follows it (`reconcileSplits`)
            if adaptingSplit(holding: navigationController) != nil { recordPops() }
            return
        }
        followPops()
        if navigationController === more {
            followSelection(showing: viewController)
            if declineMoreRow(viewController) { return }
            // More's list shows, which no route's view is in: report the covers, which put back what was lifted over the
            // panels (LLP 1083.000 D4), whether More's Back, its swipe or a second tap on More popped to it; not within a
            // sync that writes More's stack, which reports them at its end from the whole projection
            if !syncing, viewController === navigationController.viewControllers.first { reportCovers() }
        }
        guard follows(navigationController), navigationController.topViewController === viewController else {
            // Run the sync a transition held when a stack navigation does not follow reports its end: More's pop to
            // its list, or a stack shown again after its pop ended off screen (LLP 1075.003 §9.16)
            runHeldSync()
            return
        }
        HostLog.note(presenter.session, "navigation: didShow \((viewController as? RouteController)?.key ?? "?")")
        // An animated push or pop ends in its coordinator's completion
        guard pushOrPop(on: navigationController) == nil else { return }
        transitionEnded(navigationController, swipe: nil, cancelled: false)
    }

    /// An interactive pop's source and the stack's depth before it began.
    typealias Swipe = (node: NodeView, key: String, depth: Int)

    /// A push or pop of the stack navigation follows is over: a swipe that
    /// completed reaches the router (LLP 1035.001 D2), and the deferred work
    /// runs. One on a stack navigation stopped following (another tab was
    /// selected, or the stacks were reset) is not navigation's.
    func transitionEnded(_ navigationController: UINavigationController, swipe: Swipe?, cancelled: Bool) {
        // Ended while UIKit moves its split, inside D23's call included, or before the pass after a move has replayed
        // what it recorded: the pass completes it
        if adaptingSplit(holding: navigationController) != nil || splitRecordsPending {
            return recordTransitionEnd(navigationController, swipe: swipe, cancelled: cancelled)
        }
        // Finish the departed search field while its authored handlers still exist
        if !cancelled, follows(navigationController) {
            for route in poppedByUIKit() where pops(route, on: navigationController) {
                // Its edit can end during a later move of the split: the end is tested again then, in the swipe's act
                let carried = CarriedAct(in: presenter.session)
                if route.search?.endEditing(completion: { [weak self, weak presenter = presenterRef, weak navigationController] in
                    guard let self, presenter != nil, let navigationController else { return }
                    carried.run { self.transitionEnded(navigationController, swipe: swipe, cancelled: cancelled) }
                }) == true { return }
            }
        }
        completeTransition(navigationController, swipe: swipe, cancelled: cancelled)
    }

    private func completeTransition(_ navigationController: UINavigationController,
                                    swipe: Swipe?, cancelled: Bool) {
        guard follows(navigationController), let viewController = navigationController.topViewController else { return }
        if nativeMove != .ownerRemoved { nativeMove = .transition }
        stopRevealing()
        // The route a pop took away keeps its block until it leaves the stack (LLP 1123 D2); a swipe's act ends once
        // this sample is told
        defer {
            presenter.owners.awaitSample(presenter.session?.carryAct())
            presenter.owners.publish()
        }
        defer {
            // Tree updates during UIKit's transition retain their latest
            // intent. Apply it once the native stack is available again.
            runHeldSync()
            #if os(iOS)
            if !syncing { reconcileBackHistory(in: navigationController) }
            #endif
            let left = leaveToTabsChange {
                $0.fit = true
                $0.input = true
            }
            if !left { presenter.session?.view?.fit() }
            presenter.syncModal()
            // What the settled route shows has pixels (the swipe may have
            // left a band of it unpainted, or a cancelled pop the source).
            presenter.paintVisibleText()
            if !left {
                presenter.flushPendingFocus(); if navigationController === modalNavigation { presenter.syncAccessibility() }
                presenter.elementScrolls.flush()
            }
            #if os(iOS)
            presenter.syncScrollsToTop() // the route now on top owns the status-bar tap
            #endif
            // Settled on a stack's root: once UIKit has finished the
            // transition (its own bar restoration included), a root whose
            // arrival no projection has handled yet reconciles the bar with
            // its tablist (§3.7).
            DispatchQueue.main.async { [weak self, weak presenter = presenterRef, weak navigationController] in
                guard let self, let presenter, presenter.session?.state != .destroyed else { return }
                if let navigationController { settleTablist(navigationController) }
                settleSearches()
                presenter.menus.resumeAfterRouteDismissal()
            }
            // At rest: a large title's insets are sampled now (§9.10).
            coversChanged()
            #if os(iOS)
            presenter.resolveStatusBar(settled: true)
            #endif
        }
        // A cancelled pop performed no Back, whatever the app did to its source meanwhile
        if cancelled {
            lastTransition = "cancelled"
            return
        }
        guard let swipe else {
            followPops()
            return
        }
        // Press Back once for a swipe, while its source is still the selected route, or for the route that replaced
        // it in place while the finger was down: then the source's node is gone and the app's stack is as deep as it
        // was when the swipe began (LLP 1035.001 D2)
        let sourceKey = presenter.views[swipe.node.id] === swipe.node ? swipe.key : nil
        let sourceReplaced = sourceKey == nil && selectedRouteCount == swipe.depth
        // While the inspector's column shows the selected route, a swipe in the detail takes the detail's top and
        // the inspector's route above it (LLP 1127 D14)
        let selected = selectedKey ?? ""
        let topKey = NavigationRules.poppedTop(selected: selected, inspecting: poppingInspectorKey, shownKeys: shownKeys)
        let dispatches = (viewController as? RouteController).map {
            NavigationRules.dispatchesBack(shownKey: $0.key, rootKey: topKey, sourceKey: sourceKey,
                                           sourceReplaced: sourceReplaced, modalActive: presenter.modalHost.inTransition)
        } ?? false
        guard dispatches else {
            followPops()
            return
        }
        for route in poppedByUIKit() where pops(route, on: navigationController) { route.held = false }
        lastTransition = "completed"
        if let to = NavigationRules.beneathPoppedTop(selected: selected, inspecting: poppingInspectorKey, shownKeys: shownKeys) {
            goBack(from: selected, to: to)
        } else {
            goBack()
        }
    }

    /// A stack Exact retired: its delegate slot leaves Exact, and its handle
    /// goes.
    func retireStack(_ nav: UINavigationController) {
        let id = ObjectIdentifier(nav)
        stackWriteRefusals.removeValue(forKey: id)
        exhaustedStackWrites.removeValue(forKey: id)
        unwatchPops(nav)
        guard let stack = stacks.removeValue(forKey: id) else { return }
        stack.proxy.host = nil
        stack.proxy.retire()
        guard stack.hatched else { return }
        _ = presenter.session?.natives.navigationHatch(nav, built: false, showsBar: stack.showsBar, label: stack.label)
    }

    func reset(clearFocus: Bool = true) {
        stopRevealing()
        retireBeside()
        #if os(iOS)
        retireBootOwner()
        #endif
        unanimated = false
        presenter.modalHost.reset()
        for nav in presentedNavigations { retireNavigation(nav, preserving: false) }
        for c in controllers.values { end(c) }; titleOpacity.clear()
        #if os(iOS)
        barHosted.reset()
        #endif
        retireTabs()
        #if os(iOS)
        tabAccessoryNoted = []
        #endif
        retireSplit()
        heardSplit = nil
        if let primaryNavigation { retireStack(primaryNavigation) }
        // An open dialog's header its sheet's bar stands for stays covered (DialogBarIOS.swift), and a pane a native
        // arrangement hides.
        #if os(iOS)
        let kept = dialogBarCovers.merging(arrangedCovers) { _, whole in whole }
        #else
        let kept: [UInt32: HostCover] = [:]
        #endif
        if covers != kept || delivered != kept || !localInsets.wanted.isEmpty {
            // Clearing the covers or local insets changes them as a report does, and is answered as one
            if covers != kept || !localInsets.wanted.isEmpty { countReport() }
            covers = kept; localInsets.wanted = [:]
            presenter.afterBatch { [weak self, weak presenter = presenterRef] in
                guard let self, presenter != nil else { return }
                deliverCovers()
            }
        }
        primaryNavigation?.willMove(toParent: nil)
        primaryNavigation?.view.removeFromSuperview()
        primaryNavigation?.removeFromParent()
        primaryNavigation = nil
        container = nil
        logicalChildren = [:]
        shownKeys = []; fallbackKey = nil
        refitForBars()
        for controller in controllers.values { presenter.pressHandoff?.drop(controller.node) } // reset: no route of a press stays
        controllers.removeAll()
        routeIDs = []
        projectionHeld = false
        backActionPending = false
        modalWaiting = false
        pendingPress?.pending = false; pendingPress?.settle(); pendingPress = nil
        lastTransition = "idle"; reselected = nil; tabsHeld = false
        stackWriteRefusals.removeAll()
        exhaustedStackWrites.removeAll()
        if clearFocus { presenter.cancelPendingFocus() }
        #if os(iOS)
        scrollsToTopSelection?.scrollsToTop = false
        scrollsToTopSelection = nil
        #endif
        // The routes no stack holds now give their blocks back (LLP 1123 D2)
        presenter.owners.publish()
    }
}
#endif
