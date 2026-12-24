import Foundation
import QuartzCore
import UIKit

enum SceneTier: UInt32 {
  case nothing = 0
  case layer = 1
  case view = 2
}
enum SceneTable: UInt32 {
  case node = 0
  case paint = 4
  case text = 5
  case entry = 6
  case label = 7
  case authored = 8
  case scrollextent = 9
  case material = 10
  case effect = 11
  case slop = 12
  case textcolour = 13
  case imagesource = 14
  case imagestyle = 15
  case hatch = 16
  case textstyle = 17
}
enum SceneKind: UInt32 {
  case box = 0
  case text = 1
  case button = 2
  case field = 3
  case image = 4
  case progress = 5
  case `switch` = 6
  case nativeview = 7
  case video = 8
  case canvas = 9
  case file = 10
  case date = 11
  case time = 12
  case select = 13
}
enum SceneRole: UInt32 {
  case none = 0
  case text = 1
  case list = 2
  case listitem = 3
  func traits(for _: UInt32?) -> UIAccessibilityTraits { [] }
}
enum SceneFlag {
  static let pressable: UInt32 = 1 << 0
  static let disabled: UInt32 = 1 << 1
  static let editable: UInt32 = 1 << 2
  static let scrolls: UInt32 = 1 << 3
  static let fieldMultiline: UInt32 = 1 << 4
  static let authoredInert: UInt32 = 1 << 5
  static let layoutRtl: UInt32 = 1 << 6
  static let stickyTopHeader: UInt32 = 1 << 30
}

struct ExactSceneEntry { var node: UInt32 = 0 }
struct ExactSceneHeader {
  var revision: UInt64 = 1
  var whole: UInt32 = 1
  var roots: UInt32 = 1
  var tables: UInt64 = 0
}
struct ExactSceneNode {
  var node: UInt32
  var generation: UInt32 = 1
  var tier: SceneTier = .view
  var kind: UInt32 = SceneKind.box.rawValue
  var flags: UInt32 = 0
  var children_offset: UInt32 = 0
  var children_count: UInt32 = 0
  var x: Float = 0
  var y: Float = 0
  var width: Float = 0
  var height: Float = 0
  var frame: CGRect {
    CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(width), height: CGFloat(height))
  }
}
struct ExactSceneRemoval {
  var table: UInt32
  var key: UInt64
}
struct ExactSceneScrollExtent {
  var node: UInt32
  var width: Float
  var height: Float
  var keyboard_dismissal: UInt32 = 0
}
struct ExactSceneText { var node: UInt32 }
struct ExactScenePaint { var node: UInt32 = 0 }
struct ExactSceneMaterial {
  var node: UInt32
  var material: UInt32 = 0
  var group: UInt32 = 0
  var interactive: UInt32 = 0
  var tinted: UInt32 = 0
  var tint_light: UInt32 = 0
  var tint_dark: UInt32 = 0
  var group_spacing: Float = 0
  var blur_radius: Float = 0
}
struct ExactSceneEffect {
  var node: UInt32
  var opacity: Float = 1
  var interactive: UInt32 = 1
  var disabled_styled: UInt32 = 0
}
struct ExactSceneSlop {
  var top: Float = 0
  var right: Float = 0
  var bottom: Float = 0
  var left: Float = 0
}
struct ExactSceneTextColour {
  var light: UInt32
  var dark: UInt32
}
struct ExactSceneTextStyle {
  var weight: UInt32 = 0
  var alignment: UInt32 = 0
}
struct ExactSceneImageSource {
  var node: UInt32
  var kind: UInt32 = 2
}
struct ExactSceneImageStyle {
  var node: UInt32 = 0
  var fit: UInt32 = 0
  var extend: UInt32 = 0
  var tint: UInt32 = 0
  var light: UInt32 = 0
  var dark: UInt32 = 0
  var symbol_ink: UInt32 = 0
  var symbol_rendering: UInt32 = 0
  var palette_count: UInt32 = 0
  var palette_1_light: UInt32 = 0
  var palette_1_dark: UInt32 = 0
  var palette_1_role: UInt32 = 0
  var palette_2_light: UInt32 = 0
  var palette_2_dark: UInt32 = 0
  var palette_2_role: UInt32 = 0
  var palette_3_light: UInt32 = 0
  var palette_3_dark: UInt32 = 0
  var palette_3_role: UInt32 = 0
}

typealias SceneButtonBase = UIButton
typealias SceneControl = UIControl
typealias PlatformControl = SceneButton
final class SceneBox: UIView { weak var host: SessionView? }
final class PlatformBox: UIView {}
class PlainTypographyLabel: UILabel {}
final class PlatformLabel: PlainTypographyLabel {}
final class GlyphLabel: PlainTypographyLabel {}
final class PlatformScroll: UIScrollView {}
final class SceneScroll: UIScrollView { weak var host: SessionView? }
final class SceneProgressView: UIProgressView {}
final class SceneActivityIndicator: UIActivityIndicatorView {}
final class SceneImageView: UIImageView { func cancelImage() {} }
typealias RowRecyclePlan = [(old: UInt32, new: UInt32)]
typealias RecycledViews = [(new: UInt32, view: UIView?, layer: CALayer?)]

func textAlignment(_ raw: UInt32) -> NSTextAlignment {
  switch raw {
  case 1: return .center
  case 2: return .right
  default: return .left
  }
}

func suppressLayerActions(_ layer: CALayer) {}
func exact_snapshot_row(
  _ raw: UnsafeMutableRawPointer?, _ table: UInt32, _ key: UInt64
) -> UnsafeRawPointer? { nil }
func exact_snapshot_text(
  _ raw: UnsafeMutableRawPointer?, _ id: UInt32, _ len: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  len.pointee = 0
  return nil
}
func stringBytes(_ body: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var count = 0
  guard let ptr = body(&count), count > 0 else { return "" }
  return String(decoding: UnsafeBufferPointer(start: ptr, count: count), as: UTF8.self)
}

typealias Revision = SceneRevision
final class SceneRevision {
  var header = ExactSceneHeader()
  var nodes: [ExactSceneNode] = []
  var children: [UInt32] = []
  var entries: [ExactSceneEntry] = []
  var labels: [UInt32: String] = [:]
  var presented: [UInt32] = []
  var glyphNodes: [UInt32] = []
  var removals: [ExactSceneRemoval] = []
  var texts: [ExactSceneText] = []
  var scroll_extents: [ExactSceneScrollExtent] = []
  var paints: [ExactScenePaint] = []
}

final class Snapshot {
  private var sideText: [UInt64: UnsafeMutableBufferPointer<UInt8>] = [:]
  var header = ExactSceneHeader()
  var entries: [ExactSceneEntry] = []
  var all: [UInt32] = []
  var order: [UInt32] { all }
  var labels: [UInt32: String] = [:]
  var textMap: [UInt32: String] = [:]
  var nodes: [UInt32: ExactSceneNode] = [:]
  var kids: [UInt32: [UInt32]] = [:]
  var parents: [UInt32: Int64] = [:]
  var materials: [UInt32: ExactSceneMaterial] = [:]
  var faces: [UInt32: ButtonFaceOverride] = [:]
  var effects: [UInt32: ExactSceneEffect] = [:]
  var textStyles: [UInt32: ExactSceneTextStyle] = [:]
  var imageSources: [UInt32: ExactSceneImageSource] = [:]
  var symbolNames: [UInt32: String] = [:]
  var imageStyles: [UInt32: ExactSceneImageStyle] = [:]
  var raw: UnsafeMutableRawPointer { Unmanaged.passUnretained(self).toOpaque() }

  deinit {
    for buf in sideText.values { buf.deallocate() }
  }

  func setHatch(_ id: UInt32, _ value: String?) {
    let key = UInt64(id)
    if let old = sideText.removeValue(forKey: key) { old.deallocate() }
    guard let value else { return }
    let bytes = Array(value.utf8)
    guard !bytes.isEmpty else { return }
    let buf = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: bytes.count)
    _ = buf.initialize(from: bytes)
    sideText[key] = buf
  }

  func lookupSideText(
    table: UInt32, key: UInt64, count: UnsafeMutablePointer<Int>
  ) -> UnsafePointer<UInt8>? {
    guard table == SceneTable.hatch.rawValue, let buf = sideText[key], !buf.isEmpty else {
      count.pointee = 0
      return nil
    }
    count.pointee = buf.count
    return UnsafePointer(buf.baseAddress)
  }

  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func node(_ id: Int64) -> ExactSceneNode? { id >= 0 ? nodes[UInt32(id)] : nil }
  func children(_ id: UInt32) -> [UInt32] { kids[id] ?? [] }
  func parent(_ id: UInt32) -> Int64 { parents[id] ?? -1 }
  func parent(_ id: Int64) -> Int64 { id >= 0 ? (parents[UInt32(id)] ?? -1) : -1 }
  func text(_ id: UInt32) -> String { textMap[id] ?? "" }
  func name(_ id: UInt32) -> String { labels[id] ?? text(id) }
  func scrollExtent(_ id: UInt32, inset: CGFloat) -> CGSize { nodes[id]?.frame.size ?? .zero }
  func font(_ id: UInt32) -> Float? { nil }
  func role(_ id: UInt32) -> SceneRole {
    nodes[id]?.kind == SceneKind.text.rawValue ? .text : .none
  }
  func place(_ id: UInt32) -> Int? { all.firstIndex(of: id) }
  func pixelRect(_ box: CGRect, in parent: Int64) -> CGRect { box }
  func inert(_ id: UInt32) -> Bool { false }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { true }
  func buttonCaption(_ ids: [UInt32]) -> (first: UInt32?, title: String) {
    for id in ids.dropFirst() where nodes[id]?.kind == SceneKind.text.rawValue {
      return (id, text(id))
    }
    return (nil, "")
  }
  func buttonTitleInk(_ caption: UInt32?, button: UInt32) -> ExactSceneTextColour? { nil }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .material: return materials[id] as? T
    case .effect: return effects[id] as? T
    case .textstyle: return textStyles[id] as? T
    case .imagesource: return imageSources[id] as? T
    case .imagestyle: return imageStyles[id] as? T
    default: return nil
    }
  }
  func subtree(_ roots: [UInt32]) -> [UInt32] {
    var out: [UInt32] = []
    var stack = Array(roots.reversed())
    while let id = stack.popLast() {
      out.append(id)
      stack.append(contentsOf: children(id).reversed())
    }
    return out
  }
  func apply(_ rev: SceneRevision) throws {
    header = rev.header
    if rev.header.whole != 0 {
      nodes.removeAll()
      kids.removeAll()
      parents.removeAll()
    }
    for n in rev.nodes {
      nodes[n.node] = n
      let offset = Int(n.children_offset)
      let ch = Array(rev.children[offset..<(offset + Int(n.children_count))])
      kids[n.node] = ch
      for c in ch { parents[c] = Int64(n.node) }
    }
    for r in rev.children.prefix(Int(rev.header.roots)) { parents[r] = -1 }
    all = subtree(Array(rev.children.prefix(Int(rev.header.roots))))
  }
  func updateGrid(_ rev: SceneRevision, _ scale: CGFloat, _ geometry: inout [UInt32]) {}
}

@_cdecl("exact_fold_side_text")
func exactFoldSideText(
  _ raw: UnsafeRawPointer?, _ table: UInt32, _ key: UInt64, _ count: UnsafeMutablePointer<Int>?
) -> UnsafePointer<UInt8>? {
  guard let raw, let count else { return nil }
  let snap = Unmanaged<Snapshot>.fromOpaque(raw).takeUnretainedValue()
  return snap.lookupSideText(table: table, key: key, count: count)
}

@MainActor func nativeSearchField(_ view: UIView?) -> Bool { false }
@MainActor func applySearchGate(_ view: UIView, _ scene: Snapshot, _ node: ExactSceneNode) {}
@MainActor func prepareHeaderSearch(
  _ host: SessionView, _ scene: Snapshot, _ revision: SceneRevision, _ changed: Bool,
  _ touched: inout Set<UInt32>, _ gates: inout Set<UInt32>, _ geometry: inout [UInt32]
) {}
@MainActor func prepareRowRasterApply(
  _ host: SessionView, _ scene: Snapshot, _ touched: inout Set<UInt32>, _ gates: inout Set<UInt32>,
  _ geometry: inout [UInt32], _ replaced: inout [UInt32], _ reordered: inout [UInt32],
  _ movedChildren: inout [UInt32], _ removed: [UInt32]
) {}
@MainActor func vectorAccessibilitySeed(_ view: UIView) {}
func appliedScrollMarginWidth(_: SessionView, _: UInt32) -> CGFloat { 0 }
func hasRefreshControl(_: SessionView, _: UIScrollView) -> Bool { false }
@MainActor func applyScrollIndicators(_ view: UIView, _ node: ExactSceneNode) {}
@MainActor func applyTextAreaGate(
  _ host: SessionView, _ view: UIView, enabled: Bool, node: ExactSceneNode
) {}
@MainActor func applyTextSelection(
  _ host: SessionView, _ id: UInt32, _ view: UIView, _ enabled: Bool
) {}
@MainActor func refreshFitDetents(
  _ host: SessionView, _ frames: Set<UInt32>, _ touched: Set<UInt32>
) {}
@MainActor func addVectorTouched(_ touched: inout Set<UInt32>, _ rev: Revision, _ snap: Snapshot) {}
@MainActor func addGlyphTextTouched(_ touched: inout Set<UInt32>, _ rev: Revision) {}
@MainActor func bindSpringLink(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func bindDragLink(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func bindLinkMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func bindButtonMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {}
@MainActor func detachGestureBridge(_ id: UInt32) {}
@MainActor func openKeyboardMinY(in view: UIView) -> CGFloat? { nil }
@MainActor func resizingWindowOwner(_ host: SessionView) -> Bool { false }

extension FoldHost {
  static func divisions(of view: UIView) -> [(frame: CGRect, active: Bool)]? {
    (view as? SessionView)?.probeDivisions
  }
  static func hingeInteraction(_: @escaping (Bool) -> Void) -> UIInteraction? { nil }
  static func verticalBarEdgeRaw(of _: UIView) -> Int { 0 }
}

final class SessionView: UIView {
  var session: UnsafeMutableRawPointer?
  var snapshot: Snapshot?
  var acknowledgement: CFRunLoopObserver?
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  var pendingImageSizes: [UInt32: Int] = [:]
  var mountedRoots: [UInt32] = []
  var entryByNode: [UInt32: ExactSceneEntry] = [:]
  var failure: UIView?
  var orderIndex: [ObjectIdentifier: [ObjectIdentifier: Int]]?
  var orderKeeps: [ObjectIdentifier: Set<ObjectIdentifier>] = [:]
  var accessCustom: Set<UInt32> = []
  var containerAccess: Set<ObjectIdentifier> = []
  var bodyFont: UIFont?
  var probeDivisions: [(frame: CGRect, active: Bool)] = []
  var symbolResolves = 0
  var objectIDs: [UInt32] { Array(views.keys) }

  func scheduleViewportUpdate() {}
  func worked(_ kind: String, _ id: UInt32) {}
  func prepareRowRecycle(_ scene: Snapshot, _ rev: SceneRevision, _ removed: [UInt32])
    -> RowRecyclePlan
  { [] }
  func detachRecycledViews(_ plan: RowRecyclePlan) -> RecycledViews { [] }
  func recycledPairedChildren(_ plan: RowRecyclePlan, _ snapshot: Snapshot) -> Set<UInt32> { [] }
  func adoptRecycledViews(_ recycled: RecycledViews) {}
  func poolRemovedView(_ id: UInt32, _ view: UIView) -> Bool { false }
  func takePooledView(_ type: UIView.Type) -> UIView? { nil }
  func isNonInteractiveTextView(_ view: UIView) -> Bool { view is UILabel }
  func updateShortcutMenu(_: Revision, _: Bool, _: [UInt32], _: Bool, _: [UInt32]) {}
  func updateDocumentTitle(contextChanged: Bool, revision: SceneRevision) {}
  func mountOrder(_ ids: [UInt32]) -> [UInt32] { ids }
  func syncReorderScene() {}
  func canvasViewType() -> UIView.Type? { nil }
  func tier2TextViewType(_ id: UInt32) -> UIView.Type? { nil }
  func updateHover(_ view: UIView, _ node: ExactSceneNode) {}
  func style(_ id: UInt32) {}
  func needsTypographyDraw(_ id: UInt32) -> Bool { false }
  func viewShapeFlags() -> UInt32 { 0 }
  func placeLayer(_ layer: CALayer, below upper: CALayer, in parent: CALayer) {
    if layer.superlayer !== parent { parent.insertSublayer(layer, below: upper) }
  }
  func controlFace(_ id: UInt32) {
    buttonFace(id, symbolUpdate: buttonSymbolUpdate)
  }
  func buttonSymbolEntry(
    _ snapshot: Snapshot, _ ids: inout [UInt32]
  ) -> (UInt32, String, ExactSceneImageStyle?)? {
    for index in ids.indices.dropFirst() {
      let id = ids[index]
      guard (snapshot.row(id, .imagesource) as ExactSceneImageSource?)?.kind == 2 else { continue }
      ids.remove(at: index)
      return (id, snapshot.symbolNames[id] ?? "", snapshot.row(id, .imagestyle))
    }
    return nil
  }
  func styledButtonSymbolParts(_ source: String, _ style: ExactSceneImageStyle?) -> (
    UIImage, UIColor?
  )? {
    symbolResolves += 1
    return UIImage(systemName: source).map { ($0, nil) }
  }
  func platformFont(_ id: UInt32) -> UIFont {
    if id == 101 { return .systemFont(ofSize: 18) }
    return .preferredFont(forTextStyle: .body, compatibleWith: traitCollection)
  }
  func packedControlColour(_ light: UInt32, _ dark: UInt32) -> UIColor { .label }
  func clip(_ id: UInt32, _ view: UIView) {}
  func vectorFace(_ id: UInt32) {}
  func hrefFace(_ id: UInt32) {}
  func gestureFace(_ id: UInt32) {}
  func imageFace(_ id: UInt32) {}
  func worldFace(_ id: UInt32) {}
  func glyphTextFace(_ id: UInt32) {}
  func baseAccessibility(_ root: UInt32?, forAutomation: Bool) -> [Any] { [] }
  func headingFont(_ id: UInt32) -> UIFont? { nil }
  func clearDepartingLayers() {}
  func applyViewlessHint(_: ExactSceneNode, _: Snapshot) {}
  func applyControlHint(_ view: UIView, _ node: ExactSceneNode, _ scene: Snapshot) {}
  func retireAccess(_ id: UInt32) {}
  func presentAccess(_ view: UIView, _ id: UInt32, inert: Bool? = nil) {}
  func announceModal() {}
  func frameView(_ view: UIView, _ frame: CGRect) { view.frame = frame }
  func locateScrollInset(_ id: UInt32, under target: UIView) {}
  func refuse(_ message: String) {
    fputs("FAIL: hatch refused: \(message)\n", stderr)
    exit(2)
  }
  @objc func press(_ sender: UIControl) {}
}

@MainActor var hatchUpdates: [Int: Int] = [:]

final class ButtonHatchModule: ExactModule, ExactHatchProvider {
  func updateHatch(_ name: String, view: UIView, data: [String: String]) {
    hatchUpdates[view.tag, default: 0] += 1
    guard let button = view as? UIButton, var cfg = button.configuration else { return }
    if name == "plain-hatch" {
      cfg.baseForegroundColor = .systemPurple
    } else if name == "stacked-tile" {
      cfg.imagePlacement = .top
      cfg.imagePadding = 6
      cfg.titleAlignment = .center
      cfg.contentInsets = NSDirectionalEdgeInsets(top: 10, leading: 8, bottom: 10, trailing: 8)
    } else if name == "compact-pill" {
      cfg.buttonSize = .small
      cfg.imagePadding = 6
    }
    button.configuration = cfg
  }
}

func sceneButtonFace(_ s: Snapshot, _ id: UInt32) -> ButtonFaceOverride? {
  s.faces[id]
}

@MainActor func exactAppHatch(_ name: String) -> ExactModule.Type? {
  switch name {
  case "stacked-tile", "compact-pill", "plain-hatch": return ButtonHatchModule.self
  default: return nil
  }
}

@main
@MainActor
struct FoldButtonHatchProbeMain {
  static func main() {
    func fail(_ msg: String) -> Never {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
    func check(_ ok: Bool, _ msg: String) { if !ok { fail(msg) } }

    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 951, height: 669))
    window.isHidden = false
    let hostView = SessionView(frame: window.bounds)
    window.addSubview(hostView)
    window.layoutIfNeeded()
    let foldHost = FoldHost.ensure(on: hostView)
    let snap = Snapshot()
    hostView.snapshot = snap

    let rawSession = UnsafeMutableRawPointer(bitPattern: 0x1)!
    probe_set_sample_result(1)
    let hingeRect = CGRect(x: 455.5, y: 0, width: 40, height: 669)
    func sendFold(active: Bool) {
      hostView.probeDivisions = [(frame: hingeRect, active: active)]
      _ = foldHost.sendSample(
        session: rawSession, view: hostView, size: CGSize(width: 951, height: 669), font: 17,
        insets: ExactSafeAreaInsets(), changed: true)
    }
    func applyRevision(_ rev: SceneRevision) {
      withHatchApply(hostView) {
        _ = try! hostView.apply(rev)
      }
    }

    // Configure three hatched buttons:
    // 10: stacked plain-configured button (top icon + centered title)
    // 13: compact gray-configured button (leading icon + title)
    // 14: default plain-configured button (no ButtonFace row; text + textStyle + disabled_styled)
    snap.faces[10] = ButtonFaceOverride(style: 1)
    snap.imageSources[101] = ExactSceneImageSource(node: 101, kind: 2)
    snap.symbolNames[101] = "snowflake"
    snap.textMap[102] = "Defrost"
    snap.setHatch(10, "stacked-tile\0{}")

    snap.faces[13] = ButtonFaceOverride(style: 2)
    snap.imageSources[131] = ExactSceneImageSource(node: 131, kind: 2)
    snap.symbolNames[131] = "lock.fill"
    snap.textMap[132] = "Lock"
    snap.setHatch(13, "compact-pill\0{}")

    snap.textMap[142] = "Plain"
    snap.textStyles[142] = ExactSceneTextStyle(weight: 0, alignment: 1)
    snap.setHatch(14, "plain-hatch\0{}")

    // Frame 1 (flat): mount all three buttons.
    sendFold(active: false)
    let r1 = SceneRevision()
    r1.header = ExactSceneHeader(revision: 1, whole: 1, roots: 1)
    r1.children = [1, 2, 10, 13, 14, 101, 102, 131, 132, 142]
    r1.nodes = [
      ExactSceneNode(node: 1, children_offset: 1, children_count: 1, width: 951, height: 669),
      ExactSceneNode(node: 2, children_offset: 2, children_count: 3, width: 450, height: 669),
      ExactSceneNode(
        node: 10, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable,
        children_offset: 5, children_count: 2, x: 20, y: 40, width: 240, height: 76),
      ExactSceneNode(
        node: 13, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable,
        children_offset: 7, children_count: 2, x: 20, y: 140, width: 200, height: 44),
      ExactSceneNode(
        node: 14, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable,
        children_offset: 9, children_count: 1, x: 20, y: 200, width: 180, height: 44),
      ExactSceneNode(node: 101, tier: .nothing, kind: SceneKind.image.rawValue),
      ExactSceneNode(node: 102, tier: .nothing, kind: SceneKind.text.rawValue),
      ExactSceneNode(node: 131, tier: .nothing, kind: SceneKind.image.rawValue),
      ExactSceneNode(node: 132, tier: .nothing, kind: SceneKind.text.rawValue),
      ExactSceneNode(node: 142, tier: .nothing, kind: SceneKind.text.rawValue),
    ]
    applyRevision(r1)
    window.layoutIfNeeded()

    guard let btn10 = hostView.views[10] as? SceneButton,
      let btn13 = hostView.views[13] as? SceneButton,
      let btn14 = hostView.views[14] as? SceneButton
    else { fail("Frame 1 missing mounted buttons") }
    check(
      hatchUpdates[10] == 1 && hatchUpdates[13] == 1 && hatchUpdates[14] == 1,
      "initial hatch updates count wrong")
    check(hostView.symbolResolves == 2, "initial symbol resolve count wrong")
    check(
      btn10.configuration?.imagePlacement == .top && btn10.configuration?.title == "Defrost",
      "Frame 1 stacked button missed hatch or title")
    check(
      btn13.configuration?.buttonSize == .small && btn13.configuration?.title == "Lock",
      "Frame 1 compact button missed hatch or title")
    check(
      btn14.configuration?.baseForegroundColor == .systemPurple
        && btn14.configuration?.title == "Plain",
      "Frame 1 plain hatched button missed hatch customization")

    // Frame 2 (book fold): only button widths change; faces, symbols, and hatches are unchanged.
    func foldRev(_ revision: UInt64, w10: Float, w13: Float, w14: Float) -> SceneRevision {
      let rev = SceneRevision()
      rev.header = ExactSceneHeader(revision: revision, whole: 0, roots: 1)
      rev.children = [1, 101, 102, 131, 132, 142]
      rev.nodes = [
        ExactSceneNode(
          node: 10, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable,
          children_offset: 1, children_count: 2, x: 20, y: 40, width: w10, height: 76),
        ExactSceneNode(
          node: 13, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable,
          children_offset: 3, children_count: 2, x: 20, y: 140, width: w13, height: 44),
        ExactSceneNode(
          node: 14, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable,
          children_offset: 5, children_count: 1, x: 20, y: 200, width: w14, height: 44),
      ]
      return rev
    }

    if #available(iOS 27.1, *) {
      print("IOS_27_1_APIS_EXECUTED=true")
      let clock = FoldClock(hostView.layer)
      defer { clock.resume() }
      sendFold(active: true)
      applyRevision(foldRev(2, w10: 180, w13: 140, w14: 130))

      func checkStackedParts(_ button: CALayer) {
        guard let title = btn10.titleLabel?.layer.presentation(),
          let image = btn10.imageView?.layer.presentation()
        else { fail("missing stacked title/image presentation layers") }
        let center = button.bounds.midX
        check(
          abs(title.position.x - center) < 2 && abs(image.position.x - center) < 2,
          "stacked button title/image drifted mid-fold (center=\(center), title=\(title.position.x), image=\(image.position.x))"
        )
      }
      func checkCompactParts(_ button: CALayer) {
        guard let title = btn13.titleLabel?.layer.presentation(),
          let image = btn13.imageView?.layer.presentation()
        else { fail("missing compact title/image presentation layers") }
        let groupMidX = (image.frame.minX + title.frame.maxX) / 2
        check(
          abs(groupMidX - button.bounds.midX) < 3,
          "compact button content drifted mid-fold (center=\(button.bounds.midX), group=\(groupMidX))"
        )
      }

      check(
        hostView.symbolResolves == 2,
        "unchanged fold reloaded button symbols (resolves=\(hostView.symbolResolves))")
      check(
        hatchUpdates[10] == 1 && hatchUpdates[13] == 1,
        "unchanged fold re-ran hatch update (\(hatchUpdates))")
      check(
        hatchUpdates[14] == 1 && btn14.configuration?.baseForegroundColor == .systemPurple,
        "unchanged fold overwrote plain hatched button (\(hatchUpdates[14] ?? 0))")
      check(
        btn10.configuration?.imagePlacement == .top && btn13.configuration?.buttonSize == .small,
        "unchanged fold dropped hatch configuration")

      guard let midBtn10 = clock.intermediate(btn10.layer, above: 182, below: 232) else {
        fail("stacked button never displayed intermediate presentation width during fold")
      }
      let turn = midBtn10.bounds.width
      check(
        !(btn10.imageView?.layer.animationKeys() ?? []).isEmpty,
        "stacked button image snapped without animation during fold")
      checkStackedParts(midBtn10)
      guard let midBtn13 = btn13.layer.presentation() else {
        fail("missing mid-fold compact button presentation layer")
      }
      checkCompactParts(midBtn13)

      // Frame 3 (mid-flight reversal back to flat).
      sendFold(active: false)
      applyRevision(foldRev(3, w10: 240, w13: 200, w14: 180))
      check(
        hatchUpdates[10] == 1 && hatchUpdates[13] == 1 && hatchUpdates[14] == 1
          && hostView.symbolResolves == 2,
        "reversal fold triggered redundant face or hatch updates")
      var increased = false
      var settledWidth: CGFloat = 0
      for _ in 0..<90 {
        clock.step()
        guard let cur = btn10.layer.presentation() else { continue }
        settledWidth = cur.bounds.width
        if settledWidth > turn + 1 && settledWidth < 239 {
          increased = true
          checkStackedParts(cur)
          guard let cur13 = btn13.layer.presentation() else {
            fail("missing reversal compact button presentation layer")
          }
          checkCompactParts(cur13)
        }
        if increased && abs(settledWidth - 240) < 1 { break }
      }
      check(increased, "stacked button did not reverse smoothly")
      check(abs(settledWidth - 240) < 1, "stacked button never settled at 240 (\(settledWidth))")
    } else {
      sendFold(active: true)
      applyRevision(foldRev(2, w10: 180, w13: 140, w14: 130))
      check(
        hostView.symbolResolves == 2,
        "unchanged fold reloaded button symbols (resolves=\(hostView.symbolResolves))")
      check(
        hatchUpdates[10] == 1 && hatchUpdates[13] == 1,
        "unchanged fold re-ran hatch update (\(hatchUpdates))")
      check(
        hatchUpdates[14] == 1 && btn14.configuration?.baseForegroundColor == .systemPurple,
        "unchanged fold overwrote plain hatched button (\(hatchUpdates[14] ?? 0))")
    }

    // Frame 4 (non-fold title update): button face updates and hatch re-layers once.
    snap.textMap[102] = "Active"
    let r4 = SceneRevision()
    r4.header = ExactSceneHeader(revision: 4, whole: 0, roots: 1)
    r4.children = [1]
    r4.presented = [102]
    r4.texts = [ExactSceneText(node: 102)]
    applyRevision(r4)
    check(
      btn10.configuration?.title == "Active", "title change did not update button configuration")
    check(
      hatchUpdates[10] == 2 && btn10.configuration?.imagePlacement == .top,
      "title change must re-layer hatch once (updates=\(hatchUpdates[10] ?? 0))")
    check(hatchUpdates[13] == 1 && hatchUpdates[14] == 1, "unrelated title change touched sibling")
    check(hostView.symbolResolves == 2, "title change must not reload unchanged symbol")

    // Frame 5 (non-fold symbol update): symbol reloads once and hatch re-layers once.
    snap.symbolNames[101] = "flame.fill"
    let r5 = SceneRevision()
    r5.header = ExactSceneHeader(revision: 5, whole: 0, roots: 1)
    r5.children = [1]
    r5.presented = [101]
    applyRevision(r5)
    check(
      hostView.symbolResolves == 3,
      "symbol change did not reload symbol (resolves=\(hostView.symbolResolves))")
    check(
      hatchUpdates[10] == 3 && btn10.configuration?.imagePlacement == .top,
      "symbol change must re-layer hatch once (updates=\(hatchUpdates[10] ?? 0))")
    check(hatchUpdates[13] == 1, "unrelated symbol change touched sibling hatch")

    // Frame 6 (plain button text, TEXT_STYLES weight, and disabled_styled updates).
    snap.textMap[142] = "Plain Updated"
    let r6 = SceneRevision()
    r6.header = ExactSceneHeader(revision: 6, whole: 0, roots: 1)
    r6.children = [1]
    r6.presented = [142]
    applyRevision(r6)
    check(
      hatchUpdates[14] == 2 && btn14.configuration?.title == "Plain Updated"
        && btn14.configuration?.baseForegroundColor == .systemPurple,
      "plain title change must re-layer hatch once (updates=\(hatchUpdates[14] ?? 0))")

    snap.textStyles[142] = ExactSceneTextStyle(weight: 700, alignment: 3)
    let r7 = SceneRevision()
    r7.header = ExactSceneHeader(revision: 7, whole: 0, roots: 1)
    r7.children = [1]
    r7.presented = [142]
    applyRevision(r7)
    check(
      hatchUpdates[14] == 3,
      "plain textStyle change must re-layer hatch once (updates=\(hatchUpdates[14] ?? 0))")

    snap.nodes[14] = ExactSceneNode(
      node: 14, kind: SceneKind.button.rawValue, flags: SceneFlag.pressable | SceneFlag.disabled,
      children_offset: 9, children_count: 1, x: 20, y: 200, width: 180, height: 44)
    snap.effects[14] = ExactSceneEffect(node: 14, opacity: 1, interactive: 1, disabled_styled: 1)
    let r8 = SceneRevision()
    r8.header = ExactSceneHeader(revision: 8, whole: 0, roots: 1)
    r8.children = [1]
    r8.presented = [14]
    applyRevision(r8)
    check(
      hatchUpdates[14] == 4,
      "plain disabled_styled change must re-layer hatch once (updates=\(hatchUpdates[14] ?? 0))")
    // Unchanged disabled_styled re-apply must stay silent.
    let r9 = SceneRevision()
    r9.header = ExactSceneHeader(revision: 9, whole: 0, roots: 1)
    r9.children = [1]
    r9.presented = [14]
    applyRevision(r9)
    check(
      hatchUpdates[14] == 4,
      "unchanged plain disabled_styled re-ran hatch update (\(hatchUpdates[14] ?? 0))")

    // Frame 10 (removing ButtonFaceOverride transitions styled -> default .plain() and re-layers hatch once).
    snap.faces.removeValue(forKey: 13)
    hostView.controlFace(13)
    check(
      btn13.configuration != nil && hatchUpdates[13] == 2,
      "clearing ButtonFace must re-layer hatch once (updates=\(hatchUpdates[13] ?? 0))")

    // ButtonSymbolKey legibilityWeight, layoutDirection, and resetRecycledButton coverage.
    if #available(iOS 17.0, *) {
      let beforeTrait = hostView.symbolResolves
      hostView.traitOverrides.legibilityWeight = .bold
      hostView.layoutIfNeeded()
      hostView.controlFace(10)
      check(
        hostView.symbolResolves == beforeTrait + 1,
        "legibilityWeight change must reload button symbol")
      hostView.traitOverrides.layoutDirection = .rightToLeft
      hostView.layoutIfNeeded()
      hostView.controlFace(10)
      check(
        hostView.symbolResolves == beforeTrait + 2,
        "layoutDirection change must reload button symbol")
      hostView.traitOverrides.legibilityWeight = .regular
      hostView.traitOverrides.layoutDirection = .leftToRight
      hostView.layoutIfNeeded()
      hostView.controlFace(10)
    }
    let beforeRecycle = hostView.symbolResolves
    hostView.resetRecycledButton(btn10)
    check(
      btn10.symbolKey == nil && btn10.faceSignature == nil && btn10.configuration == nil,
      "resetRecycledButton must clear cached button state")
    hostView.controlFace(10)
    check(
      hostView.symbolResolves == beforeRecycle + 1,
      "recycled button must reload its symbol after resetRecycledButton")

    hostView.detachMaterialHost()
    FoldHost.detach(from: hostView)
    print("FOLD_BUTTON_HATCH_PASSED")
    exit(0)
  }
}
