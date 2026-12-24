use super::compiler_work_dir;
use std::{fs, os::unix::fs::symlink};

#[test]
fn seeded_output_alias_keeps_one_compiler_path() {
    let temp = tempfile::tempdir().unwrap();
    let real = temp.path().join("original");
    fs::create_dir(&real).unwrap();
    let alias = temp.path().join("alias");
    symlink(&real, &alias).unwrap();

    let first = compiler_work_dir(&real.join("out")).unwrap();
    let links = first.join("core-links.rs");
    fs::write(&links, "existing links").unwrap();
    let next = compiler_work_dir(&alias.join("out")).unwrap();
    assert_eq!(next, first, "Swift module paths must match byte for byte");
    assert_eq!(fs::read_to_string(links).unwrap(), "existing links");

    let other = compiler_work_dir(&alias.join("another")).unwrap();
    assert_ne!(other, first);
    assert!(compiler_work_dir(&first.join("core-links.rs")).is_err());
}

#[test]
#[cfg(target_os = "linux")]
fn seeded_non_utf8_work_path_reports_the_fix() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let temp = tempfile::tempdir().unwrap();
    let hidden = temp.path().join(OsStr::from_bytes(b"out-\xff"));
    fs::create_dir(&hidden).unwrap();
    let alias = temp.path().join("alias");
    symlink(&hidden, &alias).unwrap();
    assert!(compiler_work_dir(&alias).unwrap_err().contains("UTF-8"));
}

#[test]
fn seeded_shared_development_host_links_no_playback_controls() {
    let shared = crate::select::dynamic_dev_selection(crate::DEFAULT_MIN_OS);
    assert!(shared.video && !shared.video_controls);
    assert!(!shared.capabilities().contains("video_controls"));
    let work = std::path::Path::new("/work");
    let shared_sources = super::host_sources(&shared, work, false);
    assert!(shared_sources
        .iter()
        .any(|p| p.ends_with("VideoView.swift")));
    assert!(!shared_sources
        .iter()
        .any(|p| p.ends_with("VideoControls.swift")));
    let shared_frameworks = super::frameworks(&shared);
    assert!(shared_frameworks.iter().any(|f| f == "AVFoundation"));
    assert!(!shared_frameworks.iter().any(|f| f == "AVKit"));
    let (_, links) = super::emit_links(&shared);
    assert!(
        links.contains("func presentMacVideoControls(_ view: SceneVideoView, _ shown: Bool) {}")
    );
    assert!(!links.contains("presentPlaybackControls"));
}

#[test]
fn the_shared_development_host_has_the_services_menu() {
    let shared = crate::select::dynamic_dev_selection(crate::DEFAULT_MIN_OS);
    assert!(super::emit_links(&shared).1.contains("NSApp.servicesMenu"));
}

#[test]
fn only_an_app_with_an_image_or_a_video_gets_the_reader_of_app_files() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let config = super::MacosAppConfig::defaults_for("Saved");
    for (element, expected) in [
        ("text \"Hi\"", 0),
        ("image \"app:/data/photo.jpg\" width=32 height=32", 1),
        ("video src=\"app:/data/clip.mp4\" width=32 height=32", 1),
    ] {
        let source = format!("component App:\n  view:\n    {element}\n");
        fs::write(dir.join("app.contract"), source).unwrap();
        let compiled = super::compile_presented_app(dir, None, false).unwrap();
        let selected = super::select_for_plan(&compiled.plan, &config, true);
        let readers = super::host_sources(&selected, dir, false)
            .iter()
            .filter(|p| p.ends_with("ExactAppFiles.swift"))
            .count();
        assert_eq!(readers, expected, "{element}");
    }
}

#[test]
fn video_controls_require_a_dedicated_development_host() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let config = super::MacosAppConfig::defaults_for("Clips");
    for (props, dedicated) in [
        ("", false),
        ("controls=false", false),
        ("controls=true", true),
        ("controls=shown", true),
    ] {
        fs::write(
            dir.join("app.contract"),
            format!(
                "component App:\n  state shown = false\n  view:\n    video src=\"https://media.example/clip.mp4\" {props} width=320 height=180\n"
            ),
        )
        .unwrap();
        let compiled = super::compile_presented_app(dir, None, false).unwrap();
        for release in [false, true] {
            let selected = super::select_for_plan(&compiled.plan, &config, release);
            let sources = super::host_sources(&selected, dir, false);
            let frameworks = super::frameworks(&selected);
            assert_eq!(
                sources
                    .iter()
                    .filter(|p| p.ends_with("VideoControls.swift"))
                    .count(),
                usize::from(dedicated),
                "{props}"
            );
            assert_eq!(
                frameworks.iter().filter(|f| *f == "AVKit").count(),
                usize::from(dedicated),
                "{props}"
            );
        }
        let (compatible, report) =
            super::compatibility::requirements(&compiled, &config, dir, false);
        assert_eq!(compatible, !dedicated, "{props}: {report}");
        let expected = if dedicated {
            serde_json::json!(["video_controls"])
        } else {
            serde_json::json!([])
        };
        assert_eq!(report["missing"], expected, "{props}: {report}");
    }
}

#[test]
fn seeded_workspace_row_readers_match_the_release_archive() {
    let words = include_str!("../tests/words/app.contract");
    let config =
        super::MacosAppConfig::parse_json(include_str!("../tests/words/app.json"), "Words")
            .unwrap();
    let hello = super::MacosAppConfig::defaults_for("Hello");
    let no_action = words.replace(" dblclick=edit(w.id)", "");
    let reading = " -exact-type-select=w.reading";
    for (source, settings, activation, type_select) in [
        (
            include_str!("../../../apps/hello/app.contract"),
            &hello,
            false,
            false,
        ),
        (&no_action.replace(reading, ""), &config, false, false),
        (&words.replace(reading, ""), &config, true, false),
        (&no_action, &config, false, true),
        (words, &config, true, true),
    ] {
        let plan = contract::compile(source).unwrap();
        let (selected, args) = super::preview_recipe_args(&plan, settings, true).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let work = tmp.path();
        let links = crate::links::emit_with_updates(&selected, true, false, true);
        super::write_host_headers(work, &selected, links, false).unwrap();
        let read = |file| fs::read_to_string(work.join(file)).unwrap();
        let workspace = settings.workspace.is_some();
        assert_eq!(work.join("Workspace.swift").exists(), workspace);
        if workspace {
            let table = read("Workspace.swift");
            assert_eq!(table.contains("func activateRow("), activation);
            assert_eq!(table.contains("typeSelectStringFor"), type_select);
            let links = read("Links.swift");
            assert!(links.contains(&format!("macTableActivation = {activation}")));
            assert!(links.contains(&format!("macTableTypeSelect = {type_select}")));
        }
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_mac_type_select")),
            type_select
        );
        assert_eq!(
            read("Bridge.h").contains("#define EXACT_MAC_TYPE_SELECT"),
            type_select
        );
        let scene = read("Scene.h");
        if let Some((before, guarded)) = scene.split_once("#ifdef EXACT_MAC_TYPE_SELECT") {
            assert!(!before.contains("type_select_offset"));
            let (extended, plain) = guarded.split_once("#else").unwrap();
            assert!(extended.contains("type_select_offset"));
            assert!(!plain.contains("type_select_offset"));
        } else {
            assert!(!type_select && !scene.contains("type_select_offset"));
        }
    }
}

#[test]
fn origin_build_reports_unsupported_media_and_field_submits() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"type Clip = { id: string, sort: number }
collection clips: Clip key id origin:
  order (sort desc)

component App:
  state shown = false
  state draft = ""
  action send:
    draft = ""
  view:
    column:
      audio "assets/song.mp3" controls=true
      video "assets/clip.mp4" controls=false
      video "assets/clip.mp4" controls=shown
      video "assets/clip.mp4" controls=true
      input bind=draft submit=send aria-label="Draft"
      input bind=draft aria-label="Preview"
      input bind=draft submit=send aria-label="Reply"
      list virtualized=true height=160 estimated-item-height=40:
        for c in clips:
          row height=40:
            text c.id
"#,
    )
    .unwrap();
    let Err(super::BuildError::Presentation(failure)) =
        super::compile_presented_app(dir.path(), None, false)
    else {
        panic!("the Origin build must refuse unsupported controls before packaging");
    };
    let sites = |key| {
        failure
            .refusals
            .iter()
            .find(|r| r.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key} in {failure:?}"))
            .sites
            .len()
    };
    assert_eq!(sites("node.Audio"), 1);
    assert_eq!(sites("host.macos.video-controls"), 2);
    assert_eq!(sites("host.macos.field-submit"), 2);
}

fn image_events_release() -> (super::MacosAppConfig, super::SelectedPlan) {
    let config = super::MacosAppConfig::defaults_for("Images");
    let plan = contract::compile(
        r#"component App:
  state status = ""
  action loaded:
    status = "loaded"
  action failed(message: string):
    status = message
  view:
    column:
      image "assets/sample.png" load=loaded error=failed
      text status
"#,
    )
    .unwrap();
    let selected = super::select_for_plan(&plan, &config, true);
    (config, selected)
}

fn routed_release() -> (super::MacosAppConfig, super::SelectedPlan) {
    let config = super::MacosAppConfig::defaults_for("Home");
    let plan = contract::compile(include_str!("../tests/package/routed/app.contract")).unwrap();
    let selected = super::select_for_plan(&plan, &config, true);
    (config, selected)
}

#[test]
fn releases_select_image_events_and_a_router_without_native_header() {
    let events = image_events_release().1.image_events;
    assert!(events.load && events.error);
    let routed = routed_release().1;
    assert!(routed.router && !routed.native_hints);
}

#[cfg(target_os = "macos")]
#[test]
fn image_events_links_typecheck_with_host_sources() {
    let (config, selected) = image_events_release();
    typecheck_host(&config, selected);
}

#[cfg(target_os = "macos")]
#[test]
fn router_without_native_header_typechecks_with_minimal_scene() {
    let (config, selected) = routed_release();
    typecheck_host(&config, selected);
}

#[cfg(target_os = "macos")]
#[test]
fn account_links_typecheck_with_host_sources() {
    let dir = super::root().join("apps/notes/release");
    let app = super::compile_presented_app(&dir, None, false).unwrap();
    let mut config = super::MacosAppConfig::load(&dir).unwrap();
    let selected = app.select(&mut config, true);
    assert!(selected.account.is_some());
    typecheck_host(&config, selected);
}

#[cfg(target_os = "macos")]
fn typecheck_host(config: &super::MacosAppConfig, selected: super::SelectedPlan) {
    let tmp = tempfile::tempdir().unwrap();
    let work = compiler_work_dir(tmp.path()).unwrap();
    super::write_host_headers(&work, &selected, super::emit_links(&selected), false).unwrap();
    let mut compile = std::process::Command::new("xcrun");
    compile
        .args([
            "--sdk",
            "macosx",
            "swiftc",
            "-typecheck",
            "-whole-module-optimization",
            "-target",
        ])
        .arg(super::swift_target_triple(&config.minimum_os))
        .args(super::swift_imports(&work))
        .args(super::host_sources(&selected, &work, false));
    if selected.captured.is_some_and(|c| c.shown) {
        compile.args(["-D", "CAPTURED_SHOWN"]);
    }
    let output = compile.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn seeded_mac_swift_job_requires_all_cache_options() {
    let work = std::path::Path::new("/work/one");
    let flags = [
        "-explicit-module-build",
        "-cache-compile-job",
        "-cas-path",
        "-pch-output-dir",
    ];
    for release in [false, true] {
        let job = |help: &str| super::swift_job_flags(work, release, help);
        let args = job(&flags.join(" "));
        assert!(
            flags.iter().all(|f| args.iter().any(|a| a == f)),
            "{args:?}"
        );
        assert!(args.iter().any(|a| a == "-whole-module-optimization"));
        for flag in ["-Osize", "-g", "-emit-object"] {
            assert_eq!(args.iter().any(|a| a == flag), release);
        }
        assert_eq!(args.iter().any(|a| a == "DEVELOPMENT"), !release);
        for flag in flags {
            let partial = flags.join(" ").replace(flag, &format!("{flag}-other"));
            let uncached = job(&partial);
            assert_eq!(uncached, job(""));
            assert!(flags.iter().all(|f| !uncached.iter().any(|a| a == f)));
        }
    }
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "compiles a Mac host across staged paths and changed generated bindings"]
fn swift_reuses_unchanged_inputs_and_reads_changed_bindings() {
    use std::process::Command;
    let help = super::sdk_tool(
        "xcrun",
        &super::strings(&["--sdk", "macosx", "swiftc", "-help-hidden"]),
    )
    .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let work = compiler_work_dir(tmp.path()).unwrap();
    let flags = super::swift_job_flags(&work, false, &help);
    let traced = flags.iter().any(|arg| arg == "-cache-compile-job")
        && help
            .split_whitespace()
            .any(|arg| arg == "-Rcache-compile-job");
    fs::write(work.join("Bridge.h"), "#include \"Links.h\"\n").unwrap();
    fs::write(
        work.join("App.swift"),
        "@main struct App { static func main() { print(bound() + label) } }",
    )
    .unwrap();
    for (stage, (bound, label, hit)) in [
        (10, 2, false),
        (10, 2, true),
        (11, 2, false),
        (11, 3, false),
        (11, 3, true),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(
            work.join("Links.h"),
            format!("static inline int bound(void) {{ return {bound}; }}\n"),
        )
        .unwrap();
        fs::write(
            work.join("Links.swift"),
            format!("let label: Int32 = {label}\n"),
        )
        .unwrap();
        let generation = tmp.path().join(stage.to_string());
        fs::create_dir(&generation).unwrap();
        let exe = generation.join("Test");
        let result = Command::new("xcrun")
            .current_dir(&work)
            .args([
                "--sdk",
                "macosx",
                "swiftc",
                "-parse-as-library",
                "-import-objc-header",
            ])
            .arg(work.join("Bridge.h"))
            .args(&flags)
            .args(traced.then_some("-Rcache-compile-job"))
            .arg("-module-cache-path")
            .arg(exact_apple_tool::swift_module_cache(&work))
            .args(["App.swift", "Links.swift", "-o"])
            .arg(&exe)
            .output()
            .unwrap();
        let diagnostic = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{diagnostic}");
        if traced {
            assert_eq!(
                diagnostic.contains("cache hit for input file"),
                hit,
                "{diagnostic}"
            );
        }
        let run = Command::new(exe).output().unwrap();
        assert!(run.status.success());
        assert_eq!(run.stdout, format!("{}\n", bound + label).as_bytes());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn bundle_plan_keeps_source_and_delivery_digests_distinct() {
    use sha2::{Digest, Sha256};

    let source = format!(
        "component App:\n  view:\n    text \"{}\"\n",
        "repeated text ".repeat(4096)
    );
    let plan = contract::compile(&source).unwrap();
    let raw = plan.encode();
    let (frame, digest) = crate::bundle_plan::encode(&plan, None);
    assert_eq!(digest, format!("{:x}", Sha256::digest(&raw)));
    assert!(raw.len() - frame.len() >= 32 * 1024);
    assert_eq!(&frame[..8], b"EXACTZ1\0");
    assert_eq!(&frame[8..16], &(raw.len() as u64).to_le_bytes());

    let dir = tempfile::tempdir().unwrap();
    super::delivery::record(dir.path(), Some(b"{}"), "plan.bin", &frame, None, None).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.path().join("delivery-assets.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["plan.bin"]["bytes"], frame.len());
    assert_eq!(
        manifest["plan.bin"]["sha256"],
        serde_json::json!(Sha256::digest(&frame).as_slice())
    );

    let envelope = b"origin";
    assert_eq!(
        crate::bundle_plan::encode(&plan, Some(envelope)),
        (Vec::new(), format!("{:x}", Sha256::digest(envelope)))
    );
}

#[cfg(target_os = "macos")]
#[test]
fn delivery_records_the_host_features_a_plan_selects() {
    let mut config = super::MacosAppConfig::defaults_for("linked");
    // Menu titles come from the installed bundle, whatever plan it runs.
    config.lang = "ja".to_owned();
    let features = |source: &str, config: &super::MacosAppConfig| {
        let plan = contract::compile(source).unwrap();
        let selected = crate::select::select_for_plan(&plan, config, true);
        crate::links::updates::host_features(&selected, &plan)
    };
    let has = |list: &[String], name: &str| list.iter().any(|n| n == name);
    let text = features("component App:\n  view:\n    text \"Hello\"\n", &config);
    let tooltip = features(
        "component App:\n  view:\n    text \"Hello\" title=\"Greeting\"\n",
        &config,
    );
    assert!(has(&tooltip, "tooltips") && !has(&text, "tooltips"));
    assert!(!has(&text, "menu_titles"));
    for build in ["core.development", "core.debug_info", "styled_measure"] {
        assert!(!has(&text, build) && !has(&tooltip, build), "{build}");
    }

    // An installed app without the code would drop the text, so the plan must ask for it.
    let subtitle = features(include_str!("../tests/subtitle/app.contract"), &config);
    assert!(has(&subtitle, "header_subtitle") && !has(&text, "header_subtitle"));

    // A pan handler needs the engine's presentation table, which pointer input alone lacks.
    let pointer = |event: &str, arguments: &str| {
        let source = format!(
            "component App:\n  state n = 0\n  action track({arguments}):\n    n = n + 1\n  view:\n    column width=200 height=200 {event}=track:\n      text \"Hello\"\n"
        );
        features(&source, &config)
    };
    let press = pointer("pointerdown", "");
    let pan = pointer("pan", "dx: number, dy: number");
    assert!(has(&press, "pointer") && has(&pan, "pointer"));
    let tables = |list: &[String]| list.iter().filter(|n| n.starts_with("tables.")).count();
    assert!(tables(&pan) > tables(&press), "{pan:?} {press:?}");

    // A native store answers calls that the bytecode of a build without it must implement.
    assert!(!has(&text, "store"));
    config.store = true;
    let stored = features("component App:\n  view:\n    text \"Hello\"\n", &config);
    assert!(has(&stored, "store"), "{stored:?}");
}

/// Stage a plan with vectors and long text, and return its directory and encoded bytes.
/// Only a Mac compresses the staged plan.
#[cfg(target_os = "macos")]
fn staged_bundle_plan() -> (tempfile::TempDir, super::PresentedApp, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("../tests/bound_vectors.contract");
    fs::write(
        dir.path().join("app.contract"),
        source.replace("Dynamic icon", &"repeated text ".repeat(4096)),
    )
    .unwrap();
    let compiled = super::compile_presented_app(dir.path(), None, false).unwrap();
    let raw = compiled.plan.encode();
    fs::create_dir(dir.path().join("Resources")).unwrap();
    let config = super::MacosAppConfig::defaults_for("reader");
    compiled.stage(dir.path(), dir.path(), &config).unwrap();
    (dir, compiled, raw)
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_bundle_plan_links_one_reader_and_lends_its_bytes() {
    let (dir, compiled, raw) = staged_bundle_plan();
    let config = super::MacosAppConfig::defaults_for("reader");
    let dedicated = super::select_for_plan(&compiled.plan, &config, true);
    let (_, fixed) = crate::links::emit_with_updates(&dedicated, false, false, compiled.framed());
    let (_, reusable) = super::emit_links(&dynamic_dev_selection(&config.minimum_os));
    for links in [fixed, reusable] {
        assert_eq!(links.matches(crate::bundle_plan::READER).count(), 1);
    }
    let staged = |name: &str| fs::read(dir.path().join("Resources").join(name)).unwrap();
    assert_eq!(staged("plan.bin"), compiled.plan_bytes);
    assert_eq!(
        staged("vectors.bin"),
        exact_vector::bake_uikit(&compiled.plan).unwrap()
    );
    let plist = fs::read_to_string(dir.path().join("Info.plist")).unwrap();
    assert!(plist.contains(&format!(
        "<key>ExactPlanSHA256</key><string>{}</string>",
        compiled.plan_digest
    )));
    let bytes: &'static [u8] = raw.leak();
    let mapped =
        exact_plan::input::PlanInput::decode_mapped::<{ exact_plan::table_id::ALL_MASK }>(bytes)
            .unwrap();
    let decoded = mapped.plan();
    let range = bytes.as_ptr_range();
    assert!(decoded.strings.is_lent());
    assert!(decoded.strings.iter().all(|s| range.contains(&s.as_ptr())));
    let code = decoded.code_bytes();
    assert_eq!(decoded.code_owned_bytes(), 0);
    assert!(matches!(code, std::borrow::Cow::Borrowed(_)));
    if !code.is_empty() {
        assert!(range.contains(&code.as_ptr()));
    }
    if !decoded.data.is_empty() {
        assert!(range.contains(&decoded.data.as_ptr()));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_swift_bundle_plan_decoder() {
    use std::process::Command;

    let (dir, _, raw) = staged_bundle_plan();
    let bin = dir.path().join("decoder");
    let resources = dir.path().join("Resources");
    fs::write(resources.join("plain"), &raw).unwrap();
    assert!(Command::new("xcrun")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "swiftc",
            "swift/BundlePlan.swift",
            "tests/BundlePlanTests.swift",
            "-o"
        ])
        .arg(&bin)
        .status()
        .unwrap()
        .success());
    assert!(Command::new(bin)
        .current_dir(&resources)
        .status()
        .unwrap()
        .success());
    let cached = fs::read(resources.join("plan-cache/exact-plan.expl")).unwrap();
    assert_eq!(cached, raw);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_keeps_the_raw_plan_when_framing_would_grow_it() {
    let plan = contract::compile("component Hello:\n  view:\n    text \"Hello world\"\n").unwrap();
    let (bytes, _) = crate::bundle_plan::encode(&plan, None);
    assert_eq!(bytes, plan.encode());
    let selected =
        super::select_for_plan(&plan, &super::MacosAppConfig::defaults_for("hello"), true);
    let (_, raw) = crate::links::emit_with_updates(&selected, false, false, false);
    assert!(!raw.contains("import Compression"));
    let (_, updated) = crate::links::emit_with_updates(&selected, true, false, false);
    assert!(updated.contains("import Compression"));

    // The header and savings allowance leave only one byte for LZFSE.
    let tight = vec![0x41; 32 * 1024 + 17];
    assert_eq!(crate::bundle_plan::compress(tight.clone()), tight);
}

#[test]
fn source_apps_share_the_dynamic_template_only_when_writable() {
    let temp = tempfile::tempdir().unwrap();
    let ws = temp.path();
    let template = |path: &str| {
        super::publish::template_workspace(ws, &ws.join(path))
            .unwrap()
            .0
    };
    let shared = template("target/dev-macos/apps/hello/host");
    assert_eq!(shared, template("target/dev-macos/apps/group/alerts/host"));
    let local = "external/.exact/dev-macos";
    assert_eq!(template(local), ws.join(local));
    fs::create_dir_all(ws.join("loop/tables")).unwrap();
    fs::write(ws.join("loop/tables/units.toml"), "").unwrap();
    assert_eq!(template(local), shared);
    let sibling = "linked/target/dev-macos/apps/group/alerts/host";
    assert_eq!(template(sibling), ws.join(sibling));
    for marker in ["loop/tables/units.toml", "cli/tables/operations.toml"] {
        let file = ws.join("linked").join(marker);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "").unwrap();
    }
    assert_eq!(template(sibling), shared);
    for path in [
        "target/dev-macos/apps-copy",
        "external/custom",
        "linked/target/dev-macos/apps/group/custom",
    ] {
        assert_eq!(template(path), ws.join(path));
    }
    fs::remove_dir_all(&shared).unwrap();
    fs::write(&shared, "occupied").unwrap();
    assert_eq!(template(local), ws.join(local));
    assert_eq!(fs::read_to_string(shared).unwrap(), "occupied");
}

#[test]
fn compiled_plan_and_app_bindings_decide_reuse() {
    use super::{compatibility::requirements, compile_presented_app, MacosAppConfig};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(
        dir.join("app.contract"),
        "component App:\n  view:\n    text \"Hello\"\n",
    )
    .unwrap();
    let mut app = compile_presented_app(dir, None, false).unwrap();
    let mut config = MacosAppConfig::defaults_for("hello");
    let (compatible, report) = requirements(&app, &config, dir, false);
    assert!(compatible, "{report}");
    assert!(requirements(&app, &config, dir, true).1["missing"] == serde_json::json!(["worlds"]));
    for file in ["app.ts", "delivery.json"] {
        fs::write(dir.join(file), "").unwrap();
        assert!(!requirements(&app, &config, dir, false).0);
        fs::remove_file(dir.join(file)).unwrap();
    }
    config.store = true;
    config.launch.push("Launch.swift".into());
    config.workspace = Some(
        serde_json::from_value(serde_json::json!({
            "panes": ["a","b"], "dividers": ["d"], "rows": "r",
            "documentField": "f", "documentTitle": "t"
        }))
        .unwrap(),
    );
    app.origin_envelope = Some(vec![]);
    assert_eq!(
        requirements(&app, &config, dir, false).1["missing"],
        serde_json::json!(["launch", "origin", "store", "workspace_bindings"])
    );
}

#[test]
fn wakelock_requires_a_standalone_window_in_check_and_build() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let source = "component App:\n  view:\n    column wakelock=\"screen\":\n      text \"Play\"\n";
    fs::write(app.join("app.contract"), source).unwrap();
    let compiled = super::compile_presented_app(app, None, false).unwrap();
    let plan = &compiled.plan;
    crate::admit_plan(plan, app, false).unwrap();
    let config = super::MacosAppConfig::defaults_for("Wake");
    let (compatible, report) = super::compatibility::requirements(&compiled, &config, app, false);
    assert!(!compatible, "{report}");
    assert_eq!(report["missing"], serde_json::json!(["core.wakelock"]));

    let origin = crate::admit_plan(plan, app, true).unwrap_err();
    assert_eq!(origin[0].key.as_deref(), Some("prop.wakelock"));

    fs::write(app.join("app.json"), r#"{"app":{"id":"dev.exact.wake","name":"Wake"},"worlds":{"world":"exact-game-vector-swarm"}}"#).unwrap();
    let check = crate::admit_plan(plan, app, false).unwrap_err();
    let Err(super::BuildError::Presentation(build)) =
        super::compile_presented_app(app, None, false)
    else {
        panic!("a world has no wake reader");
    };
    assert_eq!(check, build.refusals);
    assert_eq!(check, origin);
}

#[test]
fn only_an_intact_template_with_the_same_native_inputs_is_reusable() {
    use super::compatibility::{mismatch, seal};
    use serde_json::json;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let exe = dir.join("host");
    fs::write(&exe, b"host").unwrap();
    let key = json!({"target":"mac", "minimum_os":"14", "plan_format":"a", "provided":["field"],
        "sdk":"1", "swift":"2", "clang":"3", "builder":"b", "inputs":"c", "archive":"d"});
    assert!(mismatch(dir, &exe, &key).is_some());
    seal(dir, &exe, &key).unwrap();
    assert_eq!(mismatch(dir, &exe, &key), None);
    for field in key.as_object().unwrap().keys() {
        let mut changed = key.clone();
        changed[field] = json!("changed");
        assert_eq!(mismatch(dir, &exe, &changed), Some(field.as_str()));
    }
    fs::write(&exe, b"edit").unwrap();
    assert!(mismatch(dir, &exe, &key).is_some());
    fs::write(dir.join(".host-key"), b"legacy").unwrap();
    assert!(mismatch(dir, &exe, &key).is_some());
}

use crate::select::dynamic_dev_selection;

#[test]
fn page_zoom_template_provides_the_command_and_popover_transform() {
    let mut host = dynamic_dev_selection("14.0");
    for enabled in [true, false] {
        assert_eq!(host.capabilities().contains("page_zoom"), enabled);
        let (_, swift) = super::emit_links(&host);
        assert_eq!(
            swift.contains(include_str!("../swift/PageZoom.swift")),
            enabled
        );
        assert_eq!(
            swift.contains(include_str!("../swift/PagePopovers.swift")),
            enabled
        );
        host.page_zoom = false;
    }
}

#[test]
fn missing_native_features_prevent_reuse() {
    let host = dynamic_dev_selection("14.0");
    assert!(host.video);
    assert!(host.dialog_commands);
    assert!(host.field_selection);
    assert!(!host.archive_plan.delivery_check);
    assert!(host.archive_plan.appkit_host);
    assert!(host.capabilities().contains("core.bound_path"));
    assert!(host.capabilities().contains("core.select_control"));
    assert!(host.capabilities().contains("vector_metrics"));
    let mut app = host.clone();
    app.dialog_commands = false;
    assert!(app.capabilities().is_subset(&host.capabilities()));
    app.prepare_editor = true;
    app.archive_plan.clipboard_writer = true;
    app.archive_plan.mac_table = true;
    let missing = app
        .capabilities()
        .difference(&host.capabilities())
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(
        missing,
        ["core.clipboard_writer", "core.mac_table", "prepare_editor"]
    );
    app.reader_navigations.push(1);
    assert!(app.capabilities().contains("reader"));
}

#[test]
fn native_snapshot_tracks_rust_and_manifest_changes_even_at_restored_mtime() {
    use super::compatibility::{prepare_archive, rust_inputs};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let file = root.join("lib.rs");
    let path = "rust-core-dynamic/custom/host.a";
    let archive = root.join(path);
    let record = serde_json::json!({"manifest": {"archive_path": path}});
    fs::write(root.join(".host-key"), record.to_string()).unwrap();
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    let deps = archive.with_extension("d");
    use sha2::Digest;
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    let read = || rust_inputs(&deps, root, later).map(|h| h.finalize());
    assert!(read().is_none());
    fs::write(&file, "one").unwrap();
    fs::write(&deps, format!("host.a: {}\n", file.display())).unwrap();
    let stamp = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    fs::File::open(&file).unwrap().set_modified(stamp).unwrap();
    assert!(rust_inputs(&deps, root, std::time::UNIX_EPOCH).is_none());
    let first = read().unwrap();
    fs::write(root.join("Cargo.toml"), "changed").unwrap();
    let second = read().unwrap();
    assert_ne!(first, second);
    fs::write(&archive, b"old").unwrap();
    prepare_archive(root, root, root).unwrap();
    assert!(archive.exists());
    let replacement = root.join("replacement");
    fs::write(&replacement, "two").unwrap();
    fs::File::open(&replacement)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    fs::rename(&replacement, &file).unwrap();
    assert_ne!(read().unwrap(), second);
    // Keep the changed input strictly newer than the archive even on coarse clocks.
    fs::File::open(&archive)
        .unwrap()
        .set_modified(stamp + std::time::Duration::from_secs(1))
        .unwrap();
    prepare_archive(root, root, root).unwrap();
    assert!(!archive.exists(), "Cargo can reuse an older replacement");
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    fs::write(&archive, b"unknown").unwrap();
    fs::write(root.join(".host-key"), "{}").unwrap();
    prepare_archive(root, root, root).unwrap();
    assert!(
        !archive.exists(),
        "a legacy record cannot identify the archive"
    );
    fs::create_dir_all(archive.parent().unwrap()).unwrap();
    fs::write(&deps, format!("host.a: {}\n", file.display())).unwrap();
    fs::remove_file(file).unwrap();
    assert!(read().is_none());
    fs::write(&deps, "broken").unwrap();
    assert!(read().is_none());
}

#[test]
fn a_provider_free_app_can_share_compilers_without_a_reusable_host() {
    let packages = super::local::Packages::default();
    assert!(packages.shares_compiler_work());
    assert!(!packages.can_reuse_host());
}

#[test]
fn route_heights_select_the_first_detent_and_a_dedicated_host() {
    let source = include_str!("../tests/mail/route-heights.contract");
    let plain = source
        .replace(" width=640", "")
        .replace(" detents=\"fit-content large\"", "")
        .replace(" detents=\"50%,large\"", "");
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let config = super::MacosAppConfig::defaults_for("Sheet");
    let width_only = plain.replace("modal sizing", "modal width=640 sizing");
    for (text, sized, width) in [
        (source, true, true),
        (&plain, false, false),
        (&width_only, false, true),
    ] {
        fs::write(dir.join("app.contract"), text).unwrap();
        let app = super::compile_presented_app(dir, None, false).unwrap();
        for release in [true, false] {
            let selected = super::select_for_plan(&app.plan, &config, release);
            assert!(selected.route_sheets && !selected.dialogs);
            let (_, swift) = super::emit_links(&selected);
            assert_eq!(
                swift.contains(include_str!("../swift/RouteHeight.swift")),
                sized
            );
            assert_eq!(swift.contains("enum MacSheetHeight"), sized);
            assert_eq!(
                swift.contains(include_str!("../swift/FormWidth.swift")),
                width
            );
            assert_eq!(swift.contains("case 2: return 640.0"), width);
            if sized {
                assert!(swift.contains("case 2: return MacSheetHeight(\"fit-content\","));
                assert!(!swift.contains("case 3: return MacSheetHeight("));
                assert!(swift.contains("case 4: return MacSheetHeight(\"50%\","));
            }
        }
        let (_, report) = super::compatibility::requirements(&app, &config, dir, false);
        let missing = report["missing"].as_array().unwrap();
        assert_eq!(
            missing.iter().any(|key| key == "route_heights"),
            sized || width
        );
    }
}

#[test]
fn only_protocol_routes_link_window_delivery() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let module = root.join("modules/probe");
    fs::create_dir_all(module.join("macos")).unwrap();
    fs::write(module.join("macos/Probe.swift"), "").unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  requires auth.redirect\n  present read() -> string\n",
    )
    .unwrap();
    fs::write(
        root.join("app.contract"),
        r#"use read from "local/probe"
routes nav:
  home "/"
  order "/open" ?source: string identity window=reuse
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    column:
      button "Read" press=start
      list virtualized=true listStyle="none" width=320 height=200 estimated-item-height=40:
        for i in range(80) key=`row${i}`:
          row height=40:
            text `Order ${i}`
"#,
    )
    .unwrap();
    let mut manifest = serde_json::json!({
        "app":{"id":"test.probe","name":"Probe"},
        "packages":["local/probe"], "grants":["auth.redirect"],
        "host":{"macos":{"urlSchemes":["appauth"]}},
    });
    for protocol in [None, Some("appauth"), Some("orders-demo")] {
        let routes = protocol == Some("orders-demo");
        if let Some(protocol) = protocol {
            manifest["protocol_handlers"] =
                serde_json::json!([{"protocol":protocol,"url":"/open?source=%s"}]);
        }
        fs::write(root.join("app.json"), manifest.to_string()).unwrap();
        let app = super::compile_presented_app(root, None, false).unwrap();
        for worker in [false, true] {
            let mut config = super::MacosAppConfig::load(root).unwrap();
            config.worker_engine = worker;
            let selected = app.select(&mut config, true);
            assert!(selected.multi_window && config.url_schemes.iter().any(|s| s == "appauth"));
            assert_eq!(selected.worker_engine, worker);
            let (header, swift) = super::emit_links(&selected);
            assert_eq!(header.contains("exact_app_protocol_window"), routes);
            assert_eq!(swift.contains("final class AppProtocolOpens"), routes);
            assert_eq!(swift.contains("protocolCandidates"), routes);
            assert_eq!(
                header.contains("exact_worker_take_protocol"),
                routes && worker
            );
        }
    }
}

#[test]
fn seeded_macos_account_selects_one_archive_and_its_own_startup() {
    use super::{compile_presented_app, emit_links, host_sources, root, MacosAppConfig};
    let work = tempfile::tempdir().unwrap();
    let mut account = None;
    for name in ["notes/release", "hello", "notes", "notes/fixtures/local"] {
        let dir = root().join("apps").join(name);
        let app = compile_presented_app(&dir, None, false).unwrap();
        let expected = name == "notes/release";
        for release in [false, true] {
            let mut config = MacosAppConfig::load(&dir).unwrap();
            let mut selected = app.select(&mut config, release);
            let local = name == "notes/fixtures/local";
            assert_eq!(selected.origin, local || expected, "{name}");
            assert_eq!(selected.archive_plan.piece == "origin", local, "{name}");
            if selected.origin {
                assert!(!selected.no_std && !selected.tier2 && !selected.custom_fonts);
                assert!(!selected.archive_plan.ibex_carrier && !selected.archive_plan.tier2);
            }
            if expected {
                assert_eq!(config.url_schemes, ["com.exact.notebookauth"]);
                assert!(!selected.transport && !selected.worker_engine && !selected.multi_window);
                account = selected.account.clone();
            }
            let matches = |s: &super::SelectedPlan| {
                let (header, swift) = emit_links(s);
                let paths = host_sources(s, work.path(), false);
                let has = |file: &str| paths.iter().any(|p| p.ends_with(file));
                [
                    s.archive_plan.piece == "account-origin",
                    has("AccountStartup.swift"),
                    has("AccountOriginHost.swift"),
                    has("AuthHost.swift"),
                    header.contains("exact_account_origin_begin"),
                    swift.contains("MacAccountStartup.begin"),
                    swift.contains(super::ACCOUNT_SIGNING_REMEDY),
                    swift.contains("let queryAppScrollQuiet = exact_account_view_scroll_quiet"),
                    swift.contains("closeAuthHost(host)"),
                    swift.contains("com.exact.notebookauth:/oauth"),
                ]
                .into_iter()
                .all(|found| found == expected)
                    && (!expected
                        || (!has("OriginStartup.swift")
                            && !swift.contains("exact_origin_view_")
                            && !swift.contains("MacTransportHost")))
            };
            assert!(matches(&selected), "{name}, release={release}");
            // Drop the hooks from the account build or leak them into another product.
            selected.account = if expected { None } else { account.clone() };
            assert!(!matches(&selected), "{name}");
        }
    }
}

#[test]
fn seeded_macos_capture_entitlements_remain_independent_of_apple_sign_in() {
    let mut packages = super::local::Packages::default();
    for camera in [false, true] {
        for microphone in [false, true] {
            packages.purposes.clear();
            let mut keys = String::new();
            if camera {
                packages
                    .purposes
                    .insert("NSCameraUsageDescription".into(), "Scan".into());
                keys.push_str("<key>com.apple.security.device.camera</key><true/>");
            }
            if microphone {
                packages
                    .purposes
                    .insert("NSMicrophoneUsageDescription".into(), "Record".into());
                keys.push_str("<key>com.apple.security.device.audio-input</key><true/>");
            }
            packages.apple_sign_in = false;
            assert_eq!(
                crate::plist::module_entitlements(&packages),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>{keys}</dict></plist>"#
                )
            );
            packages.apple_sign_in = true;
            let xml = crate::plist::module_entitlements(&packages);
            assert!(xml.contains(&keys));
            assert_eq!(xml.matches("com.apple.developer.applesignin").count(), 1);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_apple_sign_in_requires_external_signing_before_staging() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let module = root.join("modules/probe");
    fs::create_dir_all(module.join("macos")).unwrap();
    fs::write(module.join("macos/Probe.swift"), "").unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  requires signin.apple\n  async read() -> string\n",
    )
    .unwrap();
    let manifest = root.join("app.json");
    let approved = r#"{"app":{"id":"test.probe","name":"Probe"},"packages":["local/probe"],"grants":["signin.apple"]}"#;
    fs::write(&manifest, approved).unwrap();
    let entry = root.join("app.contract");
    fs::write(&entry, "component App:\n  view:\n    text \"Hello\"\n").unwrap();

    // A file in place of the output directory stops admitted builds before Xcode.
    let build = |release, unsigned, signing_identity| {
        super::build_app(
            root,
            &super::MacosBuildOptions {
                release,
                unsigned,
                signing_identity,
                out_dir: Some(entry.clone()),
                ..Default::default()
            },
        )
        .unwrap_err()
    };
    let staging = build(false, false, None);
    assert!(staging.contains("app.contract/work"), "{staging}");
    let mut unused: serde_json::Value = serde_json::from_str(approved).unwrap();
    unused["host"]["macos"]["resources"] = serde_json::json!([
        {"from":"missing.txt", "to":"Resources/hello.txt"}
    ]);
    fs::write(&manifest, unused.to_string()).unwrap();
    let plan = || {
        let mut result = serde_json::json!({});
        let mut blockers = Vec::new();
        let options = super::MacosBuildOptions {
            unsigned: true,
            ..Default::default()
        };
        super::record_signing_plan(&mut result, root, &options, &mut blockers).unwrap();
        assert!(blockers.is_empty());
        result
    };
    assert!(plan().get("entitlements").is_none());
    fs::write(
        &entry,
        r#"use read from "local/probe"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "Read" press=start
"#,
    )
    .unwrap();
    fs::write(&manifest, approved.replace("\"signin.apple\"", "")).unwrap();
    let missing = build(false, false, None);
    assert!(
        missing.contains("[manifest-grant-missing]") && missing.contains("signin.apple"),
        "{missing}"
    );

    fs::write(&manifest, approved).unwrap();
    let result = plan();
    let xml = result["entitlements"].as_str().unwrap();
    assert!(xml.contains(
        "<key>com.apple.developer.applesignin</key><array><string>Default</string></array>"
    ));
    assert_eq!(xml.matches("<key>").count(), 1);
    for release in [false, true] {
        assert_eq!(build(release, true, None), staging);
    }
    for why in [
        build(false, false, None),
        build(true, false, None),
        build(true, false, Some("Example".into())),
        super::build_or_stamp_dev_host(root, &entry).unwrap_err(),
    ] {
        for detail in [
            "--unsigned",
            "provisioning profile",
            "Mac development",
            "Mac App Store",
            "Developer ID",
            r#"com.apple.developer.applesignin = ["Default"]"#,
        ] {
            assert!(why.contains(detail), "{why}");
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_account_refuses_identity_only_signing_before_staging() {
    let output = tempfile::NamedTempFile::new().unwrap();
    let options = super::MacosBuildOptions {
        release: true,
        signing_identity: Some("test".into()),
        out_dir: Some(output.path().into()),
        ..Default::default()
    };
    let dir = super::root().join("apps/notes/release");
    let why = super::build_app(&dir, &options).unwrap_err();
    assert!(
        why.contains("Sign-in unavailable") && why.contains("provisioning profile"),
        "{why}"
    );
    assert!(why.contains("--unsigned"), "{why}");
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_account_requires_a_private_keychain_group() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.swift");
    fs::write(
        &main,
        r#"
import Foundation
import Security

// Give the ad hoc probe a valid private group. Only its code signature should refuse it.
func SecTaskCopyValuesForEntitlements(
  _ task: SecTask, _ names: CFArray, _ error: UnsafeMutablePointer<Unmanaged<CFError>?>?
) -> CFDictionary? {
  ["com.apple.application-identifier": app] as CFDictionary
}
let id = "com.exact.notes"
let app = "PREFIX." + id
let allows = MacAccountSigning.privateGroup
precondition(!MacAccountSigning.allows(id))
precondition(allows(id, app, nil))
precondition(allows(id, app, [app]))
precondition(!allows(id, nil, nil))
precondition(!allows(id, "PREFIX.other." + id, nil))
precondition(!allows(id, app, ["PREFIX.shared", app]))
precondition(!allows(id, app, ["PREFIX.shared"]))
precondition(!allows(id, app, app))
"#,
    )
    .unwrap();
    let probe = dir.path().join("probe");
    let compiled = std::process::Command::new("xcrun")
        .args(["swiftc", "../../apple/auth/swift/AccountSigning.swift"])
        .arg(main)
        .arg("-o")
        .arg(&probe)
        .status()
        .unwrap();
    assert!(compiled.success());
    assert!(std::process::Command::new(probe)
        .status()
        .unwrap()
        .success());
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_account_retires_the_view_before_another_login() {
    use std::process::Command;
    let dir = tempfile::tempdir().unwrap();
    let plist = dir.path().join("Info.plist");
    fs::write(
        &plist,
        "<plist><dict><key>CFBundleIdentifier</key><string>com.exact.notes</string></dict></plist>",
    )
    .unwrap();
    let probe = dir.path().join("mount");
    assert!(Command::new("xcrun")
        .args([
            "swiftc",
            "../../apple/account-origin/swift/AccountStartup.swift",
            "tests/AccountMount.swift",
            "-Xlinker",
            "-sectcreate",
            "-Xlinker",
            "__TEXT",
            "-Xlinker",
            "__info_plist",
            "-Xlinker",
        ])
        .arg(plist)
        .arg("-o")
        .arg(&probe)
        .status()
        .unwrap()
        .success());
    let run = |mode: &str| Command::new(&probe).arg(mode).status().unwrap().code();
    assert_eq!(run("unsigned"), Some(0));
    assert_eq!(run("swap"), Some(0));
    assert_eq!(run("keep-old-view"), Some(2));
}

#[test]
fn a_hidden_sheet_property_still_requires_a_dialog() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.contract"),
        r#"component App
  view
    column
      Panel(shown=false)
component Panel(shown: bool)
  view
    if shown:
      column navigationDetent="medium large":
        text "Options"
    else:
      text "Ready"
"#,
    )
    .unwrap();
    let error = super::compile_presented_app(dir.path(), None, false)
        .err()
        .expect("the sheet property needs a dialog");
    assert!(error.to_string().contains("navigationDetent"), "{error}");
}

#[test]
fn interestfor_checks_the_shared_tooltip_settings() {
    let parse = |settings| {
        super::MacosAppConfig::parse_json(&format!(r#"{{"web_tooltips":{settings}}}"#), "hint")
    };
    for invalid in [
        r#"{"hover_delay":100}"#,
        r#"{"hover_delay_ms":-1}"#,
        r#"{"focus_delay_ms":"120"}"#,
        r#"{"focus_delay_ms":65536}"#,
        "false",
    ] {
        let error = parse(invalid).unwrap_err();
        assert!(error.contains("web_tooltips"), "{error}");
    }
    let config =
        parse(r#"{"hover_delay_ms":0,"focus_delay_ms":65535,"placement":"below"}"#).unwrap();
    assert_eq!(config.tooltip_delays, [Some(0), Some(65535)]);
}

#[test]
fn interestfor_alone_selects_the_tooltip_timer_and_scene_field() {
    let config = super::MacosAppConfig::parse_json(
        r#"{"web_tooltips":{"hover_delay_ms":475,"focus_delay_ms":150}}"#,
        "hint",
    )
    .unwrap();
    for (attribute, expected) in [("aria-describedby", false), ("interestfor", true)] {
        let source = format!(
            r#"component App:
  view:
    column:
      button "Help" {attribute}="tip"
      text "More" id="tip" role="tooltip" popover="manual"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let selected = super::select_for_plan(&plan, &config, true);
        let (_, swift) = super::emit_links(&selected);
        assert_eq!(selected.archive_plan.interest, expected);
        for token in [
            "NSInitialToolTipDelay",
            "macHoverDelay: Int? = 475",
            "macFocusDelay: Int? = 150",
        ] {
            assert_eq!(swift.contains(token), expected, "{attribute}: {token}");
        }
    }
}

#[test]
fn seeded_mac_mcp_relay_requires_a_store_and_an_explicit_boolean() {
    use serde_json::json;
    for id in [".", ".."] {
        let manifest = json!({"app":{"id":id},"host":{"macos":{"store":true,"mcpRelay":true}}});
        let error = super::MacosAppConfig::parse_json(&manifest.to_string(), "Notes").unwrap_err();
        assert!(
            error.contains("app.id") && error.contains("mcpRelay"),
            "{error}"
        );
    }
    for macos in [
        json!({"mcpRelay":true}),
        json!({"store":true,"mcpRelay":"yes"}),
    ] {
        let manifest = json!({"host":{"macos":macos}});
        let error = super::MacosAppConfig::parse_json(&manifest.to_string(), "Notes").unwrap_err();
        assert!(error.contains("host.macos.mcpRelay"), "{error}");
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compiles and signs the MCP relay, then runs it against a socket"]
fn seeded_mcp_relay_waits_for_access_and_drains_the_last_reply() {
    use std::io::{Read, Write};
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    // Leave room for Application Support in sockaddr_un.
    let root = tempfile::tempdir_in("/tmp").unwrap();
    let home = root.path();
    let contents = home.join("Notes.app/Contents");
    fs::create_dir_all(&contents).unwrap();
    let stage = |config: &super::MacosAppConfig| {
        super::stage_mcp_relay(config, &["swiftc".into()], &contents, home, false).unwrap()
    };
    assert!(stage(&super::MacosAppConfig::defaults_for("Notes")).is_none());
    assert!(!contents.join("Helpers").exists());
    let config = super::MacosAppConfig::parse_json(
        r#"{"app":{"id":"test.mcp"},"host":{"macos":{"store":true,"mcpRelay":true}}}"#,
        "Notes",
    )
    .unwrap();
    fs::write(
        contents.join("Info.plist"),
        crate::plist::render_info_plist(&config).unwrap(),
    )
    .unwrap();
    let helper = stage(&config).unwrap();
    let executable = contents.join("MacOS/Notes");
    fs::create_dir(contents.join("MacOS")).unwrap();
    fs::copy("/usr/bin/true", executable).unwrap();
    let bundle = home.join("Notes.app");
    crate::package::sign_app(&bundle, &config.bundle_id, None, Some("-"), None).unwrap();
    let signature = Command::new("/usr/bin/codesign")
        .arg("-dvv")
        .arg(&helper)
        .output()
        .unwrap();
    let detail = String::from_utf8_lossy(&signature.stderr);
    assert!(
        signature.status.success() && detail.contains("runtime"),
        "{detail}"
    );
    let link = home.join("notes-mcp");
    symlink(&helper, &link).unwrap();
    let mut command = Command::new(link);
    command.env("CFFIXED_USER_HOME", home).env("PATH", "");
    let missing = command.output().unwrap();
    assert!(!missing.status.success() && missing.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&missing.stderr).contains("Open the app"),
        "{missing:?}"
    );
    let dir = home.join("Library/Application Support/test.mcp/mcp");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .unwrap();
    let listener = UnixListener::bind(dir.join("stdio")).unwrap();
    listener.set_nonblocking(true).unwrap();
    for (grant, read_error) in [(false, false), (true, false), (true, true)] {
        let request = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n";
        let (input, mut client) = UnixStream::pair().unwrap();
        client.write_all(request).unwrap();
        if read_error {
            // The second stdin read will return EAGAIN while the app owes a reply.
            input.set_nonblocking(true).unwrap();
        } else {
            client.shutdown(std::net::Shutdown::Write).unwrap();
        }
        let mut relay = command
            .stdin(OwnedFd::from(input))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut peer = loop {
            match listener.accept() {
                Ok((peer, _)) => break peer,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    assert!(relay.try_wait().unwrap().is_none());
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => panic!("accept relay: {e}"),
            }
        };
        peer.set_nonblocking(false).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let reply = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n";
        if grant {
            peer.write_all(b"\n").unwrap();
            let mut received = Vec::new();
            peer.read_to_end(&mut received).unwrap();
            assert_eq!(received, request);
            peer.write_all(reply).unwrap();
        }
        drop(peer);
        let output = relay.wait_with_output().unwrap();
        assert_eq!(output.status.success(), grant, "{output:?}");
        assert_eq!(output.stdout, if grant { reply.as_slice() } else { &[] });
    }
}

#[test]
fn seeded_mcp_relay_is_independent_of_the_dev_host_template() {
    let source = tempfile::tempdir().unwrap();
    let key = || super::dev_host_cache_key("14.0", source.path()).unwrap();
    let plain = key();
    fs::write(
        source.path().join("McpRelay.swift"),
        "// separate executable",
    )
    .unwrap();
    assert_eq!(key(), plain);
}
