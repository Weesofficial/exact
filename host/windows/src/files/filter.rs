//! The shell filters by extension, including when the input names a media type.
use exact_schema::control::file_filter;

// Include common formats even on machines without an associated program.
const TYPES: &[(&str, &str)] = &[
    ("image/jpeg", "jpg jpeg jpe jfif"),
    ("image/png", "png"),
    ("image/gif", "gif"),
    ("image/bmp", "bmp"),
    ("image/webp", "webp"),
    ("image/svg+xml", "svg"),
    ("image/tiff", "tif tiff"),
    ("image/avif", "avif"),
    ("image/heic", "heic"),
    ("image/heif", "heif"),
    ("image/x-icon", "ico"),
    ("audio/mpeg", "mp3"),
    ("audio/mp4", "m4a mp4"),
    ("audio/wav", "wav"),
    ("audio/flac", "flac"),
    ("audio/aac", "aac"),
    ("audio/ogg", "ogg oga"),
    ("audio/webm", "weba webm"),
    ("video/mp4", "mp4 m4v"),
    ("video/quicktime", "mov"),
    ("video/webm", "webm"),
    ("video/mpeg", "mpeg mpg"),
    ("video/x-msvideo", "avi"),
    ("video/x-matroska", "mkv"),
    ("video/ogg", "ogv"),
    ("text/plain", "txt"),
    ("text/csv", "csv"),
    ("text/html", "html htm"),
    ("application/pdf", "pdf"),
    ("application/zip", "zip"),
    ("application/epub+zip", "epub"),
    ("application/json", "json"),
];

pub(super) fn mime(name: &str) -> String {
    if let Some((_, ext)) = name.rsplit_once('.') {
        if let Some(&(kind, _)) = TYPES.iter().rev().find(|(_, exts)| {
            exts.split_ascii_whitespace()
                .any(|e| e.eq_ignore_ascii_case(ext))
        }) {
            return kind.into();
        }
        #[cfg(windows)]
        if let Some(kind) = registered(&format!(".{ext}"), "Content Type") {
            if kind.contains('/') && file_filter(&kind) && !kind.contains('*') {
                return kind;
            }
        }
    }
    "application/octet-stream".into()
}

fn suffix(ext: &str) -> bool {
    ext.starts_with('.')
        && file_filter(ext)
        && !ext.contains([';', '?', ':', '<', '>', '"', '|'])
        && !ext.contains(char::is_control)
}

pub(super) fn pattern(accept: &str) -> String {
    pattern_with(accept, registered)
}

fn pattern_with(accept: &str, lookup: impl Fn(&str, &str) -> Option<String>) -> String {
    let mut patterns = std::collections::BTreeSet::new();
    for token in accept.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let kind = token.to_lowercase();
        if kind == "*/*" {
            return String::new();
        }
        if suffix(&kind) {
            patterns.insert(format!("*{kind}"));
            continue;
        }
        if file_filter(&kind) && !kind.starts_with('.') {
            let wildcard = kind.strip_suffix('*');
            let mut found = false;
            for &(mime, extensions) in TYPES {
                if kind == mime || wildcard.is_some_and(|prefix| mime.starts_with(prefix)) {
                    found = true;
                    patterns.extend(
                        extensions
                            .split_ascii_whitespace()
                            .map(|ext| format!("*.{ext}")),
                    );
                }
            }
            if found {
                continue;
            }
            if let Some(ext) = lookup(&format!(r"MIME\Database\Content Type\{kind}"), "Extension")
                .filter(|ext| suffix(ext))
            {
                patterns.insert(format!("*{}", ext.to_lowercase()));
                continue;
            }
        }
        eprintln!("A file input ignores `{token}` in `accept`.");
    }
    patterns.into_iter().collect::<Vec<_>>().join(";")
}

#[cfg(not(windows))]
fn registered(_: &str, _: &str) -> Option<String> {
    None
}

#[cfg(windows)]
fn registered(key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut text = [0u16; 256];
    let mut bytes = size_of_val(&text) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            wide(key).as_ptr(),
            wide(value).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    (status == ERROR_SUCCESS)
        .then(|| String::from_utf16(&text[..text.iter().position(|&c| c == 0)?]).ok())?
}

#[test]
fn the_shell_gets_one_pattern_for_the_union_and_no_injected_wildcards() {
    assert_eq!(
        pattern(" .CSV, text/csv, .tar.gz, image/png, .x;bad, .x?, bad "),
        "*.csv;*.png;*.tar.gz"
    );
    for value in ["", "bad", ".zip,*/*"] {
        assert!(pattern(value).is_empty());
    }
    assert_eq!(mime("clip.MP4"), "video/mp4");
    assert_eq!(mime("note"), "application/octet-stream");
}

#[test]
fn a_registered_extension_and_its_literal_share_one_pattern() {
    let pattern = pattern_with(".jxl, image/jxl", |key, value| {
        assert_eq!(key, r"MIME\Database\Content Type\image/jxl");
        assert_eq!(value, "Extension");
        Some(".JXL".into())
    });
    assert_eq!(pattern, "*.jxl");
}
