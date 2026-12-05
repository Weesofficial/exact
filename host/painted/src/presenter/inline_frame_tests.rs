//! Action reads of the acknowledged inline picture, with DejaVu Sans.
use super::range_frame_tests::{boot, boot_at, fixture_fonts, slot, tap, view};
use super::*;

fn app(text: &str, attrs: &str, around: &str, ids: &[&str]) -> String {
    let mut s = String::from("component App\n");
    for (i, id) in ids.iter().enumerate() {
        s += &format!("  state r{i} = \"\"\n  action m{i}\n    let f = frame(\"{id}\")\n    r{i} = f.unavailable ? \"unavailable\" : `${{f.x}} ${{f.y}} ${{f.width}} ${{f.height}}`\n");
    }
    s += "  view\n    column\n";
    for i in 0..ids.len() {
        s += &format!("      button testId=\"m{i}\" press=m{i}\n        text \"measure\"\n");
    }
    let width = if attrs.contains("width=") {
        ""
    } else {
        "width=260"
    };
    let line_height = if attrs.contains("line-height=") {
        ""
    } else {
        "line-height=\"20px\""
    };
    s += &format!("      column {around}\n        text testId=\"paragraph\" font-size=16 {line_height} {width} {attrs}\n");
    for line in text.lines() {
        s += &format!("          {line}\n");
    }
    s
}

fn measure(p: &mut Presenter<()>, i: usize) -> Option<[f64; 4]> {
    tap(p, &format!("m{i}"));
    read_slot(p, i)
}

fn measure_now(p: &mut Presenter<()>, i: usize) -> Option<[f64; 4]> {
    let btn = view(p, &format!("m{i}"));
    assert!(p
        .host
        .dispatch_at(btn, Event::Press, p.host.now())
        .is_none());
    read_slot(p, i)
}

fn read_slot(p: &Presenter<()>, i: usize) -> Option<[f64; 4]> {
    let got = slot(p, &format!("r{i}"));
    let got = got.as_str().unwrap();
    (got != "unavailable").then(|| {
        let v: Vec<f64> = got.split(' ').map(|s| s.parse().unwrap()).collect();
        [v[0], v[1], v[2], v[3]]
    })
}

fn relative(p: &mut Presenter<()>, i: usize) -> [f64; 4] {
    let mut r = measure(p, i).expect("a painted inline run has a frame");
    let parent = p.rect_of(view(p, "paragraph")).unwrap();
    r[0] -= f64::from(parent.0);
    r[1] -= f64::from(parent.1);
    r
}

fn close(got: [f64; 4], expected: [f64; 4], tolerance: f64) {
    for (a, b) in got.into_iter().zip(expected) {
        assert!((a - b).abs() <= tolerance, "{got:?}, expected {expected:?}");
    }
}

#[test]
fn inline_frame_matches_chromes_font_boxes_and_wrap_union() {
    // Chrome hints the fixture font to whole CSS px; Parley keeps fractional advances and metrics.
    for (text, attrs, expected) in [
        (
            "text \"link\" id=\"run\" href=\"https://example.com\"",
            "",
            [0., 0., 27., 19.],
        ),
        (
            "text \"one two three\" id=\"run\"",
            "width=90",
            [0., 0., 64., 39.],
        ),
        (
            "text \"Hi\"\ntext \"\" id=\"run\"\ntext \" there\"",
            "",
            [16., 0., 0., 19.],
        ),
        (
            "text \"Hi\"\ntext \" there\" id=\"run\"",
            "width=50",
            [0., 20., 43., 19.],
        ),
        (
            "text id=\"run\" font-size=12\n  text \"BIG\" font-size=48",
            "line-height=\"60px\"",
            [0., 36., 84., 14.],
        ),
        (
            "text \"link\" id=\"run\" font-size=12\ntext \"BIG\" font-size=48",
            "line-height=\"60px\"",
            [0., 36., 21., 14.],
        ),
    ] {
        let mut p = boot(&app(text, attrs, "", &["run"]));
        close(relative(&mut p, 0), expected, 1.5);
    }
}

/// A run with no text and padding is a box in its line, as Chrome lays
/// `Hi<span style="padding:3px 5px;border:2px solid"></span> there` out:
/// its padding and border take room after "Hi", and its frame is its border
/// box, 14 wide and as tall as its font's content area and block reach.
#[test]
fn an_empty_padded_run_is_a_box_in_its_line() {
    let ids = ["empty", "after"];
    let text = |attrs: &str| {
        format!("text \"Hi\"\ntext \"\" id=\"empty\" {attrs}\ntext \" there\" id=\"after\"")
    };
    let mut plain = boot(&app(&text(""), "", "", &ids));
    let mut boxed = boot(&app(
        &text("padding=\"3px 5px\" margin-left=4 border-width=2 border-style=\"solid\""),
        "",
        "",
        &ids,
    ));
    let [insertion, after] = [0, 1].map(|i| relative(&mut plain, i));
    close(
        relative(&mut boxed, 0),
        [
            insertion[0] + 4.,
            insertion[1] - 5.,
            14.,
            insertion[3] + 10.,
        ],
        0.01,
    );
    let moved = relative(&mut boxed, 1);
    close(moved, [after[0] + 18., after[1], after[2], after[3]], 0.01);
}

/// A run's frame is its border box, as Chrome's `getBoundingClientRect`
/// answers: its padding and border stand out from its glyphs on every side
/// (CSS 2 §10.6.1, §8.6), and neither its margin nor its neighbours' room is
/// part of it. A box's padding past its first and last characters counts
/// the boxes inside it there.
#[test]
fn inline_frame_is_the_runs_border_box() {
    let ids = ["before", "run", "after"];
    let text = |attrs: &str| {
        format!("text \"Hi \" id=\"before\"\ntext \"link\" id=\"run\" {attrs}\ntext \" there\" id=\"after\"")
    };
    let mut plain = boot(&app(&text(""), "", "", &ids));
    let mut boxed = boot(&app(
        &text("padding=\"7.5px 8px\" margin-left=10 margin-right=12 border-right-width=3 border-right-style=\"solid\""),
        "",
        "",
        &ids,
    ));
    let [before, glyphs, after] = [0, 1, 2].map(|i| relative(&mut plain, i));
    close(relative(&mut boxed, 0), before, 0.01);
    close(
        relative(&mut boxed, 1),
        [
            glyphs[0] + 10.,
            glyphs[1] - 7.5,
            glyphs[2] + 19.,
            glyphs[3] + 15.,
        ],
        0.01,
    );
    close(
        relative(&mut boxed, 2),
        [after[0] + 41., after[1], after[2], after[3]],
        0.01,
    );

    let ids = ["outer", "inner"];
    let text = |outer: &str, inner: &str| {
        format!("text \"Hi \"\ntext id=\"outer\" {outer}\n  text \"ab\" id=\"inner\" {inner}\n  text \"cd\"\ntext \" x\"")
    };
    let mut plain = boot(&app(&text("", ""), "", "", &ids));
    let mut boxed = boot(&app(
        &text("padding=6", "padding-left=3 padding-top=2"),
        "",
        "",
        &ids,
    ));
    let [outer, inner] = [0, 1].map(|i| relative(&mut plain, i));
    close(
        relative(&mut boxed, 0),
        [outer[0], outer[1] - 6., outer[2] + 15., outer[3] + 12.],
        0.01,
    );
    close(
        relative(&mut boxed, 1),
        [inner[0] + 6., inner[1] - 2., inner[2] + 3., inner[3] + 2.],
        0.01,
    );

    // Wrapped, its padding stands out above and below both lines, and its
    // start moves the first line's text (and right edge) on by 5.
    let text = |attrs: &str| {
        format!("text \"one \"\ntext \"two three four\" id=\"run\" {attrs}\ntext \" end\"")
    };
    let plain = relative(&mut boot(&app(&text(""), "width=120", "", &["run"])), 0);
    let boxed = relative(
        &mut boot(&app(
            &text("padding=\"2px 5px\""),
            "width=120",
            "",
            &["run"],
        )),
        0,
    );
    close(
        boxed,
        [plain[0], plain[1] - 2., plain[2] + 5., plain[3] + 4.],
        0.01,
    );
}

#[test]
fn inline_frame_empty_run_on_a_blank_hard_line() {
    for separator in [r"\n", r"\u{d}\n"] {
        let text = format!("text \"a{separator}\"\ntext \"\" id=\"run\"\ntext \"{separator}b\"");
        let mut p = boot(&app(&text, "white-space=\"pre\"", "", &["run"]));
        close(relative(&mut p, 0), [0., 20., 0., 19.], 1.5);
    }
}

#[test]
fn inline_frame_pre_wrap_keeps_chromes_hanging_spaces_and_tabs() {
    for (text, width, expected) in [
        ("one two three", 90, [0., 0., 69., 39.]),
        ("one two   three", 90, [0., 0., 79., 39.]),
        (r"Hi\tthere", 50, [0., 0., 43., 39.]),
        (r"Hi\t\tthere", 50, [0., 0., 80., 39.]),
    ] {
        let mut p = boot(&app(
            &format!("text \"{text}\" id=\"run\""),
            &format!("white-space=\"pre-wrap\" width={width}"),
            "",
            &["run"],
        ));
        close(relative(&mut p, 0), expected, 1.5);
    }
}

#[test]
fn inline_frame_publication_visits_each_box_once() {
    for count in [16, 64] {
        let mut source = String::from("component App\n  view\n    column\n");
        for i in 0..count {
            source += &format!("      text height=20\n        text \"line\" id=\"r{i}\"\n      textarea height=20 value=\"field\"\n");
        }
        let mut p = boot(&source);
        p.resize(400., 6000.);
        p.frame();
        assert_eq!(p.brush.inline_text.len(), count);
        assert_eq!(p.brush.field_text.len(), count);
        PUBLICATION_BOX_VISITS.set(0);
        p.publish_ranges();
        assert_eq!(p.ranges.inline.borrow().len(), count);
        assert_eq!(p.ranges.fields.borrow().len(), count);
        assert_eq!(PUBLICATION_BOX_VISITS.get(), p.boxes.len());
    }
}

#[test]
fn inline_frame_scroll_scale_and_paint_only_ellipsis() {
    let source = app(
        "text \"one two three\" id=\"run\"",
        "",
        "padding-top=400 height=1200",
        &["run"],
    );
    let mut p = boot(&source);
    let before = measure(&mut p, 0).unwrap();
    p.scroll_to(PAGE, (0., 100.)).unwrap();
    p.frame();
    close(
        measure(&mut p, 0).unwrap(),
        [before[0], before[1] - 100., before[2], before[3]],
        0.001,
    );
    close(
        measure(&mut boot_at(&source, 2.), 0).unwrap(),
        before,
        0.001,
    );
    let text = "text \"one two three\" id=\"run\"";
    let mut plain = boot(&app(text, "white-space=\"nowrap\"", "", &["run"]));
    let mut clipped = boot(&app(
        text,
        "white-space=\"nowrap\" width=30 overflow=\"hidden\" text-overflow=\"ellipsis\"",
        "",
        &["run"],
    ));
    close(relative(&mut clipped, 0), relative(&mut plain, 0), 0.001);
}

#[test]
fn inline_frame_rotates_each_line_before_bounding() {
    let text =
        "text id=\"all\"\n  text \"abcdefgh\" id=\"a\"\n  text \"\\n\"\n  text \"ij\" id=\"b\"";
    let mut p = boot(&app(
        text,
        "white-space=\"pre-wrap\" rotate=\"30deg\"",
        "padding=70",
        &["all", "a", "b"],
    ));
    let all = measure(&mut p, 0).unwrap();
    let a = measure(&mut p, 1).unwrap();
    let b = measure(&mut p, 2).unwrap();
    let mut plain = boot(&app(
        text,
        "white-space=\"pre-wrap\"",
        "padding=70",
        &["all", "a", "b"],
    ));
    let parent = plain.rect_of(view(&plain, "paragraph")).unwrap();
    let (cx, cy) = (
        f64::from(parent.0 + parent.2 / 2.),
        f64::from(parent.1 + parent.3 / 2.),
    );
    let (sin, cos) = (0.5, 3_f64.sqrt() / 2.);
    for (i, rotated) in [(1, a), (2, b)] {
        let [x, y, w, h] = measure(&mut plain, i).unwrap();
        close(
            rotated,
            [
                cx + (x - cx) * cos - (y + h - cy) * sin,
                cy + (x - cx) * sin + (y - cy) * cos,
                w * cos + h * sin,
                w * sin + h * cos,
            ],
            0.001,
        );
    }
    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
    close(
        all,
        [
            x,
            y,
            (a[0] + a[2]).max(b[0] + b[2]) - x,
            (a[1] + a[3]).max(b[1] + b[3]) - y,
        ],
        0.001,
    );
}

#[test]
fn inline_frame_is_unavailable_without_its_painted_paragraph() {
    let text = "text \"link\" id=\"run\" testId=\"run\"";
    let mut hidden = boot(&app(text, "display=\"none\"", "", &["run"]));
    assert_eq!(measure(&mut hidden, 0), None);
    let source = app(text, "", "perspective=400", &["run"]);
    let projected = app(text, "rotate=\"x 30deg\"", "perspective=400", &["run"]);
    let mut p = boot(&source);
    let before = measure(&mut p, 0).unwrap();
    // Under a 3D rotation and perspective, an inline run follows its
    // paragraph's 2D mapping as an ordinary box does (LLP 1051.000 D1).
    close(measure(&mut boot(&projected), 0).unwrap(), before, 0.001);
    let id = view(&p, "run");
    p.reload(
        &crate::test_plan(&app(text, "", "padding-top=50", &["run"])),
        (),
    )
    .unwrap();
    assert_eq!(view(&p, "run"), id);
    assert_eq!(measure_now(&mut p, 0), None);
    // (the reload took the host's fonts: the fixture's again, so the box compares like with like; it lays out and
    // paints too)
    fixture_fonts(&mut p);
    let after = measure(&mut p, 0).unwrap();
    close(
        after,
        [before[0], before[1] + 50., before[2], before[3]],
        0.001,
    );
}

#[test]
fn inline_frame_places_each_column_without_clipping_overflow() {
    let text =
        "text id=\"all\"\n  text \"one\\ntwo\\n\" id=\"first\"\n  text \"three\" id=\"last\"";
    let source = app(
        text,
        "width=\"auto\" white-space=\"pre\"",
        "column-count=2 column-gap=20 height=40 column-fill=\"auto\"",
        &["all", "first", "last"],
    )
    .replace("      column column-count", "      view column-count");
    let mut p = boot(&source);
    let all = relative(&mut p, 0);
    let first = relative(&mut p, 1);
    let last = relative(&mut p, 2);
    assert!(last[0] > 200., "the second column: {last:?}");
    close(
        [last[1], first[1], last[3], all[3]],
        [first[1], first[1], 18.625, 38.625],
        0.01,
    );
    close(
        all,
        [first[0], first[1], last[0] + last[2] - first[0], first[3]],
        0.001,
    );
}

#[test]
fn inline_frame_stays_with_the_acknowledged_picture_and_its_fonts() {
    let source = app("text id=\"run\" testId=\"run\" font-size=(large ? 48 : 16)\n  text (large ? \"Hello\" : \"Hi\")", "line-height=\"60px\"", "", &["run"])
        .replace("component App\n", "component App\n  state large = false\n  action change\n    large = not large\n")
        .replace("    column\n", "    column\n      button testId=\"change\" press=change\n        text \"change\"\n");
    let mut p = boot(&source);
    let first = p.display_frame().unwrap();
    assert!(p.display_complete(&first));
    let before = measure(&mut p, 0).unwrap();
    tap(&mut p, "change");
    let pending = p.display_frame().unwrap();
    close(measure(&mut p, 0).unwrap(), before, 0.001);
    // C's live font and ownership must not be used to answer B after its ACK.
    tap(&mut p, "change");
    assert!(p.display_complete(&pending));
    let b = measure_now(&mut p, 0).expect("acknowledged picture B has a frame");
    assert!((b[3] - before[3] * 3.).abs() < 0.001, "{b:?}");
    assert!(b[2] > before[2] * 3., "{b:?}");
    let latest = p.display_frame().unwrap();
    assert!(p.display_complete(&latest));
    close(measure(&mut p, 0).unwrap(), before, 0.001);
}

#[test]
fn inline_frame_gives_a_cross_run_ligature_to_its_first_character() {
    let mut p = boot(&app(
        "text id=\"all\"\n  text \"f\" id=\"f\"\n  text \"i\" id=\"i\"",
        "",
        "",
        &["all", "f", "i"],
    ));
    let id = view(&p, "paragraph");
    let paragraph = p.paragraph(id).unwrap();
    let advancing: Vec<_> = paragraph
        .layout_runs()
        .next()
        .unwrap()
        .glyphs
        .iter()
        .filter(|g| g.w > 0.)
        .collect();
    assert_eq!(advancing.len(), 1, "the fixture must shape a ligature");
    assert_eq!(advancing[0].range(), 0..2);
    let all = measure(&mut p, 0).unwrap();
    let f = measure(&mut p, 1).unwrap();
    let i = measure(&mut p, 2).unwrap();
    close(f, all, 0.001);
    close(i, [all[0] + all[2], all[1], 0., all[3]], 0.001);

    // An intrinsically zero-width ligature tail on line 0 must not pull a later
    // non-empty line up in `frame()`, `local_frame()` / `scrollIntoView()`, or
    // under a collapsing `scale="0 1"` transform.
    let multiline = r#"component App
  state sc = "1 1"
  state r0 = ""
  state r1 = ""
  action m0
    let f = frame("f")
    r0 = f.unavailable ? "unavailable" : `${f.x} ${f.y} ${f.width} ${f.height}`
  action m1
    let f = frame("run")
    r1 = f.unavailable ? "unavailable" : `${f.x} ${f.y} ${f.width} ${f.height}`
  action reveal
    scrollIntoView("run", block="start")
  action collapse
    sc = "0 1"
  view
    column
      button testId="m0" press=m0 height=20
        text "f"
      button testId="m1" press=m1 height=20
        text "r"
      button testId="reveal" press=reveal height=20
        text "s"
      button testId="collapse" press=collapse height=20
        text "c"
      scroll testId="port" width=260 height=80
        column
          box height=60
          text testId="paragraph" font-size=16 line-height="20px" width=260 white-space="pre" scale=sc transform-origin="0 0"
            text "f" id="f"
            text "i\nNext" id="run"
          box height=400
"#;
    let mut mp = boot(multiline);
    let para_id = view(&mp, "paragraph");
    let paragraph = mp.paragraph(para_id).unwrap();
    let lig: Vec<_> = paragraph
        .layout_runs()
        .next()
        .unwrap()
        .glyphs
        .iter()
        .filter(|g| g.w > 0.)
        .collect();
    assert_eq!(lig.len(), 1, "multiline fixture must shape an fi ligature");
    assert_eq!(lig[0].range(), 0..2);

    let f_line = measure(&mut mp, 0).unwrap();
    let run_line = measure(&mut mp, 1).unwrap();
    close(
        [run_line[1] - f_line[1], run_line[3], 0., 0.],
        [20.0, f_line[3], 0., 0.],
        0.01,
    );
    assert!(run_line[2] > 0.0, "Next has positive width: {run_line:?}");

    let port = view(&mp, "port");
    let port_top = f64::from(mp.rect_of(port).unwrap().1);
    tap(&mut mp, "reveal");
    mp.frame();
    let expected_scroll_y = f_line[1] + 20.0 - port_top;
    assert!(
        (f64::from(mp.scroll_of(port).1) - expected_scroll_y).abs() < 0.01,
        "scrollIntoView aligns Next, not the ligature line: got {} expected {expected_scroll_y}",
        mp.scroll_of(port).1
    );
    let scrolled_run = measure(&mut mp, 1).unwrap();
    assert!(
        (scrolled_run[1] - port_top).abs() < 0.01,
        "scrolled Next aligns at port top: {scrolled_run:?} vs {port_top}"
    );

    let mut cp = boot(&multiline.replace("i\\nNext", "i\\nNext\\nMore"));
    let f_cp = measure(&mut cp, 0).unwrap();
    tap(&mut cp, "collapse");
    let collapsed = measure(&mut cp, 1).unwrap();
    close(
        [collapsed[1] - f_cp[1], collapsed[2], collapsed[3], 0.],
        [20.0, 0.0, f_cp[3] + 20.0, 0.],
        0.01,
    );

    // Rotating 45° gives the zero-width ligature tail positive mapped bounds,
    // so the viewport union includes both lines, matching Chrome.
    let mut rp = boot(&app(
        "text \"f\" id=\"f\"\ntext \"i\\nNext\" id=\"run\"",
        "white-space=\"pre\" rotate=\"45deg\" transform-origin=\"0 0\"",
        "",
        &["f", "run"],
    ));
    let mut plain = boot(&app(
        "text \"f\" id=\"f\"\ntext \"i\\nNext\" id=\"run\"",
        "white-space=\"pre\"",
        "",
        &["f", "run"],
    ));
    let para = plain.rect_of(view(&plain, "paragraph")).unwrap();
    let (px, py) = (f64::from(para.0), f64::from(para.1));
    let pf = measure(&mut plain, 0).unwrap();
    let pr = measure(&mut plain, 1).unwrap();
    let s = std::f64::consts::FRAC_1_SQRT_2;
    let map45 = |[x, y, w, h]: [f64; 4]| {
        let (dx, dy) = (x - px, y - py);
        let xs = [
            px + dx * s - dy * s,
            px + (dx + w) * s - dy * s,
            px + dx * s - (dy + h) * s,
            px + (dx + w) * s - (dy + h) * s,
        ];
        let ys = [
            py + dx * s + dy * s,
            py + (dx + w) * s + dy * s,
            py + dx * s + (dy + h) * s,
            py + (dx + w) * s + (dy + h) * s,
        ];
        [
            xs.into_iter().fold(f64::INFINITY, f64::min),
            ys.into_iter().fold(f64::INFINITY, f64::min),
            xs.into_iter().fold(f64::NEG_INFINITY, f64::max),
            ys.into_iter().fold(f64::NEG_INFINITY, f64::max),
        ]
    };
    let tail = map45([pf[0] + pf[2], pf[1], 0.0, pf[3]]);
    let next = map45(pr);
    let expected = [
        tail[0].min(next[0]),
        tail[1].min(next[1]),
        tail[2].max(next[2]) - tail[0].min(next[0]),
        tail[3].max(next[3]) - tail[1].min(next[1]),
    ];
    let rotated = measure(&mut rp, 1).unwrap();
    assert!(
        rotated[1] < next[1] - 1.0,
        "rotated union starts at the first line, not Next: {rotated:?} vs next.y={}",
        next[1]
    );
    close(rotated, expected, 0.01);
}

#[test]
fn inline_frame_is_unavailable_for_an_unmounted_virtual_row() {
    let rows = (0..200)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let source = format!(
        r#"component App
  state rows = [{rows}]
  state result = false
  action measure
    let f = frame("run-199")
    result = f.unavailable
  view
    column
      button testId="measure" press=measure
        text "measure"
      list virtualized=true width=260 height=100
        for x in rows key=x
          text height=30
            text `row ${{x}}` id=`run-${{x}}`
"#
    );
    let mut p = boot(&source);
    tap(&mut p, "measure");
    assert_eq!(slot(&p, "result"), true);
}

/// The line starts in Chrome 156's anonymous-text fixtures, with the
/// paragraph's fixture-font glyph metrics kept by painting and hit testing.
#[test]
fn anonymous_text_placement_paints_and_hits_the_same_lines() {
    let text = "text \"X\" id=\"run\" href=\"/word\"";
    let mut plain = boot(&app(text, "width=100 height=100", "", &["run"]));
    let reference = relative(&mut plain, 0);
    for (attrs, down) in [
        ("display=\"flex\" align-items=\"center\"", 40.),
        ("display=\"grid\" align-items=\"center\"", 40.),
        ("display=\"grid\" align-items=\"end\"", 80.),
        (
            "display=\"grid\" align-items=\"center\" grid-template-rows=\"10px\"",
            -5.,
        ),
        (
            "display=\"grid\" align-items=\"center\" grid-template-rows=\"calc(100% - 40px)\"",
            20.,
        ),
        (
            "display=\"flex\" align-items=\"center\" padding-bottom=20 overflow=\"clip\"",
            40.,
        ),
        ("display=\"grid\" align-content=\"center\"", 40.),
        (
            "display=\"grid\" align-items=\"center\" grid-template-rows=\"60px\"",
            20.,
        ),
        (
            "display=\"flex\" flex-direction=\"column\" justify-content=\"center\"",
            40.,
        ),
    ] {
        let mut p = boot(&app(
            text,
            &format!("width=100 height=100 {attrs}"),
            "",
            &["run"],
        ));
        let r = relative(&mut p, 0);
        close(
            r,
            [
                reference[0],
                reference[1] + down,
                reference[2],
                reference[3],
            ],
            0.01,
        );
        let id = view(&p, "paragraph");
        let b = p.rect_of(id).unwrap();
        assert_eq!(
            p.run_link(id, b.0 + 5., b.1 + down as f32 + 10.).as_deref(),
            Some("/word")
        );
    }

    for (ratio, height, align, first_x, first_y, last_x, last_y) in [
        ("5/6", 60, "center", 0., 20., 120., 0.),
        ("1", 60, "center", 0., 10., 120., 0.),
        ("5/6", 40, "center", 120., 0., 240., 0.),
        ("1", 40, "center", 120., 0., 240., 0.),
        ("5/6", 60, "flex-end", 120., 0., 240., 0.),
    ] {
        let source = app(
        "text \"one\\ntwo\\n\" id=\"first\" testId=\"first\" href=\"/first\"\ntext \"three\\nfour\" id=\"last\" testId=\"last\" href=\"/last\"",
        &format!("width=100 aspect-ratio=\"{ratio}\" display=\"flex\" flex-direction=\"column\" justify-content=\"{align}\" white-space=\"pre\" color=\"#000000\""),
        &format!("width=220 column-count=2 column-gap=20 height={height} column-fill=\"auto\""),
        &["first", "last"],
    ).replace("      column width=220", "      view width=220");
        let mut p = boot(&source);
        let first = relative(&mut p, 0);
        let last = relative(&mut p, 1);
        close(
            [first[0], first[1], last[0], last[1]],
            [
                first_x,
                reference[1] + first_y,
                last_x,
                reference[1] + last_y,
            ],
            0.01,
        );
        let id = view(&p, "paragraph");
        let b = p.rect_of(id).unwrap();
        assert_eq!(
            p.run_link(id, b.0 + first_x as f32 + 5., b.1 + first_y as f32 + 10.)
                .as_deref(),
            Some("/first")
        );
        assert_eq!(
            p.run_link(id, b.0 + last_x as f32 + 5., b.1 + last_y as f32 + 10.)
                .as_deref(),
            Some("/last")
        );
        assert_eq!(p.run_link(id, b.0 + 110., b.1 + 10.), None);
        let first = view(&p, "first");
        let last = view(&p, "last");
        assert_eq!(
            p.hit(b.0 + first_x as f32 + 5., b.1 + first_y as f32 + 10.),
            Some(first)
        );
        assert_eq!(
            p.hit(b.0 + last_x as f32 + 5., b.1 + last_y as f32 + 10.),
            Some(last)
        );
        assert_ne!(p.hit(b.0 + 110., b.1 + 10.), Some(id));
        let frame = p.frame();
        let ink = |x: u32, y: u32, height: u32| {
            (0..height).any(|dy| {
                (0..40).any(|dx| {
                    let pixel = frame
                        .pixel(b.0 as u32 + x + dx, b.1 as u32 + y + dy)
                        .unwrap()
                        .demultiply();
                    pixel.red() < 128 || pixel.green() < 128 || pixel.blue() < 128
                })
            })
        };
        assert!(ink(first_x as u32, first_y as u32, 20));
        assert!(ink(first_x as u32, first_y as u32 + 20, 20));
        assert!(ink(last_x as u32, last_y as u32, 20));
        assert!(ink(last_x as u32, last_y as u32 + 20, 20));
        if height == 40 {
            assert!(!ink(0, 0, 20) && !ink(0, 20, 20));
            assert_eq!(p.run_link(id, b.0 + 5., b.1 + 25.), None);
        } else {
            assert!(!ink(last_x as u32, 40, 20));
        }
        if ratio == "1" && height == 60 {
            assert!(!ink(0, 50, 10), "the third line belongs to the next column");
            assert_eq!(p.run_link(id, b.0 + 5., b.1 + 55.), None);
        }
    }
}

/// Chrome: the 50px anonymous grid item wraps and draws 25px into its 100px container.
#[test]
fn anonymous_grid_text_paints_and_hits_at_its_track_width() {
    for fragmented in [false, true] {
        let (text, attrs, around, first_y, last_x, last_y) = if fragmented {
            ("text \"one two \" id=\"first\" testId=\"first\" href=\"/first\"\ntext \"three four\" id=\"last\" testId=\"last\" href=\"/last\"",
             "width=100 aspect-ratio=\"5/6\"", "width=220 height=60 column-count=2 column-gap=20 column-fill=\"auto\"", 20., 145., 0.)
        } else {
            ("text \"one \" id=\"first\" testId=\"first\" href=\"/first\"\ntext \"two\" id=\"last\" testId=\"last\" href=\"/last\"",
             "width=100 height=100", "", 30., 25., 50.)
        };
        let source = app(text, &format!("{attrs} display=\"grid\" grid-template-columns=\"50px\" justify-content=\"center\" align-items=\"center\" color=\"#000000\""), around, &["first", "last"])
            .replace("      column width=220", "      view width=220");
        let mut p = boot(&source);
        let first = relative(&mut p, 0);
        let last = relative(&mut p, 1);
        assert_eq!(first[0], 25.0);
        assert_eq!(last[0], last_x);
        assert!(
            (last[1] - first[1] - (last_y - first_y)).abs() < 0.01,
            "{first:?} {last:?}"
        );
        let id = view(&p, "paragraph");
        let b = p.rect_of(id).unwrap();
        for (x, y, href, target) in [
            (25., first_y, "/first", "first"),
            (last_x, last_y, "/last", "last"),
        ] {
            let (x, y) = (b.0 + x as f32 + 5., b.1 + y as f32 + 10.);
            assert_eq!(p.run_link(id, x, y).as_deref(), Some(href));
            assert_eq!(p.hit(x, y), Some(view(&p, target)));
        }
        assert_eq!(p.run_link(id, b.0 + 5., b.1 + first_y as f32 + 10.), None);
        let frame = p.frame();
        for (x, y) in [(25., first_y), (last_x, last_y)] {
            for line in 0..if fragmented { 2 } else { 1 } {
                assert!(
                    (0..20).any(|dy| (0..40).any(|dx| {
                        let pixel = frame
                            .pixel(
                                b.0 as u32 + x as u32 + dx,
                                b.1 as u32 + y as u32 + line * 20 + dy,
                            )
                            .unwrap()
                            .demultiply();
                        pixel.red() < 128 || pixel.green() < 128 || pixel.blue() < 128
                    })),
                    "every assigned grid line paints"
                );
            }
        }
    }
}

#[test]
fn selected_word_handles_and_all_use_the_painted_multiline_paragraph() {
    let mut p = boot("component App\n  view\n    column padding=20\n      text testId=\"p\" white-space=\"pre\" user-select=\"text\" font-size=16 line-height=\"20px\"\n        text \"first line of a log\"\n        text \"\\nsecond line of a log\"\n");
    let id = view(&p, "p");
    let (x, y, _, _) = p.rect_of(id).unwrap();
    let selected = |p: &mut Presenter<()>| p.reader_select(5, 0., 0., 1.).unwrap();
    let at = p.reader_select(0, x + 12., y + 30., 1.).unwrap();
    assert_eq!(selected(&mut p), "second");
    assert_eq!(at["marks"].as_array().unwrap().len(), 1);
    p.reader_select(1, x, y + 8., 1.).unwrap();
    assert_eq!(selected(&mut p), "first line of a log\nsecond");
    p.reader_select(3, 0., 0., 1.).unwrap();
    assert_eq!(
        selected(&mut p),
        "first line of a log\nsecond line of a log"
    );
    assert!(p.reader_select(6, 0., 0., 1.).is_none());
    assert!(p.reader_select(5, 0., 0., 1.).is_none());
}

#[test]
fn inline_all_is_atomic_inside_an_unselectable_label() {
    let mut p = boot("component App\n  view\n    text testId=\"p\" font-size=16\n      text \"No \"\n      text \"🐈 cat\" user-select=\"all\"\n      text \" outside\"\n");
    let id = view(&p, "p");
    let (x, y, _, _) = p.rect_of(id).unwrap();
    assert!(p.reader_select(0, x + 4., y + 8., 1.).is_none());
    p.reader_select(0, x + 44., y + 8., 1.).unwrap();
    p.reader_select(3, 0., 0., 1.).unwrap();
    assert_eq!(p.reader_select(5, 0., 0., 1.).unwrap(), "🐈 cat");
}

#[test]
fn selection_events_name_source_offsets_and_copy_uses_the_visible_spaces() {
    let mut p = boot(
        r#"component App
  state part = ""
  action changed(s: Selection)
    part = `${s.start}|${s.end}|${s.text}`
  view
    text testId="p" selectionchange=changed user-select="text" font-size=16
      text "🐈  "
      text "log   file"
"#,
    );
    let id = view(&p, "p");
    let (x, y, _, _) = p.rect_of(id).unwrap();
    p.reader_select(0, x + 5., y + 8., 1.).unwrap();
    p.reader_select(3, 0., 0., 1.).unwrap();
    assert_eq!(slot(&p, "part"), "0|14|🐈  log   file");
    assert_eq!(p.reader_select(5, 0., 0., 1.).unwrap(), "🐈 log file");
    p.reader_select(6, 0., 0., 1.);
    assert_eq!(slot(&p, "part"), "0|0|");
}

#[test]
#[cfg(not(target_os = "android"))]
fn mouse_drag_copies_rendered_reader_text_and_leaves_a_focused_editor_its_shortcuts() {
    use crate::presenter::clipboard::tests::{chord, Memory};
    use std::{cell::RefCell, rc::Rc};
    let mut p = boot(
        r#"component App
  state selected = ""
  action changed(s: Selection)
    selected = `${s.start}|${s.end}|${s.text}|${s.rects.length}`
  view
    column
      text "🐈 Hello **world**." testId="p" markup="markdown" user-select="text" selectionchange=changed
      text "ignore me"
      text "Next" testId="next" user-select="text"
      text selected
      input testId="editor" value="edit"
"#,
    );
    let caret = |p: &Presenter<()>, name, at| {
        let id = view(p, name);
        let ((x, y, _, h), _) = p.brush.inline_text[&id].selection_caret(at, false).unwrap();
        (x, y + h / 2.)
    };
    let (x, y) = caret(&p, "p", 9);
    let (end, _) = caret(&p, "p", 14);
    let (next, ny) = caret(&p, "next", 2);
    let memory = Rc::new(RefCell::new(String::new()));
    p.set_clipboard(Box::new(Memory(memory.clone())));
    let before = p.frame();
    p.pointer_down(x, y, 1.).unwrap();
    p.pointer_move(end, y, 2.).unwrap();
    assert_eq!(slot(&p, "selected"), "9|14|world|1");
    let marked = p.frame();
    assert!((x.ceil() as u32..end as u32)
        .any(|px| { before.pixel(px, y as u32) != marked.pixel(px, y as u32) }));
    p.pointer_up(end, y, 3.).unwrap();
    chord(&mut p, "c");
    assert_eq!(*memory.borrow(), "world");

    p.pointer_down(next, ny, 4.).unwrap();
    p.pointer_up(x, y, 5.).unwrap();
    chord(&mut p, "c");
    assert_eq!(*memory.borrow(), "world.\nNe");
    assert_eq!(slot(&p, "selected"), "9|15|world.|1");

    let editor = view(&p, "editor");
    p.set_focus(Some(editor), 6.);
    chord(&mut p, "a");
    chord(&mut p, "c");
    assert_eq!(*memory.borrow(), "edit");

    p.pointer_down(x, y, 7.).unwrap();
    p.pointer_up(x, y, 8.).unwrap();
    assert_eq!(slot(&p, "selected"), "0|0||0");
    chord(&mut p, "c");
    assert_eq!(*memory.borrow(), "edit");
}

#[test]
#[cfg(not(target_os = "android"))]
fn reader_copy_notifies_the_selected_content_and_preserves_the_default() {
    use crate::presenter::clipboard::tests::{chord, Memory};
    use std::{cell::RefCell, rc::Rc};
    let mut p = boot(
        r#"component App
  state first = ""
  state second = ""
  state handled = false
  state customize = false
  action note(leading: bool, s: Selection)
    if leading
      first = s.text
    else
      second = s.text
  action choose
    customize = true
  action copy
    handled = true
    if customize
      preventDefault()
      copyText("[first]\n" + first + "\n\n[second]\n" + second)
  view
    column
      button "Custom copy" testId="enable" press=choose
      column copy=copy
        text "World." testId="p" user-select="text" selectionchange=note(true)
        text "Next" testId="next" user-select="text" selectionchange=note(false)
      input testId="editor" value="edit"
"#,
    );
    let caret = |p: &Presenter<()>, name, offset| {
        let id = view(p, name);
        let ((x, y, _, height), _) = p.brush.inline_text[&id]
            .selection_caret(offset, false)
            .unwrap();
        (x, y + height / 2.)
    };
    let memory = Rc::new(RefCell::new(String::new()));
    p.set_clipboard(Box::new(Memory(memory.clone())));
    let drag = |p: &mut Presenter<()>, now: f64| {
        p.frame();
        let (start, y) = caret(p, "p", 1);
        let (end, end_y) = caret(p, "next", 3);
        p.pointer_down(start, y, now).unwrap();
        p.pointer_move(end, end_y, now + 1.).unwrap();
        p.pointer_up(end, end_y, now + 2.).unwrap();
    };
    drag(&mut p, 1.);
    chord(&mut p, "c");
    assert_eq!(
        p.host().runner().slot("handled"),
        Some(&exact_plan::Value::Bool(true))
    );
    assert_eq!(*memory.borrow(), "orld.\nNex");
    p.tap(view(&p, "enable")).unwrap();
    drag(&mut p, 4.);
    chord(&mut p, "c");
    p.run_commands(|| ());
    assert_eq!(*memory.borrow(), "[first]\norld.\n\n[second]\nNex");
    let editor = view(&p, "editor");
    p.set_focus(Some(editor), 8.);
    chord(&mut p, "a");
    chord(&mut p, "c");
    assert_eq!(*memory.borrow(), "edit");
}

/// With nothing focused, one Control+C over a selection under the first
/// root runs the root's `copy` handler once and copies the selection, and
/// one Control+X runs its `cut` handler once.
#[test]
#[cfg(not(target_os = "android"))]
fn a_roots_copy_handler_hears_one_chord_over_a_selection_once() {
    use crate::presenter::clipboard::tests::{chord, Memory};
    use std::{cell::RefCell, rc::Rc};
    let mut p = boot(
        r#"component App
  state heard = ""
  action copied
    heard = heard + "c"
  action cutting
    heard = heard + "x"
  view
    column copy=copied cut=cutting
      text "World." testId="p" user-select="text"
"#,
    );
    let memory = Rc::new(RefCell::new(String::new()));
    p.set_clipboard(Box::new(Memory(memory.clone())));
    p.frame();
    let id = view(&p, "p");
    let caret = |p: &Presenter<()>, offset| {
        let ((x, y, _, height), _) = p.brush.inline_text[&id]
            .selection_caret(offset, false)
            .unwrap();
        (x, y + height / 2.)
    };
    let ((start, y), (end, end_y)) = (caret(&p, 1), caret(&p, 4));
    p.pointer_down(start, y, 1.).unwrap();
    p.pointer_move(end, end_y, 2.).unwrap();
    p.pointer_up(end, end_y, 3.).unwrap();
    assert_eq!(p.focus(), None);
    chord(&mut p, "c");
    chord(&mut p, "x");
    assert_eq!(
        p.host().runner().slot("heard"),
        Some(&exact_plan::Value::str("cx"))
    );
    assert_eq!(*memory.borrow(), "orl");
}
