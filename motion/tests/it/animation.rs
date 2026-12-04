//! CSS animations in the engine (LLP 1055 D5, D7, D10): start on first sight,
//! restart only when the name comes back, re-time in place, pause and resume,
//! lowered hosts never sampled, and infinite animations never settle.

use exact_motion::{Animations, Change, Engine, Keyframes, NamedTimeline, Property, Value};

const NODE: u64 = 3;

fn row(text: &str) -> Animations {
    exact_motion::link_animations();
    let fade = Keyframes::parse("from{opacity:0}to{opacity:1}").unwrap();
    let grow = Keyframes::parse("from{r:3}to{r:9}").unwrap();
    let mut a = Animations::parse(text).unwrap();
    a.resolve(|name| match name {
        "fade" => Some(&fade),
        "grow" => Some(&grow),
        _ => None,
    });
    a
}

fn opacity(e: &mut Engine) -> Option<f64> {
    e.frame()
        .into_iter()
        .find(|p| p.node == NODE && p.property == Property::Opacity)
        .map(|p| p.value.x)
}

fn observe(e: &mut Engine, property: Property, value: f64) {
    e.observe(Change {
        node: NODE,
        property,
        value: Value::scalar(value),
        velocity: None,
    })
    .unwrap();
}

#[test]
fn an_animation_starts_when_first_seen_and_samples_as_a_seek() {
    let mut e = Engine::new();
    e.advance(10.0).unwrap();
    observe(&mut e, Property::Opacity, 1.0);
    e.set_animations(NODE, &row("fade 1s linear")).unwrap();
    assert!(!e.quiescent());
    assert_eq!(opacity(&mut e), Some(0.0));
    e.advance(10.5).unwrap();
    assert_eq!(opacity(&mut e), Some(0.5));
    assert_eq!(e.settle_time(), Some(11.0));
    // After the end without a fill the property shows its own value again.
    e.advance(11.2).unwrap();
    assert_eq!(opacity(&mut e), Some(1.0));
    assert!(e.quiescent());
    assert_eq!(e.settle_time(), None);
}

#[test]
fn re_timing_keeps_the_start_and_only_a_new_name_restarts() {
    let mut e = Engine::new();
    e.set_animations(NODE, &row("fade 2s linear")).unwrap();
    e.advance(1.0).unwrap();
    // A longer duration re-times the running animation: same start.
    e.set_animations(NODE, &row("fade 4s linear")).unwrap();
    assert_eq!(e.animation_plays(NODE)[0].start, 0.0);
    assert_eq!(opacity(&mut e), Some(0.25));
    // The name leaves and comes back: a restart.
    e.set_animations(NODE, &Animations::NONE).unwrap();
    assert!(e.animation_plays(NODE).is_empty());
    e.set_animations(NODE, &row("fade 4s linear")).unwrap();
    assert_eq!(e.animation_plays(NODE)[0].start, 1.0);
    // A destroyed node forgets its animations.
    e.remove(NODE);
    assert!(e.animation_plays(NODE).is_empty());
}

#[test]
fn pause_holds_local_time_and_resume_continues() {
    let mut e = Engine::new();
    e.set_animations(NODE, &row("fade 2s linear")).unwrap();
    e.advance(0.5).unwrap();
    e.set_animations(NODE, &row("fade 2s linear paused"))
        .unwrap();
    e.advance(5.0).unwrap();
    assert_eq!(opacity(&mut e), Some(0.25));
    assert!(e.quiescent(), "a paused animation keeps nothing busy");
    e.set_animations(NODE, &row("fade 2s linear running"))
        .unwrap();
    e.advance(5.5).unwrap();
    assert_eq!(opacity(&mut e), Some(0.5));
    // Created paused with a negative delay: a fixed phase (BENCH_FREEZE).
    let mut f = Engine::new();
    f.set_animations(NODE, &row("fade 2s linear -1s paused"))
        .unwrap();
    f.advance(100.0).unwrap();
    assert_eq!(opacity(&mut f), Some(0.5));
}

#[test]
fn infinite_animations_never_settle_but_finite_ones_do() {
    let mut e = Engine::new();
    e.set_animations(
        NODE,
        &row("fade 1s linear 0.5s both, grow 1.2s ease-out 0.6s infinite"),
    )
    .unwrap();
    assert_eq!(e.settle_time(), Some(1.5));
    e.advance(1.5).unwrap();
    assert_eq!(e.settle_time(), None);
    assert!(!e.quiescent(), "the pulse still runs");
    // Mid-iteration, 800 iterations in: the same value as the first's middle.
    e.advance(0.6 + 1.2 * 800.0 + 0.6).unwrap();
    let r = e
        .frame()
        .into_iter()
        .find(|p| p.property == Property::R)
        .unwrap();
    let mid = 3.0 + 6.0 * exact_motion::Easing::EaseOut.progress(0.5);
    assert!((r.value.x - mid).abs() < 1e-6, "{}", r.value.x);
}

#[test]
fn a_lowered_engine_tracks_starts_but_never_samples() {
    let mut e = Engine::new();
    e.set_lowered(true);
    observe(&mut e, Property::Opacity, 1.0);
    e.frame();
    e.advance(2.0).unwrap();
    e.set_animations(NODE, &row("fade 1s linear infinite"))
        .unwrap();
    assert!(e.quiescent());
    assert_eq!(e.animation_plays(NODE)[0].start, 2.0);
    e.advance(2.5).unwrap();
    // The host's compositor plays it; the frame carries the property's own value.
    assert_eq!(opacity(&mut e), Some(1.0));
    assert_eq!(
        e.animated(NODE, Property::Opacity, Value::scalar(1.0)),
        Some(Value::scalar(0.5))
    );
}

#[test]
fn an_unknown_name_starts_nothing() {
    let mut e = Engine::new();
    e.set_animations(NODE, &row("nosuch 1s, fade 2s")).unwrap();
    assert_eq!(e.animation_plays(NODE).len(), 1);
    assert_eq!(e.animation_plays(NODE)[0].animation.name, "fade");
}

#[test]
fn per_property_lowering_samples_only_the_rest() {
    let mut e = Engine::new();
    e.set_lowered_properties(&[Property::Opacity]);
    e.set_animations(NODE, &row("fade 1s linear infinite"))
        .unwrap();
    assert!(e.quiescent(), "opacity is the compositor's");
    e.set_animations(
        NODE,
        &row("fade 1s linear infinite, grow 1s linear infinite"),
    )
    .unwrap();
    assert!(!e.quiescent(), "r is sampled");
    e.advance(0.5).unwrap();
    let frame = e.frame();
    assert!(frame.iter().any(|p| p.property == Property::R));
    assert!(frame.iter().all(|p| p.property != Property::Opacity));
}

#[test]
fn duplicate_names_are_two_animations_and_a_reorder_restarts_none() {
    let mut e = Engine::new();
    e.set_animations(NODE, &row("fade 1s, grow 1s")).unwrap();
    e.advance(0.5).unwrap();
    // Reordered: both keep their starts.
    e.set_animations(NODE, &row("grow 1s, fade 1s")).unwrap();
    assert!(e.animation_plays(NODE).iter().all(|p| p.start == 0.0));
    // A second `fade` is a new animation; the old one keeps its place.
    e.set_animations(NODE, &row("grow 1s, fade 1s, fade 1s"))
        .unwrap();
    let starts: Vec<f64> = e.animation_plays(NODE).iter().map(|p| p.start).collect();
    assert_eq!(
        starts,
        vec![0.0, 0.5, 0.0],
        "the last `fade` pairs with the old one"
    );
}

#[test]
fn a_running_transition_wins_over_an_animation() {
    use exact_motion::{Easing, TimingFunction, Transition, TransitionProperty, Transitions};
    let mut e = Engine::new();
    observe(&mut e, Property::Opacity, 1.0);
    e.set_transitions(
        NODE,
        Transitions(vec![Transition::new(
            TransitionProperty::All,
            1.0,
            TimingFunction::Easing(Easing::Linear),
        )]),
    )
    .unwrap();
    e.set_animations(NODE, &row("fade 10s linear")).unwrap();
    e.frame();
    observe(&mut e, Property::Opacity, 0.0);
    e.advance(0.5).unwrap();
    assert_eq!(
        opacity(&mut e),
        Some(0.5),
        "the transition's value, not the animation's 0.05"
    );
    e.advance(1.5).unwrap();
    assert_eq!(
        opacity(&mut e),
        Some(0.15),
        "the transition ended: the animation shows"
    );
}

/// Held to the browser (LLP 1002 D2, LLP 1055 §8): values read with
/// `getComputedStyle` in headless Chrome 154 from paused CSS animations at
/// a set `currentTime` (local time, delay included), rounded as Chrome prints.
#[test]
fn samples_match_chrome() {
    exact_motion::link_animations();
    let breathe = Keyframes::parse("0%{r:3;opacity:0.5}100%{r:9;opacity:0}").unwrap();
    let k3 = Keyframes::parse(
        "0%{opacity:0}50%{opacity:1;animation-timing-function:linear}100%{opacity:0}",
    )
    .unwrap();
    let cases: [(&str, &Keyframes, f64, Property, f64); 17] = [
        (
            "k3 2s steps(4, jump-start) -500ms",
            &k3,
            0.0,
            Property::Opacity,
            0.75,
        ),
        (
            "breathe 1200ms ease-out 600ms infinite",
            &breathe,
            0.0,
            Property::R,
            3.0,
        ),
        (
            "breathe 1200ms ease-out 600ms infinite",
            &breathe,
            300.0,
            Property::R,
            3.0,
        ),
        (
            "breathe 1200ms ease-out 600ms infinite",
            &breathe,
            600.0,
            Property::R,
            3.0,
        ),
        (
            "breathe 1200ms ease-out 600ms infinite",
            &breathe,
            900.0,
            Property::R,
            5.26883,
        ),
        (
            "breathe 1200ms ease-out 600ms infinite",
            &breathe,
            1500.0,
            Property::R,
            8.43921,
        ),
        (
            "breathe 1200ms ease-out 600ms infinite",
            &breathe,
            2100.0,
            Property::R,
            5.26883,
        ),
        (
            "breathe 1200ms ease-out 600ms infinite",
            &breathe,
            900.0,
            Property::Opacity,
            0.310931,
        ),
        (
            "k3 2s ease-in 3 alternate both",
            &k3,
            250.0,
            Property::Opacity,
            0.0934647,
        ),
        (
            "k3 2s ease-in 3 alternate both",
            &k3,
            1000.0,
            Property::Opacity,
            1.0,
        ),
        (
            "k3 2s ease-in 3 alternate both",
            &k3,
            1500.0,
            Property::Opacity,
            0.5,
        ),
        (
            "k3 2s ease-in 3 alternate both",
            &k3,
            2500.0,
            Property::Opacity,
            0.5,
        ),
        (
            "k3 2s ease-in 3 alternate both",
            &k3,
            3500.0,
            Property::Opacity,
            0.315357,
        ),
        (
            "k3 2s ease-in 3 alternate both",
            &k3,
            7000.0,
            Property::Opacity,
            0.0,
        ),
        (
            "k3 2s ease-in 1.5 reverse forwards",
            &k3,
            500.0,
            Property::Opacity,
            0.5,
        ),
        (
            "k3 2s ease-in 1.5 reverse forwards",
            &k3,
            5000.0,
            Property::Opacity,
            1.0,
        ),
        (
            "k3 2s steps(4, jump-start) -500ms",
            &k3,
            300.0,
            Property::Opacity,
            1.0,
        ),
    ];
    for (text, rule, ms, property, chrome) in cases {
        let mut a = Animations::parse(text).unwrap();
        a.resolve(|_| Some(rule));
        let underlying = match property {
            Property::R => Value::scalar(3.0),
            _ => Value::scalar(1.0),
        };
        let v = a.0[0]
            .sample(ms / 1000.0, property, underlying)
            .map_or(underlying.x, |v| v.x);
        assert!(
            (v - chrome).abs() < 5e-6,
            "{text} at {ms} ms: {v} vs Chrome {chrome}"
        );
    }
}

/// Colour animations interpolate premultiplied sRGB (LLP 1055.000 D6),
/// pinned to headless Chrome 154's `getComputedStyle` at a paused
/// `currentTime` (alpha to Chrome's 8-bit rounding).
#[test]
fn colour_samples_match_chrome() {
    exact_motion::link_animations();
    let c1 = Keyframes::parse("from{color:#ff0000}to{color:rgba(0,0,255,0.5)}").unwrap();
    let c2 =
        Keyframes::parse("from{background-color:#16a34a}to{background-color:#000000}").unwrap();
    let c3 = Keyframes::parse("from{fill:#ff0000}to{fill:transparent}").unwrap();
    let cases: [(&str, &Keyframes, Property, f64, [u8; 4]); 8] = [
        (
            "c 1s linear",
            &c1,
            Property::Color,
            250.0,
            [218, 0, 37, 223],
        ),
        (
            "c 1s linear",
            &c1,
            Property::Color,
            500.0,
            [170, 0, 85, 192],
        ),
        (
            "c 1s linear",
            &c1,
            Property::Color,
            750.0,
            [102, 0, 153, 160],
        ),
        (
            "c 400ms ease",
            &c2,
            Property::BackgroundColor,
            0.0,
            [22, 163, 74, 255],
        ),
        (
            "c 400ms ease",
            &c2,
            Property::BackgroundColor,
            100.0,
            [13, 96, 44, 255],
        ),
        (
            "c 400ms ease",
            &c2,
            Property::BackgroundColor,
            200.0,
            [4, 32, 15, 255],
        ),
        (
            "c 400ms ease",
            &c2,
            Property::BackgroundColor,
            300.0,
            [1, 6, 3, 255],
        ),
        ("c 1s linear", &c3, Property::Fill, 500.0, [255, 0, 0, 128]),
    ];
    for (text, k, p, ms, want) in cases {
        let mut a = Animations::parse(text).unwrap();
        a.resolve(|_| Some(k));
        let entry = &a.0[0];
        let got = entry
            .sample(ms / 1000.0, p, Value::ZERO)
            .unwrap()
            .to_rgba8();
        for c in 0..4 {
            assert!(
                (got[c] as i32 - want[c] as i32).abs() <= 1,
                "{text} at {ms} ms: {got:?} != Chrome {want:?}"
            );
        }
    }
}

// LLP 1057.003 D1: a drag timeline holds its consumer's
// animation at the source's presented translate — the held value, then the
// release spring — in the frame that presents it; the clock never moves it.
#[test]
fn a_drag_timeline_holds_its_consumer_at_the_drag() {
    use exact_motion::{
        HoldEnd, SpringConfig, TimingFunction, Transition, TransitionProperty, Transitions,
    };
    const SOURCE: u64 = 9;
    let mut e = Engine::new();
    let spring = Transition::new(
        TransitionProperty::All,
        0.0,
        TimingFunction::Spring(SpringConfig::default()),
    );
    e.set_transitions(SOURCE, Transitions(vec![spring]))
        .unwrap();
    e.observe(Change {
        node: SOURCE,
        property: Property::Translate,
        value: Value::ZERO,
        velocity: None,
    })
    .unwrap();
    observe(&mut e, Property::Opacity, 1.0);
    e.set_animations(NODE, &row("fade 1s linear both")).unwrap();
    e.set_drag_timeline(SOURCE, Some(false));
    e.set_animation_timeline(NODE, Some((NamedTimeline::Source(SOURCE), [0.0, 300.0])));
    assert!(e.quiescent(), "a bound animation keeps no clock busy");
    assert_eq!(opacity(&mut e), Some(0.0));
    e.advance(5.0).unwrap();
    assert_eq!(opacity(&mut e), None, "the clock does not move it");
    let hold = e
        .begin_hold(SOURCE, Property::Translate, 5.0, None)
        .unwrap()
        .unwrap();
    e.update_hold(hold.token, 5.1, Value::new(0.0, 150.0))
        .unwrap();
    assert_eq!(opacity(&mut e), Some(0.5));
    e.update_hold(hold.token, 5.2, Value::new(40.0, 450.0))
        .unwrap();
    assert_eq!(opacity(&mut e), Some(1.0), "clamped past the range");
    e.end_hold(
        hold.token,
        5.2,
        HoldEnd::Release {
            velocity: Value::ZERO,
        },
    )
    .unwrap();
    let (mut shown, mut moved) = (1.0, 0);
    for n in 1..=60 {
        e.advance(5.2 + n as f64 / 60.0).unwrap();
        let frame = e.frame();
        let y = e.value(SOURCE, Property::Translate).unwrap().y;
        let o = frame
            .iter()
            .find(|p| p.node == NODE && p.property == Property::Opacity)
            .map(|p| p.value.x);
        // A frame repaints the consumer exactly when its clamped value changed.
        let expected = (y / 300.0).clamp(0.0, 1.0);
        match o {
            Some(o) => (shown, moved) = (o, moved + 1),
            None => assert_eq!(shown, expected, "frame {n}: the consumer stayed at y {y}"),
        }
        assert!(
            (shown - expected).abs() < 1e-9,
            "frame {n}: {shown} at y {y}"
        );
    }
    assert!(moved > 10, "the spring moved it frame by frame");
    e.set_animation_timeline(NODE, None);
    assert!(!e.timeline_bound(NODE));
}

// LLP 1057.003 D5: a scroll or view timeline holds its consumer at its
// scroller's offset on one axis, over the offsets layout placed, the moment
// the host gives the offset; the clock never moves it, the other axis
// repaints nothing, and a zero-length range is a step at its offset.
#[test]
fn a_scroll_timeline_holds_its_consumer_at_its_scrollers_offset() {
    const SCROLLER: u64 = 9;
    let mut e = Engine::new();
    observe(&mut e, Property::Opacity, 0.25);
    e.set_animations(NODE, &row("fade 1s linear both")).unwrap();
    let scroll = NamedTimeline::Scroll {
        scroller: SCROLLER,
        x: true,
    };
    e.set_animation_timeline(NODE, Some((scroll, [100.0, 300.0])));
    assert_eq!(
        opacity(&mut e),
        Some(0.0),
        "a scroller never given an offset is at its start"
    );
    e.set_scroll_offset(SCROLLER, 200.0, 0.0);
    assert_eq!(opacity(&mut e), Some(0.5));
    e.set_scroll_offset(SCROLLER, 200.0, 80.0);
    assert_eq!(opacity(&mut e), None, "the other axis moves nothing");
    e.set_scroll_offset(SCROLLER, 350.0, 80.0);
    assert_eq!(
        opacity(&mut e),
        Some(1.0),
        "past the range, the fill holds its end"
    );
    e.advance(3.0).unwrap();
    assert_eq!(opacity(&mut e), None, "the clock does not move it");
    e.set_scroll_offset(SCROLLER, 150.0, f64::NAN);
    assert_eq!(opacity(&mut e), None, "a non-finite offset is ignored");
    e.set_animation_timeline(NODE, Some((scroll, [400.0, 400.0])));
    assert_eq!(
        opacity(&mut e),
        Some(0.0),
        "short of a zero-length range, the fill holds the start"
    );
    e.set_scroll_offset(SCROLLER, 400.0, 80.0);
    assert_eq!(
        opacity(&mut e),
        Some(1.0),
        "at a zero-length range's offset, the animation is past it"
    );
    e.set_animation_timeline(
        NODE,
        Some((
            NamedTimeline::Scroll {
                scroller: SCROLLER,
                x: false,
            },
            [0.0, 160.0],
        )),
    );
    assert_eq!(opacity(&mut e), Some(0.5), "on y, the offset given last");
    // A scroller forgotten (destroyed, or renewed) is at its start again
    // until its host gives an offset.
    e.remove(SCROLLER);
    assert_eq!(opacity(&mut e), Some(0.0));
}

// LLP 1057.003 D2: the range spans the delay and the active interval
// together, unclamped, on the horizontal axis, as a CSS scroll timeline maps
// them (the parity fixture's `tl-` cases); an endless animation holds its
// start; and a row that arrives after its binding is held at once, never
// started on the clock.
#[test]
fn a_drag_timeline_spans_the_whole_animation_on_its_axis() {
    const SOURCE: u64 = 9;
    let mut e = Engine::new();
    let at = |e: &mut Engine, x: f64| {
        e.observe(Change {
            node: SOURCE,
            property: Property::Translate,
            value: Value::new(x, 500.0),
            velocity: None,
        })
        .unwrap();
    };
    at(&mut e, 60.0);
    observe(&mut e, Property::Opacity, 1.0);
    e.set_drag_timeline(SOURCE, Some(true));
    e.set_animation_timeline(NODE, Some((NamedTimeline::Source(SOURCE), [-100.0, 100.0])));
    let near = |e: &mut Engine, want: f64| {
        let got = opacity(e).unwrap();
        assert!((got - want).abs() < 1e-9, "{got} != {want}");
    };
    // x 60 is 80% of -100…100, and 80% of the 2 s the delay and the fade
    // take together is 0.6 s into the fade.
    e.set_animations(NODE, &row("fade 1s linear 1s both"))
        .unwrap();
    assert!(e.quiescent());
    near(&mut e, 0.6);
    // At 30% (0.6 s) the delay is still running; filled backwards, the start.
    at(&mut e, -40.0);
    near(&mut e, 0.0);
    // Two iterations make 3 s: 2.4 s in, the second at 0.4.
    at(&mut e, 60.0);
    e.set_animations(NODE, &row("fade 1s linear 1s 2 both"))
        .unwrap();
    near(&mut e, 0.4);
    // Outside the range without a fill, no effect: the property's own value.
    e.set_animations(NODE, &row("fade 1s linear")).unwrap();
    at(&mut e, -150.0);
    near(&mut e, 1.0);
    at(&mut e, 150.0);
    near(&mut e, 1.0);
    // An endless animation has no end to span: it holds its start.
    e.set_animations(NODE, &row("fade 1s linear infinite both"))
        .unwrap();
    near(&mut e, 0.0);
    assert!(e.quiescent(), "and keeps no clock busy");
}

// LLP 1057.003 D4: what a name that finds no single source shows, as Chrome
// 154 shows it (the phase 3 probe). Inactive (a scope with no declaring
// descendant, or two): no effect, whatever the fill. Missing (no timeline in
// scope): the time the animation has, where its source left it, or out of
// effect after an inactive one, and 0 when it is new.
#[test]
fn an_inactive_timeline_has_no_effect_and_a_missing_one_keeps_its_time() {
    const SOURCE: u64 = 9;
    let mut e = Engine::new();
    e.observe(Change {
        node: SOURCE,
        property: Property::Translate,
        value: Value::new(0.0, 120.0),
        velocity: None,
    })
    .unwrap();
    observe(&mut e, Property::Opacity, 0.55);
    e.set_animations(NODE, &row("fade 1s linear both")).unwrap();
    e.set_drag_timeline(SOURCE, Some(false));
    let range = [0.0, 300.0];
    // New and missing: time 0, the fade's start.
    e.set_animation_timeline(NODE, Some((NamedTimeline::Missing, range)));
    assert_eq!(opacity(&mut e), Some(0.0));
    // Found: 120 of 300 is 40% of the fade.
    e.set_animation_timeline(NODE, Some((NamedTimeline::Source(SOURCE), range)));
    assert!((opacity(&mut e).unwrap() - 0.4).abs() < 1e-9);
    // Lost: it keeps that time, and the source no longer moves it.
    e.set_animation_timeline(NODE, Some((NamedTimeline::Missing, range)));
    e.observe(Change {
        node: SOURCE,
        property: Property::Translate,
        value: Value::new(0.0, 240.0),
        velocity: None,
    })
    .unwrap();
    assert_eq!(opacity(&mut e), None, "nothing changed");
    assert!((e.sampled_value(NODE, Property::Opacity).unwrap().x - 0.4).abs() < 1e-9);
    // Inactive: no effect, the property's own value, fill or not.
    e.set_animation_timeline(NODE, Some((NamedTimeline::Inactive, range)));
    assert_eq!(opacity(&mut e), Some(0.55));
    // Missing after inactive: still none; a new animation starts at 0.
    e.set_animation_timeline(NODE, Some((NamedTimeline::Missing, range)));
    e.frame();
    assert_eq!(e.sampled_value(NODE, Property::Opacity).unwrap().x, 0.55);
    e.set_animations(NODE, &row("fade 1s linear both, fade 1s linear both"))
        .unwrap();
    assert_eq!(opacity(&mut e), Some(0.0), "the second, new, at 0");
    // Found again: both follow, and the clock never moves them.
    e.set_animation_timeline(NODE, Some((NamedTimeline::Source(SOURCE), range)));
    assert!((opacity(&mut e).unwrap() - 0.8).abs() < 1e-9);
    e.advance(3.0).unwrap();
    assert_eq!(opacity(&mut e), None);
    assert!(e.quiescent());
    // Unbound from an inactive timeline: back on the clock from its start.
    e.set_animation_timeline(NODE, Some((NamedTimeline::Inactive, range)));
    e.set_animation_timeline(NODE, None);
    e.advance(3.25).unwrap();
    assert!((opacity(&mut e).unwrap() - 0.25).abs() < 1e-9);
}

// A consumer whose timeline goes away is back on the clock: the engine
// asks for frames again and paints one per advance, with the first-frame
// rule or without it; a paused one stays put and asks for none.
#[test]
fn an_unbound_consumer_is_sampled_on_the_clock_again() {
    const SCROLLER: u64 = 9;
    let scroll = NamedTimeline::Scroll {
        scroller: SCROLLER,
        x: true,
    };
    for first_frame in [false, true] {
        for paused in [false, true] {
            let mut e = Engine::new();
            e.set_start_on_frame(first_frame, 0.0).unwrap();
            observe(&mut e, Property::Opacity, 1.0);
            e.set_animations(NODE, &row("fade 1s linear both")).unwrap();
            e.set_animation_timeline(NODE, Some((scroll, [0.0, 100.0])));
            e.set_scroll_offset(SCROLLER, 25.0, 0.0);
            assert_eq!(opacity(&mut e), Some(0.25));
            if paused {
                e.set_animations(NODE, &row("fade 1s linear both paused"))
                    .unwrap();
            }
            e.set_animation_timeline(NODE, None);
            let case = format!("first frame {first_frame}, paused {paused}");
            if paused {
                assert!(e.quiescent(), "{case}");
                continue;
            }
            assert!(!e.quiescent() && e.next_change().is_some(), "{case}");
            if first_frame {
                e.present_frame(0.0, 0.0).unwrap();
            }
            for (t, want) in [(0.25, 0.5), (0.5, 0.75)] {
                e.advance(t).unwrap();
                assert_eq!(opacity(&mut e), Some(want), "{case}, at {t}");
            }
        }
    }
}

// Web Animations 2 §4.4.4 (Chrome & WebKit parity, #2106):
// - fresh `none`/`Missing` holds time 0 (`from` applies) without progressing;
// - detaching a running clock animation (`auto -> none`) makes its current time
//   unresolved (underlying value shows) while preserving its original `start`,
//   so returning `none -> auto` continues from `now - start` instead of 0;
// - detaching a paused clock animation preserves its held time;
// - detaching a scroll/drag timeline preserves its resolved progress.
#[test]
fn detaching_to_missing_timeline_matches_web_animations_2() {
    let range = [0.0, 100.0];
    // Running `auto` -> `Missing` -> `auto` preserves original `start`.
    let mut e = Engine::new();
    observe(&mut e, Property::Opacity, 0.9);
    e.set_animations(NODE, &row("fade 1s linear both")).unwrap();
    assert_eq!(opacity(&mut e), Some(0.0));
    e.advance(0.4).unwrap();
    assert!((opacity(&mut e).unwrap() - 0.4).abs() < 1e-9);
    e.set_animation_timeline(NODE, Some((NamedTimeline::Missing, range)));
    assert!((opacity(&mut e).unwrap() - 0.9).abs() < 1e-9);
    assert!(e.quiescent());
    e.advance(0.6).unwrap();
    e.frame();
    assert!((e.sampled_value(NODE, Property::Opacity).unwrap().x - 0.9).abs() < 1e-9);
    e.set_animation_timeline(NODE, None);
    assert!((opacity(&mut e).unwrap() - 0.6).abs() < 1e-9);
    e.advance(0.8).unwrap();
    assert!((opacity(&mut e).unwrap() - 0.8).abs() < 1e-9);

    // Pausing while detached resolves the hold time to 0 (Web Animations 2
    // pause algorithm), so returning to `auto` while paused keeps the first
    // keyframe and resuming advances from 0 without `NaN`.
    let mut repaused = Engine::new();
    observe(&mut repaused, Property::Opacity, 0.9);
    repaused
        .set_animations(NODE, &row("fade 1s linear both"))
        .unwrap();
    assert_eq!(opacity(&mut repaused), Some(0.0));
    repaused.advance(0.4).unwrap();
    assert!((opacity(&mut repaused).unwrap() - 0.4).abs() < 1e-9);
    repaused.set_animation_timeline(NODE, Some((NamedTimeline::Missing, range)));
    assert!((opacity(&mut repaused).unwrap() - 0.9).abs() < 1e-9);
    repaused
        .set_animations(NODE, &row("fade 1s linear both paused"))
        .unwrap();
    assert_eq!(opacity(&mut repaused), Some(0.0));
    repaused.set_animation_timeline(NODE, None);
    repaused.frame();
    assert_eq!(
        repaused.sampled_value(NODE, Property::Opacity).unwrap().x,
        0.0
    );
    repaused.advance(0.6).unwrap();
    repaused
        .set_animations(NODE, &row("fade 1s linear both"))
        .unwrap();
    repaused.frame();
    assert_eq!(
        repaused.sampled_value(NODE, Property::Opacity).unwrap().x,
        0.0
    );
    repaused.advance(0.85).unwrap();
    assert!((opacity(&mut repaused).unwrap() - 0.25).abs() < 1e-9);

    // First-frame pending play switched to `none` before its first frame holds
    // time 0 instead of turning unresolved.
    let mut pending = Engine::new();
    pending.set_start_on_frame(true, 0.0).unwrap();
    observe(&mut pending, Property::Opacity, 0.9);
    pending
        .set_animations(NODE, &row("fade 1s linear both"))
        .unwrap();
    pending.advance(0.4).unwrap();
    pending.frame();
    pending.set_animation_timeline(NODE, Some((NamedTimeline::Missing, range)));
    pending.frame();
    assert_eq!(
        pending.sampled_value(NODE, Property::Opacity).unwrap().x,
        0.0
    );

    // Paused `auto` -> `Missing` keeps its held time (0.0 -> fade start).
    let mut paused = Engine::new();
    observe(&mut paused, Property::Opacity, 0.9);
    paused
        .set_animations(NODE, &row("fade 1s linear both paused"))
        .unwrap();
    assert_eq!(opacity(&mut paused), Some(0.0));
    paused.advance(0.5).unwrap();
    paused.set_animation_timeline(NODE, Some((NamedTimeline::Missing, range)));
    paused.frame();
    assert_eq!(
        paused.sampled_value(NODE, Property::Opacity).unwrap().x,
        0.0
    );
    assert!(paused.quiescent());

    // First-frame pending resume switched to `Missing` before presentation
    // preserves the resumed local time (0.4) instead of snapping back to 0.0.
    let mut pending_resume = Engine::new();
    pending_resume.set_start_on_frame(true, 0.0).unwrap();
    observe(&mut pending_resume, Property::Opacity, 0.9);
    pending_resume
        .set_animations(NODE, &row("fade 1s linear both"))
        .unwrap();
    pending_resume.present_frame(0.0, 0.0).unwrap();
    pending_resume.advance(0.4).unwrap();
    assert!((opacity(&mut pending_resume).unwrap() - 0.4).abs() < 1e-9);
    pending_resume
        .set_animations(NODE, &row("fade 1s linear both paused"))
        .unwrap();
    pending_resume.advance(0.6).unwrap();
    pending_resume
        .set_animations(NODE, &row("fade 1s linear both"))
        .unwrap();
    // Still pending (no present_frame after resume); detach to `Missing`.
    pending_resume.set_animation_timeline(NODE, Some((NamedTimeline::Missing, range)));
    pending_resume.frame();
    assert!(
        (pending_resume
            .sampled_value(NODE, Property::Opacity)
            .unwrap()
            .x
            - 0.4)
            .abs()
            < 1e-9
    );
}

#[test]
fn exit_animation_runs_on_clock_when_node_timeline_is_missing() {
    let mut exiting = Engine::new();
    observe(&mut exiting, Property::Opacity, 1.0);
    exiting
        .set_animations(NODE, &row("fade 1s linear both"))
        .unwrap();
    exiting.set_animation_timeline(NODE, Some((NamedTimeline::Missing, [0.0, 100.0])));
    assert_eq!(opacity(&mut exiting), Some(0.0));
    let mut leave = Animations::parse("leave 1s linear both").unwrap();
    let leave_kf = Keyframes::parse("from{opacity:1}to{opacity:0}").unwrap();
    leave.resolve(|_| Some(&leave_kf));
    exiting.play_exit(NODE, &leave).unwrap();
    // Re-seeking the node's own timeline after `play_exit` must leave the exit on the clock.
    exiting.set_animation_timeline(NODE, Some((NamedTimeline::Missing, [0.0, 100.0])));
    exiting.advance(0.5).unwrap();
    assert!(!exiting.quiescent());
    assert!((opacity(&mut exiting).unwrap() - 0.5).abs() < 1e-9);
    exiting.advance(1.0).unwrap();
    assert!((opacity(&mut exiting).unwrap() - 0.0).abs() < 1e-9);
    exiting.advance(1.01).unwrap();
    exiting.frame();
    assert!(exiting.quiescent());

    // Moving a scroll timeline after `play_exit` must not overwrite the exit play's hold.
    const SCROLLER: u64 = 12;
    let mut scroll_exit = Engine::new();
    observe(&mut scroll_exit, Property::Opacity, 1.0);
    scroll_exit.set_animation_timeline(
        NODE,
        Some((
            NamedTimeline::Scroll {
                scroller: SCROLLER,
                x: false,
            },
            [0.0, 100.0],
        )),
    );
    scroll_exit
        .set_animations(NODE, &row("fade 1s linear both"))
        .unwrap();
    scroll_exit.set_scroll_offset(SCROLLER, 0.0, 20.0);
    scroll_exit.frame();
    scroll_exit.play_exit(NODE, &leave).unwrap();
    scroll_exit.set_scroll_offset(SCROLLER, 0.0, 80.0);
    scroll_exit.advance(0.25).unwrap();
    assert!((opacity(&mut scroll_exit).unwrap() - 0.75).abs() < 1e-9);
}

#[test]
fn paused_animation_holds_time_across_missing_and_scroll_timelines() {
    const SCROLLER: u64 = 9;
    let scroll = NamedTimeline::Scroll {
        scroller: SCROLLER,
        x: false,
    };
    let mut e = Engine::new();
    observe(&mut e, Property::Opacity, 0.9);
    e.set_animations(NODE, &row("fade 1s linear both paused"))
        .unwrap();
    e.set_animation_timeline(NODE, Some((NamedTimeline::Missing, [0.0, 100.0])));
    assert_eq!(opacity(&mut e), Some(0.0));
    // Switching `none -> scroll()` while paused holds time 0 as the scroller moves.
    e.set_scroll_offset(SCROLLER, 0.0, 50.0);
    e.set_animation_timeline(NODE, Some((scroll, [0.0, 100.0])));
    e.set_scroll_offset(SCROLLER, 0.0, 75.0);
    e.frame();
    assert_eq!(e.sampled_value(NODE, Property::Opacity).unwrap().x, 0.0);
    // Unpausing seeks immediately to the scroller's current progress.
    e.set_animations(NODE, &row("fade 1s linear both")).unwrap();
    assert!((opacity(&mut e).unwrap() - 0.75).abs() < 1e-9);
    // Re-pausing freezes at 0.75 even as the scroller moves or becomes inactive.
    e.set_animations(NODE, &row("fade 1s linear both paused"))
        .unwrap();
    e.set_scroll_offset(SCROLLER, 0.0, 20.0);
    e.frame();
    assert!((e.sampled_value(NODE, Property::Opacity).unwrap().x - 0.75).abs() < 1e-9);
    // Retiming duration on a paused progress animation keeps normalized progress (75%).
    e.set_animations(NODE, &row("fade 2s linear both paused"))
        .unwrap();
    e.frame();
    assert!((e.sampled_value(NODE, Property::Opacity).unwrap().x - 0.75).abs() < 1e-9);
    e.set_animation_timeline(NODE, Some((NamedTimeline::Inactive, [0.0, 100.0])));
    e.frame();
    assert!((e.sampled_value(NODE, Property::Opacity).unwrap().x - 0.75).abs() < 1e-9);
    // Returning to `none` while paused still holds 0.75.
    e.set_animation_timeline(NODE, Some((NamedTimeline::Missing, [0.0, 100.0])));
    e.frame();
    assert!((e.sampled_value(NODE, Property::Opacity).unwrap().x - 0.75).abs() < 1e-9);
}

#[test]
fn paused_animation_on_inactive_scroller_samples_once_scroller_becomes_active() {
    const SCROLLER: u64 = 15;
    let scroll = NamedTimeline::Scroll {
        scroller: SCROLLER,
        x: false,
    };
    let mut e = Engine::new();
    observe(&mut e, Property::Opacity, 0.9);
    // Bind inactive before installing paused animation.
    e.set_animation_timeline(NODE, Some((NamedTimeline::Inactive, [0.0, 100.0])));
    e.set_animations(NODE, &row("fade 1s linear both paused"))
        .unwrap();
    e.frame();
    assert!((e.sampled_value(NODE, Property::Opacity).unwrap().x - 0.9).abs() < 1e-9);
    // Once the scroller gains a range at offset 40, the pending pause locks at 0.4.
    e.set_scroll_offset(SCROLLER, 0.0, 40.0);
    e.set_animation_timeline(NODE, Some((scroll, [0.0, 100.0])));
    assert!((opacity(&mut e).unwrap() - 0.4).abs() < 1e-9);
    // Subsequent scroll movement stays frozen at 0.4.
    e.set_scroll_offset(SCROLLER, 0.0, 85.0);
    e.frame();
    assert!((e.sampled_value(NODE, Property::Opacity).unwrap().x - 0.4).abs() < 1e-9);

    // A paused animation that starts on an inactive timeline and moves to
    // `Missing` stays unresolved even when an unrelated restyle restates the
    // same paused animation row.
    let mut inactive = Engine::new();
    observe(&mut inactive, Property::Opacity, 0.9);
    inactive.set_animation_timeline(NODE, Some((NamedTimeline::Inactive, [0.0, 100.0])));
    inactive
        .set_animations(NODE, &row("fade 1s linear both paused"))
        .unwrap();
    inactive.frame();
    assert!((inactive.sampled_value(NODE, Property::Opacity).unwrap().x - 0.9).abs() < 1e-9);
    inactive.set_animation_timeline(NODE, Some((NamedTimeline::Missing, [0.0, 100.0])));
    inactive.frame();
    assert!((inactive.sampled_value(NODE, Property::Opacity).unwrap().x - 0.9).abs() < 1e-9);
    inactive
        .set_animations(NODE, &row("fade 1s linear both paused"))
        .unwrap();
    inactive.frame();
    assert!((inactive.sampled_value(NODE, Property::Opacity).unwrap().x - 0.9).abs() < 1e-9);
}
