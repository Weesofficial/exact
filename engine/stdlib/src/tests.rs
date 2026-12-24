use crate::{number::*, text::*, time::*};

#[test]
fn round_breaks_a_tie_toward_positive_infinity_and_keeps_the_sign_of_zero() {
    for (x, expected) in [
        (0.5, 1.0),
        (1.5, 2.0),
        (2.5, 3.0),
        (-1.5, -1.0),
        (-2.5, -2.0),
        (0.49999999999999994, 0.0),
        (4503599627370497.0, 4503599627370497.0),
        (1e300, 1e300),
    ] {
        assert_eq!(js_round(x).to_bits(), f64::to_bits(expected), "{x}");
    }
    assert!(js_round(-0.5).is_sign_negative() && js_round(-0.5) == 0.0);
    assert!(js_round(-0.0).is_sign_negative());
    assert!(js_round(f64::NAN).is_nan());
    assert_eq!(js_round(f64::NEG_INFINITY), f64::NEG_INFINITY);
}

#[test]
fn max_and_min_order_the_zeros_and_answer_nan_for_nan() {
    assert!(js_max(0.0, -0.0).is_sign_positive() && js_max(-0.0, 0.0).is_sign_positive());
    assert!(js_min(0.0, -0.0).is_sign_negative() && js_min(-0.0, 0.0).is_sign_negative());
    assert!(js_max(f64::NAN, 1.0).is_nan() && js_min(1.0, f64::NAN).is_nan());
    assert_eq!((js_max(1.0, 2.0), js_min(1.0, 2.0)), (2.0, 1.0));
    assert_eq!(js_max(f64::NEG_INFINITY, -1e308), -1e308);
}

#[test]
fn a_numeral_is_read_strictly_and_rounded_once() {
    for (text, expected) in [
        (" 2.5e2 ", Some(250.0)),
        (".5", Some(0.5)),
        ("5.", Some(5.0)),
        ("-.5e-3", Some(-0.0005)),
        ("\u{feff}7\u{a0}", Some(7.0)),
        ("1e308", Some(1e308)),
        ("", None),
        (".", None),
        ("+", None),
        ("1e", None),
        ("0x10", None),
        ("1_000", None),
        ("Infinity", None),
        ("12abc", None),
        ("1e400", None),
        ("+1e-400", None),
        ("1.7976931348623159e308", None),
        ("\u{85}1", None),
    ] {
        assert_eq!(parse_number(text), expected, "{text:?}");
    }
    assert!(parse_number("-0").unwrap().is_sign_negative());
    let long = format!("0.{}1e655360", "0".repeat(65_535));
    assert_eq!(parse_number(&long), None);
    let sticky = format!("1.{}1", "0".repeat(900));
    assert_eq!(parse_number(&sticky), Some(1.0));
}

#[test]
fn an_index_counts_from_the_end_and_misses_outside_the_list() {
    for (len, index, expected) in [
        (3, 0.0, Some(0)),
        (3, 2.9, Some(2)),
        (3, 3.0, None),
        (3, -1.0, Some(2)),
        (3, -3.5, Some(0)),
        (3, -4.0, None),
        (3, f64::NAN, Some(0)),
        (0, f64::NAN, None),
        (3, f64::INFINITY, None),
        (3, f64::NEG_INFINITY, None),
        (3, -0.5, Some(0)),
    ] {
        assert_eq!(at_index(len, index), expected, "{len} {index}");
    }
}

#[test]
fn trim_strips_the_script_whitespace_and_no_other() {
    assert_eq!(trim("\u{feff}\t a\u{a0}b \u{2028}\u{3000}"), "a\u{a0}b");
    assert_eq!(trim("\u{85}a\u{85}"), "\u{85}a\u{85}");
    assert_eq!(trim("\u{180e}a"), "\u{180e}a");
    assert_eq!(trim(""), "");
    assert_eq!((length(""), length("aß"), length("😀")), (0, 2, 2));
    assert_eq!(length("aß水😀"), 5);
}

#[test]
fn case_mappings_are_full_and_bounded_before_they_allocate() {
    assert_eq!(lowercase_bounded("Ab1", 3).as_deref(), Some("ab1"));
    assert_eq!(uppercase_bounded("Ab1", 3).as_deref(), Some("AB1"));
    assert_eq!(lowercase_bounded("Ab1", 2), None);
    assert_eq!(uppercase_bounded("Ab1", 2), None);
    assert_eq!(uppercase_bounded("ß", 2).as_deref(), Some("SS"));
    assert_eq!(uppercase_bounded("ß", 1), None);
    assert_eq!(lowercase_bounded("ΟΣ", 4).as_deref(), Some("ος"));
    assert_eq!(lowercase_bounded("İ", 3).as_deref(), Some("i\u{307}"));
    assert_eq!(lowercase_bounded("İ", 2), None);
    assert_eq!(uppercase_bounded("ﬁ", 2).as_deref(), Some("FI"));
    assert_eq!(lowercase_bounded("", 0).as_deref(), Some(""));
}

#[test]
fn a_calendar_count_completes_when_the_later_day_reaches_the_earlier() {
    use CalendarUnit::*;
    for (from, to, unit, expected) in [
        ("2026-03-07", "2026-03-09", Days, Some(2)),
        ("2026-03-09", "2026-03-07", Days, Some(-2)),
        ("2028-02-28", "2028-03-01", Days, Some(2)),
        ("2026-03-07", "2026-03-07", Days, Some(0)),
        ("0000-01-01", "9999-12-31", Days, Some(3_652_424)),
        ("2026-02-30", "2026-03-09", Days, None),
        ("2024-02-29", "2025-02-28", Years, Some(0)),
        ("2024-02-29", "2025-03-01", Years, Some(1)),
        ("2024-01-31", "2024-03-01", Months, Some(1)),
        ("2026-06-14", "1990-06-15", Years, Some(-35)),
        ("0000-01-01", "9999-12-31", Months, Some(119_999)),
        ("2023-02-29", "2024-01-01", Years, None),
        ("2024-1-01", "2024-01-01", Months, None),
        (" 2024-01-01", "2024-01-01", Months, None),
        ("2024-13-01", "2024-01-01", Months, None),
    ] {
        assert_eq!(calendar_diff(from, to, unit), expected, "{from} {to}");
    }
    assert_eq!(iso_date("2024-02-29"), Some((2024, 2, 29)));
    assert_eq!(iso_date("2100-02-29"), None);
    assert_eq!(iso_date("2000-02-29"), Some((2000, 2, 29)));
    for input in ["2024-04-31", "20é-06-10", "2024-0/-10", "2024-01-1:"] {
        assert_eq!(iso_date(input), None, "{input}");
    }
}

#[test]
fn a_time_is_printed_at_its_offset_and_empty_out_of_range() {
    for (epoch, offset, two_digit, expected) in [
        (0.0, 0.0, false, "12:00 AM"),
        (0.0, 60.0, true, "01:00 AM"),
        (-0.5, 0.0, false, "12:00 AM"),
        (-1.0, 0.0, false, "11:59 PM"),
        (43_200_000.0, 0.0, false, "12:00 PM"),
        (86_399_999.0, -1080.0, true, "05:59 AM"),
        (0.0, 1081.0, false, ""),
        (f64::NAN, 0.0, false, ""),
        (253_402_300_800_000.0, 0.0, false, ""),
        (-62_135_596_800_000.0, -1.0, true, ""),
    ] {
        assert_eq!(
            format_time(epoch, offset, two_digit),
            expected,
            "{epoch} {offset}"
        );
    }
    assert_eq!(wall_ms(1.5, 1.0), Some(60_001.0));
}

#[test]
fn a_range_counts_whole_numbers_from_zero_and_names_a_count_that_is_not_finite() {
    assert_eq!(range_count(0.0), Ok(0));
    assert_eq!(range_count(-0.0), Ok(0));
    assert_eq!(range_count(65_537.0), Ok(65_537));
    assert_eq!(range_count(1e300), Ok(usize::MAX));
    assert_eq!(range_count(2.5), Err(false));
    assert_eq!(range_count(-1.0), Err(false));
    assert_eq!(range_count(f64::NAN), Err(true));
    assert_eq!(range_count(f64::INFINITY), Err(true));
}
