use crate::expr::Helper;

impl Helper {
    pub(crate) fn example(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Helper::Equal => ("equal", r#"( [count] == [1] ? "one" : "many" )"#),
            Helper::Slice => ("$slice", "slug.slice(0, 1)"),
            Helper::Number => ("$num", "parseNumber(slug)"),
            Helper::Parsed => ("$parsed", "parseNumber(Row(text=slug).text)"),
            Helper::Fixed => ("$fixed", "count.toFixed(2)"),
            Helper::Decimal => ("$decimal", r#"formatNumber(count, "decimal")"#),
            Helper::Styled => ("$styled", r#"formatNumber(count, "percent")"#),
            Helper::Range => ("$range", "range(count).length"),
            Helper::CalendarDiff => (
                "$calendarDiff",
                r#"calendarDiff(slug, "2026-01-01", "days")"#,
            ),
            Helper::Weekday => ("$weekday", r#"formatDate(slug, 0, "weekday-narrow")"#),
            Helper::Date => ("$date", r#"formatDate(count, 0, "iso")"#),
            Helper::Day => ("$day", r#"formatDay(count, 0, 0, "section")"#),
            Helper::Time => ("$time", r#"formatTime(count, 60, "short")"#),
            Helper::EscapeHtml => ("$escapeHtml", "escapeHtml(slug)"),
            Helper::Sort => ("$sort", "sortBy([count, 1], x => x).length"),
            Helper::Data => ("$dataValue", "slug"),
            Helper::SelectIds
            | Helper::StringExtent
            | Helper::CheckedConcat
            | Helper::CheckedText
            | Helper::CheckedJoin
            | Helper::CheckedList
            | Helper::RangeLimit
            | Helper::InvalidLength
            | Helper::Finite
            | Helper::FiniteParts => return None,
        })
    }
}

fn calls_and_declarations(script: &str, fixture: &str) -> Vec<String> {
    let mut missing = Vec::new();
    for name in Helper::ALL
        .iter()
        .copied()
        .filter_map(Helper::example)
        .map(|(name, _)| name)
        .chain(["urlEncode", "$dataObject"])
    {
        if !script.contains(&format!("{name}(")) {
            missing.push(format!("{fixture}: expected a call to {name}"));
        }
        if !script.contains(&format!("const {name}="))
            && !script.contains(&format!("function {name}("))
        {
            missing.push(format!("{fixture}: no definition for {name}"));
        }
    }
    missing
}

#[test]
fn generated_dataset_expressions_carry_their_helpers() {
    let cases = Helper::ALL
        .iter()
        .copied()
        .filter_map(Helper::example)
        .map(|(_, expression)| expression)
        .collect::<Vec<_>>();
    let fields = cases
        .iter()
        .enumerate()
        .map(|(index, expression)| format!("data-word{index}={expression}"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut words = (0..cases.len())
        .map(|i| format!("word{i}"))
        .collect::<Vec<_>>();
    words.push("segment".into());
    let source = format!(
        r#"routes nav:
  tab home "/" render=build

type Row = {{
  text: string,
}}

component App:
  state count = 1
  state slug = "old"
  action change:
    count = 2
    slug = "with space"
  view:
    main:
      button press=change:
        text "Change"
      section {fields} data-segment=encodeRouteSegment(slug)
"#
    );
    let mut failures = Vec::new();
    for development in [false, true] {
        let label = format!("development={development}");
        let (_dir, mut request) = crate::regressions_tests::fixture(&source);
        request.development = development;
        let manifest = serde_json::json!({
            "name": "Expression helpers",
            "app": {"id": "dev.exact.fixture.data-helpers", "name": "Expression helpers"},
            "data": words,
        });
        std::fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
        let result = crate::build_unmeasured(&request);
        assert_eq!(result.exit_code, 0, "{label}: {:?}", result.findings);
        let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
        let scripts = html
            .split("<script")
            .skip(1)
            .filter_map(|part| {
                let (attributes, rest) = part.split_once('>')?;
                (!attributes.contains("application/json"))
                    .then(|| rest.split_once("</script>").unwrap().0)
            })
            .filter(|script| script.contains("$dataValue("))
            .collect::<Vec<_>>();
        assert_eq!(
            scripts.len(),
            1,
            "{label}: one script evaluates the generated dataset"
        );
        let script = scripts[0];
        failures.extend(calls_and_declarations(script, &label));
        let binding = "const urlEncode=";
        assert_eq!(
            script.matches(binding).count(),
            1,
            "{label}: seed reaches the encoder"
        );
        let seeded = script.replacen(binding, "const unusedEncode=", 1);
        assert!(calls_and_declarations(&seeded, &label)
            .iter()
            .any(|why| why.ends_with("no definition for urlEncode")));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn an_attribute_can_select_a_scalar_from_a_filtered_record_list() {
    let source = r#"type Choice = {
  id: number,
  label: string,
}
component App:
  state target = 1
  action change:
    target = target + 1
  view:
    column:
      button "Next" press=change
      text "Color" data-choice=([Choice(id=1,label="red"), Choice(id=2,label="blue")].filter(c => c.id == target).map(c => c.label).join(""))
"#;
    let (_dir, request) = crate::regressions_tests::fixture(source);
    let manifest = serde_json::json!({
        "name":"Choices", "app":{"id":"dev.test.choices","name":"Choices"},"data":["choice"]
    });
    std::fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
    let result = crate::build_unmeasured(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(request.out.join("index.html")).unwrap();
    assert!(html.contains("data-choice=\"red\""));
}

#[test]
fn live_native_props_match_the_engine_for_nested_options_and_lists() {
    use exact_plan::{asm::Asm, builder::PlanBuilder, TypeKind, Value};

    let schema = r#"{"l":{"r":[["label",{"o":0}],["points",{"l":{"o":0}}]]}}"#;
    let mut b = PlanBuilder::new(0, 1);
    let text = b.primitive(TypeKind::String);
    let number = b.primitive(TypeKind::Number);
    let label = b.option(text);
    let point = b.option(number);
    let points = b.list(point);
    let row = b.record("Row", &[("label", label), ("points", points)]);
    let rows = b.list(row);
    let empty = b.constant(&Value::list(vec![]));
    let slot = b.slot("rows", rows, empty);
    let mut body = Asm::new();
    body.str(b.str("enabled"))
        .bool(true)
        .str(b.str("items"))
        .str(b.str(schema))
        .list(2)
        .load_slot(slot)
        .native_props(2);
    let code = b.code(body);
    b.derive("props", text, code);
    let plan = b.finish().unwrap();
    let js = super::collect_native_props(&crate::plan::Plan::new(&plan), code, &Default::default())
        .unwrap();

    let values = Value::list(vec![
        Value::record(vec![
            Value::NONE,
            Value::list(vec![
                Value::some(Value::Number(2.5)),
                Value::NONE,
                Value::some(Value::Number(f64::INFINITY)),
            ]),
        ]),
        Value::record(vec![Value::some(Value::str("B")), Value::list(vec![])]),
    ]);
    let key = Value::list(vec![Value::str("items"), Value::str(schema)]);
    let pairs = [Value::str("enabled"), Value::Bool(true), key, values];
    let expected = exact_core_eval::native_props::serialize(&pairs).unwrap();
    let script = format!(
        r#"const s0 = [[null,[2.5,null,Infinity]],["B",[]]]; console.log(JSON.stringify({js}))"#
    );
    let result = std::process::Command::new("bun")
        .args(["-e", &script])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(String::from_utf8(result.stdout).unwrap().trim(), expected);
}
