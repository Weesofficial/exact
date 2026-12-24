use super::{compile, ActionsId};
use exact_core::{layout_seam::Constraints, style_ir::StyleValue, SlotId};
use exact_core_plan::{Declaration, Links, PlanRef, Session, StyleColumn, StyleUnit};
use exact_plan::builder::PlanBuilder;

fn line_height(session: &Session, id: SlotId) -> f32 {
    let style = session.core().computed_style(id).unwrap();
    let font = style.text.size(style.font_size);
    style.text.start.line_height(font).unwrap()
}

#[test]
fn direct_line_height_choices_follow_only_committed_design_edits() {
    const LINKS: Links = exact_core_link::dynamic(StyleColumn::Web);
    // Refuse the second node's publication after the first has taken the new factor.
    const REFUSE_SECOND: Links = Links {
        styles: Some(&StyleUnit {
            parse: |plan, binding, value| {
                if value.as_str() == Some("24px") {
                    Some(Declaration::Set(StyleValue::Length(-1)))
                } else {
                    (LINKS.styles.unwrap().parse)(plan, binding, value)
                }
            },
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    let base = compile(
        r#"component App:
  state tall = true
  action toggle:
    tall = !tall
  view:
    column:
      text "Choice" testId="choice" font-size=20 line-height=(tall ? "normal" : "20px")
      text "Other" testId="other" line-height=(tall ? "24px" : "22px")
"#,
    );
    let design = |factor| {
        let mut builder = PlanBuilder::from_plan(base.clone());
        builder.theme_token("normal", "", factor, 2, &[]);
        builder.finish().unwrap()
    };
    let bounds = Constraints::new(320 * 64, 640 * 64);
    let mut session = exact_core_link::boot(&design("1.5"), 7, bounds, StyleColumn::Web).unwrap();
    let root = session.reader().node_at(0).unwrap().id;
    let node = session.target("choice").unwrap();
    let height = |session: &Session| line_height(session, node);
    let toggle = |session: &mut Session| session.action(ActionsId(0), &[]).unwrap();
    assert_eq!(height(&session), 30.);
    session
        .replace_design_plan(PlanRef::new(design("2")), LINKS, &[root])
        .unwrap();
    assert_eq!(height(&session), 40.);
    toggle(&mut session);
    assert_eq!(height(&session), 20.);
    toggle(&mut session);
    assert_eq!(height(&session), 40.);

    let revision = session.take_revision().unwrap();
    session.acknowledge(revision.epoch).unwrap();
    let error = session
        .replace_design_plan(PlanRef::new(design("3")), REFUSE_SECOND, &[root])
        .unwrap_err();
    assert_eq!(
        error,
        r#"Invalid `line-height` binding 8 on testId "other". Check the computed value and its units."#
    );
    assert!(session.take_revision().is_none());
    assert_eq!(height(&session), 40.);
    toggle(&mut session);
    toggle(&mut session);
    assert_eq!(height(&session), 40.);

    // The replacement must update the unselected branch too.
    toggle(&mut session);
    session
        .replace_design_plan(PlanRef::new(design("1.25")), LINKS, &[root])
        .unwrap();
    assert_eq!(height(&session), 20.);
    toggle(&mut session);
    assert_eq!(height(&session), 25.);
}

#[test]
fn design_edits_follow_keyed_heights_and_borders_after_a_list_change() {
    check_row_styles(StyleColumn::Web, "20 : 18", [40., 20., 36.]);
    check_row_styles(StyleColumn::Web, r#""20px" : "18px""#, [40., 20., 36.]);
    check_row_styles(StyleColumn::Ios, "large : small", [46., 20., 34.]);
}

fn check_row_styles(column: StyleColumn, sizes: &str, edited: [f32; 3]) {
    let design = |factor| {
        let (large, small, edge) = if factor == "2" {
            ("23px", "17px", "4px")
        } else {
            ("20px", "18px", "2px")
        };
        let plan = compile(&format!(
            r##"theme:
  edge = "{edge}"
component App:
  state rows = ["a", "20px", "normal"]
  state large = "label.large"
  state small = "label.small"
  state leading = "normal"
  action change:
    rows = ["normal", "24px", "a"]
    leading = "22px"
  view:
    column:
      for h in rows key=h:
        text "Item" line-height=(h == "a" ? leading : h) font-size=(h == "a" ? {sizes}) border-top-color="#334455" border-top-style="solid" border-top-width=(h == "a" ? "edge" : "1px")
"##
        ));
        let mut builder = PlanBuilder::from_plan(plan);
        builder.theme_token("normal", "", factor, 2, &[]);
        // Exercise the session’s indexed lookup with names out of declaration order.
        for i in (0..15).rev() {
            builder.theme_token(&format!("extra.{i}"), "", "10px", 1, &[]);
        }
        builder.theme_token("label.large", "", large, 1, &[]);
        builder.theme_token("label.small", "", small, 1, &[]);
        builder.finish().unwrap()
    };
    let bounds = Constraints::new(320 * 64, 640 * 64);
    let mut session = exact_core_link::boot(&design("1.5"), 7, bounds, column).unwrap();
    let root = session.reader().node_at(0).unwrap().id;
    let rows =
        |session: &Session| [0, 1, 2].map(|i| session.reader().child_order(root).get(i).unwrap());
    let ordered = rows(&session);
    let widths =
        |s: &Session| rows(s).map(|id| s.core().computed_style(id).unwrap().painted_border()[0]);
    let heights = |session: &Session| rows(session).map(|id| line_height(session, id));
    let edit = |session: &mut Session, factor| {
        session
            .replace_design_plan(
                PlanRef::new(design(factor)),
                exact_core_link::dynamic(column),
                &[root],
            )
            .unwrap();
    };
    assert_eq!(heights(&session), [30., 20., 27.]);
    assert_eq!(widths(&session), [2., 1., 1.]);
    edit(&mut session, "2");
    assert_eq!(heights(&session), edited);
    assert_eq!(widths(&session), [4., 1., 1.]);
    session.action(ActionsId(0), &[]).unwrap();
    let reordered = rows(&session);
    assert_eq!([reordered[0], reordered[2]], [ordered[2], ordered[0]]);
    assert_ne!(reordered[1], ordered[1]);
    assert_eq!(heights(&session), [edited[2], 24., 22.]);
    assert_eq!(widths(&session), [1., 1., 4.]);
    edit(&mut session, "1.5");
    assert_eq!(rows(&session), reordered);
    assert_eq!(heights(&session), [27., 24., 22.]);
    assert_eq!(widths(&session), [1., 1., 2.]);
}

#[test]
fn an_open_row_border_follows_the_current_theme() {
    const LINKS: Links = exact_core_link::dynamic(StyleColumn::Web);
    // The generated reader of an open edge has no table of alternatives.
    const OPEN: Links = Links {
        styles: Some(&StyleUnit {
            parse: exact_core_plan::parse_scalar_open_with::<false>,
            baked: None,
            ..*LINKS.styles.unwrap()
        }),
        ..LINKS
    };
    let design = |edge| {
        compile(&format!(
            r#"theme:
  edge = "{edge}px"
component App:
  state edgeName = "edge"
  action set(s: string):
    edgeName = s
  view:
    column:
      for k in [1] key=k:
        row border-top-style="solid" border-top-width=edgeName
"#
        ))
    };
    let mut session =
        exact_core_plan::boot_selected(&design(2), 7, Default::default(), "/", 0., OPEN).unwrap();
    let root = session.reader().node_at(0).unwrap().id;
    let row = session.reader().child_order(root).get(0).unwrap();
    let check = |s: &Session, expected: f32| {
        let edge = exact_kernel_style::StyleId::BorderWidthTop as u16;
        assert_eq!(
            s.core().computed_style(row).unwrap().painted_border()[0],
            expected
        );
        assert_eq!(
            s.reader().get(row).unwrap().properties.style_choice(edge),
            Some(expected.to_bits())
        );
    };
    check(&session, 2.);
    session
        .replace_design_plan(PlanRef::new(design(4)), OPEN, &[root])
        .unwrap();
    check(&session, 4.);
    for (value, expected) in [("1px", 1.), ("edge", 4.)] {
        session
            .action(ActionsId(0), &[exact_plan::Value::str(value)])
            .unwrap();
        check(&session, expected);
    }
}

#[test]
fn new_rows_and_their_children_resolve_theme_names_before_scalars() {
    let design = |px| {
        compile(&format!(
            r#"theme:
  auto = "{px}px"
component App:
  state raw = "auto"
  state rows = [1]
  action add:
    rows = [2, 1]
  view:
    column:
      for k in rows key=k:
        column width=raw min-width=100:
          row width=raw
          text "Item" width="auto"
"#
        ))
    };
    let bounds = Constraints::new(320 * 64, 640 * 64);
    let mut session = exact_core_link::boot(&design(12), 7, bounds, StyleColumn::Web).unwrap();
    let root = session.reader().node_at(0).unwrap().id;
    let check = |s: &Session, index, px| {
        let reader = s.reader();
        let row = reader.child_order(root).get(index).unwrap();
        let children = reader.child_order(row);
        let text = children.get(1).unwrap();
        for id in [row, children.get(0).unwrap(), text] {
            assert_eq!(
                s.core().computed_style(id).unwrap().width,
                StyleValue::Length(px * 64)
            );
        }
        assert_eq!(
            reader.get(text).unwrap().layout.unwrap().rect.width,
            px * 64
        );
        text
    };
    let first = check(&session, 0, 12);
    session.action(ActionsId(0), &[]).unwrap();
    check(&session, 0, 12);
    assert_eq!(check(&session, 1, 12), first);
    session
        .replace_design_plan(
            PlanRef::new(design(24)),
            exact_core_link::dynamic(StyleColumn::Web),
            &[root],
        )
        .unwrap();
    check(&session, 0, 24);
    assert_eq!(check(&session, 1, 24), first);
}

#[test]
fn direct_height_diagnostics_keep_their_identity_after_a_repeated_sibling() {
    let plan = compile(
        r#"fn leading(tail: string) -> string = `1.${tail}`
component App:
  state height = "20px"
  action change:
    height = "1.5"
  view:
    column:
      for keyName in ["a", "b"] key=keyName:
        text keyName
      text "Fixed" line-height=leading("5")
      text "Live" line-height=height
"#,
    );
    let mut session =
        exact_core_link::boot(&plan, 1, Default::default(), StyleColumn::Web).unwrap();
    let root = session.reader().node_at(0).unwrap().id;
    assert_eq!(session.journal().len(), 1);
    session.action(ActionsId(0), &[]).unwrap();
    let original = session.journal().to_vec();
    assert_eq!(
        original,
        [
            r#"view 2: invalid line-height value "1.5"; unset"#,
            r#"view 3: invalid line-height value "1.5"; unset"#,
        ]
    );
    session
        .replace_design_plan(
            PlanRef::new(plan.clone()),
            exact_core_link::dynamic(StyleColumn::Web),
            &[root],
        )
        .unwrap();
    assert_eq!(&session.journal()[2..], original);
}

#[test]
fn an_unselected_saved_height_is_checked_when_it_becomes_visible() {
    let plan = compile(
        r#"component App:
  state saved = "1.5" persist
  state show = false
  action reveal:
    show = true
  view:
    column:
      for k in [1] key=k:
        text "A" line-height=(show ? saved : "20px")
"#,
    );
    exact_core_link::emit(&plan).unwrap();
    let mut session =
        exact_core_link::boot(&plan, 1, Default::default(), StyleColumn::Web).unwrap();
    let root = session.reader().node_at(0).unwrap().id;
    let row = session.reader().child_order(root).get(0).unwrap();
    assert_eq!(line_height(&session, row), 20.);
    assert!(matches!(
        session.action(ActionsId(0), &[]),
        Err(exact_core_plan::ActionError::MalformedStyle { .. })
    ));
    assert_eq!(line_height(&session, row), 20.);
}
