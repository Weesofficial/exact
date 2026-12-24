//! One static detent value per route in the ordinary plan (LLP 1212 D2).
use contract::{CompileSession, PortCompiled};
use exact_plan::Plan;
use std::path::{Path, PathBuf};

const SOURCE: &str = r#"routes nav:
  home "/"
  chooser "/projects/recently-opened/applications/settings" modal detents="370,large" android.detents="48%,large"
  info "/info" modal-on-compact:
    android.detents="50%,fit-content"
    detents="fit-content"
  ordinary "/ordinary" modal detents="large"
component App:
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          text e.name
"#;

fn entry() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/hello/app.contract")
        .canonicalize()
        .unwrap()
}

fn build(session: &mut CompileSession, path: &Path, target: Option<&str>) -> Plan {
    let advice = session
        .compile_path_for_build(path, Default::default(), target)
        .unwrap();
    advice.compiled.0.unwrap().0
}

fn check(plan: &Plan, chooser: &str, info: &str) {
    let decoded = Plan::decode(&plan.encode()).unwrap();
    let stops = |name: &str| {
        let row = decoded
            .routes
            .iter()
            .find(|row| decoded.str(row.name) == name)
            .unwrap();
        decoded.str(row.detents)
    };
    assert_eq!(stops("chooser"), chooser);
    assert_eq!(stops("info"), info);
    assert_eq!(stops("ordinary"), "large");
}

#[test]
fn selects_checked_literals_per_build_even_with_a_warm_session() {
    let path = entry();
    let mut session = CompileSession::new();
    session.set_contract_overlay(&path, SOURCE);
    let android = Some("android");
    for target in [android, Some("ios"), None, android] {
        let (chooser, info) = if target == android {
            ("48%,large", "50%,fit-content")
        } else {
            ("370,large", "fit-content")
        };
        let plan = build(&mut session, &path, target);
        check(&plan, chooser, info);
        let literal = SOURCE
            .replace(
                r#"detents="370,large" android.detents="48%,large""#,
                &format!(r#"detents="{chooser}""#),
            )
            .replace(
                "android.detents=\"50%,fit-content\"\n    detents=\"fit-content\"",
                &format!("detents=\"{info}\"\n"),
            );
        assert!(!literal.contains("android."));
        let mut baseline = CompileSession::new();
        baseline.set_contract_overlay(&path, literal);
        assert!(
            plan.encode() == build(&mut baseline, &path, target).encode(),
            "plan differs from a literal-only source for {target:?}"
        );
    }
    let formatted = contract_syntax::fmt::format(SOURCE).unwrap();
    assert_eq!(formatted.matches("\n    android.detents=\"").count(), 2);
    assert_eq!(contract_syntax::fmt::format(&formatted).unwrap(), formatted);
    session.set_contract_overlay(&path, formatted);
    let PortCompiled::Ordinary(plan, _) = session
        .compile_path_ported_for_target(&path, "android")
        .unwrap()
    else {
        panic!("expected an ordinary plan");
    };
    check(&plan, "48%,large", "50%,fit-content");
}

#[test]
fn both_plans_resolve_a_shared_undimmed_limit() {
    let path = entry();
    let mut session = CompileSession::new();
    session.set_contract_overlay(
        &path,
        SOURCE.replace(
            r#"android.detents="48%,large""#,
            r#"android.detents="large,48%" undimmed="large" scrollExpands=false"#,
        ),
    );
    for (target, index) in [("ios", 1), ("android", 0)] {
        let PortCompiled::Ordinary(plan, _) = session
            .check_target(&path, Some(target), &mut Default::default())
            .unwrap()
        else {
            panic!("expected an ordinary plan");
        };
        let plan = Plan::decode(&plan.encode()).unwrap();
        let options = &plan.route_sheet_options[0];
        let route = &plan.routes[options.route.0 as usize];
        assert_eq!(
            plan.sheet_stop(route, plan.str(options.undimmed)),
            Some(index)
        );
        assert_eq!(options.scroll_expands(), Some(false));
    }
}

#[test]
fn detent_percentages_match_the_reported_range() {
    let source = |shared: &str, android: &str| {
        SOURCE
            .replace("370,large", shared)
            .replace("48%,large", android)
    };
    let path = entry();
    let mut session = CompileSession::new();
    let (shared, android) = ("0.5%,100%", "0.25%,100%");
    session.set_contract_overlay(&path, source(shared, android));
    for (target, chooser, info) in [
        ("ios", shared, "fit-content"),
        ("android", android, "50%,fit-content"),
    ] {
        check(&build(&mut session, &path, Some(target)), chooser, info);
    }

    for invalid in ["0%", "100.01%"] {
        for (key, src) in [
            ("detents", source(invalid, "50%")),
            ("android.detents", source("50%", invalid)),
        ] {
            let error = contract::compile(&src).unwrap_err();
            assert_eq!(error.id, "route-detents");
            assert!(
                error.message.contains(&format!(r#"`{key}="{invalid}"`"#))
                    && error.message.contains("above 0% and at most 100%"),
                "{error}"
            );
        }
    }
}

#[test]
fn detents_belong_on_the_sheet_row() {
    for field in [
        "android.detents=42",
        r#"android.detents="large""#,
        r#"detents="medium""#,
    ] {
        let src = SOURCE.replace("routes nav:", &format!("routes nav {field}:"));
        assert_eq!(
            contract::compile(&src).unwrap_err().id,
            "route-detents",
            "{field}"
        );
    }
}

#[test]
fn refuses_invalid_fields_on_both_targets() {
    let path = entry();
    let mut session = CompileSession::new();
    let original = r#"modal detents="370,large" android.detents="48%,large""#;
    for (fields, expected) in [
        (r#"modal android.detents="large""#, "route-detents"),
        (
            r#"modal detents="300 large" android.detents="50% large" undimmed="300""#,
            "route-sheet-options",
        ),
        (
            r#"modal detents="300 large" android.detents="300 300" undimmed="300""#,
            "route-sheet-options",
        ),
        (r#"modal detents="1" android.detents=42"#, "route-detents"),
        (
            r#"modal detents="1" android.detents="101%""#,
            "route-detents",
        ),
        (r#"modal detents="0" android.detents="1""#, "route-detents"),
        (r#"detents="2" android.detents="1""#, "route-detents"),
        (
            r#"fullscreen detents="large" android.detents="medium""#,
            "route-detents",
        ),
        (r#"modal detents="2" android.width=1"#, "lower-route-field"),
        (
            "modal detents=\"2\"\n    android.width=1",
            "lower-route-field",
        ),
        (
            r#"modal detents="2" android.detents="25%" android.detents="50%""#,
            "syntax-duplicate-attr",
        ),
        (
            r#"modal detents="2" apple.detents="medium""#,
            "lower-route-field",
        ),
        (
            "modal detents=\"large\" android.detents=\"medium\":\n    android.detents=\"large\"",
            "syntax-duplicate-attr",
        ),
    ] {
        session.set_contract_overlay(&path, SOURCE.replace(original, fields));
        for target in ["ios", "android"] {
            let advice = session
                .compile_path_for_build(&path, Default::default(), Some(target))
                .unwrap();
            let Err(errors) = advice.compiled.0 else {
                panic!("accepted {fields} for {target}");
            };
            assert!(
                errors.iter().any(|e| e.id == expected),
                "{target} {fields} {errors:?}"
            );
        }
    }
}

#[test]
fn form_width_is_a_positive_literal_on_supported_hosts() {
    let path = entry();
    let source = SOURCE.replace(
        "modal-on-compact:",
        r#"modal-on-compact width=640.5 sizing="form":"#,
    );
    let (plan, map) = contract::compile_path_source_mapped(&path, &source).unwrap();
    assert!(plan.route_splits.is_empty());
    let mut session = CompileSession::new();
    session.set_contract_overlay(&path, source.as_str());
    for &host in contract::MODULE_TARGETS {
        let checked = session.check_target(&path, Some(host), &mut Default::default());
        let built = contract::check_plan_target(&plan, host, Some(&map), &path);
        let saved = contract::check_plan_target(&plan, host, None, &path);
        if matches!(host, "ios" | "macos" | "web") {
            checked.unwrap();
            built.unwrap();
            saved.unwrap();
        } else {
            let errors = built.unwrap_err();
            let error = &errors[0];
            assert_eq!(error.span.line, 4);
            assert_eq!(checked.err().unwrap()[0].span, error.span);
            assert_eq!(saved.unwrap_err()[0].message, error.message);
            assert!(error.message.contains(host) && error.message.contains("Omit `width`"));
        }
    }
    for bad in ["0", "-1", r#""640""#, "true", "desired"] {
        assert!(
            contract::compile(&source.replace("640.5", bad)).is_err(),
            "{bad}"
        );
    }
    for sizing in ["", r#"sizing="page""#] {
        assert!(contract::compile(&source.replace(r#"sizing="form""#, sizing)).is_err());
    }
}
