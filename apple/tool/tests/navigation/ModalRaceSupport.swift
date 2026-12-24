import UIKit

@MainActor func waitUntil(timeoutMs: UInt64 = 2500, _ predicate: () -> Bool) async -> Bool {
  let deadline = Date(timeIntervalSinceNow: Double(timeoutMs) / 1000.0)
  while !predicate() && Date() < deadline {
    try? await Task.sleep(nanoseconds: 10_000_000)
  }
  return predicate()
}

@MainActor func drain() async {
  for _ in 0..<3 {
    await withCheckedContinuation { cont in
      DispatchQueue.main.async { cont.resume() }
    }
  }
}

@MainActor func cancelSwipe(_ vc: UIViewController, during retire: () -> Void) async -> Bool {
  let ready = await waitUntil {
    vc.viewIfLoaded?.window != nil && !vc.isBeingPresented && vc.transitionCoordinator == nil
  }
  guard ready else { return false }
  let delegate = InteractiveModalDelegate()
  let driver = UIPercentDrivenInteractiveTransition()
  delegate.animator = InteractiveModalDismissAnimator()
  delegate.driver = driver
  vc.transitioningDelegate = delegate
  vc.presentingViewController?.dismiss(animated: true)
  let entered = await waitUntil {
    vc.isBeingDismissed && vc.transitionCoordinator?.isInteractive == true
  }
  driver.update(0.35)
  retire()
  delegate.driver = nil
  delegate.animator = nil
  driver.cancel()
  return entered
}

final class InteractiveModalDismissAnimator: NSObject, UIViewControllerAnimatedTransitioning {
  func transitionDuration(using transitionContext: UIViewControllerContextTransitioning?)
    -> TimeInterval
  { 0.3 }
  func animateTransition(using transitionContext: UIViewControllerContextTransitioning) {
    guard let fromView = transitionContext.view(forKey: .from) else {
      transitionContext.completeTransition(!transitionContext.transitionWasCancelled)
      return
    }
    let height = transitionContext.containerView.bounds.height
    UIView.animate(
      withDuration: transitionDuration(using: transitionContext),
      animations: { fromView.frame.origin.y = height },
      completion: { _ in
        let completed = !transitionContext.transitionWasCancelled
        if !completed { fromView.frame.origin.y = 0 }
        transitionContext.completeTransition(completed)
      })
  }
}

final class InteractiveModalDelegate: NSObject, UIViewControllerTransitioningDelegate {
  var animator: InteractiveModalDismissAnimator?
  var driver: UIPercentDrivenInteractiveTransition?

  func animationController(forDismissed dismissed: UIViewController)
    -> UIViewControllerAnimatedTransitioning?
  { animator }
  func interactionControllerForDismissal(using animator: UIViewControllerAnimatedTransitioning)
    -> UIViewControllerInteractiveTransitioning?
  { driver }
}

final class GuardedPresenterVC: UIViewController {
  var willDismiss: ((Bool) -> Void)?
  var deferNextDismissal = false
  var deferredCompletion: (() -> Void)?
  var dismissCalledDuringPresent = 0
  override func dismiss(animated flag: Bool, completion: (() -> Void)? = nil) {
    let chain = sequence(first: self as UIViewController, next: \.presentedViewController)
    if chain.contains(where: \.isBeingPresented) {
      dismissCalledDuringPresent += 1
      return
    }
    if deferNextDismissal {
      deferNextDismissal = false
      deferredCompletion = completion
      return
    }
    willDismiss?(flag)
    super.dismiss(animated: flag, completion: completion)
  }
}

#if DIALOG_COMMANDS && !ACCEPTANCE
  enum SceneTable: UInt32 {
    case dialog = 1
    case dialogpart = 2
    case invocation = 3
    case paintorder = 4
    case paint = 5
  }
  enum SceneKind: UInt32 {
    case box = 1
    case text = 2
    case button = 3
    case field = 4
  }
  enum SceneFlag { static let disabled: UInt32 = 1 << 0 }
  enum SceneNativeEvent: UInt32 {
    case activate = 1
    case close = 2
    case requestclose = 3
  }

  struct ExactSceneHeader {
    var session: UInt64 = 1
    var revision: UInt64 = 1
    var generation: UInt64 = 1
    var whole: UInt32 = 0
  }
  struct ExactSceneAcknowledgement {
    var session: UInt64 = 1
    var revision: UInt64 = 1
    var generation: UInt64 = 1
  }
  struct ExactSceneTarget {
    var revision: UInt64
    var node: UInt32
    var generation: UInt32
  }
  struct NativeTarget { var target: ExactSceneTarget }
  struct ExactScenePaint {
    var background_light: UInt32 = 0
    var background_dark: UInt32 = 0
  }
  struct ExactSceneNode {
    var frame: CGRect { CGRect(x: 0, y: 0, width: CGFloat(width), height: CGFloat(height)) }
    var node: UInt32
    var generation: UInt32
    var kind: UInt32
    var flags: UInt32
    var width: Float
    var height: Float
  }
  struct ExactSceneDialog {
    var node: UInt32
    var kind: UInt32
    var commanded: UInt32
    var closedby: UInt32
    var has_detents: UInt32 = 0
    var grabber: UInt32 = 0
  }
  struct ExactSceneDialogPart {
    var node: UInt32
    var owner: UInt32
    var part: UInt32
    var style: UInt32
  }
  struct ExactSceneInvocation {
    var target: UInt32
    var command: UInt32
  }
  struct ExactSceneNativeDecision {
    var request: UInt64 = 0
    var node: UInt32 = 0
    var generation: UInt32 = 0
    var allowed: UInt32 = 0
  }
#endif
