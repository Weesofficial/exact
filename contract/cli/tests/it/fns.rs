//! Contract functions share repeated arithmetic and otherwise expand inline (LLP 1017 P5).

use crate::exact_runner::Kernel;
use crate::exact_runner::{DataError, DataSource, Runner};
use exact_kernel_style::PropValue;
use exact_plan::Value;
use std::path::Path;

#[derive(Default)]
struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

fn corpus(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../corpus")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn a_fn_is_a_pure_expression_over_its_parameters_expanded_where_called() {
    let plan = contract::compile(&corpus("fn.contract")).unwrap();
    let plan = contract::bake(plan, NoData).unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(r.derive("price"), Some(&Value::str("$12")));
    assert_eq!(r.derive("label"), Some(&Value::str("yes")));
    r.act("flip", vec![]).unwrap();
    assert_eq!(r.derive("label"), Some(&Value::str("no")));
    r.act("bump", vec![]).unwrap();
    assert_eq!(r.slot("cents"), Some(&Value::Number(5000.0)));
    assert_eq!(r.derive("price"), Some(&Value::str("$50")));
    let k = r.kernel();
    let key = k.find_by_test_id("quad")[0];
    let text = k
        .node_by_key(key)
        .unwrap()
        .props
        .iter()
        .find_map(|(id, v)| match v {
            PropValue::Str(s) if id.name() == "text" => Some(s.to_string()),
            _ => None,
        });
    assert_eq!(text.as_deref(), Some("12"));
}

#[test]
fn a_fn_sees_only_its_parameters_and_is_typed_like_a_roster_call() {
    let src = "fn f(n: number) -> number = n + cents\ncomponent A:\n  state cents = 1\n  view:\n    text `${f(1)}`\n";
    let e = contract::compile(src).unwrap_err();
    assert_eq!(e.id, "type-unknown-name", "{e}");
    let src = "fn f(n: number) -> number = n\ncomponent A:\n  view:\n    text `${f(\"a\")}`\n";
    let e = contract::compile(src).unwrap_err();
    assert_eq!(e.id, "type-argument", "{e}");
    let src = "fn f(n: number) -> number = n\ncomponent A:\n  view:\n    text `${f(1, 2)}`\n";
    let e = contract::compile(src).unwrap_err();
    assert_eq!(e.id, "type-arity", "{e}");
}

#[test]
fn scoped_actions_and_action_props_keep_their_names_when_the_roster_grows() {
    // @ref LLP 1038 D3 — `open` already names actions in the shipped readers.
    let plan = contract::compile(
        r#"component App
  state selected = ""
  action open(value: string)
    selected = value
  view
    column
      button "Direct" testId="direct" press=open("direct")
      Row(open=open)
component Row
  props
    open: action
  view
    button "Prop" testId="prop" press=open("prop")
"#,
    )
    .unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    for id in ["direct", "prop"] {
        let key = r.kernel().find_by_test_id(id)[0];
        let view = r.kernel().node_by_key(key).unwrap().id;
        r.dispatch(view, crate::exact_runner::Event::Press).unwrap();
        assert_eq!(r.slot("selected"), Some(&Value::str(id)));
    }
}

/// A call that fails to type against an action or `fn` named like a
/// standard function says the name is the app's (an action `sortBy(key)`
/// beside a `derive` calling the standard `sortBy`).
#[test]
fn a_refused_call_of_a_name_that_shadows_a_standard_function_says_so() {
    let shadowed = |src: &str, id: &str, line: u32, kind: &str| {
        let e = contract::compile(src).unwrap_err();
        assert_eq!(e.id, id, "{e}");
        let note = format!(
            "`sortBy` here is your {kind} at line {line}, which shadows the standard function `sortBy`"
        );
        assert!(e.message.contains(&note), "{e}");
    };
    let rows = "type Row = {\n  n: number,\n}\n";
    let action = format!(
        "{rows}component App\n  state rows = [Row(n=1)]\n  state key = \"\"\n  derive sorted = sortBy(rows, r => r.n, \"desc\")\n  action sortBy(k: string)\n    key = k\n  view\n    text `${{sorted.length}}`\n"
    );
    shadowed(&action, "type-arity", 8, "action");
    let action = action.replace("sortBy(rows, r => r.n, \"desc\")", "sortBy(1)");
    shadowed(&action, "type-argument", 8, "action");
    let fun = format!(
        "{rows}fn sortBy(k: string) -> string = k\ncomponent App\n  state rows = [Row(n=1)]\n  view\n    text `${{sortBy(rows, r => r.n).length}}`\n"
    );
    shadowed(&fun, "type-arity", 4, "`fn`");
    // Another component's string prop of the name is no part of it.
    let other = "component Row\n  props\n    sortBy: string\n  view\n    text sortBy\n";
    shadowed(&format!("{fun}{other}"), "type-arity", 4, "`fn`");
    // A child's action, lifted into the root as `sortBy#1`, is found under its own name.
    let lifted = "component App\n  view\n    Used()\ncomponent Used\n  state n = 0\n  action sortBy(k: number)\n    n = k\n  view\n    Child(sortBy=sortBy)\ncomponent Child\n  props\n    sortBy: action\n  view\n    button \"x\" press=sortBy(\"wrong\")\n";
    shadowed(lifted, "type-argument", 6, "action");
    // With a second component declaring the name, which one it is goes unsaid.
    let twice = format!("{lifted}component AAA\n  state m = 0\n  action sortBy(k: number)\n    m = k\n  view\n    text \"a\"\n");
    let e = contract::compile(&twice).unwrap_err();
    assert_eq!(e.id, "type-argument", "{e}");
    assert!(!e.message.contains("here is your"), "{e}");
    // A name that shadows nothing says nothing more.
    let e = contract::compile(&action.replace("sortBy", "pick")).unwrap_err();
    assert!(!e.message.contains("shadows"), "{e}");
}

/// LLP 1088 D4 reads an initializer's call targets as `infer` resolves them: a roster call or
/// a file `fn` that shares a state's name is not that state, and a state named like the
/// roster call it starts from compiles. An action called there is still refused.
#[test]
fn an_initializer_calls_the_roster_and_fns_not_states_of_that_name() {
    for src in [
        "component App\n  state length = \"abc\".length\n  view\n    text `${length}`\n",
        "fn twice(n: number) -> number = n * 2\ncomponent App:\n  state twice = twice(2)\n  view:\n    text `${twice}`\n",
        "fn twice(n: number) -> number = n * 2\ncomponent App:\n  state n = twice(2)\n  state twice = 1\n  view:\n    text `${n} ${twice}`\n",
    ] {
        if let Err(e) = contract::compile(src) {
            panic!("{src}\n{} {}", e.id, e.message);
        }
    }
    let e = contract::compile(
        "component App\n  state n = go()\n  action go\n    n = 1\n  view\n    text `${n}`\n",
    )
    .unwrap_err();
    assert_eq!(e.id, "type-initializer-scope", "{}", e.message);
}

#[test]
fn fn_dag_expansion_is_bounded_and_refused_promptly() {
    let mut distinct = String::from("fn f0(x: number) -> number = x\n");
    let mut conditional = String::from("fn f0(x: number) -> number = x\n");
    for i in 1..=20 {
        let p = i - 1;
        distinct.push_str(&format!(
            "fn f{i}(x: number) -> number = f{p}(x) + f{p}(x + 1) + f{p}(x + 2)\n"
        ));
        conditional.push_str(&format!(
            "fn f{i}(x: number) -> number = (x > 0 ? f{p}(x) : 0) + (x > 0 ? f{p}(x) : 0) + (x > 0 ? f{p}(x) : 0)\n"
        ));
    }
    let tail = "component App\n  view\n    text `${f20(0)}`\n";
    for src in [format!("{distinct}{tail}"), format!("{conditional}{tail}")] {
        let started = std::time::Instant::now();
        let e = contract::compile(&src).unwrap_err();
        assert_eq!(e.id, "lower-fn-size", "{e}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}

#[test]
fn app_functions_shadow_authored_calls_only() {
    let plan = contract::compile(
        r#"routes nav:
  home "/"
  item "/item/:id/:n" ?q: string

fn encodeURIComponent(s: string) -> string = "wrong"
fn encodeRouteSegment(s: string) -> string = "[" + s + "]"
fn toString(n: number) -> string = "N"

component App:
  state id = "a b"
  state v = 3
  state m = 10
  view:
    column:
      text path("item", id, v) testId="path"
      text path("item", id, v, q=id) testId="query"
      text encodeRouteSegment(id) testId="own"
      text toString(v) testId="number"
      progress aria-label="Progress" value=v max=m testId="progress"
      text "Level" aria-label="Level" role="slider" aria-valuenow=v testId="slider"
"#,
    )
    .unwrap();
    let r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    for (id, name, expected) in [
        ("path", "text", "/item/a%20b/3"),
        ("query", "text", "/item/a%20b/3?q=a%20b"),
        ("own", "text", "[a b]"),
        ("number", "text", "N"),
        ("progress", "value", "3"),
        ("progress", "max", "10"),
        ("slider", "accessibilityValueNow", "3"),
    ] {
        let key = r.kernel().find_by_test_id(id)[0];
        let node = r.kernel().node_by_key(key).unwrap();
        let actual = node.props.iter().find_map(|(p, v)| match v {
            PropValue::Str(s) if p.name() == name => Some(s.as_str()),
            _ => None,
        });
        assert_eq!(actual, Some(expected), "{id} {name}");
    }
}

#[test]
fn a_static_path_compiles_to_the_same_code_as_its_literal() {
    let source = r#"routes nav:
  home "/"
  about "/about/company"
component App:
  view:
    text path("about")
"#;
    let literal = source.replace(r#"path("about")"#, r#"("/about/company")"#);
    let path = contract::compile(source).unwrap();
    let direct = contract::compile(&literal).unwrap();
    assert_eq!(path.code, direct.code);
}

fn run_forwarded(source: &str, bindings: usize) -> Runner<NoData> {
    use exact_plan::Opcode;
    let plan = contract::compile(source).unwrap();
    let plan = exact_plan::Plan::decode(&plan.encode()).unwrap();
    let ops: Vec<_> = crate::exact_runner::vm::instructions(plan.code(plan.actions[0].body))
        .map(|i| i.unwrap().op)
        .collect();
    let count = |op| ops.iter().filter(|&&o| o == op).count();
    assert_eq!(count(Opcode::BindLocal), bindings, "{ops:?}");
    assert_eq!(count(Opcode::DropLocal), bindings);

    let mut runner = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    runner.act("run", vec![]).unwrap();
    runner
}

#[test]
fn forwarded_arguments_share_only_live_unconverted_locals() {
    let source = r#"fn mix(x: number, y: number, z: number) -> number = x * 100 + y * 10 + z
fn outer(x: number, y: number) -> number = mix(y, x + 1, y) + x
component App:
  state a = 2
  state b = 7
  state result = 0
  action run:
    result = outer(a, b)
  view:
    text `${result}`
"#;
    let runner = run_forwarded(source, 3);
    assert_eq!(runner.slot("result"), Some(&Value::Number(739.0)));
}

#[test]
fn forwarded_callback_arguments_keep_their_index_and_value() {
    let source = r#"fn tag(value: number, pos: number) -> string = `${pos}-${value}`
component App:
  state values = [42, 21, 13]
  state label = ""
  action run:
    label = values.map((value, i) => tag(value, i)).join(",")
  view:
    text label
"#;
    let runner = run_forwarded(source, 0);
    assert_eq!(runner.slot("label"), Some(&Value::str("0-42,1-21,2-13")));
}

#[test]
fn forwarded_ids_still_convert_at_the_parameter_boundary() {
    let source = r#"type Item = { id: Id<Item, number> }
fn print(id: Id<Item, string>) -> string = formatId(id)
fn forward(id: Id<Item, number>) -> string = print(id)
component App:
  state key: Id<Item, number> = parseId<Item, number>(41)
  state label = ""
  action run:
    label = forward(key)
  view:
    text label
"#;
    let runner = run_forwarded(source, 2);
    assert_eq!(runner.slot("label"), Some(&Value::str("41")));
}

fn boot(plan: exact_plan::Plan) -> Runner<NoData> {
    let plan = exact_plan::Plan::decode(&plan.encode()).unwrap();
    Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

/// A helper repeated across actions is one body in the plan. A `fn` that
/// calls another, or reads anything but numbers, still expands inline.
#[test]
fn only_an_arithmetic_fn_is_compiled_once() {
    let calls: String = (0..8)
        .map(|i| format!("  action a{i}:\n    n = score(n, {i})\n"))
        .collect();
    let source = format!(
        "fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7\nfn nested(x: number) -> number = score(x, 1)\nfn sign(x: number) -> string = x > 0 ? \"+\" : \"-\"\ncomponent App:\n  state n = 1\n  state s = \"\"\n{calls}  action b:\n    s = sign(n)\n    n = nested(n)\n  view:\n    text `${{n}} ${{s}}`\n"
    );
    let plan = contract::compile(&source).unwrap();
    let [score] = plan.functions.as_slice() else {
        panic!("one compiled body: {:?}", plan.functions)
    };
    assert_eq!(score.arity, 2);
    let mut runner = boot(plan);
    for action in ["a3", "a5", "b"] {
        runner.act(action, vec![]).unwrap();
    }
    assert_eq!(runner.slot("n"), Some(&Value::Number(80367.0)));
    assert_eq!(runner.slot("s"), Some(&Value::str("+")));
}

// Four calls per item exceed the derive budget if a numeric call consumes it.
#[test]
fn shared_calls_keep_the_inline_work_limits() {
    let source = r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  state out = 0
  action run:
    out = sum(range(16385).map(i => score(i, 1) - score(i, 2) + score(i, 3) - score(i, 4)))
  view:
    text `${out}`
"#;
    let plan = contract::compile(source).unwrap();
    assert_eq!(plan.functions.len(), 1);
    let mut runner = boot(plan);
    runner.act("run", vec![]).unwrap();
    assert_eq!(runner.slot("out"), Some(&Value::Number(-34. * 16385.)));
}

#[test]
fn a_shared_leaf_counts_towards_depth_and_expanded_work() {
    let leaf = ["x"; 20].join(" + ");
    for (height, repeated, limit) in [(33, false, "lower-fn-depth"), (10, true, "lower-fn-size")] {
        let mut source = format!("fn f0(x: number) -> number = {leaf}\n");
        for i in 1..=height {
            let prev = i - 1;
            source += &format!("fn f{i}(x: number) -> number = f{prev}(x)");
            if repeated {
                source += &format!(" + f{prev}(x + 1)");
            }
            source += "\n";
        }
        source += &format!("component App:\n  state n = 2\n  action warm:\n    n = f0(n) + f0(1) + f0(2)\n  action run:\n    n = f{height}(n)\n  view:\n    text `${{n}}`\n");
        let err = contract::compile(&source).err().expect(limit);
        assert_eq!(err.id, limit, "{err}");
    }
}

#[test]
fn a_single_call_does_not_add_a_function_table() {
    let source = "fn one(x: number) -> number = x * 31 + x * 17 - x % 7\ncomponent App:\n  state n = 2\n  action run:\n    n = one(n)\n  view:\n    text `${n}`\n";
    assert!(contract::compile(source).unwrap().functions.is_empty());
}

#[test]
fn resolved_nodes_read_shared_arithmetic_in_a_compiled_component() {
    let plan = contract::compile_at_tier(
        r#"fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7
component App:
  view:
    column:
      Badge(n=1)
      Badge(n=2)
component Badge:
  props:
    n: number
  derive first = score(n, 2)
  view:
    text `${first} ${score(n, 3)} ${score(n, 4)}`
"#,
        contract::ComponentTier::Frames,
    )
    .unwrap();
    assert_eq!(plan.component_defs.len(), 1);
    assert_eq!(plan.functions.len(), 1);
    let views = contract::resolved_use::UseViews::new(&plan);
    let labels: Vec<_> = views
        .nodes()
        .filter_map(|node| {
            let text = node.bindings().find(|b| {
                b.kind == exact_plan::BindingKind::Prop
                    && b.id == exact_kernel_style::PropId::Text as u16
            })?;
            node.literal_value(text.expr)
        })
        .collect();
    assert_eq!(labels, [Value::str("64 81 98"), Value::str("94 111 128")]);
}
