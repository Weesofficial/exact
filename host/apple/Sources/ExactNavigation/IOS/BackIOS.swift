// @ref LLP 1115 D5; LLP 1035.001 D1 — the platform's Back on iOS and tvOS:
// how it goes from the selected route (the authored control, the root's
// `navigate`, or the router's own pop), and the agent's `back`, which takes
// it as a person does, More's Back to its list included (LLP 1075.003 §3.7).
#if os(iOS) || os(tvOS)
import UIKit
import ExactKit

extension NavigationHost {
    func invokeBack(from source: NodeView) {
        guard presenter.session?.view?.window != nil,
              presenter.views[source.id] === source, routeIDs.contains(source.id),
              source.props["navigationKey"] == selectedKey else { return }
        goBack()
    }

    /// Whether the platform's Back goes from the selected route (LLP 1115 D5).
    var canInvokeBack: Bool { back != nil }

    /// The agent's `back` from a pushed route (LLP 1116.006 D4): UIKit's
    /// Back button, ending where its pop ends (`goBack`), as tvOS's Menu
    /// does; over a tab's root or a plain tab that More shows, More's Back
    /// to its list (`moreListBack`). nil when the stack in front has nothing
    /// beneath its top (a sheet's own root is the sheet's); "" when it went,
    /// else why not.
    func agentBack() -> String? {
        #if os(iOS)
        if let split, let search = split.pairedSearch, modalNavigation == nil {
            if let inspector = split.inspecting, inspector.key == selectedKey {
                guard back != nil else { return backRefusal }
                split.inspectorClosed()
                return ""
            }
            if split.searchState.primaryForeground && (splitPrimaryExposed || !split.searchState.detailExposed) {
                guard splitPrimaryExposed, search.controller.isActive || search.open else { return "the list has no Back action" }
                search.closeFromAgent()
                return ""
            }
            let nav = split.controller.isCollapsed && split.detail.viewControllers.count == 1 ? split.list : split.detail
            let bar = split.nested ? split.list.navigationBar : split.detail.navigationBar
            guard split.searchState.detailExposed, nav.viewControllers.count > 1, bar.window != nil, !bar.isHidden, bar.alpha > 0.01,
                  (split.detail.topViewController as? RouteController)?.navigationItem.hidesBackButton == false else {
                return "the detail has no visible Back action"
            }
            guard back != nil else { return backRefusal }
            nav.popViewController(animated: !ExactEnv.agentFreezes)
            return ""
        }
        #endif
        if modalNavigation == nil, let search = activeRoute?.search, search.controller.isActive {
            search.controller.isActive = false
            return ""
        }
        if let more = moreListBack {
            more.popViewController(animated: !ExactEnv.agentFreezes)
            return ""
        }
        #if os(iOS)
        // The Back a person has (LLP 1127 D20): none from the detail's first route expanded, where UIKit shows no
        // Back; folded, UIKit's own pop of the detail where that pop only shows the list (D11, D12)
        if modalNavigation == nil, let split {
            if !split.controller.isCollapsed, split.detailRoutes.count <= 1 { return nil }
            if split.controller.isCollapsed, split.nested, split.detailRoutes.count == 1, popOnlyShowsList(split) {
                split.list.popViewController(animated: !ExactEnv.agentFreezes)
                return ""
            }
        }
        #endif
        let depth = modalNavigation == nil ? split?.shown.count : nil
        guard (depth ?? navigation?.viewControllers.count ?? 0) > 1 else { return nil }
        guard back != nil else { return backRefusal }
        // The detail's Back pops the detail's top, and the inspector's route above it with it (LLP 1127 D14)
        if let selected = selectedKey, let to = NavigationRules.beneathPoppedTop(selected: selected, inspecting: inspectorKey, shownKeys: shownKeys) {
            goBack(from: selected, to: to)
        } else {
            goBack()
        }
        return ""
    }

    /// More, while it shows a tab's root or a plain tab over its list with
    /// nothing presented over it (iOS): its Back pops to the list. No router
    /// visit is beneath that root, so `back` has no way there; the pop is
    /// UIKit's own, as More's Back button and its swipe are, and the router
    /// keeps the tab's root.
    var moreListBack: UINavigationController? {
        #if os(iOS)
        guard let more, presentedNavigations.isEmpty, more.viewIfLoaded?.window != nil, more.transitionCoordinator == nil,
              more.viewControllers.count == 2, more.topViewController is PlainTab || more.stackRoutes.count == 1 else { return nil }
        return more
        #else
        return nil
        #endif
    }

    /// The platform's Back, completed: the authored control pressed, else
    /// the root's `navigate` with the location beneath (LLP 1115 D5).
    func goBack() {
        switch back {
        case .press(let id)?: presenter.press(id)
        case .navigate(let location)?:
            guard let root = container, let session = presenter.session else { return }
            session.navigate(location, at: root)
        case .pop?:
            guard let key = selectedRoute?.props["navigationKey"], let session = presenter.session else { return }
            session.hostBack(key)
        case nil: break
        }
    }

    /// A history jump uses navigation; the authored Back control handles the adjacent intent.
    func goBack(from source: String, to destination: String) {
        projectionHeld = true
        guard let session = presenter.session, let root = container,
              let location = session.runtime.visitLocation(destination) else {
            presenter.session?.log("Back history refused: the destination has no router visit; the declared stack is restored")
            return
        }
        if root.handlers.contains("navigate") {
            session.navigate(location, at: root)
            if selectedKey == source { session.log("Back history: the navigation handler has not changed the selected visit; the declared stack is restored") }
        } else {
            session.hostBack(from: source, to: destination)
            if selectedKey != destination { session.log("Back history: the requested destination is not selected; the declared stack is restored") }
        }
    }

    /// How dismissing the sheet of `route` (a swipe down, a tap behind it,
    /// the agent's `back`) goes back: the whole sheet goes, with the routes
    /// pushed inside it (LLP 1008 "Presented routes"). With the sheet's own
    /// route selected it is that route's Back. With routes pushed inside the
    /// sheet it is a history jump to the route beneath the sheet, as a pop of
    /// several routes is (`followPops`). nil when the sheet's route is not in
    /// the stack shown, or when Back from the selected route is refused (its
    /// `navigationBack` control is disabled or has no `press`).
    func sheetBack(from route: NodeView) -> (() -> Void)? {
        guard let key = route.props["navigationKey"], let at = shownKeys.firstIndex(of: key), at > 0,
              let top = selectedKey, shownKeys.last == top, back != nil else { return nil }
        if top == key { return { [weak self] in self?.invokeBack(from: route) } }
        let beneath = shownKeys[at - 1]
        return { [weak self] in self?.goBack(from: top, to: beneath) }
    }

    /// D1: resolved at use, by HTML id, among live enabled press controls —
    /// never captured at a gesture's start (`NavigationBack.control`).
    private var backControl: NodeView? {
        guard let route = selectedRoute else { return nil }
        let routes = routeIDs.compactMap { presenter.views[$0] }
        return NavigationBack.control(named: container?.props["navigationBack"], among: presenter.carrying("id"),
                                           id: \.id, htmlID: { $0.props["id"] }, pressable: { $0.handlers.contains("press") }, disabled: \.disabled,
                                           inActiveRoute: { $0 === route || $0.isDescendant(of: route) },
                                           inAnyRoute: { control in routes.contains { control === $0 || control.isDescendant(of: $0) } })
    }

    private var selectedRoute: NodeView? {
        guard let key = selectedKey else { return nil }
        return routeIDs.compactMap({ presenter.views[$0] }).first(where: { $0.props["navigationKey"] == key })
    }

    /// How Back goes from the selected route, resolved at use as its
    /// control is (`NavigationBack.way`, LLP 1115 D5).
    var back: NavigationBack.Way? {
        guard let root = container, let route = selectedRoute else { return nil }
        return NavigationBack.way(control: backControl?.id, declared: declaresBack(route), hearsNavigate: root.handlers.contains("navigate"),
                                    beneath: { [presenter] in route.props["navigationKey"].flatMap { presenter.session?.locationBeneath($0) } })
    }

    /// Whether a route holds an element named by the root's `navigationBack`.
    func declaresBack(_ route: NodeView) -> Bool {
        guard let name = container?.props["navigationBack"] else { return false }
        return presenter.carrying("id").contains { $0.props["id"] == name && ($0 === route || $0.isDescendant(of: route)) }
    }

    /// Why Back does not go from the selected route, for the journal.
    var backRefusal: String {
        if let route = selectedRoute, declaresBack(route) { return "its navigationBack control is disabled or has no press handler" }
        return "no visit beneath the active route"
    }

    #if os(iOS)
    /// Identifier of the `UINavigationItem.backAction` Exact installs so a
    /// `routeHatch`-owned `backAction` is neither overwritten nor cleared.
    static let exactBackActionID = UIAction.Identifier("exact.navigation.back")

    /// Route UIKit's navigation-bar Back tap through Exact before UIKit pops:
    /// install when a pushed route can go back through the router and no hatch
    /// already owns `backAction`; clear only Exact's own action when not needed.
    func projectBackAction(_ route: RouteController, wants: Bool) {
        let existing = route.navigationItem.backAction
        if wants {
            guard existing == nil else { return }
            route.navigationItem.backAction = UIAction(title: "", identifier: Self.exactBackActionID) { [weak self, weak route] _ in
                guard let self, let route else { return }
                self.backActionTriggered(from: route)
            }
        } else if existing?.identifier == Self.exactBackActionID {
            route.navigationItem.backAction = nil
        }
    }

    /// Invoked when UIKit's navigation-bar Back button fires Exact's `backAction`.
    /// Defers one main-queue turn (matching `BarPress`) so UIKit finishes button
    /// dispatch before Exact runs the authored Back action or root `navigate`,
    /// letting the app refuse, open confirmation UI, redirect, or pop cleanly.
    private func backActionTriggered(from route: RouteController) {
        guard !syncing, !changing, !presenter.modalHost.inTransition, !backActionPending else { return }
        backActionPending = true
        presenter.enqueueBarWork { [weak self, weak route] in
            guard let self else { return }
            self.backActionPending = false
            guard let route,
                  !self.syncing, !self.changing, !self.presenter.modalHost.inTransition,
                  let nav = route.navigationController,
                  nav.topViewController === route,
                  self.follows(nav) else { return }
            self.invokeBack(from: route.node)
        }
    }
    #endif
}

#if os(tvOS)
extension NavigationHost {
    /// Whether the Siri Remote's Menu goes back: a route to pop and a Back control.
    var menuGoesBack: Bool { (navigation?.viewControllers.count ?? 0) > 1 && canInvokeBack }
    func menuBack() {
        guard menuGoesBack, !changing else { return }
        goBack()
    }
}
#endif
#endif
