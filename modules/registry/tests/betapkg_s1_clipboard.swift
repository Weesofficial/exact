// Runs the clipboard adapter's sanitizer seam (`exactClipboardSanitize` in
// `ExactClipboard.swift`) over a cases file and reports every answer that differs.
// Each line: `html|png <input hex> =<output hex>` or `html|png <input hex> !<wire code>`.
// An HTML line can end with a fourth field, the expected plain text as =<hex>.
// Prints `ran <n> mismatches <m>` and exits nonzero on any mismatch.

import ExactClipboardFFI
import Foundation

func bytes(fromHex text: Substring) -> [UInt8] {
  var out: [UInt8] = []
  var index = text.startIndex
  while index < text.endIndex {
    let next = text.index(index, offsetBy: 2)
    out.append(UInt8(text[index..<next], radix: 16)!)
    index = next
  }
  return out
}

let cases = try! String(contentsOfFile: CommandLine.arguments[1], encoding: .utf8)
var ran = 0
var mismatches = 0
for line in cases.split(separator: "\n") {
  let fields = line.split(separator: " ", omittingEmptySubsequences: false)
  let input = bytes(fromHex: fields[1])
  let result =
    fields[0] == "html"
    ? exactClipboardSanitize(input, with: exact_clipboard_sanitize_html)
    : exactClipboardSanitize(input, with: exact_clipboard_sanitize_png)
  var answer: String
  switch result {
  case .success(let clean):
    answer = "=" + clean.map { String(format: "%02x", $0) }.joined()
    if fields.count == 4 {
      let plain = try exactClipboardPlainText(sanitizedHtml: clean)
      answer += " =" + plain.utf8.map { String(format: "%02x", $0) }.joined()
    }
  case .failure(let refusal):
    answer = "!" + refusal.code
  }
  ran += 1
  if answer != fields.dropFirst(2).joined(separator: " ") {
    mismatches += 1
    print("case \(ran) (\(fields[0])): answered \(answer)")
  }
}
print("ran \(ran) mismatches \(mismatches)")
exit(mismatches == 0 ? 0 : 1)
