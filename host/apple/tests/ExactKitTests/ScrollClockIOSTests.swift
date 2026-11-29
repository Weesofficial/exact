#if os(iOS)
import ObjectiveC
import UIKit
import XCTest
@testable import ExactKit

/// While UIKit moves a scroller, by a finger's drag or its fling, Exact runs no display link of its own: UIKit's updates
/// carry the work the scroll owes. On a ProMotion iPhone a link of the app's raises the display's rate above the one
/// UIKit's deceleration keeps, and the screen shows frames in which the scroll has not moved. The simulator draws at one
/// rate and shows no such frame, so this test checks the cause, a link Exact's code resumes or runs during the motion,
/// wherever in Exact it is made, and that the work the scroll owed is done once it rests.
final class ScrollClockIOSTests: XCTestCase {
    func testFlingsOwingTextAndRowsRunNoExactDisplayLinkAndFinishTheWorkAtRest() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "a fling reaches UIKit through the scene") }
        guard ProcessInfo.processInfo.environment["EXACT_TOUCH_PORT"] != nil else {
            throw missing("touch", "only a system touch gives UIKit its own tracking and deceleration")
        }
        let fixture = try Fixture(self, in: scene)
        defer { fixture.close() }
        let p = fixture.session.presenter

        let text = try fixture.scroller("text-scroll")
        let unpainted = Set(p.textViews.values.filter { !$0.textRasterSettled }.map(\.id))
        XCTAssertEqual(try fixture.fling(text), [], "Exact's display links while UIKit moved the scroller")
        XCTAssertGreaterThan(text.contentOffset.y, text.bounds.height, "the fling carries the scroller past what it began with")
        let shown = { fixture.paragraphs(in: text) }
        XCTAssertFalse(shown().filter { unpainted.contains($0.id) }.isEmpty, "the fling reaches text without pixels")
        waitFor("the text the fling reached has its pixels", facts: { "unsettled \(shown().filter { !$0.textRasterSettled }.map(\.id))" }) {
            shown().allSatisfy(\.textRasterSettled)
        }
        waitFor("the scroll pump gives up its frames after the scroller") { !p.scrollPump.asksForFrames }

        let list = try fixture.scroller("list")
        let rows = { Set(p.views.values.compactMap { $0.props["testId"] }.filter { $0.hasPrefix("list-") }) }
        let built = rows()
        XCTAssertEqual(try fixture.fling(list), [], "Exact's display links while UIKit moved the list")
        XCTAssertGreaterThan(list.contentOffset.y, list.bounds.height, "the fling carries the list past what it began with")
        XCTAssertFalse(rows().subtracting(built).isEmpty, "the fling builds rows the list did not have")
        waitFor("the list's rows cover its port", facts: { "pending \(p.collections.fillPending)" }) {
            p.collections.fillPending.isEmpty && fixture.rowsCover(list)
        }
        waitFor("the scroll pump gives up its frames after the list") { !p.scrollPump.asksForFrames }
    }
}

/// `scroll-clock.contract` booted in the hosted scene and flung by the XCTest touch runner, with Exact's display links
/// watched from before the boot.
private final class Fixture {
    let session: ExactSession
    private let test: XCTestCase, touch: TouchRunner, window: UIWindow, links = ExactLinks()

    init(_ test: XCTestCase, in scene: UIWindowScene) throws {
        let plan = try fixturePlan("SCROLL_CLOCK")
        self.test = test
        touch = try TouchRunner(test)
        links.install()
        session = ExactApp.shared.makeSession(label: "scroll-clock")
        window = UIWindow(windowScene: scene)
        let root = UIViewController(), view = ExactView(session: session)
        window.rootViewController = root
        window.makeKeyAndVisible()
        root.view.addSubview(view)
        view.frame = root.view.bounds
        XCTAssertNil(session.boot(plan: plan, size: window.bounds.size).error)
        view.layoutIfNeeded()
        test.waitForActivation(session)
        test.waitFor("the window receives touches") { Agent.frontRefusal(self.window) == nil }
        test.waitFor("the boot's work settles") { !self.session.presenter.scrollPump.asksForFrames }
    }

    func close() { links.uninstall(); touch.connection.cancel(); session.destroy(); window.isHidden = true }

    func scroller(_ testId: String) throws -> UIScrollView {
        try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == testId }?.scrollView, testId)
    }

    /// A fast upward fling of `scroll`, and what Exact's display links did while UIKit moved it: each resume by Exact's
    /// code, with its callers, and each step of the scroll taken with one of them running.
    func fling(_ scroll: UIScrollView) throws -> [String] {
        var seen: [String] = []
        let moving = { scroll.isTracking || scroll.isDecelerating }
        links.resumed = { callers in if moving() { seen.append("resumed by \(callers)") } }
        let steps = scroll.observe(\.contentOffset) { [links] scroll, _ in
            if moving(), let running = links.running.first { seen.append("\(running) running at y \(Int(scroll.contentOffset.y))") }
        }
        defer { steps.invalidate(); links.resumed = nil }
        let start = scroll.convert(CGPoint(x: scroll.bounds.midX, y: scroll.bounds.maxY - 30), to: window)
        var request = try TouchRunner.aim(start, in: window)
        let end = try TouchRunner.aim(CGPoint(x: start.x, y: start.y - min(240, scroll.bounds.height - 60)), in: window)
        request.merge(["op": "drag", "to": end["point"]!, "screenTo": end["screen"]!, "velocity": 3000.0, "press": 0.05, "hold": 0.0]) { _, new in new }
        XCTAssertEqual(try touch.ask(request)["done"] as? Bool, true)
        test.waitFor("UIKit's deceleration ends", cap: 10) { !moving() }
        return seen
    }

    /// The paragraphs within `scroll`'s port.
    func paragraphs(in scroll: UIScrollView) -> [NodeView] {
        session.presenter.textViews.values.filter { $0.window != nil && $0.convert($0.bounds, to: scroll).intersects(scroll.bounds) }
    }

    /// Whether the list's built rows leave no gap in `scroll`'s port.
    func rowsCover(_ scroll: UIScrollView) -> Bool {
        let port = scroll.bounds.inset(by: scroll.adjustedContentInset)
        let spans = session.presenter.views.values
            .filter { ($0.props["testId"] ?? "").hasPrefix("list-") && $0.window != nil }
            .map { $0.convert($0.bounds, to: scroll) }.filter { $0.intersects(port) }.sorted { $0.minY < $1.minY }
        var reached = port.minY
        for span in spans where span.minY <= reached + 1 { reached = max(reached, span.maxY) }
        return reached >= min(port.maxY, scroll.contentSize.height) - 1
    }
}

/// The display links Exact's code resumes, wherever in Exact they are made: while installed, a hook on `CADisplayLink`
/// reads who resumed each link and keeps those Exact's code resumed. A frame sampler counts too: no build the agent did
/// not launch runs one unasked (LLP 1079 D3).
private final class ExactLinks {
    private let links = NSHashTable<CADisplayLink>.weakObjects()
    /// Each resume by Exact's code, with its first callers
    var resumed: ((String) -> Void)?
    private var restore: [() -> Void] = []
    /// The hook's callers are its own; one fixture installs it at a time
    nonisolated(unsafe) private static weak var current: ExactLinks?

    var running: [String] { links.allObjects.filter { !$0.isPaused }.map { "\($0)" } }

    func install() {
        Self.current = self
        let type: AnyClass = CADisplayLink.self
        let pause = #selector(setter: CADisplayLink.isPaused), add = #selector(CADisplayLink.add(to:forMode:))
        if let method = class_getInstanceMethod(type, pause) {
            typealias Original = @convention(c) (CADisplayLink, Selector, Bool) -> Void
            let old = method_getImplementation(method), original = unsafeBitCast(old, to: Original.self)
            let hook: @convention(block) (CADisplayLink, Bool) -> Void = { link, paused in
                if !paused, link.isPaused { ExactLinks.current?.note(link) }
                original(link, pause, paused)
            }
            method_setImplementation(method, imp_implementationWithBlock(hook))
            restore.append { method_setImplementation(method, old) }
        }
        if let method = class_getInstanceMethod(type, add) {
            typealias Original = @convention(c) (CADisplayLink, Selector, RunLoop, RunLoop.Mode) -> Void
            let old = method_getImplementation(method), original = unsafeBitCast(old, to: Original.self)
            let hook: @convention(block) (CADisplayLink, RunLoop, RunLoop.Mode) -> Void = { link, loop, mode in
                if !link.isPaused { ExactLinks.current?.note(link) }
                original(link, add, loop, mode)
            }
            method_setImplementation(method, imp_implementationWithBlock(hook))
            restore.append { method_setImplementation(method, old) }
        }
    }

    func uninstall() {
        restore.forEach { $0() }
        restore = []
        if Self.current === self { Self.current = nil }
    }

    /// Keep `link` when its resumer is Exact's: the first caller past this hook, its thunks and the runtime is a Swift
    /// symbol of a module whose name begins with `Exact`.
    private func note(_ link: CADisplayLink) {
        let callers = Thread.callStackReturnAddresses.dropFirst().compactMap(Self.symbol).filter {
            !$0.hasPrefix(Self.testModule) && !$0.hasPrefix("$sSo") && !$0.contains("objc")
        }
        guard let caller = callers.first, caller.range(of: #"^\$s\d+Exact"#, options: .regularExpression) != nil else { return }
        links.add(link)
        resumed?(callers.prefix(3).joined(separator: " ← "))
    }

    private static func symbol(_ address: NSNumber) -> String? {
        var info = Dl_info()
        guard dladdr(UnsafeRawPointer(bitPattern: address.uintValue), &info) != 0, let name = info.dli_sname else { return nil }
        return String(cString: name)
    }

    /// This test module's prefix in mangled Swift symbols
    private static let testModule: String = {
        let name = String(reflecting: ExactLinks.self).split(separator: ".").first.map(String.init) ?? ""
        return "$s\(name.count)\(name)"
    }()
}
#endif
