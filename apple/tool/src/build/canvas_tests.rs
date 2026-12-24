use super::*;
use serde_json::json;

#[test]
fn unreadable_caltrain_fixture_is_internal() {
    let fixture = tempfile::tempdir().unwrap();
    fs::write(
        fixture.path().join("app.contract"),
        "data items: string[] from \"./missing.json\"\ncomponent App\n  view\n    text \"Ready\"\n",
    )
    .unwrap();
    let error = typecheck_caltrain(fixture.path(), &fixture.path().join("out")).unwrap_err();
    assert_eq!(error.class(), exact_diag::Class::Internal);
    assert!(error.to_string().contains("[data-unreadable]"), "{error}");
}

#[test]
fn canvas_button_hints_follow_the_plan_or_reload_capability() {
    for (attribute, hints) in [("", false), (r#"aria-description="Sends a copy""#, true)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    button \"Share\" {attribute}\n"
        ))
        .unwrap();
        let config = Configuration::for_plan(&plan, false);
        for (ibex_carrier, app_http) in [(false, false), (true, false), (true, true)] {
            let fixed = Host::Standalone {
                ibex_carrier,
                app_http,
            };
            let flags = config.rust_flags(fixed, false);
            assert_eq!(flags.contains("exact_advisory"), hints);
            assert_eq!(flags.contains("exact_app_http"), app_http);
        }
        let flags = Configuration::for_plan(&plan, true)
            .rust_flags(Host::Resident(ResidentKind::Canvas), true);
        assert!(flags.contains("exact_advisory"));
        assert!(!flags.contains("exact_app_http"));
    }
}

#[test]
fn canvas_shim_selects_the_call_provider_for_each_host() {
    let app = root().join("apple/tool/tests/canvas/resident");
    let out = tempfile::tempdir().unwrap();
    let canvas: &[_] = &["canvas-draw"];
    let bundled: &[_] = &["canvas-draw", "ibex-carrier"];
    let remote: &[_] = &["canvas-draw", "app-calls"];
    let resident = Host::Resident(ResidentKind::CanvasCalls);
    for (host, session, development) in [
        (
            Host::Standalone {
                ibex_carrier: true,
                app_http: false,
            },
            bundled,
            canvas,
        ),
        (
            Host::Standalone {
                ibex_carrier: false,
                app_http: false,
            },
            canvas,
            canvas,
        ),
        (resident, canvas, remote),
    ] {
        let (path, _) = write_shim(&app, out.path(), host, false).unwrap();
        let manifest: toml::Value = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        for (name, expected) in [
            ("exact-apple-session", session),
            ("exact-apple-development", development),
        ] {
            assert_eq!(
                manifest["dependencies"][name]["features"],
                toml::Value::try_from(expected).unwrap(),
                "{name}"
            );
        }
    }
}

#[test]
fn canvas_catalogs_select_the_reader_and_device_languages() {
    let source = include_str!("../../tests/canvas/resident/app.contract");
    let file = root().join("semantics/corpus/localized/texts.contract");
    let plain = contract::compile(source).unwrap();
    let translated = source.replace("text \"Change\"", "text t(\"plain\")");
    let translated = contract::compile_path_source(&file, &translated).unwrap();
    for (plan, localized) in [(plain, false), (translated, true)] {
        assert_eq!(plan.locale.is_some(), localized);
        for host in [
            Host::Standalone {
                ibex_carrier: false,
                app_http: false,
            },
            Host::Resident(ResidentKind::Canvas),
        ] {
            let resident = matches!(host, Host::Resident(_));
            let flags = Configuration::for_plan(&plan, resident).rust_flags(host, false);
            assert_eq!(flags.contains("exact_localized"), localized, "{flags}");
            assert_eq!(flags.contains("exact_wall_clock"), localized, "{flags}");
        }
    }
}

#[test]
fn canvas_clock_follows_the_plan_without_adding_an_archive() {
    for (source, clock) in [
        (
            include_str!("../../tests/canvas/retired-wake.contract"),
            true,
        ),
        (
            include_str!("../../tests/canvas/resident/app.contract"),
            false,
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let selected = Configuration::for_plan(&plan, false);
        assert!(!selected.field_events);
        assert_eq!(selected.clock, clock);
    }
    for simulator in [false, true] {
        assert_eq!(super::super::archive_recipes(simulator).len(), 50);
    }
}

#[test]
fn canvas_input_only_registry_matches_the_product_capture_entries() {
    use super::super::captured_inputs::{emit_field_entries, FieldEntries};

    let plan = contract::compile(
        r#"component App
  state revealed = false
  state saved = ""
  action store(value: string)
    saved = value
  view
    column
      canvas surface=rectangle(2) width=12 height=12
      input type=(revealed ? "text" : "password") value=saved input=store aria-label="Editor"
"#,
    )
    .unwrap();
    assert!(crate::selection::native(&plan, "Canvas"));
    let selected = Configuration::for_plan(&plan, false);
    assert!(selected.secure_field && !selected.field_events);
    let (mut product_header, mut product_swift) = (String::new(), String::new());
    emit_field_entries(
        &mut Vec::new(),
        &mut product_header,
        &mut product_swift,
        FieldEntries {
            origin: None,
            canvas: true,
            selected: None,
            companion: false,
            submit: selected.field_submit,
            completion: true,
            commands: true,
            autofocus: true,
            image_queue_probe: false,
            secure: selected.secure_field,
            shown: selected.field_events,
        },
    );
    assert!(product_header.contains("exact_canvas_field_edit_queued"));
    assert!(!product_header.contains("field_completed"));
    assert!(!product_swift.contains("var capture = FieldCapture()"));
    let (registry_header, registry_swift) = crate::selection::swift(&plan.encode()).unwrap();
    for (output, registry, product) in [
        ("header", registry_header, product_header),
        ("Swift", registry_swift, product_swift),
    ] {
        assert!(!product.contains("text_with_capture"));
        assert_eq!(
            registry.contains("text_with_capture"),
            product.contains("text_with_capture"),
            "Canvas input-only registry {output} must agree with the product's capture entries"
        );
    }
}

#[test]
fn canvas_archive_must_be_reported_by_the_selected_manifest() {
    let record = |manifest: &str, crate_type: &str, output: &str| {
        json!({
            "reason": "compiler-artifact",
            "manifest_path": manifest,
            "target": {"crate_types": [crate_type]},
            "filenames": [output]
        })
    };
    let manifest = Path::new("canvas-link/Cargo.toml");
    let path = "cargo-products/selected.a";
    let dependency = record(
        "dependency/Cargo.toml",
        "staticlib",
        "cargo-products/dependency.a",
    );
    let wrong_type = record(manifest.to_str().unwrap(), "rlib", path);
    let selected = record(manifest.to_str().unwrap(), "staticlib", path);
    let without_product = format!("{dependency}\n{wrong_type}");
    assert!(product_archive(&without_product, manifest)
        .unwrap_err()
        .to_string()
        .contains("did not report the Canvas product archive"));
    assert_eq!(
        product_archive(&format!("{without_product}\n{selected}"), manifest).unwrap(),
        Path::new(path)
    );
    assert!(
        product_archive(&format!("{selected}\n{selected}"), manifest)
            .unwrap_err()
            .to_string()
            .contains("more than one Canvas product archive")
    );
}

#[test]
fn canvas_resident_defines_follow_plan_status_and_inert() {
    let stub = contract::compile_path(&root().join("apple/development/app.contract")).unwrap();
    assert!(!crate::selection::status_announcements(&stub));
    assert!(!prebuilt::authored_inert(&stub));

    for (name, source, want_status, want_inert) in [
        (
            "plain",
            "component App\n  view\n    canvas surface=tile width=40 height=40\n",
            false,
            false,
        ),
        (
            "status",
            "component App\n  view\n    column\n      canvas surface=tile width=40 height=40\n      text \"Ready\" role=\"status\"\n",
            true,
            false,
        ),
        (
            "inert",
            "component App\n  state held = false\n  view\n    column inert=held\n      canvas surface=tile width=40 height=40\n",
            false,
            true,
        ),
        (
            "both",
            "component App\n  state held = false\n  view\n    column inert=held\n      canvas surface=tile width=40 height=40\n      text \"Ready\" role=\"status\"\n",
            true,
            true,
        ),
    ] {
        let plan = contract::compile(source).unwrap();
        let config = Configuration::for_plan(&plan, true);
        assert_eq!(config.status_announcements, want_status, "{name}");
        assert_eq!(config.authored_inert, want_inert, "{name}");
        for (label, kind) in [
            ("canvas", ResidentKind::Canvas),
            ("canvas-calls", ResidentKind::CanvasCalls),
        ] {
            let defines = config.resident_swift_defines(kind);
            let has = |flag: &str| defines.windows(2).any(|pair| pair == ["-D", flag]);
            assert_eq!(has("STATUS_ANNOUNCEMENTS"), want_status, "{name} {label}");
            assert_eq!(has("AUTHORED_INERT"), want_inert, "{name} {label}");
        }
    }
}

#[cfg(unix)]
#[test]
fn canvas_archives_use_the_snapshot_with_a_workspace_wrapper_configured() {
    use std::{env, process::Command};

    const CHILD: &str = "EXACT_TEST_CANVAS_WRAPPER";
    if env::var_os(CHILD).is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "build::canvas::tests::canvas_archives_use_the_snapshot_with_a_workspace_wrapper_configured",
            ])
            .env(CHILD, "1")
            .env("RUSTC_WORKSPACE_WRAPPER", "/usr/bin/env")
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let workspace = env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(format!("canvas-wrapper-{}", std::process::id()));
    fs::create_dir(&workspace).unwrap();
    let _cleanup = prebuilt::Building(workspace.clone());
    fs::create_dir_all(workspace.join("toolchain/device")).unwrap();
    for input in [catalogue::RELEASE_CONFIG, catalogue::REMAP_WRAPPER] {
        fs::copy(root().join(input), workspace.join(input)).unwrap();
    }
    let manifest = workspace.join("Cargo.toml");
    fs::write(&manifest, "[package]\nname = 'canvas-probe'\nversion = '0.0.0'\n[lib]\npath = 'lib.rs'\ncrate-type = ['staticlib']\n").unwrap();
    let source = workspace.join("wrapper-source.rs");
    fs::write(
        &source,
        r#"
#[no_mangle]
pub extern "C" fn canvas_source() -> *const u8 { file!().as_ptr() }
"#,
    )
    .unwrap();
    fs::write(workspace.join("lib.rs"), format!("include!({source:?});\n")).unwrap();
    let version = run("rustc", &strings(&["-vV"])).unwrap();
    let host = version
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .unwrap();
    let wrapper = workspace.join(catalogue::REMAP_WRAPPER);
    let original = fs::read(&wrapper).unwrap();
    let configuration = Configuration::for_plan(
        &contract::compile("component App\n  view\n    text \"Canvas\"\n").unwrap(),
        true,
    );
    for kind in [ResidentKind::Canvas, ResidentKind::CanvasCalls] {
        fs::write(&wrapper, &original).unwrap();
        let target = workspace.join(kind.calls().to_string());
        let mut args = cargo_args(
            &["build", "--message-format=json-render-diagnostics"],
            host,
            &target,
            &manifest,
            &configuration.rust_flags(Host::Resident(kind), true),
        )
        .unwrap();
        if !kind.calls() {
            let mut seed = Command::new("cargo");
            seed.env_remove("RUSTC_WRAPPER");
            let refusal = catalogue::run_recipe_command(&workspace, seed, "cargo", &args)
                .unwrap_err()
                .to_string();
            assert!(
                refusal.contains("toolchain/device/remap-rustc /usr/bin/env ")
                    && (refusal.contains("env: illegal option -- p")
                        || refusal.contains("env: unrecognized option '--print'")),
                "{refusal}"
            );
        }
        let cargo = catalogue::device_cargo(&workspace, &target, &mut args).unwrap();
        fs::write(&wrapper, "#!/bin/sh\necho live wrapper >&2\nexit 73\n").unwrap();
        let output = catalogue::run_recipe_command(&workspace, cargo, "cargo", &args).unwrap();
        let archive = product_archive(&output, &manifest).unwrap();
        let bytes = fs::read(archive).unwrap();
        let remapped = b"exact3/wrapper-source.rs";
        assert!(bytes
            .windows(remapped.len())
            .any(|window| window == remapped));
    }
}

#[test]
fn resident_canvas_captures_presses_without_a_reader_in_the_initial_plan() {
    let plan = contract::compile(include_str!("../../tests/canvas/resident/app.contract")).unwrap();
    let standalone = Host::Standalone {
        ibex_carrier: false,
        app_http: false,
    };
    for host in [
        standalone,
        Host::Resident(ResidentKind::Canvas),
        Host::Resident(ResidentKind::CanvasCalls),
    ] {
        let resident = matches!(host, Host::Resident(_));
        let config = Configuration::for_plan(&plan, resident);
        let rust = config.rust_flags(host, true);
        let swift = config
            .swift_input_flags()
            .any(|flag| flag == "CANVAS_FIELD_EVENTS");
        assert_eq!(rust.contains("exact_press_detail"), resident);
        assert_eq!(rust.contains("exact_canvas_field_events"), resident);
        assert_eq!(swift, resident);
    }
}

#[test]
fn canvas_composition_uses_the_shown_native_entry() {
    for handler in ["input=edit", "compositionend=finish"] {
        let plan = contract::compile(&format!(
            r#"component App:
  state text = ""
  action edit(value: string, e: InputEvent):
    text = value
  action finish(value: string):
    text = value
  view:
    column:
      canvas surface=rectangle(2) width=12 height=12
      input value=text {handler} aria-label="Word"
"#
        ))
        .unwrap();
        let config = Configuration::for_plan(&plan, false);
        assert!(
            config
                .swift_input_flags()
                .any(|f| f.contains("CANVAS_FIELD_EVENTS")),
            "{handler}"
        );
        assert!(config
            .rust_flags(
                Host::Standalone {
                    ibex_carrier: false,
                    app_http: false
                },
                false
            )
            .contains("exact_canvas_field_events"));
    }
}
