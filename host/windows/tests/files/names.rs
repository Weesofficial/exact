use super::*;

#[test]
fn hourly_seeded_all_names_reveals_a_moved_name_and_keeps_the_page_on_escape() {
    use exact_windows::{Display, Held, Input};

    let root = tempfile::tempdir().unwrap();
    for i in 0..256 {
        fs::write(root.path().join(format!("Tea {i:03}.txt")), "original").unwrap();
    }
    let (tx, rx) = mpsc::channel();
    let calls = Folder::open(root.path()).unwrap().worker().unwrap();
    let mut app = Display::with_calls(plan().unwrap(), calls, (640, 480), 96, move || {
        let _ = tx.send(());
    })
    .unwrap();
    let show = |frame, _| Ok(frame);
    let settle = |app: &mut Display<DirectoryCalls>| selection::settle(app, &rx);
    let key = |app: &mut Display<DirectoryCalls>, key| {
        app.dispatch(Input::Stroke(key, Held::default(), false), show)
            .unwrap();
        settle(app);
    };
    app.dispatch(Input::Expose, show).unwrap();
    settle(&mut app);
    assert!(app.host.find("all-names").is_some());
    press(&mut app, "open-0");
    press(&mut app, "all-names");
    settle(&mut app);
    key(&mut app, "End");
    assert_eq!(app.host.text("name-255").as_deref(), Some("Tea 255.txt"));
    assert!(app.host.presented().unwrap().controls.len() < PAGE);
    key(&mut app, "Escape");
    assert!(app.host.text("detail").unwrap().starts_with("Tea 000.txt"));
    press(&mut app, "preview");
    settle(&mut app);
    assert_eq!(app.host.text("content").as_deref(), Some("original"));
    key(&mut app, "Escape");
    press(&mut app, "all-names");
    settle(&mut app);
    key(&mut app, "End");
    fs::write(root.path().join("Coffee.txt"), "first").unwrap();
    key(&mut app, "Enter");
    assert_eq!(app.host.text("entry-0").as_deref(), Some("Tea 255.txt"));
    assert!(app.host.text("detail").unwrap().starts_with("Tea 255.txt"));
    assert!(app.host.find("preview").is_some());
    fs::remove_file(root.path().join("Coffee.txt")).unwrap();
    press(&mut app, "all-names");
    settle(&mut app);
    assert_eq!(app.host.text("name-255").as_deref(), Some("Tea 255.txt"));
    let (x, y) = point(&app, "show-name");
    app.dispatch(Input::Down(x, y), show).unwrap();
    key(&mut app, "ArrowUp");
    app.dispatch(Input::Up(x, y), show).unwrap();
    assert_eq!(app.host.focus(), app.host.find("show-name"));
    assert_eq!(
        app.host.text("current-name").as_deref(),
        Some("Tea 254.txt")
    );
    key(&mut app, "Escape");
    assert!(app.host.text("detail").unwrap().starts_with("Tea 255.txt"));
    press(&mut app, "all-names");
    settle(&mut app);
    fs::remove_file(root.path().join("Tea 255.txt")).unwrap();
    press(&mut app, "pick-255");
    settle(&mut app);
    assert!(app.host.find("detail").is_none());
    assert!(app.host.find("name-missing").is_some());
    press(&mut app, "all-names");
    settle(&mut app);
    key(&mut app, "End");
    let (face, shown) = app.input_face().unwrap();
    assert_eq!(face.label, "Filter names");
    assert!(app.host.text("scope").unwrap().starts_with("All names"));
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "eA 134").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    assert_eq!(app.host.unanswered(), 0);
    assert_eq!(app.host.text("name-0").as_deref(), Some("Tea 134.txt"));
    assert!(app.host.find("name-1").is_none());
    press(&mut app, "show-name");
    settle(&mut app);
    assert!(app.host.text("detail").unwrap().starts_with("Tea 134.txt"));
}

#[test]
fn seeded_directory_names_fit_the_count_and_utf8_limits_together() {
    let row = "茶".repeat(41) + "a";
    let names = vec![row; 8192];
    assert!(name_list(names.clone()).is_ok());
    assert!(name_list(vec!["a".into(); 8193]).is_err());
    let mut over = names;
    over[8191].push('a');
    assert!(name_list(over).is_err());
}

#[test]
fn hourly_seeded_paging_through_names_keeps_the_highlight_visible_across_scales() {
    use exact_windows::{Held, Input};
    let names: Vec<_> = (0..=PAGE).map(|i| format!("Tea {i:03}.txt")).collect();
    let (_root, mut app, _, wait) = selection::listing(&names);
    press(&mut app, "all-names");
    selection::settle(&mut app, &wait);
    for dpi in [96, 120, 144, 192] {
        for (height, step) in [(480, 6), (720, 12)] {
            let size = (640 * dpi / 96, height * dpi / 96);
            app.dispatch(Input::Resize(size, dpi), |frame, _| Ok(frame))
                .unwrap();
            for (key, i) in [
                ("Home", 0),
                ("PageUp", 0),
                ("PageDown", step),
                ("PageDown", 2 * step),
                ("PageUp", step),
                ("End", PAGE),
                ("PageDown", PAGE),
                ("PageUp", PAGE - step),
            ] {
                selection::key(&mut app, key, Held::default());
                assert_eq!(
                    app.host.text("current-name").as_ref(),
                    Some(&names[i]),
                    "{key}"
                );
                let id = app.host.find(&format!("pick-{i}")).unwrap();
                let frame = app.host.presented().unwrap();
                let row = frame.controls.iter().find(|c| c.node == id).unwrap();
                assert_eq!(row.rect.h, 40, "{key} clipped {i}");
                assert_eq!(app.host.focus(), app.host.find("show-name"));
                assert_eq!(app.host.unanswered(), 0);
            }
        }
    }
    let ctrl = Held {
        control: true,
        ..Held::default()
    };
    selection::key(&mut app, "PageDown", ctrl);
    assert_eq!(
        app.host.text("current-name").as_ref(),
        Some(&names[PAGE - 12])
    );
    selection::key(&mut app, "Enter", Held::default());
    selection::settle(&mut app, &wait);
    assert!(app
        .host
        .text("detail")
        .unwrap()
        .starts_with(&names[PAGE - 12]));

    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Resize((1280, 980), 192), show).unwrap();
    selection::key(&mut app, "g", ctrl);
    selection::settle(&mut app, &wait);
    assert_eq!(
        app.host.text("current-name").as_ref(),
        Some(&names[PAGE - 12])
    );
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "Tea 01").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    assert_eq!(app.host.text("current-name").as_ref(), Some(&names[10]));
    for i in [17, 19] {
        selection::key(&mut app, "PageDown", Held::default());
        assert_eq!(app.host.text("current-name").as_ref(), Some(&names[i]));
        assert_eq!(app.host.unanswered(), 0);
    }
}
