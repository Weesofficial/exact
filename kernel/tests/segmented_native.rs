//! A tablist or radio group an Apple host draws as its own segmented control
//! has, in the layout that places it, the size the host's measurer gives for
//! its segments (`Kernel::measure_segments`), so the host's report of its
//! control owes no layout; from that report on, the report stands. The
//! column is process-wide, so the cases share one test.
use exact_kernel::segmented::{AppleDraw, AppleKind};
use exact_kernel::style::metrics::{self, Column};
use exact_kernel::{
    ControlSize, HostCover, Kernel, MonospaceMeasurer, NodeType, Offer, Op, PropId, PropValue,
    SegmentFace, SegmentedRequest, StyleId, StyleProps, StyleValue, TextMeasureRequest,
    TextMeasurer, TextMetrics,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The reference measurer, and a segmented control 31 points tall (48 at
/// `large`), a point taller for each measuring revision and `extra` taller
/// still; its narrowest width 1, or on the Mac 10 points a letter and 20 a
/// symbol; with every request it was asked.
struct Segments {
    text: MonospaceMeasurer,
    asked: Rc<RefCell<Vec<SegmentedRequest>>>,
    revision: Rc<Cell<u64>>,
    extra: f32,
}

impl TextMeasurer for Segments {
    fn measure_revision(&self) -> u64 {
        self.revision.get()
    }
    fn measure(&mut self, request: &TextMeasureRequest<'_>) -> TextMetrics {
        self.text.measure(request)
    }
    fn segmented_size(&mut self, request: &SegmentedRequest) -> Option<(f32, f32)> {
        self.asked.borrow_mut().push(request.clone());
        let base = if request.control_size == ControlSize::Large {
            48.0
        } else {
            31.0
        };
        let width = (request.segments.iter())
            .map(|segment| match segment {
                SegmentFace::Title(title) => 10.0 * title.len() as f32,
                _ => 20.0,
            })
            .sum::<f32>();
        let width = if metrics::column() == Column::Mac {
            width
        } else {
            1.0
        };
        Some((width, base + self.revision.get() as f32 + self.extra))
    }
}

/// One tab or radio's content: words, a picture, a native button's symbol,
/// or a symbol over words.
#[derive(Clone, Copy)]
enum Member {
    Words(&'static str),
    Picture,
    NativeSymbol,
    SymbolOverWords(&'static str),
}

fn prop(id: u32, prop: PropId, value: impl Into<PropValue>) -> Op {
    Op::SetProp {
        id,
        prop,
        value: value.into(),
    }
}

fn style(id: u32, rows: &[(StyleId, &str)]) -> Op {
    let mut patch = StyleProps::default();
    for &(row, value) in rows {
        let value = value
            .parse::<f64>()
            .map_or_else(|_| StyleValue::Text(value.into()), StyleValue::Number);
        patch.set_dynamic(row, &value).unwrap();
    }
    patch.written = patch.mask;
    Op::SetStyle {
        id,
        patch: Box::new(patch),
    }
}

fn create(id: u32, node_type: NodeType) -> Op {
    Op::CreateView { id, node_type }
}

type Asked = Rc<RefCell<Vec<SegmentedRequest>>>;

/// A column (1) holding a group (2) of `role` whose buttons are 10, 11, …,
/// each holding `members[i]` from 20 + 10i on, each handling a press;
/// `rows` styles the group.
fn group(
    role: &str,
    members: &[Member],
    rows: &[(StyleId, &str)],
) -> (Kernel, Asked, Rc<Cell<u64>>) {
    build(NodeType::View, role, members, rows, true)
}

/// [`group`] of a box of `kind`, its buttons handling a press only where
/// `presses`.
fn build(
    kind: NodeType,
    role: &str,
    members: &[Member],
    rows: &[(StyleId, &str)],
    presses: bool,
) -> (Kernel, Asked, Rc<Cell<u64>>) {
    let member = if role == "tablist" { "tab" } else { "radio" };
    let (asked, revision) = (Asked::default(), Rc::new(Cell::new(0)));
    let measurer = Segments {
        text: MonospaceMeasurer::default(),
        asked: asked.clone(),
        revision: revision.clone(),
        extra: 0.0,
    };
    let mut k = Kernel::new(Box::new(measurer));
    let mut ops = vec![
        create(1, NodeType::View),
        create(2, kind),
        prop(2, PropId::AccessibilityRole, role),
        style(
            1,
            &[
                (StyleId::Display, "flex"),
                (StyleId::FlexDirection, "column"),
            ],
        ),
        style(2, &[(StyleId::Display, "flex")]),
    ];
    let mut buttons = Vec::new();
    for (i, content) in members.iter().enumerate() {
        let (button, inner) = (10 + i as u32, 20 + 10 * i as u32);
        buttons.push(button);
        let native = matches!(content, Member::NativeSymbol);
        ops.push(create(
            button,
            if native {
                NodeType::Control
            } else {
                NodeType::Pressable
            },
        ));
        if native {
            ops.push(prop(button, PropId::Type, "button"));
        }
        ops.push(prop(button, PropId::AccessibilityRole, member));
        let children = match *content {
            Member::Words(words) => {
                ops.extend([
                    create(inner, NodeType::Text),
                    prop(inner, PropId::Text, words),
                ]);
                vec![inner]
            }
            Member::Picture => {
                ops.extend([
                    create(inner, NodeType::Image),
                    prop(inner, PropId::ImageSource, "picture.png"),
                ]);
                vec![inner]
            }
            Member::NativeSymbol => {
                ops.extend([
                    create(inner, NodeType::Image),
                    prop(inner, PropId::ImageSource, "symbol:star"),
                ]);
                vec![inner]
            }
            Member::SymbolOverWords(words) => {
                ops.extend([
                    create(inner, NodeType::Image),
                    prop(inner, PropId::ImageSource, "symbol:star"),
                    create(inner + 1, NodeType::Text),
                    prop(inner + 1, PropId::Text, words),
                ]);
                vec![inner, inner + 1]
            }
        };
        ops.push(Op::SetChildren {
            id: button,
            children,
        });
    }
    ops.extend([
        Op::SetChildren {
            id: 2,
            children: buttons.clone(),
        },
        Op::SetChildren {
            id: 1,
            children: vec![2],
        },
        Op::AttachRoot { id: 1 },
    ]);
    if !rows.is_empty() {
        ops.push(style(2, rows));
    }
    k.apply(0, 1, &ops).unwrap();
    if presses {
        k.set_presses(&buttons);
    }
    (k, asked, revision)
}

fn height(k: &mut Kernel) -> f32 {
    k.compute_layout(1, Offer::definite(390., 800.)).unwrap();
    k.node(2).unwrap().frame.height
}

fn width(k: &mut Kernel) -> f32 {
    k.compute_layout(1, Offer::definite(390., 800.)).unwrap();
    k.node(2).unwrap().frame.width
}

const WORDS: [Member; 2] = [Member::Words("Reading"), Member::Words("Finished")];

/// What the kernel told the host it draws for each group whose decision changed since it last asked.
fn told(k: &mut Kernel) -> Vec<(u32, Option<AppleDraw>)> {
    k.take_apple_groups()
}

/// What the host is told it draws of members 10 and 11.
fn draw(kind: AppleKind, reports: bool) -> Option<AppleDraw> {
    Some(AppleDraw {
        kind,
        members: vec![10, 11],
        reports,
    })
}

/// A title segment of `words`.
fn title(words: &str) -> SegmentFace {
    SegmentFace::Title(words.into())
}

#[test]
fn a_segmented_control_has_its_hosts_measured_size_until_its_host_reports() {
    metrics::set_column(Column::Ios);
    let words_alone = {
        let (mut k, asked, _) = group("tablist", &WORDS, &[(StyleId::Appearance, "none")]);
        let h = height(&mut k);
        assert!(
            asked.borrow().is_empty(),
            "authored tabs are not asked about"
        );
        assert!(told(&mut k).is_empty());
        h
    };
    assert!(words_alone < 31.0, "{words_alone}");

    // iOS draws the control the kernel decides, at the height its measurer gives for the control size, whatever the
    // segments, in the first layout; the host is told once, and reports nothing
    let (mut k, asked, revision) = group("tablist", &WORDS, &[]);
    assert_eq!(height(&mut k), 31.0);
    let medium = SegmentedRequest {
        segments: Vec::new(),
        control_size: ControlSize::Medium,
    };
    assert_eq!(asked.borrow().as_slice(), std::slice::from_ref(&medium));
    assert_eq!(told(&mut k), [(2, draw(AppleKind::Segmented, false))]);
    k.apply(0, 2, &[prop(20, PropId::Text, "Read")]).unwrap();
    height(&mut k);
    assert_eq!(asked.borrow().len(), 1, "its words do not size it");
    assert!(told(&mut k).is_empty(), "nor change what is drawn");
    revision.set(1);
    assert_eq!(height(&mut k), 32.0, "new traits measure it again");
    assert_eq!(asked.borrow().len(), 2);
    height(&mut k);
    assert_eq!(
        asked.borrow().len(),
        2,
        "a layout that changes neither asks nothing"
    );
    // A control a hatch's look sizes reports its height, which stands until it withdraws it
    assert!(k.set_intrinsic_size(2, Some((1.0, 40.0))).unwrap());
    assert_eq!(height(&mut k), 40.0);
    assert!(k.set_intrinsic_size(2, None).unwrap());
    assert_eq!(height(&mut k), 32.0);

    // A kernel rehydrated with another measurer at the same revision asks it, as its answers are not the first's
    let mut rehydrated = k.rehydrate(Box::new(Segments {
        text: MonospaceMeasurer::default(),
        asked: Asked::default(),
        revision: Rc::new(Cell::new(1)),
        extra: 10.0,
    }));
    assert_eq!(height(&mut rehydrated), 42.0);

    // Pictures and native buttons' symbols are segments on iOS; a large control is asked as large
    let pictures = [Member::Picture, Member::Picture];
    let (mut k, _, _) = group("radiogroup", &pictures, &[]);
    assert_eq!(height(&mut k), 31.0, "a radio group is the same control");
    let symbols = [Member::NativeSymbol, Member::NativeSymbol];
    let (mut k, asked, _) = group("tablist", &symbols, &[(StyleId::ControlSize, "large")]);
    assert_eq!(height(&mut k), 48.0);
    assert_eq!(asked.borrow()[0].control_size, ControlSize::Large);

    // The control fills the group's content box, whatever box sizing layout gives the group: a border-box
    // group holds its padding and border, a safe-area reservation and a percentage of padding around it
    let padded = [
        (StyleId::BoxSizing, "border-box"),
        (StyleId::PaddingTop, "4px"),
        (StyleId::PaddingBottom, "6px"),
        (StyleId::PaddingLeft, "8px"),
        (StyleId::BorderWidthBottom, "2px"),
        (StyleId::BorderStyleBottom, "solid"),
    ];
    let (mut k, _, _) = group("tablist", &WORDS, &padded);
    assert_eq!(height(&mut k), 31.0 + 4.0 + 6.0 + 2.0);
    let reserved = [
        (StyleId::BoxSizing, "border-box"),
        (StyleId::SafeAreaPaddingTop, "12px"),
        (StyleId::ControlSize, "large"),
    ];
    let (mut k, _, _) = group("tablist", &WORDS, &reserved);
    assert_eq!(height(&mut k), 48.0 + 12.0);
    let resolved = [
        (StyleId::BoxSizing, "border-box"),
        (StyleId::PaddingTop, "10%"),
    ];
    let (mut k, _, _) = group("tablist", &WORDS, &resolved);
    let (mut authored, _, _) = group(
        "tablist",
        &WORDS,
        &[resolved[0], resolved[1], (StyleId::Appearance, "none")],
    );
    let padding = height(&mut authored) - words_alone;
    assert!(padding > 0.0);
    assert_eq!(
        height(&mut k),
        31.0 + padding,
        "the padding as layout resolves it"
    );
    // A border-box radio group with a percentage of padding and a size of its own: the control's height in its
    // content box
    let sized = [
        (StyleId::BoxSizing, "border-box"),
        (StyleId::Width, "100%"),
        (StyleId::PaddingTop, "10%"),
    ];
    let (mut k, _, _) = group("radiogroup", &WORDS, &sized);
    let (mut authored, _, _) = group(
        "radiogroup",
        &WORDS,
        &[sized[0], sized[1], sized[2], (StyleId::Appearance, "none")],
    );
    let padding = height(&mut authored) - words_alone;
    assert_eq!(height(&mut k), 31.0 + padding);

    // A tablist each of whose tabs is a symbol over its words is a tab bar, which fills its whole box: its host
    // reports its height less the padding it spans, as it takes the bottom safe area where it sits there
    let bar = [
        Member::SymbolOverWords("Home"),
        Member::SymbolOverWords("Saved"),
    ];
    let (mut k, asked, _) = group(
        "tablist",
        &bar,
        &[
            (StyleId::BoxSizing, "border-box"),
            (StyleId::PaddingTop, "10px"),
        ],
    );
    let tabs_alone = height(&mut k);
    assert!(asked.borrow().is_empty(), "a tab bar is not measured");
    assert_eq!(told(&mut k), [(2, draw(AppleKind::TabBar, true))]);
    assert!(k.set_intrinsic_size(2, Some((1.0, 39.0))).unwrap());
    assert_eq!(height(&mut k), 49.0);
    // A bar no taller than the padding it spans leaves the content box no least size
    assert!(k.set_intrinsic_size(2, Some((1.0, 0.0))).unwrap());
    assert_eq!(height(&mut k), tabs_alone);

    // A group under a host's cover has its control's height below the cover, where its host draws the control
    let (mut k, _, _) = group("radiogroup", &WORDS, &[]);
    k.set_host_cover(2, Some(HostCover::Edges([12.0, 0.0, 0.0, 0.0])))
        .unwrap();
    assert_eq!(height(&mut k), 31.0 + 12.0);
    let key = k.node(2).unwrap().key;
    assert_eq!(k.segment_clearance(key), Some([0.0, 12.0, 0.0, 0.0]));
    let (mut authored, _, _) = group("tablist", &WORDS, &[(StyleId::Appearance, "none")]);
    height(&mut authored);
    let key = authored.node(2).unwrap().key;
    assert_eq!(
        authored.segment_clearance(key),
        None,
        "a box drawn as authored"
    );

    // A tab bar that stops being one drops its host's report, which was of the bar
    let (mut k, _, _) = group("tablist", &bar, &[]);
    let tabs_alone = height(&mut k);
    k.set_intrinsic_size(2, Some((1.0, 80.0))).unwrap();
    assert_eq!(height(&mut k), 80.0);
    k.apply(0, 3, &[prop(20, PropId::ImageSource, "picture.png")])
        .unwrap();
    assert_eq!(height(&mut k), tabs_alone);
    k.apply(0, 4, &[prop(20, PropId::ImageSource, "symbol:star")])
        .unwrap();
    assert_eq!(
        height(&mut k),
        tabs_alone,
        "a tab bar again, until its host reports"
    );

    // Tabs that come to handle a press, and a new control size, are decided and measured again
    let (mut k, _, _) = build(NodeType::View, "tablist", &WORDS, &[], false);
    assert_eq!(height(&mut k), words_alone);
    k.set_presses(&[10, 11]);
    assert_eq!(height(&mut k), 31.0);
    k.apply(0, 2, &[style(2, &[(StyleId::ControlSize, "large")])])
        .unwrap();
    assert_eq!(height(&mut k), 48.0);

    // A member that cannot be a segment keeps the group as authored, and its host is told
    let (mut k, _, _) = group("tablist", &WORDS, &[]);
    height(&mut k);
    told(&mut k);
    k.apply(0, 2, &[prop(20, PropId::AccessibilityElementsHidden, true)])
        .unwrap();
    assert_eq!(height(&mut k), words_alone);
    assert_eq!(told(&mut k), [(2, None)]);

    // A role cleared and restored in one commit changes nothing its host is told; one cleared in a commit takes
    // the control's size, and restored is drawn again
    let (mut k, _, _) = group("tablist", &WORDS, &[]);
    height(&mut k);
    told(&mut k);
    k.apply(
        0,
        2,
        &[
            prop(2, PropId::AccessibilityRole, "group"),
            prop(2, PropId::AccessibilityRole, "tablist"),
        ],
    )
    .unwrap();
    assert_eq!(height(&mut k), 31.0);
    assert!(told(&mut k).is_empty());
    k.apply(0, 3, &[prop(2, PropId::AccessibilityRole, "group")])
        .unwrap();
    assert_eq!(height(&mut k), words_alone);
    assert_eq!(told(&mut k), [(2, None)]);
    k.apply(0, 4, &[prop(2, PropId::AccessibilityRole, "tablist")])
        .unwrap();
    assert_eq!(height(&mut k), 31.0);
    assert_eq!(told(&mut k), [(2, draw(AppleKind::Segmented, false))]);

    // A picture or a control with a group's role keeps its own size
    let (mut k, _, _) = group("tablist", &WORDS, &[]);
    k.apply(
        0,
        2,
        &[
            create(40, NodeType::Image),
            prop(40, PropId::AccessibilityRole, "tablist"),
            Op::SetChildren {
                id: 1,
                children: vec![2, 40],
            },
        ],
    )
    .unwrap();
    k.set_intrinsic_size(40, Some((24.0, 12.0))).unwrap();
    k.compute_layout(1, Offer::definite(390., 800.)).unwrap();
    let picture = k.node(40).unwrap().frame;
    assert_eq!(
        picture.width,
        2.0 * picture.height,
        "its reported size's ratio"
    );

    // A table's column header with the role is its native header's to size
    let (mut k, asked, _) = group("tablist", &WORDS, &[]);
    k.apply(
        0,
        2,
        &[
            create(60, NodeType::View),
            prop(60, PropId::SemanticTag, "thead"),
            create(61, NodeType::View),
            prop(61, PropId::SemanticTag, "tr"),
            prop(2, PropId::SemanticTag, "th"),
            Op::SetChildren {
                id: 61,
                children: vec![2],
            },
            Op::SetChildren {
                id: 60,
                children: vec![61],
            },
            Op::SetChildren {
                id: 1,
                children: vec![60],
            },
        ],
    )
    .unwrap();
    k.compute_layout(1, Offer::definite(390., 800.)).unwrap();
    assert!(asked.borrow().is_empty());
    assert!(told(&mut k).is_empty());
    // A column header in a body is a group like any other: the control inside the cell's padding
    k.apply(0, 3, &[prop(60, PropId::SemanticTag, "tbody")])
        .unwrap();
    assert_eq!(height(&mut k), 31.0 + 2.0);
    assert_eq!(told(&mut k), [(2, draw(AppleKind::Segmented, false))]);
    // Its row moved under a header group makes it a native header's again
    k.apply(
        0,
        4,
        &[
            create(62, NodeType::View),
            prop(62, PropId::SemanticTag, "thead"),
            Op::SetChildren {
                id: 60,
                children: vec![],
            },
            Op::SetChildren {
                id: 62,
                children: vec![61],
            },
            Op::SetChildren {
                id: 1,
                children: vec![60, 62],
            },
        ],
    )
    .unwrap();
    height(&mut k);
    assert_eq!(told(&mut k), [(2, None)]);

    // A member, or a member's child, out of flow or a shared element is still a member: the host draws members by
    // their ids, wherever their views are
    for op in [
        style(10, &[(StyleId::PositionType, "fixed")]),
        prop(10, PropId::Popover, "auto"),
        prop(10, PropId::SharedElement, "hero"),
        style(20, &[(StyleId::PositionType, "fixed")]),
    ] {
        let (mut k, _, _) = group("tablist", &WORDS, &[]);
        k.apply(0, 2, &[op]).unwrap();
        assert_eq!(height(&mut k), 31.0);
        assert_eq!(told(&mut k), [(2, draw(AppleKind::Segmented, false))]);
    }

    // Groups iOS keeps as authored
    let (mut unpressed, asked, _) = build(NodeType::View, "tablist", &WORDS, &[], false);
    height(&mut unpressed);
    assert!(
        asked.borrow().is_empty(),
        "tabs that handle no press are not segments"
    );
    assert!(told(&mut unpressed).is_empty());
    let (mut k, _, _) = group("tablist", &[Member::Words("Only")], &[]);
    height(&mut k);
    assert!(told(&mut k).is_empty(), "one tab is no control");
    let (mut k, _, _) = group("tablist", &WORDS, &[]);
    k.apply(
        0,
        2,
        &[prop(2, PropId::AccessibilityOrientation, "vertical")],
    )
    .unwrap();
    assert_eq!(height(&mut k), words_alone);
    assert!(told(&mut k).is_empty());

    // The Mac draws the control the kernel decides, as wide as its segments; its words are its texts' as shown, but
    // those not displayed
    metrics::set_column(Column::Mac);
    let drawn = |reports| draw(AppleKind::Segmented, reports);
    let (mut mac, asked, _) = group("tablist", &WORDS, &[]);
    mac.apply(0, 2, &[style(1, &[(StyleId::AlignItems, "flex-start")])])
        .unwrap();
    assert_eq!(width(&mut mac), 150.0, "its narrowest, the titles' width");
    assert_eq!(told(&mut mac), [(2, drawn(false))]);
    assert_eq!(
        asked.borrow()[0].segments,
        [title("Reading"), title("Finished")]
    );
    let (mut spaced, asked_spaced, _) = group("tablist", &WORDS, &[]);
    spaced
        .apply(
            0,
            2,
            &[
                prop(20, PropId::Text, "Alpha  Beta"),
                create(21, NodeType::Text),
                prop(21, PropId::Text, "Hidden"),
                style(21, &[(StyleId::Display, "none")]),
                Op::SetChildren {
                    id: 10,
                    children: vec![20, 21],
                },
            ],
        )
        .unwrap();
    width(&mut spaced);
    assert_eq!(asked_spaced.borrow()[0].segments[0], title("Alpha  Beta"));
    // A title is its words as shown, transformed
    let (mut upper, asked_upper, _) = group("tablist", &WORDS, &[]);
    upper
        .apply(0, 2, &[style(20, &[(StyleId::TextTransform, "uppercase")])])
        .unwrap();
    width(&mut upper);
    assert_eq!(asked_upper.borrow()[0].segments[0], title("READING"));
    let padded = [
        (StyleId::BoxSizing, "border-box"),
        (StyleId::PaddingLeft, "5px"),
    ];
    let (mut padded, _, _) = group("tablist", &WORDS, &padded);
    padded
        .apply(0, 2, &[style(1, &[(StyleId::AlignItems, "flex-start")])])
        .unwrap();
    assert_eq!(width(&mut padded), 155.0, "with its padding on each axis");
    // A control a hatch sizes reports its size, which stands through a role cleared and restored in one commit and
    // goes with the role
    mac.set_intrinsic_size(2, Some((170.0, 31.0))).unwrap();
    assert_eq!(width(&mut mac), 170.0);
    mac.apply(
        0,
        3,
        &[
            prop(2, PropId::AccessibilityRole, "group"),
            prop(2, PropId::AccessibilityRole, "tablist"),
        ],
    )
    .unwrap();
    assert_eq!(width(&mut mac), 170.0, "the report stands");
    assert!(told(&mut mac).is_empty());
    mac.apply(0, 4, &[prop(2, PropId::AccessibilityRole, "group")])
        .unwrap();
    assert!(width(&mut mac) < 150.0, "its tabs' own width");
    assert_eq!(told(&mut mac), [(2, None)]);
    // A title its tab's label or another element names otherwise is drawn too: its words are its title, and the
    // name its accessible name (LLP 1116 D6)
    for ops in [
        vec![prop(10, PropId::AccessibilityLabel, "Books read")],
        vec![prop(10, PropId::AccessibilityLabelledBy, "elsewhere")],
        vec![prop(20, PropId::AccessibilityLabelledBy, "elsewhere")],
    ] {
        let (mut k, asked, _) = group("tablist", &WORDS, &[]);
        k.apply(0, 2, &ops).unwrap();
        height(&mut k);
        assert_eq!(asked.borrow()[0].segments[0], title("Reading"));
    }
    // A symbol is its SF Symbol, as its button draws it
    let symbols = [Member::NativeSymbol, Member::NativeSymbol];
    let (mut k, asked, _) = group("tablist", &symbols, &[]);
    k.apply(0, 2, &[prop(20, PropId::ImageSource, "symbol:add")])
        .unwrap();
    height(&mut k);
    assert_eq!(
        asked.borrow()[0].segments,
        [
            SegmentFace::Symbol("plus".into()),
            SegmentFace::Symbol("star".into())
        ]
    );
    // A custom icon, a picture and a text of spans are drawn by sizes only the drawn control has: its host reports
    let spans = [
        create(21, NodeType::Text),
        prop(21, PropId::Text, "Read"),
        prop(20, PropId::Text, ""),
        Op::SetChildren {
            id: 20,
            children: vec![21],
        },
    ];
    for (members, ops) in [
        (
            &symbols[..],
            vec![prop(20, PropId::ImageSource, "symbol:no-such-role")],
        ),
        (&[Member::Picture, Member::Picture][..], vec![]),
        (&WORDS[..], spans.to_vec()),
    ] {
        let (mut k, asked, _) = group("tablist", members, &[]);
        k.apply(0, 2, &ops).unwrap();
        height(&mut k);
        assert!(asked.borrow().is_empty());
        assert_eq!(told(&mut k), [(2, drawn(true))]);
        k.set_intrinsic_size(2, Some((120.0, 60.0))).unwrap();
        assert_eq!(height(&mut k), 60.0);
    }
    // A span that comes to show no words leaves its tab no segment
    let (mut k, _, _) = group("tablist", &WORDS, &[]);
    k.apply(0, 2, &spans).unwrap();
    height(&mut k);
    told(&mut k);
    k.apply(0, 3, &[prop(21, PropId::Text, "")]).unwrap();
    height(&mut k);
    assert_eq!(told(&mut k), [(2, None)]);
    // A title that becomes Markdown is drawn by words only the drawn control has
    let (mut k, _, _) = group("tablist", &WORDS, &[]);
    height(&mut k);
    told(&mut k);
    k.apply(0, 2, &[prop(20, PropId::Markup, "markdown")])
        .unwrap();
    height(&mut k);
    assert_eq!(told(&mut k), [(2, drawn(true))]);
    // A Mac list, whose rows a table may take, keeps its members as authored
    let (mut k, asked, _) = build(NodeType::List, "tablist", &WORDS, &[], true);
    k.compute_layout(1, Offer::definite(390., 800.)).unwrap();
    assert!(asked.borrow().is_empty());
    assert!(told(&mut k).is_empty());

    metrics::set_column(Column::Web);
    let (mut web, asked, _) = group("tablist", &WORDS, &[]);
    let (mut web_words, _, _) = group("tablist", &WORDS, &[(StyleId::Appearance, "none")]);
    assert_eq!(
        height(&mut web),
        height(&mut web_words),
        "the web draws the authored tabs"
    );
    assert!(asked.borrow().is_empty());
}
