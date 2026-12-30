use super::{live_files, run, Files};

#[test]
fn linux_runs_live_rust_queries_beside_local_modules_and_the_clipboard() {
    let manifest = br#"{"app":{"id":"org.example.live","name":"Live"},"packages":["local/meter"],"grants":["clipboard.write"],"rust":{"module":{"package":"sample-logic"}}}"#;
    let module = r#"use read from "local/meter"
component App:
  resource count = articles(1) as shape number
  mutation reading as shape string
  action measure:
    send reading = read()
  view:
    button count.toString() press=measure
"#;
    let copy = r#"component App:
  resource count = articles(1) as shape number
  action copy:
    copyText(count.toString())
  view:
    button "Copy" press=copy
"#;
    let check = |source: &str, more: &[(&'static str, &'static [u8])]| {
        let mut files = live_files(source.as_bytes(), manifest);
        files.push((
            "modules/meter/module.contract",
            b"module:\n  async read() -> string\n",
        ));
        files.push(("modules/meter/linux/lib.rs", b""));
        files.extend(more);
        let (out, _) = run("exact check linux", &files);
        let messages: Vec<_> = out.findings.iter().map(|d| d.message.clone()).collect();
        (out.exit_code, messages.join("\n"))
    };
    let both = copy.replace(
        "    copyText(",
        "    openURL(\"https://help.example/\")\n    copyText(",
    );
    for source in [module, copy, &*both] {
        assert_eq!(check(source, &[]), (0, String::new()), "{source}");
    }
    let grants = br#"fn grants(&self) -> &str { "secret.keep token\nfs.write app:/data" }"#;
    for source in [module, copy] {
        let kept = check(source, &[("data/src/lib.rs", &grants[..])]);
        assert_eq!(kept, (0, String::new()), "{source}");
    }
    let sends = module
        .replace("  action", "  mutation more as shape number\n  action")
        .replace("  view:", "    send more = articles(2)\n  view:");
    let opens = copy.replace(
        "copyText(count.toString())",
        "openURL(\"https://help.example/\")",
    );
    let windows = module
        .replace("component App:", "routes nav:\n  home \"/\"\ncomponent App:")
        .replace(
            "    send reading",
            "    openURL(\"https://help.example/\")\n    openWindow(path(\"home\"))\n    send reading",
        );
    let uniform = br#"{"app":{"id":"org.example.live","name":"Live"},"renderer":"uniform","grants":["clipboard.write"],"rust":{"module":{"package":"sample-logic"}}}"#;
    for (source, more, reason) in [
        (&*sends, &[][..], "can only answer resource queries"),
        // Without `openWindow` the app can open its address.
        (&windows, &[], "Linux commands require"),
        (
            copy,
            &[("rust/answers.json", &b"{}"[..])],
            "in place of rust/answers.json",
        ),
        (copy, &[("app.json", uniform)], "uniform renderer draws no"),
        (&*opens, &[], "openURL"),
        (
            module,
            &[("app.ts", &b"export const twice = (n: number) => n * 2;"[..])],
            "alongside a script",
        ),
    ] {
        let (code, message) = check(source, more);
        assert_ne!(code, 0, "{reason}");
        assert!(message.contains(reason), "{reason}: {message}");
    }
}

#[test]
fn seeded_linux_service_planning_reads_declarations_without_running_rust() {
    let source = br#"use read from "local/meter"
component App:
  mutation reading as shape string
  action start:
    send reading = read(value="sample")
  view:
    button "Read" press=start
"#;
    let mut files: Vec<(&str, &[u8])> = vec![
        ("app.contract", source),
        (
            "app.json",
            br#"{"app":{"id":"org.exact.meter","name":"Meter"},"packages":["local/meter"]}"#,
        ),
        (
            "modules/meter/module.contract",
            b"module:\n  async read(value: string) -> string\n",
        ),
        (
            "modules/meter/linux/lib.rs",
            br#"compile_error!("only a build compiles Rust");"#,
        ),
    ];
    for command in ["exact check linux", "exact build linux --plan"] {
        if command.contains("build") && !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            continue;
        }
        let (out, dir) = run(command, &files);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        assert!(!dir.0.join("target").exists());
        if command.contains("build") {
            assert_eq!(out.result["build_mode"], "local-cargo");
        }
    }
    let mixed = std::str::from_utf8(source).unwrap().replace(
        "component App:",
        r#"source upload() -> string:
  url "https://meter.example/sample"
  method "POST"

component App:
  mutation receipt as shape string
  action uploadReading:
    send receipt = upload()"#,
    );
    let refused = mixed.replace("https://", "http://");
    files[0].1 = mixed.as_bytes();
    let (out, _) = run("exact check linux", &files);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    files[0].1 = refused.as_bytes();
    let (out, _) = run("exact check linux", &files);
    assert_ne!(out.exit_code, 0);
    assert!(out.findings[0].message.contains("HTTPS"));
    files[0].1 = source;
    files[2].1 = b"module:\n  present read(value: string) -> string\n";
    let (present, dir) = run("exact check linux", &files);
    assert_eq!(present.exit_code, 0, "{:?}", present.findings);
    assert!(!dir.0.join("target").exists());
    files[2].1 = b"module:\n  async read(value: string) -> string\n  value ready: bool\n";
    let (value, _) = run("exact check linux", &files);
    assert_ne!(value.exit_code, 0);
    assert!(
        value.findings[0].message.contains("refuses `value ready`"),
        "{:?}",
        value.findings
    );
}

#[test]
fn seeded_linux_widget_planning_checks_the_declared_surface() {
    let schema =
        "module:\n  view meter-view:\n    prop prompt: string\n    event entered(value: string)\n";
    let once = format!("{schema}    command clear() once\n");
    let replay = once.replace("once", "replay-safe");
    for (schema, expected) in [(schema, true), (&once, true), (&replay, false)] {
        let files: Files = &[
            (
                "app.contract",
                br#"use meter-view from "local/meter"
component App:
  state status = ""
  action accept(value: string):
    status = value
  view:
    column:
      meter-view prompt="Search" entered=accept width=200 height=44
      text status
"#,
            ),
            (
                "app.json",
                br#"{"app":{"id":"org.exact.meter","name":"Meter"},"packages":["local/meter"]}"#,
            ),
            ("modules/meter/module.contract", schema.as_bytes()),
            (
                "modules/meter/linux/lib.rs",
                br#"compile_error!("check must not run Rust");"#,
            ),
        ];
        let (out, dir) = run("exact check linux", files);
        assert_eq!(out.exit_code == 0, expected, "{:?}", out.findings);
        assert!(!dir.0.join("target").exists());
        if !expected {
            assert!(
                out.findings[0].message.contains("command"),
                "{:?}",
                out.findings
            );
        }
    }
}

#[test]
fn seeded_linux_calls_need_a_matching_typescript_export() {
    let source = include_bytes!("../../../apps/web-fixture/data/app.contract").as_slice();
    let manifest = include_bytes!("../../../apps/web-fixture/data/app.json").as_slice();
    let implementation = include_bytes!("../../../apps/web-fixture/data/app.ts").as_slice();
    let entry = br#"import type { TypeScriptSources } from "./app.contract";
import { countLetters as count } from "./count";
export const countLetters: TypeScriptSources["countLetters"] = count;"#;
    for sample in ["notes/fixtures/local", "notes/release"] {
        let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../apps")
            .join(sample);
        let contract = std::fs::read(project.join("app.contract")).unwrap();
        let config = std::fs::read(project.join("app.json")).unwrap();
        let files: Files = &[
            ("app.contract", &contract),
            ("app.json", &config),
            ("app.ts", implementation),
        ];
        let (answer, _) = run("exact check linux", files);
        assert!(
            answer.findings.iter().any(|d| d.message.contains("app.ts")),
            "{answer:?}"
        );
    }
    let tools = exact_js_ts_build::Tools::resolve().is_ok();
    for (module, valid) in [
        (implementation, true),
        (
            b"export const countLetters = (text: string): number => text;",
            false,
        ),
        (b"export const anotherFunction = () => 1;", false),
    ] {
        let files: Files = &[
            ("app.contract", source),
            ("app.json", manifest),
            ("app.ts", entry),
            ("count.ts", module),
        ];
        let (result, project) = run("exact check linux", files);
        assert_eq!(result.exit_code == 0, valid && tools, "{result:?}");
        assert!(!project.0.join("target/exact-linux").exists());
        if !tools {
            assert!(
                result
                    .findings
                    .iter()
                    .any(|d| d.message.contains("EXACT_TS_TOOLS_DIR")),
                "{result:?}"
            );
        }
    }
}

#[test]
fn seeded_linux_account_requires_matching_authority_before_output() {
    let source = include_str!("../../../apps/notes/release/app.contract");
    let manifest = include_str!("../../../apps/notes/release/app.json");
    let mut password: serde_json::Value = serde_json::from_str(manifest).unwrap();
    password["auth"] = serde_json::from_str(include_str!(
        "../../../contract/tests/fixtures/account/password-auth.json"
    ))
    .unwrap();
    let mut service = password.clone();
    service["auth"]["tokenRequest"] = serde_json::json!({
        "format": "json", "headers": {"apikey": "k"}, "usernameField": "email", "subjectField": "user.id",
    });
    let service = service.to_string();
    let password = password.to_string();
    let cases = [
        (service.replace("apikey", "Authorization"), false),
        (service.replace("\"json\"", "\"xml\""), false),
        (service, true),
        (manifest.to_string(), true),
        (password.clone(), true),
        (password.replace("/oauth/token", "/token"), true),
        (password.replace("8787/oauth/token", "8788/token"), false),
        (manifest.replace(":/oauth", ":/other"), false),
        (manifest.replace("auth.access_token", "wrong.key"), false),
        (manifest.replace("127.0.0.1:8787", "127.0.0.1:8788"), false),
        (manifest.replace("\"auth\":", "\"ignored\":"), false),
    ];
    for (json, valid) in cases {
        let files: Files = &[
            ("app.contract", source.as_bytes()),
            ("app.json", json.as_bytes()),
        ];
        for verb in [
            "check linux",
            "build linux --plan --release",
            "dev linux --once",
        ] {
            if !verb.starts_with("check")
                && (!cfg!(all(target_os = "linux", target_arch = "x86_64"))
                    || valid && verb.starts_with("dev"))
            {
                continue;
            }
            let (answer, dir) = run(&format!("exact {verb}"), files);
            assert_eq!(
                answer.verdict == exact_op::Verdict::Pass,
                valid,
                "{verb} {:?}",
                answer.findings
            );
            if valid && verb.starts_with("build") {
                assert_eq!(answer.result["host"]["runner"], "exact-linux-account");
                assert!(answer.result["host"]["debian_depends"]
                    .as_str()
                    .unwrap()
                    .contains("libsecret-1-0"));
            }
            assert!(!dir.0.join("target/exact-linux").exists());
        }
    }
}

#[test]
fn seeded_linux_admission_precedes_output() {
    let files: Files = &[(
        "app.contract",
        b"component App:\n  view:\n    text \"Ready\"\n",
    )];
    let (checked, _) = run("exact check linux", files);
    assert_eq!(
        checked.verdict,
        exact_op::Verdict::Pass,
        "{:?}",
        checked.findings
    );
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let (preview, dir) = run("exact build linux --plan", files);
        assert_eq!(
            preview.verdict,
            exact_op::Verdict::Pass,
            "{:?}",
            preview.findings
        );
        assert_eq!(preview.result["target"], "linux");
        assert!(!dir.0.join("target/exact-linux").exists());
    }
    let remote: Files = &[(
        "app.contract",
        b"component App:\n  view:\n    image \"https://image.example/logo.png\" alt=\"\"\n",
    )];
    assert_eq!(
        run("exact check linux", remote).0.verdict,
        exact_op::Verdict::Pass
    );
    let unsupported: Files = &[(
        "app.contract",
        b"component App:\n  view:\n    image \"http://image.example/logo.png\" alt=\"\"\n",
    )];
    for verb in ["check linux", "build linux --plan", "dev linux --once"] {
        let (answer, dir) = run(&format!("exact {verb}"), unsupported);
        assert_ne!(answer.verdict, exact_op::Verdict::Pass);
        if verb.starts_with("build") {
            assert!(answer
                .findings
                .iter()
                .all(|d| d.id != "build.stamp-refused"));
        }
        assert!(!dir.0.join("target/exact-linux").exists());
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            assert!(
                answer.findings.iter().any(|d| d.message.contains("Image")),
                "{verb}: {:?}",
                answer.findings
            );
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn seeded_linux_theme_icons_require_the_svg_loader() {
    for (element, themed) in [
        ("text \"Ready\"", false),
        ("image \"https://image.example/logo.png\" alt=\"\"", false),
        ("image \"symbol:sf/star.fill\" alt=\"\"", true),
    ] {
        let source = format!("component App:\n  view:\n    {element}\n");
        let files: Files = &[("app.contract", source.as_bytes())];
        let (preview, _) = run("exact build linux --plan", files);
        assert_eq!(
            preview.verdict,
            exact_op::Verdict::Pass,
            "{:?}",
            preview.findings
        );
        let deps = preview.result["host"]["debian_depends"].as_str().unwrap();
        assert_eq!(deps.contains("librsvg2-common"), themed, "{element}");
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn a_uniform_linux_app_has_its_own_program_and_asks_for_a_vulkan_driver() {
    let source = b"component App:\n  view:\n    text \"Ready\"\n";
    for (renderer, mode) in [("platform", "local-stamp"), ("uniform", "local-cargo")] {
        let manifest = format!(
            r#"{{"app":{{"id":"org.example.alike","name":"Alike"}},"renderer":"{renderer}"}}"#
        );
        let files: Files = &[("app.contract", source), ("app.json", manifest.as_bytes())];
        let (answer, _) = run("exact build linux --plan", files);
        assert_eq!(answer.result["build_mode"], mode, "{:?}", answer.findings);
        let depends = answer.result["host"]["debian_depends"].as_str().unwrap();
        let drivers = "libvulkan1, mesa-vulkan-drivers | vulkan-icd";
        assert_eq!(depends.contains(drivers), renderer == "uniform");
    }

    // What the host does not draw this way yet is refused by name.
    let app = include_bytes!("../../../host/linux/trials/gtk/departure/app.contract");
    let placement = include_bytes!("../../../host/linux/trials/gtk/departure/activities.contract");
    let json = include_str!("../../../host/linux/trials/gtk/departure/app.json");
    let uniform = json.replacen('{', r#"{"renderer":"uniform","#, 1);
    for command in ["exact check linux", "exact build linux --plan"] {
        for (manifest, refused) in [(json, false), (&uniform, true)] {
            let files: Files = &[
                ("app.contract", app),
                ("activities.contract", placement),
                ("app.json", manifest.as_bytes()),
            ];
            let findings = run(command, files).0.findings;
            let mut named = findings.iter().map(|finding| &finding.message);
            assert_eq!(
                named.any(|message| message.contains("uniform renderer draws no")),
                refused,
                "{findings:?}"
            );
        }
    }
}

#[test]
fn seeded_linux_checks_a_shared_rust_provider_without_running_rust() {
    let check = |declaration: &str, lock: bool| {
        let mut files: Vec<(&str, &[u8])> = vec![
            (
                "app.contract",
                br#"use read from "local/meter"
component App:
  mutation reading as shape string
  action start:
    send reading = read()
  view:
    button "Read" press=start
"#,
            ),
            (
                "app.json",
                br#"{"app":{"id":"org.exact.meter","name":"Meter"},"packages":["local/meter"]}"#,
            ),
            ("modules/meter/module.contract", declaration.as_bytes()),
            (
                "modules/meter/rust/lib.rs",
                br#"compile_error!("only a build compiles Rust");"#,
            ),
            (
                "modules/meter/rust/Cargo.toml",
                b"[package]\nname = \"meter\"\n",
            ),
        ];
        if lock {
            files.push(("modules/meter/rust/Cargo.lock", b"version = 4\n"));
        }
        let (out, dir) = run("exact check linux", &files);
        assert!(!dir.0.join("target").exists());
        out.findings
            .first()
            .map(|finding| finding.message.to_string())
    };
    let read = "module:\n  async read() -> string\n";
    let refused = check(read, false).unwrap();
    assert!(refused.contains("Cargo.toml needs a lock"), "{refused}");
    assert_eq!(check(read, true), None);
    let refused = check(&read.replace("async", "present"), true).unwrap();
    assert!(refused.contains("Change `present read`"), "{refused}");
    assert!(refused.contains("write modules/meter/linux/lib.rs"));
    let refused = check("module:\n  async read(value: bytes) -> string\n", true).unwrap();
    assert!(!refused.contains("lib.rs"), "{refused}");
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn seeded_linux_only_links_capture_for_a_selected_camera_provider() {
    let app = br#"use { enable, lens-finder } from "local/lens"
component App:
  mutation access as shape bool
  action ask:
    send access = enable()
  view:
    column:
      button("Enable", press=ask)
      lens-finder(active=true, width=144, height=144)
"#;
    for camera in [false, true] {
        let grant = if camera {
            "  requires media.camera\n"
        } else {
            ""
        };
        let module = format!("module:\n{grant}  present enable() -> bool\n  view lens-finder:\n    prop active: boolean\n");
        let files: Files = &[
            ("app.contract", app),
            ("app.json",br#"{"app":{"id":"test.lens","name":"Lens"},"packages":["local/lens"],"grants":["media.camera"]}"#),
            ("modules/lens/module.contract",module.as_bytes()),
            ("modules/lens/linux/lib.rs", b""),
        ];
        let (preview, dir) = run("exact build linux --plan", files);
        assert_eq!(
            preview.verdict,
            exact_op::Verdict::Pass,
            "{:?}",
            preview.findings
        );
        let deps = preview.result["host"]["debian_depends"].as_str().unwrap();
        for package in [
            "xdg-desktop-portal",
            "gstreamer1.0-pipewire",
            "gstreamer1.0-plugins-bad",
        ] {
            assert_eq!(deps.contains(package), camera, "{deps}");
        }
        assert!(!dir.0.join("target/exact-linux").exists());
    }
}

#[test]
fn seeded_linux_regions_report_the_private_provider_and_artifact_limit() {
    let files: Files = &[
        (
            "app.json",
            include_bytes!("../../../apps/sdui-demo/app.json"),
        ),
        (
            "app.contract",
            include_bytes!("../../../apps/sdui-demo/app.contract"),
        ),
    ];
    for command in ["exact check linux", "exact build linux --plan"] {
        if command.contains("build") && !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            continue;
        }
        let (out, dir) = run(command, files);
        assert_eq!(out.verdict, exact_op::Verdict::Pass, "{:?}", out.findings);
        let regions = &out.result["regions"];
        assert_eq!(regions["transport"], "private-sample");
        assert_eq!(regions["artifacts"], "native-preview");
        assert_eq!(regions["connected"], false);
        assert_eq!(regions["arbitrary_widgets"], false);
        assert!(!dir.0.join("target/exact-linux").exists());
    }
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn seeded_linux_document_builds_require_a_linked_store() {
    let manifest = serde_json::json!({
        "app": {"id": "com.exact.fieldbook", "name": "Fieldbook"},
        "host": {"linux": {"store": {
            "adapter": "fieldbook", "version": 1,
            "sources": ["listNotes", "saveNote", "removeNote", "libraryVersion", "checkpointDraft", "discardDraft"]
        }}}
    }).to_string();
    let files: Files = &[
        (
            "app.contract",
            include_bytes!("../../../apps/fieldbook/app.contract"),
        ),
        ("app.json", manifest.as_bytes()),
        ("app.ts", include_bytes!("../../../apps/fieldbook/app.ts")),
        (
            "writing.ts",
            include_bytes!("../../../apps/fieldbook/writing.ts"),
        ),
        (
            "store.rs",
            br#"compile_error!("must never be compiled by the CLI");"#,
        ),
    ];
    for command in [
        "exact check linux",
        "exact build linux --plan",
        "exact dev linux --once",
    ] {
        let (answer, dir) = run(command, files);
        assert_ne!(answer.exit_code, 0);
        assert!(
            answer
                .findings
                .iter()
                .any(|d| d.message.contains("store.rs") && d.message.contains("toolchain")),
            "{command} {:?}",
            answer.findings
        );
        assert!(!dir.0.join("target/exact-linux").exists());
    }
}

#[test]
fn seeded_linux_rust_answers_require_the_current_inputs() {
    let contract = include_str!("../../../apps/web-fixture/data/app.contract");
    let manifest = include_bytes!("../../../apps/web-fixture/data/app.rust.json");
    let entry = include_bytes!("../../../apps/web-fixture/data/rust/src/lib.rs");
    let cargo = include_bytes!("../../../apps/web-fixture/data/rust/Cargo.toml");
    let mut files: Vec<(&str, &[u8])> = vec![
        ("app.contract", contract.as_bytes()),
        ("app.json", manifest),
        ("rust/Cargo.toml", cargo),
        ("rust/src/lib.rs", entry),
    ];
    let refuse = |files: Files| {
        for verb in ["check linux", "build linux --plan", "dev linux --once"] {
            if !cfg!(all(target_os = "linux", target_arch = "x86_64")) && !verb.starts_with("check")
            {
                continue;
            }
            let (answer, dir) = run(&format!("exact {verb}"), files);
            assert_ne!(answer.exit_code, 0);
            assert!(
                answer
                    .findings
                    .iter()
                    .any(|f| f.message.contains("snapshot")),
                "{verb} {:?}",
                answer.findings
            );
            assert!(!dir.0.join("target/exact-linux").exists());
        }
    };
    refuse(&files);
    let raw = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../apps/web-fixture/data/rust/answers.json"),
    )
    .unwrap();
    files.push(("rust/answers.json", &raw));
    let (android, _) = run("exact check android", &files);
    assert!(
        super::finding(&android, "rust.module.package").is_none(),
        "{:?}",
        android.findings
    );
    let (answer, dir) = run("exact check linux", &files);
    assert_eq!(answer.exit_code, 0, "{:?}", answer.findings);
    assert!(!dir.0.join("target").exists());
    files.push(("app.ts", b""));
    refuse(&files);
    files.pop();
    let changed = contract.replace("aaaaaabc", "new");
    files[0].1 = changed.as_bytes();
    refuse(&files);
    files[0].1 = contract.as_bytes();
    files[3].1 = br#"compile_error!("must not compile");"#;
    refuse(&files);
}

#[test]
fn seeded_linux_drag_refusals_name_the_list_or_the_collection() {
    let list = r#"component App:
  action took:
    preventDefault()
  view:
    column dropAccept="x-exact/card, x-exact/other" drop=took:
      text "Here"
"#;
    let collection = r#"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notes:
  view:
    column:
      list virtualized=true height=200 estimated-item-height=48:
        for n in notes:
          link href="/" draggable=true dataTransfer=DataTransfer(text=n.title):
            text n.title
"#;
    let app = br#"{"app":{"id":"org.example.board","name":"Board"}}"#;
    let refused = |source: &str| {
        let files: Files = &[("app.contract", source.as_bytes()), ("app.json", app)];
        let (out, _) = run("exact check linux", files);
        let [found] = &out.findings[..] else {
            panic!("{:?}", out.findings)
        };
        let range = found.range.as_ref().expect("a place in the source");
        assert!(range.file.ends_with("app.contract"), "{range:?}");
        let repair = found.expected.clone().unwrap_or_default();
        (
            source[range.start..range.end].to_owned(),
            found.message.clone() + &repair,
        )
    };
    let (place, message) = refused(list);
    assert_eq!(place, "dropAccept");
    assert!(
        message.contains("one type of your app, such as `x-exact/card`"),
        "{message}"
    );

    let (place, message) = refused(collection);
    assert_eq!(place, "collection");
    assert!(
        message.contains("`notes`") && message.contains("button"),
        "{message}"
    );
    assert!(!message.contains("http"), "{message}");
}

#[test]
fn linux_opens_an_address_except_in_an_app_with_a_collection_or_reminders() {
    let source = r#"COLLECTION
component App:
  action help:
    openURL("https://help.example/")
  view:
    column:
      button "Help" press=help
      LIST
"#;
    let check = |head: &str, last: &str| {
        let mut source = source.replace("COLLECTION", head).replace("LIST", last);
        let mut app = br#"{"app":{"id":"org.example.help","name":"Help"}}"#.as_slice();
        if last.contains("press=clear") {
            let clear = "  action clear:\n    cancelLocal(id=\"one\")\n  view:";
            source = source.replace("  view:", clear);
            app = br#"{"app":{"id":"org.example.help","name":"Help"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#;
        }
        let files: Files = &[("app.contract", source.as_bytes()), ("app.json", app)];
        let (out, _) = run("exact check linux", files);
        (source, out)
    };
    let (_, plain) = check("", r#"text "Ask""#);
    assert_eq!(plain.exit_code, 0, "{:?}", plain.findings);
    let notes = "type Note = { id: string, title: string }\ncollection notes: Note key id origin";
    let list = r#"list virtualized=true height=96 estimated-item-height=48:
        for n in notes:
          text n.title"#;
    let reminder = "use cancelLocal from \"@exact/notifications\"";
    let cancel = "button \"Clear\" press=clear";
    for (head, last) in [(notes, list), (reminder, cancel)] {
        let (source, out) = check(head, last);
        let [found] = &out.findings[..] else {
            panic!("{:?}", out.findings)
        };
        let range = found.range.as_ref().expect("a place in the source");
        assert!(
            source[range.start..range.end].contains("openURL"),
            "{range:?}"
        );
        let repair = found.expected.as_deref().unwrap_or_default();
        assert!(repair.contains("in `href`"), "{repair}");
    }
}

#[test]
fn linux_names_the_source_of_each_style_and_property_it_refuses() {
    let styles = r#"style Plain:
  border="1px solid -exact-separator"
style Dashed:
  border="1px dashed -exact-separator"
"#;
    let note = "type Note = {\n  id: string,\n  title: string,\n}\ncollection notes: Note key id origin:\n  order (id)\n";
    let list = r#"      list virtualized=true height=200 estimated-item-height=48:
        for n in notes:
          text n.title
"#;
    let view = r#"component App:
  state on = false
  action flip:
    on = !on
  view:
    column navigationSplit=320:
      button "Flip" press=flip cursor="grab"
      box border=(on ? "1px dotted -exact-separator" : "2px solid -exact-separator"):
        text "A"
      box class=(on ? Dashed : Plain):
        text "B"
"#;
    let app = br#"{"app":{"id":"org.example.board","name":"Board"}}"#;
    for (collection, list) in [("", ""), (note, list)] {
        let source = format!("{styles}{collection}{view}{list}");
        let files: Files = &[("app.contract", source.as_bytes()), ("app.json", app)];
        let (out, _) = run("exact check linux", files);
        let refused = |reason: &str| {
            let mut found = out.findings.iter().filter(|d| d.message.contains(reason));
            let found = found.next().unwrap_or_else(|| panic!("{:?}", out.findings));
            let related = found.related.iter().map(|other| &other.range);
            let places = found.range.iter().chain(related);
            let places = places.map(|range| source[range.start..range.end].to_owned());
            places.collect::<Vec<_>>()
        };
        assert_eq!(refused("the pointer of the desktop"), ["cursor"]);
        assert_eq!(refused("Without a split route"), ["navigationSplit"]);
        // The two styles that the class chooses between, and the shorthand.
        let borders = refused("only solid borders");
        assert_eq!(borders, ["border", "border", "border"]);
    }
}

#[test]
fn linux_takes_solid_border_choices_and_words_that_ask_for_the_default() {
    let source = r#"routes nav:
  home "/"
style Thin:
  border="1px solid -exact-separator"
style Thick:
  border="2px solid -exact-label"
component App:
  state on = false
  action flip:
    on = !on
  view:
    main navigationKey=`${top(nav).id}`:
      column navigationKey=`${top(nav).id}` navigationSplit="none":
        button "Flip" press=flip cursor="pointer"
        box border=(on ? "1px solid -exact-separator" : "2px solid -exact-label") cursor=(on ? "auto" : "default"):
          text "A"
        box border=(on ? "1px solid -exact-separator" : "none"):
          text "B"
        box class=(on ? Thick : Thin):
          text "C"
        box class=(on ? Thick : none):
          text "D"
"#;
    let app = br#"{"app":{"id":"org.example.board","name":"Board"}}"#;
    let files: Files = &[("app.contract", source.as_bytes()), ("app.json", app)];
    let (out, _) = run("exact check linux", files);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}
