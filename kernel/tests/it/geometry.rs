//! Geometry reads (LLP 1051.000 D1, D3, D5): where layout put a node, and its
//! height at `auto`, without writing a frame, the epoch or a receipt.

use exact_kernel::{
    Kernel, MonospaceMeasurer, NodeType, Offer, Op, PresentedHeight, PropId, StyleId, StyleProps,
    StyleValue,
};

fn style(id: u32, rows: &[(StyleId, StyleValue)]) -> Op {
    let mut patch = StyleProps::default();
    for (id, value) in rows {
        patch.set_dynamic(*id, value).unwrap();
    }
    Op::SetStyle {
        id,
        patch: Box::new(patch),
    }
}

fn view(id: u32, node_type: NodeType) -> Op {
    Op::CreateView { id, node_type }
}

/// A 400×600 root holding a 180-high box with two lines of text, a 30-high
/// sibling, and an image with no natural size yet.
fn tree() -> Kernel {
    let mut k = Kernel::new(Box::new(MonospaceMeasurer::default()));
    k.apply(
        0,
        1,
        &[
            view(1, NodeType::View),
            view(2, NodeType::View),
            view(3, NodeType::View),
            view(4, NodeType::Text),
            view(5, NodeType::Image),
            style(
                1,
                &[
                    (StyleId::Width, StyleValue::Number(400.0)),
                    (StyleId::Height, StyleValue::Number(600.0)),
                ],
            ),
            style(
                2,
                &[
                    (StyleId::Height, StyleValue::Number(180.0)),
                    (StyleId::PaddingTop, StyleValue::Number(10.0)),
                    (StyleId::PaddingBottom, StyleValue::Number(10.0)),
                    (StyleId::BoxSizing, StyleValue::Text("border-box".into())),
                ],
            ),
            style(3, &[(StyleId::Height, StyleValue::Number(30.0))]),
            style(5, &[(StyleId::Width, StyleValue::Number(40.0))]),
            Op::SetProp {
                id: 4,
                prop: PropId::Text,
                value: "one line\nand another".into(),
            },
            Op::SetChildren {
                id: 2,
                children: vec![4],
            },
            Op::SetChildren {
                id: 3,
                children: vec![5],
            },
            Op::SetChildren {
                id: 1,
                children: vec![2, 3],
            },
            Op::AttachRoot { id: 1 },
        ],
    )
    .unwrap();
    k
}

fn offer() -> Offer {
    Offer::definite(400.0, 600.0)
}

fn key(k: &Kernel, id: u32) -> exact_kernel::NodeKey {
    k.arena().key_of(id).unwrap()
}

#[test]
fn estimated_text_geometry_propagates_and_clears_without_a_size_change() {
    use exact_kernel::{TextMeasureRequest, TextMeasurer, TextMetrics};
    use std::{cell::Cell, rc::Rc};
    struct Reader(Rc<Cell<bool>>);
    impl TextMeasurer for Reader {
        fn measure(&mut self, request: &TextMeasureRequest<'_>) -> TextMetrics {
            let pending = self.0.get() && request.runs.iter().any(|r| r.text.contains("estimated"));
            TextMetrics {
                width: 80.0,
                height: 100.0,
                first_baseline: None,
                pending,
            }
        }
    }
    let pending = Rc::new(Cell::new(true));
    let mut k = Kernel::new(Box::new(Reader(pending.clone())));
    k.apply(
        0,
        1,
        &[
            view(1, NodeType::View),
            view(2, NodeType::View),
            view(3, NodeType::Text),
            view(4, NodeType::Text),
            style(
                4,
                &[
                    (StyleId::PositionType, StyleValue::Text("absolute".into())),
                    (StyleId::Top, StyleValue::Number(0.0)),
                    (StyleId::Left, StyleValue::Number(0.0)),
                ],
            ),
            Op::SetProp {
                id: 3,
                prop: PropId::Text,
                value: "estimated".into(),
            },
            Op::SetProp {
                id: 4,
                prop: PropId::Text,
                value: "settled peer".into(),
            },
            Op::SetChildren {
                id: 2,
                children: vec![3],
            },
            Op::SetChildren {
                id: 1,
                children: vec![2, 4],
            },
            Op::AttachRoot { id: 1 },
        ],
    )
    .unwrap();
    let check = |k: &mut Kernel, pending: bool| {
        for id in 1..=4 {
            let expected = pending && id != 4;
            let key = key(k, id);
            assert_eq!(k.laid_out_frame(key).unwrap().1, expected, "frame {id}");
            assert_eq!(
                k.measure_auto_height(key).unwrap().1,
                expected,
                "measure {id}"
            );
        }
    };
    for width in [200.0, 120.0, 200.0] {
        k.compute_layout(1, Offer::definite(width, 400.0)).unwrap();
        check(&mut k, true);
    }
    let stamp = k.node(3).unwrap().paragraph_stamp().unwrap();
    let before = k.laid_out_frame(key(&k, 3)).unwrap().0;
    pending.set(false);
    assert!(k.invalidate_text_metrics(stamp.owner(), stamp.metric_revision()));
    assert!(
        k.laid_out_frame(key(&k, 3)).unwrap().1,
        "last published estimate"
    );
    k.compute_layout(1, Offer::definite(200.0, 400.0)).unwrap();
    assert_eq!(k.laid_out_frame(key(&k, 3)).unwrap().0, before);
    check(&mut k, false);
    pending.set(true);
    assert!(k.invalidate_text_metrics(stamp.owner(), stamp.metric_revision()));
    k.compute_layout(1, Offer::definite(120.0, 400.0)).unwrap();
    check(&mut k, true);
    k.apply(
        0,
        2,
        &[style(
            2,
            &[(StyleId::Display, StyleValue::Text("none".into()))],
        )],
    )
    .unwrap();
    k.compute_layout(1, Offer::definite(120.0, 400.0)).unwrap();
    assert!(
        !k.laid_out_frame(key(&k, 1)).unwrap().1,
        "hidden estimates do not contribute"
    );
}

#[test]
fn a_height_auto_estimate_does_not_change_published_pending_flags() {
    use std::{cell::Cell, rc::Rc};
    struct Reader(Rc<Cell<bool>>);
    impl exact_kernel::TextMeasurer for Reader {
        fn measure(
            &mut self,
            _: &exact_kernel::TextMeasureRequest<'_>,
        ) -> exact_kernel::TextMetrics {
            exact_kernel::TextMetrics {
                width: 80.0,
                height: 100.0,
                first_baseline: None,
                pending: self.0.get(),
            }
        }
    }
    let pending = Rc::new(Cell::new(false));
    let mut k = Kernel::new(Box::new(Reader(pending.clone())));
    k.apply(
        0,
        1,
        &[
            view(1, NodeType::Text),
            style(
                1,
                &[
                    (StyleId::Width, StyleValue::Number(200.0)),
                    (StyleId::Height, StyleValue::Number(40.0)),
                ],
            ),
            Op::SetProp {
                id: 1,
                prop: PropId::Text,
                value: "estimated".into(),
            },
            Op::AttachRoot { id: 1 },
        ],
    )
    .unwrap();
    let offer = Offer::definite(200.0, 400.0);
    k.compute_layout(1, offer).unwrap();
    let key = key(&k, 1);
    assert!(
        !k.laid_out_frame(key).unwrap().1,
        "the published layout used settled metrics"
    );
    pending.set(true);
    assert!(
        k.measure_auto_height(key).unwrap().1,
        "height-auto needs estimated text"
    );
    assert!(
        !k.laid_out_frame(key).unwrap().1,
        "a query publishes nothing"
    );
    k.compute_layout(1, offer).unwrap();
    assert!(
        !k.laid_out_frame(key).unwrap().1,
        "a later publication retains committed flags"
    );
}

#[test]
fn a_frame_is_the_published_box_once_laid_out_and_nothing_before() {
    let mut k = tree();
    assert_eq!(k.laid_out_frame(key(&k, 2)), None, "not laid out yet");
    k.compute_layout(1, offer()).unwrap();
    let (frame, provisional) = k.laid_out_frame(key(&k, 2)).unwrap();
    assert_eq!(
        (frame.x, frame.y, frame.width, frame.height),
        (0.0, 0.0, 400.0, 180.0)
    );
    assert!(!provisional);
    let (sibling, waiting) = k.laid_out_frame(key(&k, 3)).unwrap();
    assert_eq!(sibling.y, 180.0);
    assert!(
        waiting,
        "an image without its natural size makes its box provisional"
    );
    // A change since the last layout: the box last laid out until the next
    // layout (D1), and no what-if, which would see the change.
    k.apply(
        0,
        2,
        &[style(3, &[(StyleId::Height, StyleValue::Number(50.0))])],
    )
    .unwrap();
    assert_eq!(k.laid_out_frame(key(&k, 3)).unwrap().0.height, 30.0);
    assert_eq!(k.measure_auto_height(key(&k, 2)), None);
    k.compute_layout(1, offer()).unwrap();
    assert_eq!(k.laid_out_frame(key(&k, 3)).unwrap().0.height, 50.0);
    assert!(k.measure_auto_height(key(&k, 2)).is_some());
    // A node created since the last layout has no box yet.
    k.apply(
        0,
        3,
        &[
            view(6, NodeType::View),
            Op::SetChildren {
                id: 3,
                children: vec![5, 6],
            },
        ],
    )
    .unwrap();
    assert_eq!(k.laid_out_frame(key(&k, 6)), None, "not laid out yet");
    k.compute_layout(1, offer()).unwrap();
    assert!(k.laid_out_frame(key(&k, 6)).is_some());
    // `display` answers as last laid out (D1): a box hidden since keeps its
    // box until the next layout, and one shown since has none until then.
    let display = |value: &str| style(2, &[(StyleId::Display, StyleValue::Text(value.into()))]);
    let shown = k.laid_out_frame(key(&k, 4)).unwrap().0;
    k.apply(0, 4, &[display("none")]).unwrap();
    assert_eq!(
        k.laid_out_frame(key(&k, 4)).unwrap().0,
        shown,
        "hidden since"
    );
    k.compute_layout(1, offer()).unwrap();
    assert_eq!(k.laid_out_frame(key(&k, 4)), None, "under display: none");
    k.apply(0, 5, &[display("block")]).unwrap();
    assert_eq!(k.laid_out_frame(key(&k, 4)), None, "shown since");
    k.compute_layout(1, offer()).unwrap();
    assert_eq!(k.laid_out_frame(key(&k, 4)).unwrap().0, shown);
}

#[test]
fn a_measure_at_auto_is_what_committing_auto_would_publish_and_publishes_nothing() {
    let mut k = tree();
    let sample = |k: &Kernel| PresentedHeight {
        node: key(k, 2),
        epoch: k.epoch(),
        px: 250.0,
    };
    let presented = [sample(&k)];
    k.compute_layout_presented(1, offer(), &presented).unwrap();
    assert_eq!(
        k.node(2).unwrap().frame.height,
        250.0,
        "the presented height"
    );
    let before = k.export(None).unwrap();
    let (epoch, receipts) = (k.epoch(), k.receipts().count());

    let (measured, provisional) = k.measure_auto_height(key(&k, 2)).unwrap();
    assert!(!provisional);

    // The oracle: a fork that commits `height: auto` and lays out.
    let mut fork = k.rehydrate(Box::new(MonospaceMeasurer::default()));
    fork.apply(0, 9, &[style(2, &[(StyleId::Height, StyleValue::Auto)])])
        .unwrap();
    fork.compute_layout(1, offer()).unwrap();
    let committed = fork.node(2).unwrap().frame;
    assert_eq!(measured.height.to_bits(), committed.height.to_bits());
    assert_eq!(measured.width.to_bits(), committed.width.to_bits());
    assert!(
        measured.height > 20.0 && measured.height < 180.0,
        "two lines and padding"
    );

    // Nothing moved: frames, the epoch, receipts; the presented height holds.
    assert_eq!(k.export(None).unwrap(), before);
    assert_eq!((k.epoch(), k.receipts().count()), (epoch, receipts));
    // The measure left the engine clean: the next layout finds nothing to do,
    // changes no frame and publishes no candidate. (Any pass, measured or not,
    // expires the previous publication's flags, so the export is not compared.)
    let frames = |k: &Kernel| {
        (1..=5)
            .map(|id| k.node(id).unwrap().frame)
            .collect::<Vec<_>>()
    };
    let laid_out = frames(&k);
    let presented = [sample(&k)];
    let receipt = k.compute_layout_presented(1, offer(), &presented).unwrap();
    assert!(receipt.changed.is_empty() && receipt.updated.is_empty());
    assert_eq!(frames(&k), laid_out, "the next layout is unchanged");
    assert_eq!(k.node(2).unwrap().frame.height, 250.0);
}

#[test]
fn a_kernel_that_does_not_lay_out_has_no_answer() {
    let mut k = Kernel::with_monospace_on_demand();
    k.apply(0, 1, &[view(1, NodeType::View), Op::AttachRoot { id: 1 }])
        .unwrap();
    assert_eq!(k.laid_out_frame(key(&k, 1)), None);
    assert_eq!(k.measure_auto_height(key(&k, 1)), None);
    assert_eq!(k.fit_content_height(key(&k, 1)), None);
}

#[test]
fn a_fit_content_height_is_the_content_laid_out_alone_and_publishes_nothing() {
    let mut k = tree();
    k.compute_layout(1, offer()).unwrap();
    let before = k.export(None).unwrap();
    let (epoch, receipts) = (k.epoch(), k.receipts().count());
    let auto = k.measure_auto_height(key(&k, 2)).unwrap().0.height;
    // Its own 180 points are not the content's: two lines and the padding,
    // as at `height: auto` where it stands.
    assert_eq!(k.fit_content_height(key(&k, 2)), Some(auto));
    // The root's 600 points neither: its two children (the image is 0 high
    // until it loads).
    assert_eq!(k.fit_content_height(key(&k, 1)), Some(180.0 + 30.0));
    assert_eq!(k.export(None).unwrap(), before);
    assert_eq!((k.epoch(), k.receipts().count()), (epoch, receipts));
    let receipt = k.compute_layout(1, offer()).unwrap();
    assert!(receipt.changed.is_empty() && receipt.updated.is_empty());
    // A height a transition presents is the presented one there too.
    let presented = [PresentedHeight {
        node: key(&k, 2),
        epoch: k.epoch(),
        px: 250.0,
    }];
    k.compute_layout_presented(1, offer(), &presented).unwrap();
    assert_eq!(k.fit_content_height(key(&k, 1)), Some(250.0 + 30.0));
    k.compute_layout_presented(1, offer(), &[]).unwrap();
    // Squeezed in a 100-point flex column, the two still ask for theirs.
    k.apply(
        0,
        2,
        &[style(
            1,
            &[
                (StyleId::Height, StyleValue::Number(100.0)),
                (StyleId::Display, StyleValue::Text("flex".into())),
                (StyleId::FlexDirection, StyleValue::Text("column".into())),
            ],
        )],
    )
    .unwrap();
    k.compute_layout(1, offer()).unwrap();
    assert!(k.node(2).unwrap().frame.height < 180.0, "shrunk in place");
    assert_eq!(k.fit_content_height(key(&k, 1)), Some(180.0 + 30.0));
}

#[test]
fn activity_placement_reports_width_and_resolved_minimum_separately() {
    let mut k = tree();
    k.apply(
        1,
        2,
        &[style(
            2,
            &[
                (StyleId::PositionType, StyleValue::Text("absolute".into())),
                (StyleId::MinWidth, StyleValue::Text("50%".into())),
                (StyleId::PaddingLeft, StyleValue::Number(8.0)),
                (StyleId::PaddingRight, StyleValue::Number(12.0)),
                (StyleId::BoxSizing, StyleValue::Text("content-box".into())),
            ],
        )],
    )
    .unwrap();
    k.compute_layout(1, offer()).unwrap();
    let box_ = k.placement_box(key(&k, 2)).unwrap();
    assert_eq!(box_[4], 0.0, "min-width does not make width explicit");
    assert_eq!(
        box_[5], 220.0,
        "the percentage minimum plus content-box padding"
    );
    k.apply(
        2,
        3,
        &[style(
            2,
            &[
                (StyleId::Width, StyleValue::Number(300.0)),
                (StyleId::BoxSizing, StyleValue::Text("border-box".into())),
            ],
        )],
    )
    .unwrap();
    k.compute_layout(1, offer()).unwrap();
    let box_ = k.placement_box(key(&k, 2)).unwrap();
    assert_eq!(box_[4], 1.0);
    assert_eq!(box_[5], 200.0);
}

#[test]
fn reset_discards_unpublished_layout_before_trim() {
    let mut k = Kernel::with_monospace();
    let mut ops: Vec<_> = (1..=500)
        .map(|id| Op::CreateView {
            id,
            node_type: NodeType::View,
        })
        .collect();
    ops.push(Op::SetChildren {
        id: 1,
        children: (2..=500).collect(),
    });
    ops.push(Op::AttachRoot { id: 1 });
    k.apply(0, 1, &ops).unwrap();
    k.reset();
    k.trim();
    k.apply(
        0,
        2,
        &[
            Op::CreateView {
                id: 501,
                node_type: NodeType::View,
            },
            Op::AttachRoot { id: 501 },
        ],
    )
    .unwrap();
    k.compute_layout(501, Offer::definite(200.0, 100.0))
        .unwrap();
    assert_eq!(k.arena().slot_count(), 1);
    let (frame, _) = k.laid_out_frame(key(&k, 501)).unwrap();
    assert_eq!(
        (frame.x, frame.y, frame.width, frame.height),
        (0.0, 0.0, 200.0, 0.0)
    );
}

#[test]
fn sized_svg_does_not_await_host_size_while_unsized_svg_still_does() {
    let mut k = Kernel::with_monospace();
    k.apply(
        0,
        1,
        &[
            Op::CreateView {
                id: 1,
                node_type: NodeType::View,
            },
            Op::CreateView {
                id: 2,
                node_type: NodeType::View,
            },
            Op::CreateView {
                id: 3,
                node_type: NodeType::Svg,
            },
            Op::CreateView {
                id: 4,
                node_type: NodeType::View,
            },
            Op::CreateView {
                id: 5,
                node_type: NodeType::Svg,
            },
            style(
                3,
                &[
                    (StyleId::Width, StyleValue::Number(16.0)),
                    (StyleId::Height, StyleValue::Number(11.0)),
                ],
            ),
            Op::SetChildren {
                id: 2,
                children: vec![3],
            },
            Op::SetChildren {
                id: 4,
                children: vec![5],
            },
            Op::SetChildren {
                id: 1,
                children: vec![2, 4],
            },
            Op::AttachRoot { id: 1 },
        ],
    )
    .unwrap();
    k.compute_layout(1, offer()).unwrap();
    assert!(
        !k.awaits_host_size(key(&k, 2)),
        "definite point-sized svg needs no host intrinsic report"
    );
    assert!(
        k.awaits_host_size(key(&k, 4)),
        "unsized svg still awaits host intrinsic report"
    );
}
