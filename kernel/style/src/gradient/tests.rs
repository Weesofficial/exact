use super::*;
use crate::{
    wire::codec::{Reader, Writer},
    DecodeError, StyleId, StyleMask, StyleProps, StyleValue,
};

fn parse(css: &str) -> Gradient {
    BackgroundImage::check(css)
        .unwrap_or_else(|e| panic!("{css}: {e}"))
        .gradient()
        .cloned()
        .unwrap()
}

fn close(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
}

#[test]
fn the_css_grammar_and_its_canonical_form() {
    for (css, canonical) in [
        ("none", "none"),
        (" NONE ", "none"),
        (
            "linear-gradient(#000, #fff)",
            "linear-gradient(180deg, #000000ff 0%, #ffffffff 100%)",
        ),
        (
            "linear-gradient(to right, transparent, #fff 40%)",
            "linear-gradient(90deg, #00000000 0%, #ffffffff 40%)",
        ),
        (
            "linear-gradient(0.25turn, rgb(255 0 0), #00f)",
            "linear-gradient(90deg, #ff0000ff 0%, #0000ffff 100%)",
        ),
        (
            "linear-gradient(to left top, #000, #fff)",
            "linear-gradient(to top left, #000000ff 0%, #ffffffff 100%)",
        ),
        (
            "linear-gradient(transparent, light-dark(#fff, #000))",
            "linear-gradient(180deg, #00000000 0%, light-dark(#ffffffff, #000000ff) 100%)",
        ),
        (
            "radial-gradient(#000, #fff)",
            "radial-gradient(ellipse farthest-corner at 50% 50%, #000000ff 0%, #ffffffff 100%)",
        ),
        (
            "radial-gradient(circle at top left, #000, #fff)",
            "radial-gradient(circle farthest-corner at 0% 0%, #000000ff 0%, #ffffffff 100%)",
        ),
        (
            "radial-gradient(closest-side circle at 10px 30%, #000, #fff)",
            "radial-gradient(circle closest-side at 10px 30%, #000000ff 0%, #ffffffff 100%)",
        ),
        (
            "radial-gradient(at bottom, #000 0% 50%, #fff)",
            "radial-gradient(ellipse farthest-corner at 50% 100%, #000000ff 0%, #000000ff 50%, #ffffffff 100%)",
        ),
        // Explicit radii, the shape keyword omitted, before or after them.
        (
            "radial-gradient(120% 90% at 8% 0%, #FFCFA8 0%, #FFCFA800 58%)",
            "radial-gradient(ellipse 120% 90% at 8% 0%, #ffcfa8ff 0%, #ffcfa800 58%)",
        ),
        (
            "radial-gradient(40px 0, #000, #fff)",
            "radial-gradient(ellipse 40px 0px at 50% 50%, #000000ff 0%, #ffffffff 100%)",
        ),
        (
            "radial-gradient(20px circle at left, #000, #fff)",
            "radial-gradient(circle 20px at 0% 50%, #000000ff 0%, #ffffffff 100%)",
        ),
        (
            "radial-gradient(30px, #000, #fff)",
            "radial-gradient(circle 30px at 50% 50%, #000000ff 0%, #ffffffff 100%)",
        ),
        (
            "radial-gradient(ellipse 50% 10px, #000, #fff)",
            "radial-gradient(ellipse 50% 10px at 50% 50%, #000000ff 0%, #ffffffff 100%)",
        ),
    ] {
        let parsed = BackgroundImage::check(css).unwrap_or_else(|e| panic!("{css}: {e}"));
        assert_eq!(parsed.css(), canonical, "{css}");
        assert_eq!(BackgroundImage::parse(&parsed.css()), Some(parsed), "{css}");
    }
}

#[test]
fn a_first_stop_is_never_read_as_a_radius() {
    // A colour may start with `-` (a role, a platform colour) or carry a
    // length after it: only a number starts a radius.
    for css in [
        "radial-gradient(-exact-system-blue, transparent)",
        "radial-gradient(-exact-system-blue 20px, transparent)",
        "radial-gradient(-exact-platform-color(web color(display-p3 1 0 0), #ff0000), transparent)",
        "radial-gradient(red 20px, blue)",
        "radial-gradient(#fff 10%, #000)",
        "radial-gradient(rgb(0 0 0) 5px, #fff)",
        "radial-gradient(light-dark(#000, #fff), red)",
    ] {
        let g = BackgroundImage::check(css)
            .unwrap_or_else(|e| panic!("{css}: {e}"))
            .gradient()
            .cloned()
            .unwrap();
        assert!(
            matches!(
                g.kind,
                GradientKind::Radial {
                    circle: false,
                    size: RadialSize::Extent(Extent::FarthestCorner),
                    ..
                }
            ),
            "{css}: {:?}",
            g.kind
        );
    }
    for (css, says) in [
        ("radial-gradient(+10px, #000, #fff)", "circle 10px"),
        ("radial-gradient(.5px, #000, #fff)", "circle 0.5px"),
        ("radial-gradient(-.5px 2px, #000, #fff)", "not negative"),
    ] {
        let got = BackgroundImage::check(css).map(|g| g.css());
        let text = match &got {
            Ok(t) => t.as_str(),
            Err(e) => e,
        };
        assert!(text.contains(says), "{css}: {got:?}");
    }
}

#[test]
fn stop_positions_follow_the_css_fix_up() {
    let at = |css: &str| parse(css).stops.iter().map(|s| s.at).collect::<Vec<_>>();
    assert_eq!(
        at("linear-gradient(#000, #111, #222, #333)"),
        [0.0, 100.0 / 3.0, 200.0 / 3.0, 100.0]
    );
    assert_eq!(
        at("linear-gradient(#000 20%, #111, #222 80%)"),
        [20.0, 50.0, 80.0]
    );
    // A position before an earlier one moves up to it: a hard stop.
    assert_eq!(
        at("linear-gradient(#000 60%, #111 30%, #222)"),
        [60.0, 60.0, 100.0]
    );
    let round = BackgroundImage::parse("linear-gradient(#000, #111, #222)").unwrap();
    assert_eq!(BackgroundImage::parse(&round.css()), Some(round));
}

#[test]
fn what_is_not_drawn_is_refused_by_name() {
    for (css, says) in [
        (
            "repeating-radial-gradient(#000, #fff 10%)",
            "repeating-radial-gradient",
        ),
        ("url(a.png)", "image as a background"),
        (
            "linear-gradient(#000, #fff), linear-gradient(#fff, #000), linear-gradient(#000, #fff), linear-gradient(#000, #fff), linear-gradient(#000, #fff)",
            "at most four",
        ),
        ("conic-gradient(from up, #000, #fff)", "`from` takes an angle"),
        ("conic-gradient(#000 10px, #fff)", "percentage or an angle"),
        ("linear-gradient(#000, 30%, #fff)", "colour hints"),
        ("linear-gradient(#000 10em, #fff)", "colour"),
        ("linear-gradient(#000 -10%, #fff 120%)", "0% to 100%"),
        ("linear-gradient(#000)", "at least two"),
        ("linear-gradient (#000, #fff)", "expected none, or linear"),
        ("linear-gradient(red, blurple)", "stop's colour"),
        ("linear-gradient(reddish, blue)", "stop's colour"),
        ("linear-gradient(to middle, #000, #fff)", "side or corner"),
        ("radial-gradient(circle 20%, #000, #fff)", "circle's radius"),
        ("radial-gradient(50%, #000, #fff)", "circle's radius"),
        ("radial-gradient(circle 10px 20px, #000, #fff)", "one radius"),
        ("radial-gradient(ellipse 10px, #000, #fff)", "two radii"),
        ("radial-gradient(10px 20px 30px, #000, #fff)", "starts with"),
        ("radial-gradient(10px ellipse 20px, #000, #fff)", "starts with"),
        ("radial-gradient(10px closest-side, #000, #fff)", "not both"),
        ("radial-gradient(-10px, #000, #fff)", "not negative"),
        ("radial-gradient(2em 1em, #000, #fff)", "other lengths"),
        (
            "radial-gradient(at right 10px top 5px, #000, #fff)",
            "three or four",
        ),
        ("linear-gradient(#000, #fff", "expected none"),
        ("blur(2px)", "expected none"),
    ] {
        let why = BackgroundImage::check(css).unwrap_err();
        assert!(why.contains(says), "{css}: {why}");
        assert_eq!(BackgroundImage::parse(css), None);
    }
    let many = (0..65).map(|_| "#000").collect::<Vec<_>>().join(", ");
    assert!(BackgroundImage::check(&format!("linear-gradient({many})")).is_err());
    // What a computed value's own text already names.
    for (css, says) in [
        (
            "repeating-linear-gradient(0deg,  0 1px, transparent 1px)",
            None,
        ),
        (
            "linear-gradient(#000, #fff), url( )",
            Some("image as a background"),
        ),
        (
            "REPEATING-RADIAL-GRADIENT(#000,  )",
            Some("repeating-radial"),
        ),
        ("linear-gradient(#000, #fff)", None),
        ("linear-gradient(#000, a-url(x))", None),
    ] {
        assert_eq!(
            refused_function(css).map(|why| why.contains(says.unwrap_or("-"))),
            says.map(|_| true),
            "{css}"
        );
    }
}

#[test]
fn a_linear_line_spans_the_box_as_css_draws_it() {
    let line = |css: &str, w: f32, h: f32| match parse(css).geometry(w, h) {
        Geometry::Linear { start, end } => (start, end),
        other => panic!("{other:?}"),
    };
    let (s, e) = line("linear-gradient(#000, #fff)", 200.0, 100.0);
    assert!(
        close(s, (100.0, 0.0)) && close(e, (100.0, 100.0)),
        "{s:?} {e:?}"
    );
    let (s, e) = line("linear-gradient(90deg, #000, #fff)", 200.0, 100.0);
    assert!(
        close(s, (0.0, 50.0)) && close(e, (200.0, 50.0)),
        "{s:?} {e:?}"
    );
    // 45° on a square: the line is the diagonal, corner to corner.
    let (s, e) = line("linear-gradient(45deg, #000, #fff)", 100.0, 100.0);
    assert!(
        close(s, (0.0, 100.0)) && close(e, (100.0, 0.0)),
        "{s:?} {e:?}"
    );
    // `to top right` on a 200×100 box: perpendicular to the other diagonal,
    // so the 50% line passes through the top-left and bottom-right corners.
    let (s, e) = line("linear-gradient(to top right, #000, #fff)", 200.0, 100.0);
    let (dx, dy) = (e.0 - s.0, e.1 - s.1);
    assert!((dx * 200.0 + dy * 100.0).abs() < 1e-2, "{s:?} {e:?}");
    assert!(dx > 0.0 && dy < 0.0);
    // The ends' perpendiculars meet the corners: bottom-left projects to 0.
    let t = |(x, y): (f32, f32)| ((x - s.0) * dx + (y - s.1) * dy) / (dx * dx + dy * dy);
    assert!(t((0.0, 100.0)).abs() < 1e-4 && (t((200.0, 0.0)) - 1.0).abs() < 1e-4);
}

#[test]
fn a_radial_extent_is_measured_from_its_centre() {
    let ellipse = |css: &str| match parse(css).geometry(200.0, 100.0) {
        Geometry::Radial { center, radii } => (center, radii),
        other => panic!("{other:?}"),
    };
    let r2 = std::f32::consts::SQRT_2;
    let (c, r) = ellipse("radial-gradient(#000, #fff)");
    assert!(
        close(c, (100.0, 50.0)) && close(r, (100.0 * r2, 50.0 * r2)),
        "{r:?}"
    );
    let (_, r) = ellipse("radial-gradient(closest-side, #000, #fff)");
    assert!(close(r, (100.0, 50.0)), "{r:?}");
    let (_, r) = ellipse("radial-gradient(circle closest-side, #000, #fff)");
    assert!(close(r, (50.0, 50.0)), "{r:?}");
    let (c, r) = ellipse("radial-gradient(circle farthest-corner at 0 0, #000, #fff)");
    let far = 200f32.hypot(100.0);
    assert!(close(c, (0.0, 0.0)) && close(r, (far, far)), "{r:?}");
    let (c, r) = ellipse("radial-gradient(circle farthest-side at 25% 10px, #000, #fff)");
    assert!(
        close(c, (50.0, 10.0)) && close(r, (150.0, 150.0)),
        "{c:?} {r:?}"
    );
    // Explicit radii: a percentage of the box's side on its own axis.
    let (c, r) = ellipse("radial-gradient(120% 90% at 8% 0%, #000, #fff)");
    assert!(
        close(c, (16.0, 0.0)) && close(r, (240.0, 90.0)),
        "{c:?} {r:?}"
    );
    let (_, r) = ellipse("radial-gradient(circle 30px, #000, #fff)");
    assert!(close(r, (30.0, 30.0)), "{r:?}");
}

#[test]
fn scheme_aware_stops_resolve_per_appearance() {
    let g = parse("linear-gradient(light-dark(#fff, #000), transparent)");
    assert!(g.is_scheme_aware());
    assert_eq!(g.resolved(false)[0], (0.0, Color::WHITE));
    assert_eq!(g.resolved(true)[0], (0.0, Color::BLACK));
    assert!(!parse("linear-gradient(#fff, #000)").is_scheme_aware());
}

#[test]
fn resolved_stops_run_from_zero_to_one() {
    let red = Color::rgba(255, 0, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    assert_eq!(
        parse("linear-gradient(90deg, #f00 50%, #00f 50%)").resolved(false),
        [(0.0, red), (0.5, red), (0.5, blue), (1.0, blue)]
    );
}

#[test]
fn generated_patch_codec_round_trips_and_refuses_bad_wire_data() {
    let mut style = StyleProps::default();
    style
        .set_dynamic(
            StyleId::BackgroundImage,
            &StyleValue::Text(
                "linear-gradient(to top, light-dark(#fff, #000), transparent 30%)".into(),
            ),
        )
        .unwrap();
    let mut bytes = Writer::new();
    style.encode_patch(&mut bytes);
    assert_eq!(
        StyleProps::decode_patch(&mut Reader::new(bytes.as_slice())).unwrap(),
        style
    );
    assert!(!StyleId::BackgroundImage.affects_layout());
    let mut bad = Writer::new();
    bad.style_mask(StyleMask::of(StyleId::BackgroundImage));
    bad.style_mask(StyleMask::EMPTY);
    bad.string("repeating-conic-gradient(#000, #fff)");
    assert_eq!(
        StyleProps::decode_patch(&mut Reader::new(bad.as_slice())),
        Err(DecodeError::BadBackgroundImage)
    );
}

/// LLP 1077 D5: `conic-gradient()` from an angle at a position, stops in
/// percentages or angles; and up to four layers, the first on top.
#[test]
fn conic_gradients_and_layers_parse_and_round_trip() {
    let image = BackgroundImage::check(
        "conic-gradient(from 90deg at 25% 10px, #f00, #00f 90deg, #0f0 0.5turn), linear-gradient(#000, #fff)",
    )
    .unwrap();
    assert_eq!(image.layers().len(), 2);
    let conic = &image.layers()[0];
    assert_eq!(
        conic.kind,
        GradientKind::Conic {
            from: 90.0,
            at: [Length::Percent(25.0), Length::Px(10.0)]
        }
    );
    assert_eq!(
        conic.stops.iter().map(|s| s.at).collect::<Vec<_>>(),
        [0.0, 25.0, 50.0]
    );
    assert_eq!(
        image.css(),
        "conic-gradient(from 90deg at 25% 10px, #ff0000ff 0%, #0000ffff 25%, #00ff00ff 50%), linear-gradient(180deg, #000000ff 0%, #ffffffff 100%)"
    );
    assert_eq!(BackgroundImage::check(&image.css()).unwrap(), image);
    assert_eq!(
        conic.geometry(200.0, 100.0),
        Geometry::Conic {
            center: (50.0, 10.0),
            from: 90.0
        }
    );
    let plain = BackgroundImage::check("conic-gradient(#000, #fff)").unwrap();
    assert_eq!(
        plain.gradient().unwrap().kind,
        GradientKind::Conic {
            from: 0.0,
            at: [Length::Percent(50.0); 2]
        }
    );
    assert!(BackgroundImage::check_mask(
        "linear-gradient(#000, #fff), linear-gradient(#fff, #000)"
    )
    .is_err());
    assert!(BackgroundImage::check_mask("conic-gradient(#000, #fff)").is_ok());
}

/// LLP 1100 D2.
#[test]
fn a_gradient_interpolates_in_the_space_css_says() {
    let g = |css: &str| {
        BackgroundImage::check(css)
            .unwrap()
            .gradient()
            .unwrap()
            .clone()
    };
    // Legacy colours: unsampled.
    let legacy = g("linear-gradient(#ff0000, #0000ff)");
    assert_eq!(legacy.interpolation(false), None);
    assert_eq!(legacy.resolved(false).len(), 2);
    let written = g("linear-gradient(to right in oklch longer hue, red, blue)");
    assert_eq!(
        written.css(),
        "linear-gradient(90deg in oklch longer hue, #ff0000ff 0%, #0000ffff 100%)"
    );
    assert_eq!(
        BackgroundImage::check(&written.css())
            .unwrap()
            .gradient()
            .unwrap(),
        &written,
        "the text round-trips"
    );
    let alone = g("radial-gradient(in display-p3, red, blue)");
    assert_eq!(alone.css(), "radial-gradient(ellipse farthest-corner at 50% 50% in display-p3, #ff0000ff 0%, #0000ffff 100%)");
    // A modern stop: Oklab, sampled, unclipped.
    let wide = g("linear-gradient(color(display-p3 1 0 0), color(display-p3 0 0 1))");
    assert_eq!(
        wide.interpolation(false),
        Some(exact_color::Interpolation::OKLAB)
    );
    let ramp = wide.interpolated(false).unwrap();
    assert_eq!(ramp.len(), 17);
    assert!(
        ramp[0].1[0] > 1.0,
        "P3 red is outside sRGB: {:?}",
        ramp[0].1
    );
    // Oklab's midpoint of red and blue is lighter than sRGB's.
    let mid_ok = g("linear-gradient(in oklab, red, blue)").resolved(false)[8].1;
    let mid_srgb = g("linear-gradient(in srgb, red, blue)").resolved(false)[8].1;
    let lum = |c: Color| c.r() as u32 + c.g() as u32 + c.b() as u32;
    assert!(lum(mid_ok) > lum(mid_srgb), "{mid_ok:?} vs {mid_srgb:?}");
    for (css, says) in [
        (
            "linear-gradient(in cmyk, red, blue)",
            "`in` names a color space",
        ),
        (
            "linear-gradient(red in oklab, blue)",
            "before the first color stop",
        ),
    ] {
        let why = BackgroundImage::check(css).unwrap_err();
        assert!(why.contains(says), "{css}: {why}");
    }
}

#[test]
fn equal_stops_with_longer_hue_traverse_the_circle() {
    let image = BackgroundImage::parse(
        "linear-gradient(in oklch longer hue, oklch(0.7 0.1 30), oklch(0.7 0.1 30))",
    )
    .unwrap();
    let g = image.gradient().unwrap();
    let ramp = g.interpolated(false).unwrap();
    assert_eq!(ramp.len(), 17);
    assert!((ramp[8].1[0] - ramp[0].1[0]).abs() > 0.1);
}

#[test]
fn light_dark_interpolation_uses_the_resolved_half() {
    let image =
        BackgroundImage::parse("linear-gradient(light-dark(red, color(display-p3 1 0 0)), blue)")
            .unwrap();
    let g = image.gradient().unwrap();
    assert_eq!(g.interpolation(false), None);
    assert_eq!(
        g.interpolation(true),
        Some(exact_color::Interpolation::OKLAB)
    );
    assert!(g.interpolated(false).is_none());
    assert!(g.interpolated(true).is_some());
}

#[test]
fn repeating_hatch_and_length_stops_round_trip() {
    for css in [
        "repeating-linear-gradient(-45deg, transparent 0 4.243px, #e6e6e6 4.243px 5.657px)",
        "linear-gradient(-45deg, transparent 0px 4.243px, #e6e6e6 4.243px 5.657px)",
        "linear-gradient(to right, red 10px, green, blue 75%)",
    ] {
        let image = BackgroundImage::check(css).unwrap_or_else(|why| panic!("{css}: {why}"));
        assert_eq!(BackgroundImage::check(&image.wire()).unwrap(), image);
    }
}

#[test]
fn length_fix_up_uses_the_painted_size_and_repetition_keeps_its_period() {
    let hatch = BackgroundImage::parse(
        "repeating-linear-gradient(-45deg, transparent 0 4.243px, #e6e6e6 4.243px 5.657px)",
    )
    .unwrap();
    let (ramp, _) = hatch.gradient().unwrap().placed(100.0, 70.0, false);
    for pair in ramp.stops.chunks_exact(4).collect::<Vec<_>>().windows(2) {
        assert_eq!(pair[0][3].at, pair[1][0].at);
    }
    assert!(ramp.stops.windows(2).all(|pair| pair[0].at <= pair[1].at));
    let gradient = parse("linear-gradient(to right, red 20px, green, blue 80%)");
    for (width, expected) in [(100.0, [20.0, 50.0, 80.0]), (200.0, [10.0, 45.0, 80.0])] {
        let (ramp, _) = gradient.placed(width, 50.0, false);
        assert_eq!(
            ramp.stops.iter().map(|s| s.at).collect::<Vec<_>>(),
            expected
        );
    }
    let gradient = parse("repeating-linear-gradient(90deg, black 2px 4px, white 4px 10px)");
    let (ramp, geometry) = gradient.placed(100.0, 50.0, false);
    let Geometry::Linear { start, end } = geometry else {
        panic!()
    };
    let positions: Vec<_> = ramp
        .stops
        .iter()
        .map(|s| start.0 + (end.0 - start.0) * s.at / 100.0)
        .collect();
    assert!(positions
        .windows(5)
        .step_by(4)
        .all(|s| (s[4] - s[0] - 8.0).abs() < 0.0001));
    assert!(positions[0] <= 0.0 && *positions.last().unwrap() >= 100.0);
}

#[test]
fn zero_period_repetition_matches_chromes_last_stop() {
    // Chrome 155, exact2 scripts/fixtures/gradients.web.png: blue, blue, white.
    for (stops, expected) in [
        ("red 0px, blue 0px", Color::rgba(0, 0, 255, 255)),
        ("red 0px, lime 0px, blue 0px", Color::rgba(0, 0, 255, 255)),
        (
            "red 0px, lime 0px, blue 0px, white 0px",
            Color::rgba(255, 255, 255, 255),
        ),
    ] {
        let (solid, _) = parse(&format!("repeating-linear-gradient(to right, {stops})"))
            .placed(100.0, 70.0, false);
        assert_eq!(
            solid.resolved(false),
            vec![(0.0, expected), (1.0, expected)],
            "{stops}"
        );
    }
}

#[test]
fn a_gradient_read_through_its_captured_values_resolves_as_through_the_table() {
    use crate::style::wide::Values;
    let image = BackgroundImage::parse(
        "linear-gradient(90deg in hsl, color(srgb 0.5001 0.5 0.5), light-dark(#0000ff, oklch(0.5 0.1 300)))",
    )
    .unwrap();
    let g = image.gradient().unwrap();
    let values = Values::of(g.stops.iter().map(|s| s.color));
    let read = |id| values.get(id);
    for dark in [false, true] {
        assert_eq!(g.resolved_with(dark, &read), g.resolved(dark));
        assert_eq!(
            g.placed_with(200.0, 20.0, dark, &read)
                .0
                .resolved_with(dark, &read),
            g.resolved(dark)
        );
    }
}

/// A component missing at one end of a segment is the other end's along the
/// whole segment, its end included (CSS Color 4 §12.4), and a stop with one
/// is two colours where two segments meet; missing from both, it is 0.
#[test]
fn a_missing_component_is_the_other_ends_along_the_whole_segment() {
    let ramp = |css: &str| parse(css).interpolated(false).unwrap();
    for (_, c, a) in ramp("linear-gradient(in srgb, color(srgb none 0 0), color(srgb 1 0 0))") {
        assert_eq!((c, a), ([1.0, 0.0, 0.0], 1.0), "no fade from black");
    }
    for (_, _, a) in
        ramp("linear-gradient(in srgb, color(srgb 1 0 0 / none), color(srgb 0 0 1 / 0.5))")
    {
        assert!((a - 0.5).abs() < 1e-12, "{a}");
    }
    // Red, then a red-less stop between red and blue: red up to it, black after.
    let r = ramp(
        "linear-gradient(in srgb, color(srgb 1 0 0), color(srgb none 0 0) 50%, color(srgb 0 0 1))",
    );
    let at_half: Vec<[f64; 3]> = r.iter().filter(|s| s.0 == 0.5).map(|s| s.1).collect();
    assert_eq!(at_half, [[1.0, 0.0, 0.0], [0.0, 0.0, 0.0]]);
    assert!(r
        .iter()
        .filter(|s| s.0 < 0.5)
        .all(|s| s.1 == [1.0, 0.0, 0.0]));
    // An inset end stop extends the colour it has in the segment it ends,
    // not its `none` as 0: each of these is solid red (CSS Images 4 §3.5.2).
    // Chrome 157 draws the first fading from black over 0–25%, which is not
    // the first stop's colour.
    for css in [
        "linear-gradient(in srgb, color(srgb none 0 0) 25%, red 100%)",
        "linear-gradient(in srgb, red 0%, color(srgb none 0 0) 75%)",
        "linear-gradient(in srgb, color(srgb none 0 0) 25%, red 75%)",
    ] {
        let r = ramp(css);
        assert_eq!((r[0].0, r[r.len() - 1].0), (0.0, 1.0), "{css}");
        for (at, c, a) in r {
            assert_eq!((c, a), ([1.0, 0.0, 0.0], 1.0), "{css} at {at}");
        }
    }
    // Missing from both ends: 0, not what a conversion made of it.
    for (_, c, _) in
        ramp("linear-gradient(in display-p3, color(srgb none 1 0), color(display-p3 none 0 1))")
    {
        let p3 = exact_color::MixSpace::DisplayP3.from_linear_srgb(c);
        assert!(p3[0].abs() < 1e-9, "{p3:?}");
    }
}

/// `rgb()`, `hsl()` and `hwb()` stops interpolate as written: a gray's hsl
/// hue is its own, a `none` takes the other end's (legacy colours in sRGB),
/// and the text reads back the same gradient. Chrome 156: `color-mix(in hsl,
/// hsl(30 0% 50%), hsl(120 50% 50%))` is `color(srgb 0.5625 0.625 0.375)`.
#[test]
fn legacy_stops_interpolate_as_written() {
    let g = parse("linear-gradient(in hsl, hsl(30 0% 50%), hsl(120 50% 50%))");
    let mid = g.interpolated(false).unwrap()[8].1;
    let srgb = exact_color::MixSpace::Srgb.from_linear_srgb(mid);
    for (got, want) in srgb.iter().zip([0.5625, 0.625, 0.375]) {
        assert!((got - want).abs() < 1e-6, "{srgb:?}");
    }
    assert!(g.css().contains("hsl(30 0% 50%)"), "{}", g.css());
    assert_eq!(&parse(&g.css()), &g, "the text round-trips");
    let none = parse("linear-gradient(rgb(none 0 0), white)");
    assert_eq!(
        none.interpolation(false).map(|i| i.space),
        Some(exact_color::MixSpace::Srgb)
    );
    let ramp = none.interpolated(false).unwrap();
    assert_eq!(ramp[0].1, [1.0, 0.0, 0.0]);
    // So are a `light-dark()`'s halves, in either appearance: solid red, as
    // Chrome 157 draws it, not a fade from black.
    let pair = parse("linear-gradient(in srgb, light-dark(rgb(none 0 0), rgb(none 0 0)), red)");
    assert!(pair.css().contains("rgb(none 0 0)"), "{}", pair.css());
    for dark in [false, true] {
        for (at, c, _) in pair.interpolated(dark).unwrap() {
            assert_eq!(c, [1.0, 0.0, 0.0], "dark {dark} at {at}");
        }
    }
    // Its bytes are all a hex or a whole rgb() says: unsampled, as before.
    assert_eq!(
        parse("linear-gradient(rgb(255 0 0), #00f)").interpolation(false),
        None
    );
}

/// CSS Syntax 3 §4.3.13 requires a digit after the decimal point.
/// Check unitless zero and the sign of a radius before rounding to f32.
#[test]
fn a_gradient_number_is_a_css_number() {
    for bad in [
        "linear-gradient(5.deg, red, blue)",
        "linear-gradient(0., red, blue)",
        "linear-gradient(1e-50, red, blue)",
        "linear-gradient(red 5.%, blue)",
        "linear-gradient(red 5.px, blue)",
        "linear-gradient(red 5.e1%, blue)",
        "linear-gradient(red 0., blue)",
        "linear-gradient(red 1e-50, blue)",
        "conic-gradient(from 5.deg, red, blue)",
        "conic-gradient(red 5.deg, blue)",
        "conic-gradient(red 5.%, blue)",
        "radial-gradient(circle 5.px, red, blue)",
        "radial-gradient(circle 1e-50, red, blue)",
        "radial-gradient(circle -1e-50px, red, blue)",
        "radial-gradient(ellipse 50% -1e-50%, red, blue)",
        "radial-gradient(at 5.px 0px, red, blue)",
        "radial-gradient(at 5.% 0%, red, blue)",
        "radial-gradient(at 0. 0, red, blue)",
        "radial-gradient(at 1e-50 0, red, blue)",
    ] {
        assert!(BackgroundImage::check(bad).is_err(), "{bad}");
    }
    for good in [
        "linear-gradient(5.5deg, red, blue)",
        "linear-gradient(1e-50deg, red, blue)",
        "linear-gradient(-0, red, blue)",
        "linear-gradient(0.0, red, blue)",
        "linear-gradient(0e+99, red, blue)",
        "linear-gradient(red .5%, blue)",
        "linear-gradient(red +5e0px, blue)",
        "linear-gradient(red 0, blue)",
        "conic-gradient(red 5.5deg, blue)",
        "radial-gradient(circle 5.5px at .5px 0, red, blue)",
        "radial-gradient(circle -0px at -1e-50% 0, red, blue)",
    ] {
        assert!(BackgroundImage::check(good).is_ok(), "{good}");
    }
}
