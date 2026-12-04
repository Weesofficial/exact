//! Post-layout visible continuation for virtualized collections on Apple.
use super::*;
use exact_runner::{CollectionFeedback, CollectionFill, CollectionSnapshot, DataError, Value};

#[derive(Default)]
struct Numbers;

impl DataSource for Numbers {
    fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
        Ok(Value::list(
            (0..400).map(|i| Value::Number(i as f64)).collect(),
        ))
    }
}

fn boot_list(source: &str) -> Host<Numbers> {
    let plan = contract::compile(source).unwrap().encode();
    let (host, _) = Host::boot(
        &plan,
        Numbers,
        Box::new(exact_kernel::MonospaceMeasurer::default()),
        320.,
        600.,
    )
    .unwrap();
    host
}

fn snap(host: &Host<Numbers>) -> CollectionSnapshot {
    host.runner().collections().into_iter().next().unwrap()
}

fn feedback(s: &CollectionSnapshot, offset: f64, port: f64) -> CollectionFeedback {
    CollectionFeedback {
        view: s.view,
        revision: s.revision,
        scroll_sequence: s.scroll_sequence + 1,
        offset,
        port_main: port,
        port_cross: 320.,
        cross: 320.,
        padding: [0., 0.],
        measurements: Vec::new(),
        focus_view: None,
        interaction_view: None,
    }
}

/// Jumping into unmeasured rows whose real height (36 pt) is much smaller than
/// `estimated-item-height` (88 pt) settles the whole visible viewport in a
/// single `collection_feedback` call, and rows containing definite-size `<svg>`
/// elements are marked measured immediately without a second host round trip.
#[test]
fn synchronous_feedback_settles_short_rows_and_sized_svg_in_one_call() {
    let source = r##"
component App
  resource rows = rows() as shape number[]
  view
    list virtualized=true width=320 height=360 estimated-item-height=88
      for n in rows key=n
        row height=36 align-items="center"
          text `msg ${n}`
          svg width=16 height=11 viewBox="0 0 16 11"
            path d="M1 6l3 3 6-8" fill="none" stroke="#53BDEB"
"##;
    let mut host = boot_list(source);
    let s0 = snap(&host);
    // Jump into unmeasured rows; at 88 pt estimate, 360 pt fits only 5 rows,
    // while actual 36 pt rows require 10 rows to cover the port.
    let fb = feedback(&s0, 17_600., 360.);
    let bytes = fb
        .encode_with(CollectionFill {
            limit: Some(2),
            ..CollectionFill::default()
        })
        .unwrap();
    let batch = host.collection_feedback(&bytes, 10.);
    assert!(batch.contains("\"error\":null"), "{batch}");
    let s1 = snap(&host);
    let offset = s1.correction.as_ref().map_or(17_600., |c| c.offset);
    let visible: Vec<_> = s1
        .rows
        .iter()
        .filter(|r| r.start + r.size > offset && r.start < offset + 360.)
        .collect();
    let covered: f64 = visible.iter().map(|r| r.size).sum();
    assert!(
        covered >= 360. - 0.1,
        "one feedback call should cover the 360 pt port (got {covered} pt across {} rows)",
        visible.len()
    );
    assert!(
        s1.rows
            .iter()
            .all(|r| r.measured && (r.size - 36.).abs() < 0.1),
        "definite-sized svg rows settle as measured in the same commit"
    );
}

/// A synchronous glimpse continues into newly exposed visible rows up to its
/// row limit and never exceeds that limit (protecting heavy grids).
#[test]
fn synchronous_glimpse_continues_within_budget_and_never_exceeds_limit() {
    let source = r#"
component App
  resource rows = rows() as shape number[]
  view
    list virtualized=true width=320 height=360 estimated-item-height=88
      for n in rows key=n
        row height=36
          text `msg ${n}`
"#;
    // Budget of 8 rows: Pass 1 sees ~5 rows at 88 pt, continuation builds 3 more -> 8 total.
    {
        let mut host = boot_list(source);
        let s0 = snap(&host);
        let fb = feedback(&s0, 17_600., 360.);
        let bytes = fb
            .encode_with(CollectionFill {
                limit: Some(8),
                glimpse: true,
                ..CollectionFill::default()
            })
            .unwrap();
        let batch = host.collection_feedback(&bytes, 10.);
        assert!(batch.contains("\"error\":null"), "{batch}");
        let s1 = snap(&host);
        let new_rows = s1
            .rows
            .iter()
            .filter(|r| {
                !s0.rows
                    .iter()
                    .any(|old| old.view == r.view && old.epoch == r.epoch)
            })
            .count();
        assert_eq!(
            new_rows, 8,
            "glimpse uses its remaining budget across continuation"
        );
        assert!(s1.rows.iter().all(|r| r.measured));
    }
    // Tight budget of 2 rows (heavy grid): Pass 1 builds 2 rows -> continuation stops immediately.
    {
        let mut host = boot_list(source);
        let s0 = snap(&host);
        let fb = feedback(&s0, 17_600., 360.);
        let bytes = fb
            .encode_with(CollectionFill {
                limit: Some(2),
                glimpse: true,
                ..CollectionFill::default()
            })
            .unwrap();
        let batch = host.collection_feedback(&bytes, 10.);
        assert!(batch.contains("\"error\":null"), "{batch}");
        let s1 = snap(&host);
        let new_rows = s1
            .rows
            .iter()
            .filter(|r| {
                !s0.rows
                    .iter()
                    .any(|old| old.view == r.view && old.epoch == r.epoch)
            })
            .count();
        assert_eq!(new_rows, 2, "heavy-grid glimpse never exceeds its limit");
    }
    // Unlimited report (`limit: None`): continuation preserves `limit: None` so
    // overscan stays realized and `pending` stays false.
    {
        let mut host = boot_list(source);
        let s0 = snap(&host);
        let fb = feedback(&s0, 17_600., 360.);
        let bytes = fb.encode_with(CollectionFill::default()).unwrap();
        let batch = host.collection_feedback(&bytes, 10.);
        assert!(batch.contains("\"error\":null"), "{batch}");
        let s1 = snap(&host);
        assert!(
            !s1.pending,
            "unlimited continuation must keep overscan realized with pending=false"
        );
        assert!(host.runner().last_instance_work().rows_built >= 10);
    }
}
