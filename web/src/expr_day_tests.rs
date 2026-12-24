use super::{build, bytes, engine, pages, row_fixture, rows, unused};

const _: &str = include_str!("../ratchets/expr_days.toml");

pub(crate) const BUILD_ROUTE: &str = "routes nav:\n  home \"/\" render=build\n";
// At epoch zero this offset puts the clock just short of 1 AM.
pub(crate) const TIMESTAMP_BUTTON: &str = r#"component App:
  state stamp = 84600000
  action reset:
    stamp = 0
  view:
    column:
      text formatTime(stamp, 59.99999999999999, "short") testId="time"
      text formatDate(stamp, 59.99999999999999, "iso") testId="date"
      text formatDate(stamp, 60, "weekday") testId="weekday"
      text formatDate(formatDate(stamp, 60, "iso"), -720, "weekday-narrow") testId="narrow"
      button "Reset" press=reset testId="run"
"#;

#[test]
fn timestamp_bindings_match_the_runner_with_and_without_a_route() {
    use crate::expr::Helper;
    for route in ["", BUILD_ROUTE] {
        for (call, expected) in [
            (r#"formatTime(stamp, 60, "short")"#, [1, 0, 0]),
            (r#"formatDate(stamp, 60, "iso")"#, [0, 1, 0]),
        ] {
            let source = format!(
                r#"{route}component App:
  state stamp = 84600000
  action reset:
    stamp = 0
  view:
    button press=reset:
      text {call} testId="label"
"#
            );
            let html = build(&source).unwrap();
            let text = &engine(&source, &["label".into()])["label"];
            assert!(html.contains(&format!(">{text}<")), "{source}");
            assert!(!html.contains(Helper::Weekday.source()));
            let counts = [Helper::Time, Helper::Date, Helper::Day]
                .map(|helper| html.matches(helper.source()).count());
            assert_eq!(counts, expected, "{source}");
            let dead = unused(&html);
            assert!(dead.is_empty(), "unused helpers {dead:?} in {source}");
        }
    }
}

#[test]
fn read_only_timestamp_bindings_ship_no_script() {
    for route in ["", BUILD_ROUTE] {
        let source = format!(
            r#"{route}component App:
  state stamp = 84600000
  view:
    column:
      text formatTime(stamp, 60, "short")
      text formatDate(stamp, 60, "iso")
"#
        );
        let html = build(&source).unwrap();
        assert!(html.contains(">12:30 AM<") && html.contains(">1970-01-02<"));
        assert!(!html.contains("<script"));
    }
}

const CASES: [(&str, &str); 4] = [
    ("section", "r.n * 86400000, 0, 0"),
    // With r.m = 0 the wall time is just short of the first minute.
    ("list", "-r.m * 86400000, 0, 0.9999999999999999"),
    ("day", "r.m * 86400000, 0, -60"),
    ("day-time", "r.n, 0, 330"),
];

pub(super) fn source() -> String {
    let mut source = row_fixture();
    for (style, args) in CASES {
        source.push_str(&format!(
            "        text formatDay({args}, \"{style}\") testId=`{style}-${{r.id}}`\n"
        ));
    }
    source
}

pub(super) fn ids() -> Vec<String> {
    let mut ids = vec![];
    let rows = rows();
    for (style, _) in CASES {
        for row in rows.as_array().unwrap() {
            ids.push(format!("{style}-{}", row["id"].as_str().unwrap()));
        }
    }
    ids
}

#[test]
fn day_labels_match_the_runner() {
    let source = source();
    let ids = ids();
    let html = build(&source).unwrap();
    assert!(unused(&html).is_empty());
    let shown = pages(std::slice::from_ref(&html), &ids).remove(0);
    assert_eq!(shown, engine(&source, &ids));
    let failures = bytes("expr_days", &html);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

pub(crate) fn calendar() -> (String, Vec<String>) {
    let mut source = String::from(
        r#"fn show(n: number?) -> string = match n { case some(v) => v.toString(), case none => "none" }
component App:
  state day = "2024-02-29"
  action edit(s: string):
    day = s
  view:
    main:
      input value=day input=edit aria-label="Day" testId="run"
"#,
    );
    let mut ids = Vec::new();
    for date in [
        "2024-02-29",
        "2025-02-28",
        "2025-03-01",
        "2028-02-29",
        "2024-01-31",
        "2024-03-01",
        "2024-04-30",
        "1990-06-15",
        "2026-06-14",
        "2026-06-15",
        "0000-01-01",
        "9999-12-31",
        "2025-02-29",
        "2024-13-01",
        "2024-1-01",
        "",
        "2026-03-07",
    ] {
        for unit in ["days", "months", "years"] {
            let id = format!("case{}", ids.len());
            source.push_str(&format!(
                "      text show(calendarDiff(\"{date}\", day, \"{unit}\")) testId=\"{id}\"\n"
            ));
            ids.push(id);
        }
    }
    (source, ids)
}
