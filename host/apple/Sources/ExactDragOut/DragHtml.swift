// A drag's formatted text on iOS and the Mac (LLP 1094.000 D19): the
// canonical form the runner admitted (`dataTransferHtml`), split among the
// items after the top-level block that holds each file's picture, and each
// part's forms: RTFD when a picture shows, then RTF, then HTML with each
// picture that was read as a `data:` URI.
// The attributed string is built here from the canonical form
// (`DragRich`), never through `NSAttributedString`'s HTML importer, which
// loads WebKit on the main thread. Pictures are read off the main thread,
// within D19's bounds.
#if os(iOS) || os(macOS)
import ExactCore
import Foundation
import UniformTypeIdentifiers
#if os(iOS)
import UIKit
typealias DragFont = UIFont
typealias DragColor = UIColor
#else
import AppKit
typealias DragFont = NSFont
typealias DragColor = NSColor
#endif

enum DragHtml {
    /// A node of the canonical form.
    indirect enum Node: Equatable {
        case text(String)
        case element(String, [String: String], [Node])
    }

    /// An item's part of the formatted text: its top-level blocks, and its
    /// canonical form as written.
    struct Part: Equatable {
        var nodes: [Node] = []
        var source = ""

        /// The pictures it shows, in order.
        var sources: [String] { nodes.flatMap(DragHtml.sources) }
        /// Whether it shows a picture, so its RTFD differs from its RTF.
        var hasPicture: Bool { !sources.isEmpty }
        var isEmpty: Bool { nodes.isEmpty }
    }

    /// How the app looks as the drag begins, read on main: each colour role
    /// the text names as the app shows it now, and the platform's body size,
    /// which a `rem` is.
    struct Look {
        /// A role's channels (0–255) by its token, `-exact-label` or
        /// `CanvasText`; a role missing here leaves its declaration out.
        var roles: [String: [Double]] = [:]
        /// The size of a run that names none: the platform's body size at its
        /// default settings, 17 points on iOS and 13 on the Mac, as the painted
        /// hosts take CSS's 16 px. `UIFont.systemFontSize` is 14 points, which
        /// is not iOS's body.
        var body: CGFloat = SessionFacts.defaultRootFontSize

        /// The roles `html` names, resolved by `role` (`SystemColor.role`).
        static func of(_ html: String, dark: Bool, role: (String, Bool) -> [Double]?) -> Look {
            var look = Look()
            for token in roleTokens(html) where look.roles[token] == nil {
                let name = token.hasPrefix("-exact-") ? String(token.dropFirst(7)) : token
                if let channels = role(name, dark) { look.roles[token] = channels }
            }
            return look
        }
    }

    /// A picture's bound, and a drag's pictures' together (D19).
    static let pictureBytes = 32 << 20, dragBytes = 64 << 20

    /// CSS's system colours, which a canonical `style` writes as these.
    static let systemColours: Set<String> = [
        "AccentColor", "AccentColorText", "ActiveText", "ButtonBorder", "ButtonFace", "ButtonText", "Canvas",
        "CanvasText", "Field", "FieldText", "GrayText", "Highlight", "HighlightText", "LinkText", "Mark", "MarkText",
        "SelectedItem", "SelectedItemText", "VisitedText",
    ]

    /// The items' parts, one a file (D19, "Items"): a file's part is the
    /// top-level blocks after the previous file's picture through the block
    /// that holds its own, the first also what comes before and the last
    /// also what comes after; a block that holds several files' pictures goes
    /// to the last of them, and a file whose picture the text does not show
    /// carries none. With no files, or none shown, the first part carries it
    /// all.
    static func parts(_ html: String, files: [String]) -> [Part] {
        var parts = [Part](repeating: Part(), count: max(files.count, 1))
        var current = Part(), last: Int?
        for (node, source) in blocks(html) {
            current.nodes.append(node)
            current.source += source
            let shown = sources(node).compactMap { files.firstIndex(of: $0) }.filter { $0 > (last ?? -1) }
            if let at = shown.max() {
                parts[at] = current
                current = Part()
                last = at
            }
        }
        parts[last ?? 0].nodes += current.nodes
        parts[last ?? 0].source += current.source
        return parts
    }

    /// The canonical form's top-level blocks, each with its own text. The
    /// canonical form puts every run at the top in a `div`, quotes each
    /// attribute and escapes text as `escapeHtml` does
    /// (`exact_plan::canonical_html`), so this reads nothing else.
    static func blocks(_ html: String) -> [(Node, String)] {
        var out: [(Node, String)] = []
        var stack: [(String, [String: String], [Node])] = [("", [:], [])]
        var rest = Substring(html), start = rest.startIndex
        while !rest.isEmpty {
            if rest.first == "<", let close = rest.firstIndex(of: ">") {
                let tag = rest[rest.index(after: rest.startIndex)..<close]
                let at = rest.startIndex
                rest = rest[rest.index(after: close)...]
                if stack.count == 1 { start = at }
                if tag.hasPrefix("/") {
                    let (name, attrs, kids) = stack.removeLast()
                    stack[stack.count - 1].2.append(.element(name, attrs, kids))
                } else {
                    let name = String(tag.prefix { $0 != " " })
                    let element = (name, attributes(tag), [Node]())
                    if ["br", "img", "hr"].contains(name) {
                        stack[stack.count - 1].2.append(.element(element.0, element.1, []))
                    } else {
                        stack.append(element)
                        continue
                    }
                }
                if stack.count == 1, let node = stack[0].2.last {
                    out.append((node, String(html[start..<rest.startIndex])))
                }
                continue
            }
            let text = rest.prefix { $0 != "<" }
            rest = rest[text.endIndex...]
            stack[stack.count - 1].2.append(.text(unescaped(text)))
        }
        return out
    }

    /// A start tag's attributes, each `name="value"`.
    private static func attributes(_ tag: Substring) -> [String: String] {
        var out: [String: String] = [:]
        var rest = tag.drop { $0 != " " }
        while let eq = rest.range(of: "=\"") {
            let name = rest[..<eq.lowerBound].trimmingCharacters(in: .whitespaces)
            let value = rest[eq.upperBound...].prefix { $0 != "\"" }
            out[name] = unescaped(value)
            rest = rest[value.endIndex...].dropFirst()
        }
        return out
    }

    /// The pictures `node` shows, in order.
    static func sources(_ node: Node) -> [String] {
        switch node {
        case .text: []
        case .element("img", let attrs, _): attrs["src"].map { [$0] } ?? []
        case .element(_, _, let kids): kids.flatMap(sources)
        }
    }

    /// The part as HTML for a destination that reads it: each picture of
    /// `pictures` as a `data:` URI of the type its name gives, as RTFD's
    /// attachment takes it, since an Exact entry means nothing to a page and
    /// WebKit reads HTML ahead of RTFD; a picture that was not read (a Mac
    /// file's item's, whose file is the picture, or one past D19's bounds)
    /// left out; each role as the app shows it now and each `rem` in `px` at
    /// the platform's body size, as that page would read them otherwise as
    /// its own.
    static func html(_ part: Part, pictures: [String: Data] = [:], look: Look) -> String {
        var out = "", rest = Substring(part.source)
        while let open = rest.range(of: " style=\"") {
            out += rest[..<open.upperBound]
            let value = rest[open.upperBound...].prefix { $0 != "\"" }
            out += escaped(pageStyle(unescaped(value), look: look))
            rest = rest[value.endIndex...]
        }
        return (out + rest).replacing(try! Regex(#"<img [^>]*>"#, as: Substring.self)) { match in
            let tag = match.output
            guard let open = tag.range(of: " src=\""), let close = tag[open.upperBound...].firstIndex(of: "\"") else { return "" }
            let src = unescaped(tag[open.upperBound..<close])
            guard let bytes = pictures[src] else { return "" }
            let type = UTType(filenameExtension: (src as NSString).pathExtension)?.preferredMIMEType ?? "application/octet-stream"
            return tag[..<open.upperBound] + "data:\(type);base64,\(bytes.base64EncodedString())" + tag[close...]
        }
    }

    /// A canonical `style` as a page reads it: roles resolved, a role the
    /// app has no colour for leaving its declaration out, and `rem` as `px`.
    /// A canonical `style` splits at each `;`; a family's name holds none.
    static func pageStyle(_ style: String, look: Look) -> String {
        declarations(style).compactMap { name, value -> String? in
            if name == "font-family" { return "\(name): \(value);" }
            var words: [String] = []
            for word in value.split(separator: " ").map(String.init) {
                if isRole(word) {
                    guard let c = look.roles[word] else { return nil }
                    words.append(hex(c))
                } else if word.hasSuffix("rem"), let n = Double(word.dropLast(3)) {
                    words.append("\(number(n * look.body))px")
                } else {
                    words.append(word)
                }
            }
            return "\(name): \(words.joined(separator: " "));"
        }.joined(separator: " ")
    }

    /// A canonical `style`'s declarations, in order.
    static func declarations(_ style: String) -> [(String, String)] {
        style.split(separator: ";").compactMap { decl in
            let decl = decl.trimmingCharacters(in: .whitespaces)
            guard let colon = decl.range(of: ": ") else { return nil }
            return (String(decl[..<colon.lowerBound]), String(decl[colon.upperBound...]))
        }
    }

    static func isRole(_ word: String) -> Bool { word.hasPrefix("-exact-") || systemColours.contains(word) }

    /// The role tokens a canonical form's styles name.
    static func roleTokens(_ html: String) -> [String] {
        var out: [String] = [], rest = Substring(html)
        while let open = rest.range(of: " style=\"") {
            let value = rest[open.upperBound...].prefix { $0 != "\"" }
            for (name, decl) in declarations(unescaped(value)) where name != "font-family" {
                out += decl.split(separator: " ").map(String.init).filter(isRole)
            }
            rest = rest[value.endIndex...]
        }
        return out
    }

    /// The part's forms in order: RTFD when it shows a picture, then RTF and
    /// HTML (D19). Off the main thread: the pictures are read.
    static func forms(_ part: Part, pictures: [String: Data], look: Look) -> [(UTType, Data)] {
        let string = DragRich.attributed(part.nodes, pictures: pictures, look: look)
        let range = NSRange(location: 0, length: string.length)
        var out: [(UTType, Data)] = []
        if part.hasPicture, let rtfd = try? string.data(from: range, documentAttributes: [.documentType: NSAttributedString.DocumentType.rtfd]) {
            out.append((.flatRTFD, rtfd))
        }
        if let rtf = try? string.data(from: range, documentAttributes: [.documentType: NSAttributedString.DocumentType.rtf]) {
            out.append((.rtf, rtf))
        }
        out.append((.html, Data(html(part, pictures: pictures, look: look).utf8)))
        return out
    }

    /// The bytes of each picture of `entries` that `read` gives within the
    /// bounds, a picture past them journaled (`left`) and left out.
    static func pictures(_ entries: [String], read: (String) -> Data?, left: (String, String) -> Void) -> [String: Data] {
        var out: [String: Data] = [:], total = 0
        for entry in entries where out[entry] == nil {
            let type = UTType(filenameExtension: (entry as NSString).pathExtension)
            guard type?.conforms(to: .image) == true else {
                left(entry, "it is not a picture")
                continue
            }
            guard let bytes = read(entry) else { continue }
            if bytes.count > pictureBytes || total + bytes.count > dragBytes {
                left(entry, bytes.count > pictureBytes ? "it is larger than 32 MiB" : "the drag's pictures pass 64 MiB")
                continue
            }
            total += bytes.count
            out[entry] = bytes
        }
        return out
    }

    /// The bytes behind `fd`, at most `limit` and one more, so a caller sees
    /// a file past its bound. Off the main thread.
    static func read(_ fd: Int32, limit: Int = pictureBytes) -> Data? {
        var data = Data(), buffer = [UInt8](repeating: 0, count: 1 << 16)
        while data.count <= limit {
            let n = Darwin.read(fd, &buffer, buffer.count)
            if n < 0 { return nil }
            if n == 0 { break }
            data.append(buffer, count: n)
        }
        return data
    }

    /// Channels (0–255) as `#rrggbbaa`.
    static func hex(_ c: [Double]) -> String {
        "#" + c.prefix(4).map { String(format: "%02x", Int(max(0, min(255, $0.rounded())))) }.joined()
    }

    /// A number in its shortest spelling to three places.
    static func number(_ n: Double) -> String {
        var s = String(format: "%.3f", n)
        while s.hasSuffix("0") { s.removeLast() }
        if s.hasSuffix(".") { s.removeLast() }
        return s == "-0" ? "0" : s
    }

    static func escaped(_ text: String) -> String {
        text.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;").replacingOccurrences(of: "\"", with: "&quot;")
            .replacingOccurrences(of: "'", with: "&#39;")
    }

    static func unescaped(_ text: Substring) -> String {
        var out = String(text)
        for (entity, c) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")] {
            out = out.replacingOccurrences(of: entity, with: c)
        }
        return out
    }
}
#endif
