//! The forms a desktop host gives a drag's formatted text and files (LLP
//! 1094.000 D19, D20), as pure functions every host's tests run: `CF_HTML`'s
//! header and offsets, RTF by D19's tables' RTF columns, and the shell's
//! `FileGroupDescriptorW`. Each reads the canonical form the runner admitted
//! (`exact_plan::canonical_html`), its colour roles already the app's
//! colours (the presenter's `resolve_html_roles`).

mod canonical;
mod rtf;

pub use rtf::{rtf, Picture};

/// `fragment`, a canonical form, as `CF_HTML` ("HTML Format") holds it: the
/// UTF-8 header of byte offsets, `Version:1.0`, then a page whose body holds
/// the fragment between `<!--StartFragment-->` and `<!--EndFragment-->`,
/// with `base` as its `<base href>` for the pictures' relative URIs, as the
/// format's documentation suggests
/// (<https://learn.microsoft.com/windows/win32/dataxchg/html-clipboard-format>).
pub fn cf_html(fragment: &str, base: Option<&str>) -> Vec<u8> {
    let base = base.map_or(String::new(), |b| {
        format!("<base href=\"{}\">", exact_plan::escape_html(b))
    });
    let before =
        format!("<html><head><meta charset=\"utf-8\">{base}</head><body><!--StartFragment-->");
    let after = "<!--EndFragment--></body></html>";
    // Each offset is ten digits, so the header's own length is known first
    let header = |start_html: usize, end_html: usize, start: usize, end: usize| {
        format!("Version:1.0\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start:010}\r\nEndFragment:{end:010}\r\n")
    };
    let length = header(0, 0, 0, 0).len();
    let start = length + before.len();
    let end = start + fragment.len();
    let mut out = header(length, end + after.len(), start, end).into_bytes();
    out.extend_from_slice(before.as_bytes());
    out.extend_from_slice(fragment.as_bytes());
    out.extend_from_slice(after.as_bytes());
    out
}

/// `html`, a canonical form, with each picture's `src` as `uri_of` gives it
/// for the picture's entry, and a picture it gives none for left out. The
/// canonical form quotes and escapes each `src`.
pub fn link_pictures(html: &str, uri_of: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find("<img src=\"") {
        out.push_str(&rest[..at]);
        let src_at = at + "<img src=\"".len();
        let src_end = rest[src_at..].find('"').map_or(rest.len(), |e| src_at + e);
        let tag_end = rest[src_end..]
            .find('>')
            .map_or(rest.len(), |e| src_end + e + 1);
        if let Some(uri) = uri_of(&canonical::unescaped(&rest[src_at..src_end])) {
            out.push_str("<img src=\"");
            out.push_str(&exact_plan::escape_html(&uri));
            out.push_str(&rest[src_end..tag_end]);
        }
        rest = &rest[tag_end..];
    }
    out.push_str(rest);
    out
}

/// `html`, a canonical form, with each `rem` in its `style`s written as
/// `px` at 16, as the web writes it (D19): a page the formatted text lands
/// in reads a `rem` as its own root size.
pub fn page_lengths(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(" style=\"") {
        let start = at + " style=\"".len();
        out.push_str(&rest[..start]);
        let end = rest[start..].find('"').map_or(rest.len(), |e| start + e);
        let style = rest[start..end].split(' ').map(|word| {
            let (number, tail) = word.split_at(word.find("rem").unwrap_or(word.len()));
            match (number.parse::<f64>(), tail) {
                (Ok(n), "rem" | "rem;") => {
                    format!("{}px{}", exact_plan::css_number(n * 16.), &tail[3..])
                }
                _ => word.to_string(),
            }
        });
        out.push_str(&style.collect::<Vec<_>>().join(" "));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// A file a drag offers as a stream: the name it is offered under and its
/// size in bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct Described {
    /// The name it is offered under (D14).
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
}

/// One parsed entry from a shell `FileGroupDescriptorW` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDescriptor {
    /// Entry name from `cFileName` (up to the first NUL).
    pub name: String,
    /// Declared byte length when `FD_FILESIZE` is set.
    pub size: Option<u64>,
    /// Whether `FD_ATTRIBUTES` marks `FILE_ATTRIBUTE_DIRECTORY`.
    pub is_directory: bool,
}

/// The shell's `FileGroupDescriptorW` of `files`: a count, then one
/// `FILEDESCRIPTORW` a file, 592 bytes each, giving its size and its name
/// (at most 259 UTF-16 units and a NUL), with the shell's progress shown
/// as it copies (`FD_FILESIZE | FD_PROGRESSUI`).
/// <https://learn.microsoft.com/windows/win32/api/shlobj_core/ns-shlobj_core-filedescriptorw>
pub fn file_group_descriptor(files: &[Described]) -> Vec<u8> {
    const FD_FILESIZE: u32 = 0x40;
    const FD_PROGRESSUI: u32 = 0x4000;
    let mut out = Vec::with_capacity(4 + files.len() * 592);
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for file in files {
        let mut entry = [0u8; 592];
        entry[..4].copy_from_slice(&(FD_FILESIZE | FD_PROGRESSUI).to_le_bytes());
        entry[64..68].copy_from_slice(&((file.size >> 32) as u32).to_le_bytes());
        entry[68..72].copy_from_slice(&(file.size as u32).to_le_bytes());
        for (at, unit) in file.name.encode_utf16().take(259).enumerate() {
            entry[72 + at * 2..74 + at * 2].copy_from_slice(&unit.to_le_bytes());
        }
        out.extend_from_slice(&entry);
    }
    out
}

/// Parse a `FileGroupDescriptorW` byte payload into its file descriptors.
pub fn parse_file_group_descriptor(bytes: &[u8]) -> Vec<FileDescriptor> {
    const FD_ATTRIBUTES: u32 = 0x04;
    const FD_FILESIZE: u32 = 0x40;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const ENTRY_SIZE: usize = 592;
    const NAME_OFFSET: usize = 72;
    if bytes.len() < 4 {
        return Vec::new();
    }
    let count = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let max_entries = (bytes.len() - 4) / ENTRY_SIZE;
    let mut out = Vec::with_capacity(count.min(max_entries));
    for i in 0..count.min(max_entries) {
        let e = &bytes[4 + i * ENTRY_SIZE..4 + (i + 1) * ENTRY_SIZE];
        let flags = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
        let attrs = u32::from_le_bytes([e[36], e[37], e[38], e[39]]);
        let is_directory = (flags & FD_ATTRIBUTES) != 0 && (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0;
        let size = ((flags & FD_FILESIZE) != 0).then(|| {
            let hi = u32::from_le_bytes([e[64], e[65], e[66], e[67]]) as u64;
            let lo = u32::from_le_bytes([e[68], e[69], e[70], e[71]]) as u64;
            (hi << 32) | lo
        });
        let mut units = Vec::new();
        for &pair in e[NAME_OFFSET..].as_chunks::<2>().0 {
            let unit = u16::from_le_bytes(pair);
            if unit == 0 {
                break;
            }
            units.push(unit);
        }
        let name = String::from_utf16_lossy(&units);
        out.push(FileDescriptor {
            name,
            size,
            is_directory,
        });
    }
    out
}

/// Sanitize a virtual filename from an external drag's `FileGroupDescriptorW`
/// into a safe single Windows path component.
pub fn safe_virtual_filename(raw: &str) -> String {
    let leaf = raw.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let mut out = String::with_capacity(leaf.len());
    for ch in leaf.chars() {
        let bad =
            ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
        out.push(if bad { '_' } else { ch });
    }
    let trimmed = out.trim_end_matches(['.', ' ']).to_string();
    if trimmed.is_empty() || matches!(trimmed.as_str(), "." | "..") {
        return "dropped-file".to_owned();
    }
    let stem = trimmed.split('.').next().unwrap_or(&trimmed);
    let reserved = matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if reserved {
        format!("_{trimmed}")
    } else {
        trimmed
    }
}

#[cfg(test)]
#[path = "drag_formats_tests.rs"]
mod tests;
