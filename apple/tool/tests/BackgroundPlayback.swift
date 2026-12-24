extension AVAudioSession {
  fileprivate func recordActivation() throws {
    try setActive(true)
    NotificationCenter.default.post(name: .init("activated"), object: self)
  }
}

@MainActor private final class Activations: NSObject {
  var count = 0
  override init() {
    super.init()
    NotificationCenter.default.addObserver(
      self, selector: #selector(active), name: .init("activated"), object: nil)
  }
  @objc private func active() { count += 1 }
}

extension SceneVideoView {
  fileprivate func checkVideo() {
    let parent = UIViewController()
    parent.view.addSubview(self)
    let activations = Activations()
    func set(_ flags: UInt32, volume: Float = 1) {
      configure(source: "clip.mp4", flags: flags | 16 | 32, fit: 0, label: "", volume: volume)
      ensurePlaybackAudioSessionIfAudible()
    }
    set(65)
    guard let player, let controller = parent.children.first as? AVPlayerViewController else {
      fatalError("no video controls")
    }
    func check(_ continues: Bool) {
      precondition(controller.player === player && self.player === player)
      precondition(controller.updatesNowPlayingInfoCenter == continues)
      precondition(
        player.audiovisualBackgroundPlaybackPolicy == (continues ? .continuesIfPossible : .pauses))
    }
    check(true)
    precondition(activations.count == 0 && !audioSessionActivated)
    set(64)
    precondition(activations.count == 1)
    set(0)
    check(false)
    set(64 | 4)
    check(false)
    set(64, volume: 0)
    check(false)
    set(64)
    check(true)
    configure(source: "clip.mp4", flags: 16 | 64, fit: 0, label: "")
    precondition(controls == nil)
    player.pause()
    NotificationCenter.default.post(
      name: UIApplication.willEnterForegroundNotification, object: nil)
    precondition(player.rate == 0)
    resetRecycledVideo()
    precondition(player.currentItem == nil && player.rate == 0)
    set(65)
    guard let transport = self.player, let controls = self.controls as? AVPlayerViewController
    else { fatalError() }
    func wait(_ condition: () -> Bool) {
      let deadline = Date(timeIntervalSinceNow: 5)
      while !condition() {
        precondition(Date() < deadline)
        RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.02))
      }
    }
    transport.play()
    wait { activations.count == 2 }
    transport.isMuted = true
    wait { !controls.updatesNowPlayingInfoCenter }
    transport.volume = 0
    transport.isMuted = false
    set(64)
    precondition(transport.audiovisualBackgroundPlaybackPolicy == .pauses)
    transport.volume = 1
    wait { controls.updatesNowPlayingInfoCenter }
    precondition(transport.rate == 1)
    continuesInBackground = false
    precondition(updatePolicy(transport, in: .background) && transport.rate == 0)
    resetRecycledVideo()
    for flags: UInt32 in [64, 0] {
      set(flags)
      guard let clip = self.player else { fatalError() }
      precondition(clip.rate == 1)
      if flags == 0 { precondition(clip.audiovisualBackgroundPlaybackPolicy == .pauses) }
      NotificationCenter.default.post(
        name: UIApplication.didEnterBackgroundNotification, object: nil)
      precondition(clip.rate == (flags == 64 ? 1 : 0))
      NotificationCenter.default.post(
        name: UIApplication.willEnterForegroundNotification, object: nil)
      resetRecycledVideo()
    }
  }
}

extension SceneAudioView {
  fileprivate func checkAudio() {
    let home = Notification(name: UIScene.didEnterBackgroundNotification)
    let activations = Activations()
    func set(_ flags: UInt32, volume: Float = 1) {
      configure(source: "clip.mp4", flags: flags, volume: volume, rate: 1)
    }
    resume()
    set(4)
    precondition(activations.count == 0)
    set(0)
    precondition(activations.count == 1)
    guard let player else { fatalError("no audio") }
    suspend(home)
    precondition(player.rate == 1)
    player.pause()
    resume()
    precondition(player.rate == 0)
    for (flags, volume) in [(UInt32(1), Float(1)), (4, 1), (0, 0)] {
      set(1)
      set(flags, volume: volume)
      suspend(home)
      precondition(player.rate == 0)
      resume()
      set(0)
      suspend(home)
      precondition(player.rate == 1)
      set(flags, volume: volume)
      set(0)
      precondition(player.rate == 0)
      resume()
      precondition(player.rate == 1)
    }
    suspend(home)
    configure(source: "./clip.mp4", flags: 0, volume: 1, rate: 1)
    guard let next = self.player else { fatalError() }
    precondition(player.currentItem == nil && next.rate == 0)
    resume()
    precondition(next.rate == 1)
    suspend(Notification(name: UIScene.didDisconnectNotification))
    precondition(next.rate == 0)
    stop()
    resume()
    precondition(next.currentItem == nil && next.rate == 0)
  }
}

@main
struct BackgroundPlayback {
  @MainActor static func main() throws {
    let assets = Bundle.main.bundleURL.appendingPathComponent("assets")
    try FileManager.default.createDirectory(at: assets, withIntermediateDirectories: true)
    try Data(CLIP_BYTES).write(to: assets.appendingPathComponent("clip.mp4"))
    SceneVideoView(frame: .zero).checkVideo()
    let audio = SceneAudioView()
    audio.checkAudio()
    print("background playback passed")
  }
}
