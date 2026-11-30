//! `showFile(path, title=)` on Windows (LLP 1069.012): enforces a strict passive
//! non-executable extension allowlist, copies the confined `app:/` file into a
//! scratch directory, and launches it with WinRT `Windows.System.Launcher.LaunchFileAsync`
//! (never raw `ShellExecute` on executables or active scripts).

/// Passive document, plain-text, raster image, audio, and video extensions
/// admitted for external preview on Windows. Executables, scripts, shortcuts,
/// archives, HTML, and SVG are explicitly excluded.
const SAFE_EXTENSIONS: &[&str] = &[
    "pdf", "txt", "md", "markdown", "log", "csv", "tsv", "json", "yaml", "yml", "rtf", "epub",
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "avif", "tif", "tiff", "heic", "heif", "ico",
    "mp3", "wav", "m4a", "ogg", "flac", "aac", "mp4", "mov", "m4v", "webm", "docx", "xlsx", "pptx",
    "odt", "ods", "odp",
];

/// Whether `name` has an extension in [`SAFE_EXTENSIONS`] (case-insensitive).
pub fn is_safe_extension(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    SAFE_EXTENSIONS.contains(&lower.as_str())
}

/// Sanitize a basename for a scratch file, keeping its original extension.
pub fn scratch_name(path: &str) -> String {
    let base = exact_runner::show_file::basename(path);
    let clean: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0'..='\x1f' => '_',
            _ => c,
        })
        .collect();
    if clean.is_empty() || clean == "." || clean == ".." {
        "file".to_string()
    } else {
        clean
    }
}

/// Open a confined `app:/` file through `Windows.System.Launcher.LaunchFileAsync`
/// after checking [`is_safe_extension`] and copying to a scratch directory.
#[cfg(windows)]
pub(crate) fn open(
    app_path: &str,
    _title: &str,
    roots: Option<&[std::path::PathBuf; 3]>,
    grants: &str,
) -> Result<(), String> {
    use std::io::Read;
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows::core::HSTRING;
    use windows::Storage::StorageFile;
    use windows::System::Launcher;

    let base = exact_runner::show_file::basename(app_path);
    if !is_safe_extension(base) {
        return Err(format!(
            "Windows refuses to open `{base}` externally: file type is not in the passive preview allowlist"
        ));
    }
    let Some(roots) = roots else {
        return Err("the app's files are not available".into());
    };
    let files = exact_painted::picker::AppFiles::of(roots, grants)
        .ok_or_else(|| "the app's files are not open".to_string())?;
    let mut source = files.open_file(app_path)?;
    let mut bytes = Vec::new();
    source
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{app_path} could not be read: {e}"))?;

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("exact-preview-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not create preview scratch: {e}"))?;
    let scratch = dir.join(scratch_name(app_path));
    std::fs::write(&scratch, &bytes)
        .map_err(|e| format!("could not write preview scratch: {e}"))?;

    // Run WinRT async operations on a clean MTA thread so `.join()` never blocks
    // winit's STA UI thread message pump.
    let target = scratch.clone();
    let launched = std::thread::spawn(move || -> Result<bool, String> {
        let hpath = HSTRING::from(target.as_os_str());
        let file = StorageFile::GetFileFromPathAsync(&hpath)
            .and_then(|op| op.join())
            .map_err(|e| format!("Windows could not open the file: {e}"))?;
        Launcher::LaunchFileAsync(&file)
            .and_then(|op| op.join())
            .map_err(|e| format!("Windows could not launch a viewer: {e}"))
    })
    .join()
    .map_err(|_| "Windows file launcher thread failed".to_string())??;

    if launched {
        Ok(())
    } else {
        let _ = std::fs::remove_dir_all(&dir);
        Err("Windows found no app to open this file".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passive_allowlist_blocks_executables_scripts_and_active_web_types() {
        for ok in [
            "plan.pdf",
            "REPORT.PDF",
            "notes.txt",
            "readme.md",
            "photo.png",
            "clip.mp4",
            "audio.mp3",
            "sheet.xlsx",
        ] {
            assert!(is_safe_extension(ok), "{ok} should be allowed");
        }
        for bad in [
            "run.exe",
            "script.bat",
            "shell.cmd",
            "attack.ps1",
            "shortcut.lnk",
            "macro.vbs",
            "code.js",
            "installer.msi",
            "page.html",
            "page.htm",
            "vector.svg",
            "data.xml",
            "noext",
            "",
        ] {
            assert!(!is_safe_extension(bad), "{bad} must be refused");
        }
    }
}
