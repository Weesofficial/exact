//! LLP 1123 D6's budget and a measurement the shape check refuses: it reaches logic as the
//! fact's failure through a counted delivery, once for each refusal that differs from the one
//! logic holds.

use super::geometry_delivery::{deliver, press, NoData, SHAPES};
use exact_kernel::VerticalBarEdge;
use exact_kernel::{BlockAxis, HostBlock, Kernel, Offer, OwnerChrome, OwnerUpdate};
use exact_plan::Value;
use exact_runner::{Event, Runner};

#[test]
fn a_measurement_the_shape_check_refuses_publishes_nothing_and_is_charged() {
    // The shape admits `leading` and `unspecified`; the owner reports `trailing` while `g`
    // owes a delivery for `b`. The refused measurement never shows: `g` keeps `a`'s answer,
    // non-current, and a reload carries it as `a`'s. It reaches logic as `g`'s failure, so the
    // eighth delivery spends the eighth correction
    let component = "shape Edges
  verticalBarEdge: option<enum<\"leading\", \"unspecified\">>
shape Fact
  available: bool
  chrome: option<Edges>
  frame: option<Rect>
component App
  state target = \"a\"
  state extra = false
  action openExtra
    extra = true
  action pickB
    target = \"b\"
  resource g = exactGeometry(target) as shape Fact
  derive fresh = current(g)
  resource grow = exactGeometry(\"grow\") when target == \"a\" as shape Fact
  resource other = exactGeometry(\"grow\") when extra as shape Fact
  derive last = match grow.frame { case some(f) => f.width, case none => 0 }
  view
    column
      column id=\"route\" width=120 height=40
        column id=\"a\" width=100 height=10
        column id=\"b\" width=110 height=10
      column id=\"grow\" width=(last + 1) height=10
      button \"B\" press=pickB testId=\"b\"
      button \"Extra\" press=openExtra testId=\"extra\"
";
    let plan = contract::compile(&format!("{SHAPES}{component}")).unwrap();
    let mut r = Runner::boot(
        contract::bake(plan, NoData).unwrap(),
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.mark_inputs(true);
    let route = r.kernel().find_by_id("route")[0];
    let route = r.kernel().arena().local_id(route.index);
    let block = HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(120.0),
        height: BlockAxis::Is(40.0),
    };
    r.kernel_mut().set_host_block(route, Some(block)).unwrap();
    let edge = |r: &mut Runner<NoData>, edge| {
        let chrome = OwnerChrome {
            vertical_bar_edge: Some(edge),
            ..Default::default()
        };
        let update = OwnerUpdate {
            chrome: Some(chrome),
            ..OwnerUpdate::default()
        };
        r.kernel_mut().update_owner(route, update).unwrap();
    };
    edge(&mut r, VerticalBarEdge::Leading);
    for _ in 0..7 {
        assert!(deliver(&mut r));
    }
    let answer_a = r.resource("g").cloned();
    press(&mut r, "b");
    edge(&mut r, VerticalBarEdge::Trailing);
    assert!(deliver(&mut r), "the refusal fails the resource");
    assert_eq!(r.resource("g"), answer_a.as_ref());
    assert_eq!(r.derive("fresh"), Some(&Value::Bool(false)));
    let carried = r.carry().resources;
    let g = carried.iter().find(|(name, ..)| name == "g").unwrap();
    assert_eq!(g.2, vec![Value::str("a")]);
    assert!(r.failed_resources().iter().any(|(name, _)| *name == "g"));
    press(&mut r, "extra");
    assert!(
        r.refresh_geometry().unwrap().is_none(),
        "the budget is spent"
    );
}

#[test]
fn a_branch_on_refused_measurements_stops_at_the_budget() {
    // Neither owner's edge fits the shape, so each measurement of `g` is refused and reaches
    // logic as its failure, whose message moves `driver`; its resize retargets `g` to the other
    // owner, whose refusal moves `driver` back. No input identifies any of it, so the budget's
    // eight corrections end the loop
    let component = "shape Edges
  verticalBarEdge: option<enum<\"unspecified\", \"absent\">>
shape Fact
  available: bool
  chrome: option<Edges>
component App
  state target = \"a\"
  resource g = exactGeometry(target) as shape Fact
  derive diagnostic = match failure(g) { case some(f) => f.message, case none => \"\" }
  derive band = diagnostic == \"\" ? 300 : (diagnostic.includes(\"leading\") ? 100 : 200)
  action follow(w: number, h: number, r: DOMRectReadOnly)
    if failed(g)
      target = target == \"a\" ? \"b\" : \"a\"
  view
    column
      column id=\"left\" width=120 height=40
        column id=\"a\" width=100 height=10
      column id=\"right\" width=120 height=40
        column id=\"b\" width=100 height=10
      column id=\"driver\" width=band height=10 resize=follow
";
    let plan = contract::bake(contract::compile(component).unwrap(), NoData).unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.mark_inputs(true);
    let block = HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(120.),
        height: BlockAxis::Is(40.),
    };
    for (id, edge) in [
        ("left", VerticalBarEdge::Leading),
        ("right", VerticalBarEdge::Trailing),
    ] {
        let root = r.kernel().find_by_id(id)[0];
        let root = r.kernel().arena().local_id(root.index);
        r.kernel_mut().set_host_block(root, Some(block)).unwrap();
        let chrome = OwnerChrome {
            vertical_bar_edge: Some(edge),
            ..Default::default()
        };
        let update = OwnerUpdate {
            chrome: Some(chrome),
            ..OwnerUpdate::default()
        };
        r.kernel_mut().update_owner(root, update).unwrap();
    }
    let layout = |r: &mut Runner<NoData>| {
        let root = r.roots()[0];
        r.kernel_mut()
            .compute_layout(root, Offer::definite(400., 800.))
            .unwrap();
    };
    layout(&mut r);
    let mut deliveries = 0;
    for _ in 0..20 {
        for (view, rect, _) in r.resize_due(0) {
            let resized = r.resize_delivered(view, rect);
            if resized
                && r.dispatch(view, Event::Resize(rect))
                    .unwrap()
                    .layout_invalidated
            {
                layout(&mut r);
            }
        }
        let Some(receipt) = r.refresh_geometry().unwrap() else {
            break;
        };
        deliveries += 1;
        if !receipt.layout_invalidated {
            break;
        }
        layout(&mut r);
    }
    assert!((2..=8).contains(&deliveries), "{deliveries}");
}

/// `g` reads `a`, under an owner whose edge the shape admits only as `leading`, and `h` reads a
/// box half as wide as its wrapper, which a press widens. The shape reads `generation`, the
/// layout count each measurement carries.
const OWNED: &str = "shape Edges
  verticalBarEdge: option<enum<\"leading\", \"unspecified\">>
shape Fact
  available: bool
  generation: number
  chrome: option<Edges>
  frame: option<Rect>
component App
  state wide = false
  action widen
    wide = true
  resource g = exactGeometry(\"a\") as shape Fact
  resource h = exactGeometry(\"h\") as shape Fact
  derive failing = failed(g)
  derive half = match h.frame { case some(f) => f.width, case none => -1 }
  view
    column
      column id=\"route\" width=120 height=40
        column id=\"a\" width=100 height=10
      column id=\"wrap\" width=(wide ? 300 : 200) height=10
        column id=\"h\" width=\"50%\" height=10
      button \"Widen\" press=widen testId=\"widen\"
";

/// [`OWNED`] with the owner's edge `leading`, delivered, and then the budget on.
fn owned() -> Runner<NoData> {
    let plan = contract::compile(&format!("{SHAPES}{OWNED}")).unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    edge(&mut r, VerticalBarEdge::Leading);
    assert!(deliver(&mut r));
    r.mark_inputs(true);
    r
}

/// The owner of `route` reports `edge`.
fn edge(r: &mut Runner<NoData>, edge: VerticalBarEdge) {
    let route = r.kernel().find_by_id("route")[0];
    let route = r.kernel().arena().local_id(route.index);
    let block = HostBlock {
        tactic: Default::default(),
        width: BlockAxis::Is(120.0),
        height: BlockAxis::Is(40.0),
    };
    r.kernel_mut().set_host_block(route, Some(block)).unwrap();
    let chrome = OwnerChrome {
        vertical_bar_edge: Some(edge),
        ..Default::default()
    };
    let update = OwnerUpdate {
        chrome: Some(chrome),
        ..OwnerUpdate::default()
    };
    r.kernel_mut().update_owner(route, update).unwrap();
}

/// Lays out at `width` and delivers: whether the delivery committed.
fn deliver_at(r: &mut Runner<NoData>, width: f32) -> bool {
    let root = r.roots()[0];
    r.kernel_mut()
        .compute_layout(root, Offer::definite(width, 800.0))
        .unwrap();
    r.refresh_geometry().unwrap().is_some()
}

#[test]
fn a_refusal_that_does_not_change_is_charged_once() {
    // The owner reports `trailing`, which the shape refuses, and keeps reporting it through ten
    // layouts no input identifies: logic gets the failure once, and the budget it leaves still
    // delivers `h` when a press no input identifies widens its wrapper
    let mut r = owned();
    edge(&mut r, VerticalBarEdge::Trailing);
    let charged = (0..10)
        .filter(|k| deliver_at(&mut r, 400.0 + *k as f32))
        .count();
    assert_eq!(charged, 1);
    assert_eq!(r.derive("failing"), Some(&Value::Bool(true)));
    press(&mut r, "widen");
    assert!(deliver_at(&mut r, 409.0));
    assert_eq!(r.derive("half"), Some(&Value::Number(150.0)));
}

#[test]
fn a_refusal_that_ends_publishes_the_answer_again() {
    // The owner's refused edge goes back to `leading`, the value `g` last published: the row
    // still differs from what logic holds, its failure, so one delivery clears it
    let mut r = owned();
    edge(&mut r, VerticalBarEdge::Trailing);
    assert!(deliver_at(&mut r, 401.0));
    assert_eq!(r.derive("failing"), Some(&Value::Bool(true)));
    edge(&mut r, VerticalBarEdge::Leading);
    assert!(deliver_at(&mut r, 402.0));
    assert_eq!(r.derive("failing"), Some(&Value::Bool(false)));
}
