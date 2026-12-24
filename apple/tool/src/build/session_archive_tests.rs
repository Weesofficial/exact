use super::SessionArchive;

#[test]
fn shortcuts_add_a_row_and_hints_select_the_publisher_on_every_catalogue() {
    for (prop, feature) in [
        (r#"aria-keyshortcuts="Meta+Shift+S""#, "shortcuts"),
        (r#"aria-description="Sends a copy""#, "advisory"),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    button \"Share\" {prop}\n"
        ))
        .unwrap();
        let archive = SessionArchive::for_plan(&plan, false, None).unwrap();
        for (catalogue, standalone) in [
            ("rust", true),
            ("rust-typography", true),
            ("rust-native", false),
            ("rust-admission", false),
        ] {
            let (_, _, args) = archive.recipe("out", "aarch64-apple-ios", catalogue, "session");
            let enabled = standalone || feature == "advisory";
            let flag = format!("exact_{feature}");
            let suffix = format!("-{feature}");
            assert_eq!(args.iter().any(|arg| arg.contains(&flag)), enabled);
            assert_eq!(args.iter().any(|arg| arg.ends_with(&suffix)), enabled);
        }
    }
}

#[test]
fn only_a_press_with_an_event_selects_the_click_count_reader() {
    for (signature, value, selected) in [("", "1", false), ("(e: MouseEvent)", "e.detail", true)] {
        let plan = contract::compile(&format!(
            "component App:\n  state n = 0\n  action pick{signature}:\n    n = {value}\n  view:\n    button \"Pick\" press=pick\n"
        )).unwrap();
        let archive = SessionArchive::for_plan(&plan, false, None).unwrap_or_default();
        assert_eq!(archive.press_detail, selected);
    }
}

#[test]
fn a_select_alone_needs_intrinsic_sizing_without_a_javascript_carrier() {
    let text = contract::compile("component App:\n  view:\n    text \"Dark\"\n").unwrap();
    assert!(SessionArchive::for_plan(&text, false, None).is_none());
    let menu = contract::compile(
        "component App:\n  view:\n    select value=\"dark\" aria-label=\"Theme\":\n      option \"Dark\" value=\"dark\"\n",
    ).unwrap();
    for carrier in [false, true] {
        let archive = SessionArchive::for_plan(&menu, carrier, None).unwrap();
        assert!(archive.select_control);
        assert_eq!(archive.ibex_carrier, carrier);
        assert!(!archive.gestures);
    }
}

#[test]
fn standalone_archives_admit_changing_options_only_when_the_menu_links_them() {
    for (options, live) in [
        ("option \"Dark\"", false),
        ("for id in [\"dark\"] key=id:\n        option id", true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    select aria-label=\"Theme\":\n      {options}\n"
        ))
        .unwrap();
        let archive = SessionArchive::for_plan(&plan, false, None).unwrap();
        let (_, _, args) = archive.recipe("out", "aarch64-apple-ios", "rust-native", "session");
        assert_eq!(args.iter().any(|a| a.contains("exact_live_options")), live);
    }
}

#[test]
fn a_switch_alone_selects_native_measurement() {
    let plan = contract::compile(
        "component App:\n  view:\n    input type=\"checkbox\" switch aria-label=\"On\"\n",
    )
    .unwrap();
    let archive = SessionArchive::for_plan(&plan, false, None).unwrap();
    let (_, _, args) = archive.recipe(
        "target/skelios",
        "aarch64-apple-ios",
        "rust-native",
        "inputs",
    );
    assert!(args.iter().any(|arg| arg.contains("exact_switch_control")));
}

#[test]
fn selected_archive_keeps_other_session_features_and_isolates_the_cache() {
    for simulator in [false, true] {
        for args in crate::build::archive_recipes(simulator) {
            assert!(!args.iter().any(|arg| arg.contains("exact_key_routes")));
            assert!(!args.iter().any(|arg| arg.contains("exact_advisory")));
            assert!(!args.iter().any(|arg| arg.contains("exact_select_control")));
            assert!(!args.iter().any(|arg| arg.contains("exact_switch_control")));
            assert!(!args.iter().any(|arg| arg.contains("exact_wall_clock")));
        }
    }
    let mut directories = std::collections::BTreeSet::new();
    for mask in 1..16384 {
        let selected = SessionArchive {
            functions: mask & 4096 != 0,
            field_defaults: mask & 2048 != 0,
            live_reads: mask & 8192 != 0,
            app_http: mask & 1024 != 0,
            bundle_version: mask & 128 != 0,
            development: mask & 256 != 0,
            markdown_runs: mask & 512 != 0,
            gestures: mask & 1 != 0,
            ibex_carrier: mask & 2 != 0,
            select_control: mask & 4 != 0,
            live_options: false,
            switch_control: mask & 32 != 0,
            grouped_rows: mask & 64 != 0,
            key_routes: mask & 16 != 0,
            shortcuts: false,
            button_hints: false,
            press_detail: mask & 2048 != 0,
            localized: mask & 8192 != 0,
            wall_clock: mask & 8 != 0,
        };
        let (_, _, args) = selected.recipe(
            "row/session",
            "aarch64-apple-ios-sim",
            "rust-vectors-admission-images",
            "session",
        );
        let value = |key| args.windows(2).find(|p| p[0] == key).map(|p| p[1].as_str());
        let directory = std::path::Path::new(value("--target-dir").unwrap());
        assert_eq!(
            directory.parent().unwrap(),
            std::path::Path::new("row/session")
        );
        assert!(directories.insert(directory.to_owned()));
        let features = value("--features").unwrap_or("");
        assert_eq!(
            value("--features").is_some(),
            selected.gestures || selected.ibex_carrier
        );
        assert_eq!(features.contains("gestures"), selected.gestures);
        assert_eq!(features.contains("ibex-carrier"), selected.ibex_carrier);
        let flags = args
            .iter()
            .find(|arg| arg.starts_with("build.rustflags="))
            .unwrap();
        assert_eq!(flags.contains("exact_app_http"), selected.app_http);
        assert!(flags.contains("exact_literal_timers"), "{flags}");
        assert_eq!(flags.contains("exact_no_functions"), !selected.functions);
        assert_eq!(
            flags.contains("exact_no_field_defaults"),
            !selected.field_defaults
        );
        assert_eq!(flags.contains("exact_no_live_reads"), !selected.live_reads);
        for flag in [
            "exact_vectors",
            "exact_typography",
            "exact_native",
            "exact_scene_admission",
            "exact_vector_images",
        ] {
            assert!(flags.contains(flag), "{flags}");
        }
        assert_eq!(
            flags.contains("exact_ios_development"),
            selected.development
        );
        assert_eq!(
            flags.contains("exact_switch_control"),
            selected.switch_control
        );
        assert_eq!(flags.contains("exact_grouped_rows"), selected.grouped_rows);
        assert_eq!(
            flags.contains("exact_apple_markdown"),
            selected.markdown_runs
        );
        assert_eq!(flags.contains("exact_key_routes"), selected.key_routes);
        assert_eq!(flags.contains("exact_press_detail"), selected.press_detail);
        assert_eq!(flags.contains("exact_localized"), selected.localized);
        assert_eq!(flags.contains("exact_wall_clock"), selected.wall_clock);
        assert_eq!(
            flags.contains("exact_bundle_version"),
            selected.bundle_version
        );
        assert_eq!(
            flags.contains("exact_select_control"),
            selected.select_control
        );
    }
}

#[test]
fn ibex_features_reach_the_session_through_each_package() {
    let (pkg, lib, args) = SessionArchive {
        ibex_carrier: true,
        ..Default::default()
    }
    .recipe(
        "target/skelios",
        "aarch64-apple-ios-sim",
        "rust-native",
        "session",
    );
    assert_eq!(pkg, "exact-apple-session");
    assert_eq!(lib, "exact_apple_session");
    assert!(args
        .windows(2)
        .any(|w| w[0] == "--features" && w[1] == "ibex-carrier"));
    assert!(args
        .windows(2)
        .any(|w| w[0] == "--target-dir" && w[1] == "target/skelios/rust-native-ibex"));

    let (pkg_in, lib_in, args_both) = SessionArchive {
        gestures: true,
        ibex_carrier: true,
        ..Default::default()
    }
    .recipe(
        "target/skelios",
        "aarch64-apple-ios-sim",
        "rust-native",
        "inputs",
    );
    assert_eq!(pkg_in, "exact-apple-inputs");
    assert_eq!(lib_in, "exact_apple_inputs");
    assert!(args_both.windows(2).any(|w| w[0] == "--features"
        && w[1] == "exact-apple-session/gestures,exact-apple-session/ibex-carrier"));
    assert!(args_both
        .windows(2)
        .any(|w| w[0] == "--target-dir" && w[1] == "target/skelios/rust-native-gestures-ibex"));

    // The image reports package forwards both features through the images package.
    let (pkg_ir, lib_ir, args_ir) = SessionArchive {
        gestures: true,
        ibex_carrier: true,
        ..Default::default()
    }
    .recipe(
        "target/skelios",
        "aarch64-apple-ios-sim",
        "rust-native",
        "image_reports",
    );
    assert_eq!(pkg_ir, "exact-apple-image-reports");
    assert_eq!(lib_ir, "exact_apple_image_reports");
    assert!(args_ir
        .windows(2)
        .any(|w| w[0] == "--features" && w[1] == "gestures,ibex-carrier"));
}

#[test]
fn resident_rust_flags_match_the_uikit_host() {
    use crate::build::prebuilt::{Recipe, ResidentKind};
    for kind in [
        ResidentKind::Core,
        ResidentKind::Calls,
        ResidentKind::Canvas,
        ResidentKind::CanvasCalls,
    ] {
        let recipe = Recipe::new(kind);
        for development in [false, true] {
            let flags = recipe.rust_flags(development, None);
            assert!(flags.contains("exact_apple_markdown"));
            assert!(flags.contains("exact_advisory"));
            assert_eq!(flags.contains("exact_ios_development"), development);
            assert_eq!(flags.contains("'exact_app_calls'"), kind.calls());
            assert_eq!(
                flags.contains("'exact_wall_clock'"),
                !kind.draws(),
                "{flags}"
            );
            assert_eq!(
                flags.contains("'exact_canvas_measure'"),
                development && kind.draws()
            );
            assert_eq!(flags.contains("'exact_switch_control'"), !kind.draws());
            assert_eq!(flags.contains("'exact_live_options'"), !kind.draws());
            assert_eq!(flags.contains("'exact_grouped_rows'"), !kind.draws());
            assert_eq!(
                flags.contains("'exact_select_control'"),
                !kind.draws(),
                "resident select sizing must match the host: {flags}"
            );
        }
    }
}

const DELIVERY: &str = r#"type Delivery = { production: bool }
component App:
  resource d = exactDelivery() as shape Delivery
  view:
    text (d.production ? "Release" : "Development")
"#;

#[test]
fn a_development_archive_covers_reads_in_the_embedded_plan_or_an_update() {
    let plan = contract::compile(DELIVERY).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let development_app = Some(dir.path());
    assert!(SessionArchive::for_plan(&plan, false, None).is_none());
    assert!(SessionArchive::for_plan(&plan, false, development_app)
        .is_some_and(|archive| archive.development));
    let staged = contract::compile(&DELIVERY.replace("production", "staged")).unwrap();
    assert!(SessionArchive::for_plan(&staged, false, development_app).is_none());
    std::fs::write(dir.path().join("delivery.json"), "{}").unwrap();
    assert!(SessionArchive::for_plan(&staged, false, development_app)
        .is_some_and(|archive| archive.development));
    assert!(SessionArchive::for_plan(&staged, false, None).is_none());
}

#[test]
fn ios_delivery_production_requires_a_boolean_and_an_installed_build() {
    use exact_core_plan::AdmissionHost;
    let plan = contract::compile(DELIVERY).unwrap();
    exact_core_link::admit_ios(&plan, false).unwrap();
    let product = exact_core_link::emit_uikit(&plan, false, false, false, false).unwrap();
    assert!(product.contains(".with_host_facts()"));
    for host in [
        AdmissionHost::AppKit,
        AdmissionHost::AndroidCanvas,
        AdmissionHost::Gtk,
    ] {
        let admission = exact_core_link::DYNAMIC
            .admit_on(host, &plan, |_, _| {})
            .unwrap();
        assert!(admission.missing.contains_key("resources.host-fact-fields"));
    }
    for field in ["production: string", "production: bool, unknown: bool"] {
        let source = format!(
            r#"type Delivery = {{ {field} }}
component App:
  resource d = exactDelivery() as shape Delivery
  view:
    text "Status"
"#
        );
        let invalid = contract::compile(&source).unwrap();
        let error = exact_core_link::admit_ios(&invalid, false).unwrap_err();
        assert!(error.contains("resources.host-fact-fields"), "{error}");
    }
}

#[test]
fn delivery_production_is_available_at_bake_and_projects_both_flavors() {
    use exact_core_plan::host_facts::{project, HostFacts};
    use exact_plan::Value;
    let plan = contract::compile(DELIVERY).unwrap();
    contract::check(&plan).unwrap();
    for production in [true, false] {
        let mut facts = HostFacts::default();
        facts.delivery.production = Some(production);
        facts.delivery.staged = !production;
        assert_eq!(
            project(&plan, &plan.resources[0], &facts),
            Some(Value::record(vec![Value::Bool(production)]))
        );
    }
}

#[test]
fn bundle_version_selects_the_reader_in_an_ordinary_development_or_release_app() {
    let plan = contract::compile(
        r#"type Delivery = { version: string, buildNumber: string }
component App:
  resource d = exactDelivery() as shape Delivery
  view:
    text d.version + " (" + d.buildNumber + ")"
"#,
    )
    .unwrap();
    exact_core_link::admit_ios(&plan, false).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for development in [Some(dir.path()), None] {
        let archive = SessionArchive::for_plan(&plan, false, development).expect("version reader");
        let (_, _, args) = archive.recipe(
            "target/skelios",
            "aarch64-apple-ios",
            "rust-native",
            "session",
        );
        assert!(args.iter().any(|arg| arg.contains("exact_bundle_version")));
    }
}

#[test]
fn ink_overflow_is_linked_only_when_lines_can_be_tight() {
    for (style, expected) in [
        ("letter-spacing=1", false),
        (r#"line-height="normal""#, false),
        ("line-height=1.2", false),
        ("line-height=1.5", false),
        (r#"line-height="1.5em""#, false),
        ("line-height=1", true),
        (r#"font-size=16 line-height="24px""#, false),
        (r#"font-size=24 line-height="24px""#, true),
        (r#"line-height="24px""#, true),
        (r#"line-height=(tight ? 1.2 : 1.5)"#, false),
        (r#"line-height=(tight ? 1 : 1.5)"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state tight = true\n  view:\n    text \"gypsy\" {style}\n"
        ))
        .unwrap();
        for reloadable in [false, true] {
            let mut sources = Vec::new();
            crate::build::swift_link::text_sources(&mut sources, true, true, &plan, reloadable);
            assert_eq!(
                sources.iter().any(|p| p.ends_with("LineHeight.swift")),
                expected || reloadable,
                "{style}, reloadable={reloadable}"
            );
        }
    }
}

#[test]
fn markdown_labels_select_native_run_records_and_the_reader() {
    for (markup, expected) in [
        (r#"markup="markdown""#, true),
        (r#"markup=(formatted ? "markdown" : "none")"#, true),
        (r#"markup="none""#, false),
        ("", false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state formatted = true\n  view:\n    text \"**bold**\" {markup}\n"
        ))
        .unwrap();
        let archive = SessionArchive::for_plan(&plan, false, None);
        assert_eq!(archive.is_some(), expected, "{markup}");
        assert_eq!(crate::selection::native_hints(&plan), expected, "{markup}");
        for reloadable in [false, true] {
            let mut sources = Vec::new();
            crate::build::swift_link::text_sources(&mut sources, true, true, &plan, reloadable);
            for file in ["MarkdownWire.swift", "MarkdownText.swift"] {
                assert_eq!(
                    sources.iter().any(|p| p.ends_with(file)),
                    expected || reloadable,
                    "{file} with {markup}"
                );
            }
        }
        if let Some(archive) = archive {
            let (_, _, args) = archive.recipe(
                "target/skelios",
                "aarch64-apple-ios",
                "rust-native",
                "session",
            );
            assert!(args.iter().any(|arg| arg.contains("exact_apple_markdown")));
        }
    }
}
