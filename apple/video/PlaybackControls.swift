import AVKit
import UIKit

/// Keep one queue, current item and playhead across changes to `controls` and `object-fit`.
@MainActor
func presentVideoControls(
  _ host: SceneVideoView, _ current: UIViewController?, _ player: AVPlayer?,
  _ picture: AVPlayerLayer
) -> UIViewController? {
  var owner: UIResponder? = host.next
  while let responder = owner, !(responder is UIViewController) { owner = responder.next }
  let existing = current as? AVPlayerViewController
  guard let player, let parent = owner as? UIViewController else {
    if let existing {
      existing.willMove(toParent: nil)
      existing.player = nil
      existing.view.removeFromSuperview()
      existing.removeFromParent()
    }
    return nil
  }

  let controller = existing ?? AVPlayerViewController()
  let publishes =
    MediaPlayback.videoPolicy && !MediaPlayback.mix
    && player.audiovisualBackgroundPlaybackPolicy == .continuesIfPossible
  if controller.updatesNowPlayingInfoCenter != publishes {
    controller.updatesNowPlayingInfoCenter = publishes
  }
  if existing == nil { controller.allowsPictureInPicturePlayback = false }
  // Attaching another video output before the first seek can reset a paused
  // item to time zero. Preserve only that jump, leaving normal playback alone.
  let attaching =
    controller.player !== player || (picture.frame != host.bounds && picture.player !== player)
  let pausedAt = attaching && player.timeControlStatus == .paused ? player.currentTime() : .invalid
  let moving = controller.parent !== parent
  if moving {
    if controller.parent != nil {
      controller.willMove(toParent: nil)
      controller.view.removeFromSuperview()
      controller.removeFromParent()
    }
    parent.addChild(controller)
  }
  if controller.videoGravity != picture.videoGravity {
    controller.videoGravity = picture.videoGravity
  }
  if controller.player !== player { controller.player = player }
  if controller.view.frame != host.bounds { controller.view.frame = host.bounds }
  if moving {
    host.addSubview(controller.view)
    controller.didMove(toParent: parent)
  }

  // Intrinsic sizing can put the picture outside the box. Keep the transport bar
  // inside it by positioning only the picture below AVKit's controls.
  if picture.frame != host.bounds, let overlay = controller.contentOverlayView {
    overlay.clipsToBounds = true
    overlay.backgroundColor = .black
    if picture.superlayer !== overlay.layer { overlay.layer.addSublayer(picture) }
    if picture.player !== player { picture.player = player }
  } else {
    picture.player = nil
    picture.removeFromSuperlayer()
    controller.contentOverlayView?.backgroundColor = nil
  }
  if pausedAt.isNumeric, pausedAt > .zero, player.currentTime() == .zero {
    player.seek(to: pausedAt, toleranceBefore: .zero, toleranceAfter: .zero)
  }
  return controller
}
