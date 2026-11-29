//! Rows measured in the commit that lays them out (LLP 1010 §6.5): the runner
//! reads the sizes the kernel laid its mounted rows out at.
use super::*;

fn opening(n: usize) -> Harness {
    Harness::from_parts(
        plan_opening(n, false, true, false, true, false),
        vec![
            values(n),
            Value::Number(0.0),
            Value::Number(0.0),
            Value::Number(16.0),
            Value::Unit,
        ],
    )
}

fn lay_out(h: &mut Harness, width: f32) {
    let view = h.snapshot().view;
    h.kernel
        .compute_layout(view, exact_kernel::Offer::definite(width, 320.0))
        .unwrap();
}

/// Before any report, a list that opens at its end takes its mounted rows'
/// laid-out sizes, and its opening correction is the measured extent.
#[test]
fn an_opening_takes_its_rows_laid_out_sizes_before_any_report() {
    let mut h = opening(40);
    let before = h.snapshot();
    assert!(before.rows.iter().all(|r| !r.measured));
    lay_out(&mut h, 640.0);
    assert!(h.tree.measure_laid_out(&h.kernel).unwrap());
    let after = h.snapshot();
    assert!(after.revision > before.revision);
    for row in &after.rows {
        let laid_out = h.kernel.node(row.view).unwrap().frame.height as f64;
        assert!(row.measured, "row {} measured", row.index);
        assert_eq!(row.size, laid_out, "row {} at its laid-out size", row.index);
    }
    let correction = after.correction.expect("the opening's correction");
    assert_eq!(
        correction.offset, after.total_extent,
        "to the measured extent"
    );
    assert!(
        !h.tree.measure_laid_out(&h.kernel).unwrap(),
        "a second pass finds nothing"
    );
}

/// Away from its start, the rows a report mounts above the port at their
/// estimate are measured in the same commit, and the first row the port shows
/// keeps its place: the correction moves the port by their error.
#[test]
fn rows_mounted_above_the_port_keep_the_first_visible_row_in_place() {
    let mut h = Harness::new(1000, false, false);
    h.send(h.feedback(3200.0));
    let before = h.snapshot();
    let first = (before.rows.iter())
        .find(|r| r.start + r.size > 3200.0)
        .expect("a row at the port's top")
        .index;
    let into = 3200.0 - before.rows.iter().find(|r| r.index == first).unwrap().start;
    lay_out(&mut h, 640.0);
    assert!(h.tree.measure_laid_out(&h.kernel).unwrap());
    let after = h.snapshot();
    let correction = after.correction.expect("the anchor's correction");
    let start = after.rows.iter().find(|r| r.index == first).unwrap().start;
    assert!(
        (correction.offset - start - into).abs() < 0.01,
        "the row the port showed stays put"
    );
    assert_eq!(
        correction.from,
        Some(3200.0),
        "relative to where the report found the port"
    );
}

/// Rows laid out at a cross size other than the one the host last reported
/// wait for the report at that size.
#[test]
fn rows_laid_out_at_another_cross_size_are_left_to_reports() {
    let mut h = Harness::new(1000, false, false);
    h.send(h.feedback(0.0));
    lay_out(&mut h, 600.0);
    assert!(!h.tree.measure_laid_out(&h.kernel).unwrap());
    assert!(h.snapshot().rows.iter().all(|r| !r.measured));
}

/// A smooth `scrollIntoView` under way keeps the correction it planned: the
/// rows its window builds are measured, and its next report re-aims on them.
#[test]
fn a_request_under_way_keeps_its_correction() {
    let mut h = Harness::new(1000, false, false);
    h.send(h.feedback(0.0));
    let Harness {
        plan,
        slots,
        strings,
        sites,
        ids,
        tree,
        kernel,
        batch,
    } = &mut h;
    let mut u = Update::new(env_with(plan, slots, strings), sites, ids);
    let Child::Node(root) = &mut tree.children[0] else {
        panic!()
    };
    let list = root.collection_mut().unwrap();
    list.begin_into_view(&mut u, &[], "n:500", Align::Start, true, None)
        .unwrap();
    let planned = list.correction.expect("the request's correction");
    assert!(planned.smooth);
    *batch += 1;
    kernel.apply(0, *batch, &u.ops).unwrap();
    lay_out(&mut h, 640.0);
    assert!(
        h.tree.measure_laid_out(&h.kernel).unwrap(),
        "its rows are measured"
    );
    assert_eq!(
        h.snapshot().correction,
        Some(planned),
        "and its correction stands"
    );
}
