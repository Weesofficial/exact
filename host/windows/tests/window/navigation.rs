use super::*;

#[test]
fn seeded_route_opens_at_its_url_and_uses_the_app_router() {
    let plan = contract::compile(include_str!(
        "../../../../apps/web-fixture/routes/links/app.contract"
    ))
    .unwrap();
    let program = exact_windows::Program::decode(&plan.encode(), "/items/a").unwrap();
    let mut display = Display::open(&program, (640, 480), 96, || {}).unwrap();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    assert_eq!(display.host.text("heading").as_deref(), Some("Item"));
    assert_eq!(display.host.url(), "/items/a");
    let id = display.host.find("about-link").unwrap();
    let controls = &display.host.presented().unwrap().controls;
    let about = controls
        .iter()
        .find(|c| c.node == id)
        .unwrap_or_else(|| panic!("missing {id} in {controls:?}"))
        .rect;
    let (x, y) = (about.x + 2, about.y + 2);
    for input in [Down(x, y), Up(x, y)] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert_eq!(display.host.text("heading").as_deref(), Some("About"));
    display
        .dispatch(
            Stroke(
                "ArrowLeft",
                Held {
                    alt: true,
                    ..Held::default()
                },
                false,
            ),
            |f, _| Ok(f),
        )
        .unwrap();
    assert_eq!(display.host.text("heading").as_deref(), Some("Item"));
    assert_eq!(display.host.url(), "/items/a");
}

#[test]
fn split_targets_follow_the_detail_across_scale_and_compact_resizes() {
    let plan = contract::compile(include_str!("../../../linux/tests/split.contract")).unwrap();
    let mut display = Display::with_calls(plan, (), (1334, 400), 192, || {}).unwrap();
    let show = |f, _| Ok(f);
    for event in [Expose, Down(160, 40), Up(160, 40)] {
        display.dispatch(event, show).unwrap();
    }
    assert_eq!(display.host.url(), "/item");
    for (width, scale, x) in [(667, 2, 320), (390, 1, 0), (820, 2, 320)] {
        display
            .dispatch(Resize((width * scale, 200 * scale), 96 * scale), show)
            .unwrap();
        let close = display.host.find("close").unwrap();
        let shown = display.host.presented().unwrap();
        let rect = shown
            .controls
            .iter()
            .find(|c| c.node == close)
            .unwrap()
            .rect;
        assert_eq!((rect.x, rect.w), (x, width as i32 - x));
    }
    for event in [Down(800, 40), Up(800, 40)] {
        display.dispatch(event, show).unwrap();
    }
    assert_eq!(display.host.url(), "/");
}

#[test]
fn seeded_input_from_another_window_cannot_change_the_tally() {
    let mut first = boot();
    let mut other = boot();
    first.dispatch(Expose, |f, _| Ok(f)).unwrap();
    other.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let at = first.host.presented().unwrap().controls[0].rect;
    let (x, y) = (at.x + 4, at.y + 4);
    let targets = first.targets();
    for input in [Down(x, y), Up(x, y)] {
        other.deliver(targets.capture(input), |f, _| Ok(f)).unwrap();
    }
    assert_eq!(other.host.text("total").as_deref(), Some("Total: 0"));
}

#[test]
fn seeded_two_sessions_share_the_app_and_keep_navigation_local() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let plan = contract::compile(include_str!(
        "../../../../apps/web-fixture/routes/links/app.contract"
    ))
    .unwrap();
    let program = exact_windows::Program::decode(&plan.encode(), "/").unwrap();
    let wakes = Arc::new(AtomicUsize::new(0));
    let observed = wakes.clone();
    let mut a = Display::open(&program, (640, 480), 96, || {}).unwrap();
    let mut b = Display::open(&program, (480, 300), 96, move || {
        observed.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();
    for window in [&mut a, &mut b] {
        window.dispatch(Expose, |f, _| Ok(f)).unwrap();
    }
    let app = program.app();
    assert_eq!(app.window_count(), 2);
    let first = a.host.snapshot().header.session;
    assert_ne!(first, b.host.snapshot().header.session);
    a.host.press(a.host.find("about-link").unwrap()).unwrap();
    a.dispatch(Tick, |f, _| Ok(f)).unwrap();
    assert_eq!(a.host.url(), "/about");
    assert_eq!(b.host.url(), "/");
    assert_eq!(wakes.load(Ordering::Relaxed), 0);
    app.set_app_scheme(first, 2);
    assert_eq!(wakes.load(Ordering::Relaxed), 1);
    drop(b);
    assert_eq!(app.window_count(), 1);
    app.set_app_scheme(first, 1);
    assert_eq!(wakes.load(Ordering::Relaxed), 1);
    a.dispatch(Stroke("BrowserBack", Held::default(), false), |f, _| Ok(f))
        .unwrap();
    assert_eq!(a.host.url(), "/");
    drop(a);
    assert_eq!(app.window_count(), 0);
}

#[test]
fn reading_list_bookmark_follows_the_article_until_the_session_ends() {
    let bytes = contract::compile(include_str!("../reading-list.contract"))
        .unwrap()
        .encode();
    let start = || {
        let program = exact_windows::Program::decode(&bytes, "/read/navigation").unwrap();
        let mut display = Display::open(&program, (640, 480), 96, || {}).unwrap();
        display.dispatch(Expose, |f, _| Ok(f)).unwrap();
        display
    };
    fn click(display: &mut Display, name: &str) {
        let node = display
            .host
            .find(name)
            .unwrap_or_else(|| panic!("no {name}"));
        let control = display
            .host
            .presented()
            .unwrap()
            .controls
            .iter()
            .find(|c| c.node == node)
            .unwrap();
        let rect = control.rect;
        let (x, y) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
        assert!((0..640).contains(&x) && (0..480).contains(&y));
        for event in [Down(x, y), Up(x, y)] {
            display.dispatch(event, |f, _| Ok(f)).unwrap();
        }
    }
    let mut display = start();
    assert_eq!(
        display.host.text("heading").as_deref(),
        Some("Navigate by keyboard")
    );
    click(&mut display, "bookmark");
    click(&mut display, "home");
    assert_eq!(display.host.url(), "/");
    click(&mut display, "scale");
    assert_eq!(
        display.host.text("status").as_deref(),
        Some("No bookmark on this page")
    );
    click(&mut display, "home");
    click(&mut display, "navigation");
    assert_eq!(
        display.host.text("status").as_deref(),
        Some("Saved for this session")
    );
    drop(display);
    assert_eq!(
        start().host.text("status").as_deref(),
        Some("No bookmark on this page")
    );
}
