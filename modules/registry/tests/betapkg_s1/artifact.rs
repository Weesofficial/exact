use std::path::PathBuf;
use std::process::Command;

/// Runs the Cargo build `command`, which reports its products as JSON messages, and returns
/// the `.ext` file Cargo reports for the library target `library`.
pub fn reported_artifact(
    command: &mut Command,
    library: &str,
    ext: &str,
) -> Result<PathBuf, String> {
    let out = command
        .stderr(std::process::Stdio::inherit())
        .output()
        .expect("cargo");
    if !out.status.success() {
        return Err(format!("building {library} failed"));
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|row| row["reason"] == "compiler-artifact" && row["target"]["name"] == library)
        .flat_map(|row| row["filenames"].as_array().cloned().unwrap_or_default())
        .filter_map(|file| file.as_str().map(PathBuf::from))
        .find(|file| file.extension().is_some_and(|e| e == ext))
        .ok_or_else(|| format!("Cargo reported no .{ext} file for {library}"))
}
