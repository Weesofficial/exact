// C ABI of the shared Rust clipboard sanitizer; `src/ffi.rs` states the contract.
// A sanitize call writes a Rust-owned buffer to `out` on status 0, which the caller
// returns with `exact_clipboard_buffer_free`; on any other status `out` is empty.
#ifndef EXACT_CLIPBOARD_H
#define EXACT_CLIPBOARD_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct ExactClipboardBuffer {
  uint8_t *ptr;
  size_t len;
} ExactClipboardBuffer;

int32_t exact_clipboard_sanitize_html(const uint8_t *input, size_t len, ExactClipboardBuffer *out);
int32_t exact_clipboard_plain_text(const uint8_t *clean, size_t len, ExactClipboardBuffer *out);
int32_t exact_clipboard_sanitize_png(const uint8_t *input, size_t len, ExactClipboardBuffer *out);
void exact_clipboard_buffer_free(ExactClipboardBuffer *buffer);
const char *exact_clipboard_status_code(int32_t status);

typedef struct ExactClipboardWriter ExactClipboardWriter;
ExactClipboardWriter *exact_clipboard_writer_open(uint64_t session, uint64_t generation, bool granted);
bool exact_clipboard_writer_begin(ExactClipboardWriter *writer, const uint8_t *text, size_t len,
                                  bool foreground, uint64_t *request);
bool exact_clipboard_writer_finish(ExactClipboardWriter *writer, uint64_t request, bool succeeded);
void exact_clipboard_writer_close(ExactClipboardWriter *writer);

#endif
