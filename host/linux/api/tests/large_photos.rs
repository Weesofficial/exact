//! A JPEG above four megapixels, reduced while it decodes (LLP 1231.000 D3).
#[path = "../../tests/photos/large.rs"]
mod large;
use exact_linux_api::{copied_png, own_still, raster, still, Images, Raster, Still};
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::ImageDecoder;
use large::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

/// Counts the bytes that the decoder and its threads hold.
struct Counted;
static HELD: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// The tests of this file share the counts.
static ONE: Mutex<()> = Mutex::new(());

unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        PEAK.fetch_max(
            HELD.fetch_add(layout.size(), Relaxed) + layout.size(),
            Relaxed,
        );
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Relaxed);
        System.dealloc(at, layout)
    }
}

#[global_allocator]
static COUNTED: Counted = Counted;

fn peak<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let before = HELD.load(Relaxed);
    PEAK.store(before, Relaxed);
    let result = run();
    (result, PEAK.load(Relaxed) - before)
}

fn size(still: &Still) -> (u32, u32) {
    (still.raster.width, still.raster.height)
}

#[test]
fn seeded_a_large_jpeg_is_upright_and_as_small_as_its_box_allows() {
    let _one = ONE.lock();
    let photo = jpeg(4000, 3000);
    assert!(raster(&photo).is_err());
    for (orientation, corners) in (1..).zip(TURNED) {
        let upright = |(w, h)| if orientation > 4 { (h, w) } else { (w, h) };
        let bytes = turned(&photo, orientation);
        let got = still(&bytes, upright((800, 600))).unwrap();
        assert_eq!(got.natural, upright((4000, 3000)), "{orientation}");
        assert_eq!(size(&got), upright((1000, 750)), "{orientation}");
        assert!(got.more);
        let (w, h) = size(&got);
        let ends = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
        for ((x, y), corner) in ends.into_iter().zip(corners) {
            let at = ((y * w + x) * 4) as usize;
            let pixel = [0, 1, 2].map(|i| got.raster.rgba[at + i]);
            assert!(near(pixel, corner), "{orientation} at {x},{y}: {pixel:?}");
        }
    }
    let step = |cover| size(&still(&photo, cover).unwrap());
    assert_eq!(step((500, 375)), (500, 375));
    assert_eq!(step((501, 1)), (1000, 750));
    assert_eq!(step((1, 751)), (2000, 1500));
    let most = still(&photo, (u32::MAX, u32::MAX)).unwrap();
    assert_eq!((size(&most), most.more), ((2000, 1500), false));
    // The app's own picture can still be whole.
    let whole = own_still(&photo, (4000, 3000)).unwrap();
    assert_eq!((size(&whole), whole.more), ((4000, 3000), false));
    assert!(own_still(&photo, (800, 600)).unwrap().more);
}

#[test]
fn seeded_a_reduced_decode_never_holds_the_frame() {
    let _one = ONE.lock();
    const MIB: usize = 1 << 20;
    let photo = jpeg(4000, 3000);
    // In RGBA the whole picture takes 46 MiB.
    let (got, held) = peak(|| still(&photo, (800, 600)).unwrap());
    assert_eq!(size(&got), (1000, 750));
    eprintln!("12 megapixels for 800 x 600: {held} bytes");
    assert!(held < 16 * MIB, "{held}");
    let (refused, held) = peak(|| still(&framed(&photo, 0xc2, 4000, 3000), (1, 1)));
    assert!(refused.is_err());
    assert!(
        held < photo.len() + MIB,
        "a refusal decodes nothing: {held}"
    );
}

#[test]
fn seeded_a_refusal_names_the_limit() {
    let _one = ONE.lock();
    let photo = jpeg(64, 64);
    let reason = |bytes: &[u8]| still(bytes, (1, 1)).err().unwrap();
    let wide = reason(&framed(&photo, 0xc0, 8192, 8193));
    assert!(wide.contains("8192 by 8193") && wide.contains("64 megapixels"));
    let progressive = reason(&framed(&photo, 0xc2, 4000, 3000));
    assert!(progressive.contains("4 megapixels for a progressive"));
    let long = reason(&framed(&photo, 0xc2, 9000, 100));
    assert!(long.contains("9000 by 100") && long.contains("8192 on a side"));
    let heavy = reason(&framed(&padded(&photo, 9 << 20), 0xc2, 64, 64));
    assert!(heavy.contains("8 MiB") && !heavy.contains("megapixels"));
    let own = own_still(&framed(&photo, 0xc2, 6000, 4000), (1, 1)).err();
    assert!(own.unwrap().contains("16 megapixels for a progressive"));
    assert!(reason(&vec![0; (32 << 20) + 1]).contains("32 MiB"));
    let large = jpeg(4000, 3000);
    assert!(still(&large[..large.len() / 2], (1, 1)).is_err());
    // What a phone appends is no damage.
    let mut trailed = large.clone();
    trailed.extend(b"a phone's own records");
    assert!(still(&trailed, (1, 1)).is_ok());
    let own = own_still(&trailed, (4000, 3000)).unwrap();
    assert_eq!(size(&own), (4000, 3000));
}

#[test]
fn seeded_a_small_picture_has_the_same_pixels_as_before() {
    let _one = ONE.lock();
    let photo = turned(&jpeg(400, 300), 6);
    let before = raster(&photo).unwrap();
    let got = still(&photo, (10, 10)).unwrap();
    assert!(got.raster.rgba == before.rgba);
    assert_eq!((got.natural, got.more), ((300, 400), false));
    // A camera appends its records, or a second picture with an end of its own.
    for records in [b"a camera's own records".to_vec(), jpeg(8, 8)] {
        let trailed = [&photo[..], &records].concat();
        assert!(raster(&trailed).unwrap().rgba == before.rgba);
        assert!(own_still(&trailed, (10, 10)).unwrap().raster.rgba == before.rgba);
    }
}

#[test]
fn seeded_a_picture_is_averaged_down_to_its_box() {
    let _one = ONE.lock();
    let whole = |width: u32, height: u32, rgba: Vec<u8>| Still {
        natural: (width, height),
        raster: Raster {
            width,
            height,
            rgba,
        },
        more: false,
        large: false,
    };
    // Red and blue by turns, and the last column and row stand alone.
    let turns = |w: u32, h: u32| {
        let color = |at: u32| [[200, 0, 0, 255], [0, 0, 100, 255]][(at % 2) as usize];
        (0..h)
            .flat_map(|y| (0..w).flat_map(move |x| color(x + y)))
            .collect()
    };
    let got = whole(5, 3, turns(5, 3)).fitted((2, 1));
    assert_eq!((size(&got), got.natural, got.more), ((3, 2), (5, 3), true));
    let (mixed, red) = ([100, 0, 50, 255], [200, 0, 0, 255]);
    let expected = [mixed, mixed, mixed, mixed, mixed, red].concat();
    assert_eq!(got.raster.rgba, expected);
    // The color behind a clear pixel does not show.
    let got = whole(
        2,
        2,
        [[9, 8, 7, 255], [255, 255, 255, 0]].concat().repeat(2),
    )
    .fitted((1, 1));
    assert_eq!(got.raster.rgba, [9, 8, 7, 128]);
    for (cover, expected) in [
        ((232, 309), (300, 400)),
        ((300, 400), (300, 400)),
        ((301, 400), (450, 600)),
        // The height follows from the width, or the other way around.
        ((232, 0), (300, 400)),
        ((0, 100), (75, 100)),
        ((38, 48), (57, 75)),
        ((1, 1), (8, 10)),
        ((900, 1), (900, 1200)),
        ((2000, 2000), (900, 1200)),
        ((0, 0), (900, 1200)),
        ((u32::MAX, u32::MAX), (900, 1200)),
    ] {
        let got = whole(900, 1200, vec![7; 900 * 1200 * 4]).fitted(cover);
        assert_eq!(size(&got), expected, "{cover:?}");
        assert_eq!(got.more, expected != (900, 1200), "{cover:?}");
        assert!(got.raster.rgba.iter().all(|&byte| byte == 7), "{cover:?}");
    }
}

#[test]
fn a_photo_has_the_pixels_of_its_file() {
    let _one = ONE.lock();
    let photo = |w: u32, h: u32| {
        let at = |x: u32, y: u32| [x * y, x * 7 + y, (x ^ y) * 3].map(|c| c as u8);
        let mut bytes = Vec::new();
        image::RgbImage::from_fn(w, h, |x, y| image::Rgb(at(x, y)))
            .write_with_encoder(JpegEncoder::new(&mut bytes))
            .unwrap();
        bytes
    };
    for photo in [photo(333, 219), turned(&photo(64, 48), 5), photo(7, 3)] {
        let mut decoder = JpegDecoder::new(std::io::Cursor::new(&photo)).unwrap();
        let turn = decoder.orientation().unwrap();
        let mut expected = image::DynamicImage::from_decoder(decoder).unwrap();
        expected.apply_orientation(turn);
        let got = own_still(&photo, (u32::MAX, u32::MAX)).unwrap().raster;
        assert_eq!(
            (got.width, got.height),
            (expected.width(), expected.height())
        );
        assert!(got.rgba == expected.into_rgba8().into_raw());
    }
}

#[test]
fn seeded_the_end_of_a_thumbnail_is_not_the_end_of_the_photo() {
    let _one = ONE.lock();
    for (w, h) in [(400, 300), (4000, 3000)] {
        let photo = previewed(&jpeg(w, h), &jpeg(16, 16));
        assert!(still(&photo, (80, 60)).is_ok());
        for cut in [photo.len() * 2 / 3, photo.len() - 2] {
            let refused = still(&photo[..cut], (80, 60)).err();
            assert_eq!(
                refused.as_deref(),
                Some("the JPEG is incomplete"),
                "{w} {cut}"
            );
        }
    }
}

#[test]
fn a_png_is_checked_for_a_copy_row_by_row() {
    let _one = ONE.lock();
    // In RGB the whole picture takes 34 MiB.
    let (w, h) = (4000, 3000);
    let upright = png(w, h, 1);
    let (copied, held) = peak(|| copied_png(&upright).unwrap());
    assert!(*copied == *upright);
    assert!(held < 1 << 20, "{held}");
    // Damage in the last rows, and an end that is missing, are still found.
    let end = upright.len() - 12;
    for damaged in [&upright[..end], &upright[..end - 20]] {
        assert!(copied_png(damaged).is_err());
    }
}

/// Chromium and Firefox turn a PNG only if its EXIF data comes before its pixels.
#[test]
fn a_png_with_its_orientation_after_the_pixels_stays_as_it_is() {
    let _one = ONE.lock();
    let before = png(40, 30, 6);
    let turned = raster(&before).unwrap();
    assert_eq!((turned.width, turned.height), (30, 40));
    // The signature and the header take 33 bytes, the EXIF chunk 38 and the end 12.
    let (start, rest) = before.split_at(33);
    let (exif, rest) = rest.split_at(38);
    let (pixels, end) = rest.split_at(rest.len() - 12);
    assert_eq!(&exif[4..8], b"eXIf");
    let after = [start, pixels, exif, end].concat();
    let plain = raster(&png(40, 30, 1)).unwrap();
    let shown = raster(&after).unwrap();
    assert_eq!((shown.width, shown.height), (40, 30));
    assert!(shown.rgba == plain.rgba);
    assert!(*copied_png(&after).unwrap() == *after);
}

/// Only opaque three-channel rows can become a thumbnail while they decode.
#[test]
fn a_packaged_turned_png_keeps_opaque_rows_and_alpha() {
    let _one = ONE.lock();
    let opaque = png(40, 80, 6);
    let mut clear = Vec::new();
    let mut encoder = png::Encoder::new(&mut clear, 40, 80);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[9, 9, 9, 7].repeat(3200)).unwrap();
    writer.finish().unwrap();
    // The EXIF chunk follows the signature and the header.
    clear.splice(33..33, opaque[33..71].iter().copied());

    let app = tempfile::tempdir().unwrap();
    std::fs::create_dir(app.path().join("assets")).unwrap();
    let source = "component App:\n  view:\n    image \"assets/a.png\" width=80 height=40\n";
    let plan = contract::compile(source).unwrap();
    let packaged = |bytes: &[u8]| {
        std::fs::write(app.path().join("assets/a.png"), bytes).unwrap();
        let images = Images::bundled(app.path(), &plan).unwrap();
        images.files["assets/a.png"].clone()
    };
    let (shown, kept) = (packaged(&opaque), packaged(&clear));
    assert!(raster(&shown).unwrap().rgba == raster(&opaque).unwrap().rgba);
    assert!(Raster::rgb_rows(&shown, 20, 10).is_some());
    let kept = raster(&kept).unwrap();
    assert_eq!((kept.width, kept.height), (80, 40));
    assert_eq!(kept.rgba[..4], [9, 9, 9, 7]);
}
