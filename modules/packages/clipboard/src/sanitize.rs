//! The one HTML and PNG/APNG sanitizer every `@exact/clipboard` host runs
//! (LLP 1172.008.000 §3.7). Apple and Android reach it through `ffi`; the Web
//! module implements the same rules, and both answer `vectors/sanitize.json`.
//!
//! HTML is rebuilt from an allowlist, never filtered: only the tags in
//! `ALLOWED_TAGS` are emitted, with no attributes except `href` on `<a>`, and
//! only when its decoded value begins with `http://`, `https://` or `mailto:`.
//! Every text run and attribute value is entity-decoded and re-escaped, so what
//! a browser reads back is exactly what was checked. The bodies of
//! `DROP_BODY_TAGS` are dropped to their end tag (to the end of input when it
//! never comes); comments, doctypes and every other tag are dropped while their
//! text is kept. A tag, comment or quoted value still open at the end of input
//! drops the rest of the input. Nesting deeper than `MAX_DEPTH` drops the
//! deeper tags (their text is kept), which bounds each end tag's search, so the
//! work is linear in the input.
//!
//! PNG keeps only `ALLOWED_PNG_CHUNKS`, in order, after checking the signature,
//! every chunk's CRC-32 and that `IHDR` comes first. An unknown ancillary chunk
//! (first letter lowercase) is stripped; an unknown critical chunk (first letter
//! uppercase) refuses the image, since stripping it would change what a decoder
//! draws. Bytes after `IEND` are dropped.
#![forbid(unsafe_code)]

/// Clipboard payload ceiling (64 MiB, matching LLP 1172.008.000 §3.7).
pub const MAX_CLIPBOARD_BYTES: usize = 64 * 1024 * 1024;

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Chunks the PNG sanitizer keeps: image data, palette, transparency, colour
/// space and APNG animation. Text and metadata chunks are stripped.
pub const ALLOWED_PNG_CHUNKS: &[[u8; 4]] = &[
    *b"IHDR", *b"PLTE", *b"IDAT", *b"IEND", *b"tRNS", *b"acTL", *b"fcTL", *b"fdAT", *b"sRGB",
    *b"gAMA", *b"pHYs", *b"cHRM",
];

/// Tags the HTML sanitizer emits. `br` and `hr` are void.
pub const ALLOWED_TAGS: &[&str] = &[
    "a",
    "b",
    "blockquote",
    "br",
    "code",
    "div",
    "em",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "li",
    "ol",
    "p",
    "pre",
    "rp",
    "rt",
    "ruby",
    "span",
    "strong",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "u",
    "ul",
];

/// Tags whose whole body is dropped up to the matching end tag.
pub const DROP_BODY_TAGS: &[&str] = &[
    "script", "style", "iframe", "object", "svg", "math", "template", "noscript", "textarea",
    "title", "xmp", "noembed", "noframes",
];

const VOID_TAGS: &[&str] = &["br", "hr"];
const BLOCK_TAGS: &[&str] = &[
    "blockquote",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "ol",
    "p",
    "pre",
    "table",
    "tr",
    "ul",
];
const ALLOWED_SCHEMES: &[&str] = &["http://", "https://", "mailto:"];

/// Deepest nesting of emitted elements.
pub const MAX_DEPTH: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SanitizeError {
    PayloadTooLarge { bytes: usize, max: usize },
    InvalidPngSignature,
    TruncatedChunk,
    InvalidChunkType { chunk_type: [u8; 4] },
    BadChunkCrc { chunk_type: [u8; 4] },
    MissingIhdr,
    MissingIend,
    UnknownCriticalChunk { chunk_type: [u8; 4] },
}

impl SanitizeError {
    /// The wire code every host reports for this refusal.
    pub fn code(&self) -> &'static str {
        match self {
            Self::PayloadTooLarge { .. } => "PAYLOAD_TOO_LARGE",
            Self::InvalidPngSignature => "INVALID_PNG_SIGNATURE",
            Self::TruncatedChunk => "TRUNCATED_CHUNK",
            Self::InvalidChunkType { .. } => "INVALID_CHUNK_TYPE",
            Self::BadChunkCrc { .. } => "BAD_CHUNK_CRC",
            Self::MissingIhdr => "MISSING_IHDR",
            Self::MissingIend => "MISSING_IEND",
            Self::UnknownCriticalChunk { .. } => "UNKNOWN_CRITICAL_CHUNK",
        }
    }
}

fn check_cap(len: usize) -> Result<(), SanitizeError> {
    if len > MAX_CLIPBOARD_BYTES {
        return Err(SanitizeError::PayloadTooLarge {
            bytes: len,
            max: MAX_CLIPBOARD_BYTES,
        });
    }
    Ok(())
}

/// Validates and sanitizes a PNG/APNG payload by the rules in the module comment.
pub fn sanitize_png(bytes: &[u8]) -> Result<Vec<u8>, SanitizeError> {
    check_cap(bytes.len())?;
    if bytes.len() < 8 || &bytes[..8] != PNG_SIGNATURE {
        return Err(SanitizeError::InvalidPngSignature);
    }
    let mut out = Vec::with_capacity(bytes.len());
    out.extend_from_slice(PNG_SIGNATURE);
    let mut pos = 8;
    let mut first = true;
    while pos < bytes.len() {
        if bytes.len() - pos < 12 {
            return Err(SanitizeError::TruncatedChunk);
        }
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let chunk_type: [u8; 4] = bytes[pos + 4..pos + 8].try_into().unwrap();
        if len > bytes.len() - pos - 12 {
            return Err(SanitizeError::TruncatedChunk);
        }
        let Some(data_end) = pos.checked_add(8).and_then(|v| v.checked_add(len)) else {
            return Err(SanitizeError::TruncatedChunk);
        };
        if !chunk_type.iter().all(u8::is_ascii_alphabetic) {
            return Err(SanitizeError::InvalidChunkType { chunk_type });
        }
        let expected = u32::from_be_bytes(bytes[data_end..data_end + 4].try_into().unwrap());
        if crc32_ieee(&bytes[pos + 4..data_end]) != expected {
            return Err(SanitizeError::BadChunkCrc { chunk_type });
        }
        if first && chunk_type != *b"IHDR" {
            return Err(SanitizeError::MissingIhdr);
        }
        first = false;
        if ALLOWED_PNG_CHUNKS.contains(&chunk_type) {
            out.extend_from_slice(&bytes[pos..data_end + 4]);
        } else if chunk_type[0].is_ascii_uppercase() {
            return Err(SanitizeError::UnknownCriticalChunk { chunk_type });
        }
        pos = data_end + 4;
        if chunk_type == *b"IEND" {
            return Ok(out);
        }
    }
    Err(if first {
        SanitizeError::MissingIhdr
    } else {
        SanitizeError::MissingIend
    })
}

/// IEEE CRC-32 as PNG chunks carry it.
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc = CRC_TABLE[((crc ^ byte as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

/// The reflected polynomial `0xedb88320` applied to every byte value, built at compile
/// time, so the checksum takes one lookup per byte.
const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

fn is_space(b: u8) -> bool {
    matches!(b, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}

fn escape_into(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\0' => out.push('\u{fffd}'),
            other => out.push(other),
        }
    }
}

/// Decodes numeric character references (`&#106;`, `&#x6a;`, the `;` optional)
/// and `&amp;` `&lt;` `&gt;` `&quot;` `&apos;`; any other `&` stays literal.
fn decode_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    decode_entities_into(&mut out, raw);
    out
}

fn decode_entities_into(out: &mut String, raw: &str) {
    let bytes = raw.as_bytes();
    let mut i = 0;
    let mut run = 0;
    while i < bytes.len() {
        if bytes[i] != b'&' {
            i += 1;
            continue;
        }
        let Some((ch, used)) = entity_at(&bytes[i + 1..]) else {
            i += 1;
            continue;
        };
        out.push_str(&raw[run..i]);
        out.push(ch);
        i += 1 + used;
        run = i;
    }
    out.push_str(&raw[run..]);
}

fn entity_at(rest: &[u8]) -> Option<(char, usize)> {
    for (name, ch) in [
        (&b"amp;"[..], '&'),
        (b"lt;", '<'),
        (b"gt;", '>'),
        (b"quot;", '"'),
        (b"apos;", '\''),
    ] {
        if rest.starts_with(name) {
            return Some((ch, name.len()));
        }
    }
    if rest.first() != Some(&b'#') {
        return None;
    }
    let hex = matches!(rest.get(1), Some(b'x' | b'X'));
    let start = if hex { 2 } else { 1 };
    let radix = if hex { 16 } else { 10 };
    let digits = rest[start..]
        .iter()
        .take_while(|b| (**b as char).is_digit(radix))
        .count();
    if digits == 0 {
        return None;
    }
    let mut value: u32 = 0;
    for &b in &rest[start..start + digits] {
        let d = (b as char).to_digit(radix).unwrap();
        value = value.saturating_mul(radix).saturating_add(d).min(0x11_0000);
    }
    let mut used = start + digits;
    if rest.get(used) == Some(&b';') {
        used += 1;
    }
    let ch = if value == 0 {
        '\u{fffd}'
    } else {
        char::from_u32(value).unwrap_or('\u{fffd}')
    };
    Some((ch, used))
}

/// The `href` value as emitted: decoded, with C0 controls and DEL removed and
/// outer spaces trimmed. `None` unless it begins with an allowed scheme.
fn safe_href(raw: &str) -> Option<String> {
    let decoded: String = decode_entities(raw)
        .chars()
        .filter(|c| !matches!(*c, '\0'..='\x1f' | '\x7f'))
        .collect();
    let value = decoded.trim_matches(' ');
    let lower = value.to_ascii_lowercase();
    ALLOWED_SCHEMES
        .iter()
        .any(|s| lower.starts_with(s))
        .then(|| value.to_string())
}

struct Tag<'a> {
    name: String,
    end: bool,
    href: Option<&'a str>,
}

/// Parses one tag at `bytes[i] == '<'`. `Ok(None)`: a literal `<`. `Err(())`:
/// the tag never closes, so the rest of the input is dropped.
fn parse_tag<'a>(input: &'a str, i: usize) -> Result<Option<(Tag<'a>, usize)>, ()> {
    let bytes = input.as_bytes();
    let mut p = i + 1;
    let end = bytes.get(p) == Some(&b'/');
    if end {
        p += 1;
    }
    if !bytes.get(p).is_some_and(u8::is_ascii_alphabetic) {
        return Ok(None);
    }
    let name_start = p;
    while p < bytes.len() && !is_space(bytes[p]) && bytes[p] != b'/' && bytes[p] != b'>' {
        p += 1;
    }
    let name = input[name_start..p].to_ascii_lowercase();
    let mut href = None;
    loop {
        while p < bytes.len() && (is_space(bytes[p]) || bytes[p] == b'/') {
            p += 1;
        }
        match bytes.get(p) {
            None => return Err(()),
            Some(b'>') => {
                let tag = Tag { name, end, href };
                return Ok(Some((tag, p + 1)));
            }
            _ => {}
        }
        let attr_start = p;
        p += 1;
        while p < bytes.len() && !is_space(bytes[p]) && !matches!(bytes[p], b'/' | b'>' | b'=') {
            p += 1;
        }
        let attr = &input[attr_start..p];
        while p < bytes.len() && is_space(bytes[p]) {
            p += 1;
        }
        let mut value = "";
        if bytes.get(p) == Some(&b'=') {
            p += 1;
            while p < bytes.len() && is_space(bytes[p]) {
                p += 1;
            }
            match bytes.get(p) {
                Some(&q) if q == b'"' || q == b'\'' => {
                    let close = input[p + 1..].find(q as char).ok_or(())?;
                    value = &input[p + 1..p + 1 + close];
                    p += close + 2;
                }
                _ => {
                    let start = p;
                    while p < bytes.len() && !is_space(bytes[p]) && bytes[p] != b'>' {
                        p += 1;
                    }
                    value = &input[start..p];
                }
            }
        }
        if href.is_none() && attr.eq_ignore_ascii_case("href") {
            href = Some(value);
        }
    }
}

/// Byte offset just past the `>` closing `</name …>`, or `None` when the end
/// tag never comes.
fn skip_body(input: &str, from: usize, name: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    let mut p = from;
    while let Some(off) = input[p..].find("</") {
        let at = p + off + 2;
        let after = at + name.len();
        let named = bytes.len() >= after && bytes[at..after].eq_ignore_ascii_case(name.as_bytes());
        if named
            && bytes
                .get(after)
                .is_none_or(|b| is_space(*b) || *b == b'/' || *b == b'>')
        {
            return input[after..].find('>').map(|close| after + close + 1);
        }
        p = at;
    }
    None
}

/// A block separates adjacent runs and each explicit break survives. Omit ruby
/// annotations before decoding entities so escaped brackets always stay text.
pub(crate) fn plain_text(clean: &str) -> String {
    let mut plain = String::new();
    let mut separate = false;
    let mut annotation_depth: usize = 0;
    for part in clean.split('<') {
        let (tag, run) = part.split_once('>').unwrap_or(("", part));
        match tag {
            "rt" | "rp" => annotation_depth += 1,
            "/rt" | "/rp" => annotation_depth = annotation_depth.saturating_sub(1),
            _ => {}
        }
        if annotation_depth > 0 {
            continue;
        }
        let name = tag
            .trim_start_matches('/')
            .split_ascii_whitespace()
            .next()
            .unwrap_or("");
        let line_break = VOID_TAGS.contains(&name);
        if BLOCK_TAGS.contains(&name) {
            separate = !plain.is_empty() && !plain.ends_with('\n');
        }
        if run.is_empty() && !line_break {
            continue;
        }
        if separate {
            plain.push('\n');
            separate = false;
        }
        if line_break {
            plain.push('\n');
        }
        decode_entities_into(&mut plain, run);
    }
    plain
}

/// Rebuilds clipboard HTML from the allowlist in the module comment.
pub fn sanitize_html(input: &str) -> Result<String, SanitizeError> {
    check_cap(input.len())?;
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut open: Vec<&'static str> = Vec::new();
    let mut i = 0;
    let mut text_start = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        escape_into(&mut out, &decode_entities(&input[text_start..i]));
        let next = match bytes.get(i + 1) {
            Some(b'!') if input[i..].starts_with("<!--") => {
                input[i + 4..].find("-->").map(|end| i + 4 + end + 3)
            }
            Some(b'!' | b'?') => input[i..].find('>').map(|end| i + end + 1),
            _ => match parse_tag(input, i) {
                Ok(Some((tag, after))) => emit_tag(input, &mut out, &mut open, tag, after),
                Ok(None) => {
                    out.push_str("&lt;");
                    Some(i + 1)
                }
                Err(()) => None,
            },
        };
        let Some(next) = next else {
            text_start = bytes.len();
            break;
        };
        i = next;
        text_start = next;
    }
    escape_into(&mut out, &decode_entities(&input[text_start..]));
    while let Some(name) = open.pop() {
        out.push_str("</");
        out.push_str(name);
        out.push('>');
    }
    Ok(out)
}

/// Emits an allowed tag and answers where scanning resumes (`None`: drop the rest).
fn emit_tag(
    input: &str,
    out: &mut String,
    open: &mut Vec<&'static str>,
    tag: Tag<'_>,
    after: usize,
) -> Option<usize> {
    if !tag.end && DROP_BODY_TAGS.contains(&tag.name.as_str()) {
        return skip_body(input, after, &tag.name);
    }
    let Some(&name) = ALLOWED_TAGS.iter().find(|t| **t == tag.name) else {
        return Some(after);
    };
    let void = VOID_TAGS.contains(&name);
    if tag.end {
        if let Some(at) = open.iter().rposition(|t| *t == name) {
            for closed in open.drain(at..).rev() {
                out.push_str("</");
                out.push_str(closed);
                out.push('>');
            }
        }
        return Some(after);
    }
    if !void && open.len() >= MAX_DEPTH {
        return Some(after);
    }
    out.push('<');
    out.push_str(name);
    if let Some(href) = tag.href.filter(|_| name == "a").and_then(safe_href) {
        out.push_str(" href=\"");
        escape_into(out, &href);
        out.push('"');
    }
    out.push('>');
    if !void {
        open.push(name);
    }
    Some(after)
}
