import Foundation
import UIKit

typealias SnapScrollBase = UIScrollView
typealias SceneScrollBase = SnapScroll
func gestureScrollAxes(_: UIScrollView) -> Int { 1 }
func reorderCredit(_: SessionView, _: UInt32) -> UIEdgeInsets { .zero }
struct ExactSceneSnapPort {
  var axes: UInt32 = 1, mandatory: UInt32 = 1
  var padding_left: Float = 0, padding_top: Float = 0, padding_bottom: Float = 0,
    padding_right: Float = 0
}
struct ExactSceneSnapArea {
  var node: UInt32, owner: UInt32 = 1
  var stop_always: UInt32 = 1, x_align: UInt32 = 1, y_align: UInt32 = 0
  var x: Float, y: Float = 1, width: Float = 118, height: Float = 78
}
typealias SceneControlBase = UIControl
extension SceneBox { func refreshScopedPaint(after _: UITraitCollection?) {} }
func isSceneScrollSurface(_ view: UIView) -> Bool { view is SceneScroll }
@MainActor func hasGlassRoom(_ scroll: SceneScroll?) -> Bool { scroll?.host?.glass == true }
func hasGestureBridge(_ view: UIView) -> Bool { false }
func argument(_: String) -> String? { nil }

struct ExactScenePaintOrder {
  var node: UInt32 = 0
  var rank: Int32 = 0
}
struct ExactSceneClipRect {
  var x: Float = 0
  var y: Float = 0
  var width: Float = 0
  var height: Float = 0
}
struct ExactSceneSlop {
  var top: Float = 0
  var left: Float = 0
  var bottom: Float = 0
  var right: Float = 0
}
struct ExactSceneTextColour {
  var light: UInt32 = 0
  var dark: UInt32 = 0
}
struct ExactScenePaint {
  var background_light: UInt32 = 0
  var background_dark: UInt32 = 0
  var top: Float = 0
  var right: Float = 0
  var bottom: Float = 0
  var left: Float = 0
  var top_light: UInt32 = 0
  var top_dark: UInt32 = 0
  var right_light: UInt32 = 0
  var right_dark: UInt32 = 0
  var bottom_light: UInt32 = 0
  var bottom_dark: UInt32 = 0
  var left_light: UInt32 = 0
  var left_dark: UInt32 = 0
  var top_left_x: Float = 0
  var top_left_y: Float = 0
  var top_right_x: Float = 0
  var top_right_y: Float = 0
  var bottom_right_x: Float = 0
  var bottom_right_y: Float = 0
  var bottom_left_x: Float = 0
  var bottom_left_y: Float = 0
}
enum SceneTable: UInt32 {
  case scrollpolicy, chrome, authored, snaparea, snapport, node
  case paintorder, cliprect, slop, textcolour, paint
}
enum SceneFlag {
  static let pressable: UInt32 = 1 << 0
  static let scrolls: UInt32 = 1 << 3
  static let editable: UInt32 = 1 << 1
  static let stickyTopHeader: UInt32 = 1 << 30
}
struct ExactSceneNode {
  var node: UInt32
  var flags: UInt32
  var frame: CGRect
  var x: Float { Float(frame.minX) }
  var y: Float { Float(frame.minY) }
}
enum SceneRole { case none, list }
final class Snapshot {
  var snapAreas = SnapAreas()
  func inert(_ id: UInt32) -> Bool { false }
  var routeChildren: [UInt32] = []
  var list: UInt32?
  func role(_ id: UInt32) -> SceneRole { id == list ? .list : .none }
  var policy: ExactSceneScrollPolicy?
  var nodes: [UInt32: ExactSceneNode] = [:]
  var clips: [UInt32: ExactSceneClipRect] = [:]
  var paints: [UInt32: ExactScenePaint] = [:]
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .snapport: return ExactSceneSnapPort() as? T
    case .scrollpolicy: return policy as? T
    case .cliprect: return clips[id] as? T
    case .paint: return paints[id] as? T
    default: return nil
    }
  }
  func parent(_ id: UInt32) -> Int64 { id == 2 ? 1 : -1 }
  func children(_ id: UInt32) -> [UInt32] { id == 7 ? routeChildren : [] }
}
final class SessionView: UIView {
  func readerScrolled(_ scroll: UIScrollView, from old: CGPoint, to current: CGPoint) {}
  var entryByNode: [UInt32: UInt32] = [:]
  var viewportCover = false
  var glass = false
  var bar = ExactSceneChrome()
  func chrome(_ route: UInt32) -> ExactSceneChrome? { route == 7 ? bar : nil }
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var layers: [UInt32: CALayer] = [:]
  var paintCache: [ObjectIdentifier: LayerPaint] = [:]
  var inkCache: [UInt64: UIColor] = [:]
  var paintOrderNodes = Set<UInt32>()
  var snappedRoute: CGRect?
  var snappedPort: CGRect?
  func placement(_ id: UInt32) -> (UIView, CGRect)? {
    if id == 7, let snappedRoute { return (self, snappedRoute) }
    if id == 1, let snappedPort { return (self, snappedPort) }
    return snapshot?.node(id).map { (self, $0.frame) }
  }
  func takePooledLayer() -> CALayer? { nil }
  func poolRemovedLayer(_ layer: CALayer) { layer.removeFromSuperlayer() }
  func frameLayer(_ layer: CALayer, _ rect: CGRect) { layer.frame = rect }
  func placeLayer(_ layer: CALayer, below: CALayer, in parent: CALayer) {
    parent.insertSublayer(layer, below: below)
  }
}

@main
@MainActor
struct StyleCornerClipMain {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func borderedScroll() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 150, height: 120))
    let scene = host.snapshot!
    let box = CGRect(x: 10, y: 10, width: 120, height: 80)
    let scroll = SceneScroll(frame: box)
    scroll.host = host
    scroll.tag = 1
    host.views[1] = scroll
    host.addSubview(scroll)
    scene.nodes[1] = ExactSceneNode(node: 1, flags: SceneFlag.scrolls, frame: box)
    scene.clips[1] = ExactSceneClipRect(x: 1, y: 1, width: 118, height: 78)
    let row = SceneControl(frame: CGRect(x: -1, y: 40, width: 120, height: 50))
    scroll.addSubview(row)
    for radius: Float in [16, 0] {
      scene.paints[1] = ExactScenePaint(
        top: 1, right: 1, bottom: 1, left: 1, top_left_x: radius, top_left_y: radius,
        top_right_x: radius, top_right_y: radius, bottom_right_x: radius, bottom_right_y: radius,
        bottom_left_x: radius, bottom_left_y: radius)
      host.style(1)
      scroll.frame = scrollBacking(scroll, box)
      check(scroll.frame == box.insetBy(dx: 1, dy: 1), "port missed its padding edge")
      for y: CGFloat in [40, 43, -42, 0] {
        scroll.contentOffset.y = y
        scroll.layoutIfNeeded()
        check(scroll.layer.mask == nil && !scroll.hasClipMask, "bordered scroll still moves a mask")
        check(
          scroll.clipsToBounds && scroll.layer.cornerRadius == max(0, CGFloat(radius) - 1),
          "scroll lost the inner radius")
        check(host.layers[1]?.frame == box, "border moved with the content")
        check(host.hitTest(CGPoint(x: 10.5, y: 40), with: nil) === scroll, "border lost its pan")
        if y >= 40 {
          check(host.hitTest(CGPoint(x: 40, y: 13), with: nil) === row, "visible row missed")
          check(
            (host.hitTest(CGPoint(x: 12, y: 12), with: nil) === row) == (radius == 0),
            "corner exposed the wrong hit target")
        }
      }
    }
    let window = UIWindow(frame: host.bounds)
    window.addSubview(host)
    window.isHidden = false
    defer { window.isHidden = true }
    scene.nodes[2] = .init(node: 2, flags: 0, frame: CGRect(x: 119, y: 1, width: 118, height: 78))
    scene.snapAreas.apply(
      Revision(snapareas: [
        .init(node: 3, x: 1), .init(node: 2, x: 119), .init(node: 4, x: 237),
      ]))
    scroll.contentSize = CGSize(width: 354, height: 78)
    host.revealElement([(0, 2)])
    check(scroll.contentOffset.x == 118, "border shifted reveal")
    var target = CGPoint(x: 130, y: 0)
    host.scrollViewWillEndDragging(scroll, withVelocity: .zero, targetContentOffset: &target)
    check(target.x == 118, "border shifted snap")
    beginSnapDrag(host, scroll)
    check(scroll.isPagingEnabled, "border disabled paging")
    scroll.bounds.size.width += 0.5
    check(scroll.layer.mask is CAShapeLayer, "resized border used the wrong bounds")
    scroll.frame = scrollBacking(scroll, box)
    scroll.layoutIfNeeded()
    check(scroll.layer.mask == nil, "border kept the resize mask")
    // During a glass press, style can precede placement of the new size.
    host.glass = true
    scroll.bounds.size.height = 40
    scene.paints[1] = .init(
      top: 1, right: 1, bottom: 1, left: 1, top_left_x: 60, top_left_y: 60,
      top_right_x: 60, top_right_y: 60, bottom_right_x: 60, bottom_right_y: 60,
      bottom_left_x: 60, bottom_left_y: 60)
    host.style(1)
    let path = (scroll.layer.mask as? CAShapeLayer)?.path
    check(path?.contains(CGPoint(x: 8, y: 8)) == false, "glass clip used stale height")
    host.glass = false
    scene.clips[1]?.width = 117.75
    host.style(1)
    check(scrollBacking(scroll, box) == box && scroll.layer.mask != nil, "partial border expanded")
    scene.paints[1] = ExactScenePaint(top: 1.3333, right: 1.3333, bottom: 1.3333, left: 1.3333)
    scene.clips[1] = .init(x: 1.328125, y: 1.328125, width: 117.34375, height: 77.34375)
    host.style(1)
    scroll.frame = scrollBacking(scroll, box)
    scroll.layoutIfNeeded()
    check(scroll.layer.mask == nil && scroll.bounds.width == 117.34375, "fractional border masked")
    scene.paints[1] = .init(top: 1, right: 1, bottom: 1, left: 1)
    scene.clips[1] = .init(x: 1, y: 1, width: 118, height: 78)
    scene.list = 1
    host.style(1)
    check(
      scrollBacking(scroll, box) == box && scroll.layer.mask is CAShapeLayer,
      "list lost the outer box")
    scene.list = nil
    scene.paints[1]?.top_left_x = 24
    scene.paints[1]?.top_left_y = 16
    host.style(1)
    check(
      scrollBacking(scroll, box) == box && scroll.layer.mask is CAShapeLayer,
      "elliptical corner lost its shape mask")
    scene.paints[1] = nil
    scene.nodes[1]?.frame.size.width = 120.25
    host.snappedPort = box
    scene.clips[1] = ExactSceneClipRect(width: 120.25, height: 80)
    host.style(1)
    scroll.frame = scrollBacking(scroll, box)
    scroll.layoutIfNeeded()
    check(scroll.layer.mask == nil && scroll.layer.cornerRadius == 0, "snapped width added a mask")
    scene.paints[1] = ExactScenePaint(top_left_x: 16, top_left_y: 16)
    host.style(1)
    check(
      scroll.layer.mask == nil && scroll.layer.cornerRadius == 16, "snapped radius added a mask")
    scroll.bounds.size.height += 0.5
    check(scroll.layer.mask is CAShapeLayer, "stale height expanded the clip")
    scroll.frame = box
    scene.clips[1]?.width = 120
    host.style(1)
    check(scroll.layer.mask is CAShapeLayer, "partial clip expanded to the full width")
  }

  static func main() {
    navigationList()
    borderedScroll()
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
    let s = host.snapshot!

    // 1. SceneScroll with uniform border-radius=20 and full-bounds ClipRect (no border):
    //    uses native cornerRadius=20 + clipsToBounds=true (zero CAShapeLayer mask overhead).
    let scroll = SceneScroll(frame: CGRect(x: 0, y: 0, width: 120, height: 80))
    scroll.host = host
    scroll.tag = 1
    host.views[1] = scroll
    host.addSubview(scroll)
    s.nodes[1] = ExactSceneNode(node: 1, flags: 0, frame: scroll.frame)
    s.clips[1] = ExactSceneClipRect(x: 0, y: 0, width: 120, height: 80)
    var uniformPaint = ExactScenePaint()
    uniformPaint.background_light = 0x153f_6aff
    uniformPaint.background_dark = 0x153f_6aff
    uniformPaint.top_left_x = 20
    uniformPaint.top_left_y = 20
    uniformPaint.top_right_x = 20
    uniformPaint.top_right_y = 20
    uniformPaint.bottom_right_x = 20
    uniformPaint.bottom_right_y = 20
    uniformPaint.bottom_left_x = 20
    uniformPaint.bottom_left_y = 20
    s.paints[1] = uniformPaint
    host.style(1)

    check(scroll.clipsToBounds == true, "rounded SceneScroll must have clipsToBounds=true")
    check(
      scroll.layer.cornerRadius == 20,
      "uniform rounded SceneScroll must apply cornerRadius=20; got \(scroll.layer.cornerRadius)"
    )
    check(
      scroll.layer.mask == nil,
      "uniform rounded SceneScroll should use native cornerRadius without CAShapeLayer mask")

    // Removing paint clears cornerRadius back to 0 cleanly!
    s.paints[1] = nil
    host.style(1)
    check(
      scroll.layer.cornerRadius == 0,
      "removing paint must clear SceneScroll cornerRadius; got \(scroll.layer.cornerRadius)")

    // 2. SceneScroll with unequal per-corner radii (elliptical 24x12 + 0 on other corners):
    //    applies rounded CAShapeLayer mask whose path excludes the clipped outer corner (1, 1)!
    var elliptical = ExactScenePaint()
    elliptical.background_light = 0x153f_6aff
    elliptical.background_dark = 0x153f_6aff
    elliptical.top_left_x = 24
    elliptical.top_left_y = 16
    s.paints[1] = elliptical
    host.style(1)
    guard let scrollMask = scroll.layer.mask as? CAShapeLayer, let scrollPath = scrollMask.path
    else {
      check(false, "elliptical rounded SceneScroll must install a CAShapeLayer clip mask")
      return
    }
    check(
      !scrollPath.contains(CGPoint(x: 1, y: 1)),
      "elliptical rounded SceneScroll mask must exclude top-left outer corner (1,1)"
    )
    check(
      scrollPath.contains(CGPoint(x: 60, y: 40)),
      "elliptical rounded SceneScroll mask must include interior center (60,40)"
    )
    check(
      scrollPath.boundingBoxOfPath == CGRect(x: 0, y: 0, width: 120, height: 80),
      "rounded mask boundingBoxOfPath must still match ClipRect for SceneChecks; got \(scrollPath.boundingBoxOfPath)"
    )

    // The clip must agree with hit testing and development visibility before and after reuse.
    let box = SceneBox(frame: CGRect(x: 0, y: 100, width: 120, height: 80))
    box.host = host
    box.tag = 2
    host.views[2] = box
    host.addSubview(box)
    let childBtn = SceneControl(frame: CGRect(x: 0, y: 0, width: 120, height: 80))
    childBtn.tag = 3
    box.addSubview(childBtn)
    s.nodes[2] = ExactSceneNode(node: 2, flags: 0, frame: box.frame)
    s.clips[2] = ExactSceneClipRect(x: 0, y: 0, width: 120, height: 80)
    s.paints[2] = uniformPaint
    // The applier styles a box before assigning its first frame.
    let frame = box.frame
    box.frame = .zero
    host.style(2)
    box.frame = frame

    check(
      box.layer.mask == nil && box.layer.masksToBounds && box.layer.cornerRadius == 20,
      "rounded SceneBox kept a shape mask or lost its bounds clip"
    )
    check(
      box.hitTest(CGPoint(x: 1, y: 1), with: nil) == nil,
      "hitTest inside clipped rounded corner of SceneBox must return nil"
    )
    check(
      box.hitTest(CGPoint(x: 60, y: 40), with: nil) === childBtn,
      "hitTest inside rounded SceneBox interior must hit child control"
    )
    let window = UIWindow(frame: host.bounds)
    window.addSubview(host)
    window.isHidden = false
    defer { window.isHidden = true }
    let sample = UIView(frame: CGRect(x: 0, y: 0, width: 2, height: 2))
    box.addSubview(sample)
    check(visibleCentre(sample) == nil, "visible centre escaped the rounded corner")
    sample.center = CGPoint(x: 60, y: 40)
    check(visibleCentre(sample) != nil, "interior centre lost")
    let cover = CALayer()
    cover.frame = sample.frame
    cover.backgroundColor = UIColor.black.cgColor
    box.layer.addSublayer(cover)
    check(visibleCentre(sample) == nil, "later sibling left the centre visible")
    cover.zPosition = -1
    check(visibleCentre(sample) != nil, "lower sibling hid the centre")
    box.layer.insertSublayer(cover, below: sample.layer)
    cover.zPosition = 1
    check(visibleCentre(sample) == nil, "higher sibling left the centre visible")
    cover.removeFromSuperlayer()
    s.clips[2]?.width = 84
    host.style(2)
    sample.center = CGPoint(x: 100, y: 40)
    check(visibleCentre(sample) == nil, "shape mask let the centre through")
    s.clips[2] = nil
    host.style(2)
    sample.center = CGPoint(x: 1, y: 1)
    check(visibleCentre(sample) != nil, "removed clip still hides the corner")
    sample.removeFromSuperview()

    // A link around an image also receives its clip before its frame.
    host.views[3] = childBtn
    for width: CGFloat in [120, 196] {
      let size = CGSize(width: width, height: 80)
      let rect = CGRect(origin: .zero, size: size)
      s.nodes[3] = ExactSceneNode(node: 3, flags: SceneFlag.pressable, frame: rect)
      s.clips[3] = ExactSceneClipRect(width: Float(width), height: 80)
      s.paints[3] = uniformPaint
      if width == 120 { childBtn.frame = .zero }
      host.style(3)
      childBtn.frame = rect
      let mask = childBtn.layer.mask as? CAShapeLayer
      check(mask?.frame == rect, "control clip retained its previous bounds")
      check(mask?.path?.contains(CGPoint(x: 1, y: 1)) == false, "control lost its corner")
      check(mask?.path?.contains(CGPoint(x: width - 1, y: 40)) == true, "control lost its edge")
    }

    // 4. Plain SceneScroll with ClipRect and NO border-radius keeps zero masks & zero cornerRadius!
    let plainScroll = SceneScroll(frame: CGRect(x: 150, y: 0, width: 100, height: 48))
    plainScroll.host = host
    plainScroll.tag = 4
    host.views[4] = plainScroll
    host.addSubview(plainScroll)
    s.nodes[4] = ExactSceneNode(node: 4, flags: 0, frame: plainScroll.frame)
    s.clips[4] = ExactSceneClipRect(x: 0, y: 0, width: 100, height: 48)
    host.style(4)
    check(
      plainScroll.clipsToBounds && plainScroll.layer.mask == nil
        && plainScroll.layer.cornerRadius == 0,
      "unrounded SceneScroll must pay zero masks and zero cornerRadius"
    )

    print("STYLE_ROUNDED_CORNER_CLIP_PASSED")
    exit(0)
  }
}

extension UIViewController {
  var inPresentedSheet: Bool { modalPresentationStyle == .pageSheet }
}

final class SceneContent: UIView {
  var top: CGFloat = 153
  var bottom: CGFloat = 34
  override var safeAreaInsets: UIEdgeInsets { .init(top: top, left: 0, bottom: bottom, right: 0) }
}

struct ExactSceneChrome {
  var node: UInt32 = 7
  var scroll: UInt32 = 11
  var header: UInt32 = 8
  var bar: UInt32 = 1
  var mode: UInt32 = 0
  var title_mode: UInt32 = 1
}
struct ExactSceneScrollPolicy {}
struct Revision {
  struct Header { var whole = 1 }
  var header = Header()
  var snapareas: [ExactSceneSnapArea] = []
  var nodes: [Change] = []
  var roles: [Change] = []
  var chrome: [ExactSceneChrome] = []
  var clips: [Change] = []
  var paints: [Change] = []
  var scroll_policies: [Change] = []
  var removals: [Removal] = []
  struct Change {
    var node: UInt32
    var flags: UInt32 = 0
  }
  struct Removal {
    var table: UInt32
    var key: UInt64
  }
}
extension StyleCornerClipMain {
  static func navigationList() {
    let parent = SceneContent(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    parent.tag = 7
    let host = SessionView(frame: parent.bounds)
    let scroll = SceneScroll()
    scroll.tag = 11
    host.views[11] = scroll
    parent.addSubview(scroll)
    func frames(_ revision: Revision) -> [UInt32] {
      var changed: [UInt32] = []
      host.addTitleFrames(revision, &changed)
      return changed
    }
    check(frames(Revision(chrome: [host.bar])).isEmpty, "unchanged title moved the list")
    check(
      frames(Revision(chrome: [ExactSceneChrome(scroll: 12)])) == [11, 12],
      "changing the selected list missed a frame")
    check(
      frames(Revision(scroll_policies: [.init(node: 11)])) == [11],
      "policy edit missed the selected list")
    check(frames(Revision(clips: [.init(node: 11)])) == [11], "clip edit missed the selected list")
    check(frames(Revision(paints: [.init(node: 12)])).isEmpty, "unrelated paint moved the list")
    check(
      frames(Revision(removals: [.init(table: SceneTable.chrome.rawValue, key: 7)])) == [11],
      "removing navigation left the native list under the bar")
    let snapshot = host.snapshot!
    let frame = CGRect(x: 0, y: 153, width: 390, height: 657)
    snapshot.nodes[11] = ExactSceneNode(node: 11, flags: 0, frame: frame)
    snapshot.clips[11] = ExactSceneClipRect(width: 390, height: 657)
    func place(_ rect: CGRect) -> CGRect {
      scroll.frame = host.titleBacking(11, parent, rect)
      host.clip(11, scroll)
      return scroll.frame
    }
    let full = parent.bounds
    check(place(frame).minY == 0, "selected list stopped below the large title")
    check(scroll.frame == full, "list stopped above the home indicator")
    check(scroll.clipsToBounds && scroll.layer.mask == nil, "logical clip cut off the last rows")
    // Style can apply the new clip before the frame pass, which skips unchanged bounds.
    parent.top = 358.0 / 3
    snapshot.nodes[11]?.frame.size.height = 690.671875
    snapshot.clips[11]?.height = 690.671875
    host.clip(11, scroll)
    let between = CGRect(x: 0, y: parent.top, width: 390, height: 810 - parent.top)
    let moving = host.titleBacking(11, parent, between)
    check(moving == full, "pixel rounding interrupted the title transition")
    if moving != scroll.frame { scroll.frame = moving }
    check(scroll.layer.mask == nil && !scroll.hasClipMask, "retained bounds kept a short mask")
    // At 3x the origin and height arrive as separate pixel counts.
    parent.top = 460.0 / 3
    parent.bottom = 103.0 / 3
    let fractional = CGRect(x: 0, y: parent.top, width: 390, height: 1969.0 / 3)
    snapshot.nodes[11]?.frame.size.height = 656.328125
    snapshot.clips[11]?.height = 656.328125
    check(
      host.titleBacking(11, parent, fractional) == full,
      "fractional safe bottom interrupted the title transition")
    let gap = CGRect(x: 0, y: parent.top, width: 390, height: 656)
    snapshot.nodes[11]?.frame.size.height = 656
    snapshot.clips[11]?.height = 656
    check(
      host.titleBacking(11, parent, gap).maxY == gap.maxY,
      "authored bottom gap was removed")
    parent.bottom = 34
    parent.top = 101
    snapshot.nodes[11]?.frame.size.height = 709
    snapshot.clips[11]?.height = 709
    let small = CGRect(x: 0, y: 101, width: 390, height: 709)
    check(place(small) == full && scroll.layer.mask == nil, "collapse resized the native list")
    let short = CGRect(x: 0, y: 101, width: 390, height: 650)
    snapshot.nodes[11]?.frame.size.height = 650
    snapshot.clips[11]?.height = 650
    check(place(short).maxY == short.maxY, "authored bottom gap was removed")
    snapshot.nodes[11]?.frame.size.height = 709
    snapshot.clips[11]?.height = 709
    host.bar.scroll = 12
    check(place(small) == small, "unselected list moved under the bar")
    host.bar.scroll = 11
    host.bar.title_mode = 0
    check(place(small) == small, "inline list moved under the bar")
    host.bar.title_mode = 1
    host.bar.bar = 2
    check(place(small) == small, "hidden bar changed the list frame")
    host.bar.bar = 1
    host.bar.mode = 2
    check(place(small) == small, "transparent bar changed the list frame")
    host.bar.mode = 0
    host.viewportCover = true
    check(place(small) == small, "covered list moved under the bar")
    host.viewportCover = false
    snapshot.policy = ExactSceneScrollPolicy()
    check(place(small) == small, "authored scroll policy lost its frame")
    snapshot.policy = nil
    snapshot.clips[11]?.height = 300
    check(place(small) == small && scroll.layer.mask != nil, "partial clip was expanded")
    snapshot.clips[11]?.height = 709
    snapshot.paints[11] = ExactScenePaint(top_left_x: 12)
    check(place(small) == small, "rounded list lost its boundary")
    snapshot.paints[11] = nil
    let page = UIViewController()
    page.view = parent
    page.modalPresentationStyle = .pageSheet
    check(place(small) == small, "sheet list moved outside the controller safe area")
    snapshot.list = 11
    for cover in [false, true] {
      host.viewportCover = cover
      check(place(small) == full, "sheet list tracked the collapsed safe top")
      snapshot.nodes[11]?.frame = frame
      snapshot.clips[11]?.height = 657
      parent.top = 153
      check(place(frame) == full, "sheet list tracked the expanded safe top")
      snapshot.nodes[11]?.frame = small
      snapshot.clips[11]?.height = 709
      parent.top = 101
      snapshot.policy = ExactSceneScrollPolicy()
      check(place(small) == small, "sheet ignored the authored scroll policy")
      snapshot.policy = nil
    }
    let box = SceneBox(frame: small)
    box.tag = 7
    host.views[7] = box
    parent.addSubview(box)
    box.addSubview(scroll)
    host.entryByNode[7] = 7
    snapshot.routeChildren = [8, 11]
    snapshot.nodes[7] = ExactSceneNode(node: 7, flags: 0, frame: small)
    snapshot.nodes[11]?.frame = box.bounds
    func mounted(_ extends: Bool, _ reason: String) {
      let list = CGRect(origin: .zero, size: small.size)
      box.frame = host.titleBacking(7, parent, small)
      scroll.frame = host.titleBacking(11, box, list)
      host.clip(11, scroll)
      check(box.frame == (extends ? full : small) && scroll.frame == box.bounds, reason)
      check(!extends || scroll.layer.mask == nil, "sheet retained its short list mask")
    }
    mounted(true, "sheet route and its list moved with the title")
    host.snappedRoute = small
    snapshot.nodes[7]?.frame.origin.y += 0.01
    mounted(true, "route and list used different pixel rounding")
    snapshot.nodes[7]?.frame = small
    host.snappedRoute = nil
    snapshot.routeChildren.append(12)
    mounted(false, "sheet moved a sibling under the bar")
    snapshot.routeChildren.removeLast()
    snapshot.policy = ExactSceneScrollPolicy()
    mounted(false, "sheet extended a list with authored insets")
    snapshot.policy = nil
    snapshot.clips[11]?.height = 300
    mounted(false, "sheet lost a partial list clip")
    snapshot.clips[11]?.height = 709
    check(
      Set(frames(Revision(scroll_policies: [.init(node: 11)]))) == [7, 11],
      "sheet policy did not move both views")
    check(
      Set(frames(Revision(nodes: [.init(node: 7)]))) == [7, 11],
      "sheet children did not update both views")
    snapshot.paints[7] = ExactScenePaint(top_left_x: 16)
    mounted(false, "sheet lost its rounded container")
    snapshot.paints[7] = nil
    snapshot.clips[7] = ExactSceneClipRect(width: 390, height: 300)
    mounted(false, "sheet lost its route clip")
    snapshot.clips[7] = nil
    mounted(true, "sheet did not return to native adjustment")
    check(frames(Revision()).isEmpty, "an idle sheet moved its list")
    check(
      Set(frames(Revision(chrome: [ExactSceneChrome(title_mode: 0)]))) == [7, 11],
      "hiding the large title left an extended route")
    check(
      Set(frames(Revision(roles: [.init(node: 11)]))) == [7, 11],
      "sheet list role missed its route")
    check(
      Set(frames(Revision(paints: [.init(node: 7)]))) == [7, 11],
      "changing route corners missed the list")
    page.modalPresentationStyle = .fullScreen
    mounted(false, "covered page extended its route twice")
    host.viewportCover = false
    mounted(true, "pushed list moved with the title")
    check(
      Set(frames(Revision(nodes: [.init(node: 7)]))) == [7, 11],
      "pushed route did not update the list")
    check(
      Set(frames(Revision(nodes: [.init(node: 11, flags: SceneFlag.scrolls)]))) == [7, 11],
      "resized list did not update the pushed route")
    check(
      Set(frames(Revision(scroll_policies: [.init(node: 11)]))) == [7, 11],
      "pushed policy left the route behind")
    check(frames(Revision(nodes: [.init(node: 12)])).isEmpty, "unrelated row moved the route")
    snapshot.routeChildren.append(12)
    mounted(false, "pushed list moved a sibling under the bar")
    snapshot.routeChildren.removeLast()
    host.viewportCover = true
    parent.addSubview(scroll)
    snapshot.nodes[11]?.frame = small
    check(place(small) == small, "covered full screen list extended twice")
    host.viewportCover = false
    snapshot.list = nil
    check(place(small) == full, "full screen list stopped below the large title")
    parent.top = 60
    check(place(small) == small, "authored gap was removed")
  }
}
