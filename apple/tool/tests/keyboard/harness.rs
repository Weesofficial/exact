//! The program that ios_keyboard_resize.rs compiles with the production hosts.

pub const KEYBOARD_RESIZE_HARNESS_SWIFT: &str = concat!(
    r#"
import Foundation
import UIKit

typealias LaunchAppDelegate = UIResponder
typealias WindowScreen = UIViewController
func observeLaunchForeground(_ screen: ScreenController) {}
func prepareAppTransport(_ screen: ScreenController) {}
func installAppTransport(_ screen: ScreenController, _ view: SessionView) {}

func exact_session_resize_placed_chain(
  _ session: UnsafeMutableRawPointer?, _ sample: UnsafePointer<ExactViewportSample>?, _ gap: Float,
  _ bands: UnsafePointer<ExactNativeBand>?, _ count: Int
) -> Int32 { fatalError("keyboard-only plan sent a native hierarchy") }
func exact_session_resize_placed(
  _ session: UnsafeMutableRawPointer?, _ sample: UnsafePointer<ExactViewportSample>?, _ gap: Float
) -> Int32 {
  guard let sample, gap >= 0 && gap <= sample.pointee.keyboard_height else { return -1 }
  return 1
}
func exact_session_column_rects(
  _ session: UnsafeMutableRawPointer?, _ out: UnsafeMutablePointer<ExactColumnRect>?, _ cap: Int
) -> Int { 0 }

final class FakeKeyboardGuide: UIKeyboardLayoutGuide {
  var overrideFrame: CGRect = .zero
  override var layoutFrame: CGRect { overrideFrame }
}

final class FakeSafeAreaGuide: UILayoutGuide {
  var overrideFrame: CGRect = .zero
  override var layoutFrame: CGRect { overrideFrame }
}

final class FakeRootView: UIView {
  let fakeKeyboard = FakeKeyboardGuide()
  let fakeSafeArea = FakeSafeAreaGuide()
  var guideReady = true
  var overrideSafeAreaInsets = UIEdgeInsets(top: 59, left: 0, bottom: 34, right: 0)
  override var safeAreaInsets: UIEdgeInsets { overrideSafeAreaInsets }
  override var safeAreaLayoutGuide: UILayoutGuide {
    fakeSafeArea.overrideFrame = guideReady ? bounds.inset(by: overrideSafeAreaInsets) : .zero
    return fakeSafeArea
  }
  override var keyboardLayoutGuide: UIKeyboardLayoutGuide { fakeKeyboard }
}

#if VIEWPORT
struct ExactSceneAcknowledgement { let revision: UInt64 }
enum SceneFlag {
  static let disabled = 1
  static let autofocus = 2
}
enum SceneKind: UInt32 { case field }
struct ExactSceneNode {
  var node: UInt32 = 7
  var flags = SceneFlag.autofocus
  var kind = SceneKind.field.rawValue
  var generation: UInt32 = 1
}
struct FocusScene {
  var generation: UInt32 = 1
  var flags = 0
  var blocked = false
  func node(_ id: UInt32) -> FocusScene? { id == 7 ? self : nil }
  func displayNone(_ id: UInt32) -> Bool { false }
  func parent(_ id: UInt32) -> Int64 { -1 }
  func fieldInert(_ id: UInt32) -> Bool { blocked }
}
@MainActor protocol TextInputView: UIView, UITextInput {
  var textInputText: String { get }
  var textInputHost: SessionView? { get }
  var textInputIsEnabled: Bool { get }
}
extension UITextField {
  var textInputText: String { text ?? "" }
}
@MainActor final class SearchEvents {
  var disabledObservation: NSKeyValueObservation?
  static let key = unsafeBitCast(SearchEvents.self, to: UnsafeRawPointer.self)
  weak var editor: UISearchTextField?
  weak var host: SessionView?
  let id: UInt32 = 7
  func current(_ bar: UISearchBar) -> SessionView? {
    guard let host, let editor, host.views[id] === editor else { return nil }
    return host
  }
}
final class HeaderSearch: UISearchController {
  override var isActive: Bool {
    get { openSearch }
    set { openSearch = newValue }
  }
  var openSearch = true
  let events = SearchEvents()
}
extension UISearchTextField: TextInputView {
  var textInputHost: SessionView? { searchFieldOwner(self) }
  var textInputIsEnabled: Bool { true }
}
typealias Receive = @convention(c) (UnsafeMutableRawPointer?, UInt32, UInt32) -> Void
func takeFieldCommands(_ owner: UnsafeMutableRawPointer, _ buffer: UnsafeMutableRawPointer, _ receive: Receive) -> UInt32 {
  receive(buffer, 2, 7)
  receive(buffer, 3, 0)
  return 2
}
func acknowledgeFieldCommands(_ owner: UnsafeMutableRawPointer, _ ack: inout ExactSceneAcknowledgement, _ buffer: UnsafeMutableRawPointer, _ receive: Receive) -> UInt32 {
  switch ack.revision {
  case 9: receive(buffer, 2, 7)
  case 10: receive(buffer, 3, 0)
  case 11: receive(buffer, 60, 7)
  default: return 0
  }
  return 1
}
#endif

final class SessionView: UIView {
  #if VIEWPORT
    let session = UnsafeMutableRawPointer(bitPattern: 1)
    var views: [UInt32: UIView] = [:]
    var scrollInsets = Insets()
    var snapshot: FocusScene? = FocusScene()
    func textInputPermitsEdit(_ input: UITextField) -> Bool { input.isEnabled }
    var calls: [String] = []
    override func endEditing(_ force: Bool) -> Bool {
      calls.append(force ? "forced" : "blur")
      return true
    }
  #endif
  let identity: UInt64
  var viewportCover = true
  var mockFocus = false
  override var isFirstResponder: Bool { mockFocus }
  var rested: [Float] = []
  var animatedHeights: [CGFloat] = []
  #if VIEWPORT
    weak var composer: UIView?
    var publications = 0
    func publishLayout() {
      publications += 1
      if UIView.inheritedAnimationDuration > 0 { animatedHeights.append(frame.height) }
    }
  #endif
  var resizeCount = 0
  var lastResize: CGRect = .zero
  init(
    frame: CGRect, identity: UInt64, openAtCreation: Bool = true,
    exactApp: UnsafeMutableRawPointer? = nil, isPrimary: Bool = true, rooted: Bool = false,
    screen: UIViewController? = nil
  ) {
    self.identity = identity
    super.init(frame: frame)
  }
  required init?(coder: NSCoder) { fatalError("unused") }
  func resize(_ frame: CGRect) -> Bool {
    resizeCount += 1
    lastResize = frame
    self.frame = frame
    #if VIEWPORT
      if let composer, let page = composer.superview {
        let top: CGFloat = bounds.height > 761 ? 88 : 44
        let bottom = min(761, bounds.height)
        page.superview?.frame.size.height = bottom
        page.frame = CGRect(x: 0, y: top, width: 390, height: bottom - top)
        let height: CGFloat = bounds.height > 761 ? 64 : 44
        composer.frame = CGRect(
          x: 0, y: bottom - top - height, width: 390, height: height)
      }
    #endif
    return true
  }
  func scheduleViewportUpdate() {}
  func open(_ location: String, launching: Bool = false) {}
  func dispose() {}
  func exportWindowRestorationActivity() -> NSUserActivity? { nil }
  func restoreWindowActivity(_ activity: NSUserActivity) -> Bool { false }
  func syncWindowAuthFence() {}
  func isWindowAtURL(_ url: String) -> Bool { false }
}

final class KeyboardField: UITextField {
  var mockEditing = false
  override var isFirstResponder: Bool { mockEditing }
}

final class KeyboardWindow: UIWindow {
  var current = true
  var keyReads = 0
  override var isKeyWindow: Bool {
    keyReads += 1
    return current
  }
}

@main
@MainActor
struct KeyboardResizeMain {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  // A marker after the notification also lets us check that an ignored completion stayed silent.
  static func finishQueuedWork() {
    var finished = false
    DispatchQueue.main.async { finished = true }
    let deadline = Date().addingTimeInterval(2)
    while !finished && Date() < deadline {
      RunLoop.main.run(mode: .default, before: deadline)
    }
    check(finished, "keyboard completion queue did not drain")
  }

  static func postKeyboard(
    _ name: Notification.Name, screenRect: CGRect?, duration: TimeInterval = 0, curve: Int = 0
  ) {
    var info: [AnyHashable: Any] = [
      UIResponder.keyboardAnimationDurationUserInfoKey: duration,
      UIResponder.keyboardAnimationCurveUserInfoKey: curve,
    ]
    if let screenRect {
      info[UIResponder.keyboardFrameEndUserInfoKey] = NSValue(cgRect: screenRect)
    }
    NotificationCenter.default.post(name: name, object: nil, userInfo: info)
    if name == UIResponder.keyboardDidHideNotification || name == UIResponder.keyboardDidShowNotification
        || name == UIResponder.keyboardDidChangeFrameNotification {
      finishQueuedWork()
    }
  }

  static func main() {
    let controller = ScreenController()
    let root = FakeRootView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    root.fakeKeyboard.overrideFrame = CGRect(x: 0, y: 810, width: 390, height: 34)
    controller.view = root

    let window = KeyboardWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    window.rootViewController = controller
    window.isHidden = false
    window.layoutIfNeeded()

    let session = SessionView(frame: root.bounds, identity: 1)
    session.mockFocus = true
    session.viewportCover = true
    controller.sessions = [session]
    root.addSubview(session)
    root.setNeedsLayout()
    root.layoutIfNeeded()

    #if !FIELD
      let field = UITextField()
      root.addSubview(field)
      let reads = window.keyReads
      NotificationCenter.default.post(name: UITextField.textDidBeginEditingNotification, object: field)
      check(window.keyReads == reads, "an editor-free host observed editing")
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification,
        screenRect: CGRect(x: 0, y: 508, width: 390, height: 336), duration: 1, curve: 7)
      check(session.frame.maxY == 508, "an editor-free host must still resize")
      exit(0)
    #endif

    check(
      session.lastResize == CGRect(x: 0, y: 0, width: 390, height: 844),
      "initial cover=true frame must be full-bleed (390x844); got \(session.lastResize)"
    )
    check(
      FoldHost.sampleKeyboardHeight(of: session) == 0,
      "initial FoldHost keyboardHeight must be 0; got \(FoldHost.sampleKeyboardHeight(of: session))"
    )

    #if VIEWPORT
      let editor = CommandField()
      editor.textInputHost = session
      editor.tag = 7
      session.views[7] = editor
      session.addSubview(editor)
      let owner = session.session!
      let accepted = ExactSceneAcknowledgement(revision: 9)
      var candidates: [UInt32] = []
      let first = ExactSceneNode()
      session.collectAutofocus(first, replacing: first, into: &candidates)
      session.collectAutofocus(ExactSceneNode(flags: 0), replacing: nil, into: &candidates)
      check(candidates.isEmpty, "retained and unmarked fields cannot recapture focus")
      session.collectAutofocus(first, replacing: nil, into: &candidates)
      check(candidates == [7], "fresh editor requests focus")
      session.applyAutofocus(candidates, owner: owner)
      check(session.calls.isEmpty, "autofocus cannot displace the existing responder")
      session.mockFocus = false
      session.applyAutofocus(candidates, owner: UnsafeMutableRawPointer(bitPattern: 2)!)
      check(session.calls.isEmpty, "stale owner cannot take focus")
      editor.removeFromSuperview()
      session.snapshot?.flags = SceneFlag.autofocus
      session.applyAutofocus(candidates, owner: owner)
      check(session.calls.isEmpty, "a detached field cannot take focus")
      session.addSubview(editor)
      finishQueuedWork()
      check(session.calls == ["focus"], "a newly presented editor must focus on attachment")
      session.calls.removeAll()
      editor.removeFromSuperview()
      session.applyAutofocus(candidates, owner: owner)
      session.snapshot?.generation = 2
      session.addSubview(editor)
      finishQueuedWork()
      check(session.calls.isEmpty, "a replacement generation cannot inherit a focus request")
      for revision: UInt64 in [10, 11] {
        editor.removeFromSuperview()
        session.applyAutofocus(candidates, owner: owner)
        let request = ExactSceneAcknowledgement(revision: revision)
        check(session.applyFieldCommands(owner, request), "missing explicit editor request")
        session.addSubview(editor)
        finishQueuedWork()
        check(session.calls.isEmpty, "dismissal or selection must cancel focus before attachment")
      }
      editor.removeFromSuperview()
      session.applyAutofocus(candidates, owner: owner)
      session.addSubview(editor)
      session.mockFocus = true
      finishQueuedWork()
      check(session.calls.isEmpty, "a responder acquired before the retry keeps focus")
      session.mockFocus = false
      session.snapshot?.flags = 0
      candidates.removeAll()
      session.collectAutofocus(ExactSceneNode(generation: 2), replacing: first, into: &candidates)
      session.applyAutofocus([8] + candidates + candidates, owner: owner)
      check(session.calls == ["focus"], "new generation focuses the first eligible field once")
      session.mockFocus = true
      session.calls.removeAll()
      check(session.applyFieldCommands(owner, nil), "explicit requests override autofocus")
      check(session.calls == ["focus", "blur"], "command-only order and local dismissal")
      session.applyFieldCommands(owner, accepted)
      check(session.calls == ["focus", "blur", "focus"], "focus newly acknowledged editor")
      session.calls.removeAll()
      // A modal may already have consumed a prefix of the acknowledged commands.
      let batch: [(UInt32, UInt32)] = [(3, 8), (3, 0), (2, 7), (3, 0)]
      var blur: UInt32?
      let explicit = session.finishFieldCommands(owner, accepted, pending: batch[1...], blur: &blur)
      check(explicit && blur == 0 && session.calls == ["blur", "focus"],
        "only the final blur waits for the frame")
      if let blur { session.applyFocusCommand(3, blur) }
      check(session.calls == ["blur", "focus", "blur"], "final blur lost command order")
      session.calls.removeAll()
      session.applyFieldCommands(UnsafeMutableRawPointer(bitPattern: 2)!, nil)
      session.applyFieldCommands(owner, ExactSceneAcknowledgement(revision: 8))
      session.snapshot?.blocked = true
      session.applyFieldCommands(owner, accepted)
      session.snapshot?.blocked = false
      session.snapshot?.flags = SceneFlag.disabled
      session.applyFieldCommands(owner, accepted)
      session.snapshot?.flags = 0
      window.current = false
      session.applyFieldCommands(owner, accepted)
      window.current = true
      editor.removeFromSuperview()
      session.applyFieldCommands(owner, accepted)
      check(session.calls.isEmpty, "reject stale, inert, disabled, inactive and detached targets")
      session.views = [:]
    #endif

    // 1. First-open race: UIKit updates keyboardLayoutGuide.layoutFrame to the open rect (508)
    //    WITHOUT triggering viewDidLayoutSubviews before the first keyboardWillChangeFrameNotification
    //    arrives. KeyboardHost must compare against laidOutMinY and still shrink SessionView to 508.
    let openRect = CGRect(x: 0, y: 508, width: 390, height: 336)
    root.fakeKeyboard.overrideFrame = openRect
    postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
    check(
      session.lastResize == CGRect(x: 0, y: 0, width: 390, height: 508),
      "first-open keyboardWillChangeFrameNotification must shrink cover=true SessionView to height 508 even when keyboardLayoutGuide already moved; got \(session.lastResize)"
    )
    check(
      FoldHost.sampleKeyboardHeight(of: session) == 336,
      "FoldHost.sampleKeyboardHeight must report 336 when keyboard opens; got \(FoldHost.sampleKeyboardHeight(of: session))"
    )

    check(session.rested.isEmpty, "motion must not announce a resting height")
    postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: .zero)
    check(session.rested.isEmpty, "stale completion must be ignored")
    NotificationCenter.default.post(name: UIResponder.keyboardWillChangeFrameNotification, object: nil,
      userInfo: [UIResponder.keyboardIsLocalUserInfoKey: false,
                 UIResponder.keyboardFrameEndUserInfoKey: NSValue(cgRect: CGRect.zero)])
    check(FoldHost.sampleKeyboardHeight(of: session) == 336, "nonlocal frame replaced pending height")
    postKeyboard(UIResponder.keyboardDidShowNotification, screenRect: openRect)
    postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: openRect)
    check(session.rested == [336], "one completion must see the placed height")
    postKeyboard(UIResponder.keyboardWillShowNotification, screenRect: openRect)
    window.current = false
    postKeyboard(UIResponder.keyboardDidShowNotification, screenRect: openRect)
    check(session.rested == [336], "inactive window must not receive a completion")
    window.current = true
    postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: openRect)
    check(session.rested == [336], "inactive completion cannot revive on reactivation")
    postKeyboard(UIResponder.keyboardWillShowNotification, screenRect: openRect)
    NotificationCenter.default.post(name: UIWindow.didResignKeyNotification, object: window)
    postKeyboard(UIResponder.keyboardDidShowNotification, screenRect: openRect)
    check(session.rested == [336], "a key-window change must expire the pending completion")
    postKeyboard(UIResponder.keyboardWillShowNotification, screenRect: openRect)
    let replacement = SessionView(frame: root.bounds, identity: 2)
    root.addSubview(replacement)
    controller.sessions = [replacement]
    postKeyboard(UIResponder.keyboardDidShowNotification, screenRect: openRect)
    check(replacement.rested.isEmpty && session.rested == [336], "completion cannot change sessions")
    controller.sessions = [session]
    replacement.removeFromSuperview()

    // 1b. Independent controller where keyboardLayoutGuide stays closed at 34pt safe area while
    //     keyboardWillChangeFrameNotification delivers openRect: must still shrink to 508.
    do {
      let c2 = ScreenController()
      let r2 = FakeRootView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
      r2.fakeKeyboard.overrideFrame = CGRect(x: 0, y: 810, width: 390, height: 34)
      c2.view = r2
      let w2 = KeyboardWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
      w2.rootViewController = c2
      w2.isHidden = false
      w2.layoutIfNeeded()
      let s2 = SessionView(frame: r2.bounds, identity: 2)
      s2.viewportCover = true
      c2.sessions = [s2]
      r2.addSubview(s2)
      r2.setNeedsLayout()
      r2.layoutIfNeeded()
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
      check(
        s2.lastResize == CGRect(x: 0, y: 0, width: 390, height: 508),
        "keyboardWillChangeFrameNotification must shrink cover=true SessionView to height 508; got \(s2.lastResize)"
      )
      postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: openRect)
      check(s2.rested.isEmpty, "second key window without focus must only receive placement")
      session.mockFocus = false
      postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)
      check(session.lastResize.height == 844, "keyboardWillHideNotification must restore full height in the editing window")
      postKeyboard(UIResponder.keyboardDidHideNotification, screenRect: nil)
      check(s2.rested.isEmpty && session.rested.suffix(2) == [336, 0], "dismissal belongs to the editing window")
      session.mockFocus = true
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
      postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: openRect)
      let field = KeyboardField()
      let second = KeyboardField()
      s2.addSubview(field)
      s2.addSubview(second)
      session.mockFocus = false
      field.mockEditing = true
      NotificationCenter.default.post(name: UITextField.textDidBeginEditingNotification, object: field)
      let moved = CGRect(x: 0, y: 490, width: 390, height: 354)
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: moved)
      field.mockEditing = false
      second.mockEditing = true
      NotificationCenter.default.post(name: UITextField.textDidBeginEditingNotification, object: second)
      postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: moved)
      check(s2.rested == [354], "changing fields within one session must preserve a pending height")
      second.mockEditing = false
      postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)
      postKeyboard(UIResponder.keyboardDidHideNotification, screenRect: nil)
      check(session.rested == [336, 336, 0, 336] && s2.rested == [354, 0], "dismissal after a cross-window transfer belongs only to the new editor")
      // A round trip with unchanged geometry still transfers dismissal ownership.
      session.rested.removeAll()
      let home = KeyboardField()
      session.addSubview(home)
      func focus(_ input: KeyboardField) {
        home.mockEditing = input === home
        field.mockEditing = input === field
        NotificationCenter.default.post(name: UITextField.textDidBeginEditingNotification, object: input)
      }
      focus(home)
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
      postKeyboard(UIResponder.keyboardDidShowNotification, screenRect: openRect)
      focus(field)
      focus(home)
      home.mockEditing = false
      postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)
      postKeyboard(UIResponder.keyboardDidHideNotification, screenRect: nil)
      focus(home)
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
      postKeyboard(UIResponder.keyboardDidShowNotification, screenRect: openRect)
      check(session.rested == [336, 0, 336] && s2.rested == [354, 0], "focus returning without a frame change must receive dismissal and reopening")
      session.rested.removeAll()
      home.removeFromSuperview()
      session.mockFocus = true
      #if VIEWPORT
        session.views[7] = editor
        r2.addSubview(editor)
        session.applyFieldCommands(owner, accepted)
        check(session.calls.isEmpty, "an editor in another key window cannot receive focus")
        editor.removeFromSuperview()
        session.views.removeAll()
      #endif
      w2.isHidden = true
      w2.rootViewController = nil
    }

    // Focus transfers without an intervening hide. Both sessions stay mounted.
    do {
      let next = SessionView(frame: root.bounds, identity: 3)
      root.addSubview(next)
      controller.sessions = [session, next]
      session.mockFocus = false
      next.mockFocus = true
      let other = CGRect(x: 0, y: 490, width: 390, height: 354)
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: other)
      postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: other)
      let mid = CGRect(x: 0, y: 604, width: 390, height: 354)
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: mid)
      next.mockFocus = false
      postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: mid)
      check(next.rested == [354], "resignation during a transition must silence its positive completion")
      let partial = CGRect(x: 0, y: 704, width: 390, height: 354)
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: partial)
      postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: partial)
      check(next.rested == [354], "resigned editor cannot receive a partial height")
      let outside = CGRect(x: 0, y: 844, width: 390, height: 354)
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: outside)
      postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: outside)
      postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: outside)
      postKeyboard(UIResponder.keyboardDidHideNotification, screenRect: outside)
      check(next.rested == [354, 0] && session.rested.isEmpty, "new editor must own the new height and dismissal")
      controller.sessions = [session]
      next.removeFromSuperview()
      session.mockFocus = true
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
    }

    #if VIEWPORT
      // UIKit presents the editor outside the session subtree, in the same window.
      session.mockFocus = false
      let presented = EditorContainer(frame: root.bounds)
      root.addSubview(presented)
      presented.addSubview(editor)
      session.views[7] = editor
      editor.mockEditing = true
      let peer = SessionView(frame: root.bounds, identity: 4)
      root.addSubview(peer)
      controller.sessions = [peer, session]
      check(KeyboardHost.firstResponder(in: window) === editor, "a forwarding container must yield its editor")
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
      NotificationCenter.default.post(name: UITextField.textDidBeginEditingNotification, object: editor)
      postKeyboard(UIResponder.keyboardDidShowNotification, screenRect: openRect)
      check(session.rested == [336] && peer.rested.isEmpty, "presented editor must own the settled height")
      peer.applyFieldCommands(peer.session!, nil)
      check(session.calls.isEmpty, "a different session cannot dismiss a presented editor")
      window.current = false
      session.applyFieldCommands(owner, nil)
      window.current = true
      check(session.calls.isEmpty, "an inactive window cannot dismiss a presented editor")
      editor.mockEditing = false
      editor.tag = 8
      session.applyFieldCommands(owner, nil)
      editor.tag = 7
      check(session.calls.isEmpty, "a different node tag cannot receive field commands")
      session.applyEditorCommand(2, 7)
      editor.mockEditing = true
      session.applyFieldCommands(owner, nil)
      check(session.calls == ["focus", "editor blur"], "presented editor must receive focus and local dismissal")
      session.calls.removeAll()
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
      session.views[7] = CommandField()
      postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: openRect)
      check(session.rested == [336], "a replaced editor cannot confirm a pending height")
      session.applyFieldCommands(owner, nil)
      check(session.calls.isEmpty, "a retired editor cannot receive dismissal")
      session.views.removeAll()
      editor.mockEditing = false
      editor.removeFromSuperview()
      postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)
      postKeyboard(UIResponder.keyboardDidHideNotification, screenRect: nil)
      check(session.rested == [336, 0] && peer.rested.isEmpty, "removing a presented editor retains its dismissal")
      session.rested.removeAll()
      // An expanding search bar can keep its old field mounted through the
      // keyboard completion. The replacement owns the same node number.
      let search = SearchEditor()
      session.addSubview(search)
      check(KeyboardHost.owns(search, in: session), "unbound search uses ordinary ancestry")
      let searchController = HeaderSearch(searchResultsController: nil)
      let binding = searchController.events
      binding.host = session
      binding.editor = search
      search.tag = Int(binding.id)
      session.views[binding.id] = search
      objc_setAssociatedObject(search, SearchEvents.key, binding, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
      let page = UIViewController()
      let nav = UINavigationController(rootViewController: page)
      page.navigationItem.searchController = searchController
      nav.view.addSubview(search)
      check(floatingSearchEditor(nav) === search, "floating field missing from accessibility")
      search.accessibilityElementsHidden = true
      check(floatingSearchEditor(nav) == nil, "covered editor remained accessible")
      search.accessibilityElementsHidden = false
      let searchWrapper = UIView()
      nav.view.addSubview(searchWrapper)
      searchWrapper.addSubview(search)
      searchWrapper.isHidden = true
      check(floatingSearchEditor(nav) == nil, "hidden search container leaked the editor")
      searchWrapper.isHidden = false
      check(floatingSearchEditor(nav) === search, "visible container lost the editor")
      nav.navigationBar.addSubview(search)
      check(floatingSearchEditor(nav) == nil, "navigation bar published the editor twice")
      nav.view.addSubview(search)
      session.views.removeValue(forKey: binding.id)
      check(floatingSearchEditor(nav) == nil, "retired field remained accessible")
      session.views[binding.id] = search
      session.addSubview(search)
      func moveSidebar(_ change: () -> Void) {
        preserveSidebarEdit(nav)
        search.editingNow = false
        change()
        finishQueuedWork()
      }
      moveSidebar {}
      check(search.editingNow && search.attempts == 1, "moving the sidebar ended an active edit")
      moveSidebar { search.editingNow = true }
      check(search.attempts == 1, "duplicated native focus")
      moveSidebar { searchController.openSearch = false }
      searchController.openSearch = true
      moveSidebar {}
      check(!search.editingNow, "a dismissed search reopened on the next move")
      search.editingNow = true
      moveSidebar { peer.mockFocus = true }
      peer.mockFocus = false
      check(!search.editingNow, "sidebar took focus from another editor")
      search.editingNow = true
      moveSidebar { session.views.removeValue(forKey: binding.id) }
      session.views[binding.id] = search
      check(!search.editingNow, "sidebar revived a retired field")
      search.editingNow = true
      moveSidebar { search.isEnabled = false }
      search.isEnabled = true
      check(!search.editingNow, "sidebar resumed disabled input")
      search.editingNow = true
      moveSidebar { window.current = false }
      window.current = true
      check(!search.editingNow, "inactive window restored an edit")
      checkSearchSelection(session, nav, binding, search)
      NotificationCenter.default.post(name: UITextField.textDidBeginEditingNotification, object: search)
      postKeyboard(UIResponder.keyboardWillShowNotification, screenRect: openRect)
      let replacementSearch = UISearchTextField()
      binding.editor = replacementSearch
      session.views[binding.id] = replacementSearch
      postKeyboard(UIResponder.keyboardDidShowNotification, screenRect: openRect)
      check(session.rested.isEmpty, "retired search cannot regain ownership by ancestry")
      session.applyFieldCommands(owner, nil)
      check(!search.dismissed, "retired search cannot receive blur")
      session.views.removeAll()
      search.removeFromSuperview()
      postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)
      postKeyboard(UIResponder.keyboardDidHideNotification, screenRect: nil)
      check(session.rested == [0] && peer.rested.isEmpty, "search replacement retains final dismissal")
      session.rested.removeAll()
      presented.removeFromSuperview()
      peer.removeFromSuperview()
      controller.sessions = [session]
      session.mockFocus = true
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
    #endif

    // 2. Duplicate notification with identical frame must not trigger redundant relayout (P1).
    let countAfterOpen = session.resizeCount
    postKeyboard(UIResponder.keyboardWillShowNotification, screenRect: openRect)
    check(
      session.resizeCount == countAfterOpen,
      "duplicate keyboard notification at same minY must not trigger extra resize (\(session.resizeCount) vs \(countAfterOpen))"
    )

    // 3. Keyboard height grows (e.g., emoji keyboard / predictive bar -> height 376, minY 468).
    let tallerRect = CGRect(x: 0, y: 468, width: 390, height: 376)
    postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: tallerRect)
    check(
      session.lastResize == CGRect(x: 0, y: 0, width: 390, height: 468),
      "taller keyboard frame must shrink SessionView to height 468; got \(session.lastResize)"
    )
    check(
      FoldHost.sampleKeyboardHeight(of: session) == 376,
      "FoldHost.sampleKeyboardHeight must update to 376; got \(FoldHost.sampleKeyboardHeight(of: session))"
    )

    // 3b. Wrapped child view inside root still resolves ScreenController via responder chain.
    let wrapper = FakeRootView(frame: root.bounds)
    wrapper.overrideSafeAreaInsets = root.overrideSafeAreaInsets
    root.addSubview(wrapper)
    check(
      openKeyboardMinY(in: wrapper) == 468,
      "wrapped child view must resolve ScreenController keyboard minY (468); got \(String(describing: openKeyboardMinY(in: wrapper)))"
    )
    wrapper.removeFromSuperview()

    // 4. cover=false while keyboard is open keeps top safe area (59pt) and ends at keyboard minY (468).
    session.viewportCover = false
    controller.fitViewport(session, cover: false)
    check(
      session.lastResize == CGRect(x: 0, y: 59, width: 390, height: 409),
      "cover=false with open keyboard must fit between safe top (59) and kb minY (468); got \(session.lastResize)"
    )

    // 5. Keyboard hides via keyboardWillHideNotification while keyboardLayoutGuide still holds
    //    a stale open rect: ScreenController must restore safe-area height (751) and FoldHost
    //    must report 0 (never reading stale keyboardLayoutGuide).
    root.fakeKeyboard.overrideFrame = CGRect(x: 0, y: 468, width: 390, height: 376)
    postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)
    var reported = false
    DispatchQueue.main.async { reported = true }
    NotificationCenter.default.post(name: UIResponder.keyboardDidHideNotification, object: nil)
    check(!reported && session.rested.isEmpty, "synchronous dismissal must wait for the queued viewport")
    finishQueuedWork()
    check(reported, "viewport update must run")
    check(
      session.lastResize == CGRect(x: 0, y: 59, width: 390, height: 751),
      "keyboardWillHideNotification must restore cover=false safe area (751); got \(session.lastResize)"
    )
    check(
      FoldHost.sampleKeyboardHeight(of: session) == 0,
      "FoldHost.sampleKeyboardHeight must return 0 on hide even with stale keyboardLayoutGuide; got \(FoldHost.sampleKeyboardHeight(of: session))"
    )

    check(session.rested == [0], "hide completion must publish zero")

    // 6. cover=true restores full-bleed 844 after offscreen keyboardWillChangeFrameNotification.
    session.viewportCover = true
    postKeyboard(
      UIResponder.keyboardWillChangeFrameNotification,
      screenRect: CGRect(x: 0, y: 508, width: 390, height: 336)
    )
    check(session.lastResize.height == 508, "re-open must shrink cover=true to 508")
    postKeyboard(
      UIResponder.keyboardWillChangeFrameNotification,
      screenRect: CGRect(x: 0, y: 844, width: 390, height: 336)
    )
    check(
      session.lastResize == CGRect(x: 0, y: 0, width: 390, height: 844),
      "offscreen keyboard frame must restore full-bleed 844; got \(session.lastResize)"
    )

    // An immediate dismissal must cancel any remaining motion from the opening animation.
    let clock = window.layer
    CATransaction.flush()
    clock.timeOffset = clock.convertTime(CACurrentMediaTime(), from: nil)
    clock.speed = 0
    #if VIEWPORT
      let panel = UIView(frame: CGRect(x: 0, y: 0, width: 390, height: 761))
      let composerPage = UIView(frame: CGRect(x: 0, y: 88, width: 390, height: 673))
      let row = UIView(frame: CGRect(x: 0, y: 609, width: 390, height: 64))
      session.mockFocus = false
      session.composer = row
      session.addSubview(panel)
      panel.addSubview(composerPage)
      composerPage.addSubview(row)
      row.addSubview(editor)
      editor.mockEditing = true
      session.views[7] = editor
    #endif
    // UIKit can send the notification from inside its own animation.
    UIView.animate(withDuration: 1) {
      postKeyboard(
        UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect, duration: 1, curve: 7)
    }
    CATransaction.flush()
    #if VIEWPORT
      func checkRow() {
        CATransaction.flush()
        let height = session.layer.presentation()!.bounds.height
        let page = composerPage.layer.presentation()!
        let top = page.convert(page.bounds, to: window.layer.presentation()).minY
        check(abs(top - (44 + 44 * (height - 508) / 336)) < 1, "composer moved the whole page")
        let edge = min(761, height)
        let layer = row.layer.presentation()!
        let bottom = layer.convert(layer.bounds, to: window.layer.presentation()).maxY
        check(abs(edge - bottom) < 1, "composer bottom \(bottom) missed keyboard edge \(edge)")
      }
      for _ in 0..<5 {
        clock.timeOffset += 0.1
        checkRow()
      }
    #else
      clock.timeOffset += 0.5
    #endif
    CATransaction.flush()
    let halfway = session.layer.presentation()?.bounds.height ?? 0
    check(halfway > 509 && halfway < 843, "the keyboard must still be opening")
    postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)
    CATransaction.flush()
    check(session.layer.presentation()?.bounds.height == 844, "interrupted resize overshot the screen")
    #if VIEWPORT
      check(row.layer.animation(forKey: "keyboardEdge") == nil, "interrupted composer still moves")
      checkRow()
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
      editor.mockEditing = false
      postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil, duration: 1, curve: 7)
      CATransaction.flush()
      for _ in 0..<5 {
        clock.timeOffset += 0.1
        checkRow()
      }
      clock.timeOffset += 0.6
      CATransaction.flush()
      // Reverse both before and after the keyboard reaches the resting composer.
      editor.mockEditing = true
      for elapsed in [0.05, 0.2] {
        postKeyboard(
          UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect,
          duration: 1, curve: 7)
        CATransaction.flush()
        clock.timeOffset += elapsed
        checkRow()
        let turning = session.layer.presentation()!.bounds.height
        check(turning > 509 && turning < 843, "reversal must interrupt a moving keyboard")
        postKeyboard(
          UIResponder.keyboardWillHideNotification, screenRect: nil, duration: 1, curve: 7)
        CATransaction.flush()
        check(
          abs(session.layer.presentation()!.bounds.height - turning) < 1,
          "keyboard jumped on reversal")
        checkRow()
        for _ in 0..<5 {
          clock.timeOffset += 0.1
          checkRow()
        }
        clock.timeOffset += 0.6
        CATransaction.flush()
      }
      // The keyboard and the nested page animator can have different spring rates.
      let keyboard = UIView(frame: CGRect(x: 0, y: 844, width: 390, height: 1))
      window.addSubview(keyboard)
      // Only the keyboard crosses the bottom safe area.
      root.overrideSafeAreaInsets.top = 0
      session.viewportCover = false
      // Finish the reversal before measuring the resting frame with the inset.
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
      postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)
      check(session.frame.maxY == 810, "composer must start inside the safe area")
      for opening in [true, false] {
        let outer = UIViewPropertyAnimator(duration: 0.9, dampingRatio: 1)
        outer.addAnimations {
          keyboard.frame.origin.y = opening ? 508 : 844
          postKeyboard(
            opening ? UIResponder.keyboardWillChangeFrameNotification : UIResponder.keyboardWillHideNotification,
            screenRect: opening ? openRect : nil, duration: 1, curve: 7)
        }
        outer.startAnimation()
        CATransaction.flush()
        for _ in 0..<5 {
          clock.timeOffset += 0.1
          CATransaction.flush()
          let layer = row.layer.presentation()!
          let bottom = layer.convert(layer.bounds, to: window.layer.presentation()).maxY
          let top = keyboard.layer.presentation()!.frame.minY
          check(abs(bottom - min(761, top)) < 1, "composer missed the inherited spring")
        }
        clock.timeOffset += 0.6
        CATransaction.flush()
        outer.stopAnimation(true)
      }
      root.overrideSafeAreaInsets.top = 59
      session.viewportCover = true
      controller.fitViewport(session, cover: true)
      keyboard.removeFromSuperview()
      postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)
      session.composer = nil
      editor.removeFromSuperview()
      panel.removeFromSuperview()
      session.mockFocus = true
    #endif
    clock.speed = 1
    clock.timeOffset = 0
    session.animatedHeights.removeAll()

    // Reverse before completion, with a docked overlap shallower than the safe band.
    let shallow = CGRect(x: 0, y: 824, width: 390, height: 20)
    for _ in 0..<2 {
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: shallow, duration: 0.25)
      postKeyboard(UIResponder.keyboardWillShowNotification, screenRect: shallow, duration: 0.25)
      check(session.lastResize.height == 824 && FoldHost.sampleKeyboardHeight(of: session) == 20,
        "a short docked overlap must invalidate layout at fixed window size")
      postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil, duration: 0.25)
      check(session.lastResize.height == 844 && FoldHost.sampleKeyboardHeight(of: session) == 0,
        "short overlap must clear on explicit dismissal")
    }
    postKeyboard(UIResponder.keyboardWillChangeFrameNotification,
      screenRect: CGRect(x: 0, y: 844, width: 390, height: 0), duration: 0.25)
    check(session.animatedHeights == [824, 844, 824, 844], "viewport missed the keyboard animation")

    // 7. Floating keyboard not touching the bottom edge must not clip the viewport.
    postKeyboard(
      UIResponder.keyboardWillChangeFrameNotification,
      screenRect: CGRect(x: 35, y: 300, width: 320, height: 240)
    )
    check(
      session.lastResize == CGRect(x: 0, y: 0, width: 390, height: 844),
      "floating keyboard above bottom edge must leave viewport full-bleed; got \(session.lastResize)"
    )

    // A floating keyboard can touch the bottom of a window without
    // spanning it. Moving it there must not turn it into a bottom band.
    let stableCount = session.resizeCount
    for x: CGFloat in [-90, 70] {
      root.guideReady = x > 0
      postKeyboard(
        UIResponder.keyboardWillChangeFrameNotification,
        screenRect: CGRect(x: x, y: 604, width: 320, height: 240)
      )
      check(
        session.lastResize == root.bounds && session.resizeCount == stableCount
          && FoldHost.sampleKeyboardHeight(of: session) == 0,
        "partial-width keyboard must leave the viewport and fold sample unchanged"
      )
    }

    root.guideReady = true

    // The docked inset can disappear while the keyboard still intersects the window.
    let narrow = CGRect(x: 70, y: 604, width: 320, height: 240)
    for floating in [CGRect(x: 0, y: 300, width: 390, height: 240), narrow] {
      for resignBeforeMove in [true, false] {
        session.rested.removeAll()
        session.mockFocus = true
        postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
        postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: openRect)
        session.mockFocus = !resignBeforeMove
        postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: floating)
        session.mockFocus = false
        postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: floating)
        check(session.lastResize == root.bounds && FoldHost.sampleKeyboardHeight(of: session) == 0
          && session.rested == [336, 0],
          "undocking must clear settled height after resignation, got \(session.rested)")
        postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)
        postKeyboard(UIResponder.keyboardDidHideNotification, screenRect: nil)
        postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
        postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: openRect)
        check(session.rested == [336, 0], "hide or unfocused redock revived the old recipient")
      }
    }

    session.mockFocus = true
    session.rested.removeAll()
    for frame in [openRect, narrow, openRect] {
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: frame)
      postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: frame)
    }
    check(session.rested == [336, 0, 336], "redock must reacquire the focused session")
    postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: narrow)
    NotificationCenter.default.post(name: UIResponder.keyboardDidChangeFrameNotification, object: nil,
      userInfo: [UIResponder.keyboardFrameEndUserInfoKey: NSValue(cgRect: narrow)])
    postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: openRect)
    postKeyboard(UIResponder.keyboardDidChangeFrameNotification, screenRect: narrow)
    check(session.rested == [336, 0, 336], "redock must cancel queued and late undock completions")

    // 8. Offset window (Split View / Stage Manager): window sits at y=100..800, docked keyboard
    //    at y=700..1024 covers bottom 100pt -> SessionView shrinks from 700 to 600.
    do {
      let splitController = ScreenController()
      let splitRoot = FakeRootView(frame: CGRect(x: 0, y: 0, width: 500, height: 700))
      splitRoot.overrideSafeAreaInsets = .zero
      splitRoot.fakeKeyboard.overrideFrame = CGRect(x: 0, y: 700, width: 500, height: 0)
      splitController.view = splitRoot
      let splitWindow = UIWindow(frame: CGRect(x: 100, y: 100, width: 500, height: 700))
      splitWindow.rootViewController = splitController
      splitWindow.isHidden = false
      splitWindow.layoutIfNeeded()
      let splitSession = SessionView(frame: splitRoot.bounds, identity: 3)
      splitSession.viewportCover = true
      splitController.sessions = [splitSession]
      splitRoot.addSubview(splitSession)
      splitRoot.setNeedsLayout()
      splitRoot.layoutIfNeeded()

      let dockedScreenRect = splitWindow.screen.coordinateSpace.convert(
        CGRect(x: -100, y: 600, width: 1000, height: 324),
        from: splitRoot
      )
      postKeyboard(UIResponder.keyboardWillChangeFrameNotification, screenRect: dockedScreenRect)
      check(
        splitSession.lastResize == CGRect(x: 0, y: 0, width: 500, height: 600),
        "offset window must shrink by bottom overlap (600); got \(splitSession.lastResize)"
      )
      splitWindow.isHidden = true
      splitWindow.rootViewController = nil
    }

    #if SCROLL
      checkDrag(root, session, openRect)
      checkWhatFollows(root.bounds, openRect)
      checkCarets(root, openRect: openRect)
    #endif

    // 9. Releasing a ScreenController deallocates both controller and associated KeyboardHost
    //    without retain cycles and removes keyboard observers cleanly.
    weak var weakController: ScreenController?
    autoreleasepool {
      let ephemeral = ScreenController()
      weakController = ephemeral
      let ephemeralRoot = FakeRootView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
      ephemeral.view = ephemeralRoot
      ephemeralRoot.setNeedsLayout()
      ephemeralRoot.layoutIfNeeded()
    }
    check(weakController == nil, "KeyboardHost must not create a retain cycle with ScreenController")
    postKeyboard(
      UIResponder.keyboardWillChangeFrameNotification,
      screenRect: CGRect(x: 0, y: 508, width: 390, height: 336)
    )
    postKeyboard(UIResponder.keyboardWillHideNotification, screenRect: nil)

    window.isHidden = true
    window.rootViewController = nil
    print("IOS_KEYBOARD_RESIZE_PASSED")
    exit(0)
  }
}
"#,
    include_str!("../navigation/ViewportTypes.swift")
);
