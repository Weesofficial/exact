// @ref LLP 1075.003 §3.7 — Exact's tab container on iOS: a
// `UITabBarController` with one controller per tab: a split when requested on iPad,
// a navigation controller for a tab that can push or show a header,
// a plain one for a tab that shows one fixed route with no header
// (PlainTabIOS.swift).
// Each tab's stack is kept as the router keeps it (LLP 1038 §7's "one
// navigation owner per tab"), so a scroll offset, a draft or a pushed screen
// survives a switch. The authored `tablist` supplies the items — a symbol
// over a label, its `-fill` symbol when selected — and takes no room, or
// that of what UIKit keeps at the page's bottom where the author wrote rows
// between the panels and it (TabBarRoomIOS.swift). A tap on the bar is UIKit's (`TabDelegateProxy`): on another
// tab, Exact presses that tab's authored tab inside `shouldSelect`, so the
// router follows; on the selected tab above its root, UIKit pops the stack,
// which the router follows as a Back. Under the agent
// the authored tablist paints and the bar stays hidden. A tab not yet
// selected has no routes: the runner builds a tab when it is first selected,
// as UIKit loads a tab's view, or when More's list is about to show its row
// (LLP 1075.003 §9.14). Which tabs a root has is NavigationTabs.swift's;
// what a tab shows, TabFace.swift's.
#if os(iOS) || os(tvOS)
import UIKit
import ExactKit

/// The tab delegate Exact keeps (LLP 1075.003 §3.7): UIKit selects unless the
/// app's delegate or the router declines (`mayShow`), and the router follows
/// what UIKit selected (`followUIKit`); what Exact does not implement goes
/// straight to the app's delegate. Each call goes to the app's delegate it
/// came to, even when Exact's handling retires the container.
final class TabDelegateProxy: ForwardingDelegate, UITabBarControllerDelegate {
    private weak var hostRef: NavigationHost?
    var host: NavigationHost? {
        get { hostRef?.livePresenter != nil ? hostRef : nil }
        set { hostRef = newValue }
    }
    var app: UITabBarControllerDelegate? { appDelegate as? UITabBarControllerDelegate }

    func tabBarController(_ tabs: UITabBarController, shouldSelect controller: UIViewController) -> Bool {
        if app?.tabBarController?(tabs, shouldSelect: controller) == false { return false }
        // A container built from `UITab`s asks `shouldSelectTab` (TabsIOS.swift)
        guard host?.builtTabs.isEmpty != false else { return true }
        return host?.mayShow(tabs, controller) ?? true
    }

    func tabBarController(_ tabs: UITabBarController, didSelect controller: UIViewController) {
        let app = self.app
        if host?.builtTabs.isEmpty != false { host?.followUIKit(tabs) }
        app?.tabBarController?(tabs, didSelect: controller)
    }

    #if os(iOS)
    func tabBarController(_ tabs: UITabBarController, willBeginCustomizing controllers: [UIViewController]) {
        app?.tabBarController?(tabs, willBeginCustomizing: controllers)
        // (An app's native code can have an image of its own come to the bar)
        (tabs as? TabController)?.mark.watch(tabs) { [weak host, weak tabs] in
            host?.tabController === tabs && host?.livePresenter?.session?.natives.hasAppModule == false
        }
    }

    /// More's Edit moved tabs between the bar and More, and UIKit their
    /// routes with them (`syncNextTurn`).
    func tabBarController(_ tabs: UITabBarController, didEndCustomizing controllers: [UIViewController], changed: Bool) {
        let app = self.app
        (tabs as? TabController)?.mark.stop()
        if changed { host?.syncNextTurn() }
        app?.tabBarController?(tabs, didEndCustomizing: controllers, changed: changed)
    }
    #endif
}

extension NavigationHost {
    /// Every stack Exact built: the tabs' in tab order (or the one), then
    /// the sheets'.
    var allNavigations: [UINavigationController] {
        primaryStacks.compactMap { $0 as? UINavigationController } + presentedNavigations
    }

    /// Whether Exact's tab bar shows: not under the agent's own chrome,
    /// which sees the authored tablist (LLP 1021 D4's one presentation).
    package var tabBarShows: Bool { tabController != nil && tabOwner === tabController && !ExactEnv.authoredChrome && !tablistAppearanceNone }
    /// Whether the app's own `tabContainer` hatch owns the tabs (neither Exact's
    /// `UITabBarController` nor its drawn container for >5 `appearance="none"` tabs).
    var hasAppTabContainer: Bool { tabController == nil && tabOwner != nil && !(tabOwner is DrawnTabContainer) }
    private static func needsDrawnTabContainer(_ tabs: NavigationTabs) -> Bool {
        tabs.tablist.wrote("appearance") && tabs.tablist.style["appearance"]?.string == "none" && tabs.panels.count > 5
    }
    /// Whether UIKit's tab bar stands for `node`: a root tab, or what it holds, while the bar shows.
    func tabBarStands(for node: NodeView) -> Bool {
        guard tabBarShows, let tabs = container.flatMap({ NavigationTabs.of($0, presenter) }) else { return false }
        return tabs.tabs.contains { node === $0 || node.isDescendant(of: $0) }
    }

    /// What a tab other than the selected one holds: its stack up to its
    /// first presentation. A sheet is presented only over the selected tab;
    /// another tab's stays the router's until that tab is selected again.
    func base(_ stack: [RouteController]) -> [RouteController] {
        Array(stack[NavigationRules.segments(presentations: stack.map { $0.node.props["navigationPresentation"] })[0]])
    }

    /// Build the stacks, a stack a panel, and what holds them, before any
    /// child is laid out: the app's container when its module, already
    /// connected, returns one; else Exact's tab controller.
    func installTabs(_ p: Projection, _ tabs: NavigationTabs, first: [RouteController], in parent: UIViewController) {
        tabPanels = tabs.panels.map(\.id)
        routerTab = p.at
        // Read from the plan which tabs need a navigation controller, so a tab not built yet gets its controller;
        // assume one where the plan gives no answer
        let kernel = presenter.rootTabs[p.root.id]
        let needsNavigation = Dictionary(zip(kernel?.panels ?? [], kernel?.navigation ?? []), uniquingKeysWith: { $1 })
        let navs = ApplyProfile.time("nav.tabs.stacks") {
            tabs.panels.enumerated().map { index, panel in
                let routes = index == p.at ? first : base(p.wanted[index])
                let navigation = needsNavigation[panel.id] ?? true
                let owner: UIViewController
                if UIDevice.current.userInterfaceIdiom == .pad, !ExactEnv.authoredChrome, routes.isEmpty,
                   kernel?.possibleSplits.contains(panel.id) == true {
                    owner = PendingTab(navigation: navigation)
                } else {
                    owner = makeTabStack(panel.id, routes, navigation: navigation)
                }
                tabStacks[panel.id] = owner
                return owner
            }
        }
        split = tabSplits[tabPanels[p.at]]
        primaryNavigation = split?.list ?? (navs[p.at] as? UINavigationController)
        ApplyProfile.time("nav.tabs.items") { syncItems(tabs) }
        let owned = askTabContainer(tabs, selected: p.at)
        tabContainerAsked = presenter.session?.natives.hatchesConnected == true
        let authored = tabs.tablist.wrote("appearance") && tabs.tablist.style["appearance"]?.string == "none"
        tablistAppearanceNone = authored
        let holder: UIViewController = ApplyProfile.time("nav.tabs.container") { owned ?? {
            if authored && navs.count > 5 {
                let drawn = DrawnTabContainer()
                drawn.setViewControllers(navs, selected: p.at)
                return drawn
            }
            let container = TabController()
            container.host = self
            if #available(iOS 18.0, tvOS 18.0, *), buildsTabs(tabs) {
                buildTabs(container, navs, tabs, unsaid: kernel?.unsaid ?? false, selected: p.at)
            } else {
                container.setViewControllers(navs, animated: false)
                container.selectedIndex = p.at
            }
            tabController = container
            if ExactEnv.authoredChrome || tablistAppearanceNone { hideTabBar(container) }
            // A path's glyph is sized by the idiom and the size class: the items again as either changes (and
            // once the bar is in its window, whose traits it then has).
            container.tabBar.registerForTraitChanges([UITraitUserInterfaceIdiom.self, UITraitHorizontalSizeClass.self]) { [weak self, weak presenter = livePresenter] (_: UITabBar, _: UITraitCollection) in
                guard let self, presenter != nil else { return }
                resyncTabItems()
            }
            // A width becoming regular on an iPad makes the bar the floating one, which the stack's wish then hides.
            // A size class change on either axis moves tabs between the bar and More, their routes with them, which
            // the routes' moves report (`moved(into:)`, LLP 1075.003 §9.16); a sync in the next turn follows them and
            // builds the rows a More list on screen gains.
            container.registerForTraitChanges([UITraitHorizontalSizeClass.self, UITraitVerticalSizeClass.self]) { [weak self, weak presenter = livePresenter] (tabs: TabController, previous: UITraitCollection) in
                guard let self, presenter != nil else { return }
                let now = tabs.traitCollection
                // (Only an iPad's bar changes with the width, between floating and not)
                if previous.horizontalSizeClass != now.horizontalSizeClass, now.userInterfaceIdiom == .pad { refollowTabBarWish() }
                // Skip the change UIKit reports as the container enters or leaves a window, from or to unspecified
                if tabs.hasKnownSizeClassChange(from: previous) { syncNextTurn() }
            }
            #if os(iOS)
            // Only bars with more than five tabs use UIKit's More controller; reading
            // `moreNavigationController` otherwise eagerly constructs a UIMoreListController.
            if navs.count > 5 { adoptMore(container.moreNavigationController) }
            #endif
            return container
        }() }
        tabOwner = holder
        ApplyProfile.time("nav.tabs.mount") { mount(holder, in: parent, at: p.root) }
        tint(tabs.tablist)
        // Kept under the agent too, where the authored tablist shows in the
        // bar's place: a real touch refuses it (LLP 1080.000 D7).
        adoptedTablist = tabs.tablist.id
        if owned == nil, presenter.session?.natives.hatchesConnected == true, let container = tabController {
            presenter.session?.natives.tabsHatch(container, event: 0)
            tabsHatched = true
        }
        let ownerKind = owned.map { "the app's \(type(of: $0))" } ?? (holder is DrawnTabContainer ? "a drawn tab container" : "a UITabBarController")
        presenter.session?.log("navigation: \(navs.count) tabs in \(ownerKind)\(ExactEnv.authoredChrome ? " (the authored tablist shows)" : "")")
    }

    private func mount(_ holder: UIViewController, in parent: UIViewController, at root: NodeView) {
        parent.addChild(holder)
        if holder.view.accessibilityIdentifier == nil {
            holder.view.accessibilityIdentifier = "exact-navigation-\(UUID().uuidString)"
        }
        // Sized before it enters the window, where UIKit lays it out.
        let mount = ownerMount(root)
        holder.view.frame = ownerFrame(holder, in: mount)
        holder.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        mount.addSubview(holder.view)
        holder.view.setPaintForeground(aboveAuthored: false)
        fitOwner()
        holder.didMove(toParent: parent)
    }

    /// The module's `tabContainer`, when it is connected: the app's own
    /// container for these tabs' controllers, or nil.
    private func askTabContainer(_ tabs: NavigationTabs, selected: Int) -> UIViewController? {
        guard let natives = presenter.session?.natives, natives.hatchesConnected, natives.hasTabHatches else { return nil }
        let names = tabs.panels.map { $0.props["id"] ?? "" }
        return natives.tabContainerHatch(names: names, nodes: tabs.tabs.map(\.id), selected: selected, controllers: tabPanels.compactMap { tabStacks[$0] }) as? UIViewController
    }

    /// At a cold launch the module connects after first pixel: Exact's tab
    /// controller hears `tabs`, then `tabContainer` may take its stacks into
    /// the app's own container; the content moves once (LLP 1075.003 Q3 (c)).
    /// A sheet presented over the tabs keeps the controller it was presented
    /// from: the app's container takes their place once nothing is presented
    /// (each batch asks again until then).
    func replayTabs() {
        guard let container = tabController, let natives = presenter.session?.natives, natives.hatchesConnected else { return }
        if !tabsHatched {
            tabsHatched = true
            natives.tabsHatch(container, event: 0)
        }
        guard !tabContainerAsked, presenter.modalHost.routes.isEmpty, !presenter.modalHost.inTransition, presentedNavigations.isEmpty,
              let root = self.container, let tabs = NavigationTabs.of(root, presenter), let parent = container.parent else { return }
        tabContainerAsked = true
        // The stacks go without Exact's clearance for the rows above the tablist's room (LLP 1083.000 D4), and get none until
        // they have moved; when Exact's container keeps them, the next pass gives it back
        releaseRowStacks()
        // Offer the stacks in place: a container the hook returns takes them from Exact's, as UIKit moves any
        // child. Emptying Exact's first would lose its bar's selection: a tab bar controller emptied and filled
        // again keeps its selected index but shows no tab selected (iOS 26 and 27).
        guard let owned = askTabContainer(tabs, selected: routerTab) else {
            siblings.rowStacksHeld = false
            let navs = tabPanels.compactMap { tabStacks[$0] }
            if !restoreBuiltTabs(container, navs), container.viewControllers?.count != navs.count {
                presenter.session?.log("hatch: tabContainer took the tabs' stacks but returned no container; Exact's has them back")
                container.setViewControllers(navs, animated: false)
                container.selectedIndex = max(0, routerTab)
            }
            return
        }
        #if os(iOS)
        // The app's container holds no accessory of Exact's, and the hatch hears the end of Exact's after its last
        // write; no pass claims one there meanwhile, and the block may go back as soon as the row is back home
        tabAccessoryHandingOff = true
        releaseTabAccessory(animated: false, publish: false)
        // The release's UIKit calls reach only the covers, which retire no tabs; the handoff ends if they ever do
        guard tabController === container, self.container === root else {
            tabAccessoryHandingOff = false
            siblings.rowStacksHeld = false
            return
        }
        #endif
        natives.tabsHatch(container, event: 1)
        // Release More with Exact's container. The routes UIKit moved into it go first to their tab's own controller,
        // which the app's container now shows; a plain tab More showed is the app's container's already
        let heldInMore = moreTab != nil
        if let more, let tab = moreTab, let own = tabStack(tab) as? UINavigationController {
            setRoutes(more.stackRoutes.compactMap { $0 as? RouteController }, in: own)
        }
        if let more, primaryNavigation === more { primaryNavigation = tabStack(routerTab) as? UINavigationController }
        releaseMore()
        tablistRoot = nil
        tablistOwed = nil
        tablistHidBar = false
        container.willMove(toParent: nil)
        container.view.removeFromSuperview()
        container.removeFromParent()
        tabController = nil
        tabOwner = owned
        siblings.rowStacksHeld = false
        mount(owned, in: parent, at: root)
        #if os(iOS)
        tabAccessoryHandingOff = false
        #endif
        presenter.owners.publish()
        if heldInMore { syncNextTurn() }
        presenter.session?.log("hatch: the app's \(type(of: owned)) holds the tabs; the content moved after the first frame")
    }

    /// An intent of a tab container the app owns (`ExactTabContents.back`,
    /// `open`, `select`; LLP 1075.003 §3.6): 0 its Back, the platform's Back
    /// of the stack in front as the agent's `back` takes it (`agentBack`);
    /// 1 open `text` as a URL that arrived from the system
    /// (`ExactSession.openURL`); 2 press the authored tab whose index is
    /// `text`, as the bar's item presses it.
    /// Queued on the hatch act queue, it runs on a later turn and only in the
    /// term of the container that sent it. False when it cannot be queued:
    /// Exact's own container, a URL that is empty, over 64 KB or that
    /// `URL(string:)` does not parse (such as one with a malformed host), a
    /// full queue. Its refusals name a URL as `urlName` does.
    func tabIntent(_ kind: UInt32, _ text: String) -> Bool {
        guard hasAppTabContainer else { return false }
        let term = tabOwnerTerm
        switch kind {
        case 0:
            return presenter.elements.later("tabs", "back()") { [weak self, weak presenter = livePresenter] in
                guard let self, let presenter, inTerm(term) else { return }
                if inTransition || presenter.modalHost.inTransition { return backRefused("a transition is running") }
                switch agentBack() {
                case nil: backRefused("nothing is beneath the top of the stack in front")
                case ""?: break
                case let refusal?: backRefused(refusal)
                }
            }
        case 1:
            let call = "open(\(Self.urlName(text)))", bytes = text.utf8.count
            if presenter.elements.refusedOverBound("tabs", call, bytes: bytes) { return false }
            guard !text.isEmpty, let url = URL(string: text) else { return false }
            return presenter.elements.later("tabs", call, bytes: bytes) { [weak self, weak presenter = livePresenter] in
                guard let self, let presenter, inTerm(term), let session = presenter.session else { return }
                if !session.openURL(url) { session.log("hatch tabs: \(call) refused: the session did not take it") }
            }
        case 2:
            guard let index = Int(text) else { return false }
            return presenter.elements.later("tabs", "select(\(index))") { [weak self, weak presenter = livePresenter] in
                guard let self, let presenter, inTerm(term) else { return }
                guard let tab = authoredTab(index), tab.handlers.contains("press"), !tab.disabled else {
                    presenter.session?.log("hatch tabs: select(\(index)) refused: the tab is gone, disabled or has no press")
                    return
                }
                presenter.press(tab.id)
            }
        default:
            return false
        }
    }

    /// A URL as an intent's refusal names it: without its query and
    /// fragment, where tokens usually travel, as an image's source is named
    /// (a path and user info stay as given); one that begins with them by
    /// its `?` or `#`; and one whose part before them is over 64 KB by its
    /// whole length. `ExactTabContents.open` names it the same way.
    static func urlName(_ text: String) -> String {
        let cut = sourceWithoutQuery(text)
        if cut.utf8.count > hatchTextBytes { return "\(text.utf8.count) bytes" }
        return cut.isEmpty ? text.unicodeScalars.first.map(String.init) ?? "" : cut
    }

    private func backRefused(_ why: String) { presenter.session?.log("hatch tabs: back() refused: \(why)") }

    /// Whether the container that sent an intent in `term` still holds the
    /// tabs: a later container, or the same one adopted again, did not send it.
    private func inTerm(_ term: Int) -> Bool {
        if tabOwnerTerm == term { return true }
        presenter.session?.log("hatch tabs: an intent refused: the container that sent it retired")
        return false
    }

    private func hideTabBar(_ container: UITabBarController) {
        if #available(iOS 18.0, tvOS 18.0, *) { container.setTabBarHidden(true, animated: false) } else { container.tabBar.isHidden = true }
        (container as? TabController)?.syncBarAccessibility()
    }

    /// Swap a replacement row's clearance with the native bar in one layout.
    /// Showing the bar with the row's inset still installed makes UIKit retain both. On iOS 26.5 clearing the inset and
    /// showing the bar in one layout leaves the stack on screen with both too, until its own view is marked and laid out
    /// again (measured with a hand-built `UITabBarController`: the stack's safe area reads 133 for the bar's 83 and a
    /// cleared 50, then 83; iOS 27.0 reads 83 at once), so the swap marks it. Laying the cleared inset out before the bar
    /// shows reads 83 as well, and moves a scroller resting at its end by the inset.
    /// The rows the tablist's room moves change places in one layout too, with what UIKit keeps under them.
    @available(iOS 18.0, tvOS 18.0, *)
    func setTabBarHidden(_ hidden: Bool, in tabs: UITabBarController, animated: Bool) {
        let before = besideOwner === tabs ? besideInsets.bottom : 0
        let movesRows = adoptedTablist.flatMap({ presenter.views[$0] }).flatMap(rowsAbove) != nil
        clearBesideRoutes(tabBarHidden: hidden)
        let replacesRow = before > 0 || (besideOwner === tabs && besideInsets.bottom > 0) || movesRows
        if replacesRow {
            UIView.performWithoutAnimation {
                tabs.setTabBarHidden(hidden, animated: false)
                tabs.view.layoutIfNeeded()
                for stack in primaryStacks {
                    if !hidden, stack.viewIfLoaded?.window != nil { stack.view.setNeedsLayout() }
                    stack.viewIfLoaded?.layoutIfNeeded()
                }
            }
        } else {
            tabs.setTabBarHidden(hidden, animated: animated)
        }
        (tabs as? TabController)?.syncBarAccessibility()
    }

    /// Before installing: a root that gains, loses or changes its tabs, or a
    /// stack that starts or stops splitting (its root route asks for the split
    /// or says `navigationSplit="none"` now, or, on an iPad outside a tab, the
    /// rule finds or loses a list whose rows push, or that list becomes or
    /// stops being a grid of columns; LLP 1127 D1, D2, D19), gets its
    /// containers again (the router's stacks are untouched). While the
    /// runner cannot say whether the stack splits (a sync inside a callback
    /// it waits on), the containers stay, and the stack is asked again on
    /// the main queue's next turn.
    func reshape(_ p: Projection) {
        let panels = p.tabs?.panels.map(\.id) ?? []
        guard primaryOwner != nil else { return }
        let drawnMismatch = p.tabs.map { !hasAppTabContainer && (tabOwner is DrawnTabContainer) != Self.needsDrawnTabContainer($0) } ?? false
        let tabsChanged = panels != tabPanels || builtTabsChanged(p) || drawnMismatch
        var startsOrStops = false
        if !tabsChanged, p.tabs == nil {
            guard let rule = splitRule(p.chosen.first) else { return askSplitNextTurn() }
            split?.listNode = rule?.list
            split?.rule = rule
            startsOrStops = (rule != nil) != (split != nil)
        }
        guard tabsChanged || startsOrStops else { return }
        presenter.session?.log(tabsChanged ? "navigation: the tabs changed; the containers are built again"
            : "navigation: the stack \(split == nil ? "splits" : "no longer splits"); its containers are built again")
        if tabOwner != nil { retireTabs() } else if split != nil { retireSplit(releasing: true) } else if let nav = primaryNavigation {
            release(nav)
            nav.willMove(toParent: nil)
            nav.view.removeFromSuperview()
            nav.removeFromParent()
        }
        primaryNavigation = nil
    }

    /// One sync on the main queue's next turn, which asks the runner again
    /// whether the stack splits (`reshape`); a turn already owed reads the
    /// tree as it is then, so a second asks nothing more.
    func askSplitNextTurn() {
        guard !splitAskOwed else { return }
        splitAskOwed = true
        DispatchQueue.main.async { [weak self, weak presenter = livePresenter] in
            guard let self, presenter != nil else { return }
            splitAskOwed = false
            resync()
        }
    }

    /// Each batch: every other tab's stack, the selected tab, its items.
    func syncTabs(_ p: Projection, sequence: UInt64) {
        guard tabOwner != nil, let tabs = p.tabs else { return }
        // Re-adopt a replacement over unchanged panels and remove the standalone bar projected earlier in this batch
        if adoptedTablist != tabs.tablist.id {
            adoptedTablist = tabs.tablist.id
            measuredTablist = nil
            if hasAppTabContainer { presenter.session?.natives.tabNodesChanged(tabs.tabs.map(\.id)) }
            presenter.segments.sync()
        }
        let authored = tabs.tablist.wrote("appearance") && tabs.tablist.style["appearance"]?.string == "none"
        if authored != tablistAppearanceNone {
            tablistAppearanceNone = authored
            presenter.session?.view?.setNeedsLayout()
            tablistRoot = nil
            tablistOwed = nil
            tablistHidBar = false
            if let container = tabController, tabOwner === container, !ExactEnv.authoredChrome {
                // (Also where a route on the shown stack hides the bar by UIKit's flag, as the state follows it, iOS 18)
                let hidden = authored || tabs.tablist.style["display"]?.string == "none"
                    || selectedTabStack(container).flatMap { stackHidesTabBar($0) } == true
                if #available(iOS 18.0, tvOS 18.0, *) { setTabBarHidden(hidden, in: container, animated: false) }
                else {
                    container.tabBar.isHidden = hidden
                    (container as? TabController)?.syncBarAccessibility()
                }
                tablistHidBar = hidden && !authored
            }
        }
        followSidebar(p)
        let navs = tabs.panels.compactMap { tabStacks[$0.id] }
        guard navs.count == tabs.panels.count else { return }
        // Write each other tab's routes where UIKit holds them: in More's
        // stack for the tab whose routes UIKit moved there (`routesStack`),
        // else in the tab's own. A tab's controller is empty until the runner
        // builds the tab, when it is first selected or More's list is about
        // to show it (LLP 1075.003 §9.14). A stack that holds the routes
        // already is only projected again; one UIKit is moving (`writable`) is
        // written once the move ends.
        for index in navs.indices where index != p.at {
            if let columns = tabSplits[tabPanels[index]] {
                syncInactiveSplit(columns, base(p.wanted[index]), sequence: sequence)
                continue
            }
            let stack = routesStack(index) ?? navs[index]
            let routes = base(p.wanted[index])
            if stack.stackRoutes.elementsEqual(routes, by: ===) || writable(stack, routes) { setRoutes(routes, in: stack) } else {
                tabsHeld = true
                if let transition = stack.transitionCoordinator { runHeld(after: transition) }
            }
        }
        // Fill the router's tab's controller with its first routes, or project
        // its bar when the router's tab changes, before UIKit shows it, where
        // nothing animates in; `sync` writes the rest of its stack.
        let selected = routesStack(p.at) ?? navs[p.at]
        if split == nil {
            if selected.stackRoutes.isEmpty { if writable(selected, p.wanted[p.at]) { setRoutes(base(p.wanted[p.at]), in: selected) } }
            else if routerTab != p.at { prepareRoutes(base(p.wanted[p.at]), in: selected) }
        }
        // @ref LLP 1038 D6 — a tab change swaps immediately. UIKit's selection
        // is the state (LLP 1075.003 §3.7): it is written only when the
        // router's own tab changes (a link, the agent's authored tablist, a
        // tapped tab's press that selects another), so no batch undoes a tap.
        // It is written by controller, not by index, because More's Edit
        // reorders tabs. A tab UIKit is selecting (`tapping`) is left to UIKit.
        if routerTab != p.at {
            routerTab = p.at
            selectionPressed = nil
            if let container = tabController, container.selectedViewController !== navs[p.at], navs[p.at] !== tapping {
                selectInUIKit(p.at, in: container)
                refollowTabBarWish() // (no push or pop: the stack it shows keeps its wish)
            } else if let drawn = tabOwner as? DrawnTabContainer {
                drawn.select(p.at)
            }
            if hasAppTabContainer { presenter.session?.natives.tabsHatch(nil, event: 2, index: p.at) }
        }
        // Follow More's stack for a tab under More: selecting it moved its routes there
        primaryNavigation = split?.list ?? ((routesStack(p.at) ?? navs[p.at]) as? UINavigationController)
        syncItems(tabs)
    }

    /// The picture a tab's raster source names: the app's own file under
    /// `app:/`, read through no link (`AppFiles.open`), else a bundled asset
    /// of the session's resolver.
    private func raster(_ source: String) -> UIImage? {
        if source.hasPrefix("app:/") { return AppFiles.open(source).flatMap { try? $0.readToEnd() }.flatMap { UIImage(data: $0) } }
        return presenter.session?.app.resolver?.url(source, maximumBytes: 4 << 20).flatMap { UIImage(contentsOfFile: $0.path) }
    }

    /// The items again, from the tabs they were last made from (a size class change).
    func resyncTabItems() {
        if let tabs = tabItemsSource { syncItems(tabs) }
    }

    /// The items, from the authored tabs: each tab's own item, written in
    /// place when its face changes, so what else the app set on it (a badge)
    /// and a handle to it stay good.
    private func syncItems(_ tabs: NavigationTabs) {
        tabItemsSource = tabs
        for tab in tabs.tabs { tab.rejectNativeActiveProperties(on: "UITabBarItem") }
        let navs = tabs.panels.compactMap { tabStacks[$0.id] }
        let faces = tabs.tabs.map(TabFace.init)
        // A tab's test id is its item's identifier, which XCUITest and
        // Maestro address it by (LLP 1116 D2); without one, its symbol or title.
        let ids = zip(tabs.tabs, faces).map { tab, face in tab.props["testId"] ?? face.base.flatMap { FaceSymbol.isCustom($0) ? nil : $0 } ?? face.title }
        // The idiom and the size class size a path's glyph (`FaceSymbol.tabBarPoints`).
        // The bar's traits once it is in its window; before, the page's.
        let traits = tabController.flatMap { $0.tabBar.window == nil ? nil : $0.tabBar.traitCollection }
            ?? presenter.session?.view?.traitCollection ?? UITraitCollection.current
        let points = FaceSymbol.tabBarPoints(traits)
        let signature = zip(faces, ids).map { face, id in "\(points)|\(id)|\(face.base ?? "")|\(face.raster ?? "")|\(face.title)|\(face.disabled)|\(face.accessibilityDisabled)|\(face.badge ?? "")" }
        for (index, (nav, face)) in zip(navs, faces).enumerated() where !tabItems.indices.contains(index) || tabItems[index] != signature[index] {
            let item: UITabBarItem = nav.tabBarItem
            // An svg-only icon's path (stage 9 A2) at a tab bar's glyph size, one image for both states;
            // a bundled raster the same way, as a hand-built bar takes a custom image.
            let image = face.base.flatMap { FaceSymbol.image($0, points: FaceSymbol.tabBarPoints(traits)) }
                ?? face.raster.flatMap { raster($0) }.flatMap { TabFace.rasterImage($0, points: FaceSymbol.tabBarPoints(traits)) }
            // Title the tab's controller, which titles its item and its navigation item (`UIViewController.title`):
            // More's bar shows a plain tab's when More pushes the tab.
            nav.title = face.title
            // UIKit's own tab bar draws the `.fill` variant selected or not.
            let filled = face.base.flatMap(TabFace.filled)
            item.image = filled ?? image
            item.selectedImage = filled ?? image
            item.accessibilityIdentifier = ids[index]
            item.isEnabled = !face.disabled
            if face.disabled || face.accessibilityDisabled { item.accessibilityTraits.insert(.notEnabled) }
            else { item.accessibilityTraits.remove(.notEnabled) }
            // An authored badge, or one it just lost; a badge a hatch set on
            // a tab that never authored one is left alone.
            let had = tabItems.indices.contains(index) && !tabItems[index].hasSuffix("|")
            if face.badge != nil || had { item.badgeValue = face.badge }
            writeBuiltTab(index, item: item, title: face.title)
        }
        tabItems = signature
        tint(tabs.tablist)
        followSearchTab()
    }

    /// The tab bar's own tint, as a hand-built app tints one: the selected tab's own tint where it
    /// writes a colour of its own (or a share of the tint), as a value, else the accent of the tab or
    /// its tablist (`ownAccent`), nil where that is the window's. Its selected item in the tint draws
    /// it, and UIKit greys it behind a sheet or an alert. Resolved per appearance, so dark mode follows.
    func tint(_ list: NodeView) {
        guard let bar = tabController?.tabBar else { return }
        var accented = list
        if let tabs = tabItemsSource, tabs.tablist === list, tabs.tabs.indices.contains(routerTab) {
            let selected = tabs.tabs[routerTab]
            accented = selected
            if selected.ownColor("tint_color") != nil, selected.style["tint_color"]?.tintAlpha != 1,
               let light = selected.carriedChannels("tint_color", dark: false), let dark = selected.carriedChannels("tint_color", dark: true) {
                let wanted = [light, dark]
                guard tabTint != wanted else { return }
                tabTint = wanted
                bar.tintColor = UIColor { TextEngine.color($0.userInterfaceStyle == .dark ? dark : light) }
                return
            }
        }
        tabTint = nil
        assign(bar, \.tintColor, accented.ownAccent)
    }

    /// The tab whose controller is `controller`, found by controller because
    /// More's Edit may have moved it.
    func tabIndex(of controller: UIViewController?) -> Int? {
        guard let controller else { return nil }
        return tabPanels.firstIndex { tabStacks[$0] === controller }
    }

    /// UIKit's More navigation controller as Exact adopted it (iOS): it holds
    /// the routes of a tab under More that it shows, above its list. Read
    /// from Exact's record, not `moreNavigationController`, which makes a
    /// More where UIKit has none.
    var more: UINavigationController? { adoptedMore }

    /// Whether Exact may write `routes` into `stack` now: UIKit runs no
    /// transition there (a tab tapped in the turn of its pop leaves one there
    /// until the tab shows again, LLP 1075.003 §9.16), and moves none of the
    /// routes (`routesInFlight`). The write waits for the transition's end
    /// (`runHeldSync`) or the move's.
    func writable(_ stack: UIViewController, _ routes: [RouteController]) -> Bool {
        (stack as? UINavigationController)?.transitionCoordinator == nil && !routesInFlight(routes)
    }

    /// The tab whose routes UIKit holds in More's stack: a row of its list
    /// picked, or the tab selected in code, moves a navigation controller's
    /// routes there, and a size class change moves them between More and the
    /// tab's own controller (LLP 1075.003 §9.16). A reorder by More's Edit
    /// that puts the tab on the bar is taken to move them back, as a width
    /// does; it is not measured.
    var moreTab: Int? {
        guard let route = more?.viewControllers.lazy.compactMap({ $0 as? RouteController }).first else { return nil }
        return tabIndex(ofRoute: route)
    }

    /// The stack that holds tab `index`'s routes: More while UIKit holds them
    /// there, else the tab's own.
    func routesStack(_ index: Int) -> UIViewController? {
        if index == moreTab { return more }
        let owner = tabStack(index)
        return (owner as? PendingTab)?.children.first ?? owner
    }

    /// Tab `index`'s item, when Exact's tab bar shows it: a tab whose item
    /// the bar does not show is a row of More's list (iOS).
    func barItem(ofTab index: Int) -> UITabBarItem? {
        guard let item = tabStack(index)?.tabBarItem else { return nil }
        // UIKit makes the items of a bar built from `UITab`s: Exact's item carries the tab's face and test id
        if !builtTabs.isEmpty { return tabController != nil && builtTabInBar(index) ? item : nil }
        return tabController?.tabBar.items?.contains(where: { $0 === item }) == true ? item : nil
    }

    /// The tab a route belongs to, by the tabpanel that holds its node. A node
    /// that has left the tree while UIKit still holds its controller, such as
    /// a root More holds that the app replaced or removed, takes the tabpanel
    /// it was last projected from, if that is still a tab.
    func tabIndex(ofRoute route: RouteController) -> Int? {
        (logicalParent(of: route.node)?.id ?? route.panel).flatMap { tabPanels.firstIndex(of: $0) }
    }

    /// More shows a controller. A tab UIKit selected that the router is not
    /// on is pressed now, before More's push draws (`followSelection`), as
    /// `mayShow` presses a tab a tap on the bar selects: UIKit reports the tab
    /// selected by More's `willShow` for a row of its list picked, which
    /// sends no tab delegate call, and for the tab selected in code. For a tap
    /// on More from another tab, UIKit reports it only at `didSelect`, which
    /// presses it (`followUIKit`), and during a pop within the tab's routes it
    /// reports the tab the router is on, so neither presses anything here
    /// (LLP 1075.003 §9.16). The routes UIKit moved into More are then
    /// projected as pushed over its list, and More's bar shown as the top one
    /// wants, before the push draws: the bar was decided for them before
    /// this, as their own stack's. More's list, shown again by a pop or a
    /// swipe, gets the tabs it shows built (`buildTabsUnderMore`).
    func followMore(_ shown: UIViewController, animated: Bool) {
        guard let more else { return }
        watchPops(more)
        guard let index = tabIndex(ofShown: shown) else {
            if shown === more.viewControllers.first { buildTabsUnderMore() }
            return
        }
        // Follow More when the router's own tab shows again there: UIKit moved its routes back into More
        if index == routerTab { primaryNavigation = routesStack(index) as? UINavigationController ?? primaryNavigation }
        followSelection(showing: shown)
        let routes = more.stackRoutes.compactMap { $0 as? RouteController }
        guard !routes.isEmpty else { return }
        prepareRoutes(routes, in: more)
        showBar(more, for: shown as? RouteController, animated: animated)
    }

    /// Press the tab UIKit selected when the router is on another and UIKit
    /// shows that tab (`shown` is one of its controllers), once for that selection, with
    /// `tapping` set as a tap's press runs, because UIKit has selected it.
    /// While a selection is applied, UIKit can show the new tab with the old
    /// one still reported selected (LLP 1075.003 §9.16), and a shown
    /// controller of another tab than the selected one presses nothing. A
    /// press that leaves the router where it was is the app declining the tab
    /// (`declineMoreRow`).
    func followSelection(showing shown: UIViewController) {
        guard let tabs = tabController, let selected = tabs.selectedViewController, let index = tabIndex(of: selected),
              index != routerTab, tabIndex(ofShown: shown) == index, tapping == nil, selected !== selectionPressed,
              let tab = authoredTab(index) else { return }
        selectionPressed = selected
        tapping = selected
        defer { tapping = nil }
        pressTab(tab)
    }

    /// The tab of a controller More shows: a plain tab it pushed for a row,
    /// or a route UIKit moved into it.
    func tabIndex(ofShown shown: UIViewController) -> Int? {
        tabIndex(of: shown) ?? (shown as? RouteController).flatMap(tabIndex(ofRoute:))
    }

    /// Whether More showed a row's tab that the app declined: the row's press
    /// left the router on another tab. Exact pops More to its list, so More
    /// shows its list rather than the declined tab the next time it shows,
    /// and selects the router's tab again.
    func declineMoreRow(_ shown: UIViewController) -> Bool {
        guard let more, let index = tabIndex(ofShown: shown), index != routerTab, tabStack(routerTab) != nil else { return false }
        more.popToRootViewController(animated: false)
        showRouterTab(declining: index)
        return true
    }

    /// A tap on the bar, before UIKit selects. A pop UIKit made before the tap
    /// reaches the router first (`followPops`). A tap on another tab presses
    /// that tab's authored tab now, as a click on the web's tablist presses
    /// it, so the tab is built and projected before UIKit shows it, as a
    /// hand-built app's tab is ready before it is tapped. A press that leaves
    /// the router on another tab is the app's answer: the tap selects
    /// nothing, and UIKit shows the router's tab (`syncTabs` selects the
    /// router's tab when the press moved the router to a third tab). A tap on
    /// the tab UIKit shows, above its root, lets UIKit pop it to the root
    /// only where Back goes (`backAllows`), and the tab is pressed after that
    /// Back; at the root, its screen scrolls to its top after the tab's press
    /// (`followUIKit`). More is UIKit's: a tap that shows its list gets the
    /// tabs it lists built first (`buildTabsUnderMore`).
    func mayShow(_ tabs: UITabBarController, _ controller: UIViewController) -> Bool {
        followPops()
        selectionPressed = nil
        #if os(iOS)
        // Adopt the More a tap on its item shows, which UIKit may have made anew; only a controller that is no tab's is
        // read against `moreNavigationController`, which makes a More where UIKit has none
        if tabIndex(of: controller) == nil, let nav = controller as? UINavigationController, nav === tabs.moreNavigationController { adoptMore(nav) }
        #endif
        if controller === more, let more {
            // Let Back's rule decide More's pop to its list when More is tapped above a tab's root: UIKit pops to the list (measured)
            if more.viewIfLoaded?.window != nil, more.stackRoutes.count > 1 { return backAllows("More's pop to its list") }
            buildTabsUnderMore()
            return true
        }
        guard let index = tabIndex(of: controller) else { return true }
        if controller === tabs.selectedViewController {
            if let columns = tabSplits[tabPanels[index]], let root = columns.shown.first, let top = columns.shown.last {
                if top === root { reselected = root; return true }
                guard backAllows("tab reselect") else { return false }
                if columns.shown.count == 2 { goBack() } else { goBack(from: top.key, to: root.key) }
                if let tab = authoredTab(index) { pressTab(tab) }
                return true
            }
            if let tab = controller as? PendingTab, let stack = tab.children.first as? UINavigationController,
               stack.stackRoutes.count > 1 {
                guard backAllows("tab reselect") else { return false }
                stack.popToRootViewController(animated: !ExactEnv.agentFreezes)
                return true
            }
            if controller.stackRoutes.count > 1 {
                return backAllows("tab reselect")
            }
            reselected = reselectedRoot(index)
            return true
        }
        tapping = controller
        // Let it go after this turn if no `didSelect` came: on iOS UIKit sends it within this call (measured);
        // tvOS selects by focus, and its order is not measured
        DispatchQueue.main.async { [weak self, weak controller] in
            if let self, tapping === controller { tapping = nil }
        }
        guard index != routerTab, let tab = authoredTab(index) else { return true }
        pressTab(tab)
        guard routerTab != index else { return true }
        tapping = nil
        presenter.session?.log("navigation: tab \(index)'s press left the router on tab \(routerTab), which UIKit shows")
        return false
    }

    /// UIKit selected a tab. A pop UIKit committed reaches the router first
    /// (`followPops`): a tap on the selected tab above its root has popped
    /// its stack (LLP 1075.003 §9.16: UIKit's pop has its coordinator by
    /// `didSelect` and its `willShow` after it), and on the `tabs` path code
    /// can pop a stack in the turn it selects a tab. After a tap on another
    /// tab the router shows it already (`mayShow`), and the tab is laid out
    /// and its covers reported once, as `sync` reports after its own layout
    /// (`tapping`). A tab UIKit shows that the router does not (one under
    /// More, after a tap on More from another tab, or one selected in code on
    /// the `tabs` path) is pressed now, and a press that leaves the router on
    /// another tab selects the router's tab again. A tab tapped again is
    /// pressed: after the Back above its root; at its root, and then its
    /// screen scrolls to its top. So the tab's press runs on every tap of its
    /// item, as the web's tablist presses a tab on every click.
    func followUIKit(_ tabs: UITabBarController) {
        let popped = followPops()
        let screen = reselected
        reselected = nil
        if tapping != nil {
            // Sync again when the press's sync waited for a transition still running on the tapped tab or a sheet,
            // now that UIKit selected the tab, before the tab's first frame
            if pendingSync {
                tapping = nil
                resync()
                return refollowTabBarWish()
            }
            refollowTabBarWish()
            tabs.view.layoutIfNeeded()
            tapping = nil
            return reportCovers()
        }
        guard let index = tabIndex(of: tabs.selectedViewController) else {
            // More's list now shows inside the container, where no route is shown: report the covers before its first
            // frame, which put back what was lifted over the panels (LLP 1083.000 D4); More's `didShow` reports them
            // when it pops to its list
            if let more, tabs.selectedViewController === more { reportCovers() }
            return
        }
        if index == routerTab, screen == nil, !popped { return refollowTabBarWish() }
        guard let tab = authoredTab(index) else { return }
        let again = index == routerTab
        pressTab(tab, scrolling: screen)
        // Leave the router's own tab, tapped again, to its press; another tab's press can leave the router elsewhere
        if again { return }
        guard routerTab != index, tabStack(routerTab) != nil else { return refollowTabBarWish() }
        showRouterTab(declining: index)
    }

    /// Select the router's tab again: tab `index`'s press left the router on
    /// it, the app's answer to a person's pick of `index`.
    func showRouterTab(declining index: Int) {
        guard let tabs = tabController, tabStack(routerTab) != nil else { return }
        selectionPressed = nil
        selectInUIKit(routerTab, in: tabs)
        presenter.session?.log("navigation: tab \(index)'s press left the router on tab \(routerTab), which UIKit shows again")
    }

    /// Write UIKit's selection of tab `index`: More while it holds the tab's
    /// routes, as a tap on More selects it, else the tab's own controller.
    /// The tab's controller selected in code while More holds its routes
    /// drops a route above its root that hides the tab bar, as More pops to
    /// its list (LLP 1075.003 §9.16).
    func selectInUIKit(_ index: Int, in tabs: UITabBarController) {
        guard let stack = tabStack(index) else { return }
        let select = {
            if #available(iOS 18.0, tvOS 18.0, *), index != self.moreTab, !self.tabSplits.isEmpty, self.builtTabs.indices.contains(index), let tab = self.builtTabs[index] as? UITab {
                tabs.selectedTab = tab
            } else {
                tabs.selectedViewController = index == self.moreTab ? self.more : stack
            }
        }
        if ScreenshotMode.uikitAnimationsOff { UIView.performWithoutAnimation(select) } else { select() }
    }

    #if EXACT_AGENT
    /// Whether UIKit is still showing a tab it selected, for the agent's settle. On iOS 26.5 an animated selection is a
    /// transition, one made in code included: the tab's view is in no window when the selection returns, is in it
    /// 0.1 s later, and the coordinator ends after that (measured with a hand-built `UITabBarController`; on iOS 27.0,
    /// and inside `UIView.performWithoutAnimation`, the tab is in the window when the selection returns, with no
    /// coordinator). It counts only in a scene the app connected that is not in the background now: a test process
    /// with no app keeps the coordinator and never shows the tab, and in the background UIKit can leave a transition
    /// unfinished, as it does a push (`canAnimate`).
    var tabSelectionInFlight: Bool {
        guard let tabs = tabController, let scene = tabs.viewIfLoaded?.window?.windowScene, scene.activationState != .background,
              UIApplication.shared.connectedScenes.contains(scene),
              let transition = tabs.transitionCoordinator, transition.presentationStyle == .none else { return false }
        // Between two of the container's own tabs: a coordinator it inherits from an ancestor moves other controllers
        return [UITransitionContextViewControllerKey.from, .to].allSatisfy { transition.viewController(forKey: $0)?.tabBarController === tabs }
    }
    #endif

    /// Whether a tap may let UIKit pop a stack to its root: only where Back
    /// goes (LLP 1035.001 D1); else the journal says why.
    private func backAllows(_ pop: String) -> Bool {
        if canInvokeBack { return true }
        presenter.session?.log("\(pop) refused: \(backRefusal)")
        return false
    }

    /// Press `tab` as a tap on its item does, unless the tab is disabled.
    /// Then scroll `screen` (`reselectedRoot`), if given, to its top unless
    /// the press asked its list to move (`scrollToTop`).
    func pressTab(_ tab: NodeView, scrolling screen: RouteController? = nil) {
        let requests = screen == nil ? nil : presenter.collections.lastRequests(), asks = presenter.scrollAskCount
        if !tab.disabled { presenter.press(tab.id) }
        if let screen { scrollToTop(screen, since: requests, asks: asks) }
    }

    /// The authored tab whose panel is tab `index`.
    private func authoredTab(_ index: Int) -> NodeView? {
        guard let root = container, let authored = NavigationTabs.of(root, presenter), authored.tabs.indices.contains(index) else { return nil }
        return authored.tabs[index]
    }

    /// The screen a tap on the bar's item for tab `index` scrolls to its
    /// top: the selected tab's, tapped again at its stack's root with
    /// nothing presented over it, as every tab bar app does (LLP 1115.000
    /// D11.3); UIKit itself scrolls nothing then. Above the root a tap on the
    /// bar pops to it (`mayShow`), the agent's as a person's, and the agent's
    /// tap on a row of More's list presses the tab, whose `select` pops;
    /// another tab's tap selects it: nil for all. Read before
    /// the tab's press, scrolled after it (`scrollToTop`).
    func reselectedRoot(_ index: Int) -> RouteController? {
        guard index == routerTab, let routes = routesStack(index)?.stackRoutes,
              routes.count == 1, presentedNavigations.isEmpty else { return nil }
        return routes.last as? RouteController
    }

    /// A route's content scroller (`contentScroller`, the status bar's) to
    /// its top, where the status bar's tap takes it: UIKit's animation to the
    /// top with a large title and a hidden search field open (`openTop`).
    /// UIKit's tab bar does not do this itself: a selected tab tapped again
    /// scrolls nothing in UIKit alone (iOS 27, a real touch). It is the
    /// reader's move of the list, as the status bar's tap is, and it gives way
    /// to any scroll the tab's press asked of the list, landed, under way or
    /// already shown: the author's answer to the tap wins over the platform's
    /// (LLP 1070.000 §2.6). `requests`: every list's latest request before the
    /// press (`CollectionHost.lastRequests`), read for them all because the
    /// press may make the screen's list, or make another list the screen's;
    /// `asks`: the presenter's count of scroll asks before it
    /// (`NodeView.lastScrollAsk`).
    func scrollToTop(_ c: RouteController, since requests: [UInt32: UInt64]? = nil, asks: UInt64? = nil) {
        // What the press left decides: it may have shown another tab or route, or answered the tap itself.
        let selected = tabController.map { tabs in sequence(first: c as UIViewController, next: \.parent).contains { $0 === tabs.selectedViewController } } ?? true
        guard selected, presentedNavigations.isEmpty, c.navigationController.map({ $0.topViewController === c }) ?? true,
              let sv = contentScrollView(of: c), sv.allowsVerticalScroll else { return }
        let node = contentScroller(of: c)
        if let node, presenter.collections.owns(node.id), let requests, presenter.collections.lastRequest(node.id) != requests[node.id] ?? 0 { return }
        if let node, let asks, node.lastScrollAsk > asks { return }
        #if os(iOS)
        // Older reveals and carried positions give way, and a far windowed list cuts to two screens from the top
        _ = node?.scrollViewShouldScrollToTop(sv)
        #else
        if let node, presenter.collections.owns(node.id) { presenter.collections.readerMoves(node.id) }
        #endif
        guard scrollsToTopAnimated else { return restAtTop(sv, in: c) }
        let top = openTop(sv, in: c)
        guard abs(top - sv.contentOffset.y) > 0.5 else { return }
        if node?.scrollView === sv { node?.scrollsToTop() }
        let aim = PixelGrid.offset(CGPoint(x: sv.contentOffset.x, y: top), in: sv, clamped: false)
        sv.setContentOffset(aim, animated: true)
        // The bar can change in flight (a filter moving into or out of it, a fold), and the page's band moves the offset
        // with it, which UIKit's animation carries to its end (iOS 27.1): it goes on to the top under the bar as it is
        // then, wherever it landed, unless a finger holds the list (a drag that took it dropped this)
        node?.afterScrollAnimation = { [weak sv] in
            guard let sv, !sv.isTracking, abs(sv.contentOffset.y + sv.adjustedContentInset.top) > 0.5 else { return nil }
            return PixelGrid.offset(CGPoint(x: sv.contentOffset.x, y: -sv.adjustedContentInset.top), in: sv)
        }
    }

    /// Where the content's top is now, with as much of the bar open as UIKit opens there: a large title, a search
    /// field the scroll hid. UIKit's own scroll to top (the status-bar tap) opens both, and UIKit publishes neither
    /// that operation nor the open inset, so the scroller is put at its top with the bar opened (`restAtTop`) and
    /// back in this turn, before anything draws, with Exact's own scroll reactions muted (`probingScroll`). Where
    /// nothing can open, it is the inset UIKit has. Nothing sampled before stands in for it: UIKit lays the bar out
    /// anew at launch, on a fold, as a filter moves into it.
    func openTop(_ sv: UIScrollView, in c: RouteController) -> CGFloat {
        #if os(iOS)
        // A refresh holds its room open, which a pull would change
        if sv.refreshControl?.isRefreshing == true { return -sv.adjustedContentInset.top }
        #endif
        guard c.navigationItem.barOpensAtTop, let nav = c.navigationController, !nav.isNavigationBarHidden else { return -sv.adjustedContentInset.top }
        let start = sv.contentOffset
        NodeView.probingScroll = true
        defer { NodeView.probingScroll = false }
        restAtTop(sv, in: c)
        let top = sv.contentOffset.y
        UIView.performWithoutAnimation {
            sv.contentOffset = start
            nav.navigationBar.setNeedsLayout()
            nav.view.setNeedsLayout()
            nav.navigationBar.layoutIfNeeded()
            nav.view.layoutIfNeeded()
        }
        return top
    }

    /// Puts the scroller at its top with a large title expanded and a search
    /// field the scroll hid shown, in one turn. `scrollToTop` lands there under
    /// the agent's frozen clock, where Exact starts no UIKit animation, and
    /// `openTop` reads where its animation should end from it. Measured in
    /// UIKit alone on iOS 27, an offset written at the top under a collapsed
    /// title leaves it collapsed, and one written above the top opens the
    /// title and leaves the content that far below the bar. So the scroller is
    /// pulled past its top and put at rest there, unanimated, and no frame
    /// shows the pull.
    func restAtTop(_ sv: UIScrollView, in c: RouteController) {
        sv.contentOffset = PixelGrid.offset(CGPoint(x: sv.contentOffset.x, y: -sv.adjustedContentInset.top), in: sv, clamped: false)
        // tvOS has no large titles.
        #if !os(tvOS)
        guard c.navigationItem.barOpensAtTop, c.viewIfLoaded?.window != nil,
              let nav = c.navigationController, nav.topViewController === c, nav.transitionCoordinator == nil,
              !nav.isNavigationBarHidden else { return }
        UIView.performWithoutAnimation {
            // By the bar's height at a time, while the title still opens:
            // UIKit grows the inset by what the pull opened of it.
            for _ in 0..<4 {
                let top = sv.adjustedContentInset.top
                sv.contentOffset = PixelGrid.offset(CGPoint(x: sv.contentOffset.x, y: -top - nav.navigationBar.frame.height), in: sv, clamped: false)
                // UIKit 26 can defer the bar's layout after an unanimated pull.
                nav.navigationBar.setNeedsLayout()
                nav.view.setNeedsLayout()
                nav.navigationBar.layoutIfNeeded()
                nav.view.layoutIfNeeded()
                if sv.adjustedContentInset.top <= top + 0.5 { break }
            }
            sv.contentOffset = PixelGrid.offset(CGPoint(x: sv.contentOffset.x, y: -sv.adjustedContentInset.top), in: sv, clamped: false)
        }
        #endif
    }

    /// What holds the tabs goes: its stacks are retired, the authored
    /// tablist paints again.
    func retireTabs() {
        projectSidebarFooter(nil)
        // The stacks leave without Exact's clearance for the rows above the tablist's room, and get none back while they go
        releaseRowStacks()
        #if os(iOS)
        // The retiring container shows no accessory again, whatever UIKit calls back during the release
        tabAccessoryHandingOff = true
        releaseTabAccessory(animated: false)
        #endif
        siblings.putAllBack()
        // The tablist's hold on the bar goes with its container (§3.7).
        tablistRoot = nil
        tablistOwed = nil
        tablistHidBar = false
        for columns in tabSplits.values {
            release(columns.list)
            release(columns.detail)
        }
        if !tabSplits.isEmpty { split = nil; tabSplits.removeAll() }
        for owner in tabPanels.compactMap({ tabStacks[$0] }) {
            let stack = (owner as? PendingTab)?.children.first ?? owner
            if let nav = stack as? UINavigationController { release(nav) } else { (stack as? PlainTab)?.show(nil) }
        }
        releaseMore()
        if tabsHatched, tabController != nil { presenter.session?.natives.tabsHatch(tabController, event: 1) }
        if hasAppTabContainer { presenter.session?.natives.tabsHatch(nil, event: 3) }
        // Let the selected tab's stack, which `primaryNavigation` names while there are tabs, go with its container,
        // as the other tabs' stacks do: until a projection installs a new primary owner, `fitOwner` has none to take
        // out of the retired container
        if tabOwner != nil { primaryNavigation = nil }
        // Leave the slot of a container the app owns as it is; Exact's own container's is emptied as
        // `tabController` changes
        if let holder = tabOwner {
            holder.willMove(toParent: nil)
            holder.view.removeFromSuperview()
            holder.removeFromParent()
        }
        tabController = nil
        tabOwner = nil
        siblings.rowStacksHeld = false
        #if os(iOS)
        tabAccessoryHandingOff = false
        #endif
        builtTabs = []
        tabsHatched = false
        tabContainerAsked = false
        routerTab = -1
        tabStacks = [:]
        tabPanels = []
        tabItems = []
        tabItemsSource = nil
        tabTint = nil
        adoptedTablist = nil
        tablistAppearanceNone = false
        measuredTablist = nil
    }

    /// After a batch: the projection, unless the batch only moved a list's
    /// rows and nothing is owed; then what presentations inherit, the
    /// authored tablist's covers, and, while the tab bar shows an accessory or
    /// the tablist names one, its pass once the batch ends.
    func batchApplied(_ batch: Batch, rowsOnly: Bool) {
        if !rowsOnly || syncOwed { sync(batch) }
        else if batch.ops.isEmpty {
            // Page facts can carry no ops after UIKit sized an inactive owner.
            fitOwner()
        }
        presenter.modalHost.inheritFromAncestors()
        followAuthoredTablist()
        #if os(iOS)
        barHosted.refreshNames()
        // A batch that projects nothing (a scroller's rows, a pane given back) can change the accessory's authored
        // ancestors or free a named element another host held, and no picture drawn for a batch outlives it: while
        // an accessory is claimed or named, unless the covers already owe a pass, one runs once the batch ends
        let named = container.flatMap { presenter.rootTabs[$0.id]?.accessory } != nil
        if tabAccessory != nil || named, !tabAccessoryOwed {
            presenter.afterBatch { [weak self, weak presenter = livePresenter] in
                guard let self, presenter != nil else { return }
                projectTabAccessory()
            }
        }
        #endif
    }

    /// The authored tablist moved or changed size since its covers were
    /// measured: measure again. Its own cover's change (the bar's `whole`
    /// given back, an edge's padding) moves it in a batch that projects
    /// nothing, after the sync that measured it, so the covers settle only
    /// when they are measured where it now is.
    func followAuthoredTablist() {
        if ExactEnv.authoredChrome, !syncing { fitOwner() }
        guard tablistAppearanceNone, !syncing, let view = presenter.session?.view,
              let list = adoptedTablist.flatMap({ presenter.views[$0] }) else { return }
        if list.convert(list.bounds, to: view) != measuredTablist { reportCovers() }
    }

    /// A footer accompanies the root's tabs only while UIKit owns their presentation (LLP 1115.002 item 5).
    func sidebarFooter() -> NodeView? {
        guard [.phone, .pad].contains(UIDevice.current.userInterfaceIdiom), let tabs = tabController, tabOwner === tabs,
              let root = container, let shape = presenter.rootTabs[root.id], let footer = shape.footer,
              let list = presenter.views[shape.tablist], adopts(tablist: list) else { return nil }
        return presenter.views[footer]
    }

    func projectSidebarFooter(_ node: NodeView?) {
        #if os(iOS)
        if #available(iOS 18.0, *), let tabs = tabController, tabs.mode == .tabSidebar, let node {
            hideSidebarFooter(nil)
            if sidebarFooterPane?.node !== node || sidebarFooterPane?.node.superview !== sidebarFooterPane {
                releaseSidebarPane()
                guard let home = node.authoredLine.first(where: { $0 !== node }) else { return }
                let pane = MeasuredPaneView(node: node, room: { [weak tabs] in tabs?.view.bounds.size ?? .zero })
                sidebarFooterPane = pane
                sidebarFooterHome = home
                pane.addSubview(node)
                pane.layoutChanged = { [weak presenter] in presenter?.owners.publish() }
                tabs.sidebar.bottomBarView = pane
                presenter.owners.publish()
            }
            if let pane = sidebarFooterPane, pane.refresh() {
                pane.invalidateIntrinsicContentSize()
                pane.superview?.setNeedsLayout()
            }
            return
        }
        releaseSidebarPane()
        #endif
        hideSidebarFooter(node)
    }

    /// The authored parent of a node UIKit holds in a view of its own: the
    /// sidebar's footer, the tab bar's accessory.
    func paneParent(of view: UIView) -> NodeView? {
        #if os(iOS)
        if let pane = sidebarFooterPane, pane.node === view, view.superview === pane { return sidebarFooterHome }
        return tabAccessoryParent(of: view)
        #else
        return nil
        #endif
    }

    var paneBlocks: [(id: UInt32, block: HostBlock, placement: BlockPlacement?)] {
        var blocks: [(id: UInt32, block: HostBlock, placement: BlockPlacement?)] = []
        #if os(iOS)
        if let pane = sidebarFooterPane, let root = container, presenter.views[pane.node.id] === pane.node {
            // In the root's own box, as a route's block is (`OwnerBlocks.placement`): a root that scrolls holds the
            // tab container in its content, which `root.container` names
            let rect = pane.window == nil ? CGRect.zero : pane.convert(pane.bounds, to: root)
            blocks.append((pane.node.id, .size(pane.bounds.size), BlockPlacement(rect: rect, within: root.id)))
        }
        if let accessory = tabAccessoryBlock { blocks.append(accessory) }
        #endif
        return blocks
    }

    var topLayerBoxes: [TopLayerBox] {
        #if os(iOS)
        return tabAccessoryBox.map { [$0] } ?? []
        #else
        return []
        #endif
    }

    #if os(iOS)
    var relayMounts: [(mount: any RelayMount, node: NodeView)] {
        guard let content = tabAccessory, let node = content.node, content.holds else { return [] }
        return [(content, node)]
    }
    #endif

    #if os(iOS)
    private func releaseSidebarPane() {
        guard let pane = sidebarFooterPane else { return }
        let home = sidebarFooterHome
        pane.layoutChanged = nil
        sidebarFooterPane = nil
        sidebarFooterHome = nil
        if #available(iOS 18.0, *), tabController?.sidebar.bottomBarView === pane { tabController?.sidebar.bottomBarView = nil }
        if pane.node.superview === pane {
            if let home, presenter.views[home.id] === home, presenter.views[pane.node.id] === pane.node { siblings.putBack(pane.node, into: home) }
            else { pane.node.removeFromSuperview() }
        }
        presenter.owners.publish()
    }
    #endif

    func hideSidebarFooter(_ node: NodeView?) {
        guard hiddenSidebarFooter !== node else { return }
        if let old = hiddenSidebarFooter, presenter.views[old.id] === old { old.hiddenByHost = false }
        node?.hiddenByHost = true
        hiddenSidebarFooter = node
    }

    /// Whether a tab container takes this tablist's place.
    func adopts(tablist: NodeView) -> Bool {
        adoptedTablist == tablist.id && tabOwner != nil && !ExactEnv.authoredChrome &&
            !(tablist.wrote("appearance") && tablist.style["appearance"]?.string == "none")
    }
}

#endif
