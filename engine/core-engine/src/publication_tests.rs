use super::Staged;

impl Staged {
    /// Seed: leave out the last changed side row, from the revision and the projection.
    pub(crate) fn drop_last_row(&mut self) {
        struct Last<'a>(&'a mut exact_scene::Sides, bool);
        impl exact_scene::Visit for Last<'_> {
            fn side<R: exact_scene::Side>(&mut self) {
                if !self.1 {
                    self.1 = R::of_mut(self.0).pop_last().is_some();
                }
            }
        }
        exact_scene::each_side(&mut Last(&mut self.rows, false));
    }
}

#[cfg(all(exact_native, not(any(exact_host_appkit, target_os = "linux"))))]
#[test]
fn plain_sites_fit_the_authored_vector() {
    use core::mem::{size_of, size_of_val};

    let plan = contract::compile("component App\n  view\n    text \"Hello\"\n").unwrap();
    let engine = crate::failure_tests::grid_engine(&plan, 1, 420.);
    let sites = &engine.view.sites;
    let bytes = size_of_val(&sites.authored) + size_of_val(&sites.repeated);
    assert_eq!(bytes, size_of::<Vec<(super::Kind, super::Site)>>());
    assert!(sites.repeated.is_none());
}

#[test]
fn the_fixed_label_publishes_the_font_measured_after_each_resize() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::{Engine, Verdict, Viewport};
    let plan = contract::compile("component App:\n  view:\n    text \"A single label\"\n").unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    for font in [16., 22., 14.] {
        if font != 16. {
            let viewport = Viewport {
                width: 320.,
                height: 640.,
                font,
            };
            assert_eq!(host.engine.resize(viewport), Verdict::Accepted);
        }
        host.apply(&Op::Present);
        let reader = host.engine.session.as_ref().unwrap().reader();
        let row = reader.get(exact_core::SlotId::initial(0)).unwrap();
        let text = row.text.try_string().unwrap();
        let label = super::HostRow::update(1, row, vec![]).unwrap();
        let mut sides = exact_scene::Sides::default();
        super::helpers::fixed_label(&label, &mut sides, text);
        assert_eq!(sides.fonts[&1].0, exact_scene::Font::new(1, font));
        assert_eq!(sides.texts[&1].1, "A single label");
    }
}

#[cfg(all(exact_native, exact_positions))]
#[test]
fn a_column_retired_at_its_published_offsets_leaves_nothing_pending() {
    use exact_engine_api::*;

    let plan = contract::compile(
        r#"component App:
  state t = 0
  state n = 3
  action move:
    t = 1
  action add:
    t = 0
    n = 4
  action drop:
    n = 3
  view:
    column:
      button press=move testId="move":
        text "Move"
      button press=add testId="add":
        text "Add"
      button press=drop testId="drop":
        text "Drop"
      for i in range(n) key=i:
        box height=5 background-color="blue" translate=`${t}px ${i}px`
"#,
    )
    .unwrap();
    let mut engine = crate::failure_tests::grid_engine(&plan, 1, 480.);
    engine.open("/").unwrap();
    let shown = engine.take_revision().unwrap().unwrap().header;
    let shown = Acknowledgement::new(shown.session, shown.revision, shown.generation);
    assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
    for id in ["move", "add", "drop"] {
        let question = Question::Find { test_id: id.into() };
        let Ok(Answered::Node(Some(node))) = engine.sync(question) else {
            panic!("{id}");
        };
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
    }
    assert!(engine.take_revision().unwrap().is_none());
    assert!(!engine.session.as_ref().unwrap().core().has_revision());
}

/// A batch of caption edits must match a whole walk without scanning the batch per parent.
#[cfg(all(exact_native, debug_assertions))]
#[test]
fn changed_rows_find_their_buttons_without_reading_every_changed_row() {
    use crate::failure_tests::Op;
    use crate::kept_tests::{booted, present_one};
    // A caption changes alone, aligns its button, or changes beside its button's label.
    let mut source = String::from(
        r#"component App
  state n = 0
  action turn
    n = 1 - n
  view
    column
      button "Turn" press=turn testId="turn"
      for i in range(512) key=i
        button press=turn
          text `${n}`
        button press=turn
          text "Align" text-align=(n == 0 ? "left" : "right")
        button press=turn aria-label=`Row ${n}`
          text `${n}`
          image "symbol:close"
"#,
    );
    // Each group changes three captions and two buttons. Tier 2 adds two runs
    // and their two shared text ancestors, each projected once.
    let (projected, limit) = if cfg!(exact_tier2_text) {
        source.push_str(
            r#"        text
          text
            text `${n}`
            text `${n}`
"#,
        );
        (9, 160)
    } else {
        (5, 96)
    };
    let plan = contract::compile(&source).unwrap();
    let (mut host, mut whole) = (booted(&plan), booted(&plan));
    whole.engine.tests.seed = crate::Seed::FullProjection;
    for _ in 0..2 {
        let before = host.engine.table_work().unwrap();
        let [shown, walked] = [&mut host, &mut whole].map(|host| {
            assert_eq!(host.apply(&Op::Press("turn")), "(Queued, Accepted)");
            present_one(host)
        });
        assert!(shown == walked, "the revision differs from the whole walk");
        let after = host.engine.table_work().unwrap();
        assert_eq!(
            after.sites_projected - before.sites_projected,
            projected * 512
        );
        let compared = after.entries_compared - before.entries_compared;
        assert!(compared <= limit * 512, "{compared} rows compared");
    }
}
