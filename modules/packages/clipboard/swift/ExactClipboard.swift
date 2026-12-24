// Native Apple (iOS/macOS) session adapter for `@exact/clipboard`
// (LLP 1172.008 E2/E3/E7/E12, LLP 1172.008.000 §3.7, LLP 1209.003 D1).
// Conforms to the generated `ExactClipboardCoreSlice`. HTML and PNG/APNG go through the one
// shared Rust sanitizer over its C ABI (`include/exact_clipboard.h`); this file sanitizes
// nothing itself. Operations run off the main actor (affinity `pool`) and hop to it only to
// touch the pasteboard. Session-scoped, with zero process-wide mutable state (P12).

import ExactClipboardFFI
import ExactModules
import Foundation
import UniformTypeIdentifiers
import os

#if canImport(UIKit)
  import UIKit
#endif
#if canImport(AppKit)
  import AppKit
#endif

/// Runs one shared Rust sanitizer over `input`, answering its bytes or its wire code.
func exactClipboardSanitize(
  _ input: [UInt8],
  with sanitize: (UnsafePointer<UInt8>?, Int, UnsafeMutablePointer<ExactClipboardBuffer>?) ->
    Int32
) -> Result<[UInt8], ExactClipboardRefusal> {
  var buffer = ExactClipboardBuffer(ptr: nil, len: 0)
  let status = input.withUnsafeBufferPointer { raw in
    sanitize(raw.baseAddress, raw.count, &buffer)
  }
  defer { exact_clipboard_buffer_free(&buffer) }
  guard status == 0 else {
    return .failure(
      ExactClipboardRefusal(code: String(cString: exact_clipboard_status_code(status))))
  }
  guard let ptr = buffer.ptr else {
    return .success([])
  }
  return .success(Array(UnsafeBufferPointer(start: ptr, count: buffer.len)))
}

func exactClipboardPlainText(sanitizedHtml html: [UInt8]) throws -> String {
  switch exactClipboardSanitize(html, with: exact_clipboard_plain_text) {
  case .success(let bytes):
    return String(decoding: bytes, as: UTF8.self)
  case .failure(let refusal):
    throw ModuleCallError.custom(code: "SANITIZE_FAILED", message: refusal.code)
  }
}

/// A sanitizer refusal, named by the wire code the Rust sanitizer gives it.
struct ExactClipboardRefusal: Error, Sendable, Equatable {
  let code: String
}

/// Session-scoped Apple pasteboard adapter for `@exact/clipboard`.
/// Refuses calls after `destroy(sessionId:)` and unlinks every session temp spill file.
public final class ExactClipboardSession: ExactClipboardCoreSlice {
  public let packageId: String = "@exact/clipboard"
  public let sliceName: String = "core"
  public static let maxClipboardBytes: Int = 64 * 1024 * 1024

  private struct State: Sendable {
    var destroyed: Bool = false
    var tempFiles: [URL: UInt64] = [:]
  }

  private let lock: OSAllocatedUnfairLock<State>
  private let sessionId: UInt64?
  /// The named pasteboard the session reads and writes instead of the general one, if any.
  private let pasteboardName: String?

  private let canWriteText: @MainActor @Sendable () -> Bool

  public init(
    sessionId: UInt64? = nil, pasteboardName: String? = nil,
    canWriteText: @escaping @MainActor @Sendable () -> Bool = { true }
  ) {
    self.canWriteText = canWriteText
    self.lock = OSAllocatedUnfairLock(initialState: State())
    self.sessionId = sessionId
    self.pasteboardName = pasteboardName
  }

  deinit {
    let urls = lock.withLock { state -> [URL] in
      state.destroyed = true
      let all = Array(state.tempFiles.keys)
      state.tempFiles.removeAll()
      return all
    }
    for url in urls {
      try? FileManager.default.removeItem(at: url)
    }
  }

  public func readText(context: CallContext, args _: ExactClipboard_ReadTextArgs) async throws
    -> ClipboardText
  {
    try admit("readText", context, needsActivation: true)
    #if os(tvOS)
      throw Self.noPasteboard
    #elseif canImport(UIKit)
      let name = pasteboardName
      let text = try await MainActor.run { try Self.board(name).string }
    #elseif canImport(AppKit)
      let name = pasteboardName
      let text = await MainActor.run { Self.board(name).string(forType: .string) }
    #else
      let text: String? = nil
    #endif
    #if !os(tvOS)
      if let text, text.utf8.count > Self.maxClipboardBytes {
        throw Self.tooLarge("clipboard text")
      }
      return ClipboardText(text: text)
    #endif
  }

  public func writeText(context: CallContext, args: ExactClipboard_WriteTextArgs) async throws {
    try admit("writeText", context, needsActivation: false)
    let text = args.text
    if text.utf8.count > Self.maxClipboardBytes {
      throw Self.tooLarge("clipboard text")
    }
    #if os(tvOS)
      throw Self.noPasteboard
    #else
      let name = pasteboardName
      try await MainActor.run {
        guard !Task.isCancelled, canWriteText() else {
          throw ModuleCallError.custom(
            code: "FOREGROUND_REQUIRED", message: "writeText requires a mounted foreground session")
        }
        #if canImport(UIKit)
          try Self.board(name).string = text
        #elseif canImport(AppKit)
          let pasteboard = Self.board(name)
          pasteboard.clearContents()
          guard pasteboard.setString(text, forType: .string) else {
            throw Self.writeFailed("the pasteboard refused the text")
          }
        #endif
      }
    #endif
  }

  /// Sanitizes through the shared Rust sanitizer and writes the result with its plain-text
  /// alternative as one pasteboard item, so a plain-text field pastes its text; answers the
  /// sanitized HTML.
  public func writeHtml(context: CallContext, args: ExactClipboard_WriteHtmlArgs) async throws
    -> String
  {
    try admit("writeHtml", context, needsActivation: false)
    let raw = args.html.utf8
    if raw.count > Self.maxClipboardBytes {
      throw Self.tooLarge("clipboard HTML")
    }
    #if os(tvOS)
      throw Self.noPasteboard
    #else
      let clean: String
      let plain: String
      switch exactClipboardSanitize(Array(raw), with: exact_clipboard_sanitize_html) {
      case .success(let bytes):
        clean = String(decoding: bytes, as: UTF8.self)
        plain = try exactClipboardPlainText(sanitizedHtml: bytes)
      case .failure(let refusal) where refusal.code == "PAYLOAD_TOO_LARGE":
        throw Self.tooLarge("clipboard HTML")
      case .failure(let refusal):
        throw ModuleCallError.custom(code: "SANITIZE_FAILED", message: refusal.code)
      }
      let name = pasteboardName
      #if canImport(UIKit)
        let data = Data(clean.utf8)
        try await MainActor.run {
          try Self.board(name).setItems([
            [UTType.html.identifier: data, UTType.utf8PlainText.identifier: plain]
          ])
        }
      #elseif canImport(AppKit)
        try await MainActor.run {
          // The board is cleared only once the item holds both forms.
          let item = NSPasteboardItem()
          guard item.setString(clean, forType: .html), item.setString(plain, forType: .string)
          else {
            throw Self.writeFailed("the HTML pasteboard item could not take its HTML and text")
          }
          let pasteboard = Self.board(name)
          pasteboard.clearContents()
          guard pasteboard.writeObjects([item]) else {
            throw Self.writeFailed("the pasteboard refused the HTML item")
          }
        }
      #endif
      return clean
    #endif
  }

  /// Sanitizes a PNG/APNG through the shared Rust sanitizer and writes the kept chunks.
  public func writePng(context: CallContext, args: ExactClipboard_WritePngArgs) async throws {
    try admit("writePng", context, needsActivation: false)
    if args.png.count > Self.maxClipboardBytes {
      throw Self.tooLarge("clipboard PNG")
    }
    let clean: Data
    switch exactClipboardSanitize(args.png, with: exact_clipboard_sanitize_png) {
    case .success(let bytes):
      clean = Data(bytes)
    case .failure(let refusal) where refusal.code == "PAYLOAD_TOO_LARGE":
      throw Self.tooLarge("clipboard PNG")
    case .failure(let refusal):
      throw ModuleCallError.custom(code: "INVALID_PNG", message: refusal.code)
    }
    #if os(tvOS)
      throw Self.noPasteboard
    #elseif canImport(UIKit)
      let name = pasteboardName
      try await MainActor.run {
        try Self.board(name).setData(clean, forPasteboardType: UTType.png.identifier)
      }
    #elseif canImport(AppKit)
      let name = pasteboardName
      await MainActor.run {
        let pasteboard = Self.board(name)
        pasteboard.clearContents()
        pasteboard.setData(clean, forType: .png)
      }
    #endif
  }

  /// Tracks a session-scoped temporary spill file for TTL and `destroy` cleanup.
  public func trackTempFile(url: URL, expiresAtMs: UInt64) throws {
    try lock.withLock { state in
      if state.destroyed {
        throw Self.destroyedError
      }
      state.tempFiles[url] = expiresAtMs
    }
  }

  public func sweepExpiredTempFiles(nowMs: UInt64) -> Int {
    let expired: [URL] = lock.withLock { state in
      let urls = state.tempFiles.compactMap { $0.value <= nowMs ? $0.key : nil }
      for url in urls {
        state.tempFiles.removeValue(forKey: url)
      }
      return urls
    }
    for url in expired {
      try? FileManager.default.removeItem(at: url)
    }
    return expired.count
  }

  public func destroy(sessionId: UInt64) async {
    if let ownId = self.sessionId, ownId != sessionId {
      return
    }
    let urls = lock.withLock { state -> [URL] in
      state.destroyed = true
      let all = Array(state.tempFiles.keys)
      state.tempFiles.removeAll()
      return all
    }
    for url in urls {
      try? FileManager.default.removeItem(at: url)
    }
  }

  /// The door's order: a destroyed session, user activation, then foreground.
  private func admit(_ operation: String, _ context: CallContext, needsActivation: Bool) throws {
    if lock.withLock({ $0.destroyed }) {
      throw Self.destroyedError
    }
    if needsActivation && !context.userActivation {
      throw ModuleCallError.custom(
        code: "USER_ACTIVATION_REQUIRED",
        message: "\(operation) requires an active user gesture"
      )
    }
    if !context.foreground {
      throw ModuleCallError.custom(
        code: "FOREGROUND_REQUIRED",
        message: "\(operation) requires foreground session state"
      )
    }
  }

  #if canImport(UIKit) && !os(tvOS)
    /// The general pasteboard, or the one named; never the general one in a named one's place.
    @MainActor
    private static func board(_ name: String?) throws -> UIPasteboard {
      guard let name else { return .general }
      guard let named = UIPasteboard(name: UIPasteboard.Name(name), create: true) else {
        throw ModuleCallError.custom(
          code: "PASTEBOARD_UNAVAILABLE", message: "the pasteboard \(name) could not be made")
      }
      return named
    }
  #elseif canImport(AppKit)
    /// The general pasteboard, or the one named.
    @MainActor
    private static func board(_ name: String?) -> NSPasteboard {
      name.map { NSPasteboard(name: NSPasteboard.Name($0)) } ?? .general
    }
  #endif

  private static func tooLarge(_ what: String) -> ModuleCallError {
    .custom(code: "PAYLOAD_TOO_LARGE", message: "\(what) exceeds the 64 MiB cap")
  }

  private static func writeFailed(_ message: String) -> ModuleCallError {
    .custom(code: "PASTEBOARD_WRITE_FAILED", message: message)
  }

  private static let noPasteboard = ModuleCallError.declaredRefusal(
    reason: "tvOS has no system pasteboard"
  )

  private static let destroyedError = ModuleCallError.custom(
    code: "SESSION_DESTROYED",
    message: "@exact/clipboard session is destroyed"
  )
}
