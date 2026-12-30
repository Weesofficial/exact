use super::{raster::Cache, *};
use std::{sync::mpsc, time::Duration};

const HEIC: &[u8] = include_bytes!("../photos/quarters.heic");
const AVIF: &[u8] = include_bytes!("../photos/quarters.avif");

/// The decoder is optional on a computer, so a test that needs it says when it is missing.
fn available(name: &str, bytes: &[u8]) -> bool {
    match installed(bytes, EDGE) {
        Ok(_) => true,
        Err(error) => {
            assert!(error.contains("heif-gdk-pixbuf"), "{error}");
            eprintln!("{name} unavailable on this computer: {error}");
            false
        }
    }
}

#[test]
fn seeded_photo_turns_and_mirrors_as_its_file_says() {
    // Stored 128 by 64 with red and blue above green and white, and an `irot`
    // box. An `imir` box has the same length, so a copy of the file can ask for
    // any turn, counted in quarters anticlockwise, or for either mirror.
    let color = |p: &[u8]| match [p[0] > 128, p[1] > 128, p[2] > 128] {
        [true, false, false] => 'r',
        [false, true, false] => 'g',
        [false, false, true] => 'b',
        [true, true, true] => 'w',
        _ => '?',
    };
    for (format, bytes) in [("HEIC", HEIC), ("AVIF", AVIF)] {
        if !available(format, bytes) {
            continue;
        }
        let at = bytes.windows(4).position(|w| w == b"irot").unwrap();
        for (kind, value, corners) in [
            (b"irot", 0, "rbgw"),
            (b"irot", 1, "bwrg"),
            (b"irot", 2, "wgbr"),
            (b"irot", 3, "grwb"),
            (b"imir", 0, "gwrb"),
            (b"imir", 1, "brwg"),
        ] {
            let mut file = bytes.to_vec();
            file[at..at + 4].copy_from_slice(kind);
            file[at + 4] = value;
            let (raster, natural) = installed(&file, 32).unwrap();
            let case = format!("{format} {} {value}", kind.escape_ascii());
            let upright = kind == b"irot" && value % 2 == 1;
            let turned = |w, h| if upright { (h, w) } else { (w, h) };
            assert_eq!(natural, turned(128, 64), "{case}");
            assert_eq!((raster.width, raster.height), turned(32, 16), "{case}");
            let (w, h) = (raster.width as usize, raster.height as usize);
            let pixel = |x, y| color(&raster.rgba[(y * w + x) * 4..]);
            let shown = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
            let shown = shown.map(|(x, y)| pixel(x, y)).iter().collect::<String>();
            assert_eq!(shown, corners, "{case}");
        }
    }
}

#[test]
fn seeded_photo_above_the_limit_is_refused_before_a_decoder_sees_it() {
    // 6000 by 4000. A decoder that ran would name the packages or succeed.
    let error = installed(include_bytes!("../photos/large.heic"), 32);
    let error = error.map(|_| ()).unwrap_err();
    assert!(error.contains("6000 by 4000"), "{error}");
}

#[test]
fn seeded_photo_without_a_decoder_names_the_packages_and_a_damaged_one_fails() {
    // The size is still declared, and no loader can read the rest.
    for bytes in [HEIC, AVIF] {
        let mut damaged = bytes.to_vec();
        let data = damaged.windows(4).position(|w| w == b"mdat").unwrap();
        damaged.truncate(data + 8);
        let error = installed(&damaged, EDGE).map(|_| ()).unwrap_err();
        assert!(error.contains("libheif-plugin-libde265"), "{error}");
    }
}

#[test]
fn seeded_photo_from_a_faulty_decoder_is_refused() {
    let picture = |channels: i32, bits: i32, (w, h): (i32, i32), stride: i32, length: usize| {
        let photo = glib::Object::builder::<Pixbuf>()
            .property("n-channels", channels)
            .property("bits-per-sample", bits)
            .property("width", w)
            .property("height", h)
            .property("rowstride", stride)
            .property("pixel-bytes", glib::Bytes::from_owned(vec![0; length]))
            .build();
        reduced(photo, EDGE).map(|(raster, natural)| (raster.rgba.len(), natural))
    };
    // The last row ends without padding.
    assert_eq!(picture(3, 8, (2, 2), 8, 14), Ok((16, (2, 2))));
    assert_eq!(picture(4, 8, (2, 2), 8, 16), Ok((16, (2, 2))));
    for (channels, bits, size, stride, length) in [
        (1, 8, (2, 2), 8, 16),
        (2, 8, (2, 2), 8, 16),
        (3, 16, (2, 2), 12, 24),
        (3, 8, (2, 2), 5, 16),
        // The file declared less than the decoder gave.
        (3, 8, (8192, 4096), 24576, 24576 * 4096),
        (3, 8, (8193, 1), 24579, 24579),
    ] {
        let case = format!("{channels} {bits} {size:?} {stride} {length}");
        assert!(
            picture(channels, bits, size, stride, length).is_err(),
            "{case}"
        );
    }
}

/// Answers each request with the bytes of its photo, on the calling thread.
struct Web;
impl crate::Http for Web {
    fn image(&self, url: String, answer: Box<dyn FnOnce(Option<Vec<u8>>) + Send>) -> bool {
        answer(url.ends_with("heic").then(|| HEIC.to_vec()));
        true
    }
}

const WEB: &str = "https://photos.example/a.heic?key=secret.heic";

const SOURCE: &str = r#"type Row = { id: number }
source rows() -> Row[]:
  url "https://photos.example/rows"
component App:
  state shown = "waiting"
  action loaded:
    shown = "loaded"
  action failed(message: string):
    shown = "failed"
  view:
    column:
      image "SOURCE" load=loaded error=failed testId="photo"
      text shown testId="shown"
"#;

/// Resolve the page's one photo at `source` with `decode`. Answers what the page then says, the
/// photo's box and whether the host marks the place as broken.
fn show(source: &str, decode: Decode) -> (String, (u32, u32), bool) {
    let plan = contract::compile(&SOURCE.replace("SOURCE", source)).unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("assets")).unwrap();
    std::fs::write(root.path().join("assets/a.heic"), HEIC).unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let mut host: crate::Host =
        crate::Host::boot_product(plan, "/", (), (), (360, 240), api::desktop_links()).unwrap();
    host.frame().unwrap();
    let (events, arrived) = mpsc::channel();
    let mut cache = Cache::with_codec(app.images, events, Codec::decoding(decode));
    let rows = host.engine.image_and_vector_rows().unwrap().0;
    assert_eq!(rows.len(), 1);
    let (_, sizes) = cache.resolve(&Web, host.snapshot(), &rows, 16.);
    assert!(sizes.is_empty(), "a photo is decoded on another thread");
    let Ok(Action::Image(url, serial, image)) = arrived.recv() else {
        panic!("expected a picture")
    };
    cache.finish(url, serial, image);
    let (photos, sizes) = cache.resolve(&Web, host.snapshot(), &rows, 16.);
    let size = sizes
        .first()
        .map_or((0, 0), |s| (s.width as u32, s.height as u32));
    let outcomes = cache.outcomes(host.snapshot(), &rows, &HashMap::new(), 16.);
    raster::deliver(&mut host.engine, outcomes).unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    (
        host.text("shown").unwrap(),
        size,
        photos[&rows[0].node].failed,
    )
}

#[test]
fn seeded_photo_reports_the_size_of_its_file_and_its_failure_leaves_the_place_empty() {
    // A panic on the decoding thread would leave the test waiting, so refuse instead.
    fn reduced<const EDGE: u16>(
        bytes: &[u8],
        edge: u16,
    ) -> Result<(api::Raster, (u32, u32)), String> {
        if edge != EDGE || bytes != HEIC {
            return Err(format!("asked for {edge} pixels"));
        }
        let (width, height) = (u32::from(edge), u32::from(edge) * 3 / 4);
        let raster = api::Raster {
            width,
            height,
            rgba: vec![255; (width * height * 4) as usize],
        };
        Ok((raster, (4032, 3024)))
    }
    let missing: Decode = |_, _| Err("no decoder".into());
    for (source, decode) in [
        (WEB, reduced::<1024> as Decode),
        ("assets/a.heic", reduced::<2048>),
    ] {
        let shown = ("loaded".into(), (4032, 3024), false);
        assert_eq!(show(source, decode), shown, "{source}");
        let failed = ("failed".into(), (0, 0), false);
        assert_eq!(show(source, missing), failed, "{source}");
    }
}

/// Answers no request until the test does.
#[derive(Default)]
struct Slow(RefCell<Vec<String>>);
impl crate::Http for Slow {
    fn image(&self, url: String, _: Box<dyn FnOnce(Option<Vec<u8>>) + Send>) -> bool {
        self.0.borrow_mut().push(url);
        true
    }
}

#[test]
fn seeded_the_next_photo_loads_when_one_is_there_and_not_with_the_next_frame() {
    let photos: String = (0..9)
        .map(|at| format!("      image \"https://photos.example/{at}\" width=9 height=9\n"))
        .collect();
    let page = SOURCE.replace(
        "      image \"SOURCE\" load=loaded error=failed testId=\"photo\"\n",
        &photos,
    );
    let plan = contract::compile(&page).unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let mut host: crate::Host =
        crate::Host::boot_product(plan, "/", (), (), (360, 240), api::desktop_links()).unwrap();
    host.frame().unwrap();
    let (web, mut cache) = (Slow::default(), Cache::new(app.images, mpsc::channel().0));
    let rows = host.engine.image_and_vector_rows().unwrap().0;
    cache.resolve(&web, host.snapshot(), &rows, 16.);
    let asked = || web.0.borrow().clone();
    assert_eq!(asked().len(), 4, "four at once");
    for at in 0..9 {
        assert!(cache.loads());
        let url = asked()[at].clone();
        assert_eq!(url, format!("https://photos.example/{at}"));
        cache.finish(url, at as u64 + 1, Loaded::failed());
        cache.load(&web, host.snapshot(), &rows);
        assert_eq!(asked().len(), 9.min(at + 5));
    }
    assert!(!cache.loads());
}

#[test]
fn seeded_window_decodes_one_photo_at_a_time() {
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    static ACTIVE: AtomicU32 = AtomicU32::new(0);
    let codec = Codec::decoding(|_, _| {
        assert_eq!(ACTIVE.fetch_add(1, SeqCst), 0);
        // Long enough for another thread to arrive.
        thread::sleep(Duration::from_millis(20));
        ACTIVE.fetch_sub(1, SeqCst);
        Err("decoded".into())
    });
    let (events, arrived) = mpsc::channel();
    for serial in 0..4 {
        let load = Load {
            source: serial.to_string(),
            serial,
            cover: (0, 0),
            #[cfg(feature = "providers")]
            decoder: None,
            codec: codec.clone(),
            events: events.clone(),
        };
        load.fetched(Some(HEIC.to_vec()));
    }
    for _ in 0..4 {
        let action = arrived.recv_timeout(Duration::from_secs(30));
        assert!(matches!(
            action,
            Ok(Action::Image(_, _, Loaded::Undecoded(_)))
        ));
    }
}

#[test]
fn seeded_photo_still_decodes_after_a_decoder_panicked() {
    let codec = Codec::decoding(|_, _| Err("decoded".into()));
    let held = codec.clone();
    let panicked = thread::spawn(move || {
        let _decode = held.0.lock().unwrap();
        panic!("a decoder failed");
    });
    assert!(panicked.join().is_err());
    let (events, arrived) = mpsc::channel();
    let load = Load {
        source: "a.heic".into(),
        serial: 0,
        cover: (0, 0),
        #[cfg(feature = "providers")]
        decoder: None,
        codec,
        events,
    };
    load.fetched(Some(HEIC.to_vec()));
    // A second panic would drop the sender.
    let action = arrived.recv();
    assert!(matches!(
        action,
        Ok(Action::Image(_, _, Loaded::Undecoded(_)))
    ));
}

#[cfg(feature = "providers")]
#[test]
fn a_module_gets_a_photo_only_if_the_installed_codec_cannot_read_it() {
    let (send, calls) = mpsc::channel();
    let (events, images) = mpsc::channel();
    let decoder: api::providers::Decoder = Arc::new(move |file, cover| {
        send.send((file.len(), cover)).unwrap();
        Some(Err("module refused".into()))
    });
    let load = |codec, file| {
        Load {
            source: "app:/data/modules/still/photo.heic".into(),
            serial: 1,
            cover: (100, 100),
            codec: Codec::decoding(codec),
            decoder: Some(decoder.clone()),
            events: events.clone(),
        }
        .decode(Some(Arc::new(file)), api::PACKAGED_EDGE);
        let Action::Image(_, _, image) = images.try_recv().unwrap() else {
            panic!("no picture")
        };
        image
    };
    let missing: Decode = |_, _| Err("no codec".into());
    let installed: Decode = |_, _| {
        Ok((
            api::Raster {
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            },
            (64, 128),
        ))
    };
    assert!(matches!(load(installed, HEIC.to_vec()), Loaded::Ready(..)));
    assert!(
        matches!(load(missing, HEIC.to_vec()), Loaded::Failed(reason) if reason == "module refused")
    );
    let mut oversized = HEIC.to_vec();
    oversized.resize((8 << 20) + 1, 0);
    assert!(matches!(load(missing, oversized), Loaded::Failed(_)));
    let target = match cfg!(feature = "uniform") {
        true => (2048, 2048),
        false => (100, 100),
    };
    assert_eq!(calls.try_iter().collect::<Vec<_>>(), [(HEIC.len(), target)]);
}

#[cfg(all(feature = "providers", feature = "uniform"))]
#[test]
fn the_uniform_renderer_gets_a_file_of_a_module_picture() {
    let (events, images) = mpsc::channel();
    let decoder: api::providers::Decoder = Arc::new(|_, (width, height)| {
        assert_eq!((width, height), (2048, 2048));
        let raster = api::Raster {
            width: 2,
            height: 1,
            rgba: vec![0, 0, 255, 255, 0, 0, 255, 128],
        };
        Some(Ok((raster, (4000, 2000))))
    });
    Load {
        source: "app:/data/modules/still/blue.dot".into(),
        serial: 1,
        cover: (100, 50),
        codec: Codec::default(),
        decoder: Some(decoder),
        events,
    }
    .decode(Some(Arc::new(b"DOT".to_vec())), api::PACKAGED_EDGE);
    let Ok(Action::Image(_, _, Loaded::File(file, (4000, 2000)))) = images.try_recv() else {
        panic!("no file")
    };
    let still = api::own_still(&file, (2, 1)).unwrap();
    assert_eq!((still.raster.width, still.raster.height), (2, 1));
    assert_eq!(still.raster.rgba, [0, 0, 255, 255, 0, 0, 255, 128]);
}
