use super::*;

fn rooms() -> Host {
    rooms_with(false)
}

fn rooms_with(mouse: bool) -> Host {
    let rooms = (0..80)
        .map(|i| format!(r#""Room {i}""#))
        .collect::<Vec<_>>();
    let source = r##"component Board
  state picked = -1
  action choose(n: number)
    picked = n
  view
    list virtualized=true listStyle="none" estimated-item-height=48 width="100%" height="100%"
      for room, i in [ROOMS] key=i
        button display="flex" press=choose(i) width="100%" height=48 flex-shrink=0 appearance="none" align-items="center" justify-content="center" background-color=(picked == i ? "#ff0000" : "#445566")
          text `Book ${room}` color="#fff" font-size=14 text-align="center"
"##.replace("ROOMS", &rooms.join(", "));
    let source = if mouse {
        source
            .replace("choose(n: number)", "choose(n: number, e: MouseEvent)")
            .replace("picked = n", "picked = n + e.detail")
    } else {
        source
    };
    let plan = contract::compile(&source).unwrap();
    Host::boot(plan, "/", (), (), (320, 192)).unwrap()
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_local_scroll_requires_the_named_row_before_dispatch() {
    exercise_handoff(Handoff::Direct);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_local_scroll_waits_through_an_earlier_publication() {
    exercise_handoff(Handoff::Released);
    exercise_handoff(Handoff::Held);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_local_scroll_requests_the_current_window_after_an_earlier_publication() {
    exercise_handoff(Handoff::Accessibility);
    exercise_handoff(Handoff::Action);
    exercise_handoff(Handoff::Keyboard);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_local_scroll_forgets_a_press_on_replacement_or_retirement() {
    exercise_handoff(Handoff::Replaced);
    exercise_handoff(Handoff::Retired);
    exercise_handoff(Handoff::Inconsistent);
}

enum Handoff {
    Replaced,
    Retired,
    Inconsistent,
    Direct,
    Held,
    Released,
    Accessibility,
    Action,
    Keyboard,
}

fn exercise_handoff(during: Handoff) {
    let owner = replies(rooms(), [Action::End])[0].controls[0].target;
    let offset = 48. * 50.;
    let position = exact_engine_api::ScrollPosition {
        offset,
        maximum: 48. * 80. - 192.,
    };
    let mut frames = replies(
        rooms(),
        [
            Action::Presented(1),
            Action::Scroll(
                owner,
                exact_engine_api::ScrollPosition {
                    offset: 48. * 20.,
                    ..position
                },
            ),
            Action::Presented(2),
            Action::Scroll(owner, position),
            Action::Presented(3),
            Action::End,
        ],
    )
    .into_iter();
    let (tx, rx) = mpsc::channel();
    let list = scroll::Scroll::new(owner, tx.clone());
    let show = |frame: Frame| {
        let mut controls = frame.controls.into_iter();
        let port = controls.next().unwrap().port.unwrap();
        list.apply(&port);
        let program = port.program.as_ref().unwrap();
        list.project_rows(
            owner,
            &mut controls,
            &tx,
            true,
            Some(program),
            &mut HashMap::new(),
        );
        assert_eq!(controls.len(), 0);
    };
    show(frames.next().unwrap());
    let window = Window::builder()
        .child(&list.window)
        .default_width(320)
        .default_height(192)
        .build();
    list.window.set_focusable(true);
    gtk4::prelude::GtkWindowExt::set_focus(&window, Some(&list.window));
    window.present();
    composition::wait_for_editor_frame(&window);
    list.window.allocate(320, 192, -1, None);
    let axis = list.window.vadjustment();
    rx.try_iter().for_each(drop);
    axis.set_value(offset);
    assert_eq!(axis.value(), offset);
    assert!(rx.try_recv().is_err());

    let earlier = frames.next().unwrap();
    assert!(earlier.controls.iter().any(|c| c.title == "Book Room 20"));
    assert!(!earlier.controls.iter().any(|c| c.title == "Book Room 50"));
    let mut next = frames.next().unwrap();
    let target = next
        .controls
        .iter()
        .find(|c| c.title == "Book Room 50")
        .unwrap()
        .target;
    if matches!(
        during,
        Handoff::Accessibility | Handoff::Action | Handoff::Keyboard
    ) {
        show(earlier);
        let exposed = if matches!(during, Handoff::Keyboard) {
            assert!(list.content.child_focus(gtk4::DirectionType::TabForward));
            None
        } else {
            let first = list
                .content
                .first_accessible_child()
                .expect("missing visible rows");
            assert_eq!(first.accessible_role(), gtk4::AccessibleRole::ListItem);
            let row = first.downcast::<Fixed>().unwrap();
            let button = row.first_child().and_downcast::<Button>().unwrap();
            assert_eq!(button.accessible_role(), gtk4::AccessibleRole::Button);
            assert!(gtk4::test_accessible_has_property(
                &button,
                gtk4::AccessibleProperty::Label
            ));
            assert_eq!(list.content.first_accessible_child().unwrap(), row);
            if matches!(during, Handoff::Action) {
                button.emit_clicked();
            }
            Some((row, button))
        };
        assert!(
            matches!(rx.try_recv(), Ok(Action::Scroll(t,p)) if t == owner && p.offset == offset)
        );
        assert!(rx.try_recv().is_err());
        show(next);
        assert!(list.content.first_accessible_child().is_some());
        let live = list.collect_rows();
        let (_, current) = live.iter().find(|(t, _)| *t == target).unwrap();
        if let Some((row, button)) = exposed {
            assert_eq!(current.widget, button);
            assert_eq!(current.widget.parent().unwrap(), row);
            if matches!(during, Handoff::Accessibility) {
                button.emit_clicked();
            }
            assert!(matches!(rx.try_recv(), Ok(Action::Press(t)) if t == target));
            assert!(rx.try_recv().is_err());
        } else {
            assert!(
                live[1].1.widget.is_focus(),
                "first mounted button must receive Tab"
            );
        }
        window.close();
        return;
    }

    let gesture = list
        .content
        .observe_controllers()
        .iter::<glib::Object>()
        .flatten()
        .find_map(|o| o.downcast::<gtk4::GestureClick>().ok())
        .unwrap();
    let y = offset + 12.;
    gesture.emit_by_name::<()>("pressed", &[&1i32, &50., &y]);
    let release = || gesture.emit_by_name::<()>("released", &[&1i32, &50., &y]);
    if matches!(during, Handoff::Retired) {
        axis.set_value(0.);
        axis.set_value(offset);
    }
    if !matches!(during, Handoff::Held) {
        release();
    }
    assert!(matches!(rx.try_recv(), Ok(Action::Scroll(t, p)) if t == owner && p.offset == offset));
    assert!(rx.try_recv().is_err());
    if !matches!(during, Handoff::Direct) {
        show(earlier);
        assert!(rx.try_recv().is_err());
        if matches!(during, Handoff::Held) {
            release();
        }
    }
    if matches!(during, Handoff::Replaced) {
        // A different visit can have the same visible text and numeric targets.
        let mut other = replies(rooms(), [Action::End]).pop().unwrap();
        next.controls[0].port.as_mut().unwrap().program =
            other.controls[0].port.as_mut().unwrap().program.take();
    }
    if matches!(during, Handoff::Inconsistent) {
        let control = next
            .controls
            .iter_mut()
            .find(|c| c.target == target)
            .unwrap();
        control.title.replace_range(..1, "X");
        control.name.clone_from(&control.title);
    }
    show(next);
    if matches!(during, Handoff::Inconsistent) {
        axis.set_value(0.);
        assert!(matches!(rx.try_recv(), Ok(Action::Scroll(t,p)) if t == owner && p.offset == 0.));
    } else if !matches!(during, Handoff::Retired | Handoff::Replaced) {
        assert!(matches!(rx.try_recv(), Ok(Action::Press(t)) if t == target));
    }
    assert!(rx.try_recv().is_err());
    window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_local_scroll_keeps_the_same_keyboard_window_as_live_reports() {
    for step in [23., 149.] {
        let mut host = rooms();
        host.frame().unwrap();
        let first = replies(rooms(), [Action::End]).pop().unwrap();
        let mut controls = first.controls.into_iter();
        let parent = controls.next().unwrap();
        let owner = parent.target;
        let port = parent.port.unwrap();
        let (tx, rx) = mpsc::channel();
        let list = scroll::Scroll::new(owner, tx.clone());
        list.apply(&port);
        list.project_rows(
            owner,
            &mut controls,
            &tx,
            true,
            port.program.as_ref(),
            &mut HashMap::new(),
        );
        list.window.allocate(320, 192, -1, None);
        let axis = list.window.vadjustment();
        rx.try_iter().for_each(drop);
        let mut sent = Vec::new();
        for n in 1..=(2800. / step) as usize {
            let y = step * n as f64;
            axis.set_value(y);
            let quiet = host.scroll_quiet_interval(owner.node);
            if !quiet.is_some_and(|(lo, hi)| lo <= y && y < hi) {
                sent.push(y);
                host.report_scroll(
                    owner.node,
                    exact_engine_api::ScrollPosition {
                        offset: y,
                        maximum: axis.upper() - axis.page_size(),
                    },
                )
                .unwrap();
                host.frame().unwrap();
            }
        }
        assert!(rx.try_recv().is_err());
        let _ = list.content.first_accessible_child();
        // A second query during this same movement must not replay the
        // earlier crossing and unmount buttons still being enumerated.
        let _ = list.content.first_accessible_child();
        let Ok(Action::Window(target, positions)) = rx.try_recv() else {
            panic!("expected the two movement reports that establish keyboard order");
        };
        assert!(rx.try_recv().is_err());
        assert_eq!(owner, target);
        assert_eq!(
            positions.map(|p| p.offset),
            sent[sent.len() - 2..],
            "step {step}"
        );
        let next = replies(
            rooms(),
            [
                Action::Presented(1),
                Action::Window(owner, positions),
                Action::Presented(2),
                Action::End,
            ],
        )
        .pop()
        .unwrap();
        let (_, live, _) = project::<false>(
            &mut Vec::new(),
            &host.surface(),
            None,
            &Visits::default(),
            false,
            &HashMap::new(),
            Pictures::default(),
            #[cfg(feature = "world-trial")]
            &mut Receipt::default(),
        )
        .unwrap();
        let labels = |controls: &[Control]| {
            controls
                .iter()
                .filter(|c| c.role == Role::Button)
                .map(|c| c.title.clone())
                .collect::<Vec<_>>()
        };
        assert!(!labels(&live).is_empty());
        assert_eq!(labels(&live), labels(&next.controls), "step {step}");
    }
}

fn shifting() -> Host {
    let rooms = (0..80)
        .map(|i| format!(r#""Room {i}""#))
        .collect::<Vec<_>>();
    let src=r##"component Board:
  state rooms = [ROOMS]
  state picked = -1
  action choose(n: number):
    picked = n
    if n == 1:
      rooms = rooms.slice(1).concat(rooms.slice(0, 1))
    if n == 2:
      rooms = rooms.slice(0, 40)
    if n == 50:
      rooms = rooms.slice(1).concat(rooms.slice(0, 1))
  view:
    list virtualized=true listStyle="none" estimated-item-height=48 width="100%" height="100%":
      for room, i in rooms key=room:
        button display="flex" press=choose(i) width="100%" height=48 flex-shrink=0 appearance="none" align-items="center" justify-content="center" background-color=(picked == i ? "#ff0000" : "#445566"):
          text `Book ${room}` color="#fff" font-size=14 text-align="center"
"##.replace("ROOMS",&rooms.join(", "));
    Host::boot(contract::compile(&src).unwrap(), "/", (), (), (320, 192)).unwrap()
}

#[test]
fn seeded_live_rows_preserve_a_table_until_the_committed_list_changes() {
    let initial = replies(shifting(), [Action::End]);
    let buttons = initial[0]
        .controls
        .iter()
        .filter(|c| c.role == exact_scene::Role::Button)
        .map(|c| c.target)
        .collect::<Vec<_>>();
    let frames = replies(
        shifting(),
        [
            Action::Presented(1),
            Action::Press(buttons[0]),
            Action::Presented(2),
            Action::Press(buttons[1]),
            Action::Presented(3),
            Action::End,
        ],
    );
    assert_eq!(frames.len(), 3);
    let get = |i: usize| {
        frames[i].controls[0]
            .port
            .as_ref()
            .unwrap()
            .program
            .as_ref()
            .expect("missing immutable data snapshot")
    };
    let (a, b, c) = (get(0), get(1), get(2));
    assert!(std::sync::Arc::ptr_eq(&a.rows, &b.rows));
    assert!(!std::sync::Arc::ptr_eq(&b.rows, &c.rows));
    assert_eq!(a.fill(0), 0x445566ff);
    assert_eq!(b.fill(0), 0xff0000ff);
    assert_eq!(c.fill(1), 0xff0000ff);
    assert_eq!(c.rows.at(0).name(), "Book Room 1");
    assert_eq!(c.rows.at(79).name(), "Book Room 0");
    assert_eq!(a.rows.at(0).name(), "Book Room 0");
    assert_eq!(a.rows.at(79).name(), "Book Room 79");
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_live_rows_renew_the_window_after_an_inflight_reorder() {
    for phase in 0..3 {
        reorder_during_input(phase, true);
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_collection_press_waits_for_the_reordered_window() {
    reorder_during_input(0, false);
}

fn reorder_during_input(phase: u8, joins_press: bool) {
    let first = replies(shifting(), [Action::End]).pop().unwrap();
    let owner = first.controls[0].target;
    let rotate = first
        .controls
        .iter()
        .find(|c| c.title == "Book Room 1")
        .unwrap()
        .target;
    let offset = 48. * 50.;
    let position = exact_engine_api::ScrollPosition {
        offset,
        maximum: 48. * 80. - 192.,
    };
    let mut frames = replies(
        shifting(),
        [
            Action::Presented(1),
            Action::Press(rotate),
            Action::Presented(2),
            Action::Scroll(owner, position),
            Action::Presented(3),
            Action::End,
        ],
    )
    .into_iter();
    let (tx, rx) = mpsc::channel();
    let list = scroll::Scroll::new(owner, tx.clone());
    let show = |frame: Frame| {
        let mut controls = frame.controls.into_iter();
        let mut port = controls.next().unwrap().port.unwrap();
        assert!(port.joins_press);
        port.joins_press = joins_press;
        list.apply(&port);
        list.project_rows(
            owner,
            &mut controls,
            &tx,
            true,
            Some(port.program.as_ref().unwrap()),
            &mut HashMap::new(),
        );
        assert_eq!(controls.len(), 0);
    };
    show(frames.next().unwrap());
    let window = Window::builder()
        .child(&list.window)
        .default_width(320)
        .default_height(192)
        .build();
    list.window.set_focusable(true);
    gtk4::prelude::GtkWindowExt::set_focus(&window, Some(&list.window));
    window.present();
    composition::wait_for_editor_frame(&window);
    list.window.allocate(320, 192, -1, None);
    let axis = list.window.vadjustment();
    rx.try_iter().for_each(drop);
    axis.set_value(offset);
    assert_eq!(axis.value(), offset);
    assert!(rx.try_recv().is_err());
    let click = list
        .content
        .observe_controllers()
        .iter::<glib::Object>()
        .flatten()
        .find_map(|o| o.downcast::<gtk4::GestureClick>().ok())
        .unwrap();
    let y = offset + 12.;
    let input = |event: &str| click.emit_by_name::<()>(event, &[&1i32, &50., &y]);
    if phase != 0 {
        input("pressed");
        assert!(rx.try_recv().is_err());
        if phase == 1 {
            input("released");
            assert!(
                matches!(rx.try_recv(),Ok(Action::Jump(j)) if j.owner==owner && j.index==50 && j.data.rows.at(50).name()=="Book Room 50")
            );
        }
    }
    let newer = frames.next().unwrap();
    let data = newer.controls[0]
        .port
        .as_ref()
        .unwrap()
        .program
        .as_ref()
        .unwrap()
        .clone();
    assert_eq!(data.rows.at(50).name(), "Book Room 51");
    show(newer);
    if phase == 2 {
        input("released");
    }
    assert!(rx.try_recv().is_err());
    input("pressed");
    if !joins_press {
        assert!(
            matches!(rx.try_recv(), Ok(Action::Scroll(t, p)) if t == owner && p.offset == offset)
        );
        input("released");
        assert!(rx.try_recv().is_err());
        let refill = frames.next().unwrap();
        let expected = refill
            .controls
            .iter()
            .find(|c| c.title == "Book Room 51")
            .unwrap()
            .target;
        show(refill);
        assert!(matches!(rx.try_recv(), Ok(Action::RowPress(t, p))
            if t == expected && std::sync::Arc::ptr_eq(&p.rows, &data.rows)));
        assert!(rx.try_recv().is_err());
        window.close();
        return;
    }
    assert!(
        rx.try_recv().is_err(),
        "intermediate scroll was requested before the click completed"
    );
    input("released");
    let Ok(Action::Jump(j)) = rx.try_recv() else {
        panic!("missing scroll and press")
    };
    assert_eq!(j.owner, owner);
    assert_eq!(j.index, 50);
    assert_eq!(j.positions[1].unwrap().offset, offset);
    assert!(std::sync::Arc::ptr_eq(&j.data.rows, &data.rows));
    show(frames.next().unwrap());
    assert!(rx.try_recv().is_err());
    window.close();
}

#[test]
fn seeded_live_rows_refuse_a_queued_press_from_another_visit() {
    let mut first = replies(shifting(), [Action::End]).pop().unwrap();
    let target = first
        .controls
        .iter()
        .find(|c| c.title == "Book Room 1")
        .unwrap()
        .target;
    let table = first.controls[0]
        .port
        .as_mut()
        .unwrap()
        .program
        .take()
        .unwrap();
    let frames = replies(
        shifting(),
        [
            Action::RowPress(target, table),
            Action::Presented(1),
            Action::Presented(2),
            Action::End,
        ],
    );
    assert_eq!(frames.len(), 1);
    assert_eq!(
        frames[0].controls[0]
            .port
            .as_ref()
            .unwrap()
            .program
            .as_ref()
            .unwrap()
            .rows
            .at(0)
            .name(),
        "Book Room 0"
    );
}

#[test]
fn seeded_live_rows_validate_before_one_publication() {
    let frame = replies(shifting(), [Action::End]);
    let list = &frame[0].controls[0];
    let owner = list.target;
    let table = list.port.as_ref().unwrap().program.as_ref().unwrap();
    for (delta, index, key, valid) in [
        (0, 50, "Room 51", false),
        (0, 51, "Room 50", false),
        (1, 50, "Room 50", false),
        (0, 50, "Room 50", true),
    ] {
        let mut host = shifting();
        host.frame().unwrap();
        let pos = |i: f64| {
            Some(exact_engine_api::ScrollPosition {
                offset: 48. * i,
                maximum: 48. * 80. - 192.,
            })
        };
        let target = host
            .press_after_scroll(
                owner.node,
                owner.generation + delta,
                [pos(31.), pos(50.)],
                index,
                &table.row_key(&exact_plan::Value::from(key)).unwrap(),
            )
            .unwrap();
        assert_eq!(target.is_some(), valid, "{delta} {index} {key}");
        assert_eq!(
            host.engine.slot_by_name("picked").unwrap().as_number(),
            Some(if valid { 50. } else { -1. })
        );
        let exact_plan::Value::List(rooms) = host.engine.slot_by_name("rooms").unwrap() else {
            panic!()
        };
        assert_eq!(
            rooms[0].as_str(),
            Some(if valid { "Room 1" } else { "Room 0" })
        );
    }
}

#[test]
fn seeded_live_rows_publish_the_completed_action_first_and_drop_its_replay() {
    assert_replay(shifting);
}

#[test]
fn seeded_record_rows_keep_the_key_across_mount_and_drop_replay_after_reorder() {
    assert_replay(|| {
        let src = r##"type Room = {
  title: string,
  code: string,
}
component Board:
  state rooms: Room[] = range(80).map(i => Room(title=`Room ${i}`, code=`ID${i}`))
  state picked = -1
  action choose(n: number):
    picked = n
    rooms = rooms.slice(1).concat(rooms.slice(0, 1))
  view:
    list virtualized=true listStyle="none" estimated-item-height=48 width="100%" height="100%":
      for room, i in rooms key=room.code:
        button display="flex" press=choose(i) width="100%" height=48 flex-shrink=0 appearance="none" align-items="center" justify-content="center" background-color=(picked == i ? "#ff0000" : "#445566"):
          text `Book ${room.title}` color="#fff" font-size=14 text-align="center"
"##;
        Host::boot(contract::compile(src).unwrap(), "/", (), (), (320, 192)).unwrap()
    });
}

fn assert_replay(make: fn() -> Host) {
    let (input, events) = mpsc::channel();
    let (frames, mut sent) = unbounded();
    let sender = input.clone();
    let worker = std::thread::spawn(move || {
        drive::<false, _>(
            make(),
            Interactions::default(),
            HashMap::new(),
            api::Images::default(),
            16.,
            Instant::now(),
            Channels {
                whole: false,
                opening: None,
                open_web: Box::new(|_| panic!("unexpected web link")),
                scale: 1,
                drain_on_close: false,
                #[cfg(feature = "event-streams")]
                streams: String::new(),
                settings: None,
                seen: Default::default(),
                turns: None,
                entry: Default::default(),
                #[cfg(feature = "commands")]
                commands: false,
                #[cfg(feature = "commands")]
                port: None,
                input: sender,
                events,
                frames,
            },
            #[cfg(feature = "signed-live")]
            None,
        )
    });
    let start = Instant::now();
    let mut next = || loop {
        if let Ok(frame) = sent.try_recv() {
            break frame.unwrap();
        }
        assert!(start.elapsed().as_secs() < 5, "missing worker frame");
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    let first = next();
    let owner = first.controls[0].target;
    let data = first.controls[0]
        .port
        .as_ref()
        .unwrap()
        .program
        .clone()
        .unwrap();
    let pos = |i: f64| {
        Some(exact_engine_api::ScrollPosition {
            offset: 48. * i,
            maximum: 48. * 80. - 192.,
        })
    };
    let completion = std::sync::Arc::new(std::sync::OnceLock::new());
    let click = || {
        Action::Jump(Box::new(Jump {
            owner,
            positions: [pos(31.), pos(50.)],
            data: data.clone(),
            index: 50,
            key: None,
            completion: completion.clone(),
        }))
    };
    input.send(click()).unwrap();
    input.send(Action::Presented(1)).unwrap();
    let changed = next();
    input.send(click()).unwrap();
    input.send(Action::Presented(2)).unwrap();
    input.send(Action::Size(324, 192)).unwrap();
    input.send(Action::Presented(3)).unwrap();
    input.send(Action::End).unwrap();
    let follow = next();
    worker.join().unwrap().unwrap();
    assert!(sent.try_recv().is_err());
    assert!(changed.expedite);
    let target = completion.get().copied().flatten().unwrap();
    let retained = changed
        .controls
        .iter()
        .find(|c| c.target == target)
        .unwrap();
    assert_eq!(retained.title, "Book Room 50");
    assert!(!follow.expedite);
    assert_eq!(follow.size.0, 324);
    for frame in [changed, follow] {
        let view = frame.controls[0]
            .port
            .as_ref()
            .unwrap()
            .program
            .as_ref()
            .unwrap();
        assert_eq!(view.fill(50), 0xff0000ff);
        assert_eq!(view.rows.at(50).name(), "Book Room 51");
        assert_eq!(view.rows.at(49).name(), "Book Room 50");
    }
}

#[cfg(feature = "wayland-desktop")]
#[test]
fn seeded_pointer_aware_rows_keep_their_buttons() {
    for mouse in [false, true] {
        let frame = replies(rooms_with(mouse), [Action::End]).remove(0);
        let (list, rows) = frame.controls.split_first().unwrap();
        let program = list.port.as_ref().unwrap().program.as_ref().unwrap();
        assert_eq!(
            scroll::surface::matches_template(list.target, program, rows),
            !mouse
        );
    }
}
