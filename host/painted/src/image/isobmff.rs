//! ISO-BMFF `ftyp` classification (ISO/IEC 14496-12 §4.3) for Android's platform decoders:
//! HEIF (API 28+; ISO/IEC 23008-12:2022 §10.2–10.3, B.4) and AVIF (API 31+; AVIF v1.1.0 §7).
use std::io::{Read, Seek, SeekFrom};

pub(super) const MAX_FTYP_BYTES: u64 = 4096;

/// `(brand, min_android_api, is_sequence)`; higher `min_api` gives AVIF precedence over HEIF.
const BRANDS: [(&[u8; 4], i32, bool); 12] = [
    (b"avif", 31, false),
    (b"avis", 31, true),
    (b"heic", 28, false),
    (b"heix", 28, false),
    (b"heim", 28, false),
    (b"heis", 28, false),
    (b"mif1", 28, false),
    (b"hevc", 28, true),
    (b"hevx", 28, true),
    (b"hevm", 28, true),
    (b"hevs", 28, true),
    (b"msf1", 28, true),
];

/// Classify a whole leading `ftyp` box within `MAX_FTYP_BYTES`; reads nothing past it.
/// Returns `(min_android_api, is_sequence, ftyp_end)`.
pub(super) fn sniff(head: &[u8], r: &mut (impl Read + Seek), len: u64) -> Option<(i32, bool, u64)> {
    if head.len() < 16 || &head[4..8] != b"ftyp" {
        return None;
    }
    let (hdr, ftyp_end) = match u32::from_be_bytes(head[..4].try_into().ok()?) {
        0 => (8usize, len),
        1 if head.len() >= 24 => (16, u64::from_be_bytes(head[8..16].try_into().ok()?)),
        1 => return None,
        n => (8, u64::from(n)),
    };
    let start = hdr + 8;
    let compat_len = usize::try_from(ftyp_end.checked_sub(start as u64)?).ok()?;
    if ftyp_end > len || ftyp_end > MAX_FTYP_BYTES || !compat_len.is_multiple_of(4) {
        return None;
    }
    let mut buf = [0u8; MAX_FTYP_BYTES as usize];
    let compat = if ftyp_end <= head.len() as u64 {
        &head[start..ftyp_end as usize]
    } else {
        r.seek(SeekFrom::Start(start as u64)).ok()?;
        r.read_exact(&mut buf[..compat_len]).ok()?;
        &buf[..compat_len]
    };
    let (mut min_api, mut sequence) = (0, false);
    for w in [&head[hdr..hdr + 4], compat]
        .into_iter()
        .flat_map(|s| s.as_chunks::<4>().0)
    {
        if let Some(&(_, api, seq)) = BRANDS.iter().find(|(b, _, _)| *b == w) {
            min_api = min_api.max(api);
            sequence |= seq;
        }
    }
    (min_api > 0).then_some((min_api, sequence, ftyp_end))
}
