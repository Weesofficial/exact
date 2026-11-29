// What a lift carries (LLP 1094.000 D3, D4, D14, D19): the node's admitted
// `dataTransferFiles` with their `dataTransferNames`, `dataTransferUrl`,
// `dataTransferText` and `dataTransferHtml`, read when the lift begins. No file is read or opened then: each file's load handler
// reads its own when a destination asks.
#if os(iOS)
import ExactCore
import ExactKit
import UIKit
import UniformTypeIdentifiers

enum DragItems {
    /// The node an item was lifted from, which a cancelled drag returns to
    /// while the view is still that node's: the same id and incarnation, since
    /// the node pool lends a view to the next node.
    final class Lifted {
        let id: UInt32, incarnation: UInt64
        weak var view: NodeView?
        init(_ view: NodeView) { id = view.id; incarnation = view.incarnation; self.view = view }
    }

    /// What `node` carries, named as a person would know it: its text, else
    /// its first file's name, else its URL; nil when it carries nothing, as
    /// `items` reads it, which UIKit lifts nothing without.
    static func name(of node: NodeView) -> String? {
        if let text = node.props["dataTransferText"], !text.isEmpty { return text }
        if let first = DragFiles.files(of: node).first { return first.name }
        return url(of: node)?.absoluteString
    }

    /// One item per file, its type read from its own extension and its
    /// suggested name the one it is offered under, and `NodeItem.type` last.
    /// The node's `url` and then `text` are further forms of the first file's
    /// item, or the one item when it carries no file, since a provider lists
    /// its higher-fidelity types first (Document: `NSItemProvider.h`). A first
    /// file that is itself text stays alone, and they are an item of their
    /// own, so a destination that reads text takes the file or the caption
    /// by item, never one for the other (LLP 1094.000 D4).
    /// An empty `url` or `text` is none, as `tree` reads it, and so is a
    /// `url` Foundation cannot read (`URL(string:)`), which the sources
    /// journal as it arrives.
    /// Each `app:/` file is opened when a destination asks, through `open`.
    /// The formatted text's part of each item (D19) follows its file, and
    /// `NodeItem.type`'s data names the file's type, so an Exact drop reads
    /// the file among them.
    static func items(of node: NodeView, in session: ExactSession?, open: @escaping DragFiles.Opener = DragFiles.open) -> [UIDragItem] {
        let files = DragFiles.files(of: node)
        let url = url(of: node)
        let text = node.props["dataTransferText"].flatMap { $0.isEmpty ? nil : $0 }
        let journal = DragFiles.Journal(session: session)
        let scratch = Scratch()
        let html = node.props["dataTransferHtml"].flatMap { $0.isEmpty ? nil : $0 }
        let parts = html.map { DragHtml.parts($0, files: files.map(\.entry)) }
        // The roles the text names, as the app shows them now, in the node's appearance
        let look = html.map { DragHtml.Look.of($0, dark: node.traitCollection.userInterfaceStyle == .dark, role: SystemColor.role) } ?? DragHtml.Look()
        let formatted = { (provider: NSItemProvider, at: Int) in
            if let part = parts?[at], !part.isEmpty { formats(part, look: look, on: provider, session?.app.resolver, journal, open: open) }
        }
        let type = { (entry: String) in UTType(filenameExtension: (entry as NSString).pathExtension) ?? .data }
        var providers = files.enumerated().map { at, file in
            let (entry, name) = file
            let provider = NSItemProvider()
            provider.suggestedName = name
            provider.registerFileRepresentation(forTypeIdentifier: type(entry).identifier, fileOptions: [], visibility: .all,
                                                loadHandler: entry.hasPrefix("app:/") ? appFile(entry, name, scratch, journal, open: open) : shipped(entry, session?.app.resolver, journal))
            // The file first: WebKit loads an item's first type of public.content as its file, which flat RTFD ahead of it was
            formatted(provider, at)
            return provider
        }
        let words = ([url.map { $0 as NSURL }, text.map { $0 as NSString }] as [NSItemProviderWriting?]).compactMap { $0 }
        // The lead is the first file's item unless that file is itself text, by its own type
        let lead = files.first.map { type($0.entry).conforms(to: .text) } == false ? providers.first : nil
        if lead == nil, !words.isEmpty {
            providers.append(NSItemProvider())
            if files.isEmpty { formatted(providers[0], 0) }
        }
        words.forEach { (lead ?? providers.last)?.registerObject($0, visibility: .all) }
        for (provider, file) in zip(providers, files) {
            let named = Data(type(file.entry).identifier.utf8)
            provider.registerDataRepresentation(forTypeIdentifier: NodeItem.type, visibility: .all) { done in done(named, nil); return nil }
        }
        let lifted = Lifted(node)
        return providers.map { provider in
            let item = UIDragItem(itemProvider: provider)
            item.localObject = lifted
            return item
        }
    }

    private static func url(of node: NodeView) -> URL? { node.props["dataTransferUrl"].flatMap { $0.isEmpty ? nil : URL(string: $0) } }

    /// A part of the formatted text as forms of its provider (D19), after a
    /// file's item's file: RTFD when it shows a picture, then RTF and HTML,
    /// made once, when a destination first asks for one, on the copy queue,
    /// which reads its pictures: a shipped one through the resolver found
    /// at the lift, an `app:/` one through `open`.
    static func formats(_ part: DragHtml.Part, look: DragHtml.Look, on provider: NSItemProvider, _ resolver: AssetResolver?, _ journal: DragFiles.Journal, open: @escaping DragFiles.Opener) {
        let made = Made {
            let pictures = DragHtml.pictures(part.sources, read: { entry in
                if entry.hasPrefix("app:/") {
                    guard case .success(let fd) = open(entry, journal) else { return nil }
                    defer { Darwin.close(fd) }
                    return DragHtml.read(fd)
                }
                guard let url = DragFiles.shipped(entry, in: resolver) else { return nil }
                return try? Data(contentsOf: url, options: .alwaysMapped).prefix(DragHtml.pictureBytes + 1)
            }, left: journal.leftOut)
            return DragHtml.forms(part, pictures: pictures, look: look)
        }
        let types: [UTType] = (part.hasPicture ? [.flatRTFD] : []) + [.rtf, .html]
        for type in types {
            provider.registerDataRepresentation(forTypeIdentifier: type.identifier, visibility: .all) { done in
                DragFiles.copies.addOperation { done(made.forms().first { $0.0 == type }?.1, nil) }
                return nil
            }
        }
    }

    /// A part's forms, made once by whichever request comes first.
    final class Made {
        private let make: () -> [(UTType, Data)]
        private var made: [(UTType, Data)]?
        private let lock = NSLock()
        init(_ make: @escaping () -> [(UTType, Data)]) { self.make = make }
        func forms() -> [(UTType, Data)] {
            lock.lock()
            defer { lock.unlock() }
            if let made { return made }
            let forms = make()
            made = forms
            return forms
        }
    }

    typealias Load = (@escaping (URL?, Bool, Error?) -> Void) -> Progress?

    /// A shipped file, through the generation's resolver as found at the
    /// lift, which the handler holds: a delivered update's resolver removes
    /// its files when it is released (`AssetResolver.deinit`). The system
    /// copies the file before the handler's completion returns (Document:
    /// `NSItemProvider.h`), so its URL needs no copy of Exact's.
    static func shipped(_ entry: String, _ resolver: AssetResolver?, _ journal: DragFiles.Journal) -> Load {
        { completion in
            if let url = DragFiles.shipped(entry, in: resolver) {
                completion(url, false, nil)
            } else {
                completion(nil, false, journal.failed(entry, "the app does not ship it"))
            }
            return nil
        }
    }

    /// An `app:/` file, opened when a destination asks (`open`) and placed
    /// on the drags' copy queue (`DragFiles.copies`) in a folder of its own
    /// in `scratch` (`DragFiles.place`) under the name it is offered under,
    /// the descriptor closed before the file is answered. A copy that fails
    /// takes its folder with it. The progress returned counts the copy, which
    /// the system hands the destination, and its cancel stops the copy (LLP
    /// 1094.000 D17).
    static func appFile(_ entry: String, _ name: String, _ scratch: Scratch, _ journal: DragFiles.Journal, open: @escaping DragFiles.Opener = DragFiles.open) -> Load {
        { completion in
            let progress = Progress(totalUnitCount: -1)
            DragFiles.copies.addOperation {
                let folder = scratch.directory.appendingPathComponent(UUID().uuidString, isDirectory: true)
                let url = folder.appendingPathComponent(name)
                do {
                    if progress.isCancelled { throw POSIXError(.ECANCELED) }
                    let fd = try open(entry, journal).get()
                    let placed = Result {
                        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                        try DragFiles.place(fd, at: url, progress: progress)
                    }
                    Darwin.close(fd)
                    try placed.get()
                    completion(url, false, nil)
                } catch {
                    try? FileManager.default.removeItem(at: folder)
                    completion(nil, false, DragFiles.isCancel(error) ? DragFiles.cancelled(entry, journal) : journal.failed(entry, error.localizedDescription))
                }
            }
            return progress
        }
    }

    /// The directory a lift's `app:/` files are placed in for the system to
    /// copy, removed once every provider that may load into it is released.
    final class Scratch {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("exact-drag-\(UUID().uuidString)", isDirectory: true)
        deinit { try? FileManager.default.removeItem(at: directory) }
    }
}
#endif
