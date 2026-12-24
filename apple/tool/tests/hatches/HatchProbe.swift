import Foundation
import UIKit

final class FrameSentinel {
  let label: String
  init(_ label: String) { self.label = label }
}

private enum ProbeAbort: Error { case fail }

@MainActor var events: [String] = []
@MainActor var retainedTickets: [ExactTicket] = []
@MainActor var retainedContexts: [ExactModuleContext] = []
@MainActor weak var directDetachSentinel: FrameSentinel?
@MainActor weak var reentrantOuterSentinel: FrameSentinel?
@MainActor var reentrantTarget: (SessionView, UInt32)?
@MainActor var selfRetireTarget: (SessionView, UIView)?
@MainActor var nestedFrameTarget: (SessionView, UIView)?
@MainActor var batchedNestedFrameTarget: (SessionView, UIView)?
@MainActor var retireSupersedesFrameTarget: (SessionView, UIView)?
@MainActor var nestedRefreshTarget: SessionView?
@MainActor var disposeDuringCallbackHost: SessionView?
@MainActor var recursiveDisposeOnEndHost: SessionView?
@MainActor var searchClearInUpdateTarget: (SessionView, UInt32)?
@MainActor var searchClearInEndTarget: (SessionView, UInt32)?
@MainActor var searchCancelSwitchInEndTarget: (SessionView, UInt32)?
@MainActor var searchRebindOnEndTarget: (SessionView, UInt32)?
@MainActor var updateFrameThenSwitchTarget: (SessionView, UInt32, UIView)?
@MainActor var nestedApplySwitchTarget: (SessionView, UInt32, UIView)?
@MainActor var xFrameSwitchYTarget: (SessionView, UInt32, UIView)?
@MainActor var frameSwitchTarget: (SessionView, UInt32)?
@MainActor var directDetachHost: AnyObject?
@MainActor var reentrantInitHost: AppModuleHost?
@MainActor var reentrantInitStarted = false
@MainActor var reentrantInnerInstance: ExactModule?
@MainActor var loserDestroyDetachOwner: AnyObject?

struct ShownTarget {
  var target: ExactSceneTarget
  struct Authority { let raw: OpaquePointer }
  let authority: Authority
}

func exact_session_press(
  _: UnsafeMutableRawPointer, _: inout ExactSceneTarget, _: OpaquePointer, _: inout Bool
) -> Bool { false }

func exact_session_run_shown(_: UnsafeMutableRawPointer, _ publish: inout Bool) -> Bool {
  publish = false
  return true
}

final class Snapshot {
  func shown(_: ExactSceneTarget) -> ShownTarget? { nil }
  private struct Key: Hashable {
    let table: UInt32
    let node: UInt64
  }
  private var rows: [Key: UnsafeMutableBufferPointer<UInt8>] = [:]
  var subtrees: [UInt32: [UInt32]] = [:]
  var nodes: [UInt32: ExactSceneNode] = [:]
  var names: [UInt32: String] = [:]
  var childMap: [UInt32: [UInt32]] = [:]
  var parents: [UInt32: Int64] = [:]
  var authored: [UInt32: ExactSceneAuthored] = [:]
  var inertNodes: Set<UInt32> = []
  var tabBars: [UInt32: ExactSceneTabBar] = [:]
  var tabBarItems: [UInt32: ExactSceneTabBarItem] = [:]
  var header = ExactSceneHeader()
  var all: [UInt32] { Array(nodes.keys).sorted() }
  var raw: UnsafeMutableRawPointer { Unmanaged.passUnretained(self).toOpaque() }

  deinit {
    for buf in rows.values { buf.deallocate() }
  }

  func set(_ table: SceneTable, _ node: UInt32, _ value: String?) {
    let key = Key(table: table.rawValue, node: UInt64(node))
    if let old = rows.removeValue(forKey: key) { old.deallocate() }
    guard let value else { return }
    let bytes = Array(value.utf8)
    guard !bytes.isEmpty else { return }
    let buf = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: bytes.count)
    _ = buf.initialize(from: bytes)
    rows[key] = buf
  }

  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func name(_ id: UInt32) -> String? { names[id] }
  func role(_ id: UInt32) -> SceneRole { .none }
  func inert(_ id: UInt32) -> Bool { inertNodes.contains(id) }
  func children(_ id: UInt32) -> [UInt32] { childMap[id] ?? [] }
  func parent<T: BinaryInteger>(_ id: T) -> Int64 {
    guard let key = UInt32(exactly: id) else { return -1 }
    return parents[key] ?? -1
  }
  func subtree(_ roots: [UInt32]) -> [UInt32] { roots.flatMap { subtrees[$0] ?? [$0] } }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    nodes[id]?.generation == generation
  }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    if table == .tabbar, let v = tabBars[id] as? T { return v }
    if table == .tabbaritem, let v = tabBarItems[id] as? T { return v }
    if table == .authored, let v = authored[id] as? T { return v }
    return nil
  }

  func lookup(table: UInt32, key: UInt64, count: UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?
  {
    guard let buf = rows[Key(table: table, node: key)], !buf.isEmpty else {
      count.pointee = 0
      return nil
    }
    count.pointee = buf.count
    return UnsafePointer(buf.baseAddress)
  }
}

// This fixture mounts a standalone editor without a sidebar controller.
func preserveDisabledSearch(_: UIView, _: Bool) {}

func exact_snapshot_native_chrome_control_exposed(_ raw: UnsafeMutableRawPointer, _ id: UInt32)
  -> Bool
{
  !Unmanaged<Snapshot>.fromOpaque(raw).takeUnretainedValue().inert(id)
}

final class Revision {
  var header = ExactSceneHeader()
  var replaces: [ExactSceneReplace] = []
  var nodes: [ExactSceneNode] = []
  var children = UnsafeBufferPointer<UInt32>(start: nil, count: 0)
  var raising: [UInt32] = []
  init() {}
  init(_ raw: UnsafeMutableRawPointer) {
    header.revision = UInt64(UInt(bitPattern: raw))
    if header.revision == 0x7105 || header.revision == 0x7106 { header.whole = 1 }
  }
}

@_cdecl("exact_test_side_text")
func exactTestSideText(
  _ raw: UnsafeRawPointer?, _ table: UInt32, _ key: UInt64, _ count: UnsafeMutablePointer<Int>?
) -> UnsafePointer<UInt8>? {
  guard let raw, let count else { return nil }
  let snap = Unmanaged<Snapshot>.fromOpaque(raw).takeUnretainedValue()
  return snap.lookup(table: table, key: key, count: count)
}

@_cdecl("exact_test_session_free")
func exactTestSessionFree(_ raw: UnsafeMutableRawPointer?) {
  MainActor.assumeIsolated {
    let addr = raw.map { UInt(bitPattern: $0) } ?? 0
    events.append("free:\(addr)")
  }
}

func stringBytes(_ body: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var count = 0
  guard let ptr = body(&count), count > 0 else { return "" }
  return String(decoding: UnsafeBufferPointer(start: ptr, count: count), as: UTF8.self)
}

final class DialogHost {
  var controllers: [UInt32: UIViewController] = [:]
  var moving = false
  func setTestIdentifier(_ node: UInt32, _ identifier: String?) {}
  func activate(_ node: UInt32, detail: UInt32) -> Bool { false }
}

/// No keyboard opens in this harness.
func openKeyboardMinY(in host: UIView) -> CGFloat? { nil }

@MainActor func drainHapticCommands(_ view: SessionView) { view.hapticDrains += 1 }

func groupedPaint(_: SessionView, _: UInt32) -> Bool { false }
func setViewportAck(_: SessionView, _: ((CFRunLoopObserver?, CFRunLoopActivity) -> Void)?) {}

func loadBundledPlan() throws -> Data { Data() }
func exact_session_plan_flags(_ bytes: UnsafePointer<UInt8>?, _ count: Int) -> UInt32 { 16 }

final class SessionView: UIView {
  var hostStarted = true
  var nextOpenFrame: OpenPresentation?
  var hapticDrains = 0
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot? = Snapshot()
  var acknowledgement: CFRunLoopObserver?
  var publication = (sequence: UInt64(0), unapplied: false, failure: String?.none)
  var failure: UILabel?
  var takeError = ""
  var fieldSettlements = 0
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  var testIdentifiers = TestIdentifiers()
  var dialogues = DialogHost()
  var adoptedPromptFields: Set<UInt32> = []
  var recyclePool: AnyObject?
  var containerAccess: Set<ObjectIdentifier> = []
  var hasMockNativeContainer = false
  var syncTraitRefresh = false
  var needsAppearanceRefresh = false
  var applyingFieldRevision = false
  var postedRuns = 0
  let dirtyFields = Set<UInt32>()
  func listPostsClose() -> Bool { false }
  func recordListCloseWake() {}
  var onApplyRevision: ((Revision) throws -> [UInt32])?
  var onCompleteCommands: ((Bool) -> Void)?

  deinit { dispose() }

  override func traitCollectionDidChange(_ previous: UITraitCollection?) {
    super.traitCollectionDidChange(previous)
    if traitCollection.hasDifferentColorAppearance(comparedTo: previous) {
      scheduleHatchAppearanceRefresh(self)
      if syncTraitRefresh {
        flushHatchAppearanceRefresh(self)
      } else {
        setNeedsLayout()
      }
    }
  }
  override func layoutSubviews() {
    super.layoutSubviews()
    flushHatchAppearanceRefresh(self)
  }

  func placement(_ id: UInt32) -> (UIView, CGRect)? { nil }
  func updateHover(_ view: UIView, _ node: ExactSceneNode) {}
  func fieldFace(_ id: UInt32) {
    if let field = views[id] as? UITextField { field.placeholder = "field-\(id)" }
    events.append("fieldFace:\(id)")
  }
  func hostViewController() -> UIViewController? { nil }
  func symbolImage(_ name: String, points: CGFloat) -> UIImage? { nil }
  func accessObject(_ id: UInt32) -> UIAccessibilityElement? { nil }
  func accessPathHidden(_ id: UInt32, in scene: Snapshot, covered: Set<UInt32>?) -> Bool {
    var at = Int64(id)
    while let node = UInt32(exactly: at) {
      let state = (scene.row(node, .authored) as ExactSceneAuthored?)?.state ?? 0
      if state & (SceneState.hidden | SceneState.displayNone) != 0
        || covered?.contains(node) == true
      {
        return true
      }
      at = scene.parent(node)
    }
    return false
  }
  func attachAcceptanceSuites() {}
  func fieldEditsQueued(_ session: UnsafeMutableRawPointer) -> Set<UInt32> { [] }
  func settleFields(_ queued: Set<UInt32>) { fieldSettlements += 1 }
  func fieldCompletionInputsDrained(_ runs: Int) {}
  func sessionError() -> String {
    defer { takeError = "" }
    return takeError
  }
  func drainWorldCommands() { events.append("world:drain") }
  func loadVectorsIfNeeded() throws {}
  func apply(_ revision: Revision) throws -> [UInt32] {
    try onApplyRevision?(revision) ?? []
  }
  func notifyCanvasRefused(_ error: Error) {}
  func notifyLateScrollFrame() {}
  func notifyCanvasImageMountAcknowledged() {}
  func captureViewportFrame(_ rev: UInt64) {}
  func followHref(_ id: UInt32) -> Bool { false }
  func drainWindowIntents() {}
  func seedCanvasRevision(_ revision: inout Revision) {}
  func mount(_ id: UInt32, ordering: Bool, framing: Bool) {
    guard framing, let view = views[id], let node = snapshot?.node(id) else { return }
    let r = CGRect(
      x: CGFloat(node.x), y: CGFloat(node.y), width: CGFloat(node.width),
      height: CGFloat(node.height))
    withHatchFrame(self, id, view, r) { self.frameView(view, r) }
  }
  func placeLayer(_ layer: CALayer, below sibling: CALayer, in parent: CALayer) {
    if layer.superlayer !== parent { parent.insertSublayer(layer, below: sibling) }
  }
  func frameLayer(_ layer: CALayer, _ frame: CGRect) { layer.frame = frame }

  func viewShapeFlags() -> UInt32 { 0 }
  func isPoolableView(_ type: UIView.Type) -> Bool { true }
  func canPoolLayer(_ layer: CALayer) -> Bool { true }
  func detachRecycledLayer(_ id: UInt32) -> CALayer? { nil }
  func adoptRecycledLayer(_ id: UInt32, _ layer: CALayer) {}
  func worked(_ name: String, _ id: UInt32) {}
  func resetRecycledAccess(_ id: UInt32, _ view: UIView) {}
  func resetRecycledHover(_ view: UIView) {}
  func resetRecycledColourScope(_ id: UInt32, _ view: UIView) {}
  func resetRecycledGesture(_ view: UIView) {}
  func resetRecycledGlyphText(_ view: UIView) {}
  func resetRecycledImage(_ id: UInt32, _ view: UIView) {}
  func resetRecycledScroll(_ id: UInt32, _ view: UIView) {}
  func resetRecycledButton(_ view: UIView) {}
  func resetRecycledVector(_ id: UInt32, _ view: UIView) {}
  func resetRecycledInput(_ id: UInt32, _ view: UIView) {}
  func resetPooledLayerScope(_ layer: CALayer) {}

  func refuse(_ message: String) {
    failure = UILabel()
    failure?.text = message
    events.append("refuse:\(message)")
  }

  func disposeMockNativeContainers() {
    if hasMockNativeContainer {
      hasMockNativeContainer = false
      events.append("container:destroy")
    }
  }

  func dispose() {
    guard beginHatchDispose(self) else { return }
    exact_identifier_cursor_free(testIdentifiers.cursor)
    testIdentifiers = TestIdentifiers()
    if let session {
      self.session = nil
      releaseHatchSession(self, session)
    }
    finishHatchDispose(self) { $0.disposeTail() }
  }

  private func disposeTail() {
    disposeNativeViews(self)
    // Match Applier.dispose: clear views and remove subviews during disposal.
    TabBarHost.detach(from: self)
    for v in views.values { v.removeFromSuperview() }
    views.removeAll()
  }
}

final class PrimaryModule: ExactModule, ExactHatchProvider {
  func updateHatch(_ name: String, view: UIView, data: [String: String]) {
    let val = data["v"] ?? "-"
    events.append("A:update:\(name):\(view.tag):\(val.count)")
    if name == "acc-rot" {
      view.transform = CGAffineTransform(rotationAngle: .pi / 4)
    }
    if name == "nested-apply-switch", let (session, id, target) = nestedApplySwitchTarget {
      nestedApplySwitchTarget = nil
      withHatchApply(session) {
        sameNameUsesAlternate = true
        session.snapshot?.set(.hatch, id, "switch-mod\0{\"v\":\"rep\"}")
        hatchFace(session, id)
        let r = CGRect(x: 0, y: 0, width: 120, height: 40)
        withHatchFrame(session, id, target, r) { session.frameView(target, r) }
      }
    }
    if name == "update-frame-then-switch", let (session, id, target) = updateFrameThenSwitchTarget {
      updateFrameThenSwitchTarget = nil
      let r = CGRect(x: 0, y: 0, width: 80, height: 40)
      withHatchFrame(session, id, target, r) { session.frameView(target, r) }
      sameNameUsesAlternate = true
      session.snapshot?.set(.hatch, id, "switch-mod\0{\"v\":\"rep\"}")
      hatchFace(session, id)
    }
    if name == "search-clear-in-update", let (session, id) = searchClearInUpdateTarget {
      searchClearInUpdateTarget = nil
      session.snapshot?.set(.hatch, id, nil)
      hatchFace(session, id)
    }
    if name == "self-retire", let (session, target) = selfRetireTarget {
      selfRetireTarget = nil
      retireHatch(session, target)
    }
    if name == "batch-nested-frame", let (session, target) = batchedNestedFrameTarget {
      batchedNestedFrameTarget = nil
      let nested = CGRect(x: 0, y: 0, width: 120, height: 40)
      withHatchFrame(session, UInt32(target.tag), target, nested) {
        session.frameView(target, nested)
      }
    }
    if name == "trait-probe" {
      observedTraitStyles.append(view.traitCollection.userInterfaceStyle)
    }
    if name == "nested-refresh", let session = nestedRefreshTarget {
      nestedRefreshTarget = nil
      scheduleHatchAppearanceRefresh(session)
      flushHatchAppearanceRefresh(session)
    }
    if name == "dispose-in-update", let session = disposeDuringCallbackHost {
      disposeDuringCallbackHost = nil
      events.append("A:enter:\(name)")
      session.dispose()
      events.append("A:exit:\(name)")
    }
  }
  func frameHatch(_ name: String, view: UIView, previous: CGRect) {
    events.append("A:frame:\(name):\(view.tag):\(Int(previous.width))->\(Int(view.bounds.width))")
    if name == "acc-rot" || view.tag == 51 {
      accPrevRects.append(previous)
      if let (session, id, target, nestedRect) = accNestedMountTarget {
        if let layer = session.layers[id] { accLayerObservedInCallback.append(layer.frame) }
        accNestedMountTarget = nil
        _ = session.mountTabBarAccessory(id, target, nestedRect, true)
      }
    }
    if name == "x-frame-switch-y", let (session, yId, yView) = xFrameSwitchYTarget {
      xFrameSwitchYTarget = nil
      withHatchApply(session) {
        session.snapshot?.set(.hatch, yId, "winner\0{\"v\":\"ok\"}")
        hatchFace(session, yId)
        let r = CGRect(x: 0, y: 0, width: 120, height: 40)
        withHatchFrame(session, yId, yView, r) { session.frameView(yView, r) }
      }
      events.append("A:frame-exit:\(name):\(view.tag)")
    }
    if name == "frame-switch", let (session, id) = frameSwitchTarget {
      frameSwitchTarget = nil
      sameNameUsesAlternate = true
      session.snapshot?.set(.hatch, id, "switch-mod\0{\"v\":\"rep\"}")
      hatchFace(session, id)
    }
    if name == "nested-frame", let (session, target) = nestedFrameTarget {
      nestedFrameTarget = nil
      let nested = CGRect(x: 0, y: 0, width: 120, height: 40)
      withHatchFrame(session, UInt32(target.tag), target, nested) {
        session.frameView(target, nested)
      }
    }
  }
  func endHatch(_ name: String, view: UIView) {
    events.append("A:end:\(name):\(view.tag)")
    if let hook = endHatchPlaceDuringDispose {
      endHatchPlaceDuringDispose = nil
      hook()
    }
    if name == "recycle-alpha" {
      view.alpha = 1.0
    }
    if name == "search-label" || name == "search-clear-in-update" {
      view.accessibilityLabel = nil
      view.accessibilityIdentifier = nil
      (view as? UITextField)?.isEnabled = false
      (view as? UITextField)?.placeholder = nil
      if let (session, id) = searchClearInEndTarget {
        searchClearInEndTarget = nil
        hatchFace(session, id)
      }
      if let (session, id) = searchCancelSwitchInEndTarget {
        searchCancelSwitchInEndTarget = nil
        session.snapshot?.set(.hatch, id, nil)
        hatchFace(session, id)
      }
      if let (session, id) = searchRebindOnEndTarget {
        searchRebindOnEndTarget = nil
        sameNameUsesAlternate = true
        session.snapshot?.set(.hatch, id, "switch-mod\0{\"v\":\"rep\"}")
        hatchFace(session, id)
      }
    }
    if name == "retire-supersedes", let (session, target) = retireSupersedesFrameTarget {
      retireSupersedesFrameTarget = nil
      let nested = CGRect(x: 0, y: 0, width: 120, height: 40)
      withHatchFrame(session, UInt32(target.tag), target, nested) {
        session.frameView(target, nested)
      }
    }
    if name == "check-loss-in-end", let (session, id) = searchCancelSwitchInEndTarget {
      searchCancelSwitchInEndTarget = nil
      session.snapshot?.set(.hatch, id, nil)
      lostDuringEndChecked = hatchBindingLost(session, id, view)
      hatchFace(session, id)
    }
    if name == "reenter", let (session, id) = reentrantTarget {
      reentrantTarget = nil
      session.snapshot?.set(.hatch, id, "winner\0{\"v\":\"ok\"}")
      hatchFace(session, id)
    }
    if name == "recursive-dispose", let session = recursiveDisposeOnEndHost {
      recursiveDisposeOnEndHost = nil
      events.append("A:end-enter:\(view.tag)")
      session.dispose()
      events.append("A:end-exit:\(view.tag)")
    }
  }
  override func destroy() { events.append("A:destroy") }
}

final class AlternateModule: ExactModule, ExactHatchProvider {
  func updateHatch(_ name: String, view: UIView, data: [String: String]) {
    events.append("B:update:\(name):\(view.tag)")
    if view is UISearchTextField {
      view.accessibilityLabel = "provider-B-label"
    }
  }
  func frameHatch(_ name: String, view: UIView, previous: CGRect) {
    events.append("B:frame:\(name):\(view.tag):\(Int(previous.width))->\(Int(view.bounds.width))")
  }
  func endHatch(_ name: String, view: UIView) {
    events.append("B:end:\(name):\(view.tag)")
  }
  override func destroy() { events.append("B:destroy") }
}

final class ViewOnlyLegacyModule: ExactModule {
  required init(context: ExactModuleContext) {
    super.init(context: context)
    events.append("V:init-must-not-run")
  }
}

final class DirectDetachInitModule: ExactModule {
  required init(context: ExactModuleContext) {
    super.init(context: context)
    events.append("D:init")
    retainedContexts.append(context)
    let sentinel = FrameSentinel("direct-detach")
    directDetachSentinel = sentinel
    retainedTickets.append(context.frames { _ in _ = sentinel.label })
    if let owner = directDetachHost {
      directDetachHost = nil
      AppModuleHost.detach(from: owner)
    }
  }
  override func destroy() { events.append("D:destroy") }
}

final class ReentrantInitModule: ExactModule {
  let label: String
  required init(context: ExactModuleContext) {
    if !reentrantInitStarted {
      reentrantInitStarted = true
      label = "outer"
      super.init(context: context)
      events.append("R:init:outer")
      retainedContexts.append(context)
      let sentinel = FrameSentinel("reentrant-outer")
      reentrantOuterSentinel = sentinel
      retainedTickets.append(context.frames { _ in _ = sentinel.label })
      if let host = reentrantInitHost {
        reentrantInnerInstance = host.module(ReentrantInitModule.self)
      }
    } else {
      label = "inner"
      super.init(context: context)
      events.append("R:init:inner")
    }
  }
  override func destroy() {
    events.append("R:destroy:\(label)")
    if label == "outer", let owner = loserDestroyDetachOwner {
      loserDestroyDetachOwner = nil
      AppModuleHost.detach(from: owner)
    }
  }
}

@MainActor var sameNameUsesAlternate = false

@MainActor func exactAppHatch(_ name: String) -> ExactModule.Type? {
  switch name {
  case "marker", "reenter", "winner", "self-retire", "nested-frame", "batch-nested-frame",
    "retire-supersedes", "nested-refresh", "dispose-in-update", "recursive-dispose",
    "recycle-alpha", "search-label", "search-clear-in-update",
    "update-frame-then-switch", "nested-apply-switch", "x-frame-switch-y",
    "frame-switch", "acc-rot", "trait-probe", "check-loss-in-end":
    return PrimaryModule.self
  case "prompt-field":
    return PromptHatchModule.self
  case "dispose-on-frame":
    return DisposeOnFrameModule.self
  case "abandon-init":
    return AbandonInitHatchModule.self
  case "switch-mod":
    return sameNameUsesAlternate ? AlternateModule.self : PrimaryModule.self
  case "view-only":
    return ViewOnlyLegacyModule.self
  default:
    return nil
  }
}

@main
@MainActor
struct HatchProbeMain {
  static func takeEvents() -> [String] {
    let got = events
    events.removeAll()
    return got
  }

  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\nevents=\(events)\n", stderr)
      exit(2)
    }
  }

  static func expect(_ expected: [String], _ msg: String) {
    let got = takeEvents()
    if got != expected {
      fputs("FAIL: \(msg)\n  got:      \(got)\n  expected: \(expected)\n", stderr)
      exit(2)
    }
  }

  static func mountOwnedSiblings(on session: SessionView, hatch: String) {
    let a = UIView()
    a.tag = 11
    let b = UIView()
    b.tag = 12
    session.addSubview(a)
    session.addSubview(b)
    session.views[11] = a
    session.views[12] = b
    session.snapshot?.set(.hatch, 11, "\(hatch)\0{\"v\":\"a\"}")
    session.snapshot?.set(.hatch, 12, "\(hatch)\0{\"v\":\"b\"}")
    hatchFace(session, 11)
    hatchFace(session, 12)
  }

  static func runAbandonedInitProbes(only: String?) {
    if only == nil || only == "direct" {
      let detachOwner = NSObject()
      let detachHost = AppModuleHost.owned(by: detachOwner)
      directDetachHost = detachOwner
      check(detachHost.module(DirectDetachInitModule.self) == nil, "detached host returns nil")
      expect(["D:init", "D:destroy"], "direct detach destroys abandoned instance once")
      check(
        directDetachSentinel == nil,
        "direct-detach abandoned context.close() must release frame callback sentinel synchronously"
      )
    }

    if only == nil || only == "reentrant" {
      let reentOwner = NSObject()
      let reentHost = AppModuleHost.owned(by: reentOwner)
      reentrantInitHost = reentHost
      let returned = reentHost.module(ReentrantInitModule.self)
      check(
        returned != nil && returned === reentrantInnerInstance,
        "reentrant init returns inner winner")
      check(
        reentHost.module(ReentrantInitModule.self) === reentrantInnerInstance, "cache keeps inner")
      expect(
        ["R:init:outer", "R:init:inner", "R:destroy:outer"],
        "outer loser destroyed once; inner survives")
      check(
        reentrantOuterSentinel == nil,
        "reentrant-loser abandoned context.close() must release frame callback sentinel synchronously"
      )

      // Positive control: a live context retains its frame callback sentinel until close().
      let liveCtx = ExactModuleContext()
      weak var liveSentinel: FrameSentinel?
      do {
        let s = FrameSentinel("live")
        liveSentinel = s
        retainedTickets.append(liveCtx.frames { _ in _ = s.label })
      }
      check(
        liveSentinel != nil, "positive control: live context retains frame sentinel before close()")
      liveCtx.close()
      check(
        liveSentinel == nil, "positive control: live context releases frame sentinel on close()")

      // Loser destroy() detaching host must cause module(_:) to return nil, never a destroyed winner.
      reentrantInitStarted = false
      reentrantInnerInstance = nil
      let loserDetachOwner = NSObject()
      let loserDetachHost = AppModuleHost.owned(by: loserDetachOwner)
      reentrantInitHost = loserDetachHost
      loserDestroyDetachOwner = loserDetachOwner
      let deadWinner = loserDetachHost.module(ReentrantInitModule.self)
      check(
        deadWinner == nil, "loser destroy detaching host must return nil, never a destroyed winner")
      expect(
        ["R:init:outer", "R:init:inner", "R:destroy:outer", "R:destroy:inner"],
        "both outer loser and inner winner destroyed once each"
      )
      check(reentrantOuterSentinel == nil, "loser-detach abandoned context sentinel released")

      AppModuleHost.detach(from: reentOwner)
      expect(["R:destroy:inner"], "detaching surviving reentrant host destroys inner once")
    }
  }

  static func main() {
    if let arg = CommandLine.arguments.first(where: { $0.hasPrefix("--only-abandoned=") }) {
      runAbandonedInitProbes(only: String(arg.dropFirst("--only-abandoned=".count)))
      retainedTickets.removeAll()
      retainedContexts.removeAll()
      exit(0)
    }
    let s1 = SessionView()
    let s2 = SessionView()
    s1.session = UnsafeMutableRawPointer(bitPattern: 0x1001)
    s2.session = UnsafeMutableRawPointer(bitPattern: 0x2002)
    let v1 = UIView(frame: CGRect(x: 0, y: 0, width: 10, height: 10))
    let v2 = UIView(frame: CGRect(x: 0, y: 0, width: 20, height: 20))
    let v3 = UIView(frame: CGRect(x: 0, y: 0, width: 30, height: 30))
    v1.tag = 1
    v2.tag = 2
    v3.tag = 3
    s1.views[1] = v1
    s1.views[3] = v3
    s2.views[2] = v2

    // 1. Multi-session isolation, >1024-byte payload, and ACTUAL generated SwiftHooks frameView.
    let big = String(repeating: "x", count: 1500)
    s1.snapshot?.set(.hatch, 1, "marker\0{\"v\":\"\(big)\"}")
    s2.snapshot?.set(.hatch, 2, "marker\0{\"v\":\"hi\"}")
    hatchFace(s1, 1)
    hatchFace(s2, 2)
    expect(
      ["A:update:marker:1:1500", "A:update:marker:2:2"], "initial multi-session hatch updates")
    // Identical hatchFace must stay silent; invalidateHatchFace and data changes re-run once.
    hatchFace(s1, 1)
    expect([], "identical hatchFace must not re-run updateHatch")
    invalidateHatchFace(s1, 1)
    expect(["A:update:marker:1:1500"], "invalidateHatchFace must re-run updateHatch")
    withHatchApply(s1) {
      invalidateHatchFace(s1, 1)
      hatchFace(s1, 1)
    }
    expect(["A:update:marker:1:1500"], "batched invalidateHatchFace re-runs updateHatch once")
    invalidateHatchFace(s1, 99)
    expect([], "invalidateHatchFace ignores unhatched node")
    s1.snapshot?.set(.hatch, 1, "marker\0{\"v\":\"changed\"}")
    hatchFace(s1, 1)
    expect(["A:update:marker:1:7"], "changed hatch data updates provider once")
    hatchFace(s1, 1)
    expect([], "repeat hatchFace after data change stays silent")

    let rot = CGAffineTransform(rotationAngle: 0.7)
    v1.transform = rot
    let firstRect = CGRect(x: 10, y: 20, width: 80, height: 40)
    withHatchFrame(s1, 1, v1, firstRect) { s1.frameView(v1, firstRect) }
    check(
      v1.bounds.size == firstRect.size && v1.center == CGPoint(x: firstRect.midX, y: firstRect.midY)
        && v1.transform == rot, "generated frameView placement 1")
    let secondRect = CGRect(x: 10, y: 20, width: 120, height: 40)
    withHatchFrame(s1, 1, v1, secondRect) { s1.frameView(v1, secondRect) }
    check(
      v1.bounds.size == secondRect.size && v1.transform == rot, "generated frameView placement 2")
    expect(
      ["A:frame:marker:1:0->80", "A:frame:marker:1:80->120"], "transform-aware frame sequence")

    // 2. Non-conforming view-only legacy module fails loudly BEFORE construction.
    s1.snapshot?.set(.hatch, 3, "view-only\0{}")
    hatchFace(s1, 3)
    let refused = takeEvents()
    check(
      refused.count == 1 && refused[0].contains("view-only")
        && refused[0].contains("ExactHatchProvider"),
      "non-conforming legacy module must refuse without constructing: \(refused)")

    // 3. Real RowRecycle.swift pairing & pooling exclusion: outgoing hatched control keeps tag 10
    // until endHatch, is neither paired nor pooled, and never clobbers incoming control alpha 0.5!
    let sRecy = SessionView()
    let outCtrl = UIControl()
    outCtrl.tag = 10
    outCtrl.alpha = 0.8
    sRecy.views[10] = outCtrl
    sRecy.snapshot?.nodes[10] = ExactSceneNode(
      node: 10, generation: 1, kind: SceneKind.button.rawValue, flags: 0, x: 0, y: 0, width: 40,
      height: 20, children_offset: 0, children_count: 0)
    sRecy.snapshot?.set(.hatch, 10, "recycle-alpha\0{\"v\":\"a\"}")
    hatchFace(sRecy, 10)
    expect(["A:update:recycle-alpha:10:1"], "mount outgoing hatched control")
    let rev = Revision()
    rev.replaces = [ExactSceneReplace(node: 20, from: 10)]
    rev.nodes = [
      ExactSceneNode(
        node: 20, generation: 1, kind: SceneKind.button.rawValue, flags: 0, x: 0, y: 0, width: 40,
        height: 20, children_offset: 0, children_count: 0)
    ]
    let pairs = sRecy.prepareRowRecycle(sRecy.snapshot!, rev, [10])
    check(pairs.isEmpty, "real prepareRowRecycle must exclude active hatched view from pairing")
    let inCtrl = UIControl()
    inCtrl.tag = 20
    inCtrl.alpha = 0.5
    withHatchApply(sRecy) {
      let pooled = sRecy.poolRemovedView(10, outCtrl)
      check(!pooled, "real poolRemovedView must refuse active hatched view")
      retireHatch(sRecy, outCtrl)
      sRecy.views[20] = inCtrl
      expect([], "no endHatch mid-apply during row replacement")
    }
    expect(["A:end:recycle-alpha:10"], "outgoing endHatch saw original tag 10")
    check(
      outCtrl.alpha == 1.0 && inCtrl.alpha == 0.5 && inCtrl.tag == 20,
      "outgoing endHatch must not clobber incoming control alpha")
    sRecy.dispose()
    expect(["A:destroy"], "recycling session teardown")

    // 4. Retained UISearchTextField restoration via real HeaderSearch.swift helpers
    // (applySearchGate + restoreSearchEditorAfterHatchEnd) on an editable field node:
    // idle clear, reentrant clear during updateHatch, second clear during endHatch,
    // malformed dataset JSON, and replacement binding during endHatch.
    let sSearch = SessionView()
    let searchField = UISearchTextField()
    searchField.tag = 30
    sSearch.views[30] = searchField
    sSearch.snapshot?.nodes[29] = ExactSceneNode(
      node: 29, generation: 1, kind: SceneKind.box.rawValue, flags: 0, x: 0, y: 0, width: 200,
      height: 44, children_offset: 0, children_count: 0)
    sSearch.snapshot?.nodes[30] = ExactSceneNode(
      node: 30, generation: 1, kind: SceneKind.field.rawValue, flags: SceneFlag.editable, x: 0,
      y: 0, width: 100, height: 32, children_offset: 0, children_count: 0)
    sSearch.snapshot?.parents[30] = 29
    sSearch.snapshot?.names[30] = "Search Items"
    sSearch.testIdentifiers.names[30] = (1, "search-field")
    sSearch.snapshot?.set(.hatch, 30, "search-label\0{\"v\":\"a\"}")
    hatchFace(sSearch, 30)
    expect(["A:update:search-label:30:1"], "mount search field hatch")
    sSearch.snapshot?.set(.hatch, 30, nil)
    hatchFace(sSearch, 30)
    expect(
      ["A:end:search-label:30", "fieldFace:30"],
      "idle search clear restores after endHatch"
    )
    check(
      searchField.accessibilityLabel == "Search Items"
        && searchField.accessibilityIdentifier == "search-field"
        && searchField.isEnabled && !searchField.accessibilityElementsHidden
        && searchField.placeholder == "field-30",
      "real HeaderSearch helpers must restore label, identifier, editable gate, visibility, and field face"
    )

    // Authored aria-hidden on self and on ancestor must survive search restoration while keeping editor enabled, then clear on reveal.
    let selfHiddenSearch = ExactSceneAuthored(
      node: 30, role: 0, state: SceneState.hidden, value: 0)
    let ancHiddenSearch = ExactSceneAuthored(
      node: 29, role: 0, state: SceneState.hidden, value: 0)
    for (label, selfHidden, ancHidden) in [
      ("search-self-hidden", true, false),
      ("search-ancestor-hidden", false, true),
    ] {
      sSearch.snapshot?.authored[30] = selfHidden ? selfHiddenSearch : nil
      sSearch.snapshot?.authored[29] = ancHidden ? ancHiddenSearch : nil
      searchField.accessibilityElementsHidden = true
      sSearch.snapshot?.set(.hatch, 30, "search-label\0{\"v\":\"h\"}")
      hatchFace(sSearch, 30)
      _ = takeEvents()
      sSearch.snapshot?.set(.hatch, 30, nil)
      hatchFace(sSearch, 30)
      expect(["A:end:search-label:30", "fieldFace:30"], "hidden search clear (\(label))")
      check(
        sSearch.views[30] === searchField && searchField.isEnabled
          && searchField.accessibilityElementsHidden,
        "retained search editor must preserve authored accessibility hiding while remaining enabled (\(label))"
      )
      // Reveal and confirm restoration exposes the editor again.
      sSearch.snapshot?.authored[30] = nil
      sSearch.snapshot?.authored[29] = nil
      sSearch.snapshot?.set(.hatch, 30, "search-label\0{\"v\":\"r\"}")
      hatchFace(sSearch, 30)
      _ = takeEvents()
      sSearch.snapshot?.set(.hatch, 30, nil)
      hatchFace(sSearch, 30)
      _ = takeEvents()
      check(
        !searchField.accessibilityElementsHidden,
        "revealing hidden search editor must clear accessibilityElementsHidden (\(label))"
      )
    }

    // Reentrant clear from updateHatch: endHatch runs before restoration.
    searchClearInUpdateTarget = (sSearch, 30)
    sSearch.snapshot?.set(.hatch, 30, "search-clear-in-update\0{\"v\":\"a\"}")
    hatchFace(sSearch, 30)
    expect(
      ["A:update:search-clear-in-update:30:1", "A:end:search-clear-in-update:30", "fieldFace:30"],
      "reentrant clear during updateHatch restores only after endHatch"
    )
    check(
      searchField.accessibilityLabel == "Search Items"
        && searchField.accessibilityIdentifier == "search-field"
        && searchField.isEnabled && searchField.placeholder == "field-30",
      "reentrant search clear must restore all editor fields after endHatch"
    )

    // Second clear during endHatch with payload still absent: one end, one restoration, no late frame.
    sSearch.snapshot?.set(.hatch, 30, "search-label\0{\"v\":\"a\"}")
    hatchFace(sSearch, 30)
    expect(["A:update:search-label:30:1"], "rebind search field before double-clear test")
    searchClearInEndTarget = (sSearch, 30)
    sSearch.snapshot?.set(.hatch, 30, nil)
    hatchFace(sSearch, 30)
    let rSearch = CGRect(x: 0, y: 0, width: 120, height: 32)
    withHatchFrame(sSearch, 30, searchField, rSearch) { sSearch.frameView(searchField, rSearch) }
    expect(
      ["A:end:search-label:30", "fieldFace:30"],
      "reentrant second clear during endHatch restores once with no late frame"
    )
    check(
      searchField.accessibilityLabel == "Search Items"
        && searchField.accessibilityIdentifier == "search-field"
        && searchField.isEnabled && searchField.placeholder == "field-30",
      "second clear during endHatch must keep editor enabled and restored"
    )

    // Malformed dataset JSON on active search editor routes through clear and restores once.
    sSearch.snapshot?.set(.hatch, 30, "search-label\0{\"v\":\"a\"}")
    hatchFace(sSearch, 30)
    expect(["A:update:search-label:30:1"], "rebind search field before malformed JSON test")
    sSearch.snapshot?.set(.hatch, 30, "search-label\0{bad-json")
    check(
      hatchBindingLost(sSearch, 30, searchField),
      "malformed dataset JSON must classify active hatch binding as lost"
    )
    hatchFace(sSearch, 30)
    withHatchFrame(sSearch, 30, searchField, rSearch) { sSearch.frameView(searchField, rSearch) }
    expect(
      ["A:end:search-label:30", "fieldFace:30"],
      "malformed JSON on active search editor ends once, restores once, and drops late frame"
    )
    check(
      searchField.accessibilityLabel == "Search Items"
        && searchField.accessibilityIdentifier == "search-field"
        && searchField.isEnabled && searchField.placeholder == "field-30",
      "malformed JSON clear must restore editable search editor"
    )

    // Clear during outgoing replacement endHatch cancels B and restores the search editor.
    sSearch.snapshot?.set(.hatch, 30, "search-label\0{\"v\":\"a\"}")
    hatchFace(sSearch, 30)
    expect(["A:update:search-label:30:1"], "rebind search field before cancelled-switch test")
    searchCancelSwitchInEndTarget = (sSearch, 30)
    sameNameUsesAlternate = true
    sSearch.snapshot?.set(.hatch, 30, "switch-mod\0{\"v\":\"rep\"}")
    hatchFace(sSearch, 30)
    expect(
      ["A:end:search-label:30", "fieldFace:30"],
      "clearing during replacement endHatch cancels B and restores search editor once"
    )
    check(
      searchField.accessibilityLabel == "Search Items"
        && searchField.accessibilityIdentifier == "search-field"
        && searchField.isEnabled && searchField.placeholder == "field-30",
      "cancelled replacement must leave editable search editor enabled and restored"
    )

    // Rebinding to B during outgoing clear's endHatch skips search restoration and keeps B's label.
    sSearch.snapshot?.set(.hatch, 30, "search-label\0{\"v\":\"a\"}")
    hatchFace(sSearch, 30)
    expect(["A:update:search-label:30:1"], "rebind search field before replacement clear")
    searchRebindOnEndTarget = (sSearch, 30)
    sSearch.snapshot?.set(.hatch, 30, nil)
    hatchFace(sSearch, 30)
    expect(
      ["A:end:search-label:30", "B:update:switch-mod:30"],
      "replacement provider bound during endHatch must skip search restoration"
    )
    check(
      searchField.accessibilityLabel == "provider-B-label",
      "search restoration must not overwrite replacement provider label"
    )
    sSearch.dispose()
    let searchTeardown = takeEvents()
    check(
      searchTeardown.first == "B:end:switch-mod:30"
        && Array(searchTeardown.dropFirst()).sorted() == ["A:destroy", "B:destroy"],
      "search session teardown: \(searchTeardown)"
    )

    // 5. Placement ordering: retirement superseding, inner batch superseding, nested placement inside body()
    // (including under a transform), and provider switch before outer flush.
    s1.snapshot?.set(.hatch, 3, "retire-supersedes\0{\"v\":\"a\"}")
    hatchFace(s1, 3)
    expect(["A:update:retire-supersedes:3:1"], "mount v3 for retirement superseding test")
    let r80 = CGRect(x: 0, y: 0, width: 80, height: 40)
    let r120 = CGRect(x: 0, y: 0, width: 120, height: 40)
    let r160 = CGRect(x: 0, y: 0, width: 160, height: 40)
    retireSupersedesFrameTarget = (s1, v1)
    withHatchApply(s1) {
      retireHatch(s1, v3)
      withHatchFrame(s1, 1, v1, r80) { s1.frameView(v1, r80) }
    }
    withHatchFrame(s1, 1, v1, r160) { s1.frameView(v1, r160) }
    expect(
      [
        "A:end:retire-supersedes:3",
        "A:frame:marker:1:120->120",
        "A:frame:marker:1:120->160",
      ],
      "retirement callback placing v1 at 120 must supersede outer batch's 80"
    )

    // Nested placement inside withHatchFrame body() (under a transform): outer 80 must not overwrite inner 120.
    v1.transform = CGAffineTransform(rotationAngle: .pi / 4)
    withHatchApply(s1) {
      withHatchFrame(s1, 1, v1, r80) {
        s1.frameView(v1, r80)
        withHatchFrame(s1, 1, v1, r120) { s1.frameView(v1, r120) }
      }
    }
    withHatchFrame(s1, 1, v1, r160) { s1.frameView(v1, r160) }
    expect(
      [
        "A:frame:marker:1:160->120",
        "A:frame:marker:1:120->160",
      ],
      "nested placement inside body() must win and yield 120->160 under transform"
    )
    check(
      Int(v1.bounds.width) == 160 && v1.transform != .identity, "transformed frame keeps 160 bounds"
    )
    v1.transform = .identity

    // Inner batch placing v1 at 120 supersedes outer batch's earlier 80.
    withHatchApply(s1) {
      withHatchFrame(s1, 1, v1, r80) { s1.frameView(v1, r80) }
      withHatchApply(s1) {
        withHatchFrame(s1, 1, v1, r120) { s1.frameView(v1, r120) }
      }
    }
    withHatchFrame(s1, 1, v1, r160) { s1.frameView(v1, r160) }
    expect(
      [
        "A:frame:marker:1:160->120",
        "A:frame:marker:1:120->160",
      ],
      "inner batch placement 120 must supersede outer batch's stale 80"
    )

    // Outer 80, flushed inner 120, then provider switch before outer flush: stale 80 must not reach B.
    sameNameUsesAlternate = false
    s1.snapshot?.set(.hatch, 1, "switch-mod\0{\"v\":\"a\"}")
    hatchFace(s1, 1)
    expect(
      ["A:end:marker:1", "A:update:switch-mod:1:1"],
      "bind switch-mod A before provider-switch batch test")
    withHatchApply(s1) {
      withHatchFrame(s1, 1, v1, r80) { s1.frameView(v1, r80) }
      withHatchApply(s1) {
        withHatchFrame(s1, 1, v1, r120) { s1.frameView(v1, r120) }
      }
      sameNameUsesAlternate = true
      withHatchApply(s1) {
        hatchFace(s1, 1)
      }
    }
    withHatchFrame(s1, 1, v1, r160) { s1.frameView(v1, r160) }
    expect(
      [
        "A:frame:switch-mod:1:0->120",
        "A:end:switch-mod:1",
        "B:update:switch-mod:1",
        "B:frame:switch-mod:1:0->160",
      ],
      "provider switch before outer flush must block stale outer 80 from reaching B"
    )

    // Binding switch trace A: during A's updateHatch, place view at 80 then switch to B before returning.
    sameNameUsesAlternate = false
    s1.snapshot?.set(.hatch, 1, "update-frame-then-switch\0{\"v\":\"a\"}")
    updateFrameThenSwitchTarget = (s1, 1, v1)
    hatchFace(s1, 1)
    expect(
      [
        "B:end:switch-mod:1",
        "A:update:update-frame-then-switch:1:1",
        "A:end:update-frame-then-switch:1",
        "B:update:switch-mod:1",
      ],
      "frame queued during A's updateHatch must not reach replacement B"
    )
    withHatchFrame(s1, 1, v1, r160) { s1.frameView(v1, r160) }
    expect(
      ["B:frame:switch-mod:1:0->160"], "B's first real placement starts from zero previous rect")

    // Binding switch trace A2: during A's updateHatch, nested apply switches to B and places 120.
    sameNameUsesAlternate = false
    s1.snapshot?.set(.hatch, 1, "nested-apply-switch\0{\"v\":\"a\"}")
    nestedApplySwitchTarget = (s1, 1, v1)
    hatchFace(s1, 1)
    expect(
      [
        "B:end:switch-mod:1",
        "A:update:nested-apply-switch:1:1",
        "A:end:nested-apply-switch:1",
        "B:update:switch-mod:1",
        "B:frame:switch-mod:1:0->120",
      ],
      "nested apply switching to B and placing 120 must deliver B's first placement"
    )
    withHatchFrame(s1, 1, v1, r160) { s1.frameView(v1, r160) }
    expect(["B:frame:switch-mod:1:120->160"], "B's next placement sees previous width 120")

    // Two-view trace: X's direct frameHatch runs a nested batch switching Y's word and placing Y at 120.
    // X's callback must exit before Y's callbacks enter (strict cross-view serialization).
    s1.snapshot?.set(.hatch, 1, "x-frame-switch-y\0{\"v\":\"a\"}")
    s1.snapshot?.set(.hatch, 3, "marker\0{\"v\":\"a\"}")
    hatchFace(s1, 1)
    hatchFace(s1, 3)
    expect(
      ["B:end:switch-mod:1", "A:update:x-frame-switch-y:1:1", "A:update:marker:3:1"],
      "mount X and Y")
    xFrameSwitchYTarget = (s1, 3, v3)
    withHatchFrame(s1, 1, v1, r80) { s1.frameView(v1, r80) }
    expect(
      [
        "A:frame:x-frame-switch-y:1:0->80", "A:frame-exit:x-frame-switch-y:1",
        "A:end:marker:3", "A:update:winner:3:2", "A:frame:winner:3:0->120",
      ], "X's callback must exit before Y's callbacks enter and Y must receive its 120 placement")
    withHatchFrame(s1, 3, v3, r160) { s1.frameView(v3, r160) }
    expect(["A:frame:winner:3:120->160"], "Y's next placement reports previous width 120")
    s1.snapshot?.set(.hatch, 3, nil)
    hatchFace(s1, 3)
    expect(["A:end:winner:3"], "clear Y after two-view check")

    // Binding switch trace B: two placements (80 then 120) in one batch; A's frameHatch switches to B.
    sameNameUsesAlternate = false
    s1.snapshot?.set(.hatch, 1, "frame-switch\0{\"v\":\"a\"}")
    hatchFace(s1, 1)
    expect(["A:end:x-frame-switch-y:1", "A:update:frame-switch:1:1"], "mount frame-switch on A")
    frameSwitchTarget = (s1, 1)
    withHatchApply(s1) {
      withHatchFrame(s1, 1, v1, r80) { s1.frameView(v1, r80) }
      withHatchFrame(s1, 1, v1, r120) { s1.frameView(v1, r120) }
    }
    expect(
      [
        "A:frame:frame-switch:1:0->120",
        "A:end:frame-switch:1",
        "B:update:switch-mod:1",
      ],
      "double placement in one batch must keep one slot and never replay 120 to replacement B"
    )
    withHatchFrame(s1, 1, v1, r160) { s1.frameView(v1, r160) }
    expect(["B:frame:switch-mod:1:0->160"], "B receives 0->160 after double-batch switch")

    runTabBarAccessoryProbes()

    // Throwing inner batch discards its face and frame while parent batch still flushes cleanly.
    withHatchApply(s1) {
      s1.snapshot?.set(.hatch, 1, "marker\0{\"v\":\"ok\"}")
      hatchFace(s1, 1)
      _ = try? withHatchApply(s1) {
        s1.snapshot?.set(.hatch, 3, "marker\0{\"v\":\"aborted\"}")
        hatchFace(s1, 3)
        withHatchFrame(s1, 3, v3, r120) { s1.frameView(v3, r120) }
        throw ProbeAbort.fail
      }
    }
    expect(
      ["B:end:switch-mod:1", "A:update:marker:1:2"],
      "throwing inner batch dropped while parent flushes")

    // Unrelated view churn must not retain temporary slots after apply returns.
    weak var weakUnrelated: UIView?
    autoreleasepool {
      let temp = UIView()
      weakUnrelated = temp
      s1.views[999] = temp
      withHatchApply(s1) {
        hatchFace(s1, 999)
        withHatchFrame(s1, 999, temp, r80) { s1.frameView(temp, r80) }
      }
      s1.views.removeValue(forKey: 999)
    }
    check(weakUnrelated == nil, "unrelated view churn must prune temporary slot on return")

    // 6. Batched update triggering newer placement (120) supersedes stale batch frame (80),
    // plus armed self-retire, nested frame from frameHatch, and malformed/unknown payloads on active binding.
    batchedNestedFrameTarget = (s1, v1)
    withHatchApply(s1) {
      s1.snapshot?.set(.hatch, 1, "batch-nested-frame\0{\"v\":\"a\"}")
      hatchFace(s1, 1)
      withHatchFrame(s1, 1, v1, r80) { s1.frameView(v1, r80) }
    }
    withHatchFrame(s1, 1, v1, r160) { s1.frameView(v1, r160) }
    expect(
      [
        "A:end:marker:1",
        "A:update:batch-nested-frame:1:1",
        "A:frame:batch-nested-frame:1:0->120",
        "A:frame:batch-nested-frame:1:120->160",
      ],
      "batched update placing 120 supersedes outer batch's 80"
    )

    // Armed nested-frame inside frameHatch.
    s1.snapshot?.set(.hatch, 1, "nested-frame\0{\"v\":\"a\"}")
    hatchFace(s1, 1)
    expect(["A:end:batch-nested-frame:1", "A:update:nested-frame:1:1"], "bind nested-frame")
    nestedFrameTarget = (s1, v1)
    withHatchFrame(s1, 1, v1, r80) { s1.frameView(v1, r80) }
    expect(
      ["A:frame:nested-frame:1:0->80", "A:frame:nested-frame:1:80->120"],
      "nested frame triggered from frameHatch advances previous from 80 to 120"
    )

    // Armed self-retire inside updateHatch: late frame suppressed, clean rebind afterward.
    selfRetireTarget = (s1, v1)
    s1.snapshot?.set(.hatch, 1, "self-retire\0{\"v\":\"a\"}")
    hatchFace(s1, 1)
    withHatchFrame(s1, 1, v1, r160) { s1.frameView(v1, r160) }
    expect(
      ["A:end:nested-frame:1", "A:update:self-retire:1:1", "A:end:self-retire:1"],
      "self-retire ends binding and suppresses late frame"
    )
    s1.snapshot?.set(.hatch, 1, "marker\0{\"v\":\"rebound\"}")
    hatchFace(s1, 1)
    expect(["A:update:marker:1:7"], "clean rebind after self-retire")

    // Invalid payloads on an active binding: missing separator, empty word, unknown word, malformed JSON.
    for bad in [
      "noseparator", "\0{\"v\":\"a\"}", "unknown-hatch\0{\"v\":\"a\"}", "marker\0{bad-json",
    ] {
      s1.snapshot?.set(.hatch, 1, bad)
      hatchFace(s1, 1)
      expect(["A:end:marker:1"], "invalid payload clears active binding: \(bad)")
      s1.snapshot?.set(.hatch, 1, "marker\0{\"v\":\"a\"}")
      hatchFace(s1, 1)
      expect(["A:update:marker:1:1"], "rebind after invalid payload")
    }

    // 7. Armed reentrant triggers: switch-mod, reenter->winner, nested-refresh, reparented scope, global refresh.
    sameNameUsesAlternate = false
    s1.snapshot?.set(.hatch, 1, "switch-mod\0{\"v\":\"a\"}")
    hatchFace(s1, 1)
    expect(["A:end:marker:1", "A:update:switch-mod:1:1"], "bind switch-mod on A")
    sameNameUsesAlternate = true
    hatchFace(s1, 1)
    expect(["A:end:switch-mod:1", "B:update:switch-mod:1"], "same-name module switch A -> B")

    s1.snapshot?.set(.hatch, 1, "reenter\0{\"v\":\"a\"}")
    hatchFace(s1, 1)
    expect(["B:end:switch-mod:1", "A:update:reenter:1:1"], "bind reenter")
    reentrantTarget = (s1, 1)
    s1.snapshot?.set(.hatch, 1, "marker\0{\"v\":\"stale\"}")
    hatchFace(s1, 1)
    expect(["A:end:reenter:1", "A:update:winner:1:2"], "reentrant winner beats stale outer update")

    nestedRefreshTarget = s1
    s1.snapshot?.set(.hatch, 1, "nested-refresh\0{\"v\":\"a\"}")
    hatchFace(s1, 1)
    expect(
      ["A:end:winner:1", "A:update:nested-refresh:1:1", "A:update:nested-refresh:1:1"],
      "nested refresh during updateHatch drains once after unwinding"
    )

    s1.snapshot?.set(.hatch, 3, "marker\0{\"v\":\"sib\"}")
    hatchFace(s1, 3)
    expect(["A:update:marker:3:3"], "remount sibling v3")
    s1.snapshot?.subtrees[200] = [200, 1]
    withHatchApply(s1) {
      refreshScopedHatches(s1, [200])
      expect([], "reparented colour scope batched")
    }
    expect(["A:update:nested-refresh:1:1"], "reparented scope refreshes v1 once and skips v3")

    withHatchApply(s1) {
      scheduleHatchAppearanceRefresh(s1)
      flushHatchAppearanceRefresh(s1)
      expect([], "global refresh batched during open apply")
    }
    check(
      takeEvents().sorted() == ["A:update:marker:3:3", "A:update:nested-refresh:1:1"],
      "global refresh flushed")

    runAppearanceAndRouteTraitProbes()

    // 8. Recursive dispose from endHatch, deferred dispose from updateHatch, and open-batch disposal
    // of a removed leaf held only by the open batch's retirement queue.
    let sRec = SessionView()
    sRec.hasMockNativeContainer = true
    mountOwnedSiblings(on: sRec, hatch: "recursive-dispose")
    expect(
      ["A:update:recursive-dispose:11:1", "A:update:recursive-dispose:12:1"],
      "mount owned siblings on sRec")
    recursiveDisposeOnEndHost = sRec
    sRec.dispose()
    let recEvents = takeEvents()
    let expectedRecMultiset = [
      "A:destroy", "A:end:recursive-dispose:11", "A:end:recursive-dispose:12",
      "container:destroy",
    ]
    let recFiltered = recEvents.filter {
      !$0.hasPrefix("A:end-enter:") && !$0.hasPrefix("A:end-exit:")
    }
    check(
      recFiltered.sorted() == expectedRecMultiset,
      "exact multiset on recursive dispose: \(recEvents)")
    check(
      recEvents.filter { $0.hasPrefix("A:end-enter:") }.count == 1
        && recEvents.filter { $0.hasPrefix("A:end-exit:") }.count == 1,
      "single recursive end re-entry: \(recEvents)"
    )
    let destroyPos = recEvents.firstIndex(of: "A:destroy")!
    let end11 = recEvents.firstIndex(of: "A:end:recursive-dispose:11")!
    let end12 = recEvents.firstIndex(of: "A:end:recursive-dispose:12")!
    let exitPos = recEvents.firstIndex(where: { $0.hasPrefix("A:end-exit:") })!
    let containerPos = recEvents.firstIndex(of: "container:destroy")!
    check(
      end11 < destroyPos && end12 < destroyPos && exitPos < destroyPos && containerPos < destroyPos,
      "both ends, recursive exit, and container destroy must precede destroy: \(recEvents)")

    let sDef = SessionView()
    let sDefPtr = UnsafeMutableRawPointer(bitPattern: 0x3003)!
    sDef.session = sDefPtr
    mountOwnedSiblings(on: sDef, hatch: "dispose-in-update")
    expect(
      ["A:update:dispose-in-update:11:1", "A:update:dispose-in-update:12:1"],
      "mount owned siblings on sDef")
    disposeDuringCallbackHost = sDef
    beginHatchBorrow(sDef)
    scheduleHatchAppearanceRefresh(sDef)
    flushHatchAppearanceRefresh(sDef)
    let defEvents = takeEvents()
    check(sDef.session == nil, "session cleared during observer borrow")
    check(
      !defEvents.contains(where: { $0.hasPrefix("free:") }), "no free during borrow: \(defEvents)")
    let expectedDefMultiset = [
      "A:destroy", "A:end:dispose-in-update:11", "A:end:dispose-in-update:12",
      "A:enter:dispose-in-update", "A:exit:dispose-in-update", "A:update:dispose-in-update:11:1",
    ]
    let expectedDefAlt = [
      "A:destroy", "A:end:dispose-in-update:11", "A:end:dispose-in-update:12",
      "A:enter:dispose-in-update", "A:exit:dispose-in-update", "A:update:dispose-in-update:12:1",
    ]
    check(
      defEvents.sorted() == expectedDefMultiset || defEvents.sorted() == expectedDefAlt,
      "exact multiset on deferred update dispose: \(defEvents)"
    )
    let defExit = defEvents.firstIndex(of: "A:exit:dispose-in-update")!
    let defEnd11 = defEvents.firstIndex(of: "A:end:dispose-in-update:11")!
    let defEnd12 = defEvents.firstIndex(of: "A:end:dispose-in-update:12")!
    let defDestroy = defEvents.firstIndex(of: "A:destroy")!
    check(
      defExit < defEnd11 && defExit < defEnd12 && defEnd11 < defDestroy && defEnd12 < defDestroy,
      "exit -> both ends -> destroy: \(defEvents)")
    endHatchBorrow(sDef)
    expect(["free:\(UInt(bitPattern: sDefPtr))"], "observer borrow frees deferred session once")

    // Open-batch disposal: leaf removed from views and superview, held only by its live slot and open batch.
    let sBatchDisp = SessionView()
    weak var weakRetiredLeaf: UIView?
    withHatchApply(sBatchDisp) {
      autoreleasepool {
        let leaf = UIView()
        leaf.tag = 41
        weakRetiredLeaf = leaf
        sBatchDisp.addSubview(leaf)
        sBatchDisp.views[41] = leaf
        sBatchDisp.snapshot?.set(.hatch, 41, "marker\0{\"v\":\"a\"}")
        withHatchApply(sBatchDisp) { hatchFace(sBatchDisp, 41) }
        expect(["A:update:marker:41:1"], "mount leaf before open-batch removal")
        sBatchDisp.views.removeValue(forKey: 41)
        leaf.removeFromSuperview()
        retireHatch(sBatchDisp, leaf)
      }
      check(
        weakRetiredLeaf != nil, "open batch retirement must keep removed leaf alive until dispose")
      sBatchDisp.dispose()
      expect([], "open-batch dispose defers endHatch and destroy until apply unwinds")
    }
    expect(
      ["A:end:marker:41", "A:destroy"],
      "open-batch dispose must deliver endHatch for retired leaf before destroy on unwind"
    )
    check(weakRetiredLeaf == nil, "retired leaf must deallocate after teardown completes")

    // 9. Deterministic abandoned-initializer checks using synchronous weak frame-callback sentinels.
    runAbandonedInitProbes(only: nil)
    runEdgeCaseProbes()

    // 10. Clean final teardown with exact multiset verification on s2 and multi-provider s1.
    s2.dispose()
    expect(
      [
        "free:\(UInt(bitPattern: UnsafeMutableRawPointer(bitPattern: 0x2002)!))", "A:end:marker:2",
        "A:destroy",
      ],
      "s2 clean teardown"
    )
    s1.dispose()
    let s1Events = takeEvents()
    let s1Expected = [
      "A:destroy", "A:end:marker:3", "A:end:nested-refresh:1", "B:destroy",
      "free:\(UInt(bitPattern: UnsafeMutableRawPointer(bitPattern: 0x1001)!))",
    ]
    check(s1Events.sorted() == s1Expected, "exact s1 final teardown multiset: \(s1Events)")
    let s1End1 = s1Events.firstIndex(of: "A:end:nested-refresh:1")!
    let s1End3 = s1Events.firstIndex(of: "A:end:marker:3")!
    let s1DestroyA = s1Events.firstIndex(of: "A:destroy")!
    let s1DestroyB = s1Events.firstIndex(of: "B:destroy")!
    check(
      s1End1 < s1DestroyA && s1End3 < s1DestroyA && s1End1 < s1DestroyB && s1End3 < s1DestroyB,
      "all s1 endHatch calls must precede module destroy: \(s1Events)"
    )
    retainedTickets.removeAll()
    retainedContexts.removeAll()
    exit(0)
  }
}
