//! The stage against what is presented above a sheet, Back's own rules,
//! a driver's contacts, and what a kept drawing keeps.
use super::*;

/// A page with a header (so the shell has a top bar), a sheet holding a
/// field and opening two full-screen routes, a route whose Back control is
/// disabled and one whose Back handler keeps it.
const APP: &str = r##"routes nav
  home "/"
    info "/info"
      cover "/info/cover"
      glass "/info/glass"
    detail "/detail"
    locked "/locked"
    kept "/kept"
component App
  state pressed = 0
  action open(url: string)
    nav = push(nav, url)
  action back
    nav = back(nav)
  action stay
    pressed = pressed + 1
  action press
    pressed = pressed + 1
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` testId="route-home" position="absolute" inset=0 background-color="#ffffff"
            header
              text "Home" role="heading"
            text "The page under the sheet" testId="home-body"
            button press=open("/info") testId="open-info" height=40
              text "About"
            button press=open("/detail") testId="open-detail" height=40
              text "Detail"
            button press=open("/locked") testId="open-locked" height=40
              text "Locked"
            button press=open("/kept") testId="open-kept" height=40
              text "Kept"
        if e.name == "info"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationDetent="medium large" testId="route-info" position="absolute" inset=0
            text "About" testId="info-body"
            input type="text" value="Kept text" testId="info-field" height=40
            button press=open("/info/cover") testId="open-cover" height=40
              text "Cover"
            button press=open("/info/glass") testId="open-glass" height=40
              text "Glass"
        if e.name == "cover"
          column navigationKey=`${e.id}` navigationPresentation="fullscreen" testId="route-cover" position="absolute" inset=0
            button press=press testId="cover-press" position="absolute" left=0 right=0 top=380 height=200
              text "Over the sheet"
        if e.name == "glass"
          column navigationKey=`${e.id}` navigationPresentation="fullscreen" background-color="#00000040" testId="route-glass" position="absolute" inset=0
            button press=press testId="glass-press" position="absolute" left=0 right=0 top=380 height=200
              text "Over the sheet, translucent"
        if e.name == "detail"
          column navigationKey=`${e.id}` testId="route-detail" position="absolute" inset=0 background-color="#ffffff"
            header
              text "Detail" role="heading"
            text "Pushed" testId="detail-body"
        if e.name == "locked"
          column navigationKey=`${e.id}` testId="route-locked" position="absolute" inset=0 background-color="#ffffff"
            button id="back" disabled=true press=back testId="locked-back"
              text "Back"
            text "Locked" testId="locked-body"
        if e.name == "kept"
          column navigationKey=`${e.id}` testId="route-kept" position="absolute" inset=0 background-color="#ffffff"
            button id="back" press=stay testId="kept-back"
              text "Back"
            text "Kept" testId="kept-body"
      text `${pressed}` testId="pressed" display="none"
"##;

fn pressed(p: &Presenter<()>) -> String {
    let node = p.host().kernel().node(id(p, "pressed")).unwrap();
    node.text_runs().iter().map(|r| &*r.text).collect()
}

/// A full-screen route presented over a sheet covers it: the sheet takes
/// no touch and is not the pane, the shell's bars come back, and the route
/// is pressed where it shows. One whose author wrote a background shows the
/// sheet beneath it.
#[test]
fn a_full_screen_route_over_a_sheet_is_over_it() {
    for (open, press, translucent) in [
        ("open-cover", "cover-press", false),
        ("open-glass", "glass-press", true),
    ] {
        let mut p = phone_source(APP);
        tap(&mut p, "open-info");
        after(&mut p, 1000.0);
        assert!(p.top_sheet().is_some());
        tap(&mut p, open);
        after(&mut p, 1000.0);
        assert!(p.top_sheet().is_none(), "{open}: no sheet in front");
        assert!(!p.sheet_open() && !p.stage_draws_bars(), "{open}");
        // A finger where the sheet is presses the full-screen route.
        let t = p.host().now();
        p.pointer_down(200., 480., t).unwrap();
        p.pointer_up(200., 480., t + 50.).unwrap();
        p.run_commands(|| ());
        assert_eq!(pressed(&p), "1", "{open}: the route above takes the touch");
        assert!(
            has(&p, "route-info"),
            "{open}: and the sheet is not dismissed"
        );
        assert!(p.rect_of(id(&p, press)).is_some());
        // Under a translucent route the sheet still shows, beneath it.
        let sheet = p.rect_of(id(&p, "info-body"));
        assert_eq!(sheet.is_some(), translucent, "{open}: {sheet:?}");
        if translucent {
            let boxes: Vec<ViewId> = p.boxes().iter().map(|b| b.id).collect();
            let at = |name: &str| boxes.iter().position(|b| *b == id(&p, name)).unwrap();
            assert!(at("info-body") < at(press), "drawn beneath the route above");
        }
        // Back from it returns to the sheet in front.
        assert!(p.system_back(p.host().now()));
        p.run_commands(|| ());
        after(&mut p, 1000.0);
        assert!(
            p.top_sheet().is_some(),
            "{open}: the sheet is in front again"
        );
    }
}

/// A cancelled predictive Back comes back to rest on the clock, and then
/// the shell's bars are its own again.
#[test]
fn a_cancelled_preview_returns_and_gives_the_bars_back() {
    let mut p = phone_source(APP);
    tap(&mut p, "open-detail");
    after(&mut p, 1000.0);
    assert_eq!(
        p.reader_bars(1.0).map(|w| w[0]),
        Some(1),
        "the shell's top bar"
    );
    let now = p.host().now();
    assert!(p.back_progress(0, 0.0, 0, now));
    assert!(p.back_progress(1, 0.4, 0, now + 30.));
    after(&mut p, 30.0);
    assert!(p.stage_draws_bars(), "the bar moves with its route");
    assert_eq!(
        p.reader_bars(1.0),
        Some(vec![0]),
        "the shell shows none meanwhile"
    );
    p.back_progress(2, 0.0, 0, p.host().now());
    // No callback follows a cancel: the frames it owes end it.
    while p.needs_animation_frame() {
        after(&mut p, 16.0);
    }
    assert!(!p.stage_draws_bars());
    assert_eq!(
        p.reader_bars(1.0).map(|w| w[0]),
        Some(1),
        "bars are the shell's again"
    );
    assert!(near(rect(&mut p, "detail-body").0, 0.0));
}

/// Back's rules decide what is previewed: not a route whose Back control is
/// disabled, and a route a Back handler keeps comes back to rest.
#[test]
fn predictive_back_previews_only_what_back_would_take() {
    let mut p = phone_source(APP);
    tap(&mut p, "open-locked");
    after(&mut p, 1000.0);
    assert!(
        !p.back_progress(0, 0.0, 0, p.host().now()),
        "its Back is refused"
    );
    let mut p = phone_source(APP);
    tap(&mut p, "open-kept");
    after(&mut p, 1000.0);
    let rest = rect(&mut p, "kept-body");
    let now = p.host().now();
    assert!(p.back_progress(0, 0.0, 0, now));
    assert!(p.back_progress(1, 1.0, 0, now + 30.));
    after(&mut p, 30.0);
    assert!(
        rect(&mut p, "kept-body").0 > rest.0,
        "shrunk toward its edge"
    );
    // The commit presses its Back control, whose handler keeps the route.
    assert!(p.system_back(p.host().now()));
    p.run_commands(|| ());
    assert_eq!(pressed(&p), "1");
    assert!(has(&p, "route-kept"));
    while p.needs_animation_frame() {
        after(&mut p, 16.0);
    }
    let back = rect(&mut p, "kept-body");
    assert!(
        near(back.0, rest.0) && near(back.1, rest.1),
        "{back:?} {rest:?}"
    );
    assert!(!p.stage_draws_bars());
}

#[test]
fn a_batched_sheet_drag_settles_at_the_pace_and_position_of_its_lift() {
    for (travel, delay, dx, dy, expands) in [
        (16., 2., 0., 0., true),
        (16., 2., 0., 0.5, true),
        (80., 41., 0., 0., false),
        (80., 45., 0., 0., false),
        (80., 45., 1., 0., false),
        (16., 39., 30., 0., false),
        (16., 160., 0., 0., false),
        (16., 160., 0., -400., true),
    ] {
        let mut p = phone_source(APP);
        tap(&mut p, "open-info");
        after(&mut p, 1000.);
        let (_, frame) = p.top_sheet().unwrap();
        let y = frame.1 + 10.;
        let now = p.host().now();
        p.pointer_down_at(200., y, now, now - 200.).unwrap();
        p.pointer_move_at(200., y - travel, now, now - 180.)
            .unwrap();
        p.pointer_up_at(200. + dx, y - travel + dy, now, now - 180. + delay)
            .unwrap();
        after(&mut p, 1000.);
        let (_, (_, top, _, _)) = p.top_sheet().unwrap();
        assert!(
            near(top, if expands { STATUS } else { frame.1 }),
            "lift {delay} ms, ({dx}, {dy}) dp, after {travel} dp: {top}"
        );
    }
}

#[test]
fn nan_x_move_while_sheet_drag_pending_reaches_pointer_validation() {
    let mut p = phone_source(APP);
    tap(&mut p, "open-info");
    after(&mut p, 1000.);
    let (_, frame) = p.top_sheet().unwrap();
    let t = p.host().now();
    let (x, y) = (200., frame.1 + 10.);
    p.pointer_down(x, y, t).unwrap();
    assert!(p.stage_drag_pending());

    assert!(p.pointer_move(f32::NAN, y, t + 8.).is_err());
    assert!(!p.stage_follows_finger());

    p.pointer_move(x, y + 30., t + 16.).unwrap();
    assert!(p.stage_follows_finger());
    assert!(p.contact.is_none());
    // Active vertical sheet drag keeps handling valid Y without falling into hover.
    assert_eq!(p.pointer_move(f32::NAN, y + 40., t + 24.), Ok(true));
    assert!(p.stage_follows_finger());
    p.pointer_cancel(t + 32.).unwrap();
}

#[test]
fn nan_xy_move_on_pending_sheet_starts_drag_as_main_does() {
    let mut p = phone_source(APP);
    tap(&mut p, "open-info");
    after(&mut p, 1000.);
    let (_, frame) = p.top_sheet().unwrap();
    let t = p.host().now();
    let (x, y) = (200., frame.1 + 10.);
    p.pointer_down(x, y, t).unwrap();
    assert!(p.stage_drag_pending());
    assert_eq!(p.pointer_move(f32::NAN, f32::NAN, t + 8.), Ok(true));
    assert!(p.stage_follows_finger());
    p.pointer_cancel(t + 16.).unwrap();
}

/// A driver's contact is the stage's as a finger's is: a press on the scrim
/// dismisses, and a drag on the handle moves the sheet.
#[test]
fn a_drivers_contact_drags_and_dismisses_a_sheet() {
    let answer = |p: &mut Presenter<()>, q: serde_json::Value| -> serde_json::Value {
        serde_json::from_str(&crate::agent::contact::answer(p, &q)).unwrap()
    };
    let mut p = phone_source(APP);
    tap(&mut p, "open-info");
    after(&mut p, 1000.0);
    let (_, frame) = p.top_sheet().unwrap();
    let on = id(&p, "info-body");
    let y = frame.1 + 10.0;
    let down = answer(
        &mut p,
        serde_json::json!({"op":"tap","id":on,"phase":"down","x":200.0,"y":y}),
    );
    assert_eq!(down["contact"], true, "{down}");
    let moved = answer(
        &mut p,
        serde_json::json!({"op":"tap","phase":"move","dx":0.0,"dy":-400.0,"ms":200.0}),
    );
    assert_eq!(
        moved["contact"], true,
        "the sheet's drag holds the contact: {moved}"
    );
    answer(&mut p, serde_json::json!({"op":"tap","phase":"up"}));
    after(&mut p, 1000.0);
    let (_, frame) = p.top_sheet().unwrap();
    assert!(near(frame.1, STATUS), "dragged to its tallest: {frame:?}");
    // A press on the scrim, beside the sheet's top edge: gone.
    let home = id(&p, "home-body");
    let t = answer(
        &mut p,
        serde_json::json!({"op":"tap","id":home,"phase":"down","x":200.0,"y":20.0}),
    );
    assert_eq!(t["contact"], true, "{t}");
    answer(&mut p, serde_json::json!({"op":"tap","phase":"up"}));
    p.run_commands(|| ());
    assert!(!has(&p, "route-info"), "the scrim dismissed it");
}

/// A sheet's kept drawing holds the text of a field the shell hosts: the
/// shell's own view goes with its node, and the field's text slides out
/// with the sheet.
#[test]
fn a_kept_drawing_holds_a_hosted_fields_text() {
    let _hosting = crate::fields::host_here(&Metrics, 1.0);
    let mut p = phone_source(APP);
    tap(&mut p, "open-info");
    after(&mut p, 1000.0);
    let field = rect(&mut p, "info-field");
    let row = (field.1 + field.3 / 2.0) as u32;
    let dark = |p: &mut Presenter<()>| {
        let frame = p.frame();
        (0..120)
            .filter(|x| frame.pixel(*x, row).unwrap().red() < 128)
            .count()
    };
    assert_eq!(
        dark(&mut p),
        0,
        "the shell draws a hosted field, not this painter"
    );
    assert!(p.system_back(p.host().now()));
    p.run_commands(|| ());
    after(&mut p, 1.0);
    assert!(!has(&p, "route-info"));
    assert!(dark(&mut p) > 0, "the field's text leaves with the sheet");
}

struct Metrics;
impl crate::fields::FieldMetrics for Metrics {
    fn measure(&self, face: &crate::fields::FieldFace, _: &str, width: Option<f32>) -> [f32; 3] {
        [width.unwrap_or(100.0), face.size * 1.25, face.size]
    }
}

/// The stage tests' source with a root that hears `navigate`.
fn hearing(source: &str) -> String {
    source
        .replace(
            "  action open(",
            "  action follow(url: string)\n    nav = go(nav, url)\n  action open(",
        )
        .replace(
            r#"navigationBack="back""#,
            r#"navigationBack="back" navigate=follow"#,
        )
}

/// A sheet the person dismisses slides out from where it was, showing the
/// route it showed and that route's bar: by its scrim or a drag out of the
/// window, whether its root hears `navigate` or Back pops its routes one by
/// one.
#[test]
fn dismissing_a_sheet_slides_out_the_route_it_showed() {
    let source = super::APP.replace(
        r#"            text "Settings, inside the sheet" testId="settings-body""#,
        r##"            header
              text "Settings" role="heading"
            text "Settings, inside the sheet" testId="settings-body"
            box testId="settings-marker" width="100%" height=20 background-color="#ff0000""##,
    );
    let navigate = hearing(&source);
    let three = source
        .replace(r#"      settings "/info/settings""#, "      settings \"/info/settings\"\n        advanced \"/info/settings/advanced\"")
        .replace(
            r#"        if e.name == "form""#,
            r#"            button press=open("/info/settings/advanced") testId="open-advanced" height=40
              text "Advanced"
        if e.name == "advanced"
          column navigationKey=`${e.id}` testId="route-advanced" position="absolute" inset=0
            text "Advanced settings"
        if e.name == "form""#,
        );
    // The sheet is taller while its own route is on top: the first Back places it again.
    let taller = source.replace(
        r#"navigationDetent="medium large" testId="route-info""#,
        r#"navigationDetent=(top(nav).name == "info" ? "large" : "medium") testId="route-info""#,
    );
    let cases = [
        ("scrim, Back only", &source, false, false, true),
        ("scrim, navigate", &navigate, false, false, false),
        ("scrim, three routes", &three, true, false, false),
        ("scrim, a detent by route", &taller, false, false, false),
        ("drag, Back only", &source, false, true, false),
    ];
    let run = |(case, source, third, drag, check_pixels): (&str, &String, bool, bool, bool)| {
        let mut p = phone_source(source);
        tap(&mut p, "open-info");
        after(&mut p, 1000.);
        tap(&mut p, "open-settings");
        after(&mut p, 1000.);
        let route = if third {
            tap(&mut p, "open-advanced");
            after(&mut p, 1000.);
            "route-advanced"
        } else {
            "route-settings"
        };
        let shown = p.host().kernel().node(id(&p, route)).unwrap().key;
        let marker = check_pixels.then(|| rect(&mut p, "settings-marker"));
        // The page above the sheet, under its scrim.
        let dimmed = red(&mut p, 206, 300);
        let rest = p.top_sheet().unwrap().1 .1;
        let now = p.host().now();
        let from = if drag {
            let y = rest + 10.;
            p.pointer_down(206., y, now).unwrap();
            p.pointer_move(206., y + 10., now + 10.).unwrap();
            p.pointer_move(206., y + 300., now + 60.).unwrap();
            let dragged = p.top_sheet().unwrap().1 .1;
            assert!(dragged > rest, "{case}");
            p.pointer_up(206., y + 300., now + 70.).unwrap();
            dragged
        } else {
            p.pointer_down(206., rest - 20., now).unwrap();
            p.pointer_up(206., rest - 20., now + 16.).unwrap();
            rest
        };
        p.run_commands(|| ());
        assert!(!has(&p, route) && !has(&p, "route-info"), "{case}");
        let home = p.host().route_visibility(id(&p, "route-home"));
        assert_eq!(home, (false, false), "{case}");
        let [closing] = p.stage.closing.as_slice() else {
            panic!("{case}: {} closing sheets", p.stage.closing.len());
        };
        assert_eq!(closing.shown, shown, "{case}");
        assert!(near(closing.from, from), "{case}");
        assert_eq!(closing.bar.is_some(), !third, "{case}");
        assert!(p.stage.shift.is_none(), "{case}: the pop inside it ended");
        after(&mut p, 60.);
        assert!(p.stage_moving(), "{case}");
        let fading = red(&mut p, 206, 300);
        assert!(dimmed < fading && fading < 255, "{case}: {dimmed} {fading}");
        let top = p.stage.closing[0].top.at(p.host().now());
        assert!(top > from, "{case}");
        if let Some((_, y, _, height)) = marker {
            let frame = p.frame();
            let pixel = frame
                .pixel(206, (y + height / 2. + top - from) as u32)
                .unwrap();
            assert_eq!(
                [pixel.red(), pixel.green(), pixel.blue()],
                [255, 0, 0],
                "{case}"
            );
        }
        after(&mut p, 1000.);
        assert!(!p.stage_moving(), "{case}");
        assert!(p.top_sheet().is_none(), "{case}");
    };
    std::thread::scope(|scope| {
        for case in cases {
            scope.spawn(move || run(case));
        }
    });
}

/// A sheet dismissed while it glides leaves from where the release found it,
/// under either kind of root.
#[test]
fn a_gliding_sheet_leaves_from_where_its_dismissal_found_it() {
    for source in [hearing(super::APP), super::APP.to_string()] {
        // A route pushed and painted while the sheet still rises.
        let mut p = phone_source(&source);
        tap(&mut p, "open-info");
        after(&mut p, 50.);
        tap(&mut p, "open-settings");
        after(&mut p, 16.);
        let now = p.host().now();
        let top = p.stage.sheets[0].top;
        assert!(top.at(now) - top.at(now + 16.) > 1., "it is rising");
        p.pointer_down(206., 100., now).unwrap();
        p.pointer_up(206., 100., now + 16.).unwrap();
        p.run_commands(|| ());
        assert!(!has(&p, "route-info"));
        assert!(near(p.stage.closing[0].from, top.at(now + 16.)));
    }
}

/// A route pushed since the last paint has no drawing to leave with: the
/// sheet slides out showing the route it drew.
#[test]
fn a_sheet_dismissed_before_it_paints_a_new_route_leaves_with_the_one_it_drew() {
    let mut p = phone_source(super::APP);
    tap(&mut p, "open-info");
    after(&mut p, 1000.);
    let drawn = p.top_sheet().unwrap();
    let drawn = (p.host().kernel().node(drawn.0).unwrap().key, drawn.1 .1);
    let now = p.host().now();
    p.pointer_down(206., drawn.1 - 20., now).unwrap();
    let open = id(&p, "open-settings");
    assert_eq!(p.host.dispatch_at(open, Event::Press, now), None);
    assert_eq!(p.after_commit(), None);
    assert!(has(&p, "route-settings"));
    p.pointer_up(206., drawn.1 - 20., now + 16.).unwrap();
    p.run_commands(|| ());
    assert!(!has(&p, "route-info"));
    let [closing] = p.stage.closing.as_slice() else {
        panic!("{} closing sheets", p.stage.closing.len());
    };
    assert_eq!(closing.shown, drawn.0);
}

/// System Back from a route pushed inside a sheet pops that route alone. A
/// dismissal a Back handler stops leaves the sheet showing its own route,
/// which it later closes with.
#[test]
fn a_sheet_kept_by_back_closes_later_with_its_current_route() {
    let source = super::APP
        .replace(
            "  action back",
            "  action stay\n    nav = nav\n  action back",
        )
        .replace(
            r#"            button press=back testId="info-close""#,
            r#"            button id="back" press=stay height=40
              text "Stay"
            button press=back testId="info-close""#,
        );
    let mut p = phone_source(&source);
    tap(&mut p, "open-info");
    after(&mut p, 1000.);
    let info = id(&p, "route-info");
    tap(&mut p, "open-settings");
    after(&mut p, 1000.);

    assert!(p.system_back(p.host().now()));
    p.run_commands(|| ());
    assert!(!has(&p, "route-settings"));
    assert_eq!(p.top_sheet().unwrap().0, info);
    assert!(p.stage.closing.is_empty());
    let shift = p.stage.shift.as_ref().unwrap();
    assert_eq!(shift.sheet, Some(p.host().kernel().node(info).unwrap().key));
    assert!(!shift.forward);
    after(&mut p, 1000.);
    tap(&mut p, "open-settings");
    after(&mut p, 1000.);

    let top = p.top_sheet().unwrap().1 .1;
    let now = p.host().now();
    p.pointer_down(206., top - 20., now).unwrap();
    p.pointer_up(206., top - 20., now + 16.).unwrap();
    p.run_commands(|| ());
    assert!(!has(&p, "route-settings"));
    assert_eq!(p.top_sheet().unwrap().0, info);
    assert!(p.stage.closing.is_empty());
    after(&mut p, 1000.);

    let shown = p.host().kernel().node(info).unwrap().key;
    tap(&mut p, "info-close");
    assert!(!has(&p, "route-info"));
    let [closing] = p.stage.closing.as_slice() else {
        panic!("expected one closing sheet");
    };
    assert_eq!(closing.shown, shown);
}

/// A sheet covered by a translucent full-screen route is still staged beneath it at its sheet
/// origin with its projected top bar (both with and without the owner layout), takes no input on
/// its bar, does not leak into `stage.closing` when navigated away from while covered, keeps the
/// shell's own bars active, and is skipped once an opaque full-screen route covers it.
#[test]
fn a_covered_sheet_under_a_translucent_route_is_staged_with_its_bar() {
    let source = APP
        .replace(
            "  action back\n    nav = back(nav)",
            "  action back\n    nav = back(nav)\n  action leave\n    nav = go(nav, \"/detail\")\n  action go_home\n    nav = go(nav, \"/\")",
        )
        .replace(
            r##"            text "About" testId="info-body""##,
            r##"            header background-color="#1166cc"
              text "Sheet Header" role="heading"
              button press=press testId="sheet-action"
                text "Act"
            text "About" testId="info-body""##,
        )
        // Give `glass` a header so `reader_bars` exercises the shell's own bar, move `glass-press`
        // below the sheet's bar band, and add a `leave` button to navigate away while covered.
        .replace(
            r##"            button press=press testId="glass-press" position="absolute" left=0 right=0 top=380 height=200"##,
            r##"            header
              text "Glass" role="heading"
            button press=leave testId="glass-leave" position="absolute" left=0 right=0 top=760 height=40
              text "Leave"
            button press=press testId="glass-press" position="absolute" left=0 right=0 top=660 height=80"##,
        );
    for owner_layout in [false, true] {
        let mut p = phone_source(&source);
        if owner_layout {
            p.host.runner_mut().kernel_mut().set_owner_layout(true);
            p.host.project_bars();
            let _ = p.after_commit();
        }
        tap(&mut p, "open-info");
        after(&mut p, 1000.0);
        let sheet_rect = p.top_sheet().expect("sheet open").1;
        let sheet_top = sheet_rect.1;
        let open_body_y = p.rect_of(id(&p, "info-body")).unwrap().1;
        let bar_y = (sheet_top + SHEET_HANDLE + 20.0) as u32;
        let open_bar = p.frame().pixel(206, bar_y).unwrap();
        assert!(
            open_bar.blue() > open_bar.red() + 60,
            "owner_layout={owner_layout}: open sheet bar painted blue at y={bar_y}: {open_bar:?}"
        );
        let (_, action_target) = p
            .bar_target(id(&p, "sheet-action"))
            .expect("open sheet action is targetable");
        let action_at = (
            sheet_rect.0 + action_target.rect.0 + action_target.rect.2 / 2.0,
            sheet_top + SHEET_HANDLE + action_target.rect.1 + action_target.rect.3 / 2.0,
        );

        tap(&mut p, "open-glass");
        after(&mut p, 1000.0);
        assert!(p.top_sheet().is_none() && !p.stage_draws_bars());
        let bars = p.reader_bars(1.0).expect("shell keeps its own bars");
        assert_eq!(
            bars[0], 1,
            "owner_layout={owner_layout}: glass top bar active"
        );
        let covered_body_y = p.rect_of(id(&p, "info-body")).unwrap().1;
        assert!(
            (covered_body_y - open_body_y).abs() < 1.0,
            "owner_layout={owner_layout}: covered sheet stays at its sheet origin ({covered_body_y} vs {open_body_y})"
        );
        let covered_bar = p.frame().pixel(206, bar_y).unwrap();
        assert!(
            covered_bar.blue() > covered_bar.red() + 40
                && covered_bar.blue() + 20 < open_bar.blue(),
            "owner_layout={owner_layout}: covered sheet bar composited beneath translucent route ({covered_bar:?} vs open {open_bar:?})"
        );
        // Inside the window's top-bar band (52..116) and un-staged sheet handle+bar (48..112),
        // the covered sheet's blue bar must not leak above the sheet.
        let above = p.frame().pixel(206, 80).unwrap();
        assert!(
            above.blue().abs_diff(above.red()) < 15,
            "owner_layout={owner_layout}: sheet bar does not leak into top band: {above:?}"
        );
        // Covered sheet bar takes no taps or bar_tap targets.
        assert!(p.bar_target(id(&p, "sheet-action")).is_none());
        assert!(p.bar_tap(id(&p, "sheet-action")).is_none());
        let _ = p.pointer_down(action_at.0, action_at.1, 0.0);
        let _ = p.pointer_up(action_at.0, action_at.1, 0.0);
        assert_eq!(pressed(&p), "0", "covered sheet bar button must stay inert");

        // Navigating away from `[home, info, glass]` must not pop the covered sheet into `closing`.
        tap(&mut p, "glass-leave");
        assert!(
            p.stage.closing.is_empty(),
            "owner_layout={owner_layout}: covered sheet must not leak into stage.closing"
        );
        after(&mut p, 1000.0);

        // Reopen `info` and cover with opaque `cover`: `sheet_bar_slots` skips it and it is hidden.
        let receipt = p.host.runner_mut().act("go_home", vec![]).unwrap();
        let at_ms = p.host.now();
        assert_eq!(
            p.host
                .commit(&[exact_runner::Timed { at_ms, receipt }], None),
            None
        );
        assert_eq!(p.after_commit(), None);
        after(&mut p, 1000.0);
        tap(&mut p, "open-info");
        after(&mut p, 1000.0);
        tap(&mut p, "open-cover");
        after(&mut p, 1000.0);
        assert!(
            p.sheet_bar_slots().2.is_empty(),
            "owner_layout={owner_layout}: opaque fullscreen route hides covered sheet bar slot"
        );
        assert!(
            p.rect_of(id(&p, "info-body")).is_none(),
            "owner_layout={owner_layout}: opaque fullscreen route hides covered sheet body"
        );
        let opaque_px = p.frame().pixel(206, bar_y).unwrap();
        assert!(
            opaque_px.blue().abs_diff(opaque_px.red()) < 15,
            "owner_layout={owner_layout}: opaque route hides sheet bar pixels: {opaque_px:?}"
        );
    }
}

/// The stage tests' source with a third route in the sheet, whose Back control counts its
/// presses and stays, in another column once asked. `asked-once` shows while exactly one
/// Back has been counted.
fn asking() -> String {
    super::APP
        .replace(
            "  action back",
            "  state asked = 0\n  action ask\n    asked = asked + 1\n  action back",
        )
        .replace(
            r#"      settings "/info/settings""#,
            "      settings \"/info/settings\"\n        advanced \"/info/settings/advanced\"",
        )
        .replace(
            r#"            text "The page under the sheet" testId="home-body""#,
            r#"            text "The page under the sheet" testId="home-body"
            if asked == 1
              text "Asked once" testId="asked-once""#,
        )
        .replace(
            r#"        if e.name == "form""#,
            r#"            button press=open("/info/settings/advanced") testId="open-advanced" height=40
              text "Advanced"
        if e.name == "advanced" && asked == 0
          column navigationKey=`${e.id}` testId="route-advanced" position="absolute" inset=0
            button id="back" press=ask height=40
              text "Cancel"
        if e.name == "advanced" && asked > 0
          column navigationKey=`${e.id}` testId="route-advanced" position="absolute" inset=0
            button id="back" press=ask height=40
              text "Discard"
        if e.name == "form""#,
        )
}

/// A dismissal stops at the route that keeps Back: that route hears one Back, not those
/// meant for the routes beneath it, though its handler takes one of them out of the stack.
/// A sheet dragged out of the window then comes back from the finger to a detent: its
/// shortest, or the one its own route has where that route is the one that keeps Back.
#[test]
fn a_dismissal_a_route_keeps_sends_it_one_back_and_rests_the_sheet() {
    let leaving = asking().replace(
        r#"if e.name == "settings""#,
        r#"if e.name == "settings" && asked == 0"#,
    );
    // The top route's Back control pops it, and the sheet's own route keeps Back.
    let taller = asking()
        .replace("press=ask", "press=back")
        .replace(
            r#"            button press=back testId="info-close""#,
            r#"            button id="back" press=ask height=40
              text "Discard?"
            button press=back testId="info-close""#,
        )
        .replace(
            r#"navigationDetent="medium large" testId="route-info""#,
            r#"navigationDetent=(top(nav).name == "info" ? "large" : "medium") testId="route-info""#,
        );
    let cases = [
        ("scrim", asking(), false, "route-advanced"),
        (
            "scrim, a route beneath leaves",
            leaving,
            false,
            "route-advanced",
        ),
        ("drag", asking(), true, "route-advanced"),
        ("drag, a detent by route", taller, true, "route-info"),
    ];
    let run = |(case, source, drag, kept): (&str, String, bool, &str)| {
        let mut p = phone_source(&source);
        for open in ["open-info", "open-settings", "open-advanced"] {
            tap(&mut p, open);
            after(&mut p, 1000.);
        }
        let rest = p.top_sheet().unwrap().1 .1;
        let now = p.host().now();
        if drag {
            let y = rest + 10.;
            p.pointer_down(206., y, now).unwrap();
            p.pointer_move(206., y + 10., now + 10.).unwrap();
            p.pointer_move(206., y + 600., now + 60.).unwrap();
            assert!(near(p.top_sheet().unwrap().1 .1, H), "{case}");
            p.pointer_up(206., y + 600., now + 70.).unwrap();
        } else {
            p.pointer_down(206., rest - 20., now).unwrap();
            p.pointer_up(206., rest - 20., now + 16.).unwrap();
        }
        p.run_commands(|| ());
        assert_eq!(p.top_sheet().unwrap().0, id(&p, kept), "{case}");
        assert!(has(&p, "asked-once"), "{case}");
        assert!(p.stage.closing.is_empty(), "{case}");
        let sheet = &p.stage.sheets[0];
        let detent = H - sheet.heights[sheet.at];
        assert_eq!(detent < rest - 1., kept == "route-info", "{case}");
        if drag {
            after(&mut p, 150.);
            let rising = p.top_sheet().unwrap().1 .1;
            assert!(p.stage_moving(), "{case}");
            assert!(detent < rising && rising < H, "{case}: {rising}");
        }
        after(&mut p, 1000.);
        assert!(!p.stage_moving(), "{case}");
        let top = p.top_sheet().unwrap().1 .1;
        assert!(near(top, detent), "{case}: {top} {detent}");
    };
    std::thread::scope(|scope| {
        for case in cases {
            scope.spawn(move || run(case));
        }
    });
}

/// A sheet let go below its shortest detent leaves under the scrim it had: the page above it
/// is no darker in the frame its exit starts, and brightens as the sheet goes.
#[test]
fn a_dragged_sheet_starts_its_exit_under_the_scrim_it_had() {
    let mut p = phone();
    tap(&mut p, "open-info");
    after(&mut p, 1000.);
    let rest = p.top_sheet().unwrap().1 .1;
    let resting = red(&mut p, 206, 300);
    let now = p.host().now();
    let y = rest + 10.;
    // More than half of its shortest detent is out of the window.
    let down = (H - rest) * 0.6;
    p.pointer_down(206., y, now).unwrap();
    p.pointer_move(206., y + 10., now + 10.).unwrap();
    p.pointer_move(206., y + down, now + 60.).unwrap();
    let dragged = red(&mut p, 206, 300);
    assert!(
        resting + 20 < dragged && dragged < 255,
        "{resting} {dragged}"
    );
    p.pointer_up(206., y + down, now + 70.).unwrap();
    p.run_commands(|| ());
    assert_eq!(p.stage.closing.len(), 1);
    let mut fade = vec![red(&mut p, 206, 300)];
    for _ in 0..5 {
        after(&mut p, 40.);
        fade.push(red(&mut p, 206, 300));
    }
    assert!(fade[0].abs_diff(dragged) <= 1, "{dragged} {fade:?}");
    assert!(fade.is_sorted(), "{fade:?}");
    assert!(dragged < fade[3] && fade[3] < 255, "{dragged} {fade:?}");
    assert_eq!(fade[5], 255);
}
