use crate::compiled_components::{accepted, boot, Event};
use exact_kernel_style::Dimension;

#[test]
fn root_inject_default_reads_file_data_and_respects_action_parameters() {
    let src = r#"data initial: number = 12
component Word:
  inject:
    inset: number = initial
  state initial = 4
  state pad = inset
  action set(inset: number):
    pad = inset
  view:
    button "Word" press=set(initial) appearance="none" padding=pad
"#;
    let mut r = boot(contract::compile(src).unwrap()).unwrap();
    let id = r.roots()[0];
    assert_eq!(
        r.kernel().node(id).unwrap().style.padding_top,
        Dimension::Points(12.)
    );
    r.dispatch(id, Event::Press).unwrap();
    assert_eq!(
        r.kernel().node(id).unwrap().style.padding_top,
        Dimension::Points(4.)
    );
}

#[test]
fn inject_defaults_and_nearer_false_and_none_match_inline() {
    let src = r#"component App:
  provide:
    compact = false
  view:
    column:
      Word()
      CompactPane()
component CompactPane:
  provide:
    compact = true
    inset = some(20)
  view:
    Word()
    Inner()
component Inner:
  provide:
    compact = false
    inset = none
  view:
    Word()
component Word:
  inject:
    compact: bool = true
    inset: number? = some(12)
  state label = compact ? "Short" : "Word"
  view:
    text label padding=(compact ? 4 : ((inset ?? 0) > 0 ? 12 : 8))
preview "Standalone":
  Word()
"#;
    let (shared, inline) = accepted(src);
    assert_eq!(shared.component_def_frames.len(), 1);
    assert_eq!(shared.component_uses.len(), 3);
    for plan in [shared, inline] {
        let r = boot(plan).unwrap();
        let k = r.kernel();
        let words = k.node(k.roots()[0]).unwrap().children();
        assert_eq!(words.len(), 3);
        for (word, points) in words.into_iter().zip([12., 4., 8.]) {
            let s = k.node(word).unwrap().style;
            for side in [
                &s.padding_top,
                &s.padding_right,
                &s.padding_bottom,
                &s.padding_left,
            ] {
                assert_eq!(*side, Dimension::Points(points));
            }
        }
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("app.contract");
    let report = contract::verify_previews_path_json(&path, None, Some(src)).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["previews"][0]["a11y_tree"][0]["label"], "Short");
}

pub(super) const BADGES: &str = r#"component App:
  state dark = false
  action flip:
    dark = !dark
  provide:
    tone = dark ? "dark" : "light"
    pressed = dark
  view:
    column:
      button "flip" press=flip testId="flip"
      Badge(label="a")
      Frame():
        Badge(label="b")
      Badge(label="c")
component Frame:
  slot
  provide:
    tone = "frame"
    pressed = true
  view:
    row:
      children
component Badge:
  props:
    label: string
  inject:
    tone: string
    pressed: bool
  derive caption = `${label} ${tone}`
  view:
    row gap=4:
      text caption testId=label aria-pressed=pressed
test "flip":
  expect text "a" == "a light"
  tap "flip"
  expect text "b" == "b dark"
  tap "flip"
  expect text "c" == "c light"
"#;

pub(super) const CHOICES: &str = r#"component App:
  state selected = ""
  action choose(label: string):
    selected = label
  provide:
    current = selected
    pick = choose
  view:
    column:
      Wrap(label="a")
      Wrap(label="b")
      Choice(label="c")
component Wrap(label: string):
  view:
    row:
      Choice(label=label)
component Choice(label: string):
  inject:
    pick: action(string)
    current: string
  action select:
    pick(label)
  view:
    column:
      button appearance="none" press=pick(label) testId=label:
        text `${label}/${current}` testId=`text-${label}`
      button "select" appearance="none" press=select testId=`select-${label}`
test "pick":
  tap "a"
  expect text "text-b" == "b/a"
  tap "select-b"
  expect text "text-c" == "c/b"
  tap "c"
  expect text "text-a" == "a/c"
"#;

#[test]
fn uses_that_read_an_inject_share_one_body() {
    let (compiled, _) = accepted(BADGES);
    assert_eq!(compiled.component_defs.len(), 1);
    assert_eq!(compiled.component_uses.len(), 3);
}

#[test]
fn nested_uses_keep_the_callers_injected_value_and_action() {
    let (plan, _) = accepted(CHOICES);
    assert_eq!(plan.component_defs.len(), 1);
    assert_eq!(plan.str(plan.component_defs[0].name), "Choice");
    assert_eq!(plan.component_uses.len(), 3);
    assert_eq!(plan.component_use_actions.len(), 3);
}

#[test]
fn injected_svg_tints_need_the_same_literal_proof_as_props() {
    let src = r##"component App:
  state color = "#ef4444"
  provide:
    tint = color
  view:
    column:
      Icon()
      Icon()
component Icon:
  inject:
    tint: string
  view:
    svg width=16 height=16 viewBox="0 0 24 24" color=tint:
      path d="M2 2h20v20H2z" fill="currentColor"
"##;
    let (dynamic, inline) = accepted(src);
    assert_eq!(dynamic.encode(), inline.encode());
    let literal = src.replace("tint = color", r##"tint = "#ef4444""##);
    let (shared, _) = accepted(&literal);
    assert_eq!(shared.component_uses.len(), 2);
}

const GROUPS: &str = include_str!("../../../../semantics/corpus/components/slot-bindings.contract");

#[test]
fn why_traces_slot_bindings_from_state_to_inject() {
    use serde_json::json;
    let file = contract_syntax::parse(GROUPS).unwrap();
    let why = |query| contract::why_json(&file, query)["matches"][0].clone();
    let binding = why("Group.chosen");
    assert_eq!(binding["kind"], "slot");
    assert_eq!(binding["reads"], json!(["current"]));
    assert_eq!(binding["injectedBy"], json!(["Item"]));
    assert_eq!(why("Item.chosen")["providedBy"], json!(["Group"]));
    let current = why("Group.current");
    assert_eq!(current["readBy"], json!(["slot:chosen"]));
    assert_eq!(
        current["blastRadius"],
        json!(["Group.slot:chosen", "Item.inject:chosen"])
    );
    assert_eq!(why("Group")["exposes"], json!(["chosen", "pick"]));
    assert_eq!(why("Group.select")["injectedBy"], json!(["Item"]));
}

#[test]
fn slot_bindings_supply_preview_actions() {
    let src = format!(
        r#"{GROUPS}
component Standalone:
  inject:
    pick: action()
  view:
    button "Pick" press=pick

preview "Group":
  provide:
    prefix = "preview"
  column:
    Group():
      Item(label="one")
    Standalone()
preview "Collision":
  provide:
    prefix = "preview"
    pick = 0
  Group():
    Item(label="one")
"#
    );
    let report =
        contract::verify_previews_path_json("app.contract".as_ref(), None, Some(&src)).unwrap();
    let group = &report["previews"][0];
    assert_eq!(group["status"], "ok", "{report}");
    assert_eq!(group["a11y_tree"][0]["label"], "preview/none");
    assert_eq!(
        report["previews"][1]["diagnostics"][0]["id"],
        "syntax-slot-name-taken"
    );
}

#[test]
fn slot_bindings_trace_action_typos_to_the_group() {
    let src = GROUPS.replace("pick = select", "pick = selct");
    let errors = contract::compile_path_source_all("app.contract".as_ref(), &src, false)
        .err()
        .unwrap();
    let handler = errors
        .iter()
        .find(|e| e.id == "type-unknown-function")
        .unwrap();
    assert!(
        handler.message.ends_with("did you mean `select`?"),
        "{handler}"
    );
    assert_eq!(handler.related.len(), 1);
    let span = handler.related[0].span;
    let line = src.lines().nth(span.line as usize - 1).unwrap();
    assert_eq!(
        &line[span.col as usize - 1..span.end_col as usize - 1],
        "selct"
    );
}

#[test]
fn slot_bindings_follow_the_nearest_group_and_keep_other_caller_providers() {
    use crate::compiled_components::{boot, find_by_test_id, Event, PropId};
    // The accessible button lowers inline. A plain button also exercises
    // slot arguments passed to a shared body.
    let plain = GROUPS.replace("aria-pressed=(chosen == label)", "appearance=\"none\"");
    let (shared, inline) = accepted(&plain);
    assert_eq!(shared.component_uses.len(), 4);
    for plan in [contract::compile(GROUPS).unwrap(), shared, inline] {
        let mut runner = boot(plan.redecode().unwrap()).unwrap();
        for id in ["two", "three", "four"] {
            let item = find_by_test_id(&runner, id).unwrap();
            runner.dispatch(item, Event::Press).unwrap();
        }
        for (id, value) in [
            ("one", "three"),
            ("two", "two"),
            ("three", "three"),
            ("four", "four"),
        ] {
            let text = find_by_test_id(&runner, &format!("value-{id}")).unwrap();
            let props = &runner.kernel().node(text).unwrap().props;
            assert_eq!(props.str(PropId::Text).unwrap(), format!("caller/{value}"));
        }
    }
}

#[test]
fn a_slot_binding_wins_over_an_inject_default() {
    use crate::compiled_components::find_by_test_id;
    let src = r#"component App:
  view:
    column:
      Word(id="outside")
      Compact():
        Word(id="inside")
component Compact:
  slot:
    compact = true
  view:
    column:
      children
component Word(id: string):
  inject:
    compact: bool = false
  view:
    text "Word" testId=id padding=(compact ? 4 : 12)
"#;
    let (shared, inline) = accepted(src);
    assert_eq!(shared.component_uses.len(), 2);
    for plan in [shared, inline] {
        let r = boot(plan).unwrap();
        for (id, points) in [("outside", 12.), ("inside", 4.)] {
            let word = find_by_test_id(&r, id).unwrap();
            let style = &r.kernel().node(word).unwrap().style;
            assert_eq!(style.padding_top, Dimension::Points(points), "{id}");
        }
    }
}

#[test]
fn a_root_default_reaches_fills_and_providers_as_a_value() {
    use crate::compiled_components::{find_by_test_id, PropId};
    let src = r#"component App:
  inject:
    min: number = 3
    compact: bool = false
  provide:
    compact = compact
  view:
    column:
      Frame():
        text `${min(4, 9)} ${min}` testId="fill"
      Word()
component Frame:
  slot
  view:
    row:
      children
component Word:
  inject:
    compact: bool = true
  view:
    text "Word" testId="word" padding=(compact ? 4 : 12)
"#;
    let (shared, inline) = accepted(src);
    for plan in [shared, inline] {
        let r = boot(plan).unwrap();
        let node = |id| r.kernel().node(find_by_test_id(&r, id).unwrap()).unwrap();
        assert_eq!(node("fill").props.str(PropId::Text).unwrap(), "4 3");
        assert_eq!(node("word").style.padding_top, Dimension::Points(12.));
    }
}

#[test]
fn a_root_default_is_compared_as_its_declared_type() {
    contract::compile(
        r#"component App:
  inject:
    filter: string = "all"
  state status: enum<"open", "done"> = "open"
  action finish:
    status = "done"
  view:
    column:
      button status press=finish
      if filter == "all" || status == filter:
        text "Shown"
"#,
    )
    .unwrap();
}

#[test]
fn an_inject_default_reads_as_a_prop_default() {
    let body = r#"  state ids = initial
  action grow:
    ids = [1, 2]
  view:
    column:
      button "Grow" press=grow
      for n in ids key=n:
        text n.toString()
"#;
    let app = "component App:\n  view:\n    column:\n      Child()\n";
    let inject = "  inject:\n    initial: number[1] = []\n";
    let refusals = [
        format!("{app}component Child(initial: number[1] = []):\n{body}"),
        format!("{app}component Child:\n{inject}{body}"),
        format!("component App:\n{inject}{body}"),
    ]
    .map(|src| contract::compile(&src).unwrap_err());
    for refusal in &refusals {
        assert_eq!(refusal.id, "type-assign", "{refusal}");
    }
}

#[test]
fn a_root_without_a_default_is_told_to_write_one() {
    let err = contract::compile(
        "component Label:\n  inject:\n    accent: string\n  view:\n    text accent\n",
    )
    .unwrap_err();
    assert_eq!(err.id, "syntax-missing-provide", "{err}");
    assert!(err.message.contains("write a default"), "{err}");
}

#[test]
fn a_provided_list_does_not_bound_a_state_it_starts() {
    contract::compile(
        r#"component App:
  state ready = false
  provide:
    initial = ready ? [1] : []
  view:
    column:
      Child()
component Child:
  inject:
    initial: number[1]
  state ids = initial
  action grow:
    ids = [1, 2]
  view:
    button "Grow" press=grow
"#,
    )
    .unwrap();
}

#[test]
fn a_provided_none_needs_no_derive() {
    let src = r#"component App:
  state fallback = "none"
  provide:
    label = none
  view:
    column:
      Child(fallback)
component Child(fallback: string):
  inject:
    label: string?
  view:
    text (label ?? fallback)
"#;
    assert!(contract::compile(src).unwrap().derives.is_empty());
}

#[test]
fn a_provided_enum_state_needs_no_derive() {
    let src = r#"component App:
  state tone: enum<"dark", "light"> = "dark"
  action lighten:
    tone = "light"
  provide:
    tone = tone
  view:
    column:
      button "Light" press=lighten
      Badge()
component Badge:
  inject:
    tone: enum<"dark", "light">
  view:
    text "Badge" padding=(tone == "dark" ? 4 : 12)
"#;
    let (_, inline) = accepted(src);
    assert!(inline.derives.is_empty());
}

#[test]
fn a_preview_stub_supplies_only_action_injects() {
    let src = r#"component App:
  view:
    text "app"
component Opener:
  inject:
    open: action()
  view:
    button "Open" press=open
component Panel:
  inject:
    open: bool = false
  view:
    text (open ? "Shown" : "Hidden")
preview "Both":
  column:
    Opener()
    Panel()
"#;
    let report =
        contract::verify_previews_path_json("app.contract".as_ref(), None, Some(src)).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    let tree = report["previews"][0]["a11y_tree"].as_array().unwrap();
    assert!(tree.iter().any(|node| node["label"] == "Hidden"));
}

#[test]
fn slot_bindings_cannot_replace_caller_or_other_slot_bindings() {
    let source = GROUPS.replacen(
        "    prefix =",
        "    chosen = 1\n    pick = 2\n    prefix =",
        1,
    );
    let other = GROUPS.replace("        Group():", "        Other():")
        + "component Other:\n  slot:\n    chosen = 1\n    pick = 2\n  view:\n    children\n";
    for src in [source, other] {
        let err = contract::compile(&src).unwrap_err();
        assert_eq!(err.id, "syntax-slot-name-taken", "{err}");
        assert!(
            err.message.contains("chosen") && err.message.contains("pick"),
            "{err}"
        );
    }
}

#[test]
fn slot_bindings_are_typed_and_only_reach_injects_in_the_fill() {
    let named = GROUPS
        .replace("component Group:", "component Group(@footer?: view):")
        .replace("      children", "      children\n      @footer")
        .replace(
            "        Item(label=\"one\")",
            "        @footer:\n          Item(label=\"one\")",
        );
    let err = contract::compile(&named).unwrap_err();
    assert_eq!(err.id, "syntax-missing-provide", "{err}");

    for (from, to, id) in [
        (
            "chosen = current",
            "chosen = current\n    chosen = current",
            "syntax-duplicate-declaration",
        ),
        ("pick = select", "pick = 42", "type-action-provide-shape"),
        (
            "      children",
            "      Item(label=\"body\")\n      children",
            "syntax-missing-provide",
        ),
        (
            "    column:",
            "    column:\n      Item(label=\"outside\")",
            "syntax-missing-provide",
        ),
        ("Item(label=\"one\")", "text chosen", "type-unknown-name"),
    ] {
        let err = contract::compile(&GROUPS.replace(from, to)).unwrap_err();
        assert_eq!(err.id, id, "{err}");
    }
}
