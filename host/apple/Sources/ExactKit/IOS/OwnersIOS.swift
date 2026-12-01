// @ref LLP 1123 D2 — session ownership and presentation crossings.
#if os(iOS) || os(tvOS)
import UIKit

/// Every node a press traversed, with the inertness rule from that side of
/// the first presentation crossing. Held identities survive no pool reuse.
struct PressPath {
    private var nodes: [(held: HeldNode, crossed: Bool, epoch: UInt64, cancellation: UInt64, inWindow: Bool)] = []
    private var openings: [() -> Bool] = []
    private let reachedTarget: Bool
    let bubbled: Bool
    var presentationsOpen: Bool { openings.allSatisfy { $0() } }

    init(from source: UIView, to target: UIView? = nil, presenter: Presenter, trackOpenings: Bool = true) {
        var at: UIView? = source, crossed = false
        while let view = at {
            if let node = view as? NodeView { nodes.append((HeldNode(node), crossed, node.pressEpoch, node.pressCancellationEpoch, node.window != nil)) }
            if view === target { break }
            if trackOpenings, let open = presenter.menus.pressLifetime(of: view) { openings.append(open) }
            let parent = presenter.pressParent(of: view)
            crossed = crossed || parent !== view.superview
            at = parent
        }
        reachedTarget = target == nil || at === target
        bubbled = crossed
    }

    func holdFeedback(_ feedback: RecognizedPress) {
        for entry in nodes { entry.held.node?.recognizedPress = feedback }
    }

    /// Focus may reparent a contact, but cannot undo a disable or inert cancellation.
    func survivesFocus(in presenter: Presenter) -> Bool {
        reachedTarget && presentationsOpen && nodes.allSatisfy { entry in
            guard let node = entry.held.live(in: presenter) else { return false }
            return node.pressCancellationEpoch == entry.cancellation && !node.disabled && !(entry.crossed ? node.authoredInert : node.inert)
        }
    }

    func isLive(in presenter: Presenter) -> Bool {
        reachedTarget && presentationsOpen && nodes.allSatisfy { entry in
            guard let node = entry.held.live(in: presenter) else { return false }
            // A node in a window when captured must still be in one.
            return node.superview != nil && (node.window != nil || !entry.inWindow) && node.pressEpoch == entry.epoch
                && !node.disabled && !(entry.crossed ? node.authoredInert : node.inert)
        }
    }
}

extension Presenter {
    /// Whether `view` is mounted in this session: in its document, or in a
    /// presentation beside it.
    func mounts(_ view: UIView) -> Bool {
        inDocument(view) || surface(containing: view).map { $0.kind != .document } == true
    }

    /// Where a finger reaches `view`, in viewport points (the viewport's
    /// coordinates less its scrolling, as the agent's boxes are): the
    /// viewport for the document; for a presentation's content, its
    /// presentation's view within the window; over a dialog's sheet, the
    /// popover's layer there.
    func reach(of view: UIView) -> CGRect {
        let mount = port(of: view)
        guard mount !== viewport, let window = viewport.window else { return CGRect(origin: .zero, size: viewportSize) }
        let shown = mount.convert(mount.bounds, to: nil).intersection(window.bounds)
        return viewportPoints(viewport.convert(shown, from: nil))
    }

    /// Ends editing wherever the session is mounted; whether any editor resigned. A bar's search field ends
    /// through its search, which holds the end back while UIKit moves the bar into search (`HeaderSearch.resign`).
    @discardableResult
    package func endEditing(pressed view: UIView? = nil) -> Bool {
        #if os(iOS)
        // Rows in UIKit's search results leave that search field editing.
        if let view, let results = navigation.searchResultsSurface, view.isDescendant(of: results),
           editor?.headerSearch != nil { return false }
        #endif
        if navigation.resignSearch() { return true }
        return presentations(includingRetiring: true).reduce(documentHost.endEditing(true)) { $1.endEditing(true) || $0 }
    }

    /// The next view reached by a touch or its listeners: the superview,
    /// except that a presented route, a dialog's sheet and a lifted popover
    /// bubble to their authored parent outside the presentation. The agent
    /// and accessibility activation take the same steps as a real touch.
    package func listenerParent(of view: UIView) -> UIView? {
        if let node = view as? NodeView, let parent = dialogs.authoredParent(of: node) { return parent }
        if let parent = menus.logicalParent(of: view) { return parent }
        if let node = view as? NodeView, navigation.routeSurfaces[node.id]?.node === node, modals.mounts(node) {
            return eventParent(of: node)
        }
        return navigation.searchResultsParent(of: view) ?? navigation.lifted?.parent(of: view) ?? view.superview
    }

    /// The next view a press bubbles to (`listenerParent`), through a
    /// `portal` mover's declaration (LLP 1013.002 D1).
    package func pressParent(of view: UIView) -> UIView? {
        declaredParent(of: view) ?? listenerParent(of: view)
    }

    package func authored(_ view: UIView, inside ancestor: UIView) -> Bool {
        sequence(first: view, next: listenerParent).contains { $0 === ancestor }
    }

    /// The view a press on `target`, reached from `start` (`pressParent`),
    /// must land in: the target, or, when the walk left a presentation for a
    /// logical ancestor in another mount, whose own box is not under the
    /// finger (LLP 1123 D2), the content where the press began.
    func pressBox(of target: UIView, from start: UIView) -> UIView {
        var at: UIView? = start, box: UIView?
        while let cur = at, cur !== target {
            let up = pressParent(of: cur)
            // Panel siblings stay within their parent's box. Bar items and the
            // tab accessory are held apart from it.
            if box == nil, up !== cur.superview {
                if let liftedBox = navigation.lifted?.pressBox(crossing: cur, from: start) { box = liftedBox }
                else if up !== navigation.lifted?.parent(of: cur) { box = start }
            }
            at = up
        }
        return at == nil ? target : box ?? target
    }

    /// The openings a press crosses before reaching `target`, or through
    /// the whole listener ancestry when no target is given. Capture before
    /// callbacks: closing and reopening the same view ends the old press.
    func pressLifetimes(from start: UIView, to target: UIView? = nil) -> [() -> Bool] {
        var lifetimes: [() -> Bool] = [], at: UIView? = start
        while let view = at, view !== target {
            if let open = menus.pressLifetime(of: view) { lifetimes.append(open) }
            // The openings around where the press is shown, not its declaration's.
            at = listenerParent(of: view)
        }
        return lifetimes
    }

    /// The port `view` is mounted in: its presentation's mount, or the
    /// viewport.
    func port(of view: UIView) -> UIView {
        guard let surface = surface(containing: view), surface.kind != .document else { return viewport }
        return surface.view
    }

    /// Reveals the field being edited as the keys move, unless it is in a
    /// presentation, whose editor waits for the keys to settle
    /// (`keyboardSettled`).
    func revealEditorAsTheKeysMove() {
        if editor.map({ !modals.mounts($0) }) ?? true { revealFocusedEditor() }
    }

    #if !os(tvOS)
    /// The keys stopped moving: an editor in a presentation is revealed in
    /// its route once the route's blocks are told and laid out
    /// (`OwnerBlocks.revealOnceTold`), behind a slice in flight as they are.
    /// UIKit lays a medium sheet out under the keys before it grows the
    /// sheet for them, the route a point tall for a frame, and a reveal into
    /// that left the route scrolled, taking the next detent drag.
    @objc func keyboardSettled(_ n: Notification) {
        updateKeyboardEndFrame(from: n)
        refitKeyboard()
        guard keyboardTop != nil else { return }
        owners.revealOnceTold()
    }
    #endif

    /// The authored node containing the live keyboard editor, including a projected field.
    var editor: NodeView? {
        guard let native = keyboardEditor else { return nil }
        return views.values.first(where: { $0.headerField === native }) ?? NodeView.innermost(native)
    }

    /// The keys' reveal of the field being edited (`revealEditorAsTheKeysMove`,
    /// `revealSettledEditor`). A native module's input may fill a large
    /// wrapper: reveal its caret, not that wrapper's far edge. The input keeps
    /// its own internal scrolling.
    func revealFocusedEditor() {
        guard let editor else { revealOwed = false; return }
        // Hold the reveal while a finger drags the keyboard, whose offset is the finger's, and run it as the drag ends
        guard !interactiveKeyboardDrag else { holdReveal(); return }
        revealOwed = false
        if editor.field == nil, editor.textArea == nil,
           let native = FirstResponder.current as? UIView, let input = native as? UITextInput,
           let end = input.selectedTextRange?.end, let view = input.textInputView {
            let caret = input.caretRect(for: end)
            if !caret.isNull, !caret.isInfinite {
                let height = min(caret.height, view.bounds.height)
                let y = min(max(caret.minY, view.bounds.minY), view.bounds.maxY - height)
                let rect = native is UITextField ? view.bounds : CGRect(x: caret.minX, y: y, width: caret.width, height: height)
                reveal(editor, rect: view.convert(rect, to: editor))
                return
            }
        }
        reveal(editor)
    }

    /// Reveal after native blocks and any pending list fill have settled.
    func revealSettledEditor() {
        guard keyboardTop != nil else { return }
        if ExactEnv.agentFreezes { revealFocusedEditor() } else { UIView.animate(withDuration: 0.25) { self.revealFocusedEditor() } }
    }
}
#endif

#if os(iOS) || os(tvOS)
/// The view whose UIKit placement orders a top-layer box (LLP 1123 D2).
package struct TopLayerBox {
    let view: UIView
    /// None: the top route presentation, which shows no box yet (its routes
    /// are mounting, or laid out empty), still begins the modal boundary.
    let frame: TopLayerFrame?
    let modal: UIViewController?
    var backdrop: (bounds: CGRect, excluding: CGRect?)? = nil
    package init(view: UIView, frame: TopLayerFrame?, modal: UIViewController?, backdrop: (bounds: CGRect, excluding: CGRect?)? = nil) {
        (self.view, self.frame, self.modal, self.backdrop) = (view, frame, modal, backdrop)
    }
}

/// Each route's root laid out in its controller's view (LLP 1123 D2): the
/// route is a content owner, and its view's bounds are its containing block
/// (LLP 1115.002 D8.2), as a pane's are on the Mac (BlockHostMac.swift).
/// The runner is told where each route a window shows is: a presented
/// route as a top-layer box, as a dialog is (`openTopLayerFrames`), and
/// any other by a placement, its block in the routes' owner's local
/// coordinates, sent with the block when either changes, so that it keeps
/// its place among its siblings.
package final class OwnerBlocks {
    private unowned let presenter: Presenter
    /// What the runtime was last told, by route: its block, and its
    /// placement unless it is presented.
    private(set) var told: [UInt32: (block: HostBlock, placement: BlockPlacement?)] = [:]
    /// How the routes were last told they show against their stacks' tops,
    /// where not in their stack (`NavigationHosting.routesShown`).
    private(set) var toldShown: [UInt32: BlockShown] = [:]
    /// The given blocks told as a navigation bar's items (LLP 1141.004 D3).
    private var toldBarItems: Set<UInt32> = []
    private var toldSideBars: [UInt32: UIEdgeInsets] = [:]
    private var resetting = false, revealOwed = false
    /// The native changes whose sample the next telling brings (`ExactSession.nativeChange`).
    private var awaiting: [PersonAct] = []
    private var viewChanges = 0
    /// Each block's rectangle in its root's coordinates (`BatchOp.blockRect`),
    /// as the last layout sent it: what an open popover is reported by.
    package private(set) var blockRects: [UInt32: CGRect] = [:]
    /// The block of the owner whose root `id` is laid out at `laid`, in the same coordinates: under the owner layout the
    /// root lies in its content root, the block less what its host clears (LLP 1123 D3), and the block is where layout
    /// places the owner; otherwise `laid`
    package func block(of id: UInt32, laid: CGRect) -> CGRect {
        guard presenter.session?.ownerLayout == true, let block = blockRects[id] else { return laid }
        return block.offsetBy(dx: laid.minX, dy: laid.minY)
    }
    /// How far in from each edge of its block each owner's root lies by its own placement with nothing cleared, top right
    /// bottom left (LLP 1123 D3, "A root its own placement sets in"), as the last batch under the owner layout sent it.
    package private(set) var rootOffsets: [UInt32: UIEdgeInsets] = [:]
    /// Where the owner whose root `id` is laid out at `laid` lies by its own placement, in the same coordinates: its block
    /// set in by its own insets, margins and size with nothing cleared, which a change of its clearance cannot move;
    /// `laid` without the owner layout
    package func placed(_ id: UInt32, laid: CGRect) -> CGRect {
        guard presenter.session?.ownerLayout == true else { return laid }
        return block(of: id, laid: laid).inset(by: rootOffsets[id] ?? .zero)
    }
    #if os(iOS)
    /// Whether each take also samples the shown owners' updates in the pass that takes their blocks,
    /// after UIKit's layout, so a resize step's blocks, placements, bands and targets describe one
    /// native layout, taken when it is told and never while a report waits (LLP 1123 D2,
    /// "Windows"): a session made with the owner layout samples them and sends them with the blocks
    /// (`reports`); a test can set it either way.
    package var samplesOwners: Bool {
        get { sampling ?? (presenter.session?.ownerLayout == true) }
        set { sampling = newValue }
    }
    private var sampling: Bool?
    /// Each shown owner's update as last taken, by its node.
    package private(set) var toldUpdates: [UInt32: OwnerUpdateIOS] = [:]
    /// The updates taken since a sender last took them, each owner's latest, each compared whole with
    /// the one before, so a band or a target that moves at an unchanged size is one; an owner whose
    /// block is taken back has none. What activation sends with the blocks (`takeUpdates`).
    package private(set) var pending: [UInt32: OwnerUpdateIOS] = [:]

    /// The pending updates, taken.
    package func takeUpdates() -> [UInt32: OwnerUpdateIOS] {
        defer { pending = [:] }
        return pending
    }
    /// The session's update as last sent (`reports`).
    private var toldSession: SessionUpdateWire?
    /// The scrollers to write from their terms once the batch's frames stand (`writeScrollers`): those whose terms the
    /// batch brought, and those a new scroll view took kept terms for, in the order asked, with the set of them, and the
    /// buffer a drain walks.
    private var termsCame: [UInt32] = [], termsQueued: Set<UInt32> = [], draining: [UInt32] = []

    /// Under the owner layout, the owners' updates sampled with these blocks and the session's update where it changed,
    /// framed to go with the blocks in one call, which the kernel lays out once (LLP 1123 D2; the amendment of
    /// 2026-11-29, "the insets model", rule 4). Without the owner layout no update is sent: an owner's cover still
    /// pads its root, so its band would be cleared twice.
    private func reports(_ session: ExactSession) -> Data {
        guard samplesOwners, session.ownerLayout else { return Data() }
        let updates = takeUpdates().sorted { $0.key < $1.key }.map { ($0.key, $0.value.encode()) }
        let wire = session.view.map { presenter.sessionUpdate(of: $0) }
        let changed = wire != nil && wire != toldSession
        if changed { toldSession = wire }
        guard !updates.isEmpty || changed else { return Data() }
        return Runtime.reportRecords(updates: updates, registrations: [], session: changed ? wire?.encode() : nil)
    }
    #endif
    init(_ presenter: Presenter) { self.presenter = presenter }

    /// The batch's `block` op, one with no size taking the block away, and under the owner layout its `reach` and
    /// `scrollTerms` ops (`applyReach`).
    func applied(_ op: BatchOp) {
        let name = op.payload["op"] as? String
        if name == "block" { blockRects[op.id] = op.blockRect }
        if name == "rootOffset" {
            let o = (op.payload["offset"] as? [Any])?.compactMap { ($0 as? NSNumber).map { CGFloat($0.doubleValue) } }
            rootOffsets[op.id] = o?.count == 4 ? ScrollInsetsIOS.edgeInsets(o ?? []) : nil
        }
        #if os(iOS)
        if name == "reach" || name == "scrollTerms" { applyReach(op, terms: name == "scrollTerms") }
        #endif
    }

    /// Writes each queued scroller from its terms, the batch's frames standing (LLP 1123 D14), and those its writes ask
    /// for in turn, for at most eight passes; called again as the batch ends, for what its later passes asked for. A
    /// scroller still asked for after the eighth pass waits for the next batch, and the session's log names it.
    func writeScrollers() {
        #if os(iOS)
        var passes = 0
        while !termsCame.isEmpty {
            guard passes < 8 else {
                presenter.session?.log("scroll terms: \(termsCame) still asked for after 8 passes; they are written with the next batch")
                return
            }
            passes += 1
            swap(&termsCame, &draining)
            termsQueued.removeAll(keepingCapacity: true)
            for id in draining { presenter.views[id]?.writeTerms() }
            draining.removeAll(keepingCapacity: true)
        }
        #endif
    }

    #if os(iOS)
    /// LLP 1123 D13, D14: the kernel's reach for a box that does not scroll (a `reach` op), or its terms for a
    /// scroller (`terms`, a `scrollTerms` op), as the runtime sends them when they change (the Apple host's
    /// `emit_reach`). A box's reach is applied at once. A scroller's terms are kept on its node and written, reach and
    /// then insets, once the batch's frames stand and its scroll view is mounted (`writeScrollers`); withdrawn, the
    /// scroller reaches nothing and is not written again.
    private func applyReach(_ op: BatchOp, terms: Bool) {
        guard terms else {
            let r = (op.payload["reach"] as? [Any])?.compactMap { ($0 as? NSNumber).map { CGFloat($0.doubleValue) } }
            presenter.setReach(op.id, r?.count == 4 ? ScrollInsetsIOS.edgeInsets(r ?? []) : .zero)
            return
        }
        guard let v = presenter.views[op.id] else { return }
        let given = ScrollTerms(reply: op.payload)
        v.more.scrollTerms = given
        if given != nil { write(op.id); return }
        if v.scrollView != nil { v.setReach(.zero) }
        (v.scrollView as? any SafeIndicators)?.rewrite = nil
    }

    /// Writes scroller `id` from its terms with the batch's other scrollers (`writeScrollers`), or now outside a batch.
    func write(_ id: UInt32) {
        guard presenter.applying else { presenter.views[id]?.writeTerms(); return }
        if termsQueued.insert(id).inserted { termsCame.append(id) }
    }
    #endif

    /// Every route a navigation holds, the primary stacks' first and each
    /// presentation's after, bottom to top; in each stack in its order, the
    /// route a pop is taking away last until the transition ends. Each with
    /// its controller's view, its block in that view's coordinates, and
    /// whether a window shows that view: a route under a pushed one, or in a
    /// tab not selected, is out of the window.
    private var routes: [(route: any RouteSurface, view: UIView, block: CGRect, shown: Bool, presented: Bool)] {
        // The keyboard's editor, found once for every route's block: finding it asks the responder chain
        let editor = presenter.keyboardEditor
        return presenter.navigation.primaryStacks.flatMap { routes(of: $0, presented: false, editor: editor) }
            + presenter.modals.navigations.flatMap { routes(of: $0, presented: true, editor: editor) }
    }

    /// A stack's routes: a navigation controller's, or a plain tab's one route.
    private func routes(of stack: UIViewController, presented: Bool, editor: UIView?) -> [(route: any RouteSurface, view: UIView, block: CGRect, shown: Bool, presented: Bool)] {
        var controllers = stack.stackRoutes
        if let leaving = (stack as? UINavigationController)?.transitionCoordinator?.viewController(forKey: .from),
           !controllers.contains(where: { $0 === leaving }) { controllers.append(leaving) }
        return controllers.compactMap { controller in
            guard let route = controller as? any RouteSurface, let view = route.bootSurface ?? route.viewIfLoaded,
                  presenter.views[route.node.id] === route.node else { return nil }
            let block = self.block(in: view, editor: editor)
            route.fitContentViewport(in: block, editor: editor)
            return (route, view, block, view.window != nil && !block.isEmpty, presented)
        }
    }

    /// A native route keeps its controller's bounds and avoids only its own keyboard.
    /// Authored chrome keeps the document's allocation.
    package func block(in view: UIView) -> CGRect { block(in: view, editor: presenter.keyboardEditor) }

    /// `block(in:)`, the keyboard's editor (`Presenter.keyboardEditor`) given
    private func block(in view: UIView, editor: UIView?) -> CGRect {
        var block = view.bounds
        if ExactEnv.authoredChrome, let document = presenter.navigation.container, view.isDescendant(of: document) {
            let end = view.convert(CGPoint(x: 0, y: document.bounds.height), from: document).y
            block.size.height = max(0, min(block.height, end - block.minY))
            return block
        }
        // Under the owner layout the block is the controller's bounds, which the kernel clears the keyboard's occupancy
        // from (LLP 1123 D3, D7), or a paired search's route takes the keys in its scrollers ("Paired search"); a
        // block that also ended at the keys would have its bottom band cleared above them
        if presenter.session?.ownerLayout == true { return block }
        if let search = presenter.navigation.searchContentBlock(in: view) { return search }
        // Outside paired search, an editor in the content shortens its own block.
        guard editor?.isDescendant(of: view) == true else { return block }
        #if !os(tvOS)
        if let sheet = presenter.modals.coordinateView, view.isDescendant(of: sheet),
           let top = presenter.keyboardGuideTop(in: sheet) {
            let end = view.convert(CGPoint(x: 0, y: top), from: sheet).y
            block.size.height = max(0, min(block.height, end - block.minY))
        } else if presenter.keyboardPolicy == "resizes-content", let top = presenter.keyboardTop, let window = view.window {
            let end = view.convert(CGPoint(x: 0, y: top), from: window).y
            block.size.height = max(0, min(block.height, end - block.minY))
        }
        #endif
        return block
    }

    /// Each presented route a window shows; the top live modal stack's
    /// first box begins its boundary. Retiring routes remain visible but
    /// claim no modal boundary (LLP 1123 D2).
    var presented: [TopLayerBox] {
        let top = presenter.modals.topNavigation, editor = presenter.keyboardEditor
        var boxes = presenter.modals.navigations.flatMap { nav in
            let backdrop = (nav === top ? nav.parent?.presentationController : nil)
                .flatMap { NativeGeometry.sheetBackdrop(of: $0, in: presenter.viewport) }
                .map { (presenter.viewportPoints($0.bounds), $0.excluding.map(presenter.viewportPoints)) }
            return routes(of: nav, presented: true, editor: editor).filter(\.shown).map { route in
                TopLayerBox(view: route.view,
                            frame: (route.route.node.id, presenter.viewportPoints(NativeGeometry.convert(route.block, from: route.view, to: presenter.viewport)), nil),
                            modal: nav === top ? nav : nil, backdrop: backdrop)
            }
        }
        if let top, !boxes.contains(where: { $0.modal === top }) { boxes.append(TopLayerBox(view: top.view, frame: nil, modal: top)) }
        return boxes
    }

    /// `act`, a native change's (`ExactSession.nativeChange`), ends once the next telling after UIKit's layout has
    /// told what the change brought, or found it unchanged; a newer change's act takes over from an older one's.
    package func awaitSample(_ act: PersonAct?) {
        guard let act, let session = presenter.session else { return }
        for older in awaiting { session.releaseAct(older) }
        awaiting = [act]
        DispatchQueue.main.async { [weak self] in self?.publish() }
    }

    /// UIKit may report several routes while a viewport change lays out its containers.
    package func beginViewChange() { viewChanges += 1 }
    package func endViewChange() {
        viewChanges -= 1
        if viewChanges == 0 { publish() }
    }

    /// Gives each route a window shows its block, and an ordinary one its
    /// placement. A route out of the window keeps what it had; a route no
    /// navigation holds gives its block back. Waits for a batch being
    /// applied, as `fit` does, and for a slice in flight (`whenIdle`), and
    /// samples what to tell when it tells it, so a report that waited tells
    /// what is current, and the ones behind it what changed since: none.
    package func publish() {
        guard viewChanges == 0, !resetting, !presenter.resetting else { return } // (a sheet a reset dismisses is the old tree's: never told the runtime replacing it)
        presenter.nativeGeometry.changed()
        if presenter.applying {
            presenter.afterBatch { [weak self] in self?.publish() }
            return
        }
        presenter.session?.whenIdle { [weak self] in
            guard let self else { return }
            if presenter.applying { publish() } else { tell() }
        }
    }

    /// What changed since the runtime was last told, told now.
    private func tell() {
        guard viewChanges == 0, !resetting, !presenter.resetting, let session = presenter.session, session.state != .destroyed else { return }
        // A callback the runtime waits on can make no runtime call: tell
        // once it returns, as `ExactView.fit` resizes then
        if Owner.shared.isServingMain {
            DispatchQueue.main.async { [weak self] in self?.publish() }
            return
        }
        // The native change awaiting this sample ends once what it brought has landed
        let act = awaiting.popLast()
        session.resumeAct(act) {
            let records = takeChanges(shown: true)
            if !records.isEmpty {
                session.applyUnlessEmpty(session.runtime.blocks(records), scrolled: true)
            }
        }
        revealIfOwed()
    }

    /// Sample after UIKit has established containing bounds. A pending fill keeps
    /// its deferred report, which samples again when that fill lands. `shown`:
    /// with how routes show against their stacks' tops (claim kind 23), which
    /// `exact_host_covers` takes and `exact_view` refuses; without, a change
    /// of it is told at the next publication.
    func takeChanges(shown withShown: Bool = false) -> Data {
        #if os(iOS)
        // Exact's reactions to the owners' ledgers, which sampling applies, wait until the take has
        // recorded what it sampled, so one that publishes takes again after it, never within it
        if samplesOwners {
            var records = Data()
            SafeAreaSteps.stepping { records = take(shown: withShown) }
            return records
        }
        #endif
        return take(shown: withShown)
    }

    private func take(shown withShown: Bool) -> Data {
        guard !resetting, !presenter.resetting, !presenter.applying,
              !Owner.shared.isServingMain, let session = presenter.session,
              session.state != .destroyed, !session.fillInFlight else { return Data() }
        var now: [UInt32: (block: HostBlock, placement: BlockPlacement?)] = [:]
        for pane in presenter.navigation.paneBlocks { now[pane.id] = (pane.block, pane.placement) }
        for (id, block) in presenter.navigation.barItemBlocks { now[id] = (block, nil) }
        for (id, block) in presenter.dialogs.containingBlocks { now[id] = (block, nil) }
        var sideBars: [UInt32: UIEdgeInsets] = [:]
        #if os(iOS)
        var sampled: [UInt32: OwnerUpdateIOS] = [:]
        let sample = { (id: UInt32, controller: UIViewController, view: UIView) in
            guard self.samplesOwners else { return }
            var update = OwnerUpdateIOS.sample(controller: controller, view: view, session: session.view)
            update.holdsEditor = self.presenter.ownsKeyboard(in: view)
            // The visible fallback list's route, while a paired search's results hide, takes the paired search rule
            // with its ordinary band, as the results do (LLP 1123, "Paired search"); the writer reads that band too
            let paired = self.presenter.navigation.pairedFallback(in: view)
            if let paired {
                update.band?.bottom = paired.bottom
                update.paired = .some(paired.field)
            }
            view.ordinaryBand = paired.flatMap { _ in update.band }
            sampled[id] = update
        }
        #endif
        for (route, view, block, shown, presented) in routes {
            let id = route.node.id
            guard shown else {
                if let held = told[id] { now[id] = held }
                else if !block.isEmpty {
                    // A retained controller may rejoin below the top after
                    // leaving the stack. Its loaded bounds still own its
                    // content; no placement is claimed while it is offscreen.
                    now[id] = (.size(block.size), nil)
                }
                continue
            }
            #if os(iOS)
            if !presented, !ExactEnv.authoredChrome, let tabs = presenter.navigation.tabController, route.tabBarController === tabs {
                let insets = tabs.barInsets(beside: view)
                if insets != .zero { sideBars[id] = insets }
            }
            #endif
            now[id] = (.size(block.size), presented ? nil : placement(of: route, block: block, in: view))
            #if os(iOS)
            sample(id, route, view)
            #endif
        }
        if let results = presenter.navigation.measureSearchResults(), let owner = presenter.navigation.container, !results.block.isEmpty {
            let placement = results.shown && results.view.window != nil
                ? BlockPlacement(rect: NativeGeometry.convert(results.block, from: results.view, to: owner), within: owner.id)
                : told[results.root.id]?.placement
            now[results.root.id] = (.stretch(results.block.size), placement)
        }
        #if os(iOS)
        // The results' band is their ordinary band, and a paired search receives there (LLP 1123, "Paired search")
        if samplesOwners, let results = presenter.navigation.sampleSearchResults() {
            var update = OwnerUpdateIOS.sample(controller: results.controller, view: results.view, session: session.view)
            update.band?.bottom = results.bottom
            update.paired = .some(results.field)
            sampled[results.root.id] = update
        }
        #endif
        #if os(iOS)
        if #available(iOS 27.1, *) {
            let panes = samplesOwners ? presenter.arrangements.shownPanes : [:]
            for (id, pane) in presenter.arrangements.blocks {
                now[id] = pane
                if let holder = panes[id] { sample(id, holder, holder.view) }
                guard pane.placement?.rect.isEmpty == false, !ExactEnv.authoredChrome,
                      let tabs = presenter.navigation.tabController, let view = presenter.views[id]?.superview else { continue }
                let insets = tabs.barInsets(beside: view)
                if insets != .zero { sideBars[id] = insets }
            }
        }
        #endif
        var blocks: [(UInt32, HostBlock?)] = [], placements: [(UInt32, BlockPlacement?)] = []
        for (id, entry) in now {
            if told[id]?.block != entry.block { blocks.append((id, entry.block)) }
            if told[id]?.placement != entry.placement { placements.append((id, entry.placement)) }
        }
        #if os(iOS)
        if samplesOwners {
            for (id, update) in sampled where toldUpdates[id] != update { pending[id] = update }
            for id in Array(pending.keys) where now[id] == nil { pending[id] = nil }
            toldUpdates = sampled
        }
        #endif
        // A block taken back forgets its placement with it
        blocks += told.keys.filter { now[$0] == nil && presenter.views[$0] != nil }.map { ($0, nil) }
        told = now
        // A bar item's block is told as one; one taken back is none
        let items = Set(presenter.navigation.barItemBlocks.keys)
        let barItems = items.subtracting(toldBarItems).map { ($0, true) }
            + toldBarItems.subtracting(items).filter { presenter.views[$0] != nil }.map { ($0, false) }
        toldBarItems = items
        let given = Set(blocks.compactMap { id, block in block == nil ? nil : id })
        let sideChanges = Set(sideBars.keys).union(toldSideBars.keys).compactMap { id -> (UInt32, (CGFloat, CGFloat))? in
            guard sideBars[id] != toldSideBars[id] || given.contains(id), presenter.views[id] != nil else { return nil }
            let sides = sideBars[id] ?? .zero
            return (id, (sides.left, sides.right))
        }
        toldSideBars = sideBars
        #if os(iOS)
        let updates = reports(session)
        #else
        let updates = Data()
        #endif
        guard withShown else {
            if !shownChanges().isEmpty { publish() }
            return Runtime.blockRecords(blocks, placements: placements, barItems: barItems, sideBars: sideChanges) + updates
        }
        let shown = shownChanges()
        toldShown = visibilityClaims()
        return Runtime.blockRecords(blocks, placements: placements, shown: shown, barItems: barItems, sideBars: sideChanges) + updates
    }

    /// How the routes with a block show against their stacks' tops, where
    /// that changed since it was last told (`NavigationHosting.routesShown`).
    private func shownChanges() -> [(UInt32, BlockShown)] {
        let shown = visibilityClaims()
        return Set(toldShown.keys).union(shown.keys).compactMap { id in
            guard toldShown[id] != shown[id], presenter.views[id] != nil else { return nil }
            return (id, shown[id] ?? .inStack)
        }
    }

    private func visibilityClaims() -> [UInt32: BlockShown] {
        var shown = presenter.navigation.routesShown.filter { told[$0.key] != nil }
        for id in presenter.navigation.searchCoveredNodes { shown[id] = .under }
        return shown
    }

    private func revealIfOwed() {
        // Reveal against the blocks just told, after their pending fill
        if revealOwed {
            revealOwed = false
            presenter.revealSettledEditor()
        }
    }

    /// Reveals the editor once the routes' current blocks are told,
    /// after a pending list fill (`keyboardSettled`).
    func revealOnceTold() {
        revealOwed = true
        publish()
    }

    /// Where an ordinary route's block is shown, in the local coordinates
    /// of the routes' owner (`Scrolled::place`), which holds the native
    /// container the route is in, as it holds the route in the document. A
    /// tab's panel does not hold its route in UIKit, so the panel's own
    /// transform and place move nothing UIKit shows, and conversion to the
    /// owner crosses only UIKit's containers, which neither turn nor skew
    /// what they hold: the rectangle is exact, where one converted into a
    /// turned panel would be its bounding box. The conversion leaves out
    /// the owner's transform and every ancestor's, which the runner applies
    /// itself. None while the owner is not in the window.
    private func placement(of route: any RouteSurface, block: CGRect, in view: UIView) -> BlockPlacement? {
        guard let owner = presenter.navigation.container, owner.window != nil, owner.window === view.window else { return nil }
        return BlockPlacement(rect: NativeGeometry.convert(block, from: view, to: owner), within: owner.id, contentOffset: route.contentViewport?.contentOffset)
    }

    /// The runtime is being replaced: the routes `teardown` takes down were
    /// the old runtime's, which is not told, and the new one knows no block.
    func reset(_ teardown: () -> Void) {
        for act in awaiting { presenter.session?.cancelAct(act) }
        awaiting = []
        resetting = true
        teardown()
        resetting = false
        told = [:]
        toldShown = [:]
        toldBarItems = []
        toldSideBars = [:]
        blockRects = [:]
        rootOffsets = [:]
        revealOwed = false
    }
}

extension Presenter {
    /// Open top-layer boxes in UIKit's paint order, back to front (LLP
    /// 1123 D2). A popover's current host decides which sheet it is above:
    /// one opened earlier or outside the dialog stays beneath its card.
    /// The last modal boundary leaves only it and what is above it live.
    package var openTopLayer: TopLayerGeometry {
        let boxes = navigation.topLayerBoxes + owners.presented + dialogs.presented + menus.presented.map {
            // Reported by its block, the viewport's (stage 14 B), as a dialog's sheet is.
            TopLayerBox(view: $0, frame: ($0.id, $0.topLayerFrame(in: viewport, containingBlock: owners.blockRects[$0.id]), nil), modal: nil)
        }
        func path(_ view: UIView) -> [Int] {
            var path: [Int] = [], at = view
            while let parent = at.superview {
                let siblings = NodeView.hitOrder(parent.subviews).reversed()
                path.append(siblings.enumerated().first { $0.element === at }?.offset ?? 0)
                at = parent
            }
            return Array(path.reversed())
        }
        // A presentation not in the window yet is above what presents it.
        func place(_ box: TopLayerBox) -> [Int] {
            guard box.view.window == nil, let presenting = box.modal?.presentingViewController?.viewIfLoaded else { return path(box.view) }
            return path(presenting) + [Int.max]
        }
        let ordered = boxes.enumerated().map { (box: $0.element, path: place($0.element), index: $0.offset) }.sorted {
            $0.path == $1.path ? $0.index < $1.index : $0.path.lexicographicallyPrecedes($1.path)
        }.map(\.box)
        let frames = ordered.compactMap(\.frame)
        let topModal = ordered.last { $0.modal != nil }?.modal
        let modal = topModal.flatMap { controller in
            ordered.firstIndex { $0.modal === controller }.map { at in ordered[..<at].filter { $0.frame != nil }.count }
        }
        let backdrop = ordered.last { $0.modal === topModal && $0.modal != nil }.flatMap { box -> TopLayerBackdrop? in
            guard let id = box.frame?.0, let region = box.backdrop else { return nil }
            return (id, region.bounds, region.excluding)
        }
        if let confirmation = menus.nativeConfirmation {
            return (frames + [(confirmation.id, CGRect.zero, nil)], menus.openModally(confirmation) == true ? frames.count : modal, menus.openModally(confirmation) == true ? nil : backdrop)
        }
        return (frames, modal, backdrop)
    }
    package var openTopLayerFrames: [(UInt32, CGRect)] { openTopLayer.frames.map { ($0.0, $0.1) } }

    /// A rectangle in the viewport's coordinates, less its scrolling: where
    /// a person sees it in the viewport, as the runner reads a top-layer box.
    package func viewportPoints(_ rect: CGRect) -> CGRect {
        rect.offsetBy(dx: -viewport.pageOrigin.x, dy: -viewport.pageOrigin.y)
    }
}
#endif
