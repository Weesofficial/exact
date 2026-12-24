//! Run a compiled Contract plan in a native window. This trial takes no compiler
//! dependency. Build the plan with contract build --target windows.

#[cfg(windows)]
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (path, url) = match args.as_slice() {
        [path] if path != "--check" => (path, Some("/")),
        [flag, path] if flag == "--check" => (path, None),
        [path, url] => (path, Some(url.to_str().ok_or("expected a Unicode URL")?)),
        _ => return Err("usage: exact-windows <app.plan> [url] or --check <app.plan>".into()),
    };
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path:?}: {e}"))?;
    match url {
        Some(url) => exact_windows::run_preview(&bytes, url),
        None => exact_windows::Program::preview(&bytes, "/").map(drop),
    }
    .map_err(|e| format!("{path:?}: {e}"))
}

#[cfg(not(windows))]
fn main() -> Result<(), String> {
    Err("run exact-windows on Windows".into())
}
