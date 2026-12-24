//! A keyed row whose width follows its own state: which widths a list can mount eagerly.
use super::*;

#[test]
fn eager_keyed_width_requires_a_positive_minimum_on_the_row_itself() {
    let source = r#"component App:
  state wide = true
  view:
    row:
      list listStyle="none" height=40:
        for i in range(3) key=i:
          view min-width=120 height=24
"#;
    let missing = |source: &str| {
        let plan = contract::compile(source).unwrap();
        admit(&Plan::decode(&plan.encode()).unwrap())
            .unwrap()
            .missing
    };
    let minimum = "min-width=120";
    let reject = |candidate: &str| {
        let gaps = missing(candidate);
        assert_eq!(
            gaps.get("list.eager-cross-size"),
            Some(&1),
            "{candidate}: {gaps:?}"
        );
    };
    for replacement in [
        "",
        "min-width=0",
        "min-width=0.01",
        "width=120 max-width=0",
        "min-width=(wide ? 120 : 0)",
        r#"min-width=120 display="none""#,
        r#"min-width=120 position="absolute""#,
        "min-width=120 margin-left=-120",
        "min-width=120 margin-right=-120",
        r#"min-width=120 translate="-120px 0""#,
        "min-width=120 scale=0",
    ] {
        reject(&source.replace(minimum, replacement));
    }
    reject(&source.replace("height=40", r#"height=40 display="flex""#));
    for replacement in [
        "view:\n            view min-width=120 height=24",
        "view min-width=120 height=24\n          view height=24",
        "view min-width=120 height=24\n        view height=24",
        "view min-width=120 height=24\n          if wide:\n            view height=24",
    ] {
        reject(&source.replace("view min-width=120 height=24", replacement));
    }
    for width in ["120", r#""0.015625px""#, "(wide ? 120 : 80)"] {
        let gaps = missing(&source.replace(minimum, &format!("min-width={width}")));
        assert!(gaps.is_empty(), "{width}: {gaps:?}");
    }
}

#[test]
fn eager_keyed_width_checks_css_and_grid_bounds_on_every_write() {
    let source = r#"component App:
  state minimum = "120px"
  action change:
    minimum = "80px"
  view:
    row:
      list listStyle="none" height=40:
        for i in range(3) key=i:
          view min-width=minimum height=24
      button "Change" press=change
"#;
    compile(source);
    for value in ["1.px", "0.01px", "33554431.984375px", "33554432px"] {
        let candidate = contract::compile(&source.replace("80px", value)).unwrap();
        let gaps = admit(&Plan::decode(&candidate.encode()).unwrap())
            .unwrap()
            .missing;
        assert_eq!(
            gaps.get("list.eager-cross-size"),
            Some(&1),
            "{value}: {gaps:?}"
        );
    }
}

#[test]
fn eager_keyed_width_requires_local_minimum_values() {
    for value in ["saved", "minimum"] {
        let mut plan = contract::compile(&format!(
            r#"component App:
  state saved = "120px"
  derive minimum = saved
  view:
    row:
      list listStyle="none" height=40:
        for i in range(3) key=i:
          view min-width={value} height=24
"#,
        ))
        .unwrap();
        plan.slots[0].persist = true;
        let wire = Plan::decode(&plan.encode()).unwrap();
        let gaps = admit(&wire).unwrap().missing;
        assert_eq!(
            gaps.get("list.eager-cross-size"),
            Some(&1),
            "{value}: {gaps:?}"
        );
    }
}

#[test]
fn eager_keyed_width_checks_the_scope_of_each_guard_slot() {
    let mut plan = compile(
        r#"component App:
  state wide = true
  view:
    view:
      if true:
        row:
          list listStyle="none" height=40:
            for i in range(3) key=i:
              view min-width=(wide ? 120 : 80) height=24:
                if true:
                  text "child"
"#,
    );
    let row = plan
        .regions
        .iter()
        .find(|r| r.kind == exact_plan::RegionKind::Each)
        .unwrap();
    let enclosing = row.arm.unwrap();
    let arm = row.arms.iter().next().unwrap();
    let child = plan
        .regions
        .iter()
        .find(|r| r.arm == Some(arm))
        .unwrap()
        .arms
        .iter()
        .next()
        .unwrap();
    for owner in [enclosing, arm, child] {
        plan.slots[0].owner = Some(owner);
        let wire = Plan::decode(&plan.encode()).unwrap();
        let gaps = admit(&wire).unwrap().missing;
        let session = boot(
            &wire,
            1,
            Default::default(),
            exact_core_plan::StyleColumn::Web,
        );
        if owner == child {
            assert_eq!(gaps.get("list.eager-cross-size"), Some(&1), "{gaps:?}");
            assert!(session.err().unwrap().contains("list.eager-cross-size"));
        } else {
            assert!(gaps.is_empty(), "{gaps:?}");
            session.unwrap();
        }
    }
}

#[test]
fn eager_keyed_width_needs_an_initialized_guard_at_mount() {
    use exact_plan::Opcode;
    let mut plan = compile(
        r#"component App:
  state wide = true
  view:
    row:
      list listStyle="none" height=40:
        for i in range(3) key=i:
          view min-width=(wide ? 120 : 80) height=24
"#,
    );
    let reject = |p: &Plan| {
        let wire = Plan::decode(&p.encode()).unwrap();
        let gaps = admit(&wire).unwrap().missing;
        assert_eq!(gaps.get("list.eager-cross-size"), Some(&1), "{gaps:?}");
    };
    plan.slots[0].late = true;
    reject(&plan);
    plan.slots[0].late = false;
    let minimum = plan
        .bindings
        .iter()
        .position(|b| {
            b.kind == exact_plan::BindingKind::Style
                && b.id == exact_schema::StyleId::MinWidth as u16
        })
        .unwrap();
    plan.bindings.to_mut()[minimum].written = false;
    reject(&plan);
    plan.bindings.to_mut()[minimum].written = true;
    let expr = plan.bindings.get(minimum).unwrap().expr;
    assert_eq!(plan.code(expr)[0], Opcode::LoadSlot as u8);
    let start = expr.offset as usize;
    for (op, depth) in [
        (Opcode::LoadParam, 0),
        (Opcode::LoadBound, 0),
        (Opcode::LoadItem, 1),
        (Opcode::LoadIndex, 1),
        (Opcode::LoadLocal, 0),
    ] {
        plan.code.to_mut()[start..start + 5].copy_from_slice(&[
            op as u8,
            depth,
            0,
            Opcode::Not as u8,
            Opcode::Not as u8,
        ]);
        reject(&plan);
    }
}

#[test]
fn eager_keyed_width_reads_the_matching_enclosing_frame() {
    let source = r#"component App:
  state limit = some(1)
  view:
    column:
      for group in [1] key=group:
        match limit:
          some(n):
            row:
              list listStyle="none" height=40:
                for item, index in range(3) key=item:
                  view min-width=(item > 0 ? 120 : 80) height=24
          none:
            text "Empty"
"#;
    for read in ["item", "index", "group", "n"] {
        let plan = compile(&source.replace("item >", &format!("{read} >")));
        boot(
            &plan,
            1,
            Default::default(),
            exact_core_plan::StyleColumn::Web,
        )
        .unwrap();
    }
}

#[test]
fn eager_keyed_width_accepts_the_same_positive_minimum_in_both_arms() {
    let plan = compile(
        r#"component App:
  state wide = true
  view:
    row:
      list listStyle="none" height=40:
        for i in range(3) key=i:
          view min-width=(wide ? 120 : 120) height=24
"#,
    );
    boot(
        &plan,
        1,
        Default::default(),
        exact_core_plan::StyleColumn::Web,
    )
    .unwrap();
}

#[test]
fn eager_keyed_width_excludes_a_slot_written_by_route_guards() {
    let mut plan = compile(
        r#"routes nav:
  home "/" Home:
    when allowed else redirect other
  other "/other" Other
  notfound NotFound

component App:
  state allowed = true
  state minimum = "120px"
  view:
    row:
      list listStyle="none" height=40:
        for i in range(3) key=i:
          view min-width=minimum height=24
      outlet

component Home:
  view:
    text "Home"
component Other:
  view:
    text "Other"
component NotFound:
  view:
    text "Missing"
"#,
    );
    let slot = plan
        .slots
        .iter()
        .position(|s| plan.str(s.name).ends_with("minimum"))
        .unwrap();
    plan.route_guards[0].hold_slot = Some(exact_plan::SlotsId(slot as u32));
    let wire = Plan::decode(&plan.encode()).unwrap();
    assert_eq!(
        admit(&wire).unwrap().missing.get("list.eager-cross-size"),
        Some(&1)
    );
}

#[test]
fn eager_keyed_width_needs_ordinary_block_placement() {
    for site in ["list", "view"] {
        let source = r#"component App:
  view:
    row:
      list listStyle="none" height=40:
        for i in range(3) key=i:
          view min-width=120 height=24
"#;
        let mut plan = compile(&source.replace(
            &format!("{site} "),
            &format!("{site} testId=\"placeholder\" "),
        ));
        let index = plan
            .bindings
            .iter()
            .position(|b| {
                b.kind == exact_plan::BindingKind::Prop
                    && b.id == exact_schema::PropId::TestId as u16
            })
            .unwrap();
        for prop in [
            exact_schema::PropId::NavigationSplit,
            exact_schema::PropId::NavigationKey,
            exact_schema::PropId::SemanticTag,
            exact_schema::PropId::Popover,
        ] {
            plan.bindings.to_mut()[index].id = prop as u16;
            let wire = Plan::decode(&plan.encode()).unwrap();
            let gaps = admit(&wire).unwrap().missing;
            assert_eq!(
                gaps.get("list.eager-cross-size"),
                Some(&1),
                "{site}: {gaps:?}"
            );
        }
    }
}

#[test]
fn eager_keyed_width_refuses_independent_translation_channels() {
    use exact_plan::BindingKind;
    use exact_schema::{PropId, StyleId};

    let mut plan = compile(
        r#"component App:
  view:
    row:
      list listStyle="none" height=40:
        for i in range(3) key=i:
          view min-width=120 height=24 testId="-100% 0 12px"
"#,
    );
    // A wire plan can carry either component without the combined translate binding.
    let index = plan
        .bindings
        .iter()
        .position(|b| b.kind == BindingKind::Prop && b.id == PropId::TestId as u16)
        .unwrap();
    for style in [StyleId::TranslateZ, StyleId::TranslatePercent] {
        let b = &mut plan.bindings.to_mut()[index];
        b.kind = BindingKind::Style;
        b.id = style as u16;
        let wire = Plan::decode(&plan.encode()).unwrap();
        let gaps = admit(&wire).unwrap().missing;
        assert_eq!(
            gaps.get("list.eager-cross-size"),
            Some(&1),
            "{style:?}: {gaps:?}"
        );
    }
}

#[test]
fn eager_keyed_width_excludes_theme_overrides() {
    for (name, value) in [("120px", "0px"), ("block", "none"), ("static", "absolute")] {
        let plan = compile(
            r#"component App:
  view:
    row:
      list listStyle="none" height=40:
        for i in range(3) key=i:
          view display="block" position="static" min-width="120px" height=24
"#,
        );
        let mut themed = exact_plan::builder::PlanBuilder::from_plan(plan);
        themed.theme_token(name, "", value, 1, &[]);
        let gaps = admit(&themed.finish().unwrap()).unwrap().missing;
        assert_eq!(
            gaps.get("list.eager-cross-size"),
            Some(&1),
            "{name}: {gaps:?}"
        );
    }
}

#[test]
fn eager_keyed_width_excludes_component_siblings() {
    // The compiler inlines direct list children. Exercise a wire plan with separate uses.
    let source = r#"component App:
  view:
    row:
      view height=40:
        for i in range(3) key=i:
          view min-width=120 height=24
          Extra(n=i)
          Extra(n=i)

component Extra(n: number):
  view:
    text `item ${n}`
"#;
    let mut plan = contract::compile(source).unwrap();
    assert_eq!(plan.component_uses.len(), 2);
    let parent = plan
        .regions
        .iter()
        .find(|r| r.kind == exact_plan::RegionKind::Each)
        .unwrap()
        .parent
        .unwrap();
    plan.nodes.to_mut()[parent.0 as usize].node_type = exact_schema::NodeType::List as u8;
    let plan = Plan::decode(&plan.encode()).unwrap();
    assert_eq!(
        admit(&plan).unwrap().missing.get("list.eager-cross-size"),
        Some(&1)
    );
}

#[test]
fn eager_keyed_width_excludes_a_slot_outlet_beside_the_loop() {
    let mut plan = contract::compile_at_tier(
        r#"component App:
  view:
    column:
      Panel():
        text "First"
      Panel():
        text "Second"
component Panel:
  slot
  view:
    row:
      view height=40:
        for i in range(3) key=i:
          view min-width=120 height=24
        children
"#,
        contract::ComponentTier::Frames,
    )
    .unwrap();
    let port = plan.component_slots[0].parent.unwrap();
    assert!(plan
        .regions
        .iter()
        .any(|r| r.kind == exact_plan::RegionKind::Each && r.parent == Some(port)));
    plan.nodes.to_mut()[port.0 as usize].node_type = exact_schema::NodeType::List as u8;
    let wire = Plan::decode(&plan.encode()).unwrap();
    assert_eq!(
        admit(&wire).unwrap().missing.get("list.eager-cross-size"),
        Some(&1)
    );
}
