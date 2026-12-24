use super::*;
use exact_plan::{SlotsId, Value};

struct Leading;
impl exact_scene::text::StyledPlatform for Leading {
    fn measure(&self, request: &exact_scene::text::Measurement<'_>) -> Metrics {
        let height = request.runs[0].style.line_height.unwrap_or(24.);
        Metrics::new(24., height, height.min(9.))
    }
}

pub(super) fn host() -> HostInputs {
    HostInputs {
        platform: Box::new(Leading),
        ..measured()
    }
}

macro_rules! height_plan {
    ($name:literal) => {
        Plan::decode(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/",
            $name,
            ".plan"
        )))
        .unwrap()
    };
}

macro_rules! product {
    ($plan:ident, $links:expr $(, $column:expr)?) => {{
        const PRODUCT: Links = $links;
        CoreEngine::<
            { PRODUCT.data.is_some() },
            { edits(&PRODUCT) },
            { routes(&PRODUCT) },
            { PRODUCT.selection() },
        >::product(
            &$plan,
            7,
            HostInputs { $(column: $column,)? ..host() },
            PRODUCT$(.in_column($column))?,
        )
        .unwrap()
    }};
}

fn check<const N: usize>(mut engine: impl Engine, initial: Option<f32>, updates: [(f32, f32); N]) {
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut engine, &mut scene);
    let mut first = None;
    if let Some(height) = initial {
        let letter = find(&mut engine, "letter");
        first = Some(letter);
        assert_eq!(scene.item(letter).unwrap().node.height, height);
    } else {
        assert!(matches!(
            engine
                .sync(Question::Find {
                    test_id: "letter".into()
                })
                .unwrap(),
            Answered::Node(None)
        ));
    }
    for (height, font) in updates {
        let node = find(&mut engine, "go");
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        drain_scene(&mut engine, &mut scene);
        let letter = find(&mut engine, "letter");
        assert_eq!(*first.get_or_insert(letter), letter);
        assert_eq!(scene.item(letter).unwrap().node.height, height);
        assert_eq!(scene.row::<exact_scene::Font>(letter).unwrap().0.size, font);
    }
}

/// A call in the condition leaves the choice open, but the source still writes each size.
#[test]
fn sizes_chosen_by_a_call_mount_and_change_with_the_press() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/called-size.with.rs"));
    let plan = height_plan!("called-size");
    let sizes = [(20., 15.), (44., 30.)];
    check(CoreEngine::new(&plan, 7, host()).unwrap(), Some(44.), sizes);
    check(product!(plan, LINKS), Some(44.), sizes);
}

/// The condition keeps the theme name in state, which the product cannot read, out of the height.
#[test]
fn a_size_replaces_the_text_that_its_condition_tests() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/tested-size.with.rs"));
    let plan = height_plan!("tested-size");
    check(product!(plan, LINKS), Some(20.), [(44., 15.)]);
}

/// The calculation that this app keeps for the web is outside the math table of a product.
#[test]
fn a_calculation_for_another_platform_leaves_the_other_styles_linked() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/web-size.with.rs"));
    let plan = height_plan!("web-size");
    check(product!(plan, LINKS), Some(20.), [(44., 15.)]);
}

#[test]
fn pixel_line_height_mounts_without_other_style_tables() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/mounted-leading.with.rs"));
    const WITHOUT: Links = include!(concat!(env!("OUT_DIR"), "/mounted-leading.without.rs"));
    assert!(
        include_str!(concat!(env!("OUT_DIR"), "/mounted-leading.with.rs"))
            .contains("LineHeights::PLAIN_NO_WRITERS")
    );
    let plan = height_plan!("mounted-leading");
    let sizes = [(30.015625, 15.0096), (40., 20.), (40.5, 20.25)];
    check(CoreEngine::new(&plan, 7, host()).unwrap(), None, sizes);
    check(product!(plan, LINKS), None, sizes);
    const IOS: Links = include!(concat!(env!("OUT_DIR"), "/mounted-leading.uikit.rs"));
    let ios = || HostInputs {
        column: StyleColumn::Ios,
        ..host()
    };
    check(CoreEngine::new(&plan, 7, ios()).unwrap(), None, sizes);
    check(product!(plan, IOS, StyleColumn::Ios), None, sizes);
    assert_ne!(LINKS.selection() & MOUNTED_STYLE, 0);
    assert_eq!(WITHOUT.selection() & MOUNTED_STYLE, 0);
    const MISSING_READER: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            line_height: WITHOUT.styles.unwrap().line_height,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    const MISSING_TABLE: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            baked: None,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    for links in [MISSING_READER, MISSING_TABLE] {
        let missing = links
            .in_column(StyleColumn::Ios)
            .admit_linked::<{ LINKS.data.is_some() }, { LINKS.selection() }>(&plan)
            .unwrap()
            .missing;
        assert!(!missing.contains_key("evaluator.body-unlinked"));
        assert!(
            missing.contains_key("regions.style-binding.computed"),
            "{missing:?}"
        );
    }
    let unmounted = LINKS
        .in_column(StyleColumn::Ios)
        .admit_linked::<{ LINKS.data.is_some() }, { LINKS.selection() & !MOUNTED_STYLE }>(&plan)
        .unwrap()
        .missing;
    assert!(
        unmounted.contains_key("regions.style-binding.computed"),
        "{unmounted:?}"
    );
}

fn refuses_incomplete<const SELECT: u32>(plan: &Plan, links: Links) {
    let missing = links
        .in_column(StyleColumn::Ios)
        .admit_linked::<false, SELECT>(plan)
        .unwrap()
        .missing;
    assert!(
        !missing.contains_key("evaluator.body-unlinked"),
        "{missing:?}"
    );
    assert!(
        missing.contains_key("regions.style-binding.computed"),
        "{missing:?}"
    );
}

#[test]
fn a_baked_factor_cannot_supply_the_live_line_height_reader() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/factor-leading.with.rs"));
    const WIDTH: Links = include!(concat!(env!("OUT_DIR"), "/factor-leading.without.rs"));
    let plan = height_plan!("factor-leading");
    check(product!(plan, LINKS), None, [(40., 20.)]);
    let height = include_str!(concat!(env!("OUT_DIR"), "/factor-leading.with.rs"));
    let width = include_str!(concat!(env!("OUT_DIR"), "/factor-leading.without.rs"));
    for reader in ["parse_scalar_open_with", "bind_scalar_style"] {
        assert!(!height.contains(reader), "line height selected {reader}");
        assert!(width.contains(reader), "width omitted {reader}");
    }
    assert_eq!(LINKS.selection(), WIDTH.selection());
    refuses_incomplete::<{ WIDTH.selection() }>(&plan, WIDTH);
}

#[test]
fn literal_rem_line_height_also_subscribes_under_a_fixed_font() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/literal-leading.with.rs"));
    const PX: Links = include!(concat!(env!("OUT_DIR"), "/literal-leading.without.rs"));
    let plan = height_plan!("literal-leading");
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let letter = find(&mut engine, "letter");
        assert_eq!(scene.item(letter).unwrap().node.height, 25.5);
        assert_eq!(
            engine.resize(Viewport {
                font: 24.,
                ..VIEWPORT
            }),
            Verdict::Accepted
        );
        drain_scene(&mut engine, &mut scene);
        assert_eq!(scene.item(letter).unwrap().node.height, 36.);
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap());
    check(product!(plan, LINKS));
    assert!(LINKS.styles.unwrap().line_height.is_none());
    assert!(PX.styles.unwrap().named.is_none());
    assert!(!PX
        .in_column(StyleColumn::Ios)
        .admit_linked::<false, { PX.selection() }>(&plan)
        .unwrap()
        .missing
        .is_empty());
}

#[test]
fn pixel_links_cannot_supply_body_dependent_line_heights() {
    const REM: Links = include!(concat!(env!("OUT_DIR"), "/unit-leading.with.rs"));
    const PX: Links = include!(concat!(env!("OUT_DIR"), "/unit-leading.without.rs"));
    let plan = height_plan!("unit-leading");
    assert!(REM.styles.unwrap().named.is_some());
    assert!(PX.styles.unwrap().named.is_none());
    assert_eq!(REM.selection(), PX.selection());
    refuses_incomplete::<{ PX.selection() }>(&plan, PX);
}

#[test]
fn fixed_line_height_needs_its_own_calculation_and_environment() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/template-leading.with.rs"));
    const OTHER: Links = include!(concat!(env!("OUT_DIR"), "/template-leading.without.rs"));
    let plan = height_plan!("template-leading");
    const NO_FONT: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            font_math: None,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    const NO_INSETS: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            insets: None,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    for links in [OTHER, NO_FONT, NO_INSETS] {
        refuses_incomplete::<{ LINKS.selection() }>(&plan, links);
    }
    assert!(
        !include_str!(concat!(env!("OUT_DIR"), "/template-leading.with.rs"))
            .contains("LineHeights::PLAIN")
    );
}

#[test]
fn a_calculated_line_height_from_a_fixed_helper_mounts() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/template-leading.with.rs"));
    let plan = height_plan!("template-leading");
    let sizes = [(38., 20.)];
    check(CoreEngine::new(&plan, 7, host()).unwrap(), None, sizes);
    check(product!(plan, LINKS), None, sizes);
}

#[test]
fn fixed_and_live_line_heights_share_a_mounted_property() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/mixed-leading.with.rs"));
    const FIXED: Links = include!(concat!(env!("OUT_DIR"), "/mixed-leading.without.rs"));
    let plan = height_plan!("mixed-leading");
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        let ids = ["fixed", "live", "choice"];
        let nodes = ids.map(|id| find(&mut engine, id));
        for (step, expected) in [[38., 40., 25.5], [38., 40.5, 34.], [52., 40.5, 48.]]
            .into_iter()
            .enumerate()
        {
            if step == 1 {
                let node = find(&mut engine, "go");
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            } else if step == 2 {
                assert_eq!(
                    engine.resize(Viewport {
                        font: 24.,
                        ..VIEWPORT
                    }),
                    Verdict::Accepted
                );
            }
            drain_scene(&mut engine, &mut scene);
            for ((node, id), height) in nodes.into_iter().zip(ids).zip(expected) {
                assert_eq!(find(&mut engine, id), node);
                assert_eq!(
                    scene.item(node).unwrap().node.height,
                    height,
                    "{id} step {step}"
                );
            }
        }
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap());
    check(product!(plan, LINKS));
    refuses_incomplete::<{ LINKS.selection() }>(&plan, FIXED);
    const NO_BODY: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            named: None,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    assert!(NO_BODY.styles.unwrap().font_math.is_some());
    assert!(NO_BODY.styles.unwrap().insets.is_some());
    let gaps = NO_BODY
        .in_column(StyleColumn::Ios)
        .admit_linked::<false, { LINKS.selection() }>(&plan)
        .unwrap()
        .missing;
    assert!(gaps.contains_key("style.body-unlinked"), "{gaps:?}");
}

#[test]
fn cleared_pixel_line_height_inherits_until_the_next_update() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/cleared-leading.with.rs"));
    let plan = height_plan!("cleared-leading");
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let ids = ["letter", "mounted"];
        let first = ids.map(|id| find(&mut engine, id));
        for (index, height) in [40., 13., 40.5, 24., 13., 18., 13.].into_iter().enumerate() {
            if index > 0 {
                let node = find(&mut engine, "go");
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
                drain_scene(&mut engine, &mut scene);
            }
            for (id, node) in ids.into_iter().zip(first) {
                assert_eq!(find(&mut engine, id), node);
                assert_eq!(
                    scene.item(node).unwrap().node.height,
                    height,
                    "{id} at {index}"
                );
                assert_eq!(scene.row::<exact_scene::Font>(node).unwrap().0.size, 20.);
            }
        }
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap());
    check(product!(plan, LINKS));
}

#[test]
fn keyed_line_height_follows_the_numeric_factor() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/keyed-leading.with.rs"));
    let plan = height_plan!("keyed-leading");
    let sizes = [(40., 20.), (50., 20.)];
    check(CoreEngine::new(&plan, 7, host()).unwrap(), Some(30.), sizes);
    check(product!(plan, LINKS), Some(30.), sizes);
}

#[test]
fn live_rem_line_height_tracks_the_body_under_a_fixed_font() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/relative-leading.with.rs"));
    let plan = height_plan!("relative-leading");
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let nodes = ["direct", "mounted"].map(|id| find(&mut engine, id));
        for (font, expected) in [
            (None, 25.5),
            (Some(24.), 36.),
            (Some(16.), 24.),
            (None, 32.),
            (Some(28.), 56.),
        ] {
            if let Some(font) = font {
                assert_eq!(
                    engine.resize(Viewport { font, ..VIEWPORT }),
                    Verdict::Accepted
                );
            } else {
                let node = find(&mut engine, "go");
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            drain_scene(&mut engine, &mut scene);
            for node in nodes {
                assert_eq!(scene.item(node).unwrap().node.height, expected, "{font:?}");
                assert_eq!(scene.row::<exact_scene::Font>(node).unwrap().0.size, 20.);
            }
        }
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap());
    check(product!(plan, LINKS));
}

#[test]
fn live_line_height_keeps_linked_calculations_and_theme_tokens() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/linked-leading.with.rs"));
    let plan = height_plan!("linked-leading");
    fn check(mut engine: impl Engine, generated: bool) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let nodes = ["direct", "mounted"].map(|id| find(&mut engine, id));
        for (i, height) in [38., 52., 26., 36., 40., 76.].into_iter().enumerate() {
            if i == 1 {
                assert_eq!(
                    engine.resize(Viewport {
                        font: 24.,
                        ..VIEWPORT
                    }),
                    Verdict::Accepted
                );
            } else if i > 1 {
                if generated && i == 5 {
                    let node = find(&mut engine, "broken");
                    assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                    assert_eq!(engine.run(), Verdict::CommitRefused);
                    drain_scene(&mut engine, &mut scene);
                    for node in nodes {
                        assert_eq!(scene.item(node).unwrap().node.height, 40.);
                    }
                }
                let node = find(&mut engine, "go");
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            drain_scene(&mut engine, &mut scene);
            for node in nodes {
                assert_eq!(scene.item(node).unwrap().node.height, height, "step {i}");
            }
        }
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap(), false);
    check(product!(plan, LINKS), true);
}

#[test]
fn a_line_height_template_can_name_a_relative_theme_length() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/token-leading.with.rs"));
    const PX: Links = include!(concat!(env!("OUT_DIR"), "/token-leading.without.rs"));
    let plan = height_plan!("token-leading");
    assert!(LINKS.styles.unwrap().named.is_some());
    assert!(PX.styles.unwrap().named.is_none());
    refuses_incomplete::<{ PX.selection() }>(&plan, PX);
    const PLAIN: Links = include!(concat!(env!("OUT_DIR"), "/unit-leading.with.rs"));
    const WRONG_READER: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            line_height: PLAIN.styles.unwrap().line_height,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    refuses_incomplete::<{ LINKS.selection() }>(&plan, WRONG_READER);
    check_theme_length(CoreEngine::new(&plan, 7, host()).unwrap(), 2.);
    check_theme_length(product!(plan, LINKS), 2.);
}

#[test]
fn a_padded_line_height_token_suffix_retains_the_body_reader() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/prefix-leading.with.rs"));
    const PX: Links = include!(concat!(env!("OUT_DIR"), "/prefix-leading.without.rs"));
    let plan = height_plan!("prefix-leading");
    assert!(LINKS.styles.unwrap().named.is_some());
    assert!(PX.styles.unwrap().named.is_none());
    refuses_incomplete::<{ PX.selection() }>(&plan, PX);
    check_theme_length(CoreEngine::new(&plan, 7, host()).unwrap(), 1.5);
    check_theme_length(product!(plan, LINKS), 1.5);
}

fn check_theme_length(mut engine: impl Engine, changed: f32) {
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut engine, &mut scene);
    let nodes = ["direct", "mounted"].map(|id| find(&mut engine, id));
    for (font, expected) in [
        (Some(17.), 25.5),
        (None, 17. * changed),
        (Some(20.), 20. * changed),
        (Some(24.), 24. * changed),
    ] {
        if let Some(font) = font {
            if font != VIEWPORT.font {
                assert_eq!(
                    engine.resize(Viewport { font, ..VIEWPORT }),
                    Verdict::Accepted
                );
            }
        } else {
            let node = find(&mut engine, "go");
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
        }
        drain_scene(&mut engine, &mut scene);
        for node in nodes {
            assert_eq!(scene.item(node).unwrap().node.height, expected, "{font:?}");
        }
    }
}

#[test]
fn line_height_number_tokens_preserve_their_type_on_live_rows() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/number-leading.with.rs"));
    const PLAIN: Links = include!(concat!(env!("OUT_DIR"), "/number-leading.without.rs"));
    let plan = height_plan!("number-leading");
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let nodes = ["direct", "mounted"].map(|id| find(&mut engine, id));
        for height in [30., 25., 26.] {
            let node = find(&mut engine, "go");
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            drain_scene(&mut engine, &mut scene);
            for node in nodes {
                assert_eq!(scene.item(node).unwrap().node.height, height);
            }
        }
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap());
    check(product!(plan, LINKS));
    assert_eq!(PLAIN.selection(), LINKS.selection());
    refuses_incomplete::<{ PLAIN.selection() }>(&plan, PLAIN);
}

#[test]
fn a_line_height_calculation_requires_the_theme_it_read() {
    const LINKS: Links = include!(concat!(
        env!("OUT_DIR"),
        "/theme-calculation-leading.with.rs"
    ));
    const OLD: Links = include!(concat!(
        env!("OUT_DIR"),
        "/theme-calculation-leading.without.rs"
    ));
    let plan = height_plan!("theme-calculation-leading");
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let [a, b, live] = ["direct", "mounted", "live"].map(|id| find(&mut engine, id));
        let node = find(&mut engine, "go");
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        for (font, expected) in [(17., 25.5), (20., 30.), (24., 36.)] {
            assert_eq!(
                engine.resize(Viewport { font, ..VIEWPORT }),
                Verdict::Accepted
            );
            drain_scene(&mut engine, &mut scene);
            for node in [a, b] {
                assert_eq!(scene.item(node).unwrap().node.height, expected + 4.);
            }
            assert_eq!(scene.item(live).unwrap().node.height, expected);
        }
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap());
    check(product!(plan, LINKS));
    const STALE: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            parse: OLD.styles.unwrap().parse,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    refuses_incomplete::<{ LINKS.selection() }>(&plan, STALE);
}

#[test]
fn mounted_line_height_keeps_the_number_from_a_closed_choice_or_helper() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/number-choices.with.rs"));
    let plan = height_plan!("number-choices");
    fn verify(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        for (step, expected) in [30., 20., 30.].into_iter().enumerate() {
            if step > 0 {
                let node = find(&mut engine, "go");
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted);
            }
            drain_scene(&mut engine, &mut scene);
            for (id, height) in [("choice", expected), ("fixed", 25.)] {
                assert_eq!(
                    scene.item(find(&mut engine, id)).unwrap().node.height,
                    height,
                    "{id}"
                );
            }
        }
    }
    verify(CoreEngine::new(&plan, 7, host()).unwrap());
    verify(product!(plan, LINKS));
    const OLD: Links = include!(concat!(env!("OUT_DIR"), "/number-choices.without.rs"));
    const STALE: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            parse: OLD.styles.unwrap().parse,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    refuses_incomplete::<{ LINKS.selection() }>(&plan, STALE);
}

#[test]
fn linked_line_height_reads_the_current_column_and_theme() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/metric-leading.with.rs"));
    const OLD: Links = include!(concat!(env!("OUT_DIR"), "/metric-leading.without.rs"));
    let plan = height_plan!("metric-leading");
    fn verify(mut engine: impl Engine, base: f32) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let fixed = find(&mut engine, "fixed");
        let height = scene.item(fixed).unwrap().node.height;
        assert_eq!(height, 32. + base);
        let spaced = find(&mut engine, "spaced");
        let spacing = scene.item(spaced).unwrap().node.height;
        assert_eq!(spacing, base);
        let node = find(&mut engine, "go");
        let direct = find(&mut engine, "direct");
        let mounted = find(&mut engine, "mounted");
        for expected in [height, spacing, 26.] {
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            drain_scene(&mut engine, &mut scene);
            for id in [direct, mounted] {
                assert_eq!(scene.item(id).unwrap().node.height, expected);
            }
        }
    }
    for (column, base) in [(StyleColumn::Ios, 16.), (StyleColumn::Mac, 10.)] {
        let inputs = HostInputs { column, ..host() };
        verify(CoreEngine::new(&plan, 7, inputs).unwrap(), base);
        verify(product!(plan, LINKS, column), base);
    }
    const STALE: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            metric: OLD.styles.unwrap().metric,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    let missing = STALE
        .in_column(StyleColumn::Ios)
        .admit_linked::<false, { LINKS.selection() }>(&plan)
        .unwrap()
        .missing;
    assert!(missing.contains_key("style.value-unlinked"), "{missing:?}");
}

#[test]
fn helper_height_uses_the_host_column_when_the_row_appears() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/helper-write-leading.with.rs"));
    let plan = height_plan!("helper-write-leading");
    fn verify(mut engine: impl Engine, spacing: f32, large: f32) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let direct = find(&mut engine, "direct");
        assert_eq!(scene.item(direct).unwrap().node.height, 26.);
        for (height, other) in [(spacing, large), (8., 28.), (38., 28.)] {
            let node = find(&mut engine, "go");
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted, "expected {height}");
            drain_scene(&mut engine, &mut scene);
            let choice = find(&mut engine, "choice");
            assert_eq!(scene.item(choice).unwrap().node.height, other);
            for id in [direct, find(&mut engine, "mounted")] {
                assert_eq!(scene.item(id).unwrap().node.height, height);
            }
        }
    }
    for (column, spacing, large) in [
        (StyleColumn::Mac, 10., 20.),
        (StyleColumn::Ios, 16., 20.),
        (StyleColumn::Material, 16., 24.),
    ] {
        let inputs = HostInputs { column, ..host() };
        verify(CoreEngine::new(&plan, 7, inputs).unwrap(), spacing, large);
        verify(product!(plan, LINKS, column), spacing, large);
    }
    const OTHER: Links = include!(concat!(env!("OUT_DIR"), "/helper-write-leading.without.rs"));
    const STALE: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            metric: OTHER.styles.unwrap().metric,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    refuses_incomplete::<{ LINKS.selection() }>(&plan, STALE);
}

#[test]
fn a_restored_height_survives_invalid_literal_and_computed_writes() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/open-write-leading.with.rs"));
    let plan = height_plan!("open-write-leading");
    assert!(LINKS.styles.is_some());
    let mut engine = product!(plan, LINKS);
    engine.set_root_settings(std::sync::Arc::new(Settings("20px")));
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    drain_scene(&mut engine, &mut scene);
    let letter = find(&mut engine, "letter");
    assert_eq!(scene.row::<exact_scene::Font>(letter).unwrap().0.size, 20.);
    for id in ["known", "live"] {
        let node = find(&mut engine, id);
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::CommitRefused, "{id}");
        drain_scene(&mut engine, &mut scene);
        assert_eq!(scene.item(letter).unwrap().node.height, 20.);
    }
}

#[test]
fn action_only_fragments_and_captured_choices_reach_direct_and_mounted_text() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/fragment-leading.with.rs"));
    let plan = height_plan!("fragment-leading");
    fn verify(mut engine: impl Engine, medium: f32) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        for (step, (metric, calc)) in [(20., 20.), (medium, 34. + medium), (20., 36.)]
            .into_iter()
            .enumerate()
        {
            if step > 0 {
                let node = find(&mut engine, "go");
                assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
                assert_eq!(engine.run(), Verdict::Accepted, "step {step}");
            }
            drain_scene(&mut engine, &mut scene);
            for (id, expected) in [
                ("direct", metric),
                ("mounted", metric),
                ("calculated", calc),
                ("row", calc),
            ] {
                assert_eq!(
                    scene.item(find(&mut engine, id)).unwrap().node.height,
                    expected,
                    "{id} at {step}"
                );
            }
        }
    }
    for (column, medium) in [(StyleColumn::Ios, 16.), (StyleColumn::Mac, 10.)] {
        let inputs = HostInputs { column, ..host() };
        verify(CoreEngine::new(&plan, 7, inputs).unwrap(), medium);
        verify(product!(plan, LINKS, column), medium);
    }
    const STALE: Links = include!(concat!(env!("OUT_DIR"), "/fragment-leading.without.rs"));
    refuses_incomplete::<{ LINKS.selection() }>(&plan, STALE);
}

struct Settings(&'static str);
impl exact_core_plan::RootSettings for Settings {
    fn load(&self, plan: &Plan, id: SlotsId) -> Option<Value> {
        (plan.str(plan.slot(id).name) == "height").then(|| Value::str(self.0))
    }
    fn save(&self, _: &Plan, _: SlotsId, _: &Value) {
        panic!("no preference should have changed")
    }
}

#[test]
fn restored_line_height_is_open_before_mount_and_on_reveal() {
    use std::sync::Arc;
    fn verify(mut engine: impl Engine, expected: f32) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let direct = find(&mut engine, "direct");
        assert_eq!(scene.item(direct).unwrap().node.height, expected);
        let node = find(&mut engine, "go");
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        drain_scene(&mut engine, &mut scene);
        for id in [direct, find(&mut engine, "mounted")] {
            assert_eq!(scene.item(id).unwrap().node.height, expected);
        }
    }
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/restored-leading.with.rs"));
    const CLOSED: Links = include!(concat!(env!("OUT_DIR"), "/restored-leading.without.rs"));
    let plan = height_plan!("restored-leading");
    for (raw, expected) in [("40px", 40.), ("1.5rem", 25.5)] {
        let settings = Arc::new(Settings(raw));
        let mut interpreter = CoreEngine::new(&plan, 7, host()).unwrap();
        interpreter.set_root_settings(settings.clone());
        verify(interpreter, expected);
        let mut generated = product!(plan, LINKS);
        generated.set_root_settings(settings);
        verify(generated, expected);
    }
    // This plan never names a base length. Its generated links cannot
    // invent a column answer for a setting from a different plan.
    assert!(LINKS.styles.unwrap().metric.is_none());
    for (column, base) in [(StyleColumn::Ios, 16.), (StyleColumn::Mac, 10.)] {
        let settings = Arc::new(Settings("space.md"));
        let inputs = HostInputs { column, ..host() };
        let mut interpreter = CoreEngine::new(&plan, 7, inputs).unwrap();
        interpreter.set_root_settings(settings.clone());
        verify(interpreter, base);
        let mut generated = product!(plan, LINKS, column);
        generated.set_root_settings(settings);
        let refusal = generated.open("/").unwrap_err();
        assert!(
            refusal.detail.starts_with("Invalid `line-height` binding ")
                && refusal.detail.contains(r#"on testId "direct""#),
            "{refusal:?}"
        );
    }
    assert!(CLOSED.styles.unwrap().line_height.is_none());
    refuses_incomplete::<{ LINKS.selection() }>(
        &plan,
        Links {
            styles: CLOSED.styles,
            ..LINKS
        },
    );
}

#[test]
fn fixed_line_height_helpers_read_base_lengths_in_the_host_column() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/base-helper-leading.with.rs"));
    const OLD: Links = include!(concat!(env!("OUT_DIR"), "/base-helper-leading.without.rs"));
    let plan = height_plan!("base-helper-leading");
    fn verify(mut engine: impl Engine, base: f32) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        let go = find(&mut engine, "go");
        assert_eq!(engine.post(Event::Press { node: go }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        drain_scene(&mut engine, &mut scene);
        for (id, height) in [
            ("literal", base),
            ("direct", base),
            ("mounted", base),
            ("calculated", 2. * VIEWPORT.font + base),
            ("more", 2. * VIEWPORT.font + base),
        ] {
            let node = find(&mut engine, id);
            assert_eq!(scene.item(node).unwrap().node.height, height, "{id}");
        }
    }
    for (column, base) in [(StyleColumn::Ios, 16.), (StyleColumn::Mac, 10.)] {
        let inputs = HostInputs { column, ..host() };
        verify(CoreEngine::new(&plan, 7, inputs).unwrap(), base);
        verify(product!(plan, LINKS, column), base);
    }
    assert!(LINKS.styles.unwrap().font_math.is_some());
    for styles in [
        &const {
            exact_core_plan::StyleUnit {
                metric: OLD.styles.unwrap().metric,
                ..*LINKS.styles.unwrap()
            }
        },
        &const {
            exact_core_plan::StyleUnit {
                font_math: None,
                ..*LINKS.styles.unwrap()
            }
        },
    ] {
        refuses_incomplete::<{ LINKS.selection() }>(
            &plan,
            Links {
                styles: Some(styles),
                ..LINKS
            },
        );
    }
}

#[track_caller]
fn verify_heights<const D: bool, const E: bool, const R: bool, const S: u32>(
    mut engine: CoreEngine<D, E, R, S>,
    ids: &[&str],
    expected: &[f32],
    restore: bool,
) where
    CoreEngine<D, E, R, S>: exact_core_engine::DataPath,
{
    struct Saved;
    impl exact_core_plan::RootSettings for Saved {
        fn load(&self, p: &Plan, slot: SlotsId) -> Option<Value> {
            (p.str(p.slot(slot).name) == "height").then(|| Value::str("1.5rem"))
        }
        fn save(&self, p: &Plan, slot: SlotsId, value: &Value) {
            assert_eq!(p.str(p.slot(slot).name), "height");
            assert_eq!(value.as_str(), Some("calc(3rem + 2px)"));
        }
    }
    if restore {
        engine.set_root_settings(std::sync::Arc::new(Saved));
    }
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    for (i, &height) in expected.iter().enumerate() {
        if i != 0 {
            let node = find(&mut engine, "go");
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
        }
        drain_scene(&mut engine, &mut scene);
        for id in ids {
            let node = find(&mut engine, id);
            assert_eq!(
                scene.item(node).unwrap().node.height,
                height,
                "{id} step {i}"
            );
        }
    }
}

macro_rules! columns {
    ($name:literal, $base:ident, $ids:expr, $heights:expr) => {
        columns!($name, $base, $ids, $heights, false)
    };
    ($name:literal, $base:ident, $ids:expr, $heights:expr, $restore:expr) => {{
        const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/", $name, ".with.rs"));
        let plan = height_plan!($name);
        for (column, $base) in [
            (StyleColumn::Mac, 10.),
            (StyleColumn::Ios, 16.),
            (StyleColumn::Material, 16.),
        ] {
            let inputs = HostInputs { column, ..host() };
            verify_heights(
                CoreEngine::new(&plan, 7, inputs).unwrap(),
                $ids,
                $heights,
                $restore,
            );
            verify_heights(product!(plan, LINKS, column), $ids, $heights, $restore);
        }
        LINKS
    }};
}

#[test]
fn line_height_collects_literals_after_a_branch_and_on_both_paths() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/branch-leading.with.rs"));
    let plan = height_plan!("branch-leading");
    fn check(mut engine: impl Engine) {
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        drain_scene(&mut engine, &mut scene);
        for expected in [71., 86.] {
            let node = find(&mut engine, "go");
            assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
            drain_scene(&mut engine, &mut scene);
            for (id, height) in [("following", 53.), ("choice", expected)] {
                let node = find(&mut engine, id);
                assert_eq!(scene.item(node).unwrap().node.height, height, "{id}");
            }
        }
    }
    check(CoreEngine::new(&plan, 7, host()).unwrap());
    check(product!(plan, LINKS));
}

#[test]
fn helper_cleanup_preserves_both_line_height_writes() {
    columns!(
        "helper-branch-leading",
        _base,
        &["direct", "mounted"],
        &[20., 38., 53.]
    );
}

#[test]
fn framed_heights_keep_their_local_initializer_and_writer() {
    columns!("owned-leading", _base, &["owned"], &[38., 53.]);
}

#[test]
fn a_direct_saved_height_requires_the_writers_metric_at_admission() {
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/direct-saved-leading.with.rs"));
    const OLD: Links = include!(concat!(env!("OUT_DIR"), "/direct-saved-leading.without.rs"));
    const STALE: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            metric: OLD.styles.unwrap().metric,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    let plan = height_plan!("direct-saved-leading");
    let missing = STALE
        .in_column(StyleColumn::Ios)
        .admit_linked::<false, { LINKS.selection() }>(&plan)
        .unwrap()
        .missing;
    assert!(
        missing.contains_key("style-binding.computed"),
        "{missing:?}"
    );
    columns!("direct-saved-leading", base, &["direct"], &[20., base]);
}

#[test]
fn persisted_line_height_keeps_its_initial_calculation_and_writer() {
    columns!(
        "persist-calc-leading",
        _base,
        &["direct", "mounted"],
        &[38., 53.]
    );
    columns!(
        "persist-calc-leading",
        _base,
        &["direct", "mounted"],
        &[25.5, 53.],
        true
    );
    const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/persist-calc-leading.with.rs"));
    const STALE: Links = Links {
        styles: Some(&exact_core_plan::StyleUnit {
            font_math: None,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    let plan = height_plan!("persist-calc-leading");
    refuses_incomplete::<{ LINKS.selection() }>(&plan, STALE);
}

macro_rules! metric_height {
    ($name:literal, $base:ident, $expected:expr) => {{
        columns!($name, $base, &["direct", "mounted"], $expected);
        const LINKS: Links = include!(concat!(env!("OUT_DIR"), "/", $name, ".with.rs"));
        const OTHER: Links = include!(concat!(env!("OUT_DIR"), "/", $name, ".without.rs"));
        const STALE: Links = Links {
            styles: Some(&exact_core_plan::StyleUnit {
                metric: OTHER.styles.unwrap().metric,
                ..*LINKS.styles.unwrap()
            }),
            ..LINKS
        };
        let plan = height_plan!($name);
        refuses_incomplete::<{ LINKS.selection() }>(&plan, STALE);
    }};
}

#[test]
fn height_uses_helper_locals_after_an_earlier_store() {
    metric_height!("local-helper-leading", base, &[26., base]);
}

#[test]
fn height_uses_the_selected_template_in_a_helper() {
    metric_height!("branch-helper-leading", base, &[26., base, 20.]);
}

#[test]
fn direct_open_height_uses_the_fixed_helpers_metric() {
    metric_height!("open-helper-leading", base, &[26., base]);
}

#[test]
fn fixed_height_accepts_a_numeric_result_after_string_concatenation() {
    let plan = height_plan!("number-helper-leading");
    let numeric = plan.bindings.iter().filter(|b| {
        b.kind == exact_plan::BindingKind::Style
            && b.id == exact_kernel_style::StyleId::LineHeight as u16
            && exact_core_plan::fixed_template(&plan, b) == Some(exact_plan::Value::Number(1.5))
    });
    assert_eq!(numeric.count(), 2);
    columns!(
        "number-helper-leading",
        _base,
        &["direct", "mounted"],
        &[30.]
    );
}

#[test]
fn guarded_line_height_uses_the_host_metric_column() {
    metric_height!("metric-choice-leading", base, &[base, 20., base]);
}

#[test]
fn direct_helper_height_needs_no_mount_table() {
    let links = columns!("direct-helper-leading", base, &["direct"], &[base]);
    assert_eq!(links.selection() & MOUNTED_STYLE, 0);
}

#[test]
fn an_open_writer_does_not_hide_a_later_line_height_calculation() {
    columns!(
        "mixed-first-leading",
        _base,
        &["direct", "mounted"],
        &[38., 53.]
    );
    columns!(
        "mixed-first-leading",
        _base,
        &["direct", "mounted"],
        &[25.5, 53.],
        true
    );
}

#[test]
fn an_invalid_direct_choice_only_clears_the_selected_height() {
    columns!("invalid-choice-leading", _base, &["direct"], &[20., 24.]);
    columns!("invalid-sibling-leading", _base, &["direct"], &[20., 24.]);
}

#[test]
fn saved_heights_keep_both_helper_and_literal_choices() {
    metric_height!("saved-helper-leading", base, &[26., base, 20.]);
    metric_height!("saved-branch-leading", base, &[26., base, 20.]);
    metric_height!("reused-leading", base, &[26., base, 20.]);
}

#[test]
fn height_choices_keep_the_metric_on_either_side_of_a_live_value() {
    metric_height!("choice-helper-leading", base, &[20., base, 20.]);
    metric_height!("live-choice-leading", base, &[20., base, 20.]);
    metric_height!("live-other-leading", base, &[20., base, 20.]);
    columns!(
        "live-other-leading",
        base,
        &["direct", "mounted"],
        &[25.5, base, 25.5],
        true
    );
}

#[test]
fn a_short_circuit_guard_preserves_outer_height_locals() {
    metric_height!("guard-local-leading", base, &[26., base, 20., base]);
}

#[test]
fn a_height_helper_uses_both_choices_of_its_argument() {
    metric_height!("argument-leading", base, &[base, 8., base]);
}

#[test]
fn a_conditional_height_keeps_setting_defaults_and_writes() {
    metric_height!("conditional-setting-leading", base, &[base, 20., 8.]);
    const LINKS: Links = include!(concat!(
        env!("OUT_DIR"),
        "/conditional-setting-leading.with.rs"
    ));
    let plan = height_plan!("conditional-setting-leading");
    let mut engine = product!(plan, LINKS);
    engine.set_root_settings(std::sync::Arc::new(Settings("space.lg")));
    let error = engine.open("/").unwrap_err();
    assert!(
        error.detail.starts_with("Invalid `line-height` binding ")
            && error.detail.contains(r#"on testId "direct""#),
        "{error:?}"
    );
}

#[test]
fn line_height_follows_a_derive_inside_an_open_choice() {
    metric_height!("derived-setting-leading", base, &[base, 20., 8.]);
}

#[test]
fn a_writer_reads_another_setting_across_list_callbacks() {
    metric_height!("copied-leading", base, &[26., base, 8.]);
}

#[test]
fn a_height_prefix_survives_conditional_writes() {
    metric_height!("stack-prefix-leading", base, &[26., base, 8., base]);
}

#[test]
fn a_partial_height_read_does_not_hide_a_swapped_metric() {
    metric_height!("swap-leading", base, &[20., base, 20., base]);
}

#[test]
fn optional_height_keeps_the_selected_metric_after_unwrapping() {
    metric_height!("optional-leading", base, &[base, 20., 8.]);
}

#[test]
fn rotating_an_optional_guard_keeps_the_height_writer() {
    metric_height!("rotate-guard-leading", base, &[26., base]);
}

#[test]
fn a_shared_condition_chooses_both_height_fragments() {
    metric_height!("two-fragments-leading", base, &[26., base, 8., base]);
}

#[test]
fn action_statements_keep_the_height_written_on_each_path() {
    metric_height!("statement-leading", base, &[26., base, 8.]);
    metric_height!("match-leading", base, &[26., base, 8.]);
}

#[test]
fn a_component_action_can_write_a_height_after_calling_its_action_prop() {
    columns!("prop-leading", base, &["direct"], &[26., base]);
}

#[test]
fn a_statement_branch_preserves_a_later_height_template() {
    columns!(
        "after-if-leading",
        base,
        &["direct", "mounted"],
        &[26., base, 8.]
    );
}
