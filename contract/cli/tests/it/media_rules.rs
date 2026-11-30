//! Authored CSS width media queries (`@media`, LLP 1048.003 D3, expo/exact#2256):
//! syntax, formatting, `Plan.media` lowering, cascade ordering, `viewport_reads`,
//! and compile-time refusals.

use exact_plan::Plan;

fn compile(source: &str) -> Result<Plan, String> {
    contract::compile(source).map_err(|e| format!("[{}] {}", e.id, e.message))
}

#[test]
fn parses_and_lowers_mq3_and_mq4_width_queries() {
    let source = r##"style Shell
  flex-direction="column"
  padding=16
  @media (min-width: 900px)
    flex-direction="row"
    padding=32

component App
  view
    box class=Shell testId="shell"
      @media (min-width: 600px) and (max-width: 1199px)
        padding=24
      @media (width >= 1200px)
        padding=48
      @media (600px <= width < 900px)
        gap=12
      @media (width: 0)
        opacity=0.5
      text "Hello"
"##;
    let plan = compile(source).expect("compile");
    assert_eq!(plan.media.len(), 5, "1 from class + 4 own @media blocks");
    let css: Vec<String> = plan.media.iter().map(|m| m.to_css()).collect();
    assert_eq!(
        css,
        vec![
            "(min-width:900px)",
            "(min-width:600px) and (max-width:1199px)",
            "(min-width:1200px)",
            "(min-width:600px) and (width < 900px)",
            "(width:0px)",
        ]
    );
    // Class @media precedes node's own @media in cascade order.
    let node = plan.media[0].node;
    assert!(plan.media.iter().all(|m| m.node == node));
    // Plan encode/decode round-trip preserves media table.
    let decoded = Plan::decode(&plan.encode()).expect("decode");
    assert_eq!(decoded.media.len(), 5);
    assert_eq!(decoded.media[0].to_css(), "(min-width:900px)");
    assert!(decoded.media_matches_differ(899.0, 900.0));
    assert!(!decoded.media_matches_differ(900.0, 1199.0));
    assert!(decoded.media_matches_differ(1199.0, 1200.0));
    // `viewport_reads` collects `@media` bounds for `host/render`.
    let reads = exact_runner::viewport_reads::Reads::of(&plan);
    assert!(reads.reads("width"));
    assert!(reads.media().is_some_and(|m| !m.is_empty()));
}

#[test]
fn formatter_round_trips_media_blocks() {
    let source = r##"style Layout
  flex-direction="column"
  @media (min-width: 900px)
    flex-direction="row"

component App
  view
    box class=Layout
      @media (600px <= width < 1200px)
        padding=24
      text "ok"
"##;
    let formatted = contract_syntax::fmt::format(source).expect("format");
    assert!(
        formatted.contains("@media (min-width: 900px)"),
        "{formatted}"
    );
    assert!(
        formatted.contains("@media (600px <= width < 1200px)"),
        "{formatted}"
    );
    let again = contract_syntax::fmt::format(&formatted).expect("reformat");
    assert_eq!(formatted, again, "formatter must be idempotent");
    compile(&formatted).expect("formatted output must compile");
}

#[test]
fn refuses_unsupported_features_units_contradictions_and_duplicates() {
    let cases = [
        (
            "non-width feature",
            r#"component App
  view
    box
      @media (prefers-color-scheme: dark)
        opacity=0.5
      text "a"
"#,
        ),
        (
            "min-height feature",
            r#"component App
  view
    box
      @media (min-height: 600px)
        opacity=0.5
      text "a"
"#,
        ),
        (
            "non-px unit",
            r#"component App
  view
    box
      @media (min-width: 50rem)
        opacity=0.5
      text "a"
"#,
        ),
        (
            "negative width",
            r#"component App
  view
    box
      @media (min-width: -10px)
        opacity=0.5
      text "a"
"#,
        ),
        (
            "contradictory bounds",
            r#"component App
  view
    box
      @media (min-width: 900px) and (max-width: 600px)
        opacity=0.5
      text "a"
"#,
        ),
        (
            "empty open interval",
            r#"component App
  view
    box
      @media (600px < width < 600px)
        opacity=0.5
      text "a"
"#,
        ),
        (
            "duplicate canonical query",
            r#"component App
  view
    box
      @media (min-width: 900px)
        opacity=0.5
      @media (width >= 900px)
        padding=16
      text "a"
"#,
        ),
        (
            "non-style attribute",
            r#"component App
  view
    box
      @media (min-width: 900px)
        testId="bad"
      text "a"
"#,
        ),
        (
            "computed value inside @media",
            r#"component App
  state big = true
  view
    box
      @media (min-width: 900px)
        padding=(big ? 32 : 16)
      text "a"
"#,
        ),
        (
            "@media inside :hover",
            r#"component App
  view
    button
      :hover
        @media (min-width: 900px)
          opacity=0.5
      text "a"
"#,
        ),
    ];
    for (name, src) in cases {
        let err = compile(src).expect_err(&format!("expected failure for {name}"));
        assert!(!err.is_empty(), "{name}: empty error");
    }
}

#[test]
fn refuses_computed_base_colliding_with_media_same_style_id() {
    let colliding = r#"component App
  state wide = true
  view
    box padding=(wide ? 24 : 12)
      @media (min-width: 900px)
        padding=32
      text "a"
"#;
    let err = compile(colliding).expect_err("colliding dynamic base and @media must fail");
    assert!(
        err.contains("lower-media-dynamic"),
        "expected lower-media-dynamic diagnostic, got: {err}"
    );

    // Computed base on a DIFFERENT style property is allowed.
    let disjoint = r#"component App
  state muted = false
  view
    box opacity=(muted ? 0.5 : 1) padding=12
      @media (min-width: 900px)
        padding=32
      text "a"
"#;
    let plan = compile(disjoint).expect("disjoint dynamic base and @media must compile");
    assert_eq!(plan.media.len(), 1);
}
