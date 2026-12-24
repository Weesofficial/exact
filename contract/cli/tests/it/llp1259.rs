//! End-to-end compiler integration tests for LLP 1259.000–1259.004.

#[test]
fn llp1259_view_match_optional_none_and_option_predicates() {
    let src = r#"component App:
  state note: string? = some("hi")
  derive has = note.isSome()
  derive empty = note.isNone()
  view:
    column:
      text (has ? "yes" : "no")
      text (empty ? "empty" : "filled")
      match note:
        some(v):
          text v
"#;
    let plan = contract::compile(src).expect("compile optional-none match and isSome/isNone");
    assert!(!plan.nodes.is_empty());

    // Non-Option receiver on isSome() fails closed in typechecker.
    let bad = "component App:\n  state x = 1\n  derive h = x.isSome()\n  view:\n    text \"x\"\n";
    assert!(contract::compile(bad).is_err());
}

#[test]
fn llp1259_string_match_exhaustive_and_fail_closed() {
    let src = r#"component App:
  state tab = "home"
  derive title = match tab {
    case "home" => "Home",
    case "about" | "info" => "Info",
    case _ => "Other",
  }
  action next:
    match tab:
      "home":
        tab = "about"
      _:
        tab = "home"
  view:
    column:
      text title
      match tab:
        "home":
          text "Welcome"
        "about" | "info":
          text "About"
        _:
          text "Fallback"
      button "Next" press=next
"#;
    contract::compile(src).expect("compile exhaustive string match across expr, stmt, and view");

    // Missing `_` fails closed with type-match-nonexhaustive (P13).
    let non_exhaustive = r#"component App:
  state tab = "home"
  derive title = match tab {
    case "home" => "Home",
  }
  view:
    text title
"#;
    let err = contract::compile(non_exhaustive).unwrap_err();
    assert_eq!(err.id, "type-match-nonexhaustive", "{err:?}");

    // Duplicate string literal fails closed with type-match-duplicate.
    let dup = r#"component App:
  state tab = "home"
  derive title = match tab {
    case "home" => "A",
    case "home" => "B",
    case _ => "C",
  }
  view:
    text title
"#;
    let err = contract::compile(dup).unwrap_err();
    assert_eq!(err.id, "type-match-duplicate", "{err:?}");
}

/// An app whose one option `match` stands in each position a `match` can: a braced
/// expression, the end of a `fn`, an action and a view.
fn option_matches(cases: &[(&str, &str)]) -> [(&'static str, String); 4] {
    let lines = |before: &str, between: &str, after: &str| -> String {
        cases
            .iter()
            .map(|(pattern, value)| format!("{before}{pattern}{between}{value}{after}"))
            .collect()
    };
    let braced = lines("case ", " => ", ", ").replace("case /- ", "/- case ");
    [
        ("expression", format!("fn f(s: string?) -> string = match s {{ {braced}}}\ncomponent App:\n  state s: string? = none\n  view:\n    text(f(s))\n")),
        ("fn", format!("fn f(s: string?) -> string:\n  match s:\n{}\ncomponent App:\n  state s: string? = none\n  view:\n    text(f(s))\n", lines("    ", ": ", "\n"))),
        ("action", format!("component App:\n  state s: string? = none\n  state to = \"\"\n  action go:\n    match s:\n{}  view:\n    button(to, press=go)\n", lines("      ", ":\n        to = ", "\n"))),
        ("view", format!("component App:\n  state s: string? = none\n  view:\n    column:\n      match s:\n{}", lines("        ", ":\n          text(", ")\n"))),
    ]
}

#[test]
fn llp1259_option_match_reads_alike_in_every_position() {
    let (some, none, rest) = (("some(x)", "x"), ("none", "\"n\""), ("_", "\"n\""));
    let plans = |cases: &[(&str, &str)]| {
        option_matches(cases).map(|(position, src)| {
            contract::compile(&src)
                .unwrap_or_else(|e| panic!("{position} {cases:?}: {e}"))
                .encode()
        })
    };
    let written = plans(&[some, none]);
    assert_eq!(written[0], written[1], "the braced and the indented value");
    for cases in [
        &[none, some][..],
        &[some, rest],
        &[some, ("/- none", "\"off\""), none],
        &[("/- none", "\"off\""), none, some],
    ] {
        assert!(plans(cases) == written, "{cases:?}");
    }
    // `_` after `none` runs for a value, which it does not name.
    let (present, wild) = (("some(_)", "\"y\""), ("_", "\"y\""));
    assert!(plans(&[none, wild]) == plans(&[none, present]));

    for (cases, id) in [
        (
            &[some, ("some(y)", "y"), none][..],
            "syntax-duplicate-declaration",
        ),
        (&[none, none, some], "syntax-duplicate-declaration"),
        (&[rest, some], "type-match-unreachable"),
        (&[some, rest, none], "type-match-unreachable"),
        (&[some, none, rest], "type-match-unreachable"),
        (&[none], "contract-match-arms"),
        (&[some, ("Big", "\"b\"")], "syntax-expected"),
        (&[none, ("_", "_")], "type-unknown-name"),
        (&[none, ("_", "__opt_0")], "type-unknown-name"),
    ] {
        for (position, src) in option_matches(cases) {
            let e = contract::compile(&src).expect_err(position);
            assert_eq!(e.id, id, "{position} {cases:?}: {e}");
        }
    }
    // Only a view may leave `none` out, and a disabled case is left out.
    let missing = Some("contract-match-arms".to_string());
    for cases in [&[some][..], &[some, ("/- none", "\"off\"")]] {
        let ids = option_matches(cases)
            .map(|(_, src)| contract::compile(&src).err().map(|e| e.id.to_string()));
        assert_eq!(
            ids,
            [missing.clone(), missing.clone(), missing.clone(), None],
            "{cases:?}"
        );
    }
}

#[test]
fn llp1259_option_wildcard_preserves_outer_names() {
    let src = r#"type Item = { title: string? }
fn f(s: string?, __opt_0: Item) -> string = (match s { case none => none, case _ => some(__opt_0) })?.title ?? "empty"
component App:
  state s: string? = some("value")
  view:
    text(f(s, Item(title=some("ready"))))
"#;
    let plan = |src: &str| contract::compile(src).unwrap().encode();
    let wildcard = plan(src);
    assert_eq!(wildcard, plan(&src.replace("__opt_0", "outer")));
    assert_eq!(wildcard, plan(&src.replace("case _", "case some(x)")));
}

#[test]
fn llp1259_option_value_without_a_name_is_no_symbol() {
    let path = std::path::Path::new("option.contract");
    let mut session = contract::CompileSession::new();
    let mut symbols = |src: String| {
        session.set_contract_overlay(path, src);
        session.symbols_json(path, None).unwrap()
    };
    for (position, src) in option_matches(&[("none", "\"n\""), ("_", "s ?? \"y\"")]) {
        let graph = symbols(src);
        assert!(!graph.contains("\"local\""), "{position}: {graph}");
    }
    // The outer `??` and its subject start at the same `match`. Only the inner case names x.
    let graph = symbols(
        r#"component App:
  state s: string? = none
  derive label = (match s { case some(x) => some(x), case none => none }) ?? "off"
  view:
    text(label)
"#
        .into(),
    );
    let graph: serde_json::Value = serde_json::from_str(&graph).unwrap();
    for key in ["definitions", "references"] {
        let names: Vec<_> = graph[key]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["kind"] == "local")
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["x"], "{key}");
    }
}

#[test]
fn llp1259_scalar_text_coercion() {
    let src = r#"routes nav:
  home "/" render=build
component App:
  state count = 42
  action inc:
    count = count + 1
  view:
    column navigationKey=top(nav).id:
      h1 count
      p count
      text count
      button count press=inc
"#;
    contract::compile(src).expect("compile number on text/h1/p/button/navigationKey");

    // Non-number scalar (bool) and compound types (list) remain refused (P13).
    let bad_bool = "component App:\n  state flag = true\n  view:\n    text flag\n";
    assert_eq!(
        contract::compile(bad_bool).unwrap_err().id,
        "lower-attr-type"
    );
    let bad_list = "component App:\n  state xs = [1, 2]\n  view:\n    text xs\n";
    assert_eq!(
        contract::compile(bad_list).unwrap_err().id,
        "lower-attr-type"
    );
}

#[test]
fn llp1259_list_helpers_bounded() {
    let src = r#"component App:
  state tags: number[8] = [1, 2]
  action add(x: number):
    tags = tags.prepend(x, 8)
  action flip(x: number):
    tags = tags.toggle(x, 8)
  view:
    column:
      text tags.length
      button "Add" press=add(3)
      button "Flip" press=flip(1)
"#;
    contract::compile(src).expect("compile bounded list prepend and toggle");

    let src = r#"component App:
  state tags: string[] = []
  derive flipped = tags.toggle("b")
  action flip(x: string):
    tags = tags.toggle(x)
  view:
    column:
      text flipped.length
      button "Flip" press=flip("a")
"#;
    contract::compile(src).expect("compile toggle without a cap");
}

#[test]
fn llp1259_control_bind_and_fail_closed() {
    let src = r#"component App:
  state name = ""
  state bio = ""
  state done = false
  state switched = false
  state level = 5
  state kind = "a"
  state day = "2026-12-11"
  view:
    column:
      input type="text" bind=name aria-label="Name"
      textarea bind=bio aria-label="Bio"
      input type="checkbox" bind=done aria-label="Done"
      input type="checkbox" switch bind=switched aria-label="Switch"
      input type="range" min=0 max=10 bind=level aria-label="Level"
      select bind=kind aria-label="Kind":
        option value="a" "A"
        option value="b" "B"
      input type="date" bind=day aria-label="Day"
"#;
    contract::compile(src).expect("compile bind= across admitted control types");

    let list = r#"component App:
  state selected: string[]? = none
  view:
    list virtualized=true bind=selected height=100:
      for id in ["A", "B"] key=id:
        row height=44:
          text id
"#;
    contract::compile(list).unwrap();
    for bad in [
        list.replace("string[]?", "number[]?"),
        list.replace("virtualized=true ", ""),
        list.replace("row height", "row aria-selected=true height"),
        list.replace("bind=selected", "bind=selected change=toggle"),
    ] {
        assert!(contract::compile(&bad).is_err(), "{bad}");
    }

    // Negative fail-closed cases (P13).
    for bad in [
        // Non-control tag
        "component App:\n  state s = \"\"\n  view:\n    text \"hi\" bind=s\n",
        // Non-state target (derive)
        "component App:\n  derive d = \"hi\"\n  view:\n    input type=\"text\" bind=d aria-label=\"D\"\n",
        // Conflicting explicit value=
        "component App:\n  state s = \"\"\n  view:\n    input type=\"text\" bind=s value=s aria-label=\"S\"\n",
        // Unsupported input type="radio" / "file" / "number"
        "component App:\n  state s = \"\"\n  view:\n    input type=\"radio\" bind=s aria-label=\"R\"\n",
        "component App:\n  state s = \"\"\n  view:\n    input type=\"file\" bind=s aria-label=\"F\"\n",
        "component App:\n  state n = 0\n  view:\n    input type=\"number\" bind=n aria-label=\"N\"\n",
    ] {
        assert!(contract::compile(bad).is_err(), "must fail closed: {bad}");
    }
}

#[test]
fn llp1259_builtin_host_shapes() {
    let src = r#"component App:
  resource clock = exactTime()
  resource acct = exactAccount()
  view:
    column:
      text clock.timeZone
      text clock.utcOffset
      text acct.state
"#;
    contract::compile(src).expect("compile exactTime() and exactAccount() without as shape");

    // User-shadowed ExactTime still compiles cleanly.
    let shadowed = r#"type ExactTime = { epochAtZero: number }
component App:
  resource clock = exactTime()
  view:
    text clock.epochAtZero
"#;
    contract::compile(shadowed).expect("compile user-shadowed ExactTime");

    // Omitting `as shape` on exactViewport() and external sources remains refused (P9/P13).
    let bad_vp = "component App:\n  resource vp = exactViewport()\n  view:\n    text \"x\"\n";
    assert!(contract::compile(bad_vp).is_err());
    let bad_ext = "component App:\n  resource items = fetchItems()\n  view:\n    text \"x\"\n";
    assert!(contract::compile(bad_ext).is_err());
}

const BOUND_LIST: &str = r#"component App:
  state selected: number[] = []
  view:
    column:
      list virtualized=true bind=selected height=120:
        for i in [0, 1, 2] key=i:
          button "Select" height=40
"#;

#[test]
fn list_selection_host_support() {
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, BOUND_LIST).unwrap();
    let saved = exact_plan::Plan::decode(&plan.encode()).unwrap();
    for (plan, map) in [(&plan, Some(&map)), (&saved, None)] {
        contract::check_plan_target(plan, "macos", map, path).unwrap();
        for target in ["ios", "android", "linux", "windows", "web"] {
            let Err(errors) = contract::check_plan_target(plan, target, map, path) else {
                panic!("{target}, mapped = {}", map.is_some())
            };
            let [error] = errors.as_slice() else {
                panic!("{errors:?}")
            };
            assert!(
                error.message.contains("Remove `bind`") && error.message.contains(target),
                "{error:?}"
            );
            if map.is_some() {
                assert_eq!(error.span.line, 5);
            }
        }
    }
}

#[test]
fn list_selection_and_split_read_both_report_their_refusals() {
    let source = format!(
        r#"routes nav:
  home "/" split Home empty=Leaf:
    leaf "/item" Leaf
{}component Home:
  view:
    text (splitCollapsed(nav, "home") ? "List" : "Shortcuts")
component Leaf:
  view:
    text "Leaf"
"#,
        BOUND_LIST.replace("    column:", "    column:\n      outlet")
    );
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
    for (target, refused) in [
        ("android", &["route-split-target", "lower-attr-tag"][..]),
        ("web", &["lower-attr-tag"]),
    ] {
        let errors = contract::check_plan_target(&plan, target, Some(&map), path).unwrap_err();
        let ids = errors.iter().map(|e| e.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids, refused, "{target}");
    }
}

#[test]
fn list_selection_needs_root_state() {
    let child = BOUND_LIST.replace("component App", "component Child");
    let source = format!("component App:\n  state visible = true\n  view:\n    column:\n      if visible:\n        Child()\n{child}");
    let errors = contract::compile(&source)
        .err()
        .expect("accepted child state");
    assert!(errors.message.contains("root state"), "{errors:?}");
}

#[test]
fn list_selection_requires_the_key_vocabulary() {
    let source = format!(
        "enum Key = *\"x\" | \"y\"\nenum Other = *\"z\" | \"y\"\n{}",
        BOUND_LIST
            .replace("number[]", "Key[]")
            .replace("[0, 1, 2]", "items")
            .replace("  view:", "  state items: Key[] = [\"x\"]\n  view:")
    );
    contract::compile(&source).unwrap();
    for ty in ["string", "Other"] {
        let src = source.replace(
            "items: Key[] = [\"x\"]",
            &format!("items: {ty}[] = [\"z\"]"),
        );
        let errors = contract::compile(&src)
            .err()
            .unwrap_or_else(|| panic!("accepted {ty}"));
        assert!(errors.message.contains("key type"), "{errors:?}");
    }
}
