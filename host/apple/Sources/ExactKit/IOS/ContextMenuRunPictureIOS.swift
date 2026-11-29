#if os(iOS)
import UIKit

extension ContextMenuHost {
    /// A run's picture (`picture`): its padding, with the run's words over it
    /// unless the padding is the screen's, which holds them. The padding fades
    /// as UIKit returns the picture (`willEndFor`, `fadePadding`), so it lands
    /// as the screen shows it then.
    final class RunPicture: UIView {
        let padding: UIView
        init(padding: UIView) {
            self.padding = padding
            super.init(frame: CGRect(origin: .zero, size: padding.bounds.size))
            padding.frame = bounds
            addSubview(padding)
        }
        required init?(coder: NSCoder) { nil }

        /// The padding faded: a live material by losing its effect, which
        /// UIKit animates, and the rest by its opacity, though never a view
        /// that holds a live material, since fading one breaks the effect
        /// until the fade ends (`UIVisualEffectView`)
        func fadePadding() { Self.fade(padding) }

        private static func fade(_ view: UIView) {
            if let live = view as? UIVisualEffectView { live.effect = nil; return }
            guard view.subviews.contains(where: holdsMaterial) else { view.alpha = 0; return }
            view.subviews.forEach(fade)
        }

        private static func holdsMaterial(_ view: UIView) -> Bool { view is UIVisualEffectView || view.subviews.contains(where: holdsMaterial) }
    }
}
#endif
