import AVKit

/// The floating window of a video, which the app or AVKit opens. The events follow
/// what the system reports, so each window gives one enter and one leave. Both Apple hosts share
/// this, and each has its own file for the pages, the events and AVKit's controls.
@MainActor final class VideoPicture: NSObject {
  private static let key = unsafeBitCast(VideoPicture.self, to: UnsafeRawPointer.self)

  unowned let view: SceneVideoView
  private(set) weak var host: SessionView?
  let id: UInt32
  private let report: (SceneNativeEvent, String) -> Void
  /// AVKit's controls, which float their own picture.
  private weak var controls: PictureControls?
  /// A pending request or an open window over the layer of the view.
  private var window: AVPictureInPictureController?
  private var possible: NSKeyValueObservation?
  private var isOff = false
  private var isPaused = false
  /// A window of the app and one of AVKit can overlap while one takes over.
  private var open: Set<ObjectIdentifier> = []
  /// The app has heard of the window.
  private var told = false
  /// The app closes the window itself, which can stop a video whose page is covered.
  private var closing = false
  /// The player to start again if closing the window stops it.
  private weak var playing: AVPlayer?
  /// Kept while a window is open, which can outlive the page of the video.
  private var shown: (view: SceneVideoView, visit: UInt64?)?
  private var retired = false
  /// The picture whose window the system closes once this one is open.
  private var replaced: VideoPicture?

  private init(
    _ view: SceneVideoView, _ host: SessionView, _ id: UInt32,
    _ report: @escaping (SceneNativeEvent, String) -> Void
  ) {
    (self.view, self.host, self.id, self.report) = (view, host, id, report)
  }

  static func of(_ view: SceneVideoView) -> VideoPicture? {
    objc_getAssociatedObject(view, key) as? VideoPicture
  }

  static func attach(
    _ view: SceneVideoView, _ host: SessionView, _ id: UInt32, _ flags: UInt32,
    _ report: @escaping (SceneNativeEvent, String) -> Void
  ) {
    let picture = of(view) ?? VideoPicture(view, host, id, report)
    objc_setAssociatedObject(view, key, picture, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    let (off, paused) = (flags & 256 != 0, flags & 1 != 0)
    if picture.isOff != off {
      picture.isOff = off
      if off { picture.close() }
      picture.controls?.allowsPictureInPicturePlayback = !off
    }
    prepareAutomatic(picture, flags)
    guard picture.isPaused != paused else { return }
    picture.isPaused = paused
    if picture.closing { picture.playing = paused ? nil : view.player }
  }

  /// The view goes on with another node.
  static func detach(_ view: SceneVideoView) {
    of(view)?.close()
    if view.floating { view.floating = false }
    objc_setAssociatedObject(view, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  /// The picture whose window is open. A session has one.
  private static func current(_ host: SessionView) -> VideoPicture? {
    objc_getAssociatedObject(host, key) as? VideoPicture
  }

  private func hold(_ picture: VideoPicture?) {
    guard let host else { return }
    objc_setAssociatedObject(host, Self.key, picture, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  var isOpen: Bool { shown != nil }
  /// The app's window shows the view's own layer, which then replaces AVKit's picture.
  var needsLayer: Bool { window != nil }

  /// Whether these controls are new to the picture, which then answers for them.
  func adopt(_ controls: PictureControls) -> Bool {
    guard self.controls !== controls else { return false }
    self.controls = controls
    controls.allowsPictureInPicturePlayback = !isOff
    if !isOff { preparePlayback() }
    return true
  }

  func request() {
    guard window == nil, !isOpen else { return }
    guard AVPictureInPictureController.isPictureInPictureSupported() else {
      return report(.pictureerror, "NotSupportedError")
    }
    guard !isOff, view.player?.currentItem?.status == .readyToPlay else {
      return report(.pictureerror, "InvalidStateError")
    }
    guard
      let window = takeInlineController(self)
        ?? AVPictureInPictureController(playerLayer: view.playerLayer)
    else { return report(.pictureerror, "NotSupportedError") }
    preparePlayback()
    self.window = window
    window.delegate = self
    view.pictureMoved(host)
    // A new controller learns a moment later whether its layer can float.
    possible = window.observe(\.isPictureInPicturePossible, options: [.initial, .new]) {
      [weak self] window, _ in
      guard window.isPictureInPicturePossible else { return }
      DispatchQueue.main.async {
        guard let self, self.window === window, self.possible != nil else { return }
        self.possible = nil
        window.startPictureInPicture()
      }
    }
    // The system can also drop a request without a word.
    DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self, weak window] in
      guard let self, let window, self.window === window, !self.isOpen else { return }
      self.release()
      (self.closing, self.playing) = (false, nil)
      self.report(.pictureerror, "NotAllowedError")
    }
  }

  private func release() {
    (possible, window) = (nil, nil)
    view.pictureMoved(host)
    prepareAutomatic(self, nil)
  }

  /// A window that is still opening closes as soon as it is open.
  func close() {
    if possible != nil { release() }
    guard window != nil || isOpen, !closing else { return }
    closing = true
    playing = view.player?.rate == 0 ? nil : view.player
    if isOpen { stop() }
  }

  private func stop() {
    window?.stopPictureInPicture()
    // AVKit closes its own window only when the video may no longer float.
    controls?.allowsPictureInPicturePlayback = false
    #if os(macOS)
      // The Mac ignores the first call for a layer that has left its window with the page.
      if view.window == nil { view.playerLayer.player = nil }
    #endif
  }

  /// Whether the video goes on without its page, which left while the window was open. A video
  /// that the app removes from its page closes its window, as in a browser.
  func outlivesPage() -> Bool {
    guard let visit = shown?.visit, !closing, let entries = host?.snapshot?.entries,
      !entries.contains(where: { $0.visit == visit })
    else {
      close()
      return false
    }
    retired = true
    return true
  }

  /// The visit of the page that holds the video.
  private func page(in snapshot: Snapshot) -> UInt64? {
    let entries = snapshot.entries
    var node = Int64(id)
    while node > 0 {
      if let entry = entries.first(where: { $0.node == node }) { return entry.visit }
      node = snapshot.parent(node)
    }
    return nil
  }

  func willOpen(_ controller: AnyObject) {
    if let layer = controller as? AVPictureInPictureController { window = layer }
    open.insert(ObjectIdentifier(controller))
    guard !isOpen, let host else { return }
    replaced = Self.current(host)
    shown = (view, host.snapshot.flatMap(page))
    hold(self)
    view.floating = true
    view.pictureOpened()
  }

  func opened() {
    // The system closes the other window a moment later. The app hears of that first.
    replaced?.tellLeft()
    replaced = nil
    if !told { report(.pictureenter, "") }
    told = true
    if closing { stop() }
  }

  private func tellLeft() {
    guard told else { return }
    told = false
    report(.pictureleave, "")
  }

  /// The system can close a window that it never reported as open.
  func closed(_ controller: AnyObject) {
    if controller === window { release() }
    open.remove(ObjectIdentifier(controller))
    guard open.isEmpty else { return }
    let (view, resumes) = (shown?.view, playing)
    tellLeft()
    (shown, closing, playing) = (nil, false, nil)
    if let host, Self.current(host) === self { hold(replaced?.isOpen == true ? replaced : nil) }
    replaced = nil
    // A recycled view shows the video of another node.
    guard let view, Self.of(view) === self else { return }
    controls?.allowsPictureInPicturePlayback = !isOff
    if let resumes, resumes === view.player, !retired { resumes.play() }
    view.floating = false
    view.pictureClosed(retired: retired)
  }

  func failed(_ controller: AnyObject) {
    closed(controller)
    report(.pictureerror, "UnknownError")
  }

  /// The person returns with the button of the window. `closing` is the app's own command.
  func restore(_ done: (Bool) -> Void) {
    if !closing, let visit = shown?.visit { host?.returnToPage(visit) }
    done(!retired)
  }

  /// Opens the window of a video, or closes the session's window without an `id`.
  static func apply(_ host: SessionView, _ id: UInt32?) {
    guard let id else {
      for case let view as SceneVideoView in host.views.values { of(view)?.close() }
      current(host)?.replaced?.close()
      current(host)?.close()
      return
    }
    guard host.snapshot?.inert(id) == false, let view = host.views[id] as? SceneVideoView
    else { return }
    of(view)?.request()
  }
}

extension VideoPicture: @preconcurrency AVPictureInPictureControllerDelegate {
  func pictureInPictureControllerWillStartPictureInPicture(
    _ controller: AVPictureInPictureController
  ) { willOpen(controller) }

  func pictureInPictureControllerDidStartPictureInPicture(_: AVPictureInPictureController) {
    opened()
  }

  func pictureInPictureControllerDidStopPictureInPicture(
    _ controller: AVPictureInPictureController
  ) { closed(controller) }

  func pictureInPictureController(
    _ controller: AVPictureInPictureController, failedToStartPictureInPictureWithError _: Error
  ) { failed(controller) }

  func pictureInPictureController(
    _: AVPictureInPictureController,
    restoreUserInterfaceForPictureInPictureStopWithCompletionHandler done: @escaping (Bool) -> Void
  ) { restore(done) }
}

@MainActor private func prepareAutomatic<T>(_: T, _: UInt32?) {}
@MainActor private func takeInlineController<T>(_: T) -> AVPictureInPictureController? { nil }

@MainActor func pictureNeedsLayer(_ view: SceneVideoView) -> Bool {
  VideoPicture.of(view)?.needsLayer == true
}

extension SessionView {
  /// Goes back to a page that others of its stack cover, unless one of them asks to stay.
  fileprivate func returnToPage(_ visit: UInt64) {
    showForPicture()
    guard let session, let snapshot,
      let at = snapshot.entries.firstIndex(where: { $0.visit == visit })
    else { return }
    let page = snapshot.entries[at]
    let covers = snapshot.entries[(at + 1)...].filter {
      $0.outlet == page.outlet && $0.modal_group == page.modal_group && $0.column == page.column
        && entryPresentedStack($0) == entryPresentedStack(page)
    }
    guard let top = covers.last, !covers.contains(where: entryBackWithheld) else { return }
    let header = snapshot.header
    let shown = ExactSceneAcknowledgement(
      session: header.session, revision: header.revision, generation: header.generation)
    if exact_session_traverse(session, shown, page.outlet, top.visit, visit) { runPosted() }
  }
}
