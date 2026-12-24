use super::*;
use exact_windows::{Display, Held, Input};
use std::{sync::mpsc, time::Duration};

pub(super) fn listing(
    names: &[String],
) -> (
    tempfile::TempDir,
    Display<DirectoryCalls>,
    mpsc::Receiver<String>,
    mpsc::Receiver<()>,
) {
    let temp = tempfile::tempdir().unwrap();
    for name in names {
        fs::write(temp.path().join(name), "").unwrap();
    }
    let (wake, wait) = mpsc::channel();
    let calls = Folder::open(temp.path()).unwrap().worker().unwrap();
    let mut app = Display::with_calls(plan().unwrap(), calls, (640, 480), 96, move || {
        let _ = wake.send(());
    })
    .unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    settle(&mut app, &wait);
    let (copy, receive) = mpsc::channel();
    app.host
        .on_copy(move |value| copy.send(value.to_owned()).unwrap());
    (temp, app, receive, wait)
}

pub(super) fn settle(app: &mut Display<DirectoryCalls>, wait: &mpsc::Receiver<()>) {
    let show = |frame, _| Ok(frame);
    while app.host.unanswered() > 0 {
        wait.recv_timeout(Duration::from_secs(10)).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
    }
    if let Some(deadline) = app.host.deadline() {
        app.host.wake(deadline).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
    }
    assert!(app.host.deadline().is_none());
}

pub(super) fn key(app: &mut Display<DirectoryCalls>, name: &'static str, held: Held) {
    app.dispatch(Input::Stroke(name, held, false), |frame, _| Ok(frame))
        .unwrap();
}

#[test]
fn seeded_filter_retires_queued_and_returning_file_buttons() {
    let names: Vec<_> = (0..40).map(|i| format!("Note {i:02}.txt")).collect();
    let (root, mut app, copies, _wait) = listing(&names);
    let show = |frame, _| Ok(frame);
    let buttons = app.targets().watch_buttons();
    app.dispatch(Input::Expose, show).unwrap();
    let row = |n: usize| {
        buttons
            .current()
            .iter()
            .find(|b| b.name == format!("{}, 0 bytes", names[n]))
            .map(|b| b.id)
    };
    let shortcut = |name: &str| {
        buttons
            .current()
            .iter()
            .find(|b| b.name == name)
            .map(|b| b.shortcuts.clone())
    };
    assert_eq!(shortcut("Refresh").as_deref(), Some("F5"));
    assert_eq!(shortcut("Note 00.txt, 0 bytes").as_deref(), Some(""));
    let first = row(0).expect("visible first file");
    assert!(row(39).is_none());
    assert!(!buttons
        .current()
        .iter()
        .any(|b| b.name.contains(root.path().to_str().unwrap())));
    let queued = buttons.invoke(first).unwrap();
    let (face, shown) = app.input_face().unwrap();
    let mut filter = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    for value in ["39", ""] {
        let edit = filter.replace(0..filter.units(), value).unwrap().unwrap();
        app.deliver(app.targets().edit(edit), show).unwrap();
        assert!(buttons.invoke(first).is_none());
        assert!(buttons.focus(first).is_none());
        assert_eq!(row(39).is_some(), !value.is_empty());
    }
    app.deliver(queued, show).unwrap();
    assert!(app.host.find("preview").is_none());
    let fresh = row(0).unwrap();
    assert_ne!(fresh, first);
    app.deliver(buttons.invoke(fresh).unwrap(), show).unwrap();
    assert_eq!(
        app.host
            .snapshot()
            .name(app.host.find("preview").unwrap())
            .as_deref(),
        Some("Preview Note 00.txt, 0 bytes")
    );
    assert_eq!(app.host.focus(), app.host.find("preview"));
    assert_eq!(
        shortcut("Copy name of Note 00.txt").as_deref(),
        Some("Control+C")
    );
    assert_eq!(app.input_face().unwrap().0.field, face.field);
    assert!(copies.try_recv().is_err());
}

#[test]
fn seeded_return_to_the_same_photo_group_restores_pixels() {
    let (root, mut app, _, wait) = listing(&["frame.png".into()]);
    let red = sample_pixels(1, 1, &[255, 0, 0, 255]);
    fs::write(root.path().join("frame.png"), red).unwrap();
    press(&mut app, "photos");
    settle(&mut app, &wait);
    let middle = |app: &Display<DirectoryCalls>| {
        let page = app.host.presented().unwrap();
        let tile = app.host.find("tile-0").unwrap();
        let rect = page.controls.iter().find(|c| c.node == tile).unwrap().rect;
        page.frame
            .pixel(rect.x + rect.w / 2, rect.y + rect.h / 2)
            .unwrap()
    };
    let first = middle(&app);
    assert_eq!(first, 0xffff0000);
    press(&mut app, "preview");
    settle(&mut app, &wait);
    press(&mut app, "expand");
    key(&mut app, "Escape", Held::default());
    key(&mut app, "Escape", Held::default());
    settle(&mut app, &wait);
    assert_eq!(middle(&app), first);
}

#[test]
fn hourly_seeded_large_local_photo_keeps_the_camera_orientation_and_the_embedded_limit() {
    use image::{codecs::jpeg::JpegEncoder, ExtendedColorType, ImageEncoder};
    let mut jpeg = Vec::new();
    let mut encoder = JpegEncoder::new(&mut jpeg);
    // Little-endian TIFF with a single 90° clockwise orientation.
    encoder
        .set_exif_metadata(vec![
            73, 73, 42, 0, 8, 0, 0, 0, 1, 0, 18, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
        ])
        .unwrap();
    let mut bands = vec![20; 4096 * 1025];
    bands[4096 * 512..].fill(210);
    encoder
        .write_image(&bands, 4096, 1025, ExtendedColorType::L8)
        .unwrap();
    assert!(exact_linux_api::raster(&jpeg).is_err());
    assert!(PicturePreview::default().publish(&jpeg).is_err());
    #[cfg(feature = "embedded-pictures")]
    {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let encoded = STANDARD.encode(&jpeg);
        assert!(encoded.len() < 1 << 20);
        assert!(PicturePreview::local_files().embedded(&encoded).is_err());
    }
    let reduced = |bytes: &[u8]| exact_linux_api::Raster::reduced_jpeg(bytes, 192);
    assert!(reduced(&jpeg[..jpeg.len() - 2]).is_none());
    let mut invalid = jpeg.clone();
    let frame = invalid.windows(2).position(|p| p == [0xff, 0xc0]).unwrap();
    invalid[frame + 1] = 0xc2;
    assert!(reduced(&invalid).is_none(), "progressive frame");
    invalid[frame + 1] = 0xc0;
    invalid[frame + 5..frame + 7].copy_from_slice(&4097u16.to_be_bytes());
    assert!(reduced(&invalid).is_none(), "more than 16 Mi-pixels");
    let (root, mut app, _, wait) = listing(&["rotated.jpg".into()]);
    let file = root.path().join("rotated.jpg");
    fs::write(&file, &jpeg).unwrap();
    press(&mut app, "photos");
    settle(&mut app, &wait);
    assert!(app.host.find("thumb-0").is_some());
    press(&mut app, "tile-0");
    press(&mut app, "preview");
    settle(&mut app, &wait);
    assert_eq!(app.host.text("dimensions").as_deref(), Some("1025 × 4096"));
    key(
        &mut app,
        "Enter",
        Held {
            control: true,
            ..Held::default()
        },
    );
    let frame = &app.host.presented().unwrap().frame;
    assert!(frame.pixel(300, 240).unwrap() & 255 > 190);
    assert!(frame.pixel(340, 240).unwrap() & 255 < 40);
}

#[test]
fn seeded_expanded_photo_blends_neighbouring_columns() {
    let (root, mut app, _, wait) = listing(&["bands.png".into()]);
    let png = sample_pixels(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]);
    fs::write(root.path().join("bands.png"), png).unwrap();
    key(&mut app, "Home", Held::default());
    press(&mut app, "preview");
    settle(&mut app, &wait);
    key(
        &mut app,
        "Enter",
        Held {
            control: true,
            ..Held::default()
        },
    );
    let frame = &app.host.presented().unwrap().frame;
    let middle = frame.pixel(320, 240).unwrap();
    assert_eq!(middle & 0xff00_ff00, 0xff00_0000);
    assert!((124..=131).contains(&(middle >> 16 & 255)), "{middle:x}");
    assert!((124..=131).contains(&(middle & 255)), "{middle:x}");
}

#[test]
fn hourly_seeded_expanded_photo_keeps_the_snapshot_and_returns_to_the_right_view() {
    let names = [
        "1.png", "2.png", "3.png", "4.png", "5.png", "5.txt", "6.png",
    ]
    .map(String::from);
    let (root, mut app, copy, wait) = listing(&names);
    let file = root.path().join("1.png");
    fs::write(&file, sample(160, 240)).unwrap();
    fs::write(root.path().join("4.png"), sample(416, 128)).unwrap();
    fs::write(root.path().join("6.png"), sample(145, 277)).unwrap();
    let plain = Held::default();
    let ctrl = Held {
        control: true,
        ..plain
    };
    key(&mut app, "Home", plain);
    press(&mut app, "preview");
    settle(&mut app, &wait);
    assert_eq!(app.host.text("dimensions").as_deref(), Some("160 × 240"));
    fs::write(file, sample(1, 1)).unwrap();
    key(&mut app, "Enter", ctrl);
    assert_eq!(app.host.text("picture-index").as_deref(), Some("1 of 6"));
    assert!(app.host.find("entry-0").is_none());
    let height = |app: &Display<DirectoryCalls>| {
        let photo = app.host.find("photo").unwrap();
        app.host.snapshot().item(photo).unwrap().node.height
    };
    let small = height(&app);
    assert!(small >= 260., "photo only has {small} pixels");
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Resize((980, 700), 96), show).unwrap();
    assert!(height(&app) > small);
    key(&mut app, "ArrowLeft", plain);
    key(&mut app, "Escape", plain);
    assert_eq!(app.host.unanswered(), 0);
    assert_eq!(app.host.text("dimensions").as_deref(), Some("160 × 240"));
    assert!(app.host.find("entry-0").is_some());
    assert_eq!(app.host.focus(), app.host.find("preview"));
    key(&mut app, "Escape", plain);
    assert!(app.host.find("photo").is_none());

    app.dispatch(Input::Resize((640, 480), 96), show).unwrap();
    press(&mut app, "photos");
    settle(&mut app, &wait);
    press(&mut app, "tile-3");
    press(&mut app, "preview");
    settle(&mut app, &wait);
    press(&mut app, "expand");
    assert!(app.host.find("tile-3").is_none());
    press(&mut app, "next-photo");
    settle(&mut app, &wait);
    assert!(app.host.find("preview-error").is_some());
    assert!(app.host.find("photo").is_none());
    key(&mut app, "ArrowRight", plain);
    settle(&mut app, &wait);
    assert_eq!(app.host.text("dimensions").as_deref(), Some("145 × 277"));
    key(&mut app, "ArrowRight", plain);
    key(&mut app, "c", ctrl);
    assert_eq!(copy.try_recv().unwrap(), "6.png");
    key(&mut app, "Enter", ctrl);
    settle(&mut app, &wait);
    assert_eq!(app.host.text("range").as_deref(), Some("Photos 5–6 of 6"));
    assert_eq!(app.host.text("label-1").as_deref(), Some("6.png"));
    assert_eq!(app.host.text("dimensions").as_deref(), Some("145 × 277"));

    press(&mut app, "expand");
    let (x, y) = point(&app, "copy");
    app.dispatch(Input::Down(x, y), show).unwrap();
    key(&mut app, "Home", plain);
    assert_eq!(point(&app, "copy"), (x, y));
    app.dispatch(Input::Up(x, y), show).unwrap();
    assert!(copy.try_recv().is_err());
    key(&mut app, "ArrowRight", plain);
    key(&mut app, "Escape", plain);
    key(&mut app, "Escape", plain);
    settle(&mut app, &wait);
    assert!(app.host.text("detail").unwrap().starts_with("2.png"));
    assert!(app.host.find("photo").is_none());
    assert!(app.host.find("preview-error").is_none());
    assert!(app.host.find("tile-0").is_some());
}

#[test]
fn seeded_preview_copy_uses_only_the_visible_file_snapshot() {
    let (root, mut app, copies, wait) = listing(&["Trip.md".into()]);
    let path = root.path().join("Trip.md");
    let text = "朝\t🚆\r\nnotes\n";
    fs::write(&path, format!("\u{feff}{text}")).unwrap();
    let plain = Held::default();
    let ctrl = Held {
        control: true,
        ..plain
    };
    let chord = Held {
        shift: true,
        ..ctrl
    };
    let buttons = app.targets().watch_buttons();
    key(&mut app, "Home", plain);
    assert!(app.host.find("copy-text").is_none());
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    let shown = buttons.current();
    let button = shown
        .iter()
        .find(|b| b.name == "Copy text of Trip.md")
        .unwrap();
    assert_eq!(button.shortcuts, "Control+Shift+C");
    fs::write(&path, "changed").unwrap();
    let (x, y) = point(&app, "drag-text");
    let show = |f, _| Ok(f);
    app.dispatch(Input::Down(x, y), show).unwrap();
    let drag = app.host.take_drag_source((x as f32, y as f32)).unwrap();
    assert_eq!(drag.text(), text);
    app.dispatch(Input::Up(x, y), show).unwrap();
    assert!(copies.try_recv().is_err());
    assert!(app.host.find("copy").is_some());
    key(&mut app, "c", ctrl);
    assert_eq!(copies.try_recv().unwrap(), "Trip.md");
    key(&mut app, "c", chord);
    assert_eq!(copies.try_recv().unwrap(), text);
    press(&mut app, "drag-text");
    assert_eq!(app.host.focus(), app.host.find("reader"));
    press(&mut app, "copy-text");
    assert_eq!(copies.try_recv().unwrap(), text);
    key(&mut app, "Escape", plain);
    let queued = buttons.invoke(button.id).unwrap();
    key(&mut app, "Escape", plain);
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    app.deliver(queued, |f, _| Ok(f)).unwrap();
    assert!(copies.try_recv().is_err());
    press(&mut app, "copy-text");
    assert_eq!(copies.try_recv().unwrap(), "changed");
    for bytes in [b"".as_slice(), b"\0"] {
        key(&mut app, "Escape", plain);
        fs::write(&path, bytes).unwrap();
        key(&mut app, "Enter", plain);
        settle(&mut app, &wait);
        assert!(app.host.find("copy-text").is_none());
        key(&mut app, "c", chord);
        assert!(copies.try_recv().is_err());
    }
}

#[test]
fn seeded_markdown_reader_shows_a_label_but_offers_the_original_source() {
    let (root, mut app, copies, wait) = listing(&["Trip.MD".into(), "Walk.txt".into()]);
    let source = "# 朝 🚆\n\n- **Pack** [Lunch](station)\n";
    for file in ["Trip.MD", "Walk.txt"] {
        fs::write(root.path().join(file), source).unwrap();
    }
    let plain = Held::default();
    let ctrl = Held {
        control: true,
        ..plain
    };
    let buttons = app.targets().watch_buttons();
    key(&mut app, "Home", plain);
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    assert!(app.host.find("format").is_none());
    key(&mut app, "Enter", ctrl);
    assert_eq!(app.host.text("content").as_deref(), Some(source));
    let before = buttons.current();
    let format = before
        .iter()
        .find(|b| b.name == "Reading view")
        .expect("Markdown view switch");
    assert_eq!(format.shortcuts, "Control+R");
    fs::write(root.path().join("Trip.MD"), "next version").unwrap();
    key(&mut app, "r", ctrl);
    assert!(buttons.invoke(format.id).is_none());
    let shown = app.host.text("content").unwrap();
    assert!(shown.contains("朝 🚆") && shown.contains("•") && shown.contains("Pack Lunch"));
    assert!(!shown.contains("station") && !shown.contains("**"));
    assert_eq!(app.host.focus(), Some(app.host.find("reader").unwrap()));
    assert!(buttons
        .current()
        .iter()
        .any(|b| b.name == "Copy source of Trip.MD"));
    press(&mut app, "copy-text");
    assert_eq!(copies.try_recv().unwrap(), source);
    let (x, y) = point(&app, "drag-text");
    let show = |f, _| Ok(f);
    app.dispatch(Input::Down(x, y), show).unwrap();
    let drag = app.host.take_drag_source((x as f32, y as f32)).unwrap();
    assert_eq!(drag.text(), source);
    app.dispatch(Input::Up(x, y), show).unwrap();
    press(&mut app, "format");
    assert_eq!(app.host.text("content").as_deref(), Some(source));
    press(&mut app, "format");
    key(&mut app, "Escape", plain);
    key(&mut app, "Enter", ctrl);
    assert_eq!(app.host.text("content").as_deref(), Some(source));
    key(&mut app, "Escape", plain);
    key(&mut app, "Escape", plain);
    key(&mut app, "End", plain);
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    key(&mut app, "Enter", ctrl);
    key(&mut app, "r", ctrl);
    assert!(app.host.find("format").is_none());
    assert_eq!(app.host.text("content").as_deref(), Some(source));
}

#[test]
fn seeded_text_reader_finds_each_matching_line_in_the_open_copy() {
    let (root, mut app, copies, wait) = listing(&["Trip.md".into()]);
    let path = root.path().join("Trip.md");
    fs::write(&path, "Ferry at noon").unwrap();
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "ferry").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    press(&mut app, "find-text");
    settle(&mut app, &wait);
    assert_eq!(app.host.text("entry-0").as_deref(), Some("Trip.md"));

    let trip = format!(
        "{}朝 FERRY or Ferry\rStop\r{}\nLast ferry",
        "Pier\r\n".repeat(70),
        "Sea\n".repeat(60)
    );
    fs::write(&path, &trip).unwrap();
    let plain = Held::default();
    let ctrl = Held {
        control: true,
        ..plain
    };
    key(&mut app, "Home", plain);
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    let first = ("1 of 2 · Line 71", 71, "朝 FERRY or Ferry");
    let last = ("2 of 2 · Line 134", 134, "Last ferry");
    let hit = |app: &Display<DirectoryCalls>, compact, (place, line, text): (&str, usize, &str)| {
        let (label, focus) = if compact {
            ("preview-match", "preview")
        } else {
            ("match-position", "reader")
        };
        assert_eq!(app.host.text(label).as_deref(), Some(place));
        assert_eq!(app.host.focus(), app.host.find(focus));
        assert_eq!(
            app.host.text(&format!("reader-line-{line}")).as_deref(),
            Some(text)
        );
        let reader = app.host.find("reader").unwrap();
        let ports = &app.host.presented().unwrap().scrollers;
        let port = ports.iter().find(|p| p.node == reader).unwrap();
        assert!(port.offset > 0.);
        if compact {
            assert_eq!(port.port.h, 3 * 26);
        }
        port.offset
    };
    let preview = hit(&app, true, first);
    fs::write(&path, "Bridge only").unwrap();
    key(&mut app, "Enter", ctrl);
    assert!(app.host.find("format").is_none());
    let start = hit(&app, false, first);
    assert_eq!(start, preview);
    key(&mut app, "F3", plain);
    assert!(hit(&app, false, last) > start);
    key(&mut app, "F3", plain);
    hit(&app, false, first);
    key(
        &mut app,
        "F3",
        Held {
            shift: true,
            ..plain
        },
    );
    hit(&app, false, last);
    key(&mut app, "Escape", plain);
    settle(&mut app, &wait);
    hit(&app, true, last);
    key(&mut app, "Enter", ctrl);
    hit(&app, false, last);
    key(&mut app, "Escape", plain);
    key(&mut app, "Escape", plain);
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    assert_eq!(
        app.host.text("preview-match").as_deref(),
        Some("No match in this copy")
    );
    press(&mut app, "expand");
    assert_eq!(
        app.host.text("match-position").as_deref(),
        Some("No match in this copy")
    );
    assert_eq!(app.host.text("content").as_deref(), Some("Bridge only"));
    assert!(app.host.find("next-line").is_none());
    key(&mut app, "Escape", plain);
    key(&mut app, "Escape", plain);
    fs::write(&path, format!("{}Ferry", "\n".repeat(TEXT_BYTES - 5))).unwrap();
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    let end = ("1 of 1 · Line 12284", 12284, "Ferry");
    hit(&app, true, end);
    key(&mut app, "Enter", ctrl);
    hit(&app, false, end);
    assert!(app.host.find("reader-line-1").is_none());
    press(&mut app, "copy-text");
    assert_eq!(
        copies.try_recv().unwrap(),
        fs::read_to_string(path).unwrap()
    );
}

#[test]
fn seeded_sizes_round_once_after_summing_only_a_complete_file_range() {
    let (root, mut app, _, wait) = listing(&[]);
    fs::create_dir(root.path().join("a")).unwrap();
    for (name, size) in [
        ("b", 1023),
        ("c", 1536),
        ("d", 1_048_575),
        ("e", 1470),
        ("f", 1470),
    ] {
        fs::File::create(root.path().join(name))
            .unwrap()
            .set_len(size)
            .unwrap();
    }
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    for (index, label) in ["Folder   ›", "1023 B", "1.5 KiB", "1 MiB"]
        .iter()
        .enumerate()
    {
        assert_eq!(
            app.host.text(&format!("size-{index}")).as_deref(),
            Some(*label)
        );
    }
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    let label = |app: &Display<DirectoryCalls>, id: &str| {
        app.host
            .snapshot()
            .name(app.host.find(id).unwrap())
            .unwrap()
    };
    assert_eq!(label(&app, "open-0"), "a, folder");
    assert_eq!(label(&app, "open-2"), "c, 1536 bytes");
    key(&mut app, "Home", Held::default());
    assert_eq!(label(&app, "selection"), "Open folder a");
    key(&mut app, "ArrowDown", Held::default());
    assert_eq!(app.host.focus(), app.host.find("preview"));
    assert_eq!(label(&app, "preview"), "Preview b, 1023 bytes");
    assert_eq!(label(&app, "copy"), "Copy name of b");
    key(&mut app, "Enter", Held::default());
    settle(&mut app, &wait);
    assert_eq!(label(&app, "preview"), "Hide preview of b");
    key(&mut app, "Escape", Held::default());
    assert_eq!(
        app.host.text("detail").as_deref(),
        Some("b    /    1023 bytes")
    );
    key(&mut app, "ArrowDown", shift);
    assert_eq!(app.host.text("range-size").as_deref(), Some("2.5 KiB"));
    key(&mut app, "Home", shift);
    assert!(app.host.find("range-size").is_none());
    assert_eq!(
        app.host.text("range-count").as_deref(),
        Some("2 selected on this page")
    );
    key(&mut app, "End", Held::default());
    assert_eq!(label(&app, "preview"), "Preview f, 1470 bytes");
    key(&mut app, "ArrowUp", shift);
    assert_eq!(app.host.text("range-size").as_deref(), Some("2.9 KiB"));
}

#[test]
fn seeded_newest_uses_the_displayed_times_until_refresh() {
    let names = ["A.txt", "B.txt", "C.txt", "D.txt"].map(String::from);
    let (root, mut app, copied, wait) = listing(&names);
    let set_time = |index: usize, seconds| {
        File::options()
            .write(true)
            .open(root.path().join(&names[index]))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    };
    let midnight = 1_704_067_200;
    fs::write(root.path().join("B.txt"), "The longest file").unwrap();
    for (index, seconds) in [0, midnight, midnight + 3600, midnight + 3600]
        .into_iter()
        .enumerate()
    {
        set_time(index, seconds);
    }
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    press(&mut app, "open-1");
    press(&mut app, "preview");
    settle(&mut app, &wait);
    set_time(1, midnight + 86400);
    press(&mut app, "newest");
    assert_eq!(
        app.host.text("content").as_deref(),
        Some("The longest file")
    );
    assert_eq!(app.host.unanswered(), 0);
    assert!(app.host.text("detail").unwrap().starts_with("B.txt"));
    assert_eq!(
        app.host.text("modified-1").as_deref(),
        Some("2024-01-01 12:00 AM UTC")
    );
    assert_eq!(app.host.text("modified-0").as_deref(), Some("Date unknown"));
    let plain = Held::default();
    key(&mut app, "Escape", plain);
    key(&mut app, "Home", plain);
    key(
        &mut app,
        "ArrowDown",
        Held {
            shift: true,
            ..plain
        },
    );
    key(
        &mut app,
        "c",
        Held {
            control: true,
            ..plain
        },
    );
    assert_eq!(copied.try_recv().unwrap(), "C.txt\nD.txt");
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("B.txt"));
    assert_eq!(
        app.host.text("modified-1").as_deref(),
        Some("2024-01-02 12:00 AM UTC")
    );
    press(&mut app, "largest");
    assert!(app.host.find("modified-1").is_none());
    press(&mut app, "newest");
    press(&mut app, "newest");
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("A.txt"));
}

#[test]
fn hourly_seeded_largest_keeps_name_pages_and_copies_in_display_order() {
    let names: Vec<_> = (0..130).map(|n| format!("File {n:03}")).collect();
    let (root, mut app, receive, wait) = listing(&names);
    for (i, size) in [(127, 11), (3, 8), (5, 8), (128, 10), (129, 120)] {
        fs::write(root.path().join(&names[i]), vec![b'x'; size]).unwrap();
    }
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    press(&mut app, "largest");
    assert_eq!(app.host.unanswered(), 0);
    let plain = Held::default();
    let shift = Held {
        shift: true,
        ..plain
    };
    let ctrl = Held {
        control: true,
        ..plain
    };
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("File 127"));
    press(&mut app, "largest");
    assert!(app.host.find("open-127").is_some());
    press(&mut app, "largest");
    assert!(app.host.find("open-127").is_some());
    key(&mut app, "ArrowDown", shift);
    key(&mut app, "ArrowDown", shift);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "File 127\nFile 003\nFile 005");
    let stale = app.targets().capture(Input::Stroke("c", ctrl, false));
    press(&mut app, "largest");
    assert!(app.host.find("range-count").is_none());
    press(&mut app, "largest");
    key(&mut app, "Home", plain);
    key(&mut app, "ArrowDown", shift);
    app.deliver(stale, |frame, _| Ok(frame)).unwrap();
    assert!(receive.try_recv().is_err());
    key(&mut app, "End", plain);
    assert!(app.host.text("detail").unwrap().starts_with("File 126"));
    key(&mut app, "ArrowDown", plain);
    settle(&mut app, &wait);
    assert!(app.host.text("detail").unwrap().starts_with("File 129"));
    press(&mut app, "largest");
    assert!(app.host.text("detail").unwrap().starts_with("File 129"));
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("File 128"));
}

#[test]
fn seeded_largest_keeps_the_open_copy_and_restores_each_folder_order() {
    let (root, mut app, _, wait) = listing(&["A".into(), "B".into()]);
    fs::write(root.path().join("B"), "longer").unwrap();
    let folder = root.path().join("C");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("D"), "").unwrap();
    fs::write(folder.join("E"), "child").unwrap();
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    let plain = Held::default();
    key(&mut app, "End", plain);
    key(&mut app, "ArrowUp", plain);
    press(&mut app, "preview");
    settle(&mut app, &wait);
    fs::write(root.path().join("B"), "replacement").unwrap();
    press(&mut app, "largest");
    assert_eq!(app.host.unanswered(), 0);
    assert_eq!(app.host.text("content").as_deref(), Some("longer"));
    key(&mut app, "ArrowDown", plain);
    assert!(app.host.text("detail").unwrap().starts_with("A "));
    key(&mut app, "ArrowDown", plain);
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("D "));
    press(&mut app, "largest");
    press(&mut app, "back");
    settle(&mut app, &wait);
    assert!(app.host.text("detail").unwrap().starts_with("C "));
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("B "));
    press(&mut app, "forward");
    settle(&mut app, &wait);
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("E "));
    fs::remove_file(folder.join("E")).unwrap();
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    assert!(app.host.find("detail").is_none());
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("D "));
}

#[test]
fn seeded_largest_filters_without_io_and_requests_pictures_in_view_order() {
    let temp = tempfile::tempdir().unwrap();
    for (name, body) in [
        ("A.png", ""),
        ("B.png", ""),
        ("C.png", "large"),
        ("D", "larger"),
    ] {
        fs::write(temp.path().join(name), body).unwrap();
    }
    let mut folder = Folder::open(temp.path()).unwrap();
    let (send, receive) = mpsc::sync_channel(2);
    let calls = DirectoryCalls(send, PicturePreview::default());
    let mut app = Display::with_calls(plan().unwrap(), calls, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    let (_, answer) = receive.try_recv().unwrap();
    let mut page = folder.read("", 0, "", false, false, "").unwrap();
    page.entries[0].file = false;
    let photos = [page.entries[2].id.clone(), page.entries[1].id.clone()];
    answer.give(Ok(page.value()));
    app.dispatch(Input::Tick, show).unwrap();
    press(&mut app, "largest");
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, ".PNG").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    key(&mut app, "End", Held::default());
    assert_eq!(
        app.host.text("detail").as_deref(),
        Some("This item is unavailable.")
    );
    key(&mut app, "Home", Held::default());
    assert!(app.host.text("detail").unwrap().starts_with("C.png"));
    assert!(receive.try_recv().is_err());
    press(&mut app, "photos");
    let (request, _) = receive.try_recv().unwrap();
    let Request::Thumbnails(keys) = request else {
        panic!("expected pictures");
    };
    assert_eq!(keys, photos);
}

#[test]
fn seeded_largest_keeps_a_full_row_beside_search_and_preview_controls() {
    let (root, mut app, _, wait) = listing(&["Trip A.png".into(), "Trip B.png".into()]);
    fs::write(root.path().join("Trip A.png"), sample(80, 50)).unwrap();
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "Trip").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    press(&mut app, "search-folder");
    settle(&mut app, &wait);
    press(&mut app, "largest");
    key(&mut app, "Home", Held::default());
    press(&mut app, "preview");
    settle(&mut app, &wait);
    assert!(app.host.find("photo").is_some());
    let list = app.host.find("entries").unwrap();
    let height = app.host.snapshot().item(list).unwrap().node.height;
    assert!(height >= 42., "only {height} pixels for files");
}

fn click_row(app: &mut Display<DirectoryCalls>, row: usize, held: Held) {
    let (x, y) = point(app, &format!("open-{row}"));
    for event in [Input::Down(x, y), Input::MouseUp(x, y, held)] {
        app.dispatch(event, |frame, _| Ok(frame)).unwrap();
    }
}

#[test]
fn seeded_shift_click_extends_from_the_first_filtered_row_even_in_reverse() {
    let names = ["A", "B1", "B2", "B3", "C"].map(String::from);
    let (_root, mut app, receive, _wait) = listing(&names);
    let show = |frame, _| Ok(frame);
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "B").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    let mut pick = |row, expected: &str| {
        click_row(&mut app, row, shift);
        key(
            &mut app,
            "c",
            Held {
                control: true,
                ..Held::default()
            },
        );
        assert_eq!(receive.try_recv().unwrap(), expected);
    };
    pick(3, "B3");
    pick(1, "B1\nB2\nB3");
    pick(2, "B2\nB3");
    pick(3, "B3");
    press(&mut app, "open-1");
    key(&mut app, "ArrowDown", shift);
    press(&mut app, "copy-range");
    assert_eq!(receive.try_recv().unwrap(), "B1\nB2");
}

#[test]
fn seeded_local_button_keys_leave_the_next_arrow_for_its_own_frame() {
    struct App;
    impl Calls for App {
        fn call(&mut self, source: &str, args: &[Value], answer: Answer) {
            ().call(source, args, answer);
        }
    }
    impl Sources for App {
        const NAMES: &'static [&'static str] = &[];
        const ROOT_ARROWS: bool = true;
        const BUTTON_KEYS: bool = true;
    }
    let source = r#"component App:
  state count = 0
  action move(step: number, key: string):
    if key == "ArrowDown":
      count = count + step
      preventDefault()
  action other(step: number, key: string):
    count = 0
  view:
    column keydown=move(1):
      button "Local" keydown=move(10) testId="local"
      button "Root" testId="root"
      text count testId="count"
"#;
    let open = |text: &str| {
        Display::with_calls(contract::compile(text).unwrap(), App, (320, 240), 96, || {})
    };
    for invalid in [
        source.replace("move(10)", "other(10)"),
        source.replace("button \"Local\"", "box"),
    ] {
        assert!(open(&invalid).err().unwrap().contains("permanent root"));
    }
    let mut app = open(source).unwrap();
    let show = |f, _| Ok(f);
    app.dispatch(Input::Expose, show).unwrap();
    for (target, expected, paired) in [("local", "10", false), ("root", "12", true)] {
        app.dispatch(Input::Stroke("Tab", Held::default(), false), show)
            .unwrap();
        assert_eq!(app.host.focus().unwrap(), app.host.find(target).unwrap());
        let targets = app.targets();
        let down = || targets.capture(Input::Stroke("ArrowDown", Held::default(), false));
        let mut queued = Some(down());
        let first = app.sample(down(), &mut None, || queued.take()).unwrap();
        assert_eq!(queued.is_none(), paired);
        app.deliver(first, show).unwrap();
        assert_eq!(app.host.text("count").as_deref(), Some(expected));
    }
}

#[test]
fn seeded_control_arrows_reveal_a_row_without_changing_the_copied_names() {
    let names: Vec<_> = (0..PAGE).map(|i| format!("item-{i:03}")).collect();
    let (_root, mut app, receive, _) = listing(&names);
    let plain = Held::default();
    let ctrl = Held {
        control: true,
        ..plain
    };
    key(&mut app, "Home", plain);
    key(&mut app, "ArrowDown", ctrl);
    key(&mut app, "ArrowDown", ctrl);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "item-000");
    assert_eq!(app.host.focus(), Some(app.host.find("open-2").unwrap()));
    key(&mut app, " ", ctrl);
    app.dispatch(Input::Stroke(" ", ctrl, true), |f, _| Ok(f))
        .unwrap();
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "item-000\nitem-002");
    for row in [0, 2] {
        assert_eq!(app.host.text(&format!("check-{row}")).as_deref(), Some("✓"));
    }
    assert!(app.host.find("check-1").is_none());
    key(&mut app, "ArrowUp", ctrl);
    key(&mut app, " ", ctrl);
    key(&mut app, "ArrowDown", ctrl);
    key(&mut app, " ", ctrl);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "item-000\nitem-001");
    key(&mut app, "End", plain);
    key(&mut app, " ", ctrl);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "item-127");
    for _ in 0..12 {
        key(&mut app, "ArrowUp", ctrl);
    }
    key(&mut app, " ", ctrl);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "item-115\nitem-127");
    assert_eq!(app.host.focus(), Some(app.host.find("open-115").unwrap()));
    key(&mut app, "Tab", plain);
    assert_eq!(app.host.focus(), Some(app.host.find("open-116").unwrap()));
    key(&mut app, " ", ctrl);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "item-115\nitem-116\nitem-127");
}

#[test]
fn seeded_control_arrow_reaches_the_selected_neighbour_after_scrolling_away() {
    let names: Vec<_> = (0..PAGE).map(|i| format!("item-{i:03}")).collect();
    let (_root, mut app, receive, _) = listing(&names);
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    key(&mut app, "End", Held::default());
    app.dispatch(Input::Wheel(120, 126, -8000.), |frame, _| Ok(frame))
        .unwrap();
    assert!(app.host.find("open-126").is_none());
    key(&mut app, "ArrowUp", ctrl);
    assert_eq!(
        app.host.focus().unwrap(),
        app.host.find("open-126").unwrap()
    );
    key(&mut app, " ", ctrl);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "item-126\nitem-127");
}

#[test]
fn seeded_extension_selection_uses_the_filtered_page_and_skips_folders() {
    let mut names: Vec<_> = (0..40).map(|i| format!("Trip {i:02}.txt")).collect();
    names.extend(["Trip 00.MD", "Trip 01.md.txt", "Trip 39.v2.md", "Work.md"].map(str::to_owned));
    let (root, mut app, receive, wait) = listing(&names);
    fs::create_dir(root.path().join("Trip 10.md")).unwrap();
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    let show = |frame, _| Ok(frame);
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "Trip").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    key(&mut app, "Home", Held::default());
    app.dispatch(Input::Context(None), show).unwrap();
    let menu = app.host.shortcut().unwrap();
    let action = menu
        .actions
        .iter()
        .position(|(name, enabled)| name == "Select same extension on page" && *enabled)
        .expect("missing command for Markdown files");
    app.host.invoke_shortcut(&menu, action).unwrap();
    app.dispatch(Input::Tick, show).unwrap();
    assert_eq!(
        app.host.text("range-count").as_deref(),
        Some("2 selected on this page")
    );
    assert!(receive.try_recv().is_err());
    press(&mut app, "copy-range");
    assert_eq!(receive.try_recv().unwrap(), "Trip 00.MD\nTrip 39.v2.md");
}

#[test]
fn seeded_extension_command_requires_a_second_file_with_a_suffix() {
    let names = [".env", "env", "work.env"].map(str::to_owned);
    let (_root, mut app, _receive, _wait) = listing(&names);
    for i in 0..names.len() {
        press(&mut app, &format!("open-{i}"));
        app.dispatch(Input::Context(None), |frame, _| Ok(frame))
            .unwrap();
        let menu = app.host.shortcut().unwrap();
        assert!(menu
            .actions
            .contains(&("Select same extension on page".into(), false)));
    }
}

#[test]
fn seeded_ctrl_click_toggles_a_middle_file_without_opening_the_folder() {
    let (root, mut app, receive, wait) = listing(&["b".into(), "c".into(), "d".into()]);
    fs::create_dir(root.path().join("a")).unwrap();
    fs::write(root.path().join("c"), "skip").unwrap();
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    let toggle = |app: &mut Display<DirectoryCalls>, index| {
        click_row(app, index, ctrl);
        assert!(receive.try_recv().is_err());
    };
    press(&mut app, "open-3");
    toggle(&mut app, 1);
    let count = app.host.focus().unwrap();
    assert_eq!(
        app.host.snapshot().name(count).unwrap(),
        "2 selected on this page, 0 B"
    );
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "b\nd");
    assert_eq!(app.host.text("range-size").as_deref(), Some("0 B"));
    toggle(&mut app, 0);
    assert!(app.host.find("range-size").is_none());
    let old = app.targets().capture(Input::Stroke("c", ctrl, false));
    toggle(&mut app, 2);
    app.deliver(old, |frame, _| Ok(frame)).unwrap();
    assert!(receive.try_recv().is_err());
    press(&mut app, "copy-range");
    assert_eq!(receive.try_recv().unwrap(), "a\nb\nc\nd");
    toggle(&mut app, 0);
    assert_eq!(app.host.text("range-size").as_deref(), Some("4 B"));
    toggle(&mut app, 2);
    toggle(&mut app, 1);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "d");
    toggle(&mut app, 3);
    key(&mut app, "c", ctrl);
    assert!(receive.try_recv().is_err());
}

#[test]
fn seeded_filter_burst_forgets_individual_picks_and_a_stale_copy() {
    let names = ["a", "b", "c", "d"].map(String::from);
    let (_root, mut app, receive, _wait) = listing(&names);
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    press(&mut app, "open-3");
    click_row(&mut app, 1, ctrl);
    click_row(
        &mut app,
        0,
        Held {
            shift: true,
            ..ctrl
        },
    );
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "a\nb\nd");
    key(&mut app, "ArrowDown", shift);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "b");
    click_row(&mut app, 3, ctrl);
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let targets = app.targets();
    let first = targets.edit(draft.replace(0..0, "d").unwrap().unwrap());
    let mut second = Some(targets.edit(draft.replace(0..1, "").unwrap().unwrap()));
    let old = targets.capture(Input::Stroke("c", ctrl, false));
    let mut pending = None;
    let batch = app.sample(first, &mut pending, || second.take()).unwrap();
    assert!(pending.is_none() && second.is_none());
    for message in [batch, old] {
        app.deliver(message, |frame, _| Ok(frame)).unwrap();
    }
    assert_eq!(app.input_face().unwrap().0.field, face.field);
    assert_eq!(app.host.field_text(face.field.node), "");
    assert!(app.host.find("range-count").is_none());
    key(&mut app, "c", ctrl);
    assert!(receive.try_recv().is_err());
}

#[test]
fn seeded_range_copy_refuses_an_oversize_selection_without_truncating() {
    let names: Vec<_> = (0..PAGE)
        .map(|i| format!("{i:03}-{}", "x".repeat(166)))
        .collect();
    let (_root, mut app, receive, _wait) = listing(&names);
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    key(&mut app, "a", ctrl);
    key(&mut app, "c", ctrl);
    press(&mut app, "copy-range");
    assert!(receive.try_recv().is_err());
    key(
        &mut app,
        "ArrowUp",
        Held {
            shift: true,
            ..Held::default()
        },
    );
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), names[..PAGE - 1].join("\n"));
}

#[test]
fn seeded_single_file_actions_cannot_follow_the_arrow_to_another_file() {
    let (_root, mut app, receive, wait) = listing(&["First.md".into(), "Last.md".into()]);
    let show = |frame, _| Ok(frame);
    let plain = Held::default();
    let ctrl = Held {
        control: true,
        ..plain
    };
    key(&mut app, "Home", plain);
    let old = app.targets().capture(Input::Stroke("c", ctrl, false));
    for button in ["copy", "preview", "selection"] {
        let (x, y) = point(&app, button);
        app.dispatch(Input::Down(x, y), show).unwrap();
        key(&mut app, "ArrowDown", plain);
        assert_eq!(point(&app, button), (x, y));
        app.dispatch(Input::Up(x, y), show).unwrap();
        assert!(receive.try_recv().is_err(), "{button} copied another name");
        assert_eq!(app.host.unanswered(), 0, "{button} read another file");
        assert!(app.host.text("detail").unwrap().starts_with("Last.md"));
        key(&mut app, "Home", plain);
    }
    let (x, y) = point(&app, "copy");
    app.dispatch(Input::Down(x, y), show).unwrap();
    key(&mut app, "End", plain);
    key(&mut app, "Home", plain);
    app.dispatch(Input::Up(x, y), show).unwrap();
    app.deliver(old, show).unwrap();
    assert!(receive.try_recv().is_err());
    key(&mut app, "End", plain);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "Last.md");
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    assert!(app.host.find("content").is_some());
}

#[test]
fn seeded_a_held_open_cannot_enter_another_folder() {
    let (root, mut app, _, wait) = listing(&[]);
    for name in ["First", "Last"] {
        fs::create_dir(root.path().join(name)).unwrap();
    }
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    let show = |frame, _| Ok(frame);
    key(&mut app, "Home", Held::default());
    let (x, y) = point(&app, "selection");
    app.dispatch(Input::Down(x, y), show).unwrap();
    key(&mut app, "ArrowDown", Held::default());
    assert_eq!(point(&app, "selection"), (x, y));
    app.dispatch(Input::Up(x, y), show).unwrap();
    assert_eq!(app.host.unanswered(), 0);
    assert!(app.host.text("detail").unwrap().starts_with("Last"));
    press(&mut app, "selection");
    settle(&mut app, &wait);
    assert!(app.host.title().unwrap().contains("Last"));
}

#[test]
fn seeded_range_copy_tracks_the_filtered_page_and_rejects_a_stale_selection() {
    let names: Vec<_> = (0..=PAGE).map(|i| format!("星 {i:03}.md")).collect();
    let (_root, mut app, receive, _wait) = listing(&names);
    let show = |frame, _| Ok(frame);
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    key(&mut app, "End", Held::default());
    key(&mut app, "ArrowUp", shift);
    key(&mut app, "c", ctrl);
    assert_eq!(
        receive.try_recv().unwrap(),
        names[PAGE - 2..PAGE].join("\n")
    );
    let stale = app.targets().capture(Input::Stroke("c", ctrl, false));
    let button = app.host.find("copy-range").unwrap();
    let rect = app
        .host
        .presented()
        .unwrap()
        .controls
        .iter()
        .find(|control| control.node == button)
        .unwrap()
        .rect;
    let (x, y) = (rect.x + 8, rect.y + 8);
    app.dispatch(Input::Down(x, y), show).unwrap();
    key(&mut app, "Home", shift);
    app.dispatch(Input::Up(x, y), show).unwrap();
    app.deliver(stale, show).unwrap();
    assert!(receive.try_recv().is_err());
    assert!(app.host.presented().unwrap().controls.len() < PAGE);
    assert_eq!(
        app.host.text("range-count").as_deref(),
        Some("128 selected on this page")
    );
    assert_eq!(app.host.text("range-size").as_deref(), Some("0 B"));
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), names[..PAGE].join("\n"));
    key(&mut app, "Escape", Held::default());
    key(&mut app, "c", ctrl);
    assert!(receive.try_recv().is_err());
    key(&mut app, "a", ctrl);
    press(&mut app, "copy-range");
    assert_eq!(receive.try_recv().unwrap(), names[..PAGE].join("\n"));

    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    for filter in [" 01", "", " 01"] {
        let edit = draft.replace(0..draft.units(), filter).unwrap().unwrap();
        app.deliver(app.targets().edit(edit), show).unwrap();
        assert!(app.host.find("range-count").is_none());
        key(&mut app, "c", ctrl);
        assert!(receive.try_recv().is_err());
    }
    key(&mut app, "Home", Held::default());
    key(&mut app, "End", shift);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), names[10..20].join("\n"));
    key(&mut app, "ArrowUp", Held::default());
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), names[18]);
    key(&mut app, "ArrowDown", shift);
    key(&mut app, "ArrowUp", shift);
    assert!(app.host.find("range-count").is_none());
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), names[18]);
}

#[test]
fn seeded_arrows_across_pages_reveal_fresh_keys_and_keep_enter_on_the_visible_item() {
    let names: Vec<_> = (0..=PAGE).map(|i| format!("Tea {i:03}.txt")).collect();
    let (root, mut app, _, wait) = listing(&names);
    let last = root.path().join(&names[PAGE]);
    fs::write(&last, "oolong").unwrap();
    let plain = Held::default();
    let show = |frame, _| Ok(frame);
    key(&mut app, "End", plain);
    let old = app.targets().capture(Input::Stroke("Enter", plain, false));
    key(&mut app, "ArrowDown", plain);
    settle(&mut app, &wait);
    assert!(app.host.text("detail").unwrap().starts_with(&names[PAGE]));
    app.deliver(old, show).unwrap();
    settle(&mut app, &wait);
    assert!(app.host.text("content").is_none());
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    assert_eq!(app.host.text("content").as_deref(), Some("oolong"));
    key(&mut app, "Escape", plain);
    key(&mut app, "ArrowUp", plain);
    settle(&mut app, &wait);
    assert!(app
        .host
        .text("detail")
        .unwrap()
        .starts_with(&names[PAGE - 1]));
    let node = app.host.find("open-127").unwrap();
    assert!(app.host.presented().unwrap().controls.iter().any(|c| {
        c.node == node && c.rect.y >= c.clip.y && c.rect.y + c.rect.h <= c.clip.y + c.clip.h
    }));
    fs::remove_file(last).unwrap();
    key(&mut app, "ArrowDown", plain);
    settle(&mut app, &wait);
    assert!(app.host.find("next").is_none());
    assert!(app
        .host
        .text("detail")
        .unwrap()
        .starts_with(&names[PAGE - 1]));
    press(&mut app, "selection");
    assert!(app.host.text("detail").is_none());
}

#[test]
fn seeded_filter_edit_cancels_the_crossing_selection_but_keeps_the_new_page_usable() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("Tea 000")).unwrap();
    for i in 1..=PAGE {
        fs::write(temp.path().join(format!("Tea {i:03}")), "").unwrap();
    }
    let mut folder = Folder::open(temp.path()).unwrap();
    let (send, receive) = mpsc::sync_channel(2);
    let calls = DirectoryCalls(send, PicturePreview::default());
    let mut app = Display::with_calls(plan().unwrap(), calls, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    let plain = Held::default();
    let mut read = |page, descending, term: &str| {
        let (request, answer) = receive.try_recv().unwrap();
        let Request::Folder(id, number, search, false, reverse, name) = request else {
            panic!("expected a name listing");
        };
        assert_eq!((number, reverse, search.as_str()), (page, descending, term));
        assert!(name.is_empty());
        let result = folder.read(&id, number, term, false, reverse, "").unwrap();
        move || answer.give(Ok(result.value()))
    };
    app.dispatch(Input::Expose, show).unwrap();
    read(0, false, "")();
    app.dispatch(Input::Tick, show).unwrap();
    press(&mut app, "order");
    read(0, true, "")();
    app.dispatch(Input::Tick, show).unwrap();
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "Tea").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    key(&mut app, "End", plain);
    key(&mut app, "ArrowDown", plain);
    assert!(receive.try_recv().is_err());
    press(&mut app, "search-folder");
    read(0, true, "Tea")();
    app.dispatch(Input::Tick, show).unwrap();
    key(&mut app, "End", plain);
    key(&mut app, "ArrowDown", plain);
    let reply = read(1, true, "Tea");
    let early_enter = app.targets().capture(Input::Stroke("Enter", plain, false));
    key(&mut app, "ArrowDown", plain);
    key(&mut app, "Enter", plain);
    reply();
    app.dispatch(Input::Tick, show).unwrap();
    app.deliver(early_enter, show).unwrap();
    assert!(receive.try_recv().is_err());
    assert!(app.host.text("detail").unwrap().starts_with("Tea 000"));
    key(&mut app, "ArrowUp", plain);
    read(0, true, "Tea")();
    app.dispatch(Input::Tick, show).unwrap();
    key(&mut app, "ArrowDown", plain);
    let reply = read(1, true, "Tea");
    let edit = draft.replace(0..3, "000").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    reply();
    app.dispatch(Input::Tick, show).unwrap();
    assert!(app.host.text("detail").is_none());
    assert_eq!(app.host.text("entry-0").as_deref(), Some("Tea 000"));
    key(&mut app, "Enter", plain);
    assert!(receive.try_recv().is_err());
    key(&mut app, "Home", plain);
    key(&mut app, "Enter", plain);
    read(0, true, "")();
    app.dispatch(Input::Tick, show).unwrap();
    assert!(app.host.title().unwrap().contains("Tea 000"));
}

#[test]
fn hourly_seeded_wide_previews_keep_controls_near_the_reader_and_leave_room_for_pictures() {
    let (root, mut app, _, wait) = listing(&["Trip.md".into(), "Walk.png".into()]);
    fs::write(root.path().join("Trip.md"), "# Travel").unwrap();
    fs::write(root.path().join("Walk.png"), sample(160, 120)).unwrap();
    let show = |frame, _| Ok(frame);
    let small = app.input_face().unwrap().0.area;
    app.dispatch(Input::Resize((1920, 900), 96), show).unwrap();
    let filter = app.input_face().unwrap().0.area;
    let plain = Held::default();
    let ctrl = Held {
        control: true,
        ..plain
    };
    key(&mut app, "Home", plain);
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    key(&mut app, "Enter", ctrl);
    key(&mut app, "r", ctrl);
    let reader = app.host.find("reader").unwrap();
    let frame = app.host.presented().unwrap();
    let port = frame
        .scrollers
        .iter()
        .find(|s| s.node == reader)
        .unwrap()
        .port;
    assert!(port.w <= 800 && port.w > 700, "reading width {}", port.w);
    assert_eq!(port.x * 2 + port.w, 1920);
    assert_eq!(app.host.focus(), Some(reader));
    assert!(filter.x > 400 && filter.x < 560);
    assert_eq!(app.input_face().unwrap().0.area, filter);
    key(&mut app, "Escape", plain);
    key(&mut app, "Escape", plain);
    key(&mut app, "End", plain);
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    key(&mut app, "Enter", ctrl);
    let picture = app.host.find("photo").unwrap();
    assert!(app.host.snapshot().item(picture).unwrap().node.width > 1800.);
    assert!(point(&app, "collapse").0 > 400);
    assert!(point(&app, "next-photo").0 < 1520);
    assert_eq!(app.input_face().unwrap().0.area, filter);
    app.dispatch(Input::Resize((640, 480), 96), show).unwrap();
    assert_eq!(app.input_face().unwrap().0.area, small);
    assert_eq!(app.host.text("dimensions").as_deref(), Some("160 × 120"));
}

#[test]
fn seeded_text_arrows_skip_pictures_and_return_to_the_open_file() {
    let names = ["A.md", "B.png", "C.TXT", "D.md"].map(String::from);
    let (root, mut app, copied, wait) = listing(&names);
    for name in names {
        fs::write(root.path().join(&name), format!("**{name}**")).unwrap();
    }
    let plain = Held::default();
    let ctrl = Held {
        control: true,
        ..plain
    };
    key(&mut app, "Home", plain);
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    key(&mut app, "Enter", ctrl);
    key(&mut app, "r", ctrl);
    let reader = app.host.find("reader").unwrap();
    assert!(app.host.snapshot().item(reader).unwrap().node.height >= 300.);
    let (x, y) = point(&app, "next-text");
    let held = app.targets().capture(Input::Down(x, y));
    key(&mut app, "ArrowRight", plain);
    settle(&mut app, &wait);
    app.deliver(held, |f, _| Ok(f)).unwrap();
    app.dispatch(Input::Up(x, y), |f, _| Ok(f)).unwrap();
    assert_eq!(app.host.unanswered(), 0);
    assert_eq!(app.host.text("content").as_deref(), Some("**C.TXT**"));
    key(&mut app, "c", ctrl);
    assert_eq!(copied.try_recv().unwrap(), "C.TXT");
    fs::remove_file(root.path().join("D.md")).unwrap();
    press(&mut app, "next-text");
    settle(&mut app, &wait);
    assert!(app.host.find("copy-text").is_none());
    assert_eq!(app.host.focus(), Some(app.host.find("expand").unwrap()));
    key(&mut app, "ArrowRight", plain);
    assert_eq!(app.host.unanswered(), 0);
    key(&mut app, "ArrowLeft", plain);
    settle(&mut app, &wait);
    key(&mut app, "Escape", plain);
    assert_eq!(app.host.focus(), app.host.find("preview"));
    assert_eq!(app.host.text("content").as_deref(), Some("**C.TXT**"));
}
