// @ref LLP 1047.001 D4 — a grouped list (LLP 1084) is a linked capability:
// its implementation is the `ExactGroupedLists` module, which an app's
// composition links only when its plan uses one, and installs here. The core
// names no grouped-list type; without the module, a plan with a grouped list
// is refused at boot (`Unlinked("grouped_lists")`), so nothing below is asked.
#if os(iOS) || os(tvOS)
import UIKit

/// What the core asks of the grouped lists a presenter shows.
package protocol GroupedLists: AnyObject {
    /// Before a batch: every carried row back where the presenter put it.
    func prepare()
    /// Before a batch of `ops`: the carried rows it must read at home go
    /// back, every row of a list where it changes what they were carried
    /// from in a way their cells cannot follow.
    func prepare(_ ops: [BatchOp])
    /// A `children` op places `want` in `container`: those the presenter
    /// places, without the rows a list carries from there, which stay in
    /// their cells.
    func placing(_ container: UIView, _ want: [NodeView]) -> [NodeView]
    /// The rows carried from `container`, which are placed from it on the pixel grid.
    func carried(from container: UIView) -> [NodeView]
    /// Where a row a list carries is drawn in its cell when layout places
    /// it at `place` in its parent; nil for a view no list carries.
    func cellFrame(of view: NodeView, at place: GridPlace) -> CGRect?
    /// After a batch; `changed` is the touched views and their ancestors.
    func sync(changed: Set<UInt32>?)
    /// The list `id`'s owner changed its frame outside a batch (`setReach`): the list's geometry follows.
    func geometryChanged(_ id: UInt32)
    /// `route` moved into or out of a split's column, where its lists' grounds are the column's: each list under it
    /// paints its box again and takes its place's ground.
    func placeChanged(under route: UIView)
    /// Whether some list holds a custom row's views in its cells.
    var carriesRows: Bool { get }
    func reset()
    /// The collection view a wheel on `id` scrolls.
    func scroller(for id: UInt32) -> UIScrollView?
    /// The fresh model's rows by section, in document order.
    func rows(for id: UInt32) -> [[UInt32]]?
    /// Row geometry from the native layout, never the hidden authored boxes.
    func projectedRect(for node: NodeView, in scroll: UIScrollView) -> CGRect?
    /// The rows between what `scroll` shows and the one holding `node` sized
    /// by their cells, so `projectedRect` is where the row will stay.
    func measure(toward node: NodeView, in scroll: UIScrollView)
    /// Visible rows in native reading order, for preserving the reading position.
    func scrollAnchors(for id: UInt32) -> [(node: NodeView, y: CGFloat)]
    /// Whether a list draws `id` (a row, or a row's toggle or detail button).
    func draws(_ id: UInt32) -> Bool
    /// A route's screen is about to show again (a pop back to it, with the
    /// transition it rides, if any): the rows its lists kept selected under
    /// the screen they pushed let go (LLP 1115.000 D11.3).
    func appearing(_ route: NodeView, alongside coordinator: UIViewControllerTransitionCoordinator?)
    /// The agent's reveal of what a list draws or carries: its row's cell
    /// scrolled into `port` (the collection view's visible part, in its
    /// bounds), with or without a cell now. Nil for a node no list draws or
    /// carries; else whether the list scrolled.
    func reveal(_ id: UInt32, port: (UIScrollView) -> CGRect) -> Bool?
    /// Where a real finger aimed at `node` lands, for a row a list draws.
    func shown(_ node: NodeView) -> GroupedAim?
    /// Show a press on a row a list draws or carries as its cell's highlight;
    /// false when the row's own view shows it.
    func press(_ node: NodeView, down: Bool) -> Bool
    /// The cell a list carries custom row `node` in, where its press is the
    /// cell's highlight (`press`): a context menu lifts the whole cell, its
    /// highlight with it, as a collection view lifts its own; nil otherwise.
    func cell(carrying node: NodeView) -> UIView?
    /// The cell a list shows custom row `node` in, whatever its press: where
    /// a menu that lifted it returns to.
    func carrier(of node: NodeView) -> UIView?
    /// The shape a context menu lifts carried row `node`'s cell in: beside
    /// its detail, a sidebar's row is inset and rounded, as UIKit draws its
    /// press and selection; nil elsewhere, where the whole cell lifts.
    func liftShape(of node: NodeView) -> UIBezierPath?
    /// Runs the press of a tapped custom row `node` whose press is its
    /// cell's as UIKit's selection runs a tapped standard row's
    /// (`GroupedListView.pressSelected`); false for any other node, whose
    /// press its caller runs.
    func pressSelected(_ node: NodeView, _ press: () -> Void) -> Bool
    /// The agent's `tap` on a row UIKit draws.
    func activate(_ node: NodeView, before: (CGPoint?) -> Bool) -> [String: Any]?
    /// The custom choice row whose carried radio is `node`.
    func radioRow(for node: NodeView) -> NodeView?
    /// Select a carried radio row from its non-control content, keeping a nested press's target.
    func selectRadioRow(from node: NodeView, pressing target: NodeView?) -> UInt32?
    /// `layout <id>`'s native fields for a list or a row it draws.
    func observation(_ node: NodeView) -> [String: Any]?
    // LLP 1080.001 D3: what the inspection walk accounts for.
    func inspectionOwns(_ view: UIView) -> Bool
    func hides(_ node: NodeView) -> Bool
    func hidSection(_ node: NodeView) -> Bool
    func projects(_ view: UIView) -> Bool
    /// The authored parent of a row carried into a cell.
    func logicalParent(of view: UIView) -> UIView?
    #if os(iOS)
    /// The grouped list that projects this authored reorder grip into a UIKit accessory.
    func reorderList(for grip: NodeView) -> UInt32?
    func reorderResponder(for grip: NodeView, accessibility: Bool) -> UIView?
    /// Close the swipe actions revealed in the list that draws row `id`.
    func closeSwipe(row id: UInt32)
    #endif
}

extension NodeView {
    /// The visible cell receives the keys for the grip UIKit projects.
    package func projectedReorderResponder(accessibility: Bool = false) -> UIView? {
        #if os(iOS)
        guard props["reorderFor"] != nil, !formDisabled, !inert, !cssVisibilityHidden else { return nil }
        return presenter?.groupedLists?.reorderResponder(for: self, accessibility: accessibility)
        #else
        return nil
        #endif
    }
}

/// Where a finger aimed at a row a list draws lands (LLP 1080.000 D4): a
/// view inside a collection view's port, or why it can't.
package enum GroupedAim { case view(UIView, port: UIScrollView), refused(String) }

/// A grouped list's collection view, which scrolls in its list's place
/// (LLP 1084 D8).
package protocol GroupedScroller: UIScrollView {
    /// The list's node while this collection view is its `scrollView`: nil before the list
    /// mounts and after it is removed.
    var scrollingNode: NodeView? { get }
}

/// The grouped lists module's hooks, installed by the composition.
package enum GroupedListsLink {
    /// A presenter's grouped lists.
    package static var make: ((Presenter) -> GroupedLists)?
    /// The row and part of a grouped list's cell that a view is in.
    package static var part: ((UIView?) -> [String: Any]?)?
}
#endif

#if os(iOS)
/// A view that stands for a node the page hides, whose long press opens the
/// node's context popover: a grouped list's cell, or a navigation bar's title.
package protocol GroupedMenuSurface: AnyObject {
    var menuSource: NodeView? { get }
    /// The outline its lift takes in place of its bounds' rounded rectangle: a plain list's cell whose ground runs on
    /// past its frame (`GroupedCell.groundPath`); nil for none
    var liftOutline: UIBezierPath? { get }
}
extension GroupedMenuSurface {
    package var liftOutline: UIBezierPath? { nil }
}

/// A navigation bar's title that stands for its header's pressable group,
/// which the page hides while the bar shows it (LLP 1021 §5.1, LLP 1075.003
/// §9.10). Its menu stands only while the bar shows it for that group.
package protocol TitleMenuSurface: GroupedMenuSurface {
    /// Whether the bar shows this title for `menuSource` now
    var showsSource: Bool { get }
    /// The avatar's view and its outline, which a lift with no preview row
    /// shows alone (LLP 1021 §5.1)
    var avatarLift: (view: UIView, outline: UIBezierPath)? { get }
}

extension Presenter {
    package func syncGroupedMenu(on view: UIView & GroupedMenuSurface) {
        menus.context.syncProjected(view)
    }
}
#endif
