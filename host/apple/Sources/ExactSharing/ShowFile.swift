// `showFile(path, title=)` (LLP 1069.012): Apple Quick Look preview over a
// scratch copy read through the confined `exact_share_file` path (`fs.read`
// admitted, no symlink escape, read-only copy so iOS Quick Look Markup cannot
// mutate `app:/` files).
//
// - iOS: `QLPreviewController` presented modally (`QuickLook` public API).
// - macOS: `QLPreviewView` inside an owned `NSWindow` (`QuickLookUI` public API),
//   preserving multi-session `ExactKit` isolation and deterministic title and
//   scratch-directory cleanup.
// - tvOS: refused `unavailable` (no Quick Look).
import CExact
import ExactKit
import Foundation
#if os(iOS)
import QuickLook
import UIKit
#elseif os(macOS)
import AppKit
import QuickLookUI
#endif

extension ExactSession {
    func showFile(_ args: [Any], source: UInt32?) {
        var request: [String: Any] = ["command": "showFile", "agent": PageFacts.substituted]
        if PageFacts.substituted && !ExactEnv.agentPaints { request["present"] = true }
        #if os(tvOS)
        request["available"] = false
        #endif
        if let path = args.first as? String { request["path"] = path }
        if args.count > 1, let title = args[1] as? String { request["title"] = title }
        if let source { request["source"] = source }
        let ruling = runtime.command(request)
        guard ruling["present"] as? Bool == true else { return }
        guard let path = ruling["path"] as? String else { return }
        let title = (ruling["title"] as? String) ?? (path as NSString).lastPathComponent
        let issued = SessionLease(self)
        let ticket = (ruling["ticket"] as? NSNumber)?.uint64Value
        let sessionID = ObjectIdentifier(self)
        let generation = issued.generation
        let previewID = UUID()

        var finished = false
        var scratchDir: URL?
        let cleanup = {
            if let dir = scratchDir {
                scratchDir = nil
                try? FileManager.default.removeItem(at: dir)
            }
        }
        let finish: (String) -> Void = { [weak self] line in
            guard !finished else { return }
            finished = true
            cleanup()
            ShowFilePreview.active.removeValue(forKey: previewID)
            let heldRemoved = ticket.flatMap {
                ShowFilePreview.held.removeValue(forKey: ShareSheet.Key(sessionID, generation: generation, ticket: $0))
            } != nil
            guard let self else { return }
            guard let ticket else {
                if issued.session === self { self.log(line) }
                return
            }
            guard heldRemoved, issued.session === self else { return }
            _ = self.runtime.ask(exact_answer_ticket, ShowFilePreview.answer(to: line, ticket: ticket))
        }

        // Register `held` before any failure can fire `finish` so `exact_answer_ticket`
        // answers a refused hold cleanly.
        if let ticket {
            ShowFilePreview.held[ShareSheet.Key(sessionID, generation: generation, ticket: ticket)] = previewID
        }

        // Copy through the runner's confined `fs.read` door into a unique scratch
        // folder so Quick Look Markup cannot mutate `app:/` files and cleanup is
        // isolated to this presentation.
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("exact-preview-\(previewID.uuidString)", isDirectory: true)
        scratchDir = dir
        let scratchURL: URL
        do {
            let name = (path as NSString).lastPathComponent
            scratchURL = try ShareSheet.scratchFile(dir, 0, name.isEmpty ? "file" : name)
            let ask = try JSONSerialization.data(withJSONObject: ["op": "shareFile", "path": path, "to": scratchURL.path])
            let reply = (try? JSONSerialization.jsonObject(with: Data(runtime.ask(exact_share_file, String(decoding: ask, as: UTF8.self)).utf8))) as? [String: Any]
            guard reply?["file"] is String else {
                finish("showFile: refused: \(reply?["error"] as? String ?? "\(path) could not be read")")
                return
            }
        } catch {
            finish("showFile: refused: \(error.localizedDescription)")
            return
        }

        let (view, _) = presenter.presentationAnchor(source)
        guard let handle = ShowFilePreview.present(url: scratchURL, title: title, from: view, onClose: { finish("showFile: closed") }) else {
            finish("showFile: refused: no window to present from")
            return
        }
        ShowFilePreview.active[previewID] = ShowFilePreview.Entry(
            session: sessionID,
            generation: generation,
            controller: handle.object,
            close: {
                handle.close()
                finish("showFile: closed")
            }
        )
    }
}

private extension ShareSheet.Key {
    init(_ sessionID: ObjectIdentifier, generation: Int, ticket: UInt64) {
        self.session = sessionID
        self.generation = generation
        self.ticket = ticket
    }
}

enum ShowFilePreview {
    struct Entry {
        let session: ObjectIdentifier
        let generation: Int
        let controller: AnyObject
        let close: () -> Void
    }

    struct Handle {
        let object: AnyObject
        let close: () -> Void
    }

    nonisolated(unsafe) static var active: [UUID: Entry] = [:]
    nonisolated(unsafe) static var held: [ShareSheet.Key: UUID] = [:]

    static func answer(to line: String, ticket: UInt64) -> String {
        var payload: [String: Any] = [
            "op": "tap",
            "ticket": ticket,
            "choice": line == "showFile: closed" ? "closed" : "cancel",
        ]
        let prefix = "showFile: refused: "
        if line.hasPrefix(prefix) {
            payload["refused"] = String(line.dropFirst(prefix.count))
        }
        return String(decoding: try! JSONSerialization.data(withJSONObject: payload), as: UTF8.self)
    }

    static func sessionDestroyed(_ session: ExactSession) {
        let id = ObjectIdentifier(session)
        let matching = active.filter { $0.value.session == id }.map { $0.key }
        for key in matching {
            active[key]?.close()
        }
    }

    #if EXACT_AGENT
    static func answered(_ reply: [String: Any], in session: ExactSession) {
        guard reply["capability"] as? String == "showFile",
              let ticket = (reply["ticket"] as? NSNumber)?.uint64Value,
              let previewID = held.removeValue(forKey: ShareSheet.Key(ObjectIdentifier(session), generation: session.generation, ticket: ticket)),
              let entry = active.removeValue(forKey: previewID)
        else { return }
        entry.close()
    }

    #if os(iOS)
    static func agentBack(in session: ExactSession) -> Bool {
        let id = ObjectIdentifier(session), generation = session.generation
        guard let key = held.keys.filter({ $0.session == id && $0.generation == generation }).max(by: { $0.ticket < $1.ticket }),
              let previewID = held[key],
              let entry = active[previewID]
        else { return false }
        entry.close()
        return true
    }

    static func arriving(in session: ExactSession) -> Bool {
        let id = ObjectIdentifier(session), generation = session.generation
        return active.values.contains { entry in
            guard entry.session == id, entry.generation == generation,
                  let vc = entry.controller as? UIViewController else { return false }
            return vc.presentingViewController == nil || vc.isBeingPresented
        }
    }
    #endif
    #endif

    static func present(url: URL, title: String, from view: PresentationAnchorView?, onClose: @escaping () -> Void) -> Handle? {
        #if os(iOS)
        guard let view, let presenter = ViewPresentation.presenter(for: view) else { return nil }
        let coordinator = IOSQuickLookCoordinator(item: QuickLookItem(url: url, title: title), onClose: onClose)
        let controller = QLPreviewController()
        controller.dataSource = coordinator
        controller.delegate = coordinator
        objc_setAssociatedObject(controller, &IOSQuickLookCoordinator.key, coordinator, .OBJC_ASSOCIATION_RETAIN)
        presenter.present(controller, animated: !ExactEnv.agentFreezes)
        return Handle(object: controller, close: { [weak controller] in
            controller?.dismiss(animated: !ExactEnv.agentFreezes)
        })
        #elseif os(macOS)
        let frame = NSRect(x: 0, y: 0, width: 720, height: 540)
        let window = NSWindow(
            contentRect: frame,
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.title = title
        guard let previewView = QLPreviewView(frame: frame, style: .normal) else { return nil }
        previewView.autoresizingMask = [.width, .height]
        previewView.autostarts = true
        let item = QuickLookItem(url: url, title: title)
        previewView.previewItem = item
        window.contentView = previewView
        let delegate = MacQuickLookDelegate(previewView: previewView, item: item, onClose: onClose)
        window.delegate = delegate
        objc_setAssociatedObject(window, &MacQuickLookDelegate.key, delegate, .OBJC_ASSOCIATION_RETAIN)
        if let parentFrame = view?.window?.frame {
            let origin = NSPoint(
                x: parentFrame.midX - frame.width / 2,
                y: parentFrame.midY - frame.height / 2
            )
            window.setFrameOrigin(origin)
        } else {
            window.center()
        }
        window.makeKeyAndOrderFront(nil)
        return Handle(object: window, close: { [weak window] in
            window?.close()
        })
        #else
        _ = (url, title, view, onClose)
        return nil
        #endif
    }
}

#if os(iOS) || os(macOS)
private final class QuickLookItem: NSObject, QLPreviewItem {
    let previewItemURL: URL?
    let previewItemTitle: String?
    init(url: URL, title: String) {
        self.previewItemURL = url
        self.previewItemTitle = title
    }
}
#endif

#if os(iOS)
private final class IOSQuickLookCoordinator: NSObject, QLPreviewControllerDataSource, QLPreviewControllerDelegate {
    nonisolated(unsafe) static var key = 0
    let item: QuickLookItem
    let onClose: () -> Void
    init(item: QuickLookItem, onClose: @escaping () -> Void) {
        self.item = item
        self.onClose = onClose
    }
    func numberOfPreviewItems(in _: QLPreviewController) -> Int { 1 }
    func previewController(_: QLPreviewController, previewItemAt _: Int) -> any QLPreviewItem { item }
    func previewControllerDidDismiss(_: QLPreviewController) { onClose() }
}
#elseif os(macOS)
private final class MacQuickLookDelegate: NSObject, NSWindowDelegate {
    nonisolated(unsafe) static var key = 0
    let previewView: QLPreviewView
    let item: QuickLookItem
    let onClose: () -> Void
    init(previewView: QLPreviewView, item: QuickLookItem, onClose: @escaping () -> Void) {
        self.previewView = previewView
        self.item = item
        self.onClose = onClose
    }
    func windowWillClose(_: Notification) {
        previewView.close()
        onClose()
    }
}
#endif
