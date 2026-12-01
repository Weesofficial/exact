#if os(iOS)
import ObjectiveC
import UIKit

/// The keyboard as its window's guides give it (LLP 1123 D7): a guide that follows an undocked keyboard gives its
/// frame, docked or not, and one that does not has height only while it is docked. Each is the guide of a child that
/// fills the window, with the bottom safe area left out, so it gives the keyboard's own frame. A window's guides follow
/// an interactive dismissal before UIKit's notifications arrive, and a scaled sheet's own guide can end short of the
/// keyboard, so each owner reads this sample converted into its own view (`OwnerUpdateIOS`). It is made with the first
/// keyboard editor: a constraint gives its window a layout engine, which every view added later joins.
package final class KeyboardSampleIOS {
    /// The keyboard's frame in its window, and whether UIKit docks it.
    package struct Sample: Equatable {
        package var frame: CGRect
        package var docked: Bool
    }

    private let following = Probe(followsUndocked: true), docked = Probe(followsUndocked: false)

    nonisolated(unsafe) private static var key: UInt8 = 0

    /// `window`'s sampler, if it has one.
    package static func existing(in window: UIWindow) -> KeyboardSampleIOS? {
        objc_getAssociatedObject(window, &key) as? KeyboardSampleIOS
    }

    /// `window`'s sampler, made and put behind its other views on first use.
    @discardableResult
    package static func install(in window: UIWindow) -> KeyboardSampleIOS {
        if let sampler = existing(in: window) { return sampler }
        let sampler = KeyboardSampleIOS()
        for probe in [sampler.docked, sampler.following] {
            probe.frame = window.bounds
            probe.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            window.insertSubview(probe, at: 0)
        }
        objc_setAssociatedObject(window, &key, sampler, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        KeyboardDrag.joinPansUnderWay(in: window)
        return sampler
    }

    /// The scrollers whose pans are under way in this window, oldest first, each with what gives its padding in the
    /// window's points (`hold`): those in an interactive mode hold its dismiss padding and the keys follow them.
    private var holds: [(scroll: Held, padding: () -> CGFloat)] = []
    private struct Held { weak var scroll: UIScrollView? }
    /// Whether a drag holds the padding now, holders that left the window dropped first: while one does, the keys may
    /// be following it.
    package func holdsNow() -> Bool {
        if prune() { settlePadding() }
        return !holds.isEmpty
    }
    /// The bar's field the keys carried as this window's drags began (`KeyboardDrag.Carried`): decided by the first of
    /// a run of overlapping drags, from the keys at rest, and kept for the others till none holds the padding, or till
    /// the field stops editing, after which a drag's padding is its own until a new run decides again.
    package var carried: KeyboardDrag.Carried? {
        didSet {
            if let ends { NotificationCenter.default.removeObserver(ends) }
            ends = nil
            guard let field = carried?.field else { return }
            ends = NotificationCenter.default.addObserver(forName: UITextField.textDidEndEditingNotification, object: field, queue: .main) { [weak self] _ in
                self?.carried = nil
                self?.settlePadding()
            }
        }
    }
    private var ends: NSObjectProtocol?
    /// Whether this run of pans has decided `carried`.
    private var carriedDecided = false

    deinit {
        if let ends { NotificationCenter.default.removeObserver(ends) }
    }

    /// `scroll`'s drag holds the window's dismiss padding (LLP 1123 D7). UIKit keeps one per window, the value of the
    /// last guide whose value changed, from any view in the window but the window itself, and reads it throughout a
    /// drag, so Exact writes it on this one guide only: the padding of the newest drag that holds it, asked of it as the
    /// padding settles, and 0 once none does (§"Evidence: measured on expo/exact", "Keyboard dismissal"). A drag that
    /// holds it again keeps its place.
    package func hold(for scroll: UIScrollView, padding: @escaping () -> CGFloat) {
        if let i = holds.firstIndex(where: { $0.scroll.scroll === scroll }) { holds[i].padding = padding } else { holds.append((Held(scroll: scroll), padding)) }
        settlePadding()
    }

    /// `hold` with a padding that stays as given.
    package func hold(_ padding: CGFloat, for scroll: UIScrollView) { hold(for: scroll) { padding } }

    /// `scroll`'s drag ended, was cancelled or failed: it holds the padding no longer (`nil` for one already gone). In a
    /// batch the batch's end settles the window (`settle: false`), with whatever else the batch changed.
    package func release(_ scroll: UIScrollView?, settle: Bool = true) {
        holds.removeAll { $0.scroll.scroll === scroll }
        if settle { settlePadding() } else { dirty = true }
    }

    /// The dismiss padding Exact last wrote for this window.
    package var dismissPadding: CGFloat { following.keyboardLayoutGuide.keyboardDismissPadding }

    /// Whether a pan under way here is on a scroll view whose mode the keys follow.
    package var followsFinger: Bool {
        if prune() { settlePadding() }
        return holds.contains { $0.scroll.scroll.map(KeyboardDrag.interactive) ?? false }
    }

    /// Writes the padding again from the pans under way, their modes and paddings as they are now: at a batch's end,
    /// once per window, with every change the batch made. Nothing while no pan is under way.
    package func settle() {
        guard dirty || !holds.isEmpty || !waiting.isEmpty else { return }
        settlePadding()
    }
    /// A pan left during a batch, whose end settles the window (`release`).
    private var dirty = false

    /// Runs `work` on the main queue's next turn once no pan here is one the keys follow, after UIKit has ended the
    /// drag and set the keyboard's end; on the next turn too if none is now.
    package func whenFree(_ work: @escaping () -> Void) {
        waiting.append(work)
        releaseWaiting(free: !followsFinger)
    }
    private var waiting: [() -> Void] = []

    private func releaseWaiting(free: Bool) {
        guard free, !waiting.isEmpty else { return }
        let work = waiting
        waiting = []
        DispatchQueue.main.async { work.forEach { $0() } }
    }

    /// Writes the newest holder's padding, dropping holders that left the window; a write only on change, as one that
    /// leaves the guide's value as it was does nothing.
    private func settlePadding() {
        prune()
        dirty = false
        if holds.isEmpty { carried = nil; carriedDecided = false }
        // The newest holder whose drags the keys still follow: one whose dismissal changed while it held gives way
        let winner = holds.last(where: { $0.scroll.scroll.map(KeyboardDrag.interactive) ?? false })
        // Whether the keys carry the bar's search field is decided once for the window's run of pans, as the first
        // the keys follow appears, from the keys at rest then; a later one takes that, as the keys may be following a
        // finger by then and the field moves with them a little behind (LLP 1123 D7)
        if winner != nil, !carriedDecided, let window = following.window, let keys = sample?.frame {
            carried = KeyboardDrag.carried(in: window, keys: keys)
            carriedDecided = true
        }
        let padding = winner?.padding() ?? 0
        let guide = following.keyboardLayoutGuide
        if guide.keyboardDismissPadding != padding { guide.keyboardDismissPadding = padding }
        releaseWaiting(free: winner == nil)
    }

    /// Drops the pans whose scroll views left the window, saying whether there were any: whoever drops one settles the
    /// padding after it, so the last one's goes with it.
    @discardableResult
    private func prune() -> Bool {
        let window = following.window, count = holds.count
        holds.removeAll { $0.scroll.scroll.map { $0.window !== window } ?? true }
        return holds.count != count
    }

    /// The keyboard now, `nil` while none shows or the sampler is out of its window.
    package var sample: Sample? {
        guard let window = following.window else { return nil }
        let frame = following.keyboardLayoutGuide.layoutFrame
        guard frame.height > 0 else { return nil }
        return Sample(frame: following.convert(frame, to: window), docked: docked.keyboardLayoutGuide.layoutFrame.height > 0)
    }

    /// A clear child the size of its window that takes no touches and no accessibility, whose zero-size dependent
    /// keeps its guide in the window's layout, so the guide's frame is UIKit's as it moves.
    private final class Probe: UIView {
        init(followsUndocked: Bool) {
            super.init(frame: .zero)
            isUserInteractionEnabled = false
            accessibilityElementsHidden = true
            keyboardLayoutGuide.usesBottomSafeArea = false
            keyboardLayoutGuide.followsUndockedKeyboard = followsUndocked
            let dependent = UIView()
            dependent.isHidden = true
            dependent.translatesAutoresizingMaskIntoConstraints = false
            addSubview(dependent)
            NSLayoutConstraint.activate([
                dependent.topAnchor.constraint(equalTo: keyboardLayoutGuide.topAnchor),
                dependent.leadingAnchor.constraint(equalTo: keyboardLayoutGuide.leadingAnchor),
                dependent.widthAnchor.constraint(equalToConstant: 0),
                dependent.heightAnchor.constraint(equalToConstant: 0),
            ])
        }

        required init?(coder: NSCoder) { nil }
    }
}
#endif
