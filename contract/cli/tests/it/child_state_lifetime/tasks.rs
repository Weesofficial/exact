//! The state, gates and schedule of a child's task.
use super::*;

#[test]
fn a_childs_task_and_resource_share_its_root_state() {
    let src = r#"type P = {
  n: number,
}
component App:
  view:
    column:
      if true:
        Clock()
component Clock:
  state n = 0
  resource rows = items() when n > 0 as shape P[]
  action tick:
    n = n + 1
  task refresh mount:
    every(1000, tick)
  view:
    text(rows.length.toString(), testId="size")
"#;
    let mut r = boot(src);
    assert_eq!(text(&r, "size"), "0");
    r.advance_timed(1_000.0);
    assert_eq!(text(&r, "size"), "2");

    let ordinary = src.replace("  task refresh mount:\n    every(1000, tick)\n", "");
    let err = contract::compile(&ordinary).unwrap_err();
    assert_eq!(err.id, "syntax-child-request-state", "{err}");
}

#[test]
fn a_childs_task_cannot_use_an_enclosing_arms_state() {
    let src = r#"component App:
  view:
    column:
      if true:
        Outer()
component Outer:
  state s = 10
  view:
    Clock(step=s)
component Clock(step: number):
  state n = 0
  action tick:
    n = n + 1
  task refresh mount:
    every(1000, tick)
  view:
    text(n.toString())
"#;
    for (from, to) in [
        ("n + 1", "n + step"),
        ("mount", "when step > 0"),
        ("mount", "key=step"),
        ("mount:\n    every(1000", "when true:\n    after(step"),
        ("state n = 0", "state n = step"),
    ] {
        let err = contract::compile(&src.replace(from, to)).err().expect(to);
        assert_eq!(err.id, "syntax-child-request-state", "{to}: {err}");
        assert!(err.message.contains("`s`"), "{to}: {err}");
    }
}

#[test]
fn a_childs_task_checks_reads_and_writes_through_action_props() {
    let src = r#"component App:
  view:
    column:
      if true:
        Outer()
component Outer:
  state count = 0
  action bump:
    count = 1
  view:
    column:
      text(count.toString(), testId="count")
      Clock(onTick=bump)
component Clock(onTick: action):
  action tick:
    onTick()
  task refresh mount:
    every(1000, tick)
  view:
    text("clock")
"#;
    for body in ["count = 1", "let old = count"] {
        let err = contract::compile(&src.replace("count = 1", body))
            .err()
            .expect("the timer cannot reach count in the outer arm");
        assert_eq!(err.id, "syntax-child-request-state", "{err}");
        assert!(err.message.contains("`count`"), "{err}");
    }
    let valid = src
        .replace("if true:\n        Outer()", "Outer()")
        .replace("Clock(onTick=bump)", "if true:\n        Clock(onTick=bump)");
    let mut r = boot(&valid);
    r.advance_timed(1_000.0);
    assert_eq!(text(&r, "count"), "1");
}

#[test]
fn a_childs_task_keeps_its_schedule_literals() {
    let source = r#"component App:
  view:
    Clock(idle=5)
component Clock(idle: number):
  state n = 0
  action tick:
    n = n + 1
  task refresh mount:
    after(500, tick, wait=idle)
  view:
    text(n.toString())
"#;
    // A root's inject defaults keep the same rules.
    let (_, clock) = source.split_once("component Clock(idle: number):").unwrap();
    let root = format!("component Clock:\n  inject:\n    idle: number = 5{clock}");
    for source in [source, &root] {
        contract::compile(source).unwrap();
        for (schedule, id) in [
            ("after(500, tick, tolerance=idle)", "lower-timer-wait"),
            ("every(idle, tick)", "lower-timer-literal"),
            ("after(idle, tick)", "lower-timer-computed"),
        ] {
            let invalid = source.replace("after(500, tick, wait=idle)", schedule);
            let error = contract::compile(&invalid).expect_err(schedule);
            assert_eq!(error.id, id, "{error}");
        }
    }
}

#[test]
fn a_childs_task_reads_the_gate_key_delay_and_live_props_of_its_use() {
    let mut r = boot(
        r#"component App:
  state amount = 3
  action tick:
    amount = 9
  view:
    Clock(step=amount)
component Clock(step: number):
  state delay = 100
  state n = 0
  action tick:
    n = n + step
  action restart:
    delay = delay + 100
  task refresh when n == 0 key=delay:
    after(delay, tick)
  view:
    text(n.toString(), testId="clock", press=restart, role="button")
"#,
    );
    r.advance_timed(50.0);
    press(&mut r, "clock").unwrap();
    r.act("tick", vec![]).unwrap();
    assert_eq!(r.timer_due_ms(), Some(250.0));
    r.advance_timed(250.0);
    assert_eq!(text(&r, "clock"), "9");
    press(&mut r, "clock").unwrap();
    assert_eq!(r.timer_due_ms(), None);
}
