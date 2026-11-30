//! Live width media query evaluation (`@media`, LLP 1048.003 D3, expo/exact#2256)
//! on the painted host: mount at initial viewport, breakpoint crossings without
//! `exactViewport()`, restoration and unbacked-property clearing, cascade ordering,
//! and `@media` inside `for` loops.

use exact_kernel::StyleId;
use exact_painted::{presenter::PainterChoice, Presenter};
use std::path::PathBuf;

fn boot(source: &str, viewport: (f32, f32)) -> Presenter<()> {
    let (p, error) = Presenter::boot_with(
        &contract::compile(source).unwrap().encode(),
        (),
        viewport,
        1.,
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/caltrain")),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    p
}

fn id(p: &Presenter<()>, name: &str) -> u32 {
    let key = p.host().kernel().find_by_test_id(name)[0];
    p.host().kernel().node_by_key(key).unwrap().id
}

#[test]
fn responsive_layout_switches_at_breakpoints_restores_base_and_clears_unbacked_styles() {
    let mut p = boot(
        r##"component App
  view
    box testId="shell" display="flex" flex-direction="column" box-sizing="border-box" width="100%" padding-left=12
      @media (min-width: 900px)
        flex-direction="row"
        padding-left=32
        border-left-width=4
        border-left-style="solid"
      box testId="sidebar" display="none" width=240 height=100
        @media (min-width: 900px)
          display="flex"
      box testId="main" height=100
        @media (min-width: 900px)
          flex=1
"##,
        (400.0, 600.0),
    );
    let shell = id(&p, "shell");
    let sidebar = id(&p, "sidebar");
    let main = id(&p, "main");

    // Narrow mount (400px < 900px): sidebar hidden, main full width minus 12px padding, no border.
    assert_eq!(p.rect_of(sidebar), None);
    assert_eq!(p.rect_of(main), Some((12.0, 0.0, 388.0, 100.0)));
    assert!(!p
        .host()
        .kernel()
        .node(shell)
        .unwrap()
        .style
        .mask
        .has(StyleId::BorderWidthLeft));

    // Resize across breakpoint to 1200px: row layout, sidebar 240px, padding-left 32, border-left 4.
    assert!(p.resize(1200.0, 600.0).is_none());
    let epoch_wide = p.host().kernel().epoch();
    assert_eq!(p.rect_of(sidebar), Some((36.0, 0.0, 240.0, 100.0)));
    assert_eq!(p.rect_of(main), Some((276.0, 0.0, 924.0, 100.0)));
    assert!(p
        .host()
        .kernel()
        .node(shell)
        .unwrap()
        .style
        .mask
        .has(StyleId::BorderWidthLeft));

    // Resize within same breakpoint class (1200 -> 1250): layout updates without a runner commit.
    assert!(p.resize(1250.0, 600.0).is_none());
    assert_eq!(
        p.host().kernel().epoch(),
        epoch_wide,
        "resizing within a breakpoint class must not trigger a runner commit"
    );
    assert_eq!(p.rect_of(main), Some((276.0, 0.0, 974.0, 100.0)));

    // Resize back below 900px: restores narrow base and clears border-left-width (not in base).
    assert!(p.resize(400.0, 600.0).is_none());
    assert_eq!(p.rect_of(sidebar), None);
    assert_eq!(p.rect_of(main), Some((12.0, 0.0, 388.0, 100.0)));
    assert!(
        !p.host()
            .kernel()
            .node(shell)
            .unwrap()
            .style
            .mask
            .has(StyleId::BorderWidthLeft),
        "style present only in @media must be cleared when query stops matching"
    );
}

#[test]
fn cascade_order_and_for_loop_rows_update_on_breakpoint_crossing() {
    let mut p = boot(
        r##"style Card
  width=100
  height=40
  @media (min-width: 600px)
    width=200

component App
  state items = ["a", "b"]
  view
    column width="100%"
      for item in items key=item
        box class=Card testId=`card-${item}`
          @media (min-width: 600px)
            width=260
          @media (min-width: 900px)
            width=360
"##,
        (400.0, 600.0),
    );
    let a = id(&p, "card-a");
    let b = id(&p, "card-b");
    assert_eq!(p.rect_of(a).map(|r| r.2), Some(100.0));
    assert_eq!(p.rect_of(b).map(|r| r.2), Some(100.0));

    // At 700px, node's own @media (min-width: 600px) (260) beats Card's @media (200).
    assert!(p.resize(700.0, 600.0).is_none());
    assert_eq!(p.rect_of(a).map(|r| r.2), Some(260.0));
    assert_eq!(p.rect_of(b).map(|r| r.2), Some(260.0));

    // At 1000px, later @media (min-width: 900px) (360) beats earlier (260).
    assert!(p.resize(1000.0, 600.0).is_none());
    assert_eq!(p.rect_of(a).map(|r| r.2), Some(360.0));
    assert_eq!(p.rect_of(b).map(|r| r.2), Some(360.0));

    // Back to 400px: restores base width=100.
    assert!(p.resize(400.0, 600.0).is_none());
    assert_eq!(p.rect_of(a).map(|r| r.2), Some(100.0));
    assert_eq!(p.rect_of(b).map(|r| r.2), Some(100.0));
}
