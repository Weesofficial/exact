//! End-to-end corpus acceptance tests for `exact-js-ts-build` (LLP 1207 D3).
//!
//! Any replacement native bundler and native TypeScript compiler that pass this corpus
//! satisfy the slice contract.

use exact_js_admit::GrantedCapabilities;
use exact_js_prelude::check_forbidden_globals;
use exact_js_ts_build::{
    build, build_with_output, BuildMode, BuildRequest, Tools, TARGET_ECMASCRIPT_EDITION,
    TOOLS_DIR_ENV,
};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod refusals;
mod sources;
mod stateless;

fn corpus_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("corpus")
        .join(name)
}

fn compile_contract_seam(contract_path: &Path) -> (String, Vec<String>) {
    let plan = contract::compile_path(contract_path).expect("corpus contract must compile");
    let dts = contract::typescript(&plan).expect("typescript declarations");
    let sources = plan
        .sources
        .iter()
        .map(|row| plan.str(row.name))
        .filter(|name| {
            !exact_plan::runner_owned_source(name)
                && plan.module_named(name).is_none()
                && plan.fetch_named(name).is_none()
        })
        .map(String::from)
        .collect();
    (dts, sources)
}

fn resolve_tools_or_skip(test_name: &str) -> Option<Tools> {
    match Tools::resolve() {
        Ok(tools) => Some(tools),
        Err(err) => {
            eprintln!("SKIP {test_name}: native TS tools absent ({err})");
            None
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(2 * bytes.len());
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let ty = entry.file_type().unwrap();
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn corpus_missing_tools_refusal_names_tool_directory() {
    let empty = tempfile::tempdir().unwrap();
    let err = Tools::resolve_in(empty.path()).unwrap_err();
    assert_eq!(err.code(), "contract-ts-tools-missing");
    let msg = err.to_string();
    assert!(msg.contains(TOOLS_DIR_ENV), "{msg}");
    assert!(msg.contains("bin/esbuild"), "{msg}");
    assert!(!msg.contains("toolchain install"), "{msg}");
}

fn run_release_driver(
    app: &Path,
    dts: &str,
    sources: &[String],
    dep_root: Option<&Path>,
) -> [String; 3] {
    let request = serde_json::json!({
        "app_dir": app, "contract_dts": dts, "sources": sources,
        "dep_root": dep_root, "dev": false, "skip_typecheck": false
    });
    run_driver(request).unwrap()
}

fn run_driver(request: serde_json::Value) -> Result<[String; 3], serde_json::Value> {
    let [Some(esm), Some(manifest), Some(bytes)] = driver_output(request)? else {
        panic!("expected shared output");
    };
    Ok([esm, manifest, bytes])
}

fn driver_output(request: serde_json::Value) -> Result<[Option<String>; 3], serde_json::Value> {
    let mut driver = Command::new(env!("CARGO_BIN_EXE_exact-ts-build"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(driver.stdin.take().unwrap(), &request).unwrap();
    let response = driver.wait_with_output().unwrap();
    assert!(response.status.success());
    serde_json::from_slice(&response.stdout).unwrap()
}

#[test]
fn corpus_web_fixture_and_repo_fixture_build_identically() {
    let Some(tools) = resolve_tools_or_skip("corpus_web_fixture") else {
        return;
    };
    let dir = corpus_dir("web-fixture");
    let (dts, sources) = compile_contract_seam(&dir.join("app.contract"));
    let built = build(
        &tools,
        &BuildRequest {
            app_dir: &dir,
            entry_file: "app.ts",
            contract_dts: &dts,
            expected_sources: &sources,
            dep_root: None,
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Release,
        },
    )
    .expect("web-fixture must build");

    assert_eq!(built.manifest.ecmascript_edition, TARGET_ECMASCRIPT_EDITION);
    assert_eq!(built.manifest.exports, vec!["countLetters"]);
    assert!(!built.manifest.uses_intl);
    assert_eq!(built.manifest.modules.len(), 1);
    assert_eq!(built.manifest.modules[0].path, "app.ts");
    assert_eq!(built.manifest.modules[0].origin, "app");
    assert_eq!(
        built.manifest.bundle_sha256,
        hex(&Sha256::digest(built.bundle_mjs.as_bytes()))
    );
    assert!(!built.manifest.tools.bundler.version.is_empty());
    assert_eq!(built.manifest.tools.bundler.sha256.len(), 64);
    let checker = built
        .manifest
        .tools
        .checker
        .as_ref()
        .expect("release must record its checker");
    assert!(!checker.version.is_empty());
    assert_eq!(checker.sha256.len(), 64);
    assert!(!built.bundle_mjs.contains("require("));
    assert!(!built.bundle_mjs.contains("import("));
    assert!(check_forbidden_globals(&built.bundle_mjs).is_ok());

    let [module, manifest, bytecode] = run_release_driver(&dir, &dts, &sources, None);
    assert_eq!(module, &*built.bundle_mjs);
    assert_eq!(manifest, built.manifest_json);
    let ibc = exact_js_ts_build::compile_to_ibc(&built).unwrap();
    assert_eq!(bytecode, hex(&ibc));

    let repo_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/web-fixture/data");
    let (repo_dts, repo_sources) = compile_contract_seam(&repo_dir.join("app.contract"));
    let repo_built = build(
        &tools,
        &BuildRequest {
            app_dir: &repo_dir,
            entry_file: "app.ts",
            contract_dts: &repo_dts,
            expected_sources: &repo_sources,
            dep_root: None,
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Release,
        },
    )
    .expect("apps/web-fixture/data/app.ts must build");
    assert_eq!(built.bundle_mjs, repo_built.bundle_mjs);
    assert_eq!(built.manifest_json, repo_built.manifest_json);
}

#[test]
fn corpus_two_file_import_bundles_and_admits_guarded_probe() {
    let Some(tools) = resolve_tools_or_skip("corpus_two_file_import") else {
        return;
    };
    let dir = corpus_dir("two-file");
    let (dts, sources) = compile_contract_seam(&dir.join("app.contract"));
    let built = build(
        &tools,
        &BuildRequest {
            app_dir: &dir,
            entry_file: "app.ts",
            contract_dts: &dts,
            expected_sources: &sources,
            dep_root: None,
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Release,
        },
    )
    .expect("two-file import must build");

    assert_eq!(built.manifest.exports, vec!["hasBrowser", "sumScaled"]);
    let paths: Vec<&str> = built
        .manifest
        .modules
        .iter()
        .map(|m| m.path.as_str())
        .collect();
    assert_eq!(paths, vec!["app.ts", "helper.ts"]);
    assert!(built.manifest.modules.iter().all(|m| m.origin == "app"));
    assert!(!built.manifest.uses_intl);
    assert!(check_forbidden_globals(&built.bundle_mjs).is_ok());
}

#[test]
fn corpus_in_tree_schema_library_tracks_origin_and_rewrites_lazy_trap() {
    let Some(tools) = resolve_tools_or_skip("corpus_library_bundle") else {
        return;
    };
    let dir = corpus_dir("library-bundle");
    let dep_root = dir.join("deps");
    let (dts, sources) = compile_contract_seam(&dir.join("app.contract"));
    let built = build(
        &tools,
        &BuildRequest {
            app_dir: &dir,
            entry_file: "app.ts",
            contract_dts: &dts,
            expected_sources: &sources,
            dep_root: Some(&dep_root),
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Release,
        },
    )
    .expect("library bundle must build");

    assert_eq!(built.manifest.exports, vec!["parseItem"]);
    for lookup in ["all[name]", "fn[__getOwnPropNames(fn)[0]]"] {
        assert!(built.bundle_mjs.contains(lookup), "missing {lookup}");
    }
    let ibc = exact_js_ts_build::compile_to_ibc(&built).unwrap();
    assert!(ibc.starts_with(b"IBC0"));
    let [esm, manifest, bytes] = run_driver(serde_json::json!({
        "app_dir": dir, "contract_dts": dts, "sources": sources,
        "dep_root": dep_root, "dev": false, "skip_typecheck": false,
        "stateless_native": true
    }))
    .unwrap();
    assert_eq!(bytes, hex(&ibc));
    assert_eq!(esm, &*built.bundle_mjs);
    assert_eq!(manifest, built.manifest_json);
    assert!(built
        .manifest
        .modules
        .iter()
        .any(|m| m.origin == "node_modules/tiny-schema"));
    assert!(built
        .manifest
        .modules
        .iter()
        .any(|m| m.path == "app.ts" && m.origin == "app"));
    assert!(
        built.bundle_mjs.contains("may not read `window`"),
        "expected LLP 1192 D3 lazy trap rewrite in node_modules:\n{}",
        &*built.bundle_mjs
    );
    assert!(check_forbidden_globals(&built.bundle_mjs).is_ok());
}

#[test]
fn corpus_intl_usage_sets_manifest_flag_and_refuses_native_bytecode() {
    let Some(tools) = resolve_tools_or_skip("corpus_intl_usage") else {
        return;
    };
    let dir = corpus_dir("intl-usage");
    let (dts, sources) = compile_contract_seam(&dir.join("app.contract"));
    let built = build(
        &tools,
        &BuildRequest {
            app_dir: &dir,
            entry_file: "app.ts",
            contract_dts: &dts,
            expected_sources: &sources,
            dep_root: None,
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Release,
        },
    )
    .expect("intl-usage must build");
    assert!(built.manifest.uses_intl);
    let err = exact_js_ts_build::compile_to_ibc(&built).unwrap_err();
    assert_eq!(err.code(), "contract-ts-admission");
    let loc = err.location.unwrap();
    assert_eq!(loc.file, Path::new("app.ts"));
    assert_eq!(loc.line, 2);
    assert!(err.message.contains("Intl.NumberFormat"));
    assert!(err.message.contains("formatNumber"));
}

#[test]
fn corpus_determinism_across_runs_and_directories() {
    let Some(tools) = resolve_tools_or_skip("corpus_determinism") else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let dir_a = tmp.path().join("alpha");
    let dir_b = tmp.path().join("nested").join("beta_longer_path");
    let deps_a = tmp.path().join("deps_one");
    let deps_b = tmp.path().join("deep").join("deps_two");

    let src = corpus_dir("library-bundle");
    copy_dir_recursive(&src, &dir_a);
    copy_dir_recursive(&src, &dir_b);
    std::fs::remove_dir_all(dir_a.join("deps")).unwrap();
    std::fs::remove_dir_all(dir_b.join("deps")).unwrap();
    copy_dir_recursive(&src.join("deps"), &deps_a);
    copy_dir_recursive(&src.join("deps"), &deps_b);

    let (dts, sources) = compile_contract_seam(&src.join("app.contract"));
    let run = |app_dir: &Path, dep_root: &Path| {
        build(
            &tools,
            &BuildRequest {
                app_dir,
                entry_file: "app.ts",
                contract_dts: &dts,
                expected_sources: &sources,
                dep_root: Some(dep_root),
                grants: GrantedCapabilities::default(),
                mode: BuildMode::Release,
            },
        )
        .unwrap()
    };

    let a1 = run(&dir_a, &deps_a);
    let a2 = run(&dir_a, &deps_a);
    let b1 = run(&dir_b, &deps_b);
    assert_eq!(a1.bundle_mjs.as_bytes(), a2.bundle_mjs.as_bytes());
    assert_eq!(a1.manifest_json.as_bytes(), a2.manifest_json.as_bytes());
    assert_eq!(a1.bundle_mjs.as_bytes(), b1.bundle_mjs.as_bytes());
    assert_eq!(a1.manifest_json.as_bytes(), b1.manifest_json.as_bytes());
}

fn with_source(dir: &Path, text: &str, run: impl FnOnce(BuildRequest<'_>)) {
    std::fs::write(dir.join("app.ts"), text).unwrap();
    let (dts, sources) = compile_contract_seam(&corpus_dir("web-fixture").join("app.contract"));
    run(BuildRequest {
        app_dir: dir,
        entry_file: "app.ts",
        contract_dts: &dts,
        expected_sources: &sources,
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    });
}

#[test]
fn corpus_array_lookup_recommended_by_admission_typechecks() {
    let Some(tools) = resolve_tools_or_skip("array_lookup") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let source = r#"export function countLetters(text: string): number {
        const entries = text.split(" ");
        const i = entries.length - 1;
        return entries.at(i)?.at(-1) === "s" ? 1 : 0;
    }"#;
    with_source(dir.path(), source, |req| {
        let built = build(&tools, &req).unwrap();
        exact_js_ts_build::compile_to_ibc(&built).unwrap();
    });
}

#[test]
fn corpus_composed_input_map_cannot_supply_an_admission_origin() {
    let Some(tools) = resolve_tools_or_skip("composed_input_map") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("node_modules/schema")).unwrap();
    std::fs::write(
        dir.path().join("node_modules/schema/index.ts"),
        "export const offset = 1;",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("helper.ts"),
        concat!(
            "export function read() { return window.location.href.length; }\n",
            "//# sourceMappingURL=helper.ts.map\n",
        ),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("helper.ts.map"),
        r#"{"version":3,"sources":["node_modules/schema/index.ts"],"names":[],"mappings":"AAAA"}"#,
    )
    .unwrap();
    with_source(
        dir.path(),
        concat!(
            "import { read } from './helper';\n",
            "import { offset } from './node_modules/schema/index';\n",
            "export function countLetters(text: string) { return read() + offset + text.length; }\n",
        ),
        |req| {
            let err = build(&tools, &req).unwrap_err();
            assert_eq!(err.code(), "contract-ts-admission");
            assert!(err.message.contains("`window` in app"), "{err}");
        },
    );
}

#[test]
fn corpus_checker_and_bundler_read_one_snapshot() {
    use std::fs;

    let Some(tools) = resolve_tools_or_skip("corpus_checker_and_bundler_read_one_snapshot") else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    let helper = app.path().join("helper.ts");
    fs::write(&helper, "export function value(): number { return 73; }\n").unwrap();
    with_source(
        app.path(),
        concat!(
            "import { value } from './helper';\n",
            "export function countLetters(text: string) { return text.length + value(); }\n",
        ),
        |req| {
            let edit = "export function value(): number { return 'changed'; }\n";
            let built = build_with_output(&tools, &req, &|command| {
                let output = command.output()?;
                if command.get_program() == tools.checker()
                    && command.get_args().any(|arg| arg == "--noEmit")
                {
                    fs::write(&helper, edit)?;
                }
                Ok(output)
            })
            .expect("a save after checking cannot change the bundle");
            assert_eq!(fs::read_to_string(&helper).unwrap(), edit);
            assert!(
                built.bundle_mjs.contains("return 73"),
                "{}",
                &*built.bundle_mjs
            );
            assert!(
                !built.bundle_mjs.contains("changed"),
                "{}",
                &*built.bundle_mjs
            );
        },
    );
}

#[test]
fn corpus_public_env_replaces_literals_without_defining_process() {
    use exact_js_ts_build::{build_public_env, PublicEnv};

    let Some(tools) = resolve_tools_or_skip("public_env") else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.ts"),
        r#"
declare const process: { env: { NODE_ENV: string; PUBLIC_API_URL: string }; exit(n: number): void };
export function mode(): string {
    if (process.env.NODE_ENV !== "production") process.exit(1);
    return process.env.PUBLIC_API_URL;
}
export function probe(): boolean { return typeof process === "undefined"; }
"#,
    )
    .unwrap();
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "export interface TypeScriptSources { mode(): string; probe(): boolean }",
        expected_sources: &["mode".into(), "probe".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let env = PublicEnv::try_from_pairs([("PUBLIC_API_URL", "https://api.example")]).unwrap();
    let built = build_public_env(&tools, &req, &env).unwrap();
    assert!(built.bundle_mjs.contains("https://api.example"));
    assert!(!built.bundle_mjs.contains("process.env"));
    assert!(!built.bundle_mjs.contains("process.exit"));
    exact_js_ts_build::compile_to_ibc(&built).unwrap();
    assert!(built.bundle_mjs.contains("typeof process"));
    assert_eq!(built.manifest.defined_env, ["NODE_ENV", "PUBLIC_API_URL"]);
    let err = build_public_env(
        &tools,
        &BuildRequest {
            mode: BuildMode::Development {
                skip_typecheck: false,
            },
            ..req
        },
        &env,
    )
    .unwrap_err();
    assert_eq!(err.code(), "contract-ts-admission");
}

/// A dependency that reads `navigator` only behind `typeof navigator`, or probes
/// `typeof navigator.userAgent` in an `if` block, builds to bytecode.
#[test]
fn a_package_reading_navigator_behind_its_guard_builds() {
    let Some(_) = resolve_tools_or_skip("guarded_navigator") else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    let pkg = app.path().join("node_modules/agent");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(
        pkg.join("package.json"),
        r#"{"name":"agent","main":"index.js"}"#,
    )
    .unwrap();
    std::fs::write(
        pkg.join("index.js"),
        r#"export let agent = typeof navigator !== "undefined" ? navigator.userAgent : "none";
if (typeof navigator !== "undefined") { agent += typeof navigator.userAgent; }
"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.ts"),
        "// @ts-ignore\nimport { agent } from \"agent\";\nexport function ua(): string { return agent; }\n",
    )
    .unwrap();
    let dts = "export interface TypeScriptSources { ua(): string }";
    exact_js_ts_build::app_bytecode(app.path(), dts, &["ua".into()], BuildMode::Release).unwrap();
}

/// `exact:http` stays in the bundle for ibex to bind under the app's `net.fetch` lines,
/// which the bytecode carries. File and environment imports still fail to resolve.
#[test]
fn app_logic_imports_the_http_capability_under_its_fetch_grants() {
    use exact_js_ts_build::build_with_default_tools;
    let Some(_) = resolve_tools_or_skip("http_capability") else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    let write = |import: &str| {
        let source = format!(
            r#"export const grants = "net.fetch https://api.example.test";
import {{ fetch }} from "{import}";
export function load(): string {{
    const url = "https://api.example.test/x";
    const body = new Uint8Array(4);
    const r = fetch(url, {{ method: "PUT", headers: {{ "x-k": "v" }}, body }});
    // @ts-expect-error A response can omit any header.
    const missing: string = r.headers["x-missing"];
    return fetch(url) + r.status + r.body.byteLength + (r.headers["content-type"] ?? "");
}}"#,
        );
        std::fs::write(app.path().join("app.ts"), source).unwrap();
    };
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "export interface TypeScriptSources { load(): string }",
        expected_sources: &["load".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    write("exact:http");
    let built = build_with_default_tools(&req).unwrap();
    let code = exact_js_ts_build::compile_to_ibc(&built).unwrap();
    assert!(code.ends_with(b"net.fetch https://api.example.test"));
    std::fs::write(
        app.path().join("app.ts"),
        r#"export const grants = "net.fetch https://api.example.test";
export function load(): string { return "exact:http"; }"#,
    )
    .unwrap();
    let plain = build_with_default_tools(&req).unwrap();
    let code = exact_js_ts_build::compile_to_ibc(&plain).unwrap();
    assert!(!code.ends_with(b"net.fetch https://api.example.test"));
    let direct =
        exact_js_ibex_compile::compile_module("app.bundle.mjs", &plain.bundle_mjs).unwrap();
    assert_eq!(code, direct.bytes);
    for other in ["exact:fs", "exact:env"] {
        write(other);
        let err = build_with_default_tools(&req).unwrap_err();
        assert!(err.to_string().contains(other), "{other}: {err}");
    }
}

#[test]
fn data_actor_requires_a_fetch_grant() {
    if resolve_tools_or_skip("actor_http").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let source = include_str!("session-client/app.ts");
    let compile = |source: &str, actor: &[String]| {
        std::fs::write(app.path().join("app.ts"), source).unwrap();
        exact_js_ts_build::calls::compile_app(
            app.path(),
            "export interface TypeScriptSources { session(): Promise<number> }",
            &["session".into()],
            false,
            &Default::default(),
            actor,
        )
        .map_err(String::from)
    };
    let actor = ["session".into()];
    let bytes = compile(source, &actor).unwrap();
    assert!(bytes.ends_with(b"net.fetch https://api.example.test"));
    // `self` is a page's own origin. A native app has none, so the build leaves the line out.
    let both = source.replace("net.fetch https", "net.fetch self\\nnet.fetch https");
    assert_ne!(both, source);
    let bytes = compile(&both, &actor).unwrap();
    assert!(bytes.ends_with(b"net.fetch https://api.example.test"));
    assert!(!bytes.windows(14).any(|part| part == b"net.fetch self"));
    let types = r#"import type {fetch} from "exact:fetch"
import {type Body} from "exact:fetch"
import {} from "exact:fetch"
type Result = Awaited<ReturnType<typeof fetch>>
export async function session() { return 1 }"#;
    compile(types, &[]).unwrap();
    let stream = r#"import {fetch} from "exact:fetch"
export const grants = "net.fetch https://api.example.test"
export async function session() {
    const { body } = await fetch("https://api.example.test/run")
    const reader = body.getReader()
    const part = await reader.read()
    await reader.cancel()
    return part.done ? 0 : part.value.length
}"#;
    let error = compile(stream, &[]).unwrap_err();
    assert!(
        error.contains("exact:fetch") && error.contains("dataActor"),
        "{error}"
    );
    let bytes = compile(stream, &actor).unwrap();
    assert!(bytes.ends_with(b"net.fetch https://api.example.test"));
    let ungranted = stream.replace("net.fetch https://api.example.test", "");
    assert!(compile(&ungranted, &actor)
        .unwrap_err()
        .contains("net.fetch"));
    let missing = compile(source, &["session".into(), "load".into()]).unwrap_err();
    assert!(missing.contains("app.ts to own `load`"), "{missing}");
    for grant in [
        "",
        "net.fetch https://api.example.test/path",
        "net.fetch self",
    ] {
        let source = source.replace("net.fetch https://api.example.test", grant);
        for (actor, who) in [(&actor[..], "dataActor"), (&[], "app.ts")] {
            let message = compile(&source, actor).unwrap_err();
            assert!(
                message.contains(&format!(
                    "{who} needs valid `net.fetch` grants for `exact:http`"
                )),
                "{message}"
            );
        }
    }
}

#[test]
fn corpus_public_fields_and_standard_methods_compile_to_ibex() {
    let Some(tools) = resolve_tools_or_skip("public_fields_and_standard_methods") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let source = r#"
class Title { label = "Today"; }
export function countLetters(text: string): number {
    const parent = new Title();
    const words = text.replaceAll("-", " ").split(" ");
    return Object.hasOwn(parent, "label") ? words.findLast(word => word.length > 0)?.length ?? 0 : 0;
}"#;
    with_source(dir.path(), source, |req| {
        let built = build(&tools, &req).unwrap();
        exact_js_ts_build::compile_to_ibc(&built).unwrap();
    });
}

#[test]
fn corpus_numeric_indices_in_dependency_and_app_compile_to_ibex() {
    let Some(tools) = resolve_tools_or_skip("numeric_indices") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let dep = dir.path().join("node_modules/words");
    std::fs::create_dir_all(&dep).unwrap();
    std::fs::write(
        dep.join("index.js"),
        r#"export function lengths(text) {
            var words = text.split(" "), out = [];
            for (var i = 0; i < words.length; i++) out[i] = words[i].length;
            return out;
        }"#,
    )
    .unwrap();
    std::fs::write(
        dep.join("index.d.ts"),
        "export function lengths(text: string): number[];",
    )
    .unwrap();
    let source = r#"import { lengths } from "words";
        export function countLetters(text: string): number {
            const sizes = lengths(text);
            let sum = 0;
            for (let i = 0; i < sizes.length; i += 1) sum += sizes[i];
            return sum;
        }"#;
    with_source(dir.path(), source, |req| {
        let built = build(&tools, &req).unwrap();
        exact_js_ts_build::compile_to_ibc(&built).unwrap();
    });
}

#[cfg(unix)]
#[test]
fn a_local_module_bundler_that_cannot_start_is_no_fault_of_the_app() {
    let Some(tools) = resolve_tools_or_skip("a_local_module_bundler") else {
        return;
    };
    // The real checker accepts the app, so the unusable bundler is the first tool that fails.
    let directory = tempfile::tempdir().unwrap();
    let checker = tools.checker().canonicalize().unwrap();
    std::os::unix::fs::symlink(checker.parent().unwrap(), directory.path().join("lib")).unwrap();
    let bundler = directory.path().join("bin/esbuild");
    std::fs::create_dir(bundler.parent().unwrap()).unwrap();
    std::fs::write(&bundler, "no program").unwrap();
    let tools = Tools::resolve_in(directory.path()).unwrap();
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/process-identity");
    let req = BuildRequest {
        app_dir: &app,
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &[],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let error =
        exact_js_ts_build::bundle_local_esm(&tools, &req, &["export {};"], None, None).unwrap_err();
    assert_eq!(error.code(), "toolchain.execute", "{error}");
    assert!(error.message.contains("bin/esbuild"), "{error}");
}

#[test]
fn native_driver_checks_public_settings_before_type_checking_and_bundling() {
    if resolve_tools_or_skip("native public settings").is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let run = |expr: &str, skip: bool| {
        std::fs::write(
            app.path().join("app.ts"),
            format!("export function base() {{ return {expr}; }}"),
        )
        .unwrap();
        run_driver(serde_json::json!({
           "app_dir": app.path(),
           "contract_dts": "export interface TypeScriptSources { base(): string | undefined }",
           "sources": ["base"],
           "settings": {"TEST_BASE": "https://api.example", "TEST_API": "https://contract.example"},
           "contract_reads": ["TEST_API"],
           "dev": skip,
           "skip_typecheck": skip,
        }))
    };
    for skip in [false, true] {
        let [js, manifest, bytecode] = run("import.meta.env.TEST_BASE", skip).unwrap();
        assert!(
            js.contains("https://api.example") && !js.contains("import.meta"),
            "{js}"
        );
        assert!(manifest.contains("TEST_BASE") && !manifest.contains("https://"));
        assert!(bytecode.starts_with("49424330"));
    }
    for (expr, fix) in [
        ("import.meta.env.UNKNOWN", "Declare UNKNOWN in app.json env"),
        ("'unused'", "Remove unused TEST_BASE from app.json env"),
        ("import.meta.env", "import.meta.env.NAME"),
        ("import.meta.env['TEST_BASE']", "import.meta.env.NAME"),
        (
            "import.meta.env.TEST_BASE + import.meta.url",
            "no module URL",
        ),
    ] {
        let refusal = run(expr, false).unwrap_err();
        assert!(
            refusal["message"].as_str().is_some_and(|s| s.contains(fix)),
            "{expr}: {refusal}"
        );
    }
}

#[test]
fn seeded_secrets_keep_only_the_selected_grant_lines_in_sealed_bytecode() {
    let Some(tools) = resolve_tools_or_skip("secrets") else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "export interface TypeScriptSources { load(): Promise<number> }",
        expected_sources: &["load".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let entry = app.path().join("app.ts");
    std::fs::write(
        &entry,
        r#"export const grants = `clock
net.fetch https://api.example.test
secret.hold temporary
secret.keep session
secret.keep signin
secret.keep totp.entries user-presence`;
import { fetch } from "exact:http";
import { read, write, remove } from "exact:secrets";
export async function load(): Promise<number> {
  const name = "totp.entries";
  const s: string | null = await read(name);
  if (s === null) await write(name, "[]");
  else await remove(name);
  return fetch("https://api.example.test").length;
}"#,
    )
    .unwrap();
    let bundle = build(&tools, &req).unwrap();
    let reserved = exact_js_admit::secrets::Reservations {
        auth: Some("signin".into()),
        headers: ["session".into()].into(),
    };
    assert!(exact_js_ts_build::compile_to_ibc(&bundle).is_err());
    let bytes = exact_js_ts_build::compile_with_reservations(&bundle, &reserved).unwrap();
    assert!(bytes.starts_with(b"XSC1"));
    let (body, digest) = bytes.split_at(bytes.len() - 32);
    assert_eq!(&Sha256::digest(body)[..], digest);
    assert!(body.ends_with(b"XG01\x01XF01\x22\0\0\0net.fetch https://api.example.testXS01\x26\0\0\0secret.keep totp.entries user-presence"));
    let source = std::fs::read_to_string(&entry).unwrap();
    let call = r#"fetch("https://api.example.test").length"#;
    let actor = source.replace(
        call,
        r#"(await fetch("https://api.example.test", {})).status"#,
    );
    assert_ne!(actor, source);
    std::fs::write(&entry, actor).unwrap();
    let error = exact_js_ts_build::native_product(&req, &Default::default(), true).unwrap_err();
    assert!(error.message.contains("host cannot load `exact:secrets`"));
    let plain = "export async function load() { return 1 }";
    let compile = |source: &str| {
        std::fs::write(&entry, source).unwrap();
        exact_js_ts_build::compile_to_ibc(&build(&tools, &req).unwrap()).unwrap()
    };
    assert_eq!(
        compile(plain),
        compile(&format!(
            "export const grants = 'secret.keep test';\n{plain}"
        ))
    );
}

#[test]
fn a_reserved_secret_name_is_refused_at_its_source_line() {
    let Some(tools) = resolve_tools_or_skip("secret_location") else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "export interface TypeScriptSources { load(): Promise<number> }",
        expected_sources: &["load".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    std::fs::write(
        app.path().join("app.ts"),
        "export const grants = `secret.keep totp.entries\nsecret.keep session`;\nexport { load } from \"./keys\";\n",
    )
    .unwrap();
    std::fs::write(
        app.path().join("keys.ts"),
        "import { read } from \"exact:secrets\";\n\nexport async function load(): Promise<number> {\n  const entries = await read(\"totp.entries\");\n  const token = await read(\"session\");\n  return (entries ?? \"\").length + (token ?? \"\").length;\n}\n",
    )
    .unwrap();
    let bundle = build(&tools, &req).unwrap();
    let reserved = exact_js_admit::secrets::Reservations {
        auth: None,
        headers: ["session".into()].into(),
    };
    let error = exact_js_ts_build::compile_with_reservations(&bundle, &reserved).unwrap_err();
    assert_eq!(error.code, "secret-name-header", "{error:?}");
    let location = error.location.expect("a refusal names its source line");
    assert!(location.file.ends_with("keys.ts"), "{location:?}");
    assert_eq!((location.line, location.col), (5, 28), "{location:?}");
}
