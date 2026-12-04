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

/// An unsettled row (for example a card containing an image without natural
/// size yet) with a positive laid-out height writes that height provisionally
/// and anchors the visible row in the same commit while staying unmeasured;
/// reporting its intrinsic size later marks it measured with no shift.
#[test]
fn provisional_positive_unsettled_rows_anchor_without_marking_measured() {
    let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    let num = b.primitive(TypeKind::Number);
    let list_ty = b.list(num);
    let initial = b.constant(&values(100));
    let data = b.slot("items", list_ty, initial);
    let enabled = b.constant(&Value::Bool(true));
    let list_h = b.constant(&Value::Number(200.0));
    let est = b.constant(&Value::Number(32.0));
    let row_h = b.constant(&Value::Number(120.0));
    let img_sz = b.constant(&Value::Number(40.0));
    let root = b.node(
        NodeType::List as u8,
        None,
        None,
        0,
        &[
            binding(BindingKind::Prop, PropId::Virtualized as u16, enabled),
            binding(BindingKind::Prop, PropId::EstimatedItemHeight as u16, est),
            binding(
                BindingKind::Style,
                exact_kernel::StyleId::Height as u16,
                list_h,
            ),
        ],
        &[],
        None,
    );
    let subject = code(&mut b, |a| {
        a.load_slot(data);
    });
    let key = code(&mut b, |a| {
        a.load_item(0);
    });
    let (_, arms) = b.region(RegionKind::Each, Some(root), None, 0, subject, key, 1);
    let card = b.node(
        NodeType::View as u8,
        None,
        Some(arms[0]),
        0,
        &[binding(
            BindingKind::Style,
            exact_kernel::StyleId::Height as u16,
            row_h,
        )],
        &[],
        None,
    );
    b.node(
        NodeType::Image as u8,
        Some(card),
        Some(arms[0]),
        0,
        &[
            binding(
                BindingKind::Style,
                exact_kernel::StyleId::Width as u16,
                img_sz,
            ),
            binding(
                BindingKind::Style,
                exact_kernel::StyleId::Height as u16,
                img_sz,
            ),
        ],
        &[],
        None,
    );
    let mut h = Harness::from_parts(b.finish().unwrap(), vec![values(100)]);
    let mut fb = h.feedback(1600.0);
    fb.port_main = 200.0;
    h.send(fb);
    lay_out(&mut h, 640.0);
    let before = h.snapshot();
    let first = before
        .rows
        .iter()
        .find(|r| r.start + r.size > 1600.0)
        .expect("visible row")
        .index;
    let into = 1600.0 - before.rows.iter().find(|r| r.index == first).unwrap().start;
    assert!(h.tree.measure_laid_out(&h.kernel).unwrap());
    let after = h.snapshot();
    assert!(
        after.rows.iter().all(|r| !r.measured),
        "images without intrinsic sizes stay unmeasured"
    );
    assert!(
        after.rows.iter().all(|r| (r.size - 120.0).abs() < 0.01),
        "provisional height matches laid-out card height"
    );
    let correction = after
        .correction
        .expect("provisional rows above the port still anchor in the same commit");
    let start = after.rows.iter().find(|r| r.index == first).unwrap().start;
    assert!((correction.offset - start - into).abs() < 0.01);
    assert_eq!(correction.from, Some(1600.0));
    assert!(!h.tree.measure_laid_out(&h.kernel).unwrap());
    // Settle image intrinsics: rows now mark measured at 120 pt with no shift.
    let images: Vec<_> = after
        .rows
        .iter()
        .flat_map(|r| h.kernel.node(r.root).unwrap().children())
        .filter(|&id| {
            h.kernel
                .node(id)
                .is_some_and(|n| matches!(n.node_type, NodeType::Image))
        })
        .map(|id| (id, Some((40.0f32, 40.0f32))))
        .collect();
    assert!(!images.is_empty());
    for (id, size) in images {
        h.kernel.set_intrinsic_size(id, size).unwrap();
    }
    lay_out(&mut h, 640.0);
    assert!(h.tree.measure_laid_out(&h.kernel).unwrap());
    assert!(h.snapshot().rows.iter().all(|r| r.measured));
}

/// When `measure_laid_out` shrinks estimated rows and leaves unmounted rows
/// visible in the port, `continue_collection_visible` mounts the remaining
/// visible rows while strictly honoring a glimpse's row limit.
#[test]
fn continue_visible_fills_exposed_port_and_respects_glimpse_limit() {
    let mut b = PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    let num = b.primitive(TypeKind::Number);
    let list_ty = b.list(num);
    let initial = b.constant(&values(100));
    let data = b.slot("items", list_ty, initial);
    let enabled = b.constant(&Value::Bool(true));
    let list_h = b.constant(&Value::Number(240.0));
    let est = b.constant(&Value::Number(88.0));
    let row_h = b.constant(&Value::Number(40.0));
    let root = b.node(
        NodeType::List as u8,
        None,
        None,
        0,
        &[
            binding(BindingKind::Prop, PropId::Virtualized as u16, enabled),
            binding(BindingKind::Prop, PropId::EstimatedItemHeight as u16, est),
            binding(
                BindingKind::Style,
                exact_kernel::StyleId::Height as u16,
                list_h,
            ),
        ],
        &[],
        None,
    );
    let subject = code(&mut b, |a| {
        a.load_slot(data);
    });
    let key = code(&mut b, |a| {
        a.load_item(0);
    });
    let (_, arms) = b.region(RegionKind::Each, Some(root), None, 0, subject, key, 1);
    b.node(
        NodeType::View as u8,
        None,
        Some(arms[0]),
        0,
        &[binding(
            BindingKind::Style,
            exact_kernel::StyleId::Height as u16,
            row_h,
        )],
        &[],
        None,
    );
    let mut h = Harness::from_parts(b.finish().unwrap(), vec![values(100)]);
    let mut fb = h.feedback(3520.0);
    fb.port_main = 240.0;
    let glimpse = CollectionFill {
        limit: Some(5),
        glimpse: true,
        ..CollectionFill::default()
    };
    h.send_filled(fb, glimpse);
    lay_out(&mut h, 640.0);
    // At estimated 88 pt, 240 pt only sees 3 rows (264 pt), leaving 2 rows in budget.
    let before = h.snapshot();
    assert_eq!(before.rows.len(), 3);
    assert!(h.tree.measure_laid_out(&h.kernel).unwrap());
    // Now those 3 rows measure 40 pt each (120 pt total), exposing 3 more visible rows.
    let view = before.view;
    let remaining = CollectionFill {
        limit: Some(2),
        glimpse: true,
        ..CollectionFill::default()
    };
    let changed = {
        let mut u = Update::new(
            env_with(&h.plan, &h.slots, &h.strings),
            &h.sites,
            &mut h.ids,
        );
        let changed = h
            .tree
            .continue_collection_visible(&mut u, view, remaining)
            .unwrap();
        h.batch += 1;
        h.kernel.apply(0, h.batch, &u.ops).unwrap();
        changed
    };
    assert!(changed);
    assert_eq!(
        h.snapshot().rows.len(),
        5,
        "continuation builds exactly the 2 remaining rows in budget"
    );
    // A zero remaining glimpse limit builds nothing further.
    let zero = CollectionFill {
        limit: Some(0),
        glimpse: true,
        ..CollectionFill::default()
    };
    let mut u = Update::new(
        env_with(&h.plan, &h.slots, &h.strings),
        &h.sites,
        &mut h.ids,
    );
    assert!(!h
        .tree
        .continue_collection_visible(&mut u, view, zero)
        .unwrap());
}
