//! A drag's position while it hovers (LLP 1094.000 D18): `dragover` at the
//! painted presenter's frame.
use super::tests::{booted, frame_at, log, text};
use super::*;

/// A list that logs where a drag is over it (LLP 1094.000 D18): its
/// offsets, its point from the viewport and the answer for it, with a
/// nested node of its own that takes drops, and a node below that hears
/// `dragover` alone.
fn hover_list() -> Presenter<()> {
    booted(
        r#"component App
  state log = ""
  action listed(e: DragEvent)
    log = `${log}list ${e.offsetX},${e.offsetY},${e.clientX},${e.clientY},${e.dropEffect};`
  action plained(e: DragEvent)
    log = `${log}plain ${e.offsetY},${e.dropEffect}${e.shiftKey ? ",shift" : ""};`
  action took(e: DragEvent)
    log = `${log}drop;`
  action nested(e: DragEvent)
    log = `${log}nested;`
  view
    column width=300 height=200
      column testId="list" width=300 height=120 dragover=listed drop=took
        box testId="nested" width=100 height=40 drop=nested
      column testId="plain" width=300 height=80 dragover=plained
"#,
    )
}

#[test]
fn a_node_hears_where_a_drag_is_once_a_frame_and_only_when_it_changes() {
    let mut p = hover_list();
    let held = KeyModifiers::default();
    p.drag_over((150., 80.), held);
    assert_eq!(log(&p), "", "nothing before the frame");
    frame_at(&mut p, 16.);
    assert_eq!(log(&p), "list 150,80,150,80,copy;");
    // The same point again: nothing changed, nothing is sent
    p.drag_over((150., 80.), held);
    frame_at(&mut p, 32.);
    assert_eq!(log(&p), "list 150,80,150,80,copy;");
    // Two reports in one frame: the latest
    p.drag_over((150., 90.), held);
    p.drag_over((150., 100.), held);
    frame_at(&mut p, 48.);
    assert_eq!(
        log(&p),
        "list 150,80,150,80,copy;list 150,100,150,100,copy;"
    );
    // Over the nested node that takes drops, the list's answer is none
    p.drag_over((50., 20.), held);
    frame_at(&mut p, 64.);
    assert!(log(&p).ends_with("list 50,20,50,20,none;"), "{}", log(&p));
    // Below the list: the node that hears `dragover` alone joins the chain, at its own offsets
    p.drag_over((150., 150.), held);
    frame_at(&mut p, 80.);
    assert!(log(&p).ends_with("plain 30,none;"), "{}", log(&p));
    // A leave ends the visit: no later frame sends anything
    let before = log(&p);
    p.drag_left();
    frame_at(&mut p, 96.);
    assert_eq!(log(&p), before);
    // A modifier alone changes the record
    p.drag_over((150., 150.), held);
    frame_at(&mut p, 112.);
    let before = log(&p);
    let shift = KeyModifiers {
        shift: true,
        ..Default::default()
    };
    p.drag_over((150., 150.), shift);
    frame_at(&mut p, 128.);
    assert_eq!(&log(&p)[before.len()..], "plain 30,none,shift;");
}

#[test]
fn a_host_that_asks_again_at_the_same_point_owes_no_frame() {
    let mut p = hover_list();
    let held = KeyModifiers::default();
    p.drag_over((150., 80.), held);
    frame_at(&mut p, 16.);
    assert_eq!(log(&p), "list 150,80,150,80,copy;");
    // The handler's commit finds the drag again once, and then nothing moves
    frame_at(&mut p, 24.);
    assert!(!p.drag_needs_frame(), "a still drag asks for no frame");
    // Linux asks at each turn, Windows at each repeated `DragOver`: nothing moved, so nothing asks for a frame
    for _ in 0..3 {
        p.drag_over((150., 80.), held);
    }
    assert!(!p.drag_needs_frame(), "a still drag asks for no frame");
    // An offer that changes owes a look: a source that allows no copy answers none
    p.drag_offer(false, false);
    assert!(p.drag_needs_frame());
    frame_at(&mut p, 32.);
    assert_eq!(log(&p), "list 150,80,150,80,copy;list 150,80,150,80,none;");
}

#[test]
fn a_scroll_under_a_still_drag_finds_it_again_and_then_asks_for_nothing() {
    let mut p = booted(
        r#"component App
  state log = ""
  action moved(e: DragEvent)
    log = `${log}${e.offsetY};`
  view
    scroll testId="list" width=300 height=200 overflow-y="scroll"
      column width=300 height=600 dragover=moved
"#,
    );
    let list = {
        let kernel = p.host.kernel();
        kernel
            .node_by_key(kernel.find_by_test_id("list")[0])
            .unwrap()
            .id
    };
    p.frame();
    let held = KeyModifiers::default();
    p.drag_over((150., 100.), held);
    frame_at(&mut p, 16.);
    assert_eq!(log(&p), "100;");
    // A scroll the drag did not make (a key, the agent's `scroll`): the next frames find the drag again
    p.scroll_to(list, (0., 50.));
    for i in 2..=4 {
        frame_at(&mut p, 16. * f64::from(i));
    }
    assert_eq!(log(&p), "100;150;");
    assert!(!p.drag_needs_frame(), "nothing moves, nothing asks");
}

#[test]
fn the_agents_held_drag_is_found_again_after_a_commit() {
    let mut p = booted(
        r#"component App
  state top = 0
  state log = ""
  action lower
    top = 20
  action moved(e: DragEvent)
    log = `${log}${e.offsetY};`
  view
    column width=300 height=200
      button testId="go" press=lower height=20
        text "go"
      column testId="list" width=300 height=150 margin-top=top dragover=moved
"#,
    );
    let (go, list) = {
        let kernel = p.host.kernel();
        let id = |name| {
            kernel
                .node_by_key(kernel.find_by_test_id(name)[0])
                .unwrap()
                .id
        };
        (id("go"), id("list"))
    };
    p.frame();
    let request = serde_json::json!({"dragenter": [], "text": "Fuji", "at": [150, 80]});
    p.agent_drag(Some(list), &request).unwrap();
    assert_eq!(log(&p), "80;");
    p.tap(go).unwrap();
    for i in 1..=4 {
        frame_at(&mut p, 1000. + 16. * f64::from(i));
    }
    assert_eq!(log(&p), "80;60;", "the list moved down under the held drag");
}

#[test]
fn a_paused_drag_looks_no_more_until_it_is_reported_again() {
    let mut p = hover_list();
    let held = KeyModifiers::default();
    p.drag_over((150., 80.), held);
    frame_at(&mut p, 16.);
    assert_eq!(log(&p), "list 150,80,150,80,copy;");
    // Android's exit, which it ends on a later turn: no frame, no look
    p.drag_paused();
    assert!(!p.drag_needs_frame());
    p.drag_offer(true, true);
    frame_at(&mut p, 32.);
    assert_eq!(log(&p), "list 150,80,150,80,copy;");
    // Reported again at the same point: the visit went on, so the same record is not heard again
    p.drag_over((150., 80.), held);
    frame_at(&mut p, 48.);
    assert_eq!(log(&p), "list 150,80,150,80,copy;");
}

#[test]
fn the_look_goes_out_at_a_display_frame_only() {
    let mut p = hover_list();
    let held = KeyModifiers::default();
    p.drag_over((150., 80.), held);
    // The Canvas reader's input turns before the display's callback send nothing, however many there are
    p.reader_clock(10., true, false);
    p.drag_over((150., 90.), held);
    p.reader_clock(12., true, false);
    assert_eq!(log(&p), "");
    p.reader_clock(16., true, true);
    assert_eq!(log(&p), "list 150,90,150,90,copy;", "once, the latest");
}

#[test]
fn every_record_is_taken_before_any_crossing_handler_runs() {
    let mut p = booted(
        r#"component App
  state pad = 0
  state log = ""
  action innerIn(e: DragEvent)
    pad = 20
    log = `${log}inner ${e.offsetY};`
  action outerIn(e: DragEvent)
    log = `${log}outer ${e.offsetY};`
  view
    column width=300 height=200 padding-top=pad dragenter=outerIn
      box width=300 height=150 dragenter=innerIn
"#,
    );
    p.frame();
    p.drag_over((150., 80.), KeyModifiers::default());
    assert_eq!(
        log(&p),
        "inner 80;outer 80;",
        "the inner enter's padding moves nothing the outer heard"
    );
}

#[test]
fn the_agents_new_payload_ends_its_held_drag_first() {
    let mut p = booted(
        r#"component App
  state log = ""
  action entered(e: DragEvent)
    log = `${log}enter;`
  action left(e: DragEvent)
    log = `${log}leave;`
  view
    column testId="zone" width=300 height=200 dragenter=entered dragleave=left
"#,
    );
    let zone = {
        let kernel = p.host.kernel();
        kernel
            .node_by_key(kernel.find_by_test_id("zone")[0])
            .unwrap()
            .id
    };
    p.frame();
    let fuji = serde_json::json!({"dragenter": [], "text": "Fuji"});
    p.agent_drag(Some(zone), &fuji).unwrap();
    p.agent_drag(Some(zone), &fuji).unwrap();
    assert_eq!(log(&p), "enter;", "the same payload moves the held drag");
    p.agent_drag(
        Some(zone),
        &serde_json::json!({"dragenter": [], "text": "Rainier"}),
    )
    .unwrap();
    assert_eq!(log(&p), "enter;leave;enter;");
}

#[test]
fn a_release_sends_no_waiting_dragover() {
    let mut p = hover_list();
    let held = KeyModifiers::default();
    p.drag_over((150., 80.), held);
    let id = p
        .drop_released((150., 80.), held)
        .expect("the list takes the drop");
    frame_at(&mut p, 16.);
    assert_eq!(log(&p), "", "the release owes no `dragover`");
    p.drop_landed(id, &text("Fuji"));
    frame_at(&mut p, 32.);
    assert_eq!(log(&p), "drop;");
}

#[test]
fn a_pending_drop_holds_a_newer_drags_dragover_until_it_lands() {
    let mut p = hover_list();
    let held = KeyModifiers::default();
    p.drag_over((150., 80.), held);
    frame_at(&mut p, 16.);
    let id = p.drop_released((150., 80.), held).unwrap();
    // A newer drag over the list while the first drop's items copy: its `dragover` waits with its enter
    p.drag_over((150., 80.), held);
    frame_at(&mut p, 32.);
    assert_eq!(log(&p), "list 150,80,150,80,copy;");
    p.drop_landed(id, &text("Fuji"));
    frame_at(&mut p, 48.);
    assert_eq!(
        log(&p),
        "list 150,80,150,80,copy;drop;list 150,80,150,80,copy;",
        "the drop, then the newer drag's point on a visit of its own"
    );
}

#[test]
fn a_newer_drag_that_leaves_while_held_sends_no_dragover() {
    let mut p = hover_list();
    let held = KeyModifiers::default();
    p.drag_over((150., 80.), held);
    let id = p.drop_released((150., 80.), held).unwrap();
    p.drag_over((150., 80.), held);
    p.drag_left();
    p.drop_landed(id, &text("Fuji"));
    frame_at(&mut p, 16.);
    assert_eq!(log(&p), "drop;");
}

#[test]
fn the_agents_dragenter_runs_one_hover_frame_of_its_own() {
    let mut p = hover_list();
    let list = {
        let kernel = p.host.kernel();
        kernel
            .node_by_key(kernel.find_by_test_id("list")[0])
            .unwrap()
            .id
    };
    let request = serde_json::json!({"dragenter": [], "text": "Fuji", "at": [150, 80]});
    p.agent_drag(Some(list), &request).unwrap();
    assert_eq!(
        log(&p),
        "list 150,80,150,80,copy;",
        "heard before the step answers"
    );
    // The same point again sends nothing; a new one sends its own
    p.agent_drag(Some(list), &request).unwrap();
    let request = serde_json::json!({"dragenter": [], "text": "Fuji", "at": [150, 100]});
    p.agent_drag(Some(list), &request).unwrap();
    assert_eq!(
        log(&p),
        "list 150,80,150,80,copy;list 150,100,150,100,copy;"
    );
}

#[test]
fn a_still_drag_over_a_scrolling_list_hears_its_new_offsets() {
    let mut p = booted(
        r#"component App
  state log = ""
  action moved(e: DragEvent)
    log = `${log}${e.offsetY};`
  view
    scroll testId="list" width=300 height=200 overflow-y="scroll"
      column width=300 height=600 dragover=moved
"#,
    );
    let held = KeyModifiers::default();
    // Held still near the scroller's bottom edge: it scrolls (LLP 1094.000 D15) and the column moves under the drag
    p.drag_over((150., 190.), held);
    for i in 1..=12 {
        frame_at(&mut p, 16. * f64::from(i));
    }
    let offsets: Vec<f64> = log(&p)
        .split(';')
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect();
    assert!(offsets.len() > 2, "{offsets:?}");
    assert!(offsets.windows(2).all(|w| w[1] > w[0]), "{offsets:?}");
    assert_eq!(offsets[0], 190.);
}

#[test]
fn an_inner_action_that_disables_its_ancestor_stops_the_ancestors_dragover() {
    let mut p = booted(
        r#"component App
  state off = false
  state log = ""
  action inner(e: DragEvent)
    off = true
    log = `${log}inner;`
  action outer(e: DragEvent)
    log = `${log}outer;`
  view
    column width=300 height=200 inert=off dragover=outer
      box width=300 height=150 dragover=inner
"#,
    );
    p.frame();
    p.drag_over((150., 80.), KeyModifiers::default());
    frame_at(&mut p, 16.);
    assert_eq!(
        log(&p),
        "inner;",
        "the ancestor was made inert before its own turn"
    );
}

#[test]
fn a_release_over_another_node_before_a_frame_leaves_then_enters_then_drops() {
    let mut p = booted(
        r#"component App
  state log = ""
  action overA(e: DragEvent)
    log = `${log}over A;`
  action leftA(e: DragEvent)
    log = `${log}leave A;`
  action enteredB(e: DragEvent)
    log = `${log}enter B ${e.offsetY};`
  action tookB(e: DragEvent)
    log = `${log}drop B ${e.offsetY};`
  view
    column width=300 height=200
      box width=300 height=100 dragover=overA dragleave=leftA
      box width=300 height=100 dragenter=enteredB drop=tookB
"#,
    );
    p.frame();
    let held = KeyModifiers::default();
    p.drag_over((150., 50.), held);
    frame_at(&mut p, 16.);
    assert_eq!(log(&p), "over A;");
    // Released over B, which no report found, before the next frame: no waiting `dragover`; the release finds its
    // chain at its own point, so A's leave and B's enter, then B's drop
    p.dropped((150., 160.), held, &text("Fuji"))
        .expect("B takes the drop");
    assert_eq!(log(&p), "over A;leave A;enter B 60;drop B 60;");
}

#[test]
fn a_nested_drop_a_commit_mounts_under_a_still_drag_changes_the_answer() {
    let mut p = booted(
        r#"component App
  state shown = false
  state log = ""
  action show
    shown = true
  action moved(e: DragEvent)
    log = `${log}${e.dropEffect};`
  action took(e: DragEvent)
    log = `${log}drop;`
  view
    column width=300 height=200 dragover=moved drop=took
      button testId="go" press=show height=20
        text "go"
      if shown
        box width=300 height=100 drop=took
"#,
    );
    let go = {
        let kernel = p.host.kernel();
        kernel
            .node_by_key(kernel.find_by_test_id("go")[0])
            .unwrap()
            .id
    };
    p.frame();
    p.drag_over((150., 60.), KeyModifiers::default());
    frame_at(&mut p, 16.);
    assert_eq!(log(&p), "copy;");
    p.tap(go).unwrap();
    for i in 1..=4 {
        frame_at(&mut p, 1000. + 16. * f64::from(i));
    }
    assert_eq!(
        log(&p),
        "copy;none;",
        "the nested drop now takes a drop there"
    );
}

#[test]
fn client_x_and_client_y_are_frames_space() {
    let mut p = booted(
        r#"component App
  state log = ""
  action moved(e: DragEvent)
    log = `${e.clientX - frame("list").x == e.offsetX} ${e.clientY - frame("list").y == e.offsetY} ${e.clientY}`
  view
    column width=300 height=200 padding-left=30
      box height=50
      column id="list" width=200 height=120 dragover=moved
"#,
    );
    p.frame();
    p.drag_over((100., 90.), KeyModifiers::default());
    frame_at(&mut p, 16.);
    assert_eq!(log(&p), "true true 90");
}

#[test]
fn two_pending_drops_landing_in_reverse_order_hold_a_third_drags_dragover_until_both_land() {
    let mut p = hover_list();
    let held = KeyModifiers::default();
    p.drag_over((150., 80.), held);
    frame_at(&mut p, 16.);
    let first = p.drop_released((150., 80.), held).unwrap();
    p.drag_over((150., 80.), held);
    let second = p.drop_released((150., 80.), held).unwrap();
    // A third drag over the list while both drops' items copy: its point waits for both
    p.drag_over((150., 90.), held);
    frame_at(&mut p, 32.);
    assert_eq!(log(&p), "list 150,80,150,80,copy;");
    p.drop_landed(second, &text("B"));
    frame_at(&mut p, 48.);
    assert_eq!(
        log(&p),
        "list 150,80,150,80,copy;drop;",
        "the first drop still holds it"
    );
    p.drop_landed(first, &text("A"));
    frame_at(&mut p, 64.);
    assert_eq!(
        log(&p),
        "list 150,80,150,80,copy;drop;drop;list 150,90,150,90,copy;"
    );
}

#[test]
fn a_frames_dragover_records_are_taken_before_its_enters_run() {
    let mut p = booted(
        r#"component App
  state shown = false
  state pad = 0
  state log = ""
  action show
    shown = true
  action entered(e: DragEvent)
    pad = 20
    log = `${log}enter ${e.offsetY};`
  action moved(e: DragEvent)
    log = `${log}over ${e.offsetY};`
  view
    column width=300 height=200
      button testId="go" press=show height=20
        text "go"
      if shown
        column width=300 height=150 padding-top=pad dragenter=entered dragover=moved
"#,
    );
    let go = {
        let kernel = p.host.kernel();
        kernel
            .node_by_key(kernel.find_by_test_id("go")[0])
            .unwrap()
            .id
    };
    p.frame();
    p.drag_over((150., 80.), KeyModifiers::default());
    p.tap(go).unwrap();
    for i in 0..=4 {
        frame_at(&mut p, 1000. + 16. * f64::from(i));
    }
    // The column comes under the still drag: its enter and its first `dragover` carry the frame's records, and the
    // enter's padding is the next frame's
    assert_eq!(log(&p), "enter 60;over 60;over 40;");
}

#[test]
fn a_failed_drops_leave_carries_its_release_record() {
    let mut p = booted(
        r#"component App
  state top = 0
  state log = ""
  action lower
    top = 30
  action left(e: DragEvent)
    log = `${log}leave ${e.offsetY};`
  view
    column width=300 height=200
      button testId="go" press=lower height=20
        text "go"
      column width=300 height=150 margin-top=top dragleave=left drop=left
"#,
    );
    let go = {
        let kernel = p.host.kernel();
        kernel
            .node_by_key(kernel.find_by_test_id("go")[0])
            .unwrap()
            .id
    };
    p.frame();
    let id = p
        .drop_released((150., 80.), KeyModifiers::default())
        .unwrap();
    // The zone moves while the drop's items copy; nothing arrives, so the drop fails as a leave
    p.tap(go).unwrap();
    p.drop_landed(id, &Dropped::default());
    assert_eq!(
        log(&p),
        "leave 60;",
        "where the drag was over it when it dropped"
    );
}

#[test]
fn on_an_attached_display_a_scroll_is_found_once_the_display_shows_it() {
    let mut p = booted(
        r#"component App
  state log = ""
  action moved(e: DragEvent)
    log = `${log}${e.offsetY};`
  view
    scroll testId="list" width=300 height=200 overflow-y="scroll"
      column width=300 height=600 dragover=moved
"#,
    );
    let list = {
        let kernel = p.host.kernel();
        kernel
            .node_by_key(kernel.find_by_test_id("list")[0])
            .unwrap()
            .id
    };
    let frame = p.display_frame().unwrap();
    assert!(p.display_complete(&frame));
    let tick = |p: &mut Presenter<()>, at: f64| {
        p.clock(at);
        p.tick(at);
    };
    p.drag_over((150., 100.), KeyModifiers::default());
    tick(&mut p, 16.);
    assert_eq!(log(&p), "100;");
    p.scroll_to(list, (0., 50.));
    tick(&mut p, 32.);
    assert_eq!(log(&p), "100;", "the display shows the old offsets yet");
    let submitted = p.display_frame().unwrap();
    tick(&mut p, 48.);
    assert_eq!(
        log(&p),
        "100;",
        "a frame only submitted shows the old boxes"
    );
    assert!(
        p.needs_animation_frame(),
        "so the request to look again stays"
    );
    assert!(p.display_complete(&submitted));
    tick(&mut p, 64.);
    assert_eq!(
        log(&p),
        "100;150;",
        "found once the display acknowledged it"
    );
}

#[test]
fn a_drop_released_behind_another_carries_the_records_of_its_release() {
    let mut p = booted(
        r#"component App
  state top = 0
  state log = ""
  action entered(e: DragEvent)
    log = `${log}enter ${e.offsetY};`
  action took(e: DragEvent)
    top = 30
    log = `${log}drop ${e.text};`
  view
    column width=300 height=200
      column width=300 height=150 margin-top=top dragenter=entered drop=took
"#,
    );
    p.frame();
    let held = KeyModifiers::default();
    let first = p.drop_released((150., 80.), held).unwrap();
    // A second drop, released while the first waits (Linux's), holds its enter until the first lands, which moves the
    // zone: the enter carries where the drag was over it when it dropped
    let second = p.drop_released_behind((150., 80.), held, None).unwrap();
    p.drop_landed(first, &text("A"));
    p.drop_landed(second, &text("B"));
    assert_eq!(log(&p), "enter 80;drop A;enter 80;drop B;");
}

#[test]
fn a_release_behind_another_measures_its_leaves_at_the_release() {
    let mut p = booted(
        r#"component App
  state top = 0
  state log = ""
  action entered(e: DragEvent)
    log = `${log}enter A ${e.offsetY};`
  action left(e: DragEvent)
    log = `${log}leave A ${e.offsetY};`
  action tookB(e: DragEvent)
    log = `${log}drop B;`
  action tookC(e: DragEvent)
    top = 30
    log = `${log}drop C;`
  view
    column width=300 height=200
      column width=300 height=60 margin-top=top dragenter=entered dragleave=left
      column width=300 height=60 drop=tookB
      column width=300 height=60 drop=tookC
"#,
    );
    p.frame();
    let held = KeyModifiers::default();
    let first = p.drop_released((150., 150.), held).unwrap();
    p.drag_over((150., 30.), held);
    // Released over B while the drop over C waits, whose action then moves A: A's leave says where the drag was
    let second = p.drop_released_behind((150., 90.), held, None).unwrap();
    p.drop_landed(first, &text("C"));
    p.drop_landed(second, &text("B"));
    assert_eq!(log(&p), "enter A 30;drop C;leave A 90;drop B;");
}

#[test]
fn a_landing_while_the_drags_exit_is_reported_waits_for_its_next_report() {
    let mut p = booted(
        r#"component App
  state log = ""
  action entered(e: DragEvent)
    log = `${log}enter;`
  action left(e: DragEvent)
    log = `${log}leave;`
  action took(e: DragEvent)
    log = `${log}drop;`
  view
    column width=300 height=200 dragenter=entered dragleave=left drop=took
"#,
    );
    p.frame();
    let held = KeyModifiers::default();
    p.drag_over((150., 80.), held);
    let first = p.drop_released((150., 80.), held).unwrap();
    // A newer drag, its enter held by the drop, whose exit Android reported before the drop landed
    p.drag_over((150., 80.), held);
    p.drag_paused();
    p.drop_landed(first, &text("Fuji"));
    assert_eq!(log(&p), "enter;drop;", "no enter while the exit is pending");
    p.drag_over((150., 80.), held);
    assert_eq!(log(&p), "enter;drop;enter;", "the next report sends it");
}
