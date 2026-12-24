//! Direct canonical plan-bytes validation and dispatch in `IbexAppCarrier`
//! (`LLP 1208` D2, `LLP 1208.001` D2 #2).
use exact_js_api::{EngineConfig, JsEngine, RuntimeFault};
use exact_js_ibex::IbexAppCarrier;
use exact_js_ibex_compile::compile_module;
use exact_plan::builder::PlanBuilder;
use exact_plan::{Plan, TypeKind, TypesId, Value};
use std::num::NonZeroU32;
use std::rc::Rc;

struct Fixture {
    plan: Plan,
    params: Vec<TypesId>,
    ibc: Vec<u8>,
}

fn build_fixture() -> Fixture {
    let mut b = PlanBuilder::new(0, 0);
    let num = b.primitive(TypeKind::Number);
    let boolean = b.primitive(TypeKind::Bool);
    let string = b.primitive(TypeKind::String);
    let unit = b.primitive(TypeKind::Unit);
    let status_enum = b.string_enum(&["open".into(), "closed".into()]);
    let opt_text = b.option(string);
    let bounded_nums = b.list_with_maximum(num, NonZeroU32::new(3));
    let item_rec = b.record(
        "Item",
        &[
            ("id", num),
            ("status", status_enum),
            ("note", opt_text),
            ("active", boolean),
        ],
    );
    let reply_rec = b.record("Reply", &[("sum", num), ("label", string), ("count", num)]);

    let params = vec![item_rec, bounded_nums, unit];
    b.source("process", &params, reply_rec);
    b.source("ping", &[], num);
    b.source("badReply", &[num], num);
    let plan = b.finish().expect("valid plan");

    let source = r#"
        export function process(
            item: { id: number; status: "open" | "closed"; note: string | null; active: boolean },
            nums: number[],
            _unit: null,
        ): { sum: number; label: string; count: number } {
            let sum = item.id;
            for (let i = 0; i < nums.length; i++) sum += nums[i];
            const suffix = item.note === null ? "none" : item.note;
            const flag = item.active ? "on" : "off";
            return { sum, label: item.status + ":" + suffix + ":" + flag, count: nums.length };
        }
        export function ping(): number {
            return 42;
        }
        export function badReply(x: number): number {
            return x === 0 ? NaN : x;
        }
    "#;
    let ibc = compile_module("carrier_direct.ts", source)
        .expect("fixture compiles")
        .bytes;
    Fixture { plan, params, ibc }
}

fn valid_process_args() -> Value {
    Value::list(vec![
        Value::record(vec![
            Value::Number(10.5),
            Value::str("open"),
            Value::Option(Some(Rc::new(Value::str("café 🚀")))),
            Value::Bool(true),
        ]),
        Value::list(vec![
            Value::Number(1.0),
            Value::Number(2.5),
            Value::Number(3.0),
        ]),
        Value::Unit,
    ])
}

/// Reference oracle matching the previous `Value::from_bytes` + `Value::conforms` contract.
fn reference_accepts(plan: &Plan, params: &[TypesId], bytes: &[u8]) -> bool {
    let Ok(Value::List(args)) = Value::from_bytes(bytes) else {
        return false;
    };
    args.len() == params.len()
        && args
            .iter()
            .zip(params)
            .all(|(arg, &ty)| arg.conforms(plan, ty))
}

#[test]
fn direct_carrier_bytes_roundtrip_all_plan_types_and_zero_args() {
    let fx = build_fixture();
    let mut carrier =
        IbexAppCarrier::from_plan(fx.plan.clone(), fx.ibc.clone(), EngineConfig::default())
            .expect("carrier opens");

    // 1. Rich nested arguments (record + enum + option Some + bounded list + unit).
    let bytes = valid_process_args().to_bytes();
    let (reply_bytes, replaced) = carrier.invoke_bytes("process", &bytes).expect("succeeds");
    assert!(!replaced);
    let reply = Value::from_bytes(&reply_bytes).expect("valid reply bytes");
    assert_eq!(
        reply,
        Value::record(vec![
            Value::Number(17.0),
            Value::str("open:café 🚀:on"),
            Value::Number(3.0),
        ])
    );

    // 2. Option::None + empty bounded list + alternate enum member.
    let args2 = Value::list(vec![
        Value::record(vec![
            Value::Number(-4.0),
            Value::str("closed"),
            Value::Option(None),
            Value::Bool(false),
        ]),
        Value::list(vec![]),
        Value::Unit,
    ])
    .to_bytes();
    let (reply2, _) = carrier.invoke_bytes("process", &args2).expect("succeeds");
    assert_eq!(
        Value::from_bytes(&reply2).unwrap(),
        Value::record(vec![
            Value::Number(-4.0),
            Value::str("closed:none:off"),
            Value::Number(0.0),
        ])
    );

    // 3. Zero-argument source.
    let empty = Value::list(vec![]).to_bytes();
    let (ping_bytes, _) = carrier.invoke_bytes("ping", &empty).expect("ping succeeds");
    assert_eq!(Value::from_bytes(&ping_bytes).unwrap(), Value::Number(42.0));

    // 4. A non-finite return still answers, with a value its declared type refuses.
    let zero_arg = Value::list(vec![Value::Number(0.0)]).to_bytes();
    let (bad_reply, _) = carrier
        .invoke_bytes("badReply", &zero_arg)
        .expect("shape refusal answers");
    assert_eq!(
        Value::from_bytes(&bad_reply).unwrap(),
        Value::str("expected a number, got the non-finite number NaN")
    );
}

/// The engine refuses a reply only when its value does not conform, so the reason must not
/// conform either, whatever type the source declares.
#[test]
fn a_wrong_reply_names_its_place_and_conforms_to_no_declared_type() {
    let mut b = PlanBuilder::new(0, 0);
    let number = b.primitive(TypeKind::Number);
    let flag = b.primitive(TypeKind::Bool);
    let text = b.primitive(TypeKind::String);
    let unit = b.primitive(TypeKind::Unit);
    let level = b.string_enum(&["low".into(), "high".into()]);
    let some_text = b.option(text);
    let some_number = b.option(number);
    let texts = b.list(text);
    let numbers = b.list(number);
    let grid = b.list(numbers);
    let price = b.record("Price", &[("amount", some_number), ("tags", texts)]);
    let prices = b.list(price);
    let cart = b.record("Cart", &[("rows", prices), ("total", number)]);
    let wordy = b.record("Wordy", &[(&"field".repeat(80), price)]);
    let outer = b.record("Outer", &[("rows", wordy)]);
    let cases = [
        (
            outer,
            "{ rows: { [\"field\".repeat(80)]: { amount: 'secret', tags: [] } } }",
            "….amount: expected a number, got a string",
        ),
        (number, "'5'", "expected a number, got a string"),
        (number, "undefined", "expected a number, got undefined"),
        (number, "null", "expected a number, got null"),
        (number, "10n", "expected a number, got a bigint"),
        (
            number,
            "-1 / 0",
            "expected a number, got the non-finite number -Infinity",
        ),
        (flag, "1", "expected a bool, got a number"),
        (text, "7", "expected a string, got a number"),
        (text, "Symbol('s')", "expected a string, got a symbol"),
        (level, "true", "expected a string, got a bool"),
        (
            unit,
            "() => 1",
            "expected null or undefined, got a function",
        ),
        (some_text, "7", "expected a string, got a number"),
        (some_text, "['a']", "expected a string, got an array"),
        (texts, "'a'", "expected an array, got a string"),
        (texts, "new Set(['a'])", "expected an array, got a Set"),
        (
            texts,
            "['a', Promise.resolve('b')]",
            "[1]: expected a string, got a Promise",
        ),
        (
            texts,
            "['a', , 'c']",
            "[1]: expected a string, got undefined",
        ),
        (
            grid,
            "[[1], [2, '3']]",
            "[1][1]: expected a number, got a string",
        ),
        (cart, "[]", "expected an object, got an array"),
        (cart, "new Map()", "expected an object, got a Map"),
        (cart, "/a/", "expected an object, got a built-in object"),
        (
            cart,
            "{ rows: [] }",
            "total: expected a number, got undefined",
        ),
        (
            cart,
            "{ rows: [{ tags: [] }, { amount: 'secret', tags: [] }], total: 1 }",
            "rows[1].amount: expected a number, got a string",
        ),
        (
            cart,
            "{ rows: [{ amount: null, tags: ['a', 2] }], total: 1 }",
            "rows[0].tags[1]: expected a string, got a number",
        ),
    ];
    let mut module = String::new();
    for (index, (declared, answer, _)) in cases.iter().enumerate() {
        b.source(&format!("answer{index}"), &[], *declared);
        module += &format!("export function answer{index}(): any {{ return ({answer}); }}\n");
    }
    let plan = b.finish().unwrap();
    let ibc = compile_module("wrong_replies.ts", &module).unwrap().bytes;
    let mut carrier = IbexAppCarrier::from_plan(plan, ibc, EngineConfig::default()).unwrap();
    let no_args = Value::list(vec![]).to_bytes();
    for (index, (declared, answer, why)) in cases.into_iter().enumerate() {
        let (reply, _) = carrier
            .invoke_bytes(&format!("answer{index}"), &no_args)
            .unwrap_or_else(|fault| panic!("{answer} did not answer: {fault}"));
        let value = Value::from_bytes(&reply).unwrap_or_else(|e| panic!("{answer}: {e}"));
        assert!(
            !value.conforms(carrier.plan(), declared),
            "{answer}: {value:?}"
        );
        let mut shown = String::new();
        exact_plan::value::untyped_json(&value, &mut shown);
        assert_eq!(shown, format!("\"{why}\""), "{answer}");
    }
}

#[test]
fn reply_defaults_fill_missing_fields_and_preserve_zero_and_null_checks() {
    let mut builder = PlanBuilder::new(0, 0);
    let number = builder.primitive(TypeKind::Number);
    let flag = builder.primitive(TypeKind::Bool);
    let title = builder.primitive(TypeKind::String);
    let note = builder.option(title);
    let row = builder.record("Row", &[("count", number), ("pin", flag), ("note", note)]);
    builder.field_default(exact_plan::FieldsId(0), TypeKind::Number, "3");
    builder.field_default(exact_plan::FieldsId(1), TypeKind::Bool, "true");
    builder.field_default(exact_plan::FieldsId(2), TypeKind::String, "x");
    builder.source("load", &[number], row);
    let plan = Plan::decode(&builder.finish().unwrap().encode()).unwrap();
    let source = r#"
        export function load(index: number) {
            if (index === 0) return {};
            return { count: index === 1 ? 0 : null, pin: false, note: null };
        }
    "#;
    let module = compile_module("load.ts", source).unwrap();
    let mut carrier =
        IbexAppCarrier::from_plan(plan, module.bytes, EngineConfig::default()).unwrap();
    let mut load = |index| {
        let args = Value::list(vec![Value::Number(index)]).to_bytes();
        carrier.invoke_bytes("load", &args).unwrap().0
    };
    assert_eq!(
        load(0.0),
        Value::record(vec![
            Value::Number(3.0),
            Value::Bool(true),
            Value::some(Value::str("x"))
        ])
        .to_bytes()
    );
    assert_eq!(
        load(1.0),
        Value::record(vec![Value::Number(0.0), Value::Bool(false), Value::NONE]).to_bytes()
    );
    assert_eq!(
        load(2.0),
        Value::str("count: expected a number, got null").to_bytes()
    );
}

#[test]
fn direct_carrier_bytes_matches_conforms_refusals_without_spinning_vm() {
    let fx = build_fixture();
    let mut carrier =
        IbexAppCarrier::from_plan(fx.plan.clone(), fx.ibc.clone(), EngineConfig::default())
            .expect("carrier opens");

    // 1. Contract string-literal enum mismatch ("archived" not in "open" | "closed").
    let bad_enum = Value::list(vec![
        Value::record(vec![
            Value::Number(1.0),
            Value::str("archived"),
            Value::Option(None),
            Value::Bool(true),
        ]),
        Value::list(vec![]),
        Value::Unit,
    ])
    .to_bytes();

    // 2. Contract list length violation (4 elements > maximum 3).
    let bad_list_len = Value::list(vec![
        Value::record(vec![
            Value::Number(1.0),
            Value::str("open"),
            Value::Option(None),
            Value::Bool(true),
        ]),
        Value::list(vec![
            Value::Number(1.0),
            Value::Number(2.0),
            Value::Number(3.0),
            Value::Number(4.0),
        ]),
        Value::Unit,
    ])
    .to_bytes();

    // 3. Wrong record slot count (3 instead of 4).
    let bad_record_len = Value::list(vec![
        Value::record(vec![
            Value::Number(1.0),
            Value::str("open"),
            Value::Option(None),
        ]),
        Value::list(vec![]),
        Value::Unit,
    ])
    .to_bytes();

    // 4. Wrong argument count (2 instead of 3).
    let bad_arity = Value::list(vec![Value::Number(1.0), Value::Number(2.0)]).to_bytes();

    // 5. Non-list root (tag 0 Number).
    let non_list = Value::Number(1.0).to_bytes();

    // 6. Trailing garbage byte after valid args.
    let mut trailing = valid_process_args().to_bytes();
    trailing.push(0xAA);

    // 7. Truncated valid args.
    let mut truncated = valid_process_args().to_bytes();
    truncated.pop();

    // 8. Non-finite f64 (NaN) encoded raw in argument 1's id field.
    let mut nan_bytes = Vec::new();
    nan_bytes.push(6); // outer List
    nan_bytes.extend_from_slice(&3u32.to_le_bytes());
    nan_bytes.push(7); // Record
    nan_bytes.extend_from_slice(&4u32.to_le_bytes());
    nan_bytes.push(0); // Number = NaN
    nan_bytes.extend_from_slice(&f64::NAN.to_le_bytes());
    nan_bytes.push(2); // "open"
    nan_bytes.extend_from_slice(&4u32.to_le_bytes());
    nan_bytes.extend_from_slice(b"open");
    nan_bytes.push(4); // Option::None
    nan_bytes.push(1); // Bool true
    nan_bytes.push(1);
    nan_bytes.push(6); // empty List
    nan_bytes.extend_from_slice(&0u32.to_le_bytes());
    nan_bytes.push(3); // Unit

    // 9. Invalid UTF-8 bytes in string field.
    let mut bad_utf8 = Vec::new();
    bad_utf8.push(6);
    bad_utf8.extend_from_slice(&3u32.to_le_bytes());
    bad_utf8.push(7);
    bad_utf8.extend_from_slice(&4u32.to_le_bytes());
    bad_utf8.push(0);
    bad_utf8.extend_from_slice(&1.0f64.to_le_bytes());
    bad_utf8.push(2);
    bad_utf8.extend_from_slice(&2u32.to_le_bytes());
    bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
    bad_utf8.push(4);
    bad_utf8.push(1);
    bad_utf8.push(1);
    bad_utf8.push(6);
    bad_utf8.extend_from_slice(&0u32.to_le_bytes());
    bad_utf8.push(3);

    // 10. Unknown tag byte (9) at argument 3.
    let mut bad_tag = valid_process_args().to_bytes();
    *bad_tag.last_mut().unwrap() = 9;

    // 11. Wrong element type inside bounded list (string instead of number).
    let bad_list_elem = Value::list(vec![
        Value::record(vec![
            Value::Number(1.0),
            Value::str("open"),
            Value::Option(None),
            Value::Bool(true),
        ]),
        Value::list(vec![Value::str("oops")]),
        Value::Unit,
    ])
    .to_bytes();

    let cases: [(&str, Vec<u8>); 11] = [
        ("enum mismatch", bad_enum),
        ("list length violation", bad_list_len),
        ("record field count", bad_record_len),
        ("arity", bad_arity),
        ("non-list root", non_list),
        ("trailing bytes", trailing),
        ("truncated", truncated),
        ("non-finite NaN", nan_bytes),
        ("invalid UTF-8", bad_utf8),
        ("unknown tag", bad_tag),
        ("list element type", bad_list_elem),
    ];

    for (label, payload) in &cases {
        assert!(
            !reference_accepts(&fx.plan, &fx.params, payload),
            "oracle must reject {label}"
        );
        let err = carrier
            .invoke_bytes("process", payload)
            .expect_err(&format!("direct carrier must reject {label}"));
        assert!(
            matches!(err, RuntimeFault::BadArguments { .. }),
            "{label}: expected BadArguments, got {err:?}"
        );
    }
    // Every refusal happened BEFORE spinning up a VM!
    assert_eq!(
        carrier.engine().live_vm_count(),
        0,
        "invalid arguments must be refused before VM instantiation"
    );
    assert_eq!(carrier.retire_replacements(), 0);
}

#[test]
fn direct_carrier_bytes_refuses_depth_over_64() {
    let mut b = PlanBuilder::new(0, 0);
    let mut ty = b.primitive(TypeKind::Number);
    for _ in 0..64 {
        ty = b.option(ty);
    }
    let ret = b.primitive(TypeKind::Number);
    b.source("deep", &[ty], ret);
    let plan = b.finish().expect("valid deep plan");
    let ibc = compile_module(
        "deep.ts",
        "export function deep(_x: unknown): number { return 1; }",
    )
    .unwrap()
    .bytes;
    let mut carrier = IbexAppCarrier::from_plan(plan, ibc, EngineConfig::default()).unwrap();

    // Outer list (depth 0) -> 64 nested Option::Some (depths 1..=64) -> Number (depth 65 > 64).
    let mut raw = Vec::new();
    raw.push(6);
    raw.extend_from_slice(&1u32.to_le_bytes());
    for _ in 0..64 {
        raw.push(5);
    }
    raw.push(0);
    raw.extend_from_slice(&1.0f64.to_le_bytes());

    assert!(Value::from_bytes(&raw).is_err());
    let err = carrier
        .invoke_bytes("deep", &raw)
        .expect_err("depth > 64 must be refused");
    assert!(matches!(err, RuntimeFault::BadArguments { .. }));
    assert_eq!(carrier.engine().live_vm_count(), 0);
}

/// W1 seeded check: proves that skipping enum-variant or list-length validation
/// (which `exact_js_value::Shape` alone does not enforce!) violates the carrier contract
/// and is caught by `IbexAppCarrier::invoke_bytes`.
#[test]
fn seeded_carrier_refuses_enum_and_list_bound_bypasses() {
    let fx = build_fixture();
    let mut carrier =
        IbexAppCarrier::from_plan(fx.plan.clone(), fx.ibc.clone(), EngineConfig::default())
            .expect("carrier opens");

    // Seed 1: string-literal enum bypass ("bogus" passes Shape::String, fails Plan enum).
    let bad_enum = Value::list(vec![
        Value::record(vec![
            Value::Number(1.0),
            Value::str("bogus"),
            Value::Option(None),
            Value::Bool(true),
        ]),
        Value::list(vec![]),
        Value::Unit,
    ])
    .to_bytes();
    // Seed 2: list-length maximum bypass (4 items passes Shape::List(Number), fails Plan maximum 3).
    let bad_max = Value::list(vec![
        Value::record(vec![
            Value::Number(1.0),
            Value::str("open"),
            Value::Option(None),
            Value::Bool(true),
        ]),
        Value::list(vec![
            Value::Number(1.0),
            Value::Number(2.0),
            Value::Number(3.0),
            Value::Number(4.0),
        ]),
        Value::Unit,
    ])
    .to_bytes();

    // Without Plan validation, raw `call_bytes_with_shape_refusal` would accept both!
    // `IbexAppCarrier::invoke_bytes` MUST refuse both with `BadArguments`.
    assert!(matches!(
        carrier.invoke_bytes("process", &bad_enum),
        Err(RuntimeFault::BadArguments { .. })
    ));
    assert!(matches!(
        carrier.invoke_bytes("process", &bad_max),
        Err(RuntimeFault::BadArguments { .. })
    ));
}

#[test]
fn carrier_and_signatures_share_reused_nested_record_dag_before_first_call() {
    use exact_js_ibex::signatures_from_plan;
    use exact_js_value::Shape;
    use std::collections::HashSet;

    // 20 nested record levels where each level references the previous level twice:
    // 2^20 = 1,048,576 unshared nodes vs 21 shared nodes, across two sources and parameters.
    const DEPTH: usize = 20;
    let mut b = PlanBuilder::new(0, 0);
    let mut ty = b.primitive(TypeKind::Number);
    for level in 0..DEPTH {
        let name = format!("Pair{level}");
        ty = b.record(&name, &[("left", ty), ("right", ty)]);
    }
    let opt_top = b.option(ty);
    b.source("first", &[opt_top, opt_top], opt_top);
    b.source("second", &[opt_top], opt_top);
    let plan = b.finish().expect("valid DAG plan");

    let ibc = compile_module(
        "dag_carrier.ts",
        r#"
        export function first(a: unknown, _b: unknown): unknown { return a; }
        export function second(a: unknown): unknown { return a; }
        "#,
    )
    .expect("compiles")
    .bytes;

    // 1. `signatures_from_plan` shares every plan type row across sources and parameters.
    let sigs = signatures_from_plan(&plan).expect("signatures build without exponential blowup");
    let first = &sigs["first"];
    let second = &sigs["second"];
    let mut unique_records = HashSet::new();
    let mut collect_records = |shape: &Shape| {
        fn walk(shape: &Shape, seen: &mut HashSet<usize>) {
            match shape {
                Shape::Record(fields) => {
                    if seen.insert(fields.as_ptr() as usize) {
                        for (_, child) in fields {
                            walk(child, seen);
                        }
                    }
                }
                Shape::Option(inner) | Shape::List(inner) => walk(inner, seen),
                Shape::Default(inner, _) => walk(inner, seen),
                _ => {}
            }
        }
        walk(shape, &mut unique_records);
    };
    for shape in &first.args {
        collect_records(shape);
    }
    collect_records(first.result.as_ref().unwrap());
    for shape in &second.args {
        collect_records(shape);
    }
    collect_records(second.result.as_ref().unwrap());
    assert_eq!(
        unique_records.len(),
        DEPTH,
        "all parameters and results across both sources share the {DEPTH} record shapes"
    );

    // 2. `IbexAppCarrier::from_plan` prepares signatures instantaneously before any call.
    let mut carrier = IbexAppCarrier::from_plan(plan, ibc, EngineConfig::default())
        .expect("carrier prepares DAG signatures without blowup");
    assert_eq!(carrier.engine().live_vm_count(), 0);

    // Calling with `None` exercises the prepared signature end-to-end.
    let args = Value::list(vec![Value::Option(None), Value::Option(None)]).to_bytes();
    let (reply_bytes, _) = carrier
        .invoke_bytes("first", &args)
        .expect("invocation succeeds");
    assert_eq!(
        Value::from_bytes(&reply_bytes).unwrap(),
        Value::Option(None)
    );
}

#[test]
fn field_defaults_use_own_properties_without_reading_the_prototype() {
    let mut builder = PlanBuilder::new(0, 0);
    let number = builder.primitive(TypeKind::Number);
    let text = builder.primitive(TypeKind::String);
    let names = ["__proto__", "constructor", "toString", "label"];
    let row = builder.record("Row", &names.map(|name| (name, text)));
    for (i, name) in names.iter().enumerate() {
        builder.field_default(exact_plan::FieldsId(i as u32), TypeKind::String, name);
    }
    builder.source("load", &[number], row);
    let source = r#"
        export function load(index: number) {
            if (index === 0) return {};
            if (index === 1) return Object.create({ get label() { throw Error("inherited") } });
            let reads = 0;
            const row = {
                ["__proto__"]: "own",
                get label() { return String(++reads); }
            };
            return index === 2 ? row : new Proxy(row, {});
        }
    "#;
    let module = compile_module("load.ts", source).unwrap();
    let mut carrier = IbexAppCarrier::from_plan(
        builder.finish().unwrap(),
        module.bytes,
        EngineConfig::default(),
    )
    .unwrap();
    for index in 0..4 {
        let args = Value::list(vec![Value::Number(index as f64)]).to_bytes();
        let reply = carrier.invoke_bytes("load", &args).unwrap().0;
        let expected = if index < 2 {
            names
        } else {
            ["own", "constructor", "toString", "1"]
        };
        assert_eq!(
            reply,
            Value::record(expected.map(Value::str).to_vec()).to_bytes(),
            "case {index}"
        );
    }
}
