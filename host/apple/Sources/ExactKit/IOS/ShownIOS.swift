// What the last frame showed, which alone moves in an animation UIKit has
// open around a batch. UIKit animates a layer from its current value to the
// one set inside the animation; for a view no frame has shown, that value is
// a place nobody saw, and the view flies in from it. UIKit's own containers
// lay a new view out before they animate (a child controller's view before
// its transition), and CSS starts no transition for an element that was not
// rendered at the previous style change (CSS Transitions 1 §3): a view made,
// put in a window or shown again since the last frame takes its place at
// once, and the views that showed move with UIKit's animation. Outside an
// animation UIKit has open nothing moves: UIKit's controls animate their own
// parts whenever they are laid out with animations on (a segmented control's
// selection, from where an earlier layout of the same turn put it), so every
// change there is made with animations off. A choice a control shows is the
// control's own to animate, and its host sets it apart (`Segments.sync`).
#if os(iOS) || os(tvOS)
import UIKit

/// Whether a frame has shown a view where it is (`Presenter.showed`).
enum Shown {
    /// Core Animation has had no copy of it since it was made as its node.
    case uncopied
    /// No commit has shown it where it is since it was last unshown.
    case unshown
    /// A commit showed it where it is, in a window, not hidden.
    case showed
}

extension Presenter {
    /// `view` is made as a node: a new view, or one lent to another node.
    func made(_ view: NodeView) {
        view.shown = .uncopied
        unshown(view)
    }

    /// `view` is not shown by the last frame: made, put in a window, taken
    /// out of one, or shown again (`isHidden`). Core Animation's next commit
    /// shows it if it is in a window then, not hidden; one out of a window
    /// waits for the commit after it moves into one (`didMoveToWindow`).
    func unshown(_ view: NodeView) {
        if view.shown == .showed || view.layer.presentation() != nil { view.shown = .unshown }
        guard view.window != nil else { return }
        if awaitingFrame.isEmpty {
            // After Core Animation's commit (order 2000000), as `NativeViews.activateAfterCommit`
            // waits for it; exit covers a turn that never waits.
            let observer = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeWaiting.rawValue | CFRunLoopActivity.exit.rawValue, false, 2_000_001) { [weak self] _, _ in
                self?.committed()
            }
            CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        }
        awaitingFrame.append(WeakNodeView(view: view))
    }

    /// The turn's views that Core Animation committed in a window, shown:
    /// what its presentation copy has is what was last set, the view shown
    /// where it is. One whose place is not committed yet (a commit an open
    /// explicit transaction holds back: no copy, or an old one from an
    /// earlier time in a window, hidden or elsewhere) waits for a later turn
    /// while its window is one a scene shows, the only windows on screen.
    /// A view `shown(_:)` found shown earlier in the turn stays shown,
    /// though an animation may since have moved its copy.
    package func committed() {
        let waiting = awaitingFrame
        awaitingFrame = []
        for entry in waiting {
            guard let view = entry.view, view.shown != .showed, let window = view.window, !view.isHidden else { continue }
            if Self.committedInPlace(view) { view.shown = .showed }
            else if window.windowScene != nil, !window.isHidden { unshown(view) }
        }
    }

    /// What Core Animation has of `view` is where it is, shown.
    private static func committedInPlace(_ view: NodeView) -> Bool {
        guard let shown = view.layer.presentation() else { return false }
        return !shown.isHidden && shown.position == view.layer.position && shown.bounds == view.layer.bounds
    }

    /// Whether a commit has shown `view` where it is. One Core Animation had
    /// no copy of is shown by the first commit that has it in place, even one
    /// before `committed`, as that copy can only be the commit's: UIKit
    /// commits the turn's layers as it brings up the keyboard, then lays the
    /// window out for the keys inside their animation. It stays shown while
    /// that animation moves it, so its subviews move with it. A view that had
    /// a copy (put back, in another cell, shown again) may have one of another
    /// place, and waits for `committed`.
    private func shown(_ view: NodeView) -> Bool {
        if view.shown == .uncopied, Self.committedInPlace(view) { view.shown = .showed }
        return view.shown == .showed
    }

    /// `view` is shown again (`isHidden` lifted): unshown if the last commit
    /// had it hidden, or never had it; a hide lifted before any commit (a
    /// capture's) leaves what showed as it was.
    func shownAgain(_ view: NodeView) {
        if view.layer.presentation()?.isHidden != false { unshown(view) }
    }

    /// Whether the last frame showed `view` where it is: it and every node
    /// above it, none hidden now.
    package func showed(_ view: NodeView) -> Bool {
        var at: UIView? = view
        while let v = at {
            if let node = v as? NodeView, node.isHidden || !shown(node) { return false }
            at = v.superview
        }
        return true
    }

    /// Makes `change` to `view` (its op, its frame, its parts' layout) inside
    /// the animation UIKit has open around it only if the last frame showed
    /// the view; otherwise, an animation open or not, with UIKit's animations
    /// off, so that it appears where it is laid out.
    package func moveOrPlace(_ view: @autoclosure () -> NodeView?, _ change: () -> Void) {
        if Presenter.animationMayBeOpen, view().map(showed) == true { return change() }
        UIView.performWithoutAnimation(change)
    }

    /// Whether UIKit has an animation open, or may (`inPaneLayout`).
    package static var animationMayBeOpen: Bool { paneLayout || UIView.inheritedAnimationDuration > 0 }
    nonisolated(unsafe) private static var paneLayout = false

    /// `work` in an arranged pane's layout. The animation that `updateArrangement(_:animated:)` lays the panes out in has no
    /// `inheritedAnimationDuration`.
    static func inPaneLayout(_ work: () -> Void) {
        let outer = paneLayout
        paneLayout = true; defer { paneLayout = outer }
        work()
    }
}

extension NodeView {
    /// Makes `change` to this node or to a view the host keeps for it (its
    /// scroller's band, a native control or a cell over it) by
    /// `Presenter.moveOrPlace`: a view `new` under it, made or put there
    /// since the last frame, takes its place at once.
    package func moveOrPlace(new: Bool = false, _ change: () -> Void) {
        guard let presenter else { return UIView.performWithoutAnimation(change) }
        presenter.moveOrPlace(new ? nil : self, change)
    }
}
#endif
