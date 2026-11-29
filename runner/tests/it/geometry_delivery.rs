//! LLP 1123 D6 under the session's budget: every measurement after the boot reaches logic
//! through one counted delivery. A fact asked with new arguments keeps the answer it last
//! published, non-current, until the delivery publishes for what it asks; a reader mounted
//! later reads unavailable until then; and a fact or a list of facts made non-current stays so
//! until a counted delivery, an unchanged answer and an empty list included.

use exact_kernel::{Kernel, Offer, ViewId};
use exact_plan::Value;
use exact_runner::{agent, DataError, DataSource, Event, Runner};

pub(crate) struct NoData;
impl DataSource for NoData {
    fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
        panic!("queried {name}")
    }
}

pub(crate) const SHAPES: &str = "shape Rect
  x: number
  y: number
  width: number
  height: number
shape Hero
  available: bool
  generation: number
  frame: option<Rect>
";

/// `component` under [`SHAPES`], with the budget on.
fn boot(component: &str) -> Runner<NoData> {
    let mut r = Runner::boot(
        contract::compile(&format!("{SHAPES}{component}")).unwrap(),
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.mark_inputs(true);
    r
}

/// Lays out and delivers: whether the delivery committed.
pub(crate) fn deliver(r: &mut Runner<NoData>) -> bool {
    let root = r.roots()[0];
    r.kernel_mut()
        .compute_layout(root, Offer::definite(400.0, 800.0))
        .unwrap();
    r.refresh_geometry().unwrap().is_some()
}

fn view(r: &Runner<NoData>, test_id: &str) -> ViewId {
    let key = r.kernel().find_by_test_id(test_id)[0];
    r.kernel().node_by_key(key).unwrap().id
}

/// The text of the node whose `testId` is `test_id`.
fn text(r: &Runner<NoData>, test_id: &str) -> String {
    let tree = agent::tree(r);
    let key = format!("\"testId\":\"{test_id}\"");
    let node = tree.split("{\"id\":").find(|n| n.contains(&key)).unwrap();
    let at = node.find("\"text\":\"").unwrap() + 8;
    node[at..].split('"').next().unwrap().to_string()
}

/// A press no input identifies, as a script's.
pub(crate) fn press(r: &mut Runner<NoData>, test_id: &str) {
    let button = view(r, test_id);
    r.dispatch(button, Event::Press).unwrap();
}

/// An act's end, through the timed dispatch that orders it behind the act's own input.
fn end_act(r: &mut Runner<NoData>) {
    let (root, now) = (r.roots()[0], r.now_ms());
    r.dispatch_at(root, Event::ActEnd, now);
}

/// `g` reads `a` or `b` by `target`, and a box grows with each delivery so the budget can be
/// spent.
const TARGETS: &str = "component App
  state target = \"a\"
  action pickA
    target = \"a\"
  action pickB
    target = \"b\"
  resource g = exactGeometry(target) as shape Hero
  resource grow = exactGeometry(\"grow\") as shape Hero
  derive width = match g.frame { case some(f) => f.width, case none => 0 }
  derive last = match grow.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      column id=\"grow\" width=(last + 1) height=10
      button \"A\" press=pickA testId=\"pick-a\"
      button \"B\" press=pickB testId=\"pick-b\"
      text `${width} ${current(g)}` testId=\"out\"
";

#[test]
fn a_retarget_keeps_the_published_answer_until_the_counted_delivery() {
    let mut r = boot(&TARGETS.replace("width=(last + 1)", "width=10"));
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "100 true");
    press(&mut r, "pick-b");
    assert_eq!(
        text(&r, "out"),
        "100 false",
        "the answer it published, not current"
    );
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "200 true");
}

#[test]
fn a_retarget_loop_never_restores_freshness_without_a_counted_delivery() {
    // With the budget spent, flipping the target away and back leaves `current(g)` false: only
    // a counted delivery, which an act's end allows, restores it, though the answer is the
    // same as the one published
    let mut r = boot(TARGETS);
    assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
    for _ in 0..4 {
        press(&mut r, "pick-b");
        assert!(!deliver(&mut r));
        assert!(text(&r, "out").ends_with("false"));
        press(&mut r, "pick-a");
        assert!(!deliver(&mut r));
        assert!(text(&r, "out").ends_with("false"));
    }
    end_act(&mut r);
    assert!(r.refresh_geometry().unwrap().is_some(), "the owed delivery");
    assert!(text(&r, "out").ends_with("true"));
}

#[test]
fn a_reader_mounted_later_reads_unavailable_until_the_counted_delivery() {
    let mut r = boot(
        "component App
  state shown = false
  action reveal
    shown = true
  resource g = exactGeometry(\"a\") when shown as shape Hero
  view
    column
      column id=\"a\" width=100 height=10
      text `${g.available}` testId=\"out\"
",
    );
    assert!(!deliver(&mut r));
    r.act("reveal", vec![]).unwrap();
    assert_eq!(text(&r, "out"), "false");
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "true");
}

#[test]
fn an_emptied_list_of_facts_stays_non_current_until_a_counted_delivery() {
    // With the budget spent, a list that gains a new member goes non-current; emptying it does
    // not make it current again; a counted delivery does
    let mut r = boot(
        "component App
  state ids: string[] = []
  action add
    ids = [\"a\"]
  action clear
    ids = []
  resource gs = exactGeometry(id) for id in ids as shape Hero
  resource grow = exactGeometry(\"grow\") as shape Hero
  derive last = match grow.frame { case some(f) => f.width, case none => 0 }
  derive settled = current(gs)
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"grow\" width=(last + 1) height=10
      button \"Add\" press=add testId=\"add\"
      button \"Clear\" press=clear testId=\"clear\"
      text `${current(gs)} ${settled}` testId=\"out\"
",
    );
    // (`settled` reads the list's freshness within the settlement, the text after it)
    assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
    assert_eq!(text(&r, "out"), "true true");
    for _ in 0..4 {
        press(&mut r, "add");
        assert_eq!(text(&r, "out"), "false false");
        press(&mut r, "clear");
        assert_eq!(text(&r, "out"), "false false", "emptied, still not current");
    }
    end_act(&mut r);
    assert!(r.refresh_geometry().unwrap().is_some());
    assert_eq!(text(&r, "out"), "true true");
}

#[test]
fn independent_work_that_asks_a_fact_anew_renews_the_budget() {
    // A tick that retargets `g` moves no layout but owes a counted delivery: one the boot armed
    // renews the budget, one a correction armed does not
    for (task, renews) in [("mount", true), ("when last > 0", false)] {
        // (no text shows `g`, so the retarget moves no layout)
        let component = TARGETS
            .replace(
                "  resource g =",
                &format!("  task tick {task}\n    after(10, pickB)\n  resource g ="),
            )
            .replace("      text `${width} ${current(g)}` testId=\"out\"\n", "");
        let mut r = boot(&component);
        assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8, "{task}");
        let at = r.now_ms() + 10.0;
        r.advance(at).unwrap();
        assert_eq!(deliver(&mut r), renews, "{task}");
    }
}

#[test]
fn a_refused_delivery_leaves_the_fact_non_current() {
    // Publishing `b`'s width divides by zero until `fix` runs: the refused delivery publishes
    // nothing, so a later commit still reads `g` as non-current, and the next delivery after
    // the fix publishes it
    let mut r = boot(
        "component App
  state target = \"a\"
  state offset = 0
  state pokes = 0
  action pickB
    target = \"b\"
  action fix
    offset = 1
  action poke
    pokes = pokes + 1
  resource g = exactGeometry(target) as shape Hero
  derive width = match g.frame { case some(f) => f.width, case none => 0 }
  derive bad = 1 / (width - 200 + offset)
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      button \"B\" press=pickB testId=\"pick-b\"
      button \"Fix\" press=fix testId=\"fix\"
      button \"Poke\" press=poke testId=\"poke\"
      text `${width} ${current(g)} ${pokes} ${bad}` testId=\"out\"
",
    );
    assert!(deliver(&mut r));
    press(&mut r, "pick-b");
    let root = r.roots()[0];
    r.kernel_mut()
        .compute_layout(root, Offer::definite(400.0, 800.0))
        .unwrap();
    assert!(
        r.refresh_geometry().is_err(),
        "publishing 200 divides by zero"
    );
    press(&mut r, "poke");
    assert!(
        text(&r, "out").starts_with("100 false 1"),
        "{}",
        text(&r, "out")
    );
    press(&mut r, "fix");
    assert!(deliver(&mut r));
    assert!(
        text(&r, "out").starts_with("200 true"),
        "{}",
        text(&r, "out")
    );
}

#[test]
fn a_fact_its_own_delivery_retargets_stays_owed() {
    // The delivery that publishes `h` retargets `g` within its own commit: the answer selected
    // for `g`'s old target is not installed for the new one, and the comparison stays owed at
    // the same layout count
    let mut r = boot(
        "component App
  resource h = exactGeometry(\"h\") as shape Hero
  derive target = match h.frame { case some(f) => \"b\", case none => \"a\" }
  resource g = exactGeometry(target) as shape Hero
  derive width = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id=\"h\" width=10 height=10
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      text `${width} ${current(g)}` testId=\"out\"
",
    );
    assert!(deliver(&mut r));
    assert!(text(&r, "out").ends_with("false"), "{}", text(&r, "out"));
    assert!(
        r.refresh_geometry().unwrap().is_some(),
        "owed at the same layout count"
    );
    assert_eq!(text(&r, "out"), "200 true");
}

#[test]
fn a_member_added_again_reads_unavailable_until_the_counted_delivery() {
    // A member that leaves and comes back takes a new row: it does not inherit the published
    // answer of the row it reuses
    let mut r = boot(
        "component App
  state ids: string[] = [\"a\"]
  state pokes = 0
  action add
    ids = [\"a\"]
  action clear
    ids = []
  action poke
    pokes = pokes + 1
  resource gs = exactGeometry(id) for id in ids as shape Hero
  view
    column
      column id=\"a\" width=100 height=10
      button \"Add\" press=add testId=\"add\"
      button \"Clear\" press=clear testId=\"clear\"
      button \"Poke\" press=poke testId=\"poke\"
      text `${current(gs)} ${pokes}` testId=\"out\"
",
    );
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "true 0");
    press(&mut r, "clear");
    assert_eq!(text(&r, "out"), "true 0", "removing a member owes nothing");
    press(&mut r, "add");
    press(&mut r, "poke");
    assert_eq!(text(&r, "out"), "false 1");
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "true 1");
}

#[test]
fn a_still_layout_delivers_once_for_the_facts_shown_when_the_budget_begins() {
    // `mark_inputs` publishes the boot's answers, read before any layout; the first layout
    // measures them once, and a layout that moves nothing delivers nothing. A list asks
    // nothing itself: only its members are measured
    let mut r = boot(
        "component App
  resource g = exactGeometry(\"a\") as shape Hero
  resource gs = exactGeometry(id) for id in [\"a\", \"b\"] as shape Hero
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      text `${current(g)} ${current(gs)}` testId=\"out\"
",
    );
    assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 1);
    assert_eq!(text(&r, "out"), "true true");
}

#[test]
fn a_fact_that_wakes_stays_non_current_until_the_counted_delivery() {
    // A fact kept across idleness answers nothing until a fresh one lands (LLP 1161.001 D1):
    // under the budget only the counted delivery lands it, an unchanged answer included
    let mut r = boot(
        "component App
  state shown = true
  action hide
    shown = false
  action show
    shown = true
  resource g = exactGeometry(\"a\") when shown as shape Hero
  view
    column
      column id=\"a\" width=100 height=10
      button \"Hide\" press=hide testId=\"hide\"
      button \"Show\" press=show testId=\"show\"
      text `${current(g)}` testId=\"out\"
",
    );
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "true");
    press(&mut r, "hide");
    press(&mut r, "show");
    assert_eq!(text(&r, "out"), "false");
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "true");
}

#[test]
fn independent_work_that_wakes_an_owed_fact_renews_the_budget() {
    // `g` is owed already, retargeted by a press no input identifies, and asleep; the boot's
    // timer wakes it, which asks it anew though nothing it shows moves
    let mut r = boot(
        "component App
  state target = \"a\"
  state shown = true
  action pickB
    target = \"b\"
  action hide
    shown = false
  action show
    shown = true
  task tick mount
    after(10, show)
  resource g = exactGeometry(target) when shown as shape Hero
  resource grow = exactGeometry(\"grow\") as shape Hero
  derive last = match grow.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      column id=\"grow\" width=(last + 1) height=10
      button \"B\" press=pickB testId=\"pick-b\"
      button \"Hide\" press=hide testId=\"hide\"
",
    );
    assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
    press(&mut r, "pick-b");
    press(&mut r, "hide");
    assert!(!deliver(&mut r));
    let at = r.now_ms() + 10.0;
    r.advance(at).unwrap();
    assert!(deliver(&mut r), "the wake renews");
}

#[test]
fn independent_work_that_retargets_an_owed_fact_renews_the_budget() {
    // `g` is owed already, retargeted to `b` by a press no input identifies; the boot's timer
    // retargets it to `c`, a new ask, though nothing it shows moves
    let mut r = boot(
        "component App
  state target = \"a\"
  action pickB
    target = \"b\"
  action pickC
    target = \"c\"
  task tick mount
    after(10, pickC)
  resource g = exactGeometry(target) as shape Hero
  resource grow = exactGeometry(\"grow\") as shape Hero
  derive last = match grow.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      column id=\"c\" width=300 height=10
      column id=\"grow\" width=(last + 1) height=10
      button \"B\" press=pickB testId=\"pick-b\"
",
    );
    assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
    press(&mut r, "pick-b");
    assert!(!deliver(&mut r));
    let at = r.now_ms() + 10.0;
    r.advance(at).unwrap();
    assert!(deliver(&mut r), "the new ask renews");
}

#[test]
fn a_refused_commit_puts_the_facts_freshness_back() {
    // `pickBad` retargets `g` in a commit that divides by zero: the refusal restores the
    // target and `g`'s freshness with it, so a later commit reads `g` as current and nothing
    // is owed
    let mut r = boot(
        "component App
  state target = \"a\"
  state boom = 1
  state pokes = 0
  action pickBad
    target = \"b\"
    boom = 0
  action poke
    pokes = pokes + 1
  resource g = exactGeometry(target) as shape Hero
  derive width = match g.frame { case some(f) => f.width, case none => 0 }
  derive bad = 1 / (boom + width - width)
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      button \"Bad\" press=pickBad testId=\"pick-bad\"
      button \"Poke\" press=poke testId=\"poke\"
      text `${width} ${current(g)} ${pokes} ${bad}` testId=\"out\"
",
    );
    assert!(deliver(&mut r));
    let bad = view(&r, "pick-bad");
    let _ = r.dispatch(bad, Event::Press);
    assert_eq!(text(&r, "out"), "100 true 0 1", "refused");
    press(&mut r, "poke");
    assert_eq!(text(&r, "out"), "100 true 1 1");
    assert!(!deliver(&mut r), "nothing owed");
}

#[test]
fn a_fact_that_sleeps_is_non_current_in_the_view_and_in_logic() {
    // (`settled` reads `current(g)` within the settlement, the text after it)
    let mut r = boot(
        "component App
  state open = true
  action sleep
    open = false
  resource g = exactGeometry(\"a\") when open as shape Hero
  derive settled = current(g)
  view
    column
      column id=\"a\" width=100 height=10
      button \"Sleep\" press=sleep testId=\"sleep\"
      text `${current(g)} ${settled}` testId=\"out\"
",
    );
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "true true");
    press(&mut r, "sleep");
    assert_eq!(text(&r, "out"), "false false");
}

#[test]
fn a_fact_its_own_delivery_puts_to_sleep_is_not_published() {
    // The delivery that publishes `h` closes `g`'s gate in its own commit: `g`'s answer for
    // `b` is never installed, so `g` keeps `a`'s, not current
    let mut r = boot(
        "component App
  state target = \"a\"
  state pokes = 0
  action pickB
    target = \"b\"
  action poke
    pokes = pokes + 1
  resource h = exactGeometry(\"h\") as shape Hero
  derive open = match h.frame { case some(f) => f.width < 15, case none => true }
  resource g = exactGeometry(target) when open as shape Hero
  derive width = match g.frame { case some(f) => f.width, case none => 0 }
  derive settled = current(g)
  view
    column
      column id=\"h\" width=(10 + pokes * 10) height=10
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      button \"B\" press=pickB testId=\"pick-b\"
      button \"Poke\" press=poke testId=\"poke\"
      text `${width} ${current(g)} ${settled}` testId=\"out\"
",
    );
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "100 true true");
    press(&mut r, "pick-b");
    press(&mut r, "poke");
    assert!(deliver(&mut r), "`h` is published");
    assert_eq!(text(&r, "out"), "100 false false");
}

#[test]
fn a_candidate_its_own_delivery_puts_to_sleep_charges_nothing() {
    // The eighth delivery's only candidate, `grow`, sleeps as its commit samples the clock: no
    // answer reached logic, so the eighth correction is still there for `extra`
    let mut r = boot(
        "component App
  state later = false
  action openLater
    later = true
  resource grow = exactGeometry(\"grow\") when performanceNow() < 10 as shape Hero
  resource extra = exactGeometry(\"extra\") when later as shape Hero
  derive last = match grow.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id=\"grow\" width=(last + 1) height=10
      column id=\"extra\" width=20 height=10
      button \"Later\" press=openLater testId=\"later\"
",
    );
    for _ in 0..7 {
        assert!(deliver(&mut r));
    }
    let before = r.shown_resource("grow").cloned();
    r.set_live_clock(Some(Box::new(|| 10.0)));
    deliver(&mut r);
    assert_eq!(r.shown_resource("grow"), before.as_ref(), "never installed");
    press(&mut r, "later");
    assert!(deliver(&mut r), "the eighth correction");
}

/// Answers `sampleTarget` and `resetTarget` from the store, so one commit's settlement asks
/// `g` for `b` and then, after `resetTarget`'s write, for `a` again.
struct Resetting;
impl DataSource for Resetting {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        panic!("queried {source}")
    }
    fn grants(&self) -> &str {
        "secret.keep reset"
    }
    fn answer(
        &mut self,
        store: &mut exact_runner::Store,
        source: &str,
        args: &[Value],
    ) -> Result<exact_runner::Answer, DataError> {
        let armed = args[0] == Value::Bool(true);
        let reset = store.get("reset").is_some();
        let value = match source {
            "sampleTarget" => Value::str(if armed && !reset { "b" } else { "a" }),
            _ => {
                if armed && args[1] == Value::Bool(false) && !reset {
                    store.set("reset", "yes")?;
                }
                Value::Bool(true)
            }
        };
        Ok(exact_runner::Answer::Now(value))
    }
}

#[test]
fn an_ask_its_own_commit_undoes_owes_nothing() {
    // The boot's timer arms `target`, whose settlement asks `g` for `b` and, once `reset`
    // writes, for `a` again: the commit stands asking what `g` published, so `g` stays current
    // and the spent budget is not renewed
    let component = "component App
  state armed = false
  action arm
    armed = true
  task tick mount
    after(10, arm)
  resource target = sampleTarget(armed) as shape string
  resource g = exactGeometry(target) as shape Hero
  resource reset = resetTarget(armed, current(g)) as shape bool
  resource grow = exactGeometry(\"grow\") as shape Hero
  derive last = match grow.frame { case some(f) => f.width, case none => 0 }
  derive fresh = current(g)
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      column id=\"grow\" width=(last + 1) height=10
";
    let mut r = Runner::boot(
        contract::compile(&format!("{SHAPES}{component}")).unwrap(),
        boxed(Resetting),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.mark_inputs(true);
    let deliver = |r: &mut Runner<Box<dyn DataSource>>| {
        let root = r.roots()[0];
        r.kernel_mut()
            .compute_layout(root, Offer::definite(400.0, 800.0))
            .unwrap();
        r.refresh_geometry().unwrap().is_some()
    };
    assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
    let at = r.now_ms() + 10.0;
    let receipts = r.advance(at).unwrap();
    assert!(!receipts[0].layout_invalidated);
    assert_eq!(r.resource("reset"), Some(&Value::Bool(true)), "it wrote");
    assert_eq!(r.resource("target"), Some(&Value::str("a")));
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(true)));
    assert!(!deliver(&mut r), "not renewed");
}

#[test]
fn a_delivery_whose_answer_reached_logic_is_charged_though_its_commit_asks_anew() {
    // The eighth delivery serves `g`'s answer for `b`; `reset` writes from it, so `target` moves
    // `g` to `a` in a later pass and `g` is published for neither. The answer reached logic, so
    // the delivery spends the eighth correction and `extra` is held
    let component = "component App
  state armed = false
  state later = false
  action arm
    armed = true
  action openLater
    later = true
  resource target = sampleTarget(armed) as shape string
  resource g = exactGeometry(target) when armed as shape Hero
  resource reset = resetTarget(armed, !g.available) as shape bool
  resource grow = exactGeometry(\"grow\") when !armed as shape Hero
  resource extra = exactGeometry(\"extra\") when later as shape Hero
  derive last = match grow.frame { case some(f) => f.width, case none => 0 }
  derive fresh = current(g)
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      column id=\"grow\" width=(last + 1) height=10
      column id=\"extra\" width=20 height=10
      button \"Arm\" press=arm testId=\"arm\"
      button \"Later\" press=openLater testId=\"later\"
";
    let mut r = Runner::boot(
        contract::compile(&format!("{SHAPES}{component}")).unwrap(),
        boxed(Resetting),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.mark_inputs(true);
    let deliver = |r: &mut Runner<Box<dyn DataSource>>| {
        let root = r.roots()[0];
        r.kernel_mut()
            .compute_layout(root, Offer::definite(400.0, 800.0))
            .unwrap();
        r.refresh_geometry().unwrap().is_some()
    };
    for _ in 0..7 {
        assert!(deliver(&mut r));
    }
    let arm = view_of(&r, "arm");
    r.dispatch(arm, Event::Press).unwrap();
    assert!(deliver(&mut r));
    assert_eq!(r.store().get("reset"), Some("yes"), "it reached logic");
    assert_eq!(r.resource("target"), Some(&Value::str("a")));
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
    let later = view_of(&r, "later");
    r.dispatch(later, Event::Press).unwrap();
    assert!(!deliver(&mut r), "the budget is spent");
}

#[test]
fn a_list_restores_only_for_the_members_its_delivery_compared() {
    // The delivery that restores `gs` over `a` publishes `h`, which empties `gs` in the same
    // commit: the emptied list was not what it compared, so it stays non-current, owed at the
    // same layout count
    let mut r = boot(
        "component App
  state add = false
  action include
    add = true
  resource h = exactGeometry(\"signal\") as shape Hero
  derive ids = (add && !h.available) ? [\"a\"] : []
  resource gs = exactGeometry(id) for id in ids as shape Hero
  derive settled = current(gs)
  view
    column
      column id=\"signal\" width=10 height=10
      column id=\"a\" width=100 height=10
      button \"Add\" press=include testId=\"add\"
      text `${current(gs)} ${settled}` testId=\"out\"
",
    );
    press(&mut r, "add");
    assert_eq!(text(&r, "out"), "false false");
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "false false");
    assert!(
        r.refresh_geometry().unwrap().is_some(),
        "owed at the same layout count"
    );
    assert_eq!(text(&r, "out"), "true true");
}

#[test]
fn a_reader_of_each_geometry_source_mounted_later_reads_unavailable() {
    // Each source's own unavailable answer, so a shape that declares its fields takes it
    for (source, fields) in [
        ("exactGeometry(\"a\")", "  generation: number\n"),
        ("exactNativeChain(\"a\")", "  entries: option<Target[]>\n"),
        (
            "exactSafeAreaUnsettled()",
            "  count: number\n  ids: string[]\n",
        ),
    ] {
        let component = format!(
            "shape Target
  id: number
shape Late
  available: bool
{fields}component App
  state open = false
  action show
    open = true
  resource g = {source} when open as shape Late
  view
    column
      column id=\"a\" width=100 height=10
      button \"Show\" press=show testId=\"show\"
      text `${{g.available}}` testId=\"out\"
"
        );
        let mut r = boot(&component);
        assert!(!deliver(&mut r), "{source}");
        press(&mut r, "show");
        assert_eq!(text(&r, "out"), "false", "{source}");
        assert!(r.refresh_geometry().unwrap().is_some(), "{source}");
    }
}

#[test]
fn a_refused_delivery_waits_for_a_layout_or_a_renewal() {
    // The refused delivery's own commit retargets `g`; putting that back leaves nothing owed,
    // so a refresh with no layout compares nothing
    let mut r = boot(
        "component App
  resource h = exactGeometry(\"h\") as shape Hero
  resource g = exactGeometry(h.available ? \"b\" : \"a\") as shape Hero
  derive width = match g.frame { case some(f) => f.width, case none => 0 }
  derive guard = 1 / ((h.available ? 0 : 1) + width - width)
  view
    column
      column id=\"h\" width=10 height=10
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
",
    );
    let root = r.roots()[0];
    r.kernel_mut()
        .compute_layout(root, Offer::definite(400.0, 800.0))
        .unwrap();
    assert!(r.refresh_geometry().is_err(), "divides by zero");
    assert!(matches!(r.refresh_geometry(), Ok(None)));
}

/// `source` with its type erased, so the tests that need a source of their own share one
/// runner instantiation (`docs/testing.md`).
fn boxed(source: impl DataSource + 'static) -> Box<dyn DataSource> {
    Box::new(source)
}

/// A data source whose module never loads.
struct Unready;
impl DataSource for Unready {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        panic!("queried {source}")
    }
    fn ready(&self) -> bool {
        false
    }
}

#[test]
fn a_baked_answer_never_answers_a_reader_mounted_later() {
    // `g`'s bake measured 777 for `a`; opened after the budget began while the data source
    // cannot answer, it reads unavailable as any reader mounted later does
    use exact_plan::{builder::PlanBuilder, ResourcesId};
    let component = "component App
  state open = false
  action show
    open = true
  resource g = exactGeometry(\"a\") when open as shape Hero
  derive width = match g.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id=\"a\" width=100 height=10
      button \"Show\" press=show testId=\"show\"
";
    let plan = contract::compile(&format!("{SHAPES}{component}")).unwrap();
    let mut builder = PlanBuilder::from_plan(plan);
    let frame = [0.0, 0.0, 777.0, 10.0].map(Value::Number).to_vec();
    let baked = Value::record(vec![
        Value::Bool(true),
        Value::Number(1.0),
        Value::some(Value::record(frame)),
    ]);
    builder.set_resource_initial(ResourcesId(0), &baked);
    builder.set_resource_initial_args(ResourcesId(0), &[Value::str("a")]);
    let mut r = Runner::boot(
        builder.finish().unwrap(),
        boxed(Unready),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.mark_inputs(true);
    let show = view_of(&r, "show");
    r.dispatch(show, Event::Press).unwrap();
    assert_eq!(r.derive("width"), Some(&Value::Number(0.0)));
}

#[test]
fn the_budget_begins_with_the_arguments_a_baked_answer_answers() {
    // The bake answered `g` for `a`; the session asks `b` while its data source cannot answer:
    // the baked answer is not current before the budget begins, and not after
    let component = "component App
  state target = \"a\" persist
  state pokes = 0
  action poke
    pokes = pokes + 1
  resource g = exactGeometry(target) as shape Hero
  derive fresh = current(g)
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      button \"Poke\" press=poke testId=\"poke\"
";
    let plan = contract::compile(&format!("{SHAPES}{component}")).unwrap();
    let mut r = Runner::boot_stored(
        contract::bake(plan, NoData).unwrap(),
        boxed(Unready),
        Kernel::with_monospace(),
        vec![("exact.state.target".into(), b"\"b\"".to_vec())],
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
    r.mark_inputs(true);
    let poke = view_of(&r, "poke");
    r.dispatch(poke, Event::Press).unwrap();
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
}

#[test]
fn a_checkpoint_and_a_reload_save_a_held_answer_with_its_own_arguments() {
    // `g` holds `a`'s width while it asks `b`: a document checkpoint and a reload's carry save
    // it as `a`'s, so a session booted from either for `b` does not read `a`'s width as current
    let component = "component App
  state target = \"a\" persist
  action pickB
    target = \"b\"
  resource g = exactGeometry(target) as shape Hero
  derive width = match g.frame { case some(f) => f.width, case none => 0 }
  derive fresh = current(g)
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"b\" width=200 height=10
      button \"B\" press=pickB testId=\"pick-b\"
";
    let mut r = boot(component);
    assert!(deliver(&mut r));
    press(&mut r, "pick-b");
    assert_eq!(r.derive("width"), Some(&Value::Number(100.0)));
    let carried = r.carry().resources;
    let g = carried.iter().find(|(name, ..)| name == "g").unwrap();
    assert_eq!(g.2, vec![Value::str("a")]);
    let checkpoint = r.document_checkpoint("/");
    let again = Runner::boot_checkpoint(
        contract::compile(&format!("{SHAPES}{component}")).unwrap(),
        NoData,
        Kernel::with_monospace(),
        &checkpoint,
        vec![("exact.state.target".into(), b"\"b\"".to_vec())],
        Default::default(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_ne!(again.derive("width"), Some(&Value::Number(100.0)));
}

#[test]
fn marking_again_refills_the_budget_and_keeps_the_freshness() {
    let mut r = boot(&TARGETS.replace("width=(last + 1)", "width=10"));
    assert!(deliver(&mut r));
    press(&mut r, "pick-b");
    r.mark_inputs(true);
    press(&mut r, "pick-b");
    assert_eq!(text(&r, "out"), "100 false");
}

#[test]
fn a_reader_mounted_while_the_budget_is_spent_reads_the_last_publications_generation() {
    // The layouts that the spent budget holds move nothing a remounted reader shows
    let mut r = boot(
        "component App
  state ids: string[] = []
  action add
    ids = [\"a\"]
  action clear
    ids = []
  resource gs = exactGeometry(id) for id in ids as shape Hero
  resource grow = exactGeometry(\"grow\") as shape Hero
  derive last = match grow.frame { case some(f) => f.width, case none => 0 }
  derive generation = gs.map(g => g.generation.toString()).join(\",\")
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"grow\" width=(last + 1) height=10
      button \"Add\" press=add testId=\"add\"
      button \"Clear\" press=clear testId=\"clear\"
      text `${generation}` testId=\"out\"
",
    );
    assert_eq!((0..20).take_while(|_| deliver(&mut r)).count(), 8);
    let mut shown = Vec::new();
    for _ in 0..3 {
        press(&mut r, "add");
        shown.push(text(&r, "out"));
        press(&mut r, "clear");
        assert!(!deliver(&mut r));
    }
    assert!(shown.iter().all(|s| *s == shown[0]), "{shown:?}");
}

fn view_of<D: DataSource>(r: &Runner<D>, test_id: &str) -> ViewId {
    let key = r.kernel().find_by_test_id(test_id)[0];
    r.kernel().node_by_key(key).unwrap().id
}

#[test]
fn a_list_with_a_repeated_key_is_current_alike_in_the_view_and_in_logic() {
    // Both positions keyed `a` share one member, which the list's restoration counts once
    let mut r = boot(
        "component App
  state ids: string[] = []
  action add
    ids = [\"a\", \"a\"]
  resource gs = exactGeometry(id) for id in ids as shape Hero
  derive fresh = current(gs)
  view
    column
      column id=\"a\" width=100 height=10
      button \"Add\" press=add testId=\"add\"
      text `${current(gs)} ${fresh}` testId=\"out\"
",
    );
    press(&mut r, "add");
    assert_eq!(text(&r, "out"), "false false");
    assert!(deliver(&mut r));
    assert_eq!(text(&r, "out"), "true true");
}

/// Answers from the store: once `writeFromChild` (a child component's own resource) or
/// `closeAfterWidth` past 120 has written, `readRoster` lists `new`, `readTarget` reads `b` and
/// `readOpen` reads false.
struct Writing;
impl DataSource for Writing {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        panic!("queried {source}")
    }
    fn grants(&self) -> &str {
        "secret.keep changed"
    }
    fn answer(
        &mut self,
        store: &mut exact_runner::Store,
        source: &str,
        args: &[Value],
    ) -> Result<exact_runner::Answer, DataError> {
        let changed = store.get("changed").is_some();
        let value = match source {
            "readRoster" => Value::list(changed.then(|| Value::str("new")).into_iter().collect()),
            "readTarget" => Value::str(if changed { "b" } else { "a" }),
            "readOpen" => Value::Bool(!changed),
            "writeFromChild" => {
                store.set("changed", "true")?;
                Value::Bool(true)
            }
            "closeAfterWidth" => {
                if matches!(args.first(), Some(Value::Number(n)) if *n > 120.0) {
                    store.set("changed", "true")?;
                }
                Value::Bool(true)
            }
            _ => Value::Bool(true),
        };
        Ok(exact_runner::Answer::Now(value))
    }
}

/// `component` under [`SHAPES`] with [`Writing`] and two children: `Writer`, which writes, and
/// `FollowUp`, whose own ask makes a later settlement of the same commit.
fn boot_writing(component: &str) -> Runner<Box<dyn DataSource>> {
    let children = "component Writer
  resource commit = writeFromChild() as shape bool
  view
    text \"Writer\"
component FollowUp
  resource follow = followUp() as shape bool
  view
    text \"Follow-up\"
";
    let source = format!("{SHAPES}{component}{children}");
    let mut r = Runner::boot(
        contract::compile(&source).unwrap(),
        boxed(Writing),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.mark_inputs(true);
    r
}

fn deliver_boxed(r: &mut Runner<Box<dyn DataSource>>) -> bool {
    let root = r.roots()[0];
    r.kernel_mut()
        .compute_layout(root, Offer::definite(400.0, 800.0))
        .unwrap();
    r.refresh_geometry().unwrap().is_some()
}

#[test]
fn a_list_restoration_that_reached_logic_is_charged() {
    // The eighth delivery restores the emptied `gs`, whose `current(gs)` mounts `Writer`; its
    // write gives `gs` a new member in a later settlement of the same commit, so `gs` ends
    // non-current. The restoration reached logic, so the delivery spends the eighth correction
    let mut r = boot_writing(
        "component App
  state phase = 0
  action add
    phase = 1
  action clear
    phase = 2
  resource grow = exactGeometry(\"grow\") when phase == 0 as shape Hero
  resource roster = readRoster() as shape string[]
  derive ids = phase == 1 ? [\"old\"] : (phase == 2 ? roster : [])
  resource gs = exactGeometry(\"a\") for id in ids key=id as shape Hero
  derive last = match grow.frame { case some(f) => f.width, case none => 0 }
  derive fresh = current(gs)
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"grow\" width=(last + 1) height=10
      if phase == 2 && current(gs)
        Writer()
      if roster.length > 0
        FollowUp()
      button \"Add\" press=add testId=\"add\"
      button \"Clear\" press=clear testId=\"clear\"
",
    );
    for _ in 0..7 {
        assert!(deliver_boxed(&mut r));
    }
    for name in ["add", "clear"] {
        let button = view_of(&r, name);
        r.dispatch(button, Event::Press).unwrap();
    }
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
    assert!(r.refresh_geometry().unwrap().is_some());
    assert_eq!(
        r.resource("roster"),
        Some(&Value::list(vec![Value::str("new")]))
    );
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
    assert!(
        r.refresh_geometry().unwrap().is_none(),
        "the budget is spent"
    );
}

#[test]
fn a_fact_asked_anew_later_in_its_delivery_holds_its_last_publication() {
    // The delivery measures `a` at 150, which mounts `Writer`; its write moves `g` to `b` in a
    // later settlement of the same commit. `g` then holds what it last published, 100 for `a`,
    // not the 150 no commit published, until the delivery for `b`
    let mut r = boot_writing(
        "component App
  state enlarged = false
  action enlarge
    enlarged = true
  resource target = readTarget() as shape string
  resource g = exactGeometry(target) as shape Hero
  derive width = match g.frame { case some(f) => f.width, case none => 0 }
  derive fresh = current(g)
  view
    column
      column id=\"a\" width=(enlarged ? 150 : 100) height=10
      column id=\"b\" width=200 height=10
      if width > 120
        Writer()
      button \"Enlarge\" press=enlarge testId=\"enlarge\"
",
    );
    assert!(deliver_boxed(&mut r));
    assert_eq!(r.derive("width"), Some(&Value::Number(100.0)));
    let enlarge = view_of(&r, "enlarge");
    r.dispatch(enlarge, Event::Press).unwrap();
    assert!(deliver_boxed(&mut r));
    assert_eq!(r.resource("target"), Some(&Value::str("b")));
    assert_eq!(r.derive("width"), Some(&Value::Number(100.0)));
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
    assert!(r.refresh_geometry().unwrap().is_some());
    assert_eq!(r.derive("width"), Some(&Value::Number(200.0)));
}

#[test]
fn a_member_that_takes_a_row_in_its_delivery_does_not_take_the_old_members_answer() {
    // The delivery publishes `signal`, which lets `old` go and mounts `Writer`; in a later
    // settlement of the same commit `new` takes `old`'s row, asking the same fact. It is a new
    // reader: unavailable and non-current until the next delivery
    let mut r = boot_writing(
        "component App
  resource signal = exactGeometry(\"h\") as shape Hero
  resource roster = readRoster() as shape string[]
  derive ids = signal.available ? roster : [\"old\"]
  resource gs = exactGeometry(\"a\") for id in ids key=id as shape Hero
  derive fresh = current(gs)
  view
    column
      column id=\"a\" width=100 height=10
      column id=\"h\" width=10 height=10
      if signal.available
        Writer()
      if roster.length > 0
        FollowUp()
",
    );
    assert!(deliver_boxed(&mut r));
    assert_eq!(
        r.resource("roster"),
        Some(&Value::list(vec![Value::str("new")]))
    );
    let Some(Value::List(members)) = r.resource("gs") else {
        panic!("a list")
    };
    let [Value::Record(fields)] = members.as_ref() else {
        panic!("one member")
    };
    assert_eq!(fields[0], Value::Bool(false), "unavailable");
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
    assert!(r.refresh_geometry().unwrap().is_some());
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(true)));
}

#[test]
fn a_placeholder_the_boot_showed_is_measured_while_the_data_source_cannot_answer() {
    let component = "component App
  resource g = exactGeometry(\"a\") as shape Hero
  derive fresh = current(g)
  view
    column id=\"a\" width=100 height=10
";
    let mut r = Runner::boot(
        contract::compile(&format!("{SHAPES}{component}")).unwrap(),
        boxed(Unready),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
    r.mark_inputs(true);
    assert!(deliver_boxed(&mut r));
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(true)));
}

#[test]
fn a_list_not_current_when_the_budget_begins_stays_so_until_a_counted_delivery() {
    // Its one member is a placeholder; emptying the list leaves it non-current until a delivery
    let component = "component App
  state ids = [\"a\"]
  action clear
    ids = []
  resource gs = exactGeometry(id) for id in ids as shape Hero
  derive fresh = current(gs)
  view
    column
      column id=\"a\" width=100 height=10
      button \"Clear\" press=clear testId=\"clear\"
";
    let mut r = Runner::boot(
        contract::compile(&format!("{SHAPES}{component}")).unwrap(),
        boxed(Unready),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
    r.mark_inputs(true);
    let clear = view_of(&r, "clear");
    r.dispatch(clear, Event::Press).unwrap();
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
    assert!(r.refresh_geometry().unwrap().is_some());
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(true)));
}

#[test]
fn a_fact_its_delivery_serves_and_then_puts_to_sleep_keeps_the_answer_it_served() {
    // The delivery measures `a` at 150, which closes `g`'s gate in a later pass or a later
    // settlement of the same commit. Asleep, `g` keeps the 150 it showed, which is what it
    // publishes: the view, a reload's carry and its wake all read 150, non-current until the
    // next delivery
    for (how, close, child) in [
        (
            "a later pass",
            "  resource close = closeAfterWidth(width) as shape bool\n",
            "",
        ),
        (
            "a child's settlement",
            "",
            "      if width > 120\n        Writer()\n",
        ),
    ] {
        let mut r = boot_writing(&format!(
            "component App
  state enlarged = false
  state reopened = false
  action enlarge
    enlarged = true
  action wake
    reopened = true
  resource opened = readOpen() as shape bool
  resource g = exactGeometry(\"a\") when opened || reopened as shape Hero
  derive width = match g.frame {{ case some(f) => f.width, case none => 0 }}
  derive fresh = current(g)
{close}  view
    column
      column id=\"a\" width=(enlarged ? 150 : 100) height=10
{child}      button \"Enlarge\" press=enlarge testId=\"enlarge\"
      button \"Wake\" press=wake testId=\"wake\"
"
        ));
        assert!(deliver_boxed(&mut r));
        assert_eq!(r.derive("width"), Some(&Value::Number(100.0)), "{how}");
        let enlarge = view_of(&r, "enlarge");
        r.dispatch(enlarge, Event::Press).unwrap();
        assert!(deliver_boxed(&mut r));
        assert_eq!(r.resource("opened"), Some(&Value::Bool(false)), "{how}");
        assert_eq!(r.derive("width"), Some(&Value::Number(150.0)), "{how}");
        assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)), "{how}");
        let carried = r.carry().resources;
        let g = carried.iter().find(|(name, ..)| name == "g").unwrap();
        assert_eq!(
            (g.2.clone(), Some(&g.3)),
            (vec![Value::str("a")], r.resource("g")),
            "{how}"
        );
        let wake = view_of(&r, "wake");
        r.dispatch(wake, Event::Press).unwrap();
        assert_eq!(r.derive("width"), Some(&Value::Number(150.0)), "{how}");
        assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)), "{how}");
        assert!(r.refresh_geometry().unwrap().is_some(), "{how}");
        assert_eq!(r.derive("fresh"), Some(&Value::Bool(true)), "{how}");
    }
}
