//! The Beta Slice 1 Android adapters compile against the slice interfaces
//! `generate_kotlin` emits from each package's schema and the runtime types in
//! `modules/android-runtime` (LLP 1172.008 E3).
//!
//! All four adapters, their generated interfaces and the runtime are compiled together
//! by the Kotlin compiler, against the Android platform library and AndroidX core. The
//! tools are found from `EXACT_KOTLIN_LIB` (a directory holding
//! `kotlin-compiler-embeddable-*.jar` and its runtime jars, else the newest Gradle
//! distribution's `lib`), `ANDROID_HOME` (else `Library/Android/sdk` in the home
//! directory), the Gradle cache's newest `androidx.core:core` archive and
//! `org.jspecify:jspecify` jar, and `JAVA_HOME` (else Homebrew's OpenJDK 17).
//!
//! The adapters' Kotlin unit tests (`android/test/*.kt`) are compiled the same way and
//! run with JUnit under Robolectric 4.17 from the Gradle cache.
#![forbid(unsafe_code)]

#[path = "betapkg_s1/artifact.rs"]
mod artifact;

use artifact::reported_artifact;
use exact_module_schema::codegen::generate_kotlin;
use exact_module_schema::{
    ContentionPolicy, ExecutionAffinity, ModuleSchema, OperationDecl, TypeRef,
};
use std::path::{Path, PathBuf};
use std::process::Command;

struct AndroidAdapter {
    dir: &'static str,
    slice: &'static str,
    kotlin: &'static str,
    schema: fn() -> ModuleSchema,
}

const ADAPTERS: &[AndroidAdapter] = &[
    AndroidAdapter {
        dir: "device",
        slice: "core",
        kotlin: "android/ExactDevice.kt",
        schema: exact_pkg_device::schema,
    },
    AndroidAdapter {
        dir: "clipboard",
        slice: "core",
        kotlin: "android/ExactClipboard.kt",
        schema: exact_pkg_clipboard::schema,
    },
    AndroidAdapter {
        dir: "keyboard",
        slice: "core",
        kotlin: "android/ExactKeyboard.kt",
        schema: exact_pkg_keyboard::schema,
    },
    AndroidAdapter {
        dir: "local-server",
        slice: "loopback",
        kotlin: "android/ExactLocalServer.kt",
        schema: exact_pkg_local_server::schema,
    },
];

fn modules_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("modules/")
        .to_path_buf()
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME"))
}

/// Entries of `dir`, sorted by name; none when it cannot be read.
fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    found.sort();
    found
}

fn name_of(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

/// The `lib` directory of a Kotlin compiler: `EXACT_KOTLIN_LIB`, else the Gradle
/// distribution with the newest `kotlin-compiler-embeddable` jar.
fn kotlin_lib() -> PathBuf {
    if let Some(dir) = std::env::var_os("EXACT_KOTLIN_LIB") {
        return PathBuf::from(dir);
    }
    let mut libs = Vec::new();
    for dist in entries(&home().join(".gradle/wrapper/dists")) {
        for hash in entries(&dist) {
            for root in entries(&hash) {
                let lib = root.join("lib");
                if let Some(jar) = entries(&lib)
                    .into_iter()
                    .find(|p| name_of(p).starts_with("kotlin-compiler-embeddable-"))
                {
                    libs.push((name_of(&jar).to_string(), lib));
                }
            }
        }
    }
    libs.sort();
    libs.pop()
        .map(|(_, lib)| lib)
        .expect("no Kotlin compiler: set EXACT_KOTLIN_LIB")
}

/// The jar in `lib` whose name starts with `prefix` and continues with a version.
fn jar(lib: &Path, prefix: &str) -> PathBuf {
    entries(lib)
        .into_iter()
        .find(|p| {
            let name = name_of(p);
            name.ends_with(".jar")
                && name
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        })
        .unwrap_or_else(|| panic!("{prefix}*.jar not in {}", lib.display()))
}

fn android_jar() -> PathBuf {
    let sdk = std::env::var_os("ANDROID_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join("Library/Android/sdk"));
    let mut platforms: Vec<(u32, PathBuf)> = entries(&sdk.join("platforms"))
        .into_iter()
        .filter_map(|p| {
            let level = name_of(&p).strip_prefix("android-")?.parse().ok()?;
            Some((level, p.join("android.jar")))
        })
        .filter(|(_, jar)| jar.is_file())
        .collect();
    platforms.sort();
    platforms
        .pop()
        .map(|(_, jar)| jar)
        .expect("no Android platform: set ANDROID_HOME")
}

/// The newest version of `group:artifact` in the Gradle cache, as a file ending `ext`.
fn cached(group: &str, artifact: &str, ext: &str) -> PathBuf {
    find_cached(group, artifact, ext)
        .unwrap_or_else(|| panic!("no {group}:{artifact} {ext} in the Gradle cache"))
}

fn find_cached(group: &str, artifact: &str, ext: &str) -> Option<PathBuf> {
    let versions = home()
        .join(".gradle/caches/modules-2/files-2.1")
        .join(group)
        .join(artifact);
    let mut found: Vec<(Vec<u32>, PathBuf)> = Vec::new();
    for version in entries(&versions) {
        let key: Vec<u32> = name_of(&version)
            .split('.')
            .filter_map(|n| n.parse().ok())
            .collect();
        let file = format!("{artifact}-{}{ext}", name_of(&version));
        for hash in entries(&version) {
            if hash.join(&file).is_file() {
                found.push((key.clone(), hash.join(&file)));
            }
        }
    }
    found.sort();
    found.pop().map(|(_, path)| path)
}

/// The newest `androidx.core:core` archive's classes, extracted into `out`.
fn androidx_core(out: &Path) -> PathBuf {
    library("androidx.core", "core", out)
}

/// The newest cached `group:artifact`: its jar, or its archive's classes extracted into
/// `out`.
fn library(group: &str, artifact: &str, out: &Path) -> PathBuf {
    if let Some(jar) = find_cached(group, artifact, ".jar") {
        return jar;
    }
    let aar = cached(group, artifact, ".aar");
    let classes = out.join(format!("{artifact}.jar"));
    let extracted = Command::new("unzip")
        .arg("-p")
        .arg(&aar)
        .arg("classes.jar")
        .output()
        .expect("unzip");
    assert!(extracted.status.success(), "unzip {}", aar.display());
    std::fs::write(&classes, extracted.stdout).unwrap();
    classes
}

fn java() -> PathBuf {
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        return PathBuf::from(home).join("bin/java");
    }
    [
        "/opt/homebrew/opt/openjdk@17/bin/java",
        "/opt/homebrew/opt/openjdk/bin/java",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
    .unwrap_or_else(|| PathBuf::from("java"))
}

fn join_paths(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| p.to_str().unwrap())
        .collect::<Vec<_>>()
        .join(":")
}

/// Compiles every adapter with the interfaces generated from `schema_of` and the runtime
/// in one Kotlin compilation; the compiler's report when it refuses.
fn compile_adapters(
    out: &Path,
    schema_of: fn(&AndroidAdapter) -> ModuleSchema,
) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(out);
    std::fs::create_dir_all(out).unwrap();
    let mut sources = vec![modules_root().join("android-runtime/ExactModules.kt")];
    sources.push(modules_root().join("packages/clipboard/android/ClipboardText.kt"));
    for adapter in ADAPTERS {
        let generated = generate_kotlin(&schema_of(adapter), adapter.slice).unwrap();
        let stub = out.join(format!(
            "{}-{}",
            adapter.dir,
            name_of(Path::new(&generated.relative_path))
        ));
        std::fs::write(&stub, generated.content).unwrap();
        sources.push(stub);
        sources.push(
            modules_root()
                .join("packages")
                .join(adapter.dir)
                .join(adapter.kotlin),
        );
    }
    let lib = kotlin_lib();
    let compiler = [
        "kotlin-compiler-embeddable-",
        "kotlin-stdlib-",
        "kotlin-script-runtime-",
        "kotlin-reflect-",
        "kotlin-daemon-embeddable-",
        "kotlinx-coroutines-core-jvm-",
        "annotations-",
    ]
    .map(|prefix| jar(&lib, prefix));
    let classpath = [
        jar(&lib, "kotlin-stdlib-"),
        jar(&lib, "kotlinx-coroutines-core-jvm-"),
        android_jar(),
        androidx_core(out),
        cached("org.jspecify", "jspecify", ".jar"),
    ];
    let result = Command::new(java())
        .arg("-cp")
        .arg(join_paths(&compiler))
        .arg("org.jetbrains.kotlin.cli.jvm.K2JVMCompiler")
        .args(["-no-stdlib", "-no-reflect", "-jvm-target", "17", "-Werror"])
        .arg("-classpath")
        .arg(join_paths(&classpath))
        .arg("-d")
        .arg(out.join("classes"))
        .args(&sources)
        .output()
        .expect("java");
    if result.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        ))
    }
}

fn scratch(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

#[test]
#[ignore = "needs a JDK, a Kotlin compiler, the Android platform library and AndroidX core"]
fn kotlin_adapters_compile_against_generated_interfaces_and_the_runtime() {
    let out = scratch("betapkg-s1-kotlin");
    let verdict = compile_adapters(&out, |adapter| (adapter.schema)());
    let _ = std::fs::remove_dir_all(&out);
    verdict.unwrap();
    println!("{} Kotlin adapters compiled with -Werror", ADAPTERS.len());
}

/// Seed: a schema operation no adapter implements fails the same compilation, for
/// every adapter.
#[test]
#[ignore = "needs a JDK, a Kotlin compiler, the Android platform library and AndroidX core"]
fn seeded_unimplemented_operation_fails_kotlin_compilation() {
    let out = scratch("betapkg-s1-kotlin-seeded");
    let verdict = compile_adapters(&out, |adapter| {
        let mut schema = (adapter.schema)();
        schema.operations.push(OperationDecl {
            name: "seededUnimplemented".into(),
            slice: adapter.slice.into(),
            affinity: ExecutionAffinity::Pool,
            sync_from_owner: false,
            args: vec![],
            result: TypeRef::Bool,
            errors: vec![],
            resources: vec![],
            coordinators: vec![],
            contention: ContentionPolicy::Queue,
            retain_lease_across_callbacks: false,
            callbacks: vec![],
            durable: None,
            grants: vec![],
            requires_user_activation: false,
            requires_foreground: false,
            doc: "An operation no adapter implements.".into(),
        });
        schema
    });
    let _ = std::fs::remove_dir_all(&out);
    let err = verdict.unwrap_err();
    let refused: Vec<&str> = ADAPTERS
        .iter()
        .map(|a| name_of(Path::new(a.kotlin)))
        .filter(|file| {
            let lines: Vec<&str> = err.lines().collect();
            lines.windows(2).any(|pair| {
                pair[0].contains(file)
                    && pair[0].contains("does not implement abstract member")
                    && pair[1].contains("seededUnimplemented")
            })
        })
        .collect();
    println!("refused: {refused:?}");
    assert_eq!(refused.len(), ADAPTERS.len(), "{err}");
}

/// A Kotlin unit test of one adapter, run under Robolectric.
struct KotlinTest {
    dir: &'static str,
    test: &'static str,
    class: &'static str,
}

const KOTLIN_TESTS: &[KotlinTest] = &[
    KotlinTest {
        dir: "clipboard",
        test: "android/test/ExactClipboardTest.kt",
        class: "exact.modules.exact_clipboard.ExactClipboardTest",
    },
    KotlinTest {
        dir: "keyboard",
        test: "android/test/ExactKeyboardDismissTest.kt",
        class: "exact.modules.exact_keyboard.ExactKeyboardDismissTest",
    },
    KotlinTest {
        dir: "device",
        test: "android/test/ExactDeviceNetworkTest.kt",
        class: "exact.modules.exact_device.ExactDeviceNetworkTest",
    },
];

/// Robolectric 4.17 and what its runner loads, from the Gradle cache.
const ROBOLECTRIC: &[(&str, &[&str])] = &[
    (
        "org.robolectric",
        &[
            "robolectric",
            "shadows-framework",
            "sandbox",
            "utils",
            "utils-reflector",
            "pluginapi",
            "resources",
            "annotations",
            "shadowapi",
            "junit",
            "nativeruntime",
            "nativeruntime-dist-compat",
            "plugins-maven-dependency-resolver",
        ],
    ),
    ("javax.inject", &["javax.inject"]),
    ("javax.annotation", &["javax.annotation-api"]),
    ("androidx.test", &["monitor"]),
    ("org.bouncycastle", &["bcprov-jdk18on"]),
    ("org.conscrypt", &["conscrypt-openjdk-uber"]),
    ("com.almworks.sqlite4java", &["sqlite4java"]),
    ("com.ibm.icu", &["icu4j"]),
    ("com.google.auto.value", &["auto-value-annotations"]),
    (
        "org.ow2.asm",
        &["asm", "asm-commons", "asm-tree", "asm-analysis", "asm-util"],
    ),
    ("com.google.guava", &["guava", "failureaccess"]),
    ("org.jspecify", &["jspecify"]),
    ("androidx.core", &["core"]),
    ("androidx.collection", &["collection-jvm"]),
    ("androidx.annotation", &["annotation-jvm"]),
    ("junit", &["junit"]),
    ("org.hamcrest", &["hamcrest-core"]),
];

/// Load the same JNI entry points as the Android package into the host JVM.
fn clipboard_library() -> &'static Path {
    static LIBRARY: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    LIBRARY.get_or_init(|| {
        reported_artifact(
            Command::new(env!("CARGO"))
                .args(["rustc", "--locked", "--lib", "-p", "exact-pkg-clipboard"])
                .args(["--features", "jni", "--crate-type", "cdylib"])
                .arg("--message-format=json-render-diagnostics"),
            "exact_pkg_clipboard",
            std::env::consts::DLL_EXTENSION,
        )
        .unwrap()
    })
}

/// Compiles the Kotlin unit tests with their adapters (each adapter's source passed
/// through `adapter_source`), the generated interfaces and the runtime, then runs them
/// with JUnit under Robolectric on Android 15 (SDK 35, whose instrumented platform
/// Robolectric reads from the local Maven repository). JUnit's report, or the
/// compiler's or JUnit's report when either refuses.
fn run_kotlin_tests(
    out: &Path,
    adapter_source: &dyn Fn(&str, String) -> String,
) -> Result<String, String> {
    let _ = std::fs::remove_dir_all(out);
    let src = out.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let mut sources = vec![modules_root().join("android-runtime/ExactModules.kt")];
    sources.push(modules_root().join("packages/clipboard/android/ClipboardText.kt"));
    for test in KOTLIN_TESTS {
        let adapter = ADAPTERS.iter().find(|a| a.dir == test.dir).unwrap();
        let generated = generate_kotlin(&(adapter.schema)(), adapter.slice).unwrap();
        let package = modules_root().join("packages").join(test.dir);
        let original = std::fs::read_to_string(package.join(adapter.kotlin)).unwrap();
        for (name, content) in [
            (
                name_of(Path::new(&generated.relative_path)),
                generated.content,
            ),
            (
                name_of(Path::new(adapter.kotlin)),
                adapter_source(test.dir, original),
            ),
        ] {
            std::fs::write(src.join(name), content).unwrap();
            sources.push(src.join(name));
        }
        sources.push(package.join(test.test));
    }
    let lib = kotlin_lib();
    let compiler = [
        "kotlin-compiler-embeddable-",
        "kotlin-stdlib-",
        "kotlin-script-runtime-",
        "kotlin-reflect-",
        "kotlin-daemon-embeddable-",
        "kotlinx-coroutines-core-jvm-",
        "annotations-",
    ]
    .map(|prefix| jar(&lib, prefix));
    let mut libraries = vec![
        jar(&lib, "kotlin-stdlib-"),
        jar(&lib, "kotlinx-coroutines-core-jvm-"),
    ];
    for (group, artifacts) in ROBOLECTRIC {
        libraries.extend(artifacts.iter().map(|a| library(group, a, out)));
    }
    libraries.push(android_jar());
    let compiled = Command::new(java())
        .arg("-cp")
        .arg(join_paths(&compiler))
        .arg("org.jetbrains.kotlin.cli.jvm.K2JVMCompiler")
        .args(["-no-stdlib", "-no-reflect", "-jvm-target", "17", "-nowarn"])
        .arg("-classpath")
        .arg(join_paths(&libraries))
        .arg("-d")
        .arg(out.join("classes"))
        .args(&sources)
        .output()
        .expect("java");
    let report = |o: &std::process::Output| {
        format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    };
    if !compiled.status.success() {
        return Err(format!("compiling: {}", report(&compiled)));
    }
    let res = out.join("res");
    std::fs::create_dir_all(&res).unwrap();
    std::fs::write(res.join("robolectric.properties"), "sdk=35\n").unwrap();
    let mut runtime = vec![out.join("classes"), res];
    runtime.extend(libraries);
    let ran = Command::new(java())
        .arg(format!(
            "-Dexact.clipboard.library={}",
            clipboard_library().display()
        ))
        .arg("-cp")
        .arg(join_paths(&runtime))
        .arg("org.junit.runner.JUnitCore")
        .args(KOTLIN_TESTS.iter().map(|t| t.class))
        .output()
        .expect("java");
    if ran.status.success() {
        Ok(report(&ran))
    } else {
        Err(report(&ran))
    }
}

/// `source` with `anchor`, present exactly once, replaced.
fn mutated(source: String, anchor: &str, replacement: &str) -> String {
    assert_eq!(source.matches(anchor).count(), 1, "{anchor}");
    source.replace(anchor, replacement)
}

#[test]
#[ignore = "needs a JDK, a Kotlin compiler, Robolectric and Android 15's instrumented platform"]
fn kotlin_unit_tests_pass_under_robolectric() {
    let out = scratch("betapkg-s1-kotlin-tests");
    let verdict = run_kotlin_tests(&out, &|_, source| source);
    let _ = std::fs::remove_dir_all(&out);
    let report = verdict.unwrap();
    let ok = report.lines().find(|l| l.starts_with("OK ("));
    assert_eq!(ok, Some("OK (8 tests)"), "{report}");
    println!("Kotlin unit tests under Robolectric: {}", ok.unwrap());
}

/// Seed: a posted dismiss that hides the IME whatever holds focus fails the two-root test.
#[test]
#[ignore = "needs a JDK, a Kotlin compiler, Robolectric and Android 15's instrumented platform"]
fn seeded_dismiss_without_the_ownership_check_fails_the_two_root_test() {
    let out = scratch("betapkg-s1-kotlin-tests-keyboard-seed");
    let verdict = run_kotlin_tests(&out, &|dir, source| match dir {
        "keyboard" => mutated(
            source,
            "if (ownsFocus(window.currentFocus, rootView)) {",
            "if (true) {",
        ),
        _ => source,
    });
    let _ = std::fs::remove_dir_all(&out);
    let err = verdict.unwrap_err();
    println!(
        "refused: {}",
        err.lines()
            .filter(|l| l.contains("AssertionError"))
            .collect::<Vec<_>>()
            .join("; ")
    );
    assert!(
        err.contains("1) focusMovedToTheOtherRootKeepsTheImeVisible"),
        "{err}"
    );
    assert!(err.contains("another root's IME was dismissed"), "{err}");
    assert!(err.contains("Tests run: 8,  Failures: 1"), "{err}");
}

/// Seed: a startup that publishes offline when no default network is readable answers
/// waiting reads early, and fails every unsettled-startup test.
#[test]
#[ignore = "needs a JDK, a Kotlin compiler, Robolectric and Android 15's instrumented platform"]
fn seeded_premature_offline_fails_the_unsettled_startup_tests() {
    let out = scratch("betapkg-s1-kotlin-tests-device-seed");
    let verdict = run_kotlin_tests(&out, &|dir, source| match dir {
        "device" => mutated(
            source,
            "if (active != null) publishNetwork(classify(active))",
            "publishNetwork(active?.let { classify(it) } ?: offline())",
        ),
        _ => source,
    });
    let _ = std::fs::remove_dir_all(&out);
    let err = verdict.unwrap_err();
    println!(
        "refused: {}",
        err.lines()
            .filter(|l| l.starts_with(char::is_numeric))
            .collect::<Vec<_>>()
            .join("; ")
    );
    for test in [
        "noDefaultNetworkWaitsForTheFirstCallback",
        "noDefaultNetworkIsAnsweredUnknownAtTheBound",
        "unreadableCapabilitiesWaitForTheFirstCallback",
        "unreadableCapabilitiesAreAnsweredUnknownAtTheBound",
    ] {
        assert!(err.contains(&format!(") {test}(")), "{test}: {err}");
    }
    assert!(err.contains("a read answered before"), "{err}");
}
