//! Bar tests for painted-host inline-run `frame()` (issue #3145, LLP 1051.000 D1):
//! an inline run's frame is its paragraph's committed frame mapping applied to its
//! accepted border-box line fragments, bounded.
use super::range_frame_tests::{boot, slot, tap, view};
use super::*;

fn geom_slot(p: &Presenter<()>, out: &str) -> [f64; 6] {
    let val = slot(p, out);
    let v = val.as_array().expect("expected geometry list");
    assert_eq!(v.len(), 6);
    std::array::from_fn(|i| v[i].as_f64().expect("expected number"))
}

fn read_geom(p: &mut Presenter<()>, action: &str, out: &str) -> [f64; 6] {
    let btn = view(p, action);
    assert!(p
        .host
        .dispatch_at(btn, Event::Press, p.host.now())
        .is_none());
    geom_slot(p, out)
}

fn close4(got: [f64; 4], expected: [f64; 4], tol: f64, label: &str) {
    for i in 0..4 {
        assert!(
            (got[i] - expected[i]).abs() <= tol,
            "{label}[{i}]: got {got:?}, expected {expected:?}"
        );
    }
}

/// Bounds `rects` in the paragraph's border box under a translation-and-scale
/// mapping inferred from `para_frame` and the paragraph's laid-out `(width, height)`,
/// matching `bound_rects` in `runner/src/geometry/inline_frame.rs`.
fn map_with_para_box(
    p: &Presenter<()>,
    para_id: ViewId,
    run_id: ViewId,
    para_frame: [f64; 6],
) -> [f64; 4] {
    let para_node = p.host.kernel().node(para_id).expect("paragraph node");
    let sx = if para_node.frame.width > 0.0 {
        para_frame[2] / f64::from(para_node.frame.width)
    } else {
        0.0
    };
    let sy = if para_node.frame.height > 0.0 {
        para_frame[3] / f64::from(para_node.frame.height)
    } else {
        0.0
    };
    let inline = p.brush.inline_text.get(&para_id).expect("painted inline");
    let rects = inline.border_box_fragments(run_id);
    assert!(!rects.is_empty(), "run has accepted border-box fragments");
    let mut first: Option<[f64; 4]> = None;
    let mut bound: Option<[f64; 4]> = None;
    for [x, y, w, h] in rects {
        let r = [
            para_frame[0] + x * sx,
            para_frame[1] + y * sy,
            para_frame[0] + (x + w) * sx,
            para_frame[1] + (y + h) * sy,
        ];
        first.get_or_insert(r);
        if w <= 0.0 || h <= 0.0 {
            continue;
        }
        bound = Some(match bound {
            None => r,
            Some(a) => [
                a[0].min(r[0]),
                a[1].min(r[1]),
                a[2].max(r[2]),
                a[3].max(r[3]),
            ],
        });
    }
    let [x0, y0, x1, y1] = bound.or(first).expect("at least one fragment");
    [x0, y0, x1 - x0, y1 - y0]
}

#[test]
fn inline_frame_reporter_fixture_answers_on_desktop_and_android_windows() {
    let source = r##"component App
  state box = "none"
  state run_f = [0, 0, 0, 0, 0, 1]
  state para_f = [0, 0, 0, 0, 0, 1]
  action measure
    let f = frame("run")
    let p = frame("para")
    box = `wide=${f.width > 0} unavailable=${f.unavailable}`
    run_f = [f.x, f.y, f.width, f.height, f.provisional ? 1 : 0, f.unavailable ? 1 : 0]
    para_f = [p.x, p.y, p.width, p.height, p.provisional ? 1 : 0, p.unavailable ? 1 : 0]
  view
    main viewport-fit="cover" width="100%" height="100%"
      scroll testId="port" width="100%" height="100%"
        column padding="80px 24px" gap=20
          text box testId="box"
          text id="para" testId="para" width=300 font-size=20 line-height=2
            text "Before. "
            text "This inline run wraps onto a second line." id="run" testId="run" background-color="#8899aa"
            text " After."
          text "measure" press=measure testId="measure"
          box height=800
"##;
    for android_windows in [false, true] {
        let mut p = boot(source);
        if android_windows {
            p.serve_windows(Box::new(super::drag_out_tests::Blank));
        }
        p.frame();
        tap(&mut p, "measure");
        assert_eq!(
            slot(&p, "box").as_str(),
            Some("wide=true unavailable=false"),
            "android_windows={android_windows}"
        );
        let para_id = view(&p, "para");
        let run_id = view(&p, "run");
        let r0 = read_geom(&mut p, "measure", "run_f");
        let p0 = read_geom(&mut p, "measure", "para_f");
        assert_eq!((r0[4], r0[5]), (0.0, 0.0));
        assert!(r0[3] > 40.0, "wrapped over two lines: {r0:?}");
        close4(
            [r0[0], r0[1], r0[2], r0[3]],
            map_with_para_box(&p, para_id, run_id, p0),
            0.001,
            "reporter initial",
        );

        // Scroll without repainting: run moves identically with paragraph.
        let port = view(&p, "port");
        p.scroll_to(port, (0., 75.)).unwrap();
        let r1 = read_geom(&mut p, "measure", "run_f");
        let p1 = read_geom(&mut p, "measure", "para_f");
        assert_eq!((r1[4], r1[5]), (0.0, 0.0));
        close4(
            [r1[0] - p1[0], r1[1] - p1[1], r1[2], r1[3]],
            [r0[0] - p0[0], r0[1] - p0[1], r0[2], r0[3]],
            0.001,
            "reporter scrolled without repaint",
        );
        p.frame();
        let r2 = read_geom(&mut p, "measure", "run_f");
        close4(
            [r1[0], r1[1], r1[2], r1[3]],
            [r2[0], r2[1], r2[2], r2[3]],
            0.001,
            "reporter scroll before vs after repaint",
        );
    }
}

#[test]
fn inline_frame_invariant_across_scroll_callbacks_fixed_sticky_resize_and_transforms() {
    // 1. Wrapped and literal-empty runs in nested scrollers + scroll= callback without repaint.
    let cases = [
        (
            "start",
            r#"text "Alpha " id="run" testId="run"
                text "beta gamma delta epsilon zeta""#,
        ),
        (
            "middle-wrap",
            r#"text "Lead "
                text "middle words wrap onto a second line cleanly" id="run" testId="run"
                text " tail""#,
        ),
        (
            "end",
            r#"text "One two three four five six seven "
                text "last" id="run" testId="run""#,
        ),
        (
            "empty",
            r#"text "Before"
                text "" id="run" testId="run"
                text "After""#,
        ),
        (
            "empty-padded",
            r#"text "Before"
                text "" id="run" testId="run" padding-left=8 padding-right=6
                text "After""#,
        ),
    ];
    for (name, runs_markup) in cases {
        let source = format!(
            r#"component App
  state run_f = [0, 0, 0, 0, 0, 1]
  state para_f = [0, 0, 0, 0, 0, 1]
  state cb_f = [0, 0, 0, 0, 0, 1]
  action read
    let f = frame("run")
    let p = frame("para")
    run_f = [f.x, f.y, f.width, f.height, f.provisional ? 1 : 0, f.unavailable ? 1 : 0]
    para_f = [p.x, p.y, p.width, p.height, p.provisional ? 1 : 0, p.unavailable ? 1 : 0]
  action on_scroll(left: number, top: number)
    let f = frame("run")
    cb_f = [f.x, f.y, f.width, f.height, f.provisional ? 1 : 0, f.unavailable ? 1 : 0]
  view
    column
      button testId="read" press=read height=20
        text "r"
      scroll testId="outer" width=300 height=220
        column padding=12
          scroll testId="inner" width=240 height=160 scroll=on_scroll
            column padding=8
              text id="para" testId="para" width=180 font-size=16 line-height="22px"
                {runs_markup}
              box height=400
          box height=400
"#
        );
        let mut p = boot(&source);
        p.frame();
        let para_id = view(&p, "para");
        let run_id = view(&p, "run");
        let outer = view(&p, "outer");
        let inner = view(&p, "inner");

        let r0 = read_geom(&mut p, "read", "run_f");
        let p0 = read_geom(&mut p, "read", "para_f");
        assert_eq!((r0[4], r0[5]), (0.0, 0.0), "{name} initial");
        close4(
            [r0[0], r0[1], r0[2], r0[3]],
            map_with_para_box(&p, para_id, run_id, p0),
            0.001,
            name,
        );
        if name == "empty" {
            assert_eq!(r0[2], 0.0, "empty run is zero-width");
            assert!(r0[3] > 0.0, "empty run keeps font height");
        } else if name == "empty-padded" {
            assert!(
                (r0[2] - 14.0).abs() < 0.01,
                "padded empty run grows: {r0:?}"
            );
        }

        // Scroll outer, then inner (fires scroll= callback) — no repaint between.
        p.scroll_to(outer, (0., 40.)).unwrap();
        p.scroll_to(inner, (0., 25.)).unwrap();
        let cb = geom_slot(&p, "cb_f");
        let r1 = read_geom(&mut p, "read", "run_f");
        let p1 = read_geom(&mut p, "read", "para_f");
        assert_eq!((r1[4], r1[5]), (0.0, 0.0), "{name} scrolled");
        close4(
            [cb[0], cb[1], cb[2], cb[3]],
            [r1[0], r1[1], r1[2], r1[3]],
            0.001,
            &format!("{name} scroll= callback"),
        );
        close4(
            [r1[0] - p1[0], r1[1] - p1[1], r1[2], r1[3]],
            [r0[0] - p0[0], r0[1] - p0[1], r0[2], r0[3]],
            0.001,
            &format!("{name} delta constant across nested scroll"),
        );
        p.frame();
        let r2 = read_geom(&mut p, "read", "run_f");
        close4(
            [cb[0], cb[1], cb[2], cb[3]],
            [r2[0], r2[1], r2[2], r2[3]],
            0.001,
            &format!("{name} scroll= equals forced repaint"),
        );
    }

    // 2. Large scroll offset (16,777,216 px spacer + 4x scale) keeps subpixel precision
    //    without repainting.
    let large_source = r#"component App
  state run_f = [0, 0, 0, 0, 0, 1]
  action read
    let f = frame("run")
    run_f = [f.x, f.y, f.width, f.height, f.provisional ? 1 : 0, f.unavailable ? 1 : 0]
  view
    column
      button testId="read" press=read height=20
        text "r"
      scroll testId="port" width=300 height=200
        column
          box height=16777216
          column scale=4 transform-origin="0 0"
            text id="para" width=200 font-size=16 line-height="20px"
              text "Hi "
              text "precision" id="run" testId="run"
          box height=400
"#;
    let mut p = boot(large_source);
    let port = view(&p, "port");
    p.scroll_to(port, (0., 16_777_200.)).unwrap();
    p.frame();
    let r_painted = read_geom(&mut p, "read", "run_f");
    p.scroll_to(port, (0., 16_777_192.)).unwrap();
    let r_before = read_geom(&mut p, "read", "run_f");
    p.frame();
    let r_after = read_geom(&mut p, "read", "run_f");
    assert_eq!((r_before[4], r_before[5]), (0.0, 0.0));
    close4(
        [r_before[0], r_before[1], r_before[2], r_before[3]],
        [r_after[0], r_after[1], r_after[2], r_after[3]],
        0.001,
        "large scroll offset before vs after repaint",
    );
    close4(
        [r_before[0], r_before[1], r_before[2], r_before[3]],
        [r_painted[0], r_painted[1] + 8.0, r_painted[2], r_painted[3]],
        0.001,
        "large scroll offset delta",
    );

    // 3. position: fixed, position: sticky, transforms (translate, translateZ, scale, 3D,
    //    scale="0 1"), and viewport resize match the paragraph's committed frame mapping.
    let layout_source = r#"component App
  state tr = "0px 0px"
  state sc = "1 1"
  state rot = "0deg"
  state run_f = [0, 0, 0, 0, 0, 1]
  state para_f = [0, 0, 0, 0, 0, 1]
  state fixed_r = [0, 0, 0, 0, 0, 1]
  state fixed_p = [0, 0, 0, 0, 0, 1]
  state sticky_r = [0, 0, 0, 0, 0, 1]
  state sticky_p = [0, 0, 0, 0, 0, 1]
  action read
    let rf = frame("run")
    let pf = frame("para")
    let fr = frame("fixed-run")
    let fp = frame("fixed-para")
    let sr = frame("sticky-run")
    let sp = frame("sticky-para")
    run_f = [rf.x, rf.y, rf.width, rf.height, rf.provisional ? 1 : 0, rf.unavailable ? 1 : 0]
    para_f = [pf.x, pf.y, pf.width, pf.height, pf.provisional ? 1 : 0, pf.unavailable ? 1 : 0]
    fixed_r = [fr.x, fr.y, fr.width, fr.height, fr.provisional ? 1 : 0, fr.unavailable ? 1 : 0]
    fixed_p = [fp.x, fp.y, fp.width, fp.height, fp.provisional ? 1 : 0, fp.unavailable ? 1 : 0]
    sticky_r = [sr.x, sr.y, sr.width, sr.height, sr.provisional ? 1 : 0, sr.unavailable ? 1 : 0]
    sticky_p = [sp.x, sp.y, sp.width, sp.height, sp.provisional ? 1 : 0, sp.unavailable ? 1 : 0]
  action set_xform
    tr = "25px 0px"
    sc = "1.5 2"
  action set_tz
    tr = "10px 5px 20px"
    sc = "1 1"
    rot = "0deg"
  action set_3d
    tr = "0px 0px"
    sc = "1 1"
    rot = "x 30deg"
  action set_collapse
    rot = "0deg"
    sc = "0 1"
  view
    column
      button testId="read" press=read height=20
        text "r"
      button testId="set_xform" press=set_xform height=20
        text "x"
      button testId="set_tz" press=set_tz height=20
        text "z"
      button testId="set_3d" press=set_3d height=20
        text "3"
      button testId="set_collapse" press=set_collapse height=20
        text "c"
      scroll testId="port" width=300 height=200
        column perspective=400
          text id="sticky-para" testId="sticky-para" position="sticky" top=10 width=200 font-size=16 line-height="20px"
            text "Sticky "
            text "word" id="sticky-run" testId="sticky-run"
          text id="fixed-para" testId="fixed-para" position="fixed" top=60 left=15 width=200 font-size=16 line-height="20px"
            text "Fixed "
            text "word" id="fixed-run" testId="fixed-run"
          text id="para" testId="para" width=180 font-size=16 line-height="20px" white-space="pre-wrap" translate=tr scale=sc rotate=rot transform-origin="0 0"
            text "First\nSecond" id="run" testId="run"
          box height=600
"#;
    let mut p = boot(layout_source);
    p.frame();
    let para_id = view(&p, "para");
    let run_id = view(&p, "run");
    let fixed_p_id = view(&p, "fixed-para");
    let fixed_r_id = view(&p, "fixed-run");
    let sticky_p_id = view(&p, "sticky-para");
    let sticky_r_id = view(&p, "sticky-run");
    let port = view(&p, "port");

    // Scroll: sticky and fixed runs match their paragraphs' mappings without repaint.
    let sr0 = read_geom(&mut p, "read", "sticky_r");
    let sp0 = read_geom(&mut p, "read", "sticky_p");
    p.scroll_to(port, (0., 120.)).unwrap();
    let sr1 = read_geom(&mut p, "read", "sticky_r");
    let sp1 = read_geom(&mut p, "read", "sticky_p");
    let fr1 = read_geom(&mut p, "read", "fixed_r");
    let fp1 = read_geom(&mut p, "read", "fixed_p");
    assert_eq!((sr1[4], sr1[5], fr1[4], fr1[5]), (0.0, 0.0, 0.0, 0.0));
    assert!(
        (sp1[1] - sp0[1]).abs() < 20.0,
        "sticky stays pinned: {sp0:?} -> {sp1:?}"
    );
    close4(
        [sr1[0] - sp1[0], sr1[1] - sp1[1], sr1[2], sr1[3]],
        [sr0[0] - sp0[0], sr0[1] - sp0[1], sr0[2], sr0[3]],
        0.001,
        "sticky delta constant without repaint",
    );
    close4(
        [sr1[0], sr1[1], sr1[2], sr1[3]],
        map_with_para_box(&p, sticky_p_id, sticky_r_id, sp1),
        0.001,
        "sticky equals paragraph mapping",
    );
    close4(
        [fr1[0], fr1[1], fr1[2], fr1[3]],
        map_with_para_box(&p, fixed_p_id, fixed_r_id, fp1),
        0.001,
        "fixed equals paragraph mapping",
    );

    // Viewport resize (moves layout without repaint): matches paragraph mapping.
    p.scroll_to(port, (0., 0.)).unwrap();
    p.resize(500., 600.);
    let r_rs = read_geom(&mut p, "read", "run_f");
    let p_rs = read_geom(&mut p, "read", "para_f");
    assert_eq!((r_rs[4], r_rs[5]), (0.0, 0.0));
    close4(
        [r_rs[0], r_rs[1], r_rs[2], r_rs[3]],
        map_with_para_box(&p, para_id, run_id, p_rs),
        0.001,
        "resized without repaint",
    );

    // Committed translate + scale, translate with z, and 3D rotation without repaint.
    for (btn, t, label) in [
        ("set_xform", 1., "translate+scale without repaint"),
        ("set_tz", 2., "translate with z without repaint"),
        ("set_3d", 3., "3D rotation follows 2D mapping"),
    ] {
        assert!(p.host.dispatch_at(view(&p, btn), Event::Press, t).is_none());
        let rf = read_geom(&mut p, "read", "run_f");
        let pf = read_geom(&mut p, "read", "para_f");
        assert_eq!((rf[4], rf[5]), (0.0, 0.0), "{label}");
        close4(
            [rf[0], rf[1], rf[2], rf[3]],
            map_with_para_box(&p, para_id, run_id, pf),
            0.001,
            label,
        );
    }

    // Collapsed multiline run under scale="0 1" unions both lines (width 0, full height).
    let r_3d = read_geom(&mut p, "read", "run_f");
    assert!(p
        .host
        .dispatch_at(view(&p, "set_collapse"), Event::Press, 4.)
        .is_none());
    let r_col = read_geom(&mut p, "read", "run_f");
    let p_col = read_geom(&mut p, "read", "para_f");
    assert_eq!((r_col[4], r_col[5]), (0.0, 0.0));
    assert_eq!(r_col[2], 0.0, "collapsed width is 0");
    assert!(
        (r_col[3] - r_3d[3]).abs() < 0.001 && r_col[3] > 35.0,
        "collapsed multiline unions both lines: got {r_col:?}, uncollapsed {r_3d:?}"
    );
    close4(
        [r_col[0], r_col[1], r_col[2], r_col[3]],
        map_with_para_box(&p, para_id, run_id, p_col),
        0.001,
        "collapsed multiline equals paragraph mapping",
    );
}

#[test]
fn inline_frame_reads_committed_rows_during_transitions_and_hover() {
    let source = r#"component App
  state moved = false
  state run_f = [0, 0, 0, 0, 0, 1]
  state para_f = [0, 0, 0, 0, 0, 1]
  action go
    moved = true
  action read
    let rf = frame("run")
    let pf = frame("para")
    run_f = [rf.x, rf.y, rf.width, rf.height, rf.provisional ? 1 : 0, rf.unavailable ? 1 : 0]
    para_f = [pf.x, pf.y, pf.width, pf.height, pf.provisional ? 1 : 0, pf.unavailable ? 1 : 0]
  view
    column
      button testId="go" press=go height=20
        text "g"
      button testId="read" press=read height=20
        text "r"
      column testId="host" padding=10 translate=(moved ? "80px 0px" : "0px 0px") transition="translate 400ms linear"
        :hover
          scale = 2
        text id="para" testId="para" width=200 font-size=16 line-height="20px"
          text "Alpha "
          text "word" id="run" testId="run"
"#;
    let mut p = boot(source);
    p.frame();
    let para_id = view(&p, "para");
    let run_id = view(&p, "run");
    let r0 = read_geom(&mut p, "read", "run_f");
    let p0 = read_geom(&mut p, "read", "para_f");

    // Hover counts for nothing: committed rows only.
    let host_rect = p.rect_of(view(&p, "host")).unwrap();
    let _ = p.pointer_move(host_rect.0 + 15., host_rect.1 + 15., 1.);
    p.frame();
    let r_hover = read_geom(&mut p, "read", "run_f");
    let p_hover = read_geom(&mut p, "read", "para_f");
    close4(
        [r_hover[0], r_hover[1], r_hover[2], r_hover[3]],
        [r0[0], r0[1], r0[2], r0[3]],
        0.001,
        "hover leaves committed frame unchanged",
    );
    close4(
        [r_hover[0], r_hover[1], r_hover[2], r_hover[3]],
        map_with_para_box(&p, para_id, run_id, p_hover),
        0.001,
        "hover equals paragraph mapping",
    );

    // Transition in flight reads at its committed end value (+80 px), as frame("para") does.
    let go = view(&p, "go");
    assert!(p.host.dispatch_at(go, Event::Press, 10.).is_none());
    p.advance(110.);
    p.frame();
    let r_mid = read_geom(&mut p, "read", "run_f");
    let p_mid = read_geom(&mut p, "read", "para_f");
    close4(
        [p_mid[0], p_mid[1], p_mid[2], p_mid[3]],
        [p0[0] + 80.0, p0[1], p0[2], p0[3]],
        0.001,
        "paragraph reads committed end value",
    );
    close4(
        [r_mid[0], r_mid[1], r_mid[2], r_mid[3]],
        [r0[0] + 80.0, r0[1], r0[2], r0[3]],
        0.001,
        "inline run reads committed end value",
    );
}

#[test]
fn inline_frame_marks_provisional_on_unrepainted_layout_changes() {
    let source = r#"component App
  state gap = 20
  state pad = 0
  state wide = true
  state run_f = [0, 0, 0, 0, 0, 1]
  action change_gap
    gap = 80
  action change_pad
    pad = 12
  action change_width
    wide = false
  action read
    let f = frame("run")
    run_f = [f.x, f.y, f.width, f.height, f.provisional ? 1 : 0, f.unavailable ? 1 : 0]
  view
    column
      button testId="gap" press=change_gap height=20
        text "g"
      button testId="pad" press=change_pad height=20
        text "p"
      button testId="wide" press=change_width height=20
        text "w"
      button testId="read" press=read height=20
        text "r"
      view column-count=2 column-gap=gap height=40 column-fill="auto" width=(wide ? 400 : 280)
        text width="auto" white-space="pre" font-size=16 line-height="20px"
          text "one\ntwo\n"
          text "three" id="run" padding-left=pad
"#;
    let mut p = boot(source);
    p.frame();
    let r0 = read_geom(&mut p, "read", "run_f");
    assert_eq!((r0[4], r0[5]), (0.0, 0.0));

    for (btn, t) in [("gap", 1.), ("pad", 2.), ("wide", 3.)] {
        let id = view(&p, btn);
        assert!(p.host.dispatch_at(id, Event::Press, t).is_none());
        let stale = read_geom(&mut p, "read", "run_f");
        assert_eq!(stale[5], 0.0, "{btn}: still available");
        assert_eq!(stale[4], 1.0, "{btn}: provisional before repaint");
        p.frame();
        let fresh = read_geom(&mut p, "read", "run_f");
        assert_eq!(
            (fresh[4], fresh[5]),
            (0.0, 0.0),
            "{btn}: settled after repaint"
        );
    }
    drop(p);

    #[cfg(unix)]
    {
        #[allow(unsafe_code)] // poll(2) on the wake fd, as the shell's loop waits on it
        fn wait_fd(fd: std::os::unix::io::RawFd, ms: i32) -> bool {
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            unsafe { libc::poll(&mut pfd, 1, ms) > 0 }
        }
        use crate::content_region::ContentRegionRegistration;
        let _service = crate::content_region::test_service();
        let region_source = r#"component App
  state big = false
  state run_f = [0, 0, 0, 0, 0, 1]
  state para_f = [0, 0, 0, 0, 0, 1]
  action replace
    big = true
  action read
    let rf = frame("run")
    let pf = frame("para")
    run_f = [rf.x, rf.y, rf.width, rf.height, rf.provisional ? 1 : 0, rf.unavailable ? 1 : 0]
    para_f = [pf.x, pf.y, pf.width, pf.height, pf.provisional ? 1 : 0, pf.unavailable ? 1 : 0]
  view
    column width=400 height=400
      button testId="replace" press=replace height=20
        text "x"
      button testId="read" press=read height=20
        text "r"
      view id="owner" width=400 height=300 overflow-x="hidden" overflow-y="hidden"
        scroll id="content" testId="scroll" width=400 height=300
          column padding=16
            text id="para" testId="para" width=300 font-size=16 line-height="22px"
              text "Region "
              text (big ? "MMMMMMMM" : "I") id="run" testId="run"
            box height=600
        text "Pending" id="pending" position="absolute"
"#;
        let (mut rp, err) = Presenter::boot_region_with_fixture_fonts(
            &crate::test_plan(region_source),
            (),
            (400., 400.),
            1.,
            PathBuf::new(),
            PainterChoice::Cpu,
            ContentRegionRegistration {
                activate: None,
                owner: "owner",
                content: "content",
                pending: "pending",
            },
        )
        .unwrap();
        assert!(err.is_none(), "{err:?}");
        let settle = |p: &mut Presenter<()>| {
            for _ in 0..32 {
                assert!(p.poll_content_region().is_none());
                let region = p.host.content_region().unwrap();
                if region.receipt().unwrap().current {
                    return;
                }
                assert!(region.refusal().is_none());
                let fd = p.content_region_fd().expect("content region wake fd");
                assert!(wait_fd(fd, 30_000), "content region completion timed out");
            }
            panic!("content region did not settle within 32 wakes");
        };
        rp.frame();
        settle(&mut rp);
        let a = rp.display_frame().unwrap();
        assert!(rp.display_complete(&a));
        let rr0 = read_geom(&mut rp, "read", "run_f");
        let rp0 = read_geom(&mut rp, "read", "para_f");
        assert_eq!((rr0[4], rr0[5]), (0.0, 0.0), "content region initial");
        assert!(rr0[2] > 0.0 && rr0[3] > 0.0);
        let scroller = view(&rp, "scroll");
        rp.scroll_to(scroller, (0., 60.)).unwrap();
        let rr1 = read_geom(&mut rp, "read", "run_f");
        let rp1 = read_geom(&mut rp, "read", "para_f");
        assert_eq!((rr1[4], rr1[5]), (0.0, 0.0));
        close4(
            [rr1[0], rr1[1], rr1[2], rr1[3]],
            [rr0[0], rr0[1] - 60.0, rr0[2], rr0[3]],
            0.001,
            "content region scroll without repaint",
        );
        close4(
            [rr1[0] - rp1[0], rr1[1] - rp1[1], rr1[2], rr1[3]],
            [rr0[0] - rp0[0], rr0[1] - rp0[1], rr0[2], rr0[3]],
            0.001,
            "content region delta constant",
        );

        let gate = crate::content_region::test_hooks::next_text();
        assert!(rp
            .host
            .dispatch_at(view(&rp, "replace"), Event::Press, 1.)
            .is_none());
        assert!(rp.after_commit().is_none());
        gate.entered();
        let during = read_geom(&mut rp, "read", "run_f");
        assert_eq!(during[4], 1.0, "provisional while replacement is pending");
        assert_eq!(during[5], 0.0);
        drop(gate);
        settle(&mut rp);
        let b = rp.display_frame().unwrap();
        assert!(rp.display_complete(&b));
        let after = read_geom(&mut rp, "read", "run_f");
        assert!(
            after[2] > rr0[2] * 4.0 && after[4] == 0.0 && after[5] == 0.0,
            "rr0={rr0:?} after={after:?}"
        );
    }
}
