//! Scroll and view timelines (LLP 1057.003 D5): before each paint and in
//! each scroll the engine is given the offset of every scroller a placed
//! timeline reads, so a scroll moves the consumers in its own frame, with
//! no action in the path. Placement itself follows each layout
//! (`Host::layout`).
//!
//! Credit: Janic Duplessis's fork (appandflow/exact 85d2bb0) gave the engine
//! view timelines' progress from this presenter's scroll path.

use super::*;

impl<D: DataSource> Presenter<D> {
    /// Give the engine each timeline scroller's offset as this presenter
    /// shows it; whether a consumer's presentation changed.
    pub(crate) fn scroll_timelines(&mut self) -> bool {
        let offsets: Vec<(u64, f64, f64)> = (self.host.kernel().timeline_scrollers().iter())
            .map(|s| {
                let (x, y) = if s.page {
                    self.page
                } else {
                    self.scroll_of(s.view)
                };
                (s.node, f64::from(x), f64::from(y))
            })
            .collect();
        !offsets.is_empty() && self.host.scroll_timelines(&offsets)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{PainterChoice, Presenter};

    /// A program's scroll, a wheel and a glide each give the timeline's
    /// consumer its scroller's offset in their own turn, before any paint
    /// or shift samples it.
    #[test]
    fn each_scroll_moves_a_timeline_consumer_in_its_own_turn() {
        let plan = crate::test_plan(
            r##"keyframes progress
  from opacity=0.2
  to opacity=1

component App
  view
    box timeline-scope="--read" width=200 height=200
      box testId="bar" width=200 height=10 animation="progress 1s linear both" animation-timeline="--read"
      scroll testId="list" scroll-timeline="--read y" width=200 height=95
        box height=600 flex-shrink=0
"##,
        );
        let (mut p, error) = Presenter::boot_with(
            &plan,
            (),
            (200., 200.),
            1.,
            Default::default(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        p.frame();
        let id = |p: &Presenter<()>, name: &str| {
            let k = p.host.kernel();
            k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
        };
        let (list, bar) = (id(&p, "list"), id(&p, "bar"));
        let mut shown = p.host.presented(bar).opacity;
        let mut moved = |p: &Presenter<()>, by: &str| {
            let now = p.host.presented(bar).opacity;
            assert!((now - shown).abs() > 0.05, "{by}: {shown} to {now}");
            shown = now;
        };
        assert!(p.scroll_by(list, 100.));
        moved(&p, "scroll_by");
        p.wheel_at(30., 50., 0., 100.);
        moved(&p, "a wheel");
        let start = p.host.now();
        p.begin_glide(list, p.scroll_of(list), (0., 0.));
        p.step_glides(start + 100.);
        moved(&p, "a glide");
    }
}
