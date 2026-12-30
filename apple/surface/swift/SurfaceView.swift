import Foundation

/// The view of each canvas in an app with `surfaces` (LLP 1009). It passes the canvas's
/// arguments in, and raises what the surface sends as `message=` and why it ended as `error=`.
/// `TouchInput.swift` and `MouseInput.swift` pass each platform's devices, and `TouchReader.swift`
/// and `MouseReader.swift` what VoiceOver reads.
@MainActor
class SurfaceView: SessionView.SurfaceBase {
  private weak var host: SessionView?
  private var node: UInt32 = 0
  private var buffer = [UInt8](repeating: 0, count: 65_536)
  private var mounting = false
  /// Whether an event may wait for the end of this turn, or for the page that is about to show.
  private var waits = false
  private var told = false
  /// Page scrolls allowed on the surface, one bit each for left, right, up and down.
  private var pans: UInt32 = 0
  private var picture: SessionView.ShaderPicture?
  override var isShader: Bool { SessionView.ShaderPicture.matches(surfaceName) }
  override var pictureScale: CGFloat { picture?.scale ?? 1 }
  var wantsText: Bool {
    guard !isShader, let row = host?.snapshot?.node(node) else { return false }
    return row.flags & (SceneFlag.fieldEditable | SceneFlag.disabled) == SceneFlag.fieldEditable
  }
  let input = SurfaceInput()
  let reader = SurfaceReader()
  /// Each has a device and a thread of its own.
  private static let most = 4

  func attach(to host: SessionView, _ node: UInt32) {
    (self.host, self.node) = (host, node)
    if isShader {
      if picture == nil { picture = SessionView.ShaderPicture() }
    } else {
      listen()
    }
  }

  /// Whether `touch-action` leaves a scroll in this direction to the page.
  func leaves(_ direction: CGPoint) -> Bool {
    if abs(direction.x) > abs(direction.y) {
      return pans & (direction.x < 0 ? 1 : 2) != 0
    }
    return pans & (direction.y < 0 ? 4 : 8) != 0
  }

  #if os(macOS)
    override func viewDidMoveToSuperview() {
      super.viewDidMoveToSuperview()
      picture?.lifecycle()
    }
  #else
    override func didMoveToSuperview() {
      super.didMoveToSuperview()
      picture?.lifecycle()
    }
  #endif

  override func syncVisibility() {
    if let picture {
      picture.lifecycle()
    } else {
      super.syncVisibility()
    }
  }

  override func mountIfNeeded() {
    guard handle == nil, failure == nil else { return }
    // UIKit can attach the canvas before placing it. Wait for the first real drawable.
    if isShader && bounds.isEmpty { return }
    mounting = true
    let running = host?.views.values.lazy.filter { ($0 as? SurfaceView)?.handle != nil }.count ?? 0
    if running < Self.most {
      // Only a shader needs its scale before the first drawable is allocated.
      if isShader { bindArguments() }
      super.mountIfNeeded()
      if handle != nil, !isShader { observeReader() }
    } else {
      fail(
        """
        At most \(Self.most) app surfaces can be mounted at a time. \
        Remove one before showing "\(surfaceName)".
        """)
    }
    mounting = false
    waits = true
    turned()
  }

  /// Runs after each turn of the app, and before the messages that the turn posts.
  func turned() {
    if handle != nil { bindArguments() }
    guard waits else { return }
    waits = false
    // An event runs a turn of its own, so it cannot start inside this one.
    DispatchQueue.main.async { [weak self] in self?.drainWorldOutputs() }
  }

  private func bindArguments() {
    if let session = host?.session,
      let generation = host?.snapshot?.node(node)?.generation
    {
      var length = 0
      let context = Unmanaged.passUnretained(self).toOpaque()
      let bytes = exact_session_surface_args(session, node, generation, &length, &pans, context) {
        raw, role in
        MainActor.assumeIsolated {
          let view = Unmanaged<SurfaceView>.fromOpaque(raw!).takeUnretainedValue()
          return view.host!.surfaceColour(view, view.node, role)
        }
      }
      if let args = bytes {
        if let picture {
          picture.bind(self, args, length)
        } else if let handle {
          exact_world_set_args(handle, args, length)
        }
      }
    }
  }

  override func drainWorldOutputs() {
    while let host = ready, let message = take(exact_world_take_message) {
      host.postSurfaceEvent(node, message)
    }
    var rows = ExactWorldRows()
    if let text = take({ exact_world_take_description($0, $1, $2, $3, &rows) }) {
      describe(text, rows)
    }
    super.drainWorldOutputs()
    if let host = ready, let failure, !told {
      told = true
      picture?.failed(self, failure)
      host.postSurfaceEvent(node, failure, failed: true)
    }
    waits = ready == nil
  }

  /// The session, when it shows the page that an event would name.
  private var ready: SessionView? {
    guard !mounting, let host, host.takesSurfaceEvents else { return nil }
    return host
  }

  private func take(
    _ text: (OpaquePointer, UnsafeMutablePointer<UInt8>?, Int, UnsafeMutablePointer<Int>) -> Bool
  ) -> String? {
    guard let handle else { return nil }
    var length = 0
    let found = buffer.withUnsafeMutableBufferPointer {
      text(handle, $0.baseAddress, $0.count, &length)
    }
    return found ? String(decoding: buffer[..<length], as: UTF8.self) : nil
  }
}
