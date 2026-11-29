#if os(iOS) || os(tvOS)
import ImageIO
import UIKit

extension NodeView {
    /// Where an image source resolves, as a page resolves `src`: an `http(s)`
    /// URL as is; a relative path under the asset root (`EXACT_ASSETS`, else
    /// the app bundle, which carries the app's `assets/` — a phone reads no
    /// other machine's paths) and never outside it; anything else (`file:`,
    /// `..` escaping the root) does not load.
    package static func resolveSource(_ source: String, app: ExactApp?) -> URL? {
        if let u = URL(string: source), let scheme = u.scheme {
            return scheme == "http" || scheme == "https" ? u : nil
        }
        return app?.resolveAsset(source)
    }

    /// One bounded, session-owned pipeline. Replacement keeps the old raster
    /// and original intrinsic geometry until a matching new backing is accepted.
    func loadImage(_ source: String) {
        let previousSource = imageSource, previousGeneration = loadGeneration
        imageSource = source
        if source.hasPrefix("symbol:") { presenter?.session?.rasters?.cancel(id); raster = nil; updateSymbol(); return }
        loadGeneration += 1
        clearSymbol(); image = nil
        if previousSource?.hasPrefix("symbol:") == true { presenter?.intrinsic(id, nil) }
        guard let session = presenter?.session else { return }
        if session.rasters?.load(self, source: source, resolver: session.app.resolver) != true {
            imageSource = previousSource; loadGeneration = previousGeneration
        }
    }

    /// The lease is this load's: shown, its natural size answered for the
    /// loader to report (`RasterLoader.reconcile`, one report per turn).
    package func acceptRaster(_ lease: any ImageLease, generation: Int) -> CGSize? {
        guard loadGeneration == generation, let presenter, presenter.views[id] === self else { return nil }
        raster = lease; ImageLink.animated?.attach(self); applyImageLayer()
        self.setNeedsDisplay()
        if let c = canvasAbove { c.needsCapture = true; canvases?.scheduleCapture() }
        presenter.boxFilters?.changed(self)
        if drawnByBar { presenter.navigation.barPictureArrived(self) }
        return lease.image.naturalSize
    }
}
#endif
