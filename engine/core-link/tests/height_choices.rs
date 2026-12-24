use exact_core_plan::{BindingKey, LineHeights};
use exact_kernel_style::StyleId;
use exact_plan::{BindingsRow, Plan, Value};

fn height(plan: &Plan) -> BindingsRow {
    plan.bindings
        .iter()
        .find(|b| b.is_style(StyleId::LineHeight))
        .unwrap()
}

#[test]
fn shared_write_ranges_retain_closed_calculated_heights() {
    use std::fmt::Write;
    let mut source = String::from("component App:\n  state height = \"20px\"\n");
    for i in 0..15 {
        writeln!(source, "  state width{i} = 0").unwrap();
    }
    source.push_str("  action grow:\n");
    for i in 0..15 {
        writeln!(source, "    width{i} = 1").unwrap();
    }
    source.push_str(
        r#"    height = "calc(3rem + 2px)"
  view:
    text "A" line-height=height
"#,
    );
    let mut plan = contract::compile(&source).unwrap();
    let row = plan.actions[0].clone();
    assert_eq!(row.writes.len, 16);
    for _ in 1..512 {
        plan.actions.push(row.clone());
    }
    let mut plan = Plan::decode(&plan.encode()).unwrap();
    let mut values = Vec::new();
    exact_core_plan::closed_values(&plan, &height(&plan), |v| {
        values.push(v);
        Some(())
    })
    .unwrap();
    assert_eq!(values, ["20px", "calc(3rem + 2px)"].map(Value::str));

    // A second entry point shares the suffix after the first numeric store.
    let body = &mut plan.actions[511].body;
    body.offset += 14;
    body.len -= 14;
    let plan = Plan::decode(&plan.encode()).unwrap();
    let (choices, closed) = LineHeights::known(&plan, &height(&plan)).unwrap();
    assert!(!closed);
    assert!(choices.contains(&(Value::str("calc(3rem + 2px)"), false)));
}

#[test]
fn action_only_fragments_supply_both_height_choices_after_mount() {
    for (fragment, expr) in [
        ("calc(2rem + ", r#"part + (tall ? "6px)" : "2px)")"#),
        (
            "px)",
            r#"(tall ? "calc(2rem + 6" : "calc(2rem + 2") + part"#,
        ),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state piece: string? = none
  state tall = false
  action choose:
    piece = some("{fragment}")
  action chooseAndToggle:
    piece = some("{fragment}")
    tall = !tall
  view:
    text "A" line-height=(match piece {{ case some(part) => {expr}, case none => "20px" }})
"#
        ))
        .unwrap();
        let (values, closed) = LineHeights::known(&plan, &height(&plan)).unwrap();
        assert!(!closed);
        assert!(values.contains(&(Value::str("20px"), true)));
        let linked = exact_core_link::emit(&plan).unwrap();
        for word in ["calc(2rem + 6px)", "calc(2rem + 2px)"] {
            assert!(values.contains(&(Value::str(word), false)), "{expr}");
            assert!(linked.contains(word), "missing {word}");
        }
    }
}

#[test]
fn optional_prefixes_join_each_suffix_only_when_present() {
    let writes = r#"  action first:
    piece = some("calc(2rem + ")
  action second:
    piece = some("calc(3rem + ")
    tall = !tall
"#;
    for actions in [writes, ""] {
        let plan = contract::compile(&format!(
            r#"component App:
  state piece: string? = none
  state tall = false
{actions}  view:
    text "A" line-height=(match piece {{ case some(p) => p + (tall ? "4px)" : "6px)"), case none => "20px" }})
"#
        ))
        .unwrap();
        let (values, _) = LineHeights::known(&plan, &height(&plan)).unwrap();
        if actions.is_empty() {
            assert_eq!(values, [(Value::str("20px"), true)]);
            continue;
        }
        let linked = exact_core_link::emit(&plan).unwrap();
        let mut recorded = Vec::new();
        exact_core_link::each_uikit_style(&plan, &mut |_, key| recorded.push(key.to_owned()))
            .unwrap();
        for rem in [2, 3] {
            for px in [4, 6] {
                let word = format!("calc({rem}rem + {px}px)");
                assert!(linked.contains(&word), "missing {word}");
                assert!(
                    recorded.iter().any(|key| key.contains(&word)),
                    "unrecorded {word}"
                );
            }
        }
    }
}

#[test]
fn distinct_writers_can_share_a_literal() {
    let plan = contract::compile(
        r#"component App:
  state height = "20px"
  state count = 0
  action up:
    count = 1
    height = "28px"
  action down:
    count = 0
    height = "28px"
  action reset:
    height = "20px"
  view:
    text "A" line-height=height
"#,
    )
    .unwrap();
    let (values, closed) = LineHeights::known(&plan, &height(&plan)).unwrap();
    assert!(closed);
    assert_eq!(values, ["20px", "28px"].map(|v| (Value::str(v), true)));
}

#[test]
fn a_written_suffix_completes_a_calculation_in_the_host_column() {
    let plan = contract::compile(
        r#"component App:
  state suffix = "2px)"
  action change:
    suffix = "space.md)"
  view:
    text "A" line-height=("calc(2rem + " + suffix)
"#,
    )
    .unwrap();
    let mut recorded = Vec::new();
    exact_core_link::each_uikit_style(&plan, &mut |_, key| recorded.push(key.to_owned())).unwrap();
    assert!(
        recorded.iter().any(|k| k.contains("calc(2rem + space.md)")
            && k.contains("Ios")
            && k.contains("Op::Sum")),
        "{recorded:?}"
    );
}

#[test]
fn only_returned_slots_select_line_height_writers() {
    let links = |expr| {
        let plan = contract::compile(&format!(
            r#"component App:
  state first = false
  state second = true
  state n = 2 persist
  state saved = "space.md" persist
  view:
    text "A" line-height=({expr})
"#
        ))
        .unwrap();
        exact_core_link::emit(&plan).unwrap()
    };
    for expr in [
        "(second ? first : second) ? n * n : 1",
        r#"false ? saved : "20px""#,
        r#"true ? "20px" : saved"#,
    ] {
        assert!(
            links(expr).contains("LineHeights::PLAIN_NO_WRITERS"),
            "{expr}"
        );
    }
    for expr in [
        r#"first ? (second ? saved : "20px") : "22px""#,
        r#"true ? saved : "20px""#,
        r#"false ? "20px" : saved"#,
        r#"(first ? true : false) ? saved : "20px""#,
    ] {
        assert!(links(expr).contains("space.md"), "{expr}");
    }
}
