import AVKit
import UIKit

enum SceneNativeEvent { case pictureenter, pictureleave, pictureerror }
struct ExactSceneVideoMedia { let flags, fit: UInt32, volume, rate, position: Float }
struct ExactSceneClipRect {}
struct ExactSceneEntry {
  let visit: UInt64
  let node, outlet, modal_group, column, presented_stack: UInt32
  var backGuarded = false
}
struct ExactSceneAcknowledgement { let session, revision, generation: UInt64 }
enum SceneTable: UInt32 { case videomedia, cliprect }

/// A simulated iPhone floats no video, so the test opens and closes the window as the system does.
@MainActor private var windows: [AVPictureInPictureController] = []
@MainActor private var traversals: [[UInt64]] = []

@objc protocol AVPictureInPictureControllerDelegate {
  func pictureInPictureControllerWillStartPictureInPicture(_: AVPictureInPictureController)
  func pictureInPictureControllerDidStartPictureInPicture(_: AVPictureInPictureController)
  func pictureInPictureControllerDidStopPictureInPicture(_: AVPictureInPictureController)
  func pictureInPictureController(
    _: AVPictureInPictureController, failedToStartPictureInPictureWithError _: Error)
  func pictureInPictureController(
    _: AVPictureInPictureController,
    restoreUserInterfaceForPictureInPictureStopWithCompletionHandler done: @escaping (Bool) -> Void)
}

@MainActor final class AVPictureInPictureController: NSObject {
  static func isPictureInPictureSupported() -> Bool { true }
  @objc dynamic var isPictureInPicturePossible = true
  weak var delegate: AVPictureInPictureControllerDelegate?
  let layer: AVPlayerLayer
  var canStartPictureInPictureAutomaticallyFromInline = false
  var starts = 0
  var stops = 0

  init?(playerLayer: AVPlayerLayer) {
    layer = playerLayer
    super.init()
    windows.append(self)
  }

  func startPictureInPicture() { starts += 1 }
  func stopPictureInPicture() { stops += 1 }
  func open() {
    delegate?.pictureInPictureControllerWillStartPictureInPicture(self)
    delegate?.pictureInPictureControllerDidStartPictureInPicture(self)
  }
  func close() { delegate?.pictureInPictureControllerDidStopPictureInPicture(self) }
}

/// A stack of pages with one video on each.
struct Snapshot {
  var frame: CGRect { .zero }
  func node(_ id: UInt32) -> Snapshot? { nil }
  let raw: UnsafeRawPointer? = nil
  let header = ExactSceneAcknowledgement(session: 1, revision: 2, generation: 3)
  var entries: [ExactSceneEntry]
  var pages: [UInt32: UInt32] = [:]
  var flags: UInt32
  func row(_: UInt32, _ table: SceneTable) -> ExactSceneVideoMedia? {
    ExactSceneVideoMedia(flags: flags, fit: 0, volume: 1, rate: 1, position: -1)
  }
  func row(_: UInt32, _ table: SceneTable) -> ExactSceneClipRect? { nil }
  func name(_: UInt32) -> String { "" }
  func parent(_ id: Int64) -> Int64 { pages[UInt32(id)].map(Int64.init) ?? -1 }
  func inert(_ id: UInt32) -> Bool { id == 9 }
  func nativeTarget(_ id: UInt32) -> UInt32? { id }
}

func exact_snapshot_side_text(
  _: UnsafeRawPointer?, _: UInt32, _: UInt64, _: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? { nil }
func stringBytes(_: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  "assets/clip.mp4"
}
@MainActor func exact_session_traverse(
  _: UInt32, _: ExactSceneAcknowledgement, _: UInt32, _ from: UInt64, _ to: UInt64
) -> Bool {
  traversals.append([from, to])
  return true
}

final class SessionView: UIView {
  var session: UInt32? = 1
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  var controllers: [UInt64: UIViewController] = [:]
  var log: [String] = []

  func runPosted() {}
  func nativeInput(_ target: UInt32, _ event: SceneNativeEvent, value: String) {
    log.append("\(target) \(event)\(value.isEmpty ? "" : " " + value)")
  }
}

@main
struct VideoPictureProbe {
  @MainActor static let session = SessionView()

  @MainActor static func run(_ seconds: Double) {
    let end = Date(timeIntervalSinceNow: seconds)
    while Date() < end {
      CATransaction.flush()
      RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.02))
    }
  }

  @MainActor static func expect(_ events: [String], _ what: String) {
    run(0.1)
    precondition(session.log == events, "\(what): \(session.log)")
    session.log = []
  }

  @MainActor static func main() throws {
    let assets = Bundle.main.bundleURL.appendingPathComponent("assets")
    try FileManager.default.createDirectory(at: assets, withIntermediateDirectories: true)
    try Data(CLIP_BYTES).write(to: assets.appendingPathComponent("clip.mp4"))
    let screen = UIWindow(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    screen.rootViewController = UIViewController()
    screen.isHidden = false
    let pages: [UInt64] = [10, 20, 30]
    session.snapshot = Snapshot(
      entries: pages.map {
        ExactSceneEntry(
          visit: $0, node: UInt32($0), outlet: 1, modal_group: 0, column: 0, presented_stack: 0)
      }, flags: 0)
    func add(_ id: UInt32, page: UInt64) -> SceneVideoView {
      let controller = session.controllers[page] ?? UIViewController()
      session.controllers[page] = controller
      if controller.parent == nil {
        screen.rootViewController!.addChild(controller)
        screen.rootViewController!.view.addSubview(controller.view)
      }
      let view = SceneVideoView(frame: CGRect(x: 0, y: 0, width: 64, height: 48))
      controller.view.addSubview(view)
      session.views[id] = view
      session.snapshot!.pages[id] = UInt32(page)
      author(id)
      return view
    }
    func author(
      _ id: UInt32, paused: Bool = false, controls: Bool = false, off: Bool = false,
      automatic: Bool = false
    ) {
      // Looped, muted and in the bundle.
      session.snapshot!.flags =
        22 | (paused ? 1 : 0) | (controls ? 32 : 0) | (off ? 256 : 0) | (automatic ? 4096 : 0)
      session.syncVideoFace(id)
    }
    func ready(_ view: SceneVideoView) {
      let deadline = Date(timeIntervalSinceNow: 15)
      while view.player?.timeControlStatus != .playing {
        precondition(Date() < deadline, "the clip does not play")
        run(0.02)
      }
    }
    func float(_ id: UInt32) -> AVPictureInPictureController {
      let before = windows.count
      session.floatVideo(id)
      run(0.1)
      precondition(windows.count == before + 1 && windows.last!.starts == 1, "no window for \(id)")
      return windows.last!
    }

    let view = add(1, page: 10)
    session.floatVideo(1)
    expect(["1 pictureerror InvalidStateError"], "a video that has not loaded")
    ready(view)
    session.floatVideo(9)
    session.floatVideo(7)
    expect([], "an inert video and none")

    func home() {
      NotificationCenter.default.post(name: UIApplication.willResignActiveNotification, object: nil)
      NotificationCenter.default.post(name: UIApplication.didBecomeActiveNotification, object: nil)
    }
    author(1, automatic: true)
    home()
    let automatic = windows.last!
    precondition(
      automatic.canStartPictureInPictureAutomaticallyFromInline, "Home cannot float the layer")
    precondition(automatic.starts == 0, "Home must leave entry to AVKit")
    view.frame.origin.y = 10000
    home()
    precondition(!automatic.canStartPictureInPictureAutomaticallyFromInline, "off screen")
    view.frame.origin.y = 0
    view.player!.pause()
    home()
    precondition(!automatic.canStartPictureInPictureAutomaticallyFromInline, "system pause")
    view.player!.play()
    ready(view)
    home()
    precondition(automatic.canStartPictureInPictureAutomaticallyFromInline)
    automatic.open()
    session.floatVideo(nil)
    precondition(automatic.stops == 1)
    automatic.close()
    expect(["1 pictureenter", "1 pictureleave"], "automatic entry and the app's exit")
    session.floatVideo(1)
    run(0.1)
    precondition(automatic.starts == 1, "the command did not use the prepared controller")
    automatic.open()
    automatic.close()
    expect(["1 pictureenter", "1 pictureleave"], "a command with automatic entry")
    ready(view)
    home()
    let next = windows.last!
    precondition(next !== automatic && next.canStartPictureInPictureAutomaticallyFromInline)
    author(1)
    precondition(!next.canStartPictureInPictureAutomaticallyFromInline)
    var window = float(1)
    precondition(window.layer === view.playerLayer)
    window.open()
    expect(["1 pictureenter"], "the command")
    precondition(
      view.player!.audiovisualBackgroundPlaybackPolicy == .continuesIfPossible,
      "an open window stops behind other apps")
    let known = windows.count
    session.floatVideo(1)
    precondition(windows.count == known, "a second window for one video")
    session.floatVideo(nil)
    precondition(window.stops == 1)
    var restored: Bool?
    window.delegate!.pictureInPictureController(window) { restored = $0 }
    precondition(restored == true && traversals.isEmpty, "the app's own command moved a page")
    view.player!.pause()
    window.close()
    expect(["1 pictureleave"], "the command to close")
    precondition(view.player!.rate != 0, "closing by command stopped the film")

    session.floatVideo(1)
    session.floatVideo(nil)
    run(0.1)
    precondition(windows.last!.starts == 0, "a request and a close in one press opened a window")
    window = float(1)
    window.delegate!.pictureInPictureControllerWillStartPictureInPicture(window)
    session.floatVideo(nil)
    window.delegate!.pictureInPictureControllerDidStartPictureInPicture(window)
    precondition(window.stops == 2, "a window that opened late stays")
    window.close()
    expect(["1 pictureenter", "1 pictureleave"], "a close while it opens")

    window = float(1)
    session.floatVideo(nil)
    window.open()
    precondition(window.stops == 1, "a close before the window appeared was lost")
    window.close()
    expect(["1 pictureenter", "1 pictureleave"], "a close before the window appeared")

    func fail(_ window: AVPictureInPictureController) {
      window.delegate!.pictureInPictureControllerWillStartPictureInPicture(window)
      window.delegate!.pictureInPictureController(
        window, failedToStartPictureInPictureWithError: CocoaError(.featureUnsupported))
    }
    window = float(1)
    session.floatVideo(nil)
    fail(window)
    expect(["1 pictureerror UnknownError"], "a window that fails")
    window = float(1)
    window.delegate!.pictureInPictureControllerWillStartPictureInPicture(window)
    window.close()
    expect([], "a window that closed before it was open")

    window = float(1)
    window.open()
    window.delegate!.pictureInPictureController(window) { restored = $0 }
    precondition(traversals == [[30, 10]] && restored == true, "\(traversals)")
    session.snapshot!.entries[1].backGuarded = true
    window.delegate!.pictureInPictureController(window) { restored = $0 }
    precondition(traversals.count == 1, "the return left a page that asks to stay")
    session.snapshot!.entries[1].backGuarded = false
    func personCloses() {
      view.player!.pause()
      window.close()
      precondition(view.waitsForPlay, "a film that the person closed goes on by itself")
      expect(["1 pictureenter", "1 pictureleave"], "the person's own buttons")
      author(1, paused: true)
      author(1)
    }
    personCloses()
    window = float(1)
    session.floatVideo(nil)
    run(2.2)
    expect(["1 pictureerror NotAllowedError"], "a request that the system drops")
    window = float(1)
    window.open()
    personCloses()

    let second = add(2, page: 20)
    ready(second)
    window = float(1)
    window.open()
    let other = float(2)
    other.open()
    window.close()
    expect(["1 pictureenter", "1 pictureleave", "2 pictureenter"], "one window for a session")
    fail(float(1))
    expect(["1 pictureerror UnknownError"], "a window that fails to replace another")
    session.snapshot!.entries.removeAll { $0.visit == 20 }
    session.retireVideoView(second, keepingDisplay: false)
    session.views[2] = nil
    second.removeFromSuperview()
    precondition(other.stops == 0 && second.player?.rate != 0, "the window left with its page")
    session.floatVideo(nil)
    precondition(other.stops == 1, "no command reaches the window of a page that has left")
    other.close()
    precondition(second.player == nil, "a film without page and window plays on")
    expect([], "a page that has left")

    window = float(1)
    window.open()
    author(1, off: true)
    precondition(window.stops == 1, "a window that may no longer float")
    author(1, paused: true, off: true)
    window.close()
    precondition(view.player!.rate == 0, "closing the window started a paused film")
    author(1, off: true)
    session.floatVideo(1)
    expect(
      ["1 pictureenter", "1 pictureleave", "1 pictureerror InvalidStateError"], "a video turned off"
    )

    author(1, controls: true)
    let controls = session.controllers[10]!.children.first as! AVPlayerViewController
    precondition(controls.allowsPictureInPicturePlayback, "the system's own button is missing")
    let avkit = controls.delegate!
    avkit.playerViewControllerWillStartPictureInPicture!(controls)
    avkit.playerViewControllerDidStartPictureInPicture!(controls)
    session.floatVideo(nil)
    precondition(!controls.allowsPictureInPicturePlayback, "AVKit's window stays open")
    avkit.playerViewControllerDidStopPictureInPicture!(controls)
    precondition(controls.allowsPictureInPicturePlayback, "the button is gone for good")
    expect(["1 pictureenter", "1 pictureleave"], "the button of the controls")
    ready(view)
    window = float(1)
    precondition(
      window.layer.superlayer === controls.contentOverlayView!.layer, "no picture over the controls"
    )
    window.open()
    avkit.playerViewControllerWillStartPictureInPicture!(controls)
    avkit.playerViewControllerDidStartPictureInPicture!(controls)
    window.close()
    expect(["1 pictureenter"], "AVKit takes the window over")
    avkit.playerViewControllerDidStopPictureInPicture!(controls)
    expect(["1 pictureleave"], "AVKit closes the window that it took over")

    author(1)
    window = float(1)
    window.open()
    session.retireVideoView(view, keepingDisplay: false)
    precondition(window.stops == 1 && view.player == nil, "a removed video keeps its window")

    let recycled = add(3, page: 10)
    ready(recycled)
    window = float(3)
    window.open()
    session.resetRecycledVideoView(recycled)
    precondition(window.stops == 1, "a recycled view keeps the window of another video")
    (session.views[3], session.views[4]) = (nil, recycled)
    author(4, paused: true)
    window.close()
    run(0.2)
    precondition(
      recycled.player!.rate == 0 && !recycled.waitsForPlay, "the old window moves the new video")
    // A non-file item exercises the HLS preference without starting a network request.
    recycled.frame.size = CGSize(width: 64, height: 48)
    recycled.configure(source: "assets/clip.mp4", flags: 53, fit: 2, label: "")
    let item = AVPlayerItem(url: URL(string: "probe:playlist")!)
    recycled.player!.replaceCurrentItem(with: item)
    recycled.updateResolution()
    let inline = item.preferredMaximumResolution
    precondition(inline != .zero)
    let face = recycled.controls as! AVPlayerViewController
    face.delegate!.playerViewControllerWillStartPictureInPicture!(face)
    precondition(item.preferredMaximumResolution == .zero)
    face.delegate!.playerViewControllerDidStopPictureInPicture!(face)
    precondition(item.preferredMaximumResolution == inline)
    print("floating video passed")
  }
}
