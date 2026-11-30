//! Platform dictionary line breaking for South-East Asian scripts (UAX #14
//! class SA: Thai, Lao, Khmer, Myanmar) at zero bundled binary bytes
//! (expo/exact#2339; LLP 1085.000 §8 item 4; rules/DEFERRED.md).
//!
//! - Android: `android.icu.text.BreakIterator.getLineInstance` via JNI (API 24+).
//! - macOS: CoreFoundation `CFStringTokenizer` (`kCFStringTokenizerUnitLineBreak`).
//! - Windows: system `icu.dll` (`ubrk_open`, Windows 10 1903+).
//! - Linux: deferred per `rules/DEFERRED.md` (returns no extra breaks; no
//!   bundled ICU4X dictionaries).

use std::sync::Arc;

/// Whether `text` contains a character in the UAX #14 class-SA script blocks
/// (Thai, Lao, Myanmar, Khmer, Tai Le, New Tai Lue, Tai Tham, Tai Viet).
/// ASCII and non-SA text return `false` without touching any platform API.
pub(super) fn has_sa(text: &str) -> bool {
    !text.is_ascii()
        && text.chars().any(|c| {
            matches!(
                c as u32,
                0x0E00..=0x0EFF
                    | 0x1000..=0x109F
                    | 0x1780..=0x17FF
                    | 0x1950..=0x19DF
                    | 0x1A20..=0x1AAF
                    | 0xA9E0..=0xA9FF
                    | 0xAA60..=0xAA7F
                    | 0xAA80..=0xAADF
            )
        })
}

/// Ascending UTF-8 byte offsets of dictionary line-break opportunities in
/// `text`, or empty when `text` has no SA characters or the platform has no
/// system segmenter.
pub(super) fn breaks(text: &str, locale: &str) -> Vec<usize> {
    if !has_sa(text) {
        return Vec::new();
    }
    platform_breaks(text, locale)
}

/// Build a Parley `LayoutContext` wired with the platform SA segmenter.
pub(super) fn layout_context(locale: &str) -> parley::LayoutContext<u32> {
    let mut layout = parley::LayoutContext::new();
    layout.set_complex_line_breaks(provider(locale));
    layout
}

/// Parley complex-script line-break callback for `locale`, if this platform
/// supplies a system segmenter.
pub(super) fn provider(locale: &str) -> Option<Arc<parley::ComplexLineBreaks>> {
    #[cfg(any(target_os = "android", target_os = "macos", windows))]
    {
        let locale = locale.to_owned();
        Some(Arc::new(move |text| breaks(text, &locale)))
    }
    #[cfg(not(any(target_os = "android", target_os = "macos", windows)))]
    {
        let _ = locale;
        None
    }
}

#[cfg(target_os = "android")]
fn platform_breaks(text: &str, locale: &str) -> Vec<usize> {
    super::android_advances::line_breaks(text, locale)
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn platform_breaks(text: &str, locale: &str) -> Vec<usize> {
    use std::ffi::c_void;
    use std::ptr::null;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CFRange {
        location: isize,
        length: isize,
    }

    const UNIT_LINE_BREAK: usize = 3; // kCFStringTokenizerUnitLineBreak

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCharacters(
            alloc: *const c_void,
            chars: *const u16,
            num_chars: isize,
        ) -> *const c_void;
        fn CFLocaleCreate(alloc: *const c_void, locale_id: *const c_void) -> *const c_void;
        fn CFStringTokenizerCreate(
            alloc: *const c_void,
            string: *const c_void,
            range: CFRange,
            options: usize,
            locale: *const c_void,
        ) -> *const c_void;
        fn CFStringTokenizerAdvanceToNextToken(tokenizer: *const c_void) -> usize;
        fn CFStringTokenizerGetCurrentTokenRange(tokenizer: *const c_void) -> CFRange;
        fn CFRelease(cf: *const c_void);
    }

    let utf16: Vec<u16> = text.encode_utf16().collect();
    if utf16.is_empty() {
        return Vec::new();
    }
    let mut units = Vec::new();
    unsafe {
        let cf_str = CFStringCreateWithCharacters(null(), utf16.as_ptr(), utf16.len() as isize);
        if cf_str.is_null() {
            return Vec::new();
        }
        let cf_locale = if locale.is_empty() {
            null()
        } else {
            let loc16: Vec<u16> = locale.encode_utf16().collect();
            let id = CFStringCreateWithCharacters(null(), loc16.as_ptr(), loc16.len() as isize);
            if id.is_null() {
                null()
            } else {
                let loc = CFLocaleCreate(null(), id);
                CFRelease(id);
                loc
            }
        };
        let range = CFRange {
            location: 0,
            length: utf16.len() as isize,
        };
        let tokenizer = CFStringTokenizerCreate(null(), cf_str, range, UNIT_LINE_BREAK, cf_locale);
        if !tokenizer.is_null() {
            while CFStringTokenizerAdvanceToNextToken(tokenizer) != 0 {
                let token = CFStringTokenizerGetCurrentTokenRange(tokenizer);
                if token.location > 0 && (token.location as usize) < utf16.len() {
                    units.push(token.location as usize);
                }
            }
            CFRelease(tokenizer);
        }
        if !cf_locale.is_null() {
            CFRelease(cf_locale);
        }
        CFRelease(cf_str);
    }
    exact_textflow::utf16_words(text, units)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn platform_breaks(text: &str, locale: &str) -> Vec<usize> {
    use std::ffi::{c_char, c_void, CString};
    use std::sync::OnceLock;

    type UbrkOpen = unsafe extern "C" fn(
        kind: i32,
        locale: *const c_char,
        text: *const u16,
        text_len: i32,
        status: *mut i32,
    ) -> *mut c_void;
    type UbrkNext = unsafe extern "C" fn(bi: *mut c_void) -> i32;
    type UbrkClose = unsafe extern "C" fn(bi: *mut c_void);

    struct Icu {
        _lib: libloading::Library,
        open: UbrkOpen,
        next: UbrkNext,
        close: UbrkClose,
    }
    // Safety: `icu.dll` functions are thread-safe C entry points and `_lib`
    // stays loaded for the process lifetime.
    unsafe impl Send for Icu {}
    unsafe impl Sync for Icu {}

    static ICU: OnceLock<Option<Icu>> = OnceLock::new();
    let Some(icu) = ICU.get_or_init(|| unsafe {
        let lib = libloading::Library::new("icu.dll").ok()?;
        let open = *lib.get::<UbrkOpen>(b"ubrk_open\0").ok()?;
        let next = *lib.get::<UbrkNext>(b"ubrk_next\0").ok()?;
        let close = *lib.get::<UbrkClose>(b"ubrk_close\0").ok()?;
        Some(Icu {
            _lib: lib,
            open,
            next,
            close,
        })
    }) else {
        return Vec::new();
    };

    const UBRK_LINE: i32 = 2;
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let Ok(len) = i32::try_from(utf16.len()) else {
        return Vec::new();
    };
    let loc = CString::new(locale).unwrap_or_default();
    let mut status = 0i32;
    let mut units = Vec::new();
    unsafe {
        let bi = (icu.open)(UBRK_LINE, loc.as_ptr(), utf16.as_ptr(), len, &mut status);
        if status <= 0 && !bi.is_null() {
            loop {
                let pos = (icu.next)(bi);
                if pos < 0 || pos >= len {
                    break;
                }
                if pos > 0 {
                    units.push(pos as usize);
                }
            }
            (icu.close)(bi);
        }
    }
    exact_textflow::utf16_words(text, units)
}

#[cfg(not(any(target_os = "android", target_os = "macos", windows)))]
fn platform_breaks(_text: &str, _locale: &str) -> Vec<usize> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::Spec;

    const KHMER: &str = "នេះជាប្រយោគខ្មែរវែងមួយសម្រាប់សាកល្បងការបំបែកបន្ទាត់នៅលើអេក្រង់តូច";
    const THAI: &str = "สวัสดีครับผมชื่อสมชายและนี่คือข้อความทดสอบภาษาไทย";

    fn spec(text: &str) -> Spec {
        crate::paint::text_spec(
            &exact_kernel::StyleProps::default().with_rows(|rows| {
                rows.font_size = 16.0;
                rows.line_height = exact_kernel::LineHeight::Number(1.5);
            }),
            text,
        )
    }

    /// The Parley hook admits host-supplied word boundaries inside SA runs
    /// while respecting `word-break: keep-all`.
    #[test]
    fn parley_complex_breaks_hook_wraps_sa_runs_and_respects_keep_all() {
        let split_at = KHMER.find('ស').expect("base consonant in Khmer sample");
        let engine = crate::text::fixtures::engine();
        let mut catalog = engine.catalog.borrow_mut();
        let mut build = |word_break, with_hook: bool| {
            let mut lcx: parley::LayoutContext<[u8; 4]> = parley::LayoutContext::new();
            if with_hook {
                lcx.set_complex_line_breaks(Some(Arc::new(move |_| vec![split_at])));
            }
            let mut builder = lcx.ranged_builder(&mut catalog.fonts, KHMER, 1.0, true);
            builder.push_default(parley::StyleProperty::FontSize(16.0));
            builder.push_default(parley::StyleProperty::WordBreak(word_break));
            let mut layout = builder.build(KHMER);
            layout.break_all_lines(Some(10.0));
            layout.len()
        };
        assert_eq!(
            build(parley::WordBreak::Normal, false),
            1,
            "without a segmenter, SA run stays on one line"
        );
        assert!(
            build(parley::WordBreak::Normal, true) > 1,
            "with a host segmenter callback, SA run wraps onto multiple lines"
        );
        assert_eq!(
            build(parley::WordBreak::KeepAll, true),
            1,
            "word-break: keep-all suppresses dictionary SA breaks"
        );
    }

    /// Platforms with a system segmenter (macOS CoreFoundation, Windows icu.dll,
    /// Android ICU) wrap Khmer and Thai sentences at narrow widths automatically,
    /// both in ordinary Parley layout and in flowed paragraphs (`text/flow.rs`).
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn platform_segmenter_wraps_khmer_and_thai_without_bundled_dictionaries() {
        let mut engine = crate::text::fixtures::engine();
        let shape = [exact_textflow::FlowShape::Circle {
            cx: 150.0,
            cy: 20.0,
            r: 12.0,
        }];
        for (label, sample) in [("Khmer", KHMER), ("Thai", THAI)] {
            let offsets = breaks(sample, "");
            assert!(
                offsets.len() >= 3,
                "{label} should have multiple word boundaries, got {offsets:?}"
            );
            let spec = spec(sample);
            let para = engine.paragraph(&spec, Some(160.0));
            assert!(
                para.lines().lines.len() > 1,
                "{label} at 160 px should wrap onto multiple lines, got {}",
                para.lines().lines.len()
            );
            let flowed = engine.paragraph_flow(&spec, 160.0, &shape, None);
            assert!(
                flowed.fragments().len() > 1,
                "flowed {label} at 160 px should wrap onto multiple lines, got {}",
                flowed.fragments().len()
            );
        }
    }
}
