import AVKit
import UIKit

/// AVKit owns entry. Only a video without system controls needs a layer controller ready on Home.
@MainActor private final class AutomaticPicture: NSObject {
  static let key = unsafeBitCast(AutomaticPicture.self, to: UnsafeRawPointer.self)
  unowned let picture: VideoPicture
  var layer: AVPictureInPictureController?

  init(_ picture: VideoPicture) {
    self.picture = picture
    super.init()
    picture.preparePlayback()
    for name in [UIScene.willDeactivateNotification, UIApplication.willResignActiveNotification] {
      NotificationCenter.default.addObserver(
        self, selector: #selector(leaving), name: name, object: nil)
    }
  }

  static func of(_ picture: VideoPicture) -> AutomaticPicture? {
    objc_getAssociatedObject(picture, key) as? AutomaticPicture
  }

  func enable(_ enabled: Bool) {
    let controls = picture.view.controls as? AVPlayerViewController
    controls?.canStartPictureInPictureAutomaticallyFromInline = enabled
    layer?.canStartPictureInPictureAutomaticallyFromInline = enabled
  }

  /// Scrolling and a pause in the transport bar need not produce a new scene.
  @objc private func leaving(_ note: Notification) {
    let view = picture.view
    guard VideoPicture.of(view) === picture else { return }
    if let scene = note.object as? UIScene, scene !== view.window?.windowScene { return }
    enable(view.player?.timeControlStatus == .playing && visible(view))
  }

  private func visible(_ view: UIView) -> Bool {
    guard let window = view.window, !picture.view.fullScreen,
      picture.host?.snapshot?.inert(picture.id) == false
    else { return false }
    var box = view.bounds
    for ancestor in sequence(first: view, next: \.superview) {
      if ancestor.isHidden || ancestor.alpha <= 0 || box.isEmpty { return false }
      if ancestor === window { return box.intersects(window.bounds) }
      if ancestor.clipsToBounds { box = box.intersection(ancestor.bounds) }
      box = ancestor.convert(box, to: ancestor.superview)
    }
    return false
  }
}

/// After a command releases the layer, prepare it again with the current controls.
@MainActor func prepareAutomatic(_ picture: VideoPicture, _ flags: UInt32?) {
  var automatic = AutomaticPicture.of(picture)
  if let flags {
    let enabled = flags & 4096 != 0 && flags & 256 == 0
    if enabled != (automatic != nil) {
      automatic?.enable(false)
      automatic = enabled ? AutomaticPicture(picture) : nil
      objc_setAssociatedObject(
        picture, AutomaticPicture.key, automatic, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }
  guard let automatic, !picture.needsLayer else { return }
  let controls = flags.map { $0 & 32 != 0 } ?? (picture.view.controls != nil)
  if controls {
    automatic.layer?.canStartPictureInPictureAutomaticallyFromInline = false
    automatic.layer = nil
  } else if automatic.layer == nil, AVPictureInPictureController.isPictureInPictureSupported() {
    automatic.layer = AVPictureInPictureController(playerLayer: picture.view.playerLayer)
    automatic.layer?.delegate = picture
  }
}

@MainActor func takeInlineController(_ picture: VideoPicture) -> AVPictureInPictureController? {
  let automatic = AutomaticPicture.of(picture)
  let layer = automatic?.layer
  automatic?.layer = nil
  layer?.canStartPictureInPictureAutomaticallyFromInline = false
  return layer
}
