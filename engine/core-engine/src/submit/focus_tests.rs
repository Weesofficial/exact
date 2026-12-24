use super::*;
use crate::failure_tests::{Host, Op};
#[cfg(not(exact_native))]
use exact_engine_api::FieldAction::{Blur, Focus};
#[cfg(not(exact_native))]
use exact_scene::flag;
#[cfg(exact_native)]
use exact_scene::NativeEvent::{Blur, Focus};

#[cfg(any(exact_native, feature = "form-controls"))]
#[test]
fn shown_hover_rechecks_the_mount_after_an_earlier_crossing() {
    let plan = contract::compile(
        r#"component App
  state log = ""
  state active = true
  action record(tag: string, inside: bool)
    log = log + tag + (inside ? "+" : "-")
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
    let mut host = Host::new(&plan);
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
            action: exact_engine_api::FieldAction::Hover(entered),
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
            value: String::new(),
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
        Answered::Texts(vec!["G+C+C-G-!".to_owned()])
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
                value: String::new(),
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
