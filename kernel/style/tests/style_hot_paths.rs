//! Parity, allocation, and wall-time benchmarks for kernel style parsing and `StyleTree`.
use exact_kernel_style::generated::{NodeType, PropId, StyleId, StyleMask, StyleProps};
use exact_kernel_style::props::PropValue;
use exact_kernel_style::style::{Dimension, StyleValue};
use exact_kernel_style::style_tree::{StyleOp, StyleTree};

#[path = "../../../layout/api/tests/support/allocations.rs"]
mod allocations;
use allocations::measure;

fn build_deep_tree(count: u32, with_relative: bool) -> StyleTree {
    let mut tree = StyleTree::new();
    let mut ops = Vec::with_capacity(count as usize * 3);
    for id in 1..=count {
        ops.push(StyleOp::CreateView {
            id,
            node_type: if id % 4 == 0 {
                NodeType::Text
            } else {
                NodeType::View
            },
        });
        let mut patch = StyleProps::default();
        if id == 1 {
            patch
                .set_dynamic(StyleId::FontSize, &StyleValue::Text("18px".into()))
                .unwrap();
            patch
                .set_dynamic(StyleId::TextColor, &StyleValue::Text("#223344".into()))
                .unwrap();
        } else if with_relative && id % 3 == 0 {
            patch
                .set_dynamic(StyleId::FontSize, &StyleValue::Text("1.25rem".into()))
                .unwrap();
            patch
                .set_dynamic(StyleId::PaddingLeft, &StyleValue::Text("0.5em".into()))
                .unwrap();
            patch
                .set_dynamic(StyleId::MarginTop, &StyleValue::Text("1rem".into()))
                .unwrap();
        } else {
            patch
                .set_dynamic(StyleId::PaddingLeft, &StyleValue::Text("12px".into()))
                .unwrap();
            patch
                .set_dynamic(StyleId::Width, &StyleValue::Text("100%".into()))
                .unwrap();
        }
        ops.push(StyleOp::SetStyle {
            id,
            patch: Box::new(patch),
        });
        if id == count / 2 {
            ops.push(StyleOp::SetProp {
                id,
                prop: PropId::TestId,
                value: PropValue::from("target-row"),
            });
        }
    }
    for id in 1..=count {
        let start = id * 2;
        if start <= count {
            let children: Vec<u32> = (start..=(start + 1).min(count)).collect();
            ops.push(StyleOp::SetChildren { id, children });
        }
    }
    ops.push(StyleOp::AttachRoot { id: 1 });
    tree.apply(&ops).unwrap();
    tree
}

#[test]
fn dimension_and_relative_parsing_preserves_exact_semantics() {
    let mut s = StyleProps::default();
    for (id, raw) in [
        (StyleId::Width, "16px"),
        (StyleId::Height, "100%"),
        (StyleId::MinWidth, "12pt"),
        (StyleId::MaxWidth, "2in"),
        (StyleId::PaddingLeft, "1.5rem"),
        (StyleId::PaddingRight, "0.75em"),
        (StyleId::MarginTop, "2.5cm"),
        (StyleId::MarginBottom, "10mm"),
        (StyleId::Top, "3pc"),
        (StyleId::Left, "50vw"),
        (StyleId::Width, "calc(50% - 12px)"),
        (StyleId::Height, "min(100px, 50%)"),
        (StyleId::Width, "fit-content"),
        (StyleId::Width, "10cqw"),
        (StyleId::PaddingTop, "0"),
    ] {
        s.set_dynamic(id, &StyleValue::Text(raw.into()))
            .unwrap_or_else(|e| panic!("failed {id:?}={raw:?}: {e:?}"));
    }
    // Syntax rejections must still fail cleanly.
    for bad in [
        "16px; color: red",
        "16px !important",
        "16px)",
        "calc(10px +)",
        "10px + 5px",
        "rem",
        "-em",
        "10xx",
    ] {
        assert!(
            s.set_dynamic(StyleId::Width, &StyleValue::Text(bad.into()))
                .is_err(),
            "expected refusal for {bad:?}"
        );
    }
    let mut tree = build_deep_tree(63, true);
    tree.set_root_font_size(20.0).unwrap();
    let n3 = tree.node(3).unwrap();
    assert_eq!(n3.computed_row(StyleId::FontSize, |p| p.font_size), 25.0);
    assert_eq!(
        n3.computed_row(StyleId::PaddingLeft, |p| p.padding_left.clone()),
        Dimension::Points(12.5)
    );
    assert_eq!(tree.find_first_by_test_id("target-row"), Some(31));
}

#[test]
fn relative_lengths_follow_the_new_parent_before_the_old_list_is_cleared() {
    let mut tree = build_deep_tree(7, true);
    let mut patch = StyleProps::default();
    patch
        .set_dynamic(StyleId::PaddingTop, &StyleValue::Text("1em".into()))
        .unwrap();
    tree.apply(&[
        StyleOp::SetStyle {
            id: 7,
            patch: Box::new(patch),
        },
        StyleOp::SetChildren {
            id: 2,
            children: vec![4, 5, 7],
        },
    ])
    .unwrap();
    let child = tree.node(7).unwrap();
    assert_eq!(child.parent, Some(2));
    assert_eq!(child.style.padding_top, Dimension::Points(18.0));
}

/// `Q`, a quarter-millimetre (CSS Values 4 §6.2), is a length on a dimension
/// row as `mm` is, in either case, signed and with an exponent, and the same
/// length as `calc(…Q)`; a row that takes no negative length refuses `-40Q`.
#[test]
fn a_q_length_is_a_quarter_millimetre() {
    let set = |id: StyleId, raw: &str| {
        let mut s = StyleProps::default();
        s.set_dynamic(id, &StyleValue::Text(raw.into())).map(|_| s)
    };
    let px = |d: Dimension| match d {
        Dimension::Points(v) => v,
        other => panic!("not a length: {other:?}"),
    };
    let padding = |raw: &str| {
        let s = set(StyleId::PaddingLeft, raw).unwrap_or_else(|e| panic!("{raw}: {e:?}"));
        px(s.padding_left.clone())
    };
    let ten_mm = padding("10mm");
    for raw in ["40Q", "40q", " 40Q ", "+40Q", "4e1Q", "4E1q", "40.0Q"] {
        assert!(
            (padding(raw) - ten_mm).abs() < 1e-4,
            "{raw}: {}",
            padding(raw)
        );
    }
    assert_eq!(padding("0q"), 0.0);
    assert!((padding(".5Q") - 96.0 / 203.2).abs() < 1e-6);
    let margin = set(StyleId::MarginLeft, "-40Q").expect("-40Q margin");
    assert!((px(margin.margin_left.clone()) + ten_mm).abs() < 1e-4);
    assert!(set(StyleId::PaddingLeft, "-40Q").is_err());
    for raw in ["40Q", "2250Q", "562.5mm", "2.5cm", "7pt"] {
        assert_eq!(padding(raw), padding(&format!("calc({raw})")), "{raw}");
    }
    for bad in ["Q", "40 Q", "40Qx", "40QQ", "40cq"] {
        assert!(set(StyleId::Width, bad).is_err(), "{bad}");
    }
}

#[test]
#[ignore = "release measurement"]
fn bench_kernel_style_hot_paths() {
    let inputs = [
        (StyleId::Width, "16px"),
        (StyleId::Height, "100%"),
        (StyleId::PaddingLeft, "12px"),
        (StyleId::PaddingRight, "1.5rem"),
        (StyleId::MarginTop, "0.5em"),
        (StyleId::MarginBottom, "12pt"),
        (StyleId::MinWidth, "24px"),
        (StyleId::MaxWidth, "80%"),
        (StyleId::Left, "0"),
        (StyleId::Top, "50vh"),
    ];
    let iters = 5000usize;
    let (_, allocs, bytes, ns) = measure(|| {
        let mut s = StyleProps::default();
        for _ in 0..iters {
            for &(id, txt) in &inputs {
                s.set_dynamic(id, &StyleValue::Text(txt.into())).unwrap();
            }
        }
        s.mask.words[0]
    });
    let calls = iters * inputs.len();
    println!(
        "BENCH style_set_dynamic_50k: total_us={:.1} ns/call={:.1} allocs={allocs} bytes={bytes}",
        ns as f64 / 1000.0,
        ns as f64 / calls as f64,
    );

    let mut rel_tree = build_deep_tree(1023, true);
    let (_, r_allocs, r_bytes, r_ns) = measure(|| {
        for i in 0..50 {
            rel_tree.set_root_font_size(16.0 + (i % 5) as f32).unwrap();
        }
    });
    println!(
        "BENCH style_tree_resolve_rel_1023x50: total_us={:.1} us/pass={:.1} allocs/pass={:.1} bytes/pass={:.1}",
        r_ns as f64 / 1000.0,
        r_ns as f64 / 50.0 / 1000.0,
        r_allocs as f64 / 50.0,
        r_bytes as f64 / 50.0,
    );

    let mut plain_tree = build_deep_tree(1023, false);
    let noop_ops = [StyleOp::SetProp {
        id: 500,
        prop: PropId::Disabled,
        value: PropValue::Bool(false),
    }];
    let (_, p_allocs, p_bytes, p_ns) = measure(|| {
        for _ in 0..200 {
            plain_tree.apply(&noop_ops).unwrap();
        }
    });
    println!(
        "BENCH style_tree_apply_no_rel_1023x200: total_us={:.1} us/pass={:.1} allocs/pass={:.1} bytes/pass={:.1}",
        p_ns as f64 / 1000.0,
        p_ns as f64 / 200.0 / 1000.0,
        p_allocs as f64 / 200.0,
        p_bytes as f64 / 200.0,
    );

    let query_rows = StyleMask::of(StyleId::FontSize)
        .union(StyleMask::of(StyleId::TextColor))
        .union(StyleMask::of(StyleId::ColorScheme))
        .union(StyleMask::of(StyleId::LineHeight));
    let (_, q_allocs, q_bytes, q_ns) = measure(|| {
        let mut acc = 0usize;
        for _ in 0..20 {
            for id in 512..=1023 {
                let n = rel_tree.node(id).unwrap();
                let _ = n.computed(StyleId::ColorScheme);
                let _ = n.computed(StyleId::FontSize);
                let _ = n.computed(StyleId::TextColor);
                let _ = n.computed(StyleId::LineHeight);
                let st = n.computed_style(query_rows);
                acc += usize::from(st.mask.has(StyleId::TextColor));
            }
        }
        acc
    });
    println!(
        "BENCH style_tree_computed_512x20: total_us={:.1} allocs={q_allocs} bytes={q_bytes}",
        q_ns as f64 / 1000.0,
    );
    assert!(
        allocs <= 3 * iters,
        "{allocs} allocations for plain lengths"
    );
    assert!(
        r_allocs <= 4 * 50,
        "{r_allocs} allocations for relative rows"
    );
    assert!(
        p_allocs <= 1,
        "{p_allocs} allocations without relative rows"
    );
}

#[test]
fn dense_and_sparse_nodes_share_inherited_and_relative_rows() {
    let sparse_id = 100_005u32;
    let mut tree = build_deep_tree(31, true);
    let mut sparse_style = StyleProps::default();
    sparse_style
        .set_dynamic(StyleId::PaddingTop, &StyleValue::Text("1em".into()))
        .unwrap();
    tree.apply(&[
        StyleOp::CreateView {
            id: sparse_id,
            node_type: NodeType::Text,
        },
        StyleOp::SetStyle {
            id: sparse_id,
            patch: Box::new(sparse_style),
        },
        StyleOp::SetProp {
            id: sparse_id,
            prop: PropId::TestId,
            value: PropValue::from("sparse-leaf"),
        },
        StyleOp::SetChildren {
            id: 3,
            children: vec![6, 7, sparse_id],
        },
    ])
    .unwrap();
    assert_eq!(tree.find_first_by_test_id("sparse-leaf"), Some(sparse_id));
    let sparse_node = tree.node(sparse_id).unwrap();
    assert_eq!(sparse_node.parent, Some(3));
    assert!(!sparse_node.is_root);
    assert_eq!(sparse_node.style.padding_top, Dimension::Points(20.0));

    let query = StyleMask::INHERITED;
    let computed = sparse_node.computed_style(query);
    for id in query.iter() {
        assert_eq!(computed.get(id), sparse_node.computed(id), "{id:?}");
    }

    let mut bg = StyleProps::default();
    bg.set_dynamic(
        StyleId::BackgroundColor,
        &StyleValue::Text("#112233".into()),
    )
    .unwrap();
    let ops = [
        StyleOp::SetProp {
            id: 4,
            prop: PropId::Disabled,
            value: PropValue::Bool(true),
        },
        StyleOp::SetStyle {
            id: 4,
            patch: Box::new(bg),
        },
    ];
    // Allocate the prop slot before measuring the update.
    tree.apply(&ops).unwrap();
    let (_, allocs, _, _) = measure(|| {
        tree.apply(&ops).unwrap();
    });
    assert_eq!(allocs, 0);

    tree.set_root_font_size(20.0).unwrap();
    assert_eq!(
        tree.node(sparse_id).unwrap().style.padding_top,
        Dimension::Points(25.0)
    );
    let (_, rel_allocs, _, _) = measure(|| {
        tree.set_root_font_size(24.0).unwrap();
    });
    assert_eq!(rel_allocs, 0, "resolve_relative must use inline stack");
    assert_eq!(
        tree.node(sparse_id).unwrap().style.padding_top,
        Dimension::Points(30.0)
    );
}

#[test]
fn selecting_an_option_only_allocates_the_chosen_label_and_value() {
    let mut sel = StyleTree::new();
    sel.apply(&[
        StyleOp::CreateView {
            id: 1,
            node_type: NodeType::Control,
        },
        StyleOp::SetProp {
            id: 1,
            prop: PropId::Type,
            value: PropValue::from("select"),
        },
        StyleOp::CreateView {
            id: 2,
            node_type: NodeType::Text,
        },
        StyleOp::SetProp {
            id: 2,
            prop: PropId::SemanticTag,
            value: PropValue::from("option"),
        },
        StyleOp::SetProp {
            id: 2,
            prop: PropId::Disabled,
            value: PropValue::Bool(true),
        },
        StyleOp::SetProp {
            id: 2,
            prop: PropId::Text,
            value: PropValue::from("  First   Option "),
        },
        StyleOp::CreateView {
            id: 3,
            node_type: NodeType::Text,
        },
        StyleOp::SetProp {
            id: 3,
            prop: PropId::SemanticTag,
            value: PropValue::from("option"),
        },
        StyleOp::SetProp {
            id: 3,
            prop: PropId::Text,
            value: PropValue::from("  Second\t\nOption  "),
        },
        StyleOp::SetChildren {
            id: 1,
            children: vec![2, 3],
        },
        StyleOp::AttachRoot { id: 1 },
    ])
    .unwrap();
    let (choice, allocations, _, _) = measure(|| sel.select_chosen(1).unwrap());
    assert_eq!(choice.view, 3);
    assert_eq!(choice.label, "Second Option");
    assert!(allocations <= 2, "{allocations} allocations for one choice");
    sel.apply(&[StyleOp::SetProp {
        id: 3,
        prop: PropId::Disabled,
        value: true.into(),
    }])
    .unwrap();
    assert_eq!(sel.select_chosen(1).unwrap().view, 2);
    sel.apply(&[StyleOp::SetProp {
        id: 1,
        prop: PropId::Value,
        value: PropValue::from("First Option"),
    }])
    .unwrap();
    let chosen = sel.select_chosen(1).unwrap();
    assert_eq!(chosen.view, 2);
    assert_eq!(chosen.label, "First Option");
    sel.apply(&[StyleOp::SetProp {
        id: 2,
        prop: PropId::Value,
        value: "first".into(),
    }])
    .unwrap();
    let (missing, allocations, _, _) = measure(|| sel.select_chosen(1));
    assert_eq!(missing, None);
    assert_eq!(allocations, 0);
    sel.apply(&[StyleOp::SetProp {
        id: 1,
        prop: PropId::Value,
        value: "first".into(),
    }])
    .unwrap();
    assert_eq!(sel.select_chosen(1).unwrap(), sel.select_choices(1)[0]);
}

#[test]
fn css_and_safe_area_parsing_reuse_the_output_buffer() {
    use exact_kernel_style::style::env::{self, browser_css, Edge};
    use exact_kernel_style::style::Comparison;

    let c = Comparison::from_css("clamp(10px, 50% - 8px + 2vw, 300px)").unwrap();
    let mut buf = String::with_capacity(64);
    let (_, css_allocs, _, _) = measure(|| {
        c.css(&mut buf);
    });
    assert_eq!(css_allocs, 0);
    assert_eq!(buf, "clamp(10px, 50% - 8px + 2vw, 300px)");

    buf.clear();
    let (_, bcss_allocs, _, _) = measure(|| {
        browser_css(c.clone(), &mut buf);
    });
    assert_eq!(bcss_allocs, 0);
    assert_eq!(buf, "clamp(10px, 50% - 8px + 2vw, 300px)");

    let (parsed_env, env_allocs, _, _) = measure(|| env::parse("env(safe-area-inset-bottom)"));
    assert_eq!(env_allocs, 0);
    assert_eq!(parsed_env, Ok(Some(Dimension::Env(Edge::Bottom, 0.0))));
}

#[test]
fn wide_colors_are_marked_even_without_mask_bits() {
    use exact_kernel_style::style::wide::{self, Colors, Holder, WideMark};

    let _holder = Holder::new();
    let w1 = wide::parse_wide("oklch(0.65 0.18 240)").unwrap();
    let w2 = wide::parse_wide("light-dark(oklch(0.7 0.15 120), #112233)").unwrap();
    let w3 = wide::parse_wide("color(display-p3 1 0.2 0.1)").unwrap();
    assert!(Holder::needed());
    let mut style = StyleProps::default();
    style.background_color = Some(w1);
    style.border_color_top = Some(w2);
    style.rare.outline_color = Some(w3);
    assert!(style.mask.is_empty());
    for id in [
        StyleId::BackgroundColor,
        StyleId::BorderColorTop,
        StyleId::OutlineColor,
    ] {
        assert!(wide::coloured().has(id));
    }
    let mut mark = WideMark::default();
    style.colors(&mut mark);
    let mut expected = WideMark::default();
    expected.color(w1);
    expected.color(w2);
    expected.color(w3);
    assert_eq!(mark, expected);
}

#[test]
fn monospace_wraps_clamps_and_preserves_pre_line_breaks() {
    use exact_kernel_style::mono_text::{AxisOffer, FromStyleRows, Monospace, Paragraph, TextRun};
    use exact_kernel_style::{OverflowWrap, WhiteSpace};

    let mono = Monospace {
        advance_em: 0.5,
        line_height_em: 1.,
        baseline_frac: 0.75,
    };
    let mut para = Paragraph::from_style(&StyleProps::default());
    para.strut.font_size = 16.;
    let run = |text| TextRun::new(text, para.strut);
    let runs = [run("alpha beta gamma delta epsilon zeta")];
    let (m, allocs, _, _) = measure(|| mono.measure(&runs, &para, AxisOffer::Definite(80.)));
    assert_eq!(allocs, 0);
    assert_eq!((m.width, m.height, m.first_baseline), (80., 80., Some(12.)));

    para.line_clamp = 2;
    para.overflow_wrap = OverflowWrap::Anywhere;
    let runs = [run("   one\t\ttwo\nthree   superlongwordwithoutspaces  ")];
    let m = mono.measure(&runs, &para, AxisOffer::Definite(60.));
    assert_eq!((m.width, m.height), (56., 32.));

    para.line_clamp = 0;
    para.white_space = WhiteSpace::PreLine;
    let runs = [run("a  \n"), run(" \n  bb  ")];
    let m = mono.measure(&runs, &para, AxisOffer::MaxContent);
    assert_eq!((m.width, m.height), (16., 48.));
}

#[test]
fn environment_readers_and_theme_substitution_distinguish_plain_values() {
    use exact_kernel_style::style::env::{root_font_readers, uses_env};
    use exact_kernel_style::style::theme::{self, Kind};

    let mut plain = StyleProps::default();
    plain
        .set_dynamic(
            StyleId::BackgroundColor,
            &StyleValue::Text("#112233".into()),
        )
        .unwrap();
    assert!(!uses_env(&plain));
    assert!(root_font_readers(&plain).is_empty());
    plain
        .set_dynamic(StyleId::Width, &StyleValue::Text("min(10px, 2rem)".into()))
        .unwrap();
    assert!(uses_env(&plain));
    assert!(root_font_readers(&plain).has(StyleId::Width));

    let table = theme::kinded([
        ("brand", "#0066ff", false, Kind::Color, false),
        ("sp", "8px", false, Kind::Length, false),
    ]);
    let _scope = theme::bind(&table);
    let calc_miss = StyleValue::Text("calc(50% - 12px)".into());
    let (miss_val, miss_allocs, _, _) = measure(|| theme::measured(StyleId::Width, &calc_miss));
    assert_eq!(miss_val, None);
    assert_eq!(miss_allocs, 0);
    assert_eq!(
        theme::measured(StyleId::Width, &StyleValue::Text("calc(sp + 4px)".into())),
        Some(StyleValue::Text("calc((8px) + 4px)".into()))
    );
    assert_eq!(
        theme::typeface::family_key_of("\"Inter\", -apple-system, Serif"),
        "\"inter\",system-ui,serif"
    );
}

#[test]
fn bounded_css_parsers_accept_complete_values_and_reject_extra_words() {
    use exact_kernel_style::style::space::RotateAxis;
    use exact_kernel_style::style::symbols::SymbolPalette;
    use exact_kernel_style::svg::TransformOrigin;
    use exact_kernel_style::timeline::{self, AnimationRange, AnimationTimeline};
    use exact_kernel_style::Env;

    timeline::link();
    assert_eq!(
        AnimationRange::parse("entry 10% exit 90%").unwrap().css(),
        "entry 10% exit 90%"
    );
    assert_eq!(
        AnimationTimeline::parse("scroll(ROOT Inline)")
            .unwrap()
            .css(),
        "scroll(root inline)"
    );
    let (axis, allocs, _, _) = measure(|| RotateAxis::parse("0 1 0").unwrap());
    assert_eq!(axis.css(), "y");
    assert_eq!(allocs, 0);
    assert_eq!(RotateAxis::parse("0 1 0 1").unwrap(), axis);
    assert_eq!(TransformOrigin::parse("top left").unwrap().css(), "0% 0%");
    assert_eq!(SymbolPalette::parse("#ff0000 #00ff00").unwrap().0.len(), 2);
    assert!(AnimationRange::parse("entry 10% exit 90% 50%").is_none());
    assert!(AnimationTimeline::parse("view(x 0% 10% 20%)").is_none());
    assert!(RotateAxis::parse("0 1 0 extra").is_none());
    assert!(TransformOrigin::parse("top left 0 0").is_none());
    for depth in ["0", "0px", "-0in"] {
        let origin = TransformOrigin::parse(&format!("1px 2px {depth}"));
        assert_eq!(origin.unwrap().css(), "1px 2px", "{depth}");
    }
    for depth in ["0.", "0.px", "0%", "1px"] {
        assert!(TransformOrigin::parse(&format!("1px 2px {depth}")).is_none());
    }
    assert!(TransformOrigin::parse("10.px 20px").is_none());
    assert!(SymbolPalette::parse("#111 #222 #333 #444").is_none());
    assert_eq!(StyleProps::default().hit_slop(&Env::default()), [0.0; 4]);
}

#[test]
fn paint_only_updates_skip_relative_lengths_on_the_same_node() {
    let mut tree = StyleTree::new();
    // A full pass has to spill the traversal stack on this many siblings.
    let mut ops: Vec<_> = (0..=96)
        .map(|id| StyleOp::CreateView {
            id,
            node_type: NodeType::View,
        })
        .collect();
    ops.push(StyleOp::SetChildren {
        id: 0,
        children: (1..=96).collect(),
    });
    ops.push(StyleOp::AttachRoot { id: 0 });
    let patch = |id, row, text: &'static str| {
        let mut style = StyleProps::default();
        style
            .set_dynamic(row, &StyleValue::Text(text.into()))
            .unwrap();
        StyleOp::SetStyle {
            id,
            patch: Box::new(style),
        }
    };
    ops.push(patch(96, StyleId::PaddingLeft, "2em"));
    tree.apply(&ops).unwrap();
    assert_eq!(
        tree.node(96).unwrap().style.padding_left,
        Dimension::Points(32.)
    );
    let paint = [patch(96, StyleId::BackgroundColor, "#112233")];
    let (_, allocs, _, _) = measure(|| tree.apply(&paint).unwrap());
    assert_eq!(allocs, 0);
    tree.apply(&[patch(0, StyleId::FontSize, "19px")]).unwrap();
    assert_eq!(
        tree.node(96).unwrap().style.padding_left,
        Dimension::Points(38.)
    );
    tree.apply(&[patch(96, StyleId::PaddingLeft, "3em")])
        .unwrap();
    assert_eq!(
        tree.node(96).unwrap().style.padding_left,
        Dimension::Points(57.)
    );
}

#[test]
fn toggling_the_only_prop_reuses_its_slot() {
    let mut props = exact_kernel_style::PropList::new();
    props.set(PropId::Disabled, true.into());
    let (_, allocs, _, _) = measure(|| {
        assert_eq!(props.remove(PropId::Disabled), Some(true.into()));
        props.set(PropId::Disabled, false.into());
    });
    assert_eq!(allocs, 0);
}

#[test]
fn corner_outline_allocates_only_the_path() {
    use exact_kernel_style::corner::{outline, CornerShape};
    let (path, count, _, _) = measure(|| {
        let shape =
            CornerShape::check("squircle -exact-continuous SUPERELLIPSE(1.5) notch").unwrap();
        outline((0., 0., 400., 400.), [(120., 110.); 4], &shape)
    });
    assert_eq!(path.0.len(), 97 + 73 + 97 + 3 + 1);
    assert_eq!(count, 1);
    assert_eq!(path.0.capacity(), path.0.len());
}

#[test]
fn interpolated_gradients_allocate_the_ramp_and_spill_after_eight_stops() {
    use exact_kernel_style::gradient::BackgroundImage;
    for n in [8, 9] {
        let colors = ["#f00", "#00f"]
            .into_iter()
            .cycle()
            .take(n)
            .collect::<Vec<_>>();
        let image =
            BackgroundImage::check(&format!("linear-gradient(in oklab, {})", colors.join(", ")))
                .unwrap();
        let g = &image.layers()[0];
        let (ramp, count, _, _) = measure(|| g.resolved(false));
        assert_eq!(ramp.len(), 1 + 16 * (n - 1));
        assert_eq!(ramp[0].0, 0.);
        assert_eq!(ramp.last().unwrap().0, 1.);
        assert_eq!(count, if n == 8 { 1 } else { 2 });
        assert_eq!(ramp.capacity(), ramp.len());
    }
}

#[test]
fn filter_lists_write_each_css_string_in_one_allocation() {
    use exact_kernel_style::style::{link_backdrop_filter, BackdropFilter};
    use exact_kernel_style::svg::filter::FilterList;
    link_backdrop_filter();
    let (backdrop, parse_count, _, _) =
        measure(|| BackdropFilter::check("BLUR(2px) Saturate(50%)").unwrap());
    let svg = FilterList::parse("DROP-shadow(1px 2px 3px) BLUR(2px)").unwrap();
    let (css, count, _, _) = measure(|| (backdrop.css(), svg.css()));
    assert_eq!(css.0, "blur(2px) saturate(0.5)");
    assert_eq!(css.1, "drop-shadow(1px 2px 3px) blur(2px)");
    assert_eq!((parse_count, count), (1, 2));
}

#[test]
fn cell_lengths_and_paint_order_need_no_heap_storage() {
    use exact_kernel_style::style::cells;
    use exact_kernel_style::svg::PaintOrder;
    let ((width, order), count, _, _) = measure(|| {
        (
            cells::parse("\t+.5Ch\n"),
            PaintOrder::parse("MARKERS stroke"),
        )
    });
    assert_eq!(width, Some(4.0));
    assert_eq!(order.unwrap().css(), "markers stroke fill");
    assert_eq!(count, 0);
}

#[test]
fn svg_formatting_allocates_only_the_output_buffers() {
    use exact_kernel_style::svg::{DashArray, Paint};
    let paint = Paint::parse("url(#fade) none").unwrap();
    let dash = DashArray::parse("1, 2px, 3").unwrap();
    let ((css, lengths, pattern), count, _, _) =
        measure(|| (paint.css(), dash.css(), dash.pattern(2.0)));
    assert_eq!(css, "url(#fade) none");
    assert_eq!(lengths, "1 2 3");
    assert_eq!(pattern, [2., 4., 6., 2., 4., 6.]);
    assert_eq!(count, 3);
}
