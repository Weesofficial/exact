use super::*;
use crate::presenter::{PainterChoice, Presenter};
use std::rc::Rc;

fn fixture(text: &str) -> Presenter<()> {
    let source = format!("component App\n  view\n    column width=\"100%\" padding=20 box-sizing=\"border-box\"\n{text}");
    program(&source)
}

fn program(source: &str) -> Presenter<()> {
    let plan = contract::compile(source).unwrap();
    let (presenter, error) = Presenter::boot_with_fixture_fonts(
        &plan.encode(),
        (),
        (300.0, 300.0),
        1.0,
        std::path::PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    presenter
}

#[test]
fn a_focused_inline_run_composites_its_ring_with_its_ink() {
    let draw = |opacity| {
        let mut p = fixture(&format!(
            "      text font-size=32 color=\"#000000\"\n        text \"HHHH\" tabindex=0 testId=\"run\" opacity={opacity}\n"
        ));
        let key = p.host().kernel().find_by_test_id("run")[0];
        let id = p.host().kernel().node_by_key(key).unwrap().id;
        assert!(p.set_focus(Some(id), 0.).is_none());
        p.frame().clone()
    };
    let full = draw(1.);
    for opacity in [0., 0.25, 1.] {
        let actual = draw(opacity);
        for (a, s) in actual.data().iter().zip(full.data()) {
            let expected = (255. - f32::from(255 - s) * opacity).round() as u8;
            assert!(
                a.abs_diff(expected) <= 2,
                "the focus ring takes opacity {opacity}: {a} != {expected}"
            );
        }
    }
}

#[test]
fn nested_text_paints_the_same_paragraph_that_layout_measured() {
    let mut plain = fixture("      text \"Alpha beta gamma delta. Another line wraps here.\" testId=\"paragraph\" font-size=16 line-height=1.5 color=\"#234567\"\n");
    let mut nested = fixture("      text testId=\"paragraph\" font-size=16 line-height=1.5 color=\"#234567\"\n        text \"Alpha beta \"\n        text\n          text \"gamma delta. \"\n          text \"Another line wraps here.\"\n");
    for width in [300.0, 160.0, 240.0] {
        assert!(plain.resize(width, 300.0).is_none());
        assert!(nested.resize(width, 300.0).is_none());
        let frame = |p: &Presenter<()>| {
            let kernel = p.host().kernel();
            kernel
                .node_by_key(kernel.find_by_test_id("paragraph")[0])
                .unwrap()
                .frame
        };
        assert_eq!(
            frame(&plain),
            frame(&nested),
            "kernel paragraph geometry agrees at {width}"
        );
        let expected = plain.frame();
        let actual = nested.frame();
        assert!(expected
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| *p != [255, 255, 255, 255]));
        assert!(
            actual.data() == expected.data(),
            "nested run pixels differ despite identical measured paragraph at width {width}"
        );
    }
}

#[test]
fn inline_opacity_fades_all_run_paints_and_ancestor_lines() {
    let draw = |outer, opacity, paragraph| {
        let mut p = fixture(&format!(
            "      text font-size=32 opacity={paragraph} color=\"#000000\" text-decoration-line=\"underline line-through\"\n        text opacity={outer}\n          text \"HHHH\" opacity={opacity} background-color=\"#ff0000\" text-shadow=\"0px 45px 0px #00ff00\" -webkit-text-stroke=\"1px #0000ff\"\n"
        ));
        p.frame().clone()
    };
    let solid = draw(1., 1., 1.);
    assert!(solid
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| *p != [255; 4]));
    assert!(
        draw(0., 1., 0.5)
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [255; 4]),
        "a zero-opacity inline container leaves no glyph, background, shadow, stroke or decoration"
    );
    for opacity in [0., 0.25, 1.] {
        let actual = draw(0.5, opacity, 0.5);
        for (a, s) in actual.data().iter().zip(solid.data()) {
            let expected = (255. - f32::from(255 - s) * 0.25 * opacity).round() as u8;
            assert!(
                a.abs_diff(expected) <= 2,
                "opacity {opacity}: {a} instead of {expected}"
            );
        }
    }
}

#[test]
fn glyph_clipped_backgrounds_take_only_their_opacity_groups_runs() {
    let draw = |opacity| {
        let mut p = fixture(&format!(
            "      text font-size=32 color=\"transparent\" background-color=\"red\" background-clip=\"text\"\n        text \"HHHH\"\n        text \"HHHH\" opacity={opacity}\n"
        ));
        p.frame().clone()
    };
    let solid = draw(1.);
    let hidden = draw(0.);
    let half = draw(0.5);
    let mut faded = 0;
    for ((full, zero), half) in solid
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(hidden.data().as_chunks::<4>().0)
        .zip(half.data().as_chunks::<4>().0)
    {
        if full == zero {
            assert_eq!(full, half, "the opaque sibling must paint once");
        } else {
            faded += 1;
            for (h, f) in half.iter().zip(full) {
                let expected = (255. - f32::from(255 - f) * 0.5).round() as u8;
                assert!(h.abs_diff(expected) <= 2);
            }
        }
    }
    assert!(
        faded > 20,
        "the transparent-colour run punches a faded glyph clip"
    );
}

#[test]
fn inline_background_belongs_to_its_own_opacity_group() {
    let draw = |opacity| {
        let mut p = fixture(&format!(
            "      text font-size=32 color=\"#000000\"\n        text opacity={opacity} background-color=\"red\"\n          text \"HHHH\" opacity=0.5\n          text \"HHHH\"\n"
        ));
        p.frame().clone()
    };
    let solid = draw(1.);
    for opacity in [0., 0.25, 1.] {
        let actual = draw(opacity);
        for (a, s) in actual.data().iter().zip(solid.data()) {
            let expected = (255. - f32::from(255 - s) * opacity).round() as u8;
            assert!(
                a.abs_diff(expected) <= 2,
                "opacity {opacity}: {a} instead of {expected}"
            );
        }
    }
}

#[test]
fn nested_run_opacity_samples_the_animation_clock() {
    let mut p = program(
        "keyframes fade\n  from opacity=0\n  to opacity=1\ncomponent App\n  view\n    column width=\"100%\" padding=20 box-sizing=\"border-box\"\n      text font-size=32 color=\"#000000\" opacity=0.5\n        text opacity=0.5\n          text \"HHHH\" animation=\"fade 1s linear both\"\n",
    );
    assert!(p.animation_frame(0.).is_none());
    for time in [0., 250., 1000.] {
        assert!(p.clock(time).1.is_none());
        let actual = p.frame().clone();
        let mut reference = fixture(&format!(
            "      text \"HHHH\" font-size=32 color=\"#000000\" opacity={}\n",
            0.25 * time / 1000.
        ));
        let expected = reference.frame();
        assert!(
            actual
                .data()
                .iter()
                .zip(expected.data())
                .all(|(a, b)| a.abs_diff(*b) <= 2),
            "nested inline opacity differs from the paragraph's group opacity at {time} ms"
        );
    }
}

fn scene_frame(p: &Presenter<()>, dark: bool, backend: Box<dyn Backend>) -> Frame {
    let kernel = p.host().kernel();
    let scene = Scene {
        kernel,
        roots: &kernel.roots(),
        hidden: &|_| false,
        presented: &|_| Presented::IDENTITY,
        scaled_presented: &Default::default(),
        paths: &|_| None,
        filters: &|_| None,
        clips: &|_| None,
        scroll: &BTreeMap::new(),
        page: (0.0, 0.0),
        images: &BTreeMap::new(),
        focus: None,
        selection: None,
        caret_upstream: false,
        pointer: None,
        controls: &BTreeMap::new(),
        chosen: &BTreeMap::new(),
        menu: None,
    };
    let mut painter = Painter::new(p.text().clone(), 1.0, backend);
    painter.dark = dark;
    painter.paint(&scene, (300.0, 300.0)).unwrap()
}

#[test]
fn repainting_an_unchanged_headline_reuses_its_stroke() {
    let p = fixture(concat!(
        r##"      text "Exact paints a headline" font-size=32 font-weight=800 color="#fdd835" -webkit-text-stroke="2px #000000""##,
        "\n"
    ));
    let first = scene_frame(&p, false, Box::new(crate::raster::Raster::new())).pixmap;
    let built = text_stroke::BAND_BUILDS.get();
    for _ in 0..6 {
        let frame = scene_frame(&p, false, Box::new(crate::raster::Raster::new())).pixmap;
        assert_eq!(frame.data(), first.data());
    }
    assert_eq!(text_stroke::BAND_BUILDS.get(), built);
}

const COLORS: &str = "      text testId=\"paragraph\" color=\"#00000000\" font-size=24 line-height=1.5\n        text color=\"light-dark(#ff0000,#008000)\"\n          text \"MMMM \" font-weight=700 testId=\"red\"\n        text color=\"light-dark(#0000ff,#800080)\" href=\"https://example.com/\" testId=\"link\"\n          text \"WWWW\" font-family=\"monospace\" font-style=\"italic\" font-size=18 testId=\"blue\"\n";

fn has_color(frame: &tiny_skia::Pixmap, color: [u8; 4]) -> bool {
    frame
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| **p == color)
        .count()
        > 10
}

#[test]
fn nested_run_colors_survive_inheritance_and_appearance() {
    let p = fixture(COLORS);
    for (dark, colors) in [
        (false, [[255, 0, 0, 255], [0, 0, 255, 255]]),
        (true, [[0, 128, 0, 255], [128, 0, 128, 255]]),
    ] {
        let frame = scene_frame(&p, dark, Box::new(crate::raster::Raster::new()));
        for color in colors {
            assert!(
                has_color(&frame.pixmap, color),
                "missing {color:?}, dark={dark}"
            );
        }
    }
}

#[test]
fn styled_paragraph_metrics_and_cpu_gpu_glyph_batches_agree() {
    let mut p = fixture(COLORS);
    for width in [300.0, 160.0, 240.0] {
        assert!(p.resize(width, 300.0).is_none());
        let kernel = p.host().kernel();
        let node = kernel
            .node_by_key(kernel.find_by_test_id("paragraph")[0])
            .unwrap();
        let canonical = node.text_runs();
        let mut spec = text_spec(&node.computed_style(StyleMask::INHERITED), "");
        spec.runs = canonical
            .iter()
            .map(|r| Run::from_style(&r.text, r.style))
            .collect();
        assert_eq!(spec.runs[0].weight, 700);
        assert!(spec.runs[1].italic);
        assert_eq!(spec.runs[1].size, 18.0);
        let mut light = Vec::new();
        let mut dark = Vec::new();
        text_palette(kernel, &node, false, None, &mut light);
        text_palette(kernel, &node, true, None, &mut dark);
        assert_eq!(light.len(), canonical.len());
        assert_eq!(dark.len(), canonical.len());
        let leaf = kernel.node(light[1].source).unwrap();
        assert_eq!(leaf.props.str(PropId::TestId), Some("blue"));
        let link = kernel.node(leaf.parent.unwrap()).unwrap();
        assert_eq!(link.props.str(PropId::Href), Some("https://example.com/"));
        let mut engine = p.text().borrow_mut();
        let paragraph = engine.paragraph(&spec, Some(node.frame.width));
        let metrics = engine.measure(&spec, exact_kernel::AxisOffer::Definite(node.frame.width));
        assert_eq!(paragraph.height, metrics.height);
        assert_eq!(Some(paragraph.first_baseline), metrics.first_baseline);
        assert_eq!(paragraph.height, node.frame.height);
        for palette in [&light, &dark] {
            let cpu: Vec<_> = paragraph
                .glyphs_with_runs()
                .map(|(g, baseline, run)| {
                    (
                        g.glyph_id,
                        g.x,
                        baseline + g.y,
                        run,
                        palette[run],
                        paragraph.lines().faces[g.face as usize].skew,
                    )
                })
                .collect();
            let gpu: Vec<_> = engine
                .glyph_runs(&paragraph, palette)
                .iter()
                .flat_map(|run| {
                    run.glyphs.iter().map(|(id, x, y)| {
                        (*id, *x, *y, run.run_index, run.paint, run.synthetic_italic)
                    })
                })
                .collect();
            assert!(!cpu.is_empty());
            assert_eq!(cpu, gpu, "common colored glyph stream at width {width}");
        }
        assert!(
            Rc::ptr_eq(&paragraph, &engine.paragraph(&spec, Some(node.frame.width))),
            "appearance/source metadata must not split the shaping cache"
        );
    }
}

#[test]
fn own_text_suppresses_inline_descendants_in_measurement_and_paint() {
    let mut plain = fixture("      text \"Owner\" font-size=24 color=\"#ff0000\"\n");
    let mut nested = fixture("      text \"Owner\" font-size=24 color=\"#ff0000\"\n        text \"Must not paint\" color=\"#0000ff\"\n");
    assert_eq!(plain.frame().data(), nested.frame().data());
}

#[test]
fn identical_fonts_keep_distinct_run_colors_and_source_nodes() {
    let style = StyleProps::default().with_rows(|rows| {
        rows.font_size = 24.0;
    });
    let mut spec = text_spec(&style, "MMMM ");
    spec.runs.push(Run::from_style(
        "WWWW",
        exact_kernel::TextStyle::from_style(&style),
    ));
    let palette = [
        RunPaint {
            color: [255, 0, 0, 255],
            source: 1,
        },
        RunPaint {
            color: [0, 0, 255, 255],
            source: 2,
        },
    ];
    let mut engine = crate::text::fixtures::engine();
    let paragraph = engine.paragraph(&spec, Some(260.0));
    let batches = engine.glyph_runs(&paragraph, &palette);
    assert_eq!(
        batches.len(),
        2,
        "same font must not merge distinct ink/source runs"
    );
    for (index, batch) in batches.iter().enumerate() {
        assert_eq!(batch.run_index, index);
        assert_eq!(batch.paint, palette[index]);
    }
    let mut raster = crate::raster::Raster::new();
    raster.begin(300.0, 80.0, 1.0);
    raster.text(
        &mut engine,
        &paragraph,
        &palette,
        (20.0, 20.0),
        Transform::identity(),
    );
    let pixels = raster.finish().unwrap();
    assert!(palette.iter().all(|ink| has_color(&pixels, ink.color)));
}

#[test]
fn styled_paragraph_pixels_on_real_gpu_when_available() {
    let gpu = match crate::gpu::Gpu::new() {
        Ok(gpu) => gpu,
        Err(error) => {
            // A missing GPU fails under EXACT_REQUIRED=1, which the async lane sets (scripts/coverage.mjs).
            assert_ne!(
                std::env::var("EXACT_REQUIRED").as_deref(),
                Ok("1"),
                "missing gpu: {error}"
            );
            eprintln!("GPU paragraph pixels NOT checked: {error}; common batch test still runs");
            return;
        }
    };
    eprintln!("GPU paragraph pixels: {} / {}", gpu.adapter, gpu.api);
    let p = fixture(COLORS);
    let mut painter = Painter::new(p.text().clone(), 1.0, Box::new(gpu));
    let kernel = p.host().kernel();
    let scene = Scene {
        kernel,
        roots: &kernel.roots(),
        hidden: &|_| false,
        presented: &|_| Presented::IDENTITY,
        scaled_presented: &Default::default(),
        paths: &|_| None,
        filters: &|_| None,
        clips: &|_| None,
        scroll: &BTreeMap::new(),
        page: (0.0, 0.0),
        images: &BTreeMap::new(),
        focus: None,
        selection: None,
        caret_upstream: false,
        pointer: None,
        controls: &BTreeMap::new(),
        chosen: &BTreeMap::new(),
        menu: None,
    };
    for (dark, colors) in [
        (false, [[255, 0, 0, 255], [0, 0, 255, 255]]),
        (true, [[0, 128, 0, 255], [128, 0, 128, 255]]),
    ] {
        painter.dark = dark;
        let frame = painter.paint(&scene, (300.0, 300.0)).unwrap();
        let cpu = scene_frame(&p, dark, Box::new(crate::raster::Raster::new()));
        for color in colors {
            assert!(
                has_color(&frame.pixmap, color),
                "GPU missing {color:?}, dark={dark}"
            );
            let bounds = |pixmap: &Pixmap| {
                let mut bounds = [u32::MAX, u32::MAX, 0, 0];
                for (i, pixel) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
                    if *pixel == color {
                        let (x, y) = (i as u32 % pixmap.width(), i as u32 / pixmap.width());
                        bounds = [
                            bounds[0].min(x),
                            bounds[1].min(y),
                            bounds[2].max(x),
                            bounds[3].max(y),
                        ];
                    }
                }
                bounds
            };
            for (cpu, gpu) in bounds(&cpu.pixmap).into_iter().zip(bounds(&frame.pixmap)) {
                assert!(
                    cpu.abs_diff(gpu) <= 2,
                    "CPU/GPU colored ink bounds differ: {cpu}, {gpu}"
                );
            }
        }
    }
}

#[test]
fn css_strike_through_changes_pixels_without_changing_layout() {
    let mut plain = fixture("      text \"MMMM WWWW\" testId=\"line\" font-size=24\n");
    let mut strike = fixture(
        "      text \"MMMM WWWW\" testId=\"line\" font-size=24 text-decoration=\"line-through\"\n",
    );
    let frame = |p: &Presenter<()>| {
        p.host()
            .kernel()
            .node_by_key(p.host().kernel().find_by_test_id("line")[0])
            .unwrap()
            .frame
    };
    assert_eq!(frame(&plain), frame(&strike));
    let before = plain.frame();
    let after = strike.frame();
    assert_ne!(
        before.data(),
        after.data(),
        "the decoration must actually paint"
    );
}

#[test]
fn a_box_draws_its_lines_through_nested_text_in_its_own_colour() {
    // CSS Text Decoration 3 §2.1: the paragraph's lines cross its blue child
    // in the paragraph's red; the paragraph has no text of its own.
    let mut p = fixture(
        "      text text-decoration=\"underline line-through\" color=\"#ff0000\" font-size=24\n        text \"MMMM\" color=\"#0000ff\"\n",
    );
    let frame = p.frame();
    let (mut red, mut blue) = (0, 0);
    for px in frame.data().as_chunks::<4>().0 {
        match (px[0], px[1], px[2], px[3]) {
            (200.., ..160, ..160, 200..) => red += 1,
            (..160, ..160, 200.., 200..) => blue += 1,
            _ => {}
        }
    }
    assert!(blue > 0, "the child's glyphs keep their colour");
    // Two lines across four glyphs at 24 px; in the child's colour, none.
    assert!(
        red >= 100,
        "the lines are the paragraph's colour: {red} red pixels, {blue} blue"
    );
}

#[test]
fn the_nearest_box_line_shows_and_hidden_text_draws_none() {
    // As Chrome: the green box's line-through shows over the red
    // paragraph's on the blue text, and the hidden text has no line.
    let mut p = fixture(
        "      text text-decoration=\"line-through\" color=\"#ff0000\" font-size=24\n        text text-decoration=\"line-through\" color=\"#00ff00\"\n          text \"MMMM\" color=\"#0000ff\"\n        text \"WWWW\" visibility=\"hidden\"\n",
    );
    let frame = p.frame();
    let (mut red, mut green) = (0, 0);
    for px in frame.data().as_chunks::<4>().0 {
        match (px[0], px[1], px[2], px[3]) {
            (200.., ..160, ..160, 200..) => red += 1,
            (..160, 200.., ..160, 200..) => green += 1,
            _ => {}
        }
    }
    assert_eq!(red, 0, "no line of the paragraph's shows");
    assert!(
        green >= 40,
        "the nearer box's line shows: {green} green pixels"
    );
}

fn decoration_frame(text: &str) -> std::sync::Arc<Pixmap> {
    fixture(text).frame().clone()
}

#[test]
fn a_strike_paints_over_the_glyphs_it_crosses() {
    let draw = |color| {
        decoration_frame(&format!(
            "      text color=\"#ff0000\" font-size=40 text-decoration-line=\"line-through\"\n        text \"HHHHHH\" color=\"{color}\"\n"
        ))
    };
    let line = draw("transparent");
    let text = draw("#000000");
    let red = [255, 0, 0, 255];
    let mut covered = 0;
    let mut cut = 0;
    for (expected, actual) in line
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(text.data().as_chunks::<4>().0)
    {
        if *expected == red {
            covered += 1;
            cut += usize::from(*actual != red);
        }
    }
    assert!(covered > 100, "the reference strike must paint");
    assert_eq!(cut, 0, "glyphs must not cut the red strike");
}

#[test]
fn an_underline_covers_the_text_shadow_and_casts_its_own() {
    let line = decoration_frame(
        "      text color=\"#000000\" font-size=40 text-decoration-line=\"underline\"\n        text \"HHHHHH\" color=\"transparent\"\n",
    );
    let text = decoration_frame(
        "      text \"HHHHHH\" color=\"#000000\" font-size=40 text-decoration-line=\"underline\" text-shadow=\"0px 6px 0px #ff0000\"\n",
    );
    let black = [0, 0, 0, 255];
    let red = [255, 0, 0, 255];
    let mut covered = 0;
    let mut cut = 0;
    let mut missing = 0;
    for (i, expected) in line.data().as_chunks::<4>().0.iter().enumerate() {
        if *expected == black {
            covered += 1;
            cut += usize::from(text.data()[i * 4..i * 4 + 4] != black);
            let shadow = (i + 6 * text.width() as usize) * 4;
            missing += usize::from(text.data()[shadow..shadow + 4] != red);
        }
    }
    assert!(covered > 100, "the reference underline must paint");
    assert_eq!(
        (cut, missing),
        (0, 0),
        "the line is whole and casts a red copy"
    );
}

#[test]
fn decorations_and_glyphs_cast_one_translucent_shadow_beyond_the_line_box() {
    for height in ["", "line-height=0.5"] {
        let draw = |color, shadow| {
            decoration_frame(&format!(
                "      text color=\"#000000\" font-size=40 {height} text-decoration-line=\"underline line-through\" text-shadow=\"{shadow}\"\n        text \"HHHHHH\" color=\"{color}\"\n"
            ))
        };
        let line = draw("transparent", "none");
        let text = draw("#000000", "0px 70px 0px #ff000080");
        let mut covered = 0;
        for (i, expected) in line.data().as_chunks::<4>().0.iter().enumerate() {
            if *expected == [0, 0, 0, 255] {
                covered += 1;
                let shadow = (i + 70 * text.width() as usize) * 4;
                assert_eq!(
                    &text.data()[shadow..shadow + 4],
                    [255, 127, 127, 255],
                    "the composited lines and glyphs cast one shadow: {height}, pixel {i}"
                );
            }
        }
        assert!(covered > 100, "the reference lines must paint");
    }
}

#[test]
fn a_runs_shadow_does_not_shadow_an_ancestors_decoration() {
    let line = decoration_frame(
        "      text color=\"#000000\" font-size=40 text-decoration-line=\"underline\"\n        text \"HHHHHH\" color=\"transparent\"\n",
    );
    let text = decoration_frame(concat!(
        "      text color=\"#000000\" font-size=40 text-decoration-line=\"underline\"\n",
        "        text \"HH\" text-shadow=\"0px 60px 0px #ff0000\"\n",
        "        text \"HH\" text-shadow=\"none\"\n",
        "        text \"HH\" text-shadow=\"0px 70px 0px #0000ff\"\n",
    ));
    assert!(
        has_color(&text, [255, 0, 0, 255]),
        "the first run casts a red glyph shadow"
    );
    assert!(
        has_color(&text, [0, 0, 255, 255]),
        "the last run casts a blue glyph shadow"
    );
    let points: Vec<_> = line
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(i, p)| (*p == [0, 0, 0, 255]).then_some(i))
        .collect();
    assert!(points.len() > 100, "the reference underline must paint");
    let width = text.width() as usize;
    let left = points.iter().map(|i| i % width).min().unwrap();
    let right = points.iter().map(|i| i % width).max().unwrap();
    let third = (right - left + 1) as f32 / 3.0;
    for i in points {
        let x = (i % width - left) as f32;
        // Keep the probes inside each two-letter run, clear of raster edges.
        let run = (x / third) as usize;
        let within = x % third;
        if within < 3.0 || within > third - 3.0 {
            continue;
        }
        let dy = match run {
            0 => 60,
            _ => 70,
        };
        let shadow = (i + dy * width) * 4;
        assert_eq!(
            &text.data()[shadow..shadow + 4],
            [255; 4],
            "run {run}, offset {dy}"
        );
    }
}

#[test]
fn a_decoration_keeps_its_declaring_boxs_shadow_when_a_child_disables_it() {
    let draw = |shadow| {
        decoration_frame(&format!(
            "      text color=\"#000000\" font-size=40 text-decoration-line=\"underline\" text-shadow=\"{shadow}\"\n        text \"HHHHHH\" color=\"transparent\" text-shadow=\"none\"\n"
        ))
    };
    let line = draw("none");
    let text = draw("0px 6px 0px #ff0000");
    let mut covered = 0;
    for (i, expected) in line.data().as_chunks::<4>().0.iter().enumerate() {
        if *expected == [0, 0, 0, 255] {
            covered += 1;
            assert_eq!(&text.data()[i * 4..i * 4 + 4], expected);
            let shadow = (i + 6 * text.width() as usize) * 4;
            assert_eq!(&text.data()[shadow..shadow + 4], [255, 0, 0, 255]);
        }
    }
    assert!(covered > 100, "the reference underline must paint");
    let red = text
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| **p == [255, 0, 0, 255])
        .count();
    assert_eq!(red, covered, "only the underline casts a shadow");
}

#[test]
fn a_nearer_decoration_does_not_remove_an_ancestors_shadow() {
    for line in ["underline", "line-through"] {
        let reference = decoration_frame(&format!(
            "      text color=\"#000000\" font-size=40 text-decoration-line=\"{line}\"\n        text \"HHHH\" color=\"transparent\"\n"
        ));
        let text = decoration_frame(&format!(
            "      text color=\"#000000\" font-size=40 text-decoration-line=\"{line}\" text-shadow=\"0px 60px 0px #ff0000\"\n        text \"HHHH\" text-decoration-line=\"{line}\" text-shadow=\"none\"\n"
        ));
        let mut covered = 0;
        for (i, expected) in reference.data().as_chunks::<4>().0.iter().enumerate() {
            if *expected == [0, 0, 0, 255] {
                covered += 1;
                let shadow = (i + 60 * text.width() as usize) * 4;
                assert_eq!(
                    &text.data()[shadow..shadow + 4],
                    [255, 0, 0, 255],
                    "the ancestor's {line} keeps its shadow beneath the child's line"
                );
            }
        }
        assert!(covered > 100, "the reference {line} must paint");
    }
}

#[test]
fn nested_decoration_shadows_paint_in_declaring_box_order() {
    for (ancestor, child, offset) in [
        ("line-through", "underline", "45.5px"),
        ("underline", "line-through", "74.5px"),
    ] {
        let draw = |ancestor_shadow, child_shadow| {
            decoration_frame(&format!(
                "      text color=\"transparent\" font-size=40 text-decoration-line=\"{ancestor}\" text-shadow=\"{ancestor_shadow}\"\n        text text-decoration-line=\"{child}\" text-shadow=\"{child_shadow}\"\n          text \"HHHH\" text-shadow=\"none\"\n"
            ))
        };
        let red = "0px 60px 0px #ff0000";
        let green = format!("0px {offset} 0px #00ff00");
        let earlier = draw(red, "none");
        let later = draw("none", &green);
        let combined = draw(red, &green);
        let mut overlap = 0;
        for ((earlier, later), actual) in earlier
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(later.data().as_chunks::<4>().0)
            .zip(combined.data().as_chunks::<4>().0)
        {
            if *earlier == [255, 0, 0, 255] && *later == [0, 255, 0, 255] {
                overlap += 1;
                assert_eq!(actual, later, "the child's {child} shadow paints last");
            }
        }
        assert!(overlap > 100, "the {ancestor} and {child} shadows overlap");
    }
}

#[test]
fn a_leaf_restoring_an_ancestors_shadow_keeps_decoration_shadow_order() {
    let line = decoration_frame(
        "      text color=\"#000000\" font-size=40 text-decoration-line=\"underline\"\n        text \"HHHH\" color=\"transparent\"\n",
    );
    let text = decoration_frame(concat!(
        "      text color=\"transparent\" font-size=40 text-decoration-line=\"underline\" text-shadow=\"0px 60px 0px #ff0000\"\n",
        "        text text-decoration-line=\"underline\" text-shadow=\"0px 60px 0px #00ff00\"\n",
        "          text \"HHHH\" text-shadow=\"0px 60px 0px #ff0000\"\n",
    ));
    let mut covered = 0;
    for (i, expected) in line.data().as_chunks::<4>().0.iter().enumerate() {
        if *expected == [0, 0, 0, 255] {
            covered += 1;
            let shadow = (i + 60 * text.width() as usize) * 4;
            assert_eq!(
                &text.data()[shadow..shadow + 4],
                [0, 255, 0, 255],
                "the child's underline shadow covers the ancestor's"
            );
        }
    }
    assert!(covered > 100, "the reference underline must paint");
}

#[test]
fn a_partial_shadow_override_does_not_split_a_blurred_decoration() {
    // Spaces keep glyph shadows away from the join, where they could hide a seam.
    let draw = |first_shadow| {
        decoration_frame(&format!(
            "      text color=\"transparent\" font-size=40 white-space=\"pre\" text-decoration-line=\"underline\" text-shadow=\"0px 60px 8px #ff0000\"\n        text \"HHH   \" text-shadow=\"{first_shadow}\"\n        text \"HHH\" text-shadow=\"none\"\n"
        ))
    };
    let line = draw("none");
    let text = draw("0px 60px 8px #ff0000");
    let mut covered = 0;
    for (i, (expected, actual)) in line
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(text.data().as_chunks::<4>().0)
        .enumerate()
    {
        if expected[1] < 250 {
            covered += 1;
            assert!(
                actual[1] <= expected[1] + 1,
                "adding glyph coverage must not lighten the continuous shadow at pixel {i}: {expected:?} -> {actual:?}"
            );
        }
    }
    assert!(
        covered > 100,
        "the reference underline casts a blurred shadow"
    );
}

#[test]
fn a_strike_paints_over_a_later_runs_overlapping_shadow() {
    let draw = |color, shadow| {
        decoration_frame(&format!(
            "      text color=\"#ff0000\" font-size=40 text-decoration-line=\"line-through\"\n        text \"HHHH\" color=\"{color}\" text-shadow=\"none\"\n        text \"HHHH\" color=\"{color}\" text-shadow=\"{shadow}\"\n"
        ))
    };
    let line = draw("transparent", "none");
    let text = draw("#000000", "-24px 0px 0px #00ff00");
    assert!(
        has_color(&text, [0, 255, 0, 255]),
        "the later run casts a shadow"
    );
    let mut covered = 0;
    let mut cut = 0;
    for (expected, actual) in line
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(text.data().as_chunks::<4>().0)
    {
        if *expected == [255, 0, 0, 255] {
            covered += 1;
            cut += usize::from(actual != expected);
        }
    }
    assert!(covered > 100, "the reference strike must paint");
    assert_eq!(
        cut, 0,
        "a later run's shadow must not cut the ancestor's strike"
    );
}

#[test]
fn hidden_markdown_casts_no_decoration_shadow() {
    for text in ["~~HHHH~~", "[HHHH](https://example.com)"] {
        let draw = |visibility| {
            decoration_frame(&format!(
                "      text \"{text}\" markup=\"markdown\" visibility=\"{visibility}\" font-size=40 text-shadow=\"0px 6px 0px #ff0000\"\n"
            ))
        };
        assert!(has_color(&draw("visible"), [255, 0, 0, 255]));
        assert!(
            draw("hidden")
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [255; 4]),
            "hidden Markdown paints neither glyphs nor decoration shadows: {text}"
        );
    }
}

/// Two struck spans of one Markdown text are two boxes: the later span's
/// shadow, its strike's included, paints over the earlier span's glyphs
/// (CSS Text Decoration 3 §4).
#[test]
fn a_later_markdown_spans_shadow_paints_over_an_earlier_spans_glyphs() {
    let draw = |text, color, shadow| {
        decoration_frame(&format!(
            "      text \"{text}\" markup=\"markdown\" color=\"{color}\" font-size=40 text-shadow=\"{shadow}\"\n"
        ))
    };
    let text = "~~HH~~ ~~........~~";
    // The reference is the earlier span alone: the later span's shadow can
    // also fall on the later span's own strike, which paints over it.
    let glyphs = draw("~~HH~~", "#000000", "none");
    let shadows = draw(text, "transparent", "-100px 0px 0px #00ff00");
    let both = draw(text, "#000000", "-100px 0px 0px #00ff00");
    let mut overlap = 0;
    for ((glyph, shadow), actual) in glyphs
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(shadows.data().as_chunks::<4>().0)
        .zip(both.data().as_chunks::<4>().0)
    {
        if *glyph == [0, 0, 0, 255] && *shadow == [0, 255, 0, 255] {
            overlap += 1;
            assert_eq!(actual, shadow, "the later span's shadow paints last");
        }
    }
    assert!(
        overlap > 20,
        "the second span's shadow falls on the first's glyphs"
    );
}

#[test]
fn an_inherited_currentcolor_shadow_uses_the_childs_color() {
    let draw = |shadow| {
        decoration_frame(&format!(
            "      text color=\"#ff0000\" font-size=40 text-shadow=\"{shadow}\"\n        text \"HHHH\" color=\"#000000\"\n"
        ))
    };
    let inherited = draw("0px 60px 0px");
    let explicit = draw("0px 60px 0px #000000");
    assert_eq!(inherited.data(), explicit.data());
    assert!(has_color(&inherited, [0, 0, 0, 255]));
    assert_ne!(inherited.data(), draw("none").data());
}

#[test]
fn a_later_siblings_shadow_paints_over_an_earlier_siblings_strike() {
    for nested in [false, true] {
        let draw = |line, color, shadow| {
            let first = if nested {
                format!(
                    "        text color=\"#ff0000\" text-decoration-line=\"{line}\"\n          text \"HH\" color=\"transparent\"\n          text \"HH\" color=\"transparent\"\n"
                )
            } else {
                format!("        text \"HHHH\" color=\"#ff0000\" text-decoration-line=\"{line}\"\n")
            };
            decoration_frame(&format!(
                "      text font-size=40\n{first}        text \"HHHH\" color=\"{color}\" text-shadow=\"{shadow}\"\n"
            ))
        };
        let line = draw("line-through", "transparent", "none");
        let shadow = draw("none", "#000000", "-24px 0px 0px #00ff00");
        let combined = draw("line-through", "#000000", "-24px 0px 0px #00ff00");
        let mut overlap = 0;
        for ((line, shadow), actual) in line
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(shadow.data().as_chunks::<4>().0)
            .zip(combined.data().as_chunks::<4>().0)
        {
            if *line == [255, 0, 0, 255] && *shadow == [0, 255, 0, 255] {
                overlap += 1;
                assert_eq!(actual, shadow, "the later sibling covers the strike");
            }
        }
        assert!(overlap > 0, "the shadow must cross the strike: {nested}");
    }
}

#[test]
fn a_later_siblings_decoration_shadow_follows_earlier_content() {
    for first_line in ["none", "line-through"] {
        for (line, offset) in [("line-through", "0px"), ("underline", "-14px")] {
            let draw = |first_color, first_line, shadow| {
                decoration_frame(&format!(
                    "      text font-size=40\n        text \"HHHH\" color=\"{first_color}\" text-decoration-line=\"{first_line}\"\n        text color=\"#000000\" text-decoration-line=\"{line}\" text-shadow=\"{shadow}\"\n          text \"HH\" text-shadow=\"none\"\n          text \"HH\" text-shadow=\"none\"\n"
                ))
            };
            let shadow = format!("-24px {offset} 0px #00ff00");
            let earlier = draw("#ff0000", first_line, "none");
            let later = draw("transparent", "none", &shadow);
            let combined = draw("#ff0000", first_line, &shadow);
            let mut overlap = 0;
            for ((earlier, later), actual) in earlier
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .zip(later.data().as_chunks::<4>().0)
                .zip(combined.data().as_chunks::<4>().0)
            {
                if *earlier == [255, 0, 0, 255] && *later == [0, 255, 0, 255] {
                    overlap += 1;
                    assert_eq!(
                        actual, later,
                        "the later {line} shadow must cover the earlier sibling's {first_line}"
                    );
                }
            }
            assert!(overlap > 0, "the {line} shadow must cross earlier content");
        }
    }
}

/// Where `earlier` is red and `later` green, `combined` must be green: the
/// later paint covers the earlier. Returns how many pixels were compared.
fn later_covers(earlier: &Pixmap, later: &Pixmap, combined: &Pixmap, what: &str) -> usize {
    let mut overlap = 0;
    for ((earlier, later), actual) in earlier
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(later.data().as_chunks::<4>().0)
        .zip(combined.data().as_chunks::<4>().0)
    {
        if *earlier == [255, 0, 0, 255] && *later == [0, 255, 0, 255] {
            overlap += 1;
            assert_eq!(actual, later, "{what}");
        }
    }
    overlap
}

#[test]
fn a_later_runs_shared_shadow_paints_over_an_earlier_siblings_line() {
    for nested in [false, true] {
        for line in ["underline", "line-through"] {
            // The two runs inherit one shadow, so only the line's box ends between them.
            let draw = |line: &str, color: &str, shared: &str, own: &str| {
                let first = if nested {
                    format!(
                        "        text color=\"#ff0000\" text-decoration-line=\"{line}\"\n          text \"HH\" color=\"{color}\"\n          text \"HH\" color=\"{color}\"\n"
                    )
                } else {
                    format!(
                        "        text \"HHHH\" color=\"{color}\" text-decoration-line=\"{line}\"\n"
                    )
                };
                decoration_frame(&format!(
                    "      text font-size=40 text-shadow=\"{shared}\"\n{first}        text \"HHHH\" color=\"#000000\"{own}\n"
                ))
            };
            let green = "-24px 6px 0px #00ff00";
            let earlier = draw(line, "#ff0000", "none", "");
            let later = draw(
                "none",
                "transparent",
                "none",
                &format!(" text-shadow=\"{green}\""),
            );
            let combined = draw(line, "#ff0000", green, "");
            let overlap = later_covers(
                &earlier,
                &later,
                &combined,
                &format!("the later run's shadow covers the earlier {line}: {nested}"),
            );
            assert!(overlap > 0, "the shadow must cross the {line}: {nested}");
        }
    }
}

#[test]
fn a_later_runs_glyph_shadow_is_not_painted_with_an_ancestors_decoration_shadow() {
    let draw = |first_color, shadow| {
        decoration_frame(&format!(
            "      text font-size=40 text-decoration-line=\"underline\" text-shadow=\"{shadow}\"\n        text \"HHHH\" color=\"{first_color}\" text-shadow=\"none\"\n        text \"HHHH\" color=\"#000000\"\n"
        ))
    };
    let green = "-24px 0px 0px #00ff00";
    let earlier = draw("#ff0000", "none");
    let later = draw("transparent", green);
    let combined = draw("#ff0000", green);
    let overlap = later_covers(
        &earlier,
        &later,
        &combined,
        "the later run's glyph shadow covers the earlier run's glyphs",
    );
    assert!(overlap > 0, "the shadow must cross the earlier glyphs");
}

#[test]
fn html_maxlength_is_enforced_by_linux_typing() {
    let plan = contract::compile("component App\n  state draft = \"\"\n  action edit(value: string)\n    draft = value\n  view\n    input value=draft input=edit maxlength=3 testId=\"limited\"\n").unwrap();
    let (mut p, error) = Presenter::boot_with_fixture_fonts(
        &plan.encode(),
        (),
        (300.0, 300.0),
        1.0,
        std::path::PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none());
    let key = p.host().kernel().find_by_test_id("limited")[0];
    let id = p.host().kernel().node_by_key(key).unwrap().id;
    p.type_text(id, "a😀b").unwrap();
    assert_eq!(
        p.host().kernel().node(id).unwrap().props.str(PropId::Value),
        Some("a😀")
    );
}

#[test]
fn paint_ranks_survive_repaints_and_scroll_until_a_kernel_commit() {
    let mut p = fixture("      box height=900 testId=\"row\"\n");
    p.frame();
    let passes = p.brush.rank_passes;
    let epoch = p.host().kernel().epoch();
    p.frame();
    p.wheel_at(40., 40., 0., 80.);
    p.frame();
    assert_eq!(p.host().kernel().epoch(), epoch);
    assert_eq!(
        p.brush.rank_passes, passes,
        "repaint and scroll reuse the ranks"
    );
    let id = p.host().kernel().find_by_test_id("row")[0];
    let id = p.host().kernel().node_by_key(id).unwrap().id;
    let mut style = exact_kernel::StyleProps::default().with_rows(|rows| {
        rows.opacity = 0.5;
    });
    style.mask.set(exact_kernel::StyleId::Opacity);
    p.host
        .runner_mut()
        .kernel_mut()
        .apply(
            0,
            epoch + 1,
            &[exact_kernel::Op::SetStyle {
                id,
                patch: Box::new(style),
            }],
        )
        .unwrap();
    p.frame();
    assert_eq!(
        p.brush.rank_passes,
        passes + 1,
        "a style commit recomputes ranks"
    );
    assert_eq!(p.brush.ranks[&id], 1);
    let plan = contract::compile("component App\n  view\n    box width=100 height=100\n").unwrap();
    p.reload(&plan.encode(), ()).unwrap();
    p.frame();
    assert_eq!(
        p.brush.rank_passes,
        passes + 2,
        "replacement kernels invalidate ranks"
    );
}

#[test]
fn inline_border_radius_cuts_the_background_corners() {
    let draw = |radius| {
        let mut p = fixture(&format!(
            "      text font-size=24 color=\"transparent\"\n        text \"rounded inline\" background-color=\"#ff0000\" border-radius={radius}\n"
        ));
        *p.text().borrow_mut() = TextEngine::from_font_files(
            &[std::path::Path::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fonts/Inter-Regular.ttf"
            ))],
            "Inter",
        );
        p.frame().clone()
    };
    let square = draw(0);
    let rounded = draw(8);
    let first = square
        .pixels()
        .iter()
        .position(|p| p.red() == 255 && p.green() == 0 && p.alpha() == 255)
        .expect("the inline background paints red");
    assert!(
        rounded.pixels()[first].green() > 200,
        "border-radius must expose the page at the background's corner"
    );
    assert!(has_color(&rounded, [255, 0, 0, 255]));
}

/// A box inside another with a background paints its own over it, each
/// keeping its corners (CSS 2 Appendix E), as Chrome paints them.
#[test]
fn nested_inline_backgrounds_each_keep_their_own_box() {
    let p = fixture(
        "      text testId=\"paragraph\"\n        text background-color=\"#ff0000\" border-radius=6 testId=\"outer\"\n          text \"before\"\n          text\n            text \"inner\" background-color=\"#0000ff\" border-radius=9\n          text \"after\"\n        text background-color=\"#00ff00\" border-radius=3\n          text \"independent\" background-color=\"transparent\"\n",
    );
    let kernel = p.host().kernel();
    let node = kernel
        .node_by_key(kernel.find_by_test_id("paragraph")[0])
        .unwrap();
    let backgrounds = text_backgrounds(kernel, &node, false, None);
    assert_eq!(backgrounds.len(), 4);
    let values: Vec<_> = backgrounds.into_iter().map(Option::unwrap).collect();
    assert_eq!(values[0].id, values[2].id);
    assert_ne!(values[0].id, values[1].id);
    assert_eq!(values[0].color, [255, 0, 0, 255]);
    assert_eq!(values[1].color, [0, 0, 255, 255]);
    assert_eq!(values[0].radii, [const { Dimension::Points(6.0) }; 4]);
    assert_eq!(values[1].radii, [const { Dimension::Points(9.0) }; 4]);
    assert_eq!(
        values[1].outer.iter().map(|o| o.id).collect::<Vec<_>>(),
        [values[0].id],
        "the outer box paints under the inner"
    );
    assert!(values[0].outer.is_empty());
    assert_eq!(
        values[3].radii,
        [const { Dimension::Points(3.0) }; 4],
        "a transparent descendant keeps its ancestor's rounding"
    );
    for inner in [
        "text background-color=\"#0000ff\"",
        "text \"\" background-color=\"#0000ff\"",
    ] {
        let p = fixture(&format!(
            "      text testId=\"paragraph\"\n        text background-color=\"#ff0000\" border-radius=6\n          text \"hello\"\n          {inner}\n"
        ));
        let kernel = p.host().kernel();
        let node = kernel
            .node_by_key(kernel.find_by_test_id("paragraph")[0])
            .unwrap();
        let backgrounds = text_backgrounds(kernel, &node, false, None);
        assert_eq!(
            backgrounds[0].as_ref().unwrap().radii,
            [const { Dimension::Points(6.0) }; 4],
            "{inner}"
        );
    }
}

/// A run's background reaches over its padding and border, not its margin
/// (CSS 2 §14.2), from the kernel's `inline_background_reach`.
#[test]
fn an_inline_background_reaches_over_its_padding_and_not_its_margin() {
    let p = fixture(
        "      text testId=\"paragraph\"\n        text \"a \"\n        text \"code\" background-color=\"#dddddd\" padding-left=4 padding-right=4 margin-right=3\n        text \" b\"\n",
    );
    let kernel = p.host().kernel();
    let node = kernel
        .node_by_key(kernel.find_by_test_id("paragraph")[0])
        .unwrap();
    let backgrounds = text_backgrounds(kernel, &node, false, None);
    let code = backgrounds[1].as_ref().expect("its background");
    assert_eq!(
        code.reach,
        exact_kernel::InlineEdges {
            start: 4.0,
            end: 4.0
        }
    );
}

/// A `display: none` run makes no run, so the one after it keeps its own
/// colour and background.
#[test]
fn a_hidden_run_takes_no_colour_or_background_from_the_next() {
    let p = fixture(
        "      text testId=\"paragraph\"\n        text \"ab\"\n        text \"cd\" display=\"none\" background-color=\"#ff0000\"\n        text \"ef\" color=\"#0000ff\" background-color=\"#00ff00\"\n",
    );
    let kernel = p.host().kernel();
    let node = kernel.node_by_key(kernel.find_by_test_id("paragraph")[0]);
    let node = node.unwrap();
    let mut palette = Vec::new();
    text_palette(kernel, &node, false, None, &mut palette);
    let colors: Vec<_> = palette.iter().skip(1).map(|run| run.color).collect();
    assert_eq!(colors, [[0, 0, 255, 255]]);
    let backgrounds = text_backgrounds(kernel, &node, false, None);
    let fills: Vec<_> = backgrounds
        .iter()
        .map(|b| b.as_ref().map(|b| b.color))
        .collect();
    assert_eq!(fills, [None, Some([0, 255, 0, 255])]);
}

#[test]
fn a_clipping_text_keeps_its_own_glyphs_inside_its_padding_box() {
    // CSS Overflow 3 §3: `overflow: hidden` clips the box's own inline
    // content, not only its descendant boxes. The text box is x 20..70.
    let mut p = fixture("      text \"MMMMMMMMMMMMMMMM\" width=50 height=30 white-space=\"nowrap\" overflow=\"hidden\" font-size=20 color=\"#000000\"\n");
    let frame = p.frame();
    let ink = |columns: std::ops::Range<usize>| {
        let pixels = frame.data().as_chunks::<4>().0.iter().enumerate();
        pixels
            .filter(|(i, px)| columns.contains(&(i % 300)) && px[0] < 128)
            .count()
    };
    assert!(ink(20..70) > 0, "the text paints inside its box");
    assert_eq!(ink(70..300), 0, "no glyph past the box's right edge");
}

/// Where a box's room is drawn: its sides are its paragraph's start and end,
/// so in a left-to-right paragraph an `rtl` box's `padding-right` is the gap
/// after its text, as in Chrome, not one before it.
#[test]
fn a_boxs_padding_is_on_its_side_in_its_paragraph() {
    let xs = |box_style: &str| {
        let p = fixture(&format!(
            "      text testId=\"paragraph\" font-size=16\n        text \"12\"{box_style}\n        text \"The\"\n"
        ));
        let kernel = p.host().kernel();
        let node = kernel
            .node_by_key(kernel.find_by_test_id("paragraph")[0])
            .unwrap();
        let mut spec = text_spec(&node.computed_style(StyleMask::INHERITED), "");
        spec.runs = node
            .text_runs()
            .iter()
            .map(crate::text::Run::from_kernel)
            .collect();
        let paragraph = p.text().borrow_mut().paragraph(&spec, None);
        paragraph
            .layout_runs()
            .flat_map(|r| r.glyphs.iter().map(|g| (g.start, g.x)).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    let at = |glyphs: &[(u32, f32)], byte: u32| glyphs.iter().find(|g| g.0 == byte).unwrap().1;
    let bare = xs("");
    let padded = xs(" direction=\"rtl\" padding-right=5");
    assert!(
        (at(&padded, 0) - at(&bare, 0)).abs() < 0.05,
        "no gap before it"
    );
    assert!(
        (at(&padded, 2) - at(&bare, 2) - 5.0).abs() < 0.05,
        "{bare:?} {padded:?}"
    );
}

#[test]
fn a_shadow_follows_aligned_glyphs_past_the_widest_advance() {
    for align in ["right", "center"] {
        let draw = |shadow| {
            let mut p = fixture(&format!(
                "      text \"H\" width=260 font-size=30 text-align=\"{align}\" color=\"#000000\" text-shadow=\"{shadow}\"\n"
            ));
            p.frame().clone()
        };
        let reference = draw("none");
        let pixels = draw("0px 40px 0px #ff0000");
        let mut covered = 0;
        for y in 0..reference.height() - 40 {
            for x in 0..reference.width() {
                let ink = reference.pixel(x, y).unwrap();
                if ink.red() == 0 && ink.green() == 0 && ink.blue() == 0 {
                    let shadow = pixels.pixel(x, y + 40).unwrap();
                    assert_eq!(
                        (shadow.red(), shadow.green(), shadow.blue()),
                        (255, 0, 0),
                        "text-align={align}: the shadow follows the glyph at {x},{y}"
                    );
                    covered += 1;
                }
            }
        }
        assert!(covered > 20, "text-align={align}: the glyph is drawn");
    }
}

/// An inline box's border paints on each of its fragments, over its
/// background, around its padding box (CSS 2 §8.6, Appendix E). Sliced, as
/// `box-decoration-break: slice` is, the start border and corners are on the
/// first line alone and the end ones on the last: left then right under
/// `ltr`, the other way about under `rtl`. A dashed or dotted side leaves gaps.
#[test]
fn an_inline_border_paints_on_each_fragment_sliced() {
    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    for (direction, style) in [
        ("ltr", "solid"),
        ("rtl", "solid"),
        ("ltr", "dashed"),
        ("rtl", "dotted"),
    ] {
        let mut p = fixture(&format!(
            "      text width=110 font-size=20 line-height=\"44px\" color=\"transparent\" direction=\"{direction}\"\n        text \"aaaaaa bbbbbb\" border-width=4 border-style=\"{style}\" border-color=\"#ff0000\" background-color=\"#0000ff\" padding=2 border-radius=10\n"
        ));
        let frame = p.frame().clone();
        let width = frame.width() as usize;
        let px = |x: usize, y: usize| {
            let c = frame.pixels()[y * width + x];
            [c.red(), c.green(), c.blue(), c.alpha()]
        };
        let painted = |y: usize| (0..width).filter(move |&x| matches!(px(x, y), RED | BLUE));
        // Each fragment's rows, top to bottom.
        let mut bands: Vec<(usize, usize)> = Vec::new();
        for y in 0..frame.height() as usize {
            if painted(y).next().is_none() {
                continue;
            }
            match bands.last_mut() {
                Some(band) if band.1 + 1 == y => band.1 = y,
                _ => bands.push((y, y)),
            }
        }
        let case = format!("{direction} {style}");
        assert_eq!(bands.len(), 2, "{case}: one fragment a line: {bands:?}");
        for (line, &(top, bottom)) in bands.iter().enumerate() {
            let middle = (top + bottom) / 2;
            let (left, right) = (
                painted(middle).next().unwrap(),
                painted(middle).next_back().unwrap(),
            );
            let starts_left = (direction == "ltr") == (line == 0);
            let (bordered, open) = if starts_left {
                (left, right)
            } else {
                (right, left)
            };
            if style == "solid" {
                assert_eq!(
                    px(bordered, middle),
                    RED,
                    "{case} line {line}: its own side's border"
                );
                let across = (left + right) / 2;
                assert_eq!(
                    px(across, top + 1),
                    RED,
                    "{case} line {line}: the top border"
                );
                assert_eq!(
                    px(across, bottom - 1),
                    RED,
                    "{case} line {line}: the bottom border"
                );
                assert_eq!(
                    px(across, middle),
                    BLUE,
                    "{case} line {line}: the background inside"
                );
                // The rounded corner is on the bordered side; the sliced one is square.
                assert_eq!(
                    px(open, top + 1),
                    RED,
                    "{case} line {line}: a square sliced corner"
                );
                assert_ne!(
                    px(bordered, top),
                    RED,
                    "{case} line {line}: a rounded corner"
                );
            } else {
                let top_row: Vec<_> = (left + 12..right - 12).map(|x| px(x, top + 1)).collect();
                assert!(
                    top_row.contains(&RED) && top_row.iter().any(|c| *c != RED),
                    "{case} line {line}: gaps"
                );
            }
            assert_eq!(
                px(open, middle),
                BLUE,
                "{case} line {line}: no border where it is sliced"
            );
        }
    }
}

#[test]
fn an_empty_padded_run_paints_its_box_between_its_neighbours() {
    // Chrome paints `text ""` with padding 3px 5px and a 2px border as a 14 px
    // wide box between the words, its background inside its border.
    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    let mut p = fixture(
        "      text font-size=20 line-height=\"44px\" color=\"transparent\"\n        text \"Hi\"\n        text \"\" padding=\"3px 5px\" border-width=2 border-style=\"solid\" border-color=\"#ff0000\" background-color=\"#0000ff\"\n        text \" there\"\n",
    );
    let frame = p.frame().clone();
    let width = frame.width() as usize;
    let px = |x: usize, y: usize| {
        let c = frame.pixels()[y * width + x];
        [c.red(), c.green(), c.blue(), c.alpha()]
    };
    let rows: Vec<usize> = (0..frame.height() as usize)
        .filter(|&y| (0..width).any(|x| px(x, y) == RED))
        .collect();
    let (top, bottom) = (rows[0], *rows.last().unwrap());
    let middle = (top + bottom) / 2;
    // The box may start between pixels; a column it touches is not white.
    let columns: Vec<usize> = (0..width).filter(|&x| px(x, middle)[1] < 255).collect();
    let (left, right) = (columns[0], *columns.last().unwrap());
    assert!(left > 10, "the box follows \"Hi\": {left}");
    assert_eq!(columns.len(), right + 1 - left, "one box: {columns:?}");
    assert!(
        (14..=15).contains(&columns.len()),
        "its border box is 2 + 5 + 5 + 2 wide: {columns:?}"
    );
    assert!(
        px(left, middle) == RED || px(left + 1, middle) == RED,
        "its start border"
    );
    assert!(
        px(right, middle) == RED || px(right - 1, middle) == RED,
        "its end border"
    );
    assert_eq!(
        px((left + right) / 2, middle),
        BLUE,
        "its background inside"
    );
}
