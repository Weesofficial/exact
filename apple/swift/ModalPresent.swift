import UIKit

#if BACK_GUARDS && !NAV_CHROME
  extension UINavigationItem {
    var routeBackAction: UIAction? {
      get { backAction }
      set { backAction = newValue }
    }
  }
#endif

#if BACK_GUARDS
  class GuardedNavigationController: RouteStack {
    let outlet: UInt32

    init(outlet: UInt32) {
      self.outlet = outlet
      super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { return nil }

    private lazy var edge = PopGuard()
    private lazy var content = PopGuard()
    private weak var completing: UIViewController?

    func expectCompletion(_ destination: UIViewController?) { completing = destination }

    func consumeCompletion(_ destination: UIViewController) -> Bool {
      let expected = completing
      completing = nil
      return expected === destination
    }

    override func viewDidLayoutSubviews() {
      super.viewDidLayoutSubviews()
      // A restored sheet can hide its bar after UIKit has installed the gesture delegates.
      updatePopGuard()
    }

    // A replacement hides UIKit's Back button even while the bar is visible.
    fileprivate var needsPopDelegate: Bool {
      viewControllers.count > 1
        && (isNavigationBarHidden || topViewController?.navigationItem.hidesBackButton == true)
    }

    func updatePopGuard() {
      let guarded = topViewController?.navigationItem.routeBackAction != nil
      edge.stack = needsPopDelegate ? self : nil
      edge.update(interactivePopGestureRecognizer, guarded: guarded || edge.stack != nil)
      if #available(iOS 26.0, *) {
        content.stack = edge.stack
        content.update(
          interactiveContentPopGestureRecognizer, guarded: guarded || content.stack != nil)
      }
    }
  }

  // Changing Back does not lay out the navigation view, so the guard needs its own update.
  @MainActor func refreshPopGuard(_ controller: UIViewController) {
    (controller.navigationController as? GuardedNavigationController)?.updatePopGuard()
  }

  private final class PopGuard: NSObject, UIGestureRecognizerDelegate {
    private weak var platform: UIGestureRecognizerDelegate?

    func update(_ recognizer: UIGestureRecognizer?, guarded: Bool) {
      guard let recognizer else { return }
      if guarded && recognizer.delegate !== self {
        platform = recognizer.delegate
        recognizer.delegate = self
      } else if !guarded && recognizer.delegate === self {
        recognizer.delegate = platform
        platform = nil
      }
    }

    weak var stack: GuardedNavigationController?

    func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
      guard let nav = stack, nav.needsPopDelegate,
        nav.transitionCoordinator == nil, nav.presentedViewController == nil,
        let item = nav.topViewController?.navigationItem, item.routeBackAction == nil,
        !item.hidesBackButton || item.leftBarButtonItem?.isEnabled == true
      else { return false }
      if gestureRecognizer === nav.interactivePopGestureRecognizer { return true }
      guard let pan = gestureRecognizer as? UIPanGestureRecognizer, let view = pan.view else {
        return false
      }
      let travel = pan.translation(in: view)
      // UIKit can report rounding noise for translation when recognition starts.
      let velocity = pan.velocity(in: view)
      let direction = velocity == .zero ? travel : velocity
      let forward =
        view.effectiveUserInterfaceLayoutDirection == .rightToLeft ? -direction.x : direction.x
      // After a cancellation UIKit can ask again before it reports any motion.
      guard direction == .zero || forward > abs(direction.y) else { return false }
      let point = pan.location(in: view)
      var hit = view.hitTest(CGPoint(x: point.x - travel.x, y: point.y - travel.y), with: nil)
      while let child = hit, child !== view {
        if child is UISlider || child is UITextField || child is UITextView { return false }
        if let scroll = child as? UIScrollView, gestureScrollAxes(scroll) & 1 != 0 { return false }
        hit = child.superview
      }
      return true
    }
  }
#endif

/// A runtime override takes precedence over the route's initial height.
@MainActor func configureSheetDetents(
  _ sheet: UISheetPresentationController,
  overrideDetents: [UISheetPresentationController.Detent]?,
  declared: () -> [UISheetPresentationController.Detent]?,
  declaredInitial: () -> UISheetPresentationController.Detent.Identifier?
) {
  guard var detents = overrideDetents ?? declared() else { return }
  var initial = overrideDetents == nil ? declaredInitial() : nil
  // UIKit requires ascending heights. Preserve the requested initial height.
  if detents.map(\.identifier) == [.large, .medium] {
    detents.reverse()
    initial = initial ?? .large
  }
  sheet.detents = detents
  if let initial { sheet.selectedDetentIdentifier = initial }
  sheet.prefersGrabberVisible = detents.count > 1
}

/// UIKit can decline a presentation without running its completion.
@MainActor func canPresentModal(from host: UIViewController) -> Bool {
  host.viewIfLoaded?.window != nil && !host.isBeingPresented && !host.isBeingDismissed
    && host.presentedViewController == nil
}

/// Return true once UIKit accepts the modal. Retry after the transition or, if the
/// coordinator declines the callback, after a short delay. Outside a transition the
/// caller retries when the host enters a window or its current modal closes.
@MainActor func presentModal(
  _ modal: UIViewController, from host: UIViewController,
  animated: Bool = false,
  retry: @escaping @MainActor () -> Void
) -> Bool {
  if canPresentModal(from: host), modal.presentingViewController == nil {
    let shouldAnimate = shouldAnimateTransition(animated, in: host.viewIfLoaded)
    withAnimationsEnabled(shouldAnimate) {
      host.present(modal, animated: shouldAnimate)
    }
    if modal.presentingViewController != nil { return true }
  }
  retryPresentation(modal, from: host, retry: retry)
  return false
}

/// Record each group only when UIKit presents it above the previous one.
@MainActor final class ModalChain {
  var navigation: [UInt32: UINavigationController] = [:]
  var outlets: [UInt32: UInt32] = [:]
  var order: [UInt32] = []
  var inspectorEdit: (body: UIView, root: UIView, finish: () -> Void)?

  func holdsEditor(_ body: UIView, under root: UIView) -> Bool {
    inspectorEdit?.body === body && inspectorEdit?.root === root
  }

  var inspectorFills: (owner: ObjectIdentifier?, route: UInt32, scroll: UInt32) = (nil, 0, 0)
  var reportedBounds: [UInt32: CGSize] = [:]
  var boundsUpdatePending = false
  var resizingSheet = false
  weak var heldSheetLayout: UIView?
  var dismissalOwners: [UInt32: (visit: UInt64, node: UInt32, generation: UInt32)] = [:]

  /// A fullscreen presentation detaches the presenter's view from its window.
  var presentedWindow: UIWindow? {
    for group in order.reversed() {
      if let window = navigation[group]?.viewIfLoaded?.window { return window }
    }
    return nil
  }
  var pendingAnimated = false
  var needsEntryReconcile = false
  private var retiring: [UINavigationController] = []
  private var displaced: [(epoch: UInt64, nav: UINavigationController)] = []
  private var dismissEpoch: UInt64 = 0

  func group(of controller: UIViewController?) -> UInt32? {
    navigation.first { $0.value === controller }?.key
  }

  // An undimmed sheet can leave the presenter or a lower sheet interactive.
  func reorderView(_ layer: CALayer?) -> UIView? {
    guard let layer else { return nil }
    return navigation.values.first { nav in
      guard let view = nav.viewIfLoaded, view.window != nil, !view.isHidden else { return false }
      return sequence(first: layer, next: \.superlayer).contains(view.layer) && !isRetiring(nav)
    }?.viewIfLoaded
  }

  /// The topmost visible window-attached modal view across active, retiring, and displaced chains.
  var windowedView: UIView? {
    let isVisible: (UIView?) -> Bool = { $0?.window != nil && $0?.isHidden == false }
    return order.last { isVisible(navigation[$0]?.viewIfLoaded) }
      .flatMap { navigation[$0]?.viewIfLoaded }
      ?? retiring.last { isVisible($0.viewIfLoaded) }?.viewIfLoaded
      ?? displaced.last { isVisible($0.nav.viewIfLoaded) }?.nav.viewIfLoaded
  }

  /// Whether `controller` or an ancestor is a retiring or displaced modal waiting to dismiss.
  func isRetiring(_ controller: UIViewController) -> Bool {
    sequence(first: controller, next: \.presentingViewController).contains { vc in
      retiring.contains { $0 === vc }
        || displaced.contains {
          ($0.epoch == dismissEpoch || $0.nav.isBeingDismissed) && $0.nav === vc
        }
    }
  }

  func holdsRetiringController(_ controller: UIViewController) -> Bool {
    retiring.contains { nav in
      nav.presentingViewController != nil && nav.viewControllers.contains { $0 === controller }
    }
  }

  /// Wait for the whole presentation chain to settle. Retry a cancelled interactive
  /// dismissal while shouldProceed() still holds.
  private func dismissWhenReady(
    _ nav: UINavigationController, animated: Bool,
    shouldProceed: @escaping @MainActor () -> Bool,
    afterDismiss: @escaping @MainActor () -> Void
  ) {
    // A late completion from a refused attempt can follow the retry.
    var pending: (@MainActor () -> Void)? = afterDismiss
    attemptDismissal(
      nav, animated: animated, attemptsLeft: modalRetryLimit,
      shouldProceed: { pending != nil && shouldProceed() }
    ) {
      let action = pending
      pending = nil
      action?()
    }
  }

  private func attemptDismissal(
    _ nav: UINavigationController, animated: Bool, attemptsLeft: Int,
    shouldProceed: @escaping @MainActor () -> Bool,
    finishOnce: @escaping @MainActor () -> Void
  ) {
    guard shouldProceed() else { return }
    guard let presenter = nav.presentingViewController else { return finishOnce() }
    let chain = Array(sequence(first: nav as UIViewController, next: \.presentedViewController))
    let step: @MainActor (Int) -> Void = { [weak self, weak nav] left in
      guard let self, let nav else { return }
      self.attemptDismissal(
        nav, animated: animated, attemptsLeft: left, shouldProceed: shouldProceed,
        finishOnce: finishOnce)
    }
    func waitAndRetry(_ coordinator: UIViewControllerTransitionCoordinator?) {
      waitForTransitionRetry(
        coordinator: coordinator, attemptsLeft: attemptsLeft,
        operation: "modal dismissal transition",
        onExhausted: {
          guard let presenter = nav.presentingViewController else { return finishOnce() }
          presenter.dismiss(animated: false, completion: finishOnce)
          if nav.presentingViewController != nil { finishOnce() }
        },
        retry: { step(attemptsLeft - 1) })
    }
    if presenter.isBeingPresented || chain.contains(where: \.isBeingPresented) {
      return waitAndRetry(
        chain.compactMap(\.transitionCoordinator).first ?? presenter.transitionCoordinator)
    }
    if nav.isBeingDismissed {
      waitAndRetry(nav.transitionCoordinator ?? presenter.transitionCoordinator)
      return
    }
    if chain.dropFirst().contains(where: { child in
      child.isBeingDismissed
        || (child.modalPresentationStyle == .fullScreen && retiring.contains { $0 === child })
    }) {
      return waitAndRetry(
        chain.dropFirst().compactMap(\.transitionCoordinator).first ?? nav.transitionCoordinator)
    }
    let visibleView =
      chain.last(where: { $0.viewIfLoaded?.window != nil })?.viewIfLoaded ?? nav.viewIfLoaded
    let animate = shouldAnimateTransition(animated, in: visibleView)
    if let fullScreen = chain.dropFirst().last(where: { $0.modalPresentationStyle == .fullScreen }),
      let childPresenter = fullScreen.presentingViewController
    {
      var continued = false
      let retrySelf: @MainActor () -> Void = {
        guard !continued else { return }
        continued = true
        step(attemptsLeft)
      }
      withAnimationsEnabled(animate) { childPresenter.dismiss(animated: animate) { retrySelf() } }
      if !animate && fullScreen.presentingViewController == nil {
        return retrySelf()
      }
      guard fullScreen.presentingViewController != nil, !fullScreen.isBeingDismissed else { return }
      return waitAndRetry(fullScreen.transitionCoordinator ?? childPresenter.transitionCoordinator)
    }
    // Dismissing through the presenter removes the group as well as its children.
    withAnimationsEnabled(animate) {
      presenter.dismiss(animated: animate) { finishOnce() }
    }
    if nav.presentingViewController != nil && !nav.isBeingDismissed {
      waitAndRetry(nav.transitionCoordinator ?? presenter.transitionCoordinator)
    }
  }

  /// Tears down every active, retiring, and displaced modal controller without capturing `self`.
  func dispose() {
    dismissEpoch &+= 1
    dismissalOwners.removeAll()
    let active = Array(navigation.values) + retiring + displaced.map(\.nav)
    (navigation, outlets, order, reportedBounds) = ([:], [:], [], [:])
    (retiring, displaced) = ([], [])
    heldSheetLayout = nil
    (boundsUpdatePending, pendingAnimated, needsEntryReconcile) = (false, false, false)
    dismissDetached(active)
  }

  /// Dismisses and forgets every group not in `desired`, the topmost first.
  func retire(
    keeping desired: Set<UInt32>, animated: Bool = false,
    onSettled: (@MainActor () -> Void)? = nil
  ) {
    var retiredNavs: [UINavigationController] = []
    for group in order.reversed() where !desired.contains(group) {
      if let nav = navigation.removeValue(forKey: group) { retiredNavs.append(nav) }
      (outlets[group], reportedBounds[group]) = (nil, nil)
      dismissalOwners.removeValue(forKey: group)
    }
    order.removeAll { !desired.contains($0) }
    guard !retiredNavs.isEmpty else { return }
    retiring.append(contentsOf: retiredNavs.filter { $0.presentingViewController != nil })
    let retiringSet = Set(retiring.map(ObjectIdentifier.init))
    displaced.removeAll { retiringSet.contains(ObjectIdentifier($0.nav)) }
    let clearRetired: @MainActor (UINavigationController) -> Void = { [weak self] root in
      let settled = Set(
        sequence(first: root as UIViewController, next: \.presentedViewController)
          .map(ObjectIdentifier.init))
      guard let self else {
        if root.presentingViewController == nil { root.setViewControllers([], animated: false) }
        return
      }
      for nav in self.retiring where nav.presentingViewController == nil {
        nav.setViewControllers([], animated: false)
      }
      self.retiring.removeAll { nav in
        nav.presentingViewController == nil || settled.contains(ObjectIdentifier(nav))
      }
    }
    for nav in retiredNavs {
      guard let presenter = nav.presentingViewController else {
        nav.setViewControllers([], animated: false)
        continue
      }
      if nav.modalPresentationStyle != .fullScreen,
        sequence(first: presenter, next: \.presentingViewController).contains(where: {
          retiringSet.contains(ObjectIdentifier($0))
        })
      {
        continue
      }
      dismissWhenReady(
        nav, animated: animated,
        shouldProceed: { [weak self, weak nav] in
          guard let self, let nav else { return false }
          return self.group(of: nav) == nil && self.retiring.contains { $0 === nav }
        },
        afterDismiss: {
          clearRetired(nav)
          onSettled?()
        })
    }
  }

  /// Stop at the first dismissal, even if UIKit still reports higher groups.
  func shown(above presenter: UIViewController?) -> [UInt32] {
    var shown: [UInt32] = []
    var top = presenter?.presentedViewController
    while let controller = top, !controller.isBeingDismissed, let group = group(of: controller) {
      shown.append(group)
      top = controller.presentedViewController
    }
    return shown
  }

  func waiting(_ desired: [UInt32], above presenter: UIViewController?) -> Bool {
    shown(above: presenter) != desired
  }

  /// Keep the matching prefix and dismiss the rest before presenting new groups.
  /// If UIKit declines a group, retry from that group once the transition ends.
  func present(
    _ desired: [(group: UInt32, outlet: UInt32)], above presenter: UIViewController?,
    animated: Bool = false,
    make: (Int, UINavigationController?) -> UINavigationController,
    onDisplaced: (@MainActor (UInt32, UINavigationController) -> Void)? = nil,
    onSettled: (@MainActor () -> Void)? = nil,
    retry: @escaping @MainActor () -> Void
  ) {
    let hadDisplaced = !displaced.isEmpty
    dismissEpoch &+= 1
    displaced.removeAll { !$0.nav.isBeingDismissed || $0.nav.presentingViewController == nil }
    let shown = shown(above: presenter)
    let kept = zip(shown, desired).prefix { $0.0 == $0.1.group }.count
    if kept < shown.count {
      let displacedItems = shown[kept...].compactMap { group in
        navigation[group].map { (group: group, nav: $0) }
      }
      if let first = displacedItems.first {
        let epoch = dismissEpoch
        displaced.append(contentsOf: displacedItems.map { (epoch: epoch, nav: $0.nav) })
        dismissWhenReady(
          first.nav, animated: animated,
          shouldProceed: { [weak self, weak nav = first.nav] in
            guard let self, let nav else { return false }
            return self.dismissEpoch == epoch && self.group(of: nav) != nil
          },
          afterDismiss: { [weak self] in
            if let self {
              self.displaced.removeAll {
                $0.epoch == epoch || $0.nav.presentingViewController == nil
              }
              for item in displacedItems where item.nav.presentingViewController == nil {
                item.nav.setViewControllers([], animated: false)
                if self.navigation[item.group] === item.nav {
                  self.navigation.removeValue(forKey: item.group)
                  self.outlets.removeValue(forKey: item.group)
                  self.reportedBounds.removeValue(forKey: item.group)
                  self.order.removeAll { $0 == item.group }
                }
                onDisplaced?(item.group, item.nav)
              }
            }
            retry()
            onSettled?()
          })
      }
      for group in shown[kept...] { reportedBounds.removeValue(forKey: group) }
    } else if hadDisplaced && displaced.isEmpty, let onSettled {
      DispatchQueue.main.async { onSettled() }
    }
    var next: [UInt32] = []
    var host = presenter
    var stalled = false
    for (index, item) in desired.enumerated() {
      let registered = navigation[item.group]
      let nav = make(index, registered)
      if index >= kept {
        guard let host, presentModal(nav, from: host, animated: animated, retry: retry) else {
          stalled = true
          func keep(_ group: UInt32) {
            if !next.contains(group), navigation[group] != nil { next.append(group) }
          }
          if nav.presentingViewController == nil {
            if registered != nil {
              navigation.removeValue(forKey: item.group)
              outlets.removeValue(forKey: item.group)
              reportedBounds.removeValue(forKey: item.group)
              onDisplaced?(item.group, nav)
            }
            nav.setViewControllers([], animated: false)
          }
          shown[kept...].forEach(keep)
          desired[index...].map(\.group).forEach(keep)
          break
        }
      }
      navigation[item.group] = nav
      outlets[item.group] = item.outlet
      host = nav
      next.append(item.group)
    }
    pendingAnimated = stalled && animated
    order = next
  }
}

@MainActor func awaitInteractiveCoordinator(
  _ coordinator: UIViewControllerTransitionCoordinator, on nav: UINavigationController,
  isActive: @escaping @MainActor () -> Bool,
  completion: @escaping @MainActor (Bool, UIViewController?, UIViewController?) -> Void
) {
  let coordId = ObjectIdentifier(coordinator)
  let fromVC = coordinator.viewController(forKey: .from)
  let toVC = coordinator.viewController(forKey: .to)
  if !coordinator.animate(
    alongsideTransition: nil,
    completion: { context in
      let cancelled = context.isCancelled
      DispatchQueue.main.async { completion(cancelled, fromVC, toVC) }
    })
  {
    func pollFallback() {
      DispatchQueue.main.asyncAfter(deadline: .now() + modalRetryDelay) { [weak nav] in
        guard isActive() else { return }
        if let nav, let active = nav.transitionCoordinator, ObjectIdentifier(active) == coordId {
          return pollFallback()
        }
        guard let nav, let toVC, nav.topViewController === toVC else {
          return completion(true, fromVC, toVC)
        }
        let cancelled = fromVC.map { from in nav.viewControllers.contains { $0 === from } }
        completion(cancelled ?? false, fromVC, toVC)
      }
    }
    pollFallback()
  }
}
