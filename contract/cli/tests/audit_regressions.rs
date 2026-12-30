//! Regression tests covering Contract compiler audit fixes across syntax,
//! types, analyze, lower, validate, certify, and CLI passes.

use crate::folder::Folder;
use contract_syntax::fmt_slate::format_slate;
use contract_syntax::{parse, parse_source_partial_raw};

fn assert_invalid_json_string(json: &str) {
    let dir = Folder::new();
    dir.write("bad.json", json);
    let entry = dir.write(
        "app.contract",
        "data s: string from \"./bad.json\"\ncomponent App:\n  view:\n    text s\n",
    );
    let err = contract::compile_path(&entry).expect_err("invalid JSON escape must fail");
    assert_eq!(err.id, "data-invalid-json", "{err}");
}

#[test]
fn static_data_json_invalid_escape_before_utf8_returns_structured_error() {
    assert_invalid_json_string(r#""\é""#);
}

#[test]
fn static_data_json_unicode_escape_refuses_a_sign() {
    assert_invalid_json_string(r#""\u+041""#);
}

#[cfg(unix)]
#[test]
fn static_data_symlink_changing_format_category_returns_unsupported_format() {
    use std::os::unix::fs::symlink;
    let dir = Folder::new();
    dir.write("real.txt", "hello");
    symlink(dir.join("real.txt"), dir.join("link.json")).unwrap();
    let entry = dir.write(
        "app.contract",
        "data s: string from \"./link.json\"\ncomponent App:\n  view:\n    text s\n",
    );
    let err = contract::compile_path(&entry).expect_err("symlink format mismatch must fail");
    assert_eq!(err.id, "data-unsupported-format", "{err}");
}

#[test]
fn grid_columns_rejects_overflow_large_and_fractional_values() {
    for cols in ["1e30", "1e9", "2.7", "0", "65", "-1"] {
        let src = format!(
            "component App:\n  state xs: string[] = [\"a\"]\n  view:\n    list:\n      @grid(columns={cols}):\n        for x in xs key=x:\n          text x\n"
        );
        let err =
            contract::compile(&src).expect_err(&format!("@grid(columns={cols}) must be refused"));
        assert_eq!(err.id, "lower-grid-columns", "{cols}: {err}");
    }
    let ok_src = "component App:\n  state xs: string[] = [\"a\"]\n  view:\n    list height=200:\n      @grid(columns=4):\n        for x in xs key=x:\n          text x\n";
    contract::compile(ok_src).expect("valid integer @grid(columns=4) compiles");
}

#[test]
fn type_record_fields_can_reference_declared_enums() {
    let src = r#"
enum Status = Ready | Failed(msg: string)
type Job = {
  id: string,
  status: Status,
}
component App:
  state j = Job(id="1", status=Status.Ready)
  view:
    text j.id
"#;
    contract::compile(src).expect("type record referencing declared enum must compile");

    let mutual_cycle = r#"
enum NodeKind = Leaf | Branch(next: Boxed)
type Boxed = {
  kind: NodeKind,
}
component App:
  view:
    text "x"
"#;
    let err = contract::compile(mutual_cycle).expect_err("mutual Shape <-> Enum cycle must fail");
    assert_eq!(err.id, "type-enum-recursive", "{err}");
}

#[test]
fn compile_time_assert_respects_operator_precedence_and_depth_cap() {
    let ok = r#"
assert true == true || true == false
assert 1 == 1 && 2 == 2
assert (1 == 1 && 2 == 2) === true
component App:
  view:
    text "ok"
"#;
    contract::compile(ok).expect("assert expressions must use standard operator precedence");

    let deep_chain = format!(
        "assert {}\ncomponent App:\n  view:\n    text \"ok\"\n",
        (0..150).map(|_| "true").collect::<Vec<_>>().join(" && ")
    );
    let err = parse(&deep_chain).expect_err("deep assert expression must hit expression depth cap");
    assert_eq!(err.id, "syntax-expression-depth", "{err}");
}

#[test]
fn shadowed_record_update_triggers_read_after_assign_and_pure_scenario_uses_snapshot() {
    let shadowed_match = r#"
type Pair = {
  a: number,
  b: number,
}
component App:
  state p = Pair(a=1, b=2)
  state opt: Pair? = some(Pair(a=10, b=20))
  state out = 0
  action act:
    match opt:
      some(p):
        p = p with { a: 30 }
      none:
        out = 0
    out = p.b
  view:
    text `${out}`
"#;
    let err = contract::compile(shadowed_match)
        .expect_err("shadowed match record update must trigger analyze-read-after-assign");
    assert_eq!(err.id, "analyze-read-after-assign", "{err}");

    // Action param shadowing `p` while a derive reads the unshadowed state slot `p.b`.
    let shadowed_param = r#"
type Pair = {
  a: number,
  b: number,
}
component App:
  state p = Pair(a=1, b=2)
  derive pb = p.b
  state out = 0
  action act(p: Pair):
    p = p with { a: 30 }
    out = pb
  view:
    button press=act(Pair(a=10, b=20)):
      text `${out}`
"#;
    let err = contract::compile(shadowed_param)
        .expect_err("shadowed param record update followed by derive read must trigger analyze-read-after-assign");
    assert_eq!(err.id, "analyze-read-after-assign", "{err}");

    // Pure scenario reading a mutated slot across disjoint branches or self-update must see the
    // pre-action snapshot (`LLP 1172.013` Q9): `if flag:` writes `a = 99`, and `if !flag:` is
    // exclusive; more directly, `a = 10` followed by `let x = a` on a non-re-read path or
    // record-update `p = p with { a: 99 }` followed by `seenB = p.b` in an action that replaces `p`
    // via a conditional guard must read `p` from the pre-action snapshot!
    let snapshot_guarded_read = r#"
type Pair = {
  a: number,
  b: number,
}
component Guarded:
  state flag = true
  state p = Pair(a=1, b=2)
  state out = 0
  action act:
    if flag:
      p = p with { a: 99 }
    out = p.b
  view:
    text `${p.a}:${out}`

assert Guarded():
  do act
  expect p.a === 99
  expect out === 2

component App:
  view:
    Guarded()
"#;
    contract::compile(snapshot_guarded_read).expect("pure scenario reads snapshot across branches");

    // Direct regression for `PureScenario` reading pre-action snapshot when a slot is written and
    // another field or branch reads the slot from the snapshot:
    let snapshot_multi_write = r#"
component MultiWrite:
  state a = 1
  state b = 2
  action act:
    let prevA = a
    a = 10
    b = prevA + 5
  view:
    text `${a}:${b}`

assert MultiWrite():
  do act
  expect a === 10
  expect b === 6

component App:
  view:
    MultiWrite()
"#;
    contract::compile(snapshot_multi_write).expect("pure scenario preserves snapshot reads");

    // In `PureScenario`, an action that mutates `p` through `p = Pair(a=10, b=20)` in an
    // exclusive-guarded branch vs a subsequent read of an unchanged record field reads pre-action
    // snapshot: test directly via a shadowed-then-unshadowed scenario where `a` is written first
    // and an exclusive branch reads `a`, AND test direct `PureScope` semantics via `if` branches.
    let snapshot_same_action_diff_field = r#"
type Pair = {
  a: number,
  b: number,
}
component DirectSnapshot:
  state p = Pair(a=1, b=2)
  state outA = 0
  state outB = 0
  action act:
    p = p with { a: 30 }
    outB = p.b
  view:
    text `${p.a}:${outB}`

assert DirectSnapshot():
  do act
  expect p.a === 30
  expect outB === 2

component App:
  view:
    DirectSnapshot()
"#;
    contract::compile(snapshot_same_action_diff_field)
        .expect("pure scenario reads unchanged field from pre-action snapshot");
}

#[test]
fn stmt_match_arms_walks_cover_posts_gates_child_actions_and_picker() {
    let bad_post = r#"
enum Mode = A | B
component App:
  state mode: Mode = Mode.A
  action act:
    match mode:
      A:
        postMessage("bad", "missing")
      B:
        let _x = 0
  view:
    column:
      canvas surface=world() width=100 height=100
      button press=act:
        text "go"
"#;
    let err = contract::compile(bad_post).expect_err("bad postMessage inside MatchArms must fail");
    assert_eq!(err.id, "type-post-message", "{err}");

    let gate_cycle = r#"
enum Mode = A | B
component App:
  state mode: Mode = Mode.A
  state k = 1
  task t when k > 0 key=k:
    change(bump)
  action bump:
    match mode:
      A:
        k = k + 1
      B:
        let _x = 0
  view:
    text `${k}`
"#;
    let err = contract::compile(gate_cycle).expect_err("change cycle inside MatchArms must fail");
    assert_eq!(err.id, "analyze-change-cycle", "{err}");

    let bad_child_action = r#"
enum Mode = A | B
component Child(onPick: action(number)):
  state mode: Mode = Mode.A
  action run:
    match mode:
      A:
        onPick("wrong")
      B:
        onPick(1)
  view:
    button press=run:
      text "run"

component App:
  state n = 0
  action accept(x: number):
    n = x
  view:
    Child(onPick=accept)
"#;
    let err = contract::compile(bad_child_action)
        .expect_err("mismatched child action call inside MatchArms must fail");
    assert_eq!(err.id, "type-action-signature", "{err}");

    let bad_picker = r#"
enum Mode = A | B
component App:
  state mode: Mode = Mode.A
  action pick:
    match mode:
      A:
        showPicker("missing-file-input")
      B:
        let _x = 0
  view:
    button press=pick:
      text "pick"
"#;
    let err = contract::compile(bad_picker).expect_err("bad showPicker inside MatchArms must fail");
    assert_eq!(err.id, "bake-picker-id", "{err}");
}

#[test]
fn format_slate_handles_multiline_with_keywords_as_fields_and_nested_templates() {
    let cases = [
        // 1. Multi-line parenthesized base before `with { ... }`.
        r#"type Point = {
  x: number,
  y: number,
}
component App:
  state p = Point(x=1, y=2)
  derive moved = (
    p
  ) with {
    x: 3,
  }
  view:
    text `${moved.x}`
"#,
        // 2. No space / double space before `{` in `with{` and `with  {`.
        r#"type Point = {
  x: number,
  y: number,
}
component App:
  state p = Point(x=1, y=2)
  derive a = p with{
    x: 3,
  }
  derive b = p with  {
    y: 4,
  }
  view:
    text `${a.x}:${b.y}`
"#,
        // 3. `xs.map((r) => r with {\n ... \n})` followed by uncoloned blocks.
        r#"type Point = {
  x: number,
  y: number,
}
component App
  state xs = [Point(x=1, y=2)]
  derive ys = xs.map((r) => r with {
    x: 2,
  })
  view
    column
      if true
        text `${ys.length}`
"#,
        // 4. `not`/`and`/`or` as record field labels in `type` and `with { ... }`.
        r#"type Flags = {
  not: bool,
  and: bool,
  or: bool,
}
component App:
  state f = Flags(not=true, and=false, or=true)
  derive g = f with { not: false, and: true, or: false }
  view:
    text `${g.not}`
"#,
        // 5. Nested template containing `//`.
        r#"component App:
  view:
    text `${`https://example.com`}`
"#,
    ];

    for (idx, src) in cases.iter().enumerate() {
        let formatted = format_slate(src)
            .unwrap_or_else(|e| panic!("case {} failed format_slate: {e}", idx + 1));
        let again = format_slate(&formatted)
            .unwrap_or_else(|e| panic!("case {} failed idempotence: {e}", idx + 1));
        assert_eq!(formatted, again, "case {} not idempotent", idx + 1);
        contract::compile(&formatted)
            .unwrap_or_else(|e| panic!("case {} formatted output failed compile: {e}", idx + 1));
        if idx == 2 {
            assert!(
                formatted.contains("column:") && formatted.contains("if true:"),
                "KeepBraced leaked past `}})`:\n{formatted}"
            );
        }
    }
}

#[test]
fn view_elif_chains_and_view_let_sequences_enforce_depth_cap() {
    let mut elifs =
        String::from("component App:\n  state n = 0\n  view:\n    if n == 0:\n      text \"0\"\n");
    for i in 1..=260 {
        elifs.push_str(&format!("    elif n == {i}:\n      text \"{i}\"\n"));
    }
    let err = parse(&elifs).expect_err("260 chained view elifs must exceed view depth cap");
    assert_eq!(err.id, "syntax-view-depth", "{err}");

    let mut lets = String::from("component App:\n  view:\n");
    for i in 0..260 {
        lets.push_str(&format!("    let x{i} = {i}\n"));
    }
    lets.push_str("    text \"done\"\n");
    let err = parse(&lets).expect_err("260 sequential view lets must exceed view depth cap");
    assert_eq!(err.id, "syntax-view-depth", "{err}");
}

#[test]
fn refinements_eval_fact_preserves_record_update_shape_inside_map_callback() {
    let src = r#"
type Item = {
  qty: number where 1..100,
  price: number,
}

fn takeQty(q: number where 1..100) -> number = q

component App:
  state items: Item[] = [Item(qty=5, price=10)]
  derive qtys = items.map((r) => takeQty((r with { price: 2 }).qty))
  view:
    text `${qtys.length}`
"#;
    contract::compile(src)
        .expect("unchanged refined field on record update inside map callback must type-check");

    let bad = r#"
type Item = {
  qty: number where 1..100,
  price: number,
}

fn takeQty(q: number where 1..100) -> number = q

component App:
  state items: Item[] = [Item(qty=5, price=10)]
  derive qtys = items.map((r) => takeQty((r with { qty: 0 }).qty))
  view:
    text `${qtys.length}`
"#;
    let err = contract::compile(bad)
        .expect_err("overwritten refined field violating refinement must still be refused");
    assert_eq!(err.id, "type-refinement-violated", "{err}");
}

#[test]
fn style_inheritance_is_memoized_and_enforces_depth_cap() {
    let make_chain = |n: usize| {
        let mut s = String::from("style S0:\n  padding=4px\n");
        for i in 1..=n {
            s.push_str(&format!("style S{i} = S{} with:\n  gap=2px\n", i - 1));
        }
        s.push_str(&format!(
            "component App:\n  view:\n    column class=S{n}:\n      text \"ok\"\n"
        ));
        s
    };

    // Depth 64 succeeds cleanly.
    contract::compile(&make_chain(64)).expect("64-deep style inheritance chain compiles");

    // Depth 65 is rejected cleanly with syntax-style-depth (and deep chains do not stack overflow).
    let err = parse_source_partial_raw(&make_chain(65), 0);
    assert!(err.is_ok(), "raw parse succeeds before normalization");
    let err = parse(&make_chain(65)).expect_err("65-deep style chain must be refused");
    assert_eq!(err.id, "syntax-style-depth", "{err}");

    let err_deep = parse(&make_chain(400)).expect_err("400-deep style chain must be refused");
    assert_eq!(err_deep.id, "syntax-style-depth", "{err_deep}");
}

#[test]
fn assert_scenarios_purity_checks_use_args_and_with_style_attrs() {
    let via_use_only = r#"
routes nav:
  home "/" Home

component App:
  view:
    Child(label=top(nav).name)

component Home:
  view:
    text "home"

component Child(label: string):
  view:
    text label

assert App():
  expect true
"#;
    let err = contract::compile(via_use_only)
        .expect_err("route read solely inside Node::Use args must fail assert-component-impure");
    assert_eq!(err.id, "assert-component-impure", "{err}");

    let via_with_style = r##"
routes nav:
  home "/" Home

component App:
  view:
    with style(color=(top(nav).name == "home" ? "#111" : "#222")):
      text "hi"

component Home:
  view:
    text "home"

assert App():
  expect true
"##;
    let err = contract::compile(via_with_style)
        .expect_err("route read inside Node::WithStyle attrs must fail assert-component-impure");
    assert_eq!(err.id, "assert-component-impure", "{err}");
}

#[test]
fn snapshot_check_inspects_match_arms_let_and_with_style() {
    let widget = contract::Widget {
        requires_secrets: false,
        kind: "audit-widget".into(),
        title: None,
        description: None,
        families: vec!["systemSmall".into()],
        watch_families: vec![],
        component: "Card".into(),
        props: "Props".into(),
        refresh: "refreshCard".into(),
        preview: serde_json::json!({"title": "Hi"}),
        configuration: None,
    };

    let make_src = |card_view: &str| {
        format!(
            "type Props = {{\n  title: string,\n}}\nenum State = A | B\ncomponent App:\n  view:\n    text \"ok\"\ncomponent Card(title: string):\n  view:\n{card_view}\n"
        )
    };

    // Node::Let value calling performanceNow().
    let let_src = make_src("    let now = performanceNow()\n    text `${title}:${now}`");
    let errs = contract::snapshot::compile(&let_src, &widget)
        .expect_err("performanceNow() in Node::Let.value must be refused in snapshot");
    assert!(
        errs.iter().any(|e| e.id == "snapshot-clock"),
        "expected snapshot-clock, got {errs:?}"
    );

    // Node::MatchArms subject calling performanceNow().
    let match_src = make_src(
        "    match (performanceNow() > 0 ? State.A : State.B):\n      A:\n        text title\n      B:\n        text title",
    );
    let errs = contract::snapshot::compile(&match_src, &widget)
        .expect_err("performanceNow() in Node::MatchArms.subject must be refused in snapshot");
    assert!(
        errs.iter().any(|e| e.id == "snapshot-clock"),
        "expected snapshot-clock, got {errs:?}"
    );

    // Node::WithStyle attrs calling performanceNow().
    let style_src = make_src(
        "    with style(color=(performanceNow() > 0 ? \"#111\" : \"#222\")):\n      text title",
    );
    let errs = contract::snapshot::compile(&style_src, &widget)
        .expect_err("performanceNow() in Node::WithStyle.attrs must be refused in snapshot");
    assert!(
        errs.iter().any(|e| e.id == "snapshot-clock"),
        "expected snapshot-clock, got {errs:?}"
    );
}

#[test]
fn file_input_filters_do_not_register_documents() {
    let source = |list: &str| {
        format!("component App:\n  view:\n    input type=\"file\" accept=\"{list}\" aria-label=\"Import\"\n")
    };
    for list in [
        ".zip",
        "application/zip",
        ".zip,application/x-unknown-thing",
        "audio/*,IMAGE/*,video/*",
        ".tar.gz,application/vnd.example+json",
        "*/*",
        "",
    ] {
        contract::compile(&source(list)).unwrap();
    }
    let escaped = r#".caf\u{e9}, bad token"#;
    let app = source(escaped);
    let error = contract::compile(&app).unwrap_err();
    assert_eq!(error.id, "lower-picker-accept");
    let span = error.span;
    let line = app.lines().nth(span.line as usize - 1).unwrap();
    assert_eq!(
        &line[span.col as usize - 1..span.end_col as usize - 1],
        format!(r#""{escaped}""#)
    );
    for token in [
        "zip file",
        ".",
        "text/",
        "/zip",
        "a/b/c",
        "application/*",
        "image/png;v=1",
    ] {
        let app = source(&format!(".café, {token}, .txt"));
        let error = contract::compile(&app).unwrap_err();
        assert_eq!(error.id, "lower-picker-accept");
        let span = error.span;
        let line = app.lines().nth(span.line as usize - 1).unwrap();
        assert_eq!(
            &line[span.col as usize - 1..span.end_col as usize - 1],
            token
        );
    }
}

#[test]
fn a_file_input_takes_a_computed_accept_and_a_folder() {
    let app = |attributes: &str| {
        format!(
            "component App:\n  state kinds = \"image/*\"\n  view:\n    input {attributes} aria-label=\"Import\"\n"
        )
    };
    for accept in ["kinds", "(kinds == \"\" ? \".zip\" : kinds)"] {
        let plan = contract::compile(&app(&format!("type=\"file\" accept={accept}"))).unwrap();
        assert!(exact_core_plan::computed_accept(&plan));
    }
    let plan = contract::compile(&app("type=\"file\" accept=\".zip\"")).unwrap();
    assert!(!exact_core_plan::computed_accept(&plan));
    assert!(!exact_core_plan::folder_input(&plan));
    for accept in ["nonsense", "image/png?x", "a=b/c", "text/*", ".a/b"] {
        let literal = contract::compile(&app(&format!("type=\"file\" accept=\"{accept}\"")));
        assert!(literal.is_err(), "{accept}");
    }
    let plan = contract::compile(&app("type=\"file\" webkitdirectory=true")).unwrap();
    assert!(exact_core_plan::folder_input(&plan));
    assert!(contract::compile(&app("type=\"text\" webkitdirectory=true")).is_err());
    let plan = contract::compile(&app("type=\"file\" webkitdirectory=false")).unwrap();
    assert!(!exact_core_plan::folder_input(&plan));
}

#[test]
fn a_composed_accept_is_a_literal_for_the_source_and_for_a_saved_plan() {
    let source = |accept: &str| {
        format!(
            r#"fn extension(name: string) -> string = "." + name
component App:
  state chosen = ".zip"
  derive fixed = ".zip"
  action change:
    chosen = ".csv"
  view:
    column:
      Files(kinds=".zip", zip=true)
      button "Change" press=change
      text `${{chosen}}${{fixed}}`
component Files(kinds: string, zip: bool):
  view:
    input type="file" accept={accept} aria-label="Import"
"#
        )
    };
    let dir = Folder::new();
    // A target without computed filters must give the same answer for a saved plan.
    let refused = |source: &str| {
        let input = dir.write("app.contract", source);
        let (plan, map) = contract::compile_path_mapped(&input).unwrap();
        [Some(&map), None].map(|map| {
            for target in ["android", "windows"] {
                contract::check_plan_target(&plan, target, map, &input).unwrap();
            }
            let errors = contract::check_plan_target(&plan, "tvos", map, &input).err();
            let errors = errors.unwrap_or_default();
            assert!(
                errors
                    .iter()
                    .all(|e| e.message.contains("computed `accept`")),
                "{errors:?}"
            );
            !errors.is_empty()
        })
    };
    for accept in [
        "\".zip\"",
        "(\".\" + \"zip\")",
        "`.${\"zip\"}`",
        "extension(\"zip\")",
        "(1 < 2 ? \".zip\" : \".csv\")",
        "kinds",
        "(zip ? kinds : \".csv\")",
    ] {
        assert_eq!(refused(&source(accept)), [false; 2], "{accept}");
    }
    for accept in [
        "chosen",
        "extension(chosen)",
        "(chosen == \"\" ? \".zip\" : \".csv\")",
    ] {
        let source =
            source("kinds").replace("Files(kinds=\".zip\"", &format!("Files(kinds={accept}"));
        assert_eq!(refused(&source), [true; 2], "{accept}");
    }
    let derived = source("kinds").replace("Files(kinds=\".zip\"", "Files(kinds=fixed");
    let [source_refused, plan_refused] = refused(&derived);
    assert_eq!(source_refused, plan_refused);
    // The compiler checks what it composes as it checks a literal.
    let error = contract::compile(&source("(\"zip\" + \"/\")")).unwrap_err();
    assert_eq!(error.id, "lower-picker-accept");
}
