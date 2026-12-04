//! Native semantic faces and pre-publication height-for-width. LLP 1069.011.001.
use exact_kernel::wire::Op;
use exact_kernel::*;
use std::cell::RefCell;
use std::rc::Rc;

type Answers = Rc<RefCell<(bool, Vec<ButtonMeasureRequest>)>>;
struct Buttons(Answers);
impl TextMeasurer for Buttons {
    fn button_measure(&mut self, request: &ButtonMeasureRequest) -> Option<ButtonMeasure> {
        let mut state = self.0.borrow_mut();
        state.1.push(request.clone());
        let width = match request.width {
            AxisOffer::Definite(w) => w.min(240.0),
            AxisOffer::MinContent => 40.0,
            AxisOffer::MaxContent => 240.0,
        };
        Some(ButtonMeasure {
            width,
            height: 20.0 * (240.0 / width.max(1.0)).ceil() + 16.0,
            provisional: state.0,
        })
    }
    fn measure(&mut self, request: &TextMeasureRequest<'_>) -> TextMetrics {
        MonospaceMeasurer::default().measure(request)
    }
}
fn rows(rows: &[(StyleId, &str)]) -> Box<StyleProps> {
    let mut s = StyleProps::default();
    for &(id, value) in rows {
        let value = value
            .parse()
            .map_or_else(|_| StyleValue::Text(value.into()), StyleValue::Number);
        s.set_dynamic(id, &value).unwrap();
    }
    Box::new(s)
}
fn patch(k: &mut Kernel, id: u32, values: &[(StyleId, &str)]) {
    k.apply(
        0,
        0,
        &[Op::SetStyle {
            id,
            patch: rows(values),
        }],
    )
    .unwrap();
}
fn prop(id: u32, prop: PropId, value: &str) -> Op {
    Op::SetProp {
        id,
        prop,
        value: PropValue::Str(value.into()),
    }
}
fn tree(measurer: Box<dyn TextMeasurer>) -> Kernel {
    let mut k = Kernel::new(measurer);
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
                node_type: NodeType::Control,
            },
            Op::CreateView {
                id: 3,
                node_type: NodeType::Text,
            },
            Op::CreateView {
                id: 4,
                node_type: NodeType::Text,
            },
            Op::CreateView {
                id: 5,
                node_type: NodeType::Image,
            },
            prop(2, PropId::Type, "button"),
            prop(2, PropId::ButtonStyle, "filled"),
            prop(3, PropId::Text, "A long title"),
            prop(4, PropId::Text, "A subtitle"),
            prop(5, PropId::ImageSource, "symbol:send"),
            Op::SetStyle {
                id: 1,
                patch: rows(&[
                    (StyleId::Display, "flex"),
                    (StyleId::FlexDirection, "column"),
                    (StyleId::AlignItems, "start"),
                    (StyleId::FontSize, "30"),
                    (StyleId::FontWeight, "800"),
                    (StyleId::TextColor, "red"),
                ]),
            },
            Op::SetStyle {
                id: 2,
                patch: rows(&[(StyleId::BoxSizing, "border-box")]),
            },
            Op::SetChildren {
                id: 2,
                children: vec![5, 3, 4],
            },
            Op::SetChildren {
                id: 1,
                children: vec![2],
            },
            Op::AttachRoot { id: 1 },
        ],
    )
    .unwrap();
    k
}
fn layout(k: &mut Kernel) -> Frame {
    k.compute_layout(1, Offer::definite(500.0, 500.0)).unwrap();
    k.node(2).unwrap().frame
}
#[test]
fn a_host_measurement_is_the_first_frame_and_wraps_at_each_width() {
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    let frame = layout(&mut k);
    assert_eq!((frame.width, frame.height), (240.0, 36.0));
    patch(&mut k, 2, &[(StyleId::Width, "80")]);
    let frame = layout(&mut k);
    assert_eq!((frame.width, frame.height), (80.0, 76.0));
    assert!(answers
        .borrow()
        .1
        .iter()
        .any(|r| r.width == AxisOffer::Definite(80.0)));
    patch(&mut k, 2, &[(StyleId::Width, "120")]);
    let frame = layout(&mut k);
    assert_eq!((frame.width, frame.height), (120.0, 56.0));
    let request = answers.borrow().1.last().unwrap().clone();
    assert_eq!(request.face.subtitle.as_deref(), Some("A subtitle"));
    assert_eq!(request.face.symbol.as_deref(), Some("send"));
    assert_eq!(request.button_style.as_deref(), Some("filled"));
    assert_eq!(k.provisional_layouts(), 0);
}
#[test]
fn a_flex_button_shrinks_to_the_hosts_min_content_and_remeasures_height() {
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    patch(&mut k, 1, &[(StyleId::FlexDirection, "row")]);
    k.compute_layout(1, Offer::definite(100.0, 500.0)).unwrap();
    let frame = k.node(2).unwrap().frame;
    assert_eq!(frame.width, 100.0);
    assert_eq!(frame.height, 76.0);
    assert!(answers
        .borrow()
        .1
        .iter()
        .any(|r| r.width == AxisOffer::MinContent));
    k.compute_layout(1, Offer::definite(20.0, 500.0)).unwrap();
    assert_eq!(
        k.node(2).unwrap().frame.width,
        40.0,
        "auto minimum keeps the host's unbreakable run"
    );
}
#[test]
fn authored_padding_is_counted_once_in_offer_and_geometry() {
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    patch(
        &mut k,
        2,
        &[
            (StyleId::Width, "80"),
            (StyleId::PaddingTop, "8"),
            (StyleId::PaddingBottom, "8"),
            (StyleId::PaddingLeft, "10"),
            (StyleId::PaddingRight, "10"),
        ],
    );
    let frame = layout(&mut k);
    assert_eq!((frame.width, frame.height), (80.0, 76.0));
    assert!(answers
        .borrow()
        .1
        .iter()
        .any(|r| r.width == AxisOffer::Definite(80.0)));
    patch(&mut k, 2, &[(StyleId::Height, "100")]);
    assert_eq!(layout(&mut k).height, 100.0);
}
#[test]
fn unknown_keeps_default_then_host_intrinsic_size() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    let frame = layout(&mut k);
    assert_eq!(
        (frame.width, frame.height),
        ControlKind::Button.default_size(16.0)
    );
    k.set_intrinsic_size(2, Some((99.0, 44.0))).unwrap();
    let frame = layout(&mut k);
    assert_eq!((frame.width, frame.height), (99.0, 44.0));
}
#[test]
fn provisional_answers_are_counted_and_requeried_without_a_tree_edit() {
    let answers = Rc::new(RefCell::new((true, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    layout(&mut k);
    assert_eq!(k.provisional_layouts(), 1);
    layout(&mut k);
    assert_eq!(k.provisional_layouts(), 2);
    answers.borrow_mut().0 = false;
    layout(&mut k);
    assert_eq!(k.provisional_layouts(), 2);
    answers.borrow_mut().0 = true;
    patch(&mut k, 1, &[(StyleId::Display, "none")]);
    layout(&mut k);
    assert_eq!(
        k.provisional_layouts(),
        2,
        "hidden controls are not measured"
    );
}
#[test]
fn the_face_has_a_subtitle_and_all_four_placements() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    for (direction, children, placement) in [
        ("row", vec![5, 3, 4], ButtonImagePlacement::Leading),
        ("row", vec![3, 4, 5], ButtonImagePlacement::Trailing),
        ("column", vec![5, 3, 4], ButtonImagePlacement::Top),
        ("column", vec![3, 4, 5], ButtonImagePlacement::Bottom),
    ] {
        patch(&mut k, 2, &[(StyleId::FlexDirection, direction)]);
        k.apply(0, 1, &[Op::SetChildren { id: 2, children }])
            .unwrap();
        let face = k.press_face(2).unwrap();
        assert_eq!(face.placement, placement);
        assert_eq!(face.title.as_deref(), Some("A long title"));
        assert_eq!(face.subtitle.as_deref(), Some("A subtitle"));
        assert!(
            !face.fits,
            "subtitle faces do not fit one-title projections"
        );
    }
}

#[test]
fn display_none_children_leave_the_face_and_its_styles() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    // An `aria-hidden` text is drawn, so it stays in the face.
    let hidden_from_readers = Op::SetProp {
        id: 4,
        prop: PropId::AccessibilityElementsHidden,
        value: PropValue::Bool(true),
    };
    k.apply(0, 2, &[hidden_from_readers]).unwrap();
    patch(
        &mut k,
        3,
        &[(StyleId::Display, "none"), (StyleId::FontSize, "20")],
    );
    patch(&mut k, 4, &[(StyleId::FontSize, "24")]);
    let text = k.press_face(2).unwrap();
    let style = k.button_face_style(2).unwrap();

    // A second symbol 7 after the first, which is then hidden.
    k.apply(
        0,
        3,
        &[
            Op::CreateView {
                id: 7,
                node_type: NodeType::Image,
            },
            prop(7, PropId::ImageSource, "symbol:star"),
            Op::SetStyle {
                id: 7,
                patch: rows(&[(StyleId::FontSize, "12")]),
            },
            Op::SetChildren {
                id: 2,
                children: vec![5, 3, 4, 7],
            },
        ],
    )
    .unwrap();
    patch(
        &mut k,
        5,
        &[(StyleId::Display, "none"), (StyleId::FontSize, "10")],
    );
    let second = k.press_face(2).unwrap();
    let second_style = k.button_face_style(2).unwrap();
    patch(&mut k, 7, &[(StyleId::Display, "none")]);
    let image = k.press_face(2).unwrap();

    k.apply(
        0,
        4,
        &[
            Op::CreateView {
                id: 6,
                node_type: NodeType::View,
            },
            Op::SetChildren {
                id: 2,
                children: vec![4, 6],
            },
        ],
    )
    .unwrap();
    let shown_box = k.press_face(2).unwrap().fits;
    patch(&mut k, 6, &[(StyleId::Visibility, "hidden")]);
    let invisible_box = k.press_face(2).unwrap().fits;
    patch(&mut k, 6, &[(StyleId::Display, "none")]);
    let removed_box = k.press_face(2).unwrap().fits;

    assert_eq!(
        (
            (text.title.as_deref(), text.subtitle.as_deref(), text.fits),
            (style.title.font_size, style.subtitle.is_some()),
            (
                second.symbol.as_deref(),
                second.leading,
                second.fits,
                second_style.symbol.font_size,
            ),
            (image.symbol.as_deref(), image.leading),
            (shown_box, invisible_box, removed_box),
        ),
        (
            (Some("A subtitle"), None, true),
            (24.0, false),
            (Some("star"), false, true, 12.0),
            (None, false),
            (false, false, true)
        ),
    );
}

#[test]
fn a_custom_button_that_shows_leaves_out_what_visibility_hides_in_it() {
    let mut k = Kernel::with_monospace();
    let create = |id, node_type| Op::CreateView { id, node_type };
    let children = |id, ids: &[u32]| Op::SetChildren {
        id,
        children: ids.to_vec(),
    };
    let set_visibility = |k: &mut Kernel, id, value| {
        patch(k, id, &[(StyleId::Visibility, value)]);
    };
    k.apply(
        0,
        1,
        &[
            create(1, NodeType::View),
            create(2, NodeType::Pressable),
            create(3, NodeType::Text),
            create(4, NodeType::Image),
            create(5, NodeType::Text),
            create(6, NodeType::View),
            create(7, NodeType::Text),
            create(8, NodeType::Image),
            create(9, NodeType::Text),
            create(10, NodeType::View),
            create(11, NodeType::Text),
            prop(1, PropId::SemanticTag, "header"),
            prop(3, PropId::Text, "Debug"),
            prop(4, PropId::ImageSource, "symbol:star"),
            prop(5, PropId::Text, "Save"),
            prop(7, PropId::Text, "Inherited"),
            prop(8, PropId::ImageSource, "nested.png"),
            prop(9, PropId::Text, "Visible"),
            prop(11, PropId::Text, "3"),
            children(6, &[7, 8, 9]),
            children(10, &[11]),
            children(2, &[3, 4, 5, 10, 6]),
            children(1, &[2]),
            Op::AttachRoot { id: 1 },
        ],
    )
    .unwrap();
    patch(&mut k, 10, &[(StyleId::BackgroundColor, "red")]);
    set_visibility(&mut k, 9, "visible");
    set_visibility(&mut k, 6, "hidden");
    let whole = k.press_face(2).unwrap();
    assert_eq!(whole.title.as_deref(), Some("Debug"));
    assert_eq!(whole.subtitle.as_deref(), Some("Save"));
    assert_eq!(whole.symbol.as_deref(), Some("star"));
    assert_eq!(whole.badge.as_deref(), Some("3"));

    set_visibility(&mut k, 3, "hidden");
    set_visibility(&mut k, 4, "collapse");
    let shows = |k: &Kernel, id| k.node(id).unwrap().shows_in_face();
    assert!(!shows(&k, 3));
    assert!(!shows(&k, 4));
    assert!(shows(&k, 6));
    assert!(!shows(&k, 7));
    assert!(!shows(&k, 8));
    assert!(shows(&k, 9));

    k.apply(0, 2, &[children(2, &[3, 4, 5, 10])]).unwrap();
    let face = k.press_face(2).unwrap();
    assert_eq!(face.title.as_deref(), Some("Save"));
    assert_eq!(face.subtitle, None);
    assert_eq!(face.symbol, None);
    assert!(face.fits);
    assert_eq!(face.badge.as_deref(), Some("3"));

    k.apply(0, 3, &[prop(4, PropId::ImageSource, "star.png")])
        .unwrap();
    let face = k.press_face(2).unwrap();
    assert_eq!(face.image, None);
    assert!(!face.raster && face.fits);

    set_visibility(&mut k, 11, "visible");
    set_visibility(&mut k, 10, "hidden");
    assert!(shows(&k, 10));
    assert!(shows(&k, 11));
    assert_eq!(k.press_face(2).unwrap().item_badge, None);
    set_visibility(&mut k, 10, "visible");
    set_visibility(&mut k, 11, "hidden");
    assert_eq!(k.press_face(2).unwrap().item_badge, None);

    k.apply(
        0,
        4,
        &[
            prop(4, PropId::ImageSource, "symbol:star"),
            children(2, &[3, 4, 5, 10, 6]),
        ],
    )
    .unwrap();
    // The button's own value, or one it inherits, hides none of its face.
    let shown = k.press_face(2).unwrap();
    assert_eq!(
        (shown.title.as_deref(), shown.symbol.as_deref(), shown.fits),
        (Some("Save"), None, false)
    );
    set_visibility(&mut k, 2, "hidden");
    assert_eq!(k.press_face(2).unwrap(), shown);
    set_visibility(&mut k, 1, "hidden");
    k.apply(
        0,
        5,
        &[Op::ClearStyle {
            id: 2,
            mask: StyleMask::of(StyleId::Visibility),
            written: false,
        }],
    )
    .unwrap();
    assert_eq!(k.press_face(2).unwrap(), shown);
    for id in [3, 4, 6, 11] {
        k.apply(
            0,
            6,
            &[Op::ClearStyle {
                id,
                mask: StyleMask::of(StyleId::Visibility),
                written: false,
            }],
        )
        .unwrap();
    }
    assert_eq!(k.press_face(2).unwrap(), whole);
}

#[test]
fn a_native_button_reads_its_children_whatever_their_visibility() {
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    let frame = layout(&mut k);
    let face = k.press_face(2).unwrap();
    let hide = |id| Op::SetStyle {
        id,
        patch: rows(&[(StyleId::Visibility, "hidden")]),
    };

    let receipt = k.apply(0, 2, &[hide(3), hide(5)]).unwrap();
    assert!(!receipt.layout_invalidated);
    assert_eq!(k.press_face(2).unwrap(), face);
    assert_eq!(layout(&mut k), frame);
    // A button whose children are hidden before its first layout is measured
    // with them.
    answers.borrow_mut().1.clear();
    let mut fresh = tree(Box::new(Buttons(answers.clone())));
    fresh.apply(0, 2, &[hide(3), hide(5)]).unwrap();
    assert_eq!(layout(&mut fresh), frame);
    assert!(answers
        .borrow()
        .1
        .iter()
        .all(|request| request.face == face));

    // A panel tab's badge is a box, which Contract lets an author hide.
    k.apply(
        0,
        3,
        &[
            Op::CreateView {
                id: 6,
                node_type: NodeType::View,
            },
            prop(2, PropId::AccessibilityRole, "tab"),
            prop(2, PropId::AccessibilityControls, "panel"),
            Op::SetStyle {
                id: 6,
                patch: rows(&[(StyleId::BackgroundColor, "red")]),
            },
            Op::SetChildren {
                id: 2,
                children: vec![5, 3, 6],
            },
        ],
    )
    .unwrap();
    let face = k.press_face(2).unwrap();
    assert!(face.item_badge.is_some());
    k.apply(0, 4, &[hide(6)]).unwrap();
    assert_eq!(k.press_face(2).unwrap(), face);
}

#[test]
fn button_faces_measure_text_with_the_titles_effective_white_space() {
    let source = "  a\t b \n x\u{a0}\u{2003}y  ";
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    k.set_env(env(17.0)).unwrap();
    k.apply(
        0,
        2,
        &[prop(3, PropId::Text, source), prop(4, PropId::Text, source)],
    )
    .unwrap();
    patch(&mut k, 4, &[(StyleId::WhiteSpace, "pre")]);
    for (value, white_space, expected) in [
        ("pre", WhiteSpace::Pre, source),
        ("pre-wrap", WhiteSpace::PreWrap, source),
        ("pre-line", WhiteSpace::PreLine, "a b\nx\u{a0}\u{2003}y"),
        ("normal", WhiteSpace::Normal, "a b x\u{a0}\u{2003}y"),
        ("nowrap", WhiteSpace::Nowrap, "a b x\u{a0}\u{2003}y"),
    ] {
        patch(&mut k, 2, &[(StyleId::WhiteSpace, value)]);
        answers.borrow_mut().1.clear();
        layout(&mut k);
        let face = k.press_face(2).unwrap();
        assert_eq!(face.title.as_deref(), Some(expected), "{value}");
        assert_eq!(face.subtitle.as_deref(), Some(source));
        let state = answers.borrow();
        assert!(!state.1.is_empty(), "{value} must remeasure the face");
        for request in &state.1 {
            assert_eq!(request.face.title.as_deref(), Some(expected));
            assert_eq!(request.style.title.white_space, white_space);
            assert_eq!(request.face.subtitle.as_deref(), Some(source));
            assert_eq!(
                request.style.subtitle.as_ref().unwrap().white_space,
                WhiteSpace::Pre
            );
        }
    }
    patch(&mut k, 2, &[(StyleId::WhiteSpace, "normal")]);
    patch(&mut k, 3, &[(StyleId::WhiteSpace, "pre-wrap")]);
    answers.borrow_mut().1.clear();
    layout(&mut k);
    let state = answers.borrow();
    assert!(!state.1.is_empty());
    for request in &state.1 {
        assert_eq!(request.face.title.as_deref(), Some(source));
        assert_eq!(request.style.title.white_space, WhiteSpace::PreWrap);
    }
}

#[test]
fn custom_button_faces_inherit_white_space_while_native_buttons_reset_it() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    patch(&mut k, 1, &[(StyleId::WhiteSpace, "pre")]);
    k.apply(0, 2, &[prop(3, PropId::Text, " a  b\nx ")])
        .unwrap();
    assert_eq!(k.press_face(2).unwrap().title.as_deref(), Some("a b x"));
    k.apply(
        0,
        3,
        &[
            Op::CreateView {
                id: 6,
                node_type: NodeType::Pressable,
            },
            Op::SetChildren {
                id: 2,
                children: vec![],
            },
            Op::SetChildren {
                id: 6,
                children: vec![3],
            },
            Op::SetChildren {
                id: 1,
                children: vec![6],
            },
        ],
    )
    .unwrap();
    assert_eq!(k.press_face(6).unwrap().title.as_deref(), Some(" a  b\nx "));
}

fn font(size: f32) -> ControlFont {
    ControlFont {
        family: "Platform".into(),
        family_id: 7,
        size,
        weight: 500,
        style: FontStyle::Normal,
    }
}
fn env(size: f32) -> Env {
    Env {
        control_text_styles: Some(ControlTextStyles {
            field: font(16.0),
            textarea: font(16.0),
            button: font(size),
        }),
        ..Env::default()
    }
}
#[test]
fn computed_rows_keep_authored_provenance_and_the_child_wins() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    let face_rows = [
        (StyleId::FontStretch, "75%"),
        (StyleId::FontVariationSettings, r#""wght" 300"#),
        (StyleId::FontOpticalSizing, "none"),
    ];
    patch(&mut k, 1, &face_rows);
    let check_runs = |k: &Kernel| {
        let runs = k.node(2).unwrap().text_runs();
        assert_eq!(runs.len(), 2);
        for (run, id) in runs.iter().zip([3, 4]) {
            assert_eq!(run.style, k.node(id).unwrap().text_style());
        }
    };
    check_runs(&k);
    let s = k.button_face_style(2).unwrap();
    assert_eq!(s.title.font_size, 30.0, "web inherits page typography");
    assert!(
        !s.title.mask.has(StyleId::FontSize),
        "an ancestor is not authored face typography"
    );
    assert_eq!(s.title.text_align, TextAlign::Center);
    k.set_env(env(17.0)).unwrap();
    check_runs(&k);
    let s = k.button_face_style(2).unwrap();
    assert_eq!(s.title.font_size, 17.0, "Apple stops ancestor typography");
    assert_eq!(s.title.font_weight, 500);
    assert!(!s.title.mask.has(StyleId::FontSize));
    let (defaults, authored) = (StyleProps::default(), rows(&face_rows));
    let title = k.node(3).unwrap().computed_style(StyleMask::TEXT);
    for (row, _) in face_rows {
        assert_eq!(title.get(row), defaults.get(row), "{row:?} stops too");
        assert_ne!(authored.get(row), defaults.get(row), "{row:?}");
        assert!(title.mask.has(row), "hosts must receive reset {row:?}");
    }
    patch(&mut k, 2, &face_rows);
    let title = k.node(3).unwrap().computed_style(StyleMask::TEXT);
    for (row, _) in face_rows {
        assert_eq!(title.get(row), authored.get(row), "{row:?} on the button");
    }
    patch(
        &mut k,
        2,
        &[
            (StyleId::FontSize, "20"),
            (StyleId::FontWeight, "600"),
            (StyleId::LineClamp, "2"),
            (StyleId::ColumnGap, "4"),
            (StyleId::RowGap, "10"),
            (StyleId::PaddingTop, "1em"),
            (StyleId::BorderRadiusTopLeft, "12"),
            (StyleId::ControlSize, "large"),
            (StyleId::ControlCornerStyle, "capsule"),
        ],
    );
    patch(
        &mut k,
        3,
        &[(StyleId::FontSize, "24"), (StyleId::TextColor, "blue")],
    );
    patch(&mut k, 4, &[(StyleId::FontWeight, "400")]);
    patch(
        &mut k,
        5,
        &[
            (StyleId::TintColor, "green"),
            (StyleId::SymbolRendering, "multicolor"),
            (StyleId::FontSize, "32"),
            (StyleId::FontWeight, "700"),
        ],
    );
    let s = k.button_face_style(2).unwrap();
    assert_eq!(s.title.font_size, 24.0);
    assert_eq!(s.title.font_weight, 600);
    assert_eq!(s.title.line_clamp, 2);
    assert!(s.title.mask.has(StyleId::LineClamp));
    assert!(s.title.mask.has(StyleId::TextColor));
    assert_eq!(s.subtitle.unwrap().font_weight, 400);
    assert_eq!(s.symbol.font_size, 32.0);
    assert_eq!(s.symbol.font_weight, 700);
    assert!(s.symbol.mask.has(StyleId::TintColor));
    assert!(s.symbol.mask.has(StyleId::SymbolRendering));
    check_runs(&k);
    assert_eq!(s.image_gap, Some(4.0));
    assert_eq!(s.button.padding_top, Dimension::Points(20.0));
    assert!(s.button.mask.has(StyleId::BorderRadiusTopLeft));
    assert_eq!(s.button.control_size, ControlSize::Large);
    assert_eq!(s.button.control_corner_style, ControlCornerStyle::Capsule);
    patch(&mut k, 2, &[(StyleId::FlexDirection, "column")]);
    assert_eq!(k.button_face_style(2).unwrap().image_gap, Some(10.0));
}
#[test]
fn an_environment_change_resolves_button_em_lengths_and_invalidates_layout() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    k.set_env(env(17.0)).unwrap();
    patch(&mut k, 2, &[(StyleId::PaddingTop, "1em")]);
    layout(&mut k);
    assert!(k.set_env(env(22.0)).unwrap());
    assert_eq!(
        k.button_face_style(2).unwrap().button.padding_top,
        Dimension::Points(22.0)
    );
    assert_eq!(k.button_face_style(2).unwrap().title.font_size, 22.0);
    layout(&mut k);
}
#[test]
fn an_invalid_button_measure_is_refused_before_geometry_publication() {
    struct Invalid;
    impl TextMeasurer for Invalid {
        fn button_measure(&mut self, _: &ButtonMeasureRequest) -> Option<ButtonMeasure> {
            Some(ButtonMeasure {
                width: f32::NAN,
                height: 34.0,
                provisional: false,
            })
        }
        fn measure(&mut self, request: &TextMeasureRequest<'_>) -> TextMetrics {
            MonospaceMeasurer::default().measure(request)
        }
    }
    let mut k = tree(Box::new(Invalid));
    assert!(matches!(
        k.compute_layout(1, Offer::definite(500.0, 500.0)),
        Err(KernelError::Layout(LayoutError::InvalidButtonMeasure(2)))
    ));
    assert_eq!(k.node(2).unwrap().frame, Frame::default());
}

#[test]
fn changing_button_style_requests_layout_in_the_same_commit() {
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    layout(&mut k);
    let receipt = k
        .apply(0, 2, &[prop(2, PropId::ButtonStyle, "plain")])
        .unwrap();
    assert!(receipt.layout_invalidated);
    layout(&mut k);
    assert_eq!(
        answers.borrow().1.last().unwrap().button_style.as_deref(),
        Some("plain")
    );
    let receipt = k
        .apply(
            0,
            3,
            &[Op::ClearProp {
                id: 2,
                prop: PropId::ButtonStyle,
            }],
        )
        .unwrap();
    assert!(receipt.layout_invalidated);
    layout(&mut k);
    // With none written the kernel names none: what an unsaid button draws
    // is each platform's default, which its host holds (LLP 1115.000 D15).
    assert_eq!(answers.borrow().1.last().unwrap().button_style, None);
}

#[test]
fn ordinary_buttons_reset_ancestor_transforms_while_projected_faces_keep_them() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    patch(&mut k, 1, &[(StyleId::TextTransform, "uppercase")]);
    assert_eq!(
        k.press_face(2).unwrap().title.as_deref(),
        Some("A long title")
    );
    k.set_env(env(17.0)).unwrap();
    assert_eq!(
        k.press_face(2).unwrap().title.as_deref(),
        Some("A long title")
    );
    k.apply(0, 2, &[prop(2, PropId::AccessibilityRole, "tab")])
        .unwrap();
    assert_eq!(
        k.press_face(2).unwrap().title.as_deref(),
        Some("A LONG TITLE")
    );
}

#[test]
fn unrelated_layout_does_not_remeasure_native_buttons() {
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    layout(&mut k);
    answers.borrow_mut().1.clear();
    patch(&mut k, 1, &[(StyleId::Height, "600")]);
    layout(&mut k);
    assert_eq!(answers.borrow().1.len(), 0);
}

#[test]
fn root_font_changes_refresh_cached_button_faces_under_a_fixed_ancestor_font() {
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    for size in ["mini", "small", "medium", "large"] {
        patch(&mut k, 2, &[(StyleId::ControlSize, size)]);
        for root in [16.0, 12.0, 24.0, 16.0] {
            k.set_root_font_size(root).unwrap();
            k.apply(0, 1, &[]).unwrap();
            answers.borrow_mut().1.clear();
            layout(&mut k);
            let state = answers.borrow();
            assert!(!state.1.is_empty(), "{size} at root {root} remeasures");
            for request in &state.1 {
                assert_eq!(request.style.root_font_size, root);
                assert_eq!(request.style.title.font_size, 30.0);
                assert!(!request.style.title.mask.has(StyleId::FontSize));
            }
            assert_eq!(k.button_face_style(2).unwrap().root_font_size, root);
            drop(state);
            answers.borrow_mut().1.clear();
            layout(&mut k);
            assert!(
                answers.borrow().1.is_empty(),
                "unchanged root reuses offers"
            );
        }
    }
}

#[test]
fn two_text_custom_face_keeps_the_projected_name() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    k.apply(
        0,
        2,
        &[
            Op::CreateView {
                id: 6,
                node_type: NodeType::Pressable,
            },
            prop(3, PropId::Text, "Account"),
            prop(4, PropId::Text, "alice@example.com"),
            Op::SetChildren {
                id: 2,
                children: vec![],
            },
            Op::SetChildren {
                id: 6,
                children: vec![3, 4],
            },
            Op::SetChildren {
                id: 1,
                children: vec![6],
            },
        ],
    )
    .unwrap();
    let face = k.press_face(6).unwrap();
    // Projections take the semantic title only for a fitting face; otherwise
    // they join the rendered children, as menu rows did before subtitles.
    let name = if face.fits {
        face.title.unwrap()
    } else {
        [3, 4]
            .iter()
            .map(|&id| k.node(id).unwrap().props.str(PropId::Text).unwrap())
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(name, "Account alice@example.com");
}

#[test]
fn hosts_receive_resolved_padding_and_each_corner() {
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    patch(&mut k, 1, &[(StyleId::Width, "300")]);
    patch(
        &mut k,
        2,
        &[
            (StyleId::Width, "80"),
            (StyleId::PaddingTop, "10%"),
            (StyleId::PaddingRight, "calc(5% + 2px)"),
            (StyleId::PaddingBottom, "3"),
            (StyleId::PaddingLeft, "4"),
            (StyleId::BorderRadiusTopLeft, "5"),
            (StyleId::BorderRadiusTopRight, "6"),
            (StyleId::BorderRadiusBottomRight, "7"),
            (StyleId::BorderRadiusBottomLeft, "8"),
        ],
    );
    layout(&mut k);
    let s = k.button_face_style(2).unwrap().button;
    assert_eq!(s.padding_top, Dimension::Points(30.0));
    assert_eq!(s.padding_right, Dimension::Points(17.0));
    assert_eq!(
        [
            s.border_radius_top_left.clone(),
            s.border_radius_top_right.clone(),
            s.border_radius_bottom_right.clone(),
            s.border_radius_bottom_left.clone()
        ],
        [
            Dimension::Points(5.0),
            Dimension::Points(6.0),
            Dimension::Points(7.0),
            Dimension::Points(8.0)
        ]
    );
    assert!(s.mask.has(StyleId::PaddingTop));
    let state = answers.borrow();
    let s = &state.1.last().unwrap().style.button;
    assert_eq!(s.padding_top, Dimension::Points(30.0));
    assert_eq!(s.padding_right, Dimension::Points(17.0));
}

#[test]
fn control_size_selects_the_font_for_em_and_invalidates_descendants() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    let mut e = env(13.0);
    e.button_fonts = Some(ButtonFonts {
        mini: Some(font(9.0)),
        small: Some(font(11.0)),
        medium: Some(font(13.0)),
        large: Some(font(17.0)),
    });
    k.set_env(e.clone()).unwrap();
    patch(
        &mut k,
        2,
        &[(StyleId::ControlSize, "mini"), (StyleId::Width, "10em")],
    );
    patch(&mut k, 3, &[(StyleId::FontSize, "2em")]);
    assert_eq!(k.button_face_style(2).unwrap().title.font_size, 18.0);
    assert_eq!(layout(&mut k).width, 90.0);
    for (size, px) in [("small", 11.0), ("medium", 13.0), ("large", 17.0)] {
        let receipt = k
            .apply(
                0,
                3,
                &[Op::SetStyle {
                    id: 2,
                    patch: rows(&[(StyleId::ControlSize, size)]),
                }],
            )
            .unwrap();
        assert!(receipt.layout_invalidated);
        assert_eq!(k.button_face_style(2).unwrap().title.font_size, 2.0 * px);
        assert_eq!(layout(&mut k).width, 10.0 * px);
    }
    e.button_fonts.as_mut().unwrap().large = Some(font(20.0));
    assert!(k.set_env(e).unwrap());
    assert_eq!(layout(&mut k).width, 200.0);
    assert_eq!(k.button_face_style(2).unwrap().title.font_size, 40.0);
    assert!(k.set_env(env(13.0)).unwrap());
    assert_eq!(
        layout(&mut k).width,
        130.0,
        "old hosts retain their fallback"
    );
}

#[test]
fn face_edits_remeasure_then_the_next_layout_is_free() {
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    layout(&mut k);
    for op in [
        prop(3, PropId::Text, "New title"),
        prop(4, PropId::Text, "New subtitle"),
        prop(5, PropId::ImageSource, "symbol:add"),
        Op::SetStyle {
            id: 3,
            patch: rows(&[(StyleId::FontSize, "22")]),
        },
        Op::SetStyle {
            id: 5,
            patch: rows(&[(StyleId::TintColor, "blue")]),
        },
        Op::SetChildren {
            id: 2,
            children: vec![3, 4, 5],
        },
    ] {
        answers.borrow_mut().1.clear();
        k.apply(0, 3, &[op]).unwrap();
        layout(&mut k);
        assert!(
            !answers.borrow().1.is_empty(),
            "changed face must be measured"
        );
        answers.borrow_mut().1.clear();
        layout(&mut k);
        assert!(answers.borrow().1.is_empty(), "final offers must be reused");
    }
    let face = k.press_face(2).unwrap();
    assert_eq!(face.title.as_deref(), Some("New title"));
    assert_eq!(face.subtitle.as_deref(), Some("New subtitle"));
    assert_eq!(face.symbol.as_deref(), Some("add"));
}

#[test]
fn resolved_padding_tracks_containing_width_with_both_button_axes_fixed() {
    let answers = Rc::new(RefCell::new((false, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers)));
    patch(
        &mut k,
        2,
        &[
            (StyleId::Width, "80"),
            (StyleId::Height, "100"),
            (StyleId::PaddingTop, "10%"),
            (StyleId::PaddingLeft, "calc(5% + 2px)"),
        ],
    );
    for (width, top, left) in [(300.0, 30.0, 17.0), (200.0, 20.0, 12.0)] {
        patch(&mut k, 1, &[(StyleId::Width, &width.to_string())]);
        layout(&mut k);
        let s = k.button_face_style(2).unwrap().button;
        assert_eq!(s.padding_top, Dimension::Points(top));
        assert_eq!(s.padding_left, Dimension::Points(left));
    }
}

#[test]
fn clearing_control_size_and_authored_font_restore_the_platform_em_base() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    let mut e = env(13.0);
    e.button_fonts = Some(ButtonFonts {
        mini: Some(font(9.0)),
        ..ButtonFonts::default()
    });
    k.set_env(e.clone()).unwrap();
    patch(
        &mut k,
        2,
        &[
            (StyleId::ControlSize, "mini"),
            (StyleId::FontSize, "20"),
            (StyleId::Width, "10em"),
        ],
    );
    assert_eq!(layout(&mut k).width, 200.0);
    k.apply(
        0,
        3,
        &[Op::ClearStyle {
            id: 2,
            mask: StyleMask::of(StyleId::FontSize),
            written: false,
        }],
    )
    .unwrap();
    assert_eq!(layout(&mut k).width, 90.0);
    k.apply(
        0,
        4,
        &[Op::ClearStyle {
            id: 2,
            mask: StyleMask::of(StyleId::ControlSize),
            written: false,
        }],
    )
    .unwrap();
    assert_eq!(layout(&mut k).width, 130.0);
    e.button_fonts.as_mut().unwrap().mini = Some(font(f32::NAN));
    assert!(matches!(
        k.set_env(e),
        Err(KernelError::Layout(LayoutError::InvalidEnv))
    ));
}

#[test]
fn a_fully_sized_provisional_button_is_still_withheld() {
    let answers = Rc::new(RefCell::new((true, Vec::new())));
    let mut k = tree(Box::new(Buttons(answers.clone())));
    patch(
        &mut k,
        2,
        &[(StyleId::Width, "80"), (StyleId::Height, "100")],
    );
    layout(&mut k);
    assert_eq!(k.provisional_layouts(), 1);
    answers.borrow_mut().0 = false;
    layout(&mut k);
    assert_eq!(k.provisional_layouts(), 1);
    answers.borrow_mut().1.clear();
    layout(&mut k);
    assert!(answers.borrow().1.is_empty());
}

#[test]
fn unresolved_host_still_publishes_resolved_button_padding() {
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    patch(&mut k, 1, &[(StyleId::Width, "300")]);
    patch(&mut k, 2, &[(StyleId::PaddingTop, "10%")]);
    layout(&mut k);
    assert_eq!(
        k.button_face_style(2).unwrap().button.padding_top,
        Dimension::Points(30.0)
    );
}

#[test]
fn a_scale_only_measurement_revision_remeasures_without_a_tree_edit() {
    use std::cell::Cell;
    struct Scaled {
        scale: Rc<Cell<u64>>,
        calls: Rc<Cell<usize>>,
    }
    impl TextMeasurer for Scaled {
        fn measure_revision(&self) -> u64 {
            self.scale.get()
        }
        fn measure(&mut self, r: &TextMeasureRequest<'_>) -> TextMetrics {
            MonospaceMeasurer::default().measure(r)
        }
        fn button_measure(&mut self, _: &ButtonMeasureRequest) -> Option<ButtonMeasure> {
            self.calls.set(self.calls.get() + 1);
            let scale = self.scale.get() as f32;
            Some(ButtonMeasure {
                width: 100.0,
                height: (30.2 * scale).ceil() / scale,
                provisional: false,
            })
        }
    }
    let scale = Rc::new(Cell::new(1));
    let calls = Rc::new(Cell::new(0));
    let mut k = tree(Box::new(Scaled {
        scale: scale.clone(),
        calls: calls.clone(),
    }));
    assert_eq!(layout(&mut k).height, 31.0);
    let env = k.env();
    calls.set(0);
    scale.set(2);
    assert_eq!(layout(&mut k).height, 30.5);
    assert!(calls.get() > 0);
    assert_eq!(k.env(), env, "only the host scale changed");
    calls.set(0);
    layout(&mut k);
    assert_eq!(calls.get(), 0, "the new revision's offers are reused");
}

#[test]
fn an_image_in_a_title_or_a_badge_is_read_as_its_label() {
    // Tab 2 holds its title 3, whose runs are `One `, the image 7 and
    // ` two`, and a badge box 8 whose text 9 holds `3 `, the image 10 and
    // ` new`.
    let mut k = tree(Box::new(MonospaceMeasurer::default()));
    let create = |id, node_type| Op::CreateView { id, node_type };
    let children = |id, children: &[u32]| Op::SetChildren {
        id,
        children: children.to_vec(),
    };
    k.apply(
        0,
        2,
        &[
            create(6, NodeType::Text),
            create(7, NodeType::Image),
            create(8, NodeType::View),
            create(9, NodeType::Text),
            create(10, NodeType::Image),
            create(11, NodeType::Text),
            create(12, NodeType::Text),
            Op::ClearProp {
                id: 3,
                prop: PropId::Text,
            },
            prop(6, PropId::Text, "One "),
            prop(4, PropId::Text, " two"),
            prop(11, PropId::Text, "3 "),
            prop(12, PropId::Text, " new"),
            prop(2, PropId::AccessibilityRole, "tab"),
            prop(2, PropId::AccessibilityControls, "panel"),
            Op::SetStyle {
                id: 8,
                patch: rows(&[(StyleId::BackgroundColor, "red")]),
            },
            children(3, &[6, 7, 4]),
            children(9, &[11, 10, 12]),
            children(8, &[9]),
            children(2, &[3, 8]),
        ],
    )
    .unwrap();
    let read = |k: &Kernel| {
        let face = k.press_face(2).unwrap();
        (face.title.unwrap(), face.badge.unwrap())
    };
    assert_eq!(read(&k), ("One two".into(), "3 new".into()), "no label");
    k.apply(
        0,
        3,
        &[
            prop(7, PropId::AccessibilityLabel, "star"),
            prop(10, PropId::AccessibilityLabel, "moon"),
        ],
    )
    .unwrap();
    assert_eq!(read(&k), ("One star two".into(), "3 moon new".into()));
    let hidden = |id| Op::SetProp {
        id,
        prop: PropId::AccessibilityElementsHidden,
        value: PropValue::Bool(true),
    };
    k.apply(0, 4, &[hidden(7), hidden(10)]).unwrap();
    assert_eq!(read(&k), ("One two".into(), "3 new".into()), "aria-hidden");
}
