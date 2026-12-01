//! A shift moves the kept drawing only while the presented values its
//! picture painted stand: a scroll that moves a scroll or view timeline's
//! consumer repaints, and a row that mounts with a static shape does not.
use super::tests::{boot, named, paint};
use super::Painted;
use crate::presenter::{PainterChoice, Presenter};
use exact_runner::{DataError, DataSource, Event, Value};

/// A bar the scroller `list` drives, and a scroller `other` that drives nothing.
const BAR: &str = r##"keyframes progress
  from opacity=0.2
  to opacity=1

component App
  view
    box timeline-scope="--read" width=200 height=200 position="relative"
      box testId="bar" width=200 height=10 background-color="#2563eb" animation="progress 1s linear both" animation-timeline="--read"
      scroll testId="list" scroll-timeline="--read y" width=200 height=95
        box height=600 flex-shrink=0
      scroll testId="other" width=200 height=95
        box height=600 flex-shrink=0
"##;

#[test]
fn a_reader_scroll_that_moves_a_scroll_timeline_consumer_repaints() {
    let mut p = boot(&crate::test_plan(BAR));
    paint(&mut p);
    let (list, other, bar) = (named(&p, "list"), named(&p, "other"), named(&p, "bar"));
    let painted = Painted::capture(&p).unwrap();
    p.reader_under(30., 50., 1.);
    p.reader_under(30., 150., 1.);
    p.reader_scrollers(&painted.groups, 1.).unwrap();
    assert!(p.reader_places_group(list, 1.) && p.reader_places_group(other, 1.));

    assert_eq!(p.reader_scrolled(other, (0., 80.), 0), Some((0., 80.)));
    assert!(
        painted.shift(&mut p, None, 1., true).is_some(),
        "the reader moves a scroller no timeline reads"
    );

    let opacity = p.host().presented(bar).opacity;
    assert_eq!(p.reader_scrolled(list, (0., 100.), 0), Some((0., 100.)));
    assert!((p.host().presented(bar).opacity - opacity).abs() > 0.05);
    assert!(painted.shift(&mut p, None, 1., true).is_none());
    assert!(painted.shift(&mut p, None, 1., false).is_none());
}

#[test]
fn a_scroll_that_moves_a_view_timeline_consumer_repaints() {
    let mut p = boot(&crate::test_plan(
        r##"keyframes reveal
  from opacity=0.2
  to opacity=1

component App
  view
    scroll testId="list" width=200 height=200
      box height=160 flex-shrink=0
      box testId="card" width=200 height=80 background-color="#2563eb" animation="reveal 1s linear both" animation-timeline="view()" animation-range="entry 0% entry 100%" flex-shrink=0
      box height=400 flex-shrink=0
"##,
    ));
    paint(&mut p);
    let (list, card) = (named(&p, "list"), named(&p, "card"));
    let opacity = p.host().presented(card).opacity;
    let painted = Painted::capture(&p).unwrap();
    p.reader_under(30., 50., 1.);
    assert_eq!(p.reader_scrolled(list, (0., 40.), 0), Some((0., 40.)));
    assert!((p.host().presented(card).opacity - opacity).abs() > 0.05);
    assert!(painted.shift(&mut p, None, 1., false).is_none());
}

/// The recording carries the presented values its picture painted, not
/// those a commit during its acknowledgement left.
#[test]
fn a_shift_compares_the_values_its_picture_painted() {
    let mut p = boot(&crate::test_plan(
        r##"keyframes reveal
  from opacity=0.2
  to opacity=1

component App
  state tall = true
  action shrink
    tall = false
  view
    column
      button "Shrink" press=shrink testId="shrink" height=20
      scroll testId="list" width=200 height=100 flex-shrink=0
        box height=(tall ? 300 : 60) flex-shrink=0
        box testId="card" width=200 height=80 background-color="#2563eb" animation="reveal 1s linear both" animation-timeline="view()" animation-range="entry 0% entry 100%" flex-shrink=0
        box height=400 flex-shrink=0
      scroll testId="other" width=200 height=60 flex-shrink=0
        box height=600 flex-shrink=0
"##,
    ));
    paint(&mut p);
    let (card, other, shrink) = (named(&p, "card"), named(&p, "other"), named(&p, "shrink"));
    let opacity = p.host().presented(card).opacity;
    let frame = p.display_frame().unwrap();
    // The placeholder above the card shortens after the picture was painted.
    assert_eq!(p.host_mut().dispatch_at(shrink, Event::Press, 0.), None);
    assert_eq!(p.after_commit(), None);
    assert!((p.host().presented(card).opacity - opacity).abs() > 0.05);
    assert!(p.display_complete(&frame));
    super::super::FINISHED.with(|f| f.borrow_mut().take());
    let painted = Painted::capture(&p).unwrap();
    p.reader_under(30., 150., 1.);
    assert_eq!(p.reader_scrolled(other, (0., 50.), 0), Some((0., 50.)));
    assert!(painted.shift(&mut p, None, 1., false).is_none());
}

#[derive(Default)]
struct Rows;
impl DataSource for Rows {
    fn query(&mut self, _: &str, args: &[Value]) -> Result<Value, DataError> {
        let (first, count) = match args {
            [Value::Number(first), Value::Number(count)] => (*first, *count),
            _ => (0., 400.),
        };
        Ok(Value::list(
            (0..count as u32)
                .map(|n| Value::Number(first + f64::from(n)))
                .collect(),
        ))
    }
}

/// Rows a scroll mounts out of view leave the picture as it was (the quiet
/// epoch `refine.rs` keeps shifting through): a static shape's first
/// sample is the geometry a paint would show anyway.
#[test]
fn static_shapes_mounting_out_of_view_leave_the_picture_still() {
    let (mut p, error) = Presenter::boot_with(
        &crate::test_plan(
            r##"component App
  resource rows = rows() as shape number[]
  view
    list virtualized=true width=200 height=200 testId="port"
      for x in rows key=x
        row height=40
          svg width=20 height=20
            circle cx=10 cy=10 r=5 fill="#2563eb"
"##,
        ),
        Rows,
        (200., 200.),
        1.,
        Default::default(),
        PainterChoice::Canvas,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    let frame = p.display_frame().unwrap();
    assert!(p.display_complete(&frame));
    super::super::FINISHED.with(|f| f.borrow_mut().take());
    let painted = Painted::capture(&p).unwrap();
    let epoch = p.host().kernel().epoch();
    p.wheel_at(50., 50., 0., 40.);
    let still = p.still().unwrap();
    let now = p.host().kernel().epoch();
    assert_ne!(now, epoch, "the scroll mounted rows");
    assert!(painted.still.same_at(&still, now));
}
