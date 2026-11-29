// What a Mac drag carries (LLP 1094.000 D5, D14, D19): the node's admitted
// `dataTransferFiles` with their `dataTransferNames`, `dataTransferUrl`,
// `dataTransferText` and `dataTransferHtml`, read when the drag begins. Each file is a promise
// (`NSFilePromiseProvider`), written where a destination asks under the name
// it is offered under, `url` and `text` further types of the first file's
// item after its promise, and `NodeItem.type` last on each file's item,
// naming the file's type; with no file one pasteboard item carries both. A
// file's item also carries its part of the formatted text as RTF and HTML,
// and the item of a drag with no file all of it, RTFD with its pictures first. Each item's image is the
// node as drawn when AppKit asks for it.
#if os(macOS)
import AppKit
import ExactCore
import ExactKit
import UniformTypeIdentifiers

enum DragItemsMac {
    /// Each `app:/` file is opened when a destination asks, through `open`.
    static func items(of node: NodeView, in session: ExactSession?, open: @escaping DragFiles.Opener = DragFiles.open) -> [NSDraggingItem] {
        let files = DragFiles.files(of: node)
        let url = node.props["dataTransferUrl"].flatMap { $0.isEmpty ? nil : $0 }
        let text = node.props["dataTransferText"].flatMap { $0.isEmpty ? nil : $0 }
        let journal = DragFiles.Journal(session: session)
        // The roles the text names, as the app shows them now, in the node's appearance
        let dark = node.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        let formatted = node.props["dataTransferHtml"].flatMap { html in
            html.isEmpty ? nil : Formatted(DragHtml.parts(html, files: files.map(\.entry)), look: .of(html, dark: dark, role: SystemColor.role),
                                           pictured: files.isEmpty, resolver: session?.app.resolver, journal: journal, open: open)
        }
        var writers: [NSPasteboardWriting] = files.enumerated().map { at, file in
            let (entry, name) = file
            let type = UTType(filenameExtension: (entry as NSString).pathExtension) ?? .data
            let writer = PromiseWriter(entry: entry, name: name, resolver: session?.app.resolver, journal: journal)
            writer.open = open
            let promise = FormsPromiseProvider(fileType: type.identifier, delegate: writer)
            // The provider's delegate is weak: its `userInfo` holds the writer
            // as long as AppKit holds the provider.
            promise.userInfo = writer
            promise.formatted = formatted.flatMap { $0.parts[at].isEmpty ? nil : ($0, at) }
            promise.forms.append((NSPasteboard.PasteboardType(NodeItem.type), Data(type.identifier.utf8)))
            return promise
        }
        let words = [(url, NSPasteboard.PasteboardType.URL), (text, .string)].compactMap { word, type in word.map { ($0, type) } }
        if let first = writers.first as? FormsPromiseProvider {
            first.forms.insert(contentsOf: words.map { ($0.1, $0.0) }, at: 0)
        }
        if writers.isEmpty, !words.isEmpty {
            if let formatted, !formatted.parts[0].isEmpty {
                writers = [FormattedItem((formatted, 0), words: words.map { ($0.1, $0.0) })]
            } else {
                let item = NSPasteboardItem()
                words.forEach { item.setString($0.0, forType: $0.1) }
                writers = [item]
            }
        }
        return writers.map { writer in
            let item = NSDraggingItem(pasteboardWriter: writer)
            item.draggingFrame = node.bounds
            // Draw each item's image only when AppKit asks for it, which its header
            // promises only "if necessary": making the items draws nothing
            item.imageComponentsProvider = { [weak node] in
                guard let node, let image = picture(of: node) else { return [] }
                let component = NSDraggingImageComponent(key: .icon)
                component.contents = image
                component.frame = NSRect(origin: .zero, size: node.bounds.size)
                return [component]
            }
            return item
        }
    }

    /// The node as drawn, the drag's image, as `share`'s picture of a node
    /// draws it.
    static func picture(of view: NSView) -> NSImage? {
        guard view.bounds.width > 0, view.bounds.height > 0, let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return nil }
        view.cacheDisplay(in: view.bounds, to: rep)
        let image = NSImage(size: view.bounds.size)
        image.addRepresentation(rep)
        return image
    }

    /// Writes one promised file where a destination asks (`DragFiles.place`),
    /// on the drags' copy queue (`DragFiles.copies`) rather than the main
    /// queue, the provider's default, since a file has no size bound: a
    /// shipped one from the resolver found when the drag began (a delivered
    /// update's removes its files when released), an `app:/` one opened when
    /// the destination asks for it (`open`).
    final class PromiseWriter: NSObject, NSFilePromiseProviderDelegate {
        let entry: String, name: String
        let resolver: AssetResolver?
        let journal: DragFiles.Journal
        var open: DragFiles.Opener = DragFiles.open
        /// Each write's progress once it is published; a test's stand-in.
        var published: (Progress) -> Void = { _ in }

        init(entry: String, name: String, resolver: AssetResolver?, journal: DragFiles.Journal) {
            self.entry = entry; self.name = name; self.resolver = resolver; self.journal = journal
        }

        func filePromiseProvider(_ filePromiseProvider: NSFilePromiseProvider, fileNameForType fileType: String) -> String { name }

        func operationQueue(for filePromiseProvider: NSFilePromiseProvider) -> OperationQueue { DragFiles.copies }

        func filePromiseProvider(_ filePromiseProvider: NSFilePromiseProvider, writePromiseTo url: URL, completionHandler: @escaping (Error?) -> Void) {
            do {
                try write(to: url)
                completionHandler(nil)
            } catch where DragFiles.isCancel(error) {
                completionHandler(DragFiles.cancelled(entry, journal))
            } catch {
                completionHandler(journal.failed(entry, error.localizedDescription))
            }
        }

        /// The file at `url`, its source descriptor closed before this returns,
        /// its copy published as a file progress for `url` (Foundation's
        /// `publish()`), from before the source is opened until the write
        /// ends; a subscriber's cancel stops it (LLP 1094.000 D17).
        func write(to url: URL) throws {
            let progress = Progress(totalUnitCount: -1)
            progress.kind = .file
            progress.fileOperationKind = .copying
            progress.fileURL = url
            progress.publish()
            defer { progress.unpublish() }
            published(progress)
            if progress.isCancelled { throw POSIXError(.ECANCELED) }
            let fd: Int32
            if entry.hasPrefix("app:/") {
                fd = try open(entry, journal).get()
            } else {
                guard let file = DragFiles.shipped(entry, in: resolver) else { throw DragFiles.failure("the app does not ship it") }
                fd = Darwin.open(file.path, O_RDONLY | O_CLOEXEC)
                guard fd >= 0 else { throw DragFiles.posix() }
            }
            defer { Darwin.close(fd) }
            try DragFiles.place(fd, at: url, progress: progress)
        }
    }
}

/// A file's promise that also writes further forms of its item, after the
/// promise's own types, which AppKit reads it as a promise by: its part of
/// the formatted text as RTF and HTML (LLP 1094.000 D19), then the node's
/// link and text and `NodeItem.type`, as `PromiseFileProvider.swift` in
/// Apple's table view file promise sample adds its types (LLP 1094.000 D5).
/// The formatted forms are written as the drag begins, since AppKit asks a
/// file promise for no type it promises (measured on macOS 27.2), and so
/// carry no picture: the pictures are the items' files.
final class FormsPromiseProvider: NSFilePromiseProvider {
    var forms: [(NSPasteboard.PasteboardType, Any)] = []
    var formatted: (Formatted, Int)?

    override func writableTypes(for pasteboard: NSPasteboard) -> [NSPasteboard.PasteboardType] {
        super.writableTypes(for: pasteboard) + (formatted.map { $0.0.types($0.1) } ?? []) + forms.map(\.0)
    }

    override func writingOptions(forType type: NSPasteboard.PasteboardType, pasteboard: NSPasteboard) -> NSPasteboard.WritingOptions {
        if let (text, at) = formatted, text.types(at).contains(type) { return [] }
        return super.writingOptions(forType: type, pasteboard: pasteboard)
    }

    override func pasteboardPropertyList(forType type: NSPasteboard.PasteboardType) -> Any? {
        if let (text, at) = formatted, let form = text.form(type, at) { return form }
        return forms.first { $0.0 == type }?.1 ?? super.pasteboardPropertyList(forType: type)
    }
}

/// The one item of a drag with no file: its formatted text first, promised,
/// then its link and text (LLP 1094.000 D5, D19).
final class FormattedItem: NSObject, NSPasteboardWriting {
    let formatted: (Formatted, Int)?
    let words: [(NSPasteboard.PasteboardType, String)]

    init(_ formatted: (Formatted, Int)?, words: [(NSPasteboard.PasteboardType, String)]) {
        self.formatted = formatted
        self.words = words
    }

    func writableTypes(for pasteboard: NSPasteboard) -> [NSPasteboard.PasteboardType] {
        (formatted.map { $0.0.types($0.1) } ?? []) + words.map(\.0)
    }

    func writingOptions(forType type: NSPasteboard.PasteboardType, pasteboard: NSPasteboard) -> NSPasteboard.WritingOptions {
        formatted.map { $0.0.types($0.1).contains(type) } == true ? .promised : []
    }

    func pasteboardPropertyList(forType type: NSPasteboard.PasteboardType) -> Any? {
        if let (text, at) = formatted, let form = text.form(type, at) { return form }
        return words.first { $0.0 == type }?.1
    }
}

/// A Mac drag's formatted text (LLP 1094.000 D19): its parts, one an item,
/// and, for the one item of a drag with no file (`pictured`), its pictures.
/// AppKit asks for that item's promised forms on the main thread, so as the
/// drag begins, there, it opens the descriptors of at most 32 `app:/`
/// pictures (`shareOpen`, which reads no bytes) and then reads the pictures
/// on the copy queue; a request for a form waits for those reads, which need
/// nothing of the main thread. The bytes are the writer's, and go when AppKit
/// releases it, at the app's next drag or its exit (D5). A file's item
/// carries no picture, so its forms wait for nothing.
final class Formatted {
    let parts: [DragHtml.Part]
    let look: DragHtml.Look
    let pictured: Bool
    private var pictures: [String: Data] = [:]
    private var made: [Int: [(UTType, Data)]] = [:]
    private let read = DispatchGroup()
    private let lock = NSLock()

    init(_ parts: [DragHtml.Part], look: DragHtml.Look, pictured: Bool, resolver: AssetResolver?, journal: DragFiles.Journal, open: DragFiles.Opener) {
        self.parts = parts
        self.look = look
        self.pictured = pictured
        guard pictured else { return }
        var entries: [String] = []
        for entry in parts.flatMap(\.sources) where !entries.contains(entry) { entries.append(entry) }
        var opened: [String: Int32] = [:]
        for entry in entries.filter({ $0.hasPrefix("app:/") }) {
            if opened.count == 32 {
                journal.leftOut(entry, "a drag opens at most 32 app:/ pictures")
            } else if case .success(let fd) = open(entry, journal) {
                opened[entry] = fd
            }
        }
        read.enter()
        DragFiles.copies.addOperation { [self, opened] in
            var unread = opened
            let bytes = DragHtml.pictures(entries, read: { entry in
                if entry.hasPrefix("app:/") {
                    guard let fd = unread.removeValue(forKey: entry) else { return nil }
                    defer { Darwin.close(fd) }
                    return DragHtml.read(fd)
                }
                guard let url = DragFiles.shipped(entry, in: resolver) else { return nil }
                return try? Data(contentsOf: url, options: .alwaysMapped).prefix(DragHtml.pictureBytes + 1)
            }, left: journal.leftOut)
            unread.values.forEach { Darwin.close($0) }
            lock.lock()
            pictures = bytes
            lock.unlock()
            read.leave()
        }
    }

    /// Part `at`'s forms' pasteboard types, in order: RTFD only where the
    /// pictures are read.
    func types(_ at: Int) -> [NSPasteboard.PasteboardType] {
        ((pictured && parts[at].hasPicture ? [UTType.flatRTFD] : []) + [.rtf, .html]).map { NSPasteboard.PasteboardType($0.identifier) }
    }

    /// Part `at`'s form of `type`, once the pictures are read; nil for a type
    /// that is none of its forms.
    func form(_ type: NSPasteboard.PasteboardType, _ at: Int) -> Data? {
        guard types(at).contains(type) else { return nil }
        if pictured { read.wait() }
        lock.lock()
        defer { lock.unlock() }
        let forms = made[at] ?? DragHtml.forms(parts[at], pictures: pictures, look: look)
        made[at] = forms
        return forms.first { NSPasteboard.PasteboardType($0.0.identifier) == type }?.1
    }
}
#endif
