use super::*;
use crate::failure_tests::{Host, Op};
use exact_scene::Invocation;

#[test]
fn dialog_rows_follow_published_positions() {
    let numbers = NodeNumbers::default();
    let core = exact_core::CoreSession::new(1);
    let mut rows = PublishedRows::default();
    let mut tables = exact_scene::Tables::default();
    let mut dialogs = Dialogs::default();
    for node in [7, 4] {
        dialogs.roots.insert(
            node,
            DialogRoot {
                id: None,
                label: None,
                kind: 1,
                accepts_modal: true,
                closes: 0,
                detents: String::new(),
                grabber: 0,
                popover: false,
            },
        );
    }
    for (node, kind, children) in [
        (7, Kind::Box, vec![4, 2, 1]),
        (4, Kind::Box, vec![3]),
        (3, Kind::Text, vec![]),
        (2, Kind::Text, vec![]),
        (1, Kind::Button, vec![]),
    ] {
        rows.insert(numbers.id(node).unwrap(), tables.items.len());
        tables.items.push(exact_scene::Item {
            node: exact_scene::Node::new(node, 0, kind as u32, 0, 0., 0., 0., 0.),
            children,
        });
    }
    insert(&mut tables.sides, exact_scene::Text::new(3), "Inner".into());
    insert(&mut tables.sides, exact_scene::Text::new(2), "Outer".into());
    dialogs
        .publish(&mut tables, None, &numbers, &rows, &core.reader(), &core)
        .unwrap();
    assert_eq!(tables.sides.dialogs[&7].1, "Outer");
    assert_eq!(tables.sides.dialogs[&4].1, "Inner");
    assert_eq!(tables.sides.dialogparts.len(), 3);

    // A splice moved the title. Refuse a stale position pointing at the other dialog.
    let title = numbers.id(2).unwrap();
    rows.place(title, 2);
    assert!(dialogs
        .publish(&mut tables, None, &numbers, &rows, &core.reader(), &core)
        .is_err());
    rows.remove(title);
    assert!(dialogs
        .publish(&mut tables, None, &numbers, &rows, &core.reader(), &core)
        .is_err());
}

fn presented(source: &str) -> Host {
    let mut host = Host::new(&contract::compile(source).unwrap());
    host.engine.select_dialog_commands().unwrap();
    let opened = host.apply(&Op::Open("/"));
    let taken = host.apply(&Op::Present);
    assert!(taken.starts_with("taken"), "{opened}, {taken}");
    host
}

#[test]
fn a_suppression_edit_preserves_the_alert_and_its_actions() {
    use exact_engine_api::{Engine, Event, Verdict};
    use exact_scene::{NativeEvent, Target};
    for reversed in [false, true] {
        let mut host = presented(
            r#"component App:
  state suppress = false
  state saved = false
  action archive:
    saved = suppress
  view:
    column:
      text (saved ? "Always" : "Ask") testId="result"
      dialog id="alert" role="alertdialog" aria-label="Archive?" testId="alert":
        input type="checkbox" bind=suppress aria-label="Do not ask again" testId="box"
        button "Archive" command="close" commandfor="alert" press=archive testId="archive"
        button "Cancel" command="close" commandfor="alert"
"#,
        );
        let alert = host.node("alert");
        let checkbox = host.node("box");
        let generation = host.scene.item(checkbox).unwrap().node.generation;
        assert_eq!(host.scene.parent(checkbox), Some(alert));
        assert_eq!(
            host.scene.name(checkbox).as_deref(),
            Some("Do not ask again")
        );
        let parts = host.scene.rows::<exact_scene::DialogPart>();
        assert_eq!(parts.values().filter(|(p, _)| p.part == 4).count(), 2);
        host.engine
            .view
            .last
            .as_mut()
            .unwrap()
            .dialogs
            .refuse_rebuild = true;
        let target = Target::new(host.scene.header.revision, checkbox, generation);
        let press = Event::Press {
            node: host.node("archive"),
        };
        let edit = |kind| Event::Native {
            target,
            kind,
            value: "true".into(),
            request: 0,
        };
        let mut events = [
            edit(NativeEvent::ControlInput),
            edit(NativeEvent::ControlChange),
            press,
        ];
        if reversed {
            events.rotate_right(1);
        }
        for event in events {
            assert_eq!(host.engine.post(event), Verdict::Queued);
            assert_eq!(host.engine.run(), Verdict::Accepted);
        }
        assert!(host.apply(&Op::Present).starts_with("taken"));
        assert_eq!(
            host.scene.item(checkbox).unwrap().node.generation,
            generation
        );
        assert_eq!(
            host.scene
                .row::<exact_scene::FormControl>(checkbox)
                .unwrap()
                .0
                .flags,
            1
        );
        #[cfg(debug_assertions)]
        crate::work_tests::in_place_equals_rebuild(&mut host.engine);
        let result = host.node("result");
        assert_eq!(
            host.scene.row::<exact_scene::Text>(result).unwrap().1,
            if reversed { "Ask" } else { "Always" }
        );
    }
}

#[test]
fn a_target_without_a_command_leaves_the_press_handler_alone() {
    let mut host = presented(
        r#"component App
  state done = false
  action mark
    done = true
  view
    column
      button "Mark" commandfor="m" testId="mark" press=mark
      column id="m" popover="auto"
        text "Item"
      if done
        text "Done" testId="done"
"#,
    );
    let mark = host.node("mark");
    assert!(host.scene.row::<Invocation>(mark).is_none());
    host.apply(&Op::Press("mark"));
    host.apply(&Op::Present);
    host.node("done");
}

#[test]
fn invocations_follow_a_conditionally_mounted_dialog() {
    let mut host = presented(
        r#"component App
  state mounted = false
  action flip
    mounted = !mounted
  view
    column
      button "Mount" press=flip testId="flip"
      button "Open" commandfor="m" command="show-modal" testId="show"
      button "Close" commandfor="m" command="close" testId="close"
      button "Request" commandfor="m" command="request-close" testId="request"
      if mounted
        dialog id="m" testId="sheet"
          text "Item"
"#,
    );
    for mounted in [false, true, false] {
        let target = mounted.then(|| host.node("sheet"));
        if !mounted {
            assert!(host.apply(&Op::Press("show")).contains("Accepted"));
        }
        for (name, cmd) in [
            ("show", "show-modal"),
            ("close", "close"),
            ("request", "request-close"),
        ] {
            let node = host.node(name);
            assert_eq!(
                host.scene
                    .row::<Invocation>(node)
                    .map(|(i, _)| (i.target, i.command)),
                target.map(|id| (id, exact_scene::native_command(cmd).unwrap()))
            );
        }
        host.apply(&Op::Press("flip"));
        assert!(host.apply(&Op::Present).starts_with("taken"));
    }
}

#[test]
fn popover_commands_publish_the_same_invocations_as_target_actions() {
    let mut host = presented(
        r#"component App
  view
    column
      button "Open" commandfor="m" command="show-popover" testId="show"
      button "Toggle" commandfor="m" command="toggle-popover" testId="toggle"
      column id="m" popover="auto" testId="panel"
        button "Done" commandfor="m" command="hide-popover" testId="hide"
"#,
    );
    let panel = host.node("panel");
    for action in ["show", "toggle", "hide"] {
        let button = host.node(action);
        let inv = host.scene.row::<Invocation>(button).unwrap().0;
        assert_eq!(inv.target, panel);
        assert_eq!(
            inv.command,
            exact_scene::native_command(&format!("{action}-popover")).unwrap()
        );
    }
}

#[cfg(exact_press_detail)]
#[test]
fn counted_activations_leave_declarative_invocations_to_the_host() {
    use exact_engine_api::{Engine, Event, Verdict};
    use exact_scene::{NativeEvent, Target};

    let mut host = presented(
        r#"routes nav:
  home "/"
  next "/next"
component App:
  state count = 0
  action record(e: MouseEvent):
    count = count + e.detail
  view:
    column:
      button "Target" popovertarget="p" testId="target"
      button "Show" command="show-popover" commandfor="p" testId="show"
      button "Hide" command="hide-popover" commandfor="p" testId="hide"
      button "Toggle" command="toggle-popover" commandfor="p" testId="toggle"
      button "Open" command="show-modal" commandfor="m" testId="open"
      button "Close" command="close" commandfor="m" testId="close"
      button "Record" popovertarget="p" press=record testId="record"
      column id="p" popover="auto":
        text "Panel"
      dialog id="m":
        text "Sheet"
      text `count=${count}` testId="result"
      link "Next" href="/next" testId="next"
"#,
    );
    let activate = |host: &mut Host, name: &str, value: &str| {
        let node = host.node(name);
        let generation = host.scene.item(node).unwrap().node.generation;
        let event = Event::Native {
            target: Target::new(host.scene.header.revision, node, generation),
            kind: NativeEvent::Activate,
            request: 0,
            value: value.into(),
        };
        assert_eq!(host.engine.post(event), Verdict::Queued);
        assert_eq!(host.engine.run(), Verdict::Accepted, "{name} {value}");
    };
    for name in [
        "target", "show", "hide", "toggle", "open", "close", "record",
    ] {
        let node = host.node(name);
        assert!(host.scene.row::<Invocation>(node).is_some(), "{name}");
        let session = host.engine.session.as_mut().unwrap();
        if name == "close" {
            session.open_modal("m");
        }
        let before = session.open_modals().unwrap().to_vec();
        for value in ["", "0,0,0,2"] {
            activate(&mut host, name, value);
            let session = host.engine.session.as_ref().unwrap();
            assert_eq!(session.open_modals().unwrap(), before, "{name} {value}");
        }
    }
    host.apply(&Op::Present);
    let result = host.node("result");
    assert_eq!(
        host.scene.row::<exact_scene::Text>(result).unwrap().1,
        "count=2"
    );
    activate(&mut host, "next", "0,0,0,1");
    assert_eq!(host.engine.url(), "/next");
}

#[test]
fn repeated_targets_belong_to_the_invoking_row() {
    let mut host = presented(
        r#"component App
  view
    column
      for id in ["A", "B"] key=id
        column
          button "Open" popovertarget="m" testId=id
          button "Details" commandfor="sheet" command="show-modal" testId=`show-${id}`
          if id == "B"
            dialog id="sheet" testId="sheet-B"
              text "B"
          column id="m" popover="auto" testId=`menu-${id}`
            button "Done" commandfor="m" command="hide-popover" testId=`done-${id}`
"#,
    );
    let a = host.node("show-A");
    let b = host.node("show-B");
    let sheet = host.node("sheet-B");
    assert_eq!(host.scene.row::<Invocation>(a).unwrap().0.target, sheet);
    assert_eq!(host.scene.row::<Invocation>(b).unwrap().0.target, sheet);
    for (row, done, menu) in [("A", "done-A", "menu-A"), ("B", "done-B", "menu-B")] {
        let target = host.node(menu);
        for name in [row, done] {
            let button = host.node(name);
            assert_eq!(
                host.scene.row::<Invocation>(button).unwrap().0.target,
                target
            );
        }
    }
}

#[test]
fn a_press_opens_its_newly_mounted_target_once() {
    use exact_engine_api::{DialogAction, DialogCommands, Engine};
    for (button, target, action) in [
        #[cfg(exact_interest)]
        (
            r#"commandfor="m" command="show-modal" interestfor="tip""#,
            "dialog",
            DialogAction::ShowModal,
        ),
        (
            r#"commandfor="m" command="show-modal""#,
            "dialog",
            DialogAction::ShowModal,
        ),
        (
            r#"commandfor="m" command="show-modal""#,
            r#"dialog popover="manual""#,
            DialogAction::ShowModal,
        ),
        (
            r#"commandfor="m" command="toggle-popover""#,
            r#"column popover="auto""#,
            DialogAction::Show,
        ),
        (
            r#"popovertarget="m""#,
            r#"column popover="auto""#,
            DialogAction::Show,
        ),
    ] {
        // UIKit refuses a hint that no control names.
        let tip = if button.contains("interestfor") {
            r#"text "Help" id="tip" popover="hint""#
        } else {
            r#"text "Help""#
        };
        let mut host = presented(&format!(
            r#"component App
  state mounted = false
  action mount
    mounted = true
  view
    column
      button "Open" press=mount {button} testId="show"
      {tip}
      if mounted
        {target} id="m" testId="sheet"
          text "Item"
"#
        ));
        host.apply(&Op::Press("show"));
        host.apply(&Op::Take);
        let commands = host.engine.acknowledge_dialogs(host.last.unwrap()).unwrap();
        assert_eq!(commands.len(), 1, "{button} on {target}");
        assert_eq!(commands[0].target, host.node("sheet"));
        assert_eq!(commands[0].action, action);
        if action == DialogAction::Show {
            assert_eq!(
                commands[0].popover.unwrap().source.unwrap().0,
                host.node("show")
            );
        }
        host.apply(&Op::Press("show"));
        assert!(host.engine.take_revision().unwrap().is_none());
    }
}

#[test]
fn unique_dialog_ids_work_across_rows() {
    let mut host = presented(
        r#"component App:
  view:
    main:
      list:
        for i in ["A","B"] key=i:
          row:
            button i commandfor="B" command="show-modal" testId=i
            dialog id=i testId=`dialog-${i}`:
              button `One${i}` commandfor=i command="close"
"#,
    );
    let button = host.node("A");
    let target = host.node("dialog-B");
    assert_eq!(
        host.scene.row::<Invocation>(button).unwrap().0.target,
        target
    );
}

#[test]
fn outside_buttons_resolve_repeated_ids_in_tree_order() {
    for (button, target) in [
        (r#"commandfor="m" command="show-modal""#, "dialog"),
        (r#"popovertarget="m""#, r#"column popover="auto""#),
    ] {
        let mut host = presented(&format!(
            r#"component App:
  view:
    main:
      button "Go" {button} testId="go"
      list:
        for i in ["A","B"] key=i:
          row:
            {target} id="m" testId=i:
              text `One${{i}}`
"#
        ));
        let go = host.node("go");
        let first = host.node("A");
        assert_eq!(host.scene.row::<Invocation>(go).unwrap().0.target, first);
    }
}

#[test]
fn close_on_a_popover_is_not_a_cancel_button() {
    let mut host = presented(
        r#"component App:
  view:
    main:
      button "Go" popovertarget="m"
      column id="m" popover="auto":
        button "Done" commandfor="m" command="close" testId="done"
"#,
    );
    let done = host.node("done");
    assert_eq!(
        host.scene
            .row::<exact_scene::DialogPart>(done)
            .unwrap()
            .0
            .style,
        0
    );
}

#[test]
fn an_alert_popover_accepts_a_modal_command() {
    let mut host = presented(
        r#"component App:
  view:
    main:
      button "Open" commandfor="m" command="show-modal" testId="open"
      column id="m" role="alertdialog" popover="auto" aria-label="Notice" testId="alert":
        text "Update complete"
        button "OK" popovertarget="m" popovertargetaction="hide"
"#,
    );
    let open = host.node("open");
    let alert = host.node("alert");
    assert_eq!(host.scene.row::<Invocation>(open).unwrap().0.target, alert);
}

#[test]
fn commands_require_the_right_target_kind_on_mount_and_afterwards() {
    use exact_engine_api::DialogCommands;
    let menu = if cfg!(any(exact_host_appkit, exact_android_canvas)) {
        r#"column popover="auto" role="menu""#
    } else {
        r#"column popover="auto""#
    };
    for (command, target) in [
        ("show-modal", menu),
        ("show-modal", r#"column role="alertdialog""#),
        ("close", menu),
        ("request-close", menu),
        ("show-popover", "dialog"),
        ("toggle-popover", "dialog"),
        ("hide-popover", "dialog"),
    ] {
        let mut host = presented(&format!(
            r#"component App:
  state on = false
  action mount:
    on = true
  view:
    main:
      button "Mount" press=mount commandfor="m" command="{command}" testId="mount"
      button "Go" commandfor="m" command="{command}" testId="go"
      if on:
        {target} id="m":
          text "Content"
"#
        ));
        assert!(host.apply(&Op::Press("mount")).contains("Accepted"));
        assert!(host.apply(&Op::Take).starts_with("taken"));
        let commands = host.engine.acknowledge_dialogs(host.last.unwrap()).unwrap();
        assert!(commands.is_empty(), "{command} on {target}: {commands:?}");
        let go = host.node("go");
        assert!(host.scene.row::<Invocation>(go).is_none(), "{command}");
        assert!(host.apply(&Op::Press("go")).contains("Accepted"));
    }
}

#[test]
fn back_follows_cancel_from_a_press_to_one_discard_invocation() {
    for presentation in ["modal", ""] {
        check_cancel(presentation);
    }
}

fn check_cancel(presentation: &str) {
    use exact_engine_api::{DialogAction, DialogCommands, Engine};
    let mut host = presented(
        &r#"routes nav:
  home "/":
    editor "/editor" PRESENTATION
component App:
  state dirty = false
  state locked = true
  state mounted = true
  action toggle:
    mounted = !mounted
  action open:
    nav = push(nav, "/editor")
  action leave:
    nav = back(nav)
  action edit:
    dirty = true
  action unlock:
    locked = false
  view:
    main navigationBack="cancel" navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}`:
            button "Open" press=open testId="open"
        if e.name == "editor":
          column navigationKey=`${e.id}` navigationBar="auto":
            header:
              if dirty:
                button "Cancel" id="cancel" testId="cancel" commandfor="discard" command="show-modal" disabled=locked
              else:
                button "Cancel" id="cancel" testId="cancel" press=leave
              h1 "Edit"
              button "Done" press=leave
            button "Edit" press=edit testId="edit"
            button "Unlock" press=unlock testId="unlock"
            button "Toggle" press=toggle testId="toggle"
            if mounted:
              dialog id="discard" testId="discard" aria-label="Discard?":
                text "Discard?"
"#.replace("PRESENTATION", presentation),
    );
    for (step, guards) in [
        ("open", true),
        ("edit", true),
        ("unlock", true),
        ("toggle", false),
        ("toggle", true),
    ] {
        assert_eq!(host.apply(&Op::Press(step)), "(Queued, Accepted)");
        host.apply(&Op::Present);
        let cancel = if guards { host.node("cancel") } else { 0 };
        let entry = host
            .scene
            .entries()
            .into_iter()
            .max_by_key(|(e, _)| e.visit)
            .unwrap()
            .0;
        assert_eq!(entry.back_guarded(), guards, "after {step}");
        assert_eq!(host.scene.row::<Chrome>(entry.node).unwrap().0.back, cancel);
        if step == "edit" {
            assert_eq!(host.apply(&Op::Back), "(Queued, Dropped)");
        }
    }
    // Replace the target on either side of Back in the same publication.
    for back_first in [true, false] {
        let original = host.node("discard");
        if back_first {
            assert_eq!(host.apply(&Op::Back), "(Queued, Accepted)");
        }
        for _ in 0..2 {
            assert_eq!(host.apply(&Op::Press("toggle")), "(Queued, Accepted)");
        }
        if !back_first {
            assert_eq!(host.apply(&Op::Back), "(Queued, Dropped)");
        }
        assert!(host.apply(&Op::Take).starts_with("taken"));
        assert_ne!(host.node("discard"), original);
        assert!(host
            .engine
            .acknowledge_dialogs(host.last.take().unwrap())
            .unwrap()
            .is_empty());
    }
    assert_eq!(host.apply(&Op::Back), "(Queued, Accepted)");
    assert_eq!(host.engine.url(), "/editor");
    assert!(host.apply(&Op::Take).starts_with("taken"));
    let commands = host.engine.acknowledge_dialogs(host.last.unwrap()).unwrap();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].target, host.node("discard"));
    assert_eq!(commands[0].action, DialogAction::ShowModal);
    assert!(host.engine.take_revision().unwrap().is_none());
}

const CANCEL: &str = r#"routes nav:
  home "/"
  editor "/editor"
component App:
  state locked = false
  action lock:
    locked = true
  view:
    main navigationBack="cancel" navigationKey=`${top(nav).id}`:
      button "Cancel" id="cancel" commandfor="discard" command="show-modal" disabled=locked
      button "Lock" testId="lock" press=lock
      dialog id="discard" testId="prompt":
        text "Discard?"
"#;

#[test]
fn queued_back_requires_enabled_mounts() {
    use exact_engine_api::DialogCommands;
    for source in [
        CANCEL.to_owned(),
        CANCEL.replace("disabled", "inert"),
        CANCEL.replace("dialog id", "dialog inert=locked id"),
    ] {
        let mut host = presented(&source);
        assert_eq!(host.apply(&Op::Back), "(Queued, Accepted)");
        assert_eq!(host.apply(&Op::Press("lock")), "(Queued, Accepted)");
        assert!(host.apply(&Op::Take).starts_with("taken"));
        let commands = host.engine.acknowledge_dialogs(host.last.unwrap()).unwrap();
        assert!(commands.is_empty(), "{source}: {commands:?}");
    }
}

#[test]
fn back_fences_a_second_dismissal_until_publication() {
    use exact_engine_api::{Engine, Verdict};
    let mut host = presented(CANCEL);
    assert_eq!(host.apply(&Op::Back), "(Queued, Accepted)");
    assert!(host.engine.has_pending_dialog_show());
    #[cfg(all(exact_canvas_pans, exact_dialogs))]
    assert!(!host.engine.begin_pan_request(false));
    let mut second = host.engine.post_back_fenced(None);
    if second == Verdict::Queued {
        second = host.engine.run();
    }
    assert_eq!(second, Verdict::Dropped);
}

#[test]
fn back_command_selection_uses_the_resolved_action() {
    let required =
        |s: &str| exact_core_plan::dialog_commands_required(&contract::compile(s).unwrap());
    let mixed = CANCEL.replace("show-modal", "Show-Modal");
    let mut host = presented(&mixed);
    assert_eq!(host.apply(&Op::Back), "(Queued, Accepted)");
    let press = CANCEL.replace("disabled=locked", "press=lock");
    let unrelated = CANCEL.replace("id=\"cancel\"", r#"id=(locked ? "first" : "other")"#);
    let possible = CANCEL.replace("id=\"cancel\"", r#"id=(locked ? "first" : "cancel")"#);
    assert!(!required(&press));
    assert!(!required(&unrelated));
    assert!(required(&possible));
}

#[test]
fn back_respects_the_order_of_discard_commands() {
    use exact_engine_api::{
        DialogAction::{Close, ShowModal},
        DialogCommands,
    };
    let source = CANCEL.replace("locked = true", r#"close("discard")"#);
    for (back_first, expected) in [(false, &[ShowModal][..]), (true, &[ShowModal, Close][..])] {
        let mut host = presented(&source);
        let mut steps = [Op::Press("lock"), Op::Back];
        if back_first {
            steps.reverse();
        }
        for op in steps {
            assert_eq!(host.apply(&op), "(Queued, Accepted)");
        }
        assert!(host.apply(&Op::Take).starts_with("taken"));
        let commands = host.engine.acknowledge_dialogs(host.last.unwrap()).unwrap();
        assert_eq!(
            commands.iter().map(|c| c.action).collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn a_press_guard_is_complete_when_bars_are_built() {
    for help in [
        "",
        r#"button "Help" commandfor="discard" command="show-modal""#,
    ] {
        let host = presented(&CANCEL.replace(
            r#"commandfor="discard" command="show-modal" disabled=locked"#,
            &format!("press=lock\n      {help}"),
        ));
        let mut engine = host.engine;
        assert!(!engine.view.sites.modal_back);
        let projection = engine.view.last.as_mut().unwrap();
        let sides = &mut projection.tables.sides;
        let nav = projection.nav.as_mut().unwrap();
        let deferred = nav
            .publish(
                &engine.session.as_ref().unwrap().reader(),
                &engine.view.numbers,
                sides,
                &engine.view.entries.pushed,
                &engine.plan,
            )
            .unwrap();
        assert!(deferred.is_empty());
        assert_ne!(sides.chrome.values().next().unwrap().0.back, 0);
    }
}

#[test]
#[cfg(exact_interest)]
fn interestfor_keeps_the_component_and_branch_of_the_button() {
    let mut host = presented(include_str!("../tests/fixtures/interest-copies.contract"));
    for name in ["First", "Second", "Third", "Fourth"] {
        let button = host.node(name);
        let tip = host.node(&format!("tip{name}"));
        assert_eq!(
            host.scene.row::<Invocation>(button).unwrap().0.interest,
            tip,
            "{name}"
        );
    }
}
