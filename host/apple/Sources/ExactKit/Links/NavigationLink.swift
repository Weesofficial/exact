// @ref LLP 1047.001 D10 — navigation (stacks, bars, titles, tabs, search,
// covers) with its route modals (sheets, full-screen covers, detents) is a
// family the composition selects. The core reaches it only through what this
// file declares: the presenter holds `any NavigationHosting` and
// `any ModalHosting`, and core code that meets a route or a plain tab casts to
// `RouteSurface` or `BootHolding`, never to the family's classes. The
// `ExactNavigation` product fills the slots when the composition links it.
//
// Without the family the presenter holds `NoNavigation` and `NoModals`. A plan
// without `navigationBack` never builds a stack, but the host still did core
// work on its lifecycle, which the null object keeps at the same points:
// `prepare` checks what hatches own; every `sync` (window attach, each batch)
// clears the list rows' dependencies, resets (scroll-to-top selection,
// `owners.publish()`), then flushes pending focus and element scrolls; focus
// waits between window attach and `mounted()`.
#if os(iOS) || os(tvOS)
import UIKit

#if os(iOS)
/// A bar's search, as its field's node reaches it (`HeaderSearch`).
package protocol BarSearch: AnyObject {
    /// The field UIKit's bar shows now, which it can replace as a split's columns move.
    var shownField: UITextField { get }
    /// Whether UIKit is moving the bar into search.
    var presenting: Bool { get }
    /// Keep the field the person's through a focus asked for while an end of editing waits.
    func keepEditing()
    /// Exact's own end of the field's editing.
    func resign()
    /// A batch wrote the field's `value`, including the text it already had, which its own `input` action can assign.
    func valueWritten()
    /// A script's replacement drops the value the bar owed, with or without a native undo step.
    func dropHeldValue()
}
#endif

/// A route's controller as the core sees it: its node and the views it draws in.
package protocol RouteSurface: UIViewController {
    var node: NodeView { get }
    /// UIKit changed the route's safe area and its covers are not yet reported for it (`RouteController.takeSafeArea`)
    var safeAreaPending: Bool { get }
    /// Where the route draws: its boot surface while it has one, else its view.
    var surface: UIView { get }
    var bootSurface: UIView? { get }
    var contentViewport: Viewport? { get }
    /// The scrollers the bar's collapse and the bottom edge follow: under the owner layout the ones the route registers
    /// on its top and bottom edges (`registerEdges`).
    var collapseScroll: NodeView? { get }
    var edgeScroll: NodeView? { get }
    /// A node lifted out of the content to float over the route.
    var lifted: NodeView? { get }
    /// Control bars that ride the route's bottom edge.
    var ridingBars: [NodeView] { get }
    /// The text field of the search the route's bar shows, while it shows one.
    var headerSearchEditor: UIView? { get }
    /// The stack that holds the route (a navigation controller, a plain tab or the boot owner); nil once popped.
    var stack: UIViewController? { get }
    /// The navigation this route belongs to.
    var hosting: (any NavigationHosting)? { get }
    /// Fit the content viewport to the route's block (the part its bars leave). `editor` is the keyboard's editor
    /// where the caller found it already, `nil` to find it.
    func fitContentViewport(in block: CGRect?, editor: UIView??)
    #if os(iOS)
    /// Point the bar's and the bottom bar's edge effects at the scrollers banded under them.
    func bandEdges(top: UIScrollView?, bottom: UIScrollView?)
    /// Under the owner layout, select for the route's top and bottom edges the scrollers it registers there (LLP 1123,
    /// the insets model's rule 4): its title collapses with the top one, and each edge's bar follows its own.
    func registerEdges(top: NodeView?, bottom: NodeView?)
    #endif
}

extension RouteSurface {
    /// Fit the content viewport to the route's block, finding the keyboard's editor.
    package func fitContentViewport(in block: CGRect?) { fitContentViewport(in: block, editor: nil) }
}

/// A plain tab: a controller holding one route, shown before or instead of a
/// navigation controller.
package protocol BootHolding: UIViewController {
    /// Whether it holds the boot's content before the stacks are made.
    var bootContent: Bool { get }
    /// The route it shows.
    var routeSurface: (any RouteSurface)? { get }
}

/// A sheet controller that paints its own surface (a route sheet's or a
/// dialog's), which the theme and the view repaint when the appearance changes.
package protocol PaintsSheetSurface: AnyObject { func paintSurface() }

extension UIViewController {
    /// The routes of a stack Exact built, its root first: a navigation
    /// controller's, after what UIKit keeps before them (`stackFront`), or
    /// the one a plain tab shows.
    package var stackRoutes: [UIViewController] {
        if let nav = self as? UINavigationController { return Array(nav.viewControllers.drop { !($0 is RouteSurface) }) }
        return ((self as? BootHolding)?.routeSurface).map { [$0] } ?? []
    }

    /// What UIKit keeps before a navigation controller's routes in
    /// `viewControllers`: More's list, and a plain tab More pushed over it
    /// (iOS). Every write of the routes keeps it.
    package var stackFront: [UIViewController] {
        (self as? UINavigationController).map { Array($0.viewControllers.prefix { !($0 is RouteSurface) }) } ?? []
    }
}

/// How routes and their content are laid out, which the core's arrangement,
/// control bars, scrolling and hatch checks read without navigation.
package enum RouteGeometry {
    /// The edges, as bits top 1, right 2, bottom 4 and left 8, whose
    /// clearance `route` turns off (`-exact-safe-area`).
    package static func clearanceOff(_ route: NodeView) -> Int { Int(route.style["safe_area"]?.number ?? 0) & 0xf }

    /// The clearance layout adds after crediting authored padding that reads this edge's inset.
    package static func clearancePadding(_ route: NodeView, edge: Int, inset: CGFloat) -> CGFloat {
        let bit = 1 << edge
        if clearanceOff(route) & bit != 0 { return 0 }
        if Int(route.style["inset_credit"]?.number ?? 0) & bit == 0 { return inset }
        return max(0, inset - ((route.kernelPadding?[edge] ?? nil) ?? 0))
    }

    /// Whether a route asks `navigationBar="transparent"`: its bar shows
    /// with a clear scroll-edge appearance and insets no content.
    package static func transparentBar(_ route: NodeView) -> Bool { route.props["navigationBar"] == "transparent" }

    /// Whether UIKit insets nothing of `route`'s top scroller: under a
    /// transparent bar, or where the route opts out of its top clearance.
    package static func insetsNoTop(_ route: NodeView) -> Bool { transparentBar(route) || clearanceOff(route) & 1 != 0 }

    /// Whether a computed CSS `position` participates in normal flow.
    package static func isInFlowPosition(_ position: String) -> Bool {
        position != "absolute" && position != "fixed"
    }

    /// Whether `v` is laid out: not `display: none`, and not a closed `dialog`
    /// or popover, which the host leaves out of layout (`MenuHost.layOut`), as
    /// a browser's `dialog:not([open])` is `display: none`. One given back to
    /// layout to show in Exact's views is laid out.
    package static func laidOut(_ v: NodeView) -> Bool {
        let dialog = v.props["semanticTag"] == "dialog" || v.props["popover"] != nil
        return v.style["display"]?.string != "none" && (!dialog || v.presenter?.menus.isLaidOut(v) == true)
    }

    /// Whether `v` takes space in its route's flow: laid out (`laidOut`) and
    /// not absolute or fixed (the kernel lays an open popover out of flow, as
    /// HTML's top layer is, unless sticky: a sticky one is in flow while laid
    /// out, as a dialog is). So a route's menus and confirmations, written
    /// between its header and its scroller or after the scroller, leave the
    /// scroller its route's top and bottom edges.
    package static func inFlow(_ v: NodeView) -> Bool {
        // A head is the document's metadata: no box (LLP 1048.003 D1)
        v.kind != "head" && laidOut(v) && isInFlowPosition(v.layoutPosition)
    }

    /// A bar visible in its window, including every ancestor's visibility.
    package static func shownBar(_ bar: UIView?) -> UIView? {
        guard let bar, let window = bar.window else { return nil }
        var at: UIView? = bar
        while let view = at {
            if view.isHidden || view.alpha < 0.01 { return nil }
            at = view.superview
        }
        let frame = bar.convert(bar.bounds, to: window)
        return frame.width > 1 && frame.height > 1 && frame.intersects(window.bounds) ? bar : nil
    }

    /// What the agent says of a header node the bar leaves out.
    package static let unshownReason = "the iOS navigation bar does not show this node; in the app it is not visible (the bar shows a header's heading, the first text after it as its subtitle, one search field, one tablist and its buttons)"

    /// Whether this build checks what Exact owns: every build but a
    /// production bake.
    package static let checksOwnership = !ExactEnv.productionBake

    /// What Exact sets on a node's scroll view and nothing else may (LLP
    /// 1075.003 §3.5) and differs from what Exact writes: no inset (a
    /// refresh control insets it while it spins), automatic adjustment for a
    /// route's collapse or bottom-edge scroller and arranged peers, the backend's
    /// Exact-owned delegate, the node's keyboard dismissal (authored, or
    /// the platform's for what it scrolls, LLP 1115.000 D9.1). The offset
    /// and the content size are Exact's too but are not checked: they move
    /// with the user and with layout, so no last write predicts them.
    package static func ownedChanges(_ s: UIScrollView, of node: NodeView, insetByUIKit: Bool) -> [String] {
        var out: [String] = []
        #if os(tvOS)
        let refreshing = false
        #else
        let refreshing = s.refreshControl?.isRefreshing == true
        #endif
        if s.writerHolds {
            // Against D14's writer's last write, once it has written the scroll view
            if let written = (s as? any SafeIndicators)?.written {
                if s.contentInset != written.content, !refreshing { out.append("contentInset") }
                if s.contentInsetAdjustmentBehavior != written.adjustment { out.append("contentInsetAdjustmentBehavior") }
            }
        } else {
            // A native backend owns layout/footer insets, composed with the
            // refresh control and keyboard; zero is only the plain-scroll baseline.
            if s === node.scroll {
                let expected = node.bandInset.adding(node.sideInset).adding(node.presenter?.navigation.clearanceInset(of: s) ?? .zero)
                if s.contentInset != expected, !refreshing { out.append("contentInset") }
            }
            if s.contentInsetAdjustmentBehavior != (insetByUIKit ? .automatic : .never) { out.append("contentInsetAdjustmentBehavior") }
        }
        if s !== node.scrollView || !node.ownsScrollDelegate { out.append("delegate") }
        if s.keyboardDismissMode != node.keyboardDismissal { out.append("keyboardDismissMode") }
        return out
    }
}

extension UITabBarController {
    /// Its tabs' controllers in tab order, whether it holds them as
    /// `viewControllers` or as `UITab`s, whose `viewControllers` is nil.
    package var tabControllers: [UIViewController]? {
        if let viewControllers { return viewControllers }
        guard #available(iOS 18.0, tvOS 18.0, *), !tabs.isEmpty else { return nil }
        return tabs.compactMap(\.viewController)
    }

    #if EXACT_INSPECT
    /// The bar the controller projects, including iPadOS's floating list of tab items.
    package var projectedTabBar: UIView? {
        if #available(iOS 18.0, tvOS 18.0, *), isTabBarHidden { return nil }
        #if os(iOS)
        return tabBar.window != nil ? tabBar : floatingTabList
        #else
        return tabBar
        #endif
    }

    /// The projected bar, when it is visibly on screen.
    package var shownTabBar: UIView? { RouteGeometry.shownBar(projectedTabBar) }
    #endif
}

#if os(iOS)
extension UITabBarController {
    /// The navigation beside this route or pane, on the edge it adjoins (LLP 1123 D9).
    package func barInsets(beside route: UIView) -> UIEdgeInsets {
        guard #available(iOS 18.0, *), let root = viewIfLoaded, let window = root.window,
              route.window === window, let selected = selectedViewController?.viewIfLoaded,
              route === selected || route.isDescendant(of: selected) else { return .zero }
        func visibleBounds(_ view: UIView) -> CGRect {
            var rect = root.bounds.intersection(view.convert(view.bounds, to: root))
            for parent in sequence(first: view, next: \.superview).dropFirst() {
                if parent.clipsToBounds || parent === window { rect = rect.intersection(parent.convert(parent.bounds, to: root)) }
                if parent === window { break }
            }
            return rect
        }

        let page = visibleBounds(route)
        guard !page.isEmpty else { return .zero }
        let content: CGRect, onLeft: Bool, width: CGFloat
        if traitCollection.userInterfaceIdiom == .pad, !sidebar.isHidden, mode != .tabBar {
            onLeft = root.effectiveUserInterfaceLayoutDirection == .leftToRight
            // UIKit can move the selected view or reserve the sidebar inside its safe area.
            // The tab controller’s safe area and the selected controller’s own inset also reach that view.
            let frame = selected.convert(selected.bounds, to: root)
            let offset = onLeft ? frame.minX - root.bounds.minX : root.bounds.maxX - frame.maxX
            let inherited = onLeft ? root.safeAreaInsets.left : root.safeAreaInsets.right
            let extra = selectedViewController?.additionalSafeAreaInsets ?? .zero
            let safe = onLeft ? selected.safeAreaInsets.left - extra.left : selected.safeAreaInsets.right - extra.right
            width = max(0, offset) + max(0, safe - max(0, inherited - offset))
            content = root.bounds.inset(by: UIEdgeInsets(top: 0, left: onLeft ? width : 0, bottom: 0, right: onLeft ? 0 : width))
        } else if #available(iOS 27.1, *), traitCollection.userInterfaceIdiom == .phone, !isTabBarHidden,
                  let rail = RouteGeometry.shownBar(tabBar), rail.traitCollection.placesVerticalBar {
            let frame = rail.convert(rail.bounds, to: root)
            guard frame.height > frame.width else { return .zero }
            content = contentLayoutGuide.layoutFrame
            onLeft = frame.midX < content.midX
            guard onLeft ? frame.minX < content.minX : frame.maxX > content.maxX else { return .zero }
            let visible = visibleBounds(rail), adjoining = page.intersection(content)
            guard !visible.isEmpty, min(visible.maxY, adjoining.maxY) > max(visible.minY, adjoining.minY) else { return .zero }
            width = visible.width
        } else { return .zero }
        guard width > 0, !content.isEmpty, page.intersects(content) else { return .zero }
        let pixel = 1 / root.traitCollection.displayScale
        if onLeft, page.minX <= content.minX + pixel { return UIEdgeInsets(top: 0, left: width, bottom: 0, right: 0) }
        if !onLeft, page.maxX >= content.maxX - pixel { return UIEdgeInsets(top: 0, left: 0, bottom: 0, right: width) }
        return .zero
    }

    #if EXACT_INSPECT
    /// The one section containing every item of a bar built from viewControllers. UIKit fixes
    /// these tabs in bar-item order. Customizable UITabs can move between sections.
    private func itemSection(in list: UICollectionView, count: Int) -> Int? {
        let sections = (0..<list.numberOfSections).filter { list.numberOfItems(inSection: $0) > 0 }
        guard sections.count == 1, let section = sections.first, list.numberOfItems(inSection: section) == count else { return nil }
        return section
    }

    private func matchesTabSource(_ frame: CGRect, of view: UIView, in space: UIView) -> Bool {
        guard !frame.isEmpty else { return false }
        let bounds = view.convert(view.bounds, to: space), pixel = 1 / space.traitCollection.displayScale
        return abs(frame.minX - bounds.minX) <= pixel && abs(frame.maxX - bounds.maxX) <= pixel
            && abs(frame.minY - bounds.minY) <= pixel && abs(frame.maxY - bounds.maxY) <= pixel
    }

    private func draws(_ cell: UICollectionViewCell, _ item: UITabBarItem) -> Bool {
        var pending: [UIView] = [cell]
        while let view = pending.popLast() {
            guard !view.isHidden, view.alpha > 0.01, !(view is NodeView) else { continue }
            if let title = item.title, !title.isEmpty {
                if (view as? UILabel)?.text == title { return true }
            } else if let image = (view as? UIImageView)?.image, image == item.image || image == item.selectedImage { return true }
            pending += view.subviews
        }
        return false
    }

    /// UIKit gives a UITab its popover source rect in the top bar or the sidebar, even before
    /// accessibility loads. Without that rect the visible cells can still identify the bar by
    /// their drawn titles or images. The selected page's own collections belong to its content.
    package var floatingTabList: UICollectionView? {
        guard #available(iOS 18.0, *), !isTabBarHidden, tabBar.window == nil,
              let root = viewIfLoaded, root.window != nil, let selected = selectedViewController?.viewIfLoaded else { return nil }
        let models = tabs.isEmpty ? [selectedTab].compactMap { $0 } : tabs
        let frames = models.compactMap { $0.frame(in: root) }.filter { !$0.isEmpty }
        let items = tabBar.items ?? []
        var found: UICollectionView?, best = (-1, 0)
        for list in collections(under: root, outside: selected, hidden: false) {
            let cells = list.visibleCells
            guard !cells.isEmpty else { continue }
            let matches = cells.filter { cell in frames.contains { matchesTabSource($0, of: cell, in: root) } }.count
            if tabs.isEmpty {
                // A legacy controller exposes only its selected UITab. When its cell is
                // scrolled away, the other items still identify the fixed section.
                guard let section = itemSection(in: list, count: items.count) else { continue }
                if matches == 0, !cells.allSatisfy({ cell in
                    guard let path = list.indexPath(for: cell), path.section == section, items.indices.contains(path.item) else { return false }
                    return draws(cell, items[path.item])
                }) { continue }
            } else if matches == 0, !cells.allSatisfy({ cell in items.contains { draws(cell, $0) } }) { continue }
            let score = (matches, matches == 0 ? cells.count : 0)
            if score > best { best = score; found = list }
            else if score == best { found = nil }
        }
        return found
    }

    /// The collections under the controller's view that are not the selected page's: its bars' lists, and
    /// any the app adds beside them. One that is hidden or clear, or under a view that is, is found only
    /// when `hidden` is true. A tab controller nested beside the page holds its own.
    private func collections(under root: UIView, outside selected: UIView, hidden: Bool) -> [UICollectionView] {
        var found: [UICollectionView] = [], pending = root.subviews
        while let view = pending.popLast() {
            guard view !== selected, !(view is NodeView), !(view.next is UITabBarController),
                  hidden || (!view.isHidden && view.alpha > 0.01) else { continue }
            if let list = view as? UICollectionView { found.append(list) } else { pending += view.subviews }
        }
        return found
    }

    /// Whether UIKit is replacing the top bar with the sidebar or the sidebar with the top bar. Until the
    /// change ends the controller holds both bars' lists, and on iPadOS 26.5 hides both; at rest it holds
    /// one (measured on iPadOS 26.5 and 27.2, unmeasured before 26). The animator UIKit hands the sidebar's
    /// delegate completes a second before the change does, so the lists are the evidence. Each is of a
    /// class UIKit derives from `UICollectionView`, which a collection an app adds beside the bar is not.
    /// What their cells draw is not read: tabs with no title and no image are replaced the same way.
    /// While the sidebar is edited UIKit shows both bars at rest (`isEditing`), so the editor reads as
    /// rest: the change into it is not told, and the change out of it is.
    package var replacingTabList: Bool {
        guard #available(iOS 26.0, *), !isEditing, !isTabBarHidden, tabBar.window == nil,
              let root = viewIfLoaded, root.window != nil, let selected = selectedViewController?.viewIfLoaded else { return false }
        let uiKit = Bundle(for: UICollectionView.self)
        return collections(under: root, outside: selected, hidden: true)
            .filter { type(of: $0) != UICollectionView.self && Bundle(for: type(of: $0)) == uiKit }.count > 1
    }

    func floatingTabView(for item: UITabBarItem, in list: UICollectionView) -> UIView? {
        guard #available(iOS 18.0, *) else { return nil }
        if !tabs.isEmpty {
            guard let tab = tabs.first(where: { $0.viewController?.tabBarItem === item }) else { return nil }
            if let frame = tab.frame(in: list), !frame.isEmpty {
                if let cell = list.visibleCells.first(where: { matchesTabSource(frame, of: $0, in: list) }) { return cell }
                // UIKit pins the search tab beside the collection. Its popover source also
                // identifies the view beneath a sheet covering the controller.
                if let root = viewIfLoaded, let selected = selectedViewController?.viewIfLoaded {
                    let point = list.convert(CGPoint(x: frame.midX, y: frame.midY), to: root)
                    if let hit = root.hitTest(point, with: nil), !hit.isDescendant(of: selected),
                       let view = sequence(first: hit, next: \.superview).prefix(while: { $0 !== root }).first(where: { matchesTabSource(frame, of: $0, in: list) }) {
                        return view
                    }
                }
            }
            // An item with no source rect can still have a drawn cell. Only a face that
            // identifies one model and one visible cell can stand in for the missing rect.
            let cells = list.visibleCells.filter { draws($0, item) }
            guard cells.count == 1, let cell = cells.first,
                  tabBar.items?.contains(where: { $0 !== item && draws(cell, $0) }) == false else { return nil }
            return cell
        }
        guard let items = tabBar.items, let index = items.firstIndex(of: item),
              let section = itemSection(in: list, count: items.count) else { return nil }
        let path = IndexPath(item: index, section: section)
        return list.indexPathsForVisibleItems.contains(path) ? list.cellForItem(at: path) : nil
    }
    #endif
}
#endif

#if EXACT_AGENT
package struct BarLayoutBox {
    package let view: UIView, region: CGRect, name: String
    package init(_ view: UIView, _ region: CGRect? = nil, _ name: String) {
        self.view = view
        self.region = region ?? view.bounds
        self.name = name
    }
}
#endif

/// What the core asks of a presenter's navigation. Call sites keep their
/// places, so the hook order is the presenter's source order: in `apply`,
/// `modals.prepare`, then `prepare`, the op loop with `installInitialOwner`
/// at the first frame or content op, controls and menus, then
/// `syncOwed`/`batchApplied`, the arrangements and keyboard toolbars, and
/// scroll-to-top; `resolveStatusBar` and the final focus flush close it.
package protocol NavigationHosting: AnyObject {
    // Lifecycle.
    func prepare(_ batch: Batch)
    func installInitialOwner(_ batch: Batch)
    var syncOwed: Bool { get }
    func batchApplied(_ batch: Batch, rowsOnly: Bool)
    func reset(clearFocus: Bool)
    func rebooting()
    func retheme()
    func appearanceChanged()
    func willMount()
    func mounted()
    func unmounted()
    func replayHatches()
    func presentationCleared()
    func presentOpacity(_ id: UInt32, _ value: CGFloat)

    // Routes and containment.
    var container: NodeView? { get }
    var routeSurfaces: [UInt32: any RouteSurface] { get }
    var primaryRouteSurfaces: [any RouteSurface] { get }
    var activeRouteSurface: (any RouteSurface)? { get }
    var activeKey: String? { get }
    var primaryOwner: UIViewController? { get }
    var bootHolder: (any BootHolding)? { get }
    var primaryStacks: [UIViewController] { get }
    var chromeOwners: [UIViewController] { get }
    var tabController: UITabBarController? { get }
    var tabPanels: [UInt32] { get }
    func ownsContainment(of node: NodeView, under parent: NodeView) -> Bool
    func placeOwner()
    func retainsRemovedView(_ node: NodeView) -> Bool
    func logicalParent(of route: NodeView) -> NodeView?
    /// The authored parent of a paired search's results root, which UIKit's results controller holds out of it, where
    /// `view` is that root: a press there bubbles to the parent. Nil for any other view.
    func searchResultsParent(of view: UIView) -> NodeView?
    /// A paired search's results fitted to their controller now (LLP 1127.000 D1): the root, the view that holds it,
    /// its block in that view, and whether UIKit shows it. Nil with no paired search.
    func measureSearchResults() -> (root: NodeView, view: UIView, block: CGRect, shown: Bool)?
    /// A paired search's results as last fitted, not fitted again: the root and the view that holds it. Nil with none.
    var searchResultsMount: (root: NodeView, mount: UIView)? { get }
    /// A paired search's results as a D2 owner under the owner layout, while UIKit shows them (LLP 1123, "Paired
    /// search"): their root, their controller, the view their block lies in, its ordinary bottom band and the eligible
    /// search field there. Nil otherwise.
    func sampleSearchResults() -> (root: NodeView, controller: UIViewController, view: UIView, bottom: CGFloat, field: CGRect?)?
    /// Where `view` is the surface of a route whose list shows while a paired search's results hide, the visible
    /// fallback list's (LLP 1123, "Paired search"): its ordinary bottom band, its stack's own projected into the view,
    /// and the eligible search field there. Nil otherwise.
    func pairedFallback(in view: UIView) -> (bottom: CGFloat, field: CGRect?)?
    /// The view of a paired search's results while UIKit shows them, else nil.
    var searchResultsSurface: UIView? { get }
    /// The nodes a paired search's results cover: the runner is told they show under a pane (`BlockShown.under`).
    var searchCoveredNodes: [UInt32] { get }
    /// Whether a paired search's results cover `view`, which is then inert and hidden from accessibility.
    func searchCovers(_ view: UIView) -> Bool
    /// Begins a press of `node` as a paired search's activation (a result, or the list it searches), and returns what
    /// ends it after the press's handlers have run; nil for a press that is no such activation (LLP 1127.000).
    func beginSearchActivation(from node: NodeView) -> (() -> Void)?
    /// Begins a navigation the app did not press for (a launch URL) as a paired search's activation, and returns what
    /// ends it after the navigation; nil without a paired search.
    func beginSearchNavigation() -> (() -> Void)?
    /// Whether every agent input that aims at a view waits: a paired search's projection, a pop it tracks or a
    /// transition still moves UIKit's views, so `tree`, an aimed tap and Back refuse until `clock settle`.
    var holdsAgentTargets: Bool { get }
    /// The part of an undocked keyboard over `view` while a paired search is active, in `view`'s coordinates; nil for
    /// a docked keyboard or under the `overlays-content` keyboard policy.
    func floatingSearchKeyboard(in view: UIView) -> CGRect?
    func routeKey(containing view: UIView, layout: Bool) -> String?
    func isInactiveRoute(containing view: UIView, layout: Bool) -> Bool
    func resolve(route key: String, id: String) -> NodeView?
    /// Each route shown beside its stack's top or under a pane over it, by
    /// its node (LLP 1127 D5): a split's columns. The others show in their stack.
    var routesShown: [UInt32: BlockShown] { get }
    /// The blocks of the nodes UIKit holds in views of their own (the sidebar's footer, the tab bar's accessory).
    var paneBlocks: [(id: UInt32, block: HostBlock, placement: BlockPlacement?)] { get }
    /// The root routes, by their nodes, of the stacks that show the route above the root in place: a split's, while it
    /// is expanded and not moving its columns, where a detail replaced arrives with no transition (LLP 1123, "A route
    /// in place of another").
    var stacksInPlace: Set<UInt32> { get }
    /// The boxes UIKit draws above the routes without presenting them (the tab bar's accessory), which the runner
    /// tests before the page, as it does a presentation's.
    var topLayerBoxes: [TopLayerBox] { get }
    #if os(iOS)
    /// The views that hold an element out of its parent (the tab bar's accessory), with the element: a menu an
    /// ancestor of it gives reaches a long press there, as one reaches a presentation's mount.
    var relayMounts: [(mount: any RelayMount, node: NodeView)] { get }
    #endif
    /// The blocks the bars' hosted items are laid out in, by element (LLP 1141.004 D3).
    var barItemBlocks: [UInt32: HostBlock] { get }
    /// Whether a grouped list shows as UIKit's sidebar: in a split's list column while the split is expanded (LLP 1127 D7).
    func showsAsSidebar(_ list: UIView) -> Bool
    /// Whether `view` is in a split's inspector column while the split is expanded, beside the detail on the column
    /// UIKit paints.
    func showsInInspector(_ view: UIView) -> Bool
    /// Whether UIKit's sidebar material is `view`'s ground: it shows as the sidebar and the split's style is
    /// `.sidebar`, which an embedder may set otherwise (LLP 1127 D3).
    func sidebarMaterial(_ view: UIView) -> Bool
    /// The row of a sidebar list whose detail shows, which stays selected;
    /// `.some(nil)` for none, and nil while the runner cannot say.
    func sidebarSelection(_ list: UIView) -> UInt32??
    /// A grouped list's `row`, in `list`, pressed by `press`: in a split's
    /// list column, a detail its batches bring is the row's (LLP 1127 D3).
    func listPress(_ row: UInt32, in list: UIView, _ press: () -> Void)

    // Focus and transitions: separate answers, each read where it is read today.
    var defersFocus: Bool { get }
    var inTransition: Bool { get }
    var changing: Bool { get }
    var transitioning: Bool { get }
    var hasInteractiveTransition: Bool { get }
    var unanimated: Bool { get set }
    /// A batch inside `startViewTransition()`'s cross-fade: its pushes, pops and presentations land unanimated.
    var crossFading: Bool { get set }
    /// Whether `controller` presents a route that is closed and yet to be dismissed.
    func retires(_ controller: UIViewController) -> Bool
    func isArriving(_ node: NodeView) -> Bool
    func defersAutofocus(_ node: NodeView) -> Bool

    // The boot owner: `bootOwnerDrawn` answers true only when it holds `ready`.
    func finishBootOwner()
    func bootOwnerDrawn(_ ready: @escaping () -> Void) -> Bool
    func afterBootOwner(_ work: @escaping () -> Void)

    // Covers, insets and fitting.
    var covers: [UInt32: HostCover] { get }
    var coversAnswerOwed: Bool { get }
    var wantsWholeView: Bool { get }
    func coversChanged()
    func reportCovers()
    func fitOwner()
    /// Whether UIKit is moving a split's columns, handing navigation items from one column's bar to the other's: it
    /// lays those bars out itself, in its animation, and a layout forced meanwhile can find a bar showing an item
    /// another bar holds, which UIKit asserts against (`SplitController.laysOutItself`).
    var columnsLayoutHeld: Bool { get }
    func insetByUIKit(_ node: NodeView) -> Bool
    func clearanceInset(of scroll: UIScrollView) -> UIEdgeInsets
    /// Whether the kernel pads `route`'s top by its cover: a route whose title's scroller goes under the bar does not.
    func padsTop(_ route: any RouteSurface) -> Bool
    /// Whether `OwnersIOS` holds `route`'s last sampled update across an active transition or pending safe-area layout
    /// (LLP 1123, `NavigationCoversIOS` replacement): departing routes, dismissing modals, and routes whose safe area
    /// or transitioning bar has not settled yet keep their settled update, while pop destinations sample fresh.
    func holdsOwnerSample(for route: any RouteSurface) -> Bool
    /// Updates the route's resting-title origin (`scrollOrigin`) and filters pull-to-refresh stretching out of
    /// `update` (LLP 1123 D9, "Moving edges"). Only mutates live route state when `commit` is true.
    func filterOwnerUpdate(_ update: inout OwnerUpdateIOS, for route: any RouteSurface, view: UIView, commit: Bool)
    /// Keeps `node.scrollOrigin` current when D14's writer writes the top inset of a route's top-edge scroller.
    func syncScrollOrigin(for node: NodeView)
    /// The block a paired search leaves for this route under the keyboard policy.
    func searchContentBlock(in view: UIView) -> CGRect?
    /// Ends the editing of the search in use, through its search, which holds the end back while UIKit moves the bar
    /// into search (`HeaderSearch.resign`); whether there was one.
    func resignSearch() -> Bool
    /// Whether the header search of the route that holds `view` is open or opening; false for a paired search, whose
    /// list's top padding UIKit keeps.
    func barSearchOpen(around view: UIView) -> Bool

    // Scrolling.
    var scrollsToTopSelection: UIScrollView? { get set }
    func shownScroll(_ node: NodeView?) -> UIScrollView?
    func scrollBackendChanged(_ node: NodeView)
    func contentScrollView(of route: any RouteSurface) -> UIScrollView?
    func automaticContentScroller(of route: any RouteSurface) -> NodeView?
    func routeShowsBar(_ route: any RouteSurface, in nav: UINavigationController) -> Bool

    // Bars, tabs and search.
    func hiddenForBar(_ view: UIView) -> Bool
    /// A picture a bar face draws arrived: its stack's bars are projected again.
    func barPictureArrived(_ node: NodeView)
    func unshownByBar() -> [UInt32: String]
    func shownBarItem(_ id: UInt32) -> UIBarButtonItem?
    func barItem(_ node: NodeView) -> Result<(bar: UIView, item: CGRect), BarItemMissing>?
    func tipItem(_ node: NodeView) -> (UIBarButtonItem, UIViewController)?
    #if os(iOS)
    /// The bar's title that shows `node`, the pressable group the page hides for it, now
    func titleSurface(for node: NodeView) -> (any UIView & TitleMenuSurface)?
    /// Whether `dialog`'s sheet would show its header as its bar now: its
    /// sheet is then presented in a navigation controller.
    func wantsDialogBar(_ dialog: NodeView) -> Bool
    /// Project `dialog`'s header onto `controller`'s navigation item, the root
    /// of the navigation controller its sheet presents (LLP 1141.004 D6);
    /// false where the header stays in the page, with the bar hidden.
    func projectDialogBar(_ dialog: NodeView, on controller: UIViewController) -> Bool
    /// `dialog`'s sheet has gone: its header shows in the page again.
    func endDialogBar(_ dialog: NodeView)
    /// Lifted header cover (`HostCover::Bar`, kind 26) for `dialog` before `deliverCovers` lands.
    func dialogBarCovers(for dialog: NodeView) -> [(UInt32, UInt32)]
    #endif
    #if EXACT_INSPECT
    func barSegment(_ tab: NodeView) -> (control: UIControl, segment: CGRect)?
    #endif
    func adopts(tablist: NodeView) -> Bool
    func scopes(tablist: NodeView) -> Bool
    func tabIntent(_ kind: UInt32, _ text: String) -> Bool
    func setAppDelegate(_ controller: AnyObject, _ delegate: AnyObject?)
    /// The nodes it lifts out of their parents to paint over its tab container.
    var lifted: (any LiftedNodes)? { get }
    /// Compact search results' enclosing container view for D6 scoped layout.
    var compactSearchResultsContainer: UIView? { get }
    /// Whether a native navigation or modal transition is open (D6 skips wait).
    var revealTransitionOpen: Bool { get }
    /// Whether a split search projection is scheduled for a later turn (D6).
    var hasPendingSplitProjection: Bool { get }
    #if os(tvOS)
    /// The Siri remote's Menu goes back in a pushed stack.
    var menuGoesBack: Bool { get }
    func menuBack()
    #endif

    #if EXACT_INSPECT && os(iOS)
    /// The header group a bar's title view stands for, when `view` is one.
    func inspectTitle(_ view: UIView) -> UInt32?
    /// Where a route's bar shows `node`, for Inspect's outline.
    func inspectPlace(of node: NodeView) -> (() -> CGRect?)?
    /// The plan node behind a navigation bar's item or title at `p`, in the bar's coordinates.
    func inspectNode(in bar: UINavigationBar, at p: CGPoint) -> UInt32?
    #endif
    #if EXACT_AGENT
    var syncScheduled: Bool { get }
    /// Whether UIKit is still showing a tab it selected (`NavigationHost.tabSelectionInFlight`).
    var tabSelectionInFlight: Bool { get }
    /// Every stack Exact built: the tabs' in tab order (or the one), then the sheets'.
    var allNavigations: [UINavigationController] { get }
    /// Whether UIKit's tab bar draws the tablist (not authored chrome, not `appearance: none`).
    var tabBarShows: Bool { get }
    var retiringRoots: [NodeView] { get }
    /// Why a finger cannot aim at `v`: the platform's tab bar or navigation
    /// bar draws it in its place, saying so after `shown`. Nil otherwise.
    func drawnByBar(_ v: NodeView, shown: String) -> String?
    func paintedForBars() -> [NodeView]
    func barItem(ofTab index: Int) -> UITabBarItem?
    func tabBarStands(for node: NodeView) -> Bool
    func observation() -> [String: Any]
    /// The bar's search field submitting, as the keyboard's Search key does; false when `editor` is no bar's search field.
    func submitSearch(_ editor: UITextField) -> Bool
    func agentBack() -> String?
    /// A list beside its detail as UIKit's split shows it, for `state window.split` (LLP 1127 D11).
    var splitObservation: [String: Any] { get }
    func activateChrome(_ node: NodeView, before: (CGPoint?) -> Bool) -> [String: Any]?
    /// The boxes of the headers UIKit draws and the parts it places, in each view's coordinates.
    func headerLayout(itemBox: (NodeView) -> BarLayoutBox?) -> [UInt32: BarLayoutBox]
    func backButtonBar(_ node: NodeView) -> UINavigationBar?
    func drawnSearch(_ node: NodeView) -> UITextField?
    /// The agent tree's facts about a route's search field `node`: its bar placement, whether it is minimized, and the
    /// bar that holds its field or the button it is collapsed into. Nil for a node that is no route's search field.
    func searchChrome(_ node: NodeView) -> [String: Any]?
    /// The control a shown route's search field is collapsed into, and its box; nil while the field itself shows.
    func collapsedSearch(_ node: NodeView) -> (view: UIView, box: CGRect, activate: () -> Bool)?
    func barButtonItem(_ node: NodeView) -> (bar: UINavigationBar, item: UIBarButtonItem, of: UINavigationItem)?
    #if os(iOS)
    func bottomItem(_ id: UInt32) -> (UIBarButtonItem, UINavigationController)?
    /// Every bar button item made for an authored node, with the node's id: each route's navigation bar and bottom
    /// toolbar items, and each dialog bar's.
    func madeBarItems() -> [(id: UInt32, item: UIBarButtonItem)]
    #endif
    /// The tabs a route's search scope control shows, by segment; nil when
    /// `segments` is no route's scope control.
    func searchScopeTabs(of segments: UISegmentedControl) -> [UInt32]?
    #endif
}

/// The nodes a navigation lifts out of their parents to paint over its tab
/// container (LLP 1083.000 D4), as the core's walks and passes meet them.
package protocol LiftedNodes: AnyObject {
    /// The parent a lifted node, or a view in its place, is under in the authored tree.
    func parent(of view: UIView) -> NodeView?
    /// The release bounds for a press that bubbles out of a lifted view.
    func pressBox(crossing view: UIView, from start: UIView) -> UIView?
    /// Whether `parent` lifted `node`, which `parent`'s children op then leaves where it is.
    func holds(_ node: NodeView, under parent: NodeView) -> Bool
    /// A children op on `parent`, before the presenter places it.
    func children(_ parent: NodeView, _ ids: [UInt32], _ want: [NodeView])
    /// The nodes `parent` lifted.
    func lifted(from parent: NodeView) -> [NodeView]
    /// The ids `parent` was last given, where it lifted nodes or holds panels.
    func recordedIDs(of parent: NodeView) -> [UInt32]?
    /// The lifted nodes at their parents' places, at the end of a batch.
    func place()
    /// `view`'s children in Tab's order: a lifted node on its side of the routes, as in the tree.
    func focusChildren(of view: UIView) -> [UIView]
    /// The mount's accessibility children while a lifted node reads before the routes.
    func accessibilityElements(of view: UIView) -> [Any]?
    /// The lifted nodes positioned `absolute` among `parent`'s children after `view`.
    func absoluteNodes(after view: UIView, in parent: UIView) -> [NodeView]
}

/// A view that holds lifted nodes, which the focus search skips.
package protocol HoldsLiftedNodes: UIView {}

/// The view that holds a readout the navigation bar hosts (LLP 1141.004 D3).
package protocol HoldsBarReadout: HoldsLiftedNodes {
    /// The tint the readout's item has in its bar, as it is before UIKit dims it behind an alert.
    var barTint: UIColor { get }
}

extension NodeView {
    /// The readout a navigation bar hosts that holds this node, itself
    /// included; nil outside one.
    package var barReadout: NodeView? { authoredLine.first { $0.superview is HoldsBarReadout } }
}

extension Presenter {
    /// The view above `view` in a pass over the layout: a lifted node's
    /// parent (LLP 1083.000 D4), else its superview.
    package func layoutParent(of view: UIView) -> UIView? { navigation.lifted?.parent(of: view) ?? view.superview }
}

extension NavigationHosting {
    package func reset() { reset(clearFocus: true) }
    package func routeKey(containing view: UIView) -> String? { routeKey(containing: view, layout: false) }
    package func isInactiveRoute(containing view: UIView) -> Bool { isInactiveRoute(containing: view, layout: false) }
    #if EXACT_AGENT
    package func activateChrome(_ node: NodeView) -> [String: Any]? { activateChrome(node, before: { _ in true }) }
    #endif
}

/// What the core asks of a presenter's route modals (sheets, covers, detents).
package protocol ModalHosting: AnyObject {
    func prepare(_ batch: Batch)
    func inheritFromAncestors()
    func retainsRemovedView(_ node: NodeView) -> Bool
    func contentChanged(_ node: NodeView)
    func inertBehind(_ view: UIView) -> Bool
    func mounts(_ view: UIView) -> Bool
    func surfaces(includingRetiring: Bool) -> [SessionSurface]
    func reset()
    func unmounted()
    func drainRetiredForBackground()
    #if os(iOS)
    func statusBarChanged()
    /// Fitted-sheet publication decision for route `routeID` under the owner layout (LLP 1123 D7).
    func fittedPublication(for routeID: UInt32, view: UIView, block: CGRect) -> FittedPublication?
    /// Restore any consumed fitted publication flags when `exact_host_covers` is refused.
    func rollbackFittedPublications()
    /// Confirm consumed fitted publication flags after `exact_host_covers` succeeds.
    func commitFittedPublications()
    /// Re-check fitted sheets after a non-`OwnersIOS.tell()` batch lands (LLP 1123 D7).
    func refreshFittedSheets()
    /// Live routes whose fitted modal retired and need a one-shot `fitUnsettled = false` clear.
    func takeClearedFitUnsettled() -> [UInt32]
    func rollbackClearedFitUnsettled()
    func commitClearedFitUnsettled()
    #endif
    var defersFocus: Bool { get }
    var inTransition: Bool { get }
    var coordinateView: UIView? { get }
    #if os(iOS)
    var statusBarScope: (covering: UIView?, presented: [UIView]) { get }
    #endif
    var controllers: [UIViewController] { get }
    var navigations: [UINavigationController] { get }
    var topNavigation: UINavigationController? { get }
    var owner: UIViewController? { get }
    var routes: [(node: NodeView, kind: String)] { get }
    var mounted: [(mount: PresentationMount, route: NodeView)] { get }

    #if EXACT_AGENT
    var active: Bool { get }
    var presentation: String? { get }
    var closedby: String? { get }
    var inspectionRetiring: [UIView] { get }
    var drawnScales: [(route: NodeView, kind: String, scale: CGFloat)] { get }
    func agentDismiss() -> String?
    #endif
}

/// The slots are set before any presenter is made.
package enum NavigationLink {
    /// A presenter's navigation.
    package static var make: ((Presenter) -> any NavigationHosting)?
    /// A presenter's route modals.
    package static var makeModals: ((Presenter) -> any ModalHosting)?
}

/// Navigation where the composition links none: no stack, bar or tab is ever
/// made (the roster refuses a plan that asks for one), and the core work the
/// host did on its lifecycle runs at the same points.
package final class NoNavigation: NavigationHosting {
    private unowned let presenter: Presenter
    /// Between window attach and `mounted()`: focus waits, as child views
    /// moving to the window retry it before the parent is placed.
    private var mounting = false
    private var syncing = false
    private var windowless = false, settled = false
    package weak var scrollsToTopSelection: UIScrollView?
    package var unanimated = false
    package var crossFading = false
    package func retires(_ controller: UIViewController) -> Bool { false }

    package init(_ presenter: Presenter) { self.presenter = presenter }

    package func prepare(_ batch: Batch) { presenter.elements.checkOwned() }
    /// The first frame's projection finds no route and resets, as a sync does.
    package func installInitialOwner(_ batch: Batch) {
        guard !syncing, presenter.session?.view?.window != nil else { return }
        syncing = true
        defer { syncing = false }
        reset(clearFocus: false)
    }
    /// A sync stays owed until one has run in a window: a rows-only batch
    /// takes no shortcut before then, or while the view is out of its window.
    package var syncOwed: Bool { windowless || !settled }
    package func batchApplied(_ batch: Batch, rowsOnly: Bool) {
        if !rowsOnly || syncOwed { sync() } else if batch.ops.isEmpty { fitOwner() }
        presenter.modals.inheritFromAncestors()
        if ExactEnv.authoredChrome, !syncing { fitOwner() }
    }
    package func willMount() { mounting = true }
    package func mounted() { mounting = false; sync() }
    package func unmounted() { mounting = false; reset(clearFocus: false) }

    /// What `NavigationHost.sync` does when the root has no `navigationBack`.
    private func sync() {
        presenter.listRowDependencies = nil
        guard !syncing else { return }
        let window = presenter.session?.view?.window
        windowless = presenter.session != nil && window == nil
        // With no session (a presenter on its own) nothing is owed.
        if presenter.session == nil { settled = true }
        guard window != nil else { return }
        syncing = true
        defer { syncing = false; presenter.flushPendingFocus(); presenter.elementScrolls.flush() }
        reset(clearFocus: false)
        settled = true
    }

    package func reset(clearFocus: Bool) {
        unanimated = false
        presenter.modals.reset()
        if clearFocus { presenter.cancelPendingFocus() }
        #if os(iOS)
        scrollsToTopSelection?.scrollsToTop = false
        scrollsToTopSelection = nil
        #endif
        presenter.owners.publish()
    }

    package func rebooting() { told = [] }
    package func retheme() {}
    package func appearanceChanged() {}
    package func replayHatches() {}
    package func presentationCleared() {}
    package func presentOpacity(_ id: UInt32, _ value: CGFloat) {}

    package var container: NodeView? { nil }
    package var routeSurfaces: [UInt32: any RouteSurface] { [:] }
    package var primaryRouteSurfaces: [any RouteSurface] { [] }
    package var activeRouteSurface: (any RouteSurface)? { nil }
    package var activeKey: String? { nil }
    package var primaryOwner: UIViewController? { nil }
    package var bootHolder: (any BootHolding)? { nil }
    package var primaryStacks: [UIViewController] { [] }
    package var chromeOwners: [UIViewController] { [] }
    package var tabController: UITabBarController? { nil }
    package var tabPanels: [UInt32] { [] }
    package func ownsContainment(of node: NodeView, under parent: NodeView) -> Bool { false }
    package func placeOwner() {}
    package func retainsRemovedView(_ node: NodeView) -> Bool { false }
    package func logicalParent(of route: NodeView) -> NodeView? { nil }
    package func searchResultsParent(of view: UIView) -> NodeView? { nil }
    package func measureSearchResults() -> (root: NodeView, view: UIView, block: CGRect, shown: Bool)? { nil }
    package var searchResultsMount: (root: NodeView, mount: UIView)? { nil }
    package func sampleSearchResults() -> (root: NodeView, controller: UIViewController, view: UIView, bottom: CGFloat, field: CGRect?)? { nil }
    package func pairedFallback(in view: UIView) -> (bottom: CGFloat, field: CGRect?)? { nil }
    package var searchResultsSurface: UIView? { nil }
    package var searchCoveredNodes: [UInt32] { [] }
    package func searchCovers(_ view: UIView) -> Bool { false }
    package func beginSearchActivation(from node: NodeView) -> (() -> Void)? { nil }
    package func beginSearchNavigation() -> (() -> Void)? { nil }
    package var holdsAgentTargets: Bool { false }
    package func floatingSearchKeyboard(in view: UIView) -> CGRect? { nil }
    package func routeKey(containing view: UIView, layout: Bool) -> String? { nil }
    package func isInactiveRoute(containing view: UIView, layout: Bool) -> Bool { false }
    package func resolve(route key: String, id: String) -> NodeView? { nil }
    package var routesShown: [UInt32: BlockShown] { [:] }
    package var paneBlocks: [(id: UInt32, block: HostBlock, placement: BlockPlacement?)] { [] }
    package var stacksInPlace: Set<UInt32> { [] }
    package var topLayerBoxes: [TopLayerBox] { [] }
    #if os(iOS)
    package var relayMounts: [(mount: any RelayMount, node: NodeView)] { [] }
    #endif
    package var barItemBlocks: [UInt32: HostBlock] { [:] }
    package func showsAsSidebar(_ list: UIView) -> Bool { false }
    package func showsInInspector(_ view: UIView) -> Bool { false }
    package func sidebarMaterial(_ view: UIView) -> Bool { false }
    package func sidebarSelection(_ list: UIView) -> UInt32?? { .some(nil) }
    package func listPress(_ row: UInt32, in list: UIView, _ press: () -> Void) { press() }

    package var defersFocus: Bool { syncing || mounting }
    package var inTransition: Bool { defersFocus }
    package var changing: Bool { false }
    package var transitioning: Bool { false }
    package var hasInteractiveTransition: Bool { false }
    package func isArriving(_ node: NodeView) -> Bool { false }
    package func defersAutofocus(_ node: NodeView) -> Bool { false }

    package func finishBootOwner() {}
    package func bootOwnerDrawn(_ ready: @escaping () -> Void) -> Bool { false }
    package func afterBootOwner(_ work: @escaping () -> Void) { work() }

    package var covers: [UInt32: HostCover] { [:] }
    package var coversAnswerOwed: Bool { false }
    package var wantsWholeView: Bool { false }
    /// The panes the kernel was last told a native arrangement hides, covered whole: the only covers without navigation
    private var told: Set<UInt32> = []
    package func coversChanged() { reportCovers() }
    package func reportCovers() {
        #if os(iOS)
        guard #available(iOS 27.1, *) else { return }
        let hidden = presenter.arrangements.covered
        let changes = hidden.subtracting(told).map { ($0, HostCover.whole as HostCover?) }
            + told.subtracting(hidden).filter(presenter.uncovers).map { ($0, nil as HostCover?) }
        told = hidden
        if !changes.isEmpty { presenter.onCovers?(changes) }
        #endif
    }
    /// The document stays in the scrolling viewport: no native container takes the whole view.
    package func fitOwner() { presenter.hostDocument(fixed: false) }
    package var columnsLayoutHeld: Bool { false }
    package func clearanceInset(of scroll: UIScrollView) -> UIEdgeInsets { .zero }
    /// An arrangement's scroller is inset by UIKit, as with navigation.
    package func insetByUIKit(_ node: NodeView) -> Bool {
        #if os(iOS)
        if #available(iOS 27.1, *) { return presenter.arrangements.insets(node) }
        #endif
        return false
    }
    package func padsTop(_ route: any RouteSurface) -> Bool { false }
    package func holdsOwnerSample(for route: any RouteSurface) -> Bool { false }
    package func filterOwnerUpdate(_ update: inout OwnerUpdateIOS, for route: any RouteSurface, view: UIView, commit: Bool) {}
    package func syncScrollOrigin(for node: NodeView) {}
    package func searchContentBlock(in view: UIView) -> CGRect? { nil }
    package func resignSearch() -> Bool { false }
    package func barSearchOpen(around view: UIView) -> Bool { false }

    package func shownScroll(_ node: NodeView?) -> UIScrollView? { node?.scrollView }
    package func scrollBackendChanged(_ node: NodeView) {
        presenter.pageGeometryOwed = true
        presenter.listRowDependencies = nil
    }
    package func contentScrollView(of route: any RouteSurface) -> UIScrollView? { nil }
    package func automaticContentScroller(of route: any RouteSurface) -> NodeView? { nil }
    package func routeShowsBar(_ route: any RouteSurface, in nav: UINavigationController) -> Bool { false }

    package func hiddenForBar(_ view: UIView) -> Bool { false }
    package func barPictureArrived(_ node: NodeView) {}
    package func unshownByBar() -> [UInt32: String] { [:] }
    package func shownBarItem(_ id: UInt32) -> UIBarButtonItem? { nil }
    package func barItem(_ node: NodeView) -> Result<(bar: UIView, item: CGRect), BarItemMissing>? { nil }
    package func tipItem(_ node: NodeView) -> (UIBarButtonItem, UIViewController)? { nil }
    #if os(iOS)
    package func titleSurface(for node: NodeView) -> (any UIView & TitleMenuSurface)? { nil }
    package func wantsDialogBar(_ dialog: NodeView) -> Bool { false }
    package func projectDialogBar(_ dialog: NodeView, on controller: UIViewController) -> Bool {
        controller.navigationController?.setNavigationBarHidden(true, animated: false)
        return false
    }
    package func endDialogBar(_ dialog: NodeView) {}
    package func dialogBarCovers(for dialog: NodeView) -> [(UInt32, UInt32)] { [] }
    #endif
    #if EXACT_INSPECT
    package func barSegment(_ tab: NodeView) -> (control: UIControl, segment: CGRect)? { nil }
    #endif
    package func adopts(tablist: NodeView) -> Bool { false }
    package func scopes(tablist: NodeView) -> Bool { false }
    package func tabIntent(_ kind: UInt32, _ text: String) -> Bool { false }
    package func setAppDelegate(_ controller: AnyObject, _ delegate: AnyObject?) {}
    package var lifted: (any LiftedNodes)? { nil }
    package var compactSearchResultsContainer: UIView? { nil }
    package var revealTransitionOpen: Bool { presenter.modals.inTransition }
    package var hasPendingSplitProjection: Bool { false }
    #if os(tvOS)
    package var menuGoesBack: Bool { false }
    package func menuBack() {}
    #endif

    #if EXACT_INSPECT && os(iOS)
    package func inspectTitle(_ view: UIView) -> UInt32? { nil }
    package func inspectPlace(of node: NodeView) -> (() -> CGRect?)? { nil }
    package func inspectNode(in bar: UINavigationBar, at p: CGPoint) -> UInt32? { nil }
    #endif
    #if EXACT_AGENT
    package var syncScheduled: Bool { false }
    package var tabSelectionInFlight: Bool { false }
    package var allNavigations: [UINavigationController] { [] }
    package var tabBarShows: Bool { false }
    package var retiringRoots: [NodeView] { [] }
    package func drawnByBar(_ v: NodeView, shown: String) -> String? { nil }
    package func paintedForBars() -> [NodeView] { [] }
    package func barItem(ofTab index: Int) -> UITabBarItem? { nil }
    package func tabBarStands(for node: NodeView) -> Bool { false }
    package func observation() -> [String: Any] { ["linked": false] }
    package func submitSearch(_ editor: UITextField) -> Bool { false }
    package func agentBack() -> String? { nil }
    package var splitObservation: [String: Any] { ["installed": false] }
    package func activateChrome(_ node: NodeView, before: (CGPoint?) -> Bool) -> [String: Any]? { nil }
    package func headerLayout(itemBox: (NodeView) -> BarLayoutBox?) -> [UInt32: BarLayoutBox] { [:] }
    package func backButtonBar(_ node: NodeView) -> UINavigationBar? { nil }
    package func drawnSearch(_ node: NodeView) -> UITextField? { nil }
    package func searchChrome(_ node: NodeView) -> [String: Any]? { nil }
    package func collapsedSearch(_ node: NodeView) -> (view: UIView, box: CGRect, activate: () -> Bool)? { nil }
    package func barButtonItem(_ node: NodeView) -> (bar: UINavigationBar, item: UIBarButtonItem, of: UINavigationItem)? { nil }
    #if os(iOS)
    package func bottomItem(_ id: UInt32) -> (UIBarButtonItem, UINavigationController)? { nil }
    package func madeBarItems() -> [(id: UInt32, item: UIBarButtonItem)] { [] }
    #endif
    package func searchScopeTabs(of segments: UISegmentedControl) -> [UInt32]? { nil }
    #endif
}

/// Route modals where the composition links none: nothing is ever presented.
package final class NoModals: ModalHosting {
    package init() {}
    package func prepare(_ batch: Batch) {}
    package func inheritFromAncestors() {}
    package func retainsRemovedView(_ node: NodeView) -> Bool { false }
    package func contentChanged(_ node: NodeView) {}
    package func inertBehind(_ view: UIView) -> Bool { false }
    package func mounts(_ view: UIView) -> Bool { false }
    package func surfaces(includingRetiring: Bool) -> [SessionSurface] { [] }
    package func reset() {}
    package func unmounted() {}
    package func drainRetiredForBackground() {}
    #if os(iOS)
    package func statusBarChanged() {}
    package func fittedPublication(for routeID: UInt32, view: UIView, block: CGRect) -> FittedPublication? { nil }
    package func rollbackFittedPublications() {}
    package func commitFittedPublications() {}
    package func refreshFittedSheets() {}
    package func takeClearedFitUnsettled() -> [UInt32] { [] }
    package func rollbackClearedFitUnsettled() {}
    package func commitClearedFitUnsettled() {}
    #endif
    package var defersFocus: Bool { false }
    package var inTransition: Bool { false }
    package var coordinateView: UIView? { nil }
    #if os(iOS)
    package var statusBarScope: (covering: UIView?, presented: [UIView]) { (nil, []) }
    #endif
    package var controllers: [UIViewController] { [] }
    package var navigations: [UINavigationController] { [] }
    package var topNavigation: UINavigationController? { nil }
    package var owner: UIViewController? { nil }
    package var routes: [(node: NodeView, kind: String)] { [] }
    package var mounted: [(mount: PresentationMount, route: NodeView)] { [] }

    #if EXACT_AGENT
    package var active: Bool { false }
    package var presentation: String? { nil }
    package var closedby: String? { nil }
    package var inspectionRetiring: [UIView] { [] }
    package var drawnScales: [(route: NodeView, kind: String, scale: CGFloat)] { [] }
    package func agentDismiss() -> String? { nil }
    #endif
}
#endif
