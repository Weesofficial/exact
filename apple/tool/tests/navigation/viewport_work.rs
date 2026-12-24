use super::{
    build, fixture, json, prepare_native, walk_with_capture, Options, PathBuf, Result, Simulator,
};

fn source(fit: &str, paint: bool) -> PathBuf {
    let mut contract = String::from("routes nav\n  home \"/\"\n");
    for i in 1..8 {
        contract += &format!("{}r{i} \"/r{i}\"\n", "  ".repeat(i + 1));
    }
    let viewport = if fit.is_empty() {
        String::new()
    } else {
        format!(" viewport-fit=\"{fit}\"")
    };
    let fill = if paint {
        " background-color=\"#f4d5a2\""
    } else {
        ""
    };
    contract += &format!(
        r#"component App
  view
    main width="100%" height="100%"{viewport}{fill}
      for entry in stack(nav) key=entry.id
        column navigationBack="" width="100%" height="100%" position="absolute" inset=0
          column navigationKey=`${{entry.id}}` navigationBar="none" width="100%" height="100%"
            text entry.name
      for item in [1, 2, 3, 4, 5, 6, 7, 8] key=item
        column width=1 height=1 position="absolute"
"#
    );
    fixture(&format!("viewport-work-{fit}-{paint}"), &contract)
}

#[test]
#[ignore = "counts cover flag reads in UIKit at one and eight placed outlets"]
fn viewport_cover_reads_follow_placed_outlets() -> Result<()> {
    prepare_native()?;
    let mut device = Simulator::named(&format!("viewport-work-{}", std::process::id()))?;
    let mut failures = Vec::new();
    for fit in ["", "auto", "cover"] {
        for paint in [false, true] {
            let source = source(fit, paint);
            let mut counterpart = Vec::new();
            for development in [true, false] {
                let app = format!("viewport-work-{fit}-{paint}");
                let product = build::build_app_from(
                    Options {
                        simulator: true,
                        development,
                        reference: false,
                    },
                    &app,
                    &source,
                )?;
                let mut visible = Vec::new();
                for (cold, live, sizes) in [("/", "/r7", [1, 2]), ("/r7", "/", [2, 1])] {
                    let mut steps = vec![json!({"open":live})];
                    if development {
                        steps.extend(
                            [1, 8].map(|n| json!({"measure-viewport-outlets":n.to_string()})),
                        );
                    }
                    let seeds = if development && !fit.is_empty() {
                        &["", "repeats-cover-read"][..]
                    } else {
                        &[""]
                    };
                    for seed in seeds {
                        let row = walk_with_capture(
                            &mut device,
                            &product,
                            cold,
                            &steps,
                            seed,
                            &["--viewport-cover-work", "yes"],
                            |_, _, _, _, _| Ok(None),
                        )?;
                        let states = row["walk"].as_array().unwrap();
                        for (state, size) in states.iter().zip(sizes) {
                            let context = format!("fit={fit:?} paint={paint} development={development} {cold}->{live} outlets={size} seed={seed:?}");
                            let outlets = state["outlets"].as_u64();
                            if outlets != Some(size) || !state["stack"]["frame"].is_array() {
                                failures.push(format!("{context}: wanted {size} mounted outlets and a frame, got {outlets:?} and {}", state["stack"]));
                            }
                            if seed.is_empty() {
                                let frame = &state["stack"]["frame"];
                                let viewport = &row["sessions"][0]["viewport"];
                                if fit == "cover" && frame != viewport {
                                    failures.push(format!(
                                        "{context}: stack frame {frame}, assigned {viewport}"
                                    ));
                                }
                                visible.push(frame.clone());
                            }
                            if development {
                                let work = |name| state["work"][name].as_u64().unwrap_or(0);
                                let placed = work("placed-outlets");
                                let reads = work("cover-flag-reads");
                                let expected = if fit.is_empty() { 0 } else { placed };
                                eprintln!(
                                    "{context}: {reads} reads / {placed} placements, {} ms",
                                    state["milliseconds"]
                                );
                                if placed < size || (reads <= expected) != seed.is_empty() {
                                    failures.push(format!("{context}: {reads} cover-flag reads and {placed} placements, bound {expected}"));
                                }
                                if !seed.is_empty() && reads > expected {
                                    eprintln!(
                                        "{context}: refused by cover-flag read bound {expected}"
                                    );
                                }
                            }
                        }
                        if development {
                            for (state, size) in states[2..].iter().zip([1, 8]) {
                                let sample = &state["viewport-work"];
                                let placed = sample["placed-outlets"].as_u64();
                                let reads = sample["cover-flag-reads"].as_u64();
                                let bound = if fit.is_empty() { 0 } else { size };
                                eprintln!("fit={fit:?} paint={paint} {cold}->{live} seed={seed:?}: {sample}");
                                if placed != Some(size)
                                    || reads.is_none_or(|n| (n <= bound) != seed.is_empty())
                                {
                                    failures.push(format!("fit={fit:?} paint={paint} {cold}->{live} seed={seed:?}: wanted {size} placements, read bound {bound}; got {sample}"));
                                }
                            }
                        }
                    }
                }
                if visible.len() != 4 || visible[0] != visible[3] || visible[1] != visible[2] {
                    failures.push(format!("fit={fit:?} paint={paint} development={development}: cold and live frames {visible:?}"));
                }
                if development {
                    counterpart = visible;
                } else if visible != counterpart {
                    failures.push(format!("fit={fit:?} paint={paint}: release frames {visible:?}, development frames {counterpart:?}"));
                }
            }
        }
    }
    device.delete()?;
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[test]
#[ignore = "checks the window and sheet controller preferences on an owned simulator"]
fn system_bars_follow_the_visible_route_and_presentation() -> Result<()> {
    prepare_native()?;
    let scoped = include_str!("system_bars.contract");
    // A local colour scheme selects scene admission. Exercise the plain native link too.
    let plain = scoped.replace(
        r#"color-scheme="dark" status-bar-style="auto""#,
        r#"status-bar-style="light-content""#,
    );
    assert_ne!(plain, scoped);
    let mut device = Simulator::named(&format!("system-bars-{}", std::process::id()))?;
    let result = check_bars(&mut device, "system-bars", &plain)
        .and_then(|_| check_bars(&mut device, "system-bars-scoped", scoped));
    device.delete()?;
    result?;
    duo_status_bar::toggle_follows_the_controller_guide()
}

fn follows_guide(tops: &[[f64; 2]], end: f64) -> bool {
    tops.last()
        .is_some_and(|[guide, _]| (guide - end).abs() < 0.5)
        && tops
            .iter()
            .all(|[guide, button]| (guide - button).abs() < 0.5)
}

#[test]
fn status_bar_samples_refuse_a_late_or_missing_move() {
    assert!(follows_guide(&[[20., 20.], [0., 0.]], 0.));
    assert!(follows_guide(&[[62., 62.]], 62.));
    assert!(!follows_guide(&[[20., 20.], [0., 20.], [0., 0.]], 0.));
    assert!(!follows_guide(&[[0., 0.], [20., 0.], [20., 20.]], 20.));
    assert!(!follows_guide(&[[20., 20.]], 0.));
    assert!(!follows_guide(&[[0., 62.], [0., 0.]], 0.));
    assert!(!follows_guide(&[], 20.));
}

#[test]
fn status_bar_sheet_text_clears_the_local_corners() {
    use exact_engine_api::*;
    // Shrink the label against each side so its intrinsic size exposes that side's padding.
    for (align, extra) in [("flex-start", 13.), ("flex-end", 7.)] {
        let source = include_str!("system_bars.contract")
            .replace(
                r#"navigationPresentation="modal""#,
                r#"navigationPresentation="modal" testId="sheet-root""#,
            )
            .replace(
                r#"text "In sheet""#,
                &format!(r#"text "In sheet" align-self="{align}""#),
            );
        let mut engine = exact_apple_session::core_engine(
            &contract::compile(&source).unwrap().encode(),
            1,
            Box::new(super::Measure),
            Viewport {
                width: 375.,
                height: 667.,
                font: 17.,
            },
        )
        .unwrap();
        engine.open("/info").unwrap();
        let mut scene = exact_scene::Snapshot::default();
        let publish = |engine: &mut exact_apple_session::CoreEngine,
                       scene: &mut exact_scene::Snapshot| {
            if let Some(rev) = engine.take_revision().unwrap() {
                let ack = Acknowledgement::new(
                    rev.header.session,
                    rev.header.revision,
                    rev.header.generation,
                );
                scene.apply(&rev).unwrap();
                assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
            }
        };
        publish(&mut engine, &mut scene);
        let mut find = |test_id: &str| {
            let Answered::Node(Some(node)) = engine
                .sync(Question::Find {
                    test_id: test_id.into(),
                })
                .unwrap()
            else {
                panic!("missing {test_id}")
            };
            node
        };
        let node = find("sheet-root");
        let label = find("sheet-label");
        let owner = ContentOwnerId {
            node,
            generation: scene.item(node).unwrap().node.generation,
        };
        let sample = OwnerSample {
            width: 375.,
            height: 647.,
            cover: 1,
            safe_area: SafeAreaInsets {
                top: 8.,
                left: 3.,
                right: 5.,
                ..Default::default()
            },
        };
        let mut read = |regions| {
            assert!(matches!(
                engine.update_controller_regions(owner, sample, None, [16., 16.], regions),
                Verdict::Accepted | Verdict::Idle
            ));
            publish(&mut engine, &mut scene);
            let n = scene.item(label).unwrap().node;
            [n.width, n.height]
        };
        let [width, height] = read(LayoutRegions::none());
        // The page already consumed the rectangular insets. Only the remainder belongs to the text.
        let mut regions = LayoutRegions::some([[0.; 4]; 5]);
        regions.edges[0] = [19., 12., 0., 16.];
        assert_eq!(read(regions), [width + extra, height + 11.]);
        assert_eq!(read(LayoutRegions::none()), [width, height]);
    }
}

type Frame = [f64; 4];
type GuideSample = [Frame; 2];

fn matches_guide([guide, frame]: GuideSample) -> bool {
    let edges = |[x, y, w, h]: Frame| [x, y, x + w, y + h];
    guide[2] > 0.
        && guide[3] > 0.
        && edges(guide)
            .into_iter()
            .zip(edges(frame))
            .all(|(a, b)| (a - b).abs() < 0.5)
}

fn follows_resize(frames: &[GuideSample], from: Frame, to: Frame) -> bool {
    frames.iter().copied().all(matches_guide)
        && frames.iter().any(|[guide, _]| {
            guide[3] > from[3].min(to[3]) + 0.5 && guide[3] < from[3].max(to[3]) - 0.5
        })
        && frames
            .last()
            .is_some_and(|[guide, _]| matches_guide([to, *guide]))
}

#[test]
fn sheet_resize_rejects_a_jump_or_a_lagging_edge() {
    let small = [0., 0., 402., 300.];
    let middle = [0., 0., 402., 519.];
    let large = [0., 0., 402., 778.];
    let end = [large, large];
    assert!(follows_resize(&[[middle, middle], end], small, large));
    assert!(follows_resize(
        &[[middle, middle], [small, small]],
        large,
        small
    ));
    assert!(!follows_resize(&[[small, small], end], small, large));
    assert!(!follows_resize(&[[middle, middle]], small, large));
    for edge in 0..4 {
        let mut late = middle;
        late[edge] += 1.;
        assert!(!follows_resize(&[[middle, late], end], small, large));
    }
}

// Samples belong to the step that started the transition. Read the endpoint
// in controller coordinates since a floating sheet can scale in the window.
fn guide_at(state: &super::Value) -> Frame {
    let guide = if state["sheetGuide"].is_array() {
        &state["sheetGuide"]
    } else {
        &state["stack"]["guide"]
    };
    serde_json::from_value(guide.clone()).unwrap()
}

fn check_scroll_transitions(states: &[super::Value]) {
    for (i, pair) in states.windows(2).enumerate() {
        let frames: Vec<GuideSample> =
            serde_json::from_value(pair[0]["safeFrames"].clone()).unwrap_or_default();
        let end = guide_at(&pair[1]);
        assert!(
            frames.iter().copied().all(matches_guide)
                && frames
                    .last()
                    .is_some_and(|[guide, _]| matches_guide([end, *guide])),
            "step {i}: expected {end:?}, observed {frames:?}"
        );
    }
}

fn check_bars(device: &mut Simulator, app: &str, contract: &str) -> Result<()> {
    let source = fixture(app, contract);
    let product = build::build_app_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        app,
        &source,
    )?;
    let toggle = json!({"press":"Toggle","check-safe-frame":"next","wait-for-clock":"yes"});
    let steps = [
        toggle.clone(),
        toggle,
        json!({"press":"Detail"}),
        json!({"press":"Sheet","check-safe-frame":"sheet-label"}),
        json!({"press":"Close"}),
        json!({"press":"Home"}),
    ];
    let record = walk_with_capture(device, &product, "/", &steps, "", &[], |_, _, _, _, _| {
        Ok(None)
    })?;
    let states = record["walk"].as_array().unwrap();
    // UIKit raw values for darkContent and lightContent.
    let (dark, light) = (3, 1);
    let expected = [dark, light, dark, light, light, light, dark];
    assert_eq!(states.len(), expected.len());
    let visible = |index: usize, name: &str| -> [f64; 4] {
        let frame = &states[index]["labels"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["text"] == name && item["shown"] == true)
            .unwrap_or_else(|| panic!("{app} step {index}: {name} not visible"))["frame"];
        serde_json::from_value(frame.clone()).unwrap()
    };
    let check = |i, guide: &super::Value, top, bottom| {
        let [x, y, w, h]: [f64; 4] = serde_json::from_value(guide.clone()).unwrap();
        let first = visible(i, top);
        let last = visible(i, bottom);
        assert!(w > 0. && h > 0.);
        for [left, _, width, _] in [first, last] {
            assert!(
                (left - x).abs() < 0.5 && (left + width - x - w).abs() < 0.5,
                "{app} step {i}: {top}/{bottom} sides {first:?} {last:?} vs {guide}"
            );
        }
        assert!(
            (first[1] - y).abs() < 0.5 && (last[1] + last[3] - y - h).abs() < 0.5,
            "{app} step {i}: {top}/{bottom} edges {first:?} {last:?} vs {guide}"
        );
    };
    for i in [0, 1, 2, 6] {
        check(i, &states[i]["stack"]["contentFrame"], "Detail", "Toggle");
    }
    for i in [3, 4, 5] {
        check(i, &states[i]["stack"]["contentFrame"], "Sheet", "Home");
    }
    for i in [0, 1, 3] {
        let frames: Vec<GuideSample> =
            serde_json::from_value(states[i]["safeFrames"].clone()).unwrap_or_default();
        let tops: Vec<_> = frames
            .iter()
            .map(|[guide, view]| [guide[1], view[1]])
            .collect();
        let end = guide_at(&states[i + 1])[1];
        assert!(
            follows_guide(&tops, end),
            "{app} step {i}: guide and control {tops:?}, final guide {end}"
        );
    }
    check(4, &states[4]["sheetContentFrame"], "In sheet", "Close");
    for label in ["Detail", "Toggle"] {
        let home = visible(0, label);
        assert_eq!(visible(2, label), home, "restoring the bars moved {label}");
        assert_eq!(visible(6, label), home, "returning home moved {label}");
    }
    for (i, (state, style)) in states.iter().zip(expected).enumerate() {
        assert_eq!(state["refusal"], "", "step {i}");
        assert_eq!(state["statusStyle"], style, "step {i}");
        assert_eq!(state["barsHidden"], i == 1, "step {i}");
        assert_eq!(
            state["sheetBarsHidden"].as_bool(),
            (i == 4).then_some(true),
            "step {i}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "checks the mounted Duo Lab scroll view and controller on a simulator"]
fn duo_scroll_policies_follow_the_controller_guide() -> Result<()> {
    let route = "/safe-areas/scroll-policies";
    // Button, UIKit adjustment raw value, authored margin, automatic indicators.
    let samples = [
        ("launch", 0, 0., true),
        ("never", 2, 0., true),
        ("Add 20 points per edge", 2, 20., true),
        ("Indicators automatic", 2, 20., false),
        ("always", 3, 20., false),
        ("Indicators fixed", 3, 20., true),
        ("scrollable-axes", 1, 20., true),
        ("Indicators automatic", 1, 20., false),
        ("automatic", 0, 20., false),
        ("Indicators fixed", 0, 20., true),
        ("Add 20 points per edge", 0, 0., true),
    ];
    let steps: Vec<_> = samples[1..]
        .iter()
        .map(|(label, ..)| json!({"press": label}))
        .collect();
    let states = duo_presentations("safe-area-parity", route, &steps)?;
    assert_eq!(states.len(), samples.len());
    for (state, (button, mode, extra, automatic)) in states.iter().zip(samples) {
        assert_eq!(state["url"], route);
        let port: ContentScroll = serde_json::from_value(state["contentScroll"].clone()).unwrap();
        let guide = serde_json::from_value(state["stack"]["contentFrame"].clone()).unwrap();
        let page = serde_json::from_value(state["stack"]["frame"].clone()).unwrap();
        eprintln!("{button} guide {guide:?}, {port:?}");
        assert_eq!(port.mode, mode, "{button}");
        assert_eq!(port.automatic, automatic, "{button}");
        assert_eq!(port.vertical, [0., 0.], "{button}");
        assert!(
            port.follows_guide(page, guide, extra),
            "{button}: {page:?} {guide:?} {port:?}"
        );
        assert!(
            state["labels"].as_array().unwrap().iter().any(|label| {
                label["text"] == "as expected"
                    && label["shown"] == true
                    && label["ink"].as_u64().unwrap_or(0) > 0
            }),
            "{button}: missing visible verdict"
        );
    }
    Ok(())
}

#[derive(Debug, serde::Deserialize)]
struct ContentScroll {
    frame: [f64; 4],
    adjusted: [f64; 2],
    offset: f64,
    mode: u8,
    automatic: bool,
    vertical: [f64; 2],
}

impl ContentScroll {
    fn follows_guide(
        &self,
        [_, page_top, _, page_height]: [f64; 4],
        [_, safe_top, _, safe_height]: [f64; 4],
        margin: f64,
    ) -> bool {
        let [_, top, _, height] = self.frame;
        let [start, end] = self.adjusted;
        let near = |a: f64, b: f64| (a - b).abs() <= 0.5;
        near(top, page_top)
            && near(height, page_height)
            && near(self.offset, -start)
            && near(top + start, safe_top + margin)
            && near(top + height - end, safe_top + safe_height - margin)
    }
}

#[test]
fn duo_scroll_rejects_missing_or_repeated_clearance() {
    let guide = [0., 82., 382., 562.];
    let page = [0., 0., 466., 678.];
    let mut port = ContentScroll {
        frame: page,
        adjusted: [102., 54.],
        offset: -102.,
        mode: 2,
        automatic: true,
        vertical: [0.; 2],
    };
    assert!(port.follows_guide(page, guide, 20.));
    port.offset = -82.;
    assert!(!port.follows_guide(page, guide, 20.));
    for adjusted in [[82., 54.], [102., 34.], [184., 54.], [102., 88.]] {
        port.adjusted = adjusted;
        port.offset = -adjusted[0];
        assert!(!port.follows_guide(page, guide, 20.), "{adjusted:?}");
    }
}

#[test]
#[ignore = "checks a selected UIKit list under a large title and the iOS 27 navigation item policy"]
fn moving_edge_applies_bar_settings_and_moves_the_first_row_once() -> Result<()> {
    let route = "/safe-areas/moving-edge";
    let steps = [
        json!({"press":"Minimize the bar on scroll"}),
        json!({"press":"Keep safe area fixed"}),
        json!({"press":"Stop minimizing the bar"}),
        json!({"press":"Adjust safe area with bar"}),
        json!({"scroll":"-60"}),
        json!({"scroll":"0"}),
        json!({"scroll":"50"}),
        json!({"scroll":"100"}),
    ];
    let states = duo_presentations("moving-edge", route, &steps)?;
    assert_eq!(states.len(), steps.len() + 1);
    // UIKit raw values for never/onScrollDown and enabled/disabled.
    let runtime = exact_apple_tool::simulator::pin().runtime;
    let (major, _) = runtime
        .split_once("iOS-")
        .unwrap()
        .1
        .split_once('-')
        .unwrap();
    let supports_policy = major.parse::<u32>().unwrap() >= 27;
    let policies = [[1, 1], [2, 1], [2, 2], [1, 2], [1, 1]];
    let mut rest = None;
    let mut previous_top = 0.;
    for (i, state) in states.iter().enumerate() {
        assert_eq!(state["url"], route);
        if supports_policy {
            assert_eq!(state["barPolicy"], json!(policies[i.min(4)]));
        } else {
            assert!(state.get("barPolicy").is_none());
        }
        let port: ContentScroll = serde_json::from_value(state["contentScroll"].clone()).unwrap();
        assert_eq!(port.mode, 0);
        assert!(port.automatic);
        if i < policies.len() {
            assert!((port.offset + port.adjusted[0]).abs() <= 0.5);
        } else {
            let requested: f64 = steps[i - 1]["scroll"].as_str().unwrap().parse().unwrap();
            // UIKit preserves distance from the adjusted top when the
            // requested offset collapses the large title during the write.
            let travel = port.offset + port.adjusted[0];
            assert!((travel - (requested + previous_top)).abs() <= 0.5);
        }
        previous_top = port.adjusted[0];
        let row = state["labels"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["text"] == "Row 1")
            .unwrap();
        let y = row["frame"][1].as_f64().unwrap();
        let document_y = y + port.offset;
        let original = *rest.get_or_insert(document_y);
        assert!(
            (document_y - original).abs() <= 0.5,
            "step {i} row {row} {port:?}"
        );
    }
    duo_navigation::titles_follow_the_controller()?;
    duo_navigation::toolbar_follows_the_controller()?;
    duo_navigation::vertical_bar_follows_the_controller()?;
    duo_navigation::strips_follow_the_controller()?;
    duo_navigation::regions_follow_the_controller()
}

#[test]
#[ignore = "present and dismiss the full-screen Duo Lab route on an iOS simulator"]
fn duo_fullscreen_clears_the_window_and_restores_the_presenter() -> Result<()> {
    let route = "/safe-areas/fullscreen";
    let open = "Open full screen";
    let states = duo_presentations(
        "fullscreen",
        route,
        &[json!({"press": open}), json!({"press": "Done"})],
    )?;
    assert_eq!(states.len(), 3);
    let presenter = &states[0]["labels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|label| label["text"] == "Content edges")
        .unwrap()["node"];
    for (index, state) in states.iter().enumerate() {
        let covered = index == 1;
        let labels = state["labels"].as_array().unwrap();
        assert!(labels.iter().any(|label| &label["node"] == presenter
            && label["text"] == "Content edges"
            && label["shown"] == !covered));
        let verdicts = labels
            .iter()
            .filter(|label| label["shown"] == true && label["text"] == "holds")
            .count();
        assert_eq!(verdicts, if covered { 8 } else { 4 }, "step {index}");
        let (scroll, guide) = if covered {
            assert_eq!(state["url"], "/safe-areas/fullscreen/cover");
            assert_eq!(state["hits"]["Done"], "Done");
            assert_ne!(state["hits"][open], open);
            (&state["sheetScrollFrame"], &state["sheetContentFrame"])
        } else {
            assert_eq!(state["url"], route);
            assert_eq!(state["hits"][open], open);
            (
                &state["contentScroll"]["frame"],
                &state["stack"]["contentFrame"],
            )
        };
        check_guide(index, scroll, guide);
    }
    assert_eq!(
        states[0]["contentScroll"]["frame"],
        states[2]["contentScroll"]["frame"]
    );
    Ok(())
}

fn check_guide(index: usize, scroll: &super::Value, guide: &super::Value) {
    let actual: [f64; 4] = serde_json::from_value(scroll.clone()).unwrap();
    let expected: [f64; 4] = serde_json::from_value(guide.clone()).unwrap();
    assert!(actual[2] > 0. && actual[3] > 0.);
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() <= 0.5),
        "step {index}: {scroll} vs {guide}"
    );
}

fn presenter_text(depth: usize, edges: [f64; 4]) -> String {
    let [top, right, bottom, left] = edges.map(f64::round);
    let owner = if depth == 1 { "Outer" } else { "Inner" };
    format!("{owner} presenter {top} {right} {bottom} {left}")
}

#[test]
#[ignore = "compare each Duo Lab sheet to its UIKit presenter and layout guide"]
fn duo_nested_sheets_follow_the_immediate_presenter() -> Result<()> {
    let route = "/safe-areas/sheet-nested";
    let taps = [
        "Open the outer sheet",
        "Open the inner sheet",
        "Close inner",
        "Close outer",
    ];
    let outer = "sheet-nested-outer-scroll";
    let inner = "sheet-nested-inner-scroll";
    let press = |index: usize, id: &str| json!({"press": taps[index], "check-safe-frame": id});
    let adjust = |value: &str| {
        json!({
            "outer-insets": value,
            "check-safe-frame": inner,
            "check-presenter": "sheet-nested-inner-presenter",
        })
    };
    let steps = [
        press(0, outer),
        press(1, inner),
        adjust("17"),
        adjust("0"),
        adjust("17"),
        press(2, outer),
        json!({"outer-insets":"0", "check-safe-frame":outer}),
        press(3, "sheet-nested-scroll"),
    ];
    let states = duo_presentations("nested", route, &steps)?;
    assert_eq!(states.len(), steps.len() + 1);
    check_scroll_transitions(&states);
    for (index, state) in states.iter().enumerate() {
        let depth = [0, 1, 2, 2, 2, 2, 1, 1, 0][index];
        assert_eq!(state["modalDepth"], depth);
        let suffix = ["", "/outer", "/outer/inner"][depth];
        assert_eq!(state["url"], format!("{route}{suffix}"));
        let labels = compact_sheet::sheet_readings(state, "sheet-nested-");
        assert_eq!(
            labels.iter().filter(|l| l["text"] == "holds").count(),
            4 + depth * 6,
            "step {index}"
        );
        let button = taps[depth];
        assert_eq!(state["hits"][button], button, "step {index}");
        if depth == 0 {
            check_guide(
                index,
                &state["contentScroll"]["frame"],
                &state["stack"]["contentFrame"],
            );
            continue;
        }
        assert_eq!(state["largeFirst"], true, "default sheet at step {index}");
        assert_eq!(state["stopCount"], 1, "default sheet at step {index}");
        assert_eq!(state["hasGrabber"], false, "default sheet at step {index}");
        assert_ne!(state["hits"][taps[depth - 1]], taps[depth - 1]);
        check_guide(
            index,
            &state["sheetScrollFrame"],
            &state["sheetContentFrame"],
        );
        let edges: [f64; 4] = serde_json::from_value(state["presenterInsets"].clone()).unwrap();
        let expected = presenter_text(depth, edges);
        assert!(
            labels.iter().any(|l| l["shown"] == true
                && l["text"]
                    .as_str()
                    .is_some_and(|t| t.split_whitespace().eq(expected.split_whitespace()))),
            "step {index} expected {expected}"
        );
        assert!(!labels
            .iter()
            .any(|l| l["text"] == "differs" || l["text"] == "Waiting for measurements"));
    }
    for index in 2..=4 {
        let samples = states[index]["presenterFrames"]
            .as_array()
            .expect("missing presenter frames");
        assert!(
            !samples.is_empty(),
            "step {index} never sampled the presenter"
        );
        for sample in samples {
            let edges: [f64; 4] = serde_json::from_value(sample["insets"].clone()).unwrap();
            let expected = presenter_text(2, edges);
            assert!(
                sample["text"]
                    .as_str()
                    .unwrap()
                    .split_whitespace()
                    .eq(expected.split_whitespace()),
                "step {index} expected {expected} after commit, observed {sample}"
            );
        }
        assert_eq!(
            samples.last().unwrap()["insets"],
            states[index + 1]["presenterInsets"]
        );
    }
    for (edge, growth) in [(0, 17.), (2, 34.)] {
        let inset = |step: usize| states[step]["presenterInsets"][edge].as_f64().unwrap();
        assert!((inset(3) - inset(2) - growth).abs() <= 0.5);
        assert_eq!(inset(2), inset(4));
        assert_eq!(inset(3), inset(5));
    }
    assert_ne!(states[1]["sheetScrollFrame"], states[6]["sheetScrollFrame"]);
    assert_eq!(states[1]["sheetScrollFrame"], states[7]["sheetScrollFrame"]);
    Ok(())
}

#[test]
#[ignore = "check Duo Lab page sheet and document sizes against UIKit"]
fn duo_page_sheet_keeps_the_document_allocation() -> Result<()> {
    let route = "/safe-areas/sheet-page";
    let remember = "Remember the viewport";
    let open = "Open the page sheet";
    let steps = [
        json!({"press": remember}),
        json!({"press": open}),
        json!({"sheet-drag": "0.18", "page-drag": "yes"}),
        json!({"press": "Done"}),
    ];
    let states = duo_presentations("Page", route, &steps)?;
    assert_eq!(states.len(), 5);
    let document = &states[0]["stack"]["frame"];
    for (index, state) in states.iter().enumerate() {
        let labels = compact_sheet::sheet_readings(state, "sheet-page-");
        let check_size = |title: &str, bounds: &super::Value| {
            let (width, height) = labels
                .iter()
                .filter_map(|l| l["text"].as_str()?.strip_prefix(title))
                .find_map(|s| s.split_once(" × "))
                .unwrap_or_else(|| panic!("step {index} missing {title}dimensions"));
            for (axis, text) in [(2, width), (3, height)] {
                let expected = bounds[axis].as_f64().unwrap();
                assert!(
                    (text.parse::<f64>().unwrap() - expected).abs() <= 0.5,
                    "step {index} {title}{width} × {height} vs {bounds}"
                );
            }
        };
        check_size("Viewport ", document);
        check_size("Document ", document);
        if index > 0 {
            check_size("Saved ", document);
        }
        let count = labels.iter().filter(|l| l["text"] == "holds").count();
        assert_eq!(count, [4, 5, 11, 11, 5][index], "step {index}");
        assert_eq!(&state["stack"]["frame"], document, "step {index}");
        if matches!(index, 2 | 3) {
            assert_eq!(state["url"], "/safe-areas/sheet-page/sheet");
            assert_eq!(state["modalDepth"], 1);
            assert_ne!(state["hits"][open], open);
            assert_ne!(state["hits"][remember], remember);
            assert_eq!(state["hits"]["Done"], "Done");
            assert_eq!(state["pageSheet"], true);
            let sheet = &state["sheetBounds"];
            check_size("Sheet ", sheet);
            check_size("Window ", document);
            assert!(sheet[3].as_f64().unwrap() < document[3].as_f64().unwrap());
            check_guide(
                index,
                &state["sheetScrollFrame"],
                &state["sheetContentFrame"],
            );
        } else {
            assert_eq!(state["url"], route);
            assert_eq!(state["modalDepth"], 0);
            assert_eq!(state["hits"][open], open);
            check_guide(
                index,
                &state["contentScroll"]["frame"],
                &state["stack"]["contentFrame"],
            );
        }
    }
    assert_eq!(
        states[0]["contentScroll"]["frame"],
        states[4]["contentScroll"]["frame"]
    );
    assert!(states[2]["sheetIdentity"].is_string());
    assert!(states[2]["presenterInsets"].is_array());
    for key in [
        "sheetIdentity",
        "sheetBounds",
        "presenterInsets",
        "sheetContentFrame",
    ] {
        assert_eq!(states[2][key], states[3][key], "{key}");
    }
    check_guide(3, &states[3]["sheetFrame"], &states[2]["sheetFrame"]);
    let start: Frame = serde_json::from_value(states[2]["sheetFrame"].clone()).unwrap();
    let document: Frame = serde_json::from_value(document.clone()).unwrap();
    let samples: Vec<[Frame; 4]> =
        serde_json::from_value(states[2]["sheetFrames"].clone()).unwrap();
    assert!(follows_page_drag(&samples, start, document), "{samples:?}");
    Ok(())
}

fn follows_page_drag(samples: &[[Frame; 4]], start: Frame, document: Frame) -> bool {
    samples
        .iter()
        .any(|[_, _, sheet, _]| sheet[1] > start[1] + 20.)
        && samples
            .last()
            .is_some_and(|[_, _, sheet, _]| matches_guide([start, *sheet]))
        && samples.iter().all(|[guide, port, _, bounds]| {
            matches_guide([*guide, *port]) && matches_guide([document, *bounds])
        })
}

#[test]
fn a_cancelled_page_drag_requires_motion_and_stable_document_bounds() {
    let page = [8., 8., 459., 661.];
    let moved = [8., 98., 459., 661.];
    let document = [0., 0., 951., 669.];
    let guide = [0., 74., 459., 553.];
    let still = [guide, guide, page, document];
    let drag = [guide, guide, moved, document];
    let accepts = |middle| follows_page_drag(&[still, middle, still], page, document);
    assert!(accepts(drag));
    assert!(!accepts(still));
    assert!(!follows_page_drag(&[still, drag], page, document));
    assert!(!accepts([guide, page, moved, document]));
    assert!(!accepts([guide, guide, moved, page]));
}

#[test]
#[ignore = "compare the Duo Lab form sheet to its UIKit window and layout guide"]
fn duo_form_sheet_follows_the_window_edge() -> Result<()> {
    let route = "/safe-areas/sheet-form";
    let open = "Open the form sheet";
    let states = fitted_sheet::form_states(route, open)?;
    assert_eq!(states.len(), 3);
    for (index, state) in states.iter().enumerate() {
        let labels = compact_sheet::sheet_readings(state, "sheet-form-");
        assert!(
            !labels.iter().any(|l| l["text"] == "differs"),
            "step {index}: {state}"
        );
        let count = labels.iter().filter(|l| l["text"] == "holds").count();
        if index == 1 {
            assert_eq!(state["url"], "/safe-areas/sheet-form/sheet");
            assert_eq!(state["modalDepth"], 1);
            assert_eq!(state["formSheet"], true);
            assert_ne!(state["hits"][open], open);
            assert_eq!(state["hits"]["Done"], "Done");
            let edge = |field: &str| {
                let frame = &state[field];
                frame[1].as_f64().unwrap() + frame[3].as_f64().unwrap()
            };
            let window = state["windowBottom"].as_f64().unwrap();
            let gap = edge("windowBounds") - edge("sheetFrame");
            let clear = gap > 0.5 && edge("sheetFrame") <= edge("windowBounds") - window + 0.5;
            let placement = if clear {
                "Clear of the bottom band"
            } else {
                "At the bottom edge"
            };
            assert!(labels
                .iter()
                .any(|l| l["text"] == placement && l["shown"] == true));
            let bottom = if clear { 0. } else { window };
            assert!((state["sheetBottom"].as_f64().unwrap() - bottom).abs() <= 0.5);
            assert_eq!(count, 9);
            check_guide(
                index,
                &state["sheetScrollFrame"],
                &state["sheetContentFrame"],
            );
        } else {
            assert_eq!(state["url"], route);
            assert_eq!(state["modalDepth"], 0);
            assert_eq!(state["hits"][open], open);
            assert_eq!(count, 4);
            check_guide(
                index,
                &state["contentScroll"]["frame"],
                &state["stack"]["contentFrame"],
            );
        }
    }
    assert_eq!(
        states[0]["contentScroll"]["frame"],
        states[2]["contentScroll"]["frame"]
    );
    Ok(())
}

#[path = "duo_navigation.rs"]
mod duo_navigation;

#[path = "native_views.rs"]
mod native_views;

#[path = "duo_status_bar.rs"]
mod duo_status_bar;

#[path = "fitted_sheet.rs"]
mod fitted_sheet;

#[path = "compact_sheet.rs"]
mod compact_sheet;

#[test]
#[ignore = "compare the Duo Lab detents and presenter interaction to the UIKit sheet"]
fn duo_sheet_detents_follow_the_live_presentation() -> Result<()> {
    let route = "/safe-areas/sheet-detents";
    let behind = "Press behind the sheet";
    let steps = [
        json!({"press": "Open the 300 / large sheet"}),
        json!({"press": behind}),
        json!({"press": "Done"}),
        json!({"press": "Open the medium / large sheet"}),
        // UIKit can change the local guide after the opening frame without moving the sheet.
        json!({"wait-for-clock":"settle"}),
        json!({"sheet-orientation":"landscapeLeft"}),
        json!({"press":"Large","wait-for-clock":"settle"}),
        json!({"press":"Medium","wait-for-clock":"settle"}),
        json!({"sheet-orientation":"portrait"}),
        json!({"press":"Large","wait-for-clock":"settle"}),
        json!({"press":"Medium","wait-for-clock":"settle"}),
        json!({"sheet-note":"yes","wait-for-clock":"settle"}),
        json!({"press":"Done","wait-for-clock":"settle"}),
    ];
    let states = duo_presentations("detents", route, &steps)?;
    assert_eq!(states.len(), steps.len() + 1);
    let typing = steps.len() - 1;
    let medium = 4..typing;
    compact_sheet::check_medium(&states[medium.clone()]);
    for (index, state) in states.iter().enumerate() {
        let labels = compact_sheet::sheet_readings(state, "sheet-detents-");
        assert!(
            !labels.iter().any(|l| l["text"] == "differs"),
            "step {index}: {labels:?}"
        );
        if index == typing {
            compact_sheet::check_keyboard(&states[index - 1], state, &states[index + 1]);
            continue;
        }
        let custom = matches!(index, 1 | 2);
        let medium = medium.contains(&index);
        if custom || medium {
            assert_eq!(state["modalDepth"], 1);
            check_guide(
                index,
                &state["sheetScrollFrame"],
                &state["sheetContentFrame"],
            );
            assert_eq!(state["stopCount"], 2);
            assert_eq!(state["hasGrabber"], true);
            assert_eq!(state["edgeAttached"], true);
            assert_eq!(state["scrollExpands"], !custom);
            assert_eq!(state["widthFollows"], custom);
            let content_height = state["sheetGuide"][3].as_f64().unwrap();
            let reported = labels
                .iter()
                .find_map(|l| {
                    l["text"]
                        .as_str()?
                        .strip_prefix("Content height ")?
                        .parse::<f64>()
                        .ok()
                })
                .unwrap();
            assert!((reported - content_height).abs() <= 0.5);
            if custom {
                // UIKit adds the window band to the detent. The floating page can
                // have a smaller local inset and a transform in window coordinates.
                let bottom = state["windowBottom"].as_f64().unwrap();
                let local = state["sheetBottom"].as_f64().unwrap();
                let page = state["sheetBounds"][3].as_f64().unwrap();
                assert!(
                    (page - bottom - 300.).abs() <= 0.5,
                    "step {index}: {page}, {bottom}"
                );
                assert!((content_height + local - page).abs() <= 0.5);
                assert!(state["undimmed"].is_string());
                assert_eq!(state["undimmed"], state["firstStop"]);
                assert_eq!(state["hits"][behind], behind);
            } else {
                assert!(state["undimmed"].is_null());
                assert_ne!(state["hits"][behind], behind);
            }
        } else {
            assert_eq!(state["url"], route);
            assert_eq!(state["modalDepth"], 0);
            check_guide(
                index,
                &state["contentScroll"]["frame"],
                &state["stack"]["contentFrame"],
            );
        }
        let expect = |id: &str, text: &str| {
            let found = labels.iter().find(|l| l["testId"] == id);
            assert_eq!(
                found.and_then(|l| l["text"].as_str()),
                Some(text),
                "step {index}: {id}"
            );
        };
        if custom {
            expect("sheet-detents-selected", "300");
            expect("sheet-detents-300-tall-verdict", "holds");
        }
        if !medium {
            expect("sheet-detents-taps", if index < 2 { "0" } else { "1" });
        }
    }
    fitted_sheet::tracks_content()
}

#[test]
#[ignore = "select the native sheet stops and check local layout and presenter input"]
fn duo_sheet_buttons_move_the_same_controller() -> Result<()> {
    for (name, open, lower) in [
        ("custom", "Open the 300 / large sheet", "300"),
        ("medium", "Open the medium / large sheet", "Medium"),
    ] {
        let custom = name == "custom";
        let scroll = if custom {
            "sheet-detents-sheet-scroll"
        } else {
            "sheet-detents-medium-scroll"
        };
        let steps = [
            json!({"press":open, "check-safe-frame":scroll, "check-sheet-access":"yes"}),
            json!({"press":"Large","wait-for-clock":"settle","check-safe-frame":scroll,"sample-sheet-resize":"yes"}),
            json!({"press":lower,"wait-for-clock":"settle","check-safe-frame":scroll,"sample-sheet-resize":"yes"}),
            json!({"press":"Done","check-safe-frame":"sheet-detents-scroll"}),
        ];
        let states = duo_presentations(name, "/safe-areas/sheet-detents", &steps)?;
        assert_eq!(states.len(), 5);
        check_scroll_transitions(&states);
        for (i, s) in states.iter().enumerate() {
            let check_regions =
                |prefix, source| duo_navigation::check_regions(s, name, i, prefix, source);
            check_regions("page", "pageRegions");
            if (1..=3).contains(&i) {
                check_regions(scroll.strip_suffix("-scroll").unwrap(), "sheetRegions");
            }
            let exposed = i == 0 || i == 4 || custom && i != 2;
            let access: [Vec<String>; 2] = serde_json::from_value(s["access"].clone()).unwrap();
            let counts = |label: &str| {
                access
                    .each_ref()
                    .map(|list| list.iter().filter(|s| *s == label).count())
            };
            assert_eq!(
                counts("Press behind the sheet"),
                [usize::from(exposed), 0],
                "{name} {i}: {access:?}"
            );
            assert_eq!(
                counts("Done"),
                [0, usize::from((1..=3).contains(&i))],
                "{name} {i}: {access:?}"
            );
        }
        for i in [1, 2] {
            let frames: Vec<GuideSample> =
                serde_json::from_value(states[i]["sheetFrames"].clone()).unwrap_or_default();
            assert!(
                follows_resize(&frames, guide_at(&states[i]), guide_at(&states[i + 1])),
                "{name} step {i}: presented guide and scroll {frames:?}"
            );
        }
        let height = |i: usize| states[i]["sheetBounds"][3].as_f64().unwrap();
        assert!(height(2) > height(1) + 100., "{name}: {states:?}");
        assert!((height(3) - height(1)).abs() <= 0.5);
        for (i, s) in states.iter().enumerate().take(4).skip(1) {
            assert_eq!(s["modalDepth"], 1);
            assert_eq!(s["url"], states[1]["url"]);
            assert_eq!(s["sheetIdentity"], states[1]["sheetIdentity"]);
            assert!(s["sheetIdentity"].is_string());
            check_guide(i, &s["sheetScrollFrame"], &s["sheetContentFrame"]);
            assert_eq!(
                s["hits"]["Press behind the sheet"] == "Press behind the sheet",
                custom && i != 2,
                "{name} {i}"
            );
            let labels = compact_sheet::sheet_readings(s, "sheet-detents-");
            assert!(!labels.iter().any(|l| l["text"] == "differs"), "{name} {i}");
            for root in ["sheet-detents", scroll.strip_suffix("-scroll").unwrap()] {
                for edge in ["top", "right", "bottom", "left"] {
                    let id = format!("{root}-root-{edge}-verdict");
                    let label = labels.iter().find(|l| l["testId"] == id);
                    assert_eq!(
                        label.and_then(|l| l["text"].as_str()),
                        Some("holds"),
                        "{name} {i} {id}"
                    );
                }
            }
        }
        assert_eq!(states[4]["modalDepth"], 0);
    }
    Ok(())
}

#[test]
#[ignore = "toggle one-stop and resizable UIKit sheet grabbers without replaying the height"]
fn duo_sheet_grabber_preserves_the_native_stop() -> Result<()> {
    let page = duo_presentations(
        "grabber-page",
        "/safe-areas/sheet-page",
        &[
            json!({"press": "Open the page sheet"}),
            json!({"press": "Auto grabber"}),
            json!({"press": "Show grabber"}),
        ],
    )?;
    let stops = duo_presentations(
        "grabber-stops",
        "/safe-areas/sheet-detents",
        &[
            json!({"press": "Open the 300 / large sheet"}),
            json!({"sheet-large": "yes", "wait-for-clock": "settle"}),
            json!({"press": "Hide grabber"}),
            json!({"press": "Auto grabber"}),
            json!({"press": "300", "wait-for-clock": "settle"}),
        ],
    )?;
    let height = |i: usize| stops[i]["sheetBounds"][3].as_f64().unwrap();
    assert!(height(2) > height(1) + 100.);
    assert!((height(5) - height(1)).abs() <= 0.5);
    for (states, first, count) in [(&page, 1, 1), (&stops, 2, 2)] {
        for (i, visible) in [true, false, true].into_iter().enumerate() {
            let s = &states[first + i];
            assert_eq!(s["hasGrabber"], visible, "step {i} with {count} stops");
            assert_eq!(s["stopCount"], count);
            assert_eq!(s["sheetIdentity"], states[first]["sheetIdentity"]);
            assert_eq!(s["sheetBounds"], states[first]["sheetBounds"]);
            check_guide(i, &s["sheetScrollFrame"], &s["sheetContentFrame"]);
        }
    }
    Ok(())
}

#[path = "../support/ui.rs"]
mod drag_ui;

fn duo_presentations(name: &str, route: &str, steps: &[super::Value]) -> Result<Vec<super::Value>> {
    let product = build::build_app(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "duo-lab",
    )?;
    let mut device = Simulator::named(&format!("duo-{name}-{}", std::process::id()))?;
    let result = walk_with_capture(
        &mut device,
        &product,
        route,
        steps,
        "",
        &[],
        |device, shot, record, i, _| {
            let step = steps.get(i);
            if let Some(which) = step.and_then(|s| s["check-reach"].as_str()) {
                return duo_navigation::reach::capture(
                    device,
                    &product.identifier,
                    record,
                    i,
                    shot,
                    which == "access",
                );
            }
            if step.is_some_and(|s| s["check-photo"].is_string()) {
                let [x, y, w, h]: Frame = serde_json::from_value(
                    record["walk"][i]["artLayout"]["sa-extend-picture"].clone(),
                )
                .unwrap();
                let source = format!(
                    r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func testDuoPhoto() {{
    let app = XCUIApplication(bundleIdentifier: "{}")
    let image = app.images["Alpine water"]
    XCTAssertTrue(image.waitForExistence(timeout: 5))
    XCTAssertEqual(image.frame.minX, {x}, accuracy: 0.5)
    XCTAssertEqual(image.frame.minY, {y}, accuracy: 0.5)
    XCTAssertEqual(image.frame.width, {w}, accuracy: 0.5)
    XCTAssertEqual(image.frame.height, {h}, accuracy: 0.5)
  }}
}}"#,
                    product.identifier
                );
                drag_ui::run_xctest(device, "testDuoPhoto", &source)?;
                return device.screenshot(shot).map(Some);
            }
            if step.is_some_and(|s| s["sheet-note"].is_string()) {
                let before = device.screenshot(shot)?;
                compact_sheet::type_note(device, &product.identifier)?;
                return Ok(Some(before));
            }
            if let Some(turn) = step.and_then(|s| s["sheet-orientation"].as_str()) {
                let before = device.screenshot(shot)?;
                let test = format!("testDuo{name}{i}");
                let source = format!(
                    r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func {test}() {{
    XCUIDevice.shared.orientation = .{turn}
  }}
}}"#
                );
                drag_ui::run_xctest(device, &test, &source)?;
                return Ok(Some(before));
            }
            let Some(fraction) = steps.get(i).and_then(|s| s["sheet-drag"].as_str()) else {
                return device.screenshot(shot).map(Some);
            };
            let frame = |step: usize| -> Frame {
                serde_json::from_value(record["walk"][step]["sheetFrame"].clone()).unwrap()
            };
            let [left, top, width, height] = frame(i);
            let distance = fraction.parse::<f64>().unwrap();
            let (x, y, dy) = if steps[i]["in-content"].is_string() {
                // Start inside the content, clear of the grabber and the controls.
                let start = if distance < 0. { 0.79 } else { 0.21 };
                (left + width * 0.38, top + height * start, height * distance)
            } else {
                let travel = if steps[i]["page-drag"].is_string() {
                    height
                } else {
                    frame(1)[1] - frame(2)[1]
                };
                (left + width / 2., top + 7., travel * distance)
            };
            let test = format!("testDuo{name}{i}");
            let source = format!(
                r#"import XCTest
final class Observe: XCTestCase {{
  @MainActor func {test}() throws {{
    let app = XCUIApplication(bundleIdentifier: "{}")
    XCTAssertTrue(app.wait(for: .runningForeground, timeout: 5))
    // The app can report portrait axes while the sheet is in a landscape window.
    let origin = app.windows.firstMatch.coordinate(withNormalizedOffset: .zero)
    let start = origin.withOffset(CGVector(dx: {x}, dy: {y}))
    start.press(
      forDuration: 0.1, thenDragTo: start.withOffset(CGVector(dx: 0, dy: {dy})),
      withVelocity: 510, thenHoldForDuration: 0.18)
  }}
}}"#,
                product.identifier
            );
            drag_ui::run_xctest(device, &test, &source)?;
            Ok(None)
        },
    );
    let result = result.and_then(|record| {
        if steps
            .first()
            .is_some_and(|s| s["check-sheet-access"].is_string())
        {
            compact_sheet::replay_buttons(
                &device,
                &product.identifier,
                record["walk"].as_array().unwrap(),
                name == "custom",
            )?;
        }
        Ok(record)
    });
    device.delete()?;
    Ok(serde_json::from_value(result?["walk"].take()).unwrap())
}

#[test]
#[ignore = "drag the native sheet handle and check its content during travel and release"]
fn duo_sheet_drag_tracks_the_native_guide() -> Result<()> {
    let steps = [
        json!({"press":"Open the 300 / large sheet","wait-for-clock":"settle"}),
        json!({"press":"Large","wait-for-clock":"settle"}),
        json!({"sheet-drag":"0.68"}),
        json!({"press":"Press behind the sheet"}),
        json!({"press":"Large","wait-for-clock":"settle"}),
        json!({"sheet-drag":"0.24"}),
        json!({"sheet-drag":"0.68"}),
        json!({"sheet-drag":"-0.68"}),
    ];
    let states = duo_presentations("Handle", "/safe-areas/sheet-detents", &steps)?;
    let height = |i: usize| states[i]["sheetBounds"][3].as_f64().unwrap();
    assert!(height(2) > height(1) + 100.);
    for (i, stop) in [(3, 1), (4, 1), (5, 2), (6, 2), (7, 1), (8, 2)] {
        assert_eq!(states[i]["sheetIdentity"], states[1]["sheetIdentity"]);
        assert!(
            (height(i) - height(stop)).abs() < 0.5,
            "unexpected stop at step {i}"
        );
    }
    for (i, taps) in [(3, "0"), (4, "1")] {
        let labels = states[i]["labels"].as_array().unwrap();
        for (id, value) in [
            ("sheet-detents-taps", taps),
            ("sheet-detents-selected", "large"),
        ] {
            assert!(
                labels
                    .iter()
                    .any(|l| l["testId"] == id && l["text"] == value),
                "step {i} {id}"
            );
        }
    }
    for i in [2, 5, 6, 7] {
        let frames: Vec<GuideSample> =
            serde_json::from_value(states[i]["sheetFrames"].clone()).unwrap_or_default();
        let start = guide_at(&states[i]);
        let end = guide_at(&states[i + 1]);
        assert!(
            frames.iter().copied().all(matches_guide)
                && frames
                    .last()
                    .is_some_and(|[guide, _]| matches_guide([end, *guide]))
                && frames
                    .iter()
                    .any(|[guide, _]| (guide[3] - start[3]).abs() > 20.
                        && (guide[3] - end[3]).abs() > 20.),
            "step {i} {start:?} -> {end:?}: {frames:?}"
        );
    }
    Ok(())
}

fn follows_content_swipe(
    frames: &[GuideSample],
    start: Frame,
    end: Frame,
    peak_offset: f64,
    expands: bool,
) -> bool {
    if expands {
        peak_offset < 0.5 && follows_resize(frames, start, end)
    } else {
        peak_offset > 50.
            && matches_guide([start, end])
            && !frames.is_empty()
            && frames.iter().all(|&[guide, frame]| {
                matches_guide([guide, frame]) && matches_guide([start, guide])
            })
    }
}

#[test]
fn sheet_swipes_reject_double_motion_and_no_motion() {
    let low = [0., 0., 402., 300.];
    let mid = [0., 0., 402., 500.];
    let high = [0., 0., 402., 778.];
    let fixed = [[low, low]];
    let move_sheet = [[mid, mid], [high, high]];
    assert!(follows_content_swipe(&fixed, low, low, 120., false));
    assert!(follows_content_swipe(&move_sheet, low, high, 0., true));
    assert!(!follows_content_swipe(&fixed, low, low, 0., false));
    assert!(!follows_content_swipe(&move_sheet, low, high, 120., true));
    assert!(!follows_content_swipe(
        &[[mid, mid], [low, low]],
        low,
        low,
        120.,
        false
    ));
}

#[test]
#[ignore = "swipe inside a sheet with scroll expansion disabled and with UIKit defaults"]
fn duo_sheet_scroll_expansion_follows_uikit() -> Result<()> {
    let open = |title: &str, scroll: &str| {
        json!({
            "press":title,"wait-for-clock":"settle","check-safe-frame":scroll,"sample-sheet-resize":"yes"
        })
    };
    let swipe = |fraction: &str| json!({"sheet-drag":fraction, "in-content":"yes"});
    let steps = [
        open("Open the 300 / large sheet", "sheet-detents-sheet-scroll"),
        swipe("-0.52"),
        swipe("0.68"),
        json!({"press":"Done"}),
        open(
            "Open the medium / large sheet",
            "sheet-detents-medium-scroll",
        ),
        swipe("-0.65"),
        swipe("0.37"),
    ];
    let states = duo_presentations("Content", "/safe-areas/sheet-detents", &steps)?;
    check_scroll_transitions(&states[0..=1]);
    check_scroll_transitions(&states[4..=5]);
    let y = |i: usize| states[i]["sheetScrollY"].as_f64().unwrap();
    let height = |i: usize| states[i]["sheetBounds"][3].as_f64().unwrap();
    assert!(y(1).abs() < 0.5 && y(2) > 50. && y(3).abs() < 0.5);
    assert!(height(6) > height(5) + 100. && (height(7) - height(5)).abs() < 0.5);
    for i in [1, 2, 3, 5, 6, 7] {
        let first = if i <= 3 { 1 } else { 5 };
        assert_eq!(states[i]["sheetIdentity"], states[first]["sheetIdentity"]);
        check_guide(
            i,
            &states[i]["sheetScrollFrame"],
            &states[i]["sheetContentFrame"],
        );
        if first == 1 {
            assert!((height(i) - height(1)).abs() < 0.5);
        } else {
            assert!(y(i).abs() < 0.5);
        }
    }
    for i in [1, 2, 5, 6] {
        let samples: Vec<GuideSample> =
            serde_json::from_value(states[i]["sheetFrames"].clone()).unwrap();
        let peak = states[i]["peakSheetScrollY"].as_f64().unwrap();
        assert!(
            follows_content_swipe(
                &samples,
                guide_at(&states[i]),
                guide_at(&states[i + 1]),
                peak,
                i >= 5
            ),
            "step {i}, peak offset {peak}, frames {samples:?}"
        );
    }
    Ok(())
}
