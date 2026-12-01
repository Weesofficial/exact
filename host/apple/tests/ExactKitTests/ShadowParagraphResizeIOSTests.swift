#if os(iOS)
import CoreGraphics
import Metal
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactSurfaces

private var handedTextures = 0

/// A view Core Animation displays before `Shadow` captures it (an
/// `ExactSession.applyNow` commit, then the scheduled capture) has
/// `needsDisplay()` false and keeps its backing-store object across the
/// redraw, so its mirror must learn of the redraw some other way.
///   bun host/apple/build.mjs --test --ios --only ShadowParagraphResizeIOSTests
final class ShadowParagraphResizeIOSTests: XCTestCase {
    override class func setUp() { super.setUp(); ExactSurfaces.install() }
    override func setUp() { handedTextures = 0 }

    private struct Fixture {
        let session: ExactSession, window: UIWindow, overlay: UIView, shadow: Shadow, scale: CGFloat
        var width: Int { Int((overlay.bounds.width * scale).rounded()) }
        var height: Int { Int((overlay.bounds.height * scale).rounded()) }
    }

    private static let line = 26.0
    private static let textStyle: [String: Any] = ["font_size": 17.0, "line_height": "26px", "text_color": [23.0, 23.0, 23.0, 255.0]]
    private static let runStyle: [String: Any] = ["font_size": 17.0, "text_color": [23.0, 23.0, 23.0, 255.0]]

    /// A composite canvas (`childrenMode` 1, the zero-copy hand-over) over a
    /// container of the given children, frames in points.
    private func fixture(_ label: String, in scene: UIWindowScene, _ children: [[String: Any]], frames: [(UInt32, CGRect)]) throws -> Fixture {
        let shadow = try XCTUnwrap(Shadow.shared, "no Metal capture here")
        let s = ExactApp.shared.makeSession(label: label)
        let m = GpuModule(
            create: { _, _, _, _, _ in 7 }, bind: { _, _, _ in 0 }, render: { _, _, _, _, _ in 0 }, dirty: { _ in 0 }, destroy: { _ in },
            texture: { _, _, _, _, _ in 0 }, textureMetal: { _, _, _, _ in handedTextures += 1; return 0 }, sync: { 0 },
            childrenMode: { _ in 1 }, readback: { _, _, _, _, _, _, _ in 0 },
            child: { _, _, _, _, _, _, _, _, _, _, _, _ in 0 }, childrenCount: { _, _ in 0 }, placement: { _, _, _, _ in 0 },
            shader: nil, validateShader: nil, clearShaders: nil, errorLen: { 0 }, errorPtr: { nil },
            wantsInput: nil, input: nil, messages: nil, published: nil, agent: nil, outPtr: nil
        )
        s.surfaceHost.modules[""] = m; s.surfaceHost.attempted = [""]
        m.canvases.add(s.surfaceHost)
        let window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 440, height: 520)
        s.presenter.viewport.frame = window.bounds
        window.addSubview(s.presenter.viewport)
        window.makeKeyAndVisible()
        let ids = children.compactMap { $0["op"] as? String == "create" ? $0["id"] as? Int : nil }
        var ops: [[String: Any]] = [["op": "create", "id": 1, "kind": "canvas"], ["op": "create", "id": 2, "kind": "view"]]
        ops += children
        ops += [["op": "children", "id": 1, "ids": [2]], ["op": "children", "id": 2, "ids": ids], ["op": "roots", "ids": [1]],
                ["op": "surface", "id": 1, "name": "glass", "values": []],
                ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 440.0, "h": 520.0], ["op": "frame", "id": 2, "x": 0.0, "y": 0.0, "w": 440.0, "h": 520.0]]
        ops += frames.map { ["op": "frame", "id": $0.0, "x": $0.1.minX, "y": $0.1.minY, "w": $0.1.width, "h": $0.1.height] }
        s.apply(wireBatch(ops))
        let overlay = try XCTUnwrap(s.presenter.views[1]?.overlay)
        window.layoutIfNeeded()
        waitForMainQueue()
        XCTAssertEqual(overlay.alpha, 0, "the canvas paints its children through its surface")
        return Fixture(session: s, window: window, overlay: overlay, shadow: shadow, scale: window.screen.scale)
    }

    /// The hand-over texture's pixels, rows top-down.
    private func pixels(_ f: Fixture, _ tex: MTLTexture) throws -> [UInt8] {
        let w = tex.width, h = tex.height, len = w * h * 4
        let buf = try XCTUnwrap(f.shadow.device.makeBuffer(length: len, options: .storageModeShared))
        let cb = try XCTUnwrap(f.shadow.queue.makeCommandBuffer())
        let blit = try XCTUnwrap(cb.makeBlitCommandEncoder())
        blit.copy(from: tex, sourceSlice: 0, sourceLevel: 0, sourceOrigin: MTLOrigin(x: 0, y: 0, z: 0), sourceSize: MTLSize(width: w, height: h, depth: 1),
                  to: buf, destinationOffset: 0, destinationBytesPerRow: w * 4, destinationBytesPerImage: len)
        blit.endEncoding()
        cb.commit()
        cb.waitUntilCompleted()
        return Array(UnsafeBufferPointer(start: buf.contents().assumingMemoryBound(to: UInt8.self), count: len))
    }

    private func pixels(_ bitmap: Bitmap) throws -> [UInt8] {
        Array(UnsafeBufferPointer(start: try XCTUnwrap(bitmap.bytes).assumingMemoryBound(to: UInt8.self), count: bitmap.width * bitmap.height * 4))
    }

    /// The overlay as both GPU passes draw it now, and as the CPU capture
    /// draws the live layers: the oracle.
    private func captures(_ f: Fixture) throws -> (handed: [UInt8], readback: [UInt8], cpu: [UInt8]) {
        let handed = try pixels(f, try XCTUnwrap(f.shadow.renderTexture(f.overlay, scale: f.scale)))
        let readback = try XCTUnwrap(Bitmap.blank(width: f.width, height: f.height))
        XCTAssertTrue(f.shadow.render(f.overlay, scale: f.scale, into: readback))
        return (handed, try pixels(readback), try live(f))
    }

    /// The overlay's live backing stores, as the CPU capture draws them.
    private func live(_ f: Fixture) throws -> [UInt8] {
        let bitmap = try XCTUnwrap(Bitmap.blank(width: f.width, height: f.height))
        Capture.draw(f.overlay, scale: f.scale, into: bitmap)
        return try pixels(bitmap)
    }

    /// Pixels with ink in `rect` (points) of an overlay-sized picture.
    private func ink(_ f: Fixture, _ bytes: [UInt8], _ rect: CGRect) -> Int {
        let x0 = max(0, Int((rect.minX * f.scale).rounded(.down))), x1 = min(f.width, Int((rect.maxX * f.scale).rounded(.up)))
        let y0 = max(0, Int((rect.minY * f.scale).rounded(.down))), y1 = min(f.height, Int((rect.maxY * f.scale).rounded(.up)))
        var count = 0
        for y in y0..<y1 { for x in x0..<x1 where bytes[(y * f.width + x) * 4 + 3] > 20 { count += 1 } }
        return count
    }

    /// Text that fills `lines` lines of a 386-point paragraph at 17 points,
    /// its last line most of the way.
    private func text(lines: Int) -> String {
        let font = UIFont.systemFont(ofSize: 17)
        func count(_ s: String) -> Int {
            let h = (s as NSString).boundingRect(with: CGSize(width: 386, height: CGFloat.greatestFiniteMagnitude), options: .usesLineFragmentOrigin, attributes: [.font: font], context: nil).height
            return Int((h / font.lineHeight).rounded())
        }
        var words: [String] = []
        var n = 0
        while count((words + ["streaming\(n)"]).joined(separator: " ")) <= lines { words.append("streaming\(n)"); n += 1 }
        return words.dropLast(2).joined(separator: " ")
    }

    /// Each line of a paragraph pre-displayed at a new height is in both GPU
    /// captures as it is in the live layer, the line just added included.
    func testAParagraphGrownAfterCoreAnimationDisplayedItIsCapturedWhole() throws {
        let frame = CGRect(x: 16, y: 200, width: 386, height: Self.line)
        let inline = CGRect(x: 16, y: 20, width: 386, height: Self.line)
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "Core Animation displays a layer only in a scene's window")
        }
        let f = try fixture("shadow-paragraph-grows", in: scene, [
            ["op": "create", "id": 3, "kind": "text", "props": ["text": text(lines: 1)], "style": Self.textStyle],
            ["op": "create", "id": 4, "kind": "text", "style": Self.textStyle],
            ["op": "paragraph", "id": 4, "runs": [["id": 40, "parent": 4, "paint": true, "props": ["text": text(lines: 1)], "style": Self.runStyle]]],
        ], frames: [(3, frame), (4, inline)])
        defer { f.session.destroy() }
        let plain = try XCTUnwrap(f.session.presenter.views[3]), runs = try XCTUnwrap(f.session.presenter.views[4])
        _ = try captures(f)
        for lines in 2...5 {
            let h = Self.line * Double(lines)
            let words = text(lines: lines)
            f.session.apply(wireBatch([
                ["op": "props", "id": 3, "set": ["text": words]],
                ["op": "frame", "id": 3, "x": frame.minX, "y": frame.minY, "w": frame.width, "h": h],
                ["op": "paragraph", "id": 4, "runs": [["id": 40 + lines, "parent": 4, "paint": true, "props": ["text": words], "style": Self.runStyle]]],
                ["op": "frame", "id": 4, "x": inline.minX, "y": inline.minY, "w": inline.width, "h": h],
            ]))
            plain.layer.displayIfNeeded()
            runs.layer.displayIfNeeded()
            XCTAssertFalse(plain.layer.needsDisplay() || runs.layer.needsDisplay(), "Core Animation displayed both before the capture")
            // The live layers before and after the commit: a capture that
            // misses a line the live layer still has is the mirror's fault.
            let before = try live(f)
            CATransaction.flush()
            let after = try live(f)
            let handed = handedTextures
            waitForMainQueue()
            XCTAssertGreaterThan(handedTextures, handed, "the batch scheduled a capture")
            let (gpu, readback, cpu) = try captures(f)
            for (name, top) in [("plain", frame.minY), ("inline", inline.minY)] {
                for row in 0..<lines {
                    let rect = CGRect(x: 16, y: top + Self.line * Double(row), width: 386, height: Self.line)
                    let want = ink(f, cpu, rect)
                    let said = "\(name) at \(lines) lines, line \(row + 1): live \(ink(f, before, rect)) before the flush, \(ink(f, after, rect)) after, \(want) after the captures"
                    XCTAssertGreaterThan(ink(f, before, rect), 300, said)
                    XCTAssertGreaterThan(want, 300, said)
                    for (pass, got) in [("renderTexture", ink(f, gpu, rect)), ("render", ink(f, readback, rect))] {
                        XCTAssertLessThan(abs(got - want), want / 8, "\(pass) drew \(got): \(said)")
                    }
                }
            }
        }
    }

    /// A paragraph and a UIKit label redrawn at the same size after Core
    /// Animation displayed them show their new text, not their old.
    func testASameSizeRedrawAfterCoreAnimationDisplayedItIsCaptured() throws {
        let frame = CGRect(x: 16, y: 240, width: 386, height: Self.line)
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "Core Animation displays a layer only in a scene's window")
        }
        let f = try fixture("shadow-same-size-redraw", in: scene, [
            ["op": "create", "id": 3, "kind": "text", "props": ["text": "LEFT"], "style": Self.textStyle],
        ], frames: [(3, frame)])
        defer { f.session.destroy() }
        let paragraph = try XCTUnwrap(f.session.presenter.views[3])
        let label = UILabel(frame: CGRect(x: 16, y: 300, width: 386, height: Self.line))
        label.font = .systemFont(ofSize: 17, weight: .bold)
        label.text = "LEFT"
        try XCTUnwrap(f.session.presenter.views[2]).addSubview(label)
        f.window.layoutIfNeeded()
        let left = { (y: CGFloat) in CGRect(x: 16, y: y, width: 100, height: Self.line) }
        let right = { (y: CGFloat) in CGRect(x: 280, y: y, width: 120, height: Self.line) }
        let first = try captures(f)
        for y in [frame.minY, label.frame.minY] {
            XCTAssertGreaterThan(ink(f, first.handed, left(y)), 50)
            XCTAssertEqual(ink(f, first.handed, right(y)), 0)
        }
        f.session.apply(wireBatch([
            ["op": "style", "id": 3, "style": Self.textStyle.merging(["text_align": "right"]) { $1 }],
            ["op": "props", "id": 3, "set": ["text": "RIGHT"]],
        ]))
        label.textAlignment = .right
        label.text = "RIGHT"
        paragraph.layer.displayIfNeeded()
        label.layer.displayIfNeeded()
        CATransaction.flush()
        XCTAssertFalse(paragraph.layer.needsDisplay() || label.layer.needsDisplay(), "Core Animation displayed both before the capture")
        waitForMainQueue()
        let (gpu, readback, cpu) = try captures(f)
        for (name, y) in [("paragraph", frame.minY), ("label", label.frame.minY)] {
            XCTAssertEqual(ink(f, cpu, left(y)), 0, "\(name): the live layer redrew")
            for (pass, bytes) in [("renderTexture", gpu), ("render", readback)] {
                XCTAssertEqual(ink(f, bytes, left(y)), 0, "\(pass) kept the \(name)'s old text")
                XCTAssertGreaterThan(ink(f, bytes, right(y)), 50, "\(pass) missed the \(name)'s new text")
            }
        }
    }

    /// A crop of a paragraph's backing store changed between captures, with
    /// no redraw, is captured as it now shows.
    func testACroppedBackingStoreIsCapturedAsItShows() throws {
        guard let scene = hostedWindowScene() else {
            throw missing("scene", "Core Animation displays a layer only in a scene's window")
        }
        let frame = CGRect(x: 16, y: 240, width: 386, height: Self.line)
        let f = try fixture("shadow-crop", in: scene, [
            ["op": "create", "id": 3, "kind": "text", "props": ["text": "LEFT"], "style": Self.textStyle],
        ], frames: [(3, frame)])
        defer { f.session.destroy() }
        let layer = try XCTUnwrap(f.session.presenter.views[3]).layer
        let left = CGRect(x: 16, y: frame.minY, width: 100, height: Self.line)
        XCTAssertGreaterThan(ink(f, try captures(f).handed, left), 50)
        CATransaction.begin(); CATransaction.setDisableActions(true)
        layer.contentsRect = CGRect(x: 0.5, y: 0, width: 0.5, height: 1)
        CATransaction.commit()
        let (gpu, readback, cpu) = try captures(f)
        XCTAssertEqual(ink(f, cpu, left), 0, "the live layer shows the right half of its store, which is empty")
        XCTAssertEqual(ink(f, gpu, left), 0, "renderTexture kept the old crop")
        XCTAssertEqual(ink(f, readback, left), 0, "render kept the old crop")
    }
}
#endif
