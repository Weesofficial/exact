//! The person's acts and the budget of geometry corrections (LLP 1123 D6) at the terminal: each
//! fixture's box widens by 8 with each answer of the fact that reads it, so each correction
//! shows in its width and each renewal as 8 more.
use super::*;
use crate::host::{Key, Mode, Start};
use exact_plan::Value;
use std::time::{Duration, Instant};

const SHAPES: &str = "shape Rect
  x: number
  y: number
  width: number
  height: number
shape G
  available: bool
  frame: option<Rect>
";

/// A box that widens by 8 with each answer of `g`, which reads it, beside `rest`.
fn app(state: &str, rest: &str) -> String {
    format!(
        "{SHAPES}component App
{state}  resource g = exactGeometry(\"box\") as shape G
  derive width = match g.frame {{ case some(f) => f.width, case none => 80 }}
  view
    column width=\"100%\" height=\"100%\"
      column id=\"box\" width=`${{width + 8}}px` height=\"1lh\"
{rest}"
    )
}

fn boot(source: &str, start: Start) -> Host<()> {
    let plan = contract::compile_terminal(source).unwrap();
    let mut host = Host::boot_with_clock(plan, (), Mode::Fullscreen, 40, 8, start).unwrap();
    host.arm = false;
    host
}

fn width(host: &Host<()>) -> f64 {
    host.runner
        .derive("width")
        .and_then(Value::as_number)
        .unwrap()
}

#[test]
fn an_interactive_boot_runs_the_budget_from_its_first_layout() {
    // The boot's first layout spends the 8 corrections, a resize no input identifies then
    // holds the fact, and a change of size the person makes renews it
    let mut host = boot(
        &app("", ""),
        Start {
            marked: true,
            ..Start::default()
        },
    );
    assert_eq!(width(&host), 144.0, "88, then 7 more of 8");
    host.resize(50, 8);
    assert_eq!(width(&host), 144.0);
    host.resized(60, 8);
    assert_eq!(width(&host), 208.0);
}

#[test]
fn a_timer_due_before_the_persons_key_starts_no_work_of_theirs() {
    // `reveal` is due when the person's key arrives, so it fires first, within the key's
    // handling, and moves the focus to `field`. That focus is the timer's work, not the
    // person's, so `grow`, which the focus arms and whose commit moves the layout, does not
    // renew the budget the key's end left spent
    let source = app(
        "  state armed = false
  state looping = false
  state grows = 0
  action arm
    armed = true
  action reveal
    focus(\"field\")
  action focused
    looping = true
  action grow
    grows = grows + 1
  task first when armed
    after(150, reveal)
  task second when looping
    after(1000, grow)
",
        "      column width=`${grows * 8}px` height=\"1lh\"
      button \"Arm\" press=arm testId=\"arm\"
      input id=\"field\" value=\"\" focus=focused
",
    );
    let mut host = boot(&source, Start::default());
    host.mark_inputs();
    host.resize(50, 8);
    let arm = host.by_test_id("arm").unwrap();
    host.press(arm);
    host.tick(100.);
    host.live_from(Instant::now() - Duration::from_millis(200));
    host.person(|host| {
        let _ = host.key(Key::Named("F9"));
    });
    assert_eq!(host.runner.slot("looping"), Some(&Value::Bool(true)));
    let after_key = width(&host);
    host.tick(host.runner.now_ms() + 2000.);
    assert_eq!(host.runner.slot("grows"), Some(&Value::Number(1.)));
    assert_eq!(width(&host), after_key);
}

#[test]
fn the_acts_end_delivers_what_is_owed_when_due_work_yields_before_it() {
    // The person's press changes `seen`, so `copy`, and after it `copyAgain`, are due when the
    // act ends, each yielding its receipt ahead of the end: the end still lands within the act
    // and delivers the comparison the spent budget held
    let source = app(
        "  state seen = 0
  state copied = 0
  state again = 0
  action bump
    seen = seen + 1
  action copy
    copied = seen
  action copyAgain
    again = copied
  task following key=seen
    change(copy)
  task next key=copied
    change(copyAgain)
",
        "      button \"Bump\" press=bump testId=\"bump\"
",
    );
    let mut host = boot(&source, Start::default());
    host.mark_inputs();
    host.resize(50, 8);
    let spent = width(&host);
    let bump = host.by_test_id("bump").unwrap();
    host.person(|host| host.press(bump));
    assert_eq!(host.runner.slot("again"), Some(&Value::Number(1.)));
    assert_eq!(width(&host), spent + 64.);
}

#[test]
fn an_act_that_lays_out_nothing_compares_at_the_layout_it_left() {
    // A key nothing handles changes nothing: its end compares the facts without laying out
    let source = format!(
        "{SHAPES}component App
  resource g = exactGeometry(\"box\") as shape G
  view
    column id=\"box\" width=\"10ch\" height=\"1lh\"
"
    );
    let mut host = boot(&source, Start::default());
    host.mark_inputs();
    host.resize(50, 8);
    let layouts = host.runner.kernel().layouts();
    host.person(|host| {
        let _ = host.key(Key::Named("F9"));
    });
    assert_eq!(host.runner.kernel().layouts(), layouts);
}

#[test]
fn a_list_edge_the_persons_wheel_reaches_is_their_acts_dispatch() {
    // The wheel scrolls `items` a few rows at a time to its end, whose `reachend` arms `grow`, a
    // commit that moves the layout. The rows are shorter than the list estimates, so a scroll
    // reaches the edge only in a later report of its settlement. Made by the person, the edge is
    // their act's dispatch, so `grow` renews the budget; made by no input anyone identifies, it
    // renews nothing
    let numbers = (0..200)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let source = app(
        "  state looping = false
  state grows = 0
  action end
    looping = true
  action grow
    grows = grows + 1
  task later when looping
    after(10, grow)
",
        &format!(
            "      column width=`${{grows * 8}}px` height=\"1lh\"
      list virtualized=true estimated-item-height=32 flex=1 min-height=0 testId=\"items\" reachend=end
        for n in [{numbers}] key=n
          text `row ${{n}}`
"
        ),
    );
    for person in [true, false] {
        let mut host = boot(&source, Start::default());
        host.mark_inputs();
        host.resize(50, 12);
        host.frame();
        let items = host.by_test_id("items").unwrap();
        let looping = |host: &Host<()>| host.runner.slot("looping") == Some(&Value::Bool(true));
        for _ in 0..200 {
            match person {
                true => host.person(|host| assert!(host.wheel_on(items, 3))),
                false => assert!(host.wheel_on(items, 3)),
            }
            if looping(&host) {
                break;
            }
        }
        assert!(looping(&host));
        let before = width(&host);
        host.tick(host.runner.now_ms() + 100.);
        assert_eq!(host.runner.slot("grows"), Some(&Value::Number(1.)));
        let renewed = if person { 64. } else { 0. };
        assert_eq!(width(&host), before + renewed, "person {person}");
    }
}

/// A press whose act starts the box widening, by `start` or by the focus `start` moves to
/// `field`; the corrections it makes within the act grow `items` until all its rows show and
/// `reachend` arms `grow`. `start` runs `commands` too.
fn widening(commands: &str, by_focus: bool) -> String {
    let (start, field) = match by_focus {
        true => (format!("{commands}\n    focus(\"field\")"), "focus=begin"),
        false => (format!("\n    started = true{commands}"), ""),
    };
    app(
        &format!(
            "  state started = false
  state looping = false
  state grows = 0
  action start{start}
  action begin
    started = true
  action end
    looping = true
  action grow
    grows = grows + 1
  task later when looping
    after(10, grow)
"
        ),
        &format!(
            "      column width=`${{grows * 8}}px` height=\"1lh\"
      button \"Start\" press=start testId=\"start\"
      input id=\"field\" value=\"\" {field}
      list id=\"items\" virtualized=true estimated-item-height=16 height=`${{started && width > 100 ? 6 : 1}}lh` testId=\"items\" reachend=end
        for n in [1, 2, 3, 4, 5] key=n
          text `row ${{n}}`
"
        ),
    )
    .replace("width=`${width + 8}px`", "width=`${started ? width + 8 : 80}px`")
}

#[test]
fn a_list_edge_a_correction_reaches_within_the_act_is_not_the_acts() {
    // Nothing the act did moved `items` where the edge is reached, so that edge is the
    // corrections' work, and `grow`'s commit renews nothing: a `scrollBy` that leaves the
    // list where it is, one from an offset that growing the list clamps away, and one the
    // act's later layout clamps back to where it began are no move
    for (commands, by_focus, scrolled) in [
        ("", false, 0),
        ("\n    scrollBy(\"items\", 0, 0)", false, 0),
        ("\n    scrollBy(\"items\", 0, 0)", false, 1),
        ("\n    scrollBy(\"items\", 0, 16)", true, 0),
        ("\n    scrollBy(\"items\", 0, 16)", true, 1),
    ] {
        let mut host = boot(&widening(commands, by_focus), Start::default());
        host.mark_inputs();
        host.resize(50, 12);
        host.frame();
        if scrolled > 0 {
            let items = host.by_test_id("items").unwrap();
            assert!(host.wheel_on(items, scrolled));
        }
        let case = format!("{commands:?} by focus {by_focus} scrolled {scrolled}");
        assert_eq!(
            host.runner.slot("looping"),
            Some(&Value::Bool(false)),
            "{case}"
        );
        let start = host.by_test_id("start").unwrap();
        host.person(|host| host.press(start));
        assert_eq!(
            host.runner.slot("looping"),
            Some(&Value::Bool(true)),
            "{case}"
        );
        let before = width(&host);
        host.tick(host.runner.now_ms() + 100.);
        assert_eq!(
            host.runner.slot("grows"),
            Some(&Value::Number(1.)),
            "{case}"
        );
        assert_eq!(width(&host), before, "{case}");
    }
}
