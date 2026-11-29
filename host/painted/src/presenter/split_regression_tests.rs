use super::*;
use exact_runner::Value;

pub(super) fn act(p: &mut Presenter<()>, name: &str, args: Vec<Value>) {
    let receipt = p.host.runner_mut().act(name, args).unwrap();
    let at_ms = p.host.now();
    assert_eq!(
        p.host
            .commit(&[exact_runner::Timed { at_ms, receipt }], None),
        None
    );
    assert_eq!(p.after_commit(), None);
}

#[test]
fn split_refuses_a_content_box_percentage_width_once() {
    let source = APP
        .replace("SPLIT", "")
        .replace("position=\"absolute\" inset=0", "width=\"100%\" height=800");
    let mut p = boot_source(1200., &source);
    let home = id(&p, "route-home");
    for width in [1200., 1400., 1000.] {
        assert_eq!(p.resize(width, 800.), None);
        for _ in 0..4 {
            let stamp = p.host.kernel().layout_stamp();
            p.sync_split();
            assert_eq!(p.host.kernel().layout_stamp(), stamp);
            assert_eq!(p.after_commit(), None);
            assert!(state(&mut p).is_null());
            assert_eq!(cover(&p, home), None);
            assert_eq!(p.host.kernel().node(home).unwrap().frame.width, width);
        }
    }
    let logs = p.host.agent(r#"{"op":"logs"}"#);
    assert_eq!(logs.matches("cannot narrow").count(), 1, "{logs}");
}

#[test]
fn split_parent_scroll_moves_runner_frames_and_point_reads_with_paint() {
    let source = APP.replace("SPLIT", "")
        .replace("main navigationKey", "main overflow=\"auto\" testId=\"parent\" navigationKey")
        .replace("  state value", "  state bounds = []\n  state found = \"\"\n  action probe(x: number, y: number)\n    bounds = [frame(\"editor\").x, frame(\"editor\").y]\n    found = match elementFromPoint(x, y) { case some(id) => id, case none => \"none\" }\n  state value")
        .replace("input value=", "input id=\"editor\" value=") + "      box position=\"absolute\" top=1200 width=1 height=1\n";
    let mut p = boot_source(1200., &source);
    tap(&mut p, "a");
    let parent = id(&p, "parent");
    let field = id(&p, "field-item");
    let before = p.box_of(field).unwrap().rect;
    p.wheel(parent, 0., 100.).unwrap();
    assert_eq!(p.scroll_of(parent).1, 100.);
    let painted = p.box_of(field).unwrap().rect;
    assert_eq!(painted.1, before.1 - 100.);
    let receipt = p
        .host
        .runner_mut()
        .act(
            "probe",
            vec![
                Value::Number(painted.0 as f64 + 4.),
                Value::Number(painted.1 as f64 + 4.),
            ],
        )
        .unwrap();
    assert_eq!(
        p.host.runner().slot("bounds"),
        Some(&Value::list(vec![
            Value::Number(painted.0 as f64),
            Value::Number(painted.1 as f64)
        ]))
    );
    assert_eq!(p.host.runner().slot("found"), Some(&Value::str("editor")));
    assert!(!receipt.layout_invalidated);
}

#[test]
fn split_parent_scroll_moves_a_detail_lists_reorder_clip() {
    let source = APP.replace("SPLIT", "")
        .replace("main navigationKey", "main overflow=\"auto\" testId=\"parent\" navigationKey")
        .replace(
            "            input value=value change=change testId=`field-${e.name}`",
            "            box height=600 flex-shrink=0\n            list height=200 flex-shrink=0 testId=`dlist-${e.name}`\n              box height=40\n                text \"Row\"",
        ) + "      box position=\"absolute\" top=1200 width=1 height=1\n";
    let mut p = boot_source(1200., &source);
    tap(&mut p, "a");
    let parent = id(&p, "parent");
    let list = id(&p, "dlist-item");
    let key = p.host.kernel().node(list).unwrap().key;
    p.wheel(parent, 0., 100.).unwrap();
    assert_eq!(p.scroll_of(parent).1, 100.);
    let painted = p.box_of(list).unwrap().rect;
    let (_, clip, _) = p.list_port(key).unwrap();
    // The pane ends at 800 - 100 in the viewport once its parent scrolled.
    assert_eq!(clip.1, painted.1);
    assert_eq!(clip.1 + clip.3, 700.);
}

#[test]
fn split_fullscreen_background_keeps_both_panes_visible_and_inert() {
    for (presentation, background, hidden) in [
        ("modal", "", false),
        ("fullscreen", "", true),
        ("fullscreen", "background-color=\"transparent\"", false),
        (
            "fullscreen",
            "background-color=\"rgba(0, 0, 0, 0.5)\"",
            false,
        ),
        (
            "fullscreen",
            "background-image=\"linear-gradient(transparent, transparent)\"",
            false,
        ),
    ] {
        let mut p = boot_source(
            1200.,
            &APP.replace("SPLIT", "")
                .replace("\"modal\"", &format!("\"{presentation}\""))
                .replace(
                    "position=\"absolute\"",
                    &format!("{background} position=\"absolute\""),
                ),
        );
        tap(&mut p, "a");
        tap(&mut p, "sheet-item");
        let row = id(&p, "a");
        for name in ["a", "field-item"] {
            let node = id(&p, name);
            assert_eq!(
                p.host.route_visibility(node),
                (hidden, true),
                "{background}"
            );
            assert_eq!(p.box_of(node).is_none(), hidden);
        }
        assert!(p.host.runner().inactive(row));
        tap(&mut p, "close");
        assert_eq!(p.host.route_visibility(row), (false, false));
    }
}

#[test]
fn split_scroller_accessibility_stops_at_the_list_column() {
    let source = APP.replace("SPLIT", "")
        .replace("position=\"absolute\" inset=0", "position=\"absolute\" inset=0 overflow=\"auto\"")
        .replace("            box navigationSplit", "            box width=1000 height=1200 flex-shrink=0 aria-label=\"overflow\" role=\"region\"\n            box navigationSplit");
    let mut p = boot_source(1200., &source);
    let home = id(&p, "route-home");
    let nodes = p.access_tree().0;
    let port = nodes.iter().find(|n| n.view == home).unwrap();
    assert_eq!(port.role, access::role::SCROLLER);
    assert_eq!(port.rect[0] + port.rect[2], 320.);
    let child = nodes.iter().find(|n| n.name == "overflow").unwrap();
    assert_eq!(child.rect[0] + child.rect[2], 320.);
}

#[test]
fn split_detail_text_damages_only_the_pane() {
    let source = APP.replace("SPLIT", "")
        .replace("position=\"absolute\" inset=0", "position=\"absolute\" inset=0 overflow-y=\"auto\"")
        .replace("list testId=", "list min-height=1200 flex-shrink=0 testId=")
        .replace(
            "            input value=value change=change",
            "            text value width=250 height=40 flex-shrink=0\n            box height=1200 flex-shrink=0",
        );
    for scrollbar in [None, Some(true), Some(false)] {
        let mut p = boot_source(1200., &source);
        if let Some(auto_hide) = scrollbar {
            p.set_scrollbars(auto_hide);
        }
        tap(&mut p, "a");
        p.pointer = None;
        p.blur();
        p.frame();
        if scrollbar.is_some() {
            let bars = &p.brush.scrollbars.bars;
            assert!(bars.iter().any(|b| b.id == split(&p).root));
            assert!(bars.iter().any(|b| Some(b.id) == split(&p).detail));
        }
        act(&mut p, "change", vec![Value::str("A changed detail")]);
        let partial = p.frame();
        let damage = p.damage_rects().to_vec();
        assert!(!damage.is_empty(), "scrollbars: {scrollbar:?}");
        assert!(
            damage
                .iter()
                .all(|&(x, _, w, _)| x >= 321. && x + w <= 1200.),
            "{damage:?}"
        );
        p.brush.colors_changed();
        p.dirty = true;
        assert_eq!(
            partial.data(),
            p.frame().data(),
            "partial repaint matches a full repaint; scrollbars: {scrollbar:?}"
        );
    }
}

#[test]
fn split_detail_text_damage_includes_resized_and_removed_scrollbars() {
    let source = APP
        .replace("SPLIT", "")
        .replace(
            "position=\"absolute\" inset=0",
            "position=\"absolute\" inset=0 overflow-y=\"auto\"",
        )
        .replace(
            "            input value=value change=change",
            "            text value width=250 overflow=\"hidden\" flex-shrink=0",
        );
    for auto_hide in [false, true] {
        let mut p = boot_source(1200., &source);
        p.set_scrollbars(auto_hide);
        tap(&mut p, "a");
        p.pointer = None;
        p.blur();
        let paragraph = "A long paragraph that wraps across many lines. ";
        act(&mut p, "change", vec![Value::str(&paragraph.repeat(60))]);
        p.frame();
        let detail = split(&p).detail.unwrap();
        let thumb = |p: &Presenter<()>| {
            p.brush
                .scrollbars
                .bars
                .iter()
                .find(|b| b.id == detail && b.vertical)
                .map(|b| b.thumb)
        };
        assert!(thumb(&p).is_some());
        for repeats in [120, 30, 1] {
            let before = thumb(&p);
            act(
                &mut p,
                "change",
                vec![Value::str(&paragraph.repeat(repeats))],
            );
            let partial = p.frame();
            assert_ne!(thumb(&p), before, "repeats={repeats}");
            let damage = p.damage_rects().to_vec();
            assert!(!damage.is_empty());
            assert!(
                damage
                    .iter()
                    .all(|&(x, _, w, _)| x >= 321. && x + w <= 1200.),
                "{damage:?}"
            );
            p.brush.colors_changed();
            p.dirty = true;
            assert!(
                partial.data() == p.frame().data(),
                "auto_hide={auto_hide}, repeats={repeats}"
            );
        }
        assert!(thumb(&p).is_none());
    }
}

/// A thumb outside the changed pane appears, disappears or changes width when
/// the scrollbar policy or the hovered pane changes; the next frame repaints whole.
#[test]
fn split_scrollbar_policy_and_hover_changes_repaint_both_panes() {
    let source = APP
        .replace("SPLIT", "")
        .replace(
            "position=\"absolute\" inset=0",
            "position=\"absolute\" inset=0 overflow-y=\"auto\"",
        )
        .replace("list testId=", "list min-height=1200 flex-shrink=0 testId=")
        .replace(
            "            input value=value change=change",
            "            text value width=250 height=40 flex-shrink=0\n            box height=1200 flex-shrink=0",
        );
    let (list, detail) = (Some((100., 300.)), Some((800., 300.)));
    // (policy and hover before, policy and hover after the text change)
    let cases = [
        ((Some(false), None), (Some(true), None)),
        ((None, None), (Some(false), None)),
        ((None, None), (Some(true), list)),
        ((Some(true), list), (Some(true), detail)),
        ((Some(true), detail), (Some(true), list)),
        ((Some(true), list), (Some(true), None)),
    ];
    for (before, after) in cases {
        let mut p = boot_source(1200., &source);
        tap(&mut p, "a");
        p.pointer = None;
        p.blur();
        for (step, (policy, hover)) in [before, after].into_iter().enumerate() {
            if let Some(auto_hide) = policy {
                p.set_scrollbars(auto_hide);
            }
            p.hover_point = hover;
            p.refresh_scrollbar_hover();
            if step == 1 {
                act(&mut p, "change", vec![Value::str("A changed detail")]);
            }
            let painted = p.frame();
            if step == 0 {
                continue;
            }
            p.brush.colors_changed();
            p.dirty = true;
            assert!(
                painted.data() == p.frame().data(),
                "{before:?} -> {after:?}: partial repaint matches a full repaint"
            );
        }
    }
}

#[test]
fn text_in_a_sheet_stack_repaints_the_whole_frame_with_a_split_active() {
    let source = APP
        .replace("SPLIT", "")
        .replace(
            "    sheet \"/sheet\"",
            "    sheet \"/sheet\"\n      sheetDetail \"/sheet/detail\"",
        )
        .replace(
            "  state value",
            "  action sheetDetail\n    nav = push(nav, \"/sheet/detail\")\n  state value",
        )
        .replace(
            "position=\"absolute\" inset=0",
            "position=\"absolute\" inset=0 overflow-y=\"auto\"",
        )
        .replace(
            "            input value=value change=change",
            "            text value width=250 overflow=\"hidden\" flex-shrink=0",
        )
        .replace(
            "              text \"Close\"",
            r#"              text "Close"
            text value width=250 overflow="hidden" flex-shrink=0
            button press=sheetDetail testId="sheet-detail"
              text "Detail"
          if e.name == "sheetDetail"
            text value width=250 overflow="hidden" flex-shrink=0"#,
        );
    for (pushed, scrollbar) in [false, true]
        .into_iter()
        .flat_map(|pushed| [None, Some(false), Some(true)].map(|scrollbar| (pushed, scrollbar)))
    {
        let mut p = boot_source(1200., &source);
        if let Some(auto_hide) = scrollbar {
            p.set_scrollbars(auto_hide);
        }
        act(&mut p, "open", vec![Value::str("a")]);
        act(&mut p, "sheet", vec![]);
        if pushed {
            act(&mut p, "sheetDetail", vec![]);
        }
        p.pointer = None;
        p.blur();
        p.hover_point = Some((1100., 200.));
        let route = id(
            &p,
            if pushed {
                "route-sheetDetail"
            } else {
                "route-sheet"
            },
        );
        assert_eq!(p.host.kernel().host_block(route).is_some(), pushed);
        assert!(!split(&p).block(route));
        let paragraph = "A long paragraph that wraps across many lines. ";
        act(&mut p, "change", vec![Value::str(&paragraph.repeat(60))]);
        p.frame();
        let thumb = |p: &Presenter<()>| {
            p.brush
                .scrollbars
                .bars
                .iter()
                .find(|b| b.id == route && b.vertical)
                .map(|b| b.thumb)
        };
        assert_eq!(thumb(&p).is_some(), scrollbar.is_some());
        for repeats in [120, 30, 1] {
            let before = thumb(&p);
            act(
                &mut p,
                "change",
                vec![Value::str(&paragraph.repeat(repeats))],
            );
            let updated = p.frame();
            if scrollbar.is_some() {
                assert_ne!(thumb(&p), before, "repeats={repeats}");
            }
            assert!(p.damage_rects().is_empty());
            p.brush.colors_changed();
            p.dirty = true;
            assert!(
                updated.data() == p.frame().data(),
                "pushed={pushed}, scrollbars={scrollbar:?}, repeats={repeats}"
            );
        }
        assert!(thumb(&p).is_none());
    }
}

#[test]
fn split_detail_labels_inline_and_overflowing_text_repaint_whole() {
    for label in [
        "button width=250 height=40\n              text value",
        "text width=250 height=40\n              text \"Value: \"\n              text value font-weight=700",
        "text value width=40 height=20 white-space=\"nowrap\"",
    ] {
        let source = APP.replace("SPLIT", "").replace(
            "            input value=value change=change",
            &format!("            {label}"),
        );
        let mut p = boot_source(1200., &source);
        tap(&mut p, "a");
        p.pointer = None;
        p.blur();
        p.frame();
        act(&mut p, "change", vec![Value::str("A changed detail")]);
        let partial = p.frame();
        p.brush.colors_changed();
        p.dirty = true;
        assert!(partial.data() == p.frame().data(), "{label}");
    }
}

#[test]
fn split_back_comes_from_its_own_navigation_ancestor() {
    let source = APP.replace("SPLIT", "")
        .replace("  view\n    main", "  view\n    column navigationBack=\"other-back\"\n      text \"Other navigator\"\n    main")
        .replace("            header", "            button id=\"other-back\" press=back testId=\"wrong-back\"\n              text \"Other Back\"\n            header");
    let source = source
        .replace(" navigate=follow", "")
        .replace(" navigationBack=\"back\"", " testId=\"navigator\"");
    let (head, body) = source.split_once("  view\n").unwrap();
    let source = format!(
        "{head}  view\n    box width=\"100%\" height=\"100%\"\n{}",
        body.lines()
            .map(|line| format!("  {line}\n"))
            .collect::<String>()
    );
    let mut p = boot_source(1200., &source);
    // Contract admits one navigation root; this host containment case
    // constructs a second through the kernel's property operations.
    p.host.apply_test_ops(&[exact_kernel::Op::SetProp {
        id: id(&p, "navigator"),
        prop: PropId::NavigationBack,
        value: exact_kernel::PropValue::Str("back".into()),
    }]);
    assert_eq!(p.host.commit(&[], None), None);
    // Select the second navigator's stack, as a shell can do for its active container.
    let home = id(&p, "route-home");
    p.host.navigation.stack = Some(vec![home]);
    assert_eq!(p.after_commit(), None);
    act(&mut p, "open", vec![Value::str("a")]);
    let item = id(&p, "route-item");
    p.host.navigation.stack = Some(vec![home, item]);
    assert_eq!(p.after_commit(), None);
    assert_eq!(cover(&p, id(&p, "back-item")), Some(HostCover::Whole));
    assert_eq!(cover(&p, id(&p, "wrong-back")), None);
}

#[test]
fn split_recycled_action_row_forgets_the_previous_selection() {
    let items = (0..200)
        .map(|n| format!("\"{n}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let mut source = APP.replace("SPLIT", "").replace(
        "  state value",
        &format!("  state items = [{items}]\n  state value"),
    );
    let start = source.find("            list testId").unwrap();
    let end = source[start..]
        .find("            box navigationSplit")
        .unwrap()
        + start;
    source.replace_range(start..end, "            list virtualized=true height=240 estimated-item-height=48 testId=\"rows\"\n              for x in items key=x\n                box press=open(x) height=48 testId=`row-${x}`\n                  text x\n");
    let mut p = boot_source(1200., &source);
    p.host.runner_mut().set_row_reuse(true);
    assert_eq!(p.settle_collections(), None);
    tap(&mut p, "row-0");
    let selected = id(&p, "row-0");
    let key = p.host.kernel().node(selected).unwrap().key;
    assert_eq!(split(&p).row, Some(selected));
    let list = id(&p, "rows");
    for top in [1000., 2000.] {
        p.scroll_to(list, (0., top)).unwrap();
        assert_eq!(p.settle_collections(), None);
    }
    let reused = p.host.kernel().node_by_key(key).unwrap();
    assert_ne!(reused.props.str(PropId::TestId), Some("row-0"));
    assert_eq!(split(&p).row, None);
    assert!(split(&p).detail.is_some());
}

#[test]
fn split_row_renewed_before_its_press_commits_is_not_selected() {
    // A staged renewal: the press is captured, its row renewed as the host's
    // commit processing renews a row the runner recycles (`State::renewed`),
    // then the route its own commit opened is credited without the row.
    let mut p = boot(1200., "");
    let row = id(&p, "a");
    let receipt = p.capture_split_row(row);
    assert!(receipt.is_some());
    let key = p.host.kernel().node(row).unwrap().key;
    let mut state = std::mem::take(&mut p.host.navigation.split);
    state.renewed(p.host.kernel(), &[key]);
    p.host.navigation.split = state;
    let at = p.host.now();
    assert_eq!(
        p.host.dispatch_at_with(row, Event::Press, at, receipt),
        None
    );
    assert_eq!(p.after_commit(), None);
    let item = id(&p, "route-item");
    assert!(p.host.navigation.split.actions[&item].row.is_none());
    assert_eq!(split(&p).base, Some(item));
    assert_eq!(split(&p).row, None);
}

#[test]
fn split_detail_menu_and_alert_anchor_and_block_underlying_presses() {
    let source = APP.replace("SPLIT", "")
        .replace("  state value", "  state presses = 0\n  action poke\n    presses = presses + 1\n  action ask\n    showModal(\"confirm\")\n  state value")
        .replace("            input value=value change=change", "            button popovertarget=\"menu\" testId=\"menu-open\" width=80 height=40\n              text \"Menu\"\n            button press=ask testId=\"ask\" width=80 height=40\n              text \"Ask\"\n            button press=poke testId=\"poke\" width=80 height=40\n              text \"Poke\"\n            input value=value change=change") + r#"      column id="menu" popover="auto" role="menu"
        button press=poke popovertarget="menu" popovertargetaction="hide"
          text "Poke"
      dialog id="confirm" role="alertdialog" aria-label="Confirm"
        text "Continue?"
        button commandfor="confirm" command="close"
          text "Cancel"
"#;
    let mut p = boot_source(1200., &source);
    p.serve_overlays();
    tap(&mut p, "a");
    let list_point = p.box_of(id(&p, "b")).unwrap().center();
    let pane_point = p.box_of(id(&p, "poke")).unwrap().center();
    let anchor = p.box_of(id(&p, "menu-open")).unwrap().rect;
    let click = |p: &mut Presenter<()>, (x, y)| {
        p.pointer_down(x, y, p.host.now() + 1.).unwrap();
        p.pointer_up(x, y, p.host.now() + 1.).unwrap();
    };
    for point in [list_point, pane_point] {
        tap(&mut p, "menu-open");
        let menu = p.surface().unwrap();
        assert_eq!(menu.kind, top::SurfaceKind::Menu);
        p.frame();
        let frame = p.brush.top_surface.as_ref().unwrap().rect;
        assert!(frame.0 >= anchor.0, "{frame:?}");
        assert!(frame.1 >= anchor.1 + anchor.3, "{frame:?}");
        click(&mut p, point);
        assert!(p.surface().is_none());
        assert_eq!(split(&p).row, Some(id(&p, "a")));
        assert_eq!(p.host.runner().slot("presses"), Some(&Value::Number(0.)));
    }
    tap(&mut p, "ask");
    p.run_commands(|| ());
    assert_eq!(p.surface().unwrap().kind, top::SurfaceKind::Alert);
    for point in [list_point, pane_point] {
        click(&mut p, point);
    }
    assert!(p.surface().is_some());
    assert_eq!(split(&p).row, Some(id(&p, "a")));
    assert_eq!(p.host.runner().slot("presses"), Some(&Value::Number(0.)));
    assert!(p.system_back(p.host.now() + 1.));
    assert!(p.surface().is_none());
    tap(&mut p, "poke");
    assert_eq!(p.host.runner().slot("presses"), Some(&Value::Number(1.)));
    tap(&mut p, "b");
    assert_eq!(split(&p).row, Some(id(&p, "b")));
}

#[test]
fn split_list_padding_stays_inside_the_column() {
    let source = APP.replace("SPLIT", "").replace(
        "testId=`route-${e.name}`",
        "testId=`route-${e.name}` padding=16 border-width=2 border-style=\"solid\"",
    );
    let mut p = boot_source(1200., &source);
    let home = id(&p, "route-home");
    for _ in 0..3 {
        p.sync_split();
        assert_eq!(cover(&p, home), Some(HostCover::Edges([0., 880., 0., 0.])));
        let rows = p.host.kernel().node(id(&p, "rows")).unwrap().frame;
        assert_eq!((rows.x, rows.x + rows.width), (18., 302.));
    }
    assert!(!state(&mut p).is_null());
}

#[test]
fn split_base_outlives_its_row() {
    let source = APP
        .replace("SPLIT", "")
        .replace(
            "  state value",
            "  state showB = true\n  action hideB\n    showB = false\n  state value",
        )
        .replace(
            "              button press=open(\"b\") height=48 testId=\"b\"\n                text \"Beta\"",
            "              if showB\n                button press=open(\"b\") height=48 testId=\"b\"\n                  text \"Beta\"",
        );
    let mut p = boot_source(1200., &source);
    tap(&mut p, "a");
    tap(&mut p, "deeper-item");
    tap(&mut p, "b");
    let b = split(&p).detail.unwrap();
    assert_eq!(split(&p).base, Some(b));
    assert_eq!(split(&p).row, Some(id(&p, "b")));
    act(&mut p, "hideB", vec![]);
    assert_eq!(split(&p).detail, Some(b));
    assert_eq!(
        split(&p).base,
        Some(b),
        "B stays the pane's base without its row"
    );
    assert_eq!(split(&p).row, None);
    let k = p.host.kernel();
    assert!(p
        .host
        .navigation
        .split
        .covers
        .values()
        .any(|(id, cover)| { *cover == HostCover::Whole && within(k, *id, b) }));
}

#[test]
fn split_column_bounds_runner_hits_and_observations_without_rescaling_frames() {
    let source = APP.replace("SPLIT", "")
        .replace("  state value", r#"  state bounds = []
  state found = ""
  action probe(x: number, y: number)
    bounds = [frame("overflow").x, frame("overflow").width]
    found = match elementFromPoint(x, y) { case some(id) => id, case none => "none" }
  action seen(e: IntersectionObserverEntry)
    value = `${e.intersectionRatio}`
  state value"#)
        .replace("            box navigationSplit", r#"            box id="overflow" testId="overflow" position="absolute" top=300 left=300 width=100 height=40 intersect=seen aria-label="Overflow" role="region"
            box id="outside" testId="outside" position="absolute" top=400 left=400 width=100 height=40 intersect=seen aria-label="Outside" role="region"
            box navigationSplit"#);
    let source = source.replace(
        "            box navigationSplit=\"placeholder\" testId=\"empty\"\n              text \"Choose an item\"\n",
        "",
    );
    let mut p = boot_source(1200., &source);
    for (i, width) in [1200., 800., 1000.].into_iter().enumerate() {
        assert_eq!(p.resize(width, 800.), None);
        let wide = width >= THRESHOLD;
        let overflow = id(&p, "overflow");
        let outside = id(&p, "outside");
        let painted = p.box_of(overflow).unwrap();
        assert_eq!(painted.rect, (300., 300., 100., 40.));
        act(
            &mut p,
            "probe",
            vec![Value::Number(350.), Value::Number(320.)],
        );
        assert_eq!(
            p.host.runner().slot("bounds"),
            Some(&Value::list(vec![Value::Number(300.), Value::Number(100.)]))
        );
        assert_eq!(
            p.host.runner().slot("found") == Some(&Value::str("overflow")),
            !wide
        );
        assert_eq!(p.hit(350., 320.) == Some(overflow), !wide);
        let access = p.access_tree().0;
        let accessible = access.iter().find(|n| n.view == overflow).unwrap();
        assert_eq!(accessible.rect[2], if wide { 20. } else { 100. });
        // Equivalent margins start a fresh observation after a ratio-only resize.
        p.host
            .apply_test_ops(&[overflow, outside].map(|id| exact_kernel::Op::SetProp {
                id,
                prop: PropId::IntersectMargin,
                value: exact_kernel::PropValue::Str("0px ".repeat(i + 2).into()),
            }));
        let observed = p.host.runner_mut().intersect_due();
        for (view, inside, ratio) in [
            (overflow, true, if wide { 0.2 } else { 1. }),
            (outside, !wide, if wide { 0. } else { 1. }),
        ] {
            let entry = observed.iter().find(|e| e.view == view).unwrap();
            assert_eq!(
                (entry.is_intersecting, entry.intersection_ratio),
                (inside, ratio)
            );
        }
    }
}

#[test]
fn split_retains_an_empty_list_across_its_remount() {
    let source = APP.replace(
        "  state value",
        r#"  state showList = true
  state showRows = true
  action empty
    showRows = false
  action show(show: bool)
    showList = show
  state value"#,
    );
    let start = source.find("            list testId").unwrap();
    let end = source[start..]
        .find("            box navigationSplit")
        .unwrap()
        + start;
    let source = format!(
        "{}{}{}",
        &source[..start],
        r#"            if showList
              list testId="rows"
                if showRows
                  button press=open("a") height=48 testId="a"
                    text "Alpha"
            else
              list testId="other-rows"
                text "A different empty list"
"#,
        &source[end..]
    );
    for width in ["", "280"] {
        // Unsaid, only the rule's list splits the stack: a placeholder box would ask for the split (LLP 1127 D1)
        let source = match width {
            "" => source.replace("box navigationSplit=\"placeholder\"", "box"),
            _ => source.clone(),
        };
        let mut p = boot_source(1200., &source.replace("SPLIT", width));
        let old_list = id(&p, "rows");
        act(&mut p, "empty", vec![]);
        assert_eq!(split(&p).list, Some(old_list));
        act(&mut p, "show", vec![Value::Bool(false)]);
        assert!(p.host.kernel().node(old_list).is_none());
        if width.is_empty() {
            assert!(state(&mut p).is_null());
        } else {
            assert_eq!(split(&p).list, None, "another empty list inherits no split");
        }
        act(&mut p, "show", vec![Value::Bool(true)]);
        let new_list = id(&p, "rows");
        assert_ne!(old_list, new_list);
        assert_eq!(
            state(&mut p)["listWidth"],
            if width.is_empty() { 320. } else { 280. }
        );
        assert_eq!(split(&p).list, Some(new_list));
    }
}

#[test]
fn a_scrollable_split_list_reports_enter_and_leave_across_the_threshold() {
    let source = APP.replace("SPLIT", "")
        .replace("position=\"absolute\" inset=0", "position=\"absolute\" inset=0 overflow-y=\"auto\"")
        .replace("  state value", r#"  state inside = false
  state ratio = 0
  state observations = 0
  action seen(e: IntersectionObserverEntry)
    inside = e.isIntersecting
    ratio = e.intersectionRatio
    observations = observations + 1
  state value"#)
        .replace("            box navigationSplit", r#"            box id="outside" testId="outside" position="absolute" top=400 left=400 width=100 height=40 intersect=seen
            box navigationSplit"#);
    let mut p = boot_source(600., &source);
    assert_eq!(p.host.runner().slot("inside"), Some(&Value::Bool(true)));
    assert_eq!(p.host.runner().slot("ratio"), Some(&Value::Number(1.)));
    assert_eq!(
        p.host.runner().slot("observations"),
        Some(&Value::Number(1.))
    );
    for (i, width) in [1200., 600., 1200., 600.].into_iter().enumerate() {
        assert_eq!(p.resize(width, 800.), None);
        assert_eq!(
            p.host.runner().slot("inside"),
            Some(&Value::Bool(width < THRESHOLD))
        );
        assert_eq!(
            p.host.runner().slot("ratio"),
            Some(&Value::Number(if width < THRESHOLD { 1. } else { 0. }))
        );
        assert_eq!(
            p.host.runner().slot("observations"),
            Some(&Value::Number((i + 2) as f64))
        );
    }
}

/// [`APP`] split, its routes declaring an entrance and an exit, the detail
/// red on a white list.
fn sliding() -> String {
    let motion = r#"keyframes enter
  from translate="50% 0"
keyframes leave
  to translate="-100% 0"
style Slides
  ::view-transition-new
    animation="enter 400ms linear both"
  ::view-transition-old
    animation="leave 400ms linear both"
component App"#;
    APP.replace("SPLIT", "")
        .replace("component App", motion)
        .replace(
            "testId=`route-${e.name}`",
            "class=Slides background-color=(e.name == \"home\" ? \"#ffffff\" : \"#ff0000\") testId=`route-${e.name}`",
        )
}

fn after(p: &mut Presenter<()>, ms: f64) {
    let now = p.host.now() + ms;
    p.tick(now);
    p.frame();
}

/// A detail pushed into a split view's pane plays its entrance there, and
/// one popped plays its exit from where it stood, clipped to the pane.
#[test]
fn a_split_detail_plays_its_motion_in_its_pane() {
    let mut p = boot_source(1200., &sliding());
    after(&mut p, 16.);
    tap(&mut p, "a");
    after(&mut p, 0.);
    after(&mut p, 200.);
    let pane = split(&p).pane();
    let x = |p: &mut Presenter<()>| {
        let deeper = id(p, "deeper-item");
        p.box_of(deeper).unwrap().rect.0
    };
    let entering = x(&mut p);
    assert!(
        entering > pane.0 + pane.2 * 0.2,
        "entering: {entering}, {pane:?}"
    );
    after(&mut p, 400.);
    let rest = x(&mut p);
    assert!(rest < pane.0 + 10., "at rest: {rest}, {pane:?}");
    assert!(p.system_back(p.host.now() + 1.));
    p.run_commands(|| ());
    after(&mut p, 0.);
    after(&mut p, 200.);
    assert!(p.host.kernel().find_by_test_id("deeper-item").is_empty());
    let frame = p.frame();
    let y = (pane.1 + pane.3 / 2.) as u32;
    let red = |x: f32| {
        let px = frame.pixel(x as u32, y).unwrap();
        px.red() > 200 && px.green() < 60
    };
    assert!(
        red(pane.0 + pane.2 * 0.25),
        "the leaving detail, in its pane"
    );
    assert!(!red(pane.0 + pane.2 * 0.75), "half of it gone");
    assert!(!red(pane.0 - DIVIDER - 20.), "none of it over the list");
}

#[test]
fn a_refused_split_is_tried_again_for_another_column_width() {
    // A root that cannot narrow below 400 px refuses the default 320 px column, and takes a 400 px one once asked
    let source = APP
        .replace("\"SPLIT\"", "column")
        .replace(
            "  state value = \"\"",
            "  state value = \"\"\n  state column = \"split\"",
        )
        .replace(
            "  action back\n",
            "  action widen\n    column = \"400\"\n  action back\n",
        )
        .replace(
            "position=\"absolute\" inset=0 testId",
            "position=\"absolute\" inset=0 min-width=400 testId",
        );
    let mut p = boot_source(1200., &source);
    p.sync_split();
    assert!(state(&mut p).is_null());
    act(&mut p, "widen", vec![]);
    p.sync_split();
    assert!(!state(&mut p).is_null());
}

#[test]
fn a_split_refused_for_several_columns_tries_each_once() {
    // A root that cannot narrow below 400 px refuses the default 320 px column and a 250 px one; asked for either
    // again, it lays out no more than any commit does
    let source = APP
        .replace("\"SPLIT\"", "column")
        .replace(
            "  state value = \"\"",
            "  state value = \"\"\n  state column = \"split\"",
        )
        .replace(
            "  action back\n",
            "  action narrower\n    column = \"250\"\n  action default\n    column = \"split\"\n  action back\n",
        )
        .replace(
            "position=\"absolute\" inset=0 testId",
            "position=\"absolute\" inset=0 min-width=400 testId",
        );
    let mut p = boot_source(1200., &source);
    p.sync_split();
    assert!(state(&mut p).is_null());
    // A trial lays the split out and rolls it back, two layouts more than the request's own
    let passes = |p: &Presenter<()>| p.host.kernel().layout_stamp().2;
    let before = passes(&p);
    act(&mut p, "narrower", vec![]);
    p.sync_split();
    let tried = passes(&p) - before;
    assert!(state(&mut p).is_null());
    let before = passes(&p);
    act(&mut p, "default", vec![]);
    p.sync_split();
    let back = passes(&p) - before;
    assert!(back < tried, "the refused 320 px column is not tried again");
    assert!(state(&mut p).is_null());
    let before = passes(&p);
    act(&mut p, "narrower", vec![]);
    p.sync_split();
    assert_eq!(passes(&p) - before, back, "nor the refused 250 px one");
    assert!(state(&mut p).is_null());
}

#[test]
fn a_refused_split_is_tried_again_once_the_viewport_its_lengths_resolve_against_changes() {
    // A root whose minimum is 30% of the viewport cannot narrow to the 320 px column against a 1200 px viewport, and
    // can against a 1000 px one, though its 1000 px container and its style stay the same: first the layout viewport
    // narrows, then, the layout viewport 1200 px again, the window a host sets apart from it (`Env.screen`), which
    // viewport lengths read where it is set
    let source = APP
        .replace("\"SPLIT\"", "\"split\"")
        .replace(
            "navigate=follow width=\"100%\"",
            "navigate=follow width=1000",
        )
        .replace(
            "position=\"absolute\" inset=0 testId",
            "position=\"absolute\" inset=0 min-width=\"30vw\" testId",
        );
    let mut p = boot_source(1200., &source);
    p.sync_split();
    assert!(state(&mut p).is_null());
    assert_eq!(p.resize(1000., 800.), None);
    p.sync_split();
    assert!(!state(&mut p).is_null(), "the layout viewport narrowed");
    let window = |p: &mut Presenter<()>, width: f32| {
        let env = p.host.kernel().env();
        let env = env.with_screen(Some((width, env.viewport_height)));
        assert_eq!(
            p.host.runner_mut().kernel_mut().set_env(env).map(|_| ()),
            Ok(())
        );
        assert!(p.host.layout().is_ok());
    };
    assert_eq!(p.resize(1200., 800.), None);
    p.sync_split();
    assert!(
        state(&mut p).is_null(),
        "back at 1200 px, the refusal kept at boot stands"
    );
    window(&mut p, 1150.);
    p.sync_split();
    assert!(state(&mut p).is_null(), "a 1150 px window refuses it");
    window(&mut p, 1000.);
    p.sync_split();
    assert!(
        !state(&mut p).is_null(),
        "a 1000 px window, narrower than the layout viewport"
    );
}

#[test]
fn a_shown_split_is_not_laid_out_again_for_a_resize_it_does_not_read() {
    // A split shown in a fixed 1000 px container reads nothing a window resize moves: once the page is laid out for
    // the new window, the split's sync lays out nothing more, as what a refusal is kept against is not part of it
    let source = APP.replace("\"SPLIT\"", "\"split\"").replace(
        "navigate=follow width=\"100%\"",
        "navigate=follow width=1000",
    );
    let mut p = boot_source(1200., &source);
    p.sync_split();
    assert!(!state(&mut p).is_null());
    assert_eq!(p.host.resize(1100., 800.), None);
    let before = p.host.kernel().layout_stamp().2;
    p.sync_split();
    assert_eq!(p.host.kernel().layout_stamp().2, before);
    assert!(!state(&mut p).is_null());
}
