//! Build Exact's small caller-owned Hermes shim and trusted prelude.
//!
//! Ibex owns its JSI adapter and compiled binding scripts. `hermes-lean-sys`
//! owns the matching headers, compiler, archive selection, and native link
//! lines; this build script consumes only the metadata those crates export.

mod engine_os;
mod engine_receipt;
mod package_tool;

use engine_os::ENGINE_OS;
use package_tool::package_tool;
use std::env;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(exact_js_engine)");
    println!("cargo:rustc-check-cfg=cfg(exact_js_intl)");
    println!("cargo:rustc-check-cfg=cfg(exact_js_oom)");
    for name in ["BUN", "EXACT_JS_ENGINE", "EXACT_ROLLDOWN"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    for source in [
        "package_tool.rs",
        "engine_os.rs",
        "engine_receipt.rs",
        "src/shim.cc",
        "src/console.js",
        "src/launch.js",
        "src/pure.js",
        "src/standard.js",
        "src/streams.js",
        "src/binary.js",
        "src/time.js",
        "src/crypto.js",
        "src/blob.js",
        "src/module-work.js",
        "src/fetch.js",
        "src/auth.js",
        "src/store.js",
        "src/storage.js",
        "src/reply.js",
        "src/errors.js",
        "src/prelude.js",
        "src/process.js",
        "src/intl.js",
        "tests/fixtures/harden-probe.js",
        // (imported by `pure.ts`, which the loop below names)
        "tests/fixtures/pure-streams.ts",
        "../packages/oauth/index.ts",
    ] {
        println!("cargo:rerun-if-changed={source}");
    }

    if env::var("EXACT_JS_ENGINE").as_deref() == Ok("stub") {
        println!("cargo:warning=exact-js: EXACT_JS_ENGINE=stub; the executor refuses to load");
        return;
    }

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if !ENGINE_OS.contains(&target_os.as_str()) {
        return;
    }

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let ibex = manifest.join("../vendor/ibex/crates/ibex2");
    let headers = required_path("DEP_HERMES_LEAN_INCLUDE_DIR");
    let hermesc = required_path("DEP_HERMES_LEAN_HERMESC_PATH");
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    let mut shim = cc::Build::new();
    if target_os == "macos" {
        // An inherited SDKROOT from an Apple cross-build must not turn this
        // host-side shim into an iOS input.
        let sdk = Command::new("xcrun")
            .args(["--sdk", "macosx", "--show-sdk-path"])
            .output()
            .expect("macOS SDK");
        assert!(sdk.status.success(), "macOS SDK unavailable");
        shim.flag("-isysroot")
            .flag(String::from_utf8(sdk.stdout).expect("SDK path").trim());
    }
    // The shim is compiled against ibex2's headers: a vendored Ibex bump
    // that changes a struct the shim fills (`InstallOptions`) must compile
    // it again, or ibex2 reads the new layout from the old one's bytes.
    println!("cargo:rerun-if-changed={}", ibex.join("include").display());
    shim.cpp(true)
        .file("src/shim.cc")
        .include(ibex.join("include"))
        .include(headers)
        .std("c++17");
    if target_os == "windows" {
        shim.static_crt(false)
            .flag("/EHsc")
            .define("NOMINMAX", None)
            .define("_ITERATOR_DEBUG_LEVEL", "0");
    } else if target_os != "linux" {
        shim.flag("-stdlib=libc++");
    }
    if matches!(target_os.as_str(), "linux" | "windows")
        || (target_os == "android"
            && env::var("DEP_HERMES_LEAN_ANDROID_INTL").as_deref() == Ok("1"))
    {
        shim.define("EXACT_JS_INTL", None);
        println!("cargo:rustc-cfg=exact_js_intl");
    }
    let engine = required_path("DEP_HERMES_LEAN_ENGINE_DIR");
    let receipt = engine.join("hermes-input-receipt.json");
    println!("cargo:rerun-if-changed={}", receipt.display());
    let bytes = std::fs::read(&receipt).ok();
    let oom = engine_receipt::oom_enabled(bytes.as_deref(), &engine)
        .unwrap_or_else(|error| panic!("exact-js: {}: {error}", receipt.display()));
    if oom {
        shim.define("EXACT_JS_OOM", None);
        println!("cargo:rustc-cfg=exact_js_oom");
    }
    shim.compile("exact_js_shim");
    println!("cargo:rustc-cfg=exact_js_engine");

    // The bake's flags (`compile_bytecode`, js/bake/src/lib.rs).
    let compile = |script: &Path, bytecode: &Path| {
        let status = Command::new(&hermesc)
            .args([
                "-O",
                "-emit-async-break-check",
                "-Xes6-block-scoping",
                "-emit-binary",
                "-out",
            ])
            .arg(bytecode)
            .arg(script)
            .status()
            .unwrap_or_else(|error| panic!("exact-js: cannot run {}: {error}", hermesc.display()));
        assert!(
            status.success(),
            "exact-js: hermesc failed on {}",
            script.display()
        );
    };

    // Ibex's abort binding captures its exception reporter at installation:
    // console.js's `reportError`, the runtime's line.
    compile(&manifest.join("src/console.js"), &out.join("console.hbc"));

    // Ibex installs PURE | CRYPTO | ABORT before Exact's trusted policy
    // and data-seam layers; application bytecode follows after
    // Adapter::capture_intrinsics() and Adapter::harden(). The web's module
    // realm evaluates binary.js and then the prelude's scripts, time.js
    // through prelude.js, in this order (host/web-js/glue.mjs `MODULE_PRELUDE`).
    let prelude = [
        "src/pure.js",
        "src/launch.js",
        "src/standard.js",
        "src/streams.js",
        "src/binary.js",
        "src/time.js",
        "src/crypto.js",
        "src/blob.js",
        "src/module-work.js",
        "src/fetch.js",
        "src/auth.js",
        "src/store.js",
        "src/storage.js",
        "src/reply.js",
        "src/errors.js",
        "src/prelude.js",
        "src/process.js",
        // Last: it deletes console.js's hand-offs to the files above.
        "src/intl.js",
    ]
    .iter()
    .map(|source| std::fs::read_to_string(manifest.join(source)).expect("prelude source"))
    .collect::<Vec<_>>()
    .join("\n");
    let prelude = if target_os == "windows" {
        "globalThis.__exact_windows_storage = true;\n".to_owned() + &prelude
    } else {
        prelude
    };
    // The hosts that start programs for data code (LLP 1133.007 §8):
    // `js/src/process.js` binds `@exact/child-process` to them, and every
    // other target answers NotSupportedError.
    let prelude = if matches!(target_os.as_str(), "macos" | "linux") {
        format!("globalThis.__exact_process_host = \"{target_os}\";\n{prelude}")
    } else {
        prelude
    };
    let leaked_abort_hooks =
        prelude.replacen("  delete global.__exact_ibex2_abort_hooks;\n", "", 1);
    assert_ne!(
        leaked_abort_hooks, prelude,
        "the abort-hook reachability fixture must omit the handoff delete"
    );
    let prelude_path = out.join("prelude.js");
    std::fs::write(&prelude_path, &prelude).expect("write combined prelude");
    compile(&prelude_path, &out.join("prelude.hbc"));
    let adoption_probe = prelude.replacen(
        "p.module = true;",
        "p.module = true; global.exact.adoptOom();",
        1,
    );
    assert_ne!(
        adoption_probe, prelude,
        "the adoption probe must run at the adopt seam"
    );
    let adoption_path = out.join("prelude-with-adoption-probe.js");
    std::fs::write(&adoption_path, adoption_probe).expect("write adoption probe prelude");
    compile(&adoption_path, &out.join("prelude-with-adoption-probe.hbc"));
    let leaked_path = out.join("prelude-with-abort-hook.js");
    std::fs::write(&leaked_path, leaked_abort_hooks).expect("write abort-hook fixture prelude");
    compile(&leaked_path, &out.join("prelude-with-abort-hook.hbc"));
    // The hooks published behind a Proxy whose `get` trap hides them: only a
    // descriptor read finds them.
    let hidden_abort_hooks = prelude.replacen(
        "  delete global.__exact_ibex2_abort_hooks;\n",
        "  global.__exact_hidden_hooks = new Proxy({ hooks: global.__exact_ibex2_abort_hooks }, { get: function () { return undefined; } });\n  delete global.__exact_ibex2_abort_hooks;\n",
        1,
    );
    let hidden_path = out.join("prelude-with-hidden-abort-hook.js");
    std::fs::write(&hidden_path, hidden_abort_hooks)
        .expect("write hidden abort-hook fixture prelude");
    compile(
        &hidden_path,
        &out.join("prelude-with-hidden-abort-hook.hbc"),
    );
    let probe = std::fs::read_to_string(manifest.join("tests/fixtures/harden-probe.js"))
        .expect("harden probe fixture");
    let probe_path = out.join("prelude-with-harden-probe.js");
    std::fs::write(&probe_path, prelude.clone() + "\n" + &probe)
        .expect("write harden probe prelude");
    compile(&probe_path, &out.join("prelude-with-harden-probe.hbc"));

    let rolldown = env::var("EXACT_ROLLDOWN")
        .map(PathBuf::from)
        .unwrap_or_else(|_| package_tool(&manifest.join(".."), "rolldown"));
    assert!(
        rolldown.is_file(),
        "exact-js: rolldown not found at {} (run `bun install`, or set EXACT_ROLLDOWN)",
        rolldown.display()
    );
    // The fixtures bundle as an app's data module does: `async` lowered and
    // stepped by the answer-context helper (LLP 1133.002 D14).
    let bake = manifest.join("bake/src/typescript.mjs");
    println!("cargo:rerun-if-changed={}", bake.display());
    for name in [
        "caltrain",
        "castle",
        "entropy",
        "ecdsa",
        "inputs",
        "ambient-init",
        "storage",
        "pure",
        "spin",
        "shared-load",
        "liveness",
        "overlay",
        "overlay-none",
        "overlay-some",
        "overlay-odd",
        "overlay-throws",
        "overlay-getter",
        "socket",
        "listen",
        "mapper",
        "process",
        "heap",
        "oom",
        "snapshot",
        "context",
        "canvas-capture",
        "network",
        "walk",
        "presence",
        "timers",
        "outlive",
        "kept-json",
        "nul-byte",
        "runtime-lines",
        "native-init",
        "error-events",
        "error-events-load",
        "llp1195",
        "share-ack",
    ] {
        let source = manifest.join(format!("tests/fixtures/{name}.ts"));
        println!("cargo:rerun-if-changed={}", source.display());
        let script = out.join(format!("{name}.js"));
        let config = out.join(format!("{name}.bundle.mjs"));
        std::fs::write(
            &config,
            format!(
                "import {{ asyncContext, bundleOptions, lowered }} from {:?};\n\
                 export default {{ input: {:?}, output: {{ format: 'iife', file: {:?} }},\n\
                 transform: {{ ...bundleOptions.transform, ...lowered }}, plugins: [asyncContext()] }};\n",
                bake.to_str().expect("a UTF-8 path"),
                source.to_str().expect("a UTF-8 path"),
                script.to_str().expect("a UTF-8 path"),
            ),
        )
        .expect("write the fixture bundle config");
        let mut header = [0; 128];
        let len = std::fs::File::open(&rolldown)
            .and_then(|mut file| file.read(&mut header))
            .unwrap_or(0);
        let shebang = String::from_utf8_lossy(&header[..len]);
        let javascript = shebang.lines().next().is_some_and(|line| {
            line.starts_with("#!")
                && line
                    .split_whitespace()
                    .any(|word| matches!(word.rsplit('/').next(), Some("node" | "bun")))
        });
        let mut bundler = if javascript {
            let mut command = Command::new(env::var_os("BUN").unwrap_or_else(|| "bun".into()));
            command.arg(&rolldown);
            command
        } else {
            Command::new(&rolldown)
        };
        let program = bundler.get_program().to_owned();
        let status = bundler
            .arg("--config")
            .arg(&config)
            .args(["--configLoader", "native"])
            .status()
            .unwrap_or_else(|error| {
                panic!(
                    "exact-js: cannot run {} for {}: {error}",
                    Path::new(&program).display(),
                    rolldown.display()
                )
            });
        assert!(
            status.success(),
            "exact-js: rolldown failed on {}",
            source.display()
        );
        compile(&script, &out.join(format!("{name}.hbc")));
    }
}

fn required_path(name: &str) -> PathBuf {
    PathBuf::from(
        env::var(name).unwrap_or_else(|_| panic!("{name} was not exported by hermes-lean-sys")),
    )
}
