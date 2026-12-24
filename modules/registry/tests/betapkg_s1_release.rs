//! The release link units of Beta Packages Slice 1 that Swift and Kotlin load (the
//! clipboard sanitizer seam and the local-server bridge) carry no test double, fixture
//! adapter or agent simulator (LLP 1172.008 E12), and Android builds of the clipboard
//! define its JNI entry points without opting in to a feature.
//!
//! Each unit is built as a release dynamic library with the workspace's release profile,
//! which strips symbols. The linker writes a map of every symbol it kept, whatever the
//! strip, and the scan reads the map's live symbols beside `nm` of the artifact, so a
//! private symbol cannot hide behind the strip. The map is read in the Apple, GNU and
//! LLD formats alike, and a map in none of them fails the check.
#![forbid(unsafe_code)]

#[path = "betapkg_s1/artifact.rs"]
mod artifact;

use artifact::reported_artifact;
use exact_module_receipts::scan_release_artifacts;
use std::path::{Path, PathBuf};
use std::process::Command;

struct LinkUnit {
    package: &'static str,
    library: &'static str,
    /// C ABI entry points the unit must define: a scan that sees none of them read nothing.
    entry_points: &'static [&'static str],
}

const UNITS: &[LinkUnit] = &[
    LinkUnit {
        package: "exact-pkg-clipboard",
        library: "exact_pkg_clipboard",
        entry_points: &[
            "exact_clipboard_sanitize_html",
            "exact_clipboard_plain_text",
            "exact_clipboard_sanitize_png",
        ],
    },
    LinkUnit {
        package: "exact-pkg-local-server",
        library: "exact_pkg_local_server",
        entry_points: &[
            "exact_local_server_session_create",
            "exact_local_server_bind_loopback",
            "exact_local_server_session_destroy",
        ],
    },
];

/// What a release library is built from.
enum Source<'a> {
    /// A package of this workspace, built with `--locked`.
    Workspace(&'a str),
    /// A standalone manifest with no dependencies.
    Manifest(&'a Path),
}

/// A release dynamic library and the linker's map of it.
struct Built {
    artifact: PathBuf,
    map: PathBuf,
}

fn scratch(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn build_release_library(source: &Source<'_>, library: &str, dir: &Path) -> Built {
    std::fs::create_dir_all(dir).expect("scratch directory");
    let map = dir.join(format!("{library}.map"));
    let map_arg = if cfg!(target_os = "macos") {
        format!("link-arg=-Wl,-map,{}", map.display())
    } else {
        format!("link-arg=-Wl,-Map={}", map.display())
    };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut command = Command::new(cargo);
    command.args(["rustc", "--release", "--lib"]);
    match source {
        Source::Workspace(package) => command.args(["--locked", "-p", package]),
        Source::Manifest(manifest) => command
            .arg("--offline")
            .arg("--manifest-path")
            .arg(manifest),
    };
    command
        .args(["--crate-type", "cdylib", "--target-dir"])
        .arg(dir)
        .arg("--message-format=json-render-diagnostics")
        .args(["--", "-C", &map_arg])
        .env("CARGO_INCREMENTAL", "0");
    let ext = if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    Built {
        artifact: reported_artifact(&mut command, library, ext).unwrap(),
        map,
    }
}

/// Every symbol `nm` reads from the artifact as built (stripped by the release profile).
fn artifact_symbols(artifact: &Path) -> Vec<String> {
    let out = Command::new("nm")
        .arg(if cfg!(target_os = "macos") {
            "-U"
        } else {
            "--defined-only"
        })
        .arg(artifact)
        .output()
        .expect("nm");
    assert!(
        out.status.success(),
        "nm {}: {}",
        artifact.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().last().map(str::to_string))
        .collect()
}

/// The symbols the linker kept, read from its map in whichever format the linker
/// writes: Apple `ld`'s `# Symbols:` section up to `# Dead Stripped Symbols:`; GNU
/// `ld`'s names after `Linker script and memory map` (the discarded sections come
/// before it); LLD's `Symbol` column. A map in no format this reads is an error, so
/// an unread map can never stand for a clean one.
fn map_symbols(text: &str) -> Result<Vec<String>, String> {
    let mut symbols = Vec::new();
    if text.contains("# Symbols:") {
        let mut live = false;
        for line in text.lines() {
            if line.starts_with("# Symbols:") {
                live = true;
            } else if line.starts_with("# Dead Stripped Symbols:") {
                break;
            } else if live && !line.starts_with('#') {
                if let Some((_, name)) = line.split_once("] ") {
                    symbols.push(name.trim().to_string());
                }
            }
        }
    } else if let Some((_, kept)) = text.split_once("Linker script and memory map") {
        symbols.extend(kept.split_whitespace().map(str::to_string));
    } else if let Some(header) = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .filter(|h| h.trim_start().starts_with("VMA"))
    {
        let column = |name: &str| {
            header
                .find(name)
                .ok_or(format!("LLD map header lacks {name}"))
        };
        let (out, symbol) = (column(" Out ")? + 1, column(" Symbol")? + 1);
        for line in text.lines() {
            let row = line.get(out..).unwrap_or("");
            let indent = row.len() - row.trim_start().len();
            if indent == symbol - out && !row.trim().is_empty() {
                symbols.push(row.trim().to_string());
            }
        }
    } else {
        return Err("the linker map is in no format this scan reads".into());
    }
    Ok(symbols)
}

/// The check every library and seed goes through: `symbols` define every entry point
/// and carry nothing `scan_release_artifacts` refuses. Returns how many it read.
fn symbols_are_clean(symbols: &[String], entry_points: &[&str]) -> Result<usize, String> {
    let mut failures = Vec::new();
    for entry in entry_points {
        if !symbols.iter().any(|s| s.trim_start_matches('_') == *entry) {
            failures.push(format!("{entry} is not defined"));
        }
    }
    let refs: Vec<&str> = symbols.iter().map(String::as_str).collect();
    if let Err(leaks) = scan_release_artifacts(&refs, &[]) {
        failures.push(format!("{leaks:?}"));
    }
    if failures.is_empty() {
        Ok(symbols.len())
    } else {
        Err(failures.join("; "))
    }
}

/// The check on a built library: its map's live symbols (none read is an error) and
/// `nm` of the artifact go through `symbols_are_clean`.
fn release_library_is_clean(built: &Built, entry_points: &[&str]) -> Result<usize, String> {
    let bytes = std::fs::read(&built.map).expect("linker map");
    let mut symbols = map_symbols(&String::from_utf8_lossy(&bytes))
        .map_err(|why| format!("{}: {why}", built.map.display()))?;
    if symbols.is_empty() {
        return Err(format!("{} lists no live symbol", built.map.display()));
    }
    symbols.extend(artifact_symbols(&built.artifact));
    symbols_are_clean(&symbols, entry_points)
}

/// Excerpts of the three map formats for the seeded library: its entry point and its
/// private fixture adapter, which each map keeps. The LLD excerpt is from a real
/// `ld.lld -Map` of the seed crate for `aarch64-unknown-linux-gnu`, paths shortened.
const LD64_MAP: &str = "\
# Path: libexact_release_seed.dylib
# Symbols:
# Address\tSize    \tFile  Name
0x000003B0\t0x0000000C\t[  2] __RNvMCs1_18exact_release_seedNtB2_18FixtureEdgeAdapter6answer
0x000003BC\t0x00000034\t[  2] _exact_release_seed_entry
# Dead Stripped Symbols:
<<dead>> \t0x00000010\t[  2] _unused_helper
";

const GNU_LD_MAP: &str = "\
Discarded input sections

 .text.unused   0x0000000000000000       0x10 seed.o

Linker script and memory map

 .text._ZN18exact_release_seed18FixtureEdgeAdapter6answer17h0123456789abcdefE
                0x0000000000001130        0xc seed.o
                0x0000000000001130                _ZN18exact_release_seed18FixtureEdgeAdapter6answer17h0123456789abcdefE
 .text.exact_release_seed_entry
                0x0000000000001140       0x34 seed.o
                0x0000000000001140                exact_release_seed_entry
";

const LLD_MAP: &str = r"
             VMA              LMA     Size Align Out     In      Symbol
           1dc10            1dc10    32558    16 .text
           23518            23518        c     4         seed.o:(.text._RNvMCsgycrXfdsVBw_18exact_release_seedNtB2_18FixtureEdgeAdapter6answer)
           23518            23518        c     1                 <exact_release_seed::FixtureEdgeAdapter>::answer
           23518            23518        0     1                 $x
           23524            23524       34     4         seed.o:(.text.exact_release_seed_entry)
           23524            23524       34     1                 exact_release_seed_entry
";

/// Each map format reads its live symbols, and the same check refuses the fixture in
/// every one of them.
#[test]
fn every_linker_map_format_reads_live_symbols_and_the_fixture() {
    for (linker, map, live) in [
        ("ld64", LD64_MAP, 2),
        ("GNU ld", GNU_LD_MAP, 2),
        ("LLD", LLD_MAP, 3),
    ] {
        let symbols = map_symbols(map).unwrap();
        let names: Vec<&String> = symbols.iter().filter(|s| !s.starts_with("0x")).collect();
        assert!(names.len() >= live, "{linker}: {symbols:?}");
        assert!(
            !symbols.iter().any(|s| s.contains("unused")),
            "{linker}: {symbols:?}"
        );
        let err = symbols_are_clean(&symbols, &["exact_release_seed_entry"]).unwrap_err();
        assert!(
            err.contains("fixture-adapter") && !err.contains("not defined"),
            "{linker}: {err}"
        );
    }
    let lld = map_symbols(LLD_MAP).unwrap();
    assert_eq!(
        lld,
        [
            "<exact_release_seed::FixtureEdgeAdapter>::answer",
            "$x",
            "exact_release_seed_entry"
        ]
    );
}

/// Seed: the earlier reader knew only Apple and GNU maps, so an LLD map read as no
/// symbol at all; a map in no known format is now an error, never an empty read.
#[test]
fn seeded_unknown_map_format_is_an_error_not_an_empty_read() {
    let earlier = |text: &str| -> Vec<String> {
        text.split_once("Linker script and memory map")
            .map_or(vec![], |(_, kept)| {
                kept.split_whitespace().map(str::to_string).collect()
            })
    };
    assert!(
        earlier(LLD_MAP).is_empty(),
        "the earlier reader read the LLD map"
    );
    let err = map_symbols("Archive member included to satisfy reference\n").unwrap_err();
    println!("refused: {err}");
    assert!(err.contains("no format"), "{err}");
}

#[test]
#[ignore = "builds release dynamic libraries with cargo"]
fn release_link_units_carry_no_test_doubles() {
    let dir = scratch("betapkg-s1-release");
    let mut failures = Vec::new();
    for unit in UNITS {
        let built = build_release_library(&Source::Workspace(unit.package), unit.library, &dir);
        match release_library_is_clean(&built, unit.entry_points) {
            Ok(read) => println!("{}: {read} symbols scanned", unit.package),
            Err(why) => failures.push(format!("{}: {why}", unit.package)),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failures.is_empty(), "{failures:#?}");
}

const SEED_MANIFEST: &str = r#"[package]
name = "exact-release-seed"
version = "0.0.0"
edition = "2021"
publish = false

[lib]
path = "lib.rs"

[workspace]

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = true
panic = "abort"
"#;

const SEED_SOURCE: &str = r#"
struct FixtureEdgeAdapter(u32);

impl FixtureEdgeAdapter {
    #[inline(never)]
    fn answer(&self, x: u32) -> u32 {
        self.0.wrapping_mul(x).rotate_left(7)
    }
}

#[no_mangle]
pub extern "C" fn exact_release_seed_entry(x: u32) -> u32 {
    std::hint::black_box(FixtureEdgeAdapter(31)).answer(x)
}
"#;

/// Seed: a release library whose private fixture adapter the release profile strips
/// from its symbol table is refused by the same check, read from the linker's map.
#[test]
#[ignore = "builds a release dynamic library with cargo"]
fn seeded_stripped_private_fixture_symbol_is_refused() {
    let dir = scratch("betapkg-s1-release-seed");
    let crate_dir = dir.join("crate");
    std::fs::create_dir_all(&crate_dir).unwrap();
    std::fs::write(crate_dir.join("Cargo.toml"), SEED_MANIFEST).unwrap();
    std::fs::write(crate_dir.join("lib.rs"), SEED_SOURCE).unwrap();
    let manifest = crate_dir.join("Cargo.toml");
    let built = build_release_library(
        &Source::Manifest(&manifest),
        "exact_release_seed",
        &dir.join("target"),
    );
    let stripped = artifact_symbols(&built.artifact);
    let hidden = !stripped.iter().any(|s| s.contains("FixtureEdgeAdapter"));
    let verdict = release_library_is_clean(&built, &["exact_release_seed_entry"]);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(hidden, "the strip kept the fixture symbol: {stripped:?}");
    let err = verdict.unwrap_err();
    println!("refused: {err}");
    assert!(err.contains("fixture-adapter"), "{err}");
    assert!(!err.contains("not defined"), "{err}");
}

const CLIPBOARD_JNI: &[&str] = &[
    "Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_sanitizeHtml",
    "Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_plainText",
    "Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_sanitizePng",
];

/// The check: the clipboard's release static library for `target`, built with no
/// feature, defines all clipboard JNI entry points.
fn clipboard_jni_defined(target: &str) -> Result<(), String> {
    let dir = scratch("betapkg-s1-jni").join(target);
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let archive = reported_artifact(
        Command::new(cargo)
            .args(["rustc", "--locked", "--release", "--lib", "-p"])
            .args(["exact-pkg-clipboard", "--crate-type", "staticlib"])
            .args(["--target", target, "--target-dir"])
            .arg(&dir)
            .arg("--message-format=json-render-diagnostics")
            .env("CARGO_INCREMENTAL", "0"),
        "exact_pkg_clipboard",
        "a",
    )
    .map_err(|e| format!("building for {target} failed: {e}"))?;
    let out = Command::new("nm")
        .args(["--defined-only", "--extern-only"])
        .arg(&archive)
        .output()
        .expect("nm");
    let _ = std::fs::remove_dir_all(&dir);
    let listed = String::from_utf8_lossy(&out.stdout);
    let missing: Vec<&str> = CLIPBOARD_JNI
        .iter()
        .copied()
        .filter(|entry| {
            !listed
                .lines()
                .any(|line| line.split_whitespace().last() == Some(entry))
        })
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("{target} defines none of {missing:?}"))
    }
}

#[test]
#[ignore = "builds the clipboard for aarch64-linux-android with cargo"]
fn android_clipboard_builds_define_the_jni_entry_points() {
    clipboard_jni_defined("aarch64-linux-android").unwrap();
}

/// Seed: a host build without the `jni` feature, as every Android build was before the
/// entry points followed the target, is refused by the same check.
#[test]
#[ignore = "builds the clipboard for this host with cargo"]
fn seeded_build_without_the_entry_points_is_refused() {
    let host = if cfg!(target_os = "macos") {
        "aarch64-apple-darwin"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    let err = clipboard_jni_defined(host).unwrap_err();
    println!("refused: {err}");
    assert!(err.contains("defines none of"), "{err}");
}
