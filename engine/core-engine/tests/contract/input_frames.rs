use super::*;
#[cfg(all(exact_native, not(exact_core_no_std)))]
use exact_scene::{NativeEvent, Target};

#[cfg(all(exact_native, not(exact_core_no_std)))]
#[test]
fn native_actions_read_the_most_recently_displayed_frame() {
    let plan = contract::compile(r#"component App:
  state lines = ["a", "b"]
  state extent = 108
  state seen = 0
  action measure():
    let box = frame("sample")
    seen = box.width
    extent = extent + 24
  action hot(key: string, event: KeyboardEvent):
    measure()
  action drop(item: string, before: option<string>):
    measure()
  view:
    column:
      column id="sample" testId="sample" width=extent height=34
      input testId="item" aria-label="Item" keydown=hot
      column height=42 testId="hold" gesture="long-press(duration=0.35)" longpress=measure
      list id="rows" testId="rows" virtualized=true reorderdrop=drop estimated-item-height=40 height=96:
        for row in lines key=row:
          box reorderFor="rows" height=40 width=40
      text (`width=${seen}`) testId="result"
"#).unwrap();
    let mut inputs = host(VIEWPORT);
    inputs.column = exact_core_plan::StyleColumn::Ios;
    let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, inputs).unwrap();
    engine.install_key_receiver();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let ack = received(&mut engine, &mut scene);
    assert_eq!(engine.acknowledge(ack), Verdict::Accepted);

    for (id, kind, value, width) in [
        (
            "item",
            NativeEvent::Key,
            "PageDown\nPageDown\nfalse\nfalse",
            108,
        ),
        ("hold", NativeEvent::LongPress, "", 132),
        (
            "rows",
            NativeEvent::ReorderDrop,
            r#"["b","a","rows","rows"]"#,
            156,
        ),
    ] {
        let sample = find(&mut engine, "sample").unwrap();
        assert_eq!(scene.item(sample).unwrap().node.width, width as f32);
        let node = find(&mut engine, id).unwrap();
        let generation = scene.item(node).unwrap().node.generation;
        let event = Event::Native {
            target: Target::new(scene.header.revision, node, generation),
            kind,
            request: 0,
            value: value.into(),
        };
        assert_eq!(engine.post(event), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
        let ack = received(&mut engine, &mut scene);
        assert_eq!(engine.acknowledge(ack), Verdict::Accepted);
        let result = find(&mut engine, "result").unwrap();
        assert_eq!(
            scene.row::<Text>(result).unwrap().1,
            format!("width={width}"),
            "{id}"
        );
    }
}

#[test]
fn seeded_mouse_press_replays_only_the_shown_target_and_retains_the_release() {
    let source = r#"component App:
  state result = ""
  action pick(id: string, e: MouseEvent):
    result = `${id} ${e.clientX} ${e.clientY} ${e.shiftKey} ${e.ctrlKey}`
  view:
    button "Open" testId="open" press=pick("day")
"#;
    let plan = contract::compile(source).unwrap();
    let boot = || {
        let mut engine = exact_core_engine::CoreEngine::new(&plan, 1, host(VIEWPORT)).unwrap();
        engine.open("/").unwrap();
        let mut scene = Snapshot::default();
        present(&mut engine, &mut scene);
        (engine, scene)
    };
    let (mut engine, scene) = boot();
    let node = find(&mut engine, "open").unwrap();
    let generation = scene.item(node).unwrap().node.generation;
    let mouse = |x, y, modifiers| Event::MousePress {
        node,
        x,
        y,
        modifiers,
    };
    let shown = |generation, event| Event::Shown {
        revision: scene.header.revision,
        generation,
        input: Box::new(event),
    };
    for bad in [
        mouse(f32::NAN, 0., 0),
        mouse(1., f32::INFINITY, 0),
        mouse(0., 1., 16),
    ] {
        assert_eq!(engine.post(shown(generation, bad)), Verdict::AppRefused);
    }
    #[cfg(all(exact_native, exact_press_detail, not(exact_core_no_std)))]
    {
        // Account views post the displayed revision and generation around the native action.
        let (mut account, _) = boot();
        let tap = Event::Native {
            target: Target::new(scene.header.revision, node, generation),
            kind: NativeEvent::Activate,
            request: 0,
            value: "0,0,0,1".into(),
        };
        assert_eq!(
            account.post(shown(generation + 1, tap.clone())),
            Verdict::Queued
        );
        assert_eq!(account.run(), Verdict::Dropped);
        assert_eq!(account.post(shown(generation, tap)), Verdict::Queued);
        assert_eq!(account.run(), Verdict::Accepted);
        assert!(!account.turns(1)[0].writes.is_empty());
    }
    let event = mouse(12.5, 18., 1);
    assert_eq!(
        engine.post(shown(generation + 1, event.clone())),
        Verdict::Queued
    );
    assert_eq!(engine.run(), Verdict::Dropped);
    assert!(engine.turns(1).is_empty());
    let input = shown(generation, event);
    assert_eq!(engine.post(input.clone()), Verdict::Queued);
    assert_eq!(engine.run(), Verdict::Accepted);
    let turn = engine.turns(1).pop().unwrap();
    assert_eq!(turn.cause, exact_engine_api::Cause::Event(input));
    assert!(!turn.writes.is_empty());
    let exact_engine_api::Cause::Event(recorded) = turn.cause else {
        unreachable!()
    };
    let (mut replay, _) = boot();
    assert_eq!(replay.post(recorded), Verdict::Queued);
    assert_eq!(replay.run(), Verdict::Accepted);
    assert_eq!(replay.turns(1)[0].writes, turn.writes);
}
