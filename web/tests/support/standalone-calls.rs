use super::*;
use crate::lowering::tests::{MATH_BUTTON, TEXT_CALLS, TEXT_CALL_LABELS};
use exact_plan::strings::MAX_STRING;

#[test]
#[ignore = "Chrome compares floor, ceil, round, max and min labels with the runner across a press."]
fn standalone_action_updates_number_math_labels() {
    compare_in_browser(press(
        "number_math",
        MATH_BUTTON,
        &["price", "rounded", "bounds"],
    ));
}

#[test]
#[ignore = "Chrome compares toFixed, case, replaceAll and encodeURIComponent labels with the runner across a press."]
fn standalone_action_updates_text_call_labels() {
    compare_routes(TEXT_CALLS, &TEXT_CALL_LABELS);
}

#[test]
#[ignore = "Chrome compares the 64 MiB limit in an action and in a derive."]
fn standalone_action_checks_the_length_of_text_calls() {
    let scratch = tempfile::tempdir().unwrap();
    let action = r#"component App:
  state n = 0
  action run(v: string):
    n = v.replaceAll("a", "aa").length
  view:
    main:
      input input=run aria-label="Run" testId="run"
      text n.toString() testId="out"
"#;
    let derive = r#"component App:
  state word = ""
  derive loud = word.toUpperCase()
  action run(v: string):
    word = v
  view:
    main:
      input value=word input=run aria-label="Run" testId="run"
      text loud testId="out"
"#;
    // "aa" takes two bytes and the uppercase of "ŉ" three.
    let records = [
        ("fits", action, "a", MAX_STRING / 2, None),
        (
            "over",
            action,
            "a",
            MAX_STRING / 2 + 1,
            Some("StringTooLong"),
        ),
        (
            "derived",
            derive,
            "ŉ",
            MAX_STRING / 3 + 1,
            Some("StringTooLong"),
        ),
    ]
    .map(|(name, source, unit, length, refusal)| {
        let mut record = read_case(
            scratch.path(),
            Case {
                name,
                source,
                control: "run",
                event: Some(Event::Input(unit.repeat(length).into())),
                plan: None,
                browser_event: json!({"kind":"longEdit","length":length,"unit":unit}),
                reads: &["out"],
            },
        );
        assert_eq!(record["turnRefusal"]["reason"].as_str(), refusal, "{name}");
        // The development page keeps the larger script, which does not measure this derive.
        record["publications"].as_array_mut().unwrap().truncate(1);
        record
    });
    compare_records(scratch.path(), &records);
}

#[test]
#[ignore = "Chrome compares all three calendar units with the runner across the spring clock change."]
fn standalone_action_calendar_diff() {
    let scratch = tempfile::tempdir().unwrap();
    let (source, ids) = crate::expr_tests::days::calendar();
    let reads = ids.iter().map(String::as_str).collect::<Vec<_>>();
    let to = "2026-03-09";
    let case = Case {
        event: Some(Event::Input(to.into())),
        browser_event: json!({"kind":"edit", "value":to}),
        ..press("calendar", &source, &reads)
    };
    let record = read_case(scratch.path(), case);
    let mut input = json!({"zone":"America/New_York","records":[record]});
    drive_browser(scratch.path(), &input);

    // Local midnights straddle a 23-hour Sunday. The same edit must expose the lost hour.
    let html = &mut input["records"][0]["publications"][0]["html"];
    *html = json!(crate::events::replace_once(
        html.as_str().unwrap(),
        "(y-x)/86400000",
        "(new Date(b+'T00:00')-new Date(a+'T00:00'))/86400000"
    )
    .unwrap());
    let seeded = browser_command(scratch.path(), &input).output().unwrap();
    assert!(!seeded.status.success());
    let errors = String::from_utf8(seeded.stderr).unwrap();
    assert!(
        errors.lines().any(
            |line| line.starts_with("Unexpected: calendar release turn ")
                && line.ends_with(r#","2","1.9583333333333333"]"#)
        ),
        "{errors}"
    );
}
