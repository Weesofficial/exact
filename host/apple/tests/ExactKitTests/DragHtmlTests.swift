// A drag's formatted text on iOS and the Mac (LLP 1094.000 D19): the
// canonical form split among the items after the block that holds each
// file's picture, each element and declaration as both of D19's tables'
// Apple column says, roles as the app shows them, each item's forms ahead of
// its file (RTFD when a picture shows, then RTF, then HTML with each picture
// that was read as a `data:` URI), made only when asked for, and an Exact
// drop still reading the item's file.
import UniformTypeIdentifiers
import XCTest
@testable import ExactCore
@testable import ExactDragOut
@testable import ExactKit
#if os(iOS)
import UIKit
@testable import ExactDragIn
#elseif os(macOS)
import AppKit
#endif

/// The collection D19 names, as the commit writes it: a title, a
/// description, then each place's name and picture, each picture a file of
/// the drag in a `div` of its own.
private let collection = """
<p><b>Peaks</b></p><p>Two &amp; more</p><p>Fuji</p><div><img src="app:/data/fuji.jpg" alt="Fuji"></div>\
<p>Hood <a href="https://example.com/hood">map</a></p><div><img src="app:/data/hood.jpg" alt="Hood"></div><p>The end</p>
"""

/// A stand-in for the session's `shareOpen`: a descriptor of a small file
/// named for each `app:/` entry, and on which thread it was asked.
private final class Opened {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("drag-html-\(UUID().uuidString)", isDirectory: true)
    var onMain: [Bool] = []
    init() { try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
    deinit { try? FileManager.default.removeItem(at: folder) }
    func open(_ entry: String, _ journal: DragFiles.Journal) -> Result<Int32, Error> {
        onMain.append(Thread.isMainThread)
        let file = folder.appendingPathComponent((entry as NSString).lastPathComponent)
        try? Data("picture of \(entry)".utf8).write(to: file)
        return .success(Darwin.open(file.path, O_RDONLY))
    }
}

/// The attachments and the text of an RTFD form.
private func readRTFD(_ data: Data) throws -> (attachments: Int, text: String) {
    let string = try NSAttributedString(data: data, options: [.documentType: NSAttributedString.DocumentType.rtfd], documentAttributes: nil)
    var attachments = 0
    string.enumerateAttribute(.attachment, in: NSRange(location: 0, length: string.length)) { value, _, _ in
        if value != nil { attachments += 1 }
    }
    return (attachments, string.string.replacingOccurrences(of: "\u{FFFC}", with: ""))
}

/// The attributed string of a canonical form with no files, its roles as `look` gives them.
private func rich(_ html: String, look: DragHtml.Look = DragHtml.Look()) -> NSAttributedString {
    DragRich.attributed(DragHtml.parts(html, files: [])[0].nodes, pictures: [:], look: look)
}

/// The attributes at the start of the run whose text is `text`.
private func at(_ string: NSAttributedString, _ text: String) throws -> [NSAttributedString.Key: Any] {
    let range = (string.string as NSString).range(of: text)
    XCTAssertNotEqual(range.location, NSNotFound, "\(text) in \(string.string)")
    guard range.location != NSNotFound else { throw XCTSkip("no \(text)") }
    return string.attributes(at: range.location, effectiveRange: nil)
}

private func font(_ a: [NSAttributedString.Key: Any]) throws -> DragFont { try XCTUnwrap(a[.font] as? DragFont) }
private func style(_ a: [NSAttributedString.Key: Any]) throws -> NSParagraphStyle { try XCTUnwrap(a[.paragraphStyle] as? NSParagraphStyle) }
private func bold(_ f: DragFont) -> Bool {
    #if os(iOS)
    f.fontDescriptor.symbolicTraits.contains(.traitBold)
    #else
    f.fontDescriptor.symbolicTraits.contains(.bold)
    #endif
}
private func italic(_ f: DragFont) -> Bool {
    #if os(iOS)
    f.fontDescriptor.symbolicTraits.contains(.traitItalic)
    #else
    f.fontDescriptor.symbolicTraits.contains(.italic)
    #endif
}
private func srgb(_ c: Any?) -> [Int] {
    #if os(iOS)
    guard let c = c as? UIColor else { return [] }
    var (r, g, b, a): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
    c.getRed(&r, green: &g, blue: &b, alpha: &a)
    #else
    guard let c = (c as? NSColor)?.usingColorSpace(.sRGB) else { return [] }
    let (r, g, b, a) = (c.redComponent, c.greenComponent, c.blueComponent, c.alphaComponent)
    #endif
    return [r, g, b, a].map { Int(($0 * 255).rounded()) }
}

final class DragHtmlTests: XCTestCase {
    func testTheTextSplitsAfterTheBlockThatHoldsEachFilesPicture() {
        let parts = DragHtml.parts(collection, files: ["app:/data/fuji.jpg", "app:/data/hood.jpg"])
        XCTAssertEqual(parts.count, 2, "one part a file")
        XCTAssertEqual(parts.map(\.sources), [["app:/data/fuji.jpg"], ["app:/data/hood.jpg"]])
        XCTAssertEqual(DragHtml.html(parts[0], look: .init()), "<p><b>Peaks</b></p><p>Two &amp; more</p><p>Fuji</p><div></div>", "the title and description with the first place, no img")
        XCTAssertEqual(DragHtml.html(parts[1], look: .init()), "<p>Hood <a href=\"https://example.com/hood\">map</a></p><div></div><p>The end</p>", "the last place keeps what follows")
        // A file the text does not show carries none; with no files one part carries it all
        XCTAssertTrue(DragHtml.parts(collection, files: ["assets/other.jpg", "app:/data/fuji.jpg"])[0].isEmpty)
        XCTAssertEqual(DragHtml.parts(collection, files: []).map(\.sources), [["app:/data/fuji.jpg", "app:/data/hood.jpg"]])
        // A table of places holds both pictures, so it goes to the last of them
        let table = "<p>Peaks</p><table><tr><td><img src=\"app:/data/fuji.jpg\"></td><td><img src=\"app:/data/hood.jpg\"></td></tr></table>"
        let both = DragHtml.parts(table, files: ["app:/data/fuji.jpg", "app:/data/hood.jpg"])
        XCTAssertTrue(both[0].isEmpty)
        XCTAssertEqual(both[1].sources, ["app:/data/fuji.jpg", "app:/data/hood.jpg"])
    }

    func testTheFormsAreRTFDWithItsAttachmentsThenRTFThenHTML() throws {
        let opened = Opened()
        let part = DragHtml.parts(collection, files: ["app:/data/fuji.jpg", "app:/data/hood.jpg"])[0]
        let pictures = DragHtml.pictures(part.sources, read: { entry in
            guard case .success(let fd) = opened.open(entry, DragFiles.Journal()) else { return nil }
            defer { Darwin.close(fd) }
            return DragHtml.read(fd)
        }, left: { _, _ in XCTFail("nothing is left out") })
        let forms = DragHtml.forms(part, pictures: pictures, look: .init())
        XCTAssertEqual(forms.map(\.0), [.flatRTFD, .rtf, .html])
        let rtfd = try readRTFD(forms[0].1)
        XCTAssertEqual(rtfd.attachments, 1, "the picture is an attachment of its file")
        XCTAssertTrue(rtfd.text.hasPrefix("Peaks\nTwo & more\nFuji"), rtfd.text)
        let rtf = try NSAttributedString(data: forms[1].1, options: [.documentType: NSAttributedString.DocumentType.rtf], documentAttributes: nil)
        XCTAssertTrue(bold(try font(rtf.attributes(at: 0, effectiveRange: nil))), "the title is bold in RTF")
        let bytes = try XCTUnwrap(pictures["app:/data/fuji.jpg"])
        XCTAssertTrue(String(decoding: forms[2].1, as: UTF8.self).hasSuffix("<p>Fuji</p><div><img src=\"data:image/jpeg;base64,\(bytes.base64EncodedString())\" alt=\"Fuji\"></div>"),
                      "the HTML form carries the picture as a data: URI, as WebKit, which reads HTML ahead of RTFD, keeps it")
        XCTAssertFalse(DragHtml.html(part, pictures: [:], look: .init()).contains("<img"), "a picture that was not read stays out")
        XCTAssertEqual(DragHtml.forms(DragHtml.parts("<p>Fuji</p>", files: [])[0], pictures: [:], look: .init()).map(\.0), [.rtf, .html], "no picture, no RTFD")
    }

    /// D19's elements' table, Apple's column.
    func testEachElementCarriesAsTheElementsTableSays() throws {
        let body = DragHtml.Look().body
        let s = rich("<h1>Head</h1><p>A <b>bold</b> <i>slant</i> <u>under</u> <s>struck</s> <mark>marked</mark> <small>small</small> x<sup>2</sup> <code>code</code> <a href=\"https://example.com\">link</a></p>"
            + "<blockquote>Quoted</blockquote><pre>one\ntwo</pre><ul><li><div>Bullet</div><ol start=\"3\"><li>Three</li></ol></li></ul><hr><p>Line<br>break</p>")
        #if os(iOS)
        let platformBody: CGFloat = 17
        #else
        let platformBody: CGFloat = 13
        #endif
        XCTAssertEqual(try font(at(s, "bold")).pointSize, platformBody, "a run that names no size is the platform's body text size")
        let head = try font(at(s, "Head"))
        XCTAssertEqual(head.pointSize, body * 2, accuracy: 0.01)
        XCTAssertTrue(bold(head))
        XCTAssertTrue(bold(try font(at(s, "bold"))))
        XCTAssertTrue(italic(try font(at(s, "slant"))))
        XCTAssertEqual(try at(s, "under")[.underlineStyle] as? Int, NSUnderlineStyle.single.rawValue)
        XCTAssertEqual(try at(s, "struck")[.strikethroughStyle] as? Int, NSUnderlineStyle.single.rawValue)
        XCTAssertEqual(srgb(try at(s, "marked")[.backgroundColor]), [255, 255, 0, 255], "mark is yellow")
        XCTAssertEqual(srgb(try at(s, "marked")[.foregroundColor]), [0, 0, 0, 255], "with black text")
        XCTAssertEqual(try font(at(s, "small")).pointSize, body * 0.83, accuracy: 0.01)
        #if os(macOS)
        XCTAssertEqual(try at(s, "2")[.superscript] as? Int, 1, "sup is the Mac's superscript")
        #else
        XCTAssertGreaterThan(try at(s, "2")[.baselineOffset] as? CGFloat ?? 0, 0, "sup raises its baseline on iOS")
        #endif
        XCTAssertEqual(try font(at(s, "code")).familyName, "Menlo")
        XCTAssertEqual(try at(s, "link")[.link] as? URL, URL(string: "https://example.com"))
        XCTAssertEqual(try style(at(s, "Quoted")).headIndent, 40)
        XCTAssertTrue(s.string.contains("one\u{2028}two"), "pre's line breaks are line separators")
        XCTAssertEqual(try font(at(s, "one")).familyName, "Menlo")
        let bullet = try style(at(s, "Bullet"))
        XCTAssertEqual(bullet.textLists.map(\.markerFormat), [.disc])
        XCTAssertTrue(s.string.contains("\t\(NSTextList(markerFormat: .disc, options: 0).marker(forItemNumber: 1))\tBullet"), s.string)
        let three = try style(at(s, "Three"))
        XCTAssertEqual(three.textLists.map(\.markerFormat), [.disc, .decimal], "a nested list keeps its outer list")
        XCTAssertEqual(three.textLists.last?.startingItemNumber, 3)
        XCTAssertTrue(s.string.contains("\t3.\tThree") || s.string.contains("\t3\tThree"), s.string)
        XCTAssertTrue(s.string.contains(String(repeating: "\u{2500}", count: 24)), "hr is a line of 24 box-drawing characters")
        XCTAssertTrue(s.string.contains("Line\u{2028}break"))
        // Margins collapse as CSS's do: the hr's half em below and the p's em above leave one em between them
        let rule = try style(at(s, "\u{2500}"))
        XCTAssertEqual(rule.paragraphSpacing + (try style(at(s, "Line")).paragraphSpacingBefore), body, accuracy: 0.01)
    }

    func testATableIsTextTableBlocksWithItsSpans() throws {
        let s = rich("<table><caption>Places</caption><tfoot><tr><td>Foot</td></tr></tfoot><thead><tr><th>Name</th><th>Height</th></tr></thead>"
            + "<tbody><tr><td colspan=\"2\" style=\"background-color: #eeeeee; border-top-width: 2px; border-top-style: solid; padding-left: 8px;\">Fuji</td></tr>"
            + "<tr><td rowspan=\"2\">3776</td><td>m</td></tr><tr><td>ft</td></tr></tbody></table>")
        XCTAssertEqual(try style(at(s, "Places")).alignment, .center, "the caption, centred above")
        let name = try style(at(s, "Name"))
        let cell = try XCTUnwrap(name.textBlocks.first as? NSTextTableBlock)
        XCTAssertEqual([cell.startingRow, cell.startingColumn], [0, 0])
        XCTAssertEqual(name.alignment, .center, "th is centred")
        XCTAssertTrue(bold(try font(at(s, "Name"))), "and bold")
        XCTAssertEqual(cell.table.numberOfColumns, 2)
        let fuji = try XCTUnwrap(try style(at(s, "Fuji")).textBlocks.first as? NSTextTableBlock)
        XCTAssertEqual([fuji.startingRow, fuji.columnSpan], [1, 2])
        XCTAssertEqual(srgb(fuji.backgroundColor), [238, 238, 238, 255])
        let tall = try XCTUnwrap(try style(at(s, "3776")).textBlocks.first as? NSTextTableBlock)
        XCTAssertEqual([tall.startingRow, tall.rowSpan], [2, 2])
        let ft = try XCTUnwrap(try style(at(s, "ft")).textBlocks.first as? NSTextTableBlock)
        XCTAssertEqual([ft.startingRow, ft.startingColumn], [3, 1], "past the cell that spans into its row")
        let foot = try XCTUnwrap(try style(at(s, "Foot")).textBlocks.first as? NSTextTableBlock)
        XCTAssertEqual(foot.startingRow, 4, "the foot's rows after the body's, as HTML lays them out")
        if #available(iOS 27.0, macOS 27.0, *) {
            XCTAssertEqual(fuji.width(for: .border, rectEdge: .minYEdge), 2)
            XCTAssertEqual(fuji.width(for: .padding, rectEdge: .minXEdge), 8)
        }
    }

    /// D19's property table, Apple's column.
    func testEachDeclarationCarriesAsThePropertyTableSays() throws {
        let body = DragHtml.Look().body
        let s = rich("<p style=\"font-family: &quot;Georgia&quot;, serif; font-size: 20px; color: #ff000080;\">Georgia</p>"
            + "<p style=\"font-family: &quot;No Such Family&quot;, monospace; font-size: 1.5rem;\">Fallback</p>"
            + "<p style=\"text-align: justify; text-indent: 1em; margin-left: 10px; line-height: 1.5; hyphens: auto;\">Para</p>"
            + "<p dir=\"rtl\" style=\"text-align: end;\">End</p>"
            + "<div><span style=\"font-weight: 300; letter-spacing: 2px; text-decoration-line: underline line-through; text-decoration-style: double; text-decoration-color: #0000ff; vertical-align: 3px;\">Light</span>"
            + "<span style=\"text-shadow: 1px 2px 3px #00ff00; -webkit-text-stroke-width: 2px; -webkit-text-stroke-color: #ff0000; font-variant-ligatures: none; background-color: color(display-p3 1 0 0 / 1);\">Shadow</span></div>")
        let georgia = try at(s, "Georgia")
        XCTAssertEqual(try font(georgia).familyName, "Georgia")
        XCTAssertEqual(try font(georgia).pointSize, 20, "a px is a point")
        XCTAssertEqual(srgb(georgia[.foregroundColor]), [255, 0, 0, 128])
        let fallback = try font(at(s, "Fallback"))
        XCTAssertEqual(fallback.familyName, "Menlo", "the first family installed")
        XCTAssertEqual(fallback.pointSize, body * 1.5, accuracy: 0.01, "a rem is the platform's body size")
        let para = try style(at(s, "Para"))
        XCTAssertEqual(para.alignment, .justified)
        XCTAssertEqual(para.headIndent, 10)
        XCTAssertEqual(para.firstLineHeadIndent, 10 + body, accuracy: 0.01)
        XCTAssertEqual(para.lineHeightMultiple, 1.5)
        XCTAssertEqual(para.hyphenationFactor, 1)
        let end = try style(at(s, "End"))
        XCTAssertEqual(end.baseWritingDirection, .rightToLeft)
        XCTAssertEqual(end.alignment, .left, "end in a right-to-left paragraph")
        let light = try at(s, "Light")
        XCTAssertEqual(light[.kern] as? CGFloat, 2)
        XCTAssertEqual(light[.underlineStyle] as? Int, NSUnderlineStyle.double.rawValue)
        XCTAssertEqual(light[.strikethroughStyle] as? Int, NSUnderlineStyle.double.rawValue)
        XCTAssertEqual(srgb(light[.underlineColor]), [0, 0, 255, 255])
        XCTAssertEqual(light[.baselineOffset] as? CGFloat, 3)
        XCTAssertFalse(bold(try font(light)))
        let shadowed = try at(s, "Shadow")
        let shadow = try XCTUnwrap(shadowed[.shadow] as? NSShadow)
        XCTAssertEqual(shadow.shadowBlurRadius, 3)
        XCTAssertEqual(shadow.shadowOffset.width, 1)
        XCTAssertEqual(try XCTUnwrap(shadowed[.strokeWidth] as? CGFloat), -2 / body * 100, accuracy: 0.01, "negative, as a percentage of the size, so it fills too")
        XCTAssertEqual(srgb(shadowed[.strokeColor]), [255, 0, 0, 255])
        XCTAssertEqual(shadowed[.ligature] as? Int, 0)
        XCTAssertNotNil(shadowed[.backgroundColor], "a Display P3 colour")
    }

    func testRolesAreTheAppsColoursAsTheDragBegins() throws {
        let html = "<p style=\"color: -exact-label; background-color: CanvasText;\">Role</p><p style=\"color: -exact-unknown; font-size: 2rem;\">Lost</p>"
        let look = DragHtml.Look.of(html, dark: true) { name, dark in
            XCTAssertTrue(dark)
            return ["label": [255, 255, 255, 255], "CanvasText": [10, 20, 30, 255]][name]
        }
        let s = rich(html, look: look)
        XCTAssertEqual(srgb(try at(s, "Role")[.foregroundColor]), [255, 255, 255, 255], "a dark app's text role lands white")
        XCTAssertEqual(srgb(try at(s, "Role")[.backgroundColor]), [10, 20, 30, 255])
        XCTAssertNil(try at(s, "Lost")[.foregroundColor], "a role the platform has no colour for leaves the destination's own")
        let page = DragHtml.html(DragHtml.parts(html, files: [])[0], look: look)
        XCTAssertEqual(page, "<p style=\"color: #ffffffff; background-color: #0a141eff;\">Role</p><p style=\"font-size: \(DragHtml.number(Double(look.body * 2)))px;\">Lost</p>")
    }

    /// Every case of the file the plan's, the page's and Android's tests read: its forms are made, and its RTF reads
    /// back with the attributed string's text, but for a list item's marker, which the reader draws from its list.
    func testEachSharedCasesFormsReadBack() throws {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../../../plan/src/drag_html/cases.json")
        let cases = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        let markers = { (s: String) in s.replacingOccurrences(of: #"(?m)^\t[^\t\n]*\t"#, with: "", options: .regularExpression).trimmingCharacters(in: .newlines) }
        for c in try XCTUnwrap(cases["cases"] as? [[String: Any]]) {
            guard let html = c["html"] as? String, !html.isEmpty else { continue }
            let part = DragHtml.parts(html, files: [])[0]
            let forms = DragHtml.forms(part, pictures: [:], look: .init())
            XCTAssertEqual(forms.map(\.0).suffix(2), [.rtf, .html], "\(c["name"] ?? "")")
            let back = try NSAttributedString(data: forms[forms.count - 2].1, options: [.documentType: NSAttributedString.DocumentType.rtf], documentAttributes: nil)
            let made = DragRich.attributed(part.nodes, pictures: [:], look: .init()).string
            XCTAssertEqual(markers(back.string), markers(made), "\(c["name"] ?? "")")
        }
    }

    /// What D19 measured on the Mac survives RTF, read back: the faces, colours, lines and their styles, the baseline,
    /// kerning, shadow, stroke, link, alignment, indents, spacing, line height, lists and tables.
    func testTheTablesRowsSurviveRTF() throws {
        let html = "<p style=\"text-align: center; margin-left: 12px; line-height: 1.5;\"><b>Bold</b> <span style=\"font-family: &quot;Georgia&quot;; font-style: italic; color: #336699; letter-spacing: 1px;\">Georgia</span>"
            + " <span style=\"text-decoration-line: underline; text-decoration-style: double; text-decoration-color: #ff0000; vertical-align: 2px;\">under</span>"
            + " <a href=\"https://example.com\">link</a> <span style=\"text-shadow: 1px 1px 2px #000000; -webkit-text-stroke-width: 1px;\">shadow</span></p>"
            + "<ol start=\"4\"><li>Four</li></ol><table><tr><td colspan=\"2\">Wide</td></tr><tr><td>Left</td><td>Right</td></tr></table>"
        let made = rich(html)
        let data = try made.data(from: NSRange(location: 0, length: made.length), documentAttributes: [.documentType: NSAttributedString.DocumentType.rtf])
        let back = try NSAttributedString(data: data, options: [.documentType: NSAttributedString.DocumentType.rtf], documentAttributes: nil)
        XCTAssertTrue(bold(try font(at(back, "Bold"))))
        let georgia = try at(back, "Georgia")
        XCTAssertEqual(try font(georgia).familyName, "Georgia")
        XCTAssertTrue(italic(try font(georgia)))
        XCTAssertEqual(srgb(georgia[.foregroundColor]), [51, 102, 153, 255])
        XCTAssertEqual(georgia[.kern] as? CGFloat, 1)
        let under = try at(back, "under")
        XCTAssertEqual(under[.underlineStyle] as? Int, NSUnderlineStyle.double.rawValue)
        XCTAssertEqual(srgb(under[.underlineColor]), [255, 0, 0, 255])
        XCTAssertEqual(under[.baselineOffset] as? CGFloat, 2)
        XCTAssertNotNil(try at(back, "link")[.link])
        XCTAssertNotNil(try at(back, "shadow")[.shadow])
        XCTAssertNotNil(try at(back, "shadow")[.strokeWidth])
        let para = try style(at(back, "Bold"))
        XCTAssertEqual(para.alignment, .center)
        XCTAssertEqual(para.headIndent, 12)
        XCTAssertEqual(para.lineHeightMultiple, 1.5)
        let four = try style(at(back, "Four"))
        XCTAssertEqual(four.textLists.first?.startingItemNumber, 4)
        let wide = try XCTUnwrap(try style(at(back, "Wide")).textBlocks.first as? NSTextTableBlock)
        XCTAssertEqual(wide.columnSpan, 2)
        XCTAssertEqual(try XCTUnwrap(try style(at(back, "Right")).textBlocks.first as? NSTextTableBlock).startingColumn, 1)
    }

    func testAPictureOverItsBoundIsLeftOutAndJournaled() {
        var left: [String] = []
        let big = Data(count: DragHtml.pictureBytes + 1)
        let pictures = DragHtml.pictures(["app:/data/big.jpg", "app:/data/notes.txt"], read: { _ in big }, left: { entry, why in left.append("\(entry): \(why)") })
        XCTAssertTrue(pictures.isEmpty)
        XCTAssertEqual(left, ["app:/data/big.jpg: it is larger than 32 MiB", "app:/data/notes.txt: it is not a picture"])
    }
}

#if os(iOS)
final class DragHtmlIOSTests: XCTestCase {
    private var window: UIWindow!

    private func node(_ props: [String: Any]) throws -> NodeView {
        let p = Presenter()
        window = UIWindow(frame: CGRect(x: 0, y: 0, width: 400, height: 800))
        p.viewport.frame = window.bounds
        window.addSubview(p.viewport)
        window.makeKeyAndVisible()
        p.apply(wireBatch([["op": "create", "id": 10, "kind": "view", "props": props],
                           ["op": "create", "id": 1, "kind": "view"], ["op": "children", "id": 1, "ids": [10]],
                           ["op": "roots", "ids": [1]], ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 400.0, "h": 800.0],
                           ["op": "frame", "id": 10, "x": 20.0, "y": 20.0, "w": 200.0, "h": 120.0]]))
        return try XCTUnwrap(p.views[10])
    }

    private func load(_ provider: NSItemProvider, _ type: String) throws -> Data {
        let done = expectation(description: "the form loads")
        var loaded: Data?
        _ = provider.loadDataRepresentation(forTypeIdentifier: type) { data, _ in loaded = data; done.fulfill() }
        wait(for: [done], timeout: 15)
        return try XCTUnwrap(loaded)
    }

    func testEachFilesItemCarriesItsFileThenItsPartOfTheFormattedText() throws {
        let opened = Opened()
        let card = try node(["draggable": "true", "dataTransferFiles": "app:/data/fuji.jpg\napp:/data/hood.jpg",
                             "dataTransferText": "Peaks", "dataTransferHtml": collection])
        let items = DragItems.items(of: card, in: nil, open: opened.open)
        XCTAssertEqual(items.count, 2, "one item a file")
        let first = items[0].itemProvider.registeredTypeIdentifiers
        XCTAssertEqual(Array(first.prefix(4)), [UTType.jpeg.identifier, UTType.flatRTFD.identifier, UTType.rtf.identifier, UTType.html.identifier],
                       "the file, then the forms: WebKit takes an item's first type of public.content as its file")
        XCTAssertTrue(first.contains(UTType.utf8PlainText.identifier), "the text on the first file's item")
        XCTAssertFalse(first.contains("com.apple.uikit.attributedstring"), "no attributed string object, whose plain text would lead")
        XCTAssertTrue(opened.onMain.isEmpty, "the lift opens no picture")
        let rtfd = try readRTFD(try load(items[1].itemProvider, UTType.flatRTFD.identifier))
        XCTAssertEqual(rtfd.attachments, 1)
        XCTAssertTrue(rtfd.text.hasPrefix("Hood map"), rtfd.text)
        XCTAssertEqual(String(decoding: try load(items[0].itemProvider, NodeItem.type), as: UTF8.self), UTType.jpeg.identifier, "the node item names the file's type")
        // An Exact drop reads the file behind the forms
        guard case .fileAndWords(let type, _, _) = DropItems.kind(of: items[0].itemProvider) else { return XCTFail("\(DropItems.kind(of: items[0].itemProvider))") }
        XCTAssertEqual(type, UTType.jpeg.identifier)
    }

    func testWithNoFileOneItemCarriesTheFormattedTextAndItsPictures() throws {
        let opened = Opened()
        let card = try node(["draggable": "true", "dataTransferText": "Fuji", "dataTransferPictures": "app:/data/fuji.jpg",
                             "dataTransferHtml": "<p>Fuji</p><div><img src=\"app:/data/fuji.jpg\"></div>"])
        let items = DragItems.items(of: card, in: nil, open: opened.open)
        XCTAssertEqual(items.count, 1)
        let types = items[0].itemProvider.registeredTypeIdentifiers
        XCTAssertEqual(Array(types.prefix(3)), [UTType.flatRTFD.identifier, UTType.rtf.identifier, UTType.html.identifier])
        XCTAssertEqual(try readRTFD(try load(items[0].itemProvider, UTType.flatRTFD.identifier)).attachments, 1, "the card lands as its name above its picture")
        XCTAssertEqual(opened.onMain, [false], "its picture read off the main thread, when asked")
    }
}
#endif

#if os(macOS)
final class DragHtmlMacTests: XCTestCase {
    private var window: NSWindow!

    private func node(_ props: [String: Any]) throws -> NodeView {
        let p = Presenter()
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 400), styleMask: [.titled], backing: .buffered, defer: false)
        window.contentView = p.viewport
        p.apply(wireBatch([["op": "create", "id": 1, "kind": "view"], ["op": "create", "id": 10, "kind": "view", "props": props],
                           ["op": "children", "id": 1, "ids": [10]], ["op": "roots", "ids": [1]],
                           ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 400.0, "h": 400.0],
                           ["op": "frame", "id": 10, "x": 20.0, "y": 20.0, "w": 200.0, "h": 120.0]]))
        return try XCTUnwrap(p.views[10])
    }

    func testEachFilesItemCarriesItsPartAsRTFAndHTMLAfterThePromise() throws {
        let opened = Opened()
        let card = try node(["draggable": "true", "dataTransferFiles": "app:/data/fuji.jpg\napp:/data/hood.jpg",
                             "dataTransferText": "Peaks", "dataTransferHtml": collection])
        let items = DragItemsMac.items(of: card, in: nil, open: opened.open)
        XCTAssertEqual(opened.onMain, [], "a file's item reads no picture: the pictures are the items' files")
        let first = try XCTUnwrap(items.first?.item as? FormsPromiseProvider)
        let pasteboard = NSPasteboard(name: NSPasteboard.Name("exact-drag-html-\(UUID().uuidString)"))
        defer { pasteboard.releaseGlobally() }
        let types = first.writableTypes(for: pasteboard)
        let promised = NSPasteboard.PasteboardType("com.apple.pasteboard.promised-file-content-type")
        XCTAssertLessThan(try XCTUnwrap(types.firstIndex(of: promised)), try XCTUnwrap(types.firstIndex(of: .rtf)), "the promise first, which AppKit reads it as a promise by")
        XCTAssertFalse(types.contains(.init(UTType.flatRTFD.identifier)), "no RTFD without its pictures")
        XCTAssertEqual(first.writingOptions(forType: .rtf, pasteboard: pasteboard), [], "written as the drag begins: AppKit asks a promise for no type it promises")
        let name = NSPasteboard.PasteboardType("com.apple.pasteboard.promised-file-name")
        let own = NSFilePromiseProvider(fileType: UTType.jpeg.identifier, delegate: DragItemsMac.PromiseWriter(entry: "", name: "", resolver: nil, journal: DragFiles.Journal()))
        XCTAssertEqual(first.writingOptions(forType: name, pasteboard: pasteboard), own.writingOptions(forType: name, pasteboard: pasteboard), "the promise's own types keep their options")
        pasteboard.clearContents()
        XCTAssertTrue(pasteboard.writeObjects([first]))
        let item = try XCTUnwrap(pasteboard.pasteboardItems?.first)
        let rtf = try NSAttributedString(data: try XCTUnwrap(item.data(forType: .rtf)), options: [.documentType: NSAttributedString.DocumentType.rtf], documentAttributes: nil)
        XCTAssertTrue(rtf.string.hasPrefix("Peaks\nTwo & more\nFuji"), rtf.string)
        XCTAssertFalse(item.string(forType: .html)?.contains("<img") ?? true, "a Mac file's item's HTML carries no picture: its file is the picture")
        XCTAssertEqual(item.data(forType: .init(NodeItem.type)), Data(UTType.jpeg.identifier.utf8), "the node item names the file's type")
        XCTAssertEqual(pasteboard.string(forType: promised), UTType.jpeg.identifier, "and the file is still promised")
    }

    func testWithNoFileOneItemCarriesTheFormattedTextThenTheText() throws {
        let card = try node(["draggable": "true", "dataTransferText": "Fuji", "dataTransferHtml": "<p><b>Fuji</b></p>"])
        let items = DragItemsMac.items(of: card, in: nil)
        let item = try XCTUnwrap(items.first?.item as? FormattedItem)
        let pasteboard = NSPasteboard(name: NSPasteboard.Name("exact-drag-html-\(UUID().uuidString)"))
        defer { pasteboard.releaseGlobally() }
        XCTAssertEqual(item.writableTypes(for: pasteboard), [.rtf, .html, .string], "no picture, no RTFD")
        pasteboard.clearContents()
        XCTAssertTrue(pasteboard.writeObjects([item]))
        XCTAssertEqual(pasteboard.string(forType: .string), "Fuji", "the plain text once")
        XCTAssertNotNil(pasteboard.data(forType: .rtf), "and the RTF, made when asked")
    }

    func testACardsPromisedPictureIsReadAsTheDragBeginsAndAnEarlyRequestWaitsForIt() throws {
        let opened = Opened()
        // A form asked for while the pictures are still being read waits for them, off the main thread too
        DragFiles.copies.isSuspended = true
        let card = try node(["draggable": "true", "dataTransferText": "Fuji", "dataTransferPictures": "app:/data/fuji.jpg",
                             "dataTransferHtml": "<p>Fuji</p><div><img src=\"app:/data/fuji.jpg\"></div>"])
        let item = try XCTUnwrap(DragItemsMac.items(of: card, in: nil, open: opened.open).first?.item as? FormattedItem)
        XCTAssertEqual(opened.onMain, [true], "its app:/ picture's descriptor opened as the drag begins, on the main thread")
        let pasteboard = NSPasteboard(name: NSPasteboard.Name("exact-drag-html-\(UUID().uuidString)"))
        defer { pasteboard.releaseGlobally() }
        XCTAssertEqual(item.writableTypes(for: pasteboard).first, .init(UTType.flatRTFD.identifier))
        XCTAssertEqual(item.writingOptions(forType: .init(UTType.flatRTFD.identifier), pasteboard: pasteboard), .promised)
        let asked = expectation(description: "the early request answers")
        var answered: Data?
        DispatchQueue.global().async {
            answered = item.pasteboardPropertyList(forType: .init(UTType.flatRTFD.identifier)) as? Data
            asked.fulfill()
        }
        DragFiles.copies.isSuspended = false
        wait(for: [asked], timeout: 15)
        XCTAssertEqual(try readRTFD(try XCTUnwrap(answered)).attachments, 1, "the early request gets the picture")
    }
}
#endif
