use super::*;

#[test]
fn seeded_static_fills_batch_partial_backgrounds_and_skip_unchanged_frames() {
    let plan = contract::compile(
        r##"component App:
  state count = 0
  state card = 0
  action bump:
    count = count + 1
  action tint:
    card = card + 1
  view:
    column(width="100%", height="100%", background-color="#f5f5f5"):
      column(width=200, height=120, border-radius=12, background-color=(card == 0 ? "#ffffff" : "#e8f5e9")):
        button(testId="bump", press=bump, width=100, height=32, appearance="none", background-color="#1262bb"):
          text(`Count ${count}`, color="#ffffff")
        button(testId="tint", press=tint, width=100, height=32, appearance="none", background-color="#008356"):
          text("Tint", color="#ffffff")
"##,
    )
    .unwrap();
    let provider = ();
    let host: Host<(), _> = Host::boot(plan, "/", (), provider, (400, 300)).unwrap();
    let bump = target(&host, "bump");
    let tint = target(&host, "tint");
    let frames = replies(
        host,
        [
            Action::Presented(1),
            Action::Press(bump),
            Action::Presented(2),
            Action::Press(tint),
            Action::Presented(3),
            Action::End,
        ],
    );
    assert_eq!(frames.len(), 3);
    let Some(Background::Fills(first)) = &frames[0].background else {
        panic!("expected retained fills for initial card frame");
    };
    assert_eq!(first.len(), 2);
    assert_eq!((first[0].radius, first[0].rgba), (0, 0xf5f5f5ff));
    assert_eq!((first[1].radius, first[1].rgba), (12, 0xffffffff));
    assert!(
        frames[1].background.is_none(),
        "unchanged fills must not be resent"
    );
    let Some(Background::Fills(third)) = &frames[2].background else {
        panic!("expected retained fills when card color changes");
    };
    assert_eq!(third.len(), 2);
    assert_eq!((third[1].radius, third[1].rgba), (12, 0xe8f5e9ff));

    // A full-viewport uniform fill collapses to one 4-byte pixel and deduplicates.
    let plain = contract::compile(
        r##"component Plain:
  state n = 0
  action inc:
    n = n + 1
  view:
    column(width="100%", height="100%", background-color="#f5f5f5"):
      button(testId="inc", press=inc, width=100, height=32, appearance="none", background-color="#1262bb"):
        text(`${n}`, color="#ffffff")
"##,
    )
    .unwrap();
    let provider = ();
    let host: Host<(), _> = Host::boot(plain, "/", (), provider, (400, 300)).unwrap();
    let inc = target(&host, "inc");
    let frames = replies(
        host,
        [Action::Presented(1), Action::Press(inc), Action::End],
    );
    assert_eq!(frames.len(), 2);
    assert!(
        matches!(&frames[0].background, Some(Background::Pixels(bytes)) if bytes.len() == 4),
        "uniform background must collapse to one word"
    );
    assert!(frames[1].background.is_none());

    // Tall page (> 16,384 px) uniform background stays one pixel without full-viewport replay.
    let tall = contract::compile(
        r##"component Tall:
  state n = 0
  action inc:
    n = n + 1
  view:
    column(width="100%", height=20000, background-color="#f5f5f5"):
      button(testId="inc", press=inc, width=100, height=32, appearance="none", background-color="#1262bb"):
        text(`${n}`, color="#ffffff")
"##,
    )
    .unwrap();
    let provider = ();
    let host: Host<(), _> = Host::boot(tall, "/", (), provider, (400, 300)).unwrap();
    let mut fills = Vec::new();
    let (staged, _, _) = project::<false>(
        &mut fills,
        &host.surface(),
        None,
        &Visits::default(),
        false,
        &HashMap::new(),
        Pictures::default(),
        #[cfg(feature = "world-trial")]
        &mut Receipt::default(),
    )
    .unwrap();
    assert!(fills.is_empty());
    assert_eq!(staged.frame.pixels, vec![0xfff5f5f5]);

    // 1,025 overlapping opaque full-viewport fills trim hidden fills before any replay.
    let full = Rect::new(0, 0, 100, 100);
    let mut many = vec![
        paint::Quad {
            rect: full,
            clip: full,
            radius: 0,
            glyph: None,
            rgba: 0x112233ff,
        };
        1025
    ];
    many.last_mut().unwrap().rgba = 0xabcdef_ff;
    let mut frame = crate::Frame {
        width: 100,
        height: 100,
        pixels: Vec::new(),
    };
    limit_fills(&mut frame, &mut many);
    assert!(many.is_empty());
    assert_eq!(frame.pixels, vec![0xffabcdef]);

    // Trimming also preserves fills after the last full-viewport opaque quad when <= 1024 remain.
    let mut over = vec![
        paint::Quad {
            rect: full,
            clip: full,
            radius: 0,
            glyph: None,
            rgba: 0x112233ff,
        };
        1025
    ];
    over.push(rounded(2, 0xe8f5e9ff));
    let mut frame = crate::Frame {
        width: 100,
        height: 100,
        pixels: Vec::new(),
    };
    limit_fills(&mut frame, &mut over);
    assert_eq!(over.len(), 2);
    assert!(frame.pixels.is_empty());

    // Failed presentation / recovery resets shown ground for both fills and pixels.
    let plan_px = contract::compile(
        r##"component Tiny:
  view:
    column(width=12, height=8, background-color="#112233")
"##,
    )
    .unwrap();
    let mut host_px: Host = Host::boot(plan_px, "/", (), (), (12, 8)).unwrap();
    host_px.frame().unwrap();
    let surface = host_px.surface();
    let mut shown: ShownGround = None;
    let quad_a = vec![
        paint::Quad {
            rect: Rect::new(0, 0, 12, 8),
            clip: Rect::new(0, 0, 12, 8),
            radius: 0,
            glyph: None,
            rgba: 0xf5f5f5ff,
        },
        rounded(2, 0x112233ff),
    ];
    let empty_frame = crate::Frame {
        width: 12,
        height: 8,
        pixels: Vec::new(),
    };
    let (bg1, next1) = next_ground(&shown, &empty_frame, &surface, quad_a.clone());
    assert!(matches!(bg1, Some(Background::Fills(_))));
    shown = next1;
    // Unchanged fills emit None and return next = None (no copy).
    let (bg2, next2) = next_ground(&shown, &empty_frame, &surface, quad_a.clone());
    assert!(bg2.is_none() && next2.is_none());
    // After failure/replacement resets `shown = None`, the same fills MUST be resent.
    shown = None;
    let (bg3, _) = next_ground(&shown, &empty_frame, &surface, quad_a);
    assert!(matches!(bg3, Some(Background::Fills(_))));

    // Same rule for pixel backgrounds even when backend's `presented` still equals `frame`.
    let px = &surface.presented.unwrap().frame;
    let (p1, pn1) = next_ground(&shown, px, &surface, Vec::new());
    assert!(matches!(p1, Some(Background::Pixels(b)) if b.len() == 4));
    shown = pn1;
    let (p2, _) = next_ground(&shown, px, &surface, Vec::new());
    assert!(p2.is_none());
    shown = None;
    let (p3, _) = next_ground(&shown, px, &surface, Vec::new());
    assert!(matches!(p3, Some(Background::Pixels(b)) if b.len() == 4));
}

#[cfg(feature = "signed-live")]
#[test]
fn seeded_failed_live_presentation_resends_recovered_background() {
    let run = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let host: Host = Host::boot(plan.clone(), "/", (), (), (400, 300)).unwrap();
        let flip = target(&host, "flip");
        let (input, events) = mpsc::channel();
        let (frames, mut sent) = unbounded();
        for action in [
            Action::Presented(1),
            Action::Press(flip),
            Action::Live(updates::live::Event::Failed(2)),
            Action::Presented(3),
            Action::End,
        ] {
            input.send(action).unwrap();
        }
        let mut recovered = false;
        let mut control = |host: &mut Host, event: updates::live::Event| {
            if matches!(event, updates::live::Event::Failed(2)) {
                // Restore background A (initial state) after failed presentation of B,
                // keeping host.presented at frame 1 (A) as drawing recovery does.
                let mut restored = Host::boot(plan.clone(), "/", (), (), (400, 300))?;
                if let Some(p) = host.presented().cloned() {
                    restored.present(p)?;
                }
                *host = restored;
                recovered = true;
                return Ok(updates::live::Step::None);
            }
            if matches!(event, updates::live::Event::Idle) && recovered {
                recovered = false;
                return Ok(updates::live::Step::Replace);
            }
            Ok(updates::live::Step::None)
        };
        drive::<false, _>(
            host,
            Interactions::default(),
            Default::default(),
            api::Images::default(),
            27.,
            Instant::now(),
            Channels {
                opening: None,
                open_web: Box::new(|_| {}),
                scale: 1,
                whole: false,
                drain_on_close: false,
                #[cfg(feature = "event-streams")]
                streams: String::new(),
                settings: None,
                seen: Default::default(),
                turns: None,
                entry: LaunchUrl::default(),
                #[cfg(feature = "commands")]
                commands: false,
                #[cfg(feature = "commands")]
                port: None,
                input,
                events,
                frames,
            },
            Some(&mut control),
        )
        .unwrap();
        let mut replies = Vec::new();
        while let Ok(frame) = sent.try_recv() {
            replies.push(frame.unwrap());
        }
        replies
    };

    // 1. Retained fill batch: A (frame 1) -> B (frame 2, Failed(2)) -> recover A (frame 3)
    // must resend A even though shown_fills before failure was A.
    let fills = run(r##"component App:
  state card = 0
  action flip:
    card = card == 0 ? 1 : 0
  view:
    column(width="100%", height="100%", background-color="#f5f5f5"):
      column(width=200, height=120, border-radius=12, background-color=(card == 0 ? "#ffffff" : "#e8f5e9")):
        button(testId="flip", press=flip, width=100, height=32, appearance="none", background-color="#1262bb"):
          text("Flip", color="#ffffff")
"##);
    assert!(fills.len() >= 3);
    assert!(matches!(&fills[0].background, Some(Background::Fills(q)) if q[1].rgba == 0xffffffff));
    assert!(matches!(&fills[1].background, Some(Background::Fills(q)) if q[1].rgba == 0xe8f5e9ff));
    assert!(
        matches!(&fills[2].background, Some(Background::Fills(q)) if q[1].rgba == 0xffffffff),
        "recovered frame after Failed presentation must resend background A"
    );

    // 2. Pixel background: A (frame 1) -> B (frame 2, Failed(2)) -> recover A (frame 3)
    // must resend A even though host.presented still matches A.
    let pixels = run(r##"component App:
  state tint = 0
  action flip:
    tint = tint == 0 ? 1 : 0
  view:
    column(width="100%", height="100%", background-color=(tint == 0 ? "#f5f5f5" : "#e8f5e9")):
      button(testId="flip", press=flip, width=100, height=32, appearance="none", background-color="#1262bb"):
        text("Flip", color="#ffffff")
"##);
    assert!(pixels.len() >= 3);
    assert!(
        matches!(&pixels[0].background, Some(Background::Pixels(b)) if b.as_slice() == 0xfff5f5f5_u32.to_ne_bytes())
    );
    assert!(
        matches!(&pixels[1].background, Some(Background::Pixels(b)) if b.as_slice() == 0xffe8f5e9_u32.to_ne_bytes())
    );
    assert!(
        matches!(&pixels[2].background, Some(Background::Pixels(b)) if b.as_slice() == 0xfff5f5f5_u32.to_ne_bytes()),
        "recovered pixel frame after Failed presentation must resend background A"
    );
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_hidden_window_and_opaque_ground_fills() {
    use glib::translate::{from_glib_none, ToGlibPtr};
    let find_clock_source = |clock: &gdk::FrameClock| -> Option<glib::Source> {
        let context = glib::MainContext::default();
        // SAFETY: GTK owns the clock and its sources on this thread.
        unsafe {
            from_glib_none(glib::ffi::g_main_context_find_source_by_user_data(
                context.to_glib_none().0,
                clock.as_ptr().cast(),
            ))
        }
    };
    // Hidden window: draw_input refuses to advance a pending clock source once unmapped,
    // while advancing it when mapped (and ignores blank startup paints before first content).
    let window = Window::new();
    window.present();
    composition::wait_for_editor_frame(&window);
    let clock = window.frame_clock().unwrap();
    // Blank paint before first content does not mark the clock; first content paint does.
    native::mark_paint(&clock, false);
    // SAFETY: reading test clock data written only on this GTK thread.
    assert!(unsafe { clock.data::<i64>("exact-last-paint") }.is_none());
    window.set_visible(false);
    while glib::MainContext::default().iteration(false) {}
    assert!(!window.is_mapped());
    // Queue a pending source on the hidden window's clock and verify draw_input leaves it alone.
    clock.request_phase(gdk::FrameClockPhase::PAINT);
    if let Some(source) = find_clock_source(&clock) {
        let now = glib::monotonic_time();
        // SAFETY: test owns this source reference on the default GTK main context.
        unsafe { glib::ffi::g_source_set_ready_time(source.to_glib_none().0, now + 10_000) };
        let before = source.ready_time();
        native::draw_input(window.upcast_ref());
        assert_eq!(
            source.ready_time(),
            before,
            "hidden window must not advance its frame clock"
        );
    }
    // Remap and confirm an unthrottled first-content advance works, then mark_paint throttles.
    window.set_visible(true);
    composition::wait_for_editor_frame(&window);
    assert!(window.is_mapped());
    clock.request_phase(gdk::FrameClockPhase::PAINT);
    if let Some(source) = find_clock_source(&clock) {
        let now = glib::monotonic_time();
        // SAFETY: test owns this source reference on the default GTK main context.
        unsafe { glib::ffi::g_source_set_ready_time(source.to_glib_none().0, now + 10_000) };
        native::draw_input(window.upcast_ref());
        assert_eq!(
            source.ready_time(),
            0,
            "first content after blank startup paints must advance immediately"
        );
    }
    native::mark_paint(&clock, true);
    assert!(unsafe { clock.data::<i64>("exact-last-paint") }.is_some());
    window.close();

    // Opaque full-viewport first quad skips the redundant white underlay node.
    let ground: Ground = glib::Object::new();
    let full = Rect::new(0, 0, 12, 8);
    let bg = paint::Quad {
        rect: full,
        clip: full,
        radius: 0,
        glyph: None,
        rgba: 0xf5f5f5ff,
    };
    let card = rounded(2, 0xe8f5e9ff);
    let node = ground.fills(&[bg, card], (12, 8));
    let container = node.downcast::<gsk::ContainerNode>().unwrap();
    assert_eq!(container.n_children(), 2);
    let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, 12, 8).unwrap();
    container.draw(&cairo::Context::new(&image).unwrap());
    let mut expected = crate::Frame::new(12, 8, paint::GROUND);
    bg.rasterize(&mut expected);
    card.rasterize(&mut expected);
    let pixels = image.data().unwrap();
    for (i, pixel) in pixels.chunks_exact(4).enumerate() {
        assert_eq!(
            u32::from_ne_bytes(pixel.try_into().unwrap()),
            expected.pixel(i as i32 % 12, i as i32 / 12).unwrap(),
            "pixel {i}",
        );
    }

    // At a fractional scale two fills that meet would leave a seam. The window
    // then draws one bitmap, and returns to separate fills at a whole scale.
    let window = Window::new();
    let ground: Ground = glib::Object::new();
    window.set_child(Some(&ground));
    window.present();
    composition::wait_for_editor_frame(&window);
    assert!(ground.whole(), "Xvfb presents at a whole scale");
    let fills: ground::Fills = vec![bg, card].into();
    let apart = ground.fills(&fills, (12, 8));
    assert!(apart.is::<gsk::ContainerNode>());
    ground
        .imp()
        .node
        .replace(Some(Ground::together(&fills, (12, 8))));
    ground.imp().fills.replace(Some((fills, (12, 8))));
    let bitmap = |ground: &Ground| {
        let node = ground.imp().node.borrow().clone().unwrap();
        node.is::<gsk::TextureNode>()
    };
    assert!(bitmap(&ground));
    ground.imp().whole.set(false);
    ground.queue_draw();
    composition::wait_for_editor_frame(&window);
    assert!(!bitmap(&ground), "a scale change builds the fills again");

    // A closed window's adjustments must not keep its reporting callback alive.
    let port = gtk4::ScrolledWindow::new();
    port.set_child(Some(&Fixed::new()));
    let alive = Rc::new(());
    let held = alive.clone();
    drop(scroll::watch_size(&port, move |_, _| {
        let _ = &held;
    }));
    assert_eq!(Rc::strong_count(&alive), 2);
    drop(port);
    assert_eq!(Rc::strong_count(&alive), 1);
    window.close();
}
