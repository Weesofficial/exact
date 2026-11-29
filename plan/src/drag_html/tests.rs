use super::*;

#[derive(serde::Deserialize)]
struct Cases {
    files: Vec<String>,
    pictures: Vec<String>,
    roles: Vec<String>,
    cases: Vec<Case>,
}

#[derive(serde::Deserialize)]
struct Case {
    name: String,
    markup: String,
    #[serde(default, rename = "noFiles")]
    no_files: bool,
    html: String,
    refused: Vec<String>,
}

fn cases() -> Cases {
    serde_json::from_str(include_str!("cases.json")).expect("cases.json reads")
}

fn canonical_of(cases: &Cases, markup: &str, no_files: bool) -> Canonical {
    let files: Vec<&str> = cases.files.iter().map(String::as_str).collect();
    let pictures: Vec<&str> = cases.pictures.iter().map(String::as_str).collect();
    let roles = |name: &str| cases.roles.iter().any(|r| r == name);
    canonical_html(markup, &files, &pictures, no_files, &roles)
}

#[test]
fn each_case_gives_its_canonical_form_and_refusals() {
    let cases = cases();
    let mut wrong = Vec::new();
    for case in &cases.cases {
        let got = canonical_of(&cases, &case.markup, case.no_files);
        if got.html != case.html || got.refused != case.refused {
            wrong.push(format!(
                "{}:\n  html    {:?}\n  wanted  {:?}\n  refused {:?}\n  wanted  {:?}",
                case.name, got.html, case.html, got.refused, case.refused
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_canonical_form_of_a_canonical_form_is_itself() {
    let cases = cases();
    for case in cases.cases.iter().filter(|c| !c.html.is_empty()) {
        let again = canonical_of(&cases, &case.html, case.no_files);
        assert_eq!(again.html, case.html, "{}", case.name);
        assert_eq!(again.refused, Vec::<String>::new(), "{}", case.name);
    }
}

#[test]
fn escape_html_writes_the_five_characters_html_reads_as_markup() {
    assert_eq!(
        escape_html(r#"Fuji & "Rainier" <3 it's"#),
        "Fuji &amp; &quot;Rainier&quot; &lt;3 it&#39;s"
    );
    assert_eq!(escape_html("富士山 \u{1F5FB}"), "富士山 \u{1F5FB}");
}

#[test]
fn css_value_keeps_what_stays_inside_one_declarations_value() {
    assert_eq!(css_value("red; font-size: 9000px"), "red font-size 9000px");
    assert_eq!(
        css_value("color(display-p3 1 0.5 0 / 50%), \"x\" <y> &z \\ 'q' *"),
        "color(display-p3 1 0.5 0 / 50%), x y z  q "
    );
    // Every character from U+00A0 up stays, as a family's name may need
    assert_eq!(
        css_value("Noto Sans 日本語\u{a0}"),
        "Noto Sans 日本語\u{a0}"
    );
    assert_eq!(css_value("tab\tnew\nline\u{7f}"), "tabnewline");
}

fn piece(parts: &[Part]) -> Result<(), String> {
    read_piece(parts, Around::default(), &mut |_, _| Ok(()))
}

#[test]
fn a_piece_lets_data_stand_only_in_text_or_a_quoted_attribute() {
    use Part::{Hole as H, Text as T};
    for parts in [
        vec![T("<p>"), H(Hole::Text), T(" "), H(Hole::Scalar), T("</p>")],
        vec![
            T("<img src=\""),
            H(Hole::Text),
            T("\" alt='"),
            H(Hole::Text),
            T("'>"),
        ],
        vec![
            T("<a href=\"https://example.com/"),
            H(Hole::Text),
            T("\">x</a>"),
        ],
        vec![
            T("<table><tr><td colspan=\""),
            H(Hole::Scalar),
            T("\">x</td></tr></table>"),
        ],
    ] {
        assert_eq!(piece(&parts), Ok(()), "{parts:?}");
    }
    for (parts, why) in [
        (
            vec![T("<img src="), H(Hole::Text), T(">")],
            "without quotes",
        ),
        (
            vec![T("<img "), H(Hole::Text), T(">")],
            "where an interpolation stands",
        ),
        (
            vec![T("<"), H(Hole::Text), T(">")],
            "ends a piece of markup with `<`",
        ),
        (
            vec![T("<img alt=\""), H(Hole::Markup(0)), T("\" src=\"a\">")],
            "puts markup in `alt`",
        ),
        (
            vec![T("<b>"), H(Hole::Text)],
            "opens a `b` it does not close",
        ),
        (
            vec![H(Hole::Text), T("</b>")],
            "closes a `b` it did not open",
        ),
        (
            vec![T("<ul>"), H(Hole::Text), T("</ul>")],
            "puts data in a `ul`, which holds no text",
        ),
        (
            vec![T("<p>"), H(Hole::Css), T("</p>")],
            "puts `cssValue(…)` in text",
        ),
        (
            vec![T("<a href=\""), H(Hole::Css), T("\">x</a>")],
            "puts `cssValue(…)` in `href`",
        ),
    ] {
        let result = piece(&parts);
        assert!(
            result.as_ref().is_err_and(|e| e.contains(why)),
            "{parts:?}: {result:?}"
        );
    }
}

#[test]
fn data_stands_in_style_only_in_a_declarations_value() {
    use Part::{Hole as H, Text as T};
    for parts in [
        vec![
            T("<p style=\"color: "),
            H(Hole::Css),
            T("; font-size: 12px\">x</p>"),
        ],
        vec![
            T("<p style=\"margin-left: "),
            H(Hole::Scalar),
            T("px\">x</p>"),
        ],
        vec![
            T("<p style=\"font-family: '"),
            H(Hole::Css),
            T("', serif\">x</p>"),
        ],
    ] {
        assert_eq!(piece(&parts), Ok(()), "{parts:?}");
    }
    for (parts, why) in [
        (
            vec![T("<p style=\"color: "), H(Hole::Text), T("\">x</p>")],
            "puts `escapeHtml(…)` in `style`",
        ),
        (
            vec![T("<p style=\""), H(Hole::Css), T(": red\">x</p>")],
            "before a declaration's `:`",
        ),
        (
            vec![T("<p style=\"color: red; "), H(Hole::Css), T("\">x</p>")],
            "before a declaration's `:`",
        ),
        // The literal declarations beside one with data are read when compiled
        (
            vec![
                T("<p style=\"color: "),
                H(Hole::Css),
                T("; display: none\">x</p>"),
            ],
            "`display` is a property a drag's formatted text does not carry",
        ),
        (
            vec![T("<p style=\"color: "), H(Hole::Css), T(" /* x */\">x</p>")],
            "a comment or a backslash",
        ),
    ] {
        let result = piece(&parts);
        assert!(
            result.as_ref().is_err_and(|e| e.contains(why)),
            "{parts:?}: {result:?}"
        );
    }
}

#[test]
fn a_literal_outside_its_grammar_is_refused_when_compiled() {
    use Part::Text as T;
    for (markup, why) in [
        (
            "<p style=\"font-size: 0\">x</p>",
            "`font-size: 0` is outside the property's values",
        ),
        (
            "<p style=\"width: 10px\">x</p>",
            "applies only to cells, tables and pictures",
        ),
        (
            "<ol start=\"x\"><li>a</li></ol>",
            "`start=\"x\"` is not an integer",
        ),
        ("<p dir=\"auto\">a</p>", "neither `ltr` nor `rtl`"),
        (
            "<table><tr><td colspan=\"0\">a</td></tr></table>",
            "`colspan=\"0\"`",
        ),
    ] {
        let result = piece(&[T(markup)]);
        assert!(
            result.as_ref().is_err_and(|e| e.contains(why)),
            "{markup}: {result:?}"
        );
    }
    // A link and a picture depend on the drag's data, so the commit reads them
    assert_eq!(piece(&[T("<a href=\"javascript:x\">a</a>")]), Ok(()));
}

#[test]
fn a_piece_of_markup_inside_another_is_read_with_the_elements_around_it() {
    use Part::{Hole as H, Text as T};
    let mut seen = Vec::new();
    let read = read_piece(
        &[
            T("<ul><li><a href=\"https://example.com\">"),
            H(Hole::Markup(7)),
            T("</a></li></ul>"),
        ],
        Around::default(),
        &mut |at, around| {
            seen.push((at, around));
            Ok(())
        },
    );
    assert_eq!(read, Ok(()));
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, 7);
    // So the inner piece's block and link are refused there, and its text is not
    let inner = |markup| read_piece(&[T(markup)], seen[0].1, &mut |_, _| Ok(()));
    assert!(inner("<p>x</p>").is_err_and(|e| e.contains("puts a `p` inside an `a`")));
    assert!(
        inner("<a href=\"https://example.com\">x</a>").is_err_and(|e| e.contains("inside an `a`"))
    );
    assert_eq!(inner("<b>x</b>"), Ok(()));
}

#[test]
fn a_hosts_roles_are_the_apps_colours_as_the_drag_begins() {
    let html = r#"<p style="font-family: &quot;Mark&quot;; color: -exact-label; text-shadow: 1px 2px 0px CanvasText;">a</p><p style="color: -exact-tint; font-weight: 700;">b</p>"#;
    let resolved = resolve_roles(html, &mut |role| match role {
        "-exact-label" => Some("#ffffffff".into()),
        "CanvasText" => Some("#0a141eff".into()),
        _ => None,
    });
    assert_eq!(
        resolved,
        r#"<p style="font-family: &quot;Mark&quot;; color: #ffffffff; text-shadow: 1px 2px 0px #0a141eff;">a</p><p style="font-weight: 700;">b</p>"#
    );
}
