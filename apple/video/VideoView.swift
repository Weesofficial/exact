import AVFoundation
import UIKit

/// Native UIKit `<video>` player view (`LLP 1042`, `P9` opt-in link unit, `P12` session-scoped).
///
/// Hosts an `AVPlayerLayer` sublayer clipped to the view's bounds so `object-fit` modes
/// (`fill`, `contain`, `cover`, `none`, `scale-down`) size and clip the video accurately using
/// the current item's `presentationSize`, supports seamless looping via `AVQueuePlayer` +
/// `AVPlayerLooper`, dynamic `src` switching, dynamic `paused` / `muted` / `loop` / `object-fit` /
/// `volume` / `playbackRate` / `currentTime` updates, rounded-corner clipping from the painted
/// layer, foreground resume, and clean teardown on retirement/disposal.
final class SceneVideoView: UIView {
  private let playerLayer = AVPlayerLayer()
  private var player: AVQueuePlayer?
  private var controls: UIViewController?
  private var wantsControls = false
  private var looper: AVPlayerLooper?
  private var foregroundObserver: NSObjectProtocol?
  private var currentItemObserver: NSKeyValueObservation?
  private var presentationSizeObserver: NSKeyValueObservation?
  private var statusObserver: NSKeyValueObservation?
  private var source = ""
  private var isBundled = false
  private var isPaused = true
  private var isLooping = false
  private var isMuted = true
  private var volume: Float = 1
  private var rate: Float = 1
  private var position: Float = -1
  /// The last time the app asked for, also after it cleared `currentTime`.
  private var requested = CMTime.invalid
  /// A video that had ended was moved. As in HTML, it waits there for the next Play.
  private var waitsForPlay = false
  /// A looper can supply its first item later. Once issued, a seek belongs to that pass alone.
  private var pendingSeek: (time: CMTime, item: AVPlayerItem?)?
  private var seekID: UInt64 = 0
  private var resumeAt: CMTime? {
    guard let pendingSeek, pendingSeek.item == nil || pendingSeek.item === player?.currentItem
    else { return nil }
    return pendingSeek.time
  }
  private var fit: UInt32 = 0
  private var hasCornerClip = false
  private var audioSessionActivated = false
  private var continuesInBackground = false
  private var transportObservers: [NSKeyValueObservation] = []

  override init(frame: CGRect) {
    super.init(frame: frame)
    clipsToBounds = true
    playerLayer.videoGravity = .resizeAspect
    playerLayer.frame = bounds
    layer.addSublayer(playerLayer)
    if MediaPlayback.background {
      NotificationCenter.default.addObserver(
        self, selector: #selector(backgrounded), name: UIApplication.didEnterBackgroundNotification,
        object: nil)
    }
  }

  // AVFoundation can keep an audio-only file playing even with the pauses policy.
  @objc private func backgrounded(_ notification: Notification) {
    guard MediaPlayback.background, let player else { return }
    if updatePolicy(player, in: .background) && wantsControls { updateVideoLayout() }
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) {
    fatalError("init(coder:) has not been implemented")
  }

  // A decorative video passes touches to its enclosing link or gesture.
  override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
    controls == nil ? nil : super.hitTest(point, with: event)
  }

  override func didMoveToSuperview() {
    super.didMoveToSuperview()
    updateVideoLayout()
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    if window != nil { updateVideoLayout() }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    updateVideoLayout()
  }

  deinit {
    if let obs = foregroundObserver {
      NotificationCenter.default.removeObserver(obs)
      foregroundObserver = nil
    }
    clearItemObservers()
    currentItemObserver?.invalidate()
    currentItemObserver = nil
    looper?.disableLooping()
    looper = nil
    player?.pause()
    player?.removeAllItems()
    player = nil
  }

  var isAudiblyPlaying: Bool {
    guard let player else { return false }
    return player.rate != 0 && !player.isMuted && player.volume > 0
  }

  /// A new `position` seeks to that second. -1 leaves the playhead alone.
  func configure(
    source: String, flags: UInt32, fit: UInt32, label: String, volume: Float = 1, rate: Float = 1,
    position: Float = -1
  ) {
    let paused = (flags & (1 << 0)) != 0
    let loop = (flags & (1 << 1)) != 0
    let muted = (flags & (1 << 2)) != 0
    let bundled = (flags & (1 << 4)) != 0

    let interactive = (flags & (1 << 5)) != 0
    let layoutChanged = wantsControls != interactive || self.fit != fit
    wantsControls = interactive
    continuesInBackground = MediaPlayback.background && flags & 64 != 0
    self.fit = fit
    accessibilityLabel = label.isEmpty ? nil : label
    isAccessibilityElement = !interactive && !label.isEmpty

    let sourceChanged = self.source != source || self.isBundled != bundled
    let loopChanged = self.isLooping != loop
    let pausedChanged = self.isPaused != paused
    let mutedChanged = self.isMuted != muted
    let volumeChanged = self.volume != volume
    let rateChanged = self.rate != rate
    let seeks = position >= 0 && self.position != position

    (self.volume, self.rate, self.position) = (volume, rate, position)
    if sourceChanged || seeks {
      requested =
        position >= 0 ? CMTime(seconds: Double(position), preferredTimescale: 600) : .invalid
    }
    self.isPaused = paused
    self.isLooping = loop
    self.isMuted = muted

    if sourceChanged {
      self.source = source
      self.isBundled = bundled
      rebuildPlayer(seekTo: position > 0 ? requested : nil)
    } else if loopChanged && !source.isEmpty {
      let current = player?.currentTime() ?? .invalid
      rebuildPlayer(seekTo: seeks ? requested : resumeAt ?? (current.isNumeric ? current : nil))
    } else if let player {
      if mutedChanged {
        player.isMuted = muted
      }
      if volumeChanged { player.volume = volume }
      if rateChanged {
        player.defaultRate = rate
        if player.rate != 0 { player.rate = rate }
      }
      // The system transport can start playback again without an authored Play.
      if player.rate != 0 {
        waitsForPlay = false
      } else if seeks && isAtEnd() {
        waitsForPlay = true
      }
      if seeks { seek(player, to: requested) }
      if pausedChanged {
        waitsForPlay = false
        if paused {
          player.pause()
        } else {
          // A requested frame just before the end is where Play starts.
          if !loop && !seeks && isAtEnd(within: 0.05),
            let item = player.currentItem,
            requested >= item.duration || (resumeAt == nil && item.currentTime() != requested)
          {
            player.seek(to: .zero)
          }
          player.play()
        }
      }
      updatePlayback(player, layoutChanged: layoutChanged)
    }
  }

  private func updatePolicy(_ player: AVPlayer, in scene: UIScene.ActivationState?) -> Bool {
    let continues = continuesInBackground && !player.isMuted && player.volume > 0
    let policy: AVPlayerAudiovisualBackgroundPlaybackPolicy =
      continues ? .continuesIfPossible : .pauses
    if !continues && scene == .background && player.rate != 0 { player.pause() }
    guard player.audiovisualBackgroundPlaybackPolicy != policy else { return false }
    player.audiovisualBackgroundPlaybackPolicy = policy
    return true
  }

  private func updatePlayback(_ player: AVQueuePlayer, layoutChanged: Bool = false) {
    let changed =
      MediaPlayback.videoPolicy && updatePolicy(player, in: window?.windowScene?.activationState)
    if layoutChanged || (changed && wantsControls) { updateVideoLayout() }

    // AVKit can change the player without a scene update.
    guard MediaPlayback.background || MediaPlayback.videoPolicy else { return }
    guard wantsControls else {
      transportObservers = []
      return
    }
    guard transportObservers.isEmpty else { return }
    func observe<T>(_ key: KeyPath<AVQueuePlayer, T>) -> NSKeyValueObservation {
      player.observe(key) { [weak self] observed, _ in
        DispatchQueue.main.async {
          guard let self, self.player === observed, !self.transportObservers.isEmpty else { return }
          self.updatePlayback(observed)
          self.ensurePlaybackAudioSessionIfAudible()
        }
      }
    }
    transportObservers = [observe(\.rate), observe(\.isMuted), observe(\.volume)]
  }

  func clipCorners(from paintLayer: CALayer?, hasClipRect: Bool = false) {
    if hasClipRect {
      // `Style.clip` owns `self.layer.mask` when an `ExactSceneClipRect` is active (already
      // combining any rounded corners); never overwrite or clear that mask here.
      if hasCornerClip {
        hasCornerClip = false
        if self.layer.cornerRadius != 0 { self.layer.cornerRadius = 0 }
      }
      return
    }
    if let m = paintLayer?.mask as? CAShapeLayer, let p = m.path {
      let c = (self.layer.mask as? CAShapeLayer) ?? CAShapeLayer()
      (c.frame, c.contentsScale, c.path) = (m.frame, m.contentsScale, p)
      if self.layer.mask !== c { self.layer.mask = c }
      if self.layer.cornerRadius != 0 { self.layer.cornerRadius = 0 }
      hasCornerClip = true
    } else if let l = paintLayer, l.cornerRadius > 0 {
      if self.layer.mask != nil { self.layer.mask = nil }
      if self.layer.cornerRadius != l.cornerRadius { self.layer.cornerRadius = l.cornerRadius }
      if self.layer.cornerCurve != l.cornerCurve { self.layer.cornerCurve = l.cornerCurve }
      if self.layer.maskedCorners != l.maskedCorners { self.layer.maskedCorners = l.maskedCorners }
      hasCornerClip = true
    } else if hasCornerClip {
      (hasCornerClip, self.layer.cornerRadius, self.layer.mask) = (false, 0, nil)
    }
  }

  func resetRecycledVideo() {
    frame = .zero
    stop()
    source = ""
    isBundled = false
    wantsControls = false
    isPaused = true
    isLooping = false
    isMuted = true
    (volume, rate, position, requested) = (1, 1, -1, .invalid)
    fit = 0
    accessibilityLabel = nil
    isAccessibilityElement = false
    clipCorners(from: nil)
    updateVideoLayout()
  }

  func stop(keepingDisplay: Bool = false) {
    transportObservers = []
    if let obs = foregroundObserver {
      NotificationCenter.default.removeObserver(obs)
      foregroundObserver = nil
    }
    clearItemObservers()
    currentItemObserver?.invalidate()
    currentItemObserver = nil
    player?.pause()
    // Tearing down the looper can remove the frame UIKit still shows during dismissal.
    if keepingDisplay {
      isPaused = true
      return
    }
    looper?.disableLooping()
    looper = nil
    pendingSeek = nil
    waitsForPlay = false
    player?.removeAllItems()
    player = nil
    playerLayer.player = nil
    audioSessionActivated = false
    updateVideoLayout()
  }

  private func clearItemObservers() {
    presentationSizeObserver?.invalidate()
    presentationSizeObserver = nil
    statusObserver?.invalidate()
    statusObserver = nil
  }

  private func observeItem(_ item: AVPlayerItem?) {
    clearItemObservers()
    guard let item else {
      updateVideoLayout()
      return
    }
    if let pendingSeek, pendingSeek.item == nil, let player { seek(player, to: pendingSeek.time) }
    presentationSizeObserver = item.observe(\.presentationSize, options: [.initial, .new]) {
      [weak self] observed, _ in
      DispatchQueue.main.async {
        guard let self, self.currentItemObserver != nil, self.player?.currentItem === observed
        else { return }
        self.updateVideoLayout()
      }
    }
    statusObserver = item.observe(\.status, options: [.new]) { [weak self] observed, _ in
      DispatchQueue.main.async {
        guard let self, self.currentItemObserver != nil, self.player?.currentItem === observed
        else { return }
        self.updateVideoLayout()
      }
    }
    updateVideoLayout()
  }

  /// Compute the `AVPlayerLayer` frame and video gravity for `fit` given `bounds` and the item's
  /// intrinsic `presentationSize`.
  ///
  /// Wire `fit` matches `SceneVideoMedia.fit`: 0 = default (`contain`), 1 = `fill`,
  /// 2 = `contain`, 3 = `cover`, 4 = `none`, 5 = `scale-down`.
  static func videoLayerLayout(
    fit: UInt32, bounds: CGRect, presentationSize: CGSize
  ) -> (frame: CGRect, gravity: AVLayerVideoGravity) {
    let hasIntrinsic =
      presentationSize.width > 0 && presentationSize.height > 0 && presentationSize.width.isFinite
      && presentationSize.height.isFinite
    let centeredIntrinsicFrame = CGRect(
      x: bounds.midX - presentationSize.width * 0.5,
      y: bounds.midY - presentationSize.height * 0.5,
      width: presentationSize.width,
      height: presentationSize.height)
    switch fit {
    case 1:
      return (bounds, .resize)
    case 3:
      return (bounds, .resizeAspectFill)
    case 4:
      if hasIntrinsic {
        return (centeredIntrinsicFrame, .resize)
      }
      return (bounds, .resizeAspect)
    case 5:
      if hasIntrinsic && presentationSize.width <= bounds.width
        && presentationSize.height <= bounds.height
      {
        return (centeredIntrinsicFrame, .resize)
      }
      return (bounds, .resizeAspect)
    default:
      return (bounds, .resizeAspect)
    }
  }

  private func updateVideoLayout() {
    let intrinsic = player?.currentItem?.presentationSize ?? .zero
    let layout = Self.videoLayerLayout(fit: fit, bounds: bounds, presentationSize: intrinsic)
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    if playerLayer.videoGravity != layout.gravity {
      playerLayer.videoGravity = layout.gravity
    }
    if playerLayer.frame != layout.frame {
      playerLayer.frame = layout.frame
    }
    let interactive = wantsControls && superview != nil
    controls = presentVideoControls(self, controls, interactive ? player : nil, playerLayer)
    if controls == nil {
      if playerLayer.superlayer !== layer { layer.addSublayer(playerLayer) }
      if playerLayer.player !== player { playerLayer.player = player }
    }
    CATransaction.commit()
  }

  private func resolveURL() -> URL? {
    guard !source.isEmpty else { return nil }
    if !isBundled {
      if source.hasPrefix("app:/") {
        return ExactAppFiles(home: NSHomeDirectory(), mac: nil).url(source)
      }
      guard let url = URL(string: source), let scheme = url.scheme?.lowercased(),
        scheme == "https" || scheme == "http", url.host?.isEmpty == false
      else { return nil }
      return url
    }
    var rel = source.trimmingCharacters(in: .whitespacesAndNewlines)
    while rel.hasPrefix("./") { rel.removeFirst(2) }
    while rel.hasPrefix("/") { rel.removeFirst() }
    let lower = rel.lowercased()
    guard lower.hasSuffix(".mp4") || lower.hasSuffix(".m4v") else { return nil }
    return ExactAppFiles.bundledMedia(rel, in: Bundle.main.bundleURL)
  }

  private func installForegroundObserverIfNeeded() {
    guard foregroundObserver == nil else { return }
    foregroundObserver = NotificationCenter.default.addObserver(
      forName: UIApplication.willEnterForegroundNotification,
      object: nil,
      queue: .main
    ) { [weak self] _ in
      // AVKit owns transport state while its controls are active. The authored default
      // does not track a pause made with the system controls.
      guard let self, self.controls == nil, !self.isPaused, !self.waitsForPlay,
        let player = self.player, !self.isAtEnd(),
        !MediaPlayback.videoPolicy
          || player.audiovisualBackgroundPlaybackPolicy != .continuesIfPossible
      else { return }
      player.play()
    }
  }

  private func rebuildPlayer(seekTo: CMTime?) {
    stop()
    guard let url = resolveURL() else { return }
    installPlayer(url, seekTo: seekTo)
  }

  /// A finished item is exactly at its end. An unknown duration compares as not a number.
  private func isAtEnd(within slack: Double = 0) -> Bool {
    guard let item = player?.currentItem else { return false }
    return item.duration.seconds > 0 && item.currentTime().seconds >= item.duration.seconds - slack
  }

  private func seek(_ player: AVQueuePlayer, to time: CMTime) {
    seekID &+= 1
    let item = player.currentItem
    pendingSeek = (time, item)
    guard let item else { return }
    guard item.status == .readyToPlay else {
      // It reports the new time at once, and AVFoundation takes no completion handler yet.
      pendingSeek = nil
      player.seek(to: time, toleranceBefore: .zero, toleranceAfter: .zero)
      return
    }
    player.seek(to: time, toleranceBefore: .zero, toleranceAfter: .zero) {
      [weak self, seekID] _ in
      DispatchQueue.main.async {
        // Clearing currentTime lets the app ask for the same time again.
        guard let self, self.seekID == seekID else { return }
        self.pendingSeek = nil
      }
    }
  }

  private func installPlayer(_ url: URL, seekTo: CMTime?) {
    let item = AVPlayerItem(url: url)
    let queuePlayer = AVQueuePlayer()
    // Keep a finished item available for replay and let the system transport show Play.
    queuePlayer.actionAtItemEnd = isLooping ? .advance : .pause
    queuePlayer.isMuted = isMuted
    queuePlayer.volume = volume
    // `play()` starts at this speed.
    queuePlayer.defaultRate = rate
    if isLooping {
      looper = AVPlayerLooper(player: queuePlayer, templateItem: item)
    } else {
      queuePlayer.insert(item, after: nil)
    }
    player = queuePlayer
    updatePlayback(queuePlayer, layoutChanged: true)
    currentItemObserver = queuePlayer.observe(\.currentItem, options: [.initial, .new]) {
      [weak self] player, _ in
      DispatchQueue.main.async {
        guard let self, self.currentItemObserver != nil, self.player === player else { return }
        self.observeItem(player.currentItem)
      }
    }
    installForegroundObserverIfNeeded()
    if let seekTo { seek(queuePlayer, to: seekTo) }
    if !isPaused { queuePlayer.play() }
  }

  func ensurePlaybackAudioSessionIfAudible() {
    guard !audioSessionActivated, isAudiblyPlaying else { return }
    let session = AVAudioSession.sharedInstance()
    do {
      try session.setCategory(.playback, options: MediaPlayback.mix ? [.mixWithOthers] : [])
      try session.setActive(true)
      audioSessionActivated = true
    } catch {
      NSLog("Could not configure video playback: %@", error.localizedDescription)
    }
  }
}

// The overload for SceneVideoView is linked only for plans with native controls.
@MainActor
private func presentVideoControls<T: UIView>(
  _ host: T, _ current: UIViewController?, _ player: AVPlayer?, _ picture: AVPlayerLayer
) -> UIViewController? { nil }

extension SessionView {
  func syncVideoFace(_ id: UInt32) {
    guard let snapshot = snapshot,
      let view = views[id] as? SceneVideoView
    else { return }
    let row: ExactSceneVideoMedia? = snapshot.row(id, .videomedia)
    let source =
      row == nil
      ? ""
      : stringBytes {
        exact_snapshot_side_text(snapshot.raw, SceneTable.videomedia.rawValue, UInt64(id), $0)
      }
    view.configure(
      source: source,
      flags: row?.flags ?? 1,
      fit: row?.fit ?? 0,
      label: snapshot.name(id),
      volume: row?.volume ?? 1,
      rate: row?.rate ?? 1,
      position: row?.position ?? -1)
    view.ensurePlaybackAudioSessionIfAudible()
  }

  func clipVideoCorners(_ id: UInt32, _ layer: CALayer?) {
    let hasClipRect: Bool = (snapshot?.row(id, .cliprect) as ExactSceneClipRect?) != nil
    (views[id] as? SceneVideoView)?.clipCorners(from: layer, hasClipRect: hasClipRect)
  }

  func retireVideoView(_ view: UIView, keepingDisplay: Bool) {
    (view as? SceneVideoView)?.stop(keepingDisplay: keepingDisplay)
  }

  func resetRecycledVideoView(_ view: UIView) {
    (view as? SceneVideoView)?.resetRecycledVideo()
  }

  func disposeAllVideoViews() {
    for view in views.values { (view as? SceneVideoView)?.stop() }
  }
}
