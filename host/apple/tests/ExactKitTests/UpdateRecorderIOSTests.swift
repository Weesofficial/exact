#if os(iOS) && !targetEnvironment(macCatalyst)
import ExactCore
import QuartzCore
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactTraces

/// A recording on iOS 18 and later (`UpdateRecorder`): each UI update UIKit
/// makes, observed passively and timed by its phases, with the presentation
/// probe hearing when its frames reached the screen.
final class UpdateRecorderIOSTests: XCTestCase {
    override func setUp() { super.setUp(); sampleFramesFromBoot() }
    /// A recording keeps each UI update as a frame, timed by its phases,
    /// with the recorder's own time and a probe drawable presented in each,
    /// and asks for no update or rate of its own; the simulator's Metal
    /// reports no presentation.
    func testARecordingKeepsEachUIUpdateTimedByItsPhases() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("n/a: UIUpdateLink is iOS 18") }
        guard hostedWindowScene() != nil else { throw missing("scene", "a UI update link observes a window scene's updates") }
        let (session, window) = try windowed()
        defer { _ = session.sampler?.endRecording(); session.destroy(); window.isHidden = true }
        let sampler = try XCTUnwrap(session.sampler)
        XCTAssertTrue(sampler.beginRecording())
        let recorder = try XCTUnwrap(sampler.recorder as? UpdateRecorder, "a view in a window scene records its UI updates")
        XCTAssertFalse(recorder.link.requiresContinuousUpdates)
        XCTAssertEqual(recorder.link.preferredFrameRateRange, .default)
        let recording = try XCTUnwrap(sampler.recording)
        // The sampler's own display link, which a development build runs, makes updates of its own
        sampler.stop()
        let driver = updates(session.presenter.viewport)
        until("updates are kept") { recording.records.count >= 6 }
        driver.isEnabled = false
        let period = 1000 / Double(window.screen.maximumFramesPerSecond)
        for r in recording.records.suffix(4) {
            let u = try XCTUnwrap(r.update)
            XCTAssertEqual(r.period, (period * 100).rounded() / 100)
            // A simulator's display may run slower than the fastest rate its device has
            let periods = (r.interval / r.period).rounded()
            XCTAssertEqual(r.interval, periods * r.period, accuracy: 0.5, "a whole number of periods")
            XCTAssertEqual(r.missed, Int(periods) - 1)
            XCTAssertGreaterThanOrEqual(u.work + 0.05, (r.commit ?? 0) + u.events + u.links, "its work holds its phases, each rounded to 0.01 ms")
            XCTAssertNotNil(r.main)
        }
        // Rounded to 0.01 ms, which a warm update's can be below
        XCTAssertGreaterThan(recording.records.compactMap(\.update?.own).max() ?? 0, 0)
        XCTAssertGreaterThanOrEqual(try XCTUnwrap(recorder.probe).presentations, 4)
        #if targetEnvironment(simulator)
        XCTAssertEqual(recording.records.filter(\.probed).count, 0, "the simulator's Metal reports nothing")
        #endif
    }

    /// In a production bake a passive recording starts no display link of
    /// the sampler's, whose callbacks would make UI updates of their own.
    func testAProductionBakesRecordingRunsNoDisplayLink() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("n/a: UIUpdateLink is iOS 18") }
        guard hostedWindowScene() != nil else { throw missing("scene", "a UI update link observes a window scene's updates") }
        let measured = FrameSampler.measured
        FrameSampler.measured = false
        defer { FrameSampler.measured = measured }
        let (session, window) = try windowed()
        defer { _ = session.sampler?.endRecording(); session.destroy(); window.isHidden = true }
        session.sampler?.stop()
        session.sampler = FrameSampler(session: session)
        let sampler = try XCTUnwrap(session.sampler)
        XCTAssertTrue(sampler.beginRecording())
        XCTAssertNotNil(sampler.recorder)
        sampler.batch((1, 2), ms: 0.5)
        XCTAssertTrue(sampler.turnObservers.isEmpty, "a batch opens no segment")
    }

    /// Record Frames records through the developer menu's own path in a session the agent did not launch (LLP 1079
    /// D3): no sampler before it, a passive recording with the view in a window scene, a saved trace when it stops and
    /// no sampler after; an app's stop ends the menu's recording, which is the same one.
    func testRecordFramesRecordsPassivelySavesItsTraceAndLeavesNoSampler() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("n/a: UIUpdateLink is iOS 18") }
        guard hostedWindowScene() != nil else { throw missing("scene", "a UI update link observes a window scene's updates") }
        FrameSampler.atBoot = false
        let command = TraceLink.command
        if command == nil { ExactTraces.install() }
        defer { TraceLink.command = command }
        let (session, window) = try windowed()
        defer { session.destroy(); window.isHidden = true }
        XCTAssertNil(session.sampler, "no sampler from boot")
        session.recordFrames(true)
        XCTAssertTrue(session.recordsFrames)
        let sampler = try XCTUnwrap(session.sampler)
        XCTAssertNotNil(sampler.recorder, "a passive recording")
        sampler.batch((1, 2), ms: 0.5)
        XCTAssertTrue(sampler.turnObservers.isEmpty, "a batch opens no display-link segment")
        // Save Trace meanwhile says where the frames are rather than showing the empty display-link ring as measured
        let snapshot = try session.saveTrace().get()
        defer { try? FileManager.default.removeItem(at: snapshot) }
        let trace = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: snapshot)) as? [String: Any])
        XCTAssertEqual((trace["frames"] as? [String: Any])?["unmeasured"] as? String, FrameSampler.ringlessReason)
        session.recordFrames(false)
        let url = try XCTUnwrap(session.lastRecordedTrace)
        defer { try? FileManager.default.removeItem(at: url) }
        XCTAssertTrue(FileManager.default.fileExists(atPath: url.path), "stopping saved the trace")
        let saved = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        XCTAssertEqual(saved["source"] as? String, "ui-updates", "the trace names what it read")
        XCTAssertNil(session.sampler, "the recording's sampler goes with it")
        session.recordFrames(true)
        _ = session.stopTrace()
        XCTAssertFalse(session.recordsFrames, "the app's stop ends the menu's recording")
        if let last = session.lastRecordedTrace { try? FileManager.default.removeItem(at: last) }
    }

    /// An update whose display-link callbacks run past its completion
    /// deadline commits late, and its frame's cause is its update's work.
    func testAnUpdatesWorkPastItsDeadlineIsItsCause() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("n/a: UIUpdateLink is iOS 18") }
        guard hostedWindowScene() != nil else { throw missing("scene", "a UI update link observes a window scene's updates") }
        let (session, window) = try windowed()
        defer { _ = session.sampler?.endRecording(); session.destroy(); window.isHidden = true }
        let sampler = try XCTUnwrap(session.sampler)
        XCTAssertTrue(sampler.beginRecording())
        let recording = try XCTUnwrap(sampler.recording)
        sampler.stop()
        let view = session.presenter.viewport
        var stall = false
        let ticker = Ticker {
            guard stall, let info = UIUpdateInfo.current(for: view) else { return }
            stall = false
            Thread.sleep(forTimeInterval: max(0, info.completionDeadlineTime - CACurrentMediaTime()) + 0.012)
        }
        let link = CADisplayLink(target: ticker, selector: #selector(Ticker.tick))
        link.add(to: .main, forMode: .common)
        defer { link.invalidate() }
        until("updates are kept") { recording.records.count >= 4 }
        stall = true
        until("the stalled update is kept") { !stall && recording.records.contains { $0.overrun > 8 } }
        let late = try XCTUnwrap(recording.records.first { $0.overrun > 8 })
        XCTAssertGreaterThan(try XCTUnwrap(late.update).links, 10, "the callbacks ran long")
        let report = FrameSampler.report(recording, identity: [:])
        let frames = try XCTUnwrap(report["late"] as? [[String: Any]])
        XCTAssertEqual(frames.first { ($0["overrun"] as? Double ?? 0) > 8 }?["cause"] as? String, "update")
    }

    /// A main thread busy between updates delays the next one: that frame
    /// is late, and its cause is the main thread.
    func testAMainThreadBusyBeforeAnUpdateIsItsCause() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("n/a: UIUpdateLink is iOS 18") }
        guard hostedWindowScene() != nil else { throw missing("scene", "a UI update link observes a window scene's updates") }
        let (session, window) = try windowed()
        defer { _ = session.sampler?.endRecording(); session.destroy(); window.isHidden = true }
        let sampler = try XCTUnwrap(session.sampler)
        XCTAssertTrue(sampler.beginRecording())
        let recording = try XCTUnwrap(sampler.recording)
        sampler.stop()
        let driver = updates(session.presenter.viewport)
        defer { driver.isEnabled = false }
        until("updates are kept") { recording.records.count >= 4 }
        var blocked = false
        DispatchQueue.main.async { Thread.sleep(forTimeInterval: 0.03); blocked = true }
        let before = recording.records.count, last = try XCTUnwrap(recording.records.last).t
        until("updates after the block are kept") { blocked && recording.records.count > before + 2 }
        let report = FrameSampler.report(recording, identity: [:])
        // Leave out a frame late before the block, as one can be while the window shows
        let causes = try XCTUnwrap(report["late"] as? [[String: Any]]).filter { ($0["t"] as? Double ?? 0) > last }.compactMap { $0["cause"] as? String }
        XCTAssertTrue(causes.contains("main"), "\(causes)")
        XCTAssertFalse(causes.contains("rate"), "the main thread was busy through the gap")
    }

    /// A gap in which nothing the recording follows moved and the main
    /// thread was idle owed no frame: quiet, and not late.
    func testAGapAtRestIsQuiet() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("n/a: UIUpdateLink is iOS 18") }
        guard hostedWindowScene() != nil else { throw missing("scene", "a UI update link observes a window scene's updates") }
        let (session, window) = try windowed()
        defer { _ = session.sampler?.endRecording(); session.destroy(); window.isHidden = true }
        let sampler = try XCTUnwrap(session.sampler)
        XCTAssertTrue(sampler.beginRecording())
        let recording = try XCTUnwrap(sampler.recording)
        sampler.stop()
        let view = try XCTUnwrap(window.rootViewController?.view)
        // UIKit can update at every frame for a while as a window shows: start once it is at rest
        var kept = -1, since = Date()
        waitFor("no update for 0.1 s") {
            if recording.records.count != kept { (kept, since) = (recording.records.count, Date()) }
            return Date().timeIntervalSince(since) > 0.1
        }
        for color in [UIColor.red, .blue, .green] {
            sampler.batch((1, 1), ms: 0.1)
            view.backgroundColor = color
            let wait = Date().addingTimeInterval(0.2)
            while Date() < wait { RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02)) }
        }
        let gaps = recording.records.dropFirst(kept).filter { $0.missed > 0 && $0.overrun <= 0 && $0.screenLate == nil && !$0.unshown }
        XCTAssertFalse(gaps.isEmpty, "the recording sees an idle gap without a late commit")
        XCTAssertTrue(gaps.allSatisfy(\.quiet), "an idle gap owes no frame")
        let late = try XCTUnwrap(FrameSampler.report(recording, identity: [:])["late"] as? [[String: Any]])
        for gap in gaps {
            XCTAssertFalse(late.contains { $0["t"] as? Double == gap.t }, "a quiet gap alone is not a late frame")
        }
    }

    func testAFirstBatchOrScrollAfterRestDoesNotOweTheIdleGap() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("UIUpdateLink requires iOS 18") }
        let period = 1000.0 / 120
        XCTAssertTrue(UpdateRecorder.quietGap(previous: 10, expected: 11, period: period, main: 2,
                                              batchAt: 10.99, continuingScroll: false), "a reply after rest starts work when it arrives")
        XCTAssertTrue(UpdateRecorder.quietGap(previous: 10, expected: 11, period: period, main: 2,
                                              batchAt: nil, continuingScroll: false), "a newly followed scroll owes no earlier frame")
        XCTAssertFalse(UpdateRecorder.quietGap(previous: 10, expected: 11, period: period, main: 995,
                                               batchAt: 10.99, continuingScroll: false), "a busy main thread delayed an update")
        XCTAssertFalse(UpdateRecorder.quietGap(previous: 10, expected: 11, period: period, main: 2,
                                               batchAt: 10.001, continuingScroll: false), "work pending throughout the gap was owed")
        XCTAssertFalse(UpdateRecorder.quietGap(previous: 10, expected: 11, period: period, main: 2,
                                               batchAt: nil, continuingScroll: true), "an ongoing glide still owes its frames")
    }

    func testInactivityAndWindowRemovalResetTheRecordingBaselineAndProbe() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("UIUpdateLink requires iOS 18") }
        guard hostedWindowScene() != nil else { throw missing("scene", "recording lifecycle follows its window") }
        let (session, window) = try windowed()
        defer { _ = session.sampler?.endRecording(); session.destroy(); window.isHidden = true }
        let sampler = try XCTUnwrap(session.sampler)
        XCTAssertTrue(sampler.beginRecording())
        sampler.stop()
        let recorder = try XCTUnwrap(sampler.recorder as? UpdateRecorder)
        let view = session.presenter.viewport
        let driver = updates(view)
        defer { driver.isEnabled = false }
        until("the recorder has a timing baseline and probe") { recorder.presented != nil && recorder.probe != nil }
        let center = NotificationCenter.default
        center.post(name: UIApplication.willResignActiveNotification, object: nil)
        XCTAssertFalse(recorder.link.isEnabled)
        XCTAssertNil(recorder.presented)
        XCTAssertNil(recorder.probe)
        sampler.batch((10, 10), ms: 0.1)
        center.post(name: UIApplication.didBecomeActiveNotification, object: nil)
        XCTAssertTrue(recorder.link.isEnabled)
        XCTAssertNil(recorder.presented, "the first foreground update establishes a new baseline")
        until("the resumed recording has a baseline") { recorder.presented != nil && recorder.probe != nil }
        view.removeFromSuperview()
        XCTAssertFalse(recorder.link.isEnabled)
        XCTAssertNil(recorder.presented)
        XCTAssertNil(recorder.probe)
        try XCTUnwrap(window.rootViewController?.view).addSubview(view)
        XCTAssertTrue(recorder.link.isEnabled)
        XCTAssertNil(recorder.presented, "a new window establishes its own baseline")
    }

    /// The probe's reports reach the frames whose updates presented their
    /// drawables, in whatever order they come: on time, late or never shown.
    /// On the simulator, whose Metal reports nothing, the test stands in for it.
    func testTheProbesReportsReachTheFramesThatPresentedTheirDrawables() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("n/a: UIUpdateLink is iOS 18") }
        guard hostedWindowScene() != nil else { throw missing("scene", "the presentation probe presents in a window scene's window") }
        #if !targetEnvironment(simulator)
        throw XCTSkip("n/a: a device's Metal reports for itself")
        #else
        let (session, window) = try windowed()
        defer { _ = session.sampler?.endRecording(); session.destroy(); window.isHidden = true }
        let sampler = try XCTUnwrap(session.sampler)
        XCTAssertTrue(sampler.beginRecording())
        let recorder = try XCTUnwrap(sampler.recorder as? UpdateRecorder), recording = recorder.recording
        sampler.stop()
        let driver = updates(session.presenter.viewport)
        defer { driver.isEnabled = false }
        until("frames wait for their drawables' reports") { recording.awaiting.count >= 3 }
        let probe = try XCTUnwrap(recorder.probe)
        let waits = recording.awaiting.sorted { $0.key < $1.key }.prefix(3).map { (number: $0.key, frame: $0.value.frame, expected: $0.value.expected) }
        let period = recording.records[waits[1].frame].period
        probe.heard(waits[2].number, at: 0)
        probe.heard(waits[1].number, at: waits[1].expected + 2 * period / 1000)
        probe.heard(waits[0].number, at: waits[0].expected)
        let frames = waits.map(\.frame)
        until("the next update takes the reports in") { frames.allSatisfy { recording.records[$0].probed } }
        XCTAssertNil(recording.records[frames[0]].screenLate)
        XCTAssertEqual(try XCTUnwrap(recording.records[frames[1]].screenLate), 2 * period, accuracy: 0.01)
        XCTAssertEqual(frames.map { recording.records[$0].unshown }, [false, false, true])
        XCTAssertEqual(recording.records.filter(\.probed).count, 3, "and no other frame")
        let report = FrameSampler.report(recording, identity: [:])
        let causes = try XCTUnwrap(report["late"] as? [[String: Any]]).compactMap { $0["cause"] as? String }
        XCTAssertFalse(causes.contains("render"), "unqualified presentation diagnostics do not classify a hitch")
        #endif
    }

    /// A recording whose view moves into another window takes its probe
    /// there at its next update; the waits for the first probe's drawables go.
    func testTheProbeFollowsItsViewIntoAnotherWindow() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("n/a: UIUpdateLink is iOS 18") }
        guard let scene = hostedWindowScene() else { throw missing("scene", "the presentation probe presents in a window scene's window") }
        let (session, window) = try windowed()
        let other = UIWindow(windowScene: scene)
        other.frame = window.frame
        other.rootViewController = UIViewController()
        other.makeKeyAndVisible()
        defer { _ = session.sampler?.endRecording(); session.destroy(); window.isHidden = true; other.isHidden = true }
        let sampler = try XCTUnwrap(session.sampler)
        XCTAssertTrue(sampler.beginRecording())
        let recorder = try XCTUnwrap(sampler.recorder as? UpdateRecorder)
        sampler.stop()
        let driver = updates(session.presenter.viewport)
        defer { driver.isEnabled = false }
        until("the probe presents") { (recorder.probe?.presentations ?? 0) >= 2 }
        let first = try XCTUnwrap(recorder.probe)
        recorder.recording.awaiting[Int.max] = (0, 0)
        other.rootViewController?.view.addSubview(session.presenter.viewport)
        until("the probe is in the view's new window") { recorder.probe.map { $0 !== first && $0.isIn(other) } ?? false }
        XCTAssertFalse(first.isInstalled, "and gone from the old one")
        XCTAssertNil(recorder.recording.awaiting[Int.max], "with the waits for its drawables")
    }

    /// The recorder and its probe go with the recording's end, and with its
    /// session, but not when the sampler stops on its own.
    func testTheRecorderGoesWithItsRecordingAndItsSession() throws {
        guard #available(iOS 18.0, *) else { throw XCTSkip("n/a: UIUpdateLink is iOS 18") }
        guard hostedWindowScene() != nil else { throw missing("scene", "a UI update link observes a window scene's updates") }
        let (session, window) = try windowed()
        defer { session.destroy(); window.isHidden = true }
        let sampler = try XCTUnwrap(session.sampler)
        let driver = updates(session.presenter.viewport)
        defer { driver.isEnabled = false }
        XCTAssertTrue(sampler.beginRecording())
        let first = try XCTUnwrap(sampler.recorder as? UpdateRecorder)
        until("the probe presents") { first.probe?.isInstalled == true }
        sampler.stop()
        XCTAssertTrue(first.probe?.isInstalled == true, "a quiet stop leaves the recording running")
        let probe = try XCTUnwrap(first.probe)
        XCTAssertNotNil(sampler.endRecording())
        XCTAssertNil(sampler.recorder)
        XCTAssertFalse(probe.isInstalled, "the recording's end removes its probe")
        XCTAssertTrue(sampler.beginRecording())
        let second = try XCTUnwrap(sampler.recorder as? UpdateRecorder)
        until("the second probe presents") { second.probe?.isInstalled == true }
        let secondProbe = try XCTUnwrap(second.probe)
        session.destroy()
        XCTAssertFalse(secondProbe.isInstalled, "a destroyed session's recorder stops")
    }

    /// The render inventory names what costs the render server a pass of
    /// its own, in the scroll-feel recorder's vocabulary (LLP 1144 D6): a
    /// material and a shadow without a path in a scroller's content, placed
    /// at their content offsets wherever they lie, a material outside it in
    /// the window's; its counts and pixels only for what the window shows. A
    /// hidden layer and a layer masked by an empty mask are not mounted, and
    /// a material's own layers count only as the material.
    func testTheRenderInventoryNamesWhatCostsTheRenderServer() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the inventory reads a window's layers") }
        let window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 844)
        window.rootViewController = UIViewController()
        window.makeKeyAndVisible()
        defer { window.isHidden = true }
        let root = try XCTUnwrap(window.rootViewController?.view)
        let scroll = UIScrollView(frame: root.bounds)
        scroll.contentSize = CGSize(width: 390, height: 3000)
        root.addSubview(scroll)
        let blur = UIVisualEffectView(effect: UIBlurEffect(style: .systemMaterial))
        blur.frame = CGRect(x: 0, y: 1200, width: 390, height: 80)
        scroll.addSubview(blur)
        func box(_ frame: CGRect, in parent: UIView, _ change: (UIView) -> Void = { _ in }) -> UIView {
            let view = UIView(frame: frame)
            change(view)
            parent.addSubview(view)
            return view
        }
        // A shadow above the port, one in it, and a hidden one
        _ = box(CGRect(x: 20, y: 400, width: 350, height: 100), in: scroll) { $0.layer.shadowOpacity = 0.2 }
        _ = box(CGRect(x: 20, y: 900, width: 350, height: 100), in: scroll) { $0.layer.shadowOpacity = 0.2 }
        _ = box(CGRect(x: 20, y: 600, width: 350, height: 100), in: scroll) { $0.layer.shadowOpacity = 0.2; $0.isHidden = true }
        // A group's opacity and a rounded clip over sublayers, and a masked-out shadow
        let group = box(CGRect(x: 20, y: 1000, width: 100, height: 50), in: scroll) { $0.alpha = 0.5 }
        _ = box(CGRect(x: 0, y: 0, width: 10, height: 10), in: group)
        let corner = box(CGRect(x: 200, y: 1000, width: 100, height: 50), in: scroll) { $0.layer.cornerRadius = 8; $0.clipsToBounds = true }
        _ = box(CGRect(x: 0, y: 0, width: 10, height: 10), in: corner)
        _ = box(CGRect(x: 20, y: 1060, width: 100, height: 50), in: scroll) { $0.layer.shadowOpacity = 0.2; $0.layer.mask = CALayer() }
        let bar = UIVisualEffectView(effect: UIBlurEffect(style: .systemMaterial))
        bar.frame = CGRect(x: 0, y: 760, width: 390, height: 84)
        root.addSubview(bar)
        scroll.contentOffset.y = 500
        window.layoutIfNeeded()
        let inventory = FrameSampler.renderInventory(in: window, scroller: scroll)
        let rows = try XCTUnwrap(inventory["rows"] as? [[Any]])
        func row(_ kind: String, _ place: String) -> [Any]? { rows.first { $0[0] as? String == kind && $0[1] as? String == place } }
        let material = try XCTUnwrap(row("material", "content"))
        XCTAssertEqual((material[3] as? Double ?? 0) + (material[4] as? Double ?? 0), 1280, "the scrolled material at its content offset")
        XCTAssertEqual(try XCTUnwrap(row("material", "fixed"))[3] as? Double, 760, "the bar's material in the window")
        let shadowRows = rows.filter { $0[0] as? String == "shadow" }
        XCTAssertEqual(shadowRows.count, 1, "one row of the shown shadows: not the hidden one, nor the one an empty mask hides")
        XCTAssertEqual(shadowRows.first?[3] as? Double, 400, "the row reaches above the port")
        XCTAssertEqual(shadowRows.first?[5] as? Int, 2)
        XCTAssertNotNil(row("backdrop", "fixed"), "a development build names the material's backdrop layer")
        XCTAssertNil(row("filter", "fixed"), "the material's own layers count only as the material")
        let scale = Double(window.traitCollection.displayScale)
        let features = try XCTUnwrap(inventory["features"] as? [String: [Double]])
        XCTAssertEqual(features["shadow"], [1, (350 * 100 * scale * scale).rounded()], "only the shadow the port shows counts")
        XCTAssertEqual(features["group"]?.first, 1)
        XCTAssertEqual(features["corner"]?.first, 1)
        let materialPixels = ((390 * 80 + 390 * 84) * scale * scale).rounded()
        XCTAssertEqual(features["material"], [2, materialPixels], "the two materials, each once")
        XCTAssertEqual((inventory["private"] as? [String: Any])?["backdrop"] as? [Double], [2, materialPixels], "each material's backdrop layer")
        let mounted = try XCTUnwrap(inventory["mounted"] as? Int), layers = try XCTUnwrap(inventory["layers"] as? Int)
        XCTAssertGreaterThan(mounted, layers, "the shadow above the port is mounted and shows nothing")
        XCTAssertGreaterThan(layers, 5)
        XCTAssertGreaterThan(inventory["bounds"] as? Double ?? 0, 390 * 844 * scale * scale, "the window's own layers fill it")
        // A kind on more than four nodes in one place is one row of their span and count; four keep theirs
        let masks = (0..<6).map { FrameSampler.RenderRow(kind: "mask", place: "content", node: "text-\($0)", top: 1500 + Double($0) * 40, bottom: 1520 + Double($0) * 40, count: 1) }
        let shadows = (0..<4).map { FrameSampler.RenderRow(kind: "shadow", place: "content", node: "card-\($0)", top: Double($0) * 100, bottom: Double($0) * 100 + 80, count: 2) }
        let rowsOut = FrameSampler.collapsed(masks + shadows)
        XCTAssertEqual(rowsOut.filter { $0.kind == "shadow" }.count, 4)
        let mask = try XCTUnwrap(rowsOut.first { $0.kind == "mask" })
        XCTAssertEqual(rowsOut.filter { $0.kind == "mask" }.count, 1)
        XCTAssertEqual(mask.node, "6 nodes")
        XCTAssertEqual(mask.top, 1500)
        XCTAssertEqual(mask.bottom, 1720)
        XCTAssertEqual(mask.count, 6)
        XCTAssertEqual(rowsOut.map(\.top), rowsOut.map(\.top).sorted(), "down the scroller")
        let fixed = FrameSampler.RenderRow(kind: "backdrop", place: "fixed", node: "", top: 760, bottom: 844, count: 1)
        XCTAssertEqual(FrameSampler.collapsed(shadows + [fixed]).first?.place, "fixed", "what every frame shows first")
    }

    /// A session's viewport in a window of the hosted scene, and the window.
    private func windowed() throws -> (ExactSession, UIWindow) {
        let window = UIWindow(windowScene: try XCTUnwrap(hostedWindowScene()))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 844)
        window.rootViewController = UIViewController()
        window.makeKeyAndVisible()
        let session = ExactApp.shared.makeSession()
        XCTAssertNil(session.boot(size: CGSize(width: 390, height: 844)).error)
        session.presenter.viewport.frame = window.bounds
        window.rootViewController?.view.addSubview(session.presenter.viewport)
        return (session, window)
    }

    /// A link of the test's own that asks for an update every frame.
    @available(iOS 18.0, *)
    private func updates(_ view: UIView) -> UIUpdateLink {
        let link = UIUpdateLink(view: view)
        link.addAction(to: .afterUpdateComplete) { _, _ in }
        link.requiresContinuousUpdates = true
        link.isEnabled = true
        return link
    }

    /// Run the main run loop until `done`, for at most five seconds.
    private func until(_ what: String, _ done: () -> Bool) {
        let deadline = Date().addingTimeInterval(5)
        while !done(), Date() < deadline { RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02)) }
        XCTAssertTrue(done(), what)
    }
}

/// A display link's target that runs a closure at each callback.
private final class Ticker: NSObject {
    let body: () -> Void
    init(_ body: @escaping () -> Void) { self.body = body }
    @objc func tick() { body() }
}
#endif
