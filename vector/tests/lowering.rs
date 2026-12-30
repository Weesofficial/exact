//! The lowering's claims that need no browser: what it refuses by name,
//! what becomes a row, the arc error bound, and the record's byte form.

use std::path::Path;

use super::seed::{self, Seed};
use exact_vector::lower::{lower_plan, template};
use exact_vector::record::{encode, Dynamic, Geometry, Paint, Seg};

fn plan(dir: &str) -> exact_plan::Plan {
    contract::compile_path(&Path::new(env!("CARGO_MANIFEST_DIR")).join(dir).join("app.contract")).unwrap()
}

#[test]
fn what_is_not_built_is_refused_by_name() {
    let (records, refusals) = lower_plan(&plan("tests/refused"), None);
    assert!(records.is_empty(), "a refused svg yields no record");
    let said: Vec<&str> = refusals.iter().map(|r| r.what.as_str()).collect();
    for name in [
        "<rect> inside <defs>",
        "spread-method",
        "<use>",
        "<text>",
        "<clipPath>",
        "<mask>",
        "<pattern>",
        "<marker>",
        "<filter>",
        "<symbol>",
        "<svg> is not drawn",
        "transform-origin",
        "missing gradient \"p\"",
        "has an error after its first 2 segments",
        "cx Str(\"50%\")",
        "clip-path",
        "vector-effect",
        "paint-order",
        "marker-start",
        "combined with clip-path",
        "filter Str",
    ] {
        assert!(said.iter().any(|w| w.contains(name)), "{name} is refused by name: {said:#?}");
    }
    assert!(refusals.iter().all(|r| !r.fix.is_empty()), "every refusal carries its fix");
    assert!(!said.iter().any(|w| w.contains("a dynamic rx")));
    assert!(!said.iter().any(|w| w.contains("Fill")), "a state-bound fill is a row, not a refusal");
}

#[test]
fn an_empty_conditional_arm_keeps_the_drawing() {
    let source = r#"component App:
  state visible = true
  state detail = false
  view:
    column:
      svg width=40 height=24 viewBox="0 0 100 60" aria-label="Daily total":
        if visible:
          if detail:
            circle cx=20 cy=20 r=8
          else:
            if false:
              circle cx=40 cy=20 r=8
"#;
    let (records, refusals) = lower_plan(&contract::compile(source).unwrap(), None);
    assert!(refusals.is_empty(), "{refusals:?}");
    let shapes: Vec<_> = records.iter().map(|r| r.record.nodes.len()).collect();
    assert_eq!(shapes, [1, 0, 0], "every outcome has a drawing");
    for drawing in records {
        assert_eq!(drawing.size, Some((40.0, 24.0)));
        assert_eq!(drawing.record.view_box, Some([0.0, 0.0, 100.0, 60.0]));
        assert_eq!(drawing.record.label.as_deref(), Some("Daily total"));
    }
}

#[test]
fn a_view_box_joined_by_signs_or_points_is_drawn() {
    let lower = |view_box: &str| {
        let source = format!(
            "component App:\n  view:\n    svg width=24 height=24 viewBox=\"{view_box}\":\n      rect width=4 height=4\n"
        );
        let (records, refusals) = lower_plan(&contract::compile(&source).unwrap(), None);
        (records.first().and_then(|r| r.record.view_box), refusals.len())
    };
    assert_eq!(lower("-5-5 24 24"), (Some([-5.0, -5.0, 24.0, 24.0]), 0));
    assert_eq!(lower(".5.5 24 12"), (Some([0.5, 0.5, 24.0, 12.0]), 0));
    for bad in ["0,,0 24 24", "0 0 0 24"] {
        assert_eq!(lower(bad), (None, 1), "{bad}");
    }
    let icon = |view_box| template(view_box, "M0 0H4V4Z", false).map(|r| r.view_box);
    assert_eq!(icon("0-960 960 960"), Ok(Some([0.0, -960.0, 960.0, 960.0])));
    assert!(icon("0 0 0 24").is_err());
}

#[test]
fn a_dash_length_takes_px_in_any_case() {
    for dashes in ["5 2", "5px 2px", "5PX 2Px"] {
        let source = format!(
            r##"component App:
  view:
    column:
      svg width=24 height=24 viewBox="0 0 24 24":
        line x1=2 y1=12 x2=22 y2=12 stroke="#000" stroke-width=2 stroke-dasharray="{dashes}"
"##
        );
        let (records, refusals) = lower_plan(&contract::compile(&source).unwrap(), None);
        assert!(refusals.is_empty(), "{dashes}: {refusals:?}");
        let line = records[0].record.nodes[0].shape.as_ref().unwrap();
        assert_eq!(line.dashes, [5.0, 2.0], "{dashes}");
    }
    let doubled = "component App:\n  view:\n    column:\n      svg width=24 height=24 viewBox=\"0 0 24 24\":\n        line x1=2 y1=12 x2=22 y2=12 stroke=\"#000\" stroke-dasharray=`${\"5px\"}px 2`\n";
    let (_, refusals) = lower_plan(&contract::compile(doubled).unwrap(), None);
    assert!(!refusals.is_empty(), "a length carries one unit");
}

#[test]
fn the_implicit_empty_drawing_counts_toward_the_arm_limit() {
    for branches in [31, 32] {
        let mut source = String::from("component App:\n  state selected = 0\n  view:\n    svg width=40 height=24:\n");
        for n in 0..branches {
            let keyword = if n == 0 { "if" } else { "elif" };
            source.push_str(&format!("      {keyword} selected == {n}:\n        circle cx=20 cy=20 r=8\n"));
        }
        let (records, refusals) = lower_plan(&contract::compile(&source).unwrap(), None);
        if branches == 31 {
            assert!(refusals.is_empty(), "{refusals:?}");
            assert_eq!(records.len(), 32);
            assert!(records.last().unwrap().record.nodes.is_empty());
        } else {
            assert!(records.is_empty());
            assert!(!refusals.is_empty(), "33 drawings exceed the specialization limit");
        }
    }
}

#[test]
fn a_bound_svg_name_stays_out_of_the_drawing() {
    let source = r##"component App:
  state label = "Food"
  view:
    svg width=30 height=30 viewBox="0 0 30 30" aria-label=label:
      circle cx=15 cy=15 r=10 fill="#ff0000"
"##;
    let named = contract::compile(source).unwrap();
    let plain = contract::compile(&source.replace(" aria-label=label", "")).unwrap();
    let drawing = exact_vector::bake_uikit(&named).unwrap();
    assert_eq!(drawing, exact_vector::bake_uikit(&plain).unwrap());
    assert_eq!(drawing, exact_vector::bake_android(&named).unwrap());
    assert_eq!(exact_vector::bake(&named).unwrap(), exact_vector::bake(&plain).unwrap());
}

#[test]
fn a_fill_bound_to_state_is_a_row() {
    let plan = contract::compile(
        "component App\n  state on = false\n  view\n    svg width=24 height=24 viewBox=\"0 0 24 24\" color=(on ? \"red\" : \"blue\")\n      rect width=4 height=4 fill=(on ? \"red\" : \"blue\") stroke=\"currentColor\"\n",
    )
    .unwrap();
    let (records, refusals) = lower_plan(&plan, None);
    assert_eq!(refusals, vec![]);
    let r = &records[0].record;
    let shape = r.nodes[0].shape.as_ref().unwrap();
    assert_eq!(r.rows.iter().map(|r| r.what).collect::<Vec<_>>(), vec![Dynamic::Color, Dynamic::Fill]);
    assert_eq!(
        (shape.fill, shape.stroke),
        (Paint::Row(1), Paint::Row(0)),
        "currentColor under a bound color reads its row"
    );
}

#[test]
fn a_colour_that_a_mode_changes_is_a_row() {
    let lower = |dim: &str, svg: &str| {
        let dir = tempfile::tempdir().unwrap();
        let design = format!(
            "forma modes\n\naxes\n  tone = black | dim\n\ntheme\n  ink = #112233\n    when tone=dim: {dim}\n  still = #445566\n"
        );
        std::fs::write(dir.path().join("app.forma"), design).unwrap();
        let source = format!(
            "component App:\n  action dim:\n    setMode(\"tone\", \"dim\")\n  view:\n    column:\n      button \"Dim\" press=dim\n      svg width=9 height=9 viewBox=\"0 0 9 9\" color=\"ink\":\n{svg}"
        );
        let app = dir.path().join("app.contract");
        std::fs::write(&app, source).unwrap();
        exact_vector::lower::lower_catalogue(
            &contract::compile_path(&app).unwrap(),
            None,
            exact_vector::Catalogue::Uikit,
        )
    };
    let shapes = "        rect width=9 height=9 fill=\"ink\" stroke=\"currentColor\"\n        rect width=4 height=4 fill=\"still\"\n";
    let (records, refusals) = lower("#aabbcc", shapes);
    assert_eq!(refusals, vec![]);
    let r = &records[0].record;
    assert_eq!(r.rows.iter().map(|r| r.what).collect::<Vec<_>>(), [Dynamic::Color, Dynamic::Fill]);
    let paints = r.nodes.iter().filter_map(|n| n.shape.as_ref()).map(|s| (s.fill, s.stroke)).collect::<Vec<_>>();
    let still = Paint::Color { light: 0x445566ff, dark: 0x445566ff };
    assert_eq!(paints, [(Paint::Row(1), Paint::Row(0)), (still, Paint::None)]);

    let (_, refusals) = lower("Canvas", "        rect width=9 height=9 fill=\"ink\"\n");
    assert!(refusals.iter().any(|r| r.what.contains("a mode gives it \"Canvas\"")), "{refusals:?}");

    let gradient = |stop: &str| {
        lower(
            "#aabbcc",
            &format!(
                "        rect width=9 height=9 fill=\"url(#g)\"\n        linearGradient id=\"g\":\n          stop stop-color=\"{stop}\"\n          stop offset=1 stop-color=\"blue\"\n"
            ),
        )
    };
    let (_, refusals) = gradient("ink");
    assert!(refusals.iter().any(|r| r.fix.contains("stop-color=\"currentColor\"")), "{refusals:?}");
    let (records, refusals) = gradient("currentColor");
    assert_eq!(refusals, vec![]);
    assert_eq!(records[0].gradients[0].stops[0].paint, Paint::Row(0));
}

#[test]
fn a_colour_that_a_dial_changes_is_a_row() {
    let lower = |shapes: &str| {
        let dir = tempfile::tempdir().unwrap();
        let design = "forma dials\n\ndials\n  hue: number = 295  in 0..360  step=1  runtime\n\ntheme\n  ink = light-dark(#ffffff, oklch(0.6 0.1 hue))\n  still = #445566\n";
        std::fs::write(dir.path().join("app.forma"), design).unwrap();
        let source = format!(
            "component App:\n  action turn:\n    setDial(\"hue\", 120)\n  view:\n    column:\n      button \"Turn\" press=turn\n      svg width=9 height=9 viewBox=\"0 0 9 9\":\n{shapes}"
        );
        let app = dir.path().join("app.contract");
        std::fs::write(&app, source).unwrap();
        lower_plan(&contract::compile_path(&app).unwrap(), None)
    };
    let (records, refusals) = lower("        rect width=9 height=9 fill=\"ink\" stroke=\"still\"\n");
    assert_eq!(refusals, vec![]);
    let r = &records[0].record;
    assert_eq!(r.rows.iter().map(|r| r.what).collect::<Vec<_>>(), [Dynamic::Fill]);
    let shape = r.nodes[0].shape.as_ref().unwrap();
    assert_eq!(shape.fill, Paint::Row(0));
    assert!(matches!(shape.stroke, Paint::Color { .. }), "{:?}", shape.stroke);

    // A gradient bakes its stops, so one names no token that changes.
    let (_, refusals) = lower(
        "        rect width=9 height=9 fill=\"url(#g)\"\n        linearGradient id=\"g\":\n          stop stop-color=\"ink\"\n          stop offset=1 stop-color=\"blue\"\n",
    );
    assert!(refusals.iter().any(|r| r.fix.contains("stop-color=\"currentColor\"")), "{refusals:?}");
}

#[test]
fn compiled_svg_tint_component_bakes_geometry_with_dynamic_color_row() {
    let source = r##"component App:
  view:
    column:
      ShellIcon(size=16, color="#ef4444")
      ShellIcon(size=16, color="light-dark(#111111, #eeeeee)")
      ShellIcon(size=16, color="currentColor")

component ShellIcon(size: number, color: string):
  view:
    svg width=size height=size viewBox="0 0 24 24" color=color:
      path d="M2 2h20v20H2z" color="currentColor" fill="currentColor"
"##;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.component_defs.len(), 1);
    assert_eq!(plan.component_uses.len(), 3);
    let (records, refusals) = lower_plan(&plan, None);
    assert_eq!(refusals, vec![]);
    assert_eq!(records.len(), 1);
    let r = &records[0].record;
    assert_eq!(r.rows.iter().map(|row| row.what).collect::<Vec<_>>(), vec![Dynamic::Color]);
    assert_eq!(r.nodes[0].shape.as_ref().unwrap().fill, Paint::Row(0));

    let inline = contract::compile_at_tier(source, contract::ComponentTier::Inline).unwrap();
    let (records, refusals) = lower_plan(&inline, None);
    assert!(refusals.is_empty(), "{refusals:?}");
    let fills: Vec<_> = records.iter().map(|r| r.record.nodes[0].shape.as_ref().unwrap().fill).collect();
    assert_eq!(
        fills,
        [
            Paint::Color { light: 0xef4444ff, dark: 0xef4444ff },
            Paint::Color { light: 0x111111ff, dark: 0xeeeeeeff },
            Paint::Current,
        ]
    );
}

#[test]
fn tinted_rect_keeps_each_callers_literal_geometry() {
    let source = r##"component App:
  view:
    column:
      Tile(x=2, tint="#123456")
      Tile(x=8, tint="#abcdef")

component Tile(x: number, tint: string):
  view:
    svg width=24 height=24 viewBox="0 0 24 24" color=tint:
      rect x=x y=2 width=8 height=10 fill="currentColor"
"##;
    let plan = contract::compile(source).unwrap();
    let (records, refusals) = lower_plan(&plan, None);
    assert!(refusals.is_empty(), "{refusals:?}");
    assert_eq!(records.len(), 2);
    for (record, expected) in records.iter().zip([2., 8.]) {
        let Geometry::Rect { x, .. } = record.record.nodes[0].shape.as_ref().unwrap().geometry else {
            panic!("expected a rectangle");
        };
        assert_eq!(x, expected);
    }
}

/// The body around a drawing is shared if the drawing is fixed. Otherwise each call bakes its own.
#[test]
fn a_drawing_in_a_shared_body_is_baked_once() {
    let source = |r: &str| {
        format!(
            r#"component App:
  view:
    column:
      Tile(r=2)
      Tile(r=4)

component Tile(r: number):
  state n = 0
  action tap:
    n = n + 1
  view:
    row:
      button press=tap appearance="none":
        text `${{n}}`
      svg width=r height=24 viewBox="0 0 24 24":
        circle cx=12 cy=12 r={r} fill="currentColor"
"#
        )
    };
    for (r, expected) in [("3", 1), ("r", 2)] {
        let plan = contract::compile(&source(r)).unwrap();
        let (records, refusals) = lower_plan(&plan, None);
        assert!(refusals.is_empty(), "{refusals:?}");
        assert_eq!(records.len(), expected, "r={r}");
    }
}

/// Each arc becomes cubics of at most 90°, whose radial error is at most
/// 2.8e-4 of the radius (the bound of a 90° cubic is 2.73e-4).
#[test]
fn arcs_stay_within_the_stated_error_bound() {
    let mut worst: f64 = 0.0;
    for (large, sweep) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        for r in [1.0f64, 7.0, 120.0] {
            let d = format!("M{} 0 A{r} {r} 0 {large} {sweep} 0 {r}", r);
            let path = exact_svg_parse::parse_d_whole(&d).unwrap();
            let mut at = (r, 0.0);
            for seg in &path.0 {
                if let exact_svg_parse::Seg::Cubic(a, b, c, dd, e, f) = *seg {
                    let p = [at, (a as f64, b as f64), (c as f64, dd as f64), (e as f64, f as f64)];
                    for i in 0..=200 {
                        let t = i as f64 / 200.0;
                        let u = 1.0 - t;
                        let x = u * u * u * p[0].0
                            + 3.0 * u * u * t * p[1].0
                            + 3.0 * u * t * t * p[2].0
                            + t * t * t * p[3].0;
                        let y = u * u * u * p[0].1
                            + 3.0 * u * u * t * p[1].1
                            + 3.0 * u * t * t * p[2].1
                            + t * t * t * p[3].1;
                        // Both arcs between (r, 0) and (0, r) lie on a circle about (0, 0) or (r, r).
                        let e1 = ((x * x + y * y).sqrt() - r).abs();
                        let e2 = (((x - r).powi(2) + (y - r).powi(2)).sqrt() - r).abs();
                        worst = worst.max(e1.min(e2) / r);
                    }
                    at = p[3];
                }
            }
        }
    }
    assert!(worst <= 2.8e-4, "radial error {worst}");
    assert!(worst > 1e-4, "the bound is tight, not vacuous: {worst}");
}

#[test]
fn seeds_change_what_they_name() {
    let corpus = plan("tests/corpus");
    let (base, _) = lower_plan(&corpus, None);
    for seed in [Seed::SweepInverted, Seed::RelativeAsAbsolute, Seed::MissingClose] {
        let (seeded, _) = lower_plan(&corpus, Some(&|d| seed::rewrite(d, seed)));
        let changed = base.iter().zip(&seeded).filter(|(a, b)| a.record != b.record).count();
        assert!(changed > 0, "{seed:?} changes some record");
    }
}

#[test]
fn compact_forms_are_smaller_than_their_segments() {
    let (records, refusals) = lower_plan(&plan("tests/corpus"), None);
    assert_eq!(refusals, vec![]);
    assert!(records.len() >= 60 && records.iter().map(|r| r.record.nodes.len()).sum::<usize>() >= 100);
    for l in &records {
        for n in &l.record.nodes {
            if let Some(Geometry::Ellipse { .. } | Geometry::Rect { .. }) = n.shape.as_ref().map(|s| &s.geometry) {
                let mut as_path = l.record.clone();
                for m in &mut as_path.nodes {
                    if let Some(s) = &mut m.shape {
                        s.geometry = Geometry::Path(s.geometry.segments());
                    }
                }
                assert!(encode(&l.record).len() < encode(&as_path).len());
            }
        }
    }
    let segs = |r: &[Seg]| r.len();
    assert_eq!(segs(&Geometry::Ellipse { cx: 0.0, cy: 0.0, rx: 1.0, ry: 1.0 }.segments()), 6);
}

#[test]
fn baking_keeps_the_fixture_and_names_the_bound_path_target() {
    let p = plan("../apps/apple-vectors");
    let bytes = exact_vector::bake(&p).unwrap();
    assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()), 5);
    assert_eq!(bytes, exact_vector::bake_uikit(&p).unwrap());
    assert_eq!(bytes, exact_vector::bake_android(&p).unwrap());
    let fixture = include_str!("../../apps/apple-vectors/app.contract");
    let exported = fixture.replace("path d=", "path clip-rule=\"evenodd\" d=");
    assert_ne!(fixture, exported);
    assert_eq!(bytes, exact_vector::bake(&contract::compile(&exported).unwrap()).unwrap());
    let p = contract::compile(
        "component App\n  state d = \"M0 0L4 4\"\n  view\n    svg width=24 height=24\n      path d=d\n",
    )
    .unwrap();
    exact_vector::bake_uikit(&p).unwrap();
    let (drawings, refusals) = lower_plan(&p, None);
    assert!(refusals.is_empty());
    let r = &drawings[0].record;
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.rows[0].what, Dynamic::Path(0));
    assert!(exact_vector::record::decode_runtime(&encode(r)).is_err());
    let wire = exact_vector::lower::path_wire;
    let good = wire("M0 0L4 4").unwrap();
    assert!(exact_vector::record::decode_runtime(&good).is_ok());
    assert_ne!(good, wire("M0 0L1 2").unwrap());
    for bad in ["", "M0 0 L1 1 Q", "M0 0;M0 2", &"M0 0".repeat(2200)] {
        assert!(wire(bad).is_none());
    }
}

#[test]
fn a_bound_shape_draws_on_each_host() {
    for (shape, property) in [
        ("path d=outline", "d"),
        ("polyline points=outline", "points"),
        ("polygon points=outline", "points"),
        ("line x1=2 y1=3 x2=value y2=5", "x2"),
        ("circle r=value", "r"),
        ("circle cx=value cy=2 r=2", "cx"),
        ("ellipse cx=2 cy=value rx=3 ry=2", "cy"),
        ("ellipse rx=value ry=2", "rx"),
        ("rect x=value y=2 width=20 height=10", "x"),
        ("rect width=value height=10 rx=3", "width"),
        ("circle r=2 stroke=\"red\" stroke-width=value", "stroke-width"),
        ("circle r=2 stroke=\"red\" stroke-opacity=value", "stroke-opacity"),
        ("circle r=2 stroke=\"red\" stroke-dasharray=value", "stroke-dasharray"),
        ("path d=\"M0 0H9\" stroke=\"red\" stroke-dasharray=4 stroke-dashoffset=value", "stroke-dashoffset"),
        ("circle r=value stroke=\"red\" pathLength=1 stroke-dasharray=1", "r"),
    ] {
        let p = contract::compile(&format!(
            r#"component App:
  state outline = "M0 0L2 2"
  state value = 1
  view:
    svg width=24 height=24:
      {shape}
"#
        ))
        .unwrap();
        let android = exact_vector::bake_android(&p).expect(shape);
        for bake in [exact_vector::bake, exact_vector::bake_appkit, exact_vector::bake_uikit] {
            assert_eq!(android, bake(&p).expect(shape), "{shape}");
        }
        assert!(exact_vector::lower::binds_shapes(&p), "{shape}");
        let outline = property != "r" && !property.starts_with("stroke-");
        assert_eq!(exact_vector::lower::binds_outlines(&p), outline, "{shape}");
    }
}

#[test]
fn a_stroke_outside_a_drawing_binds_no_shape() {
    for element in ["box stroke-width=n stroke-opacity=n", "text \"hi\" stroke-width=n"] {
        let plan = contract::compile(&format!(
            "component App:\n  state n = 1\n  view:\n    column:\n      {element}\n      svg width=9 height=9:\n        circle r=2 stroke-width=1 fill=\"red\"\n"
        ))
        .unwrap();
        assert!(plan.bindings.iter().any(|b| b.id == exact_svg_parse::StyleId::StrokeWidth as u16), "{element}");
        assert!(!exact_vector::lower::binds_shapes(&plan), "{element}");
    }
}

#[test]
fn wire_limits_are_refused_before_encoding_and_boundaries_round_trip() {
    use exact_vector::record::{try_encode, Align, Cap, Join, Node, Record, Row, Shape};

    // 1. Path segments: 65,536 segments refused; exact boundary 65,535 accepted with u16 count 65,535.
    let path_source = |lines: usize| {
        let mut d = String::with_capacity(6 + lines * 4);
        d.push_str("M0 0");
        for _ in 0..lines {
            d.push_str("l1 0");
        }
        format!("component App\n  view\n    svg width=24 height=24\n      path d=\"{d}\"\n")
    };
    let over_path = contract::compile(&path_source(u16::MAX as usize)).unwrap();
    let err = exact_vector::bake(&over_path).unwrap_err();
    assert!(err.contains("65536 segments"), "{err}");

    let max_path = contract::compile(&path_source(u16::MAX as usize - 1)).unwrap();
    let (records, refusals) = lower_plan(&max_path, None);
    assert_eq!(refusals, vec![]);
    assert!(exact_vector::bake(&max_path).is_ok());
    let encoded = try_encode(&records[0].record).unwrap();
    // Header (6 bytes) + node header (4 bytes) + default fill paint (1 + 4 bytes) = 15 bytes before seg count.
    assert_eq!(u16::from_le_bytes(encoded[15..17].try_into().unwrap()), u16::MAX);

    // 2. Polygon segments (65,535 points + Close = 65,536 segments) refused.
    let mut pts = String::with_capacity(u16::MAX as usize * 4);
    for i in 0..u16::MAX as usize {
        if i > 0 {
            pts.push(' ');
        }
        pts.push_str("1,2");
    }
    let over_poly = contract::compile(&format!(
        "component App\n  view\n    svg width=24 height=24\n      polygon points=\"{pts}\"\n"
    ))
    .unwrap();
    let err = exact_vector::bake(&over_poly).unwrap_err();
    assert!(err.contains("65536 segments"), "{err}");

    // 3. Accessible label UTF-8 bytes: 65,536 refused; exact boundary 65,535 accepted.
    let over_label = contract::compile(&format!(
        "component App\n  view\n    svg width=24 height=24 aria-label=\"{}\"\n      rect width=4 height=4\n",
        "a".repeat(u16::MAX as usize + 1)
    ))
    .unwrap();
    let err = exact_vector::bake(&over_label).unwrap_err();
    assert!(err.contains("accessible label is 65536 bytes"), "{err}");

    let max_label = contract::compile(&format!(
        "component App\n  view\n    svg width=24 height=24 aria-label=\"{}\"\n      rect width=4 height=4\n",
        "a".repeat(u16::MAX as usize)
    ))
    .unwrap();
    let (records, refusals) = lower_plan(&max_label, None);
    assert_eq!(refusals, vec![]);
    assert!(exact_vector::bake(&max_label).is_ok());
    let encoded = try_encode(&records[0].record).unwrap();
    assert_eq!(u16::from_le_bytes(encoded[6..8].try_into().unwrap()), u16::MAX);

    // 4. Lowering refuses > 65,535 nodes and > 65,535 dynamic paint rows before emitting bytes.
    let mut over_nodes =
        contract::compile("component App\n  view\n    svg width=24 height=24\n      rect width=4 height=4\n").unwrap();
    let rect_node = over_nodes.nodes.to_mut()[1].clone();
    {
        let nodes = over_nodes.nodes.to_mut();
        nodes.reserve(u16::MAX as usize);
        for order in 1..=(u16::MAX as u32) {
            let mut copy = rect_node.clone();
            copy.order = order;
            nodes.push(copy);
        }
    }
    let err = exact_vector::bake(&over_nodes).unwrap_err();
    assert!(err.contains("more than 65535 nodes"), "{err}");

    let mut over_rows = contract::compile(
        "component App\n  state on = false\n  view\n    svg width=24 height=24\n      rect width=4 height=4 fill=(on ? \"red\" : \"blue\") stroke=(on ? \"blue\" : \"red\")\n",
    )
    .unwrap();
    let dyn_rect = over_rows.nodes.to_mut()[1].clone();
    {
        let nodes = over_rows.nodes.to_mut();
        // 32,768 nodes x 2 dynamic paint bindings each = 65,536 dynamic rows (within 65,535 node limit).
        nodes.reserve(32_768);
        for order in 1..32_768u32 {
            let mut copy = dyn_rect.clone();
            copy.order = order;
            nodes.push(copy);
        }
    }
    let err = exact_vector::bake(&over_rows).unwrap_err();
    assert!(err.contains("more than 65535 dynamic paint rows"), "{err}");

    // 5. Checked encoder refuses parent sentinel 0xffff collision and oversized tables directly.
    let empty_group = Node { parent: None, transform: None, opacity: 1.0, shape: None };
    let bad_parent = Record {
        view_box: None,
        align: Align::Fit(1, 1),
        slice: false,
        label: None,
        nodes: vec![Node { parent: Some(u16::MAX), ..empty_group.clone() }],
        rows: vec![],
    };
    assert!(try_encode(&bad_parent).unwrap_err().contains("0xffff"));

    let bad_dashes = Record {
        view_box: None,
        align: Align::Fit(1, 1),
        slice: false,
        label: None,
        nodes: vec![Node {
            parent: None,
            transform: None,
            opacity: 1.0,
            shape: Some(Shape {
                geometry: Geometry::Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0, rx: 0.0, ry: 0.0 },
                fill: Paint::None,
                fill_opacity: 1.0,
                even_odd: false,
                stroke: Paint::Color { light: 0xff, dark: 0xff },
                stroke_opacity: 1.0,
                width: 1.0,
                cap: Cap::Butt,
                join: Join::Miter,
                miter: 4.0,
                dashes: vec![1.0; 256],
                dash_offset: 0.0,
            }),
        }],
        rows: vec![],
    };
    assert!(try_encode(&bad_dashes).unwrap_err().contains("256 entries"));

    let too_many_rows = Record {
        view_box: None,
        align: Align::Fit(1, 1),
        slice: false,
        label: None,
        nodes: vec![],
        rows: vec![Row { site: 0, what: Dynamic::Fill }; u16::MAX as usize + 1],
    };
    assert!(try_encode(&too_many_rows).unwrap_err().contains("65536 dynamic paint rows"));
}

#[test]
#[ignore = "helper invoked by apple/tool/tests/vectors/oracle.mjs"]
fn dump_app_vector_sites() {
    let app = std::env::var("EXACT_VECTOR_APP").expect("EXACT_VECTOR_APP");
    let plan = contract::compile_path(&Path::new(&app).join("app.contract")).unwrap();
    let (lowered, refusals) = lower_plan(&plan, None);
    let records: Vec<_> = lowered.iter().map(|l| serde_json::json!({ "testId": l.test_id, "site": l.site })).collect();
    println!("VECTOR_SITES_JSON:{}", serde_json::json!({ "records": records, "refusals": refusals }));
}

#[test]
fn clip_rule_on_a_drawn_path_preserves_its_fill_rule() {
    let lower = |rule: &str, fill: &str| {
        let source = format!(
            r#"component App:
  state rule = "evenodd"
  view:
    svg width=32 height=32 viewBox="0 0 32 32" {rule}:
      g {rule}:
        path {rule} fill-rule="{fill}" d="M0 0H32V32H0Z M8 8H24V24H8Z"
"#
        );
        lower_plan(&contract::compile(&source).unwrap(), None)
    };
    let bytes = |rule, fill| {
        let (records, refused) = lower(rule, fill);
        assert!(refused.is_empty(), "{refused:?}");
        assert_eq!(records.len(), 1);
        encode(&records[0].record)
    };
    let square = bytes("", "nonzero");
    let ring = bytes("", "evenodd");
    assert_ne!(square, ring);
    assert_eq!(square, bytes(r#"clip-rule="evenodd""#, "nonzero"));
    assert_eq!(ring, bytes(r#"clip-rule="nonzero""#, "evenodd"));
    let (records, refused) = lower("clip-rule=rule", "evenodd");
    assert!(records.is_empty());
    assert!(refused.iter().any(|r| r.what.contains("clip-rule")), "{refused:?}");
    let invalid = "component App:\n  view:\n    svg width=24 height=24 clip-rule=\"invalid\"\n";
    assert_eq!(contract::compile(invalid).unwrap_err().id, "lower-attr-value");
}

#[test]
fn paged_code_lowering_and_bound_path_check_do_not_materialize_pool() {
    let source = r#"component App:
  state d = "M0 0L10 10"
  state show = true
  action toggle:
    show = false
  view:
    column:
      button "Toggle" press=toggle
      svg width=24 height=24 viewBox="0 0 24 24":
        path d="M0 0L8 8"
        path d=d
      svg width=24 height=24 viewBox="0 0 24 24":
        if show:
          Dot()

component Dot:
  state ink = "red"
  view:
    path d="M0 0L4 4" fill=ink
"#;
    let mut plan = contract::compile(source).unwrap();
    let template = plan.actions[0].clone();
    let mut code = plan.code.to_vec();
    let mut body = Vec::with_capacity(2048);
    body.push(exact_plan::Opcode::Number as u8);
    body.extend_from_slice(&0.0f64.to_le_bytes());
    while body.len() + 16 < 2000 {
        body.push(exact_plan::Opcode::Number as u8);
        body.extend_from_slice(&0.0f64.to_le_bytes());
        body.push(exact_plan::Opcode::Add as u8);
    }
    body.push(exact_plan::Opcode::Return as u8);
    for _ in 0..48 {
        let offset = code.len() as u32;
        code.extend_from_slice(&body);
        let mut row = template.clone();
        row.body = exact_plan::Code { offset, len: body.len() as u32 };
        plan.actions.push(row);
    }
    plan.code = code.into();
    plan.validate().unwrap();
    let raw = plan.encode();

    let paged = exact_plan::Plan::decode_admitted::<{ exact_plan::table_id::ALL_MASK }>(&raw).unwrap();
    assert!(paged.is_code_paged());
    assert!(!paged.is_code_materialized());

    let expected = lower_plan(&plan, None);
    let actual = lower_plan(&paged, None);
    assert_eq!(actual.0.len(), expected.0.len());
    assert_eq!(actual.1, expected.1);
    assert!(
        actual.1.iter().any(|r| r.what.contains("an `if` on")),
        "expected refused conditional SVG to read its condition: {:?}",
        actual.1
    );
    let mut saw_bound = false;
    for site in 0..paged.nodes.len() as u32 {
        let bound = exact_vector::lower::has_bound_path(&paged, site);
        assert_eq!(bound, exact_vector::lower::has_bound_path(&plan, site));
        saw_bound |= bound;
    }
    assert!(saw_bound, "expected at least one bound path site");
    assert!(
        !paged.is_code_materialized(),
        "vector lowering and bound-path inspection must not materialize a paged bytecode pool"
    );
}

#[test]
fn line_coordinates_round_like_their_decimal_spelling() {
    use exact_svg_parse::{PropId, StyleId};
    let source =
        "component App:\n  view:\n    svg width=1.0000000596046448 height=24:\n      line x1=1.0000000596046448 x2=2\n";
    let mut plan = contract::compile(source).unwrap();
    let expected = exact_vector::bake(&plan).unwrap();
    // The same value arrives as a numeric constant or a string property.
    let width = plan.bindings.iter().find(|b| b.id == StyleId::Width as u16).unwrap().expr;
    let x = plan.bindings.to_mut().iter_mut().find(|b| b.id == PropId::X1 as u16).unwrap();
    x.expr = width;
    assert_eq!(exact_vector::bake(&plan).unwrap(), expected);
}

#[test]
fn quarter_millimetres_size_the_viewport_and_its_shapes() {
    let source = r#"component App:
  view:
    svg width="40Q" height="10mm":
      line x1="0" y1=0 x2="40q" y2="10mm"
"#;
    let (records, refusals) = lower_plan(&contract::compile(source).unwrap(), None);
    assert!(refusals.is_empty(), "{refusals:?}");
    let side = (96.0 * 10.0 / 25.4) as f32;
    assert_eq!(records[0].size, Some((side, side)));
    let line = records[0].record.nodes[0].shape.as_ref().unwrap();
    assert_eq!(line.geometry, Geometry::Path(vec![Seg::Move(0., 0.), Seg::Line(side, side)]));
}
