import SwiftUI
import UIKit
import WebKit

// Compare with the native modifier on the same display, outside the measured page.
@available(iOS 17.0, *)
@MainActor private func verticalPadding(in window: UIWindow) -> [CGFloat]? {
  var insets: EdgeInsets?
  let content = GeometryReader { proxy in
    let _ = insets = proxy.safeAreaInsets
    Color.clear
  }.safeAreaPadding(.vertical)
  let reference = UIHostingController(rootView: content)
  reference.safeAreaRegions = []
  reference.view.frame = window.bounds
  reference.view.isUserInteractionEnabled = false
  window.insertSubview(reference.view, at: 0)
  defer { reference.view.removeFromSuperview() }
  reference.view.layoutIfNeeded()
  guard let insets else { return nil }
  return [insets.top, insets.trailing, insets.bottom, insets.leading]
}

#if FIELD
  final class FieldWriteProbe {
    private static let key = unsafeBitCast(FieldWriteProbe.self, to: UnsafeRawPointer.self)
    private var observation: NSKeyValueObservation?
    var writes = 0
    lazy var change = UIAction { [weak self] _ in self?.writes += 1 }

    init(_ field: UITextField) {
      observation = field.observe(\.text) { [weak self] _, _ in self?.writes += 1 }
      // Live replacements send editingChanged without calling the text setter.
      field.addAction(change, for: .editingChanged)
      objc_setAssociatedObject(field, Self.key, self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }

    static func attached(to field: UITextField) -> FieldWriteProbe? {
      objc_getAssociatedObject(field, key) as? FieldWriteProbe
    }
  }
#endif

#if CLOCK
  func wakeFieldClock(_ host: SessionView, advance: Bool) throws {
    guard let session = host.session else {
      throw NSError(domain: "missing field session", code: 1)
    }
    #if CAPTURED_CLOCK
      // The engine limits a wake to the time sampled from its live clock.
      // Keep the original clock while the wake drains an earlier edit.
      if advance {
        guard exact_session_live_clock(session, { hostNow() + 60_000 }) else {
          throw NSError(domain: host.sessionError(), code: 1)
        }
        host.wake.rearm(host)
      }
      guard let arm = host.wake.arm else { throw NSError(domain: "field timer is idle", code: 1) }
      host.wake.fire(host, arm, now: arm.due)
    #else
      if !exact_session_wake(session, hostNow() + 60_000) { host.refuse(host.sessionError()) }
      host.take()
    #endif
  }
#endif

final class WalkKeyboard {
  private var observers = [NSObjectProtocol]()
  private(set) var shows = 0, hides = 0
  init() {
    let center = NotificationCenter.default
    observers = [
      center.addObserver(
        forName: UIResponder.keyboardDidShowNotification, object: nil, queue: .main
      ) { [weak self] _ in self?.shows += 1 },
      center.addObserver(
        forName: UIResponder.keyboardWillHideNotification, object: nil, queue: .main
      ) { [weak self] _ in self?.hides += 1 },
    ]
  }
  deinit { observers.forEach(NotificationCenter.default.removeObserver) }
}

#if FIELD
  extension FrameObserver {
    func editField(_ host: SessionView, named label: String = "Edit") -> UITextField? {
      host.views.values.first { $0.accessibilityLabel == label } as? UITextField
    }
    func observeEcho(
      _ h: SessionView, _ edit: UITextField, _ checkpoint: Int, refocus: String?
    ) throws {
      if let route = refocus {
        let left =
          route == "blur"
          ? edit.resignFirstResponder()
          : editField(h, named: route)?.becomeFirstResponder() == true
        guard left, !edit.isFirstResponder, edit.becomeFirstResponder() else {
          throw NSError(domain: "echo walk could not refocus the editor", code: 1)
        }
        edit.selectedTextRange = edit.textRange(
          from: edit.endOfDocument, to: edit.endOfDocument)
      }
      walk[checkpoint]["beforeEcho"] = edit.text
      walk[checkpoint]["postedBeforeEcho"] = h.postedRuns
      DispatchQueue.main.async {
        self.walk[checkpoint]["firstAnswerEditor"] = edit.text
        self.walk[checkpoint]["firstAnswerModel"] = h.views.values.compactMap {
          ($0 as? UILabel)?.text
        }
        .first { $0.hasPrefix("Model:") }
      }
    }

    func selection(_ field: UITextField) -> [Int] {
      guard let range = field.selectedTextRange else { return [] }
      return [
        field.offset(from: field.beginningOfDocument, to: range.start),
        field.offset(from: field.beginningOfDocument, to: range.end),
      ]
    }

    func completeField(_ field: UITextField, _ host: SessionView, seed: String?) {
      if seed == "omit" {
        field.removeTarget(host, action: nil, for: .editingDidEnd)
      }
      #if FIELD_CHANGE && (CAPTURED_SHOWN || CANVAS_FIELD_EVENTS)
        if seed == "capture" {
          let id = UInt32(clamping: field.tag)
          let hadCapture = host.changeDrafts[id]?.capture.isSecure == true
          walk[walk.count - 1]["completionCaptureSeed"] = hadCapture && !field.isSecureTextEntry
          host.changeDrafts[id]?.capture = FieldCapture()
        }
      #endif
      field.resignFirstResponder()
    }

    func walkFieldKeys(_ step: [String: String], _ h: SessionView) throws {
      if let name = step["keyboard-return"] { try walkFieldReturn(name, step, h) }
      guard let phase = step["keyboard-fit"], let window = h.window else { return }
      let area = h.views.values.first { $0 is UITextView }
      guard let field = area ?? editField(h, named: "Secret") else {
        throw NSError(domain: "keyboard resize needs a mounted editor", code: 1)
      }
      let list = h.views.values.first { $0 is UIScrollView && !($0 is UITextView) }
      let layer = window.layer
      let index = walk.count - 1
      func record(_ when: String) {
        // The composer can move with its parent while its own frame stays fixed.
        func box(_ view: UIView) -> CGRect? {
          if when != "shown" { return view.convert(view.bounds, to: window) }
          guard let shown = view.layer.presentation(), let root = layer.presentation() else {
            return nil
          }
          return shown.convert(shown.bounds, to: root)
        }
        guard let editor = box(field) else { return }
        walk[index][when + "Y"] = editor.midY
        if let list, let port = box(list) {
          walk[index][when + "Gap"] = editor.minY - port.maxY
        }
      }
      let tick = 1.0 / 60
      if phase == "tick" {
        record("shown")
        if step["lag-list"] != nil { list?.layer.timeOffset += tick }
        layer.timeOffset += 0.5 - tick
        return
      }
      if phase == "read" {
        record("shown")
        let end = layer.timeOffset + 1
        layer.speed = 1
        layer.timeOffset = 0
        layer.beginTime = 0
        layer.beginTime = layer.convertTime(CACurrentMediaTime(), from: nil) - end
        return
      }
      // Hold the linear keyboard transition after one tick, then halfway through.
      let start = layer.convertTime(CACurrentMediaTime(), from: nil)
      layer.speed = 0
      layer.timeOffset = start
      let rect = window.bounds.divided(atDistance: 280, from: .maxYEdge).slice
      let name =
        phase == "show"
        ? UIResponder.keyboardWillChangeFrameNotification : UIResponder.keyboardWillHideNotification
      record("start")
      NotificationCenter.default.post(
        name: name, object: nil,
        userInfo: [
          UIResponder.keyboardFrameEndUserInfoKey: NSValue(
            cgRect: window.convert(rect, to: nil as UIWindow?)),
          UIResponder.keyboardAnimationDurationUserInfoKey: 1.0,
          UIResponder.keyboardAnimationCurveUserInfoKey: UIView.AnimationCurve.linear.rawValue,
        ])
      record("end")
      if step["snap-field"] != nil { field.layer.removeAllAnimations() }
      CATransaction.flush()
      if step["lag-list"] != nil { list?.layer.timeOffset -= tick }
      layer.timeOffset = start + tick
    }

    func walkFieldReturn(_ name: String, _ step: [String: String], _ h: SessionView) throws {
      guard
        let field = h.views.values.compactMap({ $0 as? UITextField })
          .first(where: { $0.accessibilityLabel == name })
      else {
        throw NSError(domain: "Return needs a mounted editor named \(name)", code: 1)
      }
      let id = UInt32(clamping: field.tag)
      #if CAPTURED_SHOWN
        let current = step["older-return-generation"] == nil ? nil : h.snapshot
        defer { if let current { h.snapshot = current } }
        if let fixture = step["older-return-generation"] {
          guard let current, let node = current.node(id), node.generation > 0 else {
            throw NSError(domain: "the older Return needs a mounted field generation", code: 1)
          }
          let older = try olderFieldSnapshot(current, node, fixture)
          h.snapshot = older
          walk[walk.count - 1]["returnGeneration"] = older.node(id)?.generation
        }
      #endif
      #if FIELD_CHANGE && (CAPTURED_SHOWN || CANVAS_FIELD_EVENTS)
        if step["expire-field-draft"] != nil {
          guard let draft = h.changeDrafts[id], var owner = draft.owner,
            owner.target.generation == h.snapshot?.node(id)?.generation
          else { throw NSError(domain: "stale draft needs a current owner first", code: 1) }
          owner.target.generation &+= 1
          h.changeDrafts[id] = FieldChangeDraft(
            original: draft.original, owner: owner, capture: draft.capture)
          walk[walk.count - 1]["staleDraftGeneration"] = owner.target.generation
        }
      #endif
      let baseline = h.fieldValues[id]
      let omitSettlement = step["omit-return-settlement"] != nil
      if omitSettlement {
        guard let baseline, let value = field.text, value != baseline else {
          throw NSError(domain: "the Return seed needs an undispatched draft", code: 1)
        }
        h.fieldValues[id] = value
      }
      if let seed = step["unposted-capture-seed"] {
        guard h.unpostedFieldCapture(field, matching: field.text ?? "")?.isSecure == true else {
          throw NSError(domain: "the Return seed needs the held buffer", code: 1)
        }
        if seed == "drop" { h.clearUnpostedFieldCapture(field) }
      }
      let keepsUIKitReturn = field.delegate?.textFieldShouldReturn?(field) ?? true
      walk[walk.count - 1]["keepsUIKitReturn"] = keepsUIKitReturn
      if step["commit-default-return"] != nil, keepsUIKitReturn {
        guard field.markedTextRange != nil else {
          throw NSError(domain: "the keyboard needs a marked candidate to confirm", code: 1)
        }
        field.unmarkText()
        field.delegate?.textFieldDidChangeSelection?(field)
        walk[walk.count - 1]["committedBuffer"] = field.text
        field.sendActions(for: .editingChanged)
      }
      if step["repeat-return"] != nil { _ = field.delegate?.textFieldShouldReturn?(field) }
      if let name = step["return-other-field"] {
        guard
          let other = h.views.values.compactMap({ $0 as? UITextField }).first(where: {
            $0.accessibilityLabel == name
          }), let text = field.text, h.fieldValues[id] == text,
          h.acknowledgement == nil, h.postedRuns == 0, h.dirtyFields[id] == nil
        else { throw NSError(domain: "the two Returns need acknowledged edits", code: 1) }
        if step["hold-first-field"] == "yes" { h.dirtyFields[id] = (text, .input) }
        walk[walk.count - 1]["heldFirstFieldEdit"] = h.dirtyFields[id] != nil
        if let later = step["second-return-buffer"] {
          field.text = later
          field.sendActions(for: .editingChanged)
          _ = field.delegate?.textFieldShouldReturn?(field)
        }
        _ = other.delegate?.textFieldShouldReturn?(other)
      }
      #if CLOCK && CAPTURED_CLOCK
        if step["wake-after-return"] != nil {
          let checkpoint = walk.count - 1
          DispatchQueue.main.async {
            guard let arm = h.wake.arm else { return }
            self.walk[checkpoint]["wakeHadPostedCompletion"] = h.postedRuns == 1
            h.wake.fire(h, arm, now: hostNow() + 60_000)
            self.walk[checkpoint]["wakeAppliedChange"] = h.views.values.contains {
              ($0 as? UILabel)?.text == "Change: Typed (1)"
            }
          }
        }
      #endif
      if let value = step["inspect-unposted-capture"] {
        walk[walk.count - 1]["unpostedCapture"] =
          h.unpostedFieldCapture(field, matching: value) != nil
        walk[walk.count - 1]["returnRefusal"] = h.failure?.text
      }
      if omitSettlement { h.fieldValues[id] = baseline }
    }

    #if CAPTURED_SHOWN
      private func olderFieldSnapshot(
        _ current: Snapshot, _ node: ExactSceneNode, _ source: String
      ) throws -> Snapshot {
        guard
          var fixture = try JSONSerialization.jsonObject(with: Data(source.utf8))
            as? [String: Any]
        else { throw NSError(domain: "the older field revision must be an object", code: 1) }
        let header = current.header
        fixture["header"] = [
          "session": header.session, "revision": header.revision, "base": 0,
          "schema": header.schema, "generation": header.generation, "whole": 1,
          "tables": header.tables, "roots": 1,
        ]
        fixture["nodes"] = [
          [
            "node": node.node, "generation": node.generation - 1, "kind": node.kind,
            "flags": node.flags, "x": node.x, "y": node.y, "width": node.width,
            "height": node.height, "children_offset": 1, "children_count": 0,
          ]
        ]
        fixture["children"] = [node.node]
        let data = try JSONSerialization.data(withJSONObject: fixture)
        guard
          let raw = data.withUnsafeBytes({ bytes in
            exact_revision_fixture(bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
          })
        else { throw NSError(domain: "the older field revision did not decode", code: 1) }
        let older = Snapshot()
        try older.apply(Revision(raw))
        older.authority = current.authority
        return older
      }
    #endif
  }
#endif

extension FrameObserver {
  @MainActor func sampleSheetMotion(
    _ layer: CALayer, _ window: UIWindow, _ host: SessionView,
    _ guide: CGRect, _ frame: CGRect, scroll: CGFloat?, trackPage: Bool
  ) {
    let checkpoint = walk.count - 1
    if let scroll {
      let peak = walk[checkpoint]["peakSheetScrollY"] as? CGFloat ?? 0
      walk[checkpoint]["peakSheetScrollY"] = max(peak, abs(scroll))
    }
    var sample = [rect(guide), rect(frame)]
    if trackPage, let screen = window.layer.presentation() {
      sample.append(rect(layer.convert(layer.bounds, to: screen)))
      sample.append(rect(host.bounds))
    }
    var samples = walk[checkpoint]["sheetFrames"] as? [[[Double]]] ?? []
    if sample != samples.last {
      samples.append(sample)
      walk[checkpoint]["sheetFrames"] = samples
    }
  }

  @MainActor func walkSheetAccess(_ host: SessionView, _ sheet: UIViewController?) -> [[String]] {
    func buttons(_ root: NSObject) -> [String] {
      if root.accessibilityElementsHidden { return [] }
      if root.isAccessibilityElement {
        guard root.accessibilityTraits.contains(.button), let label = root.accessibilityLabel else {
          return []
        }
        return [label]
      }
      return (root.accessibilityElements ?? []).compactMap { $0 as? NSObject }.flatMap(buttons)
    }
    let page = (sheet as? UINavigationController)?.topViewController?.viewIfLoaded
    return [buttons(host), page.map(buttons) ?? []]
  }

  @MainActor private func regionActivity(_ owner: UIView?) -> [String] {
    #if compiler(>=6.4)
      if #available(iOS 27.1, *), let owner {
        var readings: [String] = []
        for (kind, name) in [
          (UIView.ReservedRegion.Kind.division, "division"), (.occlusion, "occlusion"),
        ] {
          for region in owner.reservedRegions(kind: kind, options: .includeInactive) {
            readings.append(name + (region.isActive ? " active" : " inactive"))
          }
        }
        return readings.sorted()
      }
    #endif
    return ["Unavailable"]
  }

  @MainActor func pressBarItem(_ name: String, _ nav: UINavigationController?) throws {
    guard let items = nav?.topViewController?.navigationItem.rightBarButtonItems,
      let item = items.first(where: { $0.title == name && $0.isEnabled }),
      let action = item.primaryAction
    else { throw NSError(domain: "missing trailing bar action: \(name)", code: 1) }
    action.performWithSender(item, target: nil)
  }

  @MainActor private func guideList(_ host: SessionView) -> UICollectionView? {
    host.views.first { host.testIdentifier($0.key) == "sa-native-list" }?.value
      .subviews.compactMap { $0 as? UICollectionView }.first
  }

  @MainActor private func exerciseList(_ change: String, _ list: UICollectionView) {
    let guest = IndexPath(item: 0, section: 1)
    if let item = Int(change) {
      let path = IndexPath(item: item, section: 0)
      list.scrollToItem(at: path, at: .centeredVertically, animated: false)
      list.layoutIfNeeded()
      guard list.cellForItem(at: path) != nil else { return }
      list.delegate?.collectionView?(list, didSelectItemAt: path)
    } else if change == "show" {
      list.scrollToItem(at: guest, at: .bottom, animated: false)
    } else if change == "narrow" {
      captureController(list)?.additionalSafeAreaInsets.right = 64
    } else if change == "read",
      let web = list.cellForItem(at: guest)?.contentView.subviews.first as? WKWebView,
      web.window != nil
    {
      let checkpoint = walk.count - 1
      let local = web.safeAreaInsets
      walk[checkpoint]["webGuide"] = [local.top, local.right, local.bottom, local.left]
      walk[checkpoint]["webFrame"] = rect(web.bounds)
      let query = """
        (() => {
          const style = getComputedStyle(document.body);
          return {origin: performance.timeOrigin, text: document.querySelector('output').textContent,
            edges: ['Top','Right','Bottom','Left'].map(side => parseFloat(style['padding' + side]))};
        })()
        """
      web.evaluateJavaScript(query) { [weak self] result, _ in
        self?.walk[checkpoint]["css"] = result
      }
    }
  }

  @MainActor func moveWalkScroll(
    _ step: [String: String], _ scroll: UIScrollView?, _ h: SessionView
  ) {
    if let width = step["window-width"].flatMap(Double.init), let window = h.window {
      if #available(iOS 17.0, *) {
        window.traitOverrides.horizontalSizeClass = width < 600 ? .compact : .regular
      }
      let height = step["window-height"].flatMap(Double.init) ?? window.bounds.height
      window.frame.size = CGSize(width: width, height: height)
      window.layoutIfNeeded()
    }
    if let y = step["sheet-offset"].flatMap(Double.init),
      let sheet = h.modals.navigation.values.first,
      let port = sheet.topViewController?.contentScrollView(for: .top)
    {
      port.contentOffset.y = y - port.adjustedContentInset.top
    }
    if let change = step["guide-list"], let list = guideList(h) {
      exerciseList(change, list)
    }
    if let change = step["note-edge"],
      let note = h.views.first(where: { h.testIdentifier($0.key) == "sa-native-area" })?.value
        as? UITextView
    {
      if change == "end" {
        let end = note.contentSize.height + note.adjustedContentInset.bottom - note.bounds.height
        note.setContentOffset(
          CGPoint(x: 0, y: max(-note.adjustedContentInset.top, end)), animated: false)
      } else if change == "select" {
        note.selectedRange = NSRange(location: 1, length: 3)
      } else if let extra = Double(change), let owner = captureController(note) {
        owner.additionalSafeAreaInsets.bottom = CGFloat(extra)
      }
    }
    if step["check-search"] == "stacked",
      let item = h.navigation.values.first?.topViewController?.navigationItem
    {
      // UIKit decides whether to use the bottom toolbar when search attaches.
      item.preferredSearchBarPlacement = .stacked
      if #available(iOS 26.0, *) { item.searchBarPlacementAllowsToolbarIntegration = false }
    }
    if let value = step["scroll"], let scroll {
      let inset = scroll.adjustedContentInset
      let end = max(-inset.top, scroll.contentSize.height + inset.bottom - scroll.bounds.height)
      if value == "start" {
        scroll.setContentOffset(CGPoint(x: 0, y: -inset.top), animated: false)
      } else if let y = value == "end" ? end : Double(value).map({ CGFloat($0) }) {
        scroll.setContentOffset(CGPoint(x: 0, y: y), animated: false)
      }
    }
    if let edge = step["rail"],
      let rail = h.views.first(where: { h.testIdentifier($0.key) == "carousel-rail" })?.value
        as? UIScrollView
    {
      let inset = rail.adjustedContentInset
      let end = rail.contentSize.width + inset.right - rail.bounds.width
      rail.contentOffset.x = edge == "end" ? end : -inset.left
    }
  }

  private func captureController(_ view: UIView) -> UIViewController? {
    sequence(first: view as UIResponder, next: { $0.next })
      .lazy.compactMap { $0 as? UIViewController }.first
  }

  func changeCaptureTop(_ step: [String: String], _ h: SessionView) {
    guard let extra = step["capture-top"].flatMap(Double.init),
      let strip = h.views.first(where: { h.testIdentifier($0.key) == "capture-strip" })?.value,
      let nav = captureController(strip)?.navigationController
    else { return }
    nav.additionalSafeAreaInsets.top = extra
  }

  @MainActor func readWalkFields(
    _ h: SessionView, _ window: UIWindow, _ steps: [[String: String]],
    into reading: inout [String: Any]
  ) throws {
    if steps.first?["guide-list"] != nil, let list = guideList(h),
      let layout = list.collectionViewLayout as? UICollectionViewCompositionalLayout
    {
      let regions: [UIContentInsetsReference] = [
        .automatic, .none, .safeArea, .layoutMargins, .readableContent,
      ]
      reading["reference"] = regions.firstIndex(of: layout.configuration.contentInsetsReference)
      reading["listID"] = String(describing: ObjectIdentifier(list))
      reading["controllerList"] = captureController(list)?.contentScrollView(for: .top) === list
      reading["automatic"] = list.contentInsetAdjustmentBehavior == .automatic
      reading["listFrame"] = rect(list.convert(list.bounds, to: window))
      if let owner = captureController(list)?.viewIfLoaded {
        reading["controllerFrame"] = rect(owner.convert(owner.bounds, to: window))
      }
      reading["right"] = list.safeAreaInsets.right
      if let row = layout.layoutAttributesForItem(at: IndexPath(item: 0, section: 1)) {
        reading["pageRow"] = rect(row.frame)
      }
    }
    if steps.first?["note-edge"] != nil,
      let note = h.views.first(where: { h.testIdentifier($0.key) == "sa-native-area" })?.value
        as? UITextView, note.window === window, let page = captureController(note)?.viewIfLoaded
    {
      let inset = note.textContainerInset
      let adjusted = note.adjustedContentInset
      func caret(_ position: UITextPosition) -> [Double] {
        rect(note.convert(note.caretRect(for: position), to: window))
      }
      reading["note"] =
        [
          "id": String(describing: ObjectIdentifier(note)),
          "owner": rect(page.convert(page.bounds, to: window)),
          "safe": rect(page.convert(page.safeAreaLayoutGuide.layoutFrame, to: window)),
          "frame": rect(note.convert(note.bounds, to: window)),
          "first": caret(note.beginningOfDocument),
          "last": caret(note.endOfDocument),
          "container": [inset.top, inset.right, inset.bottom, inset.left],
          "adjusted": [adjusted.top, adjusted.right, adjusted.bottom, adjusted.left],
          "selection": [note.selectedRange.location, note.selectedRange.length],
          "text": note.text ?? "",
          "offset": note.contentOffset.y,
        ] as [String: Any]
    }
    if steps.first?["check-capture"] != nil {
      var capture: [String: Any] = [:]
      for (key, view) in h.views where view.window === window {
        guard let id = h.testIdentifier(key), id.hasPrefix("capture-") else { continue }
        capture[id] = rect(view.bounds)
        if id == "capture-strip" || id == "capture-sheet" {
          let page = captureController(view)
          capture[id + "-top"] = page?.viewIfLoaded?.safeAreaInsets.top
          capture[id + "-navigation"] = page?.navigationController?.viewIfLoaded?.safeAreaInsets.top
          capture[id + "-id"] = page.map { String(describing: ObjectIdentifier($0)) }
        }
      }
      reading["capture"] = capture
    }
    if steps.first?["check-strip"] != nil {
      for (key, view) in h.views {
        guard let id = h.testIdentifier(key), view.window === window else { continue }
        switch id {
        case "strip-scroll", "carousel-rail":
          guard let port = view as? UIScrollView else { continue }
          let inset = port.adjustedContentInset
          reading[id] =
            [
              "frame": rect(port.convert(port.bounds, to: window)),
              "sides": [inset.left, inset.right], "x": port.contentOffset.x,
              "accessible": rect(port.accessibilityFrame),
              "automatic": port.contentInsetAdjustmentBehavior == .automatic,
            ] as [String: Any]
        case "carousel-name-0", "carousel-name-11":
          let frame = view.convert(view.bounds, to: window)
          let hit = window.hitTest(CGPoint(x: frame.midX, y: frame.midY), with: nil)
          if let rail = h.views.first(where: { h.testIdentifier($0.key) == "carousel-rail" })?.value
          {
            reading[id] = hit?.isDescendant(of: rail) == true
          }
        case "strip-row", "carousel-card-0", "carousel-card-11":
          reading[id] = rect(view.convert(view.bounds, to: window))
        default: break
        }
      }
    }
    if steps.first?["check-vertical"] != nil, #available(iOS 27.1, *),
      let page = h.navigation.values.first(where: {
        $0.viewIfLoaded?.window === window && !$0.view.isHidden
      })?.topViewController
    {
      if walk.isEmpty {
        // A phone without a vertical bar can keep automatic for every request.
        let reference = UINavigationItem()
        let choices: [UIVerticalBarCompressionBehavior] = [
          .automatic, .prefersBarItems, .prefersTabBar,
        ]
        reading["nativeCompression"] = choices.map {
          reference.verticalBarCompressionBehavior = $0
          return reference.verticalBarCompressionBehavior.rawValue
        }
      }
      reading["verticalDisabled"] = page.preferredVerticalBarBehavior == .disabled
      reading["compression"] = page.navigationItem.verticalBarCompressionBehavior.rawValue
      reading["verticalEdge"] = page.traitCollection.verticalBarEdge.rawValue
    }
    if steps.first?["check-toolbar"] != nil,
      let nav = h.navigation.values.first(where: {
        $0.viewIfLoaded?.window === window && !$0.view.isHidden
      })
    {
      reading["toolbarHidden"] = nav.isToolbarHidden
      reading["tools"] = nav.topViewController?.toolbarItems?.map { $0.title ?? "" }
    }
    if steps.first?["check-search"] != nil,
      let nav = h.navigation.values.first(where: {
        $0.viewIfLoaded?.window === window && !$0.view.isHidden
      }),
      let item = nav.topViewController?.navigationItem, let search = item.searchController
    {
      let field = search.searchBar.searchTextField
      reading["searchStacked"] = item.searchBarPlacement == .stacked
      reading["searchHides"] = item.hidesSearchBarWhenScrolling
      reading["searchController"] = String(describing: ObjectIdentifier(search))
      reading["searchEditor"] = String(describing: ObjectIdentifier(field))
      if field.window === window {
        reading["searchField"] = rect(field.convert(field.bounds, to: window))
      }
    }
    if steps.first?["check-controllers"] != nil,
      let page = h.navigation.values.first?.topViewController
    {
      let parents = Array(sequence(first: page, next: { $0.parent }))
      func controller(_ target: UIViewController?) -> [String: Any]? {
        guard let target, let index = parents.firstIndex(where: { $0 === target }),
          let edges = target.viewIfLoaded?.safeAreaInsets
        else { return nil }
        return [
          "entry": index + 1,
          "insets": [edges.top, edges.right, edges.bottom, edges.left],
        ]
      }
      reading["navigation"] = controller(page.navigationController)
      reading["tab"] = controller(page.tabBarController)
    }
    if steps.first?["check-edge-art"] != nil {
      var layout: [String: Any] = [:]
      for (key, view) in h.views where view.window === window {
        guard let id = h.testIdentifier(key),
          id.hasPrefix("sa-art-") || id.hasPrefix("sa-ignore-") || id.hasPrefix("sa-padding-")
            || id.hasPrefix("sa-additional-") || id.hasPrefix("sa-geometry-")
            || id.hasPrefix("popover-") || id.hasPrefix("sa-extend-") || id.hasPrefix("dialog-")
            || id.hasPrefix("extended-") || id.hasPrefix("feedback-") || id.hasPrefix("reach-")
            || id.hasPrefix("bars-")
        else { continue }
        layout[id] = rect(view.convert(view.bounds, to: window))
        if ["reach-plain", "reach-stop", "reach-border"].contains(id) {
          let frame = view.convert(view.bounds, to: window)
          func hits(_ y: CGFloat) -> Bool {
            let target = window.hitTest(CGPoint(x: frame.midX, y: y), with: nil)
            return target?.isDescendant(of: view) == true
          }
          layout[id + "-tap"] = hits(frame.midY)
          layout[id + "-outside"] = hits(frame.maxY + 2)
        }
        if id == "reach-scroll", let scroll = view as? UIScrollView {
          layout["reach-adjusted"] = scroll.adjustedContentInset.top
          layout["reach-visible"] = rect(
            window.convert(scroll.accessibilityFrame, from: window.screen.coordinateSpace))
        }
        if id == "bars-filters", #available(iOS 26.0, *) {
          let links = view.interactions.compactMap {
            $0 as? UIScrollEdgeElementContainerInteraction
          }
          layout["links"] = links.count
          if let link = links.first, let target = link.scrollView {
            layout["link"] = String(describing: ObjectIdentifier(link))
            layout["target"] = String(describing: ObjectIdentifier(target))
            layout["top"] = link.edge == .top
          }
        }
        if id == "bars-list", let scroll = view as? UIScrollView {
          layout["scrollID"] = String(describing: ObjectIdentifier(scroll))
          layout["adjusted"] = scroll.adjustedContentInset.top
          layout["offset"] = scroll.contentOffset.y
          layout["track"] = scroll.verticalScrollIndicatorInsets.top
          layout["visible"] = rect(
            window.convert(scroll.accessibilityFrame, from: window.screen.coordinateSpace))
        }
        if id == "extended-line",
          let page = sequence(first: view as UIResponder, next: { $0.next })
            .compactMap({ $0 as? UIViewController }).first,
          let scroll = sequence(first: view, next: { $0.superview })
            .compactMap({ $0 as? UIScrollView }).first
        {
          let root = page.view!
          layout["pageID"] = String(describing: ObjectIdentifier(page))
          layout["scrollID"] = String(describing: ObjectIdentifier(scroll))
          layout["window"] = rect(window.bounds)
          layout["owner"] = rect(root.convert(root.bounds, to: window))
          layout["safe"] = rect(root.convert(root.safeAreaLayoutGuide.layoutFrame, to: window))
          layout["underTop"] = page.edgesForExtendedLayout.contains(.top)
          layout["underBottom"] = page.edgesForExtendedLayout.contains(.bottom)
          layout["opaque"] = page.extendedLayoutIncludesOpaqueBars
        }
        if id.hasPrefix("dialog-") {
          layout["document"] = rect(h.convert(h.bounds, to: window))
          layout["documentTop"] = h.safeAreaInsets.top
          if id == "dialog-centred" {
            layout["modal"] = view.superview?.accessibilityViewIsModal == true
          }
          if id == "dialog-open-banner" {
            let center = view.convert(CGPoint(x: view.bounds.midX, y: view.bounds.midY), to: window)
            let hit = window.hitTest(center, with: nil)
            layout["openerHittable"] = hit?.isDescendant(of: view) == true
          }
        }
        if id == "popover-content" || id == "popover-adaptive",
          let controller = sequence(first: view as UIResponder, next: { $0.next })
            .compactMap({ $0 as? UIViewController }).first,
          let root = controller.viewIfLoaded
        {
          let panel = controller.popoverPresentationController
          layout["panelID"] = String(describing: ObjectIdentifier(controller))
          layout["compact"] = window.traitCollection.horizontalSizeClass == .compact
          layout["window"] = rect(window.bounds)
          if id == "popover-adaptive", let sheet = panel?.adaptiveSheetPresentationController {
            let heights = sheet.detents.map { $0.identifier }
            layout["mediumLarge"] = heights == [.medium, .large]
            layout["medium"] = (sheet.selectedDetentIdentifier ?? heights.first) == .medium
            layout["noArrow"] = panel?.arrowDirection == .unknown
            let inset = root.safeAreaInsets
            layout["panelEdges"] = [inset.top, inset.right, inset.bottom, inset.left]
            layout["grabber"] = sheet.prefersGrabberVisible
          }
          layout["windowBottom"] = window.safeAreaInsets.bottom
          layout["owner"] = rect(root.convert(root.bounds, to: window))
          layout["safe"] = rect(root.convert(root.safeAreaLayoutGuide.layoutFrame, to: window))
          layout["arrow"] = panel?.arrowDirection.rawValue
          if let source = panel?.sourceItem as? UIView {
            layout["anchor"] = rect(source.convert(source.bounds, to: window))
          }
          if let presenter = controller.presentingViewController?.viewIfLoaded {
            let edges = presenter.safeAreaInsets
            layout["presenter"] = [edges.top, edges.right, edges.bottom, edges.left]
          }
        }
        if let picture = view as? UIImageView, id == "sa-art-hero" {
          layout["loaded"] = picture.image != nil
          layout["cover"] = picture.contentMode == .scaleAspectFill
        }
        if #available(iOS 26.0, *), id.hasPrefix("sa-extend-"), let image = view as? UIImageView,
          let background = image.subviews.compactMap({ $0 as? UIBackgroundExtensionView }).first,
          let photo = background.contentView as? UIImageView
        {
          layout[id + "-sharp"] = rect(photo.convert(photo.bounds, to: window))
          layout[id + "-paint"] = rect(background.convert(background.bounds, to: window))
          let outside = CGPoint(
            x: image.bounds.midX, y: id == "sa-extend-picture" ? -1 : image.bounds.maxY + 1)
          layout[id + "-outside"] = image.point(inside: outside, with: nil)
          layout[id + "-single"] =
            image.image == nil && photo.image != nil
            && photo.contentMode == .scaleAspectFill && !background.isUserInteractionEnabled
            && background.accessibilityElementsHidden
        }
        if id == "sa-extend-picture" || id == "sa-art-hero" || id == "sa-ignore-top-text"
          || id == "sa-padding-row-text"
          || id == "sa-additional-title" || id == "sa-geometry-units" || id == "feedback-strip"
          || id == "reach-scroll" || id == "bars-list",
          let page = sequence(first: view as UIResponder, next: { $0.next })
            .compactMap({ $0 as? UIViewController }).first?.viewIfLoaded
        {
          layout["safe"] = rect(page.convert(page.safeAreaLayoutGuide.layoutFrame, to: window))
          layout["owner"] = rect(page.convert(page.bounds, to: window))
        }
      }
      if #available(iOS 17.0, *), layout["sa-padding-auto"] != nil {
        layout["verticalPadding"] = verticalPadding(in: window)
      }
      reading["artLayout"] = layout
    }
    if steps.first?["check-keyboard-layout"] != nil,
      let root = window.rootViewController?.viewIfLoaded
    {
      let guide = root.keyboardLayoutGuide
      let rtl = root.effectiveUserInterfaceLayoutDirection == .rightToLeft
      let edges: [NSDirectionalRectEdge] = [
        .top, rtl ? .leading : .trailing, .bottom, rtl ? .trailing : .leading,
      ]
      var layout: [String: Any] = [
        "near": edges.map {
          guide.constraints(activeWhenNearEdge: $0).contains(where: { $0.isActive })
        },
        "away": edges.map {
          guide.constraints(activeWhenAwayFrom: $0).contains(where: { $0.isActive })
        },
      ]
      for (key, view) in h.views where view.window === window {
        guard let id = h.testIdentifier(key),
          id.hasPrefix("sa-tracking-") || id.hasPrefix("sa-composer-")
            || id.hasPrefix("sa-keyboard-") || id.hasPrefix("sa-resize-")
        else { continue }
        if id == "sa-composer-list" || id == "sa-keyboard-list", let list = view as? UIScrollView {
          let a = list.adjustedContentInset
          layout["adjusted"] = [a.top, a.right, a.bottom, a.left]
          layout[id] = rect(list.convert(list.bounds, to: window))
          layout["accessible"] = rect(list.accessibilityFrame)
          layout["automatic"] = list.contentInsetAdjustmentBehavior == .automatic
        }
        if id.hasSuffix("-field") || id == "sa-tracking-caption" || id == "sa-tracking-mode"
          || id.hasPrefix("sa-resize-") || id == "sa-composer-send" || id == "sa-composer-done"
          || id == "sa-composer-message-23"
          || id == "sa-composer-all" || id == "sa-composer-filter"
        {
          layout[id] = rect(view.convert(view.bounds, to: window))
        }
        guard id.hasSuffix("-field"), let edit = view as? UITextField,
          let page = sequence(first: view as UIResponder, next: { $0.next })
            .compactMap({ $0 as? UIViewController }).first?.viewIfLoaded
        else { continue }
        layout["window"] = rect(window.bounds)
        layout["focused"] = edit.isFirstResponder
        layout["text"] = edit.text
        layout["safe"] = rect(page.convert(page.safeAreaLayoutGuide.layoutFrame, to: window))
        layout["owner"] = rect(page.convert(page.bounds, to: window))
        layout["keyboard"] = rect(root.convert(guide.layoutFrame, to: window))
      }
      reading["keyboardLayout"] = layout
    }
    if steps.first?["check-ancestors"] != nil {
      var edges: [String: [CGFloat]] = [:]
      var widths: [String: CGFloat] = [:]
      func record(_ id: String, _ e: UIEdgeInsets?) {
        if let e { edges[id] = [e.top, e.right, e.bottom, e.left] }
      }
      for (key, view) in h.views where view.window === window {
        guard let id = h.testIdentifier(key), id.hasPrefix("sa-anc-") else { continue }
        if id.hasSuffix("-bar") { widths[id] = view.bounds.width }
        guard id == "sa-anc-scroll" || id == "sa-anc-sheet-scroll",
          let owner = sequence(first: view as UIResponder, next: { $0.next })
            .compactMap({ $0 as? UIViewController }).first
        else { continue }
        let prefix = String(id.dropLast("scroll".count))
        let parents = Array(sequence(first: owner, next: { $0.parent }))
        for (index, controller) in parents.enumerated() {
          record(prefix + "native-\(index + 1)", controller.viewIfLoaded?.safeAreaInsets)
        }
        let column = parents.first { $0.parent is UISplitViewController }
        let tabs = owner.tabBarController
        record(prefix + "owner", owner.viewIfLoaded?.safeAreaInsets)
        record(prefix + "parent", owner.parent?.viewIfLoaded?.safeAreaInsets)
        record(prefix + "navigation", owner.navigationController?.viewIfLoaded?.safeAreaInsets)
        record(prefix + "tab", tabs?.viewIfLoaded?.safeAreaInsets)
        record(prefix + "split", owner.splitViewController?.viewIfLoaded?.safeAreaInsets)
        record(prefix + "column", column?.viewIfLoaded?.safeAreaInsets)
        record(prefix + "presenter", owner.presentingViewController?.viewIfLoaded?.safeAreaInsets)
        record(prefix + "session", h.safeAreaInsets)
        record(prefix + "root", window.rootViewController?.viewIfLoaded?.safeAreaInsets)
        record(prefix + "window", window.safeAreaInsets)
        if #available(iOS 26.0, *), let tabs, let b = tabs.viewIfLoaded?.bounds {
          let f = tabs.contentLayoutGuide.layoutFrame
          record(
            prefix + "tab-content",
            UIEdgeInsets(
              top: f.minY - b.minY, left: f.minX - b.minX,
              bottom: b.maxY - f.maxY, right: b.maxX - f.maxX))
        }
      }
      reading["controllerEdges"] = edges
      reading["controllerBars"] = widths
    }
    if steps.first?["check-margins"] != nil, #available(iOS 26.0, *) {
      func edges(_ e: UIEdgeInsets) -> [CGFloat] { [e.top, e.right, e.bottom, e.left] }
      var regions: [String: Any] = [:]
      for (key, view) in h.views where view.window === window {
        guard let id = h.testIdentifier(key), id.hasPrefix("sa-margins-") else { continue }
        switch id {
        case "sa-margins-route", "sa-margins-plain", "sa-margins-preserving":
          regions[id] = edges(view.edgeInsets(for: .margins()))
          if id == "sa-margins-plain" {
            let x = view.edgeInsets(for: .margins(cornerAdaptation: .horizontal))
            let y = view.edgeInsets(for: .margins(cornerAdaptation: .vertical))
            regions["sa-margins-corners"] = [y.top, x.right, y.bottom, x.left]
          }
        case "sa-margins-readable":
          regions[id] = edges(view.edgeInsets(for: .readableContent()))
          let frame = view.readableContentGuide.layoutFrame
          let b = view.bounds
          regions["sa-margins-guide"] = [
            frame.minY - b.minY, b.maxX - frame.maxX, b.maxY - frame.maxY, frame.minX - b.minX,
          ]
        default: continue
        }
        regions[id + "-frame"] = rect(view.convert(view.bounds, to: window))
      }
      reading["viewRegions"] = regions
    }
    if steps.first?["check-panes"] != nil {
      for (key, view) in h.views {
        guard let id = h.testIdentifier(key), id == "panes-top" || id == "panes-bottom",
          let scroll = view as? UIScrollView, let owner = scroll.superview, scroll.window === window
        else { continue }
        reading[id] =
          [
            "frame": rect(owner.convert(owner.bounds, to: window)),
            "bottom": owner.safeAreaInsets.bottom, "content": scroll.contentSize.height,
          ] as [String: Any]
      }
      if #available(iOS 27.1, *) { reading["nativePanes"] = true }
    }
    if steps.first?["check-regions"] != nil {
      let nav = h.navigation.values.first {
        $0.viewIfLoaded?.window === window && !$0.view.isHidden
      }
      reading["pageRegions"] = regionActivity(nav?.topViewController?.viewIfLoaded)
    }
    if steps.first?["check-sheet-access"] != nil {
      let sheet = window.rootViewController?.presentedViewController as? UINavigationController
      reading["pageRegions"] = regionActivity(
        h.navigation.values.first?.topViewController?.viewIfLoaded)
      reading["sheetRegions"] = regionActivity(sheet?.topViewController?.viewIfLoaded)
    }
    if let field = h.views.values.compactMap({ $0 as? UITextField }).first(where: {
      $0.window === window
    }) {
      let owner = h.navigation.first { field.isDescendant(of: $0.value.view) }
      let shows = walkKeyboard?.shows ?? 0
      let hides = walkKeyboard?.hides ?? 0
      reading["field"] = [
        "focused": field.isFirstResponder, "outlet": owner?.key ?? 0,
        "ownerBranch": owner?.value.view.superview.map { String(describing: type(of: $0)) } ?? "",
        "keyboard": shows > hides, "keyboardShows": shows, "keyboardHides": hides,
      ]
    }
    #if FIELD
      if let edit = editField(h) {
        reading["edit"] = [
          "text": edit.text ?? "", "marked": edit.markedTextRange != nil,
          "selection": selection(edit), "enabled": edit.isEnabled,
          "focused": edit.isFirstResponder, "secure": edit.isSecureTextEntry,
        ]
        if let probe = FieldWriteProbe.attached(to: edit) {
          reading["fieldWrites"] = probe.writes
          if walkNext > 0 && steps[walkNext - 1]["probe-field-writes"] != nil {
            reading["retainedFields"] = h.views.values.filter { $0 is UITextField }.count
          }
        }
        reading["editNode"] = edit.tag
        if let node = h.snapshot?.node(edit.tag) {
          reading["editGeneration"] = node.generation
          reading["editReadonly"] = node.flags & SceneFlag.fieldReadonly != 0
        }
        #if FIELD_CHANGE && (CAPTURED_SHOWN || CANVAS_FIELD_EVENTS)
          if walkNext > 0, steps[walkNext - 1]["refocus-before-ack"] != nil {
            reading["refocusedDraftRetained"] =
              h.changeDrafts[UInt32(clamping: edit.tag)]?.original == edit.text
          }
        #endif
        if walkNext > 0, steps[walkNext - 1]["reconcile-selection"] != nil {
          reading["compositionStillHeld"] = h.composingFields[UInt32(clamping: edit.tag)] != nil
        }
        reading["mirroredEdit"] = h.views.values.first(where: {
          $0.accessibilityLabel == "Mirror"
        })
        .flatMap { ($0 as? UITextField)?.text }
      }
    #endif

    #if DEVELOPMENT
      if walkNext > 0, steps[walkNext - 1]["field-turns"] != nil {
        reading["fieldTurns"] = try turns(h)
      }
      if walkNext > 0, let secret = steps[walkNext - 1]["edit-secure-field"] {
        let rows = try turns(h)
        let encoded = try JSONSerialization.data(withJSONObject: rows)
        let captured = String(decoding: encoded, as: UTF8.self)
        let octets = secret.utf8.map(String.init).joined(separator: ",")
        reading["secureCapture"] =
          !rows.isEmpty && !captured.contains(secret) && !captured.contains(octets)
      }
      if walk.count > 0, steps[walk.count - 1]["field-generation"] != nil {
        let previous = walk[walk.count - 1]["turnsBefore"] as! Int
        reading["editTurns"] = Array(try turns(h).dropFirst(previous))
      }
    #endif
  }
}
