use super::*;
use crate::failure_tests::{Host, Op};
#[cfg(not(exact_native))]
use exact_scene::flag;
#[cfg(exact_native)]
use exact_scene::NativeEvent::{Blur, Focus};

#[cfg(not(exact_native))]
#[allow(non_upper_case_globals)]
const Focus: exact_engine_api::FieldAction = exact_engine_api::FieldAction::Focus(None);
#[cfg(not(exact_native))]
#[allow(non_upper_case_globals)]
const Blur: exact_engine_api::FieldAction = exact_engine_api::FieldAction::Blur(None);

#[cfg(any(exact_native, feature = "form-controls"))]
#[test]
fn shown_hover_rechecks_the_mount_after_an_earlier_crossing() {
    let plan = contract::compile(
        r#"component App
  state log = ""
  state active = true
  action record(tag: string, inside: bool, e: HoverEvent)
    let box = e.width == 3 && e.x == 1 && e.y == 2 && e.height == 4 && e.pointerType == "mouse"
    log = log + tag + (inside ? "+" : "-") + (box ? "x" : "")
  action retire(inside: bool)
    active = false
    log = log + (inside ? "!" : "?")
  view
    column
      column testId="group" hover=record("G")
        button "Child" testId="child" hover=record("C")
      if active
        button "Hide" testId="hide" hover=retire
      button "Lock" testId="lock" disabled=(!active) hover=record("L")
      text log testId="log"
"#,
    )
    .unwrap();
    // Only an iOS or AppKit build of `Host::new` names a host that admits `HoverEvent`.
    let mut host = if cfg!(exact_host_appkit) {
        Host::new(&plan)
    } else {
        use exact_core_plan::native_tables::NativeTables;
        let inputs = crate::failure_tests::test_host(crate::Viewport {
            width: 320.,
            height: 640.,
            font: 16.,
        });
        let mut links =
            exact_core_link::dynamic_window(exact_core_plan::StyleColumn::Neutral, true);
        links.native = Some(if cfg!(exact_native) {
            &NativeTables::UIKIT_TEST
        } else {
            &NativeTables::GTK
        });
        Host {
            engine: crate::CoreEngine::selected(&plan, 7, inputs, links).unwrap(),
            scene: Default::default(),
            last: None,
        }
    };
    #[cfg(exact_native)]
    host.engine.install_hover_receiver();
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let revision = host.scene.header.revision;
    let identity = host.engine.shown_identity();
    let group = host.node("group");
    let flags = host.scene.item(group).unwrap().node.flags;
    assert_eq!(flags & (flag::FOCUSABLE | flag::PRESSABLE), 0);
    let child = host.node("child");
    let hide = host.node("hide");
    let lock = host.node("lock");
    for (node, entered) in [
        (group, true),
        (child, true),
        (child, false),
        (group, false),
        (hide, true),
        (hide, false),
        (lock, true),
    ] {
        let generation = host.scene.item(node).unwrap().node.generation;
        #[cfg(not(exact_native))]
        let event = Event::Field {
            node,
            action: exact_engine_api::FieldAction::Hover(entered.then_some([1., 2., 3., 4.]), None),
        };
        #[cfg(exact_native)]
        let event = Event::Native {
            target: Target::new(revision, node, generation),
            kind: if entered {
                exact_scene::NativeEvent::HoverEnter
            } else {
                exact_scene::NativeEvent::HoverLeave
            },
            request: 0,
            value: if entered {
                "1,2,3,4,0".into()
            } else {
                String::new()
            },
        };
        assert_eq!(
            host.engine
                .post_shown(identity, revision, generation, event),
            Verdict::Queued
        );
    }
    for verdict in [Verdict::Accepted; 5]
        .into_iter()
        .chain([Verdict::Dropped; 2])
    {
        assert_eq!(host.engine.run(), verdict);
    }
    host.apply(&Op::Present);
    let node = host.node("log");
    assert_eq!(
        host.engine.sync(Question::Text { node }).unwrap(),
        Answered::Texts(vec!["G+xC+xC-G-!".to_owned()])
    );
}

#[test]
fn field_focus_bubbles_from_the_shown_target_in_order() {
    let plan = contract::compile(
        r#"component App
  state log = ""
  state show = true
  action retire
    show = false
  action note(tag: string)
    log = log + tag
  action visit(tag: string, e: FocusEvent)
    log = log + tag + e.target + match e.relatedTarget { case some(id) => id, case none => "-" }
  view
    column
      input testId="outside" aria-label="Outside"
      input testId="unnamed" aria-label="Unnamed" focusout=visit("self")
      column focusin=note("I") focusout=note("O") testId="group"
        column focusin=visit("in") focusout=visit("out")
          input id="a" testId="first" aria-label="First"
          input id="b" testId="second" aria-label="Second" focus=visit("F") blur=visit("B")
          row id="row" testId="row" tabindex=0
            text "Row"
          if show
            column focusin=note("retired")
              input id="c" testId="third" aria-label="Third" focus=retire
      text log testId="log"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let mask = flag::FIELDFOCUS | flag::FIELDBLUR;
    let outside = host.node("outside");
    let group = host.node("group");
    #[cfg(exact_native)]
    assert_eq!(host.scene.item(outside).unwrap().node.flags & mask, 0);
    #[cfg(not(exact_native))]
    for action in [Focus, Blur] {
        assert!(!host.engine.terminal_handles_field(outside, &action));
        let identity = host.engine.shown_identity();
        let generation = host.scene.item(outside).unwrap().node.generation;
        let event = Event::Field {
            node: outside,
            action,
        };
        assert_eq!(
            host.engine
                .post_shown(identity, host.scene.header.revision, generation, event),
            Verdict::Queued
        );
        assert_eq!(host.engine.run(), Verdict::Dropped);
    }
    assert_eq!(
        host.scene.item(group).unwrap().node.flags & flag::FOCUSABLE,
        0
    );
    let mut expected = String::new();
    for (name, kind, listeners, suffix) in [
        ("first", Focus, mask, "ina-I"),
        #[cfg(exact_native)]
        ("first", Blur, mask, "outabO"),
        #[cfg(not(exact_native))]
        ("first", Blur, mask, "outa-O"),
        ("second", Focus, mask, "Fb-inb-I"),
        ("second", Blur, mask, "Bb-outb-O"),
        #[cfg(exact_mac_focus)]
        ("row", Focus, mask, "inrow-I"),
        #[cfg(exact_mac_focus)]
        ("row", Blur, mask, "outrow-O"),
        #[cfg(exact_mac_focus)]
        ("third", Focus, mask, "inc-Ioutc-O"),
        #[cfg(not(exact_mac_focus))]
        ("third", Focus, mask, "inc-I"),
        #[cfg(exact_mac_focus)]
        ("unnamed", Blur, mask, "self-"),
        #[cfg(not(exact_mac_focus))]
        ("unnamed", Blur, flag::FIELDBLUR, "self-"),
    ] {
        let node = host.node(name);
        let shown = host.scene.item(node).unwrap().node;
        let target = Target::new(host.scene.header.revision, node, shown.generation);
        #[cfg(not(exact_native))]
        for (bit, action) in [(flag::FIELDFOCUS, Focus), (flag::FIELDBLUR, Blur)] {
            assert_eq!(
                host.engine.terminal_handles_field(node, &action),
                listeners & bit != 0
            );
        }
        let identity = host.engine.shown_identity();
        let mut stale = target;
        stale.generation += 1;
        for (target, verdict) in [(stale, Verdict::Dropped), (target, Verdict::Accepted)] {
            #[cfg(not(exact_native))]
            let event = Event::Field {
                node,
                action: kind.clone(),
            };
            #[cfg(exact_native)]
            let event = Event::Native {
                target,
                kind,
                request: 0,
                value: if name == "first" && kind == Blur {
                    let next = host.node("second");
                    format!("{next} {}", host.scene.item(next).unwrap().node.generation)
                } else if name == "second" && kind == Blur {
                    let next = host.node("first");
                    format!(
                        "{next} {}",
                        host.scene.item(next).unwrap().node.generation + 1
                    )
                } else {
                    String::new()
                },
            };
            assert_eq!(
                host.engine
                    .post_shown(identity, target.revision, target.generation, event),
                Verdict::Queued
            );
            assert_eq!(host.engine.run(), verdict);
        }
        host.apply(&Op::Present);
        let log = host.node("log");
        expected.push_str(suffix);
        assert_eq!(
            host.engine.sync(Question::Text { node: log }).unwrap(),
            Answered::Texts(vec![expected.clone()])
        );
        #[cfg(exact_native)]
        assert_eq!(shown.flags & mask, listeners);
    }
}

/// A field gains or loses the focus to `other`, an element's test ID, which is of an older mount if `stale`.
fn moves(host: &mut Host, field: &str, entered: bool, other: Option<&str>, stale: bool) {
    let shown = |host: &mut Host, id: &str| {
        let node = host.node(id);
        (node, host.scene.item(node).unwrap().node.generation)
    };
    let (node, generation) = shown(host, field);
    let other = other.map(|id| {
        let (node, generation) = shown(host, id);
        (node, generation + u32::from(stale))
    });
    let revision = host.scene.header.revision;
    #[cfg(not(exact_native))]
    let event = Event::Field {
        node,
        action: if entered {
            exact_engine_api::FieldAction::Focus(other)
        } else {
            exact_engine_api::FieldAction::Blur(other)
        },
    };
    #[cfg(exact_native)]
    let event = Event::Native {
        target: Target::new(revision, node, generation),
        kind: if entered { Focus } else { Blur },
        request: 0,
        value: other.map_or(String::new(), |(node, mount)| format!("{node} {mount}")),
    };
    let identity = host.engine.shown_identity();
    assert_eq!(
        host.engine
            .post_shown(identity, revision, generation, event),
        Verdict::Queued
    );
    assert_eq!(host.engine.run(), Verdict::Accepted);
    host.apply(&Op::Present);
}

#[test]
fn each_listener_learns_whether_the_other_element_is_inside_it() {
    let plan = contract::compile(
        r#"component App
  state log = ""
  state show = true
  action visit(tag: string, e: FocusEvent)
    log = log + tag + (e.within ? "1" : "0") + match e.relatedTarget { case some(id) => id, case none => "-" } + " "
  action retire
    show = false
  view
    column focusin=visit("+page") focusout=visit("-page")
      column focusin=visit("+box") focusout=visit("-box")
        input id="a" testId="a" aria-label="A"
        input id="b" testId="b" aria-label="B" focus=visit("+b") blur=visit("-b")
        button "Go" id="go" testId="go"
        input testId="unnamed" aria-label="Unnamed"
      if show
        input id="c" testId="c" aria-label="C" blur=retire
      text log testId="log"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let mut expected = String::new();
    for (field, entered, other, stale, heard) in [
        // Both events of a move inside the box name the other field.
        ("a", false, Some("b"), false, "-box1b -page1b "),
        ("b", true, Some("a"), false, "+b0a +box1a +page1a "),
        // No ID is needed, and a button counts as well.
        ("b", false, Some("unnamed"), false, "-b0- -box1- -page1- "),
        ("a", false, Some("go"), false, "-box1go -page1go "),
        ("b", false, Some("c"), false, "-b0c -box0c -page1c "),
        ("a", false, None, false, "-box0- -page0- "),
        ("a", false, Some("a"), false, "-box0- -page0- "),
        ("a", false, Some("b"), true, "-box0- -page0- "),
        ("a", true, Some("c"), false, "+box0c +page1c "),
        ("c", false, Some("a"), false, "-page1a "),
    ] {
        moves(&mut host, field, entered, other, stale);
        expected.push_str(heard);
        let node = host.node("log");
        assert_eq!(
            host.engine.sync(Question::Text { node }).unwrap(),
            Answered::Texts(vec![expected.clone()]),
            "{field} {other:?}"
        );
    }
}

#[test]
fn a_loss_names_no_element_that_can_no_longer_take_the_focus() {
    let plan = contract::compile(
        r#"component App
  state log = ""
  action visit(tag: string, e: FocusEvent)
    log = log + tag + (e.within ? "1" : "0") + match e.relatedTarget { case some(id) => id, case none => "-" } + " "
  view
    column focusin=visit("+") focusout=visit("-")
      input id="a" testId="a" aria-label="A"
      input id="b" testId="b" aria-label="B" disabled=true
      column inert=true
        input id="c" testId="c" aria-label="C"
      text log testId="log"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    for other in ["b", "c"] {
        moves(&mut host, "a", false, Some(other), false);
        // It can still have had the focus before.
        moves(&mut host, "a", true, Some(other), false);
    }
    let node = host.node("log");
    assert_eq!(
        host.engine.sync(Question::Text { node }).unwrap(),
        Answered::Texts(vec!["-0- +1b -0- +1c ".into()])
    );
}

#[test]
fn fieldset_composes_with_validation_at_each_component_use() {
    let source = r#"component Edit:
  state saving = false
  state draft = ""
  state count = 0
  action edit(v: string):
    draft = v
  action toggle:
    saving = !saving
  action note:
    count = count + 1
  view:
    column:
      fieldset disabled=saving:
        legend:
          button "Toggle saving" press=toggle testId="toggle"
        Fields(label="Title", value=draft, edit=edit, note=note)
        legend:
          button "Second" press=note testId="second"
        fieldset disabled=true:
          legend:
            button "Nested" press=note testId="nested"
          button "Locked" press=note testId="locked"
        link "Help" href="https://example.com/" testId="help"
      fieldset disabled=(!saving):
        Fields(label="Other", value=draft, edit=edit, note=note)
      text count.toString()
component Fields:
  props:
    label: string
    value: string
    edit: action(string)
    note: action()
  view:
    column:
      input value=value input=edit focus=note submit=note aria-label=label testId=label
      button "Save" disabled=(value == "") press=note testId=`save-${label}`
"#;
    let plan = contract::compile_at_tier(source, contract::ComponentTier::Frames).unwrap();
    assert_eq!(plan.component_defs.len(), 1);
    assert_eq!(plan.component_uses.len(), 2);
    for plan in [plan, contract::compile_inline(source).unwrap()] {
        let mut host = Host::new(&plan);
        #[cfg(exact_native)]
        host.engine.install_field_submit();
        host.engine.open("/").unwrap();
        host.apply(&Op::Present);
        let title = host.node("Title");
        let save = host.node("save-Title");
        let toggle = host.node("toggle");
        let send = |host: &mut Host, event, verdict| {
            assert_eq!(host.engine.post(event), Verdict::Queued);
            assert_eq!(host.engine.run(), verdict);
            if verdict == Verdict::Accepted {
                host.apply(&Op::Present);
            }
        };
        let check = |host: &mut Host, saving: bool, empty: bool| {
            for (id, disabled) in [
                ("Title", saving),
                ("save-Title", saving || empty),
                ("Other", !saving),
                ("save-Other", !saving || empty),
                ("second", saving),
                ("nested", saving),
                ("locked", true),
                ("help", false),
                ("toggle", false),
            ] {
                let node = host.node(id);
                let flags = host.scene.item(node).unwrap().node.flags;
                assert_eq!(flags & flag::DISABLED != 0, disabled, "{id}");
                assert!(!host.scene.inert(node));
            }
            for (id, name) in [(title, "Title"), (save, "Save")] {
                assert!(host.scene.reading_order().contains(&id));
                assert_eq!(host.scene.name(id).as_deref(), Some(name));
            }
            let revision = host.scene.header.revision;
            let generation = host.scene.item(title).unwrap().node.generation;
            let target = Target::new(revision, title, generation);
            #[cfg(exact_native)]
            let events = [
                Event::Native {
                    target,
                    kind: Focus,
                    request: 0,
                    value: String::new(),
                },
                Event::Submit { target },
            ];
            #[cfg(not(exact_native))]
            let events =
                [Focus, exact_engine_api::FieldAction::Submit].map(|action| Event::Field {
                    node: title,
                    action,
                });
            assert_eq!(host.scene.accepts_target(&target), !saving);
            for event in events {
                let identity = host.engine.shown_identity();
                assert_eq!(
                    host.engine
                        .post_shown(identity, revision, generation, event),
                    Verdict::Queued
                );
                assert_eq!(
                    host.engine.run(),
                    if saving {
                        Verdict::Dropped
                    } else {
                        Verdict::Accepted
                    }
                );
            }
        };
        let edit = |s: &str| Event::Text {
            node: title,
            text: s.into(),
        };
        let switch = Event::Press { node: toggle };
        check(&mut host, false, true);
        send(&mut host, edit("Draft"), Verdict::Accepted);
        send(&mut host, switch.clone(), Verdict::Accepted);
        check(&mut host, true, false);
        send(&mut host, edit(""), Verdict::Dropped);
        send(&mut host, Event::Press { node: save }, Verdict::Dropped);
        send(&mut host, switch.clone(), Verdict::Accepted);
        check(&mut host, false, false);
        send(&mut host, Event::Press { node: save }, Verdict::Accepted);
        send(&mut host, edit(""), Verdict::Accepted);
        send(&mut host, switch.clone(), Verdict::Accepted);
        send(&mut host, switch, Verdict::Accepted);
        check(&mut host, false, true);
        send(&mut host, Event::Press { node: save }, Verdict::Dropped);
    }
}

#[test]
fn column_cannot_disable_a_group_of_controls() {
    let source =
        "component Edit:\n  view:\n    column disabled=true:\n      input aria-label=\"Title\"\n";
    let error = contract::compile(source).unwrap_err();
    assert!(error.message.contains("fieldset"), "{error:?}");
}

#[test]
fn a_conditional_first_legend_needs_an_unambiguous_native_exception() {
    let source = r#"component Edit:
  state visible = true
  view:
    fieldset disabled=true:
      if visible:
        legend:
          text "Optional"
      legend:
        input aria-label="Title"
"#;
    let error = contract::compile(source).unwrap_err();
    assert!(error.message.contains("inside `legend`"), "{error:?}");
}

#[test]
fn grouped_calls_only_pass_the_condition_to_affected_controls() {
    let source = r#"component App:
  view:
    fieldset disabled=true:
      legend:
        Action(label="One")
        Action(label="Two")
      Label(label="Name")
      Label(label="Title")
component Action:
  props:
    label: string
  view:
    button label
component Label:
  props:
    label: string
  view:
    text label
"#;
    let plan = contract::compile_at_tier(source, contract::ComponentTier::Frames).unwrap();
    assert_eq!(plan.component_defs.len(), 2);
    assert_eq!(
        plan.component_defs
            .iter()
            .map(|d| d.props.len)
            .collect::<Vec<_>>(),
        [1, 1]
    );
}

#[test]
fn legend_diagnostic_names_the_wrapper() {
    for (wrapper, name) in [
        ("with style(color=\"#123456\"):", "with style"),
        ("let label = true", "let"),
    ] {
        let indent = if name == "let" { "" } else { "  " };
        let source = format!("component App:\n  view:\n    fieldset disabled=true:\n      {wrapper}\n{indent}      legend:\n{indent}        text \"Title\"\n");
        let error = contract::compile(&source).unwrap_err();
        assert!(
            error.message.contains("legend") && error.message.contains(name),
            "{error:?}"
        );
    }
}

#[cfg(exact_native)]
#[test]
fn a_covered_or_disabled_row_still_hears_that_the_pointer_left() {
    use exact_scene::NativeEvent::{HoverEnter, HoverLeave};
    let plan = contract::compile(
        r#"component App
  state log = ""
  state covered = false
  state off = false
  action over(entered: bool)
    log = log + (entered ? "+" : "-")
  action cover
    covered = true
  action turn
    off = true
  view
    column
      button press=cover testId="cover"
        text "Cover"
      button press=turn testId="off"
        text "Off"
      column inert=covered
        view hover=over disabled=off testId="row"
          text "Row"
      text log testId="log"
"#,
    )
    .unwrap();
    for (press, shown) in [
        ("cover", true),
        ("cover", false),
        ("off", true),
        ("off", false),
    ] {
        let mut host = Host::new(&plan);
        host.engine.install_hover_receiver();
        host.engine.open("/").unwrap();
        host.apply(&Op::Present);
        let row = host.node("row");
        let hover = |host: &mut Host, kind| {
            let revision = host.scene.header.revision;
            let generation = host.scene.item(row).unwrap().node.generation;
            let event = Event::Shown {
                revision,
                generation,
                input: Box::new(Event::Native {
                    target: Target::new(revision, row, generation),
                    kind,
                    request: 0,
                    value: String::new(),
                }),
            };
            match host.engine.admit_shown_input(event, true) {
                Ok(input) => {
                    assert_eq!(host.engine.post(input), Verdict::Queued);
                    host.engine.run()
                }
                Err(verdict) => verdict,
            }
        };
        assert_eq!(hover(&mut host, HoverEnter), Verdict::Accepted);
        host.apply(&Op::Present);
        host.apply(&Op::Press(press));
        if shown {
            host.apply(&Op::Present);
        }
        assert_eq!(
            hover(&mut host, HoverEnter),
            Verdict::Dropped,
            "{press} {shown}"
        );
        assert_eq!(
            hover(&mut host, HoverLeave),
            Verdict::Accepted,
            "{press} {shown}"
        );
        host.apply(&Op::Present);
        let node = host.node("log");
        assert_eq!(
            host.engine.sync(Question::Text { node }).unwrap(),
            Answered::Texts(vec!["+-".to_owned()])
        );
    }
}

#[cfg(exact_native)]
#[test]
fn a_canvas_asks_for_the_keyboard_while_its_input_mode_is_text() {
    let plan = contract::compile(
        r#"component App
  state typing = false
  state last = ""
  action toggle
    typing = !typing
  action hear(key: string)
    last = key
  view
    column
      button "Type" press=toggle testId="toggle"
      canvas tabindex=0 inputmode=(typing ? "text" : "none") keydown=hear testId="bound"
      canvas tabindex=0 inputmode="text" keyup=hear testId="release"
      canvas tabindex=0 inputmode="text" testId="deaf"
      canvas surface=terminal() inputmode=(typing ? "text" : "none") testId="terminal"
      canvas tabindex=0 keydown=hear testId="plain"
      view tabindex=0 keydown=hear testId="box"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let asks = |host: &mut Host, id: &str| {
        let node = host.node(id);
        host.scene.item(node).unwrap().node.flags & flag::FIELDEDITABLE != 0
    };
    for typing in [false, true, false] {
        assert_eq!(asks(&mut host, "bound"), typing);
        assert_eq!(
            asks(&mut host, "terminal"),
            cfg!(any(exact_apple_world, exact_android_surface_ime)) && typing
        );
        assert!(asks(&mut host, "release"));
        for id in ["deaf", "plain", "box"] {
            assert!(!asks(&mut host, id), "{id}");
        }
        host.apply(&Op::Press("toggle"));
        host.apply(&Op::Present);
    }
}

#[cfg(all(exact_native, exact_host_appkit))]
#[path = "../../tests/fixtures/button_core.rs"]
mod button_core;

#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn button_core_loading_indicator_native_focus_pointer_disabled_parity() {
    use exact_scene::NativeEvent::{PointerDown, PointerUp};

    fn check(host: &mut Host, a: &str, b: &str, counts: &str) {
        for (name, expected) in [("btn-a-state", a), ("btn-b-state", b), ("counts", counts)] {
            let node = host.node(name);
            assert_eq!(
                host.engine.sync(Question::Text { node }).unwrap(),
                Answered::Texts(vec![expected.to_owned()]),
                "{name}"
            );
        }
    }

    for plan in button_core::plans(true, true) {
        let mut host = Host::new(&plan);
        host.engine.open("/").unwrap();
        host.apply(&Op::Present);
        let initial = "A:0 B:0 ";
        check(&mut host, "U:B", "U:B", initial);
        for (name, command) in [("cmd-focus-a", "focus"), ("cmd-blur-a", "blur")] {
            host.apply(&Op::Press(name));
            let args = if command == "focus" || cfg!(exact_field_commands) {
                vec![exact_plan::Value::str("btn-a")]
            } else {
                vec![]
            };
            assert_eq!(
                host.engine.drain_terminal_commands(),
                [(command.to_owned(), args)]
            );
            host.apply(&Op::Present);
        }
        moves(&mut host, "btn-a", true, None, false);
        check(&mut host, "U:F", "U:B", initial);
        moves(&mut host, "btn-a", false, Some("btn-b"), false);
        moves(&mut host, "btn-b", true, Some("btn-a"), false);
        check(&mut host, "U:B", "U:F", initial);

        let a = host.node("btn-a");
        let b = host.node("btn-b");
        let send = |host: &mut Host, event: fn(Target) -> Event| {
            let revision = host.scene.header.revision;
            let generation = host.scene.item(a).unwrap().node.generation;
            let identity = host.engine.shown_identity();
            let input = event(Target::new(revision, a, generation));
            assert_eq!(
                host.engine
                    .post_shown(identity, revision, generation, input),
                Verdict::Queued
            );
            host.engine.run()
        };
        let down = |target| Event::Native {
            target,
            kind: PointerDown,
            request: 0,
            value: "3,4,5,6,0,1,0".into(),
        };
        let up = |target| Event::Native {
            target,
            kind: PointerUp,
            request: 0,
            value: "3,4,5,6,0,0,0".into(),
        };
        assert_eq!(send(&mut host, down), Verdict::Accepted);
        host.apply(&Op::Present);
        check(&mut host, "D:B", "U:F", "A:0 B:0 A:down:1;");
        assert_eq!(send(&mut host, up), Verdict::Accepted);
        host.apply(&Op::Present);
        check(&mut host, "U:B", "U:F", "A:0 B:0 A:down:1;A:up:0;");
        host.apply(&Op::Press("toggle-load-a"));
        host.apply(&Op::Present);
        assert_ne!(host.scene.item(a).unwrap().node.flags & flag::DISABLED, 0);
        assert_eq!(host.scene.item(b).unwrap().node.flags & flag::DISABLED, 0);
        assert_eq!(
            send(&mut host, |t| Event::Press { node: t.node }),
            Verdict::Dropped
        );
        assert_eq!(send(&mut host, down), Verdict::Dropped);
        host.apply(&Op::Press("btn-b"));
        host.apply(&Op::Present);
        check(&mut host, "U:B", "D:F", "A:0 B:1 A:down:1;A:up:0;B;");
    }
}
