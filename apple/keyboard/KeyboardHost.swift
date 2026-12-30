import ObjectiveC
import UIKit

// The controller owns the observer so sessions without keyboard support carry no state.
@MainActor
final class KeyboardHost: NSObject {
  weak var controller: ScreenController?
  private let onRest: ((SessionView) -> Void)?
  private weak var pendingWindow: UIWindow?
  private var generation: UInt = 0
  private weak var owner: SessionView?
  private weak var editor: UIView?
  private(set) var observedFrame: CGRect?
  // Where a finger holds the docked keyboard, in the root. UIKit reports the next frame when it lifts.
  var heldFrame: CGRect?
  // The list under that finger, until the page has the next frame.
  weak var draggedList: UIScrollView?
  weak var sheetTransition: UIViewControllerTransitionCoordinator?
  private var undockedFrame: CGRect?
  private(set) var laidOutMinY: CGFloat?
  #if !VIEWPORT
    fileprivate var fitting = false
  #endif
  #if FIELD
    private weak var composer: UIView?
  #endif
  private weak var resize: UIViewPropertyAnimator?
  #if FIELD && SCROLL
    private struct Lead {
      weak var scroll: UIScrollView?
      weak var field: UIView?
      let from, to: CGFloat
    }
    private var lead: Lead?
  #endif

  private static let key = Unmanaged.passUnretained(KeyboardHost.self as AnyObject).toOpaque()

  static func attached(to controller: ScreenController) -> KeyboardHost? {
    objc_getAssociatedObject(controller, key) as? KeyboardHost
  }

  static func ensure(on controller: ScreenController, onRest: ((SessionView) -> Void)? = nil) {
    guard attached(to: controller) == nil else { return }
    let host = KeyboardHost(controller: controller, onRest: onRest)
    objc_setAssociatedObject(controller, key, host, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  static func recordLayout(on controller: ScreenController, base: CGRect, minY: CGFloat?) {
    guard base.width > 0, base.height > 0 else { return }
    attached(to: controller)?.laidOutMinY = minY
  }

  @objc private func guideChanged(_ note: NSNotification) {
    guard let reported = observedFrame, reported != .zero,
      let root = controller?.viewIfLoaded, let window = root.window,
      Self.belongs(note, to: window)
    else { return }
    let guide = root.keyboardLayoutGuide.layoutFrame
    guard !guide.isEmpty, guide.minY < root.safeAreaLayoutGuide.layoutFrame.maxY else {
      let previous = undockedFrame
      undockedFrame = nil
      if let previous, previous != reported, let controller { keyboardGuideMoved(controller) }
      return
    }
    // Suggestions can stretch the guide to full width. Keep the last floating position.
    guard guide.width < root.bounds.width else { return }
    // UIKit may finish undocking before it sends a new end frame.
    let frame = root.convert(guide, to: window.screen.coordinateSpace)
    if laidOutMinY != nil {
      if frame != reported { applyKeyboardFrame(frame) }
      return
    }
    guard frame != (undockedFrame ?? reported) else { return }
    undockedFrame = frame
    if let controller { keyboardGuideMoved(controller) }
    #if FIELD && SCROLL
      revealActive(in: window)
    #endif
  }

  #if FIELD && SCROLL
    private func revealActive(in window: UIWindow) {
      guard window.isKeyWindow, !window.isHidden,
        let input = activeEditor(in: window) as? (UIView & UITextInput),
        let id = UInt32(exactly: input.tag),
        let session = controller?.sessions.first(where: { $0.views[id] === input })
      else { return }
      Self.revealInsertionPoint(input, in: session, keyboardMoved: true)
    }

    static func revealInsertionPoint(
      _ input: UIView & UITextInput, in owner: SessionView, keyboardMoved: Bool = false
    ) {
      guard input.isFirstResponder, let window = input.window, window.isKeyWindow, !window.isHidden,
        let screen = window.rootViewController as? ScreenController,
        let host = attached(to: screen),
        let id = UInt32(exactly: input.tag), owner.views[id] === input, !nativeSearchField(input)
      else { return }
      // Remember the editing field even without a software keyboard.
      // A shorter list can then check focus without searching the window.
      if host.editor !== input { host.editor = input }
      let docked = host.laidOutMinY != nil
      let frame = host.undockedFrame ?? host.observedFrame ?? .zero
      let keyboard =
        docked || frame.isEmpty ? .zero : window.convert(frame, from: window.screen.coordinateSpace)
      if docked || keyboard.intersection(window.bounds).isEmpty {
        #if VIEWPORT
          // An offscreen keyboard report is not a new edit.
          guard !keyboardMoved, !isScrolling(input) else { return }
          revealListCaret(input, in: owner, docked: docked)
        #endif
        return
      }
      guard let end = input.selectedTextRange?.end else { return }
      let caret = input.convert(input.caretRect(for: end), to: window)
      guard !caret.isEmpty, !caret.intersection(keyboard).isEmpty else { return }

      // Intersect clips from the window inward. Each scroll view’s own insets limit travel.
      var opening = window.bounds
      var choice: (UIScrollView, CGPoint)?
      let path = sequence(first: input as UIView, next: { $0.superview })
      for view in path.dropFirst().reversed() {
        let port = view as? UIScrollView
        guard port != nil || view.clipsToBounds else { continue }
        let visible = view.bounds.inset(by: port?.adjustedContentInset ?? .zero)
        let clear = visible.inset(by: credit(view, in: owner))
        let clip = view.convert(
          view.clipsToBounds ? clear.intersection(view.bounds) : clear, to: window)
        // Moving a parent carries this clip along with the caret.
        if !clip.contains(caret) { choice = nil }
        opening = opening.intersection(clip)
        guard let scroll = port else { continue }
        guard !scroll.isTracking, !scroll.isDragging, !scroll.isDecelerating else { return }
        guard !opening.isEmpty, scroll.isScrollEnabled, let key = UInt32(exactly: view.tag),
          owner.views[key] === scroll
        else { continue }
        let cursor = scroll.convert(caret, from: window)
        let exposed = scroll.convert(opening, from: window)
        let keys = scroll.convert(keyboard, from: window)
        let scale = max(1, scroll.traitCollection.displayScale)
        var best: CGFloat = .infinity
        var target = scroll.contentOffset
        func step(_ distance: CGFloat) -> CGFloat {
          (distance * scale).rounded(.awayFromZero) / scale
        }
        func tryMove(_ x: CGFloat, _ y: CGFloat) {
          let dx = step(x)
          let dy = step(y)
          let cost = dx * dx + dy * dy
          guard cost < best, exposed.contains(cursor.offsetBy(dx: -dx, dy: -dy)) else { return }
          let next = visible.offsetBy(dx: dx, dy: dy)
          guard dx == 0 || (next.minX >= 0 && next.maxX <= scroll.contentSize.width),
            dy == 0 || (next.minY >= 0 && next.maxY <= scroll.contentSize.height)
          else { return }
          best = cost
          target = CGPoint(x: scroll.contentOffset.x + dx, y: scroll.contentOffset.y + dy)
        }
        // For each exit, move just far enough on the other axis to enter the clip.
        let enterX = max(cursor.maxX - exposed.maxX, min(0, cursor.minX - exposed.minX))
        let enterY = max(cursor.maxY - exposed.maxY, min(0, cursor.minY - exposed.minY))
        tryMove(enterX, cursor.maxY - min(keys.minY, exposed.maxY))
        tryMove(enterX, cursor.minY - max(keys.maxY, exposed.minY))
        tryMove(cursor.maxX - min(keys.minX, exposed.maxX), enterY)
        tryMove(cursor.minX - max(keys.maxX, exposed.minX), enterY)
        if best.isFinite { choice = (scroll, target) }
      }
      if let (port, offset) = choice {
        endRevealTravel(port)
        port.setContentOffset(offset, animated: false)
      }
    }

    // A phone browser centres the focused field in the space above the keys, which leaves room for
    // the button after it. Scroll that far unless the document ends sooner.
    private func showWhatFollows(in window: UIWindow, grown: Lead? = nil) {
      guard let input = activeEditor(in: window), let root = controller?.viewIfLoaded,
        let keys = openKeyboardMinY(in: root),
        let owner = controller?.sessions.first(where: { Self.owns(input, in: $0) }),
        let scroll = grown?.scroll
          ?? sequence(first: input, next: { $0.superview }).dropFirst().lazy
          .compactMap({ $0 as? UIScrollView })
          .first(where: {
            $0.contentSize.height > $0.bounds.inset(by: $0.adjustedContentInset).height
          }),
        let id = UInt32(exactly: scroll.tag), owner.views[id] === scroll,
        scroll.isScrollEnabled, !scroll.isTracking
      else { return }
      let clear = scroll.bounds.inset(by: scroll.adjustedContentInset)
        .inset(by: Self.credit(scroll, in: owner))
      let bottom = min(clear.maxY, scroll.convert(CGPoint(x: 0, y: keys), from: root).y)
      let field = input.convert(input.bounds, to: scroll)
      let room = bottom - clear.minY
      guard field.height < room else { return }
      // Opening the keyboard and focusing the field both place it. Measure from the same start.
      let (offset, rest) = (scroll.contentOffset.y, scroll.adjustedContentInset.top)
      let same = lead?.scroll === scroll && lead?.field === input && lead?.to == offset + rest
      let from = (grown ?? (same ? lead : nil)).map { $0.from - rest } ?? offset
      let end = min(field.midY + room / 2, scroll.contentSize.height)
      let target = max(from, offset + end - bottom)
      if target > offset || (grown != nil && target < offset) { scroll.contentOffset.y = target }
      lead = Lead(
        scroll: scroll, field: input, from: from + rest, to: scroll.contentOffset.y + rest)
    }

    // UIKit can grow a sheet after its keyboard opens. Place the field again in the larger
    // space, unless the reader has scrolled since.
    fileprivate func placeAgain(in owner: SessionView, framing: Set<UInt32>) -> (() -> Void)? {
      guard let lead, lead.to > lead.from, let scroll = lead.scroll, let window = scroll.window,
        abs(scroll.contentOffset.y + scroll.adjustedContentInset.top - lead.to) < 0.5,
        !scroll.isDecelerating, let id = UInt32(exactly: scroll.tag), framing.contains(id),
        owner.views[id] === scroll, lead.field === activeEditor(in: window)
      else { return nil }
      let height = scroll.bounds.height
      return {
        if scroll.bounds.height > height { self.showWhatFollows(in: window, grown: lead) }
      }
    }

    @objc private func focusMoved(_ note: NSNotification) {
      // UIKit reveals the field itself first.
      DispatchQueue.main.async { [weak self] in
        guard let self, let input = note.object as? UIView, input.isFirstResponder,
          let window = input.window, window === self.controller?.viewIfLoaded?.window
        else { return }
        UIView.animate(withDuration: 0.25) { self.showWhatFollows(in: window) }
      }
    }

    private static func credit(_ view: UIView, in owner: SessionView) -> UIEdgeInsets {
      guard let id = UInt32(exactly: view.tag), owner.views[id] === view else { return .zero }
      return reorderCredit(owner, id)
    }
  #endif

  private init(controller: ScreenController, onRest: ((SessionView) -> Void)?) {
    self.onRest = onRest
    self.controller = controller
    super.init()
    func observe(_ action: Selector, _ names: Notification.Name...) {
      for name in names {
        NotificationCenter.default.addObserver(self, selector: action, name: name, object: nil)
      }
    }
    observe(
      #selector(handleKeyboard(_:)), UIResponder.keyboardWillChangeFrameNotification,
      UIResponder.keyboardWillShowNotification, UIResponder.keyboardWillHideNotification)
    #if FIELD && SCROLL
      let follows = true
    #else
      let follows = followsKeyboardGuide(controller)
    #endif
    if follows {
      controller.viewIfLoaded?.keyboardLayoutGuide.followsUndockedKeyboard = true
      observe(#selector(guideChanged(_:)), UIResponder.keyboardDidChangeFrameNotification)
    }
    #if FIELD && SCROLL
      observe(
        #selector(focusMoved(_:)), UITextField.textDidBeginEditingNotification,
        UITextView.textDidBeginEditingNotification)
    #endif
    #if !FIELD
      guard onRest != nil else { return }
    #endif
    observe(
      #selector(editingBegan(_:)), UITextField.textDidBeginEditingNotification,
      UITextView.textDidBeginEditingNotification)
    #if FIELD
      guard onRest != nil else { return }
    #endif
    observe(
      #selector(expire(_:)), UIWindow.didResignKeyNotification, UIWindow.didBecomeHiddenNotification
    )
    observe(
      #selector(settled(_:)), UIResponder.keyboardDidChangeFrameNotification,
      UIResponder.keyboardDidShowNotification, UIResponder.keyboardDidHideNotification)
  }

  deinit { NotificationCenter.default.removeObserver(self) }

  private static func endFrame(_ note: NSNotification) -> CGRect? {
    (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue
  }

  @objc private func handleKeyboard(_ notification: NSNotification) {
    let root = controller?.viewIfLoaded
    if let window = root?.window, !Self.belongs(notification, to: window) { return }
    let end = Self.endFrame(notification)
    let rect: CGRect
    if notification.name == UIResponder.keyboardWillHideNotification {
      // A pinch can report a hide at the floating destination. Confirm it with the guide.
      if let end, end == observedFrame || end == undockedFrame, let root, let window = root.window {
        let live = root.keyboardLayoutGuide.layoutFrame
        if !live.isEmpty, live.width < root.bounds.width, live.intersects(root.bounds),
          root.convert(live, to: window.screen.coordinateSpace) == end
        {
          return
        }
      }
      rect = .zero
    } else {
      guard let end else { return }
      rect =
        (end.origin.x + end.origin.y + end.size.width + end.size.height).isFinite ? end : .zero
    }
    applyKeyboardFrame(rect, info: notification.userInfo)
  }

  private func applyKeyboardFrame(_ rect: CGRect, info: [AnyHashable: Any]? = nil) {
    if onRest != nil { cancelPending() }
    heldFrame = nil
    defer { draggedList = nil }
    let moved = observedFrame != rect && undockedFrame != rect
    if rect == .zero || (moved && !rect.isEmpty) { undockedFrame = nil }
    observedFrame = rect
    guard let controller, let root = controller.viewIfLoaded else { return }
    let minY = openKeyboardMinY(in: root)
    // The last editor owns the final zero on undock, even after it resigns.
    if onRest != nil, let window = root.window, !window.isHidden, window.isKeyWindow,
      minY == nil || selectEditor(in: controller, window: window),
      let owner, owner.window === window, controller.sessions.contains(where: { $0 === owner })
    {
      pendingWindow = window
    }
    let resized = minY != laidOutMinY
    let opened = laidOutMinY == nil && minY != nil
    if resized {
      root.setNeedsLayout()
      guard let window = root.window else { return }
      #if FIELD
        let startsHidden = laidOutMinY == nil && resize?.state != .active
      #endif
      prepareResize(to: minY)
      if let duration = info?[UIResponder.keyboardAnimationDurationUserInfoKey] as? TimeInterval,
        duration.isFinite, duration > 0
      {
        let raw = info?[UIResponder.keyboardAnimationCurveUserInfoKey] as? Int ?? 0
        // A nested convenience animator cannot stop. Use a separate one and keep the
        // keyboard’s duration even when its curve has no public UIView name.
        let animator =
          raw > UIView.AnimationCurve.linear.rawValue
          ? UIViewPropertyAnimator(duration: duration, dampingRatio: 1)
          : UIViewPropertyAnimator(duration: duration, curve: .init(rawValue: raw) ?? .easeInOut)
        animator.addAnimations {
          self.fitPage(controller)
          #if FIELD && SCROLL
            if opened { self.showWhatFollows(in: window) }
          #endif
        }
        resize = animator
        #if FIELD
          let rows =
            raw > UIView.AnimationCurve.linear.rawValue
            ? composerRows(in: window, opening: minY != nil) : []
        #endif
        animator.startAnimation()
        #if FIELD
          alignComposer(rows, in: window, startsHidden: startsHidden, endsHidden: minY == nil)
        #endif
      } else {
        root.layoutIfNeeded()
        #if FIELD && SCROLL
          if opened { showWhatFollows(in: window) }
        #endif
      }
    }
    if moved || resized { keyboardGuideMoved(controller) }
    #if FIELD && SCROLL
      if moved, minY == nil, !rect.isEmpty, let window = root.window {
        revealActive(in: window)
      }
    #endif
  }

  func prepareResize(to minY: CGFloat?) {
    #if FIELD && SCROLL
      // The space a shorter keyboard leaves must not move the form.
      if (minY ?? .infinity) > (laidOutMinY ?? .infinity) { lead = nil }
    #endif
    #if FIELD
      composer?.layer.removeAnimation(forKey: "keyboardEdge")
      composer = nil
    #endif
    // A layout without a duration would add the unfinished motion to its frames.
    guard let resize, resize.state == .active else { return }
    resize.stopAnimation(true)
    #if SCROLL
      // A reveal that travels with this resize stops where it is too. A finger keeps its list.
      for session in controller?.sessions ?? [] {
        for case let port as UIScrollView in session.views.values
        where !port.isTracking && !port.isDragging { endRevealTravel(port) }
      }
    #endif
  }

  // Finish the new layout in this turn.
  func fitPage(_ controller: ScreenController) {
    // UIKit ends an overscroll when the height changes. One at the start of the dragged list
    // does not depend on the height, and the bounce goes on from it.
    let list = draggedList.flatMap { $0.contentOffset.y < -$0.adjustedContentInset.top ? $0 : nil }
    let start = list?.contentOffset.y ?? 0
    defer { list?.contentOffset.y = start }
    #if VIEWPORT
      controller.view.layoutIfNeeded()
      // A session that keeps its size can still read the keyboard.
      for view in controller.sessions { view.publishLayout() }
    #else
      let previous = fitting
      fitting = true
      defer { fitting = previous }
      controller.view.layoutIfNeeded()
    #endif
  }

  #if FIELD
    // Capture the editor's ancestors before UIKit commits their destination frames.
    private func composerRows(in window: UIWindow, opening: Bool) -> [(UIView, CGRect)] {
      var rows: [(UIView, CGRect)] = []
      let held = editor.flatMap { $0.window === window ? $0 : nil }
      var next = opening ? activeEditor(in: window) : held ?? activeEditor(in: window)
      while let view = next {
        rows.append((view, view.convert(view.bounds, to: window)))
        if view is SessionView { return rows }
        next = view.superview
      }
      return []
    }

    // The row rests above the bar. Until the keyboard reaches it, cancel its spring motion.
    // Beyond that point, add the distance still separating the row from the keyboard.
    private func alignComposer(
      _ rows: [(UIView, CGRect)], in window: UIWindow, startsHidden: Bool, endsHidden: Bool
    ) {
      guard let (session, frame) = rows.last else { return }
      // A hidden keyboard rests below the safe area. On reversal the session keeps
      // the edge where the previous spring stopped.
      let start = startsHidden ? window.bounds.maxY : frame.maxY
      let end = endsHidden ? window.bounds.maxY : session.convert(session.bounds, to: window).maxY
      let travel = start - end
      let opening = travel > 0
      // Prefer the editor's own moving row over a page whose header also moves.
      for (row, before) in rows.dropLast() {
        guard row.window === window else { return }
        let after = row.convert(row.bounds, to: window)
        let move = opening ? before.maxY - after.maxY : after.maxY - before.maxY
        let gap = abs(travel) - move
        let edge = opening ? end - after.maxY : start - before.maxY
        // A page that only shortens at its bottom must keep its header still.
        let lift = opening ? before.minY - after.minY : after.minY - before.minY
        guard abs(edge) < 1, lift > 1, move > 1, gap > 1,
          let spring = row.layer.animation(forKey: "position") as? CASpringAnimation
        else { continue }
        let correction = CAKeyframeAnimation(keyPath: "position.y")
        // UIKit's keyboard and our interruptible resize can have different stiffness
        // even at the same duration. Read the enclosing animation on a detached view.
        let probe = UIView()
        probe.center.y = 1
        let keyboard = probe.layer.animation(forKey: "position") as? CASpringAnimation ?? spring
        let pageRate = (spring.stiffness / spring.mass).squareRoot()
        let keyboardRate = (keyboard.stiffness / keyboard.mass).squareRoot()
        let steps = 192
        correction.values = (0...steps).map { step -> CGFloat in
          if step == 0 || step == steps { return 0 }
          let time = spring.duration * CGFloat(step) / CGFloat(steps)
          func raised(_ rate: CGFloat) -> CGFloat {
            let t = rate * time
            let remaining = (1 + t) * exp(-t)
            return opening ? 1 - remaining : remaining
          }
          return move * raised(pageRate) - max(0, abs(travel) * raised(keyboardRate) - gap)
        }
        correction.isAdditive = true
        correction.duration = spring.duration
        correction.beginTime = spring.beginTime
        row.layer.add(correction, forKey: "keyboardEdge")
        composer = row
        return
      }
    }
  #endif

  // An editor in a sheet or search bar can sit outside its session’s view hierarchy.
  static func owns(_ input: UIView, in view: SessionView) -> Bool {
    guard let window = view.window, input.window === window else { return false }
    #if FIELD
      if let host = (input as? any TextInputView)?.textInputHost {
        guard host === view, let id = UInt32(exactly: input.tag) else { return false }
        return host.views[id] === input
      }
      // A replaced search field can still be attached during the transition.
      if nativeSearchField(input) { return false }
    #endif
    return input.isDescendant(of: view)
  }

  private func activeEditor(in window: UIWindow, search: Bool = true) -> UIView? {
    if let editor, editor.window === window, editor.isFirstResponder { return editor }
    guard search else { return nil }
    editor = Self.firstResponder(in: window)
    return editor
  }

  private func selectEditor(in controller: ScreenController, window: UIWindow) -> Bool {
    // Retain the recipient of a future dismissal after the editor resigns.
    guard let input = activeEditor(in: window),
      let view = controller.sessions.first(where: { Self.owns(input, in: $0) })
    else { return false }
    owner = view
    return true
  }

  static func firstResponder(in view: UIView) -> UIView? {
    // Look past forwarding containers and stop before the editor’s private subviews.
    let focused = view.isFirstResponder
    if focused && (view is UITextField || view is UITextView) { return view }
    for child in view.subviews {
      if let input = firstResponder(in: child) { return input }
    }
    return focused ? view : nil
  }

  private func cancelPending() {
    generation &+= 1
    pendingWindow = nil
  }

  // Focus can move between key windows without a hide or frame change.
  @objc private func editingBegan(_ note: NSNotification) {
    guard let input = note.object as? UIView, let window = input.window,
      window.isKeyWindow, !window.isHidden,
      let controller, let host = controller.viewIfLoaded?.window,
      host.screen === window.screen
    else { return }
    #if FIELD
      if onRest == nil {
        if window === host { editor = input }
        return
      }
    #endif
    let target = window === host ? controller.sessions.first { Self.owns(input, in: $0) } : nil
    if target !== owner { retireEditor() }
    if let target {
      owner = target
      editor = input
    }
  }

  @objc private func expire(_ note: NSNotification) {
    guard let window = note.object as? UIWindow,
      window === pendingWindow || window === owner?.window
    else { return }
    retireEditor()
  }

  private func retireEditor() {
    cancelPending()
    owner = nil
    editor = nil
  }

  private static func belongs(_ note: NSNotification, to window: UIWindow) -> Bool {
    if let screen = note.object as? UIScreen, screen !== window.screen { return false }
    return note.userInfo?[UIResponder.keyboardIsLocalUserInfoKey] as? Bool != false
  }

  @objc private func settled(_ note: NSNotification) {
    guard let onRest, let controller, let window = pendingWindow, Self.belongs(note, to: window)
    else { return }
    guard controller.viewIfLoaded?.window === window, !window.isHidden, window.isKeyWindow else {
      cancelPending()
      return
    }
    let end =
      note.name == UIResponder.keyboardDidHideNotification ? CGRect.zero : Self.endFrame(note)
    guard let end, end == observedFrame, let view = owner else { return }
    let current = generation
    // Removing a field can finish dismissal before the queued viewport report runs.
    DispatchQueue.main.async { [weak self, weak view, weak window] in
      guard let self, self.generation == current, let window, self.pendingWindow === window,
        !window.isHidden, window.isKeyWindow, let view, view.window === window,
        let controller = self.controller, controller.sessions.contains(where: { $0 === view })
      else { return }
      if openKeyboardMinY(in: controller.view) == nil {
        self.retireEditor()
      } else {
        self.cancelPending()
        guard let input = self.activeEditor(in: window), Self.owns(input, in: view) else { return }
      }
      onRest(view)
    }
  }

  // A sheet above the keyboard still needs the guide in its own coordinates.
  static func keyboardGuide(in view: UIView) -> (UInt8, CGRect)? {
    guard let window = view.window, let screen = window.rootViewController as? ScreenController,
      let root = screen.viewIfLoaded, let host = attached(to: screen)
    else { return nil }
    var local: CGRect
    let docked: Bool
    if let reported = host.observedFrame {
      guard reported != .zero else { return (1, .zero) }
      (local, docked) = host.resolve(reported, in: root)
      if !docked {
        // The guide can move while notifications still report a line at the bottom.
        let live = root.keyboardLayoutGuide.layoutFrame
        if !live.isEmpty, live.width < root.bounds.width,
          live.minY < root.safeAreaLayoutGuide.layoutFrame.maxY
        {
          local = live
        } else if let floating = host.undockedFrame {
          local = root.convert(floating, from: window.screen.coordinateSpace)
        }
      }
    } else if let frame = dockedKeyboardFrame(in: root) {
      docked = true
      local = frame
    } else {
      docked = false
      let guide = root.keyboardLayoutGuide.layoutFrame
      guard guide.minY < root.safeAreaLayoutGuide.layoutFrame.maxY else { return (1, .zero) }
      local = guide
    }
    guard !local.intersection(root.bounds).isEmpty else { return (1, .zero) }
    let rect = view.convert(local, from: root).offsetBy(
      dx: -view.bounds.minX, dy: -view.bounds.minY)
    return (docked ? 2 : 3, rect)
  }

  fileprivate static func observer(for host: UIView) -> KeyboardHost? {
    var at: UIResponder? = host.next
    while let current = at, !(current is ScreenController) { at = current.next }
    guard let screen = at as? ScreenController else { return nil }
    return attached(to: screen)
  }

  static func overlapRect(in host: UIView) -> CGRect? {
    guard let source = observer(for: host), let screenRect = source.observedFrame,
      let root = source.controller?.viewIfLoaded
    else { return nil }
    let sample = source.resolve(screenRect, in: root)
    guard sample.docked else { return .zero }
    let frame = root === host ? sample.frame : host.convert(sample.frame, from: root)
    let overlap = host.bounds.intersection(frame)
    return overlap.isEmpty ? .zero : overlap
  }

  func resolve(_ screenRect: CGRect, in root: UIView) -> (frame: CGRect, docked: Bool) {
    guard !screenRect.isEmpty else { return (.zero, false) }
    if let heldFrame { return (heldFrame, true) }
    let local =
      root.window.map { root.convert(screenRect, from: $0.screen.coordinateSpace) }
      ?? root.convert(screenRect, from: nil)
    // A floating keyboard can span a child without docking in the window.
    let bounds = root.bounds
    let safe = bounds.inset(by: root.safeAreaInsets)
    guard (local.origin.x + local.origin.y + local.size.width + local.size.height).isFinite,
      local.minX <= safe.minX + 1, local.maxX >= safe.maxX - 1,
      local.minY < bounds.maxY, local.maxY >= bounds.maxY - 1
    else { return (local, false) }

    // During a back swipe the docked guide can travel sideways with the
    // outgoing page. Its height still follows the returning editor.
    guard local.minX <= bounds.minX + 0.5, local.maxX >= bounds.maxX - 0.5
    else { return (local, true) }
    let guide = root.keyboardLayoutGuide.layoutFrame
    guard guide.minX >= bounds.maxX || guide.maxX <= bounds.minX, guide.maxY.isFinite,
      guide.width >= bounds.width - 1, guide.maxY >= bounds.maxY - 1,
      guide.minY < safe.maxY - 0.5, guide.minY >= bounds.minY
    else { return (local, true) }
    guard let window = root.window, window.isKeyWindow, !window.isHidden,
      let input = activeEditor(in: window), input is UITextField || input is UITextView,
      controller?.sessions.contains(where: { Self.owns(input, in: $0) }) == true
    else { return (.zero, false) }
    return (CGRect(x: bounds.minX, y: guide.minY, width: bounds.width, height: guide.height), true)
  }
}

#if !VIEWPORT
  // An app that reads no viewport publishes a layout only while the keyboard resizes it.
  @MainActor func publishesLayout(_ host: SessionView) -> Bool {
    KeyboardHost.observer(for: host)?.fitting == true
  }
#endif

#if FIELD && SCROLL
  @MainActor func placeFieldAgain(in owner: SessionView, framing: Set<UInt32>) -> (() -> Void)? {
    framing.isEmpty
      ? nil : KeyboardHost.observer(for: owner)?.placeAgain(in: owner, framing: framing)
  }
#endif

#if FIELD && SCROLL && VIEWPORT
  extension KeyboardHost {
    // Ignore the text view tracking its own selection tap. Enclosing scrolls still take priority.
    private static func isScrolling(_ input: UIView) -> Bool {
      sequence(first: input, next: { $0.superview }).dropFirst().contains { view in
        guard let scroll = view as? UIScrollView else { return false }
        return scroll.isTracking || scroll.isDragging || scroll.isDecelerating
      }
    }

    fileprivate static func inlineEditor(in owner: SessionView, search: Bool) -> (
      UIView & UITextInput
    )? {
      guard let window = owner.window, window.isKeyWindow, !window.isHidden,
        let screen = window.rootViewController as? ScreenController,
        let input = attached(to: screen)?.activeEditor(in: window, search: search)
          as? (UIView & UITextInput),
        owns(input, in: owner), !nativeSearchField(input), !isScrolling(input)
      else { return nil }
      return input
    }

    fileprivate enum CaretPosition {
      case hidden, visible, lowerEdge
    }

    fileprivate static func caretPosition(
      _ input: UIView & UITextInput, in scroll: UIScrollView, owner: SessionView,
      resizing: Bool = false
    ) -> CaretPosition {
      let clip = scroll.bounds.inset(by: scroll.adjustedContentInset)
        .inset(by: credit(scroll, in: owner))
      let field = input.convert(input.bounds, to: scroll)
      guard !clip.isEmpty, !field.isEmpty else { return .hidden }
      if resizing, field.height <= clip.height, field.minX >= clip.minX, field.maxX <= clip.maxX {
        let tolerance = 0.5 / max(1, scroll.traitCollection.displayScale)
        if abs(field.maxY - clip.maxY) <= tolerance,
          let id = UInt32(exactly: scroll.tag), owner.scrollInsets.applied[id]?.keyboard == true
        {
          return .lowerEdge
        }
        if #available(iOS 17.4, *), field.maxY > clip.maxY,
          let port = scroll as? ViewportScroll, port.isScrollAnimating, port.animatedReveal == field
        {
          return .lowerEdge
        }
      }
      // Only a partially clipped editor needs a text layout query.
      guard clip.intersects(field) else { return .hidden }
      if clip.contains(field) { return .visible }
      guard let end = input.selectedTextRange?.end else { return .hidden }
      let caret = input.convert(input.caretRect(for: end), to: scroll)
      return !caret.isEmpty && clip.contains(caret) ? .visible : .hidden
    }

    static func prepareCaretReveal(
      in scroll: UIScrollView, owner: SessionView, previous: CGFloat?, clearance: CGFloat
    ) -> (() -> Void)? {
      guard previous != clearance, scroll.isScrollEnabled,
        let input = inlineEditor(in: owner, search: true),
        input.isDescendant(of: scroll),
        caretPosition(input, in: scroll, owner: owner) != .hidden
      else { return nil }
      return {
        guard inlineEditor(in: owner, search: false) === input, input.isDescendant(of: scroll)
        else { return }
        reveal(input, in: scroll, owner: owner)
      }
    }

    fileprivate static func reveal(
      _ input: UIView & UITextInput, in scroll: UIScrollView, owner: SessionView
    ) {
      guard scroll.isScrollEnabled, let end = input.selectedTextRange?.end else { return }
      let paid = credit(scroll, in: owner)
      let visible = scroll.bounds.inset(by: scroll.adjustedContentInset).inset(by: paid)
      let caret = input.convert(input.caretRect(for: end), to: scroll)
      guard !visible.isEmpty, !caret.isEmpty, !visible.contains(caret) else { return }
      // Fit the editor around the caret vertically and reveal only the caret horizontally.
      let field = input.convert(input.bounds, to: scroll)
      let height = min(visible.height, field.height)
      let top = min(max(field.minY, caret.midY - height / 2), field.maxY - height)
      // Include edges cleared by document padding without extending native scroll travel.
      let target = CGRect(
        x: caret.minX - paid.left, y: top - paid.top,
        width: caret.width + paid.left + paid.right, height: height + paid.top + paid.bottom)
      scroll.scrollRectToVisible(target, animated: false)
    }
  }

  // A port that ends at the docked keyboard already paid for it in its frame.
  @MainActor private func endsAtKeyboard(_ scroll: UIScrollView) -> Bool {
    guard let screen = scroll.window?.rootViewController as? ScreenController,
      let root = screen.viewIfLoaded, let top = openKeyboardMinY(in: root)
    else { return false }
    let edge = scroll.convert(scroll.bounds, to: root).maxY
    return abs(edge - top) <= 1 / max(1, scroll.traitCollection.displayScale)
  }

  @MainActor private func forEditorScroll(
    _ input: UIView, in owner: SessionView, _ visit: (UIScrollView, UInt32) -> Void
  ) {
    var parent = input.superview
    while let view = parent, view !== owner {
      if let scroll = view as? UIScrollView, let id = UInt32(exactly: view.tag),
        owner.views[id] === scroll
      {
        visit(scroll, id)
      }
      parent = view.superview
    }
  }

  // An enclosing scroll view can clip the caret even after the editor reveals it.
  @MainActor private func revealListCaret(
    _ input: UIView & UITextInput, in owner: SessionView, docked: Bool
  ) {
    forEditorScroll(input, in: owner) { scroll, id in
      if !docked || owner.scrollInsets.applied[id]?.keyboard == true || endsAtKeyboard(scroll) {
        KeyboardHost.reveal(input, in: scroll, owner: owner)
      }
    }
  }

  // Check the old opening before changing frames or scroll extents.
  // A reader who scrolled away from the editor stays in place.
  @MainActor func followVisibleCaret(in owner: SessionView, framing: Set<UInt32>) -> (() -> Void)? {
    guard !framing.isEmpty, let input = KeyboardHost.inlineEditor(in: owner, search: false)
    else { return nil }
    var ports: [(UInt32, UIScrollView, CGSize, Bool)] = []
    forEditorScroll(input, in: owner) { scroll, id in
      guard framing.contains(id), scroll.isScrollEnabled, !(scroll is UITextView) else { return }
      let position = KeyboardHost.caretPosition(input, in: scroll, owner: owner, resizing: true)
      guard position != .hidden else { return }
      ports.append((id, scroll, scroll.bounds.size, position == .lowerEdge))
    }
    guard !ports.isEmpty else { return nil }
    return {
      guard KeyboardHost.inlineEditor(in: owner, search: false) === input else { return }
      for (id, scroll, size, atEdge) in ports {
        guard owner.views[id] === scroll, input.isDescendant(of: scroll), scroll.isScrollEnabled
        else { continue }
        let reflow = size.width != scroll.bounds.width
        guard reflow || scroll.bounds.height < size.height else { continue }
        // The old animation can still be heading for a row below the
        // new document end. Finish the same reveal at its new position.
        if atEdge, reflow, owner.scrollInsets.applied[id]?.keyboard == true {
          let inset = scroll.adjustedContentInset
          let opening = scroll.bounds.inset(by: inset).inset(by: reorderCredit(owner, id))
          let field = input.convert(input.bounds, to: scroll)
          if field.height <= opening.height {
            var target = scroll.contentOffset
            let end = scroll.contentSize.height + inset.bottom - scroll.bounds.height
            target.y = max(-inset.top, min(end, target.y + field.maxY - opening.maxY))
            endRevealTravel(scroll)
            scroll.setContentOffset(target, animated: false)
            continue
          }
        }
        KeyboardHost.reveal(input, in: scroll, owner: owner)
      }
    }
  }
#endif

@inline(__always) private func followsKeyboardGuide<T: UIViewController>(_: T) -> Bool { false }
@inline(__always) func keyboardGuideMoved<T: UIViewController>(_: T) {}
private func endRevealTravel(_: some UIScrollView) {}
