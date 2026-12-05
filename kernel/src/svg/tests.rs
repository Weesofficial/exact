use super::*;
use crate::generated::PropId;
use crate::props::{PropList, PropValue};
use crate::StyleProps;

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} != {b}");
}

#[test]
fn path_data_covers_every_command() {
    let p = parse_d("M10 20 L30 20 H40 V50 h-10 v-10 l5 5 Z");
    assert_eq!(
        p.0,
        vec![
            Seg::Move(10.0, 20.0),
            Seg::Line(30.0, 20.0),
            Seg::Line(40.0, 20.0),
            Seg::Line(40.0, 50.0),
            Seg::Line(30.0, 50.0),
            Seg::Line(30.0, 40.0),
            Seg::Line(35.0, 45.0),
            Seg::Close,
        ]
    );
    // Implicit repeats: pairs after M are lines; after m, relative lines.
    let q = parse_d("m1 1 2 2 3 3");
    assert_eq!(
        q.0,
        vec![
            Seg::Move(1.0, 1.0),
            Seg::Line(3.0, 3.0),
            Seg::Line(6.0, 6.0)
        ]
    );
    // Numbers without separators, as SVG allows: `0.5.5` is two numbers.
    let r = parse_d("M0.5.5L-1-1");
    assert_eq!(r.0, vec![Seg::Move(0.5, 0.5), Seg::Line(-1.0, -1.0)]);
    // S reflects the previous control point; T the previous quad's.
    let s = parse_d("M0 0 C0 10 10 10 10 0 S20 -10 20 0");
    assert_eq!(s.0[2], Seg::Cubic(10.0, -10.0, 20.0, -10.0, 20.0, 0.0));
    let t = parse_d("M0 0 Q5 10 10 0 T20 0");
    assert!(matches!(t.0[2], Seg::Cubic(..)));
    // A quadratic is an exact cubic: the curve's midpoint is (5, 5).
    let Seg::Cubic(x1, y1, x2, y2, ..) = t.0[1] else {
        panic!()
    };
    let mid_y = 0.125 * 0.0 + 0.375 * y1 + 0.375 * y2 + 0.125 * 0.0;
    close(mid_y as f64, 5.0, 1e-5);
    close((0.375 * x1 + 0.375 * x2 + 0.125 * 10.0) as f64, 5.0, 1e-5);
}

#[test]
fn errors_render_up_to_the_last_good_segment() {
    assert_eq!(parse_d("M0 0 L10 10 L20 x L30 30").0.len(), 2);
    assert!(
        parse_d("L10 10").0.is_empty(),
        "a path must start with a move"
    );
    assert_eq!(parse_d("M0 0 L10").0.len(), 1);
    assert_eq!(parse_d("M5 5 L10 5 Z L x").0.len(), 3);
    // Drawing after a close starts again at the subpath's start.
    let p = parse_d("M5 5 L10 5 Z L5 10");
    assert_eq!(p.0[3], Seg::Move(5.0, 5.0));
}

#[test]
fn a_close_cannot_repeat_implicitly() {
    for d in ["M0 0 Z 1", "M0 0 z 1", "M0 0Z1 M20 20L30 30"] {
        let (path, ends) = super::path::parse_d_commands(d);
        assert_eq!(path.0, [Seg::Move(0.0, 0.0), Seg::Close], "{d}");
        assert_eq!(ends, [1, 2], "{d}");
        assert!(parse_d_whole(d).is_none(), "{d}");
    }
    assert_eq!(parse_d("M0 0ZZ").0, [Seg::Move(0.0, 0.0), Seg::Close]);
    assert!(parse_d_whole("M0 0Z M1 1L2 2").is_some());
}

#[test]
fn arcs_become_cubics_on_the_ellipse() {
    // A half circle of radius 10 from (0,0) to (20,0).
    let p = parse_d("M0 0 A10 10 0 0 1 20 0");
    assert_eq!(p.0.len(), 3, "180° is two quarter cubics");
    // Cubic quarters run 0.014% long; Skia's conics are exact. 0.004 units here.
    close(p.length(), std::f64::consts::PI * 10.0, 0.01);
    // Flags packed without separators; radii scaled up when too small.
    let q = parse_d("M0 0a1 1 0 0020 0");
    close(q.length(), std::f64::consts::PI * 10.0, 0.01);
    // A zero radius is a line.
    assert_eq!(parse_d("M0 0 A0 5 0 0 1 10 0").0[1], Seg::Line(10.0, 0.0));
}

fn coordinates(path: &Path) -> Vec<f32> {
    let mut all = Vec::new();
    for seg in &path.0 {
        match *seg {
            Seg::Move(x, y) | Seg::Line(x, y) => all.extend([x, y]),
            Seg::Cubic(x1, y1, x2, y2, x, y) => all.extend([x1, y1, x2, y2, x, y]),
            Seg::Close => {}
        }
    }
    all
}

#[test]
fn an_arc_scaled_too_far_draws_a_line() {
    for (d, end) in [
        // One radius is near zero, and spanning the ends scales the other
        // past `f32`: in the first to 10 × 50 / 1e-40.
        ("M0 0 A1e-40 10 0 0 1 100 0", Seg::Line(100.0, 0.0)),
        ("M0 0 A10 1e-40 0 0 1 0 100", Seg::Line(0.0, 100.0)),
        ("M0 0 A1e-40 10 30 1 0 100 0", Seg::Line(100.0, 0.0)),
        // A radius written past the range, scaled to 1e29.
        ("M0 0 A1e-20 2e7 0 0 1 100 0", Seg::Line(100.0, 0.0)),
        // 10 × 50 / 0.000029 is 17,241,379: outside ±2^24, and more than
        // 2^24 past the 150 the ends reach, 50 from the centre and 100 from
        // the origin.
        ("M0 0 A0.000029 10 0 0 1 100 0", Seg::Line(100.0, 0.0)),
    ] {
        assert_eq!(parse_d(d).0, [Seg::Move(0.0, 0.0), end], "{d}");
    }
    // 10 × 50 / 0.00003 is 16,666,667, inside it: the half ellipse draws.
    let tall = parse_d("M0 0 A0.00003 10 0 0 1 100 0");
    assert_eq!(tall.0.len(), 3);
    let (_, top, _, _) = tall.bounds().unwrap();
    close(top as f64, -500.0 / 0.00003, 4.0);
    for d in [
        // Outside ±2^24 and no further than the ends reach: a circle on its
        // chord, and an ellipse twice as tall.
        "M0 0 A1 1 0 0 1 40000000 0",
        "M0 0 A1 2 0 0 1 100000000 0",
        // Scaled to 19,798,990, past the 19,191,430 its ends allow, and
        // inside ±2^24 at 45°.
        "M-1000000 -1000000 A1 14 45 0 1 1000000 1000000",
    ] {
        assert_eq!(parse_d(d).0.len(), 3, "{d}");
    }
}

#[test]
fn a_moving_arc_stays_drawable_as_its_radius_passes_through_zero() {
    // The ends reach 50 from the centre and 100 from the origin.
    let reach = exact_motion::PathValue::LIMIT as f32 + 150.0;
    let samples = [0.0, 1e-10, 0.25, 0.5 - 1e-9, 0.5, 0.5 + 1e-12, 0.75, 1.0];
    for (from, to, curved) in [
        // `rx` runs from 5 through 0 to -5, which draws as 5 does.
        (
            "M0 0A5 10 0 0 1 100 0",
            "M0 0A-5 10 0 0 1 100 0",
            &[0.0, 1e-10, 0.25, 0.75, 1.0][..],
        ),
        // `rx` runs from 0 to 1e-30: at 1e-10 it scales `ry` past `f32`.
        ("M0 0A0 10 0 0 1 100 0", "M0 0A1e-30 10 0 0 1 100 0", &[]),
    ] {
        let (from, to) = (parse_d_motion(from).unwrap(), parse_d_motion(to).unwrap());
        for progress in samples {
            let d = from.lerp(&to, progress).to_d();
            let path = parse_d(&d);
            if curved.contains(&progress) {
                assert!(
                    matches!(path.0[..], [Seg::Move(..), Seg::Cubic(..), Seg::Cubic(..)]),
                    "{d}: {path:?}"
                );
            } else {
                assert_eq!(path.0, [Seg::Move(0.0, 0.0), Seg::Line(100.0, 0.0)], "{d}");
            }
            assert!(
                coordinates(&path).iter().all(|v| v.abs() <= reach),
                "{d}: {path:?}"
            );
        }
    }
}

#[test]
fn a_coordinate_f32_cannot_hold_ends_the_path() {
    for (d, kept) in [
        // A relative sum.
        ("M3e38 0 l3e38 0 L1 1", 1),
        // After a close, with the move that would have restarted the subpath.
        ("M3e38 0 Z l3e38 0", 2),
        // A smooth command's reflected control point.
        ("M0 0 C0 0 -3e38 0 3e38 0 S1 1 2 2 L3 3", 2),
        // An arc's far side.
        ("M3e38 3e38 A3e38 3e38 0 1 1 3e38 2.9e38 L1 1", 1),
    ] {
        let path = parse_d(d);
        assert_eq!(path.0.len(), kept, "{d}: {path:?}");
        assert!(coordinates(&path).iter().all(|v| v.is_finite()), "{d}");
        assert!(parse_d_whole(d).is_none(), "{d}");
    }
    // Points `f32` holds draw, though twice a coordinate or a difference of
    // two is past it.
    for d in [
        "M0 0 C0 0 3e38 0 3e38 0 S1 1 2 2",
        "M-3e38 0 Q3e38 0 0 0 T3e38 0",
    ] {
        let path = parse_d_whole(d).unwrap();
        assert_eq!(path.0.len(), 3, "{d}");
        assert!(coordinates(&path).iter().all(|v| v.is_finite()), "{d}");
    }
}

#[test]
fn lengths_of_lines_polylines_and_circles() {
    let pts = parse_points("0,0 3,4 3 10, 99");
    assert_eq!(
        pts,
        vec![(0.0, 0.0), (3.0, 4.0), (3.0, 10.0)],
        "an odd trailing number is dropped"
    );
    close(Path::polyline(&pts, false).length(), 11.0, 1e-9);
    close(
        Path::polyline(&pts, true).length(),
        11.0 + 109f64.sqrt(),
        1e-5,
    );
    let c = shape::circle(0.0, 0.0, 10.0).unwrap();
    // Four cubic quarters: within 0.03% of 2πr, as every browser's is.
    close(c.length(), std::f64::consts::TAU * 10.0, 0.02);
    assert_eq!(
        c.0[0],
        Seg::Move(10.0, 0.0),
        "a circle starts at (cx + r, cy)"
    );
    assert!(shape::circle(0.0, 0.0, 0.0).is_none());
}

#[test]
fn geometry_reads_the_node() {
    let mut props = PropList::default();
    props.set(PropId::Points, PropValue::Str("0,32 48,0 96,16".into()));
    let style = StyleProps::default();
    let vp = Viewport {
        env: &crate::Env::default(),
        width: 100.0,
        height: 50.0,
    };
    let p = geometry(crate::NodeType::SvgPolyline, &props, &style, vp).unwrap();
    assert_eq!(p.0.len(), 3);
    props.set(PropId::PathLength, PropValue::Float(1.0));
    close(dash_scale(&p, &props) as f64, p.length(), 1e-4);
    let rect = PropList::default();
    let mut rs = StyleProps::default();
    rs.rx = crate::Dimension::Points(4.0);
    rs.width = crate::Dimension::Points(20.0);
    rs.height = crate::Dimension::Points(6.0);
    let r = geometry(crate::NodeType::SvgRect, &rect, &rs, vp).unwrap();
    // ry takes rx (auto), and is clamped to half the height.
    assert_eq!(r.0[0], Seg::Move(4.0, 0.0));
    assert_eq!(
        r.0[2],
        Seg::Cubic(
            4.0 + 4.0 * 0.552_284_8 - 4.0 + 16.0,
            0.0,
            20.0,
            3.0 - 3.0 * 0.552_284_8,
            20.0,
            3.0
        )
    );
}

#[test]
fn the_view_box_equations() {
    let vb = Some(ViewBox {
        x: 0.0,
        y: 0.0,
        width: 96.0,
        height: 32.0,
    });
    assert_eq!(
        view_box_transform(vb, None, 96.0, 32.0),
        Some([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    );
    // meet: the smaller scale, centred.
    assert_eq!(
        view_box_transform(vb, None, 192.0, 32.0),
        Some([1.0, 0.0, 0.0, 1.0, 48.0, 0.0])
    );
    assert_eq!(
        view_box_transform(vb, Some("xMinYMin meet"), 192.0, 32.0),
        Some([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    );
    assert_eq!(
        view_box_transform(vb, Some("xMaxYMid slice"), 192.0, 32.0),
        Some([2.0, 0.0, 0.0, 2.0, 0.0, -16.0])
    );
    assert_eq!(
        view_box_transform(vb, Some("none"), 192.0, 16.0),
        Some([2.0, 0.0, 0.0, 0.5, 0.0, 0.0])
    );
    let offset = Some(ViewBox {
        x: 10.0,
        y: 10.0,
        width: 10.0,
        height: 10.0,
    });
    assert_eq!(
        view_box_transform(offset, None, 20.0, 20.0),
        Some([2.0, 0.0, 0.0, 2.0, -20.0, -20.0])
    );
    assert_eq!(
        view_box_transform(
            Some(ViewBox {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 5.0
            }),
            None,
            5.0,
            5.0
        ),
        None
    );
    let mut props = PropList::default();
    props.set(PropId::ViewBox, PropValue::Str("0, 0 96 32".into()));
    assert_eq!(view_box(&props), vb);
    props.set(PropId::ViewBox, PropValue::Str("0 0 -1 32".into()));
    assert_eq!(view_box(&props), None, "a negative size invalidates it");
}

#[test]
fn an_invalid_preserve_aspect_ratio_is_the_default() {
    // A 10 × 10 view box in 80 × 40: `xMidYMid meet` scales by 4 and centres
    // (Chrome 156's `getCTM()` for each of these values).
    let vb = Some(ViewBox {
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
    });
    let default = Some([4.0, 0.0, 0.0, 4.0, 20.0, 0.0]);
    for value in [
        "foo",
        "xmaxymax",
        "xMaxYMax slice extra",
        "xMaxYMax meetx",
        "xMaxYMaxx",
        "",
    ] {
        assert_eq!(
            view_box_transform(vb, Some(value), 80.0, 40.0),
            default,
            "{value:?}"
        );
    }
    assert_eq!(
        view_box_transform(vb, Some(" xMaxYMax  slice "), 80.0, 40.0),
        Some([8.0, 0.0, 0.0, 8.0, 0.0, -40.0]),
        "white space around a valid value"
    );
}

#[test]
fn paint_and_dasharray_grammar() {
    assert_eq!(Paint::parse("none"), Some(Paint::None));
    assert_eq!(Paint::parse("currentColor"), Some(Paint::CurrentColor));
    assert_eq!(Paint::parse("#16a34a").unwrap().css(), "#16a34aff");
    assert_eq!(Paint::parse("url(#g)").unwrap().css(), "url(#g)");
    assert_eq!(
        Paint::parse("url('#g') none").unwrap().css(),
        "url(#g) none"
    );
    assert!(
        Paint::parse("url(other.svg#g)").is_none(),
        "external references are refused"
    );
    assert!(
        Paint::parse("日本語").is_none(),
        "a multibyte value is refused, not split mid-character"
    );
    assert_eq!(Paint::parse(&Paint::BLACK.css()), Some(Paint::BLACK));
    assert_eq!(DashArray::parse("none"), Some(DashArray::default()));
    assert_eq!(DashArray::parse("1, 2px 3").unwrap().0, vec![1.0, 2.0, 3.0]);
    assert!(DashArray::parse("1 -2").is_none());
    assert_eq!(
        DashArray::parse("1 2 3").unwrap().pattern(2.0),
        vec![2.0, 4.0, 6.0, 2.0, 4.0, 6.0]
    );
    assert!(
        DashArray::parse("0 0").unwrap().pattern(1.0).is_empty(),
        "a zero sum is solid"
    );
    assert_eq!(
        DashArray::parse("1 2").unwrap().pattern(0.0),
        vec![0.0, 0.0],
        "a zero scale does not establish zero-length geometry"
    );
    assert_eq!(
        DashArray::parse("1e-30").unwrap().pattern(1e-30),
        vec![0.0, 0.0],
        "underflow must retain the pattern for dash budgeting"
    );
    assert_eq!(
        DashArray::parse("0 2").unwrap().pattern(0.5),
        vec![0.0, 1.0],
        "an individual zero dash does not make a pattern solid"
    );
    assert_eq!(DashArray::parse("1").unwrap().css(), "1");
}

#[test]
fn lengths_take_units_and_percentages() {
    use super::length::Length;
    assert_eq!(Length::parse("12"), Some(Length::Units(12.0)));
    assert_eq!(Length::parse("12px"), Some(Length::Units(12.0)));
    assert_eq!(Length::parse("1in"), Some(Length::Units(96.0)));
    assert_eq!(Length::parse("72pt"), Some(Length::Units(96.0)));
    assert_eq!(Length::parse("1pc"), Some(Length::Units(16.0)));
    close(
        Length::parse("2.54cm").unwrap().resolve(0.0) as f64,
        96.0,
        1e-3,
    );
    assert_eq!(Length::parse("1e1"), Some(Length::Units(10.0)));
    assert_eq!(Length::parse("50%"), Some(Length::Percent(50.0)));
    assert_eq!(Length::Percent(50.0).resolve(30.0), 15.0);
    // Font-relative and viewport units wait for a consumer (LLP 1055.000 D4).
    // A unit or `%` follows its number with no space (CSS Values 4 §6).
    for refused in ["2em", "1ex", "3vw", "px", "", "3 px", "50 %", "3\tin"] {
        assert_eq!(Length::parse(refused), None, "{refused}");
    }
}

#[test]
fn transform_lists_read_both_grammars() {
    use super::transform::{TransformFn, TransformList, TransformOrigin};
    let svg = TransformList::parse("rotate(30 10 10), translate(5,2)scale(2)").unwrap();
    assert_eq!(
        svg.0,
        vec![
            TransformFn::Rotate(30.0, 10.0, 10.0),
            TransformFn::Translate(5.0, 2.0),
            TransformFn::Scale(2.0, 2.0)
        ]
    );
    let css = TransformList::parse("rotate(0.5turn) translateX(4px) skew(10deg, 1grad)").unwrap();
    assert_eq!(css.0[0], TransformFn::Rotate(180.0, 0.0, 0.0));
    assert_eq!(css.0[1], TransformFn::Translate(4.0, 0.0));
    assert_eq!(css.0[2], TransformFn::Skew(10.0, 0.9));
    // The web host emits CSS: a centred rotate is its three functions.
    assert_eq!(
        TransformList::parse("rotate(30 10 10)").unwrap().css(),
        "translate(10px, 10px) rotate(30deg) translate(-10px, -10px)"
    );
    assert_eq!(TransformList::parse("none").unwrap().css(), "none");
    // CSS units are ASCII case-insensitive, like the function names.
    let upper = "ROTATE(45DEG) translateX(10PX) skew(1GRAD) rotate(0.5TURN) rotate(1RAD)";
    let lower = "rotate(45deg) translatex(10px) skew(1grad) rotate(0.5turn) rotate(1rad)";
    assert_eq!(TransformList::parse(upper), TransformList::parse(lower));
    assert!(TransformList::parse(upper).is_some());
    assert_eq!(
        TransformList::parse("translate(10PX, 2Px) rotate(45Deg)")
            .unwrap()
            .css(),
        "translate(10px, 2px) rotate(45deg)"
    );
    for bad in [
        "rotate(1 2)",
        "translate(10%)",
        "spin(3)",
        "matrix(1 2 3)",
        "rotate(4",
    ] {
        assert!(TransformList::parse(bad).is_none(), "{bad}");
    }
    let o = |t: &str| TransformOrigin::parse(t).map(|o| o.point((0.0, 0.0, 100.0, 50.0)));
    assert_eq!(o("center"), Some((50.0, 25.0)));
    assert_eq!(o("top left"), Some((0.0, 0.0)));
    assert_eq!(o("bottom"), Some((50.0, 50.0)));
    assert_eq!(o("10px 20%"), Some((10.0, 10.0)));
    assert_eq!(o("right 5 0"), Some((100.0, 5.0)));
    assert_eq!(o("left right"), None);
}

#[test]
fn a_filter_chain_reaches_as_far_as_its_primitives_read() {
    use crate::svg::filter::{Filter, Input, Op, Primitive};
    let p = |op| Primitive {
        op,
        inputs: [Input::SourceGraphic, Input::None],
        subregion: (0.0, 0.0, 10.0, 10.0),
        linear: false,
    };
    let chain = |ops: Vec<Op>| Filter {
        region: (0.0, 0.0, 10.0, 10.0),
        primitives: ops.into_iter().map(p).collect(),
    };
    assert_eq!(chain(vec![Op::Flood([0.0; 4])]).reach(), Some((0.0, 0.0)));
    assert_eq!(
        chain(vec![Op::DropShadow(2.0, 1.0, 0.0, -3.0, [0.0; 4])]).reach(),
        Some((9.0, 0.0))
    );
    assert_eq!(
        chain(vec![Op::Blur(1.0, 1.0), Op::Offset(4.0, 0.0)]).reach(),
        Some((7.0, 0.0))
    );
    assert_eq!(chain(vec![Op::Tile]).reach(), None);
}

#[test]
fn drop_shadow_currentcolor_matches_the_omitted_color() {
    use crate::svg::filter::{FilterFn, FilterList};

    for (lengths, blur) in [("0 2px", 0.0), ("0 2px 4px", 4.0)] {
        let expected = FilterList(vec![FilterFn::DropShadow(0.0, 2.0, blur, None)]);
        assert_eq!(
            FilterList::parse(&format!("drop-shadow({lengths})")),
            Some(expected.clone())
        );
        for keyword in ["currentcolor", "currentColor", "CURRENTCOLOR"] {
            for args in [
                format!("{lengths} {keyword}"),
                format!("{keyword} {lengths}"),
            ] {
                let css = format!("drop-shadow({args})");
                let parsed = FilterList::parse(&css).unwrap_or_else(|| panic!("{css}"));
                assert_eq!(parsed, expected, "{css}");
                assert_eq!(FilterList::parse(&parsed.css()), Some(expected.clone()));
                assert_eq!(FilterList::parse(&parsed.wire()), Some(expected.clone()));
            }
        }
    }
    for args in [
        "0 2px currentcolor currentColor",
        "currentcolor 0 2px #000",
        "#000 0 2px currentcolor",
        "currentcolor 0",
        "0 2px -4px currentcolor",
        "0 2px 4px 6px currentcolor",
    ] {
        let css = format!("drop-shadow({args})");
        assert!(FilterList::parse(&css).is_none(), "{css}");
    }
}

#[test]
fn a_boxs_css_filter_is_the_functions_chain_over_a_box_of_no_size() {
    use crate::svg::filter::{FilterList, Op};
    let black = crate::style::ColorValue::Fixed(crate::style::Color::rgba(0, 0, 0, 255));
    let blur =
        crate::svg::scene::box_filter(&FilterList::parse("blur(2px)").unwrap(), black, false)
            .unwrap();
    assert_eq!(
        blur.region,
        (-6.0, -6.0, 12.0, 12.0),
        "how far past the box it reaches"
    );
    assert!(matches!(blur.primitives[0].op, Op::Blur(s, t) if s == 2.0 && t == 2.0));
    let chain = crate::svg::scene::box_filter(
        &FilterList::parse("drop-shadow(0 10px 12px) saturate(1.8)").unwrap(),
        black,
        false,
    )
    .unwrap();
    assert_eq!(chain.primitives.len(), 2);
    assert!(
        matches!(chain.primitives[0].op, Op::DropShadow(sx, sy, dx, dy, _) if sx == 12.0 && sy == 12.0 && dx == 0.0 && dy == 10.0),
        "drop-shadow's third length is the standard deviation, as Filter Effects 1 §10.9 says and Chrome reads it"
    );
    assert_eq!(
        chain.region,
        (-36.0, -36.0, 72.0, 82.0),
        "the offset and three standard deviations past the box"
    );
    // A drop-shadow's colour may name a platform colour (LLP 1095 D1): the
    // browser reads it as the role, the box resolves it (here, its fallback).
    let role = FilterList::parse("drop-shadow(0 2px 4px -exact-system-orange)").unwrap();
    assert_eq!(FilterList::parse(&role.css()), Some(role.clone()));
    let orange = crate::style::ColorValue::parse_light_dark("-exact-system-orange").unwrap();
    let shadow = crate::svg::scene::box_filter(&role, black, false).unwrap();
    let o = orange.resolve(false);
    let [r, g, b] = [o.r(), o.g(), o.b()].map(|v| f32::from(v) / 255.0);
    assert!(
        matches!(shadow.primitives[0].op, Op::DropShadow(.., c) if c[..3] == [r, g, b]),
        "{:?}",
        shadow.primitives[0].op
    );
    let platform =
        "drop-shadow(1px 1px -exact-platform-color(ios systemTealColor, light-dark(#30b0c7, #40c8e0)))";
    assert!(FilterList::parse(platform).is_some());
    assert!(FilterList::parse("drop-shadow(1px 1px light-dark(#000, #fff))").is_some());
    // Under the dark appearance, a pair's dark half; `currentcolor` too.
    let pair = FilterList::parse("drop-shadow(0 2px 4px light-dark(#ff0000, #00ff00))").unwrap();
    let shade =
        |list: &FilterList, text, dark| match crate::svg::scene::box_filter(list, text, dark)
            .unwrap()
            .primitives[0]
            .op
        {
            Op::DropShadow(.., c) => c,
            ref other => panic!("{other:?}"),
        };
    assert_eq!(shade(&pair, black, false), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(shade(&pair, black, true), [0.0, 1.0, 0.0, 1.0]);
    let current = FilterList::parse("drop-shadow(0 2px 4px)").unwrap();
    let text = crate::style::ColorValue::parse_light_dark("light-dark(#ff0000, #0000ff)").unwrap();
    assert_eq!(shade(&current, text, true), [0.0, 0.0, 1.0, 1.0]);
    // Each function spreads the previous one's result (Filter Effects 1 §5).
    for (css, region) in [
        (
            "drop-shadow(10px 0 0) drop-shadow(10px 0 0)",
            (0.0, 0.0, 20.0, 0.0),
        ),
        ("drop-shadow(10px 0 0) blur(2px)", (-6.0, -6.0, 22.0, 12.0)),
    ] {
        let f = crate::svg::scene::box_filter(&FilterList::parse(css).unwrap(), black, false);
        assert_eq!(f.unwrap().region, region, "{css}");
    }
    assert!(
        crate::svg::scene::box_filter(&FilterList::parse("url(#f)").unwrap(), black, false)
            .is_none()
    );
    assert!(
        crate::svg::scene::box_filter(&FilterList::parse("none").unwrap(), black, false).is_none()
    );
}

#[test]
fn region_coordinates_keep_initial_values_for_undefined_environment_lengths() {
    crate::link_segments();
    use crate::{Dimension, Env};
    let env = Env::default();
    let vp = Viewport {
        env: &env,
        width: 200.0,
        height: 100.0,
    };
    for text in [
        "env(viewport-segment-width 1 0)",
        "calc(env(viewport-segment-width 1 0) + 10%)",
        "min(env(viewport-segment-width 1 0), 50%)",
        "max(5px, env(viewport-segment-width 1 0))",
        "clamp(1px, env(viewport-segment-width 1 0), 100px)",
    ] {
        let d = Some(Dimension::parse_env(text).unwrap());
        assert_eq!(vp.coord(d.clone(), -0.1, vp.width), -20.0, "mask x: {text}");
        assert_eq!(
            vp.coord(d.clone(), 0.5, vp.width),
            100.0,
            "gradient cx: {text}"
        );
        assert_eq!(
            vp.coord(d, 1.2, 1.0),
            1.2,
            "object bounding box width: {text}"
        );
    }
    let mut style = crate::StyleProps::default();
    style
        .set_dynamic(
            crate::StyleId::Cx,
            &crate::StyleValue::Text("env(viewport-segment-width 1 0, 25%)".into()),
        )
        .unwrap();
    let fallback = style.cx.clone();
    assert_eq!(vp.coord(Some(fallback), 0.5, vp.width), 50.0);
    assert_eq!(vp.coord(Some(Dimension::Points(0.0)), 0.5, vp.width), 0.0);
}

#[test]
fn filter_functions_read_numbers_units_and_names_as_css_does() {
    use crate::svg::filter::FilterList;
    // CSS units match in any ASCII case, and a zero needs no unit however
    // it is spelled (Chrome reads each of these).
    for (css, canonical) in [
        ("blur(2PX)", "blur(2px)"),
        ("hue-rotate(90DEG)", "hue-rotate(90deg)"),
        ("hue-rotate(0.5TURN)", "hue-rotate(180deg)"),
        ("hue-rotate(200Grad)", "hue-rotate(180deg)"),
        (
            "drop-shadow(2PX 2Px red)",
            "drop-shadow(2px 2px 0px #ff0000ff)",
        ),
        ("blur(0.0)", "blur(0px)"),
        ("blur(+0)", "blur(0px)"),
        ("hue-rotate(0.0)", "hue-rotate(0deg)"),
        (
            "drop-shadow(0.0 0 red)",
            "drop-shadow(0px 0px 0px #ff0000ff)",
        ),
        ("opacity( 50% )", "opacity(0.5)"),
        (
            "drop-shadow(red 1px 2px)",
            "drop-shadow(1px 2px 0px #ff0000ff)",
        ),
    ] {
        let parsed = FilterList::parse(css).unwrap_or_else(|| panic!("{css}"));
        assert_eq!(parsed.css(), canonical, "{css}");
    }
    assert_eq!(
        FilterList::parse("brightness(1E1%)"),
        FilterList::parse("brightness(0.1)")
    );
    // Text CSS refuses (Chrome too): numbers outside CSS's number token,
    // a space inside a function token or a dimension, a negative amount,
    // and a colour between a shadow's lengths.
    for css in [
        "brightness(1.)",
        "blur(1.px)",
        "brightness(50 %)",
        "hue-rotate(90 deg)",
        "saturate (2)",
        "brightness(-1e-50)",
        "drop-shadow(1px red 2px)",
        "drop-shadow(1px 2px red 3px)",
    ] {
        assert!(FilterList::parse(css).is_none(), "{css}");
    }
}

#[test]
fn repeated_url_paints_are_refused_without_recursing() {
    let repeated = "url(#a)".repeat(50_000);
    assert_eq!(Paint::parse(&repeated), None);
    assert_eq!(Paint::parse("url(#a) url(#b)"), None);
    assert_eq!(crate::clip::ClipPath::parse(&repeated), None);
    assert!(Paint::parse("url(#a) #ff0000").is_some());
}

#[test]
fn a_gradient_with_no_length_or_radius_paints_its_last_stop() {
    use super::server::{resolve, Resolved};
    use crate::{Kernel, NodeType, Op, StyleId, StyleValue};
    crate::style::link_all();
    let mut ops = vec![
        Op::CreateView {
            id: 1,
            node_type: NodeType::Svg,
        },
        Op::CreateView {
            id: 2,
            node_type: NodeType::SvgRect,
        },
    ];
    let mut next = 3;
    let mut node =
        |ops: &mut Vec<Op>, t, rows: &[(StyleId, StyleValue)], props: &[(PropId, &str)]| {
            let id = next;
            next += 1;
            ops.push(Op::CreateView { id, node_type: t });
            let mut patch = StyleProps::default();
            for (row, v) in rows {
                patch.set_dynamic(*row, v).unwrap();
            }
            ops.push(Op::SetStyle {
                id,
                patch: Box::new(patch),
            });
            for (p, v) in props {
                ops.push(Op::SetProp {
                    id,
                    prop: *p,
                    value: PropValue::Str((*v).into()),
                });
            }
            id
        };
    use NodeType::{SvgLinearGradient as Linear, SvgRadialGradient as Radial};
    let user = (PropId::GradientUnits, "userSpaceOnUse");
    let zero = [(StyleId::R, StyleValue::Number(0.0))];
    // Name, type, `r`, attributes; the last two take their stops from `href`.
    let cases: [(&str, NodeType, &[_], &[_]); 9] = [
        ("r-fr", Radial, &zero, &[(PropId::Fr, "0.2")]),
        ("r-fx", Radial, &zero, &[(PropId::Fx, "0.2")]),
        (
            "l-box",
            Linear,
            &[],
            &[(PropId::X1, "0.5"), (PropId::X2, "50%")],
        ),
        (
            "l-user",
            Linear,
            &[],
            &[user, (PropId::X1, "10"), (PropId::X2, "10")],
        ),
        ("r-box", Radial, &zero, &[]),
        ("r-user", Radial, &zero, &[user]),
        ("whole", Linear, &[], &[]),
        (
            "pad",
            Radial,
            &[],
            &[(PropId::Href, "#r-user"), (PropId::SpreadMethod, "pad")],
        ),
        (
            "reflect",
            Radial,
            &[],
            &[(PropId::Href, "#r-box"), (PropId::SpreadMethod, "reflect")],
        ),
    ];
    let mut children = vec![2];
    for (i, (name, t, rows, props)) in cases.iter().enumerate() {
        let g = node(
            &mut ops,
            *t,
            rows,
            &[*props, &[(PropId::Id, *name)]].concat(),
        );
        if i < 7 {
            let first = node(
                &mut ops,
                NodeType::SvgStop,
                &[(StyleId::StopColor, StyleValue::Text("#000000".into()))],
                &[],
            );
            let last = node(
                &mut ops,
                NodeType::SvgStop,
                &[
                    (StyleId::StopColor, StyleValue::Text("#ff0000".into())),
                    (StyleId::StopOpacity, StyleValue::Number(0.5)),
                ],
                &[(PropId::Offset, "1")],
            );
            ops.push(Op::SetChildren {
                id: g,
                children: vec![first, last],
            });
        }
        children.push(g);
    }
    ops.push(Op::SetChildren { id: 1, children });
    ops.push(Op::AttachRoot { id: 1 });
    let mut k = Kernel::with_monospace();
    k.apply(0, 1, &ops).unwrap();
    let env = crate::Env::default();
    let vp = Viewport {
        env: &env,
        width: 100.0,
        height: 100.0,
    };
    let red = ColorValue::Fixed(Color::rgba(255, 0, 0, 255));
    let bbox = Some((0.0, 0.0, 20.0, 10.0));
    // Equal end points (SVG 2 §14.2.2.2), or a zero radius about the focus
    // (SVG 1.1 §13.2.3), paint the last stop's colour and opacity. Chrome
    // does so under `pad`.
    for name in ["l-box", "l-user", "r-box", "r-user", "pad"] {
        assert_eq!(
            resolve(&k, 2, name, bbox, vp),
            Resolved::Color(red, 0.5),
            "{name}"
        );
    }
    // Under `reflect` Chrome paints the stops' average instead, and a zero
    // radius with a focal radius or an off-centre focus is still a two-circle
    // gradient, so the server stays, as it does for a gradient with a length.
    for name in ["reflect", "whole", "r-fr", "r-fx"] {
        assert!(
            matches!(resolve(&k, 2, name, bbox, vp), Resolved::Server(_)),
            "{name}"
        );
    }
}
