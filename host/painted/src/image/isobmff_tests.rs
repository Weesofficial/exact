use super::super::allocation_tests::measure_allocations;
use super::super::png_decode::{self, DecodePlan};
use super::{inspect_isobmff_with, isobmff, InspectBacking, InspectInput};
use exact_raster::{PixelSize, Refusal, MAX_SOURCE_PIXELS, SESSION_BYTES};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::Arc;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn ftyp_box(major: &[u8; 4], compat: &[&[u8; 4]]) -> Vec<u8> {
    let size = (16 + compat.len() * 4) as u32;
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(b"ftyp");
    out.extend_from_slice(major);
    out.extend_from_slice(&0u32.to_be_bytes());
    for b in compat {
        out.extend_from_slice(*b);
    }
    out
}

fn sniff_bytes(data: &[u8]) -> Option<(i32, bool, u64)> {
    let head = &data[..data.len().min(33)];
    let mut cur = Cursor::new(data);
    isobmff::sniff(head, &mut cur, data.len() as u64)
}

#[test]
fn sniff_classifies_every_brand_and_ignores_boxes_after_ftyp() {
    let cases: [(&[u8; 4], i32, bool); 12] = [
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
    for (brand, want_api, want_seq) in cases {
        // Major brand with zero compatible brands (16-byte ftyp).
        let bare = ftyp_box(brand, &[]);
        assert_eq!(
            sniff_bytes(&bare),
            Some((want_api, want_seq, 16)),
            "{brand:?}"
        );

        // Compatible brand past the 33-byte head prefix.
        let long = ftyp_box(
            b"isom",
            &[b"iso2", b"mp41", b"miaf", b"XXXX", b"YYYY", brand],
        );
        assert!(long.len() > 33);
        assert_eq!(
            sniff_bytes(&long),
            Some((want_api, want_seq, long.len() as u64)),
            "compat {brand:?}"
        );
    }

    // AVIF wins whenever both HEIF and AVIF brands appear (including past byte 33).
    assert_eq!(
        sniff_bytes(&ftyp_box(b"mif1", &[b"heic", b"avif"])),
        Some((31, false, 24))
    );
    assert_eq!(
        sniff_bytes(&ftyp_box(b"avif", &[b"mif1", b"miaf"])),
        Some((31, false, 24))
    );
    assert_eq!(
        sniff_bytes(&ftyp_box(
            b"mif1",
            &[b"iso2", b"mp41", b"miaf", b"XXXX", b"avis"]
        )),
        Some((31, true, 36))
    );
    assert_eq!(
        sniff_bytes(&ftyp_box(b"msf1", &[b"avif"])),
        Some((31, true, 20))
    );

    // 64-bit largesize (size32 == 1) and size32 == 0 (box to EOF within MAX_FTYP_BYTES).
    let mut large = Vec::new();
    large.extend_from_slice(&1u32.to_be_bytes());
    large.extend_from_slice(b"ftyp");
    large.extend_from_slice(&28u64.to_be_bytes());
    large.extend_from_slice(b"mif1");
    large.extend_from_slice(&0u32.to_be_bytes());
    large.extend_from_slice(b"heic");
    large.extend_from_slice(b"free");
    assert_eq!(sniff_bytes(&large), Some((28, false, 28)));

    let mut to_eof = ftyp_box(b"heic", &[b"mif1"]);
    to_eof[0..4].copy_from_slice(&0u32.to_be_bytes());
    assert_eq!(sniff_bytes(&to_eof), Some((28, false, to_eof.len() as u64)));

    // Exact MAX_FTYP_BYTES succeeds; one brand larger is refused as not this format.
    let at_cap_compat = vec![b"miaf"; (isobmff::MAX_FTYP_BYTES as usize - 16) / 4];
    let mut at_cap = ftyp_box(b"heic", &at_cap_compat);
    assert_eq!(at_cap.len() as u64, isobmff::MAX_FTYP_BYTES);
    assert_eq!(
        sniff_bytes(&at_cap),
        Some((28, false, isobmff::MAX_FTYP_BYTES))
    );
    at_cap.extend_from_slice(b"miaf");
    let over_sz = at_cap.len() as u32;
    at_cap[0..4].copy_from_slice(&over_sz.to_be_bytes());
    assert_eq!(sniff_bytes(&at_cap), None);

    // A legal 256 KiB `free` box immediately after `ftyp` (or appended to a fixture)
    // is never read during classification.
    let root = repo_root();
    for (rel, want_api) in [
        ("scripts/fixtures/picker/photo.heic", 28),
        ("apps/ui-gallery/assets/drag-photo.heic", 28),
        ("apps/ui-gallery/assets/p3.heic", 28),
        ("apps/ui-gallery/assets/pq.heic", 28),
        ("apps/ui-gallery/assets/hlg.heic", 28),
        ("apps/ui-gallery/assets/gainmap-iso.heic", 28),
        (
            "host/apple/tests/ExactKitTests/ColorFixtures/gainmap-orient6.heic",
            28,
        ),
        ("apps/ui-gallery/assets/pq.avif", 31),
    ] {
        let mut bytes = std::fs::read(root.join(rel)).unwrap();
        let ftyp_end = u32::from_be_bytes(bytes[0..4].try_into().unwrap()) as u64;
        assert_eq!(
            sniff_bytes(&bytes),
            Some((want_api, false, ftyp_end)),
            "{rel}"
        );

        // Appended 256 KiB `free` box.
        let free_len = (256 * 1024 + 8) as u32;
        bytes.extend_from_slice(&free_len.to_be_bytes());
        bytes.extend_from_slice(b"free");
        bytes.resize(bytes.len() + 256 * 1024, 0);
        assert_eq!(
            sniff_bytes(&bytes),
            Some((want_api, false, ftyp_end)),
            "{rel} + free"
        );
    }

    // `free` box right after `ftyp`, before `meta`.
    let mut with_free = ftyp_box(b"heic", &[b"mif1"]);
    let ftyp_len = with_free.len() as u64;
    with_free.extend_from_slice(&((256 * 1024 + 8) as u32).to_be_bytes());
    with_free.extend_from_slice(b"free");
    with_free.resize(with_free.len() + 256 * 1024, 0);
    assert_eq!(sniff_bytes(&with_free), Some((28, false, ftyp_len)));
}

#[test]
fn sniff_rejects_truncated_malformed_and_non_image_ftyp() {
    // Non-image ISO-BMFF (MP4 / QuickTime) and other formats.
    assert_eq!(sniff_bytes(&ftyp_box(b"isom", &[b"iso2", b"mp41"])), None);
    assert_eq!(sniff_bytes(&ftyp_box(b"mp42", &[b"isom"])), None);
    assert_eq!(sniff_bytes(b"\x89PNG\r\n\x1a\n0000IHDR0000"), None);
    assert_eq!(sniff_bytes(b"\xFF\xD8\xFF\xE00000000000000000"), None);

    // Truncated `ftyp`: declared 24 bytes, only 23 available.
    let valid24 = ftyp_box(b"heic", &[b"mif1", b"miaf"]);
    assert_eq!(valid24.len(), 24);
    assert_eq!(sniff_bytes(&valid24[..23]), None);

    // Truncated `ftyp` past 33-byte head: declared 48 bytes, only 43 available.
    let valid48 = ftyp_box(
        b"mif1",
        &[
            b"a000", b"b000", b"c000", b"avif", b"e000", b"f000", b"g000", b"h000",
        ],
    );
    assert_eq!(valid48.len(), 48);
    assert_eq!(sniff_bytes(&valid48[..43]), None);

    // Shorter than minimum 16-byte `ftyp`.
    assert_eq!(sniff_bytes(&valid24[..15]), None);
    assert_eq!(sniff_bytes(&valid24[..12]), None);

    // Declared size < 16 or unaligned (not a multiple of 4).
    let mut bad_small = valid24.clone();
    bad_small[0..4].copy_from_slice(&12u32.to_be_bytes());
    assert_eq!(sniff_bytes(&bad_small), None);

    let mut bad_align = valid24.clone();
    bad_align[0..4].copy_from_slice(&21u32.to_be_bytes());
    assert_eq!(sniff_bytes(&bad_align), None);

    // 64-bit largesize: short head (<24), largesize < 24, largesize > len.
    let mut bad_large = Vec::new();
    bad_large.extend_from_slice(&1u32.to_be_bytes());
    bad_large.extend_from_slice(b"ftyp");
    bad_large.extend_from_slice(&24u64.to_be_bytes());
    bad_large.extend_from_slice(b"heic");
    assert_eq!(sniff_bytes(&bad_large), None); // only 20 bytes
    bad_large.extend_from_slice(&0u32.to_be_bytes()); // now 24 bytes -> valid
    assert_eq!(sniff_bytes(&bad_large), Some((28, false, 24)));
    bad_large[8..16].copy_from_slice(&20u64.to_be_bytes()); // < 24
    assert_eq!(sniff_bytes(&bad_large), None);
    bad_large[8..16].copy_from_slice(&32u64.to_be_bytes()); // > len
    assert_eq!(sniff_bytes(&bad_large), None);

    // Underlying reader EOF shorter than declared `encoded_bytes` for >33-byte ftyp.
    let long = ftyp_box(b"mif1", &[b"iso2", b"mp41", b"miaf", b"XXXX", b"heic"]);
    assert_eq!(long.len(), 36);
    let mut short_reader = Cursor::new(&long[..34]);
    assert_eq!(isobmff::sniff(&long[..33], &mut short_reader, 36), None);
}

#[test]
fn inspect_routes_api_levels_validates_dimensions_and_matches_jpeg_planning() {
    let root = repo_root();
    let heic = std::fs::read(
        root.join("host/apple/tests/ExactKitTests/ColorFixtures/gainmap-orient6.heic"),
    )
    .unwrap();
    let avif = std::fs::read(root.join("apps/ui-gallery/assets/pq.avif")).unwrap();

    // API gating: HEIF admitted on API >= 28; AVIF refused below API 31 without calling probe.
    let mut probed = false;
    let res = inspect_isobmff_with(
        &avif[..33],
        &mut Cursor::new(&avif),
        avif.len() as u64,
        30,
        |_| {
            probed = true;
            Some((256, 64, false))
        },
    );
    assert_eq!(res.unwrap_err(), Refusal::DecodeFailed);
    assert!(!probed, "AVIF below API 31 must not invoke decoder");

    let avif_ok = inspect_isobmff_with(
        &avif[..33],
        &mut Cursor::new(&avif),
        avif.len() as u64,
        31,
        |backing| {
            let InspectBacking::Bytes(bytes) = backing else {
                panic!("cursor must borrow bytes");
            };
            assert_eq!(bytes.as_ptr(), avif.as_ptr());
            assert_eq!(bytes, avif.as_slice());
            Some((256, 64, false))
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        avif_ok.metadata.natural,
        PixelSize {
            width: 256,
            height: 64
        }
    );
    assert!(!avif_ok.animated);

    // HEIF on API 29 succeeds and borrows exact full bytes (including trailing `free` box) without copying.
    let mut heic_with_free = heic.clone();
    heic_with_free.extend_from_slice(&((256 * 1024 + 8) as u32).to_be_bytes());
    heic_with_free.extend_from_slice(b"free");
    heic_with_free.resize(heic_with_free.len() + 256 * 1024, 0);
    let (heif_ok, peak, _) = measure_allocations(|| {
        inspect_isobmff_with(
            &heic_with_free[..33],
            &mut Cursor::new(&heic_with_free),
            heic_with_free.len() as u64,
            29,
            |backing| {
                let InspectBacking::Bytes(bytes) = backing else {
                    panic!("cursor must borrow bytes");
                };
                assert_eq!(bytes.as_ptr(), heic_with_free.as_ptr());
                assert_eq!(bytes.len(), heic_with_free.len());
                Some((64, 256, false))
            },
        )
        .unwrap()
        .unwrap()
    });
    assert_eq!(
        peak, 0,
        "in-memory ISO-BMFF inspection must allocate nothing"
    );
    assert_eq!(
        heif_ok.metadata.natural,
        PixelSize {
            width: 64,
            height: 256
        }
    );
    assert_eq!(heif_ok.orientation, 1);
    assert!(!heif_ok.animated);

    // Sequence brand or decoder `animated == true` marks the header animated.
    let seq = ftyp_box(b"msf1", &[b"heic"]);
    let seq_h = inspect_isobmff_with(&seq, &mut Cursor::new(&seq), seq.len() as u64, 35, |_| {
        Some((320, 240, false))
    })
    .unwrap()
    .unwrap();
    assert!(seq_h.animated);

    let anim_h = inspect_isobmff_with(
        &heic[..33],
        &mut Cursor::new(&heic),
        heic.len() as u64,
        35,
        |_| Some((64, 256, true)),
    )
    .unwrap()
    .unwrap();
    assert!(anim_h.animated);

    // Decoder failure and invalid / oversized dimensions return standard Refusal values.
    assert_eq!(
        inspect_isobmff_with(
            &heic[..33],
            &mut Cursor::new(&heic),
            heic.len() as u64,
            35,
            |_| None
        )
        .unwrap_err(),
        Refusal::DecodeFailed
    );
    assert_eq!(
        inspect_isobmff_with(
            &heic[..33],
            &mut Cursor::new(&heic),
            heic.len() as u64,
            35,
            |_| { Some((0, 100, false)) }
        )
        .unwrap_err(),
        Refusal::InvalidDimensions
    );
    let over = (MAX_SOURCE_PIXELS as f64).sqrt().ceil() as u32 + 1;
    assert_eq!(
        inspect_isobmff_with(
            &heic[..33],
            &mut Cursor::new(&heic),
            heic.len() as u64,
            35,
            |_| { Some((over, over, false)) }
        )
        .unwrap_err(),
        Refusal::SourcePixels
    );

    // Non-image falls through cleanly (`Ok(None)`).
    let mp4 = ftyp_box(b"isom", &[b"mp42"]);
    assert!(
        inspect_isobmff_with(&mp4, &mut Cursor::new(&mp4), mp4.len() as u64, 35, |_| {
            panic!("non-image must not probe")
        })
        .unwrap()
        .is_none()
    );

    // Planning parity: build the HEIF plan from the inspected header (not a hand-built
    // Header::platform) and compare it against a real JPEG inspected through png_decode::inspect.
    let mut jpeg = Vec::new();
    jpeg.extend_from_slice(&[0xFF, 0xD8]);
    // SOF0 4032x3024, 3 components.
    jpeg.extend_from_slice(&[
        0xFF, 0xC0, 0x00, 0x11, 0x08, 0x0B, 0xD0, 0x0F, 0xC0, 0x03, 0x01, 0x22, 0x00, 0x02, 0x11,
        0x01, 0x03, 0x11, 0x01,
    ]);
    // Single-scan SOS with all 3 components + EOI, padded to match `heic.len()`.
    jpeg.extend_from_slice(&[
        0xFF, 0xDA, 0x00, 0x0C, 0x03, 0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3F, 0x00,
    ]);
    jpeg.resize(heic.len().max(jpeg.len() + 2) - 2, 0);
    jpeg.extend_from_slice(&[0xFF, 0xD9]);
    let mut heic_same_len = heic.clone();
    heic_same_len.resize(jpeg.len(), 0);
    let inspected_heif = inspect_isobmff_with(
        &heic_same_len[..33],
        &mut Cursor::new(&heic_same_len),
        heic_same_len.len() as u64,
        35,
        |_| Some((4032, 3024, false)),
    )
    .unwrap()
    .unwrap();
    let inspected_jpeg = png_decode::inspect(&mut Cursor::new(&jpeg), jpeg.len() as u64).unwrap();
    let heif_plan = DecodePlan::new(inspected_heif, (504, 378)).unwrap();
    let jpeg_plan = DecodePlan::new(inspected_jpeg, (504, 378)).unwrap();
    assert_eq!(heif_plan.pixels, jpeg_plan.pixels);
    #[cfg(target_os = "android")]
    assert_eq!(heif_plan.cost, jpeg_plan.cost);

    // Non-Android hosts leave HEIC/AVIF inspection unchanged (`Refusal::DecodeFailed`).
    #[cfg(not(target_os = "android"))]
    for data in [&heic, &avif] {
        let mut cur = Cursor::new(data.as_slice());
        assert_eq!(
            png_decode::inspect(&mut cur, data.len() as u64).unwrap_err(),
            Refusal::DecodeFailed
        );
    }
}

/// Reader wrapper that counts bytes read and exposes no fd or byte-slice backing.
struct CountingReader<R> {
    inner: R,
    read_bytes: u64,
}
impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read_bytes += n as u64;
        Ok(n)
    }
}
impl<R: Seek> Seek for CountingReader<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}
impl<R: Read + Seek> InspectInput for CountingReader<R> {}

#[test]
fn padded_40_mib_heic_inspects_zero_copy_by_fd_or_borrowed_slice_and_never_copies_unbacked() {
    use std::io::Write;

    // 40-byte ftyp (> 33-byte head prefix) followed by a 40 MiB `free` padding box,
    // exceeding the 32 MiB SESSION_BYTES budget before decode admission.
    let ftyp = ftyp_box(
        b"mif1",
        &[b"iso2", b"mp41", b"miaf", b"XXXX", b"YYYY", b"heic"],
    );
    assert_eq!(ftyp.len(), 40);
    let total_len: u64 = 40 * 1024 * 1024 + ftyp.len() as u64;
    assert!(total_len > SESSION_BYTES);

    // 1. Picked/disk file: passed to Android by descriptor at offset 0 with zero heap allocation.
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let path = std::env::temp_dir().join(format!(
            "exact-heif-40mib-{}-{:?}.heic",
            std::process::id(),
            std::thread::current().id()
        ));
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(&ftyp).unwrap();
        let free_size = (total_len - ftyp.len() as u64) as u32;
        f.write_all(&free_size.to_be_bytes()).unwrap();
        f.write_all(b"free").unwrap();
        f.set_len(total_len).unwrap();
        drop(f);

        let mut file = std::fs::File::open(&path).unwrap();
        let expected_fd = file.as_raw_fd();
        let mut head = [0u8; 33];
        file.read_exact(&mut head).unwrap();
        let (header, peak, _) = measure_allocations(|| {
            inspect_isobmff_with(&head, &mut file, total_len, 35, |backing| {
                let InspectBacking::Fd(fd) = backing else {
                    panic!("File must pass fd backing");
                };
                assert_eq!(fd, expected_fd);
                Some((4032, 3024, false))
            })
            .unwrap()
            .unwrap()
        });
        assert_eq!(peak, 0, "file-backed HEIC inspection must allocate nothing");
        // Descriptor must have been rewound to offset 0 for AImageDecoder_createFromFd / Legacy.
        assert_eq!(file.stream_position().unwrap(), 0);
        assert_eq!(header.metadata.header_bytes, 40);
        assert_eq!(header.metadata.encoded_bytes, total_len);
        // Planning enforces SESSION_BYTES before any 40 MiB buffer is ever allocated.
        let plan = DecodePlan::new(header, (200, 150)).unwrap();
        assert!(plan.peak_bytes() > SESSION_BYTES);
        drop(file);
        let _ = std::fs::remove_file(&path);
    }

    // 2. Already-in-memory Arc<[u8]>: borrowed in place with zero extra allocation.
    let mut mem = vec![0u8; total_len as usize];
    mem[..ftyp.len()].copy_from_slice(&ftyp);
    let free_size = (total_len - ftyp.len() as u64) as u32;
    mem[ftyp.len()..ftyp.len() + 4].copy_from_slice(&free_size.to_be_bytes());
    mem[ftyp.len() + 4..ftyp.len() + 8].copy_from_slice(b"free");
    let arc: Arc<[u8]> = Arc::from(mem);
    let mut cursor = Cursor::new(arc.clone());
    let mut head = [0u8; 33];
    cursor.read_exact(&mut head).unwrap();
    let (header, peak, _) = measure_allocations(|| {
        inspect_isobmff_with(&head, &mut cursor, total_len, 35, |backing| {
            let InspectBacking::Bytes(slice) = backing else {
                panic!("Cursor<Arc<[u8]>> must borrow bytes");
            };
            assert_eq!(slice.as_ptr(), arc.as_ptr());
            assert_eq!(slice.len() as u64, total_len);
            Some((4032, 3024, false))
        })
        .unwrap()
        .unwrap()
    });
    assert_eq!(
        peak, 0,
        "borrowed-slice HEIC inspection must allocate nothing"
    );
    assert_eq!(header.metadata.header_bytes, 40);

    // 3. Unbacked Read+Seek: never copies 40 MiB, reads only the trailing ftyp bytes, and refuses.
    let mut counting = CountingReader {
        inner: Cursor::new(arc.as_ref()),
        read_bytes: 0,
    };
    let mut head = [0u8; 33];
    counting.read_exact(&mut head).unwrap();
    let before = counting.read_bytes;
    let (res, peak, _) = measure_allocations(|| {
        inspect_isobmff_with(&head, &mut counting, total_len, 35, |_| {
            panic!("unbacked reader must not invoke probe")
        })
    });
    assert_eq!(res.unwrap_err(), Refusal::DecodeFailed);
    assert_eq!(peak, 0, "unbacked reader must not allocate");
    assert!(
        counting.read_bytes - before <= 40,
        "must read only ftyp, read {} bytes",
        counting.read_bytes - before
    );
}
