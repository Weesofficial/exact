use super::*;
use crate::plan::Plan;

#[test]
fn a_windowed_row_reaches_live_length_selection() {
    for virtualized in [false, true] {
        let compiled = contract::compile(&format!(
            r#"component Dimensions
  state wide = false
  action toggle
    wide = !wide
  view
    column
      button press=toggle
        text "Toggle"
      list virtualized={virtualized} height=64
        for row in [0] key=row
          box width=(wide ? "60px" : "30px") height=32
"#
        ))
        .expect("the length is the row's only live style");
        let plan = Plan::new(&compiled);
        assert!(
            crate::bindings::reachable_length(&plan),
            "virtualized={virtualized}: a mounted row's bound length must select live style"
        );
    }
}

#[test]
fn seeded_tx_scalar_leaf_elision_and_cost_soundness() {
    let pad: String = (0..45).map(|i| format!("      text \"P{i}\"\n")).collect();
    let src = format!(
        concat!(
            "type Item = {{\n",
            "  id: string,\n",
            "  title: string,\n",
            "  done: bool,\n",
            "  count: number,\n",
            "  tags: string[],\n",
            "}}\n\n",
            "component App\n",
            "  state selected: string = \"a\"\n",
            "  state filterText: string = \"\"\n",
            "  state activeTags: string[] = [\"x\"]\n",
            "  derive expensive = selected == \"a\" ? \"Primary\" : \"Other\"\n",
            "  state items: Item[] = [Item(id=\"a\", title=\"Alpha\", done=false, count=1, tags=[\"x\"])]\n",
            "  action pick(id: string)\n",
            "    selected = id\n",
            "  action setFilter(v: string)\n",
            "    filterText = v\n",
            "  action addItem\n",
            "    items = items.concat([Item(id=\"b\", title=\"Beta\", done=true, count=2, tags=[\"y\"])])\n",
            "  view\n",
            "    column\n",
            "{pad}",
            "      input type=\"text\" value=filterText input=setFilter aria-label=\"Filter\"\n",
            "      button press=addItem\n",
            "        text \"Add\"\n",
            "      for item in items key=item.id\n",
            "        column\n",
            "          text item.title\n",
            "          text (item.id == selected ? \"Selected\" : \"Idle\")\n",
            "          text (item.done ? \"Done\" : \"Open\")\n",
            "          text `${{item.count + 1}}`\n",
            "          text expensive\n",
            "          text (item.tags == activeTags ? \"SameTags\" : \"DiffTags\")\n",
            "          if item.done\n",
            "            text \"StructuralDone\"\n",
            "          button press=pick(item.id)\n",
            "            text \"Pick\"\n",
        ),
        pad = pad,
    );
    let compiled = contract::compile(&src).unwrap();
    let plan = Plan::new(&compiled);
    let mut scalar_elided = 0usize;
    let mut derive_refused = 0usize;
    let mut list_eq_refused = 0usize;
    for b in plan.bindings.iter() {
        if b.kind != exact_plan::BindingKind::Prop
            || b.id != exact_kernel_style::PropId::Text as u16
        {
            continue;
        }
        let ops = crate::active::walk(&plan, vec![b.expr]);
        let has_derive = ops.iter().any(|op| op.op == Opcode::LoadDerive);
        let has_eq = ops.iter().any(|op| op.op == Opcode::Eq);
        let is_o1 = is_proven_o1_scalar_leaf(&plan, b.expr);
        if has_derive {
            assert!(
                !is_o1,
                "LoadDerive binding must NOT be elided as O(1) scalar leaf"
            );
            derive_refused += 1;
        } else if has_eq && ops.iter().any(|op| op.op == Opcode::LoadSlot) {
            let is_tags_eq = ops.iter().any(|op| {
                op.op == Opcode::Str
                    && plan
                        .strings
                        .get(op.args[0] as usize)
                        .is_some_and(|s| s == "SameTags")
            });
            if is_tags_eq {
                assert!(
                    !is_o1,
                    "composite list equality (`item.tags == activeTags`) must NOT be elided"
                );
                list_eq_refused += 1;
            } else {
                assert!(
                    is_o1,
                    "scalar equality leaf (`item.id == selected`) must elide"
                );
                scalar_elided += 1;
            }
        } else if !ops.is_empty() && is_o1 {
            scalar_elided += 1;
        }
    }
    assert!(
        scalar_elided >= 4,
        "expected >= 4 O(1) scalar leaves elided, got {scalar_elided}"
    );
    assert_eq!(derive_refused, 1, "expected LoadDerive leaf refused");
    assert_eq!(list_eq_refused, 1, "expected list-equality leaf refused");

    // End-to-end release check: O(1) scalar leaves inside `for` omit `kept(` while LoadDerive
    // and list-equality keep `kept(` in the emitted script.
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"name":"Elide","app":{"id":"test.elide","name":"Elide"}}"#,
    )
    .unwrap();
    std::fs::write(dir.path().join("app.contract"), src).unwrap();
    let html = crate::tests::publish(dir.path(), &out);
    assert!(
        !html.contains("kept('p") || !html.contains("=>item[1]"),
        "direct scalar field reads inside `for` must not wrap in kept()"
    );
    assert!(
        html.contains("kept("),
        "LoadDerive / list-equality / structural region must still retain kept()"
    );
}

#[test]
fn shared_arithmetic_counts_toward_the_scalar_leaf_limit() {
    let source = r#"type Row = { x: number }
fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state rows = [Row(x=1)]
  view:
    column:
      for row in rows key=row.x:
        text `${score(row.x, 1)}`
        text `${score(row.x, 1) + score(row.x, 2) + score(row.x, 3)}`
"#;
    let compiled = contract::compile(source).unwrap();
    assert_eq!(compiled.functions.len(), 1);
    let plan = Plan::new(&compiled);
    let leaves: Vec<_> = plan
        .bindings
        .iter()
        .filter(|b| {
            b.kind == exact_plan::BindingKind::Prop
                && b.id == exact_kernel_style::PropId::Text as u16
        })
        .map(|b| is_proven_o1_scalar_leaf(&plan, b.expr))
        .collect();
    assert_eq!(leaves, [true, false]);
}
