//! What a boot's first layout reads of its view. The safe-area insets told
//! before a boot are its first layout's: the latest told wins, a refused boot
//! or a discarded candidate leaves them for the next, and a later boot (the
//! dev loop's reload) is told its own after it, as before. The root font size
//! and display scale are the latest valid ones told, before or after a boot.
use super::{Bridge, Hooks};
use exact_runner::{DataError, DataSource, Value};

struct NoData;
impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

const PAGE: &str = r#"component App
  view
    column width="100%" padding-top="env(safe-area-inset-top)"
      column testId="first" height=10
"#;

/// Boots `plan`, refused by nothing: a refused boot keeps the old host,
/// whose layout would pass for the new one's.
fn boots(bridge: &mut Bridge<NoData>, plan: &[u8]) {
    let len = bridge.boot(plan, NoData, Hooks::none(), 390.0, 844.0);
    let batch: serde_json::Value =
        serde_json::from_slice(bridge.output_bytes(len as usize)).unwrap();
    assert!(batch["error"].is_null(), "{}", batch["error"]);
}

/// Where the first row sits: the top inset the layout read.
fn top(bridge: &Bridge<NoData>) -> f32 {
    let kernel = bridge.host.as_ref().unwrap().runner().kernel();
    kernel
        .node_by_key(kernel.find_by_test_id("first")[0])
        .unwrap()
        .frame
        .y
}

#[test]
fn the_latest_insets_told_before_a_boot_are_its_first_layouts() {
    let plan = contract::compile(PAGE).unwrap().encode();
    let mut bridge = Bridge::<NoData>::new();
    // Rotations between the first report and the boot: the latest wins.
    bridge.insets(59.0, 0.0, 34.0, 0.0);
    bridge.insets(0.0, 59.0, 21.0, 59.0);
    bridge.insets(47.0, 0.0, 34.0, 0.0);
    boots(&mut bridge, &plan);
    assert_eq!(top(&bridge), 47.0);

    // The boot took them: a reload lays out without them until told, as
    // every reload did.
    boots(&mut bridge, &plan);
    assert_eq!(top(&bridge), 0.0);
    bridge.insets(47.0, 0.0, 34.0, 0.0);
    assert_eq!(top(&bridge), 47.0);
}

#[test]
fn primed_insets_wait_through_a_refused_boot_or_a_discarded_candidate() {
    let plan = contract::compile(PAGE).unwrap().encode();
    let mut bridge = Bridge::<NoData>::new();
    bridge.insets(47.0, 0.0, 34.0, 0.0);
    bridge.boot(b"not a plan", NoData, Hooks::none(), 390.0, 844.0);
    assert!(bridge.host.is_none());
    bridge.input_write(&plan);
    bridge.prepare_plan(plan.len(), NoData, Hooks::none(), 390.0, 844.0);
    bridge.discard_plan();
    boots(&mut bridge, &plan);
    assert_eq!(top(&bridge), 47.0);
}

#[test]
fn a_committed_candidate_takes_the_primed_insets() {
    let plan = contract::compile(PAGE).unwrap().encode();
    let mut bridge = Bridge::<NoData>::new();
    bridge.insets(47.0, 0.0, 34.0, 0.0);
    bridge.input_write(&plan);
    bridge.prepare_plan(plan.len(), NoData, Hooks::none(), 390.0, 844.0);
    bridge.commit_plan();
    assert_eq!(top(&bridge), 47.0);
    boots(&mut bridge, &plan);
    assert_eq!(top(&bridge), 0.0);
}

const FOLD_PAGE: &str = r#"shape Viewport
  horizontalViewportSegments: number
component App
  resource viewport = exactViewport() as shape Viewport
  view
    column width="100vw" padding-top="env(safe-area-inset-top)"
      if viewport.horizontalViewportSegments == 2
        box width="env(viewport-segment-width 1 0)" height=10 testId="second-panel"
"#;

fn tell_window(bridge: &mut Bridge<NoData>) {
    let mut geometry = vec![
        7_u32,
        600f32.to_bits(),
        844f32.to_bits(),
        47f32.to_bits(),
        0,
        0,
        0,
        0,
        0,
        20,
    ];
    geometry.extend([[12f32.to_bits(), 0, 0, 0]; 5].into_iter().flatten());
    let geometry: Vec<_> = geometry.into_iter().flat_map(u32::to_le_bytes).collect();
    bridge.input_write(&geometry);
    bridge.view(geometry.len());
}

fn tell_fold(bridge: &mut Bridge<NoData>) {
    let rects = [0f32, 0., 185., 844., 195., 0., 195., 844.];
    bridge.input_write(&rects.map(f32::to_le_bytes).concat());
    bridge.segments(1, 2, 1, 2);
}

fn assert_folded_layout(bridge: &Bridge<NoData>) {
    let host = bridge.host.as_ref().unwrap();
    assert_eq!(host.runner().viewport().fold.cols, 2);
    let kernel = host.runner().kernel();
    assert_eq!(kernel.env().screen, Some((600., 844.)));
    assert_eq!(kernel.env().regions, Some([[12., 0., 0., 0.]; 5]));
    let node = kernel.find_by_test_id("second-panel")[0];
    let frame = kernel.node_by_key(node).unwrap().frame;
    assert_eq!((frame.y, frame.width), (47., 195.));
}

#[test]
fn the_first_layout_reads_the_scenes_window_and_fold() {
    let plan = contract::compile(FOLD_PAGE).unwrap().encode();
    let mut bridge = Bridge::<NoData>::new();
    tell_window(&mut bridge);
    tell_fold(&mut bridge);
    boots(&mut bridge, &plan);
    assert_folded_layout(&bridge);
    boots(&mut bridge, &plan);
    let host = bridge.host.as_ref().unwrap();
    assert_eq!(host.runner().viewport().fold, exact_runner::Fold::FLAT);
    assert!(host
        .runner()
        .kernel()
        .find_by_test_id("second-panel")
        .is_empty());
}

#[test]
fn a_window_or_fold_report_after_prepare_is_kept_for_the_first_commit() {
    let plan = contract::compile(FOLD_PAGE).unwrap().encode();
    let mut bridge = Bridge::<NoData>::new();
    let prepare = |bridge: &mut Bridge<NoData>| {
        bridge.input_write(&plan);
        bridge.prepare_plan(plan.len(), NoData, Hooks::none(), 390.0, 844.0);
        assert!(bridge.prepared.is_some());
    };

    prepare(&mut bridge);
    tell_window(&mut bridge);
    let reply = bridge.check_prepared();
    let batch: serde_json::Value =
        serde_json::from_slice(bridge.output_bytes(reply as usize)).unwrap();
    assert_eq!(batch["pending"], true);
    assert!(bridge.host.is_none());

    prepare(&mut bridge);
    tell_fold(&mut bridge);
    let reply = bridge.commit_plan();
    let batch: serde_json::Value =
        serde_json::from_slice(bridge.output_bytes(reply as usize)).unwrap();
    assert_eq!(batch["pending"], true);
    assert!(bridge.host.is_none());

    prepare(&mut bridge);
    tell_window(&mut bridge);
    tell_fold(&mut bridge);
    let reply = bridge.commit_plan();
    let batch: serde_json::Value =
        serde_json::from_slice(bridge.output_bytes(reply as usize)).unwrap();
    assert!(batch["error"].is_null(), "{}", batch["error"]);
    assert!(batch["ops"]
        .as_array()
        .unwrap()
        .iter()
        .any(|op| { op["op"] == "create" && op["props"]["testId"] == "second-panel" }));
    assert_folded_layout(&bridge);
}

const REM: &str = r#"component App
  view
    column testId="first" height="2rem"
"#;

#[test]
fn a_reload_lays_out_at_the_latest_root_font_size() {
    let height = |bridge: &Bridge<NoData>| {
        let kernel = bridge.host.as_ref().unwrap().runner().kernel();
        (kernel.node_by_key(kernel.find_by_test_id("first")[0]))
            .unwrap()
            .frame
            .height
    };
    let plan = contract::compile(REM).unwrap().encode();
    let mut bridge = Bridge::<NoData>::new();
    bridge.set_root_font_size(17.0);
    boots(&mut bridge, &plan);
    assert_eq!(height(&bridge), 34.0);
    // Dynamic Type changes while the app runs; a reload starts from it.
    bridge.set_root_font_size(24.0);
    boots(&mut bridge, &plan);
    assert_eq!(height(&bridge), 48.0);
    // What the running host refuses is not kept for the next boot.
    bridge.set_root_font_size(f64::NAN);
    bridge.set_root_font_size(1e-50);
    boots(&mut bridge, &plan);
    assert_eq!(height(&bridge), 48.0);
}

#[test]
fn a_reload_lays_out_at_the_latest_display_scale() {
    let scale = |bridge: &Bridge<NoData>| {
        let kernel = bridge.host.as_ref().unwrap().runner().kernel();
        kernel.reported_display_scale()
    };
    let plan = contract::compile(REM).unwrap().encode();
    let mut bridge = Bridge::<NoData>::new();
    bridge.set_display_scale(2.0);
    boots(&mut bridge, &plan);
    assert_eq!(scale(&bridge), Some(2.0));
    // The window moves to a 3x display; a reload starts from it.
    bridge.set_display_scale(3.0);
    bridge.set_display_scale(1e-50);
    boots(&mut bridge, &plan);
    assert_eq!(scale(&bridge), Some(3.0));
}
