// The fields a node's view rarely sets, apart from the view (LLP 1010 §6:
// a list's memory is its rows'). Every accessor reads and writes as the
// stored property it replaces did.
#if os(iOS) || os(tvOS)
import UIKit

/// How the native navigation container represents this child of its mount.
package enum NavigationPaintRole {
    case sibling, besideRoutes, represented
}

/// A transform handle's contact, which the Drag module keeps: the core asks
/// for its pinch, which gesture precedence orders, and tells it each touch its
/// pan receives.
package protocol TransformPinchContact: AnyObject {
    var pinchRecognizer: UIGestureRecognizer { get }
    /// A touch the pan receives, at `point` (window points).
    func panReceived(_ touch: UITouch, at point: CGPoint)
}

/// What most nodes never set — gestures and their holds, editors and
/// embedded platform views, a canvas's overlay, symbols, focus rings, a
/// scroller's bookkeeping — held apart and made on the first write that is
/// not a default (`NodeView.more`). A list's rows set none of it, so each
/// row's view is about 500 bytes smaller.
/// A fixed gradient as last aimed: its layer, style, appearance and boxes,
/// and the gradient and stops made from them.
struct AimedGradient {
    weak var layer: CAGradientLayer?
    let source: BatchValue, dark: Bool, bounds: CGRect, box: CGRect
    let tint: UIColor?
    let gradient: any BoxGradient, stops: ([CGFloat], [CGColor])
}

/// A paragraph's specs and raster, apart from its view: three `Spec`s
/// inline made every `NodeView` about 1 KB larger, text or not (2112
/// bytes, a 2.5 KB block); the raster's fields fit in the same block.
final class TextSpecs {
    var rasterKey: TextRasterKey?
    var rasterSpec: Spec?
    var cached: Spec? { didSet { headroom = nil; if cached == nil { cachedKey = nil; needsTint = nil } } }
    var cachedKey: TextSpecKey?
    var needsTint: Bool?
    var headroom: Float?
    var raster: TextInk?
    var rasterLayer: CALayer?
    /// The paragraph's box follows its layout. Its inner layer clips the
    /// raster and cast during a UIKit resize (`TextBoxLayer`).
    var rasterBox: TextBoxLayer?
    var rasterView: TextBoxView?
    /// Where the pixels lie in the paragraph's box (`TextRasterImage.frame`),
    /// and, while they sit in the view with no box, the box's place and size
    /// they were last placed for (`NodeView.placeTextRaster`).
    var inkFrame = CGRect.zero, placedAt = CGPoint.zero, placedSize = CGSize.zero
    /// What the shown pixels answer for in the paragraph's box, whether they
    /// are a band of it, the ink they were painted from (`TextRasterImage.ink`)
    /// and the room they serve (`TextRasterKey.room`).
    var rasterCovered = CGRect.null, rasterBand = false, rasterInk = (ink: CGRect.null, shadows: CGRect.null), rasterRoom = CGRect.null
    /// The size the displayed pixels were painted for, while `rasterKey` can name a pending paint.
    var paintedSize = CGSize.zero
    /// The kept bitmap encloses the rasterizer's ink and baked shadows, rounded
    /// out to whole pixels. A Core Animation shadow can extend past that bitmap.
    var rasterReach: CGRect {
        guard !rasterInk.ink.union(rasterInk.shadows).isNull else { return .null }
        guard let spec = rasterSpec, let shadow = spec.shadow, TextEngine.isShadow(shadow), spec.hdrShadow == nil,
              TextEngine.shadowColor(shadow).alpha > 0 else { return inkFrame }
        let spread = shadow[2] * 1.5 + 1
        return inkFrame.union(inkFrame.offsetBy(dx: shadow[0], dy: shadow[1]).insetBy(dx: -spread, dy: -spread))
    }
    var rasterFrame = CGRect.zero
    var rasterScale: CGFloat = 1
    var flowShapes: [TextFlowShape] = []
    var layout: (width: CGFloat, paragraph: Paragraph)?
    /// Which way a tall paragraph's port travels, for its band ahead (`TextRasterizer.key`).
    var bandTravel = PortTravel()
}

/// What some nodes set and most do not, apart from the view, so every view
/// is smaller: a transform's parts, an image, paint ghosts, a scroll's
/// extent. Made on the first write that is not a default (`NodeView.aside`).
final class NodeAside {
    var translatePx = CGPoint.zero, translatePercent = CGPoint.zero
    var scale = CGPoint(x: 1, y: 1)
    var rotate: CGFloat = 0
    var rotationAxis: [Double] = [0, 0, 0]
    var content = CGSize.zero
    var contentOrigin = CGPoint.zero
    package var fitContentHeight: CGFloat?
    var image: UIImage?
    var raster: (any ImageLease)?
    package var displayedSource: String?
    package var imageLayer: CALayer?
    package var imageSource: String?
    package var loadGeneration = 0
    package var buttonRasterView: UInt32?
    var paintGhosts = 0
    weak var ghostParent: NodeView?
    var drawnByBar = false
}

/// A box's gradient and shadows, apart from `NodeExtras`: most nodes that
/// have one need none of its other fields, and an extras object is 1.5 KB
/// (euxy's launch: 43 of its 47 extras held only these).
final class NodePaintExtras {
    var boxFill: CALayer?
    /// A `background-image` gradient Core Animation paints (LLP 1066).
    var boxGradient: CAGradientLayer?
    /// Repeating linear gradients as patterns (`GradientPatternLayer`).
    var boxPattern: (any GradientPatterning)?
    /// What a fixed gradient was last aimed with (`reaimFixedGradient`).
    var aimedGradient: AimedGradient?
    /// `box-shadow` and the clip it casts outside (`BoxShadow.swift`).
    var shadowCaster: ShadowCaster?
    /// Inset `box-shadow`s (LLP 1077 D4).
    var insetCaster: InsetShadowCaster?
    /// Whether this node owns an attached SVG scene root (`SvgLink.rootName`).
    var hasSvgScene = false
}

final class NodeExtras {
    /// The scroll view that scrolls its overflow other than its own: the page's, a route's page or a dialog's sheet
    /// (`KeyboardDrag.bind`).
    weak var pageScroller: UIScrollView?
    var nativeActiveRefusals: [String: String] = [:]
    /// The tint its authored `accent-color` gives its subtree (`applyAccentTint`)
    var authoredAccentTint: UIColor?
    package var pressContact: PressContact?
    var inlinePressed: UInt32?
    /// A Markdown link pressed in this text: its target, followed on release over it.
    var linkPressed: String?
    var svgPressed: UInt32?
    package var clipPath: CGPath?
    var clipRule: CGPathFillRule = .winding
    var clipBox: PlainView?
    /// The box layout moved it from (LLP 1063).
    var layoutOffset: CGPoint = .zero
    /// How far its scroller's scroll moves a sticky box (LLP 1083, `Sticky.swift`).
    var stickyOffset: CGPoint = .zero
    /// A zoomable scroller's zoom, and the scale and shift its zoom draws its child at (`ScrollZoomIOS.swift`).
    var zoom: ScrollZoom?
    var zoomFactor: CGFloat = 1
    var zoomShift: CGPoint = .zero
    var keyboardLift: CGFloat = 0
    /// How far its surface's size stands from the laid-out size (LLP 1063).
    var layoutResize: CGSize = .zero
    /// Its surface at a layout transition's size (`Surface.swift`).
    var surface: SurfaceLayer?
    var layoutPanRecognizer: UIPanGestureRecognizer?
    var layoutPanOrigin: CGPoint?
    var swipeRecognizer: UIPanGestureRecognizer?
    var swipeArmed: Bool = false
    /// Where a swipe's first finger landed, in the window (its shouldBegin's edge rule).
    var swipeDownX: CGFloat?
    var swipeHold: SwipeHold?
    /// Its `swipe`'s recognizer (`DiscreteSwipeIOS.swift`).
    var discreteSwipe: UISwipeGestureRecognizer?
    #if os(iOS)
    var reportingPinch: ReportingPinch?
    var reportingIndirectPinch: ReportingIndirectPinch?
    #endif
    var heightRecognizer: UIPanGestureRecognizer?
    var heightHold: DragInput?
    var contextTransform = CGAffineTransform.identity
    package var flightLook: FlightLook?
    var columnRecord: ColumnRecord?
    var columnRulesLayer: CALayer?
    var liveText: String?
    var reorderPan: UIPanGestureRecognizer?
    var reorderPress: UILongPressGestureRecognizer?
    var reorderHold: AnyObject?
    var reorderOrigin: CGPoint = .zero
    var transformRecognizer: UIPanGestureRecognizer?
    var transformHold: DragInput?
    var transformContact: TransformPinchContact?
    weak var passingTouch: UITouch?
    var swipeOrigin: Double = 0
    var contextRecognizer: UILongPressGestureRecognizer?
    var doubleRecognizer: UITapGestureRecognizer?
    #if os(iOS)
    var portalRelay: MountRelay?
    #endif
    #if !os(tvOS)
    var hoverRecognizer: UIHoverGestureRecognizer?
    var lookHoverRecognizer: UIHoverGestureRecognizer?
    #endif
    var textArea: UITextView?
    var field: UITextField?
    var fieldWaits = false
    package weak var headerField: UITextField?
    #if os(iOS)
    weak var headerSearch: (any BarSearch)?
    #endif
    #if os(iOS)
    /// A number input's stepper (`NumberStepperIOS.swift`).
    var stepper: FieldStepper?
    #endif
    var toldText: String?
    var pendingFiltered = false
    var pendingValue: String?
    /// A native field in a grouped list's row (`isCellField`).
    var fieldInCell = false
    var video: (any VideoPlaying)?
    var web: UIView?
    var metal: MetalView?
    var canvasInput: CanvasInput?
    var overlay: PlainView?
    var needsCapture: Bool = false
    var paintedThisTurn: Bool = false
    var placement: [Double]?
    package var symbolView: UIImageView?
    var symbolFound = false
    var symbolKey: String?
    var symbolRefusal: String?
    var listSymbol = false
    var listRow = false
    var focusRing: CAShapeLayer?
    /// The keyboard, or tvOS's remote, moved the focus here and it stays: its ring shows wherever the style lets it (`showFocusRing`).
    var focusVisible = false
    var scrollEventQueued: Bool = false
    /// The last `scroll` event's values (`sendScrollEvent`).
    var lastScrollEvent: [Double] = []
    var dispatchingScrollEvent: Bool = false
    var scrollEnd: ScrollEnd?
    var nativeScrollSnap: ScrollSnap.State?
    var beforeLayoutScroll: (offset: CGPoint, topInset: CGFloat, leftInset: CGFloat, room: CGFloat)?
    /// Logical coordinates survive hiding and physical backend replacement.
    var hiddenScroll: CGPoint?
    var followedScroll: (top: CGFloat, end: Bool, start: Bool, port: CGFloat)?
    var followsEndAfterInteraction = false
    var followingEndAnimated = false
    /// Until when a `scrollTop` write UIKit animates (`scroll-behavior: smooth`) counts as running: UIKit does not always
    /// report the end of an animation another write stops, so, as a reveal, for `ElementScrolls.revealBound` at most.
    var authoredScrollUntil: CFTimeInterval = 0
    var anchoredScrollTop: CGFloat?
    var retainedScrollTop: CGFloat?
    /// A content size a scroll to the top holds back (`holdsSize`), and when the one that runs began.
    var heldSize: CGSize?
    var toTopBegan: CFTimeInterval?
    var materialKind: String?
    var materialInteractive: Bool = false
    var materialTint: CGColor?
    var hiddenBeforePlacement = false
    var placementHidden = false
    var materialView: UIVisualEffectView?
    /// While a pull-down's menu has this invoker (`MenuButton`), its fill is
    /// painted here, which UIKit's stand-in draws, instead of on its layer.
    var lentFill: CAShapeLayer?
    /// The box's extension (`setExtension`, LLP 1123 D13), while its picture is mirrored past its border box.
    var boxExtension: BoxExtension?
    /// An image's mirror blurs (`MirrorBlurStore`), kept across its extension views while it holds its picture.
    var mirrorBlurs: MirrorBlurStore?
    /// The extension's outsets as last asked (`setExtension`), which it keeps while the box does not allow it.
    var extensionAsked = UIEdgeInsets.zero
    /// `glassGroup`'s view and a grouped glass's slot (`GlassGroup.swift`).
    var glassGroupView: GlassGroupView?
    var glassSlot: GlassSlot?
    var pendingScrollLeft: Double?
    var pendingScrollTop: Double?
    /// A `scrollZoom` written and not yet applied (`ScrollZoomIOS.swift`).
    var pendingZoom: Double?
    var pendingScrollTransfer = false
    var afterScrollAnimation: (() -> CGPoint?)?
    var lastScrollAsk: UInt64 = 0
    package var controlRide: CGFloat = 0
    /// A scroller under a route's bar (LLP 1075.003 Stage 3): the inset where
    /// `scrollTop` 0 lays its content out, with a large title open, as it last
    /// rested at its top; 0 for every other scroller.
    package var scrollOrigin: CGFloat = 0
    /// What the style last said of the scroll view's indicators and deceleration.
    weak var nativeScrollView: UIScrollView?
    weak var nativeScrollDelegate: (any UIScrollViewDelegate)?
    /// Content room implemented as native insets, not a smaller CSS viewport.
    var nativeScrollContentInsets = UIEdgeInsets.zero
    /// The status bar's and the home indicator's bands its scroll view
    /// reaches into past its box, inset by as much (LLP 1130 D3).
    var pageBand = UIEdgeInsets.zero
    /// The part of the band its scroll view's `contentInset` holds (LLP 1131 D2).
    package var bandInset = UIEdgeInsets.zero
    /// How far D13's reach outsets its scroll view past its box on each edge, as the kernel's
    /// terms give it (LLP 1123 D13); D14's writer holds the insets that go with it. Until the kernel
    /// gives one, the side reach the host gives it (`setSideReach`), whose insets are `sideInset`.
    var reach = UIEdgeInsets.zero
    /// Whether the kernel has given its reach (`setReach`), zero included: until then a grouped list reaches by its own
    /// rule (`GroupedListView.sideReach`).
    var reachGiven = false
    /// The kernel's terms for its scroller, which D14's writer writes it from (`NodeView.writeTerms`).
    var scrollTerms: ScrollTerms?
    /// The bottom inset a keyboard toolbar gives its scroll view (`KeyboardToolbarIOS.swift`).
    var keyboardInset: CGFloat = 0
    /// Room below its content while a revealed field at its end rests above content pinned over it (`PinnedRoom`), which
    /// D14's writer holds on the bottom edge (LLP 1116.008 D8).
    var pinnedRoom: CGFloat = 0
    /// A control bar over a scroller's content (LLP 1131 D3, D4): its sibling that holds the scroller, which
    /// it is placed above, and UIKit's edge effect.
    weak var bandOver: NodeView?
    var navigationPaint = NavigationPaintRole.sibling
    var edgeInteraction: AnyObject?
    var scrollportHolder: ScrollportHolder?
    var scrollWritten: UInt8?
    /// A hatched node whose hatch undoes its own additions: its row may be
    /// reused (LLP 1075.003.000.000 §8).
    var hatchReusable = false
    var readingAnchors: [(node: NodeView, y: CGFloat)] = []
    weak var activeReadingAnchor: NodeView?
    /// A plain scroller's anchor across a batch (`ScrollAnchoring.swift`).
    var scrollAnchor: (node: NodeView, y: CGFloat)?
    #if !os(tvOS)
    lazy var swipeFeedback = UISelectionFeedbackGenerator()
    #endif
}

extension NodeView {
    var authoredContainerType: UIAccessibilityContainerType? {
        if props["accessibilityRole"] == "group" { return .semanticGroup }
        if props["accessibilityRole"] == "list" { return .list }
        if kind == "native", authoredLabel != nil, presenter?.session?.natives.speaksForItself(self) == true {
            return .semanticGroup
        }
        return tableContainerType
    }
    var textMore: TextSpecs {
        if let specs { return specs }
        let made = TextSpecs(); specs = made
        return made
    }
    /// The words and style `textRaster` paints, which the paragraph's may
    /// have left behind since (`invalidateText` keeps the old pixels up).
    var textRasterSpec: Spec? { get { specs?.rasterSpec } set { if newValue != nil || specs != nil { textMore.rasterSpec = newValue } } }
    var cachedTextSpec: Spec? { get { specs?.cached } set { if newValue != nil || specs != nil { textMore.cached = newValue } } }
    var cachedTextSpecKey: TextSpecKey? { get { specs?.cachedKey } set { if newValue != nil || specs != nil { textMore.cachedKey = newValue } } }
    var cachedNeedsTint: Bool? { get { specs?.needsTint } set { if newValue != nil || specs != nil { textMore.needsTint = newValue } } }
    var cachedTextHeadroom: Float? { get { specs?.headroom } set { if newValue != nil || specs != nil { textMore.headroom = newValue } } }
    var textRaster: TextInk? { get { specs?.raster } set { if newValue != nil || specs != nil { textMore.raster = newValue } } }
    var textRasterLayer: CALayer? { get { specs?.rasterLayer } set { if newValue != nil || specs != nil { textMore.rasterLayer = newValue } } }
    var textBoxLayer: TextBoxLayer? { get { specs?.rasterBox } set { if newValue != nil || specs != nil { textMore.rasterBox = newValue } } }
    var textRasterFrame: CGRect { get { specs?.rasterFrame ?? .zero } set { if newValue != .zero || specs != nil { textMore.rasterFrame = newValue } } }
    var textRasterScale: CGFloat { get { specs?.rasterScale ?? 1 } set { if newValue != 1 || specs != nil { textMore.rasterScale = newValue } } }
    var flowShapes: [TextFlowShape] { get { specs?.flowShapes ?? [] } set { if !newValue.isEmpty || specs != nil { textMore.flowShapes = newValue } } }
    var cachedTextLayout: (width: CGFloat, paragraph: Paragraph)? { get { specs?.layout } set { if newValue != nil || specs != nil { textMore.layout = newValue } } }

    var asideMade: NodeAside {
        if let aside { return aside }
        let made = NodeAside(); aside = made
        return made
    }
    /// `translate`: its lengths, and its percentages of the box (chess diary #4).
    var translatePx: CGPoint { get { aside?.translatePx ?? .zero } set { if newValue != .zero || aside != nil { asideMade.translatePx = newValue } } }
    var translatePercent: CGPoint { get { aside?.translatePercent ?? .zero } set { if newValue != .zero || aside != nil { asideMade.translatePercent = newValue } } }
    package var scale: CGPoint { get { aside?.scale ?? CGPoint(x: 1, y: 1) } set { if newValue != CGPoint(x: 1, y: 1) || aside != nil { asideMade.scale = newValue } } }
    var rotationAxis: [Double] { get { aside?.rotationAxis ?? [0, 0, 0] } set { if newValue != [0, 0, 0] || aside != nil { asideMade.rotationAxis = newValue } } }
    package var rotate: CGFloat { get { aside?.rotate ?? 0 } set { if newValue != 0 || aside != nil { asideMade.rotate = newValue } } }
    /// A scroll container's content extent (the `content` op), before the
    /// axes that do not scroll are held to the box.
    package var content: CGSize { get { aside?.content ?? .zero } set { if newValue != .zero || aside != nil { asideMade.content = newValue } } }
    /// Scrollable overflow origin before the node's own origin (`content` op `x`, `y`, <= 0).
    package var contentOrigin: CGPoint { get { aside?.contentOrigin ?? .zero } set { if newValue != .zero || aside != nil { asideMade.contentOrigin = newValue } } }
    package var fitContentHeight: CGFloat? { get { aside?.fitContentHeight } set { if newValue != nil || aside != nil { asideMade.fitContentHeight = newValue } } }
    /// An image node's picture, once loaded (decoded off the main thread),
    /// the source it came from, and which load is current: a completion
    /// from an older load, or for a view that was destroyed, is dropped.
    package var buttonRasterView: UInt32? { get { aside?.buttonRasterView } set { if newValue != nil || aside != nil { asideMade.buttonRasterView = newValue } } }
    package var image: UIImage? { get { aside?.image } set { if newValue != nil || aside != nil { asideMade.image = newValue } } }
    package var raster: (any ImageLease)? {
        get { aside?.raster }
        set {
            if newValue != nil || aside != nil { asideMade.raster = newValue }
            if newValue == nil { aside?.displayedSource = nil; presenter?.session?.rasters?.rasterCleared(id) }
            if newValue == nil, let l = imageLayer { l.removeFromSuperlayer(); imageLayer = nil }
            // An extension's mirror shows the picture as well (`placeMirror`)
            if newValue == nil { (boxExtension?.view as? ExtensionView)?.dropPicture() }
            // Its picture let go, its blurs go too: they hold its pixels
            if newValue == nil { extras?.mirrorBlurs = nil }
            if isNativeButton { presenter?.controls.refreshRaster(self) }
        }
    }
    /// An image's pixels as a sublayer's contents (`applyImageLayer`).
    package var imageLayer: CALayer? { get { aside?.imageLayer } set { if newValue != nil || aside != nil { asideMade.imageLayer = newValue } } }
    package var imageSource: String? { get { aside?.imageSource } set { if newValue != nil || aside != nil { asideMade.imageSource = newValue } } }
    package var displayedSource: String? { get { aside?.displayedSource } set { if newValue != nil || aside != nil { asideMade.displayedSource = newValue } } }
    package var loadGeneration: Int { get { aside?.loadGeneration ?? 0 } set { if newValue != 0 || aside != nil { asideMade.loadGeneration = newValue } } }
    var paintGhosts: Int { get { aside?.paintGhosts ?? 0 } set { if newValue != 0 || aside != nil { asideMade.paintGhosts = newValue } } }
    var ghostParent: NodeView? { get { aside?.ghostParent } set { if newValue != nil || aside != nil { asideMade.ghostParent = newValue } } }
    /// A picture a bar item's face draws (`BadgeFace`): shown, though the
    /// header that holds it is hidden while the bar stands for it.
    package var drawnByBar: Bool { get { aside?.drawnByBar ?? false } set { if newValue || aside != nil { asideMade.drawnByBar = newValue } } }

    var more: NodeExtras {
        if let extras { return extras }
        let made = NodeExtras(); extras = made
        return made
    }
    var nativeActiveRefusals: [String: String] {
        get { extras?.nativeActiveRefusals ?? [:] }
        set { if !newValue.isEmpty || extras != nil { more.nativeActiveRefusals = newValue } }
    }
    var inlinePressed: UInt32? { get { extras?.inlinePressed } set { if newValue != nil || extras != nil { more.inlinePressed = newValue } } }
    package var pressContact: PressContact? { get { extras?.pressContact } set { if newValue != nil || extras != nil { more.pressContact = newValue } } }
    var linkPressed: String? { get { extras?.linkPressed } set { if newValue != nil || extras != nil { more.linkPressed = newValue } } }
    var svgPressed: UInt32? { get { extras?.svgPressed } set { if newValue != nil || extras != nil { more.svgPressed = newValue } } }
    package var clipPath: CGPath? { get { extras?.clipPath } set { if newValue != nil || extras != nil { more.clipPath = newValue } } }
    var clipRule: CGPathFillRule { get { extras?.clipRule ?? .winding } set { if newValue != .winding || extras != nil { more.clipRule = newValue } } }
    var fieldInCell: Bool { get { extras?.fieldInCell ?? false } set { if newValue || extras != nil { more.fieldInCell = newValue } } }
    var paintMore: NodePaintExtras {
        if let paintExtras { return paintExtras }
        let made = NodePaintExtras(); paintExtras = made
        return made
    }
    var boxFill: CALayer? { get { paintExtras?.boxFill } set { if newValue != nil || paintExtras != nil { paintMore.boxFill = newValue } } }
    var boxGradient: CAGradientLayer? { get { paintExtras?.boxGradient } set { if newValue != nil || paintExtras != nil { paintMore.boxGradient = newValue } } }
    var boxPattern: (any GradientPatterning)? { get { paintExtras?.boxPattern } set { if newValue != nil || paintExtras != nil { paintMore.boxPattern = newValue } } }
    var aimedGradient: AimedGradient? { get { paintExtras?.aimedGradient } set { if newValue != nil || paintExtras != nil { paintMore.aimedGradient = newValue } } }
    var shadowCaster: ShadowCaster? { get { paintExtras?.shadowCaster } set { if newValue != nil || paintExtras != nil { paintMore.shadowCaster = newValue } } }
    var insetCaster: InsetShadowCaster? { get { paintExtras?.insetCaster } set { if newValue != nil || paintExtras != nil { paintMore.insetCaster = newValue } } }
    package var hasSvgScene: Bool { get { paintExtras?.hasSvgScene ?? false } set { if newValue || paintExtras != nil { paintMore.hasSvgScene = newValue } } }
    package var clipBox: PlainView? { get { extras?.clipBox } set { if newValue != nil || extras != nil { more.clipBox = newValue } } }
    var layoutOffset: CGPoint { get { extras?.layoutOffset ?? .zero } set { if newValue != .zero || extras != nil { more.layoutOffset = newValue } } }
    package var stickyOffset: CGPoint { get { extras?.stickyOffset ?? .zero } set { if newValue != .zero || extras != nil { more.stickyOffset = newValue } } }
    var zoomFactor: CGFloat { get { extras?.zoomFactor ?? 1 } set { if newValue != 1 || extras != nil { more.zoomFactor = newValue } } }
    var zoomShift: CGPoint { get { extras?.zoomShift ?? .zero } set { if newValue != .zero || extras != nil { more.zoomShift = newValue } } }
    package var authoredAccentTint: UIColor? { get { extras?.authoredAccentTint } set { if newValue != nil || extras != nil { more.authoredAccentTint = newValue } } }
    /// How far a keyboard toolbar rides up with the keyboard (KeyboardToolbarIOS).
    var keyboardLift: CGFloat { get { extras?.keyboardLift ?? 0 } set { if newValue != 0 || extras != nil { more.keyboardLift = newValue } } }
    var layoutResize: CGSize { get { extras?.layoutResize ?? .zero } set { if newValue != .zero || extras != nil { more.layoutResize = newValue } } }
    var surface: SurfaceLayer? { get { extras?.surface } set { if newValue != nil || extras != nil { more.surface = newValue } } }
    var layoutPanRecognizer: UIPanGestureRecognizer? { get { extras?.layoutPanRecognizer } set { if newValue != nil || extras != nil { more.layoutPanRecognizer = newValue } } }
    var layoutPanOrigin: CGPoint? { get { extras?.layoutPanOrigin } set { if newValue != nil || extras != nil { more.layoutPanOrigin = newValue } } }
    var swipeRecognizer: UIPanGestureRecognizer? { get { extras?.swipeRecognizer } set { if newValue != nil || extras != nil { more.swipeRecognizer = newValue } } }
    var swipeDownX: CGFloat? { get { extras?.swipeDownX } set { if newValue != nil || extras != nil { more.swipeDownX = newValue } } }
    var swipeArmed: Bool { get { extras?.swipeArmed ?? false } set { if newValue || extras != nil { more.swipeArmed = newValue } } }
    var swipeHold: SwipeHold? { get { extras?.swipeHold } set { if newValue != nil || extras != nil { more.swipeHold = newValue } } }
    var discreteSwipe: UISwipeGestureRecognizer? { get { extras?.discreteSwipe } set { if newValue != nil || extras != nil { more.discreteSwipe = newValue } } }
    package var heightRecognizer: UIPanGestureRecognizer? { get { extras?.heightRecognizer } set { if newValue != nil || extras != nil { more.heightRecognizer = newValue } } }
    package var heightHold: DragInput? { get { extras?.heightHold } set { if newValue != nil || extras != nil { more.heightHold = newValue } } }
    package var reorderPan: UIPanGestureRecognizer? { get { extras?.reorderPan } set { if newValue != nil || extras != nil { more.reorderPan = newValue } } }
    package var reorderPress: UILongPressGestureRecognizer? { get { extras?.reorderPress } set { if newValue != nil || extras != nil { more.reorderPress = newValue } } }
    package var reorderHold: AnyObject? { get { extras?.reorderHold } set { if newValue != nil || extras != nil { more.reorderHold = newValue } } }
    package var reorderOrigin: CGPoint { get { extras?.reorderOrigin ?? .zero } set { if newValue != .zero || extras != nil { more.reorderOrigin = newValue } } }
    package var transformRecognizer: UIPanGestureRecognizer? { get { extras?.transformRecognizer } set { if newValue != nil || extras != nil { more.transformRecognizer = newValue } } }
    package var transformHold: DragInput? { get { extras?.transformHold } set { if newValue != nil || extras != nil { more.transformHold = newValue } } }
    package var transformContact: TransformPinchContact? { get { extras?.transformContact } set { if newValue != nil || extras != nil { more.transformContact = newValue } } }
    var passingTouch: UITouch? { get { extras?.passingTouch } set { if newValue != nil || extras != nil { more.passingTouch = newValue } } }
    /// A projection's transform over its layout (PresenterIOS), identity for every other node.
    package var contextTransform: CGAffineTransform {
        get { extras?.contextTransform ?? .identity }
        set {
            if !newValue.isIdentity || extras != nil { more.contextTransform = newValue }
            if newValue.isIdentity { presenter?.contextNodes.remove(id) } else { presenter?.contextNodes.insert(id) }
        }
    }
    /// While it flies as a shared element (LLP 1013.000 D4): where its image is drawn.
    package var flightLook: FlightLook? { get { extras?.flightLook } set { if newValue != nil || extras != nil { more.flightLook = newValue } } }
    /// LLP 1093 D7: fragments or columns.
    package var columnRecord: ColumnRecord? { get { extras?.columnRecord } set { if newValue != nil || extras != nil { more.columnRecord = newValue } } }
    var columnRulesLayer: CALayer? { get { extras?.columnRulesLayer } set { if newValue != nil || extras != nil { more.columnRulesLayer = newValue } } }
    var liveText: String? { get { extras?.liveText } set { if newValue != nil || extras != nil { more.liveText = newValue } } }
    var swipeOrigin: Double { get { extras?.swipeOrigin ?? 0 } set { if newValue != 0 || extras != nil { more.swipeOrigin = newValue } } }
    var contextRecognizer: UILongPressGestureRecognizer? { get { extras?.contextRecognizer } set { if newValue != nil || extras != nil { more.contextRecognizer = newValue } } }
    var doubleRecognizer: UITapGestureRecognizer? { get { extras?.doubleRecognizer } set { if newValue != nil || extras != nil { more.doubleRecognizer = newValue } } }
    #if os(iOS)
    /// A `portal` mover's relay to its declaration's listeners (`syncPortalRelay`).
    var portalRelay: MountRelay? { get { extras?.portalRelay } set { if newValue != nil || extras != nil { more.portalRelay = newValue } } }
    #endif
    #if !os(tvOS)
    var hoverRecognizer: UIHoverGestureRecognizer? { get { extras?.hoverRecognizer } set { if newValue != nil || extras != nil { more.hoverRecognizer = newValue } } }
    var lookHoverRecognizer: UIHoverGestureRecognizer? { get { extras?.lookHoverRecognizer } set { if newValue != nil || extras != nil { more.lookHoverRecognizer = newValue } } }
    #endif
    package var textArea: UITextView? { get { extras?.textArea } set { if newValue != nil || extras != nil { more.textArea = newValue } } }
    package var field: UITextField? { get { extras?.field } set { if newValue != nil || extras != nil { more.field = newValue } } }
    /// An `input` whose field waits for its closed box (`makeWaitingField`).
    var fieldWaits: Bool { get { extras?.fieldWaits ?? false } set { if newValue || extras != nil { more.fieldWaits = newValue } } }
    /// UIKit's field standing in for this one while it shows: the bar's
    /// search field (`HeaderSearch`), a prompt's (`PromptField`). The bar's is
    /// read from its search at each use: UIKit can give the bar another field
    /// as the split's columns move.
    package var headerField: UITextField? {
        get {
            #if os(iOS)
            if let search = extras?.headerSearch { return search.shownField }
            #endif
            return extras?.headerField
        }
        set { if newValue != nil || extras != nil { more.headerField = newValue } }
    }
    #if os(iOS)
    /// The bar's search this field is (`HeaderSearch.field`).
    package var headerSearch: (any BarSearch)? { get { extras?.headerSearch } set { if newValue != nil || extras != nil { more.headerSearch = newValue } } }
    #endif
    var selectionField: UITextField? { headerField ?? field }
    /// The editor's text as the app was last told it; nil once the app has set the value since (`FieldComposition.swift`).
    package var toldText: String? { get { extras?.toldText } set { if newValue != nil || extras != nil { more.toldText = newValue } } }
    var pendingFiltered: Bool { get { extras?.pendingFiltered ?? false } set { if newValue || extras != nil { more.pendingFiltered = newValue } } }
    /// A `value` that arrived while text was marked, applied when the composition ends.
    var pendingValue: String? { get { extras?.pendingValue } set { if newValue != nil || extras != nil { more.pendingValue = newValue } } }
    package var video: (any VideoPlaying)? { get { extras?.video } set { if newValue != nil || extras != nil { more.video = newValue } } }
    package var web: UIView? { get { extras?.web } set { if newValue != nil || extras != nil { more.web = newValue } } }
    package var metal: MetalView? { get { extras?.metal } set { if newValue != nil || extras != nil { more.metal = newValue } } }
    package var canvasInput: CanvasInput? { get { extras?.canvasInput } set { if newValue != nil || extras != nil { more.canvasInput = newValue } } }
    package var overlay: PlainView? { get { extras?.overlay } set { if newValue != nil || extras != nil { more.overlay = newValue } } }
    package var needsCapture: Bool { get { extras?.needsCapture ?? false } set { if newValue || extras != nil { more.needsCapture = newValue } } }
    package var paintedThisTurn: Bool { get { extras?.paintedThisTurn ?? false } set { if newValue || extras != nil { more.paintedThisTurn = newValue } } }
    /// A canvas child its surface places: the surface draws it, and UIKit
    /// does not (`NodeLayer.drawnElsewhere`). What reads UIKit's drawing, and
    /// focus, which would find it at its own box, skip it.
    package var drawnBySurface: Bool { placement != nil }
    package var placement: [Double]? {
        get { extras?.placement }
        set {
            if newValue != nil || extras != nil { more.placement = newValue }
            if newValue != nil { Self.placedViews.add(self) }
            (layer as? NodeLayer)?.drawnElsewhere = newValue != nil
        }
    }
    /// It became transparent or stopped being: a canvas whose children it is
    /// among lists them for accessibility again (`readPlacements`), after
    /// the capture that brings its next frame, as UIKit's own walk would see
    /// the change at once.
    func transparencyChanged() {
        guard let overlay = superview, let canvas = overlay.canvasOverlayOwner else { return }
        canvas.needsCapture = true
        canvases?.scheduleCapture()
    }
    /// Its filter's pixels or layer effect changed: its canvas captures again.
    func filterPublished() {
        guard let canvas = canvasAbove else { return }
        canvas.needsCapture = true
        canvases?.scheduleCapture()
    }
    /// A filtered box's picture (`BoxFilter`), which stands beside the box,
    /// not in it: what shows it on screen, and what a capture draws.
    package var filterPicture: CALayer? { boxFilter.flatMap { $0.casts || $0.picture.superlayer == nil ? nil : $0.picture } }
    /// The picture shown as the box is: hidden with it, and while the box is
    /// placed, when only its surface shows it. Called once a placement's
    /// fields are all set (`readPlacements`), and as the box leaves one.
    package func followPlacement() {
        guard let picture = filterPicture else { return }
        let hidden = isHidden || drawnBySurface
        if picture.isHidden != hidden { CATransaction.begin(); CATransaction.setDisableActions(true); picture.isHidden = hidden; CATransaction.commit() }
    }
    package var symbolView: UIImageView? { get { extras?.symbolView } set { if newValue != nil || extras != nil { more.symbolView = newValue } } }
    var symbolFound: Bool { get { extras?.symbolFound ?? false } set { if newValue || extras != nil { more.symbolFound = newValue } } }
    var symbolKey: String? { get { extras?.symbolKey } set { if newValue != nil || extras != nil { more.symbolKey = newValue } } }
    var symbolRefusal: String? { get { extras?.symbolRefusal } set { if newValue != nil || extras != nil { more.symbolRefusal = newValue } } }
    /// A grouped list's custom row's leading symbol, drawn as UIKit's list
    /// draws a cell's image (`GroupedCustomRowsIOS.swift`).
    package var listSymbol: Bool { get { extras?.listSymbol ?? false } set { guard newValue != listSymbol else { return }; more.listSymbol = newValue; symbolKey = nil; updateSymbol() } }
    /// What a grouped list's custom row presses (`GroupedCustomRowsIOS.swift`):
    /// a list cell, which UIKit gives the button trait whatever it opens, so
    /// a `link` row is a button to VoiceOver there, as a hand-built cell is.
    package var listRow: Bool {
        get { extras?.listRow ?? false }
        set {
            guard newValue != listRow else { return }
            more.listRow = newValue
            guard actsAsButton, props["accessibilityRole"] == "link" else { return }
            accessibilityTraits.insert(newValue ? .button : .link); accessibilityTraits.remove(newValue ? .link : .button)
        }
    }
    var focusRing: CAShapeLayer? { get { extras?.focusRing } set { if newValue != nil || extras != nil { more.focusRing = newValue } } }
    var focusVisible: Bool { get { extras?.focusVisible ?? false } set { if newValue || extras != nil { more.focusVisible = newValue } } }
    var scrollEventQueued: Bool { get { extras?.scrollEventQueued ?? false } set { if newValue || extras != nil { more.scrollEventQueued = newValue } } }
    var lastScrollEvent: [Double] { get { extras?.lastScrollEvent ?? [] } set { if !newValue.isEmpty || extras != nil { more.lastScrollEvent = newValue } } }
    var dispatchingScrollEvent: Bool { get { extras?.dispatchingScrollEvent ?? false } set { if newValue || extras != nil { more.dispatchingScrollEvent = newValue } } }
    var scrollEnd: ScrollEnd? { get { extras?.scrollEnd } set { if newValue != nil || extras != nil { more.scrollEnd = newValue } } }
    var beforeLayoutScroll: (offset: CGPoint, topInset: CGFloat, leftInset: CGFloat, room: CGFloat)? { get { extras?.beforeLayoutScroll } set { if newValue != nil || extras != nil { more.beforeLayoutScroll = newValue } } }
    var hiddenScroll: CGPoint? { get { extras?.hiddenScroll } set { if newValue != nil || extras != nil { more.hiddenScroll = newValue } } }
    var followedScroll: (top: CGFloat, end: Bool, start: Bool, port: CGFloat)? { get { extras?.followedScroll } set { if newValue != nil || extras != nil { more.followedScroll = newValue } } }
    var followingEndAnimated: Bool { get { extras?.followingEndAnimated ?? false } set { if newValue || extras != nil { more.followingEndAnimated = newValue } } }
    var followsEndAfterInteraction: Bool { get { extras?.followsEndAfterInteraction ?? false } set { if newValue || extras != nil { more.followsEndAfterInteraction = newValue } } }
    /// A smooth `scrollTop` write is running: the app's scroll, which the end-follow leaves alone (LLP 1070.000 §15).
    var authoredScrollAnimating: Bool {
        get { (extras?.authoredScrollUntil ?? 0) > CACurrentMediaTime() }
        set { if newValue || extras != nil { more.authoredScrollUntil = newValue ? CACurrentMediaTime() + ElementScrolls.revealBound : 0 } }
    }
    var anchoredScrollTop: CGFloat? { get { extras?.anchoredScrollTop } set { if newValue != nil || extras != nil { more.anchoredScrollTop = newValue } } }
    var retainedScrollTop: CGFloat? { get { extras?.retainedScrollTop } set { if newValue != nil || extras != nil { more.retainedScrollTop = newValue } } }
    var heldSize: CGSize? { get { extras?.heldSize } set { if newValue != nil || extras != nil { more.heldSize = newValue } } }
    var toTopBegan: CFTimeInterval? { get { extras?.toTopBegan } set { if newValue != nil || extras != nil { more.toTopBegan = newValue } } }
    var materialKind: String? { get { extras?.materialKind } set { if newValue != nil || extras != nil { more.materialKind = newValue } } }
    var glassGroupView: GlassGroupView? { get { extras?.glassGroupView } set { if newValue != nil || extras != nil { more.glassGroupView = newValue } } }
    var glassSlot: GlassSlot? { get { extras?.glassSlot } set { if newValue != nil || extras != nil { more.glassSlot = newValue } } }
    var materialInteractive: Bool { get { extras?.materialInteractive ?? false } set { if newValue || extras != nil { more.materialInteractive = newValue } } }
    var materialTint: CGColor? { get { extras?.materialTint } set { if newValue != nil || extras != nil { more.materialTint = newValue } } }
    var readingAnchors: [(node: NodeView, y: CGFloat)] {
        get { extras?.readingAnchors ?? [] }
        set { if !newValue.isEmpty || extras != nil { more.readingAnchors = newValue } }
    }
    var activeReadingAnchor: NodeView? {
        get { extras?.activeReadingAnchor }
        set { if newValue != nil || extras != nil { more.activeReadingAnchor = newValue } }
    }
    var scrollAnchor: (node: NodeView, y: CGFloat)? {
        get { extras?.scrollAnchor }
        set { if newValue != nil || extras != nil { more.scrollAnchor = newValue } }
    }
    #if !os(tvOS)
    var swipeFeedback: UISelectionFeedbackGenerator { more.swipeFeedback }
    #endif
}
extension NodeView {
    package var controlRide: CGFloat { get { extras?.controlRide ?? 0 } set { if newValue != 0 || extras != nil { more.controlRide = newValue } } }
    package var scrollOrigin: CGFloat { get { extras?.scrollOrigin ?? 0 } set { if newValue != 0 || extras != nil { more.scrollOrigin = newValue } } }
    /// Asked when UIKit's scroll animation on its scroller ends (`scrollViewDidEndScrollingAnimation`), once: where
    /// the scroll goes on to, or nil where it ends. A drag, a reveal or another write drops it.
    package var afterScrollAnimation: (() -> CGPoint?)? { get { extras?.afterScrollAnimation } set { if newValue != nil || extras != nil { more.afterScrollAnimation = newValue } } }
    /// When the app last asked its scroller to move, on the presenter's count (`scrollAskCount`): a `scrollTop` or
    /// `scrollLeft` write, or a `scrollIntoView` of something inside it. A host default that would move it gives way
    /// to an ask made after the press it answers began (LLP 1070.000 §2.6).
    package var lastScrollAsk: UInt64 { extras?.lastScrollAsk ?? 0 }
    func askedToScroll() {
        guard let presenter else { return }
        presenter.scrollAskCount &+= 1
        more.lastScrollAsk = presenter.scrollAskCount
    }
    var scrollWritten: UInt8? { get { extras?.scrollWritten } set { if newValue != nil || extras != nil { more.scrollWritten = newValue } } }
    package var hatchReusable: Bool { get { extras?.hatchReusable ?? false } set { if newValue || extras != nil { more.hatchReusable = newValue } } }
    package var navigationPaint: NavigationPaintRole { get { extras?.navigationPaint ?? .sibling } set { if newValue != .sibling || extras != nil { more.navigationPaint = newValue } } }
    /// Where CSS's `scrollTop` 0 is in UIKit's offsets: past the scroller's
    /// top inset when UIKit insets it — a collapsing title's bar, or the bar
    /// over a route's bottom-edge scroller (`reachBottom`), which stays
    /// UIKit's to inset once the title collapses another: the scrollport's
    /// top is the bar's bottom, whatever its height (UIKit keeps the offset
    /// plus that inset fixed while the title collapses), or past native content room. A scroll view D14's writer holds
    /// has it past its adjusted inset, against which the writer keeps `scrollTop` as it writes (`ScrollInsetsIOS.write`),
    /// so a change of its reach alone, before the writer writes the inset that goes with it, keeps the offset.
    package func scrollTopInset(_ sv: UIScrollView) -> CGFloat {
        let base = sv.writerHolds || scrollOrigin > 0 || sv.contentInsetAdjustmentBehavior != .never
            ? sv.adjustedContentInset.top : (extras?.nativeScrollContentInsets.top ?? 0) + bandInset.top
        return base - ((sv as? ScrollView)?.contentShift.y ?? 0)
    }
    /// Its page band (`NodeExtras.pageBand`), zero for most.
    package var pageBand: UIEdgeInsets { extras?.pageBand ?? .zero }
    /// Its reach (`NodeExtras.reach`).
    package var reach: UIEdgeInsets { extras?.reach ?? .zero }
    /// Its extension (`setExtension`), nil while its picture is not mirrored.
    package var boxExtension: BoxExtension? { extras?.boxExtension }
    /// The scroll view that scrolls its overflow other than its own (`NodeExtras.pageScroller`).
    var pageScroller: UIScrollView? {
        get { extras?.pageScroller }
        set { if newValue !== pageScroller { more.pageScroller = newValue } }
    }
    /// Whether the kernel has given its reach (`NodeExtras.reachGiven`).
    package var reachGiven: Bool { extras?.reachGiven ?? false }
    /// Whether it reaches past its top or bottom.
    var reachesDown: Bool { reach.top > 0 || reach.bottom > 0 }
    /// A scroll view that comes or goes reaches no band, and has no reach, until asked (LLP 1130 D3, LLP 1123 D13).
    func forgetReach() {
        guard let extras, pageBand != .zero || bandInset != .zero || reach != .zero || reachGiven else { return }
        (extras.pageBand, extras.bandInset, extras.reach, extras.reachGiven) = (.zero, .zero, .zero, false)
    }
    /// How far its scroll view lies past its box on each edge: its page band's top and bottom, or
    /// its reach, whichever is larger, the page band reaching no side. A grouped list's collection
    /// also lies over its list's own sides (`scrollFrame(for:)`).
    package var scrollOutset: UIEdgeInsets {
        let band = pageBand, reach = reach
        return UIEdgeInsets(top: max(band.top, reach.top), left: reach.left, bottom: max(band.bottom, reach.bottom), right: reach.right)
    }
    /// The part of each of `sv`'s insets it draws its content through (LLP 1123 D13, LLP 1130 D3): with reach, the smaller
    /// of how far it lies past its box (`scrollOutset`) and its inset less native content room (`scrollPortInsets`), never
    /// below zero; on a top and bottom with none, the page band, which counts whole as it lands, while the inset holding
    /// it may still lag. A windowed list counts it as port and as padding before its first row and after its last, and the
    /// rest of the inset narrows its port.
    package func scrollDrawnThrough(_ sv: UIScrollView) -> UIEdgeInsets {
        guard reach != .zero else { return pageBand }
        let o = scrollOutset, a = scrollPortInsets(sv)
        let t = { (o: CGFloat, a: CGFloat) in max(0, min(o, a)) }
        return UIEdgeInsets(top: reachesDown ? t(o.top, a.top) : pageBand.top, left: t(o.left, a.left),
                            bottom: reachesDown ? t(o.bottom, a.bottom) : pageBand.bottom, right: t(o.right, a.right))
    }
    /// The outset a scroll event counts into CSS's scroll position: all of it but what the scroll view's own layout
    /// consumes of a side reach (`BandConsumer`), across which its content stays put, as a grouped list's cards do.
    package var reportedScrollOutset: UIEdgeInsets {
        var o = scrollOutset
        guard o.left > 0 || o.right > 0 else { return o }
        if let consumed = (scrollView as? BandConsumer)?.consumedBand {
            o.left -= min(o.left, consumed[3])
            o.right -= min(o.right, consumed[1])
        }
        return o
    }
    /// Where CSS's `scrollLeft` 0 is in UIKit's offsets: past the scroller's left inset when UIKit
    /// insets it, or past native content room and its side reach, as `scrollTopInset` is for `scrollTop`.
    package func scrollLeftInset(_ sv: UIScrollView) -> CGFloat {
        let base = sv.writerHolds || sv.contentInsetAdjustmentBehavior != .never
            ? sv.adjustedContentInset.left : (extras?.nativeScrollContentInsets.left ?? 0) + sideInset.left
        return base - ((sv as? ScrollView)?.contentShift.x ?? 0)
    }
    package var bandInset: UIEdgeInsets { extras?.bandInset ?? .zero }
    var bandOver: NodeView? { get { extras?.bandOver } set { if newValue != nil || extras != nil { more.bandOver = newValue } } }
    var edgeInteraction: AnyObject? { get { extras?.edgeInteraction } set { if newValue != nil || extras != nil { more.edgeInteraction = newValue } } }
    /// The view holding its bars on its scrollport, over its scroll view (`ScrollportBars`, LLP 1123 D12).
    package var scrollportHolder: ScrollportHolder? { get { extras?.scrollportHolder } set { if newValue != nil || extras != nil { more.scrollportHolder = newValue } } }
    /// Whether a touch at `point` can reach this box's children. Overflow
    /// that is not visible clips them at the padding edge (CSS Overflow 3
    /// §3), so a touch on the border is the box's own, as a browser hit-tests
    /// it. A scroller's border is its scroll view's, which takes the touch
    /// for its pan.
    func reachesChildren(at point: CGPoint) -> Bool {
        let x = (style["overflow_x"]?.string ?? "visible") != "visible", y = (style["overflow_y"]?.string ?? "visible") != "visible"
        guard x || y, scrollView == nil else { return true }
        if clipsOneAxis { return oneAxisClipContains(point) }
        let uniform = number("border_width")
        let widths = ["top", "right", "bottom", "left"].map { number("border_width_" + $0, uniform) }
        let box = surface?.frame ?? bounds
        if x && y { return innerOutline(widths, in: box).contains(point) }
        return x ? point.x >= box.minX + widths[3] && point.x <= box.maxX - widths[1]
            : point.y >= box.minY + widths[0] && point.y <= box.maxY - widths[2]
    }
    /// Its scroll view's frame: its bounds, and the band or reach past them.
    package var scrollFrame: CGRect { scrollFrame(for: scrollView) }
    /// The frame of `sv`, its scroll view now or one it is placing: its bounds and `scrollOutset` past them, and, until
    /// the kernel gives a reach, the sides a grouped list's collection lies over by its list's own rule
    /// (`GroupedScroller.ownSides`), so every writer of that frame keeps them and nothing that reads `reach` sees them.
    package func scrollFrame(for sv: UIScrollView?) -> CGRect {
        let o = scrollOutset, sides = reachGiven ? .zero : (sv as? GroupedScroller)?.ownSides ?? .zero
        return bounds.inset(by: UIEdgeInsets(top: -o.top, left: -o.left - sides.left, bottom: -o.bottom, right: -o.right - sides.right))
    }
    /// Native padding, footer space, and D14's temporary reveal room (`pinnedRoom`) are content-only,
    /// moving the scroll range without shrinking the scrollport (LLP 1123, "The writer").
    package func scrollPortInsets(_ sv: UIScrollView) -> UIEdgeInsets {
        let inset = sv.adjustedContentInset, content = extras?.nativeScrollContentInsets ?? .zero
        let room = extras?.pinnedRoom ?? 0
        return UIEdgeInsets(top: inset.top - content.top, left: inset.left - content.left,
                            bottom: inset.bottom - content.bottom - room, right: inset.right - content.right)
    }
    /// Its scrollport in `sv`'s bounds: `sv` less those insets, empty where they overlap (CSS's `clientWidth` and
    /// `clientHeight` never go below zero).
    func scrollPort(_ sv: UIScrollView) -> CGRect {
        let b = sv.bounds, p = scrollPortInsets(sv)
        return CGRect(x: b.minX + min(p.left, b.width), y: b.minY + min(p.top, b.height),
                      width: max(0, b.width - p.left - p.right), height: max(0, b.height - p.top - p.bottom))
    }
    /// The least content height UIKit takes: the box, or for a scroller
    /// UIKit insets, the port between the insets the kernel lays its content
    /// out in (LLP 1116.000 D1.2), so a page shorter than that port does not
    /// scroll by the bar and the home indicator, as a table view's does not.
    /// A keyboard toolbar's inset leaves the port too: a short transcript
    /// rises only by what the keyboard would cover of its rows, as a
    /// collection view's does, not by the whole keyboard.
    package func scrollFloor(_ sv: UIScrollView) -> CGFloat {
        let keyboard = extras?.keyboardInset ?? 0
        let o = scrollOutset
        guard case .inset(let top, let bottom)? = presenter?.navigation.covers[id] else { return max(0, sv.bounds.height - o.top - o.bottom - keyboard) }
        return max(0, sv.bounds.height - top - bottom - o.top - o.bottom - keyboard)
    }
    /// The least content width UIKit takes: the box's width, the scroll view's less its side reach.
    package func scrollFloorWidth(_ sv: UIScrollView) -> CGFloat {
        let o = scrollOutset
        return max(0, sv.bounds.width - o.left - o.right)
    }
}
extension UIColor {
    /// LLP 1115 D2: what an unset background is, the platform's —
    /// `systemBackground` (tvOS has none; white stands in) — or the theme's
    /// where it replaces the page's ground (LLP 1095 D4).
    /// `view`'s presenter's theme (LLP 1121 stage 5).
    package static func platformBackground(in view: UIView?) -> UIColor {
        #if os(tvOS)
        return ThemeRoles.color("background", in: view) ?? ThemeRoles.color("Canvas", in: view, or: .white)
        #else
        return ThemeRoles.color("background", in: view) ?? ThemeRoles.color("Canvas", in: view, or: .systemBackground)
        #endif
    }
}
extension NodeView {
    /// Whether this is the ground of a split's sidebar beside its detail, the list column's
    /// route or a list in it, on the background the compiler gave it, its author having written
    /// none: UIKit's sidebar material is that ground, as a hand-built split clears its lists
    /// there (LLP 1127 D3).
    package var groundIsSidebar: Bool {
        #if os(iOS)
        guard kind == "list" || props["navigationKey"] != nil, !wrote("background_color") else { return false }
        return presenter?.navigation.sidebarMaterial(self) == true
        #else
        return false
        #endif
    }
    /// Paint the box again, its layer and what it draws itself, after its ground changed
    /// (`groundIsSidebar`).
    package func groundChanged() {
        applyBoxLayer()
        setNeedsDisplay()
    }
    /// Whether this is a modal route on the system background the compiler
    /// gave it (LLP 1116.009 D3), its author having said none: on iOS that
    /// ground is its sheet's surface, which the presentation paints
    /// (`ModalController.paintSurface`), so that below its large detent the
    /// sheet is UIKit's glass (LLP 1141.001 D3).
    package var groundIsSheets: Bool {
        #if os(iOS)
        guard NavigationRules.sheetLike(props["navigationPresentation"]), !wrote("background_color"),
              case .object(let o)? = style["background_color"] else { return false }
        return o["sys"]?.string == "systemBackgroundColor"
        #else
        return false
        #endif
    }
    /// Whether this is the first root of a document D1 fits inside the session view's safe area, under the owner layout:
    /// the session's canvas, the viewport, paints its ground over the whole view (`Presenter.paintCanvas`), so it paints
    /// no colour of its own and a translucent ground paints once (LLP 1123 D13, "The session's margins").
    package var groundIsSessionCanvas: Bool {
        guard let presenter, presenter.root.subviews.first === self, presenter.session?.ownerLayout == true else { return false }
        return !presenter.documentFixed && presenter.pageMargins != .zero
    }

    /// Whether this node's ground is the split column's it shows in, its author having said none: UIKit's sidebar
    /// material (`groundIsSidebar`), and the inspector column's, for a route UIKit shows there and the grouped lists in
    /// it, on the ground a sheet would have (LLP 1116.009 D3). The column paints that ground (LLP 1127 D3, D7), so the
    /// detail under it shows through as through a hand-built split's, and UIKit draws the lists there on its glass.
    package var groundIsSplitColumns: Bool {
        #if os(iOS)
        if groundIsSidebar { return true }
        // Read the presenter's navigation, which its first read makes, only for a grouped list or an inspector's route:
        // every box asks as it paints
        guard groupedOwner || props["navigationInspector"] == "true", !wrote("background_color"), let navigation = presenter?.navigation else { return false }
        return navigation.showsInInspector(self)
        #else
        false
        #endif
    }
    /// Whether this is a full-screen route whose author wrote its background
    /// (a colour, or an image; `transparent` and an explicit clear, `""` or
    /// `unset`, included: LLP 1115.000 D2). Its presentation and
    /// its controller then leave their views clear, so a translucent
    /// background, or one fading out, shows the page it covers, as CSS
    /// composites it (Charlie, 2026-11-10); a hand-built viewer is a clear
    /// view presented `overFullScreen` likewise. A full-screen route that
    /// paints nothing stays on the platform's background (LLP 1115 D2).
    package var paintsOverPage: Bool {
        #if os(iOS)
        props["navigationPresentation"] == "fullscreen" && (wrote("background_color") || wrote("background_image"))
        #else
        false
        #endif
    }
    /// LLP 1115.000 D2: whether the author wrote the row `key` on this node,
    /// as an attribute or a row of its class. The style says so row by row
    /// (`written`); it is false of a value the node only inherits and of a
    /// row the compiler implied (a sheet's, a heading's, a tag's own).
    package func wrote(_ key: String) -> Bool {
        guard case .array(let rows)? = style["written"] else { return false }
        return rows.contains(.string(key))
    }
    /// LLP 1115 §2, "what the author writes wins": the colour row `key` when
    /// its author wrote it on this node, a platform colour and one equal to
    /// its parent's included. Nil leaves the control the platform's (D4).
    package func ownColor(_ key: String) -> BatchValue? { wrote(key) ? style[key] : nil }
    /// A field's text: its own `color`, else the design's `FieldText`, else
    /// the platform's; an inherited colour never tints a field (LLP 1115 D4,
    /// LLP 1121 D9).
    /// A field of the author's own (`appearance="none"`) is their box, and
    /// inherits as text does.
    package var fieldInk: UIColor {
        guard isNativeTextControl else { return color("text_color", SystemColor.canvasText) }
        return showsOwnTextColor ? uiColor("text_color") ?? SystemColor.canvasText : ThemeRoles.color("FieldText", in: self, or: SystemColor.canvasText)
    }
}
extension NodeView {
    /// Whether a scroll animation ended at the running animation's target,
    /// clamped to the content as it is now (`CollectionHost.animationEnded`);
    /// nil with no target.
    func endedAtTarget(_ scrollView: UIScrollView) -> Bool? {
        presenter?.collections.animationTarget(id).map { t -> Bool in
            let o = scrollView.contentOffset, i = scrollView.adjustedContentInset
            let x = min(max(t.x, -i.left), max(-i.left, scrollView.contentSize.width + i.right - scrollView.bounds.width))
            let y = min(max(t.y, -i.top), max(-i.top, scrollView.contentSize.height + i.bottom - scrollView.bounds.height))
            return abs(o.x - x) + abs(o.y - y) <= 1
        }
    }
}
extension NodeView {
    /// The box's opacity, through its filter when a lone `opacity()` plays it.
    func presentOpacity(_ value: CGFloat) {
        presentedOpacity = value
        if let boxFilter { boxFilter.presentOpacity(Float(value), on: layer) } else { alpha = value }
        refreshPressOpacity()
    }
}

#endif
