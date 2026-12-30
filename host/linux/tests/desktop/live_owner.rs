use super::super::tests::{
    app,
    handoff::{package, package_in, publish, SLOTS, SOURCE},
};
use super::*;

fn press(host: &mut Host, name: &str, request: Option<Request>) {
    host.frame().unwrap();
    host.press(host.find(name).unwrap()).unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    assert!(host.delivery.take() == request);
}

#[test]
fn seeded_live_gtk_keeps_state_on_handoff_and_reconciles_edits_on_recovery() {
    let (f, install) = app(api::Provider::Live, package(SOURCE, SLOTS).unwrap());
    let session = install.launch().unwrap();
    let content = install.load(&session).unwrap();
    let (mut owner, mut host) = Owner::start(
        install,
        session,
        content,
        (540, 480),
        &Default::default(),
        Box::new(crate::font::Measurer),
    )
    .unwrap();
    let start = Instant::now();
    let second = package(&SOURCE.replace("Morning", "Evening"), SLOTS).unwrap();
    publish(&f, &owner.install, 1, &second);
    owner.painted(1, start).unwrap();
    owner.healthy(1, start + Duration::from_secs(30)).unwrap();
    press(&mut host, "more", None);
    press(&mut host, "check", Some(Request::Check));
    owner.check(&mut host).unwrap();
    press(&mut host, "apply", Some(Request::Activate));
    assert!(owner.adopt(&mut host).unwrap());
    host.frame().unwrap();
    assert_eq!(host.text("period").as_deref(), Some("Evening"));
    assert_eq!(host.text("release").as_deref(), Some("Content 1"));
    assert_eq!(host.text("value").as_deref(), Some("Count 1"));
    owner.painted(2, start).unwrap();
    owner.healthy(1, start + Duration::from_secs(31)).unwrap();
    press(&mut host, "more", None);
    assert!(owner
        .recover(&mut host, start + Duration::from_secs(2))
        .unwrap());
    host.frame().unwrap();
    assert_eq!(host.text("period").as_deref(), Some("Morning"));
    assert_eq!(host.text("release").as_deref(), Some("Content 0"));
    assert_eq!(host.text("value").as_deref(), Some("Count 2"));
}

#[test]
fn seeded_live_gtk_keeps_the_mode_and_scheme_of_the_window_on_handoff() {
    // `edit` changes the names of the axis and of its values in the design and in the source.
    let release = |label: &str, edit: fn(&str) -> String| {
        let dir = tempfile::tempdir().unwrap();
        let design = "forma modes

axes
  tone = plain | warm

theme
  ink = light-dark(#111111, #eeeeee)
    when tone=warm: light-dark(#442200, #ffddaa)
";
        fs::write(dir.path().join("app.forma"), edit(design)).unwrap();
        let source = SOURCE
            .replace(
                "  action check:",
                r#"  action evening:
    setMode("tone", "warm")
    setScheme("dark")
  action check:"#,
            )
            .replace("    column:", "    column color=\"ink\":")
            .replace(
                "      button \"Check\"",
                r#"      column -exact-mode="tone=plain" color="ink":
        text "Plain" testId="swatch"
      button "Evening" press=evening testId="evening"
      button "Check""#,
            )
            .replace("Morning", label);
        package_in(dir.path(), &edit(&source), SLOTS).unwrap()
    };
    let first = release("Morning", str::to_owned);
    let (f, install) = app(api::Provider::Live, first);
    let session = install.launch().unwrap();
    let content = install.load(&session).unwrap();
    let (mut owner, mut host) = Owner::start(
        install,
        session,
        content,
        (540, 480),
        &Default::default(),
        Box::new(crate::font::Measurer),
    )
    .unwrap();
    let ink = |host: &Host, id| {
        let node = host.find(id).unwrap();
        let (row, _) = host
            .snapshot()
            .row::<exact_scene::TextColour>(node)
            .unwrap();
        [row.light, row.dark]
    };
    let (plain, warm) = ([0x111111ff, 0xeeeeeeff], [0x442200ff, 0xffddaaff]);
    let shows = |host: &Host, label: &str, title: [u32; 2]| {
        assert_eq!(host.text("period").as_deref(), Some(label));
        assert_eq!(ink(host, "period"), title, "{label}");
        assert_eq!(ink(host, "swatch"), plain, "{label}");
    };
    host.frame().unwrap();
    shows(&host, "Morning", plain);
    press(&mut host, "evening", None);
    shows(&host, "Morning", warm);
    let start = Instant::now();
    // The new release declares another axis first, so the same mode has other bits.
    fn sized(text: &str) -> String {
        text.replace("  tone =", "  size = small | large\n  tone =")
    }
    let next = release("Evening", sized);
    publish(&f, &owner.install, 1, &next);
    owner.painted(1, start).unwrap();
    owner.healthy(1, start + Duration::from_secs(30)).unwrap();
    owner.check(&mut host).unwrap();
    press(&mut host, "apply", Some(Request::Activate));
    assert!(owner.adopt(&mut host).unwrap());
    host.frame().unwrap();
    shows(&host, "Evening", warm);
    assert_eq!(host.engine.app_scheme(), 2);

    // A release without the axis or without its value shows the default, also where another name
    // has the same bits.
    let without_axis = release("Night", |text| sized(text).replace("tone", "hue"));
    let without_value = release("Night", |text| sized(text).replace("warm", "cool"));
    for bytes in [without_axis, without_value] {
        let content = owner.install.mounted(&bytes, ActiveRelease::Embedded);
        let mut next = prepare(&host, content.unwrap().plan, &owner.facts, &mut None).unwrap();
        next.frame().unwrap();
        shows(&next, "Night", plain);
        assert_eq!(next.engine.app_scheme(), 2);
    }

    owner.painted(2, start).unwrap();
    assert!(owner.recover(&mut host, start).unwrap());
    host.frame().unwrap();
    shows(&host, "Morning", warm);
}

#[test]
#[cfg(feature = "signed-network")]
fn seeded_live_gtk_shows_a_refusal_in_the_open_window_and_after_a_rollback() {
    let source = SOURCE
        .replace("seq: number,", "seq: number, refusedReason: string, refusedSeq: number,")
        .replace(
            "      button \"Check\"",
            "      text `Refused ${status.refusedSeq} ${status.refusedReason}` testId=\"refused\"\n      button \"Check\"",
        );
    let (f, mut install) = app(api::Provider::Live, package(&source, SLOTS).unwrap());
    let closed = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    install.origin = format!("http://{}/update.json", closed.local_addr().unwrap());
    install.online = true;
    drop(closed);
    let session = install.launch().unwrap();
    let content = install.load(&session).unwrap();
    let (mut owner, mut host) = Owner::start(
        install,
        session,
        content,
        (540, 480),
        &Default::default(),
        Box::new(crate::font::Measurer),
    )
    .unwrap();
    let shows = |host: &mut Host, expected: &str| {
        host.frame().unwrap();
        assert_eq!(
            host.text("refused").as_deref().map(str::trim_end),
            Some(expected)
        );
    };
    shows(&mut host, "Refused 0");

    let (tx, rx) = mpsc::channel();
    let mut boundary = Boundary {
        notify: Some(tx),
        ..Default::default()
    };
    let start = Instant::now();
    let step = boundary.turn(&mut owner, &mut host, Event::Idle).unwrap();
    assert_eq!(step, Step::Start);
    let painted = Event::Painted(step, 1, start);
    boundary.turn(&mut owner, &mut host, painted).unwrap();
    let Ok(Action::Live(checked)) = rx.recv_timeout(Duration::from_secs(20)) else {
        panic!("the check did not end");
    };
    boundary.turn(&mut owner, &mut host, checked).unwrap();
    boundary.turn(&mut owner, &mut host, Event::Idle).unwrap();
    // The window has not been open for long enough to take an update.
    assert!(!owner.stable);
    shows(&mut host, "Refused 0 network");

    let next = package(&source.replace("Morning", "Evening"), SLOTS).unwrap();
    publish(&f, &owner.install, 7, &next);
    // A check that ends after the selection leaves its refusal in the store.
    let later = Failure::new(Network, 8, "");
    later.record(owner.session.store());
    owner.healthy(1, start + Duration::from_secs(30)).unwrap();
    owner.check(&mut host).unwrap();
    press(&mut host, "apply", Some(Request::Activate));
    assert!(owner.adopt(&mut host).unwrap());
    assert_eq!(host.text("period").as_deref(), Some("Evening"));
    shows(&mut host, "Refused 8 network");
    owner.painted(2, start).unwrap();
    assert!(owner.recover(&mut host, start).unwrap());
    assert_eq!(host.text("period").as_deref(), Some("Morning"));
    shows(&mut host, "Refused 7 boot");
}

const TEXT: &str = "Morning";

/// A release whose text at 20 px has a list of families. Only the first has a file.
fn lettered(families: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("assets/fonts")).unwrap();
    let font = include_bytes!("../../../../layout/corpus/data/flow-square.ttf");
    fs::write(dir.path().join("assets/fonts/Square.ttf"), font).unwrap();
    let source = SOURCE.replace(
        "testId=\"period\"",
        &format!("testId=\"period\" align-self=\"start\" font-size=20 font-family=\"{families}\""),
    );
    let font = match families.contains("Square") {
        true => "font \"Square\" = \"assets/fonts/Square.ttf\"\n",
        false => "",
    };
    package_in(dir.path(), &format!("{font}{source}"), SLOTS).unwrap()
}

/// The worker measures its text on a thread of its own, as in `run_live`. This thread has the font
/// map that GTK would draw with.
#[test]
fn seeded_live_gtk_text_has_the_fonts_of_the_release_that_it_shows() {
    use crate::desktop::wait_tests::wait;
    use futures_util::StreamExt;
    use gtk4::pango::{self, prelude::FontMapExt};
    let context = pangocairo::FontMap::default().create_context();
    let styled = |family: &str| {
        let layout = pango::Layout::new(&context);
        let mut font = pango::FontDescription::new();
        font.set_family(family);
        font.set_absolute_size(20. * f64::from(pango::SCALE));
        layout.set_font_description(Some(&font));
        layout.set_text(TEXT);
        layout
    };
    let drawn = |layout: &pango::Layout| layout.pixel_size().0;
    let serif = drawn(&styled("serif"));
    // Every character of the declared font is as wide as the font is large.
    let square = 20 * TEXT.len() as i32;
    let theme = drawn(&styled("no such family"));
    assert!(serif != square && serif != theme);

    let (window, mut frames) = unbounded::<Result<Frame, String>>();
    let worker = thread::spawn(move || {
        let (f, install) = app(api::Provider::Live, lettered("Square, monospace"));
        let installed = install.config.embedded_dir.join("assets/fonts");
        fs::create_dir_all(&installed).unwrap();
        let font = include_bytes!("../../../../layout/corpus/data/flow-square.ttf");
        fs::write(installed.join("Square.ttf"), font).unwrap();
        let session = install.launch().unwrap();
        let content = install.load(&session).unwrap();
        let mut fonts = fonts::Live::new(&install.config.embedded_dir, Some(window.clone()));
        fonts.show(&content.plan).unwrap();
        let font = text::Font {
            row: 0.,
            edges: 0.,
            slider: 0.,
            round: true,
            theme: None,
        };
        let measure = Box::new(font.measurer());
        let (mut owner, mut host) = Owner::start(
            install,
            session,
            content,
            (540, 480),
            &Default::default(),
            measure,
        )
        .unwrap();
        owner.fonts = fonts;
        let start = Instant::now();
        let shown = |host: &Host| {
            let id = host.find("period").unwrap();
            let width = host.snapshot().item(id).unwrap().node.width;
            let _ = window.unbounded_send(Ok(Frame {
                title: Some(width.to_string()),
                ..Default::default()
            }));
        };
        shown(&host);
        for (id, families) in [(1, "serif, Square"), (2, "serif")] {
            owner.painted(id, start).unwrap();
            owner.healthy(id, start + Duration::from_secs(30)).unwrap();
            publish(&f, &owner.install, id, &lettered(families));
            owner.check(&mut host).unwrap();
            assert!(owner.offer.is_some());
            shown(&host);
            press(&mut host, "apply", Some(Request::Activate));
            assert!(owner.adopt(&mut host).unwrap());
            shown(&host);
        }
        owner.painted(3, start).unwrap();
        // GTK could not draw the release.
        let refused = start + Duration::from_secs(2);
        assert!(owner.recover(&mut host, refused).unwrap());
        shown(&host);
        f
    });
    // The list of the text has this name in the first two releases. The last one has no list.
    let list = styled(&crate::shaped::stack(9).unwrap());
    let [first, second, last] = [(square, square), (serif, serif), (serif, theme)];
    let mut seen = Vec::new();
    while let Some(frame) = wait(frames.next()).expect("the worker neither sent nor ended") {
        let frame = frame.unwrap();
        if let Some(change) = frame.fonts {
            change.run();
        } else if let Some(width) = frame.title {
            let width = width.parse::<f32>().unwrap().floor() as i32;
            seen.push((width, drawn(&list)));
        }
    }
    // The fixture has the font file, which this thread still draws with.
    let _f = worker.join().unwrap();
    // Each offer changes nothing. After the last release, the one before it is back.
    assert_eq!(seen, [first, first, second, second, last, second]);
}

#[test]
fn seeded_live_gtk_runs_the_actions_that_shared_components_take() {
    let source = SOURCE
        .replace(
            "  action check:",
            r#"  action add(by: number):
    count = count + by
  action choose(mode: string):
    setScheme(mode)
  action check:"#,
        )
        .replace(
            "      button \"Check\"",
            r#"      Step(by=1, press=add)
      Step(by=10, press=add)
      Step(by=100, press=add)
      Mode(name="light", press=choose)
      Mode(name="dark", press=choose)
      Mode(name="system", press=choose)
      button "Check""#,
        )
        + r#"
component Step(by: number, press: action):
  view:
    button press=press(by) testId=`add-${by}`:
      text `Add ${by}`
component Mode(name: string, press: action):
  view:
    button press=press(name) testId=name:
      text name
"#;
    let plan = contract::compile(&source).unwrap();
    assert_eq!(plan.component_use_actions.len(), 6);
    let other = source.replace("setScheme(mode)", "setScheme()");
    let refusal = package(&other, SLOTS).unwrap_err();
    assert!(refusal.contains("Use only deliveryCheck()"), "{refusal}");
    let (f, install) = app(api::Provider::Live, package(&source, SLOTS).unwrap());
    let session = install.launch().unwrap();
    let content = install.load(&session).unwrap();
    let (mut owner, mut host) = Owner::start(
        install,
        session,
        content,
        (540, 480),
        &Default::default(),
        Box::new(crate::font::Measurer),
    )
    .unwrap();
    let schemes = ["light", "dark", "system"].map(|name| {
        press(&mut host, name, None);
        host.engine.app_scheme()
    });
    assert_eq!(schemes, [1, 2, 0]);
    let start = Instant::now();
    let next = package(&source.replace("Morning", "Evening"), SLOTS).unwrap();
    publish(&f, &owner.install, 1, &next);
    owner.painted(1, start).unwrap();
    owner.healthy(1, start + Duration::from_secs(30)).unwrap();
    owner.check(&mut host).unwrap();
    for name in ["add-1", "add-10", "add-100"] {
        press(&mut host, name, None);
    }
    press(&mut host, "apply", Some(Request::Activate));
    assert!(owner.adopt(&mut host).unwrap());
    press(&mut host, "add-10", None);
    assert_eq!(host.text("period").as_deref(), Some("Evening"));
    assert_eq!(host.text("value").as_deref(), Some("Count 121"));
}

#[test]
fn seeded_live_gtk_keeps_the_offer_bound_to_the_release_that_was_shown() {
    let (f, install) = app(api::Provider::Live, package(SOURCE, SLOTS).unwrap());
    let session = install.launch().unwrap();
    let content = install.load(&session).unwrap();
    let (mut owner, mut host) = Owner::start(
        install,
        session,
        content,
        (540, 480),
        &Default::default(),
        Box::new(crate::font::Measurer),
    )
    .unwrap();
    let old = host.engine.session();
    let start = Instant::now();
    owner.painted(1, start).unwrap();
    let next = package(&SOURCE.replace("Morning", "Day"), SLOTS).unwrap();
    let seen = publish(&f, &owner.install, 1, &next);
    owner.check(&mut host).unwrap();
    assert!(owner.offer.is_none());
    owner.healthy(1, start + Duration::from_secs(30)).unwrap();
    owner.check(&mut host).unwrap();
    assert_eq!(owner.offer, Some(seen));
    let other = package(&SOURCE.replace("Morning", "Next"), SLOTS).unwrap();
    publish(&f, &owner.install, 2, &other);
    owner.check(&mut host).unwrap();
    assert_eq!(owner.offer, Some(seen));
    host.frame().unwrap();
    assert!(!owner.adopt(&mut host).unwrap());
    host.frame().unwrap();
    assert_eq!(host.engine.session(), old);
    assert!(!owner.facts.staged);
    assert_eq!(host.text("period").as_deref(), Some("Morning"));
    let new_meaning = package(SOURCE, &[("count", "different.meaning")]).unwrap();
    let cold = publish(&f, &owner.install, 3, &new_meaning);
    owner.check(&mut host).unwrap();
    assert!(owner.offer.is_none());
    assert_eq!(
        owner.install.launch().unwrap().active_release(),
        ActiveRelease::Staged(cold)
    );
    press(&mut host, "more", None);
    assert_eq!(host.text("value").as_deref(), Some("Count 1"));
}

#[test]
fn seeded_live_gtk_second_swap_keeps_the_first_signed_release_for_recovery() {
    let (f, install) = app(api::Provider::Live, package(SOURCE, SLOTS).unwrap());
    let session = install.launch().unwrap();
    let content = install.load(&session).unwrap();
    let (mut owner, mut host) = Owner::start(
        install,
        session,
        content,
        (540, 480),
        &Default::default(),
        Box::new(crate::font::Measurer),
    )
    .unwrap();
    let start = Instant::now();
    for (id, label) in [(1, "Day"), (2, "Evening")] {
        host.frame().unwrap();
        owner.painted(id, start).unwrap();
        owner.healthy(id, start + Duration::from_secs(30)).unwrap();
        let next = package(&SOURCE.replace("Morning", label), SLOTS).unwrap();
        publish(&f, &owner.install, id, &next);
        owner.check(&mut host).unwrap();
        assert!(owner.offer.is_some(), "missing offer {id}");
        press(&mut host, "more", None);
        press(&mut host, "apply", Some(Request::Activate));
        assert!(host.ready_for_update(), "busy {id}");
        assert!(owner.adopt(&mut host).unwrap());
        assert_eq!(owner.facts.seq, id);
    }
    assert!(owner.recover(&mut host, start).unwrap());
    host.frame().unwrap();
    assert_eq!(host.text("period").as_deref(), Some("Day"));
    assert_eq!(host.text("release").as_deref(), Some("Content 1"));
    assert_eq!(host.text("value").as_deref(), Some("Count 2"));
}

#[test]
#[cfg(feature = "origin")]
fn an_app_with_signed_updates_opens_in_the_second_language() {
    use crate::desktop::language::tests::{abroad, TABLES};
    let name = "updates::live::tests::an_app_with_signed_updates_opens_in_the_second_language";
    abroad(name, || {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("strings")).unwrap();
        for (name, text) in TABLES {
            std::fs::write(root.path().join(name), text).unwrap();
        }
        let source = SOURCE.replace("\"Morning\"", "t(\"greeting\", name=\"Exact\")");
        let packaged = package_in(root.path(), &source, SLOTS).unwrap();
        let (f, install) = app(api::Provider::Live, packaged);
        let session = install.launch().unwrap();
        let content = install.load(&session).unwrap();
        let measurer = Box::new(crate::font::Measurer);
        let (mut owner, mut host) = Owner::start(
            install,
            session,
            content,
            (540, 480),
            &Default::default(),
            measurer,
        )
        .unwrap();
        host.frame().unwrap();
        assert_eq!(host.text("period").as_deref(), Some("Hallo, Exact"));

        // A new version opens beside the running one and takes over its languages.
        let source = source.replace("name=\"Exact\"", "name=\"Update\"");
        let packaged = package_in(root.path(), &source, SLOTS).unwrap();
        publish(&f, &owner.install, 1, &packaged);
        let start = Instant::now();
        owner.painted(1, start).unwrap();
        owner.healthy(1, start + Duration::from_secs(30)).unwrap();
        owner.check(&mut host).unwrap();
        press(&mut host, "apply", Some(Request::Activate));
        assert!(owner.adopt(&mut host).unwrap());
        host.frame().unwrap();
        assert_eq!(host.text("period").as_deref(), Some("Hallo, Update"));
    });
}

fn turned() -> String {
    SOURCE
        .replace(
            "component App:\n",
            "type Turn = { orientationType: string, orientationAngle: number }\ncomponent App:\n  resource at = exactViewport() as shape Turn\n",
        )
        .replace("\"Morning\"", "`${at.orientationType} ${at.orientationAngle}`")
}

#[test]
fn a_live_window_knows_the_turn_of_its_display_when_it_opens() {
    let (_f, install) = app(api::Provider::Live, package(&turned(), SLOTS).unwrap());
    let session = install.launch().unwrap();
    let content = install.load(&session).unwrap();
    let seen = appearance::Seen {
        turn: exact_plan::orientation::display(2, true),
        ..Default::default()
    };
    let measure = Box::new(crate::font::Measurer);
    let (_owner, mut host) =
        Owner::start(install, session, content, (540, 480), &seen, measure).unwrap();
    host.frame().unwrap();
    let shown = host.text("period");
    assert_eq!(shown.as_deref(), Some("landscape-secondary 180"));
}

/// The first release does not read the turn of the display, and its update does.
#[cfg(all(feature = "context-menus", feature = "orientation", feature = "origin"))]
#[test]
#[ignore = "requires an X11 display"]
fn an_update_that_reads_the_turn_shows_it_in_its_first_frame() {
    use crate::desktop::{layers::tests, origin::tests as pages, worker, LaunchUrl};
    fn update(door: turn::Door) {
        let (f, install) = app(api::Provider::Live, package(SOURCE, SLOTS).unwrap());
        let session = install.launch().unwrap();
        let content = install.load(&session).unwrap();
        let seen = appearance::Seen::default();
        let measure = Box::new(crate::font::Measurer);
        let (mut owner, mut host) =
            Owner::start(install, session, content, (540, 480), &seen, measure).unwrap();
        owner.turns = Some(door);
        let start = Instant::now();
        let turned = package(&turned(), SLOTS).unwrap();
        publish(&f, &owner.install, 1, &turned);
        owner.painted(1, start).unwrap();
        owner.healthy(1, start + Duration::from_secs(30)).unwrap();
        owner.check(&mut host).unwrap();
        assert!(owner.turns.is_some(), "nothing reads the turn yet");

        let (channels, mut frames) = pages::channels(
            LaunchUrl::default(),
            #[cfg(feature = "commands")]
            false,
        );
        let input = channels.input.clone();
        let window = std::thread::spawn(move || {
            // The first frame of the update no longer says `Morning`.
            let shown = loop {
                let frame = pages::page(&mut frames);
                input.send(Action::Presented(frame.receipt.id)).unwrap();
                let texts: Vec<_> = frame.controls.iter().map(|c| c.name.clone()).collect();
                if texts.iter().all(|text| text != "Morning") {
                    break texts;
                }
            };
            input.send(Action::End).unwrap();
            shown
        });
        let mut updated = false;
        let mut control = |host: &mut Host, event: Event| {
            if updated || !matches!(event, Event::Idle) || !host.ready_for_update() {
                return Ok(Step::None);
            }
            updated = true;
            assert!(owner.adopt(host)?);
            Ok(Step::Replace)
        };
        worker::drive::<false, _>(
            host,
            Default::default(),
            Default::default(),
            api::Images::default(),
            27.,
            Instant::now(),
            channels,
            Some(&mut control),
        )
        .unwrap();
        let shown = window.join().unwrap();
        let turn = |text: &String| text == "landscape-primary 0";
        assert!(shown.iter().any(turn), "{shown:?}");
    }
    let name = "updates::live::tests::an_update_that_reads_the_turn_shows_it_in_its_first_frame";
    let plain = "component App:\n  view:\n    column:\n      text \"Plain\"\n";
    tests::in_window(name, contract::compile(plain).unwrap(), async {
        let hand = tests::Hand::opened("Plain").await;
        let door = turn::Door::new(&hand.0, &mpsc::channel().0);
        let worker = std::thread::spawn(move || update(door));
        while !worker.is_finished() {
            glib::timeout_future(Duration::from_millis(20)).await;
        }
        worker.join().unwrap();
        hand.0.close();
    });
}

/// The first page and the page of an update both write times with the clock that the person chose.
#[cfg(feature = "origin")]
#[test]
fn a_live_window_opens_and_updates_with_the_chosen_clock() {
    use crate::desktop::language::{tests, Hours};
    let person = |test: &mut std::process::Command| {
        test.env("LANG", "en_US.UTF-8").env_remove("LANGUAGE");
    };
    let name = "updates::live::tests::a_live_window_opens_and_updates_with_the_chosen_clock";
    tests::alone(name, person, || {
        let release = |label: &str| {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("strings")).unwrap();
            for (name, text) in tests::TABLES {
                fs::write(dir.path().join(name), text).unwrap();
            }
            let time = "formatTime(54000000, 0, \"short\")";
            let source = SOURCE
                .replace(
                    "  state count = 0\n",
                    &format!("  state count = 0\n  state opened = {time}\n"),
                )
                .replace(
                    "      button \"Check\"",
                    &format!(
                        "      text opened testId=\"opened\"\n      text {time} testId=\"time\"\n      button \"Check\""
                    ),
                )
                .replace("Morning", label);
            let slots = [SLOTS, &[("opened", "board.opened.v1")]].concat();
            package_in(dir.path(), &source, &slots).unwrap()
        };
        let (f, install) = app(api::Provider::Live, release("Morning"));
        let session = install.launch().unwrap();
        let content = install.load(&session).unwrap();
        let measure = Box::new(crate::font::Measurer);
        let mut seen = appearance::Seen::default();
        seen.system.hours = Some(Hours::TwentyFour);
        let (mut owner, mut host) =
            Owner::start(install, session, content, (540, 480), &seen, measure).unwrap();
        host.frame().unwrap();
        assert_eq!(host.text("opened").as_deref(), Some("15:00"));
        let start = Instant::now();
        publish(&f, &owner.install, 1, &release("Evening"));
        owner.painted(1, start).unwrap();
        owner.healthy(1, start + Duration::from_secs(30)).unwrap();
        owner.check(&mut host).unwrap();
        press(&mut host, "apply", Some(Request::Activate));
        assert!(owner.adopt(&mut host).unwrap());
        host.frame().unwrap();
        assert_eq!(host.text("period").as_deref(), Some("Evening"));
        assert_eq!(host.text("time").as_deref(), Some("15:00"));
    });
}
