//! Slice 3a integration & W1 seeded verification tests:
//! Declarative `<chart>` lowering into validated runtime `VectorScene` records,
//! 120 Hz O(log P) scrubbing with 0 engine turns, native text axes, and overflow refusals.

use exact_core::sub_arena::{SubArenaId, SubArenaQuota};
use exact_sdui_host::{
    lower_chart, ChartMark, WidgetHost, WidgetRegion, FLAG_LINEAR_GRADIENT,
    FLAG_NON_SCALING_STROKE, FLAG_SCRUBBABLE,
};
use exact_sdui_server::JsonlCompiler;
use exact_sdui_wire::{NumFmt, ScalarValue, SeriesPoint};
use exact_vector::record::{decode_runtime, validate_runtime_wire, Geometry};

const MORTGAGE_CHART_JSONL: &str = r#"
{"op":"init","id":"mchart","title":"Amortization"}
{"op":"cell","id":"loan","kind":"number","value":400000}
{"op":"cell","id":"years","kind":"number","value":30}
{"op":"calc","id":"r","expr":"0.065 / 12"}
{"op":"calc","id":"pmt","expr":"loan * r * pow(1 + r, years * 12) / (pow(1 + r, years * 12) - 1)"}
{"op":"series","id":"amort","var":"y","from":1,"to":"years","max":120,"x":"y","y":"loan * (1 - y / years)"}
{"op":"node","id":"n1","parent":"root","kind":"slider","cell":"loan","min":50000,"max":1000000,"fmt":"USD"}
{"op":"node","id":"n2","parent":"root","kind":"kpi","label":"Monthly","ref":"pmt","fmt":"USD"}
{"op":"node","id":"n3","parent":"root","kind":"chart","mark":"area","series":"amort","fmt":"USD"}
{"op":"done"}
"#;

#[test]
fn slider_driven_amortization_chart_lowers_and_scrubs_with_zero_engine_wakes() {
    let (frames, degraded) = JsonlCompiler::compile_document(MORTGAGE_CHART_JSONL).unwrap();
    assert_eq!(degraded, 0);
    let skel = &frames[frames.len() - 2].bytes;
    let mut host = WidgetHost::new(301);
    let mut region = WidgetRegion::new(SubArenaId(1), 1, 1001, "Amortization fallback");
    region
        .mount_skeleton_frame(&mut host, skel, SubArenaQuota::SANDBOXED_DEFAULT)
        .unwrap();
    let _ = host.acknowledge_and_bless(1, 1001);

    // Lower initial 30-year area chart.
    let charts = region.lower_charts(320.0, 180.0).unwrap();
    assert_eq!(charts.len(), 1);
    let c = &charts[0];
    assert_eq!(c.mark, ChartMark::Area);
    assert_eq!(
        c.flags,
        FLAG_NON_SCALING_STROKE | FLAG_LINEAR_GRADIENT | FLAG_SCRUBBABLE
    );
    assert!(validate_runtime_wire(&c.wire).is_ok());
    assert_eq!(c.hit_targets.len(), 30);
    assert_eq!(c.x_ticks, vec!["1", "16", "30"]);
    assert_eq!(c.y_ticks.len(), 3);
    assert_eq!(c.legend, vec!["amort"]);

    // 120 Hz scrub lookup hits O(log P) sorted hit targets with 0 CoreSession turns/revisions!
    let before_rev = host.session.take_revision();
    assert!(before_rev.is_none());
    let mid = c.scrub_lookup(160.0).unwrap();
    assert!((13..=17).contains(&mid.point_idx));
    assert!(host.session.take_revision().is_none());

    // Move loan slider (loan = 600,000) -> updates y_max, native y_ticks, and scrub labels.
    region
        .set_cell(&mut host, 0, ScalarValue::Number(600_000.0))
        .unwrap();
    let updated = region.lower_charts(320.0, 180.0).unwrap();
    assert!(updated[0].y_max > c.y_max);
    assert_ne!(updated[0].y_ticks, c.y_ticks);
    assert_ne!(updated[0].hit_targets[0].label, c.hit_targets[0].label);
    assert!(validate_runtime_wire(&updated[0].wire).is_ok());

    // Move term slider (years = 15) -> updates wire geometry and target count from 30 to 15.
    region
        .set_cell(&mut host, 1, ScalarValue::Number(15.0))
        .unwrap();
    let shorter = region.lower_charts(320.0, 180.0).unwrap();
    assert_eq!(shorter[0].hit_targets.len(), 15);
    assert_ne!(shorter[0].wire, c.wire);
    assert!(validate_runtime_wire(&shorter[0].wire).is_ok());
}

#[test]
fn all_six_declarative_chart_marks_emit_valid_runtime_vectors() {
    let pts: Vec<SeriesPoint> = (1..=8)
        .map(|i| SeriesPoint {
            x: i as f64,
            y: (i * 100) as f64,
        })
        .collect();
    for mark in [
        ChartMark::Line,
        ChartMark::Bar,
        ChartMark::Area,
        ChartMark::Scatter,
        ChartMark::Pie,
        ChartMark::Sparkline,
    ] {
        let lowered = lower_chart(mark, 0, "revenue", &pts, NumFmt::Usd, 300.0, 150.0).unwrap();
        assert!(validate_runtime_wire(&lowered.wire).is_ok());
        assert_eq!(lowered.hit_targets.len(), 8);
        assert!(lowered.scrub_lookup(150.0).is_some());
        if mark == ChartMark::Sparkline {
            assert!(lowered.x_ticks.is_empty());
            assert!(lowered.legend.is_empty());
        } else {
            assert_eq!(lowered.x_ticks.len(), 3);
            assert_eq!(lowered.y_ticks.len(), 3);
        }
    }
}

/// The web's chart draws the same table (`web/src/sdui/chart_tests.rs`).
/// Each bar is its top and height in a chart of 200 by 200.
#[test]
fn bars_rise_and_fall_from_zero() {
    let table: serde_json::Value = serde_json::from_str(include_str!("chart_bars.json")).unwrap();
    let numbers = |list: &serde_json::Value| -> Vec<f64> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_f64().unwrap())
            .collect()
    };
    for case in table.as_array().unwrap() {
        let points: Vec<SeriesPoint> = numbers(&case["values"])
            .into_iter()
            .enumerate()
            .map(|(i, y)| SeriesPoint { x: i as f64, y })
            .collect();
        let chart = lower_chart(
            ChartMark::Bar,
            0,
            "change",
            &points,
            NumFmt::Plain,
            200.0,
            200.0,
        )
        .unwrap();
        assert_eq!(
            [chart.y_min, chart.y_max].map(f64::from).to_vec(),
            numbers(&case["scale"]),
            "{case}"
        );
        let nodes = decode_runtime(&chart.wire).unwrap().nodes;
        let wanted = case["bars"].as_array().unwrap();
        assert_eq!(nodes.len(), wanted.len(), "{case}");
        for (node, wanted) in nodes.iter().zip(wanted) {
            let Some(Geometry::Rect { y, h, .. }) = node.shape.as_ref().map(|s| &s.geometry) else {
                panic!("{case}: a bar is a rectangle")
            };
            for (got, wanted) in [*y, *h].into_iter().zip(numbers(wanted)) {
                assert!((f64::from(got) - wanted).abs() < 0.01, "{case}: {got}");
            }
        }
    }
}

#[test]
fn seeded_chart_lowering_refuses_non_finite_and_point_overflow() {
    // Seeded NaN point must fail closed.
    let bad = vec![SeriesPoint {
        x: 1.0,
        y: f64::NAN,
    }];
    assert!(lower_chart(ChartMark::Line, 0, "bad", &bad, NumFmt::Plain, 300.0, 150.0).is_err());

    // Seeded > 120 points exceeds per-series ceiling.
    let too_many: Vec<SeriesPoint> = (0..121)
        .map(|i| SeriesPoint {
            x: i as f64,
            y: i as f64,
        })
        .collect();
    assert!(lower_chart(
        ChartMark::Bar,
        0,
        "big",
        &too_many,
        NumFmt::Plain,
        300.0,
        150.0
    )
    .is_err());

    // Seeded out-of-range viewport coordinate (> 1e5) must fail closed.
    let ok_pts = vec![SeriesPoint { x: 0.0, y: 1.0 }];
    assert!(lower_chart(
        ChartMark::Line,
        0,
        "huge",
        &ok_pts,
        NumFmt::Plain,
        200_000.0,
        100.0
    )
    .is_err());
}
