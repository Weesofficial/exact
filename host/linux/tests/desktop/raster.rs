use super::*;

#[test]
fn seeded_only_the_same_raster_and_fit_keep_the_drawing() {
    let image = || {
        Decoded::new(api::Raster {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 255],
        })
    };
    let mut drawn = Drawing::default();
    let mut photo = Photo {
        asset: Some(Asset::Pixels(image())),
        failed: false,
        fit: 0,
    };
    assert!(drawn.changed(&photo));
    assert!(!drawn.changed(&photo));
    photo.fit = 2;
    assert!(drawn.changed(&photo));
    photo.asset = Some(Asset::Pixels(image()));
    assert!(drawn.changed(&photo));
    assert!(!drawn.changed(&photo));
    let saved = photo.asset.take();
    assert!(drawn.changed(&photo));
    photo.failed = true;
    assert!(drawn.changed(&photo));
    photo.asset = saved;
    assert!(drawn.changed(&photo));
}

#[test]
fn seeded_source_follows_the_new_context_without_converting_again() {
    let image = Decoded::new(api::Raster {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 128, 0, 0, 255, 255],
    });
    let source = Pattern::default();
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 6, 1).unwrap();
    let draw = |left, scale| {
        let cr = cairo::Context::new(&surface).unwrap();
        cr.translate(left, 0.);
        cr.scale(scale, 1.);
        cr.rectangle(0., 0., 2., 1.);
        cr.clip();
        image.paint(&cr, &source).unwrap();
        cr.source()
    };
    let first = draw(0., 1.);
    let second = draw(2., 2.);
    assert_eq!(first.to_raw_none(), second.to_raw_none());
    let bytes = surface.data().unwrap();
    let pixels = bytes.as_chunks::<4>().0;
    assert_eq!(u32::from_ne_bytes(pixels[0]), 0x80800000);
    assert_eq!(u32::from_ne_bytes(pixels[1]), 0xff0000ff);
    assert_eq!(pixels[2], pixels[0]);
    assert_eq!(pixels[5], pixels[1]);
}

#[test]
fn seeded_cairo_pixels_match_the_native_conversion_at_every_alpha() {
    let rgba = (0..=255u8)
        .flat_map(|a| (0..=255u8).flat_map(move |v| [v, 255 - v, v.rotate_left(3), a]))
        .collect::<Vec<_>>();
    let original = gtk4::gdk_pixbuf::Pixbuf::from_bytes(
        &glib::Bytes::from_owned(rgba.clone()),
        gtk4::gdk_pixbuf::Colorspace::Rgb,
        true,
        8,
        256,
        256,
        1024,
    );
    let image = Decoded::new(api::Raster {
        width: 256,
        height: 256,
        rgba,
    });
    let render = |native| {
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 256, 256).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        if native {
            cr.set_source_pixbuf(&original, 0., 0.);
            cr.paint().unwrap();
        } else {
            image.paint(&cr, &Pattern::default()).unwrap();
        }
        drop(cr);
        let result = surface.data().unwrap().to_vec();
        result
    };
    let expected = render(true);
    let actual = render(false);
    for (i, (a, b)) in actual
        .chunks_exact(4)
        .zip(expected.chunks_exact(4))
        .enumerate()
    {
        assert_eq!(a, b, "channel {}, alpha {}", i % 256, i / 256);
    }
}

#[test]
fn seeded_shared_pixels_are_handed_off_once_and_retired_with_the_image() {
    let mut sources = Sources::default();
    let image = Decoded::new(api::Raster {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 128, 0, 0, 255, 255],
    });
    let other = image.clone();
    let left = sources.for_image(&image, (0, 0));
    let right = sources.for_image(&other, (0, 0));
    assert!(Rc::ptr_eq(&left, &right));
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 3, 1).unwrap();
    let draw = |image: &Decoded, source: &Pattern, offset| {
        let cr = cairo::Context::new(&surface).unwrap();
        cr.rectangle(offset, 0., 1., 1.);
        cr.clip();
        cr.translate(offset, 0.);
        image.paint(&cr, source).unwrap();
    };
    draw(&image, &left, 0.);
    assert!(image.pixels.lock().unwrap().is_none());
    assert_eq!(image.bytes, 8);
    drop(image);
    drop(left);
    sources.retire();
    draw(&other, &right, 1.);
    drop(right);
    let again = sources.for_image(&other, (0, 0));
    draw(&other, &again, 2.);
    let weak = Rc::downgrade(&again);
    drop(again);
    drop(other);
    sources.retire();
    assert!(weak.upgrade().is_none());
    for pixel in surface.data().unwrap().as_chunks::<4>().0 {
        assert_eq!(u32::from_ne_bytes(*pixel), 0x80800000);
    }
}

#[test]
fn seeded_handing_pixels_to_the_window_keeps_the_session_charge() {
    let mut cache = Cache::new(api::Images::default(), mpsc::channel().0);
    for i in 0..HELD / (16 << 20) {
        let state = cache.decoded(Some(Decoded::new(api::Raster {
            width: 2048,
            height: 2048,
            rgba: vec![0; 2048 * 2048 * 4],
        })));
        let State::Ready(Asset::Pixels(image)) = &state else {
            panic!("images of 16 MiB fit up to the limit");
        };
        image.pixels.lock().unwrap().take().unwrap();
        cache.current.insert(i.to_string(), state);
    }
    let more = |cache: &Cache| {
        cache.decoded(Some(Decoded::new(api::Raster {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        })))
    };
    assert!(matches!(more(&cache), State::Failed(_)));
    cache.current.remove("1");
    assert!(matches!(more(&cache), State::Ready(_)));
}

#[test]
fn seeded_load_tells_the_size_of_each_source_and_not_of_its_box() {
    let plan = contract::compile(
        r#"component App:
  state source = "assets/a.png"
  state told = ""
  action loaded(e: ImageLoadEvent):
    told = `${told}${e.naturalWidth}x${e.naturalHeight}.`
  action change:
    source = "assets/b.png"
  view:
    column align-items="start":
      image source width=10 height=10 load=loaded
      image "symbol:star" width=10 height=10 load=loaded
      button "Change" press=change testId="change"
      text told testId="told"
"#,
    )
    .unwrap();
    let mut host: crate::Host =
        crate::Host::boot_product(plan, "/", (), (), (360, 240), api::desktop_links()).unwrap();
    let mut inputs = api::Images::default();
    for (name, w, h) in [("assets/a.png", 40, 30), ("assets/b.png", 6, 90)] {
        let mut bytes = Vec::new();
        let mut writer = png::Encoder::new(&mut bytes, w, h).write_header().unwrap();
        writer.write_image_data(&vec![0; (w * h) as usize]).unwrap();
        writer.finish().unwrap();
        inputs.files.insert(name.into(), bytes);
    }
    let mut cache = Cache::new(inputs, mpsc::channel().0);
    for told in ["40x30.18x18.", "40x30.18x18.6x90."] {
        // The second frame has nothing new to tell.
        for _ in 0..2 {
            host.frame().unwrap();
            let rows = host.engine.image_and_vector_rows().unwrap().0;
            cache.resolve(&(), host.snapshot(), &rows, 18.);
            let star = rows.iter().find(|row| row.kind == 2).unwrap().node;
            let drawings =
                HashMap::from([(star, vector::Graphic::illustration(Default::default()))]);
            let outcomes = cache.outcomes(host.snapshot(), &rows, &drawings, 18.);
            deliver(&mut host.engine, outcomes).unwrap();
            host.settle().unwrap();
        }
        host.frame().unwrap();
        assert_eq!(host.text("told").as_deref(), Some(told));
        host.press(host.find("change").unwrap()).unwrap();
        host.settle().unwrap();
    }
}

#[cfg(feature = "canvas-trial")]
#[test]
fn seeded_canvas_backings_keep_their_own_identity_and_pixels() {
    let image = Arc::new(api::Raster {
        width: 1,
        height: 1,
        rgba: vec![200, 0, 100, 128],
    });
    let mut drawn = Drawing::default();
    assert!(drawn.changed(&Photo::canvas(Some(image.clone()))));
    assert!(!drawn.changed(&Photo::canvas(Some(image.clone()))));
    let mut target = cairo::ImageSurface::create(cairo::Format::ARgb32, 1, 1).unwrap();
    let cr = cairo::Context::new(&target).unwrap();
    paint_pixels(&cr, &Pattern::default(), 1, 1, || {
        prepare(image.rgba.clone())
    })
    .unwrap();
    drop(cr);
    assert_eq!(image.rgba, [200, 0, 100, 128]);
    assert_eq!(*target.data().unwrap(), 0x80640032u32.to_ne_bytes());
    assert!(drawn.changed(&Photo::canvas(None)));
}

#[test]
fn seeded_equal_files_share_pixels_but_keep_their_sources() {
    let plan = contract::compile(
        r#"component App:
  state ready = false
  action loaded:
    ready = true
  view:
    column:
      image "assets/a.png" width=20 height=20 load=loaded
      image "assets/b.png" width=30 height=30 load=loaded
      image "assets/c.png" width=40 height=40 load=loaded
"#,
    )
    .unwrap();
    let mut host: crate::Host =
        crate::Host::boot_product(plan, "/", (), (), (360, 240), api::desktop_links()).unwrap();
    host.frame().unwrap();
    let rows = host.engine.image_and_vector_rows().unwrap().0;
    let scene = host.snapshot();
    let mut inputs = api::Images::default();
    for row in &rows {
        let mut bytes = Vec::new();
        let mut writer = png::Encoder::new(&mut bytes, 1, 1).write_header().unwrap();
        writer
            .write_image_data(&[u8::from(row.source == "assets/c.png")])
            .unwrap();
        writer.finish().unwrap();
        inputs.files.insert(row.source.clone(), bytes);
    }
    let mut cache = Cache::new(inputs, mpsc::channel().0);
    let (photos, sizes) = cache.resolve(&(), scene, &rows, 16.);
    let pixels = |i: usize| {
        let Some(Asset::Pixels(image)) = &photos[&rows[i].node].asset else {
            panic!("missing image")
        };
        image
    };
    assert!(Arc::ptr_eq(pixels(0), pixels(1)));
    assert!(!Arc::ptr_eq(pixels(0), pixels(2)));
    let changes = cache.outcomes(scene, &rows, &HashMap::new(), 16.);
    assert_eq!(changes.len(), 3);
    assert_eq!(sizes.len(), 3);
    for ((change, size), row) in changes.iter().zip(sizes).zip(&rows) {
        assert!(change.loaded.is_ok());
        assert_eq!(change.row.source, row.source);
        assert_eq!(size.source, row.source);
    }
    let (next, _) = cache.resolve(&(), scene, &rows[1..2], 16.);
    let Some(Asset::Pixels(remaining)) = &next[&rows[1].node].asset else {
        panic!("missing alias")
    };
    assert!(Arc::ptr_eq(pixels(0), remaining));
}

#[test]
fn seeded_thumbnail_matches_a_single_padded_draw_across_the_filter_threshold() {
    for (width, height, w, h) in [
        (128, 128, 31, 32),
        (128, 128, 32, 32),
        (512, 512, 64, 64),
        (513, 447, 113, 79),
        (983, 814, 93, 150),
        (528, 576, 132, 144),
        (256, 1088, 1, 68),
    ] {
        let image = Decoded::new(api::Raster {
            width,
            height,
            rgba: (0..width * height)
                .flat_map(|i| i.wrapping_mul(2654435761).to_le_bytes())
                .collect(),
        });
        let pattern = Pattern::default();
        let mut expected = ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
        let cr = cairo::Context::new(&expected).unwrap();
        cr.scale(
            f64::from(w) / f64::from(width),
            f64::from(h) / f64::from(height),
        );
        let source = image.paint(&cr, &pattern).unwrap();
        drop(cr);
        let mut reduced = image.reduce(&pattern, w, h).unwrap();
        assert_eq!(source.extend(), cairo::Extend::Pad);
        let expected = expected.data().unwrap();
        let actual = reduced.data().unwrap();
        assert!(
            expected[..] == actual[..],
            "{width} × {height} to {w} × {h}"
        );
    }
}

#[test]
fn seeded_thumbnail_reuses_only_an_exact_reduction_of_shared_pixels() {
    thumbnail(true);
}

#[test]
fn seeded_thumbnail_keeps_the_original_for_a_single_view_resize() {
    thumbnail(false);
}

fn thumbnail(shared: bool) {
    let image = Decoded::new(api::Raster {
        width: 48,
        height: 32,
        rgba: (0..48 * 32)
            .flat_map(|i| [i as u8, 117, 213, (i / 7) as u8])
            .collect(),
    });
    let mut sources = Sources::default();
    let pattern = sources.for_image(&image, (0, 0));
    let size = (8, 6);
    let full = [0., 0., 8., 6.];
    let mut actual = cairo::ImageSurface::create(cairo::Format::ARgb32, 8, 6).unwrap();
    let cr = cairo::Context::new(&actual).unwrap();
    let other = shared.then(|| sources.for_image(&image, (0, 0)));
    assert!(!image.thumbnail(&pattern, &cr, size, [0., -1., 8., 8.]));
    assert!(!image.thumbnail(&pattern, &cr, (16, 6), [0., 0., 16., 6.]));
    cr.scale(2., 2.);
    assert!(!image.thumbnail(&pattern, &cr, size, full));
    cr.identity_matrix();
    actual.set_device_scale(2., 2.);
    assert!(!image.thumbnail(&pattern, &cr, size, full));
    actual.set_device_scale(1., 1.);
    assert!(pattern.small.get().is_none());
    assert!(image.thumbnail(&pattern, &cr, size, full));
    let first = pattern.small.get().unwrap().as_ref().unwrap().to_raw_none();
    let original = || {
        pattern
            .original
            .get()
            .unwrap()
            .as_ref()
            .unwrap()
            .to_raw_none()
    };
    let before = original();
    let other = other.as_ref().unwrap_or(&pattern);
    // The first 48 pixels leave room for 48 more.
    assert!(!image.thumbnail(other, &cr, (9, 6), [0., 0., 9., 6.]));
    let mut smaller = ImageSurface::create(cairo::Format::ARgb32, 6, 8).unwrap();
    let resized = cairo::Context::new(&smaller).unwrap();
    assert!(image.thumbnail(other, &resized, (6, 8), [0., 0., 6., 8.]));
    let second = other.preview.take().unwrap();
    assert_eq!((second.width(), second.height()), (6, 8));
    let pointer = second.to_raw_none();
    other.preview.set(Some(second));
    assert!(!image.thumbnail(other, &cr, (7, 6), [0., 0., 7., 6.]));
    resized.set_operator(cairo::Operator::Source);
    assert!(image.thumbnail(other, &resized, (6, 8), [0., 0., 6., 8.]));
    drop(resized);
    assert_eq!(other.preview.take().unwrap().to_raw_none(), pointer);
    cr.set_operator(cairo::Operator::Source);
    assert!(image.thumbnail(other, &cr, size, full));
    assert_eq!(
        first,
        other.small.get().unwrap().as_ref().unwrap().to_raw_none()
    );
    drop(cr);

    for target in [&mut actual, &mut smaller] {
        let (w, h) = (target.width(), target.height());
        let mut direct = ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap();
        let cr = cairo::Context::new(&direct).unwrap();
        cr.scale(f64::from(w) / 48., f64::from(h) / 32.);
        image.paint(&cr, &pattern).unwrap();
        assert_eq!(original(), before);
        drop(cr);
        assert_eq!(&*target.data().unwrap(), &*direct.data().unwrap());
    }
}

#[test]
fn seeded_installed_pixels_reach_the_window_in_native_order() {
    use png::ColorType::*;
    for (color, bytes, expected) in [
        (Rgb, &[17, 31, 89][..], 0xff111f59u32),
        (Rgba, &[200, 0, 100, 128], 0x80640032),
        (Grayscale, &[41], 0xff292929),
        (GrayscaleAlpha, &[200, 128], 0x80646464),
    ] {
        let mut data = Vec::new();
        let mut encoder = png::Encoder::new(&mut data, 1, 2);
        encoder.set_color(color);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&bytes.repeat(2)).unwrap();
        writer.finish().unwrap();
        let mut inputs = api::Images::default();
        let path = "assets/a.png";
        inputs.files.insert(path.into(), data.clone());
        let mut cache = Cache::new(inputs, mpsc::channel().0);
        cache.start(&(), path, (0, 0), &mut None);
        let State::Ready(Asset::Pixels(image)) = &cache.current[path] else {
            panic!("missing {color:?}")
        };
        let native = expected.to_ne_bytes().repeat(2);
        assert_eq!(
            image.pixels.lock().unwrap().as_ref(),
            Some(&native),
            "{color:?}"
        );
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 1, 2).unwrap();
        image
            .paint(&cairo::Context::new(&surface).unwrap(), &Pattern::default())
            .unwrap();
        assert_eq!(&surface.data().unwrap()[..], native);
        cache.current.clear();
        data.truncate(data.len() - 12);
        cache.opening.inputs.files.insert(path.into(), data);
        cache.start(&(), path, (0, 0), &mut None);
        assert!(matches!(cache.current[path], State::Failed(_)));
    }
}

#[test]
fn seeded_conditional_thumbnails_release_full_pixels_and_restore_each_source() {
    let dir = tempfile::tempdir().unwrap();
    let assets = dir.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    for (file, blue) in [("a.png", 54), ("b.png", 190)] {
        let mut encoder =
            png::Encoder::new(std::fs::File::create(assets.join(file)).unwrap(), 512, 512);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        let rgb: Vec<u8> = (0..512 * 512)
            .flat_map(|i| [i as u8, (i / 512) as u8, blue])
            .collect();
        writer.write_image_data(&rgb).unwrap();
        writer.finish().unwrap();
    }
    let plan = contract::compile(
        r#"component App:
  state on = false
  action change:
    on = !on
  view:
    column:
      button "Change" press=change testId="change"
      if on:
        image "assets/a.png" width=96 height=96
        image "assets/b.png" width=80 height=80
"#,
    )
    .unwrap();
    let app = api::describe(dir.path(), &plan, false).unwrap();
    let bundle = api::encode(&app, &plan).unwrap();
    for scale in [1, 2] {
        let (app, plan) = api::open_window::<false, false>(&bundle).unwrap();
        let original = &app.images.files["assets/a.png"];
        let rgb = &Arc::new(original.clone());
        let truncated = &Arc::new(rgb[..rgb.len() - 12].to_vec());
        let mut scratch = None;
        assert!(Decoded::conditional(truncated, (96, 96), &mut scratch).is_none());
        assert!(Decoded::conditional(rgb, (96, 80), &mut scratch).is_none());
        assert!(Decoded::conditional(rgb, (129, 129), &mut scratch).is_none());
        assert!(Decoded::conditional(rgb, (96, 96), &mut scratch).is_some());
        drop(scratch);
        let opening = Opening::prepare(app.images, &plan, scale);
        assert!(opening.items.is_empty());
        let mut cache = Cache::new(opening, mpsc::channel().0);
        let mut host: crate::Host =
            crate::Host::boot_product(plan, "/", (), (), (360, 480), api::desktop_links()).unwrap();
        for show in [false, true, false, true] {
            host.frame().unwrap();
            let rows = host.engine.image_and_vector_rows().unwrap().0;
            let (_, sizes) = cache.resolve(&(), host.snapshot(), &rows, 16.);
            assert_eq!(sizes.len(), if show { 2 } else { 0 });
            assert_eq!(cache.current.len(), sizes.len());
            for (path, n) in [("assets/a.png", 96), ("assets/b.png", 80)] {
                let file = cache
                    .opening
                    .conditional
                    .get(path)
                    .map(|(_, data)| data.as_ref())
                    .unwrap_or_else(|| &cache.opening.inputs.files[path]);
                if !show {
                    continue;
                }
                let State::Ready(Asset::Pixels(image)) = &cache.current[path] else {
                    panic!("expected decoded pixels");
                };
                assert_eq!(
                    (image.width, image.height, image.bytes),
                    (512, 512, 512 * 512 * 4)
                );
                let pattern = image.pattern((0, 0));
                let prepared = scale == 1 && !cfg!(feature = "commands");
                let preview = pattern.preview.take();
                assert_eq!(preview.is_some(), prepared);
                if let Some(surface) = preview {
                    assert!(std::ptr::eq(image.encoded.as_deref().unwrap(), file));
                    let reference = Decoded::new(api::png(file).unwrap());
                    let expected = reference.reduce(&Pattern::default(), n, n).unwrap();
                    assert_eq!(
                        surface.take_data().unwrap().as_ref(),
                        expected.take_data().unwrap().as_ref()
                    );
                }
                let target = ImageSurface::create(Format::ARgb32, 512, 512).unwrap();
                let cr = Context::new(&target).unwrap();
                image.paint(&cr, &pattern).unwrap();
                drop(cr);
                let expected = prepare(api::png(file).unwrap().rgba);
                target
                    .with_data(|pixels| assert_eq!(pixels, expected))
                    .unwrap();
            }
            host.press(host.find("change").unwrap()).unwrap();
        }
    }
}

#[test]
fn seeded_opening_paints_a_single_thumbnail_and_restores_the_exact_original() {
    let dir = tempfile::tempdir().unwrap();
    let assets = dir.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    let path = "assets/a.png";
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 512, 512);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    let rgba: Vec<u8> = (0..512 * 512)
        .flat_map(|i| [i as u8, (i / 13) as u8, 32, (i / 37) as u8])
        .collect();
    writer.write_image_data(&rgba).unwrap();
    writer.finish().unwrap();
    std::fs::write(assets.join("a.png"), &bytes).unwrap();
    std::fs::write(assets.join("copy.png"), &bytes).unwrap();
    let open = |suffix: &str| {
        let text = format!(
            r#"component App:
  state on = false
  action change:
    on = !on
  view:
    column:
      button "Change" press=change
      image "assets/a.png" width=96 height=96{suffix}
"#
        );
        let plan = contract::compile(&text).unwrap();
        let package = api::describe(dir.path(), &plan, false).unwrap();
        let bundle = api::encode(&package, &plan).unwrap();
        let (package, plan) = api::open_window::<false, false>(&bundle).unwrap();
        Opening::prepare(package.images, &plan, 1)
    };
    for suffix in [
        " min-width=0 flex-shrink=1",
        "\n      image \"assets/a.png\" width=80 height=80",
        "\n      image \"assets/copy.png\" width=80 height=80",
        "\n      image (on ? \"assets/copy.png\" : \"assets/a.png\") width=80 height=80",
    ] {
        let opening = open(suffix);
        assert_eq!(opening.items.len(), 1, "{suffix}");
        assert_eq!(opening.inputs.files.len(), 1, "{suffix}");
        assert!(
            opening.items[path].pattern((0, 0)).original.get().is_some(),
            "{suffix}"
        );
    }
    // A first frame can skip the prepared node entirely.
    let mut late = Cache::new(open(""), mpsc::channel().0);
    late.opening.items.clear();
    late.opening.inputs.finish_initial();
    late.start(&(), path, (0, 0), &mut None);
    assert!(matches!(late.current[path], State::Ready(Asset::Pixels(_))));

    // The compositor can shrink the row before assigning the final width.
    // Keep the checked file untouched through both exact draws.
    if !cfg!(feature = "commands") {
        let first = |size| {
            let mut cache = Cache::new(open(""), mpsc::channel().0);
            cache.start(&(), path, (0, 0), &mut None);
            let State::Ready(Asset::Pixels(image)) = &cache.current[path] else {
                panic!("expected opening pixels");
            };
            (image.clone(), image.pattern(size))
        };
        for size in [(0, 0), (96, 96), (128, 128), (129, 1)] {
            let (_, source) = first(size);
            assert!(source.original.get().is_none());
            assert!(source.small.get().is_none());
        }
        let (image, source) = first((67, 96));
        assert!(source.original.get().is_none());
        assert!(source.small.get().is_some());
        let reference = Decoded::new(api::png(&bytes).unwrap());
        let original = Pattern::default();
        for w in [67, 96, 67] {
            let mut target = ImageSurface::create(Format::ARgb32, w, 96).unwrap();
            let cr = Context::new(&target).unwrap();
            assert!(image.thumbnail(&source, &cr, (w, 96), [0., 0., f64::from(w), 96.]));
            drop(cr);
            assert!(source.original.get().is_none());
            assert_eq!(
                image.pixels.lock().unwrap().as_deref(),
                Some(bytes.as_slice())
            );
            let mut direct = ImageSurface::create(Format::ARgb32, w, 96).unwrap();
            let cr = Context::new(&direct).unwrap();
            cr.scale(f64::from(w) / 512., 96. / 512.);
            reference.paint(&cr, &original).unwrap();
            drop(cr);
            assert_eq!(&*target.data().unwrap(), &*direct.data().unwrap());
        }
        let mut target = ImageSurface::create(Format::ARgb32, 512, 512).unwrap();
        let cr = Context::new(&target).unwrap();
        image.paint(&cr, &source).unwrap();
        drop(cr);
        assert_eq!(&*target.data().unwrap(), prepare(rgba.clone()));
    }
    let mut cache = Cache::new(open(""), mpsc::channel().0);
    let checked = cache.opening.inputs.files[path].as_ptr();
    cache.start(&(), path, (0, 0), &mut None);
    let State::Ready(Asset::Pixels(image)) = &cache.current[path] else {
        panic!("expected a prepared picture");
    };
    if !cfg!(feature = "commands") {
        let original = image.pixels.lock().unwrap();
        assert_eq!(original.as_ref().unwrap().as_ptr(), checked);
        assert!(!cache.opening.inputs.files.contains_key(path));
    }
    let pattern = image.pattern((0, 0));
    let target = ImageSurface::create(Format::ARgb32, 512, 512).unwrap();
    let cr = Context::new(&target).unwrap();
    assert!(image.thumbnail(&pattern, &cr, (96, 96), [0., 0., 96., 96.]));
    assert_eq!(pattern.original.get().is_some(), cfg!(feature = "commands"));
    assert_eq!(image.bytes, rgba.len());
    cr.set_operator(cairo::Operator::Source);
    image.paint(&cr, &pattern).unwrap();
    drop(cr);
    let expected = prepare(rgba);
    target
        .with_data(|pixels| assert_eq!(pixels, expected))
        .unwrap();
}

#[test]
fn seeded_opening_paints_only_checked_fixed_images_at_unit_scale() {
    let dir = tempfile::tempdir().unwrap();
    let assets = dir.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    for (n, name) in ["a", "b", "c", "d"].iter().enumerate() {
        let file = std::fs::File::create(assets.join(format!("{name}.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, 512, 512);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        let pixels: Vec<u8> = (0..512 * 512)
            .flat_map(|i| [i as u8, (i / 13) as u8, n as u8, (i / 37) as u8])
            .collect();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
    }
    let plan = contract::compile(
        r#"component App:
  state on = false
  view:
    column:
      image "assets/a.png" width=96 height=96
      image "assets/b.png" width=(on ? 88 : 96) height=96
      image "assets/c.png" width=129 height=129
      if on:
        image "assets/d.png" width=96 height=96
"#,
    )
    .unwrap();
    let mut app = api::describe(dir.path(), &plan, false).unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    let open = |scale| {
        let (app, plan) = api::open_window::<false, false>(&bytes).unwrap();
        Opening::prepare(app.images, &plan, scale)
    };
    assert!(open(2).items.is_empty());
    assert!(Opening::prepare(app.images.clone(), &plan, 1)
        .items
        .is_empty());
    let fixed = contract::compile(
        r#"component App:
  state on = false
  action change:
    on = !on
  view:
    column:
      button "Change" press=change testId="change"
      column display=(on ? "none" : "flex"):
        image "assets/a.png" width=96 height=96
      image "assets/b.png" width=(on ? 192 : 96) height=96
      image (on ? "assets/c.png" : "assets/d.png") width=96 height=96
"#,
    )
    .unwrap();
    let fixed_bytes = api::encode(&app, &fixed).unwrap();
    for scale in [1, 2] {
        let (app, plan) = api::open_window::<false, false>(&fixed_bytes).unwrap();
        let opening = Opening::prepare(app.images, &plan, scale);
        let mut cache = Cache::new(opening, mpsc::channel().0);
        let mut host: crate::Host =
            crate::Host::boot_product(plan, "/", (), (), (360, 480), api::desktop_links()).unwrap();
        for active in [false, true, false] {
            host.frame().unwrap();
            let rows = host.engine.image_and_vector_rows().unwrap().0;
            let (_, sizes) = cache.resolve(&(), host.snapshot(), &rows, 16.);
            assert_eq!(sizes.len(), 3);
            let changing = if active {
                "assets/c.png"
            } else {
                "assets/d.png"
            };
            assert!(sizes.iter().any(|size| size.source == changing));
            for path in ["assets/a.png", "assets/b.png"] {
                assert_eq!(
                    cache.opening.inputs.files.contains_key(path),
                    cfg!(feature = "commands")
                );
            }
            for path in ["assets/c.png", "assets/d.png"] {
                assert!(cache.opening.inputs.files.contains_key(path));
            }
            host.press(host.find("change").unwrap()).unwrap();
        }
    }
    let original_bytes = app.images.files.remove("assets/a.png").unwrap();
    for size in [96, 80, 88] {
        let opening = open(1);
        assert_eq!(opening.items.len(), 1);
        let mut cache = Cache::new(opening, mpsc::channel().0);
        let path = "assets/a.png";
        cache.start(&(), path, (0, 0), &mut None);
        assert!(cache.opening.items.is_empty());
        assert!(cache.opening.inputs.files.contains_key(path));
        let State::Ready(Asset::Pixels(prepared)) = &cache.current[path] else {
            panic!("missing checked image");
        };
        let source = Sources::default().for_image(prepared, (0, 0));
        let preview = source.preview.take().unwrap();
        assert_eq!((preview.width(), preview.height()), (96, 96));
        let first = preview.to_raw_none();
        source.preview.replace(Some(preview));
        let paint = |image: &Decoded, pattern: &Pattern, n| {
            let mut target = cairo::ImageSurface::create(cairo::Format::ARgb32, n, n).unwrap();
            let cr = cairo::Context::new(&target).unwrap();
            let bounds = [0., 0., n as f64, n as f64];
            if !image.thumbnail(pattern, &cr, (n, n), bounds) {
                cr.scale(n as f64 / 512., n as f64 / 512.);
                image.paint(&cr, pattern).unwrap();
            }
            drop(cr);
            let pixels = target.data().unwrap().to_vec();
            pixels
        };
        let reference = Decoded::new(api::png(&original_bytes).unwrap());
        let original = Sources::default().for_image(&reference, (0, 0));
        for n in [size, 192] {
            assert_eq!(paint(prepared, &source, n), paint(&reference, &original, n));
        }
        let small = source.small.get().unwrap().as_ref().unwrap();
        assert_eq!(small.width(), size);
        if size == 96 {
            assert_eq!(small.to_raw_none(), first);
        } else if size == 80 {
            let preview = source.preview.take().unwrap();
            assert_eq!(preview.to_raw_none(), first);
            source.preview.set(Some(preview));
        } else {
            // The two reductions together would exceed one sixteenth of 512 x 512.
            assert!(source.preview.take().is_none());
            continue;
        }
        let target = cairo::ImageSurface::create(cairo::Format::ARgb32, 96, 96).unwrap();
        let cr = cairo::Context::new(&target).unwrap();
        assert!(prepared.thumbnail(&source, &cr, (96, 96), [0., 0., 96., 96.]));
        assert_eq!(
            paint(prepared, &source, 96),
            paint(&reference, &original, 96)
        );
    }
}

#[test]
fn seeded_a_window_reads_an_extension_in_any_case() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    let svg = r##"<svg viewBox="0 0 8 8"><path d="M0 0H8V8Z" fill="#f00"/></svg>"##;
    std::fs::write(dir.path().join("assets/Logo.SVG"), svg).unwrap();
    let plan = "component App:\n  view:\n    image \"assets/Logo.SVG\"\n";
    let app = api::describe(dir.path(), &contract::compile(plan).unwrap(), false).unwrap();
    let mut cache = Cache::new(app.images, mpsc::channel().0);
    cache.start(&(), "assets/Logo.SVG", (8, 8), &mut None);
    let state = &cache.current["assets/Logo.SVG"];
    assert!(matches!(state, State::Ready(Asset::Illustration(..))));
}

#[test]
fn seeded_an_svg_without_a_size_has_its_view_box_or_300_by_150() {
    for (root, size) in [
        ("", (300., 150.)),
        (r#"viewBox="0 0 24 12""#, (24., 12.)),
        (r#"width="40" viewBox="0 0 24 12""#, (40., 20.)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        let svg = format!(r##"<svg {root}><path d="M0 0H8V8Z" fill="#f00"/></svg>"##);
        std::fs::write(dir.path().join("assets/a.svg"), svg).unwrap();
        let plan = "component App:\n  view:\n    image \"assets/a.svg\"\n";
        let app = api::describe(dir.path(), &contract::compile(plan).unwrap(), false).unwrap();
        let mut cache = Cache::new(app.images, mpsc::channel().0);
        cache.start(&(), "assets/a.svg", (8, 8), &mut None);
        let State::Ready(image) = &cache.current["assets/a.svg"] else {
            panic!("{root} is not ready");
        };
        assert_eq!(image.dimensions(), size, "{root}");
    }
}

#[cfg(feature = "commands")]
#[test]
fn seeded_collection_files_ignore_retired_decodes_even_for_reused_handles() {
    let (send, _events) = std::sync::mpsc::channel();
    let mut cache = Cache::new(api::Images::default(), send);
    let url = "app:/tmp/picked/test/0".to_string();
    cache.current.insert(url.clone(), State::Pending(1));
    cache.displayed.insert((1, 0), url.clone());
    cache.pending = 1;
    cache.serial = 1;
    let plan = contract::compile("component App:\n  view:\n    text \"Files\"\n").unwrap();
    let host: crate::Host = crate::Host::boot(plan, "/", (), (), (100, 100)).unwrap();
    cache.revoke(&host);
    assert_eq!(cache.serial, 1);
    assert!(cache.displayed.is_empty());
    assert!(cache.current.is_empty());
    cache.start(&(), &url, (0, 0), &mut None);
    assert!(matches!(cache.current[&url], State::Failed(_)));
    cache.current.insert(url.clone(), State::Pending(2));
    cache.pending += 1;
    cache.finish(url.clone(), 1, Loaded::failed());
    assert_eq!(cache.pending, 1);
    assert!(matches!(cache.current[&url], State::Pending(2)));
    cache.finish(url.clone(), 2, Loaded::failed());
    assert_eq!(cache.pending, 0);
    assert!(matches!(cache.current[&url], State::Failed(_)));
}

#[cfg(feature = "commands")]
#[test]
fn seeded_photo_that_the_person_picked_reaches_the_computers_decoder() {
    let (send, events) = std::sync::mpsc::channel();
    let codec = heif::Codec::decoding(|bytes, edge| {
        // A panic on this thread would leave the test waiting, so refuse instead.
        if bytes != include_bytes!("../photos/quarters.heic") || edge != 1024 {
            return Err(format!("{} bytes for {edge} pixels", bytes.len()));
        }
        let raster = api::Raster {
            width: 1,
            height: 2,
            rgba: vec![255; 8],
        };
        Ok((raster, (64, 128)))
    });
    let mut cache = Cache::with_codec(api::Images::default(), send, codec);
    let url = "app:/tmp/picked/test/0".to_string();
    let photo = include_bytes!("../photos/quarters.heic");
    let preview = forms::files::tests::picked("IMG_1.HEIC", photo);
    cache.imports.previews.insert(url.clone(), preview);
    cache.start(&(), &url, (0, 0), &mut None);
    let Ok(Action::Image(source, serial, image)) = events.recv() else {
        panic!("expected a picture")
    };
    cache.finish(source, serial, image);
    let State::Ready(image) = &cache.current[&url] else {
        panic!("the photo is shown")
    };
    assert_eq!(image.dimensions(), (64., 128.));
}

#[cfg(feature = "clipboard-paste")]
#[test]
fn a_pasted_picture_shows_in_its_own_window() {
    let folder = tempfile::tempdir().unwrap();
    let mut png = Vec::new();
    let mut writer = png::Encoder::new(&mut png, 2, 1).write_header().unwrap();
    writer.write_image_data(&[0, 255]).unwrap();
    writer.finish().unwrap();
    let pasted = api::pasted::Pasted::default();
    let picture = api::pasted::Picture::save(&png, folder.path(), "one").unwrap();
    let url = pasted.keep("one", picture).unwrap();
    for (pasted, shown) in [(Some(pasted), true), (Some(Default::default()), false)] {
        let (send, events) = std::sync::mpsc::channel();
        let mut inputs = api::Images::default();
        inputs.pasted = pasted;
        let mut cache = Cache::new(inputs, send);
        assert_eq!(cache.permits(&url), shown);
        if shown {
            cache.start(&(), &url, (80, 60), &mut None);
            let Ok(Action::Image(source, serial, image)) = events.recv() else {
                panic!("expected a picture")
            };
            cache.finish(source, serial, image);
            let State::Ready(image) = &cache.current[&url] else {
                panic!("the picture is shown")
            };
            assert_eq!(image.dimensions(), (2., 1.));
        }
    }
}

#[cfg(all(feature = "commands", feature = "reads", feature = "wayland-desktop"))]
#[test]
fn seeded_picked_photos_keep_to_the_limit_of_their_format() {
    let mut heic = include_bytes!("../photos/quarters.heic").to_vec();
    heic.resize((8 << 20) + 1, 0);
    let jpeg = photos::padded(&photos::jpeg(4000, 3000), 9 << 20);
    for (bytes, fails) in [(jpeg, None), (heic, Some("8 MiB"))] {
        let (send, events) = std::sync::mpsc::channel();
        let codec = heif::Codec::decoding(|_, _| Err("the decoder was asked".into()));
        let mut cache = Cache::with_codec(api::Images::default(), send, codec);
        let url = "app:/tmp/picked/test/0".to_string();
        let preview = forms::files::tests::picked("IMG_1", &bytes);
        cache.imports.previews.insert(url.clone(), preview);
        cache.start(&(), &url, (80, 60), &mut None);
        let Ok(Action::Image(source, serial, image)) = events.recv() else {
            panic!("expected a picture")
        };
        cache.finish(source, serial, image);
        match (&cache.current[&url], fails) {
            (State::Ready(image), None) => assert_eq!(image.dimensions(), (4000., 3000.)),
            (State::Failed(error), Some(limit)) => assert!(error.contains(limit), "{error}"),
            (State::Failed(error) | State::Undecoded(error), _) => panic!("{error}"),
            _ => panic!("the photo is shown"),
        }
    }
}

#[cfg(all(feature = "account", feature = "commands"))]
impl Photo {
    pub(in crate::desktop) fn ready(&self) -> bool {
        self.asset.is_some()
    }
}

#[test]
fn seeded_checked_pngs_expand_opaque_pixels_in_window_order() {
    use png::ColorType::{Rgb, Rgba};
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    let paths = ["assets/opaque.png", "assets/alpha.png"];
    let samples = [[17, 31, 89, 255], [200, 0, 100, 128]];
    for (i, path) in paths.iter().enumerate() {
        let file = std::fs::File::create(dir.path().join(path)).unwrap();
        let mut encoder = png::Encoder::new(file, 512, 512);
        encoder.set_color([Rgb, Rgba][i]);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&samples[i][..3 + i].repeat(512 * 512))
            .unwrap();
        writer.finish().unwrap();
    }
    for (view, visible) in [
        (r#"image "assets/opaque.png" width=96 height=96"#, true),
        ("if on:\n        image \"assets/opaque.png\"", false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state on = false\n  view:\n    column:\n      {view}\n"
        ))
        .unwrap();
        let app = api::describe(dir.path(), &plan, false).unwrap();
        let bytes = api::encode(&app, &plan).unwrap();
        let (app, _) = api::open_window::<false, false>(&bytes).unwrap();
        let mut images = app.images;
        assert_eq!(images.take_initial(paths[0]).is_some(), visible);
    }
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      image "assets/opaque.png" width=96 height=96
      image "assets/alpha.png" width=96 height=96
"#,
    )
    .unwrap();
    let app = api::describe(dir.path(), &plan, false).unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    let (app, _) = api::open_window::<false, false>(&bytes).unwrap();
    let mut images = app.images;
    for (i, path) in paths.iter().enumerate() {
        let mut copy = images.clone();
        assert!(copy.take_initial(path).unwrap().rgba == samples[i].repeat(512 * 512));
        let mut changed = images.clone();
        changed.files.get_mut(*path).unwrap()[34] ^= 1;
        assert!(changed.take_initial_pixels(path, None, prepare).is_none());
        assert!(images
            .take_initial_pixels(path, Some((256, 256)), prepare)
            .is_none());
        let mut converted = false;
        let (w, h, data) = images
            .take_initial_pixels(path, Some((96, 96)), |rgba| {
                converted = true;
                prepare(rgba)
            })
            .unwrap();
        assert_eq!(converted, i == 1, "only rows with alpha need conversion");
        assert_eq!((w, h), (512, 512));
        let expected = [0xff111f59u32, 0x80640032][i].to_ne_bytes();
        assert!(data == expected.repeat(512 * 512));
        assert!(images.take_initial(path).is_none());
    }
}

#[cfg(feature = "providers")]
#[path = "saved.rs"]
mod saved;

#[cfg(feature = "reads")]
#[path = "source_pictures.rs"]
mod source_pictures;

#[cfg(all(feature = "reads", feature = "wayland-desktop"))]
#[path = "../photos/large.rs"]
mod photos;

#[cfg(all(feature = "reads", feature = "wayland-desktop"))]
mod large {
    use super::*;
    use photos::{framed, jpeg, near, padded, png, turned, TURNED};

    const PAGE: &str = r#"type Row = { id: number }
source rows() -> Row[]:
  url "https://photos.example/rows"
component App:
  state told = ""
  action loaded(e: ImageLoadEvent):
    told = `${told}${e.naturalWidth}x${e.naturalHeight}.`
  action failed(reason: string):
    told = `${told}${reason}.`
  view:
    column align-items="start":
      image "SOURCE" width=80 height=60 load=loaded error=failed testId="photo"
      text told testId="told"
"#;

    /// Answers with each file in turn, and then with none.
    struct Web(RefCell<Vec<Vec<u8>>>);
    impl crate::Http for Web {
        fn image(&self, _: String, answer: Box<dyn FnOnce(Option<Vec<u8>>) + Send>) -> bool {
            answer(self.0.borrow_mut().pop());
            true
        }
    }

    struct Window {
        host: crate::Host,
        cache: Cache,
        events: mpsc::Receiver<Action>,
        web: Web,
        rows: Vec<ImageNodeRow>,
    }

    impl Window {
        fn open(source: &str, web: Vec<Vec<u8>>, packed: Option<&[u8]>) -> Self {
            Self::page(PAGE, source, web, packed)
        }

        fn page(page: &str, source: &str, mut web: Vec<Vec<u8>>, packed: Option<&[u8]>) -> Self {
            let plan = contract::compile(&page.replace("SOURCE", source)).unwrap();
            let root = tempfile::tempdir().unwrap();
            std::fs::create_dir(root.path().join("assets")).unwrap();
            if let Some(bytes) = packed {
                let file = source.split('"').next().unwrap();
                std::fs::write(root.path().join(file), bytes).unwrap();
            }
            let app = api::describe(root.path(), &plan, false).unwrap();
            let mut host: crate::Host =
                crate::Host::boot_product(plan, "/", (), (), (360, 240), api::desktop_links())
                    .unwrap();
            host.frame().unwrap();
            let (send, events) = mpsc::channel();
            web.reverse();
            Self {
                cache: Cache::new(app.images, send),
                rows: host.engine.image_and_vector_rows().unwrap().0,
                web: Web(web.into()),
                host,
                events,
            }
        }

        /// The photo and the natural size that the layout gets.
        fn resolve(&mut self) -> (Photo, Option<(f32, f32)>) {
            let scene = self.host.snapshot();
            let (mut photos, sizes) = self.cache.resolve(&self.web, scene, &self.rows, 16.);
            let photo = photos.remove(&self.rows[0].node).unwrap();
            (photo, sizes.first().map(|s| (s.width, s.height)))
        }

        fn answer(&mut self) -> (String, u64, Loaded) {
            let limit = std::time::Duration::from_secs(20);
            let Ok(Action::Image(url, serial, image)) = self.events.recv_timeout(limit) else {
                panic!("expected a picture")
            };
            (url, serial, image)
        }

        fn arrive(&mut self) {
            let (url, serial, image) = self.answer();
            self.cache.finish(url, serial, image);
        }

        fn told(&mut self) -> String {
            let scene = self.host.snapshot();
            let outcomes = self.cache.outcomes(scene, &self.rows, &HashMap::new(), 16.);
            deliver(&mut self.host.engine, outcomes).unwrap();
            self.host.settle().unwrap();
            self.host.frame().unwrap();
            self.host.text("told").unwrap_or_default()
        }
    }

    /// The corners of the photo on `device` pixels.
    fn painted(photo: &Photo, sources: &mut Sources, device: (i32, i32)) -> [[u8; 3]; 4] {
        let ink = rgba(0xff);
        let mut shown = photo
            .compose((80, 60), device, sources, false, ink)
            .unwrap();
        let (stride, (w, h)) = (shown.stride(), device);
        let data = shown.data().unwrap();
        [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].map(|(x, y)| {
            let at = (y * stride + x * 4) as usize;
            let [_, r, g, b] =
                u32::from_ne_bytes(data[at..at + 4].try_into().unwrap()).to_be_bytes();
            [r, g, b]
        })
    }

    fn width(photo: &Photo) -> u32 {
        let Some(Asset::Pixels(p)) = &photo.asset else {
            panic!("no picture")
        };
        p.width
    }

    const URL: &str = "https://photos.example/a.jpg";

    #[test]
    fn seeded_a_phones_photo_shows_upright_from_the_package_and_the_network() {
        let photo = jpeg(4000, 3000);
        for (orientation, corners) in (1..).zip(TURNED) {
            for (name, (w, h), bytes) in [
                ("a.jpg", (4000, 3000), turned(&photo, orientation)),
                ("a.png", (400, 300), png(400, 300, orientation)),
            ] {
                let (w, h) = if orientation < 5 { (w, h) } else { (h, w) };
                let mut web = Window::open(URL, vec![bytes.clone()], None);
                web.resolve();
                web.arrive();
                let packed = Window::open(&format!("assets/{name}"), vec![], Some(&bytes));
                for mut window in [web, packed] {
                    let (photo, size) = window.resolve();
                    assert_eq!(size, Some((w as f32, h as f32)), "{name} {orientation}");
                    let painted = painted(&photo, &mut Sources::default(), (80, 60));
                    for (got, corner) in painted.into_iter().zip(corners) {
                        assert!(
                            near(got, corner),
                            "{name} {orientation}: {got:?} for {corner:?}"
                        );
                    }
                    assert_eq!(window.told(), format!("{w}x{h}."), "{name} {orientation}");
                }
            }
        }
    }

    /// A box as wide as the turned picture is high shows all of it with `contain`, between two
    /// empty sides, and its middle with `cover`.
    #[test]
    fn a_turned_png_fits_its_box_by_its_upright_shape() {
        let bytes = png(400, 200, 6);
        for (fit, sides, middle) in [("contain", 0, 220), ("cover", 220, 220)] {
            let source = format!("assets/a.png\" object-fit=\"{fit}");
            let mut window = Window::open(&source, vec![], Some(&bytes));
            let (photo, _) = window.resolve();
            let ink = rgba(0xff);
            let mut shown = photo
                .compose((80, 60), (80, 60), &mut Sources::default(), false, ink)
                .unwrap();
            let stride = shown.stride() as usize;
            let data = shown.data().unwrap();
            // The upright picture has red in its top right quarter.
            let red = |x: usize| {
                let at = 20 * stride + x * 4;
                (u32::from_ne_bytes(data[at..at + 4].try_into().unwrap()) >> 16) as u8
            };
            assert_eq!((red(78), red(50)), (sides, middle), "{fit}");
        }
    }

    /// The stand-in is shown until the photo is here, or for good when it fails. Only the photo
    /// has a size and runs a handler.
    #[test]
    fn seeded_a_stand_in_shows_until_the_photo_is_here() {
        let (photo, small) = (jpeg(400, 300), jpeg(40, 30));
        let small_url = "https://photos.example/small.jpg";
        let page = format!("{URL}\" placeholder=\"{small_url}");
        for loads in [true, false] {
            let answer = if loads { photo.clone() } else { vec![0] };
            let mut window = Window::open(&page, vec![answer, small.clone()], None);
            window.resolve();
            let mut answers = [window.answer(), window.answer()];
            answers.sort_by_key(|(url, ..)| url == URL);
            let [stand_in, own] = answers;
            window.cache.finish(stand_in.0, stand_in.1, stand_in.2);
            let (shown, size) = window.resolve();
            assert_eq!((width(&shown), size), (40, None));
            assert_eq!(window.told(), "");
            window.cache.finish(own.0, own.1, own.2);
            let (shown, size) = window.resolve();
            if loads {
                assert_eq!((width(&shown), size), (100, Some((400., 300.))));
                assert_eq!(window.told(), "400x300.");
                window.resolve();
                assert!(!window.cache.current.contains_key(small_url));
            } else {
                assert_eq!((width(&shown), size), (40, None));
                let told = window.told();
                assert_ne!(told, "");
                window.resolve();
                assert_eq!(window.told(), told, "the failure is told once");
            }
        }
    }

    /// A photo that is here at once does not ask for its stand-in.
    #[test]
    fn seeded_a_photo_from_the_package_needs_no_stand_in() {
        let page = "assets/a.png\" placeholder=\"https://photos.example/small.jpg";
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 4, 3);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[255; 48]).unwrap();
        writer.finish().unwrap();
        let mut window = Window::open(page, vec![], Some(&png));
        let (_, size) = window.resolve();
        assert_eq!(size, Some((4., 3.)));
        assert_eq!(window.cache.current.len(), 1);
    }

    #[test]
    fn seeded_a_photo_gets_more_pixels_when_its_box_grows() {
        // The window's painter keeps the pixels that it took.
        let mut sources = Sources::default();
        // The file is kept, so the second answer is never asked for.
        let files = vec![jpeg(4000, 3000), vec![]];
        let mut window = Window::open(URL, files, None);
        window.resolve();
        window.arrive();
        let (small, _) = window.resolve();
        assert_eq!(width(&small), 84);
        painted(&small, &mut sources, (84, 63));
        assert!(window.events.try_recv().is_err(), "it covers this box");
        let file = |photo: &Photo| match &photo.asset {
            Some(Asset::Pixels(p)) => p.file().map(Arc::as_ptr),
            _ => None,
        };
        let kept = file(&small).unwrap();
        painted(&small, &mut sources, (800, 600));
        window.arrive();
        window.resolve();
        window.arrive();
        let (small, _) = window.resolve();
        assert_eq!(width(&small), 1000);
        assert_eq!(file(&small), Some(kept), "the file is copied");
        // Two frames ask once.
        painted(&small, &mut sources, (1600, 1200));
        painted(&small, &mut sources, (1600, 1200));
        window.arrive();
        let (waiting, size) = window.resolve();
        assert_eq!((width(&waiting), size), (1000, Some((4000., 3000.))));
        window.arrive();
        let (large, _) = window.resolve();
        assert_eq!(width(&large), 2000);
        painted(&large, &mut sources, (3000, 2250));
        assert!(window.events.try_recv().is_err(), "there is no more to get");
        assert_eq!(window.web.0.borrow().len(), 1);
        assert_eq!(window.told(), "4000x3000.");
    }

    #[test]
    fn seeded_a_photo_gets_all_its_pixels_when_object_fit_becomes_none() {
        let mut sources = Sources::default();
        let mut window = Window::open(URL, vec![jpeg(4000, 3000)], None);
        window.resolve();
        window.arrive();
        window.resolve();
        window.rows[0].fit = 4;
        painted(&window.resolve().0, &mut sources, (80, 60));
        window.arrive();
        window.resolve();
        window.arrive();
        assert_eq!(width(&window.resolve().0), 2000);
    }

    #[test]
    fn seeded_a_photo_that_can_be_shown_larger_keeps_its_pixels() {
        use crate::desktop::backend::Backend;
        let around = |style: &str| {
            let page = PAGE.replace(
                "align-items=\"start\"",
                &format!("align-items=\"start\" {style}"),
            );
            let mut window = Window::page(&page, URL, vec![jpeg(400, 300)], None);
            window.cache.enlarge(&window.host.surface(), &window.rows);
            window.resolve();
            window.arrive();
            width(&window.resolve().0)
        };
        assert_eq!(around("translate=\"4px 0\""), 100);
        assert_eq!(around("scale=0.5"), 100);
        assert_eq!(around("scale=2"), 400);
        let mut window = Window::open(URL, vec![jpeg(400, 300)], None);
        window.resolve();
        window.arrive();
        // A gesture that comes later gets them from the file.
        window.cache.enlarged.insert(window.rows[0].node);
        assert_eq!(width(&window.resolve().0), 100);
        window.arrive();
        window.resolve();
        window.arrive();
        assert_eq!(width(&window.resolve().0), 400);
        window.resolve();
        assert!(window.events.try_recv().is_err(), "it asks once");
    }

    #[test]
    fn seeded_a_growing_photo_is_not_counted_beside_the_one_it_replaces() {
        const MIB: usize = 1 << 20;
        let mut sources = Sources::default();
        // Two copies of this file are above `KEPT`.
        let files = vec![padded(&jpeg(4000, 3000), 17 * MIB), vec![]];
        let mut window = Window::open(URL, files, None);
        // The largest of the three pictures fits beside this one only alone.
        let pixels = (8, 8, vec![0; HELD - 13 * MIB]);
        let other = State::Ready(Asset::Pixels(Decoded::sized(pixels, (8, 8), None)));
        window.cache.current.insert("other".into(), other);
        window.cache.displayed.insert((u32::MAX, 0), "other".into());
        let url = URL.to_owned();
        window.cache.start(&window.web, &url, (80, 60), &mut None);
        window.arrive();
        for (larger, wide) in [((800, 600), 1000), ((1600, 1200), 2000)] {
            let (shown, _) = window.resolve();
            painted(&shown, &mut sources, larger);
            window.arrive();
            window.resolve();
            window.arrive();
            assert_eq!(width(&window.resolve().0), wide);
        }
        assert_eq!(window.web.0.borrow().len(), 1, "the file is fetched again");
    }

    #[test]
    fn seeded_a_photo_stays_when_its_larger_picture_cannot_load() {
        // The window's painter keeps the pixels that it took.
        let mut sources = Sources::default();
        let mut file = jpeg(4000, 3000);
        // Too large to keep beside its pixels, so a larger box fetches it again.
        file.resize(KEPT, 0);
        let mut window = Window::open(URL, vec![file.clone(), b"gone".to_vec()], None);
        window.cache.current.insert("other".into(), {
            let larger = Larger {
                source: String::new(),
                serial: 0,
                cover: (0, 0),
                file: Some(vec![0].into()),
                events: window.cache.events.clone(),
                asked: false.into(),
            };
            let pixels = (1, 1, vec![0; 4]);
            State::Ready(Asset::Pixels(Decoded::sized(pixels, (8, 8), Some(larger))))
        });
        window.cache.displayed.insert((u32::MAX, 0), "other".into());
        let url = URL.to_owned();
        window.cache.start(&window.web, &url, (80, 60), &mut None);
        window.arrive();
        let (small, _) = window.resolve();
        painted(&small, &mut sources, (1600, 1200));
        window.arrive();
        window.resolve();
        window.arrive();
        let (still, _) = window.resolve();
        assert_eq!(width(&still), 84);
        assert!(
            window.web.0.borrow().is_empty(),
            "the file was asked for again"
        );
        painted(&still, &mut sources, (1600, 1200));
        assert!(window.events.try_recv().is_err(), "it asks once");
        assert_eq!(window.told(), "4000x3000.");
    }

    #[test]
    fn seeded_a_picture_over_the_limit_reports_the_reason_once() {
        let photo = jpeg(64, 64);
        for (bytes, limit) in [
            (framed(&photo, 0xc0, 9000, 9000), "64 megapixels"),
            (framed(&photo, 0xc2, 4000, 3000), "4 megapixels"),
        ] {
            let mut window = Window::open(URL, vec![bytes], None);
            window.resolve();
            window.arrive();
            assert!(window.resolve().0.failed);
            let told = window.told();
            assert!(told.contains(limit), "{told}");
            window.resolve();
            assert_eq!(window.told(), told);
        }
    }
}
