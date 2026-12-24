//! The seam through which the Apple and Android adapters run the one Rust
//! sanitizer (LLP 1172.008.000 §3.7): a C ABI, declared for Swift in
//! `swift/include/exact_clipboard.h`, and JNI entry points for
//! `exact.modules.exact_clipboard.ExactClipboardSanitizer`, built for every Android
//! target (and on other hosts with the `jni` feature, so they can be checked here).
//!
//! Each sanitize call reads `len` bytes at `input`, and on status 0 writes a buffer
//! Rust allocated to `out`, which the caller returns with `exact_clipboard_buffer_free`.
//! On any other status `out` is the empty buffer and nothing is owed.
#![allow(unsafe_code)]

use crate::{sanitize_html, sanitize_png, SanitizeError};
use std::ffi::{c_char, CStr};
use std::ptr;

/// Bytes Rust allocated and lent to the caller until `exact_clipboard_buffer_free`.
#[repr(C)]
#[derive(Debug)]
pub struct ExactClipboardBuffer {
    pub ptr: *mut u8,
    pub len: usize,
}

impl ExactClipboardBuffer {
    const EMPTY: Self = Self {
        ptr: ptr::null_mut(),
        len: 0,
    };
}

/// A sanitize call's status; `exact_clipboard_status_code` names each.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExactClipboardStatus {
    Ok = 0,
    PayloadTooLarge = 1,
    InvalidPngSignature = 2,
    TruncatedChunk = 3,
    InvalidChunkType = 4,
    BadChunkCrc = 5,
    MissingIhdr = 6,
    MissingIend = 7,
    UnknownCriticalChunk = 8,
    InvalidUtf8 = 9,
    NullArgument = 10,
}

impl ExactClipboardStatus {
    pub const ALL: [Self; 11] = [
        Self::Ok,
        Self::PayloadTooLarge,
        Self::InvalidPngSignature,
        Self::TruncatedChunk,
        Self::InvalidChunkType,
        Self::BadChunkCrc,
        Self::MissingIhdr,
        Self::MissingIend,
        Self::UnknownCriticalChunk,
        Self::InvalidUtf8,
        Self::NullArgument,
    ];

    pub fn of(error: &SanitizeError) -> Self {
        match error {
            SanitizeError::PayloadTooLarge { .. } => Self::PayloadTooLarge,
            SanitizeError::InvalidPngSignature => Self::InvalidPngSignature,
            SanitizeError::TruncatedChunk => Self::TruncatedChunk,
            SanitizeError::InvalidChunkType { .. } => Self::InvalidChunkType,
            SanitizeError::BadChunkCrc { .. } => Self::BadChunkCrc,
            SanitizeError::MissingIhdr => Self::MissingIhdr,
            SanitizeError::MissingIend => Self::MissingIend,
            SanitizeError::UnknownCriticalChunk { .. } => Self::UnknownCriticalChunk,
        }
    }

    fn code_cstr(self) -> &'static CStr {
        match self {
            Self::Ok => c"OK",
            Self::PayloadTooLarge => c"PAYLOAD_TOO_LARGE",
            Self::InvalidPngSignature => c"INVALID_PNG_SIGNATURE",
            Self::TruncatedChunk => c"TRUNCATED_CHUNK",
            Self::InvalidChunkType => c"INVALID_CHUNK_TYPE",
            Self::BadChunkCrc => c"BAD_CHUNK_CRC",
            Self::MissingIhdr => c"MISSING_IHDR",
            Self::MissingIend => c"MISSING_IEND",
            Self::UnknownCriticalChunk => c"UNKNOWN_CRITICAL_CHUNK",
            Self::InvalidUtf8 => c"INVALID_UTF8",
            Self::NullArgument => c"NULL_ARGUMENT",
        }
    }

    /// The wire code, as `SanitizeError::code` names a sanitizer refusal.
    pub fn code(self) -> &'static str {
        self.code_cstr().to_str().expect("ASCII code")
    }
}

/// The HTML sanitizer over UTF-8 bytes.
pub fn sanitize_html_bytes(input: &[u8]) -> Result<Vec<u8>, ExactClipboardStatus> {
    let text = std::str::from_utf8(input).map_err(|_| ExactClipboardStatus::InvalidUtf8)?;
    sanitize_html(text)
        .map(String::into_bytes)
        .map_err(|e| ExactClipboardStatus::of(&e))
}

fn plain_text_bytes(clean: &[u8]) -> Result<Vec<u8>, ExactClipboardStatus> {
    let html = std::str::from_utf8(clean).map_err(|_| ExactClipboardStatus::InvalidUtf8)?;
    Ok(crate::sanitize::plain_text(html).into_bytes())
}

/// The PNG/APNG sanitizer.
pub fn sanitize_png_bytes(input: &[u8]) -> Result<Vec<u8>, ExactClipboardStatus> {
    sanitize_png(input).map_err(|e| ExactClipboardStatus::of(&e))
}

/// # Safety
/// `input` points at `len` readable bytes (or `len` is 0); `out` is writable.
unsafe fn run(
    input: *const u8,
    len: usize,
    out: *mut ExactClipboardBuffer,
    sanitize: fn(&[u8]) -> Result<Vec<u8>, ExactClipboardStatus>,
) -> i32 {
    if out.is_null() {
        return ExactClipboardStatus::NullArgument as i32;
    }
    // Always initialize `*out` immediately so callers cleaning up via
    // `exact_clipboard_buffer_free(&out)` never observe uninitialized memory on any error path.
    // SAFETY: `out` is non-null and writable by the caller's contract.
    unsafe { out.write(ExactClipboardBuffer::EMPTY) };
    if input.is_null() && len != 0 {
        return ExactClipboardStatus::NullArgument as i32;
    }
    let bytes = if len == 0 {
        &[][..]
    } else {
        // SAFETY: the caller lends `len` readable bytes at `input`.
        unsafe { std::slice::from_raw_parts(input, len) }
    };
    let (buffer, status) = match sanitize(bytes) {
        Ok(clean) => {
            let boxed = clean.into_boxed_slice();
            let len = boxed.len();
            let ptr = Box::into_raw(boxed).cast::<u8>();
            (ExactClipboardBuffer { ptr, len }, ExactClipboardStatus::Ok)
        }
        Err(status) => (ExactClipboardBuffer::EMPTY, status),
    };
    // SAFETY: `out` is non-null and writable by the caller's contract.
    unsafe { out.write(buffer) };
    status as i32
}

/// Sanitizes UTF-8 HTML into `out`.
///
/// # Safety
/// `input` points at `len` readable bytes (or `len` is 0); `out` is writable.
#[no_mangle]
pub unsafe extern "C" fn exact_clipboard_sanitize_html(
    input: *const u8,
    len: usize,
    out: *mut ExactClipboardBuffer,
) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { run(input, len, out, sanitize_html_bytes) }
}

/// Projects the UTF-8 output of `exact_clipboard_sanitize_html` to plain text.
///
/// # Safety
/// `input` points at `len` readable bytes (or `len` is 0) and `out` is writable.
#[no_mangle]
pub unsafe extern "C" fn exact_clipboard_plain_text(
    input: *const u8,
    len: usize,
    out: *mut ExactClipboardBuffer,
) -> i32 {
    // SAFETY: The caller lends the input and output buffers to `run`.
    unsafe { run(input, len, out, plain_text_bytes) }
}

/// Sanitizes a PNG/APNG into `out`.
///
/// # Safety
/// `input` points at `len` readable bytes (or `len` is 0); `out` is writable.
#[no_mangle]
pub unsafe extern "C" fn exact_clipboard_sanitize_png(
    input: *const u8,
    len: usize,
    out: *mut ExactClipboardBuffer,
) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { run(input, len, out, sanitize_png_bytes) }
}

/// Returns a buffer a sanitize call wrote, and empties it; freeing it twice is harmless.
///
/// # Safety
/// `buffer` is null or holds what a sanitize call wrote (or the empty buffer).
#[no_mangle]
pub unsafe extern "C" fn exact_clipboard_buffer_free(buffer: *mut ExactClipboardBuffer) {
    if buffer.is_null() {
        return;
    }
    // SAFETY: non-null and owned by the caller per the contract above.
    let held = unsafe { &mut *buffer };
    if !held.ptr.is_null() {
        let slice = ptr::slice_from_raw_parts_mut(held.ptr, held.len);
        // SAFETY: `ptr`/`len` came from `Box::<[u8]>::into_raw` in `run`.
        drop(unsafe { Box::from_raw(slice) });
    }
    *held = ExactClipboardBuffer::EMPTY;
}

/// The static, NUL-terminated wire code of a status (`UNKNOWN_STATUS` for any other value).
#[no_mangle]
pub extern "C" fn exact_clipboard_status_code(status: i32) -> *const c_char {
    ExactClipboardStatus::ALL
        .into_iter()
        .find(|s| *s as i32 == status)
        .map_or(c"UNKNOWN_STATUS", ExactClipboardStatus::code_cstr)
        .as_ptr()
}

#[cfg(any(target_os = "android", feature = "jni"))]
mod jni_entries {
    use super::{plain_text_bytes, sanitize_html_bytes, sanitize_png_bytes, ExactClipboardStatus};
    use jni::errors::{Result, ThrowRuntimeExAndDefault};
    use jni::objects::{JByteArray, JClass};
    use jni::strings::JNIString;
    use jni::sys::jbyteArray;
    use jni::{jni_str, Env, EnvUnowned};

    /// Answers the sanitized bytes, or throws `IllegalArgumentException` with the wire code.
    fn answer(
        env: &mut Env<'_>,
        input: &JByteArray<'_>,
        sanitize: fn(&[u8]) -> std::result::Result<Vec<u8>, ExactClipboardStatus>,
    ) -> Result<jbyteArray> {
        let bytes = env.convert_byte_array(input)?;
        match sanitize(&bytes) {
            Ok(clean) => Ok(env.byte_array_from_slice(&clean)?.into_raw()),
            Err(status) => Err(env
                .throw((
                    jni_str!("java/lang/IllegalArgumentException"),
                    JNIString::from(status.code()),
                ))
                .unwrap_err()),
        }
    }

    /// `ExactClipboardSanitizer.sanitizeHtml(ByteArray): ByteArray` (UTF-8 in and out).
    ///
    /// # Safety
    /// Called by the JVM with a live environment and a byte array.
    #[no_mangle]
    pub unsafe extern "system" fn Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_sanitizeHtml<
        'frame,
    >(
        mut env: EnvUnowned<'frame>,
        _class: JClass<'frame>,
        input: JByteArray<'frame>,
    ) -> jbyteArray {
        env.with_env(|env| answer(env, &input, sanitize_html_bytes))
            .resolve::<ThrowRuntimeExAndDefault>()
    }

    /// Projects the UTF-8 bytes returned by `sanitizeHtml` to plain text.
    ///
    /// # Safety
    /// Called by the JVM with a live environment and a byte array.
    #[no_mangle]
    pub unsafe extern "system" fn Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_plainText<
        'frame,
    >(
        mut env: EnvUnowned<'frame>,
        _class: JClass<'frame>,
        input: JByteArray<'frame>,
    ) -> jbyteArray {
        env.with_env(|env| answer(env, &input, plain_text_bytes))
            .resolve::<ThrowRuntimeExAndDefault>()
    }

    /// `ExactClipboardSanitizer.sanitizePng(ByteArray): ByteArray`.
    ///
    /// # Safety
    /// Called by the JVM with a live environment and a byte array.
    #[no_mangle]
    pub unsafe extern "system" fn Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_sanitizePng<
        'frame,
    >(
        mut env: EnvUnowned<'frame>,
        _class: JClass<'frame>,
        input: JByteArray<'frame>,
    ) -> jbyteArray {
        env.with_env(|env| answer(env, &input, sanitize_png_bytes))
            .resolve::<ThrowRuntimeExAndDefault>()
    }
}
