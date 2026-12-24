use super::*;
use std::fs;

#[path = "../../src/folder_drop.rs"]
mod folder_drop;
#[path = "names.rs"]
mod names;
#[path = "selection.rs"]
mod selection;

#[test]
fn seeded_paired_arrows_need_one_root_and_the_same_focus() {
    use exact_windows::{Display, Held, Input};
    struct App;
    impl Calls for App {
        fn call(&mut self, _: &str, _: &[Value], answer: Answer) {
            answer.give(Err("Unreadable picture".into()));
        }
    }
    impl Sources for App {
        const ROOT_ARROWS: bool = true;
        const NAMES: &'static [&'static str] = &["read"];
    }
    let source = r#"component App:
  state count = 0
  resource picture = read(count) when count > 0 as shape string
  action move(key: string):
    if key == "ArrowRight":
      count = count + 1
      focus("other")
      preventDefault()
  action activate:
    count = count + 10
  view:
    column keydown=move:
      text `${count}` testId="count"
      if failed(picture):
        text "Unavailable" testId="failed"
      button "First" press=activate
      button "Other" id="other" press=activate
"#;
    let open =
        |text| Display::with_calls(contract::compile(text).unwrap(), App, (320, 240), 96, || {});
    let nested = source.replace("id=", "keydown=move id=");
    assert!(open(&nested).err().unwrap().contains("permanent root"));
    let mut app = open(source).unwrap();
    for input in [Input::Expose, Input::Stroke("Tab", Held::default(), false)] {
        app.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    let targets = app.targets();
    let right = || targets.capture(Input::Stroke("ArrowRight", Held::default(), false));
    for expected in ["1", "3"] {
        let mut second = Some(right());
        let mut pending = None;
        let event = app.sample(right(), &mut pending, || second.take()).unwrap();
        app.deliver(event, |f, _| Ok(f)).unwrap();
        assert!(pending.is_none() && second.is_none());
        assert_eq!(app.host.text("count").as_deref(), Some(expected));
        assert!(app.host.find("failed").is_some());
    }
}

#[test]
fn seeded_one_local_drop_per_window_until_the_handoff_finishes() {
    let inbox = folder_drop::Inbox::default();
    let offer = |count, name: &str| inbox.claim(count, &name.encode_utf16().collect::<Vec<_>>());
    let path = r"C:\Trip photos\お茶";
    assert!(offer(0, path).is_none());
    assert!(offer(2, path).is_none());
    assert!(offer(1, &format!(r"C:\{}", "x".repeat(510))).is_none());
    for name in [
        "",
        "Trips",
        "C:Trips",
        r"\\server\Trips",
        r"\\?\C:\Trips",
        "C:\\x\nY",
        "C:\\a\u{202e}b",
    ] {
        assert!(offer(1, name).is_none(), "{name:?}");
    }
    assert!(inbox.claim(1, &[67, 58, 92, 0xd800]).is_none());
    let (name, hold) = offer(1, path).expect("accept one local path");
    assert_eq!(name, path);
    assert!(offer(1, path).is_none());
    let other = folder_drop::Inbox::default();
    assert!(other
        .claim(1, &path.encode_utf16().collect::<Vec<_>>())
        .is_some());
    drop(hold);
    assert!(offer(1, path).is_some());
    assert!(<() as Sources>::OPEN_FOLDER.is_none());
    #[cfg(windows)]
    assert!(DirectoryCalls::OPEN_FOLDER.is_some());
}

fn sample(width: u32, height: u32) -> Vec<u8> {
    sample_pixels(
        width,
        height,
        &[0, 67, 134, 201].repeat((width * height) as usize),
    )
}

fn sample_pixels(width: u32, height: u32, pixels: &[u8]) -> Vec<u8> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    png
}

#[test]
fn seeded_picture_needs_a_current_file_within_the_read_limit() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Preview.PNG");
    fs::write(&path, sample(2049, 1)).unwrap();
    let mut folder = Folder::open(temp.path()).unwrap();
    let slot = PicturePreview::default();
    let first = folder
        .read("", 0, "", false, false, "")
        .unwrap()
        .entries
        .remove(0)
        .id;
    assert!(folder.picture("Preview.PNG", &slot).is_err());
    let current = folder
        .read("", 0, "", false, false, "")
        .unwrap()
        .entries
        .remove(0)
        .id;
    assert!(folder.picture(&first, &slot).is_err());
    assert!(folder.picture(&current, &slot).is_ok());
    fs::write(&path, sample(8193, 1)).unwrap();
    assert!(folder.picture(&current, &slot).is_err());
    fs::File::create(&path)
        .unwrap()
        .set_len((8 << 20) + 1)
        .unwrap();
    assert!(folder.picture(&current, &slot).is_err());
    #[cfg(unix)]
    {
        let outside = tempfile::NamedTempFile::new().unwrap();
        fs::write(outside.path(), sample(1, 1)).unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(outside.path(), path).unwrap();
        assert!(folder.picture(&current, &slot).is_err());
    }
}

#[test]
fn seeded_only_the_current_picture_in_its_window_can_paint() {
    use exact_windows::{Display, Input};
    struct Preview(PicturePreview);
    impl Sources for Preview {
        const NAMES: &'static [&'static str] = &["photo"];
        fn preview(&self) -> Option<&PicturePreview> {
            Some(&self.0)
        }
    }
    impl Calls for Preview {
        fn call(&mut self, _: &str, _: &[Value], _: Answer) {
            panic!("an image cannot request a file");
        }
    }
    let slot = PicturePreview::default();
    let (old, ..) = slot.publish(&sample(2, 2)).unwrap();
    let (current, ..) = slot.publish(&sample(13, 11)).unwrap();
    let plan = |key| {
        contract::compile(&format!(
            r#"component App:
  view:
    image "{key}" width=13 height=11 background-color="white" aria-label="Picture"
"#
        ))
        .unwrap()
    };
    assert!(exact_windows::Program::admit(plan(&current), "/").is_err());
    let pixel = |slot, key| {
        let mut display =
            Display::with_calls(plan(key), Preview(slot), (24, 24), 96, || {}).unwrap();
        display.dispatch(Input::Expose, |f, _| Ok(f)).unwrap();
        display.host.presented().unwrap().frame.pixel(0, 0).unwrap()
    };
    assert_eq!(pixel(PicturePreview::default(), &current), 0xffffffff);
    assert_eq!(pixel(slot.clone(), &old), 0xffffffff);
    assert_eq!(pixel(slot, &current), 0xff366ba0);
}

#[test]
fn seeded_preview_only_reads_small_text_on_the_current_page() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Walk.txt");
    fs::write(&path, "\u{feff}朝の散歩\r\nTea").unwrap();
    let mut folder = Folder::open(temp.path()).unwrap();
    let id = folder
        .read("", 0, "", false, false, "")
        .unwrap()
        .entries
        .remove(0)
        .id;
    assert_eq!(folder.text(&id).unwrap(), "朝の散歩\r\nTea");
    assert!(folder.text("Walk.txt").is_err());
    assert!(folder.read(&id, 0, "", false, false, "").is_err());
    fs::write(&path, vec![b'x'; 12 * 1024]).unwrap();
    assert_eq!(folder.text(&id).unwrap().len(), 12 * 1024);
    for bad in [vec![0xff], vec![b'a', 0], vec![b'x'; 12 * 1024 + 1]] {
        fs::write(&path, bad).unwrap();
        assert!(folder.text(&id).is_err());
    }
    fs::write(&path, "").unwrap();
    assert!(folder.text(&id).unwrap().is_empty());
    let current = folder
        .read("", 0, "", false, false, "")
        .unwrap()
        .entries
        .remove(0)
        .id;
    assert!(folder.text(&id).is_err());
    fs::remove_file(&path).unwrap();
    #[cfg(unix)]
    {
        let other = tempfile::NamedTempFile::new().unwrap();
        std::os::unix::fs::symlink(other.path(), &path).unwrap();
        assert!(folder.text(&current).is_err());
    }
    #[cfg(not(unix))]
    assert!(folder.text(&current).is_err());
}

#[cfg(windows)]
#[test]
fn seeded_numbered_files_follow_shell_order_before_paging() {
    let dir = tempfile::tempdir().unwrap();
    for i in 1..=PAGE + 2 {
        fs::write(dir.path().join(format!("Day {i}.md")), "walk").unwrap();
    }
    let mut folder = Folder::open(dir.path()).unwrap();
    let (_, names) = folder.names("", "DAY", false, false).unwrap();
    assert_eq!(names[1], "Day 2.md");
    assert_eq!(names[9], "Day 10.md");
    let last = folder.read("", 0, "", false, false, "Day 129.md").unwrap();
    assert_eq!(last.page, 1);
    assert_eq!(last.entries[0].name, "Day 129.md");
    let back = folder.read("", 1, "walk", true, true, "").unwrap();
    assert_eq!(back.entries[0].name, "Day 2.md");
    assert_eq!(back.entries[1].name, "Day 1.md");
}

#[test]
fn seeded_text_search_matches_complete_lines_in_small_local_files_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Walk.TXT");
    fs::write(&path, format!("{}Tea", "a".repeat(TEXT_BYTES - 3))).unwrap();
    let mut folder = Folder::open(dir.path()).unwrap();
    let page = folder.read("", 0, "tea", true, false, "").unwrap();
    assert_eq!(page.entries[0].excerpt, format!("…{}Tea", "a".repeat(16)));
    assert_eq!(page.skipped, 0);
    let second = dir.path().join("Zoo.md");
    fs::write(&second, "Tea").unwrap();
    let page = folder.read("", 0, "tea", true, true, "").unwrap();
    assert_eq!(page.entries[0].name, "Zoo.md");
    assert_eq!(page.entries[1].name, "Walk.TXT");
    fs::remove_file(second).unwrap();
    fs::write(&path, format!("Tea{}", "a".repeat(TEXT_BYTES - 2))).unwrap();
    let page = folder.read("", 0, "tea", true, false, "").unwrap();
    assert!(page.entries.is_empty());
    assert_eq!(page.skipped, 1);
    assert!(folder.read("", 0, " ", true, false, "").is_err());
    let short = "Walk along the river to the ferry.";
    assert_eq!(first_hit(short, "ferry"), Some((1, short.into())));
    let line = format!("first\r{}Tea{}\r\nTea", "İ".repeat(32), "🍵".repeat(160));
    let (number, excerpt) = first_hit(&line, "tea").unwrap();
    assert_eq!(number, 2);
    assert_eq!(
        excerpt,
        format!("…{}Tea{}…", "İ".repeat(16), "🍵".repeat(141))
    );
    #[cfg(unix)]
    {
        let target = tempfile::NamedTempFile::new().unwrap();
        fs::write(target.path(), "Tea").unwrap();
        fs::remove_file(path).unwrap();
        std::os::unix::fs::symlink(target.path(), dir.path().join("link.md")).unwrap();
        let page = folder.read("", 0, "tea", true, false, "").unwrap();
        assert!(page.entries.is_empty());
        assert_eq!(page.skipped, 1);
    }
}

#[test]
fn seeded_folder_page_exposes_only_current_entry_ids() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("Trips")).unwrap();
    fs::write(temp.path().join("Trips/お茶.md"), "Tea").unwrap();
    let mut folder = Folder::open(temp.path()).unwrap();
    let page = folder.read("", 0, "", false, false, "").unwrap();
    assert_eq!(page.entries.len(), 1);
    let trips = &page.entries[0];
    assert!(trips.folder);
    assert_eq!(trips.name, "Trips");
    assert_ne!(trips.id, trips.name);
    assert!(folder.read("../", 0, "", false, false, "").is_err());
    assert!(folder.read("Trips", 0, "", false, false, "").is_err());
    let mut other = Folder::open(temp.path()).unwrap();
    assert!(other.read(&trips.id, 0, "", false, false, "").is_err());
    let nested = folder.read(&trips.id, 0, "", false, false, "").unwrap();
    assert_eq!(nested.entries[0].name, "お茶.md");
    assert_eq!(nested.entries[0].size, 3);
    assert!(!nested.entries[0].folder);
    assert!(folder
        .read(&nested.entries[0].id, 0, "", false, false, "")
        .is_err());
    let back = folder.read(&nested.up, 0, "", false, false, "").unwrap();
    assert_eq!(back.entries.len(), 1);
    assert!(folder.read(&trips.id, 0, "", false, false, "").is_err());
}

#[cfg(unix)]
#[test]
fn seeded_replaced_folder_cannot_redirect_a_grant() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let path = root.path().join("Trips");
    fs::create_dir(&path).unwrap();
    let mut folder = Folder::open(root.path()).unwrap();
    let first = folder.read("", 0, "", false, false, "").unwrap();
    fs::remove_dir(&path).unwrap();
    std::os::unix::fs::symlink(outside.path(), path).unwrap();
    assert!(folder
        .read(&first.entries[0].id, 0, "", false, false, "")
        .is_err());
    let next = folder.read("", 0, "", false, false, "").unwrap();
    assert!(!next.entries[0].folder);
}

#[cfg(windows)]
#[test]
fn seeded_open_a_local_folder_without_following_a_junction() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("Trip photos").join("日曜日");
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("Tea.md"), "Tea").unwrap();
    let status = std::process::Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J", "Shortcut", "Trip photos"])
        .current_dir(temp.path())
        .status()
        .unwrap();
    assert!(status.success());
    let mut folder = Folder::open(&path).unwrap();
    assert_eq!(
        folder.read("", 0, "", false, false, "").unwrap().entries[0].name,
        "Tea.md"
    );
    assert!(Folder::open(&path.join("Tea.md")).is_err());
    let link = temp.path().join("Shortcut");
    assert!(Folder::open(&link.join("日曜日")).is_err());
    assert!(Folder::open(&link).is_err());
}

fn point(display: &exact_windows::Display<DirectoryCalls>, name: &str) -> (i32, i32) {
    let node = display
        .host
        .find(name)
        .unwrap_or_else(|| panic!("Missing {name}"));
    let button = display
        .host
        .presented()
        .unwrap()
        .controls
        .iter()
        .find(|c| c.node == node)
        .unwrap()
        .rect;
    (button.x + 8, button.y + 8)
}

fn press(display: &mut exact_windows::Display<DirectoryCalls>, name: &str) {
    use exact_windows::Input;
    let show = |frame, _| Ok(frame);
    let (x, y) = point(display, name);
    display.dispatch(Input::Down(x, y), show).unwrap();
    display.dispatch(Input::Up(x, y), show).unwrap();
}

#[test]
fn seeded_retiring_photos_stops_the_next_read_and_discards_the_first() {
    use exact_windows::{Display, Input};
    let preview = PicturePreview::default();
    let (tx, rx) = mpsc::sync_channel(1);
    let mut app = Display::with_calls(
        plan().unwrap(),
        DirectoryCalls(tx, preview.clone()),
        (640, 480),
        96,
        || {},
    )
    .unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    let (Request::Folder(..), listing) = rx.try_recv().unwrap() else {
        panic!()
    };
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.png", "b.png", "c.png"] {
        fs::write(dir.path().join(name), b"").unwrap();
    }
    let page = Folder::open(dir.path())
        .unwrap()
        .read("", 0, "", false, false, "")
        .unwrap();
    listing.give(Ok(page.value()));
    app.dispatch(Input::Tick, show).unwrap();
    assert!(rx.try_recv().is_err());
    press(&mut app, "photos");
    let (Request::Thumbnails(ids), answer) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(ids.len(), 3);
    let mut reads = 0;
    let retired = preview.thumbnails(answer.key(), &ids, |_| {
        reads += 1;
        app.dispatch(Input::Stroke("Escape", Default::default(), false), show)
            .unwrap();
        Ok(sample(1, 1))
    });
    assert_eq!(reads, 1);
    assert!(retired.is_err());
    answer.give(retired);
    app.dispatch(Input::Tick, show).unwrap();
    assert!(app.host.find("range").is_none());
    assert!(rx.try_recv().is_err());
    press(&mut app, "photos");
    let (Request::Thumbnails(_), answer) = rx.try_recv().unwrap() else {
        panic!()
    };
    answer.give(Err("No thumbnails".into()));
    app.dispatch(Input::Tick, show).unwrap();
    press(&mut app, "preview");
    let (Request::Picture(_), answer) = rx.try_recv().unwrap() else {
        panic!()
    };
    answer.give(Err("No preview".into()));
    app.dispatch(Input::Tick, show).unwrap();
    let targets = app.targets();
    let right = || targets.capture(Input::Stroke("ArrowRight", Default::default(), false));
    let mut waiting = None;
    let event = app
        .sample(right(), &mut None, || {
            let (Request::Picture(_), next) = rx.try_recv().ok()? else {
                panic!()
            };
            waiting = Some(next);
            Some(right())
        })
        .unwrap();
    app.deliver(event, show).unwrap();
    assert!(app.host.text("detail").unwrap().starts_with("c.png"));
    waiting.unwrap().give(Err("Retired preview".into()));
    assert!(matches!(rx.try_recv(), Ok((Request::Picture(_), _))));
    preview.begin_thumbnails(5);
    let ids: Vec<_> = (0..5).map(|n| n.to_string()).collect();
    assert!(preview
        .thumbnails(5, &["a".into(), "a".into()], |_| panic!())
        .is_err());
    assert!(preview.thumbnails(5, &ids, |_| panic!()).is_err());
    preview.cancel_thumbnails(Some(4));
    assert!(preview
        .thumbnails(5, &ids[..1], |_| Ok(sample(1, 1)))
        .is_ok());
}

#[test]
fn hourly_seeded_thumbnails_follow_the_visible_group_and_keep_bad_files_in_place() {
    use exact_windows::{Display, Input};
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, bytes: &[u8]| fs::write(dir.path().join(name), bytes).unwrap();
    write("00.txt", b"non-image");
    let png = sample(417, 126);
    for name in ["1.PNG", "2.png", "3.png", "4.png"] {
        write(name, &png);
    }
    write("5.png", &sample(83, 131));
    let (tx, rx) = mpsc::channel();
    let mut app = Display::with_calls(
        plan().unwrap(),
        Folder::open(dir.path()).unwrap().worker().unwrap(),
        (640, 480),
        96,
        move || {
            let _ = tx.send(());
        },
    )
    .unwrap();
    let show = |frame, _| Ok(frame);
    let settle = |app: &mut Display<DirectoryCalls>| {
        while app.host.unanswered() > 0 {
            rx.recv_timeout(Duration::from_secs(10)).unwrap();
            app.dispatch(Input::Tick, show).unwrap();
        }
    };
    app.dispatch(Input::Expose, show).unwrap();
    settle(&mut app);
    assert!(app.host.find("thumb-0").is_none());
    write("2.png", b"broken since listing");
    press(&mut app, "photos");
    settle(&mut app);
    assert_eq!(app.host.text("label-0").as_deref(), Some("1.PNG"));
    assert!(app.host.find("thumb-0").is_some());
    assert!(app.host.find("thumb-1").is_none());
    assert!(app.host.find("thumb-3").is_some());
    assert!(app.host.find("thumb-4").is_none());
    press(&mut app, "tile-3");
    assert_eq!(app.host.unanswered(), 0);
    assert!(app.host.text("detail").unwrap().starts_with("4.png"));
    press(&mut app, "preview");
    settle(&mut app);
    assert_eq!(app.host.text("dimensions").as_deref(), Some("417 × 126"));
    let tile = app.host.find("tile-0").unwrap();
    let frame = app.host.presented().unwrap();
    let rect = frame
        .controls
        .iter()
        .find(|button| button.node == tile)
        .unwrap()
        .rect;
    let center = rect.x + rect.w / 2;
    let lines = (rect.y..rect.y + rect.h)
        .filter(|&y| matches!(frame.frame.pixel(center, y), Some(0xff366ba0 | 0xff073e75)))
        .count();
    assert!(lines >= 24, "first thumbnail has {lines} visible rows");
    let key = |app: &mut Display<DirectoryCalls>, key| {
        app.dispatch(Input::Stroke(key, Default::default(), false), show)
            .unwrap()
    };
    key(&mut app, "ArrowRight");
    settle(&mut app);
    assert_eq!(app.host.text("range").as_deref(), Some("Photos 5 of 5"));
    assert_eq!(app.host.text("dimensions").as_deref(), Some("83 × 131"));
    app.dispatch(Input::Resize((960, 840), 96), show).unwrap();
    assert_eq!(app.host.unanswered(), 0);
    let frame = &app.host.presented().unwrap().frame;
    let picture_rows = (300..740)
        .filter(|&y| matches!(frame.pixel(480, y), Some(0xff366ba0 | 0xff073e75)))
        .count();
    assert!(
        picture_rows >= 320,
        "only {picture_rows} rows of the portrait in the larger window"
    );
    app.dispatch(Input::Resize((640, 480), 96), show).unwrap();
    key(&mut app, "ArrowRight");
    assert_eq!(app.host.unanswered(), 0);
    assert!(app.host.find("photo").is_some());
    key(&mut app, "ArrowLeft");
    settle(&mut app);
    assert!(app.host.text("detail").unwrap().starts_with("4.png"));
    assert_eq!(app.host.text("dimensions").as_deref(), Some("417 × 126"));
    key(&mut app, "ArrowLeft");
    key(&mut app, "ArrowLeft");
    settle(&mut app);
    assert!(app.host.text("detail").unwrap().starts_with("2.png"));
    assert!(app.host.find("preview-error").is_some());
    assert!(app.host.find("photo").is_none());
    key(&mut app, "ArrowRight");
    key(&mut app, "ArrowRight");
    settle(&mut app);
    assert!(app.host.find("photo").is_some());
    key(&mut app, "Escape");
    assert!(app.host.find("photo").is_none());
    key(&mut app, "ArrowLeft");
    assert_eq!(app.host.unanswered(), 0);
    assert!(app.host.text("detail").unwrap().starts_with("3.png"));
    let burst = |app: &mut Display<DirectoryCalls>, a, b| {
        let targets = app.targets();
        let capture = |key| targets.capture(Input::Stroke(key, Default::default(), false));
        let mut queued = Some(capture(b));
        let mut pending = None;
        let first = app
            .sample(capture(a), &mut pending, || queued.take())
            .unwrap();
        app.deliver(first, show).unwrap();
        if let Some(next) = pending.or(queued) {
            app.deliver(next, show).unwrap();
        }
    };
    burst(&mut app, "ArrowLeft", "ArrowLeft");
    assert!(app.host.text("detail").unwrap().starts_with("1.PNG"));
    burst(&mut app, "ArrowRight", "ArrowLeft");
    assert!(app.host.text("detail").unwrap().starts_with("2.png"));
    burst(&mut app, "ArrowRight", "Enter");
    assert!(app.host.text("detail").unwrap().starts_with("3.png"));
    assert_eq!(app.host.unanswered(), 0);
    assert!(app.host.find("photo").is_none());
    press(&mut app, "more-photos");
    settle(&mut app);
    assert_eq!(app.host.text("label-0").as_deref(), Some("5.png"));
    assert_eq!(app.host.text("range").as_deref(), Some("Photos 5 of 5"));
    assert!(app.host.find("thumb-0").is_some());
    assert!(app.host.find("thumb-1").is_none());
    key(&mut app, "ArrowLeft");
    settle(&mut app);
    assert!(app.host.text("detail").unwrap().starts_with("4.png"));
    assert!(app.host.find("photo").is_none());
    key(&mut app, "ArrowRight");
    settle(&mut app);
    press(&mut app, "previous-photos");
    key(&mut app, "Escape");
    settle(&mut app);
    assert!(app.host.find("thumb-0").is_none());
    assert_eq!(app.host.text("entry-0").as_deref(), Some("00.txt"));
    press(&mut app, "open-5");
    press(&mut app, "photos");
    settle(&mut app);
    assert_eq!(app.host.text("label-0").as_deref(), Some("5.png"));
}

#[test]
fn hourly_seeded_folder_reveal_cannot_edit_the_filter_copy_or_repeat() {
    let root = tempfile::tempdir().unwrap();
    let source = include_str!("../../../../apps/files/app.contract");
    let scroll = r#"scrollIntoView("entries", revealKey, block="nearest")"#;
    let rejected = |plan| {
        let calls = Folder::open(root.path()).unwrap().worker().unwrap();
        exact_windows::Display::with_calls(plan, calls, (640, 480), 96, || {}).is_err()
    };
    for invalid in [
        source.replace("change(revealFolder)", "after(10, revealFolder)"),
        source.replace("change(revealFolder)", "change(copyName)"),
        source.replacen("offset=-26", "offset=-matchIndex", 1),
        source.replace(scroll, r#"focus("filter")"#),
        source.replace(scroll, "choice = revealKey"),
        source.replace(scroll, &format!("{scroll}\n    copyName()")),
    ] {
        assert_ne!(source, invalid);
        assert!(rejected(contract::compile(&invalid).unwrap()));
    }
    let mut alias = plan().unwrap();
    alias.timers[0].action = alias
        .handlers
        .iter()
        .find(|h| h.event == exact_plan::EventKind::Input)
        .unwrap()
        .action;
    assert!(rejected(alias));
}

#[test]
fn seeded_back_reveals_the_folder_once_and_uses_its_new_row() {
    use exact_windows::{Display, Held, Input};
    use std::{sync::mpsc, time::Duration};

    let root = tempfile::tempdir().unwrap();
    for index in 0..40 {
        fs::create_dir(root.path().join(format!("Box {index:02}"))).unwrap();
    }
    let (send, recv) = mpsc::channel();
    let calls = Folder::open(root.path()).unwrap().worker().unwrap();
    let mut app = Display::with_calls(plan().unwrap(), calls, (640, 480), 96, move || {
        let _ = send.send(());
    })
    .unwrap();
    let show = |frame, _| Ok(frame);
    let settle = |app: &mut Display<DirectoryCalls>| {
        while app.host.unanswered() > 0 {
            recv.recv_timeout(Duration::from_secs(10)).unwrap();
            app.dispatch(Input::Tick, show).unwrap();
        }
    };
    let key = |app: &mut Display<DirectoryCalls>, key| {
        app.dispatch(Input::Stroke(key, Held::default(), false), show)
            .unwrap();
        settle(app);
    };
    app.dispatch(Input::Expose, show).unwrap();
    settle(&mut app);
    key(&mut app, "End");
    key(&mut app, "Enter");
    fs::remove_dir(root.path().join("Box 00")).unwrap();
    press(&mut app, "back");
    settle(&mut app);
    assert!(app.host.text("detail").unwrap().starts_with("Box 39"));
    if let Some(deadline) = app.host.deadline() {
        app.host.wake(deadline).unwrap();
        app.dispatch(Input::Tick, show).unwrap();
    }
    assert!(app.host.deadline().is_none());
    assert_ne!(app.host.focus(), app.host.find("selection"));
    let node = app.host.find("open-38").unwrap();
    assert!(app.host.presented().unwrap().controls.iter().any(|c| {
        c.node == node && c.rect.y >= c.clip.y && c.rect.y + c.rect.h <= c.clip.y + c.clip.h
    }));
    key(&mut app, "ArrowUp");
    assert!(app.host.text("detail").unwrap().starts_with("Box 38"));
    assert_eq!(app.host.focus(), app.host.find("selection"));
    key(&mut app, "Enter");
    press(&mut app, "back");
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "Box").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    settle(&mut app);
    assert!(app.host.text("detail").is_none());
    assert_eq!(app.host.field_text(face.field.node), "Box");
    assert!(app.host.deadline().is_none());
    press(&mut app, "forward");
    settle(&mut app);
    fs::remove_dir(root.path().join("Box 38")).unwrap();
    fs::write(root.path().join("Box 38"), "file").unwrap();
    press(&mut app, "back");
    settle(&mut app);
    assert!(app.host.text("detail").is_none());
    assert!(app.host.find("forward").is_none());
}

#[test]
fn hourly_seeded_back_returns_to_the_parent_page_and_name_search() {
    use exact_windows::{Display, Held, Input};
    use std::{sync::mpsc, time::Duration};

    let root = tempfile::tempdir().unwrap();
    for i in 0..PAGE {
        fs::write(root.path().join(format!("Trip {i:03}")), "").unwrap();
    }
    fs::write(root.path().join("Other"), "").unwrap();
    fs::create_dir_all(root.path().join("Trip West/Coast")).unwrap();
    fs::write(root.path().join("Trip West/Coast/map"), "").unwrap();
    let (send, recv) = mpsc::channel();
    let calls = Folder::open(root.path()).unwrap().worker().unwrap();
    let mut app = Display::with_calls(plan().unwrap(), calls, (640, 480), 96, move || {
        let _ = send.send(());
    })
    .unwrap();
    let show = |frame, _| Ok(frame);
    let settle = |app: &mut Display<DirectoryCalls>| {
        while app.host.unanswered() > 0 {
            recv.recv_timeout(Duration::from_secs(10)).unwrap();
            app.dispatch(Input::Tick, show).unwrap();
        }
        app.host.text("entry-0")
    };
    let click = |app: &mut Display<DirectoryCalls>, id| {
        press(app, id);
        settle(app)
    };
    app.dispatch(Input::Expose, show).unwrap();
    settle(&mut app);
    assert!(app.host.find("back").is_none());
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "Trip").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    click(&mut app, "search-folder");
    assert_eq!(click(&mut app, "order").as_deref(), Some("Trip West"));
    assert_eq!(click(&mut app, "next").as_deref(), Some("Trip 000"));
    assert_eq!(click(&mut app, "previous").as_deref(), Some("Trip West"));
    assert_eq!(click(&mut app, "open-0").as_deref(), Some("Coast"));
    fs::write(root.path().join("Trip West/Walk.md"), "Trip").unwrap();
    click(&mut app, "order");
    assert_eq!(click(&mut app, "back").as_deref(), Some("Trip West"));
    assert_eq!(app.host.text("term").as_deref(), Some("Trip"));
    assert_eq!(click(&mut app, "forward").as_deref(), Some("Coast"));
    assert_eq!(click(&mut app, "back").as_deref(), Some("Trip West"));
    assert_eq!(click(&mut app, "order").as_deref(), Some("Trip 000"));
    assert!(app.host.find("forward").is_none());
    assert_eq!(click(&mut app, "next").as_deref(), Some("Trip West"));
    assert_eq!(click(&mut app, "open-0").as_deref(), Some("Coast"));
    let location = app.host.find("location").unwrap();
    let width = app.host.snapshot().item(location).unwrap().node.width;
    assert!(width >= 200., "folder name squeezed to {width} pixels");
    assert_eq!(click(&mut app, "open-0").as_deref(), Some("map"));
    let alt = Held {
        alt: true,
        ..Held::default()
    };
    app.dispatch(Input::Stroke("ArrowLeft", alt, true), show)
        .unwrap();
    assert_eq!(settle(&mut app).as_deref(), Some("map"));
    app.dispatch(Input::Stroke("ArrowLeft", alt, false), show)
        .unwrap();
    assert_eq!(settle(&mut app).as_deref(), Some("Coast"));
    assert_eq!(click(&mut app, "back").as_deref(), Some("Trip West"));
    assert_eq!(app.host.text("term").as_deref(), Some("Trip"));
    assert!(app.host.find("back").is_none());
    app.dispatch(Input::Stroke("ArrowRight", alt, true), show)
        .unwrap();
    assert_eq!(settle(&mut app).as_deref(), Some("Trip West"));
    app.dispatch(Input::Stroke("ArrowRight", alt, false), show)
        .unwrap();
    assert_eq!(settle(&mut app).as_deref(), Some("Coast"));
    app.dispatch(
        Input::Stroke("BrowserForward", Held::default(), false),
        show,
    )
    .unwrap();
    assert_eq!(settle(&mut app).as_deref(), Some("map"));
    assert!(app.host.find("forward").is_none());
    assert_eq!(click(&mut app, "back").as_deref(), Some("Coast"));
    fs::rename(root.path().join("Trip West/Coast"), root.path().join("Old")).unwrap();
    fs::write(root.path().join("Trip West/Coast"), "").unwrap();
    assert_eq!(click(&mut app, "refresh").as_deref(), Some("Coast"));
    assert!(app.host.find("forward").is_none());
    assert_eq!(click(&mut app, "find-text").as_deref(), Some("Walk.md"));
    assert_eq!(click(&mut app, "back").as_deref(), Some("Trip West"));
    assert_eq!(app.host.text("term").as_deref(), Some("Trip"));
    assert_eq!(click(&mut app, "forward").as_deref(), Some("Coast"));
    assert!(app.host.find("term").is_none());
    assert_eq!(click(&mut app, "back").as_deref(), Some("Trip West"));
    click(&mut app, "open-0");
    assert!(app.host.find("forward").is_none());
    let edit = draft.replace(0..4, "map").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    fs::remove_file(root.path().join("Trip 000")).unwrap();
    app.dispatch(Input::Stroke("BrowserBack", Held::default(), false), show)
        .unwrap();
    assert_eq!(settle(&mut app).as_deref(), Some("Trip 001"));
    assert_eq!(app.host.text("term").as_deref(), Some("Trip"));
    assert_eq!(app.host.field_text(face.field.node), "map");
    assert!(app.host.find("previous").is_none());
}

#[test]
fn hourly_seeded_large_folder_bounds_the_page_and_renders_on_answer() {
    use exact_windows::{Display, Input};
    use std::{sync::mpsc, time::Duration};

    let temp = tempfile::tempdir().unwrap();
    for i in 0..513 {
        fs::write(temp.path().join(format!("Ticket {i:03}")), "tea").unwrap();
    }
    let photo = temp.path().join("Ticket 129.png");
    fs::rename(temp.path().join("Ticket 129"), &photo).unwrap();
    let mut folder = Folder::open(temp.path()).unwrap();
    let first = folder.read("", 0, "", false, false, "").unwrap();
    assert_eq!(first.entries.len(), PAGE);
    let next = folder.read("", 1, "", false, false, "").unwrap();
    assert_eq!(next.entries[0].name, format!("Ticket {PAGE:03}"));
    let (send, recv) = mpsc::channel();
    let mut display = Display::with_calls(
        plan().unwrap(),
        folder.worker().unwrap(),
        (640, 480),
        96,
        move || {
            let _ = send.send(());
        },
    )
    .unwrap();
    let show = |frame, _| Ok(frame);
    display.dispatch(Input::Expose, show).unwrap();
    let settle = |display: &mut Display<DirectoryCalls>| {
        while display.host.unanswered() > 0 {
            recv.recv_timeout(Duration::from_secs(10)).unwrap();
            display.dispatch(Input::Tick, show).unwrap();
        }
    };
    settle(&mut display);
    assert_eq!(display.host.text("count").as_deref(), Some("513 items"));
    assert_eq!(display.host.text("entry-0").as_deref(), Some("Ticket 000"));
    assert!(display.host.presented().unwrap().controls.len() < PAGE);
    let first_name = |app: &mut Display<DirectoryCalls>, id| {
        press(app, id);
        settle(app);
        app.host.text("entry-0")
    };
    assert_eq!(
        first_name(&mut display, "order").as_deref(),
        Some("Ticket 512")
    );
    assert_eq!(
        first_name(&mut display, "next").as_deref(),
        Some("Ticket 384")
    );
    assert_eq!(
        first_name(&mut display, "refresh").as_deref(),
        Some("Ticket 384")
    );
    press(&mut display, "open-0");
    assert!(display.host.find("detail").is_some());
    assert_eq!(
        first_name(&mut display, "order").as_deref(),
        Some("Ticket 000")
    );
    assert!(display.host.find("detail").is_none());
    assert!(display.host.find("previous").is_none());
    let (face, shown) = display.input_face().expect("filter this page");
    assert_eq!(face.label, "Filter names");
    let field = face.field;
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let targets = display.targets();
    let mut filter = |display: &mut Display<DirectoryCalls>, text: &str| {
        let before = display.host.unanswered();
        let edit = draft.replace(0..draft.units(), text).unwrap().unwrap();
        display.deliver(targets.edit(edit), show).unwrap();
        assert!(display.host.unanswered() <= before);
    };
    display
        .dispatch(Input::Stroke("End", Default::default(), false), show)
        .unwrap();
    assert!(display.host.presented().unwrap().scrollers[0].offset > 0.);
    filter(&mut display, "Ticket 0");
    assert_eq!(display.host.presented().unwrap().scrollers[0].offset, 0.);
    assert_eq!(display.host.text("entry-0").as_deref(), Some("Ticket 000"));
    assert_eq!(display.input_face().unwrap().0.field, field);
    filter(&mut display, "tIcKeT 12");
    let ctrl = exact_windows::Held {
        control: true,
        ..Default::default()
    };
    display
        .dispatch(Input::Stroke("f", ctrl, false), show)
        .unwrap();
    assert_eq!(display.host.focus(), Some(field.node));
    display.dispatch(Input::FieldFocus(true), show).unwrap();
    assert_eq!(display.host.focus(), Some(field.node));
    display
        .dispatch(Input::Resize((280, 96), 192), show)
        .unwrap();
    assert!(
        display.input_face().is_some(),
        "a narrow frame lost its field"
    );
    display
        .dispatch(Input::Resize((1280, 960), 192), show)
        .unwrap();
    let (scaled, _) = display.input_face().unwrap();
    assert_eq!(scaled.field, field);
    assert_eq!(scaled.area, face.area);
    assert_eq!(display.host.field_text(field.node), "tIcKeT 12");
    display.dispatch(Input::FieldTab(false), show).unwrap();
    assert_eq!(display.host.focus(), display.host.find("home"));
    display
        .dispatch(Input::Resize((640, 480), 96), show)
        .unwrap();
    assert_eq!(
        display.host.text("entry-120").as_deref(),
        Some("Ticket 120")
    );
    assert_eq!(
        display.host.text("count").as_deref(),
        Some("8 matches on this page")
    );
    assert!(display.host.find("open-0").is_none());
    let highlighted = |app: &Display<DirectoryCalls>, index| {
        let node = app.host.find(&format!("open-{index}")).unwrap();
        let page = app.host.presented().unwrap();
        let row = page.controls.iter().find(|c| c.node == node).unwrap().rect;
        let color = page.frame.pixel(row.x + 8, row.y + 8).unwrap();
        matches!(color, 0xffdaeee9 | 0xff194b45)
    };
    let key = |app: &mut Display<DirectoryCalls>, name| {
        app.dispatch(Input::Stroke(name, Default::default(), false), show)
            .unwrap()
    };
    key(&mut display, "End");
    assert!(
        highlighted(&display, 127),
        "last filtered row lost its selection"
    );
    assert!(display
        .host
        .text("detail")
        .unwrap()
        .starts_with("Ticket 127"));
    filter(&mut display, "Ticket 120");
    assert!(display.host.text("detail").is_none());
    key(&mut display, "Home");
    assert!(
        highlighted(&display, 120),
        "single match lost its selection"
    );
    assert!(display
        .host
        .text("detail")
        .unwrap()
        .starts_with("Ticket 120"));
    filter(&mut display, "Tea");
    assert!(display.host.find("empty-filter").is_some());
    filter(&mut display, "");
    assert!(display
        .host
        .text("detail")
        .unwrap()
        .starts_with("Ticket 120"));
    let click = |display: &mut Display<DirectoryCalls>, name: &str| {
        press(display, name);
        settle(display);
        (display.host.text("entry-0"), display.host.text("detail"))
    };
    assert_eq!(click(&mut display, "next").0.as_deref(), Some("Ticket 128"));
    assert_eq!(
        click(&mut display, "open-0").1.as_deref(),
        Some("Ticket 128    /    3 bytes")
    );
    click(&mut display, "preview");
    assert_eq!(display.host.text("content").as_deref(), Some("tea"));
    key(&mut display, "Escape");
    assert!(display.host.text("content").is_none());
    let file = temp.path().join("Ticket 128");
    fs::write(&file, "湯").unwrap();
    click(&mut display, "preview");
    assert_eq!(display.host.text("content").as_deref(), Some("湯"));
    click(&mut display, "preview");
    fs::write(&file, [0xff]).unwrap();
    click(&mut display, "preview");
    assert!(display.host.text("preview-error").is_some());
    assert!(display.host.text("content").is_none());
    key(&mut display, "ArrowDown");
    assert!(display.host.text("preview-error").is_none());
    assert!(display.host.find("photo").is_none());
    fs::write(&photo, sample(13, 11)).unwrap();
    click(&mut display, "preview");
    assert_eq!(display.host.text("dimensions").as_deref(), Some("13 × 11"));
    assert!(display.host.find("photo").is_some());
    // The first sample is RGBA (0, 67, 134, 201) over the light or dark panel.
    let painted = |display: &Display<DirectoryCalls>| {
        display
            .host
            .presented()
            .unwrap()
            .frame
            .pixels
            .iter()
            .any(|p| matches!(p, 0xff366ba0 | 0xff073e75))
    };
    assert!(painted(&display));
    fs::write(&photo, b"invalid").unwrap();
    display
        .dispatch(Input::Resize((680, 510), 96), show)
        .unwrap();
    assert!(painted(&display));
    display
        .dispatch(Input::Resize((640, 480), 96), show)
        .unwrap();
    key(&mut display, "Escape");
    assert!(display.host.find("photo").is_none());
    assert!(!painted(&display));
    click(&mut display, "preview");
    assert!(display.host.text("preview-error").is_some());
    assert!(display.host.find("photo").is_none());
    assert_eq!(
        click(&mut display, "previous"),
        (Some("Ticket 000".to_owned()), None)
    );
    fs::create_dir(temp.path().join("Morning")).unwrap();
    fs::write(temp.path().join("Morning/Tea"), "t").unwrap();
    assert_eq!(click(&mut display, "refresh").0.as_deref(), Some("Morning"));
    let root_title = display.host.title().unwrap().to_owned();
    filter(&mut display, "Morn");
    assert_eq!(click(&mut display, "open-0").0.as_deref(), Some("Tea"));
    assert_eq!(display.host.field_text(field.node), "Morn");
    assert!(display.host.find("unfiltered").is_some());
    assert_eq!(click(&mut display, "refresh").0.as_deref(), Some("Tea"));
    filter(&mut display, "unmatched");
    assert!(display.host.find("empty-filter").is_some());
    assert!(display.host.find("unfiltered").is_none());
    assert_eq!(click(&mut display, "up").0.as_deref(), Some("Morning"));
    filter(&mut display, "Morning");
    press(&mut display, "open-0");
    filter(&mut display, "absent");
    settle(&mut display);
    assert!(display.host.find("empty-filter").is_some());
    assert_eq!(display.host.field_text(field.node), "absent");
    filter(&mut display, "");
    assert_eq!(
        display.host.title().unwrap(),
        format!("{} — Files", display.host.text("location").unwrap())
    );
    assert_eq!(click(&mut display, "up").0.as_deref(), Some("Morning"));
    assert_eq!(display.host.title(), Some(root_title.as_str()));
    use exact_windows::Held;
    let key = |display: &mut Display<DirectoryCalls>, name, held, repeat| {
        display
            .dispatch(Input::Stroke(name, held, repeat), show)
            .unwrap();
        settle(display);
        display.host.text("entry-0")
    };
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    let alt = Held {
        alt: true,
        ..Held::default()
    };
    let plain = Held::default();
    assert_eq!(
        key(&mut display, "PageDown", ctrl, false).as_deref(),
        Some("Ticket 127")
    );
    assert_eq!(
        key(&mut display, "PageDown", ctrl, true).as_deref(),
        Some("Ticket 127")
    );
    assert_eq!(
        key(&mut display, "PageUp", ctrl, false).as_deref(),
        Some("Morning")
    );
    fs::write(temp.path().join("Breakfast"), "tea").unwrap();
    assert_eq!(
        key(&mut display, "F5", plain, false).as_deref(),
        Some("Breakfast")
    );
    let mut order_reached = false;
    let mut largest_reached = false;
    let mut newest_reached = false;
    for _ in 0..8 {
        key(&mut display, "Tab", plain, false);
        newest_reached |= display.host.focus() == Some(display.host.find("newest").unwrap());
        largest_reached |= display.host.focus() == Some(display.host.find("largest").unwrap());
        order_reached |= display.host.focus() == Some(display.host.find("order").unwrap());
    }
    assert!(order_reached && largest_reached && newest_reached);
    assert_eq!(
        key(&mut display, "Enter", plain, false).as_deref(),
        Some("Tea")
    );
    assert_eq!(
        key(&mut display, "ArrowUp", alt, false).as_deref(),
        Some("Breakfast")
    );

    let visible = |app: &Display<DirectoryCalls>, index| {
        let node = app.host.find(&format!("open-{index}")).unwrap();
        assert!(
            app.host.presented().unwrap().controls.iter().any(|c| {
                c.node == node && c.rect.y >= c.clip.y && c.rect.y + c.rect.h <= c.clip.y + c.clip.h
            }),
            "hidden row {index}"
        );
    };
    key(&mut display, "End", plain, false);
    assert_eq!(
        display.host.text("detail").as_deref(),
        Some("Ticket 125    /    3 bytes")
    );
    visible(&display, 127);
    let path = temp.path().join("Ticket 125");
    let text = "Platform seven\n".repeat(80);
    fs::write(&path, &text).unwrap();
    key(&mut display, "Enter", plain, false);
    assert_eq!(display.host.text("content").as_deref(), Some(text.as_str()));
    fs::write(&path, "Updated time").unwrap();
    key(&mut display, "Enter", ctrl, false);
    let reader = display.host.find("reader").expect("missing text reader");
    assert_eq!(display.host.focus(), Some(reader));
    let pane = |app: &Display<DirectoryCalls>| {
        let ports = &app.host.presented().unwrap().scrollers;
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].node, reader);
        ports[0]
    };
    assert!(pane(&display).port.h > 128);
    let label = display.host.find("content").unwrap();
    let content = display.host.snapshot().item(label).unwrap().node;
    assert!(
        content.x >= 4. && content.y >= 4.,
        "reader focus covers text"
    );
    key(&mut display, "PageDown", plain, false);
    let first = pane(&display).offset;
    assert!(first > 0.);
    key(&mut display, "ArrowDown", plain, false);
    assert!(pane(&display).offset > first);
    key(&mut display, "End", plain, false);
    let last = pane(&display);
    assert!((last.content - last.port.h as f32 - last.offset).abs() < 1.);
    key(&mut display, "Home", plain, false);
    assert_eq!(pane(&display).offset, 0.);
    key(&mut display, "Escape", plain, false);
    visible(&display, 127);
    assert_eq!(display.host.focus(), display.host.find("preview"));
    assert_eq!(display.host.text("content").as_deref(), Some(text.as_str()));
    key(&mut display, "Escape", plain, false);
    assert!(display.host.find("content").is_none());
    key(&mut display, "Enter", plain, false);
    assert_eq!(
        display.host.text("content").as_deref(),
        Some("Updated time")
    );
    click(&mut display, "expand");
    assert_eq!(display.host.focus(), display.host.find("reader"));
    click(&mut display, "preview");
    assert!(display.host.find("content").is_none());
    visible(&display, 127);
    fs::write(path, "tea").unwrap();
    key(&mut display, "ArrowUp", plain, false);
    visible(&display, 126);
    assert_eq!(
        display.host.text("detail").as_deref(),
        Some("Ticket 124    /    3 bytes")
    );
    key(&mut display, "Home", plain, false);
    visible(&display, 0);
    filter(&mut display, "Morning");
    key(&mut display, "ArrowDown", plain, false);
    key(&mut display, "Enter", plain, false);
    assert_eq!(display.host.text("entry-0").as_deref(), Some("Tea"));
    assert_eq!(display.host.text("detail"), None);
    filter(&mut display, "");

    let (copied, receive) = mpsc::channel();
    display
        .host
        .on_copy(move |text| copied.send(text.to_owned()).unwrap());
    key(&mut display, "c", ctrl, false);
    assert!(receive.try_recv().is_err());
    fs::write(temp.path().join("Morning/星.md"), "tea").unwrap();
    key(&mut display, "F5", plain, false);
    key(&mut display, "End", plain, false);
    key(&mut display, "c", ctrl, false);
    assert_eq!(receive.try_recv().unwrap(), "星.md");
    key(&mut display, "F5", plain, false);
    assert_eq!(display.host.text("detail"), None);
    key(&mut display, "c", ctrl, false);
    assert!(receive.try_recv().is_err());
    assert_eq!(
        key(&mut display, "Home", ctrl, false).as_deref(),
        Some("Breakfast")
    );
    key(&mut display, "ArrowDown", plain, false);
    assert_eq!(
        display.host.text("detail").as_deref(),
        Some("Breakfast    /    3 bytes")
    );
    assert!(display.host.find("preview").is_some());
    assert_eq!(display.host.text("content"), None);
    key(&mut display, "Enter", plain, false);
    assert_eq!(display.host.text("content").as_deref(), Some("tea"));
    key(&mut display, "Escape", plain, false);
    assert_eq!(display.host.text("content"), None);
    assert_eq!(display.host.focus(), display.host.find("preview"));
    key(&mut display, "Enter", plain, false);
    assert_eq!(display.host.text("content").as_deref(), Some("tea"));
    key(&mut display, "Enter", plain, false);
    assert_eq!(display.host.text("content"), None);
    click(&mut display, "selection");
    assert_eq!(display.host.text("detail"), None);
    let row = point(&display, "open-1");
    display.dispatch(Input::Context(Some(row)), show).unwrap();
    assert_eq!(
        display.host.text("detail").as_deref(),
        Some("Morning    /    Enter to open")
    );
    key(&mut display, "c", ctrl, false);
    assert_eq!(receive.try_recv().unwrap(), "Morning");
    let menu = display.host.shortcut().unwrap();
    assert_eq!(
        menu.actions,
        [
            ("Open folder".into(), true),
            ("Copy name".into(), true),
            ("Refresh".into(), true),
            ("Select same extension on page".into(), false),
        ]
    );
    display.host.invoke_shortcut(&menu, 1).unwrap();
    assert_eq!(receive.try_recv().unwrap(), "Morning");
    key(&mut display, "F5", plain, false);
    display.host.invoke_shortcut(&menu, 0).unwrap();
    assert_eq!(display.host.text("entry-0").as_deref(), Some("Breakfast"));
    key(&mut display, "Home", plain, false);
    display.dispatch(Input::Context(None), show).unwrap();
    let file = display.host.shortcut().unwrap();
    assert_eq!(file.actions[0], ("Preview".into(), true));
    display.host.invoke_shortcut(&file, 0).unwrap();
    display.dispatch(Input::Tick, show).unwrap();
    settle(&mut display);
    assert_eq!(display.host.text("content").as_deref(), Some("tea"));
    display.dispatch(Input::Context(None), show).unwrap();
    let hide = display.host.shortcut().unwrap();
    assert_eq!(hide.actions[0], ("Hide preview".into(), true));
    display.host.invoke_shortcut(&hide, 0).unwrap();
    display.dispatch(Input::Tick, show).unwrap();
    assert_eq!(display.host.text("content"), None);
    filter(&mut display, "Morn");
    key(&mut display, "ArrowDown", plain, false);
    display.dispatch(Input::Context(None), show).unwrap();
    let folder = display.host.shortcut().unwrap();
    display.host.invoke_shortcut(&folder, 0).unwrap();
    display.dispatch(Input::Tick, show).unwrap();
    settle(&mut display);
    assert_eq!(display.host.text("entry-0").as_deref(), Some("Tea"));

    fs::write(temp.path().join("Morning/星ΟΣ"), "nested").unwrap();
    for i in 0..=PAGE {
        fs::write(temp.path().join(format!("星ΟΣ {i:03}")), "tea").unwrap();
    }
    click(&mut display, "up");
    filter(&mut display, "星ος");
    assert!(display.host.find("empty-filter").is_some());
    press(&mut display, "search-folder");
    filter(&mut display, "missing");
    settle(&mut display);
    assert_eq!(
        display.host.text("scope").as_deref(),
        Some("129 matches in folder")
    );
    assert_eq!(display.host.text("term").as_deref(), Some("星ος"));
    assert_eq!(display.input_face().unwrap().0.field, field);
    assert!(display.host.find("empty-filter").is_some());
    filter(&mut display, "");
    assert_eq!(display.host.text("entry-0").as_deref(), Some("星ΟΣ 000"));
    assert_eq!(click(&mut display, "next").0.as_deref(), Some("星ΟΣ 128"));
    click(&mut display, "open-0");
    click(&mut display, "preview");
    assert_eq!(display.host.text("content").as_deref(), Some("tea"));
    fs::remove_file(temp.path().join("星ΟΣ 128")).unwrap();
    assert_eq!(
        click(&mut display, "refresh").0.as_deref(),
        Some("星ΟΣ 000")
    );
    assert!(display.host.find("previous").is_none());
    assert!(display.host.find("next").is_none());
    assert!(display.host.text("detail").is_none());
    filter(&mut display, "missing");
    click(&mut display, "search-folder");
    assert_eq!(
        display.host.text("scope").as_deref(),
        Some("0 matches in folder")
    );
    click(&mut display, "end-search");
    assert!(display.host.find("scope").is_none());
    assert_eq!(display.host.field_text(field.node), "missing");
    assert_eq!(display.host.text("entry-0").as_deref(), Some("Breakfast"));
    assert!(display.host.find("unfiltered").is_some());
    filter(&mut display, "");
    assert_eq!(display.host.text("entry-0").as_deref(), Some("Breakfast"));
    let library = temp.path().join("Library");
    fs::create_dir(&library).unwrap();
    for n in 0..PAGE {
        fs::write(library.join(format!("Day {n:03}.md")), "Morning").unwrap();
    }
    fs::write(
        library.join("Itinerary.MD"),
        "\u{feff}Trip\r\nMeet at Café 星",
    )
    .unwrap();
    fs::write(library.join("Large.md"), "Café".repeat(TEXT_BYTES)).unwrap();
    fs::write(library.join("Raw.txt"), b"Caf\xc3\xa9\0").unwrap();
    fs::write(library.join("Wrong.csv"), "Café").unwrap();
    fs::write(library.join("Broken.md"), [0xff]).unwrap();
    fs::create_dir(library.join("Zoo.txt")).unwrap();
    fs::write(library.join("Zoo.txt/inside.md"), "Café").unwrap();
    filter(&mut display, "Library");
    click(&mut display, "search-folder");
    click(&mut display, "open-0");
    filter(&mut display, "CAFÉ");
    assert!(display.host.find("find-text").is_some());
    click(&mut display, "find-text");
    assert!(display.host.find("empty-filter").is_some());
    assert!(display.host.find("next").is_some());
    assert_eq!(
        display.host.text("scope").as_deref(),
        Some("0 hits · 1 skipped")
    );
    assert_eq!(
        click(&mut display, "next").0.as_deref(),
        Some("Itinerary.MD")
    );
    assert_eq!(
        display.host.text("scope").as_deref(),
        Some("1 hit · 3 skipped")
    );
    assert_eq!(
        display.host.text("line-0").as_deref(),
        Some("2 · Meet at Café 星")
    );
    fs::write(library.join("Itinerary.MD"), "Plan changed").unwrap();
    click(&mut display, "open-0");
    click(&mut display, "preview");
    assert_eq!(
        display.host.text("content").as_deref(),
        Some("Plan changed")
    );
    click(&mut display, "refresh");
    assert!(display.host.find("line-0").is_none());
    assert!(display.host.find("detail").is_none());
    click(&mut display, "end-search");
    assert!(display.host.find("scope").is_none());
    click(&mut display, "up");
    filter(&mut display, "");
    display.dispatch(Input::FieldFocus(true), show).unwrap();
    let edit = draft.replace(0..0, "Ticket 512").unwrap().unwrap();
    let revision = edit.revision;
    let submit = || targets.submit(field, shown, revision);
    display.deliver(targets.edit(edit), show).unwrap();
    display.deliver(submit(), show).unwrap();
    display.deliver(submit(), show).unwrap();
    settle(&mut display);
    assert_eq!(display.host.text("entry-0").as_deref(), Some("Ticket 512"));
    assert_eq!(
        display.host.text("scope").as_deref(),
        Some("1 match in folder")
    );
    click(&mut display, "open-0");
    assert!(display
        .host
        .text("detail")
        .unwrap()
        .starts_with("Ticket 512"));
}

#[test]
fn seeded_wic_photos_fail_as_pictures_when_the_stream_is_invalid() {
    use selection::{listing, settle};
    let (root, mut app, _, wait) = listing(&["a.AVIF".into(), "b.heic".into()]);
    fs::write(root.path().join("a.AVIF"), b"\0\0\0\x10ftypavif\0\0\0\0").unwrap();
    press(&mut app, "photos");
    settle(&mut app, &wait);
    for tile in ["tile-0", "tile-1"] {
        assert!(app.host.find(tile).is_some());
    }
    press(&mut app, "tile-0");
    press(&mut app, "preview");
    settle(&mut app, &wait);
    assert!(app.host.find("preview-error").is_some());
}
