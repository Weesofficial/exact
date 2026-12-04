#if os(iOS)
import CoreText
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactMarkdown
@testable import ExactNavigation

/// LLP 1141.004 D3: a readout the bar hosts sets what it leaves unsaid as UIKit sets a plain bar item's title.
/// UIKit publishes no such font, so `FieldChromeCache.barItemFont` approximates it. This takes the font the host
/// gives the kernel (control text kind 5), steps its weight under Bold Text as the kernel does, draws the words
/// in the font the text engine makes for that run, and compares the box of its ink with a stock
/// `UIBarButtonItem(title:)`'s at every text size from the smallest to the largest. The width holds the weight:
/// medium and semibold differ by two device pixels or more. The amount of ink does not: UIKit's bar draws its
/// title with more ink than any weight of the same face draws in a label.
final class BarItemFontIOSTests: XCTestCase {
    private let controlID = UInt16.max

    /// A readout the bar hosts, styled as the kernel sends one with Bold Text `bold`. `check` takes the painting
    /// engine and a function that restyles the readout with the rows given and returns its node.
    private func withReadout(_ words: String, markdown: Bool = false, bold: Bool,
                             check: (TextEngine, ([String: Any]) -> NodeView) throws -> Void) throws {
        let oldBold = DisplayPreferences.agentBoldText
        DisplayPreferences.agentBoldText = bold
        defer { DisplayPreferences.agentBoldText = oldBold }

        let session = ExactApp.shared.makeSession(label: "bar-readout-font")
        let presenter = session.presenter, engine = session.text
        let traits = presenter.viewport.traitCollection
        defer {
            session.fieldChrome.configure(traits)
            session.destroy()
        }
        session.fieldChrome.configure(traits.modifyingTraits {
            $0.preferredContentSizeCategory = .large
            $0.legibilityWeight = bold ? .bold : .regular
        })
        let bar = Owner.shared.sync {
            _ = TextEngine.controlText(engine.measuring.opaque, 0, controlID)
            return TextEngine.controlText(engine.measuring.opaque, 5, controlID)
        }
        let style: [String: Any] = ["font_family": Int(controlID), "font_size": bar.size,
                                    "font_weight": bold ? bolder(Int(bar.weight)) : Int(bar.weight)]
        var props = ["text": words, "accessibilityRole": "status"]
        if markdown { props["markup"] = "markdown" }
        presenter.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view", "props": ["navigationKey": "log"]],
            ["op": "create", "id": 2, "kind": "view", "props": ["semanticTag": "header"]],
            ["op": "create", "id": 3, "kind": "text", "props": ["text": "Log", "accessibilityRole": "heading"]],
            ["op": "create", "id": 4, "kind": "text", "props": props, "style": style],
            ["op": "children", "id": 2, "ids": [3, 4]],
            ["op": "children", "id": 1, "ids": [2]],
            ["op": "roots", "ids": [1]],
        ]))
        let root = try XCTUnwrap(presenter.views[1])
        let shape = try XCTUnwrap(HeaderShape(route: root, back: nil, projected: true))
        let route = RouteController(root)
        let item = try XCTUnwrap(presenter.navigationHost.barItems(shape.trailing, route).first?.customView as? HostedItemView)
        XCTAssertEqual(item.node.id, 4)
        try check(engine) { overrides in
            let next = style.merging(overrides) { $1 }
            presenter.apply(wireBatch([["op": "style", "id": 4, "style": next]]))
            return item.node
        }
    }

    func testBoldTextStepsMarkdownEmphasisInAReadout() throws {
        let installed = MarkdownLink.installed
        ExactMarkdown.install()
        defer { MarkdownLink.installed = installed }
        let source = "Some **emphasis** here"
        for bold in [false, true] {
            try withReadout(source, markdown: true, bold: bold) { engine, readout in
                let node = readout([:])
                let runs = node.paragraphSpec().runs
                let emphasis = try XCTUnwrap(runs.first { $0.text == "emphasis" })
                XCTAssertEqual(emphasis.family, Int(controlID))
                XCTAssertEqual(emphasis.weight, bold ? 900 : 700)
                let base = node.textRun(source)
                let measured = Owner.shared.sync {
                    let measurer = engine.measuring
                    return measurer.presentation?.markdown(measurer, source: base, lineHeightRatio: nil, atoms: "", faces: "", rtl: false)
                }
                let measuredEmphasis = try XCTUnwrap(measured?.first { $0.text == "emphasis" })
                XCTAssertEqual(measuredEmphasis.weight, emphasis.weight)
                let heavy = try XCTUnwrap(TextEngine.cssWeight(of: engine.font(emphasis)))
                for words in ["Some ", " here"] {
                    let plain = try XCTUnwrap(runs.first { $0.text == words })
                    XCTAssertEqual(plain.weight, bold ? 700 : 500)
                    XCTAssertGreaterThan(heavy, try XCTUnwrap(TextEngine.cssWeight(of: engine.font(plain))))
                }

                let body = try XCTUnwrap(engine.platformControlFont)
                XCTAssertEqual(TextEngine.controlWeight(body), bold ? 600 : 400)
                let control = engine.font(size: body.pointSize, weight: TextEngine.controlWeight(body),
                                          family: Int(controlID), italic: false)
                XCTAssertTrue(control === body)
            }
        }
    }

    func testAReadoutsFontTakesAWrittenWidthAndAnItalicsWeight() throws {
        for bold in [false, true] {
            try withReadout("Handgloves", bold: bold) { engine, readout in
                func width(_ run: Run, font: UIFont) -> Double {
                    let line = CTLineCreateWithAttributedString(NSAttributedString(string: run.text, attributes: [.font: font]))
                    return CTLineGetTypographicBounds(line, nil, nil, nil)
                }
                let plain = try XCTUnwrap(readout([:]).paragraphSpec().runs.first)
                let normal = width(plain, font: engine.font(plain))
                for (property, value) in [("font_stretch", 75 as Any), ("font_variation_settings", [["wdth", 75]] as Any)] {
                    let run = try XCTUnwrap(readout([property: value]).paragraphSpec().runs.first)
                    let font = engine.font(run)
                    let axes = CTFontCopyVariation(font as CTFont) as? [NSNumber: NSNumber]
                    XCTAssertEqual(axes?[0x77647468]?.doubleValue, 75, property)
                    XCTAssertLessThan(width(run, font: font), normal, property)
                }
                // `TextCSSTests` holds every weight and a bold base; this holds that a readout's rows reach that font.
                for weight in [300, 550, 700] {
                    let run = try XCTUnwrap(readout(["font_style": "italic", "font_weight": weight]).paragraphSpec().runs.first)
                    let font = engine.font(run), system = engine.font(size: run.size, weight: weight, family: 0, italic: true)
                    let detail = "\(font.fontName) at weight \(weight), Bold Text \(bold)"
                    let traits = font.fontDescriptor.symbolicTraits
                    XCTAssertTrue(traits.contains(.traitItalic), detail)
                    XCTAssertEqual(font.fontName, system.fontName, detail)
                    let drawn = try XCTUnwrap(TextEngine.cssWeight(of: font), detail)
                    XCTAssertLessThanOrEqual(abs(drawn - weight), 1, detail)
                    if weight == 300 { XCTAssertFalse(traits.contains(.traitBold), detail) }
                }
            }
        }
    }

    /// The box around the dark pixels of `image` in `area`, both in points.
    private func ink(_ image: UIImage, in area: CGRect) -> CGRect? {
        guard let cg = image.cgImage, let data = cg.dataProvider?.data, let bytes = CFDataGetBytePtr(data) else { return nil }
        let scale = image.scale, row = cg.bytesPerRow, step = cg.bitsPerPixel / 8
        var box: CGRect?
        for y in max(0, Int(area.minY * scale))..<min(cg.height, Int(area.maxY * scale)) {
            for x in max(0, Int(area.minX * scale))..<min(cg.width, Int(area.maxX * scale)) {
                let p = bytes + y * row + x * step
                guard (Int(p[0]) + Int(p[1]) + Int(p[2])) / 3 < 128, p[3] > 128 else { continue }
                let dot = CGRect(x: CGFloat(x) / scale, y: CGFloat(y) / scale, width: 1 / scale, height: 1 / scale)
                box = box.map { $0.union(dot) } ?? dot
            }
        }
        return box
    }

    /// The kernel's Bold Text step on the system font (LLP 1115.000 D12.3).
    private func bolder(_ weight: Int) -> Int { [100: 200, 200: 300, 300: 400, 400: 600, 500: 700, 600: 800][weight] ?? 900 }

    func testTheBarItemFontDrawsAsUIKitsOwnTitle() throws {
        let controlID: UInt16 = 9
        let sizes: [UIContentSizeCategory] = [.extraSmall, .small, .medium, .large, .extraLarge, .extraExtraLarge,
                                              .extraExtraExtraLarge, .accessibilityMedium, .accessibilityExtraExtraExtraLarge]
        let cache = FieldChromeCache(), engine = TextEngine.pair(resolve: { _ in nil })
        engine.fieldChrome = cache
        Owner.shared.sync { engine.measuring.fieldChrome = cache }
        // Words for the width, capitals for the height: one item at each end of the bar
        let words = ["Updating", "HHHHHH"]
        for category in sizes {
            for bold in [false, true] {
                let root = UIViewController()
                root.view.backgroundColor = .white
                let items = words.map { UIBarButtonItem(title: $0, style: .plain, target: nil, action: nil) }
                if #available(iOS 26.0, *) { items.forEach { $0.hidesSharedBackground = true } }
                (root.navigationItem.leftBarButtonItem, root.navigationItem.rightBarButtonItem) = (items[0], items[1])
                let nav = UINavigationController(rootViewController: root)
                nav.traitOverrides.preferredContentSizeCategory = category
                nav.traitOverrides.legibilityWeight = bold ? .bold : .regular
                nav.navigationBar.tintColor = .black
                let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 400, height: 300))
                window.rootViewController = nav
                window.makeKeyAndVisible()
                nav.view.layoutIfNeeded()
                // As a session does: the window's traits configure the cache, the body font registers the
                // platform family, and the bar item's font is told in it
                cache.configure(nav.traitCollection)
                _ = Owner.shared.sync { TextEngine.controlText(engine.measuring.opaque, 0, controlID) }
                let told = Owner.shared.sync { TextEngine.controlText(engine.measuring.opaque, 5, controlID) }
                XCTAssertEqual(Owner.shared.sync { engine.measuring.platformControlID }, controlID)
                let weight = bold ? bolder(Int(told.weight)) : Int(told.weight)
                let font = engine.font(size: CGFloat(told.size), weight: weight, family: Int(controlID), italic: told.italic != 0)
                let labels = words.enumerated().map { i, text in
                    let label = UILabel()
                    (label.font, label.text, label.textColor, label.backgroundColor) = (font, text, .black, .white)
                    label.sizeToFit()
                    label.frame = CGRect(x: 20, y: 120 + 70 * CGFloat(i), width: label.bounds.width + 20, height: label.bounds.height + 20)
                    window.addSubview(label)
                    return label
                }
                // Both titles and both labels in one capture of the window, each cropped from it
                let bar = nav.navigationBar.convert(nav.navigationBar.bounds, to: window)
                let halves = [CGRect(x: bar.minX, y: bar.minY, width: bar.width / 2, height: bar.height),
                              CGRect(x: bar.midX, y: bar.minY, width: bar.width / 2, height: bar.height)]
                var image = UIImage()
                waitFor("UIKit draws both titles") {
                    image = UIGraphicsImageRenderer(bounds: window.bounds).image { window.layer.render(in: $0.cgContext) }
                    return halves.allSatisfy { ink(image, in: $0) != nil }
                }
                for (i, text) in words.enumerated() {
                    let stock = try XCTUnwrap(ink(image, in: halves[i])), drawn = try XCTUnwrap(ink(image, in: labels[i].frame))
                    let what = "\(category.rawValue)\(bold ? ", Bold Text" : ""), \(text), \(told.size) pt at \(weight)"
                    // As wide within a device pixel and a half on this 3x screen, where medium is a pixel narrower
                    // than UIKit's title and semibold two or more wider; as tall within two
                    XCTAssertEqual(drawn.width, stock.width, accuracy: 0.5, "\(what): as wide as UIKit's title")
                    XCTAssertEqual(drawn.height, stock.height, accuracy: 0.7, "\(what): as tall as UIKit's title")
                }
            }
        }
    }
}
#endif
