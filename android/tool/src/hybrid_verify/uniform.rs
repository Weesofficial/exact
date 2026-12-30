//! What the uniform renderer adds to a hybrid APK, and that no other APK has it
//! (LLP 1172.023.007 D16).

use super::{check_host_library, HashMap, HashSet, HybridTools, Result};
use contract::Manifest;

pub(crate) const LIB: &str = "lib/arm64-v8a/libexact_uniform.so";
pub(crate) const CLASS: &str = "UniformNative";
pub(crate) const METHODS: [&str; 28] = [
    "apply", "close", "drawings", "drop", "end", "face", "field", "fields", "font", "forget",
    "gone", "lacks", "letGo", "letter", "missing", "open", "picture", "place", "prepare",
    "refresh", "rest", "scroll", "shown", "still", "tile", "wanted", "whole", "window",
];

/// Whether app.json names the renderer.
pub(crate) fn draws(manifest: &Manifest) -> bool {
    manifest.json["renderer"] == "uniform"
}

/// `manifest` is None where the APK is checked without the app's folder.
pub(crate) fn check(
    manifest: Option<&Manifest>,
    entries: &HashMap<&str, &[u8]>,
    engine: &HashSet<&str>,
    tools: &dyn HybridTools,
) -> Result<()> {
    let library = entries.get(LIB);
    reject_if!(engine.contains("exact_uniform_font") != library.is_some() =>
        "The engine must lend the uniform renderer its fonts exactly when present. Rebuild the APK.");
    if let Some(manifest) = manifest {
        reject_if!(library.is_some() != draws(manifest) =>
            "{LIB} disagrees with the renderer in app.json. Rebuild the APK.");
    }
    match library {
        Some(library) => check_host_library(LIB, &[(CLASS, &METHODS)], library, tools),
        None => Ok(()),
    }
}
